//! The overworld: the world's hexagonal map, with fog of war, apiary/hive
//! markers and foraging bees.
//!
//! The simulation itself is hexagonal (see [`crate::sim::hex`]): tiles are
//! hexes in an odd-q offset grid and every position, distance and flight lives
//! in a shared continuous world space. This view is therefore nothing more than
//! a pan/zoom of that space through [`HexView`] — what the player sees is
//! literally what the simulation computed:
//!
//! * a hex is drawn at its own world-space centre;
//! * a bee is drawn at its world-space position, so it sits on the very hex the
//!   simulation credits it to and its flight is the straight line it flew;
//! * picking resolves a screen point to the hex containing it, exactly as the
//!   simulation does when deciding what a bee is over.

use std::collections::HashMap;

use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::sim::hive::{BeeState, Purpose, Resource};
use crate::sim::time::Month;
use crate::sim::wild::Sighting;
use crate::sim::world::{Terrain, World};
use crate::units;

use crate::sim::hex;

use super::Settings;
use super::flower;
use super::hex::{HexView, draw_hex_flat};
use super::overlay;
use super::overview::MapOverview;
use super::palette::{OCEAN, lerp, shadowed};
use super::summary::MapSummary;
use super::terrain::{GroundStyle, Relief, Sun};

/// The pale green-blue of shallow water, which both the shoals and the beaches
/// they lap are drawn toward. A coastline is the single strongest line on any
/// map, and a hard join between flat blue and flat green is what made this one
/// read as a board game rather than an island.
const SHOAL: Color32 = Color32::from_rgb(116, 158, 156);
/// Water with the bottom close under it: a river, a creek, a pond. Kept near
/// the pasture around it in value so a watercourse reads by its hue rather than
/// by punching a hole in the country it crosses.
const SHALLOW: Color32 = Color32::from_rgb(120, 150, 138);

/// How strongly shallow water takes that colour. Measured against fogged
/// Tasmanian heath at tile scale: the old blue sat 20 points apart from the
/// land on the blue-yellow axis while matching it for brightness, so the creeks
/// read as a glowing web no matter how the value was tuned. This halves that
/// separation and keeps the brightness parity.
const SHALLOW_AMOUNT: f32 = 0.8;

/// How hard a tile's slope tilts the shading across its own hexagon. Separate
/// from the relief's own exaggeration because the two do different jobs: the
/// relief says how bright the tile is, this says how much it rounds off toward
/// its neighbours.
const TILT: f32 = 1.3;

/// Scale a colour's brightness, for applying a relief shade.
fn scale(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(g(c.r()), g(c.g()), g(c.b()))
}

/// Smallest a drawn hexagon is allowed to get, as a centre-to-corner radius in
/// pixels. Zooming out past this doesn't shrink the hexes — it merges them (see
/// the level-of-detail lattice in [`draw_overworld`]), so the map stays a
/// mosaic of readable cells instead of dissolving into speckle. Merged cells
/// are drawn as plain fills: they stand for blocks of country, not tiles, and
/// are deliberately not dressed up as tiles with outlines or per-tile marks.
const MIN_HEX_PX: f32 = 4.0;

/// Most hexes to draw in a frame. How many a given zoom puts on screen depends
/// on the window, not the zoom alone — a 4K viewport holds four times as many
/// as a small one — so the budget, not the zoom, is what caps the work: past it
/// the level of detail coarsens further. Generous, because hexes are batched
/// into one mesh of four triangles each.
const HEX_BUDGET: i64 = 90_000;

/// Coarsest level of detail worth drawing as hexes. Past this each hexagon
/// stands for such a wide block of country that the cached whole-map raster
/// (which averages the ground properly) is the better picture. No real screen
/// on the Tasmania map reaches it.
const MAX_LOD: i32 = 40;

/// At or above this hex radius the per-tile edge outline is worth drawing;
/// below it it is a sub-pixel hairline that only slows the frame, so smaller
/// hexes are drawn as plain fills.
///
/// Only ever applied at `lod == 1`. An outline draws a *tile boundary*, and a
/// coarse cell's edge is not one: outlining merged clumps drew a crisp lattice
/// around country that no longer had cells in it, so zooming out past the
/// merge point made the map appear to snap back into bigger tiles.
const EDGE_SIZE: f32 = 11.0;

/// At or above this hex radius forage in blossom gets its own distinct mark.
/// The bloom cue is *information*, not decoration, so it is kept down to a much
/// smaller hex than the outline; below this — or once tiles are merged, when a
/// mark could no longer stand for any one patch — the cue folds into a tint of
/// the fill instead.
const BLOOM_DOT_SIZE: f32 = 4.0;

/// At or above this hex radius a blooming tile is drawn as a little flower of
/// its own species (see [`super::flower`]) rather than a bare dot.
///
/// This sits just below [`EDGE_SIZE`], so the blossom lasts for as long as the
/// map is drawing tiles as tiles at all. It used to be 20.0 — twice this — on
/// the theory that a glyph smaller than that was too coarse to tell one species
/// from another and would only clutter a wide view. That reasoning does not
/// survive the land being washed with the species' colour at every zoom: the
/// species is already legible from the ground, so the glyph's remaining job is
/// the much easier one of saying *this tile is in flower*, which it does
/// perfectly well small. At 20.0 the flowers vanished the moment the player
/// zoomed out even slightly, which is exactly what was reported.
///
/// The cost of showing them over four times as many tiles is paid for in
/// [`super::flower::add`], which draws a single plant rather than a stand of
/// three once the glyph is small enough that the difference cannot be seen.
const FLOWER_SIZE: f32 = 10.0;

/// How far a tile in full flower is washed toward its species' blossom colour.
///
/// The land is the stand: a tile of flowering wattle is gold country, not green
/// country with a gold sticker on it. This is applied at every zoom, so the map
/// does not change what its colours mean as the tiles merge — only whether
/// there is room to draw a blossom on top as well.
const BLOOM_WASH: f32 = 0.45;

/// What the user did to the overworld this frame, handed back to the caller so
/// it can pan/zoom/move the cursor.
pub struct Overworld {
    /// Tile the user clicked (to move the cursor), if any.
    pub clicked_tile: Option<(i32, i32)>,
    /// Apiary marker the user clicked (to select that apiary), if any. Takes
    /// precedence over `clicked_tile`.
    pub clicked_apiary: Option<usize>,
    /// Pixels dragged this frame (for panning).
    pub drag_delta: Vec2,
    /// Pointer position while over the map (for zoom-to-cursor), if any.
    pub hover_pos: Option<Pos2>,
    /// Screen centre of the map, so the caller can do zoom maths.
    pub center: Pos2,
    /// Apiaries the map is showing close enough to watch their bees: zoomed in
    /// to one tile a hexagon, with the yard on screen or near enough that its
    /// foragers fly into view. These run in the detailed tier (see
    /// [`crate::app::App::hive_detailed`]).
    pub watched: Vec<usize>,
    /// A tile menu asked for: a right-click on any tile, or a click on a wild
    /// colony, swarm or bait hive the player knows of. Takes precedence over
    /// `clicked_tile`.
    pub menu: Option<super::tile_menu::TileMenu>,
}

/// How far from a yard, in tiles, its foragers can be seen: a colony's
/// default scouting range. An apiary this far off the edge of the map still
/// counts as on screen, since its bees fly into view.
pub(super) const WATCH_RANGE_TILES: i32 = 24;

/// How many tiles across each drawn hexagon should stand for, given the zoom
/// (`size`, a hex radius in pixels) and how many tiles the viewport covers.
///
/// Whichever demand is coarser wins: keeping a drawn hex big enough to see
/// ([`MIN_HEX_PX`]), or keeping the frame's hex count inside [`HEX_BUDGET`].
/// The budget term scales as the square root because the count grows with the
/// *area* each coarse cell covers.
fn lod_for(size: f32, visible: i64) -> i32 {
    let readable = (MIN_HEX_PX / size.max(0.001)).ceil().max(1.0) as i32;
    let affordable = ((visible as f64 / HEX_BUDGET as f64).sqrt().ceil() as i32).max(1);
    readable.max(affordable)
}

/// Which per-tile cues a zoom has earned: the tile outline, a mark on tiles in
/// blossom, and the species' own blossom glyph for that mark.
///
/// All three describe a *single tile*, so all three are withheld the moment
/// tiles merge into level-of-detail clumps, however big those clumps are drawn.
/// That is what keeps the zoom monotonic: detail is shed steadily on the way
/// out and never comes back. Testing the drawn hexagon's size instead would
/// bring outlines and marks back the instant `lod` stepped up (a merged cell is
/// `lod` times wider than a tile), which read as the map snapping back into
/// bigger tiles.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Detail {
    /// Draw the dark outline around each hexagon.
    edge: bool,
    /// Mark tiles in blossom individually, rather than tinting their fill.
    mark: bool,
    /// Draw that mark as the species' blossom rather than a plain dot.
    flower: bool,
}

fn detail_for(size: f32, lod: i32) -> Detail {
    let per_tile = lod == 1;
    Detail {
        edge: per_tile && size >= EDGE_SIZE,
        mark: per_tile && size >= BLOOM_DOT_SIZE,
        flower: per_tile && size >= FLOWER_SIZE,
    }
}

/// The blended look of one level-of-detail cell: `lod × lod` tiles seen as one.
struct Patch {
    /// Terrain colour, dimmed where the ground is still under fog of war.
    fill: Color32,
    /// The forage in blossom here and its colour, if any tile in the block is
    /// flowering this month. The stand's `vigour` doubles as the share of the
    /// cell in flower, which is what decides how hard the species' colour
    /// washes through a cell too small to carry a mark of its own.
    bloom: Option<(flower::Stand, Color32)>,
    /// The lie of the land through the cell: how fast the ground rises to the
    /// east and to the south, in height per tile. This is what the relief is
    /// shaded from.
    slope: (f32, f32),
}

/// The height of a tile in metres for shading purposes, with off-map tiles
/// reading as the sea they are. Clamped rather than optional so a coastal tile
/// shades against real water instead of against a hole.
fn height_at(world: &World, x: i32, y: i32) -> f32 {
    world.get(x, y).map(|t| t.elevation).unwrap_or(0.0)
}

/// A tile's colour before fog, and — for water — how much open water lies
/// around it: 0 for a thread of creek, 1 for the middle of a bay.
///
/// Shared by both zoom paths deliberately. The zoomed-out map used to average
/// the *raw* terrain ramp instead, so every creek contributed full ocean blue
/// to its block no matter how the close view had been tuned; the rivers could
/// be fixed at tile scale and still swamp the map a zoom step out. Colour a
/// tile once, here, and the two views cannot drift apart again.
pub(super) fn ground_at(
    world: &World,
    style: GroundStyle,
    cx: i32,
    cy: i32,
) -> Option<(Color32, Option<f32>)> {
    let tile = world.get(cx, cy)?;
    let base = super::terrain::ground(
        style,
        tile.terrain,
        tile.elevation,
        super::terrain::jitter(cx, cy, 0x5EED),
    );
    // Shallows: water next to land shoals, and the shore it laps at is bleached
    // by it. Both are read from the same neighbourhood, so a coastline costs one
    // pass rather than two.
    //
    // Touching land is necessary but nowhere near sufficient. A river is a
    // single tile wide, so every tile along it touches land — and a *bend*
    // touches land on two sides, which is exactly where any "how mixed is this
    // tile's edge" measure peaks. Keying the wash off the four neighbours alone
    // therefore paints the full coastline bleach down every creek and puts the
    // brightest spot of all on every corner. What actually separates a shore
    // from a river is the body of water behind it, so the wash is gated on the
    // water share of the surrounding 5x5 as well: a thread of river never has
    // enough open water around it to shoal, however it bends.
    let wet = tile.terrain == Terrain::Water;
    let is_wet = |dx, dy| {
        world
            .get(cx + dx, cy + dy)
            .map(|t| t.terrain == Terrain::Water)
            .unwrap_or(true)
    };
    let mut touching = 0;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        if is_wet(dx, dy) != wet {
            touching += 1;
        }
    }
    // Dry land well away from any water needs neither of the measures below —
    // it takes no shoal and has no depth — so it never pays for the 5x5 scan.
    // That is the great majority of the map, and the pyramid calls this for
    // every tile it summarises, so the saving is the difference between a
    // refresh step the player feels and one they do not.
    if !wet && touching == 0 {
        return Some((base, None));
    }

    // The water share of the surrounding 5x5: how much of a body of water this
    // tile belongs to. It answers both questions below, so it is counted once.
    //
    // Depth is read from it for *every* water tile, not just those with a land
    // edge. Gating it on touching land left the middle of a wide reach, and
    // every pond bigger than a single cell, at full ocean darkness while the
    // channels either side of them were lifted — so the map showed a chain of
    // dark blobs with pale threads running between them. Having no land
    // neighbour says nothing about depth; the 5x5 share says it for all of
    // them, and open sea still scores 24 and keeps its full darkness.
    let mut near = 0;
    for dy in -2..=2 {
        for dx in -2..=2 {
            if (dx, dy) != (0, 0) && is_wet(dx, dy) {
                near += 1;
            }
        }
    }
    let smoothstep = |lo: f32, hi: f32| {
        let t = ((near as f32 / 24.0 - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // Shoaling is a coastal effect and does need the land edge. Open water
    // either side of the band is left alone: below it there is only a
    // watercourse, above it the tile is already offshore.
    let base = if touching > 0 {
        let body = smoothstep(0.30, 0.55);
        let edge = (touching as f32 / 4.0).min(1.0);
        lerp(base, SHOAL, if wet { 0.6 } else { 0.26 } * edge * body)
    } else {
        base
    };
    // Depth, which elevation cannot supply. A river is cut at the height of the
    // land it runs through, and on this map that height overlaps the open sea's
    // almost exactly, so the terrain ramp hands a creek the same near-black it
    // hands a bay — a dark gash through bright country, which dominates a close
    // view every bit as much as a garish one would. What does separate them is
    // the water around them: a tile with little is a watercourse and is shallow.
    //
    // Depth needs its own, gentler curve. Sharing the shoal gate made a creek
    // flicker between shallow and deep tile by tile wherever it widened by a
    // single cell, because that gate is deliberately abrupt — it is looking for
    // the edge of a bay. Depth changes gradually, so it is read over a wider
    // band.
    let base = if wet {
        let (col, amt) = (SHALLOW, SHALLOW_AMOUNT);
        lerp(base, col, amt * (1.0 - smoothstep(0.40, 0.85)))
    } else {
        base
    };
    Some((base, wet.then_some(near as f32 / 24.0)))
}

/// Sample the level-of-detail cell `(cx, cy)` — the block of `lod × lod` tiles
/// starting at `(cx·lod, cy·lod)` — into the single hexagon that stands for it.
///
/// At `lod == 1` the cell *is* a tile, and is read straight from the world.
/// Coarser than that the block is read from the cached pyramid (see
/// [`MapSummary`]), which has already averaged the whole of it: sampling a few
/// tiles out of the block instead — as this used to — skipped most of the
/// ground from `lod == 4` outward, and skipped a *different* part of it at each
/// zoom step, so small features such as a newly explored clearing or a
/// thread-thin river popped in and out as the player zoomed.
///
/// Returns `None` for a block wholly off the map, which the caller leaves as
/// open sea.
fn sample_patch(
    world: &World,
    summary: &MapSummary,
    style: GroundStyle,
    cx: i32,
    cy: i32,
    lod: i32,
    month: Month,
) -> Option<Patch> {
    if lod > 1 {
        let block = summary.block(cx, cy, lod)?;
        // A coarse cell stands for a whole block of country, so it never draws
        // a mark of its own (see `Detail::mark`) — only the wash. Its stand is
        // therefore just the species and how much of the block is in flower.
        let bloom = block.bloom.map(|sp| {
            let (r, g, b) = sp.color();
            let stand = flower::Stand {
                species: sp,
                vigour: block.bloom_cover,
                standing: 1.0,
            };
            (stand, Color32::from_rgb(r, g, b))
        });
        // No shoal wash is added here. The pyramid now averages the colour
        // `ground_at` gives each tile, shoals and river shallows included, so
        // a coastal block already carries its shore — adding a second wash on
        // top double-counted it, and because the close view has no such wash,
        // the extra appeared all at once the moment tiles merged. That was the
        // one zoom step that read as a cut rather than a slide.
        //
        // Averaging also keeps the island's outline from staircasing, which is
        // what the wash was originally for: a block half land and half sea
        // comes out between the two of its own accord.
        let fill = block.fill;
        return Some(Patch {
            fill,
            bloom,
            slope: summary.slope(cx, cy, lod),
        });
    }
    let (base, open) = ground_at(world, style, cx, cy)?;
    let wet = open.is_some();
    let seen = world.explored(cx, cy);
    let fill = if seen { base } else { shadowed(base) };
    // Only tiles whose flowers are actually in blossom this month carry the
    // bloom cue; off-season sites read bare.
    let bloom = world
        .flowers(cx, cy)
        .filter(|f| seen && f.in_bloom(month))
        .map(|f| {
            let (r, g, b) = f.species.color();
            // What is actually left on the patch, as a share of what it holds
            // when full. Whichever of the two the plant trades in: a poppy
            // offers no nectar at all and a leatherwood barely any pollen, so
            // taking the larger keeps a patch from reading as stripped merely
            // because it never had one of them to give.
            let share = |have: f32, full: f32| if full > 0.0 { have / full } else { 0.0 };
            let standing = share(f.nectar, f.max_nectar)
                .max(share(f.pollen, f.max_pollen))
                .clamp(0.0, 1.0);
            // How much of the tile is in flower: how thickly the patch grows,
            // tempered by the season. A patch out of its window but still
            // holding forage is kept visible by `standing` — that is forage the
            // player can send bees to, so the map has to show it.
            let vigour = (f.density * f.species.bloom(month).max(standing)).clamp(0.0, 1.0);
            let stand = flower::Stand {
                species: f.species,
                vigour,
                standing,
            };
            (stand, Color32::from_rgb(r, g, b))
        });
    // Central differences through the tile. Water is left flat: the sea has no
    // relief to shade, and shading the elevation world-gen happened to leave
    // under it would ripple the ocean like a ploughed field.
    let slope = if wet {
        (0.0, 0.0)
    } else {
        (
            (height_at(world, cx + 1, cy) - height_at(world, cx - 1, cy)) * 0.5,
            (height_at(world, cx, cy + 1) - height_at(world, cx, cy - 1)) * 0.5,
        )
    };
    Some(Patch { fill, bloom, slope })
}

/// Everything the far-out lattice mesh is made of, as one comparable value.
///
/// Zoomed out, every cell comes from [`MapSummary`] and nothing else: the
/// pyramid's own version covers the ground colour, the relief, the bloom wash
/// and the month, including the fog of war lifting as bees fly, because all of
/// those reach the drawing only by being summarised first.
#[derive(Clone, Copy, PartialEq, Eq)]
struct LatticeKey {
    /// Which state of the pyramid. See [`MapSummary::version`].
    summary: u64,
    /// The hour's light, quantised to below one level of colour. See
    /// [`Sun::key`].
    sun: (u32, i32, i32),
    /// Where the camera is, how far out, and how the window is shaped —
    /// together, exactly which hexes land on which pixels.
    cam: (u32, u32),
    size: u32,
    rect: (u32, u32, u32, u32),
    /// Follows from `size` and the window today, but they are separate inputs
    /// to the mesh, so they are separate parts of the key.
    lod: i32,
    draw_size: u32,
    /// The month, which the pyramid is built for but which also reaches the
    /// drawing through `sample_patch`'s own bloom test.
    month: Month,
    /// The map's extent, which clamps the drawn window.
    dims: (i32, i32),
}

impl LatticeKey {
    #[allow(clippy::too_many_arguments)]
    fn of(
        summary: &MapSummary,
        rect: Rect,
        cam: Vec2,
        size: f32,
        lod: i32,
        month: Month,
        sun: &Sun,
        world: &World,
        draw_size: f32,
    ) -> Self {
        Self {
            summary: summary.version(),
            sun: sun.key(),
            cam: (cam.x.to_bits(), cam.y.to_bits()),
            size: size.to_bits(),
            rect: (
                rect.left().to_bits(),
                rect.top().to_bits(),
                rect.right().to_bits(),
                rect.bottom().to_bits(),
            ),
            lod,
            draw_size: draw_size.to_bits(),
            month,
            dims: (world.w, world.h),
        }
    }
}

type LatticeCache = super::cache::Cache<LatticeKey, Mesh>;

/// Where the far-out lattice mesh lives between frames.
fn lattice_cache_id() -> egui::Id {
    egui::Id::new("overworld_lattice_cache")
}

/// One cell of the drawn lattice, worked out but not yet drawn: where it is on
/// screen, the colour its ground and blossom wash come to, the shading
/// gradient across it, and the stand (if any) standing on it.
type LatticeCell = (Pos2, Color32, Vec2, Option<(flower::Stand, Color32)>);

/// The radius tile `(x, y)`'s blossom glyph is drawn at, in a hex `cell`
/// points across: a little different tile to tile, so a field is not a decal
/// sheet of identical stamps.
fn flower_radius(x: i32, y: i32, cell: f32) -> f32 {
    cell * (0.33 + 0.12 * super::terrain::jitter(x, y, 0x01EA_F1E5))
}

/// Where the foragers working `tile` sit on screen: over the blossoms its
/// glyph draws when it draws them (`flowers`), and otherwise — water, or a
/// glyph too small to draw — about the middle of the tile.
#[allow(clippy::too_many_arguments)]
fn forage_patch(
    world: &World,
    summary: &MapSummary,
    style: GroundStyle,
    view: &HexView,
    size: f32,
    month: Month,
    tile: (i32, i32),
    flowers: bool,
) -> super::map_bees::Patch {
    let c = view.tile_center(tile.0, tile.1);
    let bloom = flowers
        .then(|| sample_patch(world, summary, style, tile.0, tile.1, 1, month))
        .flatten()
        .and_then(|p| p.bloom);
    match bloom {
        Some((stand, _)) => {
            let r = flower_radius(tile.0, tile.1, size);
            let heads = flower::heads(c, r, stand, flower::tile_rot(tile.0, tile.1));
            super::map_bees::Patch::new(heads.iter().map(|h| (h.at, h.r)), size)
        }
        None => super::map_bees::Patch::new([(c, size * 0.35)], size),
    }
}

/// One cell of the drawn lattice, or `None` for a cell that is off the map or
/// off the screen. See [`LatticeCell`].
///
/// Shared between the two draw paths rather than written twice. Close in, each
/// cell also earns an outline and a blossom mark; zoomed out it earns neither
/// (see [`Detail`]), so the far lattice is nothing but these fills — which is
/// what lets the far view be cached whole.
#[allow(clippy::too_many_arguments)]
fn lattice_cell(
    world: &World,
    summary: &MapSummary,
    view: &HexView,
    cull: Rect,
    relief: &Relief,
    style: GroundStyle,
    cx: i32,
    cy: i32,
    lod: i32,
    month: Month,
) -> Option<LatticeCell> {
    let patch = sample_patch(world, summary, style, cx, cy, lod, month)?;
    let mut fill = patch.fill;
    let petals = patch.bloom;
    // The land is the stand, so the land carries the species'
    // colour — at every zoom, not only once the tiles are too small
    // to mark. A flowering tile is washed toward its blossom colour
    // and the blossom glyph is then drawn on top of it. This used to
    // be an either/or, with close zooms instead stamping a filled
    // canopy silhouette under the flower; on a hexagonal map that
    // read as a second, smaller tile drawn inside the first.
    //
    // How hard it washes has to follow how much of the block is
    // actually in blossom, or the map changes colour as you zoom: a
    // block holding one flowering tile in 256 was being tinted
    // exactly as strongly as a field in full bloom, so country that
    // read green tile-by-tile turned cream the moment the tiles
    // merged. The square root keeps a small patch visible from a
    // distance — the point of showing it at all — while letting a
    // full field reach the same strength it has close up.
    //
    // The wash is toward the species' own colour, not toward a pale
    // blossom white: washing to white bleached a whole island of
    // mixed country to one shade of cream at the far zoom, which
    // hid the very terrain the relief is there to show.
    if let Some((stand, col)) = petals {
        let wash = stand.vigour.clamp(0.0, 1.0).powf(0.75) * BLOOM_WASH;
        fill = lerp(fill, col, wash);
    }
    // The coarse lattice is a hex grid in its own right — columns
    // `lod · COL_STEP` apart, odd ones half a coarse row lower — so
    // its hexes tile exactly as the fine ones do.
    let wx = cx as f32 * lod as f32 * hex::COL_STEP;
    let wy = (cy as f32 + 0.5 * (cx & 1) as f32) * lod as f32;
    let c = view.to_screen(vec2(wx, wy));
    if !cull.contains(c) {
        return None;
    }
    // Light the ground: shade it for the lie of the land, then
    // give it the hour's own colour.
    let (dzdx, dzdy) = patch.slope;
    // Shaded for the lie of the land. The hour's own light is laid
    // on afterwards — over the blossoms too, in one pass across the
    // finished meshes, so a field and the flowers standing in it
    // are lit by the same sun instead of only the ground dimming
    // at dusk.
    let fill = scale(fill, relief.shade(dzdx, dzdy));
    // The same slope, as a shading gradient *across* the hexagon,
    // so neighbouring tiles blend into one hillside instead of
    // reading as a staircase of flat chips. Capped, or a cliff
    // turns one tile into a black-and-white wedge.
    let tilt = vec2(
        (-dzdx * TILT).clamp(-0.14, 0.14),
        (-dzdy * TILT).clamp(-0.14, 0.14),
    );
    Some((c, fill, tilt, petals))
}

/// The two caches of the zoomed-out map, which are only ever used together.
///
/// Both hold colour rather than tiles, so both have to be told when a render
/// setting changes as well as when the world does.
pub struct MapCaches<'a> {
    pub overview: &'a mut MapOverview,
    pub summary: &'a mut MapSummary,
}

/// How busy a congregation area is at `time_of_day` (0 = midnight), 0..=1:
/// drones fly from late morning, most thickly from 13:00 to 16:00, and are
/// home by 18:00 — the test map's pinned area too.
pub(super) fn drone_flight(time_of_day: f32) -> f32 {
    let h = time_of_day * 24.0;
    let rise = ((h - 11.0) / 2.0).clamp(0.0, 1.0);
    let fall = ((18.0 - h) / 2.0).clamp(0.0, 1.0);
    rise.min(fall)
}

/// A swarm hanging on the map: a teardrop cluster of bees under a bough at
/// `p`, `r` across at its widest, with a few scouts circling it.
fn draw_swarm(painter: &egui::Painter, p: egui::Pos2, r: f32, time: f32) {
    let dark = Color32::from_rgb(60, 40, 12);
    let bark = Color32::from_rgb(96, 70, 44);
    let top = p + egui::vec2(0.0, -r * 0.85);
    painter.line_segment(
        [
            top + egui::vec2(-r * 1.2, -r * 0.12),
            top + egui::vec2(r * 1.2, r * 0.1),
        ],
        Stroke::new((r * 0.24).max(1.5), bark),
    );
    painter.line_segment(
        [
            top + egui::vec2(r * 0.55, r * 0.05),
            top + egui::vec2(r * 0.95, -r * 0.35),
        ],
        Stroke::new((r * 0.12).max(1.0), bark),
    );
    // Pointed where it grips the bough, full and round below.
    let c = p + egui::vec2(0.0, r * 0.25);
    let hh = r * 1.1;
    let outline: Vec<egui::Pos2> = (0..20)
        .map(|i| {
            let a = i as f32 / 20.0 * std::f32::consts::TAU;
            let down = (1.0 - a.cos()) * 0.5;
            egui::pos2(
                c.x + r * 0.78 * a.sin() * (0.35 + 0.65 * down.sqrt()),
                c.y - hh * a.cos(),
            )
        })
        .collect();
    painter.add(Shape::convex_polygon(
        outline,
        Color32::from_rgb(200, 146, 52),
        Stroke::new((r * 0.1).max(1.0), dark),
    ));
    // Close in, the cluster is bees: staggered rows of striped bodies,
    // the outer ones breaking its outline into lumps.
    if r >= 5.0 {
        let br = r * 0.2;
        let rows = 6;
        for row in 0..rows {
            let v = (row as f32 + 0.5) / rows as f32;
            let y = c.y - hh * 0.6 + v * hh * 1.5;
            let a = ((c.y - y) / hh).clamp(-1.0, 1.0).acos();
            let half = r * 0.78 * a.sin() * (0.35 + 0.65 * ((1.0 - a.cos()) * 0.5).sqrt());
            let n = ((half * 2.0 / (br * 1.7)).round() as usize).max(1);
            for k in 0..n {
                let u = if n == 1 {
                    0.5
                } else {
                    k as f32 / (n - 1) as f32
                };
                let x = c.x - half + 2.0 * half * u + if row % 2 == 1 { br * 0.4 } else { 0.0 };
                let tone = if (row + k) % 3 == 0 { 0.8 } else { 1.0 };
                let body = Color32::from_rgb(
                    (214.0 * tone) as u8,
                    (156.0 * tone) as u8,
                    (56.0 * tone) as u8,
                );
                let at = egui::pos2(x, y);
                painter.circle_filled(at, br, body);
                painter.line_segment(
                    [
                        at + egui::vec2(-br * 0.7, 0.0),
                        at + egui::vec2(br * 0.7, 0.0),
                    ],
                    Stroke::new(br * 0.45, dark),
                );
            }
        }
    }
    for i in 0..3 {
        let a = time * (1.3 + 0.4 * i as f32) + i as f32 * 2.1;
        let at = c + egui::vec2(a.cos() * r * 1.35, a.sin() * r * 0.8);
        painter.circle_filled(at, (r * 0.08).max(0.8), Color32::from_rgb(230, 180, 60));
    }
}

/// How long ago a wild colony or swarm was seen, under its marker: "today",
/// "3d ago". Only drawn close enough in for the text to fit.
fn seen_label(painter: &egui::Painter, at: egui::Pos2, seen: &Sighting, now: u64, size: f32) {
    if size < 7.0 {
        return;
    }
    let font = egui::FontId::proportional((size * 0.7).clamp(9.0, 13.0));
    let text = seen.ago_short(now);
    let stale = seen.days_ago(now) >= 3;
    let col = if stale {
        Color32::from_gray(185)
    } else {
        Color32::WHITE
    };
    painter.text(
        at + egui::vec2(1.0, 1.0),
        egui::Align2::CENTER_TOP,
        &text,
        font.clone(),
        Color32::from_black_alpha(200),
    );
    painter.text(at, egui::Align2::CENTER_TOP, text, font, col);
}

/// Draw the overworld. `cam` is the world-space point shown at screen centre,
/// `size` is the hex radius in pixels (the zoom level) and `sub_tick` is how far
/// (0..1) the wall clock has advanced toward the next simulation tick, used to
/// interpolate flying bees so they glide smoothly between ticks even at low
/// speeds.
pub fn draw_overworld(
    ui: &mut egui::Ui,
    app: &App,
    maps: &mut MapCaches<'_>,
    settings: Settings,
    cam: Vec2,
    size: f32,
    sub_tick: f32,
) -> Overworld {
    let MapCaches { overview, summary } = maps;
    let time = ui.input(|i| i.time);
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click_and_drag());
    let rect = resp.rect;

    // The flat-top, offset hex transform for this frame; `cam` is shown centred.
    let view = HexView::new(rect.center(), cam, size);

    let world = &app.world;
    let cull = rect.expand(size * 2.0);
    // Which hexes the viewport covers, clipped to the map. The Tasmania map is
    // millions of tiles, so only this window is ever visited.
    let (bx0, by0, bx1, by1) = view.visible_bounds(rect);
    let x0 = bx0.max(0);
    let y0 = by0.max(0);
    let x1 = bx1.min(world.w - 1);
    let y1 = by1.min(world.h - 1);
    let visible = ((x1 - x0 + 1).max(0) as i64) * ((y1 - y0 + 1).max(0) as i64);

    // Level of detail. Rather than giving up on hexagons the moment they get
    // small, zooming out merges them: `lod × lod` tiles are drawn as a single
    // coarse hexagon in their blended colour, on a hex lattice of the same
    // shape. The world stays a honeycomb all the way out — it simply loses
    // resolution, the way a map does — instead of flipping to a flat picture.
    //
    // `lod` is whichever is coarser: enough to keep a drawn hex readable, or
    // enough to keep the frame's hex count inside [`HEX_BUDGET`] (which is what
    // makes this safe on a huge viewport, where the same zoom shows far more).
    let lod = lod_for(size, visible);
    let cell = size * lod as f32;

    // The outline only earns its keep once hexes are big enough to see it, and
    // only while each one still *is* a tile: at small sizes it is invisible and
    // doubles the shape count, and on the merged lattice it would outline
    // clumps rather than cells. Both cases drop it.
    //
    // Note the test is on `size` (pixels per tile), not on `cell` (pixels per
    // drawn hexagon). Those are the same until tiles merge, after which `cell`
    // jumps back up — which is exactly how detail used to reappear on the way
    // out. Every per-tile cue below is gated the same way, so the map loses
    // detail steadily as it zooms out and never regains it.
    let detail = detail_for(size, lod);
    // The hexes used to be ruled off in near-black, which drew a hard graph-
    // paper lattice over the country and was the loudest thing on the map. The
    // grid is still worth showing up close — it is the unit the player moves
    // and forages in — but as a hairline shadow between cells, not a cage.
    let edge = if detail.edge {
        Stroke::new(
            (cell * 0.035).max(0.5),
            Color32::from_rgba_unmultiplied(16, 24, 26, 40),
        )
    } else {
        Stroke::NONE
    };

    // The hour's own light. Made before anything is painted because the sea
    // beyond the map's edge has to be lit by it too.
    let sun = Sun::new(app.clock.sun_elevation());

    // The backdrop is the sea the map's own unexplored deep water is drawn as
    // (`OCEAN` is held equal to it by a test in `palette`), so panning off the
    // island runs on into more unknown ocean instead of stopping at a visible
    // rim. It has to take the hour's light exactly as the grid's own tiles do,
    // or the two agree by day and part company after dark — which drew a bright
    // edge down the side of the world at night. The raster branch is the one
    // exception: it lays a single night scrim over everything afterwards, so
    // its backdrop must go down unlit and be dimmed along with the picture.
    let backdrop = if lod > MAX_LOD {
        OCEAN
    } else {
        sun.apply(OCEAN)
    };
    painter.rect_filled(rect, 0.0, backdrop);

    if lod > MAX_LOD {
        // Beyond this the mosaic is coarser than the cached raster of the whole
        // map, which averages the ground properly, so blit that single quad
        // instead. Only a viewport far larger than any real screen, or a map far
        // larger than Tasmania, gets here. The texture is laid out on the hex
        // grid's own world space, one texel per hex, so `[0, span]` maps
        // corner-to-corner onto exactly the ground the hexes would cover.
        let (tex, (span_w, span_h)) =
            overview.texture(ui.ctx(), world, settings.ground_style, app.clock.month());
        // The raster's first texel is hex (0, 0), whose *centre* sits at world
        // origin, so the quad starts half a cell up and to the left of it.
        let o = vec2(hex::COL_STEP * 0.5, 0.5);
        let a = view.to_screen(vec2(0.0, 0.0) - o);
        let b = view.to_screen(vec2(span_w, span_h) - o);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex, Rect::from_two_pos(a, b), uv, Color32::WHITE);
        // The raster is baked at full daylight, so it needs the night laid over
        // it. The hex path below colours each tile by the hour instead, which
        // is finer than a flat scrim can be.
        overlay::day_night(&painter, rect, app.clock.light());
    } else {
        let month = app.clock.month();
        // The fixed north-west lamp the relief is shaded by. Coarse cells
        // average a whole block of country, so their slopes are gentler than
        // any single tile's — the shading is leaned on harder to compensate,
        // and harder again the coarser the level read, which keeps the island
        // looking like the same island at every zoom.
        let relief =
            Relief::exaggerated(super::summary::relief_strength(lod), settings.exaggeration);
        if lod > 1 {
            // Coarse cells read the cached pyramid rather than the tiles under
            // them, so bring it up to date first — a band at a time, on a timer.
            summary.refresh(world, settings.ground_style, month);
        } else {
            // Close in the pyramid isn't drawn, so build it ahead a band a
            // frame for the next zoom-out, rather than all in that frame.
            summary.prewarm(world, settings.ground_style, month);
        }
        // Outlined hexes are inset slightly so the dark edges read as separate
        // cells. Without outlines that inset would instead open hairline seams
        // of background between neighbours — a dark lattice that swallows the
        // terrain colour just as the hexes get small — so unoutlined hexes are
        // drawn a touch oversized and tile solidly.
        let draw_size = if edge == Stroke::NONE {
            cell * 1.02
        } else {
            cell * 0.98
        };
        // Fills and blossoms each go into one mesh: a wide view can hold tens of
        // thousands of hexes, and a handful of flat triangles apiece is what
        // keeps that affordable where per-shape polygons and circles would not.
        let terrain_cull = rect.expand(cell * 2.0);
        let mut fills = Mesh::default();
        let mut blossoms = Mesh::default();
        // Tile outlines are collected rather than painted as they are met, so
        // they can be laid over the single batched fill mesh afterwards —
        // painting them inside the loop would bury them under it.
        let mut edges: Vec<Shape> = Vec::new();
        // Coarse lattice indices covering the visible window (one extra ring to
        // cover the half-cell stagger and partly-visible edge cells).
        let (cx0, cy0) = (x0 / lod - 1, y0 / lod - 1);
        let (cx1, cy1) = ((x1 / lod) + 1, (y1 / lod) + 1);
        // Zoomed out, the lattice is the whole of what this loop produces:
        // `Detail` withholds every per-tile cue the moment tiles merge, so
        // there are no outlines and no blossom marks, only fills. That is what
        // makes the far view cacheable whole — and it is the view that costs
        // most, because a merged cell covers `lod²` tiles and so the window
        // holds as many hexagons as the budget allows however far out you go.
        //
        // Close in it is not cached, deliberately. At `lod == 1` each tile's
        // fill is washed toward its species' colour by how much forage is
        // standing on it, and that moves every tick as bees work the patch and
        // it regrows. `World`'s own row stamps cannot help: they are stamped
        // for a patch's *look* — which blossom, and whether it reads as in
        // flower at all — precisely because the levels underneath move
        // constantly. A cache keyed on them would freeze a flow.
        let coarse = if lod > 1 {
            let key = LatticeKey::of(summary, rect, cam, size, lod, month, &sun, world, draw_size);
            let mut cache: LatticeCache =
                ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(lattice_cache_id())));
            let build = || {
                let mut mesh = Mesh::default();
                for cy in cy0..=cy1 {
                    for cx in cx0..=cx1 {
                        if let Some((c, fill, tilt, _)) = lattice_cell(
                            world,
                            summary,
                            &view,
                            terrain_cull,
                            &relief,
                            settings.ground_style,
                            cx,
                            cy,
                            lod,
                            month,
                        ) {
                            super::hex::hex_mesh_tilted(&mut mesh, c, draw_size, fill, tilt);
                        }
                    }
                }
                // The hour's light, laid over the finished lattice in one pass
                // — and baked into what is cached, because the sun's own state
                // is part of the key.
                for v in &mut mesh.vertices {
                    v.color = sun.apply(v.color);
                }
                mesh
            };
            let mesh = cache.get_or_build(&key, build, super::cache::mesh_digest);
            ui.data_mut(|d| d.insert_temp(lattice_cache_id(), cache));
            Some(mesh)
        } else {
            None
        };
        // Close in, each cell is built and drawn here. Zoomed out the whole
        // lattice came out of the cache above and this loop does not run at all.
        if coarse.is_none() {
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    let Some((c, fill, tilt, petals)) = lattice_cell(
                        world,
                        summary,
                        &view,
                        terrain_cull,
                        &relief,
                        settings.ground_style,
                        cx,
                        cy,
                        lod,
                        month,
                    ) else {
                        continue;
                    };
                    super::hex::hex_mesh_tilted(&mut fills, c, draw_size, fill, tilt);
                    if edge != Stroke::NONE {
                        edges.push(super::hex::hex_outline_flat(c, draw_size, edge));
                    }
                    if let Some((stand, col)) = petals.filter(|_| detail.mark) {
                        if detail.flower {
                            // Room for petals: draw the species' own blossom in the
                            // middle of its tile, sized to sit inside it with
                            // ground showing around it, and softened onto the
                            // terrain it stands on.
                            //
                            // Centred, deliberately. The blossom used to be nudged
                            // off-centre so that a field did not read as a decal
                            // sheet of identical stamps — which was the right call
                            // while a canopy silhouette filled the tile and the
                            // blossom only had to sit somewhere within it. With the
                            // canopy gone the glyph is the only thing in the tile,
                            // and a lone mark set off-centre does not read as a
                            // flower that happened to come up there; it reads as a
                            // mark that has slipped. The variety now comes from
                            // size and from `tile_rot`, neither of which can look
                            // like a mistake.
                            let r = flower_radius(cx, cy, cell);
                            flower::add(&mut blossoms, c, r, stand, flower::tile_rot(cx, cy), fill);
                        } else {
                            // Too small for petals, but the dot can still carry how
                            // much is on offer: a thin or worked-over patch makes a
                            // smaller mark than a field in full flow.
                            let weight =
                                (0.55 + 0.45 * stand.vigour) * (0.7 + 0.3 * stand.standing);
                            painter.circle_filled(
                                c,
                                (cell * 0.22 * weight).max(1.0),
                                sun.apply(col),
                            );
                        }
                    }
                }
            }
        }
        if let Some(mesh) = coarse {
            painter.add(Shape::mesh(mesh));
        } else if !fills.is_empty() {
            for v in &mut fills.vertices {
                v.color = sun.apply(v.color);
            }
            painter.add(Shape::mesh(fills));
        }
        if !edges.is_empty() {
            painter.extend(edges);
        }
        if !blossoms.is_empty() {
            // One sweep of the hour's light over every blossom vertex: cheaper
            // than lighting each petal as it is built, and it guarantees the
            // flowers and the ground they stand on agree about the time of day.
            for v in &mut blossoms.vertices {
                v.color = sun.apply(v.color);
            }
            painter.add(Shape::mesh(blossoms));
        }
    }

    // Hive moves: a dashed route while booked, a solid one with the vehicle
    // along it once on the road (ROADMAP §8).
    for mv in &app.moves {
        let (a, b) = (app.apiaries[mv.from].pos, app.apiaries[mv.to].pos);
        let (a, b) = (view.tile_center(a.0, a.1), view.tile_center(b.0, b.1));
        let col = Color32::from_rgb(255, 196, 90);
        let w = (size * 0.12).max(1.5);
        if mv.on_road() {
            painter.line_segment([a, b], Stroke::new(w, col));
            let at = a + (b - a) * mv.progress(app.clock.tick);
            painter.text(
                at,
                egui::Align2::CENTER_CENTER,
                "🚚",
                egui::FontId::proportional((size * 1.2).max(12.0)),
                Color32::WHITE,
            );
        } else {
            painter.extend(Shape::dashed_line(
                &[a, b],
                Stroke::new(w, col),
                (size * 0.6).max(4.0),
                (size * 0.4).max(3.0),
            ));
        }
    }

    // Drone congregation areas: a swirl of drones over open ground on spring
    // and summer afternoons, thickest where the colonies around are filling
    // toward swarming (ROADMAP §11). Cosmetic, and only over explored ground.
    {
        let tod = app.clock.time_of_day();
        {
            let dot = (size * 0.07).max(1.0);
            for dca in &app.congregations {
                let flight = drone_flight(tod);
                if flight <= 0.0 {
                    continue;
                }
                let c = view.tile_center(dca.pos.0, dca.pos.1);
                if !cull.contains(c) || !app.world.explored(dca.pos.0, dca.pos.1) {
                    continue;
                }
                let n = (dca.drones * 10.0 * flight).round().clamp(0.0, 60.0) as u64;
                let alpha = (120.0 + 100.0 * flight) as u8;
                let col = Color32::from_rgba_unmultiplied(40, 28, 12, alpha);
                for i in 0..n {
                    let mut st =
                        i.wrapping_mul(0x9E37_79B9) ^ ((dca.pos.0 as u64) << 20) ^ dca.pos.1 as u64;
                    let mut u = || crate::sim::flora::splitmix(&mut st) as f32 / u32::MAX as f32;
                    let (r0, ph, sp, tilt) = (u(), u(), u(), u());
                    let rr = size * (0.4 + 1.6 * r0);
                    let a = std::f32::consts::TAU * ph + time as f32 * (1.5 + 2.5 * sp);
                    let off = egui::vec2(a.cos() * rr, a.sin() * rr * (0.45 + 0.3 * tilt));
                    painter.circle_filled(c + off, dot, col);
                }
            }
        }
    }

    // Wild colonies, swarms and bait hives the player knows of, and dotted
    // lines out to the jobs booked (ROADMAP §12). A colony or swarm is drawn
    // where it was last seen, so one that has died or flown stays a ghost
    // until somebody looks again.
    {
        let r = (size * 0.38).max(2.5);
        for j in &app.jobs {
            let Some(base) = app.apiaries.get(j.base) else {
                continue;
            };
            let a = view.tile_center(base.pos.0, base.pos.1);
            let b = view.tile_center(j.at.0, j.at.1);
            if !cull.contains(a) && !cull.contains(b) {
                continue;
            }
            painter.extend(Shape::dotted_line(
                &[a, b],
                Color32::from_rgb(150, 220, 140),
                (size * 0.5).max(4.0),
                (size * 0.06).max(1.0),
            ));
        }
        for c in &app.wild.colonies {
            let p = view.tile_center(c.pos.0, c.pos.1);
            if c.seen.is_none() || !cull.contains(p) || !app.world.explored(c.pos.0, c.pos.1) {
                continue;
            }
            painter.circle_filled(p, r, Color32::from_rgb(92, 60, 30));
            painter.circle_stroke(p, r, Stroke::new(1.5, Color32::from_rgb(240, 190, 70)));
            painter.circle_filled(p, r * 0.4, Color32::from_rgb(240, 190, 70));
            if let Some(seen) = c.seen {
                seen_label(
                    &painter,
                    p + egui::vec2(0.0, r * 1.2),
                    &seen,
                    app.clock.tick,
                    size,
                );
            }
        }
        for b in &app.wild.baits {
            let p = view.tile_center(b.pos.0, b.pos.1);
            if !cull.contains(p) {
                continue;
            }
            let rect = egui::Rect::from_center_size(p, egui::vec2(r * 1.6, r * 1.6));
            let fill = if b.seen_full {
                Color32::from_rgb(240, 190, 70)
            } else {
                Color32::from_rgb(170, 150, 120)
            };
            painter.rect_filled(rect, 1.0, fill);
            painter.rect_stroke(
                rect,
                1.0,
                Stroke::new(1.0, Color32::from_rgb(60, 40, 12)),
                egui::StrokeKind::Outside,
            );
        }
        for s in &app.wild.swarms {
            let p = view.tile_center(s.pos.0, s.pos.1);
            if s.seen.is_none() || !cull.contains(p) {
                continue;
            }
            draw_swarm(&painter, p, r, time as f32);
            if let Some(seen) = s.seen {
                seen_label(
                    &painter,
                    p + egui::vec2(0.0, r * 1.6),
                    &seen,
                    app.clock.tick,
                    size,
                );
            }
        }
    }

    // Apiary markers (the selected one highlighted) and their bees.
    // Two hex radii a tile is a little more than the true spacing, so the
    // margin errs on the side of watching.
    let watch = rect.expand(size * 2.0 * WATCH_RANGE_TILES as f32);
    let mut watched = Vec::new();
    let mut bees = super::map_bees::MapBees::new(ui.ctx(), size, time as f32);
    let mut bee_id = 0u32;
    let mut patches = Patches {
        world,
        summary,
        style: settings.ground_style,
        view: &view,
        size,
        month: app.clock.month(),
        flowers: detail.flower,
        made: HashMap::new(),
    };
    let now = time as f32;
    // Painted after the bees: the boxes are what the player looks for and
    // clicks, and a bee at the entrance goes in rather than over the lid.
    let mut yards: Vec<(Yard, bool)> = Vec::new();
    for (i, ap) in app.apiaries.iter().enumerate() {
        let c = view.tile_center(ap.pos.0, ap.pos.1);
        if lod == 1 && watch.contains(c) {
            watched.push(i);
        }
        let selected = i == app.sel_apiary;
        let yard = Yard::new(c, size, ap.hives.iter().filter(|h| h.pos == ap.pos).count());
        if cull.contains(c) {
            yards.push((yard, selected));
        }

        let mut in_yard = 0;
        for hive in &ap.hives {
            // A hive that ends up on a tile of its own (rather than sharing the
            // apiary's) is drawn as a box of its own there; the rest stand in
            // the apiary's row, and each hive's bees come and go by its own
            // entrance.
            let door = if hive.pos != ap.pos {
                let hc = view.tile_center(hive.pos.0, hive.pos.1);
                let own = Yard::new(hc, size, 1);
                let door = own.entrance(0);
                if cull.contains(hc) {
                    yards.push((own, selected));
                }
                door
            } else {
                in_yard += 1;
                yard.entrance(in_yard - 1)
            };

            for bee in &hive.bees {
                // A bee is simply drawn where the simulation has it: world space
                // is shared, so a resting forager sits on its apiary marker or
                // the flower it is working, and a flight is the straight line
                // the sim flew. A flying bee's exact sub-tick position is
                // reconstructed from the sim's own trajectory (it moves by
                // `from.lerp(to, progress)` each tick), advanced by `sub_tick`
                // so it glides between ticks.
                bee_id = bee_id.wrapping_add(1);
                if !on_map(forager_key(bee)) {
                    continue;
                }
                let (bc, heading, flying) = match bee.state {
                    // Bees at home are inside the box, out of sight; skipping them
                    // keeps a big operation from painting tens of thousands of dots
                    // stacked on the apiary marker every frame.
                    BeeState::InHive { .. }
                    | BeeState::Unloading { .. }
                    | BeeState::HoldingWater => {
                        continue;
                    }
                    BeeState::Traveling {
                        from,
                        to,
                        depart,
                        arrive,
                        purpose,
                    } => {
                        let denom = (arrive.saturating_sub(depart)).max(1) as f64;
                        let elapsed =
                            app.clock.tick.saturating_sub(depart) as f64 + sub_tick as f64;
                        let f = (elapsed / denom).clamp(0.0, 1.0) as f32;
                        let mut a = view.to_screen(vec2(from.x, from.y));
                        let mut b = view.to_screen(vec2(to.x, to.y));
                        let me = forager_key(bee);
                        // The sim flies tile centre to tile centre. Drawn, a
                        // flight leaves from and lands at the very spot she is
                        // drawn at either end — her own hive's entrance, her
                        // own perch on the flower — so she neither snaps
                        // across a tile on landing nor joins a crowd ruled
                        // along one line between two centres.
                        let home = |p: Vec2| {
                            let t = hex::hex_at(crate::geometry::Vec2::new(p.x, p.y));
                            let c = hex::center(t.0, t.1);
                            ((c.x - p.x).abs() + (c.y - p.y).abs() < 1e-4).then_some(t)
                        };
                        let (fa, fb) = (vec2(from.x, from.y), vec2(to.x, to.y));
                        let ends = [(fa, &mut a, None), (fb, &mut b, Some(purpose))];
                        for (w, end, purpose) in ends {
                            let Some(t) = home(w) else { continue };
                            if t == hive.pos {
                                *end = door;
                            } else if bees.wanders() && cull.contains(*end) {
                                let water = matches!(
                                    purpose,
                                    Some(Purpose::ToWater { .. })
                                        | Some(Purpose::ToFlower {
                                            kind: Resource::Water,
                                            ..
                                        })
                                );
                                *end = patches.get(t, water).place(me, now).0;
                            }
                        }
                        super::map_bees::bowed(a, b, f, me)
                    }
                    // Working a patch: about its blossoms, sitting on one and
                    // hopping to the next.
                    BeeState::Gathering { tile, kind, .. }
                        if bees.wanders() && cull.contains(view.tile_center(tile.0, tile.1)) =>
                    {
                        patches
                            .get(tile, kind == Resource::Water)
                            .place(forager_key(bee), now)
                    }
                    // Settled on a flower or the yard, facing wherever.
                    _ => (
                        view.to_screen(vec2(bee.pos.x, bee.pos.y)),
                        (bee_id as f32 * 2.399) % std::f32::consts::TAU,
                        false,
                    ),
                };
                if cull.contains(bc) {
                    bees.add(super::map_bees::MapBee {
                        at: bc,
                        heading,
                        flying,
                        wild: false,
                        id: bee_id,
                    });
                }
            }
        }
    }
    // Wild colonies' and taken bait hives' foragers, out to what is in bloom
    // nearby and home again
    // (ROADMAP §12). Cosmetic: the sim forages for them in bulk.
    let reach = cull.expand(size * WILD_TRIP_REACH as f32 * 2.0);
    for t in wild_trips(app, |p| reach.contains(view.tile_center(p.0, p.1))) {
        let (a, b) = (
            view.tile_center(t.from.0, t.from.1),
            view.tile_center(t.to.0, t.to.1),
        );
        let trip = time as f32 * t.speed + t.phase;
        if !t.launched(app, trip) {
            continue;
        }
        let (at, flying, toward) = t.leg(trip.fract());
        let (at, heading, flying) = if bees.wanders() && cull.contains(b) {
            // At the far end she works the patch like any other forager, and
            // her flights there and back end and start on the very flower she
            // sits on rather than the middle of the tile.
            let patch = patches.get(t.to, false);
            if !flying {
                patch.place(t.id, time as f32)
            } else {
                // The wall time she landed (or will land) and took off.
                let start = (trip.floor() + 0.4 - t.phase) / t.speed;
                let end = (trip.floor() + 0.6 - t.phase) / t.speed;
                let perch = patch.place(t.id, if toward { start } else { end }).0;
                if toward {
                    super::map_bees::bowed(a, perch, at, t.id)
                } else {
                    super::map_bees::bowed(perch, a, 1.0 - at, t.id ^ 1)
                }
            }
        } else if !flying {
            (b, super::map_bees::heading(a, b), false)
        } else if toward {
            super::map_bees::bowed(a, b, at, t.id)
        } else {
            super::map_bees::bowed(b, a, 1.0 - at, t.id ^ 1)
        };
        if !cull.contains(at) {
            continue;
        }
        bees.add(super::map_bees::MapBee {
            at,
            heading,
            flying,
            wild: true,
            id: t.id,
        });
    }
    bees.paint(&painter);
    for (yard, selected) in &yards {
        yard.paint(&painter, *selected);
    }

    // The player's cursor.
    let cur = view.tile_center(app.cursor.0, app.cursor.1);
    if cull.contains(cur) {
        draw_hex_flat(
            &painter,
            cur,
            size * 0.98,
            Color32::TRANSPARENT,
            Stroke::new((size * 0.14).max(1.5), Color32::from_rgb(255, 255, 255)),
        );
    }

    // Weather in front of everything: rain streaks, snow or a fog veil.
    overlay::precip(&painter, rect, app.weather().sky, time);

    // HUD corner: world position of the cursor + its terrain.
    let terr = world
        .get(app.cursor.0, app.cursor.1)
        .map(|t| {
            if world.explored(app.cursor.0, app.cursor.1) {
                t.terrain.name()
            } else {
                "unexplored"
            }
        })
        .unwrap_or("—");
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        format!("cursor ({}, {})  ·  {}", app.cursor.0, app.cursor.1, terr),
        FontId::proportional(14.0),
        Color32::from_rgb(220, 224, 235),
    );

    // The height style is the one that needs a key, because its colours mean
    // an absolute number rather than a kind of ground.
    if settings.ground_style == GroundStyle::Hypsometric {
        draw_height_key(&painter, rect);
    }

    // Hovering a tile shows a little inspection panel that follows the pointer.
    if let Some(p) = resp.hover_pos() {
        let (hx, hy) = view.pick(p);
        overlay::info_box(&painter, p, rect, &tile_info(app, hx, hy));
    }

    // A plain click (not the tail of a drag): a marker selects that apiary,
    // otherwise it moves the cursor to that tile.
    let click_pos = (resp.clicked() && resp.drag_delta() == Vec2::ZERO)
        .then(|| resp.interact_pointer_pos())
        .flatten();
    let hit = (size * 0.6).max(8.0);
    let clicked_apiary = click_pos.and_then(|p| {
        app.apiaries
            .iter()
            .position(|ap| view.tile_center(ap.pos.0, ap.pos.1).distance(p) <= hit)
    });
    let clicked_tile = match (clicked_apiary, click_pos) {
        (None, Some(p)) => Some(view.pick(p)),
        _ => None,
    };
    let right = resp
        .secondary_clicked()
        .then(|| resp.interact_pointer_pos())
        .flatten();
    let menu = menu_for(
        app,
        right.map(|p| (view.pick(p), p)),
        clicked_tile.zip(click_pos),
    );

    Overworld {
        clicked_tile,
        clicked_apiary,
        drag_delta: resp.drag_delta(),
        hover_pos: resp.hover_pos(),
        center: rect.center(),
        watched,
        menu,
    }
}

/// An apiary on the map: its hives standing in rows on the apiary's tile,
/// painted boxes under tin lids seen side-on, the way a yard reads from the
/// road. A small yard shows every hive; a big one shows more boxes in more
/// rows, but fewer than it has (see [`yard_boxes`]) — a sense of how dense
/// the yard is, not a count. A hive on a tile of its own is a yard of one.
#[derive(Clone, Copy)]
struct Yard {
    c: Pos2,
    w: f32,
    h: f32,
    /// Boxes drawn, and how many to a row.
    n: usize,
    per_row: usize,
}

/// The colours hive boxes are painted: white and the pale shades a beekeeper
/// buys whatever is cheap in.
const HIVE_PAINT: [Color32; 4] = [
    Color32::from_rgb(238, 234, 222),
    Color32::from_rgb(234, 214, 150),
    Color32::from_rgb(184, 206, 168),
    Color32::from_rgb(176, 198, 214),
];

/// Most boxes in one row of a yard, and most drawn in all.
const YARD_ROW: usize = 4;
const YARD_MAX: usize = 12;

/// How many boxes a yard of `hives` is drawn with: every hive up to a full
/// row, then more slowly, so a yard of forty still fits its tile while
/// reading as busier than a yard of ten.
fn yard_boxes(hives: usize) -> usize {
    if hives <= YARD_ROW {
        hives.max(1)
    } else {
        let more = 2.0 * ((hives - YARD_ROW) as f32).sqrt();
        (YARD_ROW + more.round() as usize).min(YARD_MAX)
    }
}

impl Yard {
    fn new(c: Pos2, size: f32, hives: usize) -> Self {
        let n = yard_boxes(hives);
        let rows = n.div_ceil(YARD_ROW);
        let per_row = n.div_ceil(rows);
        // A deeper yard packs its boxes a little smaller to stay on its tile.
        let w = (size * if rows > 2 { 0.26 } else { 0.3 }).max(4.0);
        Yard {
            c,
            w,
            h: w * 1.1,
            n,
            per_row,
        }
    }

    fn rows(&self) -> usize {
        self.n.div_ceil(self.per_row)
    }

    /// Where box `k` stands: the middle of its base. Row 0 is at the front;
    /// each row behind stands higher up the screen and half a box over, so
    /// the boxes behind show between the ones in front.
    fn base(&self, k: usize) -> Pos2 {
        let k = k % self.n;
        let (row, col) = (k / self.per_row, k % self.per_row);
        let in_row = (self.n - row * self.per_row).min(self.per_row);
        let gap = self.w * 0.3;
        let span = in_row as f32 * self.w + (in_row - 1) as f32 * gap;
        let shift = if row % 2 == 1 {
            (self.w + gap) * 0.5
        } else {
            0.0
        };
        let x = self.c.x - span * 0.5 + self.w * 0.5 + col as f32 * (self.w + gap) + shift
            - if self.rows() > 1 {
                (self.w + gap) * 0.25
            } else {
                0.0
            };
        // The yard is centred on its tile, front to back.
        let depth = self.h * 0.6;
        let y =
            self.c.y + self.h * 0.45 + depth * (self.rows() - 1) as f32 * 0.5 - depth * row as f32;
        pos2(x, y)
    }

    /// The entrance of the `k`th hive, which its bees use. Hives past the
    /// boxes drawn share the boxes there are.
    fn entrance(&self, k: usize) -> Pos2 {
        self.base(k) - vec2(0.0, self.h * 0.16)
    }

    fn paint(&self, painter: &egui::Painter, selected: bool) {
        let (w, h) = (self.w, self.h);
        let ink = Color32::from_rgb(40, 32, 24);
        let edge = Stroke::new((w * 0.06).max(0.6), ink);
        if selected {
            // A soft ring, not a fill: the yard is what is selected, and it
            // should still look like a yard.
            let r = (0..self.n)
                .map(|k| {
                    let b = self.base(k);
                    (b - self.c)
                        .length()
                        .max((b - vec2(0.0, h) - self.c).length())
                })
                .fold(0.0, f32::max)
                + w * 0.7;
            painter.circle_filled(self.c, r, Color32::from_rgba_unmultiplied(255, 214, 64, 46));
            painter.circle_stroke(
                self.c,
                r,
                Stroke::new((w * 0.14).max(1.2), Color32::from_rgb(255, 214, 64)),
            );
        }
        // Back row first, so the rows in front overlap the ones behind.
        for k in (0..self.n).rev() {
            let b = self.base(k);
            let paint = HIVE_PAINT[(k * 7 + k / self.per_row) % HIVE_PAINT.len()];
            painter.add(Shape::ellipse_filled(
                b + vec2(w * 0.15, 0.0),
                vec2(w * 0.75, h * 0.12),
                Color32::from_black_alpha(60),
            ));
            // Stand, brood box and super, and a tin lid overhanging them.
            let stand = Rect::from_min_max(b + vec2(-w * 0.45, -h * 0.1), b + vec2(w * 0.45, 0.0));
            painter.rect_filled(stand, 0.0, Color32::from_rgb(70, 54, 36));
            let body =
                Rect::from_min_max(b + vec2(-w * 0.5, -h * 0.86), b + vec2(w * 0.5, -h * 0.1));
            painter.rect_filled(body, 0.0, paint);
            // Shade the side away from the light, so the box has a depth.
            let side = Rect::from_min_max(pos2(body.right() - w * 0.22, body.top()), body.max);
            painter.rect_filled(side, 0.0, Color32::from_black_alpha(34));
            let seam = body.top() + body.height() * 0.42;
            painter.line_segment(
                [pos2(body.left(), seam), pos2(body.right(), seam)],
                Stroke::new((w * 0.05).max(0.5), Color32::from_black_alpha(90)),
            );
            painter.rect_stroke(body, 0.0, edge, egui::StrokeKind::Middle);
            let lid = Rect::from_min_max(
                pos2(body.left() - w * 0.08, body.top() - h * 0.14),
                pos2(body.right() + w * 0.08, body.top() + h * 0.02),
            );
            painter.rect_filled(lid, 0.0, Color32::from_rgb(178, 184, 188));
            painter.rect_stroke(lid, 0.0, edge, egui::StrokeKind::Middle);
            let slot = Rect::from_center_size(self.entrance(k), vec2(w * 0.5, (h * 0.08).max(1.0)));
            painter.rect_filled(slot, 0.0, ink);
        }
    }
}

/// One agent in this many is drawn on the map. Each already stands for
/// [`crate::sim::scale::REAL_BEES_PER_AGENT`] bees; drawn one for one, a big
/// colony's foragers smother its flowers in a solid crust of bees.
const MAP_BEE_EVERY: u32 = 4;

/// Whether the bee with [`forager_key`] `key` is one of those drawn: the same
/// ones for life, so none blink in and out.
fn on_map(key: u32) -> bool {
    (key.wrapping_mul(0x85EB_CA6B) >> 16).is_multiple_of(MAP_BEE_EVERY)
}

/// A key that stays with one bee for life, to keep her map wandering her own.
/// Her place in the hive's list will not do: it shifts whenever a bee ahead of
/// her is born or dies, and would send a whole field hopping at once.
fn forager_key(bee: &crate::sim::hive::Bee) -> u32 {
    let k = bee.born.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ bee.dies;
    (k ^ (k >> 32)) as u32
}

/// Each tile being worked this frame, laid out once however many bees are on
/// it.
struct Patches<'a> {
    world: &'a World,
    summary: &'a MapSummary,
    style: GroundStyle,
    view: &'a HexView,
    size: f32,
    month: Month,
    /// Whether the map is drawing flower glyphs at this zoom.
    flowers: bool,
    made: HashMap<(i32, i32), super::map_bees::Patch>,
}

impl Patches<'_> {
    fn get(&mut self, tile: (i32, i32), water: bool) -> &super::map_bees::Patch {
        self.made.entry(tile).or_insert_with(|| {
            forage_patch(
                self.world,
                self.summary,
                self.style,
                self.view,
                self.size,
                self.month,
                tile,
                self.flowers && !water,
            )
        })
    }
}

/// How the band whose top is `HYPSOMETRIC[i]` is named in the key.
///
/// Ranges rather than single edge numbers: a lone number against a swatch
/// leaves it ambiguous whether it labels the band above or below the line.
fn band_label(i: usize) -> String {
    let low = if i == 0 {
        0.0
    } else {
        super::terrain::HYPSOMETRIC[i - 1].0
    };
    let top = super::terrain::HYPSOMETRIC[i].0;
    if top.is_finite() {
        format!("{low:.0}-{top:.0} m")
    } else {
        format!("{low:.0} m +")
    }
}

/// Draw the height key: the ramp as labelled swatches down the right edge.
///
/// Without it a band colour can only be read by comparing it against other
/// bands on screen. That works zoomed out, where most of the ramp is in view,
/// and fails zoomed in, where one band can fill the window and there is
/// nothing left to compare it with. The key is the fixed reference that makes
/// a single colour mean a height on its own.
///
/// Drawn from [`super::terrain::HYPSOMETRIC`] itself, so it cannot disagree with the
/// ground it explains.
fn draw_height_key(painter: &egui::Painter, rect: Rect) {
    const SWATCH: Vec2 = vec2(16.0, 14.0);
    const GAP: f32 = 4.0;
    const LABEL_W: f32 = 64.0;
    const PAD: f32 = 6.0;

    let n = super::terrain::HYPSOMETRIC.len();
    let size = vec2(SWATCH.x + GAP + LABEL_W, SWATCH.y * n as f32);
    let left = rect.right() - PAD - size.x;
    let top = rect.center().y - size.y * 0.5;

    let panel = Rect::from_min_size(
        pos2(left - PAD, top - PAD),
        size + vec2(PAD * 2.0, PAD * 2.0),
    );
    painter.rect_filled(panel, 3.0, Color32::from_rgba_unmultiplied(16, 18, 24, 180));

    for (i, &(_, c)) in super::terrain::HYPSOMETRIC.iter().enumerate() {
        // Highest band at the top, the way height is drawn everywhere else.
        let row = (n - 1 - i) as f32;
        let sw = Rect::from_min_size(
            pos2(left, top + row * SWATCH.y),
            vec2(SWATCH.x, SWATCH.y - 1.0),
        );
        painter.rect_filled(sw, 0.0, c);
        painter.text(
            pos2(left + SWATCH.x + GAP, sw.center().y),
            Align2::LEFT_CENTER,
            band_label(i),
            FontId::proportional(11.0),
            Color32::from_rgb(226, 230, 240),
        );
    }
}

/// The lines shown in the hover inspection panel for tile `(x, y)`.
fn tile_info(app: &App, x: i32, y: i32) -> Vec<String> {
    let mut out = vec![format!("Tile ({x}, {y})")];
    match app.world.get(x, y) {
        None => out.push("— off the map —".into()),
        Some(_) if !app.world.explored(x, y) => out.push("Unexplored".into()),
        Some(t) => {
            out.push(t.terrain.name().to_string());
            // Nothing else in the game reports a height. The height bands give
            // a range at best, and only when enough of them are on screen to
            // compare, so the exact number belongs here where it can be had at
            // any zoom and in either ground style.
            if t.terrain != Terrain::Water {
                out.push(format!("Elevation {:.0} m", t.elevation));
            }
            if let Some(f) = app.world.flowers(x, y) {
                let month = app.clock.month();
                out.push(format!(
                    "{} · {:.0}% cover",
                    f.species.name(),
                    f.density * 100.0
                ));
                if f.in_bloom(month) {
                    // Patch stocks are held in the same store units a forager
                    // brings home, so they read as the mass a colony would get
                    // off the tile rather than as a bare number.
                    out.push(format!(
                        "Nectar {} / {}",
                        units::honey_mass(f.nectar),
                        units::honey_mass(f.max_nectar)
                    ));
                    out.push(format!(
                        "Pollen {} / {}",
                        units::pollen_mass(f.pollen),
                        units::pollen_mass(f.max_pollen)
                    ));
                } else {
                    out.push("Dormant this season".into());
                }
            } else {
                out.push("No forage here".into());
            }
            let n = super::bees_on_tile(app, (x, y));
            if n > 0 {
                out.push(format!("{} foraging", units::bees(n as f32)));
            }
            out.extend(dca_lines(app, (x, y)));
            let known = super::tile_menu::known_at(app, (x, y));
            if !known.is_empty() {
                out.extend(known.into_iter().map(|k| k.line));
                out.push("Click for trips here".into());
            }
        }
    }
    out
}

/// The tile menu a click asks for, if any: a right-click on any tile of the
/// map, or a plain click on a tile holding something wild the player knows of.
/// Each click is the tile and where on screen it landed.
fn menu_for(
    app: &App,
    right: Option<((i32, i32), Pos2)>,
    left: Option<((i32, i32), Pos2)>,
) -> Option<super::tile_menu::TileMenu> {
    let known = |t: (i32, i32)| !super::tile_menu::known_at(app, t).is_empty();
    right
        .or(left.filter(|&(t, _)| known(t)))
        .filter(|&(t, _)| app.world.get(t.0, t.1).is_some())
        .map(|(tile, at)| super::tile_menu::TileMenu {
            tile,
            at: at + vec2(8.0, 8.0),
            fresh: true,
        })
}

/// How far, in hexes, a wild forager is drawn flying from its colony.
const WILD_TRIP_REACH: i32 = 4;
/// How far back on the game clock a wild trip's start is looked up: at the
/// fast speeds a trip of a few wall seconds would otherwise reach back days.
const WILD_LOOKBACK_TICKS: f32 = 60.0;
/// Wild foragers drawn per colony at most.
const WILD_FORAGERS_MAX: usize = 12;

/// One wild forager's round trip, from its colony out to a tile and home.
#[derive(Clone, Copy, Debug)]
struct WildTrip {
    from: (i32, i32),
    to: (i32, i32),
    /// Trips a second, and where in the trip it starts.
    speed: f32,
    phase: f32,
    id: u32,
    /// Her place in her colony's line: the `rank`th forager only flies when
    /// the weather calls out more than `rank` of a colony of `bees`.
    rank: usize,
    bees: f32,
}

impl WildTrip {
    /// Whether she set out on the trip she is `trip` trips into: she flies the
    /// whole of one if the weather called her out when it began, so at first
    /// light the foragers leave the nest a few at a time, and at dusk come
    /// home rather than vanish. When it began is looked up on the game clock
    /// at the current speed, but no more than [`WILD_LOOKBACK_TICKS`] back.
    fn launched(&self, app: &App, trip: f32) -> bool {
        let ago_secs = trip.fract() / self.speed;
        let per_sec = app
            .speed
            .tick_interval()
            .map_or(0.0, |d| 1.0 / d.as_secs_f32());
        let ago = (ago_secs * per_sec).min(WILD_LOOKBACK_TICKS);
        let mut then = app.clock;
        then.tick = then.tick.saturating_sub(ago as u64);
        self.rank < wild_forager_count(self.bees, app.wild.flying_at(&then, self.from))
    }

    /// Where a forager is `t` (0..1) of the way through its trip: how far from
    /// home toward the flower (0..1), whether it is in the air, and whether it
    /// is heading out.
    fn leg(&self, t: f32) -> (f32, bool, bool) {
        if t < 0.4 {
            (t / 0.4, true, true)
        } else if t < 0.6 {
            (1.0, false, true)
        } else {
            ((1.0 - t) / 0.4, true, false)
        }
    }
}

/// How many foragers to draw out of a wild colony of `bees` flying at
/// `flying`.
fn wild_forager_count(bees: f32, flying: f32) -> usize {
    ((bees / 300.0 * flying.clamp(0.0, 1.0)).round() as usize).min(WILD_FORAGERS_MAX)
}

/// Every wild forager to draw: out of each wild colony the player has seen
/// alive, and each bait hive they have seen taken, on explored ground that
/// `near` keeps, to the blossoms the map shows within [`WILD_TRIP_REACH`].
/// With none in reach to draw them to, none are drawn: they are off foraging
/// somewhere out of sight.
fn wild_trips(app: &App, near: impl Fn((i32, i32)) -> bool) -> Vec<WildTrip> {
    let month = app.clock.month();
    let colonies = app
        .wild
        .colonies
        .iter()
        .filter(|c| !c.dead && c.seen.is_some())
        .map(|c| (c.pos, c.bees(), c.id));
    // A bait hive's ids are kept clear of the colonies'.
    let baits = app
        .wild
        .baits
        .iter()
        .filter(|b| b.seen_full)
        .filter_map(|b| b.caught.map(|c| (b.pos, c.bees, b.id | 0x8000_0000)));
    let mut out = Vec::new();
    for (pos, bees, id) in colonies.chain(baits) {
        if !app.world.explored(pos.0, pos.1) || !near(pos) {
            continue;
        }
        // Every forager she has, flying or not: whether one is out is down to
        // the weather when her trip began (`WildTrip::launched`).
        let n = wild_forager_count(bees, 1.0);
        if n == 0 {
            continue;
        }
        // Exactly the tiles `sample_patch` draws a blossom on.
        let targets: Vec<(i32, i32)> = hex::disc(pos.0, pos.1, WILD_TRIP_REACH)
            .into_iter()
            .filter(|&(x, y)| {
                app.world.explored(x, y)
                    && app.world.flowers(x, y).is_some_and(|f| f.in_bloom(month))
            })
            .collect();
        if targets.is_empty() {
            continue;
        }
        for k in 0..n {
            let mut st = ((id as u64) << 16) ^ k as u64;
            let mut u = || crate::sim::flora::splitmix(&mut st);
            let pick = u() as usize % targets.len();
            out.push(WildTrip {
                from: pos,
                to: targets[pick],
                speed: 0.05 + 0.05 * (u() % 1000) as f32 / 1000.0,
                phase: (u() % 1000) as f32 / 1000.0,
                id: id.wrapping_mul(31).wrapping_add(k as u32),
                rank: k,
                bees,
            });
        }
    }
    out
}

/// The busiest congregation area over or beside `tile`.
pub(super) fn dca_near(app: &App, tile: (i32, i32)) -> Option<&crate::sim::drones::Congregation> {
    app.congregations
        .iter()
        .filter(|d| hex::distance(d.pos, tile) <= 1)
        .max_by(|a, b| a.drones.total_cmp(&b.drones))
}

/// What a congregation area over or beside `tile` is, and how busy it is: the
/// swirl on the map explains nothing by itself.
fn dca_lines(app: &App, tile: (i32, i32)) -> Vec<String> {
    let Some(dca) = dca_near(app, tile) else {
        return Vec::new();
    };
    let busy = if drone_flight(app.clock.time_of_day()) <= 0.0 {
        "Quiet now: drones fly on warm afternoons"
    } else if dca.drones >= 3.0 {
        "Thick with drones: colonies nearby are crowded and may soon swarm"
    } else if dca.drones >= 1.0 {
        "Busy with drones"
    } else {
        "A few drones about"
    };
    vec![
        "Drone congregation area".into(),
        "Drones from colonies around gather here".into(),
        "each year, where virgin queens fly to mate".into(),
        busy.into(),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn drones_fly_in_the_afternoon_and_not_at_night() {
        assert_eq!(super::drone_flight(0.0), 0.0);
        assert_eq!(super::drone_flight(22.0 / 24.0), 0.0);
        assert_eq!(super::drone_flight(14.5 / 24.0), 1.0);
    }

    use super::*;
    use crate::sim::MapKind;
    use crate::sim::hex;

    /// Hovering the test map's congregation area says what it is, beside it
    /// too, and a tile well away from it says nothing of drones.
    #[test]
    fn the_hover_panel_explains_a_congregation_area() {
        const TEST_DCA: (i32, i32) = World::TEST_DCA;
        let mut app = App::with_seed_map(3, MapKind::TestMap);
        app.tick();
        let has = |p: (i32, i32)| {
            tile_info(&app, p.0, p.1)
                .iter()
                .any(|l| l == "Drone congregation area")
        };
        assert!(has(TEST_DCA));
        assert!(has((TEST_DCA.0 + 1, TEST_DCA.1)));
        assert!(!has((TEST_DCA.0 + 3, TEST_DCA.1)));
        // At the night start, even the pinned area is quiet; mid-afternoon
        // it is thick.
        let lines = tile_info(&app, TEST_DCA.0, TEST_DCA.1);
        assert!(
            lines.iter().any(|l| l.starts_with("Quiet now")),
            "the pinned area flies at night: {lines:?}"
        );
        let day = crate::sim::time::TICKS_PER_DAY;
        app.clock.tick += day - app.clock.tick % day + day * 145 / 240;
        let lines = tile_info(&app, TEST_DCA.0, TEST_DCA.1);
        assert!(
            lines.iter().any(|l| l.starts_with("Thick with drones")),
            "the pinned area is quiet on an afternoon: {lines:?}"
        );
    }

    /// Seen, living wild colonies and taken bait hives send foragers out on
    /// the map, only to blossoms it shows near them; dead or unseen ones, any
    /// with no blossom in reach, and any in weather too poor to fly, send none.
    #[test]
    fn wild_colonies_send_foragers_out_in_flying_weather() {
        assert_eq!(wild_forager_count(3000.0, 0.0), 0);
        assert_eq!(wild_forager_count(3000.0, 1.0), 10);
        assert_eq!(wild_forager_count(1e6, 1.0), WILD_FORAGERS_MAX);

        let mut app = App::with_seed_map(3, MapKind::TestMap);
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        let flies = |app: &App| {
            app.wild
                .colonies
                .iter()
                .filter(|c| !c.dead && c.seen.is_some())
                .any(|c| app.wild.flying_at(&app.clock, c.pos) > 0.5)
        };
        // Find a good flying hour.
        let mut n = 0;
        while !flies(&app) && n < 10 * crate::sim::time::TICKS_PER_DAY {
            app.tick();
            n += 1;
        }
        assert!(flies(&app), "no flying weather in ten days");
        // Something blooming within reach draws every forager there.
        let home = crate::sim::wild::TEST_COLONIES[0].0;
        let flower = hex::ring(home.0, home.1, 3)[0];
        let patch = crate::sim::world::FlowerPatch {
            species: crate::sim::flora::Species::AppleBlossom,
            density: 1.0,
            pollen_ratio: 0.5,
            nectar: 10.0,
            max_nectar: 10.0,
            pollen: 10.0,
            max_pollen: 10.0,
            color: (240, 240, 230),
            regrowing: false,
            forced_bloom: true,
        };
        app.world.set_flowers(flower.0, flower.1, patch);
        // Unexplored, so the map draws no blossom there and nor do they go.
        let hidden = hex::ring(home.0, home.1, 2)[0];
        app.world.set_flowers(hidden.0, hidden.1, patch);
        app.world.set_explored(hidden.0, hidden.1, false);
        app.world.set_explored(flower.0, flower.1, true);
        let trips = wild_trips(&app, |_| true);
        assert!(!trips.is_empty());
        for t in &trips {
            let colony = app.wild.colonies.iter().find(|c| c.pos == t.from);
            let bait = app.wild.baits.iter().find(|b| b.pos == t.from);
            assert!(
                colony.is_some_and(|c| !c.dead && c.seen.is_some())
                    || bait.is_some_and(|b| b.seen_full && b.caught.is_some())
            );
            assert!(hex::distance(t.from, t.to) <= WILD_TRIP_REACH);
            assert!(t.to != hidden, "to a blossom the map does not show");
        }
        assert!(wild_trips(&app, |_| false).is_empty(), "off screen");
        // In flying weather some are out; at midnight a trip begun within the
        // look-back was begun in the dark, so nobody set out on it.
        app.speed = crate::app::Speed::Paused;
        let out = |app: &App| trips.iter().filter(|t| t.launched(app, 0.5)).count();
        assert!(out(&app) > 0, "none out in flying weather");
        let mut night = App::with_seed_map(3, MapKind::TestMap);
        night.wild = app.wild.clone();
        night.clock = app.clock;
        let day = crate::sim::time::TICKS_PER_DAY;
        night.clock.tick += day - night.clock.tick % day;
        assert_eq!(out(&night), 0, "out in the dark");

        // Out of reach, so ignored.
        for far in hex::ring(home.0, home.1, WILD_TRIP_REACH + 1) {
            if app.world.get(far.0, far.1).is_some() {
                app.world.set_flowers(far.0, far.1, patch);
            }
        }
        // Enough of them that a stray pick would show.
        for c in app.wild.colonies.iter_mut().filter(|c| c.pos == home) {
            c.summer = 1e6;
        }
        let mine: Vec<_> = wild_trips(&app, |_| true)
            .into_iter()
            .filter(|t| t.from == home)
            .collect();
        assert!(
            !mine.is_empty() && mine.iter().all(|t| t.to == flower),
            "{mine:?}"
        );
        // A bait hive the player has seen taken sends hers out too.
        let bait = app
            .wild
            .baits
            .iter()
            .find(|b| b.seen_full && b.caught.is_some());
        if let Some(b) = bait {
            let near_bloom = hex::disc(b.pos.0, b.pos.1, WILD_TRIP_REACH)
                .into_iter()
                .any(|(x, y)| {
                    app.world.explored(x, y)
                        && app
                            .world
                            .flowers(x, y)
                            .is_some_and(|f| f.in_bloom(app.clock.month()))
                });
            if near_bloom && app.wild.flying_at(&app.clock, b.pos) > 0.0 {
                assert!(wild_trips(&app, |_| true).iter().any(|t| t.from == b.pos));
            }
        }
        // With nothing in bloom in reach, a colony sends nobody anywhere.
        app.world.clear_flowers(flower.0, flower.1);
        assert!(
            wild_trips(&app, |_| true)
                .iter()
                .all(|t| t.from != home || t.to == flower),
            "a forager flew to a bare tile"
        );
        // A dead colony sends none, whatever bees it is booked with.
        for c in app.wild.colonies.iter_mut().filter(|c| c.dead) {
            c.summer = 5000.0;
        }
        let dead: Vec<_> = app
            .wild
            .colonies
            .iter()
            .filter(|c| c.dead)
            .map(|c| c.pos)
            .collect();
        assert!(!dead.is_empty());
        assert!(
            wild_trips(&app, |_| true)
                .iter()
                .all(|t| !dead.contains(&t.from))
        );
        for c in &mut app.wild.colonies {
            c.seen = None;
        }
        for b in &mut app.wild.baits {
            b.seen_full = false;
        }
        assert!(wild_trips(&app, |_| true).is_empty(), "unseen");
    }

    /// A forager flies out, works the flower, and flies home.
    #[test]
    fn a_wild_trip_goes_out_and_comes_home() {
        let t = WildTrip {
            from: (0, 0),
            to: (1, 0),
            speed: 1.0,
            phase: 0.0,
            id: 0,
            rank: 0,
            bees: 3000.0,
        };
        assert_eq!(t.leg(0.0), (0.0, true, true));
        assert_eq!(t.leg(0.5), (1.0, false, true));
        let (back, flying, out) = t.leg(0.9);
        assert!(back < 0.5 && flying && !out);
    }

    /// A click on a bait hive opens its menu and a click on bare ground just
    /// moves the cursor; a right-click opens one anywhere on the map.
    #[test]
    fn a_click_on_a_bait_hive_opens_its_menu() {
        let mut app = App::with_seed_map(3, MapKind::TestMap);
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        let at = pos2(10.0, 10.0);
        let bait = (11, 30);
        let bare = (3, 4);
        assert_eq!(
            menu_for(&app, None, Some((bait, at))).map(|m| m.tile),
            Some(bait)
        );
        assert_eq!(menu_for(&app, None, Some((bare, at))), None);
        assert_eq!(
            menu_for(&app, Some((bare, at)), None).map(|m| m.tile),
            Some(bare)
        );
        assert_eq!(
            menu_for(&app, Some((bait, at)), None).map(|m| m.tile),
            Some(bait)
        );
        assert_eq!(
            menu_for(&app, Some(((-1, 4), at)), None),
            None,
            "off the map"
        );
        assert!(menu_for(&app, None, Some((bait, at))).unwrap().fresh);
    }

    /// Hovering a bait hive says what it was doing when last seen, and that it
    /// can be clicked.
    #[test]
    fn the_hover_panel_lists_a_bait_hive() {
        let mut app = App::with_seed_map(3, MapKind::TestMap);
        // Sightings are made as the day turns.
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        let lines = tile_info(&app, 11, 30);
        assert!(
            lines
                .iter()
                .any(|l| l == "Bait hive · bees going in and out"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l == "Click for trips here"),
            "{lines:?}"
        );
        let plain = tile_info(&app, 3, 4);
        assert!(
            !plain.iter().any(|l| l == "Click for trips here"),
            "{plain:?}"
        );
    }
    use crate::sim::world::Terrain;

    /// Grass with a round bay in one corner and a few creeks threading it —
    /// the mixture that showed the seam.
    fn coastal_world() -> World {
        let (w, h) = (64, 64);
        let mut world = World::flat(w, h, Terrain::Grass, 800.0);
        world.set_all_explored(true);
        let mut put = |x: i32, y: i32| {
            let t = world.get_mut(x, y).unwrap();
            t.terrain = Terrain::Water;
            t.elevation = 320.0;
        };
        for y in 0..h {
            for x in 0..w {
                if ((x - 16).pow(2) + (y - 16).pow(2)) < 144 {
                    put(x, y);
                }
            }
        }
        for y in 0..h {
            put(40, y);
            put(52, y);
        }
        for x in 0..w {
            put(x, 44);
        }
        world
    }

    #[test]
    fn the_map_does_not_jump_when_tiles_merge() {
        // Crossing from full detail into merged cells is the one zoom step the
        // player sees as a cut rather than a slide, because it swaps where the
        // colour comes from. A coarse cell must therefore land close to the
        // average of the tiles it stands for.
        let world = coastal_world();
        let mut summary = MapSummary::new();
        summary.refresh(&world, GroundStyle::Natural, Month::January);
        let (mut worst, mut total, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for cy in 1..31 {
            for cx in 1..31 {
                let mut fine = [0.0f32; 3];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let p = sample_patch(
                            &world,
                            &summary,
                            GroundStyle::Natural,
                            cx * 2 + dx,
                            cy * 2 + dy,
                            1,
                            Month::January,
                        )
                        .unwrap();
                        for (k, v) in [p.fill.r(), p.fill.g(), p.fill.b()].into_iter().enumerate() {
                            fine[k] += v as f32 / 4.0;
                        }
                    }
                }
                let c = sample_patch(
                    &world,
                    &summary,
                    GroundStyle::Natural,
                    cx,
                    cy,
                    2,
                    Month::January,
                )
                .unwrap();
                let d = [c.fill.r(), c.fill.g(), c.fill.b()]
                    .into_iter()
                    .enumerate()
                    .map(|(k, v)| (v as f32 - fine[k]).abs())
                    .fold(0.0f32, f32::max);
                worst = worst.max(d);
                total += d;
                n += 1.0;
            }
        }
        let mean = total / n;
        println!("seam: worst {worst:.1}  mean {mean:.1}");
        assert!(
            worst <= 4.0 && mean <= 2.0,
            "merging tiles shifts the map by up to {worst:.0} (mean {mean:.1}) per channel"
        );
    }

    /// Does the coarse zoom's 1.45 shading strength still earn its keep?
    ///
    /// Run with `--release --ignored --nocapture`; it builds the real island.
    ///
    /// The strength was chosen while [`MapSummary::slope`] was returning the
    /// pyramid's 0..1 height *code* where the relief maths wanted metres — a
    /// factor of `ELEV_FULL_SCALE_M` (1600) too weak — so it was propping up a
    /// units bug rather than compensating for honest averaging. With that
    /// fixed (1b34ba2) the question is open again, so this measures it instead
    /// of arguing about it: over every land cell of a window, how hard does
    /// the shading actually bite at `lod == 1` against `lod > 1`?
    ///
    /// "How hard it bites" is the mean of `|shade - 1|`, since the multiplier
    /// sits about 1.0 and brightening a north-west face is as much relief as
    /// darkening a south-east one. The fine figure is the mean over the
    /// `lod × lod` tiles a coarse cell stands for, so the two are the same
    /// ground.
    #[test]
    #[ignore = "relief shading diagnostic; run with --release --ignored --nocapture"]
    fn coarse_relief_bites_as_hard_as_the_close_view() {
        use crate::sim::world::World;
        use rand::{SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(42);
        let world = World::tasmania(42, &mut rng);
        let mut summary = MapSummary::new();
        summary.refresh(&world, GroundStyle::Natural, Month::January);
        // A window over the Central Highlands, which is where the island has
        // slopes worth shading at all.
        let (x0, y0, x1, y1) = (1100, 1200, 1700, 1800);
        for strength in [1.45f32, 1.2, 1.0] {
            println!("  strength {strength:.2}");
            for lod in [2, 4, 8, 16] {
                let fine = Relief::new(1.0);
                let coarse = Relief::new(strength);
                let (mut fsum, mut csum, mut n) = (0.0f64, 0.0f64, 0u64);
                for cy in (y0 / lod)..(y1 / lod) {
                    for cx in (x0 / lod)..(x1 / lod) {
                        let Some(c) = sample_patch(
                            &world,
                            &summary,
                            GroundStyle::Natural,
                            cx,
                            cy,
                            lod,
                            Month::January,
                        ) else {
                            continue;
                        };
                        let (mut f, mut m) = (0.0f64, 0u32);
                        for dy in 0..lod {
                            for dx in 0..lod {
                                let Some(p) = sample_patch(
                                    &world,
                                    &summary,
                                    GroundStyle::Natural,
                                    cx * lod + dx,
                                    cy * lod + dy,
                                    1,
                                    Month::January,
                                ) else {
                                    continue;
                                };
                                f += (fine.shade(p.slope.0, p.slope.1) - 1.0).abs() as f64;
                                m += 1;
                            }
                        }
                        if m == 0 {
                            continue;
                        }
                        fsum += f / m as f64;
                        csum += (coarse.shade(c.slope.0, c.slope.1) - 1.0).abs() as f64;
                        n += 1;
                    }
                }
                let (f, c) = (fsum / n as f64, csum / n as f64);
                println!(
                    "    lod {lod:3}: fine {f:.4}  coarse {c:.4}  ratio {:.2}",
                    c / f
                );
            }
        }
    }

    /// A merged hexagon's hillside bites as hard as the tiles it stands for,
    /// at every level of the pyramid and across the exaggeration slider.
    ///
    /// The measure is `coarse_relief_bites_as_hard_as_the_close_view`'s: mean
    /// `|shade − 1|` over the land cells of a Central Highlands window, each
    /// coarse cell against the mean of the tiles beneath it. A flat 1.45 fails
    /// it at both ends, reading 1.13 close in and 0.44 at lod 32.
    #[test]
    fn coarse_relief_holds_its_bite_at_every_zoom() {
        use super::super::summary::relief_strength;
        use crate::sim::world::World;
        use rand::{SeedableRng, rngs::StdRng};
        let mut rng = StdRng::seed_from_u64(42);
        let world = World::tasmania(42, &mut rng);
        let mut summary = MapSummary::new();
        summary.refresh(&world, GroundStyle::Natural, Month::January);
        let (x0, y0, x1, y1) = (1216, 1280, 1600, 1664);
        for lod in [2, 8, 16, 32] {
            let mut fine_slopes = Vec::new();
            let mut coarse_slopes = Vec::new();
            for cy in (y0 / lod)..(y1 / lod) {
                for cx in (x0 / lod)..(x1 / lod) {
                    let sample = |x, y, l| {
                        sample_patch(
                            &world,
                            &summary,
                            GroundStyle::Natural,
                            x,
                            y,
                            l,
                            Month::January,
                        )
                    };
                    let Some(c) = sample(cx, cy, lod) else {
                        continue;
                    };
                    let tiles: Vec<_> = (0..lod * lod)
                        .filter_map(|k| sample(cx * lod + k % lod, cy * lod + k / lod, 1))
                        .map(|p| p.slope)
                        .collect();
                    if !tiles.is_empty() {
                        coarse_slopes.push(c.slope);
                        fine_slopes.push(tiles);
                    }
                }
            }
            assert!(
                coarse_slopes.len() > 20,
                "lod {lod}: too little land in the window"
            );
            use super::super::terrain::{DEFAULT_EXAGGERATION, MAX_EXAGGERATION};
            for ex in [6.0, DEFAULT_EXAGGERATION, MAX_EXAGGERATION] {
                let fine = Relief::exaggerated(1.0, ex);
                let coarse = Relief::exaggerated(relief_strength(lod), ex);
                let bite = |r: &Relief, s: &(f32, f32)| (r.shade(s.0, s.1) - 1.0).abs() as f64;
                let f: f64 = fine_slopes
                    .iter()
                    .map(|v| v.iter().map(|s| bite(&fine, s)).sum::<f64>() / v.len() as f64)
                    .sum();
                let c: f64 = coarse_slopes.iter().map(|s| bite(&coarse, s)).sum();
                let ratio = c / f;
                println!("lod {lod:2} ex {ex:4.1}: coarse/fine {ratio:.3}");
                assert!(
                    (0.85..=1.15).contains(&ratio),
                    "lod {lod} at exaggeration {ex}: coarse relief bites {ratio:.2}x the close view"
                );
            }
        }
    }

    /// The key names every band, and its ranges meet without gap or overlap.
    ///
    /// Built from the same table that colours the ground, so this is really a
    /// check that the label arithmetic agrees with the band edges: band `i`
    /// must start exactly where band `i - 1` stopped.
    #[test]
    fn the_height_key_names_every_band_without_a_gap() {
        let bands = super::super::terrain::HYPSOMETRIC;
        for i in 1..bands.len() {
            let expected = format!("{:.0}-", bands[i - 1].0);
            let label = band_label(i);
            let open = format!("{:.0} m +", bands[i - 1].0);
            assert!(
                label.starts_with(&expected) || label == open,
                "band {i} is labelled {label:?}, which does not start where \
                 the band under it ends ({:.0} m)",
                bands[i - 1].0
            );
        }
        assert_eq!(band_label(0), "0-100 m", "the lowest band must start at 0");
        assert_eq!(
            band_label(bands.len() - 1),
            "1250 m +",
            "the top band is open-ended and must say so"
        );
    }

    /// The hover panel gives a height in metres for land.
    ///
    /// The height bands only ever narrow a tile to a range, and only when
    /// enough of them are on screen to compare, so this is the one place the
    /// game states a height outright.
    #[test]
    fn the_hover_panel_reports_a_height() {
        let mut app = App::with_seed_map(7, MapKind::Procedural { w: 60, h: 40 });
        let (mut land, mut water) = (None, None);
        for y in 0..app.world.h {
            for x in 0..app.world.w {
                let t = app.world.get(x, y).expect("in bounds");
                if t.terrain == Terrain::Water {
                    water.get_or_insert((x, y));
                } else {
                    land.get_or_insert((x, y, t.elevation));
                }
            }
        }
        let (x, y, elevation) = land.expect("the map has some land");
        app.world.set_explored(x, y, true);
        let lines = tile_info(&app, x, y);
        assert!(
            lines.contains(&format!("Elevation {elevation:.0} m")),
            "a land tile at {elevation:.0} m reported {lines:?}"
        );

        // Water sits at 0 m by definition, so the line would be noise.
        let (wx, wy) = water.expect("the map has some water");
        app.world.set_explored(wx, wy, true);
        assert!(
            !tile_info(&app, wx, wy)
                .iter()
                .any(|l| l.starts_with("Elevation")),
            "water should not claim a height"
        );
    }

    #[test]
    fn a_single_tile_is_drawn_as_itself() {
        // At full detail a cell *is* a tile, so it is read straight from the
        // world — no averaging, no pyramid, and fog still hides its blossom.
        let mut world = World::flat(2, 1, Terrain::Forest, 800.0);
        world.set_explored(0, 0, true);
        let summary = super::super::summary::MapSummary::new();
        let at = |x| {
            sample_patch(
                &world,
                &summary,
                GroundStyle::Natural,
                x,
                0,
                1,
                Month::January,
            )
            .map(|p| p.fill)
        };
        // The two tiles differ in their per-tile variation, so they are
        // compared by brightness rather than by exact colour: the fogged one
        // must read as a shadow of the lit one.
        let lum = |c: Color32| c.r() as f32 + c.g() as f32 + c.b() as f32;
        let lit = lum(at(0).expect("the hive's own tile is on the map"));
        let fogged = lum(at(1).expect("the tile beside it is on the map too"));
        assert!(
            fogged < lit * 0.6,
            "fog dims the tile it covers: {fogged} vs {lit}"
        );
        assert_eq!(at(2), None, "off the map is open sea");
    }

    #[test]
    fn a_river_is_never_shoaled_even_where_it_bends() {
        // Shoaling is a coastal effect. A river is one tile wide, so every tile
        // along it touches land, and a *bend* touches land on two sides — the
        // peak of any "how mixed is this tile's edge" measure. Neither may be
        // given the coastline's pale wash; it was that bleach leaking onto
        // them that made inland water glare. Meanwhile a real shore still has
        // to shoal, or the wash has simply been switched off.
        //
        // A river is however deliberately *lighter* than the open sea — it is
        // shallow, and the depth lift is what stops it reading as a black gash
        // through bright country. So the test cannot just ask whether the
        // river is bright; it computes what each tile should be with the depth
        // lift alone, and checks that nothing else was added on top.
        let n = 11usize;
        let mut world = World::flat(n as i32, n as i32, Terrain::Grass, 640.0);
        world.set_all_explored(true);
        let mut wet = |x: usize, y: usize| {
            world.get_mut(x as i32, y as i32).unwrap().terrain = Terrain::Water;
        };
        // An L-shaped river: down column 2, then right along row 5. The corner
        // at (2, 5) is the bend under test.
        for y in 0..=5 {
            wet(2, y);
        }
        for x in 2..n {
            wet(x, 5);
        }
        // A body of open water filling the bottom-left, so there is a genuine
        // shore to compare against.
        for y in 8..n {
            for x in 0..5 {
                wet(x, y);
            }
        }
        let summary = super::super::summary::MapSummary::new();
        let at = |x, y| {
            sample_patch(
                &world,
                &summary,
                GroundStyle::Natural,
                x,
                y,
                1,
                Month::January,
            )
            .expect("inside the map")
            .fill
        };
        // What a water tile should look like with the shallow lift and nothing
        // else — worked out here independently of the code under test.
        let unwashed = |x: i32, y: i32| {
            let base = super::super::terrain::ground(
                GroundStyle::Natural,
                Terrain::Water,
                640.0,
                super::super::terrain::jitter(x, y, 0x5EED),
            );
            let mut near = 0;
            for dy in -2..=2i32 {
                for dx in -2..=2i32 {
                    let wet = world
                        .get(x + dx, y + dy)
                        .map(|t| t.terrain == Terrain::Water)
                        .unwrap_or(true);
                    if (dx, dy) != (0, 0) && wet {
                        near += 1;
                    }
                }
            }
            let t = ((near as f32 / 24.0 - 0.40) / 0.45).clamp(0.0, 1.0);
            lerp(
                base,
                SHALLOW,
                SHALLOW_AMOUNT * (1.0 - t * t * (3.0 - 2.0 * t)),
            )
        };
        for (x, y, what) in [(2, 3, "a straight reach"), (2, 5, "the bend")] {
            assert_eq!(
                at(x, y),
                unwashed(x, y),
                "{what} of the river was given the coastline's wash"
            );
        }
        // A bend must look like the reach it turns out of, give or take the
        // per-tile jitter every water tile carries, or the wash is keying off
        // the neighbour count again.
        let (bend, reach) = (at(2, 5), at(2, 3));
        let apart = (bend.r() as i32 - reach.r() as i32).abs()
            + (bend.g() as i32 - reach.g() as i32).abs()
            + (bend.b() as i32 - reach.b() as i32).abs();
        assert!(
            apart <= 6,
            "the bend does not match a straight reach: {bend:?} vs {reach:?}"
        );
        // The shore of the open water must still shoal, or the wash is dead.
        assert_ne!(at(2, 8), unwashed(2, 8), "a real shore stopped shoaling");
    }

    #[test]
    fn zooming_out_coarsens_the_hexes_instead_of_shrinking_them() {
        // Whatever the zoom, a drawn hexagon stays big enough to read as one.
        for &size in &[24.0_f32, 12.0, 6.0, 3.0, 1.0, 0.3, 0.05] {
            let lod = lod_for(size, 10_000);
            assert!(
                size * lod as f32 >= MIN_HEX_PX,
                "size {size} drew {}px hexes",
                size * lod as f32
            );
        }
        // Close in, tiles are drawn one-for-one — no detail is merged away.
        assert_eq!(lod_for(12.0, 10_000), 1);
    }

    #[test]
    fn a_huge_viewport_coarsens_further_to_stay_inside_the_budget() {
        // Same zoom, four times the window: the level of detail must give way,
        // because it is the hex *count* that costs, not the zoom.
        let small = lod_for(4.0, 50_000);
        let huge = lod_for(4.0, 4_000_000);
        assert!(huge > small, "{huge} !> {small}");
        let drawn = 4_000_000 / (huge as i64 * huge as i64);
        assert!(drawn <= HEX_BUDGET, "{drawn} hexes exceeds the budget");
    }

    #[test]
    fn zooming_out_only_ever_sheds_detail() {
        // Walk the zoom out in fine steps, keeping the viewport fixed, and
        // check no cue ever comes back once it has gone. The map used to fail
        // this: outlines and bloom marks are earned by a *drawn* hexagon's
        // size, and the moment tiles merged the drawn hexagon doubled, so both
        // reappeared and the map seemed to snap back into bigger tiles.
        let (mut edge, mut mark, mut flower) = (true, true, true);
        let mut steps = 0;
        let mut size = 60.0_f32;
        while size > 0.05 {
            // Tiles on screen grow as the square of the zoom-out.
            let visible = ((1_600.0 / size) * (900.0 / size)) as i64;
            let d = detail_for(size, lod_for(size, visible));
            assert!(!(d.edge && !edge), "outlines came back at size {size}");
            assert!(!(d.mark && !mark), "bloom marks came back at size {size}");
            assert!(!(d.flower && !flower), "blossoms came back at size {size}");
            assert!(
                !d.flower || d.mark,
                "a blossom is a kind of bloom mark, at size {size}"
            );
            edge = d.edge;
            mark = d.mark;
            flower = d.flower;
            size *= 0.99;
            steps += 1;
        }
        assert!(
            steps > 500,
            "the sweep should be fine-grained ({steps} steps)"
        );
        // ...and by the far end everything has gone.
        assert_eq!(
            detail_for(0.05, lod_for(0.05, 10_000_000)),
            Detail {
                edge: false,
                mark: false,
                flower: false
            }
        );
    }

    #[test]
    fn merged_tiles_are_never_dressed_up_as_tiles() {
        // However big a coarse cell is drawn, it stands for a block of country
        // rather than a tile, so it earns no per-tile cue.
        for lod in [2, 5, 40] {
            for &size in &[3.9_f32, 8.0, 30.0] {
                let d = detail_for(size, lod);
                assert_eq!(
                    d,
                    Detail {
                        edge: false,
                        mark: false,
                        flower: false
                    },
                    "lod {lod} at size {size} dressed a clump up as a tile"
                );
            }
        }
    }

    #[test]
    fn the_coarse_lattice_is_the_real_hex_grid_at_full_detail() {
        // At lod 1 the level-of-detail lattice must be the simulation's own hex
        // grid, or the map would drift as the detail level changed.
        let lod = 1;
        for (x, y) in [(0, 0), (1, 0), (7, 3), (12, 9)] {
            let wx = x as f32 * lod as f32 * hex::COL_STEP;
            let wy = (y as f32 + 0.5 * (x & 1) as f32) * lod as f32;
            let c = hex::center(x, y);
            assert!((wx - c.x).abs() < 1e-5 && (wy - c.y).abs() < 1e-5);
        }
    }
}

#[cfg(test)]
mod lattice_cache_tests {
    use super::*;
    use crate::sim::MapKind;

    const RECT: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 {
            x: 1200.0,
            y: 800.0,
        },
    };

    /// A world big enough that a whole-island view has to merge tiles, with
    /// some of it explored so the summary has something to say.
    fn world_app() -> crate::App {
        let mut app = crate::App::with_seed_map(11, MapKind::Procedural { w: 220, h: 160 });
        for _ in 0..200 {
            app.tick();
        }
        app
    }

    /// One headless frame of the overworld, with the shapes it drew and how
    /// many times the far lattice has been built since `ctx` was made.
    fn draw(
        ctx: &egui::Context,
        app: &crate::App,
        overview: &mut MapOverview,
        summary: &mut MapSummary,
        cam: Vec2,
        size: f32,
    ) -> (Vec<egui::Shape>, usize) {
        let input = egui::RawInput {
            screen_rect: Some(RECT),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            draw_overworld(
                ui,
                app,
                &mut MapCaches { overview, summary },
                Settings::default(),
                cam,
                size,
                0.0,
            );
        });
        let builds = ctx.data_mut(|d| {
            d.get_temp::<LatticeCache>(lattice_cache_id())
                .map(|c| c.stats().0)
                .unwrap_or(0)
        });
        (out.shapes.into_iter().map(|c| c.shape).collect(), builds)
    }

    /// The lattice out of a frame's shapes: the ground goes down as one mesh,
    /// and it is far the largest thing drawn.
    fn lattice(shapes: &[egui::Shape]) -> egui::epaint::Mesh {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Mesh(m) => Some((**m).clone()),
                _ => None,
            })
            .max_by_key(|m| m.vertices.len())
            .expect("the overworld draws a mesh")
    }

    /// A mesh's geometry as one number: how many vertices, where they are and
    /// what colour they are.
    fn digest(m: &egui::epaint::Mesh) -> (usize, usize, u64) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for v in &m.vertices {
            mix(v.pos.x.to_bits() as u64);
            mix(v.pos.y.to_bits() as u64);
            mix(v
                .color
                .to_array()
                .iter()
                .fold(0u64, |a, &c| a << 8 | c as u64));
        }
        for i in &m.indices {
            mix(*i as u64);
        }
        (m.vertices.len(), m.indices.len(), h)
    }

    /// A zoom that merges tiles without crossing into the raster overview, so
    /// the lattice really is the cached path.
    fn far() -> f32 {
        let size = 1.6;
        assert!(
            (2..=MAX_LOD).contains(&lod_for(size, 220 * 160)),
            "pick a zoom that merges tiles but still draws hexes"
        );
        size
    }

    /// **The load-bearing test of this cache.** Ground served out of the cache
    /// is the same ground, vertex for vertex and colour for colour, as ground
    /// built from scratch. There is no display to check this on.
    #[test]
    fn cached_ground_is_the_ground_that_would_have_been_built() {
        let app = world_app();
        let (mut ov, mut sm) = (MapOverview::default(), MapSummary::default());
        let ctx = egui::Context::default();

        let (shapes, builds) = draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far());
        assert_eq!(builds, 1, "the first draw must build");
        let fresh = digest(&lattice(&shapes));
        assert!(fresh.0 > 1000, "a far frame is thousands of vertices");

        let (shapes, builds) = draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far());
        assert_eq!(builds, 1, "the second draw must not build");
        assert_eq!(
            digest(&lattice(&shapes)),
            fresh,
            "the cached ground differs"
        );

        // A context that has never seen it agrees with both.
        let other = egui::Context::default();
        let (mut ov2, mut sm2) = (MapOverview::default(), MapSummary::default());
        let (shapes, _) = draw(&other, &app, &mut ov2, &mut sm2, Vec2::ZERO, far());
        assert_eq!(digest(&lattice(&shapes)), fresh);
    }

    /// Nothing moved, so nothing is rebuilt, however many frames go by.
    #[test]
    fn a_still_map_is_built_once() {
        let app = world_app();
        let (mut ov, mut sm) = (MapOverview::default(), MapSummary::default());
        let ctx = egui::Context::default();
        for _ in 0..40 {
            draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far());
        }
        let (_, builds) = draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far());
        assert_eq!(builds, 1, "a map nothing touched was rebuilt");
    }

    /// Everything that changes the picture has to change the key.
    #[test]
    fn every_change_to_the_picture_rebuilds_it() {
        let app = world_app();
        let (mut ov, mut sm) = (MapOverview::default(), MapSummary::default());
        let ctx = egui::Context::default();
        let base = draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far()).1;

        // Panning.
        let n = draw(&ctx, &app, &mut ov, &mut sm, vec2(9.0, 4.0), far()).1;
        assert!(n > base, "a pan did not rebuild");

        // Zooming.
        let m = draw(&ctx, &app, &mut ov, &mut sm, vec2(9.0, 4.0), far() * 1.3).1;
        assert!(m > n, "a zoom did not rebuild");

        // The sun moving. Running the clock on also reveals world and refreshes
        // the summary, so this covers the data side too; what it proves is that
        // a map drawn an hour later is not the map drawn now.
        let mut later = world_app();
        for _ in 0..4000 {
            later.tick();
        }
        let before = draw(&ctx, &later, &mut ov, &mut sm, vec2(9.0, 4.0), far() * 1.3).1;
        assert!(before > m, "an hour's light and reveal did not rebuild");
    }

    /// Re-deriving the pyramid is a new version, and a new version is a new
    /// mesh — the summary refreshes lazily, so "the world changed" and "the
    /// summary says something different" are not the same moment.
    #[test]
    fn resummarising_is_a_new_key() {
        let app = world_app();
        let mut sm = MapSummary::default();
        let mut ov = MapOverview::default();
        let ctx = egui::Context::default();
        draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, far());
        let v = sm.version();
        assert!(v > 0, "drawing the map builds the pyramid");

        // A fresh summary for the same world: same picture, but it cannot be
        // assumed to be, so it must be a different key.
        let mut other = MapSummary::default();
        let builds = draw(&ctx, &app, &mut ov, &mut other, Vec2::ZERO, far()).1;
        assert!(builds > 1, "a rebuilt pyramid did not rebuild the mesh");
    }

    /// Close in the ground is not cached at all: the fill follows standing
    /// forage, which moves every tick.
    #[test]
    fn the_near_map_is_never_cached() {
        let app = world_app();
        let (mut ov, mut sm) = (MapOverview::default(), MapSummary::default());
        let ctx = egui::Context::default();
        let size = 14.0;
        assert_eq!(lod_for(size, 220 * 160), 1, "this zoom should be tile-wise");
        for _ in 0..5 {
            let (_, builds) = draw(&ctx, &app, &mut ov, &mut sm, Vec2::ZERO, size);
            assert_eq!(builds, 0, "the near map went through the cache");
        }
    }

    /// The cache holds a bounded number of maps however far you roam.
    #[test]
    fn the_lattice_cache_stays_bounded() {
        let app = world_app();
        let (mut ov, mut sm) = (MapOverview::default(), MapSummary::default());
        let ctx = egui::Context::default();
        for i in 0..40 {
            draw(&ctx, &app, &mut ov, &mut sm, vec2(i as f32, 0.0), far());
        }
        let held = ctx.data_mut(|d| {
            d.get_temp::<LatticeCache>(lattice_cache_id())
                .map(|c| c.len())
                .unwrap_or(0)
        });
        assert!(held <= super::super::cache::CAPACITY, "{held} held");
    }
}

/// Empty this cache, and say how many times it had built. For the standing
/// geometry diagnostic, which reports a cold frame and a warm one and so needs
/// to be able to put a context back into the cold.
#[cfg(test)]
pub(crate) fn forget_cache(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        let n = d
            .get_temp::<LatticeCache>(lattice_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0);
        d.remove_temp::<LatticeCache>(lattice_cache_id());
        n
    })
}

/// How many times this cache has had to build since the context was made.
#[cfg(test)]
pub(crate) fn cache_builds(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        d.get_temp::<LatticeCache>(lattice_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0)
    })
}

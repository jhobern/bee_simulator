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

use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::sim::flora::Species;
use crate::sim::hive::BeeState;
use crate::sim::time::Month;
use crate::sim::world::World;

use crate::sim::hex;

use super::hex::{HexView, draw_hex_flat};
use super::flower;
use super::overlay;
use super::overview::MapOverview;
use super::summary::MapSummary;
use super::palette::{BLOOM, OCEAN, lerp, shadowed, terrain_color};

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
const EDGE_SIZE: f32 = 7.0;

/// At or above this hex radius forage in blossom gets its own distinct mark.
/// The bloom cue is *information*, not decoration, so it is kept down to a much
/// smaller hex than the outline; below this — or once tiles are merged, when a
/// mark could no longer stand for any one patch — the cue folds into a tint of
/// the fill instead.
const BLOOM_DOT_SIZE: f32 = 4.0;

/// At or above this hex radius a blooming tile is drawn as a little flower of
/// its own species (see [`super::flower`]) rather than a bare dot. Set well
/// above the point where petals first become *visible*: between the two the
/// glyph is too coarse to tell one species from another yet big enough to
/// clutter a wide view, so the plain species-coloured dot — which says the same
/// thing more quietly — carries the middle zooms.
const FLOWER_SIZE: f32 = 20.0;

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
}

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
    /// The species in blossom here and its colour, if any tile in the block is
    /// flowering this month.
    bloom: Option<(Species, Color32)>,
    /// Share of the block in blossom, 0..=1. One at `lod == 1`, where the cell
    /// *is* a tile and a flowering tile is wholly in flower.
    bloom_cover: f32,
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
    cx: i32,
    cy: i32,
    lod: i32,
    month: Month,
) -> Option<Patch> {
    if lod > 1 {
        let block = summary.block(cx, cy, lod)?;
        let bloom = block.bloom.map(|s| {
            let (r, g, b) = s.color();
            (s, Color32::from_rgb(r, g, b))
        });
        return Some(Patch { fill: block.fill, bloom, bloom_cover: block.bloom_cover });
    }
    let tile = world.get(cx, cy)?;
    let base = terrain_color(tile.terrain);
    let fill = if tile.explored { base } else { shadowed(base) };
    // Only tiles whose flowers are actually in blossom this month carry the
    // bloom cue; off-season sites read bare.
    let bloom = tile
        .flowers
        .as_ref()
        .filter(|f| tile.explored && f.in_bloom(month))
        .map(|f| {
            let (r, g, b) = f.species.color();
            (f.species, Color32::from_rgb(r, g, b))
        });
    Some(Patch { fill, bloom, bloom_cover: if bloom.is_some() { 1.0 } else { 0.0 } })
}

/// Draw the overworld. `cam` is the world-space point shown at screen centre,
/// `size` is the hex radius in pixels (the zoom level) and `sub_tick` is how far
/// (0..1) the wall clock has advanced toward the next simulation tick, used to
/// interpolate flying bees so they glide smoothly between ticks even at low
/// speeds.
pub fn draw_overworld(
    ui: &mut egui::Ui,
    app: &App,
    overview: &mut MapOverview,
    summary: &mut MapSummary,
    cam: Vec2,
    size: f32,
    sub_tick: f32,
) -> Overworld {
    let time = ui.input(|i| i.time);
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, OCEAN);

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
    let edge = if detail.edge {
        Stroke::new((cell * 0.05).max(0.25), Color32::from_rgb(8, 10, 14))
    } else {
        Stroke::NONE
    };

    if lod > MAX_LOD {
        // Beyond this the mosaic is coarser than the cached raster of the whole
        // map, which averages the ground properly, so blit that single quad
        // instead. Only a viewport far larger than any real screen, or a map far
        // larger than Tasmania, gets here. The texture is laid out on the hex
        // grid's own world space, one texel per hex, so `[0, span]` maps
        // corner-to-corner onto exactly the ground the hexes would cover.
        let (tex, (span_w, span_h)) =
            overview.texture(ui.ctx(), world, app.clock.tick, app.clock.month());
        // The raster's first texel is hex (0, 0), whose *centre* sits at world
        // origin, so the quad starts half a cell up and to the left of it.
        let o = vec2(hex::COL_STEP * 0.5, 0.5);
        let a = view.to_screen(vec2(0.0, 0.0) - o);
        let b = view.to_screen(vec2(span_w, span_h) - o);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex, Rect::from_two_pos(a, b), uv, Color32::WHITE);
    } else {
        let month = app.clock.month();
        if lod > 1 {
            // Coarse cells read the cached pyramid rather than the tiles under
            // them, so bring it up to date first — a band at a time, on a timer.
            summary.refresh(world, app.clock.tick, month);
        }
        // Outlined hexes are inset slightly so the dark edges read as separate
        // cells. Without outlines that inset would instead open hairline seams
        // of background between neighbours — a dark lattice that swallows the
        // terrain colour just as the hexes get small — so unoutlined hexes are
        // drawn a touch oversized and tile solidly.
        let draw_size = if edge == Stroke::NONE { cell * 1.02 } else { cell * 0.98 };
        // Fills and blossoms each go into one mesh: a wide view can hold tens of
        // thousands of hexes, and a handful of flat triangles apiece is what
        // keeps that affordable where per-shape polygons and circles would not.
        let terrain_cull = rect.expand(cell * 2.0);
        let mut fills = Mesh::default();
        let mut blossoms = Mesh::default();
        // Coarse lattice indices covering the visible window (one extra ring to
        // cover the half-cell stagger and partly-visible edge cells).
        let (cx0, cy0) = (x0 / lod - 1, y0 / lod - 1);
        let (cx1, cy1) = ((x1 / lod) + 1, (y1 / lod) + 1);
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let Some(patch) = sample_patch(world, summary, cx, cy, lod, month) else {
                    continue;
                };
                let mut fill = patch.fill;
                let petals = patch.bloom;
                // A single mark can only speak for a single tile. Once tiles are
                // merged — or drawn too small to carry a mark — the species
                // colour washes through the fill instead, so a flowering
                // district still reads as one from across the island.
                //
                // How hard it washes has to follow how much of the block is
                // actually in blossom, or the map changes colour as you zoom: a
                // block holding one flowering tile in 256 was being tinted
                // exactly as strongly as a field in full bloom, so country that
                // read green tile-by-tile turned cream the moment the tiles
                // merged. The square root keeps a small patch visible from a
                // distance — the point of showing it at all — while letting a
                // full field reach the same strength it has close up.
                if let Some((_, col)) = petals.filter(|_| !detail.mark) {
                    let wash = patch.bloom_cover.clamp(0.0, 1.0).sqrt() * 0.5;
                    fill = lerp(fill, lerp(col, BLOOM, 0.35), wash);
                }
                // The coarse lattice is a hex grid in its own right — columns
                // `lod · COL_STEP` apart, odd ones half a coarse row lower — so
                // its hexes tile exactly as the fine ones do.
                let wx = cx as f32 * lod as f32 * hex::COL_STEP;
                let wy = (cy as f32 + 0.5 * (cx & 1) as f32) * lod as f32;
                let c = view.to_screen(vec2(wx, wy));
                if !terrain_cull.contains(c) {
                    continue;
                }
                if edge == Stroke::NONE {
                    super::hex::hex_mesh(&mut fills, c, draw_size, fill);
                } else {
                    draw_hex_flat(&painter, c, draw_size, fill, edge);
                }
                if let Some((species, col)) = petals.filter(|_| detail.mark) {
                    if detail.flower {
                        // Room for petals: draw the species' own blossom, sized
                        // to sit inside its tile with ground showing around it,
                        // and softened onto the terrain it stands on.
                        let r = cell * 0.38;
                        flower::add(&mut blossoms, c, r, species, flower::tile_rot(cx, cy), fill);
                    } else {
                        painter.circle_filled(c, (cell * 0.2).max(1.0), col);
                    }
                }
            }
        }
        if !fills.is_empty() {
            painter.add(Shape::mesh(fills));
        }
        if !blossoms.is_empty() {
            painter.add(Shape::mesh(blossoms));
        }
    }

    // Dim the land toward night by the current daylight; drawn over the terrain
    // but under bees and markers so foragers stay legible after dark.
    overlay::day_night(&painter, rect, app.clock.light());

    // Apiary markers (the selected one highlighted) and their bees.
    for (i, ap) in app.apiaries.iter().enumerate() {
        let c = view.tile_center(ap.pos.0, ap.pos.1);
        if cull.contains(c) {
            let col = if i == app.sel_apiary {
                Color32::from_rgb(255, 214, 64)
            } else {
                Color32::from_rgb(210, 170, 60)
            };
            painter.circle_filled(c, (size * 0.42).max(2.0), col);
            painter.circle_filled(c, (size * 0.2).max(1.0), Color32::from_rgb(60, 40, 12));
        }

        for hive in &ap.hives {
            // A hive that ends up on a tile of its own (rather than sharing the
            // apiary's) gets a little woodenware glyph so it reads as a hive and
            // not a stray cluster of bees.
            if hive.pos != ap.pos {
                let hc = view.tile_center(hive.pos.0, hive.pos.1);
                if cull.contains(hc) {
                    draw_hive_marker(&painter, hc, size, i == app.sel_apiary);
                }
            }

            for bee in &hive.bees {
                // A bee is simply drawn where the simulation has it: world space
                // is shared, so a resting forager sits on its apiary marker or
                // the flower it is working, and a flight is the straight line
                // the sim flew. A flying bee's exact sub-tick position is
                // reconstructed from the sim's own trajectory (it moves by
                // `from.lerp(to, progress)` each tick), advanced by `sub_tick`
                // so it glides between ticks.
                let bc = match bee.state {
                    // Bees at home are inside the box, out of sight; skipping them
                    // keeps a big operation from painting tens of thousands of dots
                    // stacked on the apiary marker every frame.
                    BeeState::InHive { .. } | BeeState::Unloading { .. } | BeeState::HoldingWater => {
                        continue;
                    }
                    BeeState::Traveling { from, to, depart, arrive, .. } => {
                        let denom = (arrive.saturating_sub(depart)).max(1) as f64;
                        let elapsed =
                            app.clock.tick.saturating_sub(depart) as f64 + sub_tick as f64;
                        let f = (elapsed / denom).clamp(0.0, 1.0) as f32;
                        let p = from.lerp(to, f);
                        view.to_screen(vec2(p.x, p.y))
                    }
                    _ => view.to_screen(vec2(bee.pos.x, bee.pos.y)),
                };
                if cull.contains(bc) {
                    painter.circle_filled(bc, (size * 0.16).max(2.0), Color32::from_rgb(20, 16, 8));
                    painter.circle_filled(bc, (size * 0.1).max(1.2), Color32::from_rgb(250, 226, 90));
                }
            }
        }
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
        .map(|t| if t.explored { t.terrain.name() } else { "unexplored" })
        .unwrap_or("—");
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        format!("cursor ({}, {})  ·  {}", app.cursor.0, app.cursor.1, terr),
        FontId::proportional(14.0),
        Color32::from_rgb(220, 224, 235),
    );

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
    let hit = (size * 0.5).max(8.0);
    let clicked_apiary = click_pos.and_then(|p| {
        app.apiaries
            .iter()
            .position(|ap| view.tile_center(ap.pos.0, ap.pos.1).distance(p) <= hit)
    });
    let clicked_tile = match (clicked_apiary, click_pos) {
        (None, Some(p)) => Some(view.pick(p)),
        _ => None,
    };

    Overworld {
        clicked_tile,
        clicked_apiary,
        drag_delta: resp.drag_delta(),
        hover_pos: resp.hover_pos(),
        center: rect.center(),
    }
}

/// Draws a small side-on hive glyph (a stacked box with a lid and an entrance)
/// centred on `c`, sized to the current hex `size`. Used to mark a hive that
/// sits on its own overworld tile so it reads as woodenware rather than a loose
/// cluster of bees. `selected` brightens the timber when it belongs to the
/// currently selected apiary.
fn draw_hive_marker(painter: &egui::Painter, c: Pos2, size: f32, selected: bool) {
    let w = (size * 0.7).max(5.0);
    let h = (size * 0.6).max(4.0);
    let (body, lid) = if selected {
        (Color32::from_rgb(196, 146, 82), Color32::from_rgb(150, 108, 58))
    } else {
        (Color32::from_rgb(158, 118, 68), Color32::from_rgb(120, 88, 48))
    };
    let edge = Stroke::new((size * 0.05).max(0.8), Color32::from_rgb(72, 50, 26));

    // The box body sits a touch below centre so the lid can cap it.
    let body_top = c.y - h * 0.28;
    let box_rect = Rect::from_min_max(
        pos2(c.x - w * 0.5, body_top),
        pos2(c.x + w * 0.5, c.y + h * 0.5),
    );
    painter.rect_filled(box_rect, 1.0, body);
    painter.rect_stroke(box_rect, 1.0, edge, egui::StrokeKind::Middle);

    // A slightly overhanging lid.
    let lid_rect = Rect::from_min_max(
        pos2(c.x - w * 0.58, c.y - h * 0.5),
        pos2(c.x + w * 0.58, body_top),
    );
    painter.rect_filled(lid_rect, 1.0, lid);
    painter.rect_stroke(lid_rect, 1.0, edge, egui::StrokeKind::Middle);

    // The entrance slot along the bottom.
    let ent = Rect::from_min_max(
        pos2(c.x - w * 0.22, c.y + h * 0.5 - (h * 0.14).max(1.0)),
        pos2(c.x + w * 0.22, c.y + h * 0.5),
    );
    painter.rect_filled(ent, 0.0, Color32::from_rgb(40, 28, 16));
}

/// The lines shown in the hover inspection panel for tile `(x, y)`.
fn tile_info(app: &App, x: i32, y: i32) -> Vec<String> {
    let mut out = vec![format!("Tile ({x}, {y})")];
    match app.world.get(x, y) {
        None => out.push("— off the map —".into()),
        Some(t) if !t.explored => out.push("Unexplored".into()),
        Some(t) => {
            out.push(t.terrain.name().to_string());
            if let Some(f) = &t.flowers {
                let month = app.clock.month();
                out.push(format!("{} · {:.0}% cover", f.species.name(), f.density * 100.0));
                if f.in_bloom(month) {
                    out.push(format!("Nectar {:.0}/{:.0}", f.nectar, f.max_nectar));
                    out.push(format!("Pollen {:.0}/{:.0}", f.pollen, f.max_pollen));
                } else {
                    out.push("Dormant this season".into());
                }
            } else {
                out.push("No forage here".into());
            }
            let n = super::bees_on_tile(app, (x, y));
            if n > 0 {
                out.push(format!("{n} bee(s) foraging"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::hex;
    use crate::sim::world::{Terrain, Tile};

    #[test]
    fn a_single_tile_is_drawn_as_itself() {
        // At full detail a cell *is* a tile, so it is read straight from the
        // world — no averaging, no pyramid, and fog still hides its blossom.
        let tile = |explored| Tile {
            terrain: Terrain::Forest,
            elevation: 0.5,
            explored,
            flowers: None,
        };
        let world = World {
            w: 2,
            h: 1,
            tiles: vec![tile(true), tile(false)],
            hive_pos: (0, 0),
            seed: 1,
            on_tasmania: false,
            flora_sites: Vec::new(),
            flora_month: None,
            active: Vec::new(),
        };
        let summary = super::super::summary::MapSummary::new();
        let at = |x| sample_patch(&world, &summary, x, 0, 1, Month::January).map(|p| p.fill);
        assert_eq!(at(0), Some(terrain_color(Terrain::Forest)));
        assert_eq!(at(1), Some(shadowed(terrain_color(Terrain::Forest))));
        assert_eq!(at(2), None, "off the map is open sea");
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
        assert!(steps > 500, "the sweep should be fine-grained ({steps} steps)");
        // ...and by the far end everything has gone.
        assert_eq!(
            detail_for(0.05, lod_for(0.05, 10_000_000)),
            Detail { edge: false, mark: false, flower: false }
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
                    Detail { edge: false, mark: false, flower: false },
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

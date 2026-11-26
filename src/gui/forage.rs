//! The forage scene: a painted side-on portrait of a single overworld tile —
//! the plant in bloom there, drawn differently for each kind of flora, or a
//! watering hole for a water tile — with the colony's bees buzzing around its
//! flowers (or alighting on its rocks and lily pads to drink), joined in season
//! by Tasmania's native bees, hoverflies and butterflies. It is purely
//! something nice to look at; it reads the simulation and changes nothing.
//!
//! Everything is lit from one source. [`Air`] works out where the sun stands
//! from the clock and what colour it and the sky are at this hour, and every
//! shape is coloured through it: faces turned toward the sun take its warm key,
//! faces turned away take the sky's cool fill, and distance washes colour out
//! toward the haze on the horizon. That single, shared light — rather than flat
//! fills of each thing's own colour — is what keeps the scene from reading as a
//! cartoon.
//!
//! # The unsourced list
//!
//! Plenty of this scene is sourced — the species' heights, habits and habits
//! of growth are cited where they are used. These are the things that are
//! *not*, and that are a drawing decision wearing a plant's clothes. They are
//! collected here so that nobody has to guess which is which, and two older
//! comments that say "see the unsourced list" now have one to see.
//!
//! * **Ivy's fruit months.** `fruit_of` slides ivy's berries 5.5 months after
//!   its flowers, which lands them in late winter and spring. That ivy fruits
//!   long after it flowers is real; the exact lag is chosen.
//! * **Drupelet and berry counts.** How many drupelets are in a bramble and
//!   how many berries in an ivy umbel are legibility numbers, not counts.
//! * **[`IVY_LIGHT_M`], two metres.** *Hedera helix* flowers only in its adult
//!   form, which it produces once it has climbed into the light — that much is
//!   sourced. That the line falls at two metres is not; it is a round number
//!   that puts the stump and the snag in flower and leaves the fallen log and
//!   the fence posts out, which is the picture the botany asks for.
//! * **The ivy corner's furniture.** That the dead wood is a broken stump, a
//!   fallen log, a leaning snag and a four-post fence line, at those depths
//!   and those sizes, is composition. Ivy on logs, stumps and fences is
//!   ordinary and well attested; this particular arrangement of them is not
//!   reported anywhere, it is a scene.
//! * **Leaf size on the drawn plant.** Ivy's leaves are drawn at about 22 cm
//!   where a real juvenile leaf is 3–10 cm, for the same reason the bees are
//!   drawn far larger than life: at true scale they are two pixels. The
//!   oversize is stated in metres so that perspective still shrinks them.

mod pollinators;
mod reviewed;
mod swarm;
mod wild;

#[cfg(test)]
mod gallery;

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::time::Duration;

use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::app::Speed;
use crate::sim::flora::{GrowthForm, Species};
use crate::sim::hex;
use crate::sim::tasmania::KM_PER_HEX;
use crate::sim::time::{Clock, TICKS_PER_DAY};
use crate::sim::world::{FlowerPatch, Terrain, World};

use super::air::{
    Air, AirKey, blob, desat, draw_blade, fill_ellipse, fill_ellipse_rot, gain, glow, hash01, rnd,
    vary, vertical_gradient,
};
use super::bee;
use super::flora_art::{Perch, bloom_color, bloom_shape, draw_blossom, draw_one_tree};
use super::flower::Bloom;
use super::overlay;
use super::palette::{ground_material, lerp};
use super::terrain::GroundStyle;

/// The viewer's eye height above the ground, in metres.
///
/// This is the one number in the plant scenes that is chosen rather than
/// sourced. It is a framing decision — an adult standing in the crop — and
/// every plant's drawn size follows from it, so it is written down once and
/// flagged as what it is rather than buried in a constant per scene.
const EYE_M: f32 = 1.6;

/// Pixels per metre for something standing on the ground plane at screen `y`.
///
/// For a pinhole camera at eye height `E` looking level, a ground point at
/// distance `D` projects `f·E/D` below the horizon, and a real length `L`
/// standing there projects to `f·L/D`. Divide one by the other and both the
/// focal length and the distance cancel:
///
/// ```text
/// drawn_px(L) = L / E × (y − horizon)
/// ```
///
/// Screen size is *linear* in distance below the horizon, and that one line
/// ties a plant's size to where it stands. Before it, the row crop placed its
/// rows on one hand-tuned curve and sized them on another: across nine rows
/// the distance below the horizon grew 16.3× while the plant scale grew only
/// 4.25×, so the near rows were drawn about 3.8× too small for their own
/// placement and about 14× too small for a real 1.2 m plant. That is why a
/// canola field the viewer was supposedly standing in read as a carpet of
/// specks.
///
/// The same law sizes the bushes, so a 2 m bramble and a 15 m gum are no
/// longer within 20% of each other on screen.
fn px_per_metre(y: f32, horizon: f32) -> f32 {
    ((y - horizon) / EYE_M).max(0.0)
}

// Which of a plant's passes are being drawn.
//
// Always all of them in a running game. The silhouette harness holds one back
// at a time, because the only way to say "the canes, not the leaves, set this
// plant's height" is to draw it without its canes and measure the difference.
// Naming the passes rather than counting shapes keeps that measurement honest
// when the drawing is rearranged.
#[cfg(test)]
thread_local! {
    static PASSES: std::cell::RefCell<Option<Vec<&'static str>>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether the named pass is being drawn. Outside the tests this is `true` and
/// the compiler folds it away.
#[inline]
fn drawing(pass: &'static str) -> bool {
    #[cfg(test)]
    {
        PASSES.with_borrow(|p| p.as_ref().is_none_or(|only| only.contains(&pass)))
    }
    #[cfg(not(test))]
    {
        let _ = pass;
        true
    }
}

/// Restrict drawing to the named passes until the returned guard is dropped.
#[cfg(test)]
fn only_passes(passes: &[&'static str]) -> PassGuard {
    PASSES.with_borrow_mut(|p| *p = Some(passes.to_vec()));
    PassGuard
}

#[cfg(test)]
struct PassGuard;

#[cfg(test)]
impl Drop for PassGuard {
    fn drop(&mut self) {
        PASSES.with_borrow_mut(|p| *p = None);
    }
}

/// Draw the forage scene for the currently selected resource tile. `sub_tick`
/// (0..1) is how far the wall clock has advanced toward the next simulation
/// tick, so inbound foragers' landing times are judged between ticks too.
pub fn draw_forage(ui: &mut egui::Ui, app: &App, sub_tick: f32) {
    let (tx, ty) = app.resource_tile.unwrap_or(app.cursor);
    let time = ui.input(|i| i.time) as f32;
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::hover());
    let rect = resp.rect;

    let light = app.clock.light();
    // Snapped, so that what is keyed and what is drawn cannot differ. See
    // [`Air::snapped`]. This is the light the *cached* scene is built and lit
    // by, so it is taken on whole ticks: feeding it a sub-tick clock would move
    // the cache key every frame and the cache would never hit.
    let (air, air_key) =
        Air::new(light, app.clock.time_of_day(), app.clock.sun_elevation()).snapped();
    // A slightly high horizon leaves room for the ground to recede, which is
    // most of what sells the depth.
    let horizon = rect.top() + rect.height() * 0.56;
    let seed = (tx as u32).wrapping_mul(73_856_093) ^ (ty as u32).wrapping_mul(19_349_663);

    // The sky is animated — clouds drift and stars twinkle on the wall clock —
    // so it is drawn fresh every frame and never goes near the cache. It is
    // also the one place the sun's position is a *position*, so it gets its own
    // light: unrounded, and interpolated between ticks. See [`sky_air`].
    draw_sky(&painter, rect, horizon, &app.clock, sub_tick, seed, time);

    let tile = app.world.get(tx, ty).cloned();
    let terrain = tile.as_ref().map(|t| t.terrain);
    let ground_base = terrain
        .map(ground_material)
        .unwrap_or(Color32::from_rgb(96, 150, 74));
    let water = terrain == Some(Terrain::Water);
    let shore = water.then(|| shore_cached(ui, &app.world, (tx, ty)));

    let explored = app.world.explored(tx, ty);
    let patch = app.world.flowers(tx, ty).copied();
    let artwork = reviewed::select(
        app.world.seed,
        (tx, ty),
        terrain,
        patch.as_ref().map(|p| p.species),
    );
    // A flowering site keeps its patch year-round; it only reads as *in bloom*
    // (blossoms + working bees) while its plant is in season this month. Out of
    // season the plant is still drawn — in its right form — but bare.
    let blooming = patch
        .as_ref()
        .is_some_and(|f| f.in_bloom(app.clock.month()));
    // Fruit is its own season and runs after the flowers, not alongside them.
    let fruiting = patch.as_ref().is_some_and(|f| {
        fruiting_now(f.species, crate::sim::flora::month_coord(app.clock.month()))
    });

    if !explored {
        // Nothing to cache: an unexplored tile is two gradients and a line of
        // text. The watering hole lays its own surface right up to the far
        // bank, so on water the land behind it is only the ridges standing
        // above the waterline.
        draw_hills(&painter, rect, horizon, &air, seed);
        if !water {
            draw_ground(&painter, rect, horizon, &air, ground_base, seed);
        }
        centre_note(&painter, rect, "Unexplored — send a scout here first");
    } else {
        // Hills, ground, the plants growing here and the near rim of growth
        // are built once per change rather than once per frame; see [`Scene`].
        let key = SceneKey::of(
            rect,
            horizon,
            seed,
            terrain,
            patch.as_ref(),
            blooming,
            fruiting,
            shore,
            ground_base,
            air_key,
            ui.ctx().pixels_per_point(),
            artwork,
        );
        let ctx = ui.ctx().clone();
        let mut cache: SceneCache =
            ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(scene_cache_id())));
        let scene = cache.get_or_build(
            &key,
            || {
                build_scene(
                    &ctx,
                    rect,
                    horizon,
                    &air,
                    seed,
                    terrain,
                    patch.as_ref(),
                    blooming,
                    fruiting,
                    shore,
                    ground_base,
                    artwork,
                )
            },
            Scene::digest,
        );
        ui.data_mut(|d| d.insert_temp(scene_cache_id(), cache));
        painter.extend(scene.back.iter().cloned());
        let near = wild_here(app, (tx, ty));
        if let Some(n) = near.drones {
            wild::draw_congregation(&painter, rect, &air, time, seed, n);
        }
        let anchors = scene.anchors.clone();

        // Bees only work a tile that is actually blooming; when it is, seat the
        // residents on its blossoms and animate foragers gliding in and out.
        // Water tiles are worked whenever explored — foragers collect water to
        // cool the nest and dilute stores — so they too get their busy crowd.
        // Reviewed fruit/dormant pictures have no blossom seats, even if a
        // patch retains a little forage from its previous season.
        if (blooming && (artwork.is_none() || !anchors.is_empty())) || water {
            // The flights in and out are timed on the wall clock by a tracker
            // kept between frames, not by the simulation's legs — but how much
            // wall clock that is comes from the game speed, so a bee's visit
            // occupies the same slice of the game's day at any speed.
            let id = egui::Id::new("forage_flights");
            let mut flights: Flights =
                ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(id)));
            flights.update(
                (tx, ty),
                ui.input(|i| i.time),
                &super::bees_resting(app, (tx, ty)),
                &super::bees_inbound(app, (tx, ty), sub_tick),
                &super::pollen_loads(app, (tx, ty)),
                Pace::new(app.speed.tick_interval()),
            );
            let stage = Stage::new(rect, horizon, &anchors, time, air);
            // Native visitors only work flowers — the watering hole is left to
            // the honeybees.
            if blooming && let Some(patch) = patch.as_ref() {
                let weather = app.weather();
                let mood = pollinators::Mood {
                    month: app.clock.month(),
                    temp: weather.temperature(&app.clock),
                    sky: weather.sky,
                    light,
                    density: patch.density,
                };
                pollinators::draw(&painter, &stage, &mood, seed);
            }
            draw_bees(&painter, &stage, &flights);
            ui.data_mut(|d| d.insert_temp(id, flights));
        }
        // A dark, close rim of growth along the bottom edge: the viewer is
        // crouched in the patch, not floating in front of a diorama. It is
        // drawn *over* the bees, which is why the cached scene comes in two
        // halves rather than one.
        painter.extend(scene.front.iter().cloned());
        // A wild colony's hollow tree and the player's bait hive, close by.
        if let Some(bees) = near.hollow {
            wild::draw_hollow(&painter, rect, &air, time, seed, bees, near.flying);
        }
        if let Some(full) = near.bait {
            wild::draw_bait(&painter, rect, horizon, &air, time, seed, full, near.flying);
        }
        // A swarm the player knows is hanging here, on a bough in the
        // foreground.
        if let Some(s) = hanging_swarm(app, (tx, ty)) {
            swarm::draw(&painter, rect, &air, time, seed, s.bees);
        }
    }

    // A gentle darkening at the edges settles the eye in the middle of the
    // frame and takes the poster-flat evenness off the whole picture.
    draw_vignette(&painter, rect, &air);

    // Title strip.
    let terrain_name = terrain.map(|t| t.name()).unwrap_or("?");
    let bees = crate::units::bee_count(super::bees_on_tile(app, (tx, ty)) as f32);
    let title = match &patch {
        Some(p) if blooming => format!(
            "Forage · ({tx}, {ty}) · {} · {} · {bees} bees",
            terrain_name,
            p.species.name()
        ),
        Some(p) => format!(
            "Forage · ({tx}, {ty}) · {} · {} (dormant)",
            terrain_name,
            p.species.name()
        ),
        None => format!("Forage · ({tx}, {ty}) · {terrain_name}"),
    };
    let title = match hanging_swarm(app, (tx, ty)) {
        Some(_) if explored => format!("{title} · a swarm is hanging here"),
        _ => title,
    };
    let title = if explored {
        wild_here(app, (tx, ty))
            .notes()
            .iter()
            .fold(title, |t, n| format!("{t} · {n}"))
    } else {
        title
    };
    // Labels sit over a painted scene now, so they carry their own shadow.
    shadowed_text(
        &painter,
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        &title,
        14.0,
        Color32::from_rgb(242, 234, 216),
    );
    shadowed_text(
        &painter,
        rect.left_bottom() + vec2(8.0, -20.0),
        Align2::LEFT_BOTTOM,
        "s / Esc — back to the map",
        12.0,
        Color32::from_rgb(206, 212, 224),
    );

    // Weather drawn in front, matching the map.
    overlay::precip(&painter, rect, app.weather().sky, time as f64);
}

/// The wild things the player knows of on `tile`, as the forage scene shows
/// them.
#[derive(Debug, Default, PartialEq)]
struct WildHere {
    /// Drones to draw overhead, if a congregation area is over or beside it.
    drones: Option<usize>,
    /// A seen wild colony's hollow tree, and its bees (none once dead).
    hollow: Option<f32>,
    /// The player's bait hive, and whether it holds a swarm the player has
    /// seen there and that is still there.
    bait: Option<bool>,
    /// How willing the bees here are to fly, 0..=1.
    flying: f32,
}

impl WildHere {
    /// The title strip's notes for these.
    fn notes(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        match self.drones {
            Some(0) => out.push("a drone congregation area (quiet now)"),
            Some(_) => out.push("drones congregating overhead"),
            None => {}
        }
        match self.hollow {
            Some(b) if b > 0.0 => out.push("a wild colony in a hollow tree"),
            Some(_) => out.push("an empty hollow where a wild colony was"),
            None => {}
        }
        match self.bait {
            Some(true) => out.push("your bait hive, taken by a swarm"),
            Some(false) => out.push("your bait hive, empty"),
            None => {}
        }
        out
    }
}

fn wild_here(app: &App, tile: (i32, i32)) -> WildHere {
    let drones = super::world::dca_near(app, tile).map(|d| {
        wild::drone_count(
            d.drones,
            super::world::drone_flight(app.clock.time_of_day()),
        )
    });
    let hollow = app
        .wild
        .colonies
        .iter()
        .find(|c| c.pos == tile && c.seen.is_some())
        .map(|c| if c.dead { 0.0 } else { c.bees() });
    let bait = app
        .wild
        .baits
        .iter()
        .find(|b| b.pos == tile)
        .map(|b| b.seen_full && b.caught.is_some());
    WildHere {
        drones,
        hollow,
        bait,
        flying: app.wild.flying_at(&app.clock, tile),
    }
}

/// The swarm hanging on `tile` that the player has seen there, if any.
fn hanging_swarm(app: &App, tile: (i32, i32)) -> Option<&crate::sim::wild::Swarm> {
    app.wild
        .hanging()
        .find(|s| s.pos == tile && s.seen.is_some())
}

/// The parts of the forage scene that stand still.
///
/// Hills, ground, the plants growing on the tile and the near rim of growth in
/// front of them are the bulk of the picture — up to ~138k vertices of it —
/// and not one of them reads the wall clock. They change when the tile does,
/// when the window is resized, or when the hour's light moves a step; between
/// those, redrawing them is the same picture again.
///
/// What is **not** here matters as much as what is. The sky drifts its clouds
/// and twinkles its stars on `ui.input().time`; the bees, the native visitors
/// and the weather overlay all move every frame; the vignette is a 280-quad
/// mesh and not worth a key. All of those stay per-frame, so nothing that is
/// animated is frozen by this.
///
/// The two halves are a drawing-order matter, not two kinds of thing: the
/// foreground is painted over the bees and the rest under them.
///
/// It holds tessellated meshes rather than shapes. A shape is a path — a
/// `Vec<Pos2>` — so handing the painter a cached shape would allocate and copy
/// it again every frame, which is most of what the build cost in the first
/// place. A `Shape::Mesh` is an `Arc`, so a hit is a reference count.
#[derive(Clone)]
struct Scene {
    /// Drawn under the bees: hills, ground, plants.
    back: Vec<Shape>,
    /// Drawn over them: the near rim of growth.
    front: Vec<Shape>,
    /// Where the blossoms (or, on water, the perches) ended up — the points
    /// the bees work.
    ///
    /// Cached with the geometry and not recomputed, so a bee's perch cannot
    /// move while the picture it belongs to stands still. These are pinned to
    /// the clump that grew them, never to a position in the paint order, so a
    /// blossom keeps its identity as the light moves.
    anchors: Vec<Perch>,
    artwork: Option<reviewed::Paint>,
}

impl Scene {
    /// Everything a player could see, as one number, for the debug-build check
    /// that a cache hit is what a fresh build would have given. The anchors are
    /// in it because a bee standing on a stale perch is as wrong as a stale
    /// flower.
    fn digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for s in self.back.iter().chain(&self.front) {
            match s {
                Shape::Mesh(m) => mix(super::cache::mesh_digest(m)),
                _ => mix(0xdead),
            }
        }
        for p in &self.anchors {
            mix(p.pos.x.to_bits() as u64);
            mix(p.pos.y.to_bits() as u64);
            mix(p.scale.to_bits() as u64);
        }
        if let Some(art) = &self.artwork {
            mix(art.digest);
        }
        h
    }
}

/// Everything [`build_scene`] reads, and nothing else.
///
/// The patch enters by the three fields the drawing actually looks at — which
/// plant, what colour its blossom is and how thickly it grows. Its nectar and
/// pollen levels are deliberately absent: they move every tick as bees work
/// the patch, and no part of the scene is drawn from them. Whether the patch
/// reads as in bloom does matter, and that is `blooming`.
#[derive(Clone, PartialEq, Eq)]
struct SceneKey {
    rect: [u32; 4],
    horizon: u32,
    seed: u32,
    terrain: Option<Terrain>,
    species: Option<Species>,
    color: (u8, u8, u8),
    density: u32,
    blooming: bool,
    /// Whether the plant is carrying ripe fruit. A separate season from the
    /// flowers (see [`fruiting_now`]), so it is a key of its own: a scene
    /// stamped only by `blooming` would keep showing January's berries in
    /// March.
    fruiting: bool,
    water: Option<Shore>,
    ground: [u8; 4],
    air: AirKey,
    /// Physical pixels per point. The scene is tessellated when it is built,
    /// and tessellation bakes in the feathering width, which is a pixel.
    ppp: u32,
    artwork: Option<reviewed::Selection>,
}

impl SceneKey {
    #[allow(clippy::too_many_arguments)]
    fn of(
        rect: Rect,
        horizon: f32,
        seed: u32,
        terrain: Option<Terrain>,
        patch: Option<&FlowerPatch>,
        blooming: bool,
        fruiting: bool,
        water: Option<Shore>,
        ground: Color32,
        air: AirKey,
        ppp: f32,
        artwork: Option<reviewed::Selection>,
    ) -> Self {
        Self {
            rect: [
                rect.min.x.to_bits(),
                rect.min.y.to_bits(),
                rect.max.x.to_bits(),
                rect.max.y.to_bits(),
            ],
            horizon: horizon.to_bits(),
            seed,
            terrain,
            species: patch.map(|p| p.species),
            color: patch.map(|p| p.color).unwrap_or((0, 0, 0)),
            density: patch.map(|p| p.density).unwrap_or(0.0).to_bits(),
            blooming,
            fruiting,
            water,
            ground: ground.to_array(),
            air,
            ppp: ppp.to_bits(),
            artwork,
        }
    }
}

type SceneCache = super::cache::Cache<SceneKey, Scene>;

/// Where the forage scene's cache lives in egui's data store, so that
/// [`draw_forage`] keeps its signature.
fn scene_cache_id() -> egui::Id {
    egui::Id::new("forage_scene_cache")
}

/// Paint the standing parts of the scene and hand back the result as meshes.
///
/// The drawing routines paint into a `Painter`, which is where the shapes have
/// to come from: they are collected on a scratch layer that is emptied again
/// before the frame ends, so nothing of it reaches the screen by that route.
#[allow(clippy::too_many_arguments)]
fn build_scene(
    ctx: &egui::Context,
    rect: Rect,
    horizon: f32,
    air: &Air,
    seed: u32,
    terrain: Option<Terrain>,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    fruiting: bool,
    water: Option<Shore>,
    ground_base: Color32,
    artwork: Option<reviewed::Selection>,
) -> Scene {
    let ppp = ctx.pixels_per_point();
    let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("forage_scene_build"));
    let p = Painter::new(ctx.clone(), layer, rect);

    // Water lays its own surface right up to the horizon, so the land behind
    // it is only the ridges standing above the waterline — and only if there
    // is a coast in sight to stand them on.
    if water.is_none_or(|s| s != Shore::OutOfSight) {
        draw_hills(&p, rect, horizon, air, seed);
    }
    let mut art = None;
    let anchors = match water {
        // Water isn't foraged for nectar — bees collect water here — so it
        // gets its own scene rather than a plant, whatever (if anything) grows.
        Some(shore) => draw_water(&p, rect, horizon, seed, air, shore),
        None => {
            let ground = if artwork.is_some() {
                ground_material(Terrain::Grass)
            } else {
                ground_base
            };
            draw_ground(&p, rect, horizon, air, ground, seed);
            // Pick the scene from the flora growing here; with no flowers fall
            // back to the terrain so a forest still shows trees and open
            // ground a meadow.
            if let Some(selection) = artwork {
                let (paint, anchors) = reviewed::draw(&p, rect, air, selection, blooming, fruiting);
                art = Some(paint);
                anchors
            } else {
                draw_scene(
                    &p, rect, horizon, patch, blooming, fruiting, terrain, seed, air,
                )
            }
        }
    };
    let back = take_meshes(ctx, layer, ppp);

    // The near rim of growth is the bank the viewer crouches on; out on open
    // water there is no bank.
    if water.is_none_or(|s| s == Shore::Near)
        && !(artwork.is_some() && terrain == Some(Terrain::Town))
    {
        draw_foreground(&p, rect, air, seed, water.is_some());
    }
    let front = take_meshes(ctx, layer, ppp);

    Scene {
        back,
        front,
        anchors,
        artwork: art,
    }
}

/// Empty the scratch layer and hand back what was on it, tessellated and
/// welded into as few meshes as its texture bindings allow. Native paint and
/// approved artwork have separate bindings; their original draw order remains.
fn take_meshes(ctx: &egui::Context, layer: egui::LayerId, ppp: f32) -> Vec<Shape> {
    let list = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    let shapes: Vec<egui::epaint::ClippedShape> = list.all_entries().cloned().collect();
    let mut out: Vec<Shape> = Vec::new();
    let mut cur: Option<Mesh> = None;
    for prim in ctx.tessellate(shapes, ppp) {
        match prim.primitive {
            egui::epaint::Primitive::Mesh(m) => match cur.as_mut() {
                Some(c) if c.texture_id == m.texture_id => c.append(m),
                _ => {
                    if let Some(c) = cur.replace(m)
                        && !c.is_empty()
                    {
                        out.push(Shape::mesh(c));
                    }
                }
            },
            // The standing scene paints no callbacks. If one ever appeared it
            // could not be cached, and dropping it silently would be a hole in
            // the picture, so say so where a test will see it.
            egui::epaint::Primitive::Callback(_) => {
                debug_assert!(false, "the forage scene painted a callback");
            }
        }
    }
    if let Some(c) = cur
        && !c.is_empty()
    {
        out.push(Shape::mesh(c));
    }
    out
}

/// Empty this cache, and say how many times it had built. For the standing
/// geometry diagnostic, which reports a cold frame and a warm one and so needs
/// to be able to put a context back into the cold.
#[cfg(test)]
pub(crate) fn forget_cache(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        let n = d
            .get_temp::<SceneCache>(scene_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0);
        d.remove_temp::<SceneCache>(scene_cache_id());
        n
    })
}

/// How many times this cache has had to build since the context was made.
#[cfg(test)]
pub(crate) fn cache_builds(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        d.get_temp::<SceneCache>(scene_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0)
    })
}

/// Text with a soft drop shadow, so a label stays readable over bright sky or
/// pale blossom alike.
fn shadowed_text(painter: &Painter, pos: Pos2, align: Align2, text: &str, size: f32, col: Color32) {
    let font = FontId::proportional(size);
    painter.text(
        pos + vec2(1.0, 1.0),
        align,
        text,
        font.clone(),
        Color32::from_black_alpha(170),
    );
    painter.text(pos, align, text, font, col);
}

/// The sky: a smooth gradient from the zenith down to the haze at the horizon,
/// the sun (or moon) and the glow it throws around itself, a bank or two of
/// cloud lit from the sun's side, and stars once it is dark enough to see them.
/// The lit part of a disc of radius `r` at `c` whose terminator is a circle of
/// radius `rs` centred `off` away: the region inside the first and outside the
/// second, built as a real shape.
///
/// Drawing a crescent the obvious way — a bright disc with a sky-coloured disc
/// laid over the top — only works where the backdrop is a single flat colour.
/// The sky here is a gradient, and the moon sits inside its own glow, so the
/// covering disc never matched what it was meant to be hiding and read as a
/// dark blot stuck to the moon. Filling the lune itself leaves whatever is
/// behind the moon alone.
fn crescent(painter: &Painter, c: Pos2, r: f32, off: Vec2, rs: f32, fill: Color32) {
    let d = off.length();
    if d <= 1e-3 || d >= r + rs {
        painter.circle_filled(c, r, fill); // nothing bitten out of it: full moon
        return;
    }
    if d + r <= rs {
        return; // swallowed whole: new moon
    }
    // Where the two circles cross. `a` is how far along `off` the crossing
    // chord lies and `hh` is half its length, so the two crossings sit
    // symmetrically either side of the axis through both centres.
    let a = (r * r - rs * rs + d * d) / (2.0 * d);
    let hh = (r * r - a * a).max(0.0).sqrt();
    let axis = off.y.atan2(off.x);
    // Each boundary is then the arc running from one crossing, round the far
    // side from the other circle, to the other crossing.
    let outer = hh.atan2(a);
    let inner = hh.atan2(a - d);
    let c2 = c + off;
    let mut mesh = Mesh::default();
    const STEPS: u32 = 48;
    for k in 0..=STEPS {
        let s = k as f32 / STEPS as f32;
        let to = axis + outer + s * (TAU - 2.0 * outer);
        let ti = axis + inner + s * (TAU - 2.0 * inner);
        mesh.colored_vertex(c + vec2(to.cos(), to.sin()) * r, fill);
        mesh.colored_vertex(c2 + vec2(ti.cos(), ti.sin()) * rs, fill);
    }
    for k in 0..STEPS {
        mesh.add_triangle(k * 2, k * 2 + 1, k * 2 + 2);
        mesh.add_triangle(k * 2 + 1, k * 2 + 3, k * 2 + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint the sky: the gradient, the stars, the sun or moon on its arc, and the
/// clouds.
///
/// It takes the clock rather than an [`Air`] because it is the one part of the
/// scene whose light has to be the *continuous* one — see [`sky_air`], and
/// `the_sun_and_moon_slide_rather_than_step`. Handing it an `Air` would let a
/// caller hand it the snapped one, which is the bug this is the fix for.
fn draw_sky(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    clock: &Clock,
    sub_tick: f32,
    seed: u32,
    time: f32,
) {
    let air = &sky_air(clock, sub_tick);
    // The sky holds its deep colour overhead and brightens only near the
    // horizon, as a real one does.
    let top = rect.top();
    let stops: Vec<(f32, Color32)> = (0..14)
        .map(|b| {
            let f = b as f32 / 13.0;
            (f, lerp(air.zenith, air.haze, f * f))
        })
        .collect();
    vertical_gradient(
        painter,
        Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), horizon + 1.0)),
        &stops,
    );

    // Stars, fading in as the sky darkens.
    let dark = (1.0 - (air.elev + 0.10) * 6.0).clamp(0.0, 1.0);
    if dark > 0.02 {
        for i in 0..70u32 {
            let x = rect.left() + rect.width() * rnd(seed, i + 2000);
            let y = top + (horizon - top) * rnd(seed, i + 2100).powf(1.4) * 0.92;
            let tw =
                0.6 + 0.4 * (time * (0.7 + rnd(seed, i + 2200)) + rnd(seed, i + 2300) * TAU).sin();
            let a = (dark * tw * (90.0 + 120.0 * rnd(seed, i + 2400))).clamp(0.0, 255.0) as u8;
            painter.circle_filled(
                pos2(x, y),
                0.9 + 0.8 * rnd(seed, i + 2500),
                Color32::from_white_alpha(a),
            );
        }
    }

    // The sun by day, the moon by night, each riding the same arc: up from the
    // horizon on one side, across, and down the other.
    let arc = |x: f32, h: f32| {
        pos2(
            rect.left() + rect.width() * x,
            horizon - (horizon - top) * (0.08 + 0.84 * h.clamp(0.0, 1.0)),
        )
    };
    let r = rect.width().min(rect.height()) * 0.032;
    if air.elev > -0.04 {
        // Low sun sits larger, redder and more diffuse, and the glow it throws
        // across the sky is what sells the hour.
        let at = arc(air.sun_x, air.sun_h);
        let low = (1.0 - (air.elev / 0.35).clamp(0.0, 1.0)).powf(1.2);
        let disc = lerp(
            Color32::from_rgb(255, 252, 238),
            Color32::from_rgb(255, 158, 84),
            air.warmth,
        );
        glow(painter, at, r * (8.0 + 18.0 * low), disc, 0.26 + 0.30 * low);
        painter.circle_filled(at, r * (1.0 + 0.35 * low), disc);
    }
    // The moon stands opposite the sun and climbs as the sun sinks, so it rides
    // the mirror of the same arc and is highest at midnight. It is faded in and
    // out across twilight rather than switched, so that it rises and sets at
    // the horizon instead of blinking out halfway up the sky.
    let moon = ((0.02 - air.elev) / 0.14).clamp(0.0, 1.0);
    if moon > 0.01 {
        let at = arc(1.0 - air.sun_x, -air.elev);
        let a = |c: Color32, k: f32| {
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * moon * k) as u8)
        };
        glow(
            painter,
            at,
            r * 6.0,
            Color32::from_rgb(214, 226, 248),
            0.16 * moon,
        );
        crescent(
            painter,
            at,
            r * 0.8,
            vec2(r * 0.3, -r * 0.2),
            r * 0.72,
            a(Color32::from_rgb(228, 234, 248), 1.0),
        );
    }

    // Cloud banks: many small blobs massed together, dark underneath and
    // catching the light on the side facing the sun, each laid down with some
    // transparency so the bank has soft edges rather than a cut-out outline.
    let slant = air.slant();
    for c in 0..4u32 {
        let drift =
            (time * (2.0 + 3.0 * rnd(seed, c + 2600)) + rnd(seed, c + 2700) * 4000.0) * 0.06;
        let cx = rect.left() + (drift % (rect.width() + 240.0)) - 120.0;
        let cy = rect.top() + (horizon - rect.top()) * (0.08 + 0.4 * rnd(seed, c + 2800));
        let w = rect.width() * (0.09 + 0.09 * rnd(seed, c + 2900));
        let h = w * 0.26;
        let base = lerp(air.haze, Color32::from_rgb(252, 248, 244), 0.4);
        let soft =
            |col: Color32, a: u8| Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a);
        let under = soft(air.lit(lerp(base, air.fill, 0.6), 0.1), 52);
        let top_lit = soft(air.lit(base, 1.0), 64);
        for k in 0..16u32 {
            let f = (k as f32 + 0.5) / 16.0;
            let bx = cx + (f - 0.5) * w * 2.6;
            let by = cy + (rnd(seed, c * 20 + k + 3000) - 0.5) * h * 0.9;
            let br = h * (0.55 + 0.7 * rnd(seed, c * 20 + k + 3100)) * (1.0 - (f - 0.5).abs());
            blob(
                painter,
                pos2(bx, by),
                br * 1.7,
                br,
                0.2,
                seed + c * 20 + k,
                under,
            );
        }
        for k in 0..13u32 {
            let f = (k as f32 + 0.5) / 13.0;
            let bx = cx + (f - 0.5) * w * 2.1 + slant * h * 0.5;
            let by = cy - h * 0.38 + (rnd(seed, c * 20 + k + 3200) - 0.5) * h * 0.35;
            let br = h * (0.45 + 0.6 * rnd(seed, c * 20 + k + 3300)) * (1.0 - (f - 0.5).abs());
            blob(
                painter,
                pos2(bx, by),
                br * 1.7,
                br * 0.9,
                0.2,
                seed + c * 20 + k + 7,
                top_lit,
            );
        }
    }
}

/// Distant ridges standing behind the horizon, each further one paler and
/// bluer than the last. Nothing sets depth as cheaply as a few layers of hill
/// receding into the haze.
fn draw_hills(painter: &Painter, rect: Rect, horizon: f32, air: &Air, seed: u32) {
    let ridges = 3;
    for r in 0..ridges {
        // The furthest ridge is drawn first, highest and most washed out.
        let depth = 1.0 - (r as f32 + 0.6) / ridges as f32;
        let base = air.lit(Color32::from_rgb(74, 104, 86), 0.35);
        let col = air.far(base, 0.5 + 0.45 * depth);
        let amp = rect.height() * (0.03 + 0.05 * depth);
        let lift = rect.height() * (0.015 + 0.075 * depth);
        let steps = 48;
        let mut pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let f = i as f32 / steps as f32;
                let x = rect.left() + rect.width() * f;
                let a = rnd(seed, r + 3400) * TAU;
                let b = rnd(seed, r + 3500) * TAU;
                let k = 1.0 + rnd(seed, r + 3600);
                let y = horizon
                    - lift
                    - amp * (0.6 * (f * TAU * k + a).sin() + 0.4 * (f * TAU * (k * 2.3) + b).sin());
                pos2(x, y)
            })
            .collect();
        pts.push(pos2(rect.right(), horizon + 2.0));
        pts.push(pos2(rect.left(), horizon + 2.0));
        painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
}

/// The ground running back to the horizon: far ground washed out by the air
/// over it, near ground darker, warmer and stronger, the join broken by a band
/// of distant scrub so the waterline-straight horizon doesn't read as a ruled
/// edge.
fn draw_ground(painter: &Painter, rect: Rect, horizon: f32, air: &Air, base: Color32, seed: u32) {
    let near = air.lit(gain(base, 0.78), 0.3);
    let lit_far = air.lit(base, 0.5);
    let stops: Vec<(f32, Color32)> = (0..16)
        .map(|b| {
            let f = b as f32 / 15.0;
            // Depth falls away fast just past the horizon, so the haze stays up
            // near the skyline instead of bleaching the whole field.
            (
                f,
                air.far(lerp(lit_far, near, f), (1.0 - f).powf(2.6) * 0.86),
            )
        })
        .collect();
    vertical_gradient(
        painter,
        Rect::from_min_max(pos2(rect.left(), horizon), rect.right_bottom()),
        &stops,
    );

    // A fringe of far-off scrub along the skyline, hazed almost to nothing, so
    // the join between land and sky is a texture rather than a ruled line.
    let scrub = air.far(air.lit(gain(base, 0.72), 0.3), 0.92);
    for i in 0..150u32 {
        let x = rect.left() + rect.width() * rnd(seed, i + 3700);
        let h = 1.2 + 3.2 * rnd(seed, i + 3800);
        // Keep the foliage overlapping the ground even without a ridge behind it.
        let y = horizon + rnd(seed, i + 3850) * 1.5;
        blob(
            painter,
            pos2(x, y - h * 0.25),
            h * 1.3,
            h * 0.45,
            0.3,
            seed + i,
            scrub,
        );
    }

    // Turf: a scatter of small tufts growing with nearness, half of them
    // catching the sun and half in their own shade. Without this the ground is
    // a bare wash of colour, which is most of what makes a scene look flat.
    let slant = air.slant();
    let depth = rect.bottom() - horizon;
    if depth <= 1.0 {
        return;
    }
    for i in 0..520u32 {
        // Bias the scatter downward so tufts crowd toward the viewer in the
        // same way perspective would crowd them.
        let f = rnd(seed, i + 4300).powf(0.55);
        let y = horizon + depth * f;
        let x = rect.left() + rect.width() * rnd(seed, i + 4400);
        let s = depth * 0.055 * (0.06 + f * 0.6);
        let turn = rnd(seed, i + 4500);
        let tint = vary(base, (rnd(seed, i + 4600) - 0.5) * 0.24);
        let col = air.far(
            air.lit(gain(tint, 0.74 + 0.22 * turn), 0.15 + 0.5 * turn),
            (1.0 - f).powf(1.8),
        );
        for b in 0..3u32 {
            let bx = x + (rnd(seed, i * 4 + b + 4700) - 0.5) * s * 1.6;
            draw_blade(
                painter,
                pos2(bx, y),
                s * (0.7 + 0.9 * rnd(seed, i * 4 + b + 4800)),
                (rnd(seed, i * 4 + b + 4900) - 0.5) * 0.9 + slant * 0.25,
                s * 0.22,
                col,
            );
        }
    }
}

/// A dark, close rim of growth along the bottom of the frame, thrown out of
/// focus by its nearness: a few big soft leaves and blades the viewer is
/// crouched behind. It frames the picture and puts the scene at a distance,
/// rather than pressed flat against the glass.
fn draw_foreground(painter: &Painter, rect: Rect, air: &Air, seed: u32, water: bool) {
    let tone = if water {
        Color32::from_rgb(38, 66, 60)
    } else {
        Color32::from_rgb(40, 62, 36)
    };
    let col = air.lit(tone, 0.18);
    // Near things out of focus lose their edge, so each blade is laid down as
    // overlapping translucent passes rather than as one hard shape, and a dense
    // fringe of them reads as a soft band rather than a row of scratches.
    let y = rect.bottom();
    for i in 0..46u32 {
        let x = rect.left() + rect.width() * rnd(seed, i + 3900);
        let h = rect.height() * (0.05 + 0.12 * rnd(seed, i + 4000));
        let lean = (rnd(seed, i + 4100) - 0.5) * h * 1.2;
        let w = 3.0 + 6.0 * rnd(seed, i + 4200);
        for pass in 0..3 {
            let k = 1.0 + pass as f32 * 0.55;
            let a = 46 - pass * 12;
            let soft = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a as u8);
            draw_blade(painter, pos2(x, y + 6.0), h, lean, w * k, soft);
        }
    }
    // The corners are closest of all, so they go furthest toward silhouette.
    let deep = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 60);
    for &(cx, dir) in &[(rect.left(), 1.0f32), (rect.right(), -1.0)] {
        for i in 0..6u32 {
            let x = cx + dir * rect.width() * 0.035 * i as f32;
            let h = rect.height() * (0.1 + 0.13 * rnd(seed, i + 4300));
            for pass in 0..3 {
                draw_blade(
                    painter,
                    pos2(x, y + 8.0),
                    h,
                    dir * h * 0.5,
                    9.0 + 5.0 * pass as f32,
                    deep,
                );
            }
        }
    }
}

/// A soft darkening around the edges of the frame. egui has no radial
/// gradient, so it is built from nested translucent rings — enough to settle
/// the eye in the middle without being seen as an effect.
fn draw_vignette(painter: &Painter, rect: Rect, air: &Air) {
    let (nx, ny) = (20usize, 14usize);
    // Daylight needs more of it than night, which is already dark at the edges.
    let strength = 52.0 + 32.0 * air.light;
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
            // Distance from the middle, 0 at the centre and 1 in the corners.
            let d = (((u - 0.5) * 2.0).powi(2) + ((v - 0.5) * 2.0).powi(2)).sqrt() / 2.0f32.sqrt();
            let a = strength * smoothstep(((d - 0.42) / 0.58).clamp(0.0, 1.0));
            mesh.colored_vertex(
                pos2(
                    rect.left() + rect.width() * u,
                    rect.top() + rect.height() * v,
                ),
                Color32::from_black_alpha(a as u8),
            );
        }
    }
    let at = |i: usize, j: usize| (j * (nx + 1) + i) as u32;
    for j in 0..ny {
        for i in 0..nx {
            mesh.add_triangle(at(i, j), at(i + 1, j), at(i, j + 1));
            mesh.add_triangle(at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn centre_note(painter: &Painter, rect: Rect, text: &str) {
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(18.0),
        Color32::from_rgb(228, 230, 240),
    );
}

/// Draw the scene for this tile and return the blossom anchor points the bees
/// work. The scene is chosen from the flora in bloom here; with no flowers it
/// falls back to the terrain, so a forest tile still shows trees and open ground
/// a grassy meadow. `patch` sets the plant's form and look even when it is out
/// of season; `blooming` gates the blossoms — when it is false the plant is
/// drawn bare (no blossoms) and no anchors are returned, so an off-season field
/// reads as bare bramble/bare trees rather than sprouting flowers.
#[allow(clippy::too_many_arguments)]
fn draw_scene(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    fruiting: bool,
    terrain: Option<Terrain>,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    // A town hex is somebody's front garden, whatever grows on it, so the
    // garden is the setting and the tile's own plant is drawn *into* it by
    // growth form (see `draw_garden`) rather than replacing it. That matters
    // because a landmark crop never passes through the vegetation layer: an
    // orchard footprint puts apple trees on 2,653 town hexes, and those want
    // trees in the garden, not a garden instead of the trees.
    if terrain == Some(Terrain::Town) {
        return draw_garden(painter, rect, horizon, patch, blooming, seed, air);
    }
    let form = patch.map(|p| p.species.form()).unwrap_or(match terrain {
        Some(Terrain::Forest) => GrowthForm::Tree,
        _ => GrowthForm::Meadow,
    });
    match form {
        GrowthForm::Tree => draw_forest(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Bush => draw_bush(painter, rect, horizon, patch, blooming, fruiting, seed, air),
        GrowthForm::Rows => draw_rows(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Meadow => draw_meadow(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Garden => draw_garden(painter, rect, horizon, patch, blooming, seed, air),
    }
}

/// The leaf colour a tree of this patch's species wears: its own canopy tint
/// where it has one, a plain leaf green where it does not.
fn tree_tint(patch: Option<&FlowerPatch>) -> Color32 {
    patch
        .and_then(|p| p.species.canopy_tint())
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(66, 132, 72))
}

/// A little forest: a receding back row of small, hazy trees, a scattered mid
/// row and one big main tree set off-centre, so a wooded tile reads as a stand
/// of trees rather than a lone specimen on a stage. Each tree wears the
/// species' canopy tint and, when the tile is in bloom, a scatter of blossoms;
/// the mid and main trees' blossoms are returned as the anchors the bees work.
fn draw_forest(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let ground = horizon;
    let span = rect.width().min(rect.height());
    let tint = tree_tint(patch);
    let mut anchors = Vec::new();

    // Distant back row, small and washed into the haze just above the horizon.
    let bg = 9;
    for i in 0..bg {
        let f = (i as f32 + 0.5) / bg as f32 + (rnd(seed, i + 400) - 0.5) * 0.09;
        let x = rect.left() + rect.width() * (0.02 + 0.96 * f);
        let h = rect.height() * (0.11 + 0.06 * rnd(seed, i + 410));
        let cr = (span * 0.085).max(11.0) * (0.75 + 0.5 * rnd(seed, i + 420));
        draw_one_tree(
            painter,
            x,
            ground + 2.0,
            h,
            cr,
            tint,
            patch,
            blooming,
            seed ^ i.wrapping_mul(1009),
            air,
            0.62,
            None,
            &mut anchors,
        );
    }

    // The main tree sits off to one side of the frame — dead centre is what
    // makes a picture look posed — and the mid row fills the other side.
    let left = rnd(seed, 460) < 0.5;
    let main_fx = if left { 0.33 } else { 0.67 };
    let mut mid: Vec<f32> = (0..4)
        .map(|k| {
            let span = if left { (0.58, 0.98) } else { (0.02, 0.42) };
            span.0 + (span.1 - span.0) * ((k as f32 + 0.5) / 4.0 + (rnd(seed, k + 470) - 0.5) * 0.2)
        })
        .collect();
    mid.push(main_fx + if left { -0.22 } else { 0.22 });
    for (k, &fx) in mid.iter().enumerate() {
        let i = k as u32;
        let x = rect.left() + rect.width() * fx.clamp(0.02, 0.98);
        let h = rect.height() * (0.20 + 0.08 * rnd(seed, i + 430));
        let cr = (span * 0.13).max(18.0) * (0.85 + 0.3 * rnd(seed, i + 440));
        draw_one_tree(
            painter,
            x,
            ground + 6.0,
            h,
            cr,
            tint,
            patch,
            blooming,
            seed.wrapping_add(i.wrapping_mul(2003)),
            air,
            0.28,
            Some(0.75),
            &mut anchors,
        );
    }

    // The main tree, nearest the viewer and heaviest with blossom.
    let cx = rect.left() + rect.width() * main_fx;
    let h = rect.height() * 0.36;
    let cr = (span * 0.21).max(28.0);
    draw_one_tree(
        painter,
        cx,
        ground + 14.0,
        h,
        cr,
        tint,
        patch,
        blooming,
        seed,
        air,
        0.0,
        Some(1.0),
        &mut anchors,
    );

    anchors
}

/// How a bush-form species is built.
///
/// `GrowthForm::Bush` is five plants, not one: blackberry, gorse, tea-tree,
/// prickly box and ivy. They used to share a single drawing — an ellipse of
/// overlapping blobs — which made them differ only in the colour and shape of
/// their blossom. Side by side on the map that reads as the same shrub five
/// times, and a climber drawn as a mound is simply the wrong plant.
struct BushForm {
    /// The whole plant, ground to the top of its growth, in metres.
    height_m: f32,
    habit: Habit,
    /// This species' own foliage colour, from the canopy tint the model
    /// already carries, so the drawing and the map agree.
    leaf: Color32,
    /// How many canes, stems or shoots the plant is built from.
    stems: u32,
}

/// The habits the five bush species actually have.
enum Habit {
    /// Blackberry. A thicket of canes "erect, arching or trailing … up to 6 m
    /// in length" which "root at the tip where they touch the ground"
    /// (NRE Tasmania / Biosecurity Tasmania, blackberry declared-weed
    /// profile, accessed 2026-10-18). That is an arched, hooped, see-through
    /// tangle, and the space under an arch is the point of it.
    Bramble,
    /// Gorse. Deliberately *not* porous: Weeds of Australia describes
    /// *Ulex europaeus* as "an upright, dense (i.e. much-branched), spiny
    /// shrub usually growing 60-250 cm tall". A dense spiny mound is what
    /// gorse is, so it keeps a mound — with its spines showing — and is
    /// exempt by name from the porosity rule the bramble is held to.
    DenseMound,
    /// Tea-tree and prickly box: upright, multi-stemmed, open-crowned shrubs.
    ///
    /// These two genuinely do share a form. PFAF gives *Leptospermum
    /// scoparium* as an evergreen shrub "growing to 5 m by 3 m", form
    /// "irregular or sprawling, rounded"; PlantNET gives *Bursaria spinosa*
    /// subsp. *lasiophylla* as a "multi-stemmed shrub usually less than 5 m
    /// high", with branches "usually spinose". Both are therefore drawn as a
    /// fan of straight stems from a tight base with foliage carried at the
    /// ends, and they are told apart by the three parameters that really
    /// differ: height, leaf colour, and whether the stems carry thorns —
    /// bursaria's do, tea-tree's do not.
    Shrub { thorns: bool },
    /// Ivy. Not a bush at all: a climber that hauls itself up something by
    /// "short aerial roots that attach to supporting structures" and "when
    /// climbing up tall vegetation … can reach up to 20 m or more in height"
    /// (Weeds of Australia, *Hedera helix*, accessed 2026-10-18).
    ///
    /// It is drawn climbing, because that is the whole of what makes it
    /// recognisable — and because of a fact that decides the composition:
    /// ivy flowers only once it has climbed into the light. NC State
    /// Extension: "The plant grows in two stages. The juvenile stage is the
    /// climbing, spreading stage, producing thick green, glossy leaves on
    /// non-flowering stems with adventitious roots. The adult stage is the
    /// shrubby non-climbing stage in which stems do not spread or climb, but
    /// do produce clusters of greenish-white flowers". So a flowering ivy is
    /// a climbing stand with an adult crown on top, and it shows *both* leaf
    /// forms at once — lobed juvenile leaves on the climbing stems below,
    /// unlobed adult leaves in the flowering crown.
    Climber,
}

/// Fruit, as a thing separate from flowers.
///
/// Every bush used to carry the same purple-black sphere with the same wet
/// catchlight — one hard-coded `berry` colour applied to blackberry, ivy,
/// gorse, tea-tree and bursaria alike, at a fixed one position in four,
/// whenever the patch was in bloom. That is three errors at once: the wrong
/// colour on four of the five, fruit on two species that bear nothing of the
/// kind, and flowers and ripe fruit together in *every* month of the year,
/// which happens on no plant anywhere. (A brief overlap is real — a bramble
/// does carry its last flowers beside its first ripe fruit — and
/// `fruit_follows_flower_instead_of_accompanying_it` allows exactly that much
/// and no more.)
struct Fruit {
    /// Months between flowering and ripe fruit. The fruit season is the bloom
    /// window slid this far down the calendar; see [`fruiting_now`].
    lag: f32,
    colour: Color32,
    /// Berries in one head. A bramble's "berry" is one aggregate fruit of
    /// many drupelets packed tight; ivy's is a loose rounded umbel of many
    /// separate small berries. Drawing both as a cluster and varying the
    /// count and the spacing is what tells them apart.
    per_head: u32,
    /// One berry's radius, as a fraction of the plant's drawn height.
    berry: f32,
    /// How far a head's berries spread, in berry radii.
    spread: f32,
    /// A wet specular catchlight. A bramble drupelet has one; an ivy berry is
    /// matte and does not.
    gloss: bool,
    /// Heads on a fully grown plant at density 1.
    heads: u32,
}

/// What `sp` bears as fruit, if the scene draws any for it.
///
/// Only the two species with a conspicuous fleshy fruit are here. Gorse bears
/// a hairy pod, tea-tree a hard woody capsule and bursaria a dry papery one;
/// none of the three is a berry, and drawing one on them is what made all five
/// bush species read as blackberries.
fn fruit_of(sp: Species) -> Option<Fruit> {
    match sp {
        // Blackberry: the aggregate fruit, which ripens after the flowers are
        // over. The model's own bloom comment says so — "Flowers Nov–Jan; the
        // fruit the plant is notorious for comes after" — and a two-month lag
        // puts the fruit in January to March, which is the Tasmanian bramble
        // season. Drupelet count is a judgement, not a sourced figure.
        Species::Blackberry => Some(Fruit {
            lag: 2.0,
            colour: Color32::from_rgb(34, 18, 40),
            per_head: 7,
            berry: 0.016,
            spread: 1.5,
            gloss: true,
            heads: 14,
        }),
        // Ivy: small matte blue-black berries in a tight rounded umbel on a
        // short stalk. They ripen long after the autumn flowers — a lag that
        // puts them in late winter and spring, which is when ivy fruit is on
        // the plant. The exact months are not sourced; see the unsourced list.
        Species::Ivy => Some(Fruit {
            lag: 5.5,
            colour: Color32::from_rgb(26, 28, 38),
            per_head: 11,
            berry: 0.011,
            spread: 2.1,
            gloss: false,
            heads: 9,
        }),
        _ => None,
    }
}

/// Whether `sp` is carrying ripe fruit at calendar position `t`.
///
/// Fruit follows flowering rather than accompanying it, so the fruit season is
/// the species' own bloom window slid [`Fruit::lag`] months later. That keeps
/// one calendar — the model's — rather than inventing a second one, and it
/// means a species whose flowering is re-sourced takes its fruit with it.
fn fruiting_now(sp: Species, t: f32) -> bool {
    let Some(f) = fruit_of(sp) else {
        return false;
    };
    sp.bloom_at(t - f.lag) >= 0.5
}

/// How far below the horizon a bush stands, as a fraction of the ground band.
///
/// Measured, not chosen: at 0.55 of the band the ground-plane law gives about
/// 151 px per metre on a 1600×1000 frame, so a 2 m bramble draws a little over
/// 300 px — which is the size the old drawing's *nominal* `bh` was. The old
/// drawing then overshot it badly, because the canes ran to 1.4 `bh` and the
/// clumps to 0.62 `bh` either side of a centre already 0.35 `bh` up: on a
/// 1540×1100 window the bramble measured about 550 px tall rather than 330.
///
/// Under the law a bush's drawn height tracks its species' own height instead
/// of the frame's: measured, every species now stands between 1.0 and 1.35
/// times the law's prediction, the surplus being foliage and cane tips that
/// legitimately break the plane of the nominal top. That is a long way from
/// the old 1.67×, and it is a *stated* band rather than an accident — the test
/// `a_bush_is_the_size_its_species_is` holds each species inside it and holds
/// the taller species taller.
const BUSH_BASE_U: f32 = 0.55;

/// Where a bush stands across the frame.
///
/// Pulled out of [`draw_bush`] so a test can ask about the plant the scene
/// actually drew rather than about its own copy of the formula, which is the
/// kind of duplicate that silently stops agreeing.
fn bush_centre(rect: Rect, seed: u32) -> f32 {
    rect.center().x + (rnd(seed, 600) - 0.5) * rect.width() * 0.18
}

/// The form of each bush species.
fn bush_form(sp: Species) -> BushForm {
    let tint = sp
        .canopy_tint()
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(66, 106, 62));
    let (height_m, habit, stems) = match sp {
        // Thickets "two or more metres in height" — NRE Tasmania.
        Species::Blackberry => (2.0, Habit::Bramble, 13),
        // "Usually growing 60-250 cm tall" — Weeds of Australia. 1.6 m sits
        // inside the cited range; the exact figure is a choice within it.
        Species::Gorse => (1.6, Habit::DenseMound, 9),
        // PFAF gives *L. scoparium* "to 5 m"; 3 m is a choice inside that for
        // a shrub standing in scrub rather than a specimen at its maximum.
        Species::TeaTree => (3.0, Habit::Shrub { thorns: false }, 7),
        // PlantNET: a multi-stemmed shrub "usually less than 5 m high".
        Species::Bursaria => (3.6, Habit::Shrub { thorns: true }, 7),
        // The tallest of its supports, not the plant: ivy itself climbs
        // "20 m or more", which no frame of this scene can hold. It is drawn
        // over a corner of dead wood whose biggest piece is a broken stump
        // about 3 m tall, which is a framing choice in the same way `EYE_M`
        // is — the sourced fact being used is that it climbs at all.
        Species::Ivy => (3.0, Habit::Climber, 5),
        _ => (2.0, Habit::Bramble, 13),
    };
    BushForm {
        height_m,
        habit,
        leaf: tint,
        stems,
    }
}

/// A place on a plant where foliage is actually drawn, and so the only sort of
/// place a flower, a berry or a bee may be.
///
/// The old bush scattered its blossom over the plant's *nominal* ellipse,
/// which worked only because the mound was solid enough that "inside the
/// ellipse" and "on a leaf" nearly coincided. The moment the silhouette has
/// holes in it that stops being true and flowers — with bees on them — hang in
/// mid-air. This is the tree's fix applied to every other form: hang blossom on
/// the structure that was drawn.
#[derive(Clone, Copy)]
struct Node {
    pos: Pos2,
    /// How far a flower may sit from the node's centre.
    r: f32,
    /// How big a flower on this node is, against one on the nearest foliage
    /// of the same plant. A stand of ivy carries crowns at more than one
    /// depth, and under the ground-plane law a crown further back is smaller;
    /// without this its flowers would come out the size of the near plant's
    /// and undo the perspective the supports are placed by.
    scale: f32,
}

/// A single pointed leaf blade: a rounded base swelling to a point along
/// `dir`. Six points, convex, and unlike a [`blob`] it has a *tip* — which is
/// the difference between a leaf and a bubble, and the thing the owner could
/// not find anywhere in the ivy.
fn leaf_blade(painter: &Painter, base: Pos2, dir: Vec2, len: f32, w: f32, fill: Color32) {
    if len < 0.8 {
        return;
    }
    let d = dir.normalized();
    let n = vec2(-d.y, d.x);
    let at = |along: f32, across: f32| base + d * (len * along) + n * (w * across);
    painter.add(Shape::convex_polygon(
        vec![
            base,
            at(0.28, 0.95),
            at(0.66, 0.72),
            at(1.0, 0.0),
            at(0.66, -0.72),
            at(0.28, -0.95),
        ],
        fill,
        Stroke::NONE,
    ));
}

/// A juvenile ivy leaf: the palmate, pointed blade everyone pictures.
///
/// *Hedera helix* carries "palmately five-lobed juvenile leaves on creeping
/// and climbing stems" and "unlobed cordate adult leaves on fertile flowering
/// stems exposed to full sun"; the lobe count is given variously as three to
/// five. It is drawn as three blades fanned from the petiole rather than as
/// one lobed outline, because egui fills convex polygons and a lobed leaf is
/// not one — three convex blades cost three small polygons where a concave
/// path would cost a tessellated mesh, and they read the same.
fn ivy_leaf(painter: &Painter, base: Pos2, angle: f32, len: f32, fill: Color32) {
    for (k, (turn, f)) in [(-0.85_f32, 0.72), (0.0, 1.0), (0.85, 0.72)]
        .into_iter()
        .enumerate()
    {
        let a = angle + turn;
        let _ = k;
        leaf_blade(
            painter,
            base,
            vec2(a.cos(), a.sin()),
            len * f,
            len * 0.30 * f,
            fill,
        );
    }
}

/// A quadratic arc through three control points — the shape a cane takes when
/// it leaves the ground, rises, and comes over.
fn arc_at(p0: Pos2, c: Pos2, p1: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    pos2(
        u * u * p0.x + 2.0 * u * t * c.x + t * t * p1.x,
        u * u * p0.y + 2.0 * u * t * c.y + t * t * p1.y,
    )
}

/// A bush, drawn as whichever plant it actually is. Returns the blossoms the
/// bees work.
#[allow(clippy::too_many_arguments)]
fn draw_bush(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    fruiting: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let species = patch.map(|p| p.species).unwrap_or(Species::Blackberry);
    let form = bush_form(species);
    let band = rect.bottom() - horizon;
    let base_y = horizon + band * BUSH_BASE_U;
    let pxm = px_per_metre(base_y, horizon);
    // Ivy's support is the one plant tall enough to run off the top of the
    // frame on a short window, so it is held inside it.
    let h = (form.height_m * pxm).min((base_y - rect.top()) * 0.92);
    let cx = bush_centre(rect, seed);

    // A few low thickets behind, washed back, so the plant is part of a run of
    // scrub rather than a single mound dropped on bare ground.
    //
    // Not for a climber. These blobs are leafy mounds, and a leafy mound is
    // precisely what the ivy scene must stop reading as; ivy brings its own
    // backdrop of dead wood instead (see [`draw_climber`]).
    if drawing("thicket") && !matches!(form.habit, Habit::Climber) {
        let far_leaf = desat(form.leaf, 0.25);
        for i in 0..7u32 {
            let x = rect.left() + rect.width() * rnd(seed, i + 610);
            let y = horizon + (rect.bottom() - horizon) * 0.06 * rnd(seed, i + 620);
            let r = h * (0.09 + 0.07 * rnd(seed, i + 630));
            blob(
                painter,
                pos2(x, y - r * 0.4),
                r * 1.9,
                r,
                0.25,
                seed + i + 9,
                air.far(air.lit(far_leaf, 0.5), 0.55),
            );
        }
    }

    air.cast_shadow(painter, pos2(cx, base_y), h * 0.9, h);

    let nodes = match form.habit {
        Habit::Bramble => draw_bramble(painter, cx, base_y, h, &form, seed, air),
        Habit::DenseMound => draw_dense_mound(painter, cx, base_y, h, &form, seed, air),
        Habit::Shrub { .. } => draw_upright_shrub(painter, cx, base_y, h, &form, seed, air),
        Habit::Climber => draw_climber(
            painter,
            cx,
            base_y,
            h,
            &form,
            seed,
            air,
            horizon,
            rect.top(),
        ),
    };

    hang_blossom(
        painter, air, &nodes, patch, blooming, fruiting, h, pxm, seed,
    )
}

/// The bramble: built from canes outward, with the leaf mass hung on them.
///
/// The old drawing went mound → clumps → canes, which buried the canes inside
/// an envelope of 92 overlapping blobs: a `sqrt`-distributed radius is exactly
/// the distribution that fills a disc *uniformly*, so the silhouette was an
/// ellipse and its interior had no holes at all. The canes were there — eleven
/// of them — but they only ever showed as a few bare wires poking above the
/// crown. This inverts the order: the canes are the plant, the leaves belong to
/// the canes, and the old mound is demoted to a low understorey of dead litter
/// and last year's growth, which is where that mass actually is.
fn draw_bramble(
    painter: &Painter,
    cx: f32,
    base_y: f32,
    h: f32,
    form: &BushForm,
    seed: u32,
    air: &Air,
) -> Vec<Node> {
    let mut nodes = Vec::new();
    let crown = h * 1.05;
    let wood = Color32::from_rgb(86, 62, 46);

    // The understorey: halved from twelve blobs to six and confined to the
    // lowest 0.38 of the plant, so it can no longer set the outline.
    if drawing("understorey") {
        for i in 0..6u32 {
            let f = (i as f32 + 0.5) / 6.0;
            let x = cx - crown * 0.42 + crown * 0.84 * f + (rnd(seed, i + 200) - 0.5) * crown * 0.1;
            let r = h * (0.13 + 0.07 * rnd(seed, i + 230));
            blob(
                painter,
                pos2(x, base_y - r * 0.55),
                r * 1.5,
                r * 0.8,
                0.3,
                seed.wrapping_add(i * 13),
                air.lit(gain(form.leaf, 0.72), 0.12),
            );
        }
    }

    for i in 0..form.stems {
        let f = (i as f32 + 0.5) / form.stems as f32;
        let root = pos2(
            cx - crown * 0.5 + crown * f + (rnd(seed, i + 70) - 0.5) * crown * 0.05,
            base_y,
        );
        let dir = if rnd(seed, i + 110) < 0.5 { -1.0 } else { 1.0 };
        let kind = rnd(seed, i + 90);
        // Three kinds of cane from one generator, in the proportions the weed
        // profile describes: "erect, arching or trailing".
        let (ctrl, tip) = if kind < 0.25 {
            // Erect. Rises nearly straight and sets the ragged top.
            let top = h * (0.95 + 0.2 * rnd(seed, i + 130));
            (
                root + vec2(dir * h * 0.05, -top * 0.62),
                root + vec2(dir * h * 0.12, -top),
            )
        } else if kind < 0.75 {
            // Arching. Peaks high and comes down again; the space under the
            // arch is a hole, and the holes are the entire point.
            let peak = h * (0.70 + 0.30 * rnd(seed, i + 140));
            let travel = h * (0.50 + 0.40 * rnd(seed, i + 150));
            let end = h * (0.28 + 0.30 * rnd(seed, i + 160));
            (
                root + vec2(dir * travel * 0.5, -peak * 1.55),
                root + vec2(dir * travel, -end),
            )
        } else {
            // Tip-rooting: right over and back to the ground, a hoop with sky
            // inside it. The most characteristic bramble shape there is, and
            // cited behaviour rather than invention.
            let peak = h * (0.52 + 0.26 * rnd(seed, i + 170));
            let travel = h * (0.55 + 0.45 * rnd(seed, i + 180));
            (
                root + vec2(dir * travel * 0.5, -peak * 2.0),
                root + vec2(dir * travel, 0.0),
            )
        };

        if drawing("canes") {
            let segs = 8;
            let mut prev = root;
            for s in 1..=segs {
                let t = s as f32 / segs as f32;
                let p = arc_at(root, ctrl, tip, t);
                painter.line_segment(
                    [prev, p],
                    Stroke::new(
                        (h * 0.011 * (1.0 - 0.55 * t)).max(1.0),
                        air.lit(wood, 0.3 + 0.5 * t),
                    ),
                );
                prev = p;
            }
            // Thorns, which is how a bramble holds on to everything it meets.
            for &t in &[0.34_f32, 0.62, 0.84] {
                let p = arc_at(root, ctrl, tip, t);
                let q = arc_at(root, ctrl, tip, (t + 0.06).min(1.0));
                let along = (q - p).normalized();
                let out = vec2(-along.y, along.x) * h * 0.022;
                painter.line_segment(
                    [p, p + out - along * h * 0.012],
                    Stroke::new(1.0, air.lit(wood, 0.85)),
                );
            }
        }

        // Leaf nodes rather than a leaf field. Five three-leaflet clusters up
        // each cane, spaced far enough apart that they cannot merge into one
        // continuous mass: the cluster's reach is held under half the gap to
        // its neighbour, which is the constructive guarantee of porosity.
        let node_r = h * 0.042;
        for k in 0..5u32 {
            let t = 0.20 + 0.17 * k as f32;
            let p = arc_at(root, ctrl, tip, t);
            nodes.push(Node {
                pos: p,
                r: node_r,
                scale: 1.0,
            });
            if !drawing("leaves") {
                continue;
            }
            let spin = rnd(seed, i * 8 + k + 500) * TAU;
            let tone = vary(form.leaf, (rnd(seed, i * 8 + k + 540) - 0.5) * 0.4);
            let n = 0.45 + 0.45 * rnd(seed, i * 8 + k + 560);
            for l in 0..3u32 {
                let a = spin + l as f32 / 3.0 * TAU;
                leaf_blade(
                    painter,
                    p,
                    vec2(a.cos(), a.sin() * 0.8),
                    node_r * 1.5,
                    node_r * 0.5,
                    air.lit(tone, n),
                );
            }
        }
    }
    nodes
}

/// Gorse: a dense spiny mound, and deliberately so.
///
/// This is the species a blanket "a bush must be see-through" rule would get
/// wrong. Weeds of Australia calls *Ulex europaeus* "dense (i.e.
/// much-branched), spiny", and the silhouette test exempts it by name. What it
/// does take from this work is the ground-plane size, its own leaf colour, and
/// blossom hung on the mound it is actually drawn with rather than on a
/// nominal ellipse.
fn draw_dense_mound(
    painter: &Painter,
    cx: f32,
    base_y: f32,
    h: f32,
    form: &BushForm,
    seed: u32,
    air: &Air,
) -> Vec<Node> {
    let mut nodes = Vec::new();
    let bw = h * 1.15;
    let centre = pos2(cx, base_y - h * 0.45);
    let slant = air.slant();
    if drawing("understorey") {
        for i in 0..10u32 {
            let a = rnd(seed, i + 200) * TAU;
            let d = rnd(seed, i + 230).sqrt();
            let c = centre + vec2(a.cos() * bw * 0.4 * d, a.sin() * h * 0.42 * d);
            let r = h * (0.18 + 0.1 * rnd(seed, i + 260));
            blob(
                painter,
                c,
                r * 1.5,
                r,
                0.26,
                seed.wrapping_add(i * 13),
                air.lit(form.leaf, 0.1),
            );
        }
    }
    let mut clumps: Vec<(f32, Pos2, f32, u32)> = (0..34u32)
        .map(|i| {
            let a = rnd(seed, i + 300) * TAU;
            let d = rnd(seed, i + 340).sqrt();
            let off = vec2(a.cos() * bw * 0.46 * d, a.sin() * h * 0.48 * d);
            let up = (-off.y / (h * 0.48)).clamp(-1.0, 1.0);
            let side = (off.x / (bw * 0.46)).clamp(-1.0, 1.0) * slant;
            let n = ((up * 0.58 + side * 0.32 + 0.36) * (0.7 + 0.6 * rnd(seed, i + 380)))
                .clamp(0.0, 1.0);
            (n, centre + off, h * (0.09 + 0.08 * rnd(seed, i + 420)), i)
        })
        .collect();
    // Painted darkest-first so the sunlit clumps sit on top; the nodes are
    // indexed by each clump's own ordinal afterwards, never by this order,
    // because the order changes as the sun crosses the sky.
    clumps.sort_by(|a, b| a.0.total_cmp(&b.0));
    nodes.resize(
        34,
        Node {
            pos: centre,
            r: 1.0,
            scale: 1.0,
        },
    );
    for (n, c, r, i) in clumps {
        nodes[i as usize] = Node {
            pos: c,
            r: r * 0.7,
            scale: 1.0,
        };
        if !drawing("leaves") {
            continue;
        }
        let tone = vary(form.leaf, (rnd(seed, i + 460) - 0.5) * 0.4);
        blob(
            painter,
            c,
            r * 1.45,
            r * 0.8,
            0.32,
            seed.wrapping_add(i * 29),
            air.lit(tone, n),
        );
        // The spines, which are what gorse has instead of leaves.
        if drawing("canes") && r > h * 0.11 {
            for k in 0..3u32 {
                let a = rnd(seed, i * 8 + k + 700) * TAU;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment(
                    [c + d * r * 0.6, c + d * r * 1.5],
                    Stroke::new(1.0, air.lit(gain(form.leaf, 0.8), 0.9)),
                );
            }
        }
    }
    nodes
}

/// Tea-tree and prickly box: a fan of straight stems from a tight base, the
/// foliage carried out at their ends, and plenty of sky between them. An open
/// crown on visible stems is what both of these are, and it is a different
/// silhouette from a bramble's hooped tangle and from gorse's solid mound.
fn draw_upright_shrub(
    painter: &Painter,
    cx: f32,
    base_y: f32,
    h: f32,
    form: &BushForm,
    seed: u32,
    air: &Air,
) -> Vec<Node> {
    // The habit already says whether this shrub is armed; taking it a second
    // time as its own argument would let the two disagree.
    let thorns = matches!(form.habit, Habit::Shrub { thorns: true });
    let mut nodes = Vec::new();
    let wood = Color32::from_rgb(104, 88, 72);
    for i in 0..form.stems {
        let f = (i as f32 + 0.5) / form.stems as f32 - 0.5;
        let root = pos2(cx + f * h * 0.14, base_y);
        let top = h * (0.72 + 0.32 * rnd(seed, i + 130));
        let tip = root + vec2(f * h * 1.0 + (rnd(seed, i + 150) - 0.5) * h * 0.1, -top);
        let ctrl = root + vec2(f * h * 0.3, -top * 0.6);
        if drawing("canes") {
            let segs = 5;
            let mut prev = root;
            for s in 1..=segs {
                let t = s as f32 / segs as f32;
                let p = arc_at(root, ctrl, tip, t);
                painter.line_segment(
                    [prev, p],
                    Stroke::new(
                        (h * 0.014 * (1.0 - 0.5 * t)).max(1.0),
                        air.lit(wood, 0.25 + 0.5 * t),
                    ),
                );
                prev = p;
            }
            if thorns {
                for &t in &[0.55_f32, 0.8] {
                    let p = arc_at(root, ctrl, tip, t);
                    painter.line_segment(
                        [p, p + vec2(h * 0.03 * f.signum(), -h * 0.01)],
                        Stroke::new(1.0, air.lit(wood, 0.9)),
                    );
                }
            }
        }
        // Foliage out at the ends of the stems, which is what makes the crown
        // open rather than massed.
        let node_r = h * 0.06;
        for k in 0..4u32 {
            let t = 0.52 + 0.16 * k as f32;
            let p = arc_at(root, ctrl, tip, t);
            nodes.push(Node {
                pos: p,
                r: node_r,
                scale: 1.0,
            });
            if !drawing("leaves") {
                continue;
            }
            let tone = vary(form.leaf, (rnd(seed, i * 8 + k + 540) - 0.5) * 0.35);
            let n = 0.45 + 0.45 * rnd(seed, i * 8 + k + 560);
            blob(
                painter,
                p,
                node_r * 1.3,
                node_r * 0.9,
                0.35,
                seed.wrapping_add(i * 8 + k + 77),
                air.lit(tone, n),
            );
        }
    }
    nodes
}

/// How high ivy has to have climbed before it flowers, in metres.
///
/// *Hedera helix* "grows in two stages. The juvenile stage is the climbing,
/// spreading stage, producing thick green, glossy leaves on non-flowering
/// stems with adventitious roots. The adult stage is the shrubby non-climbing
/// stage in which stems do not spread or climb, but do produce clusters of
/// greenish-white flowers" (NC State Extension), and the adult form is carried
/// on stems "exposed to full sun". So a flowering crown belongs on top of a
/// support the ivy has actually got up and into the light, and ivy creeping
/// over the ground or swarming a waist-high fence post bears nothing at all.
///
/// Two metres is the line drawn here. The sourced fact is that there *is* a
/// line, not where it falls; see the unsourced list.
const IVY_LIGHT_M: f32 = 2.0;

/// A piece of dead wood in the ivy's corner.
///
/// Ivy drawn on bare ground reads as a bush, because a bush standing on a lawn
/// is what it is. The plant is only recognisable *on* something — over a
/// fallen log, up a broken stump, along an old fence line — so the scene is
/// built out of wood first and clothed afterwards.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wood {
    /// A broken-off stump: the nearest and biggest piece, and the one the
    /// ivy has mainly climbed.
    Stump,
    /// A log lying along the ground. The commonest picture of ivy there is,
    /// and the one the owner named first.
    Log,
    /// A leaning dead snag, further back and smaller.
    Snag,
    /// An old fence post. Ivy swarming a fence line is as common as ivy on a
    /// log, and a post costs two polygons.
    Post,
}

/// One piece of dead wood, placed and sized by the ground-plane law.
#[derive(Clone, Copy)]
struct Support {
    kind: Wood,
    /// Where the wood meets the ground.
    foot: Pos2,
    /// How far back it stands: 0 at the ivy's own feet, 1 on the horizon.
    /// Everything further back is drawn smaller — by [`px_per_metre`], not by
    /// eye — and washed toward the haze by [`Air::far`], the same way the
    /// thicket pass washes its blobs.
    depth: f32,
    /// Pixels per metre where it stands, so a leaf on a far post is the size
    /// a leaf on a far post would be.
    pxm: f32,
    /// Its long dimension in pixels: height for anything standing, length for
    /// a fallen log.
    long_px: f32,
    /// Its girth in pixels, across that dimension.
    girth_px: f32,
    /// How high above the ground the ivy on it gets, in metres. For a fallen
    /// log that is one girth and no more, which is why nothing on a log
    /// flowers however long the log is.
    reach_m: f32,
    /// Which way it lies, or leans: +1 right, -1 left.
    dir: f32,
    /// How far the far end is displaced across the axis, in pixels — sideways
    /// for a standing stem, upward for a log whose far end is further off and
    /// so higher up the frame.
    lean: f32,
}

impl Support {
    /// A point `t` of the way along the wood: 0 at the foot, 1 at the broken
    /// top or the far end.
    fn axis(&self, t: f32) -> Pos2 {
        match self.kind {
            Wood::Log => self.foot + vec2(self.dir * self.long_px * t, -self.lean * t),
            _ => self.foot + vec2(self.lean * t, -self.long_px * t),
        }
    }

    /// How much the wood narrows along its length. A stump and a snag taper
    /// because wood does; a log tapers because its far end is further away; a
    /// sawn post barely tapers at all.
    fn taper(&self) -> f32 {
        match self.kind {
            Wood::Post => 0.1,
            Wood::Log => 0.3,
            _ => 0.45,
        }
    }

    /// Half the wood's thickness at `t`, measured across the axis.
    fn half(&self, t: f32) -> f32 {
        (self.girth_px * 0.5 * (1.0 - self.taper() * t)).max(0.6)
    }

    /// The unit vector across the axis. Leaves are set on the wood and sent
    /// out along this, which is what makes them break its edge.
    fn across(&self) -> Vec2 {
        let d = self.axis(1.0) - self.axis(0.0);
        let d = if d.length() > 0.001 {
            d.normalized()
        } else {
            vec2(0.0, -1.0)
        };
        vec2(-d.y, d.x)
    }

    /// Where this piece of wood meets the ground. For everything standing
    /// that is its foot; a log's axis is a radius above the grass, so its
    /// ground line is a radius below its axis.
    fn ground_y(&self) -> f32 {
        match self.kind {
            Wood::Log => self.foot.y + self.girth_px * 0.5,
            _ => self.foot.y,
        }
    }

    /// Whether the ivy on this wood has reached the light, and so whether it
    /// may carry an adult, flowering crown. See [`IVY_LIGHT_M`].
    fn in_the_light(&self) -> bool {
        self.reach_m >= IVY_LIGHT_M
    }
}

/// The dead wood this ivy is growing over: a stump, a fallen log at its feet,
/// a leaning snag behind it and a fence line running away.
///
/// Every piece is placed in metres — so far to one side, so far back — and
/// turned into pixels by the one ground-plane law, so the whole corner agrees
/// about a metre with itself, with the hedgerow next door and with the hive in
/// the yard view. Nothing here is in front of the ivy's own feet: a support
/// nearer the eye would stand lower in the frame and make the *plant* measure
/// taller than its species is, which is the thing
/// `a_bush_is_the_size_its_species_is` exists to stop.
fn ivy_supports(
    cx: f32,
    base_y: f32,
    horizon: f32,
    top_y: f32,
    form: &BushForm,
    seed: u32,
) -> Vec<Support> {
    let band = (base_y - horizon).max(1.0);
    // Which side the log lies on, so two neighbouring tiles are not the same
    // picture mirrored or not at all.
    let side = if rnd(seed, 501) < 0.5 { -1.0 } else { 1.0 };
    let place = |kind: Wood,
                 d: f32,
                 x_m: f32,
                 long_m: f32,
                 girth_m: f32,
                 reach_m: f32,
                 dir: f32,
                 lean_f: f32| {
        let y = base_y - band * d;
        let pxm = px_per_metre(y, horizon);
        // The same clamp `draw_bush` puts on the plant's own height, so a
        // support cannot run off the top of a short window.
        let long_px = (long_m * pxm).min((y - top_y) * 0.92).max(2.0);
        let girth_px = (girth_m * pxm).max(1.5);
        // A standing stem meets the ground at its foot; a log lying in the
        // grass rests *on* the ground, so its axis is one radius above it.
        let axis_y = if kind == Wood::Log {
            y - girth_px * 0.5
        } else {
            y
        };
        Support {
            kind,
            foot: pos2(cx + x_m * pxm, axis_y),
            depth: d,
            pxm,
            long_px,
            girth_px,
            reach_m,
            dir,
            lean: lean_f * long_px,
        }
    };

    let mut out = vec![
        // The broken stump: nearest, biggest, and the only piece whose ivy is
        // unarguably in the light.
        place(
            Wood::Stump,
            0.0,
            0.0,
            form.height_m,
            0.34,
            form.height_m,
            1.0,
            (rnd(seed, 500) - 0.5) * 0.08,
        ),
        // The fallen log, butt beside the stump and running out across the
        // ground, so the ivy visibly runs *from* one *onto* the other.
        place(Wood::Log, 0.03, side * 0.6, 3.4, 0.46, 0.46, side, 0.07),
        // A leaning snag back on the other side: a second thing in the light,
        // at a different size and a different depth.
        place(
            Wood::Snag,
            0.28,
            -side * 2.4,
            2.5,
            0.26,
            2.5,
            -side,
            -side * 0.26,
        ),
    ];
    // The fence line: four posts marching away on the log's side. Their
    // spacing in metres is even, so the law does the converging — which is
    // what makes a row of posts read as going away rather than as getting
    // arbitrarily smaller.
    for k in 0..4u32 {
        out.push(place(
            Wood::Post,
            0.40 + 0.11 * k as f32,
            side * (3.4 + 0.4 * k as f32),
            1.25,
            0.13,
            1.25,
            1.0,
            (rnd(seed, k + 520) - 0.5) * 0.12,
        ));
    }
    out
}

/// Draw one piece of dead wood: a tapered body, a shaded face down the side
/// turned away from the sun, and whatever end or stub the kind calls for.
fn draw_wood(painter: &Painter, air: &Air, s: &Support, seed: u32) {
    let bark = Color32::from_rgb(96, 84, 70);
    let heart = Color32::from_rgb(142, 122, 98);
    let wash = s.depth * 0.9;
    let col = |c: Color32, n: f32| air.far(air.lit(c, n), wash);
    let n = s.across();
    let (a, b) = (s.axis(0.0), s.axis(1.0));
    let (h0, h1) = (s.half(0.0), s.half(1.0));
    painter.add(Shape::convex_polygon(
        vec![a - n * h0, b - n * h1, b + n * h1, a + n * h0],
        col(bark, 0.2),
        Stroke::NONE,
    ));
    // One quad of shadow down the far side. A trunk lit flat is a cut-out,
    // and a cut-out is exactly what makes a prop look like a prop.
    let dark = if air.slant() >= 0.0 { 1.0 } else { -1.0 };
    painter.add(Shape::convex_polygon(
        vec![
            a + n * h0 * dark * 0.3,
            b + n * h1 * dark * 0.3,
            b + n * h1 * dark,
            a + n * h0 * dark,
        ],
        col(bark, 0.0),
        Stroke::NONE,
    ));
    match s.kind {
        Wood::Stump | Wood::Snag => {
            // Broken off, showing pale heartwood, with a stub or two: dead
            // wood rather than a planted pole.
            fill_ellipse(painter, b, h1, h1 * 0.45, col(heart, 0.55));
            for k in 0..2u32 {
                let t = 0.5 + 0.26 * k as f32;
                let from = s.axis(t);
                let out = if k % 2 == 0 { -s.dir } else { s.dir };
                painter.line_segment(
                    [from, from + vec2(out * s.long_px * 0.2, -s.long_px * 0.14)],
                    Stroke::new((h1 * 0.9).max(1.0), col(bark, 0.45)),
                );
            }
        }
        Wood::Log => {
            // The snapped butt, facing the viewer.
            fill_ellipse(painter, a, h0 * 0.45, h0, col(heart, 0.5));
            let t = 0.4 + 0.25 * rnd(seed, 711);
            let from = s.axis(t);
            painter.line_segment(
                [from, from + vec2(s.dir * s.long_px * 0.1, -s.half(t) * 2.6)],
                Stroke::new((s.half(t) * 0.8).max(1.0), col(bark, 0.4)),
            );
        }
        Wood::Post => {}
    }
}

/// Run ivy over one piece of dead wood.
///
/// The stems are traced along the wood's *own* surface — `axis` and `half` are
/// the same two functions [`draw_wood`] filled the body from — and every leaf
/// is set on that surface and sent outward across it, so it hangs over the
/// edge and breaks the silhouette. That is the whole difference between ivy on
/// a log and a bush standing next to one, and it is what
/// `ivy_clothes_the_wood_it_climbs` measures.
#[allow(clippy::too_many_arguments)]
fn clothe_wood(
    painter: &Painter,
    air: &Air,
    s: &Support,
    leaf: Color32,
    stems: u32,
    per_stem: u32,
    span: (f32, f32),
    seed: u32,
) {
    if stems == 0 {
        return;
    }
    let stem_col = Color32::from_rgb(78, 66, 54);
    let wash = s.depth * 0.9;
    let n = s.across();
    // A juvenile ivy leaf is 4-10 cm across (Weeds of Australia gives the
    // leaves as "3-10 cm long"). Drawn at that against a 3 m stump it would be
    // three pixels and invisible, so it is drawn at about 22 cm — the same
    // deliberate oversize the module doc already admits for the bees, and the
    // reason it is stated in metres is so a far post's leaves still shrink.
    let leaf_len = (s.pxm * 0.22).max(2.0);
    let along = |t: f32| span.0 + (span.1 - span.0) * t;
    for i in 0..stems {
        let phase = rnd(seed, i + 300) * TAU;
        let bias = ((i as f32 + 0.5) / stems as f32 - 0.5) * 1.2;
        // A stem on the wood, wandering across its face but never off it:
        // `bias` and the wave together stay inside nine tenths of the
        // half-width, so an aerial-rooted stem stays stuck to its support.
        let on = |t: f32| s.axis(t) + n * s.half(t) * (bias + 0.3 * (phase + t * 5.2).sin());
        if drawing("canes") {
            let mut prev = on(along(0.0));
            for k in 1..=9u32 {
                let p = on(along(k as f32 / 9.0));
                painter.line_segment(
                    [prev, p],
                    Stroke::new(
                        (s.girth_px * 0.1).clamp(1.0, 2.2),
                        air.far(air.lit(stem_col, 0.5), wash),
                    ),
                );
                prev = p;
            }
        }
        if !drawing("leaves") {
            continue;
        }
        for k in 0..per_stem {
            let t = along((k as f32 + 0.5) / per_stem as f32);
            let out = if (i + k) % 2 == 0 { -1.0 } else { 1.0 };
            let base = s.axis(t) + n * s.half(t) * out * 0.55;
            let dir = n * out;
            let turn = (rnd(seed, i * 8 + k + 330) - 0.5) * 1.2;
            let len = leaf_len * (0.75 + 0.5 * rnd(seed, i * 8 + k + 350));
            let tone = vary(leaf, (rnd(seed, i * 8 + k + 360) - 0.5) * 0.35);
            ivy_leaf(
                painter,
                base,
                dir.y.atan2(dir.x) + turn,
                len,
                air.far(air.lit(tone, 0.3 + 0.55 * rnd(seed, i * 8 + k + 380)), wash),
            );
        }
    }
}

/// The adult crown on top of a support the ivy has climbed into the light:
/// shrubby, unlobed, and the only part of a *Hedera helix* that flowers (see
/// [`IVY_LIGHT_M`]). It is the only part that pushes nodes, so it is the only
/// part that can carry blossom, a berry or a bee.
fn adult_crown(
    painter: &Painter,
    air: &Air,
    s: &Support,
    leaf: Color32,
    shoots: u32,
    seed: u32,
    nodes: &mut Vec<Node>,
) {
    let top = s.axis(1.0);
    let wash = s.depth * 0.9;
    let stem_col = Color32::from_rgb(78, 66, 54);
    // Sized against the support, so a crown on the far snag is a far snag's
    // crown rather than the near stump's crown moved back.
    let unit = s.long_px;
    for i in 0..shoots {
        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / (shoots - 1).max(1) as f32 - 0.5) * 2.5;
        let reach = unit * (0.20 + 0.10 * rnd(seed, i + 600));
        let tip = top + vec2(a.cos() * reach, a.sin() * reach * 0.8 + unit * 0.06);
        if drawing("canes") {
            painter.line_segment(
                [top + vec2(0.0, unit * 0.05), tip],
                Stroke::new(1.8, air.far(air.lit(stem_col, 0.6), wash)),
            );
        }
        let node_r = unit * 0.055;
        nodes.push(Node {
            pos: tip,
            r: node_r,
            scale: 1.0,
        });
        if !drawing("leaves") {
            continue;
        }
        for k in 0..3u32 {
            let ang = a + (k as f32 - 1.0) * 0.6;
            let tone = vary(leaf, (rnd(seed, i * 8 + k + 660) - 0.5) * 0.3);
            leaf_blade(
                painter,
                tip - vec2(a.cos(), a.sin()) * node_r * 0.5,
                vec2(ang.cos(), ang.sin()),
                node_r * 1.9,
                node_r * 0.95,
                air.far(air.lit(tone, 0.5 + 0.4 * rnd(seed, i * 8 + k + 680)), wash),
            );
        }
    }
}

/// Ivy, climbing — over a corner of dead wood rather than up one post.
///
/// The previous drawing put a single clad stump on bare ground, and the owner
/// read it, fairly, as a bush with a prop. Ivy is a plant one essentially
/// always meets *on* something: Weeds of Australia has *Hedera helix*
/// "scrambling over the ground and climbing up trees, walls and fences", held
/// on by "short aerial roots that attach to supporting structures". So the
/// scene is a scrubby corner of dead wood — a broken stump, a log down at its
/// feet, a leaning snag behind and an old fence line running away — with the
/// one plant running over all of it.
///
/// Three things make it read as ivy rather than as a shrub:
///
/// * the wood is laid out *first*, at four depths, and the foliage is traced
///   onto each piece's own surface, so the leaves overlap and break the wood's
///   edges instead of massing beside them;
/// * the groundcover sprawl runs from the stump's foot along the log, because
///   ivy is a creeper as well as a climber and the two halves of it are the
///   same plant;
/// * only the stump and the snag have got into the light, so only those two
///   carry an adult crown, and the crowns are the only things that flower.
///
/// The generic seven-blob `"thicket"` pass is deliberately *not* drawn for a
/// climber. Those blobs are leafy mounds along the horizon, and a leafy mound
/// is the one thing this scene must stop looking like; the fence line does the
/// job the thicket was there for — putting the plant in a run of scrub rather
/// than on a bare stage — and does it with dead wood instead of more bushes.
#[allow(clippy::too_many_arguments)]
fn draw_climber(
    painter: &Painter,
    cx: f32,
    base_y: f32,
    h: f32,
    form: &BushForm,
    seed: u32,
    air: &Air,
    horizon: f32,
    top_y: f32,
) -> Vec<Node> {
    let mut nodes = Vec::new();
    let supports = ivy_supports(cx, base_y, horizon, top_y, form, seed);
    let near_pxm = px_per_metre(base_y, horizon).max(0.001);

    if drawing("support") {
        // Two wires along the posts. A row of poles is a row of poles; the
        // wires are what make it a fence, and they cost one line each.
        let posts: Vec<&Support> = supports.iter().filter(|s| s.kind == Wood::Post).collect();
        let wire = Color32::from_rgb(88, 80, 68);
        for w in posts.windows(2) {
            for f in [0.55_f32, 0.92] {
                painter.line_segment(
                    [w[0].axis(f), w[1].axis(f)],
                    Stroke::new(1.0, air.far(air.lit(wire, 0.35), w[1].depth * 0.9)),
                );
            }
        }
        // `draw_bush` already lays a shadow under the plant itself; the log
        // and the snag need their own or they float.
        for s in &supports {
            match s.kind {
                Wood::Log => air.cast_shadow(
                    painter,
                    pos2(s.foot.x + s.dir * s.long_px * 0.5, s.ground_y()),
                    s.long_px * 1.1,
                    s.girth_px,
                ),
                Wood::Snag => air.cast_shadow(
                    painter,
                    pos2(s.foot.x, s.ground_y()),
                    s.girth_px * 1.6,
                    s.long_px,
                ),
                _ => {}
            }
        }
    }

    // Painted back to front, so a near piece of wood and the ivy on it cover
    // what stands behind them.
    let mut order: Vec<usize> = (0..supports.len()).collect();
    order.sort_by(|a, b| supports[*b].depth.total_cmp(&supports[*a].depth));
    for (n, &i) in order.iter().enumerate() {
        let s = &supports[i];
        let salt = seed.wrapping_add(n as u32 * 37);
        if drawing("support") {
            draw_wood(painter, air, s, salt);
        }
        // How heavily each piece is clothed. The stump and the log carry the
        // weight of the plant; the snag is a lighter run; the far posts get
        // less the further off they are, because at that size more leaves are
        // only more vertices for a shape no one can resolve.
        let (stems, per_stem, span) = match s.kind {
            Wood::Stump => (form.stems, 6, (0.0, 0.84)),
            Wood::Log => (4, 7, (0.08, 0.96)),
            Wood::Snag => (3, 5, (0.0, 0.82)),
            Wood::Post if s.depth < 0.62 => (2, 4, (0.0, 0.92)),
            Wood::Post => (1, 2, (0.0, 0.9)),
        };
        clothe_wood(painter, air, s, form.leaf, stems, per_stem, span, salt);
        if s.in_the_light() {
            let shoots = if s.kind == Wood::Stump { 7 } else { 5 };
            let mut crown = Vec::new();
            adult_crown(painter, air, s, form.leaf, shoots, salt, &mut crown);
            for mut node in crown {
                node.scale = (s.pxm / near_pxm).clamp(0.3, 1.0);
                nodes.push(node);
            }
        }
    }

    // The groundcover sprawl. Ivy is a creeper as well as a climber, and this
    // is where it is one — but it runs from the stump's foot out along the
    // fallen log rather than ignoring it, which is how a real sheet of ivy
    // meets a log lying in it. None of it flowers: it has not reached the
    // light (see [`IVY_LIGHT_M`]), so none of it carries a node.
    if drawing("leaves") {
        let log = supports.iter().find(|s| s.kind == Wood::Log);
        let far = log
            .map(|s| s.axis(1.0))
            .unwrap_or(pos2(cx + h * 0.7, base_y));
        let near = pos2(cx - (far.x - cx) * 0.45, base_y);
        for i in 0..12u32 {
            let f = (i as f32 + 0.5) / 12.0;
            // Never below the ivy's own feet: the plant's drawn height has to
            // keep answering to its species' height, not to how far its
            // litter sprawls toward the eye.
            let p = near.lerp(far, f)
                + vec2(
                    (rnd(seed, i + 420) - 0.5) * h * 0.12,
                    -rnd(seed, i + 440) * h * 0.04,
                );
            let len = h * 0.075 * (0.8 + 0.5 * rnd(seed, i + 460));
            let tone = vary(form.leaf, (rnd(seed, i + 480) - 0.5) * 0.3);
            ivy_leaf(
                painter,
                p,
                if p.x < cx { 3.4 } else { -0.26 },
                len,
                air.lit(gain(tone, 0.85), 0.3),
            );
        }
    }

    nodes
}

/// Hang this plant's flowers, or its fruit, on the foliage it actually drew.
///
/// Flowers and fruit are never on the plant together: the fruit season is the
/// bloom season slid down the calendar (see [`fruiting_now`]), so a bramble
/// flowers and *then* fruits, and ivy flowers in autumn and carries its
/// berries through the winter.
#[allow(clippy::too_many_arguments)]
fn hang_blossom(
    painter: &Painter,
    air: &Air,
    nodes: &[Node],
    patch: Option<&FlowerPatch>,
    blooming: bool,
    fruiting: bool,
    h: f32,
    pxm: f32,
    seed: u32,
) -> Vec<Perch> {
    let mut anchors = Vec::new();
    let Some(patch) = patch else {
        return anchors;
    };
    if nodes.is_empty() {
        return anchors;
    }
    // Bees are drawn far larger than life against the plants (see the module
    // doc); the cap is not taste. `bee::REACH` is 4.8 and `bee::lod_for` goes
    // to `Lod::Full` at radius 9.6, i.e. at scale 2.0, so every drawn bee
    // staying under it is what keeps sixty of them on the cheap tier.
    let perch_scale = (pxm / 200.0).clamp(0.45, 1.9);

    if fruiting && let Some(fruit) = fruit_of(patch.species) {
        let heads = ((fruit.heads as f32) * (0.4 + 0.6 * patch.density)) as u32;
        let br = (h * fruit.berry).max(1.2);
        for i in 0..heads {
            let node = nodes[(rnd(seed, i + 820) * nodes.len() as f32) as usize % nodes.len()];
            let a = rnd(seed, i + 840) * TAU;
            let d = rnd(seed, i + 860).sqrt() * node.r * 0.8;
            let c = node.pos + vec2(a.cos() * d, a.sin() * d * 0.8);
            let br = (br * node.scale).max(1.0);
            for k in 0..fruit.per_head {
                let ba = rnd(seed, i * 16 + k + 880) * TAU;
                let bd = rnd(seed, i * 16 + k + 900).sqrt() * br * fruit.spread;
                let p = c + vec2(ba.cos() * bd, ba.sin() * bd * 0.9);
                painter.circle_filled(p, br, air.lit(fruit.colour, 0.2));
                if fruit.gloss && br > 1.8 {
                    painter.circle_filled(
                        p + vec2(air.slant() * br * 0.3, -br * 0.3),
                        br * 0.3,
                        air.lit(Color32::from_rgb(170, 140, 190), 1.0),
                    );
                }
            }
        }
        // Ripe fruit is not forage: a bee has no business on a berry, so a
        // fruiting plant that is out of flower offers no perch at all.
        return anchors;
    }

    if !blooming {
        return anchors;
    }
    let bloss = bloom_color(patch);
    let shape = bloom_shape(patch);
    // An umbel is a whole head of flowers rather than one of them, so far
    // fewer of them make a plant in flower.
    let per_head = if shape == Bloom::Umbel { 0.35 } else { 1.0 };
    let count = ((16.0 + patch.density * 40.0) * per_head) as u32;
    let r = (h * if shape == Bloom::Umbel { 0.055 } else { 0.038 }).max(1.8);
    for i in 0..count {
        // Keyed on the blossom's own ordinal and the node it was given, never
        // on paint order and never on the clock.
        let node = nodes[(rnd(seed, i + 120) * nodes.len() as f32) as usize % nodes.len()];
        let a = rnd(seed, i + 140) * TAU;
        let d = rnd(seed, i + 160).sqrt() * node.r * 0.8;
        let p = node.pos + vec2(a.cos() * d, a.sin() * d * 0.8);
        // A flower on a crown further back is smaller, because it is further
        // back. See [`Node::scale`].
        let r = (r * node.scale).max(1.2);
        draw_blossom(painter, air, p, r, bloss, shape, seed.wrapping_add(i * 23));
        if r >= 3.0 && i % 2 == 0 {
            anchors.push(Perch {
                pos: p,
                scale: perch_scale * node.scale.max(0.5),
            });
        }
    }
    anchors
}
/// Cultivated rows of a crop (lavender, poppies, tulips) receding toward the
/// horizon, nearer rows drawn larger and the furthest washed into the haze.
/// The rows keep their lines but every plant wanders a little off the grid and
/// leans its own way — a perfect lattice is what reads as a toy farm. Blossom
/// tops appear only when the tile is in bloom.
fn draw_rows(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let bloss = patch
        .filter(|_| blooming)
        .map(|p| (bloom_color(p), bloom_shape(p)));
    let foliage = Color32::from_rgb(68, 112, 62);
    let nrows = 9;
    let slant = air.slant();
    let mut anchors = Vec::new();
    for r in 0..nrows {
        let f = r as f32 / (nrows as f32 - 1.0);
        let y = horizon + (rect.bottom() - horizon) * (0.06 + 0.92 * f * f.max(0.55));
        let scale = 0.4 + 1.3 * f;
        let depth = (1.0 - f).powf(1.5) * 0.9;
        // Each row casts its own soft shadow onto the bare earth behind it.
        if air.light > 0.05 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(rect.left(), y - 1.0),
                    pos2(rect.right(), y + 3.0 * scale),
                ),
                0.0,
                Color32::from_black_alpha((26.0 * air.light) as u8),
            );
        }
        let per = (14.0 + f * 16.0) as u32;
        for c in 0..per {
            let j = r * 97 + c;
            let jitter = (rnd(seed, j + 700) - 0.5) * 0.7 / per as f32;
            let x = rect.left()
                + rect.width() * ((c as f32 + 0.5 * (r % 2) as f32) / per as f32 + jitter);
            let yy = y + (rnd(seed, j + 710) - 0.5) * 3.0 * scale;
            let stem_h = 11.0 * scale * (0.75 + 0.5 * rnd(seed, j + 720));
            let lean = (rnd(seed, j + 730) - 0.5) * 7.0 * scale;
            // A lit and a shaded blade to each plant gives the row some body.
            draw_blade(
                painter,
                pos2(x, yy),
                stem_h,
                lean,
                1.8 * scale,
                air.far(air.lit(foliage, 0.2), depth),
            );
            let top = draw_blade(
                painter,
                pos2(x - slant * scale, yy),
                stem_h * 0.92,
                lean + slant * 2.0,
                1.2 * scale,
                air.far(air.lit(foliage, 0.9), depth),
            );
            if let Some((bloss, shape)) = bloss {
                let r_px = (3.2 * scale).max(1.2);
                draw_blossom(
                    painter,
                    air,
                    top,
                    r_px,
                    air.far(bloss, depth),
                    shape,
                    seed.wrapping_add(j),
                );
                if (r * 7 + c) % 3 == 0 {
                    anchors.push(Perch {
                        pos: top,
                        scale: 0.5 + 0.7 * f,
                    });
                }
            }
        }
    }
    anchors
}

/// An open grassy meadow: tufts of grass scattered across the ground, topped
/// with low flowers (clover, wildflowers) when the tile is in bloom. Tufts are
/// drawn far to near so the near ones overlap the far, and lose their colour
/// into the haze with distance. This is also the fallback for any unwooded tile
/// with no flowers, so bare grassland still reads as a field rather than an
/// empty plain.
fn draw_meadow(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let bloss = patch
        .filter(|_| blooming)
        .map(|p| (bloom_color(p), bloom_shape(p)));
    let grass = Color32::from_rgb(78, 126, 66);
    let count = (110.0 + patch.map(|p| p.density).unwrap_or(0.5) * 150.0) as u32;
    let slant = air.slant();
    let mut anchors = Vec::new();
    // Sort the tufts back to front so nearer growth overlaps what is behind it.
    let mut order: Vec<u32> = (0..count).collect();
    order.sort_by(|&a, &b| rnd(seed, a + 500).total_cmp(&rnd(seed, b + 500)));
    for i in order {
        let fx = rnd(seed, i);
        let fy = rnd(seed, i + 500);
        let y = horizon + (rect.bottom() - horizon) * (0.04 + 0.94 * fy * fy.max(0.4));
        let scale = 0.35 + 1.25 * fy;
        let depth = (1.0 - fy).powf(1.5) * 0.9;
        let x = rect.left() + rect.width() * fx;
        // A tuft is a handful of blades fanning out, not a single upright line.
        let blades = 3 + (rnd(seed, i + 520) * 3.0) as u32;
        let mut tip = pos2(x, y - 8.0 * scale);
        for b in 0..blades {
            let k = (b as f32 + 0.5) / blades as f32 - 0.5;
            let h = 9.0 * scale * (0.6 + 0.7 * rnd(seed, i * 7 + b + 530));
            let lean = k * 11.0 * scale + (rnd(seed, i * 7 + b + 540) - 0.5) * 4.0;
            // Blades leaning into the light catch more of it.
            let n = 0.25 + 0.6 * (0.5 + 0.5 * (lean.signum() * slant));
            let t = draw_blade(
                painter,
                pos2(x, y),
                h,
                lean,
                1.5 * scale,
                air.far(air.lit(grass, n), depth),
            );
            if b == blades / 2 {
                tip = t;
            }
        }
        if let Some((bloss, shape)) = bloss {
            draw_blossom(
                painter,
                air,
                tip,
                (3.0 * scale).max(1.1),
                air.far(bloss, depth),
                shape,
                seed.wrapping_add(i * 11),
            );
            if i % 3 == 0 {
                anchors.push(Perch {
                    pos: tip,
                    scale: 0.5 + 0.7 * fy,
                });
            }
        }
    }
    anchors
}

/// One kind of flower in a cottage garden bed.
///
/// A garden is not a crop: the point of it is that several unlike things are
/// in flower at once. Each kind therefore differs in all three of the ways
/// this scene can say anything — colour, blossom shape and how tall the plant
/// stands — rather than only in colour, which is the failure mode a scene of
/// mixed beds falls into.
///
/// The heights are ordinary garden heights for the plants named, and are in
/// metres so that [`px_per_metre`] shrinks them with distance like everything
/// else. The colours are chosen, and are pinned apart by
/// `garden_flowers_read_apart_from_each_other`.
#[derive(Clone, Copy)]
struct GardenFlower {
    /// What it stands for, so a failing separation test can name the pair.
    /// Read only by the tests; the drawing never says a plant's name.
    #[cfg_attr(not(test), allow(dead_code))]
    name: &'static str,
    color: Color32,
    bloom: Bloom,
    /// How tall the plant stands, in metres.
    height_m: f32,
}

/// The beds' standing planting: five unlike things, flowering together.
///
/// Five rather than three because the owner asked for "various different
/// kinds", and not more than five because the pairwise colour separation this
/// list is held to (ΔE2000 ≥ 10, and ≥ 6 under red-green colour blindness)
/// gets harder with every kind added, and six is where I could no longer meet
/// it without two of them being near-greys.
const GARDEN_FLOWERS: [GardenFlower; 5] = [
    GardenFlower {
        name: "rose",
        color: Color32::from_rgb(198, 56, 84),
        bloom: Bloom::Star(5),
        height_m: 1.15,
    },
    GardenFlower {
        name: "salvia",
        color: Color32::from_rgb(104, 84, 196),
        bloom: Bloom::Spike,
        height_m: 0.85,
    },
    GardenFlower {
        name: "calendula",
        color: Color32::from_rgb(246, 170, 32),
        bloom: Bloom::Star(8),
        height_m: 0.45,
    },
    GardenFlower {
        name: "daisy",
        color: Color32::from_rgb(246, 246, 238),
        bloom: Bloom::Star(12),
        height_m: 0.35,
    },
    GardenFlower {
        name: "cornflower",
        color: Color32::from_rgb(52, 146, 204),
        bloom: Bloom::Cup,
        height_m: 0.7,
    },
];

/// Where the cottage stands, as a fraction of the ground band below the
/// horizon, and how big it is in metres.
///
/// A single-storey weatherboard cottage: 5.6 m of frontage, 2.4 m to the
/// eaves and 4.6 m to the ridge. Those are the numbers the drawing is built
/// from, so `the_cottage_is_the_size_it_says_it_is` can hold the picture to
/// them through [`px_per_metre`] rather than to a pixel count that means
/// nothing if the panel is resized.
const COTTAGE_BAND: f32 = 0.30;
const COTTAGE_W_M: f32 = 5.6;
const COTTAGE_EAVE_M: f32 = 2.4;
const COTTAGE_RIDGE_M: f32 = 4.6;
/// Where the cottage stands across the panel, as a fraction of its width.
///
/// Shared, because the path runs from the cottage door to the viewer's feet
/// and the beds have to know where the path is in order to keep out of it. Two
/// copies of this number drifting apart is exactly how grass ends up growing
/// through a garden path.
const COTTAGE_X_FRAC: f32 = 0.34;

/// The garden path's half-width in metres, at the cottage door and again at
/// the viewer's feet. It widens as it comes, because a path of fixed real
/// width subtends more of the view the nearer it is.
const PATH_TOP_HALF_M: f32 = 0.55;
const PATH_FOOT_HALF_M: f32 = 0.9;
/// How far a bed plant may stand inside the path's edge, in metres.
///
/// Not zero: a cottage garden's edging plants lean out over the path, and a
/// bed that stops dead on a ruled line reads as a municipal flower display
/// rather than as somebody's front garden. What this must not allow is a
/// plant standing in the *middle* of the path, which is what the owner saw.
const PATH_OVERHANG_M: f32 = 0.1;

/// Where the cottage's centreline falls on the panel.
fn cottage_x(rect: Rect) -> f32 {
    rect.left() + rect.width() * COTTAGE_X_FRAC
}

/// The garden path's half-width in pixels at screen height `y`.
///
/// The path is a quad with its top edge at the cottage's base line and its
/// bottom edge at the viewer's feet, so its width at any height between them
/// is the straight interpolation between the two — which is not the same as
/// scaling by [`px_per_metre`], because the path's real width changes too.
/// Both the drawing and the bed planting read it from here.
fn path_half(rect: Rect, horizon: f32, band: f32, y: f32) -> f32 {
    let base = horizon + band * COTTAGE_BAND;
    let foot = rect.bottom();
    let top = PATH_TOP_HALF_M * px_per_metre(base, horizon);
    let near = PATH_FOOT_HALF_M * px_per_metre(foot, horizon);
    let t = ((y - base) / (foot - base).max(1e-3)).clamp(0.0, 1.0);
    top + (near - top) * t
}

/// Where the garden's back fence runs, as a fraction of the ground band. It is
/// *behind* the cottage, so it reads as the boundary the cottage stands
/// inside rather than as a rail across the viewer's shins.
const FENCE_BAND: f32 = 0.20;
/// A picket's height and the gap between pickets, in metres.
const PICKET_M: f32 = 0.95;
const PICKET_GAP_M: f32 = 0.26;

/// Where a garden's trees stand when the tile's own plant is a tree: `(band,
/// across)`, as fractions of the ground band and of the panel width. One over
/// the back fence and one inside it, both on the far side of the panel from
/// the cottage so neither stands in front of the house. Both are behind the
/// first bed (0.36), so the beds need not thin round a trunk.
const GARDEN_TREES: [(f32, f32); 2] = [(0.12, 0.80), (0.26, 0.64)];
/// A garden fruit tree in metres: trunk to the crown's centre, and the
/// crown's radius. An apple on a vigorous rootstock stands 4–5 m with a crown
/// about 4 m across; [`draw_one_tree`] masses its clumps round a centre
/// `0.35 r` above the trunk top, so 2.2 m and 1.8 m give a tree about 4.6 m
/// tall — the cottage's own ridge height — on a trunk under a metre clear.
const GARDEN_TREE_TRUNK_M: f32 = 2.2;
const GARDEN_TREE_CROWN_M: f32 = 1.8;

/// A cottage with a flowering garden: the town scene.
///
/// Town is the richest forage on the island as measured — 56.3% of its 44,639
/// hexes carry a patch, ahead of pasture's 55.5% — and until now it fell
/// through to [`draw_meadow`] and read as open grass. What a town really
/// offers a colony is gardens: a mix of unlike plants over a long season
/// rather than one crop in a rush, which is what [`GARDEN_FLOWERS`] and
/// [`Species::CottageGarden`](crate::sim::flora::Species) between them say.
///
/// The beds are planted in clumps rather than as a confetti of single plants,
/// because a garden bed is a drift of one thing next to a drift of another;
/// scattering the kinds evenly makes every bed the same colour at a glance,
/// which is the opposite of what a mixed garden looks like.
///
/// The garden is a setting, and the tile's own plant is drawn into it by its
/// growth form. A tree stands as trees ([`GARDEN_TREES`]), which is how a
/// town hex under an orchard footprint shows its apples; anything else joins
/// the beds as a sixth kind when it is in bloom, so a town hex growing clover
/// shows clover among the roses rather than instead of them.
fn draw_garden(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let band = rect.bottom() - horizon;
    let mut anchors = Vec::new();
    let depth_at = |f: f32| (1.0 - f).powf(1.5) * 0.9;
    let trees = patch.filter(|p| p.species.form() == GrowthForm::Tree);
    // Each garden tree is drawn in its place in the depth order — the one over
    // the back fence before the fence, the one inside it before the cottage —
    // so nothing nearer is painted over by something further off.
    let tree = |k: usize, anchors: &mut Vec<Perch>| {
        let Some(p) = trees.filter(|_| drawing("trees")) else {
            return;
        };
        let (f, fx) = GARDEN_TREES[k];
        let base = horizon + band * f;
        let ppm = px_per_metre(base, horizon);
        let jitter = (rnd(seed, k as u32 + 1100) - 0.5) * 0.04;
        draw_one_tree(
            painter,
            rect.left() + rect.width() * (fx + jitter),
            base,
            GARDEN_TREE_TRUNK_M * ppm * (0.9 + 0.2 * rnd(seed, k as u32 + 1110)),
            GARDEN_TREE_CROWN_M * ppm,
            tree_tint(Some(p)),
            Some(p),
            blooming,
            seed ^ (k as u32 + 1).wrapping_mul(7919),
            air,
            depth_at(f),
            Some(0.5 + 0.7 * f),
            anchors,
        );
    };

    tree(0, &mut anchors);
    if drawing("fence") {
        draw_picket_fence(
            painter,
            rect,
            horizon,
            band,
            depth_at(FENCE_BAND),
            seed,
            air,
        );
    }
    tree(1, &mut anchors);
    if drawing("cottage") {
        draw_cottage(painter, rect, horizon, band, depth_at(COTTAGE_BAND), air);
    }

    // The kinds growing here: the standing planting, plus whatever the tile's
    // own patch is carrying when it is in season — unless it is a tree, which
    // stands in the garden above rather than in the beds.
    let own = patch
        .filter(|p| blooming && p.species.form() != GrowthForm::Tree)
        .map(|p| GardenFlower {
            name: "the tile's own plant",
            color: bloom_color(p),
            bloom: bloom_shape(p),
            height_m: match p.species.form() {
                GrowthForm::Bush => 1.0,
                _ => 0.55,
            },
        });
    let kinds: Vec<GardenFlower> = GARDEN_FLOWERS.iter().copied().chain(own).collect();
    // Out of season the beds are still there and still green — a garden does
    // not vanish in June — but nothing is in flower and the bees have nothing
    // to work, which is the same rule every other scene follows.
    let flowering = patch.is_some() && blooming;

    if !drawing("beds") {
        return anchors;
    }
    let foliage = Color32::from_rgb(72, 116, 62);
    let density = patch.map(|p| p.density).unwrap_or(0.5);
    let clumps = 16u32;
    let per_clump = (5.0 + 7.0 * density) as u32;
    // Far to near, so the near growth overlaps what is behind it.
    let mut plants: Vec<(f32, u32, u32)> = Vec::with_capacity((clumps * per_clump) as usize);
    for c in 0..clumps {
        for p in 0..per_clump {
            let i = c * 64 + p;
            let fy = (rnd(seed, c + 900) + (rnd(seed, i + 920) - 0.5) * 0.14).clamp(0.0, 1.0);
            plants.push((fy, c, i));
        }
    }
    plants.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (fy, c, i) in plants {
        // The beds start in front of the cottage and run to the viewer's feet.
        let f = 0.36 + 0.64 * fy;
        let y = horizon + band * f;
        let ppm = px_per_metre(y, horizon);
        let depth = depth_at(f);
        let cfx = rnd(seed, c + 940);
        let x = rect.left() + rect.width() * (cfx + (rnd(seed, i + 960) - 0.5) * 0.17);
        if x < rect.left() || x > rect.right() {
            continue;
        }
        // Nothing grows out of the middle of the path. The test has to be
        // depth-aware, because the path widens as it comes — a fixed column
        // of screen would leave the near end overgrown and the far end bare.
        // Rejecting the position rather than drawing the path last is the
        // only order that works: a path drawn over the beds would also cover
        // the plants standing *in front of* it, which are the ones nearest
        // the viewer and the ones most obviously wrong to paint over.
        if (x - cottage_x(rect)).abs() < path_half(rect, horizon, band, y) - PATH_OVERHANG_M * ppm {
            continue;
        }
        let kind = kinds[(c as usize * 7 + (i as usize % 3)) % kinds.len()];
        let h = kind.height_m * ppm * (0.78 + 0.44 * rnd(seed, i + 980));
        let lean = (rnd(seed, i + 1000) - 0.5) * 0.22 * h;
        let tip = draw_blade(
            painter,
            pos2(x, y),
            h,
            lean,
            (0.022 * ppm).max(0.9),
            air.far(air.lit(foliage, 0.3 + 0.5 * rnd(seed, i + 1010)), depth),
        );
        if !flowering {
            continue;
        }
        // A 5.5 cm flower head, which is a garden flower's order of size and
        // leaves a near one room for petals and a far one none.
        let r = (0.055 * ppm).max(1.0);
        draw_blossom(
            painter,
            air,
            tip,
            r,
            air.far(kind.color, depth),
            kind.bloom,
            seed.wrapping_add(i.wrapping_mul(17)),
        );
        if i % 3 == 0 {
            anchors.push(Perch {
                pos: tip,
                scale: 0.5 + 0.7 * f,
            });
        }
    }
    anchors
}

/// The cottage itself: weatherboard walls under a gabled roof, with a door, two
/// windows and a chimney. Every dimension is in metres and goes through
/// [`px_per_metre`], so the house agrees about the size of a metre with the
/// hives in the yard scene and the hedgerows in the others.
fn draw_cottage(painter: &Painter, rect: Rect, horizon: f32, band: f32, depth: f32, air: &Air) {
    let base = horizon + band * COTTAGE_BAND;
    let ppm = px_per_metre(base, horizon);
    let cx = cottage_x(rect);
    let half = COTTAGE_W_M * 0.5 * ppm;
    let eave = base - COTTAGE_EAVE_M * ppm;
    let ridge = base - COTTAGE_RIDGE_M * ppm;
    let slant = air.slant();
    let wall = Color32::from_rgb(226, 222, 208);
    let roof = Color32::from_rgb(132, 86, 72);

    air.cast_shadow(painter, pos2(cx, base), half * 2.0, COTTAGE_EAVE_M * ppm);

    // The gable end faces the viewer, so the whole front wall takes one light
    // and the two roof planes take another: that single fold is what stops a
    // flat box reading as a sticker.
    let front = air.far(air.lit(wall, 0.52 + 0.3 * (0.5 + 0.5 * slant)), depth);
    painter.add(Shape::convex_polygon(
        vec![
            pos2(cx - half, eave),
            pos2(cx + half, eave),
            pos2(cx + half, base),
            pos2(cx - half, base),
        ],
        front,
        Stroke::NONE,
    ));
    // Weatherboards: a shadow line every 18 cm down the wall.
    let boards = (COTTAGE_EAVE_M / 0.18) as u32;
    for b in 1..boards {
        let y = eave + (base - eave) * b as f32 / boards as f32;
        painter.line_segment(
            [pos2(cx - half, y), pos2(cx + half, y)],
            Stroke::new(1.0, Color32::from_black_alpha((26.0 * air.light) as u8)),
        );
    }
    // Chimney, offset from the ridge so the roof is not symmetrical.
    //
    // Drawn *before* the gable and the roof planes, and run down to the eave
    // line rather than to the roof surface, so the masonry is buried in the
    // roof and the junction is covered by the roof itself. It used to stop at
    // a fixed fraction of the way from ridge to eave — 0.42 — computed as if
    // the chimney stood on the centreline. It does not: it is 1.5 m to one
    // side, and a gabled roof falls away as you move off the ridge, so the
    // roof under the chimney is 0.476 of the way down that fall and the
    // chimney's foot stopped 12 cm short of it, hanging in the air. Solving
    // for the roof height at the chimney's own x would close the gap but
    // leave the two edges kissing, which cracks open again the moment any of
    // these constants moves; burying it cannot.
    let chx = cx + 1.5 * ppm;
    let chw = 0.28 * ppm;
    painter.add(Shape::convex_polygon(
        vec![
            pos2(chx - chw, ridge - 0.5 * ppm),
            pos2(chx + chw, ridge - 0.5 * ppm),
            pos2(chx + chw, eave),
            pos2(chx - chw, eave),
        ],
        air.far(air.lit(Color32::from_rgb(150, 112, 96), 0.55), depth),
        Stroke::NONE,
    ));
    // The gable triangle, and the roof's eave overhang either side of it.
    let over = 0.35 * ppm;
    painter.add(Shape::convex_polygon(
        vec![
            pos2(cx - half, eave),
            pos2(cx, ridge),
            pos2(cx + half, eave),
        ],
        air.far(air.lit(wall, 0.34), depth),
        Stroke::NONE,
    ));
    for side in [-1.0_f32, 1.0] {
        painter.add(Shape::convex_polygon(
            vec![
                pos2(cx, ridge),
                pos2(cx + side * (half + over), eave),
                pos2(cx + side * (half + over), eave + 0.22 * ppm),
                pos2(cx, ridge + 0.22 * ppm),
            ],
            air.far(air.lit(roof, 0.4 + 0.4 * (0.5 + 0.5 * side * slant)), depth),
            Stroke::NONE,
        ));
    }
    // Soot and shadow where the stack comes through the roof. The buried base
    // leaves no seam to see, and a stack rising out of a roof with nothing at
    // its foot reads as pasted on.
    let roof_at = |x: f32| ridge + (eave - ridge) * ((x - cx).abs() / (half + over)).min(1.0);
    painter.add(Shape::convex_polygon(
        vec![
            pos2(chx - chw, roof_at(chx - chw)),
            pos2(chx + chw, roof_at(chx + chw)),
            pos2(chx + chw, roof_at(chx + chw) + 0.16 * ppm),
            pos2(chx - chw, roof_at(chx - chw) + 0.16 * ppm),
        ],
        Color32::from_black_alpha((50.0 * air.light) as u8),
        Stroke::NONE,
    ));
    // Door and windows. Glass is dark and takes a cool fill, which is what
    // reads as a window rather than as a painted square.
    let glass = air.far(air.lit(Color32::from_rgb(58, 72, 86), 0.15), depth);
    let door = air.far(air.lit(Color32::from_rgb(96, 68, 54), 0.5), depth);
    let openings = [
        (0.0_f32, 0.9_f32, 2.0_f32, 0.0_f32, door),
        (-1.7, 1.1, 1.0, 1.15, glass),
        (1.7, 1.1, 1.0, 1.15, glass),
    ];
    for (dx, w, h, sill, col) in openings {
        let l = cx + dx * ppm - w * 0.5 * ppm;
        let t = base - (sill + h) * ppm;
        painter.rect_filled(
            Rect::from_min_max(pos2(l, t), pos2(l + w * ppm, base - sill * ppm)),
            0.0,
            col,
        );
    }
    // A path from the door to the viewer, widening as it comes. Its own pass,
    // so that measuring the house does not measure the path it stands on.
    if drawing("path") {
        let pale = air.far(air.lit(Color32::from_rgb(198, 186, 162), 0.6), depth * 0.5);
        let foot = rect.bottom();
        painter.add(Shape::convex_polygon(
            vec![
                pos2(cx - path_half(rect, horizon, band, base), base),
                pos2(cx + path_half(rect, horizon, band, base), base),
                pos2(cx + path_half(rect, horizon, band, foot), foot),
                pos2(cx - path_half(rect, horizon, band, foot), foot),
            ],
            pale,
            Stroke::NONE,
        ));
    }
}

/// The garden's back fence: a run of pickets on two rails, at the far side of
/// the garden so it frames the cottage instead of standing in front of it.
fn draw_picket_fence(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    band: f32,
    depth: f32,
    seed: u32,
    air: &Air,
) {
    let y = horizon + band * FENCE_BAND;
    let ppm = px_per_metre(y, horizon);
    let col = air.far(air.lit(Color32::from_rgb(230, 228, 220), 0.6), depth);
    let step = (PICKET_GAP_M * ppm).max(2.0);
    let h = PICKET_M * ppm;
    let w = (0.09 * ppm).max(1.0);
    let n = (rect.width() / step) as u32;
    for i in 0..n {
        let x = rect.left() + i as f32 * step + (rnd(seed, i + 1200) - 0.5) * w * 0.3;
        painter.rect_filled(Rect::from_min_max(pos2(x, y - h), pos2(x + w, y)), 0.0, col);
    }
    for r in [0.35_f32, 0.72] {
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), y - h * r),
                pos2(rect.right(), y - h * r + (0.06 * ppm).max(1.0)),
            ),
            0.0,
            col,
        );
    }
}

/// How much land a water tile's scene can see, which decides what is drawn
/// on and beyond the water. The owner reported open sea well off the coast
/// drawing lily pads, a reedy bank and hills behind them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shore {
    /// Land within the surrounding 5×5 — the same neighbourhood
    /// [`ground_at`](super::world::ground_at) reads the map's water depth
    /// from: a bank, rocks and lily pads. The watering hole.
    Near,
    /// Open water, with a coast standing above the horizon.
    InSight,
    /// Open sea, with nothing above the horizon but sky.
    OutOfSight,
}

/// What stands on a coast above its own ground, in metres: a tree line. Bare
/// rock or heath would be lower, so this errs toward showing the coast.
const SHORE_CANOPY_M: f32 = 20.0;
/// How far out a scene looks for land, in kilometres. Tasmania's highest
/// ground clears the horizon from much further than this, but past 40 km
/// a coast is a faint line under the haze, not the ridges [`draw_hills`]
/// paints, and the scan has to stop somewhere.
const SHORE_SCAN_KM: f32 = 40.0;

/// How far off the sea's horizon lies from a height of `h` metres, in
/// kilometres: the geometric `√(2Rh)` with the usual allowance for standard
/// refraction, `3.57 √h`.
fn horizon_km(h: f32) -> f32 {
    3.57 * h.max(0.0).sqrt()
}

/// What a water tile at `at` can see of land; see [`Shore`].
///
/// Searches square rings outward, as `World::nearest_water` does, and stops
/// at the first land tile standing high enough to clear the horizon at its
/// distance. A tile on ring `r` is at least `r / 2` hexes away, which is what
/// lets the search stop once nothing further out could be in sight.
fn shore_of(world: &World, at: (i32, i32)) -> Shore {
    let share = super::world::ground_at(world, GroundStyle::default(), at.0, at.1)
        .and_then(|(_, depth)| depth)
        .unwrap_or(1.0);
    if share < 1.0 {
        return Shore::Near;
    }
    let eye = horizon_km(EYE_M);
    let reach = (SHORE_SCAN_KM / KM_PER_HEX).ceil() as i32;
    let visible = |x: i32, y: i32| {
        world.get(x, y).is_some_and(|t| {
            t.terrain != Terrain::Water && {
                let km = hex::distance(at, (x, y)) as f32 * KM_PER_HEX;
                km <= SHORE_SCAN_KM && km <= eye + horizon_km(t.elevation + SHORE_CANOPY_M)
            }
        })
    };
    for r in 1..=reach * 2 {
        if (r / 2) as f32 * KM_PER_HEX > SHORE_SCAN_KM {
            break;
        }
        let (x0, x1, y0, y1) = (at.0 - r, at.0 + r, at.1 - r, at.1 + r);
        let ring = (x0..=x1)
            .flat_map(|x| [(x, y0), (x, y1)])
            .chain(((y0 + 1)..y1).flat_map(|y| [(x0, y), (x1, y)]));
        for (x, y) in ring {
            if visible(x, y) {
                return Shore::InSight;
            }
        }
    }
    Shore::OutOfSight
}

/// [`shore_of`] for the tile on show, remembered between frames. Far out at
/// sea the scan reads a few hundred thousand tiles before giving up, which is
/// nothing once and far too much to repeat every frame.
fn shore_cached(ui: &egui::Ui, world: &World, at: (i32, i32)) -> Shore {
    let id = egui::Id::new("forage_shore");
    // Keyed by the map's size as well, so a new world does not inherit the
    // last one's answer for the same coordinates.
    let key = (at, world.w, world.h);
    if let Some((was, shore)) = ui
        .data(|d| d.get_temp::<((i32, i32), i32, i32, Shore)>(id))
        .map(|(a, w, h, s)| ((a, w, h), s))
        && was == key
    {
        return shore;
    }
    let shore = shore_of(world, at);
    ui.data_mut(|d| d.insert_temp(id, (at, world.w, world.h, shore)));
    shore
}

/// A watering hole: still water under the sky, taking the sky's own colour at
/// the far shore and darkening toward the viewer, with a reedy far bank, a
/// glittering path of sun across the surface, and rocks and lily pads breaking
/// it. Bees gather water here (to cool the nest and thin their stores) rather
/// than nectar, so the perches — the rock tops and pads they alight on to drink
/// — are what the bees work; those points are returned as the anchors.
///
/// All of that is the shallows. Out on open water (`shore` other than
/// [`Shore::Near`]) there is no bank, no rock and no lily pad, so the scene is
/// the surface, the sun on it and the swell, and it offers no perches: the
/// water crew drinks at the shore (see
/// `the_water_crew_only_drinks_in_the_shallows`), never out here.
fn draw_water(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    seed: u32,
    air: &Air,
    shore: Shore,
) -> Vec<Perch> {
    let deep = air.lit(Color32::from_rgb(30, 70, 104), 0.1);
    // Water is mostly a mirror: the far surface is very nearly the sky itself.
    let far = lerp(
        air.haze,
        air.lit(Color32::from_rgb(86, 142, 180), 0.8),
        0.45,
    );
    let stops: Vec<(f32, Color32)> = (0..14)
        .map(|b| {
            let f = b as f32 / 13.0;
            (f, lerp(far, deep, f.powf(0.7)))
        })
        .collect();
    vertical_gradient(
        painter,
        Rect::from_min_max(pos2(rect.left(), horizon), rect.right_bottom()),
        &stops,
    );

    // The sun lays a broadening path of broken light down the water beneath it;
    // nothing says "this is a liquid surface" more cheaply.
    if air.light > 0.03 {
        let sx = rect.left() + rect.width() * air.sun_x;
        let glint = lerp(air.key, Color32::WHITE, 0.3);
        for i in 0..150u32 {
            let f = rnd(seed, i + 1200);
            let y = horizon + (rect.bottom() - horizon) * (0.02 + 0.96 * f * f);
            let spread = rect.width() * (0.012 + 0.17 * f);
            let x = sx + (rnd(seed, i + 1220) - 0.5) * 2.0 * spread;
            // Near glints are long and lazy, far ones barely a speck, so the
            // path tapers to the sun instead of reading as a ladder of dashes.
            let w = (0.8 + 9.0 * f * f) * (0.3 + rnd(seed, i + 1240));
            let a = (110.0 * air.light * (0.2 + 0.8 * rnd(seed, i + 1260))) as u8;
            painter.line_segment(
                [pos2(x - w, y), pos2(x + w, y)],
                Stroke::new(
                    0.7 + 1.4 * f,
                    Color32::from_rgba_unmultiplied(glint.r(), glint.g(), glint.b(), a),
                ),
            );
        }
    }

    // A reedy far bank standing along the waterline, with its reflection
    // smeared into the water below it.
    if shore == Shore::Near {
        let reed = air.far(air.lit(Color32::from_rgb(68, 100, 62), 0.5), 0.45);
        for i in 0..60u32 {
            let x = rect.left() + rect.width() * rnd(seed, i + 900);
            let h = 5.0 + 14.0 * rnd(seed, i + 940);
            let lean = (rnd(seed, i + 960) - 0.5) * 7.0;
            draw_blade(painter, pos2(x, horizon + 1.0), h, lean, 1.6, reed);
            let mirror = Color32::from_rgba_unmultiplied(reed.r(), reed.g(), reed.b(), 70);
            painter.line_segment(
                [pos2(x, horizon + 1.0), pos2(x, horizon + h * 0.5)],
                Stroke::new(1.2, mirror),
            );
        }
    }

    // Gentle ripple lines catching the light across the surface — on open
    // water, the swell.
    let ripple = air.lit(Color32::from_rgb(170, 206, 228), 0.9);
    for i in 0..44u32 {
        let fy = rnd(seed, i + 1000);
        let y = horizon + (rect.bottom() - horizon) * (0.1 + 0.86 * fy * fy);
        let w = rect.width() * (0.03 + 0.1 * rnd(seed, i + 1020));
        let x = rect.left() + rect.width() * rnd(seed, i + 1040);
        let a = (70.0 * (0.3 + 0.7 * fy)) as u8;
        painter.line_segment(
            [pos2(x, y), pos2(x + w, y)],
            Stroke::new(
                0.8 + fy,
                Color32::from_rgba_unmultiplied(ripple.r(), ripple.g(), ripple.b(), a),
            ),
        );
    }
    if shore != Shore::Near {
        return Vec::new();
    }

    // Rocks and lily pads breaking the surface — the bees' perches. Nearer ones
    // (lower in the frame) are drawn larger for a little depth.
    let mut anchors = Vec::new();
    let perches = 7u32;
    let slant = air.slant();
    for i in 0..perches {
        let slot = (i as f32 + 0.5) / perches as f32;
        let x = rect.left()
            + rect.width() * (slot + (rnd(seed, i + 1100) - 0.5) * 0.1).clamp(0.05, 0.95);
        let depth = 0.18 + 0.72 * rnd(seed, i + 1120);
        let y = horizon + (rect.bottom() - horizon) * depth;
        let s = 0.7 + 1.0 * depth;
        if rnd(seed, i + 1140) < 0.5 {
            // A rounded rock, rough-edged, dark where it meets the water and
            // bright on the face turned to the sun; the bee perches on its crown.
            let rw = 15.0 * s;
            let rh = 9.0 * s;
            let stone = Color32::from_rgb(124, 122, 126);
            // Wet reflection beneath, and the shadow it throws on the water.
            fill_ellipse(
                painter,
                pos2(x, y + rh * 0.8),
                rw * 0.9,
                rh * 0.6,
                Color32::from_black_alpha(44),
            );
            blob(
                painter,
                pos2(x, y),
                rw,
                rh,
                0.16,
                seed + i,
                air.lit(stone, 0.2),
            );
            blob(
                painter,
                pos2(x + slant * rw * 0.3, y - rh * 0.3),
                rw * 0.6,
                rh * 0.5,
                0.2,
                seed + i + 3,
                air.lit(stone, 0.75),
            );
            blob(
                painter,
                pos2(x + slant * rw * 0.4, y - rh * 0.45),
                rw * 0.3,
                rh * 0.28,
                0.25,
                seed + i + 5,
                air.lit(stone, 1.0),
            );
            anchors.push(Perch {
                pos: pos2(x, y - rh * 0.6),
                scale: 0.75 * s,
            });
        } else {
            // A flat lily pad, sometimes bearing a little bloom to alight beside.
            let pw = 16.0 * s;
            let ph = pw * 0.42;
            let pad = Color32::from_rgb(72, 104, 72);
            fill_ellipse(
                painter,
                pos2(x, y + ph * 0.5),
                pw * 0.95,
                ph * 0.7,
                Color32::from_black_alpha(40),
            );
            fill_ellipse(painter, pos2(x, y), pw, ph, air.lit(pad, 0.45));
            // A sunlit crescent along the upper edge lifts the pad off the water.
            fill_ellipse(
                painter,
                pos2(x, y - ph * 0.3),
                pw * 0.9,
                ph * 0.45,
                air.lit(pad, 0.85),
            );
            // A wedge notch, drawn in the water colour, gives the classic pad cut.
            let notch = lerp(far, deep, depth.powf(0.7));
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x, y),
                    pos2(x + pw * 0.95, y - ph * 0.45),
                    pos2(x + pw * 0.95, y + ph * 0.45),
                ],
                notch,
                Stroke::NONE,
            ));
            painter.add(Shape::closed_line(
                {
                    let n = 18;
                    (0..n)
                        .map(|k| {
                            let a = k as f32 / n as f32 * TAU;
                            pos2(x + a.cos() * pw, y + a.sin() * ph)
                        })
                        .collect::<Vec<_>>()
                },
                Stroke::new(1.0, air.lit(Color32::from_rgb(44, 112, 66), 0.2)),
            ));
            if rnd(seed, i + 1160) < 0.5 {
                draw_blossom(
                    painter,
                    air,
                    pos2(x - pw * 0.35, y - ph * 0.2),
                    (3.0 * s).max(1.6),
                    Color32::from_rgb(242, 238, 248),
                    // A water lily is no part of the flora table — it is
                    // scenery on a water tile — but it is a many-petalled
                    // open flower, so it borrows the star with more rays.
                    Bloom::Star(8),
                    seed + i + 11,
                );
            }
            anchors.push(Perch {
                pos: pos2(x, y - ph * 0.7),
                scale: 0.75 * s,
            });
        }
    }
    anchors
}

/// The shared stage every visitor plays on: the perches, each perch's little
/// round of nearby perches, and the frame's clock and light.
struct Stage {
    rect: Rect,
    perches: Vec<Perch>,
    routes: Vec<Vec<usize>>,
    time: f32,
    air: Air,
}

impl Stage {
    fn new(rect: Rect, horizon: f32, anchors: &[Perch], time: f32, air: Air) -> Self {
        // Fall back to a spot just above the ground if the plant somehow bears
        // no blossoms.
        let perches = if anchors.is_empty() {
            vec![Perch {
                pos: pos2(rect.center().x, horizon - 12.0),
                scale: 1.0,
            }]
        } else {
            anchors.to_vec()
        };
        let routes = (0..perches.len())
            .map(|h| nearby_blossoms(&perches, h))
            .collect();
        Self {
            rect,
            perches,
            routes,
            time,
            air,
        }
    }

    /// A point off the top of the frame where a visitor enters or leaves.
    fn sky_pt(&self, seed: u64) -> Pos2 {
        pos2(
            self.rect.left() + self.rect.width() * h(seed, 1),
            self.rect.top() - 12.0,
        )
    }

    /// Where a visitor working the patch is right now. It tends its home perch
    /// plus the two nearest, sitting on each for its own while (`gait` sets the
    /// range, and every bee and every perch gets a different stay) and then
    /// hopping to the next in a little arc. Arrival, work and departure all key
    /// off this, so a visitor lands on, works and leaves from one and the same
    /// spot — no snapping to a fixed home flower.
    fn wander(&self, seed: u64, gait: &Gait) -> Spot {
        self.wander_at(seed, gait, self.time)
    }

    /// [`Self::wander`] at an arbitrary moment, so a caller can look a little
    /// way ahead and see which way a visitor is travelling. A flying animal
    /// faces where it is going, and nothing else here knows that.
    fn wander_at(&self, seed: u64, gait: &Gait, time: f32) -> Spot {
        let route = &self.routes[(seed % self.perches.len() as u64) as usize];
        work_route(&self.perches, route, seed, gait, time)
    }

    /// Where a visitor is on a flight between `sky` and the spot it works,
    /// with `t` running from 0 (off-frame in the sky) to 1 (settled); a
    /// departure is the same flight played backwards. The bee swoops in on a
    /// curve, slowing as it comes, hangs a moment over its flower, then drops
    /// onto it — rather than sliding down a straight line at constant speed.
    /// Returns the position and the drawing scale.
    ///
    /// The cruise is eased with the same smoothstep [`Stage::wander_at`] uses
    /// between blossoms and `QueenLeg::pos` uses on the comb, so the bee starts
    /// and stops like a flying insect rather than snapping into motion. It used
    /// to be eased only at the far end, by `1 - (1 - u)²`, which is at its
    /// fastest at `u = 0` — the instant the bee crosses into frame. Measured on
    /// an 800x500 scene that put the peak of the whole glide at 2.6–3.1x its
    /// own average speed and put it at the moment of entry, and a departure is
    /// this flight reversed, so it left at that same peak. Nothing was moving
    /// quickly in absolute terms — even that peak is some 9–28 body-lengths a
    /// second against a real honeybee's ≈ 500 — but a thing that appears
    /// already at full tilt and vanishes the same way reads as shot from a gun.
    /// Easing both ends halves the peak and moves it to the middle of the
    /// glide, where it is the bee crossing open sky rather than arriving.
    ///
    /// This changes only *where* a bee is at a given `t`, never how long the
    /// flight lasts: [`Pace`] still sets that.
    fn approach(&self, sky: Pos2, land: Spot, t: f32, seed: u64) -> (Pos2, f32) {
        const CRUISE: f32 = 0.72;
        const SKY_SCALE: f32 = 1.1;
        let hover = land.pos - vec2(0.0, 16.0 * land.scale);
        if t < CRUISE {
            let u = smoothstep(t / CRUISE);
            let swing = (h(seed, 11) - 0.5) * self.rect.width() * 0.25;
            let p1 = sky + vec2(swing, (hover.y - sky.y) * 0.2);
            let p2 = hover + vec2(swing * 0.4, -50.0 * land.scale);
            let pos = cubic(sky, p1, p2, hover, u);
            (pos, SKY_SCALE + (land.scale - SKY_SCALE) * u)
        } else {
            let v = (t - CRUISE) / (1.0 - CRUISE);
            let ph = h(seed, 13) * TAU;
            let time = self.time;
            let wobble = vec2((time * 7.0 + ph).sin() * 5.0, (time * 9.0 + ph).cos() * 2.5)
                * land.scale
                * (std::f32::consts::PI * v).sin();
            let drop = smoothstep(((v - 0.4) / 0.6).clamp(0.0, 1.0));
            (hover + (land.pos - hover) * drop + wobble, land.scale)
        }
    }
}

/// Where a visitor working the patch is drawn this frame, and how airborne it
/// is (0 sitting on a flower, up to 1 mid-hop between flowers).
/// Where a visitor working `route` (indices into `perches`) is at `time`: it
/// sits on each perch for its own while (`gait` sets the range, and every bee
/// and every perch gets a different stay) and then hops to the next in a little
/// arc, round and round. A pure function of `seed` and `time`, so nothing is
/// kept between frames. Shared by the forage scene and the overworld map, whose
/// foragers work the blossoms of their tile the same way (see
/// [`super::map_bees::Patch`]).
pub(super) fn work_route(
    perches: &[Perch],
    route: &[usize],
    seed: u64,
    gait: &Gait,
    time: f32,
) -> Spot {
    let legs = route.len().min(3);
    let mut dur = [(0.0f32, 0.0f32); 3];
    let mut cycle = 0.0;
    for (k, d) in dur.iter_mut().enumerate().take(legs) {
        let a = perches[route[k]].pos;
        let b = perches[route[(k + 1) % legs]].pos;
        let dwell = gait.dwell.0 + (gait.dwell.1 - gait.dwell.0) * h(seed, 40 + k as u64);
        let hop = if legs > 1 {
            ((a - b).length() / gait.speed).clamp(0.6, 2.5)
        } else {
            0.0
        };
        *d = (dwell, hop);
        cycle += dwell + hop;
    }
    let mut t = (time + h(seed, 7) * cycle).rem_euclid(cycle);
    let (mut perch, mut flying) = (perches[route[0]], 0.0);
    for (k, &(dwell, hop)) in dur.iter().enumerate().take(legs) {
        let cur = perches[route[k]];
        if t < dwell {
            perch = cur;
            break;
        }
        if t < dwell + hop {
            let nxt = perches[route[(k + 1) % legs]];
            let u = (t - dwell) / hop;
            let e = smoothstep(u);
            flying = (std::f32::consts::PI * u).sin();
            perch = Perch {
                pos: cur.pos + (nxt.pos - cur.pos) * e - vec2(0.0, gait.lift * cur.scale * flying),
                scale: cur.scale + (nxt.scale - cur.scale) * e,
            };
            break;
        }
        t -= dwell + hop;
    }
    // A settled bee only shuffles about its flower; in the air it buzzes.
    let amp = (gait.sit_buzz + (gait.fly_buzz - gait.sit_buzz) * flying) * perch.scale;
    let ph = h(seed, 9) * 100.0;
    let buzz = vec2(
        (time * 3.1 + ph).sin() * amp,
        (time * 2.4 + ph * 1.7).cos() * amp * 0.66,
    );
    Spot {
        pos: perch.pos + buzz,
        scale: perch.scale,
        flying,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Spot {
    pub pos: Pos2,
    pub scale: f32,
    pub flying: f32,
}

/// How a kind of visitor works a patch.
pub(super) struct Gait {
    /// Range of seconds it sits on one flower.
    pub dwell: (f32, f32),
    /// How fast it hops between flowers, in px/s.
    pub speed: f32,
    /// Jitter while sitting and while hopping, in px.
    pub sit_buzz: f32,
    pub fly_buzz: f32,
    /// How far up the screen a hop arcs at its height, in px: the scene is
    /// side-on, so a bee rises off one flower and drops onto the next. Zero
    /// looking straight down, as the map does.
    pub lift: f32,
}

const HONEYBEE_GAIT: Gait = Gait {
    // Seconds on one blossom before moving to the next. A forager works a head
    // of clover or a blackberry flower for several seconds — she is emptying
    // one floret after another, not touching and going — so the short end of
    // this is already brisk. It used to be 1.5–5.0, which read as a patch of
    // bees that could not settle. (The range is a judgement about what looks
    // like working rather than a measured handling time; it is not cited.)
    dwell: (3.5, 9.0),
    speed: 60.0,
    sit_buzz: 1.2,
    fly_buzz: 3.0,
    lift: 12.0,
};

/// Game ticks one honeybee takes to fly into or out of the scene.
///
/// The flight is deliberately slower than a real bee, which would cross a patch
/// this size in a fraction of a second. This is the one place the scene trades
/// life for legibility: an arrival is a thing the player is meant to *see*
/// happen, and at a bee's true speed it is a streak that is over before the eye
/// finds it. She is decelerating, circling and choosing a flower over this
/// stretch, all of which real bees do — it is the whole glide that is
/// stretched, not her cruising speed misreported.
///
/// It is counted in *ticks* rather than wall seconds so that the glide occupies
/// the same slice of the game's day whatever speed the game is running at. At
/// 1x a tick is 0.2 s, so thirty of them are the six wall seconds this flight
/// has always taken, and nothing about the scene at the speeds a player watches
/// it at has changed. See [`Pace`] for why it could not stay wall-timed.
const FLIGHT_TICKS: u32 = 30;

/// Game ticks a bee keeps working the blossom after it has finished landing,
/// before the scene will start flying it out again.
///
/// The simulation and the scene used to keep different clocks. A forager's real
/// stay is counted in game ticks — typically about one load of nectar, after
/// which the blossom runs dry and it heads home — while the flight in and out
/// was a fixed stretch of *wall* time. At 1x a typical stay is around five
/// seconds, already shorter than the twelve the two flights can want, and every
/// faster speed divided it again until at 16x it was a third of a second. Left
/// alone the scene is told to fly a bee out before it has finished flying in,
/// so nothing ever settles and the patch flickers.
///
/// So the scene lets a bee linger: once the simulation is done with it, it
/// stays on its blossom until it has had this long settled, and only then
/// leaves. Arrivals and departures are occasional and unhurried at any game
/// speed, and because the wait is measured from the moment it touches down, a
/// bee is always fully landed before it departs.
///
/// Counting that wait in ticks rather than seconds is the principled answer to
/// the very mismatch described above: the scene now keeps the simulation's
/// clock instead of racing it. Fifty ticks are the ten wall seconds this stay
/// has always taken at 1x.
const STAY_TICKS: u32 = 50;

/// How long a flight and a stay last in wall seconds at the current game pace.
///
/// [`FLIGHT_TICKS`] and [`STAY_TICKS`] are game time; the scene animates on the
/// wall clock, so once a frame they are converted at the speed the game is
/// actually running at.
///
/// # Why this exists
///
/// Holding the two durations at a fixed wall-clock length was a real defect,
/// not a nicety. A game-day is [`TICKS_PER_DAY`](crate::sim::time::TICKS_PER_DAY)
/// = 2000 ticks, which at 32x is 12.5 wall seconds, and a summer night is only
/// about a third of that. The old six-second flight and ten-second stay meant a
/// bee the simulation finished with at dusk needed at least sixteen seconds to
/// get off the screen — longer than the whole game-day it was flying in. The
/// dusk cohort therefore physically could not leave before the next morning,
/// and a player watching one patch at speed saw a crowd pour in at sunset, sit
/// out the night, and stream away at dawn. The simulation dispatched nobody;
/// the scene was simply days behind.
///
/// # The floors
///
/// Scaling alone would make the animation illegible at the top speeds, where a
/// thirty-tick glide is under half a second. So each duration has a floor,
/// which binds at 16x and 32x and nowhere below. The floors are chosen against
/// the shortest night of the year (≈ 8.76 h at [`REF_LAT`](crate::sim::time::REF_LAT),
/// so ≈ 4.56 wall seconds at 32x): a floored residency is 0.5 + 0.8 + 0.5 = 1.8
/// seconds, which fits inside that night two and a half times over, so the bug
/// the scaling fixes cannot creep back in through the floors.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pace {
    flight: f32,
    stay: f32,
}

impl Pace {
    /// Shortest a flight and a stay may be drawn in, however fast the game runs.
    ///
    /// Below about half a second a glide across the whole scene is a flicker
    /// rather than an arrival, and a stay shorter than the flights around it
    /// reads as a bee bouncing off the flower. The stay's floor is the larger
    /// of the two so that a landing still visibly *settles* before it leaves.
    const MIN_FLIGHT: f32 = 0.5;
    const MIN_STAY: f32 = 0.8;

    /// The pace at a given tick interval, as [`Speed::tick_interval`] reports
    /// it.
    ///
    /// Paused there is no interval at all, and the scene falls back to the 1x
    /// pace. It must not treat a pause as an infinitely long tick: a bee caught
    /// mid-glide would hang in the air for ever and the progress along its
    /// flight would be a division by infinity. Nothing arrives or departs while
    /// the simulation is stopped anyway, so this only governs finishing an
    /// animation that was already under way when the player hit pause.
    fn new(tick: Option<Duration>) -> Self {
        // `Speed::X1` always reports an interval, so the last arm never fires.
        let secs = tick
            .or(Speed::X1.tick_interval())
            .map_or(0.0, |d| d.as_secs_f32());
        Pace {
            flight: (FLIGHT_TICKS as f32 * secs).max(Self::MIN_FLIGHT),
            stay: (STAY_TICKS as f32 * secs).max(Self::MIN_STAY),
        }
    }
}

impl Default for Pace {
    /// The 1x pace, which is the one a scene that has not been told a speed
    /// yet — and a paused one — animates at.
    fn default() -> Self {
        Pace::new(None)
    }
}

/// Most foragers drawn at once. Whether a forager is shown is settled when it
/// first appears and never changes, so the cap can't make bees pop in or out.
///
/// One drawn bee is one simulated forager — the simulation tracks every bee in
/// the colony individually, so there is nothing here to stand in for. The scene
/// used to draw each forager as a knot of two to eight bees, on the theory that
/// the sim tracked only a sample; it does not, and the result was a patch
/// showing about five times the bees that were actually working it.
const MAX_SHOWN: usize = 60;

/// One simulated forager's visit as the scene animates it.
#[derive(Clone, Copy)]
struct Visit {
    /// Wall time its arrival flight began; `None` if it was already working the
    /// patch when the scene opened.
    arrive_at: Option<f64>,
    /// Wall time it began flying out, once the simulation has it gone.
    leave_at: Option<f64>,
    /// Wall time it touches down, after which [`Pace::stay`] has to pass before
    /// it may leave.
    settled_at: f64,
    shown: bool,
    /// Pollen-basket fill, remembered so a homebound load doesn't vanish once
    /// the simulation stops reporting the bee on this tile.
    pollen: f32,
    /// The flower that load was packed from, remembered for the same reason.
    /// `None` only when the simulation never said, in which case the baskets
    /// fall back to a nondescript gold.
    pollen_from: Option<Species>,
}

/// The honeybee visits on the scene's tile, kept between frames (in egui's temp
/// data) so flights run on the wall clock rather than the simulation's legs —
/// a sim hop to the next patch can be over in a tick, but the bee still takes
/// its time climbing out of view. How much wall time that is comes from
/// [`Pace`], so the scene's clock and the simulation's keep step.
#[derive(Clone, Default)]
struct Flights {
    tile: Option<(i32, i32)>,
    last: f64,
    visits: HashMap<u64, Visit>,
    shown: usize,
    /// This frame's conversion from the two tick counts to wall seconds, kept
    /// here so drawing can read it without being handed the speed as well.
    pace: Pace,
    /// When the next flight in and the next flight out may begin.
    arrivals: Stagger,
    departures: Stagger,
}

/// Lets bees into or out of the scene one at a time.
///
/// The scene often learns of several comings and goings in one frame: at
/// fast-forward a frame spans many ticks, and a hive in the fast tier
/// (ROADMAP §3) reports a whole span's worth of them at once. Starting them all
/// on that frame sends a clump of bees through the air together. The scene is
/// cosmetic, so it spaces them out evenly across the time they built up over,
/// which is about how far apart they really were. Each batch is spread across
/// at most one flight's worth of time, so no bee is held back for more than
/// one flight.
#[derive(Clone, Copy, Default)]
struct Stagger {
    /// Earliest wall time the next flight may begin.
    next: f64,
    /// Wall time of the last batch, to measure what this one built up over.
    last: f64,
}

impl Stagger {
    /// Start times for `n` flights noticed at `now`, one after another.
    /// `frame` is the time since the previous frame and `cap` the most one
    /// batch may be spread across.
    fn release(&mut self, now: f64, frame: f64, cap: f64, n: usize) -> Vec<f64> {
        if n == 0 {
            return Vec::new();
        }
        let window = (now - self.last).min(cap).max(frame.min(cap));
        self.last = now;
        let step = window / n as f64;
        (0..n)
            .map(|_| {
                let t = now.max(self.next);
                self.next = t + step;
                t
            })
            .collect()
    }
}

impl Flights {
    /// Fold this frame's simulation state in: start arrival flights for bees
    /// about to land (or that landed unseen), start departure flights for bees
    /// the simulation no longer has here, and drop finished departures.
    fn update(
        &mut self,
        tile: (i32, i32),
        now: f64,
        resting: &[u64],
        inbound: &[(f32, u64)],
        pollen: &HashMap<u64, (f32, Option<Species>)>,
        pace: Pace,
    ) {
        // A fresh look at the tile seats the bees already working it rather
        // than flying them all in. Two quite different events can call for
        // that, and they used to share one branch with a bare half-second on
        // it, which made every repaint gap over half a second re-seat the whole
        // patch — bees stopped mid-glide and reappeared on their flowers.
        //
        // Looking at a different tile is a genuinely new scene: there is no
        // carried state that means anything, and the bees working the new patch
        // should already be on it when the player arrives.
        let moved = self.tile != Some(tile);
        // A gap is different. It is the same patch and the same bees; the scene
        // only missed some frames — because the window was occluded, another
        // view was open, or one frame simply took a long time — so the honest
        // thing is to carry every visit forward and let it resume where the
        // clock says it has got to. Past a whole residency, though, nothing
        // carried forward can still be true: every bee on screen has had time
        // to arrive, work its blossom and leave again unseen, so the state is
        // not stale by a little, it is meaningless, and re-seating is right.
        //
        // The threshold is a [`Pace`] rather than a fixed half-second for the
        // same reason the flights are: half a second is a twelfth of a visit at
        // 1x but a whole arrival flight at 32x, so a bare number means
        // something different at every speed.
        let stale = now - self.last > (2.0 * pace.flight + pace.stay) as f64;
        let fresh = moved || stale;
        if fresh {
            *self = Flights {
                tile: Some(tile),
                ..Default::default()
            };
        }
        // After the reset above, which would otherwise put the pace back to 1x.
        self.pace = pace;
        let frame = (now - self.last).max(0.0);
        self.last = now;
        let total = pace.flight;

        let mut here = HashSet::new();
        // Bees that started flying in this frame, to be spaced out below.
        let mut incoming = Vec::new();
        let mut add = |this: &mut Self, seed: u64, arrive_at: Option<f64>| {
            here.insert(seed);
            if let Some(v) = this.visits.get_mut(&seed) {
                if let Some(&(p, from)) = pollen.get(&seed) {
                    v.pollen = p;
                    // A load keeps the flower it was packed from; only a fresh
                    // report of one replaces it.
                    v.pollen_from = from.or(v.pollen_from);
                }
                return;
            }
            let shown = this.shown < MAX_SHOWN;
            this.shown += shown as usize;
            if shown && !fresh {
                incoming.push(seed);
            }
            let (pollen, pollen_from) = pollen.get(&seed).copied().unwrap_or((0.0, None));
            // A bee seated as the scene opened is settled already; one flying
            // in is settled once its flight is over.
            let settled_at = arrive_at.map_or(now, |a| a + total as f64);
            this.visits.insert(
                seed,
                Visit {
                    arrive_at,
                    leave_at: None,
                    settled_at,
                    shown,
                    pollen,
                    pollen_from,
                },
            );
        };
        for &seed in resting {
            add(self, seed, (!fresh).then_some(now));
        }
        // Begin the glide in so that it ends about when the simulation lands
        // the bee; opening the scene catches flights already under way.
        for &(secs, seed) in inbound {
            if secs <= total {
                let behind = if fresh { (total - secs) as f64 } else { 0.0 };
                add(self, seed, Some(now - behind));
            }
        }
        // A shuffled order, so which of a batch goes first is not down to the
        // order the simulation happens to list its bees in.
        let order = |seeds: &mut Vec<u64>| seeds.sort_by_key(|&s| (h(s, 71) * 1e9) as u64);
        order(&mut incoming);
        let cap = total as f64;
        let starts = self.arrivals.release(now, frame, cap, incoming.len());
        for (seed, start) in incoming.into_iter().zip(starts) {
            if let Some(v) = self.visits.get_mut(&seed) {
                v.arrive_at = Some(start);
                v.settled_at = start + total as f64;
            }
        }

        let mut gone = 0;
        let mut outgoing = Vec::new();
        self.visits.retain(|seed, v| {
            // The simulation is done with it, but it lingers on the blossom
            // until it has had its stay — which also means it has landed.
            let settled_for = now - v.settled_at;
            if !here.contains(seed) && v.leave_at.is_none() && settled_for >= pace.stay as f64 {
                v.leave_at = Some(now);
                if v.shown {
                    outgoing.push(*seed);
                }
            }
            let done = v.leave_at.is_some_and(|l| now - l > total as f64);
            gone += (done && v.shown) as usize;
            !done
        });
        self.shown -= gone;
        order(&mut outgoing);
        let starts = self.departures.release(now, frame, cap, outgoing.len());
        for (seed, start) in outgoing.into_iter().zip(starts) {
            self.visits.get_mut(&seed).unwrap().leave_at = Some(start);
        }
    }
}

/// Which way a visitor is pointing, given how far it has moved across the
/// scene since a moment ago. Only one going nowhere in particular gets to pick
/// for itself, so a patch of settled insects still faces every which way
/// without anything on the wing flying backwards.
fn facing(dx: f32, seed: u64) -> f32 {
    if dx.abs() < 0.05 {
        if h(seed, 31) < 0.5 { -1.0 } else { 1.0 }
    } else if dx > 0.0 {
        1.0
    } else {
        -1.0
    }
}

fn draw_bees(painter: &Painter, stage: &Stage, flights: &Flights) {
    /// How far along the flight to look to see which way a bee is going.
    const LOOK: f32 = 0.02;
    let now = stage.time as f64;
    // Every bee in the scene goes into one mesh. They are drawn in a single
    // run, between the pollinators and the foreground, with nothing of anyone
    // else's in among them — so gathering them up puts not one shape in a
    // different order than it was in before, and costs one buffer where a
    // crowded patch used to cost hundreds.
    //
    // One mesh still, now that the small ones are sprites: the sheet carries an
    // opaque white texel for the vector path to point at, so a scene holding
    // both tiers at once is one buffer and keeps its order.
    let mut mesh = bee::crowd(painter.ctx());
    for (&seed, v) in flights.visits.iter().filter(|(_, v)| v.shown) {
        let progress = |start: f64| ((now - start) as f32 / flights.pace.flight).clamp(0.0, 1.0);
        let arrived = v.arrive_at.map_or(1.0, progress);
        let spot = stage.wander(seed, &HONEYBEE_GAIT);
        let pollen = v.pollen;
        // A bee settled on a blossom folds her wings over her abdomen; she
        // only beats them in the air. Between flowers she is airborne for
        // the length of the hop, which `flying` already measures.
        let (p, scale, face, wing) = match v.leave_at {
            Some(l) => {
                let gone = progress(l);
                if gone >= 1.0 {
                    continue;
                }
                let away = seed ^ 0x5151_5151;
                let sky = stage.sky_pt(away);
                // She is down before she may leave (see [`Pace::stay`]), so a
                // departure always begins on the blossom rather than
                // snapping there from mid-air.
                let t = 1.0 - gone;
                let (p, s) = stage.approach(sky, spot, t, away);
                // She flies back down the same path, so a little *earlier*
                // along it is where she is headed.
                let (q, _) = stage.approach(sky, spot, (t - LOOK).max(0.0), away);
                (p, s, facing(q.x - p.x, seed), 1.0)
            }
            None if arrived <= 0.0 => continue,
            None if arrived < 1.0 => {
                let sky = stage.sky_pt(seed);
                let (p, s) = stage.approach(sky, spot, arrived, seed);
                let (q, _) = stage.approach(sky, spot, (arrived + LOOK).min(1.0), seed);
                (p, s, facing(q.x - p.x, seed), 1.0)
            }
            // Settled on the blossom, where she may face either way — and
            // where her wings are folded, not beating.
            None => (spot.pos, spot.scale, facing(0.0, seed), spot.flying),
        };
        draw_bee(
            &mut mesh,
            stage,
            p,
            scale,
            seed,
            Load {
                pollen,
                from: v.pollen_from,
            },
            face,
            wing,
        );
    }
    if !mesh.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// A single honeybee seen side-on: a furry thorax, a banded abdomen tapering to
/// a point, a head, wings blurred into an arc by their own beat, and — on a
/// pollen forager — a pair of baskets on the hind legs swelling with `pollen`
/// (0..1). Drawn as a body with a front and a back rather than as concentric
/// circles, which is what read as a bee-shaped button before.
#[allow(clippy::too_many_arguments)]
fn draw_bee(
    mesh: &mut egui::Mesh,
    stage: &Stage,
    p: Pos2,
    scale: f32,
    seed: u64,
    load: Load,
    face: f32,
    wing: f32,
) {
    let air = &stage.air;
    // Distance washes a bee back into the air like everything else, and out
    // here "how far away" is simply how small it is drawn.
    let far = (1.0 - scale).clamp(0.0, 1.0) * 0.4;
    let lit = |c: Color32, n: f32| air.far(air.lit(c, n), far);
    bee::add(
        mesh,
        p,
        scale,
        &bee::Bee {
            lit: &lit,
            light: air.light,
            key_side: air.slant(),
            // Which way it faces, so a patch of bees isn't all pointing one
            // way. The forage scene is seen from the side, so that is the only
            // choice there is to make — and for anything on the wing it is not
            // a choice at all, but wherever it is actually going.
            pose: bee::Pose::Side { dir: face },
            beat: stage.time + (seed & 0xff) as f32,
            pollen: load.pollen,
            pollen_color: super::pollen_tint(load.from),
            // Beating in the air, folded back over her abdomen once she is down
            // on a flower.
            wing,
            // On the wing, so the legs hang still rather than stepping.
            walk: 0.0,
            // Her legs are not on the ground, so there is no gait to keep.
            gait: 0.0,
            // Nothing to feed on in mid-air, so her tongue is folded away.
            tongue: 0.0,
            coat: bee::Coat::WORKER,
            caste: bee::Caste::Worker,
        },
    );
}

/// What a forager is carrying in her baskets: how much, and off which flower.
/// A forager works one species a trip, so the load has one colour.
#[derive(Clone, Copy)]
struct Load {
    pollen: f32,
    from: Option<Species>,
}

/// A visitor's little foraging round: its home perch plus the two nearest
/// others, so it wanders a tight cluster rather than zipping across the scene.
/// Falls back to just the home perch when the patch is too sparse.
pub(super) fn nearby_blossoms(perches: &[Perch], home: usize) -> Vec<usize> {
    let mut route = vec![home];
    if perches.len() <= 1 {
        return route;
    }
    let hp = perches[home].pos;
    let mut others: Vec<usize> = (0..perches.len()).filter(|&i| i != home).collect();
    others.sort_by(|&a, &b| {
        let da = (perches[a].pos - hp).length_sq();
        let db = (perches[b].pos - hp).length_sq();
        da.total_cmp(&db)
    });
    route.extend(others.into_iter().take(2));
    route
}

/// The light the sky is drawn with: continuous in both the senses the sun's
/// disc needs, where [`Air::snapped`] is continuous in neither.
///
/// The sky is the only part of the scene that draws the sun and the moon, and
/// there their `sun_x` and `sun_h` are not a lighting input but a pair of
/// screen coordinates. Two separate quantisations were showing up in them as
/// visible jumps of the disc:
///
/// * [`super::air::AIR_STEPS`], which rounds the light to 1/256 before it becomes a cache
///   key. On a 1200 px scene that is a ~4.7 px step, taken about every 4.4
///   ticks. The sky is never cached, so it simply does not need the rounding;
///   it takes the light unrounded and leaves the snapped one to the cache.
/// * The simulation clock, which advances in whole ticks. Even unrounded, the
///   sun would move once per tick — 0.2 s at 1x — in steps of up to ~1.7 px on
///   the same scene, which is still a visible twitch in a small bright disc.
///   The renderer already knows how far the wall clock has carried the frame
///   toward the next tick, so the hour is read between the two.
///
/// `light` and the sun's elevation are interpolated between this tick and the
/// next rather than recomputed from a fractional tick, so the clock stays the
/// one source of both and this cannot drift away from it if the astronomy
/// changes. Over 1/2000 of a day the curves are straight to well under a pixel.
/// The time of day is built from the tick count directly instead, because it
/// wraps from 1 back to 0 at midnight and interpolating across that seam would
/// put the sun on the wrong side of the sky for one frame a night.
fn sky_air(clock: &Clock, sub_tick: f32) -> Air {
    let f = sub_tick.clamp(0.0, 1.0);
    let next = Clock {
        tick: clock.tick + 1,
    };
    let tween = |a: f32, b: f32| a + (b - a) * f;
    let day = ((clock.tick % TICKS_PER_DAY) as f32 + f) / TICKS_PER_DAY as f32;
    Air::new(
        tween(clock.light(), next.light()),
        day,
        tween(clock.sun_elevation(), next.sun_elevation()),
    )
}

/// A stable `0.0..1.0` for visitor `seed`, one independent stream per `salt`.
fn h(seed: u64, salt: u64) -> f32 {
    let x = seed
        .wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash01((x ^ (x >> 31) ^ (x >> 47)) as u32)
}

fn smoothstep(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, u: f32) -> Pos2 {
    let v = 1.0 - u;
    let w = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
    pos2(
        w[0] * p0.x + w[1] * p1.x + w[2] * p2.x + w[3] * p3.x,
        w[0] * p0.y + w[1] * p1.y + w[2] * p2.y + w[3] * p3.y,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sim::time::{REF_LAT, TICKS_PER_DAY, day_length_hours};

    const TILE: (i32, i32) = (3, 4);

    fn update(f: &mut Flights, now: f64, resting: &[u64], inbound: &[(f32, u64)]) {
        // The tests all run the scene at 1x, the pace the behaviour they assert
        // was written against.
        f.update(
            TILE,
            now,
            resting,
            inbound,
            &HashMap::new(),
            Pace::default(),
        );
    }

    /// Paint one frame headlessly and hand back the shapes it produced.
    fn frame(draw: impl FnMut(&Painter)) -> Vec<egui::Shape> {
        frame_at(egui::vec2(400.0, 300.0), draw)
    }

    /// [`frame`], on a canvas of a chosen size. The plant scenes are measured
    /// on something nearer the window the game is really played in, because
    /// everything about their shape is derived from the rect they are given.
    fn frame_at(size: Vec2, draw: impl FnMut(&Painter)) -> Vec<egui::Shape> {
        let mut draw = draw;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| draw(ui.painter()));
        out.shapes.into_iter().map(|c| c.shape).collect()
    }

    /// The canvas the plant scenes are measured on, and where its horizon
    /// falls — the same 0.56 of the height [`draw_forage`] uses, so a measured
    /// plant stands at the depth it stands at in the game.
    const MEASURE: Vec2 = egui::vec2(800.0, 500.0);
    fn measure_rect() -> (Rect, f32) {
        let rect = Rect::from_min_size(Pos2::ZERO, MEASURE);
        (rect, rect.top() + rect.height() * 0.56)
    }

    #[test]
    fn distant_scrub_meets_the_ground_without_hills() {
        let air = Air::new(1.0, 0.5, 0.9);
        let base = Color32::from_rgb(96, 150, 74);
        let scrub = air.far(air.lit(gain(base, 0.72), 0.3), 0.92);
        for size in [vec2(360.0, 360.0), MEASURE, vec2(1280.0, 800.0)] {
            let rect = Rect::from_min_size(pos2(17.0, 31.0), size);
            let horizon = rect.top() + rect.height() * 0.56;
            for seed in 0..32 {
                let shapes = frame_at(size, |p| {
                    draw_ground(p, rect, horizon, &air, base, seed);
                });
                let mut found = false;
                for shape in &shapes {
                    if let Shape::Path(path) = shape
                        && path.fill == scrub
                    {
                        found = true;
                        assert!(
                            path.points.iter().any(|p| p.y > horizon),
                            "floating skyline scrub: seed {seed}, size {size:?}"
                        );
                    }
                }
                assert!(found, "no skyline scrub was drawn");
            }
        }
    }

    /// Every species `GrowthForm::Bush` covers. All five were once drawn by
    /// the same code, with the same berry, and differed only in the colour of
    /// their flowers; the claims that they no longer read alike are made about
    /// this list.
    const BUSHES: [Species; 5] = [
        Species::Blackberry,
        Species::Gorse,
        Species::TeaTree,
        Species::Bursaria,
        Species::Ivy,
    ];

    /// A patch of `species` at `density`, in the species' own blossom colour.
    fn patch_of(species: Species, density: f32) -> FlowerPatch {
        let (r, g, b) = species.color();
        FlowerPatch {
            species,
            density,
            pollen_ratio: 0.5,
            nectar: 50.0,
            max_nectar: 50.0,
            pollen: 50.0,
            max_pollen: 50.0,
            color: (r, g, b),
            regrowing: false,
            forced_bloom: false,
        }
    }

    /// Draw one species' whole plant scene — the shapes, and the perches the
    /// bees would work — the way [`build_scene`] does, minus the sky, hills
    /// and ground that are not the plant.
    fn plant(
        species: Species,
        density: f32,
        blooming: bool,
        fruiting: bool,
        seed: u32,
    ) -> (Vec<egui::Shape>, Vec<Perch>) {
        let (rect, horizon) = measure_rect();
        let air = Air::new(1.0, 0.5, 0.9);
        let patch = patch_of(species, density);
        let mut anchors = Vec::new();
        let shapes = frame_at(MEASURE, |pt| {
            anchors = draw_scene(
                pt,
                rect,
                horizon,
                Some(&patch),
                blooming,
                fruiting,
                None,
                seed,
                &air,
            );
        });
        (shapes, anchors)
    }

    /// Draw a plant with some of its passes held back, so what one pass
    /// contributes to the silhouette can be measured rather than argued. See
    /// [`super::only_passes`].
    fn plant_passes(species: Species, seed: u32, passes: &[&'static str]) -> Vec<egui::Shape> {
        let _guard = super::only_passes(passes);
        plant(species, 1.0, false, false, seed).0
    }

    /// The triangles a shape list tessellates to, which is what the player
    /// actually sees filled. Nearly-transparent triangles — cast shadows, the
    /// haze — are dropped: a shadow on the grass is not part of the plant.
    fn triangles(shapes: &[egui::Shape]) -> Vec<[Pos2; 3]> {
        let ctx = egui::Context::default();
        // The tessellator needs the font atlas, which only exists once the
        // context has run a frame.
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, MEASURE)),
                ..Default::default()
            },
            |_| {},
        );
        let clipped: Vec<egui::epaint::ClippedShape> = shapes
            .iter()
            .map(|s| egui::epaint::ClippedShape {
                clip_rect: Rect::EVERYTHING,
                shape: s.clone(),
            })
            .collect();
        let mut out = Vec::new();
        for prim in ctx.tessellate(clipped, 1.0) {
            if let egui::epaint::Primitive::Mesh(m) = prim.primitive {
                for idx in m.indices.as_chunks::<3>().0 {
                    let v = [
                        m.vertices[idx[0] as usize],
                        m.vertices[idx[1] as usize],
                        m.vertices[idx[2] as usize],
                    ];
                    // Anti-aliasing feathers every fill out to a transparent
                    // rim, so a threshold rather than "any alpha at all" is
                    // what separates the drawn thing from its own soft edge.
                    if v.iter().map(|v| v.color.a() as u32).max().unwrap_or(0) < 80 {
                        continue;
                    }
                    out.push([v[0].pos, v[1].pos, v[2].pos]);
                }
            }
        }
        out
    }

    /// What a drawn plant covers, as a coarse bitmap, and the handful of
    /// numbers that say whether it reads as a tangle or as a blob.
    ///
    /// No one working on this can see the screen, so "it looks better" is not
    /// available as evidence. This is: the shapes are tessellated to the
    /// triangles the GPU would fill, and those are sampled on a grid over the
    /// plant's own bounding box. Everything below is a property of that
    /// bitmap, and every claim this work package makes about a silhouette is
    /// one of them.
    struct Silhouette {
        n: usize,
        cells: Vec<bool>,
        bbox: Rect,
    }

    impl Silhouette {
        const N: usize = 128;

        fn of(shapes: &[egui::Shape]) -> Silhouette {
            Silhouette::of_tris(&triangles(shapes))
        }

        fn of_tris(tris: &[[Pos2; 3]]) -> Silhouette {
            let n = Silhouette::N;
            let mut bbox = Rect::NOTHING;
            for t in tris {
                for p in t {
                    bbox.extend_with(*p);
                }
            }
            let mut cells = vec![false; n * n];
            if !bbox.is_positive() {
                return Silhouette { n, cells, bbox };
            }
            let (sx, sy) = (bbox.width() / n as f32, bbox.height() / n as f32);
            for t in tris {
                // Only the cells under the triangle's own box are worth
                // testing; a whole-grid test per triangle is minutes of work
                // on a scene of this size.
                let tb = Rect::from_points(t);
                let lo = |v: f32, o: f32, s: f32| ((v - o) / s).floor().max(0.0) as usize;
                let hi = |v: f32, o: f32, s: f32| ((v - o) / s).ceil().min(n as f32) as usize;
                for gy in lo(tb.top(), bbox.top(), sy)..hi(tb.bottom(), bbox.top(), sy) {
                    for gx in lo(tb.left(), bbox.left(), sx)..hi(tb.right(), bbox.left(), sx) {
                        let i = gy * n + gx;
                        if cells[i] {
                            continue;
                        }
                        let p = pos2(
                            bbox.left() + (gx as f32 + 0.5) * sx,
                            bbox.top() + (gy as f32 + 0.5) * sy,
                        );
                        if inside(t, p) {
                            cells[i] = true;
                        }
                    }
                }
            }
            Silhouette { n, cells, bbox }
        }

        fn at(&self, x: usize, y: usize) -> bool {
            self.cells[y * self.n + x]
        }

        /// The topmost and bottommost covered cell of a column, if any.
        fn span(&self, x: usize) -> Option<(usize, usize)> {
            let top = (0..self.n).find(|&y| self.at(x, y))?;
            let bot = (0..self.n).rev().find(|&y| self.at(x, y))?;
            Some((top, bot))
        }

        /// Covered cells as a fraction of the bounding box. An ellipse of
        /// overlapping blobs comes out near π/4; a tangle of canes does not.
        fn fill(&self) -> f32 {
            self.cells.iter().filter(|c| **c).count() as f32 / (self.n * self.n) as f32
        }

        /// How much sky there is *inside* the plant: averaged over covered
        /// columns, the empty fraction between the column's top and bottom.
        /// This is the one that says "you can see through it".
        fn porosity(&self) -> f32 {
            let mut sum = 0.0;
            let mut cols = 0;
            for x in 0..self.n {
                let Some((top, bot)) = self.span(x) else {
                    continue;
                };
                let h = bot - top + 1;
                let filled = (top..=bot).filter(|&y| self.at(x, y)).count();
                sum += 1.0 - filled as f32 / h as f32;
                cols += 1;
            }
            if cols == 0 { 0.0 } else { sum / cols as f32 }
        }

        /// The top profile, as a fraction of the plant's height above the
        /// bottom of its box — 1 at the top of the box, 0 at the bottom.
        fn profile(&self) -> Vec<Option<f32>> {
            (0..self.n)
                .map(|x| {
                    self.span(x)
                        .map(|(top, _)| 1.0 - top as f32 / (self.n - 1) as f32)
                })
                .collect()
        }

        /// Prominent spikes in the top profile: local maxima standing at least
        /// 6% of the plant's height above the lower of the two troughs either
        /// side of them. A cane tip breaking out of the leaf mass is one of
        /// these; an ellipse has exactly one.
        fn spikes(&self) -> usize {
            let p: Vec<f32> = self.profile().into_iter().flatten().collect();
            if p.len() < 5 {
                return 0;
            }
            let mut n = 0;
            for i in 1..p.len() - 1 {
                if p[i] < p[i - 1] || p[i] < p[i + 1] {
                    continue;
                }
                let left = p[..i].iter().copied().fold(f32::MAX, f32::min);
                let right = p[i + 1..].iter().copied().fold(f32::MAX, f32::min);
                // A plateau's every cell would otherwise count as its own
                // spike, so a peak has to be strictly above its left neighbour.
                if p[i] > p[i - 1] && p[i] - left.max(right) >= 0.06 {
                    n += 1;
                }
            }
            n
        }

        /// How broken the top edge is: the fraction of neighbouring column
        /// pairs whose tops differ by at least 1.5% of the height. A smooth
        /// dome is near zero; a tangle of canes is not.
        fn ragged(&self) -> f32 {
            let p: Vec<f32> = self.profile().into_iter().flatten().collect();
            if p.len() < 2 {
                return 0.0;
            }
            let steps = p
                .windows(2)
                .filter(|w| (w[0] - w[1]).abs() >= 0.015)
                .count();
            steps as f32 / (p.len() - 1) as f32
        }

        fn height_px(&self) -> f32 {
            self.bbox.height()
        }
        fn width_px(&self) -> f32 {
            self.bbox.width()
        }
    }

    /// Whether `p` is inside triangle `t`, by the sign of the three edge
    /// cross products.
    fn inside(t: &[Pos2; 3], p: Pos2) -> bool {
        let edge = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        let (d0, d1, d2) = (edge(t[0], t[1]), edge(t[1], t[2]), edge(t[2], t[0]));
        let neg = d0 < 0.0 || d1 < 0.0 || d2 < 0.0;
        let pos = d0 > 0.0 || d1 > 0.0 || d2 > 0.0;
        !(neg && pos)
    }

    /// Every filled triangle of a bare plant, for asking whether a perch is on
    /// one. A `Rect` per shape — which is what the tree's test used — passes a
    /// blossom sitting in the corner of a leaf's bounding box but off the leaf,
    /// and once a plant is deliberately full of holes that stops being a
    /// detail.
    fn solid_of(shapes: &[egui::Shape]) -> Vec<[Pos2; 3]> {
        triangles(shapes)
    }

    pub(super) fn probe_all() {
        for sp in BUSHES {
            let mut f = 0.0;
            let mut po = 0.0;
            let mut sp_k = 0.0;
            let mut rg = 0.0;
            let mut hh = 0.0;
            let mut ww = 0.0;
            for seed in 0..8u32 {
                let s = Silhouette::of(&plant(sp, 1.0, false, false, seed * 97 + 3).0);
                f += s.fill();
                po += s.porosity();
                sp_k += s.spikes() as f32;
                rg += s.ragged();
                hh += s.height_px();
                ww += s.width_px();
            }
            let n = 8.0;
            println!(
                "{:?} fill={:.3} por={:.3} spikes={:.1} ragged={:.3} h={:.0} w={:.0}",
                sp,
                f / n,
                po / n,
                sp_k / n,
                rg / n,
                hh / n,
                ww / n
            );
            let full = Silhouette::of(&plant(sp, 1.0, false, false, 3).0).height_px();
            let nocane = Silhouette::of(&plant_passes(
                sp,
                3,
                &["thicket", "understorey", "leaves", "support"],
            ))
            .height_px();
            let canes = Silhouette::of(&plant_passes(sp, 3, &["canes"])).width_px();
            let under = Silhouette::of(&plant_passes(sp, 3, &["understorey"])).width_px();
            println!(
                "   full_h={full:.0} nocane_h={nocane:.0} cane_w={canes:.0} under_w={under:.0}"
            );
            let (sh, an) = plant(sp, 1.0, true, false, 3);
            println!(
                "   bloom shapes={} anchors={} tris={}",
                sh.len(),
                an.len(),
                triangles(&sh).len()
            );
            let (sh2, an2) = plant(sp, 1.0, false, true, 3);
            println!("   fruit shapes={} anchors={}", sh2.len(), an2.len());
            if sp == Species::Ivy {
                for seed in [3u32, 71, 404] {
                    let wood = solid_of(&plant_passes(sp, seed, &["support"]));
                    let canes = solid_of(&plant_passes(sp, seed, &["canes"]));
                    let leaves = solid_of(&plant_passes(sp, seed, &["leaves"]));
                    let sil = Silhouette::of_tris(&wood);
                    println!(
                        "   ivy seed={seed} wood_tris={} cane_on_wood={:.3} leaf_on_wood={:.3} wood_w/h={:.2}",
                        wood.len(),
                        frac_on(&canes, &wood),
                        frac_on(&leaves, &wood),
                        sil.width_px() / sil.height_px().max(1.0),
                    );
                }
            }
        }
    }

    /// What fraction of `tris` have their centre on one of `wood`.
    ///
    /// The question "is the ivy *on* the log, or merely beside it" has an
    /// answer in the triangles: tessellate the wood on its own, tessellate the
    /// stems or the leaves on their own, and ask how much of the second lands
    /// on the first. A bush drawn next to a prop scores near nothing.
    fn frac_on(tris: &[[Pos2; 3]], wood: &[[Pos2; 3]]) -> f32 {
        if tris.is_empty() {
            return 0.0;
        }
        let hits = tris
            .iter()
            .filter(|t| {
                let c = pos2(
                    (t[0].x + t[1].x + t[2].x) / 3.0,
                    (t[0].y + t[1].y + t[2].y) / 3.0,
                );
                on_solid(wood, c)
            })
            .count();
        hits as f32 / tris.len() as f32
    }

    /// Whether `p` lies on any of them, within half a pixel — a blossom whose
    /// centre is a hair off the leaf it is drawn on is still on the leaf.
    fn on_solid(solid: &[[Pos2; 3]], p: Pos2) -> bool {
        solid.iter().any(|t| {
            inside(t, p)
                || [
                    vec2(0.5, 0.0),
                    vec2(-0.5, 0.0),
                    vec2(0.0, 0.5),
                    vec2(0.0, -0.5),
                ]
                .iter()
                .any(|d| inside(t, p + *d))
        })
    }

    /// A bee does not teleport as the light changes.
    ///
    /// Bees do not stand on the leaf clumps, they stand on the blossom, and
    /// each one's circuit is her perch plus its two *nearest* neighbours. So
    /// when blossom was indexed by the sun-sorted clump order, a small
    /// movement of the sun moved the flowers, which changed which perches were
    /// nearest each other, which changed every bee's route and the timing of
    /// her hops. She did not drift — she jumped.
    ///
    /// This pins the symptom directly: hold game time still, move the sun by a
    /// single frame's worth, and ask where each bee is.
    #[test]
    fn a_bee_does_not_jump_when_the_sun_moves_a_little() {
        let patch = FlowerPatch {
            species: Species::AppleBlossom,
            density: 1.0,
            pollen_ratio: 0.5,
            nectar: 50.0,
            max_nectar: 50.0,
            pollen: 50.0,
            max_pollen: 50.0,
            color: (240, 230, 240),
            regrowing: false,
            forced_bloom: false,
        };
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let bees_at = |elevation: f32| -> Vec<Pos2> {
            let air = Air::new(1.0, 0.6, elevation);
            let mut anchors = Vec::new();
            frame(|pt| {
                draw_one_tree(
                    pt,
                    200.0,
                    280.0,
                    180.0,
                    70.0,
                    Color32::from_rgb(70, 110, 60),
                    Some(&patch),
                    true,
                    11,
                    &air,
                    0.2,
                    Some(1.0),
                    &mut anchors,
                );
            });
            // Game time is held still, so any movement is the light's doing.
            let stage = Stage::new(rect, 280.0, &anchors, 4.0, air);
            (0..24u64)
                .map(|s| stage.wander(s * 7 + 1, &HONEYBEE_GAIT).pos)
                .collect()
        };
        // Walk the sun up the sky in small steps, as a morning does, and ask
        // what the worst single step costs. One step rarely flips two clumps
        // past each other; across a morning they flip constantly, and every
        // flip is a visible jump.
        const STEPS: u32 = 300;
        let mut worst = 0.0f32;
        let mut prev = bees_at(0.05);
        for k in 1..=STEPS {
            let elev = 0.05 + 0.94 * k as f32 / STEPS as f32;
            let now = bees_at(elev);
            let step = prev
                .iter()
                .zip(&now)
                .map(|(a, b)| (*a - *b).length())
                .fold(0.0f32, f32::max);
            worst = worst.max(step);
            prev = now;
        }
        assert!(
            worst < 1.0,
            "over a morning, a bee's worst single-step move was {worst:.1} px \
             with game time held still; she is being teleported, not flown"
        );
    }

    /// Blossom stays put as the sun crosses the sky.
    ///
    /// The leaf clumps are sorted by how sunlit each one is, so the brightest
    /// paint on top. That order changes continuously through the day, because
    /// the lighting term reads [`Air::slant`], which tracks the sun. Hanging
    /// blossom on a clump by its *position in that sorted list* therefore
    /// reshuffled every flower on the tree as the light moved — the blossom
    /// flickered and shifted, and because bees perch on the blossom, they
    /// jerked and teleported along with it. The clumps themselves never move;
    /// only the paint order does.
    #[test]
    fn blossom_does_not_move_as_the_sun_crosses_the_sky() {
        let patch = FlowerPatch {
            species: Species::AppleBlossom,
            density: 1.0,
            pollen_ratio: 0.5,
            nectar: 50.0,
            max_nectar: 50.0,
            pollen: 50.0,
            max_pollen: 50.0,
            color: (240, 230, 240),
            regrowing: false,
            forced_bloom: false,
        };
        let anchors_at = |time_of_day: f32, elevation: f32, seed: u32| -> Vec<Pos2> {
            let air = Air::new(1.0, time_of_day, elevation);
            let mut a = Vec::new();
            frame(|pt| {
                draw_one_tree(
                    pt,
                    200.0,
                    280.0,
                    180.0,
                    70.0,
                    Color32::from_rgb(70, 110, 60),
                    Some(&patch),
                    true,
                    seed,
                    &air,
                    0.2,
                    Some(1.0),
                    &mut a,
                );
            });
            a.into_iter().map(|p| p.pos).collect()
        };
        for seed in [1u32, 7, 23, 99, 512] {
            // Morning, noon and evening: the sun swings from one side of the
            // frame to the other, which is exactly what reorders the clumps.
            let morning = anchors_at(0.25, 0.35, seed);
            let noon = anchors_at(0.5, 0.95, seed);
            let evening = anchors_at(0.8, 0.25, seed);
            assert!(!noon.is_empty(), "seed {seed}: the tree drew no blossom");
            assert_eq!(
                morning, noon,
                "seed {seed}: the blossom moved between morning and noon"
            );
            assert_eq!(
                noon, evening,
                "seed {seed}: the blossom moved between noon and evening"
            );
        }
    }

    /// No blossom may hang in mid-air.
    ///
    /// The leaf clumps reach only about three-quarters of the canopy's nominal
    /// radius and are scattered at random within it, so blossom spread over the
    /// full radius came down past the edge of the foliage — a flower attached
    /// to nothing, which is what players saw. Every blossom is now hung on a
    /// clump.
    ///
    /// Drawing the same tree twice, bare and then in bloom, isolates the
    /// foliage: the tree is a pure function of its seed, so the shapes of the
    /// bare pass are exactly the leaves and wood of the blooming one.
    #[test]
    fn no_blossom_floats_off_the_foliage() {
        let air = Air::new(1.0, 0.5, 0.9);
        let patch = FlowerPatch {
            species: Species::AppleBlossom,
            density: 1.0,
            pollen_ratio: 0.5,
            nectar: 50.0,
            max_nectar: 50.0,
            pollen: 50.0,
            max_pollen: 50.0,
            color: (240, 230, 240),
            regrowing: false,
            forced_bloom: false,
        };
        for seed in [1u32, 7, 23, 99, 512] {
            let tree = |blooming: bool, anchors: &mut Vec<Perch>| {
                let mut out = Vec::new();
                let shapes = frame(|pt| {
                    let mut a = Vec::new();
                    draw_one_tree(
                        pt,
                        200.0,
                        280.0,
                        180.0,
                        70.0,
                        Color32::from_rgb(70, 110, 60),
                        Some(&patch),
                        blooming,
                        seed,
                        &air,
                        0.2,
                        Some(1.0),
                        &mut a,
                    );
                    out = a;
                });
                anchors.extend(out);
                shapes
            };
            let bare = tree(false, &mut Vec::new());
            let mut anchors = Vec::new();
            tree(true, &mut anchors);
            assert!(!anchors.is_empty(), "seed {seed}: the tree drew no blossom");

            // Where the tree's own wood and leaves actually are.
            let mut solid: Vec<Rect> = Vec::new();
            for sh in &bare {
                if let egui::Shape::Path(p) = sh
                    && p.points.len() >= 3
                {
                    solid.push(Rect::from_points(&p.points));
                }
            }
            assert!(!solid.is_empty(), "seed {seed}: the bare tree drew nothing");
            for a in &anchors {
                assert!(
                    solid.iter().any(|r| r.contains(a.pos)),
                    "seed {seed}: a blossom at {:?} is on none of the tree's \
                     {} leaf clumps or limbs — it is floating in the sky",
                    a.pos,
                    solid.len()
                );
            }
        }
    }

    /// The scene and the map symbol draw the same plant, so they take the
    /// shape from the one table. A lavender spike drawn as a five-petalled
    /// daisy is a different plant from the one on the tile the player clicked.
    #[test]
    fn every_species_keeps_its_own_flower_shape_in_the_scene() {
        use crate::gui::flower::bloom_of;
        let air = Air::new(1.0, 0.5, 0.9);
        let mut seen: Vec<(Bloom, usize)> = Vec::new();
        let all = [
            Species::Leatherwood,
            Species::WhiteClover,
            Species::BlueGum,
            Species::Blackberry,
            Species::Wattle,
            Species::Wildflower,
            Species::AppleBlossom,
            Species::CherryBlossom,
            Species::Lavender,
            Species::Poppy,
            Species::Tulip,
        ];
        for sp in all {
            let bloom = bloom_of(sp);
            let n = frame(|pt| {
                draw_blossom(pt, &air, pos2(200.0, 150.0), 9.0, Color32::WHITE, bloom, 7)
            })
            .len();
            seen.push((bloom, n));
        }
        // Each distinct shape really does draw differently; otherwise the table
        // would be decoration.
        for a in &seen {
            for b in &seen {
                if a.0 == b.0 {
                    assert_eq!(a.1, b.1, "the same bloom drew differently");
                }
            }
        }
        let shapes: Vec<Bloom> = {
            let mut v: Vec<Bloom> = seen.iter().map(|s| s.0).collect();
            v.dedup();
            v.sort_by_key(|b| format!("{b:?}"));
            v.dedup();
            v
        };
        assert!(
            shapes.len() >= 5,
            "the scene should paint more than one kind of flower, saw {shapes:?}"
        );
        // A spike of buds is not a star of petals, and the drawing has to agree.
        let counts: Vec<usize> = shapes
            .iter()
            .map(|&bloom| {
                frame(|pt| {
                    draw_blossom(pt, &air, pos2(200.0, 150.0), 9.0, Color32::WHITE, bloom, 7)
                })
                .len()
            })
            .collect();
        assert!(
            counts
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                > 1,
            "every shape drew the same number of parts: {counts:?}"
        );
    }

    /// Too small to see, every flower is a dot — the shapes are only worth the
    /// work once there is room for them.
    #[test]
    fn a_tiny_blossom_is_still_just_a_dot() {
        let air = Air::new(1.0, 0.5, 0.9);
        for bloom in [Bloom::Star(5), Bloom::Spike, Bloom::Puff, Bloom::Filament] {
            let n = frame(|pt| {
                draw_blossom(pt, &air, pos2(200.0, 150.0), 1.5, Color32::WHITE, bloom, 7)
            })
            .len();
            assert_eq!(n, 1, "{bloom:?} drew {n} shapes at a pixel and a half");
        }
    }

    /// A forager works one species a trip, and her baskets come home that
    /// colour. The scene has to carry the flower she was on through to the
    /// drawing, or every load is the same orange.
    #[test]
    fn a_load_keeps_the_colour_of_the_flower_it_came_off() {
        let mut f = Flights::default();
        let mut loads = HashMap::new();
        loads.insert(5u64, (0.8f32, Some(Species::WhiteClover)));
        f.update(TILE, 0.0, &[5], &[], &loads, Pace::default());
        assert_eq!(f.visits[&5].pollen_from, Some(Species::WhiteClover));
        let (r, g, b) = crate::pollen::species_hue(Species::WhiteClover);
        assert_eq!(
            super::super::pollen_tint(f.visits[&5].pollen_from),
            Color32::from_rgb(r, g, b),
            "clover pollen is brown, not orange"
        );
        // The flow is remembered while she sits, so she does not change colour
        // on the blossom when the simulation stops reporting her load.
        f.update(TILE, 0.1, &[5], &[], &HashMap::new(), Pace::default());
        assert_eq!(f.visits[&5].pollen_from, Some(Species::WhiteClover));
    }

    /// A bee that has landed stops beating her wings: she folds them back over
    /// her abdomen, which is how a bee on a flower actually sits.
    #[test]
    fn a_bee_settled_on_a_blossom_stops_beating_her_wings() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let anchors = [
            Perch {
                pos: pos2(120.0, 180.0),
                scale: 1.0,
            },
            Perch {
                pos: pos2(260.0, 150.0),
                scale: 1.0,
            },
        ];
        let air = Air::new(1.0, 0.5, 0.9);
        let seed = 12u64;
        let mut sat = false;
        let mut flew = false;
        for k in 0..400 {
            let stage = Stage::new(rect, 200.0, &anchors, k as f32 * 0.05, air);
            let spot = stage.wander(seed, &HONEYBEE_GAIT);
            // `spot.flying` is exactly what `draw_bees` hands the drawing as
            // the wing-beat for a settled bee.
            if spot.flying == 0.0 {
                sat = true;
            } else if spot.flying > 0.5 {
                flew = true;
            }
        }
        assert!(sat, "she never settled");
        assert!(flew, "she never flew between blossoms");
    }

    #[test]
    fn bees_already_working_are_seated_when_the_scene_opens() {
        let mut f = Flights::default();
        update(&mut f, 10.0, &[1, 2], &[]);
        assert!(
            f.visits
                .values()
                .all(|v| v.arrive_at.is_none() && v.leave_at.is_none())
        );
    }

    #[test]
    fn departure_outlives_a_sim_leg_that_is_over_in_a_frame() {
        let mut f = Flights::default();
        update(&mut f, 0.0, &[7], &[]);
        // The simulation has the bee gone the very next frame…
        update(&mut f, 0.016, &[], &[]);
        // …but the scene keeps it on the blossom for its stay before it goes.
        assert_eq!(f.visits[&7].leave_at, None);
        let mut now = 0.016;
        let step_to = |f: &mut Flights, end: f64, now: &mut f64| {
            while *now < end {
                *now += 0.1;
                update(f, *now, &[], &[]);
            }
        };
        let stay = Pace::default().stay as f64;
        step_to(&mut f, stay - 0.2, &mut now);
        assert_eq!(f.visits[&7].leave_at, None);
        step_to(&mut f, stay + 0.2, &mut now);
        let left = f.visits[&7]
            .leave_at
            .expect("the stay is over, so it flies out");
        // Only then does it spend the wall clock flying out.
        let total = Pace::default().flight as f64;
        step_to(&mut f, left + total - 0.2, &mut now);
        assert!(f.visits.contains_key(&7));
        step_to(&mut f, left + total + 0.2, &mut now);
        assert!(!f.visits.contains_key(&7));
        assert_eq!(f.shown, 0);
    }

    #[test]
    fn a_bee_never_leaves_before_it_has_landed() {
        let mut f = Flights::default();
        // Open the scene on an empty tile, then send one bee in…
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(1.0, 9)]);
        let arrived = f.visits[&9].arrive_at.expect("a flight is under way");
        // …which the simulation drops again while it is still descending.
        let mut now = 0.2;
        while now < 20.0 {
            now += 0.1;
            update(&mut f, now, &[], &[]);
            if let Some(v) = f.visits.get(&9) {
                if let Some(left) = v.leave_at {
                    // Departing mid-descent would snap it onto the blossom from
                    // mid-air; it has to be fully down first.
                    let landed = arrived + Pace::default().flight as f64;
                    assert!(left >= landed, "left at {left} but only lands at {landed}");
                    return;
                }
            }
        }
        panic!("the bee never left");
    }

    /// Bees the simulation reports together — a fast-tier span's worth, or a
    /// frame at 256x — still come and go one at a time, each within a flight
    /// of when the simulation said.
    #[test]
    fn a_batch_comes_and_goes_one_at_a_time() {
        let pace = Pace::new(Speed::X64.tick_interval());
        let mut f = Flights::default();
        let step = |f: &mut Flights, now: f64, resting: &[u64], inbound: &[(f32, u64)]| {
            f.update(TILE, now, resting, inbound, &HashMap::new(), pace);
        };
        let seeds: Vec<u64> = (1..=8).collect();
        step(&mut f, 0.0, &[], &[]);
        let inbound: Vec<_> = seeds.iter().map(|&s| (0.0, s)).collect();
        let t0 = 0.016;
        step(&mut f, t0, &[], &inbound);
        let mut starts: Vec<f64> = seeds
            .iter()
            .map(|s| f.visits[s].arrive_at.unwrap())
            .collect();
        starts.sort_by(f64::total_cmp);
        assert!(
            starts.windows(2).all(|w| w[1] > w[0]),
            "arrivals start together: {starts:?}"
        );
        assert!(starts[0] >= t0 && starts[7] < t0 + pace.flight as f64);

        // All gone from the simulation in one frame, once they have had their
        // stay: they leave one by one too.
        let mut now = t0;
        while now < t0 + 2.0 * (pace.flight + pace.stay) as f64 {
            now += 0.016;
            step(&mut f, now, &seeds, &[]);
        }
        now += 0.016;
        step(&mut f, now, &[], &[]);
        let mut leaves: Vec<f64> = seeds
            .iter()
            .map(|s| f.visits[s].leave_at.unwrap())
            .collect();
        leaves.sort_by(f64::total_cmp);
        assert!(
            leaves.windows(2).all(|w| w[1] > w[0]),
            "departures start together: {leaves:?}"
        );
        assert!(leaves[0] >= now && leaves[7] < now + pace.flight as f64);
    }

    /// Spacing bees out never builds a backlog: a steady stream, one batch a
    /// fast-tier span, is let in about as fast as it comes.
    #[test]
    fn staggering_keeps_up_with_a_steady_stream() {
        let mut s = Stagger::default();
        let span = 0.031; // ten ticks at 64x
        let mut now = 0.0;
        let mut last = 0.0;
        for _ in 0..1000 {
            now += span;
            last = *s.release(now, span, 0.5, 5).last().unwrap();
        }
        assert!(last - now < span, "{:.3}s behind", last - now);
    }

    #[test]
    fn arrival_starts_only_when_the_landing_is_near() {
        let mut f = Flights::default();
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(60.0, 9)]);
        assert!(f.visits.is_empty());
        update(&mut f, 0.2, &[], &[(1.0, 9)]);
        assert_eq!(f.visits[&9].arrive_at, Some(0.2));
        // Landing in the simulation doesn't restart or cut short the flight.
        update(&mut f, 0.3, &[9], &[]);
        assert_eq!(f.visits[&9].arrive_at, Some(0.2));
    }

    #[test]
    fn one_times_pace_is_exactly_what_the_scene_has_always_done() {
        // The owner's constraint: at the speeds a player actually watches a
        // patch at, nothing may feel different. 1x is the anchor — six seconds
        // of flight and ten of stay, the wall-clock constants this scene used
        // before the two became tick counts — and the floors must not touch it.
        let pace = Pace::new(Speed::X1.tick_interval());
        assert_eq!(
            pace,
            Pace {
                flight: 6.0,
                stay: 10.0
            }
        );
        // Paused there is no tick interval; the scene finishes an animation
        // already under way at the 1x pace rather than at an infinite one.
        assert_eq!(Pace::new(None), pace);
        assert_eq!(Pace::default(), pace);
        // And every step down from 1x is the same picture half as long again,
        // until the floors take over at the top two speeds.
        for (speed, floored) in [
            (Speed::X2, false),
            (Speed::X4, false),
            (Speed::X8, false),
            (Speed::X16, true),
            (Speed::X32, true),
        ] {
            let p = Pace::new(speed.tick_interval());
            assert_eq!(
                p.flight <= Pace::MIN_FLIGHT || p.stay <= Pace::MIN_STAY,
                floored,
                "{} floors",
                speed.label()
            );
            assert!(p.flight >= Pace::MIN_FLIGHT && p.stay >= Pace::MIN_STAY);
        }
    }

    #[test]
    fn a_bee_at_dusk_is_off_the_screen_before_dawn_at_32x() {
        // The bug this pacing exists to fix. The scene used to hold a bee for
        // a fixed sixteen wall seconds — fly in, stay, fly out — while a whole
        // game-day at 32x is 12.5 s and a summer night only a third of that.
        // The dusk cohort could not physically leave before the next morning,
        // so a player watching one patch at speed saw a crowd arrive at sunset,
        // sit out the night and stream off at dawn.
        let day_secs = TICKS_PER_DAY as f32 * Speed::X32.tick_interval().unwrap().as_secs_f32();
        // The shortest night of the year, from the clock's own photoperiod
        // rather than a guess: the longest day at the reference latitude.
        let longest_day_h = (0..366)
            .map(|d| day_length_hours(REF_LAT, d as f32))
            .fold(f32::MIN, f32::max);
        let night = day_secs * (24.0 - longest_day_h) / 24.0;
        let pace = Pace::new(Speed::X32.tick_interval());
        let residency = pace.flight + pace.stay + pace.flight;
        assert!(
            residency * 2.0 < night,
            "a {residency}s visit does not comfortably fit the {night}s shortest night"
        );
    }

    #[test]
    fn a_repaint_gap_does_not_teleport_the_bees() {
        let mut f = Flights::default();
        // Open on an empty patch, then send one bee in and let it get a little
        // way down.
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(1.0, 9)]);
        let arrived = f.visits[&9].arrive_at.expect("a flight is under way");
        // Now the scene misses five seconds of frames — an occluded window,
        // another view, one very slow frame. It is the same patch and the same
        // bee, so the visit carries forward and the bee resumes its glide where
        // the clock has got to, rather than being re-seated on a flower.
        update(&mut f, 5.1, &[9], &[]);
        assert_eq!(
            f.visits[&9].arrive_at,
            Some(arrived),
            "the gap restarted the scene and seated the bee"
        );
        assert_eq!(f.visits.len(), 1);
    }

    #[test]
    fn a_gap_longer_than_a_whole_visit_does_re_seat() {
        let pace = Pace::default();
        let residency = (2.0 * pace.flight + pace.stay) as f64;
        let mut f = Flights::default();
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(1.0, 9)]);
        assert!(f.visits[&9].arrive_at.is_some());
        // Past a whole residency the carried state is not stale by a little,
        // it is meaningless: the bee has had time to arrive, work and leave
        // again unseen. So the patch is seated afresh instead.
        update(&mut f, 0.1 + residency + 1.0, &[9], &[]);
        assert_eq!(
            f.visits[&9].arrive_at, None,
            "a visit older than any possible visit was carried forward"
        );
    }

    #[test]
    fn switching_tile_still_seats_the_new_patch() {
        let mut f = Flights::default();
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(1.0, 9)]);
        assert!(f.visits[&9].arrive_at.is_some());
        // The player picks a different tile. Nothing carried over means
        // anything: the bees working the new patch are already on it.
        let other = (TILE.0 + 1, TILE.1);
        f.update(other, 0.2, &[4, 5], &[], &HashMap::new(), Pace::default());
        assert!(!f.visits.contains_key(&9), "the old patch's bee came along");
        assert!(
            f.visits.values().all(|v| v.arrive_at.is_none()),
            "the new patch's residents were flown in rather than seated"
        );
    }

    /// A bee enters and leaves the scene like a flying animal, not like a
    /// bullet.
    ///
    /// The owner reported foragers that "enter and leave like rockets", and at
    /// 1x, which no pacing change had touched. Measuring told us which of the
    /// two possible complaints it was. A glide covers 180–440 px of an 800x500
    /// scene in its six seconds — 30–74 px/s on average, and at its very
    /// fastest 9–31 of the bee's own body lengths a second, against a real
    /// honeybee's ≈ 500 (6.5 m/s against a 13 mm body). Nothing here is too
    /// fast; [`FLIGHT_TICKS`] is already far slower than life on purpose.
    ///
    /// What was wrong was the shape of the velocity. The cruise was eased only
    /// at its far end, by `1 - (1 - u)²`, whose rate is *greatest at zero*, so
    /// the bee was at or near the peak speed of its whole glide at the instant
    /// it crossed into frame — and a departure is the flight reversed, so it
    /// left at that peak too. It appeared at 64–103 px/s and vanished the same
    /// way. That is what reads as a rocket.
    ///
    /// So this asserts the profile, not the speed: both ends of the flight
    /// start from rest, the fastest moment is out in the middle where the bee
    /// is crossing open sky, and the peak stays inside a sane multiple of the
    /// animal's own size in case anyone shortens the flight later.
    #[test]
    fn a_bee_eases_into_the_scene_rather_than_shooting_into_it() {
        let (rect, horizon) = measure_rect();
        let air = Air::new(0.9, 0.4, 0.8);
        let (_, anchors) = plant(Species::Ivy, 0.7, true, false, 11);
        let stage = Stage::new(rect, horizon, &anchors, 3.0, air);
        let flight = Pace::default().flight;
        for seed in [1u64, 7, 23, 99] {
            let spot = stage.wander(seed, &HONEYBEE_GAIT);
            let sky = stage.sky_pt(seed);
            let n = 4000;
            let dt = 1.0 / n as f32;
            // Speed in px/s, and in the bee's own body lengths per second,
            // over the step starting at `t`. A bee is drawn about `2 * REACH`
            // long at scale `s`.
            let step = |t: f32| {
                let (a, sa) = stage.approach(sky, spot, t, seed);
                let (b, _) = stage.approach(sky, spot, t + dt, seed);
                let px = (b - a).length() / (dt * flight);
                (px, px / (2.0 * crate::gui::bee::REACH * sa))
            };
            let (mut peak, mut peak_bl, mut at_peak) = (0.0f32, 0.0f32, 0.0f32);
            for i in 0..n {
                let t = i as f32 * dt;
                let (px, bl) = step(t);
                if px > peak {
                    peak = px;
                    at_peak = t;
                    peak_bl = bl;
                }
            }
            // Entering: from rest, not at speed. The old easing left this at
            // 87–218 px/s, which was the peak of the whole glide.
            let enter = step(0.0).0;
            assert!(
                enter < 0.1 * peak,
                "seed {seed} enters at {enter:.0} px/s against a peak of {peak:.0}"
            );
            // Leaving is this flight played backwards, so the far end has to
            // come to rest as well.
            let leave = step(1.0 - dt).0;
            assert!(
                leave < 0.1 * peak,
                "seed {seed} leaves at {leave:.0} px/s against a peak of {peak:.0}"
            );
            // And the fastest moment belongs out in the open sky, not at the
            // edge of the frame where the bee appears.
            assert!(
                (0.15..0.85).contains(&at_peak),
                "seed {seed} is fastest at t={at_peak:.2}, at the edge of its flight"
            );
            // A guard on the speed itself, so shortening the flight cannot
            // quietly turn the glide back into a streak. Measured peak is 31.
            assert!(
                peak_bl < 60.0,
                "seed {seed} peaks at {peak_bl:.0} body-lengths a second"
            );
        }
    }

    /// The sun and the moon slide across the sky rather than stepping.
    ///
    /// Their discs are drawn at `air.sun_x` across the frame, which is a
    /// *position* and not only a lighting term. Two quantisations used to show
    /// in it, both measured here on a 1200 px scene over whole game-days at 1x
    /// and 60 fps:
    ///
    /// * [`Air::snapped`] rounds `sun_x` to 1/256 for the cache key, which is a
    ///   **4.69 px** jump about every 4.4 ticks;
    /// * the sim clock advances in whole ticks, which even unrounded is a
    ///   **1.69 px** jump five times a second.
    ///
    /// [`sky_air`] removes both and leaves **0.48 px** — under half a pixel per
    /// frame, and the disc is never seen to move backwards by more than 0.01 px
    /// of float noise.
    ///
    /// This is deliberately not a claim about colour. The stepping is right for
    /// colour and [`super::air::AIR_STEPS`] has its own measurement saying so, which
    /// `stepping_the_light_moves_no_colour_far` guards; the claim here is only
    /// about geometry, where the same step was never acceptable.
    #[test]
    fn the_sun_and_moon_slide_rather_than_step() {
        const W: f32 = 1200.0;
        /// The sun's disc is drawn above this elevation, the moon below its own.
        const SUN_UP: f32 = -0.04;
        const MOON_UP: f32 = 0.0186;
        // One day a season, since how fast the sun crosses depends on the
        // length of the day.
        for day in [0u64, 12, 24, 36] {
            let mut prev: Option<(f32, f32)> = None;
            // Twelve render frames to a tick is 1x at 60 fps.
            for i in 0..TICKS_PER_DAY * 12 {
                let clock = Clock {
                    tick: day * TICKS_PER_DAY + i / 12,
                };
                let air = sky_air(&clock, (i % 12) as f32 / 12.0);
                // The moon rides the mirror of the sun's arc.
                let (sun, moon) = (W * air.sun_x, W * (1.0 - air.sun_x));
                if let Some((ps, pm)) = prev {
                    for (what, d, up) in [
                        ("sun", sun - ps, air.elev > SUN_UP),
                        ("moon", moon - pm, air.elev < MOON_UP),
                    ] {
                        if !up {
                            continue;
                        }
                        assert!(
                            d < 1.0,
                            "day {day}: the {what} jumps {d:.2} px in one frame"
                        );
                        assert!(d > -0.1, "day {day}: the {what} slides {d:.2} px backwards");
                    }
                }
                prev = Some((sun, moon));
            }
        }
    }

    #[test]
    fn the_cap_is_decided_once_per_visit() {
        let mut f = Flights::default();
        let many: Vec<u64> = (0..MAX_SHOWN as u64 + 5).collect();
        update(&mut f, 0.0, &many, &[]);
        assert_eq!(f.visits.values().filter(|v| v.shown).count(), MAX_SHOWN);
        let hidden: Vec<u64> = f
            .visits
            .iter()
            .filter(|(_, v)| !v.shown)
            .map(|(s, _)| *s)
            .collect();
        // One shown bee leaves; the hidden ones stay hidden rather than popping in.
        let shown_one = *f.visits.iter().find(|(_, v)| v.shown).unwrap().0;
        let rest: Vec<u64> = many.iter().copied().filter(|&s| s != shown_one).collect();
        update(&mut f, 0.1, &rest, &[]);
        assert!(hidden.iter().all(|s| !f.visits[s].shown));
    }

    /// Every bee on screen is a bee the simulation is actually tracking.
    ///
    /// `hive.bees` holds each bee in the colony individually, so the foragers
    /// handed to `update` are the whole truth about who is on this patch — not
    /// a sample to be scaled up. The scene used to draw two to eight bees per
    /// forager on the mistaken belief that it was seeing a sample, which put
    /// roughly five times too many bees on the flowers.
    #[test]
    fn one_bee_is_shown_for_each_forager_on_the_patch() {
        let mut f = Flights::default();
        let foragers: Vec<u64> = (0..7).collect();
        update(&mut f, 0.0, &foragers, &[]);
        assert_eq!(f.visits.len(), foragers.len());
        assert_eq!(
            f.visits.values().filter(|v| v.shown).count(),
            foragers.len(),
            "a patch worked by {} foragers must show {} bees",
            foragers.len(),
            foragers.len()
        );
        for seed in &foragers {
            assert!(f.visits.contains_key(seed), "forager {seed} is not shown");
        }
    }

    /// The mean of `measure` over a spread of seeds, so a claim about a
    /// species' shape is a claim about the species and not about one lucky
    /// arrangement of its canes. The seeds are fixed, so this is repeatable.
    fn over_seeds(sp: Species, measure: impl Fn(&Silhouette) -> f32) -> f32 {
        let n = 8u32;
        let total: f32 = (0..n)
            .map(|seed| {
                measure(&Silhouette::of(
                    &plant(sp, 1.0, false, false, seed * 97 + 3).0,
                ))
            })
            .sum();
        total / n as f32
    }

    /// A bush is the size its species is.
    ///
    /// The yard had exactly this bug and it is worth not repeating here: a
    /// hive's size was divided by the tallest stack in the apiary, so adding a
    /// super shrank every hive. A plant's size must come from the plant and
    /// from where it stands, and from nothing else.
    ///
    /// So: stand each species on the ground plane at [`BUSH_BASE_U`], ask the
    /// law how many pixels a metre is worth there, and measure what was
    /// actually drawn. Each species must land inside the stated band, and a
    /// clearly taller species must draw clearly taller.
    #[test]
    fn a_bush_is_the_size_its_species_is() {
        let (rect, horizon) = measure_rect();
        let base_y = horizon + (rect.bottom() - horizon) * BUSH_BASE_U;
        let ppm = px_per_metre(base_y, horizon);
        assert!(ppm > 0.0, "the measuring frame put the bush on the horizon");

        let mut drawn: Vec<(Species, f32, f32)> = Vec::new();
        for sp in BUSHES {
            let height = over_seeds(sp, Silhouette::height_px);
            let nominal = bush_form(sp).height_m * ppm;
            let ratio = height / nominal;
            assert!(
                (1.0..=1.35).contains(&ratio),
                "{sp:?}: drew {height:.0} px where its {:.1} m is worth {nominal:.0} px — \
                 {ratio:.2}x, outside the band the plant's size is allowed to exceed its stem by",
                bush_form(sp).height_m,
            );
            drawn.push((sp, bush_form(sp).height_m, height));
        }

        for (short, short_m, short_px) in &drawn {
            for (tall, tall_m, tall_px) in &drawn {
                // Only pairs far enough apart that the comparison is about the
                // species rather than about foliage noise.
                if tall_m - short_m < 0.8 {
                    continue;
                }
                assert!(
                    tall_px > short_px,
                    "{tall:?} is {tall_m:.1} m and {short:?} is {short_m:.1} m, \
                     but {tall:?} drew {tall_px:.0} px and {short:?} drew {short_px:.0} px",
                );
            }
        }
    }

    /// No blossom may hang in mid-air on a bush either.
    ///
    /// `no_blossom_floats_off_the_foliage` holds this for the tree. It mattered
    /// far more once the bushes stopped being solid mounds: the old bush got
    /// away with scattering blossom over its *nominal* ellipse only because the
    /// mound was dense enough that "inside the ellipse" and "on a leaf" nearly
    /// coincided. A bramble drawn as a tangle is mostly holes, so that stops
    /// being true, and a flower — with a bee standing on it — hangs on nothing.
    ///
    /// The plant is a pure function of its seed, so drawing it bare gives
    /// exactly the foliage the blooming one hangs its flowers on.
    #[test]
    fn no_blossom_floats_off_a_bush() {
        for sp in BUSHES {
            for seed in [3u32, 71, 404] {
                let solid = solid_of(&plant(sp, 1.0, false, false, seed).0);
                let anchors = plant(sp, 1.0, true, false, seed).1;
                assert!(
                    !anchors.is_empty(),
                    "{sp:?} seed {seed}: drew no blossom to stand on"
                );
                let floating: Vec<Pos2> = anchors
                    .iter()
                    .map(|a| a.pos)
                    .filter(|p| !on_solid(&solid, *p))
                    .collect();
                assert!(
                    floating.is_empty(),
                    "{sp:?} seed {seed}: {} of {} blossoms hang off the foliage, e.g. {:?}",
                    floating.len(),
                    anchors.len(),
                    floating[0],
                );
            }
        }
    }

    /// Only the two species with a conspicuous fleshy fruit bear one.
    ///
    /// The old drawing put one hard-coded bramble-purple sphere, catchlight and
    /// all, on blackberry, ivy, gorse, tea-tree and bursaria alike. Gorse bears
    /// a hairy pod, tea-tree a hard woody capsule and bursaria a dry papery
    /// one. Putting a berry on the three of them is the single largest reason
    /// five different plants all read as blackberries.
    #[test]
    fn only_a_blackberry_and_an_ivy_bear_fruit() {
        for sp in Species::ALL {
            let bears = fruit_of(sp).is_some();
            let should = matches!(sp, Species::Blackberry | Species::Ivy);
            assert_eq!(
                bears, should,
                "{sp:?} bears fruit = {bears}, but should be {should}"
            );
        }

        // And the two that do bear one must not bear the *same* one, or the
        // owner's "the blackberries look largely similar to the ivy" survives
        // the split intact.
        let bramble = fruit_of(Species::Blackberry).expect("the bramble bears fruit");
        let ivy = fruit_of(Species::Ivy).expect("ivy bears fruit");
        assert_ne!(
            bramble.colour, ivy.colour,
            "the bramble and the ivy ripen to the same colour"
        );
        assert!(
            bramble.gloss && !ivy.gloss,
            "a bramble drupelet is wet and an ivy berry is matte; \
             got bramble gloss={} ivy gloss={}",
            bramble.gloss,
            ivy.gloss,
        );
    }

    /// Fruit follows flowering instead of accompanying it.
    ///
    /// The old bush fruited whenever it bloomed, at a fixed one position in
    /// four, in every month the patch was in flower. The fix slides the fruit
    /// season down the calendar by [`Fruit::lag`] from the species' own bloom
    /// window, so the two seasons are mostly disjoint.
    ///
    /// Mostly, not entirely: a bramble really does carry its last flowers
    /// beside its first ripe fruit, and the half-month where blackberry's
    /// windows touch is that, not a leak. What must not happen is the two
    /// seasons coinciding — so the overlap is bounded, and each season must
    /// have a long stretch that is only itself.
    #[test]
    fn fruit_follows_flower_instead_of_accompanying_it() {
        for sp in Species::ALL {
            if fruit_of(sp).is_none() {
                continue;
            }
            let step = 0.01;
            let (mut flower_only, mut fruit_only, mut both) = (0.0f32, 0.0f32, 0.0f32);
            for i in 0..(12.0 / step) as u32 {
                let t = i as f32 * step;
                match (sp.bloom_at(t) >= 0.5, fruiting_now(sp, t)) {
                    (true, true) => both += step,
                    (true, false) => flower_only += step,
                    (false, true) => fruit_only += step,
                    (false, false) => {}
                }
            }
            let fruiting = both + fruit_only;
            assert!(fruiting > 0.0, "{sp:?} bears fruit but never carries any");
            assert!(
                both / fruiting <= 0.3,
                "{sp:?}: {:.1} of its {:.1} months in fruit are also in flower \
                 ({:.0}%), which is the old fruit-whenever-it-blooms behaviour",
                both,
                fruiting,
                100.0 * both / fruiting,
            );
            assert!(
                fruit_only >= 1.0 && flower_only >= 1.0,
                "{sp:?}: only {fruit_only:.1} months of fruit without flower and \
                 {flower_only:.1} of flower without fruit; the seasons must be \
                 separable to the eye",
            );
        }
    }

    /// Gorse stays a dense mound; a bramble and an ivy do not.
    ///
    /// Porosity is sky *inside* the plant, so it is the number that says "you
    /// can see through it". The owner's complaint was that the brambles look
    /// "way too blobby", and a blob is a silhouette you cannot see through.
    ///
    /// Gorse is the deliberate exception and must not be swept up by the fix:
    /// it genuinely is a dense spiny mound, and a see-through gorse would be
    /// as wrong as a solid bramble.
    #[test]
    fn gorse_is_a_dense_mound_and_a_bramble_is_not() {
        let gorse = over_seeds(Species::Gorse, Silhouette::porosity);
        assert!(
            gorse <= 0.08,
            "gorse is a dense spiny mound, but its silhouette is {gorse:.3} holes"
        );
        for sp in [Species::Blackberry, Species::Ivy] {
            let open = over_seeds(sp, Silhouette::porosity);
            assert!(
                open >= 0.12,
                "{sp:?} reads as a blob: only {open:.3} of its silhouette is sky, \
                 against gorse's {gorse:.3}"
            );
        }
    }

    /// A bramble and an ivy do not read alike.
    ///
    /// This is the owner's complaint in their own words — "the blackberries
    /// look largely similar to the ivy" — and it is the one that survived two
    /// earlier attempts, so it gets measured rather than asserted by eye.
    /// `GrowthForm::Bush` covers both, and before this work the two were drawn
    /// by the same code with the same berry and differed only in the colour of
    /// their flowers.
    ///
    /// They are separated three ways, and all three are checked: ivy climbs and
    /// so stands far taller; its flower head is an umbel, not a puff of petals;
    /// and its fruit is a different thing from a drupelet.
    #[test]
    fn a_bramble_and_an_ivy_do_not_read_alike() {
        let bramble = over_seeds(Species::Blackberry, Silhouette::height_px);
        let ivy = over_seeds(Species::Ivy, Silhouette::height_px);
        assert!(
            ivy >= bramble * 1.2,
            "ivy climbs and a bramble mounds, but ivy drew {ivy:.0} px \
             against the bramble's {bramble:.0} px"
        );

        use crate::gui::flower::bloom_of;
        assert_eq!(
            bloom_of(Species::Ivy),
            Bloom::Umbel,
            "ivy's head is an umbel, and it is the feature that names the plant"
        );
        assert_ne!(
            bloom_of(Species::Blackberry),
            bloom_of(Species::Ivy),
            "the bramble and the ivy flower in the same shape"
        );
    }

    /// The dead wood the scene's ivy is drawn over, for the seed `plant`
    /// draws with. Built from the same two functions the drawing uses, so a
    /// test cannot quietly describe a different arrangement.
    fn ivy_wood(seed: u32) -> Vec<Support> {
        let (rect, horizon) = measure_rect();
        let base_y = horizon + (rect.bottom() - horizon) * BUSH_BASE_U;
        ivy_supports(
            bush_centre(rect, seed),
            base_y,
            horizon,
            rect.top(),
            &bush_form(Species::Ivy),
            seed,
        )
    }

    /// Ivy grows over a corner of dead wood, not up one post.
    ///
    /// This is the owner's complaint in their own words — make the ivy scene
    /// "have some ivy climbing up dead logs etc. not just a bush". The old
    /// drawing had exactly one support, a stump, and so the plant stood alone
    /// on bare ground and read as a shrub with a prop.
    ///
    /// Three things are held: there is a fallen log, lying down rather than
    /// standing up; there are several pieces at several depths; and the wood
    /// as *drawn* does not all stand on one ground line, which is what
    /// `foot_spread` measures. A single stump scores nothing on the last of
    /// those, however big it is.
    #[test]
    fn ivy_grows_over_a_scatter_of_dead_wood() {
        for seed in [3u32, 71, 404] {
            let wood = ivy_wood(seed);
            assert!(
                wood.len() >= 4,
                "seed {seed}: the ivy has only {} thing(s) to grow over",
                wood.len()
            );

            let log = wood
                .iter()
                .find(|s| s.kind == Wood::Log)
                .unwrap_or_else(|| panic!("seed {seed}: no fallen log for the ivy to run along"));
            let run = log.axis(1.0) - log.axis(0.0);
            assert!(
                run.x.abs() > run.y.abs() * 3.0,
                "seed {seed}: the log runs ({:.0}, {:.0}) px, which is standing up, not lying down",
                run.x,
                run.y,
            );
            assert!(
                log.long_px > log.girth_px * 4.0,
                "seed {seed}: the log is {:.0} px long and {:.0} px thick, which is a block",
                log.long_px,
                log.girth_px,
            );

            // Several depths, and further back genuinely drawn smaller — the
            // ground-plane law doing the perspective rather than the eye.
            let mut depths: Vec<f32> = wood.iter().map(|s| s.depth).collect();
            depths.sort_by(f32::total_cmp);
            let distinct = 1 + depths.windows(2).filter(|w| w[1] - w[0] > 0.05).count();
            assert!(
                distinct >= 4,
                "seed {seed}: the wood stands at only {distinct} distinct depths — {depths:?}"
            );
            let posts: Vec<&Support> = wood.iter().filter(|s| s.kind == Wood::Post).collect();
            assert!(posts.len() >= 3, "seed {seed}: that is not a fence line");
            for w in posts.windows(2) {
                assert!(
                    w[1].depth > w[0].depth && w[1].long_px < w[0].long_px * 0.95,
                    "seed {seed}: a post {:.2} back drew {:.0} px where one {:.2} back drew                      {:.0} px; the fence does not recede",
                    w[1].depth,
                    w[1].long_px,
                    w[0].depth,
                    w[0].long_px,
                );
            }

            // Depth is only perspective if the pieces stand on different
            // ground lines. Sizes alone taken from the law would let every
            // foot sit on one line, which reads as a row of props cut to
            // different heights rather than as wood at different distances.
            let feet: Vec<f32> = wood.iter().map(Support::ground_y).collect();
            let lo = feet.iter().copied().fold(f32::MAX, f32::min);
            let hi = feet.iter().copied().fold(f32::MIN, f32::max);
            let (rect, horizon) = measure_rect();
            let band = (rect.bottom() - horizon) * BUSH_BASE_U;
            assert!(
                hi - lo >= band * 0.15,
                "seed {seed}: every piece of wood stands within {:.0} px of the same ground \
                 line, across a {band:.0} px band",
                hi - lo,
            );

            // And it is all actually drawn, where the data says it is, as a
            // corner of a scrubby paddock rather than as one post.
            let tris = solid_of(&plant_passes(Species::Ivy, seed, &["support"]));
            for s in &wood {
                assert!(
                    on_solid(&tris, s.axis(0.5)),
                    "seed {seed}: nothing is drawn halfway up the {:?} at {:?}",
                    s.kind,
                    s.axis(0.5),
                );
            }
            let sil = Silhouette::of_tris(&tris);
            let squat = sil.width_px() / sil.height_px().max(1.0);
            assert!(
                squat >= 1.5,
                "seed {seed}: the wood draws {:.0} px wide by {:.0} px tall ({squat:.2}), \
                 which is the shape of one standing post",
                sil.width_px(),
                sil.height_px(),
            );
        }
    }

    /// The ivy is *on* the wood.
    ///
    /// A bush drawn beside a log is still a bush. What makes the scene read as
    /// ivy is that the stems trace the support's own surface and the leaves
    /// hang over its edges and break its silhouette — so this tessellates the
    /// wood by itself, the stems and the leaves by themselves, and asks where
    /// the second two land.
    ///
    /// The leaves are held from *both* sides. Too few on the wood and the
    /// foliage is a mound standing next to a prop; too many and the ivy is
    /// painted inside the log's outline like a decal, with nothing overhanging
    /// and no broken edge at all.
    #[test]
    fn ivy_clothes_the_wood_it_climbs() {
        for seed in [3u32, 71, 404] {
            let wood = solid_of(&plant_passes(Species::Ivy, seed, &["support"]));
            assert!(!wood.is_empty(), "seed {seed}: no wood was drawn");
            let canes = solid_of(&plant_passes(Species::Ivy, seed, &["canes"]));
            let leaves = solid_of(&plant_passes(Species::Ivy, seed, &["leaves"]));

            let on_stem = frac_on(&canes, &wood);
            assert!(
                on_stem >= 0.75,
                "seed {seed}: only {on_stem:.3} of the ivy's stems lie on the wood,                  so they are not climbing anything"
            );
            let on_leaf = frac_on(&leaves, &wood);
            assert!(
                (0.35..=0.85).contains(&on_leaf),
                "seed {seed}: {on_leaf:.3} of the ivy's leaf is over the wood — outside the                  band where the foliage both clothes the wood and overhangs its edges"
            );
        }
    }

    /// Nothing flowers that has not climbed into the light.
    ///
    /// *Hedera helix* flowers only in its adult form, which it puts out once it
    /// has climbed up out of the shade (see [`IVY_LIGHT_M`]). Now that the ivy
    /// runs over four kinds of dead wood, that rule has to be enforced per
    /// piece rather than by there being only one top: a log on the ground and a
    /// waist-high fence post are juvenile ivy and bear nothing, however much of
    /// them is covered.
    ///
    /// So: the log and the posts must not count as in the light, at least two
    /// pieces must, and every blossom the bees are given must stand a full
    /// [`IVY_LIGHT_M`] above the foot of the nearest crowned support — in that
    /// support's own pixels-per-metre, because the far ones are smaller.
    #[test]
    fn only_ivy_that_has_climbed_into_the_light_flowers() {
        for seed in [3u32, 71, 404] {
            let wood = ivy_wood(seed);
            for s in &wood {
                let lit = s.in_the_light();
                let should = matches!(s.kind, Wood::Stump | Wood::Snag);
                assert_eq!(
                    lit, should,
                    "seed {seed}: {:?} reaches {:.2} m and in_the_light() = {lit}",
                    s.kind, s.reach_m,
                );
            }
            let crowned: Vec<&Support> = wood.iter().filter(|s| s.in_the_light()).collect();
            assert!(
                crowned.len() >= 2,
                "seed {seed}: only {} piece(s) of wood reach the light, so the patch has                  one flowering crown and the scene is a specimen again",
                crowned.len(),
            );

            let anchors = plant(Species::Ivy, 1.0, true, false, seed).1;
            assert!(!anchors.is_empty(), "seed {seed}: the ivy drew no blossom");
            for a in &anchors {
                let s = crowned
                    .iter()
                    .min_by(|p, q| {
                        (p.foot.x - a.pos.x)
                            .abs()
                            .total_cmp(&(q.foot.x - a.pos.x).abs())
                    })
                    .expect("there is at least one crowned support");
                let up = (s.foot.y - a.pos.y) / s.pxm;
                assert!(
                    up >= IVY_LIGHT_M,
                    "seed {seed}: a blossom sits {up:.2} m up the nearest {:?}, below the                      {IVY_LIGHT_M:.1} m an ivy has to climb before it flowers",
                    s.kind,
                );
            }
        }
    }

    // ---- The town scene: a cottage with a flowering garden ----

    /// Draw a town hex's scene — the cottage and its beds — the way
    /// [`build_scene`] does for a `Terrain::Town` tile.
    fn garden(
        patch: Option<&FlowerPatch>,
        blooming: bool,
        seed: u32,
    ) -> (Vec<egui::Shape>, Vec<Perch>) {
        let (rect, horizon) = measure_rect();
        let air = Air::new(1.0, 0.5, 0.9);
        let mut anchors = Vec::new();
        let shapes = frame_at(MEASURE, |pt| {
            anchors = draw_scene(
                pt,
                rect,
                horizon,
                patch,
                blooming,
                false,
                Some(Terrain::Town),
                seed,
                &air,
            );
        });
        (shapes, anchors)
    }

    /// [`garden`] with only some of its passes drawn, so one part of the
    /// scene can be measured without the rest of it in the way.
    fn garden_passes(seed: u32, passes: &[&'static str]) -> Vec<egui::Shape> {
        let _guard = super::only_passes(passes);
        let p = patch_of(Species::WhiteClover, 0.6);
        garden(Some(&p), true, seed).0
    }

    /// The axis-aligned box the drawn triangles cover.
    fn bbox(tris: &[[Pos2; 3]]) -> Rect {
        let mut r = Rect::NOTHING;
        for t in tris {
            for p in t {
                r.extend_with(*p);
            }
        }
        r
    }

    /// Every drawn triangle's colour, as the player sees it. The sibling of
    /// [`triangles`], which keeps the geometry and throws the colour away;
    /// what reads as "several kinds of flower" is a claim about colour, so it
    /// needs the other half.
    fn triangle_colors(shapes: &[egui::Shape]) -> Vec<(u8, u8, u8)> {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, MEASURE)),
                ..Default::default()
            },
            |_| {},
        );
        let clipped: Vec<egui::epaint::ClippedShape> = shapes
            .iter()
            .map(|s| egui::epaint::ClippedShape {
                clip_rect: Rect::EVERYTHING,
                shape: s.clone(),
            })
            .collect();
        let mut out = Vec::new();
        for prim in ctx.tessellate(clipped, 1.0) {
            if let egui::epaint::Primitive::Mesh(m) = prim.primitive {
                for idx in m.indices.as_chunks::<3>().0 {
                    let v = [
                        m.vertices[idx[0] as usize],
                        m.vertices[idx[1] as usize],
                        m.vertices[idx[2] as usize],
                    ];
                    if v.iter().map(|v| v.color.a() as u32).max().unwrap_or(0) < 200 {
                        continue;
                    }
                    // The brightest vertex of the triangle: the feathered rim
                    // of an anti-aliased fill is darker than the fill itself,
                    // and it is the fill that carries the flower's colour.
                    let c = v
                        .iter()
                        .max_by_key(|v| {
                            v.color.r() as u32 + v.color.g() as u32 + v.color.b() as u32
                        })
                        .unwrap()
                        .color;
                    out.push((c.r(), c.g(), c.b()));
                }
            }
        }
        out
    }

    /// The owner cannot see the screen, so "several different kinds of
    /// flower" has to mean something measurable. It means this: the five
    /// standing kinds are spaced by the project's own colour bar — ΔE2000 ≥ 10
    /// normally and ≥ 6 under red-green colour blindness (G14) — so a garden
    /// does not read as one pink blob to anybody.
    #[test]
    fn garden_flowers_read_apart_from_each_other() {
        use crate::cielab::{Cvd, delta_e, delta_e_cvd};
        let rgb = |c: Color32| (c.r(), c.g(), c.b());
        for (i, a) in GARDEN_FLOWERS.iter().enumerate() {
            for b in &GARDEN_FLOWERS[i + 1..] {
                let (x, y) = (rgb(a.color), rgb(b.color));
                let d = delta_e(x, y);
                println!(
                    "{:>10} vs {:<10} dE00 {d:5.1}  protan {:5.1}  deutan {:5.1}  tritan {:5.1}",
                    a.name,
                    b.name,
                    delta_e_cvd(x, y, Cvd::Protanopia),
                    delta_e_cvd(x, y, Cvd::Deuteranopia),
                    delta_e_cvd(x, y, Cvd::Tritanopia),
                );
                assert!(d >= 10.0, "{} vs {} only dE00 {d:.1} apart", a.name, b.name);
                for cvd in [Cvd::Protanopia, Cvd::Deuteranopia, Cvd::Tritanopia] {
                    let d = delta_e_cvd(x, y, cvd);
                    assert!(
                        d >= 6.0,
                        "{} vs {} only dE00 {d:.1} apart as {cvd:?}",
                        a.name,
                        b.name,
                    );
                }
            }
        }
        // And apart from what they are seen against. The town ground used to
        // be the map's grey (202, 200, 206); it is now a mown lawn at
        // (104, 148, 88), and a white daisy or a pale petal that stood out
        // against grey can disappear against green. Measured against both the
        // lawn and the beds' own foliage, since a flower head sits on a stem
        // drawn in the latter.
        for ground in [
            ground_material(Terrain::Town),
            Color32::from_rgb(72, 116, 62),
        ] {
            let g = rgb(ground);
            for f in &GARDEN_FLOWERS {
                let d = delta_e(rgb(f.color), g);
                println!("{:>10} vs ground {g:?}  dE00 {d:5.1}", f.name);
                assert!(
                    d >= 20.0,
                    "{} is only dE00 {d:.1} from the ground it stands on",
                    f.name,
                );
            }
        }
    }

    /// And that the separation survives being *drawn*: a palette that is
    /// spaced in the table and then washed together by the light and the haze
    /// has bought nothing. Every kind must still claim its own drawn colour
    /// in the finished picture.
    #[test]
    fn a_blooming_garden_draws_every_kind_of_flower() {
        use crate::cielab::delta_e;
        let air = Air::new(1.0, 0.5, 0.9);
        // What each kind's petals come out as once the light has had them.
        let refs: Vec<(u8, u8, u8)> = GARDEN_FLOWERS
            .iter()
            .map(|f| {
                let c = air.lit(f.color, 0.8);
                (c.r(), c.g(), c.b())
            })
            .collect();
        let shapes = garden_passes(7, &["beds"]);
        let mut won = [0usize; GARDEN_FLOWERS.len()];
        for c in triangle_colors(&shapes) {
            let (best, d) = refs
                .iter()
                .enumerate()
                .map(|(i, r)| (i, delta_e(c, *r)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            // Foliage and stems are nobody's flower; only count a triangle
            // for a kind it is actually close to.
            if d < 20.0 {
                won[best] += 1;
            }
        }
        for (f, n) in GARDEN_FLOWERS.iter().zip(won) {
            println!("{:>10}: {n} drawn triangles nearest it", f.name);
        }
        for (f, n) in GARDEN_FLOWERS.iter().zip(won) {
            assert!(
                n >= 10,
                "only {n} drawn triangles read as {}, so the garden is missing a kind \
                 of flower: {won:?}",
                f.name,
            );
        }
    }

    /// The cottage is the size it claims to be. Measured against
    /// [`px_per_metre`] at the depth it stands, not against a pixel count: the
    /// scene is built from a rect it is handed, so a pixel assertion would
    /// mean nothing on another panel.
    #[test]
    fn the_cottage_is_the_size_it_says_it_is() {
        let (rect, horizon) = measure_rect();
        let band = rect.bottom() - horizon;
        let base = horizon + band * COTTAGE_BAND;
        let ppm = px_per_metre(base, horizon);
        let tris = triangles(&garden_passes(3, &["cottage"]));
        assert!(!tris.is_empty(), "the cottage drew nothing at all");
        let b = bbox(&tris);
        // The roof overhangs the walls by 35 cm either side, and the chimney
        // stands 50 cm above the ridge.
        let want_w = (COTTAGE_W_M + 0.70) * ppm;
        let want_h = (COTTAGE_RIDGE_M + 0.50) * ppm;
        println!(
            "cottage: {:.1} x {:.1} px at {ppm:.2} px/m — {:.2} m wide, {:.2} m to the \
             chimney top",
            b.width(),
            b.height(),
            b.width() / ppm,
            b.height() / ppm,
        );
        assert!(
            (b.width() - want_w).abs() <= 2.0,
            "the cottage is {:.1} px wide where {COTTAGE_W_M} m at {ppm:.2} px/m is \
             {want_w:.1} px",
            b.width(),
        );
        assert!(
            (b.height() - want_h).abs() <= 2.0,
            "the cottage stands {:.1} px where {COTTAGE_RIDGE_M} m at {ppm:.2} px/m is \
             {want_h:.1} px",
            b.height(),
        );
        assert!(
            b.top() < horizon,
            "the cottage's roof tops out at y {:.1}, below the horizon at {horizon:.1}, \
             so it does not stand against the sky",
            b.top(),
        );
        assert!(
            (b.bottom() - base).abs() <= 1.0,
            "the cottage is off the ground"
        );
    }

    /// A town hex draws a cottage; open grass does not. Without this the town
    /// scene could quietly fall back to the meadow it used to be and nothing
    /// would say so.
    #[test]
    fn a_town_hex_draws_a_cottage_and_a_meadow_does_not() {
        let (rect, horizon) = measure_rect();
        let p = patch_of(Species::WhiteClover, 0.6);
        let (town, _) = garden(Some(&p), true, 11);
        // Above the horizon there is nothing but sky in a meadow scene; on a
        // clover town hex the only thing standing up against it is the house.
        let sky = |shapes: &[egui::Shape]| {
            triangles(shapes)
                .into_iter()
                .filter(|t| t.iter().all(|p| p.y < horizon && rect.contains(*p)))
                .map(|t| {
                    ((t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[2].x - t[0].x) * (t[1].y - t[0].y))
                        .abs()
                        * 0.5
                })
                .sum::<f32>()
        };
        let (meadow, _) = {
            let air = Air::new(1.0, 0.5, 0.9);
            let mut a = Vec::new();
            let shapes = frame_at(MEASURE, |pt| {
                a = draw_scene(
                    pt,
                    rect,
                    horizon,
                    Some(&p),
                    true,
                    false,
                    Some(Terrain::Grass),
                    11,
                    &air,
                );
            });
            (shapes, a)
        };
        let (t, m) = (sky(&town), sky(&meadow));
        // The gable and the roof of a 5.6 m cottage standing 0.30 of the way
        // down the ground band rise well above the horizon; nothing in a
        // meadow does.
        println!("town hex: {t:.0} px^2 of building above the horizon; grass hex: {m:.0}");
        assert!(
            t > 5_000.0,
            "a town hex puts only {t:.0} px^2 above the horizon, so nothing stands up \
             against the sky and there is no cottage",
        );
        assert_eq!(m, 0.0, "a grass hex should be flat growth, not a building");
    }

    /// The garden is worked by bees when it is in flower and stands bare when
    /// it is not — the same rule every other plant scene follows, and the
    /// thing that stops a June town hex sprouting roses.
    #[test]
    fn an_out_of_season_garden_is_green_and_unworked() {
        let p = patch_of(Species::WhiteClover, 0.6);
        let (_, open) = garden(Some(&p), true, 5);
        let (_, shut) = garden(Some(&p), false, 5);
        println!(
            "town garden: {} perches in season, {} out of it",
            open.len(),
            shut.len()
        );
        assert!(
            open.len() >= 20,
            "a town garden in flower offers only {} blossoms for the bees to work",
            open.len(),
        );
        assert!(
            shut.is_empty(),
            "an out-of-season garden should offer no blossom"
        );
        // The beds themselves are still there, in leaf.
        let bare = triangles(&{
            let _g = super::only_passes(&["beds"]);
            garden(Some(&p), false, 5).0
        });
        assert!(
            !bare.is_empty(),
            "the beds vanish out of season, so a winter town hex is bare dirt",
        );
    }

    /// The tile's own plant joins the beds rather than replacing them, so a
    /// town hex growing clover shows clover *and* the garden.
    ///
    /// Measured by difference rather than in absolute: a garden drawn for a
    /// tulip tile against the same garden drawn for a wattle tile, counting
    /// the drawn triangles that read as tulip pink. Only the tile's own plant
    /// differs between the two, so anything the count gains is the tile's own
    /// plant and nothing else — which an absolute count could not say, since
    /// the standing kinds would claim some of the same colour whatever grew
    /// here.
    #[test]
    fn the_tiles_own_plant_joins_the_garden() {
        use crate::cielab::delta_e;
        let air = Air::new(1.0, 0.5, 0.9);
        let lit = |sp: Species| {
            let (r, g, b) = sp.color();
            let c = air.lit(Color32::from_rgb(r, g, b), 0.8);
            (c.r(), c.g(), c.b())
        };
        let pink = lit(Species::Tulip);
        let count = |sp: Species| {
            let p = patch_of(sp, 0.8);
            let shapes = {
                let _g = super::only_passes(&["beds"]);
                garden(Some(&p), true, 21).0
            };
            triangle_colors(&shapes)
                .into_iter()
                .filter(|c| delta_e(*c, pink) < 12.0)
                .count()
        };
        let (mine, other) = (count(Species::Tulip), count(Species::Wattle));
        println!(
            "drawn triangles reading as tulip pink: {mine} on a tulip tile, {other} on a \
             wattle tile"
        );
        assert!(
            mine > other * 3 + 20,
            "a tulip tile's garden shows {mine} tulip-pink triangles against {other} on a \
             wattle tile, so the tile's own plant is not in the beds",
        );
    }

    /// A town hex carrying a tree crop shows that tree in the garden. The owner
    /// reported "Town · Apple blossom" drawing nothing but garden flowers:
    /// an orchard landmark puts apples on 2,653 town hexes, and the town
    /// scene drew the garden *instead of* them. Now the garden is the setting
    /// and the trees stand in it, and the blossoms the bees are sent to are
    /// the ones on those trees.
    #[test]
    fn a_town_orchard_stands_its_trees_in_the_garden() {
        let (rect, horizon) = measure_rect();
        let apple = patch_of(Species::AppleBlossom, 0.7);
        let clover = patch_of(Species::WhiteClover, 0.7);
        let pass = |p: &FlowerPatch, blooming: bool, passes: &[&'static str]| {
            let _g = super::only_passes(passes);
            garden(Some(p), blooming, 9)
        };

        let (shapes, perches) = pass(&apple, true, &["trees"]);
        let tris = triangles(&shapes);
        assert!(!tris.is_empty(), "a town apple hex draws no tree");
        assert!(
            perches.len() >= 6,
            "the garden's apple trees offer only {} blossoms to the bees",
            perches.len(),
        );
        let crowns = bbox(&tris);
        for p in &perches {
            assert!(
                crowns.expand(1.0).contains(p.pos),
                "a bee is sent to {:?}, outside the trees at {crowns:?}",
                p.pos,
            );
        }
        assert!(
            triangles(&pass(&clover, true, &["trees"]).0).is_empty(),
            "a clover town hex grows a tree it does not have",
        );

        // Sized in metres, as the cottage is: the nearer tree, from its base
        // to the top of its crown, against the 4.6 m a garden apple stands.
        let (f, _) = GARDEN_TREES[1];
        let base = horizon + (rect.bottom() - horizon) * f;
        let ppm = px_per_metre(base, horizon);
        let near = {
            let _g = super::only_passes(&["trees"]);
            let (rect, horizon) = measure_rect();
            let air = Air::new(1.0, 0.5, 0.9);
            frame_at(MEASURE, |pt| {
                let band = rect.bottom() - horizon;
                let (f, fx) = GARDEN_TREES[1];
                let base = horizon + band * f;
                let ppm = px_per_metre(base, horizon);
                draw_one_tree(
                    pt,
                    rect.left() + rect.width() * fx,
                    base,
                    GARDEN_TREE_TRUNK_M * ppm,
                    GARDEN_TREE_CROWN_M * ppm,
                    tree_tint(Some(&apple)),
                    Some(&apple),
                    false,
                    9,
                    &air,
                    0.0,
                    None,
                    &mut Vec::new(),
                );
            })
        };
        let tall_m = bbox(&triangles(&near)).height() / ppm;
        println!("garden apple tree: {tall_m:.2} m tall at {ppm:.1} px/m");
        assert!(
            (3.8..=5.5).contains(&tall_m),
            "a garden apple tree draws {tall_m:.2} m tall, not the 4-5 m one stands",
        );

        // Neither tree stands in front of the house.
        let house = bbox(&triangles(&pass(&apple, true, &["cottage"]).0));
        assert!(
            crowns.left() > house.right(),
            "the trees reach left to {:.0} px, across the cottage that ends at {:.0} px",
            crowns.left(),
            house.right(),
        );

        // Out of season the trees stand in leaf and offer nothing.
        let (bare, none) = pass(&apple, false, &["trees"]);
        assert!(
            !triangles(&bare).is_empty(),
            "a town apple tree vanishes out of season"
        );
        assert!(none.is_empty(), "an apple tree out of bloom offers blossom");
    }

    /// The y-spans a set of triangles paints along the vertical line `x`,
    /// merged and in order down the screen.
    ///
    /// This is how you ask a drawing whether one part of it is actually
    /// resting on another, rather than hanging above it, without being able
    /// to look: run a line down through both and see whether the paint is
    /// continuous or whether the background shows through in between.
    fn painted_spans(tris: &[[Pos2; 3]], x: f32) -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = Vec::new();
        for t in tris {
            // Where the line `x` crosses this triangle, if it does: the
            // interval between the lowest and highest crossings of its edges.
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
                if x < x0 || x > x1 || (b.x - a.x).abs() < 1e-6 {
                    continue;
                }
                let y = a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x);
                lo = lo.min(y);
                hi = hi.max(y);
            }
            if lo <= hi {
                spans.push((lo, hi));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::new();
        for (lo, hi) in spans {
            match merged.last_mut() {
                // A hair of slack: adjacent fills that share an edge can
                // tessellate to coordinates a fraction of a pixel apart, and
                // that is not a hole anybody can see.
                Some(last) if lo <= last.1 + 0.5 => last.1 = last.1.max(hi),
                _ => merged.push((lo, hi)),
            }
        }
        merged
    }

    /// Every drawn triangle with the colour it was drawn in, which neither
    /// [`triangles`] nor [`triangle_colors`] gives on its own: finding a part
    /// of the house by its colour and then asking where it is needs both.
    fn tris_and_colors(shapes: &[egui::Shape]) -> Vec<([Pos2; 3], (u8, u8, u8))> {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, MEASURE)),
                ..Default::default()
            },
            |_| {},
        );
        let clipped: Vec<egui::epaint::ClippedShape> = shapes
            .iter()
            .map(|s| egui::epaint::ClippedShape {
                clip_rect: Rect::EVERYTHING,
                shape: s.clone(),
            })
            .collect();
        let mut out = Vec::new();
        for prim in ctx.tessellate(clipped, 1.0) {
            if let egui::epaint::Primitive::Mesh(m) = prim.primitive {
                for idx in m.indices.as_chunks::<3>().0 {
                    let v = [
                        m.vertices[idx[0] as usize],
                        m.vertices[idx[1] as usize],
                        m.vertices[idx[2] as usize],
                    ];
                    if v.iter().map(|v| v.color.a() as u32).max().unwrap_or(0) < 200 {
                        continue;
                    }
                    let c = v
                        .iter()
                        .max_by_key(|v| {
                            v.color.r() as u32 + v.color.g() as u32 + v.color.b() as u32
                        })
                        .map(|v| (v.color.r(), v.color.g(), v.color.b()))
                        .unwrap_or((0, 0, 0));
                    out.push(([v[0].pos, v[1].pos, v[2].pos], c));
                }
            }
        }
        out
    }

    /// The chimney stands on the roof rather than above it.
    ///
    /// Owner report: "the chimney on the house is also detached/floating".
    /// The chimney is 1.5 m off the ridge and its foot used to be set at a
    /// fixed fraction of the drop from ridge to eave, as if it stood on the
    /// centreline — so on a roof that falls away sideways it stopped short of
    /// the surface and hung there. Nothing we had could catch that, because
    /// every test asked what was drawn and none asked whether the pieces
    /// touched.
    ///
    /// So this one runs a line down through the chimney and asserts the paint
    /// is unbroken from the top of the stack to the ground: if the stack
    /// floats, the sky shows through the gap and the column comes back in two
    /// pieces.
    #[test]
    fn the_chimney_stands_on_the_roof_it_comes_through() {
        let (rect, horizon) = measure_rect();
        let tris = triangles(&garden_passes(5, &["cottage"]));
        let band = rect.bottom() - horizon;
        let base = horizon + band * COTTAGE_BAND;
        let ppm = px_per_metre(base, horizon);
        let cx = cottage_x(rect);
        // Down the stack's centre, and down each of its sides a hair inboard,
        // because a rectangle on a slope meets the roof at three different
        // heights and the lower side is where a gap opens first.
        for (name, x) in [
            ("centre", cx + 1.5 * ppm),
            ("up-slope side", cx + 1.5 * ppm - 0.26 * ppm),
            ("down-slope side", cx + 1.5 * ppm + 0.26 * ppm),
        ] {
            let spans = painted_spans(&tris, x);
            let top = spans.first().copied().unwrap_or((0.0, 0.0)).0;
            println!(
                "{name}: {} painted span(s) from y={top:.1}, gaps {:?}",
                spans.len(),
                spans
                    .windows(2)
                    .map(|w| (w[1].0 - w[0].1) / ppm)
                    .collect::<Vec<_>>(),
            );
            assert!(
                top < base - COTTAGE_RIDGE_M * ppm,
                "{name} finds no chimney above the ridge"
            );
            assert_eq!(
                spans.len(),
                1,
                "the house is painted in {} pieces down its {name}, so the chimney is \
                 standing clear of the roof",
                spans.len(),
            );
        }
    }

    /// Nothing grows out of the middle of the garden path.
    ///
    /// Owner report: "there is grass growing through the path". The beds were
    /// planted across the whole panel with no knowledge of the path at all,
    /// and the path is drawn inside the cottage pass, before them.
    ///
    /// Measured as a fraction of the path's half-width at each plant's own
    /// depth, because the path widens as it comes and a fixed column of
    /// screen would be the wrong test at both ends. Edging plants leaning out
    /// over the edge are wanted; a plant at the centreline is the defect.
    #[test]
    fn nothing_grows_in_the_middle_of_the_garden_path() {
        let (rect, horizon) = measure_rect();
        let band = rect.bottom() - horizon;
        let cx = cottage_x(rect);
        let beds = triangles(&garden_passes(5, &["beds"]));
        assert!(beds.len() > 500, "only {} triangles of beds", beds.len());
        // How far into the path the deepest intruder reaches, as a share of
        // the path's half-width there: 0 is the centreline, 1 is the edge.
        let mut worst = f32::INFINITY;
        let mut inside = 0;
        for t in &beds {
            let c = pos2(
                (t[0].x + t[1].x + t[2].x) / 3.0,
                (t[0].y + t[1].y + t[2].y) / 3.0,
            );
            if c.y < horizon + band * COTTAGE_BAND || c.y > rect.bottom() {
                continue;
            }
            let share = (c.x - cx).abs() / path_half(rect, horizon, band, c.y);
            worst = worst.min(share);
            inside += u32::from(share < 1.0);
        }
        println!(
            "{inside} bed triangles over the path; the deepest reaches {worst:.3} of the \
             way in from its edge (0 = centreline)"
        );
        assert!(
            worst > 0.55,
            "a bed plant reaches {worst:.3} of the way from the path's edge to its \
             centreline, which is grass growing through the path"
        );
    }

    /// The path and the front door are on the same line.
    ///
    /// Both are drawn from `cottage_x`, but they are drawn in different
    /// places from different geometry, and a path that misses the door by
    /// half a metre is the kind of thing only an eye catches. Measured
    /// instead.
    #[test]
    fn the_path_runs_to_the_door() {
        let (rect, horizon) = measure_rect();
        let band = rect.bottom() - horizon;
        let base = horizon + band * COTTAGE_BAND;
        let ppm = px_per_metre(base, horizon);
        // The path is drawn inside the cottage pass, so both have to be on
        // for either to appear; the path is then everything below the
        // cottage's ground line.
        let all = tris_and_colors(&garden_passes(5, &["cottage", "path"]));
        let path = bbox(
            &all.iter()
                .filter(|(t, _)| t.iter().all(|p| p.y > base + 2.0))
                .map(|(t, _)| *t)
                .collect::<Vec<_>>(),
        );
        // The door is found by its own colour rather than by re-deriving its
        // position from the constants that drew it: it is the darkest fill on
        // the house, and it is the only dark one that reaches the ground.
        let dark = |c: &(u8, u8, u8)| (c.0 as u32 + c.1 as u32 + c.2 as u32) < 300;
        let door = bbox(
            &all.iter()
                .filter(|(t, c)| {
                    dark(c) && t.iter().any(|p| p.y > base - 0.1 * ppm) && t[0].y > base - ppm
                })
                .map(|(t, _)| *t)
                .collect::<Vec<_>>(),
        );
        let off = (path.center().x - door.center().x).abs() / ppm;
        println!(
            "door centred at x={:.1} ({:.2} m wide), path at x={:.1}; offset {off:.3} m",
            door.center().x,
            door.width() / ppm,
            path.center().x,
        );
        assert!(
            off < 0.1,
            "the path is {off:.2} m off the door, so it runs to the wall beside it"
        );
    }

    // ---- Water: the shallows against the open sea ----

    /// The owner reported open sea well off the coast drawing lily pads, a
    /// reedy bank and hills behind them. Out of the shallows there is no bank
    /// standing above the waterline and nothing for a bee to alight on.
    #[test]
    fn open_water_has_no_bank_and_no_perches() {
        let (rect, horizon) = measure_rect();
        let air = Air::new(1.0, 0.5, 0.9);
        let water = |shore: Shore| {
            let mut perches = Vec::new();
            let shapes = frame_at(MEASURE, |pt| {
                perches = draw_water(pt, rect, horizon, 13, &air, shore);
            });
            // Anything standing above the waterline: the reeds of a far bank.
            let bank = triangles(&shapes)
                .into_iter()
                .filter(|t| t.iter().any(|p| p.y < horizon - 1.0))
                .count();
            (bank, perches.len())
        };
        let (bank, perches) = water(Shore::Near);
        println!("shallows: {bank} triangles of bank, {perches} perches");
        assert!(
            bank > 0 && perches > 0,
            "the shallows lost their bank or their perches"
        );
        for shore in [Shore::InSight, Shore::OutOfSight] {
            let (bank, perches) = water(shore);
            assert_eq!(bank, 0, "{shore:?} water draws a reedy bank on the horizon");
            assert_eq!(
                perches, 0,
                "{shore:?} water offers {perches} rocks and lily pads"
            );
        }
    }

    /// Open water sees a coast when one would clear the horizon, and not
    /// otherwise: a sea-level shore a few kilometres off is in sight, the same
    /// shore 30 km off has sunk below the horizon, and a 500 m range at that
    /// distance still stands above it.
    #[test]
    fn a_coast_is_in_sight_only_when_it_clears_the_horizon() {
        let hexes = |km: f32| (km / KM_PER_HEX).round() as i32;
        let n = hexes(35.0) * 2 + 20;
        let mut world = World::flat(n, n, Terrain::Water, 0.0);
        let land = (n / 2, n / 2);
        let at = |km: f32| (land.0 + hexes(km), land.1);
        world.get_mut(land.0, land.1).unwrap().terrain = Terrain::Grass;
        assert_eq!(shore_of(&world, at(0.2)), Shore::Near);
        assert_eq!(shore_of(&world, at(5.0)), Shore::InSight);
        assert_eq!(shore_of(&world, at(30.0)), Shore::OutOfSight);
        world.get_mut(land.0, land.1).unwrap().elevation = 500.0;
        assert_eq!(shore_of(&world, at(30.0)), Shore::InSight);
    }

    /// The test map's open water is out of the shallows with its coast in
    /// sight, and its pond and showcase water are shallows.
    #[test]
    fn the_test_map_has_open_water_in_sight_of_land() {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(4);
        let world = World::test_map(4, &mut rng);
        assert_eq!(shore_of(&world, World::TEST_OPEN_WATER), Shore::InSight);
        assert_eq!(shore_of(&world, (3, 4)), Shore::Near);
    }

    /// The other half of the owner's report: no forager should fly out to open
    /// water. Scouts never pick a water tile, and the water crew flies to the
    /// hive's `nearest_water` — so on the real island, from land tiles right
    /// across it, that has to be a tile in the shallows and never out at sea.
    #[test]
    fn the_water_crew_only_drinks_in_the_shallows() {
        let world = World::from_seed(7, crate::sim::world::MapKind::Tasmania);
        let mut checked = 0;
        for (x, y, t) in world.tiles().step_by(997) {
            if t.terrain == Terrain::Water {
                continue;
            }
            let Some(w) = world.nearest_water((x, y)) else {
                continue;
            };
            if world
                .get(w.0, w.1)
                .is_some_and(|t| t.terrain == Terrain::Water)
            {
                assert_eq!(
                    shore_of(&world, w),
                    Shore::Near,
                    "a hive at {:?} sends its water crew to open water at {w:?}",
                    (x, y),
                );
                checked += 1;
            }
        }
        println!("{checked} water-crew destinations checked, all in the shallows");
        assert!(
            checked > 100,
            "only {checked} destinations were open water at all"
        );
    }
}

/// Tests for the standing scene's cache: that it is kept when nothing has
/// changed, dropped when anything has, and that what it serves is what a fresh
/// build would have drawn — including the anchors, so that a bee's flower
/// cannot change under her.
#[cfg(test)]
mod scene_cache_tests {
    use super::*;

    use crate::sim::MapKind;

    const RECT: Rect = Rect {
        min: Pos2 { x: 0.0, y: 0.0 },
        max: Pos2 { x: 640.0, y: 420.0 },
    };

    /// A grown world with a flowering tile open in the forage view.
    ///
    /// The scene has to be of a tile that actually has a plant on it, or the
    /// cache is being asked to hold two gradients.
    fn scene_app() -> (crate::App, (i32, i32)) {
        let mut app = crate::App::with_seed_map(7, MapKind::Procedural { w: 24, h: 16 });
        for _ in 0..600 {
            app.tick();
        }
        let month = app.clock.month();
        let tile = (0..16)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .find(|&(x, y)| {
                app.world
                    .flowers(x, y)
                    .is_some_and(|p| p.in_bloom(month) && p.species.form() != GrowthForm::Meadow)
            })
            .expect("something is in flower somewhere in a 24x16 world");
        app.world.reveal(tile.0, tile.1);
        app.cursor = tile;
        app.resource_tile = Some(tile);
        app.view = crate::app::ViewMode::Resource;
        (app, tile)
    }

    /// **A swarm the player has seen hangs in the scene.** The test map's
    /// swarm, once spotted, adds its bees and bough to its tile's forage
    /// scene, names itself in the title, and is not there before it is seen.
    #[test]
    fn a_seen_swarm_hangs_in_its_forage_scene() {
        use crate::sim::wild::TEST_SWARM;
        let mut app = crate::App::with_seed_map(3, MapKind::TestMap);
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        let frame = |app: &mut crate::App| forage_frame(app, TEST_SWARM);
        assert!(
            hanging_swarm(&app, TEST_SWARM).is_some(),
            "the swarm was not seen"
        );
        let (with, title) = frame(&mut app);
        assert!(title.contains("a swarm is hanging here"), "{title}");
        // Seen there, but since flown: not there any more.
        for s in &mut app.wild.swarms {
            s.gone = true;
        }
        assert!(hanging_swarm(&app, TEST_SWARM).is_none(), "gone");
        for s in &mut app.wild.swarms {
            s.gone = false;
            s.seen = None;
        }
        assert!(hanging_swarm(&app, TEST_SWARM).is_none());
        let (without, title) = frame(&mut app);
        assert!(!title.contains("swarm"), "{title}");
        // Hundreds of bees at four vertices each, and the core.
        assert!(
            with >= without + 4 * super::swarm::SKIN,
            "the swarm added {} vertices",
            with as i64 - without as i64
        );
    }

    /// One headless frame of `tile`'s forage scene: its mesh vertices plus
    /// one for every other shape, and all of its text.
    fn forage_frame(app: &mut crate::App, tile: (i32, i32)) -> (usize, String) {
        app.resource_tile = Some(tile);
        app.cursor = tile;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(RECT),
            time: Some(1.0),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            ui.scope(|ui| {
                ui.set_min_size(RECT.size());
                draw_forage(ui, app, 0.0);
            });
        });
        let mut verts = 0;
        let mut text = String::new();
        for c in &out.shapes {
            match &c.shape {
                Shape::Mesh(m) => verts += m.vertices.len(),
                Shape::Text(t) => text += t.galley.text(),
                _ => verts += 1,
            }
        }
        (verts, text)
    }

    /// The test map's congregation area, wild colonies and bait hives each
    /// show in their tile's forage scene and name themselves in its title,
    /// and leave it once gone.
    #[test]
    fn wild_things_show_in_their_forage_scenes() {
        use crate::sim::wild::{TEST_BAITS, TEST_COLONIES};
        let mut app = crate::App::with_seed_map(3, MapKind::TestMap);
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        let dca = crate::sim::world::World::TEST_DCA;
        let (live, dead) = (TEST_COLONIES[0].0, TEST_COLONIES[4].0);
        let (full, empty) = (TEST_BAITS[0].0, TEST_BAITS[1].0);

        assert!(wild_here(&app, dca).drones.is_some());
        let beside = hex::neighbors(dca.0, dca.1)[0];
        assert!(wild_here(&app, beside).drones.is_some(), "beside the area");
        // A dead colony's hollow stands empty, whatever it is booked with.
        for c in app.wild.colonies.iter_mut().filter(|c| c.dead) {
            c.summer = 5000.0;
        }
        assert!(wild_here(&app, live).hollow.is_some_and(|b| b > 0.0));
        assert_eq!(wild_here(&app, dead).hollow, Some(0.0));
        assert_eq!(wild_here(&app, full).bait, Some(true));
        assert_eq!(wild_here(&app, empty).bait, Some(false));
        // Bees are only drawn where they were seen and still are: a swarm
        // moved in unseen, or one seen and since gone, leaves the box empty.
        {
            let swarm = app
                .wild
                .baits
                .iter()
                .find(|b| b.pos == full)
                .unwrap()
                .caught;
            let mut probe = |seen: bool, there: bool| {
                let i = app.wild.baits.iter().position(|b| b.pos == empty).unwrap();
                let was = (app.wild.baits[i].seen_full, app.wild.baits[i].caught);
                app.wild.baits[i].seen_full = seen;
                app.wild.baits[i].caught = if there { swarm } else { None };
                let got = wild_here(&app, empty).bait;
                (app.wild.baits[i].seen_full, app.wild.baits[i].caught) = was;
                got
            };
            assert_eq!(probe(false, true), Some(false), "moved in unseen");
            assert_eq!(probe(true, false), Some(false), "seen, since gone");
            assert_eq!(probe(true, true), Some(true));
        }
        assert_eq!(
            wild_here(&app, (0, 0)),
            WildHere {
                flying: wild_here(&app, (0, 0)).flying,
                ..Default::default()
            }
        );

        let before: Vec<_> = [dca, live, dead, full, empty]
            .iter()
            .map(|&t| forage_frame(&mut app, t))
            .collect();
        for (want, (_, title)) in [
            "drone",
            "a wild colony in a hollow tree",
            "an empty hollow",
            "your bait hive, taken by a swarm",
            "your bait hive, empty",
        ]
        .iter()
        .zip(&before)
        {
            assert!(title.contains(want), "{want:?} not in {title}");
        }

        app.congregations.clear();
        app.wild.colonies.iter_mut().for_each(|c| c.seen = None);
        app.wild.baits.clear();
        for (&t, (with, _)) in [dca, live, dead, full, empty].iter().zip(&before) {
            assert_eq!(
                wild_here(&app, t),
                WildHere {
                    flying: wild_here(&app, t).flying,
                    ..Default::default()
                }
            );
            let (without, title) = forage_frame(&mut app, t);
            assert!(
                !title.contains("hollow") && !title.contains("bait") && !title.contains("drone"),
                "{title}"
            );
            // The cloud may be empty off-hours, but the trunk and box are not.
            if t != dca {
                assert!(*with > without, "{t:?}: {with} vs {without}");
            }
        }
    }

    /// Draw one headless frame of the forage scene into `ctx` at wall-clock
    /// `time`, and hand back the scene it used and how many times the cache
    /// has built since `ctx` was made.
    fn draw(ctx: &egui::Context, app: &crate::App, rect: Rect, time: f64) -> (Scene, usize) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, rect.max.to_vec2())),
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            ui.scope(|ui| {
                ui.set_min_size(rect.size());
                draw_forage(ui, app, 0.0);
            });
        });
        let scene = ctx.data_mut(|d| {
            d.get_temp::<SceneCache>(scene_cache_id())
                .expect("the scene was drawn")
                .most_recent()
                .expect("the scene was cached")
        });
        ((*scene).clone(), cache_builds(ctx))
    }

    /// **The load-bearing test of this cache.** A scene served out of it is the
    /// same scene — vertex for vertex, colour for colour and anchor for anchor
    /// — as one built from scratch.
    #[test]
    fn a_cached_scene_is_the_scene_that_would_have_been_built() {
        let (app, _) = scene_app();

        let ctx = egui::Context::default();
        let (first, builds) = draw(&ctx, &app, RECT, 1.0);
        assert_eq!(builds, 1, "the first draw must build");
        let fresh = first.digest();

        let (again, builds) = draw(&ctx, &app, RECT, 2.0);
        assert_eq!(builds, 1, "the second draw must not build");
        assert_eq!(again.digest(), fresh, "the cached scene differs");

        // A context that has never seen it agrees.
        let other = egui::Context::default();
        let (cold, _) = draw(&other, &app, RECT, 9.0);
        assert_eq!(cold.digest(), fresh, "a fresh build differs from the cache");
        let verts: usize = cold
            .back
            .iter()
            .chain(&cold.front)
            .map(|s| match s {
                Shape::Mesh(m) => m.vertices.len(),
                _ => 0,
            })
            .sum();
        assert!(
            verts > 1000,
            "a painted tile is thousands of vertices, got {verts}"
        );
    }

    /// Nothing changed, so nothing is rebuilt — however many frames go by, and
    /// however far the wall clock runs on.
    #[test]
    fn a_still_scene_is_built_once() {
        let (app, _) = scene_app();
        let ctx = egui::Context::default();
        for f in 0..20 {
            draw(&ctx, &app, RECT, f as f64 * 0.1);
        }
        assert_eq!(cache_builds(&ctx), 1, "a still scene was rebuilt");
    }

    /// **Nothing animated is frozen.** The sky drifts and the bees fly on the
    /// wall clock, and they go on doing so across a cache hit: the frame's
    /// shapes differ from one moment to the next even though the standing
    /// scene was not rebuilt.
    #[test]
    fn the_sky_and_the_bees_keep_moving_across_a_cache_hit() {
        let (app, _) = scene_app();
        let ctx = egui::Context::default();
        let shapes_at = |time: f64| -> usize {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, RECT.max.to_vec2())),
                time: Some(time),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                ui.scope(|ui| {
                    ui.set_min_size(RECT.size());
                    draw_forage(ui, &app, 0.0);
                });
            });
            let mut h = 0usize;
            for c in &out.shapes {
                h = h
                    .wrapping_mul(31)
                    .wrapping_add(format!("{:?}", c.shape).len());
            }
            h
        };
        let a = shapes_at(1.0);
        let b = shapes_at(40.0);
        assert_eq!(cache_builds(&ctx), 1, "the standing scene was rebuilt");
        assert_ne!(a, b, "the whole picture froze with the cache");
    }

    /// A bee's flower does not move while the picture stands still: the
    /// anchors served on a hit are the ones built cold, to the bit.
    #[test]
    fn a_hit_hands_back_the_same_perches() {
        let (app, _) = scene_app();
        let ctx = egui::Context::default();
        let (cold, _) = draw(&ctx, &app, RECT, 1.0);
        let (warm, _) = draw(&ctx, &app, RECT, 5.0);
        assert!(!cold.anchors.is_empty(), "nothing to stand on");
        assert_eq!(cold.anchors.len(), warm.anchors.len());
        for (a, b) in cold.anchors.iter().zip(&warm.anchors) {
            assert_eq!(a.pos, b.pos, "a perch moved under a bee");
            assert_eq!(a.scale, b.scale);
        }
    }

    #[test]
    fn reviewed_art_reentry_seasons_and_world_identity_keep_cache_correct() {
        let (mut app, tile) = scene_app();
        app.world.get_mut(tile.0, tile.1).unwrap().terrain = Terrain::Meadow;
        {
            let mut patch = app.world.flowers_mut(tile.0, tile.1).unwrap();
            patch.species = Species::Lavender;
            patch.color = Species::Lavender.color();
            patch.forced_bloom = true;
        }
        let ctx = egui::Context::default();
        let (first, _) = draw(&ctx, &app, RECT, 1.0);
        assert!(first.artwork.is_some());
        app.resource_tile = Some(((tile.0 + 1) % app.world.w, tile.1));
        let other = app.resource_tile.unwrap();
        app.world.reveal(other.0, other.1);
        draw(&ctx, &app, RECT, 2.0);
        let count = cache_builds(&ctx);
        app.resource_tile = Some(tile);
        let (again, builds) = draw(&ctx, &app, RECT, 3.0);
        assert_eq!(builds, count);
        assert_eq!(first.digest(), again.digest());

        let species = app.world.flowers(tile.0, tile.1).unwrap().species;
        let composition = reviewed::select(
            app.world.seed,
            tile,
            Some(app.world.get(tile.0, tile.1).unwrap().terrain),
            Some(species),
        );
        {
            let mut patch = app.world.flowers_mut(tile.0, tile.1).unwrap();
            patch.forced_bloom = false;
            patch.nectar = 0.0;
            patch.pollen = 0.0;
        }
        app.clock = (0..365)
            .map(|day| Clock {
                tick: day * TICKS_PER_DAY + TICKS_PER_DAY / 2,
            })
            .find(|c| {
                !app.world
                    .flowers(tile.0, tile.1)
                    .unwrap()
                    .in_bloom(c.month())
            })
            .unwrap();
        let (dormant, builds) = draw(&ctx, &app, RECT, 4.0);
        assert!(dormant.anchors.is_empty());
        assert_eq!(
            composition,
            reviewed::select(
                app.world.seed,
                tile,
                Some(app.world.get(tile.0, tile.1).unwrap().terrain),
                Some(species)
            )
        );
        app.world.seed = app.world.seed.wrapping_add(1);
        let (_, newer) = draw(&ctx, &app, RECT, 5.0);
        assert_eq!(
            newer,
            builds + 1,
            "world identity belongs to the artwork cache key"
        );
    }

    /// Each of the things that change the picture drops the cache: the window
    /// size, the hour's light, and which tile is being looked at.
    #[test]
    fn the_scene_is_rebuilt_when_the_picture_changes() {
        let (mut app, _) = scene_app();
        let ctx = egui::Context::default();
        draw(&ctx, &app, RECT, 1.0);
        assert_eq!(cache_builds(&ctx), 1);

        let wider = Rect::from_min_size(Pos2::ZERO, egui::vec2(700.0, 420.0));
        draw(&ctx, &app, wider, 1.1);
        assert_eq!(cache_builds(&ctx), 2, "a resize did not rebuild");

        // Half a game-day on, the sun is somewhere else entirely.
        for _ in 0..(crate::sim::time::TICKS_PER_DAY / 2) {
            app.tick();
        }
        draw(&ctx, &app, RECT, 1.2);
        assert_eq!(cache_builds(&ctx), 3, "the light did not rebuild");

        // Another tile, with its own seed and its own plant.
        let here = app.cursor;
        let other = (0..16)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .find(|&(x, y)| app.world.flowers(x, y).is_some() && (x, y) != here)
            .expect("more than one thing grows");
        app.world.reveal(other.0, other.1);
        app.cursor = other;
        app.resource_tile = Some(other);
        draw(&ctx, &app, RECT, 1.3);
        assert_eq!(cache_builds(&ctx), 4, "another tile did not rebuild");
    }

    /// The light is stepped, so that what is keyed is what is drawn — and the
    /// step is fine enough that no colour in the scene moves far. This is
    /// where the figure in [`super::air::AIR_STEPS`]'s own documentation comes from, so it
    /// is asserted rather than asserted-about: change the step and this test
    /// says what it cost.
    #[test]
    fn stepping_the_light_moves_no_colour_far() {
        let base = Color32::from_rgb(120, 170, 90);
        let mut worst = 0i32;
        // Across the whole day, in steps far finer than the quantiser's.
        for i in 0..4000 {
            let elev = -1.0 + i as f32 / 2000.0;
            let light = elev.max(0.0).powf(0.8);
            let exact = Air::new(light, 0.6, elev);
            let (snapped, _) = exact.snapped();
            for n in 0..=10 {
                let n = n as f32 / 10.0;
                let a = exact.lit(base, n);
                let b = snapped.lit(base, n);
                for (x, y) in a.to_array().iter().zip(b.to_array().iter()) {
                    worst = worst.max((*x as i32 - *y as i32).abs());
                }
            }
        }
        assert!(
            worst <= 4,
            "stepping the light moved a channel {worst} levels"
        );
    }

    /// Two airs a step apart are two different keys, so the scene does follow
    /// the sun rather than being pinned to whatever light it was first built
    /// in.
    #[test]
    fn a_step_of_light_is_a_different_key() {
        let a = Air::new(0.5, 0.6, 0.5).snapped().1;
        let b = Air::new(0.5, 0.6, 0.5).snapped().1;
        assert!(a == b, "the same light gave two keys");
        let c = Air::new(0.9, 0.6, 0.5).snapped().1;
        assert!(a != c, "a brighter hour gave the same key");
    }
}

#[cfg(test)]
mod scratch {
    use super::tests::*;
    #[test]
    #[ignore]
    fn probe() {
        probe_all();
    }
}

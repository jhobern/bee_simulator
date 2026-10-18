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

mod pollinators;

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::sim::flora::{GrowthForm, Species};
use crate::sim::world::{FlowerPatch, Terrain};

use super::bee;
use super::flower::Bloom;
use super::overlay;
use super::palette::{lerp, terrain_color};

/// Cheap deterministic hash of `n` into `0.0..1.0`.
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(2_654_435_761);
    x ^= x >> 15;
    x = x.wrapping_mul(2_246_822_519);
    x ^= x >> 13;
    (x as f32) / (u32::MAX as f32)
}

/// A stable pseudo-random `0.0..1.0` for stream `i` of a scene seeded by `seed`,
/// so a tile's plant looks the same every frame while differing tile to tile.
fn rnd(seed: u32, i: u32) -> f32 {
    hash01(seed.wrapping_add(i.wrapping_mul(2_654_435_761)))
}

/// Scale a colour's brightness.
fn gain(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(g(c.r()), g(c.g()), g(c.b()))
}

/// Drain `t` of a colour's saturation, pulling it toward its own brightness.
fn desat(c: Color32, t: f32) -> Color32 {
    let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let f = |x: u8| (x as f32 + (y - x as f32) * t.clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Push `t` more saturation into a colour, away from its own brightness.
fn sat(c: Color32, t: f32) -> Color32 {
    let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let f = |x: u8| (x as f32 + (x as f32 - y) * t.max(0.0)).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Nudge a colour's brightness by `k` (-1..1), used to vary one nominal colour
/// — a species' blossom, say — over the many shapes drawn in it, so a mass of
/// them reads as a mass of separate flowers rather than one printed tint.
fn vary(c: Color32, k: f32) -> Color32 {
    gain(c, (1.0 + k * 0.3).max(0.0))
}

/// The neutral mid-grey [`tint`] measures a light's colour against: a light of
/// about this brightness leaves a surface's own colour alone.
const NEUTRAL: f32 = 186.0;

/// Tint `c` with the colour of the light falling on it — a soft multiply about
/// [`NEUTRAL`], so warm light warms a surface rather than washing it out.
fn tint(c: Color32, light: Color32, amount: f32) -> Color32 {
    let f = |x: u8, l: u8| {
        let m = x as f32 * (l as f32 / NEUTRAL);
        (x as f32 + (m - x as f32) * amount).clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        f(c.r(), light.r()),
        f(c.g(), light.g()),
        f(c.b(), light.b()),
    )
}

/// Dim a colour toward night as `light` (0..1) falls, keeping a little
/// visibility even at midnight so the scene never goes fully black. Night does
/// more than darken: the eye's colour vision gives out, so colours also drain
/// and cool, and dusk slides to blue-grey rather than to a navy wash of the
/// same hue it had at noon.
fn shade(c: Color32, light: f32) -> Color32 {
    let l = light.clamp(0.0, 1.0);
    let night = 1.0 - l;
    let c = desat(c, 0.5 * night);
    let c = lerp(c, Color32::from_rgb(62, 82, 136), 0.38 * night);
    // The eye adapts as the light falls, so the fall is compressed: a late
    // afternoon still reads as bright, and only real dusk reads as dim.
    gain(c, 0.30 + 0.70 * l.powf(0.55))
}

/// The frame's light and air: how bright it is, where the sun stands, what
/// colour sunlight and the skylight filling its shadows are, and what colour
/// distance washes toward. Every shape in the scene is coloured through this,
/// so the whole picture keys off one light rather than each part choosing its
/// own flat fill.
#[derive(Clone, Copy)]
struct Air {
    /// Ambient daylight, 0 (night) .. 1 (noon).
    light: f32,
    /// Where the sun stands across the frame, 0 (left) .. 1 (right).
    sun_x: f32,
    /// How high it stands, 0 (on the horizon) .. 1 (overhead).
    sun_h: f32,
    /// How golden the light is: 1 near sunrise and sunset, 0 at noon.
    warmth: f32,
    /// The colour of direct sun striking a surface.
    key: Color32,
    /// The colour of the skylight that fills the shadows.
    fill: Color32,
    /// The sky at the horizon — what distance washes everything toward.
    haze: Color32,
    /// The sky overhead.
    zenith: Color32,
    /// Signed sun elevation, -1 (midnight) .. 1 (noon). Stays continuous
    /// through sunset, unlike `light`.
    elev: f32,
}

/// How finely the light is stepped before it becomes part of a cache key.
///
/// Measured rather than argued, by walking a whole game-day's sun past
/// `Air::lit` with the quantiser in and out (`stepping_the_light_moves_no_colour_far`):
/// at this step the worst channel anywhere in the scene differs by **4 of its
/// 255 levels**, and only in the ambient level that washes the entire picture
/// at once — not in one shape against its neighbour, which is the kind of
/// difference an eye actually finds.
///
/// Finer buys nothing. Four of the seven things in an [`AirKey`] are 8-bit
/// colours already, and over a day they take some 350 distinct values on their
/// own; stepping the three continuous quantities at 1/1024 instead raises the
/// day's key count from ~570 to ~920 and brings the worst channel only from 4
/// levels to 2. That is a third of the cache's hits spent on a difference no
/// screen shows.
const AIR_STEPS: f32 = 256.0;

/// The axis the ambient light is stepped along.
///
/// Not the light itself: it reaches the picture through `light^0.6` in
/// `Air::lit` and `light^0.55` in `shade`, both of which are vertical at zero,
/// so even steps in `light` would be coarse steps in the colour at first light
/// and wastefully fine at noon. Stepping the steeper of the two powers evenly
/// makes the *colour* move evenly instead.
const LIGHT_AXIS: f32 = 0.55;

/// An [`Air`] boiled down to what a cache key needs: the continuous quantities
/// as whole steps, and the four lights as the 8-bit colours they already are.
///
/// Only the fields the *static* scene reads are here. `elev` and `warmth` are
/// not, because nothing outside [`draw_sky`] — which is animated and never
/// cached — looks at them.
#[derive(Clone, Copy, PartialEq, Eq)]
struct AirKey {
    light: u32,
    sun_x: u32,
    sun_h: u32,
    key: [u8; 4],
    fill: [u8; 4],
    haze: [u8; 4],
    zenith: [u8; 4],
}

impl Air {
    /// Work out the hour's light from the clock: `light` is the ambient level,
    /// `time_of_day` (0..1) says which side of noon we are on and `elevation`
    /// (-1..1) how high the sun is.
    fn new(light: f32, time_of_day: f32, elevation: f32) -> Self {
        let light = light.clamp(0.0, 1.0);
        // The sun tracks a circular arc: it rises on the left, stands highest
        // at noon and sets on the right.
        let side = if time_of_day < 0.5 { -1.0 } else { 1.0 };
        let elev = elevation.clamp(-1.0, 1.0);
        let sun_x = 0.5 + side * (1.0 - elev * elev).max(0.0).sqrt() * 0.44;
        let sun_h = elev.max(0.0);
        // How lit the *sky* is. This is not the ambient light: the ground goes
        // dark at sunset while the sky above it stays bright for a good while
        // yet, and keying both off `light` is what makes a dusk scene read as a
        // dim noon rather than as an evening.
        let day = ((elev + 0.12) / 1.12).clamp(0.0, 1.0).powf(0.35);
        // Light goes golden as the sun nears the horizon, from either side.
        let warmth = (1.0 - (elev.abs() / 0.45).min(1.0)).powf(0.8) * day.powf(0.35);
        let key = lerp(
            Color32::from_rgb(255, 247, 226),
            Color32::from_rgb(255, 156, 86),
            warmth,
        );
        let fill = lerp(
            Color32::from_rgb(148, 176, 216),
            Color32::from_rgb(186, 152, 176),
            warmth,
        );
        let day_hor = lerp(
            Color32::from_rgb(198, 214, 228),
            Color32::from_rgb(250, 168, 112),
            warmth,
        );
        let day_zen = lerp(
            Color32::from_rgb(76, 130, 200),
            Color32::from_rgb(70, 86, 158),
            warmth,
        );
        Self {
            light,
            sun_x,
            sun_h,
            warmth,
            key,
            fill,
            haze: lerp(Color32::from_rgb(26, 32, 58), day_hor, day),
            zenith: lerp(Color32::from_rgb(10, 13, 32), day_zen, day),
            elev,
        }
    }

    /// Snap the continuous light to whole steps, and say which step that is.
    ///
    /// The returned `Air` is the one the scene is **drawn** with, not merely
    /// the one it is keyed on. Keying on a rounded value and drawing with the
    /// exact one is how a cache quietly starts serving the wrong picture: the
    /// key says two frames are the same when the drawing would not have been.
    /// Rounding first and drawing from the rounded value makes the key's claim
    /// true by construction — at the price of a light that advances in steps,
    /// which [`AIR_STEPS`] is chosen to keep under half of one colour level.
    fn snapped(self) -> (Self, AirKey) {
        let step = |v: f32| (v.clamp(0.0, 1.0) * AIR_STEPS).round() as u32;
        let back = |q: u32| q as f32 / AIR_STEPS;
        let light = step(self.light.powf(LIGHT_AXIS));
        let sun_x = step(self.sun_x);
        let sun_h = step(self.sun_h);
        let air = Air {
            light: back(light).powf(1.0 / LIGHT_AXIS),
            sun_x: back(sun_x),
            sun_h: back(sun_h),
            ..self
        };
        let key = AirKey {
            light,
            sun_x,
            sun_h,
            key: air.key.to_array(),
            fill: air.fill.to_array(),
            haze: air.haze.to_array(),
            zenith: air.zenith.to_array(),
        };
        (air, key)
    }

    /// The colour of a surface whose own colour is `base`, turned `n` toward
    /// the sun: 0 is fully in shade (lit only by the sky) and 1 square on to
    /// it. Giving a shape's near and far faces different `n` is what gives it
    /// roundness instead of a flat silhouette.
    fn lit(&self, base: Color32, n: f32) -> Color32 {
        let direct = self.light.powf(0.6) * n.clamp(0.0, 1.0);
        let col = lerp(self.fill, self.key, direct);
        // Sunlit surfaces go *more* saturated, not whiter: washing them toward
        // the lamp colour is exactly what makes painted foliage look like pale
        // plastic, so the tint is kept light and the colour pushed instead.
        let c = sat(tint(base, col, 0.20), 0.10 + 0.34 * direct);
        shade(gain(c, 0.48 + 0.92 * direct), self.light)
    }

    /// Wash a colour back into the distance. Far things lose their colour and
    /// their contrast to the air in between, so a back row of trees reads as
    /// far off rather than merely small. The falloff is deliberately steep:
    /// haze belongs on the horizon, not over the whole picture.
    fn far(&self, c: Color32, depth: f32) -> Color32 {
        let d = depth.clamp(0.0, 1.0);
        lerp(desat(c, 0.42 * d), self.haze, 0.68 * d * d)
    }

    /// Which way, and how strongly, light falls across the frame: positive x is
    /// lit from the left. Highlights are offset along this and shadows against.
    fn slant(&self) -> f32 {
        (self.sun_x - 0.5) * -2.0
    }

    /// Lay a cast shadow on the ground beneath something `w` wide standing at
    /// `foot`, stretched away from the sun and longer as the sun sinks. Built
    /// from a few stacked passes so its edge is soft — one hard ellipse reads
    /// as a sticker lying on the grass.
    fn cast_shadow(&self, painter: &Painter, foot: Pos2, w: f32, h: f32) {
        if self.light <= 0.05 {
            return;
        }
        let reach = h * (0.18 + 0.32 * (1.0 - self.sun_h));
        let dx = self.slant() * reach;
        for k in 0..3 {
            let f = 1.0 - k as f32 * 0.28;
            let a = (13.0 * self.light * (0.4 + 0.6 * self.sun_h)) as u8;
            fill_ellipse(
                painter,
                foot + vec2(dx * 0.5, 0.0),
                (w * 0.6 + dx.abs() * 0.4).max(2.0) * f,
                (w * 0.14).max(1.2) * f,
                Color32::from_black_alpha(a),
            );
        }
    }
}

/// A smooth vertical gradient through `stops` (each a fraction down `rect` and
/// the colour there), drawn as one vertex-coloured mesh. egui interpolates the
/// colours across the triangles, so the sky and the ground come out smooth
/// instead of banded the way a stack of filled rectangles leaves them.
fn vertical_gradient(painter: &Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = egui::Mesh::default();
    for (i, &(t, c)) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * t;
        mesh.colored_vertex(pos2(rect.left(), y), c);
        mesh.colored_vertex(pos2(rect.right(), y), c);
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// A soft, irregular closed blob — a circle whose radius breathes in and out
/// around the ring. Foliage, rocks and bush mounds are built from these rather
/// than from plain circles, which are what read as cartoon stickers.
fn blob(painter: &Painter, c: Pos2, rx: f32, ry: f32, wobble: f32, seed: u32, fill: Color32) {
    let n = 16;
    // Two slow waves at incommensurate rates keep the outline lumpy but still
    // nearly convex, so egui's convex fill renders it cleanly.
    let (p1, p2) = (rnd(seed, 1) * TAU, rnd(seed, 2) * TAU);
    let (k1, k2) = (
        2.0 + (rnd(seed, 3) * 2.0).floor(),
        3.0 + (rnd(seed, 4) * 3.0).floor(),
    );
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            let r = 1.0 + wobble * (0.6 * (a * k1 + p1).sin() + 0.4 * (a * k2 + p2).sin());
            pos2(c.x + a.cos() * rx * r, c.y + a.sin() * ry * r)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

/// A filled ellipse turned through `angle`, for wings and other shapes that
/// need to lie along a direction rather than square to the frame.
fn fill_ellipse_rot(painter: &Painter, c: Pos2, rx: f32, ry: f32, angle: f32, fill: Color32) {
    let (sa, ca) = angle.sin_cos();
    let n = 16;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            let (x, y) = (a.cos() * rx, a.sin() * ry);
            pos2(c.x + x * ca - y * sa, c.y + x * sa + y * ca)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

/// A soft glow: many translucent discs stacked smallest-brightest, standing in
/// for the radial gradient egui has no primitive for. Enough rings that the
/// falloff reads as a haze rather than as a target.
fn glow(painter: &Painter, c: Pos2, r: f32, col: Color32, alpha: f32) {
    let rings = 18;
    for i in (0..rings).rev() {
        let f = (i + 1) as f32 / rings as f32;
        // Alpha per ring falls off with the square of the radius, and is
        // divided among the rings so the stack sums to roughly `alpha`.
        let a = (alpha * 255.0 * 2.0 / rings as f32 * (1.0 - f).powi(2)).clamp(0.0, 255.0) as u8;
        painter.circle_filled(
            c,
            r * f,
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a),
        );
    }
}

/// A single curved, tapering grass blade: a few short strokes arcing over and
/// thinning toward the tip. Returns the tip, which is where a flower sits.
/// Straight vertical lines are the giveaway of a toy meadow; a blade that bends
/// under its own weight is not.
fn draw_blade(painter: &Painter, base: Pos2, h: f32, lean: f32, w: f32, col: Color32) -> Pos2 {
    let segs = 4;
    let at = |t: f32| pos2(base.x + lean * t * t, base.y - h * t);
    let mut prev = base;
    for i in 1..=segs {
        let t = i as f32 / segs as f32;
        let p = at(t);
        painter.line_segment([prev, p], Stroke::new((w * (1.0 - 0.75 * t)).max(0.6), col));
        prev = p;
    }
    prev
}

/// A blossom of `bloom`'s shape: the species' own flower, lit so the parts
/// catching the sun are brighter than those turned away. Below a couple of
/// pixels there is no room for petals and it falls back to a single dot, which
/// is all a distant flower is anyway.
///
/// The shape comes from [`Bloom`], the same table the map symbols use, so a
/// wattle tile is puffballs in both and a gum is a brush of stamens in both.
/// Everything here was a five-petalled star before, which made a eucalypt flow
/// — the island's main honey crop — look like a field of buttercups.
fn draw_blossom(
    painter: &Painter,
    air: &Air,
    p: Pos2,
    r: f32,
    base: Color32,
    bloom: Bloom,
    seed: u32,
) {
    let col = vary(base, rnd(seed, 70) * 2.0 - 1.0);
    if r < 2.2 {
        painter.circle_filled(p, r.max(1.0), air.lit(col, 0.6));
        return;
    }
    let spin = rnd(seed, 71) * TAU;
    let slant = air.slant();
    // How lit a part pointing at angle `a` is: into the sun bright, away shaded.
    let face = |a: f32| {
        let (sa, ca) = a.sin_cos();
        0.5 + 0.5 * (ca * slant - sa * 0.6)
    };
    let eye = |painter: &Painter, c: Pos2, rr: f32| {
        painter.circle_filled(c, rr, air.lit(gain(desat(col, 0.35), 0.72), 0.3));
    };
    match bloom {
        // A flat open flower, seen face on: a ring of petals about a darker eye.
        Bloom::Star(petals) => {
            for i in 0..petals {
                let a = spin + i as f32 / petals as f32 * TAU;
                let (sa, ca) = a.sin_cos();
                let d = r * 0.56;
                fill_ellipse_rot(
                    painter,
                    p + vec2(ca * d, sa * d * 0.85),
                    r * 0.58,
                    r * 0.4,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p, r * 0.3);
        }
        // A poppy or tulip: a deep bowl of broad petals held up on its stem,
        // which side on is a cup with its mouth toward the viewer.
        Bloom::Cup => {
            fill_ellipse_rot(
                painter,
                p + vec2(0.0, r * 0.26),
                r * 0.62,
                r * 0.72,
                0.0,
                air.lit(col, 0.45),
            );
            for lean in [-0.72_f32, 0.0, 0.72] {
                let a = -std::f32::consts::FRAC_PI_2 + lean;
                fill_ellipse_rot(
                    painter,
                    p + vec2(a.cos() * r * 0.42, a.sin() * r * 0.42),
                    r * 0.46,
                    r * 0.66,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p + vec2(0.0, r * 0.05), r * 0.2);
        }
        // Lavender: little buds stacked up the stem, densest at the top. The
        // column is the flower — there is no face to it.
        Bloom::Spike => {
            for i in 0..5 {
                let up = r * (1.05 - i as f32 * 0.42);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 } * r * 0.12;
                let bud = r * (0.36 - i as f32 * 0.035);
                fill_ellipse_rot(
                    painter,
                    p + vec2(side, -up + r * 0.3),
                    bud,
                    bud * 1.25,
                    0.0,
                    air.lit(col, 0.45 + 0.1 * i as f32),
                );
            }
        }
        // Wattle: a cluster of fluffy balls of stamens, no petals at all.
        Bloom::Puff => {
            for (k, (dx, dy, f)) in [(-0.5, 0.2, 0.46), (0.5, 0.28, 0.42), (0.0, -0.42, 0.5)]
                .into_iter()
                .enumerate()
            {
                painter.circle_filled(
                    p + vec2(dx * r, dy * r),
                    r * f,
                    air.lit(col, 0.45 + 0.2 * k as f32),
                );
            }
        }
        // Eucalypt: the flower is a ring of fine stamens standing out of a
        // woody cup, which is why a gum in blossom reads as a brush.
        Bloom::Filament => {
            for i in 0..8 {
                let a = spin + i as f32 / 8.0 * TAU;
                let (sa, ca) = a.sin_cos();
                fill_ellipse_rot(
                    painter,
                    p + vec2(ca * r * 0.52, sa * r * 0.52),
                    r * 0.52,
                    r * 0.12,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p, r * 0.26);
        }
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
    // [`Air::snapped`].
    let (air, air_key) =
        Air::new(light, app.clock.time_of_day(), app.clock.sun_elevation()).snapped();
    // A slightly high horizon leaves room for the ground to recede, which is
    // most of what sells the depth.
    let horizon = rect.top() + rect.height() * 0.56;
    let seed = (tx as u32).wrapping_mul(73_856_093) ^ (ty as u32).wrapping_mul(19_349_663);

    // The sky is animated — clouds drift and stars twinkle on the wall clock —
    // so it is drawn fresh every frame and never goes near the cache.
    draw_sky(&painter, rect, horizon, &air, seed, time);

    let tile = app.world.get(tx, ty).cloned();
    let terrain = tile.as_ref().map(|t| t.terrain);
    let ground_base = terrain
        .map(terrain_color)
        .unwrap_or(Color32::from_rgb(96, 150, 74));
    let water = terrain == Some(Terrain::Water);

    let explored = app.world.explored(tx, ty);
    let patch = app.world.flowers(tx, ty).copied();
    // A flowering site keeps its patch year-round; it only reads as *in bloom*
    // (blossoms + working bees) while its plant is in season this month. Out of
    // season the plant is still drawn — in its right form — but bare.
    let blooming = patch
        .as_ref()
        .is_some_and(|f| f.in_bloom(app.clock.month()));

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
            water,
            ground_base,
            air_key,
            ui.ctx().pixels_per_point(),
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
                    water,
                    ground_base,
                )
            },
            Scene::digest,
        );
        ui.data_mut(|d| d.insert_temp(scene_cache_id(), cache));
        painter.extend(scene.back.iter().cloned());
        let anchors = scene.anchors.clone();

        // Bees only work a tile that is actually blooming; when it is, seat the
        // residents on its blossoms and animate foragers gliding in and out.
        // Water tiles are worked whenever explored — foragers collect water to
        // cool the nest and dilute stores — so they too get their busy crowd.
        if blooming || water {
            // The flights in and out are timed on the wall clock by a tracker
            // kept between frames, not by the simulation's legs.
            let id = egui::Id::new("forage_flights");
            let mut flights: Flights =
                ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(id)));
            flights.update(
                (tx, ty),
                ui.input(|i| i.time),
                &super::bees_resting(app, (tx, ty)),
                &super::bees_inbound(app, (tx, ty), sub_tick),
                &super::pollen_loads(app, (tx, ty)),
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
    }

    // A gentle darkening at the edges settles the eye in the middle of the
    // frame and takes the poster-flat evenness off the whole picture.
    draw_vignette(&painter, rect, &air);

    // Title strip.
    let terrain_name = terrain.map(|t| t.name()).unwrap_or("?");
    let bees = super::bees_on_tile(app, (tx, ty));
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
    water: bool,
    ground: [u8; 4],
    air: AirKey,
    /// Physical pixels per point. The scene is tessellated when it is built,
    /// and tessellation bakes in the feathering width, which is a pixel.
    ppp: u32,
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
        water: bool,
        ground: Color32,
        air: AirKey,
        ppp: f32,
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
            water,
            ground: ground.to_array(),
            air,
            ppp: ppp.to_bits(),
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
    water: bool,
    ground_base: Color32,
) -> Scene {
    let ppp = ctx.pixels_per_point();
    let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("forage_scene_build"));
    let p = Painter::new(ctx.clone(), layer, rect);

    // The watering hole lays its own surface right up to the far bank, so the
    // land behind it is only the ridges standing above the waterline.
    draw_hills(&p, rect, horizon, air, seed);
    if !water {
        draw_ground(&p, rect, horizon, air, ground_base, seed);
    }
    // Pick the scene from the flora growing here; with no flowers fall back to
    // the terrain so a forest still shows trees and open ground a meadow.
    let anchors = draw_scene(&p, rect, horizon, patch, blooming, terrain, seed, air);
    let back = take_meshes(ctx, layer, ppp);

    draw_foreground(&p, rect, air, seed, water);
    let front = take_meshes(ctx, layer, ppp);

    Scene {
        back,
        front,
        anchors,
    }
}

/// Empty the scratch layer and hand back what was on it, tessellated and
/// welded into as few meshes as its texture bindings allow — in practice one,
/// because nothing in the standing scene is textured or a callback.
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

fn draw_sky(painter: &Painter, rect: Rect, horizon: f32, air: &Air, seed: u32, time: f32) {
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
        let y = horizon + (rnd(seed, i + 3850) - 0.4) * 2.5;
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
    terrain: Option<Terrain>,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    // Water isn't foraged for nectar — bees collect water here — so it gets its
    // own watering-hole scene rather than a plant, whatever (if anything) grows.
    if terrain == Some(Terrain::Water) {
        return draw_water(painter, rect, horizon, seed, air);
    }
    let form = patch.map(|p| p.species.form()).unwrap_or(match terrain {
        Some(Terrain::Forest) => GrowthForm::Tree,
        _ => GrowthForm::Meadow,
    });
    match form {
        GrowthForm::Tree => draw_forest(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Bush => draw_bush(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Rows => draw_rows(painter, rect, horizon, patch, blooming, seed, air),
        GrowthForm::Meadow => draw_meadow(painter, rect, horizon, patch, blooming, seed, air),
    }
}

/// A species' blossom colour, left raw: [`draw_blossom`] lights each flower
/// itself, so that petals turned toward the sun come out brighter than those
/// turned away.
fn bloom_color(patch: &FlowerPatch) -> Color32 {
    let (r, g, b) = patch.color;
    Color32::from_rgb(r, g, b)
}

/// The shape this patch's blossoms are drawn with: the species' own, from the
/// one table both the map and this scene read ([`Bloom`]).
fn bloom_shape(patch: &FlowerPatch) -> Bloom {
    super::flower::bloom_of(patch.species)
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
    let tint = patch
        .and_then(|p| p.species.canopy_tint())
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(66, 132, 72));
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

/// Draw a single tree: a cast shadow, a tapering trunk with a lit and a shaded
/// side, a canopy massed from clumps of foliage — dark underneath, catching the
/// sun on the side facing it — and, when `patch` is blooming, a scatter of its
/// blossoms, appending anchors when `perch_scale` is set. `depth` (0 near, 1
/// far) washes the whole tree back into the haze, which is what makes the back
/// row read as distant rather than merely small.
#[allow(clippy::too_many_arguments)]
fn draw_one_tree(
    painter: &Painter,
    cx: f32,
    ground: f32,
    height: f32,
    canopy_r: f32,
    tint: Color32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
    depth: f32,
    perch_scale: Option<f32>,
    anchors: &mut Vec<Perch>,
) {
    let slant = air.slant();
    let back = |c: Color32| air.far(c, depth);
    let trunk_top = ground - height;
    if depth < 0.6 {
        air.cast_shadow(painter, pos2(cx, ground), canopy_r * 1.1, height);
    }

    // A trunk that tapers and leans a little, with the sunlit edge picked out
    // down one side — a plain rectangle is what makes a tree look stuck on.
    let bw = (canopy_r * 0.19).max(2.0);
    let tw = bw * 0.55;
    let lean = (rnd(seed, 500) - 0.5) * canopy_r * 0.25;
    let bark = Color32::from_rgb(92, 72, 56);
    painter.add(Shape::convex_polygon(
        vec![
            pos2(cx - bw, ground),
            pos2(cx - tw + lean, trunk_top),
            pos2(cx + tw + lean, trunk_top),
            pos2(cx + bw, ground),
        ],
        back(air.lit(bark, 0.15)),
        Stroke::NONE,
    ));
    if bw > 2.5 {
        let edge = cx + slant.signum() * (bw - tw * 0.4);
        painter.line_segment(
            [pos2(edge, ground), pos2(edge + lean, trunk_top)],
            Stroke::new((bw * 0.4).max(1.0), back(air.lit(bark, 0.85))),
        );
    }
    // A couple of limbs reaching up into the canopy.
    if canopy_r > 16.0 {
        for b in 0..3u32 {
            let f = 0.45 + 0.2 * b as f32;
            let from = pos2(cx + lean * f, ground - height * f);
            let dir = if b % 2 == 0 { -1.0 } else { 1.0 };
            let to = from
                + vec2(
                    dir * canopy_r * (0.35 + 0.3 * rnd(seed, b + 510)),
                    -height * 0.25,
                );
            painter.line_segment(
                [from, to],
                Stroke::new((bw * 0.45).max(1.0), back(air.lit(bark, 0.3))),
            );
        }
    }

    let canopy = pos2(cx + lean, trunk_top - canopy_r * 0.35);
    // The canopy is a volume of leaf clumps, not three flat tones stacked up.
    // Each clump is lit by where it sits in that volume — high and sunward is
    // bright, low and away is in the mass's own shade — so the light falls
    // across the tree continuously, and the clumps are drawn darkest-first so
    // the sunlit ones sit on top.
    let mass = back(air.lit(tint, 0.06));
    for i in 0..10u32 {
        let ang = rnd(seed, i + 600) * TAU;
        let d = rnd(seed, i + 640).sqrt() * canopy_r * 0.52;
        let c = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.66);
        let r = canopy_r * (0.40 + 0.22 * rnd(seed, i + 680));
        blob(
            painter,
            c,
            r * 1.15,
            r * 0.9,
            0.26,
            seed.wrapping_add(i * 31),
            mass,
        );
    }
    let mut clumps: Vec<(f32, Pos2, f32, u32)> = (0..34u32)
        .map(|i| {
            let ang = rnd(seed, i + 700) * TAU;
            let d = rnd(seed, i + 740).sqrt() * canopy_r * 0.78;
            let off = vec2(ang.cos() * d, ang.sin() * d * 0.68);
            let c = canopy + off;
            // How far this clump is turned toward the light: mostly upward,
            // partly toward whichever side the sun is on.
            let up = (-off.y / (canopy_r * 0.7)).clamp(-1.0, 1.0);
            let side = (off.x / (canopy_r * 0.8)).clamp(-1.0, 1.0) * slant;
            let n = ((up * 0.62 + side * 0.30 + 0.34) * (0.75 + 0.5 * rnd(seed, i + 780)))
                .clamp(0.0, 1.0);
            (n, c, canopy_r * (0.16 + 0.17 * rnd(seed, i + 820)), i)
        })
        .collect();
    clumps.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Where the foliage actually ended up, kept so the blossom can be hung on
    // it rather than scattered over the canopy's nominal circle. The clumps
    // reach only about three-quarters of `canopy_r` and are placed at random,
    // so blossom scattered over the full radius could — and did — come down on
    // bare sky past the edge of the leaves, reading as a flower attached to
    // nothing.
    //
    // This is indexed by each clump's own number, *not* by its position in
    // `clumps`, because `clumps` has just been sorted by how sunlit each one
    // is and that order changes as the sun crosses the sky. Indexing the
    // sorted order made every blossom jump to a different clump as the light
    // moved, and dragged the bees perched on them along with it.
    let mut foliage: Vec<(Pos2, f32)> = vec![(canopy, canopy_r * 0.16); clumps.len()];
    for &(_, c, r, i) in &clumps {
        foliage[i as usize] = (c, r);
    }
    for (n, c, r, i) in clumps {
        let leaf = vary(tint, (rnd(seed, i + 860) - 0.5) * 0.3);
        blob(
            painter,
            c,
            r * 1.25,
            r * 0.85,
            0.34,
            seed.wrapping_add(i * 71),
            back(air.lit(leaf, n)),
        );
        // A few picked-out leaves on the clumps the sun really reaches.
        if n > 0.72 && r > 5.0 {
            let hi = back(air.lit(leaf, 1.0));
            for k in 0..3u32 {
                let p = c + vec2(
                    (rnd(seed, i * 8 + k + 880) - 0.5) * r * 1.4 + slant * r * 0.3,
                    (rnd(seed, i * 8 + k + 920) - 0.5) * r * 0.9 - r * 0.3,
                );
                blob(
                    painter,
                    p,
                    r * 0.3,
                    r * 0.2,
                    0.4,
                    seed.wrapping_add(i * 8 + k),
                    hi,
                );
            }
        }
    }

    if let Some(patch) = patch.filter(|_| blooming) {
        let bloss = back(bloom_color(patch));
        let shape = bloom_shape(patch);
        let count = (10.0 + patch.density * 44.0) as u32;
        let r = (canopy_r * 0.075).max(1.2);
        for i in 0..count {
            // Hung on a leaf clump rather than scattered over the canopy. A
            // blossom sits on wood the leaves are already growing from, so
            // picking a clump and staying inside it is both the truer placement
            // and the one that cannot leave a flower floating in the sky.
            let pick = (rnd(seed, i + 160) * foliage.len() as f32) as usize;
            let (lc, lr) = foliage[pick.min(foliage.len() - 1)];
            let ang = rnd(seed, i + 200) * TAU;
            let d = rnd(seed, i + 300).sqrt() * lr * 0.85;
            let p = lc + vec2(ang.cos() * d, ang.sin() * d * 0.7);
            draw_blossom(painter, air, p, r, bloss, shape, seed.wrapping_add(i * 17));
            if let Some(scale) = perch_scale.filter(|_| i % 3 == 0) {
                anchors.push(Perch { pos: p, scale });
            }
        }
    }
}

/// A low, wide, thorny bramble: a tangled dark mound, arching canes with
/// thorns, and (when in bloom) pale mauve blossoms with the odd dark berry.
fn draw_bush(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
) -> Vec<Perch> {
    let cx = rect.center().x + (rnd(seed, 600) - 0.5) * rect.width() * 0.18;
    let ground = horizon;
    let bw = rect.width() * 0.55;
    let bh = rect.height() * 0.3;
    let centre = pos2(cx, ground - bh * 0.35);
    let slant = air.slant();

    // A few low thickets behind, washed back, so the bramble is part of a run
    // of scrub rather than a single mound dropped on bare ground.
    let far_leaf = Color32::from_rgb(46, 78, 50);
    for i in 0..7u32 {
        let x = rect.left() + rect.width() * rnd(seed, i + 610);
        let y = horizon + (rect.bottom() - horizon) * 0.06 * rnd(seed, i + 620);
        let r = bh * (0.18 + 0.14 * rnd(seed, i + 630));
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

    air.cast_shadow(painter, pos2(cx, ground), bw * 0.55, bh);

    // The mound, lit clump by clump: a bramble is a tangle of leaves at every
    // angle, so each clump takes its tone from where it sits on the mound
    // rather than from a flat pass over the whole thing.
    let leaf = Color32::from_rgb(66, 106, 62);
    for i in 0..12u32 {
        let a = rnd(seed, i + 200) * TAU;
        let d = rnd(seed, i + 230).sqrt();
        let c = centre + vec2(a.cos() * bw * 0.44 * d, a.sin() * bh * 0.5 * d);
        let r = bh * (0.26 + 0.16 * rnd(seed, i + 260));
        blob(
            painter,
            c,
            r * 1.5,
            r,
            0.26,
            seed.wrapping_add(i * 13),
            air.lit(leaf, 0.06),
        );
    }
    let mut clumps: Vec<(f32, Pos2, f32, u32)> = (0..80u32)
        .map(|i| {
            let a = rnd(seed, i + 300) * TAU;
            let d = rnd(seed, i + 340).sqrt();
            let off = vec2(a.cos() * bw * 0.52 * d, a.sin() * bh * 0.62 * d);
            let up = (-off.y / (bh * 0.6)).clamp(-1.0, 1.0);
            let side = (off.x / (bw * 0.5)).clamp(-1.0, 1.0) * slant;
            let n = ((up * 0.58 + side * 0.32 + 0.36) * (0.7 + 0.6 * rnd(seed, i + 380)))
                .clamp(0.0, 1.0);
            (n, centre + off, bh * (0.13 + 0.14 * rnd(seed, i + 420)), i)
        })
        .collect();
    clumps.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (n, c, r, i) in clumps {
        let tone = vary(leaf, (rnd(seed, i + 460) - 0.5) * 0.4);
        blob(
            painter,
            c,
            r * 1.45,
            r * 0.8,
            0.32,
            seed.wrapping_add(i * 29),
            air.lit(tone, n),
        );
    }

    // Arching canes with their thorns and a scatter of leaves, lit along the
    // top edge.
    let cane_col = air.lit(Color32::from_rgb(86, 62, 46), 0.75);
    let cane = Stroke::new(1.6, cane_col);
    for i in 0..11u32 {
        let x0 = cx - bw * 0.5 + bw * (i as f32 / 10.0) + (rnd(seed, i + 70) - 0.5) * 14.0;
        let base = pos2(x0, ground);
        let h = bh * (0.8 + 0.6 * rnd(seed, i + 90));
        let lean = (rnd(seed, i + 80) - 0.5) * 70.0;
        // Canes arch over rather than spiking straight out of the ground.
        let tip = draw_blade(painter, base, h, lean, 2.0, cane_col);
        let mid = pos2((base.x + tip.x) * 0.5, (base.y + tip.y) * 0.5);
        painter.line_segment([mid, mid + vec2(3.0, -3.0)], cane);
        painter.line_segment([mid, mid + vec2(-3.0, -3.0)], cane);
        // Leaves along the cane, so it reads as growth rather than wire.
        for k in 0..7u32 {
            let t = 0.28 + 0.11 * k as f32;
            let p = pos2(base.x + lean * t * t, base.y - h * t);
            let lr = bh * 0.035 * (0.7 + 0.7 * rnd(seed, i * 8 + k + 500));
            let dir = if (i + k) % 2 == 0 { -1.0 } else { 1.0 };
            blob(
                painter,
                p + vec2(dir * lr * 1.1, -lr * 0.3),
                lr * 1.4,
                lr * 0.8,
                0.3,
                seed.wrapping_add(i * 8 + k + 77),
                air.lit(leaf, 0.55 + 0.4 * rnd(seed, i * 8 + k + 540)),
            );
        }
    }

    let mut anchors = Vec::new();
    if let Some(patch) = patch.filter(|_| blooming) {
        let bloss = bloom_color(patch);
        let shape = bloom_shape(patch);
        let berry = Color32::from_rgb(48, 24, 58);
        let count = (16.0 + patch.density * 40.0) as u32;
        for i in 0..count {
            let a = rnd(seed, i + 120) * TAU;
            let d = rnd(seed, i + 140);
            let p = centre + vec2(a.cos() * bw * 0.5 * d, a.sin() * bh * 0.7 * d);
            // Blossoms low on the mound sit nearer the viewer.
            let near = ((p.y - centre.y) / bh + 0.5).clamp(0.0, 1.0);
            if i % 4 == 0 {
                let r = (bh * 0.055).max(2.0);
                painter.circle_filled(p, r, air.lit(berry, 0.25));
                // A wet little catchlight is what makes a berry read as a berry.
                painter.circle_filled(
                    p + vec2(slant * r * 0.35, -r * 0.35),
                    r * 0.3,
                    air.lit(Color32::from_rgb(170, 140, 190), 1.0),
                );
            } else {
                draw_blossom(
                    painter,
                    air,
                    p,
                    (bh * 0.055).max(1.8) * (0.8 + 0.4 * near),
                    bloss,
                    shape,
                    seed.wrapping_add(i * 23),
                );
                anchors.push(Perch {
                    pos: p,
                    scale: 0.85 + 0.25 * near,
                });
            }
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

/// A filled ellipse (egui has no primitive for one), used for the flatter
/// shapes of the watering hole — rock domes and lily pads read wrong as circles.
fn fill_ellipse(painter: &Painter, center: Pos2, rx: f32, ry: f32, fill: Color32) {
    let n = 20;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            pos2(center.x + a.cos() * rx, center.y + a.sin() * ry)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

/// A watering hole: still water under the sky, taking the sky's own colour at
/// the far shore and darkening toward the viewer, with a reedy far bank, a
/// glittering path of sun across the surface, and rocks and lily pads breaking
/// it. Bees gather water here (to cool the nest and thin their stores) rather
/// than nectar, so the perches — the rock tops and pads they alight on to drink
/// — are what the bees work; those points are returned as the anchors.
fn draw_water(painter: &Painter, rect: Rect, horizon: f32, seed: u32, air: &Air) -> Vec<Perch> {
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

    // Gentle ripple lines catching the light across the surface.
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

/// A spot a visitor can settle on — a blossom, a rock crown, a lily pad — and
/// how big a bee there is drawn, so bees on far trees and back rows read as
/// smaller (and a touch dimmer) than those on the nearest flowers.
#[derive(Clone, Copy)]
struct Perch {
    pos: Pos2,
    scale: f32,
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
        let legs = route.len();
        let mut dur = [(0.0f32, 0.0f32); 3];
        let mut cycle = 0.0;
        for (k, d) in dur.iter_mut().enumerate().take(legs) {
            let a = self.perches[route[k]].pos;
            let b = self.perches[route[(k + 1) % legs]].pos;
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
        let (mut perch, mut flying) = (self.perches[route[0]], 0.0);
        for (k, &(dwell, hop)) in dur.iter().enumerate().take(legs) {
            let cur = self.perches[route[k]];
            if t < dwell {
                perch = cur;
                break;
            }
            if t < dwell + hop {
                let nxt = self.perches[route[(k + 1) % legs]];
                let u = (t - dwell) / hop;
                let e = smoothstep(u);
                flying = (std::f32::consts::PI * u).sin();
                perch = Perch {
                    pos: cur.pos + (nxt.pos - cur.pos) * e - vec2(0.0, 12.0 * cur.scale * flying),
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

    /// Where a visitor is on a flight between `sky` and the spot it works,
    /// with `t` running from 0 (off-frame in the sky) to 1 (settled); a
    /// departure is the same flight played backwards. The bee swoops in on a
    /// curve, slowing as it comes, hangs a moment over its flower, then drops
    /// onto it — rather than sliding down a straight line at constant speed.
    /// Returns the position and the drawing scale.
    fn approach(&self, sky: Pos2, land: Spot, t: f32, seed: u64) -> (Pos2, f32) {
        const CRUISE: f32 = 0.72;
        const SKY_SCALE: f32 = 1.1;
        let hover = land.pos - vec2(0.0, 16.0 * land.scale);
        if t < CRUISE {
            let u = 1.0 - (1.0 - t / CRUISE).powi(2);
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
#[derive(Clone, Copy)]
struct Spot {
    pos: Pos2,
    scale: f32,
    flying: f32,
}

/// How a kind of visitor works a patch.
struct Gait {
    /// Range of seconds it sits on one flower.
    dwell: (f32, f32),
    /// How fast it hops between flowers, in px/s.
    speed: f32,
    /// Jitter while sitting and while hopping, in px.
    sit_buzz: f32,
    fly_buzz: f32,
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
};

/// Seconds one honeybee takes to fly into or out of the scene, on the wall
/// clock — the same at every game speed and however short the sim's leg.
///
/// Deliberately slower than a real bee, which would cross a patch this size in
/// a fraction of a second. This is the one place the scene trades life for
/// legibility: an arrival is a thing the player is meant to *see* happen, and
/// at a bee's true speed it is a streak that is over before the eye finds it.
/// She is decelerating, circling and choosing a flower over this stretch, all
/// of which real bees do — it is the whole glide that is stretched, not her
/// cruising speed misreported.
const FLIGHT_SECS: f32 = 6.0;

/// Seconds a bee keeps working the blossom after it has finished landing,
/// before the scene will start flying it out again.
///
/// The simulation and the scene keep different clocks. A forager's real stay is
/// counted in game ticks — typically about one load of nectar, after which the
/// blossom runs dry and it heads home — while the flight in and out is a fixed
/// stretch of wall time. At 1x a typical stay is around five seconds, already
/// shorter than the twelve the two flights can want, and every faster speed
/// divides it again until at 16x it is a third of a second. Left alone the
/// scene is told to fly a bee out before it has finished flying in, so nothing
/// ever settles and the patch flickers.
///
/// So the scene lets a bee linger: once the simulation is done with it, it
/// stays on its blossom until it has had this long settled, and only then
/// leaves. Arrivals and departures become occasional and unhurried at any game
/// speed, and because the wait is measured from the moment it touches down, a
/// bee is always fully landed before it departs.
const MIN_STAY: f32 = 10.0;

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
    /// Wall time it touches down, after which [`MIN_STAY`] has to pass before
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
/// its time climbing out of view.
#[derive(Clone, Default)]
struct Flights {
    tile: Option<(i32, i32)>,
    last: f64,
    visits: HashMap<u64, Visit>,
    shown: usize,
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
    ) {
        // A fresh look at the tile (switched tile, or reopened the scene) seats
        // the bees already working it rather than flying them all in.
        let fresh = self.tile != Some(tile) || now - self.last > 0.5;
        if fresh {
            *self = Flights {
                tile: Some(tile),
                ..Default::default()
            };
        }
        self.last = now;
        let total = FLIGHT_SECS;

        let mut here = HashSet::new();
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
            if secs <= FLIGHT_SECS {
                let behind = if fresh {
                    (FLIGHT_SECS - secs) as f64
                } else {
                    0.0
                };
                add(self, seed, Some(now - behind));
            }
        }
        let mut gone = 0;
        self.visits.retain(|seed, v| {
            // The simulation is done with it, but it lingers on the blossom
            // until it has had its stay — which also means it has landed.
            let settled_for = now - v.settled_at;
            if !here.contains(seed) && v.leave_at.is_none() && settled_for >= MIN_STAY as f64 {
                v.leave_at = Some(now);
            }
            let done = v.leave_at.is_some_and(|l| now - l > total as f64);
            gone += (done && v.shown) as usize;
            !done
        });
        self.shown -= gone;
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
    let mut mesh = egui::Mesh::default();
    for (&seed, v) in flights.visits.iter().filter(|(_, v)| v.shown) {
        let progress = |start: f64| ((now - start) as f32 / FLIGHT_SECS).clamp(0.0, 1.0);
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
                // She is down before she may leave (see `MIN_STAY`), so a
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
fn nearby_blossoms(perches: &[Perch], home: usize) -> Vec<usize> {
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
mod tests {
    use super::*;

    const TILE: (i32, i32) = (3, 4);

    fn update(f: &mut Flights, now: f64, resting: &[u64], inbound: &[(f32, u64)]) {
        f.update(TILE, now, resting, inbound, &HashMap::new());
    }

    /// Paint one frame headlessly and hand back the shapes it produced.
    fn frame(draw: impl FnMut(&Painter)) -> Vec<egui::Shape> {
        let mut draw = draw;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| draw(ui.painter()));
        out.shapes.into_iter().map(|c| c.shape).collect()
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
        f.update(TILE, 0.0, &[5], &[], &loads);
        assert_eq!(f.visits[&5].pollen_from, Some(Species::WhiteClover));
        let (r, g, b) = crate::pollen::species_hue(Species::WhiteClover);
        assert_eq!(
            super::super::pollen_tint(f.visits[&5].pollen_from),
            Color32::from_rgb(r, g, b),
            "clover pollen is brown, not orange"
        );
        // The flow is remembered while she sits, so she does not change colour
        // on the blossom when the simulation stops reporting her load.
        f.update(TILE, 0.1, &[5], &[], &HashMap::new());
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
        step_to(&mut f, MIN_STAY as f64 - 0.2, &mut now);
        assert_eq!(f.visits[&7].leave_at, None);
        step_to(&mut f, MIN_STAY as f64 + 0.2, &mut now);
        let left = f.visits[&7]
            .leave_at
            .expect("the stay is over, so it flies out");
        // Only then does it spend the wall clock flying out.
        let total = FLIGHT_SECS as f64;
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
                    let landed = arrived + FLIGHT_SECS as f64;
                    assert!(left >= landed, "left at {left} but only lands at {landed}");
                    return;
                }
            }
        }
        panic!("the bee never left");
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
    /// where the figure in [`AIR_STEPS`]'s own documentation comes from, so it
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

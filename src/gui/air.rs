//! The light every painted scene is coloured through, and the low-level
//! painting primitives that go with it.
//!
//! This module holds no scene and knows about no plant, hive or tile. It is
//! the answer to one question: *what colour is this surface, at this hour, at
//! this distance, turned this far toward the sun?* [`Air`] works out where the
//! sun stands from the clock and what colour it and the sky are, and every
//! shape a scene draws is coloured through it: faces turned toward the sun
//! take its warm key, faces turned away take the sky's cool fill, and distance
//! washes colour out toward the haze on the horizon. That single, shared light
//! — rather than flat fills of each thing's own colour — is what keeps a scene
//! from reading as a cartoon.
//!
//! It was lifted out of [`super::forage`] unchanged, so that the apiary yard
//! could be lit by the same light as the forage view of the tile it stands on.
//! The player steps between those two views many times an hour and they are
//! the same world at the same minute; two light models cannot be made to agree
//! by hand across a day/night cycle and nine sky states, and any divergence
//! reads as a rendering bug because it is one.
//!
//! The colour helpers ([`gain`], [`sat`], [`desat`], [`vary`], [`tint`],
//! [`shade`]) and the shape primitives ([`blob`], [`fill_ellipse`],
//! [`fill_ellipse_rot`], [`glow`], [`draw_blade`], [`vertical_gradient`]) came
//! with it because [`Air`] is built out of the first group and the second group
//! is what anything lit by an [`Air`] is drawn with. Splitting them from the
//! light would mean a caller importing two modules to draw one leaf.

use std::f32::consts::TAU;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use super::palette::lerp;

/// Cheap deterministic hash of `n` into `0.0..1.0`.
pub(super) fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(2_654_435_761);
    x ^= x >> 15;
    x = x.wrapping_mul(2_246_822_519);
    x ^= x >> 13;
    (x as f32) / (u32::MAX as f32)
}

/// A stable pseudo-random `0.0..1.0` for stream `i` of a scene seeded by `seed`,
/// so a tile's plant looks the same every frame while differing tile to tile.
pub(super) fn rnd(seed: u32, i: u32) -> f32 {
    hash01(seed.wrapping_add(i.wrapping_mul(2_654_435_761)))
}

/// Scale a colour's brightness.
pub(super) fn gain(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(g(c.r()), g(c.g()), g(c.b()))
}

/// Drain `t` of a colour's saturation, pulling it toward its own brightness.
pub(super) fn desat(c: Color32, t: f32) -> Color32 {
    let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let f = |x: u8| (x as f32 + (y - x as f32) * t.clamp(0.0, 1.0)).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Push `t` more saturation into a colour, away from its own brightness.
pub(super) fn sat(c: Color32, t: f32) -> Color32 {
    let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    let f = |x: u8| (x as f32 + (x as f32 - y) * t.max(0.0)).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Nudge a colour's brightness by `k` (-1..1), used to vary one nominal colour
/// — a species' blossom, say — over the many shapes drawn in it, so a mass of
/// them reads as a mass of separate flowers rather than one printed tint.
pub(super) fn vary(c: Color32, k: f32) -> Color32 {
    gain(c, (1.0 + k * 0.3).max(0.0))
}

/// The neutral mid-grey [`tint`] measures a light's colour against: a light of
/// about this brightness leaves a surface's own colour alone.
pub(super) const NEUTRAL: f32 = 186.0;

/// Tint `c` with the colour of the light falling on it — a soft multiply about
/// [`NEUTRAL`], so warm light warms a surface rather than washing it out.
pub(super) fn tint(c: Color32, light: Color32, amount: f32) -> Color32 {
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
pub(super) fn shade(c: Color32, light: f32) -> Color32 {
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
pub(super) struct Air {
    /// Ambient daylight, 0 (night) .. 1 (noon).
    pub(super) light: f32,
    /// Where the sun stands across the frame, 0 (left) .. 1 (right).
    pub(super) sun_x: f32,
    /// How high it stands, 0 (on the horizon) .. 1 (overhead).
    pub(super) sun_h: f32,
    /// How golden the light is: 1 near sunrise and sunset, 0 at noon.
    pub(super) warmth: f32,
    /// The colour of direct sun striking a surface.
    pub(super) key: Color32,
    /// The colour of the skylight that fills the shadows.
    pub(super) fill: Color32,
    /// The sky at the horizon — what distance washes everything toward.
    pub(super) haze: Color32,
    /// The sky overhead.
    pub(super) zenith: Color32,
    /// Signed sun elevation, -1 (midnight) .. 1 (noon). Stays continuous
    /// through sunset, unlike `light`.
    pub(super) elev: f32,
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
pub(super) const AIR_STEPS: f32 = 256.0;

/// The axis the ambient light is stepped along.
///
/// Not the light itself: it reaches the picture through `light^0.6` in
/// `Air::lit` and `light^0.55` in `shade`, both of which are vertical at zero,
/// so even steps in `light` would be coarse steps in the colour at first light
/// and wastefully fine at noon. Stepping the steeper of the two powers evenly
/// makes the *colour* move evenly instead.
pub(super) const LIGHT_AXIS: f32 = 0.55;

/// An [`Air`] boiled down to what a cache key needs: the continuous quantities
/// as whole steps, and the four lights as the 8-bit colours they already are.
///
/// Only the fields the *static* scene reads are here. `elev` and `warmth` are
/// not, because nothing outside [`draw_sky`] — which is animated and never
/// cached — looks at them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct AirKey {
    pub(super) light: u32,
    pub(super) sun_x: u32,
    pub(super) sun_h: u32,
    pub(super) key: [u8; 4],
    pub(super) fill: [u8; 4],
    pub(super) haze: [u8; 4],
    pub(super) zenith: [u8; 4],
}

impl Air {
    /// Work out the hour's light from the clock: `light` is the ambient level,
    /// `time_of_day` (0..1) says which side of noon we are on and `elevation`
    /// (-1..1) how high the sun is.
    pub(super) fn new(light: f32, time_of_day: f32, elevation: f32) -> Self {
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
    /// The returned `Air` is the one the **cached** scene is drawn with, not
    /// merely the one it is keyed on. Keying on a rounded value and drawing
    /// with the exact one is how a cache quietly starts serving the wrong
    /// picture: the key says two frames are the same when the drawing would not
    /// have been. Rounding first and drawing from the rounded value makes the
    /// key's claim true by construction.
    ///
    /// # What the stepping costs, and where it must not be paid
    ///
    /// The price is a light that advances in steps, and [`AIR_STEPS`] is chosen
    /// so that those steps are under half of one colour level. That reasoning
    /// holds for *colour*, which is all this was ever measured against, and it
    /// does not carry over to anything that reads `sun_x` or `sun_h` as a
    /// **position**. A step invisible in colour is plainly visible in geometry,
    /// because a position step is counted in pixels rather than in colour
    /// levels: `sun_x` spans 0.88 of the frame in about half a game-day, so it
    /// crosses some 225 of the 256 buckets in ~1000 ticks — a jump every ~4.4
    /// ticks, each of 1/256 of the width, which is ~4.7 px on a 1200 px scene.
    /// That is exactly what was reported as the sun and moon stepping across
    /// the sky.
    ///
    /// The answer is not a finer [`AIR_STEPS`] — that doc comment has already
    /// measured what finer buys for colour, which is nothing — but to keep this
    /// for the cached colour work and the key, and to draw the discs from the
    /// continuous light instead. [`sky_air`] is that light, and [`draw_sky`],
    /// which is never cached, is the only thing that gets it.
    pub(super) fn snapped(self) -> (Self, AirKey) {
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
    pub(super) fn lit(&self, base: Color32, n: f32) -> Color32 {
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
    pub(super) fn far(&self, c: Color32, depth: f32) -> Color32 {
        let d = depth.clamp(0.0, 1.0);
        lerp(desat(c, 0.42 * d), self.haze, 0.68 * d * d)
    }

    /// Which way, and how strongly, light falls across the frame: positive x is
    /// lit from the left. Highlights are offset along this and shadows against.
    pub(super) fn slant(&self) -> f32 {
        (self.sun_x - 0.5) * -2.0
    }

    /// Lay a cast shadow on the ground beneath something `w` wide standing at
    /// `foot`, stretched away from the sun and longer as the sun sinks. Built
    /// from a few stacked passes so its edge is soft — one hard ellipse reads
    /// as a sticker lying on the grass.
    pub(super) fn cast_shadow(&self, painter: &Painter, foot: Pos2, w: f32, h: f32) {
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
pub(super) fn vertical_gradient(painter: &Painter, rect: Rect, stops: &[(f32, Color32)]) {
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
pub(super) fn blob(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    wobble: f32,
    seed: u32,
    fill: Color32,
) {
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
pub(super) fn fill_ellipse_rot(
    painter: &Painter,
    c: Pos2,
    rx: f32,
    ry: f32,
    angle: f32,
    fill: Color32,
) {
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
pub(super) fn glow(painter: &Painter, c: Pos2, r: f32, col: Color32, alpha: f32) {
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
pub(super) fn draw_blade(
    painter: &Painter,
    base: Pos2,
    h: f32,
    lean: f32,
    w: f32,
    col: Color32,
) -> Pos2 {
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

/// A filled ellipse (egui has no primitive for one), used for the flatter
/// shapes of the watering hole — rock domes and lily pads read wrong as circles.
pub(super) fn fill_ellipse(painter: &Painter, center: Pos2, rx: f32, ry: f32, fill: Color32) {
    let n = 20;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            pos2(center.x + a.cos() * rx, center.y + a.sin() * ry)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

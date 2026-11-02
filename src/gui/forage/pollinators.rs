//! The other pollinators working a Tasmanian patch: native bees, the naturalised
//! bumblebee, hoverflies and butterflies. They come and go one at a time, in
//! numbers and kinds set by the month, the temperature, the weather and how
//! thick the bloom is. They are purely cosmetic: the simulation never sees them
//! and they take no nectar or pollen.

use egui::{Color32, Painter, Pos2, Stroke, vec2};

use crate::sim::time::{Month, RainKind, Sky};

use super::{Air, Gait, Stage, blob, facing, fill_ellipse, fill_ellipse_rot, h};

/// The conditions on the tile this frame.
pub(super) struct Mood {
    pub month: Month,
    /// Air temperature, °C.
    pub temp: f32,
    pub sky: Sky,
    /// Daylight, 0 (night) to 1 (midday).
    pub light: f32,
    /// How thick the bloom is, 0..1.
    pub density: f32,
}

enum Look {
    /// A bee seen side-on: thorax, abdomen with an optional pale band, an
    /// optional coloured tail and face, and an optional fuzzy halo.
    Bee { colors: BeeColors, fuzzy: bool },
    /// A hoverfly: a flat, yellow-and-black barred abdomen under clear wings
    /// held out flat. Hovers over its flowers rather than landing on them.
    Hoverfly,
    /// A butterfly seen face-on, its wings opening and closing.
    Butterfly {
        fore: Color32,
        hind: Color32,
        mark: Color32,
    },
}

struct BeeColors {
    thorax: Color32,
    abdomen: Color32,
    band: Option<Color32>,
    tail: Option<Color32>,
    face: Option<Color32>,
}

struct Species {
    /// How active the species is in each month, January to December, 0..1.
    season: [f32; 12],
    /// Air temperature (°C) at which it starts flying; it is fully active a few
    /// degrees above.
    warm: f32,
    /// How common it is next to the others.
    common: f32,
    /// Drawing size next to a honeybee.
    size: f32,
    look: Look,
    gait: Gait,
}

const SOLITARY: Gait = Gait {
    dwell: (1.2, 4.0),
    speed: 90.0,
    sit_buzz: 1.0,
    fly_buzz: 3.5,
    lift: 12.0,
};
const BUMBLE: Gait = Gait {
    dwell: (0.8, 2.5),
    speed: 80.0,
    sit_buzz: 1.5,
    fly_buzz: 4.5,
    lift: 12.0,
};
const HOVER: Gait = Gait {
    dwell: (1.5, 4.0),
    speed: 260.0,
    sit_buzz: 0.8,
    fly_buzz: 2.0,
    lift: 12.0,
};
const FLUTTER: Gait = Gait {
    dwell: (3.0, 8.0),
    speed: 45.0,
    sit_buzz: 0.3,
    fly_buzz: 6.0,
    lift: 12.0,
};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Pollinators found on Tasmanian blossom, with their flight seasons
/// (southern hemisphere: summer is December to February).
const SPECIES: [Species; 10] = [
    // Buff-tailed bumblebee (Bombus terrestris): naturalised since the 1990s,
    // big and fuzzy, and out on all but the coldest days of the year.
    Species {
        season: [
            0.8, 0.8, 0.7, 0.5, 0.3, 0.15, 0.15, 0.35, 0.7, 0.9, 1.0, 0.9,
        ],
        warm: 7.0,
        common: 0.8,
        size: 1.5,
        look: Look::Bee {
            colors: BeeColors {
                thorax: rgb(26, 24, 22),
                abdomen: rgb(26, 24, 22),
                band: Some(rgb(232, 192, 64)),
                tail: Some(rgb(236, 230, 214)),
                face: None,
            },
            fuzzy: true,
        },
        gait: BUMBLE,
    },
    // Furrow bees (Lasioglossum): small, dark and the commonest native bees,
    // busy through the warm months.
    Species {
        season: [
            1.0, 0.9, 0.7, 0.35, 0.05, 0.0, 0.0, 0.05, 0.35, 0.7, 0.9, 1.0,
        ],
        warm: 13.0,
        common: 1.0,
        size: 0.75,
        look: Look::Bee {
            colors: BeeColors {
                thorax: rgb(40, 34, 30),
                abdomen: rgb(56, 42, 34),
                band: Some(rgb(190, 172, 140)),
                tail: None,
                face: None,
            },
            fuzzy: false,
        },
        gait: SOLITARY,
    },
    // Masked bees (Hylaeus): slender, black and nearly hairless, with a
    // yellow face; a high-summer bee.
    Species {
        season: [1.0, 0.9, 0.6, 0.2, 0.0, 0.0, 0.0, 0.0, 0.1, 0.4, 0.8, 1.0],
        warm: 15.0,
        common: 0.6,
        size: 0.7,
        look: Look::Bee {
            colors: BeeColors {
                thorax: rgb(20, 20, 22),
                abdomen: rgb(26, 26, 28),
                band: None,
                tail: None,
                face: Some(rgb(240, 208, 60)),
            },
            fuzzy: false,
        },
        gait: SOLITARY,
    },
    // Plaster bees (Leioproctus): furry grey-brown bees of spring and early
    // summer.
    Species {
        season: [0.3, 0.2, 0.1, 0.05, 0.0, 0.0, 0.0, 0.2, 0.8, 1.0, 0.8, 0.5],
        warm: 11.0,
        common: 0.7,
        size: 0.95,
        look: Look::Bee {
            colors: BeeColors {
                thorax: rgb(124, 108, 88),
                abdomen: rgb(72, 62, 52),
                band: Some(rgb(204, 194, 174)),
                tail: None,
                face: None,
            },
            fuzzy: true,
        },
        gait: SOLITARY,
    },
    // Hoverflies (Melangyna, Simosyrphus): wasp-barred flies that hang in the
    // air over the flowers, active from spring right into autumn.
    Species {
        season: [0.8, 0.8, 0.8, 0.6, 0.35, 0.15, 0.1, 0.3, 0.7, 0.9, 0.9, 0.8],
        warm: 10.0,
        common: 0.9,
        size: 0.9,
        look: Look::Hoverfly,
        gait: HOVER,
    },
    // Common brown (Heteronympha merope): the classic late-summer butterfly,
    // orange-brown with dark eyespots.
    Species {
        season: [1.0, 1.0, 0.9, 0.4, 0.05, 0.0, 0.0, 0.0, 0.0, 0.05, 0.2, 0.6],
        warm: 15.0,
        common: 0.8,
        size: 1.6,
        look: Look::Butterfly {
            fore: rgb(178, 112, 52),
            hind: rgb(152, 94, 46),
            mark: rgb(30, 24, 20),
        },
        gait: FLUTTER,
    },
    // Macleay's swallowtail (Graphium macleayanus): pale green and black, a
    // spring-to-summer visitor and never common.
    Species {
        season: [0.8, 0.6, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.5, 0.9, 1.0],
        warm: 16.0,
        common: 0.25,
        size: 1.8,
        look: Look::Butterfly {
            fore: rgb(156, 206, 152),
            hind: rgb(132, 190, 140),
            mark: rgb(22, 22, 22),
        },
        gait: FLUTTER,
    },
    // Yellow admiral (Vanessa itea): dark wings with a yellow band, about for
    // much of the year.
    Species {
        season: [0.6, 0.6, 0.7, 0.6, 0.3, 0.1, 0.1, 0.3, 0.6, 0.7, 0.6, 0.6],
        warm: 13.0,
        common: 0.35,
        size: 1.5,
        look: Look::Butterfly {
            fore: rgb(44, 34, 30),
            hind: rgb(150, 82, 50),
            mark: rgb(236, 202, 72),
        },
        gait: FLUTTER,
    },
    // Australian painted lady (Vanessa kershawi): orange with black tips, most
    // plentiful in spring.
    Species {
        season: [0.4, 0.3, 0.4, 0.3, 0.1, 0.0, 0.0, 0.2, 0.7, 1.0, 0.8, 0.5],
        warm: 13.0,
        common: 0.35,
        size: 1.5,
        look: Look::Butterfly {
            fore: rgb(226, 132, 60),
            hind: rgb(210, 120, 60),
            mark: rgb(30, 26, 24),
        },
        gait: FLUTTER,
    },
    // Cabbage white (Pieris rapae): naturalised and everywhere from spring to
    // autumn.
    Species {
        season: [0.9, 0.9, 0.8, 0.5, 0.2, 0.0, 0.0, 0.1, 0.5, 0.8, 0.9, 0.9],
        warm: 13.0,
        common: 0.6,
        size: 1.3,
        look: Look::Butterfly {
            fore: rgb(242, 242, 234),
            hind: rgb(236, 236, 226),
            mark: rgb(40, 40, 40),
        },
        gait: FLUTTER,
    },
];

/// Visitor slots in the scene, each hosting one visitor at a time.
const SLOTS: u64 = 14;

/// How the weather holds visitors back, 0 (none fly) to 1.
fn weather_factor(sky: Sky) -> f32 {
    if sky.rain_kind() != RainKind::None {
        return 0.0;
    }
    match sky {
        Sky::Clear => 1.0,
        Sky::Cloudy | Sky::Heatwave => 0.7,
        Sky::Windy => 0.45,
        Sky::Fog => 0.35,
        Sky::Drizzle | Sky::Rain | Sky::Snow | Sky::Thunderstorm => 0.0,
    }
}

/// Draw the pollinators visiting the patch this frame.
///
/// Each slot runs its own cycle of 18–36 seconds: empty for a moment, then a
/// visitor flies in, works the flowers, and flies off again. Whether a cycle
/// gets a visitor at all, and which species, is drawn from the conditions, so
/// a warm summer afternoon over a thick bloom is busy with butterflies and
/// native bees while a cool spring morning brings only the odd bumblebee.
pub(super) fn draw(painter: &Painter, stage: &Stage, mood: &Mood, seed: u32) {
    let weather = weather_factor(mood.sky);
    let day = ((mood.light - 0.05) / 0.25).clamp(0.0, 1.0);
    if weather <= 0.0 || day <= 0.0 {
        return;
    }
    let month = mood.month as usize;
    let weights: Vec<f32> = SPECIES
        .iter()
        .map(|s| s.season[month] * ((mood.temp - s.warm) / 4.0).clamp(0.0, 1.0) * s.common)
        .collect();
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return;
    }
    let busy = (0.2 + 0.8 * mood.density) * weather * day * (1.0 - (-total).exp());

    for slot in 0..SLOTS {
        let slot_seed = ((seed as u64) << 24) ^ slot.wrapping_mul(0xD1B5_4A32_D192_ED03);
        let period = 18.0 + 18.0 * h(slot_seed, 1);
        let cycles = (stage.time + h(slot_seed, 2) * period) / period;
        let f = cycles.fract();
        let visit = slot_seed ^ (cycles.floor() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        if h(visit, 3) >= busy || !(0.05..0.9).contains(&f) {
            continue;
        }
        let mut pick = h(visit, 4) * total;
        let Some(sp) = SPECIES.iter().zip(&weights).find_map(|(s, &w)| {
            pick -= w;
            (pick < 0.0 && w > 0.0).then_some(s)
        }) else {
            continue;
        };

        let mut spot = stage.wander(visit, &sp.gait);
        if matches!(sp.look, Look::Hoverfly) {
            spot.pos.y -= 14.0 * spot.scale;
        }
        // How far along a flight, and how far ahead in its round, to look to
        // see which way a visitor is travelling.
        const LOOK: f32 = 0.02;
        const LOOK_SECS: f32 = 0.08;
        // Fly in, work the flowers, fly off: each leg a slice of the cycle.
        // `ahead` is where it will be a moment later, which is what it is
        // facing: every one of these used to be drawn facing left whatever it
        // was doing, so half of them flew backwards.
        let (pos, scale, airborne, ahead) = if f < 0.2 {
            let t = (f - 0.05) / 0.15;
            let sky = stage.sky_pt(visit);
            let (p, s) = stage.approach(sky, spot, t, visit);
            let (q, _) = stage.approach(sky, spot, (t + LOOK).min(1.0), visit);
            (p, s, 1.0 - t.powi(4), q.x - p.x)
        } else if f < 0.75 {
            // Working the patch: it faces along the hop it is making, and a
            // settled one — whose only motion is its own buzz — picks a side
            // and keeps it.
            let next = stage.wander_at(visit, &sp.gait, stage.time + LOOK_SECS);
            (spot.pos, spot.scale, spot.flying, next.pos.x - spot.pos.x)
        } else {
            let t = (f - 0.75) / 0.15;
            let away = visit ^ 0x5151_5151;
            let sky = stage.sky_pt(away);
            let (p, s) = stage.approach(sky, spot, 1.0 - t, away);
            // Played backwards, so a little earlier along the path is ahead.
            let (q, _) = stage.approach(sky, spot, (1.0 - t - LOOK).max(0.0), away);
            (p, s, 1.0 - (1.0 - t).powi(4), q.x - p.x)
        };
        // The drawings below are built facing left, so `dir` is -1 when the
        // visitor is going the way it was drawn and 1 when it must be mirrored.
        let dir = -facing(ahead, visit);
        let ph = h(visit, 5) * 100.0;
        // Small, far-off visitors sit back in the haze with everything else.
        let dim = (1.0 - scale.min(1.0)) * 0.35;
        let air = &stage.air;
        let size = scale * sp.size;
        match &sp.look {
            Look::Bee { colors, fuzzy } => {
                draw_native_bee(
                    painter,
                    pos,
                    size,
                    dir,
                    colors,
                    *fuzzy,
                    stage.time + ph,
                    air,
                    dim,
                );
            }
            Look::Hoverfly => draw_hoverfly(painter, pos, size, dir, stage.time + ph, air, dim),
            Look::Butterfly { fore, hind, mark } => {
                // Butterflies bob up and down on the wing.
                let bob = (stage.time * 6.0 + ph).sin() * 5.0 * scale * airborne;
                let flap = if airborne > 0.2 {
                    (stage.time * 14.0 + ph).sin().abs()
                } else {
                    // Basking on a flower, slowly opening and closing.
                    0.35 + 0.65 * (stage.time * 1.6 + ph).sin().abs()
                };
                draw_butterfly(
                    painter,
                    pos + vec2(0.0, bob),
                    size,
                    flap,
                    [*fore, *hind, *mark],
                    air,
                    dim,
                );
            }
        }
    }
}

/// One native (or naturalised) bee seen side-on. `dir` mirrors her: the body
/// below is built nose-left, so `-1` draws her as laid out and `1` turns her
/// round to face the way she is actually flying.
#[allow(clippy::too_many_arguments)]
fn draw_native_bee(
    painter: &Painter,
    p: Pos2,
    s: f32,
    dir: f32,
    c: &BeeColors,
    fuzzy: bool,
    t: f32,
    air: &Air,
    dim: f32,
) {
    let tone = |col: Color32, n: f32| air.far(air.lit(col, n), dim);
    // Everything fore-and-aft goes through here, so turning her round is one
    // sign change rather than a mirrored copy of the drawing.
    let at = |x: f32, y: f32| p + vec2(x * dir.signum(), y) * s;
    let wing = {
        let w = tone(Color32::from_rgb(232, 240, 252), 0.9);
        Color32::from_rgba_unmultiplied(w.r(), w.g(), w.b(), 110)
    };
    let flick = ((t * 24.0).sin() * 1.4).abs() + 1.2;
    let head = at(-2.6, -0.2);
    let thorax = at(-1.2, -0.3);
    let abdomen = at(1.2, 0.3);
    if fuzzy {
        // The pile round a bumblebee catches the light as a halo, so it is laid
        // down lit rather than as a dimmed copy of the body.
        let halo = tone(c.thorax, 0.8).gamma_multiply(0.5);
        painter.circle_filled(thorax, 2.7 * s, halo);
        painter.circle_filled(abdomen, 3.1 * s, halo);
    }
    fill_ellipse_rot(
        painter,
        thorax + vec2(0.4 * s * dir.signum(), -2.1 * s),
        flick * 1.6 * s,
        flick * 0.5 * s,
        -0.5 * dir.signum(),
        wing,
    );
    // The abdomen is a tapering body lit from above, not a flat disc.
    fill_ellipse(painter, abdomen, 2.4 * s, 1.8 * s, tone(c.abdomen, 0.25));
    fill_ellipse(
        painter,
        abdomen + vec2(0.0, -0.5 * s),
        2.1 * s,
        1.1 * s,
        tone(c.abdomen, 0.85),
    );
    if let Some(band) = c.band {
        painter.line_segment(
            [abdomen + vec2(0.0, -1.7) * s, abdomen + vec2(0.0, 1.7) * s],
            Stroke::new(0.9 * s, tone(band, 0.7)),
        );
    }
    if let Some(tail) = c.tail {
        painter.circle_filled(
            abdomen + vec2(1.8 * dir.signum(), 0.1) * s,
            1.1 * s,
            tone(tail, 0.6),
        );
    }
    painter.circle_filled(thorax, 1.6 * s, tone(c.thorax, 0.3));
    painter.circle_filled(thorax + vec2(0.0, -0.5 * s), 1.2 * s, tone(c.thorax, 0.9));
    painter.circle_filled(head, 1.1 * s, tone(c.face.unwrap_or(c.thorax), 0.5));
    painter.circle_filled(
        head + vec2(-0.3 * dir.signum(), -0.3) * s,
        0.45 * s,
        tone(Color32::from_rgb(18, 16, 20), 0.2),
    );
}

/// A hoverfly seen side-on, mirrored by `dir` like the native bees: it is
/// built nose-left, so `1` turns it round to face the way it is going.
fn draw_hoverfly(painter: &Painter, p: Pos2, s: f32, dir: f32, t: f32, air: &Air, dim: f32) {
    let tone = |col: Color32, n: f32| air.far(air.lit(col, n), dim);
    let at = |x: f32, y: f32| p + vec2(x * dir.signum(), y) * s;
    let wing = {
        let w = tone(Color32::from_rgb(228, 238, 252), 0.95);
        Color32::from_rgba_unmultiplied(w.r(), w.g(), w.b(), 95)
    };
    let blur = 2.6 + (t * 40.0).sin().abs() * 0.8;
    // Wings held out flat to either side, a blur as it hovers.
    fill_ellipse(painter, at(-0.6, -1.6), blur * s, 1.0 * s, wing);
    fill_ellipse(painter, at(1.2, -1.6), blur * s, 1.0 * s, wing);
    let yellow = tone(Color32::from_rgb(238, 196, 52), 0.3);
    let yellow_lit = tone(Color32::from_rgb(238, 196, 52), 0.95);
    let black = tone(Color32::from_rgb(28, 24, 18), 0.3);
    fill_ellipse(painter, at(1.4, 0.2), 2.6 * s, 1.3 * s, yellow);
    fill_ellipse(painter, at(1.4, -0.2), 2.3 * s, 0.7 * s, yellow_lit);
    for dx in [0.5, 1.7, 2.9] {
        let x = at(dx, 0.2);
        painter.line_segment(
            [x + vec2(0.0, -1.2 * s), x + vec2(0.0, 1.2 * s)],
            Stroke::new(0.6 * s, black),
        );
    }
    painter.circle_filled(at(-1.2, 0.0), 1.4 * s, black);
    painter.circle_filled(
        at(-1.2, 0.0) + vec2(0.0, -0.5 * s),
        1.0 * s,
        tone(Color32::from_rgb(28, 24, 18), 0.9),
    );
    painter.circle_filled(
        at(-2.6, 0.0),
        1.0 * s,
        tone(Color32::from_rgb(140, 50, 36), 0.6),
    );
}

/// A butterfly face-on: wings spread to `flap` (0 closed edge-on, 1 fully
/// open), each pair a fore and hind wing with a dark tip or eyespot marking.
fn draw_butterfly(
    painter: &Painter,
    p: Pos2,
    s: f32,
    flap: f32,
    wings: [Color32; 3],
    air: &Air,
    dim: f32,
) {
    let tone = |col: Color32, n: f32| air.far(air.lit(col, n), dim);
    let [fore, hind, mark] = wings;
    let open = flap.clamp(0.08, 1.0);
    let slant = air.slant();
    for side in [-1.0f32, 1.0] {
        // One wing is turned toward the light and the other away from it; a
        // matched pair of identical fills is what made these read as cut paper.
        let n = 0.5 + 0.45 * side * slant.clamp(-1.0, 1.0);
        let fx = (3.0 * s * open).max(0.6);
        let hx = (2.4 * s * open).max(0.5);
        // Scalloped rather than elliptical: a butterfly's outline is its shape.
        blob(
            painter,
            p + vec2(side * fx, -1.8 * s),
            fx,
            3.2 * s,
            0.16,
            11 + side as u32,
            tone(fore, n),
        );
        blob(
            painter,
            p + vec2(side * hx, 2.2 * s),
            hx,
            2.3 * s,
            0.22,
            23 + side as u32,
            tone(hind, n * 0.8),
        );
        if open > 0.3 {
            let m = tone(mark, n);
            painter.circle_filled(p + vec2(side * fx * 1.5, -3.0 * s), 0.9 * s * open, m);
            // A faint vein or two, which is most of what reads as "wing".
            for k in 0..2 {
                let y = -2.6 + k as f32 * 1.6;
                painter.line_segment(
                    [
                        p + vec2(side * fx * 0.15, y * s),
                        p + vec2(side * fx * 1.7, (y - 0.4) * s),
                    ],
                    Stroke::new(0.5, m.gamma_multiply(0.35)),
                );
            }
        }
    }
    let body = tone(Color32::from_rgb(38, 32, 28), 0.3);
    painter.line_segment(
        [p + vec2(0.0, -3.5 * s), p + vec2(0.0, 3.5 * s)],
        Stroke::new(1.1 * s, body),
    );
    let thin = Stroke::new(0.6, body);
    painter.line_segment(
        [p + vec2(0.0, -3.5 * s), p + vec2(-1.6 * s, -6.0 * s)],
        thin,
    );
    painter.line_segment([p + vec2(0.0, -3.5 * s), p + vec2(1.6 * s, -6.0 * s)], thin);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};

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

    /// The horizontal spread of everything drawn, measured from `x`.
    fn reach(shapes: &[egui::Shape], x: f32) -> (f32, f32) {
        let mut back = 0.0f32;
        let mut ahead = 0.0f32;
        for s in shapes {
            let r = s.visual_bounding_rect();
            if !r.is_finite() {
                continue;
            }
            back = back.max(x - r.left());
            ahead = ahead.max(r.right() - x);
        }
        (back, ahead)
    }

    fn colors() -> BeeColors {
        BeeColors {
            thorax: rgb(40, 34, 30),
            abdomen: rgb(56, 42, 34),
            band: Some(rgb(190, 172, 140)),
            tail: None,
            face: None,
        }
    }

    /// A bee flying to the right is not a bee flying to the left: she carries
    /// her head in front of her either way. The drawing used to face every
    /// native pollinator left whatever it was doing, so half of them crossed
    /// the scene tail first.
    #[test]
    fn a_native_bee_turns_round_to_fly_the_other_way() {
        let p = pos2(200.0, 150.0);
        let air = Air::new(1.0, 0.5, 0.9);
        let left = frame(|pt| draw_native_bee(pt, p, 3.0, -1.0, &colors(), true, 0.0, &air, 0.0));
        let right = frame(|pt| draw_native_bee(pt, p, 3.0, 1.0, &colors(), true, 0.0, &air, 0.0));
        assert_eq!(
            left.len(),
            right.len(),
            "turning her round is a mirror, \
             not a different animal"
        );
        let (lb, la) = reach(&left, p.x);
        let (rb, ra) = reach(&right, p.x);
        assert!(
            (lb - ra).abs() < 1e-3 && (la - rb).abs() < 1e-3,
            "facing right should mirror facing left, but left reaches {lb}/{la} \
             and right {rb}/{ra}"
        );
        // And she is not symmetric to begin with, or the test proves nothing.
        assert!(
            (lb - la).abs() > 1.0,
            "a bee should be longer one way than the other"
        );
    }

    /// Hoverflies hold station facing into their line of travel in just the
    /// same way.
    #[test]
    fn a_hoverfly_turns_round_too() {
        let p = pos2(200.0, 150.0);
        let air = Air::new(1.0, 0.5, 0.9);
        let left = frame(|pt| draw_hoverfly(pt, p, 3.0, -1.0, 0.0, &air, 0.0));
        let right = frame(|pt| draw_hoverfly(pt, p, 3.0, 1.0, 0.0, &air, 0.0));
        let (lb, la) = reach(&left, p.x);
        let (rb, ra) = reach(&right, p.x);
        assert!(
            (lb - ra).abs() < 1e-3 && (la - rb).abs() < 1e-3,
            "facing right should mirror facing left, but left reaches {lb}/{la} \
             and right {rb}/{ra}"
        );
        assert!((lb - la).abs() > 1.0);
    }

    /// Which way she faces has to come from which way she is *going*.
    #[test]
    fn facing_follows_the_direction_of_travel() {
        assert_eq!(facing(3.0, 1), 1.0);
        assert_eq!(facing(-3.0, 1), -1.0);
        // Hovering on the spot, she may face either way, but the same animal
        // must not flip about from frame to frame.
        assert_eq!(facing(0.0, 77), facing(0.0, 77));
    }
}

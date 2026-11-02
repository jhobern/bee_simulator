//! Bees on the overworld map, drawn by zoom:
//! - close in, the bee sprites looked down on, wings beating while they fly;
//! - further out, a little pointed body with a fading trail behind a flier;
//! - far out, a plain dot, where trails would only tangle.
//!
//! One style cross-fades into the next over a band of zoom rather than
//! swapping at a single hex size, so zooming never makes the whole crowd
//! change shape in one frame.
//!
//! A forager working a patch is not parked on the tile's middle: she works
//! the blossoms the map draws there (see [`Patch`]), sitting on one and
//! hopping to the next, as the bees in the forage scene do.
//!
//! Every bee goes into one of two meshes, so a crowd is two draw calls
//! whatever its size. The player's bees are amber; wild bees run near-black.

use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, Shape, Vec2, vec2};

use super::bee;
use super::flora_art::Perch;
use super::forage::Gait;

/// Hexes at least this many points across draw only sprites.
///
/// Was 24, with darts below it; that gave up the sprite while it was still
/// easily big enough to read, and the swap was the jarring part.
pub const SPRITE_FROM: f32 = 16.0;
/// Below [`SPRITE_FROM`] sprites fade out into darts over this many points.
const SPRITE_BLEND: f32 = 4.0;
/// Hexes at least this many points across, and smaller than [`SPRITE_FROM`],
/// draw shapes with trails; any smaller draw dots. Was 9.
pub const DART_FROM: f32 = 6.0;
/// Below [`DART_FROM`] darts fade out into dots over this many points.
const DART_BLEND: f32 = 1.5;

/// How a bee is drawn at hex size `size`.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Dot,
    Dart,
    Sprite,
}

/// How much of each style is drawn at hex size `size`: `[dot, dart, sprite]`,
/// summing to one, and never more than two of them at once.
pub fn mix(size: f32) -> [f32; 3] {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let sprite = ease((size - (SPRITE_FROM - SPRITE_BLEND)) / SPRITE_BLEND);
    let shaped = ease((size - (DART_FROM - DART_BLEND)) / DART_BLEND);
    [1.0 - shaped, shaped * (1.0 - sprite), sprite]
}

/// The style mostly drawn at hex size `size`.
#[cfg(test)]
fn style_for(size: f32) -> Style {
    let [dot, dart, sprite] = mix(size);
    if sprite >= dart.max(dot) {
        Style::Sprite
    } else if dart >= dot {
        Style::Dart
    } else {
        Style::Dot
    }
}

/// A bee's length on the map at hex size `size`.
fn length(size: f32) -> f32 {
    (size * 0.42).max(4.0)
}

/// The largest sprite scale that stays on the sprite sheet: any bigger and
/// [`bee::add`] draws the full vector bee, several times the cost.
const SPRITE_MAX: f32 = 1.99;

const OUTLINE: Color32 = Color32::from_rgb(20, 16, 8);

/// One bee for the map.
#[derive(Clone, Copy, Debug)]
pub struct MapBee {
    pub at: Pos2,
    /// Radians on screen, 0 facing right and increasing clockwise.
    pub heading: f32,
    pub flying: bool,
    pub wild: bool,
    /// Varies the wing beat from bee to bee.
    pub id: u32,
}

/// The heading of a bee flying from `a` to `b` on screen.
pub fn heading(a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    if d.length_sq() < 1e-6 {
        0.0
    } else {
        d.y.atan2(d.x)
    }
}

/// Where a bee is `f` (0..1) of the way along a flight from `a` to `b`, and
/// her heading there: bowed a little to one side or the other, by how much
/// depending on `id`. The sim flies a straight line; drawn as one, every bee
/// on a busy run is ruled along the same line like beads on a wire.
pub fn bowed(a: Pos2, b: Pos2, f: f32, id: u32) -> (Pos2, f32, bool) {
    let d = b - a;
    let bow = ((id.wrapping_mul(0x85EB_CA6B) >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.3;
    let n = vec2(-d.y, d.x) * bow;
    let pi = std::f32::consts::PI;
    let at = a + d * f + n * (pi * f).sin();
    let along = d + n * pi * (pi * f).cos();
    (at, heading(Pos2::ZERO, Pos2::ZERO + along), true)
}

/// A frame's bees, gathered and then painted in one go.
pub struct MapBees {
    size: f32,
    time: f32,
    /// `[dot, dart, sprite]` weights, from [`mix`].
    mix: [f32; 3],
    flat: Mesh,
    crowd: Mesh,
    dots: Vec<(Pos2, bool)>,
}

impl MapBees {
    pub fn new(ctx: &egui::Context, size: f32, time: f32) -> Self {
        let mix = mix(size);
        MapBees {
            size,
            time,
            mix,
            flat: Mesh::default(),
            crowd: if mix[2] > 0.0 {
                bee::crowd(ctx)
            } else {
                Mesh::default()
            },
            dots: Vec::new(),
        }
    }

    pub fn add(&mut self, b: MapBee) {
        let [dot, shape, sprite] = self.mix;
        if dot > 0.0 {
            self.dots.push((b.at, b.wild));
        }
        if shape > 0.0 {
            dart(&mut self.flat, b, length(self.size));
        }
        if sprite > 0.0 {
            self.sprite(b);
        }
    }

    /// Whether bees are big enough here for a forager's wandering to show.
    pub fn wanders(&self) -> bool {
        self.mix[0] < 1.0
    }

    fn sprite(&mut self, b: MapBee) {
        let lit = |c: Color32, n: f32| {
            let k = 0.6 + 0.4 * n;
            Color32::from_rgb(
                (c.r() as f32 * k) as u8,
                (c.g() as f32 * k) as u8,
                (c.b() as f32 * k) as u8,
            )
        };
        let from = self.crowd.vertices.len();
        let s = (length(self.size) / 8.8).clamp(0.35, SPRITE_MAX);
        bee::add(
            &mut self.crowd,
            b.at,
            s,
            &bee::Bee {
                lit: &lit,
                light: 1.0,
                key_side: 0.3,
                pose: bee::Pose::Top { heading: b.heading },
                beat: self.time + (b.id % 97) as f32 * 0.137,
                pollen: 0.0,
                pollen_color: bee::POLLEN_UNKNOWN,
                wing: if b.flying { 1.0 } else { 0.0 },
                walk: 0.0,
                gait: 0.0,
                tongue: 0.0,
                coat: bee::Coat::WORKER,
                caste: bee::Caste::Worker,
            },
        );
        if b.wild {
            darken(&mut self.crowd.vertices[from..]);
        }
    }

    pub fn paint(mut self, painter: &Painter) {
        let [dot, shape, sprite] = self.mix;
        let r = (self.size * 0.16).max(2.0);
        for (p, wild) in self.dots {
            painter.circle_filled(p, r, OUTLINE.gamma_multiply(dot));
            let inner = if wild {
                Color32::from_rgb(70, 62, 52)
            } else {
                Color32::from_rgb(250, 226, 90)
            };
            painter.circle_filled(p, (self.size * 0.1).max(1.2), inner.gamma_multiply(dot));
        }
        for (mesh, w) in [(&mut self.flat, shape), (&mut self.crowd, sprite)] {
            if w < 1.0 {
                for v in &mut mesh.vertices {
                    v.color = v.color.gamma_multiply(w);
                }
            }
        }
        if !self.flat.is_empty() {
            painter.add(Shape::mesh(self.flat));
        }
        if !self.crowd.is_empty() {
            painter.add(Shape::mesh(self.crowd));
        }
    }
}

/// Wild bees are the same sprites, run near-black.
fn darken(vs: &mut [egui::epaint::Vertex]) {
    for v in vs {
        let [r, g, b, a] = v.color.to_array();
        v.color = Color32::from_rgba_premultiplied(
            (r as f32 * 0.32) as u8,
            (g as f32 * 0.3) as u8,
            (b as f32 * 0.28) as u8,
            a,
        );
    }
}

/// A point `x` lengths along and `y` widths across a bee at `c` facing `d`.
fn at(c: Pos2, d: Vec2, x: f32, y: f32) -> Pos2 {
    c + d * x + vec2(-d.y, d.x) * y
}

/// A convex polygon fanned from its first vertex.
fn fan(mesh: &mut Mesh, pts: &[Pos2], col: Color32) {
    let base = mesh.vertices.len() as u32;
    for &p in pts {
        mesh.colored_vertex(p, col);
    }
    for i in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
}

/// A pointed body with a dark band and head, laid straight into the mesh, and
/// a trail behind it while it flies.
fn dart(mesh: &mut Mesh, b: MapBee, l: f32) {
    let w = l * 0.55;
    let d = vec2(b.heading.cos(), b.heading.sin());
    let (body, band, head) = if b.wild {
        (
            Color32::from_rgb(58, 50, 42),
            Color32::from_rgb(120, 104, 80),
            Color32::from_rgb(14, 12, 10),
        )
    } else {
        (
            Color32::from_rgb(232, 176, 52),
            Color32::from_rgb(40, 28, 10),
            Color32::from_rgb(52, 36, 14),
        )
    };
    let c = b.at;
    if b.flying {
        let n = vec2(-d.y, d.x) * w * 0.32;
        let tail = at(c, d, -0.5 * l, 0.0);
        let trail = if b.wild {
            Color32::from_rgba_unmultiplied(30, 26, 20, 110)
        } else {
            Color32::from_rgba_unmultiplied(255, 236, 160, 120)
        };
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(tail + n, trail);
        mesh.colored_vertex(tail - n, trail);
        mesh.colored_vertex(at(c, d, -3.2 * l, 0.0), Color32::TRANSPARENT);
        mesh.add_triangle(base, base + 1, base + 2);
    }
    let hex = |k: f32| {
        [
            at(c, d, -0.5 * l * k, 0.0),
            at(c, d, -0.3 * l * k, -0.5 * w * k),
            at(c, d, 0.25 * l * k, -0.5 * w * k),
            at(c, d, 0.5 * l * k, 0.0),
            at(c, d, 0.25 * l * k, 0.5 * w * k),
            at(c, d, -0.3 * l * k, 0.5 * w * k),
        ]
    };
    fan(mesh, &hex(1.25), OUTLINE);
    fan(mesh, &hex(1.0), body);
    fan(
        mesh,
        &[
            at(c, d, -0.1 * l, -0.5 * w),
            at(c, d, 0.08 * l, -0.5 * w),
            at(c, d, 0.08 * l, 0.5 * w),
            at(c, d, -0.1 * l, 0.5 * w),
        ],
        band,
    );
    fan(
        mesh,
        &[
            at(c, d, 0.25 * l, -0.5 * w),
            at(c, d, 0.5 * l, 0.0),
            at(c, d, 0.25 * l, 0.5 * w),
        ],
        head,
    );
}

/// A tile's flowers as somewhere for its foragers to work: each blossom the
/// map draws there, ringed with a few perches, and every perch's round of its
/// nearest neighbours. The bees then work those rounds exactly as visitors do
/// in the forage scene ([`super::forage::work_route`]): a while on one perch,
/// a short hop to the next.
pub struct Patch {
    heads: Vec<(Pos2, f32)>,
    perches: Vec<Perch>,
    routes: Vec<Vec<usize>>,
    gait: Gait,
}

/// Perches ringed round each blossom, so a crowd on one flower spreads over
/// its petals rather than stacking on its middle.
const PERCHES_A_HEAD: usize = 4;

impl Patch {
    /// The patch made of `heads` (centre and radius on screen) at hex size
    /// `size`.
    pub fn new(heads: impl IntoIterator<Item = (Pos2, f32)>, size: f32) -> Self {
        let heads: Vec<(Pos2, f32)> = heads.into_iter().collect();
        let mut perches = Vec::with_capacity(heads.len() * PERCHES_A_HEAD);
        for (i, &(c, r)) in heads.iter().enumerate() {
            for k in 0..PERCHES_A_HEAD {
                let a =
                    (k as f32 + 0.37 * i as f32) * std::f32::consts::TAU / PERCHES_A_HEAD as f32;
                perches.push(Perch {
                    pos: c + vec2(a.cos(), a.sin()) * r * 0.45,
                    scale: 1.0,
                });
            }
        }
        let routes = (0..perches.len())
            .map(|h| super::forage::nearby_blossoms(&perches, h))
            .collect();
        Patch {
            heads,
            perches,
            routes,
            // Brisker than the scene's: from up here a bee is a few points
            // long, and a long sit reads as one parked.
            gait: Gait {
                dwell: (1.5, 4.0),
                speed: size * 1.5,
                sit_buzz: size * 0.02,
                fly_buzz: size * 0.05,
                lift: 0.0,
            },
        }
    }

    /// Where forager `id` is at `time` (seconds): her position, heading, and
    /// whether she is in the air.
    pub fn place(&self, id: u32, time: f32) -> (Pos2, f32, bool) {
        if self.perches.is_empty() {
            return (Pos2::ZERO, 0.0, false);
        }
        let seed = id as u64;
        let route = &self.routes[id as usize % self.perches.len()];
        let at = |t| super::forage::work_route(&self.perches, route, seed, &self.gait, t);
        let now = at(time);
        if now.flying > 0.0 {
            // In the air she faces where she is going.
            return (now.pos, heading(now.pos, at(time + 0.05).pos), true);
        }
        // Settled, she faces in toward the middle of her flower, give or take,
        // and her shuffling only turns her a little.
        let (c, _) = self
            .heads
            .iter()
            .copied()
            .min_by(|a, b| {
                (a.0 - now.pos)
                    .length_sq()
                    .total_cmp(&(b.0 - now.pos).length_sq())
            })
            .unwrap_or((now.pos, 0.0));
        let skew = ((id.wrapping_mul(0x9E37_79B9) >> 8) as f32 / (1 << 24) as f32 - 0.5) * 1.6;
        (now.pos, heading(now.pos, c) + skew, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zooming steps from dots through darts to sprites, but each step is a
    /// cross-fade across a band of sizes with no jump anywhere along it.
    #[test]
    fn the_style_fades_from_dots_through_darts_to_sprites() {
        assert_eq!(mix(DART_FROM - DART_BLEND), [1.0, 0.0, 0.0]);
        assert_eq!(mix(DART_FROM), [0.0, 1.0, 0.0]);
        assert_eq!(mix(SPRITE_FROM - SPRITE_BLEND), [0.0, 1.0, 0.0]);
        assert_eq!(mix(SPRITE_FROM), [0.0, 0.0, 1.0]);
        let mut last = mix(1.0);
        let mut size = 1.0;
        while size < 30.0 {
            size += 0.05;
            let m = mix(size);
            assert!((m.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!(
                m.iter().filter(|&&w| w > 0.0).count() <= 2,
                "{m:?} at {size}"
            );
            for k in 0..3 {
                assert!(
                    (m[k] - last[k]).abs() < 0.05,
                    "a jump at {size}: {last:?} -> {m:?}"
                );
            }
            last = m;
        }
    }

    /// A forager on a patch keeps to its blossoms, moves without jumping,
    /// spends most of her time on the flowers rather than in the air, and a
    /// crowd of them spreads over more than one flower.
    #[test]
    fn foragers_work_the_blossoms_of_their_patch() {
        let heads = [
            (Pos2::new(0.0, 0.0), 6.0),
            (Pos2::new(20.0, 0.0), 6.0),
            (Pos2::new(10.0, 15.0), 6.0),
        ];
        let patch = Patch::new(heads, 30.0);
        let mut visited = [false; 3];
        for id in 0..20 {
            let (mut last, _, _) = patch.place(id, 0.0);
            let (mut flying, steps) = (0, 3000);
            for i in 1..=steps {
                let (p, _, fly) = patch.place(id, i as f32 / 60.0);
                assert!(
                    (p - last).length() < 3.0,
                    "bee {id} jumped {last:?} -> {p:?}"
                );
                if fly {
                    flying += 1;
                } else {
                    let near = heads.iter().position(|&(c, r)| (p - c).length() <= r);
                    assert!(near.is_some(), "bee {id} sitting off the flowers at {p:?}");
                    visited[near.unwrap()] = true;
                }
                last = p;
            }
            assert!(
                flying * 3 < steps,
                "bee {id} airborne {flying} of {steps} frames"
            );
        }
        assert_eq!(visited, [true; 3], "the crowd kept off a flower");
    }

    /// At the map's closest zoom a sprite stays on the sheet: a handful of
    /// quads, not the full vector bee that costs dozens of times as much.
    #[test]
    fn a_sprite_at_the_closest_zoom_stays_cheap() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut bees = MapBees::new(ui.ctx(), super::super::MAX_ZOOM, 0.0);
            for wild in [false, true] {
                bees.add(MapBee {
                    at: Pos2::new(50.0, 50.0),
                    heading: 0.3,
                    flying: true,
                    wild,
                    id: 1,
                });
            }
            let per = bees.crowd.vertices.len() / 2;
            assert!(per > 0 && per <= 16, "{per} vertices a sprite");
        });
    }

    /// Close in, a wild bee's sprite is darker than the player's, and a flier
    /// is drawn with its wings beating where a resting bee's are folded.
    #[test]
    fn close_in_wild_sprites_are_dark_and_fliers_beat_their_wings() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let draw = |flying: bool, wild: bool| {
                let mut bees = MapBees::new(ui.ctx(), SPRITE_FROM + 10.0, 0.0);
                bees.add(MapBee {
                    at: Pos2::new(50.0, 50.0),
                    heading: 0.3,
                    flying,
                    wild,
                    id: 1,
                });
                bees.crowd
            };
            let light = |m: &Mesh| m.vertices.iter().map(|v| v.color.r() as u32).sum::<u32>();
            assert!(light(&draw(true, true)) < light(&draw(true, false)));
            let (rest, fly) = (draw(false, false), draw(true, false));
            assert!(
                rest.vertices.len() != fly.vertices.len()
                    || rest
                        .vertices
                        .iter()
                        .zip(&fly.vertices)
                        .any(|(a, b)| a.uv != b.uv || a.pos != b.pos),
                "the wings look the same at rest and in flight"
            );
        });
    }

    /// Only a flier leaves a trail, and a wild bee is darker than the
    /// player's.
    #[test]
    fn a_dart_trails_only_in_flight_and_wild_ones_are_dark() {
        let b = MapBee {
            at: Pos2::new(50.0, 50.0),
            heading: 0.0,
            flying: false,
            wild: false,
            id: 0,
        };
        let (mut still, mut flying) = (Mesh::default(), Mesh::default());
        dart(&mut still, b, 8.0);
        dart(&mut flying, MapBee { flying: true, ..b }, 8.0);
        assert_eq!(flying.vertices.len(), still.vertices.len() + 3);
        let mut wild = Mesh::default();
        dart(&mut wild, MapBee { wild: true, ..b }, 8.0);
        let light = |m: &Mesh| m.vertices.iter().map(|v| v.color.r() as u32).sum::<u32>();
        assert!(light(&wild) < light(&still));
    }

    /// CPU cost of 5,000 map bees at each style: gathering them into shapes,
    /// then egui's tessellation of those shapes, which is what a frame pays
    /// before anything reaches the GPU. Half fly, a fifth are wild.
    #[test]
    #[ignore = "map-bee cost report; run with --release --ignored --nocapture"]
    fn map_bee_cost_report() {
        use std::time::{Duration, Instant};
        const BEES: u32 = 5_000;
        const RUNS: u32 = 40;
        let ctx = egui::Context::default();
        for size in [6.0, 14.0, 20.0, 40.0] {
            let (mut build, mut tess, mut verts) = (Duration::ZERO, Duration::ZERO, 0);
            for run in 0..RUNS + 5 {
                let mut built = Duration::ZERO;
                let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let t = Instant::now();
                    let mut bees = MapBees::new(ui.ctx(), size, 0.3);
                    for i in 0..BEES {
                        let f = i as f32;
                        bees.add(MapBee {
                            at: Pos2::new((f * 7.3) % 1200.0, (f * 3.1) % 800.0),
                            heading: f * 0.37,
                            flying: i % 2 == 0,
                            wild: i % 5 == 0,
                            id: i,
                        });
                    }
                    bees.paint(ui.painter());
                    built = t.elapsed();
                });
                let t = Instant::now();
                let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
                let tessellated = t.elapsed();
                if run >= 5 {
                    build += built;
                    tess += tessellated;
                    verts = prims
                        .iter()
                        .map(|p| match &p.primitive {
                            egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                            _ => 0,
                        })
                        .sum::<usize>();
                }
            }
            println!(
                "  size {size:>4} {:?}: build {:?}  tessellate {:?}  {} vertices / bee",
                style_for(size),
                build / RUNS,
                tess / RUNS,
                verts as u32 / BEES
            );
        }
    }

    #[test]
    fn a_bee_heads_the_way_it_flies() {
        let a = Pos2::new(0.0, 0.0);
        assert!((heading(a, Pos2::new(1.0, 0.0))).abs() < 1e-6);
        assert!((heading(a, Pos2::new(0.0, 1.0)) - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }
}

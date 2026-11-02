//! Bees on the overworld map, drawn by zoom:
//! - close in, the bee sprites looked down on, wings beating while they fly;
//! - further out, a little pointed body with a fading trail behind a flier;
//! - far out, a plain dot, where trails would only tangle.
//!
//! Every bee goes into one of two meshes, so a crowd is two draw calls
//! whatever its size. The player's bees are amber; wild bees run near-black.

use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, Shape, Vec2, vec2};

use super::bee;

/// Hexes at least this many points across draw sprites.
pub const SPRITE_FROM: f32 = 24.0;
/// Hexes at least this many points across, and smaller than [`SPRITE_FROM`],
/// draw shapes with trails; any smaller draw dots.
pub const DART_FROM: f32 = 9.0;

/// How a bee is drawn at hex size `size`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Dot,
    Dart,
    Sprite,
}

pub fn style_for(size: f32) -> Style {
    if size >= SPRITE_FROM {
        Style::Sprite
    } else if size >= DART_FROM {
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

/// A frame's bees, gathered and then painted in one go.
pub struct MapBees {
    size: f32,
    time: f32,
    style: Style,
    flat: Mesh,
    crowd: Mesh,
    dots: Vec<(Pos2, bool)>,
}

impl MapBees {
    pub fn new(ctx: &egui::Context, size: f32, time: f32) -> Self {
        let style = style_for(size);
        MapBees {
            size,
            time,
            style,
            flat: Mesh::default(),
            crowd: if style == Style::Sprite {
                bee::crowd(ctx)
            } else {
                Mesh::default()
            },
            dots: Vec::new(),
        }
    }

    pub fn add(&mut self, b: MapBee) {
        match self.style {
            Style::Dot => self.dots.push((b.at, b.wild)),
            Style::Dart => dart(&mut self.flat, b, length(self.size)),
            Style::Sprite => self.sprite(b),
        }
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

    pub fn paint(self, painter: &Painter) {
        let r = (self.size * 0.16).max(2.0);
        for (p, wild) in self.dots {
            painter.circle_filled(p, r, OUTLINE);
            let inner = if wild {
                Color32::from_rgb(70, 62, 52)
            } else {
                Color32::from_rgb(250, 226, 90)
            };
            painter.circle_filled(p, (self.size * 0.1).max(1.2), inner);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_steps_from_dots_through_darts_to_sprites() {
        assert_eq!(style_for(DART_FROM - 0.1), Style::Dot);
        assert_eq!(style_for(DART_FROM), Style::Dart);
        assert_eq!(style_for(SPRITE_FROM - 0.1), Style::Dart);
        assert_eq!(style_for(SPRITE_FROM), Style::Sprite);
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

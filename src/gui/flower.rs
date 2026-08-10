//! Little blossom glyphs for the overworld map.
//!
//! A tile in bloom used to be marked with a plain pink dot, which said only
//! "something is flowering here". These draw an actual flower instead, shaped
//! and coloured after the species growing on the tile — a golden wattle puff, a
//! purple lavender spike, a red poppy cup, the gum's starburst of filaments —
//! so the map reads as *what* is in blossom, not merely that something is.
//!
//! Everything is appended to a single [`Mesh`] rather than painted as its own
//! shape: a wide view can hold thousands of flowering tiles at once, and one
//! mesh of a few flat triangles each keeps that free, where a few thousand
//! tessellated circles would not.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, vec2};

use crate::sim::flora::Species;

/// How a species' blossom is drawn.
enum Bloom {
    /// Flat, open flower with `n` petals around a small eye — clover-family and
    /// orchard blossom, the shape most people picture as "flower".
    Star(usize),
    /// A deep cup of broad petals on a stem: poppies and tulips.
    Cup,
    /// A tall spike of little buds up a stem: lavender rows.
    Spike,
    /// A cluster of fluffy balls: wattle's pollen puffs.
    Puff,
    /// A starburst of fine filaments: eucalypt blossom, which is all stamens.
    Filament,
}

fn bloom_of(sp: Species) -> Bloom {
    match sp {
        Species::Wattle => Bloom::Puff,
        Species::BlueGum => Bloom::Filament,
        Species::Lavender => Bloom::Spike,
        Species::Poppy | Species::Tulip => Bloom::Cup,
        // Leatherwood's four creamy petals; everything else the familiar five.
        Species::Leatherwood => Bloom::Star(4),
        _ => Bloom::Star(5),
    }
}

/// The eye at the centre of an open flower, and the stem colour for the shapes
/// that have one. Kept dark enough to hold the flower together against pale
/// petals on pale ground.
const EYE: Color32 = Color32::from_rgb(120, 84, 24);
const STEM: Color32 = Color32::from_rgb(58, 96, 52);

/// Append the blossom of `sp`, centred on `c` with overall radius `r`, to
/// `mesh`. `rot` (radians) turns the flower so neighbouring tiles don't line up
/// like a stencil.
pub fn add(mesh: &mut Mesh, c: Pos2, r: f32, sp: Species, rot: f32) {
    let (cr, cg, cb) = sp.color();
    let petal = Color32::from_rgb(cr, cg, cb);
    match bloom_of(sp) {
        Bloom::Star(n) => {
            let pr = r * 0.55;
            for i in 0..n {
                let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                let at = c + vec2(a.cos(), a.sin()) * (r - pr * 0.72);
                blob(mesh, at, pr, pr * 0.78, a, petal);
            }
            blob(mesh, c, r * 0.3, r * 0.3, 0.0, EYE);
        }
        Bloom::Cup => {
            // Stem below, then three broad petals leaning out of a dark throat.
            bar(mesh, c + vec2(0.0, r * 0.35), r * 0.12, r * 0.75, STEM);
            for (i, lean) in [-0.72_f32, 0.0, 0.72].iter().enumerate() {
                let a = -std::f32::consts::FRAC_PI_2 + lean;
                let at = c + vec2(a.cos(), a.sin()) * r * 0.42;
                let squash = if i == 1 { 1.0 } else { 0.85 };
                blob(mesh, at, r * 0.44 * squash, r * 0.62, a, petal);
            }
            blob(mesh, c + vec2(0.0, -r * 0.1), r * 0.2, r * 0.24, 0.0, EYE);
        }
        Bloom::Spike => {
            // A stem with buds stepping up it, densest at the top.
            bar(mesh, c + vec2(0.0, r * 0.4), r * 0.1, r * 0.9, STEM);
            for i in 0..4 {
                let up = r * (0.55 - i as f32 * 0.42);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 } * r * 0.16;
                let s = r * (0.3 - i as f32 * 0.04);
                blob(mesh, c + vec2(side, -up + r * 0.15), s, s * 1.25, 0.0, petal);
            }
        }
        Bloom::Puff => {
            // Three fluffy balls on short stalks, wattle-style.
            for (dx, dy, s) in [(-0.5, 0.2, 0.42), (0.5, 0.28, 0.38), (0.0, -0.42, 0.46)] {
                let at = c + vec2(dx * r, dy * r);
                blob(mesh, at, r * s, r * s, 0.0, petal);
            }
        }
        Bloom::Filament => {
            // All stamens: fine threads radiating from a small cup.
            for i in 0..8 {
                let a = rot + i as f32 * std::f32::consts::TAU / 8.0;
                let at = c + vec2(a.cos(), a.sin()) * r * 0.52;
                blob(mesh, at, r * 0.5, r * 0.11, a, petal);
            }
            blob(mesh, c, r * 0.26, r * 0.26, 0.0, EYE);
        }
    }
}

/// A rounded petal/ball: a hexagon of half-extents `rx`/`ry` (before rotation)
/// turned by `rot`. Six vertices reads as round at map scale and costs four
/// triangles, where a real circle would cost dozens.
fn blob(mesh: &mut Mesh, c: Pos2, rx: f32, ry: f32, rot: f32, col: Color32) {
    let (s, k) = (rot.sin(), rot.cos());
    let base = mesh.vertices.len() as u32;
    for i in 0..6 {
        let a = i as f32 * std::f32::consts::TAU / 6.0;
        let (x, y) = (a.cos() * rx, a.sin() * ry);
        push(mesh, c + vec2(x * k - y * s, x * s + y * k), col);
    }
    for i in 1..5 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
}

/// An upright bar (a stem), centred on `c`.
fn bar(mesh: &mut Mesh, c: Pos2, half_w: f32, h: f32, col: Color32) {
    let base = mesh.vertices.len() as u32;
    let (w, hh) = (half_w.max(0.35), h * 0.5);
    push(mesh, c + vec2(-w, -hh), col);
    push(mesh, c + vec2(w, -hh), col);
    push(mesh, c + vec2(w, hh), col);
    push(mesh, c + vec2(-w, hh), col);
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

fn push(mesh: &mut Mesh, p: Pos2, color: Color32) {
    mesh.vertices.push(Vertex { pos: p, uv: WHITE_UV, color });
}

/// A stable pseudo-random turn for the flower on tile `(x, y)`, so a field of
/// blossom looks sown rather than stamped.
pub fn tile_rot(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B);
    (h >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU
}

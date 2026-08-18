//! Little blossom glyphs for the overworld map.
//!
//! A tile in bloom used to be marked with a plain pink dot, which said only
//! "something is flowering here". These draw an actual flower instead, shaped
//! and coloured after the species growing on the tile — a golden wattle puff, a
//! purple lavender spike, a red poppy cup, the gum's starburst of filaments —
//! so the map reads as *what* is in blossom, not merely that something is.
//!
//! They are drawn as *map symbols*, not illustrations: well inside their tile
//! with clear ground around them, and softened toward the terrain underneath so
//! blossom reads as a marking of the land rather than a sticker laid on top.
//! Nothing is drawn in a colour the flower does not have — no brown eyes, no
//! green stems — because at this scale those are a couple of stray pixels of
//! unrelated hue, and stray hue is exactly what makes a mark shout.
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

/// How far the petal colour is pulled toward the ground it sits on. Enough to
/// take the cut-out edge off the glyph and let the eye rest, not so much that
/// species colour stops being readable.
const SOFTEN: f32 = 0.25;

/// How far the flower's centre is deepened from its own petals. A shade of the
/// petal rather than a contrasting colour: it holds the shape together without
/// introducing a hue the blossom does not have.
const EYE_DEPTH: f32 = 0.42;

/// Append the blossom of `sp`, centred on `c` with overall radius `r`, to
/// `mesh`. `rot` (radians) turns the flower so neighbouring tiles don't line up
/// like a stencil. `ground` is the terrain colour under the tile: petals are
/// blended a little way toward it so the glyph settles into the map.
pub fn add(mesh: &mut Mesh, c: Pos2, r: f32, sp: Species, rot: f32, ground: Color32) {
    let (cr, cg, cb) = sp.color();
    let petal = mix(Color32::from_rgb(cr, cg, cb), ground, SOFTEN);
    // A deeper shade of the same petal, softened onto the ground alongside it.
    let eye = mix(deepen(Color32::from_rgb(cr, cg, cb)), ground, SOFTEN);
    match bloom_of(sp) {
        Bloom::Star(n) => {
            let pr = r * 0.55;
            for i in 0..n {
                let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                let at = c + vec2(a.cos(), a.sin()) * (r - pr * 0.72);
                blob(mesh, at, pr, pr * 0.78, a, petal);
            }
            blob(mesh, c, r * 0.3, r * 0.3, 0.0, eye);
        }
        Bloom::Cup => {
            // Three broad petals leaning out of a rounded bowl. No stem: at map
            // scale it was two pixels of green that belonged to no flower, and
            // without one the blossom sits centred in its tile instead of
            // hanging off the top of a stalk.
            blob(mesh, c + vec2(0.0, r * 0.26), r * 0.34, r * 0.40, 0.0, petal);
            for (i, lean) in [-0.72_f32, 0.0, 0.72].iter().enumerate() {
                let a = -std::f32::consts::FRAC_PI_2 + lean;
                let at = c + vec2(a.cos(), a.sin()) * r * 0.34;
                let squash = if i == 1 { 1.0 } else { 0.85 };
                blob(mesh, at, r * 0.42 * squash, r * 0.58, a, petal);
            }
            blob(mesh, c + vec2(0.0, r * 0.02), r * 0.18, r * 0.22, 0.0, eye);
        }
        Bloom::Spike => {
            // Buds stacked up an implied stem, densest at the top — the column
            // itself gives the upright silhouette, so no stem is drawn. Kept
            // near-vertical: staggered any wider it reads as a squiggle rather
            // than a lavender head.
            for i in 0..5 {
                let up = r * (0.62 - i as f32 * 0.34);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 } * r * 0.08;
                let s = r * (0.30 - i as f32 * 0.03);
                blob(mesh, c + vec2(side, -up + r * 0.2), s, s * 1.2, 0.0, petal);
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
            blob(mesh, c, r * 0.26, r * 0.26, 0.0, eye);
        }
    }
}

/// Blend `a` a fraction `t` of the way toward `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// A deeper shade of the petal, for the flower's centre. Pale blossom (most of
/// the Tasmanian species are cream or white) has to darken toward its own faint
/// hue rather than to grey, or the eye of a white clover comes out as a smudge.
fn deepen(c: Color32) -> Color32 {
    let k = 1.0 - EYE_DEPTH;
    let f = |x: u8| (x as f32 * k).round() as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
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

fn push(mesh: &mut Mesh, p: Pos2, color: Color32) {
    mesh.vertices.push(Vertex { pos: p, uv: WHITE_UV, color });
}

/// A stable pseudo-random turn for the flower on tile `(x, y)`, so a field of
/// blossom looks sown rather than stamped.
pub fn tile_rot(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B);
    (h >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU
}

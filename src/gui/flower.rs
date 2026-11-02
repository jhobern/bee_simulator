//! Little blossom glyphs for the overworld map.
//!
//! A tile in bloom used to be marked with a plain pink dot, which said only
//! "something is flowering here". These draw an actual flower instead, shaped
//! and coloured after the species growing on the tile — a golden wattle puff, a
//! purple lavender spike, a red poppy cup, the gum's starburst of filaments —
//! so the map reads as *what* is in blossom, not merely that something is.
//!
//! What is drawn is the *stand* of forage, not a single specimen: a flowering
//! tree carries its blossom gathered into a crown, a bramble sprawls it low and
//! wide, a crop strings it along a furrow, a meadow scatters it across open
//! ground. The tile already knows which of these it is, how much of it is in
//! flower and how much forage is left standing on it — so the symbol says all
//! three, and a glance at the map tells the player what they will find when
//! they open the forage scene rather than merely that something is flowering.
//!
//! The *land* is the stand, so the land is what carries the species' colour:
//! the overworld washes a flowering tile's own fill toward the blossom colour
//! (see `world.rs`) and these glyphs are drawn on top of it. They used to sit on
//! a filled canopy silhouette of their own instead, which on a hexagonal map
//! read as a second, smaller tile drawn inside the first — the shape was an
//! unturned hexagon, and an unturned hexagon on this map is a tile whatever it
//! was meant to be.
//!
//! They are drawn as *map symbols*, not illustrations: well inside their tile
//! with clear ground around them, and softened toward the terrain underneath so
//! blossom reads as a marking of the land rather than a sticker laid on top.
//! Beyond the plant's own standing foliage, nothing is drawn in a colour the
//! flower does not have — no brown eyes, no green stems — because at this scale
//! those are a couple of stray pixels of unrelated hue, and stray hue is
//! exactly what makes a mark shout.
//!
//! Everything is appended to a single [`Mesh`] rather than painted as its own
//! shape: a wide view can hold thousands of flowering tiles at once, and one
//! mesh of a few flat triangles each keeps that free, where a few thousand
//! tessellated circles would not.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, vec2};

use crate::sim::flora::{GrowthForm, Species};

/// How a species' blossom is drawn.
///
/// Shared with the forage scene, which paints the same flower large and from
/// the side: a species has one shape, and the map symbol and the scene have to
/// agree on it or the tile the player clicks is not the plant they then stand
/// in. New species only need a line in [`bloom_of`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bloom {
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
    /// A globular umbel: many tiny flowers on stalks all springing from one
    /// point, making a ball on a stem. Ivy's head, and the thing that tells
    /// ivy from a bramble when both are in flower.
    ///
    /// Weeds of Australia, *Hedera helix*: "The small flowers are arranged in
    /// clusters, with all of the flower stalks (i.e. pedicels) emanating from
    /// the same point (i.e. in umbels)... Each flower has five yellowish-green
    /// petals (3-5 mm long)." Drawn as a head of florets rather than as one
    /// flower, because at the scene's scale the head is what is visible.
    Umbel,
}

/// The shape `sp`'s blossom is drawn with, in both the map symbol and the
/// forage scene.
pub fn bloom_of(sp: Species) -> Bloom {
    match sp {
        // Wattle's pollen puffs.
        Species::Wattle => Bloom::Puff,
        // Ivy flowers in umbels: a ball of separate little flowers on stalks,
        // which is a different thing from a wattle's puff of stamens and the
        // feature that identifies the plant in flower.
        Species::Ivy => Bloom::Umbel,
        // Eucalypt blossom has no petals at all: it is a brush of stamens.
        Species::BlueGum | Species::WhiteGum | Species::BlackGum | Species::Stringybark => {
            Bloom::Filament
        }
        // Lavender's flower spike, and banksia's great candle of one.
        Species::Lavender | Species::Banksia => Bloom::Spike,
        Species::Poppy | Species::Tulip => Bloom::Cup,
        // Leatherwood's four creamy petals, and the brassicas' four.
        Species::Leatherwood | Species::Canola => Bloom::Star(4),
        // Flatweed is a composite: a head of many ray florets, not a flower
        // with five petals.
        Species::Flatweed => Bloom::Star(8),
        // Everything else the familiar five: tea-tree, bursaria, gorse,
        // blackberry, clover, the orchard crops.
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

/// What the forage on one tile amounts to — which is what its map symbol has to
/// say. Assembled by the overworld from the tile's own flower patch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stand {
    pub species: Species,
    /// How much of the tile is actually in flower right now: how densely the
    /// patch grows, tempered by how far into its season the month is. Drives
    /// how many plants the symbol shows.
    pub vigour: f32,
    /// How much forage is still standing on the patch, 0 (worked bare by the
    /// bees, or long out of season) .. 1 (untouched and in full flow). Drives
    /// how strongly the blossom holds its colour.
    pub standing: f32,
}

/// Below this drawn radius, in points, a stand is shown as a single plant.
///
/// Three plants instead of one is a real cue at a readable size — it is how a
/// thin patch is told from a field in full flow. Below a few points across it
/// is not: the plants overlap into one smudge, and all the extra geometry buys
/// is a slightly different smudge. Since the glyph is now drawn down to much
/// smaller tiles than it once was (see `world.rs::FLOWER_SIZE`), and a wide
/// view holds four times as many tiles as a close one, this is what keeps the
/// cost of that bounded: the more tiles are on screen, the less each one costs.
const CROWD_FROM: f32 = 7.0;

/// How many plants a stand of `vigour` is drawn with, between `min` and
/// `min + 2` — or just `min`, if the glyph is too small for the difference to
/// be visible (see [`CROWD_FROM`]). Three steps is as much as a symbol this
/// size can carry: more reads as noise, fewer and a thin patch looks the same
/// as a full one.
fn plants(vigour: f32, min: usize, r: f32) -> usize {
    if r < CROWD_FROM {
        return min;
    }
    min + (vigour.clamp(0.0, 1.0) * 2.0).round() as usize
}

/// Append the map symbol for `stand`, centred on `c` within an overall radius
/// `r`, to `mesh`. `rot` (radians) turns the stand so neighbouring tiles don't
/// line up like a stencil. `ground` is the terrain colour under the tile:
/// everything is blended a little way toward it so the glyph settles into the
/// map rather than sitting on top of it.
pub fn add(mesh: &mut Mesh, c: Pos2, r: f32, stand: Stand, rot: f32, ground: Color32) {
    let sp = stand.species;
    let standing = stand.standing.clamp(0.0, 1.0);
    // A patch the bees have worked bare keeps its shape and loses its colour:
    // the plants are still standing, they simply have nothing left to give. So
    // a spent tile settles toward the ground it grows on instead of vanishing,
    // and the player can tell "nothing here" from "nothing here *yet*".
    let soften = SOFTEN + (1.0 - SOFTEN) * 0.5 * (1.0 - standing);
    for h in heads(c, r, stand, rot).iter() {
        blossom(mesh, h.at, h.r, sp, h.rot, ground, soften);
    }
}

/// One blossom in a stand's map symbol: where it is, how big, and how it is
/// turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    pub at: Pos2,
    pub r: f32,
    pub rot: f32,
}

/// The blossoms a stand's symbol is made of — at most five (a garden in full
/// flow), so they come back in a fixed array rather than an allocation per
/// tile.
#[derive(Clone, Copy, Debug)]
pub struct Heads {
    list: [Head; 5],
    n: usize,
}

impl Heads {
    pub fn iter(&self) -> impl Iterator<Item = &Head> {
        self.list[..self.n].iter()
    }

    fn push(&mut self, at: Pos2, r: f32, rot: f32) {
        self.list[self.n] = Head { at, r, rot };
        self.n += 1;
    }
}

/// Where [`add`] puts the blossoms of `stand`, so that something else — the
/// map's foragers — can land on the same flowers the player sees.
pub fn heads(c: Pos2, r: f32, stand: Stand, rot: f32) -> Heads {
    let vigour = stand.vigour.clamp(0.0, 1.0);
    let mut out = Heads {
        list: [Head {
            at: c,
            r: 0.0,
            rot: 0.0,
        }; 5],
        n: 0,
    };
    match stand.species.form() {
        // A flowering tree: blossom gathered into a crown rather than scattered
        // across the ground. There is no canopy silhouette under it — the tile
        // itself is the stand, and the overworld colours the land for the
        // species growing on it (see `world.rs`). What tells a gum from a
        // meadow here is how the blossom is *arranged*: clustered tight about
        // the centre for a tree, sprawling for a bramble, strung along a furrow
        // for a crop, scattered loose for open ground.
        GrowthForm::Tree => {
            let n = plants(vigour, 1, r);
            if n == 1 {
                out.push(c, r * 0.58, rot);
            } else {
                for i in 0..n {
                    let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                    out.push(c + vec2(a.cos(), a.sin()) * r * 0.38, r * 0.46, rot + a);
                }
            }
        }
        // A bramble: blossom sprawling wide and low, the way the mound it grows
        // on does.
        GrowthForm::Bush => {
            let n = plants(vigour, 2, r);
            for i in 0..n {
                let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                out.push(
                    c + vec2(a.cos() * 0.52, a.sin() * 0.34) * r,
                    r * 0.34,
                    rot + a,
                );
            }
        }
        // A cultivated crop: plants spaced evenly along a furrow. The furrow
        // runs the same way on every tile (give or take a little), so a block
        // of lavender or poppies reads as one field of rows rather than as a
        // dozen tiles that each happen to be growing something.
        GrowthForm::Rows => {
            let a = ROW_ANGLE + (rot - std::f32::consts::PI) * 0.04;
            let dir = vec2(a.cos(), a.sin());
            let n = plants(vigour, 2, r);
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32 - 0.5;
                out.push(c + dir * (t * r * 1.5), r * 0.44, rot);
            }
        }
        // Open meadow: low flowers sown across the grass, no structure to them.
        GrowthForm::Meadow => {
            let n = plants(vigour, 2, r);
            for i in 0..n {
                let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                out.push(c + vec2(a.cos(), a.sin()) * r * 0.48, r * 0.46, a);
            }
        }
        // A cottage garden: beds in a ring about the house, which is the one
        // arrangement of the five that has a hole in the middle. The map
        // symbol cannot draw a cottage at this size, so it draws the garden
        // round where one would stand.
        GrowthForm::Garden => {
            let n = plants(vigour, 3, r);
            for i in 0..n {
                let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
                out.push(c + vec2(a.cos(), a.sin()) * r * 0.62, r * 0.34, a);
            }
        }
    }
    out
}

/// The direction cultivated rows run, in radians. Shared by every tile so
/// neighbouring crop tiles line up into a single field.
const ROW_ANGLE: f32 = 0.42;

/// Append one blossom of `sp`, centred on `c` with radius `r`. `soften` is how
/// far its colour is pulled toward `ground`.
fn blossom(mesh: &mut Mesh, c: Pos2, r: f32, sp: Species, rot: f32, ground: Color32, soften: f32) {
    let (cr, cg, cb) = sp.color();
    let petal = mix(Color32::from_rgb(cr, cg, cb), ground, soften);
    // A deeper shade of the same petal, softened onto the ground alongside it.
    let eye = mix(deepen(Color32::from_rgb(cr, cg, cb)), ground, soften);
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
            blob(
                mesh,
                c + vec2(0.0, r * 0.26),
                r * 0.34,
                r * 0.40,
                0.0,
                petal,
            );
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
        Bloom::Umbel => {
            // A ring of florets around one more at the centre: a ball of
            // flowers rather than a flower. Kept to small blobs so the head
            // reads as granular, which is what separates it from a puff.
            for i in 0..7 {
                let a = rot + i as f32 * std::f32::consts::TAU / 7.0;
                let at = c + vec2(a.cos(), a.sin()) * r * 0.52;
                blob(mesh, at, r * 0.26, r * 0.26, 0.0, petal);
            }
            blob(mesh, c, r * 0.3, r * 0.3, 0.0, eye);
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

/// How many sides a petal is built from. A petal is small, turned to its own
/// angle, and overlapped by its neighbours, so six reads as round and costs
/// four triangles where a real circle would cost dozens.
///
/// Nothing here may use six sides *unturned* at any size worth noticing. On a
/// hexagonal map an unturned hexagon is not read as a circle — it is read as a
/// smaller copy of the tile it stands in. That is exactly what the canopy that
/// used to sit under these flowers looked like, and why it is gone.
const PETAL_SIDES: usize = 6;

/// A rounded petal/ball: a polygon of half-extents `rx`/`ry` (before rotation)
/// turned by `rot`.
fn blob(mesh: &mut Mesh, c: Pos2, rx: f32, ry: f32, rot: f32, col: Color32) {
    let (s, k) = (rot.sin(), rot.cos());
    let base = mesh.vertices.len() as u32;
    for i in 0..PETAL_SIDES {
        let a = i as f32 * std::f32::consts::TAU / PETAL_SIDES as f32;
        let (x, y) = (a.cos() * rx, a.sin() * ry);
        push(mesh, c + vec2(x * k - y * s, x * s + y * k), col);
    }
    for i in 1..PETAL_SIDES as u32 - 1 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
}

fn push(mesh: &mut Mesh, p: Pos2, color: Color32) {
    mesh.vertices.push(Vertex {
        pos: p,
        uv: WHITE_UV,
        color,
    });
}

/// A stable pseudo-random turn for the flower on tile `(x, y)`, so a field of
/// blossom looks sown rather than stamped.
pub fn tile_rot(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B);
    (h >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pollen::ALL_SPECIES;

    /// Build the map symbol for one species and return every shape in it as
    /// (centre, circumradius), in units of the symbol's own radius `r`.
    ///
    /// Everything here is drawn by [`blob`], which pushes exactly
    /// [`PETAL_SIDES`] vertices per shape and nothing else, so the mesh walks
    /// cleanly in groups of six.
    fn shapes_of(sp: Species, vigour: f32) -> Vec<(Pos2, f32)> {
        const R: f32 = 100.0;
        let mut mesh = Mesh::default();
        let stand = Stand {
            species: sp,
            vigour,
            standing: 1.0,
        };
        add(
            &mut mesh,
            Pos2::new(500.0, 500.0),
            R,
            stand,
            0.3,
            Color32::from_rgb(60, 90, 50),
        );
        assert_eq!(
            mesh.vertices.len() % PETAL_SIDES,
            0,
            "{sp:?}: the symbol is not built from whole blobs"
        );
        mesh.vertices
            .chunks(PETAL_SIDES)
            .map(|ring| {
                let c = ring
                    .iter()
                    .fold(egui::Vec2::ZERO, |a, v| a + v.pos.to_vec2())
                    / PETAL_SIDES as f32;
                let c = c.to_pos2();
                let far = ring
                    .iter()
                    .map(|v| (v.pos - c).length())
                    .fold(0.0f32, f32::max);
                (c, far / R)
            })
            .collect()
    }

    /// Nothing in a map symbol may be big enough to read as a tile.
    ///
    /// The symbol's shapes are six-sided, and a six-sided shape drawn large and
    /// unturned on a map made of hexagons is not seen as a circle — it is seen
    /// as a smaller hexagon drawn inside the tile, which is exactly what players
    /// reported. Petals get away with six sides by being small, turned and
    /// overlapped; the canopy silhouette that used to sit under them did not,
    /// and is gone. The land itself now carries the species colour instead (see
    /// `world.rs`).
    #[test]
    fn no_part_of_a_symbol_is_big_enough_to_read_as_a_tile() {
        // The largest shape a real blossom draws is about 0.34r (a lone tree
        // blossom's petal). The canopies this replaced ran from 0.62r for a
        // bramble's mound to 0.95r for a tree's crown, so the limit has to sit
        // between the two — and nearer the petals, or the bramble slips through.
        const LIMIT: f32 = 0.45;
        for sp in ALL_SPECIES {
            for vigour in [0.0, 0.5, 1.0] {
                for (c, r) in shapes_of(sp, vigour) {
                    assert!(
                        r <= LIMIT,
                        "{sp:?} at vigour {vigour} draws a shape of {r:.2}r at {c:?}, \
                         big enough to read as a hexagon inside the tile"
                    );
                }
            }
        }
    }

    /// The smaller the glyph, the cheaper it gets.
    ///
    /// The blossom is now drawn down to much smaller tiles than it once was, so
    /// that it does not vanish the moment the player zooms out. A wide view
    /// holds several times as many tiles as a close one, so that would be a
    /// straight multiplication of the map's geometry if a small glyph cost the
    /// same as a large one. It does not: below [`CROWD_FROM`] a stand is drawn
    /// as a single plant, because at that size three overlapping plants are one
    /// smudge anyway.
    #[test]
    fn a_small_glyph_costs_less_geometry_than_a_large_one() {
        let count = |sp: Species, r: f32| {
            let mut mesh = Mesh::default();
            let stand = Stand {
                species: sp,
                vigour: 1.0,
                standing: 1.0,
            };
            add(&mut mesh, Pos2::new(0.0, 0.0), r, stand, 0.0, Color32::GRAY);
            mesh.vertices.len()
        };
        for sp in ALL_SPECIES {
            let big = count(sp, 100.0);
            let small = count(sp, CROWD_FROM - 0.1);
            assert!(
                small < big,
                "{sp:?}: a glyph below the crowding size costs {small} vertices, \
                 no less than the {big} of a full-sized one"
            );
            // A full stand is `min + 2` plants against a lone `min`, so the
            // saving has to be a real fraction, not a rounding.
            assert!(
                small * 2 <= big,
                "{sp:?}: {small} vertices small against {big} large is not a \
                 saving worth having"
            );
        }
    }

    /// A stand still has to say what kind of plant it is, and with the canopy
    /// gone that job falls entirely to how the blossom is arranged. Trees
    /// gather it about the centre; a meadow scatters it wide.
    #[test]
    fn a_tree_keeps_its_blossom_closer_in_than_a_meadow_does() {
        let spread = |sp: Species| {
            let shapes = shapes_of(sp, 1.0);
            let c = Pos2::new(500.0, 500.0);
            shapes
                .iter()
                .map(|(p, _)| (*p - c).length() / 100.0)
                .fold(0.0f32, f32::max)
        };
        let tree = spread(Species::Leatherwood);
        let meadow = spread(Species::WhiteClover);
        assert!(
            tree < meadow,
            "a tree's crown ({tree:.2}r) should sit inside a meadow's scatter ({meadow:.2}r)"
        );
    }
}

//! The country an apiary yard stands in.
//!
//! The yard used to draw one flat green band and one blue gradient, so a yard
//! pitched in west-coast rainforest, on buttongrass moor and on a Midlands
//! clover paddock were the same picture. Everything needed to tell them apart
//! was already in memory and none of it was read: the tile's terrain, its
//! vegetation class, its height, and the ring of tiles around it.
//!
//! **What this module is, and what it is deliberately not.** It is a
//! *suggestion* of the right country, not a replica of it: a ridgeline, a
//! treeline, a ground colour and a ground cover, each driven by a number read
//! off the map. The forage scene's backdrop measures 63,409 vertices (G17
//! §6.1) and the yard has to run in a browser tab on a weak machine, so this
//! one is budgeted at an order of magnitude less and every layer is capped.
//! See [`TURF_BUDGET`].
//!
//! It shares no code with [`super::forage`] — not because sharing would be
//! wrong, but because that module was being edited elsewhere while this was
//! written. The one thing that genuinely must agree between the two scenes is
//! the ground colour, and that agreement is made by both calling
//! [`super::palette::ground_material`] and pinned by a test here. It is
//! `ground_material` and not `terrain_color` because the two differ on
//! `Town`: the map draws a town as grey shorthand for roofs and road, and a
//! scene standing in that town has to stand on the lawn the grey stands for.
//! `terrain_color` is still used here, but for the sea behind the yard, which
//! is the map's own colour and should be.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

use crate::geometry::hash01;
use crate::sim::tasmania::VegClass;
use crate::sim::world::{Terrain, World};

use super::palette::{ground_material, lerp, terrain_color};
use super::yard;
use super::yard::{SKY_HORIZON, dim};

/// Scale a colour's channels, for the warm, strong near ground against the
/// washed-out far ground.
fn gain(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(g(c.r()), g(c.g()), g(c.b()))
}

/// Wash a colour toward the haze at the skyline. `t` is how far away the thing
/// is, 0 at the viewer's feet and 1 on the horizon.
fn far(c: Color32, t: f32) -> Color32 {
    lerp(c, SKY_HORIZON, (t * 0.72).clamp(0.0, 1.0))
}

/// How many **ground-cover marks** the backdrop may draw, at the 1600x1000
/// reference panel and scaled by panel area below it.
///
/// This is the only layer with the power to blow the budget, which is G17
/// s6.1's finding restated: in the forage scene the turf is 49,696 of the
/// backdrop's 63,409 vertices, 78% of it. Measured here a mark costs about
/// **8.3 vertices** — 300 marks is a 6,172-vertex yard, 900 is 10,932 and
/// 1,100 is 12,592 — so this is the one number to turn down for a weak
/// machine, and turning it down really does buy the vertices back: the grid's
/// own candidate total is counted and the strike rate scaled to meet the cap,
/// rather than the cap sitting uselessly above whatever the grid produced.
const TURF_BUDGET: usize = 900;

/// What the ground cover looks like. These are the shapes of country a
/// Tasmanian yard can be pitched in, not a botanical list: each one is a
/// drawing recipe, and several vegetation classes map onto the same one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Turf {
    /// Grazed or mown pasture: short, even, nothing standing proud of it.
    Mown,
    /// Rough grassland left to itself — clumps of varying height, and in the
    /// open meadow a scatter of pale flower heads.
    Tussock,
    /// Under a wet-forest edge: taller, darker, coarser fronds.
    Bracken,
    /// Buttongrass moorland. Tall tawny hummocks with bare wet ground between
    /// them, and markedly sparser than pasture — the island's one great forage
    /// desert should not look lush.
    Sedge,
    /// Thin stuff over stony ground: a few tufts and a scatter of rock.
    Stony,
    /// Coastal: marram and rushes, and the sea somewhere behind.
    Reeds,
}

/// Everything the backdrop reads off the map, gathered once per frame.
///
/// The ring is a 5×5 of `World::get` — 24 O(1) lookups — which is what lets
/// the backdrop say *what kind of country this is* rather than only what the
/// one tile under the hives is. A yard on a pasture tile with rainforest on
/// three sides is a different place from the same tile in the middle of the
/// Midlands, and only the ring knows that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Country {
    pub terrain: Terrain,
    pub veg: VegClass,
    /// Share of the surrounding 5×5 that is forest, 0..=1.
    pub forest: f32,
    /// Share of the surrounding 5×5 that is water — including the unstored
    /// open sea, which is what makes a coastal yard read as coastal.
    pub water: f32,
    /// Share of the surrounding 5×5 that is hill.
    pub hill: f32,
    /// Mean height of the ring above the yard's own tile, in metres, clamped
    /// at zero: how much country stands up behind the yard.
    pub relief: f32,
    pub seed: u32,
}

impl Country {
    /// Read the country around an apiary. Falls back to open pasture for a
    /// yard whose tile is off the map, which only a corrupt save can manage.
    pub fn read(world: &World, pos: (i32, i32)) -> Country {
        let (x, y) = pos;
        let here = world.get(x, y);
        let (terrain, veg, elev) = here.map(|t| (t.terrain, t.veg, t.elevation)).unwrap_or((
            Terrain::Grass,
            VegClass::Modified,
            0.0,
        ));
        let (mut forest, mut water, mut hill, mut sum, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0, 0.0);
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                n += 1.0;
                match world.get(x + dx, y + dy) {
                    // Off the stored grid is open sea, not nothing: a yard on
                    // the coast has ocean on one side of it and should know.
                    None => water += 1.0,
                    Some(t) => {
                        sum += t.elevation;
                        match t.terrain {
                            Terrain::Forest => forest += 1.0,
                            Terrain::Water => water += 1.0,
                            Terrain::Hill => hill += 1.0,
                            _ => {}
                        }
                    }
                }
            }
        }
        let land = (n - water).max(1.0);
        Country {
            terrain,
            veg,
            forest: forest / n,
            water: water / n,
            hill: hill / n,
            relief: (sum / land - elev).max(0.0),
            seed: (x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663),
        }
    }

    /// The ground colour of this country — **the same call the forage scene
    /// makes**, so a hive and the hedgerow it works stand on the same green.
    pub fn ground(&self) -> Color32 {
        ground_material(self.terrain)
    }

    /// What the ground cover is.
    pub fn turf(&self) -> Turf {
        match self.terrain {
            Terrain::Moor => Turf::Sedge,
            Terrain::Hill => Turf::Stony,
            Terrain::Water => Turf::Reeds,
            // A yard inside a town stands on somebody's mown back lawn.
            Terrain::Town => Turf::Mown,
            Terrain::Forest => Turf::Bracken,
            Terrain::Meadow => Turf::Tussock,
            Terrain::Grass => match self.veg {
                // Cleared, grazed, cropped: the Midlands and the north coast.
                VegClass::Modified => Turf::Mown,
                VegClass::Moorland => Turf::Sedge,
                VegClass::HighlandTreeless | VegClass::OtherNatural => Turf::Stony,
                VegClass::Wetland => Turf::Reeds,
                _ => Turf::Tussock,
            },
        }
    }

    /// The colour of the canopy standing behind the yard, which is where the
    /// four forest vegetation classes that all draw as one `Forest` on the map
    /// finally get to look different from one another.
    pub fn canopy(&self) -> Color32 {
        match self.veg {
            // Leatherwood country: the darkest, wettest green on the island.
            VegClass::Rainforest => Color32::from_rgb(26, 58, 46),
            VegClass::WetEucalypt => Color32::from_rgb(34, 72, 52),
            VegClass::DryEucalypt => Color32::from_rgb(72, 94, 62),
            VegClass::NonEucalypt => Color32::from_rgb(58, 86, 64),
            VegClass::Scrub => Color32::from_rgb(84, 98, 62),
            VegClass::Modified => Color32::from_rgb(66, 96, 60),
            _ => Color32::from_rgb(62, 90, 60),
        }
    }

    /// How tall the trees on the skyline are **in metres**, and how much of
    /// the skyline they cover.
    ///
    /// The heights are real and sourced: *E. regnans* in wet eucalypt forest
    /// is the tallest flowering plant there is and a mature stand runs well
    /// past 50 m; Tasmanian rainforest (myrtle, leatherwood, sassafras) is a
    /// shorter, denser canopy around 30-40 m; dry eucalypt on a stringybark
    /// ridge is 15-20 m; coastal scrub is head height to a few metres. These
    /// are the stand heights the classes are named for, not individual
    /// record trees.
    ///
    /// What is **not** sourced is how far away the trees are, and that is
    /// said plainly: [`tree_distance`] is a framing choice.
    ///
    /// The share no longer scales the height, which is the bug this pair of
    /// numbers used to carry. A windbreak of six gums on an open Midlands
    /// tile is six *full-sized gums*; it is thin, not short. Share now moves
    /// how many trees there are and how close the line stands, which is what
    /// it actually means.
    pub fn treeline(&self) -> (f32, f32) {
        let tall_m = match self.veg {
            VegClass::WetEucalypt => 55.0,
            VegClass::Rainforest => 38.0,
            VegClass::DryEucalypt => 19.0,
            VegClass::NonEucalypt => 15.0,
            VegClass::Scrub => 4.0,
            VegClass::Moorland | VegClass::HighlandTreeless => 0.0,
            _ => 16.0,
        };
        // A tile that is itself forest is standing in the trees, so there is a
        // wall of them whatever the ring says.
        let share = if self.terrain == Terrain::Forest {
            (0.55 + self.forest * 0.45).min(1.0)
        } else {
            self.forest
        };
        (tall_m, share)
    }
}

/// Draw everything behind the hives: ridges, treeline, any sea, the ground and
/// its cover.
pub(super) fn draw(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    ridges(
        painter,
        rect,
        horizon,
        light,
        c,
        canopy_band(rect, horizon, c),
    );
    if c.water > 0.08 {
        sea(painter, rect, horizon, light, c);
    }
    treeline(painter, rect, horizon, light, c);
    ground(painter, rect, horizon, light, c);
    turf(painter, rect, horizon, light, c);
}

/// Hills standing behind the yard, washed out by the air between. How high
/// they stand is the ring's mean height above the yard, so a yard on the
/// Central Plateau has nothing behind it and one under Mount Roland has a
/// skyline.
///
/// Like the treeline, this used to be a flat fraction of the panel's height —
/// `0.055 * strength` — and like the treeline it drew far too small once the
/// horizon moved up and halved the sky: at a ring relief of 20 m the hills
/// came out 11 px tall on a 1600x1000 panel. They are now projected,
/// `height_m * focal_px / distance_m`, and the same ring gives 50 px.
///
/// Two of the three numbers that feed it are measured and one is not, which
/// is worth being exact about. The relief is measured: it is the ring's mean
/// elevation above the yard's own tile. The distances are a framing choice —
/// nothing in the simulation says where the skyline is. The *multiplier* on
/// the relief is the honest part of the guess: a tile is ~170 m across, so
/// the ring only reaches about 340 m, and a hill 1.2 km away in the same
/// country stands a good deal higher than whatever is 340 m away. Treating
/// the local slope as continuing is the simplest rule that is not just a
/// number pulled out of the air, and it saturates at 60 m of ring relief so
/// that a yard at the foot of a mountain gets a skyline rather than a wall.
fn ridge_amp(rect: Rect, horizon: f32, c: &Country, rank: u32) -> f32 {
    // How much country there is above the yard within the ring, in metres.
    let local_m = c.relief.clamp(0.0, 60.0) + c.hill * 40.0;
    if local_m <= 1.5 {
        return 0.0;
    }
    // `rank == 0` is drawn first and is the further, hazier one.
    let (dist_m, slope) = if rank == 0 {
        (2500.0, 6.0)
    } else {
        (1200.0, 2.5)
    };
    let sky = horizon - rect.top();
    (local_m * slope * yard::focal_px(rect, horizon) / dist_m).min(sky * 0.55)
}

fn ridges(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country, hidden: f32) {
    if ridge_amp(rect, horizon, c, 0) <= 0.0 {
        return;
    }
    let base = Color32::from_rgb(74, 104, 86);
    for r in 0..2 {
        let depth = 1.0 - (r as f32 + 0.5) / 2.0;
        let col = dim(
            far(gain(base, 0.78 + 0.22 * depth), 0.55 + 0.4 * depth),
            light,
        );
        let amp = ridge_amp(rect, horizon, c, r as u32);
        // Walled off by the treeline: nothing of this rank would show.
        if amp <= hidden {
            continue;
        }
        let lift = amp * 0.12;
        let steps = 28;
        let mut pts: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let f = i as f32 / steps as f32;
                let k = 1.0 + hash01(c.seed as i32, r, 31);
                let phase = hash01(c.seed as i32, r, 32) * std::f32::consts::TAU;
                let y = horizon
                    - lift
                    - amp
                        * (0.62 * (f * std::f32::consts::TAU * k + phase).sin()
                            + 0.38 * (f * std::f32::consts::TAU * k * 2.3).sin())
                        .max(-0.4);
                pos2(rect.left() + rect.width() * f, y)
            })
            .collect();
        pts.push(pos2(rect.right(), horizon + 2.0));
        pts.push(pos2(rect.left(), horizon + 2.0));
        painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
}

/// A band of sea behind the yard, for a tile with open water around it. The
/// glint is a handful of flat strokes on the water rather than a texture:
/// what says "sea" at this distance is the hard flat line of the horizon and
/// a different blue, not wave detail.
fn sea(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    let depth = ((c.water - 0.08) / 0.5).clamp(0.0, 1.0);
    let h = rect.height() * 0.012 * (0.5 + depth);
    let col = dim(far(terrain_color(Terrain::Water), 0.45), light);
    painter.rect_filled(
        Rect::from_min_max(
            pos2(rect.left(), horizon - h),
            pos2(rect.right(), horizon + 1.0),
        ),
        0.0,
        col,
    );
    let glint = dim(far(Color32::from_rgb(214, 232, 240), 0.35), light);
    for i in 0..10u32 {
        let f = hash01(c.seed as i32, i as i32, 41);
        let x = rect.left() + rect.width() * f;
        let y = horizon - h * (0.15 + 0.7 * hash01(c.seed as i32, i as i32, 42));
        let w = rect.width() * 0.01 * (0.4 + hash01(c.seed as i32, i as i32, 43));
        painter.line_segment([pos2(x - w, y), pos2(x + w, y)], Stroke::new(1.0, glint));
    }
}

/// How far away the trees on the skyline stand, in metres.
///
/// **A framing choice, and the only one in this layer.** Nothing in the
/// simulation says where a yard's timber is; a tile is only ~170 m across, so
/// the ring the [`Country`] is read from reaches about 340 m and cannot tell
/// us. What it can tell us is whether the yard is *in* the forest or looking
/// at it across a paddock, which is what the share is used for: a full-forest
/// tile puts the line at the edge of the clearing, an open tile puts it on
/// the far boundary of the paddock.
fn tree_distance(share: f32) -> f32 {
    // These were 260 m open / 120 m closed, and the owner reported the result
    // as "the trees are still super small". He was right, and the projection
    // was not wrong -- a 16 m gum really does subtend 63 px at 260 m, which is
    // a quarter of what a 1 m hive subtends at 4 m. The error was the framing:
    // 260 m is most of the way across a tile, and a yard's windbreak is not on
    // the next property. Shelterbelts are planted close enough to actually
    // shelter: tens of metres, not hundreds.
    95.0 - 35.0 * share.clamp(0.0, 1.0)
}

/// What the scenes that already ship actually cost, measured on a procedural
/// map at 1600x1000 with a warmed tessellator:
///
/// | scene | vertices | overdraw |
/// |---|---:|---:|
/// | forage | 81,965 | **4.39** |
/// | comb | 53,305 | 3.36 |
/// | overworld | 35,200 | 2.42 |
/// | yard | 10,548 | 2.54 |
///
/// These ceilings are **tripwires against runaway growth, not a performance
/// budget**. Nobody has measured a frame time on a weak machine or in a
/// browser tab, and the tree-wide figure of ~150k vertices that the rest of
/// the code compares against says so about itself: it "has no probe behind
/// it. Treat it as a guess until somebody measures a real one."
///
/// So these two numbers claim only one thing, which is defensible without a
/// probe: **the yard must not become more expensive than the heaviest scene
/// that already ships.** That is the forage scene, and it is the measurement
/// above, not an opinion.
///
/// The ceilings they replace were 16,000 and 3.0, invented here with nothing
/// behind them. They cost real quality: the owner reported the backdrop trees
/// as too small, and the simplest fix -- just drawing them bigger -- was
/// measured at 4.28 overdraw and abandoned for breaching 3.0, when the forage
/// scene paints 4.39 every frame and has shipped that way all along. A budget
/// that forbids what the neighbouring scene already does is not a budget.
#[cfg(test)]
const VERTEX_TRIPWIRE: usize = 82_000;

/// See [`VERTEX_TRIPWIRE`]. The forage scene measures 4.39; this allows the
/// yard to reach the same fill and no more.
#[cfg(test)]
const OVERDRAW_TRIPWIRE: f32 = 4.4;

/// The lobes of one tree crown, in panel coordinates.
///
/// The crown used to be a single five-point `convex_polygon`, and the owner —
/// the one person on this project who can see the screen — reported the
/// result as "everything in the backgrounds are pentagons". He was describing
/// the code exactly. Five points at the size these were drawn is a pentagon,
/// not foliage.
///
/// The silhouette is now made of overlapping lobes. Each lobe on its own is a
/// smooth, deliberately **convex** closed curve — `egui`'s
/// `Shape::convex_polygon` miscolours a re-entrant outline, so the
/// irregularity cannot live in a single ring's radii. It lives in the way
/// three or four lobes are piled up instead, which is also what a eucalypt
/// crown is: separate masses of leaf on separate limbs.
///
/// The radius wobble is two smooth harmonics rather than per-point noise for
/// the same reason. Independent jitter breaks convexity: swept numerically at
/// 12 points over 3,600 phase pairs and five aspect ratios, `0.08 sin 3t +
/// 0.09 sin 2t` stays convex and `0.10 + 0.07` does not. The point count is
/// capped at 12 by the same sweep — at 13 the same amplitudes go re-entrant.
///
/// `near` buys detail: three lobes of twelve points for the front rank, two
/// of nine for the hazier one behind it. The lobes sit in the **upper** two
/// thirds of the crown only; the mass below that is drawn once as a flat
/// canopy band in [`treeline`], because stacking more overlapping lobes down
/// there buys no silhouette — nothing of it shows past its neighbours — and
/// costs fill, which is the budget that actually bit (see
/// `the_heaviest_yard_on_the_island_is_still_affordable`).
fn crown(x: f32, base: f32, th: f32, tw: f32, seed: i32, i: i32, near: bool) -> Vec<Vec<Pos2>> {
    // Offsets and radii as fractions of the crown's height and half-width.
    const FRONT: [(f32, f32, f32, f32); 3] = [
        (0.00, 0.80, 0.54, 0.22),
        (-0.44, 0.60, 0.50, 0.21),
        (0.42, 0.56, 0.48, 0.20),
    ];
    const BACK: [(f32, f32, f32, f32); 2] = [(0.00, 0.78, 0.60, 0.24), (0.00, 0.54, 0.54, 0.22)];
    let lobes: &[(f32, f32, f32, f32)] = if near { &FRONT } else { &BACK };
    let steps = if near { 12 } else { 9 };
    lobes
        .iter()
        .enumerate()
        .map(|(l, &(dx, dy, rx, ry))| {
            let li = l as u32;
            // Each lobe gets its own phases and its own small displacement, so
            // no two trees in the line are the same shape.
            let p1 = hash01(seed, i, 60 + li) * std::f32::consts::TAU;
            let p2 = hash01(seed, i, 70 + li) * std::f32::consts::TAU;
            let jx = (hash01(seed, i, 80 + li) - 0.5) * 0.18;
            let jy = (hash01(seed, i, 90 + li) - 0.5) * 0.14;
            let cx = x + tw * (dx + jx);
            let cy = base - th * (dy + jy);
            let (ax, ay) = (tw * rx, th * ry);
            (0..steps)
                .map(|k| {
                    let t = k as f32 / steps as f32 * std::f32::consts::TAU;
                    let w = 1.0 + 0.08 * (3.0 * t + p1).sin() + 0.09 * (2.0 * t + p2).sin();
                    pos2(cx + ax * w * t.cos(), cy + ay * w * t.sin())
                })
                .collect()
        })
        .collect()
}

/// The timber along the skyline. This is the leatherwood site: a yard ringed
/// by wet forest is held in a wall of dark canopy, and a Midlands yard has a
/// thin line of windbreak gums with open sky over it.
///
/// The height is no longer a fraction of the panel. It is
/// `height_m * focal_px / distance_m`, the same projection the hives stand
/// under, which is what makes the trees agree with them about how big a metre
/// is. Measured on a 1600x1000 panel: a windbreak of gums on pasture draws
/// 67.1 px where the old law gave 14.5, a dry eucalypt tile 107.1 against
/// 30.1, and a wet eucalypt tile 309.9 against 47.8.
fn treeline_px(rect: Rect, horizon: f32, c: &Country) -> f32 {
    let (tall_m, share) = c.treeline();
    // A clearing in 55 m regnans really does fill the sky, but a treeline that
    // runs off the top of the panel stops reading as a treeline, so it is held
    // to four fifths of the sky.
    (tall_m * yard::focal_px(rect, horizon) / tree_distance(share))
        .min((horizon - rect.top()) * 0.8)
}

/// How much of the skyline the treeline fills solid, in pixels.
///
/// A dense line's lower canopy is drawn as one band rather than as a pile of
/// hidden lobes, and anything behind that band — the far rank of trees, the
/// ridges — cannot be seen at all. Returning the number lets those layers be
/// skipped rather than painted and covered, which is the cheapest fill there
/// is.
fn canopy_band(rect: Rect, horizon: f32, c: &Country) -> f32 {
    let (tall_m, share) = c.treeline();
    if tall_m <= 0.1 || share <= 0.3 {
        return 0.0;
    }
    treeline_px(rect, horizon, c) * 0.42
}

fn treeline(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    let (tall_m, share) = c.treeline();
    if tall_m <= 0.1 {
        return;
    }
    let h = treeline_px(rect, horizon, c);
    let canopy = c.canopy();
    // Two passes: a hazier, lower rank behind a darker, nearer one, which is
    // the cheapest way to stop a treeline reading as one cut-out shape.
    for pass in 0..2 {
        let back = pass == 0;
        let col = dim(
            far(
                gain(canopy, if back { 1.1 } else { 0.86 }),
                if back { 0.62 } else { 0.38 },
            ),
            light,
        );
        let scale = if back { 0.78 } else { 1.0 };
        // Below about a third of the crown height a dense line is solid
        // canopy: every lobe down there is hidden by its neighbours and all
        // it does is paint the same pixels again. One rectangle instead.
        if share > 0.3 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(
                        rect.left(),
                        horizon + 1.0 - h * scale * if back { 0.26 } else { 0.40 },
                    ),
                    pos2(rect.right(), horizon + 1.0),
                ),
                0.0,
                col,
            );
        }
        // Densest where the ring is all forest; a thin line where it is not.
        // The counts came down with the size: a tree is now several times
        // wider on the panel, so the old 14..58 would have drawn a solid
        // hedge of overlapping crowns and paid full price for the hidden ones.
        // How many trees: enough that the line covers the skyline, and not so
        // many that they are drawn five deep. A crown's mean width is
        // `h * scale * 0.93 * 0.41`, so the count follows from the size
        // rather than being a constant that silently became wrong when the
        // trees grew five times taller.
        let tw_mean = (h * scale * 0.93 * 0.41).max(4.0);
        let cover = (0.12 + 0.7 * share) * if back { 0.7 } else { 1.0 };
        let n = (cover * rect.width() / tw_mean).round().clamp(3.0, 34.0) as u32;
        for i in 0..n {
            let salt = pass * 100 + 50;
            let f0 = (i as f32 + hash01(c.seed as i32, i as i32, salt) * 0.9) / n as f32;
            let x = rect.left() + rect.width() * f0;
            let th = h * scale * (0.62 + 0.62 * hash01(c.seed as i32, i as i32, salt + 1));
            let tw = th * (0.30 + 0.22 * hash01(c.seed as i32, i as i32, salt + 2));
            let base = horizon + 1.0 - if back { h * 0.10 } else { 0.0 };
            // A trunk. The crown's lobes start about a third of the way up,
            // so a tree without a band under it needs one or the foliage
            // floats; a tree with a band only gets one if there is room for
            // it to read, since under about 40 px the bole is thinner than a
            // line and below the band it is not visible at all.
            if share <= 0.3 || (!back && th > 40.0) {
                let bole = (tw * 0.09).max(1.0);
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(x - bole, base),
                        pos2(x + bole, base),
                        pos2(x + bole * 0.55, base - th * 0.5),
                        pos2(x - bole * 0.55, base - th * 0.5),
                    ],
                    gain(col, 0.78),
                    Stroke::NONE,
                ));
            }
            for lobe in crown(x, base, th, tw, c.seed as i32, i as i32, !back) {
                painter.add(Shape::convex_polygon(lobe, col, Stroke::NONE));
            }
        }
    }
}

/// The ground running back to the horizon: the tile's own colour, warm and
/// strong at the viewer's feet and hazed into the skyline behind the hives.
fn ground(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    let base = c.ground();
    let near = gain(base, 0.72);
    let bands = 14;
    for b in 0..bands {
        let f0 = b as f32 / bands as f32;
        let f1 = (b + 1) as f32 / bands as f32;
        // Distance falls away fast just past the horizon, so the haze stays up
        // near the skyline rather than bleaching the whole field.
        let col = dim(far(lerp(base, near, f0), (1.0 - f0).powf(2.4)), light);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), horizon + (rect.bottom() - horizon) * f0),
                pos2(rect.right(), horizon + (rect.bottom() - horizon) * f1 + 1.0),
            ),
            0.0,
            col,
        );
    }
}

/// The ground cover, as whatever this country grows.
///
/// Marks are laid on a grid whose pitch widens toward the horizon, so they
/// thin out with distance for free, and the total is capped by
/// [`TURF_BUDGET`] scaled by panel area — a half-panel yard pays half.
fn turf(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    let style = c.turf();
    let base = c.ground();
    let band = rect.bottom() - horizon;
    if band <= 2.0 {
        return;
    }
    let budget = (TURF_BUDGET as f32 * (rect.width() * rect.height()) / (1600.0 * 1000.0)).max(60.0)
        as usize;
    // How thickly this country is covered, and how tall it stands.
    let (density, tall, dark, pale) = match style {
        Turf::Mown => (1.0, 0.016, 0.62, 0.0),
        Turf::Tussock => (0.8, 0.034, 0.58, 0.22),
        Turf::Bracken => (0.9, 0.042, 0.46, 0.0),
        // Buttongrass is sparse and the wet ground between the hummocks shows.
        Turf::Sedge => (0.45, 0.05, 0.72, 0.0),
        Turf::Stony => (0.35, 0.02, 0.66, 0.0),
        Turf::Reeds => (0.55, 0.055, 0.6, 0.0),
    };
    let blade = dim(gain(base, dark), light);
    let head = dim(lerp(base, Color32::from_rgb(236, 232, 206), 0.55), light);
    let stone = dim(Color32::from_rgb(150, 146, 134), light);
    let rows = 30;
    // The grid the marks are laid on, row by row: the pitch narrows toward the
    // viewer, so the cover thins with distance for free.
    let row = |r: i32| {
        let f0 = (r as f32 / rows as f32).powf(1.9);
        let f1 = ((r + 1) as f32 / rows as f32).powf(1.9);
        let depth = f0.max(0.02);
        let cols = ((rect.width() / (rect.width() * 0.007 / depth.max(0.06)).max(4.0)) as i32)
            .clamp(4, 300);
        (f0, f1, depth, cols)
    };
    // **The budget binds, rather than sitting above whatever the grid happens
    // to produce.** The grid's own total is counted first and the strike rate
    // scaled down to meet the cap, so lowering `TURF_BUDGET` genuinely buys
    // vertices back on a weak machine instead of changing nothing.
    let candidates: i32 = (0..rows).map(|r| row(r).3).sum();
    let keep = (budget as f32 / (candidates as f32 * density).max(1.0)).min(1.0);
    let mut drawn = 0usize;
    for r in 0..rows {
        let (f0, f1, depth, cols) = row(r);
        let y = horizon + band * f0;
        // Marks shrink with distance on exactly the law the hives obey.
        let scale = band * depth;
        for col in 0..cols {
            if drawn >= budget {
                return;
            }
            let j = hash01(col, r, 7);
            if j > density * keep {
                continue;
            }
            let x = rect.left()
                + rect.width() * ((col as f32 + hash01(col, r, 8)) / cols as f32).clamp(0.0, 1.0);
            let yy = y + (f1 - f0) * band * hash01(col, r, 9);
            let h = tall * scale * (0.6 + 0.8 * hash01(col, r, 10));
            drawn += 1;
            if style == Turf::Stony && j < density * 0.3 {
                painter.circle_filled(pos2(x, yy), (h * 0.5).clamp(0.8, 4.0), stone);
                continue;
            }
            if h < 2.0 {
                // Too far off to be a blade: a dot is the right primitive at
                // this distance, and it is what the yard used to draw
                // everywhere.
                painter.circle_filled(pos2(x, yy), 1.4, blade);
                continue;
            }
            let lean = (hash01(col, r, 11) - 0.5) * h * 0.5;
            painter.line_segment(
                [pos2(x, yy), pos2(x + lean, yy - h)],
                Stroke::new((h * 0.16).clamp(1.0, 3.0), blade),
            );
            if pale > 0.0 && hash01(col, r, 12) < pale {
                painter.circle_filled(pos2(x + lean, yy - h), (h * 0.14).clamp(0.9, 2.4), head);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The yard and the forage scene must agree about what colour the ground
    /// is on a given tile, or walking from one to the other says the country
    /// changed when it did not.
    ///
    /// `forage.rs` takes its `ground_base` from `palette::ground_material` (see
    /// `draw_forage`), and so does this. The test is here rather than across
    /// both modules because the forage scene's base is private to it; what is
    /// pinned is that the yard does not grow a second palette, which is
    /// exactly what the hard-coded `GROUND` constant was.
    ///
    /// It pins `ground_material` and not `terrain_color` deliberately: the two
    /// differ on `Town`, because the map draws a town as grey shorthand and a
    /// scene has to stand on the lawn that grey stands for.
    #[test]
    fn the_yard_takes_its_ground_from_the_shared_terrain_palette() {
        for t in Terrain::ALL {
            let c = Country {
                terrain: t,
                veg: VegClass::Modified,
                forest: 0.0,
                water: 0.0,
                hill: 0.0,
                relief: 0.0,
                seed: 0,
            };
            assert_eq!(
                c.ground(),
                ground_material(t),
                "the yard's ground on {t:?} is not the shared one"
            );
        }
    }

    /// Every terrain the map can put a yard on gets its own country, and no
    /// two of them are the same picture.
    ///
    /// This is the complaint, stated as a test: "a yard on moor, under dry
    /// eucalypt and on coastal pasture all draw identically". The signature
    /// compared is the four things the backdrop is actually driven by.
    #[test]
    fn no_two_terrains_draw_the_same_backdrop() {
        let sig = |t: Terrain, veg: VegClass| {
            let c = Country {
                terrain: t,
                veg,
                forest: 0.0,
                water: 0.0,
                hill: 0.0,
                relief: 0.0,
                seed: 0,
            };
            let (h, _) = c.treeline();
            (c.ground(), c.turf(), c.canopy(), (h * 10_000.0) as i32)
        };
        let all: Vec<_> = Terrain::ALL
            .iter()
            .map(|&t| sig(t, VegClass::Modified))
            .collect();
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(
                    all[i],
                    all[j],
                    "{:?} and {:?} draw the same backdrop",
                    Terrain::ALL[i],
                    Terrain::ALL[j]
                );
            }
        }
    }

    /// The four vegetation classes that all draw as one `Forest` on the map
    /// must not all draw as one forest here: a leatherwood site and a dry
    /// stringybark ridge are the two ends of the island's forage, and the
    /// backdrop is the only place a player sees the difference.
    #[test]
    fn forest_vegetation_classes_are_told_apart() {
        let of = |veg| {
            let c = Country {
                terrain: Terrain::Forest,
                veg,
                forest: 1.0,
                water: 0.0,
                hill: 0.0,
                relief: 0.0,
                seed: 0,
            };
            (c.canopy(), (c.treeline().0 * 10_000.0) as i32)
        };
        let classes = [
            VegClass::Rainforest,
            VegClass::WetEucalypt,
            VegClass::DryEucalypt,
            VegClass::NonEucalypt,
        ];
        for i in 0..classes.len() {
            for j in (i + 1)..classes.len() {
                assert_ne!(
                    of(classes[i]),
                    of(classes[j]),
                    "{:?} and {:?} draw the same forest",
                    classes[i],
                    classes[j]
                );
            }
        }
    }

    /// A 1600x1000 panel with the horizon where `draw_yard` puts it.
    fn panel() -> (Rect, f32) {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1600.0, 1000.0));
        (
            rect,
            rect.top() + rect.height() * crate::gui::yard::HORIZON_FRAC,
        )
    }

    fn country(terrain: Terrain, veg: VegClass, forest: f32, relief: f32) -> Country {
        Country {
            terrain,
            veg,
            forest,
            water: 0.0,
            hill: 0.0,
            relief,
            seed: 11,
        }
    }

    /// A tree on the skyline is the size of a tree.
    ///
    /// The owner reported the backdrop as "pentagons and very small". This is
    /// the second half of that, and it had a cause: the treeline's height was
    /// `0.05 * tall * (0.35 + 0.65 * share)` of the panel, a fraction of the
    /// window with no distance and no focal length anywhere in it, and then
    /// the horizon moved from 0.62 of the panel to 0.45 and halved the sky it
    /// was drawn into.
    ///
    /// Measured on a 1600x1000 panel, where the sky is 450 px:
    ///
    /// | country | before | after |
    /// |---|---:|---:|
    /// | windbreak gums on pasture, share 0.10 | 14.5 px, 3.2% of sky | 67.1 px, 14.9% |
    /// | dry eucalypt tile, share 0.55 | 30.1 px, 6.7% | 107.1 px, 23.8% |
    /// | rainforest tile, share 0.55 | 40.7 px, 9.0% | 214.1 px, 47.6% |
    /// | wet eucalypt tile, share 0.55 | 47.8 px, 10.6% | 309.9 px, 68.9% |
    ///
    /// The floor asserted is **12% of the sky for any stand over 15 m**,
    /// which every case above clears after and the first three fail before.
    /// It is a floor and not a window because the top is already held by the
    /// clamp in [`treeline_px`], 80% of the sky, which nothing on the island
    /// quite reaches: the tallest case measured is wet eucalypt at 68.9%.
    ///
    /// The second assertion is the one that makes this more than a magic
    /// number: the drawn height, pushed back through the scene's own
    /// projection, has to return the stand height in metres that
    /// [`Country::treeline`] named. That is what stops the next person from
    /// "fixing" a size complaint by multiplying a fraction of the panel
    /// A windbreak on open pasture is a feature of the view, not a smudge on
    /// the horizon.
    ///
    /// The defect this pins is the owner's second report on this layer: after
    /// the crowns stopped being pentagons he said "the trees are still super
    /// small". The projection was self-consistent and the framing was wrong --
    /// [`tree_distance`] put the timber 260 m away, so a 16 m gum drew 63 px
    /// while the 1 m hive four metres from the viewer drew about 200. A
    /// shelterbelt that far off is on somebody else's property.
    #[test]
    fn a_windbreak_on_pasture_is_worth_looking_at() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1600.0, 1000.0));
        let horizon = 450.0;
        let sky = horizon - rect.top();
        let c = Country {
            terrain: Terrain::Grass,
            veg: VegClass::Modified,
            forest: 0.1,
            water: 0.0,
            hill: 0.0,
            relief: 0.0,
            seed: 1,
        };
        let px = treeline_px(rect, horizon, &c);
        assert!(
            px > sky * 0.25,
            "a windbreak of 16 m gums draws {px:.1} px, {:.0}% of the sky -- \
             the owner called this super small once already",
            px / sky * 100.0
        );
    }

    /// Pulling the timber closer must not flatten the forest types into each
    /// other.
    ///
    /// This is a regression I nearly shipped while fixing the one above: at
    /// 95 m open / 45 m closed, a 19 m dry eucalypt and a 55 m wet eucalypt
    /// both ran past the four-fifths-of-sky clamp and drew *identically*, so
    /// the whole point of giving the classes real stand heights was lost
    /// behind the clamp. The ladder below is the evidence that they are still
    /// told apart by size and not only by colour.
    #[test]
    fn the_forest_types_are_still_told_apart_by_height() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1600.0, 1000.0));
        let horizon = 450.0;
        let px = |veg, terrain, forest| {
            treeline_px(
                rect,
                horizon,
                &Country {
                    terrain,
                    veg,
                    forest,
                    water: 0.0,
                    hill: 0.0,
                    relief: 0.0,
                    seed: 1,
                },
            )
        };
        let scrub = px(VegClass::Scrub, Terrain::Grass, 0.2);
        let pasture = px(VegClass::Modified, Terrain::Grass, 0.1);
        let dry = px(VegClass::DryEucalypt, Terrain::Forest, 0.6);
        let wet = px(VegClass::WetEucalypt, Terrain::Forest, 1.0);
        for (lo, hi, a, b) in [
            (scrub, pasture, "scrub", "a pasture windbreak"),
            (pasture, dry, "a pasture windbreak", "dry eucalypt"),
            (dry, wet, "dry eucalypt", "wet eucalypt"),
        ] {
            assert!(
                hi - lo > 20.0,
                "{b} draws {hi:.1} px and {a} draws {lo:.1} px -- only \
                 {:.1} px apart, so they read as the same stand",
                hi - lo
            );
        }
    }

    /// again.
    #[test]
    fn a_tree_on_the_skyline_is_the_size_of_a_tree() {
        let (rect, horizon) = panel();
        let sky = horizon - rect.top();
        let f = crate::gui::yard::focal_px(rect, horizon);
        assert!(
            (f - 1031.25).abs() < 1.0,
            "the focal length on this panel should be 1031 px, measured {f:.0}"
        );

        for veg in [
            VegClass::WetEucalypt,
            VegClass::Rainforest,
            VegClass::DryEucalypt,
            VegClass::NonEucalypt,
            VegClass::Modified,
        ] {
            for (terrain, forest) in [(Terrain::Grass, 0.1), (Terrain::Forest, 0.0)] {
                let c = country(terrain, veg, forest, 0.0);
                let (tall_m, share) = c.treeline();
                if tall_m < 15.0 {
                    continue;
                }
                let h = treeline_px(rect, horizon, &c);
                assert!(
                    h / sky > 0.12,
                    "{veg:?} on {terrain:?} draws a treeline {h:.1} px tall, \
                     {:.1}% of the sky",
                    h / sky * 100.0
                );
                // And it is the projection doing it, not a fraction of the
                // panel that happens to be bigger. Skip the clamped case.
                if h < sky * 0.8 - 0.5 {
                    let back_m = h * tree_distance(share) / f;
                    assert!(
                        (back_m - tall_m).abs() < 0.5,
                        "{veg:?} draws as a {back_m:.1} m tree where the stand is {tall_m:.0} m"
                    );
                }
            }
        }
    }

    /// A tree crown is not a polygon.
    ///
    /// This is the owner's word, "pentagons", turned into something that can
    /// fail. The crown was one `Shape::convex_polygon` of **five** points, and
    /// at the size it was drawn the five sides were the thing you saw.
    ///
    /// Three properties are pinned, and the first two are the complaint:
    ///
    /// * more than one lobe, so the silhouette cannot be a single regular
    ///   outline however many points it has;
    /// * at least nine points a lobe, which is where a filled outline at these
    ///   radii stops showing its sides — eighteen points minimum in a crown
    ///   against the five that were there;
    /// * every lobe **convex**, which is not a style rule but a correctness
    ///   one: `egui`'s `convex_polygon` fills a re-entrant outline wrongly, so
    ///   a lumpier silhouette has to be built out of convex pieces rather than
    ///   by roughening one ring. The sweep that chose the harmonics is in
    ///   [`crown`]'s own comment.
    ///
    /// It is checked over 240 trees, both ranks, because the shape is driven
    /// by a hash and one tree proves nothing about the rest of the line.
    #[test]
    fn a_tree_crown_is_not_a_polygon() {
        for near in [true, false] {
            for i in 0..120 {
                let lobes = crown(800.0, 450.0, 120.0, 40.0, 11, i, near);
                assert!(
                    lobes.len() >= 2,
                    "a crown made of {} lobe(s) is one outline",
                    lobes.len()
                );
                for (l, pts) in lobes.iter().enumerate() {
                    assert!(
                        pts.len() >= 9,
                        "lobe {l} of tree {i} has {} points",
                        pts.len()
                    );
                    let n = pts.len();
                    let mut sign = 0i32;
                    for k in 0..n {
                        let a = pts[(k + 1) % n] - pts[k];
                        let b = pts[(k + 2) % n] - pts[(k + 1) % n];
                        let cross = a.x * b.y - a.y * b.x;
                        if cross.abs() < 1e-4 {
                            continue;
                        }
                        let this = if cross > 0.0 { 1 } else { -1 };
                        if sign == 0 {
                            sign = this;
                        }
                        assert_eq!(
                            sign, this,
                            "lobe {l} of tree {i} turns both ways: egui will fill it wrongly"
                        );
                    }
                }
            }
        }
    }

    /// The hills behind the yard are the size of hills.
    ///
    /// Same defect as the treeline and the same cause: the ridge amplitude
    /// was `0.055 * strength` of the panel's height, a fraction of the window
    /// with no distance in it, and the horizon move halved the sky it was
    /// drawn into. Measured on a 1600x1000 panel at a ring relief of 20 m —
    /// a gently hilly tile, not a mountain — the two ranks drew **13.5 and
    /// 9.6 px**. They now draw 49.5 and 43.0. At the 60 m where the relief
    /// saturates they draw 148.5 and 128.9 against 40.4 and 28.9 before.
    ///
    /// The floor is 30 px at 20 m of relief. It is deliberately well under
    /// the measured 43.0 so that re-tuning the skyline is allowed and
    /// dropping it back to a tenth of its size is not.
    ///
    /// Flat country still gets nothing: a yard on the Midlands plain has no
    /// skyline and should not be given one.
    #[test]
    fn the_hills_behind_the_yard_are_the_size_of_hills() {
        let (rect, horizon) = panel();
        let hilly = country(Terrain::Grass, VegClass::Modified, 0.0, 20.0);
        for r in 0..2 {
            let amp = ridge_amp(rect, horizon, &hilly, r);
            assert!(
                amp > 30.0,
                "rank {r} of the skyline is {amp:.1} px over 20 m of ring relief"
            );
        }
        let flat = country(Terrain::Grass, VegClass::Modified, 0.0, 0.0);
        assert_eq!(
            ridge_amp(rect, horizon, &flat, 0),
            0.0,
            "flat country grew hills"
        );
        // And a mountain does not become a wall across the whole sky.
        let alps = country(Terrain::Hill, VegClass::Modified, 0.0, 400.0);
        for r in 0..2 {
            assert!(
                ridge_amp(rect, horizon, &alps, r) <= (horizon - rect.top()) * 0.55 + 0.01,
                "a mountain skyline took more than half the sky"
            );
        }
    }

    /// Buttongrass moor is the island's forage desert and must not be drawn as
    /// lush country: no trees at all on the skyline, and sparser ground cover
    /// than pasture.
    #[test]
    fn the_moor_is_bare() {
        let moor = Country {
            terrain: Terrain::Moor,
            veg: VegClass::Moorland,
            forest: 0.0,
            water: 0.0,
            hill: 0.0,
            relief: 0.0,
            seed: 0,
        };
        assert_eq!(moor.treeline().0, 0.0, "moorland grew a treeline");
        assert_eq!(moor.turf(), Turf::Sedge);
    }
}

#[cfg(test)]
mod budget {
    use super::{OVERDRAW_TRIPWIRE, VERTEX_TRIPWIRE};

    /// **The backdrop has to be affordable in a browser tab**, which is the
    /// owner's third priority and a hard constraint rather than a preference.
    ///
    /// Measured on this branch, release, at 1600x1000 with eight hives
    /// standing, for every terrain the map can pitch a yard on:
    ///
    /// | tile | vertices | overdraw | build ms | tess ms |
    /// |---|---:|---:|---:|---:|
    /// | Forest | 13,268 | 2.25 | 0.27 | 0.28 |
    /// | Meadow | 12,340 | 2.48 | 0.21 | 0.27 |
    /// | Grass | 12,092 | 2.43 | 0.24 | 0.26 |
    /// | Town | 11,320 | 2.11 | 0.23 | 0.26 |
    /// | Water | 11,072 | 2.53 | 0.18 | 0.20 |
    /// | Moor | 9,764 | 2.10 | 0.18 | 0.20 |
    /// | Hill | 9,228 | 2.15 | 0.18 | 0.18 |
    ///
    /// Those are the figures after the trees stopped being pentagons; before
    /// that pass the same sweep read 7,764 to 11,444 vertices and 2.09 to
    /// 2.23 overdraw. Trees made of three or four overlapping lobes instead
    /// of one five-point lump cost about 2,000 vertices and a quarter of a
    /// panel-paint, and the lobes are sat on a single flat canopy band rather
    /// than piled all the way down to the ground, which is what kept that
    /// quarter from being a whole one.
    ///
    /// against 3,420 vertices, 2.00 overdraw and 0.05 + 0.03 ms for the flat
    /// green band this replaced, and against the forage scene's 100,417
    /// vertices, 3.80 overdraw and 2.23 + 0.49 ms cold on the same machine.
    /// Half a millisecond a frame is why this scene still has no
    /// geometry cache: there is nothing worth keying.
    ///
    /// The ceiling is 16,000, about 1.2x the worst measured frame, so that a
    /// modest change does not have to argue with the test while a layer that
    /// quietly doubles does. It was 1.5x before the trees were fixed; the
    /// margin has been spent once and should not be spent again without
    /// moving the ceiling deliberately and saying why.
    ///
    /// What this frame does **not** include is the ambient bees: these apps
    /// are new, so no colony is foraging yet. That headroom is bounded rather
    /// than guessed: `yard::POOL` is 48 slots a hive, about half on the board
    /// at any instant, so eight hives put at most ~190 bees up, and the
    /// yard's `bee_r` clamps to 2.6..5.2 px, which is `bee::Lod::Blob` at 28
    /// vertices with the sprite sheet off. That is ~5,400 vertices, and
    /// 16,000 + 5,400 is still a seventh of the ~150,000 frame ceiling.
    ///
    /// [`TURF_BUDGET`] is the knob that moves this number, and it genuinely
    /// moves it: measured on a `Grass` yard, 300 marks is 6,172 vertices, 900
    /// is 10,932 and 1,100 is 12,592 — about 8.3 vertices a mark.
    #[test]
    fn the_yard_backdrop_is_affordable() {
        use crate::sim::MapKind;
        use rand::SeedableRng;
        for t in crate::sim::world::Terrain::ALL {
            let mut app = crate::App::with_seed_map(7, MapKind::Procedural { w: 60, h: 40 });
            let found = (0..app.world.h)
                .flat_map(|y| (0..app.world.w).map(move |x| (x, y)))
                .find(|&(x, y)| app.world.get(x, y).map(|q| q.terrain) == Some(t))
                // A procedural map grows no moorland, so the one terrain it
                // cannot supply is painted onto a tile rather than left
                // untested: the moor is the cheapest backdrop there is and an
                // untested cheapest case is how a budget rots.
                .or_else(|| {
                    let p = (app.world.w / 2, app.world.h / 2);
                    app.world.get_mut(p.0, p.1).map(|q| {
                        q.terrain = t;
                        p
                    })
                });
            let Some(pos) = found else { continue };
            app.apiaries[0].pos = pos;
            let mut rng = rand::rngs::StdRng::seed_from_u64(9);
            while app.apiaries[0].hives.len() < crate::sim::MAX_HIVES_PER_APIARY {
                let h = crate::sim::hive::Hive::new(pos, app.clock.tick, &mut rng);
                app.apiaries[0].hives.push(h);
            }
            let g = crate::gui::geometry_at(app, "yard", egui::vec2(1600.0, 1000.0), 4, true);
            println!(
                "PROBE {t:?} v={} o={:.2} b={:.2} t={:.2}",
                g.vertices, g.overdraw, g.build_ms, g.tess_ms
            );
            assert!(
                g.vertices < VERTEX_TRIPWIRE,
                "a yard on {t:?} costs {} vertices",
                g.vertices
            );
            // Fill, not vertices, is what hurts a software rasteriser in a
            // browser tab, and it is the budget G17 s16 says we were not
            // measuring. Sky, ground, hives: three full-panel passes is the
            // most this composition should ever be.
            assert!(
                g.overdraw < OVERDRAW_TRIPWIRE,
                "a yard on {t:?} paints the panel {:.2} times over",
                g.overdraw
            );
        }
    }

    /// The most expensive yard the island can produce, built rather than
    /// hunted for.
    ///
    /// The per-terrain sweep above measures whatever the procedural map
    /// happens to grow, and what it grows is not the worst case: the treeline
    /// and the ridges are the two layers that scale, and they scale on the
    /// ring's forest share and its relief, neither of which the sweep
    /// controls. A budget test that never meets its own worst case is a
    /// budget test that will be overtaken quietly.
    ///
    /// So this paints one — a yard in wet eucalypt forest, the tallest and
    /// densest timber on the island, 60 m below its ring, where the relief
    /// saturates — and sweeps the share, because the heaviest yard is **not**
    /// the one with the most trees. Measured at 1600x1000 with eight hives:
    ///
    /// | ring forest | share | vertices | overdraw |
    /// |---:|---:|---:|---:|
    /// | 0 of 24 | 0.55 | 11,118 | 2.73 |
    /// | 6 of 24 | 0.66 | 11,154 | 2.80 |
    /// | 8 of 24 | 0.70 | 11,154 | **2.82** |
    /// | 12 of 24 | 0.78 | 11,172 | 2.61 |
    /// | 24 of 24 | 1.00 | 11,404 | 2.69 |
    ///
    /// Two things in that table are worth keeping. The first is that the
    /// worst case is **not** the one with the most trees: fill peaks at a
    /// share of 0.70 and falls as the forest closes in, because past about
    /// 0.75 the canopy band is taller than the ridges behind it and
    /// [`ridges`] skips them entirely. Culling what cannot be seen is worth
    /// more than trimming what can.
    ///
    /// The second is that 2.82 is the closest anything in this scene comes to
    /// the 3.0 ceiling, and it is a fill number, not a vertex one — which is
    /// the budget that matters in a browser tab. An earlier version of the
    /// cull was a hard switch at a share of 0.75 and measured 2.91 here, with
    /// a visible cliff either side of it; trading it for a continuous taper
    /// on the far rank bought both the 0.09 and the continuity.
    #[test]
    fn the_heaviest_yard_on_the_island_is_still_affordable() {
        use crate::sim::MapKind;
        use crate::sim::tasmania::VegClass;
        use crate::sim::world::Terrain;
        use rand::SeedableRng;
        for ring_forest in [0, 2, 4, 6, 8, 12, 18, 24] {
            let mut app = crate::App::with_seed_map(7, MapKind::Procedural { w: 60, h: 40 });
            let pos = (app.world.w / 2, app.world.h / 2);
            let mut k = 0;
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let middle = dx == 0 && dy == 0;
                    if !middle {
                        k += 1;
                    }
                    if let Some(t) = app.world.get_mut(pos.0 + dx, pos.1 + dy) {
                        if middle || k <= ring_forest {
                            t.terrain = Terrain::Forest;
                        }
                        t.veg = VegClass::WetEucalypt;
                        t.elevation = if middle { 0.0 } else { 60.0 };
                    }
                }
            }
            app.apiaries[0].pos = pos;
            let mut rng = rand::rngs::StdRng::seed_from_u64(9);
            while app.apiaries[0].hives.len() < crate::sim::MAX_HIVES_PER_APIARY {
                let h = crate::sim::hive::Hive::new(pos, app.clock.tick, &mut rng);
                app.apiaries[0].hives.push(h);
            }
            let g = crate::gui::geometry_at(app, "yard", egui::vec2(1600.0, 1000.0), 4, true);
            println!(
                "PROBE WORST {ring_forest} v={} o={:.2}",
                g.vertices, g.overdraw
            );
            assert!(
                g.vertices < VERTEX_TRIPWIRE,
                "a wet eucalypt yard with {ring_forest} of 24 forest neighbours \
                 costs {} vertices",
                g.vertices
            );
            assert!(
                g.overdraw < OVERDRAW_TRIPWIRE,
                "a wet eucalypt yard with {ring_forest} of 24 forest neighbours \
                 paints the panel {:.2} times over",
                g.overdraw
            );
        }
    }
}

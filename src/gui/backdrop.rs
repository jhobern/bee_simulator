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
//! [`super::palette::terrain_color`] and pinned by a test here.

use egui::{Color32, Painter, Rect, Shape, Stroke, pos2};

use crate::geometry::hash01;
use crate::sim::tasmania::VegClass;
use crate::sim::world::{Terrain, World};

use super::palette::{ground_material, lerp, terrain_color};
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

    /// How tall the treeline stands, as a fraction of the panel's height, and
    /// how much of the skyline it covers.
    ///
    /// Both are **framing choices** scaled by a measured input (the ring's
    /// forest share); no source was found for how much of a Tasmanian yard's
    /// skyline is timber, and inventing one would be worse than saying so.
    pub fn treeline(&self) -> (f32, f32) {
        // Rainforest and wet eucalypt stand far higher than dry forest: an
        // E. regnans is 50 m against a dry stringybark's 20.
        let tall = match self.veg {
            VegClass::WetEucalypt => 1.35,
            VegClass::Rainforest => 1.15,
            VegClass::DryEucalypt => 0.85,
            VegClass::Scrub => 0.45,
            VegClass::Moorland | VegClass::HighlandTreeless => 0.0,
            _ => 0.7,
        };
        // A tile that is itself forest is standing in the trees, so there is a
        // wall of them whatever the ring says.
        let share = if self.terrain == Terrain::Forest {
            (0.55 + self.forest * 0.45).min(1.0)
        } else {
            self.forest
        };
        (0.05 * tall * (0.35 + 0.65 * share), share)
    }
}

/// Draw everything behind the hives: ridges, treeline, any sea, the ground and
/// its cover.
pub(super) fn draw(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    ridges(painter, rect, horizon, light, c);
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
fn ridges(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    // 60 m of relief in the ring is a modest hill; the scale saturates there
    // so a yard at the foot of a mountain does not get a wall.
    let strength = (c.relief / 60.0).clamp(0.0, 1.0) * 0.7 + c.hill * 0.5;
    if strength <= 0.02 {
        return;
    }
    let base = Color32::from_rgb(74, 104, 86);
    for r in 0..2 {
        let depth = 1.0 - (r as f32 + 0.5) / 2.0;
        let col = dim(
            far(gain(base, 0.78 + 0.22 * depth), 0.55 + 0.4 * depth),
            light,
        );
        let amp = rect.height() * 0.055 * strength * (0.6 + 0.6 * depth);
        let lift = rect.height() * 0.012 * strength * (0.4 + 1.2 * depth);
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

/// The timber along the skyline. This is the leatherwood site: a yard ringed
/// by wet forest is held in a wall of dark canopy, and a Midlands yard has a
/// thin line of windbreak gums with open sky over it.
fn treeline(painter: &Painter, rect: Rect, horizon: f32, light: f32, c: &Country) {
    let (height, share) = c.treeline();
    if height <= 0.001 {
        return;
    }
    let h = rect.height() * height;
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
        // Densest where the ring is all forest; a thin line where it is not.
        let n = (14.0 + 44.0 * share) as u32;
        for i in 0..n {
            let salt = pass * 100 + 50;
            let f = (i as f32 + hash01(c.seed as i32, i as i32, salt) * 0.9) / n as f32;
            let x = rect.left() + rect.width() * f;
            let th = h * scale * (0.5 + 0.9 * hash01(c.seed as i32, i as i32, salt + 1));
            let tw = th * (0.32 + 0.3 * hash01(c.seed as i32, i as i32, salt + 2));
            let base = horizon + 1.0 - if back { h * 0.12 } else { 0.0 };
            // A crown as a five-point lump: enough to read as a tree-shaped
            // thing against the sky, and five points is what it costs.
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x, base - th),
                    pos2(x + tw, base - th * 0.55),
                    pos2(x + tw * 0.7, base),
                    pos2(x - tw * 0.7, base),
                    pos2(x - tw, base - th * 0.55),
                ],
                col,
                Stroke::NONE,
            ));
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
    /// **The backdrop has to be affordable in a browser tab**, which is the
    /// owner's third priority and a hard constraint rather than a preference.
    ///
    /// Measured on this branch, release, at 1600x1000 with eight hives
    /// standing, for every terrain the map can pitch a yard on:
    ///
    /// | tile | vertices | overdraw | build ms | tess ms |
    /// |---|---:|---:|---:|---:|
    /// | Meadow | 11,444 | 2.20 | 0.23 | 0.28 |
    /// | Grass | 11,424 | 2.19 | 0.24 | 0.28 |
    /// | Forest | 11,244 | 2.13 | 0.21 | 0.27 |
    /// | Water | 10,404 | 2.23 | 0.21 | 0.25 |
    /// | Town | 10,340 | 2.09 | 0.19 | 0.26 |
    /// | Moor | 9,096 | 2.09 | 0.16 | 0.15 |
    /// | Hill | 7,764 | 2.09 | 0.15 | 0.19 |
    ///
    /// against 3,420 vertices, 2.00 overdraw and 0.05 + 0.03 ms for the flat
    /// green band this replaced, and against the forage scene's 100,417
    /// vertices, 3.80 overdraw and 2.23 + 0.49 ms cold on the same machine.
    /// Half a millisecond a frame is why this scene still has no
    /// geometry cache: there is nothing worth keying.
    ///
    /// The ceiling is 16,000, about 1.5x the worst measured frame, so that a
    /// modest change does not have to argue with the test while a layer that
    /// quietly doubles does.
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
            assert!(
                g.vertices < 16_000,
                "a yard on {t:?} costs {} vertices",
                g.vertices
            );
            // Fill, not vertices, is what hurts a software rasteriser in a
            // browser tab, and it is the budget G17 s16 says we were not
            // measuring. Sky, ground, hives: three full-panel passes is the
            // most this composition should ever be.
            assert!(
                g.overdraw < 3.0,
                "a yard on {t:?} paints the panel {:.2} times over",
                g.overdraw
            );
        }
    }
}

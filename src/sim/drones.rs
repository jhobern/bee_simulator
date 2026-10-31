//! The local drone pool (ROADMAP §11 phase 2, §12) and the drone
//! congregation areas that show it on the map.
//!
//! A virgin queen mates on the wing with a dozen or so drones from every
//! colony within a few kilometres, the player's and the wild ones alike. So a
//! daughter's other half comes from the [`DronePool`]: the average of the
//! colonies within [`MATING_RANGE`], each weighted by its size, diluted by a
//! background of unseen feral drones worth [`BACKGROUND`] colonies.
//!
//! Drones gather at congregation areas: fixed spots over dry ground that
//! they return to year after year. How thick they fly there follows how many
//! drones the colonies nearby are rearing, which peaks as colonies fill up
//! toward swarming. The map shows them as a sign of that. They are cosmetic:
//! nothing in the simulation reads them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::flora::splitmix;
use super::hex;
use super::hive::laying_drive;
use super::queen::{FERAL, Traits};
use super::time::{Clock, Season};
use super::world::{Terrain, World};

/// How far drones come from to mate with a queen: about 8 km.
pub const MATING_RANGE: i32 = 46;
/// The unseen feral drones from beyond the map's colonies, as a number of
/// average colonies' worth. A full yard of the player's own lines outweighs it.
pub const BACKGROUND: f32 = 2.0;
/// Adults that count as one average colony's worth of drones.
pub const COLONY_BEES: f32 = 2500.0;
/// One congregation area at most in each block of this many hexes square.
pub const DCA_BLOCK: i32 = 24;
/// How far drones fly to a congregation area: about 4 km, which puts about
/// three areas within reach of a colony.
pub const DCA_REACH: i32 = 24;
/// Too few drones to mark below this many colonies' worth.
pub const DCA_SHOWS: f32 = 0.15;

/// What a queen reared here would mate with: the drones' average traits, and
/// how much of them came from the player's colonies and from wild ones (the
/// rest is the unseen background).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DronePool {
    pub traits: Traits,
    pub own: f32,
    pub wild: f32,
}

impl Default for DronePool {
    /// Nothing known nearby: all background.
    fn default() -> Self {
        DronePool {
            traits: FERAL,
            own: 0.0,
            wild: 0.0,
        }
    }
}

/// A colony that flies drones.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub pos: (i32, i32),
    pub adults: f32,
    /// How full the colony is, adults and brood against its room: a wild
    /// colony swarms at 0.9, and so does a player's crowded box.
    pub crowding: f32,
    pub traits: Traits,
    pub own: bool,
}

impl Source {
    /// Its share of the pool: bigger colonies field more drones.
    fn weight(&self) -> f32 {
        self.adults.max(0.0) / COLONY_BEES
    }

    /// The drones it is flying now, in colonies' worth. Colonies rear drones
    /// from spring into summer, and most of all as they fill toward swarming.
    pub fn flying(&self, clock: &Clock) -> f32 {
        if !matches!(clock.season(), Season::Spring | Season::Summer) {
            return 0.0;
        }
        let swarmy = (self.crowding / 0.9).clamp(0.0, 1.2);
        self.weight() * laying_drive(clock) * swarmy * swarmy
    }
}

/// The pool a queen reared at `pos` mates with.
pub fn pool_at(pos: (i32, i32), sources: &[Source]) -> DronePool {
    let scale = |t: Traits, w: f32| Traits {
        temper: t.temper * w,
        productivity: t.productivity * w,
        hardiness: t.hardiness * w,
    };
    let add = |a: Traits, b: Traits| Traits {
        temper: a.temper + b.temper,
        productivity: a.productivity + b.productivity,
        hardiness: a.hardiness + b.hardiness,
    };
    let mut sum = scale(FERAL, BACKGROUND);
    let (mut own, mut wild, mut total) = (0.0, 0.0, BACKGROUND);
    for s in sources {
        if hex::distance(s.pos, pos) > MATING_RANGE {
            continue;
        }
        let w = s.weight();
        sum = add(sum, scale(s.traits, w));
        total += w;
        if s.own {
            own += w;
        } else {
            wild += w;
        }
    }
    DronePool {
        traits: scale(sum, 1.0 / total),
        own: own / total,
        wild: wild / total,
    }
}

/// A congregation area and the drones flying to it, in colonies' worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Congregation {
    pub pos: (i32, i32),
    pub drones: f32,
    /// Flies whatever the hour: the test map's [`World::pinned_dca`].
    pub always: bool,
}

/// How thick the test map's pinned congregation is, in colonies' worth: a
/// crowded spring afternoon's worth of drones.
pub const PINNED_DRONES: f32 = 4.0;

/// Block `b`'s congregation spot, if it has one: a fixed point over dry
/// ground, the same every year. A few tries, so a block that is mostly water
/// still gets one on its shore.
fn dca_site(world: &World, b: (i32, i32)) -> Option<(i32, i32)> {
    let mut state = ((b.0 as u64) << 32) ^ (b.1 as u32 as u64) ^ 0xD20_5E5;
    for _ in 0..4 {
        let x = b.0 * DCA_BLOCK + (splitmix(&mut state) % DCA_BLOCK as u32) as i32;
        let y = b.1 * DCA_BLOCK + (splitmix(&mut state) % DCA_BLOCK as u32) as i32;
        if world.get(x, y).is_some_and(|t| t.terrain != Terrain::Water) {
            return Some((x, y));
        }
    }
    None
}

/// Where drones are gathering, and how thickly, in position order.
pub fn congregations(world: &World, sources: &[Source], clock: &Clock) -> Vec<Congregation> {
    let mut at: BTreeMap<(i32, i32), f32> = BTreeMap::new();
    for s in sources {
        let flying = s.flying(clock);
        if flying <= 0.0 {
            continue;
        }
        let lo = (
            (s.pos.0 - DCA_REACH).div_euclid(DCA_BLOCK),
            (s.pos.1 - DCA_REACH).div_euclid(DCA_BLOCK),
        );
        let hi = (
            (s.pos.0 + DCA_REACH).div_euclid(DCA_BLOCK),
            (s.pos.1 + DCA_REACH).div_euclid(DCA_BLOCK),
        );
        let mut near = Vec::new();
        for by in lo.1..=hi.1 {
            for bx in lo.0..=hi.0 {
                if let Some(p) = dca_site(world, (bx, by))
                    && hex::distance(p, s.pos) <= DCA_REACH
                {
                    near.push(p);
                }
            }
        }
        // A colony's drones split between the areas within reach.
        let share = flying / near.len().max(1) as f32;
        for p in near {
            *at.entry(p).or_default() += share;
        }
    }
    let pinned = world.pinned_dca;
    if let Some(p) = pinned {
        let d = at.entry(p).or_default();
        *d = d.max(PINNED_DRONES);
    }
    at.into_iter()
        .filter(|&(_, d)| d >= DCA_SHOWS)
        .map(|(pos, drones)| Congregation {
            pos,
            drones,
            always: Some(pos) == pinned,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(pos: (i32, i32), adults: f32, hardiness: f32, own: bool) -> Source {
        Source {
            pos,
            adults,
            crowding: 0.5,
            traits: Traits {
                hardiness,
                ..Traits::default()
            },
            own,
        }
    }

    #[test]
    fn alone_a_queen_mates_with_ferals() {
        let pool = pool_at((0, 0), &[]);
        assert_eq!(pool, DronePool::default());
        let far = [src((MATING_RANGE + 1, 0), 5000.0, 1.0, true)];
        assert_eq!(pool_at((0, 0), &far), DronePool::default(), "out of range");
    }

    #[test]
    fn a_full_yard_of_your_lines_outweighs_the_background() {
        let yard: Vec<Source> = (0..10).map(|_| src((3, 0), 2500.0, 0.8, true)).collect();
        let pool = pool_at((0, 0), &yard);
        let want = (0.8 * 10.0 + FERAL.hardiness * BACKGROUND) / (10.0 + BACKGROUND);
        assert!((pool.traits.hardiness - want).abs() < 1e-5, "{pool:?}");
        assert!((pool.own - 10.0 / 12.0).abs() < 1e-5);
        assert_eq!(pool.wild, 0.0);
        let one = pool_at((0, 0), &[src((3, 0), 2500.0, 0.8, false)]);
        assert!((one.wild - 1.0 / 3.0).abs() < 1e-5, "{one:?}");
        assert!(one.traits.hardiness > FERAL.hardiness && one.traits.hardiness < 0.8);
    }

    #[test]
    fn drones_never_gather_over_water() {
        use rand::SeedableRng;
        let spring = Clock {
            tick: 8 * crate::sim::TICKS_PER_DAY,
        };
        let mut world = World::generate(96, 96, 1, &mut rand::rngs::StdRng::seed_from_u64(1));
        let mut s = src((48, 48), 4000.0, 0.0, false);
        s.crowding = 0.9;
        assert!(!congregations(&world, &[s], &spring).is_empty());
        for y in 0..world.h {
            for x in 0..world.w {
                world.get_mut(x, y).unwrap().terrain = Terrain::Water;
            }
        }
        assert!(congregations(&world, &[s], &spring).is_empty());
    }

    #[test]
    fn drones_fly_thickest_from_crowded_colonies_in_season() {
        let spring = Clock {
            tick: 8 * crate::sim::TICKS_PER_DAY,
        };
        let winter = Clock {
            tick: 40 * crate::sim::TICKS_PER_DAY,
        };
        assert_eq!(spring.season(), Season::Spring);
        assert_eq!(winter.season(), Season::Winter);
        let mut s = src((0, 0), 2500.0, 0.0, false);
        let thin = s.flying(&spring);
        s.crowding = 0.9;
        let thick = s.flying(&spring);
        assert!(thin > 0.0 && thick > 2.0 * thin, "{thin} -> {thick}");
        assert_eq!(s.flying(&winter), 0.0, "no drones in winter");
    }
}

//! The flow calendar (design §8): when each region's flowers yield nectar, and
//! how much, month by month.
//!
//! A real beekeeper knows this from the district's honey flora and the other
//! beekeepers in it, so it is free and shows the whole island; nothing about
//! it is hidden behind the fog. It is read straight off the world's flora:
//! every flowering site, the plant it presents in each month, and that plant's
//! nectar ceiling at that month's bloom. It is the season's *offer*, not what
//! is standing today: a patch the bees have stripped still counts in full.

use rayon::prelude::*;

use crate::sim::flora::{Species, month_coord};
use crate::sim::tasmania::{Region, region_of};
use crate::sim::time::Month;
use crate::sim::world::{World, patch_cap};

const SPECIES: usize = Species::ALL.len();
const REGIONS: usize = Region::ALL.len();

fn region_index(r: Region) -> usize {
    Region::ALL.iter().position(|&x| x == r).unwrap_or(0)
}

/// One region's year.
#[derive(Clone, Debug)]
pub struct RegionFlow {
    pub region: Region,
    /// How many flowering sites the region has.
    pub sites: u32,
    /// Nectar offered by each species (indexed by `Species as usize`) in each
    /// month, summed over the region's sites.
    nectar: Vec<[f32; 12]>,
    /// Pollen offered in each month, all species together.
    pollen: [f32; 12],
}

impl RegionFlow {
    fn new(region: Region) -> Self {
        RegionFlow {
            region,
            sites: 0,
            nectar: vec![[0.0; 12]; SPECIES],
            pollen: [0.0; 12],
        }
    }

    fn merge(mut self, other: &RegionFlow) -> Self {
        self.sites += other.sites;
        for (a, b) in self.nectar.iter_mut().zip(&other.nectar) {
            for m in 0..12 {
                a[m] += b[m];
            }
        }
        for m in 0..12 {
            self.pollen[m] += other.pollen[m];
        }
        self
    }

    fn per_site(&self, v: f32) -> f32 {
        if self.sites == 0 {
            0.0
        } else {
            v / self.sites as f32
        }
    }

    /// The nectar `species` offers in month `m` (0 = January), per flowering
    /// site, so regions of different sizes compare.
    pub fn nectar(&self, species: Species, m: usize) -> f32 {
        self.per_site(self.nectar[species as usize][m % 12])
    }

    /// All the nectar on offer in month `m`, per flowering site.
    pub fn total(&self, m: usize) -> f32 {
        self.per_site(self.nectar.iter().map(|row| row[m % 12]).sum())
    }

    /// All the pollen on offer in month `m`, per flowering site.
    pub fn pollen(&self, m: usize) -> f32 {
        self.per_site(self.pollen[m % 12])
    }

    /// The month (0 = January) `species` gives most nectar here.
    pub fn peak_month(&self, species: Species) -> usize {
        let row = &self.nectar[species as usize];
        (0..12).fold(0, |best, m| if row[m] > row[best] { m } else { best })
    }

    /// The species that make a real contribution here (at their best, at
    /// least 2% of the region's best flow), in order of when they peak
    /// through the beekeeping year, from July's first wattle.
    pub fn species(&self) -> Vec<Species> {
        let best = Species::ALL
            .iter()
            .flat_map(|&s| (0..12).map(move |m| (s, m)))
            .map(|(s, m)| self.nectar[s as usize][m])
            .fold(0.0f32, f32::max);
        let mut v: Vec<Species> = Species::ALL
            .into_iter()
            .filter(|&s| best > 0.0 && self.nectar[s as usize].iter().any(|&n| n >= best * 0.02))
            .collect();
        v.sort_by_key(|&s| (self.peak_month(s) + 6) % 12);
        v
    }
}

/// Every region's year, built once from the world's flora.
#[derive(Clone, Debug)]
pub struct FlowCalendar {
    regions: Vec<RegionFlow>,
}

impl FlowCalendar {
    pub fn build(world: &World) -> Self {
        let plans = world.site_plans();
        let coords: Vec<f32> = (0..12)
            .map(|m| month_coord(Month::from_index(m as u64)))
            .collect();
        let empty =
            || -> Vec<RegionFlow> { Region::ALL.into_iter().map(RegionFlow::new).collect() };
        let regions = (0..world.flora_sites.len())
            .into_par_iter()
            .fold(empty, |mut acc, n| {
                let (Some(Some(patch)), Some(plants)) = (world.flora.get(n), plans.get(n)) else {
                    return acc;
                };
                let tile = world.flora_sites[n] as i32;
                let (x, y) = (tile % world.w, tile / world.w);
                let r = &mut acc[region_index(region_of(x, y))];
                r.sites += 1;
                let cap = patch_cap(patch.density);
                for (m, &t) in coords.iter().enumerate() {
                    let s = plants.presented(t);
                    let (nectar, pollen) = s.yield_shares();
                    let open = cap * s.bloom_at(t);
                    r.nectar[s as usize][m] += open * nectar;
                    r.pollen[m] += open * pollen;
                }
                acc
            })
            .reduce(empty, |a, b| {
                a.into_iter().zip(&b).map(|(x, y)| x.merge(y)).collect()
            });
        debug_assert_eq!(regions.len(), REGIONS);
        FlowCalendar { regions }
    }

    pub fn region(&self, r: Region) -> &RegionFlow {
        &self.regions[region_index(r)]
    }

    /// The strongest single-species month anywhere, per site: the top of the
    /// shading scale, so the same colour means the same flow in every region.
    pub fn peak(&self) -> f32 {
        self.regions
            .iter()
            .flat_map(|r| {
                Species::ALL
                    .into_iter()
                    .flat_map(move |s| (0..12).map(move |m| r.nectar(s, m)))
            })
            .fold(0.0, f32::max)
    }

    /// The strongest month anywhere, all species together, per site.
    pub fn peak_total(&self) -> f32 {
        self.regions
            .iter()
            .flat_map(|r| (0..12).map(move |m| r.total(m)))
            .fold(0.0, f32::max)
    }

    /// The strongest pollen month anywhere, per site.
    pub fn peak_pollen(&self) -> f32 {
        self.regions
            .iter()
            .flat_map(|r| (0..12).map(move |m| r.pollen(m)))
            .fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::world::MapKind;

    #[test]
    fn the_calendar_follows_each_regions_flowers_through_the_year() {
        let world = World::from_seed(42, MapKind::Tasmania);
        let cal = FlowCalendar::build(&world);
        let (jan, feb, jul) = (0, 1, 6);
        let west = cal.region(Region::WestCoast);
        let midlands = cal.region(Region::Midlands);
        for r in Region::ALL {
            assert!(cal.region(r).sites > 0, "{} has no flowers", r.name());
        }

        // Leatherwood is the west coast's summer flow and nothing in winter.
        let lw = Species::Leatherwood;
        assert!(west.nectar(lw, feb) > 0.0);
        assert_eq!(west.nectar(lw, jul), 0.0);
        assert!(
            west.nectar(lw, feb) > midlands.nectar(lw, feb) * 4.0,
            "leatherwood belongs to the west: {} vs {}",
            west.nectar(lw, feb),
            midlands.nectar(lw, feb)
        );
        assert!((0..=2).contains(&west.peak_month(lw)));
        assert!(west.species().contains(&lw));

        // Clover is a Midlands summer flow.
        let clover = Species::WhiteClover;
        assert!(midlands.nectar(clover, jan) > midlands.nectar(clover, jul));
        assert!(midlands.nectar(clover, jan) > west.nectar(clover, jan));

        // Midwinter is the leanest stretch of the year.
        assert!(west.total(jul) < west.total(jan));
        assert!(midlands.total(jul) < midlands.total(jan));
    }

    /// The calendar is the offer the bees actually meet: with the island's
    /// flora settled into a month, every region's patches together hold the
    /// nectar ceilings the calendar promised for it (to within the few
    /// percent each patch's capacity is jittered by).
    #[test]
    fn the_calendar_matches_the_flowers_the_world_presents() {
        use crate::sim::flora::month_day;
        let mut world = World::from_seed(42, MapKind::Tasmania);
        let cal = FlowCalendar::build(&world);
        for m in [0usize, 3, 6, 9] {
            let month = Month::from_index(m as u64);
            world.settle_flora(month_day(month));
            let t = month_coord(month);
            let mut live = [0.0f32; REGIONS];
            for (n, &tile) in world.flora_sites.iter().enumerate() {
                let Some(f) = world.flora[n].as_ref() else {
                    continue;
                };
                let (x, y) = (tile as i32 % world.w, tile as i32 / world.w);
                live[region_index(region_of(x, y))] += f.max_nectar * f.species.bloom_at(t);
            }
            for r in Region::ALL {
                let flow = cal.region(r);
                let want = flow.total(m) * flow.sites as f32;
                let got = live[region_index(r)];
                assert!(
                    (got - want).abs() <= want.max(1.0) * 0.05,
                    "{} in {}: the world offers {got:.0}, the calendar {want:.0}",
                    r.name(),
                    month.name()
                );
            }
        }
    }
}

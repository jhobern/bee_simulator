//! The colony's queen and her inherited traits (ROADMAP §11, genetics phase 1).
//!
//! Every colony has a [`Queen`] with three hidden traits. A supplier sells
//! queens by [`QueenGrade`]. A colony that rears its own queen (after a split
//! or a swarm) gets a [`Queen::daughter`] of the one it had, from the same line.
//!
//! The traits are on one scale: `0.0` is an ordinary queen, and `±1.0` is as
//! good or as poor as a queen gets. Their effects stay small on purpose. A
//! good queen nudges a colony; she does not decide it.
//! - **Productivity** scales the queen's laying rate ([`Queen::lay_factor`]).
//! - **Hardiness** scales how long the colony's winter bees live
//!   ([`Queen::winter_life_factor`]), which is what carries a colony through
//!   to spring.
//! - **Temper** is stored but has no effect yet. It is meant to set how long
//!   jobs take once keepers exist (ROADMAP §4).
//!
//! The player never sees the trait values. Phase 1 has no record keeping
//! (ROADMAP §6) to reveal them, so all the player knows is the grade they
//! bought and the line a reared queen came from.

use serde::{Deserialize, Serialize};

use super::flora::splitmix;

/// How far a full point of productivity moves the queen's laying rate.
pub const PRODUCTIVITY_LAY: f32 = 0.15;
/// How far a full point of hardiness moves a winter bee's lifespan.
pub const HARDINESS_WINTER_LIFE: f32 = 0.15;
/// Segregation noise on each of a daughter's traits. A daughter takes half her
/// genes from her mother and half from the drones she mated with, so she
/// averages half-way between the two, but sisters still differ.
const DAUGHTER_SPREAD: f32 = 0.15;
/// What feral survivors breed toward: colonies that live through Tasmanian
/// winters unaided are hardy, and nobody has selected the sting out of them.
pub const FERAL: Traits = Traits {
    temper: -0.3,
    productivity: 0.0,
    hardiness: 0.3,
};
/// How far one wild queen strays from [`FERAL`].
const FERAL_SPREAD: f32 = 0.2;

/// The price tiers a queen supplier sells. Dearer queens come from better
/// breeding lines, so their traits sit higher on average and vary less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueenGrade {
    /// Ordinary mated queens: an average line, and a fair spread either side.
    #[default]
    Standard,
    /// Queens from a breeder's selected lines: better on average and more
    /// predictable.
    Select,
}

impl QueenGrade {
    pub const ALL: [QueenGrade; 2] = [QueenGrade::Standard, QueenGrade::Select];

    pub fn name(self) -> &'static str {
        match self {
            QueenGrade::Standard => "Standard",
            QueenGrade::Select => "Select",
        }
    }

    pub fn cost(self) -> u64 {
        match self {
            QueenGrade::Standard => super::QUEEN_COST,
            QueenGrade::Select => super::SELECT_QUEEN_COST,
        }
    }

    /// Mean and standard deviation of each trait for a queen of this grade.
    fn spread(self) -> (f32, f32) {
        match self {
            QueenGrade::Standard => (0.0, 0.35),
            QueenGrade::Select => (0.35, 0.15),
        }
    }
}

/// Where a queen came from. The player knows this much without any records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueenSource {
    /// The queen the colony came with: the starting colonies and saves made
    /// before queens existed.
    #[default]
    Stock,
    /// Bought from a supplier, at this grade.
    Bought(QueenGrade),
    /// Reared by the colony itself, from the eggs of its previous queen.
    Reared,
    /// Came in with a wild colony: a caught swarm or a cut-out.
    Wild,
}

/// A queen's hidden traits, each on the `-1.0..=1.0` scale described in the
/// module docs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Traits {
    pub temper: f32,
    pub productivity: f32,
    pub hardiness: f32,
}

impl Traits {
    fn map(self, mut f: impl FnMut(f32) -> f32) -> Traits {
        Traits {
            temper: f(self.temper).clamp(-1.0, 1.0),
            productivity: f(self.productivity).clamp(-1.0, 1.0),
            hardiness: f(self.hardiness).clamp(-1.0, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Queen {
    /// This queen, for telling her apart from her mother and sisters.
    pub id: u64,
    /// The founding queen of her line. A bought queen founds a line, and her
    /// daughters and their daughters keep its number.
    pub line: u64,
    /// How many times her line has been reared since it was founded: `0` for a
    /// bought or stock queen, `1` for her daughter, and so on.
    pub generation: u32,
    /// The tick she started laying, so her age can be read off the clock.
    pub born: u64,
    pub source: QueenSource,
    pub traits: Traits,
}

impl Queen {
    /// A queen bought at `grade`, laying from tick `now`. `seed` is the only
    /// source of chance, so the caller decides which random stream pays for
    /// her.
    pub fn bought(grade: QueenGrade, seed: u64, now: u64) -> Queen {
        let mut state = seed;
        let (mean, sd) = grade.spread();
        let traits = Traits::default().map(|_| mean + sd * normal(&mut state));
        let id = draw_id(&mut state);
        Queen {
            id,
            line: id,
            generation: 0,
            born: now,
            source: QueenSource::Bought(grade),
            traits,
        }
    }

    /// A wild colony's queen, founding her own line: [`FERAL`] give or take.
    pub fn feral(seed: u64, now: u64) -> Queen {
        let mut state = seed ^ 0xFE2A_1000;
        let mut stray = |t: f32| (t + FERAL_SPREAD * normal(&mut state)).clamp(-1.0, 1.0);
        let traits = Traits {
            temper: stray(FERAL.temper),
            productivity: stray(FERAL.productivity),
            hardiness: stray(FERAL.hardiness),
        };
        let id = draw_id(&mut state);
        Queen {
            id,
            line: id,
            generation: 0,
            born: now,
            source: QueenSource::Wild,
            traits,
        }
    }

    /// The queen a colony rears from this one's eggs, to start laying at tick
    /// `now`, mated with the local drones, whose average is `drones` (see
    /// `sim::drones`). Half her genes are her mother's and half her mates', so
    /// she lands half-way between the two, plus her own share of chance. A
    /// good line therefore holds only where its own drones fly thick.
    ///
    /// Deterministic in the mother, the date and the drones, so a split and
    /// its reload rear the same daughter.
    pub fn daughter(&self, now: u64, drones: Traits) -> Queen {
        self.daughter_seeded(
            now,
            drones,
            self.id ^ now.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        )
    }

    /// Separate seeds let sisters from one rearing batch inherit independently.
    pub fn daughter_seeded(&self, now: u64, drones: Traits, seed: u64) -> Queen {
        let mut state = seed;
        let mut mix = |mother: f32, drones: f32| {
            (0.5 * mother + 0.5 * drones + DAUGHTER_SPREAD * normal(&mut state)).clamp(-1.0, 1.0)
        };
        let traits = Traits {
            temper: mix(self.traits.temper, drones.temper),
            productivity: mix(self.traits.productivity, drones.productivity),
            hardiness: mix(self.traits.hardiness, drones.hardiness),
        };
        Queen {
            id: draw_id(&mut state),
            line: self.line,
            generation: self.generation + 1,
            born: now,
            source: QueenSource::Reared,
            traits,
        }
    }

    /// Multiplier on the queen's laying rate.
    pub fn lay_factor(&self) -> f32 {
        1.0 + PRODUCTIVITY_LAY * self.traits.productivity
    }

    /// Multiplier on a winter bee's lifespan.
    pub fn winter_life_factor(&self) -> f32 {
        1.0 + HARDINESS_WINTER_LIFE * self.traits.hardiness
    }

    /// A short label for the line, for telling lines apart in the panel.
    pub fn line_tag(&self) -> String {
        format!("{:03X}", self.line & 0xFFF)
    }
}

fn draw_id(state: &mut u64) -> u64 {
    (u64::from(splitmix(state)) << 32) | u64::from(splitmix(state))
}

/// A standard normal draw (Box–Muller) from a SplitMix stream.
fn normal(state: &mut u64) -> f32 {
    let u1 = (splitmix(state) as f32 + 1.0) / (u32::MAX as f32 + 2.0);
    let u2 = splitmix(state) as f32 / u32::MAX as f32;
    (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_sd(xs: &[f32]) -> (f32, f32) {
        let n = xs.len() as f32;
        let mean = xs.iter().sum::<f32>() / n;
        let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n;
        (mean, var.sqrt())
    }

    #[test]
    fn a_select_queen_is_better_and_surer_than_a_standard_one() {
        let draw = |grade: QueenGrade| -> Vec<f32> {
            (0..2000)
                .map(|s| Queen::bought(grade, s, 0).traits.productivity)
                .collect()
        };
        let (std_mean, std_sd) = mean_sd(&draw(QueenGrade::Standard));
        let (sel_mean, sel_sd) = mean_sd(&draw(QueenGrade::Select));
        assert!(
            std_mean.abs() < 0.05,
            "a standard queen is average ({std_mean:.2})"
        );
        assert!(
            sel_mean > std_mean + 0.25,
            "a select queen is better on average ({sel_mean:.2} vs {std_mean:.2})"
        );
        assert!(
            sel_sd < std_sd * 0.6,
            "a select queen is more predictable ({sel_sd:.2} vs {std_sd:.2})"
        );
    }

    #[test]
    fn a_daughter_keeps_the_line_and_drifts_halfway_back() {
        let mut daughters = Vec::new();
        for s in 0..2000 {
            let mut mother = Queen::bought(QueenGrade::Select, s, 0);
            mother.traits.hardiness = 0.8;
            let d = mother.daughter(1000, Traits::default());
            assert_eq!(d.line, mother.line, "a daughter stays in her mother's line");
            assert_ne!(d.id, mother.id);
            assert_eq!(d.generation, 1);
            assert_eq!(d.source, QueenSource::Reared);
            assert_eq!(
                d,
                mother.daughter(1000, Traits::default()),
                "the same mother and day rear the same queen"
            );
            daughters.push(d.traits.hardiness);
        }
        let (mean, sd) = mean_sd(&daughters);
        assert!(
            (mean - 0.4).abs() < 0.05,
            "with average drones a daughter lands half-way back ({mean:.2})"
        );
        assert!(sd > 0.1, "sisters still differ ({sd:.2})");
    }

    #[test]
    fn a_daughter_takes_half_her_genes_from_the_drones() {
        let mother = Queen::bought(QueenGrade::Standard, 1, 0);
        let drones = Traits {
            temper: 0.6,
            productivity: -0.4,
            hardiness: 0.2,
        };
        let n = 2000;
        let mut sum = Traits::default();
        for s in 0..n {
            let mut m = mother;
            m.id = s;
            m.traits = Traits::default();
            let t = m.daughter(1000, drones).traits;
            sum.temper += t.temper / n as f32;
            sum.productivity += t.productivity / n as f32;
            sum.hardiness += t.hardiness / n as f32;
        }
        assert!((sum.temper - 0.3).abs() < 0.03, "{sum:?}");
        assert!((sum.productivity + 0.2).abs() < 0.03, "{sum:?}");
        assert!((sum.hardiness - 0.1).abs() < 0.03, "{sum:?}");
    }

    #[test]
    fn a_feral_queen_is_hardy_and_hot() {
        let qs: Vec<Queen> = (0..2000).map(|s| Queen::feral(s, 0)).collect();
        let (temper, _) = mean_sd(&qs.iter().map(|q| q.traits.temper).collect::<Vec<_>>());
        let (hardy, sd) = mean_sd(&qs.iter().map(|q| q.traits.hardiness).collect::<Vec<_>>());
        assert!((temper - FERAL.temper).abs() < 0.03, "{temper}");
        assert!((hardy - FERAL.hardiness).abs() < 0.03, "{hardy}");
        assert!((sd - FERAL_SPREAD).abs() < 0.03, "{sd}");
        assert!(
            qs.iter()
                .all(|q| q.source == QueenSource::Wild && q.line == q.id)
        );
    }
}

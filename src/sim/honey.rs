//! Varietal honey (design §7): grading a frame's honey by the flower it came
//! from, and what each variety is worth.
//!
//! A frame's [`HoneyMix`] says how much of its honey came from each flower. At
//! harvest the frame is graded as a whole: if enough of it came from one
//! flower that sells under its own name, that is what it is, and otherwise it
//! is sold as wildflower blend.

use serde::{Deserialize, Serialize};

use crate::pollen::Source;
use crate::sim::flora::{LANDMARK_PURITY, Species};
use crate::sim::interior::HoneyMix;

/// A honey as it is sold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Honey {
    /// Anything not pure enough to be a variety, or from a flower that isn't
    /// sold as one.
    Blend,
    Leatherwood,
    TeaTree,
    BlueGum,
    Lavender,
    Clover,
    Canola,
}

impl Honey {
    /// Every honey, most valuable first.
    pub const ALL: [Honey; 7] = [
        Honey::Leatherwood,
        Honey::TeaTree,
        Honey::BlueGum,
        Honey::Lavender,
        Honey::Clover,
        Honey::Blend,
        Honey::Canola,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Honey::Blend => "Wildflower blend",
            Honey::Leatherwood => "Leatherwood",
            Honey::TeaTree => "Tea-tree",
            Honey::BlueGum => "Blue Gum",
            Honey::Lavender => "Lavender",
            Honey::Clover => "Clover",
            Honey::Canola => "Canola",
        }
    }

    /// The price of this honey against blend, for comb, bulk and jars alike.
    ///
    /// Leatherwood is Tasmania's signature honey. Tea-tree is sold on the
    /// manuka name. Canola sets hard within weeks and goes to the packers.
    pub fn price_mul(self) -> f32 {
        match self {
            Honey::Leatherwood => 2.5,
            Honey::TeaTree => 1.8,
            Honey::BlueGum | Honey::Lavender => 1.5,
            Honey::Clover => 1.2,
            Honey::Blend => 1.0,
            Honey::Canola => 0.9,
        }
    }

    /// The flower a variety is named for.
    pub fn species(self) -> Option<Species> {
        Some(match self {
            Honey::Blend => return None,
            Honey::Leatherwood => Species::Leatherwood,
            Honey::TeaTree => Species::TeaTree,
            Honey::BlueGum => Species::BlueGum,
            Honey::Lavender => Species::Lavender,
            Honey::Clover => Species::WhiteClover,
            Honey::Canola => Species::Canola,
        })
    }

    /// How much of a frame's honey has to come from this variety's flower for
    /// the frame to sell as it. One figure for now, in line with how pure a
    /// stand has to be to read as that flower on the map; a stricter bar for
    /// one variety goes here.
    pub fn purity(self) -> f32 {
        LANDMARK_PURITY
    }

    /// What a frame holding `mix` sells as.
    pub fn grade(mix: &HoneyMix) -> Honey {
        let total = mix.total();
        if total <= 0.0 {
            return Honey::Blend;
        }
        Honey::ALL
            .into_iter()
            .find(|h| {
                h.species()
                    .is_some_and(|s| mix.units_of(Source::Flower(s).code()) / total >= h.purity())
            })
            .unwrap_or(Honey::Blend)
    }

    /// The share of `mix` from this variety's flower; for blend, the largest
    /// share from any one flower.
    pub fn share(self, mix: &HoneyMix) -> f32 {
        let total = mix.total();
        if total <= 0.0 {
            return 0.0;
        }
        match self.species() {
            Some(s) => mix.units_of(Source::Flower(s).code()) / total,
            None => mix.parts().first().map_or(0.0, |&(_, n)| n / total),
        }
    }
}

/// `mix` as the flowers it came from, largest first ("Leatherwood 80% ·
/// White Clover 20%"), for a tooltip.
pub fn breakdown(mix: &HoneyMix) -> String {
    let total = mix.total();
    if total <= 0.0 {
        return "No honey".to_string();
    }
    mix.parts()
        .into_iter()
        .map(|(src, n)| {
            let name = match src {
                Some(Source::Flower(s)) => s.name(),
                Some(Source::Patty) => "Patty",
                None => "Unrecorded",
            };
            format!("{name} {:.0}%", n / total * 100.0)
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Amounts held of each honey but blend; blend is whatever of the total is
/// left. Kept that way so that a total written by an older save, which knew
/// nothing of varieties, loads as all blend.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Varieties(std::collections::BTreeMap<Honey, u32>);

impl Varieties {
    /// Of `total`, how much is `kind`.
    pub fn of(&self, kind: Honey, total: u32) -> u32 {
        match kind {
            Honey::Blend => total.saturating_sub(self.0.values().sum()),
            k => self.0.get(&k).copied().unwrap_or(0).min(total),
        }
    }

    /// Note `n` more of `kind` (the caller adds it to the total).
    pub fn add(&mut self, kind: Honey, n: u32) {
        if kind != Honey::Blend && n > 0 {
            *self.0.entry(kind).or_default() += n;
        }
    }

    /// Note `n` of `kind` gone (the caller takes it off the total).
    pub fn take(&mut self, kind: Honey, n: u32) {
        if let Some(m) = self.0.get_mut(&kind) {
            *m = m.saturating_sub(n);
            if *m == 0 {
                self.0.remove(&kind);
            }
        }
    }

    /// Scale every amount by `k`, as the total is.
    pub fn scale(&mut self, k: f32) {
        for m in self.0.values_mut() {
            *m = (*m as f32 * k).round() as u32;
        }
        self.0.retain(|_, m| *m > 0);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::interior::Gain;

    fn mix(parts: &[(Species, f32)]) -> HoneyMix {
        let mut m = HoneyMix::default();
        for &(s, n) in parts {
            m.gain(n, Gain::From(Source::Flower(s)));
        }
        m
    }

    #[test]
    fn a_frame_sells_as_a_variety_only_when_pure_enough() {
        let lw = |n| mix(&[(Species::Leatherwood, n), (Species::WhiteGum, 100.0 - n)]);
        assert_eq!(Honey::grade(&lw(70.0)), Honey::Leatherwood);
        assert_eq!(Honey::grade(&lw(69.0)), Honey::Blend);
        assert_eq!(
            Honey::grade(&mix(&[(Species::WhiteClover, 9.0), (Species::Wattle, 1.0)])),
            Honey::Clover
        );
        // Pure, but not a flower sold under its own name.
        assert_eq!(
            Honey::grade(&mix(&[(Species::Blackberry, 5.0)])),
            Honey::Blend
        );
        // Honey of unknown origin never makes a variety.
        let mut m = mix(&[(Species::Leatherwood, 60.0)]);
        m.gain(40.0, Gain::Unknown);
        assert_eq!(Honey::grade(&m), Honey::Blend);
        assert_eq!(Honey::grade(&HoneyMix::default()), Honey::Blend);
    }

    #[test]
    fn blend_is_whatever_the_varieties_do_not_account_for() {
        let mut v = Varieties::default();
        v.add(Honey::Leatherwood, 30);
        v.add(Honey::Blend, 99);
        assert_eq!(v.of(Honey::Leatherwood, 100), 30);
        assert_eq!(v.of(Honey::Blend, 100), 70);
        v.take(Honey::Leatherwood, 50);
        assert_eq!(v.of(Honey::Blend, 70), 70);
        assert_eq!(v, Varieties::default());
    }
}

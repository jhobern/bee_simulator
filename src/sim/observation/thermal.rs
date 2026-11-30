use super::{Concern, Observation, ProbeReading, TICKS_PER_DAY};
use crate::sim::hive::{BROOD_MAX, BROOD_MIN};
use serde::{Deserialize, Serialize};

/// The model samples the brood core in a box containing brood, box air otherwise.
/// This describes only the sampled box, never the whole colony's brood presence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemperatureSite {
    BroodCore,
    BoxAir,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalObserved {
    pub brood_core: f32,
    pub box_air: f32,
    pub brood_present: bool,
}

fn concern(temperature: f32) -> Option<Concern> {
    if temperature < BROOD_MIN {
        Some(Concern::BroodCold)
    } else if temperature > BROOD_MAX {
        Some(Concern::BroodHot)
    } else {
        None
    }
}

impl ThermalObserved {
    pub fn concern(self) -> Option<Concern> {
        self.brood_present
            .then(|| concern(self.brood_core))
            .flatten()
    }

    pub fn summary(self) -> String {
        format!(
            "core {:.1} °C; box air {:.1} °C; {}",
            self.brood_core,
            self.box_air,
            if self.brood_present {
                "brood present"
            } else {
                "no brood observed"
            }
        )
    }
}

impl ProbeReading {
    /// A rounded, approximate probe can flag a reason to inspect, not damage.
    pub fn thermal_concern(self) -> Option<Concern> {
        match self.temperature_site {
            Some(TemperatureSite::BroodCore) => concern(self.temperature),
            Some(TemperatureSite::BoxAir) | None => None,
        }
    }

    pub fn thermal_summary(self, now: u64) -> String {
        let age = now.saturating_sub(self.tick) as f32 / TICKS_PER_DAY as f32;
        let site = match self.temperature_site {
            Some(TemperatureSite::BroodCore) => "brood core; brood in this box",
            Some(TemperatureSite::BoxAir) => "box air; no brood in this box",
            None => "site/brood presence unknown",
        };
        format!(
            "~{:.0} ±2 °C ({site}); {age:.1}d old{}",
            self.temperature,
            if now < self.tick || now - self.tick >= TICKS_PER_DAY {
                "; stale — recheck"
            } else {
                ""
            }
        )
    }
}

impl Observation {
    /// Thermal point readings are not extrapolated. Like acoustic warnings,
    /// they expire after one day; the dated evidence remains in the records.
    pub fn thermal_concerns(&self, now: u64) -> Vec<Concern> {
        let mut out = Vec::new();
        let fresh = |tick| tick <= now && now - tick < TICKS_PER_DAY;
        if let Some(s) = self.last
            && fresh(s.tick)
            && let Some(c) = s.thermal.and_then(ThermalObserved::concern)
        {
            out.push(c);
        }
        for probe in self.probes.iter().flatten() {
            if let Some(r) = probe.reading
                && fresh(r.tick)
                // A full inspection supersedes older probes, but a newer
                // partial probe cannot clear an inspection's colony finding.
                && self.last.is_none_or(|s| s.thermal.is_none() || r.tick > s.tick)
                && let Some(c) = r.thermal_concern()
                && !out.contains(&c)
            {
                out.push(c);
            }
        }
        out
    }
}

impl Observation {
    /// Compact inspection facts; deliberately ignores the all-purpose sensor
    /// snapshot, which can exist with only a scale or entrance counter fitted.
    pub fn thermal_summary(&self, now: u64) -> String {
        let Some((s, thermal)) = self.last.and_then(|s| s.thermal.map(|t| (s, t))) else {
            return "Thermal inspection unknown".into();
        };
        let age = now.saturating_sub(s.tick) as f32 / TICKS_PER_DAY as f32;
        format!(
            "Thermal inspection ({age:.1}d old): {}{}",
            thermal.summary(),
            if now < s.tick || now - s.tick >= TICKS_PER_DAY {
                "; stale — recheck"
            } else {
                ""
            }
        )
    }

    pub fn thermal_diagnosis(&self, now: u64) -> String {
        let mut lines = vec![self.thermal_summary(now)];
        let concerns = self.thermal_concerns(now);
        if !concerns.is_empty() {
            lines.push(format!(
                "Recheck: {}.",
                concerns
                    .iter()
                    .map(|c| c.label())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let installed = self.probes.iter().flatten().count();
        if installed == 0 {
            lines.push("No box probes fitted; unobserved temperatures are unknown.".into());
        } else {
            lines.push(format!(
                "Probes fitted to {installed}/{} box slots; readings describe only those boxes.",
                self.probes.len()
            ));
            for (bi, probe) in self.probes.iter().enumerate() {
                if let Some(probe) = probe {
                    lines.push(format!(
                        "Box {}: {}",
                        bi + 1,
                        probe.reading.map_or_else(
                            || "waiting for a collected reading".into(),
                            |r| r.thermal_summary(now)
                        )
                    ));
                }
            }
        }
        lines.push(format!(
            "Brood safe band: {BROOD_MIN:.0}–{BROOD_MAX:.0} °C. Out-of-band brood readings are reasons to recheck, not evidence of past brood deaths. Cold box air without brood is not brood damage. Thermal warnings expire after one day; no warning is not a complete health check."
        ));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::observation::{InspectionRecord, Probe, Snapshot};
    use crate::sim::{
        Hive,
        interior::{Cell, Material},
    };
    use rand::{SeedableRng, rngs::StdRng};

    fn hive(brood: bool) -> Hive {
        let mut h = Hive::new((10, 10), 0, &mut StdRng::seed_from_u64(42));
        for frame in &mut h.frames {
            frame.cells.fill(Cell::Comb);
        }
        if brood {
            h.frames[0].cells[0] = Cell::Egg { age: 0 };
        }
        h.recount();
        h
    }

    #[test]
    fn thermal_inspection_distinguishes_core_air_and_brood_presence_at_existing_boundaries() {
        for (temperature, expected) in [
            (BROOD_MIN - 1.0, Some(Concern::BroodCold)),
            (BROOD_MIN, None),
            (BROOD_MAX, None),
            (BROOD_MAX + 1.0, Some(Concern::BroodHot)),
        ] {
            for brood in [true, false] {
                let mut h = hive(brood);
                h.brood_temp = temperature;
                h.hive_temp = -5.0;
                h.inspect(0);
                let t = h.obs.last.unwrap().thermal.unwrap();
                assert_eq!(t.brood_core, temperature);
                assert_eq!(t.box_air, -5.0);
                assert_eq!(t.brood_present, brood);
                assert_eq!(
                    h.obs.thermal_concerns(0),
                    expected.filter(|_| brood).into_iter().collect::<Vec<_>>()
                );
                let recorded = h.obs.thermal_diagnosis(0);
                h.brood_temp = 99.0;
                h.hive_temp = 99.0;
                h.frames[0].cells[0] = Cell::Comb;
                h.recount();
                assert_eq!(h.obs.thermal_diagnosis(0), recorded);
                assert!(h.obs.thermal_concerns(TICKS_PER_DAY).is_empty());
                assert!(h.obs.thermal_summary(TICKS_PER_DAY).contains("stale"));
                assert!(recorded.contains("not evidence of past brood deaths"));
            }
        }
    }

    #[test]
    fn thermal_probe_evidence_is_box_scoped_dated_and_not_a_scale_snapshot() {
        let mut h = hive(true);
        h.add_box_of(true, Material::Pine);
        h.brood_temp = BROOD_MIN - 2.0;
        h.hive_temp = 5.0;
        h.obs.scale = true;
        h.collect_instruments(0, true);
        assert!(h.obs.sensor.unwrap().thermal.is_none());
        assert!(h.obs.thermal_concerns(0).is_empty());
        h.obs.probes = vec![None, Some(Probe::default())];
        h.collect_instruments(1, true);
        let air = h.obs.probes[1].as_ref().unwrap().reading.unwrap();
        assert_eq!(air.temperature_site, Some(TemperatureSite::BoxAir));
        assert_eq!(air.temperature, 5.0);
        assert!(
            h.obs.thermal_concerns(1).is_empty(),
            "air cannot diagnose unseen brood"
        );
        assert!(h.obs.thermal_diagnosis(1).contains("1/2 box slots"));
        h.obs.probes[0] = Some(Probe::default());
        h.collect_instruments(2, false);
        assert!(
            h.obs.probes[0].as_ref().unwrap().reading.is_none(),
            "ordinary cache refresh is not a detailed reading"
        );
        h.collect_instruments(3, true);
        let core = h.obs.probes[0].as_ref().unwrap().reading.unwrap();
        assert_eq!(core.temperature_site, Some(TemperatureSite::BroodCore));
        assert_eq!(h.obs.thermal_concerns(3), vec![Concern::BroodCold]);
        assert!(h.obs.thermal_concerns(3 + TICKS_PER_DAY).is_empty());
        assert!(core.thermal_summary(3 + TICKS_PER_DAY).contains("stale"));
        h.obs.probes[0] = None;
        assert!(
            h.obs.thermal_concerns(3).is_empty(),
            "removed probe cannot raise a warning"
        );
    }

    #[test]
    fn thermal_new_inspection_supersedes_old_probe_but_partial_probe_cannot_clear_colony_finding() {
        let mut h = hive(true);
        h.obs.probes = vec![Some(Probe::default())];
        h.brood_temp = BROOD_MAX + 2.0;
        h.collect_instruments(0, true);
        assert_eq!(h.obs.thermal_concerns(0), vec![Concern::BroodHot]);
        h.brood_temp = BROOD_MIN;
        h.inspect(1);
        assert!(h.obs.thermal_concerns(1).is_empty());
        h.brood_temp = BROOD_MIN - 2.0;
        h.inspect(2);
        h.brood_temp = BROOD_MIN;
        h.collect_instruments(3, true);
        assert_eq!(h.obs.thermal_concerns(3), vec![Concern::BroodCold]);
        h.inspect(4);
        assert!(h.obs.thermal_concerns(4).is_empty());
    }

    #[test]
    fn thermal_legacy_snapshots_histories_and_probe_sites_remain_unknown() {
        let mut h = hive(true);
        h.brood_temp = BROOD_MIN - 2.0;
        let mut value = serde_json::to_value(h.inspection_snapshot(0)).unwrap();
        value.as_object_mut().unwrap().remove("thermal");
        let old: Snapshot = serde_json::from_value(value).unwrap();
        h.obs.inspect(old);
        assert!(old.thermal.is_none());
        assert_eq!(h.obs.thermal_summary(0), "Thermal inspection unknown");
        h.obs.probes = vec![Some(Probe::default())];
        h.collect_instruments(1, true);
        let mut value =
            serde_json::to_value(h.obs.probes[0].as_ref().unwrap().reading.unwrap()).unwrap();
        value.as_object_mut().unwrap().remove("temperature_site");
        let old: ProbeReading = serde_json::from_value(value).unwrap();
        h.obs.probes[0].as_mut().unwrap().reading = Some(old);
        assert!(h.obs.thermal_concerns(1).is_empty());
        assert!(
            old.thermal_summary(1)
                .contains("site/brood presence unknown")
        );
        let old: InspectionRecord = serde_json::from_value(serde_json::json!({
            "reading": {"tick": 0, "population": 100.0, "food": 200.0},
            "brood": 10.0, "queen": null
        }))
        .unwrap();
        assert!(old.thermal.is_none());
        let restored: Observation =
            serde_json::from_slice(&serde_json::to_vec(&h.obs).unwrap()).unwrap();
        assert_eq!(restored.thermal_diagnosis(1), h.obs.thermal_diagnosis(1));
    }
}

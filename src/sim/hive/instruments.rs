use super::*;
use crate::sim::observation::{AcousticReading, CROWDED_CELLS, ProbeReading, TemperatureSite};

impl Hive {
    /// Called only when a keeper or gateway can collect data. The sensor cache
    /// is deliberately not refreshed by any presentation/forecast code.
    pub fn collect_instruments(&mut self, tick: u64, detailed: bool) {
        if !self.obs.has_instruments() {
            return;
        }
        self.obs.sensor = Some(self.snapshot(tick));
        if !detailed {
            return;
        }
        for (bi, probe) in self.obs.probes.iter_mut().enumerate() {
            let Some(probe) = probe else { continue };
            let frames = &self.frames[bi * FRAMES_PER_BOX..(bi + 1) * FRAMES_PER_BOX];
            let brood: usize = frames.iter().map(|f| f.count(Cell::is_brood)).sum();
            let nectar: usize = frames.iter().map(|f| f.count(Cell::is_nectar)).sum();
            let cells: usize = frames.iter().map(|f| f.cells.len()).sum();
            let high = if brood == 0 {
                0.0
            } else {
                brood.next_power_of_two().max(2) as f32
            };
            probe.reading = Some(ProbeReading {
                tick,
                temperature: (if brood > 0 {
                    self.brood_temp
                } else {
                    self.hive_temp
                })
                .round(),
                moist: nectar > cells / 4,
                brood_low: high * 0.5,
                brood_high: high,
                capacity: cells as f32,
                temperature_site: Some(if brood > 0 {
                    TemperatureSite::BroodCore
                } else {
                    TemperatureSite::BoxAir
                }),
            });
        }
        if self.obs.acoustic {
            let snapshot = self.snapshot(tick);
            // Repeatable daily ambiguity; opening a menu or reloading cannot
            // reroll a warning. A signal is never a confirmed queen diagnosis.
            let mut seed = self.work_id ^ (tick / TICKS_PER_DAY).wrapping_mul(0x9e3779b97f4a7c15);
            let noise = crate::sim::flora::splitmix(&mut seed);
            self.obs.acoustic_reading = Some(AcousticReading {
                tick,
                queenless: !snapshot.queenright || noise.is_multiple_of(20),
                swarm_risk: snapshot.laying_room < CROWDED_CELLS || noise.is_multiple_of(23),
            });
        }
    }
}

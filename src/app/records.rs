use super::*;
use crate::sim::observation::{InspectionRecord, QuickReading};

pub const RECORD_KEEPING_COST: u64 = 300;
pub const GATEWAY_DAILY_COST: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Instrument {
    Scale,
    Counter,
    Gateway,
}

impl Instrument {
    pub const ALL: [Self; 3] = [Self::Scale, Self::Counter, Self::Gateway];

    pub fn name(self) -> &'static str {
        match self {
            Self::Scale => "Hive scale",
            Self::Counter => "Entrance counter",
            Self::Gateway => "Apiary gateway",
        }
    }

    pub fn cost(self) -> u64 {
        match self {
            Self::Scale => 150,
            Self::Counter => 80,
            Self::Gateway => 120,
        }
    }
}

impl App {
    pub fn buy_record_keeping(&mut self) {
        if self.workforce.record_keeping {
            self.set_toast("Record keeping is already enabled");
        } else if self.wallet < RECORD_KEEPING_COST {
            self.set_toast(format!("Record keeping costs ${RECORD_KEEPING_COST}"));
        } else {
            self.wallet -= RECORD_KEEPING_COST;
            self.workforce.record_keeping = true;
            self.last_saved_tick = u64::MAX;
            self.set_toast("Record keeping enabled; future inspections will be kept");
        }
    }

    pub(super) fn record_inspection(&mut self, ai: usize, hi: usize, quick: bool, keeper: usize) {
        let h = &mut self.apiaries[ai].hives[hi];
        let mut snap = h.snapshot(self.clock.tick);
        let mut seed = self.clock.tick ^ h.work_id ^ keeper as u64;
        let value = crate::sim::flora::splitmix(&mut seed);
        let noise = if keeper == 0 {
            0.0
        } else {
            let centered = (value % 2001) as f32 / 1000.0 - 1.0;
            centered * self.workforce.keepers[keeper].skill.reading_error()
        };
        snap.food *= 1.0 + noise;
        snap.population *= 1.0 - noise;
        snap.brood *= 1.0 + noise;
        let reading = QuickReading {
            tick: snap.tick,
            population: snap.population,
            food: snap.food,
        };
        if quick {
            h.obs.quick = Some(reading);
        } else {
            h.obs.inspect(snap);
        }
        let queen = (!quick
            && !h.is_queenless()
            && (h.obs.marked_queen == Some(h.queen.id) || value % 100 >= 15))
            .then_some(h.queen);
        if let Some(queen) = queen {
            h.obs.observe_queen(snap.tick, queen);
        }
        if self.workforce.record_keeping {
            h.obs.history.push(InspectionRecord {
                reading,
                brood: (!quick).then_some(snap.brood),
                queen,
            });
        }
    }

    pub(super) fn install_instrument(
        &mut self,
        ai: usize,
        hi: usize,
        instrument: Instrument,
    ) -> Result<String, String> {
        let ap = &mut self.apiaries[ai];
        let installed = match instrument {
            Instrument::Gateway => ap.stores.gateway,
            Instrument::Scale => ap.hives[hi].obs.scale,
            Instrument::Counter => ap.hives[hi].obs.counter,
        };
        if installed {
            return Err(format!("{} is already fitted", instrument.name()));
        }
        if self.wallet < instrument.cost() {
            return Err("Not enough money for the instrument".into());
        }
        self.wallet -= instrument.cost();
        match instrument {
            Instrument::Gateway => {
                ap.stores.gateway = true;
                for h in &mut ap.hives {
                    h.obs.gateway = true;
                }
            }
            _ => {
                let h = &mut ap.hives[hi];
                h.obs.managed_instruments = true;
                h.obs.gateway = ap.stores.gateway;
                match instrument {
                    Instrument::Scale => h.obs.scale = true,
                    Instrument::Counter => h.obs.counter = true,
                    Instrument::Gateway => unreachable!(),
                }
                h.obs.sensor = Some(h.snapshot(self.clock.tick));
            }
        }
        Ok(format!("{} installed", instrument.name()))
    }

    pub(super) fn read_local_instruments(&mut self, ai: usize) {
        for h in &mut self.apiaries[ai].hives {
            if h.obs.scale || h.obs.counter {
                h.obs.sensor = Some(h.snapshot(self.clock.tick));
            }
        }
    }

    pub(super) fn step_instruments(&mut self) {
        let mut gateways = 0;
        let mut alerts = Vec::new();
        for (ai, ap) in self.apiaries.iter_mut().enumerate() {
            gateways += u64::from(ap.stores.gateway);
            let on_site = self
                .workforce
                .keepers
                .iter()
                .any(|k| k.journey.is_none() && k.at == ap.pos);
            for (hi, h) in ap.hives.iter_mut().enumerate() {
                h.obs.gateway = ap.stores.gateway;
                if (on_site || ap.stores.gateway) && (h.obs.scale || h.obs.counter) {
                    h.obs.sensor = Some(h.snapshot(self.clock.tick));
                }
                if h.obs.scale && self.clock.tick.is_multiple_of(TICKS_PER_DAY / 24) {
                    let low = h
                        .obs
                        .concerns(
                            self.clock.tick,
                            h.counts.food() as f32,
                            h.population() as f32,
                        )
                        .contains(&crate::sim::Concern::LowStores);
                    if low && !h.obs.sensor_low_stores {
                        alerts.push((ai, hi));
                    }
                    h.obs.sensor_low_stores = low;
                }
            }
        }
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            let charge = gateways * GATEWAY_DAILY_COST;
            let paid = charge.min(self.wallet);
            self.wallet -= paid;
            self.arrears += charge - paid;
        }
        for (ai, hi) in alerts {
            match self.work_target(ai, hi) {
                Ok(hive) => {
                    let message = format!(
                        "Scale warning: {} hive {} may be low on stores",
                        self.apiary_name(ai),
                        hi + 1
                    );
                    self.workforce.notices.push_back(keepers::WorkNotice {
                        tick: self.clock.tick,
                        keeper: self.workforce.selected,
                        message: message.clone(),
                        failed: false,
                        follow_up: Some(keepers::Assignment {
                            apiary: ai,
                            hive,
                            work: keepers::Work::Feed,
                            reserved: None,
                            automatic: false,
                        }),
                    });
                    while self.workforce.notices.len() > 100 {
                        self.workforce.notices.pop_front();
                    }
                    self.set_toast(message);
                    if self.workforce.pause_on_alert {
                        if self.speed != Speed::Paused {
                            self.last_speed = self.speed;
                        }
                        self.speed = Speed::Paused;
                    }
                }
                Err(why) => self.set_toast(format!("Instrument alert failed: {why}")),
            }
        }
    }
}

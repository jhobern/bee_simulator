use super::*;
use crate::sim::observation::{InspectionRecord, QuickReading};

pub const RECORD_KEEPING_COST: u64 = 300;
pub const GATEWAY_DAILY_COST: u64 = 1;
pub const SEASONAL_FORECAST_COST: u64 = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedQueenGrades {
    pub gentleness: &'static str,
    pub productivity: &'static str,
    pub hardiness: &'static str,
    pub observed_at: u64,
}

/// Shared knowledge rule: three saved full observations of this identity,
/// using the latest recorded traits, never the live queen's hidden traits.
pub fn recorded_queen_grades<'a>(
    records: impl IntoIterator<Item = &'a InspectionRecord>,
    id: u64,
) -> Option<RecordedQueenGrades> {
    let mut count = 0;
    let mut latest = None;
    for record in records {
        if let Some(queen) = record.queen.filter(|q| q.id == id) {
            count += 1;
            if latest.is_none_or(|(tick, _)| record.reading.tick >= tick) {
                latest = Some((record.reading.tick, queen));
            }
        }
    }
    if count < 3 {
        return None;
    }
    let (observed_at, queen) = latest?;
    let grade = |v: f32| {
        if v > 0.2 {
            "above average"
        } else if v < -0.2 {
            "below average"
        } else {
            "average"
        }
    };
    Some(RecordedQueenGrades {
        gentleness: grade(queen.traits.temper),
        productivity: grade(queen.traits.productivity),
        hardiness: grade(queen.traits.hardiness),
        observed_at,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Instrument {
    Scale,
    Counter,
    Gateway,
    Probe { box_index: usize },
    Acoustic,
}

impl Instrument {
    pub const ALL: [Self; 4] = [Self::Scale, Self::Counter, Self::Acoustic, Self::Gateway];

    pub fn name(self) -> &'static str {
        match self {
            Self::Scale => "Hive scale",
            Self::Counter => "Entrance counter",
            Self::Gateway => "Apiary gateway",
            Self::Probe { .. } => "Temperature/humidity probe",
            Self::Acoustic => "Acoustic monitor",
        }
    }

    pub fn cost(self) -> u64 {
        match self {
            Self::Scale => 150,
            Self::Counter => 80,
            Self::Gateway => 120,
            Self::Probe { .. } => 40,
            Self::Acoustic => 200,
        }
    }

    pub fn benefit(self) -> &'static str {
        match self {
            Self::Scale => "Tracks food stores for feeding decisions (not gross hive weight).",
            Self::Counter => "Estimates population between inspections; does not reveal brood.",
            Self::Gateway => {
                "Collects installed sensors remotely; $1/day per yard. No sensor included."
            }
            Self::Acoustic => "Flags possible queenlessness or swarm risk; inspect to confirm.",
            Self::Probe { .. } => {
                "Box temperature, moisture load and rough brood band; not measured %RH."
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeasonalForecast {
    pub purchased: u64,
    pub starts: u64,
    pub ends: u64,
    pub regions: Vec<RegionalForecast>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegionalForecast {
    pub region: crate::sim::Region,
    pub sites: u32,
    pub nectar_low: f32,
    pub nectar_high: f32,
    pub pollen_low: f32,
    pub pollen_high: f32,
    pub temperature: f32,
    pub rain_fraction: f32,
    pub flowers: Vec<crate::sim::flora::Species>,
}

impl App {
    pub fn buy_seasonal_forecast(&mut self, calendar: &crate::sim::calendar::FlowCalendar) {
        use crate::sim::time::{Clock, DAYS_PER_MONTH};
        let month_ticks = DAYS_PER_MONTH * TICKS_PER_DAY;
        let starts = (self.clock.tick / month_ticks + 1) * month_ticks;
        if self
            .workforce
            .forecast
            .as_ref()
            .is_some_and(|f| f.starts == starts)
        {
            self.set_toast("Next month's forecast is already in your records");
            return;
        }
        if self.wallet < SEASONAL_FORECAST_COST {
            self.set_toast(format!(
                "A regional forecast costs ${SEASONAL_FORECAST_COST}"
            ));
            return;
        }
        let month = Clock { tick: starts }.month();
        let regions = crate::sim::Region::ALL
            .into_iter()
            .map(|region| {
                let flow = calendar.region(region);
                let normal = region.climate().normals[month as usize];
                let rain_fraction = (normal.rain_days / month.days()).clamp(0.0, 1.0);
                // A planning range from public flora and climate normals, not
                // tomorrow's weather RNG or the colonies' private forage memory.
                let opportunity =
                    (1.0 - 0.5 * rain_fraction) * ((normal.max - 8.0) / 12.0).clamp(0.0, 1.0);
                let mut flowers = flow.species();
                flowers.retain(|&s| flow.nectar(s, month as usize) > 0.0);
                flowers.sort_by(|&a, &b| {
                    flow.nectar(b, month as usize)
                        .total_cmp(&flow.nectar(a, month as usize))
                });
                flowers.truncate(3);
                RegionalForecast {
                    region,
                    sites: flow.sites,
                    nectar_low: flow.total(month as usize) * opportunity * 0.5,
                    nectar_high: flow.total(month as usize) * (opportunity + 0.25).min(1.0),
                    pollen_low: flow.pollen(month as usize) * opportunity * 0.5,
                    pollen_high: flow.pollen(month as usize) * (opportunity + 0.25).min(1.0),
                    temperature: normal.mean(),
                    rain_fraction,
                    flowers,
                }
            })
            .collect();
        self.account_expense(
            Category::Forecasts,
            SEASONAL_FORECAST_COST,
            SEASONAL_FORECAST_COST,
        );
        self.workforce.forecast = Some(SeasonalForecast {
            purchased: self.clock.tick,
            starts,
            ends: starts + month_ticks,
            regions,
        });
        self.mark_work_changed();
        self.set_toast("Next month's regional planning forecast purchased");
    }

    pub fn buy_record_keeping(&mut self) {
        if self.workforce.record_keeping {
            self.set_toast("Record keeping is already enabled");
        } else if self.wallet < RECORD_KEEPING_COST {
            self.set_toast(format!("Record keeping costs ${RECORD_KEEPING_COST}"));
        } else {
            self.workforce
                .breeding
                .record_records_purchase(self.clock.tick);
            let cost = self
                .breeding_accounting()
                .records_setup
                .expect("recorded purchase")
                .amount;
            self.account_expense(Category::RecordsSetup, cost, cost);
            self.workforce.record_keeping = true;
            self.last_saved_tick = u64::MAX;
            self.set_toast("Record keeping enabled; future inspections will be kept");
        }
    }

    pub(super) fn record_inspection(&mut self, ai: usize, hi: usize, quick: bool, keeper: usize) {
        let h = &mut self.apiaries[ai].hives[hi];
        let mut snap = if quick {
            h.snapshot(self.clock.tick)
        } else {
            h.inspection_snapshot(self.clock.tick)
        };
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
                thermal: snap.thermal,
            });
        }
    }

    pub(super) fn instrument_precheck(
        &self,
        ai: usize,
        hi: usize,
        instrument: Instrument,
    ) -> Result<(), String> {
        let ap = &self.apiaries[ai];
        let installed = match instrument {
            Instrument::Gateway => ap.stores.gateway,
            Instrument::Scale => ap.hives[hi].obs.scale,
            Instrument::Counter => ap.hives[hi].obs.counter,
            Instrument::Acoustic => ap.hives[hi].obs.acoustic,
            Instrument::Probe { box_index } => {
                if box_index >= ap.hives[hi].boxes() {
                    return Err("The planned probe box no longer exists".into());
                }
                ap.hives[hi]
                    .obs
                    .probes
                    .get(box_index)
                    .is_some_and(Option::is_some)
            }
        };
        if installed {
            return Err(format!("{} is already fitted", instrument.name()));
        }
        Ok(())
    }

    pub(super) fn install_instrument(
        &mut self,
        ai: usize,
        hi: usize,
        instrument: Instrument,
    ) -> Result<String, String> {
        self.instrument_precheck(ai, hi, instrument)?;
        if self.wallet < instrument.cost() {
            return Err("Not enough money for the instrument".into());
        }
        self.account_expense(Category::Equipment, instrument.cost(), instrument.cost());
        let ap = &mut self.apiaries[ai];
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
                    Instrument::Acoustic => h.obs.acoustic = true,
                    Instrument::Probe { box_index } => {
                        h.obs.probes.resize_with(h.boxes(), || None);
                        h.obs.probes[box_index] = Some(Default::default());
                    }
                    Instrument::Gateway => unreachable!(),
                }
                h.collect_instruments(self.clock.tick, true);
            }
        }
        Ok(format!("{} installed", instrument.name()))
    }

    pub(super) fn read_local_instruments(&mut self, ai: usize) {
        for h in &mut self.apiaries[ai].hives {
            h.collect_instruments(self.clock.tick, true);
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
                if on_site || ap.stores.gateway {
                    h.collect_instruments(
                        self.clock.tick,
                        self.clock.tick.is_multiple_of(TICKS_PER_DAY / 24),
                    );
                }
                if self.clock.tick.is_multiple_of(TICKS_PER_DAY / 24) && h.obs.acoustic {
                    let warning = h.obs.acoustic_reading.is_some_and(|r| {
                        self.clock.tick.saturating_sub(r.tick) < TICKS_PER_DAY
                            && (r.queenless || r.swarm_risk)
                    });
                    if warning && !h.obs.acoustic_alerted {
                        alerts.push((ai, hi, true));
                    }
                    h.obs.acoustic_alerted = warning;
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
                        alerts.push((ai, hi, false));
                    }
                    h.obs.sensor_low_stores = low;
                }
            }
        }
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            let charge = gateways * GATEWAY_DAILY_COST;
            let paid = charge.min(self.wallet);
            self.account_expense(Category::Monitoring, paid, charge);
            self.arrears += charge - paid;
        }
        for (ai, hi, acoustic) in alerts {
            match self.work_target(ai, hi) {
                Ok(hive) => {
                    let message = format!(
                        "{}: {} hive {}",
                        if acoustic {
                            "Acoustic warning: possible queenlessness or swarm piping; inspect to confirm"
                        } else {
                            "Scale warning: stores may be low"
                        },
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
                            work: if acoustic {
                                keepers::Work::Inspect
                            } else {
                                keepers::Work::Feed
                            },
                            reserved: None,
                            automatic: false,
                        }),
                        target: Some((ai, hive)),
                        repeats: 0,
                        last_tick: None,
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

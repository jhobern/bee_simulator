use super::*;
use crate::app::keepers::{FollowCondition, Work};
use crate::app::records::{Instrument, RECORD_KEEPING_COST, SEASONAL_FORECAST_COST};

impl GuiApp {
    pub(super) fn records_ui(&mut self, ui: &mut egui::Ui) {
        self.forecast_ui(ui);
        if !self.app.workforce.record_keeping
            && ui
                .button(format!("Buy record keeping (${RECORD_KEEPING_COST})"))
                .clicked()
        {
            self.app.buy_record_keeping();
        }
        let ai = self.app.sel_apiary;
        let hi = self.app.sel_hive;
        let has_hive = self.app.apiaries[ai].hives.get(hi).is_some();
        ui.label(format!("Working at {}", self.app.apiary_name(ai)));
        ui.label("Without a gateway, readings are collected only while a keeper is on site.");
        let boxes = self.app.apiaries[ai].hives.get(hi).map_or(0, |h| h.boxes());
        for instrument in Instrument::ALL
            .into_iter()
            .chain((0..boxes).map(|box_index| Instrument::Probe { box_index }))
        {
            let installed = match instrument {
                Instrument::Gateway => self.app.apiaries[ai].stores.gateway,
                Instrument::Scale => has_hive && self.app.apiaries[ai].hives[hi].obs.scale,
                Instrument::Counter => has_hive && self.app.apiaries[ai].hives[hi].obs.counter,
                Instrument::Acoustic => has_hive && self.app.apiaries[ai].hives[hi].obs.acoustic,
                Instrument::Probe { box_index } => self.app.apiaries[ai].hives[hi]
                    .obs
                    .probes
                    .get(box_index)
                    .is_some_and(Option::is_some),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(match instrument {
                    Instrument::Probe { box_index } => {
                        format!("{} · box {}", instrument.name(), box_index + 1)
                    }
                    _ => instrument.name().to_owned(),
                });
                if installed {
                    ui.label("Installed");
                } else if ui
                    .add_enabled(
                        has_hive || instrument == Instrument::Gateway,
                        egui::Button::new(format!("Queue install (${})", instrument.cost())),
                    )
                    .clicked()
                {
                    self.app.queue_work(ai, hi, Work::Install(instrument));
                }
            });
        }
        ui.label("Gateway upkeep: $1/day per yard.");
        ui.label(
            "Probes travel with moved boxes; returning an empty box to stores retires its probe.",
        );
        if !has_hive {
            return;
        }
        ui.horizontal(|ui| {
            if ui.button("Quick check").clicked() {
                self.queue_selected(Work::QuickInspect);
            }
            if ui.button("Full inspection").clicked() {
                self.queue_selected(Work::Inspect);
            }
            if ui.button("Mark queen").clicked() {
                self.queue_selected(Work::MarkQueen);
            }
        });
        ui.label("Quick checks record stores and population; full inspections also record brood and queen details.");
        ui.collapsing("Conditional follow-ups", |ui| {
            ui.label("Inspect first; test only that inspection's result. A triggered action runs next. Otherwise it is skipped.");
            ui.label("Up-front payment reserves the follow-up now; skipping/cancelling/failure refunds unused supplies. Pay-later can fail. ETA assumes it triggers.");
            for (condition, work, label) in [
                (FollowCondition::LowStores, Work::Feed, "If stores low: feed syrup"),
                (FollowCondition::PollenShort, Work::Patty, "If pollen short: feed pollen"),
                (FollowCondition::Crowded, Work::AddBox { deep: true, tier: self.app.build_material().tier() }, "If crowded: add deep super (selected material)"),
                (FollowCondition::Queenless, Work::Requeen(crate::sim::QueenGrade::Standard), "If queenless: standard queen"),
            ] {
                if ui.button(label).clicked() {
                    self.queue_selected(Work::InspectThen { condition, work: Box::new(work) });
                }
            }
            ui.label("Other feeding, super, queen and frame-transfer jobs: use 'Condition' on a queued job.");
        });
        ui.label("Colony notebook");
        if ui
            .text_edit_multiline(&mut self.app.apiaries[ai].hives[hi].obs.notebook)
            .changed()
        {
            self.app.mark_work_changed();
        }
        let h = &self.app.apiaries[ai].hives[hi];
        let sighting = h.obs.last_queen_sighting();
        if let Some(seen) = sighting {
            ui.label(format!(
                "Last seen queen: {}; observed {:.1} days ago",
                if seen.marked { "marked" } else { "unmarked" },
                self.app.clock.tick.saturating_sub(seen.tick) as f32 / TICKS_PER_DAY as f32
            ));
        }
        if let Some(sensor) = h.obs.sensor {
            ui.label(format!(
                "Readings collected {:.1} days ago{}",
                self.app.clock.tick.saturating_sub(sensor.tick) as f32 / TICKS_PER_DAY as f32,
                if h.obs.gateway { " (live gateway)" } else { "" }
            ));
        }
        for (bi, probe) in h.obs.probes.iter().enumerate() {
            if let Some(reading) = probe.as_ref().and_then(|p| p.reading) {
                let age =
                    self.app.clock.tick.saturating_sub(reading.tick) as f32 / TICKS_PER_DAY as f32;
                ui.label(format!(
                    "Box {} probe · {:.1}d old: ~{:.0} ±2 °C; moisture load {}; brood {}",
                    bi + 1,
                    age,
                    reading.temperature,
                    if reading.moist { "high" } else { "low" },
                    reading
                        .brood(self.app.clock.tick)
                        .label_with_unit(units::frames_of_brood_short, "fr")
                ));
            }
        }
        if h.obs.probes.iter().any(Option::is_some) {
            ui.label("Temperature uses the model's brood/box air temperature. Humidity is a coarse uncapped-nectar moisture proxy, not %RH. Values describe collection time; brood bands widen with age. Partial box coverage is not a colony total.");
        }
        if let Some(reading) = h.obs.acoustic_reading {
            ui.label(format!(
                "Acoustic · {:.1}d old: {} / {}",
                self.app.clock.tick.saturating_sub(reading.tick) as f32 / TICKS_PER_DAY as f32,
                if reading.queenless {
                    "possible queenless roar"
                } else {
                    "no queenless signal"
                },
                if reading.swarm_risk {
                    "possible swarm piping"
                } else {
                    "no piping signal"
                },
            ));
            ui.label("Approximate hourly signals; false positives are possible. No signal does not confirm queen health. Warnings expire after one day; inspect before intervening.");
        }
        if self.app.workforce.record_keeping {
            let projected = h.obs.forecast(self.app.clock.tick + TICKS_PER_DAY);
            ui.label(format!(
                "One-day projection: {} bees · {} · brood {}",
                projected.population.label_with(units::bee_count),
                projected.food.label_with_unit(units::honey_kg_short, "kg"),
                projected
                    .brood
                    .label_with_unit(units::frames_of_brood_short, "fr")
            ));
            ui.label("Three recorded visits ≥½ day apart estimate curvature; uncertainty includes curvature. Needs three full brood readings for brood. Beyond two days from the last reading, or with excessive uncertainty: ?.");
            let records = &h.obs.history;
            let rect = ui.allocate_space(vec2(ui.available_width(), 45.0)).1;
            if records.len() > 1 {
                let max = records
                    .iter()
                    .map(|r| r.reading.food)
                    .fold(1.0_f32, f32::max);
                let points: Vec<_> = records
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        egui::pos2(
                            rect.left() + rect.width() * i as f32 / (records.len() - 1) as f32,
                            rect.bottom() - rect.height() * r.reading.food / max,
                        )
                    })
                    .collect();
                ui.painter().add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5, Color32::GOLD),
                ));
            }
            ui.label("Stores across recorded visits");
            for r in records.iter().rev().take(20) {
                let brood = r
                    .brood
                    .map_or("not checked".into(), |v| format!("{v:.0} cells"));
                ui.label(format!(
                    "Day {}: {} bees; {}; brood {brood}",
                    r.reading.tick / TICKS_PER_DAY + 1,
                    units::bee_count(r.reading.population),
                    units::honey_mass(r.reading.food)
                ));
            }
            let seen: Vec<_> = records
                .iter()
                .filter_map(|r| r.queen)
                .filter(|q| sighting.is_some_and(|s| q.id == s.queen.id))
                .collect();
            if seen.len() >= 3 {
                let q = seen.last().expect("three observations");
                let grade = |v: f32| {
                    if v > 0.2 {
                        "above average"
                    } else if v < -0.2 {
                        "below average"
                    } else {
                        "average"
                    }
                };
                ui.label(format!(
                    "Recorded queen: gentleness {}, productivity {}, hardiness {}",
                    grade(q.traits.temper),
                    grade(q.traits.productivity),
                    grade(q.traits.hardiness)
                ));
            } else {
                ui.label("Three full observations of the same queen reveal broad trait grades.");
            }
        }
    }

    fn forecast_ui(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Seasonal forecast", |ui| {
                    if ui.button(format!("Buy next month's regional outlook (${SEASONAL_FORECAST_COST})")).clicked() {
                        let key = (self.app.world.seed, self.app.worldgen_count);
                        if self.calendar.as_ref().is_none_or(|(k, _)| *k != key) {
                            self.calendar = Some((key, crate::sim::calendar::FlowCalendar::build(&self.app.world)));
                        }
                        self.app.buy_seasonal_forecast(&self.calendar.as_ref().expect("built calendar").1);
                    }
                    ui.label("One bulletin per purchase month, all regions. Public flora + climate normals only; not a prediction of weather, standing nectar or honey yield.");
                    if let Some(f) = &self.app.workforce.forecast {
                        let month = crate::sim::Clock { tick: f.starts }.month();
                        ui.label(format!("{} outlook · bought {:.1} days ago · {}",
                            month.name(),
                            self.app.clock.tick.saturating_sub(f.purchased) as f32 / TICKS_PER_DAY as f32,
                            if self.app.clock.tick >= f.ends { "EXPIRED" } else if self.app.clock.tick >= f.starts { "current month" } else { "next month" }));
                        for r in &f.regions {
                            if r.sites == 0 {
                                ui.label(format!("{}: no mapped flowering sites", r.region.name()));
                                continue;
                            }
                            ui.label(format!(
                                "{}: nectar {:.0}–{:.0}, pollen {:.0}–{:.0} potential/site · normal {:.0} °C, {:.0}% rainy days · {}",
                                r.region.name(), r.nectar_low, r.nectar_high, r.pollen_low, r.pollen_high,
                                r.temperature, r.rain_fraction * 100.0,
                                r.flowers.iter().map(|s| s.name()).collect::<Vec<_>>().join(", ")
                            ));
                        }
                        ui.label("Broad planning ranges in simulation forage units/site; weather, depletion and colony strength can put actual harvest outside them. The free flow calendar remains available.");
                    }
                });
    }
}

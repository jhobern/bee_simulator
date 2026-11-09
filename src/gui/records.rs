use super::*;
use crate::app::keepers::Work;
use crate::app::records::{Instrument, RECORD_KEEPING_COST};

impl GuiApp {
    pub(super) fn records_ui(&mut self, ui: &mut egui::Ui) {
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
        for instrument in Instrument::ALL {
            let installed = match instrument {
                Instrument::Gateway => self.app.apiaries[ai].stores.gateway,
                Instrument::Scale => has_hive && self.app.apiaries[ai].hives[hi].obs.scale,
                Instrument::Counter => has_hive && self.app.apiaries[ai].hives[hi].obs.counter,
            };
            ui.horizontal(|ui| {
                ui.label(instrument.name());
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
        if self.app.workforce.record_keeping {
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
}

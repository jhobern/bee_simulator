use super::*;
use crate::app::keepers::Work;
use crate::app::staff::{Rule, StandingOrder};

impl GuiApp {
    pub(super) fn staff_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Candidates refresh every 7 game days. First day's wages are paid on hire; transport is included.");
        for c in self.app.staff_candidates() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}: {}, ${}/day",
                    c.name,
                    c.skill.name(),
                    c.skill.wage()
                ));
                if ui.button("Hire").clicked() {
                    self.app.hire_keeper(c.id);
                }
            });
        }
        let ki = self.app.workforce.selected;
        let k = &self.app.workforce.keepers[ki];
        ui.separator();
        ui.label(format!(
            "{}: {}, ${}/day; {} completed jobs",
            k.name,
            k.skill.name(),
            k.wage,
            k.jobs_done
        ));
        if ki != 0 && ui.button("Dismiss selected keeper").clicked() {
            self.app.dismiss_keeper(ki);
            return;
        }
        if ui
            .button("Station at this yard and queue the drive")
            .clicked()
        {
            self.app.workforce.keepers[ki].station = self.app.sel_apiary;
            self.app.queue_work(self.app.sel_apiary, 0, Work::Visit);
        }
        let station = self.app.workforce.keepers[ki].station;
        ui.label(format!("Standing orders cover {}. They run once each morning, only when idle, using this keeper's own last inspections.",
            self.app.apiary_name(station)));
        ui.label("Lower priority numbers run first. Manual queued jobs take precedence. Costs include supplies consumed.");
        ui.label("Harvest budgets limit jars at their shop cost; unpacked honey stays in bulk.");
        ui.label("Super orders respond to recorded storage space, not brood congestion. Inspect brood frames and the excluder when laying space is low.");
        ui.label("Storage space includes unused foundation: bees still need to draw it. A new empty super prevents another shortage-based order after the next inspection.");
        if let Some(blocked) = &self.app.workforce.keepers[ki].blocked_order {
            ui.label(format!(
                "Blocked: {}. {} attempts; last {}. Retried each morning while idle.",
                blocked.reason,
                blocked.attempts,
                self.app.when(blocked.last_tick)
            ));
        }
        let mut remove = None;
        let mut changed = false;
        for (i, order) in self.app.workforce.keepers[ki].orders.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut order.enabled, order.rule.name()).changed();
                    ui.label("Priority");
                    changed |= ui
                        .add(egui::DragValue::new(&mut order.priority).range(0..=99))
                        .changed();
                    ui.label("Cost cap $");
                    changed |= ui
                        .add(egui::DragValue::new(&mut order.cost_cap).range(0..=10000))
                        .changed();
                    if matches!(order.rule, Rule::FeedLow | Rule::InspectStale) {
                        ui.label(if order.rule == Rule::FeedLow {
                            "Food game-days"
                        } else {
                            "Game-days since visit"
                        });
                        changed |= ui
                            .add(egui::DragValue::new(&mut order.threshold).range(0.0..=30.0))
                            .changed();
                    }
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.app.workforce.keepers[ki].orders.remove(i);
            changed = true;
        }
        for rule in Rule::ALL {
            if ui.small_button(format!("Add: {}", rule.name())).clicked() {
                self.app.workforce.keepers[ki]
                    .orders
                    .push(StandingOrder::new(rule));
                changed = true;
            }
        }
        if changed {
            self.app.workforce.keepers[ki].blocked_order = None;
            self.app.mark_work_changed();
        }
    }
}

use super::*;
use crate::app::keepers::Work;
use crate::app::staff::{Rule, StandingOrder};

#[cfg(test)]
mod tests;

impl GuiApp {
    pub(super) fn staff_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Selected keeper:");
            for (i, keeper) in self.app.workforce.keepers.iter().enumerate() {
                ui.selectable_value(&mut self.app.workforce.selected, i, &keeper.name);
            }
        });
        let reserved: u64 = self
            .app
            .workforce
            .keepers
            .iter()
            .flat_map(|k| {
                k.queue
                    .iter()
                    .chain(k.current.iter().map(|c| &c.assignment))
            })
            .filter_map(|job| job.reserved.as_ref())
            .map(|r| r.cash)
            .sum();
        let wages: u64 = self.app.workforce.keepers.iter().map(|k| k.wage).sum();
        ui.label(format!("Available cash: ${}; reserved for work: ${reserved} (already deducted). Total wages: ${wages}/game-day.", self.app.wallet));
        ui.collapsing("Hire staff", |ui| {
            ui.label("Candidates refresh every 7 game-days. Transport is included. First-day wages are charged now; recurring wages are charged at midnight, not 24 hours after hire. Unpaid wages become arrears.");
            ui.label("Future utilisation depends on assigned work and this keeper's own inspections; hiring alone does not discover work.");
            for c in self.app.staff_candidates() {
                ui.push_id(c.id, |ui| ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}: {}; first day ${}, then ${}/game-day",
                        c.name, c.skill.name(), c.skill.wage(), c.skill.wage()));
                    if ui.add_enabled(self.app.wallet >= c.skill.wage(), egui::Button::new("Hire")).clicked() {
                        self.app.hire_keeper(c.id);
                    }
                }));
            }
        });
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
        let current = if let Some(current) = &k.current {
            self.app.work_label(&current.assignment)
        } else if k.journey.is_some() {
            "Travelling (including overnight)".into()
        } else {
            "No active job".into()
        };
        ui.label(format!("Current: {current}. {} queued.", k.queue.len()));
        if k.available == 0 {
            ui.label("Utilisation: not yet measured.");
        } else {
            ui.label(format!(
                "Utilisation: {:.0}% over {:.1} accumulated eligible game-hours; {:.1} hours working/travelling. Lifetime counters include daylight and overnight driving, not idle nights. No future demand forecast.",
                k.utilisation() * 100.0,
                k.available as f32 * 24.0 / TICKS_PER_DAY as f32,
                k.worked as f32 * 24.0 / TICKS_PER_DAY as f32,
            ));
        }
        ui.collapsing("Selected keeper's queue", |ui| {
            if k.queue.is_empty() {
                ui.label("Nothing queued");
            }
            for (i, job) in k.queue.iter().enumerate() {
                ui.label(format!(
                    "{}. {} [{}]",
                    i + 1,
                    self.app.work_label(job),
                    if job.automatic {
                        "standing order"
                    } else {
                        "manual"
                    }
                ));
            }
        });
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
        ui.label("Lower priority numbers run first; ties use the displayed list order. The first matching colony uses this keeper's record order. At most one action each morning; a blocked match prevents lower rules. Manual jobs precede unstarted automatic jobs; any current work, travel or queue at dawn skips that morning.");
        ui.label("Harvest budgets limit jars at their shop cost; unpacked honey stays in bulk.");
        ui.label("Automatic harvest excludes the first box and uses frames recorded with at least 80% capped cells at this keeper's inspection, not their current contents.");
        ui.label("Super orders respond to recorded storage space, not brood congestion. Inspect brood frames and, if fitted, the excluder when laying space is low; use the recorded-space diagnosis.");
        ui.label("Storage space includes unused foundation: bees still need to draw it. A new empty super prevents another shortage-based order after the next inspection.");
        if let Some(blocked) = &self.app.workforce.keepers[ki].blocked_order {
            ui.label(format!(
                "Blocked: {}. {} attempts; last {:.1} game-days ago. Retried each morning while idle.",
                blocked.reason,
                blocked.attempts,
                self.app.clock.tick.saturating_sub(blocked.last_tick) as f32 / TICKS_PER_DAY as f32
            ));
        }
        ui.separator();
        ui.strong(format!(
            "Editing {} — stationed at {}",
            self.app.workforce.keepers[ki].name,
            self.app.apiary_name(station)
        ));
        let mut remove = None;
        let mut move_order = None;
        let mut changed = false;
        let order_count = self.app.workforce.keepers[ki].orders.len();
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
                    if ui
                        .add_enabled(i > 0, egui::Button::new("Earlier in ties"))
                        .clicked()
                    {
                        move_order = Some((i, i - 1));
                    }
                    if ui
                        .add_enabled(i + 1 < order_count, egui::Button::new("Later in ties"))
                        .clicked()
                    {
                        move_order = Some((i, i + 1));
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.app.workforce.keepers[ki].orders.remove(i);
            changed = true;
        } else if let Some((from, to)) = move_order {
            self.app.workforce.keepers[ki].orders.swap(from, to);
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
        ui.separator();
        ui.strong("Next morning evaluation");
        let dawn = self.app.clock.next_sunrise();
        ui.label(format!("Next check: {}. This is a conditional preview using current resources and this keeper's records aged to that morning, not a completion promise. Wages, other work and new inspections may change it.", self.app.when(dawn)));
        let evaluation = self.app.standing_order_evaluation(ki, dawn);
        if evaluation.busy {
            ui.label("Busy now. If still busy at dawn, the entire check is skipped; finishing later does not trigger another check that day. Candidate below applies only if idle.");
        }
        if let Some(job) = &evaluation.candidate {
            ui.label(format!("Candidate if idle: {}", self.app.work_label(job)));
            if let Some(why) = &evaluation.blocked {
                ui.label(format!(
                    "Blocked with current resources: {why}. No lower-rule fallback."
                ));
            } else {
                ui.label("Known queue prerequisites met now; on-site conditions and payment are checked again when performed.");
            }
            Self::readiness_ui(ui, &self.app.work_readiness(job));
        } else {
            ui.label("No candidate from this keeper's records.");
        }
        if evaluation.rules.is_empty() {
            ui.label("No standing orders. Add a rule above and manually inspect colonies to build this keeper's records.");
        }
        for (rank, result) in evaluation.rules.iter().enumerate() {
            let order = &self.app.workforce.keepers[ki].orders[result.index];
            ui.label(format!(
                "{}. {} (priority {}, list position {})",
                rank + 1,
                order.rule.name(),
                order.priority,
                result.index + 1
            ));
            for reason in &result.explanation {
                ui.label(reason);
            }
        }
    }
}

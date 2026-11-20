use super::*;
use crate::app::keepers::{FollowCondition, Payment, Work};
use crate::sim::Concern;

impl GuiApp {
    pub(super) fn keeper_markers(&self, ui: &egui::Ui, view: &hex::HexView) {
        let keepers = &self.app.workforce.keepers;
        let selected = self.app.workforce.selected;
        let mut groups: Vec<(egui::Pos2, Vec<(usize, f32)>)> = Vec::new();
        // Put the selected keeper first so a crowded yard keeps their progress visible.
        for i in std::iter::once(selected).chain((0..keepers.len()).filter(|&i| i != selected)) {
            let Some(k) = keepers.get(i) else { continue };
            let (at, progress) = if let Some(d) = &k.journey {
                let from = sim_hex::center(d.from.0, d.from.1);
                let to = sim_hex::center(d.to.0, d.to.1);
                let progress = 1.0 - d.remaining as f32 / d.total.max(1) as f32;
                (
                    vec2(
                        from.x + (to.x - from.x) * progress,
                        from.y + (to.y - from.y) * progress,
                    ),
                    progress,
                )
            } else {
                let at = sim_hex::center(k.at.0, k.at.1);
                let progress = k
                    .current
                    .as_ref()
                    .map_or(0.0, |c| 1.0 - c.remaining as f32 / c.total.max(1) as f32);
                (vec2(at.x, at.y), progress)
            };
            let p = view.to_screen(at);
            if !ui.clip_rect().contains(p) {
                continue;
            }
            if let Some((_, members)) = groups
                .iter_mut()
                .find(|(at, _)| (at.x - p.x).abs() < 140.0 && (at.y - p.y).abs() < 40.0)
            {
                members.push((i, progress));
            } else {
                groups.push((p, vec![(i, progress)]));
            }
        }
        for (at, members) in groups {
            let (i, progress) = members[0];
            let k = &keepers[i];
            let color = if k.busy() {
                Color32::LIGHT_BLUE
            } else {
                Color32::YELLOW
            };
            let extra = if members.len() > 1 {
                format!(" (+{} nearby)", members.len() - 1)
            } else {
                String::new()
            };
            let galley = ui.painter().layout_no_wrap(
                format!(
                    "{}: {} [{}]{extra}",
                    k.name,
                    if k.busy() { "working" } else { "IDLE" },
                    k.queue.len()
                ),
                egui::FontId::proportional(11.0),
                color,
            );
            let clip = ui.clip_rect();
            let left = (at.x - galley.size().x * 0.5)
                .max(clip.left())
                .min((clip.right() - galley.size().x).max(clip.left()));
            let top = (at.y - 25.0 - galley.size().y).max(clip.top());
            let bounds = egui::Rect::from_min_size(egui::pos2(left, top), galley.size());
            ui.painter().galley(bounds.min, galley, color);
            let p = bounds.center_bottom();
            ui.painter().line_segment(
                [p - vec2(16.0, 0.0), p + vec2(16.0, 0.0)],
                egui::Stroke::new(3.0, Color32::DARK_GRAY),
            );
            ui.painter().line_segment(
                [p - vec2(16.0, 0.0), p + vec2(-16.0 + 32.0 * progress, 0.0)],
                egui::Stroke::new(3.0, color),
            );
            ui.interact(
                bounds,
                ui.id().with(("keeper-marker", i)),
                egui::Sense::hover(),
            )
            .on_hover_ui(|ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for (i, _) in &members {
                            let k = &keepers[*i];
                            ui.label(format!(
                                "{}: {}; {} queued",
                                k.name,
                                if k.busy() { "working" } else { "idle" },
                                k.queue.len()
                            ));
                        }
                    });
                ui.label("J: manage keepers and jobs");
            });
        }
    }

    pub(super) fn keepers_window(&mut self, ctx: &egui::Context) {
        if !self.keepers_open {
            return;
        }
        let mut open = true;
        let mut edit = None;
        let mut cancel = None;
        let mut follow = None;
        let mut batch = None;
        let mut condition_edit = None;
        layout::long_window(ctx, "Keepers and jobs", 590.0)
            .open(&mut open)
            .vscroll(false)
            .show(ctx, |ui| {
                let keeper = &self.app.workforce.keepers[self.app.workforce.selected];
                let working = if let Some(current) = &keeper.current {
                    self.app.work_label(&current.assignment)
                } else if keeper.journey.is_some() {
                    "Travelling".into()
                } else {
                    format!("{} queued", keeper.queue.len())
                };
                let summary = format!("{}: {working}", keeper.name);
                ui.add(egui::Label::new(&summary).truncate()).on_hover_text(summary);
                if let Some(notice) = self.app.workforce.notices.back() {
                    let text = format!("Latest: {}", notice.message);
                    let tint = if notice.failed { Color32::LIGHT_RED } else { Color32::LIGHT_GREEN };
                    ui.add(egui::Label::new(RichText::new(&text).color(colors::readable(ui, tint))).truncate())
                        .on_hover_text(text);
                } else {
                    ui.label("Latest: no completed jobs yet");
                }
                ui.separator();
                egui::ScrollArea::vertical().id_salt("keeper_body").auto_shrink(false).show(ui, |ui| {
                ui.label("Travel can continue overnight. On-site work pauses at dusk.");
                ui.horizontal_wrapped(|ui| {
                    ui.label("New jobs:");
                    ui.selectable_value(&mut self.app.workforce.payment, Payment::UpFront, "Pay up front");
                    ui.selectable_value(&mut self.app.workforce.payment, Payment::OnCompletion, "Pay when performed");
                });
                ui.label(RichText::new("Prepayment reserves cash and supplies. Unused reservations are refunded if cancelled or unsuccessful.").weak());
                if ui.checkbox(&mut self.app.workforce.pause_on_alert, "Pause on new failures or new/worsening inspection concerns")
                    .on_hover_text("Unchanged concerns and identical blocked-order retries stay in the results without pausing again. A new concern, recurrence after recovery, or more than halved food-days/space interrupts again.")
                    .changed() && self.app.workforce.pause_on_alert
                {
                    self.app.workforce.inspection_alerts.clear();
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Inspect this yard").clicked() { batch = Some(false); }
                    if ui.button("Feed LowStores here").clicked() { batch = Some(true); }
                    if ui.button("Repeat last action").clicked() { self.app.repeat_work(); }
                    if ui.add_enabled(!self.app.current_apiary().hives.is_empty(), egui::Button::new("Harvest selected hive's supers")).clicked() {
                        let n = self.app.current_hive().frames.len();
                        self.plan_harvest((FRAMES_PER_BOX..n).collect());
                    }
                });
                ui.collapsing("Instruments and records", |ui| self.records_ui(ui));
                ui.collapsing("Queen breeding", |ui| self.breeding_ui(ui));
                ui.collapsing("Staff and standing orders", |ui| self.staff_ui(ui));
                ui.collapsing("Contracts and milestones", |ui| self.business_ui(ui));
                for ki in 0..self.app.workforce.keepers.len() {
                    ui.separator();
                    let k = &self.app.workforce.keepers[ki];
                    let name = k.name.clone();
                    let utilisation = k.utilisation() * 100.0;
                    let idle = !k.busy();
                    let idle_hours = self.app.clock.tick.saturating_sub(k.idle_since) as f32 * 24.0 / TICKS_PER_DAY as f32;
                    let current = k.current.clone();
                    let journey = k.journey.clone();
                    let queue = k.queue.clone();
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.app.workforce.selected, ki, name);
                        ui.label(format!("{utilisation:.0}% utilisation"));
                        if idle { ui.colored_label(colors::readable(ui, Color32::YELLOW), format!("Idle {idle_hours:.1}h")); }
                    });
                    if let Some(d) = journey {
                        ui.label(format!("Driving from {:?} to {:?} (continues if queued work is removed)", d.from, d.to));
                        ui.add(egui::ProgressBar::new(1.0 - d.remaining as f32 / d.total.max(1) as f32));
                    } else {
                        ui.label(format!("At {:?}", self.app.workforce.keepers[ki].at));
                    }
                    if let Some(c) = current {
                        ui.label(self.app.work_label(&c.assignment));
                        ui.add(egui::ProgressBar::new(1.0 - c.remaining as f32 / c.total.max(1) as f32));
                        if !self.app.clock.is_day() { ui.label("Waiting for daylight"); }
                        if ui.small_button("Cancel current work").clicked() { cancel = Some(ki); }
                    }
                    for (i, j) in queue.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{}. {} [{}]", i + 1, self.app.work_label(j),
                                if j.reserved.is_some() { "prepaid" } else { "pay later" }));
                            if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                                edit = Some((ki, i, Some(i - 1)));
                            }
                            if ui.add_enabled(i + 1 < queue.len(), egui::Button::new("Down")).clicked() {
                                edit = Some((ki, i, Some(i + 1)));
                            }
                            if ui.small_button("Remove").clicked() { edit = Some((ki, i, None)); }
                            if j.work.can_follow_inspection() || matches!(j.work, Work::InspectThen { .. }) {
                                ui.menu_button("Condition", |ui| {
                                    for condition in [FollowCondition::LowStores, FollowCondition::Crowded, FollowCondition::StorageFull, FollowCondition::Queenless, FollowCondition::PollenShort] {
                                        if ui.button(format!("Inspect first; if {}", condition.label())).clicked() {
                                            condition_edit = Some((ki, i, Some(condition)));
                                            ui.close();
                                        }
                                    }
                                    if matches!(j.work, Work::InspectThen { .. }) && ui.button("Remove inspection condition").clicked() {
                                        condition_edit = Some((ki, i, None));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    }
                    egui::CollapsingHeader::new("Itinerary and estimated arrival times")
                        .id_salt(("keeper-itinerary", &self.app.workforce.keepers[ki].name))
                        .show(ui, |ui| {
                        for (label, tick) in self.app.work_eta(ki) {
                            ui.label(format!("{label}: {}", self.app.when(tick)));
                        }
                    });
                }
                ui.separator();
                ui.heading("Job results");
                for (i, n) in self.app.workforce.notices.iter().enumerate().rev() {
                    ui.horizontal_wrapped(|ui| {
                        let color = if n.failed { Color32::LIGHT_RED } else { Color32::LIGHT_GREEN };
                        ui.colored_label(colors::readable(ui, color), &n.message);
                        if n.repeats > 0 {
                            ui.label(format!("{} attempts; last {}", n.repeats + 1, self.app.when(n.last_tick.unwrap_or(n.tick))));
                        }
                        if let Some(j) = &n.follow_up
                            && ui.small_button(format!("Queue {}", j.work.name())).clicked()
                        { follow = Some((i, n.keeper, j.clone())); }
                    });
                }
                });
            });
        self.keepers_open = open;
        if let Some((ki, i, condition)) = condition_edit {
            self.app.condition_queued_work(ki, i, condition);
        }
        if let Some((ki, i, to)) = edit {
            self.app.edit_work_queue(ki, i, to);
        }
        if let Some(ki) = cancel {
            self.app.cancel_work(ki);
        }
        if let Some((index, ki, job)) = follow {
            let old = self.app.workforce.selected;
            self.app.workforce.selected = ki;
            match self.app.enqueue(job) {
                Ok(()) => {
                    self.app.workforce.notices[index].follow_up = None;
                }
                Err(why) => self.app.set_toast(why),
            }
            self.app.workforce.selected = old;
        }
        if let Some(feed) = batch {
            let ai = self.app.sel_apiary;
            let targets: Vec<_> = self.app.apiaries[ai]
                .hives
                .iter()
                .enumerate()
                .filter(|(_, h)| {
                    !feed
                        || h.obs
                            .concerns(
                                self.app.clock.tick,
                                h.counts.food() as f32,
                                h.population() as f32,
                            )
                            .contains(&Concern::LowStores)
                })
                .map(|(hi, _)| hi)
                .collect();
            for hi in targets {
                self.app
                    .queue_work(ai, hi, if feed { Work::Feed } else { Work::Inspect });
            }
        }
    }
}

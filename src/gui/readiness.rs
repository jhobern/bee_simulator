use super::*;
use crate::app::keepers::{Assignment, Payment, Readiness, Work};

impl GuiApp {
    pub(super) fn plan_work(&mut self, ai: usize, hi: usize, work: Work) {
        let target = if matches!(
            work,
            Work::Pack | Work::Install(crate::app::records::Instrument::Gateway)
        ) {
            Ok(0)
        } else {
            self.app.work_target(ai, hi)
        };
        match target {
            Ok(hive) => {
                self.pending_work = Some(Assignment {
                    apiary: ai,
                    hive,
                    work,
                    reserved: None,
                    automatic: false,
                })
            }
            Err(why) => self.app.set_toast(why),
        }
    }
}

#[cfg(test)]
pub(super) fn click_plan(gui: &mut GuiApp, label: &str) {
    click_plan_at(gui, label, vec2(1200.0, 1600.0));
}

#[cfg(test)]
fn click_plan_at(gui: &mut GuiApp, label: &str, size: egui::Vec2) {
    fn find(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                Some(t.pos + t.galley.rect.size() * 0.5)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
            _ => None,
        }
    }
    let screen = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|s| s.animation_time = 0.0);
    let _ = ctx.run_ui(screen(), |ui| gui.work_readiness_window(ui.ctx()));
    let out = ctx.run_ui(screen(), |ui| gui.work_readiness_window(ui.ctx()));
    let pos = out
        .shapes
        .iter()
        .find_map(|s| find(&s.shape, label).filter(|p| s.clip_rect.contains(*p)))
        .expect("plan button");
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(pos));
    let mut input = screen();
    input.events = vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ];
    let _ = ctx.run_ui(input, |ui| gui.work_readiness_window(ui.ctx()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::N_TIERS;

    fn gui() -> GuiApp {
        GuiApp::with_app(App::with_seed_map(
            7,
            crate::sim::MapKind::Procedural { w: 32, h: 32 },
        ))
    }

    #[test]
    fn upgrade_preview_requires_confirmation_and_keeps_original_target() {
        let mut gui = gui();
        gui.app.current_apiary_mut().stores.boxes = [0; N_TIERS];
        gui.app.current_apiary_mut().stores.lids = [0; N_TIERS];
        gui.app.current_apiary_mut().stores.floors = [0; N_TIERS];
        gui.queue_selected(Work::Upgrade);
        let target = gui.pending_work.as_ref().unwrap().hive;
        assert!(gui.app.workforce.keepers[0].queue.is_empty());
        let other = gui.app.current_hive().clone();
        gui.app.current_apiary_mut().hives.push(other);
        gui.app.sel_hive = 1;
        click_plan(&mut gui, "Queue work");
        assert!(
            gui.pending_work.is_some(),
            "normal queue button must be disabled"
        );
        assert!(gui.app.workforce.keepers[0].queue.is_empty());
        click_plan(&mut gui, "Queue for later - supplies required");
        assert!(gui.pending_work.is_none());
        assert_eq!(gui.app.workforce.keepers[0].queue[0].hive, target);
        assert_eq!(gui.app.sel_hive, 1);
    }

    #[test]
    fn add_box_preview_exposes_pay_when_performed_without_bypassing_reservation() {
        let mut gui = gui();
        gui.app.current_apiary_mut().stores.boxes = [0; N_TIERS];
        gui.queue_selected(Work::AddBox {
            deep: true,
            tier: 0,
        });
        click_plan(&mut gui, "Queue work");
        assert!(gui.app.workforce.keepers[0].queue.is_empty());
        click_plan(&mut gui, "Pay when performed");
        assert_eq!(gui.app.workforce.payment, Payment::OnCompletion);
        click_plan(&mut gui, "Queue for later - supplies required");
        assert_eq!(gui.app.workforce.keepers[0].queue.len(), 1);
        assert!(gui.app.workforce.keepers[0].queue[0].reserved.is_none());
    }

    #[test]
    fn cancel_is_visible_with_long_stock_list_in_small_window() {
        let mut gui = gui();
        let stores = &mut gui.app.current_apiary_mut().stores;
        stores.boxes = [u16::MAX; N_TIERS];
        stores.half_boxes = [u16::MAX; N_TIERS];
        stores.lids = [u16::MAX; N_TIERS];
        stores.floors = [u16::MAX; N_TIERS];
        gui.queue_selected(Work::Upgrade);
        let before = gui.app.encode_save().unwrap();
        click_plan_at(&mut gui, "Cancel", vec2(360.0, 360.0));
        assert!(gui.pending_work.is_none());
        assert!(gui.app.workforce.keepers[0].queue.is_empty());
        assert_eq!(gui.app.encode_save().unwrap(), before);
    }
}

impl GuiApp {
    pub(super) fn readiness_ui(ui: &mut egui::Ui, r: &Readiness) {
        ui.strong(&r.target);
        for line in &r.changes {
            ui.label(line);
        }
        ui.label(format!(
            "Unreserved stock at target yard: {}",
            if r.stock.is_empty() {
                "none".into()
            } else {
                r.stock.join(", ")
            }
        ));
        ui.label(format!(
            "Reserved for this job: {}",
            if r.reserved.is_empty() {
                "none".into()
            } else {
                r.reserved.join(", ")
            }
        ));
        for line in r.blocked.iter().chain(&r.missing) {
            ui.colored_label(colors::readable(ui, Color32::YELLOW), line);
        }
        for line in &r.inspection_required {
            ui.label(format!("Inspection required: {line}"));
        }
        ui.label("Rechecked at work start and completion. Missing supplies at start fail the job without the full on-site duration; later changes can still cause failure. No automatic purchase or waiting for stock.");
    }

    pub(super) fn work_readiness_window(&mut self, ctx: &egui::Context) {
        let Some(job) = self.pending_work.take() else {
            return;
        };
        let mut open = true;
        let mut queue = None;
        let mut cancel = false;
        layout::window(ctx, "Planned work and supplies", 540.0)
            .open(&mut open)
            .vscroll(false)
            .show(ctx, |ui| {
                cancel = ui.button("Cancel").clicked();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 130.0).max(80.0))
                    .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.app.workforce.payment, Payment::UpFront, "Pay up front");
                    ui.selectable_value(&mut self.app.workforce.payment, Payment::OnCompletion, "Pay when performed");
                });
                let r = self.app.work_readiness(&job);
                Self::readiness_ui(ui, &r);
                if !r.ready() && !r.can_queue_later && r.blocked.is_empty() {
                    ui.label("Up-front reservation needs supplies now. Choose Pay when performed to plan future fulfilment; this reserves nothing.");
                }
                if self.app.workforce.payment == Payment::UpFront {
                    ui.label("Only available supplies selected by this job are reserved on queueing. Missing goods are never reserved.");
                } else {
                    ui.label("Nothing reserved: cash and supplies must still be available when performed.");
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(r.ready(), egui::Button::new("Queue work")).clicked() {
                        queue = Some(false);
                    }
                    if r.can_queue_later && ui.button("Queue for later - supplies required").clicked() {
                        queue = Some(true);
                    }
                });
                });
            });
        if let Some(later) = queue {
            let result = if later {
                self.app.enqueue_for_later(job.clone())
            } else {
                self.app.enqueue(job.clone())
            };
            match result {
                Ok(()) => self.app.set_toast("Queued for the selected keeper"),
                Err(why) => {
                    self.app.set_toast(why);
                    self.pending_work = Some(job);
                }
            }
        } else if open && !cancel {
            self.pending_work = Some(job);
        }
    }
}

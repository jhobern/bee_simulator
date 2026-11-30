use super::*;
use crate::app::keepers::{Assignment, Work};

impl GuiApp {
    pub(super) fn plan_harvest(&mut self, frames: Vec<usize>) {
        match self.app.work_target(self.app.sel_apiary, self.app.sel_hive) {
            Ok(hive) => {
                self.harvest = Some(Assignment {
                    apiary: self.app.sel_apiary,
                    hive,
                    work: Work::Harvest {
                        frames,
                        max_jars: None,
                    },
                    reserved: None,
                    automatic: false,
                });
            }
            Err(why) => self.app.set_toast(why),
        }
    }

    pub(super) fn harvest_window(&mut self, ctx: &egui::Context) {
        let Some(mut job) = self.harvest.take() else {
            return;
        };
        let mut open = true;
        let mut queue = false;
        let mut later = false;
        let mut cancel = false;
        layout::window(ctx, "Harvest output", 480.0)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                let Work::Harvest { frames, max_jars } = &mut job.work else { unreachable!() };
                ui.label(format!("{} selected frames at {}", frames.len(), self.app.apiary_name(job.apiary)));
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(max_jars, None, "Pack available jars");
                    ui.selectable_value(max_jars, Some(0), "Keep in bulk");
                });
                ui.label("Packing can also consume existing bulk honey. Keep bulk for honey contracts.");
                let mut can_queue = true;
                if self.view == GuiView::Operation {
                    ui.label("Open the colony for a live yield preview. The dashboard does not reveal unobserved comb.");
                } else {
                    match self.app.harvest_preview(&job) {
                        Ok(p) => {
                            for line in [
                                format!("Current capped yield on {} frames: {}", p.frames, units::honey_mass(p.harvested as f32)),
                                format!("Uncapped nectar lost: {}; food left in hive: {}",
                                    units::honey_mass(p.nectar_lost as f32), units::honey_mass(p.food_left as f32)),
                                format!("{} unreserved jars available; {} jars packed; {} bulk after",
                                    p.jars_available, p.packed, units::honey_mass(p.bulk_after as f32)),
                                if p.harvested == 0 {
                                    "No capped honey now. The job fails if none is ready when performed.".into()
                                } else {
                                    "Yield excludes uncapped nectar and frames outside this selection.".into()
                                },
                            ] {
                                ui.add(egui::Label::new(&line).truncate()).on_hover_text(line);
                            }
                        }
                        Err(why) => {
                            ui.label(why);
                            can_queue = false;
                        }
                    }
                }
                ui.label("Preview only: bees, reservations and other jobs may change the result before completion. No automatic food reserve is left on the selected frames.");
                ui.collapsing("Drawn space: extraction versus cut comb", |ui| {
                    ui.label(crate::sim::observation::harvest_space_advice());
                });
                let readiness = self.app.work_readiness(&job);
                Self::readiness_ui(ui, &readiness);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    queue = ui.add_enabled(can_queue && readiness.ready(), egui::Button::new("Queue harvest")).clicked();
                    if readiness.can_queue_later {
                        later = ui.button("Queue for later - supplies required").clicked();
                    }
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if queue || later {
            let result = if later {
                self.app.enqueue_for_later(job.clone())
            } else {
                self.app.enqueue(job.clone())
            };
            if let Err(why) = result {
                self.app.set_toast(why);
                self.harvest = Some(job);
            } else {
                self.app.set_toast("Queued for the selected keeper");
            }
        } else if open && !cancel {
            self.harvest = Some(job);
        }
    }
}

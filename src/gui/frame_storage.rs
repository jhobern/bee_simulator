use super::*;
use crate::app::FrameRef;
use crate::sim::interior::Frame;

#[cfg(test)]
mod tests;

fn crop_amount(frame: &Frame) -> f32 {
    frame
        .cells
        .iter()
        .filter(|c| c.is_honey())
        .map(|c| c.amount())
        .sum()
}

fn nectar_amount(frame: &Frame) -> f32 {
    frame
        .cells
        .iter()
        .filter(|c| c.is_nectar())
        .map(|c| c.amount())
        .sum()
}

impl GuiApp {
    pub(super) fn frame_storage_panel(
        &mut self,
        ui: &mut egui::Ui,
        event: &mut Option<stack::StackEvent>,
    ) {
        let ai = self.app.sel_apiary;
        ui.strong("Stored frames");
        ui.label("Free, unlimited protected storage at this yard. Food and comb are preserved; brood and queens stay in colonies.");
        ui.label("Drag a hive frame here, or a stored frame onto a hive slot. Moves are keeper jobs. Removed frames leave free foundation.");
        let drop = ui.add_sized(
            vec2(ui.available_width(), 45.0),
            egui::Button::new("Drop a brood-free frame here"),
        );
        if let Some(drag) = drop.dnd_hover_payload::<stack::FrameDrag>() {
            let readiness = self
                .app
                .frame_storage_check(ai, drag.from.hive, drag.from.frame);
            let color = if readiness.is_ok() {
                Color32::GREEN
            } else {
                Color32::RED
            };
            ui.painter().rect_stroke(
                drop.rect,
                2.0,
                egui::Stroke::new(2.0, color),
                egui::StrokeKind::Inside,
            );
            if let Err(why) = readiness {
                drop.clone().on_hover_text(why);
            }
        }
        if let Some(drag) = drop.dnd_release_payload::<stack::FrameDrag>() {
            *event = Some(stack::StackEvent::StoreFrame { src: drag.from });
        }
        if let Some(hive) = self.app.current_apiary().hives.get(self.app.sel_hive) {
            let fi = hive.selected_frame;
            let check = self.app.frame_storage_check(ai, self.app.sel_hive, fi);
            let response = ui.add_enabled(
                check.is_ok(),
                egui::Button::new("Store selected hive frame"),
            );
            if response.clicked() {
                *event = Some(stack::StackEvent::StoreFrame {
                    src: FrameRef {
                        hive: self.app.sel_hive,
                        frame: fi,
                    },
                });
            }
            if let Err(why) = check {
                response.on_disabled_hover_text(why);
            }
        }
        ui.separator();
        let mut extraction = None;
        let mut discard = None;
        for stored in &self.app.current_apiary().stores.frames {
            let busy = self.app.stored_frame_busy(ai, stored.id);
            ui.push_id(("stored-frame", stored.id), |ui| {
                let title = format!(
                    "Frame {} - {}{}",
                    stored.id,
                    if stored.frame.rows == crate::sim::interior::FRAME_ROWS {
                        "deep"
                    } else {
                        "shallow"
                    },
                    if busy { " (queued)" } else { "" },
                );
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 62.0), egui::Sense::hover());
                    let response = ui.interact(
                        rect,
                        egui::Id::new(("stored-frame-drag", ai, stored.id)),
                        if busy {
                            egui::Sense::hover()
                        } else {
                            egui::Sense::drag()
                        },
                    );
                    stack::draw_stored_frame_strip(ui.painter(), rect.shrink(2.0), &stored.frame);
                    if !busy {
                        response.dnd_set_drag_payload(stack::StoredFrameDrag {
                            apiary: ai,
                            id: stored.id,
                            rows: stored.frame.rows,
                        });
                    }
                    if let Some(drag) = response.dnd_hover_payload::<stack::FrameDrag>() {
                        let check = self
                            .app
                            .frame_storage_check(ai, drag.from.hive, drag.from.frame)
                            .and_then(|()| {
                                if drag.rows == stored.frame.rows && !busy {
                                    Ok(())
                                } else {
                                    Err("Frame is queued or has a different depth".into())
                                }
                            });
                        ui.painter().rect_stroke(
                            rect,
                            0.0,
                            egui::Stroke::new(
                                2.0,
                                if check.is_ok() {
                                    Color32::GREEN
                                } else {
                                    Color32::RED
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if let Err(why) = check {
                            response.clone().on_hover_text(why);
                        }
                    }
                    if let Some(drag) = response.dnd_release_payload::<stack::FrameDrag>() {
                        *event = Some(stack::StackEvent::RestoreFrame {
                            apiary: ai,
                            stored: stored.id,
                            dst: drag.from,
                        });
                    }

                    ui.vertical(|ui| {
                        ui.label(title);
                        ui.label(format!(
                            "Honey: {}",
                            units::honey_mass(crop_amount(&stored.frame))
                        ));
                        ui.label(format!("Stored {}", self.app.when(stored.stored_at)));
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let selected = self.app.current_apiary().hives.get(self.app.sel_hive);
                    let can_return = selected.is_some_and(|hive| {
                        hive.frames[hive.selected_frame].rows == stored.frame.rows
                            && self
                                .app
                                .frame_storage_check(ai, self.app.sel_hive, hive.selected_frame)
                                .is_ok()
                    });
                    if ui
                        .add_enabled(
                            !busy && can_return,
                            egui::Button::new("Return / swap selected"),
                        )
                        .clicked()
                    {
                        *event = Some(stack::StackEvent::RestoreFrame {
                            apiary: ai,
                            stored: stored.id,
                            dst: FrameRef {
                                hive: self.app.sel_hive,
                                frame: self.app.current_hive().selected_frame,
                            },
                        });
                    }
                    if ui
                        .add_enabled(
                            !busy
                                && self.app.current_apiary().stores.extractor
                                && crop_amount(&stored.frame) >= 0.5,
                            egui::Button::new("Extract to bulk"),
                        )
                        .clicked()
                    {
                        extraction = Some((ai, stored.id));
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Discard frame"))
                        .on_disabled_hover_text("Finish or cancel the keeper's job first.")
                        .clicked()
                    {
                        discard = Some((ai, stored.id));
                    }
                });
                ui.separator();
            });
        }
        if self.app.current_apiary().stores.frames.is_empty() {
            ui.label("No stored frames yet.");
        }
        if !self.app.current_apiary().stores.extractor {
            ui.label("Buy an extractor at this yard to extract stored frames.");
        }
        if let Some(extraction) = extraction {
            self.stored_harvest = Some(extraction);
        }
        if let Some(discard) = discard {
            self.stored_discard = Some(discard);
        }
    }

    pub(super) fn stored_discard_window(&mut self, ctx: &egui::Context) {
        let Some((ai, id)) = self.stored_discard else {
            return;
        };
        let mut open = true;
        let mut discard = false;
        let mut cancel = false;
        layout::window(ctx, "Discard stored frame", 460.0)
            .open(&mut open)
            .show(ctx, |ui| {
                let stored = self.app.apiaries.get(ai)
                    .and_then(|a| a.stores.frames.iter().find(|f| f.id == id));
                if let Some(stored) = stored {
                    let frame = &stored.frame;
                    let drawn = frame.cells.iter().filter(|c| !c.is_bare()).count();
                    let syrup = frame.cells.iter().filter(|c| c.is_syrup()).map(|c| c.amount()).sum();
                    let pollen = frame.cells.iter().filter(|c| c.is_pollen_store()).map(|c| c.amount()).sum();
                    ui.label(format!("Frame {id} at {}", self.app.apiary_name(ai)));
                    ui.label(format!("Drawn comb lost: {} cells", units::real_cells(drawn as f32)));
                    ui.label(format!("Honey lost: {}", units::honey_mass(crop_amount(frame))));
                    ui.label(format!("Nectar lost: {}", units::honey_mass(nectar_amount(frame))));
                    ui.label(format!("Syrup lost: {}", units::honey_mass(syrup)));
                    ui.label(format!("Pollen / bee bread lost: {}", units::pollen_mass(pollen)));
                    ui.label("Permanently destroys this frame, its comb and all contents immediately. No keeper job, refund or undo.");
                    let busy = self.app.stored_frame_busy(ai, id);
                    if busy {
                        ui.label("Reserved by a keeper. Finish or cancel its job first.");
                    }
                    discard = ui.add_enabled(!busy, egui::Button::new("Discard permanently")).clicked();
                } else {
                    ui.label("This frame is no longer in storage.");
                }
                cancel = ui.button("Cancel").clicked();
            });
        if discard {
            self.app.discard_stored_frame(ai, id);
        }
        if discard || cancel || !open {
            self.stored_discard = None;
        }
    }

    pub(super) fn stored_harvest_window(&mut self, ctx: &egui::Context) {
        let Some((ai, id)) = self.stored_harvest else {
            return;
        };
        let mut open = true;
        let mut queue = false;
        let mut cancel = false;
        layout::window(ctx, "Extract stored frame", 460.0)
            .open(&mut open)
            .show(ctx, |ui| {
                let stored = self.app.apiaries.get(ai)
                    .and_then(|a| a.stores.frames.iter().find(|f| f.id == id));
                if let Some(stored) = stored {
                    ui.label(format!("Frame {id} at {}", self.app.apiary_name(ai)));
                    ui.label(format!("Honey to bulk: {}", units::honey_mass(crop_amount(&stored.frame))));
                    ui.label(format!("Uncapped nectar discarded: {}", units::honey_mass(nectar_amount(&stored.frame))));
                    ui.label("Drawn comb, pollen and syrup stay on the stored frame. No jars are packed; use Pack bulk honey later.");
                    ui.label("Stored food is not available to colonies until its frame is returned. This job does not remove food from a hive.");
                    queue = ui.add_enabled(!self.app.stored_frame_busy(ai, id), egui::Button::new("Queue extraction")).clicked();
                } else {
                    ui.label("This frame is no longer in storage.");
                }
                cancel = ui.button("Cancel").clicked();
            });
        if queue {
            self.app.queue_extract_stored(ai, id);
        }
        if queue || cancel || !open {
            self.stored_harvest = None;
        }
    }

    pub(super) fn draw_stored_frame_drag(&self, ui: &egui::Ui) {
        let Some(drag) = egui::DragAndDrop::payload::<stack::StoredFrameDrag>(ui.ctx()) else {
            return;
        };
        let Some(pos) = ui.ctx().pointer_interact_pos() else {
            return;
        };
        let Some(stored) = self
            .app
            .apiaries
            .get(drag.apiary)
            .and_then(|a| a.stores.frames.iter().find(|f| f.id == drag.id))
        else {
            return;
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("dragged-stored-frame"),
        ));
        let rect = egui::Rect::from_center_size(pos, vec2(18.0, 62.0));
        painter.rect_filled(rect.expand(2.0), 2.0, Color32::from_black_alpha(120));
        stack::draw_stored_frame_strip(&painter, rect, &stored.frame);
    }
}

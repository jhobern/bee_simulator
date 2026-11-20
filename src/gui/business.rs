use super::*;
use crate::app::business::{ContractKind, ContractState, Milestone};

impl GuiApp {
    pub(super) fn business_ui(&mut self, ui: &mut egui::Ui) {
        self.app.refresh_contracts();
        let rep = self.app.business.reputation;
        ui.label(format!(
            "Reputation: {rep}; retail premium: {:.0}%",
            rep.min(100) as f32 * 0.2
        ));
        ui.label("Experienced staff unlock at 5 reputation, experts at 20. New contract offers every 4 days.");
        ui.label("Selling varietal jars unlocks remote leatherwood contracts. No new restrictions on apiary placement.");
        let mut accept = None;
        let mut deliver = None;
        let mut goto = None;
        for c in self.app.business.contracts.iter().rev() {
            if matches!(c.state, ContractState::Expired) {
                continue;
            }
            ui.push_id(c.id, |ui| {
                ui.group(|ui| {
                    ui.label(c.description());
                    ui.label(format!(
                        "{:?}; due {}; ${} and +{} reputation",
                        c.state,
                        self.app.when(c.deadline),
                        c.reward,
                        c.reputation
                    ));
                    let mut can_deliver = false;
                    if let ContractKind::Honey { variety, units: required } = c.kind {
                        let available = self.app.deliverable_honey(variety);
                        can_deliver = available >= u64::from(required)
                            && self.app.clock.tick < c.deadline;
                        ui.label(format!(
                            "{} bulk: {} / {} available across all yards",
                            variety.name(),
                            units::honey_mass(available as f32),
                            units::honey_mass(required as f32),
                        ));
                        ui.label(format!(
                            "{:.1} game-days remaining. Packed jars and reserved honey do not count.",
                            c.deadline.saturating_sub(self.app.clock.tick) as f32 / TICKS_PER_DAY as f32,
                        ));
                        if !can_deliver {
                            ui.label("Not enough matching unreserved bulk, or the deadline has passed.");
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if c.state == ContractState::Offered && ui.button("Accept").clicked() {
                            accept = Some(c.id);
                        }
                        if c.state == ContractState::Active
                            && matches!(c.kind, ContractKind::Honey { .. })
                            && ui.add_enabled(can_deliver, egui::Button::new("Deliver from bulk stores")).clicked()
                        {
                            deliver = Some(c.id);
                        }
                        if let ContractKind::Pollination { at, .. } = c.kind
                            && ui.button("Show orchard").clicked()
                        {
                            goto = Some(at);
                        }
                    });
                });
            });
        }
        if let Some(id) = accept {
            self.app.accept_contract(id);
        }
        if let Some(id) = deliver {
            self.app.deliver_contract(id);
        }
        if let Some(at) = goto {
            self.app.cursor = at;
            self.cam = cam_on(at.0, at.1);
            self.view = GuiView::Overworld;
        }
        ui.separator();
        for m in Milestone::ALL {
            ui.label(format!(
                "{} {}",
                if self.app.business.milestones.contains(&m) {
                    "Done:"
                } else {
                    "Goal:"
                },
                m.name()
            ));
        }
    }
}

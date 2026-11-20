use super::*;
use crate::app::breeding::*;
use crate::app::keepers::Work;

impl GuiApp {
    pub(super) fn breeding_ui(&mut self, ui: &mut egui::Ui) {
        if !self.app.workforce.breeding.unlocked {
            ui.label("Requires record keeping. Rear daughters from a chosen breeder, then mate with the local drone pool.");
            if ui
                .add_enabled(
                    self.app.workforce.record_keeping,
                    egui::Button::new(format!("Buy queen rearing (${QUEEN_REARING_COST})")),
                )
                .clicked()
            {
                self.app.buy_queen_rearing();
            }
            return;
        }
        let ai = self.app.sel_apiary;
        let hi = self.app.sel_hive;
        ui.label(format!("Nursery at {}", self.app.apiary_name(ai)));
        ui.label(format!("${REARING_BATCH_COST}/batch of {REARING_BATCH_SIZE}; 4 hours of keeper work, then {REARING_DAYS} days rearing + {MATING_DAYS} days to mating age. Keeper is free during development."));
        ui.label(format!("Mating waits for dry daylight, 12 C or warmer, in spring/summer. Each flight has a {MATING_LOSS_PERCENT}% loss chance; losses are not refunded."));
        ui.label("One active batch per breeder. The nursery and its queens stay at this yard if the breeder moves or dies after grafting. Nursery support is included in the batch fee; mated queens remain available until used or sold.");
        if let Some(hive) = self.app.apiaries[ai].hives.get(hi) {
            let mother = hive.queen.id;
            ui.label(format!(
                "Breeder: hive {}, line {} (generation {})",
                hi + 1,
                hive.queen.line_tag(),
                hive.queen.generation
            ));
            ui.label(drone_pool_label(&hive.drones));
            if ui
                .button(format!(
                    "Queue batch from selected breeder (${REARING_BATCH_COST})"
                ))
                .clicked()
            {
                self.app.queue_work(ai, hi, Work::RearQueens { mother });
            }
        }
        for batch in &self.app.workforce.breeding.batches {
            let now = self.app.clock.tick;
            let stage = if now < batch.emerges() {
                format!(
                    "rearing; virgins in {:.1} days",
                    (batch.emerges() - now) as f32 / TICKS_PER_DAY as f32
                )
            } else if now < batch.ready() {
                format!(
                    "virgin queens; mating age in {:.1} days",
                    (batch.ready() - now) as f32 / TICKS_PER_DAY as f32
                )
            } else {
                "virgin queens waiting for mating weather/season".into()
            };
            ui.label(format!(
                "{}: line {} - {stage}",
                self.app.apiary_name(batch.apiary),
                batch.mother.line_tag()
            ));
        }
        let queens: Vec<_> = self
            .app
            .workforce
            .breeding
            .queens
            .iter()
            .filter(|q| q.apiary == ai)
            .map(|q| q.queen)
            .collect();
        ui.label(format!(
            "{} available mated queens here (prepaid jobs reserve theirs)",
            queens.len()
        ));
        for queen in queens {
            ui.push_id(queen.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "Queen {:06X}, line {}, generation {}",
                        queen.id & 0xFFFFFF,
                        queen.line_tag(),
                        queen.generation
                    ));
                    if ui
                        .add_enabled(
                            self.app.apiaries[ai].hives.get(hi).is_some(),
                            egui::Button::new("Introduce to selected hive"),
                        )
                        .clicked()
                    {
                        self.app
                            .queue_work(ai, hi, Work::RequeenReared { queen: queen.id });
                    }
                    if ui.button(format!("Sell (${REARED_QUEEN_PRICE})")).clicked() {
                        self.app
                            .queue_work(ai, hi, Work::SellRearedQueen { queen: queen.id });
                    }
                });
            });
        }
    }
}

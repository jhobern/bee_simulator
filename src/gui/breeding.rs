use super::*;
use crate::app::breeding::*;
use crate::app::keepers::Work;
use crate::app::records::{RECORD_KEEPING_COST, recorded_queen_grades};

fn date(tick: u64) -> String {
    use crate::sim::time::{Clock, DAYS_PER_YEAR};
    let clock = Clock { tick };
    let (hour, minute) = clock.hhmm();
    format!(
        "Y{} {} day {} {:02}:{:02}",
        clock.total_days() / DAYS_PER_YEAR + 1,
        clock.month().short(),
        clock.day_of_month() + 1,
        hour,
        minute,
    )
}

fn timing_ui(ui: &mut egui::Ui, timing: BatchTiming, estimated: bool) {
    ui.label(format!(
        "{} graft {}; emergence {}; mating age {}",
        if estimated {
            "Estimate assuming"
        } else {
            "Actual"
        },
        date(timing.grafted),
        date(timing.emerges),
        date(timing.mating_age),
    ));
    ui.label(format!(
        "Earliest seasonally eligible: {} (calendar only, not a weather forecast)",
        date(timing.season_eligible),
    ));
    if timing.season_eligible > timing.mating_age {
        ui.colored_label(
            colors::readable(ui, Color32::YELLOW),
            "Autumn/winter crossing: mating must wait until next spring at the earliest.",
        );
    }
}

fn known_grades(app: &App, id: u64) -> String {
    let records = app
        .apiaries
        .iter()
        .flat_map(|a| &a.hives)
        .flat_map(|h| &h.obs.history);
    recorded_queen_grades(records, id).map_or_else(
        || "Untested: fewer than three recorded full observations of this queen".into(),
        |g| {
            format!(
                "Recorded gentleness {}, productivity {}, hardiness {} ({:.1} game-days old)",
                g.gentleness,
                g.productivity,
                g.hardiness,
                app.clock.tick.saturating_sub(g.observed_at) as f32 / TICKS_PER_DAY as f32,
            )
        },
    )
}

impl GuiApp {
    pub(super) fn breeding_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Three uses: replacement supply, line development, and surplus sales.");
        ui.label("Gentleness affects keeper work duration; productivity affects laying; hardiness affects winter-bee life. Daughters inherit from breeder and local drones with variation, not guaranteed improvement. Generation is ancestry, not quality.");
        ui.collapsing("Costs and all-sold scenarios", |ui| {
            let records = self.app.workforce.record_keeping;
            let unlocked = self.app.workforce.breeding.unlocked;
            ui.label(format!(
                "Shared records ${RECORD_KEEPING_COST} ({}); one-time rearing unlock ${QUEEN_REARING_COST} ({}). Setup still to buy: ${}.",
                if records { "owned" } else { "not owned" },
                if unlocked { "owned" } else { "not owned" },
                remaining_setup_cost(records, unlocked),
            ));
            ui.label(format!("Each batch: ${REARING_BATCH_COST}, {REARING_BATCH_SIZE} intended queens. Sale: ${REARED_QUEEN_PRICE}/queen. Independent mating loss: {MATING_LOSS_PERCENT}% per queen."));
            for returned in 0..=REARING_BATCH_SIZE {
                ui.label(format!(
                    "{returned} returned and sold: ${} revenue, ${:+} contribution",
                    u64::from(returned) * REARED_QUEEN_PRICE, all_sold_contribution(returned),
                ));
            }
            let returns = expected_returns();
            let revenue = returns * REARED_QUEEN_PRICE as f64;
            let contribution = revenue - REARING_BATCH_COST as f64;
            ui.label(format!(
                "Long-run expectation: {returns:.1} returns, ${revenue:.0} revenue, ${contribution:.0} contribution per all-sold batch. Not guaranteed fractional queens; before setup and wages.",
            ));
            if contribution > 0.0 {
                ui.label(format!(
                    "Approximate setup recovery at expected all-sold contribution: {:.0} batches for unlock, {:.0} with the entire shared records cost attributed. Excludes wages; not a promise.",
                    (QUEEN_REARING_COST as f64 / contribution).ceil(),
                    ((QUEEN_REARING_COST + RECORD_KEEPING_COST) as f64 / contribution).ceil(),
                ));
            }
            ui.label(format!(
                "Retained queens are inventory, not cash revenue. A replacement may avoid a future Standard (${}) or Select (${}) purchase only if you would otherwise buy one. Untested reared queens are not known Select equivalents.",
                crate::sim::QueenGrade::Standard.cost(), crate::sim::QueenGrade::Select.cost(),
            ));
        });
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
        let hours = Work::RearQueens { mother: 0 }.ticks() as f32 * 24.0 / TICKS_PER_DAY as f32;
        ui.label(format!("${REARING_BATCH_COST}/batch of {REARING_BATCH_SIZE}; about {hours:.0} base hours of keeper work, then {REARING_DAYS} game-days rearing + {MATING_DAYS} to mating age. Skill and temper modify work duration. Keeper is free during development."));
        ui.label(format!("Mating waits for dry daylight, 12 C or warmer, in spring/summer. Each flight has a {MATING_LOSS_PERCENT}% loss chance; losses are not refunded."));
        ui.label("One active batch per breeder. The nursery and its queens stay at this yard if the breeder moves or dies after grafting. Nursery support is included in the batch fee; mated queens remain available until used or sold.");
        ui.label("Requires the chosen queen still present in a living colony with eggs or young larvae when grafting executes. Inspect to confirm. Queue, daylight and travel delays can move dates; no exact weather prediction.");
        ui.label("Dates use the compressed calendar: four game-days per month.");
        timing_ui(
            ui,
            BatchTiming::from_graft(self.app.clock.tick + Work::RearQueens { mother: 0 }.ticks()),
            true,
        );
        ui.label("Preview assumes grafting after base work time from now, without queue or travel delays; not a scheduled completion.");
        for keeper in &self.app.workforce.keepers {
            for job in keeper
                .current
                .iter()
                .map(|w| &w.assignment)
                .chain(&keeper.queue)
            {
                if let Work::RearQueens { mother } = job.work {
                    ui.label(format!("{}: queen {:06X} graft pending — not started; dates remain estimates until grafting completes.", keeper.name, mother & 0xFFFFFF));
                }
            }
        }
        if let Some(hive) = self.app.apiaries[ai].hives.get(hi) {
            let mother = hive.queen.id;
            ui.label(format!(
                "Breeder: hive {}, queen {:06X}, line {} (generation {})",
                hi + 1,
                mother & 0xFFFFFF,
                hive.queen.line_tag(),
                hive.queen.generation
            ));
            ui.label(known_grades(&self.app, mother));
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
            timing_ui(ui, BatchTiming::from_graft(batch.started), false);
            if now >= batch.ready() {
                ui.label(format!("Still waiting: next calendar-only opportunity no earlier than {}. Dry daylight and >=12 C still required.", date(seasonally_eligible(now))));
            }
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
                    ui.label(known_grades(&self.app, queen.id));
                    let origin = self
                        .app
                        .workforce
                        .breeding
                        .accounting()
                        .batches
                        .iter()
                        .find(|b| b.returned.iter().any(|q| q.queen == queen.id))
                        .and_then(|b| b.breeder);
                    ui.label(origin.map_or("Breeder unattributed".into(), |id| {
                        format!("Daughter of {:06X}", id & 0xFFFFFF)
                    }));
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
        self.breeding_outcomes_ui(ui);
    }

    fn breeding_outcomes_ui(&self, ui: &mut egui::Ui) {
        ui.collapsing("Recorded batch outcomes and uses", |ui| {
            let accounting = self.app.workforce.breeding.accounting();
            ui.label("Batch contribution below is realized sale revenue minus the batch fee; setup and wages excluded. Reserved/retained queens are not sales. Mating losses are completed biological outcomes, not failed keeper work; pause-on-loss is unchanged.");
            ui.label(format!(
                "Recorded setup: shared records {}; rearing unlock {}. These are separate from every batch.",
                accounting.records_setup.map_or("unknown / not recorded".into(), |p| format!("${} on {}", p.amount, date(p.tick))),
                accounting.rearing_setup.map_or("unknown / not recorded".into(), |p| format!("${} on {}", p.amount, date(p.tick))),
            ));
            if accounting.batches.is_empty() {
                ui.label("No recorded batch outcomes; old inventory is unattributed.");
            }
            for batch in accounting.batches.iter().rev() {
                let revenue: u64 = batch.returned.iter().map(|q| match q.usage {
                    Some(QueenUse::Sold { revenue }) => revenue, _ => 0,
                }).sum();
                let status = batch.lost().map_or("developing".into(), |lost| format!("completed: {} returned, {lost} lost", batch.returned.len()));
                ui.label(format!(
                    "Batch #{} · {} · {} · {} · sale revenue ${revenue}, contribution {}",
                    batch.id, self.app.apiary_name(batch.apiary),
                    batch.breeder.map_or("unattributed breeder".into(), |id| format!("breeder {:06X}", id & 0xFFFFFF)),
                    status,
                    batch.cost.map_or("unknown batch cost".into(), |cost| format!("${:+}", revenue as i64 - cost as i64)),
                ));
                for queen in &batch.returned {
                    let status = match queen.usage {
                        Some(QueenUse::Sold { .. }) => "sold",
                        Some(QueenUse::Introduced { .. }) => "introduced",
                        None => self.app.reared_queen_status(queen.queen),
                    };
                    ui.label(format!("Queen {:06X}: {status}", queen.queen & 0xFFFFFF));
                }
            }
            for usage in accounting.uses.iter().rev() {
                ui.label(format!(
                    "{} · queen {:06X} · {} · {}",
                    date(usage.tick), usage.queen & 0xFFFFFF,
                    usage.batch.map_or("unattributed".into(), |id| format!("batch #{id}")),
                    match usage.usage {
                        QueenUse::Sold { revenue } => format!("sold for ${revenue}"),
                        QueenUse::Introduced { hive } => format!("introduced to colony #{hive}; no sale income"),
                    },
                ));
            }
            ui.label(format!("Bounded detail: latest {BREEDING_HISTORY_LIMIT} batches and uses; {} batches and {} uses dropped. Missing old history is unknown, not zero.", accounting.batches_dropped, accounting.uses_dropped));
        });
    }
}

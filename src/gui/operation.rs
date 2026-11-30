//! The operation dashboard for the GUI: every colony the player owns, shown as
//! what they *believe* is in it rather than what is true.
//!
//! The egui counterpart of [`crate::ui::operation`]. It reads projections from
//! the last time somebody opened the lid ([`crate::sim::observation`]), fades
//! them as they go stale, and flags concerns derived from those projections.
//! The only truths on screen are the columns an instrument reports (a scale
//! weighs the stores, a counter watches the entrance), which stay bright while
//! the rest of the row fades.

use super::colors;
use egui::{Color32, RichText};

use crate::app::App;
use crate::sim::observation::Concern;
use crate::sim::{FEED_COST, PATTY_COST, TICKS_PER_DAY};
use crate::units;

/// What the player asked the dashboard to do this frame, applied by the caller
/// once the read-only borrow of the app is released.
pub enum OpAction {
    /// Move the cursor to this row.
    Select(usize),
    /// Drive out and go through this colony (costs working hours).
    Inspect(usize),
    /// Feed this colony a pack of syrup.
    Feed(usize),
    /// Give this colony a pollen patty.
    Patty(usize),
    /// Open this colony's comb.
    Open(usize),
}

/// A reading's colour, fading toward the background as confidence drops.
fn confidence_color(confidence: f32) -> Color32 {
    let c = confidence.clamp(0.0, 1.0);
    let v = (90.0 + 140.0 * c) as u8;
    Color32::from_rgb(v, v, (v as f32 * 1.05).min(255.0) as u8)
}

const INSTRUMENT: Color32 = Color32::from_rgb(150, 220, 170);
const DIM: Color32 = Color32::from_rgb(130, 130, 140);
const BAD: Color32 = Color32::from_rgb(240, 90, 70);
const WARN: Color32 = Color32::from_rgb(240, 150, 60);
const GOOD: Color32 = Color32::from_rgb(150, 220, 170);

fn concern_color(c: Concern) -> Color32 {
    match c {
        Concern::Queenless | Concern::SuspectedQueenless => BAD,
        Concern::LowStores | Concern::BroodCold | Concern::BroodHot => WARN,
        Concern::PollenShort => Color32::from_rgb(232, 146, 40),
        Concern::Crowded | Concern::StorageFull | Concern::SwarmRisk => {
            Color32::from_rgb(235, 190, 90)
        }
        Concern::Unseen => Color32::from_rgb(130, 160, 220),
        Concern::Stale => Color32::from_rgb(140, 140, 150),
    }
}

/// A span of game-days as the beekeeper would say it.
fn ago(days: f32) -> String {
    if days < 1.0 {
        "today".to_string()
    } else if days < 2.0 {
        "yesterday".to_string()
    } else {
        format!("{}d ago", days.round() as i64)
    }
}

fn hours(ticks: u64) -> f32 {
    ticks as f32 / TICKS_PER_DAY as f32 * 24.0
}

/// The money line for the status panel: wallet, debt, and the rates that say
/// whether the operation is paying for itself.
pub fn economy(ui: &mut egui::Ui, app: &App) {
    wallet_line(ui, app);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("fees ${}/season", app.season_fees()))
                .color(colors::readable(ui, DIM)),
        )
        .on_hover_text(
            "Hive levy on every colony plus a site fee on every yard, due as each season turns",
        );
        ui.label(
            RichText::new(format!("round {:.0} jars/day", app.retail_demand()))
                .color(colors::readable(ui, DIM)),
        )
        .on_hover_text("Jars a day your customers will take. Keep them supplied and it grows");
    });
    winter_losses(ui, app);
}

/// Winter mortality, the KPI (ROADMAP §8): the winter under way, and the last
/// one filed, with every year's figure on hover.
fn winter_losses(ui: &mut egui::Ui, app: &App) {
    let last = app.winters.last();
    if app.winter.is_none() && last.is_none() {
        return;
    }
    let mut parts = Vec::new();
    if let Some(w) = app.winter {
        parts.push(format!("this winter {} of {} lost", w.lost, w.colonies));
    }
    if let Some(w) = last {
        parts.push(format!("last winter {:.0}% lost", w.loss_rate() * 100.0));
    }
    let history = app
        .winters
        .iter()
        .map(|w| {
            format!(
                "Year {}: {:.0}% ({} of {} colonies)",
                w.year,
                w.loss_rate() * 100.0,
                w.lost.min(w.colonies),
                w.colonies
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let tip = if history.is_empty() {
        "Colonies lost over winter, out of those alive as it began".to_string()
    } else {
        format!("Colonies lost each winter, out of those alive as it began\n{history}")
    };
    let bad = last.is_some_and(|w| w.loss_rate() > 0.2);
    ui.label(
        RichText::new(parts.join(" · ")).color(colors::readable(ui, if bad { BAD } else { DIM })),
    )
    .on_hover_text(tip);
}

/// The compact form of [`economy`]: one row of wallet, debt and the cash and
/// honey rates. The top bar shows this much of the books on every screen; the
/// status panel follows it with the fees and the retail round.
pub fn wallet_line(ui: &mut egui::Ui, app: &App) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("${}", app.wallet))
                .strong()
                .color(colors::readable(ui, WARN)),
        );
        if app.arrears > 0 {
            ui.label(
                RichText::new(format!("owing ${}", app.arrears)).color(colors::readable(ui, BAD)),
            );
        }
        match app.rates() {
            Some((cash, honey, days)) => {
                ui.label(
                    RichText::new(format!("{cash:+.0}/day"))
                        .strong()
                        .color(colors::readable(ui, if cash >= 0.0 { GOOD } else { BAD })),
                )
                .on_hover_text(format!(
                    "Change in cash (less debt) over the last {days} days"
                ));
                ui.label(
                    RichText::new(format!(
                        "stock {:+.1} kg/day",
                        crate::sim::scale::honey_kg(honey)
                    ))
                    .color(colors::readable(ui, DIM)),
                )
                .on_hover_text("Inventory change, NOT production or income: honey/nectar on colony and protected comb, bulk and jars, including reserved stock and colonies in transit. See seasonal accounts for transactions.");
            }
            None => {
                ui.label(RichText::new("rates pending").color(colors::readable(ui, DIM)));
            }
        }
    });
}

/// Draw the dashboard into the central panel.
pub fn draw(ui: &mut egui::Ui, app: &App) -> Option<OpAction> {
    let mut action = None;
    let now = app.clock.tick;
    let colonies = app.colonies();

    ui.heading(format!(
        "Operation — {} colonies across {} yards",
        colonies.len(),
        app.apiaries.len()
    ));
    ui.label(
        RichText::new(
            "What you believe is in each colony, from the last time it was opened. \
             Readings fade as they age; only fitted instruments stay sharp.",
        )
        .color(colors::readable(ui, DIM)),
    );
    if let Some(&(ai, hi)) = colonies.get(app.op_sel) {
        let keeper = &app.workforce.keepers[app.workforce.selected];
        let travel = App::keeper_drive_ticks(keeper.at, app.apiaries[ai].pos);
        let mut s = format!(
            "Inspecting {} #{}: {:.1}h base (skill/temper modify)",
            app.apiary_name(ai),
            hi + 1,
            hours(crate::app::keepers::Work::Inspect.ticks())
        );
        if travel > 0 {
            s.push_str(&format!(" (+{:.1}h drive)", hours(travel)));
        }
        s.push_str(&format!(
            " · queue for {} · {:.0}% utilisation",
            keeper.name,
            keeper.utilisation() * 100.0
        ));
        ui.label(RichText::new(s).color(colors::readable(ui, DIM)));
    }
    ui.separator();
    if let Some(&(ai, hi)) = colonies.get(app.op_sel) {
        let advice_height = (ui.available_height() * 0.3).clamp(32.0, 160.0);
        ui.collapsing("Recorded space and thermal checks", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("operation_space_advice")
                .max_height(advice_height)
                .show(ui, |ui| {
                    ui.label(app.apiaries[ai].hives[hi].obs.crowding_diagnosis(now));
                    ui.separator();
                    ui.label(app.apiaries[ai].hives[hi].obs.thermal_diagnosis(now));
                });
        });
    }

    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        egui::Grid::new("operation_grid")
            .striped(true)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                for h in [
                    "Yard / hive",
                    "Bees (frames)",
                    "Stores",
                    "Days",
                    "Brood (frames)",
                    "Seen",
                    "Notes",
                    "",
                ] {
                    ui.label(
                        RichText::new(h)
                            .strong()
                            .color(colors::readable(ui, Color32::from_rgb(180, 180, 195))),
                    );
                }
                ui.end_row();

                for (i, &(ai, hi)) in colonies.iter().enumerate() {
                    let hive = &app.apiaries[ai].hives[hi];
                    let obs = &hive.obs;
                    let conf = obs.confidence(now);
                    let faded = confidence_color(conf);
                    let true_food = hive.counts.food() as f32;
                    let true_pop = hive.population() as f32;

                    let name = format!(
                        "{} #{}{}{}{}",
                        app.apiary_name(ai),
                        hi + 1,
                        if obs.probes.iter().any(Option::is_some) {
                            " [T/H]"
                        } else {
                            ""
                        },
                        if obs.acoustic { " [A]" } else { "" },
                        if obs.gateway { " [G]" } else { "" }
                    );
                    if ui
                        .selectable_label(
                            i == app.op_sel,
                            RichText::new(name).color(colors::readable(ui, faded)),
                        )
                        .clicked()
                    {
                        action = Some(OpAction::Select(i));
                    }

                    let pop = obs.population_measured(now, true_pop);
                    ui.label(
                        RichText::new(pop.label_with_unit(units::frames_of_bees_short, "fr"))
                            .color(colors::readable(
                                ui,
                                if obs.counter { INSTRUMENT } else { faded },
                            )),
                    )
                    .on_hover_text(match pop.value() {
                        Some(v) => format!(
                            "{} — a fully covered deep frame is about {} bees",
                            units::bees(v),
                            units::grouped(crate::sim::scale::BEES_PER_DEEP_FRAME as i64)
                        ),
                        None => "Never opened, or the reading is too old to mean anything".into(),
                    });
                    let food = obs.food_measured(now, true_food);
                    ui.label(
                        RichText::new(food.label_with_unit(units::honey_kg_short, "kg")).color(
                            colors::readable(ui, if obs.scale { INSTRUMENT } else { faded }),
                        ),
                    );

                    // Days of food: the figure that says whether to drive out
                    // with syrup, in days so a nucleus and a production hive
                    // read on the same scale.
                    let (days, days_color) = match obs.days_of_food(now, true_food, true_pop) {
                        Some(d) if d < 6.0 => (format!("{d:.0}d"), BAD),
                        Some(d) if d < 12.0 => (format!("{d:.0}d"), WARN),
                        Some(d) => (format!("{d:.0}d"), faded),
                        None => ("?".to_string(), DIM),
                    };
                    ui.label(RichText::new(days).color(colors::readable(ui, days_color)));
                    let brood = obs.brood(now);
                    ui.label(
                        RichText::new(brood.label_with_unit(units::frames_of_brood_short, "fr"))
                            .color(colors::readable(ui, faded)),
                    )
                    .on_hover_text(match brood.value() {
                        Some(v) => format!(
                            "{} of brood — {} cells",
                            units::frames_of_brood(v),
                            units::brood_cells(v)
                        ),
                        None => {
                            "Brood goes dark first: it turns over faster than anything else".into()
                        }
                    });
                    let seen = obs
                        .days_since(now)
                        .map(ago)
                        .unwrap_or_else(|| "never".into());
                    ui.label(RichText::new(seen).color(colors::readable(ui, DIM)));

                    ui.horizontal(|ui| {
                        for c in obs.concerns(now, true_food, true_pop).iter().take(2) {
                            let response = ui.label(
                                RichText::new(c.label())
                                    .color(colors::readable(ui, concern_color(*c))),
                            );
                            if matches!(c, Concern::BroodCold | Concern::BroodHot) {
                                response.on_hover_text(obs.thermal_diagnosis(now));
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        let cost = hours(app.inspect_cost(ai));
                        if ui
                            .small_button(format!("🔍 {cost:.1}h"))
                            .on_hover_text("Drive out and go through this colony (i)")
                            .clicked()
                        {
                            action = Some(OpAction::Inspect(i));
                        }
                        if ui
                            .add_enabled(
                                app.wallet >= FEED_COST,
                                egui::Button::new(format!("🥣 ${FEED_COST}")).small(),
                            )
                            .on_hover_text("Feed a pack of sugar syrup (f)")
                            .clicked()
                        {
                            action = Some(OpAction::Feed(i));
                        }
                        if ui
                            .add_enabled(
                                app.wallet >= PATTY_COST,
                                egui::Button::new(format!("🌼 ${PATTY_COST}")).small(),
                            )
                            .on_hover_text("Give a pollen patty for the brood (p)")
                            .clicked()
                        {
                            action = Some(OpAction::Patty(i));
                        }
                        if ui
                            .small_button("Open")
                            .on_hover_text("Open this hive's comb (Enter)")
                            .clicked()
                        {
                            action = Some(OpAction::Open(i));
                        }
                    });
                    ui.end_row();
                }
            });
    });
    action
}

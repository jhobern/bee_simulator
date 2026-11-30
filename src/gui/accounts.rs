use super::*;
use crate::app::accounts::{Inventory, RETAINED_SEASONS};
use crate::sim::Clock;

impl GuiApp {
    pub fn accounts_ui(&mut self, ui: &mut egui::Ui) {
        self.app.sync_accounts();
        ui.heading("Seasonal accounts");
        egui::ScrollArea::vertical().id_salt("season-accounts").show(ui, |ui| {
            ui.collapsing("How these accounts are calculated", |ui| {
                ui.label("Cashflow is wallet movement, not profit. Contribution = realized receipts minus recognized operating charges and supplies purchased (including unpaid bills); excludes equipment, sites and setup. No inventory valuation or depreciation.");
                ui.label("Reservations hold cash, not a second purchase. Releases are not revenue. Prior arrears payments settle costs already recognized; their original category may be unknown.");
            });
            ui.small(format!("Latest {RETAINED_SEASONS} seasons retained; {} older seasons discarded. Partial coverage never reconstructs historical income.", self.app.accounts.dropped));
                for s in self.app.accounts.seasons.iter().rev() {
                    let clock = Clock { tick: s.start };
                    ui.push_id(s.season_index, |ui| {
                        ui.group(|ui| {
                            ui.strong(format!("Year {} · {}{}",
                                s.season_index / 4 + 1, clock.season().name(),
                                if s.partial { " · PARTIAL COVERAGE" } else { "" }));
                            ui.small(format!("Recorded day {:.2}–{:.2} (absolute game days)",
                                s.start as f64 / TICKS_PER_DAY as f64,
                                s.end as f64 / TICKS_PER_DAY as f64));
                            ui.label(format!("Wallet ${} -> ${} · net cash {:+} · operating contribution {:+}",
                                s.opening_cash, s.closing_cash, s.net_cash(), s.contribution()));
                            ui.label(format!("Realized receipts ${} · cash paid ${} (reservation movements below)",
                                s.receipts(), s.paid()));
                            ui.label(format!("Held cash ${} -> ${} · reserved ${}, released ${}, spent from reserve ${}",
                                s.opening_reserve, s.closing_reserve, s.reserved, s.released, s.reserve_consumed));
                            ui.label(format!("Arrears ${} -> ${}", s.opening_arrears, s.closing_arrears));
                            for (category, amounts) in &s.categories {
                                ui.strong(category.label());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!("Received ${}", amounts.received));
                                    ui.label(format!("Cash paid ${}", amounts.paid));
                                    ui.label(format!("Cost ${}", amounts.cost));
                                });
                            }
                            if s.unclassified_cash != 0 {
                                ui.label(format!("Unclassified / legacy cash adjustment: {:+} (not sales; excluded from contribution)", s.unclassified_cash));
                            }
                            ui.label(format!("Harvest output {} (removed from comb, not forage production) · packed {} jars · sold {} jars",
                                units::honey_mass(s.harvested as f32), s.jars_packed, s.jars_sold));
                            ui.label(format!("Bulk sold {} · cut comb sold {}",
                                units::honey_mass(s.bulk_sold as f32), units::honey_mass(s.comb_sold as f32)));
                            ui.label(format!("Honey delivered under contracts: {}", units::honey_mass(s.contract_honey_delivered as f32)));
                            ui.label(format!("Queens returned/reared {} · introduced {} · sold {}. Retained queens are inventory, NOT revenue.",
                                s.queens_reared, s.queens_introduced, s.queens_sold));
                            ui.collapsing("Opening to closing custody inventory (not production)", |ui| {
                                inventory_ui(ui, &s.opening_stock, &s.closing_stock);
                            });
                        });
                    });
                }
                if let Some(w) = self.app.winters.last() {
                    ui.small(format!("Latest existing winter summary: {} of {} colonies lost (not a separately priced cost).", w.lost, w.colonies));
                }
        });
    }
}

fn inventory_ui(ui: &mut egui::Ui, a: &Inventory, b: &Inventory) {
    ui.label("Known custody outside live colonies only. Live colony stores and brood are not shown here; consult dated Records for observed estimates and their coverage.");
    let mass = |n| units::honey_mass(n as f32);
    for (label, before, after) in [
        ("Honey on protected frames", a.stored_honey, b.stored_honey),
        ("Bulk honey", a.bulk_honey, b.bulk_honey),
        ("Reserved bulk honey", a.reserved_honey, b.reserved_honey),
        (
            "Nectar on protected frames",
            a.stored_nectar,
            b.stored_nectar,
        ),
        ("Syrup on protected frames", a.stored_syrup, b.stored_syrup),
    ] {
        ui.label(format!("{label}: {} -> {}", mass(before), mass(after)));
    }
    ui.label(format!(
        "Protected frames: {} -> {} · protected pollen: {} -> {}",
        a.stored_frames,
        b.stored_frames,
        units::pollen_mass(a.stored_pollen as f32),
        units::pollen_mass(b.stored_pollen as f32)
    ));
    ui.label(format!(
        "Packed jars: {} -> {}",
        a.packed_jars, b.packed_jars
    ));
    ui.label(format!(
        "Retained available queens: {} -> {} · reserved queens: {} -> {}",
        a.retained_queens, b.retained_queens, a.reserved_queens, b.reserved_queens
    ));
    let known_honey = |i: &Inventory| {
        i.stored_honey
            + i.bulk_honey
            + i.reserved_honey
            + i.packed_jars * u64::from(crate::sim::HONEY_PER_JAR)
    };
    ui.label(format!("Known honey outside live colonies: {} -> {} (protected frames, bulk, reserved bulk and jars; excludes nectar and syrup)",
        mass(known_honey(a)), mass(known_honey(b))));
    ui.label(format!(
        "Managed colonies (including transport): {} -> {}",
        a.hives, b.hives
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::control_tests::{click, context, input, settle, text_rect, wheel};

    fn rendered_text(out: &egui::FullOutput) -> Vec<String> {
        fn collect(shape: &egui::Shape, text: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => text.push(t.galley.job.text.clone()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, text);
                    }
                }
                _ => {}
            }
        }
        let mut text = Vec::new();
        for shape in &out.shapes {
            collect(&shape.shape, &mut text);
        }
        text
    }

    #[test]
    fn rendered_accounts_do_not_reveal_changes_in_unobserved_live_stores_or_brood() {
        use crate::sim::interior::Cell;

        let mut gui = GuiApp::with_app(App::with_seed_map(42, crate::sim::MapKind::TestMap));
        gui.app.apiaries[0]
            .stores
            .add_honey(crate::sim::Honey::Blend, 5000);
        let ctx = context();
        let size = vec2(900.0, 1800.0);
        let closed = settle(&ctx, size, |ui| gui.accounts_ui(ui));
        let expand = text_rect(
            &closed,
            "Opening to closing custody inventory (not production)",
            size,
        )
        .expect("inventory disclosure is visible");
        let _ = ctx.run_ui(input(size, click(expand.center())), |ui| {
            gui.accounts_ui(ui)
        });
        let before = rendered_text(&settle(&ctx, size, |ui| gui.accounts_ui(ui)));
        assert!(
            before
                .iter()
                .any(|t| t.starts_with("Known honey outside live colonies:"))
        );
        assert!(before.iter().any(|t| t.contains("consult dated Records")));
        assert!(before.iter().any(|t| t.starts_with("Bulk honey:")));
        let old_stock = gui.app.account_inventory();

        let hive = gui.app.current_hive_mut();
        let cells = &mut hive.frames[1].cells;
        cells.fill(Cell::Comb);
        cells[0] = Cell::Honey(2000.0);
        cells[1] = Cell::CappedHoney(3000.0);
        cells[2] = Cell::Nectar(4000.0);
        cells[3] = Cell::Pollen(5000.0);
        cells[4] = Cell::Syrup(6000.0);
        cells[5..25].fill(Cell::Egg { age: 0 });
        cells[25..45].fill(Cell::Larva { age: 0 });
        cells[45..65].fill(Cell::Capped { age: 0 });
        hive.recount();
        let new_stock = gui.app.account_inventory();
        assert_ne!(
            (
                old_stock.comb_honey,
                old_stock.nectar,
                old_stock.pollen,
                old_stock.syrup,
                old_stock.brood
            ),
            (
                new_stock.comb_honey,
                new_stock.nectar,
                new_stock.pollen,
                new_stock.syrup,
                new_stock.brood
            ),
        );
        let after = rendered_text(&settle(&ctx, size, |ui| gui.accounts_ui(ui)));
        assert_eq!(
            before, after,
            "unobserved colony changes must not alter the report"
        );
    }

    #[test]
    fn category_labels_and_costs_are_fully_reachable_at_360_pixels() {
        use crate::app::accounts::{Amounts, Category};

        let mut gui = GuiApp::with_app(App::with_seed_map(42, crate::sim::MapKind::TestMap));
        let categories = &mut gui.app.accounts.seasons.last_mut().unwrap().categories;
        categories.insert(
            Category::Wages,
            Amounts {
                received: 0,
                paid: 123456,
                cost: 654321,
            },
        );
        categories.insert(
            Category::ArrearsRepayment,
            Amounts {
                received: 0,
                paid: 876543,
                cost: 0,
            },
        );
        let ctx = context();
        let size = vec2(360.0, 360.0);
        let labels = [
            "Staff wages",
            "Cash paid $123456",
            "Cost $654321",
            "Prior arrears paid (mixed categories)",
            "Cash paid $876543",
            "Cost $0",
        ];
        let mut visible = [false; 6];
        let mut out = settle(&ctx, size, |ui| gui.accounts_ui(ui));
        for _ in 0..35 {
            for (i, label) in labels.iter().enumerate() {
                visible[i] |= text_rect(&out, label, size).is_some();
            }
            out = ctx.run_ui(
                input(size, wheel(egui::pos2(180.0, 200.0), vec2(0.0, -60.0))),
                |ui| gui.accounts_ui(ui),
            );
        }
        assert!(
            visible.iter().all(|seen| *seen),
            "clipped or unreachable category text: {visible:?}"
        );
    }

    #[test]
    fn seasonal_accounts_scroll_to_retained_history_on_a_small_screen() {
        let mut gui = GuiApp::with_app(App::with_seed_map(42, crate::sim::MapKind::TestMap));
        gui.app.wallet = 10_000;
        for season in 0..12 {
            gui.app.clock.tick = season * crate::sim::time::DAYS_PER_SEASON * TICKS_PER_DAY;
            gui.app.sync_accounts();
            gui.app.buy_jars();
        }
        let ctx = context();
        let size = vec2(480.0, 360.0);
        let first = settle(&ctx, size, |ui| gui.accounts_ui(ui));
        assert!(text_rect(&first, "Seasonal accounts", size).is_some());
        assert!(text_rect(&first, "Year 3 · Winter", size).is_some());
        assert!(text_rect(&first, "Year 1 · Spring", size).is_none());
        let mut reached_oldest = false;
        for _ in 0..40 {
            let out = ctx.run_ui(
                input(size, wheel(egui::pos2(220.0, 200.0), vec2(0.0, -180.0))),
                |ui| gui.accounts_ui(ui),
            );
            reached_oldest |= text_rect(&out, "Year 1 · Spring", size).is_some();
        }
        assert!(
            reached_oldest,
            "the oldest retained report must remain reachable"
        );
    }
}

use super::*;

fn app() -> App {
    App::with_seed_map(42, MapKind::TestMap)
}

fn current(app: &App) -> &SeasonAccount {
    app.accounts.seasons.last().unwrap()
}

fn reconciles(app: &App) {
    let s = current(app);
    assert_eq!(
        s.net_cash(),
        s.receipts() as i128 - s.paid() as i128 - s.reserved as i128
            + s.released as i128
            + s.unclassified_cash as i128
    );
    assert_eq!(
        s.closing_reserve,
        s.opening_reserve + s.reserved - s.released - s.reserve_consumed
    );
}

fn finish_work(app: &mut App) {
    let completed = app.workforce.completed;
    for _ in 0..5 * TICKS_PER_DAY {
        app.clock.advance();
        app.step_keepers();
        if app.workforce.completed > completed {
            return;
        }
    }
    panic!("work did not finish");
}

#[test]
fn queued_purchase_cancel_failure_and_execution_reconcile() {
    use keepers::{Payment, Work};
    for payment in [Payment::UpFront, Payment::OnCompletion] {
        let mut app = app();
        app.clock.tick = TICKS_PER_DAY / 2;
        app.workforce.payment = payment;
        let price = QueenGrade::Standard.cost();
        let wallet = app.wallet;
        app.queue_work(0, 0, Work::Requeen(QueenGrade::Standard));
        assert_eq!(current(&app).paid(), 0);
        app.clock.tick = SEASON_TICKS + TICKS_PER_DAY / 2;
        app.sync_accounts();
        app.edit_work_queue(0, 0, None);
        assert_eq!(app.wallet, wallet);
        assert_eq!(current(&app).receipts(), 0);
        app.queue_work(0, 0, Work::Requeen(QueenGrade::Standard));
        finish_work(&mut app);
        assert_eq!(app.wallet, wallet - price);
        assert_eq!(current(&app).categories[&Category::Livestock].cost, price);
        assert_eq!(current(&app).categories[&Category::Livestock].paid, price);
        app.queue_work(0, 0, Work::Requeen(QueenGrade::Standard));
        app.apiaries[0].hives.clear();
        finish_work(&mut app);
        assert_eq!(app.wallet, wallet - price);
        assert_eq!(current(&app).categories[&Category::Livestock].cost, price);
        assert_eq!(current(&app).closing_reserve, 0);
        reconciles(&app);
    }
}

#[test]
fn legacy_reservation_is_opening_balance_and_refunds_without_income() {
    let mut app = app();
    app.queue_work(0, 0, keepers::Work::Requeen(QueenGrade::Standard));
    let mut legacy = serde_json::to_value(app.save_snapshot()).unwrap();
    legacy.as_object_mut().unwrap().remove("accounts");
    app.apply_snapshot(serde_json::from_value(legacy).unwrap());
    assert_eq!(current(&app).opening_reserve, QueenGrade::Standard.cost());
    app.edit_work_queue(0, 0, None);
    assert_eq!(current(&app).receipts(), 0);
    assert_eq!(current(&app).paid(), 0);
    assert_eq!(current(&app).closing_reserve, 0);
    reconciles(&app);
}

#[test]
fn native_wild_booking_cancellation_and_completion_settle_hold_once() {
    let mut app = app();
    app.clock.tick = app.clock.next_dusk() + 1;
    let pos = app.apiaries[0].pos;
    let target = (pos.0 + 1, pos.1);
    assert!(app.book_job(JobKind::Explore(target)));
    let job = app.jobs[0].clone();
    assert!(app.cancel_job(job.id));
    assert_eq!(current(&app).paid(), 0);
    assert_eq!(current(&app).receipts(), 0);
    assert!(app.book_job(JobKind::Explore(target)));
    let job = app.jobs[0].clone();
    app.clock.tick = job.ends - 1;
    app.tick();
    assert!(app.jobs.is_empty());
    assert_eq!(
        current(&app).categories[&Category::TransportWild].cost,
        job.paid
    );
    assert_eq!(current(&app).categories[&Category::TransportWild].paid, 0);
    assert_eq!(current(&app).reserve_consumed, job.paid);
    app.tick();
    assert_eq!(current(&app).reserve_consumed, job.paid);
    reconciles(&app);
}

#[test]
fn protected_storage_is_custody_and_extraction_is_output_not_income() {
    use crate::sim::interior::{CELL_UNITS, Cell, Frame};
    let mut app = app();
    app.clock.tick = TICKS_PER_DAY / 2;
    app.current_hive_mut().queen_frame = 0;
    let mut frame = Frame::new();
    frame.cells[0] = Cell::CappedHoney(CELL_UNITS);
    frame.cells[1] = Cell::Honey(CELL_UNITS);
    frame.cells[2] = Cell::Nectar(CELL_UNITS);
    frame.cells[3] = Cell::Pollen(CELL_UNITS);
    app.current_hive_mut().frames[1] = frame;
    app.current_hive_mut().recount();
    let before = app.account_inventory().honey_in_custody();
    app.queue_store_frame(0, 0, 1);
    finish_work(&mut app);
    let stored = &app.apiaries[0].stores.frames[0];
    let id = stored.id;
    assert_eq!(current(&app).harvested, 0);
    assert_eq!(app.account_inventory().honey_in_custody(), before);
    assert_eq!(app.account_inventory().stored_honey, 2 * CELL_UNITS as u64);
    app.queue_extract_stored(0, id);
    finish_work(&mut app);
    assert_eq!(current(&app).harvested, 2 * CELL_UNITS as u64);
    assert_eq!(app.account_inventory().honey_in_custody(), before);
    assert_eq!(app.account_inventory().stored_honey, 0);
    assert_eq!(current(&app).receipts(), 0);
    app.queue_extract_stored(0, id);
    assert!(app.workforce.keepers[0].queue.is_empty());
    assert_eq!(current(&app).harvested, 2 * CELL_UNITS as u64);
    app.record_day();
    assert_eq!(
        app.ledger.last().unwrap().honey,
        before + app.account_inventory().nectar
    );
}

#[test]
fn live_extraction_packing_and_contract_delivery_do_not_duplicate_crop() {
    use crate::sim::interior::{CELL_UNITS, Cell, Frame};
    use business::{Contract, ContractKind, ContractState};
    let mut app = app();
    let mut frame = Frame::new();
    frame.cells.fill(Cell::CappedHoney(CELL_UNITS));
    app.current_hive_mut().frames[1] = frame;
    app.current_hive_mut().recount();
    app.current_hive_mut().selected_frame = 1;
    app.view = ViewMode::Hive;
    app.extract_honey();
    let crop = current(&app).harvested;
    assert!(crop > 0);
    app.extract_honey();
    assert_eq!(current(&app).harvested, crop);
    app.business.contracts.push(Contract {
        id: 100,
        kind: ContractKind::Honey {
            variety: Honey::Blend,
            units: HONEY_PER_JAR,
        },
        deadline: app.clock.tick + TICKS_PER_DAY,
        reward: 123,
        reputation: 1,
        state: ContractState::Active,
    });
    app.deliver_contract(100);
    app.deliver_contract(100);
    assert_eq!(current(&app).categories[&Category::Contracts].received, 123);
    assert_eq!(
        current(&app).contract_honey_delivered,
        u64::from(HONEY_PER_JAR)
    );
    app.buy_jars();
    app.pack_jars();
    assert_eq!(current(&app).harvested, crop);
    assert_eq!(current(&app).receipts(), 123);
    reconciles(&app);
}

#[test]
fn breeding_realized_sales_not_retained_returns_or_duplicate_detail() {
    use crate::sim::interior::Cell;
    use crate::sim::time::Sky;
    use breeding::{QueenUse, REARED_QUEEN_PRICE};
    use keepers::Work;
    let mut app = app();
    app.wallet = 10_000;
    app.clock.tick = TICKS_PER_DAY / 2;
    app.buy_record_keeping();
    app.buy_queen_rearing();
    app.current_hive_mut().frames[0].cells[0] = Cell::Egg { age: 0 };
    app.current_hive_mut().recount();
    app.queue_work(
        0,
        0,
        Work::RearQueens {
            mother: app.current_hive().queen.id,
        },
    );
    assert!(
        !current(&app)
            .categories
            .contains_key(&Category::QueenBatches)
    );
    finish_work(&mut app);
    app.workforce.breeding.batches[0].seed = 0;
    app.clock.tick = 16 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.apiaries[0].weather.sky = Sky::Clear;
    app.apiaries[0].weather.temp_offset = 20.0;
    app.step_breeding();
    assert!(current(&app).queens_reared >= 2);
    assert_eq!(current(&app).receipts(), 0);
    let queen = app.workforce.breeding.queens[0].queen.id;
    app.queue_work(0, 0, Work::SellRearedQueen { queen });
    assert_eq!(app.account_inventory().reserved_queens, 1);
    assert_eq!(current(&app).receipts(), 0);
    finish_work(&mut app);
    assert_eq!(
        current(&app).categories[&Category::QueenSales].received,
        REARED_QUEEN_PRICE
    );
    assert!(matches!(
        app.breeding_accounting().batches[0]
            .returned
            .iter()
            .find(|q| q.queen == queen)
            .unwrap()
            .usage,
        Some(QueenUse::Sold { .. })
    ));
    let queen = app.workforce.breeding.queens[0].queen.id;
    app.queue_work(0, 0, Work::RequeenReared { queen });
    finish_work(&mut app);
    assert_eq!(current(&app).queens_introduced, 1);
    let saved = app.save_snapshot();
    app.apply_snapshot(saved);
    app.step_breeding();
    assert_eq!(current(&app).receipts(), REARED_QUEEN_PRICE);
    assert_eq!(current(&app).queens_sold, 1);
    reconciles(&app);
}

#[test]
fn packing_is_a_transfer_and_sales_are_once() {
    let mut app = app();
    app.apiaries[0]
        .stores
        .add_honey(Honey::Blend, 20 * HONEY_PER_JAR);
    app.buy_jars();
    app.pack_jars();
    assert_eq!(current(&app).harvested, 0);
    assert_eq!(current(&app).receipts(), 0);
    let packed = current(&app).jars_packed;
    assert!(packed > 0);
    app.sell_packed_jars();
    let sold = current(&app).jars_sold;
    assert!(sold > 0);
    assert_eq!(current(&app).jars_packed, packed);
    assert_eq!(
        current(&app).categories[&Category::Jars].paid,
        JAR_PACK_COST
    );
    app.sell_bulk_honey();
    let receipts = current(&app).receipts();
    app.sell_bulk_honey();
    assert_eq!(current(&app).receipts(), receipts);
    reconciles(&app);
}

#[test]
fn reserved_cash_crosses_season_and_refund_is_not_income() {
    let mut app = app();
    app.account_reserve(50);
    assert_eq!(current(&app).paid(), 0);
    app.clock.tick = SEASON_TICKS;
    app.sync_accounts();
    assert_eq!(current(&app).opening_reserve, 50);
    app.account_release(50);
    app.account_expense(Category::Feed, 50, 50);
    assert_eq!(current(&app).receipts(), 0);
    assert_eq!(current(&app).categories[&Category::Feed].cost, 50);
    assert_eq!(current(&app).net_cash(), 0);
    reconciles(&app);
    app.account_reserve(20);
    app.account_release(20);
    assert_eq!(current(&app).categories[&Category::Feed].cost, 50);
    reconciles(&app);
}

#[test]
fn wages_and_debt_repayment_are_not_double_costs() {
    let mut app = app();
    app.wallet = 3;
    app.workforce.keepers[0].wage = 10;
    app.clock.tick = TICKS_PER_DAY;
    app.step_staff();
    let wages = &current(&app).categories[&Category::Wages];
    assert_eq!((wages.cost, wages.paid, app.arrears), (10, 3, 7));
    app.wallet = 1000;
    let fees = app.season_fees();
    app.bill_season();
    assert_eq!(current(&app).categories[&Category::Fees].cost, fees);
    assert_eq!(
        current(&app).categories[&Category::ArrearsRepayment].cost,
        0
    );
    assert_eq!(
        current(&app).categories[&Category::ArrearsRepayment].paid,
        7
    );
    assert_eq!(app.arrears, 0);
    reconciles(&app);
}

#[test]
fn reload_preserves_accounts_and_old_save_starts_partial() {
    let mut app = app();
    app.buy_jars();
    let snap = app.save_snapshot();
    let encoded = rmp_serde::to_vec_named(&snap).unwrap();
    let decoded: SaveGame = rmp_serde::from_slice(&encoded).unwrap();
    app.apply_snapshot(decoded);
    assert_eq!(
        current(&app).categories[&Category::Jars].paid,
        JAR_PACK_COST
    );
    assert!(!current(&app).partial);
    let mut legacy = serde_json::to_value(app.save_snapshot()).unwrap();
    legacy.as_object_mut().unwrap().remove("accounts");
    app.apply_snapshot(serde_json::from_value(legacy).unwrap());
    assert!(current(&app).partial);
    assert_eq!(current(&app).opening_cash, app.wallet);
    assert_eq!(current(&app).receipts(), 0);
    assert_eq!(current(&app).paid(), 0);
    reconciles(&app);
}

#[test]
fn bounded_season_retention_and_setup_separation() {
    let mut app = app();
    app.wallet = 10_000;
    app.buy_record_keeping();
    app.buy_queen_rearing();
    let s = current(&app);
    assert!(s.categories.contains_key(&Category::RecordsSetup));
    assert!(s.categories.contains_key(&Category::RearingSetup));
    assert!(!s.categories.contains_key(&Category::QueenBatches));
    assert_eq!(s.contribution(), 0);
    let paid = s.paid();
    app.buy_record_keeping();
    app.buy_queen_rearing();
    assert_eq!(current(&app).paid(), paid);
    for season in 1..=20 {
        app.clock.tick = season * SEASON_TICKS;
        app.sync_accounts();
    }
    assert_eq!(app.accounts.seasons.len(), RETAINED_SEASONS);
    assert_eq!(app.accounts.dropped, 21 - RETAINED_SEASONS as u64);
    reconciles(&app);
}

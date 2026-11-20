use super::*;
use crate::app::keepers::{Payment, Work};
use crate::sim::interior::Cell;
use crate::sim::time::Sky;

fn game() -> App {
    let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
    app.clock.tick = TICKS_PER_DAY / 2;
    app.wallet = 10_000;
    app.buy_record_keeping();
    app.buy_queen_rearing();
    app.current_hive_mut().frames[0].cells[0] = Cell::Egg { age: 0 };
    app.current_hive_mut().recount();
    app
}

fn finish(app: &mut App) {
    let completed = app.workforce.completed;
    for _ in 0..5 * TICKS_PER_DAY {
        app.clock.advance();
        app.step_keepers();
        if app.workforce.completed > completed {
            return;
        }
    }
    panic!("keeper did not finish");
}

fn queue_batch(app: &mut App) {
    app.queue_work(
        0,
        0,
        Work::RearQueens {
            mother: app.current_hive().queen.id,
        },
    );
}

fn stock(app: &mut App) -> Queen {
    let queen = app
        .current_hive()
        .queen
        .daughter(app.clock.tick, Default::default());
    app.workforce
        .breeding
        .queens
        .push(RearedQueen { apiary: 0, queen });
    queen
}

#[test]
fn upgrade_and_grafting_validate_before_spending_and_do_not_replace_the_breeder() {
    let mut app = game();
    let wallet = app.wallet;
    app.buy_queen_rearing();
    assert_eq!(app.wallet, wallet);
    app.workforce.breeding.unlocked = false;
    app.workforce.record_keeping = false;
    app.buy_queen_rearing();
    queue_batch(&mut app);
    assert!(!app.workforce.breeding.unlocked);
    assert!(app.workforce.keepers[0].queue.is_empty());
    assert_eq!(app.wallet, wallet);
    app.workforce.record_keeping = true;
    app.workforce.breeding.unlocked = true;
    let mother = app.current_hive().queen;
    queue_batch(&mut app);
    finish(&mut app);
    assert_eq!(app.current_hive().queen, mother);
    assert_eq!(app.workforce.breeding.batches[0].mother, mother);
    assert_eq!(app.wallet, wallet - REARING_BATCH_COST);
    assert!(
        !app.workforce.keepers[0].busy(),
        "development does not tie up the keeper"
    );
    queue_batch(&mut app);
    assert!(app.workforce.keepers[0].queue.is_empty());
    let hive = app.apiaries[0].hives.remove(0);
    app.apiaries.push(Apiary::with_hive(hive));
    assert!(
        app.rearing_precheck(1, 0, mother.id).is_err(),
        "moving the breeder does not open another batch slot"
    );
    assert_eq!(
        app.workforce.breeding.batches[0].apiary, 0,
        "the nursery stays behind"
    );
}

#[test]
fn failed_or_cancelled_grafts_refund_and_pay_later_can_run_out_of_money() {
    for case in 0..4 {
        let mut app = game();
        let wallet = app.wallet;
        if case == 3 {
            app.workforce.payment = Payment::OnCompletion;
        }
        queue_batch(&mut app);
        match case {
            0 => app.edit_work_queue(0, 0, None),
            1 => app
                .current_hive_mut()
                .requeen(Queen::bought(QueenGrade::Select, 99, 0)),
            2 => app.current_hive_mut().queenless_until = Some(u64::MAX),
            _ => app.wallet = 0,
        }
        if case != 0 {
            finish(&mut app);
        }
        assert!(app.workforce.breeding.batches.is_empty());
        assert_eq!(app.wallet, if case == 3 { 0 } else { wallet });
    }
}

#[test]
fn batches_and_virgins_survive_reload_and_wait_for_mating_conditions() {
    let mut app = game();
    queue_batch(&mut app);
    finish(&mut app);
    let batch = app.workforce.breeding.batches[0].clone();
    app.clock.tick = batch.emerges();
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    app.step_breeding();
    assert!(app.workforce.breeding.queens.is_empty());
    app.clock.tick = 16 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.apiaries[0].weather.sky = Sky::Rain;
    app.apiaries[0].weather.temp_offset = 20.0;
    app.step_breeding();
    assert!(app.workforce.breeding.queens.is_empty());
    app.apiaries[0].weather.sky = Sky::Clear;
    app.clock.tick = 30 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.step_breeding();
    assert!(app.workforce.breeding.queens.is_empty(), "no autumn mating");
    app.clock.tick = 16 * TICKS_PER_DAY;
    app.step_breeding();
    assert!(app.workforce.breeding.queens.is_empty(), "no night flights");
    app.clock.tick += TICKS_PER_DAY / 2;
    let pool = crate::sim::drones::pool_at(app.apiaries[0].pos, &app.drone_sources());
    let expected = batch.mate(app.clock.tick, pool.traits, MATING_LOSS_PERCENT);
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    app.step_breeding();
    restored.step_breeding();
    for a in [&mut app, &mut restored] {
        assert!(a.workforce.breeding.batches.is_empty());
        assert_eq!(
            a.workforce
                .breeding
                .queens
                .iter()
                .map(|q| q.queen)
                .collect::<Vec<_>>(),
            expected
        );
        assert!(
            a.workforce
                .breeding
                .queens
                .iter()
                .all(|q| q.queen.line == batch.mother.line)
        );
        let n = a.workforce.breeding.queens.len();
        a.step_breeding();
        assert_eq!(a.workforce.breeding.queens.len(), n, "no repeat payouts");
    }
}

#[test]
fn zero_mating_loss_returns_every_sister_and_the_local_pool_changes_inheritance() {
    let app = game();
    let batch = QueenBatch {
        apiary: 0,
        hive: 1,
        mother: app.current_hive().queen,
        started: 0,
        seed: 42,
    };
    let traits = crate::sim::queen::Traits {
        temper: 0.6,
        productivity: 0.6,
        hardiness: 0.6,
    };
    for seed in 0..100 {
        let batch = QueenBatch {
            seed,
            ..batch.clone()
        };
        let queens = batch.mate(100, traits, 0);
        assert_eq!(queens.len(), REARING_BATCH_SIZE as usize);
        for (i, queen) in queens.iter().enumerate() {
            assert!(queens[..i].iter().all(|other| other.id != queen.id));
            assert_eq!(queen.generation, batch.mother.generation + 1);
            assert_eq!(queen.born, 100);
        }
        assert!(batch.mate(100, traits, 100).is_empty());
        let local = batch.mate(100, Default::default(), 0);
        assert!(
            queens
                .iter()
                .zip(local)
                .all(|(q, ordinary)| q.traits.productivity > ordinary.traits.productivity)
        );
    }
}

#[test]
fn prepaid_queens_are_exclusive_saved_and_refunded_before_reuse() {
    let mut app = game();
    let queen = stock(&mut app);
    app.queue_work(0, 0, Work::RequeenReared { queen: queen.id });
    assert!(app.workforce.breeding.queens.is_empty());
    app.queue_work(0, 0, Work::SellRearedQueen { queen: queen.id });
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.workforce.breeding.queens[0].queen, queen);
    app.queue_work(0, 0, Work::RequeenReared { queen: queen.id });
    let wallet = app.wallet;
    finish(&mut app);
    assert_eq!(app.current_hive().queen, queen);
    assert_eq!(app.wallet, wallet);
    assert!(app.workforce.breeding.queens.is_empty());
}

#[test]
fn queens_can_be_sold_from_empty_yards_but_not_twice_or_from_another_yard() {
    let mut app = game();
    let queen = stock(&mut app);
    assert!(app.reared_queen_index(1, queen.id).is_err());
    app.apiaries[0].hives.clear();
    app.workforce.payment = Payment::OnCompletion;
    let wallet = app.wallet;
    for _ in 0..2 {
        app.queue_work(0, 0, Work::SellRearedQueen { queen: queen.id });
    }

    finish(&mut app);
    assert_eq!(app.wallet, wallet + REARED_QUEEN_PRICE);
    finish(&mut app);
    assert_eq!(app.wallet, wallet + REARED_QUEEN_PRICE);
    assert!(app.workforce.notices.back().unwrap().failed);
}

#[test]
fn failed_introductions_return_the_reserved_queen_and_old_saves_default_to_locked() {
    let mut app = game();
    let queen = stock(&mut app);
    app.queue_work(0, 0, Work::RequeenReared { queen: queen.id });
    app.apiaries[0].hives.clear();
    finish(&mut app);
    assert_eq!(app.workforce.breeding.queens[0].queen, queen);
    assert!(app.workforce.notices.back().unwrap().failed);
    let mut saved = serde_json::to_value(&app.workforce).unwrap();
    saved.as_object_mut().unwrap().remove("breeding");
    let restored: keepers::Workforce = serde_json::from_value(saved).unwrap();
    assert!(!restored.breeding.unlocked);
    assert!(restored.breeding.batches.is_empty());
    assert!(restored.breeding.queens.is_empty());
}

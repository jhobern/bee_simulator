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
    assert!(
        app.workforce.breeding.accounting().batches[0]
            .completed
            .is_none()
    );
    app.apiaries[0].weather.sky = Sky::Clear;
    app.apiaries[0].weather.temp_offset = -100.0;
    app.step_breeding();
    assert!(
        app.workforce.breeding.accounting().batches[0]
            .completed
            .is_none(),
        "cold daylight is not mating weather"
    );
    app.apiaries[0].weather.temp_offset = 20.0;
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
        accounting_id: None,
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

#[test]
fn economics_separates_future_setup_from_all_sold_batch_contribution() {
    assert_eq!(
        (0..=4).map(all_sold_contribution).collect::<Vec<_>>(),
        [-80, -20, 40, 100, 160]
    );
    assert_eq!(expected_returns(), 3.6);
    assert_eq!(expected_returns() * REARED_QUEEN_PRICE as f64, 216.0);
    assert_eq!(remaining_setup_cost(false, false), 800);
    assert_eq!(remaining_setup_cost(true, false), 500);
    assert_eq!(remaining_setup_cost(true, true), 0);
    let mut app = game();
    let before = serde_json::to_value(&app.workforce.breeding).unwrap();
    app.buy_record_keeping();
    app.buy_queen_rearing();
    assert_eq!(
        serde_json::to_value(&app.workforce.breeding).unwrap(),
        before
    );
    let accounting = app.workforce.breeding.accounting();
    assert_eq!(accounting.records_setup.unwrap().amount, 300);
    assert_eq!(accounting.rearing_setup.unwrap().amount, 500);
}

#[test]
fn timing_crosses_calendar_boundaries_without_forecasting_weather() {
    use crate::sim::time::{Clock, Month};
    let spring = BatchTiming::from_graft(TICKS_PER_DAY / 2);
    assert_eq!(
        Clock {
            tick: spring.emerges
        }
        .month(),
        Month::November
    );
    assert_eq!(
        Clock {
            tick: spring.mating_age
        }
        .month(),
        Month::December
    );
    assert_eq!(spring.season_eligible, spring.mating_age);
    let last_summer = 24 * TICKS_PER_DAY - 1;
    assert_eq!(seasonally_eligible(last_summer), last_summer);
    for day in [24, 35, 36, 47] {
        assert_eq!(seasonally_eligible(day * TICKS_PER_DAY), 48 * TICKS_PER_DAY);
    }
    let late = BatchTiming::from_graft(15 * TICKS_PER_DAY);
    assert_eq!(
        Clock {
            tick: late.mating_age
        }
        .month(),
        Month::April
    );
    assert_eq!(late.season_eligible, 48 * TICKS_PER_DAY);
    assert_eq!(seasonally_eligible(48 * TICKS_PER_DAY), 48 * TICKS_PER_DAY);
    assert_eq!(seasonally_eligible(72 * TICKS_PER_DAY), 96 * TICKS_PER_DAY);

    let mut app = game();
    queue_batch(&mut app);
    assert!(
        app.workforce.breeding.accounting().batches.is_empty(),
        "queueing is not a graft"
    );
    let assumed = BatchTiming::from_graft(app.clock.tick);
    finish(&mut app);
    let batch = &app.workforce.breeding.batches[0];
    assert!(batch.started > assumed.grafted);
    assert_eq!(
        batch.ready(),
        BatchTiming::from_graft(batch.started).mating_age
    );
    assert_eq!(
        app.workforce.breeding.accounting().batches[0].started,
        batch.started
    );
}

fn complete_batch(app: &mut App, returns: usize) {
    queue_batch(app);
    finish(app);
    let batch = &mut app.workforce.breeding.batches[0];
    batch.seed = (0..1_000_000)
        .find(|seed| {
            let candidate = QueenBatch {
                seed: *seed,
                ..batch.clone()
            };
            candidate
                .mate(candidate.ready(), Default::default(), MATING_LOSS_PERCENT)
                .len()
                == returns
        })
        .expect("seed with requested losses");
    app.clock.tick = 16 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.apiaries[0].weather.sky = Sky::Clear;
    app.apiaries[0].weather.temp_offset = 20.0;
    app.step_breeding();
}

#[test]
fn every_loss_count_is_a_completed_outcome_with_compatible_notice_and_pause() {
    for returned in 0..=REARING_BATCH_SIZE as usize {
        for pause in [false, true] {
            let mut app = game();
            app.workforce.pause_on_alert = pause;
            app.speed = Speed::X1;
            let completed = app.workforce.completed;
            complete_batch(&mut app, returned);
            let outcome = &app.workforce.breeding.accounting().batches[0];
            assert!(outcome.completed.is_some());
            assert_eq!(outcome.returned.len(), returned);
            assert_eq!(outcome.lost(), Some(REARING_BATCH_SIZE - returned as u32));
            assert_eq!(outcome.cost, Some(REARING_BATCH_COST));
            assert_eq!(outcome.breeder, Some(app.current_hive().queen.id));
            assert_eq!(
                app.workforce.completed,
                completed + 1,
                "only grafting was keeper work"
            );
            let notice = app.workforce.notices.back().unwrap();
            assert!(notice.message.contains("completed"));
            assert!(notice.message.contains("not a failed keeper task"));
            assert_eq!(
                notice.failed,
                returned < REARING_BATCH_SIZE as usize,
                "legacy warning compatibility"
            );
            assert_eq!(
                app.speed == Speed::Paused,
                pause && returned < REARING_BATCH_SIZE as usize
            );
            let save = app.encode_save().unwrap();
            let wallet = app.wallet;
            app.apply_snapshot(App::decode_save(&save).unwrap());
            app.step_breeding();
            assert_eq!(app.workforce.breeding.accounting().batches.len(), 1);
            assert!(app.workforce.breeding.accounting().uses.is_empty());
            assert_eq!(
                app.wallet, wallet,
                "returning/retaining queens earns no cash"
            );
        }
    }
}

#[test]
fn attribution_survives_reservation_cancellation_sale_and_introduction_reload() {
    for payment in [Payment::UpFront, Payment::OnCompletion] {
        let mut app = game();
        complete_batch(&mut app, 4);
        app.workforce.payment = payment;
        let queens = app.workforce.breeding.queens.clone();
        let sold = queens[0].queen.id;
        let introduced = queens[1].queen.id;
        let batch_id = app.workforce.breeding.accounting().batches[0].id;
        app.queue_work(0, 0, Work::SellRearedQueen { queen: sold });
        assert!(app.workforce.breeding.accounting().uses.is_empty());
        assert_eq!(
            app.reared_queen_status(sold),
            if payment == Payment::UpFront {
                "reserved, not yet used"
            } else {
                "retained, available"
            },
        );
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
        app.edit_work_queue(0, 0, None);
        assert_eq!(app.reared_queen_status(sold), "retained, available");
        assert!(app.workforce.breeding.accounting().uses.is_empty());
        let wallet = app.wallet;
        app.queue_work(0, 0, Work::SellRearedQueen { queen: sold });
        finish(&mut app);
        assert_eq!(app.wallet, wallet + REARED_QUEEN_PRICE);
        app.queue_work(0, 0, Work::RequeenReared { queen: introduced });
        finish(&mut app);
        assert_eq!(app.wallet, wallet + REARED_QUEEN_PRICE);
        assert_eq!(app.current_hive().queen.id, introduced);
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
        app.queue_work(0, 0, Work::SellRearedQueen { queen: sold });
        let accounts = app.workforce.breeding.accounting();
        assert_eq!(accounts.uses.len(), 2);
        assert!(accounts.uses.iter().all(|u| u.batch == Some(batch_id)));
        assert_eq!(
            accounts.uses[0].usage,
            QueenUse::Sold {
                revenue: REARED_QUEEN_PRICE
            }
        );
        assert_eq!(
            accounts.uses[1].usage,
            QueenUse::Introduced {
                hive: app.current_hive().work_id
            }
        );
        assert_eq!(
            accounts.batches[0]
                .returned
                .iter()
                .filter(|q| q.usage.is_none())
                .count(),
            2
        );
        assert_eq!(
            app.wallet,
            wallet + REARED_QUEEN_PRICE,
            "reload/retry must not duplicate income"
        );
    }
}

#[test]
fn failed_work_has_no_batch_cost_or_sale_and_returns_reserved_inventory() {
    let mut app = game();
    queue_batch(&mut app);
    app.edit_work_queue(0, 0, None);
    assert!(app.workforce.breeding.accounting().batches.is_empty());
    complete_batch(&mut app, 4);
    let queen = app.workforce.breeding.queens[0].queen.id;
    app.queue_work(0, 0, Work::RequeenReared { queen });
    app.apiaries[0].hives.clear();
    finish(&mut app);
    assert!(app.workforce.breeding.accounting().uses.is_empty());
    assert_eq!(app.reared_queen_status(queen), "retained, available");
}

#[test]
fn old_saves_never_invent_setup_payments_or_batch_origins() {
    let mut app = game();
    queue_batch(&mut app);
    finish(&mut app);
    let mut saved = serde_json::to_value(&app.workforce.breeding).unwrap();
    saved
        .as_object_mut()
        .unwrap()
        .retain(|key, _| ["unlocked", "batches", "queens"].contains(&key.as_str()));
    saved["batches"][0]
        .as_object_mut()
        .unwrap()
        .remove("accounting_id");
    app.workforce.breeding = serde_json::from_value(saved).unwrap();
    let accounting = app.workforce.breeding.accounting();
    assert!(accounting.records_setup.is_none());
    assert!(accounting.rearing_setup.is_none());
    assert!(accounting.batches.is_empty());
    app.clock.tick = 16 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.apiaries[0].weather.sky = Sky::Clear;
    app.apiaries[0].weather.temp_offset = 20.0;
    app.step_breeding();
    let old = &app.workforce.breeding.accounting().batches[0];
    assert!(old.breeder.is_none());
    assert!(old.line.is_none());
    assert!(old.cost.is_none());
    assert!(old.completed.is_some());
    let queen = stock(&mut app);
    app.queue_work(0, 0, Work::SellRearedQueen { queen: queen.id });
    finish(&mut app);
    assert!(
        app.workforce
            .breeding
            .accounting()
            .uses
            .last()
            .unwrap()
            .batch
            .is_none()
    );
}

#[test]
fn bounded_history_marks_evicted_origins_unknown_without_losing_new_sale_events() {
    let mut app = game();
    complete_batch(&mut app, 4);
    let queen = app.workforce.breeding.queens[0].queen.id;
    let batch = QueenBatch {
        apiary: 0,
        hive: app.current_hive().work_id,
        mother: app.current_hive().queen,
        started: app.clock.tick,
        seed: 0,
        accounting_id: None,
    };
    for _ in 0..BREEDING_HISTORY_LIMIT {
        app.workforce.breeding.record_batch(&batch, true);
    }
    app.queue_work(0, 0, Work::SellRearedQueen { queen });
    finish(&mut app);
    let accounts = app.workforce.breeding.accounting();
    assert_eq!(accounts.batches.len(), BREEDING_HISTORY_LIMIT);
    assert_eq!(accounts.batches_dropped, 1);
    assert!(accounts.uses[0].batch.is_none());
    for i in 0..BREEDING_HISTORY_LIMIT {
        app.workforce.breeding.record_queen_use(
            app.clock.tick,
            0,
            i as u64,
            QueenUse::Introduced { hive: 1 },
        );
    }
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    let accounts = app.workforce.breeding.accounting();
    assert_eq!(accounts.uses.len(), BREEDING_HISTORY_LIMIT);
    assert_eq!(accounts.uses_dropped, 1);
    assert_eq!(accounts.batches_dropped, 1);
}

#[test]
fn an_evicted_developing_batch_reenters_history_with_its_original_identity() {
    let mut app = game();
    queue_batch(&mut app);
    finish(&mut app);
    let batch = app.workforce.breeding.batches[0].clone();
    let id = batch.accounting_id.unwrap();
    for _ in 0..BREEDING_HISTORY_LIMIT {
        app.workforce.breeding.record_batch(
            &QueenBatch {
                accounting_id: None,
                ..batch.clone()
            },
            true,
        );
    }
    assert!(
        app.workforce
            .breeding
            .accounting()
            .batches
            .iter()
            .all(|b| b.id != id)
    );
    app.clock.tick = 16 * TICKS_PER_DAY + TICKS_PER_DAY / 2;
    app.apiaries[0].weather.sky = Sky::Clear;
    app.apiaries[0].weather.temp_offset = 20.0;
    app.step_breeding();
    let accounts = app.workforce.breeding.accounting();
    let restored = accounts.batches.iter().find(|b| b.id == id).unwrap();
    assert_eq!(restored.started, batch.started);
    assert_eq!(restored.cost, Some(REARING_BATCH_COST));
    assert_eq!(restored.breeder, Some(batch.mother.id));
    assert!(restored.completed.is_some());
    assert_eq!(accounts.batches.len(), BREEDING_HISTORY_LIMIT);
    assert_eq!(accounts.batches_dropped, 2);
}

#[test]
fn comparisons_require_three_observations_of_each_identity_and_use_recorded_traits() {
    use crate::app::records::recorded_queen_grades;
    use crate::sim::observation::{InspectionRecord, QuickReading};
    let app = game();
    let mut mother = app.current_hive().queen;
    mother.traits.temper = 0.8;
    mother.traits.productivity = -0.8;
    mother.traits.hardiness = 0.0;
    let daughter = mother.daughter(100, mother.traits);
    let records: Vec<_> = (0..3)
        .map(|i| InspectionRecord {
            reading: QuickReading {
                tick: i * TICKS_PER_DAY,
                food: 0.0,
                population: 0.0,
            },
            brood: Some(10.0),
            queen: Some(mother),
            thermal: None,
        })
        .collect();
    assert!(recorded_queen_grades(&records[..2], mother.id).is_none());
    assert!(
        recorded_queen_grades(&records, daughter.id).is_none(),
        "lineage doesn't transfer knowledge"
    );
    mother.traits.temper = -1.0;
    let grades = recorded_queen_grades(&records, mother.id).unwrap();
    assert_eq!(
        grades.gentleness, "above average",
        "live traits must not leak"
    );
    assert_eq!(grades.productivity, "below average");
    assert_eq!(grades.hardiness, "average");
    assert_eq!(grades.observed_at, 2 * TICKS_PER_DAY);
}

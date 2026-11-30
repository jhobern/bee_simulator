use super::*;
mod readiness;

fn game() -> App {
    let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
    app.clock.tick = TICKS_PER_DAY / 2;
    app.workforce.keepers[0].idle_since = app.clock.tick;
    app
}

fn step(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        app.clock.advance();
        app.step_keepers();
    }
}

fn finish(app: &mut App) {
    let before = app.workforce.completed;
    for _ in 0..TICKS_PER_DAY * 5 {
        step(app, 1);
        if app.workforce.completed > before {
            return;
        }
    }
    panic!("work never completed");
}

fn harvest_game() -> App {
    use crate::sim::interior::{CELL_UNITS, Cell};

    let mut app = game();
    let second = app.current_hive().clone();
    app.apiaries[0].hives.push(second);
    for hi in 0..2 {
        let hive = &mut app.apiaries[0].hives[hi];
        let fi = hive.frames.len();
        assert!(hive.add_box_of(true, Material::Pine));
        hive.frames[fi].cells.fill(Cell::CappedHoney(CELL_UNITS));
        hive.recount();
        app.queue_work(0, hi, Work::Inspect);
        finish(&mut app);
    }
    app
}

#[test]
fn crowding_results_and_beliefs_share_recorded_diagnosis_but_harvest_rechecks_contents() {
    use crate::sim::interior::{CELL_UNITS, Cell};

    let mut app = game();
    let hive = app.current_hive_mut();
    assert!(hive.add_box_of(true, Material::Pine));
    assert!(hive.add_box_of(true, Material::Pine));
    for frame in &mut hive.frames {
        frame.cells.fill(Cell::Nectar(CELL_UNITS));
        let half = frame.cells.len() / 2;
        frame.cells[..half].fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.recount();
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    let diagnosis = app.current_hive().obs.crowding_diagnosis(app.clock.tick);
    let summary = app.current_hive().obs.crowding_summary(app.clock.tick);
    assert!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .message
            .ends_with(&summary)
    );
    let notice = &app.workforce.notices.back().unwrap().message;
    assert!(notice.chars().count() < 450, "{notice}");
    assert!(notice.contains("Food-bound"));
    assert!(notice.contains("extract suitable honey"));
    assert!(!notice.contains("cut comb"));
    let belief = &app.workforce.keepers[0].beliefs[0];
    assert_eq!(belief.obs.crowding_diagnosis(app.clock.tick), diagnosis);
    assert!(
        belief.harvest_frames.is_empty(),
        "mixed stores do not meet the 80% rule"
    );
    assert_eq!(app.current_hive().obs.last.unwrap().storage_room, Some(0.0));

    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(
        app.current_hive().obs.crowding_diagnosis(app.clock.tick),
        diagnosis
    );
    for frame in &mut app.current_hive_mut().frames {
        frame.cells.fill(Cell::Comb);
    }
    app.current_hive_mut().recount();
    assert_eq!(
        app.current_hive().obs.crowding_diagnosis(app.clock.tick),
        diagnosis
    );
    app.current_apiary_mut().stores.extractor = true;
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::Harvest {
            frames: vec![0],
            max_jars: Some(0),
        },
        reserved: None,
        automatic: false,
    };
    assert_eq!(app.harvest_preview(&job).unwrap().harvested, 0);
    app.enqueue(job).unwrap();
    finish(&mut app);
    assert!(
        app.workforce.notices.back().unwrap().failed,
        "a recorded slot is no promise"
    );
}

#[test]
fn crowding_quick_visit_does_not_refresh_old_space_evidence() {
    let mut app = game();
    app.record_inspection(0, 0, false, 0);
    let reading = app.current_hive().obs.last.unwrap();
    app.clock.tick += 9 * TICKS_PER_DAY;
    app.record_inspection(0, 0, true, 0);
    let after = app.current_hive().obs.last.unwrap();
    assert_eq!(after.tick, reading.tick);
    assert_eq!(after.crowding, reading.crowding);
    assert!(
        app.current_hive()
            .obs
            .crowding_diagnosis(app.clock.tick)
            .contains("Stale evidence")
    );
}

#[test]
fn crowding_healthy_notice_is_a_short_recorded_check() {
    use crate::sim::interior::Cell;
    let mut app = game();
    for frame in &mut app.current_hive_mut().frames {
        frame.cells.fill(Cell::Comb);
    }
    app.current_hive_mut().recount();
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    let notice = &app.workforce.notices.back().unwrap().message;
    assert!(notice.chars().count() < 300, "{notice}");
    assert!(notice.contains("no space action indicated by this check"));
    assert!(!notice.contains("Automatic harvest"));
    assert!(!notice.contains("cut comb"));
}

#[test]
fn conditional_inspections_use_the_completion_result_and_carry_payment_across_saves() {
    let mut app = game();
    let wallet = app.wallet;
    app.queue_work(
        0,
        0,
        Work::InspectThen {
            condition: FollowCondition::Queenless,
            work: Box::new(Work::Requeen(QueenGrade::Standard)),
        },
    );
    app.queue_work(0, 0, Work::Visit);
    assert_eq!(app.wallet, wallet - QueenGrade::Standard.cost());
    // Healthy when queued, queenless by completion; stale belief says healthy.
    app.current_hive_mut().queenless_until = Some(u64::MAX);
    step(&mut app, 5);
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    restored.wallet = 0;
    finish(&mut restored);
    let queued = &restored.workforce.keepers[0].queue;
    assert_eq!(queued[0].work, Work::Requeen(QueenGrade::Standard));
    assert_eq!(
        queued[0].reserved.as_ref().unwrap().cash,
        QueenGrade::Standard.cost()
    );
    assert_eq!(queued[1].work, Work::Visit);
    assert_eq!(restored.wallet, 0, "funds stay reserved between stages");
    // The activated action, including its reservation, survives another save.
    let bytes = restored.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    finish(&mut app);
    assert!(!app.current_hive().is_queenless());
    assert_eq!(app.wallet, 0);
    assert_eq!(app.workforce.keepers[0].queue[0].work, Work::Visit);
}

#[test]
fn false_conditions_refund_without_acting_on_stale_or_acoustic_beliefs() {
    let mut app = game();
    let wallet = app.wallet;
    let queen = app.current_hive().queen;
    let mut stale = app.current_hive().snapshot(0);
    stale.queenright = false;
    app.current_hive_mut().obs.inspect(stale);
    app.current_hive_mut().obs.acoustic = true;
    app.current_hive_mut().obs.acoustic_reading = Some(crate::sim::observation::AcousticReading {
        tick: app.clock.tick,
        queenless: true,
        swarm_risk: true,
    });
    app.queue_work(
        0,
        0,
        Work::InspectThen {
            condition: FollowCondition::Queenless,
            work: Box::new(Work::Requeen(QueenGrade::Standard)),
        },
    );
    finish(&mut app);
    assert_eq!(app.wallet, wallet);
    assert_eq!(app.current_hive().queen, queen);
    assert!(!app.workforce.keepers[0].busy());
    assert!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .message
            .contains("skipped")
    );
    step(&mut app, 10);
    assert_eq!(app.wallet, wallet, "no repeat refund");
}

#[test]
fn conditional_cancellation_and_dead_targets_refund_once_at_either_stage() {
    for stage in 0..5 {
        let mut app = game();
        let wallet = app.wallet;
        app.current_hive_mut().queenless_until = Some(u64::MAX);
        app.queue_work(
            0,
            0,
            Work::InspectThen {
                condition: FollowCondition::Queenless,
                work: Box::new(Work::Requeen(QueenGrade::Standard)),
            },
        );
        match stage {
            0 => app.edit_work_queue(0, 0, None),
            1 => {
                step(&mut app, 2);
                app.cancel_work(0);
            }
            2 => {
                finish(&mut app);
                app.edit_work_queue(0, 0, None);
            }
            3 => {
                finish(&mut app);
                step(&mut app, 2);
                app.cancel_work(0);
            }
            _ => {
                app.apiaries[0].hives.clear();
                finish(&mut app);
                assert!(app.workforce.notices.back().unwrap().failed);
            }
        }
        app.cancel_work(0);
        app.edit_work_queue(0, 0, None);
        assert_eq!(app.wallet, wallet, "stage {stage}");
    }
}

#[test]
fn conditional_pay_later_failure_and_woodenware_reservations_are_atomic() {
    let mut app = game();
    app.workforce.payment = Payment::OnCompletion;
    app.current_hive_mut().queenless_until = Some(u64::MAX);
    let queen = app.current_hive().queen;
    app.queue_work(
        0,
        0,
        Work::InspectThen {
            condition: FollowCondition::Queenless,
            work: Box::new(Work::Requeen(QueenGrade::Select)),
        },
    );
    finish(&mut app);
    app.wallet = 0;
    finish(&mut app);
    assert_eq!(app.current_hive().queen, queen);
    assert!(app.workforce.notices.back().unwrap().failed);
    app.workforce.payment = Payment::UpFront;
    app.current_apiary_mut().stores.boxes[0] = 1;
    for _ in 0..2 {
        app.queue_work(
            0,
            0,
            Work::InspectThen {
                condition: FollowCondition::Crowded,
                work: Box::new(Work::AddBox {
                    deep: true,
                    tier: 0,
                }),
            },
        );
    }
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    assert_eq!(app.current_apiary().stores.boxes[0], 0);
    app.condition_queued_work(0, 0, None);
    assert!(matches!(
        app.workforce.keepers[0].queue[0].work,
        Work::AddBox { .. }
    ));
    app.condition_queued_work(0, 0, Some(FollowCondition::Crowded));
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.current_apiary().stores.boxes[0], 1);
}

#[test]
fn probe_and_acoustic_readings_are_collected_locally_or_by_gateway_not_by_forecasts() {
    let mut app = game();
    app.wallet = 2000;
    let id = app.work_target(0, 0).unwrap();
    app.install_instrument(0, 0, Instrument::Probe { box_index: 0 })
        .unwrap();
    app.install_instrument(0, 0, Instrument::Acoustic).unwrap();
    let before = app.current_hive().obs.probes[0]
        .as_ref()
        .unwrap()
        .reading
        .unwrap();
    let sound = app.current_hive().obs.acoustic_reading.unwrap();
    app.workforce.keepers[0].at = (999, 999);
    app.current_hive_mut().queenless_until = Some(u64::MAX);
    app.current_hive_mut().brood_temp = 10.0;
    app.clock.tick += TICKS_PER_DAY;
    app.step_instruments();
    let h = app.current_hive();
    assert_eq!(
        h.obs.probes[0].as_ref().unwrap().reading.unwrap().tick,
        before.tick
    );
    assert_eq!(h.obs.acoustic_reading.unwrap().tick, sound.tick);
    assert!(
        !h.obs
            .concerns(app.clock.tick, 0.0, 0.0)
            .contains(&Concern::SuspectedQueenless)
    );
    assert_eq!(
        h.obs.forecast(app.clock.tick).brood,
        crate::sim::observation::Estimate::Unknown
    );
    app.install_instrument(0, 0, Instrument::Gateway).unwrap();
    app.clock.tick = app.clock.tick.div_ceil(TICKS_PER_DAY / 24) * (TICKS_PER_DAY / 24);
    app.step_instruments();
    let h = app.current_hive();
    let reading = h.obs.probes[0].as_ref().unwrap().reading.unwrap();
    assert_eq!(reading.tick, app.clock.tick);
    assert_ne!(reading.temperature, before.temperature);
    assert!(h.obs.acoustic_reading.unwrap().queenless);
    assert_eq!(h.work_id, id);
    assert!(
        app.workforce
            .notices
            .iter()
            .any(|n| n.message.starts_with("Acoustic warning"))
    );
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(
        restored.current_hive().obs.probes[0]
            .as_ref()
            .unwrap()
            .reading
            .unwrap()
            .tick,
        reading.tick
    );
    assert!(
        restored
            .current_hive()
            .obs
            .acoustic_reading
            .unwrap()
            .queenless
    );
}

#[test]
fn probes_follow_boxes_and_partial_coverage_does_not_claim_a_colony_total() {
    let mut app = game();
    app.wallet = 2000;
    app.current_hive_mut().add_box();
    app.current_hive_mut().add_box();
    app.install_instrument(0, 0, Instrument::Probe { box_index: 1 })
        .unwrap();
    assert_eq!(
        app.current_hive().obs.brood(app.clock.tick),
        crate::sim::observation::Estimate::Unknown
    );
    let lifted = app.current_hive_mut().lift_box(1).unwrap();
    assert!(!app.current_hive().obs.has_instruments());
    assert!(app.current_hive_mut().set_box_down(2, lifted));
    assert!(app.current_hive().obs.probes[1].is_none());
    assert!(app.current_hive().obs.probes[2].is_some());
    assert!(app.current_hive_mut().remove_box());
    assert!(!app.current_hive().obs.has_instruments());
    app.current_hive_mut().add_box();
    assert!(app.current_hive().obs.probes[2].is_none());
}

#[test]
fn duplicate_or_missing_probe_installs_fail_and_return_the_reservation() {
    let mut app = game();
    app.wallet = 2000;
    let wallet = app.wallet;
    app.queue_work(0, 0, Work::Install(Instrument::Probe { box_index: 0 }));
    app.queue_work(0, 0, Work::Install(Instrument::Probe { box_index: 0 }));
    finish(&mut app);
    finish(&mut app);
    assert_eq!(app.wallet, wallet - 40);
    assert!(app.workforce.notices.back().unwrap().failed);
    app.current_hive_mut().add_box();
    app.queue_work(0, 0, Work::Install(Instrument::Probe { box_index: 1 }));
    app.current_hive_mut().remove_box();
    finish(&mut app);
    assert_eq!(app.wallet, wallet - 40);
    assert!(app.workforce.notices.back().unwrap().failed);
}

#[test]
fn seasonal_forecasts_are_monthly_persisted_public_information_not_colony_predictions() {
    use crate::app::records::SEASONAL_FORECAST_COST;
    use crate::sim::{calendar::FlowCalendar, time::DAYS_PER_MONTH};
    let mut app = game();
    let calendar = FlowCalendar::build(&app.world);
    let wallet = app.wallet;
    app.buy_seasonal_forecast(&calendar);
    let forecast = serde_json::to_value(&app.workforce.forecast).unwrap();
    assert_eq!(app.wallet, wallet - SEASONAL_FORECAST_COST);
    app.current_hive_mut().queenless_until = Some(u64::MAX);
    app.current_hive_mut().bees.clear();
    app.buy_seasonal_forecast(&calendar);
    assert_eq!(app.wallet, wallet - SEASONAL_FORECAST_COST);
    assert_eq!(
        serde_json::to_value(&app.workforce.forecast).unwrap(),
        forecast
    );
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(
        serde_json::to_value(&restored.workforce.forecast).unwrap(),
        forecast
    );
    restored.clock.tick += DAYS_PER_MONTH * TICKS_PER_DAY;
    restored.wallet = 0;
    restored.buy_seasonal_forecast(&calendar);
    assert_eq!(
        serde_json::to_value(&restored.workforce.forecast).unwrap(),
        forecast
    );
    restored.wallet = SEASONAL_FORECAST_COST;
    restored.buy_seasonal_forecast(&calendar);
    assert_eq!(restored.wallet, 0);
    assert!(
        restored.workforce.forecast.as_ref().unwrap().starts
            > app.workforce.forecast.as_ref().unwrap().starts
    );
    // The same calendar/time gives the same report regardless of hidden colony changes.
    app.workforce.forecast = None;
    app.wallet = SEASONAL_FORECAST_COST;
    app.buy_seasonal_forecast(&calendar);
    assert_eq!(
        serde_json::to_value(&app.workforce.forecast).unwrap(),
        forecast
    );
}

#[test]
fn prepaid_cash_survives_spending_and_is_charged_only_once() {
    let mut app = game();
    let wallet = app.wallet;
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Select));
    assert_eq!(app.wallet, wallet - QueenGrade::Select.cost());
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    app.wallet = 0;
    finish(&mut app);
    assert_eq!(app.wallet, 0);
    assert_eq!(
        app.current_hive().queen.source,
        crate::sim::QueenSource::Bought(QueenGrade::Select)
    );
    assert!(!app.workforce.notices.back().unwrap().failed);
}

#[test]
fn pay_later_failure_does_not_mutate_the_colony() {
    let mut app = game();
    app.workforce.payment = Payment::OnCompletion;
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Select));
    let queen = app.current_hive().queen;
    app.wallet = 0;
    finish(&mut app);
    assert_eq!(app.current_hive().queen, queen);
    assert!(app.workforce.notices.back().unwrap().failed);
}

#[test]
fn removing_or_cancelling_prepaid_work_refunds_once() {
    let mut app = game();
    let wallet = app.wallet;
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Standard));
    app.edit_work_queue(0, 0, None);
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.wallet, wallet);
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Select));
    step(&mut app, 10);
    assert!(app.workforce.keepers[0].current.is_some());
    let spent = app.workforce.keepers[0].worked;
    app.cancel_work(0);
    app.cancel_work(0);
    assert_eq!(app.wallet, wallet);
    assert_eq!(app.workforce.keepers[0].worked, spent);
}

#[test]
fn reservations_are_atomic_and_woodenware_cannot_be_double_booked() {
    let mut app = game();
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.queue_work(
        0,
        0,
        Work::AddBox {
            deep: true,
            tier: 0,
        },
    );
    assert_eq!(app.current_apiary().stores.boxes[0], 0);
    app.queue_work(
        0,
        0,
        Work::AddBox {
            deep: true,
            tier: 0,
        },
    );
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.current_apiary().stores.boxes[0], 1);
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    app.wallet = 0;
    app.queue_work(
        0,
        0,
        Work::Split {
            slots: vec![Some(0)],
            queen: Some(QueenGrade::Select),
        },
    );
    assert_eq!(app.current_apiary().stores.boxes[0], 1);
    assert_eq!(app.current_apiary().stores.lids[0], 1);
    assert_eq!(app.current_apiary().stores.floors[0], 1);
}

#[test]
fn stale_targets_do_not_hit_the_next_colony_and_refund_their_reservation() {
    let mut app = game();
    let wallet = app.wallet;
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Select));
    let pos = app.current_apiary().pos;
    let replacement = Hive::new_split(pos, app.clock.tick);
    app.apiaries[0].hives[0] = replacement;
    finish(&mut app);
    assert_eq!(app.wallet, wallet);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_ne!(
        app.current_hive().queen.source,
        crate::sim::QueenSource::Bought(QueenGrade::Select)
    );
}

#[test]
fn changed_split_frames_fail_atomically_and_refund_the_kit_and_queen() {
    use crate::sim::interior::Cell;

    for restack in [false, true] {
        let mut app = game();
        let fi = app.current_hive().frames.len();
        assert!(app.current_hive_mut().add_box_of(true, Material::Pine));
        assert!(app.current_hive_mut().add_box_of(false, Material::Pine));
        app.current_hive_mut().frames[fi].cells.fill(Cell::Comb);
        app.current_apiary_mut().stores.boxes[0] = 1;
        app.current_apiary_mut().stores.lids[0] = 1;
        app.current_apiary_mut().stores.floors[0] = 1;
        let wallet = app.wallet;
        let population = app.current_hive().population();
        let queen = app.current_hive().queen;
        let valid = app.current_hive().splittable_frames()[0];
        app.queue_work(
            0,
            0,
            Work::Split {
                slots: vec![Some(valid), Some(fi)],
                queen: Some(QueenGrade::Select),
            },
        );
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
        assert_eq!(app.current_apiary().stores.boxes[0], 0);
        if restack {
            app.move_box(
                BoxRef {
                    hive: 0,
                    box_i: fi / FRAMES_PER_BOX,
                },
                BoxRef {
                    hive: 0,
                    box_i: app.current_hive().boxes(),
                },
            )
            .unwrap();
        } else {
            app.current_hive_mut().frames[fi].cells.fill(Cell::Bare);
        }
        let cells = app.current_hive().frames[valid].cells.clone();
        finish(&mut app);
        assert!(app.workforce.notices.back().unwrap().failed);
        assert_eq!(app.apiaries[0].hives.len(), 1);
        assert_eq!(app.current_hive().population(), population);
        assert_eq!(app.current_hive().queen, queen);
        assert_eq!(app.current_hive().frames[valid].cells, cells);
        assert_eq!(app.wallet, wallet);
        assert_eq!(app.current_apiary().stores.boxes[0], 1);
        assert_eq!(app.current_apiary().stores.lids[0], 1);
        assert_eq!(app.current_apiary().stores.floors[0], 1);
    }
}

#[test]
fn eligible_queued_split_transfers_comb_and_charges_once() {
    let mut app = game();
    let fi = app.current_hive().splittable_frames()[0];
    let cells = app.current_hive().frames[fi].cells.clone();
    let population = app.current_hive().population();
    let wallet = app.wallet;
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    app.queue_work(
        0,
        0,
        Work::Split {
            slots: vec![Some(fi)],
            queen: Some(QueenGrade::Select),
        },
    );
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.apiaries[0].hives.len(), 2);
    assert_eq!(app.apiaries[0].hives[1].frames[0].cells, cells);
    assert_eq!(
        app.apiaries[0]
            .hives
            .iter()
            .map(Hive::population)
            .sum::<usize>(),
        population
    );
    assert_eq!(app.wallet, wallet - QueenGrade::Select.cost());
    assert_eq!(app.current_apiary().stores.boxes[0], 0);
}

#[test]
fn simultaneous_splits_rear_independent_sisters_and_replay_after_loading() {
    let mut app = game();
    let mut second = app.workforce.keepers[0].clone();
    second.name = "Second keeper".into();
    app.workforce.keepers.push(second);
    app.current_apiary_mut().stores.boxes[0] = 2;
    app.current_apiary_mut().stores.lids[0] = 2;
    app.current_apiary_mut().stores.floors[0] = 2;
    let frames = app.current_hive().splittable_frames();
    for (keeper, &frame) in frames.iter().take(2).enumerate() {
        app.workforce.selected = keeper;
        app.queue_work(
            0,
            0,
            Work::Split {
                slots: vec![Some(frame)],
                queen: None,
            },
        );
    }
    let saved = app.encode_save().unwrap();
    finish(&mut app);
    assert_eq!(app.workforce.completed, 2);
    assert_eq!(app.apiaries[0].hives.len(), 3);
    let first = app.apiaries[0].hives[1].queen;
    let second = app.apiaries[0].hives[2].queen;
    assert_eq!(first.born, second.born);
    assert_ne!(first.id, second.id);
    assert_ne!(first.traits, second.traits);
    assert_eq!(first.line, second.line);
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&saved).unwrap());
    finish(&mut restored);
    assert_eq!(restored.apiaries[0].hives[1].queen, first);
    assert_eq!(restored.apiaries[0].hives[2].queen, second);

    // A save between same-tick low-level splits must retain the parent's sequence too.
    let mut app = game();
    let frames = app.current_hive().splittable_frames();
    let pos = app.current_apiary().pos;
    let now = app.clock.tick;
    let first = app
        .current_hive_mut()
        .split_into(pos, now, &[frames[0]])
        .queen;
    let saved = app.encode_save().unwrap();
    let next = app
        .current_hive_mut()
        .split_into(pos, now, &[frames[1]])
        .queen;
    restored.apply_snapshot(App::decode_save(&saved).unwrap());
    let replay = restored
        .current_hive_mut()
        .split_into(pos, now, &[frames[1]])
        .queen;
    assert_ne!(first.id, next.id);
    assert_eq!(next, replay);
}

#[test]
fn harvest_preview_matches_execution_and_bulk_jobs_do_not_reserve_jars() {
    for max_jars in [None, Some(0), Some(2)] {
        let mut app = harvest_game();
        app.current_apiary_mut().stores.jars = 100;
        app.current_apiary_mut()
            .stores
            .add_honey(Honey::Blend, 3 * HONEY_PER_JAR);
        app.current_apiary_mut().stores.extractor = true;
        let job = Assignment {
            apiary: 0,
            hive: app.work_target(0, 0).unwrap(),
            work: Work::Harvest {
                frames: vec![FRAMES_PER_BOX],
                max_jars,
            },
            reserved: None,
            automatic: false,
        };
        let preview = app.harvest_preview(&job).unwrap();
        assert!(preview.harvested > 0);
        let before = app.apiaries[0].stores.clone();
        app.enqueue(job.clone()).unwrap();
        if max_jars == Some(0) {
            assert_eq!(app.apiaries[0].stores.jars, before.jars);
            assert!(app.work_label(&job).starts_with("Harvest into bulk"));
        }
        app.edit_work_queue(0, 0, None);
        assert_eq!(app.apiaries[0].stores.jars, before.jars);
        app.enqueue(job).unwrap();
        finish(&mut app);
        let after = &app.apiaries[0].stores;
        assert_eq!(after.packed_jars - before.packed_jars, preview.packed);
        assert_eq!(after.honey, preview.bulk_after);
        assert_eq!(app.apiaries[0].hives[0].counts.food(), preview.food_left);
        assert_eq!(after.jars, before.jars - preview.packed);
    }
}

#[test]
fn empty_harvest_preview_does_not_promise_to_pack_existing_bulk() {
    let mut app = game();
    app.current_apiary_mut().stores.extractor = true;
    app.current_apiary_mut().stores.jars = 10;
    app.current_apiary_mut()
        .stores
        .add_honey(Honey::Blend, HONEY_PER_JAR);
    app.current_hive_mut().frames[0]
        .cells
        .fill(crate::sim::interior::Cell::Comb);
    app.current_hive_mut().recount();
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::Harvest {
            frames: vec![0],
            max_jars: None,
        },
        reserved: None,
        automatic: false,
    };
    let preview = app.harvest_preview(&job).unwrap();
    assert_eq!(preview.harvested, 0);
    assert_eq!(preview.packed, 0);
    assert_eq!(preview.bulk_after, HONEY_PER_JAR);
}

#[test]
fn on_site_work_pauses_at_dusk_but_a_drive_continues() {
    let mut app = game();
    app.queue_work(0, 0, Work::Inspect);
    step(&mut app, 1);
    let remaining = app.workforce.keepers[0].current.as_ref().unwrap().remaining;
    app.clock.tick = app.clock.next_dusk();
    step(&mut app, 30);
    assert_eq!(
        app.workforce.keepers[0].current.as_ref().unwrap().remaining,
        remaining
    );
    app.cancel_work(0);
    let mut far = app.apiaries[0].clone();
    far.pos.0 += 10;
    far.hives[0].work_id = 0;
    app.apiaries.push(far);
    app.queue_work(1, 0, Work::Inspect);
    step(&mut app, 1);
    let left = app.workforce.keepers[0].journey.as_ref().unwrap().remaining;
    app.edit_work_queue(0, 0, None);
    step(&mut app, 5);
    assert_eq!(
        app.workforce.keepers[0].journey.as_ref().unwrap().remaining,
        left - 5
    );
    step(&mut app, left);
    assert_eq!(app.workforce.keepers[0].at, app.apiaries[1].pos);
}

#[test]
fn active_job_and_reservations_survive_save_load() {
    let mut app = game();
    app.queue_work(0, 0, Work::Requeen(QueenGrade::Select));
    step(&mut app, 9);
    let remaining = app.workforce.keepers[0].current.as_ref().unwrap().remaining;
    let wallet = app.wallet;
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(
        restored.workforce.keepers[0]
            .current
            .as_ref()
            .unwrap()
            .remaining,
        remaining
    );
    assert_eq!(restored.wallet, wallet);
    finish(&mut restored);
    assert_eq!(restored.wallet, wallet);
    assert_eq!(restored.workforce.completed, 1);
}

#[test]
fn inspection_records_completion_time_without_changing_the_players_selection() {
    let mut app = game();
    let original = app.sel_hive;
    app.queue_work(0, 0, Work::Inspect);
    assert!(!app.current_hive().obs.seen());
    finish(&mut app);
    assert_eq!(app.current_hive().obs.last.unwrap().tick, app.clock.tick);
    assert_eq!(app.sel_hive, original);
}

#[test]
fn wild_capture_reserves_kit_and_brings_the_colony_home_after_the_return_drive() {
    let mut app = game();
    let home = app.apiaries[0].pos;
    let site = hex::neighbors(home.0, home.1)
        .into_iter()
        .find(|&(x, y)| app.world.get(x, y).is_some())
        .unwrap();
    app.apiaries[0].stores.boxes[0] = 1;
    app.apiaries[0].stores.lids[0] = 1;
    app.apiaries[0].stores.floors[0] = 1;
    let id = app
        .wild
        .hang(site, 800.0, Queen::default(), app.clock.tick, true);
    app.wild.look(app.clock.tick, |_| true);
    app.queue_wild_work(JobKind::Catch(id));
    assert_eq!(app.apiaries[0].stores.boxes[0], 0);
    app.queue_wild_work(JobKind::Catch(id));
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    let before = app.apiaries[0].hives.len();
    for _ in 0..TICKS_PER_DAY * 3 {
        step(&mut app, 1);
        if app.workforce.keepers[0].delivery.is_some() {
            break;
        }
    }
    assert!(app.workforce.keepers[0].delivery.is_some());
    assert_eq!(app.apiaries[0].hives.len(), before);
    assert_eq!(app.apiaries[0].inbound, 1);
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    finish(&mut restored);
    assert_eq!(restored.apiaries[0].hives.len(), before + 1);
    assert_eq!(restored.apiaries[0].inbound, 0);
    let arrived = restored.apiaries[0].hives.last().unwrap();
    let notice = restored.workforce.notices.back().unwrap();
    assert_eq!(notice.target, Some((0, arrived.work_id)));
    assert_ne!(arrived.work_id, 0);
    assert!(notice.message.contains("Foundation is not drawn comb"));
    assert!(notice.message.contains("without food"));
    assert_eq!(arrived.counts.food(), 0);
    assert_eq!(restored.workforce.keepers[0].at, home);
    assert_eq!(
        restored.apiaries[0]
            .hives
            .last()
            .unwrap()
            .forage_gap(restored.clock.tick + 1),
        1
    );
}

#[test]
fn instruments_without_a_gateway_do_not_leak_remote_truth() {
    let mut app = game();
    app.queue_work(0, 0, Work::Install(Instrument::Scale));
    finish(&mut app);
    let h = &app.apiaries[0].hives[0];
    let before = h.obs.sensor.unwrap().food;
    assert_eq!(
        h.obs.food_measured(app.clock.tick, before * 2.0).value(),
        Some(before)
    );
    app.queue_work(0, 0, Work::Install(Instrument::Gateway));
    finish(&mut app);
    assert_eq!(
        app.current_hive()
            .obs
            .food_measured(app.clock.tick, before * 2.0)
            .value(),
        Some(before * 2.0)
    );
}

#[test]
fn quick_records_do_not_reveal_brood_or_queen() {
    let mut app = game();
    app.buy_record_keeping();
    app.queue_work(0, 0, Work::QuickInspect);
    finish(&mut app);
    let obs = &app.current_hive().obs;
    assert!(obs.population(app.clock.tick).value().is_some());
    assert_eq!(obs.brood(app.clock.tick).value(), None);
    assert!(obs.last.is_none());
    assert_eq!(obs.history.len(), 1);
    assert!(obs.history[0].queen.is_none());
    assert!(obs.history[0].brood.is_none());
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    assert!(app.current_hive().obs.history[1].brood.is_some());
}

#[test]
fn queen_marking_is_observed_without_record_keeping_and_survives_saves() {
    let mut app = game();
    app.queue_work(0, 0, Work::MarkQueen);
    finish(&mut app);
    let seen = app.current_hive().obs.last_queen_sighting().unwrap();
    assert!(seen.marked);
    assert_eq!(seen.tick, app.clock.tick);
    assert!(app.current_hive().obs.history.is_empty());
    app.current_hive_mut()
        .requeen(Queen::bought(QueenGrade::Select, 77, seen.tick));
    app.queue_work(0, 0, Work::QuickInspect);
    finish(&mut app);
    assert_eq!(app.current_hive().obs.last_queen_sighting(), Some(seen));
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(
        restored.current_hive().obs.last_queen_sighting(),
        Some(seen)
    );
    for _ in 0..100 {
        restored.clock.advance();
        restored.record_inspection(0, 0, false, 0);
        if restored
            .current_hive()
            .obs
            .last_queen_sighting()
            .unwrap()
            .queen
            .id
            != seen.queen.id
        {
            break;
        }
    }
    let latest = restored.current_hive().obs.last_queen_sighting().unwrap();
    assert_eq!(latest.queen, restored.current_hive().queen);
    assert!(!latest.marked);
}

#[test]
fn instruments_warn_from_quick_readings_without_a_full_inspection() {
    use crate::sim::observation::QuickReading;

    let mut app = game();
    app.clock.tick = (TICKS_PER_DAY / 24) * 12;
    app.workforce.keepers[0].at.0 += 10;
    let tick = app.clock.tick;
    let h = app.current_hive_mut();
    h.obs.quick = Some(QuickReading {
        tick,
        population: 800.0,
        food: 1.0,
    });
    h.obs.scale = true;
    h.obs.managed_instruments = true;
    let mut sensor = h.snapshot(tick);
    sensor.food = 1.0;
    h.obs.sensor = Some(sensor);
    assert!(h.obs.last.is_none());
    app.step_instruments();
    let warning = app.workforce.notices.back().unwrap();
    assert!(warning.message.starts_with("Scale warning:"));
    assert!(matches!(
        warning.follow_up.as_ref().unwrap().work,
        Work::Feed
    ));
    let count = app.workforce.notices.len();
    app.step_instruments();
    assert_eq!(app.workforce.notices.len(), count);
}

#[test]
fn manual_work_precedes_unstarted_standing_orders() {
    let mut app = game();
    let hive = app.work_target(0, 0).unwrap();
    app.enqueue(Assignment {
        apiary: 0,
        hive,
        work: Work::Inspect,
        reserved: None,
        automatic: true,
    })
    .unwrap();
    app.queue_work(0, 0, Work::Feed);
    assert!(matches!(app.workforce.keepers[0].queue[0].work, Work::Feed));
    assert!(app.workforce.keepers[0].queue[1].automatic);
}

#[test]
fn congestion_diagnosis_separates_brood_room_and_inspected_storage() {
    use super::super::staff::Rule;
    use crate::sim::interior::{CELL_UNITS, Cell};

    let mut app = game();
    let h = app.current_hive_mut();
    for f in &mut h.frames {
        f.cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    h.queen_excluder = Some(0);
    assert!(h.add_box_of(true, Material::Pine));
    h.recount();
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    let reading = app.current_hive().obs.last.unwrap();
    assert_eq!(reading.laying_room, 0.0);
    assert!(reading.storage_room.unwrap() > 300.0);
    let notice = app.workforce.notices.back().unwrap();
    assert!(notice.message.contains("extract suitable honey"));
    assert_eq!(reading.crowding.unwrap().excluder_above, Some(0));
    assert!(
        notice.follow_up.is_none(),
        "a super is not a brood-space remedy"
    );
    app.workforce.keepers[0]
        .orders
        .push(StandingOrder::new(Rule::AddSuper));
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert!(app.workforce.keepers[0].queue.is_empty());

    for f in &mut app.current_hive_mut().frames {
        f.cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    app.current_hive_mut().recount();
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert!(
        app.workforce.keepers[0].queue.is_empty(),
        "orders cannot read hidden new congestion"
    );
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    assert_eq!(app.current_hive().obs.last.unwrap().storage_room, Some(0.0));
    assert!(matches!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .follow_up
            .as_ref()
            .unwrap()
            .work,
        Work::AddBox { .. }
    ));
    app.current_apiary_mut().stores.boxes[0] = 2;
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert!(matches!(
        app.workforce.keepers[0].queue[0].work,
        Work::AddBox { .. }
    ));
    finish(&mut app);
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert!(
        app.workforce.keepers[0].queue.is_empty(),
        "do not repeat an expansion from the same old inspection"
    );
    assert_eq!(app.current_apiary().stores.boxes[0], 1);
}

#[test]
fn inspection_alerts_keep_results_but_pause_only_for_new_or_worsening_concerns() {
    let mut app = game();
    app.workforce.pause_on_alert = true;
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::Inspect,
        reserved: None,
        automatic: false,
    };
    for (room, queenright, pause) in [
        (200.0, true, true),
        (180.0, true, false),
        (140.0, true, false),
        (90.0, true, true),
        (90.0, false, true),
        (90.0, false, false),
        (1000.0, true, false),
        (180.0, true, true),
    ] {
        let mut reading = app.current_hive().inspection_snapshot(app.clock.tick);
        reading.laying_room = room;
        reading.storage_room = Some(1000.0);
        reading.queenright = queenright;
        reading.pollen_short = false;
        reading.food = 100_000.0;
        app.current_hive_mut().obs.inspect(reading);
        app.speed = Speed::X4;
        app.work_notice(0, &job, Ok("Inspection result".into()));
        assert_eq!(
            app.speed == Speed::Paused,
            pause,
            "room={room}, queenright={queenright}"
        );
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
    }

    assert_eq!(
        app.workforce.notices.len(),
        8,
        "inspection results must not be discarded"
    );
    for _ in 0..2 {
        app.speed = Speed::X4;
        app.work_notice(0, &job, Err("Manual job failure".into()));
        assert_eq!(app.speed, Speed::Paused, "manual failures always surface");
    }
}

#[test]
fn thermal_inspection_alerts_recur_after_recovery_not_unchanged_warnings_even_after_save() {
    use crate::sim::observation::ThermalObserved;
    let mut app = game();
    app.workforce.pause_on_alert = true;
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::Inspect,
        reserved: None,
        automatic: false,
    };
    for (temperature, brood_present, pause) in [
        (30.0, true, true),
        (30.0, true, false),
        (35.0, true, false),
        (30.0, true, true),
        (40.0, true, true),
        (40.0, true, false),
        (30.0, false, false),
        (40.0, true, true),
    ] {
        app.clock.tick += TICKS_PER_DAY;
        let mut reading = app.current_hive().inspection_snapshot(app.clock.tick);
        reading.laying_room = 1000.0;
        reading.storage_room = Some(1000.0);
        reading.queenright = true;
        reading.pollen_short = false;
        reading.food = 100_000.0;
        reading.thermal = Some(ThermalObserved {
            brood_core: temperature,
            box_air: 5.0,
            brood_present,
        });
        app.current_hive_mut().obs.inspect(reading);
        app.speed = Speed::X4;
        app.work_notice(0, &job, Ok("Thermal inspection result".into()));
        assert_eq!(
            app.speed == Speed::Paused,
            pause,
            "{temperature}, brood {brood_present}"
        );
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
        assert_eq!(
            app.current_hive().obs.last.unwrap().thermal,
            reading.thermal
        );
    }
    assert_eq!(app.workforce.notices.len(), 8);
}

#[test]
fn thermal_full_inspections_record_results_history_and_beliefs_but_quick_checks_do_not_refresh() {
    use crate::sim::interior::Cell;
    let mut app = game();
    app.workforce.record_keeping = true;
    let h = app.current_hive_mut();
    h.frames[0].cells[0] = Cell::Egg { age: 0 };
    h.recount();
    h.brood_temp = 30.0;
    h.hive_temp = 10.0;
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    let recorded = app.current_hive().obs.last.unwrap();
    assert!(recorded.thermal.unwrap().brood_present);
    assert_eq!(app.current_hive().obs.history[0].thermal, recorded.thermal);
    assert_eq!(
        app.workforce.keepers[0].beliefs[0]
            .obs
            .last
            .unwrap()
            .thermal,
        recorded.thermal
    );
    let notice = &app.workforce.notices.back().unwrap().message;
    assert!(notice.contains("brood cold (recorded)"), "{notice}");
    assert!(notice.contains("core 30.0 °C; box air 10.0 °C"), "{notice}");
    assert!(notice.ends_with(&app.current_hive().obs.crowding_summary(app.clock.tick)));
    app.clock.tick += 2 * TICKS_PER_DAY;
    app.current_hive_mut().brood_temp = 40.0;
    app.record_inspection(0, 0, true, 0);
    assert_eq!(app.current_hive().obs.last.unwrap().tick, recorded.tick);
    assert!(
        app.current_hive()
            .obs
            .history
            .last()
            .unwrap()
            .thermal
            .is_none()
    );
    assert!(
        app.current_hive()
            .obs
            .thermal_concerns(app.clock.tick)
            .is_empty()
    );
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(app.current_hive().obs.history[0].thermal, recorded.thermal);
}
#[test]
fn blocked_orders_group_identical_retries_and_recover_after_restocking() {
    use super::super::staff::Rule;
    use crate::sim::interior::{CELL_UNITS, Cell};
    let mut app = game();
    app.workforce.pause_on_alert = true;
    for f in &mut app.current_hive_mut().frames {
        f.cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    app.current_hive_mut().recount();
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    app.workforce.keepers[0]
        .orders
        .push(StandingOrder::new(Rule::AddSuper));
    for attempt in 1..=3 {
        app.speed = Speed::X4;
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        assert_eq!(app.speed == Speed::Paused, attempt == 1);
        let k = &app.workforce.keepers[0];
        assert!(k.queue.is_empty());
        assert_eq!(k.blocked_order.as_ref().unwrap().attempts, attempt);
        let notice = app.workforce.notices.back().unwrap();
        assert!(notice.failed);
        assert_eq!(notice.repeats, attempt - 1);
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
    }
    assert_eq!(app.workforce.notices.len(), 2);
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert!(app.workforce.keepers[0].blocked_order.is_none());
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::AddBox {
            deep: true,
            tier: 0,
        },
        reserved: None,
        automatic: true,
    };
    for reason in ["No woodenware", "Target no longer exists"] {
        app.speed = Speed::X4;
        app.work_notice(0, &job, Err(reason.into()));
        assert_eq!(
            app.speed,
            Speed::Paused,
            "new or changed failures must pause"
        );
    }
}

#[test]
fn staff_use_their_own_beliefs_and_wages_become_debt_when_unpaid() {
    let mut app = game();
    let candidate = app.staff_candidates().remove(0);
    app.hire_keeper(candidate.id);
    assert_eq!(app.workforce.keepers.len(), 2);
    app.queue_work(0, 0, Work::Inspect);
    finish(&mut app);
    assert_eq!(app.workforce.keepers[0].beliefs.len(), 1);
    assert!(app.workforce.keepers[1].beliefs.is_empty());
    app.wallet = 0;
    app.clock.tick = TICKS_PER_DAY;
    app.step_staff();
    assert_eq!(app.arrears, app.workforce.keepers[1].wage);
    app.workforce.keepers[0].orders.push(StandingOrder {
        enabled: true,
        rule: super::super::staff::Rule::InspectStale,
        threshold: 0.0,
        priority: 0,
        cost_cap: 0,
    });
    app.workforce.keepers[1].orders = app.workforce.keepers[0].orders.clone();
    app.clock.tick = app.clock.next_sunrise();
    app.step_staff();
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    assert!(app.workforce.keepers[1].queue.is_empty());
}

#[test]
fn standing_orders_skip_dead_or_migrated_colonies() {
    use crate::sim::interior::Cell;

    for migrate in [false, true] {
        let mut app = game();
        let second = app.current_hive().clone();
        app.apiaries[0].hives.push(second);
        for hi in 0..2 {
            app.queue_work(0, hi, Work::Inspect);
            finish(&mut app);
        }
        let surviving_id = app.apiaries[0].hives[1].work_id;
        if migrate {
            let mut yard = app.apiaries[0].clone();
            yard.pos.0 += 10;
            yard.hives = vec![app.apiaries[0].hives.remove(0)];
            app.apiaries.push(yard);
        } else {
            let h = &mut app.apiaries[0].hives[0];
            h.bees.clear();
            for frame in &mut h.frames {
                frame.cells.fill(Cell::Bare);
            }
            h.recount();
            assert!(h.is_dead());
        }
        app.workforce.keepers[0].orders.push(StandingOrder {
            enabled: true,
            rule: super::super::staff::Rule::InspectStale,
            threshold: 0.0,
            priority: 0,
            cost_cap: 0,
        });
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        let queue = &app.workforce.keepers[0].queue;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].hive, surviving_id);
        assert!(queue[0].automatic);
        assert_eq!(app.workforce.keepers[0].beliefs.len(), 2);
    }
}

#[test]
fn harvest_orders_retire_consumed_or_stale_plans_and_reach_other_work() {
    use super::super::staff::Rule;

    for changed in 0..3 {
        let mut app = harvest_game();
        let first_id = app.apiaries[0].hives[0].work_id;
        let second_id = app.apiaries[0].hives[1].work_id;
        let fi = app.workforce.keepers[0].beliefs[0].harvest_frames[0];
        match changed {
            1 => {
                app.apiaries[0].hives[0].extract_frame(fi);
            }
            2 => {
                app.apiaries[0].hives[0]
                    .lift_box(fi / FRAMES_PER_BOX)
                    .unwrap();
            }
            _ => {}
        }
        let mut other_keeper = app.workforce.keepers[0].clone();
        other_keeper.name = "Other keeper".into();
        app.workforce.keepers.push(other_keeper);
        app.workforce.keepers[0].orders = vec![
            StandingOrder {
                enabled: true,
                rule: Rule::Harvest,
                threshold: 0.0,
                priority: 0,
                cost_cap: 0,
            },
            StandingOrder {
                enabled: true,
                rule: Rule::InspectStale,
                threshold: 0.0,
                priority: 1,
                cost_cap: 0,
            },
        ];
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        assert_eq!(app.workforce.keepers[0].queue[0].hive, first_id);
        finish(&mut app);
        assert_eq!(app.workforce.notices.back().unwrap().failed, changed != 0);
        assert!(
            app.workforce.keepers[0].beliefs[0]
                .harvest_frames
                .is_empty()
        );
        assert_eq!(app.workforce.keepers[1].beliefs[0].harvest_frames, vec![fi]);
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        assert_eq!(app.workforce.keepers[0].queue[0].hive, second_id);
        assert!(matches!(
            app.workforce.keepers[0].queue[0].work,
            Work::Harvest { .. }
        ));
        finish(&mut app);
        assert!(!app.workforce.notices.back().unwrap().failed);
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        assert!(matches!(
            app.workforce.keepers[0].queue[0].work,
            Work::Inspect
        ));
    }
}

#[test]
fn harvest_budgets_limit_reserved_and_consumed_jars_across_saves() {
    use super::super::staff::Rule;

    for payment in [Payment::UpFront, Payment::OnCompletion] {
        for (cap, limit) in [(0, 0), (1, 0), (3, 2), (4, 2)] {
            let mut app = harvest_game();
            app.workforce.payment = payment;
            app.apiaries[0].stores.jars = 100;
            app.apiaries[0]
                .stores
                .add_honey(Honey::Leatherwood, HONEY_PER_JAR);
            app.apiaries[0]
                .stores
                .add_honey(Honey::Clover, HONEY_PER_JAR * 20);
            app.workforce.keepers[0].orders.push(StandingOrder {
                enabled: true,
                rule: Rule::Harvest,
                threshold: 0.0,
                priority: 0,
                cost_cap: cap,
            });
            app.clock.tick = app.clock.next_sunrise();
            app.step_staff();
            let reserved = if payment == Payment::UpFront {
                limit
            } else {
                0
            };
            assert_eq!(app.apiaries[0].stores.jars, 100 - reserved);
            app.workforce.keepers[0].orders[0].cost_cap = 10_000;
            let bytes = app.encode_save().unwrap();
            let mut restored = game();
            restored.apply_snapshot(App::decode_save(&bytes).unwrap());
            let wallet = restored.wallet;
            finish(&mut restored);
            assert!(!restored.workforce.notices.back().unwrap().failed);
            assert_eq!(restored.apiaries[0].stores.jars, 100 - limit);
            assert_eq!(restored.apiaries[0].stores.packed_jars, limit);
            assert!(restored.apiaries[0].stores.honey > 0);
            assert_eq!(restored.wallet, wallet);
        }
    }
}

#[test]
fn legacy_harvest_jobs_keep_manual_packing_but_do_not_invent_automatic_budgets() {
    for automatic in [false, true] {
        let mut app = harvest_game();
        app.apiaries[0].stores.jars = 3;
        app.apiaries[0]
            .stores
            .add_honey(Honey::Clover, HONEY_PER_JAR * 10);
        let job = serde_json::from_value(serde_json::json!({
            "apiary": 0,
            "hive": app.apiaries[0].hives[0].work_id,
            "work": { "Harvest": { "frames": app.workforce.keepers[0].beliefs[0].harvest_frames } },
            "automatic": automatic
        }))
        .unwrap();
        app.enqueue(job).unwrap();
        finish(&mut app);
        assert!(!app.workforce.notices.back().unwrap().failed);
        assert_eq!(
            app.apiaries[0].stores.packed_jars,
            if automatic { 0 } else { 3 }
        );
        assert_eq!(app.apiaries[0].stores.jars, if automatic { 3 } else { 0 });
    }
}

#[test]
fn business_tick_effects_require_frontend_opt_in() {
    for enabled in [false, true] {
        let mut app = game();
        app.business_systems_enabled = enabled;
        app.clock.tick = TICKS_PER_DAY - 1;
        app.apiaries[0].stores.add_honey(Honey::Blend, 1);
        app.apiaries[0].stores.gateway = true;
        app.workforce.keepers[0].wage = 7;
        app.workforce.keepers[0].at.0 += 1;
        app.queue_work(0, 0, Work::Inspect);
        let wallet = app.wallet;
        app.tick();
        assert_eq!(app.wallet, wallet - if enabled { 8 } else { 0 });
        assert_eq!(app.workforce.keepers[0].journey.is_some(), enabled);
        assert_eq!(!app.business.contracts.is_empty(), enabled);
        assert_eq!(app.business.reputation, if enabled { 5 } else { 0 });
    }
}

#[test]
fn terminal_sales_ignore_reputation_even_when_loading_a_gui_save() {
    let mut gui = game();
    gui.business_systems_enabled = true;
    gui.business.reputation = 100;
    gui.apiaries[0].stores.add_jars(Honey::Clover, 1);
    let bytes = gui.encode_save().unwrap();
    let mut terminal = game();
    terminal.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert!(!terminal.business_systems_enabled);
    let wallet = terminal.wallet;
    let price = terminal.market.jar * Honey::Clover.price_mul();
    terminal.sell_packed_jars();
    gui.sell_packed_jars();
    assert_eq!(terminal.wallet, wallet + price.round() as u64);
    assert_eq!(
        gui.wallet,
        wallet + (price * crate::app::business::RETAIL_PRICE_FACTOR * 1.2).round() as u64
    );
    assert_eq!(terminal.business.jars_sold, 0);
    assert!(!terminal.business.varietal_sold);
    assert_eq!(gui.business.jars_sold, 1);
    assert!(gui.business.varietal_sold);
}

#[test]
fn contracts_consume_unreserved_honey_once_and_do_not_pay_twice() {
    use super::super::business::{Contract, ContractKind, ContractState};
    let mut app = game();
    let units = HONEY_PER_JAR * 2;
    app.apiaries[0].stores.add_honey(Honey::Clover, units);
    app.apiaries[0].stores.jars = 2;
    app.queue_work(0, 0, Work::Pack);
    app.business.contracts.push(Contract {
        id: 1,
        kind: ContractKind::Honey {
            variety: Honey::Clover,
            units,
        },
        deadline: app.clock.tick + TICKS_PER_DAY,
        reward: 500,
        reputation: 3,
        state: ContractState::Offered,
    });
    app.accept_contract(1);
    let wallet = app.wallet;
    assert_eq!(app.deliverable_honey(Honey::Clover), 0);
    app.deliver_contract(1);
    assert_eq!(app.business.contracts[0].state, ContractState::Active);
    assert_eq!(app.wallet, wallet);
    app.edit_work_queue(0, 0, None);
    let mut other_yard = app.apiaries[0].clone();
    other_yard.hives.clear();
    other_yard.stores = Default::default();
    app.apiaries[0].stores.take_honey(Honey::Clover, units / 2);
    other_yard.stores.add_honey(Honey::Clover, units / 2);
    other_yard.stores.add_honey(Honey::Blend, units);
    app.apiaries.push(other_yard);
    assert_eq!(app.deliverable_honey(Honey::Clover), u64::from(units));
    app.deliver_contract(1);
    app.deliver_contract(1);
    assert_eq!(app.wallet, wallet + 500);
    assert_eq!(app.apiaries[0].stores.honey_of(Honey::Clover), 0);
    assert_eq!(app.apiaries[1].stores.honey_of(Honey::Clover), 0);
    assert_eq!(app.deliverable_honey(Honey::Blend), u64::from(units));
    assert_eq!(app.business.reputation, 3);
}

#[test]
fn missing_an_accepted_deadline_costs_reputation_only_once() {
    use super::super::business::{Contract, ContractKind, ContractState};
    let mut app = game();
    app.business.reputation = 10;
    app.business.next_id = 1;
    app.business.contracts.push(Contract {
        id: 1,
        kind: ContractKind::Honey {
            variety: Honey::Blend,
            units: 100,
        },
        deadline: app.clock.tick,
        reward: 500,
        reputation: 3,
        state: ContractState::Active,
    });
    app.step_business();
    app.step_business();
    assert_eq!(app.business.reputation, 7);
    assert_eq!(app.business.contracts[0].state, ContractState::Failed);
    let bytes = app.encode_save().unwrap();
    let mut restored = game();
    restored.apply_snapshot(App::decode_save(&bytes).unwrap());
    restored.step_business();
    assert_eq!(restored.business.reputation, 7);
}

#[test]
fn pollination_requires_real_bloom_and_pays_only_after_the_required_service() {
    use super::super::business::{Contract, ContractKind, ContractState};
    let mut app = game();
    let home = app.apiaries[0].pos;
    let nearby = app.world.flora_near(home, 32)[0];
    let mut patch = *app.world.flowers(nearby.0, nearby.1).unwrap();
    patch.species = Species::AppleBlossom;
    app.world.set_flowers(home.0, home.1, patch);
    let bee = app.apiaries[0].hives[0].bees[0].clone();
    app.apiaries[0].hives[0].bees.resize(800, bee);
    app.business.next_id = 1;
    app.business.contracts.push(Contract {
        id: 1,
        kind: ContractKind::Pollination {
            at: home,
            strong_hives: 1,
            worked: TICKS_PER_DAY / 2 - 1,
        },
        deadline: app.clock.tick + 10 * TICKS_PER_DAY,
        reward: 300,
        reputation: 3,
        state: ContractState::Active,
    });
    let wallet = app.wallet;
    app.clock.tick = app.clock.next_dusk();
    app.step_business();
    assert_eq!(app.wallet, wallet);
    assert_eq!(app.business.contracts[0].state, ContractState::Active);
    app.clock.tick = app.clock.next_sunrise();
    app.step_business();
    assert_eq!(app.business.contracts[0].state, ContractState::Completed);
    assert_eq!(app.wallet, wallet + 300);
    app.step_business();
    assert_eq!(app.wallet, wallet + 300);
}

use super::*;

fn job(app: &mut App, work: Work) -> Assignment {
    Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work,
        reserved: None,
        automatic: false,
    }
}

#[test]
fn upgrades_require_explicit_planning_and_use_only_the_planned_yard() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let planned = job(&mut app, Work::Upgrade);
    let before = app.encode_save().unwrap();
    let r = app.work_readiness(&planned);
    assert!(!r.ready());
    assert!(r.can_queue_later);
    assert!(r.changes.is_empty());
    assert_eq!(
        before,
        app.encode_save().unwrap(),
        "preview must not mutate state"
    );
    assert!(app.enqueue(planned.clone()).is_err());
    app.enqueue_for_later(planned.clone()).unwrap();
    let held = app.workforce.keepers[0].queue[0].reserved.as_ref().unwrap();
    assert_eq!(held.boxes, [0; N_TIERS]);
    assert_eq!(held.cash, 0);

    let other = app.current_apiary().clone();
    app.apiaries.push(other);
    app.apiaries[1].stores.boxes[N_TIERS - 1] = 1;
    app.sel_apiary = 1;
    assert!(!app.work_readiness(&planned).ready());
    app.apiaries[0].stores.boxes[N_TIERS - 1] = 1;
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.apiaries[0].hives[0].box_material(0).tier(), N_TIERS - 1);
    assert_eq!(app.apiaries[1].stores.boxes[N_TIERS - 1], 1);
    assert_eq!(app.sel_apiary, 1);
}

#[test]
fn upgrades_distinguish_depth_tier_and_displaced_cascade_reservations() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let planned = job(&mut app, Work::Upgrade);
    app.current_apiary_mut().stores.boxes[0] = 5;
    app.current_apiary_mut().stores.half_boxes[N_TIERS - 1] = 5;
    assert!(!app.work_readiness(&planned).ready());
    let h = app.current_hive_mut();
    h.floor = Material::from_tier(N_TIERS - 1);
    h.lid = Material::from_tier(N_TIERS - 1);
    h.set_box_material(0, Material::from_tier(N_TIERS - 1));
    let r = app.work_readiness(&planned);
    assert!(!r.ready());
    assert!(!r.can_queue_later);
    assert!(!r.blocked.is_empty());
    assert!(r.missing.is_empty());
    assert!(app.enqueue_for_later(planned.clone()).is_err());

    app.current_hive_mut()
        .set_box_material(0, Material::from_tier(1));
    assert!(app.current_hive_mut().add_box_of(true, Material::Pine));
    app.current_apiary_mut().stores.boxes[N_TIERS - 1] = 1;
    let expected = app.work_readiness(&planned);
    assert_eq!(expected.changes.len(), 2);
    app.enqueue(planned.clone()).unwrap();
    let queued = app.workforce.keepers[0].queue[0].clone();
    assert_eq!(queued.reserved.as_ref().unwrap().boxes, [0, 0, 1]);
    assert!(
        app.work_readiness(&queued).ready(),
        "own reservation remains usable"
    );
    assert!(
        !app.work_readiness(&planned).ready(),
        "another job cannot double-book it"
    );
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.current_hive().box_material(0).tier(), N_TIERS - 1);
    assert_eq!(app.current_hive().box_material(1).tier(), 1);
    assert_eq!(app.current_apiary().stores.boxes[0], 6);
    assert_eq!(app.current_apiary().stores.half_boxes[N_TIERS - 1], 5);
}

#[test]
fn known_unready_start_fails_without_onsite_time_and_preserves_alerts() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let planned = job(&mut app, Work::Upgrade);
    app.enqueue_for_later(planned).unwrap();
    let worked = app.workforce.keepers[0].worked;
    app.speed = Speed::X4;
    app.workforce.pause_on_alert = true;
    step(&mut app, 1);
    assert!(app.workforce.keepers[0].queue.is_empty());
    assert!(app.workforce.keepers[0].current.is_none());
    assert_eq!(app.workforce.keepers[0].worked, worked);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.speed, Speed::Paused);
}

#[test]
fn add_box_future_stock_requires_explicit_pay_later_and_execution_rechecks() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let planned = job(
        &mut app,
        Work::AddBox {
            deep: true,
            tier: 0,
        },
    );
    assert!(!app.work_readiness(&planned).can_queue_later);
    assert!(app.enqueue_for_later(planned.clone()).is_err());
    app.workforce.payment = Payment::OnCompletion;
    assert!(app.work_readiness(&planned).can_queue_later);
    assert!(app.enqueue(planned.clone()).is_err());
    app.enqueue_for_later(planned).unwrap();
    assert!(app.workforce.keepers[0].queue[0].reserved.is_none());
    app.current_apiary_mut().stores.boxes[0] = 1;
    step(&mut app, 1);
    assert!(app.workforce.keepers[0].current.is_some());
    app.current_apiary_mut().stores.boxes[0] = 0;
    let boxes = app.current_hive().boxes();
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.current_hive().boxes(), boxes);
}

#[test]
fn cancelled_or_departed_upgrade_refunds_once_without_retargeting() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    app.current_apiary_mut().stores.boxes[N_TIERS - 1] = 1;
    let planned = job(&mut app, Work::Upgrade);
    app.enqueue(planned.clone()).unwrap();
    app.edit_work_queue(0, 0, None);
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.current_apiary().stores.boxes[N_TIERS - 1], 1);
    app.enqueue(planned).unwrap();
    app.current_apiary_mut().hives.clear();
    step(&mut app, 1);
    assert_eq!(app.current_apiary().stores.boxes[N_TIERS - 1], 1);
    assert!(app.workforce.notices.back().unwrap().failed);
    app.queue_work(0, 0, Work::Upgrade);
    assert!(app.workforce.keepers[0].queue.is_empty());
}

#[test]
fn packing_reserves_real_honey_and_jars_and_missing_extractor_is_known() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let pack = job(&mut app, Work::Pack);
    assert!(app.enqueue(pack.clone()).is_err());
    assert!(app.enqueue_for_later(pack.clone()).is_err());
    app.workforce.payment = Payment::OnCompletion;
    app.enqueue_for_later(pack).unwrap();
    app.current_apiary_mut().stores.jars = 2;
    app.current_apiary_mut()
        .stores
        .add_honey(Honey::Blend, HONEY_PER_JAR * 2);
    finish(&mut app);
    assert_eq!(app.current_apiary().stores.packed_jars, 2);
    app.workforce.payment = Payment::UpFront;
    app.current_apiary_mut().stores.jars = 1;
    app.current_apiary_mut()
        .stores
        .add_honey(Honey::Blend, HONEY_PER_JAR);
    let pack = job(&mut app, Work::Pack);
    app.enqueue(pack.clone()).unwrap();
    let queued = app.workforce.keepers[0].queue[0].clone();
    assert!(app.work_readiness(&queued).ready());
    assert!(!app.work_readiness(&pack).ready());
    assert_eq!(app.current_apiary().stores.honey, 0);
    assert_eq!(app.current_apiary().stores.jars, 0);
    finish(&mut app);
    assert_eq!(app.current_apiary().stores.packed_jars, 3);
    let harvest = job(
        &mut app,
        Work::Harvest {
            frames: vec![0],
            max_jars: Some(0),
        },
    );
    let r = app.work_readiness(&harvest);
    assert!(!r.ready());
    assert!(!r.inspection_required.is_empty());
    assert!(app.enqueue(harvest.clone()).is_err());
    app.enqueue_for_later(harvest).unwrap();
    let worked = app.workforce.keepers[0].worked;
    step(&mut app, 1);
    assert_eq!(app.workforce.keepers[0].worked, worked);
    assert!(app.workforce.notices.back().unwrap().failed);
}

#[test]
fn duplicate_install_at_start_refunds_cash_without_onsite_work() {
    let mut app = game();
    let wallet = app.wallet;
    let install = job(&mut app, Work::Install(Instrument::Scale));
    app.enqueue(install.clone()).unwrap();
    app.enqueue(install.clone()).unwrap();
    finish(&mut app);
    let worked = app.workforce.keepers[0].worked;
    step(&mut app, 1);
    assert_eq!(app.workforce.keepers[0].worked, worked);
    assert_eq!(app.wallet, wallet - Instrument::Scale.cost());
    assert!(app.workforce.notices.back().unwrap().failed);
    assert!(app.enqueue(install).is_err());
}

#[test]
fn empty_yard_actions_and_legacy_empty_upgrade_reservation_are_safe() {
    let mut app = game();
    app.current_apiary_mut().stores = Stores::default();
    let mut legacy = job(&mut app, Work::Upgrade);
    legacy.reserved = Some(Reservation::default());
    app.workforce.keepers[0].queue.push_back(legacy);
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    let worked = app.workforce.keepers[0].worked;
    step(&mut app, 1);
    assert_eq!(app.workforce.keepers[0].worked, worked);
    assert!(app.workforce.notices.back().unwrap().failed);
    app.apiaries[0].hives.clear();
    app.queue_work(0, 0, Work::Pack);
    assert!(app.workforce.keepers[0].queue.is_empty());
    app.queue_work(0, 0, Work::Install(Instrument::Gateway));
    finish(&mut app);
    assert!(app.apiaries[0].stores.gateway);
    assert!(!app.workforce.notices.back().unwrap().failed);
}

#[test]
fn swarm_syrup_space_failure_is_distinct_from_purchase_failure() {
    let mut app = game();
    let home = app.current_apiary().pos;
    app.apiaries[0].hives[0] =
        Hive::from_swarm(home, app.clock.tick, 800, Queen::default(), &mut app.rng);
    let planned = job(&mut app, Work::Feed);
    let r = app.work_readiness(&planned);
    assert!(r.ready(), "do not disable from hidden biological state");
    assert!(!r.inspection_required.is_empty());
    let wallet = app.wallet;
    app.enqueue(planned.clone()).unwrap();
    finish(&mut app);
    assert!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .message
            .contains("drawn comb")
    );
    assert_eq!(app.wallet, wallet);
    assert_eq!(app.current_hive().counts.food(), 0);
    app.wallet = 0;
    app.workforce.payment = Payment::OnCompletion;
    app.enqueue(planned).unwrap();
    finish(&mut app);
    assert!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .message
            .contains("Not enough money")
    );
}

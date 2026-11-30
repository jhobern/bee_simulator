use super::*;
use crate::app::keepers::{ActiveWork, Journey, Payment};
use crate::sim::observation::Snapshot;

fn game() -> App {
    let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
    app.clock.tick = app.clock.next_sunrise();
    let hive = app.work_target(0, 0).unwrap();
    app.workforce.keepers[0].beliefs.push(Belief {
        hive,
        apiary: 0,
        obs: Observation {
            last: Some(Snapshot {
                tick: app.clock.tick,
                population: 1000.0,
                food: 0.0,
                brood: 100.0,
                laying_room: 10.0,
                storage_room: Some(0.0),
                queenright: true,
                pollen_short: false,
                crowding: None,
                thermal: None,
            }),
            ..Default::default()
        },
        harvest_frames: Vec::new(),
    });
    app
}

fn add_order(app: &mut App, rule: Rule) {
    let mut order = StandingOrder::new(rule);
    if rule == Rule::InspectStale {
        order.threshold = 0.0;
    }
    app.workforce.keepers[0].orders.push(order);
}

fn evaluate(app: &App) -> OrderEvaluation {
    app.standing_order_evaluation(0, app.clock.tick)
}

fn explanations(e: &OrderEvaluation) -> String {
    e.rules
        .iter()
        .flat_map(|r| &r.explanation)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn preview_is_read_only_and_scheduler_uses_same_first_match() {
    let mut app = game();
    add_order(&mut app, Rule::FeedLow);
    add_order(&mut app, Rule::InspectStale);
    let before = app.encode_save().unwrap();
    let preview = evaluate(&app);
    for _ in 0..3 {
        let _ = app.standing_order_evaluation(0, app.clock.next_sunrise());
    }
    assert_eq!(before, app.encode_save().unwrap());
    assert!(explanations(&preview).contains("earlier rule matched"));
    assert!(explanations(&preview).contains("own inspection 0.0 game-days old"));
    let candidate = preview.candidate.unwrap();
    app.step_staff();
    let queue = &app.workforce.keepers[0].queue;
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].work, candidate.work);
    assert_eq!(queue[0].hive, candidate.hive);
    assert!(queue[0].automatic);
}

#[test]
fn separate_keeper_beliefs_and_station_limit_the_candidates() {
    let mut app = game();
    add_order(&mut app, Rule::FeedLow);
    add_order(&mut app, Rule::InspectStale);
    let mut other = app.workforce.keepers[0].clone();
    other.beliefs[0].obs.last.as_mut().unwrap().food = 100_000.0;
    app.workforce.keepers.push(other);
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Feed);
    assert_eq!(
        app.standing_order_evaluation(1, app.clock.tick)
            .candidate
            .unwrap()
            .work,
        Work::Inspect
    );
    app.current_hive_mut().obs = Observation::default();
    app.step_staff();
    assert_eq!(app.workforce.keepers[0].queue[0].work, Work::Feed);
    assert_eq!(app.workforce.keepers[1].queue[0].work, Work::Inspect);
    app.workforce.keepers[1].queue.clear();
    app.workforce.keepers[1].station = 1;
    assert!(
        app.standing_order_evaluation(1, app.clock.tick)
            .candidate
            .is_none()
    );
}

#[test]
fn empty_beliefs_unassigned_hire_and_empty_yard_do_not_invent_work() {
    let mut app = game();
    app.workforce.keepers[0].beliefs.clear();
    add_order(&mut app, Rule::InspectStale);
    assert!(evaluate(&app).candidate.is_none());
    assert!(explanations(&evaluate(&app)).contains("manual inspection"));
    let candidate = app.staff_candidates()[0].id;
    app.hire_keeper(candidate);
    assert_eq!(app.workforce.keepers.len(), 2);
    assert!(
        app.standing_order_evaluation(1, app.clock.tick)
            .rules
            .is_empty()
    );
    app.apiaries[0].hives.clear();
    app.step_staff();
    assert!(app.workforce.keepers.iter().all(|k| k.queue.is_empty()));
}

#[test]
fn busy_at_dawn_skips_queue_work_and_travel_without_rescheduling_later() {
    for state in 0..3 {
        let mut app = game();
        add_order(&mut app, Rule::FeedLow);
        let job = Assignment {
            apiary: 0,
            hive: app.work_target(0, 0).unwrap(),
            work: Work::Inspect,
            reserved: None,
            automatic: false,
        };
        match state {
            0 => app.workforce.keepers[0].queue.push_back(job),
            1 => {
                app.workforce.keepers[0].current = Some(ActiveWork {
                    assignment: job,
                    remaining: 1,
                    total: 1,
                })
            }
            _ => {
                app.workforce.keepers[0].journey = Some(Journey {
                    from: (0, 0),
                    to: (1, 1),
                    remaining: 1,
                    total: 1,
                })
            }
        }
        assert!(evaluate(&app).busy);
        let before = app.encode_save().unwrap();
        app.step_staff();
        assert_eq!(before, app.encode_save().unwrap());
        let keeper = &mut app.workforce.keepers[0];
        keeper.queue.clear();
        keeper.current = None;
        keeper.journey = None;
        app.clock.tick += 1;
        app.step_staff();
        assert!(app.workforce.keepers[0].queue.is_empty());
        app.clock.tick = app.clock.next_sunrise();
        app.step_staff();
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    }
}

#[test]
fn blocked_top_order_does_not_fall_through_and_restocking_recovers() {
    let mut app = game();
    app.current_apiary_mut().stores.boxes[0] = 0;
    add_order(&mut app, Rule::AddSuper);
    add_order(&mut app, Rule::InspectStale);
    let preview = evaluate(&app);
    assert!(matches!(
        preview.candidate.unwrap().work,
        Work::AddBox { .. }
    ));
    assert!(preview.blocked.is_some());
    app.step_staff();
    assert!(app.workforce.keepers[0].queue.is_empty());
    assert!(app.workforce.notices.back().unwrap().failed);
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.clock.tick = app.clock.next_sunrise();
    assert!(evaluate(&app).blocked.is_none());
    app.step_staff();
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    assert!(matches!(
        app.workforce.keepers[0].queue[0].work,
        Work::AddBox { .. }
    ));
}

#[test]
fn ties_reorder_priority_and_threshold_edits_change_the_first_match() {
    let mut app = game();
    add_order(&mut app, Rule::FeedLow);
    add_order(&mut app, Rule::InspectStale);
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Feed);
    app.workforce.keepers[0].orders.swap(0, 1);
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Inspect);
    app.workforce.keepers[0].orders[1].priority = 0;
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Feed);
    app.workforce.keepers[0].orders[1].threshold = 0.0;
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Inspect);
    app.workforce.keepers[0].orders[1].threshold = 1.0;
    app.workforce.keepers[0].orders[1].cost_cap = FEED_COST - 1;
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Inspect);
    app.workforce.keepers[0].orders[0].threshold = 1.0;
    assert!(evaluate(&app).candidate.is_none());
    app.clock.tick += TICKS_PER_DAY;
    assert_eq!(evaluate(&app).candidate.unwrap().work, Work::Inspect);
    app.workforce.keepers[0].orders[0].enabled = false;
    assert!(evaluate(&app).candidate.is_none());
}

#[test]
fn manual_queue_precedes_automatic_and_preview_reports_busy() {
    let mut app = game();
    add_order(&mut app, Rule::FeedLow);
    app.step_staff();
    app.queue_work(0, 0, Work::Inspect);
    assert_eq!(app.workforce.keepers[0].queue[0].work, Work::Inspect);
    assert!(!app.workforce.keepers[0].queue[0].automatic);
    assert!(app.workforce.keepers[0].queue[1].automatic);
    assert!(evaluate(&app).busy);
}

#[test]
fn feed_cash_blocker_respects_payment_mode() {
    let mut app = game();
    add_order(&mut app, Rule::FeedLow);
    app.wallet = 0;
    assert!(evaluate(&app).blocked.unwrap().contains("pay up front"));
    app.step_staff();
    assert!(app.workforce.keepers[0].queue.is_empty());
    app.workforce.payment = Payment::OnCompletion;
    assert!(evaluate(&app).blocked.is_none());
    app.step_staff();
    assert_eq!(app.workforce.keepers[0].queue.len(), 1);
}

#[test]
fn colony_record_order_is_the_tie_breaker_and_missing_targets_are_skipped() {
    let mut app = game();
    let mut hive = app.current_hive().clone();
    hive.work_id = 0;
    app.apiaries[0].hives.push(hive);
    let second_id = app.work_target(0, 1).unwrap();
    let mut second = app.workforce.keepers[0].beliefs[0].clone();
    second.hive = second_id;
    app.workforce.keepers[0].beliefs.push(second);
    add_order(&mut app, Rule::InspectStale);
    assert_ne!(evaluate(&app).candidate.unwrap().hive, second_id);
    app.workforce.keepers[0].beliefs.swap(0, 1);
    assert_eq!(evaluate(&app).candidate.unwrap().hive, second_id);
    app.apiaries[0].hives.remove(1);
    assert_ne!(evaluate(&app).candidate.unwrap().hive, second_id);
    assert!(explanations(&evaluate(&app)).contains("skipped"));
}

#[test]
fn harvest_records_threshold_and_first_box_exclusion_without_live_refresh() {
    use crate::sim::interior::{CELL_UNITS, Cell, FRAMES_PER_BOX};
    let mut app = game();
    let h = app.current_hive_mut();
    h.add_box_of(true, Material::Pine);
    h.frames[0].cells.fill(Cell::CappedHoney(CELL_UNITS));
    for (fi, above) in [(FRAMES_PER_BOX, true), (FRAMES_PER_BOX + 1, false)] {
        let cells = &mut h.frames[fi].cells;
        cells.fill(Cell::Comb);
        let n = (cells.len() * 4).div_ceil(5) - usize::from(!above);
        cells[..n].fill(Cell::CappedHoney(CELL_UNITS));
    }
    let job = Assignment {
        apiary: 0,
        hive: app.work_target(0, 0).unwrap(),
        work: Work::Inspect,
        reserved: None,
        automatic: false,
    };
    app.remember_work(0, &job);
    assert_eq!(
        app.workforce.keepers[0].beliefs[0].harvest_frames,
        vec![FRAMES_PER_BOX]
    );
    app.current_hive_mut().frames[FRAMES_PER_BOX]
        .cells
        .fill(Cell::Comb);
    add_order(&mut app, Rule::Harvest);
    let preview = evaluate(&app);
    assert!(explanations(&preview).contains("80% capped cells"));
    assert!(
        matches!(preview.candidate.unwrap().work, Work::Harvest { frames, .. } if frames == vec![FRAMES_PER_BOX])
    );
}

#[test]
fn dismissal_preserves_selected_keeper_identity_and_handles_selected_dismissal() {
    let mut app = game();
    for name in ["First", "Selected", "Last"] {
        let mut keeper = Workforce::new((0, 0), 0).keepers.remove(0);
        keeper.name = name.into();
        app.workforce.keepers.push(keeper);
    }
    app.workforce.selected = 2;
    app.dismiss_keeper(1);
    assert_eq!(
        app.workforce.keepers[app.workforce.selected].name,
        "Selected"
    );
    app.dismiss_keeper(app.workforce.selected);
    assert_eq!(app.workforce.selected, 0);
    assert!(
        app.standing_order_evaluation(app.workforce.selected, app.clock.tick)
            .candidate
            .is_none()
    );
}

#[test]
fn another_keepers_storage_work_blocks_harvest_preview_and_scheduler() {
    use crate::sim::interior::{CELL_UNITS, Cell, FRAMES_PER_BOX};

    let mut app = game();
    app.current_hive_mut().add_box_of(true, Material::Pine);
    app.current_hive_mut().frames[FRAMES_PER_BOX]
        .cells
        .fill(Cell::CappedHoney(CELL_UNITS));
    app.current_apiary_mut().stores.extractor = true;
    app.workforce.keepers[0].beliefs[0].harvest_frames = vec![FRAMES_PER_BOX];
    add_order(&mut app, Rule::Harvest);
    add_order(&mut app, Rule::InspectStale);
    app.workforce.keepers.push(
        Workforce::new(app.apiaries[0].pos, app.clock.tick)
            .keepers
            .remove(0),
    );
    app.workforce.selected = 1;
    app.queue_store_frame(0, 0, FRAMES_PER_BOX);
    assert_eq!(app.workforce.keepers[1].queue.len(), 1);
    app.workforce.selected = 0;

    let before = app.encode_save().unwrap();
    let preview = evaluate(&app);
    assert!(!preview.busy);
    let candidate = preview.candidate.as_ref().unwrap();
    assert!(matches!(candidate.work, Work::Harvest { .. }));
    assert!(app.work_readiness(candidate).ready());
    let why = preview
        .blocked
        .as_ref()
        .expect("pending storage blocks harvest");
    assert!(why.contains("conflicting"));
    assert!(explanations(&preview).contains("earlier rule matched"));
    assert_eq!(before, app.encode_save().unwrap());
    assert_eq!(app.enqueue(candidate.clone()).unwrap_err(), *why);
    assert_eq!(before, app.encode_save().unwrap());

    app.step_staff();
    assert!(app.workforce.keepers[0].queue.is_empty());
    assert_eq!(app.workforce.keepers[1].queue.len(), 1);
    assert!(app.workforce.notices.back().unwrap().message.contains(why));
    assert!(app.workforce.notices.back().unwrap().failed);
}

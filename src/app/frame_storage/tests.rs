use super::*;
use crate::pollen::Source;
use crate::sim::interior::{CELL_UNITS, FRAMES_PER_BOX, Gain};

fn game() -> App {
    let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
    app.clock.tick = TICKS_PER_DAY / 2;
    app.current_hive_mut().frames[1] = Frame::new();
    app.current_hive_mut().queen_frame = 0;
    app.current_hive_mut().recount();
    app
}

fn finish(app: &mut App) {
    let completed = app.workforce.completed;
    for _ in 0..TICKS_PER_DAY * 5 {
        app.clock.advance();
        app.step_keepers();
        if app.workforce.completed > completed {
            return;
        }
    }
    panic!("keeper did not finish");
}

fn mixed_frame(rows: usize) -> Frame {
    let mut f = Frame::with_rows(rows);
    f.cells.fill(Cell::Comb);
    f.rebuild_bits();
    f.set_at_from(0, Cell::Honey(CELL_UNITS), Gain::From(Source::Patty));
    f.set_at_from(1, Cell::CappedHoney(CELL_UNITS), Gain::Unknown);
    f.set_at_from(2, Cell::Nectar(CELL_UNITS), Gain::From(Source::Patty));
    f.set_at(3, Cell::Syrup(CELL_UNITS));
    f.set_at(4, Cell::Pollen(CELL_UNITS));
    f.set_pollen(4, Some(Source::Patty));
    f.set_at(5, Cell::BeeBread(CELL_UNITS));
    f.set_pollen(5, Some(Source::Patty));
    f.seed_cocoons(6, 12);
    f
}

fn assert_contents(a: &Frame, b: &Frame) {
    assert_eq!(a.id, b.id);
    assert_eq!(a.rows, b.rows);
    assert_eq!(a.cells, b.cells);
    assert_eq!(a.cocoons, b.cocoons);
    assert_eq!(a.pollen, b.pollen);
    assert_eq!(a.honey_mix, b.honey_mix);
}

fn store(app: &mut App) -> u64 {
    app.queue_store_frame(0, 0, 1);
    finish(app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    app.apiaries[0].stores.frames.last().unwrap().id
}

#[test]
fn discard_is_immediate_destructive_and_persistent_without_refund() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    let id = store(&mut app);
    let keep = store(&mut app);
    app.apiaries[0].hives.clear();
    let wallet = app.wallet;
    let tick = app.clock.tick;
    let workforce = serde_json::to_value(&app.workforce).unwrap();
    let mut expected_stores = serde_json::to_value(&app.apiaries[0].stores).unwrap();
    expected_stores["frames"].as_array_mut().unwrap().remove(0);
    app.last_saved_tick = tick;

    app.discard_stored_frame(0, id);

    assert_eq!(app.clock.tick, tick);
    assert_eq!(app.wallet, wallet);
    assert_eq!(serde_json::to_value(&app.workforce).unwrap(), workforce);
    assert_eq!(
        serde_json::to_value(&app.apiaries[0].stores).unwrap(),
        expected_stores
    );
    assert_eq!(app.last_saved_tick, u64::MAX);
    let bytes = app.encode_save().unwrap();
    let mut loaded = game();
    loaded.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(loaded.apiaries[0].stores.frames.len(), 1);
    assert_eq!(loaded.apiaries[0].stores.frames[0].id, keep);
}

#[test]
fn discard_rechecks_every_keepers_queued_and_running_reservations() {
    for restore in [false, true] {
        for running in [false, true] {
            let mut app = game();
            app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
            let id = store(&mut app);
            let second = app.workforce.keepers[0].clone();
            app.workforce.keepers.push(second);
            app.workforce.selected = 1;
            if restore {
                app.queue_restore_frame(0, 0, 1, id);
            } else {
                app.apiaries[0].stores.extractor = true;
                app.queue_extract_stored(0, id);
            }
            assert_eq!(app.workforce.keepers[1].queue.len(), 1);
            if running {
                app.step_keepers();
                assert!(app.workforce.keepers[1].current.is_some());
            }
            app.workforce.selected = 0;
            let before = app.apiaries[0].stores.frames[0].frame.clone();
            app.discard_stored_frame(0, id);
            assert_contents(&app.apiaries[0].stores.frames[0].frame, &before);
            assert!(
                app.toast_message()
                    .unwrap()
                    .contains("reserved by a keeper")
            );
            if running {
                app.cancel_work(1);
            } else {
                app.edit_work_queue(1, 0, None);
            }
            app.discard_stored_frame(0, id);
            assert!(app.apiaries[0].stores.frames.is_empty());
        }
    }
}

#[test]
fn stale_discard_never_removes_another_stored_frame() {
    let mut app = game();
    let id = store(&mut app);
    for (yard, missing) in [(0, id + 1), (usize::MAX, id)] {
        app.discard_stored_frame(yard, missing);
        assert_eq!(app.apiaries[0].stores.frames[0].id, id);
        assert!(
            app.toast_message()
                .unwrap()
                .contains("no longer at this yard")
        );
    }
}

#[test]
fn mixed_food_round_trip_preserves_comb_and_consumes_free_blank() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    let wallet = app.wallet;
    let equipment = app.apiaries[0].stores.boxes;
    app.queue_store_frame(0, 0, 1);
    let before = app.current_hive().frames[1].clone();
    finish(&mut app);
    let stored = &app.apiaries[0].stores.frames[0];
    assert_contents(&stored.frame, &before);
    assert!(pristine(&app.current_hive().frames[1]));
    assert_eq!(app.current_hive().frames[1].id, 0);
    assert_eq!(app.wallet, wallet);
    assert_eq!(app.apiaries[0].stores.boxes, equipment);
    let id = stored.id;
    app.queue_restore_frame(0, 0, 1, id);
    finish(&mut app);
    assert!(app.apiaries[0].stores.frames.is_empty());
    assert_contents(&app.current_hive().frames[1], &before);
    assert_eq!(app.wallet, wallet);
}

#[test]
fn protected_food_does_not_tick_and_storage_does_not_feed_colony() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    app.current_hive_mut().recount();
    let food = app.current_hive().counts.food();
    store(&mut app);
    assert_eq!(
        app.current_hive().counts.food(),
        food - (4.0 * CELL_UNITS).round() as u32
    );
    let before = app.apiaries[0].stores.frames[0].frame.clone();
    app.speed = Speed::X1;
    for _ in 0..30 {
        app.tick();
    }
    assert_contents(&app.apiaries[0].stores.frames[0].frame, &before);
}

#[test]
fn brood_and_queen_rejected_at_queue_and_completion_atomically() {
    for cell in [
        Cell::Egg { age: 1 },
        Cell::Larva { age: 1 },
        Cell::Capped { age: 1 },
    ] {
        let mut app = game();
        app.current_hive_mut().frames[1].set_at(0, cell);
        assert!(app.frame_storage_check(0, 0, 1).is_err());
        app.queue_store_frame(0, 0, 1);
        assert!(!app.workforce.keepers[0].busy());
        app.current_hive_mut().frames[1].set_at(0, Cell::Comb);
        app.queue_store_frame(0, 0, 1);
        app.current_hive_mut().frames[1].set_at(0, cell);
        let before = app.current_hive().frames[1].clone();
        finish(&mut app);
        assert!(app.workforce.notices.back().unwrap().failed);
        assert!(app.apiaries[0].stores.frames.is_empty());
        assert_contents(&app.current_hive().frames[1], &before);
    }
    let mut app = game();
    app.current_hive_mut().queen_frame = 1;
    app.queue_store_frame(0, 0, 1);
    assert!(!app.workforce.keepers[0].busy());
    app.current_hive_mut().queen_frame = 0;
    app.queue_store_frame(0, 0, 1);
    app.current_hive_mut().queen_frame = 1;
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert!(app.apiaries[0].stores.frames.is_empty());
}

#[test]
fn restoring_swaps_developed_frame_and_never_erases_history() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    let id = store(&mut app);
    let incoming = app.apiaries[0].stores.frames[0].frame.clone();
    // Even bare comb with a cocoon record must not be discarded as a free blank.
    app.current_hive_mut().frames[1].seed_cocoons(0, 4);
    app.queue_restore_frame(0, 0, 1, id);
    let outgoing = app.current_hive().frames[1].clone();
    finish(&mut app);
    assert_contents(&app.current_hive().frames[1], &incoming);
    assert_eq!(app.apiaries[0].stores.frames.len(), 1);
    assert_contents(&app.apiaries[0].stores.frames[0].frame, &outgoing);
    assert_ne!(app.apiaries[0].stores.frames[0].id, id);
}

#[test]
fn restore_requires_same_depth_and_revalidates_living_contents() {
    let mut app = game();
    assert!(app.current_hive_mut().add_box_of(false, Material::Pine));
    app.current_hive_mut().frames[FRAMES_PER_BOX] = mixed_frame(FRAME_ROWS_SHALLOW);
    app.queue_store_frame(0, 0, FRAMES_PER_BOX);
    finish(&mut app);
    let id = app.apiaries[0].stores.frames[0].id;
    app.queue_restore_frame(0, 0, 1, id);
    assert!(!app.workforce.keepers[0].busy());
    app.queue_restore_frame(0, 0, FRAMES_PER_BOX, id);
    app.current_hive_mut().frames[FRAMES_PER_BOX].set_at(0, Cell::Egg { age: 0 });
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.apiaries[0].stores.frames[0].id, id);
    app.current_hive_mut().frames[FRAMES_PER_BOX].set_at(0, Cell::Bare);
    app.queue_restore_frame(0, 0, FRAMES_PER_BOX, id);
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    assert_eq!(
        app.current_hive().frames[FRAMES_PER_BOX].rows,
        FRAME_ROWS_SHALLOW
    );
}

#[test]
fn stored_extraction_checks_extractor_and_honey_then_leaves_comb_and_syrup() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    let id = store(&mut app);
    app.apiaries[0].stores.extractor = false;
    app.queue_extract_stored(0, id);
    assert!(!app.workforce.keepers[0].busy());
    app.apiaries[0].stores.extractor = true;
    app.queue_extract_stored(0, id);
    app.apiaries[0].stores.extractor = false;
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.apiaries[0].stores.honey, 0);
    app.apiaries[0].stores.extractor = true;
    let before = app.apiaries[0].stores.frames[0].frame.clone();
    let kind = Honey::grade(&before.honey_mix);
    // Empty colony yards retain the same usable protected inventory.
    app.apiaries[0].hives.clear();
    app.queue_extract_stored(0, id);
    finish(&mut app);
    assert!(!app.workforce.notices.back().unwrap().failed);
    assert!(
        app.workforce
            .notices
            .back()
            .unwrap()
            .message
            .contains("into bulk")
    );
    let stores = &app.apiaries[0].stores;
    assert_eq!(stores.honey_of(kind), (2.0 * CELL_UNITS).round() as u32);
    assert_eq!(stores.packed_jars, 0);
    let frame = &stores.frames[0].frame;
    assert_eq!(frame.id, before.id);
    assert!(frame.cells[..3].iter().all(|c| *c == Cell::Comb));
    assert_eq!(frame.cells[3..], before.cells[3..]);
    assert_eq!(frame.cocoons, before.cocoons);
    assert_eq!(frame.pollen, before.pollen);
    assert!(frame.honey_mix.is_empty());
    assert_eq!(frame.honey_mix.total(), 0.0);
    app.queue_extract_stored(0, id);
    assert!(!app.workforce.keepers[0].busy());
}

#[test]
fn nectar_only_extraction_is_rejected_without_laundering_or_loss() {
    let mut app = game();
    app.current_hive_mut().frames[1].set_at(0, Cell::Nectar(CELL_UNITS));
    app.current_hive_mut().frames[1].set_at(1, Cell::Syrup(CELL_UNITS));
    let id = store(&mut app);
    app.apiaries[0].stores.extractor = true;
    let before = app.apiaries[0].stores.frames[0].frame.clone();
    app.queue_extract_stored(0, id);
    assert!(!app.workforce.keepers[0].busy());
    assert_contents(&app.apiaries[0].stores.frames[0].frame, &before);
    assert_eq!(app.apiaries[0].stores.honey, 0);
}

#[test]
fn two_keepers_cannot_claim_live_or_stored_frames_and_cancel_releases_claim() {
    let mut app = game();
    let mut second = app.workforce.keepers[0].clone();
    second.name = "Second".into();
    app.workforce.keepers.push(second);
    let wallet = app.wallet;
    app.queue_store_frame(0, 0, 1);
    app.workforce.selected = 1;
    app.queue_store_frame(0, 0, 1);
    assert!(app.workforce.keepers[1].queue.is_empty());
    app.edit_work_queue(0, 0, None);
    assert_eq!(app.wallet, wallet);
    app.queue_store_frame(0, 0, 1);
    finish(&mut app);
    let id = app.apiaries[0].stores.frames[0].id;
    app.queue_restore_frame(0, 0, 1, id);
    assert!(app.stored_frame_busy(0, id));
    app.workforce.selected = 0;
    app.queue_restore_frame(0, 0, 1, id);
    assert!(app.workforce.keepers[0].queue.is_empty());
    app.edit_work_queue(1, 0, None);
    assert!(!app.stored_frame_busy(0, id));
    app.queue_restore_frame(0, 0, 1, id);
    finish(&mut app);
    assert_eq!(app.wallet, wallet);
    assert!(app.apiaries[0].stores.frames.is_empty());
}

#[test]
fn moved_source_and_replaced_restore_target_fail_without_moving_wrong_frame() {
    let mut app = game();
    app.current_hive_mut().frames[2] = Frame::new();
    app.queue_store_frame(0, 0, 1);
    let id = app.current_hive().frames[1].id;
    assert!(app.current_hive_mut().swap_frames(1, 2));
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.current_hive().frames[2].id, id);
    assert!(app.apiaries[0].stores.frames.is_empty());
    let stored = store(&mut app);
    app.queue_restore_frame(0, 0, 1, stored);
    app.current_hive_mut().frames[1] = Frame::new();
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert_eq!(app.apiaries[0].stores.frames[0].id, stored);

    let mut app = game();
    app.queue_store_frame(0, 0, 1);
    app.current_hive_mut().frames[1].cells.clear();
    assert!(app.current_hive_mut().normalize_frames());
    assert_eq!(app.current_hive().frames[1].id, 0);
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert!(app.apiaries[0].stores.frames.is_empty());
}

#[test]
fn queued_mutation_conflicts_are_guarded_in_both_orders_and_across_keepers() {
    for work in [
        Work::Harvest {
            frames: vec![1],
            max_jars: Some(0),
        },
        Work::Split {
            slots: vec![Some(1)],
            queen: None,
        },
        Work::SwapFrame {
            from: 1,
            other: 1,
            to: 2,
        },
        Work::MoveBox {
            from: 1,
            other: 1,
            to: 1,
        },
        Work::RemoveBox,
    ] {
        let mut app = game();
        app.workforce.payment = keepers::Payment::OnCompletion;
        app.queue_work(0, 0, work.clone());
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
        app.queue_store_frame(0, 0, 1);
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
        app.edit_work_queue(0, 0, None);
        app.queue_store_frame(0, 0, 1);
        app.queue_work(0, 0, work);
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
    }
}

#[test]
fn outstanding_storage_survives_reload_and_old_defaults_remain_empty() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    app.queue_store_frame(0, 0, 1);
    // Save current work, not merely a queued entry.
    app.step_keepers();
    assert!(app.workforce.keepers[0].current.is_some());
    let before = app.current_hive().frames[1].clone();
    let bytes = app.encode_save().unwrap();
    let mut loaded = game();
    loaded.apply_snapshot(App::decode_save(&bytes).unwrap());
    finish(&mut loaded);
    assert_contents(&loaded.apiaries[0].stores.frames[0].frame, &before);
    loaded.queue_restore_frame(0, 0, 1, before.id);
    let bytes = loaded.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert!(app.stored_frame_busy(0, before.id));
    finish(&mut app);
    assert_contents(&app.current_hive().frames[1], &before);
    assert!(app.apiaries[0].stores.frames.is_empty());
    let old: crate::sim::apiary::Stores = serde_json::from_str("{}").unwrap();
    assert!(old.frames.is_empty());
    let old: Frame = serde_json::from_str(r#"{"cells":["Bare"],"rows":1}"#).unwrap();
    assert_eq!(old.id, 0);
    let mut workforce = serde_json::to_value(&app.workforce).unwrap();
    workforce.as_object_mut().unwrap().remove("next_frame_id");
    let old: Workforce = serde_json::from_value(workforce).unwrap();
    assert_eq!(old.next_frame_id, 0);
}

#[test]
fn storage_comb_scale_is_resampled_not_truncated_and_rebuilds_indexes() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    let id = store(&mut app);
    let mut save = app.save_snapshot();
    save.frame_cols = FRAME_COLS / 2;
    save.frame_rows = FRAME_ROWS / 2;
    // The source grid has half as many columns and rows.
    let stored = &mut save.apiaries[0].stores.frames[0].frame;
    stored.rows = save.frame_rows;
    stored.cells = vec![Cell::CappedHoney(CELL_UNITS); save.frame_cols * save.frame_rows];
    stored.cocoons = vec![8; stored.cells.len()];
    stored.pollen.clear();
    stored.rebuild_bits();
    // Isolate the stored-frame migration from the already-covered hive converter.
    save.apiaries[0].hives.clear();
    app.apply_snapshot(save);
    let frame = &app.apiaries[0].stores.frames[0].frame;
    assert_eq!(frame.id, id);
    assert_eq!(frame.rows, FRAME_ROWS);
    assert_eq!(frame.cells.len(), FRAME_COLS * FRAME_ROWS);
    assert!(
        frame
            .cells
            .iter()
            .all(|c| *c == Cell::CappedHoney(CELL_UNITS))
    );
    assert!(frame.cocoons.iter().all(|n| *n == 8));
    assert!(!frame.bits.is_empty());
    assert!(frame_check(frame).is_ok());
}

#[test]
fn direct_split_moves_frame_identity_and_provenance_not_just_cells() {
    let mut app = game();
    app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
    app.queue_store_frame(0, 0, 1);
    let before = app.current_hive().frames[1].clone();
    let tick = app.clock.tick;
    let child = app
        .current_hive_mut()
        .split_into_slots((0, 0), tick, &[Some(1)]);
    assert_contents(&child.frames[0], &before);
    assert_eq!(app.current_hive().frames[1].id, 0);
    assert!(pristine(&app.current_hive().frames[1]));
    finish(&mut app);
    assert!(app.workforce.notices.back().unwrap().failed);
    assert!(app.apiaries[0].stores.frames.is_empty());
}

#[test]
fn active_reservations_and_legacy_duplicate_jobs_cannot_double_move() {
    let mut app = game();
    app.workforce.keepers.push(app.workforce.keepers[0].clone());
    app.queue_store_frame(0, 0, 1);
    app.step_keepers();
    assert!(app.workforce.keepers[0].current.is_some());
    app.workforce.selected = 1;
    app.queue_store_frame(0, 0, 1);
    assert!(!app.workforce.keepers[1].busy());
    // A malformed/older save may already contain two claims. Execution also checks.
    let duplicate = app.workforce.keepers[0]
        .current
        .as_ref()
        .unwrap()
        .assignment
        .clone();
    app.workforce.keepers[1].queue.push_back(duplicate);
    for _ in 0..TICKS_PER_DAY {
        app.clock.advance();
        app.step_keepers();
    }
    assert_eq!(app.workforce.completed, 2);
    assert!(app.apiaries[0].stores.frames.len() <= 1);
    assert!(app.workforce.notices.iter().any(|n| n.failed));
    let total =
        app.apiaries[0].stores.frames.len() + usize::from(app.current_hive().frames[1].id != 0);
    assert_eq!(total, 1, "the physical frame has exactly one owner");
}

#[test]
fn restore_rechecks_queen_depth_and_stored_brood_without_consuming_either_frame() {
    for changed in 0..3 {
        let mut app = game();
        app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
        let id = store(&mut app);
        app.queue_restore_frame(0, 0, 1, id);
        match changed {
            0 => app.current_hive_mut().queen_frame = 1,
            1 => {
                let frame = &mut app.current_hive_mut().frames[1];
                frame.rows = FRAME_ROWS_SHALLOW;
                frame.cells.truncate(FRAME_ROWS_SHALLOW * FRAME_COLS);
            }
            _ => app.apiaries[0].stores.frames[0]
                .frame
                .set_at(0, Cell::Larva { age: 1 }),
        }
        let stored = app.apiaries[0].stores.frames[0].frame.clone();
        let live = app.current_hive().frames[1].clone();
        finish(&mut app);
        assert!(app.workforce.notices.back().unwrap().failed);
        assert_contents(&app.apiaries[0].stores.frames[0].frame, &stored);
        assert_contents(&app.current_hive().frames[1], &live);
    }
}

#[test]
fn extraction_save_reload_and_existing_pack_job_use_bulk_once() {
    let mut app = game();
    app.current_hive_mut().frames[1]
        .cells
        .fill(Cell::Honey(CELL_UNITS));
    app.current_hive_mut().frames[1].rebuild_bits();
    let id = store(&mut app);
    app.apiaries[0].stores.extractor = true;
    app.apiaries[0].stores.jars = 100;
    app.queue_extract_stored(0, id);
    let bytes = app.encode_save().unwrap();
    app.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert!(app.stored_frame_busy(0, id));
    finish(&mut app);
    let honey = app.apiaries[0].stores.honey;
    assert!(honey >= HONEY_PER_JAR);
    app.queue_work(0, 0, Work::Pack);
    finish(&mut app);
    let stores = &app.apiaries[0].stores;
    assert!(stores.packed_jars > 0);
    assert_eq!(stores.honey + stores.packed_jars * HONEY_PER_JAR, honey);
    assert!(
        stores.frames[0]
            .frame
            .cells
            .iter()
            .all(|c| *c == Cell::Comb)
    );
}

#[test]
fn storage_waits_for_daylight_and_keeper_travel() {
    let mut app = game();
    app.clock.tick = 0;
    assert!(!app.clock.is_day());
    app.queue_store_frame(0, 0, 1);
    app.step_keepers();
    assert!(app.workforce.keepers[0].current.is_none());
    assert!(app.apiaries[0].stores.frames.is_empty());
    app.clock.tick = TICKS_PER_DAY / 2;
    app.workforce.keepers[0].at.0 += 1;
    app.step_keepers();
    assert!(app.workforce.keepers[0].journey.is_some());
    assert!(app.apiaries[0].stores.frames.is_empty());
    finish(&mut app);
    assert_eq!(app.apiaries[0].stores.frames.len(), 1);
}

#[test]
fn malformed_stored_grid_is_preserved_and_rejected_explicitly() {
    let mut app = game();
    let id = store(&mut app);
    let mut save = app.save_snapshot();
    save.apiaries[0].stores.frames[0].frame.cells = vec![Cell::Syrup(CELL_UNITS)];
    app.apply_snapshot(save);
    assert_eq!(
        app.apiaries[0].stores.frames[0].frame.cells,
        vec![Cell::Syrup(CELL_UNITS)]
    );
    app.queue_restore_frame(0, 0, 1, id);
    assert!(!app.workforce.keepers[0].busy());
    assert!(
        frame_check(&app.apiaries[0].stores.frames[0].frame)
            .unwrap_err()
            .contains("unsupported comb grid")
    );
}

#[test]
fn malformed_foreign_storage_grid_stays_intact_and_unusable_across_saves() {
    // Include a truncated foreign frame which happens to fit today's grid:
    // preserving its dimensions alone must not make it usable after another save.
    for (old_cols, old_rows, cell_count) in [
        (FRAME_COLS / 2, FRAME_ROWS / 2, 3),
        (0, FRAME_ROWS / 2, 3),
        (FRAME_COLS * 2, FRAME_ROWS, FRAME_COLS * FRAME_ROWS),
    ] {
        let mut app = game();
        app.current_hive_mut().frames[1] = mixed_frame(FRAME_ROWS);
        let id = store(&mut app);
        let mut save = app.save_snapshot();
        save.frame_cols = old_cols;
        save.frame_rows = old_rows;
        save.apiaries[0].hives.clear();
        let frame = &mut save.apiaries[0].stores.frames[0].frame;
        frame.rows = old_rows;
        frame.cells = vec![Cell::Honey(CELL_UNITS); cell_count];
        frame.cocoons = vec![9; cell_count];
        frame.pollen = vec![Source::Patty.code(); cell_count];
        frame.rebuild_bits();
        let before = frame.clone();
        app.apply_snapshot(save);
        for _ in 0..2 {
            let stored = &app.apiaries[0].stores.frames[0];
            assert_contents(&stored.frame, &before);
            assert!(stored.unsupported_grid);
            app.apiaries[0].stores.extractor = true;
            let job = Assignment {
                apiary: 0,
                hive: 0,
                work: Work::ExtractStored { stored: id },
                reserved: None,
                automatic: false,
            };
            assert!(
                app.check_frame_work(&job)
                    .unwrap_err()
                    .contains("unsupported comb grid")
            );
            app.queue_extract_stored(0, id);
            assert!(!app.workforce.keepers[0].busy());
            let bytes = app.encode_save().unwrap();
            app.apply_snapshot(App::decode_save(&bytes).unwrap());
        }
    }
}

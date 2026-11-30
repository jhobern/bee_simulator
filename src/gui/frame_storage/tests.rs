use super::*;
use crate::gui::control_tests::{click, context, input, settle, text_rect};
use crate::sim::interior::{CELL_UNITS, Cell};

fn game() -> GuiApp {
    let mut app = App::with_seed_map(42, crate::sim::MapKind::Procedural { w: 32, h: 32 });
    app.clock.tick = TICKS_PER_DAY / 2;
    app.current_hive_mut().frames[0]
        .cells
        .fill(Cell::CappedHoney(CELL_UNITS));
    app.current_hive_mut().queen_frame = 4;
    app.current_hive_mut().recount();
    let mut gui = GuiApp::with_app(app);
    gui.view = GuiView::Bench;
    gui
}

fn finish(gui: &mut GuiApp) {
    let before = gui.app.workforce.completed;
    for _ in 0..TICKS_PER_DAY * 3 {
        gui.app.tick();
        if gui.app.workforce.completed > before {
            assert!(!gui.app.workforce.notices.back().unwrap().failed);
            return;
        }
    }
    panic!("storage work did not complete");
}

fn drag(gui: &mut GuiApp, ctx: &egui::Context, size: Vec2, from: egui::Pos2, to: egui::Pos2) {
    for events in [
        vec![
            egui::Event::PointerMoved(from),
            egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        vec![egui::Event::PointerMoved(from + vec2(8.0, 0.0))],
        vec![egui::Event::PointerMoved(to)],
        vec![egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    ] {
        let _ = ctx.run_ui(input(size, events), |ui| gui.draw_bench(ui));
    }
}

#[test]
fn real_drag_round_trip_uses_keeper_jobs() {
    let mut gui = game();
    let ctx = context();
    let size = vec2(1200.0, 800.0);
    let out = settle(&ctx, size, |ui| gui.draw_bench(ui));
    let from = ctx
        .read_response(egui::Id::new(("hive-frame", 0usize, 0usize)))
        .expect("live frame target")
        .rect
        .center();
    let to = text_rect(&out, "Drop a brood-free frame here", size)
        .unwrap()
        .center();
    drag(&mut gui, &ctx, size, from, to);
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 1);
    assert!(
        gui.app.current_apiary().stores.frames.is_empty(),
        "drag must not bypass keeper work"
    );
    finish(&mut gui);
    let id = gui.app.current_apiary().stores.frames[0].id;
    settle(&ctx, size, |ui| gui.draw_bench(ui));
    let from = ctx
        .read_response(egui::Id::new(("stored-frame-drag", 0usize, id)))
        .expect("stored frame target")
        .rect
        .center();
    let to = ctx
        .read_response(egui::Id::new(("hive-frame", 0usize, 0usize)))
        .unwrap()
        .rect
        .center();
    drag(&mut gui, &ctx, size, from, to);
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 1);
    finish(&mut gui);
    assert!(gui.app.current_apiary().stores.frames.is_empty());
    assert!(
        gui.app.current_hive().frames[0]
            .cells
            .iter()
            .any(|c| c.is_honey())
    );
}

#[test]
fn stored_extraction_confirmation_and_empty_yard_remain_reachable() {
    let mut gui = game();
    gui.app.queue_store_frame(0, 0, 0);
    finish(&mut gui);
    let id = gui.app.current_apiary().stores.frames[0].id;
    gui.app.apiaries[0].hives.clear();
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.draw_bench(ui));
    assert!(text_rect(&out, "Stored frames", size).is_some());
    gui.stored_harvest = Some((0, id));
    let out = settle(&ctx, size, |ui| gui.stored_harvest_window(ui.ctx()));
    assert!(text_rect(&out, "Queue extraction", size).is_some());
    assert!(text_rect(&out, "Cancel", size).is_some());
}

#[test]
fn discard_requires_confirmation_summarizes_contents_and_can_be_cancelled() {
    let mut gui = game();
    gui.app.queue_store_frame(0, 0, 0);
    finish(&mut gui);
    let frame = &mut gui.app.apiaries[0].stores.frames[0].frame;
    frame.cells.fill(Cell::Comb);
    frame.set_at(0, Cell::Honey(CELL_UNITS));
    frame.set_at(1, Cell::Nectar(CELL_UNITS));
    frame.set_at(2, Cell::Syrup(CELL_UNITS));
    frame.set_at(3, Cell::Pollen(CELL_UNITS));
    frame.set_at(4, Cell::BeeBread(CELL_UNITS));
    let drawn = frame.cells.len();
    gui.app.apiaries[0].hives.clear();
    let ctx = context();
    let size = vec2(1200.0, 800.0);
    let out = settle(&ctx, size, |ui| gui.draw_bench(ui));
    let button = text_rect(&out, "Discard frame", size).unwrap();
    let _ = ctx.run_ui(input(size, click(button.center())), |ui| gui.draw_bench(ui));
    assert!(gui.stored_discard.is_some());
    assert_eq!(gui.app.apiaries[0].stores.frames.len(), 1);

    let selection = gui.stored_discard;
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.stored_discard_window(ui.ctx()));
    for label in [
        format!("Drawn comb lost: {} cells", units::real_cells(drawn as f32)),
        format!("Honey lost: {}", units::honey_mass(CELL_UNITS)),
        format!("Nectar lost: {}", units::honey_mass(CELL_UNITS)),
        format!("Syrup lost: {}", units::honey_mass(CELL_UNITS)),
        format!(
            "Pollen / bee bread lost: {}",
            units::pollen_mass(2.0 * CELL_UNITS)
        ),
        "Discard permanently".into(),
    ] {
        assert!(text_rect(&out, &label, size).is_some(), "{label}");
    }
    let cancel = text_rect(&out, "Cancel", size).unwrap();
    let _ = ctx.run_ui(input(size, click(cancel.center())), |ui| {
        gui.stored_discard_window(ui.ctx())
    });
    assert!(gui.stored_discard.is_none());
    assert_eq!(gui.app.apiaries[0].stores.frames.len(), 1);
    gui.stored_discard = selection;
    let out = settle(&ctx, size, |ui| gui.stored_discard_window(ui.ctx()));
    let confirm = text_rect(&out, "Discard permanently", size).unwrap();
    let _ = ctx.run_ui(input(size, click(confirm.center())), |ui| {
        gui.stored_discard_window(ui.ctx())
    });
    assert!(gui.stored_discard.is_none());
    assert!(gui.app.apiaries[0].stores.frames.is_empty());
}

#[test]
fn discard_controls_recheck_reservations_and_clear_on_game_change() {
    let mut gui = game();
    gui.app.queue_store_frame(0, 0, 0);
    finish(&mut gui);
    let id = gui.app.apiaries[0].stores.frames[0].id;
    gui.stored_discard = Some((0, id));
    gui.app.queue_restore_frame(0, 0, 0, id);
    assert!(gui.app.stored_frame_busy(0, id));
    let ctx = context();
    let size = vec2(1200.0, 800.0);
    let out = settle(&ctx, size, |ui| gui.stored_discard_window(ui.ctx()));
    let confirm = text_rect(&out, "Discard permanently", size).unwrap();
    let _ = ctx.run_ui(input(size, click(confirm.center())), |ui| {
        gui.stored_discard_window(ui.ctx())
    });
    assert_eq!(gui.app.apiaries[0].stores.frames.len(), 1);
    gui.stored_discard = None;
    let out = settle(&ctx, size, |ui| gui.draw_bench(ui));
    let button = text_rect(&out, "Discard frame", size).unwrap();
    let _ = ctx.run_ui(input(size, click(button.center())), |ui| gui.draw_bench(ui));
    assert!(
        gui.stored_discard.is_none(),
        "reserved frames cannot open disposal"
    );
    gui.stored_discard = Some((0, id));
    gui.on_game_changed();
    assert!(gui.stored_discard.is_none());
}

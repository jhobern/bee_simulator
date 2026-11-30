use super::*;

fn game() -> GuiApp {
    GuiApp::with_app(App::with_seed_map(
        42,
        crate::sim::MapKind::Procedural { w: 32, h: 32 },
    ))
}

pub(super) fn input(size: Vec2, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }
}

pub(super) fn click(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

pub(super) fn wheel(pos: egui::Pos2, delta: Vec2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        },
    ]
}

pub(super) fn text_rect(out: &egui::FullOutput, label: &str, size: Vec2) -> Option<egui::Rect> {
    fn find(shape: &egui::Shape, label: &str, clip: egui::Rect) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == label => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                clip.expand(1.0).contains_rect(rect).then_some(rect)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label, clip)),
            _ => None,
        }
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    out.shapes
        .iter()
        .find_map(|s| find(&s.shape, label, s.clip_rect.intersect(screen)))
}

pub(super) fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|s| s.animation_time = 0.0);
    ctx
}

pub(super) fn settle(
    ctx: &egui::Context,
    size: Vec2,
    mut draw: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut out = ctx.run_ui(input(size, vec![]), &mut draw);
    for _ in 0..3 {
        out = ctx.run_ui(input(size, vec![]), &mut draw);
    }
    out
}

pub(super) fn select_keeper_section(
    gui: &mut GuiApp,
    ctx: &egui::Context,
    size: Vec2,
    section: keepers::KeeperSection,
) -> egui::FullOutput {
    let out = settle(ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let selector = text_rect(&out, gui.keeper_section.label(), size)
        .expect("section selector must remain visible");
    let _ = ctx.run_ui(input(size, click(selector.center())), |ui| {
        gui.keepers_window(ui.ctx())
    });
    let out = settle(ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let option = text_rect(&out, section.label(), size).expect("section option must fit");
    let _ = ctx.run_ui(input(size, click(option.center())), |ui| {
        gui.keepers_window(ui.ctx())
    });
    let out = settle(ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert_eq!(gui.keeper_section.label(), section.label());
    out
}

fn keeper_control(gui: &mut GuiApp, ctx: &egui::Context, size: Vec2, label: &str) -> egui::Rect {
    let mut out = settle(ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let bounds = ctx
        .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
        .unwrap();
    let at = bounds.center_bottom() - vec2(0.0, 25.0);
    for _ in 0..160 {
        if text_rect(&out, label, size).is_some() {
            // Mouse-wheel smoothing outlives the four-frame layout settle.
            for _ in 0..30 {
                out = ctx.run_ui(input(size, vec![]), |ui| gui.keepers_window(ui.ctx()));
            }
            if let Some(rect) = text_rect(&out, label, size) {
                return rect;
            }
        }
        out = ctx.run_ui(input(size, wheel(at, vec2(0.0, -35.0))), |ui| {
            gui.keepers_window(ui.ctx())
        });
    }
    panic!("unreachable keeper control: {label}");
}

fn click_keeper_control(gui: &mut GuiApp, ctx: &egui::Context, size: Vec2, label: &str) {
    let rect = keeper_control(gui, ctx, size, label);
    let _ = ctx.run_ui(input(size, click(rect.center())), |ui| {
        gui.keepers_window(ui.ctx())
    });
}

#[test]
fn keeper_sections_restore_independent_scroll_and_reopen_at_the_same_section() {
    use keepers::KeeperSection;
    let mut gui = game();
    gui.keepers_open = true;
    for _ in 0..20 {
        gui.app.queue_work(0, 0, crate::app::keepers::Work::Feed);
    }
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let jobs = keeper_control(&mut gui, &ctx, size, "Condition");
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let payment = text_rect(&out, "Pay up front", size).unwrap();
    let next = text_rect(&out, "Next completion", size).unwrap();
    select_keeper_section(&mut gui, &ctx, size, KeeperSection::Records);
    let records = keeper_control(&mut gui, &ctx, size, "Quick check");
    let out = select_keeper_section(&mut gui, &ctx, size, KeeperSection::Jobs);
    assert_eq!(text_rect(&out, "Condition", size).unwrap(), jobs);
    assert_eq!(text_rect(&out, "Pay up front", size).unwrap(), payment);
    assert_eq!(text_rect(&out, "Next completion", size).unwrap(), next);
    let out = select_keeper_section(&mut gui, &ctx, size, KeeperSection::Records);
    assert_eq!(text_rect(&out, "Quick check", size).unwrap(), records);
    let bounds = ctx
        .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
        .unwrap();
    let close = egui::pos2(bounds.right() - 12.0, bounds.top() + 12.0);
    let _ = ctx.run_ui(input(size, click(close)), |ui| gui.keepers_window(ui.ctx()));
    assert!(!gui.keepers_open, "window close button must work");
    let _ = ctx.run_ui(
        input(
            size,
            vec![egui::Event::Key {
                key: Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        ),
        |ui| {
            gui.handle_input(ui.ctx());
            gui.keepers_window(ui.ctx());
        },
    );
    assert!(gui.keepers_open);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert_eq!(gui.keeper_section, KeeperSection::Records);
    assert_eq!(text_rect(&out, "Quick check", size).unwrap(), records);
    settle(&ctx, vec2(1280.0, 900.0), |ui| gui.keepers_window(ui.ctx()));
    assert_eq!(gui.keeper_section, KeeperSection::Records);
}

#[test]
fn management_can_submit_reorder_repeat_remove_and_cancel_work_on_a_small_screen() {
    use crate::app::keepers::{Payment, Work};
    use keepers::KeeperSection;
    let mut gui = game();
    gui.keepers_open = true;
    let ctx = context();
    let size = vec2(360.0, 360.0);
    select_keeper_section(&mut gui, &ctx, size, KeeperSection::Records);
    click_keeper_control(&mut gui, &ctx, size, "Pay up front");
    click_keeper_control(&mut gui, &ctx, size, "Pay when performed");
    assert_eq!(gui.app.workforce.payment, Payment::OnCompletion);
    click_keeper_control(&mut gui, &ctx, size, "Quick check");
    click_keeper_control(&mut gui, &ctx, size, "Full inspection");
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 2);
    select_keeper_section(&mut gui, &ctx, size, KeeperSection::Jobs);
    click_keeper_control(&mut gui, &ctx, size, "Repeat last action");
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 3);
    click_keeper_control(&mut gui, &ctx, size, "Down");
    assert!(matches!(
        gui.app.workforce.keepers[0].queue[0].work,
        Work::Inspect
    ));
    assert!(matches!(
        gui.app.workforce.keepers[0].queue[1].work,
        Work::QuickInspect
    ));
    click_keeper_control(&mut gui, &ctx, size, "Remove");
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 2);
    assert!(matches!(
        gui.app.workforce.keepers[0].queue[0].work,
        Work::QuickInspect
    ));
    gui.app.speed = Speed::X1;
    click_keeper_control(&mut gui, &ctx, size, "Next completion");
    assert!(gui.skipping.is_some());
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(text_rect(&out, "Stop skip", size).is_some());
    click_keeper_control(&mut gui, &ctx, size, "Stop skip");
    assert!(gui.skipping.is_none());
    assert_eq!(gui.app.speed, Speed::Paused);
    // Start the queued job without completing it, then cancel through the UI.
    for _ in 0..100 {
        gui.app.tick();
        if gui.app.workforce.keepers[0].current.is_some() {
            break;
        }
    }
    assert!(gui.app.workforce.keepers[0].current.is_some());
    select_keeper_section(&mut gui, &ctx, size, KeeperSection::Incidents);
    select_keeper_section(&mut gui, &ctx, size, KeeperSection::Jobs);
    // The current-job controls precede the remembered queue position.
    let bounds = ctx
        .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
        .unwrap();
    let _ = ctx.run_ui(
        input(
            size,
            wheel(
                bounds.center_bottom() - vec2(0.0, 25.0),
                vec2(0.0, 10_000.0),
            ),
        ),
        |ui| gui.keepers_window(ui.ctx()),
    );
    click_keeper_control(&mut gui, &ctx, size, "Cancel current work");
    assert!(gui.app.workforce.keepers[0].current.is_none());
    assert_eq!(gui.app.workforce.keepers[0].queue.len(), 1);
    let completed = gui.app.workforce.completed;
    click_keeper_control(&mut gui, &ctx, size, "Next completion");
    for _ in 0..10_000 {
        gui.run_skip();
        if gui.skipping.is_none() {
            break;
        }
    }
    assert!(gui.skipping.is_none());
    assert_eq!(gui.app.workforce.completed, completed + 1);
    assert_eq!(gui.app.speed, Speed::Paused);
}

#[test]
fn editing_the_selected_hive_notebook_keeps_game_shortcuts_out_of_the_text() {
    let mut gui = game();
    gui.keepers_open = true;
    gui.app.current_hive_mut().obs.notebook = "Keeper note".into();
    gui.app.speed = Speed::Paused;
    let ctx = context();
    let size = vec2(360.0, 360.0);
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Records);
    click_keeper_control(&mut gui, &ctx, size, "Keeper note");
    assert!(ctx.memory(|m| m.focused().is_some()));
    let _ = ctx.run_ui(
        input(
            size,
            vec![
                egui::Event::Key {
                    key: Key::J,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Text("j".into()),
                egui::Event::Key {
                    key: Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Text(" ".into()),
            ],
        ),
        |ui| {
            gui.handle_input(ui.ctx());
            gui.keepers_window(ui.ctx());
        },
    );
    assert!(
        gui.keepers_open,
        "J in a notebook must not close management"
    );
    assert_eq!(
        gui.app.speed,
        Speed::Paused,
        "Space in a notebook must not resume time"
    );
    assert!(gui.app.current_hive().obs.notebook.contains('j'));
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Jobs);
    assert_eq!(gui.keeper_section, keepers::KeeperSection::Jobs);
    let notebook = gui.app.current_hive().obs.notebook.clone();
    let _ = ctx.run_ui(
        input(size, vec![egui::Event::Text("unfocused".into())]),
        |ui| gui.keepers_window(ui.ctx()),
    );
    assert_eq!(
        gui.app.current_hive().obs.notebook,
        notebook,
        "hidden section must not consume text"
    );
}

#[test]
fn selected_keeper_and_global_latest_remain_distinct_through_selection_and_dismissal() {
    use crate::app::keepers::{Work, WorkNotice};
    let mut gui = game();
    gui.keepers_open = true;
    let candidate = gui.app.staff_candidates().remove(0);
    gui.app.hire_keeper(candidate.id);
    let hired = gui.app.workforce.keepers[1].name.clone();
    gui.app.workforce.selected = 1;
    gui.app.queue_work(0, 0, Work::QuickInspect);
    gui.app.workforce.selected = 0;
    gui.app.workforce.notices.push_back(WorkNotice {
        tick: gui.app.clock.tick,
        keeper: 1,
        message: "Other keeper finished".into(),
        failed: false,
        follow_up: None,
        target: None,
        repeats: 0,
        last_tick: None,
    });
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(text_rect(&out, "You: 0 queued", size).is_some());
    let latest = "Global latest (all keepers): Other keeper finished";
    assert!(
        text_rect(&out, latest, size).is_some(),
        "global attribution must be visible"
    );
    click_keeper_control(&mut gui, &ctx, size, "You");
    click_keeper_control(&mut gui, &ctx, size, &hired);
    assert_eq!(gui.app.workforce.selected, 1);
    let out = select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Staff);
    assert!(text_rect(&out, &format!("{hired}: 1 queued"), size).is_some());
    assert!(text_rect(&out, latest, size).is_some());
    click_keeper_control(&mut gui, &ctx, size, "Dismiss selected keeper");
    assert_eq!(
        gui.app.workforce.keepers.len(),
        2,
        "busy staff cannot be dismissed"
    );
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Jobs);
    click_keeper_control(&mut gui, &ctx, size, "Remove");
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Staff);
    click_keeper_control(&mut gui, &ctx, size, "Dismiss selected keeper");
    assert_eq!(gui.app.workforce.keepers.len(), 1);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(text_rect(&out, "You: 0 queued", size).is_some());
    assert!(
        text_rect(&out, latest, size).is_some(),
        "historical results must not be reassigned to You"
    );
}

#[test]
fn management_routes_open_the_selected_frame_bench_and_queue_known_incidents() {
    let mut gui = game();
    gui.keepers_open = true;
    let ctx = context();
    let size = vec2(360.0, 360.0);
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Records);
    click_keeper_control(&mut gui, &ctx, size, "Open colony / frame bench");
    assert_eq!(gui.view, GuiView::Bench);
    assert!(
        !gui.keepers_open,
        "navigation must expose the frame bench on narrow screens"
    );
    let _ = ctx.run_ui(
        input(
            size,
            vec![egui::Event::Key {
                key: Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        ),
        |ui| {
            gui.handle_input(ui.ctx());
            gui.keepers_window(ui.ctx());
        },
    );
    assert!(gui.keepers_open);
    let pos = gui.app.apiaries[0].pos;
    let id = gui.app.wild.hang(
        pos,
        800.0,
        crate::sim::Queen::default(),
        gui.app.clock.tick,
        false,
    );
    gui.app.wild.look(gui.app.clock.tick, |_| true);
    let stores = &mut gui.app.apiaries[0].stores;
    stores.boxes[0] = 1;
    stores.lids[0] = 1;
    stores.floors[0] = 1;
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Incidents);
    click_keeper_control(&mut gui, &ctx, size, "Catch");
    assert!(gui.app.swarm_recovery_queued(id));
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Jobs);
    select_keeper_section(&mut gui, &ctx, size, keepers::KeeperSection::Incidents);
    let bounds = ctx
        .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
        .unwrap();
    let _ = ctx.run_ui(
        input(
            size,
            wheel(
                bounds.center_bottom() - vec2(0.0, 25.0),
                vec2(0.0, 10_000.0),
            ),
        ),
        |ui| gui.keepers_window(ui.ctx()),
    );
    click_keeper_control(&mut gui, &ctx, size, "Open wild colonies");
    assert!(gui.wild_open);
    assert!(
        !gui.keepers_open,
        "navigation must expose wild colonies on narrow screens"
    );
}

#[test]
fn all_dialogs_keep_their_last_controls_reachable_on_small_screens() {
    for size in [vec2(360.0, 360.0), vec2(480.0, 360.0), vec2(800.0, 600.0)] {
        for (name, last, draw) in [
            (
                "💰 Market & supplies",
                "Truck",
                GuiApp::shop_window as fn(&mut GuiApp, &egui::Context),
            ),
            ("⚙ Colony settings", "Scouts", GuiApp::settings_window),
            (
                "🔑 Comb key",
                "Hover any cell on the frame to read what is in it, and how old the comb is.",
                GuiApp::legend_window,
            ),
            ("📜 Colony log", "Sep 1 00:00", GuiApp::log_window),
            (
                "🐝 Bee Simulator — help",
                "About & data sources",
                GuiApp::help_window,
            ),
            (
                "🐝 Bee Simulator — about & data sources",
                "The full text is in the NOTICE file shipped with the game.",
                GuiApp::about_window,
            ),
            ("📅 Flow calendar", "Pollen", GuiApp::calendar_window),
            ("🚚 Move hives", "Book", GuiApp::moves_window),
            ("🐝 Wild colonies", "Nothing booked", GuiApp::wild_window),
            ("Keepers and jobs", "Job results", GuiApp::keepers_window),
            ("Leave the apiary?", "Keep playing", GuiApp::quit_window),
        ] {
            let mut gui = game();
            gui.shop_open = true;
            gui.settings_open = true;
            gui.legend_open = true;
            gui.log_open = true;
            gui.help_open = true;
            gui.about_open = true;
            gui.calendar_open = true;
            gui.moves_open = true;
            gui.wild_open = true;
            gui.keepers_open = true;
            gui.quit_prompt = true;
            let ctx = context();
            if name == "📜 Colony log" {
                gui.app.current_hive_mut().log.clear();
                gui.app
                    .current_hive_mut()
                    .note(MsgLevel::Notice, "Last recorded event");
            }
            let last = if name == "📜 Colony log" {
                "⚑ Last recorded event"
            } else {
                last
            };
            settle(&ctx, vec2(1600.0, 1200.0), |ui| draw(&mut gui, ui.ctx()));
            let mut out = settle(&ctx, size, |ui| draw(&mut gui, ui.ctx()));
            let mut seen = text_rect(&out, last, size).is_some();
            let bounds = ctx
                .memory(|m| m.area_rect(egui::Id::new(Some(name))))
                .unwrap_or_else(|| panic!("{name}: missing window area"));
            assert!(
                egui::Rect::from_min_size(egui::Pos2::ZERO, size)
                    .expand(1.0)
                    .contains_rect(bounds),
                "{name} extends offscreen: {bounds:?}"
            );
            for _ in 0..30 {
                out = ctx.run_ui(
                    input(size, wheel(bounds.center(), vec2(0.0, -100.0))),
                    |ui| draw(&mut gui, ui.ctx()),
                );
                seen |= text_rect(&out, last, size).is_some();
            }
            assert!(seen, "{name}: {last:?} never fully visible at {size:?}");
        }
    }
}

#[test]
fn time_controls_fit_and_do_not_move_when_the_books_change() {
    for size in [vec2(360.0, 360.0), vec2(800.0, 600.0), vec2(1600.0, 900.0)] {
        let mut gui = game();
        let ctx = context();
        let out = settle(&ctx, size, |ui| gui.top_bar(ui));
        let mut positions = Vec::new();
        for label in ["⏸", "1×", "256×", "Keepers", "Next completion", "?"] {
            positions.push((
                label,
                text_rect(&out, label, size)
                    .unwrap_or_else(|| panic!("{label} is offscreen at {size:?}")),
            ));
        }
        gui.app.wallet = 1_234_567;
        gui.app.arrears = 987_654;
        gui.app.clock.tick += 25 * TICKS_PER_DAY;
        let out = settle(&ctx, size, |ui| gui.top_bar(ui));
        for (label, before) in positions {
            assert_eq!(
                text_rect(&out, label, size).unwrap().center(),
                before.center(),
                "{label} shifted when status text changed"
            );
        }
    }
}

#[test]
fn buying_an_extractor_does_not_remove_or_shift_other_shop_buttons() {
    let mut gui = game();
    gui.shop_open = true;
    gui.app.wallet = 10_000;
    gui.app.current_apiary_mut().stores.extractor = false;
    let ctx = context();
    let size = vec2(1600.0, 1600.0);
    let out = settle(&ctx, size, |ui| gui.shop_window(ui.ctx()));
    let jars = format!("${}", crate::sim::JAR_PACK_COST);
    let before = text_rect(&out, &jars, size).unwrap();
    let pos = text_rect(&out, &format!("${}", crate::sim::EXTRACTOR_COST), size)
        .unwrap()
        .center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.shop_window(ui.ctx()));
    assert!(gui.app.current_apiary().stores.extractor);
    let out = settle(&ctx, size, |ui| gui.shop_window(ui.ctx()));
    assert_eq!(
        text_rect(&out, &jars, size).unwrap().center(),
        before.center()
    );
}

#[test]
fn empty_yards_do_not_panic_in_status_or_colony_dialogs() {
    let mut gui = game();
    gui.app.apiaries[0].hives.clear();
    gui.settings_open = true;
    gui.log_open = true;
    gui.view = GuiView::Yard;
    let ctx = context();
    settle(&ctx, vec2(800.0, 600.0), |ui| {
        gui.status_panel(ui);
        gui.settings_window(ui.ctx());
        gui.log_window(ui.ctx());
    });
}

#[test]
fn split_controls_can_scroll_to_cancel_in_a_short_view() {
    let mut gui = game();
    gui.view = GuiView::Split;
    let ctx = context();
    let size = vec2(480.0, 360.0);
    let mut out = settle(&ctx, size, |ui| gui.draw_split_view(ui));
    for _ in 0..20 {
        if let Some(rect) = text_rect(&out, "Cancel", size) {
            let _ = ctx.run_ui(input(size, click(rect.center())), |ui| {
                gui.draw_split_view(ui)
            });
            assert_eq!(gui.view, GuiView::Yard);
            return;
        }
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(430.0, 220.0), vec2(0.0, -120.0))),
            |ui| gui.draw_split_view(ui),
        );
    }
    panic!("split Cancel cannot be reached by scrolling");
}

#[test]
fn the_shop_scrollbar_can_be_dragged_to_a_working_bottom_button() {
    let mut gui = game();
    gui.shop_open = true;
    gui.app.wallet = 100_000;
    let ctx = context();
    ctx.enable_accesskit();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.shop_window(ui.ctx()));
    let scroll = out
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::ScrollBar)
        .and_then(|(_, n)| n.bounds())
        .expect("shop needs a visible scrollbar");
    let start = egui::pos2(
        (scroll.x0 + scroll.x1) as f32 / 2.0,
        scroll.y0 as f32 + 10.0,
    );
    let end = egui::pos2(start.x, scroll.y1 as f32 - 1.0);
    let _ = ctx.run_ui(
        input(
            size,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        ),
        |ui| gui.shop_window(ui.ctx()),
    );
    let _ = ctx.run_ui(input(size, vec![egui::Event::PointerMoved(end)]), |ui| {
        gui.shop_window(ui.ctx())
    });
    let _ = ctx.run_ui(
        input(
            size,
            vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ),
        |ui| gui.shop_window(ui.ctx()),
    );
    let out = settle(&ctx, size, |ui| gui.shop_window(ui.ctx()));
    let truck = crate::sim::migration::Vehicle::Truck;
    let pos = text_rect(&out, &format!("${}", truck.cost()), size)
        .expect("bottom purchase is clipped")
        .center();
    let before = gui.app.vehicles.len();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.shop_window(ui.ctx()));
    assert_eq!(
        gui.app.vehicles.len(),
        before + 1,
        "scrollbar reached text but not its clickable button"
    );
}

#[test]
fn status_actions_are_reachable_at_the_minimum_panel_width() {
    let size = vec2(480.0, 360.0);
    let mut gui = game();
    gui.view = GuiView::Comb;
    let ctx = context();
    let draw = |gui: &mut GuiApp, ui: &mut egui::Ui| {
        egui::Panel::right("status-test")
            .exact_size(200.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| gui.status_panel(ui));
            });
    };
    let mut out = settle(&ctx, size, |ui| draw(&mut gui, ui));
    let actions = [
        "💰 Shop — buy & sell",
        "📅 Flow calendar",
        "🚚 Move hives…",
        "🐝 Wild colonies…",
        "📜 Colony log",
        "🔑 Comb key",
        "💾 Save",
        "📂 Load",
        "🗂 Saves & new game…",
        "👑 Select $250",
        "🥣 Feed syrup ($30)",
        "➕ Box",
        "➖ Top box",
        "⚙ Colony settings",
        "🍯 Queue harvest",
        "🔪 Cut comb",
        "🧰 Frame bench",
        "🐝 Split this hive",
    ];
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..100 {
        for label in actions {
            if text_rect(&out, label, size).is_some() {
                seen.insert(label);
            }
        }
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(380.0, 200.0), vec2(0.0, -50.0))),
            |ui| draw(&mut gui, ui),
        );
    }
    let missing: Vec<_> = actions.into_iter().filter(|s| !seen.contains(s)).collect();
    assert!(
        missing.is_empty(),
        "unreachable status actions: {missing:?}"
    );
}

#[test]
fn tile_popups_keep_actions_on_screen_even_at_the_bottom_right() {
    let gui = game();
    let size = vec2(360.0, 360.0);
    for at in [egui::pos2(1.0, 1.0), egui::pos2(359.0, 359.0)] {
        let ctx = context();
        let menu = tile_menu::TileMenu {
            tile: gui.app.cursor,
            at,
            fresh: true,
        };
        let out = settle(&ctx, size, |ui| {
            tile_menu::show(ui.ctx(), &gui.app, menu);
        });
        let pos = text_rect(&out, "Close", size)
            .expect("popup close is clipped")
            .center();
        let mut action = None;
        let _ = ctx.run_ui(input(size, click(pos)), |ui| {
            action = tile_menu::show(ui.ctx(), &gui.app, menu);
        });
        assert_eq!(action, Some(tile_menu::MenuAction::Close));
    }
}

#[test]
fn shop_quantities_and_large_prices_do_not_widen_the_window() {
    let mut gui = game();
    gui.shop_open = true;
    gui.app.wallet = 123_456_789;
    let ctx = context();
    let size = vec2(360.0, 600.0);
    for qty in ShopQty::ALL {
        gui.shop_qty = qty;
        let out = settle(&ctx, size, |ui| gui.shop_window(ui.ctx()));
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::new(Some("💰 Market & supplies"))))
            .unwrap();
        assert!(
            egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(bounds),
            "{}: {bounds:?}",
            qty.label()
        );
        let n = qty
            .count(Some(crate::sim::JAR_PACK_COST), gui.app.wallet)
            .max(1);
        let label = if n > 1 {
            format!("{n}× ${}", n as u64 * crate::sim::JAR_PACK_COST)
        } else {
            format!("${}", crate::sim::JAR_PACK_COST)
        };
        assert!(
            text_rect(&out, &label, size).is_some(),
            "{}: jars button clipped",
            qty.label()
        );
    }
}

#[test]
fn installed_instruments_keep_the_following_actions_in_place() {
    let mut gui = game();
    let ctx = context();
    let size = vec2(360.0, 1600.0);
    let out = settle(&ctx, size, |ui| gui.records_ui(ui));
    let before = text_rect(&out, "Quick check", size).unwrap();
    gui.app.current_apiary_mut().stores.gateway = true;
    gui.app.current_hive_mut().obs.scale = true;
    gui.app.current_hive_mut().obs.counter = true;
    gui.app.current_hive_mut().obs.acoustic = true;
    let out = settle(&ctx, size, |ui| gui.records_ui(ui));
    assert_eq!(text_rect(&out, "Quick check", size).unwrap(), before);
}

#[test]
fn management_sections_and_long_job_queues_remain_scrollable() {
    let mut gui = game();
    gui.keepers_open = true;
    gui.app.wallet = 100_000;
    gui.app.workforce.record_keeping = true;
    gui.app.workforce.breeding.unlocked = true;
    for _ in 0..25 {
        gui.app.queue_work(0, 0, crate::app::keepers::Work::Feed);
    }
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let wanted = [
        "Quick check",
        "Full inspection",
        "Mark queen",
        "Queue batch from selected breeder ($80)",
        "Station at this yard and queue the drive",
        "Hire",
        "Accept",
        "Up",
        "Down",
        "Remove",
        "Condition",
        "Job results",
    ];
    let mut seen = std::collections::BTreeSet::new();
    for section in keepers::KeeperSection::ALL {
        let mut out = select_keeper_section(&mut gui, &ctx, size, section);
        if section == keepers::KeeperSection::Staff {
            click_keeper_control(&mut gui, &ctx, size, "Hire staff");
            out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
        }
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
            .unwrap();
        for _ in 0..160 {
            for label in wanted {
                if text_rect(&out, label, size).is_some() {
                    seen.insert(label);
                }
            }
            out = ctx.run_ui(
                input(
                    size,
                    wheel(bounds.center_bottom() - vec2(0.0, 30.0), vec2(0.0, -45.0)),
                ),
                |ui| gui.keepers_window(ui.ctx()),
            );
        }
    }
    let missing: Vec<_> = wanted.into_iter().filter(|s| !seen.contains(s)).collect();
    assert!(
        missing.is_empty(),
        "unreachable keeper controls: {missing:?}"
    );
}

#[test]
fn a_scrolled_job_condition_menu_can_change_the_intended_job() {
    use crate::app::keepers::{FollowCondition, Work};
    let mut gui = game();
    gui.keepers_open = true;
    gui.app.queue_work(0, 0, Work::Feed);
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let mut out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let bounds = ctx
        .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
        .unwrap();
    for _ in 0..20 {
        if text_rect(&out, "Condition", size).is_some() {
            break;
        }
        out = ctx.run_ui(
            input(size, wheel(bounds.center(), vec2(0.0, -50.0))),
            |ui| gui.keepers_window(ui.ctx()),
        );
    }
    let pos = text_rect(&out, "Condition", size).unwrap().center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.keepers_window(ui.ctx()));
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let label = format!("Inspect first; if {}", FollowCondition::LowStores.label());
    let pos = text_rect(&out, &label, size)
        .expect("condition popup is clipped")
        .center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.keepers_window(ui.ctx()));
    assert!(matches!(
        gui.app.workforce.keepers[0].queue[0].work,
        Work::InspectThen {
            condition: FollowCondition::LowStores,
            ..
        }
    ));
}

#[test]
fn full_narrow_layout_can_fold_the_sidebar_and_cancel_a_split() {
    let mut gui = game();
    gui.view = GuiView::Split;
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| {
        gui.draw(ui);
    });
    let fold = text_rect(&out, "»", size)
        .expect("sidebar fold button is clipped")
        .center();
    let _ = ctx.run_ui(input(size, click(fold)), |ui| {
        gui.draw(ui);
    });
    assert!(!gui.status_open);
    let mut out = settle(&ctx, size, |ui| {
        gui.draw(ui);
    });
    for _ in 0..30 {
        if let Some(cancel) = text_rect(&out, "Cancel", size) {
            let _ = ctx.run_ui(input(size, click(cancel.center())), |ui| {
                gui.draw(ui);
            });
            assert_eq!(gui.view, GuiView::Yard);
            return;
        }
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(160.0, 300.0), vec2(0.0, -60.0))),
            |ui| {
                gui.draw(ui);
            },
        );
    }
    panic!("full-layout split Cancel is unreachable");
}

#[test]
fn dashboard_actions_can_be_reached_by_horizontal_scrolling() {
    let gui = game();
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let mut out = settle(&ctx, size, |ui| {
        operation::draw(ui, &gui.app);
    });
    let label = format!("🥣 ${}", crate::sim::FEED_COST);
    for _ in 0..30 {
        if let Some(rect) = text_rect(&out, &label, size) {
            let mut action = None;
            let _ = ctx.run_ui(input(size, click(rect.center())), |ui| {
                action = operation::draw(ui, &gui.app);
            });
            assert!(matches!(action, Some(operation::OpAction::Feed(0))));
            return;
        }
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(200.0, 280.0), vec2(-80.0, 0.0))),
            |ui| {
                operation::draw(ui, &gui.app);
            },
        );
    }
    panic!("dashboard feed button is unreachable by horizontal scrolling");
}

#[test]
fn dashboard_expanded_crowding_and_thermal_advice_keeps_rows_reachable_on_small_screen() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    let mut gui = game();
    let tick = gui.app.clock.tick;
    let hive = gui.app.current_hive_mut();
    for frame in &mut hive.frames {
        frame.cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.frames[0].cells[0] = Cell::Egg { age: 0 };
    hive.brood_temp = 30.0;
    hive.obs.probes = vec![Some(crate::sim::observation::Probe::default()); hive.boxes()];
    hive.recount();
    hive.collect_instruments(tick, true);
    hive.inspect(tick);
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| {
        operation::draw(ui, &gui.app);
    });
    let toggle = text_rect(&out, "Recorded space and thermal checks", size).unwrap();
    let _ = ctx.run_ui(input(size, click(toggle.center())), |ui| {
        operation::draw(ui, &gui.app);
    });
    let mut out = settle(&ctx, size, |ui| {
        operation::draw(ui, &gui.app);
    });
    let advice_clip = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("Space at inspection") => {
                Some(s.clip_rect)
            }
            _ => None,
        })
        .expect("detailed advice did not expand");
    assert!(advice_clip.height() <= 165.0, "{advice_clip:?}");
    let header = text_rect(&out, "Yard / hive", size)
        .expect("expanded advice pushed colony rows out of the viewport");
    let scroll_at = egui::pos2(200.0, header.bottom() + 20.0);
    let label = format!("🥣 ${}", crate::sim::FEED_COST);
    for _ in 0..30 {
        if let Some(rect) = text_rect(&out, &label, size) {
            let mut action = None;
            let _ = ctx.run_ui(input(size, click(rect.center())), |ui| {
                action = operation::draw(ui, &gui.app);
            });
            assert!(matches!(action, Some(operation::OpAction::Feed(0))));
            return;
        }
        out = ctx.run_ui(input(size, wheel(scroll_at, vec2(-80.0, 0.0))), |ui| {
            operation::draw(ui, &gui.app);
        });
    }
    panic!("expanded advice prevented reaching the colony action");
}

#[test]
fn completion_skips_restore_the_starting_state_and_respect_interruptions() {
    use crate::app::keepers::Work;
    for speed in [Speed::Paused, Speed::X1, Speed::X256] {
        let mut gui = game();
        gui.app.speed = speed;
        gui.app.queue_work(0, 0, Work::QuickInspect);
        gui.start_skip();
        for _ in 0..10_000 {
            gui.run_skip();
            if gui.skipping.is_none() {
                break;
            }
        }
        assert!(gui.skipping.is_none());
        assert_eq!(gui.app.workforce.completed, 1);
        assert_eq!(gui.app.speed, speed);
        if speed == Speed::Paused {
            let tick = gui.app.clock.tick;
            gui.drive();
            gui.drive();
            assert_eq!(gui.app.clock.tick, tick);
        }
    }
    let mut gui = game();
    gui.app.queue_work(0, 0, Work::QuickInspect);
    gui.start_skip();
    gui.toggle_pause();
    assert!(gui.skipping.is_none());
    assert_eq!(gui.app.speed, Speed::Paused);
    gui.start_skip();
    gui.choose_speed(Speed::X4);
    assert!(gui.skipping.is_none());
    assert_eq!(gui.app.speed, Speed::X4);
    gui.start_skip();
    gui.toggle_pause();
    gui.toggle_pause();
    assert_eq!(
        gui.app.speed,
        Speed::X4,
        "manual stop must retain the resumable speed"
    );
    gui.start_skip();
    gui.app.speed = Speed::Paused;
    gui.run_skip();
    assert!(gui.skipping.is_none());
    assert_eq!(gui.app.speed, Speed::Paused);
    gui.app.workforce.keepers[0].queue.clear();
    gui.start_skip();
    assert!(gui.skipping.is_none());
}

#[test]
fn completion_skips_allow_idle_colleagues_and_stop_when_all_work_is_cancelled() {
    use crate::app::keepers::Work;
    for working in [0, 1] {
        let mut gui = game();
        let candidate = gui.app.staff_candidates().remove(0);
        gui.app.hire_keeper(candidate.id);
        gui.app.workforce.selected = working;
        gui.app.queue_work(0, 0, Work::QuickInspect);
        gui.app.speed = Speed::Paused;
        gui.start_skip();
        assert!(gui.skipping.is_some());
        for _ in 0..10_000 {
            gui.run_skip();
            if gui.skipping.is_none() {
                break;
            }
        }
        assert!(gui.skipping.is_none());
        assert_eq!(gui.app.workforce.completed, 1);
        assert_eq!(gui.app.workforce.keepers[working].jobs_done, 1);
        assert_eq!(gui.app.speed, Speed::Paused);
        gui.app.queue_work(0, 0, Work::QuickInspect);
        gui.start_skip();
        gui.app.edit_work_queue(working, 0, None);
        let tick = gui.app.clock.tick;
        gui.run_skip();
        assert!(gui.skipping.is_none());
        assert_eq!(gui.app.clock.tick, tick);
        assert_eq!(gui.app.speed, Speed::Paused);
    }
}

#[test]
fn manual_harvest_defaults_to_packing_and_can_queue_bulk_without_jars() {
    use crate::app::keepers::Work;
    for bulk in [false, true] {
        let mut gui = game();
        gui.view = GuiView::Comb;
        gui.app.current_apiary_mut().stores.extractor = true;
        gui.app.current_apiary_mut().stores.jars = 10;
        gui.plan_harvest(vec![0]);
        assert!(matches!(
            gui.harvest.as_ref().unwrap().work,
            Work::Harvest { max_jars: None, .. }
        ));
        let ctx = context();
        let size = vec2(480.0, 360.0);
        let mut out = settle(&ctx, size, |ui| gui.harvest_window(ui.ctx()));
        if bulk {
            let pos = text_rect(&out, "Keep in bulk", size).unwrap().center();
            let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.harvest_window(ui.ctx()));
        }
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::new(Some("Harvest output"))))
            .unwrap();
        for _ in 0..15 {
            if text_rect(&out, "Queue harvest", size).is_some() {
                break;
            }
            out = ctx.run_ui(
                input(size, wheel(bounds.center(), vec2(0.0, -50.0))),
                |ui| gui.harvest_window(ui.ctx()),
            );
        }
        let pos = text_rect(&out, "Queue harvest", size)
            .expect("confirmation must scroll into view")
            .center();
        let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.harvest_window(ui.ctx()));
        assert!(gui.harvest.is_none());
        let queued = &gui.app.workforce.keepers[0].queue[0];
        assert!(
            matches!(&queued.work, Work::Harvest { max_jars, .. } if *max_jars == if bulk { Some(0) } else { None })
        );
        if bulk {
            assert_eq!(gui.app.current_apiary().stores.jars, 10);
        }
    }
}

#[test]
fn calendar_keeps_names_fixed_and_only_reveals_current_month_on_request() {
    let mut gui = game();
    gui.calendar_open = true;
    let ctx = context();
    let size = vec2(360.0, 600.0);
    let out = settle(&ctx, size, |ui| gui.calendar_window(ui.ctx()));
    assert!(
        text_rect(&out, "Sep", size).is_some(),
        "current month should be visible on first open"
    );
    let names = text_rect(&out, "Flower / flow", size).unwrap();
    let pointer = egui::pos2(270.0, names.center().y + 40.0);
    for _ in 0..10 {
        let _ = ctx.run_ui(input(size, wheel(pointer, vec2(120.0, 0.0))), |ui| {
            gui.calendar_window(ui.ctx())
        });
    }
    let out = settle(&ctx, size, |ui| gui.calendar_window(ui.ctx()));
    assert!(text_rect(&out, "Jan", size).is_some());
    assert_eq!(text_rect(&out, "Flower / flow", size).unwrap(), names);
    assert!(
        text_rect(&out, "Sep", size).is_none(),
        "must not steal manual scroll position"
    );
    let pos = text_rect(&out, "Current month", size).unwrap().center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.calendar_window(ui.ctx()));
    let out = settle(&ctx, size, |ui| gui.calendar_window(ui.ctx()));
    assert!(text_rect(&out, "Sep", size).is_some());
}

#[test]
fn calendar_month_headings_remain_visible_over_the_last_rows() {
    let mut gui = game();
    gui.calendar_open = true;
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.calendar_window(ui.ctx()));
    let month = text_rect(&out, "Sep", size).unwrap();
    let heading = text_rect(&out, "Flower / flow", size).unwrap();
    for _ in 0..20 {
        let _ = ctx.run_ui(
            input(
                size,
                wheel(heading.center() + vec2(0.0, 60.0), vec2(0.0, -100.0)),
            ),
            |ui| gui.calendar_window(ui.ctx()),
        );
    }
    let out = settle(&ctx, size, |ui| gui.calendar_window(ui.ctx()));
    assert!(text_rect(&out, "Pollen", size).is_some());
    assert_eq!(text_rect(&out, "Sep", size).unwrap(), month);
    assert_eq!(text_rect(&out, "Flower / flow", size).unwrap(), heading);
}

#[test]
fn long_dialogs_recover_after_viewport_shrink_and_keep_deliberate_resizing() {
    for (title, draw) in [
        (
            "Keepers and jobs",
            GuiApp::keepers_window as fn(&mut GuiApp, &egui::Context),
        ),
        ("📅 Flow calendar", GuiApp::calendar_window),
        ("💰 Market & supplies", GuiApp::shop_window),
    ] {
        let mut gui = game();
        gui.keepers_open = true;
        gui.calendar_open = true;
        gui.shop_open = true;
        let ctx = context();
        let size = vec2(1280.0, 800.0);
        let id = egui::Id::new(Some(title));
        let bounds = || ctx.memory(|m| m.area_rect(id)).unwrap();
        settle(&ctx, size, |ui| draw(&mut gui, ui.ctx()));
        let large = bounds();
        assert!(large.height() > 600.0, "{title}: {large:?}");
        settle(&ctx, vec2(360.0, 360.0), |ui| draw(&mut gui, ui.ctx()));
        assert!(bounds().height() < 340.0);
        settle(&ctx, size, |ui| draw(&mut gui, ui.ctx()));
        assert!(
            (bounds().height() - large.height()).abs() < 2.0,
            "{title}: restored {:?}",
            bounds()
        );
        if title != "Keepers and jobs" {
            continue;
        }
        for (drag_size, shrink) in [(size, 230.0), (vec2(480.0, 360.0), 80.0)] {
            settle(&ctx, drag_size, |ui| draw(&mut gui, ui.ctx()));
            let before_drag = bounds().height();
            let start = bounds().center_bottom() - vec2(0.0, 1.0);
            let end = start - vec2(0.0, shrink);
            let _ = ctx.run_ui(
                input(
                    drag_size,
                    vec![
                        egui::Event::PointerMoved(start),
                        egui::Event::PointerButton {
                            pos: start,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                ),
                |ui| draw(&mut gui, ui.ctx()),
            );
            let _ = ctx.run_ui(
                input(drag_size, vec![egui::Event::PointerMoved(end)]),
                |ui| draw(&mut gui, ui.ctx()),
            );
            let _ = ctx.run_ui(
                input(
                    drag_size,
                    vec![egui::Event::PointerButton {
                        pos: end,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    }],
                ),
                |ui| draw(&mut gui, ui.ctx()),
            );
            settle(&ctx, drag_size, |ui| draw(&mut gui, ui.ctx()));
            let chosen = bounds().height();
            assert!(
                chosen < before_drag - shrink * 0.5,
                "drag must resize: {chosen}"
            );
            settle(&ctx, vec2(480.0, 360.0), |ui| draw(&mut gui, ui.ctx()));
            settle(&ctx, size, |ui| draw(&mut gui, ui.ctx()));
            assert!(
                (bounds().height() - chosen).abs() < 2.0,
                "user height was lost"
            );
        }
    }
}

#[test]
fn colony_banners_do_not_cover_or_move_time_controls() {
    let mut gui = game();
    let ctx = context();
    let size = vec2(480.0, 360.0);
    let out = settle(&ctx, size, |ui| {
        gui.draw(ui);
    });
    let speed = text_rect(&out, "256×", size).unwrap();
    let skip = text_rect(&out, "Next completion", size).unwrap();
    gui.app
        .current_hive_mut()
        .note(MsgLevel::Alert, "A swarm has issued");
    let out = settle(&ctx, size, |ui| {
        gui.draw(ui);
    });
    assert_eq!(text_rect(&out, "256×", size).unwrap(), speed);
    assert_eq!(text_rect(&out, "Next completion", size).unwrap(), skip);
    let (_, icon) = msg_style(MsgLevel::Alert);
    let banner = text_rect(&out, &format!("{icon} A swarm has issued"), size).unwrap();
    assert!(banner.top() > speed.bottom().max(skip.bottom()));
}

#[test]
fn keeper_summary_stays_visible_when_scrolling_and_itinerary_ids_are_hidden() {
    let mut gui = game();
    gui.keepers_open = true;
    for _ in 0..20 {
        gui.app
            .queue_work(0, 0, crate::app::keepers::Work::QuickInspect);
    }
    let ctx = context();
    let size = vec2(480.0, 360.0);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    let summary = text_rect(&out, "You: 20 queued", size).unwrap();
    for _ in 0..15 {
        let _ = ctx.run_ui(
            input(size, wheel(egui::pos2(250.0, 220.0), vec2(0.0, -200.0))),
            |ui| gui.keepers_window(ui.ctx()),
        );
    }
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert_eq!(text_rect(&out, "You: 20 queued", size).unwrap(), summary);
    assert!(text_rect(&out, "Job results", size).is_some());
    assert!(text_rect(&out, "Itinerary and estimated arrival times", size).is_some());
}

#[test]
fn itinerary_expansion_stays_with_its_keeper_after_selection_and_dismissal() {
    let mut gui = game();
    gui.keepers_open = true;
    gui.app.business.reputation = 5;
    for candidate in gui.app.staff_candidates() {
        gui.app.hire_keeper(candidate.id);
    }
    assert_eq!(gui.app.workforce.keepers.len(), 3);
    gui.app.workforce.selected = 2;
    gui.app.queue_work(0, 0, crate::app::keepers::Work::Inspect);
    let (label, tick) = gui.app.work_eta(2).pop().unwrap();
    let arrival = format!("{label}: {}", gui.app.when(tick));
    let ctx = context();
    let size = vec2(1280.0, 900.0);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(text_rect(&out, &arrival, size).is_none());
    let headers: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.job.text == "Itinerary and estimated arrival times" =>
            {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(headers.len(), 3);
    let _ = ctx.run_ui(input(size, click(headers[1].center())), |ui| {
        gui.keepers_window(ui.ctx())
    });
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(
        text_rect(&out, &arrival, size).is_none(),
        "opening another keeper must not expand this itinerary"
    );
    let _ = ctx.run_ui(input(size, click(headers[2].center())), |ui| {
        gui.keepers_window(ui.ctx())
    });
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(text_rect(&out, &arrival, size).is_some());
    gui.app.workforce.selected = 0;
    gui.app.dismiss_keeper(1);
    assert_eq!(gui.app.workforce.keepers.len(), 2);
    let out = settle(&ctx, size, |ui| gui.keepers_window(ui.ctx()));
    assert!(
        text_rect(&out, &arrival, size).is_some(),
        "the remaining keeper must retain their expanded itinerary at the new index"
    );
}

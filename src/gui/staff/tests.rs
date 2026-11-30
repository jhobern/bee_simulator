use super::*;
use crate::gui::control_tests::{click, context, input, settle, text_rect, wheel};

#[test]
fn staff_orders_preview_and_hiring_are_reachable_on_a_narrow_panel() {
    let mut gui = GuiApp::with_app(App::with_seed_map(
        42,
        crate::sim::MapKind::Procedural { w: 32, h: 32 },
    ));
    gui.app.workforce.keepers[0]
        .orders
        .push(StandingOrder::new(Rule::FeedLow));
    let size = vec2(360.0, 360.0);
    let ctx = context();
    let draw = |gui: &mut GuiApp, ui: &mut egui::Ui| {
        egui::ScrollArea::vertical().show(ui, |ui| gui.staff_ui(ui));
    };
    let mut out = settle(&ctx, size, |ui| draw(&mut gui, ui));
    let hire = text_rect(&out, "Hire staff", size).expect("hiring section reachable");
    out = ctx.run_ui(input(size, click(hire.center())), |ui| draw(&mut gui, ui));
    let mut hire_seen = text_rect(&out, "Hire", size).is_some();
    let mut order_seen = false;
    let mut preview_seen = false;
    let mut add_seen = false;
    for _ in 0..55 {
        hire_seen |= text_rect(&out, "Hire", size).is_some();
        order_seen |= text_rect(&out, "Earlier in ties", size).is_some();
        preview_seen |= text_rect(&out, "Next morning evaluation", size).is_some();
        add_seen |= text_rect(&out, "Add: Harvest frames last seen 80% capped", size).is_some();
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(180.0, 180.0), vec2(0.0, -65.0))),
            |ui| draw(&mut gui, ui),
        );
    }

    assert!(
        hire_seen && order_seen && preview_seen && add_seen,
        "hire={hire_seen}, edit={order_seen}, preview={preview_seen}, add={add_seen}"
    );
}

#[test]
fn reordering_ties_updates_the_visible_preview() {
    let mut gui = GuiApp::with_app(App::with_seed_map(
        42,
        crate::sim::MapKind::Procedural { w: 32, h: 32 },
    ));
    gui.app.workforce.keepers[0].orders = vec![
        StandingOrder::new(Rule::FeedLow),
        StandingOrder::new(Rule::InspectStale),
    ];
    let ctx = context();
    let size = vec2(360.0, 360.0);
    let draw = |gui: &mut GuiApp, ui: &mut egui::Ui| {
        egui::ScrollArea::vertical().show(ui, |ui| gui.staff_ui(ui));
    };
    let mut out = settle(&ctx, size, |ui| draw(&mut gui, ui));
    let mut clicked = false;
    let mut preview_seen = false;
    for _ in 0..65 {
        if !clicked && let Some(button) = text_rect(&out, "Later in ties", size) {
            out = ctx.run_ui(input(size, click(button.center())), |ui| draw(&mut gui, ui));
            assert_eq!(
                gui.app.workforce.keepers[0].orders[0].rule,
                Rule::InspectStale
            );
            clicked = true;
        }
        preview_seen |= text_rect(
            &out,
            "1. Inspect after days since last visit (priority 10, list position 1)",
            size,
        )
        .is_some();
        out = ctx.run_ui(
            input(size, wheel(egui::pos2(180.0, 180.0), vec2(0.0, -65.0))),
            |ui| draw(&mut gui, ui),
        );
    }
    assert!(clicked && preview_seen);
}

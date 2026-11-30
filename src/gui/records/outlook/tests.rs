use super::*;
use crate::gui::control_tests::{click, context, input, settle, text_rect};
use crate::sim::{Region, flora::Species, observation::QuickReading, time::DAYS_PER_MONTH};

fn game() -> GuiApp {
    let mut gui = GuiApp::with_app(App::with_seed_map(
        42,
        crate::sim::MapKind::Procedural { w: 32, h: 32 },
    ));
    let calendar = FlowCalendar::build(&gui.app.world);
    gui.app.buy_seasonal_forecast(&calendar);
    gui.calendar = Some(((gui.app.world.seed, gui.app.worldgen_count), calendar));
    gui
}

fn open_outlook(gui: &mut GuiApp, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
    let out = settle(ctx, size, |ui| gui.forecast_ui(ui));
    let pos = text_rect(&out, "Seasonal forecast", size).unwrap().center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.forecast_ui(ui));
    settle(ctx, size, |ui| gui.forecast_ui(ui))
}

fn texts(out: &egui::FullOutput) -> Vec<String> {
    fn collect(shape: &egui::Shape, result: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => result.push(t.galley.job.text.clone()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, result);
                }
            }
            _ => {}
        }
    }
    let mut result = Vec::new();
    for shape in &out.shapes {
        collect(&shape.shape, &mut result);
    }
    result
}

#[test]
fn outlook_ranges_preserve_small_values_and_distinct_endpoints() {
    for (low, high) in [
        (0.0, 0.00004),
        (0.12, 0.38),
        (1.00001, 1.00002),
        (1234.0, 9876.0),
    ] {
        let range = forage_range(low, high);
        let (a, b) = range.split_once('–').unwrap();
        let a = a.replace(',', "").parse::<f32>().unwrap();
        let b = b.replace(',', "").parse::<f32>().unwrap();
        assert!(b > a, "{low}–{high} collapsed to {range}");
        assert!((a - low).abs() <= low * 0.01);
        assert!((b - high).abs() <= high * 0.01);
    }
    assert_eq!(forage_range(0.0, 0.0), "0–0");
    assert_eq!(forage_range(f32::NAN, 1.0), "unknown");
    assert_eq!(forage_range(2.0, 1.0), "unknown");
}

#[test]
fn outlook_dates_and_expiry_follow_the_compressed_calendar() {
    let gui = game();
    let forecast = gui.app.workforce.forecast.as_ref().unwrap();
    assert_eq!(bulletin_date(forecast.starts), "Year 1 · Oct 1 00:00");
    assert_eq!(bulletin_date(forecast.ends), "Year 1 · Nov 1 00:00");
    assert!(bulletin_status(forecast, forecast.starts - 1).contains("UPCOMING"));
    assert!(bulletin_status(forecast, forecast.starts).contains("CURRENT"));
    assert!(bulletin_status(forecast, forecast.ends - 1).contains("CURRENT"));
    assert!(bulletin_status(forecast, forecast.ends).contains("EXPIRED"));
    assert_eq!(
        bulletin_date(DAYS_PER_YEAR * TICKS_PER_DAY),
        "Year 2 · Sep 1 00:00"
    );
}

#[test]
fn outlook_renders_selected_region_first_and_distinguishes_unmapped_from_zero() {
    let mut gui = game();
    let here = gui.app.current_apiary().region();
    let other = Region::ALL.into_iter().find(|&r| r != here).unwrap();
    let forecast = gui.app.workforce.forecast.as_mut().unwrap();
    let mut selected = forecast
        .regions
        .iter()
        .find(|r| r.region == here)
        .unwrap()
        .clone();
    selected.sites = 1;
    selected.nectar_low = 0.12;
    selected.nectar_high = 0.38;
    let mut unmapped = selected.clone();
    unmapped.region = other;
    unmapped.sites = 0;
    forecast.regions = vec![unmapped, selected];
    gui.app.clock.tick = forecast.ends;
    let ctx = context();
    let size = vec2(1200.0, 1800.0);
    let out = open_outlook(&mut gui, &ctx, size);
    let labels = texts(&out);
    assert!(labels.iter().any(|s| s.contains("Nectar 0.120–0.380")));
    assert!(labels.iter().any(|s| s.contains("EXPIRED")));
    for prefix in ["Purchased:", "Current date:", "Valid from:"] {
        assert!(labels.iter().any(|s| s.starts_with(prefix)));
    }
    let pos = text_rect(&out, "Compare other regions — public potential", size)
        .unwrap()
        .center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.forecast_ui(ui));
    let labels = texts(&settle(&ctx, size, |ui| gui.forecast_ui(ui)));
    let first = labels
        .iter()
        .position(|s| s.starts_with("Selected yard:"))
        .unwrap();
    let second = labels.iter().position(|s| s == other.name()).unwrap();
    assert!(first < second);
    assert!(
        labels
            .iter()
            .any(|s| s.contains("No mapped flowering sites"))
    );
    assert_eq!(
        labels.iter().filter(|s| s.starts_with("Nectar ")).count(),
        1
    );
}

#[test]
fn outlook_flower_link_opens_its_region_without_using_colony_state() {
    let mut gui = game();
    let here = gui.app.current_apiary().region();
    let forecast = gui.app.workforce.forecast.as_mut().unwrap();
    let region = forecast
        .regions
        .iter_mut()
        .find(|r| r.region == here)
        .unwrap();
    region.sites = 1;
    region.flowers = vec![Species::WhiteClover];
    gui.app.clock.tick = forecast.ends + DAYS_PER_MONTH * TICKS_PER_DAY;
    gui.app.current_hive_mut().obs = Default::default();
    let saved = serde_json::to_value(&gui.app.workforce.forecast).unwrap();
    let wallet = gui.app.wallet;
    let ctx = context();
    let size = vec2(1200.0, 1800.0);
    let out = open_outlook(&mut gui, &ctx, size);
    let before = texts(&out);
    gui.app.current_hive_mut().obs.quick = Some(QuickReading {
        tick: 0,
        population: 200.0,
        food: 123.0,
    });
    gui.app.current_hive_mut().bees.clear();
    let out = settle(&ctx, size, |ui| gui.forecast_ui(ui));
    assert_eq!(
        texts(&out),
        before,
        "unknown/stale/live colony data must not alter public outlook"
    );
    let pos = text_rect(&out, Species::WhiteClover.name(), size)
        .unwrap()
        .right_center()
        - vec2(2.0, 0.0);
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.forecast_ui(ui));
    assert!(gui.calendar_open);
    assert_eq!(gui.calendar_region, Some(here));
    assert_eq!(gui.app.wallet, wallet);
    assert_eq!(
        serde_json::to_value(&gui.app.workforce.forecast).unwrap(),
        saved
    );
}

#[test]
fn outlook_free_calendar_does_not_require_a_bulletin_or_money() {
    let mut gui = game();
    gui.app.workforce.forecast = None;
    gui.app.wallet = 0;
    let ctx = context();
    let size = vec2(1200.0, 1200.0);
    let out = open_outlook(&mut gui, &ctx, size);
    let pos = text_rect(&out, "Free flow calendar — selected yard", size)
        .unwrap()
        .center();
    let _ = ctx.run_ui(input(size, click(pos)), |ui| gui.forecast_ui(ui));
    assert!(gui.calendar_open);
    assert_eq!(gui.calendar_region, Some(gui.app.current_apiary().region()));
    assert!(gui.app.workforce.forecast.is_none());
    assert_eq!(gui.app.wallet, 0);
}

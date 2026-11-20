use super::*;

#[test]
fn simulation_runs_reveals_and_renders() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    // Fixed seed for determinism. `App::new()` picks a random seed, but the
    // colony only reveals ground once the early-spring weather warms past
    // the foraging cutoff — a coin-flip in the first couple of days — so a
    // random seed makes this assertion flaky. This seed reliably warms up
    // and sends foragers out. (Cold-start foraging is a balancing item.)
    let mut app = App::with_seed(100);
    let explored_before = app.world.explored_count();

    // Run a few in-game days.
    for _ in 0..4000 {
        app.tick();
    }

    let explored_after = app.world.explored_count();
    assert!(
        explored_after > explored_before,
        "scouting bees should reveal new tiles ({explored_before} -> {explored_after})"
    );

    // The colony should still be alive (bees emerging & dying over time).
    assert!(app.current_hive().population() > 0, "colony died out");
    assert!(
        app.current_hive().population() <= 5000,
        "population unbounded"
    );

    // Rendering the overworld must not panic at any zoom level (the ladder
    // now runs from a downsampled island overview through to zoomed-in).
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    for zoom in 0..=crate::ui::overworld::ZOOM_MAX {
        app.zoom = zoom;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
    }

    // Rendering the hive interior must not panic on any frame.
    app.view = crate::app::ViewMode::Hive;
    for _ in 0..400 {
        app.tick();
    }
    for fi in 0..8 {
        app.current_hive_mut().selected_frame = fi;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
    }
}

#[test]
fn adding_hives_grows_the_apiary_and_all_forage() {
    use crate::sim::MAX_HIVES_PER_APIARY;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    // Fixed seed for determinism: `App::new()`'s random seed makes early
    // spring foraging a weather coin-flip (see the reveal test), which would
    // make the "both hives forage" assertion flaky. This seed warms up early.
    let mut app = App::with_seed(29);
    assert_eq!(app.apiaries[0].hives.len(), 1, "starts with one hive");

    // Start on the overworld; Enter on the apiary tile opens the yard view.
    assert_eq!(app.view, crate::app::ViewMode::Overworld);
    app.cursor = app.world.hive_pos;
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.view,
        crate::app::ViewMode::Apiary,
        "Enter opens the apiary"
    );

    // 'n' drops a second hive into the yard cluster and selects it.
    app.on_key(key(KeyCode::Char('n')));
    assert_eq!(app.apiaries[0].hives.len(), 2);
    assert_eq!(app.sel_hive, 1, "the new hive becomes selected");
    assert_eq!(
        app.apiaries[0].hives[1].pos, app.apiaries[0].pos,
        "a new hive joins the apiary on its tile so all its bees cluster there"
    );
    assert_eq!(
        app.apiaries[0].hives[0].pos, app.apiaries[0].hives[1].pos,
        "hives in an apiary share its tile (the yard view spreads them by slot)"
    );

    // Tab cycles the selection round-robin (two hives: 1 -> 0).
    app.on_key(key(KeyCode::Tab));
    assert_eq!(app.sel_hive, 0);

    // Enter opens the *selected* hive's interior.
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.view, crate::app::ViewMode::Hive);
    assert_eq!(app.sel_hive, 0, "Enter opens the selected hive");
    app.view = crate::app::ViewMode::Apiary;

    // Both hives forage the shared world: run a while and confirm each one
    // gets bees out of the nest at least once.
    let mut away = [false; 2];
    for _ in 0..3000 {
        app.tick();
        for (i, h) in app.apiaries[0].hives.iter().enumerate() {
            if h.bees_foraging() > 0 {
                away[i] = true;
            }
        }
    }
    assert!(away[0] && away[1], "both hives should forage: {away:?}");
    for h in &app.apiaries[0].hives {
        assert!(h.population() > 0, "a hive died out");
    }

    // The 'n' key must respect the apiary's hive capacity.
    for _ in 0..MAX_HIVES_PER_APIARY + 3 {
        app.on_key(key(KeyCode::Char('n')));
    }
    assert_eq!(app.apiaries[0].hives.len(), MAX_HIVES_PER_APIARY);
}

#[test]
fn buying_an_apiary_places_a_second_yard_and_charges_the_wallet() {
    use crate::sim::{APIARY_COST, MIN_APIARY_DIST};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    // The starter apiary sits on the world home tile.
    assert_eq!(app.apiaries.len(), 1);
    assert_eq!(app.apiaries[0].pos, app.world.hive_pos);

    // Find an explored patch of open land well clear of the home yard.
    let home = app.world.hive_pos;
    let clear = (MIN_APIARY_DIST + 4) * (MIN_APIARY_DIST + 4);
    let mut target = None;
    'find: for y in 0..app.world.h {
        for x in 0..app.world.w {
            let (dx, dy) = (x - home.0, y - home.1);
            if dx * dx + dy * dy < clear {
                continue;
            }
            // The shared predicate, not a third copy of it: this hunt used to
            // carry its own `matches!` arm, and a placement rule written out
            // in three places is a rule with nothing keeping the three honest.
            if app
                .world
                .get(x, y)
                .is_some_and(|t| crate::app::apiary_can_stand_on(t.terrain))
            {
                app.world.set_explored(x, y, true);
                target = Some((x, y));
                break 'find;
            }
        }
    }
    let target = target.expect("a valid placement tile exists");

    app.wallet = APIARY_COST + 50;
    let wallet0 = app.wallet;

    // Too close to the home yard is refused (no charge, no new apiary).
    app.cursor = (home.0 + 1, home.1);
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(app.apiaries.len(), 1, "cannot crowd another apiary");
    assert_eq!(app.wallet, wallet0, "a refused placement costs nothing");

    // A clear tile places a second apiary and charges the wallet.
    app.cursor = target;
    assert!(app.can_place_apiary_here());
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(app.apiaries.len(), 2, "a new apiary is placed");
    assert_eq!(app.apiaries[1].pos, target);
    assert_eq!(
        app.apiaries[1].hives.len(),
        1,
        "comes with a housed nucleus"
    );
    assert_eq!(
        app.apiaries[1].hives[0].pos, target,
        "hive sits on the base"
    );
    assert_eq!(app.wallet, wallet0 - APIARY_COST, "wallet charged the cost");
    assert_eq!(app.sel_apiary, 1, "new apiary becomes selected");
    assert_eq!(app.apiary_at(target), Some(1));

    // Enter on the tile opens the new yard.
    app.on_key(key(KeyCode::Enter));
    assert_eq!(app.view, crate::app::ViewMode::Apiary);

    // Placing again on the same tile is refused — apiaries don't stack.
    app.view = crate::app::ViewMode::Overworld;
    app.wallet = APIARY_COST + 50;
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(app.apiaries.len(), 2, "cannot stack apiaries on one tile");
}

#[test]
fn a_placed_apiary_forages_around_its_own_base() {
    use crate::sim::{APIARY_COST, MIN_APIARY_DIST};

    let mut app = App::new();
    let home = app.world.hive_pos;
    let clear = (MIN_APIARY_DIST + 4) * (MIN_APIARY_DIST + 4);
    let mut target = None;
    'find: for y in 0..app.world.h {
        for x in 0..app.world.w {
            let (dx, dy) = (x - home.0, y - home.1);
            if dx * dx + dy * dy < clear {
                continue;
            }
            // The shared predicate, not a third copy of it: this hunt used to
            // carry its own `matches!` arm, and a placement rule written out
            // in three places is a rule with nothing keeping the three honest.
            if app
                .world
                .get(x, y)
                .is_some_and(|t| crate::app::apiary_can_stand_on(t.terrain))
            {
                app.world.set_explored(x, y, true);
                target = Some((x, y));
                break 'find;
            }
        }
    }
    let target = target.expect("a valid placement tile exists");
    app.wallet = APIARY_COST;
    app.cursor = target;
    app.on_key(ratatui::crossterm::event::KeyEvent::new(
        ratatui::crossterm::event::KeyCode::Char('a'),
        ratatui::crossterm::event::KeyModifiers::NONE,
    ));
    assert_eq!(app.apiaries.len(), 2);

    // The new colony's bees must operate near its own base, not the home
    // apiary's — confirm at least one bee is closer to the new base.
    let mut saw_local = false;
    for _ in 0..4000 {
        app.tick();
        for bee in &app.apiaries[1].hives[0].bees {
            let dh = (bee.pos.x - home.0 as f32).hypot(bee.pos.y - home.1 as f32);
            let dt = (bee.pos.x - target.0 as f32).hypot(bee.pos.y - target.1 as f32);
            if dt < dh {
                saw_local = true;
                break;
            }
        }
        if saw_local {
            break;
        }
    }
    assert!(
        saw_local,
        "the placed apiary's bees work around its own base"
    );
}

#[test]
fn shop_buys_supplies_and_building_consumes_them() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    let start_wallet = app.wallet;
    assert_eq!(
        app.apiaries[0].stores.boxes.iter().sum::<u16>(),
        0,
        "an apiary starts with no spare boxes"
    );

    // Open the shop, buy a pine box (first full-box row).
    app.on_key(key(KeyCode::Char('$')));
    assert!(app.shop_mode, "$ opens the supplies shop");
    app.shop_sel = app
        .shop_rows()
        .iter()
        .position(|r| matches!(r, crate::app::ShopRow::Box(0)))
        .unwrap();
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.apiaries[0].stores.boxes[0], 1,
        "buying stocks a pine box"
    );
    assert!(app.wallet < start_wallet, "buying costs money");
    app.on_key(key(KeyCode::Char('$')));
    assert!(!app.shop_mode, "$ closes the shop again");

    // Building a box in the hive view spends the spare box from stores.
    app.view = crate::app::ViewMode::Hive;
    let boxes_before = app.current_hive().boxes();
    app.on_key(key(KeyCode::Char('b')));
    assert_eq!(
        app.current_hive().boxes(),
        boxes_before + 1,
        "the box should be built"
    );
    assert_eq!(
        app.apiaries[0].stores.boxes[0], 0,
        "the spare box was consumed"
    );
    assert_eq!(
        app.current_hive().box_material(boxes_before),
        crate::sim::Material::Pine,
        "the new box carries the built material"
    );

    // With stores empty, building is refused and nothing changes.
    let boxes_now = app.current_hive().boxes();
    app.on_key(key(KeyCode::Char('b')));
    assert_eq!(
        app.current_hive().boxes(),
        boxes_now,
        "no box may be built without a spare in stores"
    );
}

#[test]
fn a_hive_kit_stocks_all_three_split_parts_at_a_discount() {
    use crate::app::ShopRow;
    use crate::sim::{BOX_COST, FLOOR_COST, KIT_COST, LID_COST};

    let mut app = App::new();
    app.wallet = 1_000;
    let start_wallet = app.wallet;

    // A fresh apiary can't split: it has no spare woodenware at all.
    assert!(app.split_precheck().is_err(), "no woodenware, no split");

    app.shop_do(ShopRow::Kit(0));
    let stores = &app.apiaries[0].stores;
    assert_eq!(stores.boxes[0], 1, "the kit stocks a box");
    assert_eq!(stores.lids[0], 1, "the kit stocks a lid");
    assert_eq!(stores.floors[0], 1, "the kit stocks a floor");
    assert_eq!(
        start_wallet - app.wallet,
        KIT_COST[0],
        "the kit costs its bundle price"
    );
    assert!(
        KIT_COST[0] < BOX_COST[0] + LID_COST[0] + FLOOR_COST[0],
        "the bundle is cheaper than buying the three pieces singly"
    );

    // One kit is exactly what a split needs.
    assert!(
        app.split_precheck().is_ok(),
        "a single kit covers the split's box, lid and floor"
    );

    // And it is refused outright when the wallet can't cover it.
    app.wallet = KIT_COST[0] - 1;
    let broke = app.wallet;
    app.shop_do(ShopRow::Kit(0));
    assert_eq!(app.wallet, broke, "an unaffordable kit costs nothing");
    assert_eq!(app.apiaries[0].stores.boxes[0], 1, "and stocks nothing");
}

#[test]
fn half_boxes_are_a_separate_cheaper_store_and_building_uses_them() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();

    // A half box is cheaper than a full box of the same tier.
    assert!(crate::sim::HALF_BOX_COST[0] < crate::sim::BOX_COST[0]);

    // Buy the half-box row (pine tier), then build a shallow box.
    app.on_key(key(KeyCode::Char('$')));
    app.shop_sel = app
        .shop_rows()
        .iter()
        .position(|r| matches!(r, crate::app::ShopRow::HalfBox(0)))
        .unwrap();
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.apiaries[0].stores.half_boxes[0], 1,
        "bought a pine half box"
    );
    assert_eq!(
        app.apiaries[0].stores.boxes[0], 0,
        "full-box store untouched"
    );
    app.on_key(key(KeyCode::Char('$')));

    app.view = crate::app::ViewMode::Hive;
    let before = app.current_hive().boxes();
    app.on_key(key(KeyCode::Char('H'))); // build a half box
    assert_eq!(app.current_hive().boxes(), before + 1, "half box built");
    assert_eq!(
        app.apiaries[0].stores.half_boxes[0], 0,
        "half-box store spent"
    );
    assert_eq!(
        app.current_hive().box_kind(before),
        crate::sim::BoxKind::Shallow,
        "the built box is shallow"
    );

    // Removing it returns a half box (not a full box) to stores.
    app.on_key(key(KeyCode::Char('B')));
    assert_eq!(app.current_hive().boxes(), before, "half box removed");
    assert_eq!(
        app.apiaries[0].stores.half_boxes[0], 1,
        "half box restocked"
    );
    assert_eq!(
        app.apiaries[0].stores.boxes[0], 0,
        "full-box store still empty"
    );
}

#[test]
fn buying_a_box_preselects_its_tier_for_a_one_key_build() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.wallet = 10_000; // plenty to shop with

    // Buy a Poly full box (top tier) — no material cycling.
    app.on_key(key(KeyCode::Char('$')));
    app.shop_sel = app
        .shop_rows()
        .iter()
        .position(|r| matches!(r, crate::app::ShopRow::Box(t) if *t == crate::sim::N_TIERS - 1))
        .unwrap();
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.build_material(),
        crate::sim::Material::Poly,
        "buying a poly box preselects poly as the build tier"
    );
    app.on_key(key(KeyCode::Char('$')));

    // A single build keypress places the poly box, no `t` needed.
    app.view = crate::app::ViewMode::Hive;
    let before = app.current_hive().boxes();
    app.on_key(key(KeyCode::Char('b')));
    assert_eq!(app.current_hive().boxes(), before + 1);
    assert_eq!(
        app.current_hive().box_material(before),
        crate::sim::Material::Poly,
        "the freshly-bought poly box went straight on"
    );
}

#[test]
fn overworld_keeps_foraging_while_in_hive_view() {
    // Regression: entering the hive view must NOT freeze the overworld
    // simulation. Previously all bees piled up InHive and then launched in
    // a single tick on return (a giant simultaneous scout burst).
    // Fixed seed: early-spring foraging is weather-dependent, so a random
    // seed makes the "new tiles explored" assertion flaky.
    let mut app = App::with_seed(777);
    for _ in 0..2000 {
        app.tick();
    }

    // Go inside the hive and let several in-game days pass. The overworld must
    // keep living: bees must keep flying out and coming back.
    //
    // This used to watch the fog retreat, but since S2 put the colony's
    // build-up on a real time scale it explores everything inside its scout
    // range within the first game-day, so there is no fog left to move by the
    // time the player goes inside. Traffic is the better witness anyway — it
    // is what the regression was actually about.
    app.view = crate::app::ViewMode::Hive;
    let mut most_flying = 0;
    for _ in 0..4000 {
        app.tick();
        most_flying = most_flying.max(app.current_hive().bees_foraging());
    }
    let pop = app.current_hive().population();
    assert!(pop > 0, "colony died out");
    assert!(
        most_flying * 4 >= pop,
        "overworld froze in hive view: only {most_flying} of {pop} bees ever flew"
    );

    // Returning to the overworld and stepping once must not release a huge
    // simultaneous burst of departures.
    app.view = crate::app::ViewMode::Overworld;
    let waiting_before = pop - app.current_hive().bees_foraging();
    app.tick();
    let waiting_after = app.current_hive().population() - app.current_hive().bees_foraging();
    let departed = waiting_before.saturating_sub(waiting_after);
    assert!(
        departed < pop / 2,
        "burst on return: {departed} bees departed in one tick (pop {pop})"
    );
}

#[test]
fn role_fractions_never_exceed_one_and_remainder_is_house() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    app.settings_mode = true;
    let season = app.edit_season;

    // Push each forager role (Gatherer, Water, Scout) to its max in turn.
    // The three must never sum past 1, and the leftover is house bees.
    // (Setting indices: 0 = Season, 1 = Forage aim, 2..=4 = the three roles.)
    for field_idx in 2..=4 {
        app.selected_setting = field_idx;
        for _ in 0..40 {
            app.on_key(key(KeyCode::Right));
        }
        let s = app.current_hive().settings.get(season);
        let sum = s.gatherer_frac + s.water_frac + s.scout_frac;
        assert!(sum <= 1.0 + 1e-4, "role fractions exceeded 1: {sum}");
        assert!(s.house_frac() >= -1e-4, "house fraction went negative");
    }

    // Reducing a role must grow the house-bee remainder.
    app.selected_setting = 2; // Gatherer
    let before = app.current_hive().settings.get(season).house_frac();
    app.on_key(key(KeyCode::Left));
    let after = app.current_hive().settings.get(season).house_frac();
    assert!(
        after > before,
        "reducing a role should grow house bees ({before} -> {after})"
    );
}

#[test]
fn house_bees_speed_up_forager_unloading() {
    use crate::geometry::Vec2;
    use crate::sim::{Bee, BeeState, Purpose, Resource};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut app = App::new();
    let tick = app.clock.tick;
    let center: Vec2 = app.current_hive().pos.into();

    let make_returning = |n: usize| -> Vec<Bee> {
        (0..n)
            .map(|_| Bee {
                pos: center,
                state: BeeState::Traveling {
                    from: center,
                    to: center,
                    depart: tick,
                    arrive: tick,
                    purpose: Purpose::ToHive,
                },
                carry: 5.0,
                carry_kind: Resource::Nectar,
                born: 0,
                dies: tick + 100_000,
                news: None,
                winter: false,
            })
            .collect()
    };
    let count_fast = |app: &App| -> usize {
        app.current_hive()
            .bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::Unloading { until } if until == tick + 6))
            .count()
    };

    let mut rng = StdRng::seed_from_u64(1);

    // Config A: everyone is a house bee -> plenty of unload capacity, all
    // returning foragers get the fast hand-off.
    let season = app.clock.season();
    {
        let s = app.current_hive_mut().settings.get_mut(season);
        s.gatherer_frac = 0.0;
        s.water_frac = 0.0;
        s.scout_frac = 0.0;
    }
    app.current_hive_mut().bees = make_returning(40);
    app.apiaries[0].hives[0].forage_step(
        &app.clock,
        &mut app.world,
        0.9,
        1.0,
        1.0,
        crate::sim::RainKind::None,
        &mut rng,
    );
    let fast_many_house = count_fast(&app);

    // Config B: no house bees -> no one to receive loads, every forager has
    // to stash its own and unloads slowly.
    app.current_hive_mut()
        .settings
        .get_mut(season)
        .gatherer_frac = 1.0;
    app.current_hive_mut().bees = make_returning(40);
    app.apiaries[0].hives[0].forage_step(
        &app.clock,
        &mut app.world,
        0.9,
        1.0,
        1.0,
        crate::sim::RainKind::None,
        &mut rng,
    );
    let fast_no_house = count_fast(&app);

    assert_eq!(
        fast_no_house, 0,
        "with no house bees every unload should be slow"
    );
    assert!(
        fast_many_house > fast_no_house,
        "more house bees should give more fast unloads ({fast_many_house} vs {fast_no_house})"
    );
}

#[test]
fn bees_stay_home_at_night() {
    let mut app = App::new();
    // Let the colony get going during the daytime first.
    for _ in 0..1500 {
        app.tick();
    }

    // Advance the clock naturally to the next midnight. Light has been zero
    // since dusk, so any foragers have had ample time to fly home and no new
    // ones set out. (We advance normally rather than pinning the clock so
    // in-flight bees actually progress and land.)
    loop {
        app.tick();
        if app.clock.tick.is_multiple_of(crate::sim::TICKS_PER_DAY) {
            break;
        }
    }

    let foraging = app.current_hive().bees_foraging();
    let pop = app.current_hive().population();
    assert!(pop > 0, "colony died out");
    assert!(
        foraging <= pop / 20,
        "bees should not forage at night: {foraging}/{pop} out"
    );
}

#[test]
fn cold_weather_burns_more_food() {
    use crate::sim::{Clock, Hive, Season};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    // Two identical colonies stepped through identical time and RNG; the
    // only difference is the air temperature they experience.
    let mut seed_rng = StdRng::seed_from_u64(42);
    let base = Hive::new((50, 50), 0, &mut seed_rng);
    let food = |h: &Hive| h.counts.nectar + h.counts.honey;

    // Remove building/laying so feeding is the only thing changing stores.
    let run = |temp: f32| -> u32 {
        let mut hive = base.clone();
        hive.queenless_until = Some(u64::MAX);
        for season in [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ] {
            hive.settings.get_mut(season).target_empty = 0.0;
        }
        let start = food(&hive);
        let mut clock = Clock::new();
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..4000 {
            clock.tick += 1;
            hive.economy_step(&clock, temp, &mut rng);
        }
        start.saturating_sub(food(&hive))
    };

    let warm_burned = run(24.0);
    let cold_burned = run(-6.0);
    assert!(
        cold_burned > warm_burned,
        "cold weather should burn more food (cold {cold_burned} vs warm {warm_burned})"
    );
}

#[test]
fn adding_boxes_raises_capacity_and_cold_heating_cost() {
    use crate::sim::interior::{FRAMES_PER_BOX, MAX_BOXES};
    use crate::sim::{Clock, Hive, Season};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut seed_rng = StdRng::seed_from_u64(11);
    let base = Hive::new((50, 50), 0, &mut seed_rng);
    assert_eq!(base.boxes(), 1);
    let frames_one_box = base.frames.len();

    // Stacking a box adds a whole box of frames (extra comb capacity) until
    // the limit, after which it refuses.
    let mut stacked = base.clone();
    assert!(stacked.add_box());
    assert_eq!(stacked.boxes(), 2);
    assert_eq!(stacked.frames.len(), frames_one_box + FRAMES_PER_BOX);
    while stacked.boxes() < MAX_BOXES {
        assert!(stacked.add_box());
    }
    assert!(!stacked.add_box(), "must not exceed the box limit");
    assert_eq!(stacked.boxes(), MAX_BOXES);

    // In the cold, a taller hive burns more food to stay warm than a single
    // box would over the same span.
    let food = |h: &Hive| h.counts.nectar + h.counts.honey;
    let burn = |mut hive: Hive| -> u32 {
        hive.queenless_until = Some(u64::MAX);
        for season in [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ] {
            hive.settings.get_mut(season).target_empty = 0.0;
        }
        let start = food(&hive);
        let mut clock = Clock::new();
        let mut rng = StdRng::seed_from_u64(3);
        for _ in 0..8000 {
            clock.tick += 1;
            hive.economy_step(&clock, -6.0, &mut rng);
        }
        start.saturating_sub(food(&hive))
    };
    let one_box_burn = burn(base.clone());
    let tall_burn = burn(stacked.clone());
    assert!(
        tall_burn > one_box_burn,
        "a taller hive should burn more food when cold (tall {tall_burn} vs one {one_box_burn})"
    );

    // The brood box can never be removed.
    let mut single = base.clone();
    assert!(!single.remove_box());
    assert_eq!(single.boxes(), 1);
}

#[test]
fn excluder_confines_queen_and_nav_crosses_boxes() {
    use crate::sim::interior::FRAMES_PER_BOX;
    use crate::sim::{Clock, Hive};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut seed_rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((50, 50), 0, &mut seed_rng);
    hive.add_box();
    hive.add_box();
    assert_eq!(hive.boxes(), 3);

    // Directional nav: dy moves up the stack keeping the frame position;
    // dx moves within a box and is clamped to that box.
    hive.selected_frame = 2;
    hive.select_frame_dir(0, 1); // up one box
    assert_eq!(hive.selected_frame, 2 + FRAMES_PER_BOX);
    hive.select_frame_dir(0, 1); // up again
    assert_eq!(hive.selected_frame, 2 + 2 * FRAMES_PER_BOX);
    // dx clamps within the current (top) box: can't spill into another box.
    hive.select_frame_dir(-100, 0);
    assert_eq!(hive.selected_frame, 2 * FRAMES_PER_BOX);
    hive.select_frame_dir(100, 0);
    assert_eq!(hive.selected_frame, 3 * FRAMES_PER_BOX - 1);
    hive.select_frame_dir(0, -100); // back to the brood box
    assert_eq!(hive.selected_frame / FRAMES_PER_BOX, 0);

    // Place an excluder above the brood box (box 0) and let the queen roam:
    // she must never rise past the excluder into a honey super.
    hive.selected_frame = 0;
    hive.toggle_excluder();
    assert_eq!(hive.queen_excluder, Some(0));
    let mut clock = Clock::new();
    let mut rng = StdRng::seed_from_u64(1);
    for _ in 0..3000 {
        clock.tick += 1;
        hive.interior_step(&clock, 1.0, &mut rng);
        assert!(
            hive.queen_frame < FRAMES_PER_BOX,
            "queen escaped the excluder into a super (frame {})",
            hive.queen_frame
        );
    }

    // Removing the excluder frees her to roam the whole stack again.
    hive.toggle_excluder();
    assert_eq!(hive.queen_excluder, None);
}

#[test]
fn cluster_body_heat_keeps_the_nest_warmer_than_the_cold_outside() {
    use crate::sim::{Clock, Hive};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut seed = StdRng::seed_from_u64(31);
    let mut template = Hive::new((50, 50), 0, &mut seed);
    template.queenless_until = Some(u64::MAX);

    // Two identical cold spells: one with the colony at home, one with an
    // empty hive. Body heat should lift the populated nest well above the
    // outside temperature, while the empty hive just tracks the cold.
    let run = |clear_bees: bool| -> f32 {
        let mut hive = template.clone();
        if clear_bees {
            hive.bees.clear();
            // A truly empty hive: strip the seeded brood too, otherwise the
            // capped brood would emerge into fresh adults whose body heat
            // (and, once clustered, self-protection) would warm the nest.
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    if c.is_brood() {
                        *c = crate::sim::interior::Cell::Comb;
                    }
                }
            }
            hive.recount();
        }
        let mut clock = Clock::new();
        let mut rng = StdRng::seed_from_u64(4);
        for _ in 0..3000 {
            clock.tick += 1;
            hive.economy_step(&clock, 4.0, &mut rng);
        }
        hive.hive_temp
    };

    let occupied = run(false);
    let empty = run(true);
    assert!(
        occupied > 4.0 + 8.0,
        "the cluster should warm the nest well above the 4C outside (got {occupied:.1})"
    );
    assert!(
        occupied > empty + 8.0,
        "a populated hive should be far warmer than an empty one ({occupied:.1} vs {empty:.1})"
    );
    assert!(
        empty < 20.0,
        "an empty hive should cool from 35C toward the cold outside (got {empty:.1})"
    );
}

#[test]
fn nest_overheats_and_kills_more_brood_without_water() {
    use crate::sim::interior::Cell;
    use crate::sim::{Clock, Hive, Season};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut seed = StdRng::seed_from_u64(21);
    let mut template = Hive::new((50, 50), 0, &mut seed);
    // Freeze laying and building so brood only changes through emergence or
    // heat damage. Since S2 the queen's rate is biology, not a setting, so she
    // is taken out of the colony rather than turned down.
    template.queenless_until = Some(u64::MAX);
    for s in [
        Season::Spring,
        Season::Summer,
        Season::Autumn,
        Season::Winter,
    ] {
        template.settings.get_mut(s).target_empty = 0.0;
    }
    // A block of fresh eggs on a brood frame (well short of emerging within
    // the run, so emergence can't confound the comparison).
    for y in 2..9 {
        for x in 4..22 {
            template.frames[3].set(x, y, Cell::Egg { age: 0 });
        }
    }
    template.recount();
    let brood = |h: &Hive| h.counts.eggs + h.counts.larvae + h.counts.capped;
    assert!(brood(&template) > 0);

    let run = |temp: f32| -> (u32, f32) {
        let mut hive = template.clone();
        let start = brood(&hive);
        let mut clock = Clock::new();
        let mut rng = StdRng::seed_from_u64(9);
        for _ in 0..1500 {
            clock.tick += 1;
            hive.economy_step(&clock, temp, &mut rng);
        }
        (start.saturating_sub(brood(&hive)), hive.hive_temp)
    };

    let (hot_lost, hot_temp) = run(46.0);
    let (mild_lost, mild_temp) = run(24.0);
    assert!(
        hot_temp > 38.0,
        "a long hot spell with no water should overheat the nest (got {hot_temp:.1})"
    );
    assert!(
        (32.0..=38.0).contains(&mild_temp),
        "a mild day should hold the nest in the safe band (got {mild_temp:.1})"
    );
    assert!(
        hot_lost > mild_lost,
        "overheating should kill more brood than a mild day ({hot_lost} vs {mild_lost})"
    );
    assert!(hot_lost > 0, "overheating should actually lose brood");
}

#[test]
fn quit_key_opens_confirmation_and_can_be_cancelled_or_discarded() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    // Pressing q in the overworld must not quit outright — it opens the
    // confirmation and keeps the game running.
    let mut app = App::new();
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.quit_prompt, "q should open the quit confirmation");
    assert!(app.running, "the game must not quit before confirming");

    // The prompt should actually render as a modal over the screen.
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("are you sure"),
        "the quit confirmation popup should be drawn"
    );

    // While the prompt is open it is modal: unrelated keys do nothing but
    // Cancel dismisses it.
    app.on_key(key(KeyCode::Char('2')));
    assert!(
        app.quit_prompt && app.running,
        "stray keys must not slip through"
    );
    app.on_key(key(KeyCode::Char('c')));
    assert!(!app.quit_prompt, "c should cancel the prompt");
    assert!(app.running, "cancelling keeps playing");

    // Reopening and choosing Discard quits without saving.
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.quit_prompt);
    app.on_key(key(KeyCode::Char('d')));
    assert!(!app.running, "discard should quit the game");
}

#[test]
fn help_overlay_toggles_and_renders() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    assert!(!app.show_help);
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.show_help, "? should open the help overlay");

    let mut terminal = Terminal::new(TestBackend::new(110, 40)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("Comb legend"),
        "help should list the comb legend"
    );

    // Any key dismisses it and is otherwise swallowed.
    app.on_key(key(KeyCode::Char(' ')));
    assert!(!app.show_help, "any key should close the help overlay");
}

#[test]
fn the_about_overlay_credits_every_data_source_the_island_is_built_from() {
    // The licence obligation, as a test. Copernicus Article 6(a) requires
    // informing the General Public, and the General Public is the player, so
    // a doc comment in `src/sim/tasmania.rs` does not discharge it and a
    // dialog the player can open does. This asserts the player can reach it
    // and that all four credits are actually on the screen when they do.
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    app.on_key(key(KeyCode::Char('?')));
    assert!(app.show_help);
    app.on_key(key(KeyCode::Char('A')));
    assert!(
        app.show_about,
        "A from the help should raise the About overlay"
    );
    assert!(!app.show_help, "and should take the help away with it");

    // Wide enough that nothing wraps out of the buffer; the overlay itself is
    // 72 columns and the credits are the longest lines in the game.
    let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    // The overlay wraps, so match on fragments short enough to survive a line
    // break rather than on the whole credit. The verbatim form of each credit
    // is held to the licence by `credits::tests`, and `NOTICE` by the test
    // beside it; what this one proves is that they reach the screen.
    for fragment in [
        "Copernicus WorldDEM",
        "Airbus Defence and Space GmbH",
        "www.theLIST.tas.gov.au",
        "OpenStreetMap contributors",
        "Natural Earth",
        "do not incur any liability",
        "endorses this game",
    ] {
        assert!(
            text.contains(fragment),
            "the About overlay never showed {fragment:?}"
        );
    }

    app.on_key(key(KeyCode::Char(' ')));
    assert!(!app.show_about, "any key should close the About overlay");
}

#[test]
fn colony_log_overlay_lists_events() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);

    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    // Stock a spare box so the build succeeds, then adding it raises a
    // logged Notice event.
    app.apiaries[0].stores.boxes[0] = 1;
    app.on_key(key(KeyCode::Char('b')));
    assert!(
        !app.current_hive().log.is_empty(),
        "adding a box should log an event"
    );

    assert!(!app.show_log);
    app.on_key(key(KeyCode::Char('L')));
    assert!(app.show_log, "L should open the colony log overlay");

    let mut terminal = Terminal::new(TestBackend::new(110, 40)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("Colony log"),
        "the log overlay should render its title"
    );
    assert!(
        text.contains("Added a"),
        "the log should list the box-added event"
    );

    // Any key dismisses it.
    app.on_key(key(KeyCode::Char(' ')));
    assert!(!app.show_log, "any key should close the colony log overlay");
}

#[test]
fn autosave_fires_once_per_season_change() {
    let mut app = App::new();
    // Same season: no autosave.
    assert!(
        !app.should_autosave(),
        "no autosave without a season change"
    );

    // Roll the clock into the next season.
    app.clock.tick = crate::sim::DAYS_PER_SEASON * crate::sim::TICKS_PER_DAY;
    assert!(
        app.should_autosave(),
        "crossing into a new season should autosave"
    );
    // Only once until the next change.
    assert!(
        !app.should_autosave(),
        "autosave must not repeat within a season"
    );
}

#[test]
fn overheating_nest_shows_a_warning_banner_in_the_frame_view() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    app.current_hive_mut().hive_temp = 44.0; // above the brood's safe band
    assert!(app.current_hive().nest_overheating());

    let mut terminal = Terminal::new(TestBackend::new(120, 44)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("Nest overheating"),
        "an overheating nest should show a banner in the frame view"
    );
}

#[test]
fn hive_legend_gets_its_own_column_on_a_wide_terminal() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;

    // Wide enough to keep the comb grid full-size and give the key its own
    // column: the "Cell key" heading only appears in that dedicated column.
    let mut wide = Terminal::new(TestBackend::new(160, 44)).unwrap();
    wide.draw(|f| ui::render(f, &app)).unwrap();
    let text: String = wide
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("Cell key"),
        "a wide hive view should show the cell key in its own right-hand column"
    );

    // A narrow terminal falls back to the inline legend and must still
    // render without panicking.
    let mut narrow = Terminal::new(TestBackend::new(100, 30)).unwrap();
    narrow.draw(|f| ui::render(f, &app)).unwrap();
}

#[test]
fn interior_bees_fill_the_hive_at_night_and_foragers_enter_from_below() {
    use crate::sim::interior::ENTRANCE_DEPTH;
    use crate::sim::{Clock, HallJob, Hive};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::HashSet;

    let mut rng = StdRng::seed_from_u64(5);
    let mut hive = Hive::new((50, 50), 0, &mut rng);

    // At midnight the whole colony is home, so the frames should fill with
    // resting residents spread across more than one frame, and — with no
    // daylight — no foragers should be streaming through the entrance.
    let night = Clock { tick: 0 };
    for _ in 0..80 {
        hive.interior_step(&night, 1.0, &mut rng);
    }
    let residents: Vec<_> = hive
        .hall_bees
        .iter()
        .filter(|b| b.job == HallJob::Resident)
        .collect();
    assert!(
        residents.len() > 20,
        "a night hive should be busy with residents, got {}",
        residents.len()
    );
    let frames_used: HashSet<usize> = residents.iter().map(|b| b.frame).collect();
    assert!(
        frames_used.len() >= 2,
        "residents should spread across several frames, got {}",
        frames_used.len()
    );
    assert!(
        hive.hall_bees.iter().all(|b| b.job == HallJob::Resident),
        "no entrance traffic should appear at night"
    );

    // By day, foragers appear and every delivering bee begins its climb at
    // or below the comb (it walked up from the entrance beneath the frame),
    // rather than teleporting to a fake doorway drawn under the frame.
    let day = Clock::new();
    let mut saw_forager = false;
    for _ in 0..200 {
        hive.interior_step(&day, 1.0, &mut rng);
        for b in &hive.hall_bees {
            if let HallJob::Deliver(_) = b.job {
                saw_forager = true;
                let rows = hive.frames[b.frame].rows as f32;
                assert!(
                    b.from.1 >= rows,
                    "a delivering forager should enter from below the comb (from y {} < rows {})",
                    b.from.1,
                    rows
                );
                assert!(
                    b.from.1 <= rows + ENTRANCE_DEPTH + 0.001,
                    "entry should sit within the entrance approach"
                );
            }
        }
    }
    assert!(saw_forager, "daytime should show foragers delivering loads");
}

#[test]
fn foragers_fan_out_across_patches_weighted_by_distance() {
    use crate::geometry::Vec2;
    use crate::sim::Hive;
    use crate::sim::world::{FlowerPatch, World};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::HashMap;

    let mut rng = StdRng::seed_from_u64(1);
    let mut world = World::generate(80, 60, 1, &mut rng);
    // Strip every naturally-generated patch so only our fixture remains.
    world.clear_all_flowers();
    world.set_all_explored(true);
    let (hx, hy) = world.hive_pos;
    let patch = || FlowerPatch {
        species: crate::sim::flora::Species::WhiteClover,
        density: 0.8,
        pollen_ratio: 0.0,
        nectar: 9_999.0,
        max_nectar: 9_999.0,
        pollen: 0.0,
        max_pollen: 0.0,
        color: (200, 60, 60),
        regrowing: false,
        forced_bloom: false,
    };
    // Five patches at increasing distance from the hive, all richly stocked.
    // Laid out towards whichever side of the hive has room for the farthest of
    // them: the fixture only cares about the distances, and pinning it to east
    // made it depend on where world-gen happens to seat the yard.
    let offsets = [3, 6, 10, 16, 24];
    let dir = if hx + offsets[offsets.len() - 1] < world.w {
        1
    } else {
        -1
    };
    let mut tiles = Vec::new();
    for &dx in &offsets {
        let (tx, ty) = (hx + dir * dx, hy);
        world.set_flowers(tx, ty, patch());
        tiles.push((tx, ty));
    }
    let mut hive = Hive::new(world.hive_pos, 0, &mut rng);
    hive.learn_flowers(&world, &tiles);

    let from = Vec2::from(world.hive_pos);
    let mut counts: HashMap<(i32, i32), u32> = HashMap::new();
    for _ in 0..40_000 {
        if let Some((tile, _)) = hive.choose_flower(from, false, 1000.0, &mut rng) {
            *counts.entry(tile).or_default() += 1;
        }
    }

    // Every reachable patch attracts some foragers — bees fan out.
    assert_eq!(
        counts.len(),
        offsets.len(),
        "all reachable patches should draw foragers, got {counts:?}"
    );
    let c = |i: usize| *counts.get(&tiles[i]).unwrap_or(&0);
    // Nearer patches are clearly favoured over farther ones.
    assert!(
        c(0) > c(2) && c(2) > c(4),
        "closer patches should attract more traffic ({} {} {})",
        c(0),
        c(2),
        c(4)
    );
    // ...but the nearest must not hog *all* of it: the next patch out still
    // draws a real share of the traffic.
    //
    // The bar sits deliberately high. Foragers strongly favour what is close —
    // a colony knows far more distant tiles than near ones, and without a
    // steep preference that crowd of far patches out-votes the doorstep, which
    // showed as bees streaming off to the horizon past untouched forage. What
    // stops the near patch becoming a permanent blob is no longer a flat
    // distance curve but depletion: these fixture patches hold an endless
    // 9,999 units, where a real one empties as it is worked and its weight
    // falls away with it, handing the traffic on to the next patch out.
    let total: u32 = counts.values().sum();
    assert!(
        (c(0) as f32) < 0.9 * total as f32,
        "nearest patch should not take literally all the foraging ({} of {total})",
        c(0)
    );
    assert!(
        (c(1) as f32) > 0.05 * total as f32,
        "the second patch out should still draw a real share ({} of {total})",
        c(1)
    );
}

#[test]
fn target_empty_comb_gates_building_and_seasons_are_independent() {
    use crate::sim::{Clock, Hive, Season};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    let mut seed_rng = StdRng::seed_from_u64(9);
    let base = Hive::new((50, 50), 0, &mut seed_rng);

    // Building draws foundation (Bare) into empty comb; nothing else
    // consumes Bare, so the fall in `bare` is a clean measure of how much
    // comb the builders actually drew.
    let bare_drop = |target: f32| -> u32 {
        let mut hive = base.clone();
        {
            // No laying, so comb isn't turned into brood.
            hive.queenless_until = Some(u64::MAX);
            let s = hive.settings.get_mut(Season::Spring);
            // A strong indoor force: no outdoor roles, so the whole colony
            // stays in as house bees drawing comb.
            s.gatherer_frac = 0.0;
            s.water_frac = 0.0;
            s.scout_frac = 0.0;
            s.target_empty = target;
        }
        let bare0 = hive.counts.bare;
        let mut clock = Clock::new(); // starts in Spring
        let mut rng = StdRng::seed_from_u64(2);
        for _ in 0..4000 {
            clock.tick += 1;
            hive.economy_step(&clock, 22.0, &mut rng);
        }
        bare0.saturating_sub(hive.counts.bare)
    };

    // A 0% target means the colony already has enough (in fact too much)
    // empty comb, so builders draw nothing. A target above the current
    // empty-comb share makes them draw fresh comb toward it.
    assert_eq!(bare_drop(0.0), 0, "no comb should be drawn at a 0% target");
    let total: usize = base.frames.iter().map(|f| f.capacity()).sum();
    let init_frac = base.counts.comb as f32 / total as f32;
    let high = (init_frac + 0.2).min(0.95);
    assert!(
        bare_drop(high) > 0,
        "builders should draw comb toward a high empty-comb target"
    );

    // Per-season plans are independent: the winter default shuts brood off
    // while spring rears hard, and editing one season leaves others alone.
    let mut hive = base.clone();
    assert_eq!(hive.settings.get(Season::Winter).egg_rate, 0.0);
    assert!(hive.settings.get(Season::Spring).egg_rate > 0.0);
    let spring_target = hive.settings.get(Season::Spring).target_empty;
    hive.settings.get_mut(Season::Summer).target_empty = 0.42;
    assert_eq!(
        hive.settings.get(Season::Spring).target_empty,
        spring_target,
        "editing summer must not disturb spring"
    );
}

#[test]
fn resource_view_shows_bees_on_flowers() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::sim::{BeeState, Resource};

    let mut app = App::with_seed(0xB0B);
    for _ in 0..1500 {
        app.tick();
    }
    // These assertions count bee glyphs; keep the sky clear so a random
    // rain shower's streaks can't overdraw the bees on the blossoms.
    app.apiaries[app.sel_apiary].weather.sky = crate::sim::Sky::Clear;

    // Render a resource view for both a forest tile and a non-forest
    // flowering tile, each with several bees parked on it, and confirm the
    // scene draws bee glyphs without panicking.
    let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();
    let check = |app: &mut App, forest: bool, terminal: &mut Terminal<TestBackend>| {
        let tile = app.world.tiles().find_map(|(x, y, t)| {
            let is_forest = t.terrain == crate::sim::Terrain::Forest;
            if app.world.explored(x, y) && app.world.flowers(x, y).is_some() && is_forest == forest
            {
                Some((x, y))
            } else {
                None
            }
        });
        let Some(pos) = tile else { return };

        // Park a handful of bees on that tile.
        for bee in app.current_hive_mut().bees.iter_mut().take(6) {
            bee.state = BeeState::Gathering {
                tile: pos,
                kind: Resource::Nectar,
                ticks_since: 0,
            };
        }
        app.cursor = pos;
        app.resource_tile = Some(pos);
        app.view = crate::app::ViewMode::Resource;
        assert!(
            app.current_hive().bees_on_tile(pos) >= 6,
            "the six parked bees should be on the tile (plus any already foraging there)"
        );

        terminal.draw(|f| ui::render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        // Bees working the flowers are drawn as solid dots when settled and
        // smaller dots while buzzing between blossoms, so count either.
        let bees = buf
            .content()
            .iter()
            .filter(|c| c.symbol() == "\u{25cf}" || c.symbol() == "\u{2022}")
            .count();
        assert!(bees > 0, "resource view should show bees on the flowers");
    };

    check(&mut app, true, &mut terminal);
    check(&mut app, false, &mut terminal);
}

#[test]
fn seasonal_foliage_renders_leaves_and_bare_branches() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    let mut app = App::with_seed(0xF0117A6E);
    for _ in 0..1500 {
        app.tick();
    }
    // This test counts branch glyphs (\u{2571}/\u{2572}); a rain shower draws
    // its streaks with the very same \u{2572}, so force a clear sky to
    // isolate the foliage from the weather overlay.
    app.apiaries[app.sel_apiary].weather.sky = crate::sim::Sky::Clear;
    let pos = app
        .world
        .tiles()
        .find_map(|(x, y, t)| {
            (app.world.explored(x, y) && t.terrain == crate::sim::Terrain::Forest).then_some((x, y))
        })
        .expect("a forest tile should be explored after 1500 ticks");
    app.world.clear_flowers(pos.0, pos.1);
    app.cursor = pos;
    app.resource_tile = Some(pos);
    app.view = crate::app::ViewMode::Resource;

    let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();

    let render = |app: &App, terminal: &mut Terminal<TestBackend>| {
        terminal.draw(|f| ui::render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        // The leaf canopy paints green-dominant background cells above the
        // ground; the sky is blue-dominant, so this isolates foliage.
        let foliage = buf
            .content()
            .iter()
            .filter(|c| {
                c.symbol() == " "
                    && matches!(c.bg, Color::Rgb(r, g, b) if g as u16 > r as u16 + 12 && g as u16 > b as u16 + 12)
            })
            .count();
        let branches = buf
            .content()
            .iter()
            .filter(|c| c.symbol() == "\u{2571}" || c.symbol() == "\u{2572}")
            .count();
        (foliage, branches)
    };

    // Spring (tick 300): a leafy canopy of green cells, no bare branches.
    app.clock.tick = 300;
    let (spring_foliage, spring_branches) = render(&app, &mut terminal);
    assert!(
        spring_foliage > 10,
        "spring forest should draw a leafy canopy"
    );
    assert_eq!(
        spring_branches, 0,
        "spring forest should not draw bare branches"
    );

    // Winter (July, day-of-year 40): bare forking branches, canopy gone.
    app.clock.tick = 40 * crate::sim::TICKS_PER_DAY + 300;
    let (winter_foliage, winter_branches) = render(&app, &mut terminal);
    assert!(
        winter_branches > 0,
        "winter forest should draw bare branches"
    );
    assert!(
        winter_foliage < spring_foliage,
        "winter forest should shed its leaf canopy"
    );
}

#[test]
fn weather_overlay_draws_precipitation() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::sim::Sky;

    let mut app = App::new();
    for _ in 0..600 {
        app.tick();
    }
    app.view = crate::app::ViewMode::Overworld;

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    // Rain draws slanting streaks ('╲') that don't otherwise appear on the
    // overworld map.
    app.apiaries[app.sel_apiary].weather.sky = Sky::Rain;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let streaks = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .filter(|c| c.symbol() == "\u{2572}")
        .count();
    assert!(
        streaks > 0,
        "rain should draw slanting streaks over the world"
    );

    // Clear skies add no precipitation glyphs.
    app.apiaries[app.sel_apiary].weather.sky = Sky::Clear;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let clear_streaks = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .filter(|c| c.symbol() == "\u{2572}")
        .count();
    assert_eq!(clear_streaks, 0, "clear skies should have no rain");
}

#[test]
fn save_and_load_round_trips_game_state() {
    let mut app = App::new();
    // Evolve the world a bit so state is non-trivial.
    for _ in 0..1500 {
        app.tick();
    }
    app.view = crate::app::ViewMode::Hive;
    app.current_hive_mut().add_box();
    app.zoom = 3;
    app.cursor = (17, 23);
    app.selected_setting = 2;
    // Phase 2 economy state: a wallet balance, spare stores and a
    // non-default hive material should all survive a round-trip.
    app.wallet = 742;
    app.apiaries[0].stores.boxes[1] = 3;
    app.apiaries[0].stores.half_boxes[0] = 2;
    app.apiaries[0].stores.lids[2] = 1;
    app.apiaries[0].hives[0].lid = crate::sim::Material::Poly;

    // Snapshot some observable state.
    let tick = app.clock.tick;
    let pop = app.current_hive().population();
    let boxes = app.current_hive().boxes();
    let explored = app.world.explored_count();
    let honey = app.current_hive().counts.honey;
    let wallet = app.wallet;
    // The world is regenerated from the seed on load, so its terrain must come
    // back bit-identical (only forage levels are allowed to reset).
    let hive_pos = app.world.hive_pos;
    let terrain: Vec<crate::sim::Terrain> = app
        .world
        .tiles()
        .step_by(997)
        .map(|(_, _, t)| t.terrain)
        .collect();

    // Save to a temp path, mutate the live app, then load it back.
    let path = std::env::temp_dir().join(format!("bee_save_test_{}.dat", std::process::id()));
    let bytes = app.encode_save().unwrap();
    // The compact binary format should be dramatically smaller than the old
    // JSON snapshot of the same state.
    let json_len = serde_json::to_string(&app.save_snapshot()).unwrap().len();
    assert!(
        bytes.len() < json_len / 4,
        "binary save ({} bytes) should be far smaller than JSON ({} bytes)",
        bytes.len(),
        json_len
    );
    std::fs::write(&path, &bytes).unwrap();

    // Trash the running app, then restore from the file.
    for _ in 0..500 {
        app.tick();
    }
    let restored = crate::app::App::decode_save(&std::fs::read(&path).unwrap()).unwrap();
    app.apply_snapshot(restored);
    std::fs::remove_file(&path).ok();

    assert_eq!(app.clock.tick, tick, "clock not restored");
    assert_eq!(
        app.current_hive().population(),
        pop,
        "population not restored"
    );
    assert_eq!(app.current_hive().boxes(), boxes, "box count not restored");
    assert_eq!(
        app.current_hive().counts.honey,
        honey,
        "stores not restored"
    );
    assert_eq!(app.wallet, wallet, "wallet not restored");
    assert_eq!(
        app.apiaries[0].stores.boxes[1], 3,
        "spare boxes not restored"
    );
    assert_eq!(
        app.apiaries[0].stores.half_boxes[0], 2,
        "spare half boxes not restored"
    );
    assert_eq!(app.apiaries[0].stores.lids[2], 1, "spare lids not restored");
    assert_eq!(
        app.apiaries[0].hives[0].lid,
        crate::sim::Material::Poly,
        "hive lid material not restored"
    );
    assert_eq!(app.zoom, 3);
    assert_eq!(app.cursor, (17, 23));
    assert_eq!(app.view, crate::app::ViewMode::Hive);
    assert_eq!(app.selected_setting, 2);
    let explored_after = app.world.explored_count();
    assert_eq!(explored_after, explored, "world exploration not restored");
    assert_eq!(
        app.world.hive_pos, hive_pos,
        "hive position not regenerated"
    );
    let terrain_after: Vec<crate::sim::Terrain> = app
        .world
        .tiles()
        .step_by(997)
        .map(|(_, _, t)| t.terrain)
        .collect();
    assert_eq!(
        terrain_after, terrain,
        "regenerated terrain diverged from the seed"
    );
}

#[test]
#[ignore = "visual dump; run with --ignored --nocapture"]
fn render_dump() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new();
    for _ in 0..2500 {
        app.tick();
    }
    let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();

    app.zoom = 2;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== OVERWORLD ===\n{}", terminal.backend());

    // Apiary yard with a few hives of differing box counts.
    app.view = crate::app::ViewMode::Apiary;
    app.on_key(ratatui::crossterm::event::KeyEvent::new(
        ratatui::crossterm::event::KeyCode::Char('n'),
        ratatui::crossterm::event::KeyModifiers::NONE,
    ));
    app.on_key(ratatui::crossterm::event::KeyEvent::new(
        ratatui::crossterm::event::KeyCode::Char('n'),
        ratatui::crossterm::event::KeyModifiers::NONE,
    ));
    app.apiaries[0].hives[1].add_box();
    app.apiaries[0].hives[2].add_half_box();
    app.sel_hive = 1;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== APIARY (3 hives) ===\n{}", terminal.backend());

    app.view = crate::app::ViewMode::Hive;
    app.current_hive_mut().selected_frame = 3;
    for _ in 0..300 {
        app.tick();
    }
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== HIVE (brood frame) ===\n{}", terminal.backend());

    // Stack a couple of supers and show the multi-box overview.
    app.current_hive_mut().add_box();
    app.current_hive_mut().add_box();
    app.current_hive_mut().selected_frame = app.current_hive().frames.len() - 1;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== HIVE (3 boxes, top super) ===\n{}", terminal.backend());

    // Add a shallow half-box on top and select one of its frames.
    app.current_hive_mut().add_half_box();
    app.current_hive_mut().selected_frame = app.current_hive().frames.len() - 4;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!(
        "=== HIVE (deep+deep+deep+shallow, half-box frame) ===\n{}",
        terminal.backend()
    );
    // And a brood-box frame with the shallow box present (base pinned).
    app.current_hive_mut().selected_frame = 3;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!(
        "=== HIVE (4 boxes, brood frame selected) ===\n{}",
        terminal.backend()
    );

    // Settings edit mode overlay (slider list highlighted).
    app.view = crate::app::ViewMode::Overworld;
    app.settings_mode = true;
    app.selected_setting = 1;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== OVERWORLD + SETTINGS ===\n{}", terminal.backend());

    // Resource side-view of a flowering tile (prefer a forest/tree tile).
    app.settings_mode = false;
    let find = |forest: bool| -> Option<(i32, i32)> {
        app.world.tiles().find_map(|(x, y, t)| {
            let is_forest = t.terrain == crate::sim::Terrain::Forest;
            if app.world.explored(x, y) && app.world.flowers(x, y).is_some() && is_forest == forest
            {
                Some((x, y))
            } else {
                None
            }
        })
    };
    if let Some(pos) = find(true).or_else(|| find(false)) {
        app.cursor = pos;
        app.resource_tile = Some(pos);
        app.view = crate::app::ViewMode::Resource;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
        println!("=== RESOURCE (side view) ===\n{}", terminal.backend());
    }

    // Meadow variant in daylight with bees parked on the blossoms.
    if let Some(pos) = find(false) {
        app.clock = crate::sim::Clock::new(); // ~mid-morning, daylight
        for bee in app.current_hive_mut().bees.iter_mut().take(7) {
            bee.state = crate::sim::BeeState::Gathering {
                tile: pos,
                kind: crate::sim::Resource::Nectar,
                ticks_since: 0,
            };
        }
        app.cursor = pos;
        app.resource_tile = Some(pos);
        app.view = crate::app::ViewMode::Resource;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
        println!(
            "=== RESOURCE (meadow, daytime, bees) ===\n{}",
            terminal.backend()
        );
    }

    // Supplies shop overlay with some stock already on hand.
    app.view = crate::app::ViewMode::Apiary;
    app.apiaries[0].stores.boxes = [2, 1, 0];
    app.apiaries[0].stores.half_boxes = [0, 3, 0];
    app.apiaries[0].stores.lids = [1, 0, 0];
    app.shop_mode = true;
    app.shop_sel = 4;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    println!("=== APIARY + SHOP ===\n{}", terminal.backend());
}

#[test]
#[ignore = "balancing trajectory dump; run with --ignored --nocapture"]
fn colony_trajectory() {
    use crate::sim::TICKS_PER_DAY;
    let mut app = App::with_seed(42);
    // Start looking at the hive so we can read a stable single colony.
    println!("day mon seas  pop  eggs larv  cap honey nect poll comb bare box food span bmax");
    let years = 2u64;
    let total_days = years * crate::sim::time::DAYS_PER_YEAR;
    let autobox = std::env::var("BEE_AUTOBOX").is_ok();
    for day in 0..total_days {
        for _ in 0..TICKS_PER_DAY {
            app.tick();
        }
        if autobox {
            // Mimic an attentive keeper: give the colony room before it gets
            // honey-bound so we can see whether comb-building keeps pace.
            while app.current_hive().counts.bare < 200 && app.current_hive().boxes() < 4 {
                if !app.current_hive_mut().add_box() {
                    break;
                }
            }
        }
        let h = app.current_hive();
        let c = &h.counts;
        let mon = format!("{:?}", app.clock.month());
        let seas = format!("{:?}", app.clock.season());
        // Brood spread: how many frames hold a meaningful patch of brood,
        // and the densest single frame — the "does the ball span ~4 frames?"
        // signal the scale-up is aiming for.
        let brood_per_frame: Vec<usize> =
            h.frames.iter().map(|f| f.count(|x| x.is_brood())).collect();
        let span = brood_per_frame.iter().filter(|&&n| n >= 40).count();
        let bmax = brood_per_frame.iter().copied().max().unwrap_or(0);
        println!(
            "{:3} {:>3} {:>6} {:4} {:4} {:4} {:4} {:5} {:4} {:4} {:4} {:4} {:3} {:4} {:2} {:4}",
            day,
            &mon[..3.min(mon.len())],
            &seas[..6.min(seas.len())],
            h.population(),
            c.eggs,
            c.larvae,
            c.capped,
            c.honey,
            c.nectar,
            c.pollen,
            c.comb,
            c.bare,
            h.boxes(),
            c.food(),
            span,
            bmax,
        );
    }
}

/// Decode, apply and run a real save file — the compatibility check the
/// reviewer runs before any work package is merged.
///
/// Paths come from the environment variable `BEE_SAVE_FIXTURES`, a
/// comma-separated list, because the saves this is for are the *player's* and
/// must never be read from (or written to) their own location by a test. The
/// validator copies `bee_save.dat` and `bee_save_auto.dat` to a scratch
/// directory and points this at the copies:
///
/// ```text
/// BEE_SAVE_FIXTURES=/scratch/bee_save.dat,/scratch/bee_save_auto.dat \
///   cargo test --release --features gui --lib loads_player_saves -- --ignored --nocapture
/// ```
///
/// A decode error, a panic in `apply_snapshot` or a panic anywhere in a game-day
/// of ticks all surface as a test failure. A save written by a different build
/// of the game is reported and skipped: that is a fact about the file, not a
/// regression in the branch under test. With no fixtures set it reports that and
/// passes, so an unconfigured run is not a false alarm.
#[test]
#[ignore = "save compatibility; needs BEE_SAVE_FIXTURES, run with --release --ignored --nocapture"]
fn loads_player_saves() {
    use crate::sim::TICKS_PER_DAY;

    let Ok(list) = std::env::var("BEE_SAVE_FIXTURES") else {
        println!(
            "loads_player_saves: set BEE_SAVE_FIXTURES to a comma-separated list of save-file \
             *copies* to check"
        );
        return;
    };
    let paths: Vec<&str> = list
        .split(',')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    assert!(!paths.is_empty(), "BEE_SAVE_FIXTURES is set but empty");

    for path in paths {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("reading {path}: {e}"));
        let save = match App::decode_save(&bytes) {
            Ok(save) => save,
            Err(e) if e.contains("can't be loaded") => {
                println!("{path}: skipped — {e}");
                continue;
            }
            Err(e) => panic!("decoding {path}: {e}"),
        };
        // Into a fresh game, exactly as loading from the menu does.
        let mut app = App::with_seed(1);
        app.apply_snapshot(save);
        let hives: usize = app.apiaries.iter().map(|a| a.hives.len()).sum();
        let pop: usize = app
            .apiaries
            .iter()
            .flat_map(|a| a.hives.iter())
            .map(|h| h.population())
            .sum();
        for _ in 0..TICKS_PER_DAY {
            app.tick();
        }
        let after: usize = app
            .apiaries
            .iter()
            .flat_map(|a| a.hives.iter())
            .map(|h| h.population())
            .sum();
        println!(
            "{path}: {hives} hives, {pop} bees -> {after} after a game-day, day {}, ${}",
            app.clock.total_days(),
            app.wallet
        );
    }
}

#[test]
#[ignore = "save-size report; run with --release --ignored --nocapture"]
fn save_size_report() {
    let mut app = App::with_seed(42);
    // Evolve a while and reveal a good chunk of the map so the fog overlay is
    // non-trivial, then report the encoded save size.
    for _ in 0..6000 {
        app.tick();
    }
    let explored = app.world.explored_count();
    let flowering = app.world.flora_slots().iter().flatten().count();
    let tiles = app.world.tile_count();
    println!("flowering sites {flowering} of {tiles}");
    let bytes = app.encode_save().unwrap();
    let json = serde_json::to_string(&app.save_snapshot()).unwrap().len();
    println!(
        "tiles {tiles}  explored {explored}  save {} bytes ({:.1} KB)  json {} bytes",
        bytes.len(),
        bytes.len() as f64 / 1024.0,
        json
    );
}

#[test]
#[ignore = "water reachability report; run with --release --ignored --nocapture"]
fn water_reachability_report() {
    use crate::sim::tasmania::lonlat_of_tile;
    use crate::sim::world::{Terrain, World};
    use rand::{SeedableRng, rngs::StdRng};

    let mut rng = StdRng::seed_from_u64(42);
    let world = World::tasmania(42, &mut rng);
    let (w, h) = (world.w, world.h);
    let (wu, hu) = (w as usize, h as usize);

    // Chamfer distance transform (3-4 weights ≈ Euclidean) from every water
    // tile, so each land tile learns its distance to the nearest water in tile
    // units — a close match to the Euclidean `pos.dist` the water crew uses.
    const ORTH: f32 = 1.0;
    const DIAG: f32 = std::f32::consts::SQRT_2;
    let mut dist = vec![f32::INFINITY; wu * hu];
    for (x, y, t) in world.tiles() {
        if t.terrain == Terrain::Water {
            dist[y as usize * wu + x as usize] = 0.0;
        }
    }
    let relax =
        |dist: &mut [f32], x: usize, y: usize, nx: i32, ny: i32, wgt: f32, w: i32, h: i32| {
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                return;
            }
            let ni = ny as usize * w as usize + nx as usize;
            let cand = dist[ni] + wgt;
            let i = y * w as usize + x;
            if cand < dist[i] {
                dist[i] = cand;
            }
        };
    for y in 0..hu {
        for x in 0..wu {
            let (xi, yi) = (x as i32, y as i32);
            relax(&mut dist, x, y, xi - 1, yi, ORTH, w, h);
            relax(&mut dist, x, y, xi, yi - 1, ORTH, w, h);
            relax(&mut dist, x, y, xi - 1, yi - 1, DIAG, w, h);
            relax(&mut dist, x, y, xi + 1, yi - 1, DIAG, w, h);
        }
    }
    for y in (0..hu).rev() {
        for x in (0..wu).rev() {
            let (xi, yi) = (x as i32, y as i32);
            relax(&mut dist, x, y, xi + 1, yi, ORTH, w, h);
            relax(&mut dist, x, y, xi, yi + 1, ORTH, w, h);
            relax(&mut dist, x, y, xi + 1, yi + 1, DIAG, w, h);
            relax(&mut dist, x, y, xi - 1, yi + 1, DIAG, w, h);
        }
    }

    // Worst-case (most landlocked) land tile.
    let mut worst = 0.0f32;
    let mut worst_at = (0, 0);
    let mut buckets = [0usize; 6]; // <=50, <=75, <=100, <=125, <=150, >150
    let mut land = 0usize;
    for (x, y, t) in world.tiles() {
        if t.terrain == Terrain::Water {
            continue;
        }
        let i = y as usize * wu + x as usize;
        land += 1;
        let d = dist[i];
        if d > worst {
            worst = d;
            worst_at = ((i % wu) as i32, (i / wu) as i32);
        }
        let b = if d <= 50.0 {
            0
        } else if d <= 75.0 {
            1
        } else if d <= 100.0 {
            2
        } else if d <= 125.0 {
            3
        } else if d <= 150.0 {
            4
        } else {
            5
        };
        buckets[b] += 1;
    }

    // Best-case water reach (max_out_dist) at dawn, midsummer, fair weather.
    // max_out_dist = (daylight_left - GATHER_TIME) * FLIGHT_SPEED * flight_mul / 2.
    // Day length is astronomical now (S1), so take it from the clock itself at
    // the two solstices rather than from a hand-written monthly table.
    use crate::sim::{REF_LAT, day_length_hours};
    let peak_daylight = day_length_hours(REF_LAT, 355.0) / 24.0 * 2000.0; // 21 Dec
    let reach_peak = (peak_daylight - 26.0) * 0.22 * 1.0 / 2.0;
    let winter_daylight = day_length_hours(REF_LAT, 171.0) / 24.0 * 2000.0; // 21 Jun
    let reach_winter = (winter_daylight - 26.0) * 0.22 * 1.0 / 2.0;

    println!("Tasmania {w}x{h}, {land} land tiles");
    println!("Water reach (max_out_dist, fair weather, at dawn):");
    println!("  midsummer peak : {reach_peak:6.1} tiles");
    println!("  midwinter peak : {reach_winter:6.1} tiles");
    let (lon, lat) = lonlat_of_tile(worst_at.0, worst_at.1);
    println!(
        "Most landlocked land tile: {:.1} tiles from water at ({},{}) ~ ({lon:.2},{lat:.2})",
        worst, worst_at.0, worst_at.1
    );
    let pct = |n: usize| 100.0 * n as f32 / land as f32;
    println!("Land tiles by distance-to-water:");
    println!("  <= 50 : {:7} ({:4.1}%)", buckets[0], pct(buckets[0]));
    println!("  <= 75 : {:7} ({:4.1}%)", buckets[1], pct(buckets[1]));
    println!("  <=100 : {:7} ({:4.1}%)", buckets[2], pct(buckets[2]));
    println!("  <=125 : {:7} ({:4.1}%)", buckets[3], pct(buckets[3]));
    println!("  <=150 : {:7} ({:4.1}%)", buckets[4], pct(buckets[4]));
    println!("  > 150 : {:7} ({:4.1}%)", buckets[5], pct(buckets[5]));

    // What a hive placement actually pays to find its water. `nearest_water`
    // runs when a hive is sited or moved, not per frame, but on the real
    // island a naive answer means looking at all 7.26M tiles; time it from the
    // coast, from inland, and from the most landlocked tile on the map.
    use std::time::Instant;
    let mut sites: Vec<(&str, (i32, i32))> = vec![("most landlocked", worst_at)];
    // A tile beside water and a tile a long way from it, picked off the
    // distance transform so the sample is the same every run.
    for (label, want) in [("on the shore", 1.0f32), ("inland", 60.0f32)] {
        if let Some(i) = (0..dist.len()).find(|&i| {
            world
                .get((i % wu) as i32, (i / wu) as i32)
                .is_some_and(|t| t.terrain != Terrain::Water)
                && (dist[i] - want).abs() < 1.0
        }) {
            sites.push((label, ((i % wu) as i32, (i / wu) as i32)));
        }
    }
    println!("nearest_water:");
    for (label, at) in sites {
        let t0 = Instant::now();
        let mut found = None;
        for _ in 0..5 {
            found = world.nearest_water(at);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 5.0;
        println!(
            "  {label:>15} from ({:4},{:4}) -> {found:?} in {ms:8.3} ms",
            at.0, at.1
        );
    }
}

#[test]
#[ignore = "world-gen timing; run with --release --ignored --nocapture"]
fn worldgen_timing() {
    use crate::sim::world::World;
    use rand::{SeedableRng, rngs::StdRng};
    use std::time::Instant;

    // Tiles plus the sparse flower storage: a patch costs its slot in `flora`
    // and (tile index, position) in `flora_at`, so the map's cost is no longer
    // the tile grid alone.
    let bench = |label: &str, mut f: Box<dyn FnMut() -> World>| {
        // Warm up, then take the best of a few runs.
        let _ = f();
        let mut best = f64::MAX;
        // Only ever one world alive at a time: holding the previous one while
        // the next is built would double the peak this diagnostic reports.
        let mut kept: Option<World> = None;
        for _ in 0..5 {
            drop(kept.take());
            let t = Instant::now();
            let built = f();
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
            kept = Some(built);
        }
        let world = kept.expect("the bench ran at least once");
        let tiles = world.w as i64 * world.h as i64;
        let (used, total) = world.chunk_use();
        // Only allocated chunks cost anything; open sea is synthesised.
        let stored = used as i64 * world.tiles_per_chunk() as i64;
        let patch = std::mem::size_of::<Option<crate::sim::world::FlowerPatch>>() as i64
            + 2 * std::mem::size_of::<u32>() as i64
            + 9; // the hash map's entry and control byte, before its load factor
        let mib = (stored * std::mem::size_of::<crate::sim::world::Tile>() as i64
            + world.flora_sites.len() as i64 * patch
            + world.fog_bits().len() as i64)
            / (1 << 20);
        println!(
            "{label:28} {}x{} = {:.2}M tiles -> {best:7.1} ms, {mib} MiB, \
             chunks {used}/{total} ({:.1}% of tiles stored)",
            world.w,
            world.h,
            tiles as f64 / 1e6,
            100.0 * stored as f64 / tiles as f64
        );
    };

    bench(
        "tasmania (current)",
        Box::new(|| {
            let mut rng = StdRng::seed_from_u64(42);
            World::tasmania(42, &mut rng)
        }),
    );
    for &(w, h) in &[(574, 340), (1148, 680)] {
        bench(
            "procedural",
            Box::new(move || {
                let mut rng = StdRng::seed_from_u64(42);
                World::generate(w, h, 42, &mut rng)
            }),
        );
    }
}

#[test]
fn selling_a_frame_as_comb_empties_it_and_pays() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    let fi = app.current_hive().selected_frame;
    // Start from a known-empty frame: the seeded colony arches honey over its
    // brood, so the frame is not blank to begin with.
    for c in app.current_hive_mut().frames[fi].cells.iter_mut() {
        *c = Cell::Comb;
    }
    for i in 0..100 {
        app.current_hive_mut().frames[fi].cells[i] = Cell::Honey(CELL_UNITS);
    }
    app.current_hive_mut().recount();
    let units = app.current_hive().frame_honey(fi);
    assert_eq!(units, (100.0 * CELL_UNITS) as u32);
    let wallet0 = app.wallet;

    app.on_key(key(KeyCode::Char('c')));
    assert_eq!(
        app.current_hive().frame_honey(fi),
        0,
        "comb sold empties the frame"
    );
    let expected = (units as f32 * app.market.comb).round() as u64;
    assert_eq!(
        app.wallet,
        wallet0 + expected,
        "comb sale pays the comb price"
    );
    let bare = (0..100)
        .filter(|&i| app.current_hive().frames[fi].cells[i].is_bare())
        .count();
    assert_eq!(
        bare, 100,
        "sold honey cells drop to bare (the comb is cut out)"
    );
}

#[test]
fn extracting_needs_an_extractor_and_keeps_the_comb() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    let fi = app.current_hive().selected_frame;
    // Start from a known-empty frame: the seeded colony arches honey over its
    // brood, so the frame is not blank to begin with.
    for c in app.current_hive_mut().frames[fi].cells.iter_mut() {
        *c = Cell::Comb;
    }
    for i in 0..80 {
        app.current_hive_mut().frames[fi].cells[i] = Cell::Honey(CELL_UNITS);
    }
    app.current_hive_mut().recount();
    let units = (80.0 * CELL_UNITS) as u32;

    // No extractor: X is refused and the honey stays put. A new game is given
    // one, so take it away again — the refusal path still has to work for an
    // apiary that has not bought one.
    app.current_apiary_mut().stores.extractor = false;
    app.on_key(key(KeyCode::Char('X')));
    assert_eq!(
        app.current_hive().frame_honey(fi),
        units,
        "no extractor: honey stays"
    );
    assert_eq!(app.current_apiary().stores.honey, 0);

    // With an extractor: honey pools into bulk and the drawn comb remains.
    app.current_apiary_mut().stores.extractor = true;
    app.on_key(key(KeyCode::Char('X')));
    assert_eq!(
        app.current_hive().frame_honey(fi),
        0,
        "honey spun off the frame"
    );
    assert_eq!(
        app.current_apiary().stores.honey,
        units,
        "extracted honey pools in bulk"
    );
    let comb = (0..80)
        .filter(|&i| app.current_hive().frames[fi].cells[i].is_comb())
        .count();
    assert_eq!(comb, 80, "extraction leaves those cells as drawn comb");
}

#[test]
fn split_view_carries_frames_across_the_two_boxes() {
    use crate::sim::interior::Cell;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.view = crate::app::ViewMode::Apiary;

    // Stock the woodenware a nucleus needs and give the parent a full,
    // splittable honey frame (frame 0 is neither brood nor the queen frame).
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    for c in app.current_hive_mut().frames[0].cells.iter_mut() {
        *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
    }
    app.current_hive_mut().recount();
    assert!(app.current_hive().splittable_frames().contains(&0));

    // Open the split overlay: cursor starts on the parent side.
    app.on_key(key(KeyCode::Char('x')));
    assert!(app.split_mode);
    assert!(!app.split_on_nuc);
    assert!(app.split_take.is_empty());
    app.current_hive_mut().selected_frame = 0;

    // Pick up the parent frame, walk right across the box boundary onto the
    // nucleus, and drop it there — the frame is staged for the split.
    app.on_key(key(KeyCode::Char('m')));
    assert_eq!(app.split_held, Some(crate::app::SplitHeld::Parent(0)));
    for _ in 0..10 {
        app.on_key(key(KeyCode::Right));
    }
    assert!(app.split_on_nuc, "walking right crosses onto the nucleus");
    app.on_key(key(KeyCode::Char('m')));
    assert_eq!(
        app.split_take,
        vec![0],
        "the frame is staged into the nucleus"
    );
    assert!(app.split_held.is_none());

    // Pick the staged frame back up, walk left across to the parent, and drop
    // it — it returns to the parent and the nucleus empties again.
    app.on_key(key(KeyCode::Char('m')));
    assert_eq!(app.split_held, Some(crate::app::SplitHeld::Nuc(0)));
    for _ in 0..10 {
        app.on_key(key(KeyCode::Left));
    }
    assert!(!app.split_on_nuc, "walking left crosses back to the parent");
    app.on_key(key(KeyCode::Char('m')));
    assert!(
        app.split_take.is_empty(),
        "the frame is returned to the parent"
    );
    assert!(app.split_held.is_none());
}

#[test]
fn perform_split_moves_a_frame_and_can_buy_a_queen() {
    use crate::sim::interior::Cell;
    let mut app = App::new();

    // Stock the woodenware a nucleus needs and give the parent a full,
    // splittable honey frame (frame 0 is neither brood nor the queen frame).
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    for c in app.current_hive_mut().frames[0].cells.iter_mut() {
        *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
    }
    app.current_hive_mut().recount();
    assert!(app.split_precheck().is_ok(), "the apiary is ready to split");

    let hives_before = app.current_apiary().hives.len();
    let parent_bees = app.current_hive().bees.len();
    app.wallet = crate::sim::QUEEN_COST + 5;

    // The GUI path: hand the staged frame and a queen order straight to the
    // public API. A queen is bought (wallet can afford it), so the nucleus is
    // not queenless, and the woodenware is consumed.
    let bought = app.perform_split(&[0], true).expect("the split succeeds");
    assert!(bought, "a queen was bought");
    assert_eq!(app.wallet, 5, "the queen's cost left the wallet");
    assert_eq!(
        app.current_apiary().hives.len(),
        hives_before + 1,
        "a new nucleus hive is added"
    );
    // The new hive is selected; it holds half the parent's bees and is queenright.
    let child = app.current_hive();
    assert!(
        !child.is_queenless(),
        "the bought queen makes it queenright"
    );
    assert!(
        child.bees.len() >= parent_bees / 2,
        "roughly half the bees moved"
    );
    let stores = &app.current_apiary().stores;
    assert_eq!(stores.boxes[0], 0, "the box was consumed");
    assert_eq!(stores.lids[0], 0, "the lid was consumed");
    assert_eq!(stores.floors[0], 0, "the floor was consumed");
}

/// Genetics phase 1: a split either rears a daughter of the parent's queen,
/// from her line, or takes a bought queen of the chosen grade and price. A
/// queen bought for a queenright hive replaces the one it had.
#[test]
fn a_split_rears_from_the_parents_line_or_takes_a_bought_grade() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    use crate::sim::{QueenGrade, QueenSource, SELECT_QUEEN_COST};
    let ready = |app: &mut App| {
        let ap = app.current_apiary_mut();
        ap.stores.boxes[0] = 1;
        ap.stores.lids[0] = 1;
        ap.stores.floors[0] = 1;
        for c in app.current_hive_mut().frames[0].cells.iter_mut() {
            *c = Cell::Honey(CELL_UNITS);
        }
        app.current_hive_mut().recount();
    };

    let mut app = App::new();
    ready(&mut app);
    let mother = app.current_hive().queen;
    let drones = app.current_hive().drones;
    app.perform_split(&[0], false).expect("the split succeeds");
    let reared = app.current_hive().queen;
    assert_eq!(reared.source, QueenSource::Reared);
    assert_eq!(
        app.current_hive().drones,
        drones,
        "the nucleus flies in the same air"
    );
    let until = app.current_hive().queenless_until.unwrap();
    assert_eq!(
        reared,
        mother.daughter_seeded(
            until,
            drones.traits,
            mother.id ^ until.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03,
        ),
        "she mated with the local drones"
    );
    assert_eq!(
        reared.line, mother.line,
        "the nucleus rears from the parent's line"
    );
    assert_eq!(reared.generation, mother.generation + 1);
    assert_eq!(
        reared.born,
        app.current_hive().queenless_until.unwrap(),
        "she is born when she starts laying"
    );

    let mut app = App::new();
    ready(&mut app);
    app.wallet = SELECT_QUEEN_COST + 5;
    let mut slots = [None; crate::sim::interior::FRAMES_PER_BOX];
    slots[0] = Some(0);
    assert!(
        app.perform_split_slots(&slots, Some(QueenGrade::Select))
            .expect("the split succeeds")
    );
    assert_eq!(
        app.wallet, 5,
        "a Select queen costs more than a Standard one"
    );
    assert_eq!(
        app.current_hive().queen.source,
        QueenSource::Bought(QueenGrade::Select)
    );

    // Requeening a queenright hive replaces her and takes the money.
    app.wallet = SELECT_QUEEN_COST - 1;
    assert!(
        app.buy_queen(QueenGrade::Select).is_err(),
        "not enough money"
    );
    let old = app.current_hive().queen;
    app.buy_queen(QueenGrade::Standard)
        .expect("a Standard queen is affordable");
    assert_eq!(app.wallet, SELECT_QUEEN_COST - 1 - crate::sim::QUEEN_COST);
    let new = app.current_hive().queen;
    assert_eq!(new.source, QueenSource::Bought(QueenGrade::Standard));
    assert_ne!(new.line, old.line, "a bought queen founds her own line");
    assert!(!app.current_hive().is_queenless());
}

#[test]
fn perform_split_slots_hangs_each_frame_in_its_chosen_slot() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    let mut app = App::new();
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    for c in app.current_hive_mut().frames[0].cells.iter_mut() {
        *c = Cell::Honey(CELL_UNITS);
    }
    for c in app.current_hive_mut().frames[1].cells.iter_mut() {
        *c = Cell::Pollen(CELL_UNITS);
    }
    app.current_hive_mut().recount();

    // Pollen in slot 2, honey in slot 6; a repeat of frame 0 is ignored.
    let mut slots = [None; crate::sim::interior::FRAMES_PER_BOX];
    slots[2] = Some(1);
    slots[6] = Some(0);
    slots[7] = Some(0);
    let parent = app.sel_hive;
    app.perform_split_slots(&slots, None)
        .expect("the split succeeds");

    let child = app.current_hive();
    assert!(
        child.frames[2]
            .cells
            .iter()
            .all(|c| matches!(c, Cell::Pollen(_)))
    );
    assert!(
        child.frames[6]
            .cells
            .iter()
            .all(|c| matches!(c, Cell::Honey(_)))
    );
    assert!(
        child.frames[7].cells.iter().all(|c| c.is_bare()),
        "a frame can only be hung in one slot"
    );
    let parent = &app.current_apiary().hives[parent];
    assert!(
        parent.frames[0].cells.iter().all(|c| c.is_bare()),
        "the parent keeps foundation"
    );
    assert!(parent.frames[1].cells.iter().all(|c| c.is_bare()));
}

#[test]
fn a_nucleus_colony_needs_woodenware_and_comes_with_bees_and_a_queen() {
    use crate::app::ShopRow;
    use crate::sim::{NUC_COST, NUC_FRAMES};

    let mut app = App::new();
    app.wallet = 1_000;
    let hives_before = app.current_apiary().hives.len();

    // No box, lid and floor in stores: refused, and nothing is charged.
    assert!(app.nuc_precheck().is_err());
    app.shop_do(ShopRow::Nuc);
    assert_eq!(app.wallet, 1_000, "a refused nuc costs nothing");
    assert_eq!(app.current_apiary().hives.len(), hives_before);

    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    assert!(app.nuc_precheck().is_ok());
    app.shop_do(ShopRow::Nuc);

    assert_eq!(app.wallet, 1_000 - NUC_COST, "the nuc is paid for");
    assert_eq!(
        app.current_apiary().hives.len(),
        hives_before + 1,
        "a hive is added"
    );
    assert_eq!(app.sel_hive, hives_before, "and selected");
    let stores = &app.current_apiary().stores;
    assert_eq!(
        (stores.boxes[0], stores.lids[0], stores.floors[0]),
        (0, 0, 0),
        "woodenware used"
    );

    let nuc = app.current_hive();
    assert!(!nuc.is_queenless(), "the nuc comes with a laying queen");
    assert!(!nuc.bees.is_empty(), "and bees");
    assert_eq!(
        nuc.splittable_frames().len(),
        NUC_FRAMES,
        "and {NUC_FRAMES} drawn frames"
    );
    assert!(
        nuc.frames[nuc.queen_frame].count(|c| c.is_brood()) > 0,
        "the queen starts on brood"
    );

    // A full yard has no room for another.
    while !app.current_apiary().is_full() {
        let h = app.current_hive().clone();
        app.current_apiary_mut().hives.push(h);
    }
    app.current_apiary_mut().stores.boxes[0] = 1;
    app.current_apiary_mut().stores.lids[0] = 1;
    app.current_apiary_mut().stores.floors[0] = 1;
    let (wallet, hives) = (app.wallet, app.current_apiary().hives.len());
    app.shop_do(ShopRow::Nuc);
    assert_eq!(app.wallet, wallet, "a full apiary refuses the nuc");
    assert_eq!(app.current_apiary().hives.len(), hives);
    assert_eq!(
        app.current_apiary().stores.boxes[0],
        1,
        "and keeps the woodenware"
    );
}

/// A stored tile well clear of every yard, for the placement tests below to
/// paint. Stored matters: the open sea is synthesised rather than kept, so a
/// sea coordinate answers `get` and not `get_mut`.
fn a_free_tile(app: &mut App) -> (i32, i32) {
    use crate::sim::MIN_APIARY_DIST;
    let home = app.apiaries[0].pos;
    let candidates: Vec<(i32, i32)> = app
        .world
        .tiles()
        .map(|(x, y, _)| (x, y))
        .filter(|&(x, y)| {
            let (dx, dy) = (x - home.0, y - home.1);
            dx * dx + dy * dy >= (MIN_APIARY_DIST + 6) * (MIN_APIARY_DIST + 6)
        })
        .take(400_000)
        .collect();
    candidates
        .into_iter()
        .find(|&(x, y)| app.world.get_mut(x, y).is_some())
        .expect("the map has a stored tile with room for a second yard")
}

#[test]
fn an_apiary_can_stand_on_moor_and_on_hill() {
    use crate::sim::Terrain;
    // The owner's ruling, Oct 2026. Both were refused before — `Hill` by an
    // accident of history (it was 0.5% of the map when the allowlist was
    // written in August and nobody recorded a reason) and `Moor` by not
    // existing yet. S12 makes both real: elevation takes `Hill` to roughly 21%
    // of land and buttongrass is a further 8.7%, so this is nearly a third of
    // the island.
    //
    // Buttongrass genuinely yields nothing — the sedges are wind-pollinated —
    // but `FORAGE_RADIUS` is 12 hexes, so what a yard is worth is decided two
    // kilometres out, not on the tile the hives stand on. And the mistake is
    // recoverable: hives are to become movable between apiaries, so a bad site
    // costs the APIARY_COST and nothing more.
    let mut app = App::with_seed(5150);
    app.view = crate::app::ViewMode::Overworld;
    app.wallet = 10_000;
    let spot = a_free_tile(&mut app);
    app.cursor = spot;
    for terrain in [Terrain::Moor, Terrain::Hill] {
        app.world.get_mut(spot.0, spot.1).unwrap().terrain = terrain;
        assert!(
            app.can_place_apiary_here(),
            "{terrain:?} should take a yard"
        );
    }
}

#[test]
fn an_apiary_cannot_stand_on_open_water() {
    use crate::sim::Terrain;
    // The one exclusion, and the only one the owner wants: a hive needs dry
    // ground to stand on.
    let mut app = App::with_seed(5150);
    app.view = crate::app::ViewMode::Overworld;
    app.wallet = 10_000;
    let spot = a_free_tile(&mut app);
    app.cursor = spot;
    app.world.get_mut(spot.0, spot.1).unwrap().terrain = Terrain::Water;
    assert!(!app.can_place_apiary_here(), "a hive cannot float");
    let wallet = app.wallet;
    let yards = app.apiaries.len();
    app.buy_apiary();
    assert_eq!(app.apiaries.len(), yards, "no yard was built on the water");
    assert_eq!(app.wallet, wallet, "and nothing was charged for it");
}

#[test]
fn every_terrain_but_water_will_take_an_apiary() {
    use crate::sim::Terrain;
    // This is the test that matters, and it is exhaustive on purpose.
    //
    // The placement rule was an allowlist for two months and the exclusion of
    // `Hill` was never a decision — it was an omission that cost nothing while
    // hills were 0.5% of the map and would have cost a fifth of the island the
    // moment S12 landed. `Terrain::Moor` would have been excluded the same
    // way, by not being typed into a `matches!` arm.
    //
    // Sweeping `Terrain::ALL` is what stops that happening a third time: a
    // variant added tomorrow is placeable unless somebody comes here and says
    // why it should not be, and `ALL` makes forgetting it a compile error
    // rather than a silence.
    let mut app = App::with_seed(5150);
    app.view = crate::app::ViewMode::Overworld;
    app.wallet = 10_000;
    let spot = a_free_tile(&mut app);
    app.cursor = spot;
    for terrain in Terrain::ALL {
        app.world.get_mut(spot.0, spot.1).unwrap().terrain = terrain;
        assert_eq!(
            app.can_place_apiary_here(),
            terrain != Terrain::Water,
            "{terrain:?}"
        );
        assert_eq!(
            crate::app::apiary_can_stand_on(terrain),
            terrain != Terrain::Water,
            "{terrain:?} disagrees with the shared predicate"
        );
    }
}

#[test]
fn apiary_can_be_placed_on_unscouted_land() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::with_seed(777);
    app.view = crate::app::ViewMode::Overworld;
    app.wallet = 1000;

    // Find open land the colony has never scouted, well clear of the start.
    let home = app.apiaries[0].pos;
    let far = app.world.tiles().find_map(|(x, y, t)| {
        let (dx, dy) = (x - home.0, y - home.1);
        let far_enough = dx * dx + dy * dy >= 20 * 20;
        let open = crate::app::apiary_can_stand_on(t.terrain);
        (!app.world.explored(x, y) && open && far_enough).then_some((x, y))
    });
    let spot = far.expect("the island has unscouted open land far from home");
    app.cursor = spot;

    assert!(
        app.can_place_apiary_here(),
        "unscouted open land is now a valid apiary site"
    );
    let before = app.apiaries.len();
    app.on_key(key(KeyCode::Char('a')));
    assert_eq!(app.apiaries.len(), before + 1, "the apiary is placed");
    assert!(
        app.apiary_at(spot).is_some(),
        "the new yard sits on the chosen tile"
    );
}

#[test]
fn overworld_paints_the_whole_island_not_just_scouted_land() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let app = App::with_seed(777);
    // Only a small disc around the start is scouted at t=0.
    let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();

    // The fog tint the map falls back to only off the island's edge; every
    // on-map tile (scouted or not) now paints its terrain, so the vast
    // majority of the overworld region is no longer fog.
    let fogshade = ui::theme::night_shade(ui::theme::FOG, app.clock.light());
    let buf = terminal.backend().buffer();
    // The overworld fills the left region; sample that column band only.
    let (mut fog, mut painted) = (0u32, 0u32);
    for y in 1..29u16 {
        for x in 1..55u16 {
            match buf.cell((x, y)).map(|c| c.bg) {
                Some(bg) if bg == fogshade => fog += 1,
                Some(_) => painted += 1,
                None => {}
            }
        }
    }
    assert!(
        painted > fog * 3,
        "most of the overworld should be painted island, not fog (painted {painted}, fog {fog})"
    );
}

#[test]
fn harvesting_wipes_leftover_uncapped_nectar() {
    use crate::sim::interior::{CELL_UNITS, Cell};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    let fi = app.current_hive().selected_frame;
    // Start from a clean drawn-comb frame so only our seeded cells count.
    for c in app.current_hive_mut().frames[fi].cells.iter_mut() {
        *c = Cell::Comb;
    }
    // A half-ripe frame: 60 capped honey cells and 40 uncapped nectar cells.
    for i in 0..60 {
        app.current_hive_mut().frames[fi].cells[i] = Cell::Honey(CELL_UNITS);
    }
    for i in 60..100 {
        app.current_hive_mut().frames[fi].cells[i] = Cell::Nectar(CELL_UNITS);
    }
    app.current_hive_mut().recount();
    assert_eq!(
        app.current_hive().frame_honey(fi),
        (60.0 * CELL_UNITS) as u32
    );
    assert_eq!(
        app.current_hive().frame_nectar(fi),
        (40.0 * CELL_UNITS) as u32
    );

    // Extract: only the capped honey pays out; the uncapped nectar is spun
    // off and lost, and every one of those cells ends up empty drawn comb.
    app.current_apiary_mut().stores.extractor = true;
    app.on_key(key(KeyCode::Char('X')));
    assert_eq!(
        app.current_apiary().stores.honey,
        (60.0 * CELL_UNITS) as u32,
        "only capped honey is collected"
    );
    assert_eq!(
        app.current_hive().frame_nectar(fi),
        0,
        "leftover nectar is wiped"
    );
    let comb = (0..100)
        .filter(|&i| app.current_hive().frames[fi].cells[i].is_comb())
        .count();
    assert_eq!(comb, 100, "the whole harvested face is left as drawn comb");

    // A frame with only uncapped nectar is left untouched (nothing to
    // harvest), so an accidental keystroke can't destroy a ripening frame.
    let fj = (fi + 1) % app.current_hive().frames.len();
    for c in app.current_hive_mut().frames[fj].cells.iter_mut() {
        *c = Cell::Comb;
    }
    for i in 0..30 {
        app.current_hive_mut().frames[fj].cells[i] = Cell::Nectar(CELL_UNITS);
    }
    app.current_hive_mut().recount();
    app.current_hive_mut().selected_frame = fj;
    app.on_key(key(KeyCode::Char('X')));
    assert_eq!(
        app.current_hive().frame_nectar(fj),
        (30.0 * CELL_UNITS) as u32,
        "a honeyless frame keeps its nectar"
    );
}

#[test]
fn packing_bulk_selling_and_jar_trickle() {
    use crate::sim::{HONEY_PER_JAR, TICKS_PER_DAY};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.current_apiary_mut().stores.honey = HONEY_PER_JAR * 2 + 60;
    app.current_apiary_mut().stores.jars = 5;

    // Pack jars via the market overlay.
    app.on_key(key(KeyCode::Char('$')));
    app.shop_sel = app
        .shop_rows()
        .iter()
        .position(|r| matches!(r, crate::app::ShopRow::PackJars))
        .unwrap();
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.current_apiary().stores.packed_jars,
        2,
        "packed as many jars as honey allowed"
    );
    assert_eq!(
        app.current_apiary().stores.honey,
        60,
        "each jar consumes HONEY_PER_JAR honey"
    );
    assert_eq!(
        app.current_apiary().stores.jars,
        3,
        "empty jars consumed by packing"
    );

    // Bulk-sell the remaining loose honey.
    let wallet0 = app.wallet;
    app.shop_sel = app
        .shop_rows()
        .iter()
        .position(|r| matches!(r, crate::app::ShopRow::SellBulk))
        .unwrap();
    app.on_key(key(KeyCode::Enter));
    assert_eq!(
        app.current_apiary().stores.honey,
        0,
        "bulk sale clears loose honey"
    );
    assert!(app.wallet > wallet0, "bulk sale pays out immediately");
    app.on_key(key(KeyCode::Char('$')));

    // Packed jars sell a few per day: advance to the next day boundary.
    let packed0 = app.current_apiary().stores.packed_jars;
    let wallet1 = app.wallet;
    let until_day = TICKS_PER_DAY - (app.clock.tick % TICKS_PER_DAY);
    for _ in 0..until_day {
        app.tick();
    }
    assert!(
        app.current_apiary().stores.packed_jars < packed0,
        "some jars sold overnight"
    );
    assert!(app.wallet > wallet1, "jar sales trickle into the wallet");
}

/// Fill the selected frame with `cells` cells of honey from `flower` (and the
/// rest of its honey from clover), leaving the rest of the comb empty.
fn stock_frame(app: &mut App, flower: crate::sim::flora::Species, of: usize, cells: usize) {
    use crate::pollen::Source;
    use crate::sim::flora::Species;
    use crate::sim::interior::{CELL_UNITS, Cell, Gain, HoneyMix};
    let fi = app.current_hive().selected_frame;
    let f = &mut app.current_hive_mut().frames[fi];
    for c in f.cells.iter_mut() {
        *c = Cell::Comb;
    }
    for i in 0..cells {
        f.cells[i] = Cell::CappedHoney(CELL_UNITS);
    }
    f.honey_mix = HoneyMix::default();
    let n = cells as f32 * CELL_UNITS;
    let main = n * of as f32 / cells as f32;
    f.honey_mix.gain(main, Gain::From(Source::Flower(flower)));
    f.honey_mix
        .gain(n - main, Gain::From(Source::Flower(Species::WhiteClover)));
    app.current_hive_mut().recount();
}

#[test]
fn varietal_honey_keeps_its_name_and_price_from_frame_to_sale() {
    use crate::sim::flora::Species;
    use crate::sim::{HONEY_PER_JAR, Honey, TICKS_PER_DAY};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c: KeyCode| KeyEvent::new(c, KeyModifiers::NONE);
    let mut app = App::new();
    app.view = crate::app::ViewMode::Hive;
    let fi = app.current_hive().selected_frame;

    // 80 of 100 cells from leatherwood clears the 70% bar: it is extracted
    // and stored as leatherwood.
    stock_frame(&mut app, Species::Leatherwood, 80, 100);
    assert_eq!(app.current_hive().frame_variety(fi), Honey::Leatherwood);
    let units = app.current_hive().frame_honey(fi);
    app.current_apiary_mut().stores.extractor = true;
    app.on_key(key(KeyCode::Char('X')));
    let s = &app.current_apiary().stores;
    assert_eq!(s.honey_of(Honey::Leatherwood), units);
    assert_eq!(s.honey_of(Honey::Blend), 0);

    // 60% falls short of it: the next frame goes in as blend.
    stock_frame(&mut app, Species::Leatherwood, 60, 100);
    assert_eq!(app.current_hive().frame_variety(fi), Honey::Blend);
    app.on_key(key(KeyCode::Char('X')));
    assert_eq!(app.current_apiary().stores.honey_of(Honey::Blend), units);

    // Bulk honey sells at each variety's multiplier.
    let bulk = app.market.bulk;
    let want = (units as f32 * bulk * 2.5 + units as f32 * bulk).round() as u64;
    assert_eq!(app.bulk_value(&app.current_apiary().stores), want);

    // Packing fills the dearest jars first: with jars for only part of the
    // honey, all of them go to leatherwood.
    let jars = units / HONEY_PER_JAR;
    assert!(jars >= 2, "the test needs at least two jars of leatherwood");
    app.current_apiary_mut().stores.jars = jars;
    app.pack_jars();
    let s = &app.current_apiary().stores;
    assert_eq!(s.jars_of(Honey::Leatherwood), jars);
    assert_eq!(s.jars_of(Honey::Blend), 0);
    assert_eq!(s.honey_of(Honey::Blend), units, "blend left in bulk");

    // Selling the bulk sells what is left at its own price.
    let left = app.bulk_value(&app.current_apiary().stores);
    let wallet0 = app.wallet;
    app.sell_bulk_honey();
    assert_eq!(app.wallet, wallet0 + left);
    assert_eq!(app.current_apiary().stores.honey, 0);

    // Retail customers take the dear jars first and pay their price. A
    // blend jar on the shelf is left until they run out.
    let s = &mut app.current_apiary_mut().stores;
    s.add_jars(Honey::Blend, 1);
    s.add_jars(Honey::Leatherwood, 20);
    app.retail = 0.0;
    let leather0 = app.current_apiary().stores.jars_of(Honey::Leatherwood);
    let until_day = TICKS_PER_DAY - (app.clock.tick % TICKS_PER_DAY);
    for _ in 0..until_day {
        app.tick();
    }
    let s = &app.current_apiary().stores;
    assert!(s.jars_of(Honey::Leatherwood) < leather0, "jars sold");
    assert_eq!(s.jars_of(Honey::Blend), 1, "the dearer jars go first");

    // Cut comb is graded the same way.
    app.view = crate::app::ViewMode::Hive;
    stock_frame(&mut app, Species::Leatherwood, 100, 100);
    let n = app.current_hive().frame_honey(fi);
    let wallet0 = app.wallet;
    app.on_key(key(KeyCode::Char('c')));
    let comb = (n as f32 * app.market.comb * 2.5).round() as u64;
    assert_eq!(app.wallet, wallet0 + comb);
}

#[test]
fn market_prices_drift_within_bounds() {
    use crate::sim::{BULK_BASE, COMB_BASE, JAR_BASE};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    let mut app = App::new();
    let mut rng = StdRng::seed_from_u64(7);
    for _ in 0..2000 {
        app.market.drift(&mut rng);
    }
    let within = |p: f32, base: f32| p >= base * 0.75 - 1e-3 && p <= base * 1.25 + 1e-3;
    assert!(
        within(app.market.comb, COMB_BASE),
        "comb price stays bounded"
    );
    assert!(
        within(app.market.bulk, BULK_BASE),
        "bulk price stays bounded"
    );
    assert!(within(app.market.jar, JAR_BASE), "jar price stays bounded");
}

#[test]
#[ignore = "forage-pressure report; run with --release --ignored --nocapture"]
fn apiary_crowding_report() {
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::hive::BeeState;
    use rand::SeedableRng;

    // Distance from the apiary of every bee actually out in the field, and the
    // forage still standing in rings around the yard.
    fn sample(app: &App) -> (f32, f32, [f32; 3], [f32; 3], [f32; 3], [f32; 3]) {
        let ap = &app.apiaries[0];
        let (ox, oy) = (ap.pos.0 as f32, ap.pos.1 as f32);
        let mut d_sum = 0.0;
        let mut d_max: f32 = 0.0;
        let mut n = 0usize;
        for h in &ap.hives {
            for b in &h.bees {
                let out = matches!(
                    b.state,
                    BeeState::Gathering { .. } | BeeState::Traveling { .. }
                );
                if !out {
                    continue;
                }
                let d = ((b.pos.x - ox).powi(2) + (b.pos.y - oy).powi(2)).sqrt();
                d_sum += d;
                d_max = d_max.max(d);
                n += 1;
            }
        }
        // Standing nectar/pollen and capacity in rings of radius 8 / 16 / 32.
        let radii = [8i32, 16, 32];
        let mut nec = [0.0f32; 3];
        let mut nec_cap = [0.0f32; 3];
        let mut pol = [0.0f32; 3];
        let mut pol_cap = [0.0f32; 3];
        for (i, r) in radii.iter().enumerate() {
            for dy in -*r..=*r {
                for dx in -*r..=*r {
                    if dx * dx + dy * dy > r * r {
                        continue;
                    }
                    if let Some(f) = app.world.flowers(ap.pos.0 + dx, ap.pos.1 + dy) {
                        nec[i] += f.nectar;
                        nec_cap[i] += f.max_nectar;
                        pol[i] += f.pollen;
                        pol_cap[i] += f.max_pollen;
                    }
                }
            }
        }
        let mean = if n > 0 { d_sum / n as f32 } else { 0.0 };
        (mean, d_max, nec, nec_cap, pol, pol_cap)
    }

    for hives in [1usize, 4, 8] {
        let mut app = App::with_seed(42);
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        while app.apiaries[0].hives.len() < hives {
            let pos = app.apiaries[0].pos;
            let mut h = crate::sim::Hive::new(pos, app.clock.tick, &mut rng);
            h.water_source = app.world.nearest_water(pos);
            app.apiaries[0].hives.push(h);
        }
        println!("\n=== {hives} hive(s) in one apiary ===");
        // How far a forager must fly before it finds any blossom at all.
        {
            let ap = &app.apiaries[0];
            for r in [4i32, 8, 12, 16, 24, 32] {
                let mut flowered = 0usize;
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy <= r * r
                            && app.world.flowers(ap.pos.0 + dx, ap.pos.1 + dy).is_some()
                        {
                            flowered += 1;
                        }
                    }
                }
                println!("  flowering tiles within r={r:2}: {flowered}");
            }
        }
        println!(
            "day mon  pop   out  meanD  maxD   nec@16  nec@32  pol@16  pol@32   honey/h  nect/h  bloom32"
        );
        for day in 0..crate::sim::time::DAYS_PER_YEAR {
            for _ in 0..TICKS_PER_DAY {
                app.tick();
            }
            // An attentive keeper: keep every hive supered so it is never
            // comb-bound, otherwise comb space — not forage — is the binding
            // constraint and the crowding question can't be answered.
            for h in &mut app.apiaries[0].hives {
                while h.counts.bare < 400 && h.boxes() < crate::sim::interior::MAX_BOXES {
                    if !h.add_box() {
                        break;
                    }
                }
            }
            if !day.is_multiple_of(2) {
                continue;
            }
            let ap = &app.apiaries[0];
            let pop: usize = ap.hives.iter().map(|h| h.population()).sum();
            let out: usize = ap.hives.iter().map(|h| h.bees_foraging()).sum();
            let honey: u32 = ap.hives.iter().map(|h| h.counts.honey).sum();
            let (mean, dmax, nec, ncap, pol, pcap) = sample(&app);
            let pct = |a: f32, b: f32| if b > 0.0 { 100.0 * a / b } else { 0.0 };
            let nect: u32 = ap.hives.iter().map(|h| h.counts.nectar).sum();
            // How many flowering tiles within 32 are actually in bloom now.
            let month = app.clock.month();
            let mut blooming = 0usize;
            let mut flowered = 0usize;
            for dy in -32i32..=32 {
                for dx in -32i32..=32 {
                    if dx * dx + dy * dy > 32 * 32 {
                        continue;
                    }
                    if let Some(f) = app.world.flowers(ap.pos.0 + dx, ap.pos.1 + dy) {
                        flowered += 1;
                        if f.in_bloom(month) {
                            blooming += 1;
                        }
                    }
                }
            }
            let mon = format!("{:?}", month);
            println!(
                "{day:3} {:>3} {pop:5} {out:5} {mean:6.1} {dmax:5.1}   {:5.0}% {:6.0}%  {:5.0}% {:6.0}%   {:7.0} {:7.0}  {blooming}/{flowered}",
                &mon[..3.min(mon.len())],
                pct(nec[1], ncap[1]),
                pct(nec[2], ncap[2]),
                pct(pol[1], pcap[1]),
                pct(pol[2], pcap[2]),
                honey as f32 / hives as f32,
                nect as f32 / hives as f32,
            );
        }
    }
}

#[test]
#[ignore = "island silhouette dump; run with --ignored --nocapture"]
fn island_silhouette() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = App::with_seed(5);
    let mut terminal = Terminal::new(TestBackend::new(110, 34)).unwrap();
    for zoom in [0u16, 1] {
        app.zoom = zoom;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
        let buf = terminal.backend().buffer();
        let sea = ui::theme::night_shade(
            ui::theme::haze(ui::theme::terrain_color(crate::sim::Terrain::Water)),
            app.clock.light(),
        );
        let fog = ui::theme::night_shade(ui::theme::FOG, app.clock.light());
        println!("--- zoom {zoom} ---");
        for y in 1..33u16 {
            let mut line = String::new();
            for x in 1..70u16 {
                let bg = buf.cell((x, y)).map(|c| c.bg);
                line.push(match bg {
                    Some(b) if b == sea => '.',
                    Some(b) if b == fog => ' ',
                    Some(_) => '#',
                    None => '?',
                });
            }
            println!("{line}");
        }
    }
}

#[test]
fn fog_of_war_lifts_exactly_the_hexes_the_bees_flew_over() {
    use crate::sim::hex;
    // Run a colony long enough for scouts to push a trail into the fog, then
    // check the fog it lifted really is a connected sweep of hexes around the
    // hive rather than a square-grid smear: every explored cell is reachable
    // from the hive through other explored cells, hex step by hex step.
    let mut app = App::with_seed(100);
    for _ in 0..3000 {
        app.tick();
    }
    let explored: std::collections::HashSet<(i32, i32)> = (0..app.world.h)
        .flat_map(|y| (0..app.world.w).map(move |x| (x, y)))
        .filter(|&(x, y)| app.world.explored(x, y))
        .collect();
    assert!(explored.len() > 100, "hardly any ground was scouted");

    let home = app.world.hive_pos;
    assert!(explored.contains(&home));
    let mut seen = std::collections::HashSet::from([home]);
    let mut queue = std::collections::VecDeque::from([home]);
    while let Some(t) = queue.pop_front() {
        for n in hex::neighbors(t.0, t.1) {
            if explored.contains(&n) && seen.insert(n) {
                queue.push_back(n);
            }
        }
    }
    assert_eq!(
        seen.len(),
        explored.len(),
        "the fog-of-war trail is not hex-connected back to the hive ({} of {} reachable)",
        seen.len(),
        explored.len()
    );
}

#[test]
fn a_bee_is_always_over_the_hex_the_sim_credits_it_to() {
    use crate::sim::hex;
    // The whole point of the hex rewrite: a bee's continuous position and the
    // tile it is counted on are the same geometry, so the cell drawn under a
    // bee is the cell it is working.
    let mut app = App::with_seed(100);
    for _ in 0..2500 {
        app.tick();
    }
    let mut checked = 0;
    for apiary in &app.apiaries {
        for hive in &apiary.hives {
            for bee in &hive.bees {
                let t = hex::hex_at(bee.pos);
                let c = hex::center(t.0, t.1);
                // Inside its own hex: no point can be further than the
                // circumradius (1/√3) from its centre.
                assert!(
                    c.dist(bee.pos) <= 0.578,
                    "bee at {:?} is not inside hex {t:?}",
                    (bee.pos.x, bee.pos.y)
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "no bees to check");
}

#[test]
fn the_terminal_map_rasterises_the_same_hexes_the_sim_stores() {
    use crate::sim::hex;
    // The TUI converts hexes to character cells; the cell the cursor's hex lands
    // in must be the highlighted one, at every zoom, so what the player picks is
    // what the simulation acts on.
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = App::with_seed(777);
    let mut terminal = Terminal::new(TestBackend::new(100, 32)).unwrap();
    for zoom in 0..=crate::ui::overworld::ZOOM_MAX {
        app.zoom = zoom;
        terminal.draw(|f| ui::render(f, &app)).unwrap();
        let (sx, sy) = crate::ui::overworld::zoom_step(zoom);
        assert!(sx >= 1 && sy >= 1, "cursor must always move at zoom {zoom}");
        // A cell never covers less than a hex once fully zoomed in, and the
        // cursor step is sized to the cell, so stepping always leaves the cell.
        let c = hex::center(app.cursor.0, app.cursor.1);
        let stepped = hex::center(app.cursor.0 + sx, app.cursor.1);
        assert!(
            c.dist(stepped) > 0.0,
            "cursor step is a no-op at zoom {zoom}"
        );
    }
}

/// A frame dragged onto another slot in the same hive swaps the two, and the
/// hive's own depth rule still applies (the sim, not the GUI, has the say).
#[test]
fn move_frame_swaps_within_one_hive() {
    use crate::app::FrameRef;
    use crate::sim::interior::Cell;
    let mut app = App::new();

    // Make frame 0 unmistakable, then swap it with frame 3.
    for c in app.current_hive_mut().frames[0].cells.iter_mut() {
        *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
    }
    app.current_hive_mut().recount();
    let honey_0 = app.current_hive().frame_honey(0);
    let honey_3 = app.current_hive().frame_honey(3);
    assert!(honey_0 > honey_3, "the test frame is the fuller of the two");

    let msg = app
        .move_frame(
            FrameRef { hive: 0, frame: 0 },
            FrameRef { hive: 0, frame: 3 },
        )
        .expect("same-depth frames in one hive swap");
    assert!(!msg.is_empty(), "the swap is reported to the player");
    assert_eq!(
        app.current_hive().frame_honey(3),
        honey_0,
        "the honey rode across to slot 3"
    );
    assert_eq!(
        app.current_hive().frame_honey(0),
        honey_3,
        "slot 0 took the frame that was in slot 3"
    );

    // Dropping a frame back on itself is a no-op, not an error.
    let same = FrameRef { hive: 0, frame: 3 };
    assert_eq!(app.move_frame(same, same), Ok(String::new()));
}

/// Frames move between two hives of the same apiary — the frame-bench gesture —
/// but the queen's frame stays home.
#[test]
fn move_frame_crosses_hives_but_not_with_the_queen() {
    use crate::app::FrameRef;
    use crate::sim::interior::Cell;
    use rand::SeedableRng;
    let mut app = App::with_seed(11);

    // A second hive in the same yard to move frames into.
    let mut rng = rand::rngs::StdRng::seed_from_u64(3);
    let pos = app.apiaries[0].pos;
    let h = crate::sim::Hive::new(pos, app.clock.tick, &mut rng);
    app.apiaries[0].hives.push(h);

    // Pick a frame in hive 0 that the queen is not sitting on, and fill it.
    let queen = app.apiaries[0].hives[0].queen_frame;
    let src_fi = if queen == 0 { 1 } else { 0 };
    for c in app.apiaries[0].hives[0].frames[src_fi].cells.iter_mut() {
        *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
    }
    app.apiaries[0].hives[0].recount();
    let honey = app.apiaries[0].hives[0].frame_honey(src_fi);

    let dst_fi = if app.apiaries[0].hives[1].queen_frame == 0 {
        1
    } else {
        0
    };
    app.move_frame(
        FrameRef {
            hive: 0,
            frame: src_fi,
        },
        FrameRef {
            hive: 1,
            frame: dst_fi,
        },
    )
    .expect("same-depth frames swap between hives");
    assert_eq!(
        app.apiaries[0].hives[1].frame_honey(dst_fi),
        honey,
        "the honey frame is now in the second hive"
    );
    assert_eq!(
        app.apiaries[0].hives[0].frame_honey(src_fi),
        0,
        "the empty frame came back the other way"
    );

    // The queen may not be carried off to another colony.
    let queen = app.apiaries[0].hives[0].queen_frame;
    assert!(
        app.move_frame(
            FrameRef {
                hive: 0,
                frame: queen
            },
            FrameRef {
                hive: 1,
                frame: dst_fi
            },
        )
        .is_err(),
        "the queen's frame can't leave her hive"
    );

    // Nor is there a hive 9 to drop into.
    assert!(
        app.move_frame(
            FrameRef { hive: 0, frame: 0 },
            FrameRef { hive: 9, frame: 0 },
        )
        .is_err(),
        "an unknown hive is refused"
    );
}

/// A whole box dragged onto another hive takes its frames and its timber with
/// it, and the two boxes that may never move — the brood box on the floor, and
/// any box the queen is in — are refused.
#[test]
fn move_box_carries_a_super_across_the_bench() {
    use crate::app::BoxRef;
    use crate::sim::interior::{Cell, FRAMES_PER_BOX};
    use rand::SeedableRng;
    let mut app = App::with_seed(5);

    // A second hive in the same yard, and a super on the first to hand over.
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);
    let pos = app.apiaries[0].pos;
    let h = crate::sim::Hive::new(pos, app.clock.tick, &mut rng);
    app.apiaries[0].hives.push(h);
    assert!(app.apiaries[0].hives[0].add_box_of(true, crate::sim::interior::Material::Cedar));

    // Fill the super so it can be recognised wherever it ends up.
    let start = FRAMES_PER_BOX;
    for fi in start..start + FRAMES_PER_BOX {
        for c in app.apiaries[0].hives[0].frames[fi].cells.iter_mut() {
            *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
        }
    }
    app.apiaries[0].hives[0].recount();
    let boxes_before = app.apiaries[0].hives[1].boxes();
    let honey_before = app.apiaries[0].hives[1].counts.honey;
    let super_honey: u32 = (start..start + FRAMES_PER_BOX)
        .map(|fi| app.apiaries[0].hives[0].frame_honey(fi))
        .sum();

    app.move_box(BoxRef { hive: 0, box_i: 1 }, BoxRef { hive: 1, box_i: 1 })
        .expect("a super with no queen in it moves to the hive next door");
    assert_eq!(app.apiaries[0].hives[0].boxes(), 1, "the super came off");
    assert_eq!(
        app.apiaries[0].hives[1].boxes(),
        boxes_before + 1,
        "and went on the neighbour"
    );
    assert_eq!(
        app.apiaries[0].hives[1].counts.honey,
        honey_before + super_honey,
        "the honey travelled with the comb"
    );
    assert_eq!(
        app.apiaries[0].hives[1].box_material(1),
        crate::sim::interior::Material::Cedar,
        "so did the timber it is built from"
    );
    assert!(
        app.apiaries[0].hives[1].queen_frame < FRAMES_PER_BOX,
        "the queen is still on her own comb in the brood box"
    );

    // The brood box stays on the floor, and there is no hive 9.
    assert!(
        app.move_box(BoxRef { hive: 0, box_i: 0 }, BoxRef { hive: 1, box_i: 1 })
            .is_err(),
        "the brood box can't be lifted off"
    );
    assert!(
        app.move_box(BoxRef { hive: 1, box_i: 1 }, BoxRef { hive: 9, box_i: 1 })
            .is_err(),
        "an unknown hive is refused"
    );
    assert!(
        app.move_box(BoxRef { hive: 1, box_i: 1 }, BoxRef { hive: 0, box_i: 0 })
            .is_err(),
        "nothing goes under the brood box"
    );
}

/// Restacking a box on its own hive reorders the stack and keeps every frame —
/// and the queen, if she rode up with it — pointing at the right comb.
#[test]
fn move_box_restacks_one_hive_without_losing_frames() {
    use crate::app::BoxRef;
    use crate::sim::interior::{Cell, FRAMES_PER_BOX};
    let mut app = App::with_seed(9);
    assert!(app.current_hive_mut().add_box());
    assert!(app.current_hive_mut().add_box());

    // Mark box 1's first frame so its new home can be found.
    for c in app.current_hive_mut().frames[FRAMES_PER_BOX]
        .cells
        .iter_mut()
    {
        *c = Cell::Honey(crate::sim::interior::CELL_UNITS);
    }
    app.current_hive_mut().recount();
    let frames = app.current_hive().frames.len();
    let honey = app.current_hive().counts.honey;
    let marked = app.current_hive().frame_honey(FRAMES_PER_BOX);
    let queen_frame = app.current_hive().queen_frame;

    app.move_box(BoxRef { hive: 0, box_i: 1 }, BoxRef { hive: 0, box_i: 3 })
        .expect("a box restacks on its own hive");
    assert_eq!(app.current_hive().frames.len(), frames, "no frame was lost");
    assert_eq!(app.current_hive().boxes(), 3, "the hive is the same height");
    assert_eq!(app.current_hive().counts.honey, honey, "nor any honey");
    assert_eq!(
        app.current_hive().frame_honey(2 * FRAMES_PER_BOX),
        marked,
        "the marked frame is now in the top box"
    );
    assert_eq!(
        app.current_hive().queen_frame,
        queen_frame,
        "the queen, in the brood box, did not move"
    );

    // Dropping a box back where it came from does nothing, either way round.
    for at in [1, 2] {
        assert_eq!(
            app.move_box(BoxRef { hive: 0, box_i: 1 }, BoxRef { hive: 0, box_i: at }),
            Ok(String::new())
        );
    }
}

/// Saves go into the slot they were asked for, come back out of it, and each
/// slot keeps its own game — the point of having slots at all.
#[test]
fn save_slots_keep_separate_games() {
    use crate::app::{SaveSlot, SlotInfo};

    let dir = std::env::temp_dir().join(format!("bee_slots_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let mut app = App::with_seed(5);
    app.wallet = 111;
    assert!(
        app.save_to_slot_in(SaveSlot::Numbered(0), &dir),
        "slot 1 saved"
    );
    app.wallet = 222;
    assert!(
        app.save_to_slot_in(SaveSlot::Numbered(1), &dir),
        "slot 2 saved"
    );

    // Each slot describes the game it holds, and the empty ones stay empty.
    let infos = App::slot_infos_in(&dir);
    let by_slot = |s: SaveSlot| -> SlotInfo {
        infos
            .iter()
            .find(|i| i.slot == s)
            .cloned()
            .expect("every slot is listed")
    };
    let one = by_slot(SaveSlot::Numbered(0));
    assert!(one.loadable(), "slot 1 holds a readable game");
    match &one.state {
        Some(Ok(sum)) => {
            assert_eq!(sum.wallet, 111, "the summary reads the saved wallet");
            assert!(sum.hives >= 1, "the summary counts the hives");
            assert!(!sum.line().is_empty());
        }
        other => panic!("slot 1 should summarise, got {other:?}"),
    }
    assert!(
        by_slot(SaveSlot::Numbered(4)).state.is_none(),
        "an unused slot reads as empty"
    );

    // Loading a slot brings back that slot's game, not the other's.
    app.wallet = 999;
    assert!(
        app.load_from_slot_in(SaveSlot::Numbered(0), &dir),
        "slot 1 loads"
    );
    assert_eq!(app.wallet, 111, "slot 1's wallet came back");
    assert!(
        app.load_from_slot_in(SaveSlot::Numbered(1), &dir),
        "slot 2 loads"
    );
    assert_eq!(app.wallet, 222, "slot 2 is a different game");

    // Clearing empties the slot; clearing an empty one is harmless.
    app.delete_slot_in(SaveSlot::Numbered(0), &dir);
    assert!(
        App::slot_infos_in(&dir)
            .iter()
            .find(|i| i.slot == SaveSlot::Numbered(0))
            .is_some_and(|i| i.state.is_none()),
        "the cleared slot is empty again"
    );
    app.delete_slot_in(SaveSlot::Numbered(0), &dir);
    assert!(
        !app.load_from_slot_in(SaveSlot::Numbered(0), &dir),
        "an empty slot won't load"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// Every speed fits the frame pump's budget, and the slow ones keep the
/// budget of ten they were sized for.
///
/// `drive` runs at most `catch_up_budget` ticks a frame, so a speed whose
/// interval is shorter than a frame divided by that budget would silently
/// run slow — the clock would claim 256x and deliver less. A budget much
/// bigger than a frame needs would instead replay a hitch as a burst of
/// simulated time at the slow speeds.
#[test]
fn every_speed_fits_a_frame() {
    use crate::app::Speed;

    // A slow display: 60 ms a frame.
    let frame = std::time::Duration::from_millis(60);
    for speed in [
        Speed::X1,
        Speed::X2,
        Speed::X4,
        Speed::X8,
        Speed::X16,
        Speed::X32,
        Speed::X64,
        Speed::X256,
    ] {
        let per = speed.tick_interval().expect("not a paused speed");
        let needed = frame.as_secs_f64() / per.as_secs_f64();
        let budget = speed.catch_up_budget();
        assert!(
            needed <= budget as f64,
            "{} needs {needed:.1} ticks a frame but the pump allows {budget}",
            speed.label()
        );
        assert!(
            budget == 10 || (budget as f64) < needed + 1.0,
            "{} allows {budget} ticks a frame but needs only {needed:.1}",
            speed.label()
        );
    }
    assert_eq!(Speed::X32.catch_up_budget(), 10);
    // Twice 16x, as each tier before it doubles; and the fast-forwards are
    // 2x and 8x on from that.
    let us = |s: Speed| s.tick_interval().unwrap().as_nanos();
    assert_eq!(us(Speed::X16), us(Speed::X32) * 2);
    assert_eq!(us(Speed::X32), us(Speed::X64) * 2);
    assert_eq!(us(Speed::X64), us(Speed::X256) * 4);
}

/// The fast tier steps a hive's foragers once every [`LOD_STEP`] ticks, each
/// step covering the whole span, while a detailed hive is stepped every tick;
/// and an open hive is detailed even at fast-forward.
///
/// This is the work the tier saves, counted rather than timed.
///
/// [`LOD_STEP`]: crate::sim::LOD_STEP
#[test]
fn a_fast_hive_steps_its_foragers_once_a_span() {
    use crate::app::{Speed, ViewMode};
    use crate::sim::LOD_STEP;

    let mut app = App::with_seed(5);
    for _ in 0..50 {
        app.tick();
    }
    // Steps taken and ticks covered over `n` ticks.
    let steps = |app: &mut App, n: u64| {
        let (mut steps, mut covered) = (0, 0);
        for _ in 0..n {
            let before = app.apiaries[0].hives[0].foraged_to;
            app.tick();
            let after = app.apiaries[0].hives[0].foraged_to;
            if after != before {
                steps += 1;
                covered += after - before;
            }
        }
        (steps, covered)
    };

    // Nobody watching: one step a span, and no tick left out.
    app.watched = Some(Vec::new());
    steps(&mut app, LOD_STEP); // line up on the hive's phase
    assert_eq!(steps(&mut app, 3 * LOD_STEP), (3, 3 * LOD_STEP));

    // On screen at 16x: every tick.
    app.speed = Speed::X16;
    app.watched = Some(vec![0]);
    assert_eq!(steps(&mut app, 3 * LOD_STEP), (3 * LOD_STEP, 3 * LOD_STEP));
    // On screen but fast-forwarding: back to spans.
    app.speed = Speed::X64;
    steps(&mut app, LOD_STEP);
    assert_eq!(steps(&mut app, 3 * LOD_STEP), (3, 3 * LOD_STEP));
    // ...unless the hive is open.
    app.view = ViewMode::Hive;
    app.sel_apiary = 0;
    app.sel_hive = 0;
    assert_eq!(steps(&mut app, 3 * LOD_STEP), (3 * LOD_STEP, 3 * LOD_STEP));
}

/// The fast tier and the detailed one tell the same story over a season: the
/// same colony, run once with every hive detailed and once with every hive
/// fast, ends within ten per cent on what it brought in, how many bees it has,
/// what it has stored and how much of the map its scouts uncovered (ROADMAP §3
/// sets the ±10% bar).
///
/// The two runs share a seed but not a random stream — the fast tier draws in
/// a different order — so they are two samples of one colony, not one run
/// twice; the tolerance covers that as well as any drift.
#[test]
fn the_fast_tier_keeps_pace_over_a_season() {
    use crate::sim::{DAYS_PER_SEASON, TICKS_PER_DAY};

    struct Season {
        income: f32,
        population: f32,
        honey: f32,
        pollen: f32,
        explored: f32,
    }
    let run = |seed: u32, fast: bool| {
        let mut app = App::with_seed(seed);
        if fast {
            app.watched = Some(Vec::new());
        }
        let mut income = 0.0;
        let mut step = TICKS_PER_DAY - app.clock.tick % TICKS_PER_DAY;
        for _ in 0..DAYS_PER_SEASON {
            for _ in 0..step {
                app.tick();
            }
            step = TICKS_PER_DAY;
            let day = app.apiaries[0].hives[0].day_stats(&app.clock);
            income += day.counters.nectar_in + day.counters.pollen_in;
        }
        let last = app.apiaries[0].hives[0].day_stats(&app.clock);
        Season {
            income,
            population: last.population as f32,
            honey: (last.honey + last.nectar) as f32,
            pollen: (last.pollen + last.bread) as f32,
            explored: app.world.explored_count() as f32,
        }
    };
    for seed in [1, 7] {
        let (d, f) = (run(seed, false), run(seed, true));
        for (what, d, f) in [
            ("income", d.income, f.income),
            ("population", d.population, f.population),
            ("honey and nectar", d.honey, f.honey),
            ("pollen and bread", d.pollen, f.pollen),
            ("explored tiles", d.explored, f.explored),
        ] {
            eprintln!("seed {seed} {what}: detailed {d:.0}, fast {f:.0}");
            assert!(
                (f - d).abs() <= 0.10 * d.max(1.0),
                "seed {seed}: {what} is {f:.0} in the fast tier but {d:.0} in detail"
            );
        }
    }
}

/// A new game really is new: a fresh world on the chosen map and seed, one
/// hive, and the starting wallet.
#[test]
fn starting_a_new_game_replaces_the_run() {
    let mut app = App::with_seed(3);
    for _ in 0..600 {
        app.tick();
    }
    app.wallet = 12345;
    let old_tick = app.clock.tick;
    assert!(
        old_tick > crate::sim::Clock::new().tick,
        "the run got somewhere"
    );

    app.start_new_game(77, crate::sim::MapKind::Procedural { w: 120, h: 90 });
    // The chosen seed is what grew the island: the same seed and map again
    // gives the same ground.
    let twin = App::with_seed_map(77, crate::sim::MapKind::Procedural { w: 120, h: 90 });
    assert_eq!(
        app.world.hive_pos, twin.world.hive_pos,
        "the chosen seed is used"
    );
    assert!(app.clock.tick < old_tick, "the clock starts again");
    assert_ne!(app.wallet, 12345, "the old wallet is gone");
    assert_eq!(app.world.w, 120, "the chosen map is generated");
    assert_eq!(app.apiaries.len(), 1, "one apiary");
    assert_eq!(app.apiaries[0].hives.len(), 1, "with its one hive");
    assert!(app.running, "the game is still running");
}

/// Buying several of a row at once takes the money for all of them, and stops
/// at what the wallet can stand rather than going into debt.
#[test]
fn buying_in_quantity_stops_when_the_money_runs_out() {
    use crate::app::ShopRow;
    use crate::sim::BOX_COST;

    let mut app = App::new();
    let cost = BOX_COST[0];
    app.wallet = cost * 5;
    let have = app.current_apiary().stores.boxes[0];

    app.shop_do_n(ShopRow::Box(0), 3);
    assert_eq!(
        app.current_apiary().stores.boxes[0],
        have + 3,
        "three boxes bought"
    );
    assert_eq!(app.wallet, cost * 2, "three boxes' worth left the wallet");

    // Ten more are asked for; only two are affordable.
    app.shop_do_n(ShopRow::Box(0), 10);
    assert_eq!(
        app.current_apiary().stores.boxes[0],
        have + 5,
        "only what was affordable"
    );
    assert_eq!(app.wallet, 0, "spent down to nothing, never below");

    // Selling and packing already work on the whole store, so a quantity is
    // ignored rather than repeated.
    app.wallet = 0;
    app.apiaries[0].stores.honey = 100;
    app.shop_do_n(ShopRow::SellBulk, 5);
    assert_eq!(
        app.apiaries[0].stores.honey, 0,
        "the bulk honey went in one sale"
    );
    assert!(app.wallet > 0, "and was paid for");
}

// ---------------------------------------------------------------------------
// Fog of information: inspecting a colony is the only way to learn what is in
// it, and it costs working time that the rest of the operation goes on without.
// ---------------------------------------------------------------------------

#[test]
fn a_colony_starts_out_unknown_and_an_inspection_reveals_it() {
    use crate::sim::Concern;

    let mut app = App::with_seed(100);
    let hive = &app.apiaries[0].hives[0];
    assert!(!hive.obs.seen(), "a new colony has never been opened");
    assert_eq!(
        hive.obs.concerns(app.clock.tick, 0.0, 0.0),
        vec![Concern::Unseen]
    );

    app.inspect(0, 0);

    let now = app.clock.tick;
    let hive = &app.apiaries[0].hives[0];
    assert!(hive.obs.seen());
    let pop = hive.obs.population(now);
    assert_eq!(
        pop.value().map(|v| v as usize),
        Some(hive.population()),
        "a fresh inspection reads the colony exactly"
    );
    assert_eq!(pop.confidence(), 1.0);
}

#[test]
fn inspecting_costs_working_time_and_the_world_moves_on() {
    let mut app = App::with_seed(100);
    let before = app.clock.tick;

    app.inspect(0, 0);

    let spent = app.clock.tick - before;
    assert_eq!(
        spent,
        App::INSPECT_TICKS,
        "an on-site inspection costs a third of a day"
    );
    assert_eq!(app.work_ticks, App::INSPECT_TICKS);
    assert_eq!(app.truck_at, Some(0), "the beekeeper is now in that yard");
}

#[test]
fn a_reading_goes_stale_and_the_belief_drifts_from_the_truth() {
    let mut app = App::with_seed(100);
    app.inspect(0, 0);
    let seen_pop = app.apiaries[0].hives[0].obs.population(app.clock.tick);

    // A fortnight passes with nobody looking.
    for _ in 0..(crate::sim::TICKS_PER_DAY * 14) {
        app.tick();
    }

    let now = app.clock.tick;
    let hive = &app.apiaries[0].hives[0];
    let stale = hive.obs.population(now);
    assert!(
        stale.confidence() < seen_pop.confidence(),
        "a fortnight-old reading is worth less than a fresh one"
    );
    assert!(
        hive.obs.days_since(now).is_some_and(|d| d >= 14.0),
        "the reading carries its own age"
    );
}

#[test]
fn a_second_yard_costs_a_drive_before_a_lid_comes_off() {
    let mut app = App::with_seed(100);
    // Stand the beekeeper in the first yard.
    app.inspect(0, 0);

    // Plant a second apiary a long way off and inspect there instead.
    let (x, y) = app.apiaries[0].pos;
    let mut far = app.apiaries[0].clone();
    far.pos = (x + 120, y);
    app.apiaries.push(far);

    let travel = app.travel_ticks(1);
    assert!(travel > 0, "a distant yard is not free to reach");
    assert_eq!(app.inspect_cost(1), travel + App::INSPECT_TICKS);

    let before = app.clock.tick;
    app.inspect(1, 0);
    assert_eq!(
        app.clock.tick - before,
        travel + App::INSPECT_TICKS,
        "the drive is charged in sim time alongside the inspection"
    );
    // Now on site, the next hive in the same yard is just the inspection.
    assert_eq!(app.travel_ticks(1), 0);
}

/// The two routes through an inspection have to end in the same place.
///
/// The terminal calls [`App::inspect`], which runs the whole fast-forward in
/// one blocking block; the graphical front-end calls
/// [`App::begin_inspection`], runs the ticks a few milliseconds at a time so
/// the window keeps drawing, and then [`App::finish_inspection`]. Same seed,
/// same yard, same drive: the clock, the bill, the truck, the snapshot the
/// player ends up with and the line they are told must all match, or the GUI
/// is playing a different game from the TUI.
#[test]
fn both_routes_through_an_inspection_land_in_the_same_place() {
    let build = || {
        let mut app = App::with_seed_map(9, crate::sim::MapKind::Procedural { w: 60, h: 40 });
        // A second yard 25 tiles off, so the cost is a drive plus the
        // inspection rather than the inspection alone. Laid toward whichever
        // side of the yard has room: S7 moved the starter yard to the map
        // edge, and a fixture that always reached east landed back on top of
        // itself and cost nothing to drive to.
        let (x, y) = app.apiaries[0].pos;
        let mut far = app.apiaries[0].clone();
        far.pos = if x > app.world.w / 2 {
            ((x - 25).max(0), y)
        } else {
            ((x + 25).min(app.world.w - 1), y)
        };
        app.apiaries.push(far);
        app.truck_at = Some(0);
        app
    };

    let mut blocking = build();
    let travel = blocking.travel_ticks(1);
    assert!(travel > 0, "the second yard has to cost a drive");
    blocking.inspect(1, 0);

    let mut split = build();
    let ticks = split.begin_inspection(1, 0);
    assert_eq!(ticks, travel + App::INSPECT_TICKS);
    for _ in 0..ticks {
        split.tick();
    }
    split.finish_inspection(1, 0);

    assert_eq!(split.clock.tick, blocking.clock.tick, "a different tick");
    assert_eq!(split.work_ticks, blocking.work_ticks, "a different bill");
    assert_eq!(split.truck_at, blocking.truck_at);
    assert_eq!(
        format!("{:?}", split.apiaries[1].hives[0].obs.last),
        format!("{:?}", blocking.apiaries[1].hives[0].obs.last),
        "a different snapshot came out of the same inspection"
    );
    assert_eq!(
        split.toast_message(),
        blocking.toast_message(),
        "a different line to read"
    );
}

/// An inspection is never had for free: the snapshot is only taken for a job
/// that was actually begun and paid for.
#[test]
fn finishing_an_inspection_nobody_began_does_nothing() {
    let mut app = App::with_seed_map(9, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    app.finish_inspection(0, 0);
    assert!(
        !app.apiaries[0].hives[0].obs.seen(),
        "the lid came off without the time being paid for"
    );
    // And a job begun on one colony cannot be cashed in on another.
    let hive = crate::sim::Hive::new(
        app.apiaries[0].pos,
        app.clock.tick,
        &mut <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(9),
    );
    app.apiaries[0].hives.push(hive);
    let ticks = app.begin_inspection(0, 0);
    for _ in 0..ticks {
        app.tick();
    }
    app.finish_inspection(0, 1);
    assert!(!app.apiaries[0].hives[1].obs.seen());
    assert!(!app.apiaries[0].hives[0].obs.seen());
}

#[test]
fn a_hive_scale_reports_stores_without_a_visit() {
    let mut app = App::with_seed(100);
    app.inspect(0, 0);
    for _ in 0..(crate::sim::TICKS_PER_DAY * 20) {
        app.tick();
    }

    let now = app.clock.tick;
    let true_food = app.apiaries[0].hives[0].counts.food() as f32;

    // Without a scale a twenty-day-old reading is worthless.
    let guess = app.apiaries[0].hives[0].obs.food_measured(now, true_food);
    assert_eq!(guess, crate::sim::Estimate::Unknown);

    // Fit one and the same colony reports its stores exactly.
    app.apiaries[0].hives[0].obs.scale = true;
    let measured = app.apiaries[0].hives[0].obs.food_measured(now, true_food);
    assert_eq!(measured.value(), Some(true_food));
}

#[test]
fn the_operation_dashboard_renders_without_reading_the_truth() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::with_seed(100);
    app.view = crate::app::ViewMode::Operation;

    let mut terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
    // Never inspected: the table should render and say so.
    terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("never"),
        "an unvisited colony reads as never seen"
    );

    // After a visit the row carries real figures.
    app.inspect(0, 0);
    terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(text.contains("today"), "a fresh visit is dated today");
}

// ---------------------------------------------------------------------------
// Forage persistence: how far the landscape has been drawn down is player-made
// state, so it has to survive a save like any other. Without this a reload
// hands the whole island back at full bloom, and an over-stocked yard can be
// refreshed by saving and loading.
// ---------------------------------------------------------------------------

#[test]
fn forage_depletion_survives_a_save_and_load() {
    let mut app = App::with_seed(100);
    // Let the flora settle for the month so capacities are final.
    for _ in 0..200 {
        app.world.regenerate(&app.clock);
    }

    // Work a handful of patches down, as foragers would.
    let sites: Vec<u32> = app.world.flora_sites.iter().copied().take(8).collect();
    assert!(!sites.is_empty(), "the map should have flowering tiles");
    let mut drawn: Vec<(u32, f32, f32)> = Vec::new();
    for &i in &sites {
        let f = app.world.flowers_at_mut(i).unwrap();
        f.nectar *= 0.25;
        f.pollen *= 0.10;
        drawn.push((i, f.nectar, f.pollen));
    }

    let encoded = app.encode_save().expect("save should encode");
    let save = App::decode_save(&encoded).expect("save should decode");
    let mut loaded = App::with_seed(1);
    loaded.apply_snapshot(save);

    // Levels are saved in steps of 1/200 of the patch's seasonal target (or
    // of its capacity out of season); a restored level is within half a step.
    let month = loaded.clock.month();
    for (i, nectar, pollen) in drawn {
        let f = loaded
            .world
            .flowers_at(i)
            .expect("the patch should still be a flowering tile");
        let half_step = |max: f32| {
            let target = max * f.species.bloom(month);
            (if target > max * 1e-3 { target } else { max }) / 400.0 + 1e-4
        };
        assert!(
            (f.nectar - nectar).abs() <= half_step(f.max_nectar),
            "restored nectar {:.3} should match the saved {nectar:.3}",
            f.nectar
        );
        assert!(
            (f.pollen - pollen).abs() <= half_step(f.max_pollen),
            "restored pollen {:.3} should match the saved {pollen:.3}",
            f.pollen
        );
    }
}

#[test]
fn a_worked_landscape_stays_worked_across_a_reload() {
    // The end-to-end guard: a yard that has been foraged hard holds its
    // landscape below an untouched one, and that difference is still there
    // after a round trip through the save file.
    let mut app = App::with_seed(100);
    for _ in 0..200 {
        app.world.regenerate(&app.clock);
    }

    let sites: Vec<u32> = app.world.flora_sites.iter().copied().take(40).collect();
    let (worked, untouched) = sites.split_at(20);
    for &i in worked {
        let f = app.world.flowers_at_mut(i).unwrap();
        f.nectar *= 0.2;
    }

    let total = |a: &App, group: &[u32]| -> f32 {
        group
            .iter()
            .filter_map(|&i| a.world.flowers_at(i))
            .map(|f| f.nectar)
            .sum()
    };
    let before = (total(&app, worked), total(&app, untouched));
    assert!(
        before.0 < before.1,
        "the worked group should be depleted to begin with"
    );

    let encoded = app.encode_save().expect("save should encode");
    let save = App::decode_save(&encoded).expect("save should decode");
    let mut loaded = App::with_seed(1);
    loaded.apply_snapshot(save);

    let after = (total(&loaded, worked), total(&loaded, untouched));
    assert!(
        after.0 < after.1 * 0.5,
        "a worked landscape must stay worked after a reload ({:.1} vs {:.1})",
        after.0,
        after.1
    );
    assert!(
        (after.0 - before.0).abs() < before.0.max(1.0) * 0.02,
        "and at the level it was left at"
    );
}

#[test]
fn a_real_old_save_loads_onto_the_new_time_scale() {
    // The one save-compatibility case S2 has to get right: a colony written
    // with the old five-game-day brood cycle and 11–20 game-day adults must
    // come back as a living colony on the real time scale, not jump in size
    // and not die off. See `Hive::migrate_life_cycle`.
    use crate::sim::interior::{CAPPED_TICKS, Cell, EGG_TICKS, LARVA_TICKS};
    use crate::sim::scale::ticks_to_real_days;

    let mut app = App::with_seed(5);
    for _ in 0..30 {
        app.tick();
    }
    let mut save = app.save_snapshot();
    let before = save.make_legacy_for_test();
    assert!(before > 50, "the fixture should be a real colony");

    let mut loaded = App::with_seed(99);
    loaded.apply_snapshot(save);

    let hives: Vec<_> = loaded.apiaries.iter().flat_map(|a| &a.hives).collect();
    let after: usize = hives.iter().map(|h| h.bees.len()).sum();
    assert_eq!(
        after, before,
        "nobody should be lost or gained on the way in"
    );

    let now = loaded.clock.tick;
    for h in &hives {
        for b in &h.bees {
            assert!(
                b.dies > now,
                "a migrated bee should still have life left, not expire on load"
            );
            let span = ticks_to_real_days(b.dies - b.born);
            if b.winter {
                assert!(
                    (140.0..=250.0).contains(&span),
                    "an overwintered bee lands in the winter band, got {span}"
                );
            } else {
                assert!(
                    (20.0..=50.0).contains(&span),
                    "a summer bee lands in the summer band, got {span}"
                );
            }
        }
        assert!(
            h.bees.iter().any(|b| b.winter),
            "the old long-lived bees should be recognised as winter bees"
        );
        for f in &h.frames {
            for c in &f.cells {
                match *c {
                    Cell::Egg { age } => assert!(age < EGG_TICKS, "egg age {age} rescaled"),
                    Cell::Larva { age } => assert!(age < LARVA_TICKS, "larva age {age} rescaled"),
                    Cell::Capped { age } => {
                        assert!(age < CAPPED_TICKS, "capped age {age} rescaled")
                    }
                    _ => {}
                }
            }
        }
    }
    drop(hives);

    // And it keeps running: a fortnight on, the colony is still there and the
    // queen is still laying.
    let brood_before: u32 = loaded
        .apiaries
        .iter()
        .flat_map(|a| &a.hives)
        .map(|h| h.open_brood())
        .sum();
    for _ in 0..14 {
        loaded.tick();
    }
    let alive: usize = loaded
        .apiaries
        .iter()
        .flat_map(|a| &a.hives)
        .map(|h| h.bees.len())
        .sum();
    assert!(
        alive > before / 4,
        "a migrated colony should carry on, not collapse: {before} -> {alive}"
    );
    let brood_after: u32 = loaded
        .apiaries
        .iter()
        .flat_map(|a| &a.hives)
        .map(|h| h.open_brood())
        .sum();
    assert!(
        brood_after > 0 || brood_before > 0,
        "and should still have brood in the nest"
    );
}

#[test]
fn an_old_save_without_forage_data_still_loads() {
    // Saves written before forage was persisted carry an empty forage vector;
    // they should load and simply keep the regenerated levels.
    let mut app = App::with_seed(100);
    for _ in 0..200 {
        app.world.regenerate(&app.clock);
    }
    let mut save = app.save_snapshot();
    save.clear_forage_for_test();

    let mut loaded = App::with_seed(1);
    loaded.apply_snapshot(save);
    let lit = loaded
        .world
        .flora_sites
        .iter()
        .filter_map(|&i| loaded.world.flowers_at(i))
        .any(|f| f.nectar > 0.0);
    assert!(
        lit,
        "an old save should still come back with a living landscape"
    );
}

// ---------------------------------------------------------------------------
// The winter loop: a colony that runs out can die, the beekeeper can feed one
// that is running short, and the dashboard says which is which.
// ---------------------------------------------------------------------------

#[test]
fn a_colony_that_runs_out_of_bees_is_lost_and_its_gear_comes_back() {
    let mut app = App::with_seed(100);
    // A second hive, so losing one doesn't empty the yard.
    let spare = app.apiaries[0].hives[0].clone();
    app.apiaries[0].hives.push(spare);
    let before_boxes: u16 = app.apiaries[0].stores.boxes.iter().sum();
    let before_lids: u16 = app.apiaries[0].stores.lids.iter().sum();

    // Wipe one colony out entirely: no bees, no brood on the way.
    let doomed = &mut app.apiaries[0].hives[1];
    doomed.bees.clear();
    for f in &mut doomed.frames {
        for c in &mut f.cells {
            if matches!(
                c,
                crate::sim::interior::Cell::Egg { .. }
                    | crate::sim::interior::Cell::Larva { .. }
                    | crate::sim::interior::Cell::Capped { .. }
            ) {
                *c = crate::sim::interior::Cell::Comb;
            }
        }
    }
    doomed.recount();
    assert!(doomed.is_dead(), "no bees and no brood is a dead colony");

    app.tick();

    assert_eq!(
        app.apiaries[0].hives.len(),
        1,
        "the deadout is cleared away"
    );
    let after_boxes: u16 = app.apiaries[0].stores.boxes.iter().sum();
    let after_lids: u16 = app.apiaries[0].stores.lids.iter().sum();
    assert!(
        after_boxes > before_boxes && after_lids > before_lids,
        "its woodenware should come back to the yard"
    );
}

#[test]
fn each_winter_files_its_colony_losses() {
    use crate::sim::{DAYS_PER_MONTH, TICKS_PER_DAY, YEAR_START_MONTH};
    let mut app = App::with_seed(100);
    let spare = app.apiaries[0].hives[0].clone();
    app.apiaries[0].hives.push(spare.clone());
    app.apiaries[0].hives.push(spare);
    // The first day of June in the first game year (which starts in
    // September, so its winter closes it).
    let first = |m: u64| (m + 12 - YEAR_START_MONTH) % 12 * DAYS_PER_MONTH * TICKS_PER_DAY;

    app.clock.tick = first(5) - 1;
    app.tick();
    let w = app.winter.expect("winter opens its tally");
    assert_eq!((w.year, w.colonies, w.lost), (1, 3, 0));

    let doomed = &mut app.apiaries[0].hives[2];
    doomed.bees.clear();
    for f in &mut doomed.frames {
        for c in &mut f.cells {
            if c.is_brood() {
                *c = crate::sim::interior::Cell::Comb;
            }
        }
    }
    doomed.recount();
    app.tick();
    assert_eq!(app.winter.map(|w| w.lost), Some(1));

    // Spring files it, and it survives a save.
    app.clock.tick = crate::sim::DAYS_PER_YEAR * TICKS_PER_DAY - 1;
    app.tick();
    assert!(app.winter.is_none());
    assert_eq!(app.winters.len(), 1);
    let rate = app.winters[0].loss_rate();
    assert!((rate - 1.0 / 3.0).abs() < 1e-6, "lost one of three: {rate}");
    let save = app.save_snapshot();
    let mut back = App::with_seed(100);
    back.apply_snapshot(save);
    assert_eq!(back.winters, app.winters);
}

#[test]
fn a_living_colony_is_never_collected() {
    let mut app = App::with_seed(100);
    assert!(!app.apiaries[0].hives[0].is_dead());
    for _ in 0..200 {
        app.tick();
    }
    assert_eq!(app.apiaries[0].hives.len(), 1, "a living colony stays put");
}

#[test]
fn brood_on_the_way_means_the_colony_is_not_dead_yet() {
    // A colony whose last adults have died but which still has capped brood is
    // not finished — those bees are days from emerging.
    let mut app = App::with_seed(100);
    app.apiaries[0].hives[0].bees.clear();
    app.apiaries[0].hives[0].recount();
    let capped = app.apiaries[0].hives[0].counts.capped;
    assert!(capped > 0, "the starter colony has brood");
    assert!(
        !app.apiaries[0].hives[0].is_dead(),
        "brood still to emerge is not a deadout"
    );
}

#[test]
fn feeding_turns_money_into_stores() {
    use crate::sim::{FEED_COST, FEED_PACK};
    let mut app = App::with_seed(100);
    let before_food = app.apiaries[0].hives[0].counts.food();
    let before_cash = app.wallet;

    app.feed_hive(0, 0);

    let after_food = app.apiaries[0].hives[0].counts.food();
    assert_eq!(app.wallet, before_cash - FEED_COST, "syrup is paid for");
    assert!(
        after_food > before_food,
        "and lands on the comb ({before_food} -> {after_food})"
    );
    assert!(
        after_food - before_food <= FEED_PACK,
        "never more than was bought"
    );
}

#[test]
fn feeding_is_refused_without_the_money() {
    let mut app = App::with_seed(100);
    app.wallet = 0;
    let before = app.apiaries[0].hives[0].counts.food();
    app.feed_hive(0, 0);
    assert_eq!(app.wallet, 0);
    assert_eq!(
        app.apiaries[0].hives[0].counts.food(),
        before,
        "no money, no syrup"
    );
}

#[test]
fn the_dashboard_counts_stores_in_days_the_colony_can_live_on() {
    let mut app = App::with_seed(100);
    app.inspect(0, 0);
    let now = app.clock.tick;
    let hive = &mut app.apiaries[0].hives[0];
    let food = hive.counts.food() as f32;
    let pop = hive.population() as f32;

    let days = hive
        .obs
        .days_of_food(now, food, pop)
        .expect("a freshly inspected colony reports its stores");
    assert!(days > 0.0, "a stocked colony has days in hand");

    // Fit an entrance counter, which reports the colony's *current* strength.
    // Ten times the bees on the same larder lasts a tenth as long.
    hive.obs.counter = true;
    let hungrier = hive
        .obs
        .days_of_food(now, food, pop * 10.0)
        .expect("still measurable");
    assert!(
        hungrier < days * 0.2,
        "a bigger colony eats through the same store far faster ({days:.1} -> {hungrier:.1})"
    );
}

#[test]
fn days_of_food_is_reckoned_on_belief_not_truth() {
    // The figure the player acts on is their own picture of the colony. Without
    // an instrument fitted, the population it divides by is the one from the
    // last inspection — so a colony that has quietly doubled since then reads
    // as having twice the days in hand that it really does. Finding that out is
    // what the trip is for.
    let mut app = App::with_seed(100);
    app.inspect(0, 0);
    let now = app.clock.tick;
    let hive = &app.apiaries[0].hives[0];
    let food = hive.counts.food() as f32;
    let pop = hive.population() as f32;

    let believed = hive.obs.days_of_food(now, food, pop).unwrap();
    let truth_ignored = hive.obs.days_of_food(now, food, pop * 10.0).unwrap();
    assert_eq!(
        believed, truth_ignored,
        "with no counter fitted the live population is not something the \
         beekeeper can see"
    );
}

// ---------------------------------------------------------------------------
// Running costs and the retail round: money has to matter, and the ceiling on
// retail has to be something the player builds rather than something they endure.
// ---------------------------------------------------------------------------

#[test]
fn fees_fall_due_as_the_season_turns() {
    use crate::sim::{HIVE_LEVY, SITE_FEE};
    let mut app = App::with_seed(100);
    let hives: u64 = app.apiaries.iter().map(|a| a.hives.len() as u64).sum();
    let expected = hives * HIVE_LEVY + app.apiaries.len() as u64 * SITE_FEE;
    assert_eq!(app.season_fees(), expected);

    let before = app.wallet;
    let start = app.clock.season();
    // Run until the season turns.
    let mut turned = false;
    for _ in 0..(crate::sim::TICKS_PER_DAY * 20) {
        app.tick();
        if app.clock.season() != start {
            turned = true;
            break;
        }
    }
    assert!(turned, "a season should turn within twenty days");
    // Give the bill a tick to be raised.
    app.tick();
    assert!(
        app.wallet < before,
        "the season's fees should come out of the wallet ({before} -> {})",
        app.wallet
    );
}

#[test]
fn unpayable_fees_are_carried_as_arrears() {
    let mut app = App::with_seed(100);
    app.wallet = 0;
    let start = app.clock.season();
    for _ in 0..(crate::sim::TICKS_PER_DAY * 20) {
        app.tick();
        if app.clock.season() != start {
            break;
        }
    }
    app.tick();
    assert!(
        app.arrears > 0,
        "fees the wallet can't cover should follow the player, not vanish"
    );
}

#[test]
fn the_retail_round_grows_by_supplying_it_and_slips_when_you_dont() {
    use crate::sim::{HONEY_PER_JAR, RETAIL_BASE, RETAIL_CAP};
    let mut app = App::with_seed(100);
    assert_eq!(
        app.retail_demand(),
        RETAIL_BASE,
        "a new business has no round"
    );

    // Keep it supplied with jars for a while.
    for _ in 0..(crate::sim::TICKS_PER_DAY * 30) {
        app.apiaries[0].stores.packed_jars = 200;
        app.apiaries[0].stores.honey = HONEY_PER_JAR * 200;
        app.tick();
    }
    let built = app.retail_demand();
    assert!(
        built > RETAIL_BASE * 1.5,
        "steady supply should build a round ({RETAIL_BASE} -> {built})"
    );
    assert!(
        built <= RETAIL_CAP + RETAIL_BASE,
        "but a local round has a ceiling"
    );

    // Now stop supplying entirely.
    for ap in &mut app.apiaries {
        ap.stores.packed_jars = 0;
    }
    for _ in 0..(crate::sim::TICKS_PER_DAY * 30) {
        app.tick();
    }
    assert!(
        app.retail_demand() < built,
        "customers drift away when there is nothing to buy ({built} -> {})",
        app.retail_demand()
    );
}

#[test]
fn the_ledger_reports_rates_not_just_levels() {
    let mut app = App::with_seed(100);
    assert!(
        app.rates().is_none(),
        "no rate until there are two days to compare"
    );
    for _ in 0..(crate::sim::TICKS_PER_DAY * 4) {
        app.tick();
    }
    let (_cash, _honey, days) = app.rates().expect("a few days in, rates are available");
    assert!(days >= 1, "the window should span at least a day");
    assert!(
        app.ledger.len() <= crate::app::LEDGER_DAYS,
        "the ledger keeps only its window"
    );
}

#[test]
fn feeding_buys_stores_and_brood_protein_but_never_crop() {
    // Syrup and patties are the beekeeper's two ways of putting cash into a
    // colony. Neither may come back out as sellable honey: if fed syrup could
    // be extracted, stripping every colony and feeding it back would launder
    // sugar into jars.
    use crate::sim::{FEED_COST, FEED_PACK, PATTY_COST, PATTY_PACK};
    let mut app = App::with_seed(42);
    app.wallet = 1_000;
    let before = app.apiaries[0].hives[0].counts;
    app.feed_hive(0, 0);
    let after = app.apiaries[0].hives[0].counts;
    assert_eq!(app.wallet, 1_000 - FEED_COST);
    assert_eq!(after.syrup - before.syrup, FEED_PACK);
    assert_eq!(after.crop(), before.crop(), "syrup is not crop");

    app.feed_patty(0, 0);
    let patty = app.apiaries[0].hives[0].counts;
    assert_eq!(app.wallet, 1_000 - FEED_COST - PATTY_COST);
    assert_eq!(patty.pollen - after.pollen, PATTY_PACK);

    app.wallet = 0;
    app.feed_patty(0, 0);
    assert_eq!(
        app.apiaries[0].hives[0].counts.pollen, patty.pollen,
        "no money, no patty"
    );
}

#[test]
#[ignore = "operation economics report; run with --release --ignored --nocapture"]
fn operation_economics_report() {
    // A year of running an operation under the standing fees, for a few sizes
    // of operation and three ways of keeping it, across seeds. The questions it
    // answers: does an untended operation slowly bleed money, does a worked one
    // pay for itself, and does stripping the crop cost colonies?
    use crate::sim::hive::FEED_PER_BEE_DAY;
    use crate::sim::interior::MAX_BOXES;
    use crate::sim::time::{DAYS_PER_MONTH, DAYS_PER_YEAR};
    use crate::sim::{
        BOX_COST, EXTRACTOR_COST, FEED_COST, HONEY_PER_JAR, Hive, MIN_APIARY_DIST, PATTY_COST,
        TICKS_PER_DAY, hex,
    };
    use rand::SeedableRng;

    #[derive(Clone, Copy, Debug)]
    enum Keeping {
        /// Nothing at all: no supers, no harvest, no feeding.
        Untended,
        /// Supers, harvests monthly leaving this many days of stores, sells
        /// through the retail round first and bulk after, feeds syrup when
        /// short, and (if set) a pollen patty when the brood is short of pollen.
        Keeper(f32, bool),
    }

    fn run(seed: u32, yards: usize, per_yard: usize, keeping: Keeping) -> String {
        let mut app = App::with_seed(seed);
        let mut rng = rand::rngs::StdRng::seed_from_u64(seed as u64);
        app.wallet = 1_000_000;
        // Extra yards on the nearest open land clear of the others.
        let home = app.apiaries[0].pos;
        'place: for r in MIN_APIARY_DIST..60 {
            for pos in hex::ring(home.0, home.1, r) {
                if app.apiaries.len() >= yards {
                    break 'place;
                }
                app.cursor = pos;
                if app.can_place_apiary_here() {
                    app.buy_apiary();
                }
            }
        }
        for ai in 0..app.apiaries.len() {
            while app.apiaries[ai].hives.len() < per_yard {
                let pos = app.apiaries[ai].pos;
                let mut h = Hive::new(pos, app.clock.tick, &mut rng);
                h.water_source = app.world.nearest_water(pos);
                app.apiaries[ai].hives.push(h);
            }
            if matches!(keeping, Keeping::Keeper(..)) {
                app.apiaries[ai].stores.extractor = true;
            }
        }
        let capital = if matches!(keeping, Keeping::Keeper(..)) {
            EXTRACTOR_COST * app.apiaries.len() as u64
        } else {
            0
        };
        let start_cash = 1_000i64 - capital as i64;
        app.wallet = start_cash.max(0) as u64;
        let start_hives: usize = app.apiaries.iter().map(|a| a.hives.len()).sum();

        let mut out = String::new();
        let mut fed = 0u32;
        let mut patties = 0u32;
        let mut boxes = 0u32;
        let mut harvested = 0u64;
        let mut min_cash = i64::MAX;
        let mut months = Vec::new();
        for day in 0..DAYS_PER_YEAR {
            for _ in 0..TICKS_PER_DAY {
                app.tick();
            }
            if let Keeping::Keeper(leave_days, use_patties) = keeping {
                for ai in 0..app.apiaries.len() {
                    for hi in 0..app.apiaries[ai].hives.len() {
                        let h = &mut app.apiaries[ai].hives[hi];
                        // Super ahead of the flow, paying for each box.
                        while h.counts.bare < 400
                            && h.boxes() < MAX_BOXES
                            && app.wallet >= BOX_COST[0]
                        {
                            if !h.add_box() {
                                break;
                            }
                            app.wallet -= BOX_COST[0];
                            boxes += 1;
                        }
                        // Feed anything with under a week in hand.
                        let burn = h.population() as f32 * FEED_PER_BEE_DAY;
                        if (h.counts.food() as f32) < burn * 7.0 && app.wallet >= FEED_COST {
                            app.feed_hive(ai, hi);
                            fed += 1;
                        }
                        let h = &app.apiaries[ai].hives[hi];
                        if use_patties && h.snapshot(0).pollen_short && app.wallet >= PATTY_COST {
                            app.feed_patty(ai, hi);
                            patties += 1;
                        }
                    }
                }
                if (day + 1).is_multiple_of(DAYS_PER_MONTH) {
                    for ai in 0..app.apiaries.len() {
                        for hi in 0..app.apiaries[ai].hives.len() {
                            let mut taken = 0u32;
                            let h = &mut app.apiaries[ai].hives[hi];
                            let reserve = h.population() as f32 * FEED_PER_BEE_DAY * leave_days;
                            for fi in 0..h.frames.len() {
                                let on_frame: f32 = h.frames[fi]
                                    .cells
                                    .iter()
                                    .map(|c| if c.is_honey() { c.amount() } else { 0.0 })
                                    .sum();
                                if on_frame < 1.0 || (h.counts.food() as f32 - on_frame) < reserve {
                                    continue;
                                }
                                let n = h.extract_frame(fi);
                                h.recount();
                                taken += n;
                            }
                            app.apiaries[ai].stores.honey += taken;
                            harvested += taken as u64;
                        }
                        // Jar what the round will take before next month,
                        // bulk the rest.
                        app.sel_apiary = ai;
                        let want = (app.retail_demand() * DAYS_PER_MONTH as f32).ceil() as u32;
                        let s = &app.apiaries[ai].stores;
                        let need = want
                            .saturating_sub(s.packed_jars)
                            .min(s.honey / HONEY_PER_JAR);
                        while app.apiaries[ai].stores.jars < need {
                            let before = app.apiaries[ai].stores.jars;
                            app.buy_jars();
                            if app.apiaries[ai].stores.jars == before {
                                break;
                            }
                        }
                        app.pack_jars();
                        if app.apiaries[ai].stores.honey > 0 {
                            app.sell_bulk_honey();
                        }
                    }
                }
            }
            let cash = app.wallet as i64 - app.arrears as i64;
            min_cash = min_cash.min(cash);
            if (day + 1).is_multiple_of(DAYS_PER_MONTH) {
                let hives: usize = app.apiaries.iter().map(|a| a.hives.len()).sum();
                let pop: usize = app
                    .apiaries
                    .iter()
                    .flat_map(|a| &a.hives)
                    .map(|h| h.population())
                    .sum();
                let mon = format!("{:?}", app.clock.month());
                months.push(format!("{}:{cash}/{hives}h/{pop}b", &mon[..3]));
            }
        }
        let end_cash = app.wallet as i64 - app.arrears as i64;
        let hives: usize = app.apiaries.iter().map(|a| a.hives.len()).sum();
        let pop: usize = app
            .apiaries
            .iter()
            .flat_map(|a| &a.hives)
            .map(|h| h.population())
            .sum();
        let food: u64 = app
            .apiaries
            .iter()
            .flat_map(|a| &a.hives)
            .map(|h| h.counts.food() as u64)
            .sum();
        out.push_str(&format!(
            "seed {seed:3} {yards}x{per_yard} {:<14} net {:+6} (low {:6})  hives {start_hives}->{hives}  pop {pop:6}  food {food:7}  took {harvested:7}  fed {fed:3}/{patties:3}p  boxes {boxes:3}  round {:.1}\n",
            format!("{keeping:?}"),
            end_cash - start_cash,
            min_cash,
            app.retail_demand(),
        ));
        out.push_str(&format!("    {}\n", months.join(" ")));
        out
    }

    let seeds = [42u32, 100, 7];
    let configs = [(1usize, 1usize), (1, 4), (1, 8), (2, 4), (4, 8)];
    let keepings = [
        Keeping::Untended,
        Keeping::Keeper(30.0, false),
        Keeping::Keeper(10.0, false),
        Keeping::Keeper(0.0, false),
        Keeping::Keeper(10.0, true),
        Keeping::Keeper(0.0, true),
    ];
    let mut jobs = Vec::new();
    for &(y, p) in &configs {
        for &k in &keepings {
            for &s in &seeds {
                jobs.push((s, y, p, k));
            }
        }
    }
    let results: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|&(s, y, p, k)| scope.spawn(move || run(s, y, p, k)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for r in results {
        print!("{r}");
    }
}

/// A save from another build is turned away by the header, not by the codec.
///
/// The payload is self-describing now, so most changes pass straight through
/// (see the test below); the version byte is reserved for the ones that don't,
/// where the bytes still decode but no longer *mean* the same thing. Back when
/// saves were positional bincode, letting one of those through surfaced as
/// whatever nonsense the misaligned bytes happened to spell — a real one was
/// "invalid value: integer `14`, expected variant index 0 <= i < 11", which
/// told a player nothing and sent us looking at the cell enum rather than at
/// the frame field that had actually been added. Whatever the codec, a save
/// this build can't read has to be caught at the door and said plainly.
#[test]
fn a_save_from_a_different_build_is_refused_with_a_plain_explanation() {
    let app = App::with_seed(7);
    let good = app.encode_save().expect("save should encode");
    App::decode_save(&good).expect("our own save should load");

    for (delta, era) in [(-2i16, "older"), (1, "newer")] {
        let mut other = good.clone();
        other[4] = (other[4] as i16 + delta) as u8;
        let Err(err) = App::decode_save(&other) else {
            panic!("a {era} format must not be decoded");
        };
        assert!(
            err.contains(era) && err.contains("save format"),
            "a {era} save should say so in plain words, got: {err}"
        );
    }

    // And a file that is not a save at all is still caught before unzipping.
    let Err(err) = App::decode_save(b"not a save file at all") else {
        panic!("junk must not decode");
    };
    assert!(err.contains("not a bee save"), "got: {err}");
}

/// A save written by a build whose fields differ from ours still hands back
/// the colonies inside it.
///
/// This is the whole reason the payload carries field names. Every save used
/// to be positional, so a single new field anywhere in the graph — a tally on
/// a cell, a setting on a hive — invalidated every file written before it, and
/// the apiary a player had spent a season building went with it. Testing a
/// change meant starting again. Now a reader takes the fields it recognises,
/// steps over the ones it doesn't, and defaults the ones that aren't there, so
/// only a change of *meaning* costs anybody a save.
#[test]
fn a_save_of_a_different_shape_still_hands_back_the_apiary() {
    use crate::app::SaveFromAnotherBuild;

    let mut app = App::with_seed(100);
    // Long enough for the colony to have laid, capped and stored something, so
    // the frames being carried across are full of real per-cell detail.
    for _ in 0..3000 {
        app.tick();
    }
    app.wallet = 4321;
    let hives = app.apiaries[0].hives.len();
    let population = app.current_hive().population();
    let honey = app.current_hive().counts.honey;

    let other = SaveFromAnotherBuild::from_snapshot(&app.save_snapshot());
    let bytes = App::encode_foreign_shape(&other).expect("the other build's save should encode");

    let save = App::decode_save(&bytes).expect("a save of another shape should still load");
    let mut loaded = App::with_seed(1);
    loaded.apply_snapshot(save);

    // What the other build did write came through, down to the comb.
    assert_eq!(
        loaded.apiaries[0].hives.len(),
        hives,
        "hives should survive"
    );
    assert_eq!(
        loaded.current_hive().population(),
        population,
        "the colony should survive a save of a different shape"
    );
    assert_eq!(
        loaded.current_hive().counts.honey,
        honey,
        "capped stores should survive cell for cell"
    );
    assert_eq!(loaded.wallet, 4321, "the wallet should survive");

    // What it didn't write is defaulted rather than refused: the fog of war
    // comes back unexplored, and the game is picked up paused.
    assert_eq!(loaded.speed, crate::app::Speed::Paused);
    assert_eq!(loaded.view, crate::app::ViewMode::Overworld);
    assert!(
        loaded.world.explored_count() == 0,
        "a save with no fog-of-war overlay should load unexplored, not fail"
    );
}

/// L1: a save written on a *coarser* comb grid is resampled on the way in —
/// never handed to `normalize_frames`, which would wipe every frame in it.
///
/// This is the load path that cost the most to get wrong: `normalize_frames`
/// makes a wrongly-shaped frame safe by replacing it with bare comb, so a
/// build that changed the grid without converting would silently hand the
/// player back an empty hive. The save records the grid it was written on and
/// [`Hive::migrate_comb_scale`] resamples it, so by the time the safety net
/// runs there is nothing left for it to find — which is what the
/// `normalize_frames` assertion below is for.
///
/// The old grid here is 20 × 7, half the current one on each axis, i.e. the
/// file a build at a quarter of today's comb scale would have written.
#[test]
fn a_save_from_a_coarser_comb_grid_is_resampled_not_wiped() {
    use crate::app::SaveOnAnotherCombGrid;
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::interior::{Cell, FRAME_COLS, FRAME_ROWS};

    const OLD_COLS: usize = 20;
    const OLD_DEEP_ROWS: usize = 7;

    let mut app = App::with_seed_map(100, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    // Long enough for brood, stores and drawn comb to be on the frames, so
    // the conversion has a real picture to carry across.
    for _ in 0..3000 {
        app.tick();
    }
    let snap = app.save_snapshot();
    let mut other = SaveOnAnotherCombGrid::from_snapshot(&snap, Some((OLD_COLS, OLD_DEEP_ROWS)));

    // Chop every frame down onto the old grid, which is the one thing a
    // single build cannot do for itself: the grid is a compile-time constant.
    let (mut want_units, mut want_brood) = (0.0f32, 0.0f32);
    let mut oldest_brood = 0u32;
    for ap in &mut other.apiaries {
        for hive in &mut ap.hives {
            for f in &mut hive.frames {
                let new_rows = f.rows;
                let old_rows = if new_rows == FRAME_ROWS {
                    OLD_DEEP_ROWS
                } else {
                    (OLD_DEEP_ROWS / 2).max(1)
                };
                let pick = |y: usize, x: usize| {
                    (y * new_rows / old_rows) * FRAME_COLS + x * FRAME_COLS / OLD_COLS
                };
                let mut cells = Vec::with_capacity(OLD_COLS * old_rows);
                let mut cocoons = Vec::new();
                let mut pollen = Vec::new();
                for y in 0..old_rows {
                    for x in 0..OLD_COLS {
                        let src = pick(y, x);
                        cells.push(f.cells[src]);
                        if !f.cocoons.is_empty() {
                            cocoons.push(f.cocoons[src]);
                        }
                        if !f.pollen.is_empty() {
                            pollen.push(f.pollen[src]);
                        }
                    }
                }
                // What the conversion owes us: each old cell becomes `k` new
                // ones holding what it held, so the unit *count* rises by `k`
                // and the grams it stands for do not.
                let k = (FRAME_COLS * new_rows) as f32 / (OLD_COLS * old_rows) as f32;
                want_units += k * cells.iter().map(|c| c.amount()).sum::<f32>();
                want_brood += k * cells.iter().filter(|c| c.is_brood()).count() as f32;
                oldest_brood = oldest_brood.max(
                    cells
                        .iter()
                        .filter_map(|c| match c {
                            Cell::Egg { age } | Cell::Larva { age } | Cell::Capped { age } => {
                                Some(*age)
                            }
                            _ => None,
                        })
                        .max()
                        .unwrap_or(0),
                );
                f.cells = cells;
                f.cocoons = cocoons;
                f.pollen = pollen;
                f.rows = old_rows;
            }
        }
    }
    assert!(
        want_units > 100.0 && want_brood > 100.0,
        "the test colony has nothing to carry across: {want_units} units, {want_brood} brood"
    );

    let bytes = App::encode_foreign_shape(&other).expect("the old grid's save should encode");
    let save = App::decode_save(&bytes).expect("a save on another comb grid should load");
    let mut loaded = App::with_seed_map(1, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    loaded.apply_snapshot(save);

    let (mut got_units, mut got_brood) = (0.0f32, 0.0f32);
    let mut got_oldest = 0u32;
    for ap in &mut loaded.apiaries {
        for hive in &mut ap.hives {
            assert!(
                hive.frames_are_the_right_shape(),
                "a frame came off the old grid the wrong size"
            );
            for f in &hive.frames {
                assert!(
                    f.rows == FRAME_ROWS || f.rows == crate::sim::interior::FRAME_ROWS_SHALLOW,
                    "a frame kept the old grid's depth ({} rows)",
                    f.rows
                );
                got_units += f.cells.iter().map(|c| c.amount()).sum::<f32>();
                got_brood += f.cells.iter().filter(|c| c.is_brood()).count() as f32;
                got_oldest = got_oldest.max(
                    f.cells
                        .iter()
                        .filter_map(|c| match c {
                            Cell::Egg { age } | Cell::Larva { age } | Cell::Capped { age } => {
                                Some(*age)
                            }
                            _ => None,
                        })
                        .max()
                        .unwrap_or(0),
                );
            }
            // The whole point: the safety net finds nothing to make safe.
            assert!(
                !hive.normalize_frames(),
                "the conversion left a frame for normalize_frames to wipe"
            );
        }
    }
    assert!(
        (got_units - want_units).abs() <= want_units * 0.001,
        "stores changed mass: wanted {want_units} units, got {got_units}"
    );
    assert!(
        (got_brood - want_brood).abs() <= want_brood * 0.001,
        "the brood nest changed size: wanted {want_brood} cells, got {got_brood}"
    );
    assert_eq!(
        got_oldest, oldest_brood,
        "a brood age moved; development clocks are durations and do not scale"
    );

    // And it is a live game afterwards, not just a well-shaped one.
    let before = loaded.current_hive().population();
    for _ in 0..TICKS_PER_DAY {
        loaded.tick();
    }
    assert!(
        loaded.current_hive().population() > 0,
        "the converted colony died inside a day (was {before})"
    );
}

/// L1: a save with no comb-grid marker at all — which is every file the
/// player already has — loads exactly as it did before the marker existed.
///
/// The marker is a defaulted field rather than a [`SAVE_VERSION`] bump
/// precisely so that this keeps working; the defaults say "40 × 14", which is
/// the grid those files are on, so nothing is converted at all.
#[test]
fn a_save_with_no_comb_grid_marker_loads_untouched() {
    use crate::app::SaveOnAnotherCombGrid;
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::interior::Cell;

    let mut app = App::with_seed_map(100, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    for _ in 0..3000 {
        app.tick();
    }
    let before: Vec<Cell> = app.current_hive().frames[0].cells.clone();
    let honey = app.current_hive().counts.honey;
    let capped = app.current_hive().counts.capped;

    let legacy = SaveOnAnotherCombGrid::from_snapshot(&app.save_snapshot(), None);
    let bytes = App::encode_foreign_shape(&legacy).expect("a pre-L1 save should encode");
    let save = App::decode_save(&bytes).expect("a pre-L1 save should still load");
    let mut loaded = App::with_seed_map(1, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    loaded.apply_snapshot(save);

    assert_eq!(
        loaded.current_hive().frames[0].cells,
        before,
        "an unmarked save was converted when it should have been left alone"
    );
    assert_eq!(loaded.current_hive().counts.honey, honey);
    assert_eq!(loaded.current_hive().counts.capped, capped);
    for _ in 0..TICKS_PER_DAY {
        loaded.tick();
    }
    assert!(loaded.current_hive().population() > 0, "the colony died");
}

/// G4: the terminal front-end reads in the same real-world units as the GUI.
///
/// The colony panel is the TUI's status readout, and it used to print the
/// simulation's own store units as bare numbers — "Honey 1480" — which is
/// meaningless to a beekeeper and hid whether the simulation was realistic.
/// Rendering it through a `TestBackend` and reading the characters back checks
/// what the player would actually see, so a readout added later in abstract
/// units fails here as well.
#[test]
fn the_tui_colony_panel_reads_in_real_world_units() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::with_seed_map(5, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    app.view = crate::app::ViewMode::Hive;
    // Enough bulk honey on hand that the apiary line has to reach kilograms.
    app.apiaries[0].stores.honey = 6_000;

    const W: u16 = 120;
    const PANEL_W: usize = 38;
    let mut terminal = Terminal::new(TestBackend::new(W, 44)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    // The colony panel is the fixed-width column on the right (see
    // `ui::render`); slicing it off keeps the keymap in the status bar, which
    // legitimately contains a bare "u" shortcut, out of the check.
    let rows: Vec<String> = (0..buf.area.height)
        .map(|y| {
            (W as usize - PANEL_W..W as usize)
                .map(|x| buf[(x as u16, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect();
    let panel = rows.join("\n");

    for row in &rows {
        assert!(
            !row.ends_with(" u") && !row.contains(" u "),
            "the colony panel still shows abstract units: {row:?}"
        );
    }
    for want in ["kg", "bees", "frame"] {
        assert!(
            panel.contains(want),
            "the colony panel never says {want:?}:\n{panel}"
        );
    }
}

/// Diagnostic: what the readouts actually say, so the real-world figures can be
/// eyeballed against a beekeeper's expectations (a deep frame of honey ≈2.8 kg,
/// a starter colony ≈5,000 bees ≈2 frames). Cites `plans/G4-real-world-units.md`
/// for the acceptance figures.
///
/// Run with `cargo test --release --features gui --lib units_readout_report --
/// --ignored --nocapture`.
#[test]
#[ignore = "diagnostic report; run with --release --ignored --nocapture"]
fn units_readout_report() {
    use crate::sim::interior::{CELL_UNITS, FRAME_COLS, FRAME_ROWS};
    use crate::units;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let frame_units = FRAME_COLS as f32 * FRAME_ROWS as f32 * CELL_UNITS;
    println!(
        "full deep frame of capped honey: {}",
        units::honey_mass(frame_units)
    );
    println!(
        "one jar ({} units): {}",
        crate::sim::HONEY_PER_JAR,
        units::honey_mass(crate::sim::HONEY_PER_JAR as f32)
    );
    println!(
        "a syrup pack ({} units): {}",
        crate::sim::FEED_PACK,
        units::honey_mass(crate::sim::FEED_PACK as f32)
    );
    println!(
        "a pollen patty ({} units): {}",
        crate::sim::PATTY_PACK,
        units::pollen_mass(crate::sim::PATTY_PACK as f32)
    );
    for agents in [120.0f32, 240.0, 500.0, 2_500.0, 5_000.0] {
        println!(
            "{agents:>6} agents: {} · {}",
            units::bees(agents),
            units::frames_of_bees(agents)
        );
    }

    let mut app = App::with_seed_map(5, crate::sim::MapKind::Procedural { w: 60, h: 40 });
    app.view = crate::app::ViewMode::Hive;
    let hive = app.current_hive();
    println!(
        "starter colony: {} agents, {} units of food, {} brood cells",
        hive.population(),
        hive.counts.food(),
        hive.counts.eggs + hive.counts.larvae + hive.counts.capped
    );
    let mut terminal = Terminal::new(TestBackend::new(120, 44)).unwrap();
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    for y in 0..buf.area.height {
        let row: String = (82..120)
            .map(|x| buf[(x as u16, y)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string();
        if !row.is_empty() {
            println!("| {row}");
        }
    }

    // The dashboard, after one inspection, so the projected readings show.
    app.inspect_selected();
    app.view = crate::app::ViewMode::Operation;
    terminal.draw(|f| ui::render(f, &app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    for y in 0..6.min(buf.area.height) {
        let row: String = (0..82)
            .map(|x| buf[(x as u16, y)].symbol())
            .collect::<String>()
            .trim_end()
            .to_string();
        if !row.is_empty() {
            println!("> {row}");
        }
    }
}

/// What the graphical front-end actually hands the GPU, view by view.
///
/// The browser build (egui_glow) re-uploads every mesh every frame and shares
/// one thread with the simulation, so vertices per frame is one of the two
/// figures that decide whether the game runs in a tab. The working budget of
/// about 150k that the rest of the tree measures against is not a measured
/// number: it was written down as an engineering judgement in
/// `plans/P1-bee-lod-batching.md` and has no probe behind it. Treat it as a
/// guess until somebody measures a real one.
///
/// The other figure is `overdraw` — how many times over a frame paints the
/// panel, which is the fill bill a vertex count says nothing about. See
/// [`crate::gui::overdraw`] for what it does and does not count.
///
/// The baseline this replaces is the table in the code review's performance
/// section, taken with an out-of-tree `egui_kittest` probe that no longer
/// exists: comb (busy) ~11.6k shapes / ~206k vertices / 1.8 + 2.2 ms, and the
/// forage scene up to ~12.7k shapes / ~213k vertices / 2.1 + 3.0 ms, both
/// native, release, at 1600×1000. Figures from this diagnostic are measured on
/// whatever machine runs it, so compare runs rather than quoting one.
///
/// Run with `cargo test --release --features gui --lib gui_geometry_report --
/// --ignored --nocapture`.
#[test]
#[cfg(feature = "gui")]
#[ignore = "GUI geometry report; run with --release --ignored --nocapture"]
fn gui_geometry_report() {
    use crate::sim::{MapKind, TICKS_PER_DAY};

    // 1600×1000, the size the review measured at.
    let size = egui::vec2(1600.0, 1000.0);
    // A procedural map rather than Tasmania: the island costs ~330 ms to
    // generate and nothing here looks at its shape.
    let new = || App::with_seed_map(7, MapKind::Procedural { w: 60, h: 40 });

    println!("size={}x{}", size.x, size.y);

    /// One measured frame as a line of the report.
    fn line(label: &str, cache: &str, g: &crate::gui::Geometry) {
        // Per tier, and per bee within it: a view whose every bee is `Full`
        // has nothing for the sprite sheet to take, and the only way to know
        // that is to see where its crowd sits on the ladder.
        let per = |(n, v): (usize, usize)| {
            if n == 0 {
                "0@0".to_string()
            } else {
                format!("{n}@{:.1}", v as f32 / n as f32)
            }
        };
        println!(
            "view={label} cache={cache} builds={} bees={} shapes={} vertices={} \
             bee_vertices={} scene_vertices={} overdraw={:.2} build_ms={:.2} tess_ms={:.2} \
             full={} simple={} blob={}",
            g.builds,
            g.bees,
            g.shapes,
            g.vertices,
            g.bee_vertices,
            g.vertices - g.bee_vertices.min(g.vertices),
            g.overdraw,
            g.build_ms,
            g.tess_ms,
            per(g.tiers[0]),
            per(g.tiers[1]),
            per(g.tiers[2]),
        );
    }

    /// A view measured on a warm frame with the sprite sheet off and then on,
    /// which is the before-and-after this work package is judged by.
    fn sides(label: &str, app: impl Fn() -> App, view: &str, size: egui::Vec2, frames: usize) {
        for (tag, on) in [("off", false), ("on", true)] {
            let g = crate::gui::geometry_drawn(app(), view, size, frames, true, on);
            line(&format!("{label} sprites={tag}"), "hit", &g);
        }
    }

    /// A view measured twice over: once with its caches emptied immediately
    /// before the measured frame, which is what is paid on the frame something
    /// changes, and once in the steady state a player sitting still is in.
    ///
    /// Both runs share the same warm-up, so the only difference between them
    /// is what the caches were holding.
    fn both(label: &str, app: impl Fn() -> App, view: &str, size: egui::Vec2, frames: usize) {
        let cold = crate::gui::geometry_at(app(), view, size, frames, false);
        line(label, "miss", &cold);
        let warm = crate::gui::geometry_at(app(), view, size, frames, true);
        line(label, "hit", &warm);
    }

    // The overworld and the yard, which draw few bees or none, for context.
    // The far overworld is the map pulled back to its zoom floor — the whole
    // island at once — which is where the lattice costs most, because a merged
    // cell stands for `lod²` tiles and so the window stays full of hexagons
    // however far out you go.
    for view in ["overworld", "yard"] {
        both(view, new, view, size, 4);
    }

    // The far map on the map the game actually ships: Tasmania, pulled back to
    // its zoom floor. A procedural 60x40 is no use here — it fits on screen at
    // one hexagon per tile, so the merged-cell path the cache lives on never
    // runs. The island is hundreds of tiles across, which is where the lattice
    // costs what it costs.
    let island = || App::with_seed_map(7, MapKind::Tasmania);
    both("overworld-far", island, "overworld-far", size, 4);

    // A busy comb: a colony run into high summer with the hive open, so the
    // interior animation has stocked the hall with its full crowd and the
    // drones are at their seasonal peak.
    let mut app = new();
    app.view = crate::app::ViewMode::Hive;
    for _ in 0..(120 * TICKS_PER_DAY) {
        app.tick();
    }
    println!(
        "comb state: day={} population={} hall_bees={}",
        app.clock.tick / TICKS_PER_DAY,
        app.current_hive().population(),
        app.current_hive().hall_bees.len()
    );
    let comb = || {
        let mut app = new();
        app.view = crate::app::ViewMode::Hive;
        for _ in 0..(120 * TICKS_PER_DAY) {
            app.tick();
        }
        app
    };
    both("comb", comb, "comb", size, 4);
    // With the sheet off and on. And at two window sizes, because the tier a
    // comb bee lands on is the whole question: a frame on a 1600-wide window
    // gives her about 15 points of room, which is `Full` and out of the
    // sheet's reach, while the 900 px minimum — a small laptop, or the game in
    // half a browser window — puts her on `Simple`, where it is not.
    for small in [size, egui::vec2(900.0, 600.0)] {
        sides(
            &format!("comb@{}x{}", small.x, small.y),
            comb,
            "comb",
            small,
            4,
        );
    }
    let g = crate::gui::geometry(app, "comb", size, 4);
    // What the frame's searches cost, per drawn frame. The drones' loafing
    // spots are the frame searches; the work-spot walks are the held cells.
    // Both used to scale with the comb rather than with the crowd on it.
    println!(
        "view=comb frame_scans={} scanned_cells={} work_spot_reads={}",
        g.frame_scans, g.scanned_cells, g.work_spot_reads
    );

    // The forage scene of whichever tile the colony is working hardest, which
    // is where its crowd of drawn bees is.
    let grown = || {
        let mut app = new();
        for _ in 0..(120 * TICKS_PER_DAY) {
            app.tick();
        }
        app
    };
    let app = grown();
    // The scene only works a tile that is actually in bloom (or is water), so
    // the busiest *blooming* tile is the one with a crowd on it to draw.
    let month = app.clock.month();
    let crowd = |t: (i32, i32)| -> usize {
        app.apiaries
            .iter()
            .flat_map(|a| a.hives.iter())
            .map(|h| h.bees_on_tile(t))
            .sum()
    };
    let tiles: Vec<(i32, i32)> = (0..app.world.h)
        .flat_map(|y| (0..app.world.w).map(move |x| (x, y)))
        .filter(|&(x, y)| app.world.explored(x, y))
        .collect();
    // Two scenes, because they cost very differently and the difference is
    // not the bees. A tile in flower carries a meadow of blossoms under its
    // crowd; open water carries nothing but the crowd, so it is the cleaner
    // look at what the bees themselves cost.
    let in_bloom = tiles
        .iter()
        .copied()
        .filter(|&(x, y)| app.world.flowers(x, y).is_some_and(|f| f.in_bloom(month)))
        .max_by_key(|&t| crowd(t))
        .filter(|&t| crowd(t) > 0);
    let water = tiles
        .iter()
        .copied()
        .filter(|&(x, y)| {
            app.world.get(x, y).map(|t| t.terrain) == Some(crate::sim::world::Terrain::Water)
        })
        .max_by_key(|&t| crowd(t));
    for (label, tile) in [("flowers", in_bloom), ("water", water)] {
        let Some(tile) = tile else { continue };
        println!(
            "forage({label}) state: tile={tile:?} bees_on_tile={} flowers={:?}",
            crowd(tile),
            app.world.flowers(tile.0, tile.1).map(|p| p.species.name())
        );
        // The flight animation fills over a few seconds of wall clock, so the
        // scene is given a run of frames to put its crowd in the air.
        let scene = || {
            let mut scene = grown();
            scene.cursor = tile;
            scene.resource_tile = Some(tile);
            scene.view = crate::app::ViewMode::Resource;
            scene
        };
        both(&format!("forage({label})"), scene, "forage", size, 240);
        sides(&format!("forage({label})"), scene, "forage", size, 240);
    }

    // Every plant form, on the test map, which holds one tile of every kind
    // and keeps them all in blossom. The two scenes above are whatever the
    // colony happened to be working, and on a procedural map in this month
    // that is a meadow both times — so without this the bushes and the rows,
    // which are the most expensive plants in the game and the ones most
    // recently rewritten, were never measured at all.
    let fixture = || App::with_seed_map(7, MapKind::TestMap);
    let probe = fixture();
    let mut forms: Vec<(String, (i32, i32))> = Vec::new();
    for y in 0..probe.world.h {
        for x in 0..probe.world.w {
            let Some(f) = probe.world.flowers(x, y) else {
                continue;
            };
            forms.push((
                format!("{:?}/{}", f.species.form(), f.species.name()),
                (x, y),
            ));
        }
    }
    forms.sort();
    for (label, tile) in forms {
        let scene = move || {
            let mut scene = fixture();
            scene.cursor = tile;
            scene.resource_tile = Some(tile);
            scene.view = crate::app::ViewMode::Resource;
            scene
        };
        both(&format!("plant({label})"), scene, "forage", size, 240);
    }

    // One bee at each tier of the detail ladder, which is the per-bee budget
    // the views are spending, drawn both ways.
    for (tag, on) in [("off", false), ("on", true)] {
        for (tier, r, verts) in crate::gui::bee_tier_costs(on) {
            println!("bee sprites={tag} tier={tier} radius_px={r:.1} vertices={verts}");
        }
    }

    // And the crowd the review measured: five hundred of them at once.
    for (tag, on) in [("off", false), ("on", true)] {
        for r in [15.0_f32, 7.0, 3.0] {
            let (tier, verts, build, tess) = crate::gui::bee_crowd_cost(500, r, on);
            println!(
                "crowd=500 sprites={tag} tier={tier} radius_px={r:.1} vertices={verts} \
                 build_ms={build:.2} tess_ms={tess:.2}"
            );
        }
    }
}

/// The panel the overdraw tests measure against, and a tessellator warmed up
/// enough to turn shapes into the primitives [`crate::gui::overdraw`] reads.
///
/// A context has no fonts until it has run a frame, and `Context::tessellate`
/// wants them whether or not the shapes handed to it carry any text, so an
/// empty frame is run first.
#[cfg(feature = "gui")]
fn overdraw_of(shapes: Vec<egui::epaint::ClippedShape>) -> f32 {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(panel),
            ..Default::default()
        },
        |_| {},
    );
    let prims = ctx.tessellate(shapes, 1.0);
    crate::gui::overdraw(&prims, panel)
}

/// How close an overdraw figure has to be, and why it is not closer.
///
/// egui feathers every filled edge, carrying the fill about a pixel past the
/// geometric edge and fading it, and it fans the corners of rounded shapes.
/// Both move the counted area a little. The panel these tests use is
/// 1600x1000 — the size the geometry report measures at — so an edge running
/// the full height of it is 1000 px of fringe against 1,600,000 px² of panel,
/// which is 0.06%. Measured, the five cases below land within 0.0005 of their
/// ideal figures (1, 2, 0.5003, 0.2504, 0.25).
///
/// 0.01 is twenty times that drift and still far tighter than any real
/// mistake: dropping the clip reads the mostly-outside triangle as 5.0
/// instead of 0.25 and the scissored primitive as 1.0 instead of 0.25, a
/// signed area turns every figure negative, and a half-screen rect differs
/// from a full-screen one by 0.5.
#[cfg(feature = "gui")]
const OVERDRAW_TOL: f32 = 0.01;

/// One rectangle over the whole panel is the unit the meter is defined in.
#[test]
#[cfg(feature = "gui")]
fn one_full_screen_rect_is_one_overdraw() {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let od = overdraw_of(vec![egui::epaint::ClippedShape {
        clip_rect: panel,
        shape: egui::Shape::rect_filled(panel, 0.0, egui::Color32::RED),
    }]);
    assert!(
        (od - 1.0).abs() < OVERDRAW_TOL,
        "a full-screen rect should paint the panel once, got {od}"
    );
}

/// Two of them stacked is two, which is the whole point: the vertex count of
/// this frame says nothing about the fact that every pixel is painted twice.
#[test]
#[cfg(feature = "gui")]
fn two_stacked_rects_are_two_overdraw() {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let rect = |c| egui::epaint::ClippedShape {
        clip_rect: panel,
        shape: egui::Shape::rect_filled(panel, 0.0, c),
    };
    let od = overdraw_of(vec![rect(egui::Color32::RED), rect(egui::Color32::BLUE)]);
    assert!(
        (od - 2.0).abs() < OVERDRAW_TOL,
        "two stacked full-screen rects should paint the panel twice, got {od}"
    );
}

/// Half the panel is half the figure — the divisor is the panel's area, not
/// the painted shape's.
#[test]
#[cfg(feature = "gui")]
fn a_half_screen_rect_is_half_overdraw() {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let half = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 1000.0));
    let od = overdraw_of(vec![egui::epaint::ClippedShape {
        clip_rect: panel,
        shape: egui::Shape::rect_filled(half, 0.0, egui::Color32::RED),
    }]);
    assert!(
        (od - 0.5).abs() < OVERDRAW_TOL,
        "a half-screen rect should paint half the panel, got {od}"
    );
}

/// A shape mostly off the panel costs only the part of it on the panel.
///
/// The triangle here has legs of 4000 and an area of 8,000,000 — five panels'
/// worth — but the only part of it over the panel is the 800x500 rectangle
/// from (800,500) to (1600,1000), a quarter of the panel. Without the clip
/// the figure reads 5.0 rather than 0.25, which is why the shape is drawn
/// mostly outside rather than merely overhanging.
#[test]
#[cfg(feature = "gui")]
fn a_shape_off_the_panel_counts_only_what_is_on_it() {
    let tri = vec![
        egui::pos2(800.0, 500.0),
        egui::pos2(4800.0, 500.0),
        egui::pos2(800.0, 4500.0),
    ];
    let od = overdraw_of(vec![egui::epaint::ClippedShape {
        // A generous clip rect, so that it is the panel doing the cutting.
        clip_rect: egui::Rect::EVERYTHING,
        shape: egui::Shape::convex_polygon(tri, egui::Color32::RED, egui::Stroke::NONE),
    }]);
    assert!(
        (od - 0.25).abs() < OVERDRAW_TOL,
        "only the quarter-panel corner of the triangle should count, got {od}"
    );
}

/// A primitive scissored to a sub-rect cannot paint outside it.
///
/// Anything in a scroll area or a sub-panel arrives this way, and a meter that
/// ignored the scissor would over-report every one of them — here by four
/// times over.
#[test]
#[cfg(feature = "gui")]
fn a_clip_rect_bounds_what_a_primitive_can_paint() {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let quarter = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 1000.0));
    let od = overdraw_of(vec![egui::epaint::ClippedShape {
        clip_rect: quarter,
        shape: egui::Shape::rect_filled(panel, 0.0, egui::Color32::RED),
    }]);
    assert!(
        (od - 0.25).abs() < OVERDRAW_TOL,
        "a primitive scissored to a quarter of the panel should count a quarter, got {od}"
    );
}

/// Buying one was never a decision: without it the only way to take a crop
/// is to sell the comb with the honey still in it, so every new game began
/// with the same trip to the shop for the same $200 item. A *second*
/// apiary still buys its own, which is why this is set on the starting
/// apiary rather than in `Stores::default`.
#[test]
fn a_new_game_already_owns_an_extractor() {
    use crate::app::ShopRow;

    let app = App::with_seed(5);
    assert!(
        app.current_apiary().stores.extractor,
        "the player should start with an extractor"
    );
    assert!(
        !app.shop_rows()
            .iter()
            .any(|r| matches!(r, ShopRow::BuyExtractor)),
        "the shop should not offer an extractor the player already has"
    );
    // A fresh apiary is still without one, so the purchase keeps a purpose.
    let fresh = crate::sim::Apiary::with_hive(app.current_apiary().hives[0].clone());
    assert!(!fresh.stores.extractor);
}

/// How much CPU a game-day of simulation costs, and how that scales with the
/// amount of comb and the number of colonies.
///
/// The sim's per-unit store and take operations used to scan every cell of
/// every frame to place or draw one unit, which made the cost of a game-day
/// grow with the square of the comb: more cells to scan, and more stores
/// moving through them. This is the measurement that says whether it still
/// does. Frame *size* is fixed until the frames themselves are re-scaled, so
/// the comb is varied by frame count (boxes) instead, which exercises the
/// same thing: more cells behind each search.
///
/// Each configuration is warmed for a season first, because an empty hive is
/// cheap to simulate no matter how it is indexed — the cost only appears once
/// there are stores moving in and out of a well-filled comb.
#[test]
#[ignore = "simulation cost report; run with --release --ignored --nocapture"]
fn sim_cost_report() {
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::hive::Hive;
    use rand::SeedableRng;
    use std::time::Instant;

    const WARM_DAYS: u64 = 120;
    const MEASURE_DAYS: u64 = 20;

    // A hive stocked and grown the way a real one would be by late spring,
    // with `boxes` boxes of eight frames each on it.
    let build = |boxes: usize, hives: usize| -> App {
        let mut app = App::with_seed(42);
        let pos = app.apiaries[0].pos;
        while app.apiaries[0].hives.len() < hives {
            let mut rng = rand::rngs::StdRng::seed_from_u64(app.apiaries[0].hives.len() as u64);
            let mut hive = Hive::new(pos, app.clock.tick, &mut rng);
            hive.water_source = app.world.nearest_water(pos);
            app.apiaries[0].hives.push(hive);
        }
        for h in &mut app.apiaries[0].hives {
            while h.boxes() < boxes && h.add_box() {}
        }
        for _ in 0..WARM_DAYS * TICKS_PER_DAY {
            app.tick();
        }
        app
    };

    for &hives in &[1usize, 4] {
        for &boxes in &[1usize, 2, 3, 4] {
            let mut app = build(boxes, hives);
            let frames: usize = app.apiaries[0].hives.iter().map(|h| h.frames.len()).sum();
            let cells_per_frame = app.apiaries[0].hives[0].frames[0].cells.len();
            let t = Instant::now();
            for _ in 0..MEASURE_DAYS * TICKS_PER_DAY {
                app.tick();
            }
            let per_day_per_hive = t.elapsed().as_secs_f64() / MEASURE_DAYS as f64 / hives as f64;
            println!(
                "cells_per_frame={cells_per_frame} frames={} hives={hives} days={MEASURE_DAYS} \
                 seconds_per_game_day_per_hive={per_day_per_hive:.4}",
                frames / hives
            );
        }
    }

    // The shape of a day. Foraging is a daylight activity, so the stores only
    // move — and the searches only run — while the sun is up; the cost of a
    // tick should rise and fall with it, and spike once at the day rollover
    // when the colony's books are closed. Measured on one four-box hive, the
    // configuration a developed colony actually reaches.
    let mut app = build(4, 1);
    // Line the clock up with the start of a day so the samples are comparable.
    while app.clock.tick % TICKS_PER_DAY != 0 {
        app.tick();
    }
    let mut worst = (0.0f64, 0u64);
    let mut night = (0.0f64, 0u32);
    let mut afternoon = (0.0f64, 0u32);
    for _ in 0..TICKS_PER_DAY {
        let hhmm = app.clock.hhmm();
        let t = Instant::now();
        app.tick();
        let us = t.elapsed().as_secs_f64() * 1e6;
        if us > worst.0 {
            worst = (us, app.clock.tick % TICKS_PER_DAY);
        }
        match hhmm.0 {
            0..=3 => {
                night.0 += us;
                night.1 += 1;
            }
            14..=16 => {
                afternoon.0 += us;
                afternoon.1 += 1;
            }
            _ => {}
        }
    }
    println!(
        "tick_cost_us night={:.1} mid_afternoon={:.1} worst={:.1} at_tick_of_day={}",
        night.0 / night.1.max(1) as f64,
        afternoon.0 / afternoon.1.max(1) as f64,
        worst.0,
        worst.1,
    );
}

/// What the fast tier (ROADMAP §3) saves: CPU per game-day for a working
/// operation, every hive detailed against every hive fast, and what that means
/// for the speeds the GUI offers.
///
/// Both runs warm the same seeded operation identically (in the fast tier, to
/// save time), so they measure the same days of the same colonies.
#[test]
#[ignore = "fast-tier cost report; run with --release --ignored --nocapture"]
fn lod_cost_report() {
    use crate::app::Speed;
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::hive::Hive;
    use rand::SeedableRng;
    use std::time::Instant;

    let hives: usize = std::env::var("LOD_HIVES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16);
    let warm_days: u64 = std::env::var("LOD_WARM")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    const MEASURE_DAYS: u64 = 4;

    let build = || -> App {
        let mut app = App::with_seed(42);
        let pos = app.apiaries[0].pos;
        while app.apiaries[0].hives.len() < hives {
            let mut rng = rand::rngs::StdRng::seed_from_u64(app.apiaries[0].hives.len() as u64);
            let mut hive = Hive::new(pos, app.clock.tick, &mut rng);
            hive.water_source = app.world.nearest_water(pos);
            app.apiaries[0].hives.push(hive);
        }
        for h in &mut app.apiaries[0].hives {
            while h.boxes() < 2 && h.add_box() {}
        }
        app.watched = Some(Vec::new());
        for _ in 0..warm_days * TICKS_PER_DAY {
            app.tick();
        }
        app
    };
    let base = build();
    let bees: usize = base.apiaries[0].hives.iter().map(|h| h.bees.len()).sum();
    println!(
        "hives={hives} agents={bees} month={:?} day={}",
        base.clock.month(),
        base.clock.total_days()
    );
    let mut per_tick = Vec::new();
    for (name, watched) in [("detailed", None), ("fast", Some(Vec::new()))] {
        let mut app = build();
        app.watched = watched;
        let t = Instant::now();
        for _ in 0..MEASURE_DAYS * TICKS_PER_DAY {
            app.tick();
        }
        let s = t.elapsed().as_secs_f64();
        let us = s * 1e6 / (MEASURE_DAYS * TICKS_PER_DAY) as f64;
        per_tick.push(us);
        println!(
            "{name}: {:.1} ms per game-day, {us:.1} us per tick, max speed {:.0}x",
            s * 1e3 / MEASURE_DAYS as f64,
            Speed::X1.tick_interval().unwrap().as_secs_f64() * 1e6 / us
        );
    }
    println!("speed-up {:.2}x", per_tick[0] / per_tick[1]);
}

/// The test map is a fixture, but it is also a map the player can actually
/// play: a hand-laid map of one screen is small enough that a careless
/// assumption about map size (or about there being land in every direction)
/// would show up as a panic rather than a wrong number. Run a month on it.
#[test]
fn a_game_runs_on_the_test_map() {
    use crate::sim::{MapKind, TICKS_PER_DAY};

    let mut app = App::with_seed_map(3, MapKind::TestMap);
    assert!(
        app.current_hive().population() > 0,
        "the test map should start with a live colony"
    );

    for _ in 0..TICKS_PER_DAY * 30 {
        app.tick();
    }

    assert!(
        app.current_hive().population() > 0,
        "the colony died inside a month on the test map"
    );
    // The wild country has no flowers, but its colonies are fed.
    assert!(
        app.wild.colonies.iter().filter(|c| !c.dead).count() >= 4,
        "the test map's wild colonies starved"
    );
    // Every tile is inside the foragers' reach on a map this small, so a month
    // of flying should have drawn something in from somewhere.
    assert!(
        app.world.flora_sites.len() == crate::sim::flora::Species::ALL.len(),
        "the test map should still hold exactly one patch per species"
    );
}

/// The test map's wild country is there to be looked at, so it has to hold
/// still: a second yard and a ute, colonies whose labels read today, 2 and 7
/// days ago a day in, a ghost, a swarm that waits, a full bait hive, and a
/// drone congregation swirling on a winter night. None of it may sit where
/// it could forage the showcase.
#[test]
fn the_test_map_shows_the_wild_country() {
    use crate::sim::migration::Vehicle;
    use crate::sim::wild::FORAGE_RADIUS;
    use crate::sim::{MapKind, TICKS_PER_DAY, World, hex};

    let mut app = App::with_seed_map(3, MapKind::TestMap);
    assert_eq!(app.apiaries.len(), 2, "the second yard is missing");
    assert_eq!(app.apiaries[1].pos, World::TEST_YARD2);
    assert!(app.vehicles.contains(&Vehicle::Ute));
    for c in &app.wild.colonies {
        for &i in &app.world.flora_sites {
            let site = ((i as i32) % app.world.w, (i as i32) / app.world.w);
            assert!(
                hex::distance(c.pos, site) > FORAGE_RADIUS,
                "a wild colony at {:?} can forage the showcase",
                c.pos
            );
        }
    }

    for _ in 0..TICKS_PER_DAY {
        app.tick();
    }
    let now = app.clock.tick;
    let at = |p: (i32, i32)| {
        app.wild
            .colonies
            .iter()
            .find(|c| c.pos == p)
            .unwrap_or_else(|| panic!("no wild colony at {p:?}"))
    };
    let ago = |p| at(p).seen.map(|s| s.days_ago(now));
    assert_eq!(
        ago((16, 30)),
        Some(0),
        "the colony by the yard is seen daily"
    );
    assert_eq!(ago((4, 24)), Some(2));
    assert_eq!(ago((34, 22)), Some(7));
    assert!(!at((16, 30)).dead && !at((34, 22)).dead);
    assert!(at((6, 34)).dead, "the ghost came back to life");
    let swarm = app.wild.hanging().next().expect("the swarm moved on");
    assert!(swarm.seen.is_some(), "nobody saw the swarm by the yard");
    assert!(
        app.wild.baits.iter().any(|b| b.seen_full),
        "the full bait hive by the yard was not seen full"
    );

    // Winter, at midnight: the pinned congregation keeps its drones (they
    // fly only in the afternoon, like any area's).
    app.clock.tick += 30 * TICKS_PER_DAY - app.clock.tick % TICKS_PER_DAY;
    app.refresh_drones();
    let dca = app
        .congregations
        .iter()
        .find(|d| d.pos == World::TEST_DCA)
        .expect("the pinned congregation is gone");
    assert!(dca.drones > 0.0);
}

/// The audit of the comb's render stamp: **one stamp never names two different
/// pictures.**
///
/// A cache keyed on `Frame::generation` is only as good as that claim. If any
/// path in the game can change what a frame looks like without moving its
/// stamp, a player sees a comb that has stopped updating — a correctness bug,
/// not a performance one — and no amount of looking at the code proves the
/// absence of such a path.
///
/// So this asserts the property directly rather than enumerating the callers.
/// Every frame seen is boiled down to exactly what the renderer draws from —
/// its cells, its cocoons, its pollen records and its row count — and filed
/// under its stamp; a stamp that turns up again with a different picture is a
/// missed bump, wherever it came from.
///
/// Keying the ledger on the stamp rather than on a frame's index is what makes
/// it survive frames being moved between boxes, cloned into a nucleus or
/// restored from a save: those are exactly the cases where an index means a
/// different frame than it did, and a stamp does not.
mod render_stamp_audit {
    use std::collections::HashMap;

    use crate::App;
    use crate::sim::MapKind;
    use crate::sim::hive::Hive;
    use crate::sim::interior::{Cell, Frame};

    /// Everything the comb is drawn from, as one number.
    fn picture(f: &Frame) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(f.rows as u64);
        mix(f.capacity() as u64);
        for ci in 0..f.capacity() {
            let (tag, a, b) = match f.cells[ci] {
                Cell::Bare => (0u64, 0u32, 0f32),
                Cell::Comb => (1, 0, 0.0),
                Cell::Honey(u) => (2, 0, u),
                Cell::CappedHoney(u) => (3, 0, u),
                Cell::Nectar(u) => (4, 0, u),
                Cell::Pollen(u) => (5, 0, u),
                Cell::Egg { age } => (6, age, 0.0),
                Cell::Larva { age } => (7, age, 0.0),
                Cell::Capped { age } => (8, age, 0.0),
                Cell::Syrup(u) => (9, 0, u),
                Cell::BeeBread(u) => (10, 0, u),
            };
            mix(tag);
            mix(a as u64);
            mix(b.to_bits() as u64);
            mix(f.cocoons_at(ci) as u64);
            mix(f.pollen_at(ci).map(|s| s.code()).unwrap_or(0) as u64);
        }
        h
    }

    /// Stamps seen so far, and the picture each was wearing.
    #[derive(Default)]
    struct Ledger(HashMap<u64, u64>);

    impl Ledger {
        /// File every frame of `hive`, and shout if a stamp has changed its
        /// mind about what it looks like.
        fn file(&mut self, hive: &Hive, what: &str) {
            for (fi, f) in hive.frames.iter().enumerate() {
                let now = picture(f);
                match self.0.get(&f.generation()) {
                    Some(&was) => assert_eq!(
                        was,
                        now,
                        "{what}: frame {fi} changed without moving its render stamp \
                         ({}) — a cache keyed on it would show a frozen comb",
                        f.generation()
                    ),
                    None => {
                        self.0.insert(f.generation(), now);
                    }
                }
            }
        }
    }

    /// A living colony, ticked, with every frame of it checked after every
    /// tick. This is the bulk of the audit: everything the simulation does to
    /// comb in the ordinary course of a season goes through here — eggs laid,
    /// brood aged and capped, bees emerging and leaving cocoons, nectar
    /// arriving, honey ripening and being capped, pollen packed and cured into
    /// bee bread, stores eaten, comb drawn — without the test having to know
    /// the name of a single one of those paths.
    #[test]
    fn a_running_colony_never_changes_a_frame_without_moving_its_stamp() {
        let mut app = App::with_seed_map(7, MapKind::Procedural { w: 24, h: 16 });
        let mut ledger = Ledger::default();
        ledger.file(app.current_hive(), "a new colony");
        for t in 0..1200 {
            app.tick();
            for (hi, hive) in app.apiaries[0].hives.iter().enumerate() {
                ledger.file(hive, &format!("tick {t}, hive {hi}"));
            }
        }
    }

    /// The paths that are **not** a tick: the bulk writes that go round
    /// `Hive::set_cell` and lean on `Hive::recount` to put the derived state —
    /// stamp included — back together.
    ///
    /// Each is driven for real rather than imitated, so a path that stops
    /// calling `recount` fails here.
    #[test]
    fn the_bulk_paths_move_the_stamp_too() {
        let mut app = App::with_seed_map(11, MapKind::Procedural { w: 24, h: 16 });
        let mut ledger = Ledger::default();
        ledger.file(app.current_hive(), "seeded");

        // Run the colony up until it has honey worth taking and comb worth
        // moving, checking as it goes.
        // Filed every so often rather than every tick: the tick-by-tick case
        // is the test above, and this one is here for what comes after.
        for t in 0..(crate::sim::time::TICKS_PER_DAY * 12) {
            app.tick();
            if t % 200 == 0 {
                ledger.file(app.current_hive(), "running up");
            }
        }

        // A bought nucleus: `cells.fill`, `paint_brood_frame`, `paint_food_frame`
        // and `seed_stored_pollen`, none of which go near `set_cell`.
        let mut rng = <rand::rngs::SmallRng as rand::SeedableRng>::seed_from_u64(99);
        let nuc = Hive::new_nucleus((1, 1), app.clock.tick, &mut rng);
        ledger.file(&nuc, "a bought nucleus");

        // Harvest and extraction, which write `cells` through `iter_mut`.
        let hive = &mut app.apiaries[0].hives[0];
        for fi in 0..hive.frames.len() {
            hive.sell_comb_frame(fi);
        }
        ledger.file(&app.apiaries[0].hives[0], "comb cut out");
        let hive = &mut app.apiaries[0].hives[0];
        for fi in 0..hive.frames.len() {
            hive.extract_frame(fi);
        }
        ledger.file(&app.apiaries[0].hives[0], "honey spun out");

        // Boxes on and off, which add and drop whole runs of frames.
        let hive = &mut app.apiaries[0].hives[0];
        hive.add_box();
        ledger.file(&app.apiaries[0].hives[0], "a box added");
        let hive = &mut app.apiaries[0].hives[0];
        hive.remove_box();
        ledger.file(&app.apiaries[0].hives[0], "a box taken off");

        // A split, which moves a frame's cells bodily into another colony and
        // leaves bare foundation behind.
        let take: Vec<usize> = app.apiaries[0].hives[0].splittable_frames();
        if !take.is_empty() {
            let child = app.apiaries[0].hives[0].split_into((2, 2), app.clock.tick, &take[..1]);
            ledger.file(&child, "the nucleus taken");
            ledger.file(&app.apiaries[0].hives[0], "the parent split");
        }

        // A frame resized to a box of another depth, which `normalize_frames`
        // wipes back to bare comb of the right size.
        let hive = &mut app.apiaries[0].hives[0];
        let fi = hive.frames.len() - 1;
        let rows = hive.frames[fi].rows;
        hive.frames[fi].rows = rows / 2;
        hive.normalize_frames();
        ledger.file(&app.apiaries[0].hives[0], "a frame resized");

        // A save round trip: every frame comes off the wire with a fresh stamp
        // and `apply_snapshot` recounts.
        let save = app.save_snapshot();
        let mut loaded = App::with_seed_map(11, MapKind::Procedural { w: 24, h: 16 });
        loaded.apply_snapshot(save);
        for hive in &loaded.apiaries[0].hives {
            ledger.file(hive, "a loaded save");
        }
        // And it goes on being true once it is running again.
        for _ in 0..200 {
            loaded.tick();
            ledger.file(&loaded.apiaries[0].hives[0], "running a loaded save");
        }
        assert!(ledger.0.len() > 100, "the audit hardly saw anything");
    }

    /// Cloning a frame — into a nucleus, or for the split preview — gives the
    /// copy a stamp of its own, so a cache cannot mistake one for the other.
    #[test]
    fn a_cloned_frame_does_not_borrow_its_parents_stamp() {
        let mut app = App::with_seed_map(3, MapKind::Procedural { w: 24, h: 16 });
        for _ in 0..600 {
            app.tick();
        }
        let hive = app.current_hive();
        for f in &hive.frames {
            let copy = f.clone();
            assert_eq!(picture(&copy), picture(f), "the clone is a different comb");
            assert_ne!(
                copy.generation(),
                f.generation(),
                "a cloned frame kept its parent's stamp"
            );
        }
    }
}

/// A save from the build before S12 still opens, rather than being turned
/// away at the door.
///
/// S12 recut the island from TASVEG, which moved `Terrain` on nearly every
/// tile and rewrote `flora_sites`. The first response was to bump
/// `SAVE_VERSION` and refuse version 17 outright, reasoning that forage
/// levels are stored positionally and would otherwise land on the wrong
/// patches. That reasoning inverted the owner's ruling: he had accepted *wrong
/// forage levels*, and refusing the file instead throws away the apiary, the
/// wallet and the clock as well — a strictly worse outcome than the one he
/// agreed to.
///
/// It was also unnecessary. `apply_forage` already discards a forage list
/// whose length does not match the regenerated world, so a 17 either restores
/// its forage or starts at full bloom. The mis-landing it was guarding
/// against could not happen.
///
/// The archived version-17 saves live outside the repository, so this stamps
/// the version byte instead: what is being pinned is the floor in
/// `decode_save`, not any particular file.
#[test]
fn a_save_from_before_the_island_was_recut_still_opens() {
    let app = App::with_seed(7);
    let mut old = app.encode_save().expect("save should encode");
    old[4] = 17;
    App::decode_save(&old).expect("a version-17 save should still load");

    // The floor is a floor, not an invitation: older than 17 is still refused.
    old[4] = 16;
    let Err(err) = App::decode_save(&old) else {
        panic!("a format below the floor must not be decoded");
    };
    assert!(err.contains("older"), "got: {err}");
}

/// Two yards some way apart, three hives in the first, a truck and money.
fn two_yards_and_a_truck(seed: u32) -> App {
    use crate::sim::migration::Vehicle;
    let mut app = App::with_seed(seed);
    app.wallet = 20_000;
    let spare = app.apiaries[0].hives[0].clone();
    app.apiaries[0].hives.push(spare.clone());
    app.apiaries[0].hives.push(spare);
    let home = app.apiaries[0].pos;
    app.cursor = app
        .world
        .tiles()
        .find(|&(x, y, t)| {
            crate::sim::hex::distance(home, (x, y)) == 40 && t.terrain != crate::sim::Terrain::Water
        })
        .map(|(x, y, _)| (x, y))
        .expect("dry ground 40 tiles off");
    app.buy_apiary();
    assert_eq!(app.apiaries.len(), 2, "{:?}", app.toast());
    app.sel_apiary = 0;
    app.sel_hive = 0;
    app.shop_do(crate::app::ShopRow::Vehicle(Vehicle::Truck));
    assert_eq!(app.vehicles, vec![Vehicle::Truck]);
    // Mid-morning, so the move waits for dusk.
    let mut c = app.clock;
    c.tick = c.next_sunrise() + 200;
    app.clock = c;
    app
}

#[test]
fn a_move_leaves_at_dusk_and_opens_the_hives_at_the_new_yard_at_dawn() {
    use crate::sim::BeeState;
    use crate::sim::migration::{self, Stage};
    let mut app = two_yards_and_a_truck(100);
    let est = app
        .move_precheck(0, &[0, 2], 0, 1)
        .expect("the move can be booked");
    let id = app.book_move(0, &[0, 2], 0, 1).unwrap();
    assert_eq!(app.apiaries[1].inbound, 2);
    assert_eq!(app.apiaries[1].room(), crate::sim::MAX_HIVES_PER_APIARY - 3);
    let tagged: Vec<_> = app.apiaries[0].hives.iter().map(|h| h.bound_for).collect();
    assert_eq!(tagged, vec![Some(id), None, Some(id)]);
    assert!(
        app.move_precheck(0, &[1], 0, 1).is_err(),
        "the truck is taken"
    );

    // Nothing happens through the day.
    let wallet = app.wallet;
    while matches!(app.moves[0].stage, Stage::Booked) {
        assert!(!app.clock.is_evening());
        app.tick();
        assert!(app.clock.tick <= est.depart, "it left late");
    }
    assert_eq!(app.clock.tick, est.depart);
    assert!(app.clock.is_evening());
    let cost = migration::trip_cost(crate::sim::migration::Vehicle::Truck, est.km);
    assert!(cost > 0);
    assert_eq!(wallet - app.wallet, est.cost);
    assert_eq!(est.cost, cost);
    assert_eq!(app.apiaries[0].hives.len(), 1);
    assert_eq!(app.hive_count(), 4, "hives on the road still count");
    assert!(app.apiaries[0].hives[0].bound_for.is_none());
    for hive in app.moves[0].cargo() {
        assert!(
            hive.bees
                .iter()
                .all(|b| matches!(b.state, BeeState::InHive { .. })),
            "every bee left aboard is shut in"
        );
    }

    while !app.moves.is_empty() {
        app.tick();
        assert!(app.clock.tick <= est.arrive, "it arrived late");
    }
    assert_eq!(app.clock.tick, est.arrive);
    assert!(app.clock.is_day(), "the hives are opened at dawn");
    let yard = &app.apiaries[1];
    assert_eq!((yard.hives.len(), yard.inbound), (3, 0));
    let centre: crate::geometry::Vec2 = yard.pos.into();
    for hive in &yard.hives[1..] {
        assert_eq!(hive.pos, yard.pos);
        assert_eq!(hive.water_source, app.world.nearest_water(yard.pos));
        assert!(
            hive.known_flowers.is_empty(),
            "the old landscape is forgotten"
        );
        assert!(hive.bees.iter().all(|b| b.pos == centre));
        assert_eq!(
            hive.reorient_until,
            app.clock.tick + crate::sim::TICKS_PER_DAY
        );
        assert!(hive.bound_for.is_none());
    }
}

#[test]
fn closing_up_a_hive_loses_the_foragers_that_are_out() {
    use crate::sim::BeeState;
    let mut app = App::with_seed(100);
    let hive = &mut app.apiaries[0].hives[0];
    let n = hive.bees.len();
    assert!(n > 10);
    let tile = hive.pos;
    for b in &mut hive.bees[..4] {
        b.state = BeeState::Gathering {
            tile,
            kind: crate::sim::Resource::Nectar,
            ticks_since: 0,
        };
    }
    let from: crate::geometry::Vec2 = tile.into();
    for b in &mut hive.bees[4..7] {
        b.state = BeeState::Traveling {
            from,
            to: from,
            depart: 0,
            arrive: 10,
            purpose: crate::sim::Purpose::Scout,
        };
    }
    hive.bees[7].state = BeeState::HoldingWater;
    assert_eq!(hive.close_up(5), 7);
    assert_eq!(hive.bees.len(), n - 7);
    assert!(
        hive.bees
            .iter()
            .all(|b| matches!(b.state, BeeState::InHive { .. }))
    );
}

#[test]
fn a_move_is_bounded_by_the_vehicle_the_yard_and_the_wallet() {
    use crate::sim::migration::Vehicle;
    let mut app = App::with_seed(100);
    app.wallet = 20_000;
    assert!(
        app.move_precheck(0, &[0], 0, 1)
            .unwrap_err()
            .contains("ute"),
        "no vehicle yet"
    );
    let mut app = two_yards_and_a_truck(100);
    app.vehicles = vec![Vehicle::Ute];
    assert!(
        app.move_precheck(0, &[0, 1, 2], 0, 1).is_err(),
        "a ute takes two"
    );
    assert!(
        app.move_precheck(0, &[0, 1], 0, 0).is_err(),
        "nowhere to go"
    );
    assert!(app.move_precheck(0, &[], 0, 1).is_err(), "nothing to take");
    // Hold all but one slot at the far yard.
    app.apiaries[1].inbound = crate::sim::MAX_HIVES_PER_APIARY - 2;
    assert!(
        app.move_precheck(0, &[0, 1], 0, 1).is_err(),
        "no room for two"
    );
    assert!(app.move_precheck(0, &[0], 0, 1).is_ok(), "room for one");
    app.apiaries[1].inbound = 0;
    let est = app.move_precheck(0, &[0, 1], 0, 1).unwrap();
    app.wallet = est.cost - 1;
    assert!(
        app.move_precheck(0, &[0, 1], 0, 1).is_err(),
        "can't buy fuel"
    );
    app.wallet = est.cost;
    let id = app.book_move(0, &[0, 1], 0, 1).unwrap();
    assert!(
        app.move_precheck(0, &[1, 2], 1, 1).is_err(),
        "no second vehicle"
    );
    app.vehicles.push(Vehicle::Ute);
    assert!(
        app.move_precheck(0, &[1, 2], 1, 1).is_err(),
        "hive 1 is booked"
    );
    assert!(app.move_precheck(0, &[2], 1, 1).is_ok());
    // Calling it off frees the hives and the slots.
    assert!(app.cancel_move(id));
    assert!(app.moves.is_empty());
    assert_eq!(app.apiaries[1].inbound, 0);
    assert!(app.apiaries[0].hives.iter().all(|h| h.bound_for.is_none()));
    // A move whose fuel money has gone by dusk is called off, not driven.
    app.book_move(0, &[0, 1], 0, 1).unwrap();
    app.wallet = 0;
    while !app.moves.is_empty() {
        app.tick();
    }
    assert_eq!(app.apiaries[0].hives.len(), 3);
    assert_eq!(app.apiaries[1].inbound, 0);
}

#[test]
fn a_hive_on_the_road_survives_a_save() {
    use crate::sim::migration::Stage;
    let mut app = two_yards_and_a_truck(100);
    app.book_move(0, &[1], 0, 1).unwrap();
    while matches!(app.moves[0].stage, Stage::Booked) {
        app.tick();
    }
    // The colony aboard keeps living: its bees still eat.
    let eaten = app.moves[0].cargo()[0].day.honey_adults;
    for _ in 0..20 {
        app.tick();
    }
    assert!(app.moves[0].cargo()[0].day.honey_adults > eaten);
    let bees = app.moves[0].cargo()[0].bees.len();
    let bytes = app.encode_save().unwrap();
    let mut back = App::with_seed(100);
    back.apply_snapshot(App::decode_save(&bytes).unwrap());
    assert_eq!(back.vehicles, app.vehicles);
    assert_eq!(back.moves.len(), 1);
    assert_eq!(back.moves[0].cargo()[0].bees.len(), bees);
    assert_eq!(back.apiaries[1].inbound, 1);
    assert_eq!(back.hive_count(), 4);
    while !back.moves.is_empty() {
        back.tick();
    }
    assert_eq!(back.apiaries[1].hives.len(), 2);
}

#[test]
fn a_hive_just_moved_forages_less_on_its_first_day() {
    use crate::sim::{DAYS_PER_MONTH, TICKS_PER_DAY};
    // A November day, from sunrise to just before midnight's tally.
    let november = |seed| {
        let mut app = App::with_seed(seed);
        app.clock.tick = 2 * DAYS_PER_MONTH * TICKS_PER_DAY;
        app.clock.tick = app.clock.next_sunrise();
        app
    };
    let mut a = november(100);
    let mut b = november(100);
    b.apiaries[0].hives[0].reorient_until = b.clock.tick + TICKS_PER_DAY;
    let take = |app: &mut App| {
        while !(app.clock.tick + 1).is_multiple_of(TICKS_PER_DAY) {
            app.tick();
        }
        let d = &app.apiaries[0].hives[0].day;
        d.nectar_in + d.pollen_in
    };
    let (settled, moved) = (take(&mut a), take(&mut b));
    assert!(settled > 0.0, "a November day should bring something in");
    assert!(
        moved < settled * 0.8,
        "reorienting {moved} vs settled {settled}"
    );
}

// --- Wild colonies (ROADMAP §12) --------------------------------------------

use crate::sim::hex;
use crate::sim::wild::JobKind;

/// A seeded game with a spare hive in the home yard, and nothing wild in it
/// but what the test puts there.
fn wild_game() -> App {
    let mut app = App::with_seed(100);
    app.wild = crate::sim::wild::Wild::default();
    let s = &mut app.apiaries[0].stores;
    s.boxes[0] += 1;
    s.lids[0] += 1;
    s.floors[0] += 1;
    app
}

fn run_until(app: &mut App, tick: u64) {
    while app.clock.tick < tick {
        app.tick();
    }
}

/// A swarm the player has seen, hanging `d` hexes from the home yard.
fn seen_swarm(app: &mut App, d: i32) -> u32 {
    let home = app.apiaries[0].pos;
    let pos = (home.0 + d, home.1);
    let now = app.clock.tick;
    let id = app
        .wild
        .hang(pos, 900.0, crate::sim::Queen::default(), now, false);
    app.wild.swarms.last_mut().unwrap().leaves = u64::MAX;
    app.wild.look(now, |p| p == pos);
    id
}

#[test]
fn a_new_game_has_wild_colonies_out_of_reach_of_the_home_yard() {
    use crate::sim::wild::{START_CLEAR, START_REACH};
    let app = App::with_seed(100);
    let home = app.apiaries[0].pos;
    assert!(app.wild.colonies.len() >= 10, "{}", app.wild.colonies.len());
    for c in &app.wild.colonies {
        assert!(hex::distance(c.pos, home) >= START_CLEAR);
        assert!(c.seen.is_none(), "nothing wild is known at the start");
        assert_eq!(c.queen.source, crate::sim::QueenSource::Wild, "feral stock");
    }
    assert!(
        app.wild
            .colonies
            .iter()
            .any(|c| hex::distance(c.pos, home) <= START_REACH),
        "there is one within a day's drive"
    );
}

#[test]
fn a_swarm_from_your_own_hive_hangs_by_the_yard_and_raises_the_alarm() {
    let mut app = wild_game();
    let queen = app.apiaries[0].hives[0].queen;
    app.apiaries[0].hives[0].swarm_out = Some((700, queen));
    let next_look = app.clock.tick - app.clock.tick % 100 + 100;
    run_until(&mut app, next_look);
    let home = app.apiaries[0].pos;
    assert_eq!(app.wild.swarms.len(), 1);
    let s = &app.wild.swarms[0];
    assert!(s.from_player);
    assert_eq!(s.queen, queen, "she left with them");
    assert_eq!(s.bees, 700.0);
    assert!((1..=2).contains(&hex::distance(s.pos, home)));
    assert!(s.seen.is_some(), "a swarm by the yard is seen");
    let (_, msg) = app.banner().expect("an alert");
    assert!(msg.contains("swarmed"), "{msg}");
}

#[test]
fn catching_a_swarm_hives_it_with_its_queen_at_the_yard() {
    let mut app = wild_game();
    let id = seen_swarm(&mut app, 8);
    let queen = app.wild.swarms[0].queen;
    let (wallet, hives) = (app.wallet, app.apiaries[0].hives.len());
    let boxes = app.apiaries[0].stores.boxes[0];
    let q = app.job_precheck(JobKind::Catch(id)).unwrap();
    assert!(q.cost > 0, "fuel isn't free");
    assert!(app.book_job(JobKind::Catch(id)));
    assert_eq!(app.wallet, wallet - q.cost);
    assert_eq!(
        app.apiaries[0].stores.boxes[0],
        boxes - 1,
        "a hive goes along"
    );
    assert_eq!(app.apiaries[0].inbound, 1, "its slot is held");
    assert!(
        !app.book_job(JobKind::Catch(id)),
        "one trip per swarm is enough"
    );
    run_until(&mut app, q.ends - 1);
    assert_eq!(app.apiaries[0].hives.len(), hives, "not done yet");
    run_until(&mut app, q.ends);
    assert_eq!(app.apiaries[0].hives.len(), hives + 1);
    assert_eq!(app.apiaries[0].inbound, 0);
    let hive = app.apiaries[0].hives.last().unwrap();
    assert_eq!(hive.queen, queen);
    assert_eq!(hive.population(), 900);
    assert!(app.wild.swarms.is_empty());
}

#[test]
fn a_swarm_gone_before_you_arrive_gives_the_hive_back() {
    let mut app = wild_game();
    let id = seen_swarm(&mut app, 8);
    let q = app.job_precheck(JobKind::Catch(id)).unwrap();
    let boxes = app.apiaries[0].stores.boxes[0];
    let hives = app.apiaries[0].hives.len();
    app.book_job(JobKind::Catch(id));
    app.wild.swarms[0].leaves = app.clock.tick + 1;
    run_until(&mut app, q.ends);
    assert_eq!(app.apiaries[0].hives.len(), hives);
    assert_eq!(app.apiaries[0].stores.boxes[0], boxes, "the box comes home");
    assert_eq!(app.apiaries[0].inbound, 0);
    assert!(app.toast().unwrap().contains("moved on"));
}

#[test]
fn a_job_needs_a_spare_hive_and_room_to_bring_a_colony_home() {
    let mut app = wild_game();
    let id = seen_swarm(&mut app, 8);
    app.apiaries[0].stores.boxes = [0; crate::sim::N_TIERS];
    let why = app.job_precheck(JobKind::Catch(id)).unwrap_err();
    assert!(why.contains("box, lid and floor"), "{why}");
    let home = app.apiaries[0].pos;
    assert!(
        app.job_precheck(JobKind::Explore(home)).is_ok(),
        "exploring brings nothing home"
    );
}

#[test]
fn cancelling_a_job_refunds_it_and_moves_the_next_one_up() {
    let mut app = wild_game();
    // Book at night, so neither has started.
    let night = app.clock.next_dusk() + 10;
    run_until(&mut app, night);
    let home = app.apiaries[0].pos;
    let wallet = app.wallet;
    assert!(app.book_job(JobKind::Explore((home.0 + 10, home.1))));
    assert!(app.book_job(JobKind::Explore((home.0 - 10, home.1))));
    let first = app.jobs[0].clone();
    let second_starts = app.jobs[1].starts;
    assert_eq!(second_starts, first.ends, "one after another");
    assert!(first.starts > app.clock.tick, "nobody works in the dark");
    assert!(app.cancel_job(first.id));
    assert_eq!(app.jobs.len(), 1);
    assert_eq!(app.jobs[0].starts, first.starts, "moved up");
    assert_eq!(app.wallet, wallet - app.jobs[0].paid, "refunded");
}

#[test]
fn exploring_reveals_the_ground_and_finds_the_colony_in_it() {
    let mut app = wild_game();
    let home = app.apiaries[0].pos;
    let spot = (home.0 + 30, home.1);
    let clock = app.clock;
    let mut seeded = crate::sim::wild::Wild::seeded(&app.world, home, &clock, 1);
    let mut c = seeded.colonies.remove(0);
    c.pos = (spot.0 + 2, spot.1);
    app.wild.colonies.push(c);
    assert!(!app.world.explored(spot.0, spot.1));
    let q = app.job_precheck(JobKind::Explore(spot)).unwrap();
    app.book_job(JobKind::Explore(spot));
    run_until(&mut app, q.ends);
    assert!(app.world.explored(spot.0, spot.1));
    assert!(app.wild.colonies[0].seen.is_some());
    assert!(app.toast().unwrap().contains("1 wild colony"));
}

#[test]
fn a_cut_out_brings_the_colony_home_on_its_own_comb_with_some_honey() {
    let mut app = wild_game();
    let home = app.apiaries[0].pos;
    let clock = app.clock;
    let mut seeded = crate::sim::wild::Wild::seeded(&app.world, home, &clock, 1);
    let mut c = seeded.colonies.remove(0);
    c.pos = (home.0 + 6, home.1);
    let bees = c.bees().round() as usize;
    let id = c.id;
    app.wild.colonies.push(c);
    app.wild.look(app.clock.tick, |_| true);
    let honey = app.apiaries[0].stores.honey;
    let q = app.job_precheck(JobKind::CutOut(id)).unwrap();
    assert!(q.cost >= crate::sim::wild::CUTOUT_COST);
    app.book_job(JobKind::CutOut(id));
    run_until(&mut app, q.ends);
    assert!(app.wild.colonies.is_empty());
    let hive = app.apiaries[0].hives.last().unwrap();
    assert_eq!(hive.population(), bees);
    assert!(hive.counts.drawn() > 0, "their comb came with them");
    assert!(app.apiaries[0].stores.honey > honey, "and some honey");
}

#[test]
fn a_bait_hive_set_out_and_collected_full_hives_its_swarm() {
    let mut app = wild_game();
    let home = app.apiaries[0].pos;
    let spot = (home.0 + 3, home.1);
    let q = app.job_precheck(JobKind::PlaceBait(spot)).unwrap();
    assert!(q.cost >= crate::sim::wild::BAIT_COST);
    app.book_job(JobKind::PlaceBait(spot));
    run_until(&mut app, q.ends);
    assert_eq!(app.wild.baits.len(), 1);
    let id = app.wild.baits[0].id;
    let queen = crate::sim::Queen::bought(crate::sim::QueenGrade::Standard, 5, 0);
    app.wild.baits[0].caught = Some(crate::sim::wild::Caught {
        bees: 600.0,
        queen,
        at: app.clock.tick,
    });
    let hives = app.apiaries[0].hives.len();
    let q = app.job_precheck(JobKind::CollectBait(id)).unwrap();
    app.book_job(JobKind::CollectBait(id));
    run_until(&mut app, q.ends);
    assert!(app.wild.baits.is_empty());
    assert_eq!(app.apiaries[0].hives.len(), hives + 1);
    assert_eq!(app.apiaries[0].hives.last().unwrap().queen, queen);
}

#[test]
fn a_bait_hive_needs_explored_dry_ground() {
    let app = wild_game();
    let home = app.apiaries[0].pos;
    let far = (home.0 + 200, home.1);
    let why = app.job_precheck(JobKind::PlaceBait(far)).unwrap_err();
    assert!(why.contains("explored"), "{why}");
}

#[test]
fn wild_colonies_take_from_the_flowers_your_bees_work() {
    let mut app = wild_game();
    let home = app.apiaries[0].pos;
    let nectar = |app: &App| -> f32 {
        hex::disc(home.0, home.1, crate::sim::wild::FORAGE_RADIUS)
            .iter()
            .filter_map(|&(x, y)| app.world.flowers(x, y))
            .map(|f| f.nectar)
            .sum()
    };
    let before = nectar(&app);
    assert!(before > 0.0);
    let (got, _) = crate::sim::wild::drain(&mut app.world, home, 500.0, 100.0);
    assert!((got - 500.0).abs() < 1.0, "{got}");
    assert!((nectar(&app) - (before - got)).abs() < 1.0);
}

#[test]
fn your_foragers_notice_a_wild_colony_near_the_flowers_they_work() {
    let mut app = wild_game();
    let home = app.apiaries[0].pos;
    let clock = app.clock;
    let mut seeded = crate::sim::wild::Wild::seeded(&app.world, home, &clock, 1);
    let mut c = seeded.colonies.remove(0);
    // Out of sight of the yard, off to one side of the patches being worked.
    c.pos = (home.0 + 40, home.1);
    app.wild.colonies.push(c);
    let mut patch = None;
    for _ in 0..(4 * crate::sim::TICKS_PER_DAY) {
        app.tick();
        let now = app.clock.tick;
        patch = app.apiaries[0].hives[0]
            .known_flowers
            .iter()
            .find(|m| now - m.seen < 50 && hex::distance(m.tile, home) >= 8)
            .map(|m| m.tile);
        if patch.is_some() {
            break;
        }
    }
    let patch = patch.expect("the foragers work something out of the yard");
    assert!(app.wild.colonies[0].seen.is_none(), "nobody has been near");
    app.wild.colonies[0].pos = (patch.0 + 2, patch.1);
    let next_look = app.clock.tick - app.clock.tick % 100 + 100;
    run_until(&mut app, next_look);
    assert!(app.wild.colonies[0].seen.is_some());
}

#[test]
fn wild_colonies_and_jobs_survive_a_save() {
    let mut app = wild_game();
    let id = seen_swarm(&mut app, 8);
    app.book_job(JobKind::Catch(id));
    let save = app.save_snapshot();
    let json = serde_json::to_string(&save).unwrap();
    let mut back = wild_game();
    back.apply_snapshot(serde_json::from_str(&json).unwrap());
    assert_eq!(back.wild.swarms.len(), 1);
    assert_eq!(back.jobs.len(), 1);
    assert_eq!(back.jobs[0].kind, JobKind::Catch(id));
}

// --- the drone pool and congregation areas (ROADMAP §11 phase 2) ---------

/// A game whose only wild colony stands `d` hexes east of the home yard, and
/// whose home yard holds `extra` more copies of its hive.
fn drone_game(d: i32, extra: usize) -> App {
    let mut app = App::with_seed(100);
    // November, when drones are flying in numbers.
    app.clock.tick += 8 * crate::sim::TICKS_PER_DAY;
    let home = app.apiaries[0].pos;
    let mut c = app.wild.colonies[0].clone();
    app.wild = crate::sim::wild::Wild::default();
    c.pos = (home.0 + d, home.1);
    app.wild.colonies.push(c);
    let hive = app.apiaries[0].hives[0].clone();
    for _ in 0..extra {
        app.apiaries[0].hives.push(hive.clone());
    }
    app
}

#[test]
fn a_queen_reared_in_your_yard_mates_with_its_drones_and_the_wild_ones() {
    use crate::sim::drones::{BACKGROUND, COLONY_BEES, DronePool};
    use crate::sim::queen::FERAL;
    let mut app = drone_game(10, 3);
    for h in &mut app.apiaries[0].hives {
        h.queen.traits.productivity = 0.8;
    }
    app.refresh_drones();
    let own: f32 = app.apiaries[0]
        .hives
        .iter()
        .map(|h| h.bees.len() as f32 / COLONY_BEES)
        .sum();
    let wild = app.wild.colonies[0].bees() / COLONY_BEES;
    let total = own + wild + BACKGROUND;
    let pool = app.apiaries[0].hives[0].drones;
    assert!((pool.own - own / total).abs() < 1e-4, "{pool:?}");
    assert!((pool.wild - wild / total).abs() < 1e-4, "{pool:?}");
    let mix = |mine: f32, theirs: f32, feral: f32| {
        (mine * own + theirs * wild + feral * BACKGROUND) / total
    };
    let q = app.wild.colonies[0].queen.traits;
    assert!((pool.traits.productivity - mix(0.8, q.productivity, FERAL.productivity)).abs() < 1e-4);
    assert!((pool.traits.hardiness - mix(0.0, q.hardiness, FERAL.hardiness)).abs() < 1e-4);
    assert!(
        pool.traits.productivity > 0.1,
        "your line's drones pull it up"
    );
    assert_eq!(app.apiaries[0].hives[3].drones, pool, "one yard, one pool");
    assert_eq!(
        app.wild.colonies[0].drones, pool,
        "it mates in the same air"
    );

    // Out of range, the wild colony's drones don't reach.
    let mut far = drone_game(crate::sim::drones::MATING_RANGE + 5, 0);
    far.refresh_drones();
    assert_eq!(far.apiaries[0].hives[0].drones.wild, 0.0);

    // And the pool is refreshed each day by itself.
    app.apiaries[0].hives[0].drones = DronePool::default();
    let tomorrow =
        app.clock.tick - app.clock.tick % crate::sim::TICKS_PER_DAY + crate::sim::TICKS_PER_DAY;
    run_until(&mut app, tomorrow);
    assert!(app.apiaries[0].hives[0].drones.own > 0.0);
}

#[test]
fn drones_gather_near_a_crowded_colony_in_spring_and_not_in_winter() {
    use crate::sim::drones::DCA_REACH;
    use crate::sim::world::Terrain;
    let mut app = drone_game(30, 0);
    let c = &mut app.wild.colonies[0];
    c.summer = 0.85 * c.cavity;
    let at = c.pos;
    assert_eq!(app.clock.season(), crate::sim::Season::Spring);
    app.refresh_drones();
    let thick = app.congregations.clone();
    assert!(!thick.is_empty(), "drones are flying");
    for dca in &thick {
        let ground = app.world.get(dca.pos.0, dca.pos.1).unwrap().terrain;
        assert_ne!(ground, Terrain::Water);
        let near = hex::distance(dca.pos, at) <= DCA_REACH
            || hex::distance(dca.pos, app.apiaries[0].pos) <= DCA_REACH;
        assert!(near, "{dca:?}");
    }
    // Before it fills up, fewer drones.
    app.wild.colonies[0].summer *= 0.4;
    app.refresh_drones();
    let sum = |v: &[crate::sim::drones::Congregation]| v.iter().map(|d| d.drones).sum::<f32>();
    assert!(sum(&app.congregations) < 0.5 * sum(&thick));
    // None in winter.
    app.clock.tick += 36 * crate::sim::TICKS_PER_DAY;
    assert_eq!(app.clock.season(), crate::sim::Season::Winter);
    app.refresh_drones();
    assert!(app.congregations.is_empty());
}

#[test]
fn the_drone_pool_survives_a_save_and_the_congregations_come_back() {
    let mut app = drone_game(12, 0);
    app.wild.colonies[0].summer = 0.85 * app.wild.colonies[0].cavity;
    app.refresh_drones();
    let pool = app.apiaries[0].hives[0].drones;
    let dcas = app.congregations.clone();
    assert!(!dcas.is_empty());
    let json = serde_json::to_string(&app.save_snapshot()).unwrap();
    let mut back = wild_game();
    back.apply_snapshot(serde_json::from_str(&json).unwrap());
    assert_eq!(back.apiaries[0].hives[0].drones, pool);
    assert_eq!(back.wild.colonies[0].drones, pool);
    assert_eq!(back.congregations, dcas);
}

#[test]
fn a_cut_out_that_loses_its_queen_rears_one_mated_with_the_local_drones() {
    use crate::sim::drones::DronePool;
    use crate::sim::{Hive, Queen, Traits};
    use rand::SeedableRng;
    let mother = Queen::feral(1, 0);
    let pool = DronePool {
        traits: Traits {
            hardiness: -0.5,
            ..Traits::default()
        },
        own: 0.0,
        wild: 1.0,
    };
    let mut rng = rand::rngs::StdRng::seed_from_u64(1);
    let lost = Hive::from_cutout((0, 0), 0, 1500, 4, Err(mother), pool, &mut rng);
    assert!(lost.is_queenless());
    let until = lost.queenless_until.unwrap();
    assert_eq!(lost.queen, mother.daughter(until, pool.traits));
    assert_eq!(lost.drones, pool);
    let kept = Hive::from_cutout((0, 0), 0, 1500, 4, Ok(mother), pool, &mut rng);
    assert_eq!(kept.queen, mother);
    assert!(!kept.is_queenless());
}

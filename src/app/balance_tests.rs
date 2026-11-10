use super::*;
use crate::app::keepers::{Payment, Work};
use crate::app::staff::{Belief, Rule, Skill, StandingOrder};
use crate::sim::apiary::MARKET_SPREAD;
use crate::sim::interior::{CELL_UNITS, Cell};

fn game() -> App {
    App::with_seed_map(42, MapKind::Procedural { w: 64, h: 64 })
}

fn next_site(app: &App) -> (i32, i32) {
    (0..app.world.h)
        .flat_map(|y| (0..app.world.w).map(move |x| (x, y)))
        .find(|&(x, y)| {
            app.world
                .get(x, y)
                .is_some_and(|t| apiary_can_stand_on(t.terrain))
                && app
                    .apiaries
                    .iter()
                    .all(|a| hex::distance(a.pos, (x, y)) >= MIN_APIARY_DIST)
        })
        .unwrap()
}

fn liquidate(app: &mut App) {
    app.view = ViewMode::Hive;
    for fi in 0..app.current_hive().frames.len() {
        app.current_hive_mut().selected_frame = fi;
        app.sell_comb();
    }
}

#[test]
fn buying_and_liquidating_yards_cannot_finance_more_yards_in_either_frontend() {
    for enabled in [false, true] {
        let mut app = game();
        app.business_systems_enabled = enabled;
        app.wallet = 10_000;
        let start = app.wallet;
        let initial_food = app.apiaries[0].hives[0].counts.food();
        assert!(app.apiaries[0].hives[0].counts.honey > 0);
        for (i, factor) in [1.0 - MARKET_SPREAD, 1.0, 1.0 + MARKET_SPREAD]
            .into_iter()
            .enumerate()
        {
            app.market.comb = Market::default().comb * factor;
            app.cursor = next_site(&app);
            app.buy_apiary();
            assert_eq!(app.apiaries.len(), i + 2);
            let h = app.current_hive();
            assert_eq!(h.population(), crate::sim::NUC_BEES);
            assert!(h.counts.syrup > 0 && h.counts.food() > 0);
            assert_eq!(h.counts.crop(), 0);
            assert_eq!(h.box_material(0), Material::Pine);
            let stores = &app.current_apiary().stores;
            assert_eq!(stores.boxes, [0; N_TIERS]);
            assert_eq!(stores.lids, [0; N_TIERS]);
            assert_eq!(stores.floors, [0; N_TIERS]);
            assert!(!stores.extractor);
            let food = h.counts.food();
            liquidate(&mut app);
            liquidate(&mut app);
            assert_eq!(app.wallet, start - (i as u64 + 1) * APIARY_COST);
            assert_eq!(app.current_hive().counts.food(), food);
        }
        assert_eq!(app.apiaries[0].hives[0].counts.food(), initial_food);
        app.wallet = APIARY_COST - 1;
        app.cursor = next_site(&app);
        app.buy_apiary();
        assert_eq!(app.apiaries.len(), 4, "failed purchases create nothing");
        assert_eq!(app.wallet, APIARY_COST - 1);
    }
}

#[test]
fn purchased_nuclei_keep_their_feed_and_consumed_kit_but_can_sell_real_crop() {
    for tier in 0..N_TIERS {
        for factor in [1.0 - MARKET_SPREAD, 1.0 + MARKET_SPREAD] {
            let mut app = game();
            app.wallet = 10_000;
            app.market.comb *= factor;
            app.buy_kit(tier);
            app.buy_nuc();
            let paid = 10_000 - KIT_COST[tier] - NUC_COST;
            assert_eq!(app.wallet, paid);
            assert_eq!(app.current_apiary().stores.boxes, [0; N_TIERS]);
            assert_eq!(app.current_apiary().stores.lids, [0; N_TIERS]);
            assert_eq!(app.current_apiary().stores.floors, [0; N_TIERS]);
            let h = app.current_hive();
            assert_eq!(h.box_material(0), Material::from_tier(tier));
            assert_eq!(h.lid, Material::from_tier(tier));
            assert_eq!(h.floor, Material::from_tier(tier));
            let food = h.counts.food();
            liquidate(&mut app);
            assert_eq!(app.wallet, paid);
            app.current_apiary_mut().stores.extractor = true;
            for fi in 0..app.current_hive().frames.len() {
                app.current_hive_mut().selected_frame = fi;
                app.extract_honey();
            }
            assert_eq!(app.current_apiary().stores.honey, 0);
            assert_eq!(app.current_hive().counts.food(), food);

            // Honey subsequently gathered into any variety remains ordinary crop.
            for kind in Honey::ALL {
                let h = app.current_hive_mut();
                h.frames[0].cells.fill(Cell::CappedHoney(CELL_UNITS));
                h.frames[0].honey_mix = Default::default();
                if let Some(species) = kind.species() {
                    let units = h.frames[0].cells.len() as f32 * CELL_UNITS;
                    h.frames[0].honey_mix.gain(
                        units,
                        crate::sim::interior::Gain::From(crate::pollen::Source::Flower(species)),
                    );
                }
                h.recount();
                h.selected_frame = 0;
                let honey = h.frame_honey(0);
                let before = app.wallet;
                let expected = (honey as f32 * app.market.comb * kind.price_mul()).round() as u64;
                app.sell_comb();
                assert_eq!(app.wallet, before + expected);
                app.sell_comb();
                assert_eq!(app.wallet, before + expected, "crop pays only once");
            }
        }
    }
}

#[test]
fn nursery_feed_and_purchased_equipment_survive_save_and_cancel_without_refund_profit() {
    for payment in [Payment::UpFront, Payment::OnCompletion] {
        let mut app = game();
        app.workforce.payment = payment;
        app.cursor = next_site(&app);
        app.buy_apiary();
        let bought = app.wallet;
        let food = app.current_hive().counts.food();
        app.queue_work(
            app.sel_apiary,
            0,
            Work::Install(records::Instrument::Probe { box_index: 0 }),
        );
        let bytes = app.encode_save().unwrap();
        app.apply_snapshot(App::decode_save(&bytes).unwrap());
        app.edit_work_queue(0, 0, None);
        app.edit_work_queue(0, 0, None);
        assert_eq!(app.wallet, bought);
        assert_eq!(app.current_hive().counts.food(), food);
        liquidate(&mut app);
        assert_eq!(app.wallet, bought);
    }
}

#[test]
fn default_feeding_orders_react_before_the_old_three_day_emergency() {
    for threshold in [3.0, StandingOrder::new(Rule::FeedLow).threshold] {
        let mut app = game();
        app.clock.tick = app.clock.next_sunrise();
        app.queue_work(0, 0, Work::Visit);
        app.edit_work_queue(0, 0, None);
        let mut snap = app.current_hive().snapshot(app.clock.tick);
        snap.food = snap.population * crate::sim::hive::FEED_PER_BEE_DAY * 8.0;
        let mut obs = crate::sim::Observation::default();
        obs.inspect(snap);
        let hive = app.current_hive().work_id;
        app.workforce.keepers[0].beliefs.push(Belief {
            apiary: 0,
            hive,
            obs,
            harvest_frames: Vec::new(),
        });
        app.workforce.keepers[0].orders.push(StandingOrder {
            threshold,
            ..StandingOrder::new(Rule::FeedLow)
        });
        let wallet = app.wallet;
        app.step_staff();
        if threshold == 3.0 {
            assert!(app.workforce.keepers[0].queue.is_empty());
        } else {
            assert_eq!(app.workforce.keepers[0].queue[0].work, Work::Feed);
            assert_eq!(app.wallet, wallet - FEED_COST);
        }
    }
}

#[test]
fn an_eight_hive_inspection_round_fits_between_default_stale_checks() {
    let mut app = game();
    app.current_hive_mut().queen.traits.temper = 0.0;
    let h = app.current_hive().clone();
    app.apiaries[0].hives.resize(8, h);
    app.clock.tick = app.clock.next_sunrise();
    let start = app.clock.tick;
    for hi in 0..8 {
        app.queue_work(0, hi, Work::Inspect);
    }
    let eta = app.work_eta(0).last().unwrap().1;
    assert!(eta - start < 3 * TICKS_PER_DAY);
    while app.clock.tick < eta + 32 {
        app.clock.advance();
        app.step_keepers();
    }
    assert_eq!(app.workforce.completed, 8);
    assert!(app.apiaries[0].hives.iter().all(|h| h.obs.last.is_some()));
    assert_eq!(app.wallet, STARTING_WALLET, "owner does not draw wages");
}

#[test]
fn gui_retail_rewards_packing_at_base_prices_without_changing_terminal_sales() {
    for kind in Honey::ALL {
        for enabled in [false, true] {
            let mut app = game();
            app.business_systems_enabled = enabled;
            app.current_apiary_mut()
                .stores
                .add_honey(kind, 3 * HONEY_PER_JAR);
            let before = app.wallet;
            app.buy_jars();
            app.pack_jars();
            assert_eq!(app.current_apiary().stores.packed_jars, 3);
            let packed = app.wallet;
            app.sell_packed_jars();
            let earned = app.wallet - packed;
            assert_eq!(
                earned,
                (3.0 * app.jar_sale_price() * kind.price_mul()).round() as u64
            );
            assert_eq!(app.current_apiary().stores.packed_jars, 0);
            if enabled {
                let comb =
                    (3.0 * HONEY_PER_JAR as f32 * app.market.comb * kind.price_mul()).round();
                let used_glass = 3.0 * JAR_PACK_COST as f32 / JAR_PACK as f32;
                assert!(earned as f32 - used_glass > comb);
            } else {
                assert_eq!(
                    app.wallet,
                    before - JAR_PACK_COST
                        + (3.0 * app.market.jar * kind.price_mul()).round() as u64
                );
            }
        }
    }
}

#[test]
#[ignore = "deterministic cash/throughput scenario report, not a crop-yield prediction"]
fn balance_scenario_report() {
    for seed in [1, 7, 42, 100] {
        let mut old = App::with_seed_map(seed, MapKind::Procedural { w: 64, h: 64 });
        let pos = next_site(&old);
        // Replay the pre-balance purchase's constructor with the same world/RNG.
        let h = Hive::new(pos, old.clock.tick, &mut old.rng);
        let sale = |factor: f32| -> u64 {
            (0..h.frames.len())
                .map(|fi| {
                    (h.frame_honey(fi) as f32
                        * old.market.comb
                        * factor
                        * h.frame_variety(fi).price_mul())
                    .round() as u64
                })
                .sum()
        };
        let mut new = App::with_seed_map(seed, MapKind::Procedural { w: 64, h: 64 });
        new.cursor = pos;
        new.buy_apiary();
        let before = new.wallet;
        liquidate(&mut new);
        println!(
            "purchase seed {seed}: old $250 -> ${}/${}/${} low/base/high comb; new ${APIARY_COST} -> ${}, {} retained feed",
            sale(1.0 - MARKET_SPREAD),
            sale(1.0),
            sale(1.0 + MARKET_SPREAD),
            new.wallet - before,
            crate::units::honey_mass(new.current_hive().counts.food() as f32)
        );
    }
    let mut app = game();
    app.business_systems_enabled = true;
    app.clock.tick = app.clock.next_sunrise();
    app.current_hive_mut().queen.traits.temper = 0.0;
    let h = app.current_hive().clone();
    app.apiaries[0].hives.resize(8, h);
    for skill in [Skill::Junior, Skill::Experienced, Skill::Expert] {
        app.workforce.keepers[0].skill = skill;
        for hi in 0..8 {
            app.queue_work(0, hi, Work::Inspect);
        }
        let eta = app.work_eta(0).last().unwrap().1;
        let mut old_end = app.clock.tick;
        for _ in 0..8 {
            old_end = wild::daylight_span(
                old_end,
                (TICKS_PER_DAY as f32 / 2.0 * skill.duration_factor()).ceil() as u64,
            )
            .1;
        }
        println!(
            "{skill:?}: 8 full inspections {:.3} -> {:.3} elapsed game-days; wage ${}/day",
            (old_end - app.clock.tick) as f32 / TICKS_PER_DAY as f32,
            (eta - app.clock.tick) as f32 / TICKS_PER_DAY as f32,
            skill.wage()
        );
        while !app.workforce.keepers[0].queue.is_empty() {
            app.edit_work_queue(0, 0, None);
        }
    }
    for tiles in [10, 100, 500] {
        println!(
            "{tiles} hex drive: {:.2} game-hours one way",
            App::keeper_drive_ticks((0, 0), (tiles, 0)) as f32 * 24.0 / TICKS_PER_DAY as f32
        );
    }
    for (yards, hives, staff) in [(1, 1, 0), (1, 8, 1), (2, 16, 2)] {
        let capital = yards * (APIARY_COST + EXTRACTOR_COST)
            + (hives - yards) * (NUC_COST + KIT_COST[0])
            + hives * BOX_COST[0];
        let overhead = 4 * (yards * SITE_FEE + hives * HIVE_LEVY)
            + DAYS_PER_YEAR * staff * Skill::Experienced.wage();
        let sensors = yards * records::Instrument::Gateway.cost()
            + hives
                * (records::Instrument::Scale.cost()
                    + records::Instrument::Counter.cost()
                    + 2 * records::Instrument::Probe { box_index: 0 }.cost()
                    + records::Instrument::Acoustic.cost())
            + records::RECORD_KEEPING_COST;
        let optional_upkeep = DAYS_PER_YEAR * yards * records::GATEWAY_DAILY_COST
            + 12 * records::SEASONAL_FORECAST_COST;
        println!(
            "{yards} yards/{hives} two-box colonies/{staff} staff: capital ${capital}, annual overhead ${overhead}; all instruments+records ${sensors}, gateway+monthly forecasts ${optional_upkeep}/year"
        );
    }
    let mut acoustic_days = 0;
    for hive in &mut app.apiaries[0].hives {
        hive.obs.acoustic = true;
        for frame in &mut hive.frames {
            frame.cells.fill(Cell::Comb);
        }
        hive.recount();
        for day in 0..DAYS_PER_YEAR {
            hive.collect_instruments(day * TICKS_PER_DAY, true);
            let reading = hive.obs.acoustic_reading.unwrap();
            acoustic_days += u32::from(reading.queenless || reading.swarm_risk);
        }
    }
    println!("8 queenright, uncrowded colonies: {acoustic_days} acoustic-warning colony-days/year");
    for reputation in [0, 5, 20, 100] {
        app.business.reputation = reputation;
        app.business.offer_round = None;
        app.refresh_contracts();
        let c = app
            .business
            .contracts
            .iter()
            .rev()
            .find(|c| {
                matches!(
                    c.kind,
                    business::ContractKind::Honey {
                        variety: Honey::Blend,
                        ..
                    }
                )
            })
            .unwrap();
        println!(
            "reputation {reputation}: {} -> ${}",
            c.description(),
            c.reward
        );
    }
    for reputation in [0, 100] {
        app.business.reputation = reputation;
        app.retail = 0.0;
        app.business.jars_sold = 0;
        app.current_apiary_mut().stores = Stores::default();
        app.current_apiary_mut()
            .stores
            .add_jars(Honey::Blend, 10_000);
        let before = app.wallet;
        for _ in 0..DAYS_PER_YEAR {
            app.sell_packed_jars();
        }
        let jars = app.business.jars_sold;
        println!(
            "rep {reputation}: stocked retail year {jars} jars, gross ${}, jar costs ${:.1}, final demand {:.2}/day",
            app.wallet - before,
            jars as f32 * JAR_PACK_COST as f32 / JAR_PACK as f32,
            app.retail_demand()
        );
    }
}

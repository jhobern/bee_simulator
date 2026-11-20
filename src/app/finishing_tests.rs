use super::*;
use crate::sim::observation::Estimate;
use keepers::Work;
use staff::{Rule, StandingOrder};

#[test]
#[ignore = "two-year live-world finishing report; run with --release --nocapture"]
fn multi_season_finishing_report() {
    for (seed, colonies, staff) in [(42, 1, false), (7, 4, true)] {
        let mut app = App::with_seed_map(seed, MapKind::Procedural { w: 64, h: 64 });
        app.business_systems_enabled = true;
        app.speed = Speed::X256;
        app.watched = Some(Vec::new());
        app.wallet = 10_000;
        app.buy_record_keeping();
        app.buy_queen_rearing();
        let template = app.current_hive().clone();
        app.apiaries[0].hives.resize(colonies, template);
        app.apiaries[0].stores.jars = 1000;
        app.apiaries[0].stores.boxes[0] = 12;
        app.apiaries[0].stores.extractor = true;
        if staff {
            let id = app.staff_candidates()[0].id;
            app.hire_keeper(id);
        }
        for ki in 0..app.workforce.keepers.len() {
            app.workforce.selected = ki;
            app.workforce.keepers[ki].orders = [
                Rule::FeedLow,
                Rule::InspectStale,
                Rule::AddSuper,
                Rule::Harvest,
            ]
            .into_iter()
            .map(StandingOrder::new)
            .collect();
            for hi in 0..colonies {
                app.queue_work(0, hi, Work::Inspect);
            }
        }
        app.workforce.selected = 0;
        app.queue_work(0, 0, Work::Install(records::Instrument::Gateway));
        for hi in 0..colonies {
            for instrument in [
                records::Instrument::Scale,
                records::Instrument::Acoustic,
                records::Instrument::Probe { box_index: 0 },
            ] {
                app.queue_work(0, hi, Work::Install(instrument));
            }
        }
        let mut forecasts: Vec<(u64, Estimate)> = Vec::new();
        let mut forecasts_scored = 0;
        let mut forecasts_covered = 0;
        let mut acoustic_days = 0;
        let mut queenright_warning_days = 0;
        let mut offered = std::collections::BTreeSet::new();
        let mut queens_for_sale = 0;
        let mut brood_samples = 0;
        let mut brood_covered = 0;
        for day in 0..2 * DAYS_PER_YEAR {
            if app.workforce.breeding.batches.is_empty()
                && let Some((hi, h)) = app.apiaries[0]
                    .hives
                    .iter()
                    .enumerate()
                    .find(|(_, h)| !h.is_dead() && !h.is_queenless() && h.counts.eggs > 0)
            {
                let mother = h.queen.id;
                app.queue_work(0, hi, Work::RearQueens { mother });
            }
            let queens: Vec<_> = app
                .workforce
                .breeding
                .queens
                .iter()
                .map(|q| q.queen.id)
                .collect();
            for queen in queens {
                app.queue_work(0, 0, Work::SellRearedQueen { queen });
                queens_for_sale += 1;
            }
            for _ in 0..TICKS_PER_DAY {
                app.tick();
            }
            for contract in &app.business.contracts {
                offered.insert(contract.id);
            }
            for h in &app.apiaries[0].hives {
                if h.is_dead() {
                    continue;
                }
                if let Some((_, estimate)) = forecasts.iter().find(|(id, _)| *id == h.work_id)
                    && let (Some(low), Some(high)) = (estimate.low(), estimate.high())
                {
                    forecasts_scored += 1;
                    forecasts_covered +=
                        u32::from((low..=high).contains(&(h.counts.food() as f32)));
                }
                if let Some(reading) = h.obs.acoustic_reading {
                    acoustic_days += 1;
                    queenright_warning_days += u32::from(reading.queenless && !h.is_queenless());
                }
                if let Some(reading) = h
                    .obs
                    .probes
                    .first()
                    .and_then(|p| p.as_ref())
                    .and_then(|p| p.reading)
                {
                    let estimate = reading.brood(app.clock.tick);
                    if let (Some(low), Some(high)) = (estimate.low(), estimate.high()) {
                        // A box probe is only a colony total in a one-box colony.
                        if h.boxes() == 1 {
                            brood_samples += 1;
                            brood_covered +=
                                u32::from((low..=high).contains(&h.snapshot(app.clock.tick).brood));
                        }
                    }
                }
                assert!(
                    h.obs
                        .forecast(app.clock.tick)
                        .food
                        .value()
                        .is_none_or(f32::is_finite)
                );
            }
            forecasts = app.apiaries[0]
                .hives
                .iter()
                .map(|h| {
                    (
                        h.work_id,
                        h.obs.forecast(app.clock.tick + TICKS_PER_DAY).food,
                    )
                })
                .collect();
            if (day + 1).is_multiple_of(DAYS_PER_YEAR) {
                println!(
                    "seed {seed}, {colonies} initial colonies, staff {staff}, year {}: live {}, wallet ${}, jars sold {}, completed {}, utilisation {:?}, staff skills {:?}, contracts seen {}, queens queued for sale {}, queenright acoustic warnings {queenright_warning_days}/{acoustic_days} colony-days, food projection coverage {forecasts_covered}/{forecasts_scored}, single-box brood coverage {brood_covered}/{brood_samples}",
                    (day + 1) / DAYS_PER_YEAR,
                    app.apiaries[0]
                        .hives
                        .iter()
                        .filter(|h| !h.is_dead())
                        .count(),
                    app.wallet,
                    app.business.jars_sold,
                    app.workforce.completed,
                    app.workforce
                        .keepers
                        .iter()
                        .map(|k| k.utilisation())
                        .collect::<Vec<_>>(),
                    app.workforce
                        .keepers
                        .iter()
                        .map(|k| k.skill)
                        .collect::<Vec<_>>(),
                    offered.len(),
                    queens_for_sale
                );
            }
        }
        assert!(app.workforce.completed > 0);
        let saved = App::decode_save(&app.encode_save().unwrap()).unwrap();
        assert_eq!(saved.clock.tick, app.clock.tick);
        assert_eq!(saved.wallet, app.wallet);
        assert_eq!(
            saved.workforce.breeding.batches.len(),
            app.workforce.breeding.batches.len()
        );
    }
}

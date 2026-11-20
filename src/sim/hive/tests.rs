use super::*;
use crate::sim::Honey;
use crate::sim::hive::interior_anim::COURT_FAR;
use crate::sim::interior::{FRAME_COLS, is_honey_frame};
use crate::sim::time::{Clock, RainKind};
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

fn draw_all_comb(hive: &mut Hive) {
    for f in &mut hive.frames {
        for c in &mut f.cells {
            *c = Cell::Comb;
        }
    }
    hive.recount();
}

#[test]
fn nursery_provisioning_preserves_food_brood_and_comb_without_saleable_stores() {
    for seed in [1, 7, 42, 100] {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        let old = hive.clone();
        hive.provision_nursery_feed();
        assert_eq!(hive.counts.food(), old.counts.food());
        assert_eq!(hive.counts.drawn(), old.counts.drawn());
        assert_eq!(hive.counts.crop(), 0);
        for (frame, before) in hive.frames.iter().zip(&old.frames) {
            assert!(frame.honey_mix.is_empty());
            for (&cell, &was) in frame.cells.iter().zip(&before.cells) {
                if was.is_honey() || was.is_nectar() {
                    assert_eq!(cell, Cell::Syrup(was.amount()));
                } else {
                    assert_eq!(cell, was, "pollen and brood are not sacrificed");
                }
            }
        }
        let before = hive.counts.food();
        let mut clock = Clock { tick: 0 };
        for _ in 0..TICKS_PER_DAY {
            clock.advance();
            hive.economy_step(&clock, 20.0, &mut rng);
        }
        assert!(hive.counts.food() < before, "the nursery feed is eaten");
        assert_eq!(hive.counts.crop(), 0, "nursery syrup cannot ripen to honey");
        assert!(hive.population() > 0);
        assert!(hive.counts_exact());
    }
}

#[test]
fn nursery_fed_nuclei_ripen_and_sell_new_foraged_nectar_without_selling_feed() {
    let mut rng = StdRng::seed_from_u64(42);
    let mut hive = Hive::new_nucleus((10, 10), 0, &mut rng);
    let feed = hive.counts.syrup;
    let source = Some(pollen::Source::Flower(Honey::Clover.species().unwrap()));
    let delivered = (CELL_UNITS * 20.0) as u32;
    assert_eq!(hive.store(Resource::Nectar, delivered, source), delivered);
    assert_eq!(hive.counts.syrup, feed);
    assert_eq!(hive.counts.honey, 0);

    hive.ripen(delivered as f32);
    hive.cap_honey(delivered as f32);
    assert_eq!(hive.counts.honey, delivered);
    assert_eq!(hive.counts.syrup, feed);
    for extract in [false, true] {
        let mut harvested = hive.clone();
        let mut crop = 0;
        for fi in 0..harvested.frames.len() {
            if harvested.frame_honey(fi) > 0 {
                assert_eq!(harvested.frame_variety(fi), Honey::Clover);
            }
            crop += if extract {
                harvested.extract_frame(fi)
            } else {
                harvested.sell_comb_frame(fi)
            };
        }
        assert_eq!(crop, delivered);
        assert_eq!(harvested.counts.crop(), 0);
        assert_eq!(harvested.counts.syrup, feed);
        assert!(harvested.counts_exact());
    }
}

#[test]
fn nectar_overflows_into_spare_comb_when_honey_frames_are_full() {
    let mut rng = StdRng::seed_from_u64(1);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    // Pack every honey-role frame solid with nectar, leaving spare comb only
    // on the brood/pollen frames.
    for fi in 0..hive.frames.len() {
        if is_honey_frame(fi) {
            for c in &mut hive.frames[fi].cells {
                *c = Cell::Nectar(CELL_UNITS);
            }
        }
    }
    hive.recount();
    assert!(
        hive.honey_store_order()
            .iter()
            .all(|&fi| hive.fillable_nectar_cell(fi).is_none()),
        "the honey frames should be full for this test"
    );

    let non_honey_nectar = |h: &Hive| -> usize {
        (0..h.frames.len())
            .filter(|&fi| !is_honey_frame(fi))
            .map(|fi| h.frames[fi].count(|c| c.is_nectar()))
            .sum()
    };
    let before = non_honey_nectar(&hive);
    assert!(
        hive.store_unit(Resource::Nectar, None),
        "overflow should find spare comb elsewhere"
    );
    assert_eq!(
        non_honey_nectar(&hive),
        before + 1,
        "overflow nectar should land in a non-honey frame"
    );
}

#[test]
fn strong_queen_spreads_brood_across_frames_with_pollen_around_it() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    // A deep pollen reserve on the outermost frames feeds the nurses while
    // she lays; it sits well outside the brood so it never confuses the
    // band-placement check below.
    for &fi in &[0usize, 7] {
        for c in &mut hive.frames[fi].cells {
            *c = Cell::Pollen(CELL_UNITS);
        }
    }
    hive.recount();

    // Lay a strong season's worth of brood, one egg at a time.
    let mut laid = 0;
    for _ in 0..500 {
        if hive.lay_egg() {
            laid += 1;
        }
    }
    assert!(
        laid > 300,
        "the queen should keep laying, not stall: {laid}"
    );

    // The brood ball must bulge across four or more frames — including the
    // frames that flank the middle pair — instead of packing only the two
    // central frames.
    let brood_frames: Vec<usize> = (0..hive.frames.len())
        .filter(|&fi| hive.frames[fi].count(|c| c.is_brood()) > 0)
        .collect();
    assert!(
        brood_frames.len() >= 4,
        "brood should span 4+ frames, got {brood_frames:?}"
    );
    for fi in [2usize, 3, 4, 5] {
        assert!(
            hive.frames[fi].count(|c| c.is_brood()) > 0,
            "frame {fi} should hold brood, got {brood_frames:?}"
        );
    }

    // Pollen deliveries must wrap the ball: every stored pollen cell sits at
    // or beyond the brood's outer radius, never inside the laying core.
    let r = hive.brood_radius();
    hive.store(Resource::Pollen, 120, None);
    for fi in 0..hive.frames.len() {
        let rows = hive.frames[fi].rows;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if hive.frames[fi].get(x, y).is_pollen() {
                    assert!(
                        hive.nest_dist(fi, x, y) >= r - 1.0,
                        "pollen at ({fi},{x},{y}) invaded the brood ball (r={r})"
                    );
                }
            }
        }
    }
}

#[test]
fn a_forager_load_of_pollen_only_part_fills_a_cell() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);

    // One forager comes home with a full load. Pollen is rammed in, not poured,
    // so her load should part-fill a single cell rather than finish it — a cell
    // is the work of several trips.
    let load = 5;
    hive.store(Resource::Pollen, load, None);
    let cells: Vec<Cell> = hive
        .frames
        .iter()
        .flat_map(|f| f.cells.iter().copied())
        .filter(|c| c.is_pollen_store())
        .collect();
    assert_eq!(cells.len(), 1, "a load should go into one cell: {cells:?}");
    assert_eq!(cells[0].amount(), load as f32);
    assert!(
        cells[0].fill_frac() < 0.5,
        "one load should not come close to filling a cell: {:.2}",
        cells[0].fill_frac()
    );

    // Keep delivering and that same cell fills before a second is opened.
    let loads = (POLLEN_CELL_UNITS / load as f32).ceil() as u32;
    for _ in 1..loads {
        hive.store(Resource::Pollen, load, None);
    }
    let full = hive
        .frames
        .iter()
        .flat_map(|f| f.cells.iter().copied())
        .filter(|c| c.amount() >= POLLEN_CELL_UNITS - 0.5)
        .count();
    assert_eq!(full, 1, "{loads} loads should pack exactly one cell full");
}

#[test]
fn packed_pollen_cures_into_bee_bread_and_nurses_eat_that_first() {
    let mut rng = StdRng::seed_from_u64(12);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    // One cell packed full and one only part worked, with honey on hand for
    // the glaze the house bees seal a cured cell with.
    hive.frames[2].set(0, 0, Cell::Pollen(POLLEN_CELL_UNITS));
    hive.frames[2].set(1, 0, Cell::Pollen(4.0));
    hive.frames[0].set(0, 0, Cell::CappedHoney(CELL_UNITS));
    hive.recount();
    let food_before = hive.counts.food();

    let spent = hive.cure_bee_bread(POLLEN_CELL_UNITS * 4.0);
    assert!(spent > 0.0, "a packed cell should be worth curing");
    assert!(
        hive.frames[2].get(0, 0).is_bee_bread(),
        "the packed cell should cure: {:?}",
        hive.frames[2].get(0, 0)
    );
    assert!(
        hive.frames[2].get(1, 0).is_pollen(),
        "a cell still being filled is left raw: {:?}",
        hive.frames[2].get(1, 0)
    );
    assert_eq!(hive.counts.bread, POLLEN_CELL_UNITS as u32);
    assert!(
        hive.counts.food() < food_before,
        "curing should cost the honey glazed over the cell"
    );
    // Curing moves pollen between forms; it never creates or destroys any.
    let pollen = hive.counts.pollen;
    hive.recount();
    assert_eq!(hive.counts.pollen, pollen);

    // Nurses draw on the cured cell while any of it is left, and only then on
    // the raw pollen beside it.
    for _ in 0..POLLEN_CELL_UNITS as u32 {
        assert!(hive.take_pollen());
    }
    assert!(
        hive.frames[2].get(0, 0).is_comb(),
        "the cured cell is emptied first"
    );
    assert_eq!(
        hive.frames[2].get(1, 0).amount(),
        4.0,
        "the raw cell is untouched"
    );
    assert!(hive.take_pollen());
    assert_eq!(
        hive.frames[2].get(1, 0).amount(),
        3.0,
        "then the raw pollen goes"
    );
}

#[test]
fn store_unit_reports_full_only_when_no_comb_remains_anywhere() {
    let mut rng = StdRng::seed_from_u64(2);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    for f in &mut hive.frames {
        for c in &mut f.cells {
            *c = Cell::Nectar(CELL_UNITS);
        }
    }
    hive.recount();
    assert!(
        !hive.store_unit(Resource::Nectar, None),
        "a genuinely full hive should refuse the deposit"
    );
}

#[test]
fn a_super_is_drawn_before_the_brood_box_flanks_are_finished() {
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box());
    for f in &mut hive.frames {
        f.cells.fill(Cell::Bare);
    }
    hive.recount();
    while hive.box_drawn_frac(0) < 0.8 {
        assert!(hive.build_one());
    }
    let super_drawn: usize = hive.frames[FRAMES_PER_BOX..]
        .iter()
        .map(|f| f.count(|c| !c.is_bare()))
        .sum();
    assert!(
        super_drawn > 0,
        "builders should move up into the super rather than finish the brood box first"
    );
    let flank_bare = hive.frames[0].count(|c| c.is_bare()) + hive.frames[7].count(|c| c.is_bare());
    assert!(
        flank_bare > 0,
        "the brood box's outer frames should still be unfinished"
    );
}

#[test]
fn house_bees_carry_nectar_off_the_brood_frames() {
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box());
    for f in &mut hive.frames {
        f.cells.fill(Cell::Comb);
    }
    for &fi in &BROOD_FRAMES {
        hive.frames[fi].cells.fill(Cell::Nectar(CELL_UNITS));
    }
    hive.recount();
    let before = hive.counts.nectar;
    let moved = hive.clear_brood_nectar(CELL_UNITS as u32 * 10);
    assert_eq!(moved, CELL_UNITS as u32 * 10);
    assert_eq!(
        hive.counts.nectar, before,
        "moving nectar must not create or lose any"
    );
    let emptied: usize = BROOD_FRAMES
        .iter()
        .map(|&fi| hive.frames[fi].count(|c| c.is_comb()))
        .sum();
    assert_eq!(emptied, 10, "whole cells should be emptied for the queen");
    let upstairs: usize = hive
        .honey_store_order()
        .into_iter()
        .map(|fi| hive.frames[fi].count(|c| c.is_nectar()))
        .sum();
    assert!(upstairs > 0, "the nectar should land on the honey frames");

    // With nowhere upstairs to put it, the nectar stays where it is.
    for fi in hive.honey_store_order() {
        hive.frames[fi].cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.recount();
    assert_eq!(hive.clear_brood_nectar(100), 0);
}

#[test]
fn fresh_comb_only_grows_on_an_edge_or_against_existing_comb() {
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    // Start from a clean slate so only build_one's own choices populate the
    // comb (the seeded starting colony draws comb differently).
    for f in &mut hive.frames {
        for c in &mut f.cells {
            *c = Cell::Bare;
        }
    }
    hive.recount();

    // A totally bare frame must seed its first cell on the top bar.
    let (seed, _) = hive
        .build_target(3)
        .expect("a bare frame should be buildable");
    assert_eq!(
        seed.1, 0,
        "first comb {seed:?} should hang from the top bar"
    );

    // Draw a good chunk of comb, then confirm no cell ended up stranded in
    // open space: every drawn cell touches an edge or another drawn cell.
    for _ in 0..300 {
        if !hive.build_one() {
            break;
        }
    }
    for fi in 0..hive.frames.len() {
        let rows = hive.frames[fi].rows;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if hive.frames[fi].get(x, y).is_bare() {
                    continue;
                }
                let on_edge = x == 0 || y == 0 || x == FRAME_COLS - 1 || y == rows - 1;
                let mut touches = false;
                for (dx, dy) in [
                    (-1i32, 0i32),
                    (1, 0),
                    (0, -1),
                    (0, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (1, 1),
                ] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0
                        && ny >= 0
                        && (nx as usize) < FRAME_COLS
                        && (ny as usize) < rows
                        && !hive.frames[fi].get(nx as usize, ny as usize).is_bare()
                    {
                        touches = true;
                        break;
                    }
                }
                assert!(
                    on_edge || touches,
                    "drawn cell ({x},{y}) on frame {fi} is stranded with no support"
                );
            }
        }
    }
}

#[test]
fn an_empty_top_super_shows_no_transiting_foragers() {
    use crate::sim::Clock;
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box(), "should be able to stack a super");

    // View a frame in the empty top box (frames 8..16 are bare foundation).
    hive.selected_frame = 8;
    assert!(
        hive.frames[8].cells.iter().all(|c| c.is_bare()),
        "the fresh top super must start as bare comb"
    );
    hive.reset_interior_anim();

    // A bright midday so foraging traffic would be at full tilt if it ran.
    let clock = Clock { tick: 500 };
    let mut foragers = 0;
    for _ in 0..600 {
        hive.interior_step(&clock, 1.0, &mut rng);
        foragers += hive
            .hall_bees
            .iter()
            .filter(|b| matches!(b.job, HallJob::Deliver(_) | HallJob::Leaving))
            .count();
    }
    assert_eq!(
        foragers, 0,
        "an empty top super with nothing above it should have no foragers passing through"
    );
}

#[test]
fn a_congested_colony_throws_a_swarm_then_waits_out_the_cooldown() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((10, 10), 0, &mut rng);

    // Pack the comb solid (used ~= drawn, plenty of honey) and crowd the box
    // with bees, all young enough to still be alive well past the cooldown.
    for f in &mut hive.frames {
        for c in &mut f.cells {
            *c = Cell::Honey(CELL_UNITS);
        }
    }
    hive.recount();
    let template = hive.bees[0];
    // Fill-solid comb leaves the queen no room to lay (honey-bound); now
    // crowd the cavity past its per-box density threshold so the colony is
    // both congested and honey-bound. The threshold tracks MAX_POP/MAX_BOXES
    // so this stays correct if the simulation is rescaled.
    let per_box = MAX_POP as f32 / MAX_BOXES as f32;
    let crowd = (hive.boxes() as f32 * per_box * SWARM_CROWD_FRAC) as usize + 16;
    while hive.bees.len() < crowd {
        let mut b = template;
        b.born = 0;
        b.dies = 30_000;
        hive.bees.push(b);
    }
    for b in &mut hive.bees {
        b.dies = 30_000;
    }
    let before = hive.bees.len();
    let mother = hive.queen;

    // Six days in (past the 5-day cooldown, Spring) and on an economy tick.
    let clock = Clock {
        tick: 6 * TICKS_PER_DAY,
    };
    assert_eq!(clock.tick % ECON_INTERVAL, 0);
    assert!(hive.can_swarm(clock.tick, clock.season()));
    hive.economy_step(&clock, 20.0, &mut rng);

    assert_eq!(
        hive.swarms_issued, 1,
        "the congested colony should swarm once"
    );
    assert!(
        hive.bees.len() <= before / 2 + 1 && hive.bees.len() >= before / 2 - 5,
        "about half the colony should leave ({before} -> {})",
        hive.bees.len()
    );
    assert_eq!(hive.last_swarm, clock.tick);
    assert_eq!(
        hive.queen,
        mother.daughter(clock.tick, hive.drones.traits),
        "the old queen left with the swarm, and a daughter of hers took over"
    );
    assert_eq!(
        hive.swarm_out,
        Some((before - hive.bees.len(), mother)),
        "the swarm is handed out to hang near the yard, with the old queen"
    );
    assert!(hive.log.iter().any(|entry| entry.text
        == format!(
            "Swarm issued \u{2014} {} bees left with the queen",
            crate::units::bee_count((before - hive.bees.len()) as f32)
        )));

    // Immediately afterwards the cooldown blocks a second split.
    let pop_after = hive.bees.len();
    let clock2 = Clock {
        tick: 6 * TICKS_PER_DAY + ECON_INTERVAL,
    };
    assert!(!hive.can_swarm(clock2.tick, clock2.season()));
    hive.economy_step(&clock2, 20.0, &mut rng);
    assert_eq!(
        hive.swarms_issued, 1,
        "cooldown must prevent an instant re-swarm"
    );
    assert!(
        hive.bees.len() <= pop_after,
        "no further swarm-driven loss during the cooldown"
    );
}

#[test]
fn forage_split_steers_toward_whichever_store_is_short() {
    let mut rng = StdRng::seed_from_u64(31);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    let season = Season::Spring;
    hive.settings.get_mut(season).pollen_ratio = 0.4;

    // Give the colony a modest, known adult population.
    hive.bees.truncate(50);

    // 1. Both stores equally well-buffered relative to their targets: the
    //    slider is followed as-is (drive ~ 0).
    //
    //    The two buffers are worked out from the colony's own daily burn rather
    //    than written in as numbers, so "balanced" stays balanced if the
    //    appetite constants are ever retuned — hard-coding them meant this test
    //    quietly started asserting something else the moment they moved.
    hive.counts.larvae = 30;
    let (pop, larvae) = (hive.bees.len() as f32, 30.0f32);
    let pollen_target =
        (larvae * NURSE_POLLEN_PER_LARVA_DAY + pop * ADULT_POLLEN_PER_BEE_DAY) * POLLEN_TARGET_DAYS;
    let food_target =
        (pop * FEED_PER_BEE_DAY + larvae * NURSE_HONEY_PER_LARVA_DAY) * FOOD_TARGET_DAYS;
    // Stock both to the same multiple of their own target.
    let buffer = 3.0f32;
    hive.counts.pollen = (pollen_target * buffer).round() as u32;
    let food = (food_target * buffer).round() as u32;
    hive.counts.nectar = food / 2;
    hive.counts.honey = food - food / 2;
    let balanced = hive.effective_pollen_ratio(season);
    assert!(
        (balanced - 0.4).abs() < 0.05,
        "a balanced colony should sit near the slider ({balanced})"
    );

    // 2. Pollen-starved with hungry larvae: the split swings toward pollen.
    hive.counts.larvae = 120;
    hive.counts.pollen = 0;
    hive.counts.nectar = 500;
    hive.counts.honey = 500;
    let starved = hive.effective_pollen_ratio(season);
    assert!(
        starved > 0.7,
        "a pollen shortage with brood should recruit hard for pollen ({starved})"
    );

    // 3. Food drawdown, no brood: the split swings toward nectar.
    hive.counts.larvae = 0;
    hive.counts.pollen = 400;
    hive.counts.nectar = 0;
    hive.counts.honey = 0;
    let hungry = hive.effective_pollen_ratio(season);
    assert!(
        hungry < 0.4,
        "a food drawdown should recruit more nectar foragers ({hungry})"
    );

    // 4. Pollen in heavy surplus while food is merely comfortable: pollen
    //    collection is throttled *below* the slider even though food isn't
    //    short — this is what stops the comb filling up with beebread.
    hive.bees.truncate(50);
    while hive.bees.len() < 150 {
        let b = hive.bees[0];
        hive.bees.push(b);
    }
    hive.counts.larvae = 10;
    hive.counts.pollen = 2000;
    hive.counts.nectar = 750;
    hive.counts.honey = 750;
    let flooded = hive.effective_pollen_ratio(season);
    assert!(
        flooded < 0.25,
        "a pollen surplus should back pollen foraging well off the slider ({flooded})"
    );
}

#[test]
fn advertised_patches_recruit_more_foragers() {
    use crate::sim::world::{FlowerPatch, Terrain, World};
    let mut rng = StdRng::seed_from_u64(77);
    let mut hive = Hive::new((11, 11), 0, &mut rng);

    // A bare 11x11 grass world with two nectar patches placed the *same*
    // distance either side of the forager's start, so the only thing that
    // can tilt the choice is the waggle-dance advertising.
    let nectar_patch = || FlowerPatch {
        species: crate::sim::flora::Species::WhiteClover,
        density: 1.0,
        pollen_ratio: 0.0,
        nectar: 100.0,
        max_nectar: 100.0,
        pollen: 0.0,
        max_pollen: 0.0,
        color: (240, 220, 90),
        regrowing: true,
        forced_bloom: false,
    };
    let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
    world.hive_pos = (5, 5);
    world.seed = 0;
    world.set_all_explored(true);
    let advertised = (1, 5);
    let plain = (9, 5);
    world.set_flowers(advertised.0, advertised.1, nectar_patch());
    world.set_flowers(plain.0, plain.1, nectar_patch());
    hive.learn_flowers(&world, &[advertised, plain]);

    let from = Vec2::from((5, 5));
    assert!(
        (from.dist(Vec2::from(advertised)) - from.dist(Vec2::from(plain))).abs() < 1e-3,
        "both patches must be equidistant for a fair test"
    );

    let sample = |hive: &Hive, rng: &mut StdRng| -> (u32, u32) {
        let (mut adv, mut pln) = (0u32, 0u32);
        for _ in 0..4000 {
            if let Some((tile, _)) = hive.choose_flower(from, false, 100.0, rng) {
                if tile == advertised {
                    adv += 1;
                } else if tile == plain {
                    pln += 1;
                }
            }
        }
        (adv, pln)
    };

    // With no advertising the two patches are picked about equally often.
    let (adv0, pln0) = sample(&hive, &mut rng);
    let ratio0 = adv0 as f32 / (pln0.max(1)) as f32;
    assert!(
        (0.8..1.25).contains(&ratio0),
        "without a dance the equidistant patches should tie ({adv0} vs {pln0})"
    );

    // Dance the near-left patch right up: it should now draw a clear crowd.
    hive.flower_ads.insert(advertised, WAGGLE_MAX);
    let (adv1, pln1) = sample(&hive, &mut rng);
    assert!(
        adv1 > pln1 * 2,
        "a fully-advertised patch should recruit far more foragers ({adv1} vs {pln1})"
    );
}

#[test]
fn removing_a_box_prunes_stale_frame_references() {
    let mut rng = StdRng::seed_from_u64(9);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box(), "should be able to add a super");
    let top = hive.frames.len() - 1; // a frame up in the fresh top box

    // Park interior state up on the box we're about to remove: a resident
    // bee that wandered up there, a pending build spot, and the queen.
    hive.hall_bees
        .push(HallBee::new(top, (5.0, 3.0), (6.0, 4.0), 0, HallJob::Resident).holding(100));
    hive.work_spots.push(WorkSpot {
        frame: top,
        idx: 0,
        display: Cell::Comb,
        reveal_at: 100,
    });
    hive.queen_frame = top;

    assert!(hive.remove_box(), "an empty super should remove cleanly");
    let last = hive.frames.len() - 1;
    assert!(
        hive.hall_bees.iter().all(|b| b.frame <= last),
        "no interior bee may point at the removed box"
    );
    assert!(
        hive.work_spots.iter().all(|w| w.frame <= last),
        "no work spot may point at the removed box"
    );
    assert!(
        hive.queen_frame <= last,
        "the queen must be pulled back in range"
    );

    // Drive the interior animation, the path that used to panic on a stale
    // frame index, to prove it now runs cleanly.
    let clock = Clock::new();
    for _ in 0..80 {
        hive.interior_step(&clock, 1.0, &mut rng);
    }
}

#[test]
fn better_box_insulation_saves_winter_honey() {
    use crate::sim::Clock;
    // Burn honey through a hard, sustained frost with a second super whose
    // material is the only thing that varies between runs. A better-
    // insulating super leaks less airspace heat, so the colony should have
    // to metabolise less honey to stay warm.
    let honey_burned = |mat: Material| -> u32 {
        let mut rng = StdRng::seed_from_u64(99);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        assert!(hive.add_box_of(true, mat), "should stack a second box");
        // Flood every cell with honey so adult feeding is the only sink,
        // and give the bees long lives so the population (and thus the
        // feeding rate) is identical between the two runs.
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Honey(CELL_UNITS);
            }
        }
        for b in &mut hive.bees {
            b.dies = 100_000_000;
        }
        hive.recount();
        let start = hive.counts.honey;
        let mut fe = StdRng::seed_from_u64(5);
        for step in 1..=1500u64 {
            let clock = Clock {
                tick: step * ECON_INTERVAL,
            };
            hive.economy_step(&clock, -5.0, &mut fe);
        }
        start - hive.counts.honey
    };

    let pine = honey_burned(Material::Pine);
    let poly = honey_burned(Material::Poly);
    assert!(
        poly < pine,
        "a well-insulated poly super should burn less winter honey than pine ({poly} vs {pine})"
    );
}

#[test]
fn better_envelope_saves_winter_honey() {
    use crate::sim::Clock;
    // Same setup as the box-insulation test, but here the only thing that
    // varies is the floor + lid (the hive's thermal envelope). A poly
    // envelope holds heat in, so the cluster burns less honey to stay warm.
    let honey_burned = |floor: Material, lid: Material| -> u32 {
        let mut rng = StdRng::seed_from_u64(99);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        hive.floor = floor;
        hive.lid = lid;
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Honey(CELL_UNITS);
            }
        }
        for b in &mut hive.bees {
            b.dies = 100_000_000;
        }
        hive.recount();
        let start = hive.counts.honey;
        let mut fe = StdRng::seed_from_u64(5);
        for step in 1..=1500u64 {
            let clock = Clock {
                tick: step * ECON_INTERVAL,
            };
            hive.economy_step(&clock, -5.0, &mut fe);
        }
        start - hive.counts.honey
    };

    let pine = honey_burned(Material::Pine, Material::Pine);
    let poly = honey_burned(Material::Poly, Material::Poly);
    assert!(
        poly < pine,
        "a poly floor+lid should burn less winter honey than pine ({poly} vs {pine})"
    );
}

#[test]
fn adding_a_box_records_its_material() {
    let mut rng = StdRng::seed_from_u64(4);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert_eq!(hive.box_material(0), Material::Pine, "starter box is pine");
    assert!(hive.add_box_of(true, Material::Cedar));
    assert!(hive.add_box_of(false, Material::Poly));
    assert_eq!(hive.box_material(1), Material::Cedar);
    assert_eq!(hive.box_material(2), Material::Poly);
    // Removing the top box drops its material record with it.
    assert!(hive.remove_box());
    assert_eq!(hive.boxes(), 2);
    assert_eq!(hive.box_material(1), Material::Cedar);
}

/// Opening the hive must not set the whole crowd walking at once.
///
/// The hall is wiped on entry and refilled in a single tick. Bees that refilled
/// it by *walking* somewhere all set off on the same tick, so every time the
/// view was opened the entire colony slid off together to its first
/// destination. A hive has been running for weeks before you lift the lid; the
/// crowd it shows should already be under way.
#[test]
fn opening_the_hive_does_not_set_the_whole_crowd_walking_at_once() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };

    hive.reset_interior_anim();
    hive.interior_step(&clock, 1.0, &mut rng);

    let residents: Vec<_> = hive
        .hall_bees
        .iter()
        // The queen's court is the one thing that *should* be walking on the
        // opening tick: a handful of bees are called up out of the crowd and
        // step over to her. They are a dozen bees, not the colony.
        .filter(|b| b.job == HallJob::Resident && b.chore != Chore::Attend)
        .collect();
    assert!(
        residents.len() > 20,
        "the hall should fill at once: {}",
        residents.len()
    );
    let walking = residents.iter().filter(|b| b.arrive > clock.tick).count();
    assert_eq!(
        walking,
        0,
        "{walking} of {} bees set off the instant the view opened",
        residents.len()
    );

    // And they do not all then set off together either: their first dwells are
    // staggered, so the crowd breaks up rather than moving as one animal.
    let mut starts: Vec<u64> = residents.iter().map(|b| b.until).collect();
    starts.sort_unstable();
    let spread = starts[starts.len() - 1] - starts[0];
    assert!(
        spread > 10,
        "every bee moves off at once: {spread} ticks of spread"
    );
}

/// The same promise, on a colony big enough for the opening fill to have been
/// rationed.
///
/// The hall used to be stocked at a fixed number of bees per tick. A new hive
/// has fewer residents than that cap, so the test above never reached it and
/// the fill looked atomic. A real colony has thousands: only the first batch
/// settled straight onto its spot and every batch after it took the
/// walk-on-from-the-edge path, so opening a populous hive showed a nearly
/// empty comb that then filled from all four sides over a second or two.
#[test]
fn opening_a_populous_hive_fills_the_comb_in_one_tick() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);

    // A strong colony, all of it at home, so the hall wants far more bees than
    // the old per-tick ration allowed.
    let resting = Bee {
        pos: Vec2::from((5, 5)),
        state: BeeState::InHive { until: 1_000_000 },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 1_000_000,
        news: None,
        winter: false,
    };
    hive.bees.clear();
    for _ in 0..1500 {
        hive.bees.push(resting);
    }
    assert_eq!(
        hive.bees_foraging(),
        0,
        "the whole colony should be at home"
    );

    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    hive.reset_interior_anim();
    hive.interior_step(&clock, 1.0, &mut rng);

    let residents: Vec<_> = hive
        .hall_bees
        .iter()
        .filter(|b| b.job == HallJob::Resident && b.chore != Chore::Attend)
        .collect();
    assert!(
        residents.len() > 1_000,
        "the hall should be stocked on the opening tick, got {}",
        residents.len()
    );
    let walking = residents.iter().filter(|b| b.arrive > clock.tick).count();
    assert_eq!(
        walking,
        0,
        "{walking} of {} bees walked in from the edges when the view opened",
        residents.len()
    );
}

/// The queen's court is already around her when the view opens.
///
/// The court forms by calling up whichever residents are within `COURT_CALL`
/// (4 cells) and walking them to a station at `COURT_NEAR..COURT_FAR` (0.75 to
/// 1.7 cells) at `COURT_PACE` — 2.6x their own speed. That is right for a queen
/// on the move, and wrong on the tick the hive is opened: a ring of bees up to
/// four cells out was visibly rushing inward to close around her while the
/// player watched. A queen who has been laying for weeks already has her court.
#[test]
fn the_queens_court_is_formed_when_the_view_opens() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };

    hive.reset_interior_anim();
    hive.interior_step(&clock, 1.0, &mut rng);

    let (qf, q) = hive
        .queen_anim
        .at(clock.tick as f64)
        .expect("the queen should be placed on the opening tick");
    let court: Vec<_> = hive
        .hall_bees
        .iter()
        .filter(|b| b.chore == Chore::Attend && matches!(b.job, HallJob::Resident))
        .collect();
    assert!(!court.is_empty(), "the queen should have a court");

    let walking = court.iter().filter(|b| b.arrive > clock.tick).count();
    assert_eq!(
        walking,
        0,
        "{walking} of {} attendants were still walking in to the queen",
        court.len()
    );

    // And they are standing where a court stands, not out at the call radius
    // they were summoned from.
    for b in &court {
        assert_eq!(b.frame, qf, "an attendant should be on the queen's frame");
        let at = b.pos(clock.tick as f64);
        let d = (at.0 - q.0).hypot(at.1 - q.1);
        assert!(
            d <= COURT_FAR + 0.001,
            "an attendant stands {d:.2} cells from the queen, past the station ring"
        );
    }
}

/// A bee walks the way she is pointing. The sim works in plain comb cells and
/// each view applies its own aspect; when the sim baked one view's aspect into
/// the heading instead, bees crossed the honeycomb visibly askew to the way
/// they faced.
///
/// The queen's attendants are the deliberate exception and are left out here:
/// a court bee faces the queen she is tending rather than the way she last
/// stepped, which is the thing that makes a court read as a court. The views
/// take her facing from her drawn motion while she is actually moving, so she
/// still never walks sideways on screen.
#[test]
fn a_resident_walks_the_way_she_is_pointing() {
    let mut rng = StdRng::seed_from_u64(12);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();

    let mut checked = 0;
    for i in 0..400 {
        let clock = Clock { tick: base + i };
        hive.interior_step(&clock, 1.0, &mut rng);
        for b in &hive.hall_bees {
            if b.job != HallJob::Resident || b.chore == Chore::Attend || b.arrive <= b.depart {
                continue;
            }
            let (dx, dy) = (b.to.0 - b.from.0, b.to.1 - b.from.1);
            if dx.hypot(dy) < 0.2 {
                continue;
            }
            checked += 1;
            let want = dy.atan2(dx);
            let off = (b.heading - want + PI).rem_euclid(TAU) - PI;
            assert!(
                off.abs() < 1e-3,
                "she walks at {want} but points at {}: {off} off",
                b.heading
            );
        }
        if checked > 500 {
            break;
        }
    }
    assert!(
        checked > 100,
        "not enough walking bees were seen: {checked}"
    );
}

/// Bees stand apart. The comb is huge next to the crowd on it — hundreds of
/// cells per frame — but targets used to be picked blind, so by the birthday
/// paradox a good share of the hall ended up stacked in the same cell as
/// somebody else and the view looked like a handful of smudges rather than a
/// carpet of bees. They now look at a few spots and take the emptiest.
#[test]
fn bees_in_the_hall_keep_out_of_each_others_cells() {
    let mut rng = StdRng::seed_from_u64(13);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();
    for i in 0..200 {
        hive.interior_step(&Clock { tick: base + i }, 1.0, &mut rng);
    }

    // Count how many settled residents share a cell with another bee.
    let mut seen: std::collections::HashMap<(usize, i32, i32), u32> = Default::default();
    let mut total = 0;
    for b in &hive.hall_bees {
        if b.job != HallJob::Resident {
            continue;
        }
        total += 1;
        *seen
            .entry((b.frame, b.to.0.round() as i32, b.to.1.round() as i32))
            .or_default() += 1;
    }
    let crowded: u32 = seen.values().filter(|&&n| n > 1).sum();
    assert!(total > 50, "too few residents to judge: {total}");
    let share = crowded as f32 / total as f32;
    // Scattering this many bees over this much comb blind would leave about
    // 8% of them sharing a cell, so the bar is set below that: she has to be
    // actually looking where she puts her feet, not merely lucky.
    assert!(
        share < 0.08,
        "{crowded} of {total} bees are sitting on top of someone"
    );
}

/// Crossing to the next comb means vanishing out of the view, so it has to be
/// rare. It used to be anything but: every milling bee rolled for it each time
/// she re-targeted — roughly ten times per hundred ticks — so bees popped in
/// and out of existence constantly. Now only a bee who has walked out to the
/// end of the frame is in a position to cross, and even then she usually
/// doesn't.
#[test]
fn bees_rarely_leave_the_frame_they_are_on() {
    let mut rng = StdRng::seed_from_u64(14);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();
    hive.interior_step(&Clock { tick: base }, 1.0, &mut rng);

    let before: Vec<usize> = hive.hall_bees.iter().map(|b| b.frame).collect();
    let watched = before.len();

    let span = 300;
    for i in 1..=span {
        hive.interior_step(&Clock { tick: base + i }, 1.0, &mut rng);
        // The hall only ever grows here and new arrivals go on the end, so the
        // bees we are watching stay put in the list and keep their indices.
        assert!(
            hive.hall_bees.len() >= watched,
            "the hall was trimmed mid-run"
        );
    }

    let moved = (0..watched)
        .filter(|&i| hive.hall_bees[i].frame != before[i])
        .count();
    let share = moved as f32 / watched as f32;
    assert!(watched > 50, "too few bees to judge: {watched}");
    assert!(
        share < 0.10,
        "{moved} of {watched} bees changed frame in {span} ticks"
    );
}

/// A bee wearing full pollen baskets is making a claim about the cell she is
/// walking to. She used to be sent to the nearest *empty* cell and then set her
/// load down into it and leave it exactly as bare as she found it, over and
/// over, in plain view. A laden bee now either tops up a cell that already
/// holds her kind of store, or is one of the couriers who actually fills an
/// empty one — and in that case the cell is already filled in truth and is only
/// being held back from the player's eye until she arrives.
#[test]
fn a_laden_bee_never_walks_her_load_to_a_cell_that_stays_empty() {
    let mut rng = StdRng::seed_from_u64(15);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    // Give her somewhere to put it: stores of both kinds already on the comb.
    for f in 0..hive.frames.len() {
        let len = hive.frames[f].cells.len();
        for i in 0..60.min(len.saturating_sub(260)) {
            hive.frames[f].cells[120 + i] = Cell::Pollen(1.0);
            hive.frames[f].cells[200 + i] = Cell::Nectar(1.0);
        }
    }
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();

    let mut laden = 0;
    for i in 0..600 {
        hive.interior_step(&Clock { tick: base + i }, 1.0, &mut rng);
        for b in &hive.hall_bees {
            if b.load.is_none() || b.job == HallJob::Leaving {
                continue;
            }
            laden += 1;
            let (x, y) = (b.to.0 as usize, b.to.1 as usize);
            if x >= FRAME_COLS || y >= hive.frames[b.frame].rows {
                continue; // still down in the entrance approach
            }
            let cell = hive.frames[b.frame].get(x, y);
            assert!(
                !cell.is_comb() && !cell.is_bare(),
                "a laden bee is walking her load to {cell:?} at ({x}, {y})"
            );
        }
    }
    assert!(laden > 50, "no laden bees were seen at all: {laden}");
}

#[test]
fn active_recruitment_puts_on_a_waggle_dance() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    // Strongly advertise a rich patch — the trigger for recruitment dances.
    hive.flower_ads.insert((7, 5), WAGGLE_MAX);

    // Step the interior animation through midday; a dancer should appear.
    let base = TICKS_PER_DAY / 2;
    let mut danced = false;
    for i in 0..500 {
        let c = Clock { tick: base + i };
        hive.interior_step(&c, 1.0, &mut rng);
        if hive
            .hall_bees
            .iter()
            .any(|b| matches!(b.job, HallJob::Dancing { .. }))
        {
            danced = true;
            break;
        }
    }
    assert!(
        danced,
        "a strongly-advertised patch should trigger a visible waggle dance"
    );
    // She is dancing the patch that was advertised, not an arbitrary one.
    let dancer = *hive
        .hall_bees
        .iter()
        .find(|b| matches!(b.job, HallJob::Dancing { .. }))
        .unwrap();
    assert!(
        matches!(dancer.job, HallJob::Dancing { tile, .. } if tile == (7, 5)),
        "the dancer should carry the patch she is advertising"
    );
}

/// The waggle run's angle is the bearing of the flowers *from the sun*, taken
/// off straight up the comb. So the same patch is danced at a different angle
/// as the day wears on, and two patches on opposite sides of the hive are
/// danced half a turn apart.
#[test]
fn the_dance_points_at_the_flowers_relative_to_the_sun() {
    let hive = (100, 100);
    let wrap = |a: f32| (a + PI).rem_euclid(TAU) - PI;

    // With the sun due north, a patch due north of the hive is danced straight
    // up the comb; one due south, straight down.
    let north = Dance::new(hive, (100, 60), 0.0);
    assert!(wrap(north.angle).abs() < 0.01, "north: {}", north.angle);
    let south = Dance::new(hive, (100, 140), 0.0);
    assert!(
        (wrap(south.angle).abs() - PI).abs() < 0.01,
        "south: {}",
        south.angle
    );
    // East of the hive is a quarter turn clockwise of straight up.
    let east = Dance::new(hive, (140, 100), 0.0);
    assert!(
        (wrap(east.angle) - FRAC_PI_2).abs() < 0.05,
        "east: {}",
        east.angle
    );

    // Move the sun round to the east and the same northern patch is now danced
    // a quarter turn anticlockwise, because north is a quarter turn left of the
    // sun. This is the whole point of the dance.
    let later = Dance::new(hive, (100, 60), FRAC_PI_2);
    assert!(
        (wrap(later.angle) + FRAC_PI_2).abs() < 0.01,
        "sun moved: {}",
        later.angle
    );
}

/// The length of the waggle run carries the distance, so a far patch is danced
/// for longer than a near one, and a patch on the doorstep collapses into a
/// round dance with next to no run at all.
#[test]
fn the_dance_runs_longer_for_a_more_distant_patch() {
    let hive = (100, 100);
    let near = Dance::new(hive, (103, 100), 0.0);
    let far = Dance::new(hive, (140, 100), 0.0);
    assert!(
        far.run > near.run * 5.0,
        "a distant patch wants a much longer run: {} vs {}",
        far.run,
        near.run
    );
    assert!(near.run < 4.0, "a patch on the doorstep barely runs at all");

    // However long the run, the dance is a closed loop: she comes back to where
    // she started, ready to run it again.
    for d in [near, far] {
        let cycle = d.run + 7.0; // WAGGLE_RETURN
        let (x0, y0) = d.offset(0.0);
        let (x1, y1) = d.offset(cycle);
        assert!(
            (x1 - x0).hypot(y1 - y0) < 0.05,
            "the figure-eight should close: ({x0}, {y0}) vs ({x1}, {y1})"
        );
    }

    // And the run really does head off the way it says it does: halfway along
    // it, she is displaced up the comb for a dance angled straight up.
    let up = Dance::new(hive, (100, 40), 0.0);
    let (x, y) = up.offset(up.run * 0.5);
    assert!(y < -0.2, "a run straight up should carry her up: {y}");
    assert!(x.abs() < y.abs(), "and not far off to one side: {x}");
}

#[test]
fn colony_messages_log_events_and_banner_prioritises_alerts() {
    let mut rng = StdRng::seed_from_u64(1);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.log.clear();

    // Fleeting UI feedback banners but isn't kept in the history.
    hive.note(MsgLevel::Info, "picked up a frame");
    assert!(hive.log.is_empty(), "Info messages must not be logged");

    // Notices and alerts are recorded.
    hive.note(MsgLevel::Notice, "comb full");
    hive.note(MsgLevel::Alert, "starving");
    assert_eq!(hive.log.len(), 2);
    // Consecutive identical events collapse so a lasting condition logs once.
    hive.note(MsgLevel::Alert, "starving");
    assert_eq!(hive.log.len(), 2, "duplicate consecutive events collapse");

    // Within a tick (before the app drains it) a lesser message must not
    // bump a fresh alert off the banner.
    let mut hive2 = Hive::new((5, 5), 0, &mut rng);
    hive2.note(MsgLevel::Alert, "swarm issued");
    hive2.note(MsgLevel::Notice, "comb full");
    let (lvl, text) = hive2.take_banner().expect("a banner should be pending");
    assert_eq!(lvl, MsgLevel::Alert);
    assert_eq!(text, "swarm issued");
    assert!(hive2.take_banner().is_none(), "draining clears the banner");
}

#[test]
fn a_forager_flies_home_at_dusk_rather_than_roosting_on_a_blossom() {
    use crate::sim::RainKind;
    use crate::sim::world::{Terrain, World};

    let bare_world = || {
        let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
        world.hive_pos = (5, 5);
        world.seed = 0;
        world.set_all_explored(true);
        world
    };
    // Midnight: squarely dark, whatever the season's photoperiod.
    let night = Clock { tick: 0 };
    let gatherer = |kind| Bee {
        pos: Vec2::from((1, 5)),
        state: BeeState::Gathering {
            tile: (1, 5),
            kind,
            ticks_since: 2,
        },
        carry: 2.0,
        carry_kind: kind,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    };

    // Clear weather. A honeybee does not spend the night out on a flower, so
    // the one condition that matters here is the dark — not the rain, which is
    // where this check used to live.
    let mut rng = StdRng::seed_from_u64(101);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    hive.bees.push(gatherer(Resource::Nectar));
    let mut world = bare_world();
    hive.forage_step(&night, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
    assert!(
        matches!(
            hive.bees[0].state,
            BeeState::Traveling {
                purpose: Purpose::ToHive,
                ..
            }
        ),
        "a gathering bee should head home once it is dark, got {:?}",
        hive.bees[0].state
    );

    // A water carrier at the river is unbothered and keeps working, which is
    // the one exception the dusk rule has always carried.
    let mut rng = StdRng::seed_from_u64(101);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    hive.bees.push(gatherer(Resource::Water));
    let mut world = bare_world();
    hive.forage_step(&night, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
    assert!(
        !matches!(
            hive.bees[0].state,
            BeeState::Traveling {
                purpose: Purpose::ToHive,
                ..
            }
        ),
        "a water carrier should not be recalled by the dark, got {:?}",
        hive.bees[0].state
    );
}

#[test]
fn heavy_rain_recalls_foragers_but_light_rain_lets_them_shelter() {
    use crate::sim::RainKind;
    use crate::sim::world::{Terrain, World};

    // A bare grass world — these paths never touch a flower, so no blossoms
    // are needed.
    let bare_world = || {
        let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
        world.hive_pos = (5, 5);
        world.seed = 0;
        world.set_all_explored(true);
        world
    };
    // Midday, so daylight-gated shelter behaviour is in effect (a bee
    // shelters through light rain by day; only at dusk would it head home).
    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };

    // Heavy rain: a bee out gathering abandons the trip and heads home.
    let mut rng = StdRng::seed_from_u64(101);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    hive.bees.push(Bee {
        pos: Vec2::from((1, 5)),
        state: BeeState::Gathering {
            tile: (1, 5),
            kind: Resource::Nectar,
            ticks_since: 2,
        },
        carry: 2.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });
    let mut world = bare_world();
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::Heavy, &mut rng);
    assert!(
        matches!(
            hive.bees[0].state,
            BeeState::Traveling {
                purpose: Purpose::ToHive,
                ..
            }
        ),
        "heavy rain should send a gathering bee home, got {:?}",
        hive.bees[0].state
    );

    // Light rain: the same bee shelters in place — still gathering, and its
    // gather timer has not advanced.
    let mut rng = StdRng::seed_from_u64(101);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    hive.bees.push(Bee {
        pos: Vec2::from((1, 5)),
        state: BeeState::Gathering {
            tile: (1, 5),
            kind: Resource::Nectar,
            ticks_since: 2,
        },
        carry: 2.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });
    let mut world = bare_world();
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::Light, &mut rng);
    assert!(
        matches!(
            hive.bees[0].state,
            BeeState::Gathering { ticks_since: 2, .. }
        ),
        "light rain should leave a bee sheltering in place, got {:?}",
        hive.bees[0].state
    );
}

#[test]
fn a_forager_hops_to_a_nearby_patch_when_its_blossom_runs_dry() {
    use crate::sim::world::{FlowerPatch, Terrain, World};
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();

    // Two patches side by side: the one the bee is working is empty, the
    // neighbour still has nectar. Home is close enough that a hop is safe.
    let empty = (2, 5);
    let full = (3, 5);
    let mut patches: Vec<(i32, i32, FlowerPatch)> = Vec::new();
    for i in 0..(11 * 11) {
        let x = i % 11;
        let y = i / 11;
        let flowers = if (x, y) == empty || (x, y) == full {
            let nectar = if (x, y) == full { 5.0 } else { 0.0 };
            Some(FlowerPatch {
                species: crate::sim::flora::Species::WhiteClover,
                density: 1.0,
                pollen_ratio: 0.0,
                nectar,
                max_nectar: 5.0,
                pollen: 0.0,
                max_pollen: 5.0,
                color: (255, 200, 0),
                regrowing: true,
                forced_bloom: false,
            })
        } else {
            None
        };
        if let Some(f) = flowers {
            patches.push((x, y, f));
        }
    }
    let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
    world.hive_pos = (5, 5);
    world.seed = 0;
    world.set_all_explored(true);
    for (x, y, f) in patches {
        world.set_flowers(x, y, f);
    }
    hive.learn_flowers(&world, &[empty, full]);

    hive.bees.push(Bee {
        pos: Vec2::from(empty),
        state: BeeState::Gathering {
            tile: empty,
            kind: Resource::Nectar,
            ticks_since: GATHER_TIME - 1,
        },
        carry: 2.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });

    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

    assert!(
        matches!(
            hive.bees[0].state,
            BeeState::Traveling {
                purpose: Purpose::ToFlower { tile: t, .. },
                ..
            } if t == full
        ),
        "an emptied forager with room to spare should hop to the neighbouring \
         patch, got {:?}",
        hive.bees[0].state
    );
}

#[test]
fn a_forager_heads_home_when_no_nearby_patch_has_forage() {
    use crate::sim::world::{FlowerPatch, Terrain, World};
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();

    // The only patch the bee knows of is the empty one it is standing on:
    // nothing to hop to, so it flies home with its partial load.
    let empty = (2, 5);
    let mut patches: Vec<(i32, i32, FlowerPatch)> = Vec::new();
    for i in 0..(11 * 11) {
        let x = i % 11;
        let y = i / 11;
        let flowers = if (x, y) == empty {
            Some(FlowerPatch {
                species: crate::sim::flora::Species::WhiteClover,
                density: 1.0,
                pollen_ratio: 0.0,
                nectar: 0.0,
                max_nectar: 5.0,
                pollen: 0.0,
                max_pollen: 5.0,
                color: (255, 200, 0),
                regrowing: true,
                forced_bloom: false,
            })
        } else {
            None
        };
        if let Some(f) = flowers {
            patches.push((x, y, f));
        }
    }
    let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
    world.hive_pos = (5, 5);
    world.seed = 0;
    world.set_all_explored(true);
    for (x, y, f) in patches {
        world.set_flowers(x, y, f);
    }
    hive.learn_flowers(&world, &[empty]);

    hive.bees.push(Bee {
        pos: Vec2::from(empty),
        state: BeeState::Gathering {
            tile: empty,
            kind: Resource::Nectar,
            ticks_since: GATHER_TIME - 1,
        },
        carry: 2.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });

    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

    assert!(
        matches!(
            hive.bees[0].state,
            BeeState::Traveling {
                purpose: Purpose::ToHive,
                ..
            }
        ),
        "with no other patch to hop to the bee should head home, got {:?}",
        hive.bees[0].state
    );
}

#[test]
fn foragers_animate_into_and_out_of_the_resource_scene() {
    let mut rng = StdRng::seed_from_u64(21);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    hive.bees.clear();
    let tile = (12, 8);
    let now = 10_000u64;

    // An arriving forager 30 ticks from landing — inside the scene window.
    hive.bees.push(Bee {
        pos: Vec2::new(0.0, 0.0),
        state: BeeState::Traveling {
            from: Vec2::new(0.0, 0.0),
            to: tile.into(),
            depart: now - 200,
            arrive: now + 30,
            purpose: Purpose::ToFlower {
                tile,
                kind: Resource::Nectar,
            },
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 1,
        dies: 20_000,
        news: None,
        winter: false,
    });
    // A departing forager 20 ticks after lift-off from the same flower.
    hive.bees.push(Bee {
        pos: Vec2::from(tile),
        state: BeeState::Traveling {
            from: tile.into(),
            to: Vec2::new(10.5, 10.5),
            depart: now - 20,
            arrive: now + 300,
            purpose: Purpose::ToHive,
        },
        carry: 5.0,
        carry_kind: Resource::Nectar,
        born: 2,
        dies: 20_000,
        news: None,
        winter: false,
    });
    // A forager bound for the tile but still far off — outside the window.
    hive.bees.push(Bee {
        pos: Vec2::new(0.0, 0.0),
        state: BeeState::Traveling {
            from: Vec2::new(0.0, 0.0),
            to: tile.into(),
            depart: now,
            arrive: now + 5_000,
            purpose: Purpose::ToFlower {
                tile,
                kind: Resource::Nectar,
            },
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 3,
        dies: 20_000,
        news: None,
        winter: false,
    });

    let arriving = hive.bees_arriving(tile, now as f64);
    let departing = hive.bees_departing(tile, now as f64);
    assert_eq!(arriving.len(), 1, "only the near forager should fly in");
    assert_eq!(departing.len(), 1, "the just-left forager should fly out");
    let (s_in, _) = arriving[0];
    assert!(s_in > 0.5 && s_in <= 1.0, "arriving progress = {s_in}");
    let (s_out, _) = departing[0];
    assert!(s_out > 0.0 && s_out < 0.5, "departing progress = {s_out}");
}

#[test]
fn a_forager_hopping_to_the_next_patch_still_flies_out_of_the_scene() {
    // When a blossom runs dry a forager hops straight to a neighbouring patch
    // rather than heading home. That leg is `ToFlower` bound elsewhere, but it
    // still *leaves* the viewed tile, so it must read as departing (climbing out
    // of the scene) instead of blinking away.
    let mut rng = StdRng::seed_from_u64(22);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    hive.bees.clear();
    let tile = (12, 8);
    let now = 10_000u64;

    hive.bees.push(Bee {
        pos: Vec2::from(tile),
        state: BeeState::Traveling {
            from: tile.into(),
            to: Vec2::from((13, 8)), // the next patch over
            depart: now - 10,
            arrive: now + 20,
            purpose: Purpose::ToFlower {
                tile: (13, 8),
                kind: Resource::Nectar,
            },
        },
        carry: 2.0,
        carry_kind: Resource::Nectar,
        born: 7,
        dies: 20_000,
        news: None,
        winter: false,
    });

    let departing = hive.bees_departing(tile, now as f64);
    let arriving = hive.bees_arriving(tile, now as f64);
    assert_eq!(
        departing.len(),
        1,
        "the hopping forager should fly out of this tile"
    );
    assert!(arriving.is_empty(), "it is leaving, not arriving here");
    // And it should register as arriving at the tile it is hopping to.
    assert_eq!(hive.bees_arriving((13, 8), now as f64).len(), 1);
}

#[test]
fn swapping_frames_moves_comb_and_relieves_a_honey_bound_nest() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((10, 10), 0, &mut rng);

    // Fill a brood frame solid with honey (no lay room) and empty a honey
    // frame down to drawn comb (open lay room), then swap them so the empty
    // comb lands in the brood nest.
    let brood = BROOD_FRAMES[0];
    let super_f = HONEY_FRAMES[0];
    for c in &mut hive.frames[brood].cells {
        *c = Cell::Honey(CELL_UNITS);
    }
    for c in &mut hive.frames[super_f].cells {
        *c = Cell::Comb;
    }
    hive.recount();
    hive.queen_frame = brood;
    let before = hive.brood_laying_room().0;

    assert!(
        hive.swap_frames(brood, super_f),
        "a same-depth swap should report success"
    );

    // Comb contents changed slots.
    assert!(
        hive.frames[brood].cells.iter().all(|c| *c == Cell::Comb),
        "the empty comb should now sit in the brood slot"
    );
    assert!(
        hive.frames[super_f].cells.iter().all(|c| c.is_honey()),
        "the honey should have moved up to the super slot"
    );
    // The queen followed her comb to the destination slot.
    assert_eq!(hive.queen_frame, super_f);
    // The selection tracks the destination for feedback.
    assert_eq!(hive.selected_frame, super_f);
    // The brood nest now has room to lay where before it had none.
    assert!(
        hive.brood_laying_room().0 > before,
        "swapping empty comb into the brood box should open lay room ({} > {})",
        hive.brood_laying_room().0,
        before
    );
}

#[test]
fn frames_of_different_depth_refuse_to_swap() {
    let mut rng = StdRng::seed_from_u64(12);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    // Add a shallow (half) box so we have frames of two depths.
    assert!(hive.add_half_box());
    let deep = BROOD_FRAMES[0];
    let shallow = hive
        .frames
        .iter()
        .position(|f| f.rows != hive.frames[deep].rows)
        .expect("the half box should add shallower frames");
    let deep_rows = hive.frames[deep].rows;
    let shallow_rows = hive.frames[shallow].rows;
    assert!(
        !hive.swap_frames(deep, shallow),
        "a cross-depth swap should be refused"
    );
    // Depths are unchanged — the swap was refused.
    assert_eq!(hive.frames[deep].rows, deep_rows);
    assert_eq!(hive.frames[shallow].rows, shallow_rows);
}

#[test]
fn a_honey_bound_colony_swarms_below_the_cap_and_extra_room_prevents_it() {
    // Regression guard for the congestion model: a honey-bound colony can
    // never approach a MAX_POP-relative cap (no lay room -> few eggs), so
    // swarming must key off cavity crowding, not raw population. This colony
    // sits well under the cap yet still swarms; adding an empty box (more
    // cavity) or relieving the honey-binding must call the swarm off.
    let build = || {
        let mut rng = StdRng::seed_from_u64(3);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Honey(CELL_UNITS);
            }
        }
        hive.recount();
        let template = hive.bees[0];
        let per_box = MAX_POP as f32 / MAX_BOXES as f32;
        let crowd = (hive.boxes() as f32 * per_box * SWARM_CROWD_FRAC) as usize + 16;
        while hive.bees.len() < crowd {
            let mut b = template;
            b.born = 0;
            b.dies = 30_000;
            hive.bees.push(b);
        }
        for b in &mut hive.bees {
            b.dies = 30_000;
        }
        hive
    };

    let spring = Clock {
        tick: 6 * TICKS_PER_DAY,
    };

    // Baseline: crowded + honey-bound one-box colony swarms even though it
    // is far below the population cap.
    let hive = build();
    assert!(
        (hive.bees.len() as f32) < MAX_POP as f32 * 0.5,
        "the honey-bound colony is well under the cap ({} < {})",
        hive.bees.len(),
        MAX_POP / 2
    );
    assert!(hive.can_swarm(spring.tick, spring.season()));

    // Adding an empty box roughly doubles the cavity, so the same crowd is
    // no longer congested -> no swarm.
    let mut roomy = build();
    roomy.add_box();
    assert!(
        !roomy.can_swarm(spring.tick, spring.season()),
        "extra cavity space should relieve the congestion swarm trigger"
    );

    // Relieving the honey-binding (empty comb on the brood frames) also
    // stops the swarm, even though the box is still crowded.
    let mut unbound = build();
    for &fi in BROOD_FRAMES.iter() {
        for c in &mut unbound.frames[fi].cells {
            *c = Cell::Comb;
        }
    }
    unbound.recount();
    assert!(
        !unbound.can_swarm(spring.tick, spring.season()),
        "open lay room should keep a crowded colony from swarming"
    );
}

#[test]
fn a_strong_cluster_holds_the_brood_core_warm_in_a_cold_box() {
    use crate::sim::Clock;

    // A helper that builds a hive with a fixed brood patch and a chosen
    // number of home bees, chills the box, and runs one economy tick.
    let run = |home_bees: usize| -> Hive {
        let mut rng = StdRng::seed_from_u64(99);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        // Clear the comb, then lay a solid patch of 200 eggs on the brood
        // frames so the cluster has a definite core to protect.
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Bare;
            }
        }
        let mut laid = 0;
        'lay: for &fi in BROOD_FRAMES.iter() {
            let rows = hive.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if laid >= 200 {
                        break 'lay;
                    }
                    hive.frames[fi].set(x, y, Cell::Egg { age: 0 });
                    laid += 1;
                }
            }
        }
        hive.recount();
        // Populate the colony with exactly `home_bees` resting house bees.
        let template = hive.bees[0];
        hive.bees.clear();
        for _ in 0..home_bees {
            let mut b = template;
            b.born = 0;
            b.dies = 40_000;
            b.state = BeeState::InHive { until: 0 };
            hive.bees.push(b);
        }
        // Start the box already cold and hit it with a hard frost so the box
        // air cannot be kept warm this tick. Two economy steps span the same
        // game-time (and so the same chilling dose) regardless of tick scale.
        hive.hive_temp = 22.0;
        let clock = Clock { tick: 100 };
        hive.economy_step(&clock, -5.0, &mut rng);
        hive.economy_step(&clock, -5.0, &mut rng);
        hive
    };

    // A big colony packs the brood and holds the core in the safe band even
    // though the surrounding box air stays cold.
    let strong = run(160);
    assert!(
        strong.hive_temp < BROOD_MIN,
        "the box air should still be cold ({:.1})",
        strong.hive_temp
    );
    assert!(
        strong.brood_temp >= BROOD_MIN,
        "a strong cluster should hold the brood core warm (brood {:.1}, box {:.1})",
        strong.brood_temp,
        strong.hive_temp
    );
    assert_eq!(
        strong.counts.eggs, 200,
        "no brood should be lost while the cluster protects it"
    );

    // A depleted colony cannot cover the same brood: the core chills and
    // brood is lost.
    let weak = run(4);
    assert!(
        weak.brood_temp < BROOD_MIN,
        "a thin cluster cannot keep the core warm (brood {:.1})",
        weak.brood_temp
    );
    assert!(
        weak.counts.eggs < 200,
        "chilled brood should be lost when the cluster is too small"
    );
    assert!(
        strong.brood_temp > weak.brood_temp,
        "more home bees must mean a warmer brood core ({:.1} vs {:.1})",
        strong.brood_temp,
        weak.brood_temp
    );
}

#[test]
fn winter_cluster_eats_honey_from_the_centre_outward() {
    let mut rng = StdRng::seed_from_u64(5);
    let mut hive = Hive::new((0, 0), 0, &mut rng);
    // Clear the hive, then pack one brood frame solid with honey so the
    // only stores sit on the frame the winter cluster is centred on.
    for f in &mut hive.frames {
        for c in &mut f.cells {
            *c = Cell::Bare;
        }
    }
    let fi = BROOD_FRAMES[0];
    hive.queen_frame = fi;
    let rows = hive.frames[fi].rows;
    for y in 0..rows {
        for x in 0..FRAME_COLS {
            hive.frames[fi].set(x, y, Cell::Honey(CELL_UNITS));
        }
    }
    hive.recount();

    // Eat a quarter of the frame from the centre outward.
    let (cx, cy) = hive.frame_center(fi);
    let eat = (FRAME_COLS * rows) / 4;
    for _ in 0..eat {
        assert!(hive.take_food_centre(), "there is honey left to eat");
    }

    // Every hollowed-out (now bare comb) cell must sit at least as close to
    // the frame centre as every honey cell still in store.
    let mut max_eaten = 0.0f32;
    let mut min_left = f32::MAX;
    for y in 0..rows {
        for x in 0..FRAME_COLS {
            let dx = x as f32 - cx;
            let dy = (y as f32 - cy) * 2.0;
            let d = dx * dx + dy * dy;
            match hive.frames[fi].get(x, y) {
                Cell::Comb => max_eaten = max_eaten.max(d),
                Cell::Honey(_) => min_left = min_left.min(d),
                _ => {}
            }
        }
    }
    assert!(
        max_eaten <= min_left,
        "winter feeding should hollow the nest centre first ({max_eaten} vs {min_left})"
    );
}

#[test]
fn nurse_bees_starve_larvae_when_the_pollen_runs_out() {
    use crate::sim::{Clock, Season};

    // Build a colony with a block of open larvae and plenty of honey, then
    // run it warm (no chill loss) with laying and building frozen so the
    // only thing that can change the larva count is nurse feeding.
    let setup = |with_pollen: bool| -> (u32, u32) {
        let mut rng = StdRng::seed_from_u64(9);
        let mut hive = Hive::new((0, 0), 0, &mut rng);
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Bare;
            }
        }
        let bf = BROOD_FRAMES[0];
        let rows = hive.frames[bf].rows;
        let mut laid = 0;
        'lay: for y in 0..rows {
            for x in 0..FRAME_COLS {
                if laid >= 100 {
                    break 'lay;
                }
                hive.frames[bf].set(x, y, Cell::Larva { age: 0 });
                laid += 1;
            }
        }
        // Ample honey on a flank frame so honey never limits.
        let hf = HONEY_FRAMES[0];
        let hrows = hive.frames[hf].rows;
        for y in 0..hrows {
            for x in 0..FRAME_COLS {
                hive.frames[hf].set(x, y, Cell::Honey(CELL_UNITS));
            }
        }
        if with_pollen {
            let pf = POLLEN_FRAMES[0];
            let prows = hive.frames[pf].rows;
            for y in 0..prows {
                for x in 0..FRAME_COLS {
                    hive.frames[pf].set(x, y, Cell::Pollen(CELL_UNITS));
                }
            }
        }
        hive.recount();
        for s in [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ] {
            hive.settings.get_mut(s).target_empty = 0.0;
        }
        // Since S2 the queen's rate is biological, not a setting, and these
        // frames of pollen and honey would have her laying flat out. Take her
        // out so the larvae counted at the end are exactly the larvae placed
        // at the start.
        hive.queenless_until = Some(u64::MAX);
        let before = hive.counts.larvae;
        // Under 1600 ticks so no larva matures to capped and confounds the
        // count; long enough for the pollen debt to bite.
        let mut clock = Clock::new();
        for _ in 0..1000 {
            clock.tick += 1;
            hive.economy_step(&clock, 20.0, &mut rng);
        }
        (before, hive.counts.larvae)
    };

    let (before_dry, after_dry) = setup(false);
    assert!(
        after_dry < before_dry,
        "without pollen the nurses should lose larvae ({before_dry} -> {after_dry})"
    );

    let (before_fed, after_fed) = setup(true);
    assert_eq!(
        before_fed, after_fed,
        "with pollen on hand every larva should survive ({before_fed} -> {after_fed})"
    );
}

#[test]
fn queen_walks_onto_a_cell_before_the_egg_is_revealed() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let sel = hive.queen_frame;
    hive.selected_frame = sel;
    hive.reset_interior_anim();

    // First interior step baselines the frame snapshot and places the queen.
    hive.interior_step(&Clock { tick: 100 }, 1.0, &mut rng);
    assert!(hive.queen_anim.ready, "queen anim initialises on entry");

    // Lay an egg on a cell well away from where she is standing, as the colony
    // economy would.
    let (egg_col, egg_row) = (2usize, 5usize);
    let idx = egg_row * FRAME_COLS + egg_col;
    assert_ne!(
        hive.queen_cell,
        (egg_col, egg_row),
        "egg must start away from the queen for the walk to be visible"
    );
    hive.frames[sel].cells[idx] = Cell::Egg { age: 0 };

    // The next step must route the queen onto that cell and hold the egg back.
    hive.interior_step(&Clock { tick: 101 }, 1.0, &mut rng);

    let spot = hive
        .work_spots
        .iter()
        .find(|w| w.frame == sel && w.idx == idx)
        .expect("a new egg is staged behind the queen's walk");
    assert!(
        matches!(spot.display, Cell::Comb),
        "the cell keeps its old comb look until she settles over it"
    );
    assert!(
        spot.reveal_at > 101,
        "the egg only appears once she has walked over and settled"
    );

    // She is committed to walking onto that exact cell and won't amble off.
    let end = hive.queen_anim.end().expect("she has a planned walk");
    assert_eq!(end.frame, sel);
    assert_eq!(end.to, (egg_col as f32, egg_row as f32));
    assert!(
        hive.queen_anim.free_at() >= spot.reveal_at,
        "she stays put until the egg is revealed"
    );
    assert_eq!(
        hive.queen_anim.at(spot.reveal_at as f64),
        Some((sel, (egg_col as f32, egg_row as f32))),
        "she is standing on the cell as its egg appears"
    );

    // The egg is laid by the queen, not a generic staged worker bee.
    assert!(
        hive.hall_bees
            .iter()
            .all(|b| !matches!(b.job, HallJob::Working { .. })),
        "no worker bee is dispatched to a cell the queen lays herself"
    );
}

/// A laying colony whose queen works both brood frames, watched from one of
/// them, with pollen on hand so she never stalls.
fn laying_colony(seed: u64) -> (Hive, StdRng) {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    for &pf in &POLLEN_FRAMES {
        hive.frames[pf].cells.fill(Cell::Pollen(CELL_UNITS));
    }
    // Brood regulation throttles laying when food is short, so stock honey too.
    for &hf in &HONEY_FRAMES {
        hive.frames[hf].cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.recount();
    hive.selected_frame = hive.queen_frame;
    hive.reset_interior_anim();
    (hive, rng)
}

#[test]
fn queen_walks_round_the_frame_edge_instead_of_teleporting() {
    let (mut hive, mut rng) = laying_colony(3);
    let sel = hive.selected_frame;
    let rows = hive.frames[sel].rows as f32;
    let off_comb = |(x, y): (f32, f32)| {
        x <= -0.5 || y <= -0.5 || x >= FRAME_COLS as f32 - 0.5 || y >= rows - 0.5
    };
    // Smoothstep easing peaks at 1.5x a leg's average pace, and she walks at
    // up to `QUEEN_MAX_PACE` when hurrying to keep up with her laying.
    let max_step = |dt: f32| QUEEN_SPEED * QUEEN_MAX_PACE * 1.5 * dt + 1e-3;
    let mut prev: Option<(usize, (f32, f32))> = None;
    let (mut left, mut returned) = (0, 0);
    let mut clock = Clock::new();
    for _ in 0..8000 {
        clock.tick += 1;
        hive.economy_step(&clock, 20.0, &mut rng);
        hive.interior_step(&clock, 1.0, &mut rng);
        for k in 0..4 {
            let time = clock.tick as f64 + k as f64 * 0.25;
            let now = hive.queen_anim.at(time).expect("queen is placed");
            if let Some((pf, pp)) = prev {
                if pf == now.0 {
                    let d = (now.1.0 - pp.0).hypot((now.1.1 - pp.1) * 2.0);
                    assert!(
                        d <= max_step(0.25),
                        "queen jumped {d:.2} cells on frame {pf} at {time}: {pp:?} -> {:?}",
                        now.1
                    );
                } else {
                    assert!(
                        off_comb(pp) && off_comb(now.1),
                        "queen switched frame {pf} -> {} while on the comb ({pp:?} -> {:?})",
                        now.0,
                        now.1
                    );
                    if pf == sel {
                        left += 1;
                    } else if now.0 == sel {
                        returned += 1;
                    }
                }
            }
            prev = Some(now);
        }
    }
    assert!(
        left > 0 && returned > 0,
        "the test should see her leave and return to the viewed face ({left}/{returned})"
    );
}

/// A worker staged onto a cell is sent to that cell's own coordinates, not to
/// its corner. Everything else in the two views puts a bee resting on a cell at
/// integer frame coordinates — the queen laying, `nearest_cell`, the drone
/// spots — and the honeycomb's odd rows are staggered half a column across, so
/// half a cell along each axis lands the worker over a neighbour.
#[test]
fn a_staged_worker_is_sent_to_the_cell_she_fills() {
    let mut rng = StdRng::seed_from_u64(31);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let sel = hive.selected_frame;
    hive.reset_interior_anim();
    let mut clock = Clock::new();
    clock.tick += 1;
    // First look takes the baseline snapshot; nothing is staged off it.
    hive.interior_step(&clock, 1.0, &mut rng);

    // Fill a scattering of cells, on both odd and even rows, and in the first
    // and last columns where a half-cell offset would run off the comb.
    let cells = [(0usize, 0usize), (1, 1), (7, 2), (FRAME_COLS - 1, 3)];
    for &(x, y) in &cells {
        hive.frames[sel].set(x, y, Cell::Nectar(CELL_UNITS));
    }
    hive.recount();
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);

    for &(x, y) in &cells {
        let idx = Frame::idx(x, y);
        assert!(
            hive.work_spots
                .iter()
                .any(|w| w.frame == sel && w.idx == idx),
            "filling ({x},{y}) should stage a worker onto it"
        );
        let bee = hive
            .hall_bees
            .iter()
            .find(|b| b.frame == sel && b.to == (x as f32, y as f32))
            .unwrap_or_else(|| panic!("no worker is walking to ({x},{y}) itself"));
        assert_eq!(bee.to, (x as f32, y as f32));
    }
}

/// A held cell goes back to showing its real contents the moment its reveal is
/// due, whether or not anything has pruned the spot.
///
/// The frame bench draws comb while running as an *apiary* view, so
/// `interior_step` — which is what retires expired spots — never runs for it.
/// Without the check inside `shown_cell` the bench went on showing a cell's
/// old contents for as long as it was left open.
#[test]
fn a_held_cell_reveals_itself_once_its_reveal_tick_passes() {
    let mut rng = StdRng::seed_from_u64(32);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let sel = hive.selected_frame;
    hive.reset_interior_anim();
    let mut clock = Clock::new();
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);

    let (x, y) = (4, 3);
    hive.frames[sel].set(x, y, Cell::Nectar(CELL_UNITS));
    hive.recount();
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);

    let idx = Frame::idx(x, y);
    let spot = *hive
        .work_spots
        .iter()
        .find(|w| w.frame == sel && w.idx == idx)
        .expect("the filled cell is held back");
    assert_eq!(spot.display, Cell::Comb, "it holds the old, empty look");
    assert_eq!(hive.shown_cell(sel, x, y, clock.tick), Cell::Comb);
    assert_eq!(
        hive.shown_cell(sel, x, y, spot.reveal_at - 1),
        Cell::Comb,
        "still held the tick before the reveal"
    );
    // Nothing is stepped: the spot is still in the list, exactly as it would be
    // on the bench.
    assert!(hive.work_spots.iter().any(|w| w.idx == idx));
    assert_eq!(
        hive.shown_cell(sel, x, y, spot.reveal_at),
        Cell::Nectar(CELL_UNITS),
        "the real cell shows through from its reveal tick on"
    );
}

/// Skipping rows that cannot hold a nearer cell must not change which cell the
/// search picks — the queen hops onto it and the drones loaf on it.
#[test]
fn the_nearest_drawn_search_picks_what_a_whole_frame_scan_would() {
    let mut rng = StdRng::seed_from_u64(91);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let sel = hive.selected_frame;
    let rows = hive.frames[sel].rows;
    // A ragged sheet of comb: a drawn frame, a half-drawn one and a bare one
    // are all frames a view can be sitting on.
    for (n, i) in (0..hive.frames[sel].cells.len()).enumerate() {
        if n % 7 == 0 || (n % 97) < 9 {
            hive.frames[sel].cells[i] = Cell::Bare;
        }
    }
    // The old search: every cell, in row-major order, first of two equally
    // near cells winning.
    let by_scan = |hive: &Hive, near: (f32, f32)| {
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !hive.frames[sel].get(x, y).is_bare() {
                    let dx = x as f32 - near.0;
                    let dy = (y as f32 - near.1) * 2.0;
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some(((x, y), d));
                    }
                }
            }
        }
        best.map(|(c, _)| c)
    };
    for n in 0..400 {
        let near = (
            rng.random_range(-4.0..FRAME_COLS as f32 + 4.0),
            rng.random_range(-4.0..rows as f32 + 4.0),
        );
        assert_eq!(
            hive.nearest_drawn(sel, near),
            by_scan(&hive, near),
            "probe {n} at {near:?}"
        );
    }
    // And a frame with nothing drawn on it has nothing to find.
    for c in hive.frames[sel].cells.iter_mut() {
        *c = Cell::Bare;
    }
    assert_eq!(hive.nearest_drawn(sel, (3.0, 3.0)), None);
}

/// The one ask the comb view makes for a drone must answer exactly what the
/// three it used to make did: he is a cosmetic, but he is the same cosmetic.
#[test]
fn one_ask_for_a_drones_motion_answers_what_three_asks_did() {
    let mut rng = StdRng::seed_from_u64(92);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    // Half the comb torn out, so the spots he snaps to are a real search.
    let sel = hive.selected_frame;
    for (n, i) in (0..hive.frames[sel].cells.len()).enumerate() {
        if n % 3 == 0 {
            hive.frames[sel].cells[i] = Cell::Bare;
        }
    }
    let ahead = 0.3;
    let mut moving = 0;
    for i in 0..12 {
        for step in 0..600 {
            let time = step as f64 * 0.37;
            let m = hive.drone_motion(sel, i, time, ahead).unwrap();
            let at = hive.drone_pos(sel, i, time).unwrap();
            let next = hive.drone_pos(sel, i, time + ahead).unwrap();
            assert_eq!(m.at, at, "drone {i} at {time}");
            assert_eq!(m.next, next, "drone {i} ahead of {time}");
            let was = (next.0 - at.0).hypot(next.1 - at.1) / ahead as f32;
            assert_eq!(m.speed(), was, "drone {i} speed at {time}");
            if m.speed() > 0.05 {
                moving += 1;
            }
        }
    }
    assert!(moving > 100, "the sweep should catch drones on the move");

    // A frame with no drawn comb has nowhere for him to sit, by either ask.
    for c in hive.frames[sel].cells.iter_mut() {
        *c = Cell::Bare;
    }
    assert!(hive.drone_motion(sel, 0, 10.0, ahead).is_none());
    assert!(hive.drone_pos(sel, 0, 10.0).is_none());
}

/// The whole-frame read the renderers use must show exactly what asking cell by
/// cell would, holds and all — it is the same picture, built once instead of
/// per cell.
#[test]
fn the_frames_shown_cells_match_asking_for_them_one_at_a_time() {
    let (mut hive, mut rng) = laying_colony(7);
    let sel = hive.selected_frame;
    let mut clock = Clock::new();
    let compare = |hive: &Hive, tick: u64| {
        let shown = hive.shown_frame(sel, tick);
        for y in 0..hive.frames[sel].rows {
            for x in 0..FRAME_COLS {
                assert_eq!(
                    shown.get(x, y),
                    hive.shown_cell(sel, x, y, tick),
                    "cell ({x},{y}) at tick {tick}"
                );
            }
        }
    };
    // Run the colony on so the frame fills with brood and stores, and compare
    // the whole picture on every tick a cell is held back.
    let mut held_ticks = 0;
    for _ in 0..600 {
        clock.tick += 1;
        hive.economy_step(&clock, 20.0, &mut rng);
        hive.interior_step(&clock, 1.0, &mut rng);
        if hive
            .work_spots
            .iter()
            .any(|w| w.frame == sel && clock.tick < w.reveal_at)
        {
            held_ticks += 1;
            compare(&hive, clock.tick);
        }
    }
    assert!(held_ticks > 20, "cells held back on {held_ticks} ticks");

    // And once every hold has expired, so the frame's own contents show
    // through (G2: the hold ends at `reveal_at` whether or not anything has
    // pruned the spot, which nothing here has).
    let last = hive
        .work_spots
        .iter()
        .map(|w| w.reveal_at)
        .max()
        .unwrap_or(0);
    compare(&hive, last.max(clock.tick));
}

/// The frame read borrows the hive for one draw, so a work spot added, moved or
/// dropped since the last one is in the very next picture.
#[test]
fn a_work_spot_added_or_moved_shows_up_in_the_next_frame_read() {
    let mut rng = StdRng::seed_from_u64(71);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let sel = hive.selected_frame;
    hive.work_spots.clear();
    hive.frames[sel].set(1, 1, Cell::Honey(CELL_UNITS));
    hive.frames[sel].set(2, 1, Cell::Honey(CELL_UNITS));
    let tick = 100;
    assert_eq!(
        hive.shown_frame(sel, tick).get(1, 1),
        Cell::Honey(CELL_UNITS)
    );

    hive.work_spots.push(WorkSpot {
        frame: sel,
        idx: Frame::idx(1, 1),
        display: Cell::Comb,
        reveal_at: tick + 10,
    });
    assert_eq!(hive.shown_frame(sel, tick).get(1, 1), Cell::Comb);

    // Moved to the cell next door.
    hive.work_spots[0].idx = Frame::idx(2, 1);
    let shown = hive.shown_frame(sel, tick);
    assert_eq!(shown.get(1, 1), Cell::Honey(CELL_UNITS));
    assert_eq!(shown.get(2, 1), Cell::Comb);

    // A spot on another frame holds nothing on this one.
    hive.work_spots[0].frame = sel + 1;
    assert_eq!(
        hive.shown_frame(sel, tick).get(2, 1),
        Cell::Honey(CELL_UNITS)
    );

    hive.work_spots.clear();
    assert_eq!(
        hive.shown_frame(sel, tick).get(2, 1),
        Cell::Honey(CELL_UNITS)
    );
}

/// Opening a hive starts its interior from a clean baseline. The GUI used to
/// skip this, so a colony you came back to after a season judged every egg
/// laid while you were away against a season-old snapshot.
#[test]
fn reopening_a_hive_clears_its_stale_interior() {
    let (mut hive, mut rng) = laying_colony(33);
    let sel = hive.selected_frame;
    let mut clock = Clock::new();
    for _ in 0..40 {
        clock.tick += 1;
        hive.interior_step(&clock, 1.0, &mut rng);
    }
    assert!(!hive.hall_bees.is_empty(), "the hall should have filled up");
    assert_eq!(hive.snap.len(), hive.frames[sel].cells.len());
    assert!(hive.queen_anim.ready);

    hive.reset_interior_anim();
    assert!(hive.hall_bees.is_empty(), "the old crowd is gone");
    assert!(hive.work_spots.is_empty(), "no held cells are carried over");
    assert!(hive.snap.is_empty(), "the stale snapshot is dropped");
    assert_eq!(hive.snap_frame, usize::MAX);
    assert!(!hive.queen_anim.ready, "the queen is re-placed on entry");

    // The next look re-baselines rather than staging the whole frame at once.
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);
    assert!(
        hive.work_spots.is_empty(),
        "a fresh entry stages no change burst"
    );
}

#[test]
fn a_cell_awaiting_the_queen_shows_empty_not_its_old_brood() {
    let (mut hive, mut rng) = laying_colony(5);
    let sel = hive.selected_frame;
    let (x, y) = (FRAME_COLS - 2, hive.frames[sel].rows - 2);
    hive.frames[sel].set(
        x,
        y,
        Cell::Capped {
            age: CAPPED_TICKS - 1,
        },
    );
    let mut clock = Clock::new();
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);
    assert!(matches!(
        hive.shown_cell(sel, x, y, clock.tick),
        Cell::Capped { .. }
    ));

    // The bee emerges and the queen lays there before the view looks again.
    hive.frames[sel].set(x, y, Cell::Egg { age: 0 });
    clock.tick += 1;
    hive.interior_step(&clock, 1.0, &mut rng);
    let idx = y * FRAME_COLS + x;
    assert!(
        hive.work_spots
            .iter()
            .any(|w| w.frame == sel && w.idx == idx),
        "the egg should wait for the queen to reach it"
    );
    assert_eq!(
        hive.shown_cell(sel, x, y, clock.tick),
        Cell::Comb,
        "the emerged cell should show empty"
    );
}

#[test]
fn queen_lays_each_egg_in_turn_from_where_she_stands() {
    let (mut hive, mut rng) = laying_colony(5);
    let sel = hive.selected_frame;
    let mut seen = std::collections::HashMap::new();
    let mut clock = Clock::new();
    for _ in 0..6000 {
        clock.tick += 1;
        hive.economy_step(&clock, 20.0, &mut rng);
        hive.interior_step(&clock, 1.0, &mut rng);
        for w in &hive.work_spots {
            if w.frame == sel && matches!(hive.frames[sel].cells[w.idx], Cell::Egg { .. }) {
                seen.entry(w.idx)
                    .or_insert((w.reveal_at, hive.queen_anim.clone()));
            }
        }
    }
    assert!(
        seen.len() > 50,
        "expected plenty of eggs on the viewed frame ({})",
        seen.len()
    );
    let mut under = 0;
    let mut reveal_ticks = std::collections::HashSet::new();
    for (&idx, (reveal_at, anim)) in &seen {
        let cell = ((idx % FRAME_COLS) as f32, (idx / FRAME_COLS) as f32);
        // She lays from where she stands into that cell or one touching it.
        if let Some((f, (qx, qy))) = anim.at(*reveal_at as f64)
            && f == sel
            && (qx - cell.0).abs() <= 1.0
            && (qy - cell.1).abs() <= 1.0
        {
            under += 1;
        }
        reveal_ticks.insert(*reveal_at);
    }
    assert!(
        under * 100 >= seen.len() * 95,
        "eggs should appear beneath or beside the queen ({under}/{} did)",
        seen.len()
    );
    assert!(
        reveal_ticks.len() * 100 >= seen.len() * 95,
        "eggs should appear one at a time, not in batches ({} reveal ticks for {} eggs)",
        reveal_ticks.len(),
        seen.len()
    );
}

#[test]
fn ripe_honey_is_sealed_under_wax_only_after_a_visible_open_spell() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    // A frame of finished nectar, ready for the bees to ripen and then seal.
    for c in &mut hive.frames[0].cells {
        *c = Cell::Nectar(CELL_UNITS);
    }
    hive.recount();
    let clock = Clock::default();

    let tally = |h: &Hive| {
        let open = h.frames[0]
            .cells
            .iter()
            .filter(|c| matches!(c, Cell::Honey(_)))
            .count();
        let sealed = h.frames[0]
            .cells
            .iter()
            .filter(|c| c.is_capped_honey())
            .count();
        (open, sealed)
    };

    // Ripening outruns capping, so there must be a spell where the frame holds
    // ripened-but-open cells — that band of gold is the whole point of the
    // extra step.
    let mut saw_open_before_sealed = false;
    for _ in 0..40 {
        hive.economy_step(&clock, 20.0, &mut rng);
        let (open, sealed) = tally(&hive);
        if open > 0 && sealed == 0 {
            saw_open_before_sealed = true;
        }
    }
    assert!(
        saw_open_before_sealed,
        "cells should read as open ripe honey before any of them are capped"
    );

    // Capping is cosmetic: it must not create or destroy stores. Clear frame 0
    // so its leftover ripe cells don't soak up the whole capping budget.
    hive.frames[0].cells.fill(Cell::Comb);
    for c in &mut hive.frames[1].cells {
        *c = Cell::Honey(CELL_UNITS);
    }
    hive.recount();
    let honey_before = hive.counts.honey;
    let spent = hive.cap_honey(CELL_UNITS * 8.0);
    assert!(spent > 0.0, "a budget should buy some capping");
    assert!(
        hive.frames[1].cells.iter().any(|c| c.is_capped_honey()),
        "the bees should get round to sealing ripe cells"
    );
    assert_eq!(
        hive.counts.honey, honey_before,
        "sealing a cell changes its appearance, not the colony's stores"
    );
}

/// A patch of clover holding `nectar` units and nothing else, for the
/// forage-choice tests below.
#[cfg(test)]
fn clover_with(nectar: f32) -> crate::sim::world::FlowerPatch {
    crate::sim::world::FlowerPatch {
        species: crate::sim::flora::Species::WhiteClover,
        density: 1.0,
        pollen_ratio: 0.0,
        nectar,
        max_nectar: 100.0,
        pollen: 0.0,
        max_pollen: 0.0,
        color: (240, 220, 90),
        regrowing: true,
        forced_bloom: false,
    }
}

/// A bare grass world of `n × n` tiles with the hive at its centre.
#[cfg(test)]
fn bare_world(n: i32) -> crate::sim::world::World {
    use crate::sim::world::{Terrain, World};
    let mut world = World::flat(n, n, Terrain::Grass, 800.0);
    world.hive_pos = (n / 2, n / 2);
    world.seed = 0;
    world.set_all_explored(true);
    world
}

#[test]
fn foragers_pass_over_a_worked_out_patch_for_a_stocked_one() {
    let mut rng = StdRng::seed_from_u64(21);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    let mut world = bare_world(21);

    // Two patches the same distance either side of the hive: one with barely a
    // sip left in it, one with loads. Distance can't break the tie, so only how
    // much forage is actually on offer can.
    let (thin, full) = ((6, 10), (14, 10));
    world.set_flowers(thin.0, thin.1, clover_with(1.0));
    world.set_flowers(full.0, full.1, clover_with(100.0));
    hive.learn_flowers(&world, &[thin, full]);

    let from = Vec2::from((10, 10));
    let (mut thin_n, mut full_n) = (0u32, 0u32);
    for _ in 0..4000 {
        match hive.choose_flower(from, false, 100.0, &mut rng) {
            Some((t, _)) if t == thin => thin_n += 1,
            Some((t, _)) if t == full => full_n += 1,
            _ => {}
        }
    }
    assert!(
        full_n > thin_n * 3,
        "a well-stocked patch should draw far more foragers than an equidistant \
         near-empty one ({full_n} vs {thin_n})"
    );
}

#[test]
fn foragers_work_the_doorstep_before_the_far_side_of_the_map() {
    let mut rng = StdRng::seed_from_u64(22);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    let mut world = bare_world(41);

    // One good patch two hexes from home, against a whole distant arc of
    // equally good ones. The far patches outnumber the near one twenty to one,
    // which is exactly the situation that used to send bees streaming past good
    // forage: there are simply many more distant tiles than near ones.
    let near = (22, 20);
    world.set_flowers(near.0, near.1, clover_with(100.0));
    hive.learn_flowers(&world, &[near]);
    let mut far = Vec::new();
    for y in 10..30 {
        let p = (38, y);
        world.set_flowers(p.0, p.1, clover_with(100.0));
        hive.learn_flowers(&world, &[p]);
        far.push(p);
    }

    let from = Vec2::from((20, 20));
    let (mut near_n, mut far_n) = (0u32, 0u32);
    for _ in 0..4000 {
        match hive.choose_flower(from, false, 100.0, &mut rng) {
            Some((t, _)) if t == near => near_n += 1,
            Some((t, _)) if far.contains(&t) => far_n += 1,
            _ => {}
        }
    }
    assert!(
        near_n > far_n * 10,
        "forage on the doorstep should win overwhelmingly against a distant arc \
         of patches, however many of them there are ({near_n} near vs {far_n} far)"
    );
}

#[test]
fn scouts_stay_within_the_colonys_scout_range() {
    let mut rng = StdRng::seed_from_u64(23);
    let mut hive = Hive::new((20, 20), 0, &mut rng);
    let mut world = bare_world(41);
    // Nothing but fog to find, so every scout pushes for the frontier.
    world.set_all_explored(false);

    // All bees scout, with a deliberately short range.
    let range = 8.0;
    for season in [
        Season::Spring,
        Season::Summer,
        Season::Autumn,
        Season::Winter,
    ] {
        let s = hive.settings.get_mut(season);
        s.gatherer_frac = 0.0;
        s.water_frac = 0.0;
        s.scout_frac = 1.0;
        s.scout_range = range;
    }

    // Noon, so there is a real daylight budget whatever the season: it alone
    // would allow a flight of dozens of tiles, so anything the scouts do stay
    // within is their range, not the clock.
    //
    // This used to sit at a quarter past midnight and call it "dawn on a long
    // day". It only put scouts in the air because `ticks_until_dusk` once
    // reported a full photoperiod before sunrise, and because this call passes
    // `forage_factor = 1.0`, which bypasses the light gate that would
    // otherwise have kept them in.
    let clock = Clock {
        tick: 30 * TICKS_PER_DAY + TICKS_PER_DAY / 2,
    };
    let home = Vec2::from((20, 20));
    for bee in &mut hive.bees {
        bee.state = BeeState::InHive { until: 0 };
        bee.pos = home;
    }
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

    let mut flew = 0;
    for bee in &hive.bees {
        if let BeeState::Traveling { to, .. } = bee.state {
            flew += 1;
            assert!(
                home.dist(to) <= range + 1.5,
                "a scout struck out {:.1} tiles with a scout range of {range}",
                home.dist(to)
            );
        }
    }
    assert!(flew > 0, "some bees should have set out to scout");
}

// ---------------------------------------------------------------------------
// A colony forages on what it *remembers*, not on the live landscape. That gap
// is what keeps scouting worth doing for the whole game rather than the first
// week: the ground keeps changing, and only a bee going to look can tell the
// hive about it.
// ---------------------------------------------------------------------------

/// A small world with one flowering tile at `patch`, holding `nectar` units.
fn one_patch_world(patch: (i32, i32), nectar: f32) -> crate::sim::world::World {
    use crate::sim::world::{FlowerPatch, Terrain, World};
    let mut patches: Vec<(i32, i32, FlowerPatch)> = Vec::new();
    for i in 0..(11 * 11) {
        let (x, y) = (i % 11, i / 11);
        let flowers = if (x, y) == patch {
            Some(FlowerPatch {
                species: crate::sim::flora::Species::WhiteClover,
                density: 1.0,
                pollen_ratio: 0.0,
                nectar,
                max_nectar: 20.0,
                pollen: 0.0,
                max_pollen: 20.0,
                color: (255, 200, 0),
                regrowing: true,
                forced_bloom: false,
            })
        } else {
            None
        };
        if let Some(f) = flowers {
            patches.push((x, y, f));
        }
    }
    let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
    world.hive_pos = (5, 5);
    world.seed = 0;
    world.set_all_explored(true);
    for (x, y, f) in patches {
        world.set_flowers(x, y, f);
    }
    world
}

#[test]
fn a_colony_learns_only_when_the_bee_gets_home() {
    // News travels at bee speed. A forager who lands on a stripped patch knows
    // at once, but the colony carries on believing its older picture until she
    // is back on the comb to dance it — which is why several bees can be sent
    // to a flow that the first one already found finished.
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    let patch = (3, 5);
    let mut world = one_patch_world(patch, 20.0);
    hive.learn_flowers(&world, &[patch]);
    assert!(
        hive.known_flowers[0].has_nectar(),
        "learned it while it was stocked"
    );

    // Somebody else strips it bare. The colony has no way of knowing.
    world.forage_mut(patch.0, patch.1).unwrap().nectar = 0.0;

    hive.bees.push(Bee {
        pos: Vec2::from(patch),
        state: BeeState::Traveling {
            from: Vec2::from(patch),
            to: Vec2::from(patch),
            depart: 0,
            arrive: 0,
            purpose: Purpose::ToFlower {
                tile: patch,
                kind: Resource::Nectar,
            },
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });

    // She lands and sees the truth...
    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
    assert!(
        hive.bees[0].news.is_some(),
        "the bee is carrying what she found"
    );
    assert!(
        hive.known_flowers[0].has_nectar(),
        "but the colony is still acting on its old picture"
    );

    // ...and the colony only learns it once she is home.
    let mut told = false;
    for i in 1..400u64 {
        let clock = Clock {
            tick: TICKS_PER_DAY / 2 + i,
        };
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
        if !hive.known_flowers[0].has_nectar() {
            told = true;
            break;
        }
    }
    assert!(told, "a returning forager should bring the bad news home");
}

/// A fast-tier span lands a forager where single ticks would have: she
/// arrives part-way through the span and spends the rest of it gathering, so
/// stepping her ten ticks at a time loses none of her time at the flower.
///
/// Without that anchoring each landing, visit and unload would wait for the
/// end of its span, and a forager stepped in spans would do less work.
///
/// Her trip out, five visits, the flight home and unloading involve no
/// chance. Spans draw from the random stream less often than ticks, though,
/// so once she is home the weather is made foul (`forage_factor` 0). That
/// makes every dispatch after it a certain "stay in", and keeps the two runs
/// comparable through her later rests.
#[test]
fn a_span_lands_a_forager_where_single_ticks_would() {
    let patch = (3, 5);
    let start = TICKS_PER_DAY / 2;
    let run = |spans: bool| {
        let mut rng = StdRng::seed_from_u64(4);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.bees.clear();
        let mut world = one_patch_world(patch, 20.0);
        hive.learn_flowers(&world, &[patch]);
        hive.bees.push(Bee {
            pos: Vec2::from((5, 5)),
            state: BeeState::Traveling {
                from: Vec2::from((5, 5)),
                to: Vec2::from(patch),
                depart: start - 20,
                arrive: start + 3,
                purpose: Purpose::ToFlower {
                    tile: patch,
                    kind: Resource::Nectar,
                },
            },
            carry: 0.0,
            carry_kind: Resource::Nectar,
            born: 0,
            dies: 100_000,
            news: None,
            winter: false,
        });
        hive.foraged_to = start;
        let mut trace = Vec::new();
        for tick in start + 1..=start + 24 * LOD_STEP {
            if spans && !(tick - start).is_multiple_of(LOD_STEP) {
                continue;
            }
            let clock = Clock { tick };
            let dt = hive.forage_gap(tick);
            let weather = if tick > start + 16 * LOD_STEP {
                0.0
            } else {
                1.0
            };
            hive.forage_span(
                &clock,
                &mut world,
                weather,
                1.0,
                1.0,
                RainKind::None,
                dt,
                &mut rng,
            );
            if (tick - start).is_multiple_of(LOD_STEP) {
                trace.push(format!(
                    "{:?} carry {:.2}",
                    hive.bees[0].state, hive.bees[0].carry
                ));
            }
        }
        trace
    };
    let ticks = run(false);
    assert!(
        ticks.iter().any(|t| t.starts_with("Unloading"))
            && ticks.last().unwrap().starts_with("InHive"),
        "the trace should reach home and rest: {ticks:#?}"
    );
    assert_eq!(run(true), ticks);
}

#[test]
fn regrowth_goes_unnoticed_until_a_bee_looks_again() {
    let mut rng = StdRng::seed_from_u64(12);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    let patch = (3, 5);
    let mut world = one_patch_world(patch, 0.0);
    hive.learn_flowers(&world, &[patch]);
    assert!(
        !hive.known_flowers[0].has_nectar(),
        "learned it while it was bare"
    );

    // It refills. Nobody is there to see it.
    world.forage_mut(patch.0, patch.1).unwrap().nectar = 20.0;

    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    for _ in 0..50 {
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
    }
    assert!(
        !hive.known_flowers[0].has_nectar(),
        "with no bee going to look, the colony's picture stays out of date"
    );

    // Send a scout out to it and let her get home again.
    hive.bees.push(Bee {
        pos: Vec2::from(patch),
        state: BeeState::Traveling {
            from: Vec2::from(patch),
            to: Vec2::from(patch),
            depart: 0,
            arrive: 0,
            purpose: Purpose::Scout,
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });
    let mut told = false;
    for i in 0..600u64 {
        let clock = Clock {
            tick: TICKS_PER_DAY / 2 + i,
        };
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
        if hive
            .known_flowers
            .iter()
            .any(|m| m.tile == patch && m.has_nectar())
        {
            told = true;
            break;
        }
    }
    assert!(
        told,
        "a scout who looked and came home should refresh the picture"
    );
}

#[test]
fn scouting_still_teaches_the_colony_on_ground_it_has_already_mapped() {
    // The reason this matters: a tile is only ever lifted out of the fog once.
    // If scouts only reported *newly revealed* ground they would go quiet the
    // moment the map was uncovered, and the colony could never relearn a site.
    let mut rng = StdRng::seed_from_u64(13);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    let patch = (3, 5);
    let mut world = one_patch_world(patch, 20.0);
    world.set_all_explored(true);
    assert!(
        hive.known_flowers.is_empty(),
        "the colony starts knowing nothing"
    );

    hive.bees.push(Bee {
        pos: Vec2::from(patch),
        state: BeeState::Traveling {
            from: Vec2::from(patch),
            to: Vec2::from(patch),
            depart: 0,
            arrive: 0,
            purpose: Purpose::Scout,
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });
    let mut told = false;
    for i in 0..600u64 {
        let clock = Clock {
            tick: TICKS_PER_DAY / 2 + i,
        };
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);
        if hive
            .known_flowers
            .iter()
            .any(|m| m.tile == patch && m.has_nectar())
        {
            told = true;
            break;
        }
    }
    assert!(
        told,
        "a scout on fully-explored ground should still find the colony forage"
    );
}

#[test]
fn landing_on_a_flower_opens_up_the_ground_around_it() {
    // A scout's flight line cuts a single-tile corridor through a field of
    // bloom. If that were all a colony ever saw of it, foragers would shuttle
    // up and down the corridor and never work the flow either side of it.
    use crate::sim::world::{FlowerPatch, Terrain, World};
    let mut rng = StdRng::seed_from_u64(14);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.bees.clear();
    let patch = (3, 5);

    // A whole field in bloom, all of it still fogged.
    let mut world = World::flat(11, 11, Terrain::Grass, 800.0);
    world.hive_pos = (5, 5);
    world.seed = 0;

    for i in 0..(11 * 11) {
        world.set_flowers(
            i % 11,
            i / 11,
            FlowerPatch {
                species: crate::sim::flora::Species::WhiteClover,
                density: 1.0,
                pollen_ratio: 0.0,
                nectar: 20.0,
                max_nectar: 20.0,
                pollen: 0.0,
                max_pollen: 20.0,
                color: (255, 200, 0),
                regrowing: true,
                forced_bloom: false,
            },
        );
    }

    hive.bees.push(Bee {
        pos: Vec2::from(patch),
        state: BeeState::Traveling {
            from: Vec2::from(patch),
            to: Vec2::from(patch),
            depart: 0,
            arrive: 0,
            purpose: Purpose::ToFlower {
                tile: patch,
                kind: Resource::Nectar,
            },
        },
        carry: 0.0,
        carry_kind: Resource::Nectar,
        born: 0,
        dies: 100_000,
        news: None,
        winter: false,
    });
    let clock = Clock {
        tick: TICKS_PER_DAY / 2,
    };
    hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

    let neighbours = crate::sim::hex::disc(patch.0, patch.1, 1);
    let opened = neighbours
        .iter()
        .filter(|&&(x, y)| world.explored(x, y))
        .count();
    assert!(
        opened >= neighbours.len(),
        "landing should lift the fog off the blossom around her, not just underfoot          ({opened} of {} tiles)",
        neighbours.len()
    );
}

#[test]
fn an_empty_larder_costs_the_colony_bees() {
    // Honey is not a comfort a colony can go without. Unmet demand used to be
    // written off, so a hive stripped of every last unit carried on regardless
    // and nothing the beekeeper did with the crop could ever hurt it.
    let mut rng = StdRng::seed_from_u64(5);
    let mut hive = Hive::new((5, 5), 0, &mut rng);

    // Strip the comb of every scrap of food, and of the brood that would
    // otherwise emerge to replace the losses.
    for f in &mut hive.frames {
        for c in &mut f.cells {
            if matches!(
                c,
                Cell::Honey(_)
                    | Cell::CappedHoney(_)
                    | Cell::Nectar(_)
                    | Cell::Egg { .. }
                    | Cell::Larva { .. }
                    | Cell::Capped { .. }
            ) {
                *c = Cell::Comb;
            }
        }
    }
    hive.recount();
    assert_eq!(hive.counts.food(), 0, "nothing left to eat");
    let before = hive.population();
    assert!(before > 0);

    // Keep the queen from laying so the population can only fall.
    hive.queenless_until = Some(u64::MAX);

    let mut clock = Clock {
        tick: TICKS_PER_DAY * 2,
    };
    for _ in 0..(TICKS_PER_DAY * 3) {
        clock.advance();
        hive.economy_step(&clock, 15.0, &mut rng);
    }

    assert!(
        hive.population() < before,
        "a colony with an empty larder should lose bees ({before} -> {})",
        hive.population()
    );
}

#[test]
fn a_fed_colony_stops_starving() {
    // The other half: syrup arriving is meant to actually save them, so the
    // debt owed against the bees clears the moment the cluster can eat again.
    let mut rng = StdRng::seed_from_u64(6);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    for f in &mut hive.frames {
        for c in &mut f.cells {
            if matches!(c, Cell::Honey(_) | Cell::CappedHoney(_) | Cell::Nectar(_)) {
                *c = Cell::Comb;
            }
        }
    }
    hive.recount();

    let mut clock = Clock {
        tick: TICKS_PER_DAY * 2,
    };
    for _ in 0..TICKS_PER_DAY {
        clock.advance();
        hive.economy_step(&clock, 15.0, &mut rng);
    }
    let starved_to = hive.population();

    // Feed it, then run the same stretch again.
    hive.store(Resource::Nectar, 4000, None);
    assert!(hive.counts.food() > 0, "the syrup is on the comb");
    for _ in 0..TICKS_PER_DAY {
        clock.advance();
        hive.economy_step(&clock, 15.0, &mut rng);
    }
    assert!(
        hive.population() >= starved_to,
        "a fed colony should stop losing bees ({starved_to} -> {})",
        hive.population()
    );
}

#[test]
fn fed_syrup_is_eaten_but_never_ripens_or_comes_out_in_the_extractor() {
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((0, 0), 0, &mut rng);
    draw_all_comb(&mut hive);
    assert_eq!(hive.feed_syrup(600), 600);
    assert_eq!(hive.counts.syrup, 600);
    assert_eq!(hive.counts.food(), 600, "syrup is food");
    assert_eq!(hive.counts.crop(), 0, "but it is not crop");

    let mut clock = Clock::new();
    for _ in 0..2000 {
        clock.tick += 1;
        hive.economy_step(&clock, 20.0, &mut rng);
    }
    hive.recount();
    assert!(hive.counts.syrup < 600, "the bees should live on the syrup");
    assert!(hive.counts.syrup > 0, "a day shouldn't eat the lot");
    assert_eq!(hive.counts.honey, 0, "syrup must never ripen into honey");

    let left = hive.counts.syrup;
    let taken: u32 = (0..hive.frames.len())
        .map(|fi| hive.extract_frame(fi))
        .sum();
    assert_eq!(taken, 0, "the extractor must leave syrup in the comb");
    assert_eq!(hive.counts.syrup, left);
}

#[test]
fn the_queen_holds_back_when_the_brood_would_go_short() {
    use crate::sim::scale::real_days;
    use crate::sim::{Clock, Season};
    // A nest with open larvae to feed, ample honey, and either a full pollen
    // frame or a scrap of pollen. Laying should follow the pollen.
    let eggs_laid = |pollen_units: u32, honey_full: bool| -> u32 {
        let mut rng = StdRng::seed_from_u64(11);
        let mut hive = Hive::new((0, 0), 0, &mut rng);
        draw_all_comb(&mut hive);
        let bf = BROOD_FRAMES[0];
        let rows = hive.frames[bf].rows;
        let mut laid = 0;
        'lay: for y in 0..rows {
            for x in 0..FRAME_COLS {
                if laid >= 400 {
                    break 'lay;
                }
                hive.frames[bf].set(x, y, Cell::Larva { age: 0 });
                laid += 1;
            }
        }
        if honey_full {
            for &hf in &HONEY_FRAMES {
                hive.frames[hf].cells.fill(Cell::CappedHoney(CELL_UNITS));
            }
        }
        hive.recount();
        // The nurse gate is not what this test is about. Hand the colony
        // enough bees of nursing age to carry the nest it has been given, so
        // that what moves between the three cases is the pollen and only the
        // pollen.
        // Run from a month into the game year, so the colony can hold bees
        // with a month of age behind them.
        let start = real_days(30.0);
        let mid = real_days((NURSE_AGE_FIRST_DAYS + NURSE_AGE_LAST_DAYS) / 2.0);
        while hive.bees.len() < 300 {
            let extra = hive.bees[0];
            hive.bees.push(extra);
        }
        for b in &mut hive.bees {
            b.winter = false;
            b.born = start - mid;
            b.dies = b.born + real_days(SUMMER_LIFE_MAX_DAYS);
        }
        hive.store(Resource::Pollen, pollen_units, None);
        for s in [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ] {
            hive.settings.get_mut(s).target_empty = 0.0;
        }
        let mut clock = Clock { tick: start };
        for _ in 0..200 {
            clock.tick += 1;
            hive.economy_step(&clock, 20.0, &mut rng);
        }
        hive.counts.eggs
    };
    let plenty = eggs_laid(3000, true);
    let scrap = eggs_laid(150, true);
    let hungry = eggs_laid(3000, false);
    assert!(
        plenty > 10,
        "a well-provisioned queen should lay ({plenty})"
    );
    assert!(
        scrap * 3 < plenty,
        "short of pollen she should lay far less ({scrap} vs {plenty})"
    );
    assert!(
        hungry * 3 < plenty,
        "short of honey she should lay far less ({hungry} vs {plenty})"
    );
    let mut rng = StdRng::seed_from_u64(11);
    let hive = Hive::new((0, 0), 0, &mut rng);
    assert!(
        !hive.snapshot(0).pollen_short,
        "nothing has been judged yet"
    );
}

#[test]
fn drones_loaf_on_drawn_comb_and_amble_without_jumping() {
    let (mut hive, _) = laying_colony(7);
    let sel = hive.selected_frame;
    // Leave the left third of the frame bare: drones must never settle there.
    let rows = hive.frames[sel].rows;
    for y in 0..rows {
        for x in 0..FRAME_COLS / 3 {
            hive.frames[sel].set(x, y, Cell::Bare);
        }
    }
    let mut worst = 0.0f32;
    let (mut loafing, mut walking) = (0, 0);
    // A drone loafs, but loafing is not the same as being frozen: he shifts his
    // weight about on his cell between ambles. So "at rest" is measured as
    // barely moving rather than as exactly motionless, and what is checked is
    // that he is resting *on drawn comb* and never crosses the frame in a jump.
    const STEPS: usize = 8000;
    const DRONES: usize = 5;
    for i in 0..DRONES {
        let mut prev = hive.drone_pos(sel, i, 0.0).unwrap();
        for step in 1..=STEPS {
            let p = hive.drone_pos(sel, i, step as f64 * 0.5).unwrap();
            let d = (p.0 - prev.0).hypot((p.1 - prev.1) * 2.0);
            worst = worst.max(d * 2.0);
            if d < 0.02 {
                loafing += 1;
                let (x, y) = (p.0.round() as usize, p.1.round() as usize);
                assert!(
                    !hive.frames[sel].get(x, y).is_bare(),
                    "drone loafing on bare comb at {p:?}"
                );
            } else {
                walking += 1;
            }
            prev = p;
        }
    }
    assert!(worst < 1.5, "drone moved {worst} cells in one tick");
    let total = DRONES * STEPS;
    assert!(loafing > total / 3, "drones should mostly loaf: {loafing}");
    assert!(
        walking > total / 8,
        "a drone that never visibly walks is scenery, not an animal: {walking}"
    );
    hive.frames[sel].cells.fill(Cell::Bare);
    assert_eq!(hive.drone_pos(sel, 0, 100.0), None);
}

/// The queen's court is drawn from the crowd around her, not conjured beside
/// her.
///
/// It used to be a separate population living in the graphical view: an
/// attendant was a decoration with no existence outside the court, so when her
/// turn was up there was no crowd for her to rejoin and she simply faded out
/// in the middle of the comb, while her replacement faded in at the ring's edge
/// instead of walking over. Every bee attending the queen is now an ordinary
/// resident holding `Chore::Attend`, which is what lets her join the court by
/// walking the last step to it and leave it by wandering off.
#[test]
fn the_queens_court_is_drawn_from_the_bees_around_her() {
    let mut rng = StdRng::seed_from_u64(13);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();

    let mut worst: f32 = 0.0;
    let mut attended = 0;
    let mut looked = 0;
    for i in 0..300 {
        let clock = Clock { tick: base + i };
        hive.interior_step(&clock, 1.0, &mut rng);
        let Some((qf, q)) = hive.queen_anim.at(clock.tick as f64) else {
            continue;
        };
        looked += 1;
        let mut close = 0;
        for b in hive.hall_bees.iter().filter(|b| b.chore == Chore::Attend) {
            // A bee in the court is a bee of the hall. If this ever stopped
            // holding she would have nowhere to go when her turn ended, which
            // is precisely why the old court had to fade its leavers out.
            assert_eq!(b.job, HallJob::Resident, "an attendant is not a hall bee");
            assert_eq!(
                b.frame, qf,
                "an attendant is on a frame the queen is not on"
            );
            // Where she actually is, not the spot she is making for: the queen
            // walks on while her court shuffles after her, so a court that
            // keeps station has to be judged on the gap it is holding.
            let here = b.pos(clock.tick as f64);
            let gap = (here.0 - q.0).hypot(here.1 - q.1);
            worst = worst.max(gap);
            if gap < 2.2 {
                close += 1;
            }
        }
        if close >= 3 {
            attended += 1;
        }
    }

    assert!(
        looked > 200,
        "the queen was hardly ever on a frame: {looked}"
    );
    // Nobody is further off than the range she was called up from — an
    // attendant always closes on the queen, never drifts away from her. This
    // is the regression that had court bees streaking off across the comb.
    assert!(worst < 4.5, "an attendant got {worst} cells from the queen");
    // Nine ticks in ten, not nineteen in twenty: the tighter bar was fitted to
    // one random stream and any unrelated change that drew from the generator
    // moved it. A broken court scores about one tick in six, so this still has
    // plenty of teeth.
    assert!(
        attended * 10 > looked * 9,
        "the queen walked unattended: a court on only {attended} of {looked} ticks"
    );
}

/// A waggle dancer tells how far the flowers are by how long she waggles, not
/// by how far she walks.
///
/// The run's length on the comb used to be scaled by its duration as well, so
/// the distance was encoded twice: a bee advertising a patch well out of sight
/// paced several cells up the frame, turned round and did it again. A real
/// dancer's run is a centimetre or so of comb however far the food is — it is
/// the seconds she spends waggling that carry the answer.
#[test]
fn a_dancer_waggles_longer_for_far_flowers_but_does_not_walk_further() {
    let hive = (40, 40);
    let near = Dance::new(hive, (44, 40), 0.0);
    let far = Dance::new(hive, (140, 40), 0.0);

    // The message is in the duration, and that does scale with the distance.
    assert!(
        far.run > near.run * 5.0,
        "a far patch should take far longer to advertise: {} vs {}",
        far.run,
        near.run
    );

    // Her feet, though, stay on roughly the same patch of comb.
    let spread = |d: &Dance| {
        let cycle = d.run + 7.0;
        let mut worst: f32 = 0.0;
        for i in 0..400 {
            let (x, y) = d.offset(i as f32 * cycle / 100.0);
            worst = worst.max(x.hypot(y));
        }
        worst
    };
    let (n, f) = (spread(&near), spread(&far));
    assert!(f < 3.0, "a dancer walked {f} cells up the frame");
    assert!(n < 3.0, "a dancer walked {n} cells up the frame");
}

#[test]
fn comb_is_stained_by_brood_emerging_and_not_by_holding_honey() {
    // Comb goes dark because every grub leaves its cocoon glued in the cell,
    // so the record has to follow emergence rather than occupancy: a cell that
    // raises a bee is marked for good, and a cell full of honey never is
    // however long it sits there.
    let (mut hive, mut rng) = laying_colony(5);
    let sel = hive.selected_frame;
    let rows = hive.frames[sel].rows;
    let (bx, by) = (1, rows - 1);
    let (hx, hy) = (2, rows - 1);
    hive.frames[sel].set(
        bx,
        by,
        Cell::Capped {
            age: CAPPED_TICKS - 1,
        },
    );
    hive.frames[sel].set(hx, hy, Cell::CappedHoney(CELL_UNITS));
    // Poking cells straight into the frame goes round `Hive::set_cell`, so the
    // tallies have to be rebuilt before the economy trusts them.
    hive.recount();
    let brood = Frame::idx(bx, by);
    let honey = Frame::idx(hx, hy);
    assert_eq!(hive.frames[sel].cocoons_at(brood), 0);

    // Brood only advances on the economy's coarse schedule.
    let mut clock = Clock {
        tick: ECON_INTERVAL,
    };
    hive.economy_step(&clock, 20.0, &mut rng);

    assert_eq!(
        hive.frames[sel].cocoons_at(brood),
        1,
        "the emerged cell keeps its cocoon"
    );
    assert_eq!(
        hive.frames[sel].cocoons_at(honey),
        0,
        "stored honey never stains comb"
    );

    // And it is a tally, not a flag: a second round through the cell darkens
    // it further, which is why a nest deepens over seasons instead of jumping
    // to black the first time the queen lays in it.
    hive.frames[sel].set(
        bx,
        by,
        Cell::Capped {
            age: CAPPED_TICKS - 1,
        },
    );
    hive.recount();
    clock.tick += ECON_INTERVAL;
    hive.economy_step(&clock, 20.0, &mut rng);
    assert_eq!(hive.frames[sel].cocoons_at(brood), 2);
}

/// A waggle dance draws a crowd, and dancers leave each other room.
///
/// Dancers used to be anchored on the one cell nearest the middle of the dance
/// floor, so every dancer resolved to the same spot and they performed inside
/// one another — and nobody came to read them, which makes a dance look less
/// like communication than like a fit.
#[test]
fn a_waggle_dance_draws_followers_and_dancers_leave_each_other_room() {
    let mut rng = StdRng::seed_from_u64(17);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    // Something worth shouting about, so the floor stays busy.
    hive.flower_ads.insert((9, 2), WAGGLE_MAX);
    let base = TICKS_PER_DAY / 2;
    hive.reset_interior_anim();

    let mut watched = 0;
    let mut danced = 0;
    for i in 0..400 {
        let clock = Clock { tick: base + i };
        hive.flower_ads.insert((9, 2), WAGGLE_MAX);
        hive.interior_step(&clock, 1.0, &mut rng);
        let sel = hive.selected_frame;
        let floors: Vec<_> = hive
            .hall_bees
            .iter()
            .filter(|b| b.frame == sel && matches!(b.job, HallJob::Dancing { .. }))
            .map(|b| b.to)
            .collect();
        if floors.is_empty() {
            continue;
        }
        danced += 1;

        // No two dancers are on top of one another.
        for (i, a) in floors.iter().enumerate() {
            for c in &floors[i + 1..] {
                let gap = (a.0 - c.0).hypot(a.1 - c.1);
                assert!(gap > 1.0, "two dancers are {gap} cells apart");
            }
        }

        // And somebody is reading at least one of them.
        let followers = hive
            .hall_bees
            .iter()
            .filter(|b| b.chore == Chore::Watch && b.frame == sel)
            .count();
        if followers >= 3 {
            watched += 1;
        }
    }

    assert!(
        danced > 100,
        "the floor was hardly ever busy: {danced} ticks"
    );
    assert!(
        watched * 4 > danced * 3,
        "dancers performed to an empty floor: an audience on {watched} of {danced} ticks"
    );
}

/// The crowd on the comb thins and fills gradually, instead of clumps of bees
/// blinking in and out of the frame.
///
/// The hall is sized from how many of the colony's bees are not out in the
/// field, and foragers do not leave in ones and twos — they go in cohorts. The
/// surplus used to be deleted on the spot and the shortfall placed already
/// settled on its cells, so over a single simulated day one tick added thirty
/// bees to the comb and another took two hundred and thirty-four off it, in
/// full view, in the middle of the wax. Now a bee who is no longer in the hall
/// walks out of the door like any emptied forager, a bee joining it walks on
/// from off the frame's edge, and either way only a few move per tick.
///
/// The bound is the per-tick limit plus room for the handful of bees that
/// legitimately change over without going anywhere — a dancer finishing her
/// dance or a worker finishing a cell becomes a resident again on the spot she
/// is already standing on — and is a seventh of what the unlimited version
/// managed.
#[test]
fn the_comb_crowd_thins_and_fills_a_few_bees_at_a_time() {
    use crate::app::ViewMode;
    let mut app = crate::App::with_seed(7);
    // The interior is only animated for the hive the player has open.
    app.view = ViewMode::Hive;
    // Let the colony get properly under way, so the day measured below has a
    // real dawn exodus and evening return in it.
    for _ in 0..TICKS_PER_DAY * 20 {
        app.tick();
    }

    let mut prev: Vec<usize> = Vec::new();
    let mut worst_add = 0usize;
    let mut worst_gone = 0usize;
    for _ in 0..TICKS_PER_DAY {
        app.tick();
        let hive = app.current_hive();
        let mut per = vec![0usize; hive.frames.len()];
        for b in &hive.hall_bees {
            if b.job == HallJob::Resident {
                per[b.frame] += 1;
            }
        }
        if !prev.is_empty() {
            let (mut added, mut gone) = (0, 0);
            for (fi, now) in per.iter().enumerate() {
                added += now.saturating_sub(prev[fi]);
                gone += prev[fi].saturating_sub(*now);
            }
            worst_add = worst_add.max(added);
            worst_gone = worst_gone.max(gone);
        }
        prev = per;
    }

    assert!(
        worst_add <= RESIDENT_CHURN_PER_TICK + 8,
        "{worst_add} bees joined the comb in a single tick"
    );
    assert!(
        worst_gone <= RESIDENT_CHURN_PER_TICK + 8,
        "{worst_gone} bees left the comb in a single tick"
    );
}

#[test]
fn stored_pollen_remembers_the_flower_it_came_off() {
    use crate::pollen::Source;
    use crate::sim::flora::Species;

    let mut rng = StdRng::seed_from_u64(1);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    // Strip the starting stores back to bare comb so the only pollen in the
    // hive is what this test puts there.
    for f in &mut hive.frames {
        for ci in 0..f.cells.len() {
            if !f.cells[ci].is_bare() {
                f.cells[ci] = Cell::Comb;
            }
            f.set_pollen(ci, None);
        }
    }
    hive.recount();

    // A forager comes home off wattle and packs bare comb: every cell she
    // fills takes her flower, and that is what the comb is coloured by.
    hive.store(Resource::Pollen, 4, Some(Source::Flower(Species::Wattle)));
    let packed: Vec<(usize, usize)> = hive
        .frames
        .iter()
        .enumerate()
        .flat_map(|(fi, f)| {
            f.cells
                .iter()
                .enumerate()
                .filter(|(_, c)| c.is_pollen_store())
                .map(move |(ci, _)| (fi, ci))
        })
        .collect();
    assert!(!packed.is_empty(), "her load went nowhere");
    for &(fi, ci) in &packed {
        assert_eq!(
            hive.frames[fi].pollen_at(ci),
            Some(Source::Flower(Species::Wattle)),
            "a cell did not take the flower it was packed from"
        );
    }

    // A second bee tops those cells up off clover. Pollen does not blend in
    // the cell — she rams her load down onto what is already there — so each
    // cell keeps the colour it started with rather than flickering to whatever
    // arrived last.
    hive.store(
        Resource::Pollen,
        2,
        Some(Source::Flower(Species::WhiteClover)),
    );
    for &(fi, ci) in &packed {
        assert_eq!(
            hive.frames[fi].pollen_at(ci),
            Some(Source::Flower(Species::Wattle)),
            "topping a part-full cell up repainted it"
        );
    }

    // Once the nurses have eaten it out, the cell is bare comb again and
    // remembers nothing, ready to be packed off something else.
    for &(fi, ci) in &packed {
        while hive.frames[fi].cells[ci].is_pollen_store() {
            let (x, y) = (ci % FRAME_COLS, ci / FRAME_COLS);
            hive.withdraw_cell(fi, x, y);
        }
        assert_eq!(
            hive.frames[fi].pollen_at(ci),
            None,
            "an emptied cell still claimed a flower"
        );
    }
}

#[test]
fn a_nucleus_arrives_on_comb_already_filed_under_flowers() {
    // The comb a nucleus is sold on was worked by somebody else's bees through
    // a season we never saw. If it were left unattributed it would fall back
    // to the colourless patchwork and sit on the same frame as comb the
    // player's own bees packed, which reads as two palettes fighting.
    let mut rng = StdRng::seed_from_u64(1);
    let hive = Hive::new((10, 10), 0, &mut rng);
    let mut known = 0usize;
    let mut bare = 0usize;
    for f in &hive.frames {
        for (ci, c) in f.cells.iter().enumerate() {
            if !c.is_pollen_store() {
                continue;
            }
            match f.pollen_at(ci) {
                Some(_) => known += 1,
                None => bare += 1,
            }
        }
    }
    assert!(known > 0, "a new hive arrived with no stored pollen at all");
    assert_eq!(
        bare,
        0,
        "{bare} of {} starting pollen cells name no flower",
        known + bare
    );
}

/// The hive views paint the baskets of the bees carrying pollen up from the
/// entrance, and nothing in the colony records what any one of those bees is
/// holding. The last load through the door is a fair stand-in: a colony works
/// one or two flows at a time, so the flow coming in is the colour to show.
#[test]
fn the_hive_remembers_the_flow_the_last_load_came_off() {
    let mut rng = StdRng::seed_from_u64(5);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    assert_eq!(hive.last_pollen, None, "a fresh hive has seen no flow");

    let clover = pollen::Source::Flower(crate::sim::flora::Species::WhiteClover);
    hive.store(Resource::Pollen, 5, Some(clover));
    assert_eq!(hive.last_pollen, Some(clover));

    // Nectar carries no pollen colour, so it must not wipe the flow.
    hive.store(Resource::Nectar, 5, None);
    assert_eq!(hive.last_pollen, Some(clover));

    let wattle = pollen::Source::Flower(crate::sim::flora::Species::Wattle);
    hive.store(Resource::Pollen, 5, Some(wattle));
    assert_eq!(hive.last_pollen, Some(wattle), "the newest flow shows");
}

/// A dancer keeps her whole figure-eight on the comb.
///
/// The dance floor sits low on the frame, which is right — dancing happens
/// near the entrance. But a dancer anchored on the bottom row ran her waggle
/// clean off the bottom of the comb, and both views fade a bee out as she
/// leaves the frame: she dimmed away on the run and faded back in on the
/// return loop, over and over, for as long as she danced.
///
/// The margin has to hold whichever way the run points, because the sun
/// swings it round through the dance, and in *drawn* rows rather than cells,
/// because a comb row is taller than a column is wide.
#[test]
fn a_dancer_has_room_for_her_whole_dance() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.flower_ads.insert((7, 5), WAGGLE_MAX);

    let margin = Dance::max_extent();
    let base = TICKS_PER_DAY / 2;
    let mut seen = 0;
    for i in 0..4_000 {
        let c = Clock { tick: base + i };
        hive.interior_step(&c, 1.0, &mut rng);
        for b in hive.hall_bees.iter() {
            if !matches!(b.job, HallJob::Dancing { .. }) {
                continue;
            }
            seen += 1;
            let rows = hive.frames[b.frame].rows as f32;
            let (x, y) = b.to;
            assert!(
                x >= margin - 0.01 && x <= FRAME_COLS as f32 - 1.0 - margin + 0.01,
                "dancer at column {x} has no room for a {margin}-wide dance"
            );
            assert!(
                y >= margin * COMB_ROW_ASPECT - 0.01
                    && y <= rows - 1.0 - margin * COMB_ROW_ASPECT + 0.01,
                "dancer at row {y} of {rows} runs off the comb"
            );
        }
    }
    assert!(seen > 20, "too few dancers to judge: {seen}");
}

// --- Derived comb index -------------------------------------------------
//
// These guard the bookkeeping P3 introduced: the per-frame bit planes, the
// centre-outward cell ordering, and the incrementally maintained tallies.
// Their job is to catch the one failure mode that matters, which is a search
// that finds a *valid* cell quickly but a *different* one from the cell the
// original whole-comb scan would have found. If you add a cell kind or a
// predicate, these are the tests that should fail first when you forget to
// maintain a plane.

/// A hive whose comb holds a bit of everything, laid out deterministically
/// from `seed`: bare patches, spare comb, brood at all three stages, and
/// stores of every kind at part-full, nearly-full and full levels. Built by
/// writing `cells` directly and calling `recount`, which is also what loading
/// a save does, so it doubles as a check that `recount` really is the
/// recovery point for the derived structures.
fn scrambled_hive(seed: u64) -> Hive {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    hive.add_box();
    let wattle = Some(pollen::Source::Flower(crate::sim::flora::Species::Wattle));
    for fi in 0..hive.frames.len() {
        for ci in 0..hive.frames[fi].cells.len() {
            // Levels straddle every threshold a candidate plane uses: below
            // the cap, half a unit under it, and exactly at it.
            let food = [1.0, 3.0, CELL_UNITS - 1.0, CELL_UNITS - 0.5, CELL_UNITS];
            let f = food[rng.random_range(0..food.len())];
            let p = [2.0, POLLEN_CELL_UNITS - 1.0, POLLEN_CELL_UNITS - 0.5][rng.random_range(0..3)];
            let cell = match rng.random_range(0..13) {
                0 => Cell::Bare,
                1..=3 => Cell::Comb,
                4 => Cell::Egg {
                    age: rng.random_range(0..40),
                },
                5 => Cell::Larva {
                    age: rng.random_range(0..40),
                },
                6 => Cell::Capped {
                    age: rng.random_range(0..40),
                },
                7 => Cell::Nectar(f),
                8 => Cell::Syrup(f),
                9 => Cell::Honey(f),
                10 => Cell::CappedHoney(CELL_UNITS),
                11 => Cell::Pollen(p),
                _ => Cell::BeeBread(p),
            };
            hive.frames[fi].cells[ci] = cell;
        }
    }
    hive.recount();
    if let Some(wattle) = wattle {
        hive.last_pollen = Some(wattle);
    }
    hive
}

/// Every cell of every frame, so two hives can be compared exactly rather
/// than through a summary that could hide a differently-chosen cell.
fn comb_snapshot(hive: &Hive) -> Vec<Vec<Cell>> {
    hive.frames.iter().map(|f| f.cells.clone()).collect()
}

fn assert_same_comb(a: &Hive, b: &Hive, what: &str) {
    let (ca, cb) = (comb_snapshot(a), comb_snapshot(b));
    for fi in 0..ca.len() {
        for ci in 0..ca[fi].len() {
            assert_eq!(
                ca[fi][ci], cb[fi][ci],
                "{what}: frame {fi} cell {ci} differs ({:?} vs {:?})",
                ca[fi][ci], cb[fi][ci]
            );
        }
    }
    assert!(a.counts_exact(), "{what}: left tallies out of step");
    assert!(b.counts_exact(), "{what}: right tallies out of step");
}

#[test]
fn maintained_tallies_match_a_fresh_count_through_thousands_of_mutations() {
    let mut rng = StdRng::seed_from_u64(99);
    let mut hive = scrambled_hive(4);
    for step in 0..4000 {
        match rng.random_range(0..7) {
            0 => {
                hive.store(Resource::Nectar, rng.random_range(1..9), None);
            }
            1 => {
                hive.store(
                    Resource::Pollen,
                    rng.random_range(1..9),
                    Some(pollen::Source::Flower(crate::sim::flora::Species::Wattle)),
                );
            }
            2 => {
                hive.feed_syrup(rng.random_range(1..9));
            }
            3 => {
                hive.take_food_units(rng.random_range(1..9));
            }
            4 => {
                hive.take_food_centre_units(rng.random_range(1..9));
            }
            5 => {
                hive.lay_eggs(rng.random_range(1..9));
            }
            _ => {
                hive.kill_brood(rng.random_range(1..9));
            }
        }
        assert!(
            hive.counts_exact(),
            "tallies drifted from the comb at step {step}"
        );
    }
}

#[test]
fn the_planes_agree_with_the_cells_after_every_kind_of_mutation() {
    let mut rng = StdRng::seed_from_u64(31);
    let mut hive = scrambled_hive(5);
    for step in 0..500 {
        match rng.random_range(0..5) {
            0 => {
                hive.store(Resource::Nectar, rng.random_range(1..20), None);
            }
            1 => {
                hive.store(
                    Resource::Pollen,
                    rng.random_range(1..20),
                    Some(pollen::Source::Flower(crate::sim::flora::Species::Wattle)),
                );
            }
            2 => {
                hive.ripen(60.0);
            }
            3 => {
                hive.cap_honey(60.0);
            }
            _ => {
                hive.cure_bee_bread(120.0);
            }
        }
        // Rebuilding from scratch must land on the bits the incremental
        // updates have been keeping, for every plane.
        let incremental: Vec<_> = hive.frames.iter().map(|f| f.bits.clone()).collect();
        let mut fresh = hive.clone();
        for f in &mut fresh.frames {
            f.rebuild_bits();
        }
        for (fi, f) in fresh.frames.iter().enumerate() {
            assert!(
                f.bits.same_bits(&incremental[fi]),
                "frame {fi} planes drifted from the cells at step {step}"
            );
        }
    }
}

#[test]
fn a_batched_nectar_delivery_lands_exactly_where_unit_by_unit_would() {
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 40 + seed as u32 * 17;
        let a = batched.store(Resource::Nectar, n, None);
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.store_unit(Resource::Nectar, None) {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different unit counts placed");
        assert_same_comb(&batched, &one_at_a_time, "batched nectar store");
    }
}

#[test]
fn a_batched_pollen_delivery_lands_exactly_where_unit_by_unit_would() {
    let wattle = Some(pollen::Source::Flower(crate::sim::flora::Species::Wattle));
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 40 + seed as u32 * 13;
        let a = batched.store(Resource::Pollen, n, wattle);
        // The one-unit form takes the brood radius as an argument because the
        // batched caller hoists it; adding pollen never grows the brood ball,
        // so hoisting it is what the original did too.
        let r = one_at_a_time.brood_radius();
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.store_pollen_unit(r, wattle) {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different unit counts placed");
        assert_same_comb(&batched, &one_at_a_time, "batched pollen store");
    }
}

#[test]
fn batched_syrup_feeding_lands_exactly_where_unit_by_unit_would() {
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 40 + seed as u32 * 11;
        let a = batched.feed_syrup(n);
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.store_open_food(true) {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different unit counts placed");
        assert_same_comb(&batched, &one_at_a_time, "batched syrup feed");
    }
}

#[test]
fn a_batched_ration_empties_exactly_the_cells_unit_by_unit_would() {
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 300 + seed as u32 * 29;
        let mut a = 0;
        while a < n {
            let got = batched.take_food_units(n - a);
            if got == 0 {
                break;
            }
            a += got;
        }
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.take_food() {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different unit counts taken");
        assert_same_comb(&batched, &one_at_a_time, "batched food draw");
    }
}

#[test]
fn a_batched_winter_ration_empties_exactly_the_cells_unit_by_unit_would() {
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 300 + seed as u32 * 23;
        let mut a = 0;
        while a < n {
            let got = batched.take_food_centre_units(n - a);
            if got == 0 {
                break;
            }
            a += got;
        }
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.take_food_centre() {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different unit counts taken");
        assert_same_comb(&batched, &one_at_a_time, "batched centre food draw");
    }
}

#[test]
fn batched_laying_puts_the_eggs_in_the_same_cells_one_by_one_would() {
    for seed in 0..6 {
        let mut batched = scrambled_hive(seed);
        let mut one_at_a_time = batched.clone();
        let n = 60 + seed as u32 * 7;
        let a = batched.lay_eggs(n);
        let mut b = 0;
        for _ in 0..n {
            if one_at_a_time.lay_egg() {
                b += 1;
            } else {
                break;
            }
        }
        assert_eq!(a, b, "seed {seed}: different egg counts laid");
        assert_eq!(
            (batched.queen_frame, batched.queen_cell),
            (one_at_a_time.queen_frame, one_at_a_time.queen_cell),
            "seed {seed}: the queen ended up somewhere else"
        );
        assert_same_comb(&batched, &one_at_a_time, "batched laying");
    }
}

#[test]
fn an_empty_comb_refuses_every_draw_and_a_solid_one_refuses_every_store() {
    let mut rng = StdRng::seed_from_u64(2);
    let mut empty = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut empty);
    assert_eq!(empty.take_food_units(9), 0, "bare comb has no food");
    assert_eq!(empty.take_food_centre_units(9), 0, "bare comb has no food");
    assert!(!empty.take_pollen(), "bare comb has no pollen");
    assert_eq!(empty.ripen(600.0), 0.0, "nothing to ripen");
    assert_eq!(empty.cap_honey(600.0), 0.0, "nothing to cap");

    let mut solid = Hive::new((10, 10), 0, &mut rng);
    for f in &mut solid.frames {
        f.cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    solid.recount();
    assert_eq!(solid.store(Resource::Nectar, 9, None), 0, "no room left");
    assert_eq!(solid.feed_syrup(9), 0, "no room left");
    assert_eq!(solid.lay_eggs(9), 0, "nowhere to lay");
}

#[test]
fn the_planes_are_rebuilt_when_a_save_is_loaded() {
    let hive = scrambled_hive(12);
    let wire = rmp_serde::to_vec_named(&hive).expect("hive serialises");
    let mut loaded: Hive = rmp_serde::from_slice(&wire).expect("hive deserialises");
    // The planes are `#[serde(skip)]`, so a freshly decoded hive has none
    // until something rebuilds them — which is `recount`, the call every
    // load path already makes.
    assert!(
        loaded.frames.iter().all(|f| f.bits.is_empty()),
        "the planes should not have come off the wire"
    );
    loaded.recount();
    for (fi, f) in loaded.frames.iter().enumerate() {
        assert!(
            f.bits.same_bits(&hive.frames[fi].bits),
            "frame {fi}: recount did not restore the planes after a load"
        );
        assert_eq!(f.cells, hive.frames[fi].cells, "frame {fi}: cells differ");
    }
    assert!(loaded.counts_exact(), "tallies wrong after a load");
}

#[test]
fn a_cell_joins_and_leaves_a_candidate_plane_at_the_consuming_threshold() {
    let mut rng = StdRng::seed_from_u64(77);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    let ci = Frame::idx(3, 3);

    // Ripening consumes cells at `CELL_UNITS - 0.5`, so that is exactly where
    // a nectar cell must enter the ripe plane and leave the part-filled one.
    hive.set_cell(0, ci, Cell::Nectar(CELL_UNITS - 1.0));
    assert!(hive.frames[0].bits.first_cell(&[P_RIPE_NECTAR]).is_none());
    assert_eq!(
        hive.frames[0].bits.first_cell(&[P_PARTIAL_NECTAR]),
        Some(ci)
    );
    hive.set_cell(0, ci, Cell::Nectar(CELL_UNITS - 0.5));
    assert_eq!(hive.frames[0].bits.first_cell(&[P_RIPE_NECTAR]), Some(ci));
    assert_eq!(
        hive.frames[0].bits.first_cell(&[P_PARTIAL_NECTAR]),
        Some(ci)
    );
    hive.set_cell(0, ci, Cell::Nectar(CELL_UNITS));
    assert_eq!(hive.frames[0].bits.first_cell(&[P_RIPE_NECTAR]), Some(ci));
    assert!(
        hive.frames[0]
            .bits
            .first_cell(&[P_PARTIAL_NECTAR])
            .is_none(),
        "a full cell is not somewhere a storing bee may add to"
    );

    // Capping consumes honey at the same level.
    hive.set_cell(0, ci, Cell::Honey(CELL_UNITS - 1.0));
    assert!(hive.frames[0].bits.first_cell(&[P_CAP_READY]).is_none());
    hive.set_cell(0, ci, Cell::Honey(CELL_UNITS - 0.5));
    assert_eq!(hive.frames[0].bits.first_cell(&[P_CAP_READY]), Some(ci));
    hive.set_cell(0, ci, Cell::CappedHoney(CELL_UNITS));
    assert!(
        hive.frames[0].bits.first_cell(&[P_CAP_READY]).is_none(),
        "a capped cell is not waiting to be capped"
    );

    // Curing consumes pollen at `POLLEN_CELL_UNITS - 0.5`.
    hive.set_cell(0, ci, Cell::Pollen(POLLEN_CELL_UNITS - 1.0));
    assert!(hive.frames[0].bits.first_cell(&[P_CURE_READY]).is_none());
    assert_eq!(
        hive.frames[0].bits.first_cell(&[P_PARTIAL_POLLEN]),
        Some(ci)
    );
    hive.set_cell(0, ci, Cell::Pollen(POLLEN_CELL_UNITS - 0.5));
    assert_eq!(hive.frames[0].bits.first_cell(&[P_CURE_READY]), Some(ci));
    hive.set_cell(0, ci, Cell::BeeBread(POLLEN_CELL_UNITS));
    assert!(
        hive.frames[0].bits.first_cell(&[P_CURE_READY]).is_none(),
        "cured bread is not waiting to be cured"
    );
}

#[test]
fn the_cell_ranking_is_centre_outward_with_row_major_ties() {
    for rows in [FRAME_ROWS, FRAME_ROWS_SHALLOW] {
        let n = FRAME_COLS * rows;
        let order = cell_order(n);
        assert_eq!(order.cells.len(), n, "every cell is ranked exactly once");
        let mut seen = vec![false; n];
        let mut prev: Option<(f32, usize)> = None;
        for pos in 0..n {
            let ci = order.cells[pos] as usize;
            assert!(!seen[ci], "cell {ci} ranked twice");
            seen[ci] = true;
            assert_eq!(
                order.rank[ci] as usize, pos,
                "rank and cell disagree at {pos}"
            );
            let d = order.dist2[pos];
            if let Some((pd, pci)) = prev {
                assert!(
                    (d, ci) > (pd, pci),
                    "ranking is not sorted on (distance, cell index) at {pos}"
                );
            }
            prev = Some((d, ci));
        }
        assert!(seen.iter().all(|&s| s), "some cell was never ranked");
    }
}

#[test]
fn ranking_by_squared_distance_agrees_with_nest_dist_on_every_frame() {
    // The searches use the shared ranking in place of `nest_dist`, which is
    // only sound if the two never disagree about the order of two cells on
    // the same frame. Both are exact in f32 at these magnitudes, so this is a
    // strict check, not an approximate one.
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    hive.add_box();
    for fi in 0..hive.frames.len() {
        let n = hive.frames[fi].cells.len();
        let order = cell_order(n);
        let mut prev = f32::NEG_INFINITY;
        for pos in 0..n {
            let d = hive.nest_dist_ci(fi, order.cells[pos] as usize);
            assert!(
                d >= prev,
                "frame {fi}: nest_dist falls at rank {pos} ({d} after {prev})"
            );
            prev = d;
        }
    }
}

#[test]
fn filling_a_cell_in_one_visit_matches_filling_it_a_unit_at_a_time() {
    let mut rng = StdRng::seed_from_u64(21);
    let mut batched = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut batched);
    let mut one_at_a_time = batched.clone();
    let wattle = Some(pollen::Source::Flower(crate::sim::flora::Species::Wattle));
    for (ci, kind) in [
        (Frame::idx(1, 1), Resource::Nectar),
        (Frame::idx(2, 1), Resource::Pollen),
    ] {
        let (x, y) = (ci % FRAME_COLS, ci / FRAME_COLS);
        batched.fill_cell(0, ci, kind, wattle, 9);
        for _ in 0..9 {
            one_at_a_time.deposit_cell(0, x, y, kind, wattle);
        }
    }
    assert_same_comb(&batched, &one_at_a_time, "batched cell fill");
}

#[test]
fn draining_a_cell_in_one_visit_matches_draining_it_a_unit_at_a_time() {
    let mut rng = StdRng::seed_from_u64(22);
    let mut batched = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut batched);
    batched.set_cell(0, Frame::idx(1, 1), Cell::Nectar(CELL_UNITS));
    batched.set_cell(0, Frame::idx(2, 1), Cell::CappedHoney(CELL_UNITS));
    let mut one_at_a_time = batched.clone();
    for ci in [Frame::idx(1, 1), Frame::idx(2, 1)] {
        let (x, y) = (ci % FRAME_COLS, ci / FRAME_COLS);
        batched.drain_cell(0, ci, 9);
        for _ in 0..9 {
            one_at_a_time.withdraw_cell(0, x, y);
        }
    }
    assert_same_comb(&batched, &one_at_a_time, "batched cell drain");
}

// --- S2: one time scale for the colony's life cycle ------------------------

/// Every brood stage is the real figure from Winston 1987 ch. 4 converted
/// through [`crate::sim::scale`], not a round number of ticks. If these ever
/// drift apart, a "21-day" worker is no longer 21 days.
#[test]
fn brood_development_runs_to_the_real_twenty_one_days() {
    use crate::sim::interior::{
        CAPPED_TICKS, EGG_TICKS, LARVA_TICKS, WORKER_BROOD_DAYS, WORKER_CAPPED_DAYS,
        WORKER_EGG_DAYS, WORKER_LARVA_DAYS,
    };
    use crate::sim::scale::{real_days, ticks_to_real_days};

    assert_eq!(EGG_TICKS as u64, real_days(WORKER_EGG_DAYS));
    assert_eq!(LARVA_TICKS as u64, real_days(WORKER_LARVA_DAYS));
    assert_eq!(CAPPED_TICKS as u64, real_days(WORKER_CAPPED_DAYS));
    let total = ticks_to_real_days((EGG_TICKS + LARVA_TICKS + CAPPED_TICKS) as u64);
    assert!(
        (total - WORKER_BROOD_DAYS).abs() < 0.05,
        "egg to emergence should be {WORKER_BROOD_DAYS} real days, got {total:.2}"
    );
}

/// A summer bee's few weeks and a winter bee's several months, both in real
/// days (Winston 1987 ch. 12; Fluri 1982).
#[test]
fn the_two_castes_live_the_lives_the_literature_gives_them() {
    use crate::sim::scale::ticks_to_real_days;
    let mut rng = StdRng::seed_from_u64(5);
    for _ in 0..200 {
        let summer = ticks_to_real_days(birth_lifespan(false, &mut rng));
        assert!(
            (SUMMER_LIFE_MIN_DAYS..=SUMMER_LIFE_MAX_DAYS).contains(&summer),
            "{summer} real days"
        );
        let winter = ticks_to_real_days(birth_lifespan(true, &mut rng));
        assert!(
            (WINTER_LIFE_MIN_DAYS..=WINTER_LIFE_MAX_DAYS).contains(&winter),
            "{winter} real days"
        );
    }
}

/// **D in isolation.** The queen's drive follows the sun: highest around the
/// December solstice, near nothing at the June one, and already climbing in
/// late winter while the days are still short — the asymmetry that makes a
/// colony build up before the flow rather than after it.
#[test]
fn the_laying_drive_follows_the_sun_not_the_calendar_name() {
    let at = |day: u64| {
        laying_drive(&Clock {
            tick: day * TICKS_PER_DAY,
        })
    };
    let (june, august, november, april) = (at(38), at(45), at(10), at(30));
    assert!(june < 0.15, "midwinter should be all but shut down: {june}");
    assert!(
        november > 0.9,
        "the December solstice should be flat out: {november}"
    );
    assert!(
        august > june + 0.2,
        "the build-up must start on lengthening days ({august} vs {june})"
    );
    assert!(
        april < november - 0.5,
        "autumn must not mirror spring ({april} vs {november})"
    );
}

/// **P in isolation.** No pollen coming in and none in the comb, and the queen
/// stops: brood food is made from pollen and a colony will not rear what it
/// cannot feed.
#[test]
fn laying_stops_when_the_pollen_does() {
    let mut rng = StdRng::seed_from_u64(11);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    for &hf in &HONEY_FRAMES {
        hive.frames[hf].cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.recount();
    let fed = {
        let mut h = hive.clone();
        for &pf in &POLLEN_FRAMES {
            h.frames[pf].cells.fill(Cell::Pollen(CELL_UNITS));
        }
        h.recount();
        h.pollen_drive()
    };
    let starved = hive.pollen_drive();
    assert!(fed > 0.9, "a packed pollen frame should not hold her back");
    assert!(
        starved < 0.1,
        "with no pollen at all she should all but stop: {starved}"
    );
}

/// **N in isolation.** A colony only carries as much open brood as it has
/// bees able to feed it, and that pool is a slice of the colony's ages, not a
/// headcount of who happens to be indoors.
#[test]
fn the_nurses_cap_what_the_queen_can_fill() {
    use crate::sim::scale::real_days;
    let mut rng = StdRng::seed_from_u64(13);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    // November: days lengthening, nothing seasonal in the way.
    let clock = Clock {
        tick: 10 * TICKS_PER_DAY,
    };
    hive.now = clock.tick;
    // Every bee squarely inside the nursing window.
    let mid = real_days((NURSE_AGE_FIRST_DAYS + NURSE_AGE_LAST_DAYS) / 2.0);
    for b in &mut hive.bees {
        b.winter = false;
        b.born = clock.tick - mid;
        b.dies = b.born + real_days(SUMMER_LIFE_MAX_DAYS);
    }
    let nurses = hive.bees.len() as f32;
    let cap = OPEN_BROOD_PER_NURSE * nurses * REAL_BEES_PER_AGENT / REAL_CELLS_PER_SIM_CELL;

    hive.clear_brood_for_test();
    assert!(
        hive.counts_exact(),
        "clearing the nest must leave the tallies exact"
    );
    assert!(
        hive.nurse_drive(&clock) > 0.99,
        "an empty nest and a colony of nurses should not throttle her"
    );
    hive.fill_open_brood_for_test(cap as u32);
    assert!(
        hive.counts_exact(),
        "the test helpers must go through set_cell and leave the tallies exact"
    );
    assert_eq!(
        hive.nurse_drive(&clock),
        0.0,
        "at the cap she should stop adding to the nest"
    );

    // Age every bee out of the window and the cap goes with them.
    hive.clear_brood_for_test();
    for b in &mut hive.bees {
        b.born = clock.tick - real_days(NURSE_AGE_LAST_DAYS + 1.0);
    }
    assert_eq!(
        hive.nurse_drive(&clock),
        0.0,
        "a colony of foraging-age bees has no nurses"
    );
}

/// The nurse pool is a population, not a roll-call of who is indoors: a queen
/// does not stop laying because the foragers are out on a warm afternoon.
#[test]
fn the_nurse_pool_does_not_swing_with_the_foragers() {
    use crate::sim::scale::real_days;
    let mut rng = StdRng::seed_from_u64(29);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    let clock = Clock {
        tick: 10 * TICKS_PER_DAY,
    };
    hive.now = clock.tick;
    let mid = real_days((NURSE_AGE_FIRST_DAYS + NURSE_AGE_LAST_DAYS) / 2.0);
    for b in &mut hive.bees {
        b.winter = false;
        b.born = clock.tick - mid;
        b.dies = b.born + real_days(SUMMER_LIFE_MAX_DAYS);
    }
    hive.clear_brood_for_test();
    let indoors = hive.nurse_drive(&clock);
    // Send the whole colony out on the wing.
    for b in &mut hive.bees {
        b.state = BeeState::Gathering {
            tile: (6, 6),
            kind: Resource::Nectar,
            ticks_since: 0,
        };
    }
    assert_eq!(
        hive.nurse_drive(&clock),
        indoors,
        "the nurse factor should not move when the colony takes to the air"
    );
}

/// A *diutinus* bee is an arrested nurse: she holds the reserve to rear the
/// first spring brood, and takes it up once the days are lengthening again.
#[test]
fn a_winter_bee_nurses_in_spring_but_not_in_autumn() {
    use crate::sim::scale::real_days;
    let mut rng = StdRng::seed_from_u64(31);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    hive.clear_brood_for_test();
    for b in &mut hive.bees {
        b.winter = true;
        b.born = 0;
        b.dies = real_days(WINTER_LIFE_MAX_DAYS);
    }
    // May: days still shortening, the cluster shut down.
    let autumn = Clock {
        tick: 33 * TICKS_PER_DAY,
    };
    // August: days lengthening, the glands back up.
    let spring = Clock {
        tick: 45 * TICKS_PER_DAY,
    };
    assert!(season_closing(&autumn) && !season_closing(&spring));
    hive.now = autumn.tick;
    assert_eq!(
        hive.nurse_drive(&autumn),
        0.0,
        "a shut-down winter cluster has no nurses, whatever its headcount"
    );
    hive.now = spring.tick;
    assert!(
        hive.nurse_drive(&spring) > 0.99,
        "come the turn of the year the same bees rear the first brood"
    );
}

/// One emerging sim cell is 12.5 real bees, which is 1.25 agents — and the
/// quarter-bee is carried between steps rather than rounded away, so a cell is
/// worth its full value however slowly the brood trickles out.
#[test]
fn emergence_pays_a_cell_out_as_a_bee_and_a_quarter() {
    use crate::sim::hive::economy::{debt_units, pay_debt};
    let mut acc = 0.0f32;
    let mut bees = 0u32;
    let cells = 4_000;
    for _ in 0..cells {
        acc += AGENTS_PER_BROOD_CELL;
        let n = debt_units(acc);
        pay_debt(&mut acc, n);
        bees += n;
    }
    let per_cell = bees as f32 / cells as f32;
    assert!(
        (per_cell - AGENTS_PER_BROOD_CELL).abs() < 0.01,
        "{per_cell} agents per cell"
    );
}

/// An overwintered bee's long life is conditional: once there is brood to
/// nurse again on a lengthening day, her vitellogenin goes into brood food and
/// what is left of her span is cut (Amdam & Omholt 2002).
#[test]
fn an_overwintered_bee_is_used_up_once_brood_resumes() {
    let mut rng = StdRng::seed_from_u64(17);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    for &pf in &POLLEN_FRAMES {
        hive.frames[pf].cells.fill(Cell::Pollen(CELL_UNITS));
    }
    for &hf in &HONEY_FRAMES {
        hive.frames[hf].cells.fill(Cell::CappedHoney(CELL_UNITS));
    }
    hive.recount();

    // Late winter: days lengthening, and a nest full of brood to feed.
    let clock = Clock {
        tick: 44 * TICKS_PER_DAY,
    };
    assert!(!season_closing(&clock), "August days are lengthening");
    // A nest full of open brood for them to feed.
    let bf = hive.queen_frame;
    for i in 0..hive.frames[bf].cells.len() {
        hive.frames[bf].set_at(i, Cell::Larva { age: 0 });
    }
    hive.recount();
    let life = real_days(WINTER_LIFE_MAX_DAYS);
    for b in &mut hive.bees {
        b.born = clock.tick;
        b.dies = clock.tick + life;
        b.winter = true;
    }
    assert!(
        hive.open_brood_per_bee() > BROOD_WORKING_PER_BEE,
        "the starter colony should already have brood to nurse"
    );
    hive.economy_step(&clock, 15.0, &mut rng);
    let worn = hive.bees[0];
    assert!(!worn.winter, "she is a working bee again, not a winter one");
    let left = worn.dies.saturating_sub(clock.tick) as f32;
    let had = life as f32;
    assert!(
        (left / had - WINTER_BEE_SPRING_WEAR).abs() < 0.01,
        "she should keep {WINTER_BEE_SPRING_WEAR} of what was left ({left} of {had})"
    );
    // Idempotent: a second step must not keep cutting her down.
    hive.economy_step(
        &Clock {
            tick: clock.tick + ECON_INTERVAL,
        },
        15.0,
        &mut rng,
    );
    assert_eq!(hive.bees[0].dies, worn.dies, "cut once, not every step");
}

/// A save written before S2 is full of the old scale: 1,800/3,200/5,000-tick
/// brood stages and 22,000–40,000-tick lives. Loading one must leave the
/// colony where the player left it — brood at the same point in its stage, and
/// a spread of adult ages rather than a mass die-off.
#[test]
fn a_legacy_colony_lands_on_the_new_time_scale() {
    use crate::sim::scale::ticks_to_real_days;
    const OLD_EGG: u32 = 1_800;
    const OLD_LARVA: u32 = 3_200;
    const OLD_CAPPED: u32 = 5_000;

    let mut rng = StdRng::seed_from_u64(19);
    let mut hive = Hive::new((5, 5), 0, &mut rng);
    draw_all_comb(&mut hive);
    // A brood frame written at the old scale: each stage a quarter, a half and
    // three-quarters of the way through.
    let bf = hive.queen_frame;
    let olds = [
        (Cell::Egg { age: OLD_EGG / 4 }, 0.25),
        (Cell::Larva { age: OLD_LARVA / 2 }, 0.5),
        (
            Cell::Capped {
                age: OLD_CAPPED * 3 / 4,
            },
            0.75,
        ),
    ];
    for (i, (cell, _)) in olds.iter().enumerate() {
        hive.frames[bf].cells[i] = *cell;
    }
    // Adults written at the old scale: a fresh one, a middle-aged one, and an
    // autumn bee carrying the old 3.5x winter multiplier.
    let now = 10 * TICKS_PER_DAY;
    hive.bees.truncate(3);
    hive.bees[0].born = now;
    hive.bees[0].dies = now + 22_000;
    hive.bees[1].born = now - 20_000;
    hive.bees[1].dies = now + 20_000;
    hive.bees[2].born = now - 10_000;
    hive.bees[2].dies = now + 110_000;

    hive.migrate_life_cycle(now);
    hive.recount();

    let stage_frac = |cell: Cell| -> f32 {
        match cell {
            Cell::Egg { age } => age as f32 / EGG_TICKS as f32,
            Cell::Larva { age } => age as f32 / LARVA_TICKS as f32,
            Cell::Capped { age } => age as f32 / CAPPED_TICKS as f32,
            other => panic!("brood should still be brood: {other:?}"),
        }
    };
    for (i, (_, want)) in olds.iter().enumerate() {
        let got = stage_frac(hive.frames[bf].cells[i]);
        assert!(
            (got - want).abs() < 0.01,
            "cell {i} should still be {want} through its stage, got {got:.3}"
        );
    }

    // Nobody dies on the spot, and nobody is left with a pre-S2 lifetime.
    for b in &hive.bees {
        assert!(b.dies > now, "a legacy bee must not expire on load");
        let life = ticks_to_real_days(b.dies - b.born);
        assert!(
            (SUMMER_LIFE_MIN_DAYS..=WINTER_LIFE_MAX_DAYS).contains(&life),
            "{life} real days is not a life this simulation gives"
        );
    }
    // The old 3.5x bee is recognised as the winter bee she was.
    assert!(hive.bees[2].winter, "an old autumn bee stays an autumn bee");
    assert!(!hive.bees[0].winter && !hive.bees[1].winter);
    // Ages keep their order and their spread: the colony is not reset to one
    // cohort born this instant.
    assert!(
        hive.bees[1].born < hive.bees[0].born,
        "the older bee must still be the older bee"
    );
}

/// Genetics phase 1: a hardy queen's winter bees live longer than a frail
/// queen's, from the same draws. Summer bees are untouched.
#[test]
fn a_hardy_queens_winter_bees_outlive_a_frail_ones() {
    // March: the days are shortening, so a bee emerging into an empty nest is
    // a winter bee.
    let clock = Clock {
        tick: 26 * TICKS_PER_DAY,
    };
    assert!(season_closing(&clock));
    assert_eq!(clock.tick % ECON_INTERVAL, 0);
    let mean_life = |hardiness: f32| -> f32 {
        let mut rng = StdRng::seed_from_u64(31);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.clear_brood_for_test();
        hive.queenless_until = Some(u64::MAX);
        hive.queen.traits.hardiness = hardiness;
        for ci in 0..200 {
            hive.set_cell(
                BROOD_FRAMES[0],
                ci,
                Cell::Capped {
                    age: CAPPED_TICKS - 1,
                },
            );
        }
        hive.now = clock.tick;
        hive.economy_step(&clock, 15.0, &mut rng);
        let lives: Vec<f32> = hive
            .bees
            .iter()
            .filter(|b| b.born == clock.tick)
            .map(|b| {
                assert!(b.winter, "an empty nest in autumn rears winter bees");
                (b.dies - b.born) as f32
            })
            .collect();
        assert!(
            lives.len() > 100,
            "the capped frame emerged ({})",
            lives.len()
        );
        lives.iter().sum::<f32>() / lives.len() as f32
    };
    let (frail, average, hardy) = (mean_life(-1.0), mean_life(0.0), mean_life(1.0));
    assert!(
        frail < average * 0.9 && hardy > average * 1.1,
        "hardiness should move winter lifespan: {frail:.0} < {average:.0} < {hardy:.0}"
    );
}

/// Genetics phase 1: a productive queen lays more than an unproductive one,
/// on bare comb so the box is not what limits her (see the warning on the
/// laying rate in `economy.rs`).
#[test]
fn a_productive_queen_lays_more() {
    use crate::sim::scale::real_days;
    let clock0 = 10 * TICKS_PER_DAY;
    let laid = |productivity: f32| -> u32 {
        let mut rng = StdRng::seed_from_u64(13);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        draw_all_comb(&mut hive);
        for fi in 0..hive.frames.len() {
            if !BROOD_FRAMES.contains(&fi) {
                hive.frames[fi].cells.fill(Cell::Honey(CELL_UNITS));
            }
        }
        hive.frames[BROOD_FRAMES[0]].cells[..60].fill(Cell::BeeBread(CELL_UNITS));
        hive.recount();
        let mid = real_days((NURSE_AGE_FIRST_DAYS + NURSE_AGE_LAST_DAYS) / 2.0);
        for b in &mut hive.bees {
            b.winter = false;
            b.born = clock0 - mid;
            b.dies = b.born + real_days(SUMMER_LIFE_MAX_DAYS);
        }
        hive.pollen_fresh = 1.0e6;
        hive.queen.traits.productivity = productivity;
        let mut tick = clock0;
        for _ in 0..8 {
            let clock = Clock { tick };
            hive.economy_step(&clock, 25.0, &mut rng);
            tick += ECON_INTERVAL;
        }
        hive.counts.eggs + hive.counts.larvae + hive.counts.capped
    };
    let (poor, average, good) = (laid(-1.0), laid(0.0), laid(1.0));
    assert!(average > 50, "the colony should be laying ({average})");
    assert!(
        (poor as f32) < average as f32 * 0.92 && good as f32 > average as f32 * 1.08,
        "productivity should move laying: {poor} < {average} < {good}"
    );
}

/// Every frame's honey mix totals the nectar and honey its cells hold.
fn assert_mix_matches_comb(hive: &Hive, when: &str) {
    for (fi, f) in hive.frames.iter().enumerate() {
        let comb: f32 = f.cells.iter().map(|&c| honey_units(c)).sum();
        let mix = f.honey_mix.total();
        assert!(
            (mix - comb).abs() <= 0.5 + comb * 1e-3,
            "{when}: frame {fi} mix {mix} but comb holds {comb}"
        );
    }
}

fn units_from(hive: &Hive, s: crate::sim::flora::Species) -> f32 {
    let code = pollen::Source::Flower(s).code();
    hive.frames.iter().map(|f| f.honey_mix.units_of(code)).sum()
}

#[test]
fn honey_remembers_its_flower_as_it_is_stored_eaten_and_ripened() {
    use crate::sim::flora::Species;
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box());
    draw_all_comb(&mut hive);
    let lw = Some(pollen::Source::Flower(Species::Leatherwood));
    let gum = Some(pollen::Source::Flower(Species::WhiteGum));
    assert_eq!(hive.store(Resource::Nectar, 900, lw), 900);
    assert_eq!(hive.store(Resource::Nectar, 300, gum), 300);
    assert_eq!(hive.store(Resource::Pollen, 300, gum), 300);
    assert_mix_matches_comb(&hive, "stored");
    assert!((units_from(&hive, Species::Leatherwood) - 900.0).abs() < 0.01);
    assert!((units_from(&hive, Species::WhiteGum) - 300.0).abs() < 0.01);

    // A couple of days of eating and ripening takes from both alike.
    let mut clock = Clock::new();
    for _ in 0..2000 {
        clock.tick += 1;
        hive.economy_step(&clock, 20.0, &mut rng);
    }
    assert_mix_matches_comb(&hive, "after two days");
    let (lw, gum) = (
        units_from(&hive, Species::Leatherwood),
        units_from(&hive, Species::WhiteGum),
    );
    assert!(lw + gum < 1199.0, "the colony should have eaten some");
    let share = lw / (lw + gum);
    assert!((0.70..0.80).contains(&share), "leatherwood share {share}");
}

#[test]
fn nectar_carried_off_the_brood_frames_keeps_its_flower() {
    use crate::sim::flora::Species;
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    assert!(hive.add_box());
    draw_all_comb(&mut hive);
    for &fi in &BROOD_FRAMES {
        hive.frames[fi].cells.fill(Cell::Nectar(CELL_UNITS));
        hive.frames[fi].honey_mix = HoneyMix::default();
    }
    hive.recount();
    for &fi in &BROOD_FRAMES {
        let n = hive.frames[fi].honey_mix.total();
        hive.frames[fi].honey_mix = HoneyMix::default();
        hive.frames[fi]
            .honey_mix
            .gain(n, Gain::From(pollen::Source::Flower(Species::Leatherwood)));
    }
    let moved = hive.clear_brood_nectar(CELL_UNITS as u32 * 10);
    assert_eq!(moved, CELL_UNITS as u32 * 10);
    assert_mix_matches_comb(&hive, "moved");
    let upstairs: f32 = hive
        .honey_store_order()
        .into_iter()
        .map(|fi| hive.frames[fi].honey_mix.total())
        .sum();
    assert!(upstairs > 0.0);
    for fi in hive.honey_store_order() {
        let mix = &hive.frames[fi].honey_mix;
        assert_eq!(
            Honey::grade(mix),
            if mix.total() > 0.0 {
                Honey::Leatherwood
            } else {
                Honey::Blend
            },
            "frame {fi} took the moved nectar as unknown"
        );
    }
}

#[test]
fn a_frame_keeps_its_honey_mix_through_a_save() {
    use crate::sim::flora::Species;
    let mut rng = StdRng::seed_from_u64(3);
    let mut hive = Hive::new((10, 10), 0, &mut rng);
    draw_all_comb(&mut hive);
    hive.store(
        Resource::Nectar,
        200,
        Some(pollen::Source::Flower(Species::TeaTree)),
    );
    let fi = (0..hive.frames.len())
        .find(|&fi| hive.frames[fi].honey_mix.total() > 0.0)
        .unwrap();
    let mut bytes = Vec::new();
    let mut ser = rmp_serde::Serializer::new(&mut bytes).with_struct_map();
    serde::Serialize::serialize(&hive.frames[fi], &mut ser).unwrap();
    let back: Frame = rmp_serde::from_slice(&bytes).unwrap();
    assert_eq!(back.honey_mix, hive.frames[fi].honey_mix);
    assert_eq!(Honey::grade(&back.honey_mix), Honey::TeaTree);
}

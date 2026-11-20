//! What the player knows of, and can do, at one map tile (ROADMAP §12): the
//! wild colonies, swarms and bait hives seen there and the trips that can be
//! booked to it. The map's hover panel lists them, a click on one of them (or a
//! right-click anywhere) opens a menu of the trips, and the wild colonies
//! window uses the same buttons.
//!
//! Everything here reads what the player last saw, never the live state: a
//! colony that has died since is still a colony until somebody goes to look.

use egui::{Pos2, RichText};

use crate::App;
use crate::sim::wild::JobKind;
use crate::units;

/// One wild thing the player knows of on a tile, and the trip it offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub line: String,
    pub job: (&'static str, JobKind),
}

/// The wild colonies, swarms and bait hives the player knows of on `tile`.
pub fn known_at(app: &App, tile: (i32, i32)) -> Vec<Known> {
    let now = app.clock.tick;
    let mut out = Vec::new();
    for s in app.wild.swarms.iter().filter(|s| s.pos == tile) {
        let Some(seen) = s.seen else { continue };
        let whose = if s.from_player { "Your swarm" } else { "Swarm" };
        out.push(Known {
            line: format!(
                "{whose} hanging · {} · {}",
                units::bees(seen.bees),
                seen.ago(now)
            ),
            job: ("Catch", JobKind::Catch(s.id)),
        });
    }
    for c in app.wild.colonies.iter().filter(|c| c.pos == tile) {
        let Some(seen) = c.seen else { continue };
        out.push(Known {
            line: format!(
                "Wild colony · {} · {}",
                units::bees(seen.bees),
                seen.ago(now)
            ),
            job: ("Cut out", JobKind::CutOut(c.id)),
        });
    }
    for b in app.wild.baits.iter().filter(|b| b.pos == tile) {
        let state = if b.seen_full {
            "bees going in and out"
        } else {
            "empty when last seen"
        };
        out.push(Known {
            line: format!("Bait hive · {state}"),
            job: ("Collect", JobKind::CollectBait(b.id)),
        });
    }
    out
}

/// Every trip the menu on `tile` offers: one for each thing known there, then
/// going to look and setting a bait hive, which can be asked of any tile.
pub fn tile_jobs(app: &App, tile: (i32, i32)) -> Vec<(&'static str, JobKind)> {
    let mut out: Vec<_> = known_at(app, tile).into_iter().map(|k| k.job).collect();
    out.push(("Explore here", JobKind::Explore(tile)));
    out.push(("Set a bait hive here", JobKind::PlaceBait(tile)));
    out
}

/// A job button: enabled with its price and when it would be done, or greyed
/// with the reason it can't be booked. True when clicked.
pub fn job_button(ui: &mut egui::Ui, app: &App, label: &str, kind: JobKind) -> bool {
    match app.keeper_job_precheck(kind) {
        Ok(q) => ui
            .small_button(format!("{label} (${})", q.cost))
            .on_hover_text(format!("Done {}", app.when(q.ends)))
            .clicked(),
        Err(why) => {
            ui.add_enabled(false, egui::Button::new(label).small())
                .on_disabled_hover_text(why);
            false
        }
    }
}

/// An open tile menu: the tile, and where on screen it was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileMenu {
    pub tile: (i32, i32),
    pub at: Pos2,
    /// Opened this frame, so the click that opened it is not a click
    /// elsewhere that closes it.
    pub fresh: bool,
}

/// What the player did with the menu this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuAction {
    Book(JobKind),
    /// Open the tile's forage scene.
    Look,
    Close,
}

/// Draw the menu, and say what the player chose from it, if anything. A click
/// outside it closes it, as does Escape.
pub fn show(ctx: &egui::Context, app: &App, menu: TileMenu) -> Option<MenuAction> {
    let mut action = None;
    let (x, y) = menu.tile;
    let area = egui::Area::new(egui::Id::new("tile_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(menu.at)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(320.0_f32.min((ctx.content_rect().width() - 32.0).max(100.0)));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 80.0).max(40.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("Tile ({x}, {y})")).strong());
                        let known = known_at(app, menu.tile);
                        for k in &known {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&k.line);
                                if job_button(ui, app, k.job.0, k.job.1) {
                                    action = Some(MenuAction::Book(k.job.1));
                                }
                            });
                        }
                        if !known.is_empty() {
                            ui.separator();
                        }
                        ui.horizontal_wrapped(|ui| {
                            for (label, kind) in
                                tile_jobs(app, menu.tile).into_iter().skip(known.len())
                            {
                                if job_button(ui, app, label, kind) {
                                    action = Some(MenuAction::Book(kind));
                                }
                            }
                        });
                        ui.label(
                            RichText::new(format!(
                                "Trips leave from {}.",
                                app.apiary_name(app.sel_apiary)
                            ))
                            .weak()
                            .small(),
                        );
                    });
                ui.horizontal(|ui| {
                    if ui
                        .small_button("🔍 Look here")
                        .on_hover_text("Open this tile's forage scene")
                        .clicked()
                    {
                        action = Some(MenuAction::Look);
                    }
                    if ui.small_button("Close").clicked() {
                        action = Some(MenuAction::Close);
                    }
                });
            });
        });
    if action.is_none()
        && !menu.fresh
        && (ctx.input(|i| i.key_pressed(egui::Key::Escape)) || area.response.clicked_elsewhere())
    {
        action = Some(MenuAction::Close);
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::MapKind;
    use crate::sim::wild::TEST_BAITS;

    fn test_map() -> App {
        let mut app = App::with_seed_map(3, MapKind::TestMap);
        // Sightings are made as the day turns.
        for _ in 0..crate::sim::time::TICKS_PER_DAY {
            app.tick();
        }
        app
    }

    /// The test map's two bait hives can be collected from their own tiles,
    /// and say which of them has bees in it.
    #[test]
    fn a_bait_hive_is_collected_from_its_tile() {
        let app = test_map();
        for (pos, full) in TEST_BAITS {
            let b = app.wild.baits.iter().find(|b| b.pos == pos).unwrap();
            let known = known_at(&app, pos);
            assert_eq!(known.len(), 1, "{pos:?}: {known:?}");
            assert_eq!(known[0].job, ("Collect", JobKind::CollectBait(b.id)));
            let want = if full {
                "bees going in and out"
            } else {
                "empty"
            };
            assert!(known[0].line.contains(want), "{pos:?}: {}", known[0].line);
            let jobs = tile_jobs(&app, pos);
            assert_eq!(jobs[0], ("Collect", JobKind::CollectBait(b.id)));
            assert_eq!(jobs.len(), 3);
        }
    }

    /// A swarm and a colony offer their own trips on their tiles; any other
    /// tile offers only going to look and setting a bait.
    #[test]
    fn a_tile_offers_the_trips_for_what_is_known_there() {
        use crate::sim::wild::TEST_SWARM;
        let app = test_map();
        let s = app
            .wild
            .swarms
            .iter()
            .find(|s| s.pos == TEST_SWARM)
            .unwrap();
        assert_eq!(
            tile_jobs(&app, TEST_SWARM)[0],
            ("Catch", JobKind::Catch(s.id))
        );
        let c = app.wild.colonies.iter().find(|c| c.seen.is_some()).unwrap();
        assert_eq!(
            tile_jobs(&app, c.pos)[0],
            ("Cut out", JobKind::CutOut(c.id))
        );
        assert_eq!(
            tile_jobs(&app, (0, 0)),
            vec![
                ("Explore here", JobKind::Explore((0, 0))),
                ("Set a bait hive here", JobKind::PlaceBait((0, 0))),
            ]
        );
    }

    /// Only what was seen: a colony nobody has found is not listed.
    #[test]
    fn an_unseen_colony_is_not_listed() {
        let mut app = test_map();
        let c = app.wild.colonies[0].pos;
        app.wild.colonies[0].seen = None;
        assert!(
            known_at(&app, c)
                .iter()
                .all(|k| !k.line.starts_with("Wild colony"))
        );
    }
}

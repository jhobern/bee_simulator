//! Reusable known-swarm notebook; the caller dispatches the shared job action.
use egui::{RichText, Ui};

use crate::App;
use crate::app::SwarmIncidentState;
use crate::sim::time::{Clock, DAYS_PER_YEAR};
use crate::sim::wild::{HANG_DAYS, INCIDENT_LIMIT, JobKind, SwarmOutcome};
use crate::units;

fn stamp(tick: u64) -> String {
    let clock = Clock { tick };
    let (h, m) = clock.hhmm();
    format!(
        "{} {} · year {} · {h:02}:{m:02}",
        clock.month().short(),
        clock.day_of_month() + 1,
        clock.total_days() / DAYS_PER_YEAR + 1,
    )
}

/// Embeddable in management navigation. Readiness, costs and reservations are
/// checked by the shared action only when requested, not while reading history.
pub(super) fn panel(ui: &mut Ui, app: &App) -> Option<JobKind> {
    let mut action = None;
    egui::CollapsingHeader::new("Swarm incident history").default_open(true).show(ui, |ui| {
        ui.label(RichText::new(format!(
            "Newest {INCIDENT_LIMIT} discoveries retained; repeat sightings update the same incident."
        )).weak());
        if app.wild.incidents.partial {
            ui.label("Partial history: older saves cannot supply earlier discoveries or outcomes.");
        }
        if app.wild.incidents.entries.is_empty() {
            ui.label("No recorded discoveries.");
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for entry in app.wild.incidents.entries.iter().rev() {
                ui.separator();
                let state = app.swarm_incident_state(entry);
                let status = match state {
                    SwarmIncidentState::Available => "Last seen available",
                    SwarmIncidentState::RecoveryQueued => "Recovery queued",
                    SwarmIncidentState::Recovered => "Recovered",
                    SwarmIncidentState::Departed => "Departed — absence confirmed",
                    SwarmIncidentState::Unknown => "Outcome unknown",
                };
                ui.label(RichText::new(format!("Swarm #{} · {status}", entry.id)).strong());
                ui.label(format!(
                    "{} estimated · location ({}, {}) · {}",
                    units::bees(entry.seen.bees), entry.pos.0, entry.pos.1,
                    entry.seen.ago(app.clock.tick)
                ));
                ui.label(match entry.discovered_at {
                    Some(tick) => format!("Discovered {}", stamp(tick)),
                    None => "Discovery time unknown (imported sighting)".into(),
                });
                if let Some(source) = &entry.source {
                    ui.label(format!("Observed source: {} (at swarming)", source.label));
                    ui.label(RichText::new(
                        "These bees left that colony; later population changes are not inferred."
                    ).weak());
                } else {
                    ui.label(if entry.from_player {
                        "One of your colonies; exact source unrecorded."
                    } else {
                        "Source unknown."
                    });
                }
                if let Some((outcome, tick)) = entry.outcome {
                    let label = match outcome {
                        SwarmOutcome::Recovered => "Captured",
                        SwarmOutcome::Departed => "Absence observed",
                    };
                    ui.label(format!("{label} {}", stamp(tick)));
                    if app.swarm_recovery_queued(entry.id) {
                        ui.label(if outcome == SwarmOutcome::Recovered {
                            "Recovery trip still in progress."
                        } else {
                            "Recovery still queued; manage or cancel in Keepers."
                        });
                    }
                } else {
                    ui.label(format!(
                        "Recovery window estimate: usually {}–{} days hanging in total; \
                         remaining time unknown. No known expiry.",
                        HANG_DAYS.start(), HANG_DAYS.end()
                    ));
                    if matches!(state, SwarmIncidentState::Available | SwarmIncidentState::RecoveryQueued) {
                        let available = state == SwarmIncidentState::Available;
                        if ui.add_enabled(
                            available,
                            egui::Button::new(if available { "Catch" } else { "Recovery queued" }).small(),
                        )
                        .on_hover_text(
                            "Request recovery from the last sighting. Readiness and costs are checked \
                             when requested; the swarm may have moved on."
                        )
                        .on_disabled_hover_text("Manage or cancel the existing recovery in Keepers.")
                        .clicked() {
                            action = Some(JobKind::Catch(entry.id));
                        }
                    }
                }
            }
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{MapKind, Queen, wild::Wild};

    fn rendered(app: &App) -> String {
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..3 {
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 900.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    panel(ui, app);
                },
            );
            text.clear();
            for shape in output.shapes {
                if let egui::epaint::Shape::Text(t) = shape.shape {
                    text.push_str(t.galley.job.text.as_str());
                    text.push('\n');
                }
            }
        }
        text
    }

    #[test]
    fn incident_panel_shows_observations_not_hidden_swarms_or_expiry() {
        let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
        app.wild = Wild::default();
        let pos = app.apiaries[0].pos;
        let id = app
            .wild
            .hang(pos, 800.0, Queen::default(), app.clock.tick, false);
        assert!(!rendered(&app).contains(&format!("Swarm #{id}")));
        app.wild.look(app.clock.tick, |_| true);
        let seen = rendered(&app);
        assert!(seen.contains(&format!("Swarm #{id}")), "{seen}");
        assert!(seen.contains("Source unknown"), "{seen}");
        assert!(seen.contains("remaining time unknown"), "{seen}");
        assert!(
            seen.contains("Catch"),
            "the action must be included: {seen}"
        );
        app.wild.swarms[0].leaves = u64::MAX;
        assert_eq!(
            rendered(&app),
            seen,
            "hidden expiry must not change the notebook"
        );
        app.wild.swarms[0].gone = true;
        assert_eq!(
            rendered(&app),
            seen,
            "hidden departure must not change any notebook text, including the action"
        );
        app.wild.swarms[0].gone = false;
        let stores = &mut app.apiaries[0].stores;
        stores.boxes[0] = 1;
        stores.lids[0] = 1;
        stores.floors[0] = 1;
        app.queue_wild_work(JobKind::Catch(id));
        assert!(app.swarm_recovery_queued(id));
        let queued = rendered(&app);
        assert!(queued.contains("Recovery queued"), "{queued}");
        assert!(!queued.contains("Catch"), "{queued}");
        app.wild.swarms[0].gone = true;
        assert_eq!(
            rendered(&app),
            queued,
            "queued rendering is observation-only too"
        );
        app.wild.look(app.clock.tick + 1, |_| true);
        let gone = rendered(&app);
        assert!(gone.contains("Departed"), "{gone}");
        assert!(!gone.contains("Catch"), "{gone}");
    }
}

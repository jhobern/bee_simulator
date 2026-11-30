//! Read-only incident projections use the existing job queues, not saved flags.
use super::keepers::Work;
use super::*;
use crate::sim::wild::{SwarmIncident, SwarmOutcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwarmIncidentState {
    Available,
    RecoveryQueued,
    Recovered,
    Departed,
    Unknown,
}

impl App {
    pub fn swarm_incident_state(&self, incident: &SwarmIncident) -> SwarmIncidentState {
        match incident.outcome {
            Some((SwarmOutcome::Recovered, _)) => SwarmIncidentState::Recovered,
            Some((SwarmOutcome::Departed, _)) => SwarmIncidentState::Departed,
            None if self.swarm_recovery_queued(incident.id) => SwarmIncidentState::RecoveryQueued,
            None if self
                .wild
                .swarms
                .iter()
                .any(|s| s.id == incident.id && s.seen.is_some()) =>
            {
                SwarmIncidentState::Available
            }
            None => SwarmIncidentState::Unknown,
        }
    }

    /// Follow stable identity, never a historical yard/hive index. A missing
    /// source remains a historical label rather than linking another colony.
    pub fn swarm_incident_source(&self, incident: &SwarmIncident) -> Option<(usize, usize)> {
        let id = incident.source.as_ref()?.hive_id;
        if id == 0 {
            return None;
        }
        self.apiaries.iter().enumerate().find_map(|(ai, ap)| {
            ap.hives
                .iter()
                .position(|h| h.work_id == id && !h.is_dead())
                .map(|hi| (ai, hi))
        })
    }

    pub fn swarm_recovery_queued(&self, id: u32) -> bool {
        let kind = JobKind::Catch(id);
        self.jobs.iter().any(|j| j.kind == kind)
            || self.workforce.keepers.iter().any(|k| {
                k.queue
                    .iter()
                    .chain(k.current.iter().map(|c| &c.assignment))
                    .chain(k.delivery.iter().map(|d| &d.assignment))
                    .any(|j| matches!(j.work, Work::Wild { kind: other, .. } if other == kind))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> App {
        let mut app = App::with_seed_map(42, MapKind::Procedural { w: 32, h: 32 });
        app.clock.tick = TICKS_PER_DAY / 2;
        app.wild = Wild::default();
        let stores = &mut app.apiaries[0].stores;
        stores.boxes[0] = 2;
        stores.lids[0] = 2;
        stores.floors[0] = 2;
        app
    }

    fn sight(app: &mut App) -> u32 {
        let home = app.apiaries[0].pos;
        let site = hex::neighbors(home.0, home.1)
            .into_iter()
            .find(|&(x, y)| app.world.get(x, y).is_some())
            .unwrap();
        let id = app
            .wild
            .hang(site, 800.0, Queen::default(), app.clock.tick, false);
        app.wild.look(app.clock.tick, |_| true);
        id
    }

    fn state(app: &App) -> SwarmIncidentState {
        app.swarm_incident_state(&app.wild.incidents.entries[0])
    }

    fn step(app: &mut App) {
        app.clock.advance();
        app.step_keepers();
    }

    fn reload(app: &App) -> App {
        let bytes = app.encode_save().unwrap();
        let mut restored = game();
        restored.apply_snapshot(App::decode_save(&bytes).unwrap());
        restored
    }

    #[test]
    fn incident_pre_wild_save_is_partial_not_a_fresh_history() {
        let mut app = game();
        let mut save = app.save_snapshot();
        save.wild = None;
        app.apply_snapshot(save);
        assert!(app.wild.incidents.partial);
        assert!(app.wild.incidents.entries.is_empty());
    }

    #[test]
    fn incident_queue_cancel_reload_and_stale_sighting() {
        let mut app = game();
        let id = sight(&mut app);
        app.queue_wild_work(JobKind::Catch(id));
        app.queue_wild_work(JobKind::Catch(id));
        assert_eq!(app.workforce.keepers[0].queue.len(), 1);
        assert_eq!(state(&app), SwarmIncidentState::RecoveryQueued);
        let mut app = reload(&app);
        assert_eq!(state(&app), SwarmIncidentState::RecoveryQueued);
        app.edit_work_queue(0, 0, None);
        assert_eq!(state(&app), SwarmIncidentState::Available);
        app.wild.swarms[0].gone = true;
        assert_eq!(
            state(&app),
            SwarmIncidentState::Available,
            "hidden departure stays hidden"
        );
        app.wild.look(app.clock.tick, |_| true);
        assert_eq!(state(&app), SwarmIncidentState::Departed);
        let app = reload(&app);
        assert_eq!(state(&app), SwarmIncidentState::Departed);
        assert!(app.wild.swarms.is_empty());
    }

    #[test]
    fn incident_active_cancellation_does_not_claim_recovery() {
        let mut app = game();
        let id = sight(&mut app);
        app.workforce.keepers[0].at = app.wild.swarms[0].pos;
        app.queue_wild_work(JobKind::Catch(id));
        step(&mut app);
        assert!(app.workforce.keepers[0].current.is_some());
        app.cancel_work(0);
        assert_eq!(state(&app), SwarmIncidentState::Available);
        assert_eq!(app.apiaries[0].stores.boxes[0], 2);
        assert_eq!(state(&reload(&app)), SwarmIncidentState::Available);
    }

    #[test]
    fn incident_late_keeper_arrival_preserves_failure_and_records_observation_time() {
        let mut app = game();
        let id = sight(&mut app);
        let hives = app.apiaries[0].hives.len();
        app.queue_wild_work(JobKind::Catch(id));
        step(&mut app);
        assert!(app.workforce.keepers[0].journey.is_some());
        app.wild.swarms[0].gone = true;
        let departed_before = app.clock.tick;
        let mut app = reload(&app);
        for _ in 0..TICKS_PER_DAY {
            step(&mut app);
            if app.workforce.completed > 0 {
                break;
            }
        }
        assert!(app.workforce.notices.back().unwrap().failed);
        assert_eq!(app.apiaries[0].hives.len(), hives);
        assert_eq!(app.apiaries[0].stores.boxes[0], 2);
        assert_eq!(state(&app), SwarmIncidentState::Departed);
        assert!(app.wild.incidents.entries[0].outcome.unwrap().1 > departed_before);
        assert!(!app.swarm_recovery_queued(id));
        assert_eq!(state(&reload(&app)), SwarmIncidentState::Departed);
    }

    #[test]
    fn incident_capture_is_single_persistent_outcome_through_return_delivery() {
        let mut app = game();
        let id = sight(&mut app);
        let before = app.apiaries[0].hives.len();
        app.queue_wild_work(JobKind::Catch(id));
        for _ in 0..TICKS_PER_DAY * 3 {
            step(&mut app);
            if app.workforce.keepers[0].delivery.is_some() {
                break;
            }
        }
        assert!(app.workforce.keepers[0].delivery.is_some());
        assert_eq!(state(&app), SwarmIncidentState::Recovered);
        assert!(app.wild.swarms.is_empty());
        assert_eq!(app.apiaries[0].hives.len(), before);
        let captured = app.wild.incidents.entries[0].outcome;
        let mut app = reload(&app);
        for _ in 0..TICKS_PER_DAY * 3 {
            step(&mut app);
            if app.workforce.keepers[0].delivery.is_none() {
                break;
            }
        }
        assert_eq!(app.apiaries[0].hives.len(), before + 1);
        assert_eq!(app.wild.incidents.entries.len(), 1);
        assert_eq!(app.wild.incidents.entries[0].outcome, captured);
        assert_eq!(
            app.workforce.notices.iter().filter(|n| !n.failed).count(),
            1
        );
        assert!(!app.swarm_recovery_queued(id));
    }

    #[test]
    fn incident_owned_source_survives_move_removal_and_save() {
        let mut app = game();
        app.apiaries[0].hives[0].swarm_out = Some((700, Queen::default()));
        app.step_wild();
        let entry = app.wild.incidents.entries[0].clone();
        assert!(entry.source.is_some());
        assert_eq!(app.swarm_incident_source(&entry), Some((0, 0)));
        let source = app.apiaries[0].hives.remove(0);
        let mut yard = crate::sim::apiary::Apiary::with_hive(source);
        yard.pos.0 += 1;
        app.apiaries.push(yard);
        assert_eq!(app.swarm_incident_source(&entry), Some((1, 0)));
        let mut app = reload(&app);
        assert_eq!(app.swarm_incident_source(&entry), Some((1, 0)));
        app.apiaries[1].hives[0].bees.clear();
        app.apiaries[1].hives[0].counts.eggs = 0;
        app.apiaries[1].hives[0].counts.larvae = 0;
        app.apiaries[1].hives[0].counts.capped = 0;
        assert_eq!(
            app.swarm_incident_source(&entry),
            None,
            "dead source is not a live link"
        );
        app.apiaries[1].hives.clear();
        assert_eq!(app.swarm_incident_source(&entry), None);
        assert_eq!(app.wild.incidents.entries[0].source, entry.source);
    }
}

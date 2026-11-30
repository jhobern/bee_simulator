//! A bounded notebook of observations, not another model of live swarms.
use super::{Sighting, Swarm};
use serde::{Deserialize, Serialize};

/// Like the colony log, retain the newest 60 entries, dropping the oldest.
/// Repeat sightings update an entry but do not change its retention order.
pub const INCIDENT_LIMIT: usize = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwarmSource {
    pub hive_id: u64,
    /// A historical label, never an index used to find a current colony.
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwarmOutcome {
    Recovered,
    Departed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwarmIncident {
    pub id: u32,
    pub pos: (i32, i32),
    pub source: Option<SwarmSource>,
    pub from_player: bool,
    /// Unknown for a sighting imported from an old save.
    pub discovered_at: Option<u64>,
    pub seen: Sighting,
    /// Observation time, not the hidden time at which the swarm left.
    pub outcome: Option<(SwarmOutcome, u64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SwarmHistory {
    pub entries: Vec<SwarmIncident>,
    pub started_at: Option<u64>,
    pub partial: bool,
}

impl Default for SwarmHistory {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            started_at: None,
            partial: true,
        }
    }
}

impl SwarmHistory {
    pub(super) fn import_known(&mut self, tick: u64, swarms: &[Swarm]) {
        if self.started_at.is_some() {
            return;
        }
        self.started_at = Some(tick);
        for swarm in swarms {
            if let Some(seen) = swarm.seen {
                self.observe(swarm, seen, None, true);
            }
        }
    }

    pub(super) fn observe(
        &mut self,
        swarm: &Swarm,
        seen: Sighting,
        discovered_at: Option<u64>,
        fresh: bool,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == swarm.id) {
            entry.seen = seen;
        } else if fresh {
            self.entries.push(SwarmIncident {
                id: swarm.id,
                pos: swarm.pos,
                source: swarm.source.clone(),
                from_player: swarm.from_player,
                discovered_at,
                seen,
                outcome: None,
            });
            if self.entries.len() > INCIDENT_LIMIT {
                self.entries.remove(0);
            }
        }
    }

    /// Only call after actually observing absence or successfully capturing.
    /// Repeated observations cannot rewrite a resolved incident.
    pub fn resolve(&mut self, id: u32, outcome: SwarmOutcome, tick: u64) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id)
            && entry.outcome.is_none()
        {
            entry.outcome = Some((outcome, tick));
        }
    }

    pub fn new_game(tick: u64) -> Self {
        Self {
            started_at: Some(tick),
            partial: false,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Queen;
    use crate::sim::wild::Wild;

    fn swarm(wild: &mut Wild) -> u32 {
        wild.hang((4, 5), 800.0, Queen::default(), 0, false)
    }

    #[test]
    fn incident_visibility_dedup_and_observed_departure() {
        let mut wild = Wild::default();
        let id = swarm(&mut wild);
        wild.look(10, |_| false);
        assert!(wild.incidents.entries.is_empty());
        wild.look(20, |_| true);
        let first = wild.incidents.entries[0].clone();
        assert_eq!(first.source, None);
        assert_eq!(first.discovered_at, Some(20));
        wild.look(30, |_| true);
        assert_eq!(wild.incidents.entries.len(), 1);
        assert_eq!(wild.incidents.entries[0].discovered_at, Some(20));
        assert_eq!(wild.incidents.entries[0].seen.at, 30);
        wild.swarms[0].gone = true;
        wild.look(40, |_| false);
        assert_eq!(wild.incidents.entries[0].outcome, None);
        wild.look(50, |_| true);
        assert!(wild.swarms.is_empty());
        assert_eq!(
            wild.incidents.entries[0].outcome,
            Some((SwarmOutcome::Departed, 50))
        );
        wild.incidents.resolve(id, SwarmOutcome::Departed, 60);
        assert_eq!(wild.incidents.entries[0].outcome.unwrap().1, 50);
        swarm(&mut wild);
        wild.swarms[0].gone = true;
        wild.look(70, |_| true);
        assert_eq!(
            wild.incidents.entries.len(),
            1,
            "never records unseen departures"
        );
    }

    #[test]
    fn incident_retention_does_not_resurrect_evicted_live_sightings() {
        let mut wild = Wild::default();
        for tick in 0..(INCIDENT_LIMIT + 4) {
            swarm(&mut wild);
            wild.look(tick as u64, |_| true);
        }
        let retained: Vec<_> = wild.incidents.entries.iter().map(|e| e.id).collect();
        assert_eq!(retained.len(), INCIDENT_LIMIT);
        wild.look(100, |_| true);
        assert_eq!(
            retained,
            wild.incidents
                .entries
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn incident_old_save_import_does_not_invent_discovery_or_source() {
        let mut wild = Wild::default();
        swarm(&mut wild);
        wild.look(20, |_| true);
        let mut old = serde_json::to_value(&wild).unwrap();
        old.as_object_mut().unwrap().remove("incidents");
        old["swarms"][0].as_object_mut().unwrap().remove("source");
        let mut restored: Wild = serde_json::from_value(old).unwrap();
        restored.initialize_incidents(100);
        assert!(restored.incidents.partial);
        let entry = &restored.incidents.entries[0];
        assert_eq!(entry.discovered_at, None);
        assert_eq!(entry.seen.at, 20);
        assert_eq!(entry.source, None);
        restored.look(120, |_| true);
        assert_eq!(restored.incidents.entries.len(), 1);
        assert_eq!(restored.incidents.entries[0].discovered_at, None);
    }
}

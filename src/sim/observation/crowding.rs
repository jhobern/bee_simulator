//! Full-inspection evidence, never a query of the current comb.
use super::{CROWDED_CELLS, Observation, STALE_DAYS};
use crate::sim::interior::{Cell, FRAMES_PER_BOX, Frame};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceObserved {
    pub drawn_empty: usize,
    pub foundation: usize,
    pub food: usize,
    pub brood: usize,
    pub pollen: usize,
    pub capped_honey: usize,
    /// A recorded slot, not a stable frame identity or a promise of yield.
    pub honey_frame: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrowdingObserved {
    pub queen_accessible: SpaceObserved,
    pub other: SpaceObserved,
    /// None means inspected and absent; a missing CrowdingObserved is unknown.
    pub excluder_above: Option<usize>,
    pub frames: usize,
    pub automatic_harvest_frames: usize,
}

/// Shared with the standing-order inspection path. Do not change its threshold.
pub(crate) fn automatic_harvest_candidate(index: usize, frame: &Frame) -> bool {
    index >= FRAMES_PER_BOX
        && frame.count(|c| matches!(c, Cell::CappedHoney(_))) as f32
            >= frame.cells.len() as f32 * 0.8
}

impl CrowdingObserved {
    fn next_step(self) -> String {
        let q = self.queen_accessible;
        if q.drawn_empty as f32 >= CROWDED_CELLS {
            "Drawn laying space was available; no space action indicated by this check.".into()
        } else if self.excluder_above.is_some() && self.other.drawn_empty > 0 {
            "Recheck compatible same-depth empty drawn frames above the observed excluder for a safe swap below it.".into()
        } else if q.food > q.brood + q.pollen
            && let Some(frame) = q.honey_frame
        {
            format!(
                "Food-bound: open recorded frame {}; check remaining food and extract suitable honey to reopen drawn cells. Recheck contents first.",
                frame + 1
            )
        } else if q.brood + q.pollen > 0 && q.brood + q.pollen >= q.food {
            "Brood/pollen-bound: review distribution and drawn-comb transfers, or assess a suitable split; harvesting is not the main remedy.".into()
        } else if q.foundation > 0 {
            "Foundation is not laying space yet: check stores and allow time and food for drawing before adding more.".into()
        } else if q.food > 0 && q.honey_frame.is_none() {
            "Food-bound without recorded harvestable honey: recheck nectar/syrup and food distribution before choosing a remedy.".into()
        } else if self.frames >= FRAMES_PER_BOX * crate::sim::interior::MAX_BOXES {
            "Laying space low at the recorded box limit: review safe drawn-comb transfers or a suitable split.".into()
        } else {
            "Laying space low: recheck safe drawn-comb transfers or add capacity accessible to the queen if needed.".into()
        }
    }

    pub(crate) fn inspect(frames: &[Frame], queen_limit: usize, excluder: Option<usize>) -> Self {
        let mut reading = Self {
            queen_accessible: SpaceObserved::default(),
            other: SpaceObserved::default(),
            excluder_above: excluder,
            frames: frames.len(),
            automatic_harvest_frames: 0,
        };
        for (fi, frame) in frames.iter().enumerate() {
            reading.automatic_harvest_frames += usize::from(automatic_harvest_candidate(fi, frame));
            let zone = if fi < queen_limit {
                &mut reading.queen_accessible
            } else {
                &mut reading.other
            };
            for cell in &frame.cells {
                if cell.is_bare() {
                    zone.foundation += 1;
                } else if cell.is_comb() {
                    zone.drawn_empty += 1;
                } else if cell.is_brood() {
                    zone.brood += 1;
                } else if cell.is_pollen_store() {
                    zone.pollen += 1;
                } else {
                    zone.food += 1;
                }
                if cell.is_capped_honey() {
                    zone.capped_honey += 1;
                }
                if cell.is_honey() {
                    zone.honey_frame.get_or_insert(fi);
                }
            }
        }
        reading
    }
}

/// Shared by observed advice and the existing direct-open harvest preview.
pub fn harvest_space_advice() -> String {
    format!(
        "Extraction reopens drawn honey/nectar cells immediately; cut comb leaves foundation, \
         not laying space. Both discard uncapped nectar on harvested frames. \
         Check the open-frame harvest preview for yield, discarded nectar and remaining food; \
         no automatic food reserve is protected. Redrawing takes time and consumes food \
         (about {:.0}% of a full honey cell per cell drawn). That food use can free cells elsewhere, \
         but building, where food is taken and incoming forage determine any gain; \
         immediate queen-accessible space is not guaranteed.",
        crate::sim::hive::FOOD_PER_COMB / crate::sim::interior::CELL_UNITS * 100.0
    )
}

impl Observation {
    /// Compact result text; detailed evidence and trade-offs remain in the expandable views.
    pub fn crowding_summary(&self, now: u64) -> String {
        let Some(snapshot) = self.last else {
            return "Space unknown: arrange a full inspection.".into();
        };
        let days = self.days_since(now).unwrap_or(0.0);
        let Some(space) = snapshot.crowding else {
            return format!(
                "Space detail unknown in the inspection {days:.1}d ago; inspect again."
            );
        };
        if days >= STALE_DAYS {
            return format!(
                "Space inspection {days:.1}d ago is stale; inspect again before choosing a remedy."
            );
        }
        format!("Space inspection {days:.1}d ago: {}", space.next_step())
    }

    /// The same dated diagnosis for work results and dashboards. It accepts no live hive state.
    pub fn crowding_diagnosis(&self, now: u64) -> String {
        let Some(snapshot) = self.last else {
            return "Space unknown: arrange a full inspection to check drawn comb, foundation and occupancy.".into();
        };
        let days = self.days_since(now).unwrap_or(0.0);
        let Some(space) = snapshot.crowding else {
            return format!(
                "Space detail unknown in the inspection {days:.1}d ago; inspect again. \
                 Legacy laying/storage estimates do not identify usable drawn space or occupancy."
            );
        };
        let q = space.queen_accessible;
        let o = space.other;
        let cells = |n: usize| crate::units::brood_cells(n as f32);
        let mut text = format!(
            "Space at inspection {days:.1}d ago ({} frames): {} queen-accessible empty drawn cells; \
             {} other empty drawn cells; {} foundation cells ({} queen-accessible). \
             Queen-accessible occupancy: {} food, {} brood, {} pollen cells. \
             Other occupancy: {} food, {} brood, {} pollen cells.",
            space.frames,
            cells(q.drawn_empty),
            cells(o.drawn_empty),
            cells(q.foundation + o.foundation),
            cells(q.foundation),
            cells(q.food),
            cells(q.brood),
            cells(q.pollen),
            cells(o.food),
            cells(o.brood),
            cells(o.pollen)
        );
        match space.excluder_above {
            Some(box_index) => text.push_str(&format!(
                " Queen excluder observed above box {}.",
                box_index + 1
            )),
            None => text.push_str(" No excluder observed."),
        }
        if days >= STALE_DAYS {
            text.push_str(" Stale evidence: inspect again before choosing a remedy.");
        } else {
            text.push(' ');
            text.push_str(&space.next_step());
        }
        if (q.drawn_empty as f32) < CROWDED_CELLS {
            if space.excluder_above.is_some() && o.drawn_empty > 0 {
                text.push_str(
                    " Review empty drawn frames above the observed excluder: move a compatible \
                     same-depth frame below it if a safe swap is available. Check brood, food and \
                     the queen before swapping; scattered empty cells are not necessarily an empty frame."
                );
            }
            if q.food > q.brood + q.pollen {
                if let Some(fi) = q.honey_frame {
                    text.push_str(&format!(
                        " Food occupied most of the used laying area. Open recorded frame {} \
                         to check suitable honey for extraction and reopen drawn cells \
                         where the queen could reach them. Preserve enough food.",
                        fi + 1
                    ));
                } else {
                    text.push_str(
                        " Food occupied most of the used laying area, but no harvestable honey was \
                         recorded there. Review ripening nectar/syrup and food distribution; \
                         extraction is not yet a supported remedy.",
                    );
                }
            } else if q.brood + q.pollen > 0 {
                text.push_str(
                    " Brood/pollen dominated the occupied laying area. Review their distribution \
                     and compatible drawn-comb transfers, or assess a suitable split; \
                     harvesting is not the main remedy. Do not destroy brood or pollen stores.",
                );
            }
            if q.foundation > 0 {
                text.push_str(
                    " Existing queen-accessible foundation needs time and food to be drawn; \
                     it is not usable laying space yet. Check stores and drawing progress \
                     before adding more foundation.",
                );
            } else if o.foundation > 0 {
                text.push_str(
                    " Foundation outside the observed laying area does not open laying space \
                     there. Review compatible drawn-comb transfers or capacity accessible to the queen."
                );
            } else if q.drawn_empty + o.drawn_empty + o.foundation == 0 {
                text.push_str(" No unoccupied capacity was recorded.");
                if space.frames >= FRAMES_PER_BOX * crate::sim::interior::MAX_BOXES {
                    text.push_str(
                        " The recorded stack was at its box limit; if extraction or safe \
                         drawn-comb transfers cannot help, review a suitable split instead of another box.",
                    );
                } else {
                    text.push_str(
                        " If extraction or a safe drawn-comb transfer cannot help, review \
                         adding capacity where the queen can reach it.",
                    );
                }
            }
        } else {
            text.push_str(" Queen-accessible drawn space was available in these recorded checks.");
        }
        if (q.drawn_empty as f32) < CROWDED_CELLS || q.drawn_empty + o.drawn_empty == 0 {
            text.push_str(&format!(
                " Automatic harvest only considers inspected frames above the first box with \
                 at least 80% capped-honey cells: {} qualified at this inspection. \
                 Large mixed stores may not qualify.",
                space.automatic_harvest_frames
            ));
            if q.honey_frame.is_some() || o.honey_frame.is_some() {
                text.push(' ');
                text.push_str(&harvest_space_advice());
            }
        }
        text.push_str(
            " Recorded slots and conditions are plans, not current facts: open the colony to \
             recheck frame depth, contents and food before acting; execution revalidates the job.",
        );
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::interior::{CELL_UNITS, Material};
    use crate::sim::{Hive, TICKS_PER_DAY};
    use rand::{SeedableRng, rngs::StdRng};

    fn hive(boxes: usize, fill: Cell) -> Hive {
        let mut hive = Hive::new((10, 10), 0, &mut StdRng::seed_from_u64(42));
        for _ in 1..boxes {
            assert!(hive.add_box_of(true, Material::Pine));
        }
        for frame in &mut hive.frames {
            frame.cells.fill(fill);
        }
        hive.recount();
        hive
    }

    #[test]
    fn crowding_no_excluder_mixed_food_bound_campaign_stacks_offer_extraction_not_excluder_work() {
        for boxes in [3, 4] {
            let mut hive = hive(boxes, Cell::Nectar(CELL_UNITS));
            for frame in &mut hive.frames {
                let half = frame.cells.len() / 2;
                frame.cells[..half].fill(Cell::CappedHoney(CELL_UNITS));
            }
            hive.recount();
            hive.inspect(0);
            let snapshot = hive.obs.last.unwrap();
            let space = snapshot.crowding.unwrap();
            assert_eq!(space.frames, boxes * FRAMES_PER_BOX);
            assert_eq!(space.queen_accessible.drawn_empty, 0);
            assert_eq!(space.other, SpaceObserved::default());
            assert_eq!(space.automatic_harvest_frames, 0);
            assert_eq!(snapshot.storage_room, Some(0.0));
            let advice = hive.obs.crowding_diagnosis(0);
            assert!(advice.contains("Open recorded frame 1"));
            assert!(advice.contains("0 qualified"));
            assert!(advice.contains("cut comb leaves foundation"));
            assert!(advice.contains("consumes food"));
            assert!(!advice.contains("below it"));
            assert!(!advice.contains("Review empty drawn frames above"));
            assert_eq!(advice.contains("at its box limit"), boxes == 4);
        }
    }

    #[test]
    fn crowding_excluder_drawn_other_space_and_foundation_are_distinct() {
        let mut hive = hive(2, Cell::Syrup(CELL_UNITS));
        hive.queen_excluder = Some(0);
        hive.frames[FRAMES_PER_BOX].cells.fill(Cell::Comb);
        hive.frames[FRAMES_PER_BOX + 1].cells.fill(Cell::Bare);
        hive.recount();
        hive.inspect(0);
        let reading = hive.obs.last.unwrap();
        let space = reading.crowding.unwrap();
        let capacity = hive.frames[0].cells.len();
        assert_eq!(space.queen_accessible.drawn_empty, 0);
        assert_eq!(space.other.drawn_empty, capacity);
        assert_eq!(space.other.foundation, capacity);
        assert_eq!(reading.storage_room, Some((2 * capacity) as f32));
        let advice = hive.obs.crowding_diagnosis(0);
        assert!(advice.contains("same-depth"));
        assert!(advice.contains("below it"));
        assert!(advice.contains("no harvestable honey"));
        assert!(advice.contains("Foundation outside"));
        assert!(!advice.contains("Open recorded frame"));

        hive.queen_excluder = None;
        hive.inspect(0);
        assert_eq!(
            hive.obs
                .last
                .unwrap()
                .crowding
                .unwrap()
                .queen_accessible
                .drawn_empty,
            capacity
        );
        assert!(!hive.obs.crowding_diagnosis(0).contains("below it"));
    }

    #[test]
    fn crowding_foundation_and_brood_pollen_need_different_remedies() {
        let mut hive = hive(1, Cell::Bare);
        hive.inspect(0);
        let reading = hive.obs.last.unwrap();
        assert_eq!(reading.laying_room, 0.0);
        assert!(reading.storage_room.unwrap() > CROWDED_CELLS);
        let advice = hive.obs.crowding_diagnosis(0);
        assert!(advice.contains("needs time and food"));
        assert!(!advice.contains("No unoccupied capacity"));
        assert!(!advice.contains("Open recorded frame"));

        for (i, frame) in hive.frames.iter_mut().enumerate() {
            frame.cells.fill(if i < 4 {
                Cell::Egg { age: 0 }
            } else {
                Cell::BeeBread(CELL_UNITS)
            });
        }
        hive.recount();
        hive.inspect(0);
        let space = hive.obs.last.unwrap().crowding.unwrap();
        assert!(space.queen_accessible.pollen > 0);
        assert_eq!(space.queen_accessible.food, 0);
        let advice = hive.obs.crowding_diagnosis(0);
        assert!(advice.contains("Brood/pollen dominated"));
        assert!(advice.contains("suitable split"));
        assert!(!advice.contains("Open recorded frame"));
    }

    #[test]
    fn crowding_reads_only_persisted_evidence_and_legacy_detail_stays_unknown() {
        let mut hive = hive(2, Cell::CappedHoney(CELL_UNITS));
        assert!(
            hive.snapshot(0).crowding.is_none(),
            "quick/sensor snapshots cannot learn space"
        );
        hive.inspect(0);
        let original = hive.obs.crowding_diagnosis(0);
        let bytes = rmp_serde::to_vec_named(&hive.obs).unwrap();
        let restored: Observation = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(restored.crowding_diagnosis(0), original);
        hive.frames.clear();
        hive.queen_excluder = Some(0);
        assert_eq!(
            hive.obs.crowding_diagnosis(0),
            original,
            "no current frame/configuration lookup"
        );
        let stale = hive.obs.crowding_diagnosis(9 * TICKS_PER_DAY);
        assert!(stale.contains("9.0d ago"));
        assert!(stale.contains("Stale evidence: inspect again"));
        assert!(stale.contains("not current facts"));
        let summary = hive.obs.crowding_summary(9 * TICKS_PER_DAY);
        assert!(summary.contains("stale"));
        assert!(summary.contains("inspect again"));
        assert!(!summary.contains("extract"));

        let mut old = serde_json::to_value(hive.obs.last.unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("crowding");
        let legacy = serde_json::from_value(old).unwrap();
        let mut obs = Observation::default();
        obs.inspect(legacy);
        assert!(obs.last.unwrap().crowding.is_none());
        assert_eq!(
            obs.storage_room(0).value(),
            Some(0.0),
            "standing-order meaning unchanged"
        );
        assert!(obs.crowding_diagnosis(0).contains("Space detail unknown"));
        assert!(!obs.crowding_diagnosis(0).contains("No excluder observed"));
        assert!(obs.crowding_summary(0).contains("unknown"));
        assert!(!obs.crowding_summary(0).contains("excluder"));
    }

    #[test]
    fn crowding_automatic_candidates_preserve_first_box_and_eighty_percent_boundary() {
        let mut hive = hive(2, Cell::Nectar(CELL_UNITS));
        hive.frames[0].cells.fill(Cell::CappedHoney(CELL_UNITS));
        let frame = &mut hive.frames[FRAMES_PER_BOX];
        let threshold = frame.cells.len() * 4 / 5;
        frame.cells[..threshold - 1].fill(Cell::CappedHoney(CELL_UNITS));
        hive.recount();
        assert_eq!(
            hive.inspection_snapshot(0)
                .crowding
                .unwrap()
                .automatic_harvest_frames,
            0
        );
        hive.frames[FRAMES_PER_BOX].cells[threshold - 1] = Cell::CappedHoney(CELL_UNITS);
        hive.recount();
        assert_eq!(
            hive.inspection_snapshot(0)
                .crowding
                .unwrap()
                .automatic_harvest_frames,
            1
        );
        for frame in &mut hive.frames {
            frame.cells.fill(Cell::Honey(CELL_UNITS));
        }
        hive.recount();
        hive.inspect(0);
        let space = hive.obs.last.unwrap().crowding.unwrap();
        assert_eq!(
            space.automatic_harvest_frames, 0,
            "ripe but uncapped is not an automatic candidate"
        );
        assert_eq!(space.queen_accessible.capped_honey, 0);
        assert!(
            hive.obs
                .crowding_diagnosis(0)
                .contains("Open recorded frame 1")
        );
    }
}

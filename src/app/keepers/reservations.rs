use super::*;

impl App {
    pub(super) fn reserve_work(&mut self, job: &Assignment) -> Result<Reservation, String> {
        if let Work::InspectThen { work, .. } = &job.work {
            return self.reserve_work(&Assignment {
                work: *work.clone(),
                ..job.clone()
            });
        }
        let hi = self.work_hive(job)?;
        let ap = &self.apiaries[job.apiary];
        let mut r = Reservation::default();
        match &job.work {
            Work::RearQueens { .. } => r.cash = super::super::breeding::REARING_BATCH_COST,
            Work::RequeenReared { queen } | Work::SellRearedQueen { queen } => {
                let i = self.reared_queen_index(job.apiary, *queen)?;
                r.queen = Some(self.workforce.breeding.queens[i].queen);
            }
            Work::Install(instrument) => r.cash = instrument.cost(),
            Work::Pack => {
                r.jars = Self::packable(&ap.stores);
                let mut jars = r.jars;
                for kind in Honey::ALL {
                    let n = (ap.stores.honey_of(kind) / HONEY_PER_JAR).min(jars);
                    if n > 0 {
                        r.honey.push((kind, n * HONEY_PER_JAR));
                    }
                    jars -= n;
                }
            }
            Work::Wild { kind, at } => {
                r.cash = wild::fuel(ap.pos, *at) + kind.fee();
                if kind.needs_hive() {
                    let (bt, lt, ft) = self
                        .spare_woodenware(job.apiary)
                        .ok_or("No spare box, lid and floor to reserve")?;
                    r.boxes[bt] = 1;
                    r.lids[lt] = 1;
                    r.floors[ft] = 1;
                }
            }
            Work::Feed => r.cash = FEED_COST,
            Work::Patty => r.cash = PATTY_COST,
            Work::Requeen(g) => r.cash = g.cost(),
            Work::AddBox { deep, tier } => {
                if *tier >= N_TIERS {
                    return Err("Unknown material".into());
                }
                if *deep {
                    r.boxes[*tier] = 1;
                } else {
                    r.half_boxes[*tier] = 1;
                }
            }
            Work::Split { queen, .. } => {
                let (bt, lt, ft) = self
                    .spare_woodenware(job.apiary)
                    .ok_or("No spare box, lid and floor to reserve")?;
                r.boxes[bt] = 1;
                r.lids[lt] = 1;
                r.floors[ft] = 1;
                r.cash = queen.map_or(0, QueenGrade::cost);
            }
            Work::Upgrade => {
                let h = &ap.hives[hi];
                let mut available = ap.stores.clone();
                if let Some(t) = Self::best_above(&available.floors, h.floor.tier()) {
                    r.floors[t] += 1;
                }
                if let Some(t) = Self::best_above(&available.lids, h.lid.tier()) {
                    r.lids[t] += 1;
                }
                for bi in 0..h.boxes() {
                    let (stock, reserve) = if h.box_kind(bi) == BoxKind::Deep {
                        (&mut available.boxes, &mut r.boxes)
                    } else {
                        (&mut available.half_boxes, &mut r.half_boxes)
                    };
                    if let Some(t) = Self::best_above(stock, h.box_material(bi).tier()) {
                        stock[t] -= 1;
                        reserve[t] += 1;
                    }
                }
            }
            Work::Harvest { frames, .. } => {
                let h = &ap.hives[hi];
                let capacity: u32 = frames
                    .iter()
                    .filter_map(|&fi| h.frames.get(fi))
                    .map(|f| (f.cells.len() as f32 * crate::sim::interior::CELL_UNITS) as u32)
                    .sum();
                r.jars = ap
                    .stores
                    .jars
                    .min(capacity / HONEY_PER_JAR)
                    .min(job.packing_limit());
            }
            _ => {}
        }
        if self.wallet < r.cash {
            return Err(format!("Need ${} to pay up front", r.cash));
        }
        for (stock, needed) in [
            (&ap.stores.boxes, &r.boxes),
            (&ap.stores.half_boxes, &r.half_boxes),
            (&ap.stores.lids, &r.lids),
            (&ap.stores.floors, &r.floors),
        ] {
            if stock.iter().zip(needed).any(|(have, need)| have < need) {
                return Err("Required woodenware is not available to reserve".into());
            }
        }
        self.wallet -= r.cash;
        if let Some(queen) = r.queen {
            let i = self.reared_queen_index(job.apiary, queen.id)?;
            self.workforce.breeding.queens.remove(i);
        }
        let stores = &mut self.apiaries[job.apiary].stores;
        for (stock, needed) in [
            (&mut stores.boxes, &r.boxes),
            (&mut stores.half_boxes, &r.half_boxes),
            (&mut stores.lids, &r.lids),
            (&mut stores.floors, &r.floors),
        ] {
            for (have, need) in stock.iter_mut().zip(needed) {
                *have -= need;
            }
        }
        stores.jars -= r.jars;
        for &(kind, n) in &r.honey {
            stores.take_honey(kind, n);
        }
        Ok(r)
    }

    pub(super) fn refund_work(&mut self, job: &Assignment) {
        let Some(r) = &job.reserved else { return };
        self.wallet += r.cash;
        if let Some(queen) = r.queen {
            self.workforce
                .breeding
                .queens
                .push(super::super::breeding::RearedQueen {
                    apiary: job.apiary,
                    queen,
                });
        }
        let stores = &mut self.apiaries[job.apiary].stores;
        for (stock, reserved) in [
            (&mut stores.boxes, &r.boxes),
            (&mut stores.half_boxes, &r.half_boxes),
            (&mut stores.lids, &r.lids),
            (&mut stores.floors, &r.floors),
        ] {
            for (have, amount) in stock.iter_mut().zip(reserved) {
                *have = have.saturating_add(*amount);
            }
        }
        stores.jars += r.jars;
        for &(kind, n) in &r.honey {
            stores.add_honey(kind, n);
        }
    }
}

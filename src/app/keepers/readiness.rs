use super::*;

/// Known equipment and stock only; never a forecast of unseen comb or bees.
#[derive(Clone, Debug, Default)]
pub struct Readiness {
    pub target: String,
    pub missing: Vec<String>,
    pub blocked: Vec<String>,
    pub stock: Vec<String>,
    pub reserved: Vec<String>,
    pub changes: Vec<String>,
    pub inspection_required: Vec<String>,
    pub can_queue_later: bool,
}

impl Readiness {
    pub fn ready(&self) -> bool {
        self.missing.is_empty() && self.blocked.is_empty()
    }

    pub fn problem(&self) -> String {
        self.blocked
            .iter()
            .chain(&self.missing)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[derive(Clone, Copy)]
pub(super) enum WoodenPart {
    Floor,
    Lid,
    Box { index: usize, deep: bool },
}

impl WoodenPart {
    fn stock(self, stores: &mut Stores) -> &mut [u16; N_TIERS] {
        match self {
            Self::Floor => &mut stores.floors,
            Self::Lid => &mut stores.lids,
            Self::Box { deep: true, .. } => &mut stores.boxes,
            Self::Box { deep: false, .. } => &mut stores.half_boxes,
        }
    }

    fn reserved(self, r: &mut Reservation) -> &mut [u16; N_TIERS] {
        match self {
            Self::Floor => &mut r.floors,
            Self::Lid => &mut r.lids,
            Self::Box { deep: true, .. } => &mut r.boxes,
            Self::Box { deep: false, .. } => &mut r.half_boxes,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Floor => "floor".into(),
            Self::Lid => "lid".into(),
            Self::Box { index, deep } => format!(
                "{} box {}",
                if deep { "deep" } else { "shallow" },
                index + 1
            ),
        }
    }
}

pub(super) struct Replacement {
    part: WoodenPart,
    from: usize,
    to: usize,
}

fn equipment_stock(stores: &Stores) -> Stores {
    Stores {
        boxes: stores.boxes,
        half_boxes: stores.half_boxes,
        lids: stores.lids,
        floors: stores.floors,
        ..Default::default()
    }
}

/// Bottom-up selection also allows a displaced box to improve a later box.
pub(super) fn upgrade_plan(h: &Hive, stores: &Stores) -> Vec<Replacement> {
    let mut available = equipment_stock(stores);
    let parts = [
        (WoodenPart::Floor, h.floor.tier()),
        (WoodenPart::Lid, h.lid.tier()),
    ];
    let mut plan = Vec::new();
    for (part, from) in parts.into_iter().chain((0..h.boxes()).map(|index| {
        (
            WoodenPart::Box {
                index,
                deep: h.box_kind(index) == BoxKind::Deep,
            },
            h.box_material(index).tier(),
        )
    })) {
        let stock = part.stock(&mut available);
        if let Some(to) = App::best_above(stock, from) {
            stock[to] -= 1;
            stock[from] = stock[from].saturating_add(1);
            plan.push(Replacement { part, from, to });
        }
    }
    plan
}

pub(super) fn upgrade_reservation(plan: &[Replacement]) -> Reservation {
    let mut r = Reservation::default();
    let mut displaced = Stores::default();
    for p in plan {
        let returns = p.part.stock(&mut displaced);
        if returns[p.to] > 0 {
            returns[p.to] -= 1;
        } else {
            p.part.reserved(&mut r)[p.to] += 1;
        }
        returns[p.from] = returns[p.from].saturating_add(1);
    }
    r
}

fn supplies(r: &Reservation) -> Vec<String> {
    let mut lines = Vec::new();
    if r.cash > 0 {
        lines.push(format!("${}", r.cash));
    }
    if let Some(queen) = r.queen {
        lines.push(format!("Queen {:06X}", queen.id & 0xFFFFFF));
    }
    for (name, amounts) in [
        ("deep box", r.boxes),
        ("shallow box", r.half_boxes),
        ("lid", r.lids),
        ("floor", r.floors),
    ] {
        for (tier, n) in amounts.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            lines.push(format!("{n} {} {name}", Material::from_tier(tier).name()));
        }
    }
    if r.jars > 0 {
        lines.push(format!("{} empty jars", r.jars));
    }
    for &(kind, n) in &r.honey {
        lines.push(format!(
            "{} {} bulk honey",
            crate::units::honey_mass(n as f32),
            kind.name()
        ));
    }
    lines
}

impl App {
    pub(crate) fn apply_woodenware_upgrade(&mut self) -> bool {
        let plan = upgrade_plan(self.current_hive(), &self.current_apiary().stores);
        let changed = !plan.is_empty();
        for p in plan {
            let stock = p.part.stock(&mut self.current_apiary_mut().stores);
            stock[p.to] -= 1;
            stock[p.from] = stock[p.from].saturating_add(1);
            let h = self.current_hive_mut();
            match p.part {
                WoodenPart::Floor => h.floor = Material::from_tier(p.to),
                WoodenPart::Lid => h.lid = Material::from_tier(p.to),
                WoodenPart::Box { index, .. } => {
                    h.set_box_material(index, Material::from_tier(p.to))
                }
            }
        }
        changed
    }

    pub fn work_readiness(&self, job: &Assignment) -> Readiness {
        let mut out = Readiness {
            target: self.work_label(job),
            ..Default::default()
        };
        let hi = match self.work_hive(job) {
            Ok(hi) => hi,
            Err(why) => {
                out.blocked.push(why);
                return out;
            }
        };
        let ap = &self.apiaries[job.apiary];
        let mut stores = Stores {
            jars: ap.stores.jars,
            honey: ap.stores.honey,
            honey_kinds: ap.stores.honey_kinds.clone(),
            extractor: ap.stores.extractor,
            ..equipment_stock(&ap.stores)
        };
        let mut cash = self.wallet;
        if let Some(r) = &job.reserved {
            out.reserved = supplies(r);
            cash = cash.saturating_add(r.cash);
            for (stock, held) in [
                (&mut stores.boxes, r.boxes),
                (&mut stores.half_boxes, r.half_boxes),
                (&mut stores.lids, r.lids),
                (&mut stores.floors, r.floors),
            ] {
                for (n, held) in stock.iter_mut().zip(held) {
                    *n = n.saturating_add(held);
                }
            }
            stores.jars = stores.jars.saturating_add(r.jars);
            for &(kind, n) in &r.honey {
                stores.add_honey(kind, n);
            }
        }
        out.stock = supplies(&Reservation {
            boxes: ap.stores.boxes,
            half_boxes: ap.stores.half_boxes,
            lids: ap.stores.lids,
            floors: ap.stores.floors,
            jars: ap.stores.jars,
            ..Default::default()
        });
        let mut reservation_requires_stock = false;
        match &job.work {
            Work::Upgrade => {
                let h = &ap.hives[hi];
                let plan = upgrade_plan(h, &stores);
                for p in &plan {
                    out.changes.push(format!("{}: {} → {}; displaced {} returns to this yard's stock (may be reused by a later box)",
                        p.part.label(), Material::from_tier(p.from).name(), Material::from_tier(p.to).name(), Material::from_tier(p.from).name()));
                }
                if plan.is_empty() {
                    let best = h.floor.tier() == N_TIERS - 1
                        && h.lid.tier() == N_TIERS - 1
                        && (0..h.boxes()).all(|i| h.box_material(i).tier() == N_TIERS - 1);
                    if best {
                        out.blocked
                            .push("Already best-tier woodenware; no upgrade is possible".into());
                    } else {
                        out.missing.push("No better woodenware at the planned yard. Buy or deliver higher-tier lids/floors or matching-depth boxes; same-tier parts and shallow boxes cannot upgrade a deep box".into());
                    }
                }
            }
            Work::AddBox { deep, tier } => {
                reservation_requires_stock = true;
                if *tier >= N_TIERS {
                    out.blocked.push("Unknown material".into());
                } else {
                    let depth = if *deep { "deep" } else { "shallow" };
                    out.changes.push(format!(
                        "Add one {} {depth} box with foundation, not drawn comb",
                        Material::from_tier(*tier).name()
                    ));
                    let stock = if *deep {
                        stores.boxes
                    } else {
                        stores.half_boxes
                    };
                    if stock[*tier] == 0 {
                        out.missing.push(format!(
                            "Need one {} {depth} box at the planned yard",
                            Material::from_tier(*tier).name()
                        ));
                    }
                }
                if ap.hives[hi].boxes() >= MAX_BOXES {
                    out.blocked
                        .push("Hive is already at maximum box height".into());
                }
            }
            Work::Pack => {
                reservation_requires_stock = true;
                out.stock.push(format!(
                    "{} unreserved bulk honey",
                    crate::units::honey_mass(ap.stores.honey as f32)
                ));
                if stores.jars == 0 {
                    out.missing
                        .push("Need empty jars at the planned yard".into());
                }
                if !Honey::ALL
                    .into_iter()
                    .any(|k| stores.honey_of(k) >= HONEY_PER_JAR)
                {
                    out.missing.push("Need at least one jar's worth of a single bulk honey variety at the planned yard".into());
                }
                out.changes.push(format!(
                    "Pack up to {} jars from bulk honey",
                    Self::packable(&stores)
                ));
            }
            Work::Harvest { frames, .. } => {
                if stores.extractor {
                    out.stock.push("Extractor at this yard".into());
                }
                if !stores.extractor {
                    out.missing
                        .push("Need an extractor at the planned yard".into());
                }
                if frames.is_empty() {
                    out.blocked.push("Select frames to harvest".into());
                }
                out.changes.push(format!("Extract {} planned frames, retaining drawn comb; unused honey stays in bulk if jars are unavailable", frames.len()));
                out.inspection_required.push("Opening the planned frames must confirm they still exist and contain capped honey; yield and remaining food can change".into());
            }
            Work::Install(instrument) => {
                reservation_requires_stock = true;
                match self.instrument_precheck(job.apiary, hi, *instrument) {
                    Ok(()) => {}
                    Err(why) => out.blocked.push(why),
                }
                if cash < instrument.cost() {
                    out.missing
                        .push(format!("Need ${} for the instrument", instrument.cost()));
                }
                out.changes.push(format!(
                    "Buy and install {} for ${}",
                    instrument.name(),
                    instrument.cost()
                ));
            }
            Work::Feed => {
                out.inspection_required.push("Syrup requires free drawn comb. Foundation cannot hold syrup; inspect or open the frame bench and consider a compatible donor food frame. No food is supplied automatically".into());
            }
            Work::InspectThen { .. } => {
                out.inspection_required.push(
                    "Follow-up prerequisites are checked when the inspection activates it".into(),
                );
            }
            _ => {}
        }
        out.can_queue_later = out.blocked.is_empty()
            && !out.missing.is_empty()
            && (!reservation_requires_stock || self.workforce.payment == Payment::OnCompletion);
        out
    }

    pub(super) fn require_work_ready(&self, job: &Assignment) -> Result<(), String> {
        let readiness = self.work_readiness(job);
        if readiness.ready() {
            Ok(())
        } else {
            Err(readiness.problem())
        }
    }
}

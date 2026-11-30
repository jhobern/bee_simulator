use super::*;

/// GUI retail starts at $28 per 200 g jar: $26.50 after glass, versus $24
/// for the same crop cut as comb. Reputation can add a further 20%.
pub const RETAIL_PRICE_FACTOR: f32 = 1.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContractState {
    Offered,
    Active,
    Completed,
    Failed,
    Expired,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ContractKind {
    Honey {
        variety: Honey,
        units: u32,
    },
    Pollination {
        at: (i32, i32),
        strong_hives: usize,
        worked: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contract {
    pub id: u64,
    pub kind: ContractKind,
    pub deadline: u64,
    pub reward: u64,
    pub reputation: u32,
    pub state: ContractState,
}

impl Contract {
    pub fn description(&self) -> String {
        match self.kind {
            ContractKind::Honey { variety, units } => format!(
                "Deliver {} of {} bulk honey",
                crate::units::honey_mass(units as f32),
                variety.name()
            ),
            ContractKind::Pollination {
                at,
                strong_hives,
                worked,
            } => format!(
                "Pollinate orchard {at:?}: {strong_hives} colonies of at least 8,000 bees within 4 hexes; {:.0}% of 12 daylight hours",
                worked as f32 / (TICKS_PER_DAY / 2) as f32 * 100.0
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Milestone {
    FirstCrop,
    Varietal,
    ThousandJars,
    WinterTen,
    FiftyHives,
}

impl Milestone {
    pub const ALL: [Self; 5] = [
        Self::FirstCrop,
        Self::Varietal,
        Self::ThousandJars,
        Self::WinterTen,
        Self::FiftyHives,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::FirstCrop => "First harvested crop",
            Self::Varietal => "First varietal jars sold",
            Self::ThousandJars => "1,000 jars sold",
            Self::WinterTen => "Ten colonies through a winter without loss",
            Self::FiftyHives => "50 colonies under management",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Business {
    pub reputation: u32,
    pub contracts: Vec<Contract>,
    pub milestones: Vec<Milestone>,
    pub jars_sold: u64,
    pub varietal_sold: bool,
    pub offer_round: Option<u64>,
    pub next_id: u64,
}

impl App {
    pub fn accept_contract(&mut self, id: u64) {
        let now = self.clock.tick;
        let Some(c) = self.business.contracts.iter_mut().find(|c| c.id == id) else {
            self.set_toast("No such contract");
            return;
        };
        if c.state != ContractState::Offered || now >= c.deadline {
            self.set_toast("That contract is no longer available");
            return;
        }
        c.state = ContractState::Active;
        self.mark_work_changed();
        self.set_toast("Contract accepted; missing the deadline costs reputation");
    }

    pub fn deliver_contract(&mut self, id: u64) {
        let result = self.deliver_honey_contract(id);
        match result {
            Ok(()) => self.set_toast("Contract delivered and paid"),
            Err(why) => self.set_toast(format!("Cannot deliver: {why}")),
        }
    }

    pub fn deliverable_honey(&self, variety: Honey) -> u64 {
        self.apiaries
            .iter()
            .map(|a| u64::from(a.stores.honey_of(variety)))
            .sum()
    }

    fn deliver_honey_contract(&mut self, id: u64) -> Result<(), String> {
        let index = self
            .business
            .contracts
            .iter()
            .position(|c| c.id == id)
            .ok_or("No such contract")?;
        let c = &self.business.contracts[index];
        if c.state != ContractState::Active || self.clock.tick >= c.deadline {
            return Err("Contract is not active or its deadline has passed".into());
        }
        let ContractKind::Honey { variety, units } = c.kind else {
            return Err("Pollination contracts complete automatically at the orchard".into());
        };
        let available = self.deliverable_honey(variety);
        if available < u64::from(units) {
            return Err("Not enough unreserved bulk honey of this variety".into());
        }
        let mut left = units;
        for ap in &mut self.apiaries {
            let take = left.min(ap.stores.honey_of(variety));
            ap.stores.take_honey(variety, take);
            left -= take;
        }
        self.complete_contract(index);
        self.account_counts().contract_honey_delivered += u64::from(units);
        self.mark_work_changed();
        Ok(())
    }

    fn complete_contract(&mut self, index: usize) {
        let c = &mut self.business.contracts[index];
        c.state = ContractState::Completed;
        let reward = c.reward;
        self.business.reputation = self.business.reputation.saturating_add(c.reputation);
        self.account_income(Category::Contracts, reward);
    }

    pub fn refresh_contracts(&mut self) {
        let round = self.clock.total_days() / 4;
        if self.business.offer_round == Some(round) {
            return;
        }
        self.business.offer_round = Some(round);
        let premium = self.business.milestones.contains(&Milestone::Varietal);
        let varieties = if premium {
            vec![Honey::Blend, Honey::Clover, Honey::Leatherwood]
        } else {
            vec![Honey::Blend, Honey::Clover]
        };
        for variety in varieties {
            let kg = 5.0 + self.business.reputation.min(30) as f32;
            let units = crate::sim::scale::units_from_grams(kg * 1000.0).ceil() as u32;
            self.business.next_id += 1;
            self.business.contracts.push(Contract {
                id: self.business.next_id,
                kind: ContractKind::Honey { variety, units },
                deadline: self.clock.tick + 8 * TICKS_PER_DAY,
                reward: (units as f32 * self.market.bulk * variety.price_mul() * 1.25).round()
                    as u64,
                reputation: if variety == Honey::Leatherwood { 5 } else { 2 },
                state: ContractState::Offered,
            });
        }
        let orchard = self
            .apiaries
            .iter()
            .flat_map(|a| self.world.flora_near(a.pos, 24))
            .find(|&(x, y)| {
                self.world.explored(x, y)
                    && self.world.flowers(x, y).is_some_and(|p| {
                        p.species == Species::AppleBlossom
                            && p.species.bloom(self.clock.month()) > 0.0
                    })
            });
        if let Some(at) = orchard {
            self.business.next_id += 1;
            self.business.contracts.push(Contract {
                id: self.business.next_id,
                kind: ContractKind::Pollination {
                    at,
                    strong_hives: 2,
                    worked: 0,
                },
                deadline: self.clock.tick + 4 * TICKS_PER_DAY,
                reward: 300,
                reputation: 3,
                state: ContractState::Offered,
            });
        }
        self.mark_work_changed();
    }

    pub(super) fn step_business(&mut self) {
        self.refresh_contracts();
        for index in 0..self.business.contracts.len() {
            let c = &mut self.business.contracts[index];
            if self.clock.tick >= c.deadline {
                if c.state == ContractState::Active {
                    c.state = ContractState::Failed;
                    self.business.reputation =
                        self.business.reputation.saturating_sub(c.reputation);
                    self.set_toast("A contract deadline was missed; reputation lost");
                    if self.workforce.pause_on_alert {
                        if self.speed != Speed::Paused {
                            self.last_speed = self.speed;
                        }
                        self.speed = Speed::Paused;
                    }
                } else if c.state == ContractState::Offered {
                    c.state = ContractState::Expired;
                }
                continue;
            }
            if c.state != ContractState::Active {
                continue;
            }
            if let ContractKind::Pollination {
                at,
                strong_hives,
                worked,
            } = &mut c.kind
            {
                let bloom = self.world.flowers(at.0, at.1).is_some_and(|p| {
                    p.species == Species::AppleBlossom && p.species.bloom(self.clock.month()) > 0.0
                });
                let strong: usize = self
                    .apiaries
                    .iter()
                    .filter(|a| hex::distance(a.pos, *at) <= 4)
                    .map(|a| {
                        a.hives
                            .iter()
                            .filter(|h| {
                                crate::sim::scale::real_bees(h.population()) >= 8000.0
                                    && !h.is_queenless()
                            })
                            .count()
                    })
                    .sum();
                if bloom && self.clock.is_day() && strong >= *strong_hives {
                    *worked += 1;
                }
                if *worked >= TICKS_PER_DAY / 2 {
                    self.complete_contract(index);
                    self.set_toast("Pollination contract completed and paid");
                }
            }
        }
        for m in Milestone::ALL {
            if self.business.milestones.contains(&m) {
                continue;
            }
            let reached = match m {
                Milestone::FirstCrop => self
                    .apiaries
                    .iter()
                    .any(|a| a.stores.honey > 0 || a.stores.packed_jars > 0),
                Milestone::Varietal => self.business.varietal_sold,
                Milestone::ThousandJars => self.business.jars_sold >= 1000,
                Milestone::WinterTen => {
                    self.winters.iter().any(|w| w.colonies >= 10 && w.lost == 0)
                }
                Milestone::FiftyHives => self.hive_count() >= 50,
            };
            if reached {
                self.business.milestones.push(m);
                self.business.reputation += 5;
                self.set_toast(format!("Milestone: {} (+5 reputation)", m.name()));
            }
        }
    }
}

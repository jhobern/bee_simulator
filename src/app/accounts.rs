//! Transaction aggregates, not a valuation of the operation or a production estimate.
use super::*;
use crate::sim::time::DAYS_PER_SEASON;
use std::collections::BTreeMap;

pub const RETAINED_SEASONS: usize = 12;
const SEASON_TICKS: u64 = DAYS_PER_SEASON * TICKS_PER_DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Category {
    JarSales,
    BulkSales,
    CombSales,
    Contracts,
    QueenSales,
    Feed,
    Jars,
    Livestock,
    Equipment,
    Sites,
    TransportWild,
    Forecasts,
    RecordsSetup,
    RearingSetup,
    QueenBatches,
    Wages,
    Fees,
    Monitoring,
    ArrearsRepayment,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::JarSales => "Retail jars",
            Self::BulkSales => "Bulk honey sales",
            Self::CombSales => "Cut-comb sales",
            Self::Contracts => "Contract receipts",
            Self::QueenSales => "Queen sales",
            Self::Feed => "Feed / pollen supplies",
            Self::Jars => "Empty jar purchases",
            Self::Livestock => "Purchased queens / nucs",
            Self::Equipment => "Equipment purchases",
            Self::Sites => "Site purchases",
            Self::TransportWild => "Transport / wild-work costs",
            Self::Forecasts => "Regional outlooks",
            Self::RecordsSetup => "Records setup (once)",
            Self::RearingSetup => "Rearing setup (once)",
            Self::QueenBatches => "Successful graft batch costs",
            Self::Wages => "Staff wages",
            Self::Fees => "Seasonal site / hive fees",
            Self::Monitoring => "Monitoring subscriptions",
            Self::ArrearsRepayment => "Prior arrears paid (mixed categories)",
        }
    }

    fn capital(self) -> bool {
        matches!(
            self,
            Self::Equipment | Self::Sites | Self::RecordsSetup | Self::RearingSetup
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Amounts {
    pub received: u64,
    pub paid: u64,
    /// Cost recognized now, including unpaid charges; excludes paying old debt.
    pub cost: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Inventory {
    pub comb_honey: u64,
    pub bulk_honey: u64,
    pub packed_jars: u64,
    pub reserved_honey: u64,
    pub stored_frames: u64,
    pub stored_honey: u64,
    pub stored_nectar: u64,
    pub stored_pollen: u64,
    pub stored_syrup: u64,
    pub nectar: u64,
    pub pollen: u64,
    pub syrup: u64,
    pub brood: u64,
    pub retained_queens: u64,
    pub reserved_queens: u64,
    pub hives: u64,
}

impl Inventory {
    pub fn honey_in_custody(&self) -> u64 {
        self.comb_honey
            + self.stored_honey
            + self.bulk_honey
            + self.reserved_honey
            + self.packed_jars * u64::from(HONEY_PER_JAR)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeasonAccount {
    pub season_index: u64,
    pub start: u64,
    pub end: u64,
    pub partial: bool,
    pub opening_cash: u64,
    pub closing_cash: u64,
    pub opening_reserve: u64,
    pub closing_reserve: u64,
    pub opening_arrears: u64,
    pub closing_arrears: u64,
    pub opening_stock: Inventory,
    pub closing_stock: Inventory,
    pub categories: BTreeMap<Category, Amounts>,
    pub reserved: u64,
    pub released: u64,
    pub reserve_consumed: u64,
    /// Explicit unexplained balance corrections; never reported as sales or profit.
    pub unclassified_cash: i64,
    pub harvested: u64,
    pub jars_packed: u64,
    pub jars_sold: u64,
    pub bulk_sold: u64,
    pub comb_sold: u64,
    pub contract_honey_delivered: u64,
    pub queens_reared: u64,
    pub queens_introduced: u64,
    pub queens_sold: u64,
}

impl SeasonAccount {
    pub fn receipts(&self) -> u64 {
        self.categories.values().map(|a| a.received).sum()
    }

    pub fn paid(&self) -> u64 {
        self.categories.values().map(|a| a.paid).sum()
    }

    pub fn contribution(&self) -> i128 {
        self.receipts() as i128
            - self
                .categories
                .iter()
                .filter(|(c, _)| !c.capital())
                .map(|(_, a)| a.cost as i128)
                .sum::<i128>()
    }

    pub fn net_cash(&self) -> i128 {
        self.closing_cash as i128 - self.opening_cash as i128
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Accounts {
    pub seasons: Vec<SeasonAccount>,
    pub dropped: u64,
}

impl Accounts {
    fn current(&mut self) -> &mut SeasonAccount {
        self.seasons.last_mut().expect("accounts initialized")
    }

    fn open(
        &mut self,
        tick: u64,
        cash: u64,
        reserve: u64,
        arrears: u64,
        stock: Inventory,
        partial: bool,
    ) {
        self.seasons.push(SeasonAccount {
            season_index: tick / SEASON_TICKS,
            start: tick,
            end: tick,
            partial,
            opening_cash: cash,
            closing_cash: cash,
            opening_reserve: reserve,
            closing_reserve: reserve,
            opening_arrears: arrears,
            closing_arrears: arrears,
            opening_stock: stock.clone(),
            closing_stock: stock,
            categories: BTreeMap::new(),
            reserved: 0,
            released: 0,
            reserve_consumed: 0,
            unclassified_cash: 0,
            harvested: 0,
            jars_packed: 0,
            jars_sold: 0,
            bulk_sold: 0,
            comb_sold: 0,
            contract_honey_delivered: 0,
            queens_reared: 0,
            queens_introduced: 0,
            queens_sold: 0,
        });
        if self.seasons.len() > RETAINED_SEASONS {
            self.seasons.remove(0);
            self.dropped += 1;
        }
    }
}

impl App {
    pub fn breeding_accounting(&self) -> breeding::BreedingAccounting<'_> {
        self.workforce.breeding.accounting()
    }

    fn accounting_reservations(&self) -> impl Iterator<Item = &keepers::Reservation> {
        self.workforce
            .keepers
            .iter()
            .flat_map(|k| {
                k.queue
                    .iter()
                    .chain(k.current.iter().map(|c| &c.assignment))
            })
            .filter_map(|j| j.reserved.as_ref())
    }

    pub fn account_inventory(&self) -> Inventory {
        let mut stock = Inventory::default();
        for hive in self
            .apiaries
            .iter()
            .flat_map(|a| &a.hives)
            .chain(self.moves.iter().flat_map(|m| m.cargo()))
            .chain(
                self.workforce
                    .keepers
                    .iter()
                    .filter_map(|k| k.delivery.as_ref().map(|d| &d.hive)),
            )
        {
            stock.comb_honey += u64::from(hive.counts.honey);
            stock.nectar += u64::from(hive.counts.nectar);
            stock.pollen += u64::from(hive.counts.pollen);
            stock.syrup += u64::from(hive.counts.syrup);
            stock.brood += u64::from(hive.counts.eggs + hive.counts.larvae + hive.counts.capped);
            stock.hives += 1;
        }
        for ap in &self.apiaries {
            stock.bulk_honey += u64::from(ap.stores.honey);
            stock.packed_jars += u64::from(ap.stores.packed_jars);
            stock.stored_frames += ap.stores.frames.len() as u64;
            for cell in ap.stores.frames.iter().flat_map(|s| &s.frame.cells) {
                use crate::sim::interior::Cell;
                match *cell {
                    Cell::Honey(a) | Cell::CappedHoney(a) => stock.stored_honey += a.round() as u64,
                    Cell::Nectar(a) => stock.stored_nectar += a.round() as u64,
                    Cell::Pollen(a) | Cell::BeeBread(a) => stock.stored_pollen += a.round() as u64,
                    Cell::Syrup(a) => stock.stored_syrup += a.round() as u64,
                    _ => {}
                }
            }
        }
        stock.retained_queens = self.workforce.breeding.queens.len() as u64;
        for r in self.accounting_reservations() {
            stock.reserved_honey += r.honey.iter().map(|(_, n)| u64::from(*n)).sum::<u64>();
            stock.reserved_queens += u64::from(r.queen.is_some());
        }
        stock
    }

    pub(super) fn start_accounts(&mut self, partial: bool) {
        if self.accounts.seasons.is_empty() {
            let reserve = self.accounting_reservations().map(|r| r.cash).sum::<u64>()
                + self.jobs.iter().map(|j| j.paid).sum::<u64>();
            self.accounts.open(
                self.clock.tick,
                self.wallet,
                reserve,
                self.arrears,
                self.account_inventory(),
                partial,
            );
        }
    }

    /// Reconcile external/legacy cash changes visibly, without guessing income.
    /// Call at boundaries before transactions, and for a current stock snapshot.
    pub fn sync_accounts(&mut self) {
        self.start_accounts(true);
        let stock = self.account_inventory();
        let s = self.accounts.current();
        s.unclassified_cash += self.wallet as i64 - s.closing_cash as i64;
        s.closing_cash = self.wallet;
        s.closing_arrears = self.arrears;
        if s.season_index != self.clock.tick / SEASON_TICKS {
            let reserve = s.closing_reserve;
            // Normal ticking closes immediately before advancing across the boundary.
            self.accounts.open(
                self.clock.tick,
                self.wallet,
                reserve,
                self.arrears,
                stock,
                !self.clock.tick.is_multiple_of(SEASON_TICKS),
            );
        } else {
            s.end = self.clock.tick;
            s.closing_stock = stock;
        }
    }

    pub fn accounts_snapshot(&self) -> Accounts {
        let mut accounts = self.accounts.clone();
        if let Some(s) = accounts.seasons.last_mut() {
            s.unclassified_cash += self.wallet as i64 - s.closing_cash as i64;
            s.closing_cash = self.wallet;
            s.closing_arrears = self.arrears;
            if s.season_index != self.clock.tick / SEASON_TICKS {
                let reserve = s.closing_reserve;
                accounts.open(
                    self.clock.tick,
                    self.wallet,
                    reserve,
                    self.arrears,
                    self.account_inventory(),
                    !self.clock.tick.is_multiple_of(SEASON_TICKS),
                );
            } else {
                s.closing_stock = self.account_inventory();
                s.end = self.clock.tick;
            }
        }
        accounts
    }

    pub(super) fn account_expense(&mut self, category: Category, paid: u64, cost: u64) {
        if paid == 0 && cost == 0 {
            return;
        }
        self.sync_accounts();
        self.wallet -= paid;
        let s = self.accounts.current();
        let a = s.categories.entry(category).or_default();
        a.paid += paid;
        a.cost += cost;
        s.closing_cash = self.wallet;
    }

    pub(super) fn account_income(&mut self, category: Category, received: u64) {
        self.sync_accounts();
        self.wallet += received;
        let s = self.accounts.current();
        s.categories.entry(category).or_default().received += received;
        s.closing_cash = self.wallet;
    }

    pub(super) fn account_reserve(&mut self, amount: u64) {
        if amount == 0 {
            return;
        }
        self.sync_accounts();
        self.wallet -= amount;
        let s = self.accounts.current();
        s.reserved += amount;
        s.closing_reserve += amount;
        s.closing_cash = self.wallet;
    }

    pub(super) fn account_release(&mut self, amount: u64) {
        if amount == 0 {
            return;
        }
        self.sync_accounts();
        self.wallet += amount;
        let s = self.accounts.current();
        s.released += amount;
        s.closing_reserve -= amount;
        s.closing_cash = self.wallet;
    }

    pub(super) fn account_consume_reserve(&mut self, category: Category, amount: u64) {
        self.sync_accounts();
        let s = self.accounts.current();
        s.closing_reserve -= amount;
        s.reserve_consumed += amount;
        s.categories.entry(category).or_default().cost += amount;
    }

    /// Output removed from comb, including extraction from protected storage.
    /// Moving whole frames or honey between custody locations must NOT call this.
    pub fn account_harvest(&mut self, units: u64) {
        self.sync_accounts();
        self.accounts.current().harvested += units;
    }

    pub(super) fn account_counts(&mut self) -> &mut SeasonAccount {
        self.sync_accounts();
        self.accounts.current()
    }
}

#[cfg(test)]
mod tests;

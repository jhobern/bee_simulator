use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI};

use rand::RngExt;

/// Ticks per game-day. A day spans this many simulation ticks; day/night,
/// seasons and every tick-denominated rate below are derived from it.
///
/// Deliberately generous so that, at a given tick rate, the day/night and
/// seasonal clock passes at a relaxed pace while foragers — which move a fixed
/// distance *per tick* — still cover ground quickly enough to follow by eye.
/// All the tick-based biology (lifespans, brood stages) is sized against this,
/// so colony life per game-day is independent of the exact value.
pub const TICKS_PER_DAY: u64 = 2000;
/// Calendar granularity: a 12-month year at 4 days per month (a 48-day year).
/// Bloom windows are month-scoped, so regional flora can key off the real
/// month. One in-game day is roughly a real week, so a month ≈ four weeks.
pub const DAYS_PER_MONTH: u64 = 4;
pub const MONTHS_PER_YEAR: u64 = 12;
pub const DAYS_PER_YEAR: u64 = DAYS_PER_MONTH * MONTHS_PER_YEAR; // 48
/// A season is three months. Kept so existing per-season callers (role
/// settings, the drone-rearing curve, day-of-season display) keep working.
pub const DAYS_PER_SEASON: u64 = DAYS_PER_MONTH * 3; // 12
/// Calendar month the year (tick 0) begins on — September, the start of spring
/// in the southern hemisphere, so a new game opens on the spring build-up.
/// Chosen so seasons align to whole `DAYS_PER_SEASON` blocks from day 0.
pub const YEAR_START_MONTH: u64 = 8; // 0 = January … 8 = September

/// A new game opens with this many game-days of guaranteed fair weather so a
/// fresh colony can establish itself and the player can find their feet before
/// the first foul spell. While within this window only benign, forageable skies
/// (clear or cloudy) are rolled — never rain, snow, fog or storms.
pub const FAIR_WEATHER_DAYS: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "Spring",
            Season::Summer => "Summer",
            Season::Autumn => "Autumn",
            Season::Winter => "Winter",
        }
    }
}

/// A calendar month (January–December). Layered on top of the four seasons so
/// bloom windows and the annual temperature/day-length curves can be
/// month-scoped. `Season` is derived from the month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Month {
    January,
    February,
    March,
    April,
    May,
    June,
    July,
    August,
    September,
    October,
    November,
    December,
}

impl Month {
    pub fn from_index(i: u64) -> Month {
        match i % 12 {
            0 => Month::January,
            1 => Month::February,
            2 => Month::March,
            3 => Month::April,
            4 => Month::May,
            5 => Month::June,
            6 => Month::July,
            7 => Month::August,
            8 => Month::September,
            9 => Month::October,
            10 => Month::November,
            _ => Month::December,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Month::January => "January",
            Month::February => "February",
            Month::March => "March",
            Month::April => "April",
            Month::May => "May",
            Month::June => "June",
            Month::July => "July",
            Month::August => "August",
            Month::September => "September",
            Month::October => "October",
            Month::November => "November",
            Month::December => "December",
        }
    }

    /// Three-letter abbreviation for compact displays (log stamps, HUD).
    pub fn short(self) -> &'static str {
        &self.name()[..3]
    }

    /// Length of this month on the *real* calendar, in days (a common year —
    /// the sim has no leap years). Used to turn the compressed 48-day game year
    /// back into a real date for the astronomical day-length formula and to
    /// read monthly rain-day counts as a per-day frequency.
    pub fn days(self) -> f32 {
        match self {
            Month::February => 28.0,
            Month::April | Month::June | Month::September | Month::November => 30.0,
            _ => 31.0,
        }
    }

    /// Real-calendar day-of-year this month starts on (0.0 = 1 January).
    pub fn start_day_of_year(self) -> f32 {
        let mut d = 0.0;
        for i in 0..self as u64 {
            d += Month::from_index(i).days();
        }
        d
    }

    /// The season this month falls in (southern hemisphere).
    pub fn season(self) -> Season {
        match self {
            Month::December | Month::January | Month::February => Season::Summer,
            Month::March | Month::April | Month::May => Season::Autumn,
            Month::June | Month::July | Month::August => Season::Winter,
            Month::September | Month::October | Month::November => Season::Spring,
        }
    }
}

/// One month of a weather station's climate normals.
///
/// Mean daily maximum and minimum are what the Bureau of Meteorology publishes
/// for a station, and between them they fix both the month's mean temperature
/// `(max + min) / 2` and the amplitude of its daily swing `(max - min) / 2` —
/// so the model needs no separate hand-tuned diurnal-range number.
#[derive(Clone, Copy, Debug)]
pub struct MonthNormals {
    /// Mean daily maximum temperature, °C.
    pub max: f32,
    /// Mean daily minimum temperature, °C.
    pub min: f32,
    /// Mean number of days in the month with measurable rain (≥ 0.2 mm).
    pub rain_days: f32,
}

impl MonthNormals {
    /// The month's mean temperature — the midpoint of the daily swing.
    pub fn mean(&self) -> f32 {
        (self.max + self.min) * 0.5
    }

    /// Half the mean daily range: the amplitude of the diurnal curve.
    pub fn half_range(&self) -> f32 {
        (self.max - self.min) * 0.5
    }
}

/// A station's twelve months of normals, indexed January (0) … December (11).
pub type YearNormals = [MonthNormals; 12];

/// Earth's axial tilt in degrees — the obliquity of the ecliptic.
const OBLIQUITY_DEG: f32 = 23.44;

/// The solar zenith angle that counts as sunrise and sunset: 90°50′, i.e. the
/// sun's upper limb on the horizon (16′ of semi-diameter) plus 34′ of mean
/// atmospheric refraction. This is the convention published sunrise/sunset
/// tables use, and it adds about seven minutes to the day at Tasmania's
/// latitude — enough to matter against the ±10 min bar the tests hold it to.
const SUNRISE_ZENITH_DEG: f32 = 90.833;

/// Length of the day in hours at latitude `lat_deg` (negative = southern
/// hemisphere) on real-calendar day `doy` (0.0 = 1 January).
///
/// Declination follows Cooper's (1969) approximation
/// `δ = −23.44° · cos(360° · (N + 10) / 365)` and the hour angle the standard
/// sunrise equation `cos H = (cos z − sin φ sin δ) / (cos φ cos δ)`. That is
/// good to a few minutes, well inside the resolution the simulation can act on
/// (one tick is ≈ 43 s of game-day). Beyond the polar circles the cosine
/// saturates to a 24 h day or a 24 h night; Tasmania never comes near that, but
/// the clamp keeps the function total.
pub fn day_length_hours(lat_deg: f32, doy: f32) -> f32 {
    let decl = -(OBLIQUITY_DEG.to_radians()) * (2.0 * PI * (doy + 10.0) / 365.0).cos();
    let lat = lat_deg.to_radians();
    let cos_h =
        (SUNRISE_ZENITH_DEG.to_radians().cos() - lat.sin() * decl.sin()) / (lat.cos() * decl.cos());
    let h = cos_h.clamp(-1.0, 1.0).acos(); // hour angle, radians
    24.0 * h / PI
}

/// The latitude the island-wide day length is computed at: the middle of
/// Tasmania, between Flinders Island (≈ −40.1°) and Hobart (≈ −42.9°).
///
/// Day length belongs to the clock, which every view and every forager shares,
/// so it is taken at one reference latitude rather than per apiary. Across the
/// island's whole span the longest day varies by only ≈ 25 min (15.0 h at
/// Flinders against 15.4 h at Hobart) — less than a day's weather already moves
/// the time a colony can fly.
pub const REF_LAT: f32 = -42.0;

/// The time of day the air is warmest, as a fraction of the day: mid
/// afternoon, a few hours after solar noon, because the ground goes on gaining
/// heat while the sun is still high. The daily minimum sits at sunrise.
const TEMP_PEAK_FRAC: f32 = 15.0 / 24.0;

/// The simulation clock. A single monotonically increasing tick counter drives
/// day/night, seasons and everything derived from time.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Clock {
    pub tick: u64,
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    pub fn new() -> Self {
        // Start a little after dawn so the first thing the player sees is daytime.
        Clock {
            tick: (TICKS_PER_DAY as f32 * 0.30) as u64,
        }
    }

    pub fn advance(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn total_days(&self) -> u64 {
        self.tick / TICKS_PER_DAY
    }

    pub fn day_of_season(&self) -> u64 {
        self.total_days() % DAYS_PER_SEASON
    }

    pub fn season(&self) -> Season {
        self.month().season()
    }

    /// Day within the current year, 0..`DAYS_PER_YEAR`-1 (0 = the first day of
    /// the year-start month).
    pub fn day_of_year(&self) -> u64 {
        self.total_days() % DAYS_PER_YEAR
    }

    /// The calendar month. The year starts on `YEAR_START_MONTH`, so the
    /// month-of-year offset is added onto that start.
    pub fn month(&self) -> Month {
        let moy = self.day_of_year() / DAYS_PER_MONTH; // 0..11 from the year start
        Month::from_index((YEAR_START_MONTH + moy) % MONTHS_PER_YEAR)
    }

    /// Day within the current month, 0..`DAYS_PER_MONTH`-1.
    pub fn day_of_month(&self) -> u64 {
        self.day_of_year() % DAYS_PER_MONTH
    }

    /// Interpolate a per-month value smoothly across the year. Each month's
    /// value is anchored at the *middle* of that month and lerped to its
    /// neighbours, wrapping continuously across the December→January boundary,
    /// so temperature and day length glide rather than snapping each month.
    fn year_interp(&self, f: impl Fn(Month) -> f32) -> f32 {
        let doy = (self.tick as f32 / TICKS_PER_DAY as f32) % DAYS_PER_YEAR as f32;
        // Continuous calendar-month coordinate; subtract half a month so a
        // month's value is reached at its midpoint.
        let cmc = YEAR_START_MONTH as f32 + doy / DAYS_PER_MONTH as f32 - 0.5;
        let m0 = cmc.floor();
        let frac = cmc - m0;
        let a = f(Month::from_index((m0 as i64).rem_euclid(12) as u64));
        let b = f(Month::from_index((m0 as i64 + 1).rem_euclid(12) as u64));
        a + (b - a) * frac
    }

    /// Where the compressed 48-day game year stands on the *real* calendar, as
    /// a day-of-year (0.0 = 1 January). Four game-days stand for one calendar
    /// month, so the fraction through a game month is the fraction through the
    /// real month it represents.
    ///
    /// The astronomical day-length formula wants a real date, and monthly
    /// rain-day counts are per real day, so both come through here.
    pub fn real_day_of_year(&self) -> f32 {
        let doy = (self.tick as f32 / TICKS_PER_DAY as f32) % DAYS_PER_YEAR as f32;
        let cmc = (YEAR_START_MONTH as f32 + doy / DAYS_PER_MONTH as f32) % 12.0;
        let m = Month::from_index(cmc.floor() as u64);
        m.start_day_of_year() + (cmc - cmc.floor()) * m.days()
    }

    /// The month's mean temperature here, interpolated smoothly through the
    /// year's monthly midpoints (see `year_interp`). Continuous across every
    /// month and the year wrap, so there's no overnight snap between months or
    /// seasons.
    pub fn daily_mean_temp(&self, climate: &Climate) -> f32 {
        self.year_interp(|m| climate.normals[m as usize].mean())
    }

    /// Half the mean daily temperature range here, interpolated the same way:
    /// the amplitude of the day's warming and cooling about
    /// [`Clock::daily_mean_temp`].
    pub fn daily_temp_amplitude(&self, climate: &Climate) -> f32 {
        self.year_interp(|m| climate.normals[m as usize].half_range())
    }

    /// The chance that today sees measurable rain here, interpolated through
    /// the year from the station's mean rain days per month.
    fn rain_day_chance(&self, climate: &Climate) -> f32 {
        self.year_interp(|m| climate.normals[m as usize].rain_days / m.days())
            .clamp(0.0, 1.0)
    }

    /// Where in the daily temperature cycle we are, −1 at the daily minimum
    /// (sunrise) to +1 at the daily maximum (mid afternoon).
    ///
    /// Two half-cosines meet at those two turning points, so the curve is
    /// smooth and flat at both — air temperature really does linger near its
    /// extremes rather than turning a corner — and, because each half averages
    /// zero over its own span, the mean of the whole day is exactly the
    /// station's mean. Hot afternoons therefore sit at the station's mean daily
    /// maximum and dawn at its mean daily minimum, by construction.
    fn diurnal_phase(&self) -> f32 {
        let t = self.time_of_day();
        let (sunrise, _) = self.sun_times();
        if t >= sunrise && t < TEMP_PEAK_FRAC {
            // Warming: −cos goes −1 → +1 over sunrise → mid afternoon.
            -(PI * (t - sunrise) / (TEMP_PEAK_FRAC - sunrise)).cos()
        } else {
            // Cooling: +cos goes +1 → −1 over mid afternoon → next sunrise,
            // carrying on through midnight.
            let span = 1.0 - (TEMP_PEAK_FRAC - sunrise);
            let into = if t >= TEMP_PEAK_FRAC {
                t - TEMP_PEAK_FRAC
            } else {
                t + 1.0 - TEMP_PEAK_FRAC
            };
            (PI * into / span).cos()
        }
    }

    /// Fraction through the current day, 0.0 = midnight .. 1.0 = next midnight.
    pub fn time_of_day(&self) -> f32 {
        (self.tick % TICKS_PER_DAY) as f32 / TICKS_PER_DAY as f32
    }

    /// The daylight fraction (photoperiod) of the current day, from the
    /// astronomical sunrise equation at [`REF_LAT`] and today's real date.
    /// Peaks at ≈ 15.3 h around the December solstice and bottoms out at
    /// ≈ 9.1 h at the June one.
    fn photoperiod(&self) -> f32 {
        day_length_hours(REF_LAT, self.real_day_of_year()) / 24.0
    }

    /// Fraction of the day-of-day at which the sun rises / sets right now.
    fn sun_times(&self) -> (f32, f32) {
        let half = self.photoperiod() * 0.5;
        (0.5 - half, 0.5 + half)
    }

    /// A smooth solar height in [-1, 1]: rises from 0 at sunrise to +1 at noon,
    /// back to 0 at sunset, then dips to -1 in the dead of night. The daylight
    /// portion is as long as the season's photoperiod, so nights are longer in
    /// winter.
    pub fn sun_elevation(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let p = self.photoperiod();
        if t > sr && t < ss {
            let phase = (t - sr) / p; // 0..1 across daylight
            (PI * phase).sin()
        } else {
            // Position within the night (0 at dusk .. 1 at next dawn).
            let night_len = (1.0 - p).max(1e-3);
            let into = if t >= ss { t - ss } else { t + (1.0 - ss) };
            -(PI * (into / night_len)).sin()
        }
    }

    /// Where the sun stands on the compass, in radians clockwise from north.
    ///
    /// Tasmania is in the southern hemisphere, so the sun rises in the east
    /// (`+π/2`), crosses *north* at solar noon (`0`) and sets in the west
    /// (`-π/2`). A forager reads this angle off the sky and a dancer repeats it
    /// on the comb, measured from straight up (see [`Hive::dance`]), which is
    /// why the same dance means different things at nine in the morning and
    /// four in the afternoon.
    ///
    /// Through the night the sweep simply continues round the back of the
    /// compass; nothing dances in the dark, so the value is only ever a
    /// continuation rather than a claim about where the sun really is.
    pub fn sun_azimuth(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let p = self.photoperiod();
        let phase = if t > sr && t < ss {
            (t - sr) / p
        } else {
            // Carry on round at the same rate through the dark hours.
            let night_len = (1.0 - p).max(1e-3);
            let into = if t >= ss { t - ss } else { t + (1.0 - ss) };
            1.0 + into / night_len
        };
        FRAC_PI_2 - phase * PI
    }

    /// 0.0 at night .. 1.0 at noon. Ambient light level.
    pub fn light(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        if t > sr && t < ss {
            let phase = (t - sr) / self.photoperiod();
            (PI * phase).sin()
        } else {
            0.0
        }
    }

    /// Ticks of daylight remaining before dusk (0 once it is dark). Foragers use
    /// this to avoid setting out on trips they can't finish before nightfall.
    pub fn ticks_until_dusk(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let usable = if t < sr || t > ss {
            // Dark, either side of midnight. There is no daylight to spend on a
            // trip starting now. This used to hand back a whole photoperiod
            // before sunrise — "a full day's light is still ahead" — which is
            // true of the day but not of the moment, and it licensed foragers
            // to set out at 3 a.m. on full-length trips. Nothing acted on it
            // only because `App::forage_factor` independently scales to zero in
            // the dark; this function's own contract, one line above, is that
            // it reads 0 once it is dark.
            0.0
        } else {
            ss - t
        };
        usable * TICKS_PER_DAY as f32
    }

    pub fn is_day(&self) -> bool {
        self.light() > 0.0
    }

    /// Whether it is dark on the evening side of midnight: after today's
    /// sunset, before midnight.
    pub fn is_evening(&self) -> bool {
        !self.is_day() && self.time_of_day() > 0.5
    }

    /// The first tick after this one at which the sun is up.
    pub fn next_sunrise(&self) -> u64 {
        self.next_edge(true)
    }

    /// The first tick after this one at which the sun is down after a day.
    pub fn next_dusk(&self) -> u64 {
        self.next_edge(false)
    }

    fn next_edge(&self, rising: bool) -> u64 {
        let day0 = self.tick - self.tick % TICKS_PER_DAY;
        for d in 0..3 {
            let mut c = *self;
            c.tick = day0 + d * TICKS_PER_DAY;
            let (sr, ss) = c.sun_times();
            let at = if rising { sr } else { ss };
            // Start at the analytic edge and step onto the exact tick, so the
            // answer agrees with `is_day` tick for tick.
            c.tick += (at * TICKS_PER_DAY as f32) as u64;
            if c.is_day() == rising {
                while c.is_day() == rising {
                    c.tick -= 1;
                }
                c.tick += 1;
            } else {
                while c.is_day() != rising {
                    c.tick += 1;
                }
            }
            if c.tick > self.tick {
                return c.tick;
            }
        }
        unreachable!("the sun rises and sets every day")
    }

    /// Clock time as (hours, minutes).
    pub fn hhmm(&self) -> (u32, u32) {
        let mins = (self.time_of_day() * 24.0 * 60.0) as u32 % (24 * 60);
        (mins / 60, mins % 60)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sky {
    Clear,
    Cloudy,
    Drizzle,
    Rain,
    Snow,
    Fog,
    Windy,
    Thunderstorm,
    Heatwave,
}

/// How hard it is raining, from the foragers' point of view. Light rain (a
/// drizzle) lets bees already in the field shelter in place on their blossom
/// until it passes; heavy rain drives them home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RainKind {
    None,
    Light,
    Heavy,
}

impl Sky {
    pub fn name(self) -> &'static str {
        match self {
            Sky::Clear => "Clear",
            Sky::Cloudy => "Cloudy",
            Sky::Drizzle => "Drizzle",
            Sky::Rain => "Rain",
            Sky::Snow => "Snow",
            Sky::Fog => "Fog",
            Sky::Windy => "Windy",
            Sky::Thunderstorm => "Storm",
            Sky::Heatwave => "Heatwave",
        }
    }

    /// How the current sky rates as rain for the foragers. A drizzle is light
    /// (shelter in the field); steady rain, snow and storms are heavy (go home).
    pub fn rain_kind(self) -> RainKind {
        match self {
            Sky::Drizzle => RainKind::Light,
            Sky::Rain | Sky::Snow | Sky::Thunderstorm => RainKind::Heavy,
            _ => RainKind::None,
        }
    }

    /// Multiplier on how willing bees are to forage in this weather.
    pub fn forage_factor(self) -> f32 {
        match self {
            Sky::Clear => 1.0,
            Sky::Cloudy => 0.8,
            Sky::Heatwave => 0.9,
            Sky::Windy => 0.6,
            Sky::Drizzle => 0.55,
            Sky::Fog => 0.5,
            Sky::Rain => 0.2,
            Sky::Snow => 0.05,
            Sky::Thunderstorm => 0.0,
        }
    }

    /// Multiplier on flight speed — a stiff wind slows foragers down (and so
    /// shortens how far they can range in a day).
    pub fn flight_speed_factor(self) -> f32 {
        match self {
            Sky::Windy | Sky::Thunderstorm => 0.65,
            _ => 1.0,
        }
    }

    /// Multiplier on how far scouts will range — fog closes in visibility so
    /// bees don't wander as far looking for new forage.
    pub fn scout_range_factor(self) -> f32 {
        match self {
            Sky::Fog => 0.55,
            _ => 1.0,
        }
    }

    /// This weather's contribution to the outside temperature, in °C.
    ///
    /// The station normals the day's curve is anchored to are averages over
    /// *all* skies, so these anomalies are centred on roughly zero across a
    /// typical month's mix rather than being uniformly cooling: a clear day
    /// runs a little warmer than the monthly mean and a wet one a little
    /// cooler. A heatwave is the one large excursion — +7 °C on Hobart's
    /// 22.7 °C January mean maximum gives the high-twenties-to-thirty day the
    /// name implies.
    fn temp_offset(self) -> f32 {
        match self {
            Sky::Clear => 1.0,
            Sky::Cloudy => -0.5,
            Sky::Drizzle => -1.0,
            Sky::Rain => -1.5,
            Sky::Snow => -3.0,
            Sky::Fog => -1.0,
            Sky::Windy => -0.5,
            // A southerly change: the storm itself is brief, but it drags
            // cooler air in behind it.
            Sky::Thunderstorm => -1.0,
            Sky::Heatwave => 7.0,
        }
    }
}

/// A region's local climate: the weather station whose Bureau of Meteorology
/// normals stand for it, plus the character of the skies that are left once the
/// month's rain days have been accounted for.
///
/// The normals carry the absolute temperatures and the rain frequency, so there
/// is no "offset from a national baseline" to get wrong; `wind` and `sun` only
/// shape how the *dry* part of the month is split between clear, cloudy, windy
/// and foggy. Kept as plain data so `time` need not know about the island's
/// regions (those live in `sim::tasmania`).
#[derive(Clone, Copy, Debug)]
pub struct Climate {
    /// The station these normals come from, for doc comments and reports.
    pub station: &'static str,
    /// The station's latitude in degrees (negative = south).
    pub lat: f32,
    /// January–December normals for the station.
    pub normals: &'static YearNormals,
    /// The station's own elevation in metres above sea level.
    ///
    /// This is the reference height the normals were recorded at, and the
    /// lapse rate in [`Weather::temperature`] is applied *relative to it*.
    /// Getting that wrong is not a rounding error: the Highlands station is
    /// Liawenee at 1,054.8 m, so treating its normals as sea-level readings
    /// and then subtracting a kilometre of lapse would chill the Central
    /// Plateau by 6.5 °C on top of the cold it already has.
    pub elev_m: f32,
    /// Multiplier on windy likelihood on a dry day (Bass Strait is the windiest
    /// place in the state).
    pub wind: f32,
    /// Multiplier on clear-sky likelihood on a dry day (the sunny Midlands
    /// against the clouded West Coast).
    pub sun: f32,
}

impl Default for Climate {
    fn default() -> Self {
        // Hobart stands for the island's temperate lowlands, so a `Weather`
        // that has never been told its region still reads as plausibly
        // Tasmanian. Every live apiary is given its own region's climate on the
        // first tick (see `Weather::update`).
        Climate {
            station: crate::sim::tasmania::HOBART_STATION,
            lat: -42.89,
            normals: &crate::sim::tasmania::HOBART,
            elev_m: 29.4,
            wind: 1.0,
            sun: 1.0,
        }
    }
}

/// Weather spells a game-day's worth of rain frequency has to be spread over.
///
/// Spells run `SPELL_TICKS` long — 1,200 ticks (0.6 of a day) on average — so a
/// day holds about 1.67 of them, and each one straddles a day boundary often
/// enough to mark 1.6 days wet on average. Together that makes each spell count
/// toward ≈ 2.67 wet days' worth of a day-level frequency, which is the number
/// a *per-day* rain chance (what the Bureau publishes) must be thinned by to
/// give the *per-spell* probability the sky menu needs.
const SPELLS_PER_DAY: f32 = 2.667;

/// How long one weather spell lasts, in ticks: between about a seventh and a
/// half of a day.
const SPELL_TICKS: std::ops::Range<u64> = 600..1800;

/// Thunder-days a year, island-wide. Tasmania is the least thunder-prone state
/// in Australia; the Bureau's thunder-day maps put most of the island at
/// roughly 5–10 days a year, concentrated in the warm months.
const STORM_DAYS_PER_YEAR: f32 = 7.0;

/// Share of those storm days falling in the four warm months, November–February
/// — the rest are spread thinly over the other eight.
const STORM_SUMMER_SHARE: f32 = 0.7;

/// Air temperature at or below which falling precipitation reaches the ground
/// as snow rather than rain. Snow in Tasmania is a *cold hour* phenomenon
/// rather than a cold *month* one: Liawenee's July mean is 2.1 °C, but its
/// nights sit near −1.5 °C, which is when the plateau whitens.
const SNOW_TEMP_C: f32 = 2.0;

/// How fast the air cools with height, in °C per metre.
///
/// **−6.19 °C/km is Tasmania's own measured rate**, and it is what is used
/// here: against Hobart (29.4 m, 13.28 °C annual mean) Liawenee (1,054.8 m,
/// 6.93 °C) gives 6.35 °C over 1,025.4 m. The spread across the island's
/// stations runs −5.2 to −6.7 °C/km, with a seasonal swing from −5.4 in
/// summer to −6.8 in spring, so the island's pair-measured figure sits
/// comfortably mid-range rather than being an outlier of the two stations
/// that produced it.
///
/// The international standard atmosphere's −6.5 °C/km was considered and
/// rejected, and is named here because it is the number anyone checking this
/// will expect to find. It sits inside the island's spread and the difference
/// it makes is small — 0.31 °C/km, which over Mount Ossa's 1,617 m is 0.50 °C
/// at the summit (0.49 °C measured from Hobart's station height rather than
/// from sea level), against the ±3 °C anomaly every spell already draws. But
/// small is not the test. A measured local figure exists, it costs exactly
/// the same to use, and an accurate simulation is this project's first
/// priority, so the local measurement wins over the textbook one.
const LAPSE_C_PER_M: f32 = -0.00619;

/// Slowly-changing weather layered on top of the local station's normals.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Weather {
    pub sky: Sky,
    pub temp_offset: f32,
    /// What this spell's sky menu has to be corrected by so the month still
    /// averages out to the station's normals: minus the mean of
    /// [`Sky::temp_offset`] over the menu the sky was drawn from.
    ///
    /// Without it the per-sky anomalies only cancel if a month's mix of skies
    /// happens to be the one they were balanced against. It never is: the
    /// Midlands are dry and sunny, so they draw far more of the warm clear
    /// skies than of the cool wet ones and ran 1.1 °C above Launceston's
    /// January normal, while the drenched west coast ran cool. Subtracting the
    /// menu's own mean makes the correction exact in every region and every
    /// month, which is the point of anchoring to published normals at all.
    ///
    /// Defaulted rather than versioned: a save written before this existed
    /// reads 0.0 and behaves as it used to until the current spell runs out,
    /// which is at most `SPELL_TICKS`.
    #[serde(default)]
    sky_bias: f32,
    /// The local region's climate, refreshed from the apiary's region every
    /// tick. Not saved: it is derived from the yard's map tile, so reloading a
    /// game re-derives it, and a `&'static` table cannot be serialised anyway.
    #[serde(skip, default = "Climate::default")]
    climate: Climate,
    /// The ground height of the apiary this weather is being kept for, in
    /// metres. Refreshed from the yard's map tile every tick alongside
    /// `climate`, and not saved for the same reason: it is derived from the
    /// tile, so a reload re-derives it.
    #[serde(skip)]
    site_elev_m: f32,
    next_change: u64,
}

impl Default for Weather {
    fn default() -> Self {
        Self::new()
    }
}

impl Weather {
    pub fn new() -> Self {
        Weather {
            sky: Sky::Clear,
            temp_offset: 0.0,
            sky_bias: 0.0,
            climate: Climate::default(),
            site_elev_m: Climate::default().elev_m,
            next_change: 0,
        }
    }

    /// The climate this weather is currently rolling against.
    pub fn climate(&self) -> &Climate {
        &self.climate
    }

    pub fn update(
        &mut self,
        clock: &Clock,
        climate: &Climate,
        site_elev_m: f32,
        rng: &mut impl rand::Rng,
    ) {
        self.climate = *climate;
        self.site_elev_m = site_elev_m;
        if clock.tick < self.next_change {
            return;
        }
        // During the opening fair-weather window only benign skies appear.
        let menu: Vec<(Sky, f32)> = if clock.tick < FAIR_WEATHER_DAYS * TICKS_PER_DAY {
            vec![(Sky::Clear, 0.7), (Sky::Cloudy, 0.3)]
        } else {
            self.sky_menu(clock, climate)
        };
        self.sky = weighted_pick(&menu, rng.random());
        // Centre the sky anomalies on this menu, not on a notional average
        // one. No RNG draw: it is a property of the menu alone.
        self.sky_bias = -mean_temp_offset(&menu);
        self.temp_offset = rng.random_range(-3.0..3.0);
        self.next_change = clock.tick + rng.random_range(SPELL_TICKS);
    }

    /// The weighted menu of skies for the spell about to start.
    ///
    /// Built from the station's own numbers rather than a hand-made seasonal
    /// list: the month's mean rain days fix how much of the menu is wet, the
    /// thunder-day rate how much of it storms, and whatever is left is split
    /// between the dry skies according to the region's character. So a region
    /// rains as often as its station does, by construction, in every month of
    /// the year — including winter, which the old season-indexed menus made
    /// impossible on the wettest coast in the state.
    fn sky_menu(&self, clock: &Clock, climate: &Climate) -> Vec<(Sky, f32)> {
        // A day is wet if *any* of its spells is, so the per-spell chance is
        // the per-day chance thinned by the number of spells in a day.
        let per_spell =
            |per_day: f32| 1.0 - (1.0 - per_day.clamp(0.0, 1.0)).powf(1.0 / SPELLS_PER_DAY);
        let wet = per_spell(clock.rain_day_chance(climate));

        let month = clock.month();
        let summer_storms = matches!(
            month,
            Month::November | Month::December | Month::January | Month::February
        );
        let storm_days = if summer_storms {
            STORM_DAYS_PER_YEAR * STORM_SUMMER_SHARE / 120.0
        } else {
            STORM_DAYS_PER_YEAR * (1.0 - STORM_SUMMER_SHARE) / 245.0
        };
        let storm = per_spell(storm_days);

        // Precipitation falls as snow when the air is near freezing, which is
        // why the plateau sees it and the coast almost never does.
        let ambient = clock.daily_mean_temp(climate)
            + clock.daily_temp_amplitude(climate) * clock.diurnal_phase();
        let frozen = ambient <= SNOW_TEMP_C;

        let mut menu = Vec::with_capacity(6);
        if frozen {
            menu.push((Sky::Snow, wet));
        } else {
            // Light rain is the common case; steady rain the minority.
            menu.push((Sky::Drizzle, wet * 0.6));
            menu.push((Sky::Rain, wet * 0.4));
        }
        menu.push((Sky::Thunderstorm, storm));

        // Split what is left of the day between the dry skies. A heatwave is a
        // summer-only excursion and is drawn from the clear-sky share.
        let dry = (1.0 - wet - storm).max(0.0);
        let heat = if clock.season() == Season::Summer {
            0.10
        } else {
            0.0
        };
        let dry_menu = [
            (Sky::Clear, 0.50 * climate.sun * (1.0 - heat)),
            (Sky::Heatwave, 0.50 * climate.sun * heat),
            (Sky::Cloudy, 0.30),
            (Sky::Windy, 0.12 * climate.wind),
            (Sky::Fog, 0.08),
        ];
        let dry_total: f32 = dry_menu.iter().map(|(_, w)| w).sum();
        for (sky, w) in dry_menu {
            menu.push((sky, dry * w / dry_total));
        }
        menu
    }

    /// The outside air temperature now: the station's annual curve, shaped by
    /// the time of day, then shifted by today's sky — corrected so the sky mix
    /// itself adds nothing on average — and by the spell's own random
    /// day-to-day anomaly.
    pub fn temperature(&self, clock: &Clock) -> f32 {
        let mean = clock.daily_mean_temp(&self.climate);
        let amplitude = clock.daily_temp_amplitude(&self.climate);
        mean + amplitude * clock.diurnal_phase()
            + self.sky.temp_offset()
            + self.sky_bias
            + self.temp_offset
            + self.lapse()
    }

    /// How much colder this apiary is than its weather station, from the
    /// height between them.
    ///
    /// Measured against the station, never against sea level. The station is
    /// where the normals come from, so its own height is already inside them;
    /// a yard at Liawenee's own altitude must come out at Liawenee's own
    /// temperature, and only the climb above it costs anything.
    pub fn lapse(&self) -> f32 {
        LAPSE_C_PER_M * (self.site_elev_m - self.climate.elev_m)
    }
}

/// The mean of [`Sky::temp_offset`] over a weighted sky menu.
fn mean_temp_offset(menu: &[(Sky, f32)]) -> f32 {
    let total: f32 = menu.iter().map(|(_, w)| w).sum();
    if total <= 0.0 {
        return 0.0;
    }
    menu.iter().map(|(s, w)| s.temp_offset() * w).sum::<f32>() / total
}

/// Pick a sky from a weighted menu given a roll in 0..1. Weights need not sum
/// to exactly 1; the final entry catches any remainder.
fn weighted_pick(menu: &[(Sky, f32)], roll: f32) -> Sky {
    let total: f32 = menu.iter().map(|(_, w)| w).sum();
    let mut acc = 0.0;
    let target = roll * total;
    for (sky, w) in menu {
        acc += w;
        if target < acc {
            return *sky;
        }
    }
    menu.last().map(|(s, _)| *s).unwrap_or(Sky::Clear)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Put the clock at a given season and fraction-through-the-day.
    fn clock_at(season_index: u64, frac: f32) -> Clock {
        let day = season_index * DAYS_PER_SEASON;
        let tick = day * TICKS_PER_DAY + (frac * TICKS_PER_DAY as f32) as u64;
        Clock { tick }
    }

    #[test]
    fn there_is_no_daylight_left_to_spend_once_it_is_dark() {
        // The contract is that this reads 0 once it is dark. Before sunrise it
        // used to hand back a whole photoperiod — true of the day ahead, but
        // not of a trip setting out now — which would have let foragers launch
        // full-length trips at 3 a.m.
        for season in 0..4 {
            let noon = clock_at(season, 0.5);
            assert!(
                noon.ticks_until_dusk() > 0.0,
                "season {season}: midday should have daylight left"
            );
            for frac in [0.0, 0.05, 0.1, 0.9, 0.95, 0.999] {
                let c = clock_at(season, frac);
                if c.light() > 0.0 {
                    continue; // long summer days reach into these hours
                }
                assert_eq!(
                    c.ticks_until_dusk(),
                    0.0,
                    "season {season} at {frac} of the day is dark (light {}), \
                     so no daylight remains to spend",
                    c.light()
                );
            }
        }
    }

    #[test]
    fn weather_effects_are_ordered_and_signed() {
        // Foraging willingness: calm skies beat foul ones; storms ground bees.
        assert!(Sky::Clear.forage_factor() > Sky::Cloudy.forage_factor());
        assert!(Sky::Cloudy.forage_factor() > Sky::Fog.forage_factor());
        assert!(Sky::Fog.forage_factor() > Sky::Rain.forage_factor());
        assert!(Sky::Rain.forage_factor() > Sky::Snow.forage_factor());
        assert_eq!(Sky::Thunderstorm.forage_factor(), 0.0);

        // Wind slows flight; other skies don't.
        assert!(Sky::Windy.flight_speed_factor() < 1.0);
        assert_eq!(Sky::Clear.flight_speed_factor(), 1.0);

        // Fog closes in scouting range; other skies don't.
        assert!(Sky::Fog.scout_range_factor() < 1.0);
        assert_eq!(Sky::Clear.scout_range_factor(), 1.0);

        // A heatwave is hotter than clear weather; snow is colder.
        let clock = clock_at(1, 0.5); // summer noon
        let mut w = Weather::new();
        let clear = w.temperature(&clock);
        w.sky = Sky::Heatwave;
        assert!(w.temperature(&clock) > clear, "heatwave should be hotter");
        w.sky = Sky::Snow;
        assert!(w.temperature(&clock) < clear, "snow should be colder");
    }

    #[test]
    fn opening_days_are_always_fair_then_can_turn_foul() {
        use rand::SeedableRng;
        use rand::rngs::StdRng;

        let climate = Climate::default();
        // Across the whole opening grace window and many seeds the sky must stay
        // benign (clear or cloudy) so a fresh colony can forage from day one.
        for seed in 0..64u64 {
            let mut rng: StdRng = StdRng::seed_from_u64(seed);
            let mut w = Weather::new();
            for tick in 0..FAIR_WEATHER_DAYS * TICKS_PER_DAY {
                w.update(&Clock { tick }, &climate, climate.elev_m, &mut rng);
                assert!(
                    matches!(w.sky, Sky::Clear | Sky::Cloudy),
                    "grace-period sky must be benign, got {:?} at tick {tick} (seed {seed})",
                    w.sky
                );
            }
        }

        // Once the grace window has passed, foul weather is possible again.
        // Sample an autumn day (rain-prone, well past the grace window) many
        // times; a fresh `Weather` re-rolls immediately (`next_change` == 0).
        let autumn = Clock {
            tick: 26 * TICKS_PER_DAY,
        };
        assert_eq!(autumn.season(), Season::Autumn);
        let mut rng: StdRng = StdRng::seed_from_u64(0);
        let foul_seen = (0..1000).any(|_| {
            let mut w = Weather::new();
            w.update(&autumn, &climate, climate.elev_m, &mut rng);
            !matches!(w.sky, Sky::Clear | Sky::Cloudy)
        });
        assert!(
            foul_seen,
            "foul weather should be possible after the grace window"
        );
    }

    #[test]
    fn monthly_mean_temperature_is_smooth_and_anchored() {
        // A month's mean temperature is reached at its midpoint; September (the
        // year-start month) sits at day-of-year 2.0.
        //
        // This used to compare against `Month::base_temp`, a single invented
        // island-wide curve (January 27 °C, July 2 °C — about 9 °C too hot in
        // summer and 7 °C too cold in winter). The curve now comes from the
        // local station's published normals, so the anchor is the station's own
        // `(mean max + mean min) / 2`.
        let c = Climate::default(); // Hobart (Ellerslie Road)
        let sep_mid = Clock {
            tick: 2 * TICKS_PER_DAY,
        };
        assert_eq!(sep_mid.month(), Month::September);
        assert!(
            (sep_mid.daily_mean_temp(&c) - c.normals[Month::September as usize].mean()).abs()
                < 0.01,
            "mid-month should read the station's own September mean"
        );

        // No overnight snap at a month boundary (September→October, day 4)...
        let before = Clock {
            tick: 4 * TICKS_PER_DAY - 1,
        }
        .daily_mean_temp(&c);
        let after = Clock {
            tick: 4 * TICKS_PER_DAY + 1,
        }
        .daily_mean_temp(&c);
        assert!(
            (before - after).abs() < 0.1,
            "temperature must not jump at a month boundary ({before} vs {after})"
        );

        // ...nor across the year wrap (August→September, day 47→0).
        let wrap = DAYS_PER_YEAR * TICKS_PER_DAY;
        let pre = Clock { tick: wrap - 1 }.daily_mean_temp(&c);
        let post = Clock { tick: wrap + 1 }.daily_mean_temp(&c);
        assert!(
            (pre - post).abs() < 0.1,
            "temperature must not jump at the year wrap ({pre} vs {post})"
        );

        // The curve tracks the seasons: deep summer (January) is warmer than
        // deep winter (July). Hobart's real annual range is 17.9 °C against
        // 8.9 °C — a 9 °C swing, not the 25 °C the invented curve had.
        let jan = Clock {
            tick: 18 * TICKS_PER_DAY,
        };
        let jul = Clock {
            tick: 42 * TICKS_PER_DAY,
        };
        assert_eq!(jan.month(), Month::January);
        assert_eq!(jul.month(), Month::July);
        assert!(
            jan.daily_mean_temp(&c) > jul.daily_mean_temp(&c) + 7.0,
            "January should be well warmer than July"
        );
    }

    /// Every region, so a failure names the one that drifted.
    fn all_climates() -> Vec<(&'static str, Climate)> {
        use crate::sim::Region::*;
        [
            WestCoast, Highlands, Midlands, EastCoast, South, BassStrait, NorthWest,
        ]
        .iter()
        .map(|r| (r.name(), r.climate()))
        .collect()
    }

    /// Sample the modelled temperature every game-hour of a month.
    fn month_samples(climate: &Climate, month_index: u64) -> Vec<f32> {
        let w = Weather {
            site_elev_m: Climate::default().elev_m,
            sky: Sky::Clear,
            temp_offset: 0.0,
            sky_bias: 0.0,
            climate: *climate,
            next_change: u64::MAX,
        };
        let day0 = month_index * DAYS_PER_MONTH;
        (0..DAYS_PER_MONTH * 24)
            .map(|h| {
                let clock = Clock {
                    tick: day0 * TICKS_PER_DAY + h * TICKS_PER_DAY / 24,
                };
                // The bare climate curve: no sky offset, no daily anomaly.
                clock.daily_mean_temp(climate)
                    + clock.daily_temp_amplitude(climate) * clock.diurnal_phase()
                    + w.temp_offset
            })
            .collect()
    }

    #[test]
    fn every_region_tracks_its_stations_monthly_normals() {
        // The climate's whole purpose: a month in a region must read like the
        // Bureau's normals for the station standing for it. Mean within
        // ±1.5 °C, and the daily extremes within ±2 °C.
        for (name, climate) in all_climates() {
            for moy in 0..12u64 {
                let month = Month::from_index((YEAR_START_MONTH + moy) % 12);
                let n = &climate.normals[month as usize];
                let s = month_samples(&climate, moy);
                let mean = s.iter().sum::<f32>() / s.len() as f32;
                let hi = s.iter().cloned().fold(f32::MIN, f32::max);
                let lo = s.iter().cloned().fold(f32::MAX, f32::min);
                assert!(
                    (mean - n.mean()).abs() <= 1.5,
                    "{name} {}: mean {mean:.1} vs normal {:.1}",
                    month.name(),
                    n.mean()
                );
                assert!(
                    (hi - n.max).abs() <= 2.0,
                    "{name} {}: daily max {hi:.1} vs normal {:.1}",
                    month.name(),
                    n.max
                );
                assert!(
                    (lo - n.min).abs() <= 2.0,
                    "{name} {}: daily min {lo:.1} vs normal {:.1}",
                    month.name(),
                    n.min
                );
            }
        }
    }

    #[test]
    fn the_weather_a_colony_actually_feels_still_averages_out_to_the_normals() {
        // `every_region_tracks_its_stations_monthly_normals` checks the bare
        // climate curve. But no bee ever feels that curve: what reaches the
        // colony is the curve *plus* the spell's sky offset and its random
        // day-to-day anomaly. Those two are only centred on zero if the mix of
        // skies a month actually rolls is the mix the offsets were balanced
        // against — a clear day at +1 °C has to be paid for by the wet ones.
        //
        // That balance is the whole point of the work package ("weather and
        // climate statistically match the BoM normals"), and nothing else here
        // tests it: get the sky weights or `temp_offset` wrong and the bare
        // curve stays perfect while the simulation runs warm.
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        for (name, climate) in all_climates() {
            let mut rng: StdRng = StdRng::seed_from_u64(9);
            let mut w = Weather::new();
            let start = FAIR_WEATHER_DAYS * TICKS_PER_DAY;
            let (mut sum, mut n) = ([0.0f64; 12], [0u64; 12]);
            // Six game-years, sampled hourly: enough spells that the sky mix
            // settles, cheap enough to stay in the normal test run.
            for d in 0..6 * DAYS_PER_YEAR {
                for h in 0..24 {
                    let clock = Clock {
                        tick: start + d * TICKS_PER_DAY + h * TICKS_PER_DAY / 24,
                    };
                    w.update(&clock, &climate, climate.elev_m, &mut rng);
                    let m = clock.month() as usize;
                    sum[m] += w.temperature(&clock) as f64;
                    n[m] += 1;
                }
            }
            for m in 0..12 {
                let got = (sum[m] / n[m] as f64) as f32;
                let want = climate.normals[m].mean();
                assert!(
                    (got - want).abs() <= 1.0,
                    "{name} {}: lived-through mean {got:.1} against the station's {want:.1}",
                    Month::from_index(m as u64).name()
                );
            }
        }
    }

    #[test]
    fn the_day_is_coldest_at_dawn_and_warmest_mid_afternoon() {
        // Hobart in January: the shape of the day, not just its average.
        let c = Climate::default();
        let jan = 16 * TICKS_PER_DAY; // first day of January (month 4 of the year)
        let at = |frac: f32| Clock {
            tick: jan + (frac * TICKS_PER_DAY as f32) as u64,
        };
        let temp = |frac: f32| {
            let clock = at(frac);
            clock.daily_mean_temp(&c) + clock.daily_temp_amplitude(&c) * clock.diurnal_phase()
        };
        let (sunrise, _) = at(0.0).sun_times();
        let dawn = temp(sunrise + 0.001);
        let afternoon = temp(TEMP_PEAK_FRAC);
        let noon = temp(0.5);
        let midnight = temp(0.999);
        assert!(dawn < noon, "dawn {dawn:.1} should be colder than noon");
        assert!(
            noon < afternoon,
            "mid afternoon {afternoon:.1} should beat noon {noon:.1}"
        );
        assert!(
            midnight > dawn && midnight < afternoon,
            "midnight {midnight:.1} should sit between dawn and the peak"
        );
        // Smooth across both turning points and across midnight.
        for &f in &[sunrise, TEMP_PEAK_FRAC, 0.0, 1.0] {
            let a = temp((f + 0.998) % 1.0);
            let b = temp((f + 0.002) % 1.0);
            assert!(
                (a - b).abs() < 0.5,
                "temperature jumps at {f}: {a:.2} vs {b:.2}"
            );
        }
    }

    #[test]
    fn day_length_matches_published_sun_tables_at_hobart() {
        // Hobart, 42.89° S. Reference day lengths (sunrise to sunset, upper
        // limb, refraction included): ~15 h 22 m at the December solstice,
        // ~9 h 01 m at the June one and ~12 h 09 m at the equinoxes. Allow
        // 10 minutes, which also covers the 1-day granularity of the
        // declination approximation.
        let lat = -42.89;
        let check = |doy: f32, want_h: f32, want_m: f32, what: &str| {
            let got = day_length_hours(lat, doy);
            let want = want_h + want_m / 60.0;
            assert!(
                (got - want).abs() <= 10.0 / 60.0,
                "{what}: {:.0} h {:.0} m, expected {want_h} h {want_m} m",
                got.floor(),
                (got.fract() * 60.0).round()
            );
        };
        check(355.0, 15.0, 22.0, "December solstice (21 Dec)");
        check(171.0, 9.0, 1.0, "June solstice (21 Jun)");
        check(79.0, 12.0, 9.0, "March equinox (20 Mar)");
        check(265.0, 12.0, 9.0, "September equinox (23 Sep)");
    }

    #[test]
    fn the_shortest_day_falls_at_the_june_solstice() {
        // The old hand-written month table bottomed out in *July*, a month
        // late, which put the colony's day-length cues out of step with the
        // season. Walk the whole game year an hour at a time and find the
        // shortest and longest days.
        let mut shortest = (f32::MAX, Month::January);
        let mut longest = (f32::MIN, Month::January);
        for d in 0..DAYS_PER_YEAR {
            let clock = Clock {
                tick: d * TICKS_PER_DAY,
            };
            let p = clock.photoperiod();
            if p < shortest.0 {
                shortest = (p, clock.month());
            }
            if p > longest.0 {
                longest = (p, clock.month());
            }
        }
        assert_eq!(
            shortest.1,
            Month::June,
            "the shortest day should fall in June, not {}",
            shortest.1.name()
        );
        assert!(
            matches!(longest.1, Month::December | Month::January),
            "the longest day should fall around the December solstice, not {}",
            longest.1.name()
        );
        // And the island's real figures, not the old 19.2 h midsummer.
        assert!(
            (longest.0 * 24.0 - 15.3).abs() < 0.3,
            "midsummer day is {:.2} h",
            longest.0 * 24.0
        );
        assert!(
            (shortest.0 * 24.0 - 9.1).abs() < 0.3,
            "midwinter day is {:.2} h",
            shortest.0 * 24.0
        );
    }

    #[test]
    fn the_game_year_maps_onto_the_real_calendar() {
        // Day 0 of the game year is 1 September; each game-month covers its
        // real month evenly.
        let doy = |d: u64| {
            Clock {
                tick: d * TICKS_PER_DAY,
            }
            .real_day_of_year()
        };
        assert!((doy(0) - Month::September.start_day_of_year()).abs() < 0.01);
        assert!((doy(4) - Month::October.start_day_of_year()).abs() < 0.01);
        assert!((doy(16) - Month::January.start_day_of_year()).abs() < 0.01);
        // Months add up to a common year.
        assert_eq!(Month::December.start_day_of_year(), 334.0);
        assert_eq!(
            Month::December.start_day_of_year() + Month::December.days(),
            365.0
        );
    }

    /// Run a region's weather for `years` game-years and report, per year,
    /// how many days saw rain or snow and how many saw a thunderstorm.
    fn weather_year_counts(climate: &Climate, years: u64, seed: u64) -> (f32, f32, bool) {
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let mut rng: StdRng = StdRng::seed_from_u64(seed);
        let mut w = Weather::new();
        // Start past the opening fair-weather window.
        let start = FAIR_WEATHER_DAYS * TICKS_PER_DAY;
        let (mut wet, mut storm, mut winter_rain) = (0u64, 0u64, false);
        for d in 0..years * DAYS_PER_YEAR {
            let (mut day_wet, mut day_storm) = (false, false);
            for t in 0..TICKS_PER_DAY {
                let clock = Clock {
                    tick: start + d * TICKS_PER_DAY + t,
                };
                w.update(&clock, climate, climate.elev_m, &mut rng);
                match w.sky {
                    Sky::Thunderstorm => {
                        day_storm = true;
                        day_wet = true;
                    }
                    Sky::Rain | Sky::Drizzle | Sky::Snow => {
                        day_wet = true;
                        if clock.season() == Season::Winter && w.sky != Sky::Snow {
                            winter_rain = true;
                        }
                    }
                    _ => {}
                }
            }
            wet += day_wet as u64;
            storm += day_storm as u64;
        }
        let y = years as f32;
        (wet as f32 / y, storm as f32 / y, winter_rain)
    }

    #[test]
    fn rain_days_match_each_stations_normals() {
        // A game-year is 48 days, so compare *frequencies*: the share of days
        // that are wet, scaled to a 365-day year, against the station's mean
        // annual rain days. The old season-indexed menus could not rain at all
        // in winter — on the wettest coast in the state.
        for (name, climate) in all_climates() {
            let want: f32 = climate.normals.iter().map(|n| n.rain_days).sum();
            let (wet, storms, winter_rain) = weather_year_counts(&climate, 8, 20);
            let got = wet / DAYS_PER_YEAR as f32 * 365.0;
            assert!(
                (got - want).abs() <= want * 0.25,
                "{name}: {got:.0} rain days a year against the station's {want:.0}"
            );
            assert!(
                storms <= 12.0,
                "{name}: {storms:.1} thunder-days a game-year is too many"
            );
            assert!(winter_rain, "{name}: it must be able to rain in winter");
        }
    }

    #[test]
    fn storms_are_rare_and_fall_mostly_in_the_warm_months() {
        // Tasmania sees roughly 5–10 thunder-days a year, overwhelmingly
        // November–February. Against the old menu's 9% of every summer spell,
        // which worked out at a storm every few days.
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let climate = Climate::default();
        let mut rng: StdRng = StdRng::seed_from_u64(5);
        let mut w = Weather::new();
        let start = FAIR_WEATHER_DAYS * TICKS_PER_DAY;
        let years = 25u64;
        let (mut warm, mut cool) = (0u64, 0u64);
        for d in 0..years * DAYS_PER_YEAR {
            let mut stormy = None;
            for t in 0..TICKS_PER_DAY {
                let clock = Clock {
                    tick: start + d * TICKS_PER_DAY + t,
                };
                w.update(&clock, &climate, climate.elev_m, &mut rng);
                if w.sky == Sky::Thunderstorm {
                    stormy = Some(clock.month());
                }
            }
            match stormy {
                Some(Month::November | Month::December | Month::January | Month::February) => {
                    warm += 1
                }
                Some(_) => cool += 1,
                None => {}
            }
        }
        // Scale the 48-day game year up to a real one.
        let per_year = (warm + cool) as f32 / years as f32 / DAYS_PER_YEAR as f32 * 365.0;
        assert!(
            (3.0..=12.0).contains(&per_year),
            "{per_year:.1} thunder-days a year, expected about 5–10"
        );
        assert!(
            warm > cool,
            "storms should favour Nov–Feb ({warm} warm against {cool} cool)"
        );
    }

    #[test]
    fn snow_falls_on_the_plateau_and_not_on_the_coast() {
        // Snow is decided by the air temperature when the precipitation falls,
        // not by the season, so Liawenee whitens on winter nights while
        // Strahan — wetter still, but mild — almost never does.
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let count = |climate: &Climate, seed: u64| {
            let mut rng: StdRng = StdRng::seed_from_u64(seed);
            let mut w = Weather::new();
            let start = FAIR_WEATHER_DAYS * TICKS_PER_DAY;
            let mut snow = 0u64;
            for t in 0..4 * DAYS_PER_YEAR * TICKS_PER_DAY {
                w.update(
                    &Clock { tick: start + t },
                    climate,
                    climate.elev_m,
                    &mut rng,
                );
                snow += (w.sky == Sky::Snow) as u64;
            }
            snow
        };
        use crate::sim::Region;
        let highlands = count(&Region::Highlands.climate(), 3);
        let west = count(&Region::WestCoast.climate(), 3);
        let east = count(&Region::EastCoast.climate(), 3);
        assert!(highlands > 0, "the Central Plateau must see snow");
        assert!(
            highlands > west * 4,
            "the plateau should out-snow the west coast ({highlands} vs {west})"
        );
        assert!(
            east * 20 < highlands,
            "the east coast should barely see snow ({east} vs {highlands})"
        );
    }

    #[test]
    fn a_saved_weather_reloads_and_re_derives_its_climate() {
        // `Weather` is saved per apiary. The climate it rolls against is *not*
        // saved — it comes from the yard's map tile — so a decoded `Weather`
        // must still be usable, and the first `update` must restore the right
        // station. Older saves carry a `temp_delta` field that no longer
        // exists; unknown fields are ignored.
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        let mut w = Weather::new();
        w.sky = Sky::Rain;
        w.temp_offset = 1.25;
        let bytes = rmp_serde::to_vec_named(&w).expect("encode");
        let mut back: Weather = rmp_serde::from_slice(&bytes).expect("decode");
        assert_eq!(back.sky, Sky::Rain);
        assert_eq!(back.temp_offset, 1.25);
        assert_eq!(back.climate().station, Climate::default().station);

        // A save written before `sky_bias` existed has no such key; it must
        // still decode, reading the field as 0.0 (the old behaviour) until the
        // spell next rolls. Encode the old shape directly rather than trusting
        // a hand-edited blob.
        #[derive(Serialize)]
        struct OldWeather {
            sky: Sky,
            temp_offset: f32,
            next_change: u64,
        }
        let older = rmp_serde::to_vec_named(&OldWeather {
            sky: Sky::Rain,
            temp_offset: 1.25,
            next_change: 0,
        })
        .expect("encode old shape");
        let older: Weather = rmp_serde::from_slice(&older).expect("decode pre-sky_bias save");
        assert_eq!(older.sky, Sky::Rain);
        assert_eq!(older.sky_bias, 0.0);

        let cold = crate::sim::Region::Highlands.climate();
        let mut rng: StdRng = StdRng::seed_from_u64(1);
        back.update(
            &Clock {
                tick: 40 * TICKS_PER_DAY,
            },
            &cold,
            cold.elev_m,
            &mut rng,
        );
        assert_eq!(back.climate().station, cold.station);
    }

    #[test]
    fn calendar_maps_days_to_months_and_seasons() {
        // A fresh game opens on the spring build-up: September, day 1.
        let start = Clock::new();
        assert_eq!(start.month(), Month::September);
        assert_eq!(start.season(), Season::Spring);
        assert_eq!(start.day_of_month(), 0);

        // Each month is DAYS_PER_MONTH days; the year rolls Sep→…→Aug and the
        // derived season always agrees with the month's own season.
        for d in 0..DAYS_PER_YEAR {
            let c = Clock {
                tick: d * TICKS_PER_DAY + TICKS_PER_DAY / 2,
            };
            assert_eq!(
                c.season(),
                c.month().season(),
                "season() must agree with month().season() on day {d}"
            );
        }
        // Three months in (Sep+3) we reach December / summer.
        let dec = Clock {
            tick: 12 * TICKS_PER_DAY,
        };
        assert_eq!(dec.month(), Month::December);
        assert_eq!(dec.season(), Season::Summer);
    }

    #[test]
    fn weighted_pick_selects_within_the_menu() {
        let menu = [(Sky::Clear, 0.5), (Sky::Rain, 0.3), (Sky::Fog, 0.2)];
        assert_eq!(weighted_pick(&menu, 0.0), Sky::Clear);
        assert_eq!(weighted_pick(&menu, 0.6), Sky::Rain);
        assert_eq!(weighted_pick(&menu, 0.95), Sky::Fog);
        // A roll that rounds past the summed weight falls back to the last entry.
        assert_eq!(weighted_pick(&menu, 1.0), Sky::Fog);
    }

    #[test]
    fn nights_are_darker_and_days_longer_in_summer() {
        // Summer (index 1) has a longer photoperiod than winter (index 3).
        let summer = clock_at(1, 0.5); // noon
        let winter = clock_at(3, 0.5); // noon
        assert!(summer.season() == Season::Summer);
        assert!(winter.season() == Season::Winter);
        // Daylight still to come at noon is half the photoperiod, so summer
        // offers more of it than winter.
        //
        // This used to be asserted at `clock_at(season, 0.0)`, called "dawn" —
        // but 0.0 is midnight. It passed only because `ticks_until_dusk` then
        // handed back a whole photoperiod in the dark, which is the bug
        // `there_is_no_daylight_left_to_spend_once_it_is_dark` now forbids.
        assert!(
            summer.ticks_until_dusk() > winter.ticks_until_dusk(),
            "summer should offer more foraging daylight than winter"
        );
    }

    #[test]
    fn the_next_sunrise_and_dusk_are_the_edges_of_daylight() {
        for (day, frac) in [(0, 0.1), (0, 0.5), (0, 0.95), (2, 0.3), (2, 0.8)] {
            let c = clock_at(day, frac);
            for (edge, rising) in [(c.next_sunrise(), true), (c.next_dusk(), false)] {
                assert!(edge > c.tick && edge - c.tick <= TICKS_PER_DAY);
                let mut at = c;
                at.tick = edge;
                assert_eq!(at.is_day(), rising);
                at.tick = edge - 1;
                if at.tick > c.tick {
                    assert_eq!(at.is_day(), !rising);
                }
            }
        }
    }

    #[test]
    fn light_is_zero_at_midnight_and_peaks_near_noon() {
        let midnight = clock_at(0, 0.0);
        assert_eq!(midnight.light(), 0.0);
        assert!(!midnight.is_day());
        let noon = clock_at(0, 0.5);
        assert!(noon.light() > 0.9);
        assert!(noon.is_day());
    }

    #[test]
    fn daylight_budget_shrinks_toward_dusk() {
        let season = 0; // Spring
        let morning = clock_at(season, 0.35);
        let afternoon = clock_at(season, 0.60);
        assert!(
            afternoon.ticks_until_dusk() < morning.ticks_until_dusk(),
            "daylight remaining must fall as the day progresses"
        );
        // After dusk there is no daylight left.
        let night = clock_at(season, 0.95);
        assert_eq!(night.ticks_until_dusk(), 0.0);
    }

    #[test]
    fn the_sun_crosses_north_at_noon_and_swings_east_to_west() {
        // Tasmania is in the southern hemisphere, so the midday sun stands in
        // the north. A dancing bee takes her bearings off this, so getting it
        // backwards would send every recruit the wrong way.
        let season = 1; // summer
        let noon = clock_at(season, 0.5);
        assert!(
            noon.sun_azimuth().abs() < 0.01,
            "the midday sun should stand due north: {}",
            noon.sun_azimuth()
        );

        let (sr, ss) = noon.sun_times();
        // The sweep carries on unwrapped through the night, so compare these as
        // compass directions rather than as raw angles.
        let wrap = |a: f32| (a + PI).rem_euclid(2.0 * PI) - PI;
        let dawn = wrap(clock_at(season, sr + 0.002).sun_azimuth());
        let dusk = wrap(clock_at(season, ss - 0.002).sun_azimuth());
        assert!(
            (dawn - FRAC_PI_2).abs() < 0.05,
            "it should rise in the east: {dawn}"
        );
        assert!(
            (dusk + FRAC_PI_2).abs() < 0.05,
            "and set in the west: {dusk}"
        );

        // It only ever moves one way round through the day. Ticks are coarse, so
        // judge by the clock's own notion of daylight rather than by the
        // fractional times, which can quantise back over the boundary.
        let mut last = f32::INFINITY;
        let mut seen = 0;
        for i in 0..=40 {
            let c = clock_at(season, sr + (ss - sr) * (i as f32 / 40.0));
            if c.light() <= 0.0 {
                continue;
            }
            let a = c.sun_azimuth();
            assert!(a <= last, "the sun went backwards: {a} after {last}");
            last = a;
            seen += 1;
        }
        assert!(seen > 30, "too little of the day was sampled: {seen}");
    }

    #[test]
    fn sun_elevation_is_continuous_across_dusk() {
        // Around sunset the elevation should pass smoothly through ~0 rather
        // than jump, so temperature and light don't snap.
        let season = 1;
        let ss = 0.5 + clock_at(season, 0.0).photoperiod() * 0.5;
        let just_before = clock_at(season, ss - 0.002).sun_elevation();
        let just_after = clock_at(season, ss + 0.002).sun_elevation();
        assert!(just_before.abs() < 0.1);
        assert!(just_after.abs() < 0.1);
    }

    #[test]
    fn a_yard_up_a_mountain_is_colder_than_one_at_its_station() {
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        // The whole point of the lapse rate. Same clock, same station, same
        // spell — only the ground under the yard differs.
        let clock = Clock {
            tick: 200 * TICKS_PER_DAY,
        };
        let climate = crate::sim::Region::South.climate();
        let mut rng: StdRng = StdRng::seed_from_u64(9);
        let mut low = Weather::new();
        low.update(&clock, &climate, climate.elev_m, &mut rng);
        let mut high = low;
        high.update(&clock, &climate, climate.elev_m + 1000.0, &mut rng);
        // `update` only redraws when the spell has run out, and it has not, so
        // the sky and both anomalies are identical and the whole difference is
        // the height. A kilometre at Tasmania's measured -6.19 °C/km.
        let drop = low.temperature(&clock) - high.temperature(&clock);
        assert!(
            (drop - 6.19).abs() < 0.01,
            "a kilometre of climb is worth {drop:.2} °C"
        );
    }

    #[test]
    fn the_lapse_rate_is_measured_from_the_station_not_from_the_sea() {
        use rand::SeedableRng;
        use rand::rngs::StdRng;
        // The bug this exists to stop. Liawenee, the Highlands station, stands
        // at 1,054.8 m, and its published normals already contain every degree
        // of that height. Treating them as sea-level readings and then
        // subtracting the climb a second time would chill the whole Central
        // Plateau by 6.5 °C — not a rounding error, a different climate.
        //
        // So a yard at the station's own height must read exactly the
        // station's own temperature, with no correction at all.
        let clock = Clock {
            tick: 30 * TICKS_PER_DAY,
        };
        let highlands = crate::sim::Region::Highlands.climate();
        assert!(
            highlands.elev_m > 1000.0,
            "Liawenee is supposed to be on the plateau"
        );
        let mut rng: StdRng = StdRng::seed_from_u64(4);
        let mut w = Weather::new();
        w.update(&clock, &highlands, highlands.elev_m, &mut rng);
        assert_eq!(w.lapse(), 0.0);
        // And a yard 200 m below the station is *warmer* than it, which a
        // sea-level reference could never produce.
        let mut below = w;
        below.update(&clock, &highlands, highlands.elev_m - 200.0, &mut rng);
        assert!(below.temperature(&clock) > w.temperature(&clock));
        assert!((below.lapse() - 1.238).abs() < 0.01, "{}", below.lapse());
    }

    #[test]
    fn the_island_wide_lapse_correction_is_small_but_not_nothing() {
        // What the lapse rate does to the map as a whole, rather than to one
        // yard. Each region's station sits near sea level except Liawenee, so
        // for most of the island the correction is the tile's own height; the
        // Highlands, where the station is already up, come out close to zero
        // and sometimes positive.
        //
        // Sampled over the real island because that is the only place tiles
        // have real heights. The claim is modest and deliberately so: the
        // correction is cooling on average, it is a degree or two rather than
        // ten, and the Highlands are not the coldest-corrected region despite
        // being the highest — which is exactly what referencing each station
        // to itself buys. Measured on seed 3 over 2,641 land samples at
        // Tasmania's own −6.19 °C/km, the island-wide mean correction is
        // **−1.32 °C**, against −2.27 °C had it been taken from sea level.
        // The Highlands are where the two part company: referenced to
        // Liawenee the region averages **+1.86 °C** — *warming*, because most
        // of its tiles are on the slopes below the 1,054.8 m station — while
        // a sea-level reference would have given it −4.67 °C. That 6.53 °C is
        // the bug this guards against, and it is a whole climate, not a
        // rounding error.
        use crate::sim::world::{MapKind, World};
        let world = World::from_seed(3, MapKind::Tasmania);
        let mask = crate::sim::tasmania::land_mask();
        let (mut n, mut total) = (0u32, 0f64);
        let mut highland = (0u32, 0f64);
        for i in (0..mask.len()).step_by(997) {
            if !mask[i] {
                continue;
            }
            let (x, y) = ((i % world.w as usize) as i32, (i / world.w as usize) as i32);
            let Some(tile) = world.get(x, y) else {
                continue;
            };
            let region = crate::sim::tasmania::region_of(x, y);
            let climate = region.climate();
            let d = LAPSE_C_PER_M * (tile.elevation - climate.elev_m);
            n += 1;
            total += d as f64;
            if region == crate::sim::Region::Highlands {
                highland.0 += 1;
                highland.1 += d as f64;
            }
        }
        let mean = total / n as f64;
        assert!(n > 2000, "only {n} land samples");
        assert!(
            (-3.0..0.0).contains(&mean),
            "the island-wide lapse correction is {mean:.2} °C"
        );
        let hmean = highland.1 / highland.0 as f64;
        assert!(
            hmean > mean,
            "the Highlands correct by {hmean:.2} °C against the island's {mean:.2}, \
             which means the station reference is not being used"
        );
    }
}

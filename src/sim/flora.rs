//! Named Tasmanian flora: bloom windows, forage character, look, and where on
//! the island each species grows (design §11.2 / §11.3). A flower patch carries
//! a [`Species`]; its month bloom curve drives how much nectar/pollen the patch
//! offers at any time of year (see [`super::world::World::regenerate`]), so the
//! forage landscape rises and falls with the real Tasmanian floral calendar —
//! wattle pollen in late winter, the leatherwood flow in high summer, and so on.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::hex;
use super::tasmania::{Region, TAS_SCALE, VegClass, tile_of_lonlat};
use super::time::{DAYS_PER_MONTH, DAYS_PER_YEAR, Month, YEAR_START_MONTH};

/// A flowering plant with its own season, forage character and appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    /// Tasmania's famous summer honey flow (west & south rainforest edges).
    Leatherwood,
    /// Pasture clover — a broad spring-to-autumn staple across farmland.
    WhiteClover,
    /// Tasmanian blue gum — autumn-to-spring nectar & pollen (Bruny heritage).
    BlueGum,
    /// Wild blackberry — a high-summer nectar weed found almost everywhere.
    Blackberry,
    /// Wattle/acacia — abundant late-winter pollen, almost no nectar.
    Wattle,
    /// Generic mixed wildflowers — a broad, unremarkable spring/summer filler.
    Wildflower,
    /// Apple blossom — Spreyton & the Huon orchards, early spring.
    AppleBlossom,
    /// Cherry blossom — the Huon Valley, early spring.
    CherryBlossom,
    /// Lavender rows — Bridestowe/Nabowla, high summer.
    Lavender,
    /// Opium poppy — the Midlands poppy country; pollen only, no nectar.
    Poppy,
    /// Ornamental tulips — Table Cape; a spring spectacle, little forage.
    Tulip,
    /// Tea-tree / manuka (*Leptospermum*) — late-spring and summer scrub
    /// nectar, on wet heath and riverbanks.
    TeaTree,
    /// White or manna gum (*E. viminalis*) — the main autumn nectar source,
    /// carrying colonies from the end of the leatherwood through to winter.
    WhiteGum,
    /// Black or swamp gum (*E. ovata*) — winter and early-spring blossom on
    /// damp lowland flats, one of the few things open in June.
    BlackGum,
    /// Messmate stringybark (*E. obliqua*) — the wet-forest eucalypt of the
    /// west, where blue gum (a lowland tree of the east) does not belong.
    Stringybark,
    /// Prickly box (*Bursaria spinosa*) — the "Tasmanian Christmas bush" of
    /// the dry east, a summer nectar source.
    Bursaria,
    /// Silver banksia (*Banksia marginata*) — late-summer to early-winter
    /// blossom on heath and poor coastal country.
    Banksia,
    /// Gorse (*Ulex europaeus*) — a weed, and a winter-to-spring pollen
    /// source that gets colonies breeding before the wattle.
    Gorse,
    /// Flatweed / catsear (*Hypochaeris radicata*) and the dandelions with it —
    /// the pasture weed that keeps something open through autumn.
    Flatweed,
    /// Canola (*Brassica napus*) — a spring broadacre crop, heavy in both
    /// nectar and pollen while it lasts.
    Canola,
    /// Ivy (*Hedera helix*) — naturalised on old gardens and hedgerows, and
    /// the classic last forage of autumn.
    Ivy,
    /// A town cottage garden — not one plant but a bed of them, which is why
    /// it is the only entry in this table that is not a species at all.
    ///
    /// A garden's forage character is the thing no single species in the list
    /// can say: something out across most of the year, and never very much of
    /// it at once. Modelling it as one entry with a long window and a low
    /// ceiling is a deliberate simplification over modelling a dozen garden
    /// plants, and it is the shape rather than the botany that is being
    /// claimed. See [`Species::window`] and [`Species::yield_shares`].
    ///
    /// Added at the end of the enum on purpose: `reseat_patch` mixes
    /// `species as u64` into a patch's capacity seed, so inserting a variant
    /// anywhere but the end would restate every existing patch on the island.
    CottageGarden,
}

/// The rough shape a patch takes on the ground, which drives how the forage
/// view portrays it: a single flowering tree, a low tangled bush, cultivated
/// crop rows, or an open wildflower meadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthForm {
    /// A flowering tree — eucalypts, orchard trees, leatherwood, wattle.
    Tree,
    /// A low, wide tangled bush — the blackberry bramble.
    Bush,
    /// Neat cultivated rows of a crop — lavender, poppies, tulips.
    Rows,
    /// An open meadow of grass dotted with low flowers — clover, wildflowers.
    Meadow,
    /// A cottage garden: mixed beds of unlike flowers around a house. None of
    /// the four above can say it — a garden is neither a crop in rows nor an
    /// open sward — so the town scene gets a form of its own.
    Garden,
}

impl Species {
    pub fn name(self) -> &'static str {
        match self {
            Species::Leatherwood => "Leatherwood",
            Species::WhiteClover => "White clover",
            Species::BlueGum => "Blue gum",
            Species::Blackberry => "Blackberry",
            Species::Wattle => "Wattle",
            Species::Wildflower => "Wildflowers",
            Species::AppleBlossom => "Apple blossom",
            Species::CherryBlossom => "Cherry blossom",
            Species::Lavender => "Lavender",
            Species::Poppy => "Poppy",
            Species::Tulip => "Tulips",
            Species::TeaTree => "Tea-tree",
            Species::WhiteGum => "White gum",
            Species::BlackGum => "Black gum",
            Species::Stringybark => "Stringybark",
            Species::Bursaria => "Prickly box",
            Species::Banksia => "Silver banksia",
            Species::Gorse => "Gorse",
            Species::Flatweed => "Flatweed",
            Species::Canola => "Canola",
            Species::Ivy => "Ivy",
            Species::CottageGarden => "Cottage garden",
        }
    }

    /// Every species, for menus, tests and colour tables. Order is the enum's
    /// own and carries no meaning.
    pub const ALL: [Species; 22] = [
        Species::Leatherwood,
        Species::WhiteClover,
        Species::BlueGum,
        Species::Blackberry,
        Species::Wattle,
        Species::Wildflower,
        Species::AppleBlossom,
        Species::CherryBlossom,
        Species::Lavender,
        Species::Poppy,
        Species::Tulip,
        Species::TeaTree,
        Species::WhiteGum,
        Species::BlackGum,
        Species::Stringybark,
        Species::Bursaria,
        Species::Banksia,
        Species::Gorse,
        Species::Flatweed,
        Species::Canola,
        Species::Ivy,
        Species::CottageGarden,
    ];

    /// Blossom colour for the map and the resource side-view.
    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Species::Leatherwood => (245, 245, 238), // creamy white
            Species::WhiteClover => (238, 238, 230),
            Species::BlueGum => (232, 240, 220), // pale green-white
            Species::Blackberry => (225, 200, 225), // pale mauve
            Species::Wattle => (245, 210, 60),   // golden
            Species::Wildflower => (240, 200, 90),
            Species::AppleBlossom => (250, 220, 228), // blush pink-white
            Species::CherryBlossom => (250, 200, 214), // pink
            Species::Lavender => (150, 110, 210),     // purple
            // Tasmanian alkaloid-poppy crops are *Papaver somniferum*, grown
            // for yield rather than for the garden. The Tasmanian Department
            // of Natural Resources and Environment's own identification sheet,
            // "Know Your Poppies", describes the flower as "4 petals, pale pink
            // to purple with darker basal blotch". This was previously white
            // with a faint lilac cast, on a review-report observation of the
            // crop that the government's own sheet contradicts.
            Species::Poppy => (228, 176, 208),   // pale pink-mauve
            Species::Tulip => (230, 90, 140),    // bright pink-red
            Species::TeaTree => (250, 248, 242), // white
            Species::WhiteGum => (236, 240, 220), // cream
            Species::BlackGum => (230, 238, 214), // cream
            Species::Stringybark => (226, 232, 208), // cream
            Species::Bursaria => (242, 240, 226), // creamy white
            Species::Banksia => (226, 206, 118), // pale yellow brush
            Species::Gorse => (240, 196, 40),    // deep golden yellow
            Species::Flatweed => (246, 214, 70), // dandelion yellow
            Species::Canola => (244, 222, 70),   // bright crop yellow
            Species::Ivy => (190, 198, 130),     // greenish-yellow umbels
            // A mixed bed has no one colour, and the map has room for one.
            // This is the rose that leads the garden scene's palette (see
            // `GARDEN_FLOWERS`), so the map symbol and the forage view agree
            // about what a town hex is showing.
            Species::CottageGarden => (198, 56, 84),
        }
    }

    /// Blossom glyph in the resource side-view, so species read differently.
    pub fn glyph(self) -> char {
        match self {
            // Golden pollen sprays.
            Species::Wattle | Species::Banksia | Species::Gorse => '\u{2733}', // ✳
            // Cup-shaped garden blooms and crop rows.
            Species::Poppy | Species::Tulip | Species::Canola => '\u{273f}', // ✿
            // Lavender spikes.
            Species::Lavender => '\u{2660}', // ♠ (spike-like)
            // Orchard/tree blossom, and the eucalypts' stamen starbursts.
            Species::AppleBlossom
            | Species::CherryBlossom
            | Species::WhiteGum
            | Species::BlackGum
            | Species::Stringybark => '\u{273c}', // ✼
            // Everything else: a simple five-petal flower.
            _ => '\u{2740}', // ❀
        }
    }

    /// The shape this plant takes on the ground, driving how the forage view
    /// draws the scene (a tree, a bramble bush, cultivated rows, or a meadow).
    pub fn form(self) -> GrowthForm {
        match self {
            Species::Leatherwood
            | Species::BlueGum
            | Species::Wattle
            | Species::AppleBlossom
            | Species::CherryBlossom
            | Species::WhiteGum
            | Species::BlackGum
            | Species::Stringybark
            | Species::Banksia => GrowthForm::Tree,
            // Scrub and hedgerow: low, wide and tangled.
            Species::Blackberry
            | Species::TeaTree
            | Species::Bursaria
            | Species::Gorse
            | Species::Ivy => GrowthForm::Bush,
            Species::Lavender | Species::Poppy | Species::Tulip | Species::Canola => {
                GrowthForm::Rows
            }
            Species::WhiteClover | Species::Wildflower | Species::Flatweed => GrowthForm::Meadow,
            Species::CottageGarden => GrowthForm::Garden,
        }
    }

    /// A subtle canopy tint for tree species, blended into the seasonal foliage
    /// so a wattle reads golden, a blue gum blue-grey, a leatherwood dark
    /// rainforest green, an orchard fresh spring green. `None` = plain green.
    pub fn canopy_tint(self) -> Option<(u8, u8, u8)> {
        match self {
            Species::Wattle => Some((156, 168, 66)),
            Species::BlueGum => Some((122, 152, 132)),
            Species::Leatherwood => Some((40, 92, 60)),
            Species::AppleBlossom | Species::CherryBlossom => Some((120, 168, 96)),
            // The other eucalypts: the same grey-green cast as blue gum, but
            // each a shade apart so a stand reads as its own tree.
            Species::WhiteGum => Some((126, 148, 118)),
            Species::BlackGum => Some((108, 134, 112)),
            Species::Stringybark => Some((96, 124, 100)),
            Species::Banksia => Some((86, 106, 72)),
            // Scrub: gorse is near-black prickly green, ivy a glossy dark.
            Species::Gorse => Some((62, 92, 56)),
            Species::Ivy => Some((46, 86, 50)),
            Species::TeaTree => Some((96, 118, 92)),
            Species::Bursaria => Some((104, 116, 84)),
            _ => None,
        }
    }

    /// How much of the patch's yield is nectar vs pollen, and the overall
    /// richness, as `(nectar_share, pollen_share)` multipliers. Pollen-only
    /// plants (wattle, poppy, gorse) give almost no nectar.
    ///
    /// The five species the procedural island grows — wildflower, clover,
    /// blackberry, wattle and blue gum — are **frozen**: these numbers feed a
    /// patch's capacities, and those are pinned by the flora-index golden test
    /// that stands in for the player's saves (see
    /// `World::flora_sites`). Changing them needs a save migration.
    pub fn yield_shares(self) -> (f32, f32) {
        match self {
            Species::Leatherwood => (1.0, 0.15),
            Species::WhiteClover => (0.8, 0.25),
            Species::BlueGum => (0.7, 0.45),
            Species::Blackberry => (0.7, 0.2),
            Species::Wattle => (0.05, 0.9),
            Species::Wildflower => (0.6, 0.3),
            Species::AppleBlossom => (0.5, 0.5),
            Species::CherryBlossom => (0.5, 0.5),
            Species::Lavender => (0.85, 0.15),
            Species::Poppy => (0.0, 0.85),
            Species::Tulip => (0.05, 0.1),
            // Manuka is worked for nectar; its pollen is a side-line.
            Species::TeaTree => (0.8, 0.3),
            // The autumn eucalypt flow, and a good pollen with it.
            Species::WhiteGum => (0.9, 0.4),
            // Winter blossom: the pollen matters more than the nectar does,
            // because it is what restarts brood rearing.
            Species::BlackGum => (0.7, 0.55),
            Species::Stringybark => (0.6, 0.5),
            Species::Bursaria => (0.7, 0.25),
            // Banksia is a heavy pollen brush as much as a nectar source.
            Species::Banksia => (0.6, 0.6),
            // Gorse has no functional nectaries at all; it is worked purely
            // for pollen, which is exactly what makes it a winter plant worth
            // having near a yard.
            Species::Gorse => (0.02, 0.8),
            Species::Flatweed => (0.45, 0.5),
            // Canola is famously heavy in both — and granulates in the comb.
            Species::Canola => (0.9, 0.7),
            Species::Ivy => (0.7, 0.5),
            // The owner's brief: "a lower peak than a monocrop", because
            // variety is bought at the cost of mass. The monocrop ceiling is
            // canola at (0.9, 0.7), the heaviest pair here; a garden is held
            // to half its nectar and under two-thirds of its pollen, which
            // puts it beside flatweed (0.45, 0.5) — the other plant in this
            // table whose character is a long season rather than a big week.
            Species::CottageGarden => (0.45, 0.42),
        }
    }

    /// This species' bloom window (see [`Window`]).
    ///
    /// **Phenology, and how far to trust it.** The windows below are the
    /// Tasmanian calendar as set out in the project's review report §2f, which
    /// collates the Tasmanian Beekeepers Association's flow calendar and
    /// practitioner accounts. Where I could check a species against a
    /// herbarium-derived flora (the eucalypts, wattle, banksia, bursaria) the
    /// months agree and that is noted; several (tea-tree, canola, ivy, gorse,
    /// flatweed, the orchard crops) I could **not** independently verify and
    /// they are the review's figures taken on trust. One is a known conflict,
    /// flagged on blue gum.
    fn window(self) -> Window {
        use Window as W;
        match self {
            // Jan–Apr, peaking mid-Jan to mid-Mar. The old model had it
            // Dec–Feb, which cut the flow off a month and a half early. The
            // genus is described as flowering "late summer and autumn", and
            // the leatherwood harvest runs Jan–Mar, both consistent.
            Species::Leatherwood => W::new(0.0, 0.5, 2.5, 4.0),
            // Pasture clover: a long spring-to-autumn staple, fullest from
            // late November through to the February heat.
            Species::WhiteClover => W::new(9.0, 10.5, 13.5, 15.5),
            // Spring and early summer. **Conflict:** Flora-of-Australia-derived
            // records give the species as a whole May–January, which would put
            // it in flower all winter; the Tasmanian accounts (and the swift
            // parrot's Tasmanian breeding season, which is timed to it) put the
            // Tasmanian flow in spring and early summer. The game follows the
            // Tasmanian account. The old model peaked it in **July**, which no
            // source supports.
            Species::BlueGum => W::new(7.5, 8.5, 11.5, 12.5),
            // Flowers Nov–Jan; the fruit the plant is notorious for comes
            // after.
            Species::Blackberry => W::new(10.0, 11.0, 12.5, 13.5),
            // Jul–Nov, matching the herbarium record for *A. dealbata*. The
            // late-winter pollen flood that restarts brood rearing.
            Species::Wattle => W::new(6.0, 6.8, 8.5, 10.5),
            // No single plant behind it: a broad spring-and-summer filler.
            Species::Wildflower => W::new(8.0, 9.5, 13.0, 14.5),
            // Real Tasmanian apple blossom is September–October. The old model
            // opened it in August and ran it to November.
            Species::AppleBlossom => W::new(8.2, 8.7, 9.6, 10.3),
            // Cherry opens a little ahead of apple and is over sooner.
            Species::CherryBlossom => W::new(8.0, 8.4, 9.2, 9.9),
            // Bridestowe's rows are cut in January; the bloom is Dec–Jan.
            Species::Lavender => W::new(10.8, 11.3, 12.5, 13.3),
            Species::Poppy => W::new(10.2, 10.7, 11.7, 12.2),
            // Table Cape opens the farm from late September and says the best
            // of it is the first fortnight of October (verified: the farm's
            // own visiting information).
            Species::Tulip => W::new(8.6, 9.0, 9.7, 10.1),
            // Late spring into summer. Unverified: I could not reach a
            // Tasmanian flora for *Leptospermum* flowering months.
            Species::TeaTree => W::new(9.8, 10.5, 12.3, 13.2),
            // Dec–May (herbarium record), the main autumn source and the plant
            // that fills the April hole the old calendar left. It is the only
            // thing carrying several districts through May, so the tail really
            // does run to the end of the month rather than its middle.
            Species::WhiteGum => W::new(11.0, 12.0, 15.0, 17.0),
            // Jun–Nov (herbarium record): blossom through the winter on damp
            // lowland flats.
            Species::BlackGum => W::new(5.0, 6.0, 9.5, 11.0),
            // Summer into autumn. The record for *E. obliqua* only says
            // "most months", so this is a judgement call: it is placed to
            // overlap the leatherwood and carry the west into autumn.
            Species::Stringybark => W::new(11.5, 12.5, 14.5, 15.5),
            // "Mainly in summer" (herbarium record) — the Tasmanian Christmas
            // bush.
            Species::Bursaria => W::new(10.8, 11.5, 13.5, 14.5),
            // "Late summer to early winter" (herbarium record): Feb–Jun.
            Species::Banksia => W::new(1.0, 1.8, 4.5, 5.8),
            // Spring, with a second flowering in autumn — see
            // [`Species::second_window`], which carries the autumn half. The
            // Tasmanian Department of Natural Resources and Environment's weed
            // index says the buds "develop during February and March, although
            // flowering tends to occur in spring and autumn", and Weeds
            // Australia says flower "can be produced at almost all times of the
            // year but usually appear in two distinct periods — spring and
            // autumn". This window used to be a single trapezoid peaking
            // through the winter, taken from accounts of the European native
            // range, where gorse does flower mainly in one spring block. The
            // naturalised Australian population does not behave that way.
            //
            // The two windows are deliberately given long tails that overlap
            // across the winter rather than closing cleanly, so the trough
            // between the peaks bottoms out around half strength instead of
            // nothing. That is what both sources describe — two distinct
            // peaks, but flower available at almost any time — and it keeps
            // gorse in its real role for a Tasmanian beekeeper, which is the
            // pollen that carries a colony through the cold.
            Species::Gorse => W::new(4.5, 8.0, 10.5, 11.5),
            // Spring right through autumn — the weed that is always open.
            // Deliberately given a low ceiling rather than a narrow window,
            // because that is what it is really like to work.
            Species::Flatweed => W::new(9.0, 10.0, 15.0, 17.0),
            // Tasmanian spring canola. Unverified: I could only find
            // Australian spring-sown canola generally, not a Tasmanian date.
            Species::Canola => W::new(8.8, 9.3, 10.5, 11.3),
            // Late summer to autumn — the northern hemisphere's September-to-
            // November ivy flow, turned round the calendar. Inferred, not
            // sourced from a Tasmanian record.
            Species::Ivy => W::new(1.2, 2.0, 3.8, 4.8),
            // August to the end of May: bulbs and wallflower first, then the
            // roses and perennials through the summer, then the salvias and
            // the late daisies into autumn. Ten and a half months, against
            // canola's two and a half, and the longest window in the table.
            //
            // **Not sourced, and not sourceable.** There is no herbarium
            // record for "a garden". What is being claimed is the *shape* a
            // mixed planting gives a colony — long and low where a crop is
            // short and tall — and that shape is the owner's design intent
            // rather than a phenological finding. The individual plants
            // behind it are ordinary Tasmanian cottage-garden stock; which
            // ones, and in what proportion, is not modelled.
            Species::CottageGarden => W::new(7.0, 9.0, 14.0, 17.5),
        }
    }

    /// A second flowering, for the few plants that have one.
    ///
    /// Most species are one trapezoid on the calendar and nothing more, which
    /// is why [`Window`] is shaped the way it is. Gorse is not: the naturalised
    /// Australian population flowers in two distinct periods, spring and
    /// autumn, and no single trapezoid can say that. Rather than complicate
    /// every species' window to suit one weed, a species may name a second
    /// window and [`Species::bloom_at`] takes whichever is stronger.
    fn second_window(self) -> Option<Window> {
        match self {
            // The autumn half of gorse's year: buds from mid-February, full
            // flower from mid-March to mid-May, tailing away across the winter
            // into the spring window's own rising tail (see `window`).
            Species::Gorse => Some(Window::new(1.5, 2.5, 4.5, 7.5)),
            _ => None,
        }
    }

    /// How strongly this species is in bloom at calendar position `t` — a
    /// continuous month coordinate where `0.0` is 1 January, `0.5` is the
    /// middle of January and `12.0` wraps back to 1 January (see
    /// [`day_coord`]). `0` = dormant, `1` = full flower.
    pub fn bloom_at(self, t: f32) -> f32 {
        let first = self.window().at(t);
        match self.second_window() {
            Some(w) => first.max(w.at(t)),
            None => first,
        }
    }

    /// How strongly this species is in bloom in the middle of `month`.
    ///
    /// This is the *display* and *site-scoring* view of the calendar — the map
    /// symbol, the forage panel, the hive-placement search. The simulation
    /// itself runs on [`Species::bloom_at`], which moves every game-day instead
    /// of jumping at the first of the month.
    pub fn bloom(self, month: Month) -> f32 {
        self.bloom_at(month_coord(month))
    }

    /// The middle of this species' full flower, as a continuous month
    /// coordinate in `0..12`.
    pub fn peak(self) -> f32 {
        let w = self.window();
        ((w.full_from + w.full_to) / 2.0).rem_euclid(12.0)
    }
}

/// A species' bloom window: a trapezoid on the calendar.
///
/// Flowering is not symmetric about a peak. Leatherwood opens in January and
/// trails off through April; wattle comes on fast in July and hangs on into
/// November. A peak-and-half-width model — what this replaces — cannot say
/// either, so every window it described was the wrong shape, and the only way
/// to make a long tail was to make the whole window long.
///
/// Positions are continuous month coordinates: `0.0` = 1 January, `1.0` =
/// 1 February, `8.5` = mid-September. A window that runs over the end of the
/// year simply keeps counting (`11.0 .. 14.0` is December to February); the
/// whole window must be no more than twelve months long.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    /// First blossom.
    open: f32,
    /// Full flower from here...
    full_from: f32,
    /// ...to here.
    full_to: f32,
    /// Last blossom.
    close: f32,
}

impl Window {
    const fn new(open: f32, full_from: f32, full_to: f32, close: f32) -> Window {
        Window {
            open,
            full_from,
            full_to,
            close,
        }
    }

    /// Bloom strength at calendar position `t`, wrapping round the year.
    fn at(self, t: f32) -> f32 {
        // Measure everything from the window's opening, so the wrap is a
        // single modulo and the rest is a plain trapezoid.
        let since = (t - self.open).rem_euclid(12.0);
        let (full_from, full_to, close) = (
            self.full_from - self.open,
            self.full_to - self.open,
            self.close - self.open,
        );
        if since > close {
            0.0
        } else if since < full_from {
            // Dividing by a zero-width ramp would be a NaN; a window that
            // opens at full strength simply is at full strength.
            if full_from > 0.0 {
                since / full_from
            } else {
                1.0
            }
        } else if since <= full_to {
            1.0
        } else if close > full_to {
            (close - since) / (close - full_to)
        } else {
            1.0
        }
    }
}

/// The continuous month coordinate of the middle of `month` — what
/// [`Species::bloom`] reads the calendar at.
pub fn month_coord(month: Month) -> f32 {
    month as usize as f32 + 0.5
}

/// The continuous month coordinate of the middle of game-day `day`.
///
/// This is what the simulation reads the bloom calendar at, so a flow builds
/// and fades over days rather than switching on at the first of the month. With
/// four game-days to the month each day is a quarter of a month, and the half-
/// day offset puts a day at the middle of the ground it covers rather than at
/// its leading edge.
pub fn day_coord(day: u64) -> f32 {
    let doy = (day % DAYS_PER_YEAR) as f32 + 0.5;
    (YEAR_START_MONTH as f32 + doy / DAYS_PER_MONTH as f32).rem_euclid(12.0)
}

/// A game-day in the middle of `month` — the inverse of [`day_coord`], to
/// within the day. For callers that have a month in hand and need the
/// simulation's day-based calendar: tests, mostly.
pub fn month_day(month: Month) -> u64 {
    let since_new_year = (month as u64 + 12 - YEAR_START_MONTH) % 12;
    since_new_year * DAYS_PER_MONTH + DAYS_PER_MONTH / 2
}

/// The flowering plants of one vegetation class, before its region has had
/// its say.
///
/// **Vegetation is the primary key and region is the modifier, not the other
/// way round.** That inversion is the point of the whole layer. S7 wanted
/// leatherwood "only on Forest tiles in the West Coast region" and had to
/// settle for `region_of` plus terrain, because there was no vegetation data
/// to ask; the result was a hand-drawn lon/lat box. Leatherwood now keys off
/// [`VegClass::Rainforest`] and lands in the rainforest hexes the island
/// actually has — 11.1% of its land, concentrated in the west and south —
/// which is where it grows.
///
/// Eleven menus, not seventy-seven. Climate really does vary along the coast
/// at constant vegetation — a dry eucalypt woodland at Swansea and one at
/// Smithton grow different things — but that is a tilt on these weights (see
/// [`region_tilt`]), not a separate table. Seventy-seven hand-maintained
/// tables would drift against each other within a year.
///
/// The weights are shares of *tiles*, not of a tile: a menu at 0.28 clover
/// means roughly a quarter of the flowering tiles in that country are clover,
/// not that every tile is a quarter clover.
///
/// Every menu must carry at least one tree and one ground plant, because
/// [`pick_species_form`] silently falls back to the unrestricted pick when it
/// cannot satisfy the form it was asked for — which would put pasture under a
/// canopy. `every_vegetations_menu_grows_both_trees_and_ground_plants` holds
/// that line for all eighty-four combinations, after the tilt.
fn veg_flora(veg: VegClass) -> &'static [(Species, f32)] {
    use Species::*;
    match veg {
        // The island's workhorse forest: blue gum and white gum over bursaria
        // and wattle, open enough underneath for banksia and the weeds.
        VegClass::DryEucalypt => &[
            (BlueGum, 0.20),
            (WhiteGum, 0.16),
            (Bursaria, 0.14),
            (Wattle, 0.12),
            (BlackGum, 0.12),
            (Banksia, 0.10),
            (Wildflower, 0.08),
            (Flatweed, 0.04),
            (Gorse, 0.04),
        ],
        // Tall wet forest. Stringybark is the eucalypt here, the understorey
        // is wattle and tea-tree, and leatherwood appears in the gullies
        // without dominating the way it does in true rainforest.
        VegClass::WetEucalypt => &[
            (Stringybark, 0.22),
            (Wattle, 0.14),
            (WhiteGum, 0.14),
            (BlackGum, 0.12),
            (TeaTree, 0.12),
            (Wildflower, 0.10),
            (Leatherwood, 0.06),
            (Banksia, 0.06),
            (Blackberry, 0.04),
        ],
        // Leatherwood country, and the reason this layer exists. Tasmania's
        // one distinctive commercial honey is built on getting hives into
        // this, and until now the game drew it as a box around the west coast.
        VegClass::Rainforest => &[
            (Leatherwood, 0.42),
            (Stringybark, 0.14),
            (TeaTree, 0.14),
            (Wattle, 0.12),
            (Wildflower, 0.10),
            (BlackGum, 0.08),
        ],
        // Blackwood swamp forest and the coastal paperbark stands: no
        // eucalypt to speak of, and tea-tree and wattle instead.
        VegClass::NonEucalypt => &[
            (TeaTree, 0.26),
            (Wattle, 0.20),
            (Wildflower, 0.16),
            (Banksia, 0.14),
            (Blackberry, 0.10),
            (BlackGum, 0.08),
            (Gorse, 0.06),
        ],
        // Coastal heath and tea-tree scrub: the best of the native country per
        // hectare, and the gorse that has got into every bit of it.
        VegClass::Scrub => &[
            (TeaTree, 0.24),
            (Wildflower, 0.18),
            (Banksia, 0.18),
            (Wattle, 0.14),
            (Gorse, 0.12),
            (Bursaria, 0.08),
            (Blackberry, 0.06),
        ],
        // Buttongrass. The sedge itself is wind-pollinated and gives a colony
        // nothing, so what little flowers here is the scrubby edge and the
        // wet-heath herbs between the tussocks — which is why the menu is
        // short and why `World::forage_rule` lets so few of its tiles flower
        // at all.
        VegClass::Moorland => &[
            (Wildflower, 0.40),
            (TeaTree, 0.24),
            (Banksia, 0.18),
            (Wattle, 0.18),
        ],
        // The alpine tops: herbfield, cushion plant and bolster heath, with a
        // short brilliant summer and nothing at all for the rest of the year.
        VegClass::HighlandTreeless => &[
            (Wildflower, 0.46),
            (Flatweed, 0.20),
            (Wattle, 0.14),
            (Banksia, 0.10),
            (TeaTree, 0.10),
        ],
        // Midlands lowland grassland — *Themeda* and *Poa* with the forbs
        // between them, and clover wherever stock have been.
        VegClass::NativeGrassland => &[
            (Wildflower, 0.30),
            (Flatweed, 0.24),
            (WhiteClover, 0.18),
            (Wattle, 0.10),
            (Bursaria, 0.10),
            (Gorse, 0.08),
        ],
        // Saltmarsh, lagoon edge and freshwater wetland: narrow country, and
        // mostly whatever will stand wet feet.
        VegClass::Wetland => &[
            (TeaTree, 0.30),
            (Wildflower, 0.24),
            (BlackGum, 0.14),
            (Flatweed, 0.12),
            (Wattle, 0.10),
            (Blackberry, 0.10),
        ],
        // Everything TASVEG files as "other natural": rock, scree, coastal
        // sand and the lightly-vegetated ground that is none of the above.
        VegClass::OtherNatural => &[
            (Wildflower, 0.32),
            (Banksia, 0.18),
            (TeaTree, 0.16),
            (Wattle, 0.14),
            (Gorse, 0.10),
            (Flatweed, 0.10),
        ],
        // Pasture, cropping, plantation and town — a quarter of the island and
        // the best forage on it. Clover and blackberry carry it, with canola
        // and the shelterbelt gums behind. Apples, cherries, poppies and
        // lavender are deliberately *not* here: they come from the landmark
        // plots, which override this menu on the ground they cover, so that
        // the Huon is apples rather than apples being faintly everywhere.
        VegClass::Modified => &[
            (WhiteClover, 0.28),
            (Blackberry, 0.14),
            (Flatweed, 0.12),
            (Canola, 0.10),
            (Gorse, 0.08),
            (BlueGum, 0.08),
            (WhiteGum, 0.06),
            (Ivy, 0.06),
            (Wattle, 0.04),
            (Wildflower, 0.04),
        ],
        // The bake fills every land cell by nearest neighbour, so there are no
        // unmapped land hexes on the real island (measured: zero). This arm
        // exists because `VegClass` is a total function and a future bake or a
        // test map could produce one; native grassland is the least opinionated
        // thing to be.
        VegClass::Unmapped => veg_flora(VegClass::NativeGrassland),
    }
}

/// What grows in a town, which is not what the vegetation layer under the town
/// says.
///
/// `Terrain::Town` is painted over whatever open ground a built-up polygon
/// covers, and the tile keeps its underlying `VegClass`, so until now a town
/// hex drew its flora from [`veg_flora`] — pasture clover and shelterbelt
/// gums, on ground that is actually front gardens, street trees and back
/// lanes. Towns now get a menu of their own, led by the
/// [`Species::CottageGarden`] the owner asked for, with the plants that really
/// do colonise a town's edges behind it: ivy on the old walls, flatweed and
/// clover in the lawns, blackberry and gorse down the back lanes.
///
/// This is a menu change and nothing else. World-gen's second pass makes
/// exactly the same RNG draws whatever the menu hands back (see
/// `World::from_seed`), so which tiles flower, and in what order, is
/// untouched — which is the property a save is keyed on.
fn town_flora() -> &'static [(Species, f32)] {
    use Species::*;
    &[
        (CottageGarden, 0.55),
        (Ivy, 0.12),
        (Flatweed, 0.10),
        (WhiteClover, 0.10),
        (Blackberry, 0.07),
        (Gorse, 0.06),
    ]
}

/// [`town_flora`] tilted by region and renormalised, the way [`flora_menu`]
/// does it for the vegetation classes. Towns are not exempt from climate: the
/// ivy that smothers an old wall in Hobart is thin on the plateau.
pub fn town_menu(region: Region) -> &'static [(Species, f32)] {
    static MENUS: OnceLock<Vec<Vec<(Species, f32)>>> = OnceLock::new();
    let menus = MENUS.get_or_init(|| {
        ALL_REGIONS
            .iter()
            .map(|&r| {
                let tilted: Vec<(Species, f32)> = town_flora()
                    .iter()
                    .map(|&(s, w)| (s, w * region_tilt(r, s)))
                    .filter(|&(_, w)| w > 0.0)
                    .collect();
                let total: f32 = tilted.iter().map(|(_, w)| w).sum();
                tilted.into_iter().map(|(s, w)| (s, w / total)).collect()
            })
            .collect()
    });
    &menus[region as usize]
}

/// How a climate region bends its vegetation's menu: a multiplier per species,
/// 1.0 where the region has no opinion.
///
/// This is where the placement rules that are about *climate* rather than
/// about *vegetation* live. Blue gum is a lowland tree of the east and
/// south-east and does not grow in the west or on the plateau, so it is zeroed
/// there however eucalypt the forest is. Leatherwood is a western tree: it
/// keeps its rainforest weighting on the West Coast and in the South and is
/// zeroed on the dry east coast and in Bass Strait, where what little
/// rainforest the map shows is not leatherwood.
///
/// A zero here removes a species; every other value only moves shares, and the
/// result is renormalised. A region can therefore never *introduce* a plant
/// its vegetation does not grow, which is the property that keeps the eleven
/// base menus meaningful and stops this becoming the seventy-seven tables it
/// replaced.
fn region_tilt(region: Region, species: Species) -> f32 {
    use Species::*;
    match (region, species) {
        // Wet, cool and cloudy; no blue gum, no cropping, and the most
        // leatherwood on the island.
        (Region::WestCoast, BlueGum | Canola) => 0.0,
        (Region::WestCoast, Leatherwood) => 1.4,
        (Region::WestCoast, Stringybark) => 1.3,
        (Region::WestCoast, TeaTree) => 1.2,
        (Region::WestCoast, Bursaria) => 0.3,
        (Region::WestCoast, WhiteClover) => 0.6,
        (Region::WestCoast, Blackberry) => 0.7,
        // Cold uplands: a long bare winter, and the herbs do the work.
        (Region::Highlands, BlueGum) => 0.0,
        (Region::Highlands, Canola | Ivy) => 0.3,
        (Region::Highlands, Bursaria) => 0.4,
        (Region::Highlands, Leatherwood) => 0.8,
        (Region::Highlands, Wildflower) => 1.3,
        (Region::Highlands, Flatweed) => 1.2,
        // The farmed interior, dry and sunny.
        (Region::Midlands, Canola) => 1.3,
        (Region::Midlands, WhiteClover | Blackberry | Bursaria) => 1.2,
        (Region::Midlands, Stringybark) => 0.6,
        (Region::Midlands, Leatherwood) => 0.2,
        // Warm, dry and poor-soiled: bursaria and banksia country.
        (Region::EastCoast, Leatherwood) => 0.0,
        (Region::EastCoast, Bursaria) => 1.6,
        (Region::EastCoast, Banksia | BlueGum) => 1.3,
        (Region::EastCoast, TeaTree) => 0.8,
        (Region::EastCoast, Canola) => 0.5,
        (Region::EastCoast, Stringybark) => 0.4,
        // The Derwent, Huon and Bruny: blue-gum country with old gardens
        // behind it.
        (Region::South, BlueGum | Ivy) => 1.4,
        (Region::South, Blackberry) => 1.1,
        (Region::South, Canola) => 0.6,
        (Region::South, Leatherwood) => 0.5,
        // Maritime islands: clover pasture and coastal heath.
        (Region::BassStrait, Leatherwood) => 0.0,
        (Region::BassStrait, Banksia) => 1.4,
        (Region::BassStrait, WhiteClover) => 1.3,
        (Region::BassStrait, TeaTree) => 1.2,
        (Region::BassStrait, BlueGum) => 1.1,
        (Region::BassStrait, Bursaria) => 0.6,
        (Region::BassStrait, Stringybark) => 0.3,
        // Red-soil dairy country, with blackberry in every hedgerow.
        (Region::NorthWest, Canola) => 1.4,
        (Region::NorthWest, WhiteClover | Blackberry) => 1.3,
        (Region::NorthWest, Ivy) => 1.2,
        (Region::NorthWest, Leatherwood) => 0.6,
        (Region::NorthWest, Bursaria) => 0.5,
        _ => 1.0,
    }
}

/// Every [`Region`] in discriminant order, so a menu can be looked up by
/// `region as usize` without `Region` having to grow a table of its own.
const ALL_REGIONS: [Region; 7] = [
    Region::WestCoast,
    Region::Highlands,
    Region::Midlands,
    Region::EastCoast,
    Region::South,
    Region::BassStrait,
    Region::NorthWest,
];

/// How many `VegClass` discriminants there are, counting `Unmapped` at zero.
/// `VegClass::ALL` deliberately omits `Unmapped`, so this is its length plus
/// one and the cache is indexed by the discriminant rather than by position.
const VEG_SLOTS: usize = VegClass::ALL.len() + 1;

/// The flowering plants of one tile, from its vegetation and its region.
///
/// This replaces `region_flora(Region)`. Both arguments matter and they are
/// not symmetric: vegetation decides *what can grow*, region decides *how much
/// of each* and may veto it entirely (see [`veg_flora`] and [`region_tilt`]).
/// Landmark plots still override both, unchanged.
///
/// The combinations are built once, on first use, and handed out as `&'static`
/// slices. Pass 2 asks for a menu on every flowering tile — 817,026 of them on
/// seed 3 — so building a freshly-weighted list per tile would have put an
/// allocation and a renormalisation inside world-gen's hot loop for no reason;
/// there are only ever `VegClass::ALL.len() + 1` × 7 distinct answers.
pub fn flora_menu(veg: VegClass, region: Region) -> &'static [(Species, f32)] {
    static MENUS: OnceLock<Vec<Vec<(Species, f32)>>> = OnceLock::new();
    let menus = MENUS.get_or_init(|| {
        let mut out = vec![Vec::new(); VEG_SLOTS * ALL_REGIONS.len()];
        for v in VegClass::ALL.iter().copied().chain([VegClass::Unmapped]) {
            for r in ALL_REGIONS {
                let tilted: Vec<(Species, f32)> = veg_flora(v)
                    .iter()
                    .map(|&(s, w)| (s, w * region_tilt(r, s)))
                    .filter(|&(_, w)| w > 0.0)
                    .collect();
                // Renormalised so the weights still read as shares of that
                // country's flowering tiles after the tilt, which is what
                // `pick_species` and the tests below both assume.
                let total: f32 = tilted.iter().map(|(_, w)| w).sum();
                out[v as usize * ALL_REGIONS.len() + r as usize] =
                    tilted.into_iter().map(|(s, w)| (s, w / total)).collect();
            }
        }
        out
    });
    &menus[veg as usize * ALL_REGIONS.len() + region as usize]
}

/// What share of a landmark locality's ground is *worked* ground — planted
/// thickly and reliably, rather than left to whatever the terrain would grow.
///
/// **Do not change this.** It decides which tiles inside a locality get a
/// flower patch at all, so it decides the contents of `World::flora_sites`,
/// which saves restore forage levels against positionally. Moving it would
/// silently corrupt every existing save. The knob for how *monocultural* a
/// district is — which is the one that matters for play — is
/// [`CROP_SHARE`], and that only chooses species.
pub const LANDMARK_PURITY: f32 = 0.7;

/// What share of a landmark locality's worked ground is actually under its
/// signature crop: the share of planted tiles in a [`Planting::Scattered`]
/// locality, or of blocks in a [`Planting::Orchards`] one. The rest grows the
/// regional mix, so a district has hedgerow, pasture and scrub threaded
/// through it.
///
/// A pure monoculture looks spectacular for the three weeks it is in flower
/// and is a dead zone for the other forty-nine, which is punishing when the
/// player's first apiary sits in the middle of one — as it does, in the
/// Spreyton apples. Just over half keeps the district reading as apple country
/// while leaving enough else in it to keep a hive fed in February.
///
/// Unlike [`LANDMARK_PURITY`] this is safe to tune: it only decides *which*
/// species a planted tile grows, never whether the tile is planted.
pub const CROP_SHARE: f32 = 0.55;

/// Whether a tile inside a landmark footprint is densely planted, as
/// [`LANDMARK_PURITY`] of them are (see [`Plot::dense`]). Driven by the tile's
/// stable flora seed rather than the world-gen RNG stream, so world-gen and
/// every later seasonal reseat agree on which tiles are which.
fn densely_planted(tile_seed: u64) -> bool {
    let mut z = tile_seed ^ 0x517C_C1B7_2722_0A95;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 11) as f64 / (1u64 << 53) as f64) < LANDMARK_PURITY as f64
}

/// How a landmark lays its crops out across its footprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Planting {
    /// Tile by tile: planted tiles grow the crop or the regional mix in the
    /// proportion [`CROP_SHARE`] sets, so from a distance the locality reads
    /// as one broad wash of colour with other things threaded through it.
    Scattered,
    /// In whole blocks about [`ORCHARD_BLOCK`] across, grouped into holdings
    /// about [`ORCHARD_HOLDING`] across. Each block grows its holding's crop or
    /// is left as a break of regional pasture and hedgerow, so the district
    /// reads as a patchwork of orchards rather than an even mix of trees.
    Orchards,
}

/// A named locality with signature crops (design §11.3).
pub struct Landmark {
    pub name: &'static str,
    pub lon: f32,
    pub lat: f32,
    /// Footprint radius in reference-grid tiles (see [`LANDMARKS`]).
    pub radius: i32,
    /// What grows there, weighted like a region menu.
    pub crops: &'static [(Species, f32)],
    pub planting: Planting,
}

/// The signature-crop localities (design §11.3). World-gen plants each one's
/// crops across its footprint — so Spreyton really is apple country and
/// Bridestowe a sea of lavender — and the seasonal reseat keeps them there.
///
/// Radii are in reference-grid tiles of about 340 m, scaled by [`TAS_SCALE`]
/// onto the world grid: 48 makes a district roughly 33 km across north–south,
/// 32 about 22 km and 24 about 16 km. The footprint is a circle in (col, row)
/// offset space, so on the ground it is some 13% narrower east–west.
/// Footprints must not overlap: the first listed would win every shared tile,
/// and the other would never be seen there.
pub const LANDMARKS: &[Landmark] = &[
    Landmark {
        name: "Spreyton",
        lon: 146.32,
        lat: -41.25,
        radius: 48,
        crops: &[(Species::AppleBlossom, 1.0)],
        planting: Planting::Orchards,
    },
    Landmark {
        name: "Huon Valley",
        lon: 147.05,
        lat: -43.03,
        radius: 48,
        crops: &[(Species::AppleBlossom, 0.6), (Species::CherryBlossom, 0.4)],
        planting: Planting::Orchards,
    },
    Landmark {
        name: "Table Cape",
        lon: 145.72,
        lat: -40.94,
        radius: 24,
        crops: &[(Species::Tulip, 1.0)],
        planting: Planting::Scattered,
    },
    Landmark {
        name: "Bridestowe / Nabowla",
        lon: 147.42,
        lat: -41.19,
        radius: 32,
        crops: &[(Species::Lavender, 1.0)],
        planting: Planting::Scattered,
    },
    Landmark {
        name: "Midlands poppy country",
        lon: 147.05,
        lat: -42.03,
        radius: 48,
        crops: &[(Species::Poppy, 1.0)],
        planting: Planting::Scattered,
    },
    Landmark {
        name: "Bruny Island",
        lon: 147.31,
        lat: -43.38,
        radius: 48,
        crops: &[(Species::BlueGum, 1.0)],
        planting: Planting::Scattered,
    },
];

/// Typical spacing of [`Planting::Orchards`] blocks, in world units (one hex,
/// about 170 m). A block averages about this squared in area: at 6, some 40
/// hexes or 100 ha.
pub const ORCHARD_BLOCK: f32 = 6.0;

/// Typical spacing of the holdings that [`Planting::Orchards`] blocks group
/// into, in world units: a dozen or so blocks apiece. Every block in a holding
/// grows the same crop, so in a mixed district like the Huon the cherries have
/// their own corners of the valley rather than alternating with the apples
/// block by block.
pub const ORCHARD_HOLDING: f32 = 20.0;

/// A [`Landmark`] placed on the world grid.
#[derive(Clone, Copy)]
pub struct LandmarkSite {
    pub landmark: &'static Landmark,
    /// The tile at the locality's centre.
    pub centre: (i32, i32),
    /// Footprint radius in world tiles.
    pub radius: i32,
}

impl LandmarkSite {
    fn covers(&self, (x, y): (i32, i32)) -> bool {
        let (dx, dy) = (x - self.centre.0, y - self.centre.1);
        dx * dx + dy * dy <= self.radius * self.radius
    }
}

/// Every [`LANDMARKS`] locality, placed on the Tasmania grid. Radii are scaled
/// up from reference tiles so each keeps its real-world footprint however finely
/// the grid divides the island.
pub fn landmark_sites() -> Vec<LandmarkSite> {
    LANDMARKS
        .iter()
        .map(|landmark| LandmarkSite {
            landmark,
            centre: tile_of_lonlat(landmark.lon, landmark.lat),
            radius: landmark.radius * TAS_SCALE,
        })
        .collect()
}

/// What a landmark has planted on one tile (see [`landmark_plot`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plot {
    /// The crop grown here, or `None` where the ground is left to the regional
    /// mix: a hedgerow tile, or a break between orchard blocks.
    pub crop: Option<Species>,
    /// Densely planted: it blooms thickly and reliably, even on plain grass,
    /// so the locality reads clearly. Otherwise it blooms only where the ground
    /// would anyway.
    pub dense: bool,
}

/// What the landmark covering `tile` plants there, or `None` outside every
/// footprint. `tile_seed` is the tile's stable flora seed. A pure function of
/// the tile and the world `seed`, so world-gen and every later seasonal reseat
/// agree.
pub fn landmark_plot(
    sites: &[LandmarkSite],
    seed: u32,
    tile: (i32, i32),
    tile_seed: u64,
) -> Option<Plot> {
    let landmark = sites.iter().find(|s| s.covers(tile))?.landmark;
    let dense = densely_planted(tile_seed);
    let crop = match landmark.planting {
        Planting::Scattered => dense
            .then(|| {
                let mut state = tile_seed ^ 0x2545_F491_4F6C_DD1D;
                // Only part of the worked ground is under the crop; the rest
                // is the regional mix. See `CROP_SHARE`.
                (frac(&mut state) < CROP_SHARE)
                    .then(|| pick_species(landmark.crops, frac(&mut state)))
            })
            .flatten(),
        Planting::Orchards => orchard_crop(landmark.crops, seed, tile),
    };
    Some(Plot { crop, dense })
}

/// The crop of the orchard block that tile `(x, y)` falls in, or `None` if the
/// block is a break. Blocks are the cells of a jittered-lattice Voronoi
/// partition of world space, so they come out as irregular polygons like field
/// boundaries rather than a grid, and [`CROP_SHARE`] of them carry a crop:
/// whatever their holding, a coarser partition of the same kind, has planted.
fn orchard_crop(crops: &[(Species, f32)], seed: u32, (x, y): (i32, i32)) -> Option<Species> {
    let p = hex::center(x, y);
    let (mut block, at) = voronoi_cell(seed, 0, p.x / ORCHARD_BLOCK, p.y / ORCHARD_BLOCK);
    if frac(&mut block) >= CROP_SHARE {
        return None;
    }
    // A block belongs to the holding its seed point falls in, so no block is
    // ever split between two crops.
    let scale = ORCHARD_BLOCK / ORCHARD_HOLDING;
    let (mut holding, _) = voronoi_cell(seed, 1, at.0 * scale, at.1 * scale);
    Some(pick_species(crops, frac(&mut holding)))
}

/// The cell of a jittered-lattice Voronoi partition that point `(u, v)`, in
/// lattice units, falls in: the cell's PRNG state, ready to draw its traits
/// from, and its seed point. `layer` keeps independent partitions apart.
fn voronoi_cell(seed: u32, layer: u64, u: f32, v: f32) -> (u64, (f32, f32)) {
    let (gx, gy) = (u.floor() as i32, v.floor() as i32);
    let mut nearest = (f32::MAX, 0, (0.0, 0.0));
    for cy in gy - 1..=gy + 1 {
        for cx in gx - 1..=gx + 1 {
            let mut state = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ layer.wrapping_mul(0x5851_F42D_4C95_7F2D)
                ^ (cx as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
                ^ (cy as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
            // Seed points keep clear of their cell's edges, which evens out
            // the cell sizes.
            let sx = cx as f32 + 0.1 + 0.8 * frac(&mut state);
            let sy = cy as f32 + 0.1 + 0.8 * frac(&mut state);
            let d = (sx - u).powi(2) + (sy - v).powi(2);
            if d < nearest.0 {
                nearest = (d, state, (sx, sy));
            }
        }
    }
    (nearest.1, nearest.2)
}

/// The default species mix for the procedural (non-Tasmania) island, which has
/// no climate regions.
pub fn procedural_flora() -> &'static [(Species, f32)] {
    use Species::*;
    &[
        (Wildflower, 0.4),
        (WhiteClover, 0.25),
        (Blackberry, 0.15),
        (Wattle, 0.12),
        (BlueGum, 0.08),
    ]
}

/// Pick a species from a weighted list given a roll in 0..1.
pub fn pick_species(menu: &[(Species, f32)], roll: f32) -> Species {
    let total: f32 = menu.iter().map(|(_, w)| w).sum();
    let mut acc = 0.0;
    let target = roll * total;
    for &(sp, w) in menu {
        acc += w;
        if target < acc {
            return sp;
        }
    }
    menu.last().map(|(s, _)| *s).unwrap_or(Species::Wildflower)
}

/// Pick a species from `menu` restricted to trees (`want_tree = true`) or to
/// ground plants (`false`). Forest tiles grow trees (wattle, leatherwood, blue
/// gum); meadow/grass tiles grow low flowers (clover, blackberry, wildflower),
/// so a tree species never turns up sitting in open pasture. Falls back to the
/// unrestricted pick if the region menu has none of the requested form.
pub fn pick_species_form(menu: &[(Species, f32)], roll: f32, want_tree: bool) -> Species {
    let filtered: Vec<(Species, f32)> = menu
        .iter()
        .copied()
        .filter(|(s, _)| matches!(s.form(), GrowthForm::Tree) == want_tree)
        .collect();
    if filtered.is_empty() {
        return pick_species(menu, roll);
    }
    pick_species(&filtered, roll)
}

/// What share of flowering tiles carry a second, later-blooming plant
/// alongside their main one (see [`TilePlants`]).
///
/// Most ground really is one thing: a paddock is clover, a stand is blue gum.
/// But a hedgerow has blackberry under the gums and a roadside has three weeds
/// in it, and a tile that carries two plants with different seasons stays
/// useful for longer. Keeping this a minority means the region's menu weights
/// still show through as the shares you actually see on the map.
pub const SECONDARY_SHARE: f32 = 0.3;

/// How far apart, in months, two plants' peaks must be before they count as
/// different seasons and are worth growing on the same tile.
///
/// A tile with clover and wildflower on it is just a tile of summer: the
/// second plant adds nothing the first did not already give. A tile with blue
/// gum and white gum on it covers spring *and* autumn.
const SECONDARY_SEPARATION: f32 = 1.5;

/// Cheap deterministic PRNG (SplitMix64). The seasonal flora pass revisits
/// hundreds of thousands of flowering tiles every time the calendar month rolls
/// over — far too many to spin up a full ChaCha [`rand::rngs::StdRng`] per tile
/// — so its per-tile draws use this instead.
pub(crate) fn splitmix(state: &mut u64) -> u32 {
    *state = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    ((z ^ (z >> 31)) >> 32) as u32
}

/// A deterministic pseudo-random `f32` in `[0, 1)` drawn from `state`.
pub(crate) fn frac(state: &mut u64) -> f32 {
    (splitmix(state) >> 8) as f32 / (1u32 << 24) as f32
}

/// The plants growing on one flowering tile: a mosaic rather than a single
/// species.
///
/// Every tile draws its own plants from its region's menu, so a Midlands
/// paddock might be clover where the next one over is canola and the one past
/// that blackberry — the menu weight is the share of tiles, not a list of
/// things that all grow everywhere. Most tiles carry one plant;
/// [`SECONDARY_SHARE`] of them carry a second with a different season, which is
/// what gives hedgerows and roadsides their long bloom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TilePlants {
    /// The plant that makes up the bulk of the tile.
    pub primary: Species,
    /// A second plant with a different bloom season, on the minority of tiles
    /// that have one.
    pub secondary: Option<Species>,
}

impl TilePlants {
    /// Which of the tile's plants is showing at calendar position `t` — the
    /// one most in bloom. Ties go to the primary, so a tile out of season shows
    /// its main plant standing bare rather than flickering between the two.
    pub fn presented(self, t: f32) -> Species {
        match self.secondary {
            Some(s) if s.bloom_at(t) > self.primary.bloom_at(t) => s,
            _ => self.primary,
        }
    }
}

/// The species from `menu` matching the tile's growth form — trees when
/// `want_tree`, ground plants otherwise — falling back to the whole menu if the
/// region grows none of that form.
fn form_pool(menu: &[(Species, f32)], want_tree: bool) -> Vec<(Species, f32)> {
    let pool: Vec<(Species, f32)> = menu
        .iter()
        .copied()
        .filter(|(s, _)| matches!(s.form(), GrowthForm::Tree) == want_tree)
        .collect();
    if pool.is_empty() { menu.to_vec() } else { pool }
}

/// The plants growing on one flowering tile, drawn from `menu` by weight and
/// restricted to the tile's growth form. `seed` is the tile's stable flora
/// seed, so a tile grows the same plants for the life of the world. Returns
/// `None` only if `menu` is empty.
pub fn tile_plants(menu: &[(Species, f32)], seed: u64, want_tree: bool) -> Option<TilePlants> {
    let pool = form_pool(menu, want_tree);
    if pool.is_empty() {
        return None;
    }
    let mut state = seed;
    // One weighted draw, so what the map shows really is the menu's weights.
    let primary = pick_species(&pool, frac(&mut state));

    // A minority of tiles take a second plant, and only one in a different
    // season — see `SECONDARY_SEPARATION`.
    let secondary = (frac(&mut state) < SECONDARY_SHARE)
        .then(|| {
            let apart: Vec<(Species, f32)> = pool
                .iter()
                .copied()
                .filter(|&(s, _)| s != primary && season_gap(s, primary) > SECONDARY_SEPARATION)
                .collect();
            (!apart.is_empty()).then(|| pick_species(&apart, frac(&mut state)))
        })
        .flatten();
    Some(TilePlants { primary, secondary })
}

/// How many months apart two species' bloom peaks are, the short way round the
/// calendar.
fn season_gap(a: Species, b: Species) -> f32 {
    let raw = (a.peak() - b.peak()).abs();
    raw.min(12.0 - raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every climate region, for the tests that must hold island-wide.
    const REGIONS: [Region; 7] = [
        Region::WestCoast,
        Region::Highlands,
        Region::Midlands,
        Region::EastCoast,
        Region::South,
        Region::BassStrait,
        Region::NorthWest,
    ];

    #[test]
    fn bloom_windows_peak_in_their_season() {
        // Wattle floods pollen in late winter, nothing at midsummer.
        assert!(Species::Wattle.bloom(Month::August) > 0.8);
        assert_eq!(Species::Wattle.bloom(Month::January), 0.0);
        // Leatherwood is a summer-into-autumn flow: the harvest runs Jan–Mar.
        assert!(Species::Leatherwood.bloom(Month::February) > 0.5);
        assert!(Species::Leatherwood.bloom(Month::March) > 0.5);
        assert_eq!(Species::Leatherwood.bloom(Month::July), 0.0);
        // Apple blossom is Sep–Oct, and genuinely over by November.
        //
        // This test used to assert apple was still in flower in November and
        // already in flower in August, because the old window ran Aug–Nov.
        // Tasmanian apples flower in September and October; an orchard in
        // blossom in August is a crop failure, not a calendar.
        assert!(Species::AppleBlossom.bloom(Month::September) > 0.6);
        assert!(Species::AppleBlossom.bloom(Month::October) > 0.5);
        assert_eq!(Species::AppleBlossom.bloom(Month::August), 0.0);
        assert_eq!(Species::AppleBlossom.bloom(Month::November), 0.0);
        assert_eq!(Species::AppleBlossom.bloom(Month::March), 0.0);
        // Cherry opens ahead of apple and is over sooner. The old test said
        // this with August and November, which under the corrected windows are
        // both months in which neither tree flowers at all — it would have
        // compared zero with zero. September and October say the same thing
        // about months the trees are actually in.
        assert!(
            Species::CherryBlossom.bloom(Month::September)
                > Species::AppleBlossom.bloom(Month::September)
        );
        assert!(
            Species::CherryBlossom.bloom(Month::October)
                < Species::AppleBlossom.bloom(Month::October)
        );
        assert_eq!(Species::CherryBlossom.bloom(Month::November), 0.0);
        // Blue gum is a spring and early-summer flow, not a winter one. The
        // old window peaked it in *July*, which is what made the model's
        // forage year run three months early.
        assert!(Species::BlueGum.bloom(Month::October) > 0.5);
        assert!(Species::BlueGum.bloom(Month::November) > 0.5);
        assert_eq!(Species::BlueGum.bloom(Month::July), 0.0);
        // White gum carries the autumn, black gum and gorse the winter.
        assert!(Species::WhiteGum.bloom(Month::March) > 0.5);
        assert!(Species::WhiteGum.bloom(Month::April) > 0.5);
        assert!(Species::BlackGum.bloom(Month::July) > 0.5);
        assert!(Species::Gorse.bloom(Month::July) > 0.5);
        assert!(Species::Banksia.bloom(Month::April) > 0.5);
    }

    /// Gorse flowers twice, and the trough between does not close.
    ///
    /// The Tasmanian weed index has the buds developing in February and March
    /// "although flowering tends to occur in spring and autumn", and Weeds
    /// Australia has flower "at almost all times of the year but usually ...
    /// two distinct periods — spring and autumn". The window used to be a
    /// single block peaking through the winter, taken from the European native
    /// range; the naturalised population here does not do that.
    #[test]
    fn gorse_flowers_in_both_spring_and_autumn() {
        let at = |m| Species::Gorse.bloom(m);
        // Two peaks, both genuinely full.
        assert!(at(Month::April) > 0.9, "autumn peak: {}", at(Month::April));
        assert!(
            at(Month::October) > 0.9,
            "spring peak: {}",
            at(Month::October)
        );
        // A real trough between them — otherwise this is just one long window
        // wearing a disguise.
        let trough = at(Month::July);
        assert!(
            trough < 0.8,
            "the winter trough between the two flowerings is {trough:.2}, \
             which is not a trough"
        );
        // ...that nonetheless never closes. Gorse is what carries a Tasmanian
        // colony's pollen through the cold.
        assert!(
            trough > 0.5,
            "gorse has all but stopped in midwinter ({trough:.2}), which is \
             the one thing a Tasmanian beekeeper relies on it not to do"
        );
        // And it is not simply open all year: midsummer is bare.
        assert_eq!(at(Month::January), 0.0);
    }

    #[test]
    fn something_is_in_flower_every_month_of_the_year() {
        // The island as a whole is never completely bare: there is always
        // *something* out, even if a given district has nothing.
        for m in 0..12 {
            let month = Month::from_index(m);
            let best = Species::ALL
                .iter()
                .map(|s| s.bloom(month))
                .fold(0.0f32, f32::max);
            assert!(
                best > 0.5,
                "{} has nothing in real flower (best {best:.2})",
                month.name()
            );
        }
    }

    #[test]
    fn bloom_moves_day_by_day_not_month_by_month() {
        // The old model read the calendar a month at a time: a species took at
        // most twelve values in a year and was flat inside each of them, so a
        // flow arrived all at once on the first and vanished on the last. The
        // calendar now moves every game-day.
        let year: Vec<f32> = (0..DAYS_PER_YEAR)
            .map(|d| Species::WhiteGum.bloom_at(day_coord(d)))
            .collect();
        let mut distinct = year.clone();
        distinct.sort_by(|a, b| a.partial_cmp(b).unwrap());
        distinct.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        assert!(
            distinct.len() > 12,
            "only {} distinct values in a year — still monthly",
            distinct.len()
        );
        // And specifically: the level moves *within* a month, which under the
        // old model it never did.
        let moved_inside_a_month = year
            .chunks(DAYS_PER_MONTH as usize)
            .any(|days| days.iter().any(|v| (v - days[0]).abs() > 1e-6));
        assert!(moved_inside_a_month, "still flat inside each month");
    }

    #[test]
    fn a_window_that_wraps_the_new_year_is_continuous() {
        // Lavender runs December into January, i.e. across the 12 -> 0 seam.
        // Walk the whole year and check the curve never jumps.
        let mut prev = Species::Lavender.bloom_at(0.0);
        let mut t = 0.0;
        while t < 12.0 {
            t += 0.05;
            let now = Species::Lavender.bloom_at(t % 12.0);
            assert!(
                (now - prev).abs() < 0.2,
                "discontinuity at t={t:.2}: {prev:.3} -> {now:.3}"
            );
            prev = now;
        }
    }

    #[test]
    fn poppy_and_wattle_are_pollen_only() {
        assert_eq!(
            Species::Poppy.yield_shares().0,
            0.0,
            "poppy gives no nectar"
        );
        assert!(
            Species::Wattle.yield_shares().0 < 0.1,
            "wattle nectar is negligible"
        );
        assert!(
            Species::Poppy.yield_shares().1 > 0.5,
            "poppy is rich in pollen"
        );
    }

    /// A cottage garden is long and low where a monocrop is short and tall.
    ///
    /// This is the whole point of the species: the owner asked for forage
    /// "available through a wider part of the year ... but with a lower peak
    /// than a monocrop". The monocrop ceiling is canola, the heaviest
    /// `yield_shares` pair in the table. Both halves are asserted, because
    /// either on its own is the wrong change — widening a window without
    /// dropping the ceiling raises a plant's total yield instead of trading
    /// mass for span, which is the opposite of what was asked for.
    #[test]
    fn a_garden_flowers_longer_and_lower_than_a_monocrop() {
        let (g, c) = (Species::CottageGarden, Species::Canola);
        let (gn, gp) = g.yield_shares();
        let (cn, cp) = c.yield_shares();
        // How many days of the year each is in flower at all, and how many at
        // half strength or better. Walked day by day rather than month by
        // month, because that is how the simulation reads the calendar.
        let days = |sp: Species, bar: f32| {
            (0..DAYS_PER_YEAR)
                .filter(|&d| sp.bloom_at(day_coord(d)) >= bar)
                .count()
        };
        // The year's whole nectar offering: the bloom curve under the
        // species' own ceiling, which is what a patch actually hands a colony.
        let year = |sp: Species| {
            let (n, _) = sp.yield_shares();
            (0..DAYS_PER_YEAR)
                .map(|d| sp.bloom_at(day_coord(d)) * n)
                .sum::<f32>()
                / DAYS_PER_YEAR as f32
        };
        println!(
            "garden: shares ({gn}, {gp}), {} of {DAYS_PER_YEAR} days open, {} at \
             half or better, year-mean nectar {:.4}",
            days(g, 0.01),
            days(g, 0.5),
            year(g),
        );
        println!(
            "canola: shares ({cn}, {cp}), {} of {DAYS_PER_YEAR} days open, {} at \
             half or better, year-mean nectar {:.4}",
            days(c, 0.01),
            days(c, 0.5),
            year(c),
        );
        assert!(
            gn <= cn * 0.6 && gp <= cp * 0.7,
            "a garden's peak ({gn}, {gp}) is not clearly below a monocrop's ({cn}, {cp})"
        );
        assert!(
            days(g, 0.01) >= days(c, 0.01) * 3,
            "a garden is open {} days against a monocrop's {}, which is not a \
             wider part of the year",
            days(g, 0.01),
            days(c, 0.01),
        );
        // And it is the longest window in the table, which is what "a garden
        // has something out most of the season" has to mean if it means
        // anything measurable.
        let longest = Species::ALL
            .iter()
            .copied()
            .max_by_key(|&sp| days(sp, 0.01))
            .unwrap();
        assert_eq!(longest, g, "{longest:?} is open longer than a garden is");
        // Every month of the year has *something* in the garden except the
        // depth of winter, which is the shoulder-season income a town yard is
        // supposed to offer and nowhere else does.
        for m in [Month::September, Month::December, Month::March, Month::May] {
            assert!(
                g.bloom(m) > 0.2,
                "a garden is all but shut in {} ({:.2})",
                m.name(),
                g.bloom(m),
            );
        }
        assert!(
            g.bloom(Month::July) < 0.05,
            "a garden should be bare in midwinter, not open all year"
        );
        // The trade has to cost something, or it is not a trade. A garden is
        // open nearly four times as long as canola, so if its ceiling were
        // not pulled down it would simply be the best plant in the game. It
        // is not: measured over the whole year it lands third, under white
        // gum (0.3375) and white clover (0.3167), with canola ninth from last
        // at 0.1386 because canola's great weight is spent in ten days.
        for rich in [Species::WhiteGum, Species::WhiteClover] {
            assert!(
                year(g) < year(rich),
                "a garden yields {:.4} over a year, more than {} at {:.4}, \
                 which makes variety a free win rather than a trade",
                year(g),
                rich.name(),
                year(rich),
            );
        }
    }

    /// Towns grow gardens, and the town menu is a menu like any other.
    #[test]
    fn a_town_grows_a_garden_in_every_region() {
        for r in REGIONS {
            let menu = town_menu(r);
            assert!(!menu.is_empty(), "{r:?} towns grow nothing");
            let total: f32 = menu.iter().map(|(_, w)| w).sum();
            assert!((total - 1.0).abs() < 1e-3, "{r:?} towns sum to {total}");
            let (lead, w) = menu
                .iter()
                .copied()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert_eq!(
                lead,
                Species::CottageGarden,
                "{r:?} towns are led by {lead:?} at {w:.2}, not by gardens"
            );
            assert!(w > 0.4, "{r:?} towns are only {w:.2} garden");
            // A town hex is open ground — `Terrain::Town` is only ever
            // painted over grass, meadow or hill — so a menu of trees would
            // leave `pick_species_form` with nothing to choose and send it
            // down its fallback. Every entry has to be a ground plant.
            for &(sp, _) in menu {
                assert_ne!(
                    sp.form(),
                    GrowthForm::Tree,
                    "{sp:?} is a tree, and a town hex is never a wooded tile"
                );
            }
        }
        // And no other vegetation class grows one: a garden is a town plant,
        // not a plant that has got loose across the island.
        for veg in VegClass::ALL.iter().copied().chain([VegClass::Unmapped]) {
            for r in REGIONS {
                assert!(
                    !flora_menu(veg, r)
                        .iter()
                        .any(|&(s, _)| s == Species::CottageGarden),
                    "{veg:?} in {r:?} grows a cottage garden"
                );
            }
        }
    }

    #[test]
    fn growth_form_matches_the_plant() {
        assert_eq!(Species::AppleBlossom.form(), GrowthForm::Tree);
        assert_eq!(Species::Leatherwood.form(), GrowthForm::Tree);
        assert_eq!(Species::Blackberry.form(), GrowthForm::Bush);
        assert_eq!(Species::Lavender.form(), GrowthForm::Rows);
        assert_eq!(Species::Poppy.form(), GrowthForm::Rows);
        assert_eq!(Species::WhiteClover.form(), GrowthForm::Meadow);
        // Tree species carry a canopy tint; ground plants don't.
        assert!(Species::Wattle.canopy_tint().is_some());
        assert!(Species::WhiteClover.canopy_tint().is_none());
    }

    #[test]
    fn every_vegetation_and_region_has_a_menu() {
        // `flora_menu` renormalises by the summed weight, so a combination
        // whose every species a region zeroed would divide by zero and hand
        // back NaN weights rather than failing loudly. Sweep all of them.
        for veg in VegClass::ALL.iter().copied().chain([VegClass::Unmapped]) {
            for r in REGIONS {
                let menu = flora_menu(veg, r);
                assert!(!menu.is_empty(), "{veg:?} in {r:?} grows nothing");
                let total: f32 = menu.iter().map(|(_, w)| w).sum();
                assert!(
                    (total - 1.0).abs() < 1e-3,
                    "{veg:?} in {r:?} sums to {total}"
                );
            }
        }
        assert!(!procedural_flora().is_empty());
    }

    #[test]
    fn a_tile_shows_whichever_of_its_plants_is_in_flower() {
        use Species::*;
        // A tile carrying two trees with well-separated windows shows each in
        // its own season: wattle floods in late winter, leatherwood in high
        // summer. (The old `seasonal_species` this replaces drew up to three
        // plants per tile and showed the best; the mosaic draws one, or two
        // with different seasons, so the region's menu weights show through as
        // the shares you see on the map.)
        let plants = TilePlants {
            primary: Wattle,
            secondary: Some(Leatherwood),
        };
        assert_eq!(plants.presented(month_coord(Month::August)), Wattle);
        assert_eq!(plants.presented(month_coord(Month::February)), Leatherwood);
        // Out of season it stands as its primary rather than flickering.
        assert_eq!(plants.presented(month_coord(Month::June)), Wattle);
    }

    #[test]
    fn tile_plants_are_stable_and_respect_growth_form() {
        use Species::*;
        let menu = [(Wattle, 0.8f32), (WhiteClover, 0.2f32)];
        // A ground tile never grows a tree while the menu holds a ground
        // plant, and a wooded tile never grows pasture.
        for seed in 0..200u64 {
            let ground = tile_plants(&menu, seed, false).unwrap();
            assert_eq!(ground.primary.form(), GrowthForm::Meadow);
            assert!(
                ground
                    .secondary
                    .is_none_or(|s| s.form() != GrowthForm::Tree)
            );
            let tree = tile_plants(&menu, seed, true).unwrap();
            assert_eq!(tree.primary, Wattle);
        }
        // Deterministic: the same tile answers the same way every time.
        assert_eq!(
            tile_plants(&menu, 0x1234_5678, true),
            tile_plants(&menu, 0x1234_5678, true)
        );
    }

    #[test]
    fn a_tiles_second_plant_is_always_a_different_season() {
        // The point of a second plant is to cover a month the first does not.
        for veg in VegClass::ALL {
            for region in REGIONS {
                for want_tree in [false, true] {
                    for seed in 0..200u64 {
                        let plants = tile_plants(flora_menu(veg, region), seed, want_tree).unwrap();
                        if let Some(second) = plants.secondary {
                            assert_ne!(second, plants.primary);
                            assert!(
                                season_gap(second, plants.primary) > SECONDARY_SEPARATION,
                                "{:?} + {:?} are the same season",
                                plants.primary,
                                second
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_region_is_a_mosaic_in_the_proportions_its_menu_asks_for() {
        // The menu weight of a species is the share of *tiles* that grow it,
        // which is the whole point of drawing per tile. Before this, a region
        // menu was a list every tile drew three of, so a region read as one
        // plant and the weights barely showed.
        let menu = flora_menu(VegClass::Modified, Region::Midlands);
        let ground: Vec<(Species, f32)> = form_pool(menu, false);
        let total: f32 = ground.iter().map(|(_, w)| w).sum();
        const TILES: u64 = 20_000;
        let mut seen = [0u32; 32];
        for seed in 0..TILES {
            let p = tile_plants(menu, seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), false).unwrap();
            let n = ground.iter().position(|&(s, _)| s == p.primary).unwrap();
            seen[n] += 1;
        }
        for (n, &(sp, w)) in ground.iter().enumerate() {
            let got = seen[n] as f32 / TILES as f32;
            let want = w / total;
            assert!(
                (got - want).abs() < 0.05,
                "{sp:?}: {got:.3} of tiles, menu asks for {want:.3}"
            );
        }
    }

    #[test]
    fn no_region_is_a_monoculture_in_any_month() {
        // The mosaic's acceptance test, unchanged in meaning from before the
        // menus moved onto vegetation: in every month, no one plant is more
        // than 70% of what a region has in flower. A landscape where every
        // tile shows the same thing at once is what this WP exists to fix.
        //
        // The pool is now every vegetation class in the region rather than a
        // single regional menu, because that is what a region *is* now — a
        // bee flying `FORAGE_RADIUS` out of a yard crosses several classes.
        // I tried binding this per (`VegClass`, `Region`) pair and it is a
        // genuinely stronger claim than the island can support: west-coast
        // wet eucalypt reads 71% black gum in June, and rainforest reads
        // 100%, because the only thing in these menus with a window covering
        // June is *E. ovata*. That is not a modelling error — a Tasmanian
        // June in closed forest really is a dearth with black gum in it —
        // so the bar stays where it was calibrated, on the region.
        const TILES: u64 = 400;
        for region in REGIONS {
            for m in 0..12 {
                let month = Month::from_index(m);
                let t = month_coord(month);
                let mut seen: Vec<(Species, u32)> = Vec::new();
                let mut flowering = 0u32;
                for veg in VegClass::ALL {
                    for want_tree in [false, true] {
                        for seed in 0..TILES {
                            let key = seed
                                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                                .wrapping_add(want_tree as u64);
                            let sp = tile_plants(flora_menu(veg, region), key, want_tree)
                                .unwrap()
                                .presented(t);
                            if sp.bloom_at(t) <= 0.0 {
                                continue;
                            }
                            flowering += 1;
                            match seen.iter_mut().find(|(s, _)| *s == sp) {
                                Some(e) => e.1 += 1,
                                None => seen.push((sp, 1)),
                            }
                        }
                    }
                }
                assert!(
                    flowering > 0,
                    "{region:?} has nothing at all in flower in {}",
                    month.name()
                );
                for (sp, n) in seen {
                    let share = n as f32 / flowering as f32;
                    assert!(
                        share <= 0.70,
                        "{region:?} in {} is {:.0}% {sp:?}",
                        month.name(),
                        share * 100.0
                    );
                }
            }
        }
    }

    #[test]
    fn every_vegetations_menu_grows_both_trees_and_ground_plants() {
        // `form_pool` falls back to the whole menu when it has none of a
        // form, which would put pasture under a canopy. No combination may
        // rely on that fallback — and the tilt can remove a species, so this
        // has to hold *after* the region has had its say, not just on the
        // eleven base menus.
        for veg in VegClass::ALL.iter().copied().chain([VegClass::Unmapped]) {
            for region in REGIONS {
                let menu = flora_menu(veg, region);
                assert!(
                    menu.iter().any(|(s, _)| s.form() == GrowthForm::Tree),
                    "{veg:?} in {region:?} has no trees"
                );
                assert!(
                    menu.iter().any(|(s, _)| s.form() != GrowthForm::Tree),
                    "{veg:?} in {region:?} has no ground plants"
                );
            }
        }
    }

    #[test]
    fn leatherwood_grows_in_the_rainforest_and_blue_gum_does_not() {
        // The crutch this layer removes. S7 could only say "Forest tiles in
        // the West Coast region", because there was no vegetation to ask;
        // leatherwood now keys off `VegClass::Rainforest` and appears in
        // rainforest wherever the island carries it, which is 11.1% of the
        // land and by no means all of it on the west coast.
        for region in [Region::WestCoast, Region::South, Region::Highlands] {
            assert!(
                flora_menu(VegClass::Rainforest, region)
                    .iter()
                    .any(|(s, _)| *s == Species::Leatherwood),
                "{region:?} rainforest should grow leatherwood"
            );
        }
        // But it is still a rainforest and wet-forest tree. A Midlands
        // paddock or a buttongrass moor does not grow it however western it
        // is, which is the half of S7's rule that the lon/lat box got wrong.
        for region in REGIONS {
            for veg in [
                VegClass::Modified,
                VegClass::Moorland,
                VegClass::NativeGrassland,
                VegClass::DryEucalypt,
            ] {
                assert!(
                    !flora_menu(veg, region)
                        .iter()
                        .any(|(s, _)| *s == Species::Leatherwood),
                    "{veg:?} in {region:?} should not grow leatherwood"
                );
            }
        }
        // Blue gum is a lowland tree of the east and south-east: the region
        // tilt zeroes it in the west and on the plateau however eucalypt the
        // forest there is, with stringybark in its place.
        for region in [Region::WestCoast, Region::Highlands] {
            assert!(
                !flora_menu(VegClass::DryEucalypt, region)
                    .iter()
                    .any(|(s, _)| *s == Species::BlueGum),
                "{region:?} should not grow blue gum"
            );
        }
        for region in [Region::South, Region::EastCoast, Region::BassStrait] {
            assert!(
                flora_menu(VegClass::DryEucalypt, region)
                    .iter()
                    .any(|(s, _)| *s == Species::BlueGum),
                "{region:?} should grow blue gum"
            );
        }
    }

    /// Every tile in `site`'s footprint.
    fn footprint(site: &LandmarkSite) -> impl Iterator<Item = (i32, i32)> + '_ {
        let ((cx, cy), r) = (site.centre, site.radius);
        (cy - r..=cy + r)
            .flat_map(move |y| (cx - r..=cx + r).map(move |x| (x, y)))
            .filter(move |&t| site.covers(t))
    }

    /// A stable stand-in for world-gen's per-tile flora seed.
    fn tile_seed((x, y): (i32, i32)) -> u64 {
        ((x as u64) << 32) | y as u64
    }

    #[test]
    fn landmark_footprints_do_not_overlap() {
        // The Huon's cherries were once a smaller footprint inside its apple
        // one; the apples won every shared tile and no cherry ever grew.
        let sites = landmark_sites();
        for (i, a) in sites.iter().enumerate() {
            for b in &sites[i + 1..] {
                let (dx, dy) = (a.centre.0 - b.centre.0, a.centre.1 - b.centre.1);
                let reach = a.radius + b.radius;
                assert!(
                    dx * dx + dy * dy > reach * reach,
                    "{} overlaps {}",
                    a.landmark.name,
                    b.landmark.name
                );
            }
        }
    }

    #[test]
    fn every_landmark_crop_grows_in_its_footprint() {
        let sites = landmark_sites();
        for seed in [3, 42] {
            for site in &sites {
                let grown: Vec<Species> = footprint(site)
                    .filter_map(|t| landmark_plot(&sites, seed, t, tile_seed(t))?.crop)
                    .collect();
                for &(crop, _) in site.landmark.crops {
                    assert!(
                        grown.contains(&crop),
                        "{} grows no {} (seed {seed})",
                        site.landmark.name,
                        crop.name()
                    );
                }
            }
        }
    }

    #[test]
    fn orchards_are_planted_in_blocks() {
        use Species::*;
        let sites = landmark_sites();
        let huon = sites
            .iter()
            .find(|s| s.landmark.name == "Huon Valley")
            .unwrap();
        let crop = |t| landmark_plot(&sites, 42, t, tile_seed(t)).unwrap().crop;
        let (mut apple, mut cherry, mut breaks) = (0, 0, 0);
        let (mut same, mut pairs) = (0, 0);
        for t in footprint(huon) {
            let here = crop(t);
            match here {
                Some(AppleBlossom) => apple += 1,
                Some(CherryBlossom) => cherry += 1,
                None => breaks += 1,
                Some(other) => panic!("the Huon grows {}", other.name()),
            }
            for n in hex::neighbors(t.0, t.1) {
                if huon.covers(n) {
                    pairs += 1;
                    same += (crop(n) == here) as u32;
                }
            }
        }
        // Mixed tile by tile, only about a third of neighbours would match.
        let clustering = same as f32 / pairs as f32;
        assert!(
            clustering > 0.8,
            "neighbours match only {clustering:.2} of the time"
        );
        // Blocks still share the ground out as intended. This used to be
        // measured against `LANDMARK_PURITY`, which is now only how much of a
        // locality is *worked* ground — it decides which tiles carry a patch
        // at all and so is frozen by the save format. How much of that worked
        // ground is under the signature crop, as opposed to the hedgerow and
        // pasture between the blocks, is `CROP_SHARE`, and that is what this
        // test was always really about.
        let planted = (apple + cherry) as f32 / (apple + cherry + breaks) as f32;
        assert!(
            (planted - CROP_SHARE).abs() < 0.1,
            "{planted:.2} of the Huon planted"
        );
        let cherries = cherry as f32 / (apple + cherry) as f32;
        assert!(
            (cherries - 0.4).abs() < 0.15,
            "{cherries:.2} of the orchards are cherry"
        );
    }
}

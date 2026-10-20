//! Where the island came from, and what saying so is worth.
//!
//! Every landscape layer in this game is derived from someone else's survey,
//! and three of the four sources attach conditions to that. Until S12 those
//! conditions were discharged in Rust doc comments and nowhere else, which is
//! a licence-compliance gap rather than an oversight: Copernicus Article 6(a)
//! requires informing the **General Public**, and the General Public is the
//! player, not a developer reading `src/sim/tasmania.rs`.
//!
//! So the strings below are the obligation itself, not a description of it.
//! They are reproduced in two places that a player can actually reach — the
//! About dialog in each front end — and in the `NOTICE` file at the root of
//! the repository, which additionally carries Copernicus Article 6(c)'s
//! liability disclaimer in full.
//!
//! **Placement is settled and should not be re-argued.** A dialog the player
//! can open is sufficient for all four sources, and a splash screen or a
//! launch-time interstitial is not required by any of them. The GLO-90
//! section of the Copernicus licence carries no prominence language at all —
//! no "conspicuous", no "prominent", no "displayed", no "visible" — whereas
//! the GLO-30 licence *in the same document* demands its credit be
//! "conspicuously displayed". The drafters used that language where they
//! meant it. ODbL §4.3's "manner customary for the medium" and CC BY's
//! "reasonable manner" both agree.
//!
//! **The DEM here is GLO-90, which has its own Full, Free & Open licence,
//! entirely separate from the stricter GLO-30 and EEA-10 terms.** That
//! distinction decides the wording: the `(year of production)` placeholder
//! form belongs to GLO-30, and GLO-90 uses fixed year literals. Earlier notes
//! in this project were working from a mirror and had this wrong. Do not
//! "modernise" the years below.

/// Copernicus Article 6(b), the credit for **modified** data — which this is,
/// since the elevation plane is resampled onto the game's hex grid and
/// quantised to 16 m steps.
///
/// Verbatim and not to be reworded. The trademark symbol, the year ranges and
/// the semicolon are all part of the required form.
pub const COPERNICUS_CREDIT: &str = "produced using Copernicus WorldDEM\u{2122}-90 \
     \u{00a9} DLR e.V. 2010-2014 and \u{00a9} Airbus Defence and Space GmbH 2014-2018 \
     provided under COPERNICUS by the European Union and ESA; all rights reserved";

/// Copernicus Article 6(c), the liability disclaimer. Required in the licence
/// or notice file; carried in `NOTICE` and shown in the About dialog too,
/// because it is two lines and there is no reason to make a player go looking.
pub const COPERNICUS_DISCLAIMER: &str = "The organisations in charge of the Copernicus programme by law or by delegation \
     do not incur any liability for any use of the Copernicus WorldDEM\u{2122}-90";

/// TASVEG 5.0's CC BY 3.0 AU attribution.
///
/// The full domain rather than the bare word "theLIST", which is how the
/// Tasmanian Government words it and is what the licence asks for.
pub const TASVEG_CREDIT: &str = "TASVEG 5.0 from www.theLIST.tas.gov.au \u{00a9}State of Tasmania";

/// The licence TASVEG 5.0 is published under. CC BY 3.0 AU asks for the logo
/// *or* a link; a link is what a text UI can honour.
pub const TASVEG_LICENCE_URL: &str = "https://creativecommons.org/licenses/by/3.0/au/";

/// OpenStreetMap's ODbL §4.3 attribution. The lakes and the creek network are
/// derived from OSM water geometry, and since the coastline pass the island's
/// own outline is too — which is why this line says "coastline" as well as
/// "water features" and why Natural Earth's line no longer claims the
/// coastline.
pub const OSM_CREDIT: &str = "Coastline and water features \u{00a9} OpenStreetMap contributors, \
     available under the Open Database Licence";

/// The licence OpenStreetMap data is published under.
pub const OSM_LICENCE_URL: &str = "https://opendatacommons.org/licenses/odbl/";

/// Natural Earth, which asks for nothing at all.
///
/// Credited anyway. A public-domain dataset that saved this project a week of
/// coastline work has earned a line, and a reader comparing `NOTICE` against
/// the bake script should find every input named rather than three of four.
///
/// It no longer supplies the coastline. The land mask is cut from the
/// OpenStreetMap coastline, because Natural Earth's 1:10m generalisation ends
/// the Derwent estuary 5.6 km short of the Bridgewater causeway. What is left
/// here is the trunk river centrelines and the two lakes it carries.
pub const NATURAL_EARTH_CREDIT: &str =
    "River centrelines and lakes from Natural Earth (naturalearthdata.com), public domain";

/// One attributed source, as the About dialogs render it.
pub struct Source {
    /// What the data is, in the player's terms rather than the file's.
    pub what: &'static str,
    /// The attribution itself, verbatim where the licence specifies a form.
    pub credit: &'static str,
    /// A link to the licence, where one is owed or useful.
    pub licence: Option<&'static str>,
}

/// Every source the game's landscape is built from, in the order the About
/// dialog shows them: the one with the most exacting terms first.
pub const SOURCES: &[Source] = &[
    Source {
        what: "Elevation",
        credit: COPERNICUS_CREDIT,
        licence: None,
    },
    Source {
        what: "Vegetation, water bodies and urban extent",
        credit: TASVEG_CREDIT,
        licence: Some(TASVEG_LICENCE_URL),
    },
    Source {
        what: "Coastline, lakes, rivers and creeks",
        credit: OSM_CREDIT,
        licence: Some(OSM_LICENCE_URL),
    },
    Source {
        what: "River centrelines",
        credit: NATURAL_EARTH_CREDIT,
        licence: None,
    },
];

/// The line that must accompany the Copernicus credit, and the reason the
/// About dialog says "data sources" rather than anything warmer.
///
/// Article 6(d) forbids implying that the Copernicus programme endorses this
/// game. That rules out the phrasing everyone reaches for first — "powered by
/// Copernicus" — and it is written down here because the next person to tidy
/// the About dialog will otherwise reach for it too.
pub const NO_ENDORSEMENT: &str = "Named here as required by the data licences. None of these organisations \
     endorses this game or had any part in it.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copernicus_credit_is_the_glo_90_form_with_its_years_in_it() {
        // GLO-90's licence gives fixed year literals. GLO-30's gives a
        // "(year of production)" placeholder, and using that form here would
        // be quoting the wrong licence — a thing this project has already
        // done once, from a mirror, and does not intend to do again.
        assert!(COPERNICUS_CREDIT.contains("2010-2014"));
        assert!(COPERNICUS_CREDIT.contains("2014-2018"));
        assert!(!COPERNICUS_CREDIT.contains("year of production"));
        assert!(COPERNICUS_CREDIT.contains("WorldDEM\u{2122}-90"));
        // Article 6(d): nothing may imply the programme endorses this.
        for s in SOURCES {
            assert!(
                !s.credit.to_lowercase().contains("powered by"),
                "{} implies endorsement",
                s.what
            );
        }
    }

    #[test]
    fn the_notice_file_carries_every_credit_the_game_shows() {
        // The two have to agree, and they are maintained by hand in two
        // places, so this is the test that stops them drifting. `NOTICE` is
        // the one that carries Article 6(c)'s disclaimer, which is the clause
        // that specifically asks to be in the licence or notice file.
        //
        // Compared with whitespace collapsed, because `NOTICE` is wrapped to
        // 79 columns for a human and the constants are wrapped to Rust's
        // line length. The *words* must match exactly; where the line breaks
        // fall is not part of anybody's licence.
        let flatten = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let notice = flatten(include_str!("../NOTICE"));
        for s in SOURCES {
            assert!(
                notice.contains(&flatten(s.credit)),
                "NOTICE is missing the {} credit",
                s.what
            );
            if let Some(url) = s.licence {
                assert!(notice.contains(url), "NOTICE is missing {url}");
            }
        }
        assert!(
            notice.contains(&flatten(COPERNICUS_DISCLAIMER)),
            "NOTICE is missing the Article 6(c) disclaimer"
        );
    }
}

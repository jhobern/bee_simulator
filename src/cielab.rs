//! Colour-difference tools, for tests only.
//!
//! The comb's palette has a job no amount of taste settles: a player has to be
//! able to tell a capped brood cell from a cell of pollen, and a nectar cell
//! from a syrup one, *on sight* — including the roughly one man in twelve with
//! some form of red-green colour blindness, which is precisely the axis a hive
//! full of ambers, golds and tans runs along. "These look different to me" is
//! not a test, so the palette is held to a measured one instead: the perceptual
//! distance between every pair of classes, in ΔE, both as drawn and as a
//! colour-blind player sees them.
//!
//! None of this is compiled into the game. It exists so the palette constants
//! in [`crate::comb_palette`] can be asserted
//! against rather than eyeballed.
//!
//! Sources:
//! - CIE 15:2004 for sRGB → XYZ → L\*a\*b\* (D65, 2° observer).
//! - Sharma, Wu & Dalal 2005, "The CIEDE2000 color-difference formula:
//!   implementation notes, supplementary test data, and mathematical
//!   observations", for ΔE₀₀ — which replaces CIE76's plain Euclidean distance
//!   because CIE76 badly overstates differences among saturated yellows and
//!   browns, i.e. nearly everything on a frame of comb.
//! - Machado, Oliveira & Fernandes 2009, "A physiologically-based model for
//!   simulation of color vision deficiency", IEEE TVCG 15(6), for the
//!   dichromat simulation matrices at severity 1.0.

use crate::comb_palette::Rgb;

/// A colour in CIE L\*a\*b\* (D65).
#[derive(Clone, Copy, Debug)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// sRGB's transfer function, undone: 0..=255 display values to linear light.
fn to_linear(c: u8) -> f64 {
    let v = c as f64 / 255.0;
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light back to an sRGB display value.
fn from_linear(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Convert an sRGB colour to L\*a\*b\* under D65.
pub fn lab(c: Rgb) -> Lab {
    let (r, g, b) = (to_linear(c.0), to_linear(c.1), to_linear(c.2));
    // sRGB → XYZ (CIE 15:2004), then normalised by the D65 white point.
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_489;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z = (0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b) / 1.088_840;
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (841.0 / 108.0) * t + 4.0 / 29.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    Lab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    }
}

/// CIEDE2000 colour difference between two sRGB colours, with the usual
/// graphic-arts weights (k_L = k_C = k_H = 1).
///
/// Rules of thumb for the thresholds the palette tests use: about 1 is the
/// just-noticeable difference under ideal conditions, under 5 is "hard to tell
/// apart" for two patches that are not side by side, and 10 is comfortably
/// distinct at a glance.
pub fn delta_e(x: Rgb, y: Rgb) -> f64 {
    delta_e_lab(lab(x), lab(y))
}

/// The kinds of dichromacy worth testing a hive palette against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cvd {
    /// No red cones. Red-green confusion, with reds darkened.
    Protanopia,
    /// No green cones. Red-green confusion at roughly normal lightness — the
    /// commonest form, and the one an amber-and-tan palette suffers most.
    Deuteranopia,
    /// No blue cones. Rare, but it is what the cool syrup tint relies on.
    Tritanopia,
}

impl Cvd {
    /// Machado et al. 2009, table of severity-1.0 matrices. They act on
    /// *linear* RGB, which is why [`simulate`] round-trips the transfer
    /// function around them.
    fn matrix(self) -> [[f64; 3]; 3] {
        match self {
            Cvd::Protanopia => [
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ],
            Cvd::Deuteranopia => [
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ],
            Cvd::Tritanopia => [
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ],
        }
    }
}

/// What `c` looks like to a dichromat.
pub fn simulate(c: Rgb, cvd: Cvd) -> Rgb {
    let m = cvd.matrix();
    let v = [to_linear(c.0), to_linear(c.1), to_linear(c.2)];
    let o = |i: usize| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2];
    (from_linear(o(0)), from_linear(o(1)), from_linear(o(2)))
}

/// ΔE between two colours as `cvd` sees them.
pub fn delta_e_cvd(x: Rgb, y: Rgb, cvd: Cvd) -> f64 {
    delta_e(simulate(x, cvd), simulate(y, cvd))
}

/// ΔE₀₀ between two colours already in L*a*b*. [`delta_e`] converts for you;
/// this is separate only so the published Lab test vectors — several of which
/// are outside the sRGB gamut and would be clipped by a round trip — can be
/// checked directly.
fn delta_e_lab(p: Lab, q: Lab) -> f64 {
    let c_star = |l: &Lab| (l.a * l.a + l.b * l.b).sqrt();
    let (c1, c2) = (c_star(&p), c_star(&q));
    let c_bar = 0.5 * (c1 + c2);
    let c7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c7 / (c7 + 25f64.powi(7))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * p.a, (1.0 + g) * q.a);
    let c1p = (a1p * a1p + p.b * p.b).sqrt();
    let c2p = (a2p * a2p + q.b * q.b).sqrt();
    let hue = |a: f64, b: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        }
    };
    let (h1p, h2p) = (hue(a1p, p.b), hue(a2p, q.b));
    let dlp = q.l - p.l;
    let dcp = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else {
        let d = h2p - h1p;
        if d > 180.0 {
            d - 360.0
        } else if d < -180.0 {
            d + 360.0
        } else {
            d
        }
    };
    let dhp_big = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
    let lp_bar = 0.5 * (p.l + q.l);
    let cp_bar = 0.5 * (c1p + c2p);
    let hp_bar = if c1p * c2p == 0.0 {
        h1p + h2p
    } else {
        let d = (h1p - h2p).abs();
        let s = h1p + h2p;
        if d <= 180.0 {
            s / 2.0
        } else if s < 360.0 {
            (s + 360.0) / 2.0
        } else {
            (s - 360.0) / 2.0
        }
    };
    let t = 1.0 - 0.17 * (hp_bar - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hp_bar).to_radians().cos()
        + 0.32 * (3.0 * hp_bar + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hp_bar - 63.0).to_radians().cos();
    let d_theta = 30.0 * (-((hp_bar - 275.0) / 25.0).powi(2)).exp();
    let cp7 = cp_bar.powi(7);
    let rc = 2.0 * (cp7 / (cp7 + 25f64.powi(7))).sqrt();
    let sl = 1.0 + (0.015 * (lp_bar - 50.0).powi(2)) / (20.0 + (lp_bar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cp_bar;
    let sh = 1.0 + 0.015 * cp_bar * t;
    let rt = -(2.0 * d_theta).to_radians().sin() * rc;
    ((dlp / sl).powi(2)
        + (dcp / sc).powi(2)
        + (dhp_big / sh).powi(2)
        + rt * (dcp / sc) * (dhp_big / sh))
        .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn lab_matches_known_values() {
        // sRGB white, mid grey and pure red, from CIE 15:2004 under D65.
        let w = lab((255, 255, 255));
        assert!(close(w.l, 100.0, 0.01) && close(w.a, 0.0, 0.01) && close(w.b, 0.0, 0.01));
        let k = lab((0, 0, 0));
        assert!(close(k.l, 0.0, 0.01));
        let r = lab((255, 0, 0));
        assert!(
            close(r.l, 53.24, 0.05) && close(r.a, 80.09, 0.1) && close(r.b, 67.20, 0.1),
            "red was {r:?}"
        );
    }

    /// Sharma, Wu & Dalal 2005 supplementary test data: a handful of the pairs
    /// published with the formula, which between them exercise the hue-rotation
    /// term and the wrap at 0°/360° that naive implementations get wrong.
    #[test]
    fn ciede2000_matches_the_published_test_data() {
        let cases: [([f64; 3], [f64; 3], f64); 6] = [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, 3.1571, -77.2803], [50.0, 0.0, -82.7485], 2.8615),
            ([50.0, 2.8361, -74.0200], [50.0, 0.0, -82.7485], 3.4412),
            ([50.0, -1.3802, -84.2814], [50.0, 0.0, -82.7485], 1.0000),
            (
                [60.2574, -34.0099, 36.2677],
                [60.4626, -34.1751, 39.4387],
                1.2644,
            ),
            (
                [22.7233, 20.0904, -46.6940],
                [23.0331, 14.9730, -42.5619],
                2.0373,
            ),
        ];
        for (p, q, want) in cases {
            let got = delta_e_lab(
                Lab {
                    l: p[0],
                    a: p[1],
                    b: p[2],
                },
                Lab {
                    l: q[0],
                    a: q[1],
                    b: q[2],
                },
            );
            assert!(close(got, want, 0.0002), "ΔE00 {p:?}/{q:?}: {got} ≠ {want}");
        }
    }

    #[test]
    fn a_colour_is_zero_from_itself() {
        let c = (198, 136, 40);
        assert!(delta_e(c, c) < 1e-9);
        for cvd in [Cvd::Protanopia, Cvd::Deuteranopia, Cvd::Tritanopia] {
            assert!(delta_e_cvd(c, c, cvd) < 1e-9);
        }
    }

    /// The simulation has to actually collapse the axis it says it does: a red
    /// and a green of matched lightness are far apart with normal vision and
    /// close together for a deuteranope.
    #[test]
    fn dichromacy_collapses_red_against_green() {
        let red = (200, 60, 60);
        let green = (120, 140, 60);
        assert!(delta_e(red, green) > 20.0);
        assert!(delta_e_cvd(red, green, Cvd::Deuteranopia) < 10.0);
        // Blue-yellow is untouched by the red-green forms.
        let blue = (60, 90, 200);
        let yellow = (220, 200, 60);
        assert!(delta_e_cvd(blue, yellow, Cvd::Deuteranopia) > 20.0);
    }
}

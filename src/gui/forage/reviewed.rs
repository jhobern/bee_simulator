//! Approved compositions, baked once from the final botanical geometry.
//!
//! The compact assets contain a shared colour palette, transparent dormant
//! geometry, seasonal pixel deltas and blossom-local landing sites. No SVG
//! parsing/rasterization or gallery access occurs in the running application.
//! Colours still pass through `Air`; animated sky, bees and the close grass
//! rim remain native paint on their original sides of the standing scene.

use std::io::Read;
use std::sync::Arc;

use egui::{Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions, pos2};

use super::{Air, Perch, Species, Terrain};

#[path = "art_catalogue.rs"]
mod catalogue;

pub(super) struct Asset {
    family: &'static str,
    variant: u8,
    data: &'static [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub family: &'static str,
    pub variant: u8,
    identity: u64,
}

/// Versioned, fixed-width integer mixing: independent of process hashes,
/// session RNG, map width/iteration order and the current plant/season.
fn tile_identity(world_seed: u32, x: i32, y: i32) -> u64 {
    fn mix(mut n: u64) -> u64 {
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        n ^ (n >> 31)
    }
    mix((world_seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ mix(x as u32 as u64)
        ^ mix((y as u32 as u64) ^ 0xd1b5_4a32_d192_ed03)
        ^ 0x464f_5241_4745_0001)
}

fn variant(identity: u64, alternatives: &[u8], explicit: Option<u8>) -> u8 {
    explicit
        .filter(|v| alternatives.contains(v))
        .unwrap_or(alternatives[(identity % alternatives.len() as u64) as usize])
}

pub(super) fn select(
    world_seed: u32,
    tile: (i32, i32),
    terrain: Option<Terrain>,
    species: Option<Species>,
) -> Option<Selection> {
    if terrain == Some(Terrain::Water) {
        return None;
    }
    let identity = tile_identity(world_seed, tile.0, tile.1);
    let family = if terrain == Some(Terrain::Town) || species == Some(Species::CottageGarden) {
        match species {
            None => "BareTown",
            Some(Species::CottageGarden) => "CottageGarden",
            Some(Species::AppleBlossom) => "TownAppleBlossom",
            Some(Species::CherryBlossom) => "TownCherryBlossom",
            // Other town flora still use the species-aware native garden.
            // Do not replace an ivy/blackberry resource with decorative roses.
            _ => return None,
        }
    } else {
        match species? {
            Species::Leatherwood => "Leatherwood",
            Species::WhiteClover => "WhiteClover",
            Species::BlueGum => "BlueGum",
            Species::Blackberry => "Blackberry",
            Species::Wattle => "Wattle",
            Species::Wildflower => "Wildflower",
            Species::AppleBlossom => "AppleBlossom",
            Species::CherryBlossom => "CherryBlossom",
            Species::Lavender => "Lavender",
            Species::Poppy => "Poppy",
            Species::Tulip => "Tulip",
            Species::TeaTree => "TeaTree",
            Species::WhiteGum => "WhiteGum",
            Species::BlackGum => "BlackGum",
            Species::Stringybark => "Stringybark",
            Species::Bursaria => "Bursaria",
            Species::Banksia => "Banksia",
            Species::Gorse => "Gorse",
            Species::Flatweed => "Flatweed",
            Species::Canola => "Canola",
            Species::Ivy => "Ivy",
            Species::CottageGarden => unreachable!(),
        }
    };
    let (family, v) = match family {
        "BareTown" | "CottageGarden" => {
            // Both gateways survive, with the mild arch preference represented
            // by one extra slot, not an invented saved vote.
            let layout = variant(identity, &[0, 1, 2, 2, 3, 4, 5], None);
            if layout >= 3 {
                ("City", layout - 2)
            } else {
                (family, layout)
            }
        }
        "TownAppleBlossom" | "TownCherryBlossom" => {
            (family, variant(identity, &[0, 1, 2, 2], None))
        }
        "BlueGum" | "Wattle" | "Leatherwood" | "WhiteGum" | "BlackGum" | "Stringybark" => {
            (family, variant(identity, &[2], Some(2)))
        }
        "Poppy" => (family, variant(identity, &[1], Some(1))),
        "Tulip" => (family, variant(identity, &[2], Some(2))),
        _ => (family, variant(identity, &[1, 2], None)),
    };
    Some(Selection {
        family,
        variant: v,
        identity,
    })
}

struct Decoded {
    size: [usize; 2],
    palette: Vec<[u8; 3]>,
    anchors: Vec<Vec<[f32; 3]>>,
    planes: Vec<u8>,
}

impl Decoded {
    fn read(data: &[u8]) -> Self {
        let mut bytes = Vec::new();
        flate2::read::ZlibDecoder::new(data)
            .read_to_end(&mut bytes)
            .expect("bundled forage data");
        let mut input = bytes.as_slice();
        fn take<'a>(input: &mut &'a [u8], n: usize) -> &'a [u8] {
            let (head, tail) = input.split_at(n);
            *input = tail;
            head
        }
        fn u16(input: &mut &[u8]) -> usize {
            u16::from_le_bytes(take(input, 2).try_into().unwrap()) as usize
        }
        assert_eq!(take(&mut input, 4), b"FGA2");
        let size = [u16(&mut input), u16(&mut input)];
        let states = take(&mut input, 1)[0] as usize;
        assert!((1..=3).contains(&states));
        let palette = take(&mut input, 768).as_chunks::<3>().0.to_vec();
        let anchors = (0..states)
            .map(|_| {
                let count = u16(&mut input);
                (0..count)
                    .map(|_| {
                        std::array::from_fn(|_| {
                            f32::from_le_bytes(take(&mut input, 4).try_into().unwrap())
                        })
                    })
                    .collect()
            })
            .collect();
        assert_eq!(input.len(), size[0] * size[1] * 2 * states);
        Self {
            size,
            palette,
            anchors,
            planes: input.to_vec(),
        }
    }

    fn image(&self, state: usize, air: &Air) -> ColorImage {
        let count = self.size[0] * self.size[1];
        let state = state.min(self.anchors.len() - 1);
        let offset = state * count * 2;
        // The approved textures already carry local surface shading. Relight
        // relative to their daylight reference instead of lighting them twice.
        // This keeps the approved muted foliage at noon, not neon green.
        let reference = Air::new(1.0, 0.5, 0.9);
        let colors: Vec<_> = self
            .palette
            .iter()
            .map(|&[r, g, b]| {
                let base = Color32::from_rgb(r, g, b);
                let day = reference.lit(base, 0.65);
                let now = air.lit(base, 0.65);
                let channel = |i: usize| {
                    (base[i] as f32 * now[i] as f32 / day[i].max(1) as f32).min(255.0) as u8
                };
                Color32::from_rgb(channel(0), channel(1), channel(2))
            })
            .collect();
        let pixels = (0..count)
            .map(|i| {
                let index = self.planes[i]
                    ^ if state == 0 {
                        0
                    } else {
                        self.planes[offset + i]
                    };
                let alpha = self.planes[count + i]
                    ^ if state == 0 {
                        0
                    } else {
                        self.planes[offset + count + i]
                    };
                let c = colors[index as usize];
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
            })
            .collect();
        ColorImage::new(self.size, pixels)
    }
}

#[derive(Clone, Default)]
struct DecodedCache(Vec<(&'static str, u8, Arc<Decoded>)>);

fn decoded(ctx: &egui::Context, selection: Selection) -> Arc<Decoded> {
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<DecodedCache>(egui::Id::new("forage_art_pixels"));
        if let Some(i) = cache
            .0
            .iter()
            .position(|(f, v, _)| *f == selection.family && *v == selection.variant)
        {
            let entry = cache.0.remove(i);
            let result = Arc::clone(&entry.2);
            cache.0.push(entry);
            return result;
        }
        let asset = catalogue::ASSETS
            .iter()
            .find(|a| a.family == selection.family && a.variant == selection.variant)
            .expect("every selected approved composition is bundled");
        let result = Arc::new(Decoded::read(asset.data));
        if cache.0.len() == 2 {
            cache.0.remove(0);
        }
        cache
            .0
            .push((asset.family, asset.variant, Arc::clone(&result)));
        result
    })
}

/// Own the texture for as long as the cached mesh refers to it. Content, not
/// allocation-dependent GPU IDs, participates in cache equivalence checks.
#[derive(Clone)]
pub(super) struct Paint {
    _texture: TextureHandle,
    pub digest: u64,
}

pub(super) fn draw(
    painter: &Painter,
    rect: Rect,
    air: &Air,
    selection: Selection,
    blooming: bool,
    fruiting: bool,
) -> (Paint, Vec<Perch>) {
    let asset = decoded(painter.ctx(), selection);
    let state = if fruiting && asset.anchors.len() == 3 {
        2
    } else if blooming && asset.anchors.len() >= 2 {
        1
    } else {
        0
    };
    let image = asset.image(state, air);
    let digest = image.pixels.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
        (h ^ u32::from_le_bytes(c.to_array()) as u64).wrapping_mul(0x0100_0000_01b3)
    });
    let texture = painter.ctx().load_texture(
        "approved-forage",
        image,
        TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..TextureOptions::LINEAR
        },
    );
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let anchors = asset.anchors[state]
        .iter()
        .map(|&[x, y, scale]| Perch {
            pos: pos2(
                rect.left() + x * rect.width(),
                rect.top() + y * rect.height(),
            ),
            scale: (scale * (rect.height() / 450.0)).clamp(0.2, 1.9),
        })
        .collect();
    (
        Paint {
            _texture: texture,
            digest,
        },
        anchors,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_compositions_are_stable_diverse_and_coordinate_based() {
        let choose =
            |seed, x, y| select(seed, (x, y), Some(Terrain::Meadow), Some(Species::Lavender));
        let first = choose(0x1234, -73, 91);
        // Visiting others, seasons and reloads cannot enter this pure selector.
        for x in -8..8 {
            let _ = choose(7, x, 6);
        }
        assert_eq!(first, choose(0x1234, -73, 91));
        assert_ne!(first, choose(0x1235, -73, 91));
        assert_ne!(tile_identity(7, -1, 0), tile_identity(7, 0, -1));
        assert_ne!(tile_identity(7, -1, 0), tile_identity(7, 1, 0));
        let versions: std::collections::HashSet<_> = (-16..16)
            .map(|x| choose(17, x, 2).unwrap().variant)
            .collect();
        assert_eq!(versions.len(), 2);
        // Fixed reference prevents an innocent refactor reshuffling old saves.
        assert_eq!(tile_identity(0x1234, -73, 91), 0x1f26_f418_d52d_935c);
    }

    #[test]
    fn explicit_choices_and_town_layouts_survive_seasons() {
        assert_eq!(variant(42, &[1, 2], Some(2)), 2);
        assert_eq!(variant(43, &[1, 2], Some(1)), 1);
        assert_eq!(variant(42, &[1, 2], Some(99)), 1);
        for x in 0..50 {
            let bare = select(23, (x, 1), Some(Terrain::Town), None).unwrap();
            let garden = select(
                23,
                (x, 1),
                Some(Terrain::Town),
                Some(Species::CottageGarden),
            )
            .unwrap();
            assert_eq!(bare.variant, garden.variant);
            assert_eq!(bare.family == "City", garden.family == "City");
            for species in [Species::Blackberry, Species::Ivy] {
                let flowering = select(23, (x, 1), Some(Terrain::Meadow), Some(species));
                // Flower/fruit/dormant are separate asset states, not selectors.
                assert_eq!(
                    flowering,
                    select(23, (x, 1), Some(Terrain::Meadow), Some(species))
                );
            }
        }
    }

    #[test]
    fn a_real_save_reload_retains_the_same_composition() {
        let app = crate::App::with_seed_map(903, crate::sim::MapKind::Procedural { w: 16, h: 16 });
        let before = select(
            app.world.seed,
            (7, 9),
            Some(Terrain::Meadow),
            Some(Species::Lavender),
        );
        let bytes = app.encode_save().unwrap();
        let mut restored =
            crate::App::with_seed_map(18, crate::sim::MapKind::Procedural { w: 16, h: 16 });
        restored.apply_snapshot(crate::App::decode_save(&bytes).unwrap());
        assert_eq!(
            before,
            select(
                restored.world.seed,
                (7, 9),
                Some(Terrain::Meadow),
                Some(Species::Lavender)
            )
        );
    }

    #[test]
    fn unreviewed_ground_and_water_keep_native_rendering() {
        for terrain in Terrain::ALL {
            if terrain != Terrain::Town {
                assert!(select(7, (0, 0), Some(terrain), None).is_none());
            }
        }
        for species in Species::ALL {
            assert!(select(7, (0, 0), Some(Terrain::Water), Some(species)).is_none());
        }
        // An unreviewed town/species combination must retain its real forage,
        // rather than quietly substituting a garden resource.
        assert!(select(7, (0, 0), Some(Terrain::Town), Some(Species::Ivy)).is_none());
    }

    #[test]
    fn every_selected_composition_and_season_is_bundled() {
        for species in Species::ALL.into_iter().map(Some).chain([None]) {
            for terrain in [Terrain::Town, Terrain::Meadow] {
                for x in -16..16 {
                    if let Some(s) = select(91, (x, 3), Some(terrain), species) {
                        assert!(
                            catalogue::ASSETS
                                .iter()
                                .any(|a| a.family == s.family && a.variant == s.variant),
                            "{s:?}"
                        );
                    }
                }
            }
        }
        for asset in catalogue::ASSETS {
            let decoded = Decoded::read(asset.data);
            assert_eq!(decoded.size, [1600, 900]);
            if matches!(
                asset.family,
                "BareTown" | "CottageGarden" | "TownAppleBlossom" | "TownCherryBlossom"
            ) && asset.variant != 0
            {
                let count = decoded.size[0] * decoded.size[1];
                assert_eq!(
                    decoded.planes[count + 340 * 1600 + 240],
                    0,
                    "{}/{} gateway must expose actual sky, not masonry or a frozen blue fill",
                    asset.family,
                    asset.variant
                );
            }
            assert!(decoded.anchors[0].is_empty());
            if decoded.anchors.len() >= 2 {
                assert!(
                    !decoded.anchors[1].is_empty(),
                    "{}/{}",
                    asset.family,
                    asset.variant
                );
            }
            if decoded.anchors.len() == 3 {
                assert!(decoded.anchors[2].is_empty());
                assert!(matches!(asset.family, "Blackberry" | "Ivy"));
            }
            assert!(decoded.anchors.iter().flatten().all(|p| p[0] > 0.0
                && p[0] < 1.0
                && p[1] > 0.0
                && p[1] < 1.0
                && p[2] > 0.0));
        }
    }

    #[test]
    fn artwork_relights_without_moving_perches_and_decoder_cache_is_bounded() {
        let ctx = egui::Context::default();
        let s = select(
            2,
            (3, 4),
            Some(Terrain::Forest),
            Some(Species::AppleBlossom),
        )
        .unwrap();
        let a = decoded(&ctx, s);
        assert!(Arc::ptr_eq(&a, &decoded(&ctx, s)));
        let day = a.image(1, &Air::new(1.0, 0.5, 0.9));
        let night = a.image(1, &Air::new(0.0, 0.0, -0.9));
        assert_ne!(day.pixels, night.pixels);
        assert!(
            day.pixels
                .iter()
                .zip(&night.pixels)
                .all(|(a, b)| a.a() == b.a())
        );
        for species in [Species::AppleBlossom, Species::Banksia, Species::Blackberry] {
            let s = select(1, (0, 0), Some(Terrain::Forest), Some(species)).unwrap();
            let _ = decoded(&ctx, s);
        }
        assert_eq!(
            ctx.data(|d| d
                .get_temp::<DecodedCache>(egui::Id::new("forage_art_pixels"))
                .unwrap()
                .0
                .len()),
            2
        );
    }
}

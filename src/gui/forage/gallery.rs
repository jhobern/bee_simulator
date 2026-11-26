//! Opt-in, headless export of the actual scene geometry for the art review.
//! Run with `cargo test --features gui export_forage_gallery -- --ignored`.

use super::*;
use std::io::Write;

const W: usize = 800;
const H: usize = 450;

fn raster(shapes: Vec<egui::epaint::ClippedPrimitive>) -> Vec<u8> {
    raster_textured(shapes, &HashMap::new())
}

fn raster_textured(
    shapes: Vec<egui::epaint::ClippedPrimitive>,
    textures: &HashMap<egui::TextureId, std::sync::Arc<egui::ColorImage>>,
) -> Vec<u8> {
    let mut pixels = vec![0.0_f32; W * H * 3];
    for clipped in shapes {
        let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else {
            panic!("Gallery export does not support paint callbacks");
        };
        let texture = textures.get(&mesh.texture_id);
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            assert!(texture.is_some() || v.iter().all(|v| v.uv == egui::epaint::WHITE_UV));
            let [a, b, c] = v.map(|v| v.pos);
            let cross = |p: Vec2, q: Vec2| p.x * q.y - p.y * q.x;
            let area = cross(b - a, c - a);
            if area.abs() < 1e-6 {
                continue;
            }
            let bounds = Rect::from_points(&[a, b, c]).intersect(clipped.clip_rect);
            let x0 = bounds.min.x.floor().max(0.0) as usize;
            let y0 = bounds.min.y.floor().max(0.0) as usize;
            let x1 = (bounds.max.x.ceil().max(0.0) as usize).min(W);
            let y1 = (bounds.max.y.ceil().max(0.0) as usize).min(H);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let weights = [
                        cross(b - p, c - p) / area,
                        cross(c - p, a - p) / area,
                        cross(a - p, b - p) / area,
                    ];
                    if weights.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    // egui colours are premultiplied sRGBA, including its
                    // additive glow vertices (RGB > 0 with zero alpha).
                    let sample = if let Some(texture) = texture {
                        let uv = (0..3).fold(Vec2::ZERO, |p, i| p + v[i].uv.to_vec2() * weights[i]);
                        let x = (uv.x * texture.size[0] as f32 - 0.5).max(0.0);
                        let y = (uv.y * texture.size[1] as f32 - 0.5).max(0.0);
                        let ix = (x.floor() as usize).min(texture.size[0] - 1);
                        let iy = (y.floor() as usize).min(texture.size[1] - 1);
                        let xx = (ix + 1).min(texture.size[0] - 1);
                        let yy = (iy + 1).min(texture.size[1] - 1);
                        let (fx, fy) = (x.fract(), y.fract());
                        std::array::from_fn::<_, 4, _>(|c| {
                            [
                                (ix, iy, (1.0 - fx) * (1.0 - fy)),
                                (xx, iy, fx * (1.0 - fy)),
                                (ix, yy, (1.0 - fx) * fy),
                                (xx, yy, fx * fy),
                            ]
                            .iter()
                            .map(|&(x, y, w)| {
                                texture.pixels[y * texture.size[0] + x][c] as f32 * w / 255.0
                            })
                            .sum::<f32>()
                        })
                    } else {
                        [1.0; 4]
                    };
                    let alpha: f32 = (0..3)
                        .map(|i| weights[i] * v[i].color.a() as f32 / 255.0)
                        .sum::<f32>()
                        * sample[3];
                    let at = (y * W + x) * 3;
                    for channel in 0..3 {
                        let source: f32 = (0..3)
                            .map(|i| weights[i] * v[i].color[channel] as f32)
                            .sum::<f32>()
                            * sample[channel];
                        pixels[at + channel] =
                            (source + pixels[at + channel] * (1.0 - alpha)).min(255.0);
                    }
                }
            }
        }
    }
    pixels.into_iter().map(|p| p.round() as u8).collect()
}

/// Exercise the live app entry point, including real seasonal decisions,
/// native sky/pollinators, texture uploads, UI title and warm scene cache.
#[test]
#[ignore = "Writes runtime screenshots to target/forage-runtime"]
fn export_reviewed_runtime() {
    let out = std::path::Path::new("target/forage-runtime");
    std::fs::create_dir_all(out).unwrap();
    let mut app = crate::App::with_seed_map(7, crate::sim::MapKind::Procedural { w: 16, h: 16 });
    app.world = World::flat(16, 16, Terrain::Meadow, 0.0);
    app.world.seed = 7;
    app.world.set_all_explored(true);
    let mut cases: Vec<_> = Species::ALL
        .into_iter()
        .map(|s| (format!("{s:?}"), Some(s), Terrain::Meadow, 1, None))
        .collect();
    for (name, species) in [
        ("BareTown", None),
        ("CottageGarden", Some(Species::CottageGarden)),
        ("TownAppleBlossom", Some(Species::AppleBlossom)),
        ("TownCherryBlossom", Some(Species::CherryBlossom)),
    ] {
        for variant in 0..=2 {
            cases.push((
                format!("{name}-{variant}"),
                species,
                Terrain::Town,
                1,
                Some((name, variant)),
            ));
        }
    }
    for variant in 1..=3 {
        cases.push((
            format!("City-{variant}"),
            Some(Species::CottageGarden),
            Terrain::Town,
            1,
            Some(("City", variant)),
        ));
        cases.push((
            format!("City-{variant}-dormant"),
            None,
            Terrain::Town,
            0,
            Some(("City", variant)),
        ));
    }
    for species in [
        Species::Blackberry,
        Species::Ivy,
        Species::Lavender,
        Species::AppleBlossom,
    ] {
        cases.push((
            format!("{species:?}-dormant"),
            Some(species),
            Terrain::Meadow,
            0,
            None,
        ));
        if matches!(species, Species::Blackberry | Species::Ivy) {
            cases.push((
                format!("{species:?}-fruit"),
                Some(species),
                Terrain::Meadow,
                2,
                None,
            ));
        }
    }
    cases.push((
        "Lavender-night".to_owned(),
        Some(Species::Lavender),
        Terrain::Meadow,
        1,
        None,
    ));
    cases.push((
        "TownAppleBlossom-2-night".to_owned(),
        Some(Species::AppleBlossom),
        Terrain::Town,
        1,
        Some(("TownAppleBlossom", 2)),
    ));
    for (name, species, terrain, state, wanted) in cases {
        if std::env::var("FORAGE_SCREENSHOTS")
            .is_ok_and(|filter| !filter.split(',').any(|entry| entry == name))
        {
            continue;
        }
        let tile = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .find(|&tile| {
                wanted.is_none_or(|(family, variant)| {
                    reviewed::select(app.world.seed, tile, Some(terrain), species)
                        .is_some_and(|s| s.family == family && s.variant == variant)
                })
            })
            .unwrap();
        app.world.get_mut(tile.0, tile.1).unwrap().terrain = terrain;
        if let Some(species) = species {
            let patch = FlowerPatch {
                species,
                density: 0.85,
                nectar: if state == 1 { 80.0 } else { 0.0 },
                max_nectar: 80.0,
                pollen: if state == 1 { 80.0 } else { 0.0 },
                max_pollen: 80.0,
                color: species.color(),
                pollen_ratio: 0.5,
                regrowing: false,
                forced_bloom: false,
            };
            app.clock = (0..365)
                .map(|day| Clock {
                    tick: day * TICKS_PER_DAY + TICKS_PER_DAY / 2,
                })
                .find(|clock| {
                    let bloom = patch.in_bloom(clock.month());
                    let fruit =
                        fruiting_now(species, crate::sim::flora::month_coord(clock.month()));
                    match state {
                        0 => !bloom && !fruit,
                        1 => species.bloom(clock.month()) > 0.0 && !fruit,
                        _ => fruit && !bloom,
                    }
                })
                .unwrap();
            app.world.set_flowers(tile.0, tile.1, patch);
        } else {
            app.world.clear_flowers(tile.0, tile.1);
            app.clock.tick = TICKS_PER_DAY / 2;
        }
        if name.ends_with("-night") {
            app.clock.tick += TICKS_PER_DAY / 2;
        }
        app.cursor = tile;
        app.resource_tile = Some(tile);
        // Put a small real forager cohort at the resource. The live app
        // helpers and Flights seat these bees on the compiled blossom sites.
        for hive in app.apiaries.iter_mut().flat_map(|a| &mut a.hives) {
            for (i, bee) in hive.bees.iter_mut().enumerate() {
                bee.state = if species.is_some() && state == 1 && i < 24 {
                    crate::sim::hive::BeeState::Gathering {
                        tile,
                        kind: crate::sim::hive::Resource::Nectar,
                        ticks_since: 1,
                    }
                } else {
                    crate::sim::hive::BeeState::InHive { until: u64::MAX }
                };
            }
        }
        let ctx = egui::Context::default();
        let mut textures: HashMap<egui::TextureId, std::sync::Arc<egui::ColorImage>> =
            HashMap::new();
        let mut pixels = Vec::new();
        let mut durations = Vec::new();
        for frame in 0..3 {
            let start = std::time::Instant::now();
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32))),
                    time: Some(20.0 + frame as f64 * 0.2),
                    ..Default::default()
                },
                |ui| draw_forage(ui, &app, 0.0),
            );
            durations.push(start.elapsed().as_millis());
            for (id, delta) in output.textures_delta.set {
                let egui::ImageData::Color(image) = delta.image;
                if let Some([x, y]) = delta.pos {
                    let existing = std::sync::Arc::make_mut(textures.get_mut(&id).unwrap());
                    for row in 0..image.size[1] {
                        let at = (y + row) * existing.size[0] + x;
                        existing.pixels[at..at + image.size[0]].copy_from_slice(
                            &image.pixels[row * image.size[0]..(row + 1) * image.size[0]],
                        );
                    }
                } else {
                    textures.insert(id, image);
                }
            }
            if frame == 2 {
                pixels = raster_textured(ctx.tessellate(output.shapes, 1.0), &textures);
            }
            for id in output.textures_delta.free {
                textures.remove(&id);
            }
        }
        assert_eq!(cache_builds(&ctx), 1, "{name} did not use its cache");
        let mut file = std::fs::File::create(out.join(format!("{name}.ppm"))).unwrap();
        write!(file, "P6\n{W} {H}\n255\n").unwrap();
        file.write_all(&pixels).unwrap();
        println!("{name}: cold/check/warm {:?} ms", durations);
    }
}
#[test]
#[ignore = "Writes art-review originals to target/forage-gallery"]
fn export_forage_gallery() {
    let out = std::path::Path::new("target/forage-gallery");
    std::fs::create_dir_all(out).unwrap();
    let mut cases = Vec::new();
    for sp in Species::ALL {
        let terrain = match sp.form() {
            GrowthForm::Tree => Terrain::Forest,
            GrowthForm::Garden => Terrain::Town,
            _ => Terrain::Meadow,
        };
        cases.push((format!("{sp:?}"), Some(sp), terrain, None, false));
    }
    for terrain in Terrain::ALL.into_iter().filter(|t| *t != Terrain::Water) {
        cases.push((format!("Bare{terrain:?}"), None, terrain, None, false));
    }
    for (id, shore) in [
        ("WaterNear", Shore::Near),
        ("WaterDistant", Shore::InSight),
        ("WaterOpen", Shore::OutOfSight),
    ] {
        cases.push((id.to_owned(), None, Terrain::Water, Some(shore), false));
    }
    for sp in [Species::AppleBlossom, Species::CherryBlossom] {
        cases.push((format!("Town{sp:?}"), Some(sp), Terrain::Town, None, false));
    }
    for sp in [Species::Blackberry, Species::Ivy] {
        cases.push((
            format!("{sp:?}Fruit"),
            Some(sp),
            Terrain::Meadow,
            None,
            true,
        ));
    }
    for (id, species, terrain, shore, fruiting) in cases {
        let ctx = egui::Context::default();
        ctx.tessellation_options_mut(|options| options.prerasterized_discs = false);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
        let horizon = H as f32 * 0.56;
        let clock = Clock {
            tick: TICKS_PER_DAY / 2,
        };
        let (air, _) =
            Air::new(clock.light(), clock.time_of_day(), clock.sun_elevation()).snapped();
        let patch = species.map(|species| FlowerPatch {
            species,
            density: 0.85,
            pollen_ratio: 0.5,
            nectar: 50.0,
            max_nectar: 50.0,
            pollen: 50.0,
            max_pollen: 50.0,
            color: species.color(),
            regrowing: false,
            forced_bloom: true,
        });
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx();
                let painter = Painter::new(
                    ctx.clone(),
                    egui::LayerId::new(egui::Order::Middle, egui::Id::new("gallery")),
                    rect,
                );
                draw_sky(&painter, rect, horizon, &clock, 0.0, 23, 0.0);
                let scene = build_scene(
                    ctx,
                    rect,
                    horizon,
                    &air,
                    23,
                    Some(terrain),
                    patch.as_ref(),
                    !fruiting,
                    fruiting,
                    shore,
                    ground_material(terrain),
                    None,
                );
                painter.extend(scene.back);
                painter.extend(scene.front);
                draw_vignette(&painter, rect, &air);
            },
        );
        let pixels = raster(ctx.tessellate(output.shapes, 1.0));
        assert!(pixels.iter().any(|&p| p > 100), "{id} rendered blank");
        let mut file = std::fs::File::create(out.join(format!("{id}.ppm"))).unwrap();
        write!(file, "P6\n{W} {H}\n255\n").unwrap();
        file.write_all(&pixels).unwrap();
        println!("Exported {id}");
    }
}

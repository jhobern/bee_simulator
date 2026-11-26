# Reviewed forage artwork

These are runtime assets, not gallery screenshots. The GUI draws their
transparent botanical geometry over its animated native sky and ground, uses
their flower-local bee landing sites, and keeps weather, insects and foreground
occlusion live. No gallery directory, Python interpreter, SVG rasterizer or
network request is needed to play.

## Sources

The offline compiler reuses the reviewed renderer functions without modifying
historical artwork or review choices:

| Family | Final source |
| --- | --- |
| Blue gum | r17, `blue_gum_study.py` |
| Other trees / banksia | r18 / r19, `blue_gum_study.py` |
| Tea-tree, gorse, prickly box | r20, `forage_proposals.py` |
| Blackberry / ivy | r24 `rooted_blackberry_study.py` / r22 `light_bramble_ivy_study.py` |
| Clover, wildflowers, flatweed | r25, `meadow_crop_study.py` |
| Poppy, tulip | r26, `crop_structure_study.py` |
| Lavender, canola | r35, `crop_bloom_study.py` |
| Town front gardens, apartment courtyard, square | retained r32 `town_correction_study.py` |
| Terrace / garden gateways | r36 `town_detail_study.py` / r37 `town_sky_study.py` |

Flowering, fruiting blackberry/ivy, and dormant renderings share the same
geometry. BareTown always uses a flowerless state. Water (including the rejected
r38 proposals) and unreviewed bare habitats retain their original renderer.
Town/species combinations not represented in the town review retain the
existing species-aware garden rather than substituting a different resource.

## Stable compositions and lighting

`src/gui/forage/reviewed.rs` uses a versioned fixed-width integer mix of the
saved world seed and signed tile coordinates. There is no dependence on the
session RNG, traversal order, current season or randomized hashes. Original
explicit woodland-B, poppy-A and tulip-B choices keep their layout lineage.
New comparison sets retain their approved alternatives; cleared accidental
proposal clicks are not resurrected. The arch has a modest extra weight, not
an invented saved vote. The selector is intentionally not a runtime reader of
the private review log.

The source palette carries the approved local shading. Lighting is adjusted
relative to that daylight palette through the game's `Air`, avoiding double
lighting; silhouettes and perches never move with lighting. Fine local
highlights remain baked rather than moving independently with the sun.

## Rebuilding and validation

From the repository root, using the existing gallery-tool environment:

```sh
PYTHONDONTWRITEBYTECODE=1 target/forage-tools/bin/python tools/bake_forage_art.py --jobs 2
cargo fmt --all
cargo test --release --no-default-features --features gui --lib gui::forage
```

Completed files are reused. `--scene NAME --force` explicitly rebuilds one
family; rerun without `--scene` to refresh the catalogue and manifest. Each
worker handles only one composition to release Cairo's large temporary
allocations. Historical gallery files are never overwritten.

The `FGA2` zlib payload contains dimensions, a shared RGB palette, per-state
normalized perches, dormant indexed pixels and lossless alpha, then XOR
seasonal differences. At runtime only two decoded compositions are retained;
the existing eight-entry scene cache owns lit GPU textures. Warm frames reuse
meshes and textures, without decoding, uploading or rasterizing artwork.
Each source is 1600×900, with filtered/mipmapped display at smaller sizes.
The 49 bundled compositions occupy about 21.55 MB compressed. Validation at
800×450 measured 5–20 ms cold and 0–1 ms warm CPU frames on the development
machine (not a GPU benchmark). Native release and WebAssembly builds are
validated; larger windows scale the same textures rather than invoking a
higher-resolution runtime rasterizer.

To capture **actual app forage frames**, including seasonal state, native
visitors, title, texture uploads and cache behavior:

```sh
cargo test --release --no-default-features --features gui --lib \
  export_reviewed_runtime -- --ignored --nocapture
```

Captures are written to `target/forage-runtime/*.ppm`, never to review images.
`FORAGE_SCREENSHOTS=Lavender,City-1` limits a run to named cases. The separate
`export_forage_gallery` remains the historical native-art reference exporter.

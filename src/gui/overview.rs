//! A cached, low-resolution raster of the overworld for the zoomed-out view.
//!
//! When the player pulls right back to frame the whole island the hexes shrink
//! below a pixel, so drawing every one of the map's millions of tiles as its
//! own shape each frame is wasted effort you can't even see. Instead we
//! rasterise the map — terrain colour, dimmed where it is still unexplored —
//! into a single texture and simply blit that one quad each frame.
//!
//! The raster is kept up to date a row at a time. The world stamps each of its
//! rows when something the map can see changes there (see
//! [`World::row_epoch`]), and only the texel rows holding a changed world row
//! are re-coloured and uploaded. Fog-of-war progress therefore shows through
//! within a frame of a bee making it, while a quiet frame costs nothing and no
//! frame pays to re-rasterise ground that has not moved.

use egui::{
    ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions, TextureWrapMode,
};

use super::palette::{OCEAN, lerp, shadowed};
use super::terrain;
use super::terrain::GroundStyle;
use crate::sim::hex;
use crate::sim::time::Month;
use crate::sim::world::World;

/// Texel rows re-coloured and uploaded in one refresh. A day's turn of the
/// seasons can change thousands of rows at once, and repainting the lot in the
/// frame that noticed would be the hitch this is here to prevent. At this rate
/// the whole of Tasmania is caught up within a second while no single frame
/// pays more than a few milliseconds for it.
///
/// Rows are taken in rotation from wherever the last refresh stopped, so a
/// corner of the map under constant change cannot starve the rest.
const BAND_ROWS: usize = 128;

/// A cached texture holding a one-texel-per-tile picture of the whole map. On a
/// map small enough to fit a single GPU texture (every real map does) this is
/// pixel-for-tile exact; only a hypothetical map larger than the backend's
/// maximum texture side is downsampled by `ds`.
pub struct MapOverview {
    handle: Option<TextureHandle>,
    /// World dimensions the current texture was built for.
    dims: (i32, i32),
    /// Tiles per texel (1 unless the map exceeds the max texture size).
    ds: i32,
    /// World-space extent the texture covers, so `[0, span]` maps onto UV
    /// `[0, 1]` once the caller offsets by half a cell (see [`Self::texture`]).
    span: (f32, f32),
    /// The stamp each *world* row carried when the texel covering it was last
    /// coloured, one entry per row of the map. A row whose stamp has not moved
    /// cannot look different, so it is not re-read and not re-uploaded.
    seen: Vec<u64>,
    /// Calendar month at the last rebuild, so the bloom tint re-bakes promptly
    /// when the season turns rather than waiting for a row to change.
    built_month: Option<Month>,
    /// Ground style the raster's texels were coloured with, so switching
    /// between terrain colour and the height tint repaints the whole island.
    ///
    /// The raster caches colour, not tiles, so without this a style change
    /// would not show until a new month or a newly explored row happened to
    /// dirty it.
    built_style: Option<GroundStyle>,
    /// World row the next search for changed rows starts at, so the work is
    /// shared round the map rather than always restarting at the top.
    cursor: i32,
}

impl Default for MapOverview {
    fn default() -> Self {
        Self::new()
    }
}

impl MapOverview {
    pub fn new() -> Self {
        Self {
            handle: None,
            dims: (0, 0),
            ds: 1,
            span: (0.0, 0.0),
            seen: Vec::new(),
            built_month: None,
            built_style: None,
            cursor: 0,
        }
    }

    /// The texture to blit and the *world-space* span it covers, rasterising or
    /// refreshing it first if it is stale. One texel per hex, laid out on the
    /// hex grid's own world space (columns [`hex::COL_STEP`] apart, rows a full
    /// unit), so the quad drops onto the same ground the individual hexes cover
    /// and the switch at the overview threshold doesn't shift the island.
    pub fn texture(
        &mut self,
        ctx: &Context,
        world: &World,
        style: GroundStyle,
        month: Month,
    ) -> (TextureId, (f32, f32)) {
        let max_side = ctx.input(|i| i.max_texture_side) as i32;
        let ds = ((world.w.max(world.h) + max_side - 1) / max_side.max(1)).max(1);
        // A new map, a different downsample, or a new month repaints every
        // texel; anything else is a matter of rows.
        if self.handle.is_none()
            || self.dims != (world.w, world.h)
            || self.ds != ds
            || self.built_month != Some(month)
            || self.built_style != Some(style)
        {
            self.rebuild(ctx, world, ds, style, month);
        } else {
            self.patch(world, style, month);
        }
        // `rebuild` always leaves `handle` populated.
        (self.handle.as_ref().unwrap().id(), self.span)
    }

    /// Re-colour and re-upload only the texel rows holding a world row that
    /// has changed since the last look.
    ///
    /// Changed rows come in runs — a bee's flight lifts the fog over a few
    /// neighbouring rows at once — so adjacent dirty rows are uploaded as one
    /// block rather than one call apiece.
    fn patch(&mut self, world: &World, style: GroundStyle, month: Month) {
        let ds = self.ds;
        let (cw, ch) = self.grid(world, ds);
        let runs = self.dirty_runs(world, ds, ch);
        let Some(handle) = self.handle.as_mut() else {
            return;
        };
        for (top, rows) in runs {
            let mut pixels = Vec::with_capacity((cw * rows) as usize);
            for cy in top..top + rows {
                for cx in 0..cw {
                    pixels.push(texel(world, style, month, cx * ds, cy * ds));
                }
            }
            let image = ColorImage::new([cw as usize, rows as usize], pixels);
            handle.set_partial([0, top as usize], image, OPTIONS);
        }
    }

    /// The runs of texel rows needing re-colouring, as `(top, rows)` — and, as
    /// a side effect, the point at which those world rows are recorded as
    /// seen. One texel covers `ds × ds` tiles, so world row `y` lives in texel
    /// row `y / ds`.
    fn dirty_runs(&mut self, world: &World, ds: i32, ch: i32) -> Vec<(i32, i32)> {
        let h = world.h;
        if h <= 0 {
            return Vec::new();
        }
        let mut dirty: Vec<i32> = Vec::new();
        let start = self.cursor.rem_euclid(h);
        for k in 0..h {
            if dirty.len() >= BAND_ROWS {
                break;
            }
            let y = (start + k) % h;
            self.cursor = (y + 1) % h;
            if self.seen[y as usize] == world.row_epoch(y) {
                continue;
            }
            let cy = (y / ds).min(ch - 1);
            // Colouring a texel row reads every world row under it as it
            // stands now, so all of them count as seen.
            for yy in cy * ds..((cy + 1) * ds).min(h) {
                self.seen[yy as usize] = world.row_epoch(yy);
            }
            dirty.push(cy);
        }
        dirty.sort_unstable();
        dirty.dedup();
        // Adjacent rows upload as one block: a bee's flight lifts the fog over
        // several neighbouring rows at once.
        let mut runs: Vec<(i32, i32)> = Vec::new();
        for cy in dirty {
            match runs.last_mut() {
                Some(last) if last.0 + last.1 == cy => last.1 += 1,
                _ => runs.push((cy, 1)),
            }
        }
        runs
    }

    /// The texture's size in texels for a world at downsample `ds`.
    fn grid(&self, world: &World, ds: i32) -> (i32, i32) {
        (
            ((world.w + ds - 1) / ds).max(1),
            ((world.h + ds - 1) / ds).max(1),
        )
    }

    fn rebuild(&mut self, ctx: &Context, world: &World, ds: i32, style: GroundStyle, month: Month) {
        let (cw, ch) = self.grid(world, ds);
        let mut pixels = Vec::with_capacity((cw * ch) as usize);
        for cy in 0..ch {
            for cx in 0..cw {
                pixels.push(texel(world, style, month, cx * ds, cy * ds));
            }
        }
        let image = ColorImage::new([cw as usize, ch as usize], pixels);
        let same = self.dims == (world.w, world.h) && self.ds == ds;
        match &mut self.handle {
            Some(h) if same => h.set(image, OPTIONS),
            _ => self.handle = Some(ctx.load_texture("overworld-overview", image, OPTIONS)),
        }
        self.dims = (world.w, world.h);
        self.ds = ds;
        self.span = ((cw * ds) as f32 * hex::COL_STEP, (ch * ds) as f32);
        self.seen.clear();
        self.seen.extend((0..world.h).map(|y| world.row_epoch(y)));
        self.built_month = Some(month);
        self.built_style = Some(style);
    }
}

/// Crisp per-tile squares when magnified (so the switch from hexes is
/// seamless), smoothed when minified right down to the whole island.
///
/// Mipmaps matter here: the raster is over a thousand texels across but the
/// whole island may sit in a few hundred pixels, and plain linear minification
/// then point-samples a sparse scattering of texels — thin features like rivers
/// and headlands flicker in and out and the coast crawls as you pan. Mipmapping
/// averages the ground each pixel really covers instead, so zooming out loses
/// *scale* rather than detail.
const OPTIONS: TextureOptions = TextureOptions {
    magnification: TextureFilter::Nearest,
    minification: TextureFilter::Linear,
    wrap_mode: TextureWrapMode::ClampToEdge,
    mipmap_mode: Some(TextureFilter::Linear),
};

/// The colour of the texel standing for the tile at `(x, y)`.
///
/// On-map ground keeps its terrain even when zoomed right out: explored tiles
/// show full colour (tinted where forage is in blossom this month), and
/// unexplored ones read as dark fog-of-war — exactly like the close-up hex view
/// — so the island's shape stays visible instead of dissolving into sea at the
/// overview threshold. Only genuine off-map space (beyond the world edge) is
/// water. Coloured by the same ramp the hexes use — terrain and height together
/// — or the island would change palette at the moment it stopped being drawn as
/// hexes.
fn texel(world: &World, style: GroundStyle, month: Month, x: i32, y: i32) -> egui::Color32 {
    world
        .get(x, y)
        .map(|t| {
            let base =
                terrain::ground(style, t.terrain, t.elevation, terrain::jitter(x, y, 0x5EED));
            if !world.explored(x, y) {
                shadowed(base)
            } else if let Some(f) = world.flowers(x, y).filter(|f| f.in_bloom(month)) {
                let (r, g, b) = f.species.color();
                lerp(base, egui::Color32::from_rgb(r, g, b), 0.32)
            } else {
                base
            }
        })
        .unwrap_or(OCEAN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::App;
    use crate::sim::MapKind;

    /// Build (or refresh) the raster inside a headless egui frame, optionally
    /// pretending the backend can only manage a small texture so the
    /// downsampling path is exercised.
    fn draw(ctx: &Context, o: &mut MapOverview, world: &World, month: Month, max_side: usize) {
        draw_styled(ctx, o, world, GroundStyle::Natural, month, max_side);
    }

    /// As [`draw`], with the ground style under the caller's hand.
    fn draw_styled(
        ctx: &Context,
        o: &mut MapOverview,
        world: &World,
        style: GroundStyle,
        month: Month,
        max_side: usize,
    ) {
        let input = egui::RawInput {
            max_texture_side: Some(max_side),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            o.texture(ui.ctx(), world, style, month);
        });
    }

    #[test]
    fn only_the_rows_that_changed_are_uploaded() {
        // The point of the whole exercise: re-rasterising and re-uploading
        // every texel of Tasmania for a few lifted hexes of fog was a 120 ms
        // hitch every game-hour and a half.
        let mut app = App::with_seed_map(4, MapKind::Procedural { w: 60, h: 40 });
        let ctx = Context::default();
        let month = app.clock.month();
        let mut o = MapOverview::new();
        draw(&ctx, &mut o, &app.world, month, 2048);
        assert!(
            o.dirty_runs(&app.world, o.ds, 40).is_empty(),
            "a freshly built raster should have nothing owing"
        );

        app.world.reveal(3, 11);
        app.world.reveal(4, 11);
        app.world.reveal(9, 12);
        assert_eq!(
            o.dirty_runs(&app.world, o.ds, 40),
            vec![(11, 2)],
            "two adjacent dirty rows should upload as one block"
        );
        assert!(
            o.dirty_runs(&app.world, o.ds, 40).is_empty(),
            "the same change was reported twice"
        );
    }

    #[test]
    fn a_downsampled_raster_dirties_the_texel_the_tile_falls_in() {
        // One texel covers `ds × ds` tiles on a map too big for the backend's
        // largest texture, so a changed world row dirties row `y / ds` — get
        // that wrong and the wrong band of the island gets repainted.
        let mut app = App::with_seed_map(4, MapKind::Procedural { w: 120, h: 120 });
        let ctx = Context::default();
        let month = app.clock.month();
        let mut o = MapOverview::new();
        // Built at `ds = 2` directly: a backend whose largest texture is
        // smaller than this map is also one too small for egui's own font
        // atlas, so the downsample is better asked for than contrived.
        o.rebuild(&ctx, &app.world, 2, GroundStyle::Natural, month);
        assert_eq!(o.ds, 2, "this world should be downsampled two to one");

        app.world.reveal(5, 7);
        assert_eq!(o.dirty_runs(&app.world, o.ds, 60), vec![(3, 1)]);
        // Both tiles of one texel row, and the row below: still one block.
        app.world.reveal(5, 8);
        app.world.reveal(6, 9);
        app.world.reveal(6, 10);
        assert_eq!(o.dirty_runs(&app.world, o.ds, 60), vec![(4, 2)]);
    }

    #[test]
    fn a_map_wide_change_is_uploaded_over_several_frames() {
        // A day's turn of the seasons can change thousands of rows at once.
        // Each is a real change, but repainting the island in the frame that
        // noticed is the hitch this cache exists to avoid, so the catch-up is
        // bounded — and it finishes.
        let mut app = App::with_seed_map(4, MapKind::Procedural { w: 400, h: 400 });
        let ctx = Context::default();
        let month = app.clock.month();
        let mut o = MapOverview::new();
        draw(&ctx, &mut o, &app.world, month, 2048);
        for y in 0..app.world.h {
            for x in 0..app.world.w {
                app.world.reveal(x, y);
            }
        }
        let mut frames = 0;
        loop {
            let runs = o.dirty_runs(&app.world, o.ds, 400);
            if runs.is_empty() {
                break;
            }
            let rows: i32 = runs.iter().map(|&(_, n)| n).sum();
            assert!(
                rows as usize <= BAND_ROWS,
                "one frame repainted {rows} rows at once"
            );
            frames += 1;
            assert!(frames < 20, "the raster never caught up");
        }
        assert!(frames > 1, "the whole island was repainted in one frame");
    }

    /// Switching the ground style repaints the island at once.
    ///
    /// The raster caches colour rather than tiles, and a render setting
    /// changing does not stamp any world row, so without the style in the
    /// cache key the zoomed-out map would go on showing the old style until
    /// something unrelated dirtied it.
    #[test]
    fn a_new_ground_style_repaints_the_whole_raster() {
        let app = App::with_seed_map(4, MapKind::Procedural { w: 60, h: 40 });
        let ctx = Context::default();
        let mut o = MapOverview::new();
        draw_styled(
            &ctx,
            &mut o,
            &app.world,
            GroundStyle::Natural,
            Month::January,
            2048,
        );
        let natural = texel(&app.world, GroundStyle::Natural, Month::January, 10, 10);

        draw_styled(
            &ctx,
            &mut o,
            &app.world,
            GroundStyle::Hypsometric,
            Month::January,
            2048,
        );
        assert_eq!(o.built_style, Some(GroundStyle::Hypsometric));
        assert!(
            o.dirty_runs(&app.world, o.ds, 40).is_empty(),
            "the full repaint should have left every row seen"
        );
        // And the two styles really do colour this map differently, or the
        // test above proves nothing.
        assert_ne!(
            natural,
            texel(&app.world, GroundStyle::Hypsometric, Month::January, 10, 10),
        );
    }

    #[test]
    fn a_new_month_repaints_the_whole_raster() {
        // Nothing stamps a row when the calendar turns, so the month is still
        // watched in its own right.
        let app = App::with_seed_map(4, MapKind::Procedural { w: 60, h: 40 });
        let ctx = Context::default();
        let mut o = MapOverview::new();
        draw(&ctx, &mut o, &app.world, Month::January, 2048);
        draw(&ctx, &mut o, &app.world, Month::February, 2048);
        assert_eq!(o.built_month, Some(Month::February));
        assert!(
            o.dirty_runs(&app.world, o.ds, 40).is_empty(),
            "the full repaint should have left every row seen"
        );
    }
}

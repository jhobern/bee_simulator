//! A cached, low-resolution raster of the overworld for the zoomed-out view.
//!
//! When the player pulls right back to frame the whole island the hexes shrink
//! below a pixel, so drawing every one of the map's millions of tiles as its
//! own shape each frame is wasted effort you can't even see. Instead we
//! rasterise the map — terrain colour, dimmed where it is still unexplored —
//! into a single texture and simply blit that one quad each frame. The raster
//! is rebuilt only occasionally (and only while it is actually on screen), so
//! fog-of-war progress still shows through without the per-frame cost.

use egui::{
    ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions, TextureWrapMode,
};

use super::palette::{OCEAN, lerp, shadowed};
use super::terrain;
use crate::sim::hex;
use crate::sim::time::Month;
use crate::sim::world::World;

/// While the overview is on screen, re-rasterise it at most this often (in sim
/// ticks) so newly explored ground fades in without rebuilding every frame.
const REFRESH_TICKS: u64 = 120;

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
    /// Sim tick at the last rebuild, for staleness.
    built_tick: u64,
    /// Calendar month at the last rebuild, so the bloom tint re-bakes promptly
    /// when the season turns rather than waiting out the tick refresh window.
    built_month: Option<Month>,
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
            built_tick: 0,
            built_month: None,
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
        tick: u64,
        month: Month,
    ) -> (TextureId, (f32, f32)) {
        let max_side = ctx.input(|i| i.max_texture_side) as i32;
        let ds = ((world.w.max(world.h) + max_side - 1) / max_side.max(1)).max(1);
        let stale = self.handle.is_none()
            || self.dims != (world.w, world.h)
            || self.ds != ds
            || self.built_month != Some(month)
            || tick.saturating_sub(self.built_tick) >= REFRESH_TICKS;
        if stale {
            self.rebuild(ctx, world, ds, tick, month);
        }
        // `rebuild` always leaves `handle` populated.
        (self.handle.as_ref().unwrap().id(), self.span)
    }

    fn rebuild(&mut self, ctx: &Context, world: &World, ds: i32, tick: u64, month: Month) {
        let cw = ((world.w + ds - 1) / ds).max(1);
        let ch = ((world.h + ds - 1) / ds).max(1);
        let mut pixels = Vec::with_capacity((cw * ch) as usize);
        for cy in 0..ch {
            for cx in 0..cw {
                let (x, y) = (cx * ds, cy * ds);
                let col = world
                    .get(x, y)
                    .map(|t| {
                        // On-map ground keeps its terrain even when zoomed right
                        // out: explored tiles show full colour (tinted pink where
                        // forage is in blossom this month), and unexplored ones
                        // read as dark fog-of-war — exactly like the close-up hex
                        // view — so the island's shape stays visible instead of
                        // dissolving into sea at the overview threshold. Only
                        // genuine off-map space (beyond the world edge) is water.
                        // Coloured by the same ramp the hexes use — terrain and
                        // height together — or the island would change palette
                        // at the moment it stopped being drawn as hexes.
                        let base =
                            terrain::ground(t.terrain, t.elevation, terrain::jitter(x, y, 0x5EED));
                        if !t.explored {
                            shadowed(base)
                        } else if let Some(f) = world.flowers(x, y).filter(|f| f.in_bloom(month)) {
                            let (r, g, b) = f.species.color();
                            lerp(base, egui::Color32::from_rgb(r, g, b), 0.32)
                        } else {
                            base
                        }
                    })
                    .unwrap_or(OCEAN);
                pixels.push(col);
            }
        }
        let image = ColorImage::new([cw as usize, ch as usize], pixels);
        // Crisp per-tile squares when magnified (so the switch from hexes is
        // seamless), smoothed when minified right down to the whole island.
        //
        // Mipmaps matter here: the raster is over a thousand texels across but
        // the whole island may sit in a few hundred pixels, and plain linear
        // minification then point-samples a sparse scattering of texels — thin
        // features like rivers and headlands flicker in and out and the coast
        // crawls as you pan. Mipmapping averages the ground each pixel really
        // covers instead, so zooming out loses *scale* rather than detail.
        let opts = TextureOptions {
            magnification: TextureFilter::Nearest,
            minification: TextureFilter::Linear,
            wrap_mode: TextureWrapMode::ClampToEdge,
            mipmap_mode: Some(TextureFilter::Linear),
        };
        let same = self.dims == (world.w, world.h) && self.ds == ds;
        match &mut self.handle {
            Some(h) if same => h.set(image, opts),
            _ => self.handle = Some(ctx.load_texture("overworld-overview", image, opts)),
        }
        self.dims = (world.w, world.h);
        self.ds = ds;
        self.span = ((cw * ds) as f32 * hex::COL_STEP, (ch * ds) as f32);
        self.built_tick = tick;
        self.built_month = Some(month);
    }
}

//! A small bounded cache for geometry that does not change every frame.
//!
//! Most of what the three big views draw is not animated. The comb only looks
//! different once a bee has actually done something to a cell; the far-out
//! overworld only looks different once the map summary has been re-derived or
//! the sun has moved; the forage scene's hills, ground, plants and foreground
//! only look different when the tile or the hour does. All three were being
//! rebuilt from nothing sixty times a second anyway.
//!
//! The shape of the answer is the same in all three cases, so it is written
//! once here: a key that is **exactly** everything the drawing read, and a
//! handful of built results held against it.
//!
//! Two rules, both of which exist because the failure modes are so lopsided:
//!
//! * **A key must name every input.** Missing one shows up as a view that
//!   silently stops updating, which reads to a player as the game having
//!   frozen. Missing nothing shows up as a rebuild that was not needed, which
//!   reads as nothing at all. So where there is a doubt, the input goes in the
//!   key — and where a thing is animated, it is not cached in the first place.
//! * **The cache is bounded.** A key that happens to include a continuously
//!   varying quantity would otherwise grow it without limit; the bound turns
//!   that from a leak into a miss.

use std::sync::Arc;

/// How many built results one cache holds.
///
/// Sized for what the views actually ask for across consecutive frames: the
/// comb draws one frame of one hive (two in the split view, which shows a
/// parent frame beside a nucleus one), the overworld draws one camera, the
/// forage scene one tile. The spare room is for flicking between frames of a
/// box, which is the one interaction that cycles keys quickly.
pub const CAPACITY: usize = 8;

/// A bounded most-recently-used cache of built geometry.
///
/// Lives in egui's per-frame data store rather than in the app, so the views
/// that use it keep their existing signatures; see the `ui.data_mut` calls at
/// the top of each.
pub struct Cache<K, V> {
    /// Most recently used last, so eviction is from the front. At this
    /// capacity a linear scan beats anything with a map in it.
    entries: Vec<(K, Arc<V>)>,
    /// Misses since this cache was created — i.e. how many times the thing was
    /// actually built. Only the geometry diagnostic and the cache's own tests
    /// read it, and it is the one honest way to ask "did that rebuild?".
    builds: usize,
    /// Hits, for the same reason.
    hits: usize,
}

impl<K, V> Default for Cache<K, V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            builds: 0,
            hits: 0,
        }
    }
}

/// Needed because the cache is held in egui's data store, which requires
/// `Clone`. Cloning shares the built geometry rather than copying it.
impl<K: Clone, V> Clone for Cache<K, V> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            builds: self.builds,
            hits: self.hits,
        }
    }
}

impl<K: Eq + Clone, V> Cache<K, V> {
    /// The geometry for `key`, building it with `build` if it is not held.
    ///
    /// The result is shared, not copied: a hit costs a comparison of the key
    /// and a reference count.
    pub fn get_or_build(&mut self, key: &K, build: impl FnOnce() -> V) -> Arc<V> {
        if let Some(i) = self.entries.iter().position(|(k, _)| k == key) {
            self.hits += 1;
            // Freshen it, so the bound evicts what is really least used rather
            // than whatever happens to be oldest.
            let e = self.entries.remove(i);
            let v = Arc::clone(&e.1);
            self.entries.push(e);
            return v;
        }
        self.builds += 1;
        let v = Arc::new(build());
        if self.entries.len() >= CAPACITY {
            self.entries.remove(0);
        }
        self.entries.push((key.clone(), Arc::clone(&v)));
        v
    }

    /// How many times this cache has had to build, and how many times it has
    /// not.
    pub fn stats(&self) -> (usize, usize) {
        (self.builds, self.hits)
    }

    /// How many results are held. Bounded by [`CAPACITY`].
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Quantise a float for use in a cache key, to `step`.
///
/// Returns an integer so that the key compares exactly — two floats that are
/// "nearly equal" are not a cache hit unless they round to the same step, and
/// `NaN` would never equal itself.
///
/// **The caller must then draw at the quantised value**, not at the one it
/// started with, or the cached geometry is not what the view would have drawn.
/// That is the whole reason this returns the step index rather than a rounded
/// float: it is awkward to use it as a key without also using it as the value.
pub fn quantise(v: f32, step: f32) -> i32 {
    (v / step).round() as i32
}

/// The value [`quantise`] stands for.
pub fn dequantise(q: i32, step: f32) -> f32 {
    q as f32 * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_key_is_built_once() {
        let mut c: Cache<u32, u32> = Cache::default();
        assert_eq!(*c.get_or_build(&1, || 10), 10);
        assert_eq!(*c.get_or_build(&1, || 99), 10, "it rebuilt");
        assert_eq!(c.stats(), (1, 1));
    }

    #[test]
    fn a_new_key_rebuilds() {
        let mut c: Cache<u32, u32> = Cache::default();
        c.get_or_build(&1, || 10);
        c.get_or_build(&2, || 20);
        assert_eq!(c.stats(), (2, 0));
    }

    /// Cycling through more keys than the cache holds keeps it at the bound,
    /// and the least recently used is the one that goes.
    #[test]
    fn the_cache_stays_bounded() {
        let mut c: Cache<u32, u32> = Cache::default();
        for k in 0..100 {
            c.get_or_build(&k, || k);
        }
        assert_eq!(c.len(), CAPACITY);
        assert_eq!(c.stats(), (100, 0));
        // The last `CAPACITY` keys are the ones still held.
        for k in (100 - CAPACITY as u32)..100 {
            c.get_or_build(&k, || panic!("key {k} should still be held"));
        }
        assert_eq!(c.len(), CAPACITY);
    }

    /// A key that is read again moves to the back of the eviction queue, so a
    /// view flicking between two frames does not evict either of them.
    #[test]
    fn reading_a_key_freshens_it() {
        let mut c: Cache<u32, u32> = Cache::default();
        for k in 0..CAPACITY as u32 {
            c.get_or_build(&k, || k);
        }
        c.get_or_build(&0, || panic!("0 should still be held"));
        // Pushing one more now evicts 1, not the freshened 0.
        c.get_or_build(&100, || 100);
        c.get_or_build(&0, || panic!("0 should have survived"));
    }

    #[test]
    fn quantising_round_trips_to_the_step() {
        for (v, step) in [(13.74_f32, 0.25_f32), (-2.1, 0.5), (0.0, 1.0 / 64.0)] {
            let q = dequantise(quantise(v, step), step);
            assert!((q - v).abs() <= step * 0.5 + 1e-6, "{v} -> {q}");
        }
    }
}

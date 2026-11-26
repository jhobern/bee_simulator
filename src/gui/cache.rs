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

/// One held result.
struct Entry<K, V> {
    key: K,
    value: Arc<V>,
    /// Whether this entry has been checked against a fresh build. See
    /// [`Cache::get_or_build`]; always `true` in a release build, where no
    /// checking happens.
    checked: bool,
}

/// Needed because the cache is held in egui's data store, which requires
/// `Clone`. A derived `Clone` would want `V: Clone`, which a mesh is but need
/// not be: the point of the `Arc` is that a clone shares the built geometry.
impl<K: Clone, V> Clone for Entry<K, V> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            value: Arc::clone(&self.value),
            checked: self.checked,
        }
    }
}

/// A mesh's geometry as one number: how many vertices and indices, where the
/// vertices are and what colour they are. Two meshes with the same digest draw
/// the same picture.
///
/// This is what a cache hit is checked against in a debug build, and what the
/// caches' equivalence tests compare, so it has to cover everything a player
/// could see — position, colour and texture coordinates. The forage owner
/// separately hashes texture contents, not allocation-dependent GPU IDs.
pub fn mesh_digest(m: &egui::epaint::Mesh) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(m.vertices.len() as u64);
    mix(m.indices.len() as u64);
    for v in &m.vertices {
        mix(v.pos.x.to_bits() as u64);
        mix(v.pos.y.to_bits() as u64);
        mix(v.uv.x.to_bits() as u64);
        mix(v.uv.y.to_bits() as u64);
        mix(v
            .color
            .to_array()
            .iter()
            .fold(0u64, |a, &c| a << 8 | c as u64));
    }
    for i in &m.indices {
        mix(*i as u64);
    }
    h
}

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
    entries: Vec<Entry<K, V>>,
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
    ///
    /// `digest` boils a built result down to a number that two results agree
    /// on exactly when they draw the same picture. **In a debug build, the
    /// first hit on each held entry rebuilds and compares digests**, so a key
    /// that has left out one of its inputs is caught by a `debug_assert` in
    /// the test suite rather than by a player looking at a view that has
    /// stopped updating. The check is once per entry, not once per hit: a
    /// missing input shows up the first time the thing it was supposed to name
    /// changes, which is the first hit after that change, and paying for it on
    /// every hit would make a debug run of the GUI tests slower than the
    /// uncached code it replaced. Nothing of this survives `--release`, where
    /// a hit is a key comparison and a reference count and nothing else.
    ///
    /// Checking builds are deliberately **not** counted in `builds`: that
    /// counter answers "did the view have to rebuild this frame?", which the
    /// diagnostic and the cache tests read, and a debug-only check must not
    /// change its answer.
    pub fn get_or_build(
        &mut self,
        key: &K,
        build: impl Fn() -> V,
        digest: impl Fn(&V) -> u64,
    ) -> Arc<V> {
        if let Some(i) = self.entries.iter().position(|e| &e.key == key) {
            self.hits += 1;
            // Freshen it, so the bound evicts what is really least used rather
            // than whatever happens to be oldest.
            let mut e = self.entries.remove(i);
            if cfg!(debug_assertions) && !e.checked {
                debug_assert_eq!(
                    digest(&e.value),
                    digest(&build()),
                    "a cache hit is not what a fresh build would have produced: \
                     the key has left out one of the drawing's inputs"
                );
                e.checked = true;
            }
            let v = Arc::clone(&e.value);
            self.entries.push(e);
            return v;
        }
        self.builds += 1;
        let v = Arc::new(build());
        if self.entries.len() >= CAPACITY {
            self.entries.remove(0);
        }
        self.entries.push(Entry {
            key: key.clone(),
            value: Arc::clone(&v),
            checked: false,
        });
        v
    }

    /// How many times this cache has had to build, and how many times it has
    /// not.
    ///
    /// Only the tests and the standing geometry diagnostic ask; the views
    /// themselves have no use for it.
    #[cfg(test)]
    pub fn stats(&self) -> (usize, usize) {
        (self.builds, self.hits)
    }

    /// How many results are held. Bounded by [`CAPACITY`].
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The most recently used result, for a test that wants to look at what a
    /// view was actually handed rather than at the shapes it ended up drawing.
    #[cfg(test)]
    pub fn most_recent(&self) -> Option<Arc<V>> {
        self.entries.last().map(|e| Arc::clone(&e.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell as StdCell;

    /// The identity digest, for a cache of plain numbers.
    fn id(v: &u32) -> u64 {
        *v as u64
    }

    /// A build that counts how many times it was asked, so a test can tell a
    /// real build from the debug-only checking rebuild — which the cache's own
    /// `builds` counter deliberately does not show.
    fn counting(calls: &StdCell<usize>, v: u32) -> impl Fn() -> u32 + '_ {
        move || {
            calls.set(calls.get() + 1);
            v
        }
    }

    #[test]
    fn the_same_key_is_built_once() {
        let mut c: Cache<u32, u32> = Cache::default();
        assert_eq!(*c.get_or_build(&1, || 10, id), 10);
        assert_eq!(*c.get_or_build(&1, || 10, id), 10, "it rebuilt");
        assert_eq!(c.stats(), (1, 1));
    }

    #[test]
    fn a_new_key_rebuilds() {
        let mut c: Cache<u32, u32> = Cache::default();
        c.get_or_build(&1, || 10, id);
        c.get_or_build(&2, || 20, id);
        assert_eq!(c.stats(), (2, 0));
    }

    /// A debug build checks each held entry against a fresh build **once**, so
    /// a key that has left an input out is caught in the test suite. A release
    /// build never checks at all. Either way the check is invisible in
    /// `builds`, and it never happens twice for the same entry.
    #[test]
    fn a_hit_is_checked_against_a_fresh_build_once() {
        let calls = StdCell::new(0);
        let mut c: Cache<u32, u32> = Cache::default();
        c.get_or_build(&1, counting(&calls, 10), id);
        assert_eq!(calls.get(), 1, "the first ask must build");
        c.get_or_build(&1, counting(&calls, 10), id);
        let after_check = if cfg!(debug_assertions) { 2 } else { 1 };
        assert_eq!(calls.get(), after_check, "the first hit checks, in debug");
        for _ in 0..10 {
            c.get_or_build(&1, counting(&calls, 10), id);
        }
        assert_eq!(
            calls.get(),
            after_check,
            "a checked entry was checked again"
        );
        assert_eq!(c.stats().0, 1, "a checking build was counted as a build");
    }

    /// The check fires on a result that is not what a fresh build would give,
    /// which is what a key with a missing input looks like from in here.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "a cache hit is not what a fresh build")]
    fn a_stale_hit_is_caught() {
        let mut c: Cache<u32, u32> = Cache::default();
        c.get_or_build(&1, || 10, id);
        c.get_or_build(&1, || 99, id);
    }

    /// Cycling through more keys than the cache holds keeps it at the bound,
    /// and the least recently used is the one that goes.
    #[test]
    fn the_cache_stays_bounded() {
        let mut c: Cache<u32, u32> = Cache::default();
        for k in 0..100 {
            c.get_or_build(&k, || k, id);
        }
        assert_eq!(c.len(), CAPACITY);
        assert_eq!(c.stats(), (100, 0));
        // The last `CAPACITY` keys are the ones still held: asking for them
        // again adds hits and no builds.
        for k in (100 - CAPACITY as u32)..100 {
            c.get_or_build(&k, || k, id);
        }
        assert_eq!(c.len(), CAPACITY);
        assert_eq!(c.stats(), (100, CAPACITY));
    }

    /// A key that is read again moves to the back of the eviction queue, so a
    /// view flicking between two frames does not evict either of them.
    #[test]
    fn reading_a_key_freshens_it() {
        let mut c: Cache<u32, u32> = Cache::default();
        for k in 0..CAPACITY as u32 {
            c.get_or_build(&k, || k, id);
        }
        c.get_or_build(&0, || 0, id);
        // Pushing one more now evicts 1, not the freshened 0.
        c.get_or_build(&100, || 100, id);
        let before = c.stats().0;
        c.get_or_build(&0, || 0, id);
        assert_eq!(c.stats().0, before, "0 should have survived");
    }
}

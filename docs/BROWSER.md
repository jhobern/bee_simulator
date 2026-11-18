# Browser build

The browser runs the same GUI and business systems as the native graphical
front-end. The terminal front-end remains native-only.

## Build and serve

From the repository root, with Rust/Cargo and Trunk installed:

```sh
rustup target add wasm32-unknown-unknown
trunk build --release --locked
```

This writes the static site to `dist/`. `index.html` selects the `gui` binary,
disables the default `tui` feature and enables `gui`. No environment-specific
`RUSTFLAGS` are needed. The validated toolchain was Rust 1.98.1 and Trunk
0.21.13.

For local play:

```sh
trunk serve --release --locked --address 127.0.0.1
```

Open <http://127.0.0.1:8080>; stop the server with Ctrl+C. Alternatively, serve
the production output without rebuilding:

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory dist
```

Deploy all of `dist/` to a static HTTP(S) host, serving `.wasm` as
`application/wasm`. Use HTTPS for deployment (localhost HTTP is suitable for
development), not `file://`. For a subdirectory deployment, build with
`trunk build --release --locked --public-url /bee_simulator/`.
The renderer uses WebGL; no WebGPU or cross-origin isolation is required.

### Why two getrandom dependencies?

`rand` 0.10 uses `getrandom` 0.4, while `ahash` 0.8 (also used by egui/eframe)
uses `getrandom` 0.3. Cargo features do not cross those version boundaries.
The wasm-only `getrandom_03` alias enables `wasm_js` for the latter without
changing native dependency features or upgrading either version.

In the locked **0.3.4**, `wasm_js` selects the JavaScript backend by itself.
Its unsupported-target compiler error still claims a backend cfg is required,
but its README and backend implementation confirm that requirement was removed.
Do not add a global `getrandom_backend="wasm_js"` flag: native builds should
continue using their native randomness.

## Saves and controls

- **Keepers** (`J`) opens jobs, instruments/records, staff/orders and contracts.
- Under **Instruments and records**, queue per-box probes and acoustic
  monitors, buy the **Seasonal forecast**, or expand **Conditional
  follow-ups**. **Condition** on eligible pending jobs adds/removes an
  inspection prerequisite. Up-front reservations cover the whole chain;
  skipped actions refund their resources. Readings/outlooks show age and
  uncertainty; the humidity channel is a moisture proxy, not %RH. See
  [ROADMAP §§4–6](ROADMAP.md#4-keepers-job-queues-and-the-players-attention)
  for the measurement and payment rules.
- **Ctrl+S** quick-saves; **Ctrl+O** restores that save. The sidebar also has
  Save/Load buttons. **F5 reloads the browser page**, not the save.
- **Saves & new game…** offers numbered slots and new-game settings.
- Saves live in this browser profile's **IndexedDB**, not in the repository's
  native save files. The database opens before the GUI starts. A page reload
  starts a fresh game; use Load or Ctrl+O to restore progress.
- Storage belongs to the origin: changing scheme, hostname or port gives a
  different set of saves. Private sessions and clearing site data can remove
  them. A persistence request is best-effort, not a backup.
- Save writes finish asynchronously. The page warns before leaving with
  unsaved progress or pending writes, subject to browser restrictions.
  Storage failures are reported in-game; do not assume closing a tab
  immediately after Save is safe.

## Validation

Production checks:

```sh
trunk build --release --locked
cargo clippy --locked --target wasm32-unknown-unknown \
  --no-default-features --features gui --lib --bin gui -- -D warnings
cargo test --locked --features gui --lib gui::
cargo test --locked --features gui --lib app::keepers::tests
cargo test --locked --features gui --lib sim::observation::tests
cargo test --locked --features gui --lib box
cargo test --locked --lib terminal
cargo test --locked --lib packing_bulk_selling_and_jar_trickle
cargo build --locked --features gui --bins
cargo clippy --locked --features gui --lib --bins -- -D warnings
cargo fmt --all -- --check
```

Browser smoke checklist (use a separate browser profile, not a player's saves):

1. Load the production site; confirm the map/canvas appears and simulation
   advances without JavaScript exceptions.
2. Pause, open Keepers, select pay-when-performed and queue a yard inspection.
3. Expand Instruments and records, enter a notebook note, queue a scale and
   buy record keeping.
4. Expand Staff and standing orders, add a feeding rule and hire a keeper.
5. Expand Contracts and milestones and accept an offer.
6. Quick-save, reload the page, then quick-load. Check the note, payment
   selection, queue, staff, rule, contract and wallet are restored. Queue
   another inspection to confirm business controls still work after loading.
7. Resize to a narrow viewport and check the canvas still renders.
8. Queue a box probe, acoustic monitor and gateway; buy a regional outlook
   and queue "If queenless: standard queen". Save/reload/load and check the
   bulletin, condition, reserved cash and sensor-install jobs survive.
   Advance with Next completion: readings should appear after installation;
   a queenright inspection should skip the queen action and return its
   reservation. Save/reload again to check the installed sensor readings.

On 10 November 2026 this passed in headless Chromium 156 with software WebGL:
1600×900 interaction, decoded IndexedDB save assertions, reload/quick-load and
a second save with matching workforce/business state; another inspection
queued after loading. Narrow-canvas checks also covered 480×360.
Native GUI tests: 308 passed, 5 ignored; keeper tests:
26 passed. This is not human visual approval or a performance benchmark.
Safari/WebKit, touch devices and storage-denial/quota failure paths have not
been runtime-tested. Firefox coverage is recorded separately below.

The business-extension pass on the same date additionally verified purchases
and queued probe/acoustic/gateway installs, a paid regional bulletin and a
prepaid conditional inspection. Decoded IndexedDB data matched workforce,
bulletin, reservations, wallet and clock across paused reload/load/save.
After advancing four jobs, the saved state contained installed sensor readings,
inspection history and a skipped/refunded queenless action (four completions,
$120 returned, $1 gateway upkeep). The final production bundle loaded those
readings after a browser restart and accepted another inspection. Its keeper
window also rendered at 480×360. Captured runs reported no JavaScript exceptions.

Latest targeted checks: **309 GUI tests passed, 5 ignored; 34 keeper,
17 observation, 17 box-related, 3 terminal and the original honey-packing
regression passed**. Native
builds, native/wasm production Clippy and formatting passed. One later repeat
in the long-lived test browser stalled at CDP `Runtime.enable`; restarting only
the isolated test browser recovered automation and preserved the test saves.
That cause was not isolated: these checks are not a long-session stability
guarantee, human visual review, or WebKit/touch validation.

### Firefox runtime checks

On 10 November 2026, the production build at `2aab81a` passed runtime checks
in **Firefox 156.0 on Linux**, driven through geckodriver 0.37.1. The build was
produced with `trunk build --release --locked` and served on loopback with
Python's HTTP server. Both test profiles were isolated and temporary; player
saves were not accessed.

The main run used headless Firefox with software rendering
(`LIBGL_ALWAYS_SOFTWARE=1`, `webgl.force-enabled=true`,
`webgl.disabled=false`, `gfx.webrender.software=true`). A second fresh profile
also passed startup, simulation, pause and IndexedDB saving with **default
WebGL preferences**, retaining only the software-rendering environment.
These are not hardware-GPU or performance measurements.

Verified through real mouse/keyboard input and decoded IndexedDB saves:

- Canvas startup and simulation; WebGL 2 remained active without context loss.
- Pay-later/up-front selection, inspection queueing, record-keeping purchase
  and notebook entry.
- Queued scale, acoustic monitor, gateway and box probe; purchased regional
  outlook; prepaid queenless inspection follow-up.
- Reload, Ctrl+O and Ctrl+S preserved clock, wallet, workforce, reservations,
  outlook, business state and colony observations exactly while paused.
- Six jobs completed successfully. Installed sensor readings and inspection
  history were present; the queenright inspection skipped its queen purchase
  and refunded $120. Wallet moved from $20 to $139 after $1 gateway upkeep.
- Hiring a keeper, adding the default 12-food-day feeding order, accepting a
  contract and queueing another inspection after loading. A second
  reload/load/save preserved these and the installed readings.
- Management rendering at 1600x914 and **500x360** viewports, narrow-window
  scrolling through probe/acoustic readings, and queueing/saving a quick
  inspection at the narrow size. Firefox clamped a requested 480-pixel window
  to 500 pixels; this run does not claim a 480-pixel viewport.

No application JavaScript errors or unhandled promise rejections were captured.
Firefox emitted a `WEBGL_debug_renderer_info` deprecation warning, but rendering
and interaction continued. `navigator.storage.persisted()` returned false;
IndexedDB round trips still succeeded, but eviction protection was not granted.
Browser sessions and local helper servers were stopped after the checks.

Remaining coverage: hardware-accelerated rendering, long-session/multi-season
play, touch, storage denial/quota failures and Safari/WebKit. The screenshots
were inspected during automation; this is not human playtesting approval.

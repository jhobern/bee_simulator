# Browser build

The browser runs the same GUI and business systems as the native graphical
front-end. The terminal front-end remains native-only.

GitHub Actions produces native macOS/Linux/Windows executables and a portable
web artifact; see [download instructions](DOWNLOADS.md).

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

## Android

Android can use either the hosted website or an **offline APK bundling the
same web GUI**. The APK needs no server; see [Android instructions](ANDROID.md)
for installation, saves and signing. It is a WebView wrapper, not a native
egui port.

For the hosted website, open its HTTPS URL in a current Android browser with WebGL support.
Landscape orientation is recommended; fold the sidebar on small screens and
use the on-screen Save/Load controls instead of keyboard shortcuts.
Saves remain local to that browser and site; they do not sync to a desktop.
The hosted website has no service worker or guaranteed offline support;
the APK includes the assets locally and does work without a network.

To try a development build on a phone on the same trusted local network:

```sh
trunk serve --release --locked --address 0.0.0.0
```

Visit `http://<computer-LAN-address>:8080` from the phone. This exposes the
development server to the network, so use it only on a trusted network and
stop it afterwards. Deploy using HTTPS for normal play.

Narrow-viewport desktop checks are not Android device testing. Touch/drag
controls, mobile GPU performance, memory use and save persistence still need
physical-device testing; mobile usability is not yet guaranteed.

### Future native APK

Native Android distribution is separate future work, not another target in
the current desktop build matrix. It needs an Android activity/entry point,
SDK/NDK packaging, native app-private save paths and lifecycle handling.
The current workflow instead builds a WebView APK from the web artifact,
with a test signature by default and optional release signing. Physical-device
WebGL/storage/touch testing is still needed. No Play Store deployment is produced.

## Why two getrandom dependencies?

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

- **Keepers** (`J`) has a section selector for Jobs, Records, Staff, Breeding,
  Contracts, Accounts and Incidents. Keeper selection, payment terms, current
  work and the global latest result stay above independently scrolling sections.
- **Breeding** within Keepers buys the rearing upgrade (requires record
  keeping), queues a batch from the selected breeder, and introduces/sells
  mated queens at that yard. Batch stages, loss risk and inventory are shown
  there; see `ROADMAP.md` §11.
- Under **Records**, queue per-box probes and acoustic
  monitors, buy the **Seasonal forecast**, or expand **Conditional
  follow-ups**. **Condition** on eligible pending jobs adds/removes an
  inspection prerequisite. Up-front reservations cover the whole chain;
  skipped actions refund their resources. Readings/outlooks show age and
  uncertainty; the humidity channel is a moisture proxy, not %RH. See
  [ROADMAP §§4–6](ROADMAP.md#4-keepers-job-queues-and-the-players-attention)
  for the measurement and payment rules.
- **Frame bench** (`B` from a yard/hive) includes free, unlimited yard-local
  protected storage. Drag brood-free, queen-free frames into the rack or back
  onto compatible hive slots; these queue keeper jobs. Removal leaves free
  foundation, while returning onto developed comb stores the outgoing frame.
  **Extract to bulk** uses the yard's extractor, retaining drawn comb and
  discarding nectar under the existing extraction rules. Stored food cannot
  feed colonies until returned. Empty yards retain access to their rack.
  **Discard frame** shows the comb and food that will be lost, then permanently
  removes the frame immediately without a keeper job or refund. Cancel keeps it;
  frames reserved for restoration or extraction cannot be discarded.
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
3. Choose Records, enter a notebook note, queue a scale and
   buy record keeping.
4. Choose Staff, add a feeding rule and hire a keeper.
5. Choose Contracts and accept an offer.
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

### Breeding and bounded stability checks — 20 November 2026

Production Chromium 156, headless software WebGL, isolated temporary profile:

- Real inputs bought records ($300) and rearing ($500), then reserved the
  $80 grafting job. Reload/load/save preserved the decoded snapshot exactly.
- Next completion started the batch at tick 972. A **184-second continuous
  256x run**, with 18 save and CDP disable/enable probes, reached tick 199,010
  (over two game-years). Three of four queens returned. The browser remained
  responsive; no application JavaScript exceptions were captured.
- Mature queens, workforce, wallet and clock survived another reload.
  Whole snapshots are not byte-identical after a long simulation: existing
  hive-load normalization slightly rescales per-frame honey-source blends.
- Fault injection denied `window.indexedDB` access at startup; the game still
  ran and Save displayed its storage-unavailable error.
- Fault injection aborted a real save transaction with a `QuotaExceededError`;
  the asynchronous "browser is out of space" error appeared and the previous
  durable save remained unchanged. This is **not a real disk-full test**:
  CDP quota overrides did not produce a verified rejection in the initial
  attempts, so the transaction failure was injected explicitly.
- A 480x360 mobile/touch emulation accepted a tap without JavaScript errors,
  but its capture did not establish a usable full game layout. Real mobile
  play, responsive layout judgement and hardware-GPU performance remain open.

An earlier attempt stalled during a post-reload CDP evaluation. The shared
host then had nearly full swap and Chromium logged exhausted inotify/file
watcher resources. A fresh isolated run completed, but neither the host
pressure nor before-unload dialogs were proved to be the cause. This bounded
run does not certify hours-long sessions. Firefox was not rerun for breeding;
its earlier coverage above remains valid only for that earlier build.

All helper browser/server processes were stopped. No player saves were used.

### Menu and control-layout audit — 20 November 2026

Reviewed the floating dialogs, sidebar, time bar, shop, save confirmations,
management sections, map popup, dashboard and split/bench controls for clipped
actions, moving targets and ineffective scrolling.

- Dialogs now keep a stable top-left position as their contents change, fit
  the viewport and scroll vertically. The calendar also scrolls horizontally.
  Save confirmations have separate layout/scroll state from the slot list.
- Time controls precede the variable-width books/weather display and wrap on
  narrow screens. Changing wallet values or starting/stopping a skip no longer
  moves later buttons.
- Shop rows retain their positions after extractor purchases. Fixed-size
  purchase buttons truncate unusually large quantity/price text with the full
  value on hover. Instrument installation and record-keeping purchases no
  longer remove/shrink their controls.
- Sidebar action rows wrap; progress bars no longer force a narrow sidebar
  wider than its clip. Split controls scroll below the stacks on narrow
  screens; map popups keep their Close/Look footer outside the scrolling body.
  Colony dialogs also handle empty yards without indexing a missing hive.

Headless egui regressions exercise desktop-to-small-window resizing, dialog
bottoms, wheel scrolling, actual scrollbar dragging followed by a purchase,
sidebar actions, all shop quantity choices with large prices, expanded
management sections and long queues, a nested condition-menu selection,
confirmation/cancel round trips, corner popups, horizontally scrolled dashboard
actions and full-window sidebar folding/split cancellation.

The production build was additionally exercised in isolated Chromium 156 with
software WebGL at verified **480x360 and 360x360** canvas sizes. Real input
expanded records, scrolled to Quick check and queued it, dragged the keeper
scrollbar to Job results, opened/cancelled a new-game confirmation from the
bottom of the save menu, bought jars and reached the shop's final vehicle row.
Decoded IndexedDB saves confirmed the quick-check job and the jar purchase
($15, ten jars); narrow-screen sidebar folding restored space for the map.
No application JavaScript exceptions were captured. The temporary browser,
profile and server were cleaned up; player saves were untouched.

This is targeted interaction/layout coverage, not a claim that every possible
game state or device has been exercised. At very narrow widths, fold the
sidebar to make room for the main view. Physical touch, Safari/WebKit, current-
build Firefox, high-DPI/OS scaling and human usability approval remain open.

### Playtest follow-up implementation — 20 November 2026

The approved changes and two bug fixes are recorded in
[PLAYTEST-FOLLOW-UP.md](PLAYTEST-FOLLOW-UP.md). Native and wasm production Clippy,
formatting, library regressions and the release browser build were checked.
The original single-split regression's exact offspring expectation was updated
to the new split-event seed; the simultaneous-split/save-replay regression
confirms that sisters are independent and repeatable.

An isolated production Chromium 156/software-WebGL run used the normal $1,000
start at an actual 1280x800 viewport:

- Bought records, completed an inspection and installed a scale. Its prominent
  stores reading matched the saved collected observation. The readiness panel
  explained one of three qualifying visits and the next useful visit time.
- With a previous 256x speed, queued an inspection while paused and used
  Next completion. Saved clock and notice both ended at tick 2517, paused;
  another save after waiting retained that tick without a Space press.
- Bought ten jars and a pine kit at unchanged row positions. Previewed a
  selected frame's 385 g capped yield, one jar/default packing and remaining
  food; chose bulk instead. Completion left 385 g bulk, ten empty jars and
  zero packed jars. A fresh preview also accounted for that existing bulk.
- Queued the next harvest with default packing from the 360x360 confirmation.
  Decoded saves verified `max_jars = null` and its actual jar reservation.
  Reload/load preserved clock, wallet, workforce and business state.
- Inspected contract variety/stock/deadline feedback, clean itinerary labels
  and pinned results. At actual 360x360 and 480x360 sizes, reached confirmation
  controls and scrolled keeper results. Calendar navigation moved between
  January and September while flower names stayed fixed; its bottom legend
  remained reachable. Existing native interaction tests retain scrollbar-drag
  and desktop-to-small resize coverage.
- Dark-theme rendering and closing Keepers worked at an emulated 480x360,
  device-pixel ratio 2 (960x720 canvas). Some first captures after changing
  emulation were blank; later input/captures rendered again. This bounded
  check does not establish reliable live-DPI switching or physical-device
  usability.

No player saves were used. The bounded helper exited and cleaned its browser,
temporary profile and loopback server. This was not a second comprehensive
playthrough: swarm recovery, remote-yard value, physical touch, current-build
Firefox/WebKit and hours-long stability still need separate evaluation.

### Year-plus-season improvements — 20 November 2026

[YEAR-PLAYTEST-FOLLOW-UP.md](YEAR-PLAYTEST-FOLLOW-UP.md) records the six
implemented improvements and their regression coverage. A new isolated
production Chromium/software-WebGL check served the relative-URL release
bundle below `/preview/`, with NOTICE accessible alongside the app.

At 1280x800, Next completion finished a hired keeper's inspection with the
player idle and returned to pause at tick 1127; a subsequent save retained
that tick. Reload/load/save preserved clock, wallet, workforce and the new
inspection-alert state. At 360x360, the calendar's last rows kept their month
headings while Current month and horizontal scrolling moved between September
and January. Keepers/calendar recovered useful height after desktop restoration.
A deliberate keeper-window resize made while constrained stayed at the chosen
232px height when restored to desktop, including in the final rebuilt bundle.
The yard and colony sidebar used consistent scaled bee counts.

No application JavaScript exceptions or console errors were captured. The
test browser, temporary profile and loopback server were cleaned up without
using player saves. Repeated-alert/blocked-order fault cases were covered by
app regressions, not exhaustively replayed through this browser session.
This was a bounded follow-up, not another full-year campaign, physical-device
approval or current-build Firefox/WebKit verification.

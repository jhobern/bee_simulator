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

On 10 November 2026 this passed in headless Chromium 156 with software WebGL:
1600×900 interaction, decoded IndexedDB save assertions, reload/quick-load and
a second save with matching workforce/business state; another inspection
queued after loading. Narrow-canvas checks also covered 480×360.
Native GUI tests: 308 passed, 5 ignored; keeper tests:
26 passed. This is not human visual approval or a performance benchmark.
Firefox, Safari/WebKit, touch devices and storage-denial/quota failure paths
have not been runtime-tested in this pass.

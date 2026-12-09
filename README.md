# Bee Simulator

A beekeeping simulation set in Tasmania, with a native desktop GUI and the
same GUI running in a browser using WebAssembly.

## Play

Download desktop/web archives or an Android APK from
[Releases](https://github.com/jhobern/bee_simulator/releases), when a version
has been published, or from a successful **Build GUI and web** run under
[Actions](https://github.com/jhobern/bee_simulator/actions/workflows/build.yml).
See [download instructions](docs/DOWNLOADS.md) for supported platforms,
extraction, runtime requirements and saves.

The Android APK bundles the web GUI and runs **offline on the phone**, with no
server required. Physical Android devices have not yet been validated. See
[Android installation, saves and signing](docs/ANDROID.md).

## Build the GUI

Use Rust **1.98.1** (via [rustup](https://rustup.rs/)). All runtime artwork and
landscape data are included in the repository; no asset-generation step is
needed. The terminal frontend is not included in these builds.

On Ubuntu, install the native development libraries first:

```sh
sudo apt-get update
sudo apt-get install --no-install-recommends -y \
  pkg-config libssl-dev libx11-dev libxkbcommon-dev \
  libwayland-dev libgl1-mesa-dev libudev-dev
```

Windows requires the Visual Studio C++ build tools for the MSVC Rust target;
macOS requires Xcode command-line tools.

```sh
rustup toolchain install 1.98.1
cargo +1.98.1 run --release --locked --no-default-features --features gui --bin gui
```

To build without launching, replace `run` with `build`. The executable is
`target/release/gui` (`gui.exe` on Windows).

## Build the website

```sh
rustup default 1.98.1
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.21.13 --locked
trunk serve --release --locked --address 127.0.0.1
```

Open <http://127.0.0.1:8080>. For production, use
`trunk build --release --locked --public-url ./` and host `dist/` with any
static HTTP(S) server. There is no application backend: gameplay and saves
run in the browser. See [browser documentation](docs/BROWSER.md).

## Automated builds and releases

GitHub Actions builds only the GUI: Linux x86-64, Windows x86-64, macOS
Apple Silicon/Intel, the portable website, and an offline Android test APK.
Pushes, pull requests and manual runs produce downloads. Linux runs the library
regressions; the web job checks Rust formatting and browser-target Clippy.
Android reuses the web artifact and runs Android lint and asset-loading tests.

After these jobs succeed, pushing a version tag such as `v0.1.0` also
publishes a GitHub Release with those downloads and a matching project
source archive. Only the release job has repository write permission;
no custom secrets are required for test builds. Optional
[Android signing secrets](docs/ANDROID.md#optional-stable-release-signing)
enable release APKs that can update existing installs without deleting saves.
Ordinary builds do not deploy a website
or publish a release. Repository Actions policies must allow the actions
used in [the workflow](.github/workflows/build.yml).

## Licence

The project's original code and artwork are licensed under **GNU GPL
version 3 only** (`GPL-3.0-only`); see [LICENSE](LICENSE). Distributed builds
include the licence and a `SOURCE.txt` link to the exact project source and
build instructions. When redistributing binaries, provide the corresponding
source as required by the GPL, including source for any changes you make.

Third-party dependencies and geographic datasets retain their own licences.
In particular, the landscape data is **not relicensed as GPL**: preserve
[NOTICE](NOTICE) and comply with the data licences it identifies, including
OpenStreetMap's ODbL obligations.

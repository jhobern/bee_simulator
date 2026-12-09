# GUI and web downloads

Published versions are available from
[GitHub Releases](https://github.com/jhobern/bee_simulator/releases), without
an Actions-artifact sign-in. A release is created after all builds succeed
for a pushed `v*` tag, and includes a matching project source archive.

The **Build GUI and web** GitHub Actions workflow also runs on pushes, pull requests
and manual dispatch. After pushing the workflow, open **Actions**, select a
successful run, then download its artifacts:

| Artifact | Contents |
|---|---|
| `bee-simulator-linux-x86_64` | Linux executable in a `.tar.gz` |
| `bee-simulator-windows-x86_64` | Windows `.exe` in a `.zip` |
| `bee-simulator-macos-arm64` | Apple Silicon executable in a `.tar.gz` |
| `bee-simulator-macos-x86_64` | Intel Mac executable in a `.tar.gz` |
| `bee-simulator-web` | Static HTML, JavaScript and WebAssembly in a `.zip` |
| `bee-simulator-android-test` | Installable offline Android test APK |
| `bee-simulator-android` | Offline Android release APK, when signing secrets are configured |

Artifacts expire after 14 days. Downloading Actions artifacts normally requires
signing in to GitHub. Only version-tag pushes publish GitHub Releases; no
build automatically deploys a GitHub Pages site. No custom secrets are required
for desktop, web or Android test builds. Stable Android release builds require
signing secrets. The release job alone has repository write
permission.

## Standalone GUI

Extract the download, including the inner archive for Actions downloads. No Rust
installation is needed. The landscape data is compiled into the executable.

On Windows, open `bee-simulator.exe`. On Linux or macOS, open a terminal in the
extracted directory and run:

```sh
./bee-simulator
```

These are portable executables, not installers or macOS `.app` bundles. Keep
the `LICENSE`, `NOTICE` and `SOURCE.txt` files alongside the executable. Run from a directory
you can write: native game saves currently live in the working directory.
Keep that directory when updating the executable to retain your saves.

Linux builds target x86-64 GNU/Linux, built on Ubuntu 22.04 (glibc 2.35).
A desktop session, graphics drivers, X11/Wayland and xkbcommon runtime libraries
are required; this is not a universal static binary or AppImage. macOS builds
use the system deployment target chosen by the pinned Rust toolchain, with
separate Apple Silicon and Intel downloads. These builds are unsigned and
not notarized; Windows/macOS may display trust warnings. Only approve a build
whose source and origin you trust. Hardware-specific runtime compatibility
still needs testing on each platform.
If Windows reports a missing MSVC runtime DLL, install Microsoft's supported
x64 Visual C++ Redistributable; it is not bundled in this artifact.

## Browser build

The same web download targets browsers on macOS, Linux, Windows and Android
(Android device testing remains outstanding). Extract `bee-simulator-web.zip`,
including the outer Actions artifact zip if applicable, and serve the directory
over HTTP(S); do not double-click `index.html` using
`file://`. For example, with Python installed:

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory path/to/extracted/web
```

On Windows, `py -m http.server ...` is the equivalent command. Visit
`http://127.0.0.1:8080`. Relative asset URLs support hosting below a repository
subdirectory as well as at a domain root. Serve `.wasm` as `application/wasm`.
See `docs/BROWSER.md` in the repository, or `README.md` in the web artifact, for
hosting and browser-save details.

Browser saves belong to that browser profile and origin; they are separate
from native saves. Keep the same host and port between sessions.

On Android, this web archive can be hosted and visited in a browser. For an
app that runs on the phone **without hosting**, download the Android APK instead.

## Offline Android app

Extract the Actions artifact ZIP and open `bee-simulator-android-test.apk` on
the phone to install it. The APK bundles the entire web game and does not need
an internet connection to play. It requires Android 8.0+ and an up-to-date
Android System WebView with WebGL 2. Physical-device usability is not yet verified.

**Test APKs use a temporary debug signing key.** Installing another run may
require uninstalling first, which deletes app saves. For updates that retain
saves, configure a stable release key and use `bee-simulator-android.apk`.
See [Android instructions](ANDROID.md) for signing, storage and local builds.

## Source and redistribution

Original project code and artwork use GPL-3.0-only; `LICENSE` contains the terms.
`SOURCE.txt` identifies the exact source revision used to build each download.
Versioned releases also carry `bee-simulator-source.tar.gz`, including the
project source, assets and build instructions. Dependencies retain their own
licences, as do the geographic datasets described in `NOTICE`.

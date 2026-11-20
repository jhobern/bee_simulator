# GUI and web downloads

The **Build GUI and web** GitHub Actions workflow runs on pushes, pull requests
and manual dispatch. After pushing the workflow, open **Actions**, select a
successful run, then download its artifacts:

| Artifact | Contents |
|---|---|
| `bee-simulator-linux-x86_64` | Linux executable in a `.tar.gz` |
| `bee-simulator-windows-x86_64` | Windows `.exe` in a `.zip` |
| `bee-simulator-macos-arm64` | Apple Silicon executable in a `.tar.gz` |
| `bee-simulator-macos-x86_64` | Intel Mac executable in a `.tar.gz` |
| `bee-simulator-web` | Static HTML, JavaScript and WebAssembly for all OSes |

Artifacts expire after 14 days. Downloading Actions artifacts normally requires
signing in to GitHub. These are build artifacts, not automatically published
GitHub Releases or a deployed GitHub Pages site. No signing credentials,
deployment secrets or repository write permissions are required.

## Standalone GUI

Extract the download, including the inner archive for native builds. No Rust
installation is needed. The landscape data is compiled into the executable.

On Windows, open `bee-simulator.exe`. On Linux or macOS, open a terminal in the
extracted directory and run:

```sh
./bee-simulator
```

These are portable executables, not installers or macOS `.app` bundles. Keep
the `NOTICE` attribution file alongside the executable. Run from a directory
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

The same web download works for browsers on macOS, Linux and Windows. Extract
it and serve the directory over HTTP(S); do not double-click `index.html` using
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

# Offline Android APK

The APK bundles the release Trunk website and runs it in Android System WebView.
It needs **no server, internet connection, Rust installation or separate asset
download** to play. The manifest does not request internet or file-storage
permissions. An Android device with **Android 8.0/API 26 or newer**, an up-to-date
Android System WebView and WebGL 2 support is required. Landscape orientation
and folding the sidebar are recommended.

This is the web GUI inside an Android app, not a native egui port. Physical
phone performance, touch interactions and device compatibility still need
testing. Desktop/browser tests do not establish Android playability.

## Download and install

Download **bee-simulator-android-test** from a successful **Build GUI and web**
Actions run. Extract the artifact ZIP, transfer `bee-simulator-android-test.apk`
to the phone, open it and allow installation from that source when Android
asks. Only install APKs from a source you trust. Version-tag releases also
include the APK directly.

This is an installable **debug-signed test build**. A fresh GitHub runner
generates its own debug key, so APKs from different runs generally cannot
update each other. Android may report a signature mismatch or "App not
installed". Uninstalling the old test app allows installation but **deletes
its saves**. Do not rely on test builds for long-lived games.

For durable updates, configure release signing below and use
**bee-simulator-android** / `bee-simulator-android.apk` instead. Test and release
apps have different application IDs and separate saves; switching between
them does not migrate progress.

## Saves and lifecycle

The game loads only bundled assets via
`https://appassets.androidplatform.net/assets/index.html`. This is a virtual
local URL intercepted by the app, not a request to an external host. The stable
origin lets the game's existing IndexedDB saves stay in private app storage.
They are separate from saves in Chrome or the hosted website.

Use the in-game **Save** button and wait for it to finish before leaving.
Back backgrounds the app rather than navigating away; rotating/resizing does
not recreate its WebView. Android can still kill background apps, so unsaved
progress is not guaranteed to survive. After a fresh start, use **Load** to
restore a saved game. Clearing app data or uninstalling deletes saves, and
Android cloud backup is disabled. There is no save export/sync in this wrapper.

Updates signed with the same release key, the same application ID, and a
non-decreasing version code retain app storage. CI uses `GITHUB_RUN_NUMBER`
as the version code; keep it increasing if you move to another workflow.

## Local build

Install JDK 17, Android SDK command-line tools, platform 35 and build-tools
35.0.0. Set `JAVA_HOME` and `ANDROID_HOME` to those installations (or set
`sdk.dir` in the ignored `android/local.properties`). No Android NDK is needed.
Build the website using the Rust/Trunk versions in the repository README:

```sh
trunk build --release --locked --public-url ./
cd android
./gradlew :app:assembleDebug :app:lintDebug :app:testDebugUnitTest
```

On Windows use `gradlew.bat`. The wrapper downloads the pinned Gradle version;
the first build also downloads Android dependencies, so **building** requires
internet even though **playing** does not.

The installable output is `android/app/build/outputs/apk/debug/app-debug.apk`.
The Gradle build copies `dist/` into generated APK assets, including `LICENSE`,
`NOTICE` and a `SOURCE.txt` identifying the source revision. Missing web assets
fail the build rather than producing an empty wrapper. When building from a
source archive without `.git`, pass `-PsourceRevision=<original-commit-id>`.
Use `-PversionCode=<integer>` and `-PversionName=<version>` for local versions.

## Optional stable release signing

Create a key **outside the repository** with JDK's `keytool`, which prompts
for passwords and certificate details:

```sh
keytool -genkeypair -keystore /secure/path/bee-release.jks \
  -alias bee-simulator -keyalg RSA -keysize 3072 -validity 10000
```

Keep an encrypted backup of the key and passwords. Losing the key prevents
future updates to installed release APKs; never commit or upload the key as
an artifact. In GitHub **Settings > Secrets and variables > Actions**, add:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | Base64-encoded contents of the keystore |
| `ANDROID_KEYSTORE_PASSWORD` | Keystore password |
| `ANDROID_KEY_ALIAS` | `bee-simulator` (or your chosen alias) |
| `ANDROID_KEY_PASSWORD` | Password for that key; normally the same for PKCS12 |

Encode the file with `base64 < /secure/path/bee-release.jks` and paste the
output into the secret, not a repository file or build log. All four secrets
are required; a partially configured set fails with an explicit error.
Push/manual builds produce both test and release APKs when signing is
configured. Pull requests build only the test APK and never receive the key.

For a local signed build, export `ANDROID_KEYSTORE_PATH` (absolute path),
`ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`,
then run `./gradlew :app:assembleRelease :app:lintRelease`. Release builds
without a key fail rather than silently emitting an uninstallable unsigned APK.
These are sideloadable APKs, not a Play Store submission or App Bundle.

## Device smoke checklist

Use a disposable test install, not a player's existing saves:

1. Install, enable airplane mode **before first launch**, and check the game
   renders and advances without needing a connection.
2. Tap through the sidebar, pan/zoom the map, drag a frame and enter a notebook
   note with the software keyboard. Check portrait, landscape and system bars.
3. Save, background with Back, reopen, then force-stop and reopen. Load and
   check the saved note, wallet, colony and clock.
4. Rotate repeatedly while playing and while editing text; confirm no new
   game is started and controls remain reachable.
5. Install a newer APK signed with the **same key**, without uninstalling,
   and verify the existing save still loads.

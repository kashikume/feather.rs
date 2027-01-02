# Android

How to set up a Windows machine to build feather apps for Android, and how the test app is built
and run on a device.

> Everything here was done and checked on one machine (Windows 11 on ARM64) and one phone (a
> Galaxy S25), following [the Android plan](archive/done-android-plan.md); what is left for later is in
> [todo/android-plan.md](todo/android-plan.md).

## Overview

A feather app on Android is a Rust shared library (`.so`) loaded by a small Java/Kotlin activity
(`GameActivity`). The pieces:

```
Rust sources ──cargo ndk──▶ lib<app>.so ─┐
build.rs ──▶ assets/ (SPIR-V, atlases,   ├──Gradle──▶ APK ──adb──▶ device
             scenes, meshes)             │
MainActivity.kt + AndroidManifest.xml ───┘
```

- **`cargo ndk`** cross-compiles the app's library for the device's CPU (`arm64-v8a`), using
  the Android NDK's linker.
- **`build.rs`** builds the assets on the host, as on Windows: shaders are compiled to SPIR-V
  with `glslc`, atlases packed, fonts rendered.
- **Gradle** packs the library, the assets and the activity into an APK and installs it.

### Lifecycle

On Windows a window exists from start to end. On Android the activity's window (and so the Vulkan
surface the engine draws into) is destroyed whenever the app goes to the background or the screen
is locked, and made again when it comes back, while the process and everything in memory stay.
winit reports this with two events, sent on every platform, and the engine
(`App::run`) follows them:

```
start ──▶ Resumed (first) ──▶ engine created: Vulkan device, surface, swapchain;
                              app.on_create(); app.on_display_changed(),
                              app.on_resized()
               │
               ▼
          drawing frames ◀──────────────────────────────┐
               │                                        │
               ▼                                        │
          Suspended ──▶ app.on_suspended(); surface and │
                        swapchain released; nothing     │
                        drawn                           │
               │                                        │
               ▼                                        │
          Resumed ────▶ surface and swapchain made      │
                        again; app.on_resized(),        │
                        app.on_resumed() ───────────────┘

window closed (Windows) / back (Android: request_exit) ──▶ exiting ──▶ engine and app destroyed
```

What an app can count on across `Suspended` / `Resumed`:

- **Kept**: the app itself and its state, its scenes, and the GPU copies of their meshes and
  atlases (the Vulkan device stays). Nothing has to be reloaded.
- **Rebuilt by the engine**: the surface, the swapchain and what depends on them (pipelines,
  framebuffers). This is the same work as when the window is resized.
- **Told to the app**: `on_suspended` before each `Suspended`; after each `Resumed`,
  `on_display_changed` if the scale factor or the safe area changed meanwhile, `on_resized` with the
  window's size, since that may have changed too, then `on_resumed`.
- **Sound goes on by itself**: it has its own thread. An app that should be silent in the
  background calls `Audio::suspend` in `on_suspended` and `Audio::resume` in `on_resumed`
  ([Sound](../README.md#sound)). It needs no permission and no setup in Gradle.
- **Maybe never coming back**: Android may kill a process in the background to free memory,
  without any further call (no `on_destroy`). What should survive is saved in `on_suspended`
  (see *Storage*).
- **Not drawn**: no frames between `Suspended` and `Resumed`; `on_update` and `on_render` aren't
  called. Scene animations follow the clock, so they jump ahead by the time spent in the
  background.

(The C++ engine on Android loses its whole OpenGL context and reloads every GPU resource on
resume. With Vulkan only the surface goes.)

On Windows the same path can be exercised without a device: in a debug build, **F9** suspends and
resumes at once. Running a demo, pressing F9 a few times and switching demos in between should
show no validation errors, and the log shows each step:

```
INFO  feather::app > Suspended: releasing the surface and the swapchain.
INFO  feather::app > Resumed: recreating the surface and the swapchain.
```

## Setup

Everything below is installed once per machine. Each tool has *install*, *configure* (where it
ends up, environment variables) and *check* (a command and what it should print).

Checked on: Windows 11 on ARM64 (`aarch64-pc-windows-msvc` host), November 2026.

What the build needs, at a glance:

| Tool                     | Version here           | Used for                                   |
|--------------------------|------------------------|--------------------------------------------|
| Android SDK Platform     | 37 (Android 17)        | compiling the activity against Android 17  |
| Android SDK Build-Tools  | 36.0.0 or newer        | packing the APK (AGP 9.5 needs 36.0.0)     |
| Android SDK Platform-Tools | `adb` 1.0.41 (37.0.1) | installing on the device, logs           |
| Android NDK              | 30.0.16248370 (r30)    | linking the Rust library for Android       |
| JDK                      | 25 (Android Studio's `jbr`) | running Gradle (9.9.1)                |
| Rust target              | `aarch64-linux-android` | compiling Rust for the device             |
| `cargo-ndk`              | 4.1.2                  | driving `cargo` with the NDK               |
| Vulkan SDK               | 1.4.304.0              | `glslc` (shaders), on the host only        |

### Android SDK

**Install.** The SDK comes with Android Studio. In Android Studio, open the SDK Manager
(*Settings → Languages & Frameworks → Android SDK*) and install:

- *SDK Platforms*: **Android 17 (API level 37)** (the project's `compileSdk`; if it is missing,
  the first Gradle build downloads it, as it did here, provided the SDK's licenses were accepted
  in the SDK Manager);
- *SDK Tools*: **Android SDK Build-Tools**, **Android SDK Platform-Tools**,
  **Android SDK Command-line Tools**.

**Configure.** The SDK is installed in `%LOCALAPPDATA%\Android\Sdk`
(`C:\Users\<you>\AppData\Local\Android\Sdk`). No environment variable is needed: Gradle reads
the SDK's location from the Android project's `local.properties` (`sdk.dir=...`, written by
Android Studio, not committed), and `cargo ndk` finds this default location by itself.
`ANDROID_HOME` can point elsewhere if the SDK is installed in another place.

`adb` is in the SDK's `platform-tools` directory, which is not on the `PATH` by default. Either
add `%LOCALAPPDATA%\Android\Sdk\platform-tools` to the `PATH`, or call it by its full path.

**Check.**

```powershell
ls $env:LOCALAPPDATA\Android\Sdk\platforms     # android-37.0 (or another android-37.x)
ls $env:LOCALAPPDATA\Android\Sdk\build-tools   # 36.0.0 or newer
& $env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe version
```

```
Android Debug Bridge version 1.0.41
Version 37.0.1-15733141
```

### Android NDK

**Install.** In the SDK Manager, *SDK Tools*: **NDK (Side by side)**. Several versions can be
installed side by side.

**Configure.** NDKs are installed in `%LOCALAPPDATA%\Android\Sdk\ndk\<version>`. `cargo ndk`
uses the newest one there unless `ANDROID_NDK_HOME` names another; no environment variable is
needed.

The NDK for Windows exists only for x86-64 (`toolchains\llvm\prebuilt\windows-x86_64`). On an
ARM64 Windows machine it runs under Windows' x86-64 emulation: slower to link, but it works
(checked below).

**Check.** Which NDK `cargo ndk` picks:

```powershell
cargo ndk-env --target arm64-v8a
```

The paths it prints (`CC_aarch64_linux_android`, `AR_aarch64_linux_android`, ...) are in the
NDK it uses, e.g. `.../Android/sdk/ndk/30.0.16248370/toolchains/llvm/prebuilt/windows-x86_64/...`.

### JDK

Gradle runs on a JDK. The one bundled with Android Studio (its `jbr` directory, JetBrains
Runtime) is enough; there is nothing else to install.

Its version decides which Gradle can run: here it is **JDK 25**, which needs Gradle 9.1 or newer.
The Android project therefore uses Gradle 9.9.1 with Android Gradle plugin (AGP) 9.5.1 (which
needs Gradle 9.6.0 or newer).
GuitarPrompter's older Gradle 8.10.2 and AGP 8.8 run only on JDK 17 to 23. A newer Android Studio
may bundle a newer JDK: check Gradle's
[compatibility table](https://docs.gradle.org/current/userguide/compatibility.html) ("Support
for running Gradle") before relying on it.

**Install.** Nothing beyond Android Studio.

**Configure.** Point `JAVA_HOME` at Android Studio's `jbr`, so that `gradlew` finds it from the
command line (Android Studio itself finds it without this). For the current user, permanently:

```powershell
[Environment]::SetEnvironmentVariable("JAVA_HOME", "C:\Program Files\Android\Android Studio\jbr", "User")
```

Use the directory Android Studio is actually installed in: a reinstall can leave it in
`Android Studio1`, `Android Studio2`, ..., with the older directories empty but for
`uninstall.exe`. Open a new terminal afterwards: running ones keep the old environment.

**Check.**

```powershell
& "$env:JAVA_HOME\bin\java.exe" -version
```

```
openjdk version "25.0.4" 2026-07-21
...
```

### Rust target and `cargo-ndk`

**Install.**

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk
```

**Configure.** Nothing. `cargo-ndk` is a `cargo` subcommand: `cargo ndk -t <abi> <cargo command>`
runs the cargo command for the Android target matching the ABI (`arm64-v8a` →
`aarch64-linux-android`), with the NDK's tools as linker.

**Check.**

```powershell
rustup target list --installed   # includes aarch64-linux-android
cargo ndk --version              # cargo-ndk 4.1.2
```

Then build a throwaway library for Android, in an empty directory outside the repository:

```powershell
cargo new --lib ndkcheck
cd ndkcheck
Add-Content Cargo.toml "`n[lib]`ncrate-type = [`"cdylib`"]"
cargo ndk -t arm64-v8a build
```

It ends with `Finished`, and builds
`target\aarch64-linux-android\debug\libndkcheck.so`, an ARM64 Android library (`file` from Git
Bash shows `ELF 64-bit LSB shared object, ARM aarch64`).

### Vulkan SDK

The Vulkan SDK is needed on the host as for Windows builds (see the README's *Requirements*):
`build.rs` compiles the shaders with its `glslc`, and SPIR-V is the same on every platform.
Nothing from it goes to the device: Android has its own Vulkan driver, and the validation layers
are not installed on devices (see *Logs and debugging*).

**Check.**

```powershell
glslc --version
```

```
shaderc v2023.8 v2024.4
...
Target: SPIR-V 1.0
```

### The device

A real phone, connected by USB. (The emulator's Vulkan support varies; it isn't used here.)

Checked with: Samsung Galaxy S25 (SM-S931B), Android 17 (API 37), Snapdragon 8 Elite (SM8750)
with an Adreno 830 GPU, Vulkan 1.3, screen 1080×2340.

**Install.** On the phone, turn on USB debugging (the steps are Samsung's; other phones name
things slightly differently):

1. *Settings → About phone → Software information*: tap **Build number** seven times (and
   confirm with the PIN). *Developer options* appear in *Settings*.
2. *Settings → Developer options*: turn on **USB debugging**.
3. Connect the phone (or unplug and reconnect it). The phone asks **Allow USB debugging?** with
   the computer's key fingerprint: tick *Always allow from this computer* and tap **Allow**.

**Configure.** Nothing on the computer: Windows' own driver handles `adb` for this phone.

Without USB debugging, Windows sees the phone only as a media device (it shows in Explorer by its
name) and `adb devices` lists nothing. In *Device Manager* (or `Get-PnpDevice` in PowerShell),
the phone's USB device then has only a portable device (MTP) and a serial (modem) interface; with
USB debugging on, it gains an ADB interface.

**Check.**

```powershell
adb devices -l
```

```
List of devices attached
RFCY50LYQGM            device product:pa1qxeea model:SM_S931B device:pa1q transport_id:1
```

`device` in the second column means ready; `unauthorized` means the *Allow USB debugging?*
prompt on the phone wasn't accepted yet.

Then what the phone is, and that it has Vulkan:

```powershell
adb shell getprop ro.build.version.sdk       # API level: 37 (Android 17); the app needs 30 or more
adb shell getprop ro.product.cpu.abilist     # arm64-v8a: what the app is built for
adb shell pm list features | Select-String vulkan
```

```
feature:android.hardware.vulkan.compute
feature:android.hardware.vulkan.level=1
feature:android.hardware.vulkan.version=4206592
feature:android.software.vulkan.deqp.level=132645633
```

`vulkan.version` is the Vulkan version packed as a number: `4206592` is `0x403000`, Vulkan 1.3.
The engine needs 1.0 (`4194304`, `0x400000`) or more.

## Building and running

### Building the APK and running it

The test app's Android project is in `apps\testapp\android`. Once, before the first build, write
its `local.properties` (where the SDK is; not committed, as it differs per machine; Android
Studio writes it too when it opens the project):

```powershell
cd apps\testapp\android
Set-Content local.properties "sdk.dir=$($env:LOCALAPPDATA -replace '\\','\\' -replace ':','\:')\\Android\\Sdk" -Encoding ascii
Get-Content local.properties    # sdk.dir=C\:\\Users\\<you>\\AppData\\Local\\Android\\Sdk
```

Then, with the phone connected (see *The device*):

```powershell
.\gradlew.bat installDebug
adb shell am start -n com.kashikume.feather.testapp/.MainActivity
```

`installDebug` builds the APK and installs it on the phone (`assembleDebug` only builds it, into
`app\build\outputs\apk\debug\app-debug.apk`). `am start` starts it; tapping *Feather test app* on
the phone does the same.

- The first build downloads Gradle 9.9.1 (the wrapper checks its SHA-256), the Android Gradle
  plugin and the AndroidX libraries, and builds every Rust dependency for Android: about three
  minutes here. Later builds take seconds when only a little changed.
- Gradle runs `cargo ndk` itself (`cargoNdkDebug`; see *The Gradle project*). It builds Rust
  **optimized** (`--release`) even for the debug APK: unoptimized Rust is too slow on a phone.
  For a Rust debug build: `.\gradlew.bat installDebug -Pfeather.rustProfile=debug`.
- The debug APK is signed with Android's debug key, created on first use in
  `%USERPROFILE%\.android\debug.keystore`. A release APK needs a key of its own (see
  *A release APK*).

The build ends with two notices that need no action:

- `Deprecated Gradle features were used in this build, making it incompatible with Gradle 10.`
  (`--warning-mode all` shows it is `Configuration.setVisible`, called by the Android Gradle
  plugin itself, not by this project's scripts; the plugin's next versions are expected to
  drop it.)
- `Consider enabling configuration cache`: a speed-up not set up yet.

The APK's contents take about 21 MB: in a debug APK, the AndroidX libraries' unshrunk Java code
(`classes.dex`, 8.6 MB); the PNG atlases (7.5 MB, stored as they are); the Rust library (2.7 MB
once Gradle strips its symbols); and the meshes, 9.8 MB of uncompressed `.fmesh` files that the
APK deflates to 1.1 MB (as OBJ files they were 32 MB, 6 MB deflated; see
[fmesh-format.md](fmesh-format.md)). After incremental builds the file itself can be larger
than its contents (28.9 MB on 2026-11-12).

### A release APK

**For release speed, the debug APK is enough.** Gradle builds the Rust library with `--release`
for both variants (unless `-Pfeather.rustProfile=debug`), so `.\gradlew.bat installDebug`
already gives optimized Rust, with the validation layers off (see *Validation layers*). The
only differences in a debug APK are Android's own: it is marked debuggable and signed with the
debug key. The frame rates and memory measurements in this document were taken that way.

**A real release APK** (to share, or for a store) must be signed with a key of its own. Signing
isn't set up in the Gradle project yet; a script builds and signs instead.

1. Make a key, once, with `keytool` from Android Studio's JDK. Keep it outside the repository,
   with a backup: an app signed with a lost key can't be updated.

   ```powershell
   & "$env:JAVA_HOME\bin\keytool.exe" -genkeypair -v -keystore <path>\android-feather-rs-testapp.ks `
     -alias feather-testapp -keyalg RSA -keysize 4096 -validity 10000
   ```

   It asks for a password and the certificate's name fields.

2. Build, sign and install, from `apps\testapp\android`:

   ```powershell
   .\build-release.ps1 -Keystore <path>\android-feather-rs-testapp.ks -Install
   ```

   It asks for the key's password and leaves the signed APK in
   `app\build\outputs\apk\release\app-release.apk` (18 MB on 2026-11-14). Without `-Install` it
   only builds and signs.

`build-release.ps1` takes:

| Parameter | Environment variable | Default |
|---|---|---|
| `-Keystore` | `FEATHER_RELEASE_KEYSTORE` | none: required |
| `-Alias` | `FEATHER_RELEASE_KEY_ALIAS` | `feather-testapp` |
| (password) | `FEATHER_RELEASE_KEY_PASSWORD` | `apksigner` asks for it |

With the keystore in `FEATHER_RELEASE_KEYSTORE` (set it for the user like `JAVA_HOME` in
*Setup*), `.\build-release.ps1 -Install` is enough. The password variable is read by
`apksigner` itself (`--ks-pass env:...`), so it never appears on a command line; still, prefer
the prompt on a shared machine. The SDK is found through `ANDROID_HOME`, else `local.properties`,
else `%LOCALAPPDATA%\Android\Sdk`.

The script does what these commands do by hand:

```powershell
.\gradlew.bat assembleRelease                      # app\build\outputs\apk\release\app-release-unsigned.apk
$bt = (Get-ChildItem "$env:LOCALAPPDATA\Android\Sdk\build-tools" | Sort-Object Name | Select-Object -Last 1).FullName
& "$bt\apksigner.bat" sign --ks <path>\android-feather-rs-testapp.ks --ks-key-alias feather-testapp `
  --out app\build\outputs\apk\release\app-release.apk app\build\outputs\apk\release\app-release-unsigned.apk
& "$bt\apksigner.bat" verify --print-certs app\build\outputs\apk\release\app-release.apk
adb install -r app\build\outputs\apk\release\app-release.apk
```

- Android doesn't install the unsigned APK.
- `--ks-key-alias` must match `keytool`'s `-alias`; `apksigner` picks the alias itself only when
  the keystore holds one key.
- With build-tools 37.0.0, `apksigner` prints `WARNING: A restricted method in java.lang.System
  has been called` (from its own Java library, on a newer JDK): harmless.
- If the debug build is already on the phone, uninstall it first (`adb uninstall
  com.kashikume.feather.testapp`): Android refuses to replace an app signed with a different
  key, and the other way round when going back to the debug build. The script stops with this
  hint when `adb install` fails.

**Later: signing in Gradle.** A `signingConfigs { create("release") { ... } }` block in
`app/build.gradle.kts`, reading the keystore's path and passwords from
`%USERPROFILE%\.gradle\gradle.properties` (so no secrets go into the repository), would let
`.\gradlew.bat installRelease` build, sign and install in one step. It is in the open Android
items ([todo/android-plan.md](todo/android-plan.md), *Release signing*).

### Checking that the code compiles for Android

From the workspace root:

```powershell
cargo ndk -t arm64-v8a check -p feather -p feather-ui
```

It ends with `Finished`. This is the quick check that a change didn't break the Android build,
without a device or Gradle.

Always go through `cargo ndk`: a plain `cargo check --target aarch64-linux-android` fails (see
*Troubleshooting*), because building for Android compiles some C++ (GameActivity's native part,
inside the `android-activity` crate) with the NDK's compiler, which only `cargo ndk` sets up.

Android builds go to `target\aarch64-linux-android\`, next to the Windows ones in
`target\debug\` and `target\release\`, so switching between the two doesn't rebuild everything.

### Building the app's library alone

The APK build (Gradle) runs this itself; on its own it is a quicker way to see that the whole app
builds for Android:

```powershell
cargo ndk -t arm64-v8a build -p testapp --lib
```

`--lib` builds only the library (the `testapp` binary is for Windows). The first build takes a
few minutes (every dependency is built for Android); later ones only rebuild what changed. It
produces, under `target\aarch64-linux-android\debug\`:

- `libfeather_testapp.so`: the app, about 65 MB in a debug build (debug information; release
  builds are much smaller);
- `assets\`: the assets, built by `build.rs` exactly as for Windows (149 files for the test app
  here).

Add `--release` for a release build (in `...\release\`).

To look inside the library, the NDK has LLVM's tools (in
`%LOCALAPPDATA%\Android\Sdk\ndk\<version>\toolchains\llvm\prebuilt\windows-x86_64\bin`):

```powershell
llvm-readelf -d target\aarch64-linux-android\debug\libfeather_testapp.so          # NEEDED: the libraries it needs
llvm-nm -D --defined-only target\aarch64-linux-android\debug\libfeather_testapp.so # its exported symbols
```

It needs only Android's system libraries (`liblog.so`, `libandroid.so`, `libdl.so`, `libm.so`,
`libc.so`): GameActivity's C++ code is linked with the C++ runtime statically, so no
`libc++_shared.so` has to go into the APK. It exports `android_main` and GameActivity's entry
points (`GameActivity_onCreate`, `Java_com_google_androidgamesdk_GameActivity_...`), which the
Java side calls.

### What runs on a phone

Checked on the Galaxy S25 (see *The device*), with the debug APK (Rust built optimized):

- All 23 demos of the test app draw as on Windows, with the HUD; the HUD's buttons switch demos
  by touch.
- Frame rate: one frame per display refresh (120 fps on this phone) for every demo but the two
  City demos (25–45 fps) and Scrolling (about 65 fps).
- Going to the background and back keeps the demo where it was; back leaves the app.

Not checked yet: turning the phone to the other landscape side, and locking and unlocking the
screen.

## Logs and debugging

### Reading the log

The app's log goes to the phone's log (logcat), which `adb` shows:

```powershell
adb logcat -c                       # clear what is there
adb logcat -s feather:V GameActivity:V AndroidRuntime:E libc:F DEBUG:F
```

- `feather`: the engine's and the app's log (the tag set in `android_main`);
- `GameActivity`: the activity loading the library and its lifecycle;
- `AndroidRuntime`, `libc`, `DEBUG`: crashes (Java exceptions, native signals, and the native
  crash report with its backtrace).

`adb logcat -d` prints what is there and stops, instead of following. A start of the test app
looks like this (on the Galaxy S25):

```
I GameActivity: Looking for library libfeather_testapp.so
I GameActivity: Found library libfeather_testapp.so. Loading...
I feather : feather_testapp::android: Starting the feather test app for Android.
I feather : feather_testapp::testapp::testapp: Demo 0: Viking room
I feather : feather::physicaldevice: Selected physical device (`Adreno (TM) 830`).
I feather : feather::swapchain: Surface: current extent 2340x1080, image extent 1x1 to 4096x4096, window 2340x1080, current transform ROTATE_90, supported transforms IDENTITY | ROTATE_90 | ..., composite alpha INHERIT, 4 to 64 images
I feather : feather::swapchain: Swapchain: R8G8B8A8_SRGB SRGB_NONLINEAR, 2340x1080, FIFO, transform IDENTITY, composite alpha INHERIT
```

and back, leaving the app:

```
I feather : feather::app: Exit requested.
I feather : feather_testapp::android: The feather test app has ended.
I Zygote  : Process 31310 exited cleanly (0)
```

A screenshot of the phone, into a file (from Git Bash: PowerShell's `>` would corrupt the
image):

```bash
adb exec-out screencap -p > phone.png
```

### Logging on Android

On Windows the test app logs to the terminal through `pretty_env_logger` (`RUST_LOG` sets the
level). On Android, `android_main` sends the `log` crate's output to Android's log (logcat)
through `android_logger`, at level `info` and above, with the tag `feather` (as the C++ engine's
`feather-Logs-android`).

A panic is logged too, at `error` level, with its message and source location: `android_main`
sets a panic hook, since Android would otherwise show only that the process aborted.

### Validation layers

Debug builds turn on Vulkan's validation layers (`VK_LAYER_KHRONOS_validation`), which check
every Vulkan call and log what is wrong (see `feather::instance` lines in the log). Release
builds never use them.

| Build   | Windows                                              | Android                                   |
|---------|------------------------------------------------------|-------------------------------------------|
| debug   | **required**: from the Vulkan SDK; start-up fails without them (`Validation layer requested but not supported.`) | used if the APK carries them; otherwise a warning, and the app runs without them |
| release | off                                                  | off                                       |

Android devices don't have the validation layers, and the APK doesn't carry them yet, so a debug
build on a device logs at start-up:

```
Validation layer VK_LAYER_KHRONOS_validation not found; running without validation.
```

Problems in Vulkan use are therefore found on Windows: run the same demo there in a debug build
first. (Packing the layers into debug APKs is planned: see the plan's *Later*.)

### Surface and swapchain

At start-up and on each resume, the engine logs what the window's surface offers and what it
chose (`feather::swapchain`). On this Windows machine:

```
Surface: current extent 1280x960, image extent 1x1 to 16384x16384, window 1280x960, current transform IDENTITY, supported transforms IDENTITY, composite alpha OPAQUE, 2 to 8 images
Surface formats: [(R8G8B8A8_UNORM, SRGB_NONLINEAR), (R8G8B8A8_SRGB, SRGB_NONLINEAR), (B8G8R8A8_UNORM, SRGB_NONLINEAR), (B8G8R8A8_SRGB, SRGB_NONLINEAR), (R16G16B16A16_SFLOAT, SRGB_NONLINEAR)]; present modes: [IMMEDIATE, MAILBOX, FIFO, FIFO_RELAXED]
Swapchain: B8G8R8A8_SRGB SRGB_NONLINEAR, 1280x960, FIFO, transform IDENTITY, composite alpha OPAQUE
```

These are the first lines to read when the image on a device looks wrong. What the engine
chooses, and what typically differs on Android:

| Choice          | Rule                                                        | Typical on Android |
|-----------------|-------------------------------------------------------------|--------------------|
| Format          | `B8G8R8A8_SRGB`, else `R8G8B8A8_SRGB`, else the first one    | `R8G8B8A8_SRGB` |
| Present mode    | `FIFO` (always there); `MAILBOX`, else `IMMEDIATE`, when the app asks for uncapped frames | `FIFO` (vsync) |
| Composite alpha | `OPAQUE`, else `INHERIT`, ...                                | often only `INHERIT` |
| Transform       | `IDENTITY` when supported, else the surface's current one    | `IDENTITY`, with current `ROTATE_90` or `ROTATE_270` on a phone in landscape |
| Extent          | the surface's current extent; the window's size when the display is rotated and the image isn't | the window's (landscape) size |

- **Format.** If the chosen format isn't an `_SRGB` one, colors come out too dark: the shaders
  write linear colors and expect the format to encode them.
- **Present mode.** `FIFO`: one frame per display refresh, with evenly spaced updates, on both
  platforms. An app can ask for as many frames as the GPU can draw
  (`FeatherApp::frame_pacing`, `FramePacing::Uncapped`): then it is `MAILBOX`, which shows the
  newest at each refresh. The Galaxy S25 offers it, and the test app ran at 650 frames a second,
  nearly all of them never shown, costing battery and heat; so the test app never asks for it on
  Android, not even for demo 26's runs.
- **Transform.** A phone's natural orientation is portrait, and the test app is landscape, so
  the display is rotated. The engine draws the image unrotated and lets Android's compositor
  rotate it, which costs the compositor a little work (drawing pre-rotated is in the plan's
  *Later*). Android then reports every present as *suboptimal*; the engine knows it chose this
  and doesn't recreate the swapchain for it (otherwise it would, every frame).

### Device features

Some Vulkan features the engine uses are optional on Android GPUs. The engine turns each on only
when the device has it, and logs what it found at start-up:

```
Selected physical device (`Qualcomm(R) Adreno(TM) X1-85 GPU`).
MSAA samples: _4
Device features: DeviceFeatures { sampler_anisotropy: true, max_sampler_anisotropy: 16.0, sample_rate_shading: false }
```

(That is this Windows machine's GPU.) Without a feature, rendering still works, slightly less
smooth:

- `sampler_anisotropy`: textures seen at a slant are blurrier (no anisotropic filtering);
  `max_sampler_anisotropy` caps how much is used (at most 16).
- `sample_rate_shading`: with MSAA, the inside of textured surfaces is less smooth; edges are
  still antialiased. It is off unless the app asks for it (`RenderSettings::sample_shading`,
  from `FeatherApp::render_settings`), as it runs the fragment shader several times per pixel;
  the log then shows `false` even when the device has it.

MSAA uses at most 4 samples per pixel by default (`RenderSettings::max_msaa_samples`), the
largest count up to that which the device supports.

The multisampled color and depth images are only used inside the render pass (never stored), so
they are transient and take lazily allocated memory when the device has it, as phone GPUs do.
It is then never committed, since the GPU keeps them in its tile memory. The log shows it:

```
Transient 2340x1080 image (R8G8B8A8_SRGB, _4): lazily allocated memory, 41119744 bytes.
Transient 2340x1080 image (D32_SFLOAT, _4): lazily allocated memory, 41119744 bytes.
```

On the Galaxy S25 this saves about 80 MB of graphics memory (`adb shell dumpsys meminfo
com.kashikume.feather.testapp`, `GL mtrack`).

## Making an app run on Android


### How the engine runs on Android

The engine uses [winit](https://github.com/rust-windowing/winit) for the window and events on
every platform. On Android, winit runs on top of the
[`android-activity`](https://github.com/rust-mobile/android-activity) crate, with its
**GameActivity** backend: the workspace's `Cargo.toml` turns it on with winit's
`android-game-activity` feature. The feature only matters when building for Android; Windows
builds are unchanged.

`android-activity` contains GameActivity's native code, so the app's Java side has to use the
same GameActivity version. The versions go together:

| winit  | `android-activity` | GameActivity (native, bundled) | Java side                               |
|--------|--------------------|--------------------------------|-----------------------------------------|
| 0.30   | 0.6.1              | 4.4.0                          | `androidx.games:games-activity:4.4.0`   |
| 0.29   | 0.5.2              | 2.0.2                          | `androidx.games:games-activity:2.0.2`   |

The engine uses winit 0.30 (0.30.13 with a fix for Windows, see `[patch.crates-io]` in the
workspace's `Cargo.toml`; its Android part is the released one). When upgrading winit (or `android-activity`), check which
GameActivity the new `android-activity` bundles (`#define GAMEACTIVITY_*_VERSION` in its
`GameActivity.h`, or its changelog) and change the Java side to match.

`feather` re-exports `android-activity`'s `AndroidApp` as `feather::AndroidApp` (Android only):
the handle to the running activity that `android_main` receives. Apps use it from there and don't
need `android-activity` in their own `Cargo.toml`.

The Vulkan surface (what the engine draws into) is made from the window by `feather::surface`.
`vulkanalia`, the Vulkan bindings, makes surfaces for Windows, Linux and macOS windows but not
Android ones, so on Android the engine makes it itself from the window's `ANativeWindow`, with
the `VK_KHR_android_surface` extension.

### The app as a library, and `android_main`

On Windows an app is an executable with a `main`. On Android the system starts a Java activity,
which loads the app as a shared library (`.so`) and calls its entry point, `android_main`, on a
thread of its own. So an app that runs on both is a **library** with the app's code, plus a
small `main.rs` for Windows and an `android_main` for Android. The test app is laid out so:

| File             | What                                                                |
|------------------|---------------------------------------------------------------------|
| `src/lib.rs`     | the library: the demos (`testapp` module), and `android` on Android |
| `src/main.rs`    | Windows: command line, logging, window, `App::run`                  |
| `src/android.rs` | Android: `android_main`                                             |

In its `Cargo.toml`:

```toml
[lib]
name = "feather_testapp"
crate-type = ["rlib", "cdylib"]

[target.'cfg(target_os = "android")'.dependencies]
android_logger = "0.15"
```

- `cdylib` makes the shared library (`libfeather_testapp.so`; on Windows a
  `feather_testapp.dll`, unused); `rlib` lets `main.rs` use the library.
- The library has its own name, not the package's (`testapp`): on Windows, a library and a
  binary of the same name would write clashing `.pdb` files. The Android side loads it by this
  name (`feather_testapp`).
- Log lines from the app's code now name the library (`feather_testapp::testapp::...`), on
  Windows too.

`android_main` (in `src/android.rs`) does what `main` does on Windows, with Android's pieces:

```rust
#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(/* level info, tag "feather" */);
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
    if let Err(e) = run(app) {
        log::error!("{e:#}");
    }
    unsafe { _exit(0) }   // see below
}

fn run(app: AndroidApp) -> Result<()> {
    let event_loop = EventLoop::builder().with_android_app(app.clone()).build()?;
    let assets = Box::new(AndroidAssetsProvider::new(&app));
    // The app's internal storage: the demo shown last is kept there.
    let storage = Box::new(DirStorageProvider::android(&app)?);
    let test_app = TestApp::new(assets, storage, Dialogs::android(&app), None)?;
    let window = Window::default_attributes().with_title(test_app.window_title().unwrap_or_default());
    App::run(event_loop, window, Box::new(test_app))
}
```

- `#[no_mangle]`: `android-activity` calls the function by its plain name.
- The event loop is built **with the `AndroidApp`** (`EventLoopBuilderExtAndroid`), so winit
  gets the activity's events.
- The app passes only the window's attributes: the engine makes the window on the first
  `resumed`, as winit 0.30 requires; on Android the native window (and so the Vulkan surface)
  exists only from then on (see *Lifecycle*).
- Assets come from the APK (`AndroidAssetsProvider`), the app's files from its internal storage
  (`DirStorageProvider::android`); see *Assets* and *Storage*. Its file
  dialogs need the `AndroidApp` too (see *File dialogs*).
- There is no command line on Android: the app starts with the demo shown last (`None`), or
  demo 0 the first time.
- The process ends at the end: Android may call `android_main` again in the same process for a
  new activity, and winit can't make a second event loop in one process. With C's `_exit`, not
  `std::process::exit`: the latter runs C++ static destructors, and GameActivity's
  (`GameTextInput`) then aborts the process on a stale JNI reference (see *Troubleshooting*).

### Leaving the app

Back (the button or the gesture) ends the app, as GuitarPrompter does. It takes the two sides:

1. `MainActivity`'s back callback calls `nativeRequestExit()`, a native method that the Rust
   library exports under its JNI name
   (`Java_com_kashikume_feather_testapp_MainActivity_nativeRequestExit`, in `android.rs`). It
   calls `feather::app::request_exit()`.
2. The callback then finishes the activity (`finish()`).
3. On the Rust side, `App::run`'s loop sees the request and ends: the engine and the app are
   destroyed (`on_destroy`, the Vulkan objects), `android_main` returns and ends the process.

Finishing the activity alone isn't enough: winit 0.30 doesn't end its loop when the activity is
destroyed on Android (it logs a *TODO* and carries on), so `android_main` would never return,
and the process would stay, frozen, until Android killed it; opening the app again in that
process would fail. The JNI name depends on the activity's package and class: an app with
another package exports its own `Java_<package>_<class>_nativeRequestExit`.

Leaving by the *recent apps* screen (swiping the app away) kills the process without any of
this, which is fine: nothing needs saving.

### The Gradle project

`apps\testapp\android` is a standard Android project, written for current versions (checked in
November 2026; GuitarPrompter's project is older and was not copied):

```
apps/testapp/android/
  settings.gradle.kts           repositories, the project's name, its one module (app)
  build.gradle.kts              the plugin, declared for the module
  gradle.properties             memory for Gradle
  gradle/libs.versions.toml     every version, in one place
  gradlew, gradlew.bat, gradle/wrapper/   the Gradle wrapper (downloads Gradle 9.9.1)
  build-release.ps1             builds and signs the release APK (see *A release APK*)
  local.properties              where the SDK is (per machine, not committed)
  .gitignore, .gitattributes
  app/
    build.gradle.kts            the app: SDK levels, dependencies, the cargo task
    src/main/AndroidManifest.xml
    src/main/kotlin/com/kashikume/feather/testapp/MainActivity.kt
    src/main/res/values/strings.xml, themes.xml
    src/main/res/mipmap-anydpi/ic_launcher.xml, src/main/res/drawable/ic_launcher_*.xml
                                the launcher icon (see *The launcher icon*)
```

| What                       | Version          | Why                                                     |
|----------------------------|------------------|---------------------------------------------------------|
| Gradle                     | 9.9.1            | latest; runs on Android Studio's JDK 25 (9.1 or newer)  |
| Android Gradle plugin      | 9.5.1            | latest; needs Gradle 9.6.0 or newer; Kotlin built in    |
| `compileSdk` / `targetSdk` | 37 (Android 17)  | latest                                                  |
| `minSdk`                   | 30 (Android 11)  | a recent floor; the engine needs only Vulkan 1.0        |
| NDK (`ndkVersion`)         | 30.0.16248370    | Gradle strips the Rust library's symbols with its tools |
| GameActivity               | 4.4.0            | must match the Rust side (see *How the engine runs on Android*); 4.4.2 is newer but not what `android-activity` 0.6.1 was built with |
| AppCompat                  | 1.8.0            | latest; GameActivity is an `AppCompatActivity`          |
| AndroidX Core              | 1.19.1           | latest; full screen (`WindowInsetsControllerCompat`)    |

The Android Gradle plugin 9 compiles Kotlin itself: there is no Kotlin plugin, and the Kotlin
sources are in `src/main/kotlin`.

**The cargo task.** `app\build.gradle.kts` defines `CargoNdkTask`, registered once per build
variant (`cargoNdkDebug`, `cargoNdkRelease`). It runs, from the workspace's root:

```powershell
cargo ndk -t arm64-v8a -P 30 -o <task output>\jniLibs build -p testapp --lib --release
```

and then copies `target\aarch64-linux-android\release\assets` into `<task output>\assets`.
Through the Android Gradle plugin's variant API (`androidComponents.onVariants`, with
`addGeneratedSourceDirectory`), its two output directories become the APK's native libraries
and assets: Gradle runs the task before packing, and nothing is written into `src\`. The assets
are copied afresh each time, so assets deleted from the sources don't linger in the APK (they do
in `target\...\assets`, which `build.rs` never empties). The task runs on every build; Cargo
decides what to rebuild.

**`AndroidManifest.xml`:**

- `<uses-feature android:name="android.hardware.vulkan.version" android:version="0x400000"
  android:required="true"/>`: the app needs Vulkan 1.0 (Google Play hides it from devices
  without).
- One activity, `.MainActivity`, the launcher's entry (`MAIN` / `LAUNCHER`).
- `android:screenOrientation="sensorLandscape"`: landscape, either way up. (On large screens,
  Android 16 and later ignore orientation locks of apps targeting 36 or more; on phones it
  holds.)
- `android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|keyboard|keyboardHidden|navigation|density|uiMode"`:
  the activity is never recreated for these changes; it is told and goes on (the window's new
  size reaches the engine as a resize). Recreating it would start a second `android_main` in the
  process, which winit refuses.
- `<meta-data android:name="android.app.lib_name" android:value="feather_testapp"/>`: the
  library GameActivity loads (`libfeather_testapp.so`) and whose `android_main` it calls.

**`MainActivity.kt`** is a `GameActivity` that only sets up the window:

- edge to edge (`enableEdgeToEdge()`), and the status and navigation bars hidden with
  `WindowInsetsControllerCompat` (a swipe from the edge shows them for a moment); hidden again
  whenever the activity gets the focus back, as dialogs and notifications bring them back;
- the screen kept on (`FLAG_KEEP_SCREEN_ON`);
- back, through `onBackPressedDispatcher` (see *Leaving the app*). Apps targeting Android 16 or
  later get back only through these callbacks (predictive back), not as `KEYCODE_BACK` or
  `onBackPressed()`; without a callback, Android would move the app to the background;
- a mouse's events passed to the engine as a mouse's (see *Mouse*);
- the window's insets and a new density passed to the engine (see *Scale factor and safe area*);
- keys, and the text typed with the on-screen keyboard, passed to the engine (see *Text input*);
- the file picker's answers passed on (see *File dialogs*).

**The theme** (`themes.xml`) is `Theme.AppCompat.NoActionBar` (GameActivity needs an AppCompat
theme), with a black window background (before the first frame) and
`windowLayoutInDisplayCutoutMode` `always`, so the image goes under the camera cut-out too.

To make another app's Android project from this one, change: the package and application id
(`namespace`, `applicationId`, the Kotlin files' package and folder), the library's name (in the
manifest's `lib_name`, and `-p testapp` in the cargo task), the JNI names of
`nativeRequestExit`, `nativeMouseEvent`, `nativeWindowInsets`, `nativeDensity`, `nativeMultiWindow`, `nativeKeyEvent`, `nativeTextEdited`,
`nativeTextAction`, `nativeKeyboardClosed`, `nativeKeyboardArea` and `nativeActivityResult` on the Rust side, and the app's name in `strings.xml`.

### The launcher icon

The test app's icon is a feather on a sky gradient, an **adaptive icon**
(`res/mipmap-anydpi/ic_launcher.xml`): a background layer (`res/drawable/ic_launcher_background.xml`,
the gradient as a vector drawable filling the square) and a foreground layer
(`res/drawable/ic_launcher_foreground.xml`, the feather as vector paths), which the launcher
cuts to its own shape and may move or scale a little. Everything that matters stays within the
middle 66 × 66 of the 108 × 108 square. As the app needs API 30 and adaptive icons came with
API 26, no PNGs per density are needed. The manifest names it (`android:icon` and
`android:roundIcon` on `<application>`).

The three files are made, with the Windows icon, by one script, so both platforms show the same
feather:

```
python tools/scripts/make_feather_icon.py apps/testapp/icon apps/testapp/android/app/src/main/res
```

To change the icon, change the script (its colours and shapes are at the top) and run it again;
the generated files are committed, so building doesn't need Python.

### Assets

An app reads its assets (shaders, atlases, meshes, scene files) through an `AssetsProvider`, so
the same code works on both platforms:

| Platform | Provider                | Where assets are read from                                 |
|----------|-------------------------|------------------------------------------------------------|
| Windows  | `WindowsAssetsProvider` | files in `assets\` next to the executable                  |
| Android  | `AndroidAssetsProvider` | the APK's `assets/` directory, through Android's `AAssetManager` |

On Windows, `create_assets_provider("assets")` makes the provider. On Android, the app builds it
in `android_main` from the `AndroidApp` it receives, and hands it to the app the same way:

```rust
let assets: Box<dyn AssetsProvider> = Box::new(AndroidAssetsProvider::new(&app));
```

Asset names are the same on both: paths relative to the assets root with `/` separators, e.g.
`"demo_000_viking_room_shader.vert.spv"`. Inside the APK they are read-only, and the APK holds
exactly what `build.rs` put in the `assets\` directory (copied afresh by the cargo task: see
*The Gradle project*).

Meshes are `.fmesh` files made from the OBJs by `build.rs`. For an Android target
(`CARGO_CFG_TARGET_OS` is `android`), `feather_build::build_meshes` writes them uncompressed:
the APK deflates its assets anyway, and the device then inflates each mesh only once. Their load
times appear in logcat: `N meshes built in X ms` per scene file (see
[fmesh-format.md](fmesh-format.md#measurements-and-decisions)).

A missing asset fails with `asset <name> not found in the APK`.

### Storage

The app's own files (state, settings) go through a `StorageProvider` (see the README's
*Storage*). On Android, `android_main` makes it from the `AndroidApp`:

```rust
let storage: Box<dyn StorageProvider> = Box::new(DirStorageProvider::android(&app)?);
```

It keeps the files in the app's **internal storage**, `AndroidApp::internal_data_path()`:
`/data/data/<package>/files` (also seen as `/data/user/0/<package>/files`). Android's rules for
it:

- **Private**: only the app can read it; no permission is needed.
- **Removed on uninstall** (and by *Clear storage* in the app's settings). An update
  (`installDebug`, `adb install -r`) keeps it.
- **Backed up**: the manifest doesn't turn off `android:allowBackup`, so Android's Auto Backup
  copies these files to the user's Google account and restores them when the app is installed
  again (e.g. on a new phone).
- **The process may be killed in the background** without `on_destroy`: save in
  `FeatherApp::on_suspended` or as soon as something changes.

To see the files of a debug build:

```powershell
adb shell run-as com.kashikume.feather.testapp ls files
adb shell run-as com.kashikume.feather.testapp cat files/state.json
```

(`run-as` works for debuggable APKs only.) To check that state survives the process being
killed in the background: switch demos, press home, then

```powershell
adb shell am kill com.kashikume.feather.testapp
```

and open the app again: it shows the same demo.

The city benchmark (demo 26) writes each run's report there, as `bench/<unix time>_<level>.json`.
To list and fetch them:

```powershell
adb shell run-as com.kashikume.feather.testapp ls files/bench
adb exec-out run-as com.kashikume.feather.testapp cat files/bench/<name>.json > <name>.json
```

(`exec-out` passes the file through unchanged; `adb shell` may change line ends.) The debug APK
is the one to measure: its Rust code is optimized (see *A release APK*), and `run-as` works for
it. The summary is in the log too: `adb logcat -s feather:V` shows it after
`Benchmark run done`.

### File dialogs

The dialogs of `feather-files` (see the README's
[Files the user chooses](../README.md#files-the-user-chooses)) are Android's own file picker, the
Storage Access Framework. Android gives the picker's answer to the activity, so each app adds this;
the rest is in the crate. **The manifest needs nothing**, no storage permission either.

1. `Cargo.toml`, beside `feather`:

   ```toml
   feather-files = { git = "https://github.com/kashikume/feather.rs" }
   ```

2. `android.rs`, where the app is made: `feather_files::Dialogs::android(&app)`, with the
   `AndroidApp`, in place of `Dialogs::new()`.

3. `android.rs`, the native method. Its name has the package and the class of the app's activity:

   ```rust
   #[no_mangle]
   unsafe extern "system" fn Java_com_kashikume_feather_testapp_MainActivity_nativeActivityResult(
       env: *mut std::ffi::c_void,
       _this: *mut std::ffi::c_void,
       request_code: i32,
       result_code: i32,
       data: *mut std::ffi::c_void,
   ) {
       feather_files::android::activity_result(env, request_code, result_code, data);
   }
   ```

   In a crate of edition 2024 it is `#[unsafe(no_mangle)]`, and the call goes in `unsafe { }`.

4. `MainActivity.kt`, an import and two members of the class:

   ```kotlin
   import android.content.Intent
   ```

   ```kotlin
   @Deprecated("Deprecated in Java")
   override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
       @Suppress("DEPRECATION")
       super.onActivityResult(requestCode, resultCode, data)
       nativeActivityResult(requestCode, resultCode, data)
   }

   private external fun nativeActivityResult(requestCode: Int, resultCode: Int, data: Intent?)
   ```

Tried on a Galaxy S25 (2027-01-01); what is left to try is in
[todo/android-plan.md](todo/android-plan.md).

How it behaves here:

- **The app is in the background** while the picker is open (`on_suspended`). The answer can come
  before `on_resumed`; it waits in `Dialogs` until the app asks for it in a frame.
- **Killed meanwhile**: the app starts as always, and the answer to the process that is gone is
  dropped. The user chooses again.
- **Any file can be picked**: Android filters by MIME type, and has none for `.gpd` or `.gp5`. The
  extension is checked afterwards; another is `Answer::WrongKind`.
- **Access that lasts**: the app takes the grant for reading and writing that the picker offers, so a
  handle kept as text should open after the app ended and after the phone restarted. A provider may
  offer only reading, or only until the restart. Android keeps at most 512 grants for an app and
  drops the oldest silently: `give_up_access` frees one.
- **Deleted, or no access**: a file deleted on the phone is `Gone`. Where Android drops a file's grant
  with the file, it can be `NoAccess` instead. Files in a chosen folder have the folder's grant.
- **Writing** empties the file, then writes it: Android has no safe replacing. A crash in between
  leaves it empty or cut short. A cloud's app uploads it later.
- **The cloud**: what can be done there is up to the provider's app. **OneDrive** offers its files to
  open, which can be written and still open after the app ended; it offers no place to save a new file
  and no folders (seen 2027-01-01). A library of songs so has to be a folder on the phone. A list
  still being fetched is waited for, up to 10 seconds; then `FolderListing::complete` is false.
- **Slow**: a provider may have to download a file. Read, write and list on a worker thread; the
  crate attaches it to the JVM.

### Touch

On Android, the engine passes touches to the app as the mouse with its left button, as
GuitarPrompter does, so an app written for the mouse (and featherui's buttons and scrollbars)
works with a finger without changes. To scroll by dragging, featherui has to know that it is a
finger: see the README's *Scrolling*. One finger is followed at a time: the first one down,
until it lifts. A second finger down meanwhile turns the touch into a pinch, passed on as
`on_zoom`, the same call the mouse wheel makes on Windows (see the README's *Zoom*).

| Finger    | `FeatherApp` calls                                             |
|-----------|----------------------------------------------------------------|
| down      | `on_mouse_moved(x, y)`, then `on_mouse_button(Left, true, x, y)` |
| moves     | `on_mouse_moved(x, y)`                                         |
| up        | `on_mouse_button(Left, false, x, y)`, `on_click` with `Left` if it didn't move, then `on_mouse_left()` |
| up, after 0.5 s without having moved | `on_mouse_cancelled()`, `on_mouse_left()`, `on_mouse_moved(x, y)`, `on_mouse_button(Right, true, x, y)`, `on_mouse_button(Right, false, x, y)`, `on_click` with `Right`, `on_mouse_left()` |
| cancelled (the system took the gesture over) | `on_mouse_cancelled()`, then `on_mouse_left()` |
| a second finger down | `on_mouse_cancelled()`, `on_mouse_left()`, then `on_zoom` with `ZoomPhase::Started`, factor 1, at the point midway between the two |
| either of the two moves | `on_zoom` with `Changed`, factor: their distance now / before, at their midpoint |
| one of the two lifts (or is cancelled) | `on_zoom` with `Ended`, factor 1; then nothing until all fingers are up |
| a third finger | nothing                                                         |
| the app goes to the background | a pinch ends (`Ended`), a press is cancelled  |

The move before the press lets hover-based UI find what is under the finger; `on_mouse_left`
after the release clears the hover, so a button doesn't stay highlighted. Positions are window
pixels from the top left, as for the mouse.

When the second finger comes, the first has already pressed the mouse. Releasing it would click
whatever is under it, so the press is cancelled instead: no release comes, and featherui's
`Hud::mouse_cancel` ends it without a click (a dragged scrollbar knob stays where it is). After a
pinch, the finger left down doesn't become the mouse, or the view would jump; the next touch
after all fingers are up does. Fingers closer than 10 pixels count as 10 apart.

**A long press** is the right click, as in Windows, decided when the finger lifts: held and then
moved, it drags with the left button. So there is no dragging with the right button by finger, and
nothing shows that it was held long enough. It counts as not moved within 8 density-independent
pixels. The time is counted up to the last frame that began with the finger down: after a slow frame
the engine hears of the lifting late, and a tap would look like a long press. Two quick taps are a
double click (`Click::count` 2); see the README's *Clicks*.

There is no hover without a press on a touch screen, no other buttons and no wheel. Two-finger
scrolling is not passed on.

On Windows, touches are not mapped: Windows already turns touch-screen touches into mouse
messages, and mapping them too could press a button twice. So a Windows touch screen doesn't
pinch. (The mapping is in
`feather::touch`, with unit tests. That Windows doesn't also deliver touches as winit touch
events alongside its mouse messages, or the other way round, hasn't been tried on a touch
screen.)

### Mouse

A mouse connected to the device (e.g. through a USB hub) works as on Windows: the same
`FeatherApp` calls for every button, clicks (`on_click`), the wheel (`on_mouse_wheel`, and `on_zoom`)
and moving without a button.

> The user tried a mouse in DeX on the Galaxy S25: right in full screen, but off by the frame in a window. That is
> corrected since (`surfaceLocation`, below). Checked on the same phone (Android 17) with mouse events injected through `adb`,
> in a floating window with a frame of 120 pixels and in full screen: the pointer is within 5 pixels at all edges of a button. Not
> tried again in DeX, nor were clicks in a window: `adb shell input mouse` sends no button, and moves only as part of a press.

winit (0.30) makes a touch of every mouse press on Android, without its button, and drops the
wheel and hover. So the activity takes the mouse's events before winit gets them:

1. `MainActivity` overrides `dispatchTouchEvent` (presses and drags) and
   `dispatchGenericMotionEvent` (the rest). Events from a mouse (`InputDevice.SOURCE_MOUSE`) go to
   its native method `nativeMouseEvent`, and no further; others to `super`. Their place is counted from the
   window's corner there, so the activity takes off where GameActivity's `mSurfaceView` is in the window
   (`getLocationInWindow`): in a window with a frame, as in DeX, the mouse was off by that frame before. Fingers
   weren't, as their events come through that view.
2. The app's library exports that method under its JNI name (`android.rs`), like
   `nativeRequestExit`. It calls `feather::androidmouse::event`.
3. The engine queues the event, wakes its loop, and makes the calls (`androidmouse.rs`).

An app whose activity lacks this still works: its mouse is a finger, as before. An app with an older copy of
`MainActivity.kt` needs `surfaceLocation` and the three lines in `passMouse` that use it.

- **Buttons**: left, right, middle and forward. The side **back** button isn't passed on: Android
  makes "back" of it, which leaves the app.
- **Leaving**: `on_mouse_left` comes 50 ms after the pointer is out, as Android also reports it
  out right before every press.
- **A finger** touching the screen takes over: a press of the mouse is cancelled and it leaves.
- **A touchpad's** two-finger scroll is a drag without a button for Android; it moves the
  pointer, and doesn't scroll.

**Mouse or finger.** `FeatherApp::on_pointer_kind` tells the app when the pointer changes between
the two (`PointerKind::Mouse`, `Touch`), before the first call from the other one; until then it is
`PointerKind::INITIAL`. Use it, not `cfg!(target_os = "android")`, where a drag should differ: a
finger pulls the view along, a mouse may turn it. The test app logs it (`Pointer: Mouse`).

On Windows the mouse can act as a finger, to try the touch interface without a phone: `testapp /touch`, and
`app::set_mouse_as_finger` for other apps (README, *The mouse as a finger*).

### Scale factor and safe area

`FeatherApp::on_display_changed` gives the app the scale factor (density / 160) and the safe area: how far
the camera cutout, the rounded corners and the visible system bars reach into the window (README, *The screen*).
winit 0.30 tells neither when it changes:

- it drops the event that the insets changed;
- its scale factor stays what it was at the start. GameActivity's native code reads the density from the
  asset manager the activity had when it was created, and Android gives the activity another one when the density
  changes.

So the activity passes both on, and whether the app is in full screen, of which winit tells nothing either:

1. `MainActivity` overrides GameActivity's `onApplyWindowInsets`, which Android calls whenever the insets
   change. It reads them, calls its native method `nativeWindowInsets`, and hands them on, unchanged, to
   `super`: GameActivity needs them too. Don't set a listener of your own on its view instead, as that would
   replace GameActivity's.
2. It overrides `onConfigurationChanged`, and passes the density to `nativeDensity`, after `super`.
3. It passes `isInMultiWindowMode` to `nativeMultiWindow`, in `onCreate` after `super`, and when Android calls
   `onMultiWindowModeChanged`: whether the app is in a window, as in DeX, or in a split screen. `display.full_screen` is
   the opposite.
4. The app's library exports these methods under their JNI names (`android.rs`). They call
   `set_insets`, `set_density` and `set_multi_window` of `feather::androiddisplay`.
5. The engine keeps the latest, adds the corners (`display.rs`), wakes its loop, and tells the app if
   something changed. The insets may come before the engine exists, or after its first frame. When both change,
   the app may be told twice, one value after the other.

**To add it to an app** made from an older copy of the test app's project, or from the tutorial's:

- `MainActivity.kt`: `onApplyWindowInsets`, `passInsets`, `cornerRadius`, `nativeWindowInsets`,
  `onConfigurationChanged` and `nativeDensity`, with the imports `android.content.res.Configuration`,
  `android.os.Build`, `android.view.RoundedCorner`, `android.view.View` and
  `androidx.core.view.WindowInsetsCompat`. The last is in AndroidX Core (`libs.core.ktx` in
  `app/build.gradle.kts`).
- `android.rs`: the functions `Java_..._MainActivity_nativeWindowInsets` and `..._nativeDensity`, renamed after
  the app's own package. (In edition 2024, `#[unsafe(no_mangle)]`.) Without them the app ends with an
  `UnsatisfiedLinkError`.
- For `display.full_screen`: `onMultiWindowModeChanged`, `nativeMultiWindow` and its call in `onCreate`, and the function
  `Java_..._MainActivity_nativeMultiWindow`. Without them it stays true in a window too.
- `AndroidManifest.xml`: `density` in `configChanges`, as it is in both projects.
- The app: `on_display_changed`.

What counts:

- **The cutout and the system bars**: the larger of the two on each edge. Hidden bars are zero, also while a swipe
  shows them for a moment; the caption bar of a window in DeX counts.
- **Rounded corners**: Android tells their radii from version 12 (API 31) on; on 11 they are taken for
  square. With a density other than the screen's own, the Galaxy S25 (Android 17) tells every window a
  radius of 0, so the corners aren't in the safe area then. Seen with `adb shell wm density 420`; the
  *Screen zoom* setting probably does the same (not tried).
- **Not in it**: the on-screen keyboard (see *Text input*), and the edges where the system takes swipes.

### Text input

`feather::textinput` and `FeatherApp::on_text_input` (README, *Text input*) on Android: the on-screen keyboard, and
physical keyboards.

> Checked on the Galaxy S25 (Android 17) with Samsung's keyboard, with taps and keys injected through `adb`. That keyboard composed
> nothing and showed no suggestions there, so composing, autocorrection and swiping are not tried, nor a real keyboard, a
> floating one, or another keyboard app. What was: [todo/text-input-plan.md](todo/text-input-plan.md).

winit 0.30 drops what the on-screen keyboard enters, and when a dead key doesn't combine with the next letter it
loses both. GameActivity has a text input of its own, which is left alone: it sends Enter twice, puts bare accents into
the text and cuts it at 5000 characters. So the activity does it:

1. **Keys**: `MainActivity` overrides `dispatchKeyEvent` and offers every key to its native method `nativeKeyEvent`, with
   the characters it types (`DeadKeys` combines accents). The engine takes those it knows, always, not only while the
   user types; back, volume and media keys go on to `super`. Android has offered the key to the on-screen keyboard
   before.
2. **The on-screen keyboard** talks to `TextInputView`, an invisible view of one pixel that has the focus between
   `textinput::start` and `stop`. It keeps a copy of the text, lets Android's `BaseInputConnection` edit it, and passes the whole
   text on after each batch of edits (`nativeTextEdited`), the action key (`nativeTextAction`), and that the user hid the
   keyboard (`nativeKeyboardClosed`).
3. **The engine** calls `startTextInput`, `setTextInput` and `stopTextInput` of the activity, on Android's main thread
   (`androidtext.rs`). Each text has a number, which comes back with the edits: those of an older text are dropped.
4. **The keyboard's height** comes from `onApplyWindowInsets` (`nativeKeyboardArea`). It is not in the safe area.

Everything but the keyboard's height comes through one queue, in the order it happened.

What counts:

- **The window keeps its size** while the keyboard is there (594 of 1080 pixels on the S25, in landscape).
- **The safe area changes with the keyboard**: Android shows the navigation bar beside it, on the S25 144 pixels at the
  right, and the app gets `on_display_changed` for it.
- **Back** hides the keyboard first (`Closed`); only the next one leaves the app.
- **After the background** and the notifications the keyboard comes back if it was there. GameActivity's surface takes the
  focus meanwhile, so `TextInputView` asks for it again. Turning the phone over also takes the keyboard away for a moment:
  the app is told of an area of 0 and right after of the new one.

**To add it to an app** made from an older copy of the test app's project, or from the tutorial's:

- `TextInputView.kt`: copy it next to `MainActivity.kt`, and change its `package` line.
- `MainActivity.kt`:
  - `TextInputView.Listener` after `GameActivity()` in the class's header, and the property `textInput`;
  - in `onCreate`, after `super.onCreate`: `textInput = TextInputView(this, this)` and
    `addContentView(textInput, ViewGroup.LayoutParams(1, 1))`;
  - `deadKeys`, `dispatchKeyEvent`, `startTextInput`, `setTextInput`, `stopTextInput`, `onTextEdited`, `onTextAction`,
    `onKeyboardClosed`, and the native methods `nativeKeyEvent`, `nativeTextEdited`, `nativeTextAction`,
    `nativeKeyboardClosed` and `nativeKeyboardArea`;
  - in `onApplyWindowInsets` (see *Scale factor and safe area*), the two lines with `Type.ime()`, before `super`;
  - the imports `android.view.KeyEvent` and `android.view.ViewGroup`.
- `android.rs`: the five functions `Java_..._MainActivity_nativeKeyEvent`, `..._nativeTextEdited`, `..._nativeTextAction`,
  `..._nativeKeyboardClosed` and `..._nativeKeyboardArea`, renamed after the app's own package.
- `AndroidManifest.xml`: nothing, if `configChanges` has `keyboard|keyboardHidden`, as in both projects.
- If the release build is shrunk (R8; the test app's isn't), keep `startTextInput`, `setTextInput` and `stopTextInput`: only
  native code calls them.
- The app: `on_text_input`, and the keys and `textinput::set` as the README says.

An app without all this gets its keys from winit as before, and nothing from the on-screen keyboard; `textinput::start` then logs that the methods are missing.

## Troubleshooting

### `cargo check --target aarch64-linux-android` fails in `android-activity`'s build script

```
error: failed to run custom build command for `android-activity v0.6.1`
...
  cargo:rerun-if-changed=game-activity-csrc/game-activity/GameActivity.h
  cargo:rerun-if-changed=game-activity-csrc/game-activity/GameActivity.cpp
```

The build script compiles GameActivity's C++ code and finds no compiler for Android. Use
`cargo ndk -t arm64-v8a check` (or `build`) instead: it points the build at the NDK's `clang`.

### `Either "game-activity" or "native-activity" must be enabled as features`

```
error: Either "game-activity" or "native-activity" must be enabled as features
   --> ...\android-activity-<version>\src\lib.rs
error[E0583]: file not found for module `activity_impl`
```

winit is used without an Android backend. The workspace's `Cargo.toml` must have
`winit = { version = "0.30", features = ["android-game-activity"] }`.

### `adb devices` lists nothing, or the install waits forever

```
- waiting for device -
```

The phone isn't connected for debugging: USB debugging is off (it can turn itself off, e.g.
after a system update), or the *Allow USB debugging?* prompt wasn't accepted, or the phone was
locked when it was connected. Check *Developer options → USB debugging* (see *The device*),
reconnect the cable, and unlock the phone. A Gradle install stuck at *waiting for device* can be
stopped with Ctrl+C.

### `Unable to strip the following libraries, packaging them as they are: libfeather_testapp.so`

The Android Gradle plugin strips native libraries with the NDK's `llvm-strip`, and doesn't know
which NDK to use. `ndkVersion` in `app\build.gradle.kts` must name an installed NDK (see
*Setup*). Without stripping the library is 4.3 MB instead of 2.7 MB in the APK; nothing else
changes.

### After back, the app's process stays (frozen) and the app fails to open again

The activity was finished but `android_main` never returned: winit 0.30 doesn't end its event
loop when the activity is destroyed on Android. The activity must ask for it before finishing,
through `nativeRequestExit()` (see *Leaving the app*). With it, the log shows
`Exit requested.` and `The feather test app has ended.` after back.

### `Fatal signal 6 (SIGABRT)` in `android_main` right after `The feather test app has ended.`

```
F libc    : Fatal signal 6 (SIGABRT), code -1 (SI_QUEUE) in tid ... (android_main), pid ... (feather.testapp)
F DEBUG   :       #04 pc ...  /apex/com.android.art/lib64/libart.so (art::JavaVMExt::JniAbort(char const*, char const*)+1752)
F DEBUG   :       #09 pc ...  base.apk (GameTextInput::~GameTextInput()+36)
F DEBUG   :       #11 pc ...  libc.so (__cxa_finalize+220)
F DEBUG   :       #14 pc ...  base.apk (std::process::exit+24)
```

The process was ended with `std::process::exit`, which runs C++ static destructors;
GameActivity's `GameTextInput` destructor then uses a JNI reference that is no longer valid, and
Android aborts. End the process with `_exit` instead (as `android.rs` does): everything that
matters was destroyed already.

### The HUD (or another long-lived scene) disappears after switching to a big scene

Seen on the Galaxy S25 with the test app's HUD after switching to the City demos: the HUD was
gone and came back only after the app went to the background and back.

Each frame's uniform data lives in a buffer that grows when a frame needs more (the log says
`Uniform buffer of swapchain image 0 grown to 256 KB (handle ... -> ...)`). Pipelines cache
their descriptor sets, which point at that buffer, and rewrite them when the buffer is
replaced. The engine used to notice the replacement by the buffer's Vulkan handle, but Android's
driver can give the new buffer the handle of the one just destroyed, and on the S25 it always
did:

```
I feather : feather::app: Uniform buffer of swapchain image 0 grown to 512 KB (handle Buffer(0xb40000770f24b7b0) -> Buffer(0xb40000770f24b7b0)).
```

so the sets kept pointing at freed memory. Scenes that are replaced (the demos) got new pipelines and were fine; the HUD,
drawn throughout, wasn't. The engine now tells buffers apart by an id of its own
(`FrameUniformBuffer::id`). Windows' driver gives new handles, so it never showed there.

In general: don't assume a Vulkan handle identifies an object after it is destroyed; on Android
handles are often addresses, and addresses get reused.

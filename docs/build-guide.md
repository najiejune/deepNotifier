# deepNotifier Build Documentation

[中文](构建文档.md) | [English](build-guide.md)

## Project Structure

```
deepNotifier/
├── src/                    # Frontend source (React + TypeScript)
│   ├── main.tsx            # Entry point, React Router mounting
│   ├── App.tsx             # Routing + Provider composition
│   ├── index.css           # Tailwind CSS entry
│   ├── components/         # UI components
│   │   ├── layout/         # Layout (TitleBar, Sidebar, MainLayout)
│   │   ├── settings/       # Settings page panels
│   │   ├── notifications/  # Notification components
│   │   ├── timer/          # Pomodoro timer components
│   │   └── ui/             # Common UI (Button, Input, Select, Toggle)
│   ├── hooks/              # React Hooks (useConfig, useTimer, useTodos, etc.)
│   ├── pages/              # Pages (Dashboard, Pomodoro, Todo, Settings)
│   ├── i18n/               # Internationalization (zh / en)
│   ├── lib/                # Utility functions (cn, tauri invoke)
│   ├── types/              # TypeScript type definitions
│   ├── marquee/            # Standalone marquee (scrolling ticker) window
│   └── toast/              # Toast popup and detail window frontend components
├── crates/dn-core/         # Shared notification models, protocol types and Rust demo
├── src-tauri/              # Rust backend (Tauri 2)
│   ├── src/
│   │   ├── lib.rs          # Tauri Builder + Plugin registration
│   │   ├── main.rs         # Program entry point
│   │   ├── commands/       # Tauri commands (IPC)
│   │   ├── config/         # Config read/write (schema, persistence)
│   │   ├── webhook/        # Webhook server (GitHub/GitLab/Bitbucket/Custom)
│   │   ├── poller/         # Polling scheduler
│   │   ├── notifier/       # Notification dispatch (sound, marquee, toast, dispatcher)
│   │   ├── dnd/            # DND (Do Not Disturb) mode management
│   │   ├── timer/          # Pomodoro timer engine
│   │   ├── todo/           # Todo management (ingest, store, server)
│   │   ├── history/        # Notification history
│   │   ├── hook/           # Agent Hook discovery, injection and removal
│   │   ├── mobile/         # Remote WSS, certificates and mobile connection management
│   │   ├── tray/           # System tray
│   │   ├── state.rs        # Global state
│   │   └── error.rs        # Error types
│   ├── mobile-bridge/      # FCM/APNs and vendor push bridge templates
│   ├── Cargo.toml          # Rust dependencies
│   ├── tauri.conf.json     # Tauri configuration
│   ├── build.rs            # Tauri build script
│   └── icons/              # Application icons
├── index.html              # Main window HTML entry
├── package.json            # Node dependencies and scripts
├── vite.config.ts          # Vite build configuration
├── tsconfig.json           # TypeScript configuration
└── docs/                   # Documentation
```

## Environment Requirements

| Tool | Minimum Version | Notes |
|------|----------|------|
| Node.js | >= 18 | Frontend build |
| Rust | Latest stable | Install via [rustup](https://rustup.rs/) |
| Windows | 10+ | Requires Visual Studio Build Tools (C++ desktop development) |
| macOS | 11+ | Requires Xcode Command Line Tools |
| Linux | — | Requires `libwebkit2gtk-4.1-dev` `libgtk-3-dev`, etc. |

Install the Rust toolchain:

```bash
rustup install stable
rustup target add wasm32-unknown-unknown  # Optional, WebAssembly target
```

Additional Linux dependencies (Debian/Ubuntu):

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev \
  libasound2-dev libssl-dev
```

## Development

### Install Dependencies

```bash
npm install
```

### Start Development Mode

```bash
npm run tauri dev
```

Execution flow:
1. `tauri dev` starts the Rust backend compilation (debug mode)
2. Starts the Vite dev server at the same time (`localhost:1420`)
3. The Tauri WebView loads the Vite dev server page
4. Frontend changes trigger hot module replacement (HMR); Rust changes trigger recompilation

### Frontend-Only Development

```bash
npm run dev        # Start Vite, open localhost:1420 in a browser
```

Note: Without the Tauri runtime, all `@tauri-apps/api` calls will fail.

### Rust Type Checking

```bash
cd src-tauri
cargo check       # Check only, no binary produced
cargo clippy      # Lint checks
```

## Building

### Frontend Build

```bash
npm run build      # Equivalent to tsc -b && vite build
```

Steps:
1. `tsc -b` — TypeScript type checking, generates `tsconfig.tsbuildinfo`
2. `vite build` — Rollup bundling, outputs to `dist/`

The Vite build produces three entry artifacts:
- `dist/index.html` → main window
- `dist/src/marquee/marquee.html` → marquee window
- `dist/src/toast/toast.html` → toast popup and notification detail window

### Tauri Build (Full Packaging)

```bash
npm run tauri build
```

Execution flow:
1. Runs `beforeBuildCommand` — `npm run build`
2. Compiles Rust source code (release mode, `--release`)
3. Embeds `dist/` into the Tauri WebView
4. Generates platform installers according to the `bundle` configuration

Output path: `target/release/bundle/`

| Platform | Artifacts |
|------|------|
| Windows | `.msi` / `.nsis.exe` |
| macOS | `.dmg` / `.app` |
| Linux | `.deb` / `.rpm` / `.AppImage` |

### One-Click Build Scripts

On Windows, `build-release.bat` in the root directory wraps the full build environment initialization:

```bat
@echo off
set PATH=%USERPROFILE%\.cargo\bin;%PATH%
call "...VsDevCmd.bat" -arch=x64 -host_arch=x64
npm run tauri build
```

Suitable for running directly by double-clicking in a terminal without configured Rust/MSVC environment variables. On macOS / Linux, use `build-release.sh`:

```bash
./build-release.sh
```

### Embedding Deployment Configuration at Build Time

Use a local `deploy.local` directory. The whole directory is excluded by `.gitignore`, so deployment addresses, updater public keys, and CAs are not committed to Git:

```text
deploy.local/
├── client.toml           # First-run client defaults
├── updater.json          # Optional: build-time updater configuration, shown below
└── updater-private.key   # Optional: updater signing key used only during builds
```

Pass the directory to the build script:

```bash
# Windows
build-release.bat deploy.local

# macOS / Linux
./build-release.sh deploy.local
```

When the deployment directory contains `updater-private.key`, the script passes its path through Tauri's updater signing environment variables so the CLI signs updater artifacts during the build. External `TAURI_SIGNING_PRIVATE_KEY` or `TAURI_SIGNING_PRIVATE_KEY_PATH` configuration takes precedence. Provide the key password through `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

`client.toml` is a **partial overlay**: omitted fields retain the program defaults. See `src-tauri/resources/default-config.example.toml` for common examples and `src-tauri/src/config/schema.rs` for the complete structure. It applies on first launch (when no `config.toml` exists) and when the user explicitly resets configuration; application upgrades do not overwrite existing settings. Invalid TOML fails the build.

`updater.json` uses the Tauri updater configuration format:

```json
{
  "endpoints": [
    "https://update.example.com/api/v1/apps/deep-notifier/updates/{{target}}/{{arch}}/{{current_version}}"
  ],
  "pubkey": "Tauri updater public key"
}
```

The build script validates this file, generates `target/deployment/tauri-updater.json`, and merges it with Tauri `--config`. Update endpoints and the public key come only from build configuration; they are not exposed in the client's editable `config.toml`. See the [update protocol](update-protocol.en.md) for API responses and signing requirements.

Only HTTPS update endpoints are allowed by default. For HTTP on a trusted LAN or in a test environment, explicitly add this to `updater.json`; otherwise the build fails:

```json
"dangerousInsecureTransportProtocol": true
```

HTTP exposes update responses and downloads in plaintext and is not recommended for production. The build script does not reject an empty `pubkey`, but the app registers the updater plugin only when both the endpoints and public key are non-empty. An empty key is suitable for local builds without update support; testing the update-check API through the app also requires a valid public key. Tauri enforces signature verification after downloading an update, and production releases require a valid public key and signatures.

The legacy standalone TOML argument remains supported:

```bash
# Windows
build-release.bat E:\path\to\defaults.toml

# macOS / Linux
./build-release.sh /path/to/defaults.toml
```

**Do not put private keys, passwords, or tokens in `client.toml` or `updater.json`; embedded configuration ships with the binary. `updater-private.key` is a separate file: the script passes only its path to Tauri and never writes its contents into the client configuration.**

### Build Parameters

```bash
# Compile binary only (no installer)
npm run tauri build -- --no-bundle

# Specify target platform (requires cross-compilation environment)
npm run tauri build -- --target x86_64-pc-windows-msvc

# Debug build
npm run tauri build -- --debug

# Specify installer format
npm run tauri build -- --bundles msi        # MSI only
npm run tauri build -- --bundles deb,appimage  # Multiple Linux formats
```

### Cross-Compilation

Building a Linux target on Windows:

```bash
rustup target add x86_64-unknown-linux-gnu
npm run tauri build -- --target x86_64-unknown-linux-gnu
```

Building a Windows GNU target on macOS:

```bash
rustup target add x86_64-pc-windows-gnu
# MinGW matches windows-gnu; it cannot link a windows-msvc target
brew install mingw-w64
npm run tauri build -- --target x86_64-pc-windows-gnu --no-bundle
```

`x86_64-pc-windows-msvc` requires an MSVC-compatible linker and the Windows SDK. Cross-compilation can also run into dependency and packaging-tool limitations; building natively on each target platform is recommended.

## Automated Release (CI)

Pushing a `v*` tag triggers `.github/workflows/release.yml`, which builds on macOS (Apple Silicon + Intel), Windows, and Linux in parallel and publishes a GitHub release:

```bash
git tag v0.2.3
git push origin v0.2.3
```

Before tagging, bump the version in `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml` together — the workflow refuses to build if the tag (minus the `v` prefix) does not match `package.json` / `tauri.conf.json`. The release is created as a draft first and published only after all matrix legs succeed.

**Supplying `deploy.local` to CI.** The deployment directory never enters git, so the workflow restores it from the repository secret `DEPLOY_LOCAL_B64`: the base64 of a tar.gz of the whole `deploy.local` folder (repo Settings → Secrets and variables → Actions). Generate it locally:

```bash
# Git Bash / macOS / Linux
tar -czf - deploy.local | base64 -w0

# PowerShell (tar.exe ships with Windows 10+)
tar -czf deploy.local.tar.gz deploy.local
[Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\deploy.local.tar.gz"))
```

Paste the entire output as the secret value. During the build the workflow replays what `build-release.sh` does with the directory: `client.toml` is baked into the binary, and `updater.json` / `updater-private.key` enable updater endpoints and artifact signing when present. Base64 is encoding, not encryption — the confidentiality of the folder rests entirely on GitHub's secret mechanism. Regenerate the secret whenever `deploy.local` changes. If the signing key has a password, also provide it as the `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secret (needs to be wired into the workflow `env` if not already).

## Mobile Build

The project supports Tauri 2 mobile (Android / iOS). The scaffolding is generated via `npm run tauri android init` / `npm run tauri ios init` (the Android project is already generated at `src-tauri/gen/android`).

### Environment Requirements (Android)

| Tool | Version |
|------|---------|
| JDK | 17 |
| Android SDK | platform-tools, platforms;android-36, build-tools;36.0.0 |
| NDK | r27 |
| Rust targets | 4 Android targets (below) |

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
```

On this machine the toolchains are installed at `E:\Tool\android-jdk` and `E:\Tool\Android\Sdk`; point the environment variables at them (example, not the only way):

```bat
set JAVA_HOME=E:\Tool\android-jdk\jdk-17.0.20.1+1
set ANDROID_HOME=E:\Tool\Android\Sdk
set ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\27.0.12077973
```

### Building the APK

```bash
# Release APK (aarch64 only)
npm run tauri android build -- --apk --target aarch64

# Debug APK (large, but signed and allows cleartext HTTP; good for LAN testing)
npm run tauri android build -- --debug --apk
```

Artifacts are at `src-tauri/gen/android/app/build/outputs/apk/`.

Notes:

- **The release APK is unsigned**; sign it before installing (a debug keystore + apksigner works):
  ```bash
  $ANDROID_HOME/build-tools/36.0.0/apksigner sign --ks <keystore> <apk>
  ```
- **The release APK does not allow cleartext HTTP** (the debug build does). To connect to a LAN `http://` server, use the debug build or configure TLS on the server.

### Windows Notes

- Creating symbolic links requires Developer Mode enabled or an elevated terminal (Tauri init and build create symlinks).
- On this machine the npm directory is read-only, so builds go through the `E:\Tool\shims\npm.bat` shim (Gradle only recognizes `.bat`, not `.cmd`).
- If the Gradle wrapper downloads slowly, switch the `distributionUrl` in `gradle-wrapper.properties` to a domestic mirror (e.g. Tencent `https://mirrors.cloud.tencent.com/gradle/`).

### iOS

Requires macOS + Xcode + an Apple Developer account:

```bash
npm run tauri ios init
npm run tauri ios build
```

### Android TTS

The standard Android build includes native system TextToSpeech support and Kokoro-82M inference. The model itself is not bundled: users confirm its download in the app. During the Rust build, `sherpa-onnx-sys` downloads the Android native libraries into `target/sherpa-onnx-prebuilt/jniLibs`; `app/build.gradle.kts` adds that directory as a JNI source set so the required shared libraries are packaged automatically. No separate manual copy step is needed.

### Push Bridge

The background push bridge (FCM / APNs) is not generated by the scaffolding; follow `src-tauri/mobile-bridge/README.md` to copy the Kotlin / Swift bridge code into the generated native projects, and configure `google-services.json` on the Android side.

## Replacing Application Icons

Icon source file: `src-tauri/icons/icon-source.png` (1024×1024, transparent background).

```bash
# Generate the full icon set from the source image (overwrites src-tauri/icons/)
npx tauri icon src-tauri/icons/icon-source.png -o src-tauri/icons

# Key: Cargo incremental builds do not detect changes in icons/; you must
# force the build script to rerun, otherwise the exe still embeds the old icon
touch src-tauri/build.rs        # Windows Git Bash; or cargo clean -p deep-notifier

npm run tauri build
```

Notes:

- **Taskbar/tray icons** come from the runtime-loaded `icons/*.png` files and take effect immediately after replacement; **desktop shortcut icons** come from the exe's embedded resources (embedded by `build.rs` at compile time via `icon.ico`). The two come from different sources, so you must rebuild and reinstall.
- If the desktop icon still shows the old image after reinstalling, it is a Windows icon cache issue; restart Explorer (or run `ie4uinit.exe -ClearIconCache`) to refresh it.

## Configuration Reference

### Tauri Configuration (`src-tauri/tauri.conf.json`)

```jsonc
{
  "productName": "deepNotifier",
  "version": "X.Y.Z",
  "identifier": "com.deepnotifier.app",  // Bundle ID
  "build": {
    "beforeDevCommand": "npm run dev",     // Frontend start command in dev mode
    "devUrl": "http://localhost:1420",     // URL loaded in dev mode
    "beforeBuildCommand": "npm run build", // Run before build
    "frontendDist": "../dist"              // Frontend output directory (relative to src-tauri)
  },
  "app": {
    "windows": [
      {
        "label": "main",
        "title": "deepNotifier",
        "width": 1000, "height": 630,
        "minWidth": 864, "minHeight": 500,
        "decorations": false  // No native title bar; custom implementation
      },
      {
        "label": "marquee",
        "url": "src/marquee/marquee.html",
        "width": 1920, "height": 40,
        "decorations": false,
        "transparent": true,
        "alwaysOnTop": true,
        "skipTaskbar": true
      }
    ]
    // Note: do not configure "trayIcon" in app — the config file would register
    // a tray icon with no menu, duplicating the TrayIconBuilder in code
    // (tray/menu.rs, id "main"), resulting in two tray icons
  },
  "bundle": {
    "active": true,
    "targets": "all",           // Generate installers in all formats
    "icon": [                   // Icons of various sizes
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns",
      "icons/icon.ico"
    ]
  }
}
```

### Vite Configuration (`vite.config.ts`)

- **Dev Server**: port `1420`, strict port
- **Path alias**: `@` → `src/`
- **Build entries**: three entries — `index.html` (main window) + `src/marquee/marquee.html` (marquee window) + `src/toast/toast.html` (toast and detail window)
- **Plugins**: `@vitejs/plugin-react` + `@tailwindcss/vite`

### TypeScript Configuration (`tsconfig.json`)

- **Target**: ES2020
- **JSX**: `react-jsx` (automatic import)
- **Strict**: all enabled (`strict`, `noUnusedLocals`, `noUnusedParameters`)
- **Path mapping**: `@/*` → `src/*`

## Dependency List

### Frontend (npm)

| Package | Version | Purpose |
|------|------|------|
| react / react-dom | ^19 | UI framework |
| react-router-dom | ^7 | Routing |
| @tauri-apps/api | ^2 | Tauri IPC calls |
| @tauri-apps/plugin-notification | ^2 | Notification permission / auxiliary |
| @tauri-apps/plugin-dialog | ^2 | File dialogs |
| @tauri-apps/plugin-shell | ^2 | Shell operations |
| lucide-react | ^0.470 | Icon library |
| tailwindcss | ^4 | CSS framework |
| @tailwindcss/vite | ^4 | Tailwind Vite plugin |
| clsx | ^2 | Conditional class name composition |
| tailwind-merge | ^3 | Class name deduplication and merging |
| vite | ^6 | Build tool |

### Backend (Cargo)

| Package | Version | Purpose |
|------|------|------|
| tauri | 2 | Desktop framework (tray-icon, image-png) |
| tauri-plugin-notification | 2 | Notification permission / auxiliary |
| tauri-plugin-dialog | 2 | File dialogs |
| tauri-plugin-shell | 2 | Shell |
| axum | 0.8 | HTTP server (Webhook / Todo Push) |
| tokio | 1 (full) | Async runtime |
| reqwest | 0.12 | HTTP client (Poll) |
| serde / serde_json | 1 | Serialization |
| toml | 0.8 | TOML config file parsing |
| rodio | 0.20 | Audio playback |
| hmac / sha2 / hex | — | Webhook signature verification |
| chrono | 0.4 | Time handling |
| uuid | 1 (v4) | Unique ID generation |
| tracing / tracing-subscriber | 0.3 / 0.3 | Logging |
| dirs | 6 | System directories |
| thiserror | 2 | Error derive macro |

## Configuration and Data Storage

The main configuration and persistent data are stored in the system application config directory:

| Platform | Path |
|------|------|
| Windows | `%APPDATA%\com.deepnotifier.app\` |
| macOS | `~/Library/Application Support/com.deepnotifier.app/` |
| Linux | `~/.config/com.deepnotifier.app/` |

Files:

| File | Format | Content |
|------|------|------|
| `config.toml` | TOML | Application settings |
| `history.json` | JSON | Notification history |
| `todos.json` | JSON | Todo items and Pomodoro counts |
| `sounds/` | Directory | Built-in WAV files and imported custom audio |
| `tts/kokoro-int8-multi-lang-v1_0/` | Directory | User-approved Kokoro Chinese-English INT8 offline package |

Per-task Pomodoro parameters are stored separately in WebView `localStorage` under the `deepnotifier_todo_timer_configs` key.

## Release Process

1. Update the version number:
   - `package.json` → `version`
   - `src-tauri/Cargo.toml` → `version`
   - `src-tauri/tauri.conf.json` → `version`

2. Update the changelog (e.g., `CHANGELOG.md`)

3. Commit and tag:
   ```bash
   git add -A && git commit -m "release vX.Y.Z"
   git tag vX.Y.Z
   git push origin main --tags
   ```

4. Build the installers:
   ```bash
   npm run tauri build
   ```

5. Upload the installers from `target/release/bundle/` to GitHub Releases

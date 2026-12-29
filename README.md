# deepNotifier

[English](README.md) | [中文](README.zh-CN.md)

Notification daemon for developers. Built with Rust + Tauri 2.

## Features

| Module | Description |
|--------|-------------|
| **Webhook** | Receive GitHub / GitLab / Bitbucket / custom webhook events |
| **Poll** | Periodically poll HTTP endpoints and parse JSON notifications |
| **Remote WSS** | Connect to self-hosted alert servers with multiple endpoints, authentication, catch-up, and ws_token rotation |
| **Agent Hook** | Inject hooks into AI coding Agents (Claude Code, Codex, Kimi Code, etc.) — get turn-finished, notification and approval-timeout alerts |
| **Notifications** | Sound, in-app toast popup (Bitbucket style), scrolling marquee |
| **Do Not Disturb** | Scheduled DND plans, weekly repeat, mutes notifications |
| **Pomodoro** | Pomodoro timer + todo tasks, with remote pull/push sync |
| **Marquee** | Multi-monitor support, danmaku-style multi-track (up to 3, configurable), queueing with Critical preemption, 15 preset themes, custom colors/fonts |

## Requirements

- **Node.js** >= 18
- **Rust** latest stable
- **Windows**: Visual Studio Build Tools (Desktop development with C++)
- **macOS**: Xcode Command Line Tools
- **Linux**: `libwebkit2gtk`, `libgtk-3-dev`

## Quick Start

```bash
npm install
npm run tauri dev
```

## Usage

### Webhook

A local HTTP server receives platform webhook events and converts them into notifications.

**Default port**: `3927`

| Platform | Endpoint | Verification |
|----------|----------|--------------|
| GitHub | `POST /webhook/github` | HMAC-SHA256 (`X-Hub-Signature-256`) |
| GitLab | `POST /webhook/gitlab` | Token (`X-Gitlab-Token`) |
| Bitbucket | `POST /webhook/bitbucket` | HMAC-SHA256 (`X-Hub-Signature-256`) |
| Custom | `POST /webhook/custom` | None |

**Custom Webhook** — send any JSON, extract fields via dot-separated paths:

```bash
curl -X POST http://localhost:3927/webhook/custom \
  -H "Content-Type: application/json" \
  -d '{"title": "Deploy finished", "body": "Build #42 passed", "severity": "Info"}'
```

Configurable JSON paths (e.g. `repository.full_name`) and severity levels (Info / Warning / Critical).

### Poll

Periodically GET/POST an endpoint and parse JSON notifications from the response. Supports custom headers, request body, interval and timeout.

### Remote WebSocket Subscription

deepNotifier connects to an alert server that you deploy and receives live notifications over WSS, with catch-up after reconnecting. It supports:

- Independent configuration, connection state, and credentials for multiple servers
- Username/password authentication, device registration, and unregistration
- Notification deduplication, offline catch-up, expiration, and open/close feedback
- `ws_token` expiration and rotation: the client persists each replacement before acknowledging it; the old token expires after its grace period
- Private CA imports; HTTPS/WSS is required for all business connections

Under **Settings → Notification Subscription → Remote WebSocket Subscription**, add a `wss://` server root URL (without appending `/api/v1/ws`) and complete the username/password flow. See the [Client-Server Protocol v1](docs/protocol-v1.en.md) for message formats and the [user guide](docs/user-guide.md#remote-websocket-subscription) for local integration steps.

### Agent Hook

Injects hooks into AI coding Agents, WorkBuddy desktop and Google Antigravity (Claude Code, Codex, OpenCode, Gemini CLI, Antigravity, Kiro, CodeBuddy, WorkBuddy, Qoder, Kimi Code, DeepSeek Harness) so their events become notifications. Under **Settings → Agent Hook**, use **Agent Connections** to install hooks per tool or via **Install Selected**, and **Agent Alerts** to configure notification behavior.

| Alert | Trigger |
|-------|---------|
| **Stop** | The Agent finishes a turn |
| **Notification** | The Agent raises a notification needing attention |
| **Approval timeout** | An approval stays pending longer than the configured seconds |

Each event can independently toggle sound and marquee channels.

### Notification Channels

| Channel | Description |
|---------|-------------|
| **Sound** | 4 synthesized sounds + 8 built-in Klaudio WAV files, with custom audio import |
| **Toast popup** | In-app Bitbucket-style toast card rendered at the corner of the work area (never covers the taskbar), sharing the marquee opacity setting (minimum opacity 0.8), pure SVG severity icons, up to 4 visible cards and 20 queued |
| **Marquee** | Top/bottom scrolling bar, danmaku-style multi-track (1–3 tracks, default 2), queueing with Critical preemption, synced across monitors, 15 preset themes |

**Toast duration is configurable per severity** (Settings → Notification):

| Severity | Duration |
|----------|----------|
| Info | `toast_info_secs` seconds (default 10) |
| Warning | `toast_warning_secs` seconds (default 10) |
| Critical | `toast_critical_secs` seconds (default 0) |

Set any of them to `0` to make that level **stay until manually dismissed**.

### Do Not Disturb (DND)

- Manual toggle + scheduled plans
- Weekly repeat, multiple time ranges per day
- All channels (sound, marquee, toast) are muted together; notifications are still received and recorded

### Pomodoro

1. Add tasks with due dates on the "Todo" page
2. Configure work/break duration and rounds per task
3. Start focusing; completed sessions are recorded automatically

### Marquee Themes

| Theme | Style |
|-------|-------|
| **Neon Cyber** | Dark background + cyan text, Noto Sans |
| **Soft Cream** | Cream background + brown text, Noto Serif |
| **Minimal Premium** | Dark background + off-white text, Noto Sans |
| **Game Arena** | Deep blue background + neon green text |
| **Chinese Elegance** | Dark green background + gold text, Noto Serif / KaiTi |
| **Vibrant Pop** | Purple background + white text, ZCOOL KuaiLe |
| **Retro Pixel** | Deep blue background + cream text, JetBrains Mono |
| **Future Glass** | Translucent blue background + light text |
| **Newspaper Collage** | Newspaper background + dark text, Noto Serif |
| **Botanical Sketch** | Muted green background + dark green text, Georgia / KaiTi |
| **Industrial Metal** | Metallic gray background + dark text, Impact |
| **Dreamy Starlight** | Starry blue background + cream text, Noto Serif |
| **Ink Wash Landscape** | Rice-paper background + ink text, Noto Serif / KaiTi |
| **Azure Mountains** | Azure background + dark green text, Noto Serif / KaiTi |
| **Moonlit Lattice** | Deep blue background + dark text, Noto Serif / KaiTi |

Customizable: position (top/bottom), track count, speed, height, font size, font family, background color, text color, background opacity, display duration.

## Build

```bash
# TypeScript type check + Vite build
npm run build

# Build installer for the current platform
npm run tauri build

# Compile binary only
npm run tauri build -- --bundles none

# Specific bundle format
npm run tauri build -- --bundles msi
```

Artifacts: `target/release/bundle/`

| Platform | Artifacts |
|----------|-----------|
| Windows | `.msi` / `.nsis.exe` |
| macOS | `.dmg` / `.app` |
| Linux | `.deb` / `.rpm` / `.AppImage` |

## Mobile (Android / iOS)

The Tauri 2 mobile client connects to an alert server that you deploy. It receives notifications over WebSocket in the foreground and reconnects and catches up after returning to the foreground. Background or killed-process delivery requires separate FCM/APNs or vendor SDK integration using the bridge templates, plus server-side push credentials.

Mobile keeps alert delivery, OS notifications, notification history, todo tasks, manual DND, and Android voice announcements. Desktop features such as Pomodoro, marquee, toast windows, and Agent Hook management are excluded.

- **Protocol**: [docs/protocol-v1.en.md](docs/protocol-v1.en.md) — the client-server contract for your alert server
- **Demo server**: `cargo run -p dn-core --example demo_server` (local integration only)
- **Push bridge templates**: [src-tauri/mobile-bridge/README.md](src-tauri/mobile-bridge/README.md) (integrate after `tauri android/ios init`)

## Tech Stack

- **Frontend**: React 19 + TypeScript + Vite 6 + Tailwind CSS 4
- **Backend**: Rust + Tauri 2 + axum + tokio
- **Shared models/protocol**: `crates/dn-core`
- **Plugins**: tauri-plugin-notification, tauri-plugin-shell, tauri-plugin-dialog

# deepNotifier

[English](README.md) | [中文](README.zh-CN.md)

面向开发者的通知守护程序。基于 Rust + Tauri 2 构建。

## 功能概览

| 模块 | 说明 |
|------|------|
| **Webhook** | 接收 GitHub / GitLab / Bitbucket / 自定义 webhook 事件 |
| **Poll** | 定时轮询 HTTP 端点，解析 JSON 通知 |
| **远程 WSS 订阅** | 主动连接自建告警服务端，支持多服务端、认证注册、断线补拉和 ws_token 轮换 |
| **Agent Hook** | 向 AI 编程 Agent（Claude Code、Codex、Kimi Code 等）注入 hook，接收任务完成、通知、审批超时提醒 |
| **通知** | 声音、应用内弹窗（Bitbucket 风格）、滚动字幕 |
| **勿扰模式** | 定时 DND 计划，按周重复，静音通知 |
| **番茄钟** | 番茄工作法 + 待办任务，支持远程拉取/推送 |
| **滚动字幕** | 多显示器支持，弹幕式多轨道（最多 3 条，可配置），多通知排队轮播、Critical 抢占，15 种预设主题，自定义颜色/字体 |

## 环境要求

- **Node.js** >= 18
- **Rust** 最新稳定版
- **Windows**: Visual Studio Build Tools（C++ 桌面开发）
- **macOS**: Xcode Command Line Tools
- **Linux**: `libwebkit2gtk`、`libgtk-3-dev`

## 快速开始

```bash
npm install
npm run tauri dev
```

## 使用指南

### Webhook

本地 HTTP 服务器接收平台 webhook 事件，自动转换为通知。

**默认端口**: `3927`

| 平台 | 端点 | 验证方式 |
|------|------|----------|
| GitHub | `POST /webhook/github` | HMAC-SHA256 (`X-Hub-Signature-256`) |
| GitLab | `POST /webhook/gitlab` | Token (`X-Gitlab-Token`) |
| Bitbucket | `POST /webhook/bitbucket` | HMAC-SHA256 (`X-Hub-Signature-256`) |
| 自定义 | `POST /webhook/custom` | 无 |

**自定义 Webhook** 发送任意 JSON，通过点分隔路径提取字段：

```bash
curl -X POST http://localhost:3927/webhook/custom \
  -H "Content-Type: application/json" \
  -d '{"title": "Deploy finished", "body": "Build #42 passed", "severity": "Info"}'
```

可配置 JSON 路径（如 `repository.full_name`）和严重性等级（Info / Warning / Critical）。

### Poll 轮询

定时 GET/POST 指定端点，解析响应中的 JSON 通知。支持自定义请求头、请求体、轮询间隔和超时时间。

### 远程 WebSocket 订阅

deepNotifier 主动连接你自行部署的告警服务端，通过 WSS 接收实时通知，并在断线重连后补拉离线事件。支持：

- 多服务端独立配置、连接状态和凭证管理
- 用户名/密码认证、设备注册与注销
- 通知去重、断线补拉、过期控制和打开/关闭回执
- `ws_token` 到期与轮换：客户端成功保存新 Token 后确认，旧 Token 在宽限期后失效
- 私有 CA 证书导入；所有业务连接强制使用 HTTPS/WSS

在 **设置 → 通知订阅 → 远程 WebSocket 订阅** 中添加 `wss://` 服务根地址（无需追加 `/api/v1/ws`），再完成账密认证。完整消息格式见 [客户端—服务端协议 v1](docs/protocol-v1.md)，本地联调步骤见 [使用指南](docs/user-guide.zh-CN.md#远程-websocket-订阅)。

### Agent Hook

向 AI 编程 Agent、WorkBuddy 桌面版及 Google Antigravity（Claude Code、Codex、OpenCode、Gemini CLI、Antigravity、Kiro、CodeBuddy、WorkBuddy、Qoder、Kimi Code、DeepSeek Harness）注入 hook，让它们的事件变成通知。在 **设置 → Agent Hook** 的「Agent 接入」中按工具安装或使用「安装所选」，在「Agent 提醒」中配置通知行为。

| 提醒 | 触发时机 |
|------|----------|
| **停止** | Agent 一轮任务执行完毕时 |
| **通知** | Agent 发出通知、需要关注时 |
| **审批超时** | 审批等待超过配置的秒数未处理时 |

每个事件可独立开关声音和滚动字幕通道。

### 通知方式

| 方式 | 说明 |
|------|------|
| **声音** | 4 个合成音 + 8 个内置 Klaudio WAV 音效，支持导入自定义音频 |
| **弹窗通知** | 应用内 Bitbucket 风格弹窗卡片，显示在工作区角落（不遮挡任务栏），与滚动字幕共享透明度设置（最低不透明度 0.8），纯 SVG 等级图标，最多同时显示 4 张、排队 20 条 |
| **滚动字幕** | 屏幕顶部/底部滚动条，弹幕式多轨道（1~3 条可配，默认 2 条），多通知排队轮播、Critical 抢占，多显示器同步，15 种预设主题 |

**弹窗时长可按告警等级分别配置**（设置 → 通知）：

| 级别 | 时长 |
|------|------|
| Info | `toast_info_secs` 秒（默认 10） |
| Warning | `toast_warning_secs` 秒（默认 10） |
| Critical | `toast_critical_secs` 秒（默认 0） |

任意一项设为 `0` 时，该等级的弹窗**不自动关闭，只能手动关闭**。

### 勿扰模式 (DND)

- 手动开关 + 定时计划
- 按周重复，每日多时段
- 开启后声音、滚动字幕、弹窗统一静音，通知仍会正常接收并存入历史记录

### 番茄钟

1. 在"待办任务"页添加任务和截止日期
2. 为每个任务配置独立的工作时长、休息时长和轮次
3. 开始专注计时，完成后自动记录番茄数

### 滚动字幕

15 种预设主题：

| 主题 | 风格 |
|------|------|
| **霓虹赛博** | 深色底 + 青色字，Noto Sans |
| **温柔奶油** | 奶油色底 + 棕色字，Noto Serif |
| **极简高级** | 深色底 + 米白字，Noto Sans |
| **游戏竞技** | 深蓝底 + 荧光绿字 |
| **国风雅致** | 墨绿底 + 金色字，Noto Serif / 楷体 |
| **活力多彩** | 紫色底 + 白字，ZCOOL 字体 |
| **复古像素** | 深蓝底 + 米色字，JetBrains Mono |
| **未来玻璃** | 半透明蓝底 + 浅色字 |
| **报纸拼贴** | 报纸色底 + 深色字，Noto Serif |
| **森系手绘** | 灰绿底 + 深绿字，Georgia / 楷体 |
| **金属工业** | 金属灰底 + 深色字，Impact |
| **梦幻星空** | 星空蓝底 + 米色字，Noto Serif |
| **水墨山水** | 宣纸色底 + 墨色字，Noto Serif / 楷体 |
| **雅韵青绿** | 青绿底 + 深绿字，Noto Serif / 楷体 |
| **月影花窗** | 深蓝底 + 深色字，Noto Serif / 楷体 |

可自定义：位置（顶部/底部）、轨道数、速度、高度、字号、字体、背景色、文字色、背景透明度、显示时长。

## 构建打包

```bash
# TypeScript 类型检查 + Vite 构建
npm run build

# 生成当前平台安装包
npm run tauri build

# 仅编译二进制
npm run tauri build -- --bundles none

# 指定打包格式
npm run tauri build -- --bundles msi
```

产物路径：`target/release/bundle/`

| 平台 | 产物 |
|------|------|
| Windows | `.msi` / `.nsis.exe` |
| macOS | `.dmg` / `.app` |
| Linux | `.deb` / `.rpm` / `.AppImage` |

## 移动端（Android / iOS）

Tauri 2 移动客户端连接用户自行部署的告警服务端，前台通过 WebSocket 接收通知，回到前台后自动重连并补拉。后台或杀进程后的投递需要按桥接模板另行集成 FCM/APNs 或厂商推送 SDK，并配置服务端推送凭据。

移动端保留告警接收、系统通知、通知历史、待办任务、手动勿扰和 Android 语音播报；不提供番茄钟、滚动字幕、弹窗卡片和 Agent Hook 管理等桌面功能。

- **协议**: [docs/protocol-v1.md](docs/protocol-v1.md)
- **本地 Demo**: `cargo run -p dn-core --example demo_server`
- **推送桥接模板**: [src-tauri/mobile-bridge/README.md](src-tauri/mobile-bridge/README.md)（执行 `tauri android/ios init` 后按说明集成）

## 技术栈

- **前端**: React 19 + TypeScript + Vite 6 + Tailwind CSS 4
- **后端**: Rust + Tauri 2 + axum + tokio
- **共享模型与协议**: `crates/dn-core`
- **插件**: tauri-plugin-notification, tauri-plugin-shell, tauri-plugin-dialog

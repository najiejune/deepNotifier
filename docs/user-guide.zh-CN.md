# deepNotifier 使用文档

[中文](user-guide.zh-CN.md) | [English](user-guide.md)

## 简介

deepNotifier 是一款面向开发者的桌面通知守护程序。它支持通过 Webhook（推送）、轮询（拉取）和 Agent Hook 接收通知，并提供提示音、语音播报、滚动字幕、弹窗通知等提醒方式。Agent Hook 可接入 Claude Code、Codex 等开发工具，提醒任务完成和审批超时。内置番茄钟和任务管理功能，帮助你在专注工作的同时不遗漏重要通知。

**支持平台**: Windows / macOS / Linux / Android（iOS 需自行构建）

---

## 安装与启动

### 安装

从 [Releases](https://github.com/najiejune/deepNotifier/releases) 页面下载对应平台的安装包：

| 平台 | 包格式 |
|------|--------|
| Windows | `.msi` / `.exe` |
| macOS | `.dmg` |
| Linux | `.deb` / `.rpm` / `.AppImage` |

### 卸载

Windows 图形界面卸载时会询问是否同时移除 Agent Hook：选择「是」清理各 CLI 配置和插件中由 deepNotifier 注入的内容；选择「否」保留。升级不会询问，静默卸载默认保留 Hook。无法完全清理时会列出对应 CLI，但不会阻止程序卸载。

### 启动

安装完成后，双击应用图标启动。应用会出现在系统托盘中，主窗口自动打开。

托盘菜单提供三个选项：
- **显示 deepNotifier** — 呼出主窗口
- **勿扰模式** — 快速开关勿扰模式
- **退出** — 完全退出应用

---

## 主界面概览

```
┌────────────────┬──────────────────────────────────────────────┐
│ deepNotifier   │ [模式]                               ─  □  ✕ │
├────────────────┼──────────────────────────────────────────────┤
│ 通知中心       │                                              │
│ 待办任务       │                   内容区域                   │
│ 设置           │                                              │
└────────────────┴──────────────────────────────────────────────┘
```

- **左侧导航栏**：通知中心、待办任务、设置三个页面入口
- **标题栏**：左侧显示应用名称（宽度与侧边栏对齐，分隔线延续下方导航栏右边框），右侧为窗口控制按钮。模式状态按钮位于分隔线右侧
- **关闭按钮**：默认隐藏到托盘，不会退出应用

---

## 通知中心（首页）

首页按时间倒序展示最近通知。新通知会实时出现，并带有短暂的高亮动画。

- **勿扰模式**：快速开启或关闭勿扰
- **搜索**：按标题或内容搜索
- **筛选**：按级别、来源或日期范围筛选
- **清理通知**：清除 7 天、30 天、90 天或自定义天数之前的通知，也可清空全部；确认前会显示实际清理时间边界，完成后显示删除条数
- **弹窗状态**：实际弹出过桌面弹窗的通知，初始会显示「弹窗未点击」；通过桌面弹窗或通知中心打开详情后，实时更新为「已查看」并发送 `opened` 回执。即使当初没有实际弹窗，主动打开详情后也会显示「已查看」。「已查看」仅表示主动打开过通知，不代表已阅读正文

---

## 通知来源配置

### 方式一：本机 Webhook 服务（订阅模式）

应用会启动一个本机 HTTP 服务，接收来自 GitHub / GitLab / Bitbucket / 自定义 Webhook 事件。

#### 配置步骤

1. 进入 **设置 → 通知订阅 → 本机 Webhook 服务**
2. 开启「启用本机 Webhook 服务」
3. 设置端口号（默认 `3927`）
4. （可选）设置密钥用于签名验证
5. 选择需要接收的事件类型

#### GitHub Webhook 配置

在 GitHub 仓库的 **Settings → Webhooks** 中添加：

| 字段 | 值 |
|------|-----|
| Payload URL | `http://<你的IP>:3927/webhook/github` |
| Content type | `application/json` |
| Secret | 你在 deepNotifier 中设置的密钥 |
| Events | 按需选择（push, pull_request, issues 等） |

#### GitLab Webhook 配置

在 GitLab 项目的 **Settings → Webhooks** 中添加：

| 字段 | 值 |
|------|-----|
| URL | `http://<你的IP>:3927/webhook/gitlab` |
| Secret Token | 你在 deepNotifier 中设置的密钥 |
| Triggers | 按需选择（Push, Merge Request, Issues 等） |

#### Bitbucket Webhook 配置

在 Bitbucket 仓库的 **Settings → Webhooks** 中添加：

| 字段 | 值 |
|------|-----|
| URL | `http://<你的IP>:3927/webhook/bitbucket` |
| Secret | 你在 deepNotifier 中设置的密钥 |
| Events | 按需选择（repo:push, pullrequest:created 等） |

#### 自定义 Webhook

发送任意 JSON 到 `/webhook/custom`，通过点分隔路径提取标题和正文：

```bash
curl -X POST http://localhost:3927/webhook/custom \
  -H "Content-Type: application/json" \
  -d '{"title":"Deploy finished","body":"Build #42 passed","severity":"Info"}'
```

可在设置中自定义标题字段路径、正文字段路径和严重性等级。

> 如果 deepNotifier 部署在本地，需要使用内网穿透工具（如 ngrok）将本地端口暴露到公网。

### 方式二：通知轮询（拉取模式）

定期从指定的 HTTP 端点获取数据，通过内容哈希检测变化并发送通知。

#### 配置步骤

1. 进入 **设置 → 通知轮询**
2. 开启「启用通知轮询」
3. 点击「添加端点」
4. 填写端点信息：
   - **端点名称**：便于识别的名称
   - **URL**：接口地址
   - **间隔（分钟）**：轮询频率；保存到配置时转换为秒
   - **超时时间（秒）**：单次请求的超时时间，默认 30 秒
   - **请求方法**：GET 或 POST
   - **请求头**：自定义 HTTP 头
   - **POST 请求体**：请求内容（POST 方法时填写）
   - **端点开关**：每个端点可独立启用或停用

### 方式三：Agent Hook（AI 编程辅助工具）

向 AI 编程 Agent注入 hook 配置，让它们的事件推送到 deepNotifier，以普通通知（弹窗 / 滚动字幕 / 声音）的形式提醒你。

**支持的工具**:Claude Code、Codex、OpenCode、Gemini CLI、Google Antigravity（App / CLI / IDE）、Kiro、CodeBuddy、WorkBuddy 桌面版、Qoder、Kimi Code、DeepSeek Harness (dsh)。

> **Google Antigravity 说明**：deepNotifier 会检测 `agy` 命令、App/IDE 标准安装路径和 Antigravity 专属数据目录。只向 `~/.gemini/config/hooks.json` 写入名为 `deepnotifier` 的配置块，绝不修改 Gemini CLI 独立的 `~/.gemini/settings.json`。这份 Antigravity 全局 Hook 配置同时适用于 App、CLI 和 IDE。适配器通过 PreInvocation 缓存 `lastUserInput`，通过 Stop 提供完成提醒，通过 PreToolUse/PostToolUse 提供审批超时提醒，并转换 `conversationId`、`workspacePaths` 和 `toolCall` 字段。命令会返回 Antigravity 要求的 JSON；PreToolUse 返回 `allow`，仅传递决策，不会替用户自动批准操作。Windows 使用系统自带 PowerShell，不额外要求 Node.js。安装或卸载后，请重启正在运行的 Antigravity 并新建会话。

> **WorkBuddy 桌面版说明**：deepNotifier 会检测 Windows/macOS 标准安装路径及 `WORKBUDDY_INSTALL_DIR`。Hook 写入当前生效的 WorkBuddy `settings.json`：新版优先使用 `~/.workbuddy-ai/settings.json`，旧版使用 `~/.workbuddy/settings.json`，显式配置 `WORKBUDDY_CONFIG_DIR` 时写入该目录。仅有旧版目录但没有 `settings.json` 时不会将其视为当前配置，因为该目录可能只包含工具链程序。接入 Stop、Notification、UserPromptSubmit、PreToolUse 和 PostToolUse 事件。安装或卸载后请重启 WorkBuddy，在其 Hooks 管理入口审核并允许配置变更，然后新建任务验证。若 WorkBuddy 已开启 `disableAllHooks`，安装会明确报错，不会把不会生效的 Hook 标记为成功。卸载会清理新版和旧版配置中属于 deepNotifier 的条目，保留其他设置和用户 Hook。

> **DeepSeek Harness 说明**:dsh 没有静态 hook 配置，deepNotifier 会在 `~/.dsh/cordis.patch.yml` 中以 `insert` 条目挂载官方 `@deepseek-ai/dsh-hooks-claude-code` 桥接（指向一个由 deepNotifier 管理的 `hooks.json`)，并对每个已存在的 profile 执行 `dsh plugin --profile <name> add ...` 安装桥接包及其 peer 依赖 `@deepseek-ai/dsh-hook-protocol`(dsh profile 关闭了 pnpm 的 autoInstallPeers，且该协议包不在运行时树里，必须显式安装，否则桥接无法激活）。若 PATH 上没有 `dsh` 命令，会改用 `npx -y @deepseek-ai/dsh` 调用；两种方式都依赖 `pnpm`(`dsh plugin` 底层转发给 pnpm)，缺失时会自动执行 `npm i -g pnpm` 安装。桥接版本会自动匹配当前 dsh 版本（回退到 `@next` 标签），因为桥接包的 `latest` 标签可能落后于运行时。只有当桥接包在所有 profile 安装成功后才会写入 patch 挂载——挂载一个无法解析的插件会导致 dsh 无法启动。卸载时会摘除挂载、删除 hooks.json，并从各 profile 移除桥接包。**安装和卸载前必须保持 `dsh` 正在运行**；未运行时会返回对应错误且不会修改配置。**安装/卸载后需要重启 `dsh`**（它只在启动时读一次配置）。该桥接不支持 Notification 事件，审批提醒只走 PreToolUse/PostToolUse。升级 dsh 后请重新安装 hook，以重新匹配桥接版本。

#### 工作原理

1. deepNotifier 向各 Agent 自己的配置文件写入 hook 条目（如 `~/.claude/settings.json`、`~/.codex/config.toml`)
2. Agent 内事件触发时，hook 将其 POST 到 `http://localhost:<端口>/hook/cli`
3. deepNotifier 收到后按你配置的提醒方式发出通知

通知标题始终包含 Agent 名称，并可通过「项目名」「最近提示词」两个开关选择附加内容；尚未采集到提示词时不显示提示词部分。多行提示词会压缩为单行并截断过长内容，采集提示词本身不会触发通知。Kimi Code 按轮次 ID 关联提问与完成事件，多条提问排队时，完成通知显示本轮对应的提示词。升级到此功能后，需要重新安装对应 Agent 的 Hook 并重启该 Agent。

#### 配置步骤

1. 进入 **设置 → Agent Hook**，默认打开「Agent 接入」
2. 顶部「启用 Agent Hook 通知」控制是否接收 Agent 事件提醒
3. 在「Agent 工具列表」中查看独立状态（Agent ✓/✗ = 是否检测到工具，Hook ✓/—/! = 已接入/未接入/异常），然后：
   - 点击单个工具的「安装」/「卸载」，或
   - 勾选多个工具，使用「安装所选」批量安装；「卸载全部」用于移除所有已注入的 Hook
4. 单个或批量安装会启用 Hook 通知；工具详情中可查看其**配置文件路径**和**已注入事件**
5. 切换到「Agent 提醒」配置事件提醒、通知内容和审批超时

#### 自动发现与提醒

deepNotifier 通过 PATH 中的命令及对应配置目录识别支持的 CLI，WorkBuddy 桌面版还会检测标准安装路径。启动约 10 秒后进行首次扫描，运行期间每小时扫描一次；打开 **设置 → Agent Hook** 时会立即重新扫描。

发现已安装但尚未配置 Hook 的 Agent 时，会显示合并的提醒卡片：

- **安装 Hook**：启用 Hook 功能并安装所选 Agent 的 Hook，成功后打开对应设置。
- **稍后**：7 天内不再提醒。
- **不再提醒**：永久关闭该 Agent 的主动提醒；卸载再重装也不会覆盖此选择。
- 点击卡片本身：打开 **设置 → Agent Hook** 并高亮对应 Agent。

#### 事件通知

在 **设置 → Agent Hook → Agent 提醒** 中，统一的事件矩阵按行展示 **任务完成（Stop）**、**需要关注（Notification）** 和 **审批超时**，按列提供 **弹窗通知 / 声音 / 滚动字幕** 开关。只有 **设置 → 通知提醒** 中对应的全局开关和此处的事件开关同时开启时才会实际提醒；全局已关闭的渠道会在列标题标注，点击可跳转到全局设置。这些规则统一应用于所有已接入的 Agent，但 Notification 只会在 Agent 实际产生该事件时触发（Antigravity 和 DeepSeek 当前不产生此事件）。

审批超时直接在对应行启用，可在行内设置 5–3600 秒的等待时长和提醒方式。每行末尾提供提示音设置和 **测试提醒**；提示音选择与试听在弹窗中完成，测试会走真实通知分发链路并写入通知历史。窄屏使用折叠卡片展示相同配置。弹窗时长、提示音音量、TTS 和字幕外观仍在「通知提醒」中统一配置：

| 事件 | 触发时机 |
|------|----------|
| **停止** | Agent 一轮任务执行完毕时 |
| **通知** | Agent 发出通知、需要你关注时 |

#### 通知内容

在 **设置 → Agent Hook → Agent 提醒 → 通知内容** 中通过开关选择标题附带的信息；标题预览会随开关立即更新：

- **项目名**：显示事件中的项目名，或从项目路径末尾提取；默认关闭。
- **最近提示词**：显示最近一次用户提示词，压缩为单行并截断过长内容；默认开启。

Agent 名称始终显示。两个开关都关闭时，标题只显示 Agent 名称；正文保持事件消息或默认事件说明。

#### 审批超时提醒

Agent 执行命令前会停下来等你批准（审批）。开启「审批超时提醒」并设置时长（秒）：审批等待超过此时长未处理时，deepNotifier 会提醒你。

> 点击弹窗卡片正文会打开独立的通知详情窗口，显示完整内容，不会带出 deepNotifier 主界面；其他未处理卡片继续留在右下角。点击 ✕ 仅关闭卡片。来源进程聚焦目前停用。

---

## 通知提醒方式

进入 **设置 → 通知提醒**，在「弹窗通知」「声音与语音」「滚动字幕」三个页签中分别配置。通知历史最大条数位于 **设置 → 通用**。

### 声音提醒

收到通知时播放提示音。

- **声音文件**：共 12 种内置提示音 — 4 个合成音（ping、chime、bell、alarm）和 8 个 Klaudio WAV 音效；也可导入自定义音频
- **音量**：0% ~ 100%，同时控制提示音和语音播报音量

### 语音播报（TTS，桌面端仅 Windows；Android 见移动端章节）

开启后朗读通知标题和正文，默认关闭，默认引擎为 **Windows 系统 TTS**。

- **Windows 系统 TTS**：调用 Windows 已安装的本地语音，无需下载模型。可在 Windows 的「设置 → 时间和语言 → 语音」中管理语音包。
- **Kokoro-82M（离线）**：使用 sherpa-onnx 在本地运行中英双语 INT8 模型。首次选择时会弹出确认框，点击「确认下载」后才从 sherpa-onnx 官方 GitHub 发布页下载约 132 MB 的离线包，不会自动下载。
- 设置页始终显示 Kokoro 离线包的 **未安装 / 下载中 / 安装中 / 已安装 / 下载失败** 状态及下载进度；失败后可重试。安装完成后可完全离线合成语音。
- 两个引擎都支持试听。Kokoro 未安装时不能试听或用于播报。

### 滚动字幕

收到通知时，屏幕顶部或底部出现滚动字幕条。

- 支持多显示器：每个屏幕独立显示
- 字幕条透明置顶，不阻挡鼠标操作
- 支持多轨道（弹幕式）：最多 3 条轨道同时滚动不同通知，字幕条高度随实际通知条数自适应
- 多条通知同时到达时自动排队轮播，不会互相覆盖；Critical 级别通知会立即抢占显示，播完后被中断的通知自动恢复
- 在 **设置 → 通知提醒 → 滚动字幕** 中可详细调整外观

### 弹窗通知

收到通知时，屏幕角落弹出应用内 Bitbucket 风格的弹窗卡片进行提醒，不再调用操作系统原生通知（Windows Toast / macOS / Linux libnotify）。

- 淡蓝色背景（`#DEEBFF`），与滚动字幕共享透明度设置，但卡片最低不透明度为 0.8，以保证文字对比度
- 纯 SVG 等级图标：Info / Warning / Critical
- 显示在屏幕工作区角落，不会遮挡任务栏
- 最多同时显示 4 张卡片，另有最多 20 条通知排队；点击正文查看完整内容，点击 ✕ 手动关闭

弹窗显示时长按告警等级分别配置（**设置 → 通知提醒 → 弹窗通知**）：

| 级别 | 默认显示时长 |
|------|--------------|
| 信息（Info） | 10 秒 |
| 警告（Warning） | 10 秒 |
| 严重（Critical） | 0 秒 |

> 时长设为 0 表示不自动关闭，只能手动点击 ✕ 关闭。

---

## 通知处理（桌面端）

通知处理可以在项目目录中打开一个新的 CLI 会话，帮助你继续处理通知对应的问题。只有命中已启用处理规则的通知才显示处理入口。命中后，你在通知详情中点击「打开 CLI」才会启动新会话，收到通知或命中规则都不会自动启动。它不会定位或恢复产生通知的原会话，也不会自动预填、复制或发送提示词。

首次启动、重置配置，或已有空规则配置首次升级时，默认包含一条 `deepReview` 规则：匹配 `tag = deepReview` 或 `tag = cli_handle`，CLI 留空，由用户在处理对话框中每次选择。已有自定义规则时保持原配置；默认规则的初始化只执行一次。旧版本内置规则中的 `deepReivew` 拼写会在升级时自动修正，已有内置规则也会补充 `cli_handle` 标签。

### 从通知详情打开 CLI

1. 进入 **设置 → 通知处理**，启用功能，并可选设置默认 CLI 和默认终端。
2. 打开命中规则的通知详情，点击「打开CLI处理」，在弹出的对话框中选择 CLI。选择列表只显示当前已安装且受支持的 CLI。
3. 在同一对话框中填写项目名和本地项目目录，或点击「浏览目录」选择。通知自带有效目录或存在已保存映射时会自动填入；Claude Code 和 Codex 还可从各自历史记录中选择候选目录。
4. 检查并按需编辑处理提示词，点击「复制提示词」，再点击「打开 CLI」。在新会话中自行粘贴、检查并发送提示词。
5. 如需复用本次选择，点击「保存为规则」。本次打开本身不会修改已有规则。

操作系统接受启动请求后，通知显示「上次已发起打开 CLI」，并记录请求时间、CLI 和项目目录。这只是历史记录，不表示 CLI 仍在运行，也不影响再次点击「重新打开 CLI」。进程创建失败会直接显示错误；启动参数、启动器退出码和可获取的标准输出、错误输出会写入日志，外部终端内的实际 CLI 输出可能无法获取。

### 处理规则

规则按列表从上到下匹配，使用第一个启用且全部条件命中的规则。未命中任何启用规则时，通知卡片和详情都不显示处理入口，后端也会拒绝打开 CLI：

- **来源**：支持 `github`、`gitlab`、`bitbucket`、`custom`、`poll`、`hook`、`timer`、`pomodoro`、`system`；也可用 `poll:<端点名称>` 或 `hook:<CLI ID>` 精确匹配。`hook` 和 `poll` 分别匹配该来源类别下的全部通知。
- **项目**：匹配通知的 `project.source_id` 或 `project.name`。
- **事件类型**：匹配 `event_type`。
- **Tag**：多个值中命中任意一个即可；`tag` 和 `tags` 都参与匹配。
- 不同条件之间为 AND，留空的条件匹配任意值；文本比较忽略大小写。规则可以指定一个已安装的 CLI，也可以留空由用户每次选择；默认 CLI 同样必须已安装。

提示词按以下优先级生成：通知自带的 `handling_prompt` → 命中规则的提示词模板 → 根据通知内容生成的默认提示词。模板支持 `{{title}}`、`{{body}}`、`{{project}}`、`{{source}}`、`{{event_type}}`、`{{tags}}` 变量。

### 项目映射

- 每次成功发起 CLI 打开请求后，该通知项目的目录选择会保存为「上一次使用」映射，下次自动填入；映射可在 **设置 → 通知处理 → 项目映射** 中单独清除。
- CLI 历史目录只是候选，需要用户在通知详情中明确选择。
- CLI 通过受支持的程序白名单和独立参数启动，项目路径不会拼接成用户提供的任意命令。

---

## 勿扰模式

在指定时间段内抑制提醒。

### 手动开关

- 点击标题栏的「勿扰」按钮
- 或使用托盘菜单中的「勿扰模式」选项

### 定时计划

进入 **设置 → 勿扰模式** 添加计划：

1. 开启「启用勿扰模式」
2. 点击「添加计划」
3. 设置：
   - **名称**：如「午休」「晚间」
   - **时间范围**：开始时间 ~ 结束时间
   - **生效日期**：选择周一到周日

> 注意：勿扰模式开启后，提示音、语音播报、滚动字幕和弹窗提醒统一静音，通知仍会正常接收并存入历史记录。

---

## 滚动字幕设置

进入 **设置 → 通知提醒 → 滚动字幕**：

| 设置项 | 说明 | 默认值 |
|--------|------|--------|
| 预览 | 开启后实时预览字幕效果 | 关闭 |
| 预设搭配 | 15 种一键风格 | — |
| 位置 | 屏幕顶部或底部 | 顶部 |
| 持续时间 | 每条字幕在每个轨道的显示秒数 | 30 |
| 轨道数 | 同时滚动的最大字幕条数（1~3），空闲轨道不占屏幕空间 | 2 |
| 速度 | 滚动速度 | 100 |
| 高度 | 单个轨道高度（像素），字幕条总高 = 高度 × 当前通知条数 | 52 |
| 字体 | 10 种中英文字体可选 | Noto Sans SC |
| 字体大小 | 文字大小（像素） | 16 |
| 背景颜色 | 支持透明（输入 `transparent`） | `#090a0d` |
| 文字颜色 | — | `#f5f5f2` |
| 背景透明度 | 0% ~ 100%，数值越大背景越透明，文字始终不透明；100% 时背景全透明 | 24% |

### 预设搭配

| 预设 | 风格 |
|------|------|
| 霓虹赛博 | 深色背景 + 青色文字 + Noto Sans |
| 温柔奶油 | 奶油色背景 + 棕色文字 + Noto Serif |
| 极简高级 | 深色背景 + 米白文字 + Noto Sans |
| 游戏竞技 | 深蓝背景 + 荧光绿文字 |
| 国风雅致 | 墨绿背景 + 金色文字 + Noto Serif / 楷体 |
| 活力多彩 | 紫色背景 + 白色文字 + ZCOOL 字体 |
| 复古像素 | 深蓝背景 + 米色文字 + JetBrains Mono |
| 未来玻璃 | 半透明蓝色背景 + 浅色文字 |
| 报纸拼贴 | 报纸色背景 + 深色文字 + Noto Serif |
| 森系手绘 | 灰绿背景 + 深绿文字 + Georgia / 楷体 |
| 金属工业 | 金属灰背景 + 深色文字 + Impact |
| 梦幻星空 | 星空蓝背景 + 米色文字 + Noto Serif |
| 水墨山水 | 宣纸色背景 + 墨色文字 + Noto Serif / 楷体 |
| 雅韵青绿 | 青绿背景 + 深绿文字 + Noto Serif / 楷体 |
| 月影花窗 | 深蓝背景 + 深色文字 + Noto Serif / 楷体 |

修改任意预设中的参数后，即视为自定义搭配。

---

## 番茄钟设置

进入 **设置 → 番茄钟**，配置番茄工作法的全局参数。

番茄钟有 **工作 → 短休 → 工作 → 短休 → ... → 长休** 的阶段结构，自动循环。与任务关联，每完成一轮工作自动给当前任务记一个 🍅；次数随任务持久化保存，切换页面或重启应用不会丢失。

| 设置项 | 说明 | 默认值 |
|--------|------|--------|
| 工作时长 | 每次专注工作的分钟数 | 25 |
| 短休息时长 | 短休息的分钟数 | 1 |
| 长休息时长 | 长休息的分钟数 | 0（关闭长休） |
| 轮次 | 完成几轮短休后进入一次长休 | 4 |
| 提示音 | 计时结束时播放的声音 | chime |
| 自动开始休息 | 工作结束后自动开始休息倒计时 | 关闭 |
| 自动开始工作 | 休息结束后自动开始工作倒计时 | 关闭 |

> 长休息时长为 0 时跳过，仅进行工作→短休循环。开启两个自动开始后，番茄钟会连续自动运转，无需手动操作。

---

## 番茄钟与任务管理

进入 **待办任务** 页面：

### 任务管理

1. 在「任务列表」中输入任务内容，按回车或点击「添加任务」
2. 可设置截止日期
3. 支持筛选：全部 / 今天 / 本周
4. 点击任务可将其设为当前专注目标

### 配置番茄钟

点击任务旁的编辑按钮配置该任务的番茄钟参数（工作时长、短休时长、长休时长、轮次）。全局默认值在 **设置 → 番茄钟** 中统一配置。

### 操作按钮

| 按钮 | 功能 |
|------|------|
| ▶ 开始 | 开始计时 |
| ⏸ 暂停 | 暂停计时 |
| ▶ 继续 | 恢复计时 |
| ⏹ 结束 | 提前结束（不计入番茄数） |

如果中途点击「提前结束」，本次不计入番茄数。只有计时自然完成，才会为当前任务增加一个 🍅。

---

## 通用设置

进入 **设置 → 通用**：

| 设置项 | 说明 |
|--------|------|
| 语言 | English / 中文（界面即时切换） |
| 最大历史 | 最多存储的通知数量；记录持久化在配置目录的 `history.json`，重启或升级后自动恢复；各通知来源由对应设置页的开关独立控制 |
| 开机启动 | 系统启动时自动运行 |
| 最小化到托盘 | 最小化到托盘而非任务栏 |
| 关闭到托盘 | 关闭按钮隐藏到托盘而非退出 |

---

## 待办通知

待办是一种特殊通知，统一通过 **通知轮询、本机 Webhook 服务、远程 WebSocket 订阅** 接收，不再有独立的待办推拉设置。

Webhook 和轮询支持以下单条格式：

```json
{
  "type": "todo",
  "id": "todo-123",
  "title": "发布新版本",
  "body": "完成安装包验证后发布",
  "due_date": "2026-08-01"
}
```

轮询也兼容旧的 `{ "todos": [...] }` 数组。Webhook 可发送到 `/webhook/custom` 或 `/todos`。远程 WebSocket 使用 `event_type: "todo"`，并在事件的 `todo` 对象中携带 `id`、`text`、`due_date` 和可选 `completed`；相同待办 ID 会更新原任务而不是重复添加。

在 **设置 → 番茄时钟** 中，「接收到待办时自动加入待办列表」统一控制是否写入待办列表，默认开启。关闭后仍会收到通知提醒和历史记录。

升级时会自动把旧的待办轮询端点迁移到通知轮询。原先启用的 `3928/todos` 服务会作为隐藏兼容入口继续工作；新配置统一使用本机 Webhook 服务。

---

## 通知展示字段协议

本节先列出 `NotificationEvent` 的全部字段，再说明通知详情实际展示的字段。自定义 Webhook、WSS 通知和移动端推送共用这些展示字段。

### 1. NotificationEvent 完整字段

下表描述完整的通知事件结构。“WSS 必填”只表示远程 `notification.event` 的必填字段；自定义 Webhook 会由客户端补全相应元数据。

| 字段 | JSON 类型 | WSS 必填 | 通知详情展示或内部用途 |
|------|-----------|----------|------------------------|
| `id` | string | 是 | 不直接展示；用于去重、ACK、打开/关闭回执 |
| `source` | string 或 object | 是 | 显示来源；`Poll`、`Hook` 使用带上下文字段的对象 |
| `event_type` | string | 是 | 不直接展示；用于 Hook、待办等内部事件路由 |
| `type` | string 或 null | 否 | 显示类型徽章，并影响详情左上角铃铛图标 |
| `title` | string 或 null | 否 | 显示通知标题；缺失时使用 `tag`、`type` 或本地化“通知” |
| `tag` | string 或 null | 否 | 在标题旁显示第一个标签徽章，保留单标签兼容性 |
| `tags` | string[] 或 null | 否 | 在 `tag` 后依次展示全部标签；忽略空字符串并去重，共用 `styles.tag` 配色 |
| `description` | string 或 null | 否 | 在正文上方显示摘要 |
| `body` | string 或 null | 否 | 显示完整正文，保留换行并允许选择文本 |
| `severity` | string | 是 | 显示优先级和对应样式：`Info`、`Warning`、`Critical` |
| `timestamp` | string（RFC 3339） | 是 | 显示通知时间 |
| `raw_payload` | 任意 JSON 或 null | 否 | 不在详情中展示；保留自定义 Webhook 原始 JSON，WSS 中固定为 `null` |
| `url` | string 或 null | 否 | 提供时显示“前往处理 / Proceed”按钮 |
| `styles` | object 或 null | 否 | 设置 `type`、`title`、`tag`、`description`、`body` 的颜色 |
| `pid` | number 或 null | 否 | 不展示；保留来源进程信息 |
| `todo` | object 或 null | 否 | 用于待办任务接入和更新，不作为通用详情字段展示 |
| `expires_at` | string（RFC 3339）或 null | 否 | 控制过期后是否继续提醒，不直接展示 |
| `project` | object 或 null | 否 | 提供处理规则匹配和项目目录解析所需的项目身份与路径 |
| `handling_prompt` | string 或 null | 否 | 在通知处理区域显示可编辑、可复制的提示词，优先于规则模板 |
| `handling_state` | object 或 null | 否 | 记录上次发起 CLI 打开请求的时间、CLI ID 和项目目录；不表示 CLI 仍在运行或问题已解决 |
| `device_state` | object 或 null | 否 | 控制弹窗状态、已查看状态和重复提醒抑制 |

`todo` 可包含 `id`、`text`、`due_date`、`completed`。`project` 可包含可选的 `name`、`source_id`、`path`；`source_id` 优先作为规则匹配和目录映射的项目标识，`name` 作为后备，`path` 在打开 CLI 时必须是存在的本地绝对目录。`handling_state` 包含 `opened_at`（RFC 3339）、`cli_id`、`project_path`，由客户端在操作系统接受启动请求后维护，通知源通常省略。`device_state` 可包含 `opened_at`、`closed_at`、`popup_shown`，其中 `popup_shown` 控制是否显示“弹窗未点击”，`opened_at` 使其变为“已查看”。

### 2. 通知详情展示规则

- 数据格式为 JSON。
- `type`、`title`、`tag`、`tags`、`description`、`body`、`url` **全部为可选展示字段**，可以省略或设为 `null`；空字符串按未提供处理。
- 客户端不得因缺少其中任何展示字段而拒绝通知。
- `source` 是来源元数据，不属于上述可选展示字段：自定义 Webhook 会自动补为 `Custom`，WSS 的 `notification.event` 则必须提供。
- 字段名称使用小写蛇形命名；本版七个展示字段均为单个单词。`tag` 保留单标签兼容性，`tags` 提供完整多标签数组。
- 未识别字段不影响通知接收。自定义 Webhook 的原始 JSON 会继续保存在 `raw_payload` 中。

#### 2.1 字段定义

| 字段 | JSON 类型 | 必须 | 含义与展示行为 |
|------|-----------|------|----------------|
| `source` | string 或 object | 按通道 | 来源元数据。自定义 Webhook 省略时自动为 `Custom`；WSS 事件必填。`Poll`、`Hook` 分别使用 `{ "Poll": { "endpoint_name": "..." } }`、`{ "Hook": { "cli_name": "..." } }` |
| `type` | string | 否 | 通知类型，例如 `agent_hook`、`deployment`、`security_alert`。作为类型标签展示，不参与内部事件路由 |
| `title` | string | 否 | 通知标题。缺少时依次使用 `tag`、`type` 或本地化“通知”作为标题 |
| `tag` | string | 否 | 通知标签，例如 `Agent Hook`、`生产环境`。在标题旁显示为标签徽章 |
| `description` | string | 否 | 通知说明，适合一两句摘要。显示在正文上方 |
| `body` | string | 否 | 通知正文，支持多行文本；换行使用 `\n`。客户端保留换行并允许选择文本 |
| `url` | string | 否 | 通知跳转链接。提供时显示“前往处理 / Proceed”按钮；省略时不显示按钮 |

`source` 与 `tag` / `tags` 互不推导。来源中只有 `Poll` 和 `Hook` 因需要携带端点名称或 Agent 名称而使用对象结构，其他来源使用简单字符串；不要用标签重复表达来源信息。

`url` 建议使用绝对 `https://` 地址。通知源应只提交可信链接，并避免在链接中放置密码、Token 等敏感信息。

#### 2.2 字段展示颜色

可选的 `styles` 对象允许通知源分别设置 `type`、`title`、`tag`、`description`、`body` 五个字段的字体颜色和控件背景颜色：

```json
{
  "styles": {
    "type": { "color": "#00695C", "background_color": "#E0F2F1" },
    "title": { "color": "#172B4D", "background_color": "#F5F7FA" },
    "tag": { "color": "#6B21A8", "background_color": "#F3E8FF" },
    "description": { "color": "#334155", "background_color": "#F8FAFC" },
    "body": { "color": "#42526E", "background_color": "#F4F5F7" }
  }
}
```

每个字段样式都包含两个可选属性：

| 属性 | JSON 类型 | 含义 |
|------|-----------|------|
| `color` | string | 字段字体颜色 |
| `background_color` | string | 字段控件背景颜色 |

- 颜色值使用 CSS 颜色格式，例如 `#RGB`、`#RRGGBB`、`#RRGGBBAA`、`rgb()`、`hsl()` 或标准颜色名。
- `styles`、字段样式以及两个颜色属性都可以独立省略；未设置的颜色继续继承客户端主题。
- 样式只作用于对应字段，不会影响其他字段或应用全局主题；`type` 样式同时应用于类型徽章和详情左上角铃铛图标。
- `url` 不支持颜色配置。客户端始终使用内置主题绘制跳转按钮，并在解析时忽略、丢弃 `styles.url`，包括旧通知中的该配置。
- 通知源负责保证自定义前景色与背景色具有足够对比度。无效 CSS 颜色可能由客户端忽略。

#### 2.3 Agent Hook 默认配色

通过 `/hook/cli` 接入的 Agent Hook 会自动获得 `type: "agent_hook"`、`tag: "Agent Hook"` 及以下默认配色，已有 Hook 无需修改或重新安装：

| 字段 | 默认字体颜色 | 默认背景颜色 |
|------|--------------|--------------|
| `type` | `#6D28D9` | `#F3E8FF` |
| `tag` | `#6D28D9` | `#F3E8FF` |
| `title` | `#312E81` | 继承主题 |
| `description` | `#475569` | 继承主题 |
| `body` | `#334155` | `#F8FAFC` |

默认值逐字段、逐颜色属性合并。Agent 显式提供的 `type`、`tag` 或任何颜色属性均优先；未提供的部分才使用上表默认值。

### 3. 完整示例

```json
{
  "source": "Custom",
  "type": "agent_hook",
  "title": "Agent Hook 自动化任务触发与状态流转",
  "tag": "Agent Hook",
  "tags": ["automation", "production"],
  "description": "外部 Agent Hook 规则已成功触发，执行自动化任务分析与节点状态流转。",
  "body": "任务执行详情：\n- 触发源：外部 Agent Hook 触发器（#HK-0824）\n- 状态流转：任务触发 → 节点分析 → 状态更新 → 完成反馈\n- 结果状态：已完成（Success）\n\n执行日志：\n[10:42:00] 接收到外部 Agent Hook 回调信号\n[10:42:05] 开始自动化任务分析与节点匹配\n[10:42:12] 更新节点状态为 Success，任务流转完成",
  "url": "https://example.com/tasks/HK-0824",
  "project": {
    "name": "deepNotifier",
    "source_id": "najiejune/deepNotifier",
    "path": "/home/alice/projects/deepNotifier"
  },
  "handling_prompt": "请检查任务 HK-0824 的执行结果，确认是否还有需要处理的问题。"
}
```

只提供部分字段也是合法通知：

```json
{
  "title": "部署完成",
  "url": "https://example.com/deployments/42"
}
```

空对象同样符合**展示字段协议**；但它不是完整的 WSS `NotificationEvent`。WSS 事件还需要 `id`、`source`、`event_type`、`severity`、`timestamp` 等必填元数据：

```json
{}
```

### 4. 自定义 Webhook 接入

启用自定义 Webhook 后，向以下地址发送 `POST` 请求：

```text
http://127.0.0.1:<port>/webhook/custom
Content-Type: application/json
```

示例：

```bash
curl -X POST http://127.0.0.1:3927/webhook/custom \
  -H "Content-Type: application/json" \
  -d '{
    "type": "agent_hook",
    "title": "自动化任务完成",
    "tag": "Agent Hook",
    "description": "所有执行节点已同步更新。",
    "body": "结果状态：Success",
    "url": "https://example.com/tasks/HK-0824",
    "project_name": "deepNotifier",
    "source_project_id": "najiejune/deepNotifier",
    "cwd": "/home/alice/projects/deepNotifier",
    "handling_prompt": "请验证自动化任务的执行结果。"
  }'
```

为兼容现有配置，客户端仍支持 `custom_title_path` 和 `custom_body_path` 指定的嵌套路径。新通知源建议直接使用本文定义的顶层字段。

兼容别名：

- `notification_type` 可作为 `type` 的输入别名。
- `link` 可作为 `url` 的输入别名。

新实现应使用标准字段 `type` 和 `url`，不要依赖别名。

自定义 Webhook 的通知处理字段支持两种写法：直接使用嵌套的 `project.name`、`project.source_id`、`project.path` 和 `handling_prompt`，或使用顶层 `project_name`、`source_project_id`、`cwd` 和 `handling_prompt`。字符串形式的 `project` 也可作为项目名，`handling.prompt` 可作为提示词。WSS 使用标准的嵌套 `project` 对象和顶层 `handling_prompt`。

### 5. WSS 与系统推送

WSS 的 `notification.event` 使用同一组字段，外层消息格式继续遵循 [客户端—服务端协议 v1](protocol-v1.md)。系统推送中的 `event` 仍是完整 `NotificationEvent` JSON 字符串。

`type` 与现有的 `event_type` 含义不同：

- `type`：可选的展示分类，由通知源自由定义。
- `event_type`：内部事件路由和自动化行为标识，例如 `stop`、`todo`、`github.push`。

不要用 `type` 替代 `event_type` 的 Hook 或待办路由能力。

### 6. 元数据与降级展示

以下来源元数据继续用于界面和调度，但不属于本文的七个展示字段：

- `source`：显示通知来源。
- `severity`：`Info`、`Warning`、`Critical` 分别对应低、中、高优先级样式。
- `timestamp`：显示通知时间。
- `id`：WSS、补拉和推送去重。
- `expires_at`、`device_state`：控制提醒和回执行为。
- `project`、`handling_prompt`：为桌面端通知处理提供项目身份、目录和提示词。
- `handling_state`：保存本地 CLI 打开状态，不属于通知已解决状态。

客户端按字段是否存在进行降级展示，不显示无意义的空标签或空链接按钮。旧通知没有新增字段时会自动按缺省值处理，无需迁移历史数据。

---

## 移动端（Android / iOS）

deepNotifier 提供 Android / iOS 客户端，定位为「随身接收器」，让你离开电脑也能第一时间收到告警。

### 功能定位

移动端保留核心体验：

- 告警接收（WebSocket 实时推送 + 断线补拉）
- 系统通知（走操作系统通知栏）
- 通知历史、搜索、筛选和详情查看
- 轻量待办任务，支持自动接收告警中的待办
- 系统通知权限和语言设置
- Android 语音播报，可选系统 TextToSpeech 引擎或 Kokoro-82M 离线模型

在 Android 的 **设置 → 通知提醒** 中可开启语音播报、选择引擎并试听。系统 TTS 使用设备已安装的语音引擎和语音数据。选择 Kokoro 时若尚未安装离线包，会先弹出确认窗口，只有确认后才下载约 132 MB 的安装包；安装状态、下载进度和错误均显示在同一页面。两种引擎都遵循应用音量和勿扰状态，远程 WebSocket 告警与本地事件使用相同的播报链路。

移动端使用底部导航和精简的二级设置页。以下桌面功能不在移动端提供：本机 Webhook/待办监听服务、通知/待办轮询、通知处理、番茄钟、应用内定时勿扰、滚动字幕、弹窗卡片、Agent Hook 管理和声音自定义。桌面端产生的 Agent 告警仍可通过远程服务端转发到手机。若配置从桌面迁移而来，移动端启动时会忽略其中已启用的本地监听和轮询项。

### 工作原理

移动端 App 主动连接告警服务端（协议见 [protocol-v1.md](protocol-v1.md)，服务端由用户自行实现）：

- **前台**：通过 WebSocket 实时接收告警
- **后台**：操作系统可能冻结应用并断开 WebSocket，当前标准移动端需要回到前台后重连并补拉。

`src-tauri/mobile-bridge/` 提供 FCM、华为、荣耀、小米、OPPO、vivo、魅族的原生推送适配源码，但标准 Android APK 默认不包含这些厂商 SDK。不能依赖未配置厂商通道的 APK 在杀进程后继续接收告警；完整后台推送需要对应平台账号、应用审核、原生桥接集成和服务端推送密钥。

客户端认证、设备注册、断线补拉、注销和推送 Token 更新统一使用 WSS `/api/v1/ws`，不再调用客户端 REST 接口。

### 安装

| 平台 | 说明 |
|------|------|
| Android | 所有构建的客户端业务连接均要求 WSS；局域网测试也需由反向代理或测试服务端提供 TLS |
| iOS | 需在 macOS 上自行构建（见[构建文档](构建文档.md)） |

### 远程 WebSocket 订阅

远程订阅是 **deepNotifier 主动连接你部署的服务端**，服务端再通过这条长连接推送告警。桌面端进入 **设置 → 通知订阅 → 远程 WebSocket 订阅**；移动端进入 **设置 → 通知订阅** 后直接显示该配置。服务端不是 deepNotifier 自带的云端服务，需要远端开发者自行部署；完整字段定义见 [protocol-v1.md](https://github.com/najiejune/deepNotifier/blob/main/docs/protocol-v1.md)，也可在 **设置 → 帮助与关于 → Protocol v1 完整协议** 中离线阅读或打开本地 Markdown 文件。

#### 1. 在 deepNotifier 中连接

1. 在顶部填写 **服务器地址**：例如 `wss://alert.example.com` 或 `wss://192.168.1.10:3930`。所有环境都必须使用 TLS，明文 HTTP/WS 会被拒绝。
2. 地址填写服务根地址即可，**不要追加** `/api/v1/ws`。输入 `https://` 时会统一转换为 `wss://`，末尾 `/` 可有可无。
3. 点击「添加服务端」。App 先连接 `/api/v1/ws`（不带 token），等待服务端发送 `auth_required`，再按 `basic` 方式弹出账号密码认证窗口。旧版 `token` 认证不属于当前协议流程。
4. 认证和设备注册在同一条 WSS 上完成。App 保存 `device_id`、`ws_token` 和 `ws_token_expires_at`，服务端直接绑定当前连接，无需再次重连。每个服务端卡片分别显示连接状态、设备 ID、用户名、显示名称和错误信息。
5. 重复上述步骤即可添加多个服务端。各服务端的地址、设备凭证、断线重连和补拉水位完全独立，连接或断开一个服务端不会影响其他服务端。
6. 开启「自动连接」后，App 启动时会重连所有已注册服务端；移动端回到前台时也会重连。可单独连接、断开、重新认证或移除某个服务端，移除时会尝试注销对应设备并删除本地凭证。
7. 点击「编辑地址」可直接修改服务端 URL。保存后会断开旧连接、清除原设备认证信息，并由新地址重新下发认证方式；自定义 CA 默认保留。若新地址使用不同证书，点击「替换证书」选择新的 PEM 根 CA，验证成功后才会覆盖旧证书。

**通过命令一键新增或覆盖**：也可以在终端中同时指定地址和 CA 文件：

```powershell
# NSIS 当前用户安装的默认路径；MSI 默认路径为 C:\Program Files\deepNotifier\deep-notifier.exe
$exe = "$env:LOCALAPPDATA\deepNotifier\deep-notifier.exe"
& $exe --add-server "wss://192.168.1.10:3930" --ca-cert "C:\certs\deepnotifier-ca.pem"
```

也可以不经过临时文件，直接传 Base64 编码的完整 CA。PowerShell 示例：

```powershell
$exe = "$env:LOCALAPPDATA\deepNotifier\deep-notifier.exe" # MSI 请改为 C:\Program Files\deepNotifier\deep-notifier.exe
$caBase64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes("C:\certs\deepnotifier-ca.pem"))
& $exe --add-server "wss://192.168.1.10:3930" --ca-pem-base64 $caBase64
```

`--ca-cert` 与 `--ca-pem-base64` 必须二选一，不能同时提供。Base64 解码后同样会校验 PEM 内容；CMD 命令长度最多约 8191 字符，PowerShell 调用 exe 最终受 Windows 32767 字符限制，证书链较大时建议改用文件路径。

地址和 CA 会先校验。地址已存在时，终端会询问是否覆盖；确认后保留服务端 ID，但替换 CA 并清除旧认证信息。追加 `--yes` 可跳过确认并强制覆盖。应用正在运行时，命令通过仅监听本机回环地址的通道交给当前实例执行，并等待真实结果后输出成功或失败原因；未运行时会启动应用并应用配置。认证方式发现成功后会立即显示主窗口并打开对应认证页面，完成认证即可连接。

**内网自签名证书或私有 CA**：如果 HTTPS/WSS 握手因证书不受信任而失败，该服务端配置仍会保留。可在对应卡片的「TLS CA 证书」区域导入或替换已有的 **PEM 格式根 CA 证书**（通常为 `.pem`、`.crt` 或 `.cer`）。需要新证书时，使用本页面独立的「自签名证书工具」输入域名或 IP，生成以下三个文件；工具不会修改任何服务端配置：

| 文件 | 用途 |
|------|------|
| `deepnotifier-ca.pem` | 客户端信任的私有根 CA，由用户下载保管，需要时在服务端卡片手动导入 |
| `deepnotifier-server.pem` | 部署到服务端或 Nginx 等 TLS 反向代理的服务端证书 |
| `deepnotifier-server-key.pem` | 与服务端证书配套的私钥，仅部署到服务端，必须保密 |

生成结果仅保存在当前页面内存中，应用重启后清空；三个文件需分别点击下载并自行保管，下载时不会覆盖已有文件。已下载文件不会因应用重启而删除。根 CA 和服务端证书有效期可分别设置为 1–36500 天（默认分别为 3650 天和 825 天），且服务端证书有效期不能超过根 CA；私钥不会写入 deepNotifier 配置。部署服务端证书和私钥后，在对应服务端卡片导入根 CA，再点击「重新认证」；已注册服务端则重新连接。自定义 CA 在系统根证书基础上追加，仅用于 deepNotifier 的认证、设备注册、历史补拉和 WebSocket 长连接，不修改操作系统证书库，也不会关闭证书或域名校验。使用已有证书时，请确认地址中的域名/IP 已包含在服务端证书的 SAN 中。

WebSocket 握手返回 401/403、收到带 `reason` 的 `auth_required`、业务返回 `unauthorized`，或平台发送 `device_revoked` / `credentials_revoked` 时，App 会清除本地设备凭据并停止自动重连。点击「重新认证」后输入账号和密码，服务端验证通过才能注册新设备或恢复原设备；App 不会使用旧 Token 静默注册，也不会自动创建新设备。普通网络错误不会触发认证弹窗。旧配置缺少 `ws_token_expires_at`，或本地到期字段非法、已经过期时，App 仍会先连接平台验证，不会在本地直接判定失效。新服务端接受旧 Token 后会立即轮换为限时 Token；旧服务端不支持轮换时，已有设备仍可按旧流程连接。

> deepNotifier 与服务端入口之间始终必须使用 HTTPS/WSS。业务后端可以只监听本机 HTTP，但必须由 Nginx 等反向代理加载上述服务端证书和私钥，对外提供 TLS，并正确转发 WebSocket Upgrade。桌面端和手机使用相同限制。

#### 2. 服务端需要实现的消息

| 消息 | 必需性 | 用途 |
|------|--------|------|
| `auth_required` / `authenticate` | 必需 | 通过 WSS 下发并完成账密认证 |
| `register_device` / `device_registered` | 必需 | 在账密已认证的同一 WSS 上注册或恢复设备，签发限时 `ws_token` 并绑定当前连接 |
| `ws_token_rotated` / `ws_token_rotation_ack` | 生产环境必需 | 轮换设备会话 Token；客户端成功持久化后确认，旧 Token 仅在宽限期内有效 |
| `catch_up` / `events` | 生产环境必需 | 断线补拉，按时间升序返回最多 200 条事件，并可携带本设备处理状态 |
| `unregister_device` / `operation_succeeded` | 建议 | 客户端主动注销设备 |
| `update_push_token` / `operation_succeeded` | 原生推送时需要 | 更新 FCM 或国内厂商 Token，并携带 `push_provider` |
| `device_revoked` / `credentials_revoked` | 建议 | 平台主动注销设备或吊销凭证，客户端停止自动重连 |
| `ping` / `pong` | 建议 | 心跳保活，不表示认证状态 |
| `GET /healthz` | 仅部署入口 | 可选的健康检查，不属于 WSS 业务消息 |
| `POST /push` | 仅 Demo | 模拟业务系统投递通知，不属于正式客户端协议 |

所有 WSS 协议 JSON 都带数值字段 `"v": 1`；事件时间等字段使用带时区的 RFC 3339 格式，心跳 `ts` 使用 Unix 秒时间戳。请求使用 `request_id` 关联响应，错误统一使用 `error.code` 和 `retryable`。`ws_token` 是唯一的设备会话凭据，必须支持到期、轮换和吊销；账密仅用于注册和失效后的重新认证。

#### 3. 首次认证与设备注册

**账密认证**：未认证 WebSocket 建立后，服务端先发送：

```json
{ "v": 1, "type": "auth_required", "method": "basic" }
```

用户在弹窗中输入账号和密码，App 在同一 WSS 上发送 `authenticate`。密码只用于此次认证，不会保存；认证成功响应不返回用户级 Token。

注册同样在当前 WSS 上完成：

```json
{
  "v": 1,
  "type": "register_device",
  "request_id": "req-register-1",
  "platform": "android",
  "push_provider": "huawei",
  "push_token": "...",
  "name": "Pixel 8"
}
```

成功响应示例：

```json
{
  "v": 1,
  "type": "device_registered",
  "request_id": "req-register-1",
  "device_id": "dev_x7f3a9",
  "ws_token": "wst_4b8c...",
  "ws_token_expires_at": "2026-12-28T18:00:00+08:00",
  "user": { "username": "alice", "display_name": "Alice" }
}
```

`user` 可省略；提供后 App 会展示其中的 `username` 和 `display_name`。错误通过 `error.code`、脱敏的 `message` 和 `retryable` 返回，不再使用业务 REST 状态码。服务端应持久化设备与用户的关系，并保证 `ws_token` 难以猜测、可过期、可轮换、可撤销。只有完成账密认证的连接可以注册；重新认证可携带原 `device_id` 请求恢复，但服务端不能只凭该 ID 签发 Token。

服务端在旧 `ws_token` 到期前发送 `ws_token_rotated`。App 校验 Token、轮换 ID 和未来到期时间，成功保存后返回 `ws_token_rotation_ack`。旧 Token 只在服务端指定的宽限期内继续有效。ACK 丢失或未完成轮换时重连，服务端必须重发同一轮换消息。完整字段见 [客户端—服务端协议 v1](protocol-v1.md)。

#### 4. 建立长连接并推送通知

注册成功后当前 WSS 已完成绑定。只有后续断线重连时，App 才使用保存的 `ws_token`：

```text
wss://alert.example.com/api/v1/ws?token=wst_4b8c...
```

服务端验证 token 后必须先发送 `hello`：

```json
{ "v": 1, "type": "hello", "server_time": "2026-08-01T12:00:00+08:00", "missed_events": 0, "capabilities": ["notification_feedback", "backfill_state", "expiration"] }
```

客户端会回应带自身 `capabilities` 的 `hello`。双方只使用共同支持的能力；省略该字段表示旧端不支持扩展。之后服务端每 25 秒发送一次 `{ "v": 1, "type": "ping", "ts": 1700000000 }`，客户端以相同 `ts` 返回 `pong`；连续两次未回应时可断开连接。

有告警时，服务端向该用户的在线设备发送：

```json
{
  "v": 1,
  "type": "notification",
  "event": {
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "source": "Custom",
    "event_type": "deploy.finished",
    "title": "Deploy finished",
    "body": "Build #42 passed",
    "severity": "Info",
    "timestamp": "2026-08-01T12:00:00+08:00",
    "url": "https://ci.example.com/build/42",
    "project": {
      "name": "deepNotifier",
      "source_id": "najiejune/deepNotifier"
    },
    "handling_prompt": "请检查构建 #42 并处理发现的问题。",
    "handling_state": null,
    "raw_payload": null
  }
}
```

`id` 必须全局唯一，客户端用它去重；`severity` 只能是 `Info`、`Warning` 或 `Critical`；`url` 可省略或设为 `null`。可选 `expires_at` 指定 RFC 3339 过期时间，过期事件仍写入历史，但不再弹窗、发声或滚动字幕。待办通知使用 `event_type: "todo"` 并附带 `todo` 对象，格式见本文「待办通知」。

用户主动点击或关闭通知时，支持 `notification_feedback` 的服务端会分别收到 `action: "opened"` 或 `"closed"` 的 `notification_feedback` 消息，含 `event_id` 和 `occurred_at`。超时和程序化关闭不会发送回执。服务端应按 `(device_id, event_id)` 保存状态，用于停止重复提醒，并在后续补拉的 `event.device_state` 中返回 `opened_at` / `closed_at`；已处理事件只入库，不重复强提醒。

#### 5. 多语言服务端 Demo

仓库提供 **Rust、Go、Node.js、Python、Java、C#、C++、C** 八种版本。它们都包含 Basic 认证方式下发、账密入口、设备注册、WebSocket 连接和 `/push` 广播。Rust Demo 默认监听 `3930`，可通过 `DEMO_PORT` 修改端口。

桌面端进入 **设置 → 通知订阅 → 远程 WebSocket 订阅 → 服务端实现示例**，即可切换语言查看并复制完整代码（移动端不提供此入口）。

> **Demo 边界**：示例默认监听 `0.0.0.0:3930`，接受任意非空账密，设备注册时生成随机设备 ID、限时 `ws_token` 和到期时间，后续重连会校验 Token 与有效期。通知向所有已注册连接广播，便于快速联调。Rust Demo 额外提供内存事件补拉、能力协商、交互回执、过期时间、`ws_token` 定期轮换（默认每 300 秒，可用 `DEMO_WS_TOKEN_ROTATE_SECS` 调整，设为 `0` 关闭）、ACK 重发和吊销接口；Token 有效期与旧 Token 宽限期分别通过 `DEMO_WS_TOKEN_TTL_SECS`、`DEMO_WS_TOKEN_OLD_GRACE_SECS` 调整。其他语言示例保留基础推送流程。它们都不实现真实用户校验、设备持久化、事件持久化、FCM/APNs 或 TLS，不能原样暴露到公网。`/push` 也只是测试入口，生产环境应由你的业务服务在认证后调用内部投递逻辑。

#### 6. 本地联调与推送测试

以 Rust 为例，在电脑上的仓库根目录运行：

```bash
DEMO_PORT=3931 cargo run -p dn-core --example demo_server
```

也可启动其他语言版本，代码见上述「服务端实现示例」入口。Demo 本身不实现 TLS，因此用 Nginx 将本机 `3931` 转发为对外 HTTPS/WSS `3930`：

```nginx
server {
    listen 3930 ssl;
    ssl_certificate     /path/to/deepnotifier-server.pem;
    ssl_certificate_key /path/to/deepnotifier-server-key.pem;
    location / {
        proxy_pass http://127.0.0.1:3931;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
    }
}
```

然后在 deepNotifier 中：

1. 服务器地址填写 `https://<电脑IP>:3930` 并添加。首次证书校验失败属于预期，配置会保留。
2. 在同一页面的「自签名证书工具」中输入电脑 IP 并生成证书，分别下载三个文件。该工具不会自动配置任何服务端。
3. 将下载的服务端证书和私钥放到上面的 Nginx 路径并重载 Nginx，然后返回服务端卡片，点击「导入证书」或「替换证书」，选择下载的 `deepnotifier-ca.pem`。
4. 点击「重新认证」，填写任意非空账号和密码。
5. 确认状态变为「已连接」，且页面显示随机生成的 `dev_...` 设备 ID，以及 `demo-user` 和 `Demo User`。
6. 调用 Demo 的 `/push`：

```bash
curl -X POST http://127.0.0.1:3931/push \
  -H "Content-Type: application/json" \
  -d '{"title":"Deploy finished","body":"Build #42 passed","severity":"Info","event_type":"deploy.finished","url":"https://ci.example.com/build/42"}'
```

响应中的 `delivered_to` 表示当前收到的连接数；已连接时应为 `1` 或更大，同时 deepNotifier 出现通知并写入历史。若为 `0`，先检查设备是否显示在线、服务端日志和防火墙；若连接失败，检查地址、端口、认证方式及 TLS/明文限制。

#### 7. 断线补拉与生产部署清单

已认证连接的 `hello.missed_events` 大于 0 时，App 在当前 WSS 上发送 `catch_up`（携带本地最后事件时间和 `device_id`），服务端用相同 `request_id` 返回 `events`。客户端按 `event.id` 去重合并，单次最多补收 200 条。服务端需要保存离线期间的事件，并按设备或用户隔离数据。支持 `backfill_state` 时，已打开/已关闭事件通过 `device_state` 返回，客户端保留历史但不再提醒。

正式上线前至少完成：

- 使用 HTTPS/WSS，校验 Basic 凭据和每个 WebSocket 连接的设备 token；不要信任客户端提交的用户身份。
- 使用安全随机数生成并散列存储 token，支持过期、撤销和设备注销；在 `ws_token` 到期前签发新 Token，等待客户端保存确认，未完成时重发，并在宽限期后吊销旧 Token；不要把密码或 Token 写入日志。
- 按用户/设备保存连接与离线事件，实现 `events` 补拉、唯一事件 ID 和去重；`ack` 可用于送达统计，主动打开/关闭回执可用于停止重复提醒。
- 实现 25 秒心跳及超时清理，并检查 Nginx 等反向代理的 WebSocket Upgrade 和读取超时配置。
- 限制请求体和消息大小，为 `/push` 或内部投递入口增加鉴权、授权与限流。
- 标准移动端后台/杀进程投递仍需另行完成 FCM/APNs 原生桥接，不能把 WebSocket 在线推送当作系统后台推送。

---

## 检查更新

桌面端进入 **设置 → 帮助与关于 → 检查更新**，点击按钮手动检查。发现新版本后会显示版本号和更新说明，只有点击 **下载并安装** 才会下载。下载完成后由 Tauri 验证安装包签名并启动安装；Windows 通常会自动退出并完成重启，其他桌面平台可按界面提示重启。

更新服务器地址和公钥在安装包构建时内置，不能在界面或 `config.toml` 中修改。网络错误会显示为检查失败，不会误报为已是最新版。移动端不提供此功能。服务端接口与签名发布流程见 [检查更新协议](https://github.com/najiejune/deepNotifier/blob/main/docs/update-protocol.md)。

---

## 配置存储

主要配置和持久化数据保存在系统应用配置目录中：

- **Windows**: `%APPDATA%/com.deepnotifier.app/`
- **macOS**: `~/Library/Application Support/com.deepnotifier.app/`
- **Linux**: `~/.config/com.deepnotifier.app/`

文件说明：

| 文件 | 格式 | 内容 |
|------|------|------|
| `config.toml` | TOML | 应用设置 |
| `history.json` | JSON | 通知历史 |
| `todos.json` | JSON | 待办事项列表及番茄数 |

每个任务独立的番茄钟参数另行保存在 WebView `localStorage` 的 `deepnotifier_todo_timer_configs` 键中。

---

## 快捷键与操作

| 操作 | 说明 |
|------|------|
| 点击关闭按钮 ✕ | 隐藏到托盘 |
| 托盘菜单 →「显示 deepNotifier」 | 显示主窗口 |

---

## 常见问题

### Q: 如何彻底退出应用？

A: 右键系统托盘图标 → 点击「退出」。

### Q: 收到通知但没有声音？

A: 检查：1) 通知设置中声音是否开启；2) 勿扰模式是否启用；3) 系统音量是否正常。

### Q: 滚动字幕不显示？

A: 检查：1) 通知设置中字幕是否开启；2) 勿扰模式是否启用；3) 在滚动字幕设置中点击「预览」测试。

### Q: 多显示器下字幕只在主屏幕显示？

A: deepNotifier 会自动为每个显示器创建独立的字幕窗口。如果字幕未出现在副屏，请重启应用后重试。

### Q: Webhook 收不到通知？

A: 确保：1) 本机 Webhook 服务已启用；2) 端口未被防火墙阻止；3) 如果 deepNotifier 在内网，需要配置内网穿透。

### Q: 如何重置所有设置？

A: 进入 **设置** → 点击右上角「重置」→ 点击「确认」。

### Q: 手机杀进程后还能收到告警吗？

A: 当前标准移动端不能。应用运行期间通过 WebSocket 接收，回到前台后自动重连并补拉。杀进程后的投递需要完成 FCM/APNs 原生桥接、配置推送凭据并实现服务端推送；仅有模板代码并不等于已经支持。

### Q: 连接状态一直显示「离线」？

A: 依次检查：1) 地址是否使用 `https://` 或 `wss://`，账号密码是否正确；2) 手机与服务器网络是否互通（同一局域网、防火墙放行）；3) 服务端或反向代理是否已部署证书，SAN 是否包含当前域名/IP，客户端是否已导入对应根 CA。所有版本都拒绝明文 HTTP/WS。

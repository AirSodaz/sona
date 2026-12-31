# Sona Desktop: Tauri 向 GPUI 重构计划与模块清单

> 本文档是 `sona`（Tauri v2 + React）向 `sona-desktop-gpui`（Rust + `gpui-kit`）全面重构的权威实施蓝图与模块映射清单。文档记录了架构分层、共享后端下沉策略、全量模块迁移清单、核心技术难点设计、分阶段里程碑及最终切换下线 Tauri 的完整路径。

---

## 1. 重构目标与已对齐核心决策

| 维度 | 已确认决策 |
| --- | --- |
| **终态目标** | 达成与现有 Tauri 客户端**全功能对等并完全替代 Tauri**；并行开发期与 Tauri 共存，支持随时侧对侧启动对比。 |
| **数据与配置兼容** | **100% 复用现有本地数据目录**（SQLite Schema 12、历史转录、摘要/快照、保留音频、分层配置、Keyring/加密凭证、Sync 保险库、本地模型目录），用户在 Tauri 与 GPUI 间切换零迁移成本。 |
| **历史包袱清理** | 清理纯历史遗留与 WebView 专属层：移除旧单实例 `emby_*` 命令（统一收口到多配置 `media_server`）、移除 `sona-ts-bind`/`bindings.ts`、移除 `storage_clear_webview_browsing_data` 与 `tauri-plugin-prevent-default`、移除前端 Web/Mock transport 驱动层。 |
| **后端共享策略** | **渐进抽离共享桌面后端**：将 `platforms/desktop/src/` 中的纯 Rust 核心（`DesktopServices`、`integrations/*`、`platform/*` 非 Tauri 部分）与原前端 TS 业务编排逐步下沉到共享层，Tauri 改为薄壳引用，确保并存期双方共用同一套后端且 Tauri 零回归。 |
| **Workspace 分层** | 扩展 `scripts/architecture-policy.mjs`，新增经评审的共享桌面运行时 crate（`platforms/desktop-runtime/` / `sona-desktop-runtime`），允许组合 `core + application + adapters + providers` 并供 `sona` 与 `sona-desktop-gpui` 共同依赖；纯用例下沉 `sona-application`，独立协议（如 `MediaServer`）下沉 `adapters/`。 |
| **GPUI 内部组织** | `sona-desktop-gpui` 初期保持**单 crate**，内部严格遵循 `gpui-kit` Coding Guides **按业务能力分模块**（禁止按技术角色拆成全局 `views/`、`models/`、`modals/`）；待单个能力域体量显著膨胀时再平滑拆分为子 crate。 |
| **UI 视觉与交互定位** | **高度还原现有 Tauri UI 布局与视觉细节**：1:1 复刻暖灰/暗色悬浮岛风格、顶部三模式导航（`Create` / `Projects` / `Tools`）、弹窗式设置页及核心微交互；底层使用 `gpui-kit` 组件与自定义 Sona 主题令牌层驱动，避免视图层散落硬编码色值。 |
| **转录段落编辑器** | **一步到位自研 GPUI 行内富文本编辑器**：在转录工作台阶段直接交付完整 `Span` 数据模型 + GPUI `EntityInputHandler` 编辑器，支持 `bold`/`italic`/`underline`/`strikethrough`/`code` 5 种行内格式、CJK IME、Enter 拆段、Backspace 合并段、逐词点击跳转高亮，并与现有 Lexical HTML 存储格式双向无损兼容。 |
| **原生音频播放引擎** | 基于工作区现有 `cpal 0.18` + `symphonia 0.6` + `ringbuf 0.6` 自建原生音频播放引擎（置于共享桌面运行时），集成纯 Rust 变速不变调算法（WSOLA/OLA），统一负责播放/暂停/毫秒级 Seek/倍速/音量/波形与语音输入提示音。 |
| **目标平台优先级** | **Windows 与 macOS 从第一阶段同步作为一等公民推进**（每个里程碑两端同步验证）；**Linux 放后期（M7）统一补齐**，架构层面保持三端平台抽象清晰。 |
| **i18n 与静态资源** | 与 Tauri 前端完全解耦：在 `platforms/desktop-gpui/` 内采用独立 Rust i18n 方案（`rust-i18n` + YAML，一次性从现有 5 语言 JSON 迁移）并复制全部供应商/模型/客户端/托盘静态资源至 `platforms/desktop-gpui/assets/`。 |
| **测试、CI 与切换** | 纳入全链路质量规划：Rust 单元测试 + `#[gpui_kit::test]` UI 集成测试 + `gpui_kit::driver` 实机视觉回归（macOS 截图对比 Tauri）+ 架构守卫脚本同步更新 + 打包发布/Minisign 自动更新 + Beta 灰度切换与 Tauri 下线路径。 |

---

## 2. 总体目标架构与 Workspace 分层

### 2.1 目标依赖拓扑

当前 `scripts/architecture-policy.mjs` 规定 `host` 角色仅允许依赖 `core / application / inbound-adapter / outbound-adapter / provider`，严禁 `host -> host` 依赖。由于 `DesktopServices`、`integrations/asr`、`integrations/models`（`LocalModelPool`）、`integrations/audio` 等模块需要同时组装多个 `outbound-adapter` 与 `provider`，不能放入只允许依赖 `core` 的 `sona-application`，因此新增一个受控的共享运行时层 `desktop-runtime`：

```text
                        +-----------------------------+
                        |          sona-core          |  role: core
                        +--------------+--------------+
                                       ^
                   +-------------------+-------------------+
                   |                                       |
      +------------+------------+             +------------+------------+
      |    sona-application     |             |   adapters/* &          |
      |    sona-sync            |             |   providers/*           |
      |   (role: application)   |             |  (incl. new             |
      +------------+------------+             |   sona-media-server)    |
                   ^                          +------------+------------+
                   |                                       ^
                   +-------------------+-------------------+
                                       |
                        +--------------+--------------+
                        |    sona-desktop-runtime     |  role: desktop-runtime (NEW)
                        |  platforms/desktop-runtime/ |  (纯 Rust, 严禁 tauri::* / gpui::*)
                        +--------------+--------------+
                                       ^
                   +-------------------+-------------------+
                   |                                       |
      +------------+------------+             +------------+------------+
      |      sona (Tauri)       |             |    sona-desktop-gpui    |
      |   platforms/desktop/    |             |  platforms/desktop-gpui/|
      |      (role: host)       |             |       (role: host)      |
      |  [薄壳: IPC/WebView/托盘]|             | [GPUI UI + 原生壳 + 副窗]|
      +-------------------------+             +-------------------------+
```

### 2.2 架构守卫脚本同步变更清单

在 M0 阶段调整 Workspace 边界时，必须同步更新以下自动化守卫并确保 `pnpm run test:scripts` 全绿：

| 守卫文件 | 变更内容 |
| --- | --- |
| `scripts/architecture-policy.mjs` | 1. 在 `EXPECTED_ROLES` 注册 `sona-desktop-runtime`（role: `desktop-runtime`）和 `sona-media-server`（role: `outbound-adapter`）。<br>2. 在 `ALLOWED_TARGET_ROLES` 新增 `desktop-runtime -> {core, application, inbound-adapter, outbound-adapter, provider}`，并允许 `host` 依赖 `desktop-runtime`。<br>3. 在 `ROLE_DIRECTORY_ROOTS` 注册 `desktop-runtime -> 'platforms'`。<br>4. 在 `findPublicStringErrors()` 中将 `desktop-runtime` 纳入公共签名强类型错误检查（禁止对外暴露 `Result<_, String>`）。<br>5. 随里程碑推进将 `sona-desktop-gpui` 纳入 `HOST_PACKAGE_NAMES` 及 `HOST_CAPABILITY_MATRIX`（其中 `ts-bind` 标为 `out of scope`）。 |
| `scripts/crate-boundaries.test.js` | 验证 `sona-desktop-runtime` 严禁依赖 `tauri`、`gpui`、`gpui-kit` 及任意 `host` crate。 |
| `scripts/host-capability-matrix.test.js` | 在 M7/M8 接入 `sona-desktop-gpui` 为正式受检桌面 Host，校验其依赖与能力矩阵一致。 |
| `scripts/host-wiring-inventory.test.js` | 补充 `sona-desktop-gpui` 的组合根校验（`platforms/desktop-gpui/src/lib.rs`、`platforms/desktop-gpui/src/runtime/`）；并在 `sona` 改为委托 `sona-desktop-runtime` 后保持接线标记一致。 |
| `docs/architecture.md` & `docs/agent-map.md` | 同步记录 `desktop-runtime` 角色、新 crate 路径及 `sona-desktop-gpui` 模块导航，并通过 `node --test scripts/agent-navigation.test.js`。 |

---

## 3. 共享后端下沉与现有代码盘点清单

### 3.1 `platforms/desktop/src/` Rust 后端去向清单

对现有 `platforms/desktop/src/` 下约 140 个文件逐域盘点如下：

| 现有路径（`platforms/desktop/src/`） | 现状耦合度 | 目标归属 | 改造要点 |
| --- | --- | --- | --- |
| `services/mod.rs`、`services/db_runner.rs` | 几乎零 Tauri（仅注释/少量辅助） | `sona-desktop-runtime` | `DesktopServices` 与 `DesktopServicesBuilder` 直接成为双端统一服务容器。 |
| `integrations/asr/*`（11 文件） | 极低（仅 `mod.rs` 1 处） | `sona-desktop-runtime` | 将事件发射完全收口到 `EventEmitterPort`，移除残余 `tauri` 引用。 |
| `integrations/audio/*`（8 文件） | 零 Tauri | `sona-desktop-runtime` | 直接迁入；与新增 `playback/` 原生播放引擎共享 `cpal` 设备查询与音频流生命周期。 |
| `integrations/models/*`（`LocalModelPool`） | 零 Tauri | `sona-desktop-runtime` | 完整保留 VRAM 释放策略、Game Mode 进程检测、Live ASR 常驻与 Batch 空闲回收。 |
| `integrations/translation/*`（4 文件） | 零 Tauri | `sona-desktop-runtime` | 直接迁入（含 ONNX NMT 与在线翻译池）。 |
| `integrations/llm/*`（8 文件） | 极低（仅 `commands.rs` 1 处） | `sona-desktop-runtime` | 保留流式分片、并发信号量与 `EventEmitterPort` 进度推送。 |
| `integrations/streaming.rs` | 零 Tauri | `sona-desktop-runtime` | 直接迁入。 |
| `integrations/media_server/*`（7 文件） | 零 Tauri | `adapters/media_server/` (`sona-media-server`) | 抽离为标准 `outbound-adapter`，统一承接 Emby & Jellyfin 登录、库浏览、多片段、302 流式拉取音频与字幕上传。 |
| `integrations/emby/*`（3 文件） | 零 Tauri（旧单实例兼容） | **保留于 Tauri 直至下线，GPUI 不迁移** | GPUI 全面使用 `sona-media-server`，彻底清除旧单实例 Emby 历史包袱。 |
| `platform/repositories/*`（18 文件） | 中低（部分函数接收 `AppHandle`） | `sona-desktop-runtime` | 剥离 `AppHandle` 参数，改为接收 `DesktopServices` / `PathBuf` / `EventEmitterPort`；Tauri 命令层做 1 行转发。 |
| `platform/storage/*`（5 文件） | 低（仅路径解析借用 `AppHandle`） | `sona-desktop-runtime` | 以统一 `DesktopPaths` 抽象（OS 标准 AppData/LogDir）替代 `app.path()`。 |
| `platform/models/*`（7 文件） | 中低（下载进度发射借用 `AppHandle`） | `sona-desktop-runtime` | `DownloadState` 统一经 `EventEmitterPort` 推送进度，移除 `tauri::AppHandle` 耦合；保留 `hardware`、`memory_probe`、`media_detector`、`preset`、`speaker_processing`。 |
| `platform/network.rs`、`platform/logging.rs` | 零 Tauri | `sona-desktop-runtime` | 直接共享全局代理同步与结构化日志格式。 |
| `platform/cli/*`（3 文件） | 零 Tauri | `sona-desktop-runtime` | PATH 环境变量安装/卸载与 Shell 补全脚本安装逻辑双端复用。 |
| `platform/agent_control/*`（16 文件） | 中（`server.rs`、`tracker.rs`、`facade.rs` 耦合 `AppHandle`） | `sona-desktop-runtime` | 引入 `AgentHostHooks` trait（用于托盘连接态更新、主窗聚焦等主机回调），使 MCP Agent Control 服务与全部 Facade 方法完全脱离 Tauri。 |
| `platform/system/{archive, audio, env, power, time, dialog}.rs` | 低 | `sona-desktop-runtime` | 纯系统能力（归档、系统音频静音、电源防休眠、`rfd` 封装、时钟）下沉共享。 |
| `platform/system/{event, host, status, paths, blocking, console, windows_chrome, macos_chrome, linux_chrome}.rs` | 高（强依赖 Tauri/WebView 窗口句柄） | 保留在 `platforms/desktop/`；GPUI 在 `desktop-gpui/src/platform/` 实现对等版本 | Tauri 侧保持不动；GPUI 侧基于 GPUI Window / RawWindowHandle + 原生 Win32/AppKit 实现。 |
| `app/{setup, tray, window, window_state, server, settings, dashboard}.rs` | 高 | `server` 控制器下沉 `sona-desktop-runtime`，其余保留于 Tauri | GPUI 在 `desktop-gpui/src/app/` 与 `src/platform/` 实现对应生命周期管理。 |
| `commands/*.rs`（22 模块，~210 个命令） | 100% Tauri IPC 边界 | 保留于 `platforms/desktop/`，逐步薄化 | 随着共享后端下沉，命令函数退化为参数转换 + 调用 `DesktopServices` / `sona-desktop-runtime`；GPUI 直接调用 Rust 异步方法，零 JSON IPC 开销。 |

### 3.2 原 TypeScript 前端业务编排下沉清单

当前 `platforms/desktop/frontend/src/services/` 中存在大量重型业务状态机与调度器，必须借此次重构下沉到 Rust 层（优先 `sona-application`，涉及桌面硬件/运行时者入 `sona-desktop-runtime`），消除前后端逻辑割裂：

| 原 TS 模块（`frontend/src/services/`） | 下沉目标 | 说明 |
| --- | --- | --- |
| `transcriptAutoSaveRuntime.ts`、`transcriptSnapshotService.ts`、`snapshotMilestoneHelper.ts` | `sona-application` | 自动保存防抖状态机、变更脏检测、里程碑快照触发策略。 |
| `batch/*`（`batchQueueCoordinator`、`batchItemProcessor`、`batchProgressTracker`、`batchTranslationRuntime`、`streamingBatchQueue`、`streamingTranslationScheduler`） | `sona-desktop-runtime`（核心排队模型入 `sona-application`） | 批处理任务调度、并发控制、取消恢复、实时流式翻译队列与历史落库同步。 |
| `pipeline/*`（`pipelineExecutionEngine`、`streamingPostProcessingScheduler`）、`projectPipeline.ts` | `sona-application` | 项目级自动化流水线（转录 -> 润色 -> 翻译 -> 摘要 -> AI 重命名 -> 自动导出）与流式分段后处理调度。 |
| `recordingStream.ts`、`recordingPostProcessing.ts`、`recordingTranslationRuntime.ts`、`hooks/audioRecorder/*` | `sona-desktop-runtime` | 录音会话状态机（空闲/准备/录音/暂停/收尾排空）、草稿绑定、录音后自动后处理编排。 |
| `llm/llmJobScheduler.ts`、`polishService.ts`、`translationService.ts`、`summaryService.ts`、`aiRenameService.ts`、`retranscribeService.ts` | `sona-desktop-runtime` | LLM 作业调度、任务锁（`documentMutationCoordinator`）、分段润色/翻译流式预览合并与失败重试。 |
| `captionSessionRuntime.ts` | `sona-desktop-runtime` | 实时字幕会话生命周期、双语翻译开关、窗口状态同步推送。 |
| `voiceTyping/*`（7 文件：`SessionMachine`、`MicrophoneRuntime`、`PolishService`、`Context`、`Sounds` 等） | `sona-desktop-runtime` | 语音输入完整有限状态机（Idle -> Listening -> Processing -> Polishing -> Injecting -> Done/Error）、上下文抓取、提示音与文本注入编排。 |
| `automation/*`（4 文件） | `sona-desktop-runtime` | `notify` 文件夹监控事件去抖、规则匹配、自动入队与去重落库。 |
| `diagnostics/*`（9 文件） | `sona-application` + `sona-desktop-runtime` | 硬件/模型/输入/运行时/场景就绪度综合体检与诊断报告导出。 |
| `modelDownloadCoordinator.ts`、`syncRuntimeService.ts`、`configMigrationService.ts`、`quitGuard.ts` | `sona-desktop-runtime` | 下载队列与断点续传协调、Sync 定时/事件驱动同步、配置自愈、安全退出守卫（活跃录音/下载/批处理/API 作业拦截）。 |

### 3.3 Tauri 插件与前端重型依赖 -> Rust / GPUI 精确替代清单

| 现有 Tauri 插件 / JS 依赖 | 职责 | GPUI 替代方案 |
| --- | --- | --- |
| `tauri` + WebView2 / WKWebView / WebKitGTK | 窗口渲染、路由、DOM | `gpui-kit = "1"`（GPUI + `gpui_kit::component` + `gpui_kit::base`） |
| `tauri::ipc` + `sona-ts-bind` + `bindings.ts` | 前后端 RPC 与事件 | 直接 Rust 函数调用 + `EventEmitterPort` -> `GpuiEventBus`（零序列化跨语言开销） |
| `tauri` `tray-icon` + macOS `app.set_menu` | 系统托盘 + macOS 顶部菜单栏 | `tray-icon` + `muda`（托盘菜单）+ GPUI `cx.set_menus(...)`（macOS 本地化原生应用菜单栏） |
| `tauri-plugin-global-shortcut` | 全局快捷键（语音输入/字幕） | `global-hotkey` crate（支持按键按下/抬起 Hold-to-Talk 与组合键） |
| `tauri-plugin-dialog` / `rfd` | 原生文件/目录选择框 | `rfd`（异步原生系统对话框）或 GPUI `cx.prompt_for_paths` / `prompt_for_new_path` |
| `tauri-plugin-opener` | 打开外部链接/本地文件夹 | `open` crate（跨平台系统默认打开器与文件管理器定位） |
| `tauri-plugin-single-instance` + `deep-link` | 单实例互斥与 `sona://` URL 唤起 | OS 级具名互斥+本地 IPC（Windows Named Pipe / macOS & Linux Unix Domain Socket）+ 协议注册（Windows Registry / macOS `CFBundleURLTypes` + GPUI `on_open_urls` / Linux `.desktop`） |
| `tauri-plugin-autostart` | 开机自启（含 `--autostart` 参数） | `auto-launch` crate（Windows Registry Run / macOS LaunchAgent / Linux XDG autostart） |
| `tauri-plugin-window-state` | 主窗几何位置/最大化状态持久化 | 自研轻量 `WindowStateStore`（JSON 存本地配置目录，含多屏越界校正，排除副窗） |
| `tauri-plugin-updater` | Minisign 校验 + 渠道更新 | `reqwest` + 工作区已有 `minisign-verify` + 沿用 `updater.json` 格式 + 平台安装器拉起/退出替换 |
| `tauri-plugin-log` | 滚动文件日志 + 动态日志级别 | `tracing` + `tracing-appender`（兼容 `log` 桥接、保留 5 份 10MB 轮转、复用现有日志格式与目录） |
| `tauri-plugin-fs` / `http` / `process` / `shell` | 文件/网络/进程控制 | Rust 标准库 `std::fs` / `tokio::fs` / `reqwest` / `std::process` |
| `lexical` + `@lexical/*` | 段落行内富文本编辑 | 自研 GPUI `SegmentEditor`（`RichTextDocument` + `StyledSpan` + `EntityInputHandler`） |
| HTML `<audio>` + WebAudio API | 录音回放、倍速、波形 | 自建 `cpal 0.18 + symphonia 0.6 + ringbuf 0.6 + WSOLA` 引擎 |
| `react-virtuoso` | 万级转录段落/历史项/媒体库虚拟滚动 | `gpui_kit::component::v_virtual_list`（变高项测量与缓存） |
| `recharts` | Dashboard 统计图表 | `gpui_kit::component::chart::{AreaChart, BarChart, LineChart, PieChart}` |
| `i18next` + `react-i18next` | 5 语言国际化 | `rust-i18n`（YAML 独立存储于 `desktop-gpui/locales/`，动态切换 locale） |
| `qrcode` + `jsqr` | Sync 配对二维码生成与扫描 | `qrcode` crate（生成像素矩阵绘制）+ `rqrr` crate（解析导入图片二维码） |
| `@dnd-kit/*` | 项目栏拖拽排序 | GPUI 原生 `on_drag` / `on_drop` + 文件拖入 `on_drop::<ExternalPaths>` |
| `lucide-react` + 自定义 SVG/PNG | 图标与品牌 Logo | `gpui_kit::assets::Assets`（Lucide 图标）+ `SonaAssets` 嵌入式 SVG/PNG |
| `zustand`（30+ stores） | 前端响应式状态树 | GPUI 细粒度 `Entity<T>` + `Global` 服务句柄 + `cx.observe` / `cx.subscribe` |

---

## 4. `platforms/desktop-gpui` 目录结构与全量模块清单

严格遵循 `gpui-kit` Coding Guides 的**按业务能力组织**原则：每个能力目录内聚自身的 `state`（Entity 模型）、`actions`（键盘命令）、主视图、子组件与专属弹窗，不建立全局 `views/` / `models/` / `modals/` 目录。

### 4.1 推荐源码目录树

```text
platforms/desktop-gpui/
├── Cargo.toml
├── REFACTORING_PLAN.md              # 本文档
├── assets/                          # 独立静态资源（与 Tauri 前端解耦）
│   ├── sona.svg
│   ├── icons/                       # 应用图标与 macOS 托盘 template/recording 图标
│   ├── clients/                     # MCP 客户端 Logo (5 SVG)
│   ├── models/                      # ASR/翻译模型 Logo (20+ PNG/SVG)
│   └── providers/                   # LLM/ASR 供应商 Logo (45+ SVG)
├── locales/                         # 独立 rust-i18n 翻译文件 (en/zh/zh-TW/ja/ko.yml)
└── src/
    ├── main.rs                      # 入口：windows_subsystem、vulkan_probe、启动 run()
    ├── lib.rs                       # 应用引导：Tokio 运行时、单实例、DesktopServices、GPUI App
    ├── assets/                      # SonaAssets 组合 AssetSource（Sona 资源 + gpui-kit 默认图标）
    ├── i18n/                        # rust-i18n 初始化、Locale 枚举、响应式切换事件
    ├── theme/                       # tokens.json 映射、SonaTheme 扩展令牌、Light/Dark/Auto 同步
    ├── runtime/                     # Tokio <-> GPUI 桥接、GpuiEventBus、Global 状态、核心 Store Entities
    ├── platform/                    # OS 抽象层：windows.rs / macos.rs / linux.rs + tray/hotkey/updater/window_state
    ├── components/                  # 跨能力复用领域组件（FloatingIsland、AudioPlayerBar、ExportModal 等）
    ├── app/                         # 主窗口壳：AppShell、TitleBar/Header、NotificationCenter、GlobalDialog、FirstRunGuide
    ├── workspace/                   # Create 创作模式：录音、批导入、URL 流导入、队列栏、转录选项
    ├── transcript/                  # 转录工作台：自研富文本 SegmentEditor、Toolbar、搜索、摘要、说话人复核、版本 Diff
    ├── projects/                    # Projects 模式：项目栏、工作区列表/检索、多选栏、项目设置、Dashboard 统计
    ├── tools/                       # Tools 模式：7 大工具面板（字幕/语音输入/API/自动化/MCP/CLI/媒体服务器）
    ├── settings/                    # Settings 弹窗（搜索 + 4 组 10 Tab）+ Diagnostics + Recovery + ReleaseNotes
    └── overlays/                    # 独立悬浮副窗：CaptionWindow + VoiceTypingOverlay
```

### 4.2 全量 UI 与状态模块映射总表

#### A. 应用壳、全局浮层与基础架构（`app/`、`runtime/`、`theme/`、`components/`）

| 能力模块 | Tauri 前端源模块 | GPUI 目标模块 | 关键 `gpui-kit` / 自研组件与状态要点 |
| --- | --- | --- | --- |
| 应用主壳与顶栏 | `App.tsx`, `TabNavigation.tsx`, `WindowControls.tsx`, `WindowResizeHandles.tsx`, `SyncHeaderPill.tsx`, `ProjectSelectorDropdown.tsx` | `app/shell.rs`, `app/header.rs`, `app/project_selector.rs`, `app/sync_pill.rs` | `Root` 托管全窗浮层；1:1 复刻顶栏三模式切换（`Create`/`Projects`/`Tools`）、Logo+项目下拉、同步状态胶囊、自定义标题栏拖拽区与 Win/Linux 窗口控制按钮（macOS 原生 Traffic Lights 定位）。 |
| 通知中心 | `NotificationCenter.tsx`, `NotificationPanel.tsx`, `NotificationCard.tsx`, `NotificationSection.tsx`, `NotificationClearMenu.tsx`, `hooks/notifications/*` | `app/notifications/` | `Popover` + 聚合 TaskLedger / ModelDownload / SpeakerDiarization / Onboarding / Update 五类通知适配器，支持一键跳转对应设置或恢复中心。 |
| 全局弹窗与错误框 | `GlobalDialog.tsx`, `ErrorDialog.tsx`, `ErrorBoundary.tsx`, `RenameModal.tsx`, `ExportModal.tsx`, `RetranscribeModal.tsx` | `app/dialogs.rs`, `components/export_modal.rs`, `components/rename_modal.rs`, `components/retranscribe_modal.rs` | 基于 `window.open_dialog` / `open_alert_dialog`（内置 FocusTrap 与 Esc 退出焦点还原）；保留 Sona 阴影层级与卡片视觉。 |
| 首次引导 | `FirstRunGuide.tsx`, `onboardingStore.ts`, `onboardingService.ts` | `app/onboarding.rs` | 多步骤向导 Modal（欢迎 -> 权限/环境 -> 模型下载 -> 完成），状态落库并支持从诊断面板重新唤起。 |
| 原生音频播放器 | `AudioPlayer.tsx`, `audio-player/{SeekSlider, TimeDisplay}.tsx`, `hooks/useAudio{Sync, Volume, Shortcuts}.ts` | `components/audio_player.rs` | 绑定 `desktop-runtime` 原生播放引擎；支持播放/暂停、拖动 Seek、倍速菜单（0.5x–2.0x 变速不变调）、音量滑块/静音与全局键盘快捷键（仅 `is_active` 工作台响应）。 |
| 共享视觉原语 | `components/ui/*`, `ColorPicker.tsx`, `ColorSwatchPicker.tsx`, `IconPicker.tsx`, `LanguageBadges.tsx`, `EmptyState.tsx`, `LoadingState.tsx`, `context-menu/*` | `components/*`, `theme/*` | 封装 `FloatingIsland` 面板容器、`SonaButton` 变体映射、`ColorSwatchPicker`、`SystemIconPicker`（支持 `system:*` 与 Emoji）、`DropdownMenu` / `ContextMenu`。 |

#### B. 状态 Store 映射（原 30+ Zustand Stores -> 细粒度 GPUI Entities）

禁止将所有状态塞进单一巨型 Entity（违反 `gpui-kit` 性能规则）。按领域边界拆分为独立 `Entity<T>`，经 `Global` 注册弱引用/句柄供跨视图订阅：

| 原 Zustand Stores | GPUI `Entity` 归属 | 通知粒度控制 |
| --- | --- | --- |
| `configStore`, `effectiveConfigStore` | `runtime/config_state.rs` (`Entity<ConfigState>`) | 区分全局配置、设备配置、项目生效配置；变更触发主题/代理/模型内存池同步。 |
| `transcriptCoordinator`, `transcriptSessionStore`, `transcriptRuntimeStore`, `transcriptPlaybackStore`, `transcriptSidecarStore`, `transcriptEditHistoryStore` | `transcript/state.rs`（拆为 `TranscriptSessionEntity`、`TranscriptPlaybackEntity`、`TranscriptSidecarEntity`、`EditHistoryEntity`） | **高频播放时间 `current_time_ms` 独立存放于 `TranscriptPlaybackEntity`**，仅触发进度条与当前命中段落/词高亮重绘，严禁触发整个编辑器全量重算。 |
| `batchQueueStore`, `retranscribeQueueStore`, `taskLedgerStore` | `workspace/queue_state.rs`, `runtime/task_ledger_state.rs` | 按任务 ID 精准更新单条进度，与 `VirtualList` 行级渲染配合。 |
| `projectStore`, `historyStore`, `searchStore` | `projects/state.rs` (`Entity<ProjectsWorkspaceState>`) | 维护项目列表、当前过滤范围（全部/Inbox/某项目/Trash）、SQLite 分页查询结果与多选集合。 |
| `syncStatusStore`, `modelDownloadStore`, `appUpdaterStore`, `recoveryStore`, `notificationPanelStore`, `onboardingStore`, `dialogStore`, `errorDialogStore` | `runtime/app_status_state.rs` 及对应能力模块内 State Entity | 各自独立 `cx.notify()`，避免下载进度每秒刷新导致设置或编辑区卡顿。 |
| `toolsStore`, `automationStore`, `mcpStore`, `cliStore`, `mediaServerHistoryStore`, `mediaServerSubtitleStore`, `voiceTypingHistoryStore`, `voiceTypingRuntimeStore` | 归属 `tools/` 与 `overlays/` 各自能力模块 | 仅在对应工具或浮窗存活/激活时订阅高频事件（如音量波形）。 |

#### C. `Create` 创作工作区（`workspace/`）

| 子模块 | Tauri 源模块 | GPUI 模块 | 核心能力与复刻要点 |
| --- | --- | --- | --- |
| 左侧创作面板 | `CreateWorkspacePanel.tsx` | `workspace/panel.rs` | 复刻可折叠手风琴（Live Record / Batch Import）与焦点联动（切换焦点自动绑定右侧 `TranscriptWorkbench` 会话）。 |
| 实时录音 | `LiveRecord.tsx`, `RecordingTimer.tsx`, `useAudioRecorder.ts`, `useAudioVisualizer.ts` | `workspace/live_record.rs` | 麦克风 + 系统音频（Loopback）双源录制、开始/暂停/继续/停止、实时电平波形动画（`canvas` 自定义绘制）、录音计时器与实时字幕联动。 |
| 批量与流导入 | `BatchImport.tsx`, `batch/UrlStreamImportModal.tsx` | `workspace/batch_import.rs`, `workspace/url_stream_modal.rs` | 文件选择对话框 + OS 文件拖放（`ExternalPaths`）、URL/音视频流导入弹窗、媒体格式检测提示。 |
| 批处理队列栏 | `FileQueueSidebar.tsx`, `QueueSummaryBar.tsx`, `QueueGroupedList.tsx`, `QueueGroup.tsx`, `QueueItem.tsx`, `QueueClearMenu.tsx` | `workspace/queue_list.rs` | 分组队列展示（进行中/等待/完成/失败）、单项进度与取消/重试/定位转录、批量清理菜单。 |
| 转录参数栏 | `TranscriptionOptions.tsx`, `ParameterSettingsPopover.tsx`, `TranslationLanguagePairSelector.tsx` | `workspace/options_bar.rs` | 底部悬浮选项栏（模型快切、源语言、实时翻译语言对、说话人分离、热词/上下文开关）与参数详情 `Popover`。 |

#### D. 转录工作台（`transcript/`）

| 子模块 | Tauri 源模块 | GPUI 模块 | 核心能力与复刻要点 |
| --- | --- | --- | --- |
| 工作台容器 | `TranscriptWorkbench.tsx` | `transcript/workbench.rs` | 顶部标题/图标/AI 重命名、状态徽章（录音草稿锁定、重转写中、云同步）、操作栏（导出、润色、翻译、摘要、说话人复核、版本历史、关闭），底部 `AudioPlayerBar`。 |
| 段落列表与逐词定位 | `TranscriptEditor.tsx`, `SegmentItem.tsx`, `SegmentTokens.tsx`, `SegmentTimestamp.tsx`, `TranscriptAnticipationIndicator.tsx`, `TranscriptScrollFollowBadge.tsx` | `transcript/list.rs`, `transcript/segment_row.rs` | `v_virtual_list` 虚拟滚动；只读态使用 `StyledText` 渲染行内富文本 + 搜索命中高亮 + 播放当前词高亮；点击时间戳/单词毫秒级 Seek；实时转录自动跟随滚动 + "回到底部"悬浮徽章；右键菜单。 |
| **自研行内富文本编辑器** | `SegmentEditor.tsx`, `EditorToolbar.tsx`, `lexicalSplitUtils.ts`, `SegmentEditorContextMenuPlugin.tsx` | `transcript/rich_editor/`（`document.rs`, `html_codec.rs`, `input_handler.rs`, `element.rs`, `toolbar.rs`） | **一步到位交付**（详见第 5.2 节）：纯文本 + 5 种行内格式 Span、HTML 双向无损编解码、`EntityInputHandler`（IME 组合输入、选区、剪贴板）、Toolbar 格式高亮同步、Enter 光标拆段、Backspace 段首合并（1.5s 二次确认防误合并）、Undo/Redo。 |
| 全文搜索替换 | `SearchUI.tsx`, `searchHighlight.tsx` | `transcript/search_bar.rs` | 快捷键 `Ctrl/Cmd+F` 呼出，支持大小写/全词匹配、逐条跳转、段落内高亮与替换。 |
| AI 润色与翻译 | `PolishButton.tsx`, `TranslateButton.tsx` | `transcript/ai_actions.rs` | 触发后端 `run_transcript_llm_job`，流式按已完成段落 ID 实时更新预览，支持取消与失败重试。 |
| AI 摘要侧栏 | `TranscriptSummaryPanel.tsx`, `SummaryMarkdownContent.tsx` | `transcript/summary_panel.rs` | 模板选择、流式生成、基于 `gpui-kit` `TextView::markdown` 渲染摘要、复制/重新生成/删除。 |
| 说话人复核面板 | `TranscriptSpeakerReviewPanel.tsx`, `EnrollSpeakerSampleModal.tsx`, `useSpeakerReview.ts` | `transcript/speaker_review.rs` | 复用 `sona-core` `speaker_review` / `speaker_correction`：筛选、分组预览、绑定声纹档案、重置匿名、一键提取片段注册新声纹。 |
| 版本历史与 Diff | `TranscriptVersionPanel.tsx`, `TranscriptDiffView.tsx`, `useVersionPanel.ts` | `transcript/version_panel.rs` | 列出快照、创建命名快照、基于 `sona-core` `build_transcript_diff` 与 `gpui-kit::component::diff::Diff`（或定制段级 Diff 视图）逐行对比并选择性恢复。 |

#### E. `Projects` 项目工作区与统计面板（`projects/`）

| 子模块 | Tauri 源模块 | GPUI 模块 | 核心能力与复刻要点 |
| --- | --- | --- | --- |
| 三栏工作区壳 | `ProjectsView.tsx`, `ProjectsRail.tsx`, `ProjectsHeader.tsx`, `ProjectsToolbar.tsx`, `ProjectsResults.tsx`, `ProjectsSelectionBar.tsx`, `history/HistoryItem.tsx` | `projects/view.rs`, `projects/rail.rs`, `projects/results.rs`, `projects/toolbar.rs` | 左侧项目导轨（全部/Inbox/自定义项目拖拽排序/Trash + 右键菜单）、中部搜索/筛选/排序/分页列表（`v_virtual_list`）+ 批量多选操作栏（移动项目、批导出、批重转写、移入回收站/彻底删除/恢复）、右侧复用 `TranscriptWorkbench`。 |
| 项目管理弹窗 | `ProjectCreateModal.tsx`, `ProjectSettingsModal.tsx`, `ProjectAssignmentModal.tsx`, `ProjectDeleteModal.tsx`, `ProjectsModals.tsx` | `projects/modals.rs` | 创建/编辑项目（图标/颜色选择器、覆盖式 ASR/翻译/LLM/导出自动 Pipeline 配置）、批量分配项目、安全删除确认（含记录迁移选项）。 |
| 统计看板 | `dashboard/DashboardModal.tsx`, `DashboardOverviewTab.tsx`, `DashboardLlmTab.tsx`, `DashboardSpeakersTab.tsx`, `DashboardCharts.tsx` | `projects/dashboard.rs` | 复刻 3 Tab 弹窗（概览 / LLM 用量归因 / 说话人统计）+ 按项目筛选；使用 `gpui-kit::component::chart` 渲染趋势图、柱状图与占比饼图。 |

#### F. `Tools` 工具工作台（`tools/`）

| 工具面板 | Tauri 源模块 | GPUI 模块 | 核心能力与复刻要点 |
| --- | --- | --- | --- |
| 工具导航壳 | `ToolsView.tsx`, `ToolsSidebar.tsx`, `ToolHeroHeader.tsx` | `tools/view.rs`, `tools/sidebar.rs` | 左侧 7 项工具菜单 + 右侧详情面板（保持切换时独立滚动位置与活跃状态标识）。 |
| 1. 实时字幕 | `ToolSubtitlesPanel.tsx`, `SettingsSubtitleTab.tsx`（字幕部分） | `tools/subtitles.rs` | 开关字幕悬浮窗、外观配置（字体/字号/描边/阴影/背景透明度/宽度/双语布局/窗口锁定穿透/置顶）与实时预览。 |
| 2. 语音输入 | `ToolVoiceTypingPanel.tsx`, `SettingsSubtitleTab.tsx`（语音输入部分） | `tools/voice_typing.rs` | 开关、触发模式（长按/切换）、全局快捷键录制、ASR 与润色预设配置、就绪度检测、最近语音输入历史记录列表与一键复制。 |
| 3. HTTP API 服务器 | `ToolApiServerPanel.tsx` | `tools/api_server.rs` | 启停本地 Axum API 服务、端口/鉴权配置、实时状态仪表盘与活跃作业查看。 |
| 4. 自动化规则 | `automation/{ToolAutomationPanel, AutomationRuleCard, AutomationRuleModal}.tsx` | `tools/automation.rs` | 监听目录规则增删改查、目标项目与 Pipeline 绑定、启用校验、手动触发扫描与已处理文件记录。 |
| 5. MCP Agents | `ToolMcpPanel.tsx` | `tools/mcp.rs` | 启停 MCP Agent Control 服务、活跃连接数与一键断开、客户端配置一键复制（Cursor/Devin/Antigravity 等 5 客户端 Logo）、工具目录浏览、实时活动日志。 |
| 6. Sona CLI | `ToolCliPanel.tsx` | `tools/cli.rs` | PATH 安装状态检测/开关/切换当前版本、Shell 自动补全（PowerShell/Bash/Zsh/Fish）检测与一键安装/卸载。 |
| 7. 媒体服务器字幕助手 | `ToolMediaServerSyncPanel.tsx`, `ToolEmbySyncPanel.tsx`, `emby/*`（11 文件）, `mediaServer/MediaServerManageModal.tsx` | `tools/media_server/` | **统一走 `sona-media-server`（Emby & Jellyfin 多服务器配置）**：服务器管理/登录弹窗、媒体库浏览、分季分组、多片段电影展开、分页/排序/过滤、SubtitleManager 插件指引弹窗、处理参数弹窗、批量提交音频拉取+转录+翻译+字幕回传。 |

#### G. `Settings` 设置中心与系统级面板（`settings/`）

完全保留 Tauri 现有 **4 分组 10 Tab + 全局设置搜索索引** 的模态窗口结构：

| 分组 / 面板 | Tauri 源模块 | GPUI 模块 | 核心内容 |
| --- | --- | --- | --- |
| 设置壳与搜索 | `Settings.tsx`, `SettingsLayout.tsx`, `SettingsTabButton.tsx`, `search/*` | `settings/modal.rs`, `settings/search.rs` | 左侧分组导航 + 顶部即时搜索框（命中高亮并跳转对应 Tab 与锚点节）+ 诊断返回栏。 |
| **General** | `SettingsGeneralTab.tsx`, `ThemePreview.tsx` | `settings/general.rs` | 界面语言（5 语种实时切换）、主题模式（Light/Dark/Auto + 主题预览卡）、字体选择、关闭最小化到托盘、开机自启、日志级别与打开日志目录、自动更新通道与检查。 |
| **Shortcuts** | `SettingsShortcutsTab.tsx`, `SettingsShortcutInput.tsx` | `settings/shortcuts.rs` | 应用内快捷键与全局快捷键录制控件（支持 Esc 取消录制与冲突检测）。 |
| **About** | `SettingsAboutTab.tsx`, `AboutDocumentModal.tsx` | `settings/about.rs` | 构建信息（版本号/Channel/Commit）、更新检查入口、GitHub 链接、内置开源协议文档弹窗（`TextView::markdown`）。 |
| **Microphone** | `SettingsMicrophoneTab.tsx` | `settings/microphone.rs` | 麦克风/系统音频设备列表刷新、选择、实时音量测试条与静音控制。 |
| **Models** | `SettingsModelsPane.tsx`, `SettingsModelsTab.tsx`, `ScenarioCardTabs.tsx`, `LocalModelManagementSection.tsx`, `ModelCard.tsx`, `CloudAsrProviderGrid.tsx`, `LocalModelMemoryModal.tsx`, `FfmpegInstallGuide.tsx` | `settings/models/` | 实时/批量场景切换、本地模型（Sherpa-ONNX / Qwen3-ASR llama.cpp / VAD / 标点 / ONNX NMT）下载/断点清理/删除、CUDA Addon 管理、云端 ASR 供应商网格与测试、显存/内存释放策略弹窗（含 Game Mode）、FFmpeg 安装引导。 |
| **Vocabulary** | `SettingsVocabularyTab.tsx`, `vocabulary/UnifiedDictionarySection.tsx`, `SettingsContextSection.tsx`, `SettingsContextRulesSection.tsx`, `SettingsSpeakerProfilesSection.tsx`, `SettingsSummaryTemplateSection.tsx`, `SettingsTranslationSection.tsx` | `settings/vocabulary/` | 统一词典（含 YAML 导入/导出）、上下文与规则、声纹库管理（样本导入/删除）、摘要模板自定义、翻译配置。 |
| **LLM Service** | `SettingsLLMServiceTab.tsx`, `llm/{FeatureCard, LocalModelCard, LocalProviderAccordionItem, ProviderAccordionItem, ModelMetadataEditor, ProviderDetailsModal}.tsx` | `settings/llm/` | 在线供应商折叠列表（45+ 供应商图标）、详情配置弹窗、自定义模型元数据编辑、本地 GGUF 导入与测试、按功能（润色/翻译/摘要/重命名）绑定模型卡。 |
| **Storage** | `SettingsStorageTab.tsx`, `SettingsLocationCard.tsx`, `StorageMigrationProgressModal.tsx`, `backup/*` | `settings/storage/` | 磁盘空间分布统计、数据目录/模型目录自定义与带进度条迁移/重置、备份导出与两阶段预检导入、保留音频按策略清理。 |
| **Sync** | `SettingsSyncTab.tsx`, `sync/*`（13 文件） | `settings/sync/` | 端到端加密云同步（WebDAV / S3 预设）、创建/发现/加入保险库、主密码与恢复密钥、设备管理、同步范围矩阵、QR 配对码生成与图片扫描、冲突解决中心、旧版远程备份导入、活动日志。 |
| **Network** | `SettingsNetworkTab.tsx` | `settings/network.rs` | 系统代理/自定义代理配置与连通性测试、下载镜像源优先级、计费网络提示。 |
| **独立系统弹窗** | `DiagnosticsModal.tsx` + `diagnostics/*`, `RecoveryCenterModal.tsx`, `ReleaseNotesModal.tsx` + `ReleaseNotesContent.tsx` | `settings/diagnostics.rs`, `settings/recovery.rs`, `settings/release_notes.rs` | 全面环境体检（一键跳转修复对应设置/工具）、异常中断任务恢复中心、Markdown 版本更新说明与 Nightly compare 链接。 |

#### H. 悬浮副窗（`overlays/`）

| 副窗 | Tauri 源模块 | GPUI 模块 | 核心能力 |
| --- | --- | --- | --- |
| 实时字幕浮窗 | `CaptionWindow.tsx`, `captionWindowService.ts` | `overlays/caption_window.rs` | 独立无边框透明置顶窗；支持鼠标穿透锁定（`lockWindow`）、悬浮工具栏（复制/解锁）、自动淡出、自定义字体/描边/阴影/背景色/双语排版、防越界拖拽定位。 |
| 语音输入浮窗 | `VoiceTypingOverlay.tsx`, `voiceTypingWindowService.ts` | `overlays/voice_typing_overlay.rs` | 独立无边框透明置顶**不抢焦点**窗；5 柱实时波形动画、实时识别与润色状态切换、内容动态测高+工作区底部防遮挡贴边、快捷复制/历史展开/取消。 |

---

## 5. 六大核心技术难点设计方案

### 5.1 Tokio 与 GPUI 异步模型桥接及事件总线

GPUI 使用自有的主线程 `ForegroundExecutor` 与后台 `BackgroundExecutor`，而 `sona-desktop-runtime` 内的 `reqwest`、`axum`、`rusqlite` 异步 runner、`tokio::sync` 与 `sona-sync` 运行在 Tokio 多线程运行时上。两者采用以下标准桥接模式：

1. **全局单 Tokio Runtime**：在 `desktop-gpui/src/lib.rs` 启动时创建 `Arc<tokio::runtime::Runtime>`（多线程），注册到 GPUI `Global`（`struct TokioRuntimeGlobal(tokio::runtime::Handle)`）。
2. **异步命令调用封装**：封装 `spawn_tokio<T, F>(cx, fut, on_done)` 辅助器：在 Tokio 池执行 I/O 与计算，通过 `oneshot` 通道将强类型 `Result<T, E>` 传回 `cx.spawn(...)`（GPUI 前台协程），在 `WeakEntity::update` 内安全更新状态并触发最小范围 `cx.notify()`。
3. **`GpuiEventBus` 实现 `EventEmitterPort`**：
   - `sona-desktop-runtime` 内所有后端事件（ASR 实时增量、录音音量电平、批处理进度、LLM 流式分片、模型下载进度、Sync 状态、TaskLedger、Agent 连接状态）统一走 `sona_core::ports::event::EventEmitterPort`（同时对热路径高频事件如音频电平/ASR 部分帧提供强类型 `tokio::sync::broadcast` 或 `async_channel`，避免无谓的 JSON 序列化）。
   - `GpuiEventBus` 持有 `async_channel::Sender<DesktopEvent>`；主窗口初始化时在 GPUI 前台启动单个常驻事件分发任务 `cx.spawn(async move |cx| { while let Ok(ev) = rx.recv().await { dispatch(ev, cx); } })`，按事件类型路由到对应的细粒度 `Entity`，同时保留 `sync:local-change` 联动语义。
4. **生命周期与取消安全**：每个模态/会话持有的异步 `gpui::Task<()>` 与 `tokio_util::sync::CancellationToken` 绑定到所属 Entity，Entity `Drop` 时自动取消在途请求，杜绝悬垂更新。

### 5.2 一步到位自研 GPUI 行内富文本段落编辑器

为实现与现有 Lexical 段落编辑器的完整对等并保持 SQLite 双向兼容，将编辑器拆为纯 Rust 核心层与 GPUI 交互层：

1. **纯 Rust 数据模型与 HTML 编解码（`transcript/rich_editor/document.rs` & `html_codec.rs`）**：
   - 表示形式：`plain_text: String` + 有序非重叠样式区间 `spans: Vec<StyledSpan>`，其中 `InlineFormatFlags` 使用 `bitflags`（工作区已有 `bitflags = "2.13"`）精确表达 `BOLD | ITALIC | UNDERLINE | STRIKETHROUGH | CODE`。
   - **HTML 无损兼容**：解析器识别 Lexical 导出的 `<p>` / `<strong>`/`<b>` / `<em>`/`<i>` / `<u>` / `<s>`/`<del>` / `<code>` / `<br>` 及 HTML 实体；序列化器输出规范化的同名标签子集，确保 Tauri 与 Android 客户端打开 GPUI 编辑过的历史记录样式完全一致。
   - **纯 Rust 单元测试覆盖**：覆盖 UTF-8 多字节 CJK 字符边界、相邻同样式 Span 自动合并、选区加粗/反选切换、任意字节偏移拆分为左右两段（自动切分跨越光标的 Span）、两段合并及 HTML 往返（round-trip）幂等性。
2. **GPUI 渲染与文本布局（`transcript/rich_editor/element.rs`）**：
   - 自定义 `Element` 包装 GPUI `window.text_system().shape_line(...)` / 自动换行布局（`WrappedLine`），将 `StyledSpan` + 选区背景 + IME 预编辑下划线（marked text）+ 搜索高亮 + 播放当前词高亮合并为 `Vec<TextRun>`。
   - 基于 `WrappedLine::closest_index_for_position` 与 `position_for_index` 精确实现鼠标点击定位光标、拖拽选区、双击选词、三击全选段落与光标闪烁动画。
3. **原生键盘与 CJK IME 输入（`transcript/rich_editor/input_handler.rs`）**：
   - 实现 GPUI `EntityInputHandler` trait（`text_for_range`、`selected_text_range`、`marked_text_range`、`replace_text_in_range`、`replace_and_mark_text_in_range`、`bounds_for_range`、`character_index_for_point`），确保 Windows MS-IME / 搜狗 / 微信输入法与 macOS 中文/日文/韩文输入法候选框精确定位在光标下方。
   - **Sona 专属编辑语义**：
     - `Cmd/Ctrl + B / I / U`、删除线、行内代码快捷键及 `EditorToolbar` 双向选区格式同步；
     - `Enter`（非 IME 组合态）在光标处调用核心拆段逻辑，自动按字符比例/词时间戳拆分 `start/end` 与 `tokens`；
     - `Backspace` 在段首时触发与 Tauri 一致的 1.5s 二次确认合并前一段（防止误按丢失段落边界）；
     - 焦点离开时若目标为 `EditorToolbar` / `AudioPlayerBar` / `SearchBar` 则保持编辑态，点击其他区域自动提交并触发防抖自动保存；
     - 双层撤销栈：段内编辑步进撤销 + 文档级结构操作（拆段/合并/润色/翻译/删除）统一纳入 `EditHistoryEntity`。

### 5.3 原生音频播放与变速不变调引擎（`desktop-runtime/src/playback/`）

彻底摆脱 HTML `<audio>` 和 Tauri `asset://` 协议，在 `sona-desktop-runtime` 中构建跨平台原生播放引擎：

```text
Audio File (WAV/MP3/M4A/FLAC/OGG/MKV)
   │
   ▼ [Decoder Thread: symphonia 0.6 + rubato 5.1 重采样至设备采样率]
   │   支持 SeekCommand -> format.seek(SeekMode::Accurate) 清空缓冲
   ▼ [SPSC Lock-Free RingBuffer (ringbuf 0.6)]
   │
   ▼ [Time-Stretch Stage: 纯 Rust WSOLA/OLA (playback_rate 0.5x ~ 2.0x, 变速不变调)]
   │
   ▼ [cpal 0.18 Output Stream Callback: 音量平滑增益 + 静音 + 实时原子播放时钟]
   │
   └──► 定时（~30Hz）推送 PlaybackTick { position_ms, duration_ms, is_playing, rms_level }
```

- **精准 Seek 与低延迟**：解码线程独占 `symphonia` 实例，收到 `Seek(target_ms)` 后立即更新原子 `generation`、清空 `ringbuf` 与 WSOLA 内部帧缓冲并精准跳转，端到端 Seek 延迟目标 < 30ms。
- **格式一致性**：直接复用根 `Cargo.toml` 已开启的 `symphonia` 全部解码特性（`mp3/aac/isomp4/flac/wav/vorbis/ogg/pcm/mkv/adpcm/alac`），并与 `sona-core::audio::decoder` 保持一致。
- **设备热切换与提示音**：监听播放错误/设备断开自动重建输出流；内置轻量单次提示音播放器，供 `VoiceTyping` 开始/结束/错误反馈使用（替代 `voiceTypingSounds.ts` WebAudio 振荡器）。

### 5.4 高保真 1:1 视觉复刻与 `gpui-kit` 主题令牌层

为了同时满足"**1:1 视觉还原**"与 `gpui-kit` Design Guides"**Tokens before values（视图层零硬编码色值）**"的要求：

1. **双层主题令牌设计（`src/theme/`）**：
   - 将现有 `tokens.json` 的全部语义令牌（`bgPrimary #faf9f7 / #191919`、`bgSecondary`、`bgElevated`、`bgHover`、`border`、`brand #5c4d43 / #c4b5a8`、`recording #e03e3e`、`chartPrimary..Quaternary`、按钮与悬浮岛阴影、圆角 `xs..xl`、字号 `2xs..3xl`）建模为强类型 `SonaThemeTokens`。
   - 启动和切换主题（`Light` / `Dark` / `Auto` 监听系统 Appearance 变化）时：
     1. 同步映射写入 `gpui-kit` 全局 `ThemeColor`（使所有原生 `gpui-kit` 组件如 `Input`、`Select`、`Dialog`、`Slider`、`DataTable`、`Chart` 自动呈现 Sona 配色）；
     2. 更新 `SonaTheme` `Global`（提供 `gpui-kit` 未涵盖的 Sona 专有语义令牌，如 `island_bg`、`island_shadow`、`recording_glow`、`chart_series[4]`）。
2. **原生窗口 Chrome 1:1 还原**：
   - **Windows**：无默认标题栏客户端区绘制（`TitlebarOptions` 集成顶部 Header），在 Win11 通过 `DwmSetWindowAttribute` 同步圆角、边框与深浅色沉浸式属性；右侧自绘高还原 Win11 最小化/最大化/关闭按钮并支持 Win11 Snap Layout（`WM_NCHITTEST` 返回 `HTMAXBUTTON`）。
   - **macOS**：透明融合标题栏（`appears_transparent: true`），调整原生红黄绿 Traffic Lights 偏移位置与现有顶部 Header 左边距精确对齐；原生应用菜单栏全量本地化（File/Edit/View/Window/Help + `Cmd+,` 设置 / `Cmd+Q` 走 `quitGuard`）。
   - **Linux（M7）**：无边框自定义标题栏 + 8 方向 `ResizeHandle` 拖拽缩放 + 右键窗口系统菜单。
3. **微交互与动画**：通过 GPUI `with_animation` 实现悬浮岛切换、录音波纹呼吸、通知卡片入场等轻量过渡，统一遵循 `reduced_motion` 与帧预算约束，避免无意义常驻高频重绘。

### 5.5 跨平台悬浮副窗（Caption & Voice Typing）

GPUI 支持单进程多窗口（`cx.open_window`），两类悬浮副窗共享同一份进程内内存状态（无需 Tauri 的跨 WebView 事件序列化与 `AuxWindowStateStore` 中转）：

| 能力需求 | Windows 实现（Win32 `HWND` via `raw-window-handle`） | macOS 实现（`NSWindow` / `NSPanel` via `objc2-app-kit`） | Linux 实现（M7） |
| --- | --- | --- | --- |
| 无边框透明背景 | `WindowBackgroundAppearance::Transparent` + 无系统标题栏 | `WindowBackgroundAppearance::Transparent` + `titlebar: None` | Wayland/X11 RGBA 透明表面 |
| 始终置顶 | `SetWindowPos(HWND_TOPMOST)` + `WindowKind::PopUp` / `Floating` | `NSWindowLevel::Floating` + `NSWindowCollectionBehaviorCanJoinAllSpaces \| FullScreenAuxiliary`（支持覆盖全屏应用） | X11 `_NET_WM_STATE_ABOVE`；Wayland 提示已知合成器限制 |
| 字幕鼠标穿透（`lockWindow`） | 动态切换 `WS_EX_LAYERED \| WS_EX_TRANSPARENT` | 动态切换 `setIgnoresMouseEvents(true/false)` | X11 `XShapeCombineRectangles` 空输入区；Wayland 空 `wl_region` |
| **语音输入无焦点抢占** | 设置 `WS_EX_NOACTIVATE \| WS_EX_TOOLWINDOW`，拦截 `WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE` | 配置 `NSWindowStyleMaskNonactivatingPanel` 样式或 `orderFrontRegardless` 不激活应用，确保 `enigo` 稳定向原焦点窗口注入文本 | X11 `override_redirect` / `_NET_WM_STATE_SKIP_TASKBAR`；Wayland 视桌面环境降级 |
| 动态高度与防越界贴边 | 渲染后测算内容高度并调用 `window.resize`，结合当前显示器工作区（`MONITORINFO.rcWork`）向上夹紧防被任务栏遮挡 | 结合 `NSScreen.visibleFrame` 动态贴边夹紧 | 结合输出工作区夹紧 |

### 5.6 独立 i18n、静态资源管线与周边生态

1. **独立 Rust i18n（`desktop-gpui/locales/` + `src/i18n/`）**：
   - 采用 `rust-i18n`（YAML 格式：`en.yml`、`zh.yml`、`zh-TW.yml`、`ja.yml`、`ko.yml`），在 M1 编写一次性转换脚本将现有 `platforms/desktop/frontend/src/locales/*.json`（含 `{{var}}` -> `%{var}` 插值语法）自动无损转换为 YAML 并校验 5 语种 key 完整性。
   - 在 `src/i18n/mod.rs` 封装 `LocaleState` `Entity`，切换语言时同步更新 `rust_i18n::set_locale`、通知全部根视图重绘，并刷新系统托盘与 macOS 原生菜单栏文案。
   - 后续 Tauri 下线时零外部路径残留。
2. **独立静态资源（`desktop-gpui/assets/` + `src/assets/`）**：
   - 复制 `sona.svg`、`icons/`、`clients/`、`models/`、`providers/` 到 `platforms/desktop-gpui/assets/`，使用 `rust-embed` 编译期嵌入二进制。
   - 实现 `SonaAssets` 组合 `AssetSource`：优先从 `SonaAssets` 查找自定义路径（`sona/...`），未命中则回退到 `gpui_kit::assets::Assets`（直接复用全部 Lucide 图标）。
3. **二维码配对与 Markdown / Chart**：
   - Sync 配对码生成用 `qrcode` 渲染为 GPUI `Canvas` / 内存 PNG；配对码导入扫描用 `rqrr` 解码图片（无需浏览器 Canvas/`jsqr`）。
   - 摘要/更新日志/开源协议直接用 `gpui_kit::component::text::TextView::markdown`；统计看板用 `gpui_kit::component::chart`。

---

## 6. 分阶段实施路线与里程碑（M0 – M8）

> **推进原则**：
> - M0 – M6 期间，**Windows 与 macOS 同步作为一等公民**，每个里程碑必须在 Windows 与 macOS 双端完成编译、自动化测试与实机验收后方可关闭。
> - 每个里程碑必须保持 `platforms/desktop`（Tauri）编译与现有 CI 测试全绿，支持双端并存对比。
> - Linux 平台原生适配集中于 M7 补齐，M8 完成三端打包与 Tauri 下线切换。

### M0：架构准备与共享后端基础设施（`sona-desktop-runtime` 抽离）

- **目标**：打通 Workspace 架构边界，把可复用的纯 Rust 桌面后端从 `platforms/desktop` 抽离为共享层，使 Tauri 与 GPUI 共用同一套后端。
- **核心任务**：
  1. 更新 `scripts/architecture-policy.mjs`、`scripts/crate-boundaries.test.js` 与 `docs/architecture.md`，正式注册 `sona-desktop-runtime`（role: `desktop-runtime`）与 `sona-media-server`（role: `outbound-adapter`）。
  2. 创建 `adapters/media_server/`，迁入 `integrations/media_server/*`（Emby/Jellyfin 统一客户端）。
  3. 创建 `platforms/desktop-runtime/`，分批迁入 `DesktopServices`、`integrations/{asr, audio, llm, models, translation, streaming}`、`platform/{models, repositories, storage, network, logging, cli, agent_control}`（将 `AppHandle` 抽象为 `EventEmitterPort` + `DesktopPaths` + `AgentHostHooks`）。
  4. `platforms/desktop/`（Tauri）改为依赖 `sona-desktop-runtime` 与 `sona-media-server`，命令层瘦身为薄转发壳。
  5. 验证 `sona-desktop-gpui` 成功构建并初始化完整的 `DesktopServices`（复用现有本地数据目录读写测试）。
- **退出门禁**：
  - `pnpm run test:scripts`（含 `crate-boundaries`、`host-capability-matrix`、`host-wiring-inventory`）全绿；
  - `cargo test --workspace` 全绿，Tauri 客户端回归测试零破坏；
  - Windows + macOS 均可无警告编译 `sona-desktop-gpui` 并加载现有 SQLite/Config/Credentials。

### M1：GPUI 应用壳、主题、i18n、资源与核心 OS 原生层

- **目标**：搭建高保真 Sona 桌面主壳与跨平台基础运行环境（Windows + macOS 双端一等公民）。
- **核心任务**：
  1. 实现 Tokio <-> GPUI 异步桥接与 `GpuiEventBus`（`EventEmitterPort` 实现）。
  2. 建立 `src/theme/`（完整映射 `tokens.json` Light/Dark/Auto 令牌至 `gpui-kit` Theme + `SonaTheme` 扩展）与 `FloatingIsland` 基础组件。
  3. 搭建 `locales/`（编写一次性 JSON->YAML 转换脚本迁移 5 语种）与 `assets/`（复制 70+ SVG/PNG 与托盘图标，构建 `SonaAssets`）。
  4. 实现 `src/app/` 主壳：顶部自定义标题栏与三模式导航（`Create`/`Projects`/`Tools`）、`ProjectSelectorDropdown`、`SyncHeaderPill`、`NotificationCenter` 骨架、全局弹窗/错误对话框框架。
  5. 实现 Windows + macOS 原生系统集成：
     - 窗口 Chrome（Win11 DWM 主题色+自绘控制键+Snap Layout；macOS Traffic Lights 精确偏移+本地化原生应用菜单栏）；
     - 窗口几何状态持久化（`WindowStateStore`）；
     - 系统托盘（`tray-icon` + `muda`，含动态状态/录音图标切换/菜单事件分发）；
     - 单实例锁与 `sona://` Deep Link 唤起；
     - 退出守卫（`QuitGuard`）与滚动文件日志初始化。
- **退出门禁**：
  - Windows 与 macOS 启动即呈现与 Tauri 视觉高度一致的顶栏/三模式主壳，Light/Dark/Auto 切换瞬间同步标题栏与内容区；
  - 5 语种切换同步刷新 UI、托盘与 macOS 菜单栏；
  - 通过首个 `#[gpui_kit::test]` 主壳导航/主题/弹窗集成测试与 macOS `gpui_kit::driver` 截图基线。

### M2：基础配置域、模型中心、存储与首次引导

- **目标**：打通全量配置读写、本地/云端模型管理与存储维护，使应用具备完整初始化和运行前置条件。
- **核心任务**：
  1. 实现 `ConfigState` Entity（加载/分层配置保存/生效配置派生/代理热同步）。
  2. 实现 `Settings` 模态框框架（左侧 4 分组 10 Tab 导航 + 顶部实时设置搜索索引）。
  3. 完成核心设置 Tab：`General`、`Microphone`（含设备列表与实时电平测试）、`Models`（本地模型下载/断点清理/删除、CUDA Addon、云端 ASR 供应商网格、显存策略弹窗、FFmpeg 引导）、`Vocabulary`（词典/YAML 导入导出/上下文规则/声纹库/摘要模板/翻译配置）、`LLM Service`（45+ 供应商折叠卡/详情弹窗/本地 GGUF 导入/功能绑定卡）、`Storage`（空间分布、目录迁移进度弹窗、备份导出与两阶段预检导入、音频清理）、`Shortcuts`、`About`（含开源协议弹窗）。
  4. 实现 `FirstRunGuide` 首次引导与 `RecoveryCenterModal` 恢复中心。
- **退出门禁**：
  - 在 Tauri 中修改的配置、下载的模型与创建的备份，在 GPUI 中 100% 正确识别；反向亦然；
  - Windows + macOS 完成模型下载、目录检查、备份导入导出与设置搜索的 UI 集成测试。

### M3：转录工作台、一步到位自研富文本编辑器与原生音频播放引擎

- **目标**：攻克重构中技术复杂度最高的两个核心自研模块，交付体验超越 WebView 的原生转录工作台。
- **核心任务**：
  1. 在 `sona-desktop-runtime` 实现 `cpal 0.18 + symphonia 0.6 + ringbuf + WSOLA` 原生音频播放引擎及单元测试；实现 GPUI `AudioPlayerBar`（播放/暂停、Seek、倍速不变调、音量、快捷键）。
  2. 一步到位实现自研行内富文本 `SegmentEditor`：
     - 纯 Rust `RichTextDocument` / `StyledSpan` / Lexical HTML 双向编解码器 + 完备单测；
     - GPUI `EntityInputHandler`（Windows/macOS CJK IME 完整验证）、选区渲染、鼠标/键盘导航；
     - `EditorToolbar`（5 种行内格式双向同步、Undo/Redo、拆段按钮）；
     - Enter 光标拆段、Backspace 段首 1.5s 二次确认合并、右键上下文菜单。
  3. 实现 `TranscriptWorkbench` 完整功能：
     - `v_virtual_list` 段落虚拟滚动 + 逐词时间戳点击 Seek + 播放当前词高亮 + 自动滚动跟随徽章；
     - `SearchUI` 全文搜索与高亮跳转；
     - 自动保存与快照里程碑下沉接入；
     - AI 润色/翻译流式预览补丁与取消/重试；
     - `TranscriptSummaryPanel`（`TextView::markdown`）、`TranscriptSpeakerReviewPanel`（含声纹样本注册弹窗）、`TranscriptVersionPanel`（含 Diff 对比与按行恢复）、`ExportModal`（全格式导出）与 `RenameModal`（含 AI 重命名）。
- **退出门禁**：
  - 富文本 HTML 双向无损测试 100% 通过（含 Tauri 生成的复杂格式化历史样本）；
  - Windows（MS-IME/第三方中文输入法）与 macOS（原生中文/日文输入法）实机验证 IME 候选框位置与组合输入无乱码、无吞字；
  - 1000+ 段落长转录文档流畅滚动（60fps+），音频 0.5x–2.0x 变速不变调与点击词 Seek 延迟 < 30ms；
  - 覆盖编辑器拆段/合并/撤销/搜索/摘要/版本恢复的 `#[gpui_kit::test]` 集成测试通过。

### M4：`Create` 创作工作区（实时录音 + 批处理队列 + 流式后处理）

- **目标**：跑通从音频输入（实时/文件/URL）到实时/批量转录与后处理落库的完整主业务闭环。
- **核心任务**：
  1. 将录音状态机、批处理队列协调器、流式润色/翻译调度器下沉至 `sona-desktop-runtime` / `sona-application`。
  2. 实现 `CreateWorkspacePanel`（手风琴折叠切换 + 焦点自动同步右侧工作台）。
  3. 实现 `LiveRecord`（麦克风/系统音频双源切换、暂停/继续/停止、实时电平波形绘制、录音计时器、草稿自动落库与排空收尾）。
  4. 实现 `BatchImport`（文件选择、OS 拖拽导入 `ExternalPaths`、`UrlStreamImportModal`）、`FileQueueSidebar`（分组列表/进度/重试/取消/清空）与 `TranscriptionOptions` + `ParameterSettingsPopover` + `TranslationLanguagePairSelector`。
  5. 联调 `NotificationCenter` 对活跃任务/下载/说话人分离通知的实时聚合展示。
- **退出门禁**：
  - Windows（WASAPI 麦克风 + Loopback 系统音频）与 macOS（CoreAudio 麦克风 + ScreenCaptureKit/系统音频）双端实机录音、实时增量出字、流式润色翻译与落库完整闭环；
  - 批量拖入多格式音视频（MP3/WAV/M4A/MKV）+ URL 流并发排队、取消与恢复验证通过。

### M5：`Projects` 项目工作区与 Statistics Dashboard

- **目标**：交付多项目管理、全文检索引擎交互、自动化项目 Pipeline 与可视化统计看板。
- **核心任务**：
  1. 实现 `ProjectsView` 三栏壳：`ProjectsRail`（全部/Inbox/项目拖拽排序/Trash + 右键菜单）、`ProjectsToolbar`（搜索/筛选/排序/视图切换）、`ProjectsResults`（虚拟列表 + SQLite `search_workspace_page` 分页与 UTF-16 高亮）、`ProjectsSelectionBar`（多选批处理）。
  2. 实现全部项目弹窗：`ProjectCreateModal`、`ProjectSettingsModal`（Pipeline 自动流程配置）、`ProjectAssignmentModal`、`ProjectDeleteModal`、`RetranscribeModal`。
  3. 实现 `DashboardModal` 三 Tab 统计看板（Overview / LLM 归因 / Speakers），通过 `gpui-kit::component::chart` 还原图表与项目维度筛选。
  4. 实现右侧嵌入 `TranscriptWorkbench` 与主模式 `Create` 之间的音频播放独占仲裁（非激活 Shell 自动暂停并释放快捷键）。
- **退出门禁**：
  - SQLite 万级历史检索与分页响应流畅，拖拽排序顺序落库与 Tauri 一致；
  - 回收站软删除/恢复/彻底清空、项目级自动 Pipeline 与批量重转写全链路验证通过。

### M6：`Tools` 工具工作台与双悬浮副窗（Caption + Voice Typing）

- **目标**：交付全部 7 个工具子面板与两类 OS 级悬浮副窗，达成主副窗全功能闭环。
- **核心任务**：
  1. 将 `captionSessionRuntime`、`voiceTyping/*` 状态机、`automation/*` 监听协调器下沉至 `sona-desktop-runtime`。
  2. 实现 `ToolsView` + 7 个子面板：
     - `Subtitles`（字幕样式配置与控制）；
     - `VoiceTyping`（快捷键录制、模式/润色配置、就绪度检查、输入历史）；
     - `ApiServer`（Axum HTTP 服务启停与状态面板）；
     - `Automation`（目录监听规则卡片、编辑弹窗、手动扫描）；
     - `MCP Agents`（`AgentControl` 启停、活跃连接管理、5 客户端配置模板、工具目录与实时日志）；
     - `Sona CLI`（PATH 与 Shell 补全管理）；
     - `Media Server Subtitle Assistant`（基于 `sona-media-server` 统一支持 Emby & Jellyfin：多服务器配置、媒体库/分季/多片段浏览、插件指南弹窗、处理参数弹窗、批量拉流转录翻译回传字幕）。
  3. 实现 `overlays/caption_window.rs`（透明/置顶/鼠标穿透锁定/自定义字体描边阴影/自动淡出）与 `overlays/voice_typing_overlay.rs`（无焦点抢占/5 柱实时波形/动态高度工作区贴边/快捷复制与历史）。
  4. 接入 `global-hotkey`（Hold-to-Talk 与 Toggle）+ 文本光标/选区/前台窗口查询 + `enigo` 自动文本注入 + 提示音反馈。
- **退出门禁**：
  - Windows + macOS 实机验证：全屏应用/编辑器上方字幕正常置顶与鼠标穿透；按住全局快捷键呼出语音输入浮窗**不抢夺第三方应用输入焦点**并成功注入润色文本；
  - Emby/Jellyfin 连接、浏览、转录并上传字幕端到端通过；MCP 外部客户端连接成功调用工具。

### M7：Sync 完整闭环、系统基础设施收尾与 Linux 平台补齐

- **目标**：补齐云同步/诊断/网络/自更新等剩余基础设施，并完成 Linux 平台全量适配。
- **核心任务**：
  1. 实现 `SettingsSyncTab` 全套交互（WebDAV/S3 预设向导、创建/发现/加入保险库、主密码与恢复密钥、范围矩阵、设备列表、`qrcode` + `rqrr` 二维码配对、冲突解决中心、旧备份导入、同步日志）。
  2. 实现 `SettingsNetworkTab`（代理配置与连通性测试、镜像源）、`DiagnosticsModal`（全场景体检与快捷修复跳转）、`ReleaseNotesModal`。
  3. 实现原生自动更新器（沿用 `updater.json` + `minisign-verify` 验签 + 进度/取消/退出静默安装 + Stable/Nightly 通道切换）与 `auto-launch` 开机自启。
  4. **Linux 平台补齐**：
     - 无边框自定义标题栏、8 方向 `ResizeHandle`、右键窗口系统菜单；
     - 系统托盘（StatusNotifierItem/AppIndicator）与 XDG autostart / `.desktop` Deep Link 注册；
     - X11/Wayland 悬浮副窗适配与 Wayland 合成器已知限制优雅降级提示；
     - Linux 音频捕获（PipeWire/PulseAudio）与播放验证。
- **退出门禁**：
  - 跨设备（GPUI <-> Tauri / Android）云同步加密读写、冲突解决与二维码配对通过；
  - Windows、macOS、Linux 三端全功能清单 100% 勾选通过。

### M8：全链路性能/视觉回归、打包发布与 Tauri 灰度下线

- **目标**：完成生产级构建、视觉回归验证、灰度发布与安全下线 Tauri 客户端。
- **核心任务**：
  1. **性能基准对比**（同机对比 Tauri vs GPUI）：冷启动首帧耗时、空闲常驻内存、加载 1000+ 段落内存与滚动帧率、音频 Seek 延迟、安装包体积。
  2. **视觉回归**：通过 `gpui_kit::driver`（`--features driver`）在 macOS & Linux 批量产出全界面 Light/Dark 截图（主壳、Create、Projects、Dashboard、Tools 7 面板、Settings 10 Tab、关键弹窗），与 Tauri 基准图逐屏比对修偏；Windows 人工全屏检查 DPI 缩放（100%/125%/150%/200%）与 Win11 DWM 视觉一致性。
  3. **CI 打包与签名流水线**（`.github/workflows/`）：
     - Windows：NSIS / MSI 安装包（打包 `sherpa-onnx`、`llama.cpp` 动态库与图标资源）+ 代码签名；
     - macOS：Universal / arm64 + x64 `.app` Bundle（配置 `Info.plist` 麦克风/辅助功能/屏幕录制权限与 `sona://` URL Scheme）+ `.dmg` + Apple Notarization；
     - Linux：`.AppImage` / `.deb` 打包；
     - 产出兼容 `updater.json`（含 Minisign 签名）并验证从旧版 Tauri 通过更新器或安装器平滑覆盖升级至 GPUI 版本（数据目录无缝继承）。
  4. **灰度切换与 Tauri 下线**：
     - 阶段 A（Nightly / Beta 并行）：发布 `sona-desktop-gpui` 预览包，收集三端 IME/悬浮窗/显卡驱动/DPI 反馈；
     - 阶段 B（Stable 切换）：切换默认桌面发行包为 `sona-desktop-gpui`，保留 1 个小版本回退能力；
     - 阶段 C（彻底清理）：移除 `platforms/desktop/`、`adapters/ts_bind/`、`scripts/frontend-architecture.test.js`、`scripts/desktop-tauri-wrapper.test.js` 及根 Node 前端构建脚本；重命名或统一 `sona-desktop-gpui` 为正式桌面宿主，更新 `HOST_CAPABILITY_MATRIX`、`docs/architecture.md` 与 `docs/agent-map.md`。

---

## 7. 全链路质量保障与测试策略

### 7.1 四层测试金字塔

| 层级 | 工具 / 命令 | 覆盖范围 |
| --- | --- | --- |
| **L1：纯 Rust 单元与基准测试** | `cargo test -p sona-core -p sona-application -p sona-desktop-runtime -p sona-media-server` | HTML<->Span 富文本模型、拆段/合并算法、WSOLA 变速不变调与解码 Seek、批处理/流水线/语音输入状态机、MediaServer 协议解析、WindowState 越界夹紧。 |
| **L2：GPUI Context 状态测试** | `#[gpui_kit::test]`（`TestAppContext`） | Entity 间订阅、Tokio 桥接异步结果回填、`GpuiEventBus` 路由、配置变更联动主题/代理、取消令牌防悬垂更新。 |
| **L3：无头 UI 集成测试** | `#[gpui_kit::test]`（`VisualTestContext`） | 生产视图渲染、按钮点击、快捷键分发、焦点流转、Dialog/Popover 的 Esc 关闭与焦点还原、富文本选区与格式切换、虚拟列表滚动与空/加载/错误态验证。 |
| **L4：实机驱动视觉回归与双端验收** | `GPUI_KIT_DRIVER=stdin cargo run -p sona-desktop-gpui --features driver` + Windows/macOS 实机清单 | Light/Dark 全页面截图视觉比对（macOS/Linux 自动截图；Windows 实机验证 DPI、DWM、MS-IME、悬浮窗穿透与 `enigo` 注入）。 |

### 7.2 PR 门禁与架构守卫命令

每个里程碑合并前必须全部通过：

```bash
# 1. Rust 静态检查、格式与工作区测试
cargo fmt --all -- --check
cargo clippy -p sona-desktop-runtime -p sona-media-server -p sona-desktop-gpui --all-targets -- -D warnings
cargo test -p sona-desktop-runtime -p sona-media-server -p sona-desktop-gpui

# 2. Tauri 兼容性与现有工作区回归（直至 M8 下线前）
cargo test -p sona
pnpm run test:ci

# 3. 架构边界、文档与导航守卫
pnpm run test:scripts
node --test scripts/agent-navigation.test.js
node scripts/markdown-rules.js platforms/desktop-gpui/REFACTORING_PLAN.md
```

---

## 8. 关键风险与缓解措施

| 风险项 | 影响级别 | 缓解措施 |
| --- | --- | --- |
| **自研富文本编辑器 CJK IME 跨平台差异** | 高 | 在 M3 初期即在 Windows（微软拼音/搜狗）与 macOS（原生拼音/日文）同步实机测试 `EntityInputHandler` 候选框坐标、组合提交与撤销边界，编写可复现的模拟 IME 事件单测。 |
| **macOS `NonactivatingPanel` 与 GPUI 窗口创建约束** | 高 | 在 M1/M6 前提前通过最小原型验证 `gpui` 窗口底层 `NSWindow` 转为非激活悬浮窗的可行性（通过 `objc2-app-kit` 配置 `NSWindow` 行为或上游/定制窗口选项），确保不抢占外部应用焦点。 |
| **虚拟列表变高富文本段落高度测算抖动** | 中高 | 段落行在只读态与编辑态分离测量缓存，使用领域 `SegmentId` 作为稳定 `ElementId`，编辑展开或窗口缩放时仅失效受影响段的高度缓存。 |
| **共享后端抽离导致 Tauri 回归** | 高 | M0 按模块小步抽离、每步跑通 `cargo test -p sona` + `pnpm run test:ci` + Tauri 实机烟测；严禁一次性大改所有命令签名。 |
| **WSOLA 变速不变调在高倍速下出现回声/破音** | 中 | 针对语音（16kHz–48kHz）调优窗长（~20–30ms）与搜索步长，0.5x–2.0x 覆盖人声测试样本；1.0x 时走零拷贝旁路避免任何画质/音质损耗。 |
| **Windows / macOS 原生依赖差异与编译时间** | 中 | 平台原生 API 严格收敛在 `desktop-gpui/src/platform/{windows,macos,linux}.rs` 下用 `#[cfg(target_os = "...")]` 隔离；保持特征门控（`llama-vulkan` / `llama-metal` / `driver`）清晰，利用增量编译与清晰模块边界控制本地构建耗时。 |
| **Linux Wayland 合成器限制（全局快捷键 / 强制置顶 / 坐标定位）** | 中 | 在 M7 明确区分 X11 与 Wayland 能力：优先接入 XDG Desktop Portal GlobalShortcuts；对 Wayland 下不允许客户端自定位或无焦点悬浮的桌面环境提供清晰引导与降级交互。 |
| **从 Tauri 安装包升级到 GPUI 安装包的平滑过渡** | 中 | M8 保持相同应用标识、安装路径与 AppLocalData 目录名称；验证 Minisign 公钥与 `updater.json` 兼容格式，保证 Tauri 老用户可直接自动检测到 GPUI 新版本并无感完成升级，且保留数据零丢失。 |

---

## 9. 执行进度与验证记录（`feat/gpui-frontend`）

| 里程碑 | 状态 | 提交记录 | 关键交付与验证结果 |
| --- | --- | --- | --- |
| **M0** 共享后端与架构守卫 | 已完成 | `d69491bf` | 注册 `sona-media-server`（`outbound-adapter`）与 `sona-desktop-runtime`（`desktop-runtime`）；抽离媒体服务器客户端与共享路径/SQLite/代理/日志/时间基础设施，Tauri 复用零回归。 |
| **M1** GPUI 应用壳、主题、i18n 与资产 | 已完成 | `d69491bf` | 独立 `assets/`（80+ SVG/PNG）与 5 语言 `locales/*.yml`；1:1 复刻 `tokens.json` Light/Dark/Auto 主题、`FloatingIsland`、三模式顶栏、Tokio 桥接与 `GpuiEventBus`。 |
| **M2** 设置中心（4 组 10 Tab） | 已完成 | `fbdf37eb` / `2b5b3dcb` | 实时中英设置检索、全部 10 个 Tab（General/Shortcuts/About/Microphone/Models/Vocabulary/LLM Service/Storage/Sync/Network）接入 SQLite 双向同步与设备/磁盘统计。 |
| **M3** 富文本编辑器与原生 WSOLA 播放器 | 已完成 | `fbdf37eb` | 自研 `SegmentEditor`（`InlineFormatFlags` + CJK IME `EntityInputHandler` + 无损 Lexical HTML 往返 + Enter 拆段 + 1.5s Backspace 防误合并）+ `symphonia`/`cpal`/`ringbuf` + 纯 Rust WSOLA 0.5x–2.0x 变速不变调播放引擎。 |
| **M4** `Create` 创作工作区 | 已完成 | `087f5470` | `LiveCaptureManager`（真实硬件采集 + 32 柱实时 RMS 波形 `canvas` + 16kHz PCM WAV 落盘）+ `BatchQueueManager`（OS 拖放 `ExternalPaths` + 原生文件选择器 + URL 流导入弹窗）+ `TranscriptionOptions` + `ExportModal`（SRT/VTT/TXT/MD/JSON）。 |
| **M5** `Projects` 工作区与 `Dashboard` | 已完成 | `ec6a8afe` | `ProjectsView`（SQLite `query_workspace` 分页检索、项目栏拖拽重排、多选批处理、CRUD/Pipeline 弹窗）+ 3 Tab `DashboardModal`（`gpui-kit` `AreaChart`/`PieChart`/`BarChart`）。 |
| **M6** `Tools` 工作台与悬浮副窗 | 已完成 | `f3e2155b` | 7 大工具面板全量可交互（含 SQLite 自动化规则 CRUD、5 款 MCP 客户端 SVG 与配置复制、统一 Emby/Jellyfin 管理）+ 独立透明置顶 `CaptionWindow` 与非激活 `VoiceTypingOverlay`。 |
| **M7** Sync、诊断、网络探针与 Linux 支持 | 已完成 | `2b5b3dcb` | 云同步 WebDAV/S3 保险库配置与配对载荷、实时代理连通性探针、`DiagnosticsModal`（5 项系统体检 + 一键跳转修复）、`ReleaseNotesModal`、跨平台 `SingleInstanceGuard` 与 Windows/macOS/Linux 后端识别。 |
| **M8** 驱动构建与全链路回归校验 | 已完成（开发分支） | 本次提交 | 验证 `sona-desktop-gpui --features driver` 可执行构建、全部 Rust 单元 + 无头 GPUI UI 集成测试、`clippy -D warnings`、Tauri 编译兼容性与 204 项架构守卫脚本全部通过；CI 打包与 Tauri 灰度下线按第 6 节阶段 A–C 推进。 |

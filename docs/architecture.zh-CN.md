# Sona 架构

[English](architecture.md) | [简体中文](architecture.zh-CN.md) | [项目 README](../README.zh-CN.md) | [参与贡献](../CONTRIBUTING.md)

<a id="architecture-roles"></a>
## 架构角色

Sona 使用七种稳定角色。角色是经过评审的依赖契约；工作区路径与该契约保持一致，因此目录树本身也是可靠的导航入口。

| 包 | 角色 |
| --- | --- |
| `sona-core` | core |
| `sona-application` | application |
| `sona-sync` | application |
| `sona-api-server` | inbound-adapter |
| `sona-ts-bind` | inbound-adapter |
| `sona-archive` | outbound-adapter |
| `sona-audio-capture` | outbound-adapter |
| `sona-export` | outbound-adapter |
| `sona-sherpa-onnx` | provider |
| `sona-vad` | provider |
| `sona-punct` | provider |
| `sona-llama-cpp` | provider |
| `sona-media-detector` | outbound-adapter |
| `sona-media-server` | outbound-adapter |
| `sona-model-downloads` | outbound-adapter |
| `sona-online-asr` | provider |
| `sona-translation-onnx` | provider |
| `sona-online-llm` | outbound-adapter |
| `sona-recovery-fs` | outbound-adapter |
| `sona-runtime-fs` | outbound-adapter |
| `sona-sqlite` | outbound-adapter |
| `sona-sync-webdav` | outbound-adapter |
| `sona-sync-s3` | outbound-adapter |
| `sona` | host |
| `sona-desktop-gpui` | host |
| `sona-desktop-runtime` | desktop-runtime |
| `sona-cli` | host |
| `sona-mcp` | host |
| `sona-uniffi-bind` | host |
| `sona-uniffi-bindgen` | tool |
| `sona-bin-shim` | tool |

Core 包含领域契约和由 Core 所有的端口。Application 通过这些契约协调用例。Inbound Adapter 转换调用方输入；Outbound Adapter 实现由 Core 所有的端口；Provider 在 Core 端口之后实现特定引擎的 ASR 后端。Host 为运行时组合应用程序，Tool 支持开发或代码生成。

<a id="dependency-direction"></a>
## 依赖方向

```text
Core <- Application <- Inbound Adapter <- Host
Core <- Outbound Adapter <------------- Host
             ^
             +-- Application may call outbound ports through Core-owned traits
```

依赖只能指向这个模型所示的角色。Core 不依赖其他工作区运行时角色。Application 依赖 Core；适配器依赖 Core 或 Application；Provider 依赖 Core；Host 可以组合 Core、Application、Inbound Adapter、Outbound Adapter 和 Provider。Tool 没有运行时角色依赖。

<a id="directory-vs-role"></a>
## 目录与角色

每个工作区包都位于其评审角色对应的根目录下。`[package.metadata.sona] role` 字段仍是机器可读契约，`scripts/crate-boundaries.test.js` 会拒绝路径与角色不一致的包。

| 路径 | 包 | 角色 | 说明 |
| --- | --- | --- | --- |
| `core/` | `sona-core` | core | 领域契约与由 Core 所有的端口 |
| `application/` | `sona-application` | application | 共享用例服务 |
| `application/sync/` | `sona-sync` | application | 提供商中立的 Sync 应用运行时 |
| `adapters/api_server/` | `sona-api-server` | inbound-adapter | |
| `adapters/ts_bind/` | `sona-ts-bind` | inbound-adapter | |
| `adapters/archive/` | `sona-archive` | outbound-adapter | |
| `adapters/export/` | `sona-export` | outbound-adapter | |
| `adapters/audio_capture/` | `sona-audio-capture` | outbound-adapter | 硬件音频采集、降混与 16kHz 重采样 |
| `providers/asr/local/sherpa_onnx/` | `sona-sherpa-onnx` | provider | |
| `providers/asr/local/vad/` | `sona-vad` | provider | Core `VadEnginePort` 之后的 Silero/TEN ONNX VAD |
| `providers/asr/local/punct/` | `sona-punct` | provider | Core `PunctuationEnginePort` 之后的文本标点 |
| `providers/asr/local/llama_cpp/` | `sona-llama-cpp` | provider | 通过 llama.cpp 执行 Qwen3-ASR 批量与流式推理 |
| `adapters/media_detector/` | `sona-media-detector` | outbound-adapter | |
| `adapters/media_server/` | `sona-media-server` | outbound-adapter | Emby / Jellyfin 统一媒体服务器客户端与注册表 |
| `adapters/model_downloads/` | `sona-model-downloads` | outbound-adapter | |
| `providers/asr/online/` | `sona-online-asr` | provider | |
| `providers/translation/onnx_nmt/` | `sona-translation-onnx` | provider | Core 翻译端口之后的轻量端侧 ONNX NMT 翻译引擎 |
| `adapters/online_llm/` | `sona-online-llm` | outbound-adapter | |
| `adapters/recovery_fs/` | `sona-recovery-fs` | outbound-adapter | |
| `adapters/runtime_fs/` | `sona-runtime-fs` | outbound-adapter | |
| `adapters/sqlite/` | `sona-sqlite` | outbound-adapter | 拥有 `SqliteApplicationContext` |
| `adapters/sync_webdav/` | `sona-sync-webdav` | outbound-adapter | |
| `adapters/sync_s3/` | `sona-sync-s3` | outbound-adapter | |
| `platforms/desktop/` | `sona` | host | 桌面 Tauri Host |
| `platforms/desktop-gpui/` | `sona-desktop-gpui` | host | 桌面 GPUI 重构 Host（与 `desktop` 并存对照） |
| `platforms/desktop-runtime/` | `sona-desktop-runtime` | desktop-runtime | UI 无关的共享桌面运行时（供 `sona` 与 `sona-desktop-gpui` 共用） |
| `platforms/cli/` | `sona-cli` | host | |
| `platforms/mcp/` | `sona-mcp` | host | Model Context Protocol (MCP) 服务端 Host |
| `platforms/uniffi/` | `sona-uniffi-bind` | host | 移动端 / UniFFI 组合根 |
| `tools/uniffi_bindgen/` | `sona-uniffi-bindgen` | tool | |
| `tools/bin_shim/` | `sona-bin-shim` | tool | |

角色根目录分别为 `core/`、`application/`、`adapters/`、`providers/`、`platforms/` 和 `tools/`。Inbound 与 Outbound Adapter 共用 `adapters/` 根目录，并通过 manifest 元数据区分；`providers/` 下的 Provider crate 在 Core 端口之后实现特定引擎的 ASR 后端。

<a id="composition-roots"></a>
## 组合根

- 桌面端：`platforms/desktop/src/app/setup.rs` 与 `platforms/desktop/src/platform/` 组合桌面运行时。
- 桌面端（GPUI 重构）：`platforms/desktop-gpui/src/lib.rs` 与 `platforms/desktop-gpui/src/main.rs` 承载并行的 GPUI 客户端。
- CLI：`platforms/cli/src/lib.rs` 与各个命令模块组合 CLI 命令。
- MCP：`platforms/mcp/src/main.rs` 组合 Model Context Protocol 服务端 Host。
- UniFFI/移动端：`platforms/uniffi/src/application_context.rs` 组合面向移动端的运行时，`platforms/uniffi/src/lib.rs` 发布对外导出面。

<a id="desktop-frontend-dependencies"></a>
### Desktop 前端依赖方向

Desktop 前端的导入方向是：view 与 hook 指向 feature service 和 store，再指向稳定的领域 DTO 与 `services/tauri` 平台网关。`src/types/`、`src/constants/` 不得导入 service、store、hook 或 component；feature service 可以编排 store，但不得导入 hook 或 component；store 不得导入 UI 模块。完整的生产模块依赖图必须保持无环。

所有静态或动态 `@tauri-apps/*` 导入必须位于 `src/services/tauri/platform/`，唯一例外是集中调用命令的 `src/services/tauri/invoke.ts` 可以导入 `@tauri-apps/api/core`。Tauri command contract 只能依赖生成 bindings、command name 和由 `src/types/` 拥有的 DTO，不得反向依赖业务 service。`scripts/frontend-architecture.test.js` 在 `test:scripts` 与 PR CI 中强制执行这些规则。

桌面前端将应用交互划分为三大核心工作区模式：
- `create`（新建）：整合实时麦克风/桌面音频录制与批量音视频/网络流导入，支持双层手风琴联动与焦点双向同步。
- `projects`（项目中心）：多项目工作区管理、Notion 风格自动化流水线、收件箱与回收站。
- `tools`（工具箱）：统一的工具箱工作台，集中承载实时字幕、语音输入法、HTTP API 服务、自动化、MCP 服务、Sona CLI 以及媒体服务器字幕助手（Emby & Jellyfin）子面板。

桌面原生集成模块位于 `platforms/desktop/src/integrations/`，封装外部协议与系统级驱动：
- `asr`：共享的流式与批量转录执行状态、取消守卫与滑动 VAD 切分调度。
- `audio`：桌面音频采集、缓冲与录音运行时集成。
- `emby` / `media_server`：纯 Rust 实现的闭环 Emby 与 Jellyfin 媒体服务器客户端，负责 SubtitleManager 插件检测、字幕增删与流式音频拉取。
- `llm`：桌面端 LLM 服务编排与流式任务执行。
- `models`：本地 ASR/VAD/标点/翻译模型生命周期与租约管理。
- `translation`：端侧 ONNX NMT 翻译池与流式翻译调度集成。

UniFFI 导出面只有两层：`lib.rs` 中的 `#[uniffi::export]` 自由函数直接委托到对应的 `*_bridge` 模块。原先 `facade.rs` 中的 `SonaCoreFacade` 类型只是把每个调用再转发一次、不附加任何行为，现已合并进 `lib.rs`。不要重新引入中间转发类型； `scripts/multisurface-contracts.test.js` 会强制这一约束，仅允许 `release_application_context` 直接调用组合根。

Desktop 与 UniFFI 共享 `sona-sqlite` 提供的 `SqliteApplicationContext`，但接线、生命周期与错误映射仍由各 Host 自行拥有。无状态 CLI 不依赖该组合类型。目前还没有单独的共享 application-composition crate。

**每个应用数据目录只有一个 context。** UniFFI registry 按规范化路径缓存 context，其容量是**软**上限：仍被调用方持有的条目永不驱逐，因为重新打开该路径会为同一个目录创建第二套连接池、第二次迁移和第二个服务图。在调用方释放之前，缓存允许超出容量。

**两个入口，一份实现。** UniFFI bridge 接收 `ContextSource` 而非目录字符串，因此 registry 查表发生在**单一边界**上，而不是散落在领域代码里。一个 source 要么是路径（走 registry，即遗留自由函数传入的形式），要么是已持有的 context （解析为自身，完全不碰 registry）。

`SonaContext` 就是建立在此之上的显式组合根：构造时解析一次并持有结果，把目录相关的操作以方法形式暴露。持有它同时会**钉住** registry 条目，因此只要句柄存活，它的 context 就始终是该目录的唯一 context。

它的操作是**生成的**。新增或修改目录相关导出后，请运行：

```text
pnpm run generate:sona-context
```

当签入文件与生成器输出不一致时 `scripts/sona-context-generated.test.js` 会失败； `scripts/multisurface-contracts.test.js` 断言句柄覆盖了每一个目录相关操作—— 故意不提供的操作必须在 `LIFECYCLE_ONLY` 里写明理由。

自由函数保留：本次改动是**增量的**，导出 ABI 保留了全部既有入口。

### 当前的 Application 归属

用例服务（History、Project、Automation、Backup、Recovery、Config、Dashboard、Diagnostics、Export、StorageUsage、TaskLedger、LLM runtime 和 LLM tasks）位于 `sona-application`（`application/`）。每个服务只持有自身需要的端口依赖，并委托给 Core 所有的端口 trait。领域类型、端口 trait 定义和错误类型保留在 `sona-core`。

另一个独立的 Application 角色包是 `sona-sync`（路径 `application/sync/`），因为 Sync 需要与具体网络/数据库适配器解耦的、提供商中立的 vault 与生命周期。除非存在明确的隔离边界，否则不要为每个领域再造 Application crate；新的用例服务应集中到 `sona-application`。

实时转录由 `sona-application` 的 `LiveTranscriptionCoordinator` 统一协调。Core 只拥有 ASR 契约、带类型的音频帧游标、推理规范等值比较，以及每个消费者独立的输出策略；不拥有采集设备或 UI 生命周期。`StreamingAsrFactoryPort` 由 Desktop 组合根实现，负责选择 local/online adapter 并复用模型或连接资源。Desktop 仍拥有 CPAL 采集 lease、录音 writer、Tauri 命令和事件投递。CLI 与 UniFFI/Android 使用同一个 Core 音频帧端口，但保留独立 session，未来接入协调器时不需要再造一套 streaming API。对于相同 source epoch、输入变换和推理规范，每个 source frame 只向唯一 pipeline feed 一次；消费者仍有独立邮箱和后处理。

### Core 模块导航

- `core/src/domain/` 存放跨 LLM/自动化使用的**产品身份枚举**（例如 `LlmProvider`、`PolishMode` 润色模式、摘要模板）。它不是全部领域逻辑的入口；History、Project、Transcription 等各自在 `core/src/` 下的独立模块中。
- `core/src/history/` 拥有历史记录、校验与编辑规则，以及 `HistoryStore` trait（`history/store.rs`，对外仍通过 `sona_core::history_store` 重导出）；查询/变更用例服务位于 `application/src/history/`。

<a id="port-placement"></a>
## 端口放置规则

端口全部由 Core 拥有，但不集中在一个目录。存在两种放置方式，这个区分是已评审的契约，不是风格偏好。

| 类别 | 位置 | 判定 |
| --- | --- | --- |
| 能力端口 | `core/src/ports/<capability>.rs` | 领域无关；可能被多个领域使用 |
| 领域自有端口 | `core/src/<domain>/` | 只有该领域的用例会调用 |

**能力端口**以基础设施能力命名，绝不以领域聚合命名：`FileSystemPort`、`PathPort`、`ClockPort`、`EventEmitterPort`、`BatchTranscriberPort`、`LlmCompletionPort`、`GpuAvailabilityPort`。只有当"把它移进某一个领域"是错的时候，这个 trait 才属于这里。

**领域自有端口**是归属单一领域的 store、repository 与协作者：`HistoryStore`、`ProjectRepository`、`AutomationStore`、`BackupStateRepository`、`RecoverySnapshotStore`、`SyncObjectStore`。它们放在各自领域模块下，使领域保持自描述。

由此得出两条规则，均由 `scripts/core-port-placement.test.js` 强制执行：

1. `core/src/ports/` 中不得声明任何 `*Store` 或 `*Repository` trait。持久化形态的 trait 按定义就归属某个领域。
2. `core/src/ports/` 中的 trait 不得以领域聚合命名（History、Project、Sync、Export、Automation、Backup、Recovery、TaskLedger、Dashboard、StorageUsage、AppConfig）。

新增领域端口应使用 `core/src/<domain>/ports.rs`——`backup`、`dashboard`、`export`、`project`、`storage_usage`、`sync` 已采用该形式。`automation`、`config`、`history`、`recovery`、`task_ledger` 中现有的 `repository.rs` / `store.rs` 放置满足上述两条规则，统一文件命名是独立迁移切片。

<a id="host-capability-matrix"></a>
## Host 能力矩阵

下表依据当前工作区依赖与产品范围整理。勾选表示该 Host 今天已接线。“out of scope” 表示有意的产品边界，而不是偶然漏依赖。

| 能力 | Desktop (`sona`) | CLI (`sona-cli`) | UniFFI (`sona-uniffi-bind`) |
| --- | --- | --- | --- |
| SQLite / History / Project | yes | out of scope | yes |
| Local ASR (sherpa-onnx) | yes | yes | yes |
| Local ASR (llama.cpp) | yes | yes | no |
| Online ASR | yes | yes | yes |
| Online LLM | yes | out of scope | yes |
| Model downloads | yes | yes | yes |
| Media detector | yes | yes | no |
| API server | yes | yes | no |
| Sync（application + WebDAV / S3） | yes | out of scope | yes |
| TypeScript/Tauri 契约绑定 | yes | no | no |
| Archive / recovery | yes | out of scope | yes |
| Export / runtime-fs | yes | yes | yes |

Desktop 与 CLI 的模型下载器会将 `ggml-org/Qwen3-ASR-0.6B-GGUF` 与
`ggml-org/Qwen3-ASR-1.7B-GGUF` 的 Q8_0 预设作为经过校验的多文件模型包安装。
主 GGUF 与匹配的 mmproj 会先下载到暂存目录，再整体发布，因此文件不完整时不会被标记为已安装。
UniFFI 与 Android 仍只暴露 sherpa-onnx 本地 ASR 模型。

CLI 定位为无状态转写 Host：应用持久化、History/Project、Online LLM、archive/recovery 与 Sync 均属于有意的产品边界。Online ASR 凭据只从环境变量读取，CLI 不会持久化。UniFFI 缺少 media detector 属于当前 Host 接线限制，不是 Core 端口缺失。

<a id="error-boundaries"></a>
## 错误边界

领域错误和应用错误在 Core、Application 与适配器代码中保持类型化。Tauri、UniFFI、CLI 和 HTTP 路由处理函数在最后为调用方执行兼容性映射。它们是唯一公开的字符串转换边界：内部层不得把类型化失败替换为公开字符串。

<a id="compatibility-policy"></a>
## 兼容性策略

公开调用方契约可能需要字符串、状态码与字符串元组或特定语言的错误值。将这类转换保留在最终的 Tauri、UniFFI、CLI 或 HTTP 边界，才能保持既有契约。新的领域和应用 API 必须公开类型化错误；适配器和 Host 不得把兼容性字符串移入内部。外部契约需要变更时，应增加明确的边界映射与聚焦的契约测试，而不是削弱内部类型化 API。

### 存储基线

Desktop 与 UniFFI 的最低支持版本为 v0.8.0。新数据库直接创建为 SQLite schema 11（`CURRENT_SCHEMA_VERSION = 11`），
最小支持运行时迁移基线为 schema 8（`MIN_SUPPORTED_SCHEMA_VERSION = 8`）；低于该 schema（`< 8`）的数据库
以及 v0.8.0 之前的 JSON 存储布局不再在运行时升级，而是触发备份与重置流程。配置迁移只负责归一化
当前 SQLite 载荷，并处理 v0.8.0 之后的字段升级。

<a id="reviewed-exceptions"></a>
## 已评审例外

当前没有已登记的 outbound-adapter 互依例外。每个 outbound adapter 只应依赖 Core（以及已评审的 Application，如 `sona-sync-webdav -> sona-sync` 与 `sona-sync-s3 -> sona-sync`）。

<a id="native-window-chrome"></a>
## 原生窗口边框跟随应用主题

桌面宿主保留操作系统窗口边框，而不自行绘制。改为给边框重新着色，使其看起来属于应用本身：

- `platforms/desktop/src/platform/system/windows_chrome.rs` 负责颜色策略。它把已解析主题映射到
  `frontend/src/styles/base.css` 中的 `--color-bg-secondary`、`--color-text-primary` 和
  `--color-bg-tertiary`，并通过 `DwmSetWindowAttribute`（`DWMWA_CAPTION_COLOR`、`DWMWA_TEXT_COLOR`、
  `DWMWA_BORDER_COLOR`、`DWMWA_WINDOW_CORNER_PREFERENCE`）应用。
- 以应用主题为准：标题栏**不**跟随 Windows 系统主题，因此在应用内切换浅色/深色时边框同步变化。
- `ResolvedTheme` 只接受 `light` 与 `dark`。`auto` 在跨越 IPC 边界之前已由前端根据
  `prefers-color-scheme` 解析完毕，宿主无需猜测 webview 当前显示的内容。
- `useThemeEffect` 在每次主题变化时把已解析主题推送给 `set_window_theme`，包括由操作系统驱动的
  `auto` 切换。该调用是 fire-and-forget 的：失败只会让边框停留在上一个颜色，绝不能影响主题应用本身。
- `create_main_window` 在首帧绘制前先应用浅色主题，避免启动时闪出错色；随后前端会按已保存的偏好纠正。
- `DWMWA_CAPTION_COLOR` 需要 Windows 11（build 22000）。所有属性写入都是尽力而为并记录 debug 日志；
  Windows 10 保留默认边框，只损失颜色一致性，不损失窗口行为。

macOS 与 Linux 在此为 no-op：它们的边框由平台层负责主题，而 `caption` / `voice-typing` 辅助浮层
本就有意无边框（`decorations: false`），因此不经过此路径。

<a id="compatibility-debt"></a>
## 兼容债务清单

下列项是显式保留的公开兼容叶节点。只有在有意版本化对应公开契约时才移除；它们与已删除的
v0.8.0 之前存储迁移无关。

### Project 与遗留备份清理

- **规范模型：** Project（`ProjectService` / Project 流水线与索引化 `project_id`）。
- **遗留 Tag 领域移除：** Tag 仓储服务、SQLite 别名和 Desktop 的 `active_tag` 转发方法已移除。历史备份归档仍保留 `tags/` 条目和旧记录结构，以便继续恢复。
- **SQLite 基线：** 最小支持架构版本已提升为 11（`MIN_SUPPORTED_SCHEMA_VERSION = 11`）；新数据库直接创建为 schema 12（`CURRENT_SCHEMA_VERSION = 12`）。遗留架构（< 11）已废弃，并触发备份与重置流程。
- **Host 接口：** Desktop Tauri 命令直接操作 Project（`project_*`、`history_update_project_assignments`、`history_reassign_project`）。

### 本地 ASR wire tag 别名

- **规范 tag：** `local`（`AsrEngineConfig::Local`、`AsrEngine::Local`）。
- **反序列化别名：** `local-sherpa` 保证旧版本写入的配置与 API 载荷仍可解析。所有写路径输出 `local`；持久化的选择会在下次配置保存时自愈为新 tag。
- **派生 provider id：** 本地请求解析为 `local_sherpa_onnx` 或 `local_llama_cpp`，取代旧的 `local_sherpa`。
- **移除策略：** 在专门的迁移切片中移除 serde 别名，前提是遥测/issue 表明野外已无 `local-sherpa` 持久化选择；在此之前契约测试必须同时覆盖两种 tag。

### UniFFI 类型化契约清单

每个 `*_json` UniFFI 导出都在 `scripts/multisurface-contracts.test.js` 的 `UNIFFI_JSON_ONLY_EXPORTS` 中分类。新增没有 `*_v1` 兄弟函数的 `*_json` 导出会让该测试失败，直到它被分类为止。

- **`dynamic-leaf`**（动态叶子）——永久允许。载荷是任意用户配置、提供商扩展文档，或遗留 Project 兼容面，其 schema 不由本绑定拥有。
- **`pending-migration`**（待迁移）——已评审债务。该导出把完整的快照、记录、请求或结果作为 JSON 字符串传输，必须补上类型化的 `_v1` 兄弟函数。目前所有已评审的 `pending-migration` 导出（包括 `complete_llm_v1`）均已迁移完成，不再保留待迁移项。

已类型化的域保留两套接口：`_json` 作为兼容委托保留，`_v1` 承载类型化契约。所有域均已迁移：History、Task Ledger、Recovery、Automation、Storage Usage、Export、Backup、Dashboard、Diagnostics、Sync、LLM。

部分 `*_json` 导出是设计使然而非债务。除了任意配置与遗留 Project 接口外， **解析入口**（`llm_config_from_json`、`polish_segments_request_from_json` 及另两个兄弟函数）的存在意义正是把应用存储的 JSON 转成类型化记录——类型化形式是它们的**输出**，因此把入参改成类型化会让它们变成恒等函数。

### 凭据绝不以可打印字段跨界

UniFFI 把 `Record` 生成为 Kotlin `data class`，其自动派生的 `toString()` 会打印每一个字段。因此以普通 `String` 承载的凭据会泄漏进任何格式化该记录的日志。凭据改为以对象句柄跨界——`FfiSecret`、`FfiOnlineAsrApiKey`——它们的 Kotlin `toString()` 是身份标识，Rust 侧 `Debug` 则把值替换为 `<redacted>`。读取值的 `expose()` 刻意不加 `#[uniffi::export]`，所以密钥不会变成生成句柄上的可读属性。

`scripts/multisurface-contracts.test.js` 强制这一约束：`uniffi::Record` 中任何名字看起来像凭据的字段都必须是不透明句柄。

### 多端客户端更新策略

各客户端根据其运行环境与安全边界分别管理更新机制：

- **桌面端（Tauri）：** 使用 `tauri-plugin-updater` 配合 Minisign 公钥签名对 `updater.json` 进行校验。支持稳定版（Stable）与每日构建（Nightly）通道切换，并在手动下载 fallback 时跳转对应通道的发布页面。
- **CLI（`sona-cli update`）：** 仅负责检查并下载校验过的 Sona Desktop 安装包（`.exe`、`.AppImage`、`.tar.gz`）。CLI 自身的在线自更新有意保持 out of scope，因为 CI 发布流水线在 `updater.json` 中仅打包桌面端安装包；CLI 工具自身通过 `cargo install --path platforms/cli` 或系统包管理器进行升级。
- **Android：** 纯 Kotlin 实现（`AndroidAppUpdateAdapter.kt`），基于整数 `versionCode` 检查 `android-update.json` 并通过系统浏览器 Intent 引导用户下载。Android 更新机制不经过 UniFFI 桥接，保持零权限与应用商店合规性。

### 其他已评审债务

- 已消除的 outbound 互依：`model-downloads` 与 `recovery-fs` 不再依赖 `runtime-fs`；完整性规则在 Core，I/O 由各适配器本地完成。
- Sync 遗留 secret-store 注册与原始 WebDAV 线格式，作为面向旧调用方的 Host 委托。
- `sona-sqlite` 在生产依赖中使用 `tempfile`，因为 `Database` 拥有只读快照 `TempDir` 生命周期；这不是误放的 dev-only 依赖。
- CLI 的持久化、History/Project、Online LLM、archive/recovery 与 Sync 均有意保持 out of scope。

<a id="verification"></a>
## 验证

修改包角色登记表或其依赖规则后，运行完整的 crate 边界脚本测试：

```text
node --test scripts/crate-boundaries.test.js
```

修改 Host 依赖或上方能力矩阵行后，运行 Host 能力矩阵契约：

```text
node --test scripts/host-capability-matrix.test.js
```

修改 Host 组合根或矩阵能力的生产接线后，运行 Host 接线清单契约：

```text
node --test scripts/host-wiring-inventory.test.js
```

在 Core 中新增或移动端口 trait 后，运行端口放置契约：

```text
node --test scripts/core-port-placement.test.js
```

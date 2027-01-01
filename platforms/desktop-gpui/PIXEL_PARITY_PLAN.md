# Sona Desktop GPUI 像素级 1:1 视觉对齐方案（Pixel Parity Plan）

> 本文档通过 `/grill-me` 逐项敲定，面向 `platforms/desktop-gpui` 对标 `platforms/desktop/frontend`（Tauri + React）的**可量化、自动化、闭环像素级视觉对齐**。
> 与 `REFACTORING_PLAN.md`（架构与功能迁移计划）互补：前者管功能与边界，本文档专攻视觉与交互还原的硬核工程闭环。

---

## 1. 为什么上一轮视觉对齐“还差得远”

通过回看上一轮实拍截图与 Tauri 前端样式表，根本差距来自 4 个结构性短板：

1. **缺少同框、同尺寸、同数据的 Tauri 渲染真值**：此前靠人眼读 CSS + 单边看 GPUI 截图，无法暴露精细的坐标偏移（例如顶栏模式切换器未绝对居中、Tools 侧栏徽标裁切重叠、字号/行高/留白偏差）。
2. **缺少自动几何与像素 Diff 闭环**：`PrintWindow` 抓的是含 DWM 窗口边框的 `GetWindowRect`，未严格裁剪至相同 `1280×800 @ 100% DPI` 客户区，也没有像素热力 Diff 与 DOM 盒模型误差报告。
3. **Token 未打通单一真源（SSOT）**：`platforms/desktop/frontend/src/styles/tokens.json` 已定义完整的色彩、圆角、间距、字号、按钮渐变/阴影、`--apple-control-*` 与 `--modal-*` 多层阴影，但 GPUI 仍是手抄子集，丢失了阴影层级与高光质感。
4. **`gpui-kit` 默认组件皮肤覆盖了 Sona 视觉语言**：直接使用 `gpui-kit` 默认 `Dialog`（在 Settings 外层套出大白边和额外顶栏）、`Input`（粗黑 focus ring）、`Button`/`Switch`/`Select`（圆角/高度/边框/阴影与 Tauri 不一致），导致整体“组件库感”重于 Sona 原生苹果风格质感。

---

## 2. 已锁定的 5 项核心架构决策

| # | 决策分支 | 锁定结论 |
| --- | --- | --- |
| D1 | **基准真值来源（Ground Truth）** | **混合方案**：Playwright 跑 Vite 前端（注入确定性 Tauri IPC Mock）批量输出基准 PNG + DOM 精确几何/计算样式 JSON（`getBoundingClientRect` + `getComputedStyle`）；关键主屏与浮窗再对照真实 `target/debug/sona.exe`（WebView2 + 同一份隔离 SQLite）复核窗口边框与系统字体渲染。 |
| D2 | **Token 真源与组件皮肤边界** | **Token 自动代码生成 + Sona 专属轻组件层**：扩展 `build-tokens.mjs`（或同源生成器）从 `tokens.json` 自动生成 Rust `generated_tokens.rs`；基于 `gpui-kit` 底层交互能力（焦点/IME/覆盖层/虚拟列表/图表）封装薄的 Sona 视觉原语（`SonaModal`、`SonaButton`、`SonaSegmented`、`SonaInput`、`SonaSelect`、`SonaSwitch`、`SonaContextMenu`、`SonaPopover`、`SonaTooltip`），1:1 还原 Tauri 的多层阴影、高光边、渐变、圆角与留白。 |
| D3 | **度量指标与验收门禁** | **严格几何 + 抗锯齿宽容像素 Diff**：统一 `1280×800`（浮窗按各自原生尺寸）@ `100% DPI` 严格客户区裁剪；控件坐标与宽高对照 DOM spec 误差 **≤ 1–2 px**；`pixelmatch`（`includeAA: false, threshold: 0.1`）非抗锯齿像素差异 **< 2%**；每个场景必审「Tauri 基准 \| GPUI 实拍 \| 像素热力 Diff」三联对照图。 |
| D4 | **覆盖矩阵与 Fixture 策略** | **极致全覆盖（48 场景）**：同一份确定性 Fixture 数据同时注入 Playwright Mock 与 GPUI Driver 场景模式，覆盖空态/填充态/加载态/错误态、右键菜单、全部 Popover/Modal、独立浮窗（`CaptionWindow`、`VoiceTypingOverlay`）、Light + Dark 双主题及 `en / zh / zh-TW / ja / ko` 5 语言。 |
| D5 | **推进与交付节奏** | **分 7 个波次（Wave 0–Wave 6）递进闭环**：先写定本文档 → Wave 0 搭完自动化对比工具链、Token 代码生成与 Sona 轻组件 → Wave 1–6 按模块逐波清零，每波产出 Diff 报告达标后再进入下一波。 |

---

## 3. 自动化像素对齐工具链架构（`tools/visual-parity/`）

```text
platforms/desktop/frontend/src/styles/tokens.json
        │
        ├──▶ platforms/desktop/frontend/scripts/build-tokens.mjs
        │        ├──▶ tokens.css / tokens.ts (Tauri)
        │        └──▶ platforms/desktop-gpui/src/theme/generated_tokens.rs (GPUI SSOT)
        │
tools/visual-parity/
├── scenes.json                 # 48 场景声明清单（id, route, fixture, theme, locale, viewport, regions）
├── fixtures/
│   ├── seed.json               # 确定性业务数据（项目、历史记录、带说话人/时间戳转写、批量队列、模型/LLM/工具状态）
│   └── tauri-ipc-mock.ts       # Playwright addInitScript 注入的确定性 __TAURI_INTERNALS__ mock
├── capture-tauri.mjs           # Playwright 批量捕获 ref/<scene>.png + ref/<scene>.spec.json（DOM 盒模型+计算样式）
├── capture-tauri-live.ps1      # 真实 target/debug/sona.exe 关键屏实机复核脚本（ClientRect 裁剪）
├── capture-gpui.ps1            # 单窗口热切换捕获 gpui/<scene>.png（GPUI_KIT_DRIVER=stdin + ClientRect 裁剪）
├── compare.mjs                 # 纯 Node PNG 像素比对（pixelmatch + 分区统计 + 三联图合成 + HTML 看板生成）
└── out/                        # 本地产出（加入 .gitignore，不污染仓库）
    ├── ref/<scene>.png & .spec.json
    ├── gpui/<scene>.png
    ├── sheets/<scene>.png      # 左：Tauri 基准 | 中：GPUI 实拍 | 右：热力 Diff 叠加
    ├── summary.json            # 机器可读全量差异率、分区差异、Pass/Fail 状态
    └── report.html             # 本地交互式对比看板（支持滑动对比、按差异率降序筛选、查看 DOM spec 数值）
```

### 3.1 关键工程约束（避免常见假 Diff）

1. **严格客户区裁剪（Client-Area Crop）**：
   Windows 下 `GetWindowRect` 包含不可见 DWM 边框/阴影。`capture-gpui.ps1` 与 `capture-tauri-live.ps1` 必须使用 `GetClientRect` + `ClientToScreen` 计算真实客户区矩形，从 `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT=2)` 位图中精确裁剪出 `1280×800`（与 Playwright `viewport: { width: 1280, height: 800, deviceScaleFactor: 1 }` 逐像素等大）。
2. **禁止动画与实时抖动污染截图**：
   - Tauri 侧在 Playwright 注入 `*, *::before, *::after { animation: none !important; transition: none !important; caret-color: transparent !important; }`，固定系统时间与确定性波形数组。
   - GPUI 侧在 `--features driver` 的 Visual Scene 模式下冻结脉冲动画、录制计时器、光标闪烁与波形采样，使用与 `seed.json` 完全一致的静态帧数据。
3. **单一窗口热切换协议（GPUI Driver `scene` 指令）**：
   扩展 `platforms/desktop-gpui` 在 `#[cfg(feature = "driver")]` 下支持 `scene <scene_id>` 控制命令（或通过 `SONA_VISUAL_SCENE_MANIFEST` 加载场景）：
   - 收到 `scene <id>` 后同步切换：主题（Light/Dark）、语言（en/zh/zh-TW/ja/ko）、确定性 Fixture 状态、当前主导航页/子页、选中记录/音频播放位置、打开的 Popover/Modal/ContextMenu 或独立浮窗。
   - 渲染完成后回执 `{"ok":true,"scene":"<id>","bounds":[...]}`，脚本立刻抓图。48 个场景单进程全量抓完控制在 20–30 秒内，彻底告别脆弱的硬编码坐标点击。
4. **字体渲染基线统一**：
   Windows 上 Tauri 默认字体栈首选 `"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI"`（等宽 `"Cascadia Mono", Consolas`）。GPUI 显式配置同一字体栈与精确 `font_size` / `line_height` / `font_weight`，把跨引擎文字差异收敛在纯子像素 AA 范围内。
5. **分区像素 Diff + 几何对照**：
   `compare.mjs` 除整屏 `diffPercent` 外，还会按 `scenes.json` 中声明的 `regions`（如 `titlebar`、`left-rail`、`main-canvas`、`modal-shell`、`player-bar`）分别计算差异率，并在报告中并列展示 `ref/<scene>.spec.json` 的精确像素坐标与 CSS 计算属性，直接指明“哪里差了几个像素、颜色/圆角/阴影差在哪”。

---

## 4. Token 自动生成与 Sona 轻组件体系

### 4.1 `tokens.json` → `generated_tokens.rs`

扩展 `platforms/desktop/frontend/scripts/build-tokens.mjs`（同步更新 `scripts/agent-navigation.test.js` 或新增校验测试确保双端永不漂移）：

- **色彩全量生成**：`bg_*`、`text_*`、`border*`、`brand*`、`recording*`、`success/warning/danger/info*`、`chart_*`、`button_*`、`apple_*`、`modal_*`（含 Light 与 Dark 两套，`color-mix(...)` 在生成期精确预计算为确定 RGBA）。
- **尺寸与排版全量生成**：`radius_xs(6) / sm(10) / md(12) / lg(16) / xl(20) / full(9999)`、`spacing_xs(4) / sm(8) / md(16) / lg(24) / xl(32) / 2xl(48)`、`font_size_2xs(11) / xs(12) / sm(13) / md(14) / base(15) / lg(16) / xl(18) / 2xl(20) / 3xl(24)`。
- **阴影与材质全量生成**：将 CSS 多层 `box-shadow` 解析为 `Vec<BoxShadow>` / 静态切片常量，涵盖：
  - `--apple-control-shadow-flat / rest / hover / pressed`
  - `--shadow-xs / sm / md / lg / xl`
  - `--modal-shadow` 与 `--modal-shadow-panel`（5 层弥散环境阴影 + 1px 外描边 + 顶部 1px 亮高光线）

### 4.2 Sona 专属轻组件层（`platforms/desktop-gpui/src/components/sona/`）

遵守 `gpui-kit` Coding & Design Guides（底层交互/焦点/IME/覆盖层/图表继续复用 `gpui-kit`，仅替换视觉皮肤壳层）：

| 组件 | 对标 Tauri 文件 | 核心像素级还原点 |
| --- | --- | --- |
| `SonaModal` / `SonaPanelModal` | `Modal.tsx` / `PanelModal.tsx` / `Settings.css` | 无多余外层 header/padding 的无缝弹窗壳体；精确 `--modal-backdrop-bg` 遮罩；5 层 `--modal-shell-shadow` + 顶部高光；右上角 28px 悬浮关闭按钮；圆角 `16px` / `20px`。 |
| `SonaButton` / `SonaSplitButton` | `ui/Button.tsx` / `ui/SplitButton.tsx` / `controls.css` | `primary`（135° 渐变 + 顶部内高光）、`secondary`（白底 + 精细描边 + `apple-control-shadow-rest`）、`ghost`、`danger`、`danger-soft`、`danger-ghost`；精确高度、字号、图标间距与 hover/pressed 反馈。 |
| `SonaSegmentedControl` | `TabNavigation.tsx` / `SegmentedSubTabs.tsx` / `CreateWorkspacePanel.tsx` | 精确凹槽底色、内边距、圆角、激活胶囊白底 + 轻阴影；顶栏主模式切换使用**绝对水平居中定位**（彻底解决左右两侧宽度不等导致偏左的问题）。 |
| `SonaInput` / `SonaSearchInput` | `ui/SearchInput.tsx` / `controls.css` | 去除 `gpui-kit` 粗黑 focus ring，改为 Tauri 细腻的 `1px` 聚焦边框 + `3px` 低透明 `--apple-field-focus-halo` 光晕；内置左侧搜索图标与右侧一键清空按钮。 |
| `SonaSelect` / `SonaDropdown` | `Dropdown.tsx` / `ui/FilterMenu.tsx` | 苹果风格触发器 + 带轻阴影的圆角浮层菜单（含勾选图标与悬停高亮），用于语言选择、模型/输入设备选择、排序/筛选菜单。 |
| `SonaSwitch` / `SonaCheckbox` / `SonaSlider` | `Switch.tsx` / `Checkbox.tsx` / `ui/Slider.tsx` | 精确轨道宽高、圆点投影、`--color-switch-checked` 激活色、音频进度条轨道与悬浮 thumb。 |
| `SonaPopover` / `SonaContextMenu` | `context-menu/ContextMenuSurface.tsx` / `ParameterSettingsPopover.tsx` | 统一浮层圆角（`12px`）、`1px` 描边、阴影层级、分组分割线、快捷键右对齐提示与危险项红字。 |
| `SonaBadge` / `SonaEmptyState` / `SonaLoadingState` | `EmptyState.tsx` / `LoadingState.tsx` / `DiagnosticStatusBadge.tsx` | 统一状态胶囊（点 + 字）、空态圆角图标盒 + 标题/说明居中排版、加载骨架/旋转指示器。 |

---

## 5. 全量 48 场景像素对齐矩阵（`scenes.json`）

默认主窗口视口：`1280×800 @ 1x DPI`；浮窗按各自原生尺寸。所有场景共享 `fixtures/seed.json`（包含 4 个彩色项目、6 条历史记录、1 篇含 6 段多说话人/时间戳/富文本高亮与摘要的转写、3 条不同状态的批量队列项、完整本地/云端模型与 LLM 供应商状态）。

### A. 壳层、标题栏与全局浮层（6 场景）
| # | Scene ID | 主题 | 语言 | 内容与验证重点 |
| --- | --- | --- | --- | --- |
| 01 | `shell-project-selector` | Light | en | 顶栏居中模式切换 + 展开 `ProjectSelectorDropdown`（Inbox + 4 个彩色项目 + Manage Projects） |
| 02 | `shell-notifications-populated` | Light | en | 展开 `NotificationPanel`（含进行中/已完成/错误通知卡片与清空菜单） |
| 03 | `shell-notifications-empty` | Light | en | 展开空态 `NotificationPanel` |
| 04 | `shell-sync-popover` | Light | en | 顶栏 `SyncHeaderPill` 同步状态气泡 / 菜单 |
| 05 | `shell-first-run-guide` | Light | en | 首次引导 `FirstRunGuide` 卡片与步骤条 |
| 06 | `shell-error-dialog` | Light | en | 全局错误弹窗 `ErrorDialog` 与操作按钮 |

### B. Create 工作区、录制、批量与转写工作台（12 场景）
| # | Scene ID | 主题 | 语言 | 内容与验证重点 |
| --- | --- | --- | --- | --- |
| 07 | `create-live-empty` | Light | en | Live Record 闲置态（左 350px 波形/00:00/红键/麦与系统音频切换/底部参数胶囊 + 右侧空态） |
| 08 | `create-live-recording` | Light | en | Live Record 录制中态（固定波形柱、红键变为圆角方块 + 暂停键、计时器 `01:24`、右侧流式转写实时预览） |
| 09 | `create-param-popover` | Light | en | 底部参数胶囊展开 `ParameterSettingsPopover`（引擎/语言/说话人分离/标点等选项） |
| 10 | `create-batch-empty` | Light | en | Batch Import 空态（虚线拖放区 + 添加文件/URL 流按钮） |
| 11 | `create-batch-populated` | Light | en | Batch Import 填充态（队列摘要栏 + 3 个状态各异的 `QueueItem`：处理中进度条/已完成/失败重试） |
| 12 | `create-url-import-modal` | Light | en | `UrlStreamImportModal` 弹窗 |
| 13 | `transcript-populated` | Light | en | 核心高频页：完整转写阅读区（居中悬浮 `EditorToolbar` + 860px 段落流、时间戳栏、说话人胶囊、富文本样式、底部 `AudioPlayer` + 右下字数胶囊） |
| 14 | `transcript-search-active` | Light | en | `SearchUI` 搜索栏展开 + 命中词 `--search-highlight` 高亮与计数 |
| 15 | `transcript-speaker-review` | Light | en | `TranscriptSpeakerReviewPanel` 说话人校对与合并面板 |
| 16 | `transcript-summary-panel` | Light | en | `TranscriptSummaryPanel` AI 摘要渲染面板 |
| 17 | `transcript-version-diff` | Light | en | `TranscriptVersionPanel` + `TranscriptDiffView` 版本历史与差异视图 |
| 18 | `transcript-loading-state` | Light | en | 转写加载态（`LoadingState` 骨架/进度提示） |

### C. Projects 工作区、右键菜单与 Dashboard（8 场景）
| # | Scene ID | 主题 | 语言 | 内容与验证重点 |
| --- | --- | --- | --- | --- |
| 19 | `projects-list-populated` | Light | en | 左侧 350px Rail（Inbox/All/项目列表含色点计数）+ 右侧主舞台 List 视图 |
| 20 | `projects-grid-populated` | Light | en | Projects Grid 卡片网格视图 |
| 21 | `projects-table-populated` | Light | en | Projects Table 紧凑表格视图 |
| 22 | `projects-empty` | Light | en | 无记录项目空态 |
| 23 | `projects-selection-bar` | Light | en | 多选态 + 底部悬浮 `ProjectsSelectionBar` 批量操作栏 |
| 24 | `projects-context-menu` | Light | en | 历史记录行右键展开 `ContextMenuSurface`（含图标、快捷键、分割线、删除红项） |
| 25 | `projects-detail-view` | Light | en | 点开某条历史记录后的项目内详情页（顶部返回栏 + 完整转写工作台 + 播放器） |
| 26 | `projects-dashboard-modal` | Light | en | `DashboardModal` 数据统计弹窗（KPI 卡片 + Area/Pie/Bar 图表） |

### D. Tools 全部 7 个工具页与独立浮窗（9 场景）
| # | Scene ID | 主题 | 语言 | 内容与验证重点 |
| --- | --- | --- | --- | --- |
| 27 | `tools-live-subtitles` | Light | en | Live Subtitles（含 350px 7 项侧栏无裁切 + 860px 英雄头 + 点阵实时双语字幕预览盒） |
| 28 | `tools-voice-typing` | Light | en | Voice Typing（热键配置 + 状态卡 + 模式选项） |
| 29 | `tools-api-server` | Light | en | Local OpenAI-Compatible API Server（端点/端口/密钥/cURL 示例卡） |
| 30 | `tools-automation` | Light | en | Automation Watch Folders（规则卡片列表 + 新建规则触发器） |
| 31 | `tools-mcp-agents` | Light | en | MCP Agents（Claude/Cursor 等客户端 SVG 图标卡片 + 一键配置） |
| 32 | `tools-sona-cli` | Light | en | Sona CLI（安装路径检测 + 命令示例块） |
| 33 | `tools-media-server` | Light | en | Unified Media Server（Emby/Jellyfin/Plex 服务器配置卡） |
| 34 | `overlay-caption-window` | Dark | en | 独立浮窗 `CaptionWindow`（`760×160` 透明圆角双语实时字幕窗） |
| 35 | `overlay-voice-typing` | Dark | en | 独立浮窗 `VoiceTypingOverlay`（`320×72` 紧凑胶囊录音波形浮窗） |

### E. Settings 全部 10 个 Tab 与次级业务弹窗（13 场景）
| # | Scene ID | 主题 | 语言 | 内容与验证重点 |
| --- | --- | --- | --- | --- |
| 36 | `settings-general` | Light | en | 无缝双栏弹窗（240px 侧栏 + 右侧无额外壳体 header）；Light/Dark/Auto 主题预览卡；语言 Dropdown；托盘开关 |
| 37 | `settings-shortcuts` | Light | en | 快捷键分组列表与录制胶囊 `SettingsShortcutInput` |
| 38 | `settings-about` | Light | en | 居中彩色 Logo + 版本号 + 更新检查卡 + 许可证链接 |
| 39 | `settings-microphone` | Light | en | 输入设备选择 + 增益/采样配置 + 实时音量条 |
| 40 | `settings-models` | Light | en | 场景切换卡 + `ModelCard`（36px 品牌块 + 状态胶囊 + 下载/进度/内存徽章） |
| 41 | `settings-vocabulary` | Light | en | 词汇表/热词管理 + 上下文规则 + 说话人声纹档案分区 |
| 42 | `settings-llm-service` | Light | en | LLM 供应商卡片网格（正确渲染供应商 SVG + 启用状态 + 翻译/摘要模板配置） |
| 43 | `settings-storage` | Light | en | 存储位置卡片 + 空间占用统计 + 清理/迁移操作 |
| 44 | `settings-sync` | Light | en | Cloud Sync 设备配对 + 同步状态 + 冲突策略 |
| 45 | `settings-network` | Light | en | 代理模式选择 + 连通性检测结果 |
| 46 | `modal-export` | Light | en | `ExportModal`（格式卡片 TXT/SRT/VTT/Markdown/JSON + 时间戳/说话人开关） |
| 47 | `modal-project-create` | Light | en | `ProjectCreateModal`（名称 + `ColorSwatchPicker` + `IconPicker`） |
| 48 | `modal-diagnostics` | Light | en | `DiagnosticsModal`（健康横幅 + 场景网格 + 指标分区） |

### F. Dark 主题全覆盖与多语言回归（交叉矩阵，集成进同一批跑测）
- **Dark 主题**：对上述 A–E 的核心及代表性场景（至少 18 个，覆盖主壳层、Create 空/录/Batch、Transcript 填充/Diff、Projects List/Grid/ContextMenu/Dashboard、Tools 7 页代表、Settings General/Models/LLM/Storage、主要弹窗）跑全套 Dark 像素 Diff（后缀 `-dark`），连同主矩阵共 **66+ 张**对照图，均受 `< 2%` 门禁约束。
- **多语言排版回归（`zh`、`zh-TW`、`ja`、`ko`）**：
  - 在 `create-live-empty`、`transcript-populated`、`projects-list-populated`、`tools-live-subtitles`、`settings-general` 5 个文本密度最高页面，分别验证 `zh`、`zh-TW`、`ja`、`ko` 的断行、按钮防溢出、等宽对齐与标签截断（后缀 `-zh` / `-zh-tw` / `-ja` / `-ko`）。
  - 重点排查中文/日文/韩文更宽或更紧凑导致的侧栏徽标碰撞、按钮折行与弹窗高度溢出。

---

## 6. 7 波次实施路线图与每波验收门禁

每完成一个 Wave，必须执行：
1. `node tools/visual-parity/capture-tauri.mjs --wave <N>`（或复用已缓存 `ref/`）
2. `powershell -File tools/visual-parity/capture-gpui.ps1 -Wave <N>`
3. `node tools/visual-parity/compare.mjs --wave <N>`
4. 逐张检查本波三联图 `out/sheets/*.png` + `summary.json`，确认**本波全部场景几何误差 ≤ 1–2 px、去抗锯齿像素 Diff < 2%**，并跑通 `cargo clippy -p sona-desktop-gpui --all-targets -- -D warnings`、`cargo test -p sona-desktop-gpui`、`cargo check -p sona`、`pnpm run test:scripts`，最后再提交该 Wave。

| 波次 | 范围与核心交付 | 验收门禁 |
| --- | --- | --- |
| **Wave 0：地基与工具链** | 1) 扩展 `build-tokens.mjs` 自动生成 `platforms/desktop-gpui/src/theme/generated_tokens.rs` 并接入脚本测试；<br>2) 建立 `tools/visual-parity/` 全套脚本（`scenes.json`、`fixtures/seed.json`、`tauri-ipc-mock.ts`、`capture-tauri.mjs`、`capture-tauri-live.ps1`、`capture-gpui.ps1`、`compare.mjs` + HTML 看板）；<br>3) 为 `sona-desktop-gpui --features driver` 实现 `scene <id>` 热切换协议与 Fixture 注入；<br>4) 跑出**首份全量基线摸底 Diff 报告**（摸清当前每一屏真实差异百分比）；<br>5) 搭建 `src/components/sona/` 轻组件层（`SonaModal`、`SonaButton`、`SonaSegmented`、`SonaInput`、`SonaSelect`、`SonaSwitch`、`SonaPopover`、`SonaContextMenu`）。 | 工具链端到端跑通；`generated_tokens.rs` 与 `tokens.json` 同步校验通过；基线 `report.html` 与 `summary.json` 生成成功。 |
| **Wave 1：壳层、标题栏与全局浮层** | 对齐场景 `01–06`：顶栏模式切换器绝对水平居中、品牌 Logo 与 ProjectSelector 精确间距、右侧 32px 图标与 Windows 窗口控制键精确尺寸/分割线、通知中心、同步气泡、首次引导、错误弹窗；同时用 `capture-tauri-live.ps1` 对照真实 `sona.exe` 校核字体栈与客户区边框。 | 场景 `01–06`（Light）全部 `< 2%`，`titlebar` 与 `modal-shell` 几何误差 ≤ 1–2 px。 |
| **Wave 2：Create 工作区、Batch 与转写工作台** | 对齐场景 `07–18`：350px 左侧 Live/Batch 面板精确高度与间距、波形框材质与红键投影、底部参数胶囊与展开 Popover、Batch 空态/填充态队列卡、URL 流弹窗、居中悬浮 `EditorToolbar`、860px 转写流排版（时间戳 60px、说话人胶囊、字号/行高）、搜索高亮、说话人校对/AI 摘要/版本 Diff 面板、加载态与底部 `AudioPlayerBar`（含点击拖动进度条）。 | 场景 `07–18`（Light）全部 `< 2%`，核心高频页 `transcript-populated` 与 `create-live-empty` 逐区块复核无视觉瑕疵。 |
| **Wave 3：Projects 工作区、右键菜单与 Dashboard** | 对齐场景 `19–26`：350px Rail 激活胶囊投影与色点对齐、主舞台顶栏与筛选工具条、List/Grid/Table 三视图精确卡片/列宽、空态、多选悬浮栏、右键菜单 `SonaContextMenu`、项目内详情返回栏、`DashboardModal` 图表配色与卡片网格。 | 场景 `19–26`（Light）全部 `< 2%`，无徽标/文字截断或错位。 |
| **Wave 4：Tools 全部 7 页与独立浮窗** | 对齐场景 `27–35`：修复左侧 7 项卡片中标题与状态徽标重叠/裁切问题、对齐 860px `ToolHeroHeader` 与全部 7 个工具详情页（Live Subtitles 点阵预览盒、Voice Typing、API Server、Automation、MCP Agents、Sona CLI、Media Server）、对齐 `CaptionWindow` 与 `VoiceTypingOverlay` 两个真实无边框透明浮窗。 | 场景 `27–35` 全部 `< 2%`（含 2 个独立浮窗原生尺寸抓图对比）。 |
| **Wave 5：Settings 全 10 Tab 与其余业务弹窗** | 对齐场景 `36–48`：用 `SonaPanelModal` 替换 Settings 的 `gpui-kit` 默认 `Dialog`（彻底消除多余外层白边与顶栏，右上角悬浮 `×`）、修复侧栏搜索框 focus ring 与 4 组 10 项间距、语言选择器改为 `SonaSelect`、逐一打磨全部 10 个 Tab（含 `ModelCard`、`SettingsLLMServiceTab`、`SettingsAboutTab` 等）及 `ExportModal`、`ProjectCreateModal`、`DiagnosticsModal`。 | 场景 `36–48`（Light）全部 `< 2%`，Settings 弹窗外框与 Tauri 严丝合缝。 |
| **Wave 6：Dark 主题、5 语言回归与真机终验** | 跑通全部 Dark 主题场景 + `zh / zh-TW / ja / ko` 多语言回归场景；修复深色高光/描边/阴影对比度与 CJK 排版溢出；用真实 `sona.exe` 对关键主流程做最终并排实拍复核；将终版验证指标归档回 `REFACTORING_PLAN.md` 与 `PIXEL_PARITY_PLAN.md`。 | 全量 66+ 场景 100% 通过 `< 2%` & `≤ 1–2 px` 门禁；零 clippy 警告；Tauri & GPUI & 脚本测试全绿。 |

---

## 7. 验证指标归档区（执行后回填）

| Wave | 场景数 | 初始平均 Diff % | 收敛后平均 Diff % | 最大单项 Diff % | 几何超差项数 (>2px) | 提交 Hash |
| --- | --- | --- | --- | --- | --- | --- |
| Wave 0 (基线摸底) | 48 (Light W1–W5) | 13.47% (8/48 pass) | — (摸底) | 98.11% | 全量基线已采集 (`report.html`) | `9a2e5bb3` |
| Wave 1 | 6 | 16.59% (4/6 pass) | **1.43%** (5/6 pass) | 3.13% | 顶栏/模式切换器 0px 对齐 | 本次提交 |
| Wave 2 | 12 | 4.67% (4/12 pass) | **4.74%** (3/12 pass; `create-live-empty` 0.88%) | 9.83% | 转写文本换行与副面板待二轮收敛 | 本次提交 |
| Wave 3 | 8 | 6.03% (0/8 pass) | **6.78%** (1/8 pass; `projects-empty` 1.68%) | 24.36% | Dashboard 需补齐 `overview` mock + 卡片间距 | 本次提交 |
| Wave 4 | 9 | 21.75% (0/9 pass) | **4.05%** (`overlay-caption-window` 0.05%) | 10.07% | 7 工具页详情内容与 `VoiceTypingOverlay` 待二轮收敛 | 本次提交 |
| Wave 5 | 13 | 18.99% (0/13 pass) | **4.45%** (`settings-about` 3.07%) | 7.57% | Settings 1120×704 壳体 0px 对齐，内页细节待二轮收敛 | 本次提交 |
| Wave 6 (Dark + i18n) | 31 | — | **4.74%** (6/31 pass; `create-live-empty-dark` <1%) | 9.10% | 5 语言核心键已切至 `panel.*` / `live.*` / `editor.*` | 本次提交 |
| **全量汇总 (W1–W6)** | **79** | **13.47%** | **4.57%** (16/79 <2%) | **24.36%** | 全量 79 场景均已生成三联图与 `report.html` | 本次提交 |

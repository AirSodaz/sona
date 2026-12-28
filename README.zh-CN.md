<div align="center">

<img src="platforms/desktop/frontend/public/sona.svg" alt="Sona Logo" width="88" height="88" />

# Sona

**本地优先的跨端 AI 语音工作台。**

将实时录音、本地音视频与网络流离线转化为双语逐字稿、字幕与可被 AI Agent 调用的知识资产——原生覆盖桌面端、Android、CLI 与 MCP。

[English](README.md) · [简体中文](README.zh-CN.md)

[![Latest Release](https://img.shields.io/github/v/release/AirSodaz/sona?label=release&color=5c4d43)](https://github.com/AirSodaz/sona/releases/latest)
[![Nightly Build](https://img.shields.io/badge/nightly-pre--release-8b6f5c)](https://github.com/AirSodaz/sona/releases/tag/nightly)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-6b7b6e)](https://github.com/AirSodaz/sona/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-5c4d43)](LICENSE)

[立即下载](#快速开始) · [用户指南](docs/user-guide.zh-CN.md) · [CLI 指南](docs/cli.md) · [MCP 服务](docs/mcp.md) · [HTTP API](docs/api.zh-CN.md)

</div>

<br />

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-editor-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/hero-editor-light.png" />
    <img src="docs/assets/hero-editor-light.png" alt="Sona 桌面端工作台——同步播放的双语转录编辑器、说话人标签与批量队列" width="100%" />
  </picture>
</div>

---

## 为什么选择 Sona？

市面上的语音工具常常让人左右为难：云端服务把录音锁在按分钟计费的订阅里，而传统 Whisper 套壳工具只吐出一堆纯文本。**Sona** 基于高性能 Rust 核心，将一整套离线优先的语音工作台带到你的本地设备——零上传、开箱即用，并能深度融入你的日常工具链。

| 维度 | **Sona** | 云端转写应用 | 传统 Whisper GUI |
| --- | --- | --- | --- |
| **隐私与成本** | 默认 100% 本地运行，无时长计费与上传风险 | 音频上传云端，按时长或订阅收费 | 本地运行，无订阅费 |
| **模型与硬件加速** | 80+ 本地语音/VAD/标点/翻译/LLM 预设 · Metal / Vulkan / CUDA | 绑定厂商单一模型 | 通常仅限 Whisper 系列 |
| **精修与说话人** | 音文同步富文本编辑、本地声纹识别、版本快照 Diff、双语对照 | 编辑器强，但数据锁在云端 | 仅导出原始文本或基础 SRT |
| **系统工具与媒体库** | 悬浮双语字幕、全局语音输入、监听文件夹、Emby & Jellyfin 联动 | 极少支持 | 无 |
| **开发者与 AI Agent** | 原生 `sona-cli`、40 工具 `sona-mcp`、本地 HTTP API 与 Webhook | 仅付费云端 API | 无或简陋封装 |
| **多端同步** | 桌面端 + 原生 Android · 自有 S3 / WebDAV 零知识端到端加密 | 厂商私有云 | 无 |

---

## 核心能力

### 1. 本地 SOTA 语音、翻译与硬件加速引擎

Sona 在同一套 Rust 引擎下整合了 **[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)**、**[llama.cpp](https://github.com/ggerganov/llama.cpp)** 与原生 **ONNX Runtime**，让你在不离开本机的前提下获得前沿识别与翻译体验。

- **前沿本地语音识别（ASR）**：内置 **Qwen3-ASR**（基于 `llama.cpp`，兼顾流式与离线推理）、**FireRedASR2**（AED / CTC）、**SenseVoice**、**Whisper**（Large v3 / Turbo）、**Parakeet TDT / Unified**、**Moonshine**、**Canary**、**Paraformer**、**Rumble-2-Flash**、**Haas-ja** 以及覆盖 1,600+ 语言的 **Omnilingual ASR**，按需也可无缝切换云端 ASR 服务。
- **全链路本地声学后处理**：内置 **Silero VAD v5/v6** 与 **FireRedVAD** 语音活动检测、**FireRedPunc** 与 47 语种标点恢复、**Pyannote 3.0 / Reverb** 说话人分离，以及 **3DSpeaker** 声纹特征提取。
- **离线翻译与本地大模型**：通过 **Opus-MT（ONNX NMT）** 或本地 GGUF 模型预设（**Hy-MT3 1.8B/7B**、**Index-Translate 2B/9B**、**Qwen3.5 2B/4B/9B**、**MiniCPM5 2B**、**Gemma 4 E2B**）完成全离线翻译、润色与摘要，同时支持接入 OpenAI、Anthropic、Gemini、DeepSeek 与 Ollama。
- **开箱即用的硬件加速**：macOS 原生支持 **Apple Metal**，Windows 与 Linux 内置 **Vulkan**，Windows 另提供可选 **NVIDIA CUDA 加速插件**，支持自动回退 CPU 与 Hugging Face / ModelScope 国内镜像下载。

<details>
<summary><strong>查看内置本地模型与引擎目录（80+ 精选预设）</strong></summary>

<br />

| 分类 | 推理引擎 | 代表预设模型 |
| --- | --- | --- |
| **多语种与中文主力 ASR** | `llama.cpp` · `sherpa-onnx` | Qwen3-ASR (0.6B / 1.7B)、FireRedASR2 (AED / CTC)、SenseVoice、Whisper (Large v3 / Turbo)、Confucius4-R2T2、Paraformer、FunASR Nano、Rumble-2-Flash、Dolphin |
| **英 / 欧 / 日及超多语种 ASR** | `sherpa-onnx` | Parakeet TDT (v3 / Ultra / Redux) 与 Unified 流式版、Moonshine（覆盖 8+ 语种）、Canary (180M Flash / 1B)、Haas-ja (v1.5)、Omnilingual ASR（1,600 语种） |
| **VAD 与智能标点** | `ort` · `sherpa-onnx` | Silero VAD (v5 / v6)、FireRedVAD、FSMN-VAD、FireRedPunc、47 语种标点模型（PCS / XLM-RoBERTa）、CT-Transformer |
| **说话人分离与声纹** | `sherpa-onnx` | Pyannote Segmentation 3.0、Reverb Diarization (v1 / v2)、3DSpeaker CAMPPlus 与 ERes2Net / ERes2NetV2 |
| **离线翻译与本地 LLM** | `onnx-nmt` · `llama.cpp` | Opus-MT (中/英/日互译)、Hy-MT3 (1.8B / 7B)、Index-Translate (2B / 9B)、Qwen3.5 (2B / 4B / 9B)、MiniCPM5 2B、Gemma 4 E2B |

</details>

---

### 2. 工具箱与自动化生态

Sona 不止是一个打开来转写文件的窗口——内置的 **工具箱（Tools Workbench）** 将本地语音引擎延伸到你的桌面悬浮窗、输入法、家庭媒体库、终端与 AI Agent 工作流中。

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/tools-workbench-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/tools-workbench-light.png" />
    <img src="docs/assets/tools-workbench-light.png" alt="Sona 工具箱——实时字幕、语音输入法、HTTP API、文件夹自动化、MCP Agent、Sona CLI 与媒体服务器字幕助手" width="100%" />
  </picture>
</div>

<br />

| 工具模块 | 核心能力 |
| --- | --- |
| **实时字幕** | 桌面置顶悬浮字幕窗，支持会议、直播与视频的非阻塞实时双语翻译。 |
| **语音输入法** | 全局快捷键触发的离线语音听写，直接输入任意应用，可选智能润色。 |
| **媒体服务器字幕助手** | 深度集成 **Emby 与 Jellyfin**——自动发现缺字媒体、直链探测音轨、本地转写翻译并闭环回传字幕。 |
| **文件夹自动化** | 监听本地目录，新文件落地即自动归入指定项目流水线并按规则导出。 |
| **MCP Agents (`sona-mcp`)** | 标准 Model Context Protocol 桥接服务，通过 `stdio` 向 Claude Desktop、Cursor、Antigravity、Codex、OpenCode 暴露 **40 个工具**、上下文资源与提示词模板，让 Agent 直接控制录音、编辑逐字稿与生成摘要。 |
| **Sona CLI (`sona-cli`)** | 独立无状态命令行工具，支持本地文件、目录批量、麦克风实时转写与 `stdin` 管道流，并内置主流 Shell 自动补全。 |
| **本地 HTTP API 服务** | 内置本地 REST 接口、鉴权管理、实时状态看板与 Webhook 回调，轻松接入自定义脚本与第三方系统。 |

---

### 3. 从采集到精修的一体化编辑

- **全来源采集**：低延迟录制麦克风或系统内录音频；批量导入本地音视频文件或直接输入网络流 URL（`HTTP`/`HTTPS`/`RTMP`/`RTSP`/`m3u8`），支持队列恢复与实时取消。
- **音文同步精修**：点击文字即跳转音频播放，支持行内拆分/合并、本地声纹档案与批量说话人校对，以及里程碑版本快照和行内/分栏 Diff 回溯。
- **项目流水线与导出**：在 `项目中心` 与 `Inbox` 中为不同项目绑定专属热词、替换规则、指令式 LLM 润色模式与 Markdown 摘要，一键导出双语 `SRT`、`VTT`、`Markdown`、`JSON` 与 `TXT`。

---

### 4. 跨平台与零知识加密云同步

- **桌面端 + 原生 Android**：通过 **UniFFI** 复用同一套 Rust 核心，Android 端同样具备本地语音识别、说话人分离、声纹档案、快照对比与 AI 润色能力。
- **自有存储端到端加密（E2EE）**：支持基于 **WebDAV** 或任意 **S3 兼容对象存储**（AWS S3、Cloudflare R2、MinIO 等）的增量多端同步，客户端采用 `Argon2id` + `XChaCha20-Poly1305` 零知识加密，配备应急恢复密钥、扫码配对、声纹同步与冲突解决中心。

---

## 快速开始

### 下载桌面端与 Android 客户端

前往 [**GitHub Releases**](https://github.com/AirSodaz/sona/releases/latest) 获取最新稳定版（也欢迎在 [**Nightly**](https://github.com/AirSodaz/sona/releases/tag/nightly) 频道尝鲜最新特性）：

| 平台 | 安装包 | 硬件加速 / 运行时 |
| --- | --- | --- |
| **Windows** | `x64` / `ARM64` 安装包（`.exe`、`.msi`） | `x64` 内置 Vulkan · 支持可选 NVIDIA CUDA 加速插件 |
| **macOS** | Apple Silicon (`aarch64`) / Intel (`x64`) `.dmg` | 内置 Apple Metal |
| **Linux** | `.deb` · `.rpm` · `.AppImage`（`x64`） | 内置 Vulkan |
| **Android** | `arm64-v8a` / `x86_64` `.apk` | 基于 UniFFI 的端侧原生推理（`sherpa-onnx`） |

### 3 行命令体验 `sona-cli`

```bash
# 1. 下载本地语音识别模型
sona-cli models download whisper-turbo

# 2. 将本地音视频文件直接转写为 SRT 字幕
sona-cli transcribe ./keynote.m4a -m whisper-turbo -o ./keynote.srt

# 3. 或者开启麦克风 / stdin 实时流式转写
sona-cli live -m sensevoice
```

### 通过 `sona-mcp` 接入 AI Agent

在 Sona 的 **工具箱 → MCP Agents** 中启用服务后，将 `sona-mcp` 添加到你的 Agent 客户端（Claude Desktop、Cursor、Antigravity 等）：

```json
{
  "mcpServers": {
    "sona": {
      "command": "sona-mcp"
    }
  }
}
```

> 完整的 40 个工具清单、权限模式与 Codex / OpenCode 配置方式，请参阅 [MCP 服务参考](docs/mcp.md)。

<details>
<summary><strong>从源码构建</strong></summary>

<br />

Sona 是一个 Rust + TypeScript (`pnpm`) 混合工作区。完整依赖说明（Rust 工具链、原生库、Android NDK 及 Vulkan/Metal/CUDA 编译特性）请查阅 [开发指南](docs/development.zh-CN.md)。

```bash
git clone https://github.com/AirSodaz/sona.git
cd sona
corepack enable
pnpm install

# 启动桌面端开发环境
pnpm run tauri dev

# 单独编译 CLI 或 MCP 服务二进制
pnpm run build:sona-cli
pnpm run build:sona-mcp
```

</details>

---

## 文档中心

| 文档 | 内容 | 语言 |
| --- | --- | --- |
| **用户指南** | 首次设置、实时录音、批量与网络流转写、精修、声纹、LLM 与导出 | [简体中文](docs/user-guide.zh-CN.md) · [English](docs/user-guide.md) |
| **CLI 指南** | 无状态本地/在线转写、`stdin` 管道、模型管理与配置 | [English](docs/cli.md) |
| **MCP 服务参考** | 协议桥接、40 个工具、资源、提示词与 Agent 客户端接入 | [English](docs/mcp.md) |
| **HTTP API 参考** | 本地服务配置、鉴权、转写接口与 Webhook | [简体中文](docs/api.zh-CN.md) · [English](docs/api.md) |
| **开发指南** | 本地环境搭建、原生依赖、测试、桌面与 CLI 构建 | [简体中文](docs/development.zh-CN.md) · [English](docs/development.md) |
| **架构指南** | 工作区 Crate 职责、依赖方向、边界契约与校验规则 | [简体中文](docs/architecture.zh-CN.md) · [English](docs/architecture.md) |
| **Nightly 工作流** | 预发布触发条件、矩阵构建、签名与更新清单 | [简体中文](docs/nightly-workflow.zh-CN.md) · [English](docs/nightly-workflow.md) |
| **参与贡献** | 分支规范、验证检查、提交风格与 PR 要求 | [English](CONTRIBUTING.md) |

---

## 致谢

Sona 的实现离不开众多优秀的开源项目与语音研究社区，包括 [Tauri](https://tauri.app)、[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)、[llama.cpp](https://github.com/ggerganov/llama.cpp)、[ONNX Runtime](https://onnxruntime.ai)、[React](https://react.dev)、[Lexical](https://lexical.dev)，以及 Qwen、FireRedASR、SenseVoice、Whisper、Parakeet、Silero VAD 与 3DSpeaker 等模型作者。

## 开源协议

本项目基于 [MIT 许可证](LICENSE) 开源。

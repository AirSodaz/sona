<div align="center">

<img src="platforms/desktop/frontend/public/sona.svg" alt="Sona Logo" width="88" height="88" />

# Sona

**Your local-first, cross-platform AI speech workspace.**

Turn live audio, media files, and network streams into bilingual transcripts, subtitles, and agent-ready knowledge — privately on Desktop, Android, CLI, and MCP.

[English](README.md) · [简体中文](README.zh-CN.md)

[![Latest Release](https://img.shields.io/github/v/release/AirSodaz/sona?label=release&color=5c4d43)](https://github.com/AirSodaz/sona/releases/latest)
[![Nightly Build](https://img.shields.io/badge/nightly-pre--release-8b6f5c)](https://github.com/AirSodaz/sona/releases/tag/nightly)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-6b7b6e)](https://github.com/AirSodaz/sona/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-5c4d43)](LICENSE)

[Download](#quick-start) · [User Guide](docs/user-guide.md) · [CLI](docs/cli.md) · [MCP Server](docs/mcp.md) · [HTTP API](docs/api.md)

</div>

<br />

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-editor-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/hero-editor-light.png" />
    <img src="docs/assets/hero-editor-light.png" alt="Sona Desktop Workspace — Synchronized Bilingual Transcript Editor with Speaker Profiles and Batch Queue" width="100%" />
  </picture>
</div>

---

## Why Sona?

Most speech tools force an uncomfortable trade-off: cloud apps lock your recordings behind subscriptions and upload limits, while basic Whisper wrappers stop at raw text dumps. **Sona** brings a complete Rust-powered speech studio to your own hardware — fast, offline by default, and built to connect with the rest of your workflow.

| Capability | **Sona** | Cloud Transcription Apps | Basic Whisper GUIs |
| --- | --- | --- | --- |
| **Privacy & Cost** | 100% local by default, zero per-minute fees | Uploads audio to cloud, metered subscriptions | Local, no subscription |
| **Models & Hardware** | 80+ local ASR/VAD/Punct/NMT/LLM presets · Metal / Vulkan / CUDA | Locked to vendor pipeline | Single Whisper family |
| **Editing & Speakers** | Synced rich-text editor, voiceprints, diff snapshots, bilingual view | Strong editor, cloud-locked data | Plain text / basic SRT output |
| **System Tools & Media** | Live bilingual captions, voice typing, watched folders, Emby & Jellyfin | Rarely supported | Not included |
| **Developers & AI Agents** | Native `sona-cli`, 40-tool `sona-mcp`, local HTTP API & webhooks | Web API only (paid) | None or ad-hoc wrappers |
| **Cross-Device Sync** | Desktop + native Android · BYO S3 / WebDAV with zero-knowledge E2EE | Proprietary vendor cloud | None |

---

## Core Capabilities

### 1. Local SOTA Speech, Translation & Acceleration Engine

Sona unifies **[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)**, **[llama.cpp](https://github.com/ggerganov/llama.cpp)**, and native **ONNX Runtime** behind a single high-performance Rust engine — giving you cutting-edge accuracy without sending a single byte of audio off your machine.

- **Best-in-Class Local ASR**: Run **Qwen3-ASR** (streaming & offline via `llama.cpp`), **FireRedASR2** (AED & CTC), **SenseVoice**, **Whisper** (Large v3 / Turbo), **Parakeet TDT / Unified**, **Moonshine**, **Canary**, **Paraformer**, **Rumble-2-Flash**, **Haas-ja**, and **Omnilingual ASR (1,600+ languages)** — plus optional cloud ASR providers when you need them.
- **Complete Local Post-Processing**: Built-in **Silero VAD v5/v6** & **FireRedVAD**, **FireRedPunc** & 47-language punctuation restoration, **Pyannote 3.0 / Reverb** diarization, and **3DSpeaker** voiceprint embeddings.
- **Offline Translation & Local LLMs**: Translate and polish completely offline with **Opus-MT (ONNX NMT)** or local GGUF presets (**Hy-MT3 1.8B/7B**, **Index-Translate 2B/9B**, **Qwen3.5 2B/4B/9B**, **MiniCPM5 2B**, **Gemma 4 E2B**) — or connect OpenAI, Anthropic, Gemini, DeepSeek, and Ollama.
- **Hardware Acceleration Out of the Box**: Accelerated via **Apple Metal** on macOS, **Vulkan** on Windows & Linux, an optional **NVIDIA CUDA add-on** on Windows, automatic CPU fallback, and built-in Hugging Face / ModelScope download mirrors.

<details>
<summary><strong>Explore the curated local model & engine catalog (80+ presets)</strong></summary>

<br />

| Category | Runtime | Highlighted Presets |
| --- | --- | --- |
| **Multilingual & CJK ASR** | `llama.cpp` · `sherpa-onnx` | Qwen3-ASR (0.6B / 1.7B), FireRedASR2 (AED / CTC), SenseVoice, Whisper (Large v3 / Turbo), Confucius4-R2T2, Paraformer, FunASR Nano, Rumble-2-Flash, Dolphin |
| **English, European & Japanese ASR** | `sherpa-onnx` | Parakeet TDT (v3 / Ultra / Redux) & Unified Streaming, Moonshine (Tiny / Base across 8+ langs), Canary (180M Flash / 1B), Haas-ja (v1.5), Omnilingual ASR (1,600 langs) |
| **VAD & Punctuation** | `ort` · `sherpa-onnx` | Silero VAD (v5 / v6), FireRedVAD, FSMN-VAD, FireRedPunc, 47-Language Punctuation (PCS / XLM-RoBERTa), CT-Transformer |
| **Speaker Diarization & Voiceprint** | `sherpa-onnx` | Pyannote Segmentation 3.0, Reverb Diarization (v1 / v2), 3DSpeaker CAMPPlus & ERes2Net / ERes2NetV2 |
| **Offline Translation & Local LLM** | `onnx-nmt` · `llama.cpp` | Opus-MT (EN/ZH/JA), Hy-MT3 (1.8B / 7B), Index-Translate (2B / 9B), Qwen3.5 (2B / 4B / 9B), MiniCPM5 2B, Gemma 4 E2B |

</details>

---

### 2. Tools Workbench & Automation Ecosystem

Sona is more than a window you open to transcribe a file — its integrated **Tools Workbench** turns your local speech engine into an always-ready layer across your OS, media library, terminal, and AI agents.

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/tools-workbench-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/tools-workbench-light.png" />
    <img src="docs/assets/tools-workbench-light.png" alt="Sona Tools Workbench — Live Subtitles, Voice Typing, HTTP API, Automation, MCP Agents, Sona CLI, and Media Server Subtitle Assistant" width="100%" />
  </picture>
</div>

<br />

| Tool | What it does |
| --- | --- |
| **Live Subtitles** | Floating, always-on-top desktop captions with real-time non-blocking bilingual translation for meetings, streams, and videos. |
| **Voice Typing** | System-wide offline dictation into any application with global hotkeys and optional smart polishing. |
| **Media Server Subtitle Assistant** | Closed-loop **Emby & Jellyfin** integration — detect missing subtitles, probe direct streams, transcribe/translate locally, and sync subtitles back automatically. |
| **Watched-Folder Automation** | Monitor local directories and automatically route dropped recordings into project pipelines and export targets. |
| **MCP Agents (`sona-mcp`)** | Standard Model Context Protocol bridge exposing **40 tools**, resources, and prompts over `stdio` so Claude Desktop, Cursor, Antigravity, Codex, and OpenCode can record, inspect, edit, and summarize transcripts directly. |
| **Sona CLI (`sona-cli`)** | Standalone, stateless command-line binary for files, directories, live mic, and `stdin` audio pipes with shell completions. |
| **Local HTTP API Server** | Embedded local REST API with authentication, dashboard status, and webhooks for custom scripts and workflows. |

---

### 3. Capture to Studio Editing

- **Ingest Anything**: Record live microphone or system audio loopback with low latency, or batch-process local audio/video files and direct network streams (`HTTP`/`HTTPS`/`RTMP`/`RTSP`/`m3u8`) with resumable queue management.
- **Synchronized Rich-Text Workbench**: Click-to-seek audio playback, inline segment splitting & merging, local voiceprint speaker attribution with batch speaker review, and immutable milestone snapshots with inline/split diff restore.
- **Project Pipelines & Smart Export**: Organize recordings across `Project Center` and `Inbox` with per-project hotwords, replacement rules, directive LLM polish modes, Markdown AI summaries, and bilingual exports (`SRT`, `VTT`, `Markdown`, `JSON`, `TXT`).

---

### 4. Cross-Platform & Zero-Knowledge Cloud Sync

- **Desktop + Native Android**: Shared Rust core via **UniFFI** brings on-device transcription, local speaker diarization, voiceprint profiles, snapshots, and AI workspace edits to Android alongside Windows, macOS, and Linux.
- **Bring Your Own Storage (E2EE)**: Optional incremental multi-device sync over **WebDAV** or any **S3-compatible** bucket (AWS S3, Cloudflare R2, MinIO) with client-side end-to-end encryption (`Argon2id` + `XChaCha20-Poly1305`), recovery keys, QR device pairing, voiceprint sync, and conflict resolution.

---

## Quick Start

### Download Desktop & Android

Grab the latest stable installer from [**GitHub Releases**](https://github.com/AirSodaz/sona/releases/latest) (or try cutting-edge builds on the [**Nightly**](https://github.com/AirSodaz/sona/releases/tag/nightly) channel):

| Platform | Packages | Acceleration / Runtime |
| --- | --- | --- |
| **Windows** | `x64` / `ARM64` Installer (`.exe`, `.msi`) | Vulkan built-in (`x64`) · Optional NVIDIA CUDA add-on (`x64`) |
| **macOS** | Apple Silicon (`aarch64`) / Intel (`x64`) `.dmg` | Apple Metal built-in |
| **Linux** | `.deb` · `.rpm` · `.AppImage` (`x64`) | Vulkan built-in |
| **Android** | `arm64-v8a` / `x86_64` `.apk` | Native on-device inference (`sherpa-onnx` via UniFFI) |

### Run `sona-cli` in 3 Lines

```bash
# 1. Download a local speech model
sona-cli models download whisper-turbo

# 2. Transcribe a local audio/video file directly to SRT subtitles
sona-cli transcribe ./keynote.m4a -m whisper-turbo -o ./keynote.srt

# 3. Or stream live microphone / stdin audio
sona-cli live -m sensevoice
```

### Connect AI Agents via `sona-mcp`

Enable **MCP Agents** in Sona's **Tools** tab, then add `sona-mcp` to your agent client (Claude Desktop, Cursor, Antigravity, etc.):

```json
{
  "mcpServers": {
    "sona": {
      "command": "sona-mcp"
    }
  }
}
```

> See the [MCP Server Reference](docs/mcp.md) for the full 40-tool catalog, permission modes, and Codex/OpenCode setup.

<details>
<summary><strong>Build from source</strong></summary>

<br />

Sona is a Rust + TypeScript (`pnpm`) workspace. Full prerequisites (Rust toolchain, native libraries, Android NDK, Vulkan/Metal/CUDA options) are documented in the [Development Guide](docs/development.md).

```bash
git clone https://github.com/AirSodaz/sona.git
cd sona
corepack enable
pnpm install

# Run the desktop app in development mode
pnpm run tauri dev

# Build standalone CLI or MCP server binaries
pnpm run build:sona-cli
pnpm run build:sona-mcp
```

</details>

---

## Documentation

| Guide | What it covers | Languages |
| --- | --- | --- |
| **User Guide** | First-run setup, recording, batch & stream import, editing, speakers, LLM, and export | [English](docs/user-guide.md) · [简体中文](docs/user-guide.zh-CN.md) |
| **CLI Reference** | Stateless local/online transcription, `stdin` piping, model management, and config | [English](docs/cli.md) |
| **MCP Server Reference** | Protocol bridge, 40 tools, resources, prompts, and Agent client configuration | [English](docs/mcp.md) |
| **HTTP API Reference** | Local server setup, authentication, transcription endpoints, and webhooks | [English](docs/api.md) · [简体中文](docs/api.zh-CN.md) |
| **Development Guide** | Local environment, native dependencies, tests, desktop & CLI builds | [English](docs/development.md) · [简体中文](docs/development.zh-CN.md) |
| **Architecture Guide** | Workspace crate roles, dependency boundaries, and verification rules | [English](docs/architecture.md) · [简体中文](docs/architecture.zh-CN.md) |
| **Nightly Workflow** | Pre-release triggers, matrix builds, signing, and update manifests | [English](docs/nightly-workflow.md) · [简体中文](docs/nightly-workflow.zh-CN.md) |
| **Contributing** | Branch conventions, validation checks, commit style, and PR guidelines | [English](CONTRIBUTING.md) |

---

## Acknowledgements

Sona stands on the shoulders of remarkable open-source projects and speech research communities, including [Tauri](https://tauri.app), [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), [llama.cpp](https://github.com/ggerganov/llama.cpp), [ONNX Runtime](https://onnxruntime.ai), [React](https://react.dev), [Lexical](https://lexical.dev), and the authors of Qwen, FireRedASR, SenseVoice, Whisper, Parakeet, Silero VAD, and 3DSpeaker.

## License

Sona is open-source software licensed under the [MIT License](LICENSE).

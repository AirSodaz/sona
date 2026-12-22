# Sona User Guide

[English](user-guide.md) | [简体中文](user-guide.zh-CN.md) | [Project README](../README.md)

This guide is for desktop users who want to install Sona, finish the first setup, transcribe audio locally, refine transcripts, and export results.

## 1. What Sona Is For

Sona is a privacy-first transcript editor for people who want speech-to-text workflows that stay on their own device by default.

Sona is a good fit if you want to:

- capture meetings, lectures, interviews, or notes with `Live Record` inside the unified `Create` workspace
- transcribe existing audio or video files or direct network stream URLs (HTTP/HTTPS/RTMP/RTSP/m3u8) with `Batch Import`, featuring queue dashboards, sliding VAD streaming, and real-time cancellation
- use the `Tools` workbench to access `Live Subtitles` (floating system/mic captions), `Voice Typing` (global dictation into applications), `API Server` (local headless REST), `Automation` (watched-folder transcription), `MCP Agents` (AI Agent bridge), `Sona CLI` (PATH & shell completions), and `Media Server Subtitle Assistant` (closed-loop Emby & Jellyfin stream transcription and subtitle synchronization)
- enable non-blocking `Real-Time Bilingual Translation` across live recording, live captions, batch processing, and voice typing
- quickly adjust recognition language, subtitle modes, and hotwords using the compact `Preset Popover Card`
- organize saved recordings and imports with `Project Center`, `Projects`, and `Inbox`
- review timestamps, speaker labels, and edit transcripts segment by segment with independent inline translation editing
- use `Speaker Profiles` and `Speaker Review` to confirm suggested or anonymous speaker groups
- optionally use `LLM Polish` or `Translate` after configuring your own provider
- restore selected edits from `Version Snapshots` when a bulk rewrite needs rollback
- export subtitles or plain text in common formats with bilingual support
- use `End-to-End Encrypted Cloud Sync` (WebDAV & S3-compatible object storage E2EE) to synchronize transcripts, vocabularies, and settings across desktop and Android devices
- quickly find configuration options with client-side `Settings Search`, and manage models with the resumable `Download Notification Center` showing real-time speeds

If you mainly came for `Live Caption` or `Voice Typing`, jump straight to the `Tools Workbench`. If you want to transcribe media files or live network streams, use `Create > Batch Import`. If you want to organize saved work, jump to `Project Center, Pipelines, And Inbox`. If you need media server subtitle automation, explore `Tools > Media Server Subtitle Assistant`.

## 2. Install And Launch

For most users, the simplest path is the latest release build:

- Download Sona from [GitHub Releases](https://github.com/AirSodaz/sona/releases/latest).
- Launch the app.
- If you are building from source, use the setup instructions in the [development guide](development.md).

When Sona opens for the first time, it can block the main workflow with `First Run Setup`. If you defer setup, Sona can later show a reminder banner until the required offline setup is complete.

### Need CLI?

If you want stateless command-line file or live transcription, model management, transcript export, or the local HTTP API server, read the dedicated [CLI guide](cli.md). This user guide stays focused on the desktop app.

## 3. First Run Setup

Before Sona can transcribe audio locally, it needs a working offline model setup.

### Preconditions

- Sona can open normally.
- You have an internet connection if you want Sona to download the recommended model pack during onboarding.

### Steps

1. Launch Sona and wait for `First Run Setup`.
2. Review the welcome step. Sona's recommended first success path is `Microphone -> Live Record`.
3. Click `Continue`.
4. On the models step, click `Download Recommended Models`. If the required models are already installed, Sona can show `Continue` instead.
5. Wait for the recommended offline models to finish downloading and extracting.
6. Continue to the microphone step and allow microphone access.
7. If microphone permission was denied, use `Try Permission Again` after fixing the OS permission prompt.
8. Choose the microphone you want Sona to use for `Live Record`.
9. Click `Start with Live Record`.

### Result

- Sona applies the recommended offline setup for local transcription.
- The app opens on `Live Record`.
- If setup is still incomplete, the reminder banner can reopen onboarding later.

### Notes

- The onboarding flow is designed to get local transcription working quickly with the recommended offline model pack.
- You can click `Later` during onboarding and return from the reminder banner.
- If you hide the reminder banner, it will stop appearing on the home screen until setup is complete.
- You can change models later in `Settings > Model Settings`.
- You can change the default microphone later in `Settings > Input Device`.

## 4. Live Record

Use `Live Record` when you want to capture speech in real time and see transcript segments appear as audio is processed.

### Preconditions

- You completed `First Run Setup`, or you manually configured a `Live Record Model` in `Settings > Model Settings`.
- Your operating system has granted microphone permission if you want to record from a microphone.

### Steps

1. Switch to the `Create` workspace in the top navigation and expand the `Live Record` panel.
2. Before recording starts, choose an input source from the dropdown:
   `Microphone` or `Desktop Audio`.
3. Click `Start Recording`.
4. Watch the waveform and timer while Sona captures audio.
5. Use `Pause` to temporarily stop the live session without finishing it, or `Stop` to finalize the recording.
6. Click the `Preset Popover Card` in the top right to adjust `Subtitle Mode`, `Language`, or hotwords.
7. If a translation model is configured, enable `Real-time Translation` to generate and display bilingual subtitles concurrently.
8. Turn on `Live Caption` if you want the floating caption window during live use, or configure it in depth under `Tools > Subtitles`.
### What `Live Caption` is for

- `Live Caption` is the `System Audio Captions` toggle on the `Live Record` page, and it is useful when you mainly want a floating subtitle window for system audio.
- You can turn it on without starting a recording first. If you later start `Live Record`, both can run in parallel.
- `Tools > Live Subtitles` controls caption startup behavior, always-on-top, click-through, font size, width, font/background color, and background transparency.

### Result

- Transcript segments appear in the editor on the right.
- The active segment follows the live recording state.
- While recording is still active, Sona can already surface the session as a `Draft` item in `Projects`.
- When recording stops, Sona keeps the finished transcript available for editing, polishing, translation, export, and later reopening from `Projects`, and it completes that same draft item instead of creating a second saved copy.
- If you were not already inside a project, the saved item usually lands in `Inbox`.

### Notes

- `Ctrl + Space` starts or stops live recording by default.
- `Space` pauses or resumes while recording is active.
- The `Preset Popover Card` controls transcription behavior like `Subtitle Mode`, `Language`, and hotwords, not the full LLM polish workflow.
- If Sona says a model is missing, reopen onboarding or configure models in `Settings > Model Settings`.

## 5. Batch Import

Use `Batch Import` when you have audio or video files or remote network stream URLs and want Sona to transcribe them in the background.

### Preconditions

- You configured a `Batch Import Model` in `Settings > Model Settings`.
- Your file uses a supported media format, or your network stream URL is accessible (HTTP/HTTPS/RTMP/RTSP/m3u8).

### Steps

1. Switch to the `Create` workspace in the top navigation and expand the `Batch Import` panel.
2. Import input sources:
   - **Local media files**: Drop files into the import area, or click the primary `Select File` button.
   - **Remote network stream URLs**: Click the dropdown arrow on the split button, choose `Enter Stream URL`, and submit stream URLs in the modal.
3. Tasks are queued sequentially; stream tasks display a distinctive Globe badge.
4. Inspect the summary dashboard at the top of the queue for total, pending, processing, completed, and failed counts.
5. Expand or collapse grouped queues by state, and use the clear dropdown menu to `Clear Completed` or `Clear All` as needed.
6. For persistent live broadcasts or unbounded network streams, click `Finish & Save` on the queue item to gracefully terminate the stream and proceed to post-processing.
7. Click the `Preset Popover Card` to adjust `Subtitle Mode`, `Language`, or hotwords for batch items.
8. If translation is enabled, the `Streaming Translation Scheduler` concurrently translates segments in a sliding window as ASR completes, without waiting for the full stream to finish.
9. When a task finishes, review the transcript in the main editor.

### Result

- Sona manages the queue across `Pending`, `Processing`, `Completed`, and `Failed` states.
- Remote streams are transcribed in RAM with sliding VAD frame chunking without requiring full disk downloads.
- You can track live progress in the `Message Center` and click the cancel button to stop batch tasks in real time.
- Finished transcripts load into the editor for further review, editing, and export.

### Notes

- If no offline batch model is configured, Sona reopens onboarding instead of starting import.
- `Settings > Model Settings` includes `Batch VAD Segmentation`, `VAD Buffer Size`, and `Max Concurrent Transcriptions`, which affect batch behavior. Turning off batch VAD makes local batch transcription recognize the whole file at once.
- Batch VAD segmentation applies to every local engine, including the llama.cpp presets (Qwen3-ASR). The default companion is Silero VAD v5; Silero v4 and TEN VAD are also available in the model catalog.
- The local model catalog provides authentic brand logos, tag filters, and recommendations (such as FireRedASR2-AED and FunASR Nano).

## 6. Tools Workbench

`Tools` is one of the three top-level modes in Sona's main navigation (`Create`, `Projects`, `Tools`), centralizing standalone services and integration panels into a unified master-detail workbench.

The Tools workbench contains 7 dedicated feature panels:

### 1. Live Subtitles (Subtitles)
- Floating desktop caption overlay for system audio or microphone capture.
- Customization options include always-on-top, click-through locking, configurable font size, window width, text color, and background opacity.
- Supports real-time bilingual translation to display translated captions alongside original speech.

### 2. Voice Typing
- System-wide speech-to-text dictation into external desktop applications (messaging, editors, browser).
- Configurable global keyboard shortcut with `Push to Talk (Hold)` or `Toggle (Press once)` modes.
- Real-time environment readiness checker displaying status for microphone, ASR model, VAD companion, and low-latency pre-warming.

### 3. API Server
- Headless REST HTTP transcription server for scripts and third-party integrations.
- Bind IP address, TCP port (default `14200`), Bearer token authentication, and IP whitelist controls.
- Hero metrics card displaying active uptime, memory, processing counters, and a one-click copy endpoint action.

### 4. Automation
- Watched-folder rules that automatically detect new audio or video files (with optional recursive subfolder scanning) and transcribe them in the background.
- Supports two destination modes per rule:
  - **Save to Project**: Route transcripts into `Inbox` or a specific project and inherit that project's automated pipeline.
  - **Export Only**: Transcribe and export directly to a target directory (`TXT`, `SRT`, `VTT`, `MD`, or `JSON`) with optional rule-level polish and translation, without keeping history entries.
- Provides immediate `Scan Now` triggers and inline failure inspection with single-file or rule-level retry actions.

### 5. MCP Agents
- Standard Model Context Protocol bridge connecting external AI Agents (Claude Desktop, Cursor, OpenCode, Codex) directly to Sona desktop's transcription engine and history database.
- Daemon process start/restart controls, live ping probe, and IPC latency indicators.
- See the dedicated [MCP Guide](mcp.md) for full protocol and tool reference.

### 6. Sona CLI
- Manage standalone `sona-cli` and `sona-mcp` terminal integration directly from the desktop app.
- Inspect and toggle system `PATH` integration (detecting active, shadowed, or multi-environment PATH entries), install/uninstall standalone shell completion scripts (`PowerShell`, `Zsh`, `Bash`, `Fish`), and copy common CLI command snippets.

### 7. Media Server Subtitle Assistant (Emby & Jellyfin)
- Closed-loop integration connecting Emby and Jellyfin media servers directly to Sona's transcription and translation pipeline:
  1. **Multi-Server Connection**: Manage multiple Emby or Jellyfin server profiles and authenticate with your server URL and credentials.
  2. **Plugin Verification**: Automatically detects whether the Emby `SubtitleManager` plugin is installed (for Emby servers), providing repository links and installation guides.
  3. **Media Library Browsing**: Browse movies and series seasons with tri-state selection checkboxes, episode accordions, and missing-subtitle filters.
  4. **Processing Overrides**: Customize dedicated ASR models, language hints, audio track priorities, and subtitle modes (replace original, separate tracks, or bilingual).
  5. **Automated Batch Queue**: Pulls audio streams in the background, executes batch ASR and streaming translation, and automatically uploads the resulting SRT subtitles back to your media server.
  6. **Re-sync**: Edit transcripts in Sona and push updated subtitles back to the server with one-click re-sync actions in context menus.

## 7. Transcript Editing And Playback
After Sona creates transcript segments, the editor becomes the main place to review text, speaker attribution, playback timing, and saved revisions.

### Preconditions

- You already created transcript content with `Live Record`, `Batch Import`, or `Projects`.

### Steps

1. Review the segment list in the editor.
2. Click a timestamp to seek playback to that time.
3. Double-click segment text, or use the edit action, to start editing. When bilingual translation is visible, double-click the translated text or click its hover edit button to edit the translation independently (press `Enter` to save, `Escape` to cancel).
4. Right-click a read-only segment for `Copy`, `Select All`, and `Enroll Voice Sample` (extract audio from the current segment directly into a speaker profile). While editing, right-click for `Cut`, `Copy`, `Paste`, `Select All`, `Bold`, `Italic`, `Underline`, and `Strikethrough`; the keyboard context-menu key or `Shift + F10` opens the same menu.
5. Press `Ctrl + Shift + S` to quickly toggle strikethrough on selected text.
6. Press `Enter` to save the current segment.
7. Press `Shift + Enter` to split the current segment at the cursor.
8. Use the merge action to combine a segment with the next one.
9. Use the delete action to remove a segment after confirmation.
10. Press `Ctrl + F` to search inside the transcript.
11. Use the audio player to play, pause, seek, change speed, or control volume when an audio file is available.
12. If a segment shows a speaker badge, click it to assign the whole speaker group to a `Speaker Profile`, reveal additional global profiles, or restore that group to its anonymous label.
13. Open `Speaker Review` from the transcript header when you want a concentrated pass before export. You can filter by `Needs review`, `Suggestions`, `Anonymous`, `Identified`, `Reviewed`, or `All`, preview the first segments in each group, jump to the first matching segment, confirm the current label, apply a candidate profile, assign another profile, or reset a group to anonymous.
14. Open `Version Snapshots` from the transcript header when the transcript is a saved non-draft project item. You can compare an earlier snapshot with the current transcript, restore selected changed rows, or revert the whole transcript.

### Result

- Transcript text remains editable segment by segment; anticipation carets indicate streaming token predictions during live transcription.
- Playback and transcript navigation remain aligned through timestamps.
- Speaker corrections apply to every segment in the same speaker group.
- Restoring from a version snapshot saves the current transcript first, so rollback remains reversible.

### Notes

- The editor toolbar only appears while a segment is actively being edited.
- The toolbar supports `Undo`, `Redo`, `Bold`, `Italic`, `Underline`, `Strikethrough`, and segment splitting.
- Search can jump between matching segments without leaving the editor.
- `Speaker Review` appears with the transcript tools when there are transcript segments. If the transcript has no speaker metadata yet, the review list can be empty.
- `Speaker Profiles` are created in `Settings > Vocabulary`; project settings can choose which profiles are active for that project. Profiles help with candidates and automatic matching, but you can still confirm, reassign, or reset labels manually.
- `Version Snapshots` only appears for saved project items that are not drafts or the temporary `current` transcript. Snapshots are saved before bulk rewrites such as `LLM Polish`, `Translate`, `Re-transcribe`, and before a restore operation.

## 8. LLM Polish, Translation, And Summary

Sona's LLM features are optional. Local transcription works without them, but `LLM Polish`, `Translate`, and `AI Summary` require setup in `Settings > LLM Service`.

### Preconditions

- You already have transcript segments.
- You configured the feature you want to use in `Settings > LLM Service`.

### LLM Service Setup

1. Open `Settings > LLM Service`.
2. In `Feature Models`, choose the model for `Polish Model`, `Translation Model`, and `Summary Model`.
3. In `Provider Credentials`, open the provider you want to use and fill in its connection details such as `Base URL`, `API Key`, `Endpoint`, `Deployment Name`, or provider-specific fields.
4. If the selected model supports it, enable `Reasoning Mode` and choose a `Reasoning Level`.
5. Click `Test Connection` after entering credentials.
6. Return to the main editor after the required feature model is assigned.

### Steps For `LLM Polish`

1. Make sure `Polish Model` is assigned in `Settings > LLM Service`.
2. Click the `LLM Polish` button.
3. Choose the action you need:
   `LLM Polish`, `Re-transcribe`, `Undo`, `Redo`, or `Advanced Settings`.
4. Open `Advanced Settings` if you want to manage `Auto-Polish`, `Auto-Polish Frequency`, `Keywords`, directive `Polish Modes` (`Clean & Readable`, `Verbatim Strict`, `Formal Written`), and `Custom Context`.

### Steps For `Translate`

1. Make sure `Translation Model` is assigned in `Settings > LLM Service`.
2. Click the `Translate` button.
3. Choose the target language.
4. Click `Start Translation` or `Retranslate`.
5. Bilingual translation display is enabled by default once translated. Use `Show Translations` or `Hide Translations` to toggle the view, and double-click any translated segment directly in the editor to make inline adjustments.

### Steps For `AI Summary`

1. Make sure `AI Summary` is enabled and `Summary Model` is assigned in `Settings > LLM Service`.
2. Open any transcript that already has segments.
3. Open the summary editor from the transcript surface.
4. Switch between `General`, `Meeting`, or `Lecture` if you want the next generation to use a different summary template.
5. Click `Generate` to create the current summary, or `Regenerate` to replace it later.
6. Edit the summary directly whenever you want to adjust wording. Sona auto-saves when focus leaves the editor.
7. Click `Copy` when you want to reuse the summary elsewhere.

### Result

- `LLM Polish` updates transcript text in place.
- `Translate` stores translation text per segment and can display it under the original text.
- `AI Summary` keeps one current summary record beside the transcript without changing the original text.
- For saved non-draft transcripts, bulk rewrites create `Version Snapshots` that can be reviewed later from the editor.

### Notes

- `Polish Model`, `Translation Model`, and `Summary Model` are configured separately. One provider can serve all three, or you can split them.
- Translation can use dedicated translation providers such as `Google Translate (Free)` or `Google Translate (API)`, but `LLM Polish` needs an LLM-capable provider and model.
- `AI Summary` also needs an LLM-capable provider and model; the Google Translate providers are not supported for summaries.
- You can turn `AI Summary` off in `Settings > LLM Service`. This hides the panel and prevents new summaries from being generated, but existing summary sidecar data is kept.
- If `AI Summary` is not fully configured yet, you can still open the summary editor and write or revise the text manually.
- Sona keeps one current summary record per transcript. Changing templates changes the next generation target or project default; it does not create a separate saved summary for every template.
- Translation supports over 130 target languages, including `Chinese (Simplified)`, `Chinese (Traditional)`, `English`, `Japanese`, `Korean`, `French`, `German`, `Spanish`, and more.
- `Re-transcribe` is only available when the current transcript came from a saved project item.
- Summary output is editable in the editor. You can revise it directly, let Sona auto-save it, and use the panel's copy button when you need it elsewhere.
- If a polish, translation, or re-transcription pass changes more than you wanted, use `Version Snapshots` from the transcript header to restore selected changed rows or revert the whole transcript.

## 9. Export Transcript

Export is available when the transcript contains at least one segment.

### Preconditions

- You have transcript content in the editor.

### Steps

1. Click the `Export` button in the header.
2. In the `Export Transcript` modal, enter a `Filename`.
3. Choose an `Export Directory`.
4. Pick an output format:
   `SubRip (.srt)`, `WebVTT (.vtt)`, `JSON (.json)`, `Plain Text (.txt)`, or `Markdown (.md)`.
5. Choose an export mode:
   `Original`, `Translation`, or `Bilingual`.
6. Click `Export`.

### Result

- Sona writes the transcript to the selected path and format.
- If translations exist, you can export translated-only or bilingual output.

### Notes

- `Translation` and `Bilingual` modes are only available when at least one segment contains translation text.
- `Original` mode is always available.
- If speaker labels matter for your exported text or review process, run `Speaker Review` before exporting so suggested and anonymous groups are checked first.

## 10. Project Center, Pipelines, And Inbox

Use `Project Center` when you want to organize saved recordings and imports without leaving the main editing surface.

### What Each Scope Means

- `Project Center`: Manage all custom projects and switch the active project anytime from the top bar dropdown.
- `Inbox`: Hold recordings and imports that are not assigned to a specific project yet.
- `All Items`: Cross-project overview of everything saved in `Inbox` and every project.
- `Trash`: Store soft-deleted recordings and imports, supporting restoration or permanent erasure.

### Steps

1. Open the `Projects` tab.
2. Use the left rail to switch between `All Items`, `Inbox`, and any named project.
3. Click `New Project` when you want a dedicated space for a client, course, meeting series, or other recurring work.
4. Enter the project name and optional description, then create it. New projects start without a custom icon.
5. Open a project when you want new recordings or imports to stay attached to that project.
6. Use the project header buttons to start `Live Record` or open `Batch Import` while keeping the current project context.
7. Click any saved item to open it in the built-in detail pane and continue editing without leaving `Project Center`.
8. Right-click a project for `Open` or `Project Settings`, and right-click a saved item for `Open`, `Rename`, or `Delete`. The keyboard context-menu key or `Shift + F10` opens the same actions for the focused row.
9. Use search, filters, sort, and `List View` / `Grid View` / `Table View` to narrow the current scope.
10. Turn on selection mode if you want to move items between `Inbox` and projects, or delete several items at once.

### Project Settings And Processing Pipelines

Each project owns a dedicated automated processing pipeline:

1. Open a project, then click `Project Settings`.
2. Customize the project name, description, icon (system icons or custom emoji), and theme color.
3. Configure project pipeline defaults:
   - `Default Summary Template`: Specify the default template for newly generated summaries (General, Meeting, Lecture, or Custom).
   - `Default Translation Language`: Specify the target translation language for the project.
   - `Default Polish Mode` & `Default Polish Context`: Choose directive polish modes (Clean, Verbatim, Formal) and domain context notes.
   - `Export Filename Prefix`: Automatically prepend a project prefix when exporting files.
4. Bind dedicated rule sets:
   - Toggle the project's `Text Replacement` rule set independently.
   - Toggle the project's `Hotwords` vocabulary independently.
   - Toggle the project's `Polish Keywords` rule set independently.
   - Select project-specific `Speaker Profiles`.
5. Click `Save` to keep changes, or `Delete Project` to move items back to `Inbox` or soft-delete them to `Trash`.

### Result

- `Project Center` becomes the main place to organize saved content while keeping the editor close at hand.
- Project-specific defaults apply whenever that project is active.
- New work created from inside a project keeps that project context unless you move it later.

### Notes

- `All Items` is for browsing across saved content. It does not replace the current project's defaults.
- `Inbox` is the default landing place for new recordings and imports when you are not working inside a project.
- The active live recording session can already appear here as a `Draft` item while capture is still running. When you stop recording, that same item becomes the finished saved entry.
- Project icons support system icons, recommended emoji, and custom emoji.
- Saved recordings and imports also support title and icon changes through their own rename flow, but that is separate from `Project Settings`.
- If you assign a global speaker profile from inside a project transcript, Sona can add that profile to the current project's enabled speaker profiles so future work in the same project can use it as a candidate.
- If you switch away from a project while its settings drawer has unsaved changes, Sona asks whether to discard those edits first.

## 11. Export And Settings

Use `Export` when you are ready to write files out of Sona, and use `Settings` to manage app-wide defaults. If you want to reopen or organize saved work, return to `Projects` instead of looking for a separate saved-items surface.

### Export Reminder

- Use the `Export` button in the header when the transcript is ready.
- Section `9. Export Transcript` above lists the formats and modes Sona currently supports.

### Settings Areas To Review
Sona provides 11 structured settings areas organized into four groups (`General`, `Audio & Recognition`, `AI Services`, and `Data & Integration`), and features a client-side search bar at the top of the modal for instant cross-tab filtering and navigation (standalone services such as `Live Subtitles`, `Voice Typing`, `Automation`, `API Server`, and `MCP Agents` now live in the `Tools` workbench, with legacy settings links showing a migration notice that links there):

- `Settings > General`
  theme, app language, modern system font stacks (`System Default`, `Sans Serif`, `Rounded Sans`, `Serif`, `Monospace`), tray behavior, update checks, plus `Diagnostics` and `Backup & Restore`
- `Settings > Dashboard`
  global content overview, speaker coverage, and LLM usage trends
- `Settings > Shortcuts`
  live recording, playback, search, project navigation, and editor shortcuts
- `Settings > About`
  version metadata, build channel indicator (`dev`, `ci`, `nightly`, `stable`), licenses, logs, and debug tools
- `Settings > Input Device`
  microphone selection, system audio selection, microphone boost, `Keep Microphone Active`, mute during recording, and FFmpeg decoder toggle / custom FFmpeg executable path
- `Settings > Model Settings`
  `Live Record Model`, `Batch Import Model`, CTC forced alignment, diarization sensitivity, `Batch VAD Segmentation`, `VAD Buffer Size`, and the shared model download manager with resumable downloads and live transfer speeds (active downloads also appear in the header `Message Center`)
- `Settings > Vocabulary`
  organized into three sub-tabs: `Recognition & Correction` (Unified Dictionary with visual and YAML modes, hotwords, and text replacement), `AI Prompts & Templates` (polish, translation, and summary prompt presets/templates), and `Speaker Profiles` (voiceprint profiles and audio samples)
- `Settings > LLM Service`
  feature model bindings (`Polish Model`, `Translation Model`, `Summary Model`), local offline GGUF models via llama.cpp, local ONNX NMT, cloud LLM providers, reasoning options, and provider credentials
- `Settings > Data & Storage`
  storage paths, disk usage analysis, audio retention cleanup policies, and WebView cache cleanup
- `Settings > Cloud Sync`
  End-to-End Encrypted (E2EE) cross-device vault supporting WebDAV and S3-compatible object storage (AWS S3, Cloudflare R2, MinIO, etc.), Vault ID pairing, master password, emergency recovery keys, sync scopes, and the conflict center
- `Settings > Network`
  client-wide network proxy (follow system, direct, custom HTTP/HTTPS/SOCKS5, or environment-based), separate GitHub and Hugging Face download mirrors (the GitHub mirror also covers update checks and package downloads), metered-network download policy, and a connection test

### `Voice Typing`

- `Voice Typing` is useful when you want to dictate directly into chat apps, documents, forms, or other applications.
- Open `Tools > Voice Typing`, turn on `Voice Typing`, choose a global shortcut, and pick either `Push to Talk (Hold)` or `Toggle (Press once)`.
- `Push to Talk (Hold)` is better for short bursts. `Toggle (Press once)` is better for longer dictation sessions.
- `Voice Typing` depends on the same offline live transcription setup, so you also need a working `Live Record Model`, any required `VAD` model, and an available input device.
- The same panel also shows whether the current blocker is the shortcut, model, VAD, input device, or background warm-up state.
- `Settings > Input Device > Keep Microphone Active` is off by default. Turn it on if you want lower voice typing latency by leaving the microphone warm while idle; leave it off if you prefer Sona to release the microphone whenever you are not recording, dictating, or previewing input.

### Cloud Sync (End-to-End Encrypted)

Sona features a dedicated multi-device sync architecture designed around privacy:

1. **End-to-End Encryption (E2EE)**: All transcripts, summaries, project hierarchies, vocabularies, and settings are encrypted locally before leaving your device. Remote WebDAV servers or S3-compatible object storage buckets only store encrypted ciphertext.
2. **Master Password & Emergency Recovery**:
   - `Master Password`: The primary secret used to encrypt and decrypt your sync vault.
   - `Emergency Recovery Key`: Generated when creating a new vault. If you forget your master password, use this key to unlock and reset your credentials. The recovery key is never stored in plaintext on any server.
3. **Multi-Device Pairing (Vault ID & Token Export/Import)**: Initializing a vault generates a unique hex identifier. Enter this Vault ID, storage endpoint, and master password—or import a desktop pairing token—on other desktop or Android devices to pair them.
4. **Sync Scope Presets**:
   - `Content`: Transcripts, summaries, and project groupings.
   - `Standard`: Content + speaker profiles + hotwords + prompt/summary templates + app settings.
   - `Full`: Entire project state + automation rules and execution logs.
5. **Conflict Center**: When multiple devices edit concurrently offline, Sona detects revision divergence and provides side-by-side comparison in `Settings > Cloud Sync > Conflict Center`, letting you keep current, adopt conflicting, or keep both copies.
6. **Sync Header Pill**: Indicates real-time sync state (Ready, Syncing, Locked, Error) in the top bar with one-click access to sync settings.
7. **Audio Stays Local**: Audio recordings remain strictly on the recording machine and are never uploaded to the cloud, guaranteeing voiceprint privacy and saving bandwidth.
8. **Legacy WebDAV Backup Archive**: A compatibility entry point at the bottom of the page allows one-time imports of legacy full backups; Sona no longer creates new remote full-package backups.

### Data & Storage

Manage disk consumption in `Settings > Data & Storage`:

- **Directory Overview**: View and inspect paths for application data, offline models, and temporary caches with quick links to system file explorers.
- **Audio Retention Policy**: Configure automatic retention periods for recorded audio files (`Keep Forever`, `Delete Immediately`, `7 days`, `30 days`, `90 days`, `180 days`, `365 days`). When expired, raw audio is purged while text transcripts and summaries are preserved.
- **WebView Cache Cleanup**: Clear internal WebView cache and storage with a single click.

To configure FFmpeg decoding or specify a custom FFmpeg executable path for proprietary containers, go to `Settings > Input Device`.

### Message Center And Cancellation

The header `Message Center` acts as the operational hub for global background tasks:

- View active batch transcription, automation, LLM, recovery, and update queue progress in real time.
- Cancel running batch imports or automation runs instantly without corrupting completed records.
- Use the clear dropdown menu to quickly `Clear Completed` or `Clear All` task entries.
- Recover or discard interrupted tasks when resuming an abnormal app shutdown.

### Diagnostics And Backup

- In `Settings > General`, use `Diagnostics` to inspect the local transcription chain, runtime readiness, and packaging environment.
- In the same page, use `Backup & Restore` to export or import lightweight `.sonabackup` archives containing config, project data, summaries, automation rules, and LLM usage statistics (excluding raw audio).

### Notes

- In `Settings > Vocabulary`, `Hotwords` are entered one per line. Hotwords apply to sherpa-onnx Transducer and Qwen3-ASR models and to the llama.cpp presets (Qwen3-ASR). Weighted entries such as `Term :2.0` apply to sherpa-onnx Transducer models only.
- In `Settings > Vocabulary`, `Text Replacement` can fix repeated terminology or spelling after transcription.
- In `Settings > Vocabulary`, `Speaker Profiles` store local reference samples for known speakers. A profile can be `Ready`, `Limited`, or `Not ready` depending on usable sample count and duration; these states guide matching confidence, not whether you can manually assign the profile.

## 12. FAQ And Troubleshooting

### Sona keeps asking me to finish setup

- Open the onboarding banner and complete the model and microphone steps.
- If you skipped setup earlier, make sure both `Live Record Model` and `Batch Import Model` are configured in `Settings > Model Settings`.
- If you hid the reminder banner, reopen setup manually from the banner flow or settings-related entry points when Sona prompts again.

### `Live Record` does not start

- Check microphone permission in your operating system.
- Confirm a `Live Record Model` is configured.
- Make sure the input source is correct: `Microphone` or `Desktop Audio`.

### `Batch Import` does not start

- Make sure a `Batch Import Model` is configured.
- Confirm the file extension is supported.
- If Sona reports an unsupported format, convert the file first and try again.

### `LLM Polish` or `Translate` is disabled or fails

- Confirm `Settings > LLM Service` has the correct provider credentials.
- Make sure the feature itself has a model assigned: `Polish Model` for polishing, `Translation Model` for translation.
- Use `Test Connection` before retrying.
- If you use a custom endpoint or local service such as `Ollama`, verify that service first.

### I cannot find `Auto-Polish`

- Use `LLM Polish > Advanced Settings` for `Auto-Polish`, frequency, keywords, directive `Polish Modes` (`Clean & Readable`, `Verbatim Strict`, `Formal Written`), and custom context.

### Export only shows `Original`

- `Translation` and `Bilingual` only appear when the transcript already contains translation text.

### `Speaker Review` is empty or has no candidates

- `Speaker Review` groups existing speaker metadata. If the transcript was created without speaker attribution, there may be nothing to review.
- Candidate suggestions depend on `Speaker Profiles` in `Settings > Vocabulary`, imported reference samples, and the profiles enabled for the current project.
- You can still click a visible speaker badge in the editor and assign a profile manually when speaker labels are present.

### I cannot find `Version Snapshots`

- `Version Snapshots` only appears for saved project items that already contain transcript segments.
- It is hidden for the temporary `current` transcript and for live recording drafts that are still in progress.
- Snapshots are created before bulk rewrite operations such as `LLM Polish`, `Translate`, `Re-transcribe`, and before restoring from another snapshot.

### A restored backup opens text but no audio playback

- Backup archives are intentionally lightweight. They include config, project data, light history transcripts and summaries, automation state, and dashboard LLM usage.
- Original audio files are not included, so restored entries may reopen for reading and editing but lack playback until the source audio is available through another path.

### Why do new items appear in `Inbox` first

- `Inbox` is the default holding area for recordings and imports that are not assigned to a project yet.
- Open a specific project before starting `Live Record` or `Batch Import` if you want new items to stay in that project automatically.
- You can also move saved items later from `Inbox` into a project from `Projects`.

### What happens when I delete a project

- Deleting a project does not delete the recordings or imports inside it. Sona prompts you to either move items back to `Inbox` (keeping them accessible in Project Center) or move them to `Trash` (soft-deleted for review).

### Why do I see a `Draft` item while I am still recording

- During an active live recording, Sona can create a visible `Draft` item so the session already has a saved place in `Projects`.
- When you stop recording, Sona completes that same item instead of creating a second saved copy.
- Treat the draft as the live session while capture is still running; the finished transcript becomes available from the same entry.

### `Live Caption` does not appear

- Go back to the `Live Record` page and make sure `Live Caption` is turned on there. `Tools > Live Subtitles` controls the window behavior, appearance, and overlay toggle.
- If you only want floating system-audio subtitles, you do not need to start recording first. Turning on `Live Caption` is enough.
- `Live Caption` depends on the same offline live transcription setup, so make sure a `Live Record Model` is configured.

### Voice Typing does not work

- Turn on `Voice Typing` in `Tools > Voice Typing`.
- Confirm the panel shows the shortcut, model, VAD, input device, and readiness state you expect.
- Make sure a live transcription model is configured, because Voice Typing depends on the same offline transcription setup.

### Where do I recover interrupted batch or automation work

- Open the header notification center if Sona reports pending recovery items.
- Use `Recovery Center` to resume or discard interrupted batch and automation work.
- If you were looking for diagnostics or backup instead, go to `Settings > General`.

### Playback controls are missing

- The audio player only appears when the current transcript has an audio source available, such as a saved recording or processed file.

### What if I forget my Master Password for Cloud Sync (E2EE)?

- If you saved your `Emergency Recovery Key` when creating the sync vault, select `Reset with Recovery Key` on the unlock prompt, paste the key, and set a new master password.
- If both the master password and emergency recovery key are lost, remote data cannot be decrypted. You will need to disconnect the device and initialize a fresh vault.

### Does Cloud Sync upload my audio recordings to the cloud?

- No. Sona is designed as a privacy-first local tool. Audio recordings contain sensitive voiceprint data and require significant storage.
- Cloud Sync encrypts and synchronizes only lightweight text transcripts, summaries, project hierarchies, vocabularies, and settings. Raw audio files remain strictly on the device where they were captured.

### Why does Cloud Sync show a conflict?

- A conflict occurs when two devices edit the same transcript, project, or vocabulary set while offline or before sync completes.
- Open `Settings > Cloud Sync > Conflict Center` to view the differences side by side. You can keep the current local version, adopt the remote version, or keep both copies.

### How do I recover an accidentally deleted transcript?

- Open `Trash` from the `Projects` left rail.
- Locate the deleted transcript, right-click, and select `Restore`. The item returns to its original project or to `Inbox`.
- Items are only permanently erased when you choose `Delete permanently` or `Empty Trash`.

### Can I cancel an in-progress batch transcription job?

- Yes. Open the header `Message Center` and click the stop/cancel icon next to the running batch job. Sona safely halts processing at the current stage; previously completed files in the batch remain saved.

### What if media import fails or reports a missing decoder?

- Ensure the file is not corrupted and uses a standard media container.
- If decoding proprietary or unusual audio/video formats fails, enable FFmpeg decoding and install FFmpeg or specify a custom FFmpeg binary path under `Settings > Input Device`.

### I want to build or develop Sona

- Use the [development guide](development.md) for source builds and development commands.

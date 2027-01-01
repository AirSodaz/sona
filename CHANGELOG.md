# Changelog

User-facing changes for Sona. Track upcoming changes under the top `## [<X.Y.Z>]` section matching the repository version (no manual dates). Before tagging a release, run `pnpm run changelog:draft -- --version <X.Y.Z>` to review commits from git history; release dates are published in release manifests by CI.

## [0.10.15]

## [0.10.14]

### Features

- **desktop:** use server-ordered Media Server libraries/items, add on-demand `.part2`/`.part3` movie parts detection, and redesign pagination with cross-page selection and page jump (#645)
- **desktop:** unify `46px` opaque floating islands and checkboxes, add "Select Missing Subtitles" in Media Server Assistant, and polish Projects views with a sticky table header (#644)
- **desktop:** unify batch ASR, auxiliary, LLM, and translation models under shared VRAM release policies with a Local Model & Memory Management modal and live ASR residency toggle (#643)
- **desktop:** redesign Statistics (formerly Dashboard) as a compact Projects modal with project/Inbox scoping, time-range filters, extended token metrics, and per-project LLM usage tracking (#642)
- **desktop:** refine micro-animations for modals, popovers, menus, collapsibles, and controls with `prefers-reduced-motion` support, and polish dropdown menus with checkmarks, fixed search, group search, localization, and Export mode select (#640, #641)
- **desktop:** localize and expand the macOS menu bar across all five languages with `File` (New Recording / Import), `Edit`, `View` (mode switches / Live Caption), `Window`, and `Help` entries, bundle localization metadata, and aligned Japanese tray update/quit labels (#639)
- **android:** redesign project settings sheet and add 2D HSV color palette (#636)
- **android:** unify record detail transitions with settings and cover mobile dock on sub-pages (#636)
- **desktop:** read the MIT license and updated Third-Party Notices offline in Settings → About (#635)
- **desktop:** keep the current settings page title visible in a translucent header as you scroll (#635)

### Fixes

- **media-server:** unify legacy Emby client (fix stream/refresh 404s) and clear stale items on sort change (#645)
- **desktop:** fix Media Server Assistant bar offset, checkbox dark-mode and uncheck flicker, button visual weight and `SplitButton` seams, and Projects table header scrollbar alignment (#644)
- **desktop:** stretch sync pairing credentials to full width and prevent double modal backdrop darkening on nested close (#640)
- **desktop:** dismiss open popovers and dropdowns when clicking the title bar on macOS and Linux, and keep Settings open when pressing Escape during shortcut recording or manual shortcut editing (#638)
- **sync:** fix stale Android syncing state, unify single-queue scheduling across Android and desktop, and harden retry backoff and timeouts (#637)
- **media-server:** support 302 direct stream probing, audio track mapping, cancellable resolution, and harden redirects and Emby-compatible queries (#632)
- **transcription:** improve batch progress, subtitle splitting/timing, stream retry/resume reliability, and cancellation handling (#632)
- **translation:** recheck cooldown after waiting, avoid double retries, enforce timeouts, and refine error mapping (#632)

### Performance

- **media-server:** cache admin user ID, parallelize connection check, debounce search only, refresh metadata asynchronously, and memoize season groups (#645)
- **transcription:** speed up subtitle splitting, bound alignment memory, and offload Sherpa blocking work (#632)

## [0.10.13]

### Features

- **models:** add Hy-MT3 1.8B/7B, Qwen3.5 2B/9B, and MiniCPM5 2B local presets with mirrors, brand icons, and grouped card metadata (#630)
- **models:** add native ORT FireRedVAD, FireRedPunc, and 47-lang punctuation engines, expand sherpa-onnx 2.0.4 ASR catalog (FireRedASR2 CTC, Rumble-2-Flash, Parakeet Ultra/Redux/Unified, Haas-ja v1.5, Moonshine variants), merge Canary family, and add Android catalog grouping with custom VAD/punctuation management (#628)
- **ui:** polish release notes (localized headings and scope badges), Android sync/settings bottom sheets, About brand icon, tab reselect scroll-to-top, and tactile haptics across desktop and android (#627)
- **history:** render Markdown summaries (with GFM tables and edit toggle) and redesign version snapshots as post-action milestones across desktop and android (#626)
- **android:** modernize app updater with background download service, auto-download, offline staged recovery, and in-app release notes (#625)
- **sync:** add encrypted cross-device voiceprint sample sync across desktop and android (#624)
- **history:** improve transcript snapshots, manual checkpoints, and inline/split diff view (#623)
- **desktop:** add CHANGELOG.md pipeline and in-app Release Notes modal (#622)
- **desktop:** stream updates, add cancellation, recovery, tray sync, and redesign about card (#622)
- **desktop:** unify update notifications, defer installer, and add auto-download (#622)
- **android:** add local speaker diarization and voiceprint support (#618)
- **retranscribe:** redesign re-transcription across desktop and android (#617, #631)

### Fixes

- **android:** add manual light/dark app icon switcher, `SonaSnapSheet` predictive back, and 90% sub-page back scale (#629)
- **backup:** use POSIX USTAR tar headers so long initial snapshot paths export cleanly (#624)
- **desktop:** unify modal backdrop ownership, radius, and z-index tokens (#620)
- **desktop:** disable edge overscroll bounce and tab fade animations (#619)

## [0.10.12]

### Features

- **android:** align history audio cleanup with desktop and harden cleanup concurrency (#615)

### Fixes

- **downloads:** throttle progress IPC, add max-3 queue, and harden cancellation (#614)

## [0.10.11]

### Features

- **network:** switch GitHub mirror to gh-proxy.org and expand ModelScope mirrors (#613)
- **android:** switch to Lucide line icons, add prism empty state, and redesign diagnostics (#605)
- **android:** align settings, option sheets, and fluid navigation dock with prism_ui (#604)
- **android:** unify bottom sheet tags and prism_ui snap expansion (#601)
- **desktop:** redesign API server status grid and Media Server assistant UI (#599)
- **android:** redesign local speech models UI and download manager (#597)
- **desktop:** enhance native Windows titlebar hit-testing and Linux system menu (#596)
- **desktop:** replace font presets with fixed modern system font stacks (#595)
- **desktop:** block text selection on UI chrome and whitelist content areas (#594)
- **desktop:** integrate cross-platform title bar and modernize sync header button (#516)
- **desktop:** improve transcript editor UX, shortcuts, search replace, and undo (#593)

### Fixes

- **desktop:** transparent project icon background and default MCP off (#612)
- **desktop:** restore home tab labels to 新建 and 工具箱 (#611)
- **desktop:** enable AVX-VNNI for ggml's Alder Lake target on clang-cl (#610)
- **llama-cpp:** isolate GPU discovery and preserve CPU fallback (#609)
- **desktop:** unify model download management across onboarding, settings, and backend (#603)
- **desktop:** vertically center macOS traffic lights in integrated titlebar (#602)
- **desktop:** polish titlebar menu dismiss, modal backdrop click, and sync dot (#598)

## [0.10.10]

### Features

- **desktop:** unify streaming polish and translation scheduling (#590)
- **android:** add speaker review and batch missing summaries (#588)
- **android:** add library export, AI workspace edits, and audio cleanup (#587)
- **android:** snapshot diff restore, atomic commits, multi-import, and project context (#585)
- **history:** retain processed audio with bounded background I/O (#566)
- **desktop:** unify translation picker and batch streaming (#564)

### Fixes

- **desktop:** prevent project center filter button from wrapping (#586)
- **recording:** discard empty recording results across clients (#565)

### Performance

- **sync:** stream ordered checkpoint compression and replay paged checkpoints atomically (#584)
- **backup:** transport immutable JSON documents and preflighted restore plan (#583)
- **history:** stream workspace search matching and combine count/page scans (#582)
- **sync:** optimize outbox ordering, scoped filtering, pull coalescing, and replay indexes (#581)
- **backup:** stream history export/restore in order and compact archive JSON (#580)
- **sync:** batch transcript edits, bound version scans, and stream baseline seeding (#579)
- **llm,desktop:** bound prompt search, emit translation deltas, and move transcript pages (#578)
- **transcription,asr:** borrow alignment slices, text units, and token storage (#577)
- **sqlite,history:** skip out-of-scope sync, index outbox compaction, and decode typed rows (#576)
- **asr:** plan batch segments as ranges and split long spans iteratively (#575)
- **audio,sherpa:** bound slice decoding and assemble offline PCM snapshots in one pass (#574)
- **vad:** use contiguous FFT stages and fused five-frame FSMN normalization (#573)
- **onnx-nmt:** add incremental CPU KV-cache decoder and borrow logits (#572)
- **onnx:** optimize NMT last-step projection and FSMN batch tensor (#571)
- **backend:** optimize transcript diff, timing moves, and ONNX NMT hot paths (#568)
- **desktop:** lazy-load window roots, dedupe aux state, and speed up script tests (#567)

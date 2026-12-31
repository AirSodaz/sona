# Agent repository map

Use the [root task index](../AGENTS.md#find-the-task) to choose a section. Read the entry point and its direct collaborators first. Links below point to source files or directories, with symbols supplied where they narrow the search.

## Desktop client

The client lives in [platforms/desktop/frontend/](../platforms/desktop/frontend/). It uses React, Zustand, typed native gateways, and injectable platform drivers. A parallel GPUI refactor host lives in [platforms/desktop-gpui/](../platforms/desktop-gpui/) (`sona-desktop-gpui`, entry at [main.rs](../platforms/desktop-gpui/src/main.rs), [lib.rs](../platforms/desktop-gpui/src/lib.rs), and [REFACTORING_PLAN.md](../platforms/desktop-gpui/REFACTORING_PLAN.md)) alongside the shared UI-agnostic runtime in [platforms/desktop-runtime/](../platforms/desktop-runtime/) (`sona-desktop-runtime`) and [adapters/media_server/](../adapters/media_server/) (`sona-media-server`) so the Tauri client stays working for side-by-side comparison.

| Task | Entry point and next files |
| --- | --- |
| Window startup and bundle boundaries | [main.tsx](../platforms/desktop/frontend/src/main.tsx) chooses lazy roots for the main, caption, and voice-typing windows. [App.tsx](../platforms/desktop/frontend/src/App.tsx) coordinates the main application. |
| Initialization and restored state | [useAppInitialization.ts](../platforms/desktop/frontend/src/hooks/useAppInitialization.ts), then [startup/](../platforms/desktop/frontend/src/services/startup/). |
| Workspace views | [CreateWorkspacePanel.tsx](../platforms/desktop/frontend/src/components/CreateWorkspacePanel.tsx), [ProjectsView.tsx](../platforms/desktop/frontend/src/components/ProjectsView.tsx) (with [DashboardModal.tsx](../platforms/desktop/frontend/src/components/projects/dashboard/DashboardModal.tsx)), [ToolsView.tsx](../platforms/desktop/frontend/src/components/tools/ToolsView.tsx). |
| Transcript editing and rendering | [TranscriptWorkbench.tsx](../platforms/desktop/frontend/src/components/transcript/TranscriptWorkbench.tsx), then [SegmentItem.tsx](../platforms/desktop/frontend/src/components/transcript/SegmentItem.tsx), [SegmentTokens.tsx](../platforms/desktop/frontend/src/components/transcript/SegmentTokens.tsx), and [TranscriptEditor.tsx](../platforms/desktop/frontend/src/components/transcript/TranscriptEditor.tsx). |
| Transcript state ownership | [transcriptCoordinator.ts](../platforms/desktop/frontend/src/stores/transcriptCoordinator.ts) coordinates [session](../platforms/desktop/frontend/src/stores/transcriptSessionStore.ts), [runtime](../platforms/desktop/frontend/src/stores/transcriptRuntimeStore.ts), [playback](../platforms/desktop/frontend/src/stores/transcriptPlaybackStore.ts), and [sidecar](../platforms/desktop/frontend/src/stores/transcriptSidecarStore.ts) stores. [transcriptStore.ts](../platforms/desktop/frontend/src/stores/transcriptStore.ts) exposes the composite interface. |
| Caption and voice-typing windows | [CaptionWindow.tsx](../platforms/desktop/frontend/src/components/CaptionWindow.tsx), [VoiceTypingOverlay.tsx](../platforms/desktop/frontend/src/components/VoiceTypingOverlay.tsx), [auxWindowController.ts](../platforms/desktop/frontend/src/services/auxWindowController.ts), and [auxWindowStateService.ts](../platforms/desktop/frontend/src/services/auxWindowStateService.ts). Session behavior lives in [captionSessionRuntime.ts](../platforms/desktop/frontend/src/services/captionSessionRuntime.ts) and [voiceTyping/](../platforms/desktop/frontend/src/services/voiceTyping/). |
| LLM prompt budgets | [planning.rs](../core/src/llm/tasks/planning.rs) plans maximal prefixes for [shared LLM tasks](../application/src/llm/tasks/service.rs) and [UniFFI](../platforms/uniffi/src/llm_bridge.rs). Prompt builders must grow monotonically. `measure_prompt_planning` in [llm_tasks.rs](../core/tests/llm_tasks.rs) excludes inference. |
| Transcript LLM jobs | [jobs.rs](../platforms/desktop/src/integrations/llm/jobs.rs) emits updates through [llmTaskEvents.ts](../platforms/desktop/frontend/src/services/llmTaskEvents.ts). [Translation](../platforms/desktop/frontend/src/services/translationService.ts) and [polish](../platforms/desktop/frontend/src/services/polishService.ts) patch completed IDs in the preview. Both final results contain the complete transcript. |
| Autosave and snapshots | [useAutoSaveTranscript.ts](../platforms/desktop/frontend/src/hooks/useAutoSaveTranscript.ts), [transcriptAutoSaveRuntime.ts](../platforms/desktop/frontend/src/services/transcriptAutoSaveRuntime.ts), and [transcriptSnapshotService.ts](../platforms/desktop/frontend/src/services/transcriptSnapshotService.ts). |
| Settings loading | [settingsLoaders.ts](../platforms/desktop/frontend/src/components/settings/settingsLoaders.ts), [configStore.ts](../platforms/desktop/frontend/src/stores/configStore.ts). |
| App updates and release notes | [appUpdaterStore.ts](../platforms/desktop/frontend/src/stores/appUpdaterStore.ts), [updateMetadataStorage.ts](../platforms/desktop/frontend/src/utils/updateMetadataStorage.ts), [ReleaseNotesModal.tsx](../platforms/desktop/frontend/src/components/ReleaseNotesModal.tsx), [ReleaseNotesContent.tsx](../platforms/desktop/frontend/src/components/ReleaseNotesContent.tsx). Changelog drafting and CI extraction live in [changelog.js](../scripts/changelog.js) and [CHANGELOG.md](../CHANGELOG.md). |
| Project and batch orchestration | [projectPipeline.ts](../platforms/desktop/frontend/src/services/projectPipeline.ts), [pipeline/](../platforms/desktop/frontend/src/services/pipeline/), [batch/](../platforms/desktop/frontend/src/services/batch/), and [batchQueueStore.ts](../platforms/desktop/frontend/src/stores/batchQueueStore.ts). |
| Streaming polish and translation | [streamingPostProcessingScheduler.ts](../platforms/desktop/frontend/src/services/pipeline/streamingPostProcessingScheduler.ts) runs final segments through polish before translation. [batchItemProcessor.ts](../platforms/desktop/frontend/src/services/batch/batchItemProcessor.ts) and [recordingStream.ts](../platforms/desktop/frontend/src/services/recordingStream.ts) own task-local state; [useAudioRecorder.ts](../platforms/desktop/frontend/src/hooks/useAudioRecorder.ts) drains recording work before summary/export. Auto-polish recordings opt out of native translation per subscription. |

Native calls flow through domain gateways in [services/tauri/](../platforms/desktop/frontend/src/services/tauri/), with command names in [commands.ts](../platforms/desktop/frontend/src/services/tauri/commands.ts), types in [contracts.ts](../platforms/desktop/frontend/src/services/tauri/contracts.ts), invocation in [invoke.ts](../platforms/desktop/frontend/src/services/tauri/invoke.ts), and event contracts in [events.ts](../platforms/desktop/frontend/src/services/tauri/events.ts). Native plugin wrappers live in [services/tauri/platform/](../platforms/desktop/frontend/src/services/tauri/platform/).

The injectable transport and platform ports are selected by [platform/context.ts](../platforms/desktop/frontend/src/platform/context.ts). Implementations live under [platform/drivers/](../platforms/desktop/frontend/src/platform/drivers/) for Tauri, web, and mock execution. Follow a gateway's imports to find its active transport.

Dependency rules and native-import boundaries are documented in [Desktop frontend dependency direction](architecture.md#desktop-frontend-dependencies) and checked by [frontend-architecture.test.js](../scripts/frontend-architecture.test.js). Test configuration is in [vite.config.ts](../platforms/desktop/frontend/vite.config.ts). Browser scenarios use [playwright.config.ts](../platforms/desktop/frontend/playwright.config.ts).

## Transcription and audio

Desktop batch requests flow through [transcriptionService.ts](../platforms/desktop/frontend/src/services/transcriptionService.ts) and `buildBatchTranscriptionRequest` in [transcriptionRequest.ts](../platforms/desktop/frontend/src/services/transcription/transcriptionRequest.ts), then [tauri/recognizer.ts](../platforms/desktop/frontend/src/services/tauri/recognizer.ts), [commands/asr.rs](../platforms/desktop/src/commands/asr.rs), and [integrations/asr/](../platforms/desktop/src/integrations/asr/).

| Task | Rust implementation |
| --- | --- |
| Shared live pipelines and subscriptions | [application/live_transcription/service.rs](../application/src/live_transcription/service.rs) and [translation.rs](../application/src/live_transcription/translation.rs). |
| Desktop ASR construction and event output | [asr/factory.rs](../platforms/desktop/src/integrations/asr/factory.rs), [adapter.rs](../platforms/desktop/src/integrations/asr/adapter.rs), [observer.rs](../platforms/desktop/src/integrations/asr/observer.rs), and [state.rs](../platforms/desktop/src/integrations/asr/state.rs). |
| Capture lifecycle, worker queues, retained recordings | [commands/audio.rs](../platforms/desktop/src/commands/audio.rs), then [audio/coordinator.rs](../platforms/desktop/src/integrations/audio/coordinator.rs), [recorder.rs](../platforms/desktop/src/integrations/audio/recorder.rs), [worker.rs](../platforms/desktop/src/integrations/audio/worker.rs), and [tests.rs](../platforms/desktop/src/integrations/audio/tests.rs). |
| Segment timing normalization | `ensure_transcript_segment_timing` and `apply_timeline_normalization_with_id_generator` in [core/transcription/transcript.rs](../core/src/transcription/transcript.rs). `measure_transcript_timeline` separates raw token alignment from splitting already timed segments. |
| Alignment and segmentation | [splitting.rs](../core/src/transcription/splitting.rs), [text_alignment.rs](../core/src/transcription/text_alignment.rs), [forced_alignment.rs](../core/src/transcription/forced_alignment.rs), [segmentation.rs](../core/src/transcription/segmentation.rs), and [pseudo_streaming/](../core/src/transcription/pseudo_streaming/). |
| Shared transcription option planning | [core/transcription/runtime.rs](../core/src/transcription/runtime.rs). |
| Decode, resample, and WAV processing | [core/audio/](../core/src/audio/). [decoder.rs](../core/src/audio/decoder.rs) routes full streams and speaker sample slices through `decode_until`. Slices retain resampler history but stop after the requested range. |
| Provider contracts | [core/ports/asr.rs](../core/src/ports/asr.rs), [vad.rs](../core/src/ports/vad.rs), [translation.rs](../core/src/ports/translation.rs), and [aligner.rs](../core/src/ports/aligner.rs). |
| Local and online ASR implementations | [sherpa_onnx/](../providers/asr/local/sherpa_onnx/), [llama_cpp/](../providers/asr/local/llama_cpp/), and [online/](../providers/asr/online/). |
| llama.cpp GPU discovery and model loading | Desktop and CLI enter [vulkan_probe.rs](../providers/asr/local/llama_cpp/src/vulkan_probe.rs) before startup. [runtime.rs](../providers/asr/local/llama_cpp/src/runtime.rs) caches child results and coordinates registration through [backend_loader.rs](../providers/asr/local/llama_cpp/src/backend_loader.rs). |
| Batch segmentation | `plan_batch_audio` in [segmentation.rs](../core/src/transcription/segmentation.rs) returns sample ranges. `split_long_spans` finds RMS dips iteratively before padding. [Sherpa](../providers/asr/local/sherpa_onnx/src/batch.rs) borrows these slices directly; [llama.cpp](../providers/asr/local/llama_cpp/src/batch.rs) maps detection times back to the model rate via `segment_bounds`. |
| Sherpa offline live snapshots | [streaming/session.rs](../providers/asr/local/sherpa_onnx/src/streaming/session.rs) queues partial, final and flush work. [offline_audio.rs](../providers/asr/local/sherpa_onnx/src/streaming/offline_audio.rs) splits PCM at VAD boundaries before [inference.rs](../providers/asr/local/sherpa_onnx/src/streaming/inference.rs) calls Sherpa. |
| VAD feature extraction and batch tensor preparation | `FbankExtractor::fsmn_features` uses `fft_stage` and a five-frame normalized window in [vad/src/fbank.rs](../providers/asr/local/vad/src/fbank.rs), then `FsmnVadRunner::batch_feature_array` in [runners/fsmn.rs](../providers/asr/local/vad/src/runners/fsmn.rs). The batch array takes ownership of the stacked feature allocation. |

For native scheduling and platform access, continue into [desktop/platform/](../platforms/desktop/src/platform/). Shared runtime composition starts in [desktop/app/setup.rs](../platforms/desktop/src/app/setup.rs).

## History and persistence

Desktop history requests flow from [historyService.ts](../platforms/desktop/frontend/src/services/historyService.ts) through [tauri/history.ts](../platforms/desktop/frontend/src/services/tauri/history.ts) to [commands/history.rs](../platforms/desktop/src/commands/history.rs). Commands use the desktop service runners to invoke shared application services.

| Concern | Source and next hop |
| --- | --- |
| Workspace search | [workspace_query.rs](../core/src/history/workspace_query.rs) streams per-scalar normalization through `WorkspaceSearchPattern` for both the SQLite predicate and UTF-16 highlights. `search_workspace_page` counts sorted row IDs and fetches the page in one SQLite snapshot. `measure_history_workspace_search` covers missing, rare, common and preview matches. |
| Queries and pagination, including single-record lookup via `history_get_item` | `HistoryQueryService` in [query_service.rs](../application/src/history/query_service.rs), [Core query repository](../core/src/history/query_repository.rs), then [SQLite workspace queries](../adapters/sqlite/src/history_store/workspace.rs). |
| Validated mutations and transcript edits | `HistoryMutationService` in [mutation_service.rs](../application/src/history/mutation_service.rs), [Core mutation repository](../core/src/history/mutation_repository.rs), then [SQLite store](../adapters/sqlite/src/history_store/store.rs). |
| Transcript payload normalization | [row_map.rs](../adapters/sqlite/src/history_store/row_map.rs) `decode_stored_segments` reads typed rows directly, falling back to legacy field repair in [transcript_payload.rs](../core/src/history/transcript_payload.rs). Edit operations live in [transcript_edit.rs](../core/src/history/transcript_edit.rs). |
| Snapshot diff building and restoration | `build_transcript_diff` and `restore_transcript_diff_rows` in [transcript_diff.rs](../core/src/history/transcript_diff.rs). Inline tests cover matching and reconstruction. |
| Snapshot retention and sync | `finish_snapshot` in [store.rs](../adapters/sqlite/src/history_store/store.rs) always applies retention. `history_sync_enabled` in [sync_repository.rs](../adapters/sqlite/src/sync_repository.rs) checks the transaction's scope before building segment and snapshot operations. Paused sync still captures changes. |
| Backup payloads | [BackupDocument](../core/src/history/backup_document.rs) carries shared, immutable JSON through the backup ports. [Archive I/O](../adapters/archive/src/backup.rs) borrows encoded history files for export and validates imported syntax before typed decoding. [backup_load.rs](../adapters/sqlite/src/history_store/backup_load.rs) reads transcripts, summaries and snapshots in item order. [restore.rs](../adapters/sqlite/src/history_store/restore.rs) prepares validated rows in index order. `measure_history_library_backup` times loading and restore preparation separately on the initial sync fixture. [Archive tests](../adapters/archive/tests/backup.rs) include `measure_history_archive` for compressed export, preview and load. |
| Deferred backup restore | [SqliteRestorePlan](../adapters/sqlite/src/backup_state.rs) preflights once against an in-memory schema. [UniFFI](../platforms/uniffi/src/backup_bridge.rs) validates before disconnecting sync or opening the target. The commit consumes the plan and preserves live device settings. [State tests](../adapters/sqlite/tests/backup_state.rs) include `measure_deferred_backup_restore`. |
| Background audio retention | [audio_jobs.rs](../adapters/sqlite/src/history_store/audio_jobs.rs). |
| Restore and persistence regression tests | [restore.rs](../adapters/sqlite/src/history_store/restore.rs) and [tests.rs](../adapters/sqlite/src/history_store/tests.rs). |
| Desktop blocking database work | [db_runner.rs](../platforms/desktop/src/services/db_runner.rs) and [platform/repositories/](../platforms/desktop/src/platform/repositories/). |
| Shared database/service construction | `SqliteApplicationContext` in [application_context.rs](../adapters/sqlite/src/application_context.rs). |

Storage compatibility is specified in [Storage baseline](architecture.md#storage-baseline). Host wiring is indexed by [host-wiring-inventory.test.js](../scripts/host-wiring-inventory.test.js).

## ONNX translation

The crate is `sona-translation-onnx` at [providers/translation/onnx_nmt/](../providers/translation/onnx_nmt/). The provider implements the [Core translation port](../core/src/ports/translation.rs) through [adapter.rs](../providers/translation/onnx_nmt/src/adapter.rs).

| Stage | Source and useful symbols |
| --- | --- |
| Model setup, provider selection, inference, beam orchestration | [model.rs](../providers/translation/onnx_nmt/src/model.rs), `OnnxNmtModel::load`, `load_with_gpu`, and `translate`. |
| SentencePiece encoding and decoding | [tokenizer.rs](../providers/translation/onnx_nmt/src/tokenizer.rs), `SentencePieceTokenizer::encode`. |
| Decoder selection and state | [decoder.rs](../providers/translation/onnx_nmt/src/decoder.rs), `Decoder::cpu`, `Decoder::start`, `DecodeState::run`. Sessions are shared, but source and beam caches belong to one translation. CUDA and unrecognized CPU exports use the original full-prefix graph. |
| Incremental graph | [incremental.rs](../providers/translation/onnx_nmt/src/incremental.rs), `split_decoder`. Only the [verified](../providers/translation/onnx_nmt/src/projection.rs) `opus-mt-en-zh` CPU decoder is split in memory. Source K/V runs once; `parents` reorders past K/V before appending one token at `position`. Keep positional inputs and outputs aligned with `DecodeState::run`. If session creation fails, try `rewrite_projection`, then the original file. |
| CPU logits and beam scores | [decoding.rs](../providers/translation/onnx_nmt/src/decoding.rs), `last_step_rows` and `select_top_token_scores`. Borrow the final row of each beam from the owned ORT output after releasing the session lock. |
| Public exports | [lib.rs](../providers/translation/onnx_nmt/src/lib.rs). |
| Desktop integration | [integrations/translation/](../platforms/desktop/src/integrations/translation/). |

The logits-copy and token-selection bit-preservation, ordering, scratch reuse, and measurement tests live in `decoding::tests`. Encoder inputs are reused while the active beam batch size stays constant. Tokenizer tests live in `tokenizer::tests`. See [Verification](#verification) for focused tests and ignored measurements.

## Sync and other hosts

| Task | Entry point and shared implementation |
| --- | --- |
| Sync coordination | [application/sync/](../application/sync/), package `sona-sync`, with domain contracts in [core/sync/](../core/src/sync/). |
| Sync persistence and remote I/O | [SQLite sync_repository.rs](../adapters/sqlite/src/sync_repository.rs), [sync_webdav/](../adapters/sync_webdav/), and [sync_s3/](../adapters/sync_s3/). Scope searches by operation before reading the repository implementation. |
| Initial sync and scope expansion | `seed_history_baseline_with_filter` in [sync_repository.rs](../adapters/sqlite/src/sync_repository.rs) streams completed history rows in dependency order. `measure_history_library_sync` isolates the disk-backed seed. `measure_history_library_publish` also drains the outbox and loads checkpoints without network I/O. |
| Scope changes | `scoped_versions` filters stored keys, rechecks decoded operations and sorts them by dependency. `measure_history_library_scope` exercises expansion and pruning with a full outbox. |
| Checkpoint publication | [SyncLocalRepository](../core/src/sync/ports.rs) exposes `visit_checkpoint_operations`. [SQLite](../adapters/sqlite/src/sync_repository/checkpoint.rs) sorts keys and visits one operation at a time in a read snapshot. [Runtime encoder](../application/sync/src/runtime/checkpoint.rs) checks causality and streams the existing wire format through [bounded compression](../application/sync/src/crypto.rs). The read transaction ends before upload. |
| Checkpoint pull and retry | [Runtime index](../application/sync/src/runtime/checkpoint.rs) borrows operation slices from authenticated plaintext. [Core replay ranks](../core/src/sync/model.rs) preserve parent dependencies and wire order on ties. [SQLite replay](../adapters/sqlite/src/sync_repository/replay.rs) commits all pages, the cursor and the clock together. Pages can exceed their target for a large operation or overlapping transcript groups. Join preview still collects complete segments. |
| Incoming transcript edits | `apply_merged_remote_operation` resolves versions per operation. [TranscriptBatch](../adapters/sqlite/src/sync_repository/transcript_batch.rs) borrows winning fields across wire segments in one transaction. Parent, order and whole-document changes flush queued edits. [Sync tests](../adapters/sqlite/tests/sync_repository.rs) compare sequential replay and transaction rollback. |
| Local outbox compaction | `record_sync_operation_with_force_publish_in_transaction` in [sync_repository.rs](../adapters/sqlite/src/sync_repository.rs) replaces pending fields. `LocalChanges` shares device and cursor state only across consecutive local writes in one transaction. [schema.rs](../adapters/sqlite/src/schema.rs) installs `idx_sync_outbox_entity_field` and the sparse `idx_sync_pending_versions` for dependency replay on writable open. `live_segment_entity_ids` uses a literal primary-key range for one history. Both queries have plan tests. |
| CLI execution | [cli/src/lib.rs](../platforms/cli/src/lib.rs), then the matching command under [cli/src/](../platforms/cli/src/), such as `transcribe`, `transcribe_live`, `live_audio`, `models`, or `serve`. |
| MCP tools and protocol | [mcp/src/main.rs](../platforms/mcp/src/main.rs), [tools.rs](../platforms/mcp/src/tools.rs), and [protocol.rs](../platforms/mcp/src/protocol.rs). |
| UniFFI composition and exports | [application_context.rs](../platforms/uniffi/src/application_context.rs), [lib.rs](../platforms/uniffi/src/lib.rs), and domain `*_bridge.rs` modules under [uniffi/src/](../platforms/uniffi/src/). Context handles and generated operations live in [sona_context.rs](../platforms/uniffi/src/sona_context.rs). |
| Android UI, application logic, platform integration | [Android README](../platforms/android/README.md), then [client/app/](../platforms/android/client/app/), [client/application/](../platforms/android/client/application/), [adapters/android/](../platforms/android/client/adapters/android/), or [adapters/uniffi/](../platforms/android/client/adapters/uniffi/). |
| Android version restore and background transcript changes | [LibraryViewModel.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/library/LibraryViewModel.kt) uses [TranscriptEditor.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/library/TranscriptEditor.kt) and [history_mutation_bridge.rs](../platforms/uniffi/src/history_mutation_bridge.rs) for Core diffs and atomic commits. [BatchRetranscription.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/recording/BatchRetranscription.kt) previews and revalidates single and bulk file-engine jobs. [AudioImport.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/recording/AudioImport.kt) captures retranscription baselines before ASR. |
| Android speaker review and labeling | [SpeakerReviewSheet.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/library/SpeakerReviewSheet.kt) → [UniffiSpeakerReviewAdapter.kt](../platforms/android/client/adapters/uniffi/src/main/kotlin/com/sona/android/adapters/uniffi/library/UniffiSpeakerReviewAdapter.kt) → [speaker_bridge.rs](../platforms/uniffi/src/speaker_bridge.rs). [Core review](../core/src/transcription/speaker_review.rs) owns filters, counts and previews; [Core correction](../core/src/transcription/speaker_correction.rs) owns group identity, profile eligibility and label edits. Changes use the existing history edit transaction. |
| Android missing summaries | [BatchSummary.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/library/BatchSummary.kt) uses the existing LLM task port. [history_mutation_bridge.rs](../platforms/uniffi/src/history_mutation_bridge.rs) delegates conditional publication to [HistoryStore](../core/src/history/store.rs); [SQLite](../adapters/sqlite/src/history_store/store.rs) checks eligibility, summary absence and the Core source fingerprint inside the write transaction. |
| Android dictionary changes, AI and summaries | [LibraryViewModel.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/library/LibraryViewModel.kt) previews project-scoped replacements with Core diffs. [UniffiLlmAdapter.kt](../platforms/android/client/adapters/uniffi/src/main/kotlin/com/sona/android/adapters/uniffi/llm/UniffiLlmAdapter.kt) uses the [LLM bridge](../platforms/uniffi/src/llm_bridge.rs) for Core inputs, source identity and result merges. |
| Android exports, retained audio and import recovery | [LibraryExport.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/data/LibraryExport.kt) orchestrates the shared exporter and [SAF transfer](../platforms/android/client/adapters/android/src/main/kotlin/com/sona/android/adapters/android/data/AndroidSafFileTransferAdapter.kt). [Recording history](../platforms/android/client/adapters/uniffi/src/main/kotlin/com/sona/android/adapters/uniffi/recording/UniffiRecordingHistoryAdapter.kt) resolves playback, export and ASR sources. [Import jobs](../platforms/android/client/adapters/android/src/main/kotlin/com/sona/android/adapters/android/audio/AndroidAudioImportJobAdapter.kt) manage retries; [storage settings](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/settings/GeneralDiagnosticsViewModel.kt) supply exclusions to shared audio cleanup. |
| Android app updates and release notes | [AppUpdateCoordinator.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/settings/AppUpdateCoordinator.kt) orchestrates startup hydration, 6h foreground checks, background auto-download via [AppUpdateDownloadService.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/settings/AppUpdateDownloadService.kt), and post-update What's New. [AndroidAppUpdateAdapter.kt](../platforms/android/client/adapters/android/src/main/kotlin/com/sona/android/adapters/android/settings/AndroidAppUpdateAdapter.kt) and [AndroidAppUpdateMetadataStore.kt](../platforms/android/client/adapters/android/src/main/kotlin/com/sona/android/adapters/android/settings/AndroidAppUpdateMetadataStore.kt) persist staged APKs and updater state; [ReleaseNotesParser.kt](../platforms/android/client/application/src/main/kotlin/com/sona/android/application/settings/ReleaseNotesParser.kt) and [ReleaseNotesSheet.kt](../platforms/android/client/app/src/main/kotlin/com/sona/android/app/feature/settings/ReleaseNotesSheet.kt) render semantic Markdown notes and smart nightly compare links. |
| Android binding build and consumer smoke test | [sona-uniffi-bindings.gradle.kts](../platforms/android/sona-uniffi-bindings.gradle.kts), [sample-consumer/](../platforms/android/sample-consumer/), and [UniFFI README](../platforms/uniffi/README.md). |

Available capabilities differ by host. The authoritative [host capability matrix](architecture.md#host-capability-matrix) and [composition roots](architecture.md#composition-roots) describe the current wiring.

## Generated contracts and assets

| Output | Source and generator | Root command |
| --- | --- | --- |
| [Desktop bindings.ts](../platforms/desktop/frontend/src/bindings.ts) | Rust contracts collected in [ts_bind/src/lib.rs](../adapters/ts_bind/src/lib.rs), emitted by [export_desktop_bindings.rs](../adapters/ts_bind/examples/export_desktop_bindings.rs). | `pnpm run generate:desktop-bindings` |
| Domain operations block in [sona_context.rs](../platforms/uniffi/src/sona_context.rs) | Directory-scoped exports in [uniffi/src/lib.rs](../platforms/uniffi/src/lib.rs), through [generate-sona-context.js](../scripts/generate-sona-context.js). Context lifecycle code precedes the generated block. | `pnpm run generate:sona-context` |
| [CLI reference](cli.md) | [generate_cli_docs.rs](../platforms/cli/examples/generate_cli_docs.rs) uses the CLI command definitions. | `pnpm run generate:cli-docs` |
| [tokens.css](../platforms/desktop/frontend/src/styles/tokens.css) and [tokens.ts](../platforms/desktop/frontend/src/styles/tokens.ts) | [tokens.json](../platforms/desktop/frontend/src/styles/tokens.json) through [build-tokens.mjs](../platforms/desktop/frontend/scripts/build-tokens.mjs). Frontend dev/build also generates these. | `pnpm --filter sona-desktop-frontend run build:tokens` |

Contract coverage includes [multisurface-contracts.test.js](../scripts/multisurface-contracts.test.js), [sona-context-generated.test.js](../scripts/sona-context-generated.test.js), and inline tests in `sona-ts-bind`. The CLI reference freshness check is `pnpm run check:cli-docs`.

## Verification

Run commands from the repository root. Package-scoped Rust tests and file-scoped frontend tests give a short feedback cycle. Native setup requirements and release builds are covered in [development.md](development.md).

### Rust behavior and structure

```bash
cargo test -p sona-core --lib history::transcript_diff
cargo test -p sona-core --lib transcription::transcript
cargo test -p sona-translation-onnx --lib decoding
cargo test -p sona-translation-onnx --lib tokenizer
cargo test -p sona-translation-onnx --lib projection
cargo test -p sona-translation-onnx --lib incremental
cargo test -p sona-sherpa-onnx --lib streaming::offline_audio
cargo test -p sona-vad --lib runners::fsmn
cargo test -p sona-application -p sona-sqlite
cargo clippy -p sona-translation-onnx --all-targets -- -D warnings
cargo fmt --all -- --check
```

Replace the package and test filter with the component being changed. Workspace members and native dependencies are listed in [Cargo.toml](../Cargo.toml). Build configuration starts at `.cargo/config.toml`, package manifests, and package build scripts.

For [VAD smoke tests](../providers/asr/local/vad/tests/smoke_onnx.rs), place `fsmn_vad.onnx` and `silero_vad.onnx` in `target/test-models/`. Set `SONA_TEST_SAMPLE_WAV` to a speech recording or provide `target/test-models/asr_example.wav`. Run `cargo test -p sona-vad --test smoke_onnx -- --nocapture` and check for skipped fixtures.

### Manual CPU measurements

Existing ignored tests cover transcript diff matching/building, SentencePiece encoding, logits row access, token selection, and FSMN batch tensor preparation. Run optimized measurements serially to compare changes using the same machine, profile, and inputs.

```powershell
$env:CARGO_PROFILE_TEST_OPT_LEVEL='2'
cargo test -p sona-sqlite --test sync_repository measure_remote_ -- --ignored --nocapture --test-threads=1
cargo test -p sona-sqlite --lib measure_history_ -- --ignored --nocapture --test-threads=1
cargo test -p sona-sqlite --test backup_state measure_deferred_backup_restore -- --ignored --nocapture --test-threads=1
cargo test -p sona-sync --test runtime measure_sqlite_checkpoint_ -- --ignored --nocapture --test-threads=1
cargo test -p sona-archive --test backup measure_history_archive -- --ignored --nocapture --test-threads=1
cargo test -p sona-sherpa-onnx --lib measure_offline_snapshot -- --ignored --nocapture --test-threads=1
cargo test -p sona-core -p sona-translation-onnx -p sona-vad --lib measure_ -- --ignored --nocapture --test-threads=1
Remove-Item Env:CARGO_PROFILE_TEST_OPT_LEVEL
```

These tests print timings. Neighboring unit tests cover correctness. ONNX end-to-end inference additionally needs model assets and the selected execution provider. For an individual measurement, replace `measure_` with `measure_audio_slice`, `measure_batch_segmentation`, `measure_decoder_logits_rows`, `measure_token_selection`, `measure_fbank_frames`, `measure_fsmn_features`, `measure_fsmn_batch_tensor`, `measure_sentencepiece_encoding`, `measure_transcript_diff_matching`, or `measure_transcript_diff_build`. The FSMN tensor measurement checks storage reuse and compares the resulting arrays with the copying implementation.

Use the extracted `opus-mt-en-zh` preset before changing the decoder allowlist. `compare_last_step_projection` checks the full-prefix fallback bit for bit. `compare_incremental_decoder` compares sampled steps of a branching beam trace against the original graph (same ranked top eight tokens, absolute logit error below `1e-4`; different matrix shapes can change FP32 rounding). `compare_incremental_translations` checks exact text against the projection fallback for both beam sizes. The [integration benchmark](../providers/translation/onnx_nmt/tests/inference.rs) prints load time, warm totals per text across three rounds, and translations for beam sizes 1 and 4. Compare both outputs and times on the same machine.

```powershell
$env:CARGO_PROFILE_TEST_OPT_LEVEL='2'
$env:SONA_NMT_BENCH_MODEL_DIR='D:/models/opus-mt-en-zh'
cargo test -p sona-translation-onnx --lib compare_last_step_projection -- --ignored --nocapture --test-threads=1
cargo test -p sona-translation-onnx --lib compare_incremental_ -- --ignored --nocapture --test-threads=1
cargo test -p sona-translation-onnx --test inference measure_onnx_translation -- --ignored --nocapture --test-threads=1
Remove-Item Env:SONA_NMT_BENCH_MODEL_DIR
Remove-Item Env:CARGO_PROFILE_TEST_OPT_LEVEL
```

### Frontend and navigation

```bash
pnpm --filter sona-desktop-frontend exec vitest run src/services/__tests__/auxWindowController.test.ts
pnpm --filter sona-desktop-frontend exec tsc --noEmit
pnpm run test:ci
node --test scripts/agent-navigation.test.js
pnpm run lint:md
```

Use a test path relative to `platforms/desktop/frontend/` for a focused Vitest run. `test:ci` runs the frontend suite once. `pnpm test` starts watch mode. Adjacent tests are indexed by the projects in [vite.config.ts](../platforms/desktop/frontend/vite.config.ts).

### Architecture and platform boundaries

```bash
node --test scripts/crate-boundaries.test.js scripts/host-capability-matrix.test.js scripts/host-wiring-inventory.test.js scripts/frontend-architecture.test.js
pnpm run test:scripts
pnpm run verify:android-client
pnpm run verify:android-uniffi
```

Role definitions and allowed dependency edges live in [architecture-policy.mjs](../scripts/architecture-policy.mjs). Detailed verification guidance lives in [Architecture verification](architecture.md#verification). Android verification scripts report the available local toolchain coverage.

## Focused discovery

```bash
rg --files application/src/history core/src/history adapters/sqlite/src/history_store
rg -n 'build_transcript_diff|restore_transcript_diff_rows' core/src/history
rg -n 'last_step_rows|select_top_token_scores|split_decoder|DecodeState' providers/translation/onnx_nmt/src
rg -n 'history_query_workspace' platforms/desktop/src platforms/desktop/frontend/src/services
rg --files platforms/desktop/frontend/src/services | rg 'auxWindow|caption|voiceTyping'
```

The package scripts in [package.json](../package.json) and [frontend/package.json](../platforms/desktop/frontend/package.json), plus [.github/workflows/](../.github/workflows/), show the actual build and CI entry points. Use these sources when a command or platform requirement changes.

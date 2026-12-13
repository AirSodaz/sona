# Android UniFFI Bindings

Apply `platforms/android/sona-uniffi-bindings.gradle.kts` from an Android
library module to generate Kotlin bindings from `sona-uniffi-bind`.

```kotlin
apply(from = "../../platforms/android/sona-uniffi-bindings.gradle.kts")
```

Set `SONA_REPO_ROOT` when the Android module is not two directories below the
Sona repository root. It can be a Gradle property or an environment variable.
The sample consumer uses `gradle.properties`:

```properties
SONA_REPO_ROOT=../../../..
```

The Gradle script registers `generateSonaUniffiKotlin` and
`buildSonaUniffiAndroidLibraries`, adds the generated Kotlin directory to the
Android `main` source set, and stages ABI-specific `libsona_uniffi_bind.so`,
`libsherpa-onnx-c-api.so`, and `libonnxruntime.so` files under generated
`jniLibs`.

The generated streaming surface is typed. Implement
`FfiAsrStreamingObserver`, then pass it to `createAsrStreamingSession` for
either an online or local Sherpa request:

```kotlin
import uniffi.sona_uniffi_bind.FfiAsrInferenceMetric
import uniffi.sona_uniffi_bind.FfiAsrModelLoadMetric
import uniffi.sona_uniffi_bind.FfiAsrStreamingErrorEvent
import uniffi.sona_uniffi_bind.FfiAsrStreamingObserver
import uniffi.sona_uniffi_bind.FfiAsrStreamingSession
import uniffi.sona_uniffi_bind.FfiAsrTranscriptUpdateEvent
import uniffi.sona_uniffi_bind.createAsrStreamingSession

suspend fun createStreamingSession(requestJson: String): FfiAsrStreamingSession {
    val observer: FfiAsrStreamingObserver = object : FfiAsrStreamingObserver {
        override fun onTranscriptUpdate(event: FfiAsrTranscriptUpdateEvent) = Unit
        override fun onModelLoad(metric: FfiAsrModelLoadMetric) = Unit
        override fun onLiveInference(metric: FfiAsrInferenceMetric) = Unit
        override fun onStreamingError(event: FfiAsrStreamingErrorEvent) = Unit
    }

    return createAsrStreamingSession(
        instanceId = "android-live-1",
        requestJson = requestJson,
        observer = observer,
    )
}
```

The session's `start`, audio-feed, and `stop` methods are suspending Kotlin
methods and must run from a coroutine. Close the session when it is no longer
needed.

## Recovery snapshots

The generated recovery surface exposes these JSON functions:

- `loadRecoverySnapshotJson(appDataDir)`
- `saveRecoverySnapshotJson(appDataDir, itemsJson)`
- `persistRecoveryQueueSnapshotJson(appDataDir, queueItemsJson, resolvedIds)`

The caller supplies an application data directory for every operation.
`itemsJson` and `queueItemsJson` are JSON arrays. Each result uses the
canonical camelCase version-1 recovery snapshot format. These operations
perform filesystem I/O and can fail with `SonaCoreBindingException`.

This AAR includes the native local Sherpa runtime. The Android client reads the
shared preset catalog through UniFFI and downloads supported streaming and batch
models into app-private storage. Required VAD and punctuation companions are
installed with the selected preset. The client does not expose arbitrary
model-directory import.

The Android build downloads the locked sherpa-onnx 2.0.4 archive into
`target/android-sherpa`. For offline builds, set
`SONA_SHERPA_ONNX_ANDROID_ARCHIVE` to a local copy of the locked archive. The
local copy must match the SHA-256 recorded in
`platforms/android/packaging/sherpa-onnx-sources.json`.

Run the local smoke check without requiring a Gradle install:

```powershell
pnpm run verify:android-uniffi
```

Run the Gradle-backed smoke check with a repo-managed Gradle distribution:

```powershell
pnpm run verify:android-uniffi:gradle
```

The managed runner downloads Gradle `9.9.4` into `target/managed-gradle`,
checks the distribution SHA-256, and runs the sample project from there. It
does not commit a Gradle wrapper jar to the repository.
The smoke check assembles the sample debug AAR, runs
`:sample-library:publishDebugPublicationToSonaAndroidSampleRepository`, and
verifies both outputs. The AAR must contain
`jni/arm64-v8a/libsona_uniffi_bind.so`,
`jni/arm64-v8a/libsherpa-onnx-c-api.so`,
`jni/arm64-v8a/libonnxruntime.so`, compiled `uniffi.sona_uniffi_bind` classes,
and the sample `SonaUniffiSmoke` class. The local Maven publication is
written under `platforms/android/sample-consumer/sample-library/build/repo` as
`com.sona:sona-uniffi-bindings:<version>`, with POM dependencies for JNA and
Kotlin coroutines. The verifier also checks the Gradle Module Metadata runtime
variant so Gradle consumers resolve the same AAR and runtime dependencies.

On networks that cannot reach the Gradle distribution CDN, pre-download the
official `gradle-9.9.4-bin.zip` and point the runner at it:

```powershell
$env:SONA_GRADLE_DISTRIBUTION_ZIP="D:\downloads\gradle-9.9.4-bin.zip"
pnpm run verify:android-uniffi:gradle
```

`platforms/android/sample-consumer` is a minimal AGP 9 smoke project. Its
`:sample-library` module applies the same script and imports the generated
`uniffi.sona_uniffi_bind` Kotlin API. Use it as the smoke-test shape for app
modules that need the Sona core bindings.

The sample also includes `:consumer-library`, which does not apply the UniFFI
generation script. It consumes the locally published AAR through:

```kotlin
implementation("com.sona:sona-uniffi-bindings:<version>")
```

This guards the shape a normal Android app or library would use after the
binding artifact has been published.

Use `SONA_ANDROID_ABIS` to limit native builds, for example:

```powershell
$env:SONA_ANDROID_ABIS="arm64-v8a,x86_64"
```

Use `SONA_ANDROID_MIN_SDK` to override the Android linker API level. The
default is `24`.

## Android client

The native Compose client lives under `platforms/android/client` and keeps its
host boundary explicit:

- `:application` owns platform-neutral models, ports, and use cases.
- `:adapters:android` owns Android framework integration for microphone capture,
  WAV persistence, input monitoring, secure credential storage, managed model
  downloads, device capability probing, clocks, and IDs.
- `:adapters:uniffi` is the only module that imports generated UniFFI APIs.
- `:app` owns Android lifecycle, adaptive Compose navigation, and dependency
  composition.

Kotlin sources stay feature-first inside those module boundaries. The app keeps
dependency construction under `composition`, navigation under `navigation`, and
screen-specific state and UI under `feature/<name>`. The application recording
slice keeps its models and policies together while separating credential,
microphone, streaming, history, and system ports into cohesive files. Android
framework and UniFFI implementations remain grouped by adapter capability.

The recording adapter captures 16 kHz mono PCM16 from the platform
`VOICE_RECOGNITION` source. Accepted audio is written to a checkpointing WAV
file before it is offered to streaming ASR as 640-byte frames. The non-blocking
100-frame queue holds two seconds of audio. If that queue overflows, the
adapter stops further ASR delivery and reports the overflow while continuing to
write the complete WAV recording. Android 7.0 and later use recording callbacks
for input monitoring, Android 10 and later report client silencing, and Android
11 and later mark the capture as privacy-sensitive.

Online ASR credentials are encrypted per provider with non-exportable Android
Keystore AES-256-GCM keys and provider-generated IVs. DataStore persists only
versioned encrypted envelopes under `noBackupFilesDir`; it never stores
plaintext and the file is excluded from device backup. Settings consumers see
only configured status plus save/clear capabilities. Plaintext resolution is
available only when transcription starts.

The settings screen masks each provider credential by default and supports
explicit show, hide, save, and clear actions. Plaintext input remains only in
the cloud-transcription settings `ViewModel`; it is never written to saved
instance state, Compose saveable state, logs, or user-visible errors, and is
cleared after a successful save or clear. Starting an online recording without
credentials opens settings, selects Volcengine Doubao, and focuses that
provider's API key field.

The production online-recording path resolves the provider selected in the live
model slot (currently Volcengine),
opens the typed UniFFI streaming session, writes draft/checkpoint/complete history
mutations through the shared SQLite binding, and maps remote streaming failures
back to the application coordinator. The app requests microphone permission at
the recording boundary and keeps the credential repository at `Application`
scope, while each live-recording coordinator is owned by its recording
`ViewModel`. A local live selection uses the typed UniFFI streaming session and
bypasses cloud credential resolution. File transcription uses a separate typed
UniFFI batch request backed by `LocalBatchAsrAdapter`; normalized WAV files are
not replayed through a streaming session.

Local models are installed under the app-private `files/models` directory using
versioned install folders. Downloads require HTTPS, resume partial files, verify
SHA-256 when the shared preset supplies one, reject unsafe archive entries, and
perform a Sherpa file-layout check before publishing the install. Settings list
all managed installs and support re-validation and confirmed deletion. Downloads
do not change either model slot. Deleting a model clears only the live or batch
slots that reference it. Device ABI,
CPU count, total memory, and free app storage determine local-runtime support and
the recommended inference thread count; downloads are disabled below the minimum
capability threshold.

Recording runs inside `RecordingForegroundService` with
`FOREGROUND_SERVICE_TYPE_MICROPHONE` and notification controls (Pause, Resume,
Stop). The first start requests microphone permission; a denial can be retried
after the rationale, while a permanent denial offers a shortcut to the app's
system settings and permission is checked again when the activity resumes.
Activity recreation such as device rotation does not stop an active recording,
and minimizing the recording sheet keeps a floating mini-bar and dock timer
visible while browsing Library or Settings. After a successful stop, the
recording screen keeps the saved result (including any audio-only warning)
visible and allows another recording.

The app launches into the Library screen paired with a floating bottom dock
providing navigation (`Library` and `Settings`), quick audio-file import, and a
global Record capsule. Library reads recording history through a
platform-neutral application port backed by the existing UniFFI history query
functions. It shows draft and completed recordings newest-first, refreshes when
the screen is opened or a recording completes, and loads additional pages as
the user scrolls. Drafts remain visible instead of being silently removed.
Selecting a row opens a transcript detail destination that loads the canonical
persisted segments and presents a localized loading, empty, or retry state
without exposing binding or database error text.

The file transcription action works from recording details (including empty
transcripts) and a cross-page library selection. Both show the selected local
model or the online provider that will receive audio before enqueueing. Android
checks the engine again at confirmation and revalidates each recording, retained
audio path and project. Drafts, trashed or missing records, unavailable audio,
and work already in progress are skipped. Each queued recording keeps its own
project context. Failure to queue one item does not cancel the rest. The detail
page shows task progress, cancellation and failures.

An empty result on a new import saves the audio and reports that no transcript
was produced, including when recovering an already saved import. Empty ASR
results never replace an existing transcript. The separate cloud action can
also complete drafts with the provider-reported duration. A complete recording
keeps its original duration and commits transcript changes with a snapshot.

### Shared transcript changes and project context

Version history supports a Rust-generated diff, selective restoration of changed
rows, and restoration of an entire snapshot. The Android adapter delegates diff
matching and row restoration to Core through UniFFI. A successful restore saves
the previous transcript as a RESTORE snapshot in the same SQLite transaction.
Restore is disabled while an editor, AI task, or retranscription job is active
for the displayed transcript. A stale preview produces a conflict and reloads
the latest stored transcript.

Translation, polishing, and retranscription use the shared atomic transcript
commit with TRANSLATE, POLISH, and RETRANSCRIBE snapshot reasons. Each operation
captures its input transcript before starting work. SQLite validates that
baseline before creating a snapshot and replacing the transcript. A concurrent
edit causes a conflict and preserves the newer transcript. Retranscription can
change segment IDs and segmentation, and an empty result cannot replace an
existing transcript.

Inline original/translation edits send one segment to Core per edit; merge,
split and delete use the same edit API on the full transcript. Library can also
reapply the current project's dictionary to an existing transcript. The shared
replacement processor proposes the changes; the same Core diff and row-selection
operations used for snapshot restore preview them without writing. Confirming
selected rows or the full proposal commits one MANUAL_EDIT undo point.

In a completed transcript, More → Review speakers opens the same Core review
snapshot used by desktop (filters, counts, suggestions, excerpts and times).
Confirm or reset a group, give it a transcript-only name, or assign an enabled
global or matching project profile. Long-press a segment to create a local
group, join an existing one, assign a profile to just that segment, or clear
the speaker. These changes use the conflict-checked MANUAL_EDIT transaction.
They do not enroll a voice, change profile settings, or run automatic diarization.

Library multi-select → Generate missing summaries asks before sending eligible
transcripts to the configured summary service. The foreground batch uses the
selected template and processes one record at a time. Cancel stops pending
work; saved summaries remain. Existing summaries (including manual notes),
active jobs, unfinished, trashed and empty items are skipped. Before publishing,
SQLite checks for an existing record and compares the persisted transcript's
Core fingerprint in the same transaction as the write and sync event. Retry
by selecting the same items; completed records are skipped.

Summary input, speaker-aware source fingerprints, and translation/polish merges
come from Core. The Android binding recognizes legacy Android hashes and the
Core comparison accepts older desktop fingerprints. Users can write a summary
without an AI provider or edit, delete and export an existing one as Markdown.
Manual saves use the current transcript's Core fingerprint. Before saving or
deleting a summary, Android checks whether the stored copy has changed and
shows a conflict if it differs. This is a preflight check,
not a transactional compare-and-swap. Transcript edits can mark a summary stale.

The file picker accepts multiple audio documents. A selection is deduplicated
in its original order, resolves its batch engine once, and enqueues each file
independently. An enqueue failure leaves the remaining files eligible for
processing, with the failed count and category shown in Library. The queue
can retry a failed new import only when its own staged private source still
exists. Retries reuse the original job ID, recognition engine, and project.
Existing-recording conflicts must not silently rebase and retry.

Imports and live recordings capture the selected project when they start.
Project IDs flow into the shared history mutations, while project IDs and names
scope vocabulary hotwords and replacement rules. Later navigation does not
change a running task's project. Project management also supports moving a
project up or down using the shared project ordering mutation. Project edits
send only changed metadata (name, description, icon, color). Creating a project
from detail also assigns that transcript to the newly created project.

### Library export and retained audio

Select all uses the current paged workspace query, excluding unfinished drafts.
Single and ZIP exports use the same Rust transcript exporter. Android stages one
transcript at a time. The user can cancel during staging without losing the
selection. The completed ZIP is then published through the system picker.
Playback, audio export and both retranscription paths resolve retained media by
history ID instead of treating database-relative audio paths as native paths.

Storage settings offer manual age-based cleanup with preview and confirmation.
The client supplies playing, editing and transcribing IDs (including queued
work) to the same SQLite preview and cleanup operations as desktop. It previews
again before deleting and asks again if the report changed. Cleanup leaves
transcripts and snapshots intact; there is no background deletion schedule.

Cloud batch credentials are stored per provider. Volcengine Doubao, Groq
Whisper, and Mistral Voxtral each own an Android Keystore AES-256-GCM key alias
and an AAD binding of their own, so saving or clearing one provider can neither
read nor rotate another. DataStore persists only the versioned encrypted
envelopes under `noBackupFilesDir`, next to the non-secret active-provider
marker. That marker only controls which credential is being edited; it does not
select the file transcription provider. The settings surface receives configured
status per provider, never a stored key; plaintext leaves storage only when a
transcription starts. Typed keys stay inside the settings `ViewModel`, are
cleared after a save, a clear, or a provider switch, and are never written to
saved instance state, Compose saveable state, logs, or user-visible errors.

The Volcengine Doubao key is shared by cloud batch and live streaming
transcription. Upgrades migrate the former standalone streaming key into the
Volcengine provider slot only when that slot is empty. An existing provider key
wins, and the legacy encrypted record and Keystore key are removed only after a
successful migration or after the provider slot is confirmed configured.

Recognition settings persist independent live and batch model slots. Each slot
may select a compatible installed local model or an online provider. New installs
default both slots to Volcengine and report them unavailable until its credential
is configured. Schema migration preserves installed models, credentials, and
history: the old online mode maps live to Volcengine and batch to the former
credential editor provider, while a legacy local model populates only the modes
it supports. Existing new-slot values are never overwritten, and legacy selection
keys are removed only by the successful atomic migration.

The client compiles against Android API 37.2 (targeting API 37) with min SDK 24. Install
`platforms;android-37.2` through `sdkmanager`, then run the complete client
unit-test and APK gate from the repository root:

```powershell
pnpm run verify:android-client
```

The default client verification builds and validates two independent debug APKs:

- `platforms/android/client/app/build/outputs/apk/debug/app-arm64-v8a-debug.apk`
  for Android phones and tablets.
- `platforms/android/client/app/build/outputs/apk/debug/app-x86_64-debug.apk`
  for x86_64 emulators and devices.

Each APK contains only its matching Sona UniFFI, sherpa-onnx, and ONNX Runtime
native libraries. Set `SONA_ANDROID_ABIS` to one of the supported values when a
single-ABI local build is sufficient.

The verification command runs application, Android-adapter, UniFFI-adapter, and
app unit tests, assembles the adapter instrumentation-test APK, lints both the
adapter and app, then assembles and validates both client APKs. Instrumentation
assembly proves API compatibility but does not execute device APIs. Real
microphone, recording callback, privacy-sensitive capture, and Android Keystore
behavior must run on API 24 and API 37 emulators as the device QA gate.
The API 37 gate uses a 16 KB page-size system image; the APK must launch without
Android page-size compatibility mode, and every packaged native library must
use at least `0x4000` ELF load-segment alignment.

GitHub Actions uses `.github/workflows/android-client.yml` as the reusable
Android build entry point. Stable and nightly workflows call it with both ABIs
and build both `debug` and `release` APKs, producing four APK files for a
tagged or nightly GitHub release. CI stages those APKs as release assets named
`Sona_<version>_<abi>-<variant>.apk` (nightly: `Sona-Nightly_<version>_<abi>-<variant>.apk`),
matching the desktop `Sona_<version>_<arch>` assets; local Gradle outputs keep
the `app-<abi>-<variant>.apk` names. Local builds default to the `dev` channel
(`<semver>+dev.<sha>[.dirty]`) and CI/PR builds without an explicit channel
resolve to `ci` (`<semver>+ci.<run>.<sha>`), matching the desktop client; both
`dev` and `ci` builds disable update checks.

Stable builds use the application ID `com.sona.android`, the application name
`Sona`, and the tagged project version. Nightly builds pass
`SONA_ANDROID_CHANNEL=nightly` together with the workflow version and run number,
producing `com.sona.android.nightly`, `Sona Nightly`, and a monotonically
increasing nightly version. The separate application IDs let stable and nightly
channels be installed together, with independent Android app data and stored
credentials.

Persistent CI signing uses separate release and debug keystores injected via
GitHub repository secrets (never sign a `debuggable=true` build with the release
key):

- Release signing (`SONA_ANDROID_KEYSTORE_PATH`, `SONA_ANDROID_KEYSTORE_PASSWORD`,
  `SONA_ANDROID_KEY_ALIAS`, `SONA_ANDROID_KEY_PASSWORD`) reads from
  `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`,
  and `ANDROID_KEY_PASSWORD`.
- Debug signing (`SONA_ANDROID_DEBUG_KEYSTORE_PATH`,
  `SONA_ANDROID_DEBUG_KEYSTORE_PASSWORD`, `SONA_ANDROID_DEBUG_KEY_ALIAS`,
  `SONA_ANDROID_DEBUG_KEY_PASSWORD`) reads from `ANDROID_DEBUG_KEYSTORE_BASE64`,
  `ANDROID_DEBUG_KEYSTORE_PASSWORD`, `ANDROID_DEBUG_KEY_ALIAS`, and
  `ANDROID_DEBUG_KEY_PASSWORD`.

All 4 variables in a signing group must be provided together; partial
configuration fails fast in both `.github/workflows/android-client.yml` and
Gradle/verification scripts. When a group is completely unset (such as on a
fork), release builds fall back to the unsigned `app-<abi>-release-unsigned.apk`
output, published as `Sona[-Nightly]_<version>_<abi>-release-unsigned.apk`, and
debug builds fall back to the default generated debug keystore. Unsigned APKs
cannot be installed, so `android-update.json` and the release notes point at the
`-debug.apk` asset in that case. When release secrets are configured, stable and
nightly releases distribute signed
`Sona[-Nightly]_<version>_<abi>-release.apk` assets (`signing: "release"` in
`android-update.json`), and persistent debug secrets ensure
`Sona[-Nightly]_<version>_<abi>-debug.apk` keeps a consistent signature across
CI runs for in-place upgrades.

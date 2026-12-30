use crate::ports::asr::AsrPortError;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Implementation family of a VAD engine provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VadEngineKind {
    #[default]
    SileroOnnx,
    FsmnVadOnnx,
    FireRedVadOnnx,
}

/// Tuning parameters for one voice activity detection pass.
#[derive(Clone, Debug)]
pub struct VadDetectionOptions {
    /// Model directory or file backing this detection pass.
    pub model_path: PathBuf,
    /// Audio sample rate in Hz. Native VAD engines require 16_000 Hz.
    pub sample_rate: u32,
    pub threshold: f32,
    /// Negative threshold for speech offset detection hysteresis.
    ///
    /// Enforced by `UniversalVadStateMachine` during speech segmentation:
    /// `threshold` triggers speech onset, while falling below `neg_threshold`
    /// triggers speech offset.
    pub neg_threshold: Option<f32>,
    pub min_silence_duration: f32,
    pub min_speech_duration: f32,
    /// Detector buffer capacity in seconds; non-positive values fall back to
    /// the engine default.
    pub buffer_seconds: f32,
    /// Duration in seconds to pad symmetrically around detected speech spans.
    pub speech_pad_seconds: f32,
    /// Maximum allowed speech duration in seconds for an individual segment (hard ceiling).
    pub max_speech_duration: f32,
    /// Duration in seconds after which detector escalates the deactivation silence threshold
    /// to encourage natural voice dip termination before the hard limit.
    pub threshold_escalation_duration: f32,
}

impl VadDetectionOptions {
    /// Defaults used by batch speech segmentation; mirrors the calibrated
    /// batch tuning to avoid false triggers and word boundary clipping.
    pub fn batch_defaults(model_path: impl Into<PathBuf>) -> Self {
        Self {
            model_path: model_path.into(),
            sample_rate: 16_000,
            threshold: 0.50,
            neg_threshold: Some(0.35),
            min_silence_duration: 1.2,
            min_speech_duration: 0.15,
            buffer_seconds: 5.0,
            speech_pad_seconds: 0.25,
            max_speech_duration: 30.0,
            threshold_escalation_duration: 25.0,
        }
    }

    /// Defaults used by streaming / pseudo-streaming speech segmentation;
    /// tighter silence duration for interactive responsiveness.
    pub fn streaming_defaults(model_path: impl Into<PathBuf>) -> Self {
        Self {
            model_path: model_path.into(),
            sample_rate: 16_000,
            threshold: 0.50,
            neg_threshold: Some(0.35),
            min_silence_duration: 0.5,
            min_speech_duration: 0.15,
            buffer_seconds: 5.0,
            speech_pad_seconds: 0.10,
            max_speech_duration: 30.0,
            threshold_escalation_duration: 25.0,
        }
    }
}

/// A detected speech region as half-open sample indices of the audio slice
/// passed to [`VadEnginePort::detect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeechSpan {
    pub start_sample: usize,
    /// Exclusive end sample index.
    pub end_sample: usize,
    pub sample_rate: u32,
}

impl SpeechSpan {
    fn rate(&self) -> f32 {
        self.sample_rate.max(1) as f32
    }

    pub fn start_time(&self) -> f32 {
        self.start_sample as f32 / self.rate()
    }

    pub fn duration(&self) -> f32 {
        self.end_sample.saturating_sub(self.start_sample) as f32 / self.rate()
    }

    pub fn end_time(&self) -> f32 {
        self.end_sample as f32 / self.rate()
    }

    /// Borrows the span's samples out of `samples`, clamped to its length.
    pub fn slice_samples<'a>(&self, samples: &'a [f32]) -> &'a [f32] {
        let start = self.start_sample.min(samples.len());
        let end = self.end_sample.clamp(start, samples.len());
        &samples[start..end]
    }
}

/// Engine-neutral voice activity detection capability.
///
/// Implementations live in provider crates and are composed into a
/// [`VadEngineSet`]. ASR adapters resolve an engine from the set and hand it
/// to Core segmentation helpers, so speech segmentation never depends on a
/// specific ASR engine.
/// Opaque RAII handle keeping a cached VAD model session alive (and refreshing its
/// idle timer on drop) without allocating a full streaming state machine or buffer.
pub type VadSessionLease = Box<dyn std::any::Any + Send + Sync>;

pub trait VadEnginePort: Send + Sync {
    fn engine_kind(&self) -> VadEngineKind;

    /// Whether this engine can process the model at `model_path`.
    fn can_handle(&self, model_path: &Path) -> bool;

    /// Detects speech spans in mono PCM `samples` at `sample_rate`.
    ///
    /// Implementations may return an empty vec for silent input; an `Err`
    /// asks callers to apply their own fallback segmentation.
    fn detect(
        &self,
        samples: &[f32],
        sample_rate: u32,
        options: &VadDetectionOptions,
    ) -> Result<Vec<SpeechSpan>, AsrPortError>;

    /// Creates a streaming voice activity detector for the model specified in `options`.
    fn create_stream_detector(
        &self,
        _options: &VadDetectionOptions,
    ) -> Result<Box<dyn StreamingVadPort>, AsrPortError> {
        Err(AsrPortError::new(
            crate::ports::asr::AsrPortErrorKind::Unsupported,
            "Streaming VAD is not supported by this engine",
        ))
    }

    /// Acquires a lightweight lease keeping the cached model session alive without
    /// allocating a full streaming detector state machine or sample buffer.
    fn acquire_session_lease(&self, model_path: &Path) -> Result<VadSessionLease, AsrPortError> {
        let mut opts = VadDetectionOptions::streaming_defaults(model_path);
        opts.sample_rate = 16_000;
        self.create_stream_detector(&opts)
            .map(|detector| Box::new(std::sync::Mutex::new(detector)) as VadSessionLease)
    }

    /// Prunes idle cached resources from this engine.
    fn prune_idle(&self, _active_path: Option<&Path>) {}

    /// Prunes a specific cached model path if it has no active leases, leaving
    /// unrelated idle cached models untouched.
    fn prune_idle_path(&self, _path: &Path) {}

    /// Clears all cached resources unconditionally.
    fn clear_cache(&self) {}

    /// Returns the number of cached model sessions/instances currently held.
    fn cached_count(&self) -> usize {
        0
    }
}

/// Discrete speech state transitions emitted during online VAD streaming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VadStreamEvent {
    /// Speech onset detected. `start_sample` denotes the exact sample index
    /// where speech began in the continuous stream.
    SpeechStart { start_sample: usize },
    /// Speech offset detected. `start_sample` and `end_sample` bound the speech utterance.
    SpeechEnd {
        start_sample: usize,
        end_sample: usize,
    },
}

/// Stream-oriented voice activity detector interface.
///
/// Implemented by VAD engine providers (e.g. Silero VAD) to support
/// online/pseudo-streaming speech segmentation chunk by chunk.
pub trait StreamingVadPort: Send {
    /// Feed incoming mono PCM audio samples (typically 16 kHz) to the detector.
    ///
    /// Returns zero or more discrete speech boundary events detected during this chunk.
    fn accept_samples(&mut self, samples: &[f32]) -> Vec<VadStreamEvent>;

    /// Returns whether speech is currently detected in the stream.
    fn is_speech_detected(&self) -> bool;

    /// Resets the detector's internal state for a fresh stream or utterance.
    fn reset(&mut self);
}

/// Composition-time set of VAD engines available on this host, mirroring the
/// `LocalAsrRegistry` builder style.
#[derive(Clone, Default)]
pub struct VadEngineSet {
    engines: Vec<Arc<dyn VadEnginePort>>,
}

impl VadEngineSet {
    pub fn empty() -> Self {
        Self {
            engines: Vec::new(),
        }
    }

    /// Builder-style registration for composition roots.
    pub fn register(mut self, engine: Arc<dyn VadEnginePort>) -> Self {
        self.engines.push(engine);
        self
    }

    pub fn engines(&self) -> &[Arc<dyn VadEnginePort>] {
        &self.engines
    }

    /// Resolves the first engine that can handle a usable `model_path`.
    ///
    /// Returns `None` when the path is absent or nonexistent so callers fall
    /// back to fixed-size chunk segmentation.
    pub fn resolve(&self, model_path: Option<&Path>) -> Option<Arc<dyn VadEnginePort>> {
        let path = model_path?;
        if path.as_os_str().is_empty() || !path.exists() {
            return None;
        }
        self.engines
            .iter()
            .find(|engine| engine.can_handle(path))
            .cloned()
    }

    /// Creates a streaming VAD detector using the first engine capable of handling `options.model_path`.
    pub fn create_stream_detector(
        &self,
        options: &VadDetectionOptions,
    ) -> Result<Box<dyn StreamingVadPort>, AsrPortError> {
        if options.sample_rate != 16_000 {
            return Err(AsrPortError::new(
                crate::ports::asr::AsrPortErrorKind::Unsupported,
                "VAD engine requires 16000 Hz input",
            ));
        }
        let engine = self.resolve(Some(&options.model_path)).ok_or_else(|| {
            AsrPortError::new(
                crate::ports::asr::AsrPortErrorKind::Model,
                format!(
                    "No registered VAD engine can handle model path: {}",
                    options.model_path.display()
                ),
            )
        })?;
        engine.create_stream_detector(options)
    }

    /// Acquires a lightweight session lease from the first engine capable of handling `model_path`.
    pub fn acquire_session_lease(
        &self,
        model_path: &Path,
    ) -> Result<VadSessionLease, AsrPortError> {
        let engine = self.resolve(Some(model_path)).ok_or_else(|| {
            AsrPortError::new(
                crate::ports::asr::AsrPortErrorKind::Model,
                format!(
                    "No registered VAD engine can handle model path: {}",
                    model_path.display()
                ),
            )
        })?;
        engine.acquire_session_lease(model_path)
    }

    /// Prunes idle model sessions across all registered VAD engines.
    pub fn prune_idle(&self, active_path: Option<&Path>) {
        for engine in &self.engines {
            engine.prune_idle(active_path);
        }
    }

    /// Prunes a specific cached VAD model path if it has no active leases.
    pub fn prune_idle_path(&self, path: &Path) {
        for engine in &self.engines {
            engine.prune_idle_path(path);
        }
    }

    /// Clears all cached model sessions across all registered VAD engines.
    pub fn clear(&self) {
        for engine in &self.engines {
            engine.clear_cache();
        }
    }

    /// Returns the total number of cached model sessions across all registered engines.
    pub fn cached_count(&self) -> usize {
        self.engines.iter().map(|e| e.cached_count()).sum()
    }
}

impl fmt::Debug for VadEngineSet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Engine handles are `dyn` trait objects, so derive(Debug) cannot
        // apply; report the composition shape instead.
        formatter
            .debug_struct("VadEngineSet")
            .field("engine_count", &self.engines.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{SpeechSpan, VadDetectionOptions, VadEngineKind, VadEnginePort, VadEngineSet};
    use crate::ports::asr::{AsrPortError, AsrPortErrorKind};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    struct FakeVad;

    impl VadEnginePort for FakeVad {
        fn engine_kind(&self) -> VadEngineKind {
            VadEngineKind::SileroOnnx
        }

        fn can_handle(&self, _model_path: &Path) -> bool {
            true
        }

        fn detect(
            &self,
            _samples: &[f32],
            _sample_rate: u32,
            _options: &VadDetectionOptions,
        ) -> Result<Vec<SpeechSpan>, AsrPortError> {
            Ok(vec![SpeechSpan {
                start_sample: 0,
                end_sample: 1,
                sample_rate: 16_000,
            }])
        }
    }

    #[test]
    fn batch_defaults_match_calibrated_batch_tuning() {
        let options = VadDetectionOptions::batch_defaults("models/silero-vad");

        assert_eq!(options.model_path, PathBuf::from("models/silero-vad"));
        assert_eq!(options.sample_rate, 16_000);
        assert_eq!(options.threshold, 0.50);
        assert_eq!(options.neg_threshold, Some(0.35));
        assert_eq!(options.min_silence_duration, 1.2);
        assert_eq!(options.min_speech_duration, 0.15);
        assert_eq!(options.buffer_seconds, 5.0);
        assert_eq!(options.speech_pad_seconds, 0.25);
        assert_eq!(options.max_speech_duration, 30.0);
        assert_eq!(options.threshold_escalation_duration, 25.0);
    }

    #[test]
    fn streaming_defaults_match_expected_tuning() {
        let options = VadDetectionOptions::streaming_defaults("models/silero-vad");

        assert_eq!(options.model_path, PathBuf::from("models/silero-vad"));
        assert_eq!(options.sample_rate, 16_000);
        assert_eq!(options.threshold, 0.50);
        assert_eq!(options.neg_threshold, Some(0.35));
        assert_eq!(options.min_silence_duration, 0.5);
        assert_eq!(options.min_speech_duration, 0.15);
        assert_eq!(options.buffer_seconds, 5.0);
        assert_eq!(options.speech_pad_seconds, 0.10);
        assert_eq!(options.max_speech_duration, 30.0);
        assert_eq!(options.threshold_escalation_duration, 25.0);
    }

    #[test]
    fn create_stream_detector_rejects_unsupported_sample_rate() {
        let set = VadEngineSet::empty().register(Arc::new(FakeVad));
        let mut options = VadDetectionOptions::streaming_defaults("models/silero-vad");
        options.sample_rate = 8_000;

        let err = match set.create_stream_detector(&options) {
            Err(e) => e,
            Ok(_) => panic!("expected error for unsupported sample rate"),
        };
        assert_eq!(err.kind, AsrPortErrorKind::Unsupported);
        assert!(err.message.contains("16000 Hz"));
    }

    #[test]
    fn speech_span_reports_seconds_from_sample_indices() {
        let span = SpeechSpan {
            start_sample: 16_000,
            end_sample: 48_000,
            sample_rate: 16_000,
        };

        assert_eq!(span.start_time(), 1.0);
        assert_eq!(span.duration(), 2.0);
        assert_eq!(span.end_time(), 3.0);
        assert_eq!(span.slice_samples(&vec![0.0; 40_000]).len(), 24_000);
    }

    #[test]
    fn speech_span_slice_clamps_out_of_bounds_indices() {
        let span = SpeechSpan {
            start_sample: 10,
            end_sample: 100,
            sample_rate: 16_000,
        };
        let samples = [0.0f32; 20];

        assert_eq!(span.slice_samples(&samples).len(), 10);
    }

    #[test]
    fn empty_set_resolves_nothing() {
        assert!(
            VadEngineSet::empty()
                .resolve(Some(Path::new("missing")))
                .is_none()
        );
    }

    #[test]
    fn resolve_rejects_missing_and_empty_paths() {
        let set = VadEngineSet::empty().register(Arc::new(FakeVad));

        assert!(set.resolve(None).is_none());
        assert!(set.resolve(Some(Path::new(""))).is_none());
        assert!(
            set.resolve(Some(Path::new("definitely/not/a/model.onnx")))
                .is_none()
        );
    }

    #[test]
    fn resolve_returns_the_first_engine_that_handles_the_model() {
        let set = VadEngineSet::empty().register(Arc::new(FakeVad));
        let existing = std::env::temp_dir();

        let resolved = set.resolve(Some(&existing)).expect("engine resolves");

        assert_eq!(resolved.engine_kind(), VadEngineKind::SileroOnnx);
    }

    #[test]
    fn detect_errors_carry_the_port_error_contract() {
        let error = AsrPortError::new(AsrPortErrorKind::Unsupported, "rate");

        assert_eq!(error.kind, AsrPortErrorKind::Unsupported);
        assert_eq!(error.code(), "UNSUPPORTED");
    }
}

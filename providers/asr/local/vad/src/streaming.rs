use crate::runners::VadModelRunner;
use crate::state_machine::UniversalVadStateMachine;
use sona_core::ports::vad::{StreamingVadPort, VadDetectionOptions, VadStreamEvent};

/// Native ONNX streaming VAD adapter implementing [`StreamingVadPort`].
///
/// Buffers incoming audio samples, executes incremental recurrent inference on complete
/// windows via [`VadModelRunner::step`], and feeds probabilities into [`UniversalVadStateMachine`].
pub struct NativeStreamingVad {
    // Field order matters: refresh `last_used_at` before `runner` releases its session Arc.
    _touch_on_drop: Option<crate::engine::TouchOnDrop>,
    runner: Box<dyn VadModelRunner>,
    state_machine: UniversalVadStateMachine,
    buffer: Vec<f32>,
    window_size: usize,
    frame_delay_samples: usize,
    error_throttler: sona_core::runtime::logging::LogThrottler,
}

impl NativeStreamingVad {
    pub fn new(
        runner: Box<dyn VadModelRunner>,
        options: &VadDetectionOptions,
        sample_rate: u32,
    ) -> Self {
        let window_size = runner.window_size();
        let frame_delay_samples = runner.frame_delay_samples();
        let state_machine = UniversalVadStateMachine::new(options, sample_rate);
        Self {
            _touch_on_drop: None,
            runner,
            state_machine,
            buffer: Vec::with_capacity(window_size * 2),
            window_size,
            frame_delay_samples,
            error_throttler: sona_core::runtime::logging::LogThrottler::new(
                std::time::Duration::from_secs(1),
            ),
        }
    }

    pub(crate) fn with_touch_on_drop(mut self, touch: crate::engine::TouchOnDrop) -> Self {
        self._touch_on_drop = Some(touch);
        self
    }

    fn adjust_event(&self, event: VadStreamEvent) -> VadStreamEvent {
        if self.frame_delay_samples == 0 {
            return event;
        }
        match event {
            VadStreamEvent::SpeechStart { start_sample } => VadStreamEvent::SpeechStart {
                start_sample: start_sample.saturating_sub(self.frame_delay_samples),
            },
            VadStreamEvent::SpeechEnd {
                start_sample,
                end_sample,
            } => VadStreamEvent::SpeechEnd {
                start_sample: start_sample.saturating_sub(self.frame_delay_samples),
                end_sample: end_sample.saturating_sub(self.frame_delay_samples),
            },
        }
    }
}
impl StreamingVadPort for NativeStreamingVad {
    fn accept_samples(&mut self, samples: &[f32]) -> Vec<VadStreamEvent> {
        if self.window_size == 0 {
            return Vec::new();
        }
        self.buffer.extend_from_slice(samples);

        let mut events = Vec::new();
        let full_windows = self.buffer.len() / self.window_size;
        for i in 0..full_windows {
            let start = i * self.window_size;
            let chunk = &self.buffer[start..start + self.window_size];
            let prob = match self.runner.step(chunk) {
                Ok(prob) => prob,
                Err(err) => {
                    if let Some(suppressed) =
                        self.error_throttler.should_log(std::time::Instant::now())
                    {
                        if suppressed > 0 {
                            log::warn!(
                                "VAD streaming step inference failed: {err} (suppressed {suppressed} errors in last 1s)"
                            );
                        } else {
                            log::warn!("VAD streaming step inference failed: {err}");
                        }
                    }
                    0.0
                }
            };
            events.extend(
                self.state_machine
                    .accept_prob(prob, self.window_size)
                    .into_iter()
                    .map(|event| self.adjust_event(event)),
            );
        }
        if full_windows > 0 {
            self.buffer.drain(..full_windows * self.window_size);
        }
        events
    }

    fn is_speech_detected(&self) -> bool {
        self.state_machine.is_speech_active()
    }

    fn reset(&mut self) {
        self.buffer.clear();
        self.runner.reset_state();
        self.state_machine.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::ports::asr::AsrPortError;

    struct MockRunner {
        window_size: usize,
        prob_sequence: Vec<f32>,
        idx: usize,
    }

    impl VadModelRunner for MockRunner {
        fn window_size(&self) -> usize {
            self.window_size
        }
        fn step(&mut self, _chunk: &[f32]) -> Result<f32, AsrPortError> {
            let p = self.prob_sequence.get(self.idx).copied().unwrap_or(0.0);
            self.idx += 1;
            Ok(p)
        }
        fn predict_probs_batch(&mut self, _samples: &[f32]) -> Result<Vec<f32>, AsrPortError> {
            Ok(self.prob_sequence.clone())
        }
        fn reset_state(&mut self) {
            self.idx = 0;
        }
    }

    #[test]
    fn streaming_buffers_and_tracks_speech_state() {
        let opts = VadDetectionOptions::streaming_defaults("mock.onnx");
        let runner = Box::new(MockRunner {
            window_size: 512,
            prob_sequence: vec![0.1, 0.1, 0.9, 0.9, 0.9, 0.9, 0.9, 0.1, 0.1],
            idx: 0,
        });

        let mut stream = NativeStreamingVad::new(runner, &opts, 16_000);
        assert!(!stream.is_speech_detected());

        // Feed 1024 samples (2 frames of 0.1)
        let events = stream.accept_samples(&vec![0.0; 1024]);
        assert_eq!(events, vec![]);
        assert!(!stream.is_speech_detected());

        // Feed 2560 samples (5 frames of 0.9 -> reaches min_speech 150ms -> speech detected!)
        let events = stream.accept_samples(&vec![0.0; 2560]);
        assert_eq!(
            events,
            vec![VadStreamEvent::SpeechStart { start_sample: 1024 }]
        );
        assert!(stream.is_speech_detected());
        // Reset clears speech detection
        stream.reset();
        assert!(!stream.is_speech_detected());
    }

    struct DelayedMockRunner {
        window_size: usize,
        delay: usize,
        probs: Vec<f32>,
        idx: usize,
    }

    impl VadModelRunner for DelayedMockRunner {
        fn window_size(&self) -> usize {
            self.window_size
        }
        fn frame_delay_samples(&self) -> usize {
            self.delay
        }
        fn step(&mut self, _chunk: &[f32]) -> Result<f32, AsrPortError> {
            let p = self.probs.get(self.idx).copied().unwrap_or(0.0);
            self.idx += 1;
            Ok(p)
        }
        fn predict_probs_batch(&mut self, _samples: &[f32]) -> Result<Vec<f32>, AsrPortError> {
            Ok(self.probs.clone())
        }
        fn reset_state(&mut self) {
            self.idx = 0;
        }
    }

    #[test]
    fn streaming_compensates_runner_frame_delay_samples() {
        let mut opts = VadDetectionOptions::streaming_defaults("mock.onnx");
        opts.min_speech_duration = 0.02;
        opts.speech_pad_seconds = 0.0;
        let runner = Box::new(DelayedMockRunner {
            window_size: 160,
            delay: 320,
            probs: vec![0.0, 0.0, 0.9, 0.9, 0.9],
            idx: 0,
        });
        let mut stream = NativeStreamingVad::new(runner, &opts, 16_000);
        let events = stream.accept_samples(&vec![0.0; 160 * 5]);
        assert_eq!(
            events,
            vec![VadStreamEvent::SpeechStart { start_sample: 0 }]
        );
    }
}

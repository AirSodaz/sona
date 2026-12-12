use std::ops::Range;

use crate::ports::asr::BatchSegmentationMode;
use crate::ports::vad::{SpeechSpan, VadDetectionOptions, VadEnginePort};

/// Mono PCM sample rate used by local batch segmentation.
pub const BATCH_SEGMENTATION_SAMPLE_RATE: u32 = 16_000;
const FIXED_CHUNK_DURATION_SECONDS: f32 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub struct AudioSegment<S = Vec<f32>> {
    pub samples: S,
    pub start_time: f32,
    pub duration: f32,
}

impl<S> AudioSegment<S> {
    pub fn end_time(&self) -> f32 {
        self.start_time + self.duration
    }
}

/// A half-open range on the input timeline, with the same rounded times as
/// owned segments. The range belongs to the detection rate, not necessarily
/// the model rate when a provider resamples for VAD.
pub type AudioSegmentRange = AudioSegment<Range<usize>>;

impl AudioSegmentRange {
    pub fn new(samples: Range<usize>, sample_rate: u32) -> Self {
        let rate = sample_rate.max(1) as f32;
        Self {
            start_time: samples.start as f32 / rate,
            duration: samples.len() as f32 / rate,
            samples,
        }
    }
}

fn materialize(samples: &[f32], ranges: Vec<AudioSegmentRange>) -> Vec<AudioSegment> {
    ranges
        .into_iter()
        .map(|range| AudioSegment {
            samples: samples[range.samples].to_vec(),
            start_time: range.start_time,
            duration: range.duration,
        })
        .collect()
}

fn whole_range(len: usize, sample_rate: u32) -> Vec<AudioSegmentRange> {
    if len == 0 {
        return Vec::new();
    }
    vec![AudioSegmentRange::new(0..len, sample_rate)]
}

pub fn whole_audio_segment(samples: &[f32], sample_rate: u32) -> Vec<AudioSegment> {
    materialize(samples, whole_range(samples.len(), sample_rate))
}

fn fixed_chunk_ranges(len: usize, sample_rate: u32, chunk_duration: f32) -> Vec<AudioSegmentRange> {
    let chunk_size = (sample_rate as f32 * chunk_duration) as usize;
    if chunk_size == 0 {
        return Vec::new();
    }
    (0..len)
        .step_by(chunk_size)
        .map(|start| {
            let end = start.saturating_add(chunk_size).min(len);
            AudioSegmentRange::new(start..end, sample_rate)
        })
        .collect()
}

pub fn fixed_chunk_audio(
    samples: &[f32],
    sample_rate: u32,
    chunk_duration: f32,
) -> Vec<AudioSegment> {
    materialize(
        samples,
        fixed_chunk_ranges(samples.len(), sample_rate, chunk_duration),
    )
}

/// Returns owned PCM for callers that need segments independent of the input.
/// Inference providers should prefer [`plan_batch_audio`] and borrow each slice.
pub fn segment_batch_audio(
    samples: &[f32],
    sample_rate: u32,
    batch_segmentation_mode: BatchSegmentationMode,
    vad_engine: Option<&dyn VadEnginePort>,
    vad_options: &VadDetectionOptions,
) -> Vec<AudioSegment> {
    materialize(
        samples,
        plan_batch_audio(
            samples,
            sample_rate,
            batch_segmentation_mode,
            vad_engine,
            vad_options,
        ),
    )
}

/// Splits batch audio according to the requested segmentation mode.
///
/// `Whole` returns a single full-length segment. `Vad` runs the resolved VAD
/// engine when present and otherwise falls back to fixed chunks; an engine
/// failure also falls back to fixed chunks while an empty detection result is
/// preserved (silent audio yields no segments).
pub fn plan_batch_audio(
    samples: &[f32],
    sample_rate: u32,
    batch_segmentation_mode: BatchSegmentationMode,
    vad_engine: Option<&dyn VadEnginePort>,
    vad_options: &VadDetectionOptions,
) -> Vec<AudioSegmentRange> {
    match batch_segmentation_mode {
        BatchSegmentationMode::Whole => whole_range(samples.len(), sample_rate),
        BatchSegmentationMode::Vad => {
            match vad_engine
                .and_then(|engine| match engine.detect(samples, sample_rate, vad_options) {
                    Ok(spans) => Some(spans),
                    Err(error) => {
                        log::warn!(
                            "[BatchASR] vad_detection_failed fallback=fixed_chunks sample_rate={sample_rate} samples={} detail={}",
                            samples.len(),
                            crate::runtime::logging::sanitize_log_text(&error.to_string())
                        );
                        None
                    }
                })
            {
                Some(spans) => {
                    let max_raw_seconds = (vad_options.max_speech_duration
                        - 2.0 * vad_options.speech_pad_seconds)
                        .max(1.0);
                    let split_spans =
                        split_long_spans(samples, sample_rate, spans, max_raw_seconds);
                    padded_ranges(
                        samples.len(),
                        split_spans,
                        sample_rate,
                        vad_options.speech_pad_seconds,
                    )
                }
                None => fixed_chunk_ranges(samples.len(), sample_rate, FIXED_CHUNK_DURATION_SECONDS),
            }
        }
    }
}

/// Split long spans at an RMS-detected micro-pause, or hard-cut if energy is
/// uniform. Append each piece once, regardless of the number of cuts.
pub fn split_long_spans(
    samples: &[f32],
    sample_rate: u32,
    spans: Vec<SpeechSpan>,
    max_span_seconds: f32,
) -> Vec<SpeechSpan> {
    if sample_rate == 0 || max_span_seconds <= 0.0 || !max_span_seconds.is_finite() {
        return spans;
    }

    let mut result = Vec::with_capacity(spans.len());
    let window_size = ((sample_rate as f32 * 0.05).round() as usize).max(1);
    let limit = (max_span_seconds * sample_rate as f32).round() as usize;
    let search_offset = ((max_span_seconds - 10.0).max(0.0) * sample_rate as f32).round() as usize;
    for mut span in spans {
        while span.duration() > max_span_seconds
            && span.end_sample.saturating_sub(span.start_sample) > 1
        {
            let hard_cut = span.start_sample.saturating_add(limit);
            let start = span.start_sample.saturating_add(search_offset);
            let end = hard_cut.min(span.end_sample).min(samples.len());
            let cut = pause_center(samples, start, end, window_size)
                .unwrap_or(hard_cut)
                .clamp(span.start_sample + 1, span.end_sample - 1);
            result.push(SpeechSpan {
                end_sample: cut,
                ..span
            });
            span.start_sample = cut;
        }
        result.push(span);
    }
    result
}

/// Track the mean and first minimum in input order without retaining windows.
fn pause_center(samples: &[f32], start: usize, end: usize, window_size: usize) -> Option<usize> {
    let windows = samples.get(start..end)?.chunks_exact(window_size);
    let count = windows.len();
    if count == 0 {
        return None;
    }
    let mut sum = 0.0_f32;
    let mut min_rms = f32::MAX;
    let mut best_center = None;
    for (index, window) in windows.enumerate() {
        let sum_sq: f64 = window.iter().map(|&x| (x as f64) * (x as f64)).sum();
        let rms = (sum_sq / window_size as f64).sqrt() as f32;
        sum += rms;
        if rms < min_rms {
            min_rms = rms;
            best_center = Some(start + index * window_size + window_size / 2);
        }
    }
    let avg_rms = sum / count as f32;
    if avg_rms == 0.0 || min_rms >= avg_rms * 0.95 {
        None
    } else {
        best_center
    }
}

/// Applies symmetric speech padding to spans while splitting overlapping inter-span
/// gaps evenly at the midpoint to prevent double-transcription.
pub fn pad_and_clamp_spans(
    samples: &[f32],
    spans: Vec<SpeechSpan>,
    sample_rate: u32,
    pad_seconds: f32,
) -> Vec<AudioSegment> {
    materialize(
        samples,
        padded_ranges(samples.len(), spans, sample_rate, pad_seconds),
    )
}

fn padded_ranges(
    total_samples: usize,
    spans: Vec<SpeechSpan>,
    sample_rate: u32,
    pad_seconds: f32,
) -> Vec<AudioSegmentRange> {
    if spans.is_empty() || sample_rate == 0 {
        return Vec::new();
    }

    let pad_samples = (pad_seconds * sample_rate as f32).round() as usize;

    let mut starts: Vec<usize> = spans
        .iter()
        .map(|s| s.start_sample.saturating_sub(pad_samples))
        .collect();
    let mut ends: Vec<usize> = spans
        .iter()
        .map(|s| s.end_sample.saturating_add(pad_samples).min(total_samples))
        .collect();

    for i in 0..spans.len().saturating_sub(1) {
        if ends[i] > starts[i + 1] {
            let gap = spans[i + 1]
                .start_sample
                .saturating_sub(spans[i].end_sample);
            let mid = spans[i].end_sample + gap / 2;
            ends[i] = mid.min(total_samples);
            starts[i + 1] = mid.min(total_samples);
        }
    }

    spans
        .iter()
        .enumerate()
        .filter_map(|(i, _)| {
            let start = starts[i];
            let end = ends[i].max(start);
            if end == start {
                return None;
            }
            Some(AudioSegmentRange::new(start..end, sample_rate))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        AudioSegment, BATCH_SEGMENTATION_SAMPLE_RATE, fixed_chunk_audio, pad_and_clamp_spans,
        plan_batch_audio, segment_batch_audio, split_long_spans, whole_audio_segment,
    };
    use crate::ports::asr::{AsrPortError, BatchSegmentationMode};
    use crate::ports::vad::{SpeechSpan, VadDetectionOptions, VadEngineKind, VadEnginePort};
    use std::path::Path;

    struct FakeVad {
        result: Result<Vec<SpeechSpan>, ()>,
    }

    impl FakeVad {
        fn ok(spans: Vec<SpeechSpan>) -> Self {
            Self { result: Ok(spans) }
        }

        fn failing() -> Self {
            Self { result: Err(()) }
        }
    }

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
            sample_rate: u32,
            _options: &VadDetectionOptions,
        ) -> Result<Vec<SpeechSpan>, AsrPortError> {
            self.result
                .clone()
                .map_err(|()| AsrPortError::runtime("fake vad failure"))
                .map(|spans| {
                    spans
                        .into_iter()
                        .map(|span| SpeechSpan {
                            sample_rate,
                            ..span
                        })
                        .collect()
                })
        }
    }

    fn vad_options() -> VadDetectionOptions {
        VadDetectionOptions::batch_defaults("unused")
    }

    #[test]
    fn batch_ranges_preserve_exact_sample_offsets_and_rounding() {
        let samples = vec![0.0; 100_031];
        let engine = FakeVad::ok(vec![
            SpeechSpan {
                start_sample: 1,
                end_sample: 11_111,
                sample_rate: 16_000,
            },
            SpeechSpan {
                start_sample: 11_118,
                end_sample: 99_999,
                sample_rate: 16_000,
            },
        ]);
        let ranges = plan_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Vad,
            Some(&engine),
            &vad_options(),
        );
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].samples, 0..11_114);
        assert_eq!(ranges[1].samples, 11_114..samples.len());
        assert_eq!(
            ranges[1].end_time(),
            11_114.0_f32 / 16_000.0 + 88_917.0_f32 / 16_000.0
        );
        assert_eq!(
            samples[ranges[1].samples.clone()].as_ptr(),
            samples[11_114..].as_ptr()
        );
    }

    #[test]
    #[ignore = "manual CPU and PCM storage measurement"]
    fn measure_batch_segmentation() {
        use std::{hint::black_box, time::Instant};
        let samples = vec![0.25; 16_000 * 600];
        let options = vad_options();
        for mode in [BatchSegmentationMode::Whole, BatchSegmentationMode::Vad] {
            let start = Instant::now();
            let owned = segment_batch_audio(&samples, 16_000, mode, None, &options);
            let owned_elapsed = start.elapsed();
            let start = Instant::now();
            let ranges = plan_batch_audio(&samples, 16_000, mode, None, &options);
            let planned_elapsed = start.elapsed();
            assert_eq!(owned.len(), ranges.len());
            for (segment, range) in black_box(&owned).iter().zip(black_box(&ranges)) {
                assert_eq!(segment.samples, samples[range.samples.clone()]);
                assert_eq!(segment.end_time(), range.end_time());
            }
            println!(
                "mode={mode:?} pcm_bytes={} range_bytes={} owned={owned_elapsed:?} plan={planned_elapsed:?}",
                std::mem::size_of_val(samples.as_slice()),
                std::mem::size_of_val(ranges.as_slice())
            );
        }
    }

    #[test]
    fn batch_whole_segmentation_uses_one_full_audio_segment() {
        let samples = vec![0.0; 16_000 * 65];
        let segments = segment_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Whole,
            None,
            &vad_options(),
        );

        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start_time, 0.0);
        assert_eq!(segments[0].duration, 65.0);
        assert_eq!(segments[0].samples.len(), samples.len());
    }

    #[test]
    fn batch_vad_segmentation_falls_back_to_fixed_chunks_without_engine() {
        let samples = vec![0.0; 16_000 * 65];
        let segments = segment_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Vad,
            None,
            &vad_options(),
        );

        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].start_time, 0.0);
        assert_eq!(segments[0].duration, 30.0);
        assert_eq!(segments[1].start_time, 30.0);
        assert_eq!(segments[1].duration, 30.0);
        assert_eq!(segments[2].start_time, 60.0);
        assert_eq!(segments[2].duration, 5.0);
    }

    #[test]
    fn batch_vad_segmentation_falls_back_to_fixed_chunks_on_engine_failure() {
        let samples = vec![0.0; 16_000 * 65];
        let engine = FakeVad::failing();
        let segments = segment_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Vad,
            Some(&engine),
            &vad_options(),
        );

        assert_eq!(segments.len(), 3);
        assert_eq!(segments[2].duration, 5.0);
    }

    #[test]
    fn batch_vad_segmentation_slices_samples_at_detected_spans() {
        let samples: Vec<f32> = (0..16_000 * 10).map(|s| s as f32).collect();
        let engine = FakeVad::ok(vec![
            SpeechSpan {
                start_sample: 16_000,
                end_sample: 48_000,
                sample_rate: 16_000,
            },
            SpeechSpan {
                start_sample: 96_000,
                end_sample: 112_000,
                sample_rate: 16_000,
            },
        ]);
        let segments = segment_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Vad,
            Some(&engine),
            &vad_options(),
        );

        assert_eq!(segments.len(), 2);
        // Span 0: 16000 - 4000 = 12000 (0.75s), 48000 + 4000 = 52000 (3.25s), duration = 2.5s
        assert_eq!(segments[0].start_time, 0.75);
        assert_eq!(segments[0].duration, 2.5);
        assert_eq!(segments[0].samples[0], 12_000.0);
        assert_eq!(*segments[0].samples.last().unwrap(), 51_999.0);
        // Span 1: 96000 - 4000 = 92000 (5.75s), 112000 + 4000 = 116000 (7.25s), duration = 1.5s
        assert_eq!(segments[1].start_time, 5.75);
        assert_eq!(segments[1].duration, 1.5);
        assert_eq!(segments[1].samples[0], 92_000.0);
        assert_eq!(*segments[1].samples.last().unwrap(), 115_999.0);
    }

    #[test]
    fn pad_and_clamp_spans_expands_isolated_span() {
        let sample_rate = 16_000;
        let samples = vec![1.0; sample_rate as usize * 4];
        let span = SpeechSpan {
            start_sample: 16_000,
            end_sample: 32_000,
            sample_rate,
        };
        let segments = pad_and_clamp_spans(&samples, vec![span], sample_rate, 0.25);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start_time, 0.75);
        assert_eq!(segments[0].duration, 1.5);
        assert_eq!(segments[0].samples.len(), 24_000);

        let edge_span = SpeechSpan {
            start_sample: 1_000,
            end_sample: 8_000,
            sample_rate,
        };
        let edge_segments = pad_and_clamp_spans(&samples, vec![edge_span], sample_rate, 0.25);
        assert_eq!(edge_segments.len(), 1);
        assert_eq!(edge_segments[0].start_time, 0.0);
        assert_eq!(edge_segments[0].samples.len(), 12_000);
    }

    #[test]
    fn pad_and_clamp_spans_halves_close_spans_without_overlap() {
        let sample_rate = 16_000;
        let total_samples = sample_rate as usize * 10;
        let samples: Vec<f32> = (0..total_samples).map(|i| i as f32).collect();

        let spans = vec![
            SpeechSpan {
                start_sample: 16_000,
                end_sample: 32_000,
                sample_rate,
            },
            SpeechSpan {
                start_sample: 33_600,
                end_sample: 48_000,
                sample_rate,
            },
        ];

        let segments = pad_and_clamp_spans(&samples, spans, sample_rate, 0.25);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].start_time, 0.75);
        assert_eq!(segments[0].duration, (32_800 - 12_000) as f32 / 16_000.0);
        assert_eq!(segments[0].samples.len(), 32_800 - 12_000);

        assert_eq!(segments[1].start_time, 2.05);
        assert_eq!(segments[1].duration, (52_000 - 32_800) as f32 / 16_000.0);
        assert_eq!(segments[1].samples.len(), 52_000 - 32_800);

        assert_eq!(segments[0].end_time(), segments[1].start_time);
    }

    #[test]
    fn split_long_spans_breaks_at_rms_minimum() {
        let sample_rate = 16_000;
        let total_samples = sample_rate as usize * 35;
        let mut samples = vec![0.8f32; total_samples];

        // Micro-pause dip at 25s
        let dip_start = sample_rate as usize * 25;
        let dip_end = dip_start + 6_400; // 400ms
        for s in &mut samples[dip_start..dip_end] {
            *s = 0.0;
        }

        let long_span = SpeechSpan {
            start_sample: 0,
            end_sample: total_samples,
            sample_rate,
        };

        let split_spans = split_long_spans(&samples, sample_rate, vec![long_span], 29.5);
        assert_eq!(split_spans.len(), 2);
        assert!(split_spans[0].duration() <= 29.5);
        assert!(split_spans[1].duration() <= 29.5);

        let split_sec = split_spans[0].end_time();
        assert!(
            (24.8..=25.4).contains(&split_sec),
            "expected split around 25.0s dip, got {split_sec}"
        );
        assert_eq!(split_spans[0].end_sample, split_spans[1].start_sample);
    }

    #[test]
    fn long_uniform_span_uses_constant_stack_and_preserves_remainder() {
        let samples = vec![0.75; 100_007];
        let span = SpeechSpan {
            start_sample: 0,
            end_sample: samples.len(),
            sample_rate: 10,
        };
        let pieces = split_long_spans(&samples, 10, vec![span], 1.0);
        assert_eq!(pieces.len(), 10_001);
        for (i, piece) in pieces.iter().enumerate() {
            assert_eq!(piece.start_sample, i * 10);
            assert_eq!(piece.end_sample, (i * 10 + 10).min(samples.len()));
        }
    }

    #[test]
    fn repeated_pauses_choose_first_minimum_and_restart_from_the_cut() {
        let mut samples = vec![1.0; 3_500];
        samples[400..410].fill(0.0);
        samples[1_805..1_815].fill(0.0);
        let span = SpeechSpan {
            start_sample: 0,
            end_sample: samples.len(),
            sample_rate: 100,
        };
        let pieces = split_long_spans(&samples, 100, vec![span], 15.0);
        // The first dip precedes the ten-second search window, so hard-cut at 15s.
        assert_eq!(pieces[0].end_sample, 1_500);
        assert_eq!(pieces[1].end_sample, 3_000);
        samples[1_000..1_010].fill(0.0);
        samples[1_802..1_812].fill(0.0);
        let pieces = split_long_spans(&samples, 100, vec![span], 15.0);
        assert_eq!(
            pieces.iter().map(|s| s.end_sample).collect::<Vec<_>>(),
            [1_002, 1_804, 3_304, 3_500]
        );
        assert!(
            pieces
                .windows(2)
                .all(|p| p[0].end_sample == p[1].start_sample)
        );
    }

    #[test]
    fn sub_sample_limit_never_splits_an_indivisible_sample() {
        let span = SpeechSpan {
            start_sample: 0,
            end_sample: 3,
            sample_rate: 10,
        };
        let pieces = split_long_spans(&[0.0; 3], 10, vec![span], 0.01);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[2].end_sample, 3);
    }

    #[test]
    fn batch_vad_segmentation_keeps_empty_detection_results() {
        let samples = vec![0.0; 16_000 * 65];
        let engine = FakeVad::ok(Vec::new());
        let segments = segment_batch_audio(
            &samples,
            16_000,
            BatchSegmentationMode::Vad,
            Some(&engine),
            &vad_options(),
        );

        assert!(segments.is_empty());
    }

    #[test]
    fn fixed_chunk_audio_handles_empty_input_and_zero_chunk_size() {
        assert!(fixed_chunk_audio(&[], 16_000, 30.0).is_empty());
        assert!(fixed_chunk_audio(&[0.0], 0, 30.0).is_empty());
    }

    #[test]
    fn whole_audio_segment_handles_empty_input() {
        assert!(whole_audio_segment(&[], 16_000).is_empty());
    }

    #[test]
    fn audio_segment_end_time_adds_duration_to_start() {
        let segment = AudioSegment {
            samples: vec![0.0; 16_000],
            start_time: 2.5,
            duration: 1.0,
        };

        assert_eq!(segment.end_time(), 3.5);
    }

    #[test]
    fn batch_sample_rate_is_the_historical_16khz() {
        assert_eq!(BATCH_SEGMENTATION_SAMPLE_RATE, 16_000);
    }
}

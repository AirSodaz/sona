use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudioResampleError {
    #[error("Sample rate cannot be zero")]
    ZeroSampleRate,
    #[error("Failed to create resampler: {0}")]
    CreateResampler(String),
    #[error("Input adapter error: {0}")]
    InputAdapter(String),
    #[error("Output adapter error: {0}")]
    OutputAdapter(String),
    #[error("Resampling process error: {0}")]
    Process(String),
    #[error("Resampling flush error: {0}")]
    Flush(String),
}

/// Resample mono audio samples from `input_sample_rate` to `target_sample_rate`.
///
/// If `input_sample_rate == target_sample_rate`, samples are returned as-is.
pub fn resample_mono_to_target(
    samples: &[f32],
    input_sample_rate: u32,
    target_sample_rate: u32,
) -> Result<Vec<f32>, AudioResampleError> {
    let mut output = Vec::new();
    let mut resampler = StreamingMonoResampler::new(input_sample_rate, target_sample_rate)?;
    resampler.push(samples, &mut |chunk| output.extend_from_slice(chunk))?;
    resampler.finish(&mut |chunk| output.extend_from_slice(chunk))?;
    Ok(output)
}

/// Keeps filter state across decoder packets and bounds PCM buffering to one FFT block.
pub struct StreamingMonoResampler {
    resampler: Option<Fft<f32>>,
    input: Vec<f32>,
    output: Vec<f32>,
    input_rate: u32,
    target_rate: u32,
    input_count: usize,
    emitted: usize,
    delay: usize,
}

impl StreamingMonoResampler {
    pub fn new(input_rate: u32, target_rate: u32) -> Result<Self, AudioResampleError> {
        if input_rate == 0 || target_rate == 0 {
            return Err(AudioResampleError::ZeroSampleRate);
        }
        let resampler = if input_rate == target_rate {
            None
        } else {
            Some(
                Fft::<f32>::new(
                    input_rate as usize,
                    target_rate as usize,
                    1024,
                    1,
                    FixedSync::Input,
                )
                .map_err(|error| AudioResampleError::CreateResampler(error.to_string()))?,
            )
        };
        let delay = resampler
            .as_ref()
            .map_or(0, |resampler| resampler.output_delay());
        let capacity = resampler
            .as_ref()
            .map_or(0, |resampler| resampler.output_frames_max());
        Ok(Self {
            resampler,
            input: Vec::new(),
            output: vec![0.0; capacity],
            input_rate,
            target_rate,
            input_count: 0,
            emitted: 0,
            delay,
        })
    }

    pub fn push(
        &mut self,
        mut samples: &[f32],
        emit: &mut impl FnMut(&[f32]),
    ) -> Result<(), AudioResampleError> {
        self.input_count += samples.len();
        if self.resampler.is_none() {
            emit(samples);
            self.emitted += samples.len();
            return Ok(());
        }
        while !samples.is_empty() {
            let needed = self.resampler.as_ref().unwrap().input_frames_next();
            let take = samples.len().min(needed - self.input.len());
            self.input.extend_from_slice(&samples[..take]);
            samples = &samples[take..];
            if self.input.len() == needed {
                self.process(needed, usize::MAX, emit)?;
            }
        }
        Ok(())
    }

    fn process(
        &mut self,
        frames: usize,
        limit: usize,
        emit: &mut impl FnMut(&[f32]),
    ) -> Result<(), AudioResampleError> {
        let resampler = self.resampler.as_mut().unwrap();
        let needed = resampler.input_frames_next();
        self.input.resize(needed, 0.0);
        let indexing = (frames < needed).then(|| rubato::Indexing::new().partial_len(frames));
        let input = InterleavedSlice::new(&self.input, 1, needed)
            .map_err(|error| AudioResampleError::InputAdapter(error.to_string()))?;
        let capacity = self.output.len();
        let mut output = InterleavedSlice::new_mut(&mut self.output, 1, capacity)
            .map_err(|error| AudioResampleError::OutputAdapter(error.to_string()))?;
        let (_, written) = resampler
            .process_into_buffer(&input, &mut output, indexing.as_ref())
            .map_err(|error| AudioResampleError::Process(error.to_string()))?;
        let skip = self.delay.min(written);
        self.delay -= skip;
        let count = (written - skip).min(limit.saturating_sub(self.emitted));
        emit(&self.output[skip..skip + count]);
        self.emitted += count;
        self.input.clear();
        Ok(())
    }

    pub fn finish(mut self, emit: &mut impl FnMut(&[f32])) -> Result<(), AudioResampleError> {
        if self.resampler.is_none() || self.input_count == 0 {
            return Ok(());
        }
        let expected =
            ((self.input_count as f64 * self.target_rate as f64 / self.input_rate as f64).round()
                as usize)
                .max(1);
        if !self.input.is_empty() {
            self.process(self.input.len(), expected, emit)?;
        }
        while self.emitted < expected {
            let frames = self.resampler.as_ref().unwrap().input_frames_next();
            self.process(frames, expected, emit)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resample_passthrough_when_same_rate() {
        let input = vec![0.1, 0.2, -0.3, 0.5];
        let resampled = resample_mono_to_target(&input, 16000, 16000).unwrap();
        assert_eq!(input, resampled);
    }

    #[test]
    fn test_resample_empty_input() {
        let input: Vec<f32> = Vec::new();
        let resampled = resample_mono_to_target(&input, 48000, 16000).unwrap();
        assert!(resampled.is_empty());
    }

    #[test]
    fn test_resample_zero_rate_fails() {
        let input = vec![0.1, 0.2];
        assert!(resample_mono_to_target(&input, 0, 16000).is_err());
        assert!(resample_mono_to_target(&input, 16000, 0).is_err());
    }

    #[test]
    fn test_resample_48k_to_16k() {
        // 1 second of 48kHz audio = 48000 samples
        let input = vec![0.5_f32; 48000];
        let resampled = resample_mono_to_target(&input, 48000, 16000).unwrap();
        assert_eq!(resampled.len(), 16000);
    }

    #[test]
    fn test_resample_44k1_to_16k() {
        // 1 second of 44100Hz audio
        let input = vec![0.2_f32; 44100];
        let resampled = resample_mono_to_target(&input, 44100, 16000).unwrap();
        assert_eq!(resampled.len(), 16000);
    }

    #[test]
    fn test_resample_short_input_non_empty() {
        let input = vec![0.5_f32];
        let resampled = resample_mono_to_target(&input, 48000, 16000).unwrap();
        assert_eq!(resampled.len(), 1);
    }
    #[test]
    fn packet_boundaries_preserve_samples_length_and_silence_timeline() {
        for (input_rate, target_rate) in [(48000, 16000), (44100, 16000), (16000, 24000)] {
            let mut input = vec![0.0; input_rate / 2];
            input.extend(vec![0.5; input_rate / 2 + 137]);
            let reference =
                resample_mono_to_target(&input, input_rate as u32, target_rate as u32).unwrap();
            for packet_size in [1, 137, 1024, 8191] {
                let mut actual = Vec::new();
                let mut resampler =
                    StreamingMonoResampler::new(input_rate as u32, target_rate as u32).unwrap();
                for packet in input.chunks(packet_size) {
                    resampler
                        .push(packet, &mut |chunk| actual.extend_from_slice(chunk))
                        .unwrap();
                    assert!(
                        resampler.input.len()
                            < resampler.resampler.as_ref().unwrap().input_frames_max()
                    );
                }
                resampler
                    .finish(&mut |chunk| actual.extend_from_slice(chunk))
                    .unwrap();
                assert_eq!(actual, reference);
                assert_eq!(
                    actual.len(),
                    (input.len() as f64 * target_rate as f64 / input_rate as f64).round() as usize
                );
                assert!(
                    actual[..target_rate / 2 - 1024]
                        .iter()
                        .all(|sample| sample.abs() < 0.001)
                );
                assert!((actual[target_rate / 2 + 1024] - 0.5).abs() < 0.001);
            }
        }
    }
}

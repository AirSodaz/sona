//! Pure-Rust WSOLA (Waveform Similarity Overlap-Add) pitch-preserving
//! time-stretcher for variable-speed speech playback (0.5x – 2.0x).

/// Interleaved-f32 pitch-preserving time-stretcher.
///
/// At `rate == 1.0` (within `1e-3`), input frames pass straight through with
/// zero modification and zero latency overhead.
pub struct WsolaStretcher {
    channels: usize,
    window_frames: usize,
    hop_out: usize,
    tolerance: usize,
    rate: f32,
    input: Vec<f32>,
    prev_tail: Vec<f32>,
    has_prev: bool,
    hann: Vec<f32>,
}

impl WsolaStretcher {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let channels = channels.max(1);
        // 24ms analysis/synthesis window is ideal for human speech formants.
        let window_frames = ((sample_rate as usize * 24) / 1000).clamp(256, 4096) & !1;
        let hop_out = (window_frames / 2).max(128);
        let tolerance = (hop_out / 2).max(32);

        let mut hann = Vec::with_capacity(hop_out);
        for i in 0..hop_out {
            // Raised cosine fade from 0.0 -> 1.0 over `hop_out` frames.
            let t = i as f32 / hop_out as f32;
            let w = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
            hann.push(w);
        }

        Self {
            channels,
            window_frames,
            hop_out,
            tolerance,
            rate: 1.0,
            input: Vec::with_capacity(window_frames * channels * 4),
            prev_tail: vec![0.0; hop_out * channels],
            has_prev: false,
            hann,
        }
    }

    pub fn set_rate(&mut self, rate: f32) {
        let clamped = rate.clamp(0.5, 2.0);
        if (clamped - self.rate).abs() > 1e-4 {
            self.rate = clamped;
        }
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn reset(&mut self) {
        self.input.clear();
        self.prev_tail.fill(0.0);
        self.has_prev = false;
    }

    /// Feeds interleaved input samples and appends time-stretched interleaved
    /// samples into `output`.
    pub fn process(&mut self, samples: &[f32], output: &mut Vec<f32>) {
        if (self.rate - 1.0).abs() < 1e-3 {
            if !self.input.is_empty() {
                output.extend_from_slice(&self.input);
                self.input.clear();
                self.has_prev = false;
            }
            output.extend_from_slice(samples);
            return;
        }

        self.input.extend_from_slice(samples);
        let ch = self.channels;
        let hop_in = ((self.hop_out as f32) * self.rate).round().max(1.0) as usize;
        let min_frames_needed = self.window_frames + self.tolerance + hop_in;

        while self.input.len() / ch >= min_frames_needed {
            let best_offset = if self.has_prev {
                self.find_best_offset()
            } else {
                0
            };

            let start_frame = best_offset;
            if !self.has_prev {
                let first_len = self.hop_out * ch;
                let s0 = start_frame * ch;
                output.extend_from_slice(&self.input[s0..s0 + first_len]);
                self.has_prev = true;
            } else {
                // Overlap-add previous tail (fading out) with new window head (fading in).
                for f in 0..self.hop_out {
                    let w_in = self.hann[f];
                    let w_out = 1.0 - w_in;
                    let src_idx = (start_frame + f) * ch;
                    let tail_idx = f * ch;
                    for c in 0..ch {
                        let mixed =
                            self.prev_tail[tail_idx + c] * w_out + self.input[src_idx + c] * w_in;
                        output.push(mixed.clamp(-1.0, 1.0));
                    }
                }
            }

            // Save second half of chosen window as next overlap tail.
            let tail_start = (start_frame + self.hop_out) * ch;
            let tail_len = self.hop_out * ch;
            self.prev_tail
                .copy_from_slice(&self.input[tail_start..tail_start + tail_len]);

            // Advance input buffer by `hop_in` frames.
            let drain_samples = hop_in * ch;
            self.input.drain(..drain_samples);
        }
    }

    /// Flushes any remaining buffered samples at end-of-stream.
    pub fn flush(&mut self, output: &mut Vec<f32>) {
        if self.has_prev && !self.input.is_empty() {
            let ch = self.channels;
            let available_frames = (self.input.len() / ch).min(self.hop_out);
            for f in 0..available_frames {
                let w_in = self.hann[f];
                let w_out = 1.0 - w_in;
                for c in 0..ch {
                    let mixed = self.prev_tail[f * ch + c] * w_out + self.input[f * ch + c] * w_in;
                    output.push(mixed.clamp(-1.0, 1.0));
                }
            }
            if self.input.len() > available_frames * ch {
                output.extend_from_slice(&self.input[available_frames * ch..]);
            }
        } else if !self.input.is_empty() {
            output.extend_from_slice(&self.input);
        }
        self.reset();
    }

    fn find_best_offset(&self) -> usize {
        let ch = self.channels;
        let available_frames = self.input.len() / ch;
        let max_offset = available_frames
            .saturating_sub(self.window_frames)
            .min(self.tolerance);
        if max_offset == 0 {
            return 0;
        }

        // Stride by 2 frames during correlation for fast O(N) search on speech.
        let stride = 2;
        let mut best_offset = 0usize;
        let mut best_score = f32::NEG_INFINITY;

        for offset in 0..=max_offset {
            let mut dot = 0.0f32;
            let mut norm_a = 0.0f32;
            let mut norm_b = 0.0f32;

            let mut f = 0;
            while f < self.hop_out {
                let a = self.prev_tail[f * ch];
                let b = self.input[(offset + f) * ch];
                dot += a * b;
                norm_a += a * a;
                norm_b += b * b;
                f += stride;
            }

            let denom = (norm_a * norm_b).sqrt().max(1e-8);
            let score = dot / denom;
            if score > best_score {
                best_score = score;
                best_offset = offset;
            }
        }

        best_offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generate_sine(sample_rate: u32, freq_hz: f32, seconds: f32) -> Vec<f32> {
        let n = (sample_rate as f32 * seconds) as usize;
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = (2.0 * std::f32::consts::PI * freq_hz * (i as f32) / sample_rate as f32).sin()
                * 0.6;
            out.push(v);
            out.push(v);
        }
        out
    }

    #[test]
    fn passthrough_at_unit_rate_preserves_samples_exact() {
        let input = generate_sine(48_000, 440.0, 0.2);
        let mut stretcher = WsolaStretcher::new(48_000, 2);
        stretcher.set_rate(1.0);
        let mut output = Vec::new();
        stretcher.process(&input, &mut output);
        stretcher.flush(&mut output);
        assert_eq!(output, input);
    }

    #[test]
    fn speed_up_2x_halves_length_without_nans() {
        let input = generate_sine(48_000, 440.0, 1.0);
        let mut stretcher = WsolaStretcher::new(48_000, 2);
        stretcher.set_rate(2.0);
        let mut output = Vec::new();
        stretcher.process(&input, &mut output);
        stretcher.flush(&mut output);

        let ratio = output.len() as f32 / input.len() as f32;
        assert!(
            (0.45..=0.58).contains(&ratio),
            "expected ~0.5x output ratio, got {ratio}"
        );
        assert!(output.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }

    #[test]
    fn slow_down_half_doubles_length_and_preserves_pitch() {
        let sample_rate = 48_000;
        let input = generate_sine(sample_rate, 440.0, 1.0);
        let mut stretcher = WsolaStretcher::new(sample_rate, 2);
        stretcher.set_rate(0.5);
        let mut output = Vec::new();
        stretcher.process(&input, &mut output);
        stretcher.flush(&mut output);

        let ratio = output.len() as f32 / input.len() as f32;
        assert!(
            (1.85..=2.15).contains(&ratio),
            "expected ~2.0x output ratio, got {ratio}"
        );

        // Estimate fundamental frequency from positive zero-crossings on left channel.
        let frames = output.len() / 2;
        let start = frames / 4;
        let end = (frames * 3) / 4;
        let mut crossings = 0usize;
        for f in start..end.saturating_sub(1) {
            if output[f * 2] <= 0.0 && output[(f + 1) * 2] > 0.0 {
                crossings += 1;
            }
        }
        let window_sec = (end - start) as f32 / sample_rate as f32;
        let measured_hz = crossings as f32 / window_sec;
        assert!(
            (415.0..=465.0).contains(&measured_hz),
            "expected ~440Hz pitch preserved at 0.5x speed, measured {measured_hz:.1}Hz"
        );
    }
}

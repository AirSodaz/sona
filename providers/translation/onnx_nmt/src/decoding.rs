//! CPU-side logits processing for ONNX beam search.

use sona_core::ports::translation::TranslationPortError;

pub(super) fn log_softmax(logits: &[f32]) -> Vec<f32> {
    let mut max_val = f32::NEG_INFINITY;
    for &v in logits {
        if v > max_val {
            max_val = v;
        }
    }
    if max_val.is_infinite() {
        return vec![0.0; logits.len()];
    }
    let mut sum_exp = 0.0f32;
    for &v in logits {
        sum_exp += (v - max_val).exp();
    }
    let log_sum_exp = max_val + sum_exp.ln();
    logits.iter().map(|&v| v - log_sum_exp).collect()
}

// Beam search consumes only the last decoder step. Copy those rows before
// releasing the session so postprocessing can run without holding its lock.
pub(super) fn copy_last_step_logits(
    logits: &[f32],
    sequence_len: usize,
    vocab_size: usize,
    beam_count: usize,
) -> Result<Vec<f32>, TranslationPortError> {
    let mismatch =
        || TranslationPortError::inference_failed("Logits tensor buffer length mismatch");
    let beam_stride = sequence_len.checked_mul(vocab_size).ok_or_else(mismatch)?;
    let last_step_offset = sequence_len
        .saturating_sub(1)
        .checked_mul(vocab_size)
        .ok_or_else(mismatch)?;
    let mut last_step_logits = Vec::new();
    for beam_index in 0..beam_count {
        let start = beam_index
            .checked_mul(beam_stride)
            .and_then(|offset| offset.checked_add(last_step_offset))
            .ok_or_else(mismatch)?;
        let end = start.checked_add(vocab_size).ok_or_else(mismatch)?;
        last_step_logits.extend_from_slice(logits.get(start..end).ok_or_else(mismatch)?);
    }
    Ok(last_step_logits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_step_logits_preserve_beam_rows_and_float_bits() {
        for beam_count in [1, 2, 4] {
            for sequence_len in [1, 2, 17] {
                for vocab_size in [0, 1, 31] {
                    let values = [0.0, -0.0, f32::NAN, f32::INFINITY, -17.5, 42.0];
                    let logits = (0..beam_count * sequence_len * vocab_size)
                        .map(|index| values[index % values.len()])
                        .collect::<Vec<_>>();
                    let copied =
                        copy_last_step_logits(&logits, sequence_len, vocab_size, beam_count)
                            .unwrap();
                    assert_eq!(copied.len(), beam_count * vocab_size);
                    for beam_index in 0..beam_count {
                        let offset = (beam_index * sequence_len + sequence_len - 1) * vocab_size;
                        assert_eq!(
                            copied[beam_index * vocab_size..(beam_index + 1) * vocab_size]
                                .iter()
                                .map(|value| value.to_bits())
                                .collect::<Vec<_>>(),
                            logits[offset..offset + vocab_size]
                                .iter()
                                .map(|value| value.to_bits())
                                .collect::<Vec<_>>()
                        );
                    }
                }
            }
        }
        // Preserve the existing zero-length sequence indexing behavior.
        assert_eq!(
            copy_last_step_logits(&[1.0, 2.0], 0, 2, 2).unwrap(),
            vec![1.0, 2.0, 1.0, 2.0]
        );
    }

    #[test]
    fn last_step_logits_reject_truncated_buffers_and_overflowing_dimensions() {
        assert!(copy_last_step_logits(&[1.0; 11], 3, 2, 2).is_err());
        assert!(copy_last_step_logits(&[], usize::MAX, 2, 1).is_err());
        assert!(copy_last_step_logits(&[], 1, 2, usize::MAX).is_err());
        assert!(copy_last_step_logits(&[], 1, 1, 1).is_err());
    }

    #[test]
    #[ignore = "manual comparison of full and last-step decoder logits copies"]
    fn measure_decoder_logits_copy() {
        use std::{hint::black_box, time::Instant};

        let beam_count = 4;
        let vocab_size = 32000;
        let iterations = 32;
        for sequence_len in [1, 64, 128] {
            let logits = vec![0.5_f32; beam_count * sequence_len * vocab_size];
            let started = Instant::now();
            for _ in 0..iterations {
                black_box(black_box(&logits).to_vec());
            }
            let full_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = Instant::now();
            for _ in 0..iterations {
                black_box(
                    copy_last_step_logits(black_box(&logits), sequence_len, vocab_size, beam_count)
                        .unwrap(),
                );
            }
            let last_step_ms = started.elapsed().as_secs_f64() * 1000.0;
            println!(
                "decoder-logits sequence_len={sequence_len} iterations={iterations} full_ms={full_ms:.3} last_step_ms={last_step_ms:.3}"
            );
        }
    }
}

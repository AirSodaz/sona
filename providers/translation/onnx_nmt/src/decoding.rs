//! CPU-side logits processing for ONNX beam search.

use sona_core::ports::translation::TranslationPortError;

// Normalize over the entire vocabulary before excluding the decoder's pad token.
// Reuse one score buffer across beams and steps, without materializing log_probs.
pub(super) fn select_top_token_scores(
    logits: &[f32],
    excluded_token: i64,
    top_k: usize,
    scores: &mut Vec<(usize, f32)>,
) {
    scores.clear();
    scores.reserve(logits.len());

    let mut max_val = f32::NEG_INFINITY;
    for &v in logits {
        if v > max_val {
            max_val = v;
        }
    }
    // Keep the existing handling of infinite maxima, including all-negative-infinity inputs.
    let infinite_max = max_val.is_infinite();
    let mut log_sum_exp = 0.0;
    if !infinite_max {
        let mut sum_exp = 0.0f32;
        for &v in logits {
            sum_exp += (v - max_val).exp();
        }
        log_sum_exp = max_val + sum_exp.ln();
    }
    for (token_id, &logit) in logits.iter().enumerate() {
        if token_id as i64 != excluded_token {
            let log_prob = if infinite_max {
                0.0
            } else {
                logit - log_sum_exp
            };
            scores.push((token_id, log_prob));
        }
    }

    let k = top_k.min(scores.len());
    if k > 0 {
        scores.select_nth_unstable_by(k - 1, |a, b| {
            b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
        });
        scores.truncate(k);
    }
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

    // Original allocation-based scoring path, retained as a differential reference.
    fn log_softmax(logits: &[f32]) -> Vec<f32> {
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

    fn reference_token_scores(
        logits: &[f32],
        excluded_token: i64,
        top_k: usize,
    ) -> Vec<(usize, f32)> {
        let log_probs = log_softmax(logits);
        let mut scores = Vec::with_capacity(logits.len());
        for (token_id, &log_prob) in log_probs.iter().enumerate() {
            if token_id as i64 != excluded_token {
                scores.push((token_id, log_prob));
            }
        }
        let k = top_k.min(scores.len());
        if k > 0 {
            scores.select_nth_unstable_by(k - 1, |a, b| {
                b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
            });
            scores.truncate(k);
        }
        scores
    }

    #[test]
    fn token_selection_matches_reference_order_and_float_bits() {
        let mut fixtures = vec![
            vec![],
            vec![0.0],
            vec![0.0, -0.0, 0.0, 0.0],
            vec![100.0, 3.0, 2.0, 1.0],
            vec![f32::NEG_INFINITY; 8],
            vec![1.0, f32::INFINITY, -1.0],
            vec![f32::NAN, 1.0, -1.0],
            vec![f32::NAN; 8],
            vec![f32::NEG_INFINITY, f32::NAN, f32::INFINITY],
            vec![f32::MIN, 0.0, f32::MAX],
        ];
        let mut state = 17u32;
        for vocab_size in [2, 7, 31, 1024] {
            fixtures.push(
                (0..vocab_size)
                    .map(|_| {
                        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                        (state % 2001) as f32 / 16.0 - 62.5
                    })
                    .collect(),
            );
        }
        let mut scores = Vec::new();
        for logits in fixtures {
            for excluded_token in [-1, 0, 1, logits.len() as i64 - 1, logits.len() as i64] {
                for top_k in [0, 1, 2, 8, logits.len(), logits.len() + 1] {
                    let expected = reference_token_scores(&logits, excluded_token, top_k);
                    select_top_token_scores(&logits, excluded_token, top_k, &mut scores);
                    let bits = |values: &[(usize, f32)]| {
                        values
                            .iter()
                            .map(|&(id, score)| (id, score.to_bits()))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(
                        bits(&scores),
                        bits(&expected),
                        "vocab={} excluded={excluded_token} top_k={top_k}",
                        logits.len()
                    );
                }
            }
        }
    }

    #[test]
    fn token_selection_reuses_scratch_storage_across_beams_and_steps() {
        let mut scores = Vec::new();
        select_top_token_scores(&vec![0.0; 4096], 0, 8, &mut scores);
        let allocation = scores.as_ptr();
        let capacity = scores.capacity();
        for vocab_size in [4096, 32, 0, 4096] {
            select_top_token_scores(&vec![1.0; vocab_size], 0, 8, &mut scores);
            assert_eq!(scores.as_ptr(), allocation);
            assert_eq!(scores.capacity(), capacity);
        }
    }

    #[test]
    #[ignore = "manual comparison of allocated and reused token scoring buffers"]
    fn measure_token_selection() {
        use std::{hint::black_box, time::Instant};

        let iterations = 256;
        for vocab_size in [32_000, 65_000] {
            let logits = (0..vocab_size)
                .map(|index| ((index * 7919) % 10007) as f32 / 100.0)
                .collect::<Vec<_>>();
            let started = Instant::now();
            for _ in 0..iterations {
                black_box(reference_token_scores(black_box(&logits), 0, 8));
            }
            let allocated_ms = started.elapsed().as_secs_f64() * 1000.0;
            let mut scores = Vec::with_capacity(vocab_size);
            let started = Instant::now();
            for _ in 0..iterations {
                select_top_token_scores(black_box(&logits), 0, 8, &mut scores);
                black_box(&scores);
            }
            let reused_ms = started.elapsed().as_secs_f64() * 1000.0;
            println!(
                "token-selection vocab_size={vocab_size} iterations={iterations} allocated_ms={allocated_ms:.3} reused_ms={reused_ms:.3}"
            );
        }
    }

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

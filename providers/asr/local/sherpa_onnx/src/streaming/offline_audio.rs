//! PCM snapshots for the blocking Sherpa decoder. The live chunk list can keep
//! growing while a partial snapshot is being decoded on another thread.

use crate::runtime::buffered_sample_count;

pub(super) struct OfflineAudio {
    pub(super) samples: Vec<f32>,
    pub(super) chunks: usize,
}

impl OfflineAudio {
    pub(super) fn snapshot(chunks: &[Vec<f32>]) -> Self {
        Self {
            samples: chunks.concat(),
            chunks: chunks.len(),
        }
    }

    /// Split once at the VAD boundary, writing each sample directly into its
    /// destination. The trailing samples become pre-roll for the next utterance.
    pub(super) fn split(chunks: &[Vec<f32>], trailing: usize) -> (Self, Vec<f32>) {
        if trailing == 0 {
            return (Self::snapshot(chunks), Vec::new());
        }
        let total = buffered_sample_count(chunks);
        let keep = total.saturating_sub(trailing);
        let mut speech = Vec::with_capacity(keep);
        let mut silence = Vec::with_capacity(total - keep);
        let mut retained_chunks = 0;
        for chunk in chunks {
            let take = (keep - speech.len()).min(chunk.len());
            // Empty packets before the first trimmed sample still count for telemetry.
            if silence.is_empty() && (take > 0 || chunk.is_empty()) {
                retained_chunks += 1;
            }
            speech.extend_from_slice(&chunk[..take]);
            silence.extend_from_slice(&chunk[take..]);
        }
        (
            Self {
                samples: speech,
                chunks: retained_chunks,
            },
            silence,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference for the former deep clone, backwards trim and worker flatten.
    fn reference(chunks: &[Vec<f32>], trailing: usize) -> (OfflineAudio, Vec<f32>) {
        let mut copy = chunks.to_vec();
        let mut remaining = trailing.min(buffered_sample_count(chunks));
        let mut silence = Vec::new();
        while remaining > 0 {
            let mut last = copy.pop().unwrap();
            if last.len() <= remaining {
                remaining -= last.len();
                silence.splice(..0, last);
            } else {
                silence.splice(..0, last.split_off(last.len() - remaining));
                copy.push(last);
                remaining = 0;
            }
        }
        let mut samples = Vec::new();
        for chunk in &copy {
            samples.extend_from_slice(chunk);
        }
        (
            OfflineAudio {
                samples,
                chunks: copy.len(),
            },
            silence,
        )
    }

    #[test]
    fn snapshot_and_vad_tail_match_chunked_reference_at_every_boundary() {
        for chunks in [
            vec![],
            vec![vec![]],
            vec![
                vec![],
                vec![0.0, -0.0],
                vec![],
                vec![1.0, f32::NAN, 3.0],
                vec![4.0],
                vec![],
            ],
        ] {
            for trailing in 0..=buffered_sample_count(&chunks) + 2 {
                let (expected, tail) = reference(&chunks, trailing);
                let (actual, silence) = OfflineAudio::split(&chunks, trailing);
                let bits = |v: &[f32]| v.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&actual.samples), bits(&expected.samples));
                assert_eq!(bits(&silence), bits(&tail));
                assert_eq!(
                    actual.chunks, expected.chunks,
                    "trailing={trailing} chunks={chunks:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "manual comparison of partial and final offline waveform preparation"]
    fn measure_offline_snapshot() {
        use std::{hint::black_box, time::Instant};
        type Prepare = fn(&[Vec<f32>], usize) -> (OfflineAudio, Vec<f32>);
        for seconds in [5, 30] {
            let chunks = (0..seconds * 50)
                .map(|i| vec![i as f32; 320])
                .collect::<Vec<_>>();
            for trailing in [0, 8_123] {
                let measure = |prepare: Prepare| {
                    let start = Instant::now();
                    for _ in 0..128 {
                        black_box(prepare(black_box(&chunks), trailing));
                    }
                    start.elapsed()
                };
                println!(
                    "offline snapshot seconds={seconds} trailing={trailing} iterations=128 cloned={:?} direct={:?}",
                    measure(reference),
                    measure(OfflineAudio::split)
                );
            }
        }
    }
}

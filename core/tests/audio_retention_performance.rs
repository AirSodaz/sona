//! Run in separate processes with SONA_AUDIO_BENCH_INPUT and SONA_AUDIO_BENCH_RETAIN.
//! The deterministic sample workload measures retention overhead without loading an ASR model.
use sona_core::audio::{decode_audio_file, wav::BackgroundWavWriter};
use std::{hint::black_box, path::PathBuf, sync::Arc, time::Instant};

#[test]
#[ignore = "requires a long media fixture and separate-process memory measurement"]
fn measure_long_media_retention() {
    let input = PathBuf::from(std::env::var("SONA_AUDIO_BENCH_INPUT").expect("input media path"));
    let retain = std::env::var("SONA_AUDIO_BENCH_RETAIN").as_deref() == Ok("1");
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("retained.wav");
    let started = Instant::now();
    let samples = Arc::new(decode_audio_file(&input, 16000).unwrap());
    let writer = retain
        .then(|| BackgroundWavWriter::from_samples(path.clone(), 16000, samples.clone()).unwrap());
    let recognition_start_ms = started.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..8 {
        let energy = samples
            .chunks(16000)
            .map(|chunk| {
                chunk
                    .iter()
                    .map(|sample| black_box(*sample) * *sample)
                    .sum::<f32>()
            })
            .sum::<f32>();
        black_box(energy);
    }
    let writer_pending_after_recognition =
        writer.as_ref().is_some_and(|writer| !writer.is_finished());
    if let Some(writer) = writer {
        writer.finish().unwrap();
    }
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let audio_bytes = if retain {
        std::fs::metadata(&path).unwrap().len()
    } else {
        0
    };
    if retain {
        assert_eq!(audio_bytes, 44 + samples.len() as u64 * 2);
    }
    println!(
        "SONA_AUDIO_BENCH {}",
        serde_json::json!({
            "retain": retain,
            "recognition_start_ms": recognition_start_ms,
            "total_ms": total_ms,
            "audio_bytes": audio_bytes,
            "duration_seconds": samples.len() as f64 / 16000.0,
            "writer_pending_after_recognition": writer_pending_after_recognition,
        })
    );
    black_box(samples);
}

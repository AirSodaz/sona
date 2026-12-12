use std::fs::File;
use std::ops::ControlFlow;
use std::path::Path;
use symphonia::core::codecs::audio::{AudioDecoderOptions, CODEC_ID_NULL_AUDIO};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use thiserror::Error;

use super::resampler::{AudioResampleError, StreamingMonoResampler};

#[derive(Debug, Error)]
pub enum AudioDecodeError {
    #[error("File I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unsupported audio format: {0}")]
    UnsupportedFormat(String),
    #[error("Audio decode error: {0}")]
    Decode(String),
    #[error("Resampling error: {0}")]
    Resample(#[from] AudioResampleError),
    #[error("Audio file contains no audio tracks")]
    NoAudioTrack,
    #[error("Decoded audio contains no samples")]
    EmptyAudio,
}

pub struct BuiltinAudioDecoder;

pub fn decode_audio_file(
    path: &Path,
    target_sample_rate: u32,
) -> Result<Vec<f32>, AudioDecodeError> {
    BuiltinAudioDecoder::decode_file(path, target_sample_rate)
}

pub fn decode_audio_bytes(
    bytes: Vec<u8>,
    hint_ext: Option<&str>,
    target_sample_rate: u32,
) -> Result<Vec<f32>, AudioDecodeError> {
    BuiltinAudioDecoder::decode_bytes(bytes, hint_ext, target_sample_rate)
}

pub fn decode_audio_slice(
    path: &Path,
    start_seconds: f64,
    duration_seconds: f64,
    target_sample_rate: u32,
) -> Result<Vec<f32>, AudioDecodeError> {
    BuiltinAudioDecoder::decode_slice(path, start_seconds, duration_seconds, target_sample_rate)
}

impl BuiltinAudioDecoder {
    /// Decodes in-memory audio bytes into 16kHz (or `target_sample_rate`) mono PCM f32 samples.
    pub fn decode_bytes(
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
        target_sample_rate: u32,
    ) -> Result<Vec<f32>, AudioDecodeError> {
        if bytes.is_empty() {
            return Err(AudioDecodeError::EmptyAudio);
        }
        if target_sample_rate == 0 {
            return Err(AudioDecodeError::Resample(
                AudioResampleError::ZeroSampleRate,
            ));
        }
        let cursor = std::io::Cursor::new(bytes);
        let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = hint_ext {
            let clean_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            if !clean_ext.is_empty() {
                hint.with_extension(&clean_ext);
            }
        }
        Self::decode_media_source_stream(mss, hint, target_sample_rate)
    }

    pub fn decode_file(path: &Path, target_sample_rate: u32) -> Result<Vec<f32>, AudioDecodeError> {
        let (mss, hint) = Self::open_file(path, target_sample_rate)?;
        Self::decode_media_source_stream(mss, hint, target_sample_rate)
    }

    fn open_file(
        path: &Path,
        target_sample_rate: u32,
    ) -> Result<(MediaSourceStream<'static>, Hint), AudioDecodeError> {
        if target_sample_rate == 0 {
            return Err(AudioDecodeError::Resample(
                AudioResampleError::ZeroSampleRate,
            ));
        }

        let file = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        Ok((mss, hint))
    }

    fn decode_media_source_stream(
        mss: MediaSourceStream,
        hint: Hint,
        target_sample_rate: u32,
    ) -> Result<Vec<f32>, AudioDecodeError> {
        let mut samples = Vec::new();
        decode_audio_stream(mss, hint, target_sample_rate, |chunk| {
            samples.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(samples)
    }

    fn decode_chunks(
        mss: MediaSourceStream,
        hint: Hint,
        mut emit: impl FnMut(&[f32], u32) -> Result<ControlFlow<()>, AudioDecodeError>,
    ) -> Result<(), AudioDecodeError> {
        let format_opts = FormatOptions::default();
        let metadata_opts = MetadataOptions::default();

        let mut format = symphonia::default::get_probe()
            .probe(&hint, mss, format_opts, metadata_opts)
            .map_err(|e| match e {
                SymphoniaError::Unsupported(_) => AudioDecodeError::UnsupportedFormat(format!(
                    "Unsupported format or container: {e}"
                )),
                SymphoniaError::IoError(io_err) => AudioDecodeError::Io(io_err),
                other => AudioDecodeError::Decode(other.to_string()),
            })?;

        // Find the first supported decodable audio track
        let decoder_opts = AudioDecoderOptions::default();
        let mut chosen = None;
        let mut last_unsupported_err = None;

        for candidate_track in format.tracks() {
            let Some(params) = candidate_track
                .codec_params
                .as_ref()
                .and_then(|params| params.audio())
            else {
                continue;
            };
            if params.codec == CODEC_ID_NULL_AUDIO {
                continue;
            }
            match symphonia::default::get_codecs().make_audio_decoder(params, &decoder_opts) {
                Ok(dec) => {
                    chosen = Some((candidate_track.id, dec));
                    break;
                }
                Err(SymphoniaError::Unsupported(e)) => {
                    last_unsupported_err = Some(e);
                }
                Err(err) => return Err(AudioDecodeError::Decode(err.to_string())),
            }
        }

        let (track_id, mut decoder) = match chosen {
            Some(selected) => selected,
            None => {
                if let Some(err) = last_unsupported_err {
                    return Err(AudioDecodeError::UnsupportedFormat(format!(
                        "Unsupported audio codec: {err}"
                    )));
                }
                return Err(AudioDecodeError::NoAudioTrack);
            }
        };
        let mut actual_sample_rate = None;
        let mut actual_channels = None;

        let mut interleaved: Vec<f32> = Vec::new();
        let mut mono_samples: Vec<f32> = Vec::new();
        let mut sample_count = 0;

        loop {
            let packet = match format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => break,
                Err(SymphoniaError::ResetRequired) => {
                    decoder.reset();
                    continue;
                }
                Err(SymphoniaError::IoError(err)) => {
                    return Err(AudioDecodeError::Io(err));
                }
                Err(err) => {
                    return Err(AudioDecodeError::Decode(format!(
                        "Fatal stream read error: {err}"
                    )));
                }
            };

            if packet.track_id != track_id {
                continue;
            }
            match decoder.decode(&packet) {
                Ok(decoded) => {
                    if decoded.frames() == 0 {
                        continue;
                    }
                    let spec = decoded.spec().clone();
                    if let Some(rate) = actual_sample_rate {
                        if rate != spec.rate() {
                            return Err(AudioDecodeError::Decode(format!(
                                "Audio stream sample rate changed mid-stream from {} to {}, which is unsupported",
                                rate,
                                spec.rate()
                            )));
                        }
                    } else {
                        actual_sample_rate = Some(spec.rate());
                    }
                    let channels = spec.channels().count();
                    if channels == 0 {
                        continue;
                    }
                    if let Some(prev_channels) = actual_channels {
                        if prev_channels != channels {
                            return Err(AudioDecodeError::Decode(format!(
                                "Audio stream channel count changed mid-stream from {} to {}, which is unsupported",
                                prev_channels, channels
                            )));
                        }
                    } else {
                        actual_channels = Some(channels);
                    }
                    decoded.copy_to_vec_interleaved(&mut interleaved);
                    let interleaved = interleaved.as_slice();
                    mono_samples.clear();
                    let mono = if channels == 1 {
                        interleaved
                    } else if channels == 2 {
                        mono_samples.reserve(interleaved.len() / 2);
                        for frame in interleaved.as_chunks::<2>().0 {
                            mono_samples.push((frame[0] + frame[1]) * 0.5);
                        }
                        mono_samples.as_slice()
                    } else if channels == 6 {
                        // Standard 5.1 surround layout (ITU-R BS.775):
                        // 0: FL, 1: FR, 2: FC (Center dialogue), 3: LFE (Subwoofer), 4: BL, 5: BR
                        // Omit LFE to avoid sub-bass noise; prioritize dialogue in FC.
                        mono_samples.reserve(interleaved.len() / 6);
                        for frame in interleaved.as_chunks::<6>().0 {
                            mono_samples.push(
                                frame[0] * 0.2071
                                    + frame[1] * 0.2071
                                    + frame[2] * 0.2929
                                    + frame[4] * 0.1464
                                    + frame[5] * 0.1464,
                            );
                        }
                        mono_samples.as_slice()
                    } else {
                        mono_samples.reserve(interleaved.len() / channels);
                        for frame in interleaved.chunks_exact(channels) {
                            let sum: f32 = frame.iter().sum();
                            mono_samples.push(sum / (channels as f32));
                        }
                        mono_samples.as_slice()
                    };
                    sample_count += mono.len();
                    if emit(mono, spec.rate())?.is_break() {
                        break;
                    }
                }
                Err(SymphoniaError::DecodeError(err)) => {
                    log::warn!("Recoverable audio decode error: {err}");
                    continue;
                }
                Err(SymphoniaError::ResetRequired) => {
                    decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioDecodeError::Decode(format!(
                        "Fatal packet decode error: {err}"
                    )));
                }
            }
        }

        if sample_count == 0 {
            return Err(AudioDecodeError::EmptyAudio);
        }
        Ok(())
    }

    /// Keep decoder and resampler history up to the requested range, but never
    /// accumulate the prefix or decode packets after the range is complete.
    pub fn decode_slice(
        path: &Path,
        start_seconds: f64,
        duration_seconds: f64,
        target_sample_rate: u32,
    ) -> Result<Vec<f32>, AudioDecodeError> {
        let (mss, hint) = Self::open_file(path, target_sample_rate)?;
        let start_sample = (start_seconds.max(0.0) * target_sample_rate as f64).round() as usize;
        let slice_samples =
            (duration_seconds.max(0.0) * target_sample_rate as f64).round() as usize;

        let mut skip = start_sample;
        let mut result = Vec::new();
        decode_until(mss, hint, target_sample_rate, |chunk| {
            let skipped = skip.min(chunk.len());
            skip -= skipped;
            let available = &chunk[skipped..];
            let take = available.len().min(slice_samples - result.len());
            result.extend_from_slice(&available[..take]);
            Ok(if result.len() == slice_samples {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            })
        })?;
        Ok(result)
    }
}

/// Decode and resample incrementally. The sink can write each packet immediately.
pub fn decode_audio_stream(
    mss: MediaSourceStream,
    hint: Hint,
    target_rate: u32,
    mut sink: impl FnMut(&[f32]) -> std::io::Result<()>,
) -> Result<(), AudioDecodeError> {
    decode_until(mss, hint, target_rate, |chunk| {
        sink(chunk)?;
        Ok(ControlFlow::Continue(()))
    })
}

fn decode_until(
    mss: MediaSourceStream,
    hint: Hint,
    target_rate: u32,
    mut sink: impl FnMut(&[f32]) -> std::io::Result<ControlFlow<()>>,
) -> Result<(), AudioDecodeError> {
    let mut resampler = None;
    // One decoder packet can produce several FFT blocks. Stop forwarding them
    // on the first error or completed slice, and do not flush a completed slice.
    let mut flow = Ok(ControlFlow::Continue(()));
    let mut forward = |chunk: &[f32], flow: &mut std::io::Result<ControlFlow<()>>| {
        if matches!(flow, Ok(ControlFlow::Continue(()))) {
            *flow = sink(chunk);
        }
    };
    BuiltinAudioDecoder::decode_chunks(mss, hint, |samples, rate| {
        if resampler.is_none() {
            resampler = Some(StreamingMonoResampler::new(rate, target_rate)?);
        }
        resampler
            .as_mut()
            .unwrap()
            .push(samples, &mut |chunk| forward(chunk, &mut flow))?;
        Ok(match flow {
            Ok(ControlFlow::Continue(())) => ControlFlow::Continue(()),
            _ => ControlFlow::Break(()),
        })
    })?;
    if matches!(flow, Ok(ControlFlow::Continue(())))
        && let Some(resampler) = resampler
    {
        resampler.finish(&mut |chunk| forward(chunk, &mut flow))?;
    }
    flow.map(|_| ()).map_err(AudioDecodeError::Io)
}

/// A seekable shared byte source avoids duplicating downloaded media in background decoders.
pub struct SharedAudioSource<T: AsRef<[u8]> + Send + Sync>(pub std::io::Cursor<T>);
impl<T: AsRef<[u8]> + Send + Sync> std::io::Read for SharedAudioSource<T> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        std::io::Read::read(&mut self.0, buffer)
    }
}
impl<T: AsRef<[u8]> + Send + Sync> std::io::Seek for SharedAudioSource<T> {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.0, position)
    }
}
impl<T: AsRef<[u8]> + Send + Sync> MediaSource for SharedAudioSource<T> {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.get_ref().as_ref().len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use tempfile::NamedTempFile;

    fn create_test_wav_file(sample_rate: u32, channels: u16, samples: &[i16]) -> NamedTempFile {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        let chunk_size = 36 + samples.len() * 2;
        bytes.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        let byte_rate = sample_rate * channels as u32 * 2;
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        let block_align = channels * 2;
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        let subchunk2_size = samples.len() * 2;
        bytes.extend_from_slice(&(subchunk2_size as u32).to_le_bytes());
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        file.write_all(&bytes).unwrap();
        file.flush().unwrap();
        file
    }

    #[test]
    fn test_decode_mono_wav_16k() {
        // 16000 samples of 16kHz mono = 1 second
        let pcm_samples: Vec<i16> = (0..16000)
            .map(|i| (i as f32 / 16000.0 * 1000.0) as i16)
            .collect();
        let temp_file = create_test_wav_file(16000, 1, &pcm_samples);

        let decoded = decode_audio_file(temp_file.path(), 16000).unwrap();
        assert_eq!(decoded.len(), 16000);
        // Verify first sample close to 0.0
        assert!((decoded[0] - (pcm_samples[0] as f32 / 32768.0)).abs() < 0.01);
    }

    #[test]
    fn test_decode_audio_bytes_wav_16k() {
        let pcm_samples: Vec<i16> = (0..16000)
            .map(|i| (i as f32 / 16000.0 * 1000.0) as i16)
            .collect();
        let temp_file = create_test_wav_file(16000, 1, &pcm_samples);
        let bytes = std::fs::read(temp_file.path()).unwrap();

        let decoded = decode_audio_bytes(bytes, Some("wav"), 16000).unwrap();
        assert_eq!(decoded.len(), 16000);
        assert!((decoded[0] - (pcm_samples[0] as f32 / 32768.0)).abs() < 0.01);
    }

    #[test]
    fn test_decode_stereo_wav_44k1_resampled_to_16k() {
        // 1 second of 44100Hz stereo = 44100 * 2 = 88200 samples
        let pcm_samples: Vec<i16> = (0..88200).map(|i| (i % 500) as i16).collect();
        let temp_file = create_test_wav_file(44100, 2, &pcm_samples);

        let decoded = decode_audio_file(temp_file.path(), 16000).unwrap();
        // Expected output ~16000 mono samples
        assert_eq!(decoded.len(), 16000);
    }

    #[test]
    fn test_decode_audio_slice() {
        // 2 seconds of 16kHz mono = 32000 samples
        let pcm_samples: Vec<i16> = (0..32000).map(|i| (i % 1000) as i16).collect();
        let temp_file = create_test_wav_file(16000, 1, &pcm_samples);

        // Extract 0.5s to 1.5s (duration 1.0s = 16000 samples)
        let slice = decode_audio_slice(temp_file.path(), 0.5, 1.0, 16000).unwrap();
        assert_eq!(slice.len(), 16000);
    }

    #[test]
    fn slices_match_full_decode_across_packet_and_resampler_boundaries() {
        for (rate, channels) in [(16000, 1), (44100, 2), (48000, 6), (8000, 1)] {
            let data: Vec<_> = (0..(rate + 137) * channels as u32)
                .map(|i| i.wrapping_mul(173) as i16)
                .collect();
            let file = create_test_wav_file(rate, channels, &data);
            let full = decode_audio_file(file.path(), 16000).unwrap();
            for (offset, len) in [
                (0, 1),
                (1, 0),
                (159, 823),
                (1023, 2049),
                (full.len() - 13, 100),
                (full.len(), 10),
                (full.len() + 1, 10),
            ] {
                let slice = decode_audio_slice(
                    file.path(),
                    offset as f64 / 16000.,
                    len as f64 / 16000.,
                    16000,
                )
                .unwrap();
                let expected = &full[offset.min(full.len())..(offset + len).min(full.len())];
                assert!(
                    slice
                        .iter()
                        .map(|f| f.to_bits())
                        .eq(expected.iter().map(|f| f.to_bits())),
                    "rate={rate} offset={offset} len={len}"
                );
            }
        }
    }

    #[test]
    fn completed_range_stops_packet_decode_without_flushing() {
        let file = create_test_wav_file(48000, 1, &[1; 48000]);
        let (mss, hint) = BuiltinAudioDecoder::open_file(file.path(), 16000).unwrap();
        let mut packets = 0;
        BuiltinAudioDecoder::decode_chunks(mss, hint, |samples, _| {
            assert!(samples.len() < 48000);
            packets += 1;
            Ok(ControlFlow::Break(()))
        })
        .unwrap();
        assert_eq!(packets, 1);
        let (mss, hint) = BuiltinAudioDecoder::open_file(file.path(), 16000).unwrap();
        let mut outputs = 0;
        decode_until(mss, hint, 16000, |_| {
            outputs += 1;
            Ok(ControlFlow::Break(()))
        })
        .unwrap();
        assert_eq!(outputs, 1);
    }

    #[test]
    fn stream_stops_after_first_sink_error() {
        let file = create_test_wav_file(44100, 1, &[1; 44100]);
        let (mss, hint) = BuiltinAudioDecoder::open_file(file.path(), 16000).unwrap();
        let mut calls = 0;
        let result = decode_audio_stream(mss, hint, 16000, |_| {
            calls += 1;
            Err(std::io::Error::other("sink closed"))
        });
        assert!(matches!(result,Err(AudioDecodeError::Io(e)) if e.to_string()=="sink closed"));
        assert_eq!(calls, 1);
    }

    #[test]
    #[ignore = "manual full vs bounded decode of a two-second speaker sample"]
    fn measure_audio_slice() {
        use std::time::Instant;
        let data: Vec<_> = (0..48000 * 120u32)
            .map(|i| i.wrapping_mul(173) as i16)
            .collect();
        let file = create_test_wav_file(48000, 1, &data);
        let start = Instant::now();
        let full = decode_audio_file(file.path(), 16000).unwrap();
        let original = start.elapsed();
        for offset in [1, 60, 117] {
            let start = Instant::now();
            let slice = decode_audio_slice(file.path(), offset as f64, 2.0, 16000).unwrap();
            let bounded = start.elapsed();
            assert_eq!(slice, full[offset * 16000..(offset + 2) * 16000]);
            println!(
                "audio slice offset_s={offset} full={original:?} bounded={bounded:?} full_samples={} slice_samples={}",
                full.len(),
                slice.len()
            );
        }
    }

    #[test]
    fn test_decode_multichannel_5_1_surround() {
        // 6-channel 48kHz audio (5.1 surround), 0.5s = 24000 frames = 144000 samples
        let pcm_samples: Vec<i16> = (0..144000).map(|i| ((i % 1000) - 500) as i16).collect();
        let temp_file = create_test_wav_file(48000, 6, &pcm_samples);

        let decoded = decode_audio_file(temp_file.path(), 16000).unwrap();
        // 0.5s at 16kHz = 8000 mono samples
        assert_eq!(decoded.len(), 8000);
    }

    #[test]
    fn test_decode_nonexistent_file() {
        let invalid_path = Path::new("nonexistent_audio_file.wav");
        assert!(matches!(
            decode_audio_file(invalid_path, 16000),
            Err(AudioDecodeError::Io(_))
        ));
    }

    #[test]
    fn test_decode_22k05_wav_resampled_to_16k() {
        // 1 second of 22050Hz mono = 22050 samples
        let pcm_samples: Vec<i16> = (0..22050).map(|i| (i % 500) as i16).collect();
        let temp_file = create_test_wav_file(22050, 1, &pcm_samples);

        let decoded = decode_audio_file(temp_file.path(), 16000).unwrap();
        assert_eq!(decoded.len(), 16000);
    }

    #[test]
    fn test_decode_slice_infinite_and_huge_duration_no_overflow() {
        let pcm_samples: Vec<i16> = (0..16000).map(|i| (i % 500) as i16).collect();
        let temp_file = create_test_wav_file(16000, 1, &pcm_samples);

        // Infinity duration should saturate rather than panic with integer overflow
        let slice_inf = decode_audio_slice(temp_file.path(), 0.0, f64::INFINITY, 16000).unwrap();
        assert_eq!(slice_inf.len(), 16000);

        // Huge duration should also saturate safely
        let slice_huge = decode_audio_slice(temp_file.path(), 0.5, 1e30, 16000).unwrap();
        assert_eq!(slice_huge.len(), 8000);
    }

    #[test]
    fn test_decode_corrupted_wav_returns_decode_error() {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        file.write_all(b"RIFF\x24\x00\x00\x00WAVEfmt \xff\xff\xff\xff\x01\x00\x01\x00")
            .unwrap();
        file.flush().unwrap();

        let result = decode_audio_file(file.path(), 16000);
        assert!(result.is_err());
    }

    #[test]
    fn test_5_1_surround_downmix_suppresses_lfe_and_preserves_dialogue() {
        // Frame 1: Only LFE channel (index 3) is active, other 5 channels are 0
        // Frame 2: Only Center channel (index 2) is active, other 5 channels are 0
        let mut pcm_samples = vec![0_i16; 12];
        pcm_samples[3] = 10000;
        pcm_samples[6 + 2] = 10000;

        let temp_file = create_test_wav_file(16000, 6, &pcm_samples);
        let decoded = decode_audio_file(temp_file.path(), 16000).unwrap();
        assert_eq!(decoded.len(), 2);
        // LFE should be completely suppressed (0.0)
        assert_eq!(decoded[0], 0.0);
        // Center channel should be preserved with dialogue weighting (> 0.0)
        assert!(decoded[1] > 0.0);
    }

    #[test]
    fn test_decode_m4a_differing_container_sample_rate() {
        let test_path = std::env::var_os("SONA_TEST_AUDIO_M4A")
            .map(PathBuf::from)
            .or_else(|| {
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests")
                    .join("fixtures")
                    .join("test_audio.m4a");
                fixture.exists().then_some(fixture)
            })
            .or_else(|| {
                let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
                let download = PathBuf::from(home).join("Downloads").join("test_audio.m4a");
                download.exists().then_some(download)
            });

        let Some(path) = test_path else {
            return;
        };
        let samples = decode_audio_file(&path, 16000).expect("decode_audio_file should succeed");
        assert!(!samples.is_empty());
        let duration_secs = samples.len() as f64 / 16000.0;
        assert!((duration_secs - 192.0).abs() < 1.0);

        let slice =
            decode_audio_slice(&path, 1.0, 2.0, 16000).expect("decode_audio_slice should succeed");
        assert_eq!(slice, samples[16000..48000]);
    }
}

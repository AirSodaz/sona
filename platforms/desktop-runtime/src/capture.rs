use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sona_audio_capture::{
    CaptureDirection, CaptureEvent, LiveAudioCaptureHandle, LiveAudioCapturePipeline,
    LiveCaptureConfig, TARGET_SAMPLE_RATE, find_input_device, find_output_device,
};
use sona_core::ports::event::EventEmitterPort;
use thiserror::Error;

const WAVEFORM_BARS: usize = 32;

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("Recording is already in progress")]
    AlreadyRecording,
    #[error("No active recording session")]
    NotRecording,
    #[error("Audio device error: {0}")]
    Device(#[from] sona_audio_capture::AudioCaptureError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Capture state lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSourceKind {
    #[default]
    Microphone,
    SystemAudio,
}

impl CaptureSourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Microphone => "microphone",
            Self::SystemAudio => "system",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveCaptureSnapshot {
    pub is_recording: bool,
    pub is_paused: bool,
    pub elapsed_ms: u64,
    pub peak_level: f32,
    pub waveform_bars: Vec<f32>,
    pub source_kind: CaptureSourceKind,
    pub device_name: Option<String>,
    pub wav_path: Option<PathBuf>,
}

impl Default for LiveCaptureSnapshot {
    fn default() -> Self {
        Self {
            is_recording: false,
            is_paused: false,
            elapsed_ms: 0,
            peak_level: 0.0,
            waveform_bars: vec![0.0; WAVEFORM_BARS],
            source_kind: CaptureSourceKind::Microphone,
            device_name: None,
            wav_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecordedAudioArtifact {
    pub wav_path: PathBuf,
    pub duration_secs: f64,
    pub sample_count: u64,
    pub source_kind: CaptureSourceKind,
}

/// Minimal pure-Rust 16-bit mono PCM WAV writer (16 kHz) that writes a
/// placeholder header and patches RIFF/data sizes atomically on `finish()`.
pub struct Pcm16WavWriter {
    writer: BufWriter<File>,
    path: PathBuf,
    sample_rate: u32,
    samples_written: u64,
}

impl Pcm16WavWriter {
    pub fn create(path: impl AsRef<Path>, sample_rate: u32) -> Result<Self, std::io::Error> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let file = File::create(&path)?;
        let mut writer = BufWriter::new(file);
        write_wav_header(&mut writer, sample_rate, 0)?;
        Ok(Self {
            writer,
            path,
            sample_rate,
            samples_written: 0,
        })
    }

    pub fn push_f32_samples(&mut self, samples: &[f32]) -> Result<(), std::io::Error> {
        for &s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            let pcm = (clamped * i16::MAX as f32).round() as i16;
            self.writer.write_all(&pcm.to_le_bytes())?;
        }
        self.samples_written = self.samples_written.saturating_add(samples.len() as u64);
        Ok(())
    }

    pub fn samples_written(&self) -> u64 {
        self.samples_written
    }

    pub fn duration_secs(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.samples_written as f64 / self.sample_rate as f64
    }

    pub fn finish(mut self) -> Result<(PathBuf, u64, f64), std::io::Error> {
        let duration = self.duration_secs();
        self.writer.flush()?;
        let data_bytes = self.samples_written.saturating_mul(2).min(u32::MAX as u64) as u32;
        self.writer.seek(SeekFrom::Start(0))?;
        write_wav_header(&mut self.writer, self.sample_rate, data_bytes)?;
        self.writer.flush()?;
        Ok((self.path, self.samples_written, duration))
    }
}

fn write_wav_header<W: Write>(
    w: &mut W,
    sample_rate: u32,
    data_bytes: u32,
) -> Result<(), std::io::Error> {
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);
    let riff_chunk_size = 36u32.saturating_add(data_bytes);

    w.write_all(b"RIFF")?;
    w.write_all(&riff_chunk_size.to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&bits_per_sample.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}

struct SharedMeterState {
    peak_level: f32,
    waveform: VecDeque<f32>,
    writer: Option<Pcm16WavWriter>,
}

struct ActiveCaptureSession {
    handle: Option<LiveAudioCaptureHandle>,
    source_kind: CaptureSourceKind,
    device_name: String,
    wav_path: PathBuf,
    paused: Arc<AtomicBool>,
    started_at: Instant,
    accumulated_ms: u64,
    meter: Arc<Mutex<SharedMeterState>>,
}

/// Thread-safe native live audio capture manager with real-time RMS metering
/// and direct 16 kHz mono WAV recording.
#[derive(Clone)]
pub struct LiveCaptureManager {
    recordings_dir: PathBuf,
    emitter: Arc<dyn EventEmitterPort>,
    session: Arc<Mutex<Option<ActiveCaptureSession>>>,
    next_id: Arc<AtomicU64>,
}

impl LiveCaptureManager {
    pub fn new(recordings_dir: PathBuf, emitter: Arc<dyn EventEmitterPort>) -> Self {
        Self {
            recordings_dir,
            emitter,
            session: Arc::new(Mutex::new(None)),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.session
            .lock()
            .ok()
            .is_some_and(|guard| guard.is_some())
    }

    pub fn snapshot(&self) -> LiveCaptureSnapshot {
        let Ok(guard) = self.session.lock() else {
            return LiveCaptureSnapshot::default();
        };
        let Some(active) = guard.as_ref() else {
            return LiveCaptureSnapshot::default();
        };

        let is_paused = active.paused.load(Ordering::Acquire);
        let elapsed_ms = if is_paused {
            active.accumulated_ms
        } else {
            active
                .accumulated_ms
                .saturating_add(active.started_at.elapsed().as_millis() as u64)
        };

        let (peak_level, waveform_bars) = active
            .meter
            .lock()
            .map(|m| (m.peak_level, m.waveform.iter().copied().collect()))
            .unwrap_or_else(|_| (0.0, vec![0.0; WAVEFORM_BARS]));

        LiveCaptureSnapshot {
            is_recording: true,
            is_paused,
            elapsed_ms,
            peak_level,
            waveform_bars,
            source_kind: active.source_kind,
            device_name: Some(active.device_name.clone()),
            wav_path: Some(active.wav_path.clone()),
        }
    }

    /// Starts capturing audio from the requested microphone or system loopback
    /// device and streaming 16 kHz mono PCM into a managed `.wav` file.
    pub fn start(
        &self,
        source_kind: CaptureSourceKind,
        device_name: Option<&str>,
    ) -> Result<LiveCaptureSnapshot, CaptureError> {
        {
            let guard = self
                .session
                .lock()
                .map_err(|_| CaptureError::LockPoisoned)?;
            if guard.is_some() {
                return Err(CaptureError::AlreadyRecording);
            }
        }

        let (device, resolved_name, direction) = match source_kind {
            CaptureSourceKind::Microphone => {
                let (dev, name) = find_input_device(device_name)?;
                (dev, name, CaptureDirection::Input)
            }
            CaptureSourceKind::SystemAudio => {
                let (dev, name) = find_output_device(device_name)?;
                (dev, name, CaptureDirection::Output)
            }
        };

        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let wav_path = self.recordings_dir.join(format!(
            "live-{}-{seq}.wav",
            crate::time::unix_timestamp_millis()
        ));
        let wav_writer = Pcm16WavWriter::create(&wav_path, TARGET_SAMPLE_RATE as u32)?;

        let paused = Arc::new(AtomicBool::new(false));
        let meter = Arc::new(Mutex::new(SharedMeterState {
            peak_level: 0.0,
            waveform: VecDeque::from(vec![0.0; WAVEFORM_BARS]),
            writer: Some(wav_writer),
        }));

        let paused_cb = Arc::clone(&paused);
        let meter_cb = Arc::clone(&meter);
        let emitter_cb = Arc::clone(&self.emitter);
        let peak_event = match source_kind {
            CaptureSourceKind::Microphone => "microphone-peak",
            CaptureSourceKind::SystemAudio => "system-peak",
        };

        let handle = LiveAudioCapturePipeline::start(
            &device,
            &resolved_name,
            direction,
            LiveCaptureConfig::default(),
            move |event| match event {
                CaptureEvent::Chunk(samples) => {
                    if paused_cb.load(Ordering::Acquire) {
                        return true;
                    }
                    let rms = compute_rms_level(&samples);
                    if let Ok(mut state) = meter_cb.lock() {
                        state.peak_level = rms;
                        if state.waveform.len() >= WAVEFORM_BARS {
                            state.waveform.pop_front();
                        }
                        state.waveform.push_back(rms);
                        if let Some(writer) = state.writer.as_mut() {
                            let _ = writer.push_f32_samples(&samples);
                        }
                    }
                    let _ = emitter_cb.emit(peak_event, json!({ "level": rms }));
                    true
                }
                CaptureEvent::Error(err) => {
                    log::warn!("[LiveCaptureManager] Hardware capture error: {err}");
                    let _ = emitter_cb.emit("audio-capture-error", json!({ "message": err }));
                    false
                }
                CaptureEvent::Eof => false,
            },
        )?;

        let active = ActiveCaptureSession {
            handle: Some(handle),
            source_kind,
            device_name: resolved_name,
            wav_path,
            paused,
            started_at: Instant::now(),
            accumulated_ms: 0,
            meter,
        };

        {
            let mut guard = self
                .session
                .lock()
                .map_err(|_| CaptureError::LockPoisoned)?;
            *guard = Some(active);
        }

        let _ = self.emitter.emit(
            "live-recording-state",
            json!({ "recording": true, "paused": false, "source": source_kind.label() }),
        );
        Ok(self.snapshot())
    }

    pub fn set_paused(&self, paused: bool) -> Result<LiveCaptureSnapshot, CaptureError> {
        {
            let mut guard = self
                .session
                .lock()
                .map_err(|_| CaptureError::LockPoisoned)?;
            let active = guard.as_mut().ok_or(CaptureError::NotRecording)?;
            let was_paused = active.paused.swap(paused, Ordering::AcqRel);
            if paused && !was_paused {
                active.accumulated_ms = active
                    .accumulated_ms
                    .saturating_add(active.started_at.elapsed().as_millis() as u64);
            } else if !paused && was_paused {
                active.started_at = Instant::now();
            }
        }
        let _ = self.emitter.emit(
            "live-recording-state",
            json!({ "recording": true, "paused": paused }),
        );
        Ok(self.snapshot())
    }

    /// Stops the active capture pipeline, finalizes the WAV file header, and
    /// returns metadata for saving into Sona history.
    pub fn stop(&self) -> Result<RecordedAudioArtifact, CaptureError> {
        let mut active = {
            let mut guard = self
                .session
                .lock()
                .map_err(|_| CaptureError::LockPoisoned)?;
            guard.take().ok_or(CaptureError::NotRecording)?
        };

        if let Some(handle) = active.handle.take() {
            handle.stop();
        }

        let writer = active
            .meter
            .lock()
            .map_err(|_| CaptureError::LockPoisoned)?
            .writer
            .take();

        let (wav_path, sample_count, duration_secs) = match writer {
            Some(w) => w.finish()?,
            None => (active.wav_path, 0, 0.0),
        };

        let _ = self.emitter.emit(
            "live-recording-state",
            json!({ "recording": false, "paused": false }),
        );

        Ok(RecordedAudioArtifact {
            wav_path,
            duration_secs,
            sample_count,
            source_kind: active.source_kind,
        })
    }
}

pub fn compute_rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    // Apply gentle speech gain curve so normal speaking voice fills ~0.35-0.85.
    (rms * 3.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm16_wav_writer_produces_decodable_wav_with_accurate_duration() {
        let temp = tempfile::tempdir().unwrap();
        let wav_path = temp.path().join("recordings").join("test_rec.wav");
        let mut writer = Pcm16WavWriter::create(&wav_path, 16_000).unwrap();

        let mut samples = Vec::with_capacity(8_000);
        for i in 0..8_000 {
            let t = i as f32 / 16_000.0;
            samples.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.4);
        }
        writer.push_f32_samples(&samples).unwrap();
        let (path, count, dur) = writer.finish().unwrap();

        assert_eq!(path, wav_path);
        assert_eq!(count, 8_000);
        assert!((dur - 0.5).abs() < 0.01);

        let bytes = fs::read(&wav_path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + 8_000 * 2);

        let meta = crate::playback::probe_audio_metadata(&wav_path).unwrap();
        assert_eq!(meta.sample_rate, 16_000);
        assert!(meta.duration_ms >= 450 && meta.duration_ms <= 550);
    }

    #[test]
    fn rms_level_scales_silence_and_speech_cleanly() {
        assert_eq!(compute_rms_level(&[]), 0.0);
        assert_eq!(compute_rms_level(&[0.0; 128]), 0.0);
        let speech = compute_rms_level(&[0.15; 128]);
        assert!(speech > 0.4 && speech < 0.7);
        assert_eq!(compute_rms_level(&[1.0; 128]), 1.0);
    }
}

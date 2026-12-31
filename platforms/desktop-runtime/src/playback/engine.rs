use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer as _, Observer as _, Producer as _, Split as _};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions, CODEC_ID_NULL_AUDIO};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;
use thiserror::Error;

use super::wsola::WsolaStretcher;

#[derive(Debug, Error)]
pub enum PlaybackError {
    #[error("Failed to open audio file '{path}': {source}")]
    OpenFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Audio probe/decode error: {0}")]
    Decode(String),

    #[error("No playable audio track found in '{0}'")]
    NoAudioTrack(PathBuf),

    #[error("No default audio output device available")]
    NoOutputDevice,

    #[error("Audio output stream error: {0}")]
    OutputStream(String),

    #[error("Playback worker thread has stopped")]
    WorkerStopped,
}

/// Metadata extracted via Symphonia 0.6 without opening a hardware audio device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioFileMetadata {
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Snapshot of the native playback transport state pushed to UI observers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackSnapshot {
    pub position_ms: u64,
    pub duration_ms: u64,
    pub is_playing: bool,
    pub playback_rate: f32,
    pub volume: f32,
    pub is_muted: bool,
    pub rms_level: f32,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            position_ms: 0,
            duration_ms: 0,
            is_playing: false,
            playback_rate: 1.0,
            volume: 1.0,
            is_muted: false,
            rms_level: 0.0,
        }
    }
}

/// Lightweight synthesized UI audio cues replacing WebAudio oscillators in
/// `voiceTypingSounds.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSoundCue {
    Start,
    Stop,
    Error,
}

fn open_format(path: &Path) -> Result<Box<dyn FormatReader>, PlaybackError> {
    let file = File::open(path).map_err(|source| PlaybackError::OpenFile {
        path: path.to_path_buf(),
        source,
    })?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|err| PlaybackError::Decode(err.to_string()))
}

/// Probes duration, sample rate, and channel count for any Symphonia-supported
/// audio container (`wav`, `mp3`, `m4a`, `flac`, `ogg`, `mkv`, etc.).
pub fn probe_audio_metadata(path: &Path) -> Result<AudioFileMetadata, PlaybackError> {
    let format = open_format(path)?;
    for track in format.tracks() {
        let Some(params) = track.codec_params.as_ref().and_then(|p| p.audio()) else {
            continue;
        };
        if params.codec == CODEC_ID_NULL_AUDIO {
            continue;
        }
        let sample_rate = params.sample_rate.unwrap_or(48_000);
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count() as u16)
            .unwrap_or(2)
            .max(1);
        let duration_ms = match (track.num_frames, track.time_base) {
            (Some(n_frames), Some(tb)) => tb
                .calc_time((n_frames as i64).into())
                .map(|t| (t.as_nanos().max(0) as u64) / 1_000_000)
                .unwrap_or_else(|| {
                    if sample_rate > 0 {
                        ((n_frames as f64 / sample_rate as f64) * 1000.0).round() as u64
                    } else {
                        0
                    }
                }),
            (Some(n_frames), None) if sample_rate > 0 => {
                ((n_frames as f64 / sample_rate as f64) * 1000.0).round() as u64
            }
            _ => 0,
        };
        return Ok(AudioFileMetadata {
            duration_ms,
            sample_rate,
            channels,
        });
    }
    Err(PlaybackError::NoAudioTrack(path.to_path_buf()))
}

enum PlayerCommand {
    Load(
        PathBuf,
        mpsc::Sender<Result<AudioFileMetadata, PlaybackError>>,
    ),
    Play,
    Pause,
    Seek(u64),
    Stop,
    PlayCue(UiSoundCue),
    Shutdown,
}

struct SharedTransport {
    position_ms: AtomicU64,
    duration_ms: AtomicU64,
    is_playing: AtomicBool,
    playback_rate_bits: AtomicU32,
    volume_bits: AtomicU32,
    is_muted: AtomicBool,
    rms_bits: AtomicU32,
}

impl Default for SharedTransport {
    fn default() -> Self {
        Self {
            position_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(0),
            is_playing: AtomicBool::new(false),
            playback_rate_bits: AtomicU32::new(1.0f32.to_bits()),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            is_muted: AtomicBool::new(false),
            rms_bits: AtomicU32::new(0.0f32.to_bits()),
        }
    }
}

impl SharedTransport {
    fn snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            position_ms: self.position_ms.load(Ordering::Relaxed),
            duration_ms: self.duration_ms.load(Ordering::Relaxed),
            is_playing: self.is_playing.load(Ordering::Relaxed),
            playback_rate: f32::from_bits(self.playback_rate_bits.load(Ordering::Relaxed)),
            volume: f32::from_bits(self.volume_bits.load(Ordering::Relaxed)),
            is_muted: self.is_muted.load(Ordering::Relaxed),
            rms_level: f32::from_bits(self.rms_bits.load(Ordering::Relaxed)),
        }
    }
}

/// Thread-safe handle to the background native audio playback worker.
#[derive(Clone)]
pub struct NativeAudioPlayer {
    tx: mpsc::Sender<PlayerCommand>,
    shared: Arc<SharedTransport>,
}

impl Default for NativeAudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAudioPlayer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(SharedTransport::default());
        let shared_for_worker = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("sona-audio-playback".to_string())
            .spawn(move || run_playback_worker(rx, shared_for_worker));
        Self { tx, shared }
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.shared.snapshot()
    }

    pub fn load(&self, path: PathBuf) -> Result<AudioFileMetadata, PlaybackError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(PlayerCommand::Load(path, reply_tx))
            .map_err(|_| PlaybackError::WorkerStopped)?;
        reply_rx.recv().map_err(|_| PlaybackError::WorkerStopped)?
    }

    pub fn play(&self) -> Result<(), PlaybackError> {
        self.tx
            .send(PlayerCommand::Play)
            .map_err(|_| PlaybackError::WorkerStopped)
    }

    pub fn pause(&self) -> Result<(), PlaybackError> {
        self.tx
            .send(PlayerCommand::Pause)
            .map_err(|_| PlaybackError::WorkerStopped)
    }

    pub fn seek_ms(&self, position_ms: u64) -> Result<(), PlaybackError> {
        self.shared
            .position_ms
            .store(position_ms, Ordering::Relaxed);
        self.tx
            .send(PlayerCommand::Seek(position_ms))
            .map_err(|_| PlaybackError::WorkerStopped)
    }

    pub fn set_playback_rate(&self, rate: f32) {
        let clamped = rate.clamp(0.5, 2.0);
        self.shared
            .playback_rate_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn set_volume(&self, volume: f32) {
        let clamped = volume.clamp(0.0, 1.0);
        self.shared
            .volume_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.is_muted.store(muted, Ordering::Relaxed);
    }

    pub fn stop(&self) -> Result<(), PlaybackError> {
        self.tx
            .send(PlayerCommand::Stop)
            .map_err(|_| PlaybackError::WorkerStopped)
    }

    pub fn play_cue(&self, cue: UiSoundCue) {
        let _ = self.tx.send(PlayerCommand::PlayCue(cue));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(PlayerCommand::Shutdown);
    }
}

struct LoadedTrack {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    source_sample_rate: u32,
    source_channels: usize,
    duration_ms: u64,
    position_frames: f64,
    eof: bool,
}

fn open_track(path: &Path) -> Result<(LoadedTrack, AudioFileMetadata), PlaybackError> {
    let meta = probe_audio_metadata(path)?;
    let format = open_format(path)?;
    let decoder_opts = AudioDecoderOptions::default();

    let mut chosen = None;
    for track in format.tracks() {
        let Some(params) = track.codec_params.as_ref().and_then(|p| p.audio()) else {
            continue;
        };
        if params.codec == CODEC_ID_NULL_AUDIO {
            continue;
        }
        if let Ok(dec) = symphonia::default::get_codecs().make_audio_decoder(params, &decoder_opts)
        {
            chosen = Some((track.id, dec));
            break;
        }
    }

    let (track_id, decoder) =
        chosen.ok_or_else(|| PlaybackError::NoAudioTrack(path.to_path_buf()))?;

    let loaded = LoadedTrack {
        format,
        decoder,
        track_id,
        source_sample_rate: meta.sample_rate,
        source_channels: meta.channels as usize,
        duration_ms: meta.duration_ms,
        position_frames: 0.0,
        eof: false,
    };
    Ok((loaded, meta))
}

struct ActiveOutput {
    _stream: cpal::Stream,
    producer: ringbuf::HeapProd<f32>,
    sample_rate: u32,
    channels: usize,
}

fn create_output_stream(shared: Arc<SharedTransport>) -> Result<ActiveOutput, PlaybackError> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or(PlaybackError::NoOutputDevice)?;
    let config = device
        .default_output_config()
        .map_err(|e| PlaybackError::OutputStream(e.to_string()))?;
    let sample_rate = config.sample_rate();
    let channels = config.channels().max(1) as usize;

    let rb = HeapRb::<f32>::new(sample_rate as usize * channels * 3 / 2);
    let (producer, mut consumer) = rb.split();
    let stream_config: cpal::StreamConfig = config.into();

    let stream = device
        .build_output_stream(
            stream_config,
            move |data: &mut [f32], _| {
                let playing = shared.is_playing.load(Ordering::Relaxed);
                let muted = shared.is_muted.load(Ordering::Relaxed);
                let gain = if muted {
                    0.0
                } else {
                    f32::from_bits(shared.volume_bits.load(Ordering::Relaxed))
                };

                if !playing {
                    data.fill(0.0);
                    shared.rms_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                    return;
                }

                let mut sum_sq = 0.0f32;
                let mut count = 0usize;
                for slot in data.iter_mut() {
                    let raw = consumer.try_pop().unwrap_or(0.0);
                    let scaled = (raw * gain).clamp(-1.0, 1.0);
                    *slot = scaled;
                    sum_sq += scaled * scaled;
                    count += 1;
                }

                let rms = if count > 0 {
                    (sum_sq / count as f32).sqrt()
                } else {
                    0.0
                };
                shared.rms_bits.store(rms.to_bits(), Ordering::Relaxed);
            },
            |err| {
                log::warn!("[NativeAudioPlayer] Output stream error: {err}");
            },
            None,
        )
        .map_err(|e| PlaybackError::OutputStream(e.to_string()))?;

    stream
        .play()
        .map_err(|e| PlaybackError::OutputStream(e.to_string()))?;

    Ok(ActiveOutput {
        _stream: stream,
        producer,
        sample_rate,
        channels,
    })
}

fn resample_and_mix(
    src: &[f32],
    src_rate: u32,
    src_ch: usize,
    dst_rate: u32,
    dst_ch: usize,
    out: &mut Vec<f32>,
) {
    let src_frames = src.len() / src_ch.max(1);
    if src_frames == 0 {
        return;
    }
    let ratio = src_rate as f64 / dst_rate.max(1) as f64;
    let dst_frames = ((src_frames as f64) / ratio).round().max(1.0) as usize;
    out.reserve(dst_frames * dst_ch);

    for df in 0..dst_frames {
        let pos = df as f64 * ratio;
        let idx = (pos.floor() as usize).min(src_frames - 1);
        let next = (idx + 1).min(src_frames - 1);
        let frac = (pos - idx as f64) as f32;

        for dc in 0..dst_ch {
            let sc = dc % src_ch.max(1);
            let a = src[idx * src_ch + sc];
            let b = src[next * src_ch + sc];
            out.push(a + (b - a) * frac);
        }
    }
}

fn push_cue_tone(cue: UiSoundCue, out: &mut ActiveOutput) {
    let (freq_hz, duration_ms) = match cue {
        UiSoundCue::Start => (660.0f32, 70usize),
        UiSoundCue::Stop => (440.0f32, 70usize),
        UiSoundCue::Error => (280.0f32, 120usize),
    };
    let frames = (out.sample_rate as usize * duration_ms) / 1000;
    for f in 0..frames {
        let env = (std::f32::consts::PI * (f as f32 / frames.max(1) as f32)).sin();
        let sample = (2.0 * std::f32::consts::PI * freq_hz * f as f32 / out.sample_rate as f32)
            .sin()
            * 0.18
            * env;
        for _ in 0..out.channels {
            let _ = out.producer.try_push(sample);
        }
    }
}

fn run_playback_worker(rx: mpsc::Receiver<PlayerCommand>, shared: Arc<SharedTransport>) {
    let mut loaded: Option<LoadedTrack> = None;
    let mut output: Option<ActiveOutput> = None;
    let mut stretcher: Option<WsolaStretcher> = None;
    let mut interleaved = Vec::<f32>::new();
    let mut resampled = Vec::<f32>::new();
    let mut stretched = Vec::<f32>::new();
    let mut pending_out = Vec::<f32>::new();
    let mut pending_offset = 0usize;

    loop {
        let timeout = if shared.is_playing.load(Ordering::Relaxed) && loaded.is_some() {
            Duration::from_millis(8)
        } else {
            Duration::from_millis(40)
        };

        match rx.recv_timeout(timeout) {
            Ok(PlayerCommand::Shutdown) => break,
            Ok(PlayerCommand::Load(path, reply)) => {
                shared.is_playing.store(false, Ordering::Relaxed);
                shared.position_ms.store(0, Ordering::Relaxed);
                pending_out.clear();
                pending_offset = 0;
                if let Some(st) = stretcher.as_mut() {
                    st.reset();
                }

                match open_track(&path) {
                    Ok((track, meta)) => {
                        shared
                            .duration_ms
                            .store(meta.duration_ms, Ordering::Relaxed);
                        loaded = Some(track);
                        let _ = reply.send(Ok(meta));
                    }
                    Err(err) => {
                        loaded = None;
                        shared.duration_ms.store(0, Ordering::Relaxed);
                        let _ = reply.send(Err(err));
                    }
                }
            }
            Ok(PlayerCommand::Play) => {
                if loaded.is_some() {
                    if output.is_none() {
                        match create_output_stream(Arc::clone(&shared)) {
                            Ok(active) => {
                                stretcher =
                                    Some(WsolaStretcher::new(active.sample_rate, active.channels));
                                output = Some(active);
                            }
                            Err(err) => {
                                log::warn!("[NativeAudioPlayer] Could not open output: {err}");
                                continue;
                            }
                        }
                    }
                    shared.is_playing.store(true, Ordering::Relaxed);
                }
            }
            Ok(PlayerCommand::Pause) => {
                shared.is_playing.store(false, Ordering::Relaxed);
            }
            Ok(PlayerCommand::Stop) => {
                shared.is_playing.store(false, Ordering::Relaxed);
                shared.position_ms.store(0, Ordering::Relaxed);
                loaded = None;
                pending_out.clear();
                pending_offset = 0;
                if let Some(st) = stretcher.as_mut() {
                    st.reset();
                }
            }
            Ok(PlayerCommand::Seek(target_ms)) => {
                pending_out.clear();
                pending_offset = 0;
                if let Some(st) = stretcher.as_mut() {
                    st.reset();
                }
                if let Some(track) = loaded.as_mut()
                    && let Some(time) = Time::try_from_secs_f64(target_ms as f64 / 1000.0)
                {
                    let seek_to = SeekTo::Time {
                        time,
                        track_id: Some(track.track_id),
                    };
                    if track.format.seek(SeekMode::Accurate, seek_to).is_ok() {
                        track.decoder.reset();
                        track.position_frames =
                            (target_ms as f64 / 1000.0) * track.source_sample_rate as f64;
                        track.eof = false;
                        shared.position_ms.store(target_ms, Ordering::Relaxed);
                    }
                }
            }
            Ok(PlayerCommand::PlayCue(cue)) => {
                if output.is_none()
                    && let Ok(active) = create_output_stream(Arc::clone(&shared))
                {
                    stretcher = Some(WsolaStretcher::new(active.sample_rate, active.channels));
                    output = Some(active);
                }
                if let Some(active) = output.as_mut() {
                    push_cue_tone(cue, active);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if !shared.is_playing.load(Ordering::Relaxed) {
            continue;
        }
        let (Some(track), Some(active), Some(st)) =
            (loaded.as_mut(), output.as_mut(), stretcher.as_mut())
        else {
            continue;
        };

        let rate = f32::from_bits(shared.playback_rate_bits.load(Ordering::Relaxed));
        st.set_rate(rate);

        while pending_offset < pending_out.len() {
            let pushed = active.producer.push_slice(&pending_out[pending_offset..]);
            pending_offset += pushed;
            if pushed == 0 {
                break;
            }
        }
        if pending_offset >= pending_out.len() {
            pending_out.clear();
            pending_offset = 0;
        }

        while active.producer.vacant_len() >= active.sample_rate as usize * active.channels / 4
            && pending_out.is_empty()
            && !track.eof
        {
            match track.format.next_packet() {
                Ok(Some(packet)) => {
                    if packet.track_id != track.track_id {
                        continue;
                    }
                    match track.decoder.decode(&packet) {
                        Ok(decoded) => {
                            let frames = decoded.frames();
                            if frames == 0 {
                                continue;
                            }
                            interleaved.clear();
                            decoded.copy_to_vec_interleaved(&mut interleaved);

                            resampled.clear();
                            resample_and_mix(
                                &interleaved,
                                track.source_sample_rate,
                                track.source_channels,
                                active.sample_rate,
                                active.channels,
                                &mut resampled,
                            );

                            stretched.clear();
                            st.process(&resampled, &mut stretched);

                            let pushed = active.producer.push_slice(&stretched);
                            if pushed < stretched.len() {
                                pending_out.extend_from_slice(&stretched[pushed..]);
                                pending_offset = 0;
                            }

                            track.position_frames += frames as f64;
                            let pos_ms = ((track.position_frames / track.source_sample_rate as f64)
                                * 1000.0)
                                .round() as u64;
                            let clamped_ms = if track.duration_ms > 0 {
                                pos_ms.min(track.duration_ms)
                            } else {
                                pos_ms
                            };
                            shared.position_ms.store(clamped_ms, Ordering::Relaxed);
                        }
                        Err(SymphoniaError::DecodeError(_)) => continue,
                        Err(_) => {
                            track.eof = true;
                            break;
                        }
                    }
                }
                Ok(None) | Err(SymphoniaError::IoError(_)) => {
                    track.eof = true;
                    stretched.clear();
                    st.flush(&mut stretched);
                    let pushed = active.producer.push_slice(&stretched);
                    if pushed < stretched.len() {
                        pending_out.extend_from_slice(&stretched[pushed..]);
                        pending_offset = 0;
                    }
                    break;
                }
                Err(SymphoniaError::ResetRequired) => {
                    track.decoder.reset();
                }
                Err(_) => {
                    track.eof = true;
                    break;
                }
            }
        }

        if track.eof && pending_out.is_empty() && active.producer.is_empty() {
            shared.is_playing.store(false, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_test_wav(path: &Path, sample_rate: u32, seconds: u32) {
        let num_samples = sample_rate * seconds;
        let data_size = num_samples * 2;
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_size).to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        let zeros = vec![0u8; data_size as usize];
        f.write_all(&zeros).unwrap();
    }

    #[test]
    fn probes_wav_metadata_headlessly() {
        let temp = tempfile::tempdir().unwrap();
        let wav_path = temp.path().join("sample.wav");
        write_test_wav(&wav_path, 16_000, 2);

        let meta = probe_audio_metadata(&wav_path).unwrap();
        assert_eq!(meta.sample_rate, 16_000);
        assert_eq!(meta.channels, 1);
        assert_eq!(meta.duration_ms, 2_000);
    }

    #[test]
    fn player_loads_metadata_and_clamps_rate_and_volume() {
        let temp = tempfile::tempdir().unwrap();
        let wav_path = temp.path().join("sample.wav");
        write_test_wav(&wav_path, 16_000, 1);

        let player = NativeAudioPlayer::new();
        let meta = player.load(wav_path).unwrap();
        assert_eq!(meta.duration_ms, 1_000);

        player.set_playback_rate(3.5);
        player.set_volume(1.5);
        player.set_muted(true);
        let snap = player.snapshot();
        assert_eq!(snap.duration_ms, 1_000);
        assert!((snap.playback_rate - 2.0).abs() < 1e-4);
        assert!((snap.volume - 1.0).abs() < 1e-4);
        assert!(snap.is_muted);

        player.shutdown();
    }
}

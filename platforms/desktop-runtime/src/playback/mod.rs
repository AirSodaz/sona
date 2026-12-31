//! Native cross-platform audio playback engine built on workspace `cpal 0.18`,
//! `symphonia 0.6`, `ringbuf 0.6`, and a pure-Rust WSOLA pitch-preserving
//! time-stretcher.

pub mod engine;
pub mod wsola;

pub use engine::{
    AudioFileMetadata, NativeAudioPlayer, PlaybackError, PlaybackSnapshot, UiSoundCue,
    probe_audio_metadata,
};
pub use wsola::WsolaStretcher;

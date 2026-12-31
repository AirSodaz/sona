//! Native audio playback foundation (M3 target: cpal 0.18 + symphonia 0.6 +
//! ringbuf 0.6 + pure-Rust WSOLA time-stretching).

/// Snapshot of the native playback transport state pushed to UI observers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackSnapshot {
    pub position_ms: u64,
    pub duration_ms: u64,
    pub is_playing: bool,
    pub playback_rate: f32,
    pub volume: f32,
    pub is_muted: bool,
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
        }
    }
}

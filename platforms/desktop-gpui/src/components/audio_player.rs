use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use sona_desktop_runtime::NativeAudioPlayer;

use crate::theme::SonaTheme;

const PLAYBACK_RATES: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

/// Native audio player bar bound directly to `sona-desktop-runtime`'s
/// `NativeAudioPlayer` (Symphonia 0.6 + cpal 0.18 + WSOLA pitch-preserving speed).
#[derive(IntoElement)]
pub struct AudioPlayerBar {
    player: NativeAudioPlayer,
    has_audio: bool,
}

impl AudioPlayerBar {
    pub fn new(player: NativeAudioPlayer, has_audio: bool) -> Self {
        Self { player, has_audio }
    }
}

impl gpui_kit::RenderOnce for AudioPlayerBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let snap = self.player.snapshot();
        let progress = if snap.duration_ms > 0 {
            (snap.position_ms as f32 / snap.duration_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let player_play = self.player.clone();
        let is_playing = snap.is_playing;

        let player_rate = self.player.clone();
        let next_rate = next_playback_rate(snap.playback_rate);

        let player_mute = self.player.clone();
        let is_muted = snap.is_muted;

        let rate_label = SharedString::from(format!("{:.2}x", snap.playback_rate));
        let time_label = SharedString::from(format!(
            "{} / {}",
            format_ms(snap.position_ms),
            format_ms(snap.duration_ms)
        ));

        h_flex()
            .w_full()
            .gap_3()
            .px_4()
            .py_2()
            .bg(tokens.bg_secondary)
            .border_t_1()
            .border_color(tokens.border_subtle)
            .child(
                Button::new("audio-play-pause")
                    .primary()
                    .xsmall()
                    .disabled(!self.has_audio)
                    .icon(if is_playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .on_click(move |_, _, _| {
                        if is_playing {
                            let _ = player_play.pause();
                        } else {
                            let _ = player_play.play();
                        }
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.text_secondary)
                    .w(px(92.0))
                    .child(time_label),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(6.0))
                    .rounded_full()
                    .bg(tokens.bg_tertiary)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui_kit::relative(progress))
                            .bg(tokens.brand),
                    ),
            )
            .child(
                Button::new("audio-rate-cycle")
                    .ghost()
                    .xsmall()
                    .disabled(!self.has_audio)
                    .label(rate_label)
                    .tooltip("Pitch-preserving playback speed (WSOLA)")
                    .on_click(move |_, _, _| {
                        player_rate.set_playback_rate(next_rate);
                    }),
            )
            .child(
                Button::new("audio-mute-toggle")
                    .ghost()
                    .xsmall()
                    .disabled(!self.has_audio)
                    .icon(IconName::Volume)
                    .tooltip(if is_muted { "Unmute" } else { "Mute" })
                    .on_click(move |_, _, _| {
                        player_mute.set_muted(!is_muted);
                    }),
            )
    }
}

fn next_playback_rate(current: f32) -> f32 {
    for &rate in &PLAYBACK_RATES {
        if rate > current + 0.05 {
            return rate;
        }
    }
    PLAYBACK_RATES[0]
}

fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, deferred, div, px, relative,
    transparent_black,
};
use sona_desktop_runtime::NativeAudioPlayer;

use crate::theme::{RADIUS_MD, SHADOW_XL, SonaTheme, box_shadows};

const PLAYBACK_RATES: [f32; 7] = [0.5, 0.8, 1.0, 1.25, 1.5, 2.0, 3.0];

/// Native audio player footer bar aligned 1:1 with Tauri's `AudioPlayer.tsx`
/// and `.audio-player`:
/// - `bg_secondary` strip with top hairline;
/// - Ghost play/pause button (`36×36`), monospace current & total time labels
///   flanking an interactive click-to-seek timeline;
/// - Playback speed pill (`0.5x | 0.8x | 1x | 1.25x | 1.5x | 2x | 3x`) with
///   drop-up menu selector;
/// - Mute toggle + interactive volume slider bar (`0%–100%`).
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let snap = self.player.snapshot();
        let progress = if snap.duration_ms > 0 {
            (snap.position_ms as f32 / snap.duration_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let effective_volume = if snap.is_muted {
            0.0
        } else {
            snap.volume.clamp(0.0, 1.0)
        };

        let speed_menu_state = window.use_keyed_state("audio-speed-menu-open", cx, |_, _| false);
        let speed_menu_open = *speed_menu_state.read(cx);

        let player_play = self.player.clone();
        let is_playing = snap.is_playing;

        let player_mute = self.player.clone();
        let is_muted = snap.is_muted;

        let rate_label = SharedString::from(format_rate(snap.playback_rate));
        let pos_label = SharedString::from(format_ms(snap.position_ms));
        let dur_label = SharedString::from(format_ms(snap.duration_ms));
        let vol_pct = (effective_volume * 100.0).round() as u32;

        // 10 clickable seek buckets (matching clean scrubbing without raw drag pointer state)
        let seek_buckets = (0..20).map(|i| {
            let player_seek = self.player.clone();
            let dur = snap.duration_ms;
            let frac = (i as f32 + 0.5) / 20.0;
            let has_audio = self.has_audio;
            div()
                .id(SharedString::from(format!("audio-seek-step-{i}")))
                .flex_1()
                .h_full()
                .when(has_audio, |this| {
                    this.cursor_pointer().on_click(move |_, _, _| {
                        let target_ms = (dur as f32 * frac).round() as u64;
                        let _ = player_seek.seek_ms(target_ms);
                    })
                })
        });

        let volume_steps = (1..=10).map(|step| {
            let player_vol = self.player.clone();
            let val = step as f32 / 10.0;
            let has_audio = self.has_audio;
            div()
                .id(SharedString::from(format!("audio-vol-step-{step}")))
                .flex_1()
                .h_full()
                .when(has_audio, |this| {
                    this.cursor_pointer().on_click(move |_, _, _| {
                        player_vol.set_muted(false);
                        player_vol.set_volume(val);
                    })
                })
        });

        let speed_popover = speed_menu_open.then(|| {
            let speed_state_opt = speed_menu_state.clone();
            deferred(
                v_flex()
                    .id("audio-speed-dropdown")
                    .occlude()
                    .absolute()
                    .bottom(px(36.0))
                    .right_0()
                    .w(px(96.0))
                    .p(px(4.0))
                    .gap(px(2.0))
                    .rounded(px(RADIUS_MD))
                    .bg(tokens.bg_elevated)
                    .border_1()
                    .border_color(tokens.border)
                    .shadow(box_shadows(SHADOW_XL))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(PLAYBACK_RATES.into_iter().map(|rate| {
                        let selected = (snap.playback_rate - rate).abs() < 0.05;
                        let player_r = self.player.clone();
                        let st = speed_state_opt.clone();
                        h_flex()
                            .id(SharedString::from(format!("audio-rate-{rate}")))
                            .w_full()
                            .h(px(28.0))
                            .px(px(8.0))
                            .gap(px(6.0))
                            .items_center()
                            .rounded(px(7.0))
                            .when(selected, |s| s.bg(tokens.bg_secondary))
                            .text_size(px(12.5))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(tokens.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(tokens.bg_hover))
                            .on_click(move |_, _, cx| {
                                player_r.set_playback_rate(rate);
                                st.update(cx, |open, cx| {
                                    *open = false;
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .w(px(12.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(selected, |inner| {
                                        inner.child(
                                            Icon::new(IconName::Check)
                                                .size(px(12.0))
                                                .text_color(tokens.text_primary),
                                        )
                                    }),
                            )
                            .child(format_rate(rate))
                    })),
            )
            .with_priority(35)
        });

        let speed_state_toggle = speed_menu_state.clone();

        h_flex()
            .w_full()
            .items_center()
            .gap(px(16.0))
            .px(px(24.0))
            .py(px(12.0))
            .bg(tokens.bg_secondary)
            .border_t_1()
            .border_color(tokens.border)
            .flex_shrink_0()
            // Play / Pause ghost icon button matching AudioPlayer.tsx
            .child(
                h_flex()
                    .id("audio-play-pause")
                    .size(px(36.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(16.0))
                    .bg(transparent_black())
                    .text_color(tokens.text_primary)
                    .when(!self.has_audio, |s| s.opacity(0.45))
                    .when(self.has_audio, |s| {
                        s.cursor_pointer()
                            .hover(move |h| h.bg(tokens.bg_hover))
                            .on_click(move |_, _, _| {
                                if is_playing {
                                    let _ = player_play.pause();
                                } else {
                                    let _ = player_play.play();
                                }
                            })
                    })
                    .child(
                        Icon::new(if is_playing {
                            IconName::Pause
                        } else {
                            IconName::Play
                        })
                        .size(px(16.0)),
                    ),
            )
            // Timeline: current time | interactive seek track | duration
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(44.0))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.text_muted)
                            .child(pos_label),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .w_full()
                                    .h(px(5.0))
                                    .rounded_full()
                                    .bg(tokens.bg_tertiary)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(progress))
                                            .rounded_full()
                                            .bg(tokens.accent_primary),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .absolute()
                                    .inset_0()
                                    .children(seek_buckets),
                            ),
                    )
                    .child(
                        div()
                            .w(px(44.0))
                            .text_size(px(12.0))
                            .text_color(tokens.text_muted)
                            .child(dur_label),
                    ),
            )
            // Right controls: Speed dropdown + Mute toggle + Volume slider
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .relative()
                            .child(
                                h_flex()
                                    .id("audio-rate-cycle")
                                    .h(px(28.0))
                                    .px(px(8.0))
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(8.0))
                                    .bg(if speed_menu_open {
                                        tokens.bg_hover
                                    } else {
                                        transparent_black()
                                    })
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_secondary)
                                    .when(!self.has_audio, |s| s.opacity(0.45))
                                    .when(self.has_audio, |s| {
                                        s.cursor_pointer()
                                            .hover(move |h| {
                                                h.bg(tokens.bg_hover)
                                                    .text_color(tokens.text_primary)
                                            })
                                            .on_click(move |_, _, cx| {
                                                speed_state_toggle.update(cx, |open, cx| {
                                                    *open = !*open;
                                                    cx.notify();
                                                });
                                            })
                                    })
                                    .tooltip(|window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(
                                            "Playback speed (WSOLA)",
                                        )
                                        .build(window, cx)
                                    })
                                    .child(rate_label),
                            )
                            .children(speed_popover),
                    )
                    .child(
                        h_flex()
                            .id("audio-mute-toggle")
                            .size(px(32.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(14.0))
                            .text_color(tokens.text_secondary)
                            .when(!self.has_audio, |s| s.opacity(0.45))
                            .when(self.has_audio, |s| {
                                s.cursor_pointer()
                                    .hover(move |h| {
                                        h.bg(tokens.bg_hover).text_color(tokens.text_primary)
                                    })
                                    .on_click(move |_, _, _| {
                                        player_mute.set_muted(!is_muted);
                                    })
                            })
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(if is_muted {
                                    "Unmute"
                                } else {
                                    "Mute"
                                })
                                .build(window, cx)
                            })
                            .child(
                                Icon::new(if is_muted || effective_volume == 0.0 {
                                    IconName::VolumeX
                                } else {
                                    IconName::Volume2
                                })
                                .size(px(16.0)),
                            ),
                    )
                    .child(
                        div()
                            .id("audio-volume-slider")
                            .relative()
                            .w(px(76.0))
                            .h(px(16.0))
                            .flex()
                            .items_center()
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(format!("{vol_pct}%"))
                                    .build(window, cx)
                            })
                            .child(
                                div()
                                    .w_full()
                                    .h(px(4.0))
                                    .rounded_full()
                                    .bg(tokens.bg_tertiary)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(effective_volume))
                                            .rounded_full()
                                            .bg(tokens.text_secondary),
                                    ),
                            )
                            .child(h_flex().absolute().inset_0().children(volume_steps)),
                    ),
            )
    }
}

fn format_rate(rate: f32) -> String {
    if (rate - rate.round()).abs() < 0.01 {
        format!("{}x", rate.round() as i32)
    } else if ((rate * 10.0) - (rate * 10.0).round()).abs() < 0.01 {
        format!("{rate:.1}x")
    } else {
        format!("{rate:.2}x")
    }
}

fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

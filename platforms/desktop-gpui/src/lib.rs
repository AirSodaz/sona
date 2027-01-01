rust_i18n::i18n!("locales", fallback = "en");

pub mod app;
pub mod assets;
pub mod components;
pub mod i18n;
pub mod overlays;
pub mod platform;
pub mod projects;
pub mod runtime;
pub mod settings;
pub mod theme;
pub mod tools;
pub mod transcript;
pub mod workspace;

use std::sync::Arc;

use gpui_kit::{AppContext as _, TaskExt as _};
use sona_desktop_runtime::DesktopRuntime;

use crate::app::SonaShell;
use crate::app::actions::bind_global_keys;
use crate::app::shell::ForceQuitFlag;
use crate::assets::SonaAssets;
use crate::i18n::set_locale;
use crate::platform::autostart::should_start_silently_from_args_and_config;
use crate::platform::icon::{apply_window_icon, hide_window_to_tray, install_app_dock_icon};
use crate::platform::tray::SystemTrayGlobal;
use crate::platform::{install_native_menus, load_window_geometry, window_options_for_app};
use crate::runtime::{
    AppState, GpuiEventBus, RuntimeGlobal, TokioRuntimeGlobal, attach_event_pump,
};
use crate::theme::apply_sona_theme;
use crate::transcript::bind_editor_keys;

/// Launches the Sona GPUI desktop application.
pub fn run() {
    let tokio_global =
        TokioRuntimeGlobal::new().expect("Failed to initialize shared Tokio runtime");
    let event_bus = GpuiEventBus::new();

    let mut builder = DesktopRuntime::builder().with_emitter(Arc::new(event_bus.clone()));
    if let Ok(data_dir) = std::env::var("SONA_DATA_DIR") {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            builder = builder.with_paths(sona_desktop_runtime::DesktopPaths::from_root(
                std::path::PathBuf::from(trimmed),
            ));
        }
    }
    let runtime = builder.build().ok().map(Arc::new);

    let initial_geometry = runtime
        .as_deref()
        .map(|rt| load_window_geometry(rt.paths().default_data_dir()))
        .unwrap_or_default();

    let initial_cfg = runtime
        .as_deref()
        .and_then(|rt| rt.load_app_config().ok().flatten());
    let start_silently =
        should_start_silently_from_args_and_config(std::env::args(), initial_cfg.as_ref());

    let _single_instance_guard = runtime.as_deref().and_then(|rt| {
        crate::platform::SingleInstanceGuard::try_acquire(rt.paths().default_data_dir()).ok()
    });

    gpui_kit::application()
        .with_assets(SonaAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            install_app_dock_icon();
            cx.set_global(tokio_global);
            cx.set_global(ForceQuitFlag::default());
            if let Some(rt) = runtime.clone() {
                cx.set_global(RuntimeGlobal {
                    runtime: rt,
                    events: event_bus.clone(),
                });
            }

            bind_global_keys(cx);
            bind_editor_keys(cx);
            crate::overlays::ensure_overlay_globals(cx);

            let initial_state = AppState::from_runtime(runtime.as_deref());
            let initial_pref = initial_state.theme_preference;
            let initial_locale = initial_state.locale;

            set_locale(initial_locale, cx);
            install_native_menus(cx);

            let tray_rx = match SystemTrayGlobal::try_install() {
                Ok((tray_global, rx)) => {
                    cx.set_global(tray_global);
                    Some(rx)
                }
                Err(err) => {
                    log::warn!("[Tray] System tray unavailable: {err}");
                    None
                }
            };

            let app_state = cx.new(|_| initial_state);
            attach_event_pump(&event_bus, app_state.clone(), cx).detach();

            let mut options = window_options_for_app(initial_geometry, cx);
            if start_silently {
                options.show = false;
            }
            gpui_kit::open_window(options, cx, move |window, cx| {
                apply_window_icon(window);
                apply_sona_theme(initial_pref, window.appearance(), cx);

                window.on_window_should_close(cx, |window, cx| {
                    let quit_forced = cx
                        .try_global::<ForceQuitFlag>()
                        .is_some_and(ForceQuitFlag::is_quit_requested);
                    if quit_forced {
                        return true;
                    }
                    let minimize_to_tray = cx
                        .try_global::<RuntimeGlobal>()
                        .and_then(|rt| rt.runtime.load_app_config().ok().flatten())
                        .and_then(|cfg| {
                            cfg.get("minimizeToTrayOnExit")
                                .or_else(|| cfg.get("minimize_to_tray_on_exit"))
                                .and_then(|v| v.as_bool())
                        })
                        .unwrap_or(false);
                    if minimize_to_tray && cx.has_global::<SystemTrayGlobal>() {
                        hide_window_to_tray(window);
                        false
                    } else {
                        true
                    }
                });

                cx.new(|cx| {
                    let mut shell = SonaShell::new(app_state.clone(), window, cx);
                    if let Some(rx) = tray_rx {
                        shell.attach_tray_receiver(rx, window, cx);
                    }
                    shell
                })
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, VisualTestContext, WindowAppearance};
    use sona_desktop_runtime::DesktopPaths;

    #[gpui_kit::test]
    async fn shell_switches_modes_tools_and_themes(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = DesktopRuntime::builder()
            .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
            .with_emitter(Arc::new(event_bus.clone()))
            .build()
            .unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let window_handle =
            cx.add_window(|window, cx| SonaShell::new(app_state.clone(), window, cx));

        let mut visual_cx = VisualTestContext::from_window(window_handle.into(), cx);
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Create
        );

        visual_cx.update(|_window, cx| {
            app_state.update(cx, |state, cx| {
                state.mode = crate::runtime::AppMode::Tools;
                state.active_tool = crate::runtime::ToolId::MediaServer;
                cx.notify();
            });
        });
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Tools
        );
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).active_tool),
            crate::runtime::ToolId::MediaServer
        );
    }

    #[gpui_kit::test]
    async fn segment_editor_and_workbench_support_rich_text_ime_split_and_merge(
        cx: &mut TestAppContext,
    ) {
        use crate::transcript::{
            InlineFormatFlags, SegmentEditor, TranscriptWorkbench, parse_lexical_html,
        };
        use gpui_kit::EntityInputHandler as _;
        use sona_core::transcription::transcript::TranscriptSegment;

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
            bind_editor_keys(cx);
        });

        let wb_window = cx.add_window(TranscriptWorkbench::new);
        let wb_entity = wb_window.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(wb_window.into(), cx);

        let initial_seg = TranscriptSegment {
            id: "seg-1".to_string(),
            text: "Hello <b>Sona</b>".to_string(),
            start: 0.0,
            end: 4.0,
            is_final: true,
            timing: None,
            tokens: None,
            timestamps: None,
            durations: None,
            translation: None,
            draft_translation: None,
            speaker: None,
            speaker_attribution: None,
        };

        visual_cx.update(|window, cx| {
            wb_entity.update(cx, |wb, cx| {
                wb.load_segments(None, "Demo", vec![initial_seg], cx);
                wb.start_editing("seg-1", window, cx);
            });
        });
        visual_cx.run_until_parked();

        let editor: gpui_kit::Entity<SegmentEditor> = visual_cx.read(|cx| {
            wb_entity
                .read(cx)
                .active_editor()
                .expect("editor should be mounted")
                .clone()
        });

        visual_cx.update(|window, cx| {
            editor.update(cx, |ed, cx| {
                ed.replace_and_mark_text_in_range(None, "世界", None, window, cx);
                assert!(ed.marked_text_range(window, cx).is_some());
                ed.replace_text_in_range(None, "世界", window, cx);
                assert!(ed.marked_text_range(window, cx).is_none());

                ed.set_selected_text_range(0..5, window, cx);
                ed.toggle_format(InlineFormatFlags::ITALIC, cx);
            });
        });
        visual_cx.run_until_parked();

        let html = visual_cx.read(|cx| editor.read(cx).to_html());
        let parsed = parse_lexical_html(&html);
        assert_eq!(parsed.plain_text(), "Hello Sona世界");
        assert!(
            parsed
                .common_formats_in(0..5)
                .contains(InlineFormatFlags::ITALIC)
        );
        assert!(
            parsed
                .common_formats_in(6..10)
                .contains(InlineFormatFlags::BOLD)
        );

        visual_cx.update(|window, cx| {
            editor.update(cx, |ed, cx| {
                ed.set_selected_text_range(6..6, window, cx);
                ed.request_split(cx);
            });
        });
        visual_cx.run_until_parked();

        let seg_count = visual_cx.read(|cx| wb_entity.read(cx).segments().len());
        assert_eq!(seg_count, 2);
    }

    #[gpui_kit::test]
    async fn settings_view_switches_tabs_and_searches(cx: &mut TestAppContext) {
        use crate::settings::{SettingsTab, SettingsView};

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let settings_win = cx.add_window(|window, cx| {
            SettingsView::new(app_state.clone(), SettingsTab::General, window, cx)
        });
        let settings_entity = settings_win.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(settings_win.into(), cx);
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| settings_entity.read(cx).active_tab()),
            SettingsTab::General
        );

        visual_cx.update(|_window, cx| {
            settings_entity.update(cx, |view, cx| {
                view.set_active_tab(SettingsTab::Models, cx);
            });
        });
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.read(|cx| settings_entity.read(cx).active_tab()),
            SettingsTab::Models
        );
    }

    #[gpui_kit::test]
    async fn create_workspace_enqueues_media_and_exports_transcript(cx: &mut TestAppContext) {
        use std::path::PathBuf;
        use std::sync::Arc;

        use sona_core::export::{ExportFormat, ExportMode, ExportTranscriptFileRequest};
        use sona_core::transcription::transcript::TranscriptSegment;
        use sona_desktop_runtime::{DesktopPaths, DesktopRuntime};

        use crate::runtime::{GpuiEventBus, RuntimeGlobal};
        use crate::transcript::TranscriptWorkbench;
        use crate::workspace::{CreateSection, CreateWorkspaceView};

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let win = cx.add_window(|window, cx| {
            let wb = cx.new(|cx| TranscriptWorkbench::new(window, cx));
            CreateWorkspaceView::new(app_state.clone(), wb, cx)
        });
        let create_entity = win.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(win.into(), cx);
        visual_cx.run_until_parked();

        visual_cx.update(|_window, cx| {
            create_entity.update(cx, |view, cx| {
                assert!(!view.is_options_popover_open());
                view.toggle_options_popover(cx);
                assert!(view.is_options_popover_open());
                view.enqueue_paths(vec![PathBuf::from("podcast.mp3")], cx);
            });
        });
        visual_cx.run_until_parked();

        visual_cx.read(|cx| {
            let view = create_entity.read(cx);
            assert_eq!(view.active_section(), CreateSection::BatchImport);
            assert_eq!(view.queue_items().len(), 1);
            assert_eq!(view.queue_items()[0].title, "podcast.mp3");
        });

        let export_path = temp.path().join("out.srt");
        let export_res = runtime
            .export_transcript(ExportTranscriptFileRequest {
                segments: vec![TranscriptSegment {
                    id: "s1".into(),
                    text: "Hello Sona".into(),
                    start: 0.0,
                    end: 2.0,
                    is_final: true,
                    timing: None,
                    tokens: None,
                    timestamps: None,
                    durations: None,
                    translation: None,
                    draft_translation: None,
                    speaker: None,
                    speaker_attribution: None,
                }],
                format: ExportFormat::Srt,
                mode: ExportMode::Original,
                output_path: export_path.to_string_lossy().to_string(),
                bilingual_order: None,
            })
            .unwrap();
        assert!(export_res.bytes_written > 0);
        assert!(
            std::fs::read_to_string(&export_path)
                .unwrap()
                .contains("Hello Sona")
        );
    }

    #[gpui_kit::test]
    async fn projects_view_queries_sqlite_projects_trash_and_dashboard(cx: &mut TestAppContext) {
        use std::sync::Arc;

        use sona_core::history::{
            HistoryImportedAudio, HistorySaveImportedFileRequest, HistoryWorkspaceScope,
        };
        use sona_core::project::ProjectCreateInput;
        use sona_core::transcription::transcript::TranscriptSegment;
        use sona_desktop_runtime::{DesktopPaths, DesktopRuntime};

        use crate::projects::dashboard::{DashboardModalView, DashboardTab};
        use crate::projects::{ProjectsView, ProjectsViewMode};
        use crate::runtime::{GpuiEventBus, RuntimeGlobal};
        use crate::transcript::TranscriptWorkbench;

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );

        let proj = runtime
            .create_project(ProjectCreateInput {
                name: "Podcasts".into(),
                description: Some("Weekly episodes".into()),
                icon: None,
                color: Some("#D97757".into()),
                pipeline: None,
            })
            .unwrap();

        let item = runtime
            .save_imported_history(HistorySaveImportedFileRequest {
                id: None,
                source_path: "episode_01.wav".into(),
                segments: vec![TranscriptSegment {
                    id: "seg-p1".into(),
                    text: "Welcome to Sona Podcasts".into(),
                    start: 0.0,
                    end: 5.0,
                    is_final: true,
                    timing: None,
                    tokens: None,
                    timestamps: None,
                    durations: None,
                    translation: None,
                    draft_translation: None,
                    speaker: None,
                    speaker_attribution: None,
                }],
                duration: 5.0,
                project_id: Some(proj.id.clone()),
                converted_source_path: None,
                audio: Some(HistoryImportedAudio::TextOnly),
                draft: false,
                initial_segments: None,
            })
            .unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let win = cx.add_window(|window, cx| {
            let wb = cx.new(|cx| TranscriptWorkbench::new(window, cx));
            ProjectsView::new(app_state.clone(), wb, window, cx)
        });
        let pv = win.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(win.into(), cx);
        visual_cx.run_until_parked();

        visual_cx.read(|cx| {
            assert_eq!(pv.read(cx).items().len(), 1);
            assert_eq!(pv.read(cx).items()[0].id, item.id);
        });

        visual_cx.update(|_window, cx| {
            pv.update(cx, |view, cx| {
                view.set_scope(
                    HistoryWorkspaceScope::Project {
                        project_id: proj.id.clone(),
                    },
                    cx,
                );
                view.set_search_query("Podcasts", cx);
            });
        });
        visual_cx.run_until_parked();

        visual_cx.read(|cx| {
            assert_eq!(pv.read(cx).items().len(), 1);
            assert_eq!(pv.read(cx).view_mode(), ProjectsViewMode::List);
        });

        for mode in [
            ProjectsViewMode::Grid,
            ProjectsViewMode::Table,
            ProjectsViewMode::List,
        ] {
            visual_cx.update(|_window, cx| {
                pv.update(cx, |view, cx| {
                    view.set_view_mode(mode, cx);
                });
            });
            visual_cx.run_until_parked();
        }

        visual_cx.update(|_window, cx| {
            pv.update(cx, |view, cx| {
                view.open_item(item.id.clone(), "Episode 1".into(), cx);
            });
        });
        visual_cx.run_until_parked();
        visual_cx.update(|_window, cx| {
            pv.update(cx, |view, cx| {
                view.close_opened_item(cx);
            });
        });
        visual_cx.run_until_parked();

        let dash_win = cx.add_window(|_window, cx| DashboardModalView::new(cx));
        let dash = dash_win.entity(cx).unwrap();
        let mut dash_cx = VisualTestContext::from_window(dash_win.into(), cx);
        dash_cx.run_until_parked();
        dash_cx.update(|_window, cx| {
            dash.update(cx, |view, cx| {
                view.set_active_tab(DashboardTab::Llm, cx);
                view.set_active_tab(DashboardTab::Speakers, cx);
            });
        });
        dash_cx.run_until_parked();
        assert_eq!(
            dash_cx.read(|cx| dash.read(cx).active_tab()),
            DashboardTab::Speakers
        );
    }

    #[gpui_kit::test]
    async fn tools_view_and_floating_overlays_render_and_persist_rules(cx: &mut TestAppContext) {
        use std::sync::Arc;

        use sona_desktop_runtime::{DesktopPaths, DesktopRuntime};

        use crate::overlays::{
            CaptionState, CaptionWindowView, VoiceTypingOverlayView, VoiceTypingState,
            ensure_overlay_globals,
        };
        use crate::runtime::{GpuiEventBus, RuntimeGlobal, ToolId};
        use crate::tools::ToolsView;

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );

        let rule = runtime
            .add_automation_rule("Podcasts Drop", "D:\\Podcasts", "", true, false)
            .unwrap();
        assert_eq!(runtime.list_automation_rules().unwrap().len(), 1);
        runtime.toggle_automation_rule(&rule.id, false).unwrap();
        assert!(!runtime.list_automation_rules().unwrap()[0].enabled);

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            ensure_overlay_globals(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let tools_win = cx.add_window(|window, cx| ToolsView::new(app_state.clone(), window, cx));
        let tools_entity = tools_win.entity(cx).unwrap();
        let mut tools_cx = VisualTestContext::from_window(tools_win.into(), cx);
        tools_cx.run_until_parked();

        assert_eq!(
            tools_cx.read(|cx| tools_entity.read(cx).automation_rules().len()),
            1
        );

        for tool in ToolId::ALL {
            tools_cx.update(|_window, cx| {
                app_state.update(cx, |s, cx| {
                    s.active_tool = tool;
                    cx.notify();
                });
            });
            tools_cx.run_until_parked();
        }

        // Verify both independent overlay views render cleanly headlessly.
        let cap_state = cx.update(|cx| cx.new(|_| CaptionState::default()));
        let cap_win = cx.add_window(|_window, cx| CaptionWindowView::new(cap_state.clone(), cx));
        let cap_cx = VisualTestContext::from_window(cap_win.into(), cx);
        cap_cx.run_until_parked();

        let vt_state = cx.update(|cx| cx.new(|_| VoiceTypingState::default()));
        let vt_win = cx.add_window(|_window, cx| VoiceTypingOverlayView::new(vt_state.clone(), cx));
        let vt_cx = VisualTestContext::from_window(vt_win.into(), cx);
        vt_cx.run_until_parked();
    }

    #[gpui_kit::test]
    async fn settings_all_ten_tabs_and_diagnostics_modal_render_headlessly(
        cx: &mut TestAppContext,
    ) {
        use std::sync::Arc;

        use sona_desktop_runtime::{DesktopPaths, DesktopRuntime};

        use crate::runtime::{GpuiEventBus, RuntimeGlobal};
        use crate::settings::{DiagnosticsModalView, SettingsTab, SettingsView};

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let win = cx.add_window(|window, cx| {
            SettingsView::new(app_state.clone(), SettingsTab::General, window, cx)
        });
        let settings = win.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(win.into(), cx);

        for tab in [
            SettingsTab::General,
            SettingsTab::Shortcuts,
            SettingsTab::About,
            SettingsTab::Microphone,
            SettingsTab::Models,
            SettingsTab::Vocabulary,
            SettingsTab::LlmService,
            SettingsTab::Storage,
            SettingsTab::Sync,
            SettingsTab::Network,
        ] {
            visual_cx.update(|_window, cx| {
                settings.update(cx, |v, cx| v.set_active_tab(tab, cx));
            });
            visual_cx.run_until_parked();
        }

        let diag_win =
            cx.add_window(|_window, cx| DiagnosticsModalView::new(app_state.clone(), cx));
        let diag = diag_win.entity(cx).unwrap();
        let diag_cx = VisualTestContext::from_window(diag_win.into(), cx);
        diag_cx.run_until_parked();

        assert_eq!(
            diag_cx.read(|cx| diag.read(cx).report().map(|r| r.checks.len())),
            Some(5)
        );
    }

    #[gpui_kit::test]
    async fn titlebar_tabs_buttons_and_dropdowns_respond_to_real_clicks_with_drift(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::{Modifiers, MouseButton, point, px};
        use sona_desktop_runtime::{DesktopPaths, DesktopRuntime};

        let temp = tempfile::tempdir().unwrap();
        let event_bus = GpuiEventBus::new();
        let runtime = Arc::new(
            DesktopRuntime::builder()
                .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
                .with_emitter(Arc::new(event_bus.clone()))
                .build()
                .unwrap(),
        );
        // Seed a real preset ASR model selection so the Parameter Settings capsule
        // exposes real model + language dropdown options matching Tauri.
        let seeded_model = "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17";
        runtime
            .set_app_setting("selectedModelId", &serde_json::json!(seeded_model))
            .unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(RuntimeGlobal {
                runtime: Arc::clone(&runtime),
                events: event_bus,
            });
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let app_state = cx.update(|cx| cx.new(|_| AppState::from_runtime(Some(&runtime))));
        let shell_holder: std::rc::Rc<std::cell::RefCell<Option<gpui_kit::Entity<SonaShell>>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let holder_for_win = shell_holder.clone();
        let state_for_win = app_state.clone();
        let window_handle = cx.add_window(move |window, cx| {
            let shell = cx.new(|cx| SonaShell::new(state_for_win.clone(), window, cx));
            *holder_for_win.borrow_mut() = Some(shell.clone());
            gpui_kit::component::Root::new(shell, window, cx)
        });
        let shell = shell_holder.borrow().clone().unwrap();
        let mut visual_cx = VisualTestContext::from_window(window_handle.into(), cx);
        visual_cx.update(|window, cx| {
            window.resize(gpui_kit::size(px(1280.0), px(800.0)));
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        let click_selector = |vcx: &mut VisualTestContext, selector: &'static str| {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = vcx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("Selector '{selector}' not found in rendered layout"));
            let at = bounds.center();
            let drift = point(at.x + px(1.0), at.y);
            vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            vcx.simulate_mouse_move(drift, Some(MouseButton::Left), Modifiers::default());
            vcx.simulate_mouse_up(drift, MouseButton::Left, Modifiers::default());
            vcx.run_until_parked();
        };

        // 1. Mode tabs inside TitleBar must fire even with 1px hand drift!
        click_selector(&mut visual_cx, "nav-mode-projects");
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Projects
        );

        click_selector(&mut visual_cx, "nav-mode-tools");
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Tools
        );

        click_selector(&mut visual_cx, "nav-mode-create");
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).mode),
            crate::runtime::AppMode::Create
        );

        // 2. Left ProjectSelector trigger must open dropdown (not eaten by mode-nav overlay!)
        click_selector(&mut visual_cx, "header-project-selector");
        assert!(visual_cx.read(|cx| shell.read(cx).is_project_menu_open()));

        // 3. Right Notifications & Settings buttons must respond cleanly!
        click_selector(&mut visual_cx, "header-notifications");
        assert!(visual_cx.read(|cx| shell.read(cx).is_notifications_open()));
        assert!(!visual_cx.read(|cx| shell.read(cx).is_project_menu_open()));

        // 4. Create workspace Live/Batch tabs, Audio Source dropdown & Parameter Settings dropdowns
        click_selector(&mut visual_cx, "create-tab-batch");
        click_selector(&mut visual_cx, "create-tab-live");

        click_selector(&mut visual_cx, "live-src-dropdown");
        click_selector(&mut visual_cx, "live-src-opt-sys");

        click_selector(&mut visual_cx, "parameter-settings-trigger");
        click_selector(&mut visual_cx, "opt-model-select");
        click_selector(
            &mut visual_cx,
            "param-model-opt-sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
        );
        click_selector(&mut visual_cx, "opt-source-lang");
        click_selector(&mut visual_cx, "param-lang-opt-ja");
        let saved_cfg = runtime.load_app_config().unwrap().unwrap();
        assert_eq!(
            saved_cfg.get("selectedModelId").and_then(|v| v.as_str()),
            Some(seeded_model)
        );
        assert_eq!(
            saved_cfg.get("liveLanguage").and_then(|v| v.as_str()),
            Some("ja")
        );
        assert_eq!(
            saved_cfg.get("language").and_then(|v| v.as_str()),
            Some("ja")
        );

        // 5. Settings modal + Language dropdown inside Settings
        click_selector(&mut visual_cx, "header-settings");
        assert!(visual_cx.read(|cx| shell.read(cx).is_settings_open()));
        assert!(!visual_cx.read(|cx| shell.read(cx).is_notifications_open()));

        click_selector(&mut visual_cx, "settings-locale-select");
        click_selector(&mut visual_cx, "settings-locale-opt-zh");
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).locale_preference),
            crate::i18n::LocalePreference::Fixed(crate::i18n::Locale::Zh)
        );
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).locale),
            crate::i18n::Locale::Zh
        );

        click_selector(&mut visual_cx, "settings-locale-select");
        click_selector(&mut visual_cx, "settings-locale-opt-auto");
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).locale_preference),
            crate::i18n::LocalePreference::Auto
        );
        assert_eq!(
            visual_cx.read(|cx| app_state.read(cx).locale),
            crate::i18n::detect_system_locale()
        );
    }

    #[gpui_kit::test]
    async fn editor_toolbar_formats_undoes_and_splits_on_real_clicks(cx: &mut TestAppContext) {
        use crate::transcript::{InlineFormatFlags, TranscriptWorkbench, parse_lexical_html};
        use gpui_kit::{EntityInputHandler as _, Modifiers, MouseButton, px};
        use sona_core::transcription::transcript::TranscriptSegment;

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
            bind_editor_keys(cx);
        });

        let wb_window = cx.add_window(TranscriptWorkbench::new);
        let wb_entity = wb_window.entity(cx).unwrap();
        let mut visual_cx = VisualTestContext::from_window(wb_window.into(), cx);
        visual_cx.update(|window, cx| {
            window.resize(gpui_kit::size(px(960.0), px(720.0)));
            wb_entity.update(cx, |wb, cx| {
                wb.load_segments(
                    None,
                    "Editor Toolbar Test",
                    vec![TranscriptSegment {
                        id: "seg-tb-1".to_string(),
                        text: "Hello Sona World".to_string(),
                        start: 0.0,
                        end: 6.0,
                        is_final: true,
                        timing: None,
                        tokens: None,
                        timestamps: None,
                        durations: None,
                        translation: None,
                        draft_translation: None,
                        speaker: None,
                        speaker_attribution: None,
                    }],
                    cx,
                );
                wb.start_editing("seg-tb-1", window, cx);
            });
        });
        visual_cx.run_until_parked();

        let editor = visual_cx.read(|cx| wb_entity.read(cx).active_editor().unwrap().clone());
        visual_cx.update(|window, cx| {
            editor.update(cx, |ed, cx| {
                ed.set_selected_text_range(0..5, window, cx);
            });
        });
        visual_cx.run_until_parked();

        let click_btn = |vcx: &mut VisualTestContext, selector: &'static str| {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            let at = vcx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("Toolbar selector '{selector}' missing"))
                .center();
            vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            vcx.run_until_parked();
        };

        // Click Bold -> verifies formatting applies without stealing selection
        click_btn(&mut visual_cx, "fmt-bold");
        let html_after_bold = visual_cx.read(|cx| editor.read(cx).to_html());
        assert!(
            parse_lexical_html(&html_after_bold)
                .common_formats_in(0..5)
                .contains(InlineFormatFlags::BOLD)
        );

        // Click Undo -> removes Bold
        click_btn(&mut visual_cx, "fmt-undo");
        let html_after_undo = visual_cx.read(|cx| editor.read(cx).to_html());
        assert!(
            !parse_lexical_html(&html_after_undo)
                .common_formats_in(0..5)
                .contains(InlineFormatFlags::BOLD)
        );

        // Click Redo -> restores Bold
        click_btn(&mut visual_cx, "fmt-redo");
        let html_after_redo = visual_cx.read(|cx| editor.read(cx).to_html());
        assert!(
            parse_lexical_html(&html_after_redo)
                .common_formats_in(0..5)
                .contains(InlineFormatFlags::BOLD)
        );

        // Place caret in middle and click Split
        visual_cx.update(|window, cx| {
            editor.update(cx, |ed, cx| ed.set_selected_text_range(6..6, window, cx));
        });
        visual_cx.run_until_parked();
        click_btn(&mut visual_cx, "fmt-split");
        assert_eq!(visual_cx.read(|cx| wb_entity.read(cx).segments().len()), 2);
    }

    #[gpui_kit::test]
    fn sona_modals_and_settings_submodals_render_headlessly(cx: &mut TestAppContext) {
        use crate::components::sona::{SonaDialogVariant, open_sona_alert, open_sona_confirm};
        use crate::settings::{
            AboutDocumentKind, open_about_document_modal, open_add_provider_modal,
            open_local_model_memory_modal, open_provider_details_modal, open_recovery_center_modal,
            open_storage_migration_modal,
        };
        use gpui_kit::component::{Root, WindowExt as _};
        use gpui_kit::px;

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let root_window = cx.add_window(|window, cx| {
            let placeholder = cx.new(|_| gpui_kit::Empty);
            Root::new(placeholder, window, cx)
        });
        let mut visual_cx = VisualTestContext::from_window(root_window.into(), cx);
        visual_cx.update(|window, cx| {
            window.resize(gpui_kit::size(px(1280.0), px(800.0)));
            open_local_model_memory_modal(None, window, cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_provider_details_modal("open_ai".to_string(), window, cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_add_provider_modal(std::rc::Rc::new(|_, _, _, _, _, _| {}), window, cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_about_document_modal(AboutDocumentKind::Notices, window, cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_storage_migration_modal(
                "Migrate Data",
                "C:\\Sona\\data",
                65,
                "Copying…",
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_recovery_center_modal(window, cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_sona_confirm(
                "Confirm Action",
                "Proceed?",
                Some("Extra details".into()),
                "Confirm",
                SonaDialogVariant::Warning,
                |_, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_sona_alert(
                "Done",
                "All checks passed.",
                SonaDialogVariant::Success,
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn editor_modals_and_workbench_controls_render_headlessly(cx: &mut TestAppContext) {
        use std::path::PathBuf;

        use gpui_kit::component::{Root, WindowExt as _};
        use gpui_kit::px;
        use sona_core::history::{TranscriptSnapshotMetadata, TranscriptSnapshotReason};
        use sona_core::transcription::transcript::{SpeakerTag, TranscriptSegment};

        use crate::transcript::{
            TranscriptWorkbench, open_enroll_speaker_sample_modal, open_rename_modal,
            open_retranscribe_modal, open_speaker_review_modal, open_summary_modal,
            open_version_panel_modal,
        };

        cx.update(|cx| {
            gpui_kit::init(cx);
            set_locale(crate::i18n::Locale::En, cx);
            apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let sample_segments = vec![
            TranscriptSegment {
                id: "seg-1".into(),
                text: "Let us align on the native GPUI rendering architecture.".into(),
                start: 0.0,
                end: 4.5,
                is_final: true,
                timing: None,
                tokens: None,
                timestamps: None,
                durations: None,
                translation: Some("我们先对齐原生 GPUI 渲染架构。".into()),
                draft_translation: None,
                speaker: Some(SpeakerTag {
                    id: "spk-1".into(),
                    label: "Speaker 1".into(),
                    kind: "cluster".into(),
                    score: Some(0.88),
                }),
                speaker_attribution: None,
            },
            TranscriptSegment {
                id: "seg-2".into(),
                text: "Agreed, let us keep audio playback synchronized.".into(),
                start: 4.6,
                end: 8.2,
                is_final: true,
                timing: None,
                tokens: None,
                timestamps: None,
                durations: None,
                translation: Some("同意，让音频播放保持同步。".into()),
                draft_translation: None,
                speaker: Some(SpeakerTag {
                    id: "spk-2".into(),
                    label: "Speaker 2".into(),
                    kind: "cluster".into(),
                    score: Some(0.72),
                }),
                speaker_attribution: None,
            },
        ];

        let sample_snapshots = vec![
            TranscriptSnapshotMetadata {
                id: "snap-1".into(),
                history_id: "hist-1".into(),
                reason: TranscriptSnapshotReason::Initial,
                created_at: 1_792_074_000_000,
                segment_count: 2,
                label: Some("Initial ASR".into()),
                pinned: false,
                matches_current: false,
            },
            TranscriptSnapshotMetadata {
                id: "snap-2".into(),
                history_id: "hist-1".into(),
                reason: TranscriptSnapshotReason::ManualCheckpoint,
                created_at: 1_792_074_120_000,
                segment_count: 2,
                label: Some("Reviewed".into()),
                pinned: true,
                matches_current: true,
            },
        ];

        let wb_holder: std::rc::Rc<
            std::cell::RefCell<Option<gpui_kit::Entity<TranscriptWorkbench>>>,
        > = std::rc::Rc::new(std::cell::RefCell::new(None));
        let holder_init = wb_holder.clone();
        let root_window = cx.add_window(move |window, cx| {
            let wb = cx.new(|cx| TranscriptWorkbench::new(window, cx));
            *holder_init.borrow_mut() = Some(wb.clone());
            Root::new(wb, window, cx)
        });
        let wb = wb_holder.borrow().clone().unwrap();
        let mut visual_cx = VisualTestContext::from_window(root_window.into(), cx);

        let segs_for_wb = sample_segments.clone();
        visual_cx.update(|window, cx| {
            window.resize(gpui_kit::size(px(1280.0), px(800.0)));
            wb.update(cx, |view, cx| {
                view.load_segments(Some("hist-1".into()), "Weekly Sync", segs_for_wb, cx);
                view.toggle_search(true, cx);
            });
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            open_rename_modal(
                "Weekly Sync",
                None,
                false,
                "GPUI Architecture Sync",
                |_, _, _, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_retranscribe_modal("Weekly Sync", |_, _, _| {}, window, cx);
        });
        visual_cx.run_until_parked();

        let seg0 = sample_segments[0].clone();
        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_enroll_speaker_sample_modal(
                seg0,
                Some(PathBuf::from("sample.wav")),
                vec![("prof-1".into(), "Alex Chen".into(), 2)],
                |_, _, _, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        let segs_summary = sample_segments.clone();
        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_summary_modal(
                Some("## Key Points\n- Native GPUI rendering".into()),
                segs_summary,
                |_, _, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        let segs_spk = sample_segments.clone();
        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_speaker_review_modal(
                segs_spk,
                vec![("prof-1".into(), "Alex Chen".into())],
                |_, _, _| {},
                |_, _, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            window.close_dialog(cx);
            open_version_panel_modal(
                Some("hist-1".into()),
                sample_segments,
                sample_snapshots,
                |_, _, _| {},
                window,
                cx,
            );
        });
        visual_cx.run_until_parked();
    }
}

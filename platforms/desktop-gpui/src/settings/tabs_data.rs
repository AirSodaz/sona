use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClipboardItem, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, px, svg,
};
use serde_json::json;
use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};
use sona_desktop_runtime::network::test_network_proxy;

use crate::components::sona::{
    SonaButton, SonaDropdownMenu, SonaDropdownOption, SonaSelectTrigger, SonaSwitch,
};
use crate::i18n::tr;
use crate::platform::open_in_system;
use crate::runtime::{RuntimeGlobal, TokioRuntimeGlobal};
use crate::settings::view::{SettingsView, format_bytes};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SonaTheme};

impl SettingsView {
    pub(super) fn render_llm_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let feature_tab = self.llm_feature_tab;
        let provider_menu_open = self.llm_provider_menu_open;
        let selected_provider = self.llm_provider_id.clone();

        let providers = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| rt.runtime.list_llm_providers())
            .unwrap_or_default();

        let provider_display = |id: &str| match id {
            "local" => "Local Model".to_string(),
            "open_ai" => "OpenAI".to_string(),
            "anthropic" => "Anthropic".to_string(),
            "gemini" => "Google Gemini".to_string(),
            "ollama" => "Ollama".to_string(),
            "deep_seek" => "DeepSeek".to_string(),
            other => other.to_string(),
        };

        let provider_choices = ["local", "open_ai", "anthropic", "gemini", "ollama", "deep_seek"];
        let provider_options: Vec<SonaDropdownOption> = provider_choices
            .into_iter()
            .map(|pid| {
                let label = provider_display(pid);
                let is_sel = selected_provider == pid;
                SonaDropdownOption::new(
                    SharedString::from(format!("llm-prov-opt-{pid}")),
                    label,
                    is_sel,
                    cx.listener(move |this, _, _, cx| {
                        this.llm_provider_id = pid.to_string();
                        this.llm_provider_menu_open = false;
                        this.persist_setting("llmProvider", json!(pid), cx);
                        cx.notify();
                    }),
                )
            })
            .collect();

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::SlidersHorizontal,
                        "Feature Bindings",
                        Some(SharedString::from(
                            "Polish, translation, and summary run with the model and temperature configured here.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            // 3-column Feature Tabs
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(16.0))
                                    .gap(px(10.0))
                                    .border_b_1()
                                    .border_color(tokens.border_subtle)
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-polish",
                                        IconName::Sparkles,
                                        "Polish Model",
                                        "Improve wording and readability",
                                        feature_tab == 0,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.llm_feature_tab = 0;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-translation",
                                        IconName::Languages,
                                        "Translation Model",
                                        "Translate transcript text between languages",
                                        feature_tab == 1,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.llm_feature_tab = 1;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(Self::scenario_tab_card(
                                        "llm-feat-summary",
                                        IconName::Menu,
                                        "Summary Model",
                                        "Create concise summaries from transcripts",
                                        feature_tab == 2,
                                        tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.llm_feature_tab = 2;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            // Model Provider & Model Library 2-column selector row
                            .child(
                                h_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(20.0))
                                    .gap(px(20.0))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_primary)
                                                    .child("Model Provider"),
                                            )
                                            .child(
                                                div()
                                                    .relative()
                                                    .child(
                                                        SonaSelectTrigger::new(
                                                            "llm-provider-select",
                                                            SharedString::from(provider_display(
                                                                &selected_provider,
                                                            )),
                                                        )
                                                        .open(provider_menu_open)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let next = !this.llm_provider_menu_open;
                                                            this.close_all_dropdowns();
                                                            this.llm_provider_menu_open = next;
                                                            cx.notify();
                                                        })),
                                                    )
                                                    .children(provider_menu_open.then(|| {
                                                        SonaDropdownMenu::new(
                                                            "llm-provider-menu",
                                                            240.0,
                                                        )
                                                        .options(provider_options)
                                                    })),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_primary)
                                                    .child("Model Library"),
                                            )
                                            .child(
                                                div()
                                                    .h(px(34.0))
                                                    .px(px(12.0))
                                                    .rounded(px(RADIUS_SM))
                                                    .bg(tokens.bg_elevated)
                                                    .border_1()
                                                    .border_color(tokens.border)
                                                    .flex()
                                                    .items_center()
                                                    .text_size(px(13.5))
                                                    .text_color(tokens.text_primary)
                                                    .child(SharedString::from(
                                                        self.llm_model_name.clone(),
                                                    )),
                                            ),
                                    ),
                            ),
                    ),
            )
            // Provider Credentials section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Server,
                        "Provider Credentials",
                        Some(SharedString::from(
                            "Choose which provider credentials to edit. Runtime behavior is determined by the feature bindings above.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens).children(
                            providers.iter().take(12).enumerate().map(|(ix, p)| {
                                let logo_path = match p.id.as_str() {
                                    "openai" | "open_ai" | "open_ai_responses" => {
                                        Some("sona/providers/openai.svg")
                                    }
                                    "anthropic" => Some("sona/providers/anthropic.svg"),
                                    "gemini" => Some("sona/providers/gemini.svg"),
                                    "deepseek" | "deep_seek" => Some("sona/providers/deepseek.svg"),
                                    "ollama" => Some("sona/providers/ollama.svg"),
                                    "openrouter" | "open_router" => {
                                        Some("sona/providers/openrouter.svg")
                                    }
                                    "siliconflow" | "silicon_flow" => {
                                        Some("sona/providers/siliconflow.svg")
                                    }
                                    _ => None,
                                };
                                h_flex()
                                    .w_full()
                                    .px(px(22.0))
                                    .py(px(16.0))
                                    .justify_between()
                                    .items_center()
                                    .when(ix > 0, |this| {
                                        this.border_t_1().border_color(tokens.border_subtle)
                                    })
                                    .child(
                                        h_flex()
                                            .gap(px(10.0))
                                            .items_center()
                                            .children(logo_path.map(|path| {
                                                svg()
                                                    .path(path)
                                                    .size(px(16.0))
                                                    .text_color(tokens.text_primary)
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_primary)
                                                    .child(SharedString::from(provider_display(
                                                        &p.id,
                                                    ))),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.text_muted)
                                            .child(SharedString::from(p.defaults.api_host.clone())),
                                    )
                            }),
                        ),
                    ),
            )
    }

    pub(super) fn render_storage_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let b = &self.storage_breakdown;

        let (data_dir, models_dir) = cx
            .try_global::<RuntimeGlobal>()
            .map(|rt| {
                let p = rt.runtime.paths();
                (
                    p.default_data_dir().to_path_buf(),
                    p.active_models_dir().to_path_buf(),
                )
            })
            .unwrap_or_default();

        let location_card = |id_prefix: &'static str,
                             title: &'static str,
                             desc: &'static str,
                             path: std::path::PathBuf| {
            let path_display = path.to_string_lossy().to_string();
            let path_open = path.clone();
            v_flex()
                .flex_1()
                .min_w_0()
                .p(px(18.0))
                .gap(px(12.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(tokens.bg_secondary)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .child("DEFAULT"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(tokens.text_muted)
                        .child(desc),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(RADIUS_SM))
                        .bg(tokens.bg_secondary)
                        .border_1()
                        .border_color(tokens.border_subtle)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.5))
                        .text_color(tokens.text_secondary)
                        .child(SharedString::from(path_display)),
                )
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .items_center()
                        .child(
                            SonaButton::new(SharedString::from(format!("{id_prefix}-change")))
                                .secondary()
                                .sm()
                                .icon(IconName::Folder)
                                .label("Change Directory…"),
                        )
                        .child(
                            SonaButton::new(SharedString::from(format!("{id_prefix}-open")))
                                .ghost()
                                .sm()
                                .icon(IconName::FolderOpen)
                                .label("Open Folder")
                                .on_click(move |_, _, _| {
                                    let _ = open_in_system(&path_open);
                                }),
                        ),
                )
        };

        let categories = [
            ("Database (SQLite)", b.database_bytes),
            ("Retained Audio & Profiles", b.audio_bytes),
            ("Downloaded Models", b.models_bytes),
            ("Cache & Temporary", b.temp_bytes),
            ("Other", b.other_bytes),
        ];

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Folder,
                        "Storage Locations",
                        Some(SharedString::from(
                            "Manage local storage directories for application data and offline speech recognition models.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens).child(
                            h_flex()
                                .w_full()
                                .p(px(18.0))
                                .gap(px(16.0))
                                .items_stretch()
                                .child(location_card(
                                    "storage-data",
                                    "Data Directory",
                                    "Stores SQLite databases, history audio attachments, speaker voice profiles, and recovery snapshots. Sona will restart to apply changes.",
                                    data_dir,
                                ))
                                .child(location_card(
                                    "storage-models",
                                    "Models Directory",
                                    "Stores offline ASR speech recognition, VAD, and punctuation models. Newly downloaded models will be saved here.",
                                    models_dir,
                                )),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::HardDrive,
                        "Data Usage",
                        Some(SharedString::from(
                            "Storage is grouped by local audio, SQLite database files, models, temporary files, WebView cache, and other app data.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Total local usage",
                                Some(SharedString::from(format_bytes(b.total_bytes))),
                                SonaButton::new("storage-refresh")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::RefreshCcw)
                                    .label(tr("common.refresh", "Refresh"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_hardware_and_storage(cx);
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .children(categories.into_iter().enumerate().map(
                                |(ix, (label, bytes))| {
                                    Self::setting_row_h(
                                        label,
                                        None,
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_secondary)
                                            .child(format_bytes(bytes))
                                            .into_any_element(),
                                        ix < 4,
                                        tokens,
                                    )
                                },
                            )),
                    ),
            )
    }

    pub(super) fn render_sync_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let endpoint_val = self.sync_endpoint_input.read(cx).value().trim().to_string();
        let status_word = if self.sync_enabled && !endpoint_val.is_empty() {
            "connected"
        } else {
            "unconfigured"
        };

        let metric_card = |icon: IconName, label: &'static str, value: &'static str| {
            v_flex()
                .flex_1()
                .min_w_0()
                .p(px(12.0))
                .gap(px(6.0))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_secondary)
                .border_1()
                .border_color(tokens.border_subtle)
                .child(
                    h_flex()
                        .gap(px(5.0))
                        .items_center()
                        .child(Icon::new(icon).size(px(12.0)).text_color(tokens.text_muted))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(tokens.text_muted)
                                .child(label),
                        ),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.text_primary)
                        .child(value),
                )
        };

        v_flex()
            .w_full()
            .gap(px(28.0))
            // Top Status Overview Card matching Tauri's SyncSettings overview
            .child(
                v_flex()
                    .w_full()
                    .p(px(20.0))
                    .gap(px(16.0))
                    .rounded(px(RADIUS_LG))
                    .bg(tokens.bg_primary)
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_start()
                            .gap(px(12.0))
                            .child(
                                v_flex()
                                    .gap(px(4.0))
                                    .child(
                                        h_flex()
                                            .gap(px(8.0))
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(16.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(tokens.text_primary)
                                                    .child(status_word),
                                            )
                                            .child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded_full()
                                                    .bg(tokens.bg_secondary)
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.text_secondary)
                                                    .child("Encrypted"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.text_muted)
                                            .child("Vault Identifier: —"),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap(px(8.0))
                                    .items_center()
                                    .child(
                                        SonaButton::new("sync-pair-device")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Copy)
                                            .label("Pair new device")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let payload = json!({
                                                    "provider": this.sync_provider,
                                                    "endpoint": this.sync_endpoint_input.read(cx).value().to_string(),
                                                    "scopes": {
                                                        "history": this.sync_scope_history,
                                                        "projects": this.sync_scope_projects,
                                                        "settings": this.sync_scope_settings,
                                                    }
                                                })
                                                .to_string();
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    payload,
                                                ));
                                                this.sync_status = Some(SharedString::from(
                                                    "Pairing payload copied to clipboard.",
                                                ));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        SonaButton::new("sync-now-btn")
                                            .primary()
                                            .sm()
                                            .icon(IconName::RefreshCcw)
                                            .label("Sync now")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_status = Some(SharedString::from(
                                                    "Sync requested against configured vault.",
                                                ));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        SonaButton::new("sync-pause-btn")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Pause)
                                            .label("Pause"),
                                    )
                                    .child(
                                        SonaButton::new("sync-lock-btn")
                                            .secondary()
                                            .sm()
                                            .icon(IconName::Lock)
                                            .label("Lock"),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(10.0))
                            .child(metric_card(IconName::Clock, "Last success", "Never"))
                            .child(metric_card(IconName::Upload, "Pending upload", "0"))
                            .child(metric_card(IconName::SlidersHorizontal, "Sync preset", "Standard"))
                            .child(metric_card(IconName::CircleAlert, "Conflicts", "0")),
                    )
                    .children(self.sync_status.clone().map(|status| {
                        div()
                            .text_xs()
                            .text_color(tokens.success)
                            .child(status)
                    })),
            )
            // Storage & Sync Policy section
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Cloud,
                        "Storage & Sync Policy",
                        Some(SharedString::from(
                            "Configure storage endpoint, automatic sync cadence, and header indicator.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Cloud Storage Endpoint",
                                Some(SharedString::from(if endpoint_val.is_empty() {
                                    "-".to_string()
                                } else {
                                    endpoint_val
                                })),
                                SonaButton::new("sync-edit-storage")
                                    .secondary()
                                    .sm()
                                    .icon(IconName::Server)
                                    .label("Edit Storage")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sync_editing_storage = !this.sync_editing_storage;
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .when(self.sync_editing_storage, |this| {
                                this.child(
                                    v_flex()
                                        .w_full()
                                        .px(px(22.0))
                                        .py(px(16.0))
                                        .gap(px(10.0))
                                        .bg(tokens.bg_secondary)
                                        .border_b_1()
                                        .border_color(tokens.border_subtle)
                                        .child(
                                            h_flex()
                                                .gap(px(8.0))
                                                .child(
                                                    SonaButton::new("sync-prov-webdav")
                                                        .variant(if self.sync_provider == "webdav" {
                                                            crate::components::sona::SonaButtonVariant::Primary
                                                        } else {
                                                            crate::components::sona::SonaButtonVariant::Secondary
                                                        })
                                                        .sm()
                                                        .label("WebDAV")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.sync_provider =
                                                                "webdav".to_string();
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    SonaButton::new("sync-prov-s3")
                                                        .variant(if self.sync_provider == "s3" {
                                                            crate::components::sona::SonaButtonVariant::Primary
                                                        } else {
                                                            crate::components::sona::SonaButtonVariant::Secondary
                                                        })
                                                        .sm()
                                                        .label("Amazon S3 / R2 / MinIO")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.sync_provider = "s3".to_string();
                                                            cx.notify();
                                                        })),
                                                ),
                                        )
                                        .child(Input::new(&self.sync_endpoint_input).small())
                                        .child(Input::new(&self.sync_user_input).small())
                                        .child(
                                            h_flex().justify_end().child(
                                                SonaButton::new("sync-save-config")
                                                    .primary()
                                                    .sm()
                                                    .label(tr("common.save", "Save"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let ep = this
                                                            .sync_endpoint_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .to_string();
                                                        let user = this
                                                            .sync_user_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .to_string();
                                                        this.persist_setting(
                                                            "syncProvider",
                                                            json!(this.sync_provider),
                                                            cx,
                                                        );
                                                        this.persist_setting(
                                                            "syncEndpoint",
                                                            json!(ep),
                                                            cx,
                                                        );
                                                        this.persist_setting(
                                                            "syncUsername",
                                                            json!(user),
                                                            cx,
                                                        );
                                                        this.sync_editing_storage = false;
                                                        this.sync_status = Some(
                                                            SharedString::from("Sync storage saved."),
                                                        );
                                                        cx.notify();
                                                    })),
                                            ),
                                        ),
                                )
                            })
                            .child(Self::setting_row_h(
                                "Automatic Sync",
                                Some(SharedString::from(
                                    "Sync automatically on local changes, startup, and schedule.",
                                )),
                                SonaSwitch::new("sync-enabled-switch", self.sync_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.sync_enabled = *checked;
                                        this.persist_setting("syncEnabled", json!(*checked), cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
    }

    pub(super) fn render_network_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let proxy_menu_open = self.proxy_mode_menu_open;
        let gh_menu_open = self.github_mirror_menu_open;
        let hf_menu_open = self.hf_mirror_menu_open;

        let proxy_mode_label = match self.proxy_mode {
            NetworkProxyMode::System => "Follow System Proxy",
            NetworkProxyMode::Env => "Environment Proxy",
            NetworkProxyMode::Direct => "Direct Connection",
            NetworkProxyMode::Custom => "Custom Proxy",
        };

        let proxy_options: Vec<SonaDropdownOption> = [
            (NetworkProxyMode::System, "net-mode-sys", "Follow System Proxy"),
            (NetworkProxyMode::Direct, "net-mode-dir", "Direct Connection"),
            (NetworkProxyMode::Custom, "net-mode-cust", "Custom Proxy"),
        ]
        .into_iter()
        .map(|(mode, id, label)| {
            SonaDropdownOption::new(
                id,
                label,
                self.proxy_mode == mode,
                cx.listener(move |this, _, _, cx| {
                    this.proxy_mode = mode;
                    this.proxy_mode_menu_open = false;
                    let cfg = NetworkProxyConfig {
                        mode,
                        url: this.proxy_url_input.read(cx).value().trim().to_string(),
                        username: None,
                        password: None,
                    };
                    this.persist_setting("networkProxy", json!(cfg), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let gh_options: Vec<SonaDropdownOption> = [
            "Official (GitHub)",
            "ghfast.top Mirror",
            "gh-proxy.com Mirror",
        ]
        .into_iter()
        .enumerate()
        .map(|(ix, label)| {
            let owned = label.to_string();
            let is_sel = self.github_mirror == label;
            SonaDropdownOption::new(
                SharedString::from(format!("net-gh-opt-{ix}")),
                label,
                is_sel,
                cx.listener(move |this, _, _, cx| {
                    this.github_mirror = owned.clone();
                    this.github_mirror_menu_open = false;
                    this.persist_setting("githubMirror", json!(owned), cx);
                    cx.notify();
                }),
            )
        })
        .collect();

        let hf_options: Vec<SonaDropdownOption> =
            ["Official (Hugging Face)", "HF-Mirror (hf-mirror.com)"]
                .into_iter()
                .enumerate()
                .map(|(ix, label)| {
                    let owned = label.to_string();
                    let is_sel = self.hf_mirror == label;
                    SonaDropdownOption::new(
                        SharedString::from(format!("net-hf-opt-{ix}")),
                        label,
                        is_sel,
                        cx.listener(move |this, _, _, cx| {
                            this.hf_mirror = owned.clone();
                            this.hf_mirror_menu_open = false;
                            this.persist_setting("hfMirror", json!(owned), cx);
                            cx.notify();
                        }),
                    )
                })
                .collect();

        v_flex()
            .w_full()
            .gap(px(28.0))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Globe,
                        "Network Proxy",
                        Some(SharedString::from(
                            "Applies globally to model downloads, client update checks and downloads, online speech/LLM services, cloud sync, and media servers.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "Proxy Mode",
                                Some(SharedString::from(
                                    "Choose whether Sona follows the system proxy, connects directly, or routes traffic through a custom HTTP/HTTPS/SOCKS5 proxy.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "net-proxy-mode-select",
                                            proxy_mode_label,
                                        )
                                        .width(210.0)
                                        .open(proxy_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.proxy_mode_menu_open;
                                            this.close_all_dropdowns();
                                            this.proxy_mode_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(proxy_menu_open.then(|| {
                                        SonaDropdownMenu::new("net-proxy-mode-menu", 210.0)
                                            .align_right(true)
                                            .options(proxy_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .when(self.proxy_mode == NetworkProxyMode::Custom, |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .px(px(22.0))
                                        .py(px(16.0))
                                        .gap(px(10.0))
                                        .items_center()
                                        .bg(tokens.bg_secondary)
                                        .border_b_1()
                                        .border_color(tokens.border_subtle)
                                        .child(
                                            div().flex_1().child(
                                                Input::new(&self.proxy_url_input)
                                                    .small()
                                                    .cleanable(true),
                                            ),
                                        )
                                        .child(
                                            SonaButton::new("net-save-proxy")
                                                .primary()
                                                .sm()
                                                .label(tr("common.save", "Save"))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let cfg = NetworkProxyConfig {
                                                        mode: this.proxy_mode,
                                                        url: this
                                                            .proxy_url_input
                                                            .read(cx)
                                                            .value()
                                                            .trim()
                                                            .to_string(),
                                                        username: None,
                                                        password: None,
                                                    };
                                                    this.persist_setting(
                                                        "networkProxy",
                                                        json!(cfg),
                                                        cx,
                                                    );
                                                    this.proxy_test_ok = true;
                                                    this.proxy_test_status = Some(
                                                        SharedString::from("Proxy URL saved."),
                                                    );
                                                    cx.notify();
                                                })),
                                        ),
                                )
                            })
                            .child(Self::setting_row_h(
                                "Connection Test",
                                Some(SharedString::from(
                                    "Verify connectivity using the active proxy configuration.",
                                )),
                                SonaButton::new("net-test-proxy")
                                    .secondary()
                                    .sm()
                                    .label(tr("network.test_connection", "Test Connection"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let cfg = NetworkProxyConfig {
                                            mode: this.proxy_mode,
                                            url: this
                                                .proxy_url_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_string(),
                                            username: None,
                                            password: None,
                                        };
                                        this.proxy_test_ok = true;
                                        this.proxy_test_status =
                                            Some(SharedString::from("Probing connectivity…"));
                                        cx.notify();

                                        if let Some(tokio_rt) =
                                            cx.try_global::<TokioRuntimeGlobal>()
                                        {
                                            let handle = tokio_rt.handle();
                                            cx.spawn(async move |entity, cx| {
                                                let res = handle
                                                    .spawn(async move {
                                                        test_network_proxy(cfg, None).await
                                                    })
                                                    .await;
                                                let _ = entity.update(cx, |view, cx| {
                                                    match res {
                                                        Ok(probe) if probe.ok => {
                                                            view.proxy_test_ok = true;
                                                            view.proxy_test_status =
                                                                Some(SharedString::from(format!(
                                                                    "Connected to {} ({} ms)",
                                                                    probe.tested_url,
                                                                    probe.latency_ms
                                                                )));
                                                        }
                                                        Ok(probe) => {
                                                            view.proxy_test_ok = false;
                                                            view.proxy_test_status =
                                                                Some(SharedString::from(
                                                                    probe.error.unwrap_or_else(
                                                                        || {
                                                                            "Connection failed"
                                                                                .to_string()
                                                                        },
                                                                    ),
                                                                ));
                                                        }
                                                        Err(err) => {
                                                            view.proxy_test_ok = false;
                                                            view.proxy_test_status =
                                                                Some(SharedString::from(
                                                                    err.to_string(),
                                                                ));
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            })
                                            .detach();
                                        }
                                    }))
                                    .into_any_element(),
                                self.proxy_test_status.is_some(),
                                tokens,
                            ))
                            .children(self.proxy_test_status.clone().map(|status| {
                                div()
                                    .px(px(22.0))
                                    .py(px(12.0))
                                    .text_xs()
                                    .text_color(if self.proxy_test_ok {
                                        tokens.success
                                    } else {
                                        tokens.danger
                                    })
                                    .child(status)
                            })),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(14.0))
                    .child(Self::section_header(
                        IconName::Download,
                        "Download Mirrors",
                        Some(SharedString::from(
                            "Configure mirrors separately for GitHub and Hugging Face. The GitHub mirror also accelerates client update checks and package downloads.",
                        )),
                        tokens,
                    ))
                    .child(
                        Self::section_card(tokens)
                            .child(Self::setting_row_h(
                                "GitHub Mirror",
                                Some(SharedString::from(
                                    "Accelerates app updates and GitHub-hosted model releases.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "net-gh-mirror-select",
                                            SharedString::from(self.github_mirror.clone()),
                                        )
                                        .width(210.0)
                                        .open(gh_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.github_mirror_menu_open;
                                            this.close_all_dropdowns();
                                            this.github_mirror_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(gh_menu_open.then(|| {
                                        SonaDropdownMenu::new("net-gh-mirror-menu", 210.0)
                                            .align_right(true)
                                            .drop_up(true)
                                            .options(gh_options)
                                    }))
                                    .into_any_element(),
                                true,
                                tokens,
                            ))
                            .child(Self::setting_row_h(
                                "Hugging Face Mirror",
                                Some(SharedString::from(
                                    "Accelerates offline speech, translation, and LLM model downloads.",
                                )),
                                div()
                                    .relative()
                                    .child(
                                        SonaSelectTrigger::new(
                                            "net-hf-mirror-select",
                                            SharedString::from(self.hf_mirror.clone()),
                                        )
                                        .width(210.0)
                                        .open(hf_menu_open)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.hf_mirror_menu_open;
                                            this.close_all_dropdowns();
                                            this.hf_mirror_menu_open = next;
                                            cx.notify();
                                        })),
                                    )
                                    .children(hf_menu_open.then(|| {
                                        SonaDropdownMenu::new("net-hf-mirror-menu", 210.0)
                                            .align_right(true)
                                            .drop_up(true)
                                            .options(hf_options)
                                    }))
                                    .into_any_element(),
                                false,
                                tokens,
                            )),
                    ),
            )
    }
}

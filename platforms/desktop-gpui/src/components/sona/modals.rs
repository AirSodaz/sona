//! Sona modal, panel-modal, global dialog, accordion, segmented sub-tab, and
//! status-badge primitives matching Tauri's `Modal.tsx` (`shared-ui.css`),
//! `PanelModal.tsx` (`PanelModal.css`), `GlobalDialog.tsx`, and
//! `SettingsShared.css` pixel-for-pixel.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Render, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, transparent_black,
};

use crate::components::sona::{SonaButton, SonaButtonVariant};
use crate::i18n::tr;
use crate::theme::{
    FONT_SIZE_MD, FONT_SIZE_SM, FONT_SIZE_XS, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL,
    SonaTheme, SonaThemeTokens,
};

type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type PromptSubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Exact width presets from Tauri's `.shared-modal-sm/md/lg`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SonaModalSize {
    /// 400px (alerts, confirms)
    Sm,
    /// 480px (standard forms, prompts, rename)
    Md,
    /// 640px (add provider, VRAM memory manager, about documents)
    Lg,
    /// Custom width in px
    Custom(f32),
}

impl SonaModalSize {
    pub fn width(self) -> f32 {
        match self {
            Self::Sm => 400.0,
            Self::Md => 480.0,
            Self::Lg => 640.0,
            Self::Custom(w) => w,
        }
    }
}

/// Standard modal dialog shell matching Tauri's `Modal.tsx` + `.shared-modal-shell`.
#[derive(IntoElement)]
pub struct SonaModal {
    id: ElementId,
    size: SonaModalSize,
    max_height: f32,
    title: Option<AnyElement>,
    hide_close_button: bool,
    body: Vec<AnyElement>,
    footer: Option<AnyElement>,
    on_close: Option<CloseHandler>,
}

impl SonaModal {
    pub fn new(id: impl Into<ElementId>, size: SonaModalSize) -> Self {
        Self {
            id: id.into(),
            size,
            max_height: 680.0,
            title: None,
            hide_close_button: false,
            body: Vec::new(),
            footer: None,
            on_close: None,
        }
    }

    pub fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = max_height;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        let title = title.into();
        self.title = Some(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title)
                .into_any_element(),
        );
        self
    }

    pub fn title_element(mut self, el: impl IntoElement) -> Self {
        self.title = Some(el.into_any_element());
        self
    }

    pub fn hide_close_button(mut self, hide: bool) -> Self {
        self.hide_close_button = hide;
        self
    }

    pub fn body(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }

    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SonaModal {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let width = self.size.width();
        let on_close = self.on_close;
        let close_btn_id = SharedString::from(format!("{}-close-btn", self.id));
        let scroll_id = SharedString::from(format!("{}-body-scroll", self.id));

        v_flex()
            .id(self.id)
            .w(px(width))
            .max_h(px(self.max_height))
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(RADIUS_LG))
            .shadow(tokens.modal_shadow())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            // Header: padding 24px 24px 16px 24px
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(24.0))
                    .pt(px(24.0))
                    .pb(px(16.0))
                    .gap(px(12.0))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_primary)
                            .children(self.title),
                    )
                    .when(!self.hide_close_button, |this| {
                        this.child(
                            SonaButton::new(close_btn_id)
                                .ghost()
                                .sm()
                                .icon(IconName::Close)
                                .on_click(move |_, window, cx| {
                                    if let Some(cb) = &on_close {
                                        cb(window, cx);
                                    } else {
                                        window.close_dialog(cx);
                                    }
                                }),
                        )
                    }),
            )
            // Body: padding 0 24px 24px 24px, scrollable
            .child(
                v_flex()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(24.0))
                    .pb(px(24.0))
                    .gap(px(16.0))
                    .children(self.body),
            )
            // Footer: border-top, bg_subtle, rounded bottom, right-aligned
            .when_some(self.footer, |this, footer| {
                this.child(
                    h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(24.0))
                        .pt(px(16.0))
                        .pb(px(20.0))
                        .gap(px(8.0))
                        .justify_end()
                        .items_center()
                        .bg(tokens.bg_subtle)
                        .border_t_1()
                        .border_color(tokens.border)
                        .rounded_b(px(RADIUS_LG - 1.0))
                        .child(footer),
                )
            })
    }
}

/// Large full-panel modal size matching Tauri's `PanelModal.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SonaPanelModalSize {
    /// 1080 × 680
    #[default]
    Default,
    /// 1120 × 704 (matches Settings modal dimensions)
    Settings,
}

impl SonaPanelModalSize {
    pub fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Default => (1080.0, 680.0),
            Self::Settings => (1120.0, 704.0),
        }
    }
}

/// Large workspace-grade modal shell matching Tauri's `PanelModal.tsx` &
/// `PanelModal.css` (used by `ProviderDetailsModal`, `DiagnosticsModal`,
/// `RecoveryCenterModal`, and `DashboardModal`).
#[derive(IntoElement)]
pub struct SonaPanelModal {
    id: ElementId,
    size: SonaPanelModalSize,
    badge: Option<(IconName, SharedString)>,
    title: SharedString,
    description: Option<SharedString>,
    header_actions: Option<AnyElement>,
    meta: Option<(SharedString, SharedString)>,
    error_banner: Option<SharedString>,
    on_back: Option<CloseHandler>,
    on_close: Option<CloseHandler>,
    children: Vec<AnyElement>,
}

impl SonaPanelModal {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            size: SonaPanelModalSize::Settings,
            badge: None,
            title: title.into(),
            description: None,
            header_actions: None,
            meta: None,
            error_banner: None,
            on_back: None,
            on_close: None,
            children: Vec::new(),
        }
    }

    pub fn size(mut self, size: SonaPanelModalSize) -> Self {
        self.size = size;
        self
    }

    pub fn badge(mut self, icon: IconName, label: impl Into<SharedString>) -> Self {
        self.badge = Some((icon, label.into()));
        self
    }

    pub fn description(mut self, desc: impl Into<SharedString>) -> Self {
        self.description = Some(desc.into());
        self
    }

    pub fn header_actions(mut self, actions: impl IntoElement) -> Self {
        self.header_actions = Some(actions.into_any_element());
        self
    }

    pub fn meta(mut self, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.meta = Some((label.into(), value.into()));
        self
    }

    pub fn error_banner(mut self, err: impl Into<SharedString>) -> Self {
        self.error_banner = Some(err.into());
        self
    }

    pub fn on_back(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_back = Some(Rc::new(handler));
        self
    }

    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SonaPanelModal {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let (width, height) = self.size.dimensions();
        let on_back = self.on_back;
        let on_close = self.on_close;
        let back_id = SharedString::from(format!("{}-back-btn", self.id));
        let close_id = SharedString::from(format!("{}-close-btn", self.id));
        let scroll_id = SharedString::from(format!("{}-content-scroll", self.id));

        v_flex()
            .id(self.id)
            .w(px(width))
            .h(px(height))
            .bg(tokens.bg_primary)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(RADIUS_XL))
            .shadow(tokens.modal_shadow_panel())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            // Header matching `.panel-modal-header`
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .px(px(28.0))
                    .pt(px(18.0))
                    .pb(px(20.0))
                    .gap(px(16.0))
                    .rounded_t(px(RADIUS_XL - 1.0))
                    .bg(tokens.bg_subtle)
                    .border_b_1()
                    .border_color(tokens.border)
                    // Top row: Back + Badge | Header actions | Close
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .when_some(on_back, |this, handler| {
                                        this.child(
                                            SonaButton::new(back_id)
                                                .ghost()
                                                .sm()
                                                .icon(IconName::ArrowLeft)
                                                .on_click(move |_, window, cx| {
                                                    handler(window, cx);
                                                }),
                                        )
                                    })
                                    .when_some(self.badge, |this, (icon, label)| {
                                        this.child(
                                            h_flex()
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .gap(px(6.0))
                                                .items_center()
                                                .rounded_full()
                                                .bg(tokens.info_bg)
                                                .text_color(tokens.info)
                                                .child(Icon::new(icon).size(px(14.0)))
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .child(SharedString::from(
                                                            label.to_uppercase(),
                                                        )),
                                                ),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .children(self.header_actions)
                                    .child(
                                        SonaButton::new(close_id)
                                            .ghost()
                                            .md()
                                            .icon(IconName::Close)
                                            .on_click(move |_, window, cx| {
                                                if let Some(cb) = &on_close {
                                                    cb(window, cx);
                                                } else {
                                                    window.close_dialog(cx);
                                                }
                                            }),
                                    ),
                            ),
                    )
                    // Copy block: 24px H2 title + optional muted description
                    .child(
                        v_flex()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(24.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tokens.text_primary)
                                    .child(self.title),
                            )
                            .when_some(self.description, |this, desc| {
                                this.child(
                                    div()
                                        .max_w(px(760.0))
                                        .text_size(px(FONT_SIZE_MD))
                                        .text_color(tokens.text_muted)
                                        .child(desc),
                                )
                            }),
                    ),
            )
            // Optional meta row
            .when_some(self.meta, |this, (label, val)| {
                this.child(
                    h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(32.0))
                        .pt(px(14.0))
                        .gap(px(10.0))
                        .items_center()
                        .text_size(px(13.0))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text_secondary)
                                .child(label),
                        )
                        .child(div().text_color(tokens.text_muted).child(val)),
                )
            })
            // Optional error banner
            .when_some(self.error_banner, |this, err| {
                this.child(
                    h_flex()
                        .mx(px(32.0))
                        .mt(px(12.0))
                        .px(px(14.0))
                        .py(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .rounded(px(RADIUS_SM))
                        .bg(tokens.danger_bg)
                        .border_1()
                        .border_color(tokens.danger_border)
                        .text_size(px(FONT_SIZE_SM))
                        .text_color(tokens.danger)
                        .child(Icon::new(IconName::CircleAlert).size(px(15.0)))
                        .child(err),
                )
            })
            // Scrollable content area matching `.panel-modal-content`
            .child(
                v_flex()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(32.0))
                    .pt(px(24.0))
                    .pb(px(32.0))
                    .gap(px(24.0))
                    .children(self.children),
            )
    }
}

/// Opens any Sona modal view cleanly inside GPUI's `Root` dialog layer with
/// zero generic shadcn dialog borders/padding so Sona's exact modal chrome
/// owns the entire surface, while inheriting Escape & backdrop dismissal.
pub fn open_flush_dialog(
    width: f32,
    overlay_closable: bool,
    content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let builder = Rc::new(content);
    window.open_dialog(cx, move |dialog, window, cx| {
        let el = builder(window, cx);
        dialog
            .centered()
            .close_button(false)
            .overlay(true)
            .overlay_closable(overlay_closable)
            .keyboard(true)
            .p_0()
            .border_0()
            .bg(transparent_black())
            .shadow_none()
            .w(px(width))
            .max_w(px(width))
            .child(el)
    });
}

/// Visual tone for [`SonaGlobalDialog`] matching Tauri's `GlobalDialog.tsx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SonaDialogVariant {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl SonaDialogVariant {
    fn icon(self) -> IconName {
        match self {
            Self::Info => IconName::Info,
            Self::Success => IconName::CircleCheck,
            Self::Warning => IconName::TriangleAlert,
            Self::Error => IconName::CircleAlert,
        }
    }

    fn color(self, tokens: SonaThemeTokens) -> gpui_kit::Hsla {
        match self {
            Self::Info => tokens.info,
            Self::Success => tokens.success,
            Self::Warning => tokens.warning,
            Self::Error => tokens.danger,
        }
    }
}

/// Opens a Tauri-exact `GlobalDialog` alert (single OK button).
pub fn open_sona_alert(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    variant: SonaDialogVariant,
    window: &mut Window,
    cx: &mut App,
) {
    let title = title.into();
    let message = message.into();
    open_flush_dialog(
        SonaModalSize::Sm.width(),
        true,
        move |_window, cx| {
            let tokens = SonaTheme::global(cx).tokens;
            let title_el = h_flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    Icon::new(variant.icon())
                        .size(px(20.0))
                        .text_color(variant.color(tokens)),
                )
                .child(title.clone());
            SonaModal::new("sona-global-alert", SonaModalSize::Sm)
                .title_element(title_el)
                .body(
                    div()
                        .text_size(px(FONT_SIZE_MD))
                        .text_color(tokens.text_secondary)
                        .child(message.clone()),
                )
                .footer(
                    SonaButton::new("sona-alert-ok")
                        .variant(if variant == SonaDialogVariant::Error {
                            SonaButtonVariant::Danger
                        } else {
                            SonaButtonVariant::Primary
                        })
                        .label(tr("common.ok", "OK"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .into_any_element()
        },
        window,
        cx,
    );
}

/// Opens a Tauri-exact `GlobalDialog` confirm (Cancel + Confirm/Danger + optional details).
#[allow(clippy::too_many_arguments)]
pub fn open_sona_confirm(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    details: Option<SharedString>,
    confirm_label: impl Into<SharedString>,
    variant: SonaDialogVariant,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let title = title.into();
    let message = message.into();
    let confirm_label = confirm_label.into();
    let on_confirm = Rc::new(on_confirm);
    open_flush_dialog(
        SonaModalSize::Sm.width(),
        true,
        move |_window, cx| {
            let tokens = SonaTheme::global(cx).tokens;
            let on_confirm = on_confirm.clone();
            let title_el = h_flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    Icon::new(variant.icon())
                        .size(px(20.0))
                        .text_color(variant.color(tokens)),
                )
                .child(title.clone());
            SonaModal::new("sona-global-confirm", SonaModalSize::Sm)
                .title_element(title_el)
                .body(
                    v_flex()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(FONT_SIZE_MD))
                                .text_color(tokens.text_secondary)
                                .child(message.clone()),
                        )
                        .when_some(details.clone(), |this, det| {
                            this.child(
                                v_flex()
                                    .pt(px(10.0))
                                    .border_t_1()
                                    .border_color(tokens.border)
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tokens.text_secondary)
                                            .child(tr("common.details", "Details")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tokens.text_muted)
                                            .child(det),
                                    ),
                            )
                        }),
                )
                .footer(
                    h_flex()
                        .gap(px(8.0))
                        .child(
                            SonaButton::new("sona-confirm-cancel")
                                .secondary()
                                .label(tr("common.cancel", "Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            SonaButton::new("sona-confirm-ok")
                                .variant(
                                    if matches!(
                                        variant,
                                        SonaDialogVariant::Error | SonaDialogVariant::Warning
                                    ) {
                                        SonaButtonVariant::Danger
                                    } else {
                                        SonaButtonVariant::Primary
                                    },
                                )
                                .label(confirm_label.clone())
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    on_confirm(window, cx);
                                }),
                        ),
                )
                .into_any_element()
        },
        window,
        cx,
    );
}

struct PromptDialogView {
    title: SharedString,
    message: SharedString,
    confirm_label: SharedString,
    input: Entity<InputState>,
    on_submit: PromptSubmitHandler,
}

impl Render for PromptDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let input_entity = self.input.clone();
        let on_submit = self.on_submit.clone();

        SonaModal::new("sona-global-prompt", SonaModalSize::Md)
            .title(self.title.clone())
            .body(
                v_flex()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(FONT_SIZE_MD))
                            .text_color(tokens.text_secondary)
                            .child(self.message.clone()),
                    )
                    .child(
                        div()
                            .h(px(36.0))
                            .px(px(12.0))
                            .rounded(px(RADIUS_SM))
                            .bg(if focused {
                                tokens.field_focus_surface
                            } else {
                                tokens.bg_elevated
                            })
                            .border_1()
                            .border_color(if focused {
                                tokens.field_focus_border
                            } else {
                                tokens.border
                            })
                            .when(focused, |this| this.shadow(tokens.field_focus_shadow()))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&self.input).appearance(false)),
                            ),
                    ),
            )
            .footer(
                h_flex()
                    .gap(px(8.0))
                    .child(
                        SonaButton::new("sona-prompt-cancel")
                            .secondary()
                            .label(tr("common.cancel", "Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        SonaButton::new("sona-prompt-ok")
                            .primary()
                            .label(self.confirm_label.clone())
                            .on_click(move |_, window, cx| {
                                let val = input_entity.read(cx).value().to_string();
                                window.close_dialog(cx);
                                on_submit(val, window, cx);
                            }),
                    ),
            )
    }
}

/// Opens a Tauri-exact `GlobalDialog` prompt (text input + Cancel/Confirm).
#[allow(clippy::too_many_arguments)]
pub fn open_sona_prompt(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    default_value: impl Into<String>,
    confirm_label: impl Into<SharedString>,
    on_submit: impl Fn(String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let title = title.into();
    let message = message.into();
    let placeholder = placeholder.into();
    let default_value = default_value.into();
    let confirm_label = confirm_label.into();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(placeholder);
            if !default_value.is_empty() {
                st.set_value(default_value, window, cx);
            }
            st
        });
        PromptDialogView {
            title,
            message,
            confirm_label,
            input,
            on_submit: Rc::new(on_submit),
        }
    });
    open_flush_dialog(
        SonaModalSize::Md.width(),
        false,
        move |_, _| view.clone().into_any_element(),
        window,
        cx,
    );
}

/// Semantic status badge matching Tauri's `.status-badge` (`SettingsShared.css`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonaBadgeTone {
    Ready,
    Missing,
    Off,
    Pending,
    Warning,
    Info,
    Neutral,
}

pub fn sona_status_badge(
    label: impl Into<SharedString>,
    tone: SonaBadgeTone,
    icon: Option<IconName>,
    tokens: SonaThemeTokens,
) -> gpui_kit::Div {
    let (bg, fg, border) = match tone {
        SonaBadgeTone::Ready => (tokens.success_bg, tokens.success, transparent_black()),
        SonaBadgeTone::Missing => (tokens.danger_bg, tokens.danger, transparent_black()),
        SonaBadgeTone::Off => (tokens.bg_secondary, tokens.text_muted, transparent_black()),
        SonaBadgeTone::Pending => (tokens.info_bg, tokens.info, transparent_black()),
        SonaBadgeTone::Warning => (tokens.warning_bg, tokens.warning, transparent_black()),
        SonaBadgeTone::Info => (tokens.info_bg, tokens.info, transparent_black()),
        SonaBadgeTone::Neutral => (tokens.bg_secondary, tokens.text_secondary, tokens.border),
    };

    h_flex()
        .h(px(22.0))
        .px(px(9.0))
        .gap(px(4.0))
        .items_center()
        .rounded(px(RADIUS_MD))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .when_some(icon, |this, ic| {
            this.child(Icon::new(ic).size(px(11.0)).text_color(fg))
        })
        .child(label.into())
}

/// Reusable collapsible Settings Accordion matching Tauri's `SettingsAccordion`
/// (`.accordion-wrapper`, `.accordion-header-btn` `54px`, `.accordion-content-panel`).
#[derive(IntoElement)]
pub struct SonaAccordion {
    id: ElementId,
    open: bool,
    border_top: bool,
    rounded_bottom: bool,
    leading: Option<AnyElement>,
    title: SharedString,
    title_badge: Option<AnyElement>,
    status: Option<AnyElement>,
    actions: Option<AnyElement>,
    on_toggle: Option<ClickHandler>,
    body: Vec<AnyElement>,
}

impl SonaAccordion {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            border_top: false,
            rounded_bottom: false,
            leading: None,
            title: title.into(),
            title_badge: None,
            status: None,
            actions: None,
            on_toggle: None,
            body: Vec::new(),
        }
    }

    pub fn border_top(mut self, border_top: bool) -> Self {
        self.border_top = border_top;
        self
    }

    pub fn rounded_bottom(mut self, rounded: bool) -> Self {
        self.rounded_bottom = rounded;
        self
    }

    pub fn leading(mut self, el: impl IntoElement) -> Self {
        self.leading = Some(el.into_any_element());
        self
    }

    pub fn title_badge(mut self, el: impl IntoElement) -> Self {
        self.title_badge = Some(el.into_any_element());
        self
    }

    pub fn status(mut self, el: impl IntoElement) -> Self {
        self.status = Some(el.into_any_element());
        self
    }

    pub fn actions(mut self, el: impl IntoElement) -> Self {
        self.actions = Some(el.into_any_element());
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        self.body.extend(children);
        self
    }
}

impl RenderOnce for SonaAccordion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("sona-acc-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let ring = tokens.control_focus_ring();
        let on_toggle = self.on_toggle;
        let key_toggle = on_toggle.clone();

        v_flex()
            .w_full()
            .when(self.border_top, |this| {
                this.border_t_1().border_color(tokens.border)
            })
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .child(
                        h_flex()
                            .id(self.id)
                            .flex_1()
                            .min_w_0()
                            .h(px(54.0))
                            .px(px(24.0))
                            .justify_between()
                            .items_center()
                            .cursor_pointer()
                            .track_focus(&focus_handle)
                            .tab_stop(true)
                            .focus_visible(move |s| s.shadow(ring.clone()))
                            .hover(move |s| s.bg(tokens.bg_hover))
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .when_some(on_toggle, |this, handler| {
                                this.on_click(move |ev, window, cx| handler(ev, window, cx))
                            })
                            .when_some(key_toggle, |this, handler| {
                                this.on_key_down(move |ev: &KeyDownEvent, window, cx| {
                                    if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                                        handler(&ClickEvent::default(), window, cx);
                                        cx.stop_propagation();
                                    }
                                })
                            })
                            .child(
                                h_flex()
                                    .gap(px(10.0))
                                    .items_center()
                                    .child(
                                        Icon::new(if self.open {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .size(px(15.0))
                                        .text_color(tokens.text_muted),
                                    )
                                    .children(self.leading)
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .child(self.title),
                                    )
                                    .children(self.title_badge),
                            )
                            .child(h_flex().gap(px(8.0)).items_center().children(self.status)),
                    )
                    .when_some(self.actions, |this, actions| {
                        this.child(div().pr(px(18.0)).flex_shrink_0().child(actions))
                    }),
            )
            .when(self.open, |this| {
                this.child(
                    v_flex()
                        .w_full()
                        .p(px(24.0))
                        .gap(px(16.0))
                        .bg(tokens.bg_secondary)
                        .border_t_1()
                        .border_color(tokens.border)
                        .when(self.rounded_bottom, |this| {
                            this.rounded_b(px(RADIUS_LG - 1.0))
                        })
                        .children(self.body),
                )
            })
    }
}

/// Option inside [`SonaSegmentedTabs`].
pub struct SonaSegmentedTabItem {
    pub id: ElementId,
    pub label: SharedString,
    pub icon: Option<IconName>,
    pub active: bool,
    pub disabled: bool,
    pub on_select: ClickHandler,
}

impl SonaSegmentedTabItem {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        active: bool,
        on_select: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            active,
            disabled: false,
            on_select: Rc::new(on_select),
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Segmented pill switcher matching Tauri's `SegmentedSubTabs` &
/// `.settings-sensitivity-control`.
#[derive(IntoElement)]
pub struct SonaSegmentedTabs {
    compact: bool,
    disabled: bool,
    items: Vec<SonaSegmentedTabItem>,
}

impl SonaSegmentedTabs {
    pub fn new() -> Self {
        Self {
            compact: false,
            disabled: false,
            items: Vec::new(),
        }
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn item(mut self, item: SonaSegmentedTabItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = SonaSegmentedTabItem>) -> Self {
        self.items.extend(items);
        self
    }
}

impl Default for SonaSegmentedTabs {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for SonaSegmentedTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let pad = if self.compact { 2.0 } else { 3.0 };
        let outer_radius = if self.compact { 8.0 } else { 10.0 };
        let inner_radius = outer_radius - pad;
        let item_px = if self.compact { 12.0 } else { 14.0 };
        let item_h = if self.compact { 26.0 } else { 30.0 };
        let font_sz = if self.compact {
            FONT_SIZE_XS
        } else {
            FONT_SIZE_SM
        };
        let parent_disabled = self.disabled;

        h_flex()
            .p(px(pad))
            .gap(px(2.0))
            .items_center()
            .rounded(px(outer_radius))
            .bg(tokens.bg_secondary)
            .border_1()
            .border_color(tokens.border)
            .when(parent_disabled, |this| this.opacity(0.6))
            .children(self.items.into_iter().map(|item| {
                let is_disabled = parent_disabled || item.disabled;
                let focus_handle = window
                    .use_keyed_state(
                        SharedString::from(format!("sona-seg-focus-{}", item.id)),
                        cx,
                        |_, cx| cx.focus_handle(),
                    )
                    .read(cx)
                    .clone();
                let ring = tokens.control_focus_ring();
                let on_select = item.on_select;
                let key_select = on_select.clone();

                h_flex()
                    .id(item.id)
                    .h(px(item_h))
                    .px(px(item_px))
                    .gap(px(6.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(inner_radius))
                    .bg(if item.active {
                        tokens.bg_elevated
                    } else {
                        transparent_black()
                    })
                    .when(item.active, |this| this.shadow(tokens.shadow_xs()))
                    .text_size(px(font_sz))
                    .font_weight(if item.active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if item.active {
                        tokens.text_primary
                    } else {
                        tokens.text_secondary
                    })
                    .whitespace_nowrap()
                    .when(!is_disabled, |this| {
                        this.cursor_pointer()
                            .track_focus(&focus_handle)
                            .tab_stop(true)
                            .focus_visible(move |s| s.shadow(ring.clone()))
                            .when(!item.active, |s| {
                                s.hover(move |h| {
                                    h.bg(tokens.bg_hover).text_color(tokens.text_primary)
                                })
                            })
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(move |ev, window, cx| on_select(ev, window, cx))
                            .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                                if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                                    key_select(&ClickEvent::default(), window, cx);
                                    cx.stop_propagation();
                                }
                            })
                    })
                    .when_some(item.icon, |this, ic| {
                        this.child(Icon::new(ic).size(px(14.0)))
                    })
                    .child(item.label)
            }))
    }
}

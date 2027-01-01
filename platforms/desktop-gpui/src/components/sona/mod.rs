//! Sona-styled presentation primitives matching Tauri's exact CSS design
//! language (`tokens.json`, `controls.css`, `shared-ui.css`, `Settings.css`,
//! `context-menu.css`) while keeping `gpui-kit` for underlying interactions.

pub mod modals;
pub mod scroll;

use std::rc::Rc;

pub use modals::{
    SonaAccordion, SonaBadgeTone, SonaDialogVariant, SonaModal, SonaModalSize, SonaPanelModal,
    SonaPanelModalSize, SonaSegmentedTabItem, SonaSegmentedTabs, open_flush_dialog,
    open_sona_alert, open_sona_confirm, open_sona_prompt, sona_status_badge,
};
pub use scroll::{SonaScrollable, SonaScrollableElement, step_smooth_scroll};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, deferred, div, img, px,
};

use crate::i18n::tr;

use crate::theme::{
    FONT_SIZE_MD, FONT_SIZE_SM, FONT_SIZE_XS, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL,
    SHADOW_XL, SonaTheme, box_shadows, hsla_from_rgba,
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Visual tone for [`SonaButton`] matching Tauri's 3-tier × 2-tone system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SonaButtonVariant {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
    DangerSoft,
    DangerGhost,
}

/// Height & density tier for [`SonaButton`] (`xs: 24px | sm: 28px | md: 36px`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SonaButtonSize {
    Xs,
    Sm,
    #[default]
    Md,
}

/// Stateless button styled 1:1 with Tauri's `controls.css` `.btn` tokens.
#[derive(IntoElement)]
pub struct SonaButton {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<IconName>,
    trailing_icon: Option<IconName>,
    variant: SonaButtonVariant,
    size: SonaButtonSize,
    disabled: bool,
    full_width: bool,
    on_click: Option<ClickHandler>,
}

impl SonaButton {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            trailing_icon: None,
            variant: SonaButtonVariant::Secondary,
            size: SonaButtonSize::Md,
            disabled: false,
            full_width: false,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: IconName) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn variant(mut self, variant: SonaButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(SonaButtonVariant::Primary)
    }

    pub fn secondary(self) -> Self {
        self.variant(SonaButtonVariant::Secondary)
    }

    pub fn ghost(self) -> Self {
        self.variant(SonaButtonVariant::Ghost)
    }

    pub fn danger(self) -> Self {
        self.variant(SonaButtonVariant::Danger)
    }

    pub fn danger_soft(self) -> Self {
        self.variant(SonaButtonVariant::DangerSoft)
    }

    pub fn size(mut self, size: SonaButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn xs(self) -> Self {
        self.size(SonaButtonSize::Xs)
    }

    pub fn sm(self) -> Self {
        self.size(SonaButtonSize::Sm)
    }

    pub fn md(self) -> Self {
        self.size(SonaButtonSize::Md)
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn w_full(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SonaButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let p = tokens.palette;
        let is_danger = matches!(
            self.variant,
            SonaButtonVariant::Danger
                | SonaButtonVariant::DangerSoft
                | SonaButtonVariant::DangerGhost
        );
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("sona-btn-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focus_ring = if is_danger {
            tokens.danger_focus_ring()
        } else {
            tokens.control_focus_ring()
        };

        let (bg, hover_bg, border, hover_border, text, hover_text, use_rest_shadow) =
            match self.variant {
                SonaButtonVariant::Primary => (
                    hsla_from_rgba(p.button_primary_bg),
                    hsla_from_rgba(p.button_primary_bg_hover),
                    hsla_from_rgba(p.button_primary_border),
                    hsla_from_rgba(p.button_primary_border),
                    hsla_from_rgba(p.button_primary_text),
                    hsla_from_rgba(p.button_primary_text),
                    false,
                ),
                SonaButtonVariant::Secondary => (
                    hsla_from_rgba(p.button_secondary_bg),
                    hsla_from_rgba(p.button_secondary_bg_hover),
                    hsla_from_rgba(p.button_secondary_border),
                    hsla_from_rgba(p.button_secondary_border_hover),
                    hsla_from_rgba(p.button_secondary_text),
                    hsla_from_rgba(p.button_secondary_text),
                    true,
                ),
                SonaButtonVariant::Ghost => (
                    hsla_from_rgba(p.button_ghost_bg),
                    hsla_from_rgba(p.button_ghost_bg_hover),
                    gpui_kit::transparent_black(),
                    gpui_kit::transparent_black(),
                    hsla_from_rgba(p.button_ghost_text),
                    hsla_from_rgba(p.button_ghost_text_hover),
                    false,
                ),
                SonaButtonVariant::Danger => (
                    hsla_from_rgba(p.button_danger_bg),
                    hsla_from_rgba(p.button_danger_bg_hover),
                    hsla_from_rgba(p.button_danger_border),
                    hsla_from_rgba(p.button_danger_border),
                    hsla_from_rgba(p.button_danger_text),
                    hsla_from_rgba(p.button_danger_text),
                    false,
                ),
                SonaButtonVariant::DangerSoft => (
                    hsla_from_rgba(p.button_danger_soft_bg),
                    hsla_from_rgba(p.button_danger_soft_bg_hover),
                    hsla_from_rgba(p.button_danger_soft_border),
                    hsla_from_rgba(p.button_danger_soft_border_hover),
                    hsla_from_rgba(p.button_danger_soft_text),
                    hsla_from_rgba(p.button_danger_soft_text),
                    false,
                ),
                SonaButtonVariant::DangerGhost => (
                    gpui_kit::transparent_black(),
                    hsla_from_rgba(p.button_danger_ghost_bg_hover),
                    gpui_kit::transparent_black(),
                    gpui_kit::transparent_black(),
                    hsla_from_rgba(p.button_danger_ghost_text),
                    hsla_from_rgba(p.button_danger_ghost_text_hover),
                    false,
                ),
            };

        let (height, pad_x, font_size, radius, gap, icon_px) = match self.size {
            SonaButtonSize::Xs => (24.0, 8.0, FONT_SIZE_XS, 8.0, 4.0, 13.0),
            SonaButtonSize::Sm => (28.0, 10.0, FONT_SIZE_XS, RADIUS_SM, 6.0, 14.0),
            SonaButtonSize::Md => (36.0, 14.0, FONT_SIZE_MD, RADIUS_MD, 8.0, 16.0),
        };

        let is_icon_only = self.label.is_none() && self.icon.is_some();
        let rest_shadows = if use_rest_shadow {
            tokens.apple_control_shadow_rest()
        } else {
            Vec::new()
        };

        let key_click_handler = self.on_click.clone();
        h_flex()
            .id(self.id)
            .items_center()
            .justify_center()
            .h(px(height))
            .when(is_icon_only, |this| this.w(px(height)))
            .when(!is_icon_only, |this| this.px(px(pad_x)).gap(px(gap)))
            .when(self.full_width, |this| this.w_full())
            .rounded(px(radius))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(font_size))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text)
            .whitespace_nowrap()
            .when(!rest_shadows.is_empty(), |this| this.shadow(rest_shadows))
            .when(self.disabled, |this| this.opacity(0.45))
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .track_focus(&focus_handle)
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(focus_ring.clone()))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .hover(move |s| {
                        s.bg(hover_bg)
                            .border_color(hover_border)
                            .text_color(hover_text)
                    })
                    .when_some(key_click_handler, |this, handler| {
                        this.on_key_down(move |ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                                handler(&ClickEvent::default(), window, cx);
                                cx.stop_propagation();
                            }
                        })
                    })
            })
            .when_some(self.on_click.filter(|_| !self.disabled), |this, handler| {
                this.on_click(move |ev, window, cx| handler(ev, window, cx))
            })
            .when_some(self.icon, |this, icon| {
                this.child(Icon::new(icon).size(px(icon_px)))
            })
            .when_some(self.label, |this, label| this.child(label))
            .when_some(self.trailing_icon, |this, icon| {
                this.child(Icon::new(icon).size(px(icon_px)))
            })
    }
}

/// Flush, border-highlighted modal shell matching Tauri's `.shared-modal-shell`
/// (`panel = false`, 16px radius) and `.settings-modal` (`panel = true`, 20px
/// radius, 5-layer panel shadow, no outer dialog chrome).
#[derive(IntoElement)]
pub struct SonaModalShell {
    width: f32,
    height: Option<f32>,
    panel: bool,
    children: Vec<AnyElement>,
}

impl SonaModalShell {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            height: None,
            panel: false,
            children: Vec::new(),
        }
    }

    pub fn panel(mut self, is_panel: bool) -> Self {
        self.panel = is_panel;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SonaModalShell {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let bg = if self.panel {
            tokens.bg_primary
        } else {
            tokens.bg_elevated
        };
        let radius = if self.panel { RADIUS_XL } else { RADIUS_LG };
        let shadows = if self.panel {
            tokens.modal_shadow_panel()
        } else {
            tokens.modal_shadow()
        };

        div()
            .flex()
            .flex_col()
            .w(px(self.width))
            .when_some(self.height, |this, h| this.h(px(h)))
            .bg(bg)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(radius))
            .shadow(shadows)
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .children(self.children)
    }
}

/// Elevated Apple-style popover container matching Tauri's floating menus &
/// parameter popovers.
#[derive(IntoElement)]
pub struct SonaPopoverSurface {
    min_width: f32,
    padding: f32,
    children: Vec<AnyElement>,
}

impl SonaPopoverSurface {
    pub fn new(min_width: f32) -> Self {
        Self {
            min_width,
            padding: 8.0,
            children: Vec::new(),
        }
    }

    pub fn padding(mut self, px_val: f32) -> Self {
        self.padding = px_val;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SonaPopoverSurface {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .min_w(px(self.min_width))
            .p(px(self.padding))
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(RADIUS_MD))
            .shadow(box_shadows(SHADOW_XL))
            .children(self.children)
    }
}

/// Context menu surface & item primitives matching `context-menu.css`.
#[derive(IntoElement)]
pub struct SonaContextMenu {
    children: Vec<AnyElement>,
}

impl SonaContextMenu {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn item(mut self, item: SonaContextMenuItem) -> Self {
        self.children.push(item.into_any_element());
        self
    }
}

impl Default for SonaContextMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for SonaContextMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        v_flex()
            .min_w(px(192.0))
            .max_w(px(256.0))
            .p(px(6.0))
            .gap(px(2.0))
            .bg(tokens.bg_elevated)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(RADIUS_MD))
            .shadow(box_shadows(SHADOW_XL))
            .children(self.children)
    }
}

#[derive(IntoElement)]
pub struct SonaContextMenuItem {
    id: ElementId,
    label: SharedString,
    icon: Option<IconName>,
    shortcut: Option<SharedString>,
    danger: bool,
    with_divider: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl SonaContextMenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
            danger: false,
            with_divider: false,
            disabled: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn with_divider(mut self, divider: bool) -> Self {
        self.with_divider = divider;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SonaContextMenuItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let text_color = if self.disabled {
            tokens.text_muted
        } else if self.danger {
            tokens.danger
        } else {
            tokens.text_primary
        };
        let hover_bg = if self.danger {
            tokens.danger_bg
        } else {
            tokens.bg_secondary
        };

        v_flex()
            .w_full()
            .when(self.with_divider, |this| {
                this.mt(px(4.0))
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(tokens.border)
            })
            .child(
                h_flex()
                    .id(self.id)
                    .w_full()
                    .min_h(px(32.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .gap(px(10.0))
                    .items_center()
                    .rounded(px(8.0))
                    .text_size(px(FONT_SIZE_SM))
                    .text_color(text_color)
                    .when(self.disabled, |this| this.opacity(0.48))
                    .when(!self.disabled, |this| {
                        this.cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .hover(move |s| s.bg(hover_bg).text_color(text_color))
                    })
                    .when_some(self.on_click.filter(|_| !self.disabled), |this, handler| {
                        this.on_click(move |ev, window, cx| handler(ev, window, cx))
                    })
                    .child(
                        div()
                            .w(px(18.0))
                            .h(px(18.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .when_some(self.icon, |this, icon| {
                                this.child(Icon::new(icon).size(px(15.0)).text_color(text_color))
                            }),
                    )
                    .child(div().flex_1().min_w_0().child(self.label))
                    .when_some(self.shortcut, |this, sc| {
                        this.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(tokens.text_tertiary)
                                .child(sc),
                        )
                    }),
            )
    }
}

/// Compact Apple-style toggle switch matching Tauri's `Switch.tsx`.
#[derive(IntoElement)]
pub struct SonaSwitch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    on_toggle: Option<ToggleHandler>,
}

impl SonaSwitch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            on_toggle: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(move |checked, window, cx| {
            handler(&checked, window, cx);
        }));
        self
    }
}

impl RenderOnce for SonaSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let checked = self.checked;
        let track_bg = if checked {
            tokens.switch_checked
        } else {
            tokens.bg_tertiary
        };
        let thumb_bg: Hsla = gpui_kit::white();
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("sona-switch-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focus_ring = tokens.control_focus_ring();
        let key_toggle = self.on_toggle.clone();

        h_flex()
            .id(self.id)
            .w(px(38.0))
            .h(px(22.0))
            .p(px(2.0))
            .rounded_full()
            .items_center()
            .when(checked, |this| this.justify_end())
            .when(!checked, |this| this.justify_start())
            .bg(track_bg)
            .border_1()
            .border_color(if checked {
                gpui_kit::transparent_black()
            } else {
                tokens.border
            })
            .when(self.disabled, |this| this.opacity(0.45))
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .track_focus(&focus_handle)
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(focus_ring.clone()))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .when_some(key_toggle, |this, handler| {
                        this.on_key_down(move |ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                                handler(!checked, window, cx);
                                cx.stop_propagation();
                            }
                        })
                    })
            })
            .when_some(
                self.on_toggle.filter(|_| !self.disabled),
                |this, handler| this.on_click(move |_, window, cx| handler(!checked, window, cx)),
            )
            .child(
                div()
                    .size(px(16.0))
                    .rounded_full()
                    .bg(thumb_bg)
                    .shadow(tokens.shadow_xs()),
            )
    }
}

/// Apple-style dropdown trigger matching Tauri's `Dropdown.tsx` trigger button.
#[derive(IntoElement)]
pub struct SonaSelectTrigger {
    id: ElementId,
    debug_name: Option<String>,
    label: SharedString,
    logo_path: Option<&'static str>,
    is_online: bool,
    is_placeholder: bool,
    width: Option<f32>,
    open: bool,
    disabled: bool,
    locked_opacity: Option<f32>,
    on_click: Option<ClickHandler>,
}

impl SonaSelectTrigger {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let id = id.into();
        let debug_name = Some(id.to_string());
        Self {
            id,
            debug_name,
            label: label.into(),
            logo_path: None,
            is_online: false,
            is_placeholder: false,
            width: None,
            open: false,
            disabled: false,
            locked_opacity: None,
            on_click: None,
        }
    }

    /// Optional 18×18 brand logo matching Tauri's `Dropdown.tsx` selected value.
    pub fn logo(mut self, logo_path: Option<&'static str>) -> Self {
        self.logo_path = logo_path;
        self
    }

    /// Shows trailing cloud icon when an online provider model is selected.
    pub fn online(mut self, is_online: bool) -> Self {
        self.is_online = is_online;
        self
    }

    /// Renders label in muted placeholder color when nothing is selected yet.
    pub fn placeholder(mut self, is_placeholder: bool) -> Self {
        self.is_placeholder = is_placeholder;
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Overrides opacity when disabled/locked (e.g. `0.75` for locked language picker).
    pub fn disabled_opacity(mut self, opacity: f32) -> Self {
        self.locked_opacity = Some(opacity);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SonaSelectTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let debug_name = self.debug_name;
        let focus_handle = window
            .use_keyed_state(
                SharedString::from(format!("sona-select-focus-{}", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let field_focus_shadow = tokens.field_focus_shadow();
        let field_focus_shadow_vis = field_focus_shadow.clone();
        let key_click = self.on_click.clone();

        h_flex()
            .id(self.id)
            .when_some(debug_name, |this, name| {
                this.debug_selector(move || name.clone())
            })
            .h(px(36.0))
            .when_some(self.width, |this, w| this.w(px(w)))
            .px(px(14.0))
            .gap(px(8.0))
            .items_center()
            .justify_between()
            .rounded(px(RADIUS_SM))
            .bg(if self.open {
                tokens.field_focus_surface
            } else {
                tokens.bg_elevated
            })
            .border_1()
            .border_color(if self.open {
                tokens.field_focus_border
            } else {
                tokens.border
            })
            .shadow(if self.open {
                field_focus_shadow.clone()
            } else {
                tokens.shadow_xs()
            })
            .text_size(px(FONT_SIZE_MD))
            .text_color(tokens.text_primary)
            .when(self.disabled, |this| {
                this.opacity(self.locked_opacity.unwrap_or(0.6))
                    .cursor_default()
            })
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .track_focus(&focus_handle)
                    .tab_stop(true)
                    .focus(move |s| {
                        s.bg(tokens.field_focus_surface)
                            .border_color(tokens.field_focus_border)
                            .shadow(field_focus_shadow.clone())
                    })
                    .focus_visible(move |s| {
                        s.bg(tokens.field_focus_surface)
                            .border_color(tokens.field_focus_border)
                            .shadow(field_focus_shadow_vis.clone())
                    })
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .hover(move |s| s.border_color(tokens.border_hover))
                    .when_some(key_click, |this, handler| {
                        this.on_key_down(move |ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key == "enter" || ev.keystroke.key == "space" {
                                handler(&ClickEvent::default(), window, cx);
                                cx.stop_propagation();
                            }
                        })
                    })
                    .when_some(self.on_click, |this, handler| {
                        this.on_click(move |ev, window, cx| handler(ev, window, cx))
                    })
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.0))
                    .items_center()
                    .when_some(self.logo_path, |row, path| {
                        row.child(
                            div()
                                .size(px(18.0))
                                .rounded(px(4.0))
                                .overflow_hidden()
                                .flex_shrink_0()
                                .child(img(path).size(px(18.0))),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(if self.is_placeholder {
                                tokens.text_muted
                            } else {
                                tokens.text_primary
                            })
                            .child(self.label),
                    )
                    .when(self.is_online, |row| {
                        row.child(
                            Icon::new(IconName::Cloud)
                                .size(px(14.0))
                                .text_color(tokens.text_muted),
                        )
                    }),
            )
            .child(
                Icon::new(if self.open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size(px(16.0))
                .text_color(tokens.text_muted),
            )
    }
}

/// Single option row inside [`SonaDropdownMenu`].
pub struct SonaDropdownOption {
    pub id: ElementId,
    pub label: SharedString,
    pub icon: Option<IconName>,
    pub logo_path: Option<&'static str>,
    pub description: Option<SharedString>,
    pub badge: Option<(SharedString, SonaBadgeTone)>,
    pub is_online: bool,
    pub group: Option<SharedString>,
    pub selected: bool,
    pub divider_before: bool,
    pub on_select: ClickHandler,
}

impl SonaDropdownOption {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        selected: bool,
        on_select: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            logo_path: None,
            description: None,
            badge: None,
            is_online: false,
            group: None,
            selected,
            divider_before: false,
            on_select: Rc::new(on_select),
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Optional 16×16 model or provider brand logo rendered on the left.
    pub fn logo(mut self, logo_path: &'static str) -> Self {
        self.logo_path = Some(logo_path);
        self
    }

    /// Optional secondary hint text rendered below the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Optional trailing compact status/engine badge.
    pub fn badge(mut self, label: impl Into<SharedString>, tone: SonaBadgeTone) -> Self {
        self.badge = Some((label.into(), tone));
        self
    }

    /// Marks this option as a cloud/online model (renders trailing cloud icon).
    pub fn online(mut self, is_online: bool) -> Self {
        self.is_online = is_online;
        self
    }

    /// Optional section heading grouping consecutive options together.
    pub fn group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn divider_before(mut self, divider: bool) -> Self {
        self.divider_before = divider;
        self
    }
}

/// Floating Apple-style dropdown menu matching Tauri's `Dropdown.tsx` popup,
/// supporting automatic search (`options.len() > 10` or `.searchable(true)`),
/// grouping, rich model rows (brand logo, badge, description, online icon),
/// and smooth scrolling with Sona's thin pill scrollbar.
#[derive(IntoElement)]
pub struct SonaDropdownMenu {
    id: ElementId,
    width: f32,
    top_offset: f32,
    max_height: f32,
    drop_up: bool,
    align_right: bool,
    searchable: Option<bool>,
    options: Vec<SonaDropdownOption>,
}

impl SonaDropdownMenu {
    pub fn new(id: impl Into<ElementId>, width: f32) -> Self {
        Self {
            id: id.into(),
            width,
            top_offset: 40.0,
            max_height: 300.0,
            drop_up: false,
            align_right: false,
            searchable: None,
            options: Vec::new(),
        }
    }

    pub fn top_offset(mut self, offset: f32) -> Self {
        self.top_offset = offset;
        self
    }

    pub fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = max_height;
        self
    }

    pub fn drop_up(mut self, drop_up: bool) -> Self {
        self.drop_up = drop_up;
        self
    }

    pub fn align_right(mut self, align_right: bool) -> Self {
        self.align_right = align_right;
        self
    }

    /// Overrides the automatic `options.len() > 10` search bar rule.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = Some(searchable);
        self
    }

    pub fn option(mut self, option: SonaDropdownOption) -> Self {
        self.options.push(option);
        self
    }

    pub fn options(mut self, options: impl IntoIterator<Item = SonaDropdownOption>) -> Self {
        self.options.extend(options);
        self
    }
}

impl RenderOnce for SonaDropdownMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let show_search = self.searchable.unwrap_or(self.options.len() > 10);
        let menu_id = self.id.clone();

        let search_input = show_search.then(|| {
            let input =
                window.use_keyed_state((menu_id.clone(), "search-input"), cx, |window, cx| {
                    InputState::new(window, cx)
                        .placeholder(tr("common.search_placeholder", "Search..."))
                });
            let view = window.current_view();
            let observed = input.clone();
            let _ = window.use_keyed_state((menu_id.clone(), "search-sub"), cx, |_, cx| {
                cx.observe(&observed, move |_, _, cx| {
                    gpui_kit::App::notify(cx, view);
                })
            });
            input
        });

        let query = search_input
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();

        let filtered: Vec<SonaDropdownOption> = if show_search && !query.is_empty() {
            self.options
                .into_iter()
                .filter(|opt| {
                    opt.label.to_lowercase().contains(&query)
                        || opt
                            .description
                            .as_ref()
                            .is_some_and(|d| d.to_lowercase().contains(&query))
                        || opt
                            .group
                            .as_ref()
                            .is_some_and(|g| g.to_lowercase().contains(&query))
                })
                .collect()
        } else {
            self.options
        };

        let selected_bg = Hsla {
            a: 0.06,
            ..tokens.text_primary
        };
        let badge_bg = Hsla {
            a: 0.07,
            ..tokens.text_primary
        };

        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_group: Option<SharedString> = None;

        if filtered.is_empty() {
            let clear_input = search_input.clone();
            rows.push(
                v_flex()
                    .w_full()
                    .py(px(16.0))
                    .px(px(12.0))
                    .gap(px(8.0))
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(12.2))
                            .text_color(tokens.text_muted)
                            .child(tr("common.no_results", "No matching options")),
                    )
                    .when(!query.is_empty(), |col| {
                        col.when_some(clear_input, |col, input| {
                            col.child(
                                div()
                                    .id((menu_id.clone(), "clear-search"))
                                    .px(px(10.0))
                                    .py(px(3.0))
                                    .rounded(px(RADIUS_SM))
                                    .bg(tokens.bg_subtle)
                                    .border_1()
                                    .border_color(tokens.border)
                                    .text_size(px(11.25))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text_secondary)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(tokens.bg_hover)
                                            .border_color(tokens.border_hover)
                                            .text_color(tokens.text_primary)
                                    })
                                    .on_click(move |_, window, cx| {
                                        input.update(cx, |st, cx| {
                                            st.set_value("", window, cx);
                                        });
                                        window.refresh();
                                    })
                                    .child(tr("common.clear_search", "Clear Search")),
                            )
                        })
                    })
                    .into_any_element(),
            );
        } else {
            for opt in filtered {
                if let Some(group_label) = opt.group.clone()
                    && last_group.as_ref() != Some(&group_label)
                {
                    rows.push(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .pt(px(if last_group.is_some() { 10.0 } else { 8.0 }))
                            .pb(px(4.0))
                            .bg(tokens.bg_elevated)
                            .text_size(px(10.3))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text_muted)
                            .child(group_label.to_uppercase())
                            .into_any_element(),
                    );
                    last_group = Some(group_label);
                }

                let selected = opt.selected;
                let on_select = opt.on_select;
                let opt_debug = opt.id.to_string();

                rows.push(
                    v_flex()
                        .w_full()
                        .when(opt.divider_before, |this| {
                            this.mt(px(3.0))
                                .pt(px(3.0))
                                .border_t_1()
                                .border_color(tokens.border_subtle)
                        })
                        .child(
                            h_flex()
                                .id(opt.id)
                                .debug_selector(move || opt_debug.clone())
                                .w_full()
                                .px(px(10.0))
                                .py(px(7.0))
                                .gap(px(8.0))
                                .items_center()
                                .rounded(px(8.0))
                                .bg(if selected {
                                    selected_bg
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .hover(move |s| s.bg(tokens.bg_hover))
                                .on_click(move |ev, window, cx| on_select(ev, window, cx))
                                .when_some(opt.logo_path, |this, path| {
                                    this.child(
                                        div()
                                            .size(px(18.0))
                                            .rounded(px(4.0))
                                            .overflow_hidden()
                                            .flex_shrink_0()
                                            .child(img(path).size(px(18.0))),
                                    )
                                })
                                .when(opt.logo_path.is_none(), |this| {
                                    this.when_some(opt.icon, |this, icon| {
                                        this.child(
                                            Icon::new(icon)
                                                .size(px(14.0))
                                                .text_color(tokens.text_secondary),
                                        )
                                    })
                                })
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_size(px(12.6))
                                                .font_weight(if selected {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(tokens.text_primary)
                                                .child(opt.label),
                                        )
                                        .when_some(opt.description, |col, desc| {
                                            col.child(
                                                div()
                                                    .w_full()
                                                    .text_size(px(11.25))
                                                    .line_height(px(14.6))
                                                    .text_color(tokens.text_muted)
                                                    .child(desc),
                                            )
                                        }),
                                )
                                .when_some(opt.badge, |this, (badge_label, _tone)| {
                                    this.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded_full()
                                            .bg(badge_bg)
                                            .border_1()
                                            .border_color(tokens.border_hover)
                                            .text_size(px(10.3))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.text_primary)
                                            .flex_shrink_0()
                                            .child(badge_label),
                                    )
                                })
                                .when(opt.is_online, |this| {
                                    this.child(
                                        Icon::new(IconName::Cloud)
                                            .size(px(14.0))
                                            .text_color(tokens.text_muted),
                                    )
                                })
                                .children(selected.then(|| {
                                    Icon::new(IconName::Check)
                                        .size(px(14.0))
                                        .text_color(tokens.text_primary)
                                })),
                        )
                        .into_any_element(),
                );
            }
        }

        let scroll_id = (menu_id.clone(), "options-scroll");
        let resolved_width = if show_search {
            self.width.max(220.0)
        } else {
            self.width.max(140.0)
        };
        let mut menu_shadows = vec![gpui_kit::BoxShadow {
            color: Hsla {
                a: tokens.border.a * 0.5,
                ..tokens.border
            },
            offset: gpui_kit::point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        }];
        menu_shadows.extend(box_shadows(SHADOW_XL));

        let has_groups = last_group.is_some();

        deferred(
            v_flex()
                .id(self.id)
                .occlude()
                .absolute()
                .when(self.drop_up, |this| this.bottom(px(self.top_offset)))
                .when(!self.drop_up, |this| this.top(px(self.top_offset)))
                .when(self.align_right, |this| this.right_0())
                .when(!self.align_right, |this| this.left_0())
                .w(px(resolved_width))
                .max_h(px(self.max_height))
                .rounded(px(RADIUS_MD))
                .bg(tokens.bg_elevated)
                .border_1()
                .border_color(tokens.border)
                .shadow(menu_shadows)
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .when_some(search_input, |menu, input| {
                    menu.child(
                        div()
                            .w_full()
                            .p(px(6.0))
                            .bg(tokens.bg_elevated)
                            .border_b_1()
                            .border_color(tokens.border_subtle)
                            .flex_shrink_0()
                            .child(
                                Input::new(&input).small().cleanable(true).prefix(
                                    Icon::new(IconName::Search)
                                        .size(px(13.0))
                                        .text_color(tokens.text_muted),
                                ),
                            ),
                    )
                })
                .child(
                    v_flex()
                        .w_full()
                        .px(px(5.0))
                        .pb(px(5.0))
                        .pt(px(if has_groups { 0.0 } else { 5.0 }))
                        .max_h(px(if show_search {
                            (self.max_height - 46.0).max(120.0)
                        } else {
                            self.max_height
                        }))
                        .sona_overflow_y_scroll(scroll_id)
                        .gap(px(2.0))
                        .children(rows),
                ),
        )
        .with_priority(50)
    }
}

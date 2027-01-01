//! Sona smooth scrolling container with always-available thin pill scrollbars
//! matching Tauri's `base.css` scrollbar tokens (`6px` width, rounded full thumb,
//! `text_disabled` resting / `text_muted` hover, transparent track) while adding
//! frame-rate-independent eased scrolling for discrete mouse-wheel events.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{InteractiveElementExt as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, Overflow, ParentElement, Pixels,
    PointRefinement, RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div, point, px,
    transparent_black,
};

use crate::theme::{RADIUS_FULL, SonaTheme};

/// Exponential easing rate (per second) for discrete wheel scrolling.
/// Produces a crisp ~90-120ms glide with zero overshoot.
const SMOOTH_SCROLL_RATE: f32 = 28.0;
/// Snap threshold (in px) where the animation terminates cleanly.
const SMOOTH_SCROLL_EPSILON: f32 = 0.6;
/// Maximum frame delta (in seconds) to guard against stalls or background tabs.
const MAX_FRAME_DT: f32 = 0.05;
/// Tolerance (in px) for detecting external scroll offset changes (thumb drag,
/// trackpad, keyboard PageDown/Home/End, programmatic jumps).
const EXTERNAL_SYNC_EPSILON: f32 = 0.75;

/// Computes one frame of exponential smooth scrolling toward `target`.
/// Returns `(next_offset, still_animating)`.
pub fn step_smooth_scroll(current: f32, target: f32, dt_secs: f32) -> (f32, bool) {
    let diff = target - current;
    if diff.abs() <= SMOOTH_SCROLL_EPSILON {
        return (target, false);
    }
    let dt = dt_secs.clamp(0.0, MAX_FRAME_DT);
    let alpha = 1.0 - (-dt * SMOOTH_SCROLL_RATE).exp();
    let next = current + diff * alpha;
    if (target - next).abs() <= SMOOTH_SCROLL_EPSILON {
        (target, false)
    } else {
        (next, true)
    }
}

#[derive(Default)]
struct SmoothScrollState {
    target_y: f32,
    current_y: f32,
    last_written_y: f32,
    animating: bool,
    last_frame: Option<Instant>,
    initialized: bool,
    // Snapshot captured during DispatchPhase::Capture for the active wheel event.
    pending_discrete: bool,
    before_offset_y: f32,
}

impl SmoothScrollState {
    fn sync_from_handle(&mut self, actual_y: f32, max_y: f32) {
        let clamped_actual = actual_y.clamp(-max_y, 0.0);
        if !self.initialized {
            self.current_y = clamped_actual;
            self.target_y = clamped_actual;
            self.last_written_y = clamped_actual;
            self.animating = false;
            self.last_frame = None;
            self.initialized = true;
            return;
        }
        // If something outside our wheel animation moved the handle (scrollbar
        // thumb drag, trackpad pixel scroll, keyboard nav), adopt it immediately.
        if (actual_y - self.last_written_y).abs() > EXTERNAL_SYNC_EPSILON {
            self.current_y = clamped_actual;
            self.target_y = clamped_actual;
            self.last_written_y = clamped_actual;
            self.animating = false;
            self.last_frame = None;
        } else {
            self.target_y = self.target_y.clamp(-max_y, 0.0);
            self.current_y = self.current_y.clamp(-max_y, 0.0);
        }
    }

    fn apply_wheel_delta(&mut self, delta_y: f32, max_y: f32) {
        let remaining = self.target_y - self.current_y;
        let base = if self.animating && remaining.signum() == delta_y.signum() {
            self.target_y
        } else {
            self.current_y
        };
        let next_target = (base + delta_y).clamp(-max_y, 0.0);
        self.target_y = next_target;
        self.animating = (self.target_y - self.current_y).abs() > SMOOTH_SCROLL_EPSILON;
        if self.animating && self.last_frame.is_none() {
            self.last_frame = Some(Instant::now());
        }
    }
}

struct SmoothScrollElement {
    handle: ScrollHandle,
    state: Rc<RefCell<SmoothScrollState>>,
    child: AnyElement,
}

impl Element for SmoothScrollElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self.child.request_layout(window, cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui_kit::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let offset = self.handle.offset();
        let max_y = self.handle.max_offset().y.as_f32().max(0.0);
        let mut st = self.state.borrow_mut();
        st.sync_from_handle(offset.y.as_f32(), max_y);

        if st.animating {
            if cx.reduce_motion() {
                st.current_y = st.target_y;
                st.animating = false;
                st.last_frame = None;
            } else {
                let now = Instant::now();
                let dt = st
                    .last_frame
                    .replace(now)
                    .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32());
                let (next_y, still_going) = step_smooth_scroll(st.current_y, st.target_y, dt);
                st.current_y = next_y;
                st.animating = still_going;
                if !still_going {
                    st.last_frame = None;
                }
            }
            st.last_written_y = st.current_y;
            self.handle.set_offset(point(offset.x, px(st.current_y)));
            if st.animating {
                window.request_animation_frame();
            }
        }
        drop(st);

        self.child.prepaint(window, cx);
        None
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui_kit::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let handle = self.handle.clone();
        let state = self.state.clone();

        // Register BEFORE `self.child.paint`:
        // - In Capture phase, our listener runs BEFORE the child scroll div.
        // - In Bubble phase (reverse order), the child scroll div runs FIRST
        //   (applying exact hit-testing, nesting, axis-lock, and clamping),
        //   and our listener runs AFTER to smoothly animate any delta it took.
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            match phase {
                DispatchPhase::Capture => {
                    let is_discrete =
                        !cx.reduce_motion() && matches!(event.delta, ScrollDelta::Lines(_));
                    let mut st = state.borrow_mut();
                    st.pending_discrete = is_discrete;
                    st.before_offset_y = handle.offset().y.as_f32();
                }
                DispatchPhase::Bubble => {
                    let mut st = state.borrow_mut();
                    if !st.pending_discrete {
                        return;
                    }
                    st.pending_discrete = false;
                    let after_offset = handle.offset();
                    let after_y = after_offset.y.as_f32();
                    let delta_y = after_y - st.before_offset_y;
                    if delta_y.abs() <= 0.01 {
                        return;
                    }
                    let max_y = handle.max_offset().y.as_f32().max(0.0);
                    let before_y = st.before_offset_y;
                    st.sync_from_handle(before_y, max_y);
                    st.apply_wheel_delta(delta_y, max_y);
                    let hold_y = st.current_y;
                    st.last_written_y = hold_y;
                    drop(st);
                    handle.set_offset(point(after_offset.x, px(hold_y)));
                    // `request_animation_frame()` is only allowed during
                    // request_layout/prepaint/paint; schedule a redraw here and
                    // let `prepaint` drive the animation frames.
                    window.refresh();
                }
            }
        });

        self.child.paint(window, cx);
    }
}

/// Extension trait adding smooth wheel scrolling and Tauri-styled thin pill
/// scrollbars to any GPUI element.
pub trait SonaScrollableElement: InteractiveElement + Styled + ParentElement + Element {
    fn sona_overflow_y_scroll(self, id: impl Into<ElementId>) -> SonaScrollable<Self> {
        SonaScrollable::new(self, id.into())
    }
}

impl SonaScrollableElement for gpui_kit::Div {}
impl<E> SonaScrollableElement for gpui_kit::Stateful<E>
where
    E: ParentElement + Styled + Element,
    Self: InteractiveElement,
{
}

/// Scrollable vertical container that preserves the caller's layout styles on
/// the outer wrapper, drives smooth wheel scrolling on the inner viewport, and
/// renders a Tauri-styled thin rounded scrollbar whenever content overflows.
#[derive(IntoElement)]
pub struct SonaScrollable<E: InteractiveElement + Styled + ParentElement + Element> {
    id: ElementId,
    element: E,
    scrollbar_mode: ScrollbarMode,
}

impl<E> SonaScrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn new(element: E, id: ElementId) -> Self {
        Self {
            id,
            element,
            scrollbar_mode: ScrollbarMode::Always,
        }
    }

    pub fn scrollbar_mode(mut self, mode: ScrollbarMode) -> Self {
        self.scrollbar_mode = mode;
        self
    }
}

impl<E> Styled for SonaScrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E> ParentElement for SonaScrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements);
    }
}

impl<E> InteractiveElement for SonaScrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn interactivity(&mut self) -> &mut gpui_kit::Interactivity {
        self.element.interactivity()
    }

    fn track_focus(mut self, focus: &gpui_kit::FocusHandle) -> Self {
        self.element = self.element.track_focus(focus);
        self
    }
}

impl<E> RenderOnce for SonaScrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element + 'static,
{
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = SonaTheme::global(cx).tokens;
        let scroll_handle = window
            .use_keyed_state((self.id.clone(), "handle"), cx, |_, _| {
                ScrollHandle::default()
            })
            .read(cx)
            .clone();
        let smooth_state = window
            .use_keyed_state((self.id.clone(), "smooth"), cx, |_, _| {
                Rc::new(RefCell::new(SmoothScrollState::default()))
            })
            .read(cx)
            .clone();

        let style = self.element.style();
        let root_style = StyleRefinement {
            size: style.size.clone(),
            min_size: style.min_size.clone(),
            max_size: style.max_size.clone(),
            flex_grow: style.flex_grow,
            flex_shrink: style.flex_shrink,
            flex_basis: style.flex_basis,
            align_self: style.align_self,
            overflow: PointRefinement {
                x: None,
                y: Some(Overflow::Hidden),
            },
            ..Default::default()
        };

        let use_full_height = style.size.height.is_some()
            || style.flex_grow.is_some_and(|g| g > 0.0)
            || style.max_size.height.is_none();

        let mut content = self
            .element
            .id((self.id.clone(), "content"))
            .flex_none()
            .h_auto()
            .min_h_full();
        content.style().max_size.height = None;

        let scroll_area = div()
            .id((self.id.clone(), "area"))
            .w_full()
            .when(use_full_height, |d| d.h_full())
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .lock_scroll_axis()
            .track_scroll(&scroll_handle)
            .child(content)
            .into_any_element();

        let smooth_area = SmoothScrollElement {
            handle: scroll_handle.clone(),
            state: smooth_state,
            child: scroll_area,
        };

        let is_inspector_picking = window.is_inspector_picking(cx);
        let scrollbar_layer = (!is_inspector_picking).then(|| {
            div().absolute().inset_0().child(
                Scrollbar::vertical(&scroll_handle)
                    .id((self.id.clone(), "scrollbar"))
                    .mode(self.scrollbar_mode)
                    .viewport_from_layout()
                    .styles(|styles| {
                        styles
                            .track(|s| s.bg(transparent_black()).width(px(12.0)))
                            .track_hover(|s| s.bg(transparent_black()).width(px(12.0)))
                            .track_active(|s| s.bg(transparent_black()).width(px(12.0)))
                            .thumb(|s| {
                                s.bg(tokens.text_disabled)
                                    .width(px(6.0))
                                    .inset(px(3.0))
                                    .radius(px(RADIUS_FULL))
                            })
                            .thumb_hover(|s| {
                                s.bg(tokens.text_muted)
                                    .width(px(6.0))
                                    .inset(px(3.0))
                                    .radius(px(RADIUS_FULL))
                            })
                            .thumb_active(|s| {
                                s.bg(tokens.text_muted)
                                    .width(px(6.0))
                                    .inset(px(3.0))
                                    .radius(px(RADIUS_FULL))
                            })
                    }),
            )
        });

        div()
            .id(self.id)
            .w_full()
            .when(use_full_height, |d| d.h_full())
            .refine_style(&root_style)
            .relative()
            .flex()
            .flex_col()
            .child(smooth_area)
            .children(scrollbar_layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_scroll_converges_without_overshoot() {
        let mut current = 0.0;
        let target = -180.0;
        let mut frames = 0;
        while frames < 120 {
            let (next, going) = step_smooth_scroll(current, target, 1.0 / 60.0);
            assert!(next <= current, "should move monotonically toward target");
            assert!(next >= target, "should never overshoot target");
            current = next;
            frames += 1;
            if !going {
                break;
            }
        }
        assert_eq!(current, target);
        assert!(
            (3..=20).contains(&frames),
            "expected snappy convergence, got {frames} frames"
        );
    }

    #[test]
    fn smooth_scroll_state_accumulates_same_direction_and_reverses_cleanly() {
        let mut state = SmoothScrollState::default();
        state.sync_from_handle(0.0, 1000.0);

        state.apply_wheel_delta(-100.0, 1000.0);
        assert_eq!(state.target_y, -100.0);
        assert!(state.animating);

        // Mid-animation, second wheel notch in the same direction adds to target.
        state.current_y = -25.0;
        state.last_written_y = -25.0;
        state.apply_wheel_delta(-100.0, 1000.0);
        assert_eq!(state.target_y, -200.0);

        // Reversing direction starts cleanly from current visual position.
        state.apply_wheel_delta(60.0, 1000.0);
        assert_eq!(state.target_y, 0.0);

        // External scroll (thumb drag) cancels active animation.
        state.apply_wheel_delta(-300.0, 1000.0);
        assert!(state.animating);
        state.sync_from_handle(-500.0, 1000.0);
        assert!(!state.animating);
        assert_eq!(state.current_y, -500.0);
        assert_eq!(state.target_y, -500.0);
    }

    #[gpui_kit::test]
    async fn sona_scrollable_handles_wheel_pixels_nested_and_frames(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::component::v_flex;
        use gpui_kit::{
            Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render,
            ScrollDelta, ScrollEvent, VisualTestContext, WindowAppearance,
        };

        struct ScrollTestView;
        impl Render for ScrollTestView {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                v_flex()
                    .size_full()
                    .sona_overflow_y_scroll("test-outer-scroll")
                    .children(
                        (0..30)
                            .map(|i| div().h(px(40.0)).flex_shrink_0().child(format!("row {i}"))),
                    )
                    .child(
                        v_flex()
                            .h(px(120.0))
                            .max_h(px(120.0))
                            .flex_shrink_0()
                            .sona_overflow_y_scroll("test-inner-scroll")
                            .children((0..15).map(|i| {
                                div()
                                    .h(px(30.0))
                                    .flex_shrink_0()
                                    .child(format!("inner {i}"))
                            })),
                    )
            }
        }

        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::apply_sona_theme(
                crate::theme::ThemePreference::Light,
                WindowAppearance::Light,
                cx,
            );
        });

        let win = cx.add_window(|_, _| ScrollTestView);
        let mut visual_cx = VisualTestContext::from_window(win.into(), cx);
        visual_cx.update(|window, cx| {
            window.resize(gpui_kit::size(px(400.0), px(300.0)));
            let _ = window.draw(cx);
        });
        visual_cx.run_until_parked();

        // Discrete wheel down several times and pump frames.
        for _ in 0..5 {
            visual_cx.simulate_event(ScrollEvent {
                position: point(px(100.0), px(100.0)),
                delta: ScrollDelta::Lines(point(0.0, -3.0)),
                ..Default::default()
            });
            visual_cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        }
        // Wheel up.
        for _ in 0..3 {
            visual_cx.simulate_event(ScrollEvent {
                position: point(px(100.0), px(100.0)),
                delta: ScrollDelta::Lines(point(0.0, 2.0)),
                ..Default::default()
            });
            visual_cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        }
        // Trackpad precise pixels.
        visual_cx.simulate_event(ScrollEvent {
            position: point(px(100.0), px(100.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-45.0))),
            ..Default::default()
        });
        // Hover & drag scrollbar right edge.
        visual_cx.simulate_event(MouseMoveEvent {
            position: point(px(395.0), px(60.0)),
            ..Default::default()
        });
        visual_cx.simulate_event(MouseDownEvent {
            position: point(px(395.0), px(60.0)),
            button: MouseButton::Left,
            ..Default::default()
        });
        visual_cx.simulate_event(MouseMoveEvent {
            position: point(px(395.0), px(180.0)),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        });
        visual_cx.simulate_event(MouseUpEvent {
            position: point(px(395.0), px(180.0)),
            button: MouseButton::Left,
            ..Default::default()
        });
        for _ in 0..10 {
            visual_cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            visual_cx.run_until_parked();
        }
    }
}

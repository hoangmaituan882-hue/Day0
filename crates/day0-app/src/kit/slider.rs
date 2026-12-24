use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, Context, DispatchPhase, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels,
    Refineable as _, RenderOnce, StyleRefinement, Styled, Window, canvas, div, hsla, point, px,
    relative, rgb, white,
};

use crate::kit::layout::Theme;

/// Slider value wrapper matching Day0's event contract.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderValue {
    Single(f32),
}

impl SliderValue {
    #[inline]
    pub fn start(self) -> f32 {
        match self {
            Self::Single(v) => v,
        }
    }
}

impl From<f32> for SliderValue {
    #[inline]
    fn from(value: f32) -> Self {
        Self::Single(value)
    }
}

/// Events emitted by [`SliderState`] on user interaction.
#[derive(Clone, Debug, PartialEq)]
pub enum SliderEvent {
    Change(SliderValue),
}

/// Stateful model backing a [`Slider`].
pub struct SliderState {
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: Rc<Cell<bool>>,
}

impl Default for SliderState {
    fn default() -> Self {
        Self::new()
    }
}

impl EventEmitter<SliderEvent> for SliderState {}

impl SliderState {
    pub fn new() -> Self {
        Self {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 0.0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            dragging: Rc::new(Cell::new(false)),
        }
    }

    pub fn min(mut self, min: f32) -> Self {
        self.min = min;
        self.value = self.clamp_and_snap(self.value);
        self
    }

    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self.value = self.clamp_and_snap(self.value);
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step.max(0.0);
        self.value = self.clamp_and_snap(self.value);
        self
    }

    pub fn default_value(mut self, value: f32) -> Self {
        self.value = self.clamp_and_snap(value);
        self
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Programmatically updates the slider value without emitting [`SliderEvent::Change`].
    pub fn set_value(&mut self, value: f32, _window: &mut Window, cx: &mut Context<Self>) {
        let next = self.clamp_and_snap(value);
        if (self.value - next).abs() > f32::EPSILON {
            self.value = next;
            cx.notify();
        }
    }

    #[inline]
    fn clamp_and_snap(&self, value: f32) -> f32 {
        let lo = self.min.min(self.max);
        let hi = self.min.max(self.max);
        let clamped = value.clamp(lo, hi);
        if self.step > 0.0 && self.step.is_finite() {
            let steps = ((clamped - lo) / self.step).round();
            (lo + steps * self.step).clamp(lo, hi)
        } else {
            clamped
        }
    }

    #[inline]
    fn ratio(&self) -> f32 {
        let span = self.max - self.min;
        if span.abs() <= f32::EPSILON {
            0.0
        } else {
            ((self.value - self.min) / span).clamp(0.0, 1.0)
        }
    }

    fn update_from_x(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        let width: f32 = bounds.size.width.into();
        if width <= 1.0 {
            return;
        }
        let rel_x: f32 = (x - bounds.origin.x).into();
        let ratio = (rel_x / width).clamp(0.0, 1.0);
        let raw = self.min + ratio * (self.max - self.min);
        let next = self.clamp_and_snap(raw);
        if (self.value - next).abs() > f32::EPSILON {
            self.value = next;
            cx.emit(SliderEvent::Change(SliderValue::Single(next)));
            cx.notify();
        }
    }
}

/// Clean macOS-style horizontal slider with 3px track, `#F26B1D` active fill, and 12px thumb.
#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    style: StyleRefinement,
}

impl Slider {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Slider {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let state_ref = self.state.read(cx);
        let pct = state_ref.ratio();
        let bounds_cell = Rc::clone(&state_ref.bounds);
        let dragging_cell = Rc::clone(&state_ref.dragging);

        let track_bg = if dark {
            hsla(0.0, 0.0, 1.0, 0.16)
        } else {
            hsla(0.0, 0.0, 0.0, 0.13)
        };
        let active_bg: gpui::Hsla = rgb(0xF26B1D).into();
        let thumb_border = if dark {
            hsla(0.0, 0.0, 0.0, 0.28)
        } else {
            hsla(0.0, 0.0, 0.0, 0.16)
        };

        let state_down = self.state.clone();
        let dragging_down = Rc::clone(&dragging_cell);

        let state_paint = self.state.clone();
        let dragging_paint = Rc::clone(&dragging_cell);

        let mut root = div()
            .w_full()
            .h(px(20.0))
            .relative()
            .flex()
            .items_center()
            .cursor_pointer()
            .occlude()
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                dragging_down.set(true);
                state_down.update(cx, |s, cx| s.update_from_x(event.position.x, cx));
            })
            // 3px track with filled active segment
            .child(
                div()
                    .w_full()
                    .h(px(3.0))
                    .rounded_full()
                    .bg(track_bg)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(pct)).rounded_full().bg(active_bg)),
            )
            // Inset thumb rail keeps the 12px circular thumb fully inside [0, width]
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(6.0))
                    .right(px(6.0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .left(relative(pct))
                            .ml(px(-6.0))
                            .size(px(12.0))
                            .rounded_full()
                            .bg(white())
                            .border_1()
                            .border_color(thumb_border)
                            .shadow(vec![BoxShadow {
                                color: hsla(0.0, 0.0, 0.0, if dark { 0.36 } else { 0.18 }),
                                offset: point(px(0.0), px(1.0)),
                                blur_radius: px(2.5),
                                spread_radius: px(0.0),
                                inset: false,
                            }]),
                    ),
            )
            // Capture track bounds in prepaint and handle window-level drag move/release
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        bounds_cell.set(bounds);
                    },
                    move |_bounds, (), window, _cx| {
                        let state_move = state_paint.clone();
                        let dragging_move = Rc::clone(&dragging_paint);
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                            if phase != DispatchPhase::Capture || !dragging_move.get() {
                                return;
                            }
                            if event.pressed_button != Some(MouseButton::Left) {
                                dragging_move.set(false);
                                return;
                            }
                            state_move.update(cx, |s, cx| s.update_from_x(event.position.x, cx));
                            cx.stop_propagation();
                        });

                        let dragging_up = Rc::clone(&dragging_paint);
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, _cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && dragging_up.get()
                            {
                                dragging_up.set(false);
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(6.0))
                .right(px(6.0)),
            );

        root.style().refine(&self.style);
        root
    }
}

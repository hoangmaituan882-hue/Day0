use std::cell::{Cell, RefCell};
use std::panic::Location;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Corners, DispatchPhase, Div, Element, ElementId, FocusHandle,
    HitboxBehavior, InteractiveElement, Interactivity, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Overflow, ParentElement, PointRefinement, Refineable as _,
    RenderOnce, ScrollHandle, Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, canvas, div, fill, hsla, point, px, size,
};

use crate::kit::layout::Theme;

const SCROLLBAR_HIT_WIDTH: f32 = 12.0;
const SCROLLBAR_THUMB_WIDTH: f32 = 6.0;
const SCROLLBAR_RIGHT_INSET: f32 = 2.0;
const SCROLLBAR_VERTICAL_INSET: f32 = 4.0;
const SCROLLBAR_MIN_THUMB_HEIGHT: f32 = 28.0;

#[derive(Clone, Copy, Debug)]
struct ScrollbarDrag {
    start_mouse_y: f32,
    start_offset_y: f32,
    max_offset_y: f32,
    scrollable_track_h: f32,
}

#[derive(Default)]
struct ScrollbarDragState {
    drag: Rc<RefCell<Option<ScrollbarDrag>>>,
    hovered: Rc<Cell<bool>>,
}

/// Extension trait adding lightweight native overlay scrollbars to GPUI elements.
pub trait ScrollableElement: InteractiveElement + Styled + ParentElement + Element {
    /// Appends a 6px right-edge overlay vertical scrollbar bound to `scroll_handle`.
    #[track_caller]
    fn vertical_scrollbar(self, scroll_handle: &ScrollHandle) -> Self {
        let id = caller_id();
        self.child(ScrollbarOverlay {
            id,
            scroll_handle: scroll_handle.clone(),
        })
    }

    /// Wraps `self` in a vertically scrollable container with an internal keyed [`ScrollHandle`]
    /// and a sleek overlay vertical scrollbar.
    #[track_caller]
    fn overflow_y_scrollbar(self) -> Scrollable<Self> {
        Scrollable {
            id: caller_id(),
            element: self,
        }
    }
}

impl ScrollableElement for Div {}

impl<E> ScrollableElement for Stateful<E>
where
    E: ParentElement + Styled + Element,
    Self: InteractiveElement,
{
}

/// Vertically scrollable wrapper returned by [`ScrollableElement::overflow_y_scrollbar`].
///
/// Forwards [`Styled`], [`ParentElement`], and [`InteractiveElement`] so callers can chain
/// `.on_scroll(...)`, padding, and `.child(...)` directly after `.overflow_y_scrollbar()`.
#[derive(IntoElement)]
pub struct Scrollable<E: InteractiveElement + Styled + ParentElement + Element> {
    id: ElementId,
    element: E,
}

impl<E> Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl<E> Styled for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E> ParentElement for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements);
    }
}

impl<E> InteractiveElement for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element.interactivity()
    }

    fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.element = self.element.track_focus(focus);
        self
    }
}

impl<E> RenderOnce for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element + 'static,
{
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle_key =
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "__day0-scroll-handle".into());
        let scroll_handle = window
            .use_keyed_state(handle_key, cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();

        // Hoist outer sizing/flex constraints onto the wrapper and remove max-height from the
        // inner content so content taller than `max_h` actually overflows and scrolls.
        let wrapper_style = extract_wrapper_style(self.element.style());
        self.element.style().max_size.height = None;

        let content = self
            .element
            .id((self.id.clone(), "content"))
            .flex_none()
            .h_auto()
            .min_h_full();

        let scroll_area = div()
            .id((self.id.clone(), "area"))
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&scroll_handle)
            .child(content);

        let mut root = div().id(self.id.clone()).size_full();
        root.style().refine(&wrapper_style);
        root.relative()
            .flex()
            .flex_col()
            .child(scroll_area)
            .child(ScrollbarOverlay {
                id: ElementId::NamedChild(std::sync::Arc::new(self.id), "__day0-scrollbar".into()),
                scroll_handle,
            })
    }
}

#[inline]
fn extract_wrapper_style(style: &StyleRefinement) -> StyleRefinement {
    StyleRefinement {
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
    }
}

#[derive(IntoElement)]
struct ScrollbarOverlay {
    id: ElementId,
    scroll_handle: ScrollHandle,
}

impl RenderOnce for ScrollbarOverlay {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let drag_entity = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(self.id), "__day0-sb-drag".into()),
            cx,
            |_, _| ScrollbarDragState::default(),
        );
        let state_ref = drag_entity.read(cx);
        let drag_cell = Rc::clone(&state_ref.drag);
        let hovered_cell = Rc::clone(&state_ref.hovered);
        let scroll_handle = self.scroll_handle;

        let handle_prepaint = scroll_handle.clone();
        let drag_prepaint = Rc::clone(&drag_cell);

        canvas(
            move |bounds, window, _cx| {
                let max_y: f32 = handle_prepaint.max_offset().y.into();
                let is_dragging = drag_prepaint.borrow().is_some();
                if max_y <= 0.5 && !is_dragging {
                    return None;
                }
                Some(window.insert_hitbox(bounds, HitboxBehavior::Normal))
            },
            move |bounds, hitbox, window, _cx| {
                let max_offset = scroll_handle.max_offset();
                let max_y: f32 = max_offset.y.into();
                let viewport_h: f32 = bounds.size.height.into();
                let is_dragging = drag_cell.borrow().is_some();

                if (max_y <= 0.5 || viewport_h <= SCROLLBAR_VERTICAL_INSET * 2.0 + 1.0)
                    && !is_dragging
                {
                    hovered_cell.set(false);
                    return;
                }

                let track_h = (viewport_h - SCROLLBAR_VERTICAL_INSET * 2.0).max(1.0);
                let content_h = (viewport_h + max_y.max(0.0)).max(viewport_h);
                let thumb_h = ((viewport_h / content_h) * track_h)
                    .clamp(SCROLLBAR_MIN_THUMB_HEIGHT.min(track_h), track_h);
                let scrollable_track_h = (track_h - thumb_h).max(1.0);

                let current_offset = scroll_handle.offset();
                let offset_y: f32 = current_offset.y.into();
                let scroll_ratio = if max_y > 0.5 {
                    (-offset_y / max_y).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_top =
                    f32::from(bounds.origin.y) + SCROLLBAR_VERTICAL_INSET + scroll_ratio * scrollable_track_h;
                let thumb_left =
                    f32::from(bounds.right()) - SCROLLBAR_RIGHT_INSET - SCROLLBAR_THUMB_WIDTH;

                let is_hovered = hitbox
                    .as_ref()
                    .is_some_and(|hb| hb.is_hovered(window));
                hovered_cell.set(is_hovered);
                let active = is_dragging || is_hovered;

                let thumb_color = if dark {
                    hsla(0.0, 0.0, 1.0, if active { 0.44 } else { 0.22 })
                } else {
                    hsla(0.0, 0.0, 0.0, if active { 0.40 } else { 0.20 })
                };

                let thumb_bounds = Bounds::new(
                    point(px(thumb_left), px(thumb_top)),
                    size(px(SCROLLBAR_THUMB_WIDTH), px(thumb_h)),
                );

                window.paint_quad(
                    fill(thumb_bounds, thumb_color)
                        .corner_radii(Corners::all(px(SCROLLBAR_THUMB_WIDTH * 0.5))),
                );

                // Mouse down on scrollbar track: grab thumb or jump to clicked position.
                if let Some(hb) = hitbox.clone() {
                    let handle_down = scroll_handle.clone();
                    let drag_down = Rc::clone(&drag_cell);
                    let track_top = f32::from(bounds.origin.y) + SCROLLBAR_VERTICAL_INSET;
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || event.button != MouseButton::Left
                            || !hb.is_hovered(window)
                            || max_y <= 0.5
                        {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();

                        let click_y: f32 = event.position.y.into();
                        let cur = handle_down.offset();
                        let start_offset_y = if click_y >= thumb_top && click_y <= thumb_top + thumb_h
                        {
                            f32::from(cur.y)
                        } else {
                            let target_top = (click_y - thumb_h * 0.5 - track_top)
                                .clamp(0.0, scrollable_track_h);
                            let next_y = -((target_top / scrollable_track_h) * max_y);
                            handle_down.set_offset(point(cur.x, px(next_y)));
                            next_y
                        };

                        *drag_down.borrow_mut() = Some(ScrollbarDrag {
                            start_mouse_y: click_y,
                            start_offset_y,
                            max_offset_y: max_y,
                            scrollable_track_h,
                        });
                        window.refresh();
                    });
                }

                // Window-level mouse move for hover highlight and active thumb dragging.
                let handle_move = scroll_handle.clone();
                let drag_move = Rc::clone(&drag_cell);
                let hovered_move = Rc::clone(&hovered_cell);
                let hitbox_move = hitbox;
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let now_hovered = hitbox_move
                        .as_ref()
                        .is_some_and(|hb| hb.is_hovered(window));
                    let hover_changed = now_hovered != hovered_move.get();
                    if hover_changed {
                        hovered_move.set(now_hovered);
                    }

                    let Some(drag) = *drag_move.borrow() else {
                        if hover_changed {
                            window.refresh();
                        }
                        return;
                    };
                    if event.pressed_button != Some(MouseButton::Left) {
                        *drag_move.borrow_mut() = None;
                        window.refresh();
                        return;
                    }
                    let mouse_y: f32 = event.position.y.into();
                    let delta_y = mouse_y - drag.start_mouse_y;
                    let delta_scroll = (delta_y / drag.scrollable_track_h) * drag.max_offset_y;
                    let next_y = (drag.start_offset_y - delta_scroll).clamp(-drag.max_offset_y, 0.0);
                    let cur = handle_move.offset();
                    handle_move.set_offset(point(cur.x, px(next_y)));
                    window.refresh();
                });

                // Window-level mouse release ends thumb drag.
                let drag_up = Rc::clone(&drag_cell);
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && drag_up.borrow().is_some()
                    {
                        *drag_up.borrow_mut() = None;
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(SCROLLBAR_HIT_WIDTH))
    }
}

#[inline]
#[track_caller]
fn caller_id() -> ElementId {
    ElementId::CodeLocation(*Location::caller())
}

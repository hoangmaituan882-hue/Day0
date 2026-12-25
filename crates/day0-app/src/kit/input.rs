use std::ops::Range;
use std::time::Duration;

use gpui::{
    App, Bounds, ClickEvent, ClipboardItem, ContentMask, Context, CursorStyle, DispatchPhase,
    Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, Hsla, InspectorElementId, InteractiveElement, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    ParentElement, Pixels, Point, Refineable as _, Render, RenderOnce, ShapedLine, SharedString,
    StatefulInteractiveElement, Style, StyleRefinement, Styled, Subscription, Task, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, div, fill, hsla, point,
    prelude::FluentBuilder as _, px, relative, rgb, size, transparent_black,
};
use gpui_kit_assets::IconName;

use crate::kit::layout::{Icon, Sizable, Size, Theme};

const MASK_CHAR: char = '•';
const CARET_BLINK_INTERVAL: Duration = Duration::from_millis(530);
const CARET_WIDTH_PX: f32 = 1.5;

/// Events emitted by [`InputState`].
#[derive(Clone, Debug)]
pub enum InputEvent {
    /// Emitted when user input (typing, IME commit, delete, paste, cut, clear) modifies the value.
    Change,
    /// Emitted when Enter is pressed while focused.
    PressEnter { secondary: bool },
    /// Emitted when the input loses focus.
    Blur,
}

#[derive(Clone)]
struct InputRenderConfig {
    size: Size,
    appearance: bool,
    cleanable: bool,
    style: StyleRefinement,
}

impl Default for InputRenderConfig {
    fn default() -> Self {
        Self {
            size: Size::Medium,
            appearance: true,
            cleanable: false,
            style: StyleRefinement::default(),
        }
    }
}

/// Stateful controller for a single-line native GPUI text input with full CJK/IME support.
pub struct InputState {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    masked: bool,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_layout_masked: bool,
    last_text_bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    is_selecting: bool,
    cursor_visible: bool,
    blink_task: Option<Task<()>>,
    render_config: InputRenderConfig,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InputEvent> for InputState {}

impl Focusable for InputState {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl InputState {
    /// Creates a new single-line input state bound to the given window for focus/blur tracking.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();

        let focus_in_sub = cx.on_focus_in(&focus_handle, window, |this, window, cx| {
            this.restart_blink(window, cx);
            cx.notify();
        });

        let blur_sub = cx.on_blur(&focus_handle, window, |this, window, cx| {
            this.stop_blink();
            this.is_selecting = false;
            if this.marked_range.take().is_some() {
                window.notify_text_input_changed(&this.focus_handle);
                cx.emit(InputEvent::Change);
            }
            cx.emit(InputEvent::Blur);
            cx.notify();
        });

        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.focus_handle.is_focused(window) {
                this.restart_blink(window, cx);
            } else {
                this.stop_blink();
            }
            cx.notify();
        });

        Self {
            focus_handle,
            content: String::new(),
            placeholder: SharedString::default(),
            masked: false,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_layout_masked: false,
            last_text_bounds: None,
            scroll_x: px(0.0),
            is_selecting: false,
            cursor_visible: true,
            blink_task: None,
            render_config: InputRenderConfig::default(),
            _subscriptions: vec![focus_in_sub, blur_sub, activation_sub],
        }
    }

    /// Builder: sets placeholder text shown when the input is empty.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Builder: sets initial text content and positions the caret at the end.
    pub fn default_value(mut self, text: impl Into<SharedString>) -> Self {
        let clean = sanitize_single_line(&text.into());
        let len = clean.len();
        self.content = clean;
        self.selected_range = len..len;
        self.selection_reversed = false;
        self
    }

    /// Builder: enables or disables password bullet masking.
    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// Returns the current text value.
    pub fn value(&self) -> SharedString {
        SharedString::from(self.content.clone())
    }

    /// Programmatically replaces the text value, moves caret to end, and clears IME composition.
    /// Does not emit [`InputEvent::Change`].
    pub fn set_value(
        &mut self,
        value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clean = sanitize_single_line(&value.into());
        let len = clean.len();
        self.content = clean;
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.scroll_x = px(0.0);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    /// Updates placeholder text at runtime.
    pub fn set_placeholder(
        &mut self,
        text: impl Into<SharedString>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = text.into();
        cx.notify();
    }

    /// Updates password masking mode at runtime.
    pub fn set_masked(&mut self, masked: bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.masked != masked {
            self.masked = masked;
            self.last_layout = None;
            cx.notify();
        }
    }

    /// Returns the focus handle for this input.
    pub fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn stop_blink(&mut self) {
        self.blink_task = None;
        self.cursor_visible = true;
    }

    fn restart_blink(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink_task = None;
        if !self.focus_handle.is_focused(window) || !window.is_window_active() {
            return;
        }
        let task = cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK_INTERVAL).await;
                let keep_running = weak
                    .update_in(cx, |this, window, cx| {
                        if !this.focus_handle.is_focused(window) || !window.is_window_active() {
                            this.cursor_visible = true;
                            this.blink_task = None;
                            return false;
                        }
                        this.cursor_visible = !this.cursor_visible;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_running {
                    break;
                }
            }
        });
        self.blink_task = Some(task);
    }

    fn cursor_offset(&self) -> usize {
        let raw = if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        };
        clamp_char_boundary(&self.content, raw)
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = clamp_char_boundary(&self.content, offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.restart_blink(window, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = clamp_char_boundary(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.restart_blink(window, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_all(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.restart_blink(window, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn delete_backward(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        if self.selected_range.is_empty() {
            let cur = self.cursor_offset();
            let target = if word {
                prev_word_boundary(&self.content, cur)
            } else {
                prev_char_boundary(&self.content, cur)
            };
            if target == cur {
                return;
            }
            self.selected_range = target..cur;
            self.selection_reversed = false;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_forward(&mut self, word: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        if self.selected_range.is_empty() {
            let cur = self.cursor_offset();
            let target = if word {
                next_word_boundary(&self.content, cur)
            } else {
                next_char_boundary(&self.content, cur)
            };
            if target == cur {
                return;
            }
            self.selected_range = cur..target;
            self.selection_reversed = false;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn copy_selection(&self, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        let start = clamp_char_boundary(&self.content, self.selected_range.start);
        let end = clamp_char_boundary(&self.content, self.selected_range.end).max(start);
        if start < end {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[start..end].to_string(),
            ));
        }
    }

    fn cut_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.masked || self.selected_range.is_empty() {
            return;
        }
        self.copy_selection(cx);
        self.marked_range = None;
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let clean = sanitize_single_line(&text);
            self.marked_range = None;
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_text_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return self.content.len();
        };
        let rel_x = (position.x - bounds.left() + self.scroll_x).max(px(0.0));
        let disp_idx = line.closest_index_for_x(rel_x);
        display_to_content_offset(&self.content, disp_idx, self.last_layout_masked)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();

        if self.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(InputEvent::Change);
            cx.notify();
        }

        if event.click_count >= 2 {
            self.is_selecting = false;
            self.select_all(window, cx);
            return;
        }

        self.is_selecting = true;
        let idx = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(idx, window, cx);
        } else {
            self.move_to(idx, window, cx);
        }
    }

    fn on_clear_click(&mut self, _event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        if self.content.is_empty() && self.marked_range.is_none() {
            return;
        }
        self.content.clear();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.scroll_x = px(0.0);
        self.restart_blink(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Change);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) {
            return;
        }

        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        let secondary = mods.secondary(cx);
        let is_mac = cx.platform_info().is_mac();

        // Let Escape bubble to parent popovers/modals unless cancelling an active IME preedit.
        if key == "escape" {
            if let Some(range) = self.marked_range.take() {
                let start = clamp_char_boundary(&self.content, range.start);
                let end = clamp_char_boundary(&self.content, range.end).max(start);
                self.content.replace_range(start..end, "");
                self.selected_range = start..start;
                self.selection_reversed = false;
                self.last_layout = None;
                self.restart_blink(window, cx);
                window.notify_text_input_changed(&self.focus_handle);
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }

        if key == "enter" {
            cx.emit(InputEvent::PressEnter {
                secondary: mods.shift || secondary,
            });
            cx.stop_propagation();
            return;
        }

        if secondary && !mods.alt {
            match key {
                "a" => {
                    self.select_all(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    self.copy_selection(cx);
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    self.cut_selection(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_clipboard(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "backspace" => {
                    if is_mac {
                        // Cmd+Backspace deletes to line start on macOS.
                        self.marked_range = None;
                        let cur = self.cursor_offset();
                        if self.selected_range.is_empty() && cur > 0 {
                            self.selected_range = 0..cur;
                            self.selection_reversed = false;
                        }
                        if !self.selected_range.is_empty() {
                            self.replace_text_in_range(None, "", window, cx);
                        }
                    } else {
                        self.delete_backward(true, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "delete" => {
                    self.delete_forward(true, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    let target = if is_mac {
                        0
                    } else {
                        prev_word_boundary(&self.content, self.cursor_offset())
                    };
                    if mods.shift {
                        self.select_to(target, window, cx);
                    } else {
                        self.move_to(target, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    let target = if is_mac {
                        self.content.len()
                    } else {
                        next_word_boundary(&self.content, self.cursor_offset())
                    };
                    if mods.shift {
                        self.select_to(target, window, cx);
                    } else {
                        self.move_to(target, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        if mods.alt && !mods.control && !mods.platform {
            match key {
                "backspace" => {
                    self.delete_backward(true, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "delete" => {
                    self.delete_forward(true, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    let target = prev_word_boundary(&self.content, self.cursor_offset());
                    if mods.shift {
                        self.select_to(target, window, cx);
                    } else {
                        self.move_to(target, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    let target = next_word_boundary(&self.content, self.cursor_offset());
                    if mods.shift {
                        self.select_to(target, window, cx);
                    } else {
                        self.move_to(target, window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        if !secondary && !mods.control && !mods.platform && !mods.alt {
            match key {
                "backspace" => {
                    self.delete_backward(false, window, cx);
                    cx.stop_propagation();
                }
                "delete" => {
                    self.delete_forward(false, window, cx);
                    cx.stop_propagation();
                }
                "left" => {
                    if mods.shift {
                        let prev = prev_char_boundary(&self.content, self.cursor_offset());
                        self.select_to(prev, window, cx);
                    } else if !self.selected_range.is_empty() {
                        self.move_to(self.selected_range.start, window, cx);
                    } else {
                        let prev = prev_char_boundary(&self.content, self.cursor_offset());
                        self.move_to(prev, window, cx);
                    }
                    cx.stop_propagation();
                }
                "right" => {
                    if mods.shift {
                        let next = next_char_boundary(&self.content, self.cursor_offset());
                        self.select_to(next, window, cx);
                    } else if !self.selected_range.is_empty() {
                        self.move_to(self.selected_range.end, window, cx);
                    } else {
                        let next = next_char_boundary(&self.content, self.cursor_offset());
                        self.move_to(next, window, cx);
                    }
                    cx.stop_propagation();
                }
                "home" => {
                    if mods.shift {
                        self.select_to(0, window, cx);
                    } else {
                        self.move_to(0, window, cx);
                    }
                    cx.stop_propagation();
                }
                "end" => {
                    let end = self.content.len();
                    if mods.shift {
                        self.select_to(end, window, cx);
                    } else {
                        self.move_to(end, window, cx);
                    }
                    cx.stop_propagation();
                }
                _ => {
                    // Printable characters must NOT call `cx.stop_propagation()` here:
                    // GPUI's Windows (`TranslateMessage` / `WM_CHAR` / IME) and macOS
                    // (`interpretKeyEvents:`) rely on `propagate == true` to route text into
                    // `EntityInputHandler`.
                }
            }
        }
    }
}

impl EntityInputHandler for InputState {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = range_from_utf16(&self.content, &range_utf16);
        adjusted_range.replace(range_to_utf16(&self.content, &range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: range_to_utf16(&self.content, &self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| range_to_utf16(&self.content, range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(InputEvent::Change);
            cx.notify();
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            let clean = sanitize_single_line(&text);
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clean = sanitize_single_line(text);
        let range = range_utf16
            .as_ref()
            .map(|r| range_from_utf16(&self.content, r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = clamp_char_boundary(&self.content, range.start);
        let end = clamp_char_boundary(&self.content, range.end).max(start);

        self.content.replace_range(start..end, &clean);
        let new_cursor = start + clean.len();
        self.selected_range = new_cursor..new_cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.restart_blink(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Change);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clean = sanitize_single_line(new_text);
        let range = range_utf16
            .as_ref()
            .map(|r| range_from_utf16(&self.content, r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = clamp_char_boundary(&self.content, range.start);
        let end = clamp_char_boundary(&self.content, range.end).max(start);

        self.content.replace_range(start..end, &clean);
        self.last_layout = None;
        if !clean.is_empty() {
            self.marked_range = Some(start..start + clean.len());
        } else {
            self.marked_range = None;
        }

        let insertion_start_utf16 = offset_to_utf16(&self.content, start);
        let inserted_len_utf16 = clean.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|sel| {
                let s = insertion_start_utf16 + sel.start.min(inserted_len_utf16);
                let e = insertion_start_utf16 + sel.end.min(inserted_len_utf16);
                range_from_utf16(&self.content, &(s.min(e)..s.max(e)))
            })
            .unwrap_or_else(|| start + clean.len()..start + clean.len());
        self.selection_reversed = false;
        self.restart_blink(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.content.is_empty() {
            return Some(Bounds::new(
                element_bounds.origin,
                size(px(1.0), element_bounds.size.height),
            ));
        }
        let range = range_from_utf16(&self.content, &range_utf16);
        let disp_start = content_to_display_offset(&self.content, range.start, self.masked);
        let disp_end = content_to_display_offset(&self.content, range.end, self.masked);

        let (x_start, x_end) = match self.last_layout.as_ref() {
            Some(line) => {
                let len = line.len();
                let sx = line.x_for_index(disp_start.min(len));
                let ex = line.x_for_index(disp_end.min(len));
                (sx, ex)
            }
            None => (px(0.0), px(0.0)),
        };

        let left = (element_bounds.left() + x_start - self.scroll_x)
            .clamp(element_bounds.left(), element_bounds.right());
        let right = (element_bounds.left() + x_end - self.scroll_x)
            .clamp(left, element_bounds.right())
            .max(left + px(1.0));
        Some(Bounds::from_corners(
            point(left, element_bounds.top()),
            point(right, element_bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.last_text_bounds?;
        if self.content.is_empty() {
            return Some(0);
        }
        let line = self.last_layout.as_ref()?;
        let rel_x = (point.x - bounds.left() + self.scroll_x).max(px(0.0));
        let disp_idx = line.closest_index_for_x(rel_x);
        let utf8_idx = display_to_content_offset(&self.content, disp_idx, self.last_layout_masked);
        Some(offset_to_utf16(&self.content, utf8_idx))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = range_from_utf16(&self.content, &range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }
}

#[derive(Clone, Copy)]
struct InputColors {
    text: Hsla,
    placeholder: Hsla,
    selection: Hsla,
    caret: Hsla,
    bg: Hsla,
    border: Hsla,
    focus_border: Hsla,
    clear_icon: Hsla,
    clear_hover_bg: Hsla,
}

fn input_colors(dark: bool) -> InputColors {
    if dark {
        InputColors {
            text: rgb(0xf2f2f7).into(),
            placeholder: hsla(0.0, 0.0, 1.0, 0.36),
            selection: hsla(0.59, 0.90, 0.58, 0.34),
            caret: rgb(0xf26d52).into(),
            bg: hsla(0.0, 0.0, 1.0, 0.06),
            border: hsla(0.0, 0.0, 1.0, 0.13),
            focus_border: hsla(0.03, 0.84, 0.62, 0.85),
            clear_icon: hsla(0.0, 0.0, 1.0, 0.45),
            clear_hover_bg: hsla(0.0, 0.0, 1.0, 0.10),
        }
    } else {
        InputColors {
            text: rgb(0x1d1d1f).into(),
            placeholder: hsla(0.0, 0.0, 0.0, 0.36),
            selection: hsla(0.59, 0.90, 0.52, 0.24),
            caret: rgb(0xe85d3f).into(),
            bg: rgb(0xffffff).into(),
            border: hsla(0.0, 0.0, 0.0, 0.14),
            focus_border: hsla(0.03, 0.80, 0.57, 0.80),
            clear_icon: hsla(0.0, 0.0, 0.0, 0.40),
            clear_hover_bg: hsla(0.0, 0.0, 0.0, 0.07),
        }
    }
}

fn size_metrics(size: Size) -> (Pixels, Pixels, Pixels, Pixels) {
    // (height, font_size, horizontal_padding, clear_icon_size)
    match size {
        Size::XSmall => (px(26.0), px(12.0), px(8.0), px(11.0)),
        Size::Small => (px(28.0), px(13.0), px(9.0), px(12.0)),
        Size::Medium => (px(32.0), px(13.5), px(10.0), px(13.0)),
        Size::Large => (px(36.0), px(15.5), px(12.0), px(14.0)),
    }
}

impl Render for InputState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let colors = input_colors(dark);
        let config = self.render_config.clone();
        let (height, font_size, pad_x, clear_icon_size) = size_metrics(config.size);
        let focused = self.focus_handle.is_focused(window);
        let show_clear = config.cleanable && !self.content.is_empty();
        let entity_id = cx.entity_id();

        let mut root = div()
            .id(("day0-input", entity_id))
            .key_context("Input")
            .track_focus(&self.focus_handle)
            .w_full()
            .h(height)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .text_size(font_size)
            .line_height(relative(1.25))
            .text_color(colors.text)
            .cursor(CursorStyle::IBeam)
            .when(config.appearance, |el| {
                el.px(pad_x)
                    .rounded(px(7.0))
                    .bg(colors.bg)
                    .border_1()
                    .border_color(if focused {
                        colors.focus_border
                    } else {
                        colors.border
                    })
            })
            .when(!config.appearance, |el| el.bg(transparent_black()).px_0().py_0())
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down));

        root.style().refine(&config.style);

        root.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .overflow_hidden()
                .child(TextElement {
                    input: cx.entity(),
                    placeholder_color: colors.placeholder,
                    selection_color: colors.selection,
                    caret_color: colors.caret,
                }),
        )
        .when(show_clear, |el| {
            let clear_btn_size = clear_icon_size + px(6.0);
            el.child(
                div()
                    .id(("day0-input-clear", entity_id))
                    .w(clear_btn_size)
                    .h(clear_btn_size)
                    .rounded(px(999.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(colors.clear_hover_bg))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(Self::on_clear_click))
                    .child(
                        Icon::new(IconName::X)
                            .size(clear_icon_size)
                            .text_color(colors.clear_icon),
                    ),
            )
        })
    }
}

/// Declarative single-line input element backed by an [`Entity<InputState>`].
#[derive(IntoElement)]
pub struct Input {
    state: Entity<InputState>,
    size: Size,
    appearance: bool,
    cleanable: bool,
    style: StyleRefinement,
}

impl Input {
    /// Creates a new input element bound to `state`.
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            size: Size::Medium,
            appearance: true,
            cleanable: false,
            style: StyleRefinement::default(),
        }
    }

    /// Sets whether the input renders a bordered macOS field (`true`) or a frameless transparent
    /// surface (`false`).
    pub fn appearance(mut self, appearance: bool) -> Self {
        self.appearance = appearance;
        self
    }

    /// Shows a subtle clear (`X`) button on the right whenever the input is non-empty.
    pub fn cleanable(mut self, cleanable: bool) -> Self {
        self.cleanable = cleanable;
        self
    }
}

impl Sizable for Input {
    fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl Styled for Input {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Input {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.state.update(cx, |state, _cx| {
            state.render_config = InputRenderConfig {
                size: self.size,
                appearance: self.appearance,
                cleanable: self.cleanable,
                style: self.style,
            };
        });
        self.state
    }
}

struct TextElement {
    input: Entity<InputState>,
    placeholder_color: Hsla,
    selection_color: Hsla,
    caret_color: Hsla,
}

struct TextPrepaintState {
    line: Option<ShapedLine>,
    is_placeholder: bool,
    masked: bool,
    scroll_x: Pixels,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = TextPrepaintState;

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
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let masked = input.masked;
        let is_empty = input.content.is_empty();

        let (display_text, text_color) = if is_empty {
            (input.placeholder.clone(), self.placeholder_color)
        } else {
            (
                SharedString::from(display_string(&input.content, masked)),
                style.color,
            )
        };

        let base_run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };

        let runs = if !is_empty
            && let Some(marked) = input.marked_range.as_ref()
        {
            let mr_start = content_to_display_offset(&input.content, marked.start, masked)
                .min(display_text.len());
            let mr_end = content_to_display_offset(&input.content, marked.end, masked)
                .clamp(mr_start, display_text.len());
            vec![
                TextRun {
                    len: mr_start,
                    ..base_run.clone()
                },
                TextRun {
                    len: mr_end - mr_start,
                    underline: Some(UnderlineStyle {
                        color: Some(base_run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..base_run.clone()
                },
                TextRun {
                    len: display_text.len() - mr_end,
                    ..base_run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else if display_text.is_empty() {
            Vec::new()
        } else {
            vec![base_run]
        };

        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let viewport_w = bounds.size.width.max(px(1.0));
        let caret_margin = px(CARET_WIDTH_PX + 1.0);

        let (scroll_x, selection, cursor) = if is_empty {
            let caret = fill(
                Bounds::new(
                    point(bounds.left(), bounds.top()),
                    size(px(CARET_WIDTH_PX), bounds.size.height),
                ),
                self.caret_color,
            );
            (px(0.0), None, Some(caret))
        } else {
            let disp_cursor =
                content_to_display_offset(&input.content, input.cursor_offset(), masked);
            let cursor_x = line.x_for_index(disp_cursor);

            let max_scroll = (line.width() + caret_margin - viewport_w).max(px(0.0));
            let mut sx = input.scroll_x.clamp(px(0.0), max_scroll);
            if cursor_x < sx {
                sx = cursor_x;
            } else if cursor_x + caret_margin > sx + viewport_w {
                sx = (cursor_x + caret_margin - viewport_w).max(px(0.0));
            }
            sx = sx.clamp(px(0.0), max_scroll);

            if input.selected_range.is_empty() {
                let caret = fill(
                    Bounds::new(
                        point(bounds.left() + cursor_x - sx, bounds.top()),
                        size(px(CARET_WIDTH_PX), bounds.size.height),
                    ),
                    self.caret_color,
                );
                (sx, None, Some(caret))
            } else {
                let disp_start =
                    content_to_display_offset(&input.content, input.selected_range.start, masked);
                let disp_end =
                    content_to_display_offset(&input.content, input.selected_range.end, masked);
                let sel_left = bounds.left() + line.x_for_index(disp_start) - sx;
                let sel_right = bounds.left() + line.x_for_index(disp_end) - sx;
                let sel_quad = fill(
                    Bounds::from_corners(
                        point(sel_left, bounds.top()),
                        point(sel_right, bounds.bottom()),
                    ),
                    self.selection_color,
                );
                (sx, Some(sel_quad), None)
            }
        };

        TextPrepaintState {
            line: Some(line),
            is_placeholder: is_empty,
            masked,
            scroll_x,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, cursor_visible) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.cursor_visible)
        };

        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let line = prepaint.line.take().unwrap();
        let scroll_x = prepaint.scroll_x;
        let show_caret = focus_handle.is_focused(window)
            && window.is_window_active()
            && cursor_visible;

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }

            let origin = point(bounds.origin.x - scroll_x, bounds.origin.y);
            let _ = line.paint(
                origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            );

            if show_caret
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });

        self.input.update(cx, |input, _cx| {
            input.scroll_x = scroll_x;
            input.last_text_bounds = Some(bounds);
            if prepaint.is_placeholder {
                input.last_layout = None;
                input.last_layout_masked = false;
            } else {
                input.last_layout = Some(line);
                input.last_layout_masked = prepaint.masked;
            }
        });

        let input_move = self.input.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || !input_move.read(cx).is_selecting {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                input_move.update(cx, |this, _cx| {
                    this.is_selecting = false;
                });
                return;
            }
            input_move.update(cx, |this, cx| {
                let idx = this.index_for_mouse_position(event.position);
                this.select_to(idx, window, cx);
            });
            cx.stop_propagation();
        });

        let input_up = self.input.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && input_up.read(cx).is_selecting
            {
                input_up.update(cx, |this, _cx| {
                    this.is_selecting = false;
                });
            }
        });
    }
}

/// Strips CR/LF characters so single-line inputs never contain embedded newlines.
fn sanitize_single_line(text: &str) -> String {
    if !text.contains(['\r', '\n']) {
        return text.to_string();
    }
    text.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

/// Clamps `byte_offset` to the nearest valid UTF-8 character boundary at or before `byte_offset`.
fn clamp_char_boundary(s: &str, byte_offset: usize) -> usize {
    let mut idx = byte_offset.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Converts a UTF-16 code-unit offset into a UTF-8 byte offset within `s`.
fn offset_from_utf16(s: &str, utf16_offset: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for ch in s.chars() {
        if utf16_count >= utf16_offset {
            break;
        }
        utf16_count += ch.len_utf16();
        utf8_offset += ch.len_utf8();
    }
    utf8_offset
}

/// Converts a UTF-8 byte offset within `s` into a UTF-16 code-unit offset.
fn offset_to_utf16(s: &str, utf8_offset: usize) -> usize {
    let target = clamp_char_boundary(s, utf8_offset);
    let mut utf16_offset = 0;
    let mut utf8_count = 0;
    for ch in s.chars() {
        if utf8_count >= target {
            break;
        }
        utf8_count += ch.len_utf8();
        utf16_offset += ch.len_utf16();
    }
    utf16_offset
}

fn range_to_utf16(s: &str, range: &Range<usize>) -> Range<usize> {
    let start = offset_to_utf16(s, range.start);
    let end = offset_to_utf16(s, range.end);
    start.min(end)..start.max(end)
}

fn range_from_utf16(s: &str, range_utf16: &Range<usize>) -> Range<usize> {
    let start = offset_from_utf16(s, range_utf16.start);
    let end = offset_from_utf16(s, range_utf16.end);
    start.min(end)..start.max(end)
}

fn prev_char_boundary(s: &str, offset: usize) -> usize {
    let offset = clamp_char_boundary(s, offset);
    s[..offset]
        .char_indices()
        .next_back()
        .map(|(idx, _)| idx)
        .unwrap_or(0)
}

fn next_char_boundary(s: &str, offset: usize) -> usize {
    let offset = clamp_char_boundary(s, offset);
    if offset >= s.len() {
        return s.len();
    }
    match s[offset..].chars().next() {
        Some(ch) => offset + ch.len_utf8(),
        None => s.len(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punctuation,
}

fn char_class(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        CharClass::Word
    } else {
        CharClass::Punctuation
    }
}

fn prev_word_boundary(s: &str, offset: usize) -> usize {
    let offset = clamp_char_boundary(s, offset);
    let mut iter = s[..offset].char_indices().rev().peekable();
    while let Some(&(_, ch)) = iter.peek() {
        if char_class(ch) == CharClass::Whitespace {
            iter.next();
        } else {
            break;
        }
    }
    let Some((last_idx, first_non_ws)) = iter.next() else {
        return 0;
    };
    let target_class = char_class(first_non_ws);
    let mut boundary = last_idx;
    for (idx, ch) in iter {
        if char_class(ch) == target_class {
            boundary = idx;
        } else {
            break;
        }
    }
    boundary
}

fn next_word_boundary(s: &str, offset: usize) -> usize {
    let offset = clamp_char_boundary(s, offset);
    let mut iter = s[offset..].char_indices().peekable();
    while let Some(&(_, ch)) = iter.peek() {
        if char_class(ch) == CharClass::Whitespace {
            iter.next();
        } else {
            break;
        }
    }
    let Some((rel_idx, first_non_ws)) = iter.next() else {
        return s.len();
    };
    let target_class = char_class(first_non_ws);
    let mut end = offset + rel_idx + first_non_ws.len_utf8();
    for (idx, ch) in iter {
        if char_class(ch) == target_class {
            end = offset + idx + ch.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn display_string(content: &str, masked: bool) -> String {
    if masked {
        let count = content.chars().count();
        let mut out = String::with_capacity(count * MASK_CHAR.len_utf8());
        for _ in 0..count {
            out.push(MASK_CHAR);
        }
        out
    } else {
        content.to_string()
    }
}

fn content_to_display_offset(content: &str, byte_offset: usize, masked: bool) -> usize {
    let clamped = clamp_char_boundary(content, byte_offset);
    if masked {
        content[..clamped].chars().count() * MASK_CHAR.len_utf8()
    } else {
        clamped
    }
}

fn display_to_content_offset(content: &str, display_byte_offset: usize, masked: bool) -> usize {
    if !masked {
        return clamp_char_boundary(content, display_byte_offset);
    }
    let char_idx = display_byte_offset / MASK_CHAR.len_utf8();
    content
        .char_indices()
        .nth(char_idx)
        .map(|(idx, _)| idx)
        .unwrap_or(content.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_utf16_cjk_and_emoji_roundtrip() {
        // 'a' (1B, 1 u16), '你' (3B, 1 u16), '好' (3B, 1 u16), '😀' (4B, 2 u16), '日' (3B, 1 u16)
        let s = "a你好😀日";
        let expected_pairs = [
            (0usize, 0usize),
            (1, 1),
            (4, 2),
            (7, 3),
            (11, 5),
            (14, 6),
        ];

        for &(utf8, utf16) in &expected_pairs {
            assert_eq!(offset_to_utf16(s, utf8), utf16);
            assert_eq!(offset_from_utf16(s, utf16), utf8);
        }

        // Mid-character UTF-8 index clamps safely without panicking.
        assert_eq!(offset_to_utf16(s, 2), 1);
        assert_eq!(offset_to_utf16(s, 999), 6);
        assert_eq!(offset_from_utf16(s, 999), s.len());

        // Range round-trip across CJK + surrogate pair.
        let r8 = 1..11; // "你好😀"
        let r16 = range_to_utf16(s, &r8);
        assert_eq!(r16, 1..5);
        assert_eq!(range_from_utf16(s, &r16), r8);
    }

    #[test]
    fn masked_display_length_and_offset_mapping() {
        let s = "a你😀b";
        let masked = display_string(s, true);
        assert_eq!(masked, "••••");
        assert_eq!(masked.chars().count(), 4);
        assert_eq!(masked.len(), 4 * MASK_CHAR.len_utf8());

        // Unmasked passes through unchanged.
        assert_eq!(display_string(s, false), s);

        let boundaries = [0, 1, 4, 8, 9];
        for (char_idx, &byte_idx) in boundaries.iter().enumerate() {
            let disp = content_to_display_offset(s, byte_idx, true);
            assert_eq!(disp, char_idx * MASK_CHAR.len_utf8());
            assert_eq!(display_to_content_offset(s, disp, true), byte_idx);
        }

        // Clamped past end.
        assert_eq!(display_to_content_offset(s, 999, true), s.len());
    }

    #[test]
    fn char_and_word_boundary_helpers() {
        let s = "hello 你好 world!";
        assert_eq!(clamp_char_boundary(s, 7), 6); // inside '你' (bytes 6..9)
        assert_eq!(prev_char_boundary(s, 9), 6);
        assert_eq!(next_char_boundary(s, 6), 9);
        assert_eq!(prev_char_boundary(s, 0), 0);
        assert_eq!(next_char_boundary(s, s.len()), s.len());

        // Word navigation backward from end: "!" -> "world" -> "你好" -> "hello" -> 0
        let b1 = prev_word_boundary(s, s.len());
        assert_eq!(&s[b1..], "!");
        let b2 = prev_word_boundary(s, b1);
        assert_eq!(&s[b2..b1], "world");
        let b3 = prev_word_boundary(s, b2);
        assert_eq!(&s[b3..b2], "你好 ");
        let b4 = prev_word_boundary(s, b3);
        assert_eq!(b4, 0);

        // Word navigation forward from start.
        let f1 = next_word_boundary(s, 0);
        assert_eq!(&s[..f1], "hello");
        let f2 = next_word_boundary(s, f1);
        assert_eq!(&s[f1..f2], " 你好");
        let f3 = next_word_boundary(s, f2);
        assert_eq!(&s[f2..f3], " world");
        let f4 = next_word_boundary(s, f3);
        assert_eq!(f4, s.len());
    }

    #[test]
    fn sanitize_strips_newlines() {
        assert_eq!(sanitize_single_line("abc"), "abc");
        assert_eq!(sanitize_single_line("tok_123\r\n"), "tok_123");
        assert_eq!(sanitize_single_line("a\nb\rc\r\nd"), "abcd");
    }
}

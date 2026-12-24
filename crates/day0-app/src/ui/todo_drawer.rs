use chrono::{Datelike, Duration};
use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_base::spring;
use gpui_component::{
    Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::model::{CalendarColor, CalendarEvent, TodoFilter, TodoItem, ViewMode, format_minutes};

use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, win_supports_native_mica};
use crate::ui::drag::{DragKind, DragSession};
use crate::ui::glass::{glass_capsule_shadows, render_glass_ambient_layer};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, estimate_pill_width, smoothstep};

impl Day0App {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_todo_drawer(
        &mut self,
        pal: Day0Palette,
        width: f32,
        _right_t: f32,
        _todo_dodge_t: f32,
        win_w: f32,
        body_h: f32,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let todo_arrival = self.evaluate_todo_arrival(reduce, window);
        let txt = UiText::of(self.prefs.lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let pending_count = self.todos.iter().filter(|t| !t.completed).count();
        let filtered: Vec<TodoItem> = self
            .todos
            .iter()
            .filter(|t| match self.todo_filter {
                TodoFilter::Active => !t.completed,
                TodoFilter::Today => !t.completed && t.due_date.is_some_and(|d| d <= self.today),
                TodoFilter::Done => t.completed,
            })
            .cloned()
            .collect();

        let dragging_todo_id = self.drag.as_ref().and_then(|s| match &s.kind {
            DragKind::ScheduleTodo { todo, .. } if s.active => Some(todo.id.as_str()),
            _ => None,
        });
        let hovering_ev: Option<CalendarEvent> = self
            .drag
            .as_ref()
            .and_then(DragSession::hovering_todo_event)
            .cloned();
        let return_target_todo_id: Option<String> = hovering_ev
            .as_ref()
            .and_then(|e| e.todo_id.clone())
            .filter(|tid| filtered.iter().any(|t| &t.id == tid));
        let show_insert_slot = hovering_ev.is_some() && return_target_todo_id.is_none();
        let drop_slot_t = if reduce {
            if show_insert_slot { 1.0 } else { 0.0 }
        } else {
            spring(
                "day0-todo-drop-slot",
                if show_insert_slot { 1.0_f32 } else { 0.0_f32 },
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(0.0, 1.0)
        };
        let drop_edge_t = if reduce {
            if hovering_ev.is_some() { 1.0 } else { 0.0 }
        } else {
            spring(
                "day0-todo-drop-edge",
                if hovering_ev.is_some() { 1.0_f32 } else { 0.0_f32 },
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(0.0, 1.0)
        };

        const SLOT_TOTAL_H: f32 = 66.0;
        let drawer_border = if drop_edge_t > 0.01 {
            pal.today_badge_bg.alpha(0.45 * drop_edge_t)
        } else if is_glass {
            g.border
        } else {
            pal.border
        };

        let pill_track_bg = if is_glass { g.pill_track } else { pal.bg_pill };
        let pill_thumb_bg = if is_glass {
            g.pill_thumb
        } else {
            pal.bg_pill_active
        };
        let tab_idx = match self.todo_filter {
            TodoFilter::Active => 0.0_f32,
            TodoFilter::Today => 1.0_f32,
            TodoFilter::Done => 2.0_f32,
        };
        let tab_slide = if reduce {
            tab_idx
        } else {
            spring(
                "day0-todo-tab-slide",
                tab_idx,
                SPRING_CONTROL,
                window,
                cx,
            )
        };
        // 抽屉内容宽 296 - 14*2 = 268，减去左右 2px 内边距（及玻璃态 1px*2 边框）
        let tab_track_w = if is_glass { 262.0_f32 } else { 264.0_f32 };
        let tab_slot_w = tab_track_w / 3.0;

        let content = v_flex()
            .relative()
            .w(px(296.0))
            .h_full()
            .px_3p5()
            .py_3()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_bold()
                                    .text_color(pal.text_primary)
                                    .child(txt.todo_list),
                            )
                            .when(pending_count > 0, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(pal.text_muted)
                                        .child(format!("{pending_count}")),
                                )
                            }),
                    )
                    .child(
                        Button::new("close-todo")
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.prefs.todo_open = false;
                                this.store.save_prefs(&this.prefs);
                                cx.notify();
                            })),
                    ),
            )
            // 快速新增输入框
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(div().flex_1().child(Input::new(&self.todo_input).small()))
                    .child(
                        Button::new("add-todo-btn")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let text = this.todo_input.read(cx).value().trim().to_string();
                                if !text.is_empty() {
                                    this.add_todo(text, cx);
                                    this.todo_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                }
                            })),
                    ),
            )
            // 过滤胶囊（SPRING_CONTROL 滑动指示拇指）
            .child(
                div()
                    .w_full()
                    .p(px(2.0))
                    .rounded(px(if is_glass { 999.0 } else { 8.0 }))
                    .bg(pill_track_bg)
                    .when(is_glass, |el| el.border_1().border_color(g.border))
                    .child(
                        h_flex()
                            .relative()
                            .w_full()
                            .h(px(24.0))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(0.0))
                                    .left(px(tab_slide.clamp(0.0, 2.0) * tab_slot_w))
                                    .w(px(tab_slot_w))
                                    .h(px(24.0))
                                    .rounded(px(if is_glass { 999.0 } else { 6.0 }))
                                    .bg(pill_thumb_bg)
                                    .when(is_glass, |el| el.shadow(glass_capsule_shadows(&g)))
                                    .when(!is_glass, |el| el.shadow_xs()),
                            )
                            .children(
                                [
                                    (TodoFilter::Active, txt.todo_tab_active),
                                    (TodoFilter::Today, txt.todo_tab_today),
                                    (TodoFilter::Done, txt.todo_tab_done),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(t_idx, (f, label))| {
                                    let active = self.todo_filter == f;
                                    div()
                                        .id(("todo-tab", t_idx))
                                        .relative()
                                        .flex_1()
                                        .h(px(24.0))
                                        .rounded(px(if is_glass { 999.0 } else { 6.0 }))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .bg(gpui::transparent_black())
                                        .text_color(if active {
                                            pal.text_primary
                                        } else {
                                            pal.text_secondary
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.todo_filter = f;
                                            cx.notify();
                                        }))
                                        .child(label)
                                }),
                            ),
                    ),
            )
            // 待办列表与 1:1 反向拖入实时预览槽
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("todo-list-scroll")
                            .w_full()
                            .h_full()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .when(drop_slot_t > 0.005, |el| {
                                        let slot_card = if let Some(ev) =
                                            hovering_ev.as_ref().filter(|_| show_insert_slot)
                                        {
                                            let ev_cc = pal.card(ev.color, dark);
                                            let is_from_todo = ev.todo_id.is_some();
                                            let is_recurring = ev.recurrence.is_recurring();
                                            let drop_label = if is_from_todo {
                                                txt.todo_return_drop
                                            } else if is_recurring {
                                                txt.todo_copy_drop
                                            } else {
                                                txt.todo_convert_drop
                                            };
                                            let drop_icon = if is_from_todo {
                                                IconName::Undo2
                                            } else {
                                                IconName::ListTodo
                                            };
                                            div()
                                                .w_full()
                                                .h(px(58.0))
                                                .rounded(px(11.0))
                                                .px_3()
                                                .bg(ev_cc.bg.alpha(if dark { 0.24 } else { 0.45 }))
                                                .border_1()
                                                .border_color(ev_cc.bar.alpha(0.65))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    h_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .w(px(16.0))
                                                                .h(px(16.0))
                                                                .rounded(px(999.0))
                                                                .border_1()
                                                                .border_color(ev_cc.bar)
                                                                .flex_shrink_0(),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_size(px(12.5))
                                                                .font_medium()
                                                                .text_color(pal.text_primary)
                                                                .truncate()
                                                                .child(ev.title.clone()),
                                                        ),
                                                )
                                                .child(
                                                    h_flex()
                                                        .flex_shrink_0()
                                                        .items_center()
                                                        .gap_1()
                                                        .child(
                                                            Icon::new(drop_icon)
                                                                .size(px(11.5))
                                                                .flex_shrink_0()
                                                                .text_color(ev_cc.bar),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.5))
                                                                .font_medium()
                                                                .text_color(ev_cc.bar)
                                                                .child(drop_label),
                                                        ),
                                                )
                                        } else {
                                            div()
                                                .w_full()
                                                .h(px(58.0))
                                                .rounded(px(11.0))
                                                .bg(pal.bg_pill.alpha(0.5))
                                                .border_1()
                                                .border_color(pal.border)
                                        };
                                        el.child(
                                            div()
                                                .w_full()
                                                .h(px(SLOT_TOTAL_H * drop_slot_t))
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .relative()
                                                        .top(px((drop_slot_t - 1.0) * 8.0))
                                                        .w_full()
                                                        .h(px(SLOT_TOTAL_H))
                                                        .pb(px(8.0))
                                                        .opacity(smoothstep(0.0, 0.55, drop_slot_t))
                                                        .child(slot_card),
                                                ),
                                        )
                                    })
                                    .child(
                                        v_flex()
                                            .gap_2()
                                            .when(
                                                filtered.is_empty() && drop_slot_t <= 0.005,
                                                |el| {
                                                    el.child(
                                                        div()
                                                            .py_8()
                                                            .flex()
                                                            .justify_center()
                                                            .text_xs()
                                                            .text_color(pal.text_muted)
                                                            .child(txt.todo_empty),
                                                    )
                                                },
                                            )
                                            .children({
                                                let mut cards: Vec<AnyElement> =
                                                    Vec::with_capacity(filtered.len());
                                                for (idx, todo) in filtered.into_iter().enumerate() {
                                                    let is_dragging =
                                                        dragging_todo_id == Some(todo.id.as_str());
                                                    let is_return_target = return_target_todo_id
                                                        .as_deref()
                                                        == Some(todo.id.as_str());
                                                    let arrival = todo_arrival
                                                        .as_ref()
                                                        .filter(|(tid, _, _)| tid == &todo.id)
                                                        .map(|(_, offset_y, hl)| (*offset_y, *hl));
                                                    cards.push(self.render_todo_card(
                                                        todo,
                                                        idx,
                                                        is_dragging,
                                                        is_return_target,
                                                        arrival,
                                                        pal,
                                                        cx,
                                                    ));
                                                }
                                                cards
                                            }),
                                    ),
                            ),
                    ),
            );

        if is_glass {
            let panel_x = (win_w - width).max(0.0);
            let blobs = self.glass_blobs.borrow();
            let drawer_surface = if win_supports_native_mica() {
                g.drawer_bg
            } else {
                g.drawer_opaque_bg
            };
            div()
                .relative()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .bg(drawer_surface)
                .border_l_1()
                .border_color(drawer_border)
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(render_glass_ambient_layer(
                    panel_x,
                    46.0,
                    width,
                    body_h,
                    0.0,
                    50.0,
                    if dark { 0.20 } else { 0.24 },
                    &blobs,
                    reduce,
                ))
                .child(content)
                .child(self.todo_drawer_bounds.overlay())
        } else {
            div()
                .relative()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .bg(pal.bg_sidebar)
                .border_l_1()
                .border_color(drawer_border)
                .child(content)
                .child(self.todo_drawer_bounds.overlay())
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_todo_card(
        &self,
        todo: TodoItem,
        idx: usize,
        is_dragging: bool,
        is_return_target: bool,
        arrival: Option<(f32, f32)>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let txt = UiText::of(self.prefs.lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let cc = pal.card(todo.color, dark);
        let is_editing = self.editing_todo_id.as_deref() == Some(todo.id.as_str());
        let linked_event = todo
            .scheduled_event_id
            .as_deref()
            .and_then(|eid| self.events.iter().find(|e| e.id == eid));
        let is_scheduled = todo.scheduled_event_id.is_some();
        let can_drag = !todo.completed;
        let enable_drag = can_drag && !is_editing;

        let card_bg = if is_glass { g.button_bg } else { pal.bg_elevated };
        let card_hover_bg = if is_glass {
            g.button_hover
        } else {
            pal.bg_hover
        };
        let card_border = if is_return_target {
            cc.bar
        } else if is_dragging || is_editing {
            cc.bar.alpha(0.65)
        } else if is_glass {
            g.border
        } else {
            pal.grid_line
        };
        let action_hover_bg = if is_glass { g.row_hover } else { pal.bg_hover };
        let danger_hover_bg = pal.now_red.alpha(if dark { 0.16 } else { 0.11 });

        let tomorrow = self.today + Duration::days(1);
        let fmt_date = |d: chrono::NaiveDate| -> String {
            if d == self.today {
                txt.today.to_string()
            } else if d == tomorrow {
                txt.tomorrow.to_string()
            } else {
                format!("{}/{}", d.month(), d.day())
            }
        };

        if is_editing {
            let id_color_base = todo.id.clone();
            let id_due_today = todo.id.clone();
            let id_due_tomorrow = todo.id.clone();
            let id_due_none = todo.id.clone();
            let selected_color = todo.color;
            let today = self.today;
            let chip_idle_bg = if is_glass { g.pill_track } else { pal.bg_pill };
            let chip_active_bg = pal.today_badge_bg.alpha(if dark { 0.20 } else { 0.12 });

            return v_flex()
                .id(("todo-card", idx))
                .px_3()
                .py_2p5()
                .rounded(px(11.0))
                .bg(card_bg)
                .border_1()
                .border_color(card_border)
                .gap_2()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(Input::new(&self.editing_todo_title_input).small())
                .child(Input::new(&self.editing_todo_notes_input).small())
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(3.5))
                        .children(CalendarColor::ALL.into_iter().enumerate().map(
                            |(c_idx, col)| {
                                let dot_cc = pal.card(col, dark);
                                let active = selected_color == col;
                                let id_col = id_color_base.clone();
                                div()
                                    .id(("todo-color", c_idx))
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(999.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .when(active, |el| el.border_1().border_color(dot_cc.bar))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_todo_color(&id_col, col, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(12.5))
                                            .h(px(12.5))
                                            .rounded(px(999.0))
                                            .bg(dot_cc.bar),
                                    )
                            },
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child({
                                    let active = todo.due_date == Some(today);
                                    div()
                                        .id(("todo-due-today", idx))
                                        .px_2()
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .bg(if active { chip_active_bg } else { chip_idle_bg })
                                        .when(!active, |el| {
                                            el.hover(move |s| s.bg(action_hover_bg))
                                        })
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(if active {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_secondary
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_todo_due_date(&id_due_today, Some(today), cx);
                                        }))
                                        .child(txt.today)
                                })
                                .child({
                                    let active = todo.due_date == Some(tomorrow);
                                    div()
                                        .id(("todo-due-tomorrow", idx))
                                        .px_2()
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .bg(if active { chip_active_bg } else { chip_idle_bg })
                                        .when(!active, |el| {
                                            el.hover(move |s| s.bg(action_hover_bg))
                                        })
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(if active {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_secondary
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_todo_due_date(
                                                &id_due_tomorrow,
                                                Some(tomorrow),
                                                cx,
                                            );
                                        }))
                                        .child(txt.tomorrow)
                                })
                                .child({
                                    let active = todo.due_date.is_none();
                                    div()
                                        .id(("todo-due-none", idx))
                                        .px_2()
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .bg(if active { chip_active_bg } else { chip_idle_bg })
                                        .when(!active, |el| {
                                            el.hover(move |s| s.bg(action_hover_bg))
                                        })
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(if active {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_secondary
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_todo_due_date(&id_due_none, None, cx);
                                        }))
                                        .child(txt.todo_no_date)
                                }),
                        )
                        .child(
                            Button::new(("todo-save", idx))
                                .primary()
                                .xsmall()
                                .label(txt.todo_save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_edit_todo(window, cx);
                                })),
                        ),
                )
                .into_any_element();
        }

        let id_toggle = todo.id.clone();
        let id_sched = todo.id.clone();
        let id_unsched = todo.id.clone();
        let id_del = todo.id.clone();
        let todo_for_drag = todo.clone();

        let notes_preview = (!todo.notes.trim().is_empty() && !todo.completed)
            .then(|| todo.notes.trim().to_string());

        let meta_label: Option<(String, gpui::Hsla)> = linked_event
            .filter(|_| is_scheduled)
            .map(|ev| {
                let text = if ev.all_day {
                    format!("{} {}", fmt_date(ev.start_date), txt.all_day)
                } else {
                    format!("{} {}", fmt_date(ev.start_date), format_minutes(ev.start_min))
                };
                let color = if todo.completed {
                    pal.text_muted
                } else {
                    cc.bar
                };
                (text, color)
            })
            .or_else(|| {
                todo.due_date.map(|d| {
                    let overdue = !todo.completed && d < self.today;
                    (
                        fmt_date(d),
                        if overdue {
                            pal.now_red
                        } else {
                            pal.text_muted
                        },
                    )
                })
            });

        let card_fill = if is_return_target {
            cc.bg.alpha(if dark { 0.30 } else { 0.55 })
        } else if is_dragging {
            card_bg.alpha(0.45)
        } else {
            card_bg
        };

        v_flex()
            .id(("todo-card", idx))
            .px_3()
            .py_2p5()
            .rounded(px(11.0))
            .bg(card_fill)
            .border_1()
            .border_color(card_border)
            .gap_1()
            .when_some(arrival, |el, (offset_y, _)| {
                el.relative().top(px(offset_y))
            })
            .when(!is_dragging && !is_return_target, |el| {
                el.hover(move |s| s.bg(card_hover_bg))
            })
            .when(enable_drag, |el| {
                el.cursor(CursorStyle::OpenHand).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.begin_drag(
                            DragSession::new(
                                ev.position,
                                ev.modifiers.alt,
                                DragKind::ScheduleTodo {
                                    todo: todo_for_drag.clone(),
                                    hover_slot: None,
                                },
                            ),
                            cx,
                        );
                    }),
                )
            })
            .when_some(
                arrival.filter(|(_, hl)| *hl > 0.005),
                |el, (_, hl_alpha)| {
                    let a = hl_alpha.clamp(0.0, 1.0);
                    el.child(
                        div()
                            .absolute()
                            .inset(px(-1.0))
                            .rounded(px(11.0))
                            .bg(cc.bg.alpha(0.25 * a))
                            .border_1()
                            .border_color(cc.bar.alpha(0.75 * a)),
                    )
                },
            )
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .id(("todo-chk", idx))
                            .mt(px(1.0))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(999.0))
                            .border_1()
                            .border_color(cc.bar)
                            .bg(if todo.completed {
                                cc.bar
                            } else {
                                gpui::transparent_black()
                            })
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_todo(&id_toggle, cx);
                            }))
                            .when(todo.completed, |c| {
                                c.child(
                                    Icon::new(IconName::Check)
                                        .size(px(10.0))
                                        .text_color(gpui::white()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .font_medium()
                            .line_height(px(18.0))
                            .text_color(if todo.completed {
                                pal.text_muted
                            } else {
                                pal.text_primary
                            })
                            .when(todo.completed, |s| s.line_through())
                            .child(todo.title.clone()),
                    )
                    .child(
                        h_flex()
                            .mt(px(-2.0))
                            .items_center()
                            .gap(px(2.0))
                            .flex_shrink_0()
                            .when(!todo.completed && !is_scheduled, |el| {
                                el.child(
                                    div()
                                        .id(("todo-sched", idx))
                                        .px_1p5()
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .hover(move |s| s.bg(action_hover_bg))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_size(px(10.5))
                                        .text_color(pal.text_secondary)
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.schedule_todo_auto(&id_sched, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::CalendarPlus)
                                                .size(px(11.5))
                                                .text_color(pal.text_secondary),
                                        )
                                        .child(txt.todo_schedule_btn),
                                )
                            })
                            .when(!todo.completed && is_scheduled, |el| {
                                el.child(
                                    div()
                                        .id(("todo-unsched", idx))
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(action_hover_bg))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.unschedule_todo(&id_unsched, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Undo2)
                                                .size(px(11.5))
                                                .text_color(pal.text_secondary),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id(("todo-del", idx))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(danger_hover_bg))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_todo(&id_del, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Trash)
                                            .size(px(11.5))
                                            .text_color(pal.text_muted),
                                    ),
                            ),
                    ),
            )
            .when_some(notes_preview, |el, notes| {
                el.child(
                    div()
                        .pl(px(24.0))
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(pal.text_muted)
                        .truncate()
                        .child(notes),
                )
            })
            .when(is_return_target, |el| {
                el.child(
                    h_flex()
                        .pl(px(24.0))
                        .pt(px(2.0))
                        .items_center()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Undo2)
                                .size(px(11.0))
                                .flex_shrink_0()
                                .text_color(cc.bar),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_medium()
                                .text_color(cc.bar)
                                .truncate()
                                .child(txt.todo_return_drop),
                        ),
                )
            })
            .when(!is_return_target, |el| {
                let prio_tag: Option<(&'static str, gpui::Hsla)> = if todo.completed {
                    None
                } else if todo.priority >= 2 {
                    Some((txt.nl_prio_urgent, pal.now_red))
                } else if todo.priority == 1 {
                    Some((txt.nl_prio_important, pal.today_badge_bg))
                } else {
                    None
                };
                el.when(meta_label.is_some() || prio_tag.is_some(), |el| {
                    el.child(
                        h_flex()
                            .pl(px(24.0))
                            .pt(px(2.0))
                            .items_center()
                            .gap_2()
                            .when_some(meta_label, |row, (label, color)| {
                                row.child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .w(px(5.5))
                                                .h(px(5.5))
                                                .rounded(px(999.0))
                                                .bg(cc.bar)
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(color)
                                                .truncate()
                                                .child(label),
                                        ),
                                )
                            })
                            .when_some(prio_tag, |row, (plbl, pcol)| {
                                row.child(
                                    div()
                                        .px_1p5()
                                        .py(px(0.5))
                                        .rounded(px(5.0))
                                        .bg(pcol.alpha(if dark { 0.18 } else { 0.11 }))
                                        .text_size(px(10.0))
                                        .font_medium()
                                        .text_color(pcol)
                                        .child(plbl),
                                )
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// 拖拽待办尚未落入时间网格（或处于月视图仅高亮格子）时，跟随鼠标的轻量悬浮卡芯片。
    pub(crate) fn render_floating_todo_ghost(
        &self,
        pal: Day0Palette,
        window: &gpui::Window,
    ) -> Option<AnyElement> {
        let session = self.drag.as_ref().filter(|s| s.active)?;
        let DragKind::ScheduleTodo { todo, hover_slot } = &session.kind else {
            return None;
        };
        // 仅在周/日时间网格内隐藏（网格已有 1 小时占位预览）；月视图仅高亮目标单元格，需要保留悬浮芯片
        if self.prefs.view_mode == ViewMode::Grid && hover_slot.is_some() {
            return None;
        }
        let dark = self.prefs.dark_mode;
        let cc = pal.card(todo.color, dark);
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(320.0);
        let vp_h = f32::from(vp.height).max(240.0);
        let date_chip = (self.prefs.view_mode == ViewMode::Month)
            .then_some(*hover_slot)
            .flatten()
            .map(|(d, _)| format!("{}/{}", d.month(), d.day()));
        let chip_extra = if date_chip.is_some() { 44.0 } else { 0.0 };
        let est_w =
            (estimate_pill_width(&todo.title, 12.0, 10.0) + 22.0 + chip_extra).clamp(84.0, 224.0);
        let est_h = 32.0_f32;
        let cur_x = f32::from(session.current_pos.x);
        let cur_y = f32::from(session.current_pos.y);
        let x = if cur_x + 12.0 + est_w > vp_w - 12.0 {
            (cur_x - est_w - 10.0).max(12.0)
        } else {
            (cur_x + 12.0).max(12.0)
        };
        let y = (cur_y - 14.0).clamp(52.0, (vp_h - est_h - 12.0).max(52.0));
        Some(
            div()
                .absolute()
                .top(px(y))
                .left(px(x))
                .w(px(est_w))
                .px_2p5()
                .py_1p5()
                .rounded(px(8.0))
                .bg(cc.bg)
                .border_1()
                .border_color(cc.bar)
                .shadow_lg()
                .flex()
                .items_center()
                .gap_1p5()
                .child(
                    Icon::new(IconName::CalendarPlus)
                        .size(px(12.0))
                        .flex_shrink_0()
                        .text_color(cc.bar),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(cc.title)
                        .truncate()
                        .child(todo.title.clone()),
                )
                .when_some(date_chip, |el, chip| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(cc.bar.alpha(if dark { 0.28 } else { 0.16 }))
                            .text_size(px(10.0))
                            .font_semibold()
                            .text_color(cc.title)
                            .child(chip),
                    )
                })
                .into_any_element(),
        )
    }
}

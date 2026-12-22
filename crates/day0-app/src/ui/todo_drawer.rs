use chrono::Datelike;
use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::model::{TodoFilter, TodoItem};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::drag::{DragKind, DragSession};
use crate::ui::i18n::UiText;

impl Day0App {
    pub(crate) fn render_todo_drawer(
        &self,
        pal: Day0Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let txt = UiText::of(self.prefs.lang);
        let filtered: Vec<TodoItem> = self
            .todos
            .iter()
            .filter(|t| match self.todo_filter {
                TodoFilter::Active => !t.completed,
                TodoFilter::Today => !t.completed && t.due_date == Some(self.today),
                TodoFilter::Done => t.completed,
            })
            .cloned()
            .collect();

        let dragging_todo_id = self.drag.as_ref().and_then(|s| match &s.kind {
            DragKind::ScheduleTodo { todo, .. } if s.active => Some(todo.id.as_str()),
            _ => None,
        });

        div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(pal.bg_sidebar)
            .border_l_1()
            .border_color(pal.border)
            .child(
                v_flex()
                    .w(px(296.0))
                    .h_full()
                    .p_3()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_bold()
                                            .text_color(pal.text_primary)
                                            .child(txt.todo_list),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py(px(1.0))
                                            .rounded(px(999.0))
                                            .bg(pal.bg_pill)
                                            .text_xs()
                                            .text_color(pal.text_secondary)
                                            .child(format!(
                                                "{}",
                                                self.todos.iter().filter(|t| !t.completed).count()
                                            )),
                                    ),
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
                                        let text =
                                            this.todo_input.read(cx).value().trim().to_string();
                                        if !text.is_empty() {
                                            this.add_todo(text, cx);
                                            this.todo_input
                                                .update(cx, |s, cx| s.set_value("", window, cx));
                                        }
                                    })),
                            ),
                    )
                    // 过滤胶囊
                    .child(
                        h_flex()
                            .gap_1()
                            .p(px(2.0))
                            .rounded(px(8.0))
                            .bg(pal.bg_pill)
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
                                        .flex_1()
                                        .h(px(24.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .bg(if active {
                                            pal.bg_pill_active
                                        } else {
                                            gpui::transparent_black()
                                        })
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
                    )
                    // 待办列表
                    .child(
                        div()
                            .id("todo-list-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .gap_2()
                                    .when(filtered.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .py_8()
                                                .flex()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(pal.text_muted)
                                                .child(txt.todo_empty),
                                        )
                                    })
                                    .children({
                                        let mut cards: Vec<AnyElement> =
                                            Vec::with_capacity(filtered.len());
                                        for (idx, todo) in filtered.into_iter().enumerate() {
                                            let is_dragging =
                                                dragging_todo_id == Some(todo.id.as_str());
                                            cards.push(self.render_todo_card(
                                                todo,
                                                idx,
                                                is_dragging,
                                                pal,
                                                cx,
                                            ));
                                        }
                                        cards
                                    }),
                            ),
                    ),
            )
    }

    fn render_todo_card(
        &self,
        todo: TodoItem,
        idx: usize,
        is_dragging: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let txt = UiText::of(self.prefs.lang);
        let cc = pal.card(todo.color, self.prefs.dark_mode);
        let id_toggle = todo.id.clone();
        let id_sched = todo.id.clone();
        let id_del = todo.id.clone();
        let is_scheduled = todo.scheduled_event_id.is_some();
        let can_drag = !todo.completed && !is_scheduled;
        let todo_for_drag = todo.clone();

        v_flex()
            .id(("todo-card", idx))
            .p_2p5()
            .rounded(px(10.0))
            .bg(if is_dragging {
                pal.bg_elevated.alpha(0.42)
            } else {
                pal.bg_elevated
            })
            .border_1()
            .border_color(if is_dragging { cc.bar } else { pal.border })
            .gap_1p5()
            .when(can_drag, |el| {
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
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .id(("todo-chk", idx))
                            .mt(px(2.0))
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
                            .text_xs()
                            .font_medium()
                            .line_height(px(17.0))
                            .text_color(if todo.completed {
                                pal.text_muted
                            } else {
                                pal.text_primary
                            })
                            .when(todo.completed, |s| s.line_through())
                            .child(todo.title.clone()),
                    )
                    .when(can_drag, |el| {
                        el.child(
                            Icon::new(IconName::GripVertical)
                                .size(px(12.0))
                                .text_color(pal.text_muted.alpha(0.65)),
                        )
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .pl(px(24.0))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded(px(999.0))
                                    .bg(cc.bar),
                            )
                            .when_some(todo.due_date, |el, d| {
                                el.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(pal.text_muted)
                                        .child(if d == self.today {
                                            txt.today.to_string()
                                        } else {
                                            format!("{}/{}", d.month(), d.day())
                                        }),
                                )
                            })
                            .when(is_scheduled, |el| {
                                el.child(
                                    div()
                                        .px_1p5()
                                        .rounded(px(4.0))
                                        .bg(cc.bg)
                                        .text_size(px(10.0))
                                        .text_color(cc.title)
                                        .child(txt.todo_scheduled),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .when(!is_scheduled && !todo.completed, |el| {
                                el.child(
                                    div()
                                        .id(("todo-sched", idx))
                                        .px_1p5()
                                        .h(px(20.0))
                                        .rounded(px(5.0))
                                        .bg(pal.bg_pill)
                                        .hover(|s| s.bg(pal.bg_hover))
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
                                        .child(Icon::new(IconName::CalendarPlus).size(px(11.0)))
                                        .child(txt.todo_schedule_btn),
                                )
                            })
                            .child(
                                div()
                                    .id(("todo-del", idx))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_todo(&id_del, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Trash)
                                            .size(px(11.0))
                                            .text_color(pal.text_muted),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// 拖拽待办尚未落入时间网格时，跟随鼠标的轻量悬浮卡芯片。
    pub(crate) fn render_floating_todo_ghost(&self, pal: Day0Palette) -> Option<AnyElement> {
        let session = self.drag.as_ref().filter(|s| s.active)?;
        let DragKind::ScheduleTodo { todo, hover_slot } = &session.kind else {
            return None;
        };
        // 指针进入时间网格后已由列内 1 小时时间块预览接管，避免双影子重叠
        if hover_slot.is_some() {
            return None;
        }
        let cc = pal.card(todo.color, self.prefs.dark_mode);
        let x = f32::from(session.current_pos.x) + 12.0;
        let y = f32::from(session.current_pos.y) - 14.0;
        Some(
            div()
                .absolute()
                .top(px(y))
                .left(px(x))
                .max_w(px(220.0))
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
                        .text_color(cc.bar),
                )
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(cc.title)
                        .truncate()
                        .child(todo.title.clone()),
                )
                .into_any_element(),
        )
    }
}

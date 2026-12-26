use chrono::{Datelike, NaiveDate};
use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use crate::kit::spring;
use crate::kit::{
    Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    h_flex,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::layout::{GridBlockKind, layout_day_timed_ext};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    CalendarEvent, format_duration_short, format_minutes, weekday_long, weekday_short,
};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::grid::paint_diagonal_card_stripes;
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_PANEL, cascade_in, smoothstep};

impl Day0App {
    /// Calico 极简留白议程视图：
    /// - 左侧流：纯净白底行（左侧竖排时间 + 3.5px 色条 + 粗体标题）、日程间自动标注空闲时长、当日已结束折叠、即将开始红标
    /// - 右侧非侵入式速览面板：点击日程滑出大号时间 + 局部上下文迷你时间轴切片 + 分类/重复方卡，列表仍可自由滚动切换
    pub(crate) fn render_agenda_view(
        &mut self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let days = self.visible_days();
        let visible_events = self.visible_events_rc();
        let show_lunar = self.prefs.show_lunar;

        // 议程 ↔ 网格切入轻盈淡入 + 切换天数时错峰柔入（仅过渡期内驱动帧）
        let mode_reveal_op = if reduce {
            1.0_f32
        } else if let Some(at) = self.view_mode_changed_at {
            let e = at.elapsed().as_secs_f32();
            if e < 0.22 {
                window.request_animation_frame();
                0.28 + 0.72 * smoothstep(0.0, 0.20, e)
            } else {
                self.view_mode_changed_at = None;
                1.0
            }
        } else {
            1.0
        };
        let days_elapsed = if reduce {
            None
        } else if let Some(at) = self.days_changed_at {
            let e = at.elapsed().as_secs_f32();
            if e < 0.42 {
                window.request_animation_frame();
                Some(e)
            } else {
                self.days_changed_at = None;
                None
            }
        } else {
            None
        };

        let peeked_event: Option<(CalendarEvent, NaiveDate)> =
            self.agenda_peek.as_ref().and_then(|(id, day)| {
                self.find_event_by_id(id)
                    .cloned()
                    .map(|ev| (ev, *day))
            });

        let peek_w = spring(
            "day0-agenda-peek-w",
            if peeked_event.is_some() { 324.0_f32 } else { 0.0_f32 },
            SPRING_PANEL,
            window,
            cx,
        );
        let peek_elapsed = self
            .agenda_peek_changed_at
            .map(|t| t.elapsed().as_secs_f32());
        if !reduce && peek_elapsed.is_some_and(|e| e < 0.45) {
            window.request_animation_frame();
        }
        let (nav_x, nav_op) = self.evaluate_nav_slide(reduce, window);

        // 找出今天即将开始的第一场日程（贴 Up Next 珊瑚红小标）
        let today_up_next_id: Option<String> = {
            let today_blocks = layout_day_timed_ext(
                &visible_events,
                self.today,
                self.prefs.focus_mask,
                self.prefs.day_end_mins(),
            );
            today_blocks
                .into_iter()
                .filter_map(|b| match b.kind {
                    GridBlockKind::Event { event } if b.end_min > self.now_mins => {
                        Some((event.id, b.start_min))
                    }
                    _ => None,
                })
                .min_by_key(|(_, start_min)| *start_min)
                .map(|(id, _)| id)
        };

        h_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(pal.bg_window)
            .opacity(mode_reveal_op)
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .child(
                div()
                    .id("agenda-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .relative()
                            .left(px(nav_x))
                            .opacity(nav_op)
                            .max_w(px(680.0))
                            .mx_auto()
                            .px_6()
                            .py_5()
                            .gap_6()
                            .on_scroll(cx.listener(Self::handle_calendar_scroll))
                            .children({
                                let mut sections: Vec<AnyElement> = Vec::with_capacity(days.len());
                                for (d_idx, day) in days.into_iter().enumerate() {
                                    let sec = self.render_agenda_day_section(
                                        day,
                                        d_idx,
                                        &visible_events,
                                        today_up_next_id.as_deref(),
                                        show_lunar,
                                        txt,
                                        pal,
                                        cx,
                                    );
                                    if let Some(el_t) = days_elapsed {
                                        let (dy, op) = cascade_in(
                                            Some(el_t),
                                            d_idx.min(6),
                                            0.028,
                                            8.0,
                                            reduce,
                                        );
                                        sections.push(
                                            div()
                                                .relative()
                                                .top(px(dy))
                                                .opacity(op)
                                                .child(sec)
                                                .into_any_element(),
                                        );
                                    } else {
                                        sections.push(sec);
                                    }
                                }
                                sections
                            }),
                    ),
            )
            .when(peek_w > 0.5, |el| {
                el.child(self.render_agenda_peek_panel(
                    peeked_event.as_ref(),
                    &visible_events,
                    peek_w,
                    peek_elapsed,
                    pal,
                    cx,
                ))
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn render_agenda_day_section(
        &self,
        day: NaiveDate,
        d_idx: usize,
        visible_events: &[CalendarEvent],
        today_up_next_id: Option<&str>,
        show_lunar: bool,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let is_today = day == self.today;
        let allday: Vec<&CalendarEvent> = visible_events
            .iter()
            .filter(|e| e.all_day && e.matches_occurrence(day))
            .collect();

        let mut timed_blocks: Vec<(CalendarEvent, u16, u16)> = layout_day_timed_ext(
            visible_events,
            day,
            self.prefs.focus_mask,
            self.prefs.day_end_mins(),
        )
        .into_iter()
        .filter_map(|b| match b.kind {
            GridBlockKind::Event { event } => Some((event, b.start_min, b.end_min)),
            GridBlockKind::Cluster { .. } => None,
        })
        .collect();
        timed_blocks.sort_by_key(|(_, s, e)| (*s, *e));

        // 今日已结束日程自动收折（与 Calico `Ended Events >` 一致）
        let (ended_events, active_events): (
            Vec<(CalendarEvent, u16, u16)>,
            Vec<(CalendarEvent, u16, u16)>,
        ) = if is_today {
            timed_blocks
                .into_iter()
                .partition(|(_, _, end_min)| *end_min <= self.now_mins)
        } else {
            (Vec::new(), timed_blocks)
        };
        let ended_count = ended_events.len();

        let mut rows: Vec<AnyElement> = Vec::new();

        // 全天事件极简条
        for (i, ev) in allday.iter().enumerate() {
            let dark = self.prefs.dark_mode;
            let cc = pal.card(ev.color, dark);
            let id = ev.id.clone();
            let id_rc = ev.id.clone();
            let is_striped = ev.striped;
            let is_peeked = self
                .agenda_peek
                .as_ref()
                .is_some_and(|(pid, pday)| pid == &ev.id && *pday == day);
            rows.push(
                h_flex()
                    .id(("ag-ad", d_idx * 50 + i))
                    .relative()
                    .overflow_hidden()
                    .h(px(32.0))
                    .px_2p5()
                    .rounded(px(self.prefs.card_radius(9.0)))
                    .bg(if is_peeked {
                        cc.bg_hover
                    } else if is_striped {
                        cc.bg.alpha(if dark { 0.36 } else { 0.42 })
                    } else {
                        cc.bg.alpha(0.72)
                    })
                    .when(is_striped, |el| {
                        el.child(paint_diagonal_card_stripes(
                            cc.bar.alpha(if dark { 0.22 } else { 0.14 }),
                        ))
                    })
                    .hover(|s| s.bg(cc.bg_hover))
                    .cursor_pointer()
                    .items_center()
                    .gap_3()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_agenda_peek(id.clone(), day, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.handle_event_right_click(
                                &id_rc,
                                Some(day),
                                ev.position,
                                window,
                                cx,
                            );
                        }),
                    )
                    .child(
                        div()
                            .w(px(46.0))
                            .text_size(px(11.0))
                            .font_medium()
                            .text_color(cc.meta)
                            .child(txt.all_day),
                    )
                    .child(
                        div()
                            .w(px(3.5))
                            .h(px(14.0))
                            .rounded(px(self.prefs.card_radius(999.0)))
                            .bg(cc.bar),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(cc.title)
                            .truncate()
                            .child(ev.title.clone()),
                    )
                    .into_any_element(),
            );
        }

        // 今日已结束折叠行
        if ended_count > 0 {
            rows.push(
                h_flex()
                    .id(("ag-ended-toggle", d_idx))
                    .h(px(30.0))
                    .px_2()
                    .rounded(px(8.0))
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|s| s.bg(pal.bg_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.agenda_show_ended = !this.agenda_show_ended;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Clock)
                                    .size(px(12.0))
                                    .text_color(pal.text_muted),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_muted)
                                    .child(txt.agenda_ended)
                                    .child(format!("{ended_count}")),
                            ),
                    )
                    .child(
                        Icon::new(if self.agenda_show_ended {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(12.0))
                        .text_color(pal.text_muted),
                    )
                    .into_any_element(),
            );

            if self.agenda_show_ended {
                for (i, (ev, b_start, b_end)) in ended_events.into_iter().enumerate() {
                    rows.push(self.render_calico_agenda_row(
                        ev,
                        b_start,
                        b_end,
                        day,
                        d_idx * 200 + 100 + i,
                        true,
                        false,
                        txt,
                        pal,
                        cx,
                    ));
                }
            }
        }

        // 活跃定时日程流 + 空闲间隙自动标注（>= 30m）
        let mut prev_end: Option<u16> = None;
        for (i, (ev, b_start, b_end)) in active_events.into_iter().enumerate() {
            if let Some(pe) = prev_end {
                let gap = b_start.saturating_sub(pe);
                if gap >= 30 {
                    let gap_start = pe;
                    let gap_end = (pe + 60).min(b_start);
                    rows.push(
                        div()
                            .id(("ag-gap", d_idx * 100 + i))
                            .py(px(3.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(pal.bg_hover))
                            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                                this.open_new_event(
                                    day,
                                    gap_start,
                                    gap_end,
                                    Some(click.position()),
                                    window,
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(pal.text_muted.alpha(0.75))
                                    .child(UiText::free_gap_label(lang, gap)),
                            )
                            .into_any_element(),
                    );
                }
            }
            let is_up_next = is_today && today_up_next_id == Some(ev.id.as_str());
            prev_end = Some(prev_end.map_or(b_end, |m| m.max(b_end)));
            rows.push(self.render_calico_agenda_row(
                ev,
                b_start,
                b_end,
                day,
                d_idx * 200 + i,
                false,
                is_up_next,
                txt,
                pal,
                cx,
            ));
        }

        let is_empty = allday.is_empty() && rows.is_empty();

        v_flex()
            .gap_1p5()
            // Calico 极简日期分节头：`12/22  周二`
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .text_base()
                                    .font_bold()
                                    .text_color(if is_today {
                                        pal.today_badge_bg
                                    } else {
                                        pal.text_primary
                                    })
                                    .child(format!("{:02}/{:02}", day.month(), day.day())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(pal.text_muted)
                                    .child(weekday_long(day, lang)),
                            )
                            .when(show_lunar, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(pal.text_muted)
                                        .child(lunar_short_label(day, lang)),
                                )
                            })
                            .when(is_today, |el| {
                                el.child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.0))
                                        .rounded(px(999.0))
                                        .bg(pal.today_badge_bg.alpha(0.14))
                                        .text_size(px(10.5))
                                        .font_semibold()
                                        .text_color(pal.today_badge_bg)
                                        .child(txt.today),
                                )
                            }),
                    )
                    .child(
                        Button::new(("agenda-add", d_idx))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Plus)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_new_event(day, 10 * 60, 11 * 60, None, window, cx);
                            })),
                    ),
            )
            .when(is_empty, |el| {
                el.child(
                    div()
                        .py_2()
                        .text_xs()
                        .text_color(pal.text_muted)
                        .child(txt.agenda_empty),
                )
            })
            .children(rows)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_calico_agenda_row(
        &self,
        event: CalendarEvent,
        block_start: u16,
        block_end: u16,
        day: NaiveDate,
        uid: usize,
        faded: bool,
        is_up_next: bool,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let cc = pal.card(event.color, dark);
        let id_peek = event.id.clone();
        let id_chk = event.id.clone();
        let id_rc = event.id.clone();
        let is_todo = event.todo_id.is_some();
        let is_done = event.completed;
        let is_striped = event.striped;
        let is_peeked = self
            .agenda_peek
            .as_ref()
            .is_some_and(|(pid, pday)| pid == &event.id && *pday == day);

        h_flex()
            .id(("ag-ev", uid))
            .relative()
            .overflow_hidden()
            .w_full()
            .px_2p5()
            .py_2()
            .rounded(px(self.prefs.card_radius(10.0)))
            .bg(if is_peeked {
                pal.bg_pill
            } else if is_striped {
                cc.bg.alpha(if dark { 0.30 } else { 0.36 })
            } else {
                gpui::transparent_black()
            })
            .when(is_striped, |el| {
                el.child(paint_diagonal_card_stripes(
                    cc.bar.alpha(if dark { 0.20 } else { 0.13 }),
                ))
            })
            .hover(|s| s.bg(pal.bg_hover))
            .cursor_pointer()
            .items_center()
            .gap_3()
            .opacity(if faded { 0.55 } else { 1.0 })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_agenda_peek(id_peek.clone(), day, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.handle_event_right_click(&id_rc, Some(day), ev.position, window, cx);
                }),
            )
            // 左侧竖排起止时间（52px，上方可挂 Up Next 珊瑚红小标）
            .child(
                v_flex()
                    .w(px(48.0))
                    .flex_shrink_0()
                    .items_end()
                    .gap(px(1.5))
                    .when(is_up_next, |el| {
                        el.child(
                            div()
                                .px_1()
                                .py(px(0.5))
                                .rounded(px(4.0))
                                .bg(pal.now_red)
                                .text_size(px(9.0))
                                .font_bold()
                                .text_color(gpui::white())
                                .child(txt.agenda_up_next),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_secondary)
                            .child(format_minutes(block_start)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.text_muted)
                            .child(format_minutes(block_end)),
                    ),
            )
            // 3.5px 竖向日历色条
            .child(
                div()
                    .w(px(3.5))
                    .h(px(34.0))
                    .rounded(px(self.prefs.card_radius(999.0)))
                    .flex_shrink_0()
                    .bg(cc.bar),
            )
            // 标题与可选 Todo 勾选圈
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .when(is_todo, |el| {
                                el.child(
                                    div()
                                        .id(("ag-chk", uid))
                                        .w(px(15.0))
                                        .h(px(15.0))
                                        .rounded(px(999.0))
                                        .border_1()
                                        .border_color(cc.bar)
                                        .bg(if is_done {
                                            cc.bar
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_event_completed(&id_chk, cx);
                                        }))
                                        .when(is_done, |c| {
                                            c.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(9.0))
                                                    .text_color(gpui::white()),
                                            )
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(pal.text_primary)
                                    .truncate()
                                    .when(is_done, |s| s.line_through())
                                    .child(event.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.text_muted)
                            .flex_shrink_0()
                            .child(format_duration_short(
                                block_end.saturating_sub(block_start).max(15),
                            )),
                    ),
            )
            .into_any_element()
    }

    /// Calico 议程非侵入式速览面板：内嵌局部迷你时间轴上下文切片 + 双列属性方卡（复用 `glide` 级联入场）。
    fn render_agenda_peek_panel(
        &self,
        peeked: Option<&(CalendarEvent, NaiveDate)>,
        visible_events: &[CalendarEvent],
        width: f32,
        peek_elapsed: Option<f32>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let reduce = cx.reduce_motion();
        let (p0_y, p0_o) = cascade_in(peek_elapsed, 0, 0.032, 6.0, reduce);
        let (p1_y, p1_o) = cascade_in(peek_elapsed, 1, 0.032, 6.0, reduce);
        let (p2_y, p2_o) = cascade_in(peek_elapsed, 2, 0.032, 6.0, reduce);

        div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(if is_glass {
                g.drawer_bg
            } else {
                pal.bg_sidebar
            })
            .border_l_1()
            .border_color(if is_glass { g.border } else { pal.border })
            .when_some(peeked, |el, (event, day)| {
                let cc = pal.card(event.color, dark);
                let occ_day = *day;
                let id_edit = event.id.clone();
                let id_del = event.id.clone();
                let eff_end = event.effective_end_min();
                let day_end_h = self.prefs.clamped_day_end_hour() as u16;
                let day_end_mins = self.prefs.day_end_mins();

                // 局部上下文时间轴：围绕当前事件前后各留 1 小时（至少 3 小时视窗）
                let win_start_h = (event.start_min / 60)
                    .saturating_sub(1)
                    .min(day_end_h.saturating_sub(3));
                let win_end_h = ((eff_end + 59) / 60 + 1)
                    .max(win_start_h + 3)
                    .min(day_end_h);
                let span_mins = ((win_end_h - win_start_h) * 60).max(60) as f32;
                let mini_h = 148.0_f32;
                let day_neighbors: Vec<(CalendarEvent, u16, u16)> =
                    layout_day_timed_ext(visible_events, *day, self.prefs.focus_mask, day_end_mins)
                        .into_iter()
                        .filter_map(|b| match b.kind {
                            GridBlockKind::Event { event: e } => Some((e, b.start_min, b.end_min)),
                            GridBlockKind::Cluster { .. } => None,
                        })
                        .collect();

                el.child(
                    v_flex()
                        .w(px(324.0))
                        .h_full()
                        .p_4()
                        .gap_4()
                        // 顶部：色条 + 标题 + 关闭圆钮
                        .child(
                            h_flex()
                                .relative()
                                .top(px(p0_y))
                                .opacity(p0_o)
                                .items_start()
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
                                                .w(px(4.0))
                                                .h(px(22.0))
                                                .rounded(px(self.prefs.card_radius(999.0)))
                                                .flex_shrink_0()
                                                .bg(cc.bar),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_base()
                                                .font_bold()
                                                .text_color(pal.text_primary)
                                                .child(event.title.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("close-agenda-peek")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(999.0))
                                        .bg(pal.bg_pill)
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.agenda_peek = None;
                                            cx.notify();
                                        }))
                                        .child(
                                            Icon::new(IconName::X)
                                                .size(px(13.0))
                                                .text_color(pal.text_secondary),
                                        ),
                                ),
                        )
                        // 大号起止时间
                        .child(
                            h_flex()
                                .relative()
                                .top(px(p1_y))
                                .opacity(p1_o)
                                .items_center()
                                .justify_between()
                                .px_1()
                                .child(
                                    v_flex()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(pal.text_muted)
                                                .child(format!(
                                                    "{}/{} {}",
                                                    day.month(),
                                                    day.day(),
                                                    weekday_short(*day, lang)
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(22.0))
                                                .font_bold()
                                                .text_color(pal.text_primary)
                                                .child(if event.all_day {
                                                    txt.all_day.to_string()
                                                } else {
                                                    format_minutes(event.start_min)
                                                }),
                                        ),
                                )
                                .when(!event.all_day, |r| {
                                    r.child(
                                        Icon::new(IconName::ChevronRight)
                                            .size(px(14.0))
                                            .text_color(pal.text_muted),
                                    )
                                    .child(
                                        v_flex().items_end().child(
                                            div()
                                                .text_xs()
                                                .text_color(pal.text_muted)
                                                .child(format_duration_short(
                                                    event.duration_mins(),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(22.0))
                                                .font_bold()
                                                .text_color(pal.text_primary)
                                                .child(format_minutes(eff_end)),
                                        ),
                                    )
                                }),
                        )
                        // Calico 内嵌局部上下文迷你时间轴（仅定时日程显示）
                        .when(!event.all_day, |el| {
                            let win_start_m = win_start_h * 60;
                            let win_end_m = win_end_h * 60;
                            el.child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(mini_h))
                                    .rounded(px(14.0))
                                    .bg(pal.bg_window)
                                    .border_1()
                                    .border_color(pal.border)
                                    .overflow_hidden()
                                    .p_2()
                                    .child(
                                        div()
                                            .relative()
                                            .size_full()
                                            // 小时刻度线
                                            .children((win_start_h..=win_end_h).map(|h| {
                                                let y = ((h - win_start_h) as f32 * 60.0
                                                    / span_mins)
                                                    * (mini_h - 18.0);
                                                let h_label = if h == 24 {
                                                    "0:00".to_string()
                                                } else if h > 24 {
                                                    format!("+{}:00", h - 24)
                                                } else {
                                                    format!("{h}:00")
                                                };
                                                h_flex()
                                                    .absolute()
                                                    .top(px(y))
                                                    .left_0()
                                                    .right_0()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        div()
                                                            .w(px(30.0))
                                                            .text_size(px(9.5))
                                                            .text_color(pal.text_muted)
                                                            .child(h_label),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .h(px(1.0))
                                                            .bg(pal.grid_line),
                                                    )
                                            }))
                                            // 当日邻近日程 + 当前高亮焦点块
                                            .children(day_neighbors.into_iter().filter_map(
                                                |(ne, nb_start, nb_end)| {
                                                    if nb_end <= win_start_m
                                                        || nb_start >= win_end_m
                                                    {
                                                        return None;
                                                    }
                                                    let cs = nb_start.max(win_start_m);
                                                    let ce = nb_end.min(win_end_m);
                                                    let top_y = ((cs - win_start_m) as f32
                                                        / span_mins)
                                                        * (mini_h - 18.0)
                                                        + 5.0;
                                                    let h = (((ce - cs) as f32 / span_mins)
                                                        * (mini_h - 18.0))
                                                        .max(18.0);
                                                    let is_self = ne.id == event.id;
                                                    let ne_style = self
                                                        .prefs
                                                        .card_style
                                                        .resolve_for(ne.solid_accent);
                                                    let ncc =
                                                        pal.card_styled(ne.color, dark, ne_style);
                                                    let (pill_bg, pill_fg, _) = pal
                                                        .liquid_pill_colors(
                                                            ne.color, dark, ne_style,
                                                        );
                                                    Some(
                                                        div()
                                                            .absolute()
                                                            .top(px(top_y))
                                                            .left(px(36.0))
                                                            .right(px(4.0))
                                                            .h(px(h))
                                                            .px_2()
                                                            .rounded(px(self
                                                                .prefs
                                                                .card_radius(6.0)))
                                                            .bg(if is_self {
                                                                pill_bg
                                                            } else {
                                                                ncc.bg.alpha(0.75)
                                                            })
                                                            .flex()
                                                            .items_center()
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.5))
                                                                    .font_semibold()
                                                                    .text_color(if is_self {
                                                                        pill_fg
                                                                    } else {
                                                                        ncc.title.alpha(0.75)
                                                                    })
                                                                    .truncate()
                                                                    .child(ne.title),
                                                            ),
                                                    )
                                                },
                                            )),
                                    ),
                            )
                        })
                        // Calico 双列 Bento 小方卡（分类 / 重复）
                        .child(
                            h_flex()
                                .relative()
                                .top(px(p2_y))
                                .opacity(p2_o)
                                .gap_2p5()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .p_2p5()
                                        .rounded(px(12.0))
                                        .bg(pal.bg_window)
                                        .border_1()
                                        .border_color(pal.border)
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .w(px(10.0))
                                                .h(px(10.0))
                                                .rounded(px(999.0))
                                                .bg(cc.bar),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(pal.text_primary)
                                                .truncate()
                                                .child(event.color.label_for(lang)),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .p_2p5()
                                        .rounded(px(12.0))
                                        .bg(pal.bg_window)
                                        .border_1()
                                        .border_color(pal.border)
                                        .gap_1p5()
                                        .child(
                                            Icon::new(IconName::Repeat2)
                                                .size(px(12.0))
                                                .text_color(pal.text_muted),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(pal.text_primary)
                                                .truncate()
                                                .child(event.recurrence_summary(lang)),
                                        ),
                                ),
                        )
                        // 备注摘要
                        .when(!event.notes.is_empty(), |el| {
                            el.child(
                                div()
                                    .p_2p5()
                                    .rounded(px(12.0))
                                    .bg(pal.bg_window)
                                    .border_1()
                                    .border_color(pal.border)
                                    .text_xs()
                                    .text_color(pal.text_secondary)
                                    .child(event.notes.clone()),
                            )
                        })
                        // 底部操作圆钮（编辑 / 删除）
                        .child(
                            h_flex()
                                .mt_auto()
                                .gap_2()
                                .child(
                                    div()
                                        .id("peek-edit")
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(999.0))
                                        .bg(pal.bg_window)
                                        .border_1()
                                        .border_color(pal.border)
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_click(cx.listener(
                                            move |this, ev: &ClickEvent, window, cx| {
                                                this.open_edit_event_on(
                                                    &id_edit,
                                                    Some(occ_day),
                                                    Some(ev.position()),
                                                    window,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .child(
                                            Icon::new(IconName::Pencil)
                                                .size(px(13.0))
                                                .text_color(pal.text_primary),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("peek-delete")
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(999.0))
                                        .bg(pal.bg_window)
                                        .border_1()
                                        .border_color(pal.border)
                                        .hover(|s| s.bg(pal.now_red.alpha(0.14)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.delete_event_on(&id_del, Some(occ_day), window, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Trash)
                                                .size(px(13.0))
                                                .text_color(pal.now_red),
                                        ),
                                ),
                        ),
                )
            })
            .into_any_element()
    }
}

use chrono::{Datelike, NaiveDate};
use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative,
};
use gpui_component::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::layout::{
    AllDaySpan, GridBlockKind, PlacedGridBlock, compute_drag_create_range, layout_all_day,
    layout_day_timed, snap_minutes, y_to_exact_minutes,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    CalendarColor, CardStyle, format_duration_short, format_minutes, weekday_short,
};
use day0_core::nlp::SlotCandidate;

use crate::assets::infer_event_icon;
use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, TIME_GUTTER_W};
use crate::ui::drag::{DragKind, DragSession};
use crate::ui::i18n::UiText;
use crate::ui::nl_composer::{NlMode, candidate_tier_colors};

impl Day0App {
    pub(crate) fn render_calendar_grid(
        &self,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let days = self.visible_days();
        let day_count = days.len().max(1);
        let visible_events = self.visible_events();
        let (all_day_spans, lane_count) = layout_all_day(&visible_events, &days);
        let all_day_h = (lane_count.max(1) as f32) * 26.0 + 10.0;
        let hour_h = self.prefs.hour_height;
        let total_grid_h = hour_h * 24.0;
        let now_top = (self.now_mins as f32 / 60.0) * hour_h;

        let target_highlight = self.drag.as_ref().and_then(DragSession::target_day_highlight);
        let dragged_id = self
            .drag
            .as_ref()
            .and_then(DragSession::dragged_event_id)
            .map(str::to_string);
        let active_ruler = self.drag.as_ref().and_then(DragSession::active_time_ruler);
        let allday_preview = self.active_allday_preview(&days);

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let show_lunar = self.prefs.show_lunar;
        let header_h = if show_lunar { 46.0 } else { 36.0 };
        let picking = self.nl_mode == NlMode::Picking;
        let hover_checklist = if picking {
            self.render_nl_hover_checklist(&days, hour_h, pal)
        } else {
            None
        };

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            // 1. 星期与日期列头（拖拽跨天时目标列头柔和亮起，可选显示极淡农历）
            .child(
                h_flex()
                    .w_full()
                    .h(px(header_h))
                    .items_center()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .child(div().w(px(TIME_GUTTER_W)).flex_shrink_0())
                    .child(h_flex().flex_1().h_full().children(days.iter().enumerate().map(
                        |(idx, &day)| {
                            let is_today = day == self.today;
                            let is_selected = day == self.selected_date && !is_today;
                            let is_drag_target = target_highlight == Some(day);
                            let lunar_str = if show_lunar {
                                Some(lunar_short_label(day, lang))
                            } else {
                                None
                            };
                            div()
                                .id(("day-header", idx))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(1.0))
                                .cursor_pointer()
                                .bg(if is_drag_target {
                                    pal.today_badge_bg.alpha(0.11)
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|s| s.bg(pal.bg_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected_date = day;
                                    cx.notify();
                                }))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .w(px(23.0))
                                                .h(px(23.0))
                                                .rounded(px(999.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .bg(if is_today {
                                                    pal.today_badge_bg
                                                } else if is_drag_target {
                                                    pal.today_badge_bg.alpha(0.24)
                                                } else if is_selected {
                                                    pal.bg_pill
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(if is_today {
                                                    pal.today_badge_fg
                                                } else if is_drag_target {
                                                    pal.today_badge_bg
                                                } else {
                                                    pal.text_primary
                                                })
                                                .child(format!("{}", day.day())),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if is_today || is_drag_target {
                                                    pal.today_badge_bg
                                                } else {
                                                    pal.text_secondary
                                                })
                                                .child(weekday_short(day, lang)),
                                        ),
                                )
                                .when_some(lunar_str, |el, l| {
                                    el.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(pal.text_muted)
                                            .child(l),
                                    )
                                })
                        },
                    ))),
            )
            // 2. 跨天全天通栏区（All Day：支持左右拖拽换日 + 右边缘拉伸跨天数）
            .child(
                h_flex()
                    .w_full()
                    .h(px(all_day_h))
                    .border_b_1()
                    .border_color(pal.border)
                    .bg(pal.bg_window)
                    .child(
                        div()
                            .w(px(TIME_GUTTER_W))
                            .flex_shrink_0()
                            .h_full()
                            .pr_2()
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_xs()
                            .text_color(pal.text_muted)
                            .child(txt.all_day),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .child(self.allday_bounds.overlay())
                            .child(h_flex().size_full().children((0..day_count).map(|i| {
                                let is_target = target_highlight == Some(days[i]);
                                div()
                                    .flex_1()
                                    .h_full()
                                    .bg(if is_target {
                                        pal.today_badge_bg.alpha(0.05)
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .when(i > 0, |el| el.border_l_1().border_color(pal.grid_line))
                            })))
                            .when(picking, |el| el.opacity(0.42))
                            .children({
                                let mut pills: Vec<AnyElement> =
                                    Vec::with_capacity(all_day_spans.len());
                                for (idx, span) in all_day_spans.into_iter().enumerate() {
                                    let is_ghost = dragged_id.as_deref() == Some(span.event_id.as_str());
                                    pills.push(self.render_all_day_pill(
                                        span,
                                        day_count,
                                        idx,
                                        is_ghost,
                                        pal,
                                        cx,
                                    ));
                                }
                                pills
                            })
                            .when_some(allday_preview, |el, preview| {
                                el.child(self.render_all_day_preview(preview, day_count, pal))
                            }),
                    ),
            )
            // 3. 可滚动 24 小时时间块主体网格（含视口边界追踪供边缘自动滚动）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.grid_viewport_bounds.overlay())
                    .child(
                        div()
                            .id("calendar-grid-scroll")
                            .size_full()
                            .track_scroll(&self.grid_scroll)
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(total_grid_h))
                                    .flex()
                                    // 左侧时间刻度轴 + 当前鲜红胶囊 + 拖拽期目标时刻标尺
                                    .child(self.render_time_gutter(
                                        hour_h,
                                        now_top,
                                        active_ruler,
                                        pal,
                                    ))
                                    // 多日列容器（采集内容区精确绝对坐标用于 1:1 像素映射）
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .h_full()
                                            .min_w_0()
                                            .flex()
                                            .child(self.grid_content_bounds.overlay())
                                            .children({
                                                let mut cols: Vec<AnyElement> =
                                                    Vec::with_capacity(days.len());
                                                for (col_idx, &day) in days.iter().enumerate() {
                                                    let placed = layout_day_timed(
                                                        &visible_events,
                                                        day,
                                                        self.prefs.focus_mask,
                                                    );
                                                    let is_today = day == self.today;
                                                    let is_drag_target =
                                                        target_highlight == Some(day);
                                                    cols.push(self.render_day_column(
                                                        day,
                                                        col_idx,
                                                        is_today,
                                                        is_drag_target,
                                                        hour_h,
                                                        now_top,
                                                        placed,
                                                        dragged_id.as_deref(),
                                                        pal,
                                                        cx,
                                                    ));
                                                }
                                                cols
                                            })
                                            // 自然语言候选时段悬停约束清单浮卡（置于列容器顶层，永不被相邻列裁切）
                                            .when_some(hover_checklist, |el, card| el.child(card)),
                                    ),
                            ),
                    ),
            )
    }

    fn render_time_gutter(
        &self,
        hour_h: f32,
        now_top: f32,
        active_ruler: Option<(u16, u16)>,
        pal: Day0Palette,
    ) -> impl IntoElement {
        div()
            .relative()
            .w(px(TIME_GUTTER_W))
            .h_full()
            .flex_shrink_0()
            .children((0..24).map(|h| {
                div()
                    .absolute()
                    .top(px(h as f32 * hour_h - 7.0))
                    .right(px(8.0))
                    .text_xs()
                    .text_color(pal.text_muted)
                    .when(h > 0, |el| el.child(format!("{h}:00")))
            }))
            // 鲜红色当前时刻胶囊（如 `15:43`）
            .child(
                div()
                    .absolute()
                    .top(px((now_top - 10.0).max(0.0)))
                    .left(px(4.0))
                    .right(px(4.0))
                    .h(px(20.0))
                    .rounded(px(999.0))
                    .bg(pal.now_red)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_bold()
                    .text_color(gpui::white())
                    .child(format_minutes(self.now_mins)),
            )
            // 拖拽/拉伸/新建期间，左侧时间轴实时亮起目标起止小标尺（对齐苹果日历手感）
            .when_some(active_ruler, |el, (start_m, end_m)| {
                let start_top = ((start_m as f32 / 60.0) * hour_h - 9.0).max(0.0);
                let end_top = ((end_m as f32 / 60.0) * hour_h - 9.0).max(start_top + 18.0);
                el.child(
                    div()
                        .absolute()
                        .top(px(start_top))
                        .left(px(5.0))
                        .right(px(5.0))
                        .h(px(18.0))
                        .rounded(px(5.0))
                        .bg(pal.text_primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .font_semibold()
                        .text_color(pal.bg_window)
                        .child(format_minutes(start_m)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(end_top))
                        .left(px(5.0))
                        .right(px(5.0))
                        .h(px(18.0))
                        .rounded(px(5.0))
                        .bg(pal.bg_pill)
                        .border_1()
                        .border_color(pal.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .font_medium()
                        .text_color(pal.text_primary)
                        .child(format_minutes(end_m)),
                )
            })
    }

    fn active_allday_preview(&self, days: &[NaiveDate]) -> Option<AllDaySpan> {
        let session = self.drag.as_ref().filter(|d| d.active)?;
        if days.is_empty() {
            return None;
        }
        let first = days[0];
        let last = days[days.len() - 1];
        let (ev, sd, ed) = match &session.kind {
            DragKind::MoveAllDay {
                event,
                target_start_date,
                target_end_date,
                ..
            } => (event, *target_start_date, *target_end_date),
            DragKind::ResizeAllDayRight {
                event,
                target_end_date,
            } => (event, event.start_date, *target_end_date),
            _ => return None,
        };
        let ed = ed.max(sd);
        if ed < first || sd > last {
            return None;
        }
        let c_start = sd.max(first);
        let c_end = ed.min(last);
        let col_start = (c_start - first).num_days().max(0) as usize;
        let col_end = (c_end - first).num_days().max(0) as usize;
        let total_days = ((ed - sd).num_days() + 1).max(1) as usize;
        Some(AllDaySpan {
            event_id: ev.id.clone(),
            title: ev.title.clone(),
            color: ev.color,
            col_start,
            col_span: col_end.saturating_sub(col_start) + 1,
            lane: 0,
            total_days,
            continues_left: sd < first,
            continues_right: ed > last,
        })
    }

    fn render_all_day_preview(
        &self,
        span: AllDaySpan,
        day_count: usize,
        pal: Day0Palette,
    ) -> AnyElement {
        let solid = self.prefs.card_style == CardStyle::Solid;
        let cc = pal.card_styled(span.color, self.prefs.dark_mode, self.prefs.card_style);
        let left_pct = span.col_start as f32 / day_count as f32;
        let width_pct = span.col_span as f32 / day_count as f32;
        div()
            .absolute()
            .top(px(4.0))
            .left(relative(left_pct))
            .w(relative(width_pct))
            .h(px(24.0))
            .px(px(3.0))
            .child(
                div()
                    .w_full()
                    .h_full()
                    .px_2()
                    .rounded(px(999.0))
                    .bg(cc.bg_hover)
                    .border_1()
                    .border_color(if solid { cc.title.alpha(0.55) } else { cc.bar })
                    .shadow_md()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(999.0))
                            .bg(if solid { cc.title.alpha(0.18) } else { cc.bar })
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(if solid { cc.title } else { gpui::white() })
                            .text_size(px(9.5))
                            .font_bold()
                            .child(format!("{}", span.total_days)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(cc.title)
                            .truncate()
                            .child(span.title),
                    ),
            )
            .into_any_element()
    }

    fn render_all_day_pill(
        &self,
        span: AllDaySpan,
        day_count: usize,
        idx: usize,
        is_ghost: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let solid = self.prefs.card_style == CardStyle::Solid;
        let cc = pal.card_styled(span.color, self.prefs.dark_mode, self.prefs.card_style);
        let auto_icon = if solid {
            infer_event_icon(&span.title)
        } else {
            None
        };
        let left_pct = span.col_start as f32 / day_count as f32;
        let width_pct = span.col_span as f32 / day_count as f32;
        let top = 5.0 + span.lane as f32 * 26.0;
        let event_id_move = span.event_id.clone();
        let event_id_resize = span.event_id.clone();

        div()
            .absolute()
            .top(px(top))
            .left(relative(left_pct))
            .w(relative(width_pct))
            .h(px(22.0))
            .px(px(3.0))
            .child(
                div()
                    .id(("allday-pill", idx))
                    .relative()
                    .w_full()
                    .h_full()
                    .pl_2()
                    .pr_3()
                    .rounded(px(999.0))
                    .bg(if is_ghost { cc.bg.alpha(0.32) } else { cc.bg })
                    .when(is_ghost, |el| {
                        el.border_1().border_color(if solid {
                            cc.title.alpha(0.45)
                        } else {
                            cc.bar.alpha(0.55)
                        })
                    })
                    .when(!is_ghost, |el| el.hover(|s| s.bg(cc.bg_hover)))
                    .cursor(CursorStyle::OpenHand)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.start_allday_move_drag(&event_id_move, ev, cx);
                        }),
                    )
                    .when_some(auto_icon, |el, ic| {
                        el.child(
                            Icon::new(ic)
                                .size(px(11.5))
                                .text_color(if is_ghost {
                                    cc.title.alpha(0.5)
                                } else {
                                    cc.title
                                }),
                        )
                    })
                    .when(auto_icon.is_none() || span.total_days > 1, |el| {
                        el.child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(999.0))
                                .when(solid, |d| d.bg(cc.title.alpha(0.15)))
                                .when(!solid, |d| d.border_1().border_color(cc.bar))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(cc.title)
                                .text_size(px(9.5))
                                .font_semibold()
                                .child(if span.total_days > 1 {
                                    format!("{}", span.total_days)
                                } else {
                                    "•".to_string()
                                }),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(if is_ghost {
                                cc.title.alpha(0.5)
                            } else {
                                cc.title
                            })
                            .truncate()
                            .child(span.title),
                    )
                    // 右边缘跨天数拉伸热区（8px，圆角贴合全天胶囊右端，悬停不露直角）
                    .child(
                        div()
                            .id(("allday-resize-r", idx))
                            .absolute()
                            .top_0()
                            .right_0()
                            .bottom_0()
                            .w(px(9.0))
                            .rounded_r(px(999.0))
                            .cursor(CursorStyle::ResizeLeftRight)
                            .hover(|s| {
                                s.bg(if solid {
                                    cc.title.alpha(0.16)
                                } else {
                                    cc.bar.alpha(0.28)
                                })
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.start_allday_resize_drag(&event_id_resize, ev, cx);
                                }),
                            ),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_day_column(
        &self,
        day: NaiveDate,
        col_idx: usize,
        is_today: bool,
        is_drag_target: bool,
        hour_h: f32,
        now_top: f32,
        placed: Vec<PlacedGridBlock>,
        dragged_id: Option<&str>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let preview_overlay = self.render_column_drag_preview(day, hour_h, pal);
        let picking = self.nl_mode == NlMode::Picking;
        let col_candidates: Vec<SlotCandidate> = if picking {
            self.nl_candidates
                .iter()
                .filter(|c| c.date == day)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let hovered_buffers = if picking {
            self.render_nl_column_buffers(day, hour_h, pal)
        } else {
            Vec::new()
        };

        div()
            .id(("day-col", col_idx))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(if is_drag_target {
                pal.today_badge_bg.alpha(0.03)
            } else {
                gpui::transparent_black()
            })
            .when(col_idx > 0, |el| {
                el.border_l_1().border_color(pal.grid_line)
            })
            // 苹果日历手感：空白处双击直接建 1 小时，按住拖拉自定义时长，单击仅选日期不弹误触窗
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    if this.nl_mode == NlMode::Picking {
                        return;
                    }
                    this.selected_date = day;
                    this.span_menu_open = false;
                    let content_bounds = this.grid_content_bounds.get();
                    let local_y = f32::from(ev.position.y - content_bounds.origin.y);
                    let fine = ev.modifiers.alt;
                    let step = if fine { 5 } else { 15 };
                    let exact = y_to_exact_minutes(local_y, this.prefs.hour_height);
                    let snapped = snap_minutes(exact, step);

                    if ev.click_count >= 2 {
                        let start = snapped.min(23 * 60);
                        let end = (start + 60).min(24 * 60);
                        this.open_new_event(day, start, end, Some(ev.position), window, cx);
                    } else {
                        // 关闭已打开的浮层并进入待命拖拉创建态（移动 >= 4px 才正式生长预览卡）
                        this.close_draft(window, cx);
                        this.begin_drag(
                            DragSession::new(
                                ev.position,
                                fine,
                                DragKind::CreateTimed {
                                    date: day,
                                    anchor_min: snapped,
                                    current_min: (snapped + 30).min(24 * 60),
                                },
                            ),
                            cx,
                        );
                    }
                }),
            )
            // 24 个轻盈小时分隔线
            .children((0..24).map(|h| {
                div()
                    .absolute()
                    .top(px(h as f32 * hour_h))
                    .left_0()
                    .right_0()
                    .h(px(hour_h))
                    .border_b_1()
                    .border_color(pal.grid_line)
            }))
            // 今日鲜红色当前时间横线（含左端小红点）
            .when(is_today, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(now_top - 1.0))
                        .left_0()
                        .right_0()
                        .h(px(2.0))
                        .bg(pal.now_red),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(now_top - 3.5))
                        .left(px(-3.5))
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(999.0))
                        .bg(pal.now_red),
                )
            })
            // 真实日程卡片 / 折叠汇总块
            .children({
                let mut els: Vec<AnyElement> = Vec::with_capacity(placed.len());
                for (b_idx, block) in placed.into_iter().enumerate() {
                    els.push(self.render_grid_block(
                        day,
                        block,
                        col_idx * 100 + b_idx,
                        hour_h,
                        dragged_id,
                        pal,
                        cx,
                    ));
                }
                els
            })
            // 悬浮实时预览卡（拖拽移动 / 顶底拉伸 / 拖拉新建 / Todo 落块）
            .when_some(preview_overlay, |el, preview| el.child(preview))
            // 自然语言候选落位态：悬停联动准备/收尾块预览 + 绿/黄/红候选时段块
            .children(hovered_buffers)
            .children(
                col_candidates
                    .into_iter()
                    .map(|cand| self.render_nl_candidate_block(cand, hour_h, pal, cx)),
            )
            .into_any_element()
    }

    fn render_column_drag_preview(
        &self,
        day: NaiveDate,
        hour_h: f32,
        pal: Day0Palette,
    ) -> Option<AnyElement> {
        let session = self.drag.as_ref().filter(|d| d.active)?;
        let (title, color, start_min, end_min): (String, CalendarColor, u16, u16) =
            match &session.kind {
                DragKind::MoveEvent {
                    event,
                    target_date,
                    target_start_min,
                    target_end_min,
                    ..
                } if *target_date == day => (
                    event.title.clone(),
                    event.color,
                    *target_start_min,
                    *target_end_min,
                ),
                DragKind::ResizeTop {
                    event,
                    display_date,
                    target_start_min,
                } if *display_date == day => (
                    event.title.clone(),
                    event.color,
                    *target_start_min,
                    event.end_min,
                ),
                DragKind::ResizeBottom {
                    event,
                    display_date,
                    target_end_min,
                } if *display_date == day => (
                    event.title.clone(),
                    event.color,
                    event.start_min,
                    *target_end_min,
                ),
                DragKind::CreateTimed {
                    date,
                    anchor_min,
                    current_min,
                } if *date == day => {
                    let txt = UiText::of(self.prefs.lang);
                    let (s, e) =
                        compute_drag_create_range(*anchor_min, *current_min, session.step_mins());
                    (txt.new_event.to_string(), CalendarColor::Amber, s, e)
                }
                DragKind::ScheduleTodo {
                    todo,
                    hover_slot: Some((slot_day, start_min)),
                } if *slot_day == day => (
                    todo.title.clone(),
                    todo.color,
                    *start_min,
                    (*start_min + 60).min(24 * 60),
                ),
                _ => return None,
            };

        let solid = self.prefs.card_style == CardStyle::Solid;
        let cc = pal.card_styled(color, self.prefs.dark_mode, self.prefs.card_style);
        let top = (start_min as f32 / 60.0) * hour_h + 1.0;
        let dur = end_min.saturating_sub(start_min).max(15);
        let height = ((dur as f32 / 60.0) * hour_h - 2.0).max(24.0);
        let compact = height < 38.0;
        let time_range = format!(
            "{} – {} · {}",
            format_minutes(start_min),
            format_minutes(end_min),
            format_duration_short(dur)
        );

        Some(
            div()
                .absolute()
                .top(px(top))
                .left(px(2.0))
                .right(px(2.0))
                .h(px(height))
                .rounded(px(7.0))
                .bg(cc.bg.alpha(0.95))
                .border_1()
                .border_color(if solid { cc.title.alpha(0.55) } else { cc.bar })
                .shadow_lg()
                .overflow_hidden()
                .flex()
                .when(!solid, |el| {
                    el.child(
                        div()
                            .h_full()
                            .py(px(3.0))
                            .pl(px(3.0))
                            .flex_shrink_0()
                            .child(div().w(px(3.5)).h_full().rounded(px(999.0)).bg(cc.bar)),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(7.0))
                        .py(px(if compact { 2.0 } else { 4.0 }))
                        .flex()
                        .flex_col()
                        .justify_start()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_semibold()
                                .text_color(cc.meta)
                                .truncate()
                                .child(time_range),
                        )
                        .when(!compact, |el| {
                            el.child(
                                div()
                                    .mt(px(1.5))
                                    .text_size(px(12.0))
                                    .font_bold()
                                    .text_color(cc.title)
                                    .truncate()
                                    .child(title),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_grid_block(
        &self,
        display_date: NaiveDate,
        block: PlacedGridBlock,
        uid: usize,
        hour_h: f32,
        dragged_id: Option<&str>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let top = (block.start_min as f32 / 60.0) * hour_h + 1.0;
        let raw_h = ((block.end_min.saturating_sub(block.start_min)).max(20) as f32 / 60.0)
            * hour_h
            - 2.5;
        let height = raw_h.max(22.0);
        let left_pct = block.sub_col as f32 / block.sub_cols.max(1) as f32;
        let width_pct = 1.0 / block.sub_cols.max(1) as f32;
        let compact = height < 36.0;
        let picking = self.nl_mode == NlMode::Picking;

        match block.kind {
            GridBlockKind::Event { event } => {
                // 候选落位态将已有日程自动褪色为中性柔和灰，让绿/黄/红候选时段视觉一目了然（复刻 `f_44`）
                if picking {
                    let muted_bg = if self.prefs.dark_mode {
                        gpui::rgb(0x23252d)
                    } else {
                        gpui::rgb(0xf1f2f5)
                    };
                    return div()
                        .absolute()
                        .top(px(top))
                        .left(relative(left_pct))
                        .w(relative(width_pct))
                        .h(px(height))
                        .px(px(2.5))
                        .child(
                            div()
                                .w_full()
                                .h_full()
                                .rounded(px(6.0))
                                .bg(muted_bg)
                                .px(px(7.0))
                                .py(px(if compact { 2.0 } else { 5.0 }))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(pal.text_muted)
                                        .truncate()
                                        .child(event.title),
                                ),
                        )
                        .into_any_element();
                }

                let solid = self.prefs.card_style == CardStyle::Solid;
                let cc = pal.card_styled(event.color, self.prefs.dark_mode, self.prefs.card_style);
                let is_ghost = dragged_id == Some(event.id.as_str());
                let is_editing = self
                    .draft
                    .as_ref()
                    .and_then(|d| d.id.as_deref())
                    == Some(event.id.as_str());
                let ev_for_move = event.clone();
                let ev_for_top = event.clone();
                let ev_for_bot = event.clone();
                let ev_id_chk = event.id.clone();
                let is_todo_block = event.todo_id.is_some();
                let is_done = event.completed;
                let recurring = event.recurrence.is_recurring();
                let time_label = if compact {
                    format_minutes(event.start_min)
                } else {
                    event.time_range_label()
                };

                // ── 样式二：纯色块（去左侧色条、高饱和饱满底色 + 深墨高对比文字、仅显标题 + 智能线条图标） ──
                if solid {
                    let auto_icon = if is_todo_block {
                        None
                    } else {
                        infer_event_icon(&event.title)
                    };
                    let fg = if is_ghost {
                        cc.title.alpha(0.45)
                    } else {
                        cc.title
                    };
                    return div()
                        .absolute()
                        .top(px(top))
                        .left(relative(left_pct))
                        .w(relative(width_pct))
                        .h(px(height))
                        .px(px(2.0))
                        .child(
                            div()
                                .id(("ev-block", uid))
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(6.0))
                                .bg(if is_ghost { cc.bg.alpha(0.32) } else { cc.bg })
                                .when(is_editing || is_ghost, |el| {
                                    el.border_1().border_color(cc.title.alpha(0.72))
                                })
                                .when(!is_ghost, |el| el.hover(|s| s.bg(cc.bg_hover)))
                                .cursor(CursorStyle::OpenHand)
                                .overflow_hidden()
                                .px(px(7.5))
                                .py(px(if compact { 2.5 } else { 5.5 }))
                                .flex()
                                .when(compact, |el| el.items_center())
                                .when(!compact, |el| el.items_start())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.start_event_move_drag(
                                            ev_for_move.clone(),
                                            display_date,
                                            ev,
                                            cx,
                                        );
                                    }),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .when(compact, |r| r.items_center())
                                        .when(!compact, |r| r.items_start())
                                        .gap(px(5.0))
                                        .when(is_todo_block, |t| {
                                            t.child(
                                                div()
                                                    .id(("ev-chk", uid))
                                                    .when(!compact, |d| d.mt(px(1.5)))
                                                    .w(px(13.0))
                                                    .h(px(13.0))
                                                    .rounded(px(999.0))
                                                    .border_1()
                                                    .border_color(cc.title.alpha(0.75))
                                                    .bg(if is_done {
                                                        cc.title
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, _, cx| cx.stop_propagation(),
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.toggle_event_completed(
                                                                &ev_id_chk, cx,
                                                            );
                                                        },
                                                    ))
                                                    .when(is_done, |c| {
                                                        c.child(
                                                            Icon::new(IconName::Check)
                                                                .size(px(9.0))
                                                                .text_color(cc.bg),
                                                        )
                                                    }),
                                            )
                                        })
                                        .when_some(auto_icon, |el, ic| {
                                            el.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .when(!compact, |d| d.mt(px(1.5)))
                                                    .child(
                                                        Icon::new(ic)
                                                            .size(px(12.5))
                                                            .text_color(fg),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(12.0))
                                                .font_semibold()
                                                .line_height(px(15.5))
                                                .text_color(fg)
                                                .when(compact, |t| t.truncate())
                                                .when(is_done, |t| t.line_through())
                                                .child(event.title.clone()),
                                        )
                                        .when(recurring, |r| {
                                            r.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .when(!compact, |d| d.mt(px(2.0)))
                                                    .child(
                                                        Icon::new(IconName::Repeat2)
                                                            .size(px(10.5))
                                                            .text_color(cc.meta.alpha(0.75)),
                                                    ),
                                            )
                                        }),
                                )
                                // 静置隐藏的顶/底拉伸热区（保持纯色块利落平整，悬停即现可拖拉伸）
                                .when(!is_ghost, |el| {
                                    el.child(
                                        div()
                                            .id(("ev-res-top", uid))
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(5.0))
                                            .rounded_t(px(6.0))
                                            .cursor(CursorStyle::ResizeUpDown)
                                            .hover(|s| s.bg(cc.title.alpha(0.12)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.start_event_resize_top(
                                                            ev_for_top.clone(),
                                                            display_date,
                                                            ev,
                                                            cx,
                                                        );
                                                    },
                                                ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(("ev-res-bot", uid))
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(7.0))
                                            .rounded_b(px(6.0))
                                            .cursor(CursorStyle::ResizeUpDown)
                                            .hover(|s| s.bg(cc.title.alpha(0.14)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.start_event_resize_bottom(
                                                            ev_for_bot.clone(),
                                                            display_date,
                                                            ev,
                                                            cx,
                                                        );
                                                    },
                                                ),
                                            ),
                                    )
                                }),
                        )
                        .into_any_element();
                }

                div()
                    .absolute()
                    .top(px(top))
                    .left(relative(left_pct))
                    .w(relative(width_pct))
                    .h(px(height))
                    .px(px(2.5))
                    .child(
                        div()
                            .id(("ev-block", uid))
                            .relative()
                            .w_full()
                            .h_full()
                            .rounded(px(6.0))
                            .bg(if is_ghost { cc.bg.alpha(0.30) } else { cc.bg })
                            .border_1()
                            .border_color(if is_editing || is_ghost {
                                cc.bar
                            } else {
                                cc.border.alpha(0.55)
                            })
                            .when(!is_ghost, |el| el.hover(|s| s.bg(cc.bg_hover)))
                            .cursor(CursorStyle::OpenHand)
                            .overflow_hidden()
                            .flex()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.start_event_move_drag(
                                        ev_for_move.clone(),
                                        display_date,
                                        ev,
                                        cx,
                                    );
                                }),
                            )
                            // 左侧内嵌圆角胶囊色条（对齐参考图与苹果日历，彻底避免 GPUI 子块撑出卡片圆角）
                            .child(
                                div()
                                    .h_full()
                                    .py(px(3.0))
                                    .pl(px(3.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .w(px(3.0))
                                            .h_full()
                                            .rounded(px(999.0))
                                            .bg(if is_ghost { cc.bar.alpha(0.45) } else { cc.bar }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(6.0))
                                    .py(px(if compact { 2.0 } else { 4.0 }))
                                    .flex()
                                    .flex_col()
                                    .justify_start()
                                    .when(compact, |el| {
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(if is_ghost {
                                                            cc.meta.alpha(0.5)
                                                        } else {
                                                            cc.meta
                                                        })
                                                        .flex_shrink_0()
                                                        .child(time_label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(11.5))
                                                        .font_semibold()
                                                        .text_color(if is_ghost {
                                                            cc.title.alpha(0.5)
                                                        } else {
                                                            cc.title
                                                        })
                                                        .truncate()
                                                        .when(is_done, |t| t.line_through())
                                                        .child(event.title.clone()),
                                                )
                                                .when(recurring, |r| {
                                                    r.child(
                                                        Icon::new(IconName::Repeat2)
                                                            .size(px(11.0))
                                                            .text_color(cc.meta),
                                                    )
                                                }),
                                        )
                                    })
                                    .when(!compact, |el| {
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_medium()
                                                        .text_color(if is_ghost {
                                                            cc.meta.alpha(0.5)
                                                        } else {
                                                            cc.meta
                                                        })
                                                        .truncate()
                                                        .child(time_label.clone()),
                                                )
                                                .when(recurring, |r| {
                                                    r.child(
                                                        Icon::new(IconName::Repeat2)
                                                            .size(px(11.0))
                                                            .text_color(cc.meta),
                                                    )
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .mt(px(1.5))
                                                .items_start()
                                                .gap_1()
                                                .when(is_todo_block, |t| {
                                                    t.child(
                                                        div()
                                                            .id(("ev-chk", uid))
                                                            .mt(px(2.0))
                                                            .w(px(13.0))
                                                            .h(px(13.0))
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
                                                            .cursor_pointer()
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| cx.stop_propagation(),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.toggle_event_completed(
                                                                        &ev_id_chk, cx,
                                                                    );
                                                                },
                                                            ))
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
                                                        .text_size(px(12.0))
                                                        .font_semibold()
                                                        .line_height(px(15.5))
                                                        .text_color(if is_ghost {
                                                            cc.title.alpha(0.5)
                                                        } else {
                                                            cc.title
                                                        })
                                                        .when(is_done, |s| s.line_through())
                                                        .child(event.title.clone()),
                                                ),
                                        )
                                    }),
                            )
                            // 顶边 5px 隐形拉伸热区（圆角内缩贴合卡片顶部，悬停不露直角）
                            .when(!is_ghost, |el| {
                                el.child(
                                    div()
                                        .id(("ev-res-top", uid))
                                        .absolute()
                                        .top_0()
                                        .left(px(6.0))
                                        .right(px(2.0))
                                        .h(px(5.0))
                                        .rounded_t(px(6.0))
                                        .cursor(CursorStyle::ResizeUpDown)
                                        .hover(|s| s.bg(cc.bar.alpha(0.22)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.start_event_resize_top(
                                                    ev_for_top.clone(),
                                                    display_date,
                                                    ev,
                                                    cx,
                                                );
                                            }),
                                        ),
                                )
                                // 底边 7px 拉伸热区（圆角内缩贴合卡片底部，悬停不露直角）
                                .child(
                                    div()
                                        .id(("ev-res-bot", uid))
                                        .absolute()
                                        .bottom_0()
                                        .left(px(6.0))
                                        .right(px(2.0))
                                        .h(px(7.0))
                                        .rounded_b(px(6.0))
                                        .cursor(CursorStyle::ResizeUpDown)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(cc.bar.alpha(0.24)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.start_event_resize_bottom(
                                                    ev_for_bot.clone(),
                                                    display_date,
                                                    ev,
                                                    cx,
                                                );
                                            }),
                                        )
                                        .child(
                                            div()
                                                .w(px(22.0))
                                                .h(px(2.0))
                                                .rounded(px(999.0))
                                                .bg(cc.bar.alpha(0.45)),
                                        ),
                                )
                            }),
                    )
                    .into_any_element()
            }
            GridBlockKind::Cluster { count } => {
                let cc = pal.card(CalendarColor::Slate, self.prefs.dark_mode);
                let dur = block.end_min.saturating_sub(block.start_min);
                div()
                    .absolute()
                    .top(px(top))
                    .left(relative(left_pct))
                    .w(relative(width_pct))
                    .h(px(height))
                    .px(px(2.5))
                    .child(
                        div()
                            .id(("cluster-block", uid))
                            .w_full()
                            .h_full()
                            .rounded(px(6.0))
                            .bg(cc.bg)
                            .border_1()
                            .border_color(cc.border)
                            .hover(|s| s.bg(cc.bg_hover))
                            .cursor_pointer()
                            .p_2()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.prefs.focus_mask = false;
                                this.store.save_prefs(&this.prefs);
                                this.flash_hint(
                                    UiText::of(this.prefs.lang).hint_expanded_all,
                                    cx,
                                );
                            }))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cc.title)
                                            .child(UiText::cluster_count_label(
                                                self.prefs.lang,
                                                count,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py(px(1.0))
                                            .rounded(px(999.0))
                                            .bg(pal.bg_window.alpha(0.65))
                                            .text_size(px(10.0))
                                            .font_medium()
                                            .text_color(cc.meta)
                                            .child(format_duration_short(dur)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(cc.meta)
                                    .child(format!(
                                        "{} – {}",
                                        format_minutes(block.start_min),
                                        format_minutes(block.end_min)
                                    )),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    /// 渲染候选落位态中单个绿 / 黄 / 红候选时段块（悬停亮边框并触发准备/收尾块与约束清单，单击落位创建）。
    fn render_nl_candidate_block(
        &self,
        cand: SlotCandidate,
        hour_h: f32,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let (fill_col, fg_col) = candidate_tier_colors(cand.tier, dark);
        let is_hovered = self.nl_hover_candidate == Some(cand.id);
        let cand_id = cand.id;
        let top = (cand.start_min as f32 / 60.0) * hour_h + 1.0;
        let dur = cand.end_min.saturating_sub(cand.start_min).max(20);
        let height = ((dur as f32 / 60.0) * hour_h - 2.0).max(24.0);
        let time_str = format!(
            "{}–{}",
            format_minutes(cand.start_min),
            format_minutes(cand.end_min)
        );
        let title = self.nl_spec.title.clone();

        div()
            .absolute()
            .top(px(top))
            .left(px(3.0))
            .right(px(3.0))
            .h(px(height))
            .child(
                div()
                    .id(("nl-cand", cand_id))
                    .w_full()
                    .h_full()
                    .px(px(8.0))
                    .py(px(if height < 34.0 { 2.0 } else { 5.0 }))
                    .rounded(px(7.0))
                    .bg(fill_col)
                    .border_2()
                    .border_color(if is_hovered {
                        pal.text_primary
                    } else {
                        gpui::transparent_black()
                    })
                    .when(is_hovered, |el| el.shadow_md())
                    .cursor_pointer()
                    .occlude()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_start()
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.nl_hover_candidate != Some(cand_id) {
                            this.nl_hover_candidate = Some(cand_id);
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.commit_nl_candidate(cand_id, window, cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(fg_col)
                            .truncate()
                            .child(time_str),
                    )
                    .when(height >= 44.0 && !title.is_empty(), |el| {
                        el.child(
                            div()
                                .mt(px(1.5))
                                .text_size(px(11.0))
                                .font_medium()
                                .text_color(fg_col.alpha(0.82))
                                .truncate()
                                .child(title),
                        )
                    }),
            )
            .into_any_element()
    }

    /// 渲染当前悬停候选块联动生成的会前准备块与会后收尾块柔和绿预览（支持跨过中间日程智能插空）。
    fn render_nl_column_buffers(
        &self,
        day: NaiveDate,
        hour_h: f32,
        _pal: Day0Palette,
    ) -> Vec<AnyElement> {
        let Some(hid) = self.nl_hover_candidate else {
            return Vec::new();
        };
        let Some(cand) = self.nl_candidates.iter().find(|c| c.id == hid) else {
            return Vec::new();
        };
        if cand.date != day {
            return Vec::new();
        }
        let dark = self.prefs.dark_mode;
        let txt = UiText::of(self.prefs.lang);
        let base_title = if self.nl_spec.title.is_empty() {
            txt.new_event
        } else {
            self.nl_spec.title.as_str()
        };
        let buf_bg: gpui::Hsla = if dark {
            gpui::Hsla::from(gpui::rgb(0x14532d)).alpha(0.78)
        } else {
            gpui::rgb(0xbbf7d0).into()
        };
        let buf_fg: gpui::Hsla = if dark {
            gpui::rgb(0xdcfce7).into()
        } else {
            gpui::rgb(0x14532d).into()
        };

        let mut out = Vec::new();
        let slots: [(Option<(u16, u16)>, &str); 2] = [
            (cand.prep_slot, txt.nl_prep_suffix),
            (cand.followup_slot, txt.nl_followup_suffix),
        ];
        for (slot_opt, suffix) in slots {
            if let Some((s, e)) = slot_opt {
                let top = (s as f32 / 60.0) * hour_h + 1.0;
                let dur = e.saturating_sub(s).max(15);
                let h = ((dur as f32 / 60.0) * hour_h - 2.0).max(20.0);
                out.push(
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(3.0))
                        .right(px(3.0))
                        .h(px(h))
                        .px(px(8.0))
                        .rounded(px(7.0))
                        .bg(buf_bg)
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_medium()
                                .text_color(buf_fg)
                                .truncate()
                                .child(format!("{base_title} · {suffix}")),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// 渲染悬停候选块身旁的纯白 `✓ / ✕` 约束满足清单浮卡（复刻视频 `f_44.png`，自动贴左/贴右防裁切）。
    fn render_nl_hover_checklist(
        &self,
        days: &[NaiveDate],
        hour_h: f32,
        pal: Day0Palette,
    ) -> Option<AnyElement> {
        let hid = self.nl_hover_candidate?;
        let cand = self.nl_candidates.iter().find(|c| c.id == hid)?;
        let col_idx = days.iter().position(|&d| d == cand.date)?;
        if cand.checks.is_empty() {
            return None;
        }
        let day_count = days.len().max(1);
        let card_w = 172.0_f32;
        let place_right = col_idx + 1 < day_count;
        let anchor_pct = if place_right {
            (col_idx + 1) as f32 / day_count as f32
        } else {
            col_idx as f32 / day_count as f32
        };
        let ml_offset = if place_right { 8.0 } else { -(card_w + 8.0) };
        let est_h = cand.checks.len() as f32 * 24.0 + 20.0;
        let top = ((cand.start_min as f32 / 60.0) * hour_h)
            .clamp(6.0, (hour_h * 24.0 - est_h - 8.0).max(6.0));
        let ok_col: gpui::Hsla = if self.prefs.dark_mode {
            gpui::rgb(0x4ade80).into()
        } else {
            gpui::rgb(0x16a34a).into()
        };

        Some(
            div()
                .absolute()
                .top(px(top))
                .left(relative(anchor_pct))
                .ml(px(ml_offset))
                .w(px(card_w))
                .px_3()
                .py_2p5()
                .rounded(px(14.0))
                .bg(pal.bg_elevated)
                .border_1()
                .border_color(pal.border)
                .shadow_xl()
                .child(v_flex().gap(px(5.0)).children(cand.checks.iter().map(|chk| {
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(if chk.satisfied {
                                IconName::Check
                            } else {
                                IconName::X
                            })
                            .size(px(12.0))
                            .text_color(if chk.satisfied {
                                ok_col
                            } else {
                                pal.text_muted
                            }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(if chk.satisfied {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                })
                                .truncate()
                                .child(chk.label.clone()),
                        )
                })))
                .into_any_element(),
        )
    }
}

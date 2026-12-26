use std::rc::Rc;
use std::time::Instant;

use chrono::{Datelike, NaiveDate};
use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, CursorStyle, Hsla, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px, relative,
};
use crate::kit::{
    Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::layout::{
    MonthTimedItem, MonthWeekLayout, events_for_day_sorted, layout_month_week_with_sort,
    month_grid_dates,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    CalendarColor, CalendarEvent, CardStyle, MonthAdjacentEvents, MonthPastEvents,
    MonthScrollDirection, MonthSortOrder, ViewMode, format_minutes, weekday_long,
};

use crate::assets::day_icon_by_key;
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::drag::DragKind;
use crate::ui::glass::{
    GlassColorBlob, glass_panel_shadows, render_glass_ambient_layer, render_glass_top_rim,
};
use crate::ui::grid::{estimate_wrapped_lines, paint_diagonal_card_stripes};
use crate::ui::i18n::UiText;
use crate::ui::motion::{cascade_in, estimate_pill_width, smoothstep};
use crate::ui::weather::weather_icon_and_color;

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let mut dh = b.h - a.h;
    if dh > 0.5 {
        dh -= 1.0;
    } else if dh < -0.5 {
        dh += 1.0;
    }
    Hsla {
        h: (a.h + dh * t).rem_euclid(1.0),
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn spotlight_focus_shadows(bar: Hsla, spot_t: f32, dark: bool) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: bar.alpha(0.42 * spot_t),
            offset: point(px(0.0), px(1.5)),
            blur_radius: px(12.0),
            spread_radius: px(1.5),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().alpha(if dark { 0.34 } else { 0.15 } * spot_t),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(10.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

pub(crate) const WEEKDAY_HEADER_H: f32 = 30.0;
const CELL_HEADER_H: f32 = 26.0;
const ALL_DAY_TOP_PX: f32 = 28.0;
const ALL_DAY_PILL_H: f32 = 18.0;
const ALL_DAY_LANE_H: f32 = 20.0;
const TIMED_STRIP_H: f32 = 18.5;
const TIMED_LINE_H: f32 = 13.5;
const TIMED_PAD_Y: f32 = 2.5;
const TIMED_STACKED_HDR_H: f32 = 12.5;
const TIMED_GAP_PX: f32 = 1.5;
const OVERFLOW_ROW_H: f32 = 17.0;
const MAX_GLASS_BLOBS: usize = 48;

#[derive(Clone, Copy)]
struct TimedStripPlan {
    /// 分配给标题的最大显示行数（`1..=MAX_TIMED_WRAP_LINES`）
    alloc_lines: usize,
    /// 目标完整显示所需行数
    needed_lines: usize,
    /// 极窄列下是否将「圆点+时间」堆叠至顶行，把整条宽度让给换行标题
    stacked: bool,
    /// 窄列且单行溢出时允许先升级到堆叠布局
    allow_stacked: bool,
    /// 堆叠模式下完整显示标题所需行数
    stacked_needed_lines: usize,
    /// 最终渲染高度（px）
    height: f32,
}

/// 反转态单元格专属高质感底色（深色格用温润炭灰而非死黑，浅色格用柔和纯白，对比层次分明）。
#[inline]
fn toggled_cell_surface(target_dark: bool, is_weekend: bool) -> Hsla {
    if target_dark {
        if is_weekend {
            gpui::rgb(0x22252e).into()
        } else {
            gpui::rgb(0x1b1d24).into()
        }
    } else if is_weekend {
        gpui::rgb(0xf2f4f8).into()
    } else {
        gpui::rgb(0xfafbfc).into()
    }
}

#[inline]
fn single_line_stack_height(count: usize, with_overflow: bool) -> f32 {
    if count == 0 {
        if with_overflow { OVERFLOW_ROW_H } else { 0.0 }
    } else {
        count as f32 * TIMED_STRIP_H
            + (count.saturating_sub(1)) as f32 * TIMED_GAP_PX
            + if with_overflow {
                TIMED_GAP_PX + OVERFLOW_ROW_H
            } else {
                0.0
            }
    }
}

impl Day0App {
    /// 月视图：周一对齐 5–6 周等高网格、跨天连贯全天通道、按列紧排定时条、隐私次要折叠簇、溢出速览与拖拽改期。
    pub(crate) fn render_month_view(
        &mut self,
        avail_w: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let alt_pal = Day0Palette::for_theme(!dark, self.prefs.color_scheme);
        let alt_g = alt_pal.glass(!dark);
        if reduce {
            self.month_dark_anims.clear();
        } else {
            self.month_dark_anims
                .retain(|_, &mut (_, _, at)| at.elapsed().as_secs_f32() < 0.26);
            if !self.month_dark_anims.is_empty() {
                window.request_animation_frame();
            }
        }
        let show_lunar = self.prefs.show_lunar;
        let focus_mask = self.prefs.focus_mask;
        let card_style = self.prefs.card_style;
        let time_after_title = self.prefs.month_time_after_title;
        let adjacent_mode = self.prefs.month_adjacent_events;
        let past_mode = self.prefs.month_past_events;
        let items_cap = self.prefs.month_items_per_day as usize;
        let sort_order = self.prefs.month_sort_order;
        let max_wrap_lines = if self.prefs.month_title_two_lines {
            2usize
        } else {
            1usize
        };
        let scroll_vertical = self.prefs.month_scroll_direction == MonthScrollDirection::Vertical;

        let now = Instant::now();
        let (year, month) = if self.spatial_morph.active {
            (self.spatial_morph.month_year, self.spatial_morph.month_num)
        } else {
            (self.anchor_date.year(), self.anchor_date.month())
        };
        let month_start = NaiveDate::from_ymd_opt(year, month, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        let month_end = (if month == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
        }) - chrono::Duration::days(1);
        let grid_dates = month_grid_dates(year, month);
        let weeks_count = (grid_dates.len() / 7).max(1);
        let sort_disc: u8 = match sort_order {
            MonthSortOrder::Time => 0,
            MonthSortOrder::Color => 1,
            MonthSortOrder::Title => 2,
            MonthSortOrder::Calendar => 3,
        };
        let adj_disc: u8 = match adjacent_mode {
            MonthAdjacentEvents::Show => 0,
            MonthAdjacentEvents::Fade => 1,
            MonthAdjacentEvents::Hide => 2,
        };
        let cache_key = (
            year,
            month,
            self.events_rev,
            self.hidden_colors_bitmask(),
            focus_mask,
            sort_disc,
            adj_disc,
        );
        let week_layouts: Rc<Vec<MonthWeekLayout>> = {
            let cached = self
                .month_layout_cache
                .borrow()
                .as_ref()
                .and_then(|(k, v)| (*k == cache_key).then(|| Rc::clone(v)));
            if let Some(hit) = cached {
                hit
            } else {
                let visible_rc = self.visible_events_rc();
                let month_layout_events: Vec<CalendarEvent> =
                    if adjacent_mode == MonthAdjacentEvents::Hide {
                        visible_rc
                            .iter()
                            .filter_map(|ev| {
                                if !ev.all_day || ev.recurrence.is_recurring() {
                                    return Some(ev.clone());
                                }
                                let ev_end = ev.end_date.max(ev.start_date);
                                if ev_end < month_start || ev.start_date > month_end {
                                    return None;
                                }
                                let mut clipped = ev.clone();
                                clipped.start_date = ev.start_date.max(month_start);
                                clipped.end_date = ev_end.min(month_end);
                                Some(clipped)
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                let week_events: &[CalendarEvent] = if adjacent_mode == MonthAdjacentEvents::Hide {
                    &month_layout_events
                } else {
                    &visible_rc
                };
                let mut computed = Vec::with_capacity(weeks_count);
                for r_idx in 0..weeks_count {
                    let start = r_idx * 7;
                    if let Ok(week_days) = <[NaiveDate; 7]>::try_from(&grid_dates[start..start + 7])
                    {
                        computed.push(layout_month_week_with_sort(
                            week_events,
                            week_days,
                            focus_mask,
                            sort_order,
                        ));
                    }
                }
                let rc = Rc::new(computed);
                *self.month_layout_cache.borrow_mut() = Some((cache_key, Rc::clone(&rc)));
                rc
            }
        };

        let reveal_op = if reduce || self.spatial_morph.active {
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
        let spotlight = self.evaluate_spotlight(reduce, window);
        let spot_ref = spotlight
            .as_ref()
            .filter(|(_, _, t, _)| *t > 0.001)
            .map(|(id, day, t, lift)| (id.as_str(), *day, *t, *lift));

        let dragged_id: Option<String> = self.drag.as_ref().and_then(|s| {
            if !s.active {
                return None;
            }
            match &s.kind {
                DragKind::MoveMonthEvent { event, .. } => Some(event.id.clone()),
                _ => s.dragged_event_id().map(|id| id.to_string()),
            }
        });
        let drag_target_day: Option<NaiveDate> = self.drag.as_ref().and_then(|s| {
            if !s.active {
                return None;
            }
            match &s.kind {
                DragKind::MoveMonthEvent {
                    target_date,
                    hover_todo_drawer,
                    ..
                } => {
                    if *hover_todo_drawer {
                        None
                    } else {
                        *target_date
                    }
                }
                DragKind::ScheduleTodo { hover_slot, .. } => hover_slot.map(|(d, _)| d),
                _ => None,
            }
        });

        let vp_h = f32::from(window.viewport_size().height).max(500.0);
        let fallback_row_h = ((vp_h - 134.0) / weeks_count as f32).max(76.0);
        let grid_bounds = self.month_grid_bounds.get();
        let bounds_w = f32::from(grid_bounds.size.width);
        let bounds_h = f32::from(grid_bounds.size.height);
        let has_bounds = bounds_w > 10.0 && bounds_h > 40.0;
        let origin_x = f32::from(grid_bounds.origin.x);
        let origin_y = f32::from(grid_bounds.origin.y);
        let col_w = if has_bounds {
            bounds_w / 7.0
        } else {
            (avail_w / 7.0).max(60.0)
        };
        let row_h = if has_bounds {
            (bounds_h / weeks_count as f32).max(68.0)
        } else {
            fallback_row_h
        };

        let max_total_lanes = ((row_h - 32.0) / 21.0).floor().max(1.0) as usize;
        let mut max_ad_cap = if max_total_lanes <= 1 {
            1
        } else {
            max_total_lanes.min(3)
        };
        if items_cap > 0 {
            max_ad_cap = max_ad_cap.min(items_cap);
        }

        let (nav_x, nav_op) = self.evaluate_nav_slide(reduce, window);
        let mut new_blobs: Vec<GlassColorBlob> = Vec::new();
        let mut blob_budget =
            if is_glass && has_bounds && self.should_emit_glass_blobs(ViewMode::Month) {
                MAX_GLASS_BLOBS.saturating_sub(self.glass_blobs.borrow().len())
            } else {
                0
            };

        let mut week_rows: Vec<AnyElement> = Vec::with_capacity(weeks_count);

        for r_idx in 0..weeks_count {
            let start = r_idx * 7;
            let week_days: [NaiveDate; 7] = match grid_dates[start..start + 7].try_into() {
                Ok(arr) => arr,
                Err(_) => continue,
            };
            let Some(week) = week_layouts.get(r_idx) else {
                continue;
            };
            let visible_ad_lanes = week.all_day_lanes.min(max_ad_cap);

            // 1. 跨天全天连续胶囊覆盖层（直接在周行坐标系定位，无缝跨列）
            let mut span_els: Vec<AnyElement> = Vec::new();
            let mut lifted_span_els: Vec<AnyElement> = Vec::new();
            for (s_idx, span) in week.all_day_spans.iter().enumerate() {
                if span.lane >= visible_ad_lanes {
                    continue;
                }
                let raw_end = (span.col_start + span.col_span).min(7);
                let (eff_col_start, eff_col_end) = if adjacent_mode == MonthAdjacentEvents::Hide {
                    let first_in = (span.col_start..raw_end).find(|&c| week_days[c].month() == month);
                    let last_in = (span.col_start..raw_end).rfind(|&c| week_days[c].month() == month);
                    match (first_in, last_in) {
                        (Some(f), Some(l)) => (f, l + 1),
                        _ => continue,
                    }
                } else {
                    (span.col_start, raw_end)
                };
                let eff_col_span = eff_col_end.saturating_sub(eff_col_start);
                if eff_col_span == 0 {
                    continue;
                }
                let span_t = if eff_col_span == 1 {
                    self.month_dark_progress(week_days[eff_col_start], reduce)
                } else {
                    0.0
                };
                let any_covered_dark = (eff_col_start..eff_col_end)
                    .any(|c| dark ^ (self.month_dark_progress(week_days[c], reduce) >= 0.5));
                let span_style = card_style.resolve_for(span.solid_accent);
                let solid = span_style == CardStyle::Solid;
                let is_striped = span.striped;
                let is_past_span = week_days[eff_col_end - 1] < self.today;
                let eff_span_color = if is_past_span && past_mode == MonthPastEvents::Gray {
                    CalendarColor::Slate
                } else {
                    span.color
                };
                let span_colors = |p: Day0Palette, is_d: bool| -> (Hsla, Hsla, Hsla, Hsla) {
                    let cc = p.card_styled(eff_span_color, is_d, span_style);
                    let classic_cc = p.card(eff_span_color, is_d);
                    let bg = if is_striped {
                        cc.bg.alpha(if solid {
                            if is_d { 0.34 } else { 0.24 }
                        } else if is_d {
                            0.52
                        } else {
                            0.46
                        })
                    } else if !solid && is_d {
                        cc.bg.alpha(0.92)
                    } else {
                        cc.bg
                    };
                    let fg = if is_striped && solid {
                        classic_cc.title
                    } else {
                        cc.title
                    };
                    let bar = if is_striped && solid {
                        classic_cc.bar
                    } else {
                        cc.bar
                    };
                    (bg, fg, bar, cc.border)
                };
                let (bg0, fg0, bar0, bd0) = span_colors(pal, dark);
                let (bg1, fg1, bar1, bd1) = span_colors(alt_pal, !dark);
                let mut span_bg = lerp_hsla(bg0, bg1, span_t);
                // 跨越多列且含深色格的斜纹浅色全天条，自动垫高不透明度防止浅色深字在深色格上失真
                if is_striped && eff_col_span > 1 && !dark && any_covered_dark {
                    span_bg = lerp_hsla(pal.bg_window, span_bg, 0.42).alpha(0.94);
                }
                let span_fg = lerp_hsla(fg0, fg1, span_t);
                let span_spot_bar = lerp_hsla(bar0, bar1, span_t);
                let _span_border = lerp_hsla(bd0, bd1, span_t);
                let span_dark = if span_t >= 0.5 { !dark } else { dark };
                let cc = if span_t >= 0.5 {
                    alt_pal.card_styled(eff_span_color, !dark, span_style)
                } else {
                    pal.card_styled(eff_span_color, dark, span_style)
                };
                let span_id_drag: SharedString = span.event_id.clone().into();
                let span_id_rclick = span_id_drag.clone();
                let full_event_ref = self.find_event_by_id(span.event_id.as_str());
                let has_event = full_event_ref.is_some();
                let is_done = full_event_ref.is_some_and(|e| e.completed);
                let is_recurring_span = full_event_ref.is_some_and(|e| e.recurrence.is_recurring());
                let is_exception_span = !is_recurring_span
                    && full_event_ref.is_some_and(CalendarEvent::is_recurring_exception);
                let is_dragged = dragged_id.as_deref() == Some(span.event_id.as_str());
                let any_in_month = (eff_col_start..eff_col_end)
                    .any(|c| week_days[c].month() == month);

                let is_spot_target =
                    spot_ref.is_some_and(|(spot_id, _, _, _)| span.event_id == spot_id);
                let spot_t = spot_ref.map(|(_, _, t, _)| t).unwrap_or(0.0);
                let spot_lift = if is_spot_target {
                    spot_ref.map(|(_, _, _, l)| l * 0.6).unwrap_or(0.0)
                } else {
                    0.0
                };
                let spot_dim = spot_ref.is_some() && !is_spot_target;

                let top_px = ALL_DAY_TOP_PX + span.lane as f32 * ALL_DAY_LANE_H + spot_lift;
                let r_l = self
                    .prefs
                    .card_radius(if span.continues_left || eff_col_start > span.col_start {
                        2.0
                    } else {
                        5.0
                    });
                let r_r = self
                    .prefs
                    .card_radius(if span.continues_right || eff_col_end < raw_end {
                        2.0
                    } else {
                        5.0
                    });
                let mut base_opacity = if is_dragged {
                    0.32
                } else if !any_in_month && adjacent_mode == MonthAdjacentEvents::Fade {
                    0.42
                } else if is_done {
                    0.55
                } else {
                    1.0
                };
                if is_past_span && !is_dragged {
                    base_opacity *= match past_mode {
                        MonthPastEvents::Normal => 1.0,
                        MonthPastEvents::Dim => 0.50,
                        MonthPastEvents::Gray => 0.78,
                    };
                }
                let pill_opacity = if is_spot_target {
                    1.0
                } else if spot_dim {
                    base_opacity * (1.0 - 0.68 * spot_t)
                } else {
                    base_opacity
                };

                if blob_budget > 0 {
                    new_blobs.push(GlassColorBlob {
                        x: origin_x + eff_col_start as f32 * col_w + 2.5,
                        y: origin_y + r_idx as f32 * row_h + top_px,
                        w: (eff_col_span as f32 * col_w - 5.0).max(16.0),
                        h: ALL_DAY_PILL_H,
                        color: cc.bar,
                    });
                    blob_budget -= 1;
                }

                let title_text = span.title.clone();
                let show_left_bar = !solid && !span.continues_left && eff_col_start == span.col_start;
                let pad_l = if show_left_bar { 6.0 } else { 5.0 };

                let span_el = div()
                    .absolute()
                    .top(px(top_px))
                    .left(relative(eff_col_start as f32 / 7.0))
                    .w(relative(eff_col_span as f32 / 7.0))
                    .h(px(ALL_DAY_PILL_H))
                    .px(px(2.5))
                    .child(
                        div()
                            .id(("month-ad-span", r_idx * 100 + s_idx))
                            .relative()
                            .w_full()
                            .h_full()
                            .overflow_hidden()
                            .rounded_l(px(r_l))
                            .rounded_r(px(r_r))
                            .bg(span_bg)
                            .when(is_striped, |el| {
                                el.child(paint_diagonal_card_stripes(if solid {
                                    cc.bg.alpha(0.28)
                                } else {
                                    cc.bar.alpha(if span_dark { 0.22 } else { 0.14 })
                                }))
                            })
                            .when(is_spot_target, |el| {
                                let border_col = if solid {
                                    span_spot_bar.alpha(0.90 * spot_t)
                                } else {
                                    lerp_hsla(
                                        cc.border.alpha(if span_dark { 0.62 } else { 0.55 }),
                                        span_spot_bar.alpha(0.90),
                                        spot_t,
                                    )
                                };
                                el.border_1()
                                    .border_color(border_col)
                                    .shadow(spotlight_focus_shadows(
                                        span_spot_bar,
                                        spot_t,
                                        span_dark,
                                    ))
                            })
                            .when(!is_spot_target && (!solid || is_striped), |el| {
                                el.border_1().border_color(if solid {
                                    cc.bg.alpha(0.58)
                                } else {
                                    cc.border.alpha(if span_dark { 0.62 } else { 0.55 })
                                })
                            })
                            .hover(|s| {
                                s.bg(if is_striped {
                                    cc.bg_hover.alpha(if solid {
                                        if span_dark { 0.36 } else { 0.32 }
                                    } else if span_dark {
                                        0.50
                                    } else {
                                        0.54
                                    })
                                } else {
                                    cc.bg_hover
                                })
                            })
                            .cursor(CursorStyle::PointingHand)
                            .opacity(pill_opacity)
                            .flex()
                            .items_center()
                            .pl(px(pad_l))
                            .pr(px(5.0))
                            .when(show_left_bar, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top(px(2.5))
                                        .bottom(px(2.5))
                                        .w(px(2.5))
                                        .rounded(px(self.prefs.card_radius(999.0)))
                                        .bg(cc.bar),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(10.5))
                                    .font_semibold()
                                    .text_color(span_fg)
                                    .truncate()
                                    .when(is_done, |s| s.line_through())
                                    .child(title_text),
                            )
                            .when(is_exception_span, |el| {
                                el.child(
                                    Icon::new(IconName::Repeat2)
                                        .size(px(9.0))
                                        .text_color(span_fg.alpha(0.45)),
                                )
                            })
                            .when(has_event, |el| {
                                el.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, mouse_ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let gb = this.month_grid_bounds.get();
                                        let gb_w = f32::from(gb.size.width);
                                        let origin_d = if gb_w > 10.0 {
                                            let rel_x = f32::from(mouse_ev.position.x - gb.origin.x);
                                            let raw_col = ((rel_x / gb_w) * 7.0).floor() as isize;
                                            let col = raw_col.clamp(
                                                eff_col_start as isize,
                                                (eff_col_end.saturating_sub(1)) as isize,
                                            ) as usize;
                                            week_days[col]
                                        } else {
                                            week_days[eff_col_start]
                                        };
                                        if let Some(ev_full) =
                                            this.find_event_by_id(&span_id_drag).cloned()
                                        {
                                            this.start_month_event_drag(
                                                ev_full,
                                                origin_d,
                                                mouse_ev,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, mouse_ev: &MouseDownEvent, window, cx| {
                                    if !this.drag.as_ref().is_some_and(|d| d.active) {
                                        cx.stop_propagation();
                                        let gb = this.month_grid_bounds.get();
                                        let gb_w = f32::from(gb.size.width);
                                        let origin_d = if gb_w > 10.0 {
                                            let rel_x = f32::from(mouse_ev.position.x - gb.origin.x);
                                            let raw_col = ((rel_x / gb_w) * 7.0).floor() as isize;
                                            let col = raw_col.clamp(
                                                eff_col_start as isize,
                                                (eff_col_end.saturating_sub(1)) as isize,
                                            ) as usize;
                                            week_days[col]
                                        } else {
                                            week_days[eff_col_start]
                                        };
                                        this.handle_event_right_click(
                                            &span_id_rclick,
                                            Some(origin_d),
                                            mouse_ev.position,
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                            )
                            .when(spot_dim, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(pal.bg_window.alpha(0.30 * spot_t)),
                                )
                            }),
                    )
                    .into_any_element();
                if is_spot_target {
                    lifted_span_els.push(span_el);
                } else {
                    span_els.push(span_el);
                }
            }
            span_els.extend(lifted_span_els);

            // 2. 当周 7 个日单元格（顶部农历/日期号 + 仅按本列占用的全天通道让位）
            let mut cell_els: Vec<AnyElement> = Vec::with_capacity(7);
            for (c_idx, &day) in week_days.iter().enumerate() {
                let in_month = day.month() == month;
                let hide_adjacent_cell = !in_month && adjacent_mode == MonthAdjacentEvents::Hide;
                let is_past_day = day < self.today;
                let is_today = day == self.today;
                let is_selected = day == self.selected_date && !is_today;
                let is_weekend = c_idx == 5 || c_idx == 6;
                let is_drag_target = drag_target_day == Some(day);
                let focal_pulse = self.spatial_morph.focal_pulse_strength(day, reduce, now);
                let cell_t = self.month_dark_progress(day, reduce);
                let prev_cell_t = if c_idx > 0 {
                    self.month_dark_progress(week_days[c_idx - 1], reduce)
                } else {
                    0.0
                };
                let cell_toggled = cell_t > 0.004;
                let cell_dark = if cell_t >= 0.5 { !dark } else { dark };
                let cell_pal = if cell_t >= 0.5 { alt_pal } else { pal };
                let cell_g = if cell_t >= 0.5 { alt_g } else { g };
                let normal_cell_bg = if is_weekend {
                    pal.bg_sidebar.alpha(if dark { 0.24 } else { 0.36 })
                } else {
                    pal.bg_window
                };
                let toggled_cell_bg = toggled_cell_surface(!dark, is_weekend);
                let cell_bg_interp = lerp_hsla(normal_cell_bg, toggled_cell_bg, cell_t);
                let left_border_col = lerp_hsla(
                    pal.grid_line,
                    alt_pal.border.alpha(0.72),
                    cell_t.max(prev_cell_t),
                );
                let hdr_text_primary = lerp_hsla(pal.text_primary, alt_pal.text_primary, cell_t);
                let hdr_text_secondary =
                    lerp_hsla(pal.text_secondary, alt_pal.text_secondary, cell_t);
                let hdr_lunar_normal = lerp_hsla(
                    if dark {
                        pal.text_secondary.alpha(0.84)
                    } else {
                        pal.text_muted.alpha(0.78)
                    },
                    if !dark {
                        alt_pal.text_secondary.alpha(0.86)
                    } else {
                        alt_pal.text_muted.alpha(0.78)
                    },
                    cell_t,
                );
                let hdr_lunar_accent = lerp_hsla(
                    pal.today_badge_bg.alpha(if dark { 0.95 } else { 0.86 }),
                    alt_pal.today_badge_bg.alpha(if !dark { 0.95 } else { 0.86 }),
                    cell_t,
                );
                let hdr_pill_bg = lerp_hsla(
                    if is_glass { g.row_hover } else { pal.bg_pill },
                    if is_glass { alt_g.row_hover } else { alt_pal.bg_pill },
                    cell_t,
                );
                let hdr_overflow_text = lerp_hsla(
                    if dark {
                        pal.text_primary.alpha(0.86)
                    } else {
                        pal.text_secondary
                    },
                    if !dark {
                        alt_pal.text_primary.alpha(0.86)
                    } else {
                        alt_pal.text_secondary
                    },
                    cell_t,
                );
                if hide_adjacent_cell {
                    cell_els.push(
                        div()
                            .id(("month-cell", r_idx * 7 + c_idx))
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .when(c_idx > 0, |el| el.border_l_1().border_color(left_border_col))
                            .when(cell_toggled, |el| el.bg(cell_bg_interp))
                            .when(!cell_toggled && is_weekend, |el| el.bg(normal_cell_bg))
                            .into_any_element(),
                    );
                    continue;
                }
                let day_icon = self
                    .prefs
                    .day_icons
                    .get(&day)
                    .and_then(|k| day_icon_by_key(k));
                let day_weather = if self.prefs.weather_enabled {
                    self.weather.forecast_for(day, self.today)
                } else {
                    None
                };

                let day_label = if day.day() == 1 {
                    format!("{} {}", UiText::month_name(lang, day.month()), day.day())
                } else {
                    format!("{}", day.day())
                };
                let lunar_text = if show_lunar {
                    lunar_short_label(day, lang)
                } else {
                    String::new()
                };
                let is_lunar_accent = show_lunar
                    && (matches!(
                        lunar_text.as_str(),
                        "春节" | "元宵" | "端午" | "七夕" | "中秋" | "重阳" | "腊八" | "旧正月"
                    ) || lunar_text.ends_with('月'));

                // 仅按真正覆盖本列的可见全天通道让位，无全天日程的列不浪费顶部留白
                let col_max_ad_lane = week
                    .all_day_spans
                    .iter()
                    .filter(|s| {
                        s.lane < visible_ad_lanes
                            && c_idx >= s.col_start
                            && c_idx < s.col_start + s.col_span
                    })
                    .map(|s| s.lane + 1)
                    .max()
                    .unwrap_or(0);
                let hidden_ad_count = week
                    .all_day_spans
                    .iter()
                    .filter(|s| {
                        s.lane >= visible_ad_lanes
                            && c_idx >= s.col_start
                            && c_idx < s.col_start + s.col_span
                    })
                    .count();

                let ad_offset_y = 2.0 + col_max_ad_lane as f32 * ALL_DAY_LANE_H;
                let avail_timed_h = (row_h - CELL_HEADER_H - ad_offset_y - 3.0).max(0.0);
                let timed_items = &week.day_timed[c_idx];
                let total_timed = if hide_adjacent_cell {
                    0
                } else {
                    timed_items.len()
                };
                let col_visible_ad_count = if hide_adjacent_cell {
                    0
                } else {
                    week.all_day_spans
                        .iter()
                        .filter(|s| {
                            s.lane < visible_ad_lanes
                                && c_idx >= s.col_start
                                && c_idx < s.col_start + s.col_span
                        })
                        .count()
                };
                let cap_timed_limit = if items_cap > 0 {
                    items_cap.saturating_sub(col_visible_ad_count)
                } else {
                    usize::MAX
                };
                let effective_hidden_ad = if hide_adjacent_cell { 0 } else { hidden_ad_count };

                // 第一遍（公平优先）：先按单行紧排最大化可见事项条数，同时遵循「每日项目数量」上限
                let count_hidden_timed = |skip_n: usize| -> usize {
                    timed_items
                        .iter()
                        .skip(skip_n)
                        .map(|item| match item {
                            MonthTimedItem::Event(_) => 1,
                            MonthTimedItem::SecondaryCluster { count, .. } => *count,
                        })
                        .sum()
                };
                let (show_timed, hidden_total) = {
                    let capped_target = total_timed.min(cap_timed_limit);
                    let forced_overflow = effective_hidden_ad > 0 || capped_target < total_timed;
                    if single_line_stack_height(capped_target, forced_overflow)
                        <= avail_timed_h + 0.5
                    {
                        (
                            capped_target,
                            effective_hidden_ad + count_hidden_timed(capped_target),
                        )
                    } else {
                        let mut fit_n = 0usize;
                        while fit_n < capped_target
                            && single_line_stack_height(fit_n + 1, true) <= avail_timed_h + 0.5
                        {
                            fit_n += 1;
                        }
                        (fit_n, effective_hidden_ad + count_hidden_timed(fit_n))
                    }
                };
                let overflow_in_header = hidden_total > 0
                    && single_line_stack_height(show_timed, true) > avail_timed_h + 0.5;
                let show_overflow_row = hidden_total > 0 && !overflow_in_header;

                // 第二遍（盈余高度自适应折行）：遵循「标题：最多两行」开关，
                // 随窗口宽高实时伸缩——宽大时最多两行完整呈现，紧凑或关闭时优雅单行省略零裁切
                let base_used_h = single_line_stack_height(show_timed, show_overflow_row);
                let mut spare_h = (avail_timed_h - base_used_h).max(0.0);
                let full_strip_text_w = (col_w - 17.0).max(20.0);
                let mut plans: Vec<TimedStripPlan> = timed_items
                    .iter()
                    .take(show_timed)
                    .map(|item| match item {
                        MonthTimedItem::Event(ev) => {
                            let ev_solid = card_style.is_solid_for(ev.solid_accent);
                            let time_s = format_minutes(ev.start_min);
                            let lead_w = if ev_solid {
                                0.0
                            } else if time_after_title {
                                7.0
                            } else {
                                9.5
                            };
                            let time_w = time_s.len() as f32 * 5.7 + 2.0;
                            let side_title_w = (full_strip_text_w - lead_w - time_w - 4.0).max(16.0);
                            let side_lines = estimate_wrapped_lines(&ev.title, side_title_w, 10.5)
                                .clamp(1, max_wrap_lines);
                            let allow_stacked = max_wrap_lines > 1 && side_title_w < 54.0 && side_lines > 1;
                            let stacked_needed_lines = if allow_stacked {
                                estimate_wrapped_lines(&ev.title, full_strip_text_w, 10.5)
                                    .clamp(1, max_wrap_lines)
                            } else {
                                side_lines
                            };
                            TimedStripPlan {
                                alloc_lines: 1,
                                needed_lines: side_lines,
                                stacked: false,
                                allow_stacked,
                                stacked_needed_lines,
                                height: TIMED_STRIP_H,
                            }
                        }
                        MonthTimedItem::SecondaryCluster { .. } => TimedStripPlan {
                            alloc_lines: 1,
                            needed_lines: 1,
                            stacked: false,
                            allow_stacked: false,
                            stacked_needed_lines: 1,
                            height: TIMED_STRIP_H,
                        },
                    })
                    .collect();

                while spare_h >= TIMED_STACKED_HDR_H {
                    let mut grew = false;
                    for plan in &mut plans {
                        if !plan.stacked && plan.allow_stacked {
                            // 极窄列首次升级：把「圆点+时间」提至顶行，释放整条宽度给标题
                            let cost = TIMED_STACKED_HDR_H;
                            if spare_h + 0.05 >= cost {
                                spare_h = (spare_h - cost).max(0.0);
                                plan.stacked = true;
                                plan.needed_lines = plan.stacked_needed_lines;
                                plan.height += cost;
                                grew = true;
                            }
                        } else if plan.alloc_lines < plan.needed_lines {
                            let cost = TIMED_LINE_H;
                            if spare_h + 0.05 >= cost {
                                spare_h = (spare_h - cost).max(0.0);
                                plan.alloc_lines += 1;
                                plan.height += cost;
                                grew = true;
                            }
                        }
                    }
                    if !grew {
                        break;
                    }
                }

                let mut strip_els: Vec<AnyElement> = Vec::with_capacity(show_timed + 1);
                let mut cursor_y = origin_y + r_idx as f32 * row_h + CELL_HEADER_H + ad_offset_y;
                for (t_idx, (item, plan)) in timed_items
                    .iter()
                    .take(show_timed)
                    .zip(plans.iter().copied())
                    .enumerate()
                {
                    match item {
                        MonthTimedItem::Event(ev) => {
                            let ev_style = card_style.resolve_for(ev.solid_accent);
                            let solid = ev_style == CardStyle::Solid;
                            let is_striped = ev.striped;
                            let eff_color = if is_past_day && past_mode == MonthPastEvents::Gray {
                                CalendarColor::Slate
                            } else {
                                ev.color
                            };
                            let cc_norm = pal.card_styled(eff_color, dark, ev_style);
                            let cc_alt = alt_pal.card_styled(eff_color, !dark, ev_style);
                            let classic_norm = pal.card(eff_color, dark);
                            let classic_alt = alt_pal.card(eff_color, !dark);
                            let cc = if cell_t >= 0.5 { cc_alt } else { cc_norm };
                            let ev_id_drag: SharedString = ev.id.clone().into();
                            let ev_id_rclick = ev_id_drag.clone();
                            let is_done = ev.completed;
                            let is_exception =
                                !ev.recurrence.is_recurring() && ev.is_recurring_exception();
                            let is_dragged = dragged_id.as_deref() == Some(ev.id.as_str());
                            let is_spot_target = spot_ref.is_some_and(|(spot_id, spot_day, _, _)| {
                                ev.id == spot_id && day == spot_day
                            });
                            let spot_t = spot_ref.map(|(_, _, t, _)| t).unwrap_or(0.0);
                            let spot_lift = if is_spot_target {
                                spot_ref.map(|(_, _, _, l)| l * 0.6).unwrap_or(0.0)
                            } else {
                                0.0
                            };
                            let spot_dim = spot_ref.is_some() && !is_spot_target;
                            let mut base_opacity = if is_dragged {
                                0.32
                            } else if is_done {
                                0.55
                            } else {
                                1.0
                            };
                            if is_past_day && !is_dragged {
                                base_opacity *= match past_mode {
                                    MonthPastEvents::Normal => 1.0,
                                    MonthPastEvents::Dim => 0.50,
                                    MonthPastEvents::Gray => 0.78,
                                };
                            }
                            let strip_opacity = if is_spot_target {
                                1.0
                            } else if spot_dim {
                                base_opacity * (1.0 - 0.68 * spot_t)
                            } else {
                                base_opacity
                            };
                            let time_str = format_minutes(ev.start_min);
                            let title_str = ev.title.clone();
                            let is_multiline = plan.alloc_lines > 1;
                            let strip_h = plan.height;

                            if blob_budget > 0 {
                                new_blobs.push(GlassColorBlob {
                                    x: origin_x + c_idx as f32 * col_w + 2.5,
                                    y: cursor_y,
                                    w: (col_w - 5.0).max(16.0),
                                    h: strip_h,
                                    color: cc.bar,
                                });
                                blob_budget -= 1;
                            }
                            cursor_y += strip_h + TIMED_GAP_PX;

                            let eval_strip_colors =
                                |p: Day0Palette, is_d: bool, c: crate::palette::CardColors, cl: crate::palette::CardColors|
                                 -> (Hsla, Hsla, Hsla, Hsla, Hsla) {
                                    // 深色格内 Classic 条提高底色不透明度并配极细边框，时间用高对比色板 meta 杜绝灰底发闷
                                    let bg = if is_striped {
                                        c.bg.alpha(if solid {
                                            if is_d { 0.34 } else { 0.24 }
                                        } else if is_d {
                                            0.54
                                        } else {
                                            0.46
                                        })
                                    } else if solid {
                                        c.bg
                                    } else if is_d {
                                        c.bg.alpha(0.90)
                                    } else {
                                        c.bg.alpha(0.62)
                                    };
                                    let time_c = if solid {
                                        if is_striped {
                                            cl.meta
                                        } else {
                                            c.meta.alpha(0.94)
                                        }
                                    } else if is_d || time_after_title {
                                        c.meta
                                    } else {
                                        p.text_muted
                                    };
                                    let title_c = if is_striped && solid { cl.title } else { c.title };
                                    let bar_c = if is_striped && solid { cl.bar } else { c.bar };
                                    let bd_c = if !solid && is_d {
                                        c.border.alpha(0.55)
                                    } else {
                                        gpui::transparent_black()
                                    };
                                    (bg, title_c, time_c, bar_c, bd_c)
                                };
                            let (s_bg0, s_ti0, s_tm0, s_br0, s_bd0) =
                                eval_strip_colors(pal, dark, cc_norm, classic_norm);
                            let (s_bg1, s_ti1, s_tm1, s_br1, s_bd1) =
                                eval_strip_colors(alt_pal, !dark, cc_alt, classic_alt);
                            let strip_bg = lerp_hsla(s_bg0, s_bg1, cell_t);
                            let title_color = lerp_hsla(s_ti0, s_ti1, cell_t);
                            let time_color = lerp_hsla(s_tm0, s_tm1, cell_t);
                            let focus_bar = lerp_hsla(s_br0, s_br1, cell_t);
                            let strip_border = lerp_hsla(s_bd0, s_bd1, cell_t);
                            let title_weight = if solid {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::MEDIUM
                            };

                            let mut strip = div()
                                .id(("month-timed-ev", r_idx * 1000 + c_idx * 100 + t_idx))
                                .relative()
                                .when(is_spot_target, |el| el.top(px(spot_lift)))
                                .w_full()
                                .h(px(strip_h))
                                .flex_shrink_0()
                                .rounded(px(self.prefs.card_radius(4.5)))
                                .overflow_hidden()
                                .px_1p5()
                                .cursor(CursorStyle::PointingHand)
                                .bg(strip_bg)
                                .when(strip_border.a > 0.02 && !is_spot_target && !(is_striped && solid), |el| {
                                    el.border_1().border_color(strip_border)
                                })
                                .when(is_striped, |el| {
                                    el.child(paint_diagonal_card_stripes(if solid {
                                        cc.bg.alpha(0.28)
                                    } else {
                                        focus_bar.alpha(if cell_dark { 0.22 } else { 0.14 })
                                    }))
                                })
                                .when(!is_spot_target && is_striped && solid, |el| {
                                    el.border_1().border_color(cc.bg.alpha(0.55))
                                })
                                .when(is_spot_target, |el| {
                                    el.border_2()
                                        .border_color(focus_bar.alpha((0.92 * spot_t).clamp(0.0, 1.0)))
                                        .shadow(vec![
                                            BoxShadow {
                                                color: gpui::white().alpha(
                                                    if cell_dark { 0.24 } else { 0.55 } * spot_t,
                                                ),
                                                offset: point(px(0.0), px(0.0)),
                                                blur_radius: px(0.0),
                                                spread_radius: px(1.0),
                                                inset: true,
                                            },
                                            BoxShadow {
                                                color: focus_bar.alpha(0.28 * spot_t),
                                                offset: point(px(0.0), px(0.0)),
                                                blur_radius: px(5.0),
                                                spread_radius: px(0.0),
                                                inset: true,
                                            },
                                        ])
                                })
                                .hover(|s| {
                                    s.bg(if is_striped {
                                        cc.bg_hover.alpha(if solid {
                                            if cell_dark { 0.36 } else { 0.32 }
                                        } else if cell_dark {
                                            0.50
                                        } else {
                                            0.54
                                        })
                                    } else {
                                        cc.bg_hover
                                    })
                                })
                                .when(strip_opacity < 0.999, |el| el.opacity(strip_opacity));

                            if plan.stacked {
                                if time_after_title {
                                    // 极窄列「时间置后」：上方竖条+整宽标题，底部右对齐时间
                                    strip = strip
                                        .py(px(TIMED_PAD_Y))
                                        .flex()
                                        .flex_col()
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .items_start()
                                                .gap(px(4.0))
                                                .when(!solid, |el| {
                                                    el.child(
                                                        div()
                                                            .mt(px(1.5))
                                                            .w(px(2.5))
                                                            .h(px(10.5))
                                                            .rounded(px(self
                                                                .prefs
                                                                .card_radius(999.0)))
                                                            .flex_shrink_0()
                                                            .bg(focus_bar),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .max_h(px(
                                                            plan.alloc_lines as f32 * TIMED_LINE_H
                                                                + 0.5,
                                                        ))
                                                        .overflow_hidden()
                                                        .text_size(px(10.5))
                                                        .line_height(px(TIMED_LINE_H))
                                                        .font_weight(title_weight)
                                                        .text_color(title_color)
                                                        .when(plan.alloc_lines == 1, |s| {
                                                            s.truncate()
                                                        })
                                                        .when(is_done, |s| s.line_through())
                                                        .child(title_str),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .h(px(TIMED_STACKED_HDR_H))
                                                .flex_shrink_0()
                                                .items_center()
                                                .justify_end()
                                                .child(
                                                    div()
                                                        .text_size(px(9.0))
                                                        .font_medium()
                                                        .text_color(time_color)
                                                        .child(time_str),
                                                ),
                                        );
                                } else {
                                    // 极窄列「时间置前」：顶部「圆点 + 时间」，下方整宽多行标题
                                    strip = strip
                                        .py(px(TIMED_PAD_Y))
                                        .flex()
                                        .flex_col()
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .h(px(TIMED_STACKED_HDR_H))
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap_1()
                                                .when(!solid, |el| {
                                                    el.child(
                                                        div()
                                                            .w(px(5.0))
                                                            .h(px(5.0))
                                                            .rounded(px(999.0))
                                                            .flex_shrink_0()
                                                            .bg(focus_bar),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(9.0))
                                                        .font_medium()
                                                        .text_color(time_color)
                                                        .child(time_str),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .max_h(px(
                                                    plan.alloc_lines as f32 * TIMED_LINE_H + 0.5,
                                                ))
                                                .overflow_hidden()
                                                .text_size(px(10.5))
                                                .line_height(px(TIMED_LINE_H))
                                                .font_weight(title_weight)
                                                .text_color(title_color)
                                                .when(plan.alloc_lines == 1, |s| s.truncate())
                                                .when(is_done, |s| s.line_through())
                                                .child(title_str),
                                        );
                                }
                            } else if time_after_title {
                                // 参考图样式：[ | 竖色条 ] [ 标题（支持多行自然折行） ] [ 时间右对齐首行 ]
                                strip = strip
                                    .when(is_multiline, |el| {
                                        el.py(px(TIMED_PAD_Y)).flex().items_start().gap(px(4.5))
                                    })
                                    .when(!is_multiline, |el| {
                                        el.flex().items_center().gap(px(4.5))
                                    })
                                    .when(!solid, |el| {
                                        el.child(
                                            div()
                                                .when(is_multiline, |d| d.mt(px(1.5)))
                                                .w(px(2.5))
                                                .h(px(10.5))
                                                .rounded(px(self.prefs.card_radius(999.0)))
                                                .flex_shrink_0()
                                                .bg(focus_bar),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .when(is_multiline, |d| {
                                                d.max_h(px(
                                                    plan.alloc_lines as f32 * TIMED_LINE_H + 0.5,
                                                ))
                                                .overflow_hidden()
                                                .line_height(px(TIMED_LINE_H))
                                            })
                                            .when(!is_multiline, |d| d.truncate())
                                            .text_size(px(10.5))
                                            .font_weight(title_weight)
                                            .text_color(title_color)
                                            .when(is_done, |s| s.line_through())
                                            .child(title_str),
                                    )
                                    .child(
                                        div()
                                            .when(is_multiline, |d| {
                                                d.h(px(TIMED_LINE_H)).flex().items_center()
                                            })
                                            .flex_shrink_0()
                                            .text_size(px(9.5))
                                            .font_medium()
                                            .text_color(time_color)
                                            .child(time_str),
                                    );
                            } else if is_multiline {
                                // 常规/宽列多行「时间置前」：左侧「圆点 + 时间」与标题首行基线齐平，右侧标题自然折行对齐
                                strip = strip
                                    .py(px(TIMED_PAD_Y))
                                    .flex()
                                    .items_start()
                                    .gap_1()
                                    .when(!solid, |el| {
                                        el.child(
                                            div()
                                                .mt(px(4.0))
                                                .w(px(5.5))
                                                .h(px(5.5))
                                                .rounded(px(999.0))
                                                .flex_shrink_0()
                                                .bg(focus_bar),
                                        )
                                    })
                                    .child(
                                        div()
                                            .h(px(TIMED_LINE_H))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .text_size(px(9.5))
                                            .font_medium()
                                            .text_color(time_color)
                                            .child(time_str),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .max_h(px(
                                                plan.alloc_lines as f32 * TIMED_LINE_H + 0.5,
                                            ))
                                            .overflow_hidden()
                                            .text_size(px(10.5))
                                            .line_height(px(TIMED_LINE_H))
                                            .font_weight(title_weight)
                                            .text_color(title_color)
                                            .when(is_done, |s| s.line_through())
                                            .child(title_str),
                                    );
                            } else {
                                // 单行紧致态「时间置前」：保持原生高密度排布与省略号兜底
                                strip = strip
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(!solid, |el| {
                                        el.child(
                                            div()
                                                .w(px(5.5))
                                                .h(px(5.5))
                                                .rounded(px(999.0))
                                                .flex_shrink_0()
                                                .bg(focus_bar),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(9.5))
                                            .font_medium()
                                            .text_color(time_color)
                                            .child(time_str),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(10.5))
                                            .font_weight(title_weight)
                                            .text_color(title_color)
                                            .truncate()
                                            .when(is_done, |s| s.line_through())
                                            .child(title_str),
                                    )
                                    .when(is_exception, |el| {
                                        el.child(
                                            Icon::new(IconName::Repeat2)
                                                .size(px(9.0))
                                                .text_color(time_color.alpha(0.45)),
                                        )
                                    });
                            }

                            strip_els.push(
                                strip
                                    .when(
                                        is_exception && (plan.stacked || time_after_title || is_multiline),
                                        |el| {
                                            el.child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.5))
                                                    .right(px(3.0))
                                                    .child(
                                                        Icon::new(IconName::Repeat2)
                                                            .size(px(8.5))
                                                            .text_color(time_color.alpha(0.45)),
                                                    ),
                                            )
                                        },
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, mouse_ev: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(ev_data) =
                                                this.find_event_by_id(&ev_id_drag).cloned()
                                            {
                                                this.start_month_event_drag(
                                                    ev_data,
                                                    day,
                                                    mouse_ev,
                                                    cx,
                                                );
                                            }
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, mouse_ev: &MouseDownEvent, window, cx| {
                                            if !this.drag.as_ref().is_some_and(|d| d.active) {
                                                cx.stop_propagation();
                                                this.handle_event_right_click(
                                                    &ev_id_rclick,
                                                    Some(day),
                                                    mouse_ev.position,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                    )
                                    .when(spot_dim, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .bg(cell_pal.bg_window.alpha(0.30 * spot_t)),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                        MonthTimedItem::SecondaryCluster { count, .. } => {
                            cursor_y += TIMED_STRIP_H + TIMED_GAP_PX;
                            let label = UiText::secondary_cluster_label(lang, *count);
                            let spot_t = spot_ref.map(|(_, _, t, _)| t).unwrap_or(0.0);
                            let spot_dim = spot_ref.is_some();
                            strip_els.push(
                                div()
                                    .id(("month-sec-cluster", r_idx * 1000 + c_idx * 100 + t_idx))
                                    .relative()
                                    .w_full()
                                    .h(px(TIMED_STRIP_H))
                                    .flex_shrink_0()
                                    .rounded(px(self.prefs.card_radius(4.5)))
                                    .overflow_hidden()
                                    .when(spot_dim, |el| el.opacity(1.0 - 0.68 * spot_t))
                                    .px_1p5()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .cursor_pointer()
                                    .bg(hdr_pill_bg)
                                    .hover(|s| {
                                        s.bg(if is_glass {
                                            cell_g.row_selected
                                        } else {
                                            cell_pal.bg_hover
                                        })
                                    })
                                    .child(
                                        div()
                                            .w(px(4.5))
                                            .h(px(4.5))
                                            .rounded(px(999.0))
                                            .flex_shrink_0()
                                            .bg(hdr_overflow_text.alpha(0.75)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(10.0))
                                            .font_medium()
                                            .text_color(hdr_overflow_text)
                                            .truncate()
                                            .child(label),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, mouse_ev: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.open_day_peek(day, mouse_ev.position, cx);
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(|this, _, _, cx| {
                                            if !this.drag.as_ref().is_some_and(|d| d.active) {
                                                cx.stop_propagation();
                                            }
                                        }),
                                    )
                                    .when(spot_dim, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .bg(cell_pal.bg_window.alpha(0.30 * spot_t)),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                    }
                }

                if hidden_total > 0 && !overflow_in_header {
                    let overflow_label = UiText::month_overflow_label(lang, hidden_total);
                    strip_els.push(
                        div()
                            .id(("month-overflow", r_idx * 7 + c_idx))
                            .w_full()
                            .h(px(17.0))
                            .flex_shrink_0()
                            .rounded(px(4.0))
                            .px_1p5()
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(if is_glass {
                                    cell_g.row_hover
                                } else {
                                    cell_pal.bg_hover
                                })
                            })
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_semibold()
                                    .text_color(hdr_overflow_text)
                                    .child(overflow_label),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, mouse_ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.open_day_peek(day, mouse_ev.position, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    if !this.drag.as_ref().is_some_and(|d| d.active) {
                                        cx.stop_propagation();
                                    }
                                }),
                            )
                            .into_any_element(),
                    );
                }

                cell_els.push(
                    v_flex()
                        .id(("month-cell", r_idx * 7 + c_idx))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .when(c_idx > 0, |el| el.border_l_1().border_color(left_border_col))
                        .when(cell_toggled, |el| el.bg(cell_bg_interp))
                        .when(!cell_toggled && is_weekend, |el| el.bg(normal_cell_bg))
                        // 反转态单元格极细内描边（随开/关动画平滑浮现与淡出，界限清晰不生硬）
                        .when(cell_t > 0.01, |el| {
                            el.shadow(vec![BoxShadow {
                                color: alt_pal.border.alpha(0.52 * cell_t),
                                offset: point(px(0.0), px(0.0)),
                                blur_radius: px(0.0),
                                spread_radius: px(1.0),
                                inset: true,
                            }])
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                this.selected_date = day;
                                if ev.click_count >= 2 {
                                    this.open_new_event(
                                        day,
                                        9 * 60,
                                        10 * 60,
                                        Some(ev.position),
                                        window,
                                        cx,
                                    );
                                } else {
                                    cx.notify();
                                }
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                if !this.drag.as_ref().is_some_and(|d| d.active) {
                                    cx.stop_propagation();
                                    this.open_day_marker_popover(day, ev.position, true, cx);
                                }
                            }),
                        )
                        // 单元格内拖拽目标高亮框（不拦截指针事件）
                        .when(is_drag_target, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset(px(1.5))
                                    .rounded(px(6.0))
                                    .bg(cell_pal
                                        .today_badge_bg
                                        .alpha(if cell_dark { 0.16 } else { 0.09 }))
                                    .border_1()
                                    .border_color(cell_pal.today_badge_bg.alpha(0.50)),
                            )
                        })
                        // 空间缩放变形落地 240ms 柔和焦点光环（遵守 reduce_motion，零交互拦截）
                        .when(focal_pulse > 0.004, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset(px(1.5))
                                    .rounded(px(7.0))
                                    .bg(cell_pal.today_badge_bg.alpha(
                                        (if cell_dark { 0.16 } else { 0.10 }) * focal_pulse,
                                    ))
                                    .border_1()
                                    .border_color(
                                        cell_pal.today_badge_bg.alpha(0.55 * focal_pulse),
                                    ),
                            )
                        })
                        // 顶行：左侧对称天气 + 农历标签，右侧自定义日期图标 + 紧凑溢出角标 + 日期圆标（零增高）
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(CELL_HEADER_H))
                                .flex_shrink_0()
                                .px_1p5()
                                .items_center()
                                .justify_between()
                                .gap_1()
                                .when(hide_adjacent_cell, |el| el.opacity(0.0))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap(px(4.5))
                                        .when_some(day_weather, |el, w| {
                                            let (w_ic, w_col) =
                                                weather_icon_and_color(w.kind, cell_dark);
                                            let show_temp = !show_lunar || col_w >= 118.0;
                                            el.child(
                                                h_flex()
                                                    .flex_shrink_0()
                                                    .items_center()
                                                    .gap(px(2.0))
                                                    .when(!in_month, |s| s.opacity(0.48))
                                                    .child(
                                                        Icon::new(w_ic)
                                                            .size(px(11.5))
                                                            .text_color(w_col),
                                                    )
                                                    .when(show_temp, |t| {
                                                        t.child(
                                                            div()
                                                                .text_size(px(9.5))
                                                                .font_medium()
                                                                .text_color(hdr_text_secondary)
                                                                .child(w.short_temp()),
                                                        )
                                                    }),
                                            )
                                        })
                                        .when(show_lunar, |el| {
                                            el.child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(9.5))
                                                    .font_weight(if is_lunar_accent {
                                                        gpui::FontWeight::MEDIUM
                                                    } else {
                                                        gpui::FontWeight::NORMAL
                                                    })
                                                    .text_color(if is_lunar_accent {
                                                        hdr_lunar_accent
                                                    } else {
                                                        hdr_lunar_normal
                                                    })
                                                    .truncate()
                                                    .when(!in_month, |s| {
                                                        s.opacity(if cell_dark { 0.54 } else { 0.44 })
                                                    })
                                                    .child(lunar_text),
                                            )
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap_1()
                                        .when_some(day_icon, |el, ic| {
                                            el.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .when(!in_month, |s| s.opacity(0.48))
                                                    .child(
                                                        Icon::new(ic)
                                                            .size(px(12.0))
                                                            .text_color(cell_pal.today_badge_bg),
                                                    ),
                                            )
                                        })
                                        .when(overflow_in_header, |el| {
                                            let overflow_label =
                                                UiText::month_overflow_label(lang, hidden_total);
                                            el.child(
                                                div()
                                                    .id(("month-overflow-hdr", r_idx * 7 + c_idx))
                                                    .px_1()
                                                    .h(px(17.0))
                                                    .rounded(px(4.0))
                                                    .flex()
                                                    .items_center()
                                                    .cursor_pointer()
                                                    .bg(hdr_pill_bg)
                                                    .hover(|s| {
                                                        s.bg(if is_glass {
                                                            cell_g.row_selected
                                                        } else {
                                                            cell_pal.bg_hover
                                                        })
                                                    })
                                                    .text_size(px(9.5))
                                                    .font_semibold()
                                                    .text_color(hdr_overflow_text)
                                                    .child(overflow_label)
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(
                                                            move |this,
                                                                  mouse_ev: &MouseDownEvent,
                                                                  _,
                                                                  cx| {
                                                                cx.stop_propagation();
                                                                this.open_day_peek(
                                                                    day,
                                                                    mouse_ev.position,
                                                                    cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .on_mouse_down(
                                                        MouseButton::Right,
                                                        cx.listener(|this, _, _, cx| {
                                                            if !this
                                                                .drag
                                                                .as_ref()
                                                                .is_some_and(|d| d.active)
                                                            {
                                                                cx.stop_propagation();
                                                            }
                                                        }),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(("month-day-badge", r_idx * 7 + c_idx))
                                                .min_w(px(22.0))
                                                .h(px(22.0))
                                                .px(px(if day.day() == 1 { 5.5 } else { 0.0 }))
                                                .rounded(px(999.0))
                                                .bg(if is_today {
                                                    cell_pal.today_badge_bg
                                                } else if is_selected {
                                                    if is_glass {
                                                        cell_g.row_selected
                                                    } else {
                                                        cell_pal.bg_pill
                                                    }
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(!is_today, |el| {
                                                    el.hover(|s| {
                                                        s.bg(if is_glass {
                                                            cell_g.row_hover
                                                        } else {
                                                            cell_pal.bg_hover
                                                        })
                                                    })
                                                })
                                                .when(!in_month && !is_today, |el| {
                                                    el.opacity(match adjacent_mode {
                                                        MonthAdjacentEvents::Show => {
                                                            if cell_dark { 0.74 } else { 0.62 }
                                                        }
                                                        MonthAdjacentEvents::Fade => {
                                                            if cell_dark { 0.54 } else { 0.42 }
                                                        }
                                                        MonthAdjacentEvents::Hide => 0.0,
                                                    })
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .font_semibold()
                                                .text_color(if is_today {
                                                    cell_pal.today_badge_fg
                                                } else if is_weekend && !is_selected {
                                                    hdr_text_secondary
                                                } else {
                                                    hdr_text_primary
                                                })
                                                .child(day_label)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(
                                                        move |this,
                                                              mouse_ev: &MouseDownEvent,
                                                              _,
                                                              cx| {
                                                            cx.stop_propagation();
                                                            this.selected_date = day;
                                                            if mouse_ev.click_count >= 2 {
                                                                this.drill_to_day_grid(day, cx);
                                                            } else {
                                                                cx.notify();
                                                            }
                                                        },
                                                    ),
                                                )
                                                .on_mouse_down(
                                                    MouseButton::Right,
                                                    cx.listener(|this, _, _, cx| {
                                                        if !this
                                                            .drag
                                                            .as_ref()
                                                            .is_some_and(|d| d.active)
                                                        {
                                                            cx.stop_propagation();
                                                        }
                                                    }),
                                                ),
                                        ),
                                ),
                        )
                        // 日程条容器（按本列实际全天占用让位）
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .px(px(2.5))
                                .pt(px(2.0 + col_max_ad_lane as f32 * ALL_DAY_LANE_H))
                                .gap(px(TIMED_GAP_PX))
                                .when(!in_month && adjacent_mode == MonthAdjacentEvents::Fade, |el| {
                                    el.opacity(0.42)
                                })
                                .children(strip_els),
                        )
                        .into_any_element(),
                );
            }

            week_rows.push(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(r_idx > 0, |el| el.border_t_1().border_color(pal.grid_line))
                    .child(h_flex().w_full().h_full().children(cell_els))
                    .children(span_els)
                    .into_any_element(),
            );
        }

        if !new_blobs.is_empty() {
            self.glass_blobs.borrow_mut().extend(new_blobs);
        }

        v_flex()
            .id("month-view-root")
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .on_scroll(cx.listener(Self::handle_month_wheel_scroll))
            .on_pinch(cx.listener(Self::handle_calendar_pinch))
            // 星期列头
            .child(
                h_flex()
                    .w_full()
                    .h(px(WEEKDAY_HEADER_H))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .children(txt.mini_weekdays.into_iter().enumerate().map(|(i, wd)| {
                        let is_weekend = i == 5 || i == 6;
                        div()
                            .flex_1()
                            .h_full()
                            .pr(px(12.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_xs()
                            .font_medium()
                            .text_color(if is_weekend {
                                pal.text_muted.alpha(0.75)
                            } else {
                                pal.text_muted
                            })
                            .child(wd)
                    })),
            )
            // 5–6 周等高主体网格（内置 BoundsTracker 供跨日拖拽精确投影，翻月时沿方向平滑滑入零漂移）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .relative()
                            .when(scroll_vertical, |el| el.top(px(nav_x)))
                            .when(!scroll_vertical, |el| el.left(px(nav_x)))
                            .w_full()
                            .h_full()
                            .opacity(nav_op)
                            .children(week_rows),
                    )
                    .child(self.month_grid_bounds.overlay()),
            )
            .into_any_element()
    }

    /// 共享单日溢出 / 速览浮层（支持液态玻璃与极简双主题、新建与打开当天、点击日程直接编辑）。
    pub(crate) fn render_day_peek_popover(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_open = self.day_peek.is_some();
        if !is_open && open_t <= 0.03 {
            return None;
        }
        let (day, anchor, opened_at) = self.day_peek.or(self.day_peek_last)?;
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let show_lunar = self.prefs.show_lunar;
        let is_today = day == self.today;

        let visible_rc = self.visible_events_rc();
        let day_events =
            events_for_day_sorted(&visible_rc, day, self.prefs.month_sort_order);

        let ot = if reduce { 1.0 } else { open_t.clamp(0.0, 1.0) };
        let elapsed = if reduce {
            None
        } else {
            Some(opened_at.elapsed().as_secs_f32())
        };
        if !reduce && elapsed.is_some_and(|e| e < 0.42) {
            window.request_animation_frame();
        }
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.025, 5.0, reduce);
        let (l_y, l_o) = cascade_in(elapsed, 1, 0.030, 7.0, reduce);

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(360.0);
        let vp_h = f32::from(vp.height).max(280.0);
        let pop_w = 300.0_f32;
        let list_est_h = if day_events.is_empty() {
            58.0
        } else {
            (day_events.len() as f32 * 42.0 + 12.0).min(300.0)
        };
        let est_h = (62.0 + list_est_h).min((vp_h - 32.0).max(120.0));
        let margin = 12.0_f32;

        let raw_x = f32::from(anchor.x) + 10.0;
        let left = if raw_x + pop_w + margin > vp_w {
            (f32::from(anchor.x) - pop_w - 10.0).max(margin)
        } else {
            raw_x.max(margin)
        }
        .min((vp_w - pop_w - margin).max(margin));
        let raw_y = f32::from(anchor.y) - 18.0;
        let min_top = 54.0_f32;
        let top = raw_y.clamp(min_top, (vp_h - est_h - margin).max(min_top));
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - smoothstep(0.0, 1.0, ot)) * 8.0
        };

        let date_title = format!("{}月{}日", day.month(), day.day());
        let weekday_str = weekday_long(day, lang);
        let lunar_str = show_lunar.then(|| lunar_short_label(day, lang));

        Some(
            div()
                .id("day-peek-backdrop")
                .absolute()
                .inset_0()
                .when(is_open, |el| {
                    el.occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                if ev.click_count >= 2 {
                                    if let Some((day, anchor, _)) = this.day_peek {
                                        if f32::from(ev.position.x - anchor.x).abs() <= 14.0
                                            && f32::from(ev.position.y - anchor.y).abs() <= 14.0
                                        {
                                            this.drill_to_day_grid(day, cx);
                                            return;
                                        }
                                    }
                                }
                                this.close_day_peek(cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.close_day_peek(cx);
                            }),
                        )
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            this.close_day_peek(cx);
                        }))
                })
                .child(
                    v_flex()
                        .id("day-peek-card")
                        .absolute()
                        .left(px(left))
                        .top(px(top + slide_y))
                        .w(px(pop_w))
                        .rounded(px(16.0))
                        .overflow_hidden()
                        .when(is_glass, |el| {
                            el.bg(g.popover_bg)
                                .border_1()
                                .border_color(g.border)
                                .shadow(glass_panel_shadows(&g))
                        })
                        .when(!is_glass, |el| {
                            el.bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .shadow_xl()
                        })
                        .opacity(smoothstep(0.0, 0.78, ot))
                        .when(is_open, |el| {
                            el.occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                        })
                        .when(is_glass, |el| {
                            let blobs = self.glass_blobs.borrow();
                            el.child(render_glass_ambient_layer(
                                left,
                                top + slide_y,
                                pop_w,
                                est_h,
                                16.0,
                                42.0,
                                if dark { 0.30 } else { 0.36 },
                                &blobs,
                                reduce,
                            ))
                            .child(render_glass_top_rim(12.0, g.rim_light))
                        })
                        // 顶部日期标题与快捷操作
                        .child(
                            h_flex()
                                .relative()
                                .top(px(h_y))
                                .opacity(h_o)
                                .w_full()
                                .px_3p5()
                                .pt_3()
                                .pb_2p5()
                                .border_b_1()
                                .border_color(if is_glass { g.divider } else { pal.border })
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(1.5))
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_bold()
                                                .text_color(if is_today {
                                                    pal.today_badge_bg
                                                } else {
                                                    pal.text_primary
                                                })
                                                .truncate()
                                                .child(date_title),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(pal.text_muted)
                                                        .child(weekday_str),
                                                )
                                                .when_some(lunar_str, |el, l| {
                                                    el.child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(pal.text_muted.alpha(0.78))
                                                            .child(l),
                                                    )
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .id("day-peek-add")
                                                .w(px(26.0))
                                                .h(px(26.0))
                                                .rounded(px(999.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .bg(if is_glass {
                                                    g.button_bg
                                                } else {
                                                    pal.bg_pill
                                                })
                                                .border_1()
                                                .border_color(if is_glass {
                                                    g.border
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(is_open, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| {
                                                            s.bg(if is_glass {
                                                                g.button_hover
                                                            } else {
                                                                pal.bg_hover
                                                            })
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.close_day_peek(cx);
                                                                this.open_new_event(
                                                                    day,
                                                                    9 * 60,
                                                                    10 * 60,
                                                                    Some(anchor),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                })
                                                .child(
                                                    Icon::new(IconName::Plus)
                                                        .size(px(13.0))
                                                        .text_color(pal.text_primary),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("day-peek-open-day")
                                                .h(px(26.0))
                                                .px_2()
                                                .rounded(px(999.0))
                                                .flex()
                                                .items_center()
                                                .gap(px(2.0))
                                                .bg(if is_glass {
                                                    g.button_bg
                                                } else {
                                                    pal.bg_pill
                                                })
                                                .border_1()
                                                .border_color(if is_glass {
                                                    g.border
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(is_open, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| {
                                                            s.bg(if is_glass {
                                                                g.button_hover
                                                            } else {
                                                                pal.bg_hover
                                                            })
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.close_day_peek(cx);
                                                                this.drill_to_day_grid(day, cx);
                                                            },
                                                        ))
                                                })
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_medium()
                                                        .text_color(pal.text_primary)
                                                        .child(txt.cal_open_day),
                                                )
                                                .child(
                                                    Icon::new(IconName::ChevronRight)
                                                        .size(px(11.0))
                                                        .text_color(pal.text_muted),
                                                ),
                                        ),
                                ),
                        )
                        // 当日全部日程滚动列表
                        .child(
                            div()
                                .relative()
                                .top(px(l_y))
                                .opacity(l_o)
                                .w_full()
                                .child(
                                    div()
                                        .id("day-peek-events-scroll")
                                        .w_full()
                                        .max_h(px(300.0))
                                        .overflow_y_scrollbar()
                                        .child(if day_events.is_empty() {
                                    v_flex()
                                        .w_full()
                                        .py_5()
                                        .gap_2()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(pal.text_muted)
                                                .child(txt.cal_no_events),
                                        )
                                        .child(
                                            h_flex()
                                                .id("day-peek-empty-create")
                                                .h(px(28.0))
                                                .px_3()
                                                .rounded(px(999.0))
                                                .bg(pal.today_badge_bg)
                                                .when(is_open, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| {
                                                            s.bg(pal.today_badge_bg.alpha(0.90))
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.close_day_peek(cx);
                                                                this.open_new_event(
                                                                    day,
                                                                    9 * 60,
                                                                    10 * 60,
                                                                    Some(anchor),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                })
                                                .items_center()
                                                .gap_1()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(gpui::white())
                                                .child(Icon::new(IconName::Plus).size(px(12.0)))
                                                .child(txt.new_event),
                                        )
                                        .into_any_element()
                                } else {
                                    v_flex()
                                        .w_full()
                                        .p_1p5()
                                        .gap(px(2.0))
                                        .children(day_events.into_iter().enumerate().map(
                                            |(idx, ev)| {
                                                let cc = pal.card(ev.color, dark);
                                                let is_done = ev.completed;
                                                let is_exception = !ev.recurrence.is_recurring()
                                                    && ev.is_recurring_exception();
                                                let time_label = if ev.all_day {
                                                    txt.all_day.to_string()
                                                } else {
                                                    format_minutes(ev.start_min)
                                                };
                                                let ev_id = ev.id.clone();

                                                div()
                                                    .id(("day-peek-ev", idx))
                                                    .w_full()
                                                    .px_2p5()
                                                    .py_2()
                                                    .rounded(px(self.prefs.card_radius(8.0)))
                                                    .flex()
                                                    .items_center()
                                                    .gap_2p5()
                                                    .when(is_open, |el| {
                                                        el.cursor_pointer().hover(|s| {
                                                            s.bg(if is_glass {
                                                                g.row_hover
                                                            } else {
                                                                pal.bg_hover
                                                            })
                                                        })
                                                    })
                                                    .when(is_done, |el| el.opacity(0.55))
                                                    .child(
                                                        div()
                                                            .w(px(3.0))
                                                            .h(px(22.0))
                                                            .rounded(px(self
                                                                .prefs
                                                                .card_radius(999.0)))
                                                            .flex_shrink_0()
                                                            .bg(cc.bar),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(pal.text_primary)
                                                            .truncate()
                                                            .when(is_done, |s| s.line_through())
                                                            .child(ev.title),
                                                    )
                                                    .when(is_exception, |el| {
                                                        el.child(
                                                            Icon::new(IconName::Repeat2)
                                                                .size(px(10.5))
                                                                .text_color(
                                                                    pal.text_muted.alpha(0.45),
                                                                ),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_size(px(11.0))
                                                            .font_medium()
                                                            .text_color(pal.text_muted)
                                                            .child(time_label),
                                                    )
                                                    .when(is_open, |el| {
                                                        el.on_click(cx.listener(
                                                            move |this,
                                                                  click: &ClickEvent,
                                                                  window,
                                                                  cx| {
                                                                let pos = click.position();
                                                                this.close_day_peek(cx);
                                                                this.open_edit_event_on(
                                                                    &ev_id,
                                                                    Some(day),
                                                                    Some(pos),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                    })
                                            },
                                        ))
                                        .into_any_element()
                                }),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// 月视图跨日拖拽日程或任一视图拖入右侧待办抽屉时跟随指针的轻盈悬浮胶囊（不遮挡指针命中测试）。
    pub(crate) fn render_floating_month_drag_ghost(
        &self,
        pal: Day0Palette,
        window: &Window,
    ) -> Option<AnyElement> {
        let session = self.drag.as_ref().filter(|s| s.active)?;
        let (event, target_date, hover_todo_drawer) = match &session.kind {
            DragKind::MoveMonthEvent {
                event,
                target_date,
                hover_todo_drawer,
                ..
            } => (event, *target_date, *hover_todo_drawer),
            DragKind::MoveEvent {
                event,
                hover_todo_drawer: true,
                ..
            }
            | DragKind::MoveAllDay {
                event,
                hover_todo_drawer: true,
                ..
            } => (event, None, true),
            _ => return None,
        };

        let dark = self.prefs.dark_mode;
        let cc = pal.card_styled(
            event.color,
            dark,
            self.prefs.card_style.resolve_for(event.solid_accent),
        );
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(360.0);
        let vp_h = f32::from(vp.height).max(280.0);
        let chip: Option<(String, bool)> = if hover_todo_drawer {
            let txt = UiText::of(self.prefs.lang);
            let label = if event.todo_id.is_some() {
                txt.todo_return_drop
            } else if event.recurrence.is_recurring() {
                txt.todo_copy_drop
            } else {
                txt.todo_convert_drop
            };
            Some((label.to_string(), true))
        } else {
            target_date.map(|td| (format!("{}/{}", td.month(), td.day()), false))
        };
        let chip_w = chip
            .as_ref()
            .map(|(s, _)| estimate_pill_width(s, 10.0, 6.0) + 8.0)
            .unwrap_or(0.0);
        let est_w = (estimate_pill_width(&event.title, 12.0, 10.0) + 18.0 + chip_w)
            .clamp(96.0, 240.0);
        let est_h = 34.0_f32;
        let cur_x = f32::from(session.current_pos.x);
        let cur_y = f32::from(session.current_pos.y);
        let x = if cur_x + 12.0 + est_w > vp_w - 12.0 {
            (cur_x - est_w - 10.0).max(12.0)
        } else {
            (cur_x + 12.0).max(12.0)
        };
        let y = (cur_y + 12.0).clamp(52.0, (vp_h - est_h - 12.0).max(52.0));

        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(est_w))
                .px_2p5()
                .py_1p5()
                .rounded(px(self.prefs.card_radius(8.0)))
                .bg(cc.bg)
                .border_1()
                .border_color(if hover_todo_drawer {
                    pal.today_badge_bg.alpha(0.72)
                } else {
                    cc.bar.alpha(0.72)
                })
                .shadow_lg()
                .opacity(0.94)
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(3.0))
                        .h(px(14.0))
                        .rounded(px(999.0))
                        .flex_shrink_0()
                        .bg(if hover_todo_drawer {
                            pal.today_badge_bg
                        } else {
                            cc.bar
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_semibold()
                        .text_color(cc.title)
                        .truncate()
                        .child(event.title.clone()),
                )
                .when_some(chip, |el, (label, is_todo_action)| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(if is_todo_action {
                                pal.today_badge_bg
                            } else {
                                cc.bar.alpha(if dark { 0.28 } else { 0.16 })
                            })
                            .text_size(px(10.0))
                            .font_semibold()
                            .text_color(if is_todo_action {
                                pal.today_badge_fg
                            } else {
                                cc.title
                            })
                            .child(label),
                    )
                })
                .into_any_element(),
        )
    }
}

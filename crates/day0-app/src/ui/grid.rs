use std::sync::Arc;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window, div, point,
    prelude::FluentBuilder, px, relative,
};
use gpui_base::spring;
use gpui_component::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::layout::{
    AllDaySpan, GridBlockKind, PlacedGridBlock, compute_drag_create_range, layout_all_day,
    layout_day_timed, snap_minutes, y_to_exact_minutes,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    CalendarColor, CalendarEvent, CardStyle, Recurrence, format_duration_ms, format_duration_short,
    format_minutes, weekday_short,
};
use day0_core::nlp::SlotCandidate;
use day0_core::screen_time::{ScreenTimeBlock, ScreenTimeDayData};

use crate::assets::{event_icon_by_key, resolve_event_icon};
use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, MAX_HOUR_HEIGHT, MIN_HOUR_HEIGHT, TIME_GUTTER_W};
use crate::ui::drag::{DragKind, DragSession};
use crate::ui::i18n::UiText;
use crate::ui::liquid_pill::{
    ActivePillTarget, CardEdgeGeom, rebalance_preferred_right, render_liquid_pill_overlay,
};
use crate::ui::motion::{SPRING_CONTROL, SPRING_OVER, estimate_pill_width, smoothstep};
use crate::ui::nl_composer::{NlMode, candidate_tier_colors};

const VIRTUAL_DRAG_ID: &str = "__drag_virtual__";

#[derive(Clone, Copy)]
struct AnimatedPlacedBlock {
    left_pct: f32,
    width_pct: f32,
    top: f32,
    height: f32,
    is_active_drag: bool,
    show_resize_dur: bool,
    dur_pill_fits: bool,
}

/// 精确校验卡片右下角极简时长胶囊是否存在零遮挡留白空间：
/// - 必须同时满足横宽余量（窄列卡胶囊不占满底宽）及所有折行标题文字下方留白（绝不盖住文字）。
fn resize_dur_pill_fits(
    event: &CalendarEvent,
    card_w: f32,
    card_h: f32,
    pill_w: f32,
    solid_style: bool,
    vertical_gap: f32,
) -> bool {
    if card_w < pill_w + 18.0 {
        return false;
    }

    let is_todo_block = event.todo_id.is_some();
    let is_virtual = event.id == VIRTUAL_DRAG_ID;
    let recurring = event.recurrence.is_recurring();

    let text_avail_w = if solid_style {
        let auto_icon = if is_todo_block {
            event.icon.as_deref().and_then(event_icon_by_key)
        } else {
            resolve_event_icon(event.icon.as_deref(), &event.title)
        };
        let chk_w = if is_todo_block && !is_virtual { 18.0 } else { 0.0 };
        let icon_w = if auto_icon.is_some() { 17.5 } else { 0.0 };
        let rec_w = if recurring { 15.5 } else { 0.0 };
        (card_w - 15.0 - chk_w - icon_w - rec_w).max(12.0)
    } else {
        let custom_icon = event.icon.as_deref().and_then(event_icon_by_key);
        let chk_w = if is_todo_block && !is_virtual { 17.0 } else { 0.0 };
        let icon_w = if custom_icon.is_some() { 16.0 } else { 0.0 };
        (card_w - 18.0 - chk_w - icon_w).max(12.0)
    };

    let char_w = |ch: char| -> f32 {
        if ch == ' ' {
            3.8
        } else if ch.is_ascii() {
            7.2
        } else {
            12.4
        }
    };
    let mut lines = 1usize;
    let mut line_w = 0.0_f32;
    let mut chars = event.title.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\n' {
            lines += 1;
            line_w = 0.0;
            continue;
        }
        if ch == ' ' {
            line_w += char_w(' ');
            continue;
        }
        // 连续 ASCII 单词按整体换行（与 DirectWrite 英文折行一致），CJK 逐字折行
        if ch.is_ascii() {
            let mut word_w = char_w(ch);
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii() && nc != ' ' && nc != '\n' {
                    word_w += char_w(nc);
                    chars.next();
                } else {
                    break;
                }
            }
            if line_w > 0.0 && line_w + word_w > text_avail_w {
                lines += 1;
                line_w = 0.0;
            }
            if word_w > text_avail_w {
                let extra = ((word_w / text_avail_w).ceil() as usize).saturating_sub(1);
                lines += extra;
                line_w = word_w - (extra as f32) * text_avail_w;
            } else {
                line_w += word_w;
            }
        } else {
            let cw = char_w(ch);
            if line_w > 0.0 && line_w + cw > text_avail_w {
                lines += 1;
                line_w = cw;
            } else {
                line_w += cw;
            }
        }
    }

    let content_bottom = if solid_style {
        5.5 + (lines as f32) * 15.5
    } else {
        20.0 + (lines as f32) * 15.5
    };
    // 右下角胶囊高 17px + 底距 4.5px = 21.5px，叠加与末行文字之间的安全留白 vertical_gap
    card_h >= content_bottom + 21.5 + vertical_gap
}

#[derive(Clone, Copy)]
struct ResizeDurPillAnim {
    vis: f32,
    width: f32,
}

impl Day0App {
    /// 构造实时拖拽或草稿编辑生效后的虚拟事件列表：
    /// 1. 拖拽期间驱动冲突分列实时弹簧避让；
    /// 2. 拖拉/双击新建松手后，草稿卡片继续以相同 ID 停留在时间轴上（改标题/时间/颜色实时联动网格）。
    /// 返回 `(live_events, active_timed_drag_id, active_day, is_resize_bottom, show_resize_dur)`。
    fn build_live_timed_events(
        &self,
        visible_events: &[CalendarEvent],
        cx: &Context<Self>,
    ) -> (
        Vec<CalendarEvent>,
        Option<String>,
        Option<NaiveDate>,
        bool,
        bool,
    ) {
        let mut live = visible_events.to_vec();
        let Some(session) = self.drag.as_ref().filter(|d| d.active) else {
            // 无活跃拖拽时：若有正在新建/编辑的草稿，持续在时间轴上实时呈现卡片不消失
            if let Some(draft) = &self.draft {
                let txt = UiText::of(self.prefs.lang);
                let raw_title = self.draft_title_input.read(cx).value().trim().to_string();
                let live_title = if raw_title.is_empty() {
                    txt.new_event.to_string()
                } else {
                    raw_title
                };
                if let Some(edit_id) = draft.id.as_deref() {
                    if let Some(ev) = live.iter_mut().find(|e| e.id == edit_id) {
                        ev.title = live_title;
                        ev.start_date = draft.start_date;
                        ev.end_date = draft.end_date.max(draft.start_date);
                        ev.all_day = draft.all_day;
                        ev.start_min = draft.start_min;
                        ev.end_min = draft.end_min.max(draft.start_min + 15).min(24 * 60);
                        ev.color = draft.color;
                        ev.recurrence = draft.recurrence;
                        ev.secondary = draft.secondary;
                        ev.icon = draft.icon.clone();
                    }
                } else {
                    live.push(CalendarEvent {
                        id: VIRTUAL_DRAG_ID.to_string(),
                        title: live_title,
                        notes: String::new(),
                        start_date: draft.start_date,
                        end_date: draft.end_date.max(draft.start_date),
                        all_day: draft.all_day,
                        start_min: draft.start_min,
                        end_min: draft.end_min.max(draft.start_min + 15).min(24 * 60),
                        color: draft.color,
                        recurrence: draft.recurrence,
                        todo_id: draft.todo_id.clone(),
                        completed: draft.completed,
                        secondary: draft.secondary,
                        icon: draft.icon.clone(),
                    });
                }
            }
            return (live, None, None, false, false);
        };
        match &session.kind {
            DragKind::MoveEvent {
                event,
                display_date,
                target_date,
                target_start_min,
                target_end_min,
                ..
            } => {
                let delta_days = (*target_date - *display_date).num_days();
                if let Some(ev) = live.iter_mut().find(|e| e.id == event.id) {
                    if ev.recurrence.is_recurring() {
                        ev.start_date += Duration::days(delta_days);
                        ev.end_date += Duration::days(delta_days);
                    } else {
                        ev.start_date = *target_date;
                        ev.end_date = *target_date;
                    }
                    ev.start_min = *target_start_min;
                    ev.end_min = *target_end_min;
                }
                (
                    live,
                    Some(event.id.clone()),
                    Some(*target_date),
                    false,
                    false,
                )
            }
            DragKind::ResizeTop {
                event,
                display_date,
                target_start_min,
            } => {
                if let Some(ev) = live.iter_mut().find(|e| e.id == event.id) {
                    ev.start_min = *target_start_min;
                }
                (
                    live,
                    Some(event.id.clone()),
                    Some(*display_date),
                    false,
                    true,
                )
            }
            DragKind::ResizeBottom {
                event,
                display_date,
                target_end_min,
            } => {
                if let Some(ev) = live.iter_mut().find(|e| e.id == event.id) {
                    ev.end_min = *target_end_min;
                }
                (
                    live,
                    Some(event.id.clone()),
                    Some(*display_date),
                    true,
                    true,
                )
            }
            DragKind::CreateTimed {
                date,
                anchor_min,
                current_min,
            } => {
                let txt = UiText::of(self.prefs.lang);
                let (s, e) =
                    compute_drag_create_range(*anchor_min, *current_min, session.step_mins());
                live.push(CalendarEvent {
                    id: VIRTUAL_DRAG_ID.to_string(),
                    title: txt.new_event.to_string(),
                    notes: String::new(),
                    start_date: *date,
                    end_date: *date,
                    all_day: false,
                    start_min: s,
                    end_min: e,
                    color: CalendarColor::Amber,
                    recurrence: Recurrence::None,
                    todo_id: None,
                    completed: false,
                    secondary: false,
                    icon: None,
                });
                (
                    live,
                    Some(VIRTUAL_DRAG_ID.to_string()),
                    Some(*date),
                    *current_min >= *anchor_min,
                    true,
                )
            }
            DragKind::ScheduleTodo {
                todo,
                hover_slot: Some((slot_day, start_min)),
            } => {
                live.push(CalendarEvent {
                    id: VIRTUAL_DRAG_ID.to_string(),
                    title: todo.title.clone(),
                    notes: todo.notes.clone(),
                    start_date: *slot_day,
                    end_date: *slot_day,
                    all_day: false,
                    start_min: *start_min,
                    end_min: (*start_min + 60).min(24 * 60),
                    color: todo.color,
                    recurrence: Recurrence::None,
                    todo_id: Some(todo.id.clone()),
                    completed: todo.completed,
                    secondary: false,
                    icon: None,
                });
                (
                    live,
                    Some(VIRTUAL_DRAG_ID.to_string()),
                    Some(*slot_day),
                    false,
                    false,
                )
            }
            _ => (live, None, None, false, false),
        }
    }

    pub(crate) fn render_calendar_grid(
        &mut self,
        avail_w: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let target_days = self.prefs.days_count.clamp(1, 14);
        // 平滑弹簧驱动可见天数跨度：列头、全天通栏、竖线与所有时间卡片同步水平舒展/收缩，出入列沿右缘自然淡入淡出
        let anim_days = if reduce {
            target_days as f32
        } else {
            spring(
                "day0-grid-days-span",
                target_days as f32,
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(1.0, 14.0)
        };
        let span_animating = !reduce && (anim_days - target_days as f32).abs() > 0.012;
        let render_count = if span_animating {
            (anim_days.ceil() as usize).max(target_days).min(14)
        } else {
            target_days
        };
        let days: Vec<NaiveDate> = (0..render_count)
            .map(|i| self.anchor_date + Duration::days(i as i64))
            .collect();
        let visible_events = self.visible_events();

        // 网格 ↔ 议程切换轻盈淡入（仅在 190ms 过渡期内请求动画帧，静止 0% CPU）
        let mode_reveal_op = if reduce {
            1.0_f32
        } else if let Some(at) = self.view_mode_changed_at {
            let e = at.elapsed().as_secs_f32();
            if e < 0.20 {
                window.request_animation_frame();
                0.28 + 0.72 * smoothstep(0.0, 0.19, e)
            } else {
                self.view_mode_changed_at = None;
                1.0
            }
        } else {
            1.0
        };

        // 平滑弹簧驱动时间轴密度（每小时高度）：网格线、当前时刻红线/红胶囊、时间刻度和所有卡片 1:1 锁帧呼吸缩放
        let hour_h = if reduce {
            self.prefs.hour_height
        } else {
            spring(
                "day0-grid-hour-h",
                self.prefs.hour_height,
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(MIN_HOUR_HEIGHT - 8.0, MAX_HOUR_HEIGHT + 12.0)
        };
        let density_animating = !reduce && (hour_h - self.prefs.hour_height).abs() > 0.08;
        // 密度平滑缩放期间自动稳住滚动位置：
        // - Ctrl+滚轮 / 触控板捏合：死死钉住鼠标指针所在时刻（1:1 复刻手机版双指焦点钉点）；
        // - 滑块 / 设置预设：顶在 0:00 附近贴顶展开，中段按视口 42% 中心锚定。
        let prev_h = self.rendered_hour_h;
        if (hour_h - prev_h).abs() > 0.02 && prev_h > 10.0 {
            let vp_h = f32::from(self.grid_viewport_bounds.get().size.height);
            if vp_h > 40.0 {
                let cur = self.grid_scroll.offset();
                let scroll_top = (-f32::from(cur.y)).max(0.0);
                let anchor_y = self
                    .zoom_anchor_y
                    .unwrap_or_else(|| (scroll_top / 160.0).clamp(0.0, 1.0) * (vp_h * 0.42));
                let anchor_hour = (scroll_top + anchor_y) / prev_h;
                let max_scroll = (hour_h * 24.0 - vp_h).max(0.0);
                let next_top = (anchor_hour * hour_h - anchor_y).clamp(0.0, max_scroll);
                if (next_top - scroll_top).abs() > 0.1 {
                    self.grid_scroll.set_offset(point(cur.x, px(-next_top)));
                }
            }
        }
        if !density_animating {
            self.zoom_anchor_y = None;
        }
        self.rendered_hour_h = hour_h;

        let total_grid_h = hour_h * 24.0;
        let now_top = (self.now_mins as f32 / 60.0) * hour_h;

        let target_highlight = self.drag.as_ref().and_then(DragSession::target_day_highlight);
        let dragged_id = self
            .drag
            .as_ref()
            .and_then(DragSession::dragged_event_id)
            .map(str::to_string);
        let allday_preview = self.active_allday_preview(&days);

        // 实时冲突分列布局 + 弹簧步进 + 液态时间胶囊坐标求解（同时覆盖草稿停留态与全天草稿条）
        let (live_events, active_timed_id, active_timed_day, is_resize_bottom, show_resize_dur) =
            self.build_live_timed_events(&visible_events, cx);
        let (all_day_spans, lane_count) = layout_all_day(&live_events, &days);
        let target_all_day_h = (lane_count.max(1) as f32) * 26.0 + 10.0;
        let all_day_h = if reduce {
            target_all_day_h
        } else {
            spring("day0-allday-h", target_all_day_h, SPRING_CONTROL, window, cx).max(32.0)
        };
        let dt = self.card_flow.next_dt();
        let content_w = (avail_w - TIME_GUTTER_W).max(200.0);
        let col_w = content_w / anim_days;

        // 网格「对照」模式：按每列真实渲染宽度 `col_w` 平滑分轨（宽列 52% 规划 / 48% 屏幕时间；窄列 `< 120px` 自动收束为右缘律动色带）
        let picking = self.nl_mode == NlMode::Picking;
        let compare_on =
            self.prefs.grid_compare_screen_time && self.screen_time.is_connected() && !picking;
        if compare_on {
            if let (Some(&first_d), Some(&last_d)) = (days.first(), days.last()) {
                let override_dir = self.prefs.clipflow_data_dir.clone();
                self.screen_time.ensure_days_range(
                    first_d,
                    last_d,
                    self.prefs.screen_time_bucket_mins,
                    self.prefs.lang,
                    override_dir.as_deref(),
                );
            }
        }
        let target_right_frac = if !compare_on {
            0.0_f32
        } else if col_w >= 120.0 {
            0.48_f32
        } else {
            (14.0 / col_w.max(36.0)).clamp(0.11, 0.24)
        };
        let right_frac = if reduce {
            target_right_frac
        } else {
            spring(
                "day0-grid-compare-right-frac",
                target_right_frac,
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(0.0, 0.52)
        };
        let planned_frac = (1.0 - right_frac).clamp(0.48, 1.0);
        let show_right_track = right_frac > 0.025 && self.screen_time.is_connected();
        let right_track_w = col_w * right_frac;
        let ribbon_mode = col_w < 120.0 || right_track_w < 46.0;
        let right_track_alpha = smoothstep(0.02, 0.14, right_frac);

        let mut any_animating = false;
        let mut active_pill_target: Option<ActivePillTarget> = None;
        let mut retract_live_edge: Option<CardEdgeGeom> = None;
        let solid_style = self.prefs.card_style == CardStyle::Solid;
        let retract_key = self
            .liquid_pill
            .retracting_key()
            .map(|(id, d)| (id.to_string(), d));
        let retract_was_bottom = matches!(
            &self.liquid_pill,
            crate::ui::liquid_pill::LiquidPillState::Retracting { edge, .. } if edge.is_bottom
        );
        let mut per_day_blocks: Vec<Vec<(PlacedGridBlock, AnimatedPlacedBlock)>> =
            Vec::with_capacity(days.len());

        let prefer_right_id = active_timed_id
            .as_deref()
            .or_else(|| {
                self.draft
                    .as_ref()
                    .map(|d| d.id.as_deref().unwrap_or(VIRTUAL_DRAG_ID))
            })
            .or(self.last_dragged_event_id.as_deref());

        let mut active_resize_pill: Option<(String, NaiveDate, u16)> = None;
        for (col_idx, &day) in days.iter().enumerate() {
            let mut placed = layout_day_timed(&live_events, day, self.prefs.focus_mask);
            rebalance_preferred_right(&mut placed, prefer_right_id);
            let mut animated_col = Vec::with_capacity(placed.len());
            for block in placed {
                let raw_top = (block.start_min as f32 / 60.0) * hour_h + 1.0;
                let raw_h = (((block.end_min.saturating_sub(block.start_min)).max(20) as f32
                    / 60.0)
                    * hour_h
                    - 2.5)
                    .max(22.0);
                let target_left = block.sub_col as f32 / block.sub_cols.max(1) as f32;
                let target_width = 1.0 / block.sub_cols.max(1) as f32;

                let (anim_l, anim_w, anim_t, anim_h, is_active, dur_pill_fits) = match &block.kind {
                    GridBlockKind::Event { event } => {
                        let is_active = active_timed_id.as_deref() == Some(event.id.as_str())
                            && active_timed_day == Some(day);
                        let (l, w, t, h, moving) = self.card_flow.step_card(
                            (event.id.clone(), day),
                            target_left,
                            target_width,
                            raw_top,
                            raw_h,
                            dt,
                            is_active,
                            density_animating,
                        );
                        if moving {
                            any_animating = true;
                        }
                        let card_pad_x = if solid_style { 2.0 } else { 2.5 };
                        let eff_l = l * planned_frac;
                        let eff_w = w * planned_frac;
                        let card_left_x =
                            TIME_GUTTER_W + col_idx as f32 * col_w + eff_l * col_w + card_pad_x;
                        let card_w = (eff_w * col_w - card_pad_x * 2.0).max(0.0);
                        let dur = event.end_min.saturating_sub(event.start_min).max(15);
                        let est_pill_w =
                            estimate_pill_width(&format_duration_short(dur), 10.0, 6.0);
                        let fits_active =
                            resize_dur_pill_fits(event, card_w, h, est_pill_w, solid_style, 6.0);
                        let fits_render =
                            resize_dur_pill_fits(event, card_w, h, est_pill_w, solid_style, 2.0);
                        if is_active {
                            if show_resize_dur && fits_active {
                                active_resize_pill = Some((event.id.clone(), day, dur));
                            }
                            let anchor_min = if is_resize_bottom {
                                event.end_min
                            } else {
                                event.start_min
                            };
                            let target_edge_y = if is_resize_bottom {
                                (t + h).clamp(11.0, total_grid_h - 11.0)
                            } else {
                                t.clamp(11.0, total_grid_h - 11.0)
                            };
                            active_pill_target = Some(ActivePillTarget {
                                target_y: target_edge_y,
                                edge: CardEdgeGeom {
                                    card_left: card_left_x,
                                    card_top: t,
                                    card_bot: t + h,
                                    solid: solid_style,
                                    is_bottom: is_resize_bottom,
                                },
                                target_key: (event.id.clone(), day),
                                minutes: anchor_min,
                                color: event.color,
                            });
                        } else if retract_key
                            .as_ref()
                            .is_some_and(|(rid, rday)| rid == &event.id && *rday == day)
                        {
                            retract_live_edge = Some(CardEdgeGeom {
                                card_left: card_left_x,
                                card_top: t,
                                card_bot: t + h,
                                solid: solid_style,
                                is_bottom: retract_was_bottom,
                            });
                        }
                        (eff_l, eff_w, t, h, is_active, fits_render)
                    }
                    GridBlockKind::Cluster { .. } => (
                        target_left * planned_frac,
                        target_width * planned_frac,
                        raw_top,
                        raw_h,
                        false,
                        false,
                    ),
                };

                animated_col.push((
                    block,
                    AnimatedPlacedBlock {
                        left_pct: anim_l,
                        width_pct: anim_w,
                        top: anim_t,
                        height: anim_h,
                        is_active_drag: is_active,
                        show_resize_dur: is_active && show_resize_dur,
                        dur_pill_fits,
                    },
                ));
            }
            per_day_blocks.push(animated_col);
        }

        // 右下角拉伸时长胶囊：弹簧显隐（出现/退场柔和上浮）+ 弹簧自适应宽度（`1h ↔ 1h 15m` 丝滑伸缩）
        if let Some(ref cur_rp) = active_resize_pill {
            let switched_card = self
                .last_resize_pill
                .as_ref()
                .is_none_or(|(pid, pday, _)| pid != &cur_rp.0 || pday != &cur_rp.1);
            if switched_card {
                self.numeric_rolls.reset("grid-resize-dur");
            }
            self.last_resize_pill = Some(cur_rp.clone());
        }
        let resize_vis_target = if active_resize_pill.is_some() {
            1.0_f32
        } else {
            0.0_f32
        };
        let resize_pill_vis = if reduce {
            resize_vis_target
        } else {
            spring(
                "day0-resize-dur-vis",
                resize_vis_target,
                SPRING_OVER,
                window,
                cx,
            )
            .clamp(0.0, 1.0)
        };
        if active_resize_pill.is_none() && resize_pill_vis < 0.02 {
            self.last_resize_pill = None;
        }
        let target_pill_dur_w = self
            .last_resize_pill
            .as_ref()
            .map(|(_, _, dur)| estimate_pill_width(&format_duration_short(*dur), 10.0, 6.0))
            .unwrap_or(28.0);
        let resize_pill_w = if reduce {
            target_pill_dur_w
        } else {
            spring(
                "day0-resize-dur-w",
                target_pill_dur_w,
                SPRING_CONTROL,
                window,
                cx,
            )
            .max(22.0)
        };
        let resize_pill_anim = ResizeDurPillAnim {
            vis: resize_pill_vis,
            width: resize_pill_w,
        };

        let pill_frame = self.liquid_pill.evaluate_frame(
            active_pill_target,
            retract_live_edge,
            TIME_GUTTER_W * 0.5,
            dt,
        );
        if pill_frame.is_some_and(|f| f.still_animating) {
            any_animating = true;
        }
        if any_animating {
            window.request_animation_frame();
        } else {
            self.card_flow.clear_idle_clock();
        }

        if pill_frame.is_none() {
            self.numeric_rolls.reset("liquid-pill-time");
        }
        let pill_fade = pill_frame.map(|f| (f.cy, f.gutter_presence));
        let liquid_overlay = pill_frame.map(|frame| {
            let (bg, fg, spec) =
                pal.liquid_pill_colors(frame.color, self.prefs.dark_mode, self.prefs.card_style);
            render_liquid_pill_overlay(
                frame,
                bg,
                fg,
                spec,
                self.prefs.dark_mode,
                &self.numeric_rolls,
                reduce,
                window,
            )
        });

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let show_lunar = self.prefs.show_lunar;
        // 复用手机版窄列自适应列头：14 天或窄窗自动切为紧凑双行（周几在上 + 圆角日期在下），零裁切
        let compact_header = col_w < 68.0;
        let target_header_h = if show_lunar && show_right_track {
            54.0
        } else if show_lunar || show_right_track {
            47.0
        } else if compact_header {
            42.0
        } else {
            36.0
        };
        let header_h = if reduce {
            target_header_h
        } else {
            spring(
                "day0-grid-header-h",
                target_header_h,
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(32.0, 58.0)
        };
        let show_now = days.contains(&self.today);
        let per_day_st: Vec<Option<Arc<ScreenTimeDayData>>> = if show_right_track {
            days.iter()
                .map(|&d| self.screen_time.day_data(d).cloned())
                .collect()
        } else {
            vec![None; days.len()]
        };
        let hover_checklist = if picking {
            self.render_nl_hover_checklist(&days, anim_days, hour_h, pal)
        } else {
            None
        };
        let zoom_hud_overlay = self.render_zoom_hud_overlay(pal, window, cx);

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(mode_reveal_op)
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .on_pinch(cx.listener(Self::handle_calendar_pinch))
            // 1. 星期与日期列头（随 `anim_days` 弹簧平滑水平滑移伸缩，窄列自动切双行防裁切）
            .child(
                h_flex()
                    .w_full()
                    .h(px(header_h))
                    .items_center()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .child(div().w(px(TIME_GUTTER_W)).flex_shrink_0())
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .children(days.iter().enumerate().map(|(idx, &day)| {
                                let is_today = day == self.today;
                                let is_selected = day == self.selected_date && !is_today;
                                let is_drag_target = target_highlight == Some(day);
                                let lunar_str = if show_lunar {
                                    Some(lunar_short_label(day, lang))
                                } else {
                                    None
                                };
                                let col_alpha = if span_animating {
                                    smoothstep(0.0, 0.72, (anim_days - idx as f32).clamp(0.0, 1.0))
                                } else {
                                    1.0
                                };
                                let date_badge = div()
                                    .w(px(if compact_header { 22.0 } else { 23.0 }))
                                    .h(px(if compact_header { 20.0 } else { 23.0 }))
                                    .rounded(px(if compact_header { 7.0 } else { 999.0 }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(if is_today {
                                        pal.today_badge_bg
                                    } else if is_drag_target || is_selected {
                                        pal.bg_pill
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(if is_today {
                                        pal.today_badge_fg
                                    } else {
                                        pal.text_primary
                                    })
                                    .child(format!("{}", day.day()));
                                let weekday_lbl = div()
                                    .text_size(px(if compact_header { 10.0 } else { 12.0 }))
                                    .font_medium()
                                    .text_color(if is_today {
                                        pal.today_badge_bg
                                    } else if compact_header {
                                        pal.text_muted
                                    } else {
                                        pal.text_secondary
                                    })
                                    .child(weekday_short(day, lang));

                                let cell = div()
                                    .id(("day-header", idx))
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(idx as f32 / anim_days))
                                    .w(relative(1.0 / anim_days))
                                    .opacity(col_alpha)
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(1.0))
                                    .cursor_pointer()
                                    .bg(gpui::transparent_black())
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_date = day;
                                        cx.notify();
                                    }));
                                let st_total_str = if show_right_track {
                                    let ms = per_day_st
                                        .get(idx)
                                        .and_then(|o| o.as_ref())
                                        .map(|d| d.total_active_ms)
                                        .unwrap_or(0);
                                    if ms > 0 {
                                        Some(format_duration_ms(ms))
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                let sub_meta = match (lunar_str, st_total_str) {
                                    (Some(l), Some(st)) => Some(format!("{l} · {st}")),
                                    (Some(l), None) => Some(l),
                                    (None, Some(st)) => Some(st),
                                    (None, None) => None,
                                };
                                if compact_header {
                                    cell.child(weekday_lbl).child(date_badge)
                                } else {
                                    cell.child(
                                        h_flex()
                                            .items_center()
                                            .justify_center()
                                            .gap_1p5()
                                            .child(date_badge)
                                            .child(weekday_lbl),
                                    )
                                    .when_some(sub_meta, |el, l| {
                                        el.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(pal.text_muted)
                                                .child(l),
                                        )
                                    })
                                }
                            })),
                    ),
            )
            // 2. 跨天全天通栏区（All Day：高度与列宽均与 `anim_days` 弹簧像素锁帧联动）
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
                            .overflow_hidden()
                            .child(self.allday_bounds.overlay())
                            .children((0..render_count).map(|i| {
                                let col_alpha = if span_animating {
                                    smoothstep(0.0, 0.72, (anim_days - i as f32).clamp(0.0, 1.0))
                                } else {
                                    1.0
                                };
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(i as f32 / anim_days))
                                    .w(relative(1.0 / anim_days))
                                    .opacity(col_alpha)
                                    .when(i > 0, |el| el.border_l_1().border_color(pal.grid_line))
                            }))
                            .when(picking, |el| el.opacity(0.42))
                            .children({
                                let mut pills: Vec<AnyElement> =
                                    Vec::with_capacity(all_day_spans.len());
                                for (idx, span) in all_day_spans.into_iter().enumerate() {
                                    let is_ghost = dragged_id.as_deref() == Some(span.event_id.as_str());
                                    pills.push(self.render_all_day_pill(
                                        span,
                                        anim_days,
                                        idx,
                                        is_ghost,
                                        pal,
                                        cx,
                                    ));
                                }
                                pills
                            })
                            .when_some(allday_preview, |el, preview| {
                                el.child(self.render_all_day_preview(preview, anim_days, pal))
                            }),
                    ),
            )
            // 3. 可滚动 24 小时时间块主体网格（内层优先捕获 Ctrl/Alt+滚轮阻断误滚动 + 右上角悬浮缩放胶囊）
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
                            .overflow_y_scroll()
                            .track_scroll(&self.grid_scroll)
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(total_grid_h))
                                    .flex()
                                    .on_scroll(cx.listener(Self::handle_calendar_scroll))
                                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
                                    // 左侧时间刻度轴 + 当前鲜红胶囊（液态胶囊靠近整点时平滑避让渐隐）
                                    .child(self.render_time_gutter(
                                        hour_h,
                                        now_top,
                                        pill_fade,
                                        show_now,
                                        pal,
                                    ))
                                    // 多日列容器（随 `anim_days` 弹簧平滑水平舒展/收缩，采集精确绝对坐标）
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .h_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(self.grid_content_bounds.overlay())
                                            .children({
                                                let mut cols: Vec<AnyElement> =
                                                    Vec::with_capacity(days.len());
                                                for (col_idx, ((&day, placed), st_day)) in days
                                                    .iter()
                                                    .zip(per_day_blocks.into_iter())
                                                    .zip(per_day_st.into_iter())
                                                    .enumerate()
                                                {
                                                    let is_today = day == self.today;
                                                    let col_alpha = if span_animating {
                                                        smoothstep(
                                                            0.0,
                                                            0.72,
                                                            (anim_days - col_idx as f32)
                                                                .clamp(0.0, 1.0),
                                                        )
                                                    } else {
                                                        1.0
                                                    };
                                                    cols.push(self.render_day_column(
                                                        day,
                                                        col_idx,
                                                        anim_days,
                                                        col_alpha,
                                                        is_today,
                                                        hour_h,
                                                        now_top,
                                                        placed,
                                                        resize_pill_anim,
                                                        planned_frac,
                                                        right_frac,
                                                        right_track_w,
                                                        right_track_alpha,
                                                        show_right_track,
                                                        ribbon_mode,
                                                        st_day,
                                                        pal,
                                                        window,
                                                        cx,
                                                    ));
                                                }
                                                cols
                                            })
                                            // 自然语言候选时段悬停约束清单浮卡（置于列容器顶层，永不被相邻列裁切）
                                            .when_some(hover_checklist, |el, card| el.child(card)),
                                    )
                                    // 跨列顶层液态时间胶囊（含近距凹弧液态桥 + 远距离体弧线飞回/弹射）
                                    .when_some(liquid_overlay, |el, ov| el.child(ov)),
                            ),
                    )
                    .vertical_scrollbar(&self.grid_scroll)
                    // 复用手机版右上角轻盈悬浮缩放胶囊（`1.2×` 密度 / `5 天` 天数，不遮挡待办抽屉）
                    .when_some(zoom_hud_overlay, |el, hud| el.child(hud)),
            )
    }

    pub(crate) fn render_time_gutter(
        &self,
        hour_h: f32,
        now_top: f32,
        pill_fade: Option<(f32, f32)>,
        show_now: bool,
        pal: Day0Palette,
    ) -> impl IntoElement {
        let now_alpha = if let Some((py, presence)) = pill_fade {
            let dy = (now_top - py).abs();
            let prox = ((dy - 10.0) / 22.0).clamp(0.0, 1.0);
            1.0 - (1.0 - prox) * presence * 0.78
        } else {
            1.0
        };

        div()
            .relative()
            .w(px(TIME_GUTTER_W))
            .h_full()
            .flex_shrink_0()
            .children((0..24).map(|h| {
                let y = h as f32 * hour_h;
                // 仅当今日在可见列中时对当前时刻红胶囊邻近整点做柔避，查看历史日保持整点清晰
                let now_prox = if show_now {
                    (((y - now_top).abs() - 8.0) / 11.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let pill_alpha = if let Some((py, presence)) = pill_fade {
                    let dy = (y - py).abs();
                    let prox = ((dy - 8.0) / 22.0).clamp(0.0, 1.0);
                    1.0 - (1.0 - prox) * presence * 0.94
                } else {
                    1.0
                };
                let alpha = pill_alpha * now_prox;
                div()
                    .absolute()
                    .top(px(y - 7.0))
                    .right(px(8.0))
                    .opacity(alpha)
                    .text_xs()
                    .text_color(pal.text_muted)
                    .when(h > 0, |el| el.child(format!("{h}:00")))
            }))
            // 鲜红色当前时刻胶囊（如 `15:43`），仅当今日可见时显示
            .when(show_now, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px((now_top - 10.0).max(0.0)))
                        .left(px(4.0))
                        .right(px(4.0))
                        .h(px(20.0))
                        .rounded(px(999.0))
                        .opacity(now_alpha)
                        .bg(pal.now_red)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_bold()
                        .text_color(gpui::white())
                        .child(format_minutes(self.now_mins)),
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
            icon: ev.icon.clone(),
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
        anim_days: f32,
        pal: Day0Palette,
    ) -> AnyElement {
        let solid = self.prefs.card_style == CardStyle::Solid;
        let cc = pal.card_styled(span.color, self.prefs.dark_mode, self.prefs.card_style);
        let left_pct = span.col_start as f32 / anim_days;
        let width_pct = span.col_span as f32 / anim_days;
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
        anim_days: f32,
        idx: usize,
        is_ghost: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let solid = self.prefs.card_style == CardStyle::Solid;
        let cc = pal.card_styled(span.color, self.prefs.dark_mode, self.prefs.card_style);
        let auto_icon = if solid {
            resolve_event_icon(span.icon.as_deref(), &span.title)
        } else {
            span.icon.as_deref().and_then(event_icon_by_key)
        };
        let left_pct = span.col_start as f32 / anim_days;
        let width_pct = span.col_span as f32 / anim_days;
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
        anim_days: f32,
        col_alpha: f32,
        is_today: bool,
        hour_h: f32,
        now_top: f32,
        placed: Vec<(PlacedGridBlock, AnimatedPlacedBlock)>,
        resize_pill_anim: ResizeDurPillAnim,
        planned_frac: f32,
        right_frac: f32,
        right_track_w: f32,
        right_track_alpha: f32,
        show_right_track: bool,
        ribbon_mode: bool,
        st_day: Option<Arc<ScreenTimeDayData>>,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(col_idx as f32 / anim_days))
            .w(relative(1.0 / anim_days))
            .opacity(col_alpha)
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
                    let exact = y_to_exact_minutes(local_y, this.rendered_hour_h);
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
            // 对照模式右轨：屏幕时间真实轨迹（零深拷贝 Arc 切片，未来日柔和淡化，点击空处可选日并关闭浮卡）
            .when(show_right_track, |el| {
                let is_future = day > self.today;
                let blocks_slice: &[ScreenTimeBlock] = st_day
                    .as_deref()
                    .map(|d| d.blocks.as_slice())
                    .unwrap_or(&[]);
                let st_cards: Vec<AnyElement> = blocks_slice
                    .iter()
                    .enumerate()
                    .map(|(b_idx, blk)| {
                        let next_s = blocks_slice.get(b_idx + 1).map(|n| n.start_min);
                        self.render_st_block_card(
                            blk,
                            next_s,
                            b_idx,
                            col_idx,
                            hour_h,
                            right_track_w,
                            ribbon_mode,
                            pal,
                            cx,
                        )
                    })
                    .collect();
                el.child(
                    div()
                        .id(("st-compare-track", col_idx))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(planned_frac))
                        .w(relative(right_frac))
                        .opacity(if is_future {
                            right_track_alpha * 0.45
                        } else {
                            right_track_alpha
                        })
                        .border_l_1()
                        .border_color(pal.grid_line.alpha(0.90))
                        .bg(pal.bg_sidebar.alpha(if self.prefs.dark_mode { 0.24 } else { 0.34 }))
                        .overflow_hidden()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.selected_date = day;
                                this.close_screen_time_inspector(cx);
                                cx.notify();
                            }),
                        )
                        .children(st_cards),
                )
            })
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
            // 真实日程卡片 / 折叠汇总块（非拖拽卡先绘，正在抬起拖拽的卡置顶绘制以保留完整阴影纵深）
            .children({
                let mut normal_els: Vec<AnyElement> = Vec::with_capacity(placed.len());
                let mut lifted_els: Vec<AnyElement> = Vec::with_capacity(1);
                for (b_idx, (block, anim)) in placed.into_iter().enumerate() {
                    let is_lifted = anim.is_active_drag;
                    let el = self.render_grid_block(
                        day,
                        block,
                        anim,
                        col_idx * 100 + b_idx,
                        resize_pill_anim,
                        pal,
                        window,
                        cx,
                    );
                    if is_lifted {
                        lifted_els.push(el);
                    } else {
                        normal_els.push(el);
                    }
                }
                normal_els.extend(lifted_els);
                normal_els
            })
            // 自然语言候选落位态：悬停联动准备/收尾块预览 + 绿/黄/红候选时段块
            .children(hovered_buffers)
            .children(
                col_candidates
                    .into_iter()
                    .map(|cand| self.render_nl_candidate_block(cand, hour_h, pal, cx)),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_grid_block(
        &self,
        display_date: NaiveDate,
        block: PlacedGridBlock,
        anim: AnimatedPlacedBlock,
        uid: usize,
        resize_pill_anim: ResizeDurPillAnim,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let top = anim.top;
        let height = anim.height;
        let left_pct = anim.left_pct;
        let width_pct = anim.width_pct;
        let compact = height < 36.0;
        let picking = self.nl_mode == NlMode::Picking;
        let is_active_drag = anim.is_active_drag;
        let show_resize_dur = anim.show_resize_dur;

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
                let is_virtual = event.id == VIRTUAL_DRAG_ID;
                let is_draft_preview = is_virtual && self.draft.is_some();
                let is_editing = is_draft_preview
                    || (!is_virtual
                        && self
                            .draft
                            .as_ref()
                            .and_then(|d| d.id.as_deref())
                            == Some(event.id.as_str()));
                let ev_for_move = event.clone();
                let ev_for_top = event.clone();
                let ev_for_bot = event.clone();
                let ev_id_chk = event.id.clone();
                let is_liquid_bound = is_active_drag
                    || self
                        .liquid_pill
                        .bound_key()
                        .is_some_and(|(bid, bday)| bid == event.id && bday == display_date)
                    || self
                        .drag
                        .as_ref()
                        .and_then(DragSession::pressed_event_id)
                        == Some(event.id.as_str());
                let is_todo_block = event.todo_id.is_some();
                let is_done = event.completed;
                let recurring = event.recurrence.is_recurring();
                let dur_mins = event.end_min.saturating_sub(event.start_min).max(15);
                let is_resize_pill_owner = self
                    .last_resize_pill
                    .as_ref()
                    .is_some_and(|(pid, pday, _)| pid == &event.id && *pday == display_date);
                let pill_dur_mins = if show_resize_dur {
                    dur_mins
                } else if is_resize_pill_owner {
                    self.last_resize_pill
                        .as_ref()
                        .map(|(_, _, d)| *d)
                        .unwrap_or(dur_mins)
                } else {
                    dur_mins
                };
                let pill_dur_text = format_duration_short(pill_dur_mins);
                let show_animated_dur_pill = resize_pill_anim.vis > 0.02
                    && (show_resize_dur || is_resize_pill_owner)
                    && anim.dur_pill_fits;
                let dur_pill_float_y = (1.0 - resize_pill_anim.vis) * 4.0;
                // 柔和卡片顶行始终保持纯粹起止时刻，不被时长后缀撑爆截断；时长统一浮现于右下角
                let time_label = if compact {
                    format_minutes(event.start_min)
                } else {
                    event.time_range_label()
                };
                let specular_top =
                    gpui::white().alpha(if self.prefs.dark_mode { 0.22 } else { 0.34 });

                // ── 样式二：纯色块（去左侧色条、高饱和饱满底色 + 深墨高对比文字、仅显标题 + 自定义/智能线条图标） ──
                if solid {
                    let auto_icon = if is_todo_block {
                        event.icon.as_deref().and_then(event_icon_by_key)
                    } else {
                        resolve_event_icon(event.icon.as_deref(), &event.title)
                    };
                    let fg = cc.title;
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
                                .rounded(px(6.5))
                                // 全生命周期保持纯色 cc.bg 与液态胶囊零色差融合（悬停仅轻抬起阴影，绝不切暗导致点击/回吸割裂）
                                .bg(cc.bg)
                                .when(is_editing && !is_liquid_bound, |el| {
                                    el.border_1().border_color(cc.border.alpha(0.68))
                                })
                                .when(is_active_drag, |el| el.shadow_lg())
                                .when(is_editing && !is_active_drag, |el| el.shadow_md())
                                .when(!is_liquid_bound, |el| el.hover(|s| s.shadow_sm()))
                                .cursor(if is_active_drag {
                                    CursorStyle::ClosedHand
                                } else {
                                    CursorStyle::OpenHand
                                })
                                .overflow_hidden()
                                .px(px(7.5))
                                .py(px(if compact { 2.5 } else { 5.5 }))
                                .flex()
                                .when(compact, |el| el.items_center())
                                .when(!compact, |el| el.items_start())
                                .when(!is_virtual, |el| {
                                    el.on_mouse_down(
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
                                })
                                // 拖拽抬起态顶部 1px 微亮内高光（内缩避开卡片圆角）
                                .when(is_active_drag, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left(px(5.0))
                                            .right(px(5.0))
                                            .h(px(1.2))
                                            .rounded(px(999.0))
                                            .bg(specular_top),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .when(compact, |r| r.items_center())
                                        .when(!compact, |r| r.items_start())
                                        .gap(px(5.0))
                                        .when(is_todo_block && !is_virtual, |t| {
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
                                // 方案 A：拉伸时长时右下角浮现极简时长小胶囊（Apple 逐位数字滚动 + 弹簧自适应胶囊宽 + 柔顺进退场）
                                .when(show_animated_dur_pill, |el| {
                                    let num_el = self.numeric_rolls.render(
                                        "grid-resize-dur",
                                        &pill_dur_text,
                                        pill_dur_mins as i32,
                                        10.0,
                                        14.0,
                                        FontWeight::SEMIBOLD,
                                        cc.title,
                                        cx.reduce_motion(),
                                        window,
                                    );
                                    el.child(
                                        div()
                                            .absolute()
                                            .right(px(5.5))
                                            .bottom(px(4.5 - dur_pill_float_y))
                                            .w(px(resize_pill_anim.width))
                                            .h(px(17.0))
                                            .rounded(px(999.0))
                                            .bg(cc.title.alpha(0.14))
                                            .opacity(resize_pill_anim.vis)
                                            .overflow_hidden()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(num_el),
                                    )
                                })
                                // 静置隐藏的顶/底拉伸热区（去整条暗色横带，悬停仅居中柔和浮现极细圆角小抓手）
                                .when(!is_active_drag && !is_virtual, |el| {
                                    el.child(
                                        div()
                                            .id(("ev-res-top", uid))
                                            .group("ev-res-top")
                                            .absolute()
                                            .top_0()
                                            .left(px(4.0))
                                            .right(px(4.0))
                                            .h(px(6.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor(CursorStyle::ResizeUpDown)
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
                                            )
                                            .child(
                                                div()
                                                    .w(px(22.0))
                                                    .h(px(2.5))
                                                    .rounded(px(999.0))
                                                    .bg(cc.title.alpha(0.32))
                                                    .opacity(0.0)
                                                    .group_hover("ev-res-top", |s| s.opacity(1.0)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(("ev-res-bot", uid))
                                            .group("ev-res-bot")
                                            .absolute()
                                            .bottom_0()
                                            .left(px(4.0))
                                            .right(px(4.0))
                                            .h(px(8.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor(CursorStyle::ResizeUpDown)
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
                                            )
                                            .child(
                                                div()
                                                    .w(px(22.0))
                                                    .h(px(2.5))
                                                    .rounded(px(999.0))
                                                    .bg(cc.title.alpha(0.32))
                                                    .opacity(0.0)
                                                    .group_hover("ev-res-bot", |s| s.opacity(1.0)),
                                            ),
                                    )
                                }),
                        )
                        .into_any_element();
                }

                let classic_custom_icon = event.icon.as_deref().and_then(event_icon_by_key);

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
                            .rounded(px(6.5))
                            .bg(cc.bg)
                            .border_1()
                            // 液态绑定/拖拽期保持柔和同色系底边不跳色，静置悬停仅微浮起
                            .border_color(if is_editing && !is_liquid_bound {
                                cc.bar
                            } else if is_liquid_bound {
                                cc.border.alpha(0.78)
                            } else {
                                cc.border.alpha(0.55)
                            })
                            .when(is_active_drag, |el| el.shadow_lg())
                            .when(is_editing && !is_active_drag, |el| el.shadow_md())
                            .when(!is_liquid_bound, |el| el.hover(|s| s.bg(cc.bg_hover)))
                            .cursor(if is_active_drag {
                                CursorStyle::ClosedHand
                            } else {
                                CursorStyle::OpenHand
                            })
                            .overflow_hidden()
                            .flex()
                            .when(!is_virtual, |el| {
                                el.on_mouse_down(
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
                            })
                            // 拖拽抬起态顶部 1px 微亮内高光（内缩避开卡片圆角）
                            .when(is_active_drag, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left(px(6.0))
                                        .right(px(5.0))
                                        .h(px(1.2))
                                        .rounded(px(999.0))
                                        .bg(specular_top),
                                )
                            })
                            // 左侧内嵌圆角胶囊色条（近距时与液态时间胶囊同色顺滑融接）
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
                                            .bg(cc.bar),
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
                                        // 紧致卡片（15–30m）复刻视频单行层次：可选自定义图标 + 加粗标题在前，柔和时刻紧随其后
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .gap_1p5()
                                                .when_some(classic_custom_icon, |r, ic| {
                                                    r.child(
                                                        Icon::new(ic)
                                                            .size(px(11.5))
                                                            .text_color(cc.bar),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .text_size(px(11.5))
                                                        .font_semibold()
                                                        .text_color(cc.title)
                                                        .truncate()
                                                        .when(is_done, |t| t.line_through())
                                                        .child(event.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(10.5))
                                                        .text_color(cc.meta)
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
                                                        .text_color(cc.meta)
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
                                                .when(is_todo_block && !is_virtual, |t| {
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
                                                .when_some(classic_custom_icon, |r, ic| {
                                                    r.child(
                                                        div().mt(px(2.0)).flex_shrink_0().child(
                                                            Icon::new(ic)
                                                                .size(px(12.0))
                                                                .text_color(cc.bar),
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
                                                        .text_color(cc.title)
                                                        .when(is_done, |s| s.line_through())
                                                        .child(event.title.clone()),
                                                ),
                                        )
                                    }),
                            )
                            // 方案 A：柔和卡片拉伸时长时同样在右下角浮现极简时长小胶囊（Apple 逐位数字滚动 + 弹簧宽幅 + 矮卡隐去）
                            .when(show_animated_dur_pill, |el| {
                                let num_el = self.numeric_rolls.render(
                                    "grid-resize-dur",
                                    &pill_dur_text,
                                    pill_dur_mins as i32,
                                    10.0,
                                    14.0,
                                    FontWeight::SEMIBOLD,
                                    cc.title,
                                    cx.reduce_motion(),
                                    window,
                                );
                                el.child(
                                    div()
                                        .absolute()
                                        .right(px(5.5))
                                        .bottom(px(4.5 - dur_pill_float_y))
                                        .w(px(resize_pill_anim.width))
                                        .h(px(17.0))
                                        .rounded(px(999.0))
                                        .bg(cc.bar.alpha(0.16))
                                        .opacity(resize_pill_anim.vis)
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(num_el),
                                )
                            })
                            // 顶/底隐形拉伸热区（平时彻底隐藏绝不压字，悬停底边时居中柔和浮现极细小抓手）
                            .when(!is_active_drag && !is_virtual, |el| {
                                el.child(
                                    div()
                                        .id(("ev-res-top", uid))
                                        .group("ev-res-top")
                                        .absolute()
                                        .top_0()
                                        .left(px(8.0))
                                        .right(px(4.0))
                                        .h(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::ResizeUpDown)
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
                                        )
                                        .child(
                                            div()
                                                .w(px(22.0))
                                                .h(px(2.5))
                                                .rounded(px(999.0))
                                                .bg(cc.bar.alpha(0.45))
                                                .opacity(0.0)
                                                .group_hover("ev-res-top", |s| s.opacity(1.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("ev-res-bot", uid))
                                        .group("ev-res-bot")
                                        .absolute()
                                        .bottom_0()
                                        .left(px(8.0))
                                        .right(px(4.0))
                                        .h(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::ResizeUpDown)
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
                                                .h(px(2.5))
                                                .rounded(px(999.0))
                                                .bg(cc.bar.alpha(0.45))
                                                .opacity(0.0)
                                                .group_hover("ev-res-bot", |s| s.opacity(1.0)),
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
        anim_days: f32,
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
            (col_idx + 1) as f32 / anim_days
        } else {
            col_idx as f32 / anim_days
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

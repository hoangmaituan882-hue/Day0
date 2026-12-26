use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    AnyElement, BorderStyle, Bounds, BoxShadow, Context, Corners, CursorStyle, Edges, FontWeight,
    Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, PaintQuad, ParentElement,
    PathBuilder, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, point,
    prelude::FluentBuilder, px, relative, size,
};
use crate::kit::spring;
use crate::kit::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::layout::{
    AllDaySpan, DAY_MINUTES, GridBlockKind, PlacedGridBlock, compute_drag_create_range_max,
    layout_all_day, layout_day_timed_ext, layout_days_timed_batch, snap_minutes_max,
    y_to_exact_minutes_max,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    CalendarColor, CalendarEvent, CardStyle, MAX_DAY_END_MINS, MonthPastEvents, PrepKind,
    Recurrence, RecurrenceRule, UiTheme, ViewMode, format_duration_ms, format_duration_short,
    format_minutes, weekday_short,
};
use day0_core::nlp::SlotCandidate;
use day0_core::screen_time::{ScreenTimeBlock, ScreenTimeDayData};

use crate::assets::{day_icon_by_key, event_icon_by_key, prep_kind_icon, resolve_event_icon};
use crate::palette::Day0Palette;
use crate::ui::app::{
    Day0App, GridLayoutSnapshot, MAX_HOUR_HEIGHT, MIN_HOUR_HEIGHT, TIME_GUTTER_W,
};
use crate::ui::drag::{DragKind, DragSession};
use crate::ui::glass::{GlassColorBlob, render_progressive_header_glass};
use crate::ui::i18n::UiText;
use crate::ui::liquid_pill::{
    ActivePillTarget, CardEdgeGeom, rebalance_preferred_right, render_liquid_pill_overlay,
};
use crate::ui::motion::{SPRING_CONTROL, SPRING_OVER, estimate_pill_width, smoothstep};
use crate::ui::nl_composer::{NlMode, candidate_tier_colors};
use crate::ui::weather::weather_icon_and_color;

const VIRTUAL_DRAG_ID: &str = "__drag_virtual__";

/// 网格背景整点横线与深夜延展区底纹（单 `canvas` 批绘制，替代 336–476 个每列整点 `div`）。
fn paint_grid_hour_lines(
    day_end_h: usize,
    hour_h: f32,
    grid_line_color: Hsla,
    midnight_border_color: Hsla,
    dark: bool,
    line_alpha: f32,
) -> AnyElement {
    let alpha = line_alpha.clamp(0.0, 1.0);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h_total = f32::from(bounds.size.height);
            if alpha <= 0.005 || w <= 0.5 || h_total <= 0.5 || hour_h <= 1.0 || day_end_h == 0 {
                return;
            }
            // 超过 24:00 的深夜延展区附极淡夜间底纹
            if day_end_h > 24 {
                let late_y0 = oy + 24.0 * hour_h;
                let late_y1 = (oy + day_end_h as f32 * hour_h).min(oy + h_total);
                if late_y1 > late_y0 {
                    let late_bg = if dark {
                        gpui::white().alpha(0.022 * alpha)
                    } else {
                        gpui::black().alpha(0.022 * alpha)
                    };
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            point(px(ox), px(late_y0)),
                            size(px(w), px(late_y1 - late_y0)),
                        ),
                        corner_radii: Corners::default(),
                        background: late_bg.into(),
                        border_widths: Edges::default(),
                        border_color: gpui::transparent_black(),
                        border_style: BorderStyle::Solid,
                    });
                }
            }
            let faded_grid_line = grid_line_color.alpha(grid_line_color.a * alpha);
            // 绘制 1..=day_end_h 全部 1px 整点底部分隔线
            for h in 1..=day_end_h {
                let y = oy + (h as f32 * hour_h - 1.0).max(0.0);
                window.paint_quad(PaintQuad {
                    bounds: Bounds::new(point(px(ox), px(y)), size(px(w), px(1.0))),
                    corner_radii: Corners::default(),
                    background: faded_grid_line.into(),
                    border_widths: Edges::default(),
                    border_color: gpui::transparent_black(),
                    border_style: BorderStyle::Solid,
                });
            }
            // 午夜 24:00 分界细线（对应原 h == 24 的 border_t_1）
            if day_end_h > 24 {
                let y_mid = oy + 24.0 * hour_h;
                let faded_mid = midnight_border_color.alpha(midnight_border_color.a * alpha);
                window.paint_quad(PaintQuad {
                    bounds: Bounds::new(point(px(ox), px(y_mid)), size(px(w), px(1.0))),
                    corner_radii: Corners::default(),
                    background: faded_mid.into(),
                    border_widths: Edges::default(),
                    border_color: gpui::transparent_black(),
                    border_style: BorderStyle::Solid,
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// 绘制柔和卡片「提前准备」帽左侧的彩色竖虚线条（与下方主卡片 3px 实心色条像素对齐）。
fn paint_prep_dashed_bar(color: Hsla, sharp: bool) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y) + 2.5;
            let y1 = f32::from(bounds.origin.y + bounds.size.height) - 2.0;
            let w = f32::from(bounds.size.width).max(2.5);
            if y1 <= y0 {
                return;
            }
            let dash_h = 4.5_f32;
            let gap_h = 3.2_f32;
            let inset = if sharp { 0.0 } else { 0.35 };
            let seg_w = (w - inset * 2.0).max(0.0);
            if seg_w <= 0.0 {
                return;
            }
            let mut y = y0;
            while y < y1 {
                let seg_h = (y1 - y).min(dash_h);
                if seg_h >= 1.5 {
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            point(px(x + inset), px(y)),
                            size(px(seg_w), px(seg_h)),
                        ),
                        corner_radii: Corners::default(),
                        background: color.into(),
                        border_widths: Edges::default(),
                        border_color: gpui::transparent_black(),
                        border_style: BorderStyle::Solid,
                    });
                }
                y += dash_h + gap_h;
            }
        },
    )
    .w(px(3.0))
    .h_full()
    .into_any_element()
}

/// 绘制单张日程卡片的 45° 柔和斜纹背景（复刻苹果日历/Fantastical 待定斜纹卡质感，自动裁切适配圆角与直角）。
pub(crate) fn paint_diagonal_card_stripes(stripe_color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 1.0 || h <= 1.0 {
                return;
            }
            let stripe_w = 4.0_f32;
            let pitch = 9.5_f32;
            let mut b = PathBuilder::fill();
            let mut any = false;
            let mut d = -h;
            while d < w {
                b.move_to(point(px(ox + d), px(oy + h)));
                b.line_to(point(px(ox + d + stripe_w), px(oy + h)));
                b.line_to(point(px(ox + d + h + stripe_w), px(oy)));
                b.line_to(point(px(ox + d + h), px(oy)));
                b.close();
                any = true;
                d += pitch;
            }
            if any {
                if let Ok(path) = b.build() {
                    window.paint_path(path, stripe_color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// 绘制饱和色块卡片「提前准备」帽的 45° 细斜纹底纹（同色系低饱和磨砂斜纹，一眼区分缓冲时间与主事项）。
fn paint_solid_prep_hatch(stripe_color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 2.0 || h <= 2.0 {
                return;
            }
            let step = 8.0_f32;
            let half_dx = 1.5 * std::f32::consts::FRAC_1_SQRT_2;
            let mut b = PathBuilder::fill();
            let mut any = false;
            let mut d = -h;
            while d < w + half_dx {
                b.move_to(point(px(ox + d - half_dx), px(oy + h)));
                b.line_to(point(px(ox + d + half_dx), px(oy + h)));
                b.line_to(point(px(ox + d + h + half_dx), px(oy)));
                b.line_to(point(px(ox + d + h - half_dx), px(oy)));
                b.close();
                any = true;
                d += step;
            }
            if any {
                if let Ok(path) = b.build() {
                    window.paint_path(path, stripe_color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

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
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(16.0),
            spread_radius: px(2.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().alpha(if dark { 0.36 } else { 0.16 } * spot_t),
            offset: point(px(0.0), px(5.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

#[derive(Clone, Copy)]
struct AnimatedPlacedBlock {
    left_pct: f32,
    width_pct: f32,
    top: f32,
    height: f32,
    card_w: f32,
    is_active_drag: bool,
    show_resize_dur: bool,
    dur_pill_fits: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CardTitleLayout {
    font_size: f32,
    line_height: f32,
    allow_wrap: bool,
    hide_inline_time: bool,
    tight_pad: bool,
}

/// 估算标题在指定宽度与字号下的折行数（连续 ASCII 单词整体换行，CJK 逐字折行）。
pub(crate) fn estimate_wrapped_lines(title: &str, avail_w: f32, font_size: f32) -> usize {
    let avail_w = avail_w.max(1.0);
    let scale = (font_size / 12.0).max(0.1);
    let char_w = |ch: char| -> f32 {
        let base = if ch == ' ' {
            3.8
        } else if ch.is_ascii() {
            7.2
        } else {
            12.4
        };
        base * scale
    };
    let mut lines = 1usize;
    let mut line_w = 0.0_f32;
    let mut chars = title.chars().peekable();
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
            if line_w > 0.0 && line_w + word_w > avail_w {
                lines += 1;
                line_w = 0.0;
            }
            if word_w > avail_w {
                let extra = ((word_w / avail_w).ceil() as usize).saturating_sub(1);
                lines += extra;
                line_w = word_w - (extra as f32) * avail_w;
            } else {
                line_w += word_w;
            }
        } else {
            let cw = char_w(ch);
            if line_w > 0.0 && line_w + cw > avail_w {
                lines += 1;
                line_w = cw;
            } else {
                line_w += cw;
            }
        }
    }
    lines
}

/// 根据卡片有效宽度自适应格式化底部起止时间文案，避免窄列截断成 `12:3…`：
/// - `avail_w >= 88px`：`12:30 – 13:30`（10.5px）
/// - `avail_w >= 66px`：`12:30–13:30`（9.5px 紧致连字符）
/// - `< 66px`：自动降级为开始时刻 `12:30`（9.5px）
fn format_bottom_time_adaptive(start_min: u16, end_min: u16, avail_w: f32) -> (String, f32) {
    let s = format_minutes(start_min);
    let e = format_minutes(end_min);
    if avail_w >= 88.0 {
        (format!("{s} – {e}"), 10.5)
    } else if avail_w >= 66.0 {
        (format!("{s}–{e}"), 9.5)
    } else {
        (s, 9.5)
    }
}

/// 自适应卡片标题字号、行高与折行策略：
/// - 矮卡（`< 36px`）先尝试默认单行无回归；若溢出则先释放柔和卡内联时刻并微缩单行；
///   仍溢出则在紧致内边距下自适应缩字号以多行完整容纳，绝不低于 `8.5px`。
/// - 常规卡（`>= 36px`）若折行超出可用高度，温和缩小字号避免底边裁切，绝不低于 `9.0px`。
fn fit_card_title_layout(
    title: &str,
    avail_w: f32,
    height: f32,
    solid: bool,
    inline_time_w: f32,
    reserve_bottom_time: bool,
) -> CardTitleLayout {
    if height < 36.0 {
        let base_font = if solid { 12.0_f32 } else { 11.5_f32 };
        let base_lh = if solid { 15.5_f32 } else { 14.5_f32 };

        // Step 0: 默认字号单行直出（零回归）
        let default_avail_w = if solid {
            avail_w.max(8.0)
        } else {
            (avail_w - inline_time_w - 5.0).max(8.0)
        };
        if estimate_wrapped_lines(title, default_avail_w, base_font) <= 1 {
            return CardTitleLayout {
                font_size: base_font,
                line_height: base_lh,
                allow_wrap: false,
                hide_inline_time: false,
                tight_pad: false,
            };
        }

        // Step 1: 优先微缩字号保持利落单行（Classic 回收内联时刻宽度）
        for &fs in &[12.0_f32, 11.5, 11.0, 10.5, 10.0] {
            if fs > base_font {
                continue;
            }
            let extra_w = if fs <= 10.5 { 4.0 } else { 0.0 };
            if estimate_wrapped_lines(title, (avail_w + extra_w).max(8.0), fs) <= 1 {
                return CardTitleLayout {
                    font_size: fs,
                    line_height: (fs * 1.24).max(11.5),
                    allow_wrap: false,
                    hide_inline_time: !solid,
                    tight_pad: fs <= 10.5,
                };
            }
        }

        // Step 2: 紧致内边距下自适应缩字号多行填充
        let tight_py = if height >= 24.5 { 1.5 } else { 1.0 };
        let inner_h = (height - tight_py * 2.0).max(12.0);
        let tight_w = (avail_w + 5.0).max(10.0);
        for &fs in &[11.0_f32, 10.5, 10.0, 9.5, 9.0, 8.5] {
            let lh = (fs * 1.12).max(9.6);
            let max_lines = (inner_h / lh).floor() as usize;
            if max_lines >= 2 && estimate_wrapped_lines(title, tight_w, fs) <= max_lines {
                return CardTitleLayout {
                    font_size: fs,
                    line_height: lh,
                    allow_wrap: true,
                    hide_inline_time: true,
                    tight_pad: true,
                };
            }
        }

        // Step 3: 超长标题兜底至最小可读字号 8.5px
        let fs = 8.5_f32;
        let lh = 9.6_f32;
        let max_lines = (inner_h / lh).floor() as usize;
        return CardTitleLayout {
            font_size: fs,
            line_height: lh,
            allow_wrap: max_lines >= 2,
            hide_inline_time: true,
            tight_pad: true,
        };
    }

    let avail_title_h = if solid {
        if reserve_bottom_time {
            (height - 26.0).max(15.5)
        } else {
            (height - 11.0).max(15.5)
        }
    } else {
        (height - 23.0).max(15.5)
    };
    if estimate_wrapped_lines(title, avail_w.max(8.0), 12.0) as f32 * 15.5 <= avail_title_h {
        return CardTitleLayout {
            font_size: 12.0,
            line_height: 15.5,
            allow_wrap: true,
            hide_inline_time: false,
            tight_pad: false,
        };
    }

    let tight_avail_h = avail_title_h + 4.0;
    let tight_w = (avail_w + 4.0).max(10.0);
    for &fs in &[11.0_f32, 10.5, 10.0, 9.5, 9.0] {
        let lh = fs * 1.20;
        if estimate_wrapped_lines(title, tight_w, fs) as f32 * lh <= tight_avail_h {
            return CardTitleLayout {
                font_size: fs,
                line_height: lh,
                allow_wrap: true,
                hide_inline_time: false,
                tight_pad: true,
            };
        }
    }

    CardTitleLayout {
        font_size: 9.0,
        line_height: 10.8,
        allow_wrap: true,
        hide_inline_time: false,
        tight_pad: true,
    }
}

/// 精确校验卡片右下角极简时长胶囊是否存在零遮挡留白空间：
/// - 必须同时满足横宽余量（窄列卡胶囊不占满底宽）及所有折行标题文字下方留白（绝不盖住文字）。
fn resize_dur_pill_fits(
    event: &CalendarEvent,
    card_w: f32,
    card_h: f32,
    pill_w: f32,
    solid_style: bool,
    time_at_bottom: bool,
    vertical_gap: f32,
) -> bool {
    if card_w < pill_w + 18.0 {
        return false;
    }

    let show_bottom_row = time_at_bottom && card_h >= 36.0;
    if show_bottom_row {
        let inner_w = (card_w - if solid_style { 14.0 } else { 18.0 }).max(0.0);
        let (lbl, fs) = format_bottom_time_adaptive(event.start_min, event.effective_end_min(), inner_w);
        let est_time_w = lbl.chars().count() as f32 * (fs * 0.56);
        if inner_w < est_time_w + pill_w + 12.0 {
            return false;
        }
    }

    let is_todo_block = event.todo_id.is_some();
    let is_virtual = event.id == VIRTUAL_DRAG_ID;
    let recurring = event.recurrence.is_recurring() || event.is_recurring_exception();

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

    let lines = estimate_wrapped_lines(&event.title, text_avail_w, 12.0);

    let content_bottom = if solid_style || time_at_bottom {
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

/// 实时拖拽或草稿编辑对可见事件列表的单条增量变更描述：
/// 避免在每帧拖拽或每次击键时全量克隆事件列表并重算所有 14 天的网格布局。
struct LiveTimedOverlay {
    replace_id: Option<String>,
    replacement: Option<CalendarEvent>,
    active_id: Option<String>,
    active_day: Option<NaiveDate>,
    is_resize_bottom: bool,
    show_resize_dur: bool,
    /// `Some(days)` 表示仅这些日期的定时布局可能受影响；`None` 表示涉及重复事件，回退全量重算。
    dirty_days: Option<Vec<NaiveDate>>,
    /// 变更是否影响全天通栏布局（纯定时拖拽/草稿时为 `false`，直接复用缓存 `all_day_spans`）。
    all_day_dirty: bool,
}

/// 收集单条定时事件在给定 `limit` 下触及的日期集合；若为重复事件返回 `false`（回退全量重算）。
fn collect_timed_event_days(ev: &CalendarEvent, limit: u16, out: &mut Vec<NaiveDate>) -> bool {
    if ev.all_day {
        return true;
    }
    if ev.recurrence.is_recurring() {
        return false;
    }
    if !out.contains(&ev.start_date) {
        out.push(ev.start_date);
    }
    if ev.effective_end_min() > limit {
        let next_day = ev.start_date + Duration::days(1);
        if !out.contains(&next_day) {
            out.push(next_day);
        }
    }
    true
}

/// 判断定时事件是否可能落在任意 `dirty_cols` 当天（含前一日跨午夜超出 `limit` 的次日尾段）。
#[inline]
fn event_touches_any_day(
    ev: &CalendarEvent,
    dirty_cols: &[(usize, NaiveDate)],
    limit: u16,
) -> bool {
    if ev.all_day {
        return false;
    }
    let has_tail = ev.effective_end_min() > limit;
    dirty_cols.iter().any(|&(_, day)| {
        ev.matches_occurrence(day)
            || (has_tail && ev.matches_occurrence(day - Duration::days(1)))
    })
}

/// 仅提取触及 `dirty_cols` 的定时事件并按原始顺序原位应用单条增量变更，供 `layout_day_timed_ext` 局部重算。
fn build_dirty_timed_events(
    visible_events: &[CalendarEvent],
    replace_id: Option<&str>,
    replacement: Option<&CalendarEvent>,
    dirty_cols: &[(usize, NaiveDate)],
    limit: u16,
) -> Vec<CalendarEvent> {
    let mut out = Vec::new();
    let mut replaced = false;
    for ev in visible_events {
        if !replaced && replace_id == Some(ev.id.as_str()) {
            replaced = true;
            if let Some(rep) = replacement {
                if event_touches_any_day(rep, dirty_cols, limit) {
                    out.push(rep.clone());
                }
            }
            continue;
        }
        if event_touches_any_day(ev, dirty_cols, limit) {
            out.push(ev.clone());
        }
    }
    if replace_id.is_none() {
        if let Some(rep) = replacement {
            if event_touches_any_day(rep, dirty_cols, limit) {
                out.push(rep.clone());
            }
        }
    }
    out
}

/// 仅提取全天事件并按原始顺序原位应用单条增量变更，供 `layout_all_day` 重算。
fn build_live_all_day_events(
    visible_events: &[CalendarEvent],
    replace_id: Option<&str>,
    replacement: Option<&CalendarEvent>,
) -> Vec<CalendarEvent> {
    let mut out = Vec::new();
    let mut replaced = false;
    for ev in visible_events {
        if !replaced && replace_id == Some(ev.id.as_str()) {
            replaced = true;
            if let Some(rep) = replacement {
                if rep.all_day {
                    out.push(rep.clone());
                }
            }
            continue;
        }
        if ev.all_day {
            out.push(ev.clone());
        }
    }
    if replace_id.is_none() {
        if let Some(rep) = replacement {
            if rep.all_day {
                out.push(rep.clone());
            }
        }
    }
    out
}

/// 全量回退路径（重复事件或非连续日期窗口）：复制 `visible_events` 并应用单条增量变更。
fn build_full_live_events(
    visible_events: &[CalendarEvent],
    replace_id: Option<&str>,
    replacement: Option<&CalendarEvent>,
) -> Vec<CalendarEvent> {
    let mut live = visible_events.to_vec();
    if let Some(rep) = replacement {
        if let Some(rid) = replace_id {
            if let Some(ev) = live.iter_mut().find(|e| e.id == rid) {
                *ev = rep.clone();
            }
        } else {
            live.push(rep.clone());
        }
    }
    live
}

impl Day0App {
    /// 解析实时拖拽或草稿编辑产生的单条增量事件变更与脏日集合：
    /// 1. 拖拽期间驱动冲突分列实时弹簧避让，仅重算受影响的 1–2 天；
    /// 2. 拖拉/双击新建松手后，草稿卡片继续以相同 ID 停留在时间轴上（改标题/时间/颜色实时联动网格）。
    fn resolve_live_timed_overlay(
        &self,
        visible_events: &[CalendarEvent],
        day_end_mins: u16,
        cx: &Context<Self>,
    ) -> LiveTimedOverlay {
        let limit = day_end_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
        let from_replace = |orig: &CalendarEvent,
                            updated: CalendarEvent,
                            active_id: Option<String>,
                            active_day: Option<NaiveDate>,
                            is_resize_bottom: bool,
                            show_resize_dur: bool|
         -> LiveTimedOverlay {
            let all_day_dirty = orig.all_day || updated.all_day;
            let mut dirty = Vec::with_capacity(4);
            let bounded = collect_timed_event_days(orig, limit, &mut dirty)
                && collect_timed_event_days(&updated, limit, &mut dirty);
            LiveTimedOverlay {
                replace_id: Some(orig.id.clone()),
                replacement: Some(updated),
                active_id,
                active_day,
                is_resize_bottom,
                show_resize_dur,
                dirty_days: bounded.then_some(dirty),
                all_day_dirty,
            }
        };
        let from_insert = |created: CalendarEvent,
                           active_id: Option<String>,
                           active_day: Option<NaiveDate>,
                           is_resize_bottom: bool,
                           show_resize_dur: bool|
         -> LiveTimedOverlay {
            let all_day_dirty = created.all_day;
            let mut dirty = Vec::with_capacity(2);
            let bounded = collect_timed_event_days(&created, limit, &mut dirty);
            LiveTimedOverlay {
                replace_id: None,
                replacement: Some(created),
                active_id,
                active_day,
                is_resize_bottom,
                show_resize_dur,
                dirty_days: bounded.then_some(dirty),
                all_day_dirty,
            }
        };
        let noop = |active_id: Option<String>,
                    active_day: Option<NaiveDate>,
                    is_resize_bottom: bool,
                    show_resize_dur: bool|
         -> LiveTimedOverlay {
            LiveTimedOverlay {
                replace_id: None,
                replacement: None,
                active_id,
                active_day,
                is_resize_bottom,
                show_resize_dur,
                dirty_days: Some(Vec::new()),
                all_day_dirty: false,
            }
        };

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
                    if let Some(orig) = visible_events.iter().find(|e| e.id == edit_id) {
                        let mut updated = orig.clone();
                        updated.title = live_title;
                        if orig.recurrence.is_recurring() && draft.recurrence.is_recurring() {
                            if let Some(occ) = draft.occurrence_date {
                                let delta = (draft.start_date - occ).num_days();
                                let span = (draft.end_date - draft.start_date).num_days().max(0);
                                updated.start_date = orig
                                    .start_date
                                    .checked_add_signed(Duration::days(delta))
                                    .unwrap_or(orig.start_date);
                                updated.end_date = updated
                                    .start_date
                                    .checked_add_signed(Duration::days(span))
                                    .unwrap_or(updated.start_date);
                            } else {
                                updated.start_date = draft.start_date;
                                updated.end_date = draft.end_date.max(draft.start_date);
                            }
                        } else {
                            updated.start_date = draft.start_date;
                            updated.end_date = draft.end_date.max(draft.start_date);
                        }
                        updated.all_day = draft.all_day;
                        updated.start_min = draft.start_min;
                        updated.end_min = draft
                            .end_min
                            .max(draft.start_min + 15)
                            .min(day_end_mins.max(draft.end_min));
                        updated.color = draft.color;
                        updated.recurrence = draft.recurrence;
                        updated.recurrence_rule = if draft.recurrence.is_recurring() {
                            draft
                                .recurrence_rule
                                .clone()
                                .and_then(RecurrenceRule::normalized)
                        } else {
                            None
                        };
                        updated.secondary = draft.secondary;
                        updated.icon = draft.icon.clone();
                        updated.solid_accent = draft.solid_accent;
                        updated.prep_mins = if draft.all_day { 0 } else { draft.prep_mins };
                        updated.prep_kind = if draft.all_day || draft.prep_mins == 0 {
                            PrepKind::None
                        } else {
                            draft.prep_kind.or_default_prep()
                        };
                        updated.striped = draft.striped;
                        return from_replace(orig, updated, None, None, false, false);
                    }
                } else {
                    let created = CalendarEvent {
                        id: VIRTUAL_DRAG_ID.to_string(),
                        title: live_title,
                        notes: String::new(),
                        start_date: draft.start_date,
                        end_date: draft.end_date.max(draft.start_date),
                        all_day: draft.all_day,
                        start_min: draft.start_min,
                        end_min: draft
                            .end_min
                            .max(draft.start_min + 15)
                            .min(day_end_mins.max(draft.end_min)),
                        color: draft.color,
                        recurrence: draft.recurrence,
                        todo_id: draft.todo_id.clone(),
                        completed: draft.completed,
                        secondary: draft.secondary,
                        icon: draft.icon.clone(),
                        solid_accent: draft.solid_accent,
                        prep_mins: if draft.all_day { 0 } else { draft.prep_mins },
                        prep_kind: if draft.all_day || draft.prep_mins == 0 {
                            PrepKind::None
                        } else {
                            draft.prep_kind.or_default_prep()
                        },
                        striped: draft.striped,
                        external_source: draft.external_source.clone(),
                        external_id: draft.external_id.clone(),
                        recurrence_rule: if draft.recurrence.is_recurring() {
                            draft
                                .recurrence_rule
                                .clone()
                                .and_then(RecurrenceRule::normalized)
                        } else {
                            None
                        },
                        recurrence_parent_id: draft.recurrence_parent_id.clone(),
                        original_start_date: draft.original_start_date,
                    };
                    return from_insert(created, None, None, false, false);
                }
            }
            return noop(None, None, false, false);
        };

        match &session.kind {
            DragKind::MoveEvent {
                hover_todo_drawer: true,
                ..
            } => noop(None, None, false, false),
            DragKind::MoveEvent {
                event,
                display_date,
                target_date,
                target_start_min,
                target_end_min,
                ..
            } => {
                let delta_days = (*target_date - *display_date).num_days();
                if let Some(orig) = visible_events.iter().find(|e| e.id == event.id) {
                    let mut updated = orig.clone();
                    if updated.recurrence.is_recurring() {
                        updated.start_date += Duration::days(delta_days);
                        updated.end_date += Duration::days(delta_days);
                    } else {
                        updated.start_date = *target_date;
                        updated.end_date = *target_date;
                    }
                    updated.start_min = *target_start_min;
                    updated.end_min = *target_end_min;
                    from_replace(
                        orig,
                        updated,
                        Some(event.id.clone()),
                        Some(*target_date),
                        false,
                        false,
                    )
                } else {
                    noop(Some(event.id.clone()), Some(*target_date), false, false)
                }
            }
            DragKind::ResizeTop {
                event,
                display_date,
                target_start_min,
            } => {
                if let Some(orig) = visible_events.iter().find(|e| e.id == event.id) {
                    let mut updated = orig.clone();
                    if !updated.all_day
                        && updated.end_date == updated.start_date + Duration::days(1)
                        && updated.end_min <= 4 * 60
                    {
                        updated.end_min = updated.effective_end_min();
                        updated.end_date = updated.start_date;
                    }
                    updated.start_min = *target_start_min;
                    from_replace(
                        orig,
                        updated,
                        Some(event.id.clone()),
                        Some(*display_date),
                        false,
                        true,
                    )
                } else {
                    noop(Some(event.id.clone()), Some(*display_date), false, true)
                }
            }
            DragKind::ResizePrep {
                event,
                display_date,
                target_prep_mins,
            } => {
                if let Some(orig) = visible_events.iter().find(|e| e.id == event.id) {
                    let mut updated = orig.clone();
                    updated.prep_mins = *target_prep_mins;
                    if *target_prep_mins > 0 && !updated.prep_kind.is_active() {
                        updated.prep_kind = PrepKind::Prep;
                    }
                    from_replace(
                        orig,
                        updated,
                        Some(event.id.clone()),
                        Some(*display_date),
                        false,
                        false,
                    )
                } else {
                    noop(Some(event.id.clone()), Some(*display_date), false, false)
                }
            }
            DragKind::ResizeBottom {
                event,
                display_date,
                target_end_min,
            } => {
                if let Some(orig) = visible_events.iter().find(|e| e.id == event.id) {
                    let mut updated = orig.clone();
                    if !updated.all_day && updated.end_date > updated.start_date {
                        updated.end_date = updated.start_date;
                    }
                    updated.end_min = *target_end_min;
                    from_replace(
                        orig,
                        updated,
                        Some(event.id.clone()),
                        Some(*display_date),
                        true,
                        true,
                    )
                } else {
                    noop(Some(event.id.clone()), Some(*display_date), true, true)
                }
            }
            DragKind::CreateTimed {
                date,
                anchor_min,
                current_min,
            } => {
                let txt = UiText::of(self.prefs.lang);
                let (s, e) = compute_drag_create_range_max(
                    *anchor_min,
                    *current_min,
                    session.step_mins(),
                    day_end_mins,
                );
                let created = CalendarEvent {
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
                    solid_accent: false,
                    prep_mins: 0,
                    prep_kind: PrepKind::None,
                    striped: false,
                    external_source: None,
                    external_id: None,
                    recurrence_rule: None,
                    recurrence_parent_id: None,
                    original_start_date: None,
                };
                from_insert(
                    created,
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
                let created = CalendarEvent {
                    id: VIRTUAL_DRAG_ID.to_string(),
                    title: todo.title.clone(),
                    notes: todo.notes.clone(),
                    start_date: *slot_day,
                    end_date: *slot_day,
                    all_day: false,
                    start_min: *start_min,
                    end_min: (*start_min + 60).min(day_end_mins),
                    color: todo.color,
                    recurrence: Recurrence::None,
                    todo_id: Some(todo.id.clone()),
                    completed: todo.completed,
                    secondary: false,
                    icon: None,
                    solid_accent: false,
                    prep_mins: 0,
                    prep_kind: PrepKind::None,
                    striped: false,
                    external_source: None,
                    external_id: None,
                    recurrence_rule: None,
                    recurrence_parent_id: None,
                    original_start_date: None,
                };
                from_insert(
                    created,
                    Some(VIRTUAL_DRAG_ID.to_string()),
                    Some(*slot_day),
                    false,
                    false,
                )
            }
            _ => noop(None, None, false, false),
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
        let now = Instant::now();
        let morph_active = self.spatial_morph.active;
        let hour_line_alpha = self.spatial_morph.hour_line_morph_alpha();
        let target_days = if morph_active {
            self.spatial_morph.grid_days_count.clamp(1, 14)
        } else {
            self.prefs.days_count.clamp(1, 14)
        };
        // 平滑弹簧驱动可见天数跨度：列头、全天通栏、竖线与所有时间卡片同步水平舒展/收缩，出入列沿右缘自然淡入淡出
        let anim_days = if reduce {
            target_days as f32
        } else {
            spring(
                "day0-grid-days-span",
                target_days as f32,
                SPRING_CONTROL.with_travel(!morph_active),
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
        let est_w = (avail_w - TIME_GUTTER_W).max(200.0);
        let measured_w = f32::from(self.grid_content_bounds.get().size.width);
        let content_w = if measured_w > 60.0 && (measured_w - est_w).abs() < 24.0 {
            measured_w
        } else {
            est_w
        };
        let col_w = (content_w / anim_days).max(36.0);
        let pan_px = self.evaluate_pan_offset(reduce, window);
        let is_panning = pan_px.abs() > 0.05;
        let extra_left: usize = if pan_px > 0.05 {
            ((pan_px / col_w).ceil() as usize).clamp(1, 3)
        } else {
            0
        };
        let extra_right: usize = if pan_px < -0.05 {
            (((-pan_px) / col_w).ceil() as usize).clamp(1, 3)
        } else {
            0
        };
        let grid_anchor = if morph_active {
            self.spatial_morph.grid_anchor
        } else {
            self.anchor_date
        };
        let days: Vec<NaiveDate> = (-(extra_left as i64)..(render_count + extra_right) as i64)
            .map(|off| grid_anchor + Duration::days(off))
            .collect();

        // 网格 ↔ 议程切换轻盈淡入（空间变形期间禁用，仅在 190ms 过渡期内请求动画帧，静止 0% CPU）
        let mode_reveal_op = if reduce || morph_active {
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
        let day_end_h = self.prefs.clamped_day_end_hour() as usize;
        let day_end_mins = self.prefs.day_end_mins();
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
                let max_scroll = (hour_h * day_end_h as f32 - vp_h).max(0.0);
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
        self.step_grid_scroll_anim(reduce, window);
        let spotlight = self.evaluate_spotlight(reduce, window);
        let spot_ref = spotlight
            .as_ref()
            .filter(|(_, _, t, _)| *t > 0.001)
            .map(|(id, day, t, lift)| (id.as_str(), *day, *t, *lift));

        let total_grid_h = hour_h * day_end_h as f32;
        let now_top = (self.now_mins as f32 / 60.0) * hour_h;

        let target_highlight = self.drag.as_ref().and_then(DragSession::target_day_highlight);
        let dragged_id = self
            .drag
            .as_ref()
            .and_then(DragSession::dragged_event_id)
            .map(str::to_string);
        let allday_preview = self.active_allday_preview(&days);

        // 实时冲突分列布局 + 弹簧步进 + 液态时间胶囊坐标求解（无拖拽/草稿时走 O(1) 零克隆快照缓存）
        let active_drag = self.drag.as_ref().filter(|d| d.active);
        let has_live_overlay = match active_drag {
            Some(session) => matches!(
                &session.kind,
                DragKind::MoveEvent {
                    hover_todo_drawer: false,
                    ..
                } | DragKind::ResizeTop { .. }
                    | DragKind::ResizePrep { .. }
                    | DragKind::ResizeBottom { .. }
                    | DragKind::CreateTimed { .. }
                    | DragKind::ScheduleTodo {
                        hover_slot: Some(_),
                        ..
                    }
            ),
            None => self.draft.is_some(),
        };
        let days_contiguous = !days.is_empty()
            && days
                .iter()
                .enumerate()
                .all(|(i, &d)| d == days[0] + Duration::days(i as i64));

        enum GridLayoutSource {
            Cached(Rc<GridLayoutSnapshot>),
            Delta {
                base: Rc<GridLayoutSnapshot>,
                all_day_override: Option<(Vec<AllDaySpan>, usize)>,
                day_overrides: Vec<(usize, Vec<PlacedGridBlock>)>,
            },
            Live(GridLayoutSnapshot),
        }
        impl GridLayoutSource {
            #[inline]
            fn all_day(&self) -> (&[AllDaySpan], usize) {
                match self {
                    Self::Cached(rc) => (&rc.all_day_spans, rc.all_day_lanes),
                    Self::Delta {
                        base,
                        all_day_override,
                        ..
                    } => match all_day_override {
                        Some((spans, lanes)) => (spans.as_slice(), *lanes),
                        None => (&base.all_day_spans, base.all_day_lanes),
                    },
                    Self::Live(s) => (&s.all_day_spans, s.all_day_lanes),
                }
            }

            #[inline]
            fn day_blocks(&self, col_idx: usize) -> &[PlacedGridBlock] {
                match self {
                    Self::Cached(rc) => &rc.day_blocks[col_idx],
                    Self::Delta {
                        base,
                        day_overrides,
                        ..
                    } => day_overrides
                        .iter()
                        .find(|(idx, _)| *idx == col_idx)
                        .map(|(_, blocks)| blocks.as_slice())
                        .unwrap_or(&base.day_blocks[col_idx]),
                    Self::Live(s) => &s.day_blocks[col_idx],
                }
            }
        }

        // 始终维护基础布局快照缓存（含拖拽/草稿编辑期间），未受影响的列直接零分配复用基础快照
        let base_snap_opt: Option<Rc<GridLayoutSnapshot>> = if days_contiguous {
            let cache_key = (
                days[0],
                days.len(),
                self.events_rev,
                self.hidden_colors_bitmask(),
                self.prefs.focus_mask,
                day_end_mins,
            );
            let cached = self
                .grid_layout_cache
                .borrow()
                .as_ref()
                .and_then(|(k, v)| (*k == cache_key).then(|| Rc::clone(v)));
            Some(if let Some(hit) = cached {
                hit
            } else {
                let visible_rc = self.visible_events_rc();
                let (all_day_spans, all_day_lanes) = layout_all_day(&visible_rc, &days);
                let day_blocks = layout_days_timed_batch(
                    &visible_rc,
                    &days,
                    self.prefs.focus_mask,
                    day_end_mins,
                );
                let rc = Rc::new(GridLayoutSnapshot {
                    all_day_spans,
                    all_day_lanes,
                    day_blocks,
                });
                *self.grid_layout_cache.borrow_mut() = Some((cache_key, Rc::clone(&rc)));
                rc
            })
        } else {
            None
        };

        let (
            layout_src,
            active_timed_id,
            active_timed_day,
            is_resize_bottom,
            show_resize_dur,
        ) = if !has_live_overlay {
            if let Some(snap_rc) = base_snap_opt {
                (GridLayoutSource::Cached(snap_rc), None, None, false, false)
            } else {
                let visible_rc = self.visible_events_rc();
                let (all_day_spans, all_day_lanes) = layout_all_day(&visible_rc, &days);
                let day_blocks = layout_days_timed_batch(
                    &visible_rc,
                    &days,
                    self.prefs.focus_mask,
                    day_end_mins,
                );
                (
                    GridLayoutSource::Live(GridLayoutSnapshot {
                        all_day_spans,
                        all_day_lanes,
                        day_blocks,
                    }),
                    None,
                    None,
                    false,
                    false,
                )
            }
        } else {
            let visible_rc = self.visible_events_rc();
            let overlay = self.resolve_live_timed_overlay(&visible_rc, day_end_mins, cx);
            let limit = day_end_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
            let src = if let Some(base_rc) = base_snap_opt {
                let all_day_override = if overlay.all_day_dirty {
                    let live_all_day = build_live_all_day_events(
                        &visible_rc,
                        overlay.replace_id.as_deref(),
                        overlay.replacement.as_ref(),
                    );
                    Some(layout_all_day(&live_all_day, &days))
                } else {
                    None
                };
                let day_overrides = if let Some(ref dirty_days) = overlay.dirty_days {
                    let dirty_cols: Vec<(usize, NaiveDate)> = days
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &d)| dirty_days.contains(&d).then_some((i, d)))
                        .collect();
                    if dirty_cols.is_empty() {
                        Vec::new()
                    } else {
                        let dirty_events = build_dirty_timed_events(
                            &visible_rc,
                            overlay.replace_id.as_deref(),
                            overlay.replacement.as_ref(),
                            &dirty_cols,
                            limit,
                        );
                        dirty_cols
                            .into_iter()
                            .map(|(col_idx, day)| {
                                (
                                    col_idx,
                                    layout_day_timed_ext(
                                        &dirty_events,
                                        day,
                                        self.prefs.focus_mask,
                                        day_end_mins,
                                    ),
                                )
                            })
                            .collect()
                    }
                } else {
                    let full_live = build_full_live_events(
                        &visible_rc,
                        overlay.replace_id.as_deref(),
                        overlay.replacement.as_ref(),
                    );
                    days.iter()
                        .enumerate()
                        .map(|(col_idx, &day)| {
                            (
                                col_idx,
                                layout_day_timed_ext(
                                    &full_live,
                                    day,
                                    self.prefs.focus_mask,
                                    day_end_mins,
                                ),
                            )
                        })
                        .collect()
                };
                GridLayoutSource::Delta {
                    base: base_rc,
                    all_day_override,
                    day_overrides,
                }
            } else {
                let full_live = build_full_live_events(
                    &visible_rc,
                    overlay.replace_id.as_deref(),
                    overlay.replacement.as_ref(),
                );
                let (all_day_spans, all_day_lanes) = layout_all_day(&full_live, &days);
                let day_blocks = days
                    .iter()
                    .map(|&day| {
                        layout_day_timed_ext(&full_live, day, self.prefs.focus_mask, day_end_mins)
                    })
                    .collect();
                GridLayoutSource::Live(GridLayoutSnapshot {
                    all_day_spans,
                    all_day_lanes,
                    day_blocks,
                })
            };
            (
                src,
                overlay.active_id,
                overlay.active_day,
                overlay.is_resize_bottom,
                overlay.show_resize_dur,
            )
        };
        let (all_day_spans, lane_count) = layout_src.all_day();
        let target_all_day_h = (lane_count.max(1) as f32) * 26.0 + 10.0;
        let all_day_h = if reduce {
            target_all_day_h
        } else {
            spring("day0-allday-h", target_all_day_h, SPRING_CONTROL, window, cx).max(32.0)
        };
        let dt = self.card_flow.next_dt();
        if let (Some(&first_d), Some(&last_d)) = (days.first(), days.last()) {
            self.card_flow
                .prune_outside(first_d - Duration::days(7), last_d + Duration::days(7));
        }

        // 网格「对照」模式：按每列真实渲染宽度 `col_w` 平滑分轨（宽列 52% 规划 / 48% 屏幕时间；窄列 `< 120px` 自动收束为右缘律动色带）
        let picking = self.nl_mode == NlMode::Picking;
        let compare_on = self.prefs.screen_time_enabled
            && self.prefs.grid_compare_screen_time
            && self.screen_time.is_connected()
            && !picking;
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
        let retract_key = self
            .liquid_pill
            .retracting_key()
            .map(|(id, d)| (id.to_string(), d));
        let retract_was_bottom = matches!(
            &self.liquid_pill,
            crate::ui::liquid_pill::LiquidPillState::Retracting { edge, .. } if edge.is_bottom
        );
        let retract_orig_top = match &self.liquid_pill {
            crate::ui::liquid_pill::LiquidPillState::Retracting { edge, .. } if !edge.is_bottom => {
                Some(edge.card_top)
            }
            _ => None,
        };
        let mut per_day_blocks: Vec<(Cow<'_, [PlacedGridBlock]>, Vec<AnimatedPlacedBlock>)> =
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
            let col_has_compare = day <= self.today;
            let col_planned_frac = if col_has_compare { planned_frac } else { 1.0 };
            let base_placed: &[PlacedGridBlock] = layout_src.day_blocks(col_idx);
            let needs_rebalance = prefer_right_id.is_some_and(|pref_id| {
                base_placed.iter().any(|b| {
                    b.sub_cols > 1
                        && b.sub_col != b.sub_cols - 1
                        && matches!(&b.kind, GridBlockKind::Event { event } if event.id == pref_id)
                })
            });
            let placed: Cow<'_, [PlacedGridBlock]> = if needs_rebalance {
                let mut cloned = base_placed.to_vec();
                rebalance_preferred_right(&mut cloned, prefer_right_id);
                Cow::Owned(cloned)
            } else {
                Cow::Borrowed(base_placed)
            };
            let mut animated_col = Vec::with_capacity(placed.len());
            for block in placed.iter() {
                let raw_top = (block.start_min as f32 / 60.0) * hour_h + 1.0;
                let raw_h = (((block.end_min.saturating_sub(block.start_min)).max(20) as f32
                    / 60.0)
                    * hour_h
                    - 2.5)
                    .max(22.0);
                let target_left = block.sub_col as f32 / block.sub_cols.max(1) as f32;
                let target_width = 1.0 / block.sub_cols.max(1) as f32;

                let (anim_l, anim_w, anim_t, anim_h, is_active, dur_pill_fits, card_w) =
                    match &block.kind {
                        GridBlockKind::Event { event } => {
                            let is_tail_segment = block.start_min != event.start_min;
                            let is_active = !is_tail_segment
                                && active_timed_id.as_deref() == Some(event.id.as_str())
                                && active_timed_day == Some(day);
                            let flow_key = if is_tail_segment {
                                (format!("{}#tail", event.id), day)
                            } else {
                                (event.id.clone(), day)
                            };
                            let (l, w, t, h, moving) = self.card_flow.step_card(
                                flow_key,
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
                            let card_solid = self.prefs.card_style.is_solid_for(event.solid_accent);
                            let card_pad_x = if card_solid { 2.0 } else { 2.5 };
                            let eff_l = l * col_planned_frac;
                            let eff_w = w * col_planned_frac;
                            let slot_f = col_idx as f32 - extra_left as f32;
                            let card_left_x = TIME_GUTTER_W
                                + slot_f * col_w
                                + pan_px
                                + eff_l * col_w
                                + card_pad_x;
                            let card_w = (eff_w * col_w - card_pad_x * 2.0).max(0.0);
                            let is_resize_pill_owner = self
                                .last_resize_pill
                                .as_ref()
                                .is_some_and(|(pid, pday, _)| pid == &event.id && *pday == day);
                            let (fits_active, fits_render, dur) =
                                if (is_active && show_resize_dur) || is_resize_pill_owner {
                                    let dur = event.duration_mins();
                                    let est_pill_w =
                                        estimate_pill_width(&format_duration_short(dur), 10.0, 6.0);
                                    let time_at_bottom = self.prefs.card_time_at_bottom;
                                    let fa = if is_active && show_resize_dur {
                                        resize_dur_pill_fits(
                                            event,
                                            card_w,
                                            h,
                                            est_pill_w,
                                            card_solid,
                                            time_at_bottom,
                                            6.0,
                                        )
                                    } else {
                                        false
                                    };
                                    let fr = resize_dur_pill_fits(
                                        event,
                                        card_w,
                                        h,
                                        est_pill_w,
                                        card_solid,
                                        time_at_bottom,
                                        2.0,
                                    );
                                    (fa, fr, dur)
                                } else {
                                    (false, false, 0)
                                };
                            let prep_eff = if is_tail_segment {
                                0
                            } else {
                                event.effective_prep_mins()
                            };
                            let prep_h_px = if prep_eff > 0 {
                                (prep_eff as f32 / 60.0) * hour_h
                            } else {
                                0.0
                            };
                            if is_active {
                                if show_resize_dur && fits_active {
                                    active_resize_pill = Some((event.id.clone(), day, dur));
                                }
                                let is_resize_prep = self.drag.as_ref().is_some_and(|s| {
                                    s.active
                                        && matches!(
                                            &s.kind,
                                            DragKind::ResizePrep { event: de, .. }
                                                if de.id == event.id
                                        )
                                });
                                let anchor_min = if is_resize_prep {
                                    event.start_min.saturating_sub(prep_eff)
                                } else if is_resize_bottom {
                                    event.effective_end_min()
                                } else {
                                    event.start_min
                                };
                                let target_edge_y = if is_resize_prep {
                                    (t - prep_h_px).clamp(11.0, total_grid_h - 11.0)
                                } else if is_resize_bottom {
                                    (t + h).clamp(11.0, total_grid_h - 11.0)
                                } else {
                                    t.clamp(11.0, total_grid_h - 11.0)
                                };
                                active_pill_target = Some(ActivePillTarget {
                                    target_y: target_edge_y,
                                    edge: CardEdgeGeom {
                                        card_left: card_left_x,
                                        card_top: if is_resize_prep {
                                            (t - prep_h_px).max(0.0)
                                        } else {
                                            t
                                        },
                                        card_bot: t + h,
                                        solid: card_solid,
                                        is_bottom: is_resize_bottom,
                                    },
                                    target_key: (event.id.clone(), day),
                                    minutes: anchor_min,
                                    color: event.color,
                                });
                            } else if !is_tail_segment
                                && retract_key
                                    .as_ref()
                                    .is_some_and(|(rid, rday)| rid == &event.id && *rday == day)
                            {
                                let retract_card_top = if !retract_was_bottom
                                    && prep_h_px > 0.0
                                    && retract_orig_top.is_some_and(|orig_top| {
                                        (orig_top - (t - prep_h_px)).abs() < (orig_top - t).abs()
                                    }) {
                                    (t - prep_h_px).max(0.0)
                                } else {
                                    t
                                };
                                retract_live_edge = Some(CardEdgeGeom {
                                    card_left: card_left_x,
                                    card_top: retract_card_top,
                                    card_bot: t + h,
                                    solid: card_solid,
                                    is_bottom: retract_was_bottom,
                                });
                            }
                            (eff_l, eff_w, t, h, is_active, fits_render, card_w)
                        }
                        GridBlockKind::Cluster { .. } => {
                            let eff_l = target_left * col_planned_frac;
                            let eff_w = target_width * col_planned_frac;
                            let cw = (eff_w * col_w - 5.0).max(0.0);
                            (eff_l, eff_w, raw_top, raw_h, false, false, cw)
                        }
                    };

                animated_col.push(AnimatedPlacedBlock {
                    left_pct: anim_l,
                    width_pct: anim_w,
                    top: anim_t,
                    height: anim_h,
                    card_w,
                    is_active_drag: is_active,
                    show_resize_dur: is_active && show_resize_dur,
                    dur_pill_fits,
                });
            }
            per_day_blocks.push((placed, animated_col));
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
        let resize_pill_active = active_resize_pill.is_some() || resize_pill_vis >= 0.02;
        if !resize_pill_active {
            self.last_resize_pill = None;
        }
        let target_pill_dur_w = self
            .last_resize_pill
            .as_ref()
            .map(|(_, _, dur)| estimate_pill_width(&format_duration_short(*dur), 10.0, 6.0))
            .unwrap_or(28.0);
        let resize_pill_w = if reduce || !resize_pill_active {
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
            let pill_style = if frame.solid {
                CardStyle::Solid
            } else {
                CardStyle::Classic
            };
            let (bg, fg, spec) =
                pal.liquid_pill_colors(frame.color, self.prefs.dark_mode, pill_style);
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
        let any_compare_col = show_right_track && days.iter().any(|&d| d <= self.today);
        let target_header_h = if compact_header {
            42.0
        } else if show_lunar && any_compare_col {
            54.0
        } else if show_lunar || any_compare_col {
            47.0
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
                .map(|&d| {
                    if d <= self.today {
                        self.screen_time.day_data(d).cloned()
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            vec![None; days.len()]
        };
        let hover_checklist = if picking {
            self.render_nl_hover_checklist(&days, extra_left, pan_px, anim_days, hour_h, pal)
        } else {
            None
        };

        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let emit_glass_blobs = self.should_emit_glass_blobs(ViewMode::Grid);
        let dark = self.prefs.dark_mode;
        let glass_tokens = is_glass.then(|| pal.glass(dark));
        let header_glass: Option<AnyElement> = if let Some(g) = glass_tokens {
            let sticky_h = header_h + all_day_h;
            let vp_bounds = self.grid_viewport_bounds.get();
            let vp_w = f32::from(vp_bounds.size.width);
            let vp_h_raw = f32::from(vp_bounds.size.height);
            let (vp_origin_x, vp_origin_y, vp_h) = if vp_w > 1.0 && vp_h_raw > 1.0 {
                (
                    f32::from(vp_bounds.origin.x),
                    f32::from(vp_bounds.origin.y),
                    vp_h_raw,
                )
            } else {
                let fallback_y = 34.0 + 58.0 + sticky_h;
                (
                    0.0,
                    fallback_y,
                    (f32::from(window.viewport_size().height) - fallback_y).max(200.0),
                )
            };
            if emit_glass_blobs {
                let scroll_y = f32::from(self.grid_scroll.offset().y);
                let vis_top = vp_origin_y - sticky_h - 96.0;
                let vis_bot = vp_origin_y + vp_h + 40.0;
                let card_style = self.prefs.card_style;
                let today = self.today;

                let mut blobs = self.glass_blobs.borrow_mut();
                blobs.clear();
                for (col_idx, ((&day, (placed_col, anims_col)), st_opt)) in days
                    .iter()
                    .zip(per_day_blocks.iter())
                    .zip(per_day_st.iter())
                    .enumerate()
                {
                    let slot_f = col_idx as f32 - extra_left as f32;
                    let col_origin_x = vp_origin_x + TIME_GUTTER_W + slot_f * col_w + pan_px;
                    for (block, anim) in placed_col.iter().zip(anims_col.iter()) {
                        let card_y = vp_origin_y + anim.top + scroll_y;
                        let card_h = anim.height;
                        if card_y + card_h < vis_top || card_y > vis_bot {
                            continue;
                        }
                        let card_x = col_origin_x + anim.left_pct * col_w;
                        let card_w = anim.card_w.max(anim.width_pct * col_w);
                        let color = match &block.kind {
                            GridBlockKind::Event { event } => {
                                let ev_style = card_style.resolve_for(event.solid_accent);
                                let cc = pal.card_styled(event.color, dark, ev_style);
                                if !dark && ev_style == CardStyle::Classic {
                                    // 轻度向色条高饱和色过渡，让浅色柔和卡片在毛玻璃背后呈现清透云雾感
                                    gpui::Hsla {
                                        h: cc.bar.h,
                                        s: cc.bg.s + (cc.bar.s - cc.bg.s) * 0.48,
                                        l: cc.bg.l + (cc.bar.l - cc.bg.l) * 0.42,
                                        a: 1.0,
                                    }
                                } else {
                                    cc.bg
                                }
                            }
                            GridBlockKind::Cluster { .. } => {
                                pal.card(CalendarColor::Slate, dark).bg
                            }
                        };
                        blobs.push(GlassColorBlob {
                            x: card_x,
                            y: card_y,
                            w: card_w,
                            h: card_h,
                            color,
                        });
                    }
                    if show_right_track && day <= today {
                        if let Some(st_day) = st_opt.as_deref() {
                            let st_x = col_origin_x + planned_frac * col_w;
                            for blk in &st_day.blocks {
                                let st_top = (blk.start_min as f32 / 60.0) * hour_h + 1.0;
                                let st_h = (((blk.end_min.max(blk.start_min + 1) - blk.start_min)
                                    as f32
                                    / 60.0)
                                    * hour_h
                                    - 2.0)
                                    .max(4.0);
                                let st_y = vp_origin_y + st_top + scroll_y;
                                if st_y + st_h < vis_top || st_y > vis_bot {
                                    continue;
                                }
                                blobs.push(GlassColorBlob {
                                    x: st_x,
                                    y: st_y,
                                    w: right_track_w,
                                    h: st_h,
                                    color: gpui::rgb(blk.dominant_color).into(),
                                });
                            }
                        }
                    }
                }
                Some(render_progressive_header_glass(
                    vp_origin_x,
                    vp_origin_y - sticky_h,
                    avail_w,
                    sticky_h,
                    &blobs,
                    &g,
                    dark,
                    reduce,
                ))
            } else {
                Some(render_progressive_header_glass(
                    vp_origin_x,
                    vp_origin_y - sticky_h,
                    avail_w,
                    sticky_h,
                    &[],
                    &g,
                    dark,
                    reduce,
                ))
            }
        } else {
            if emit_glass_blobs && !self.glass_blobs.borrow().is_empty() {
                self.glass_blobs.borrow_mut().clear();
            }
            None
        };

        let interactive = !self.is_grid_morph_exiting();
        let grid_scroll_y = f32::from(self.grid_scroll.offset().y);

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(mode_reveal_op)
            .when(interactive, |el| {
                el.on_scroll(cx.listener(Self::handle_calendar_scroll))
                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
            })
            // 顶部粘滞列头组（星期与日期列头 + 全天通栏，液态玻璃主题下背后铺渐进式滚动模糊层）
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .when_some(header_glass, |el, gl| el.child(gl))
                    // 1. 星期与日期列头（随 `anim_days` 弹簧平滑水平滑移伸缩，窄列自动切双行防裁切）
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(header_h))
                            .items_center()
                            .bg(if is_glass {
                                gpui::transparent_black()
                            } else {
                                pal.bg_window
                            })
                            .border_b_1()
                            .border_color(if let Some(g) = glass_tokens {
                                g.divider
                            } else {
                                pal.grid_line
                            })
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
                                        let focal_pulse = self
                                            .spatial_morph
                                            .focal_pulse_strength(day, reduce, now);
                                        let lunar_str = if show_lunar {
                                            Some(lunar_short_label(day, lang))
                                        } else {
                                            None
                                        };
                                        let slot_f = idx as f32 - extra_left as f32;
                                        let col_alpha = if span_animating && slot_f >= 0.0 {
                                            smoothstep(
                                                0.0,
                                                0.72,
                                                (anim_days - slot_f).clamp(0.0, 1.0),
                                            )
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
                                                if let Some(g) = glass_tokens {
                                                    g.row_selected
                                                } else {
                                                    pal.bg_pill
                                                }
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
                                            .when(is_panning, |el| {
                                                el.left(px(slot_f * col_w + pan_px)).w(px(col_w))
                                            })
                                            .when(!is_panning, |el| {
                                                el.left(relative(slot_f / anim_days))
                                                    .w(relative(1.0 / anim_days))
                                            })
                                            .opacity(col_alpha)
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(1.0))
                                            .bg(gpui::transparent_black())
                                            .when(interactive, |el| {
                                                el.cursor(CursorStyle::OpenHand)
                                                    .hover(|s| {
                                                        s.bg(if let Some(g) = glass_tokens {
                                                            g.row_hover
                                                        } else {
                                                            pal.bg_hover
                                                        })
                                                    })
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(
                                                            move |this,
                                                                  ev: &MouseDownEvent,
                                                                  _,
                                                                  cx| {
                                                                cx.stop_propagation();
                                                                this.start_day_header_pan(
                                                                    day, col_w, false, ev, cx,
                                                                );
                                                            },
                                                        ),
                                                    )
                                                    .on_mouse_down(
                                                        MouseButton::Right,
                                                        cx.listener(
                                                            move |this,
                                                                  ev: &MouseDownEvent,
                                                                  _,
                                                                  cx| {
                                                                if !this
                                                                    .drag
                                                                    .as_ref()
                                                                    .is_some_and(|d| d.active)
                                                                {
                                                                    cx.stop_propagation();
                                                                    this.open_day_marker_popover(
                                                                        day,
                                                                        ev.position,
                                                                        false,
                                                                        cx,
                                                                    );
                                                                }
                                                            },
                                                        ),
                                                    )
                                            })
                                            .when(focal_pulse > 0.004, |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .left(px(3.0))
                                                        .right(px(3.0))
                                                        .top(px(2.0))
                                                        .bottom(px(2.0))
                                                        .rounded(px(8.0))
                                                        .bg(pal.today_badge_bg.alpha(
                                                            (if dark { 0.18 } else { 0.11 })
                                                                * focal_pulse,
                                                        ))
                                                        .border_1()
                                                        .border_color(
                                                            pal.today_badge_bg
                                                                .alpha(0.52 * focal_pulse),
                                                        ),
                                                )
                                            });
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
                                        let st_total_str = if show_right_track && day <= self.today {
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
                                            (Some(l), Some(st)) => Some(format!("{l}  {st}")),
                                            (Some(l), None) => Some(l),
                                            (None, Some(st)) => Some(st),
                                            (None, None) => None,
                                        };
                                        if compact_header {
                                            cell.child(
                                                h_flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap(px(2.5))
                                                    .child(weekday_lbl)
                                                    .when_some(day_icon, |el, ic| {
                                                        el.child(
                                                            Icon::new(ic)
                                                                .size(px(9.5))
                                                                .text_color(pal.today_badge_bg),
                                                        )
                                                    }),
                                            )
                                            .child(date_badge)
                                        } else {
                                            let show_temp_range = col_w >= 170.0;
                                            let show_temp_short = col_w >= 104.0;
                                            cell.child(
                                                h_flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap(px(5.0))
                                                    .child(date_badge)
                                                    .child(weekday_lbl)
                                                    .when_some(day_icon, |el, ic| {
                                                        el.child(
                                                            Icon::new(ic)
                                                                .size(px(12.0))
                                                                .text_color(pal.today_badge_bg),
                                                        )
                                                    })
                                                    .when_some(day_weather, |el, w| {
                                                        let (w_ic, w_col) =
                                                            weather_icon_and_color(w.kind, dark);
                                                        el.child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap(px(2.5))
                                                                .child(
                                                                    Icon::new(w_ic)
                                                                        .size(px(12.0))
                                                                        .text_color(w_col),
                                                                )
                                                                .when(show_temp_short, |t| {
                                                                    t.child(
                                                                        div()
                                                                            .text_size(px(10.5))
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.text_secondary,
                                                                            )
                                                                            .child(
                                                                                if show_temp_range {
                                                                                    w.range_temp()
                                                                                } else {
                                                                                    w.short_temp()
                                                                                },
                                                                            ),
                                                                    )
                                                                }),
                                                        )
                                                    }),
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
                            .border_color(if is_glass {
                                gpui::transparent_black()
                            } else {
                                pal.border
                            })
                            .bg(if is_glass {
                                gpui::transparent_black()
                            } else {
                                pal.bg_window
                            })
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
                                    .children((0..days.len()).map(|i| {
                                        let slot_f = i as f32 - extra_left as f32;
                                        let col_alpha = if span_animating && slot_f >= 0.0 {
                                            smoothstep(
                                                0.0,
                                                0.72,
                                                (anim_days - slot_f).clamp(0.0, 1.0),
                                            )
                                        } else {
                                            1.0
                                        };
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .when(is_panning, |el| {
                                                el.left(px(slot_f * col_w + pan_px)).w(px(col_w))
                                            })
                                            .when(!is_panning, |el| {
                                                el.left(relative(slot_f / anim_days))
                                                    .w(relative(1.0 / anim_days))
                                            })
                                            .opacity(col_alpha)
                                            .when(i > 0, |el| {
                                                el.border_l_1().border_color(pal.grid_line)
                                            })
                                    }))
                                    .when(picking, |el| el.opacity(0.42))
                                    .children({
                                        let mut normal_pills: Vec<AnyElement> =
                                            Vec::with_capacity(all_day_spans.len());
                                        let mut lifted_pills: Vec<AnyElement> = Vec::new();
                                        for (idx, span) in all_day_spans.iter().enumerate() {
                                            let is_ghost = dragged_id.as_deref()
                                                == Some(span.event_id.as_str());
                                            let is_spot_target = spot_ref.is_some_and(
                                                |(spot_id, _, _, _)| span.event_id == spot_id,
                                            );
                                            let span_start_day = days
                                                .get(span.col_start)
                                                .copied()
                                                .unwrap_or(self.today);
                                            let span_end_day = days
                                                .get((span.col_start + span.col_span).saturating_sub(1))
                                                .copied()
                                                .unwrap_or(self.today);
                                            let is_past_span = span_end_day < self.today;
                                            let el = self.render_all_day_pill(
                                                span,
                                                span_start_day,
                                                anim_days,
                                                extra_left,
                                                col_w,
                                                pan_px,
                                                idx,
                                                is_ghost,
                                                is_past_span,
                                                spot_ref,
                                                pal,
                                                cx,
                                            );
                                            if is_spot_target {
                                                lifted_pills.push(el);
                                            } else {
                                                normal_pills.push(el);
                                            }
                                        }
                                        normal_pills.extend(lifted_pills);
                                        normal_pills
                                    })
                                    .when_some(allday_preview, |el, preview| {
                                        el.child(self.render_all_day_preview(
                                            preview, anim_days, extra_left, col_w, pan_px, pal,
                                        ))
                                    }),
                            ),
                    ),
            )
            // 3. 可滚动 24 小时时间块主体网格（内层优先捕获 Ctrl/Alt+滚轮阻断误滚动 + 右上角悬浮缩放胶囊）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(pal.bg_window)
                    .child(self.grid_viewport_bounds.overlay())
                    .child({
                        let inner_grid = div()
                            .relative()
                            .when(!interactive, |el| el.top(px(grid_scroll_y)))
                            .w_full()
                            .h(px(total_grid_h))
                            .flex()
                            .when(interactive, |el| {
                                el.on_scroll(cx.listener(Self::handle_calendar_scroll))
                                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
                            })
                            // 左侧时间刻度轴 + 当前鲜红胶囊（液态胶囊靠近整点时平滑避让渐隐）
                            .child(self.render_time_gutter(
                                day_end_h,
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
                                    .child(paint_grid_hour_lines(
                                        day_end_h,
                                        hour_h,
                                        pal.grid_line,
                                        pal.border,
                                        dark,
                                        hour_line_alpha,
                                    ))
                                    .children({
                                        let mut cols: Vec<AnyElement> =
                                            Vec::with_capacity(days.len());
                                        for (col_idx, ((&day, (placed, anims)), st_day)) in days
                                            .iter()
                                            .zip(per_day_blocks.iter())
                                            .zip(per_day_st.into_iter())
                                            .enumerate()
                                        {
                                            let is_today = day == self.today;
                                            let slot_f = col_idx as f32 - extra_left as f32;
                                            let col_alpha = if span_animating && slot_f >= 0.0 {
                                                smoothstep(
                                                    0.0,
                                                    0.72,
                                                    (anim_days - slot_f).clamp(0.0, 1.0),
                                                )
                                            } else {
                                                1.0
                                            };
                                            let col_show_right_track =
                                                show_right_track && day <= self.today;
                                            cols.push(self.render_day_column(
                                                day,
                                                col_idx,
                                                slot_f,
                                                col_w,
                                                pan_px,
                                                anim_days,
                                                col_alpha,
                                                is_today,
                                                hour_h,
                                                now_top,
                                                placed.as_ref(),
                                                anims.as_slice(),
                                                resize_pill_anim,
                                                planned_frac,
                                                right_frac,
                                                right_track_w,
                                                right_track_alpha,
                                                col_show_right_track,
                                                ribbon_mode,
                                                st_day,
                                                spot_ref,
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
                            .when_some(liquid_overlay, |el, ov| el.child(ov));
                        if interactive {
                            div()
                                .id("calendar-grid-scroll")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.grid_scroll)
                                .child(inner_grid)
                                .into_any_element()
                        } else {
                            div()
                                .size_full()
                                .overflow_hidden()
                                .child(inner_grid)
                                .into_any_element()
                        }
                    })
                    .when(interactive, |el| el.vertical_scrollbar(&self.grid_scroll)),
            )
    }

    pub(crate) fn render_time_gutter(
        &self,
        day_end_h: usize,
        hour_h: f32,
        now_top: f32,
        pill_fade: Option<(f32, f32)>,
        show_now: bool,
        pal: Day0Palette,
    ) -> impl IntoElement {
        let morph_line_alpha = self.spatial_morph.hour_line_morph_alpha();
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
            .children((0..day_end_h).map(|h| {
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
                let alpha = pill_alpha * now_prox * morph_line_alpha;
                let is_midnight = h == 24;
                let is_next_day = h > 24;
                let label = if h == 0 {
                    String::new()
                } else if is_midnight {
                    "0:00".to_string()
                } else if is_next_day {
                    format!("+{}:00", h - 24)
                } else {
                    format!("{h}:00")
                };
                div()
                    .absolute()
                    .top(px(y - 7.0))
                    .right(px(8.0))
                    .opacity(alpha)
                    .text_xs()
                    .when(is_midnight, |el| {
                        el.font_semibold().text_color(pal.today_badge_bg.alpha(0.82))
                    })
                    .when(!is_midnight, |el| el.text_color(pal.text_muted))
                    .when(h > 0, |el| el.child(label))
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
                hover_todo_drawer: true,
                ..
            } => return None,
            DragKind::MoveAllDay {
                event,
                target_start_date,
                target_end_date,
                ..
            } => (event, *target_start_date, *target_end_date),
            DragKind::ResizeAllDayRight {
                event,
                display_date,
                target_end_date,
            } => {
                let sd = if event.recurrence.is_recurring() {
                    *display_date
                } else {
                    event.start_date
                };
                (event, sd, *target_end_date)
            }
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
            solid_accent: ev.solid_accent,
            striped: ev.striped,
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
        extra_left: usize,
        col_w: f32,
        pan_px: f32,
        pal: Day0Palette,
    ) -> AnyElement {
        let span_style = self.prefs.card_style.resolve_for(span.solid_accent);
        let solid = span_style == CardStyle::Solid;
        let cc = pal.card_styled(span.color, self.prefs.dark_mode, span_style);
        let slot_f = span.col_start as f32 - extra_left as f32;
        let is_panning = pan_px.abs() > 0.05;
        div()
            .absolute()
            .top(px(4.0))
            .when(is_panning, |el| {
                el.left(px(slot_f * col_w + pan_px))
                    .w(px(span.col_span as f32 * col_w))
            })
            .when(!is_panning, |el| {
                el.left(relative(slot_f / anim_days))
                    .w(relative(span.col_span as f32 / anim_days))
            })
            .h(px(24.0))
            .px(px(3.0))
            .child(
                div()
                    .w_full()
                    .h_full()
                    .px_2()
                    .rounded(px(self.prefs.card_radius(999.0)))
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

    #[allow(clippy::too_many_arguments)]
    fn render_all_day_pill(
        &self,
        span: &AllDaySpan,
        span_start_day: NaiveDate,
        anim_days: f32,
        extra_left: usize,
        col_w: f32,
        pan_px: f32,
        idx: usize,
        is_ghost: bool,
        is_past_span: bool,
        spotlight: Option<(&str, NaiveDate, f32, f32)>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ev_meta = self.find_event_by_id(&span.event_id);
        let is_recurring_span = ev_meta.is_some_and(|e| e.recurrence.is_recurring());
        let is_exception_span =
            !is_recurring_span && ev_meta.is_some_and(CalendarEvent::is_recurring_exception);
        let span_style = self.prefs.card_style.resolve_for(span.solid_accent);
        let solid = span_style == CardStyle::Solid;
        let dark = self.prefs.dark_mode;
        let past_mode = self.prefs.grid_past_events;
        let eff_span_color = if is_past_span && !is_ghost && past_mode == MonthPastEvents::Gray {
            CalendarColor::Slate
        } else {
            span.color
        };
        let cc = pal.card_styled(eff_span_color, dark, span_style);
        let classic_cc = pal.card(eff_span_color, dark);
        let past_opacity = if is_past_span && !is_ghost {
            match past_mode {
                MonthPastEvents::Normal => 1.0,
                MonthPastEvents::Dim => 0.50,
                MonthPastEvents::Gray => 0.78,
            }
        } else {
            1.0
        };
        let is_striped = span.striped;
        let pill_bg = if is_ghost {
            cc.bg.alpha(0.32)
        } else if is_striped {
            cc.bg.alpha(if solid {
                if dark { 0.26 } else { 0.22 }
            } else if dark {
                0.36
            } else {
                0.42
            })
        } else {
            cc.bg
        };
        let pill_fg = if is_striped && solid {
            classic_cc.title
        } else {
            cc.title
        };
        let spot_bar = if is_striped && solid {
            classic_cc.bar
        } else {
            cc.bar
        };
        let is_spot_target = spotlight.is_some_and(|(spot_id, _, _, _)| span.event_id == spot_id);
        let spot_t = spotlight.map(|(_, _, t, _)| t).unwrap_or(0.0);
        let spot_lift = if is_spot_target {
            spotlight.map(|(_, _, _, l)| l).unwrap_or(0.0)
        } else {
            0.0
        };
        let spot_dim = spotlight.is_some() && !is_spot_target;
        let auto_icon = if solid {
            resolve_event_icon(span.icon.as_deref(), &span.title)
        } else {
            span.icon.as_deref().and_then(event_icon_by_key)
        };
        let slot_f = span.col_start as f32 - extra_left as f32;
        let is_panning = pan_px.abs() > 0.05;
        let top = 5.0 + span.lane as f32 * 26.0;
        let interactive = !self.is_grid_morph_exiting();
        let event_id_move = span.event_id.clone();
        let event_id_rclick = span.event_id.clone();
        let event_id_resize = span.event_id.clone();

        div()
            .absolute()
            .top(px(top + spot_lift))
            .when(is_panning, |el| {
                el.left(px(slot_f * col_w + pan_px))
                    .w(px(span.col_span as f32 * col_w))
            })
            .when(!is_panning, |el| {
                el.left(relative(slot_f / anim_days))
                    .w(relative(span.col_span as f32 / anim_days))
            })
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
                    .rounded(px(self.prefs.card_radius(999.0)))
                    .bg(pill_bg)
                    .when(past_opacity < 0.999 && !is_spot_target, |el| {
                        el.opacity(past_opacity)
                    })
                    .when(is_striped && !is_ghost, |el| {
                        el.child(paint_diagonal_card_stripes(if solid {
                            cc.bg.alpha(0.28)
                        } else {
                            cc.bar.alpha(if dark { 0.22 } else { 0.14 })
                        }))
                    })
                    .when(is_striped && solid && !is_spot_target && !is_ghost, |el| {
                        el.border_1().border_color(cc.bg.alpha(0.58))
                    })
                    .when(is_spot_target, |el| {
                        el.border_1()
                            .border_color(spot_bar.alpha(0.85 * spot_t))
                            .shadow(spotlight_focus_shadows(spot_bar, spot_t, dark))
                    })
                    .when(!is_spot_target && is_ghost, |el| {
                        el.border_1().border_color(if solid {
                            pill_fg.alpha(0.45)
                        } else {
                            cc.bar.alpha(0.55)
                        })
                    })
                    .when(spot_dim, |el| el.opacity(1.0 - 0.68 * spot_t))
                    .when(interactive && !is_ghost, |el| {
                        el.hover(|s| {
                            s.bg(if is_striped {
                                cc.bg_hover.alpha(if solid {
                                    if dark { 0.36 } else { 0.32 }
                                } else if dark {
                                    0.50
                                } else {
                                    0.54
                                })
                            } else {
                                cc.bg_hover
                            })
                        })
                    })
                    .when(interactive, |el| el.cursor(CursorStyle::OpenHand))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .overflow_hidden()
                    .when(interactive, |el| {
                        el.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.start_allday_move_drag(
                                    &event_id_move,
                                    span_start_day,
                                    ev,
                                    cx,
                                );
                            }),
                        )
                    })
                    .when(interactive && !is_ghost, |el| {
                        el.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                if !this.drag.as_ref().is_some_and(|d| d.active) {
                                    cx.stop_propagation();
                                    this.handle_event_right_click(
                                        &event_id_rclick,
                                        Some(span_start_day),
                                        ev.position,
                                        window,
                                        cx,
                                    );
                                }
                            }),
                        )
                    })
                    .when_some(auto_icon, |el, ic| {
                        el.child(
                            Icon::new(ic)
                                .size(px(11.5))
                                .text_color(if is_ghost {
                                    pill_fg.alpha(0.5)
                                } else {
                                    pill_fg
                                }),
                        )
                    })
                    .when(auto_icon.is_none() || span.total_days > 1, |el| {
                        el.child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(999.0))
                                .when(solid, |d| d.bg(pill_fg.alpha(0.15)))
                                .when(!solid, |d| d.border_1().border_color(cc.bar))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(pill_fg)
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
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_semibold()
                            .text_color(if is_ghost {
                                pill_fg.alpha(0.5)
                            } else {
                                pill_fg
                            })
                            .truncate()
                            .child(span.title.clone()),
                    )
                    .when(!is_ghost && (is_recurring_span || is_exception_span), |el| {
                        el.child(
                            Icon::new(IconName::Repeat2)
                                .size(px(9.5))
                                .text_color(pill_fg.alpha(if is_exception_span {
                                    0.45
                                } else {
                                    0.72
                                })),
                        )
                    })
                    // 右边缘跨天数拉伸热区（8px，圆角贴合全天胶囊右端，悬停不露直角）
                    .when(interactive, |el| {
                        el.child(
                            div()
                                .id(("allday-resize-r", idx))
                                .absolute()
                                .top_0()
                                .right_0()
                                .bottom_0()
                                .w(px(9.0))
                                .rounded_r(px(self.prefs.card_radius(999.0)))
                                .cursor(CursorStyle::ResizeLeftRight)
                                .hover(|s| {
                                    s.bg(if solid {
                                        pill_fg.alpha(0.16)
                                    } else {
                                        cc.bar.alpha(0.28)
                                    })
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.start_allday_resize_drag(
                                            &event_id_resize,
                                            span_start_day,
                                            ev,
                                            cx,
                                        );
                                    }),
                                ),
                        )
                    })
                    .when(spot_dim, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(pal.bg_window.alpha(0.32 * spot_t)),
                        )
                    }),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_day_column(
        &self,
        day: NaiveDate,
        col_idx: usize,
        slot_f: f32,
        col_w: f32,
        pan_px: f32,
        anim_days: f32,
        col_alpha: f32,
        is_today: bool,
        hour_h: f32,
        now_top: f32,
        placed: &[PlacedGridBlock],
        anims: &[AnimatedPlacedBlock],
        resize_pill_anim: ResizeDurPillAnim,
        planned_frac: f32,
        right_frac: f32,
        right_track_w: f32,
        right_track_alpha: f32,
        show_right_track: bool,
        ribbon_mode: bool,
        st_day: Option<Arc<ScreenTimeDayData>>,
        spotlight: Option<(&str, NaiveDate, f32, f32)>,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interactive = !self.is_grid_morph_exiting();
        let is_panning = pan_px.abs() > 0.05;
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
            .when(is_panning, |el| {
                el.left(px(slot_f * col_w + pan_px)).w(px(col_w))
            })
            .when(!is_panning, |el| {
                el.left(relative(slot_f / anim_days))
                    .w(relative(1.0 / anim_days))
            })
            .opacity(col_alpha)
            .when(col_idx > 0, |el| {
                el.border_l_1().border_color(pal.grid_line)
            })
            // 苹果日历手感：空白处双击直接建 1 小时，按住拖拉自定义时长，单击仅选日期不弹误触窗
            .when(interactive, |el| {
                el.on_mouse_down(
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
                        let day_end_mins = this.prefs.day_end_mins();
                        let exact =
                            y_to_exact_minutes_max(local_y, this.rendered_hour_h, day_end_mins);
                        let snapped = snap_minutes_max(exact, step, day_end_mins);

                        if ev.click_count >= 2 {
                            let start = snapped.min(23 * 60 + 45);
                            let end = (start + 60).min(day_end_mins);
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
                                        current_min: (snapped + 30).min(day_end_mins),
                                    },
                                ),
                                cx,
                            );
                        }
                    }),
                )
            })
            // 对照模式右轨：屏幕时间真实轨迹（零深拷贝 Arc 切片，仅在今日及历史日挂载，未来日保持全宽规划）
            .when(show_right_track, |el| {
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
                let spot_t = spotlight.map(|(_, _, t, _)| t).unwrap_or(0.0);
                let st_track_opacity = if spot_t > 0.001 {
                    right_track_alpha * (1.0 - 0.68 * spot_t)
                } else {
                    right_track_alpha
                };
                el.child(
                    div()
                        .id(("st-compare-track", col_idx))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(planned_frac))
                        .w(relative(right_frac))
                        .opacity(st_track_opacity)
                        .border_l_1()
                        .border_color(pal.grid_line.alpha(0.90))
                        .bg(pal.bg_sidebar.alpha(if self.prefs.dark_mode { 0.24 } else { 0.34 }))
                        .overflow_hidden()
                        .when(interactive, |el| {
                            el.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.selected_date = day;
                                    this.close_screen_time_inspector(cx);
                                    cx.notify();
                                }),
                            )
                        })
                        .children(st_cards)
                        .when(spot_t > 0.001, |t| {
                            t.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .bg(pal.bg_window.alpha(0.32 * spot_t)),
                            )
                        }),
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
            // 真实日程卡片 / 折叠汇总块（非拖拽卡先绘，正在抬起拖拽或聚光灯聚焦的卡置顶绘制以保留完整阴影纵深）
            .children({
                let mut normal_els: Vec<AnyElement> = Vec::with_capacity(placed.len());
                let mut lifted_els: Vec<AnyElement> = Vec::with_capacity(1);
                for (b_idx, (block, &anim)) in placed.iter().zip(anims.iter()).enumerate() {
                    let is_spot_lifted = spotlight.is_some_and(|(sid, sday, _, _)| {
                        sday == day
                            && matches!(&block.kind, GridBlockKind::Event { event } if event.id == sid)
                    });
                    let is_lifted = anim.is_active_drag || is_spot_lifted;
                    let el = self.render_grid_block(
                        day,
                        block,
                        anim,
                        hour_h,
                        col_idx * 100 + b_idx,
                        resize_pill_anim,
                        spotlight,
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

    /// 渲染附属于单个定时卡片顶部的「开始前准备 / 行程时间」帽：
    /// - 柔和模式：淡色半透底 + 左侧彩色虚线条 + 图标与时长（对齐苹果日历/Fantastical）；
    /// - 色块模式：同色系低饱和斜纹磨砂帽 + 顶/侧细描边，无缝融合下方饱和实色卡片；
    /// - 顶边 7px 热区支持直接上下拖拽调整准备时长（拖至 0m 移除，Alt 5m 精细磁吸）。
    #[allow(clippy::too_many_arguments)]
    fn render_prep_cap(
        &self,
        event: &CalendarEvent,
        display_date: NaiveDate,
        prep_mins: u16,
        prep_h: f32,
        solid: bool,
        is_virtual: bool,
        unified_border: bool,
        uid: usize,
        cc: crate::palette::CardColors,
        classic_cc: crate::palette::CardColors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interactive = !self.is_grid_morph_exiting();
        let dark = self.prefs.dark_mode;
        let card_r = self.prefs.card_radius(6.5);
        let sharp = self.prefs.sharp_card_corners;
        let kind = event.effective_prep_kind();
        let icon = prep_kind_icon(kind).unwrap_or(IconName::Clock);
        let dur_label = format_duration_short(prep_mins);
        let stacked = prep_h >= 34.0;
        let ev_id_prep: SharedString = event.id.clone().into();
        let ev_id_move = ev_id_prep.clone();
        let ev_id_rclick = ev_id_prep.clone();

        let cap_bg = if solid {
            cc.bg.alpha(if dark { 0.30 } else { 0.25 })
        } else {
            cc.bg.alpha(if dark { 0.64 } else { 0.68 })
        };
        let border_col = if solid {
            cc.bg.alpha(if dark { 0.56 } else { 0.52 })
        } else {
            cc.border.alpha(0.48)
        };
        let icon_col = if solid { classic_cc.bar } else { cc.bar };
        let text_col = if solid { classic_cc.meta } else { cc.meta };

        div()
            .id(("ev-prep-cap", uid))
            .relative()
            .w_full()
            .h(px(prep_h))
            .flex_shrink_0()
            .when(!unified_border, |el| {
                el.rounded_t(px(card_r))
                    .rounded_b(px(0.0))
                    .border_t_1()
                    .border_l_1()
                    .border_r_1()
                    .border_color(border_col)
            })
            .bg(cap_bg)
            .overflow_hidden()
            .when(interactive, |el| el.cursor(CursorStyle::OpenHand))
            .flex()
            .when(interactive && !is_virtual, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(ev_data) = this.find_event_by_id(&ev_id_move).cloned() {
                            this.start_event_move_drag(ev_data, display_date, ev, cx);
                        }
                    }),
                )
            })
            .when(interactive && !is_virtual, |el| {
                el.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        if !this.drag.as_ref().is_some_and(|d| d.active) {
                            cx.stop_propagation();
                            this.handle_event_right_click(
                                &ev_id_rclick,
                                Some(display_date),
                                ev.position,
                                window,
                                cx,
                            );
                        }
                    }),
                )
            })
            // 色块模式：同色 45° 微斜纹磨砂底纹
            .when(solid, |el| {
                el.child(paint_solid_prep_hatch(
                    cc.bg.alpha(if dark { 0.22 } else { 0.24 }),
                ))
            })
            // 柔和模式：左侧 3px 彩色竖虚线条（对齐主卡片左侧实心色条）
            .when(!solid, |el| {
                el.child(
                    div()
                        .h_full()
                        .pl(px(3.0))
                        .flex_shrink_0()
                        .child(paint_prep_dashed_bar(cc.bar, sharp)),
                )
            })
            // 柔和模式底部分隔细线，清晰界定准备期与正式开始时刻
            .when(!solid, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(9.0))
                        .right(px(4.0))
                        .bottom_0()
                        .h(px(1.0))
                        .bg(cc.bar.alpha(0.32)),
                )
            })
            // 内容：高帽竖排「图标 + 时长」，矮帽紧凑单行「图标 时长」
            .child(if stacked {
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(if solid { 7.5 } else { 6.0 }))
                    .py(px(4.0))
                    .justify_start()
                    .gap(px(2.0))
                    .child(Icon::new(icon).size(px(12.0)).text_color(icon_col))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_medium()
                            .text_color(text_col)
                            .truncate()
                            .child(dur_label),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(if solid { 7.0 } else { 5.5 }))
                    .items_center()
                    .gap(px(4.0))
                    .child(Icon::new(icon).size(px(10.5)).text_color(icon_col))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_medium()
                            .text_color(text_col)
                            .truncate()
                            .child(dur_label),
                    )
                    .into_any_element()
            })
            // 顶部 7px 拖拽调整准备时长热区
            .when(interactive && !is_virtual, |el| {
                el.child(
                    div()
                        .id(("ev-prep-res", uid))
                        .group("ev-prep-res")
                        .absolute()
                        .top_0()
                        .left(px(4.0))
                        .right(px(4.0))
                        .h(px(7.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::ResizeUpDown)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(ev_data) = this.find_event_by_id(&ev_id_prep).cloned() {
                                    this.start_event_resize_prep(ev_data, display_date, ev, cx);
                                }
                            }),
                        )
                        .child(
                            div()
                                .w(px(20.0))
                                .h(px(2.5))
                                .rounded(px(999.0))
                                .bg(icon_col.alpha(0.45))
                                .opacity(0.0)
                                .group_hover("ev-prep-res", |s| s.opacity(1.0)),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_grid_block(
        &self,
        display_date: NaiveDate,
        block: &PlacedGridBlock,
        anim: AnimatedPlacedBlock,
        hour_h: f32,
        uid: usize,
        resize_pill_anim: ResizeDurPillAnim,
        spotlight: Option<(&str, NaiveDate, f32, f32)>,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interactive = !self.is_grid_morph_exiting();
        let top = anim.top;
        let height = anim.height;
        let left_pct = anim.left_pct;
        let width_pct = anim.width_pct;
        let compact = height < 36.0;
        let picking = self.nl_mode == NlMode::Picking;
        let is_active_drag = anim.is_active_drag;
        let show_resize_dur = anim.show_resize_dur;
        let spot_t = spotlight.map(|(_, _, t, _)| t).unwrap_or(0.0);

        match &block.kind {
            GridBlockKind::Event { event } => {
                let is_spot_target = spotlight.is_some_and(|(spot_id, spot_day, _, _)| {
                    event.id == spot_id && display_date == spot_day
                });
                let spot_dim = spotlight.is_some() && !is_spot_target;
                let spot_lift = if is_spot_target {
                    spotlight.map(|(_, _, _, l)| l).unwrap_or(0.0)
                } else {
                    0.0
                };
                let dark = self.prefs.dark_mode;

                // 候选落位态将已有日程自动褪色为中性柔和灰，让绿/黄/红候选时段视觉一目了然（复刻 `f_44`）
                if picking {
                    let muted_bg = if dark {
                        gpui::rgb(0x23252d)
                    } else {
                        gpui::rgb(0xf1f2f5)
                    };
                    return div()
                        .absolute()
                        .top(px(top + spot_lift))
                        .left(relative(left_pct))
                        .w(relative(width_pct))
                        .h(px(height))
                        .px(px(2.5))
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(self.prefs.card_radius(6.0)))
                                .bg(muted_bg)
                                .when(spot_dim, |el| el.opacity(1.0 - 0.68 * spot_t))
                                .px(px(7.0))
                                .py(px(if compact { 2.0 } else { 5.0 }))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(pal.text_muted)
                                        .truncate()
                                        .child(event.title.clone()),
                                )
                                .when(spot_dim, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .bg(pal.bg_window.alpha(0.32 * spot_t)),
                                    )
                                }),
                        )
                        .into_any_element();
                }

                let card_style_resolved = self.prefs.card_style.resolve_for(event.solid_accent);
                let solid = card_style_resolved == CardStyle::Solid;
                let is_striped = event.striped;
                let is_virtual = event.id == VIRTUAL_DRAG_ID;
                let is_draft_preview = is_virtual && self.draft.is_some();
                let is_editing = is_draft_preview
                    || (!is_virtual
                        && self
                            .draft
                            .as_ref()
                            .and_then(|d| d.id.as_deref())
                            == Some(event.id.as_str()));
                let is_past_event = !is_virtual
                    && !is_active_drag
                    && !is_editing
                    && (display_date < self.today
                        || (display_date == self.today && block.end_min <= self.now_mins));
                let past_mode = self.prefs.grid_past_events;
                let eff_ev_color = if is_past_event && past_mode == MonthPastEvents::Gray {
                    CalendarColor::Slate
                } else {
                    event.color
                };
                let past_opacity_mult = if is_past_event {
                    match past_mode {
                        MonthPastEvents::Normal => 1.0,
                        MonthPastEvents::Dim => 0.50,
                        MonthPastEvents::Gray => 0.78,
                    }
                } else {
                    1.0
                };
                let cc = pal.card_styled(eff_ev_color, dark, card_style_resolved);
                let classic_cc = pal.card(eff_ev_color, dark);
                let ev_id_move: SharedString = event.id.clone().into();
                let ev_id_top = ev_id_move.clone();
                let ev_id_bot = ev_id_move.clone();
                let ev_id_chk = ev_id_move.clone();
                let ev_id_rclick = ev_id_move.clone();
                let is_lifted_to_todo = self.drag.as_ref().is_some_and(|s| {
                    s.active
                        && matches!(
                            &s.kind,
                            DragKind::MoveEvent {
                                event: de,
                                display_date: dd,
                                hover_todo_drawer: true,
                                ..
                            } if de.id == event.id && *dd == display_date
                        )
                });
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
                let is_exception = !recurring && event.is_recurring_exception();
                let show_repeat_icon = recurring || is_exception;
                let dur_mins = event.duration_mins();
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
                let show_animated_dur_pill = resize_pill_anim.vis > 0.02
                    && (show_resize_dur || is_resize_pill_owner)
                    && anim.dur_pill_fits;
                let pill_dur_text = if show_animated_dur_pill {
                    format_duration_short(pill_dur_mins)
                } else {
                    String::new()
                };
                let dur_pill_float_y = (1.0 - resize_pill_anim.vis) * 4.0;
                // 柔和卡片顶行默认仅显示开始时刻；开启「卡片时间：底部」时在底部展示完整起止时间
                let time_at_bottom = self.prefs.card_time_at_bottom;
                let time_label = format_minutes(block.start_min);
                let specular_top =
                    gpui::white().alpha(if self.prefs.dark_mode { 0.22 } else { 0.34 });
                let card_r = self.prefs.card_radius(6.5);
                let prep_mins = if block.start_min == event.start_min {
                    event.effective_prep_mins()
                } else {
                    0
                };
                let has_prep = prep_mins > 0;
                let prep_h = if has_prep {
                    ((prep_mins as f32 / 60.0) * hour_h)
                        .max(16.0)
                        .min(top.max(0.0))
                } else {
                    0.0
                };
                let show_prep = has_prep && prep_h >= 12.0;

                // ── 样式二：纯色块（去左侧色条、高饱和饱满底色 + 深墨高对比文字、仅显标题 + 自定义/智能线条图标） ──
                if solid {
                    let show_solid_bottom_time = time_at_bottom && height >= 36.0;
                    let auto_icon = if is_todo_block {
                        event.icon.as_deref().and_then(event_icon_by_key)
                    } else {
                        resolve_event_icon(event.icon.as_deref(), &event.title)
                    };
                    let fg = if is_striped {
                        classic_cc.title
                    } else {
                        cc.title
                    };
                    let meta_fg = if is_striped {
                        classic_cc.meta
                    } else {
                        cc.meta
                    };
                    let accent_bar = if is_striped {
                        classic_cc.bar
                    } else {
                        cc.bar
                    };
                    let solid_card_bg = if is_striped {
                        cc.bg.alpha(if dark { 0.26 } else { 0.22 })
                    } else {
                        cc.bg
                    };
                    let chk_w = if is_todo_block && !is_virtual { 18.0 } else { 0.0 };
                    let icon_w = if auto_icon.is_some() { 17.5 } else { 0.0 };
                    let rec_w = if show_repeat_icon { 15.5 } else { 0.0 };
                    let title_avail_w = (anim.card_w - 15.0 - chk_w - icon_w - rec_w).max(8.0);
                    let fit = fit_card_title_layout(
                        &event.title,
                        title_avail_w,
                        height,
                        true,
                        0.0,
                        show_solid_bottom_time,
                    );
                    let pad_x = if fit.tight_pad { 5.5 } else { 7.5 };
                    let pad_y = if compact {
                        if fit.tight_pad {
                            if height >= 24.5 { 1.5 } else { 1.0 }
                        } else {
                            2.5
                        }
                    } else if fit.tight_pad {
                        3.5
                    } else {
                        5.0
                    };
                    let (solid_bot_time, solid_bot_fs) = format_bottom_time_adaptive(
                        block.start_min,
                        block.end_min,
                        (anim.card_w - pad_x * 2.0).max(0.0),
                    );
                    let row_gap = if fit.tight_pad { 3.5 } else { 5.0 };
                    let icon_sz = if fit.tight_pad { 10.5 } else { 12.5 };
                    let rec_sz = if fit.tight_pad { 9.5 } else { 10.5 };
                    let base_opacity =
                        (if is_lifted_to_todo { 0.36 } else { 1.0 }) * past_opacity_mult;
                    let final_opacity = if spot_dim {
                        base_opacity * (1.0 - 0.68 * spot_t)
                    } else {
                        base_opacity
                    };
                    let unified_solid_border = is_spot_target
                        || is_active_drag
                        || (is_striped && !is_editing)
                        || (is_editing && !is_liquid_bound);
                    let prep_cap = show_prep.then(|| {
                        self.render_prep_cap(
                            event,
                            display_date,
                            prep_mins,
                            prep_h,
                            true,
                            is_virtual,
                            unified_solid_border,
                            uid,
                            cc,
                            classic_cc,
                            cx,
                        )
                    });
                    let outer_top = if show_prep { top - prep_h } else { top };
                    let outer_h = if show_prep { height + prep_h } else { height };
                    let solid_main_el = div()
                        .id(("ev-block", uid))
                        .relative()
                        .w_full()
                        .when(show_prep, |el| el.flex_1().min_h_0().rounded_t(px(0.0)).rounded_b(px(card_r)))
                        .when(!show_prep, |el| el.h(px(height)).flex_shrink_0().rounded(px(card_r)))
                        // 全生命周期保持纯色 cc.bg 与液态胶囊零色差融合；斜纹态切换为通透底+45°斜纹
                        .bg(solid_card_bg)
                        .when(is_striped, |el| {
                            el.child(paint_diagonal_card_stripes(cc.bg.alpha(0.28)))
                        })
                        .when(!show_prep && final_opacity < 0.999, |el| el.opacity(final_opacity))
                        .when(!show_prep && is_spot_target, |el| {
                            el.border_1()
                                .border_color(accent_bar.alpha(0.85 * spot_t))
                                .shadow(spotlight_focus_shadows(accent_bar, spot_t, dark))
                        })
                        .when(!show_prep && !is_spot_target && is_striped && !is_editing, |el| {
                            el.border_1().border_color(cc.bg.alpha(0.58))
                        })
                        .when(!show_prep && !is_spot_target && is_editing && !is_liquid_bound, |el| {
                            el.border_1().border_color(cc.border.alpha(0.68))
                        })
                        .when(!show_prep && !is_spot_target && is_active_drag, |el| el.shadow_lg())
                        .when(!show_prep && !is_spot_target && is_editing && !is_active_drag, |el| {
                            el.shadow_md()
                        })
                        .when(interactive && !is_liquid_bound, |el| {
                            el.hover(|s| {
                                if is_striped {
                                    s.bg(cc.bg_hover.alpha(if dark { 0.36 } else { 0.32 }))
                                        .shadow_sm()
                                } else {
                                    s.shadow_sm()
                                }
                            })
                        })
                        .when(interactive, |el| {
                            el.cursor(if is_active_drag {
                                CursorStyle::ClosedHand
                            } else {
                                CursorStyle::OpenHand
                            })
                        })
                        .overflow_hidden()
                        .px(px(pad_x))
                        .py(px(pad_y))
                        .flex()
                        .flex_col()
                        .when(compact, |el| el.justify_center())
                        .when(!compact && show_solid_bottom_time, |el| el.justify_between())
                        .when(!compact && !show_solid_bottom_time, |el| el.justify_start())
                        .when(interactive && !is_virtual, |el| {
                            el.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(ev_data) =
                                        this.find_event_by_id(&ev_id_move).cloned()
                                    {
                                        this.start_event_move_drag(ev_data, display_date, ev, cx);
                                    }
                                }),
                            )
                        })
                        .when(interactive && !is_virtual, |el| {
                            let id_rc = ev_id_rclick.clone();
                            el.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                    if !this.drag.as_ref().is_some_and(|d| d.active) {
                                        cx.stop_propagation();
                                        this.handle_event_right_click(
                                            &id_rc,
                                            Some(display_date),
                                            ev.position,
                                            window,
                                            cx,
                                        );
                                    }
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
                                .when(show_solid_bottom_time, |r| {
                                    r.min_h_0().overflow_hidden()
                                })
                                .when(compact, |r| r.items_center())
                                .when(!compact, |r| r.items_start())
                                .gap(px(row_gap))
                                .when(is_todo_block && !is_virtual, |t| {
                                    t.child(
                                        div()
                                            .id(("ev-chk", uid))
                                            .when(!compact, |d| d.mt(px(1.5)))
                                            .w(px(13.0))
                                            .h(px(13.0))
                                            .rounded(px(999.0))
                                            .border_1()
                                            .border_color(fg.alpha(0.75))
                                            .bg(if is_done {
                                                fg
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(interactive, |el| {
                                                el.cursor_pointer()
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
                                            })
                                            .when(is_done, |c| {
                                                c.child(
                                                    Icon::new(IconName::Check)
                                                        .size(px(9.0))
                                                        .text_color(if is_striped {
                                                            pal.bg_window
                                                        } else {
                                                            cc.bg
                                                        }),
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
                                                    .size(px(icon_sz))
                                                    .text_color(fg),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(fit.font_size))
                                        .font_semibold()
                                        .line_height(px(fit.line_height))
                                        .text_color(fg)
                                        .when(!fit.allow_wrap, |t| t.truncate())
                                        .when(is_done, |t| t.line_through())
                                        .child(event.title.clone()),
                                )
                                .when(show_repeat_icon, |r| {
                                    r.child(
                                        div()
                                            .flex_shrink_0()
                                            .when(!compact, |d| d.mt(px(2.0)))
                                            .child(
                                                Icon::new(IconName::Repeat2)
                                                    .size(px(rec_sz))
                                                    .text_color(meta_fg.alpha(if is_exception {
                                                        0.45
                                                    } else {
                                                        0.82
                                                    })),
                                            ),
                                    )
                                }),
                        )
                        .when(show_solid_bottom_time, |el| {
                            el.child(
                                div()
                                    .w_full()
                                    .flex_shrink_0()
                                    .pt(px(2.0))
                                    .when(show_animated_dur_pill, |d| {
                                        d.pr(px(resize_pill_anim.width + 8.0))
                                    })
                                    .text_size(px(solid_bot_fs))
                                    .font_medium()
                                    .text_color(meta_fg.alpha(0.92))
                                    .truncate()
                                    .child(solid_bot_time),
                            )
                        })
                        // 方案 A：拉伸时长时右下角浮现极简时长小胶囊（Apple 逐位数字滚动 + 弹簧自适应胶囊宽 + 柔顺进退场）
                        .when(show_animated_dur_pill, |el| {
                            let num_el = self.numeric_rolls.render(
                                "grid-resize-dur",
                                &pill_dur_text,
                                pill_dur_mins as i32,
                                10.0,
                                14.0,
                                FontWeight::SEMIBOLD,
                                fg,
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
                                    .bg(fg.alpha(0.14))
                                    .opacity(resize_pill_anim.vis)
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(num_el),
                            )
                        })
                        // 静置隐藏的顶/底拉伸热区（去整条暗色横带，悬停仅居中柔和浮现极细圆角小抓手）
                        .when(interactive && !is_active_drag && !is_virtual, |el| {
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
                                                if let Some(ev_data) =
                                                    this.find_event_by_id(&ev_id_top).cloned()
                                                {
                                                    this.start_event_resize_top(
                                                        ev_data,
                                                        display_date,
                                                        ev,
                                                        cx,
                                                    );
                                                }
                                            },
                                        ),
                                    )
                                    .child(
                                        div()
                                            .w(px(22.0))
                                            .h(px(2.5))
                                            .rounded(px(999.0))
                                            .bg(fg.alpha(0.32))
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
                                                if let Some(ev_data) =
                                                    this.find_event_by_id(&ev_id_bot).cloned()
                                                {
                                                    this.start_event_resize_bottom(
                                                        ev_data,
                                                        display_date,
                                                        ev,
                                                        cx,
                                                    );
                                                }
                                            },
                                        ),
                                    )
                                    .child(
                                        div()
                                            .w(px(22.0))
                                            .h(px(2.5))
                                            .rounded(px(999.0))
                                            .bg(fg.alpha(0.32))
                                            .opacity(0.0)
                                            .group_hover("ev-res-bot", |s| s.opacity(1.0)),
                                    ),
                            )
                        })
                        .when(!show_prep && spot_dim, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .bg(pal.bg_window.alpha(0.32 * spot_t)),
                            )
                        });
                    return div()
                        .absolute()
                        .top(px(outer_top + spot_lift))
                        .left(relative(left_pct))
                        .w(relative(width_pct))
                        .h(px(outer_h))
                        .px(px(2.0))
                        .child(if let Some(cap) = prep_cap {
                            div()
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(card_r))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .when(final_opacity < 0.999, |el| el.opacity(final_opacity))
                                .when(is_spot_target, |el| {
                                    el.border_1()
                                        .border_color(accent_bar.alpha(0.85 * spot_t))
                                        .shadow(spotlight_focus_shadows(accent_bar, spot_t, dark))
                                })
                                .when(!is_spot_target && is_striped && !is_editing, |el| {
                                    el.border_1().border_color(cc.bg.alpha(0.58))
                                })
                                .when(!is_spot_target && is_editing && !is_liquid_bound, |el| {
                                    el.border_1().border_color(cc.border.alpha(0.68))
                                })
                                .when(!is_spot_target && is_active_drag, |el| {
                                    el.border_1()
                                        .border_color(cc.bg.alpha(0.56))
                                        .shadow_lg()
                                })
                                .when(
                                    !is_spot_target && is_editing && !is_active_drag,
                                    |el| el.shadow_md(),
                                )
                                .child(cap)
                                .child(solid_main_el)
                                .when(spot_dim, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .bg(pal.bg_window.alpha(0.32 * spot_t)),
                                    )
                                })
                                .into_any_element()
                        } else {
                            solid_main_el.into_any_element()
                        })
                        .into_any_element();
                }

                let classic_custom_icon = event.icon.as_deref().and_then(event_icon_by_key);
                let chk_w = if !compact && is_todo_block && !is_virtual {
                    17.0
                } else {
                    0.0
                };
                let icon_w = if classic_custom_icon.is_some() {
                    16.0
                } else {
                    0.0
                };
                let rec_w = if compact && recurring { 16.0 } else { 0.0 };
                let title_avail_w = (anim.card_w - 24.0 - chk_w - icon_w - rec_w).max(8.0);
                let inline_time_w = if compact {
                    time_label.chars().count() as f32 * 6.3
                } else {
                    0.0
                };
                let fit = fit_card_title_layout(
                    &event.title,
                    title_avail_w,
                    height,
                    false,
                    inline_time_w,
                    time_at_bottom,
                );
                let classic_pad_x = if compact && fit.tight_pad { 4.5 } else { 6.0 };
                let classic_pad_y = if compact {
                    if fit.tight_pad {
                        if height >= 24.5 { 1.5 } else { 1.0 }
                    } else {
                        2.0
                    }
                } else if fit.tight_pad {
                    2.5
                } else {
                    4.0
                };

                let base_opacity =
                    (if is_lifted_to_todo { 0.36 } else { 1.0 }) * past_opacity_mult;
                let final_opacity = if spot_dim {
                    base_opacity * (1.0 - 0.68 * spot_t)
                } else {
                    base_opacity
                };
                let base_border = if is_editing && !is_liquid_bound {
                    cc.bar
                } else if is_liquid_bound {
                    cc.border.alpha(0.78)
                } else {
                    cc.border.alpha(0.55)
                };
                let border_col = if is_spot_target {
                    lerp_hsla(base_border, cc.bar.alpha(0.85), spot_t)
                } else {
                    base_border
                };

                let prep_cap = show_prep.then(|| {
                    self.render_prep_cap(
                        event,
                        display_date,
                        prep_mins,
                        prep_h,
                        false,
                        is_virtual,
                        true,
                        uid,
                        cc,
                        classic_cc,
                        cx,
                    )
                });
                let outer_top = if show_prep { top - prep_h } else { top };
                let outer_h = if show_prep { height + prep_h } else { height };
                let classic_card_bg = if is_striped {
                    cc.bg.alpha(if dark { 0.36 } else { 0.42 })
                } else {
                    cc.bg
                };

                let classic_main_el = div()
                    .id(("ev-block", uid))
                    .relative()
                    .w_full()
                    .when(show_prep, |el| el.flex_1().min_h_0().rounded_t(px(0.0)).rounded_b(px(card_r)))
                    .when(!show_prep, |el| el.h(px(height)).flex_shrink_0().rounded(px(card_r)))
                    .bg(classic_card_bg)
                    .when(is_striped, |el| {
                        el.child(paint_diagonal_card_stripes(
                            cc.bar.alpha(if dark { 0.22 } else { 0.14 }),
                        ))
                    })
                    .when(!show_prep && final_opacity < 0.999, |el| el.opacity(final_opacity))
                    // 液态绑定/拖拽期保持柔和同色系底边不跳色，静置悬停仅微浮起
                    .when(!show_prep, |el| {
                        el.border_1()
                            .border_color(border_col)
                            .when(is_spot_target, |s| {
                                s.shadow(spotlight_focus_shadows(cc.bar, spot_t, dark))
                            })
                            .when(!is_spot_target && is_active_drag, |s| s.shadow_lg())
                            .when(!is_spot_target && is_editing && !is_active_drag, |s| {
                                s.shadow_md()
                            })
                    })
                    .when(interactive && !is_liquid_bound, |el| {
                        el.hover(|s| {
                            s.bg(if is_striped {
                                cc.bg_hover.alpha(if dark { 0.50 } else { 0.54 })
                            } else {
                                cc.bg_hover
                            })
                        })
                    })
                    .when(interactive, |el| {
                        el.cursor(if is_active_drag {
                            CursorStyle::ClosedHand
                        } else {
                            CursorStyle::OpenHand
                        })
                    })
                    .overflow_hidden()
                    .flex()
                            .when(interactive && !is_virtual, |el| {
                                el.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(ev_data) =
                                            this.find_event_by_id(&ev_id_move).cloned()
                                        {
                                            this.start_event_move_drag(
                                                ev_data,
                                                display_date,
                                                ev,
                                                cx,
                                            );
                                        }
                                    }),
                                )
                            })
                            .when(interactive && !is_virtual, |el| {
                                el.on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                        if !this.drag.as_ref().is_some_and(|d| d.active) {
                                            cx.stop_propagation();
                                            this.handle_event_right_click(
                                                &ev_id_rclick,
                                                Some(display_date),
                                                ev.position,
                                                window,
                                                cx,
                                            );
                                        }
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
                                            .rounded(px(self.prefs.card_radius(999.0)))
                                            .bg(cc.bar),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(classic_pad_x))
                                    .py(px(classic_pad_y))
                                    .flex()
                                    .flex_col()
                                    .when(compact, |el| el.justify_center())
                                    .when(!compact && time_at_bottom, |el| el.justify_between())
                                    .when(!compact && !time_at_bottom, |el| el.justify_start())
                                    .when(compact, |el| {
                                        // 紧致卡片（15–30m）：空间充足保持「标题 + 时刻」单行，窄列自动隐去内联时刻并自适应缩字号/多行换行
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .items_center()
                                                .gap(px(if fit.tight_pad { 3.5 } else { 6.0 }))
                                                .when_some(classic_custom_icon, |r, ic| {
                                                    r.child(
                                                        div().flex_shrink_0().child(
                                                            Icon::new(ic)
                                                                .size(px(if fit.tight_pad {
                                                                    10.0
                                                                } else {
                                                                    11.5
                                                                }))
                                                                .text_color(cc.bar),
                                                        ),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .when(fit.hide_inline_time, |t| t.flex_1())
                                                        .min_w_0()
                                                        .text_size(px(fit.font_size))
                                                        .font_semibold()
                                                        .line_height(px(fit.line_height))
                                                        .text_color(cc.title)
                                                        .when(!fit.allow_wrap, |t| t.truncate())
                                                        .when(is_done, |t| t.line_through())
                                                        .child(event.title.clone()),
                                                )
                                                .when(!fit.hide_inline_time, |r| {
                                                    r.child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(10.5))
                                                            .text_color(cc.meta)
                                                            .truncate()
                                                            .child(time_label.clone()),
                                                    )
                                                })
                                                .when(show_repeat_icon, |r| {
                                                    r.child(
                                                        div().flex_shrink_0().child(
                                                            Icon::new(IconName::Repeat2)
                                                                .size(px(if fit.tight_pad {
                                                                    9.5
                                                                } else {
                                                                    11.0
                                                                }))
                                                                .text_color(if is_exception {
                                                                    cc.meta.alpha(0.45)
                                                                } else {
                                                                    cc.meta
                                                                }),
                                                        ),
                                                    )
                                                }),
                                        )
                                    })
                                    .when(!compact && !time_at_bottom, |el| {
                                        let show_rec_icon = show_repeat_icon && anim.card_w >= 72.0;
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_size(px(if anim.card_w < 72.0 {
                                                            9.5
                                                        } else {
                                                            10.5
                                                        }))
                                                        .font_medium()
                                                        .text_color(cc.meta)
                                                        .truncate()
                                                        .child(time_label.clone()),
                                                )
                                                .when(show_rec_icon, |r| {
                                                    r.child(
                                                        Icon::new(IconName::Repeat2)
                                                            .size(px(11.0))
                                                            .text_color(if is_exception {
                                                                cc.meta.alpha(0.45)
                                                            } else {
                                                                cc.meta
                                                            }),
                                                    )
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .mt(px(1.5))
                                                .items_start()
                                                .gap_1()
                                                .when(is_todo_block && !is_virtual, |t| {
                                                    let chk_id = ev_id_chk.clone();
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
                                                            .when(interactive, |el| {
                                                                el.cursor_pointer()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation()
                                                                        },
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.toggle_event_completed(
                                                                                &chk_id, cx,
                                                                            );
                                                                        },
                                                                    ))
                                                            })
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
                                                        .text_size(px(fit.font_size))
                                                        .font_semibold()
                                                        .line_height(px(fit.line_height))
                                                        .text_color(cc.title)
                                                        .when(is_done, |s| s.line_through())
                                                        .child(event.title.clone()),
                                                ),
                                        )
                                    })
                                    .when(!compact && time_at_bottom, |el| {
                                        let show_rec_icon = show_repeat_icon && anim.card_w >= 72.0;
                                        let (bot_time, bot_fs) = format_bottom_time_adaptive(
                                            block.start_min,
                                            block.end_min,
                                            (anim.card_w - classic_pad_x * 2.0 - 8.0).max(0.0),
                                        );
                                        el.child(
                                            h_flex()
                                                .w_full()
                                                .min_w_0()
                                                .min_h_0()
                                                .overflow_hidden()
                                                .items_start()
                                                .gap_1()
                                                .when(is_todo_block && !is_virtual, |t| {
                                                    t.child(
                                                        div()
                                                            .id(("ev-chk-b", uid))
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
                                                            .when(interactive, |el| {
                                                                el.cursor_pointer()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, _, cx| {
                                                                            cx.stop_propagation()
                                                                        },
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.toggle_event_completed(
                                                                                &ev_id_chk, cx,
                                                                            );
                                                                        },
                                                                    ))
                                                            })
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
                                                        .text_size(px(fit.font_size))
                                                        .font_semibold()
                                                        .line_height(px(fit.line_height))
                                                        .text_color(cc.title)
                                                        .when(is_done, |s| s.line_through())
                                                        .child(event.title.clone()),
                                                )
                                                .when(show_rec_icon, |r| {
                                                    r.child(
                                                        div().mt(px(2.0)).flex_shrink_0().child(
                                                            Icon::new(IconName::Repeat2)
                                                                .size(px(11.0))
                                                                .text_color(if is_exception {
                                                                    cc.meta.alpha(0.45)
                                                                } else {
                                                                    cc.meta
                                                                }),
                                                        ),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex_shrink_0()
                                                .pt(px(2.0))
                                                .when(show_animated_dur_pill, |d| {
                                                    d.pr(px(resize_pill_anim.width + 8.0))
                                                })
                                                .text_size(px(bot_fs))
                                                .font_medium()
                                                .text_color(cc.meta)
                                                .truncate()
                                                .child(bot_time),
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
                            .when(interactive && !is_active_drag && !is_virtual, |el| {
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
                                                if let Some(ev_data) =
                                                    this.find_event_by_id(&ev_id_top).cloned()
                                                {
                                                    this.start_event_resize_top(
                                                        ev_data,
                                                        display_date,
                                                        ev,
                                                        cx,
                                                    );
                                                }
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
                                                if let Some(ev_data) =
                                                    this.find_event_by_id(&ev_id_bot).cloned()
                                                {
                                                    this.start_event_resize_bottom(
                                                        ev_data,
                                                        display_date,
                                                        ev,
                                                        cx,
                                                    );
                                                }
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
                            })
                            .when(!show_prep && spot_dim, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(pal.bg_window.alpha(0.32 * spot_t)),
                                )
                            });
                div()
                    .absolute()
                    .top(px(outer_top + spot_lift))
                    .left(relative(left_pct))
                    .w(relative(width_pct))
                    .h(px(outer_h))
                    .px(px(2.5))
                    .child(if let Some(cap) = prep_cap {
                        div()
                            .relative()
                            .w_full()
                            .h_full()
                            .rounded(px(card_r))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .border_1()
                            .border_color(border_col)
                            .when(final_opacity < 0.999, |el| el.opacity(final_opacity))
                            .when(is_spot_target, |el| {
                                el.shadow(spotlight_focus_shadows(cc.bar, spot_t, dark))
                            })
                            .when(!is_spot_target && is_active_drag, |el| el.shadow_lg())
                            .when(!is_spot_target && is_editing && !is_active_drag, |el| {
                                el.shadow_md()
                            })
                            .child(cap)
                            .child(classic_main_el)
                            .when(spot_dim, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(pal.bg_window.alpha(0.32 * spot_t)),
                                )
                            })
                            .into_any_element()
                    } else {
                        classic_main_el.into_any_element()
                    })
                    .into_any_element()
            }
            GridBlockKind::Cluster { count } => {
                let count = *count;
                let cc = pal.card(CalendarColor::Slate, self.prefs.dark_mode);
                let dur = block.end_min.saturating_sub(block.start_min);
                let spot_dim = spot_t > 0.001;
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
                            .relative()
                            .w_full()
                            .h_full()
                            .rounded(px(self.prefs.card_radius(6.0)))
                            .bg(cc.bg)
                            .when(spot_dim, |el| el.opacity(1.0 - 0.68 * spot_t))
                            .border_1()
                            .border_color(cc.border)
                            .overflow_hidden()
                            .p_2()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .when(interactive, |el| {
                                el.hover(|s| s.bg(cc.bg_hover))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prefs.focus_mask = false;
                                        this.store.save_prefs(&this.prefs);
                                        this.flash_hint(
                                            UiText::of(this.prefs.lang).hint_expanded_all,
                                            cx,
                                        );
                                    }))
                            })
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
                            )
                            .when(spot_dim, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(pal.bg_window.alpha(0.32 * spot_t)),
                                )
                            }),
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
        let interactive = !self.is_grid_morph_exiting();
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
                    .rounded(px(self.prefs.card_radius(7.0)))
                    .bg(fill_col)
                    .border_2()
                    .border_color(if is_hovered {
                        pal.text_primary
                    } else {
                        gpui::transparent_black()
                    })
                    .when(is_hovered, |el| el.shadow_md())
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_start()
                    .when(interactive, |el| {
                        el.cursor_pointer()
                            .occlude()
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
                    })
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
                        .rounded(px(self.prefs.card_radius(7.0)))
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
        extra_left: usize,
        pan_px: f32,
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
        let slot_f = col_idx as f32 - extra_left as f32;
        let anchor_pct = if place_right {
            (slot_f + 1.0) / anim_days
        } else {
            slot_f / anim_days
        };
        let ml_offset = pan_px + if place_right { 8.0 } else { -(card_w + 8.0) };
        let est_h = cand.checks.len() as f32 * 24.0 + 20.0;
        let top = ((cand.start_min as f32 / 60.0) * hour_h).clamp(
            6.0,
            (hour_h * self.prefs.clamped_day_end_hour() as f32 - est_h - 8.0).max(6.0),
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_wrapped_lines_handles_cjk_ascii_and_newlines() {
        assert_eq!(estimate_wrapped_lines("站会", 60.0, 12.0), 1);
        assert_eq!(estimate_wrapped_lines("团队每日站会", 56.0, 12.0), 2);
        // 缩放至 9.0px 时 6 个汉字约 6 * 9.3 = 55.8px <= 56.0px，单行可容下
        assert_eq!(estimate_wrapped_lines("团队每日站会", 56.0, 9.0), 1);
        // 连续 ASCII 单词整体折行
        assert_eq!(estimate_wrapped_lines("Design review", 60.0, 12.0), 2);
        assert_eq!(estimate_wrapped_lines("A\nB\nC", 120.0, 12.0), 3);
    }

    #[test]
    fn fit_keeps_default_when_title_already_fits() {
        let solid_short = fit_card_title_layout("站会", 100.0, 26.0, true, 0.0, false);
        assert_eq!(
            solid_short,
            CardTitleLayout {
                font_size: 12.0,
                line_height: 15.5,
                allow_wrap: false,
                hide_inline_time: false,
                tight_pad: false,
            }
        );

        let classic_short = fit_card_title_layout("站会", 100.0, 26.0, false, 31.5, false);
        assert_eq!(
            classic_short,
            CardTitleLayout {
                font_size: 11.5,
                line_height: 14.5,
                allow_wrap: false,
                hide_inline_time: false,
                tight_pad: false,
            }
        );

        let solid_tall = fit_card_title_layout("季度复盘", 120.0, 60.0, true, 0.0, false);
        assert_eq!(
            solid_tall,
            CardTitleLayout {
                font_size: 12.0,
                line_height: 15.5,
                allow_wrap: true,
                hide_inline_time: false,
                tight_pad: false,
            }
        );
    }

    #[test]
    fn solid_narrow_short_card_wraps_across_two_lines() {
        let fit = fit_card_title_layout("团队每日站会", 56.0, 25.5, true, 0.0, false);
        assert!(fit.allow_wrap);
        assert!(fit.tight_pad);
        assert!(fit.hide_inline_time);
        assert!((9.5..=10.5).contains(&fit.font_size));
        assert!(estimate_wrapped_lines("团队每日站会", 56.0 + 5.0, fit.font_size) <= 2);
    }

    #[test]
    fn classic_compact_card_hides_inline_time_first_then_wraps() {
        // 仅释放 inline_time_w 即可单行容下时不折行
        let single = fit_card_title_layout("团队会议", 54.0, 26.0, false, 31.5, false);
        assert!(single.hide_inline_time);
        assert!(!single.allow_wrap);
        assert_eq!(single.font_size, 11.5);

        // 释放后仍溢出则自适应缩小并多行折行
        let wrapped = fit_card_title_layout("团队每日站会", 56.0, 25.5, false, 31.5, false);
        assert!(wrapped.hide_inline_time);
        assert!(wrapped.allow_wrap);
        assert!(wrapped.tight_pad);
        assert!(wrapped.font_size >= 8.5 && wrapped.font_size <= 10.5);
    }

    #[test]
    fn never_shrinks_below_minimum_font_size() {
        let long_title = "这是一段非常非常长的日程标题用于验证最小字号下限保护机制不会缩小到不可读尺寸超过五十个字啊";
        let solid = fit_card_title_layout(long_title, 48.0, 22.0, true, 0.0, false);
        assert_eq!(solid.font_size, 8.5);
        assert!(solid.allow_wrap);
        assert!(solid.tight_pad);

        let classic = fit_card_title_layout(long_title, 48.0, 22.0, false, 31.5, false);
        assert_eq!(classic.font_size, 8.5);
        assert!(classic.hide_inline_time);
        assert!(classic.allow_wrap);

        // 常规高度窄卡最低不低于 9.0px
        let tall = fit_card_title_layout(long_title, 48.0, 44.0, true, 0.0, false);
        assert_eq!(tall.font_size, 9.0);
        assert!(tall.allow_wrap);
        assert!(tall.tight_pad);
    }

    fn sample_timed_event(id: &str, date: NaiveDate, start_min: u16, end_min: u16) -> CalendarEvent {
        CalendarEvent {
            id: id.to_string(),
            title: id.to_string(),
            notes: String::new(),
            start_date: date,
            end_date: date,
            all_day: false,
            start_min,
            end_min,
            color: CalendarColor::Amber,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        }
    }

    #[test]
    fn delta_dirty_timed_matches_full_recompute_across_move_and_overnight() {
        let d0 = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let d1 = d0 + Duration::days(1);
        let d2 = d0 + Duration::days(2);
        let d3 = d0 + Duration::days(3);
        let days = [d0, d1, d2, d3];

        let mut rec = sample_timed_event("rec", d0, 540, 600);
        rec.recurrence = Recurrence::Daily;
        let orig = sample_timed_event("dragged", d1, 540, 660);
        let prev_overnight = sample_timed_event("overnight_prev", d0, 23 * 60, 26 * 60);
        let other_day = sample_timed_event("d3_ev", d3, 600, 660);
        let visible = vec![rec, orig.clone(), prev_overnight, other_day];

        // 拖拽至 d1 跨午夜超出 limit=24:00，同时影响 d1 与 d2
        let mut updated = orig.clone();
        updated.start_min = 23 * 60;
        updated.end_min = 25 * 60 + 30;
        let limit = DAY_MINUTES;

        let mut dirty = Vec::new();
        assert!(collect_timed_event_days(&orig, limit, &mut dirty));
        assert!(collect_timed_event_days(&updated, limit, &mut dirty));
        assert_eq!(dirty, vec![d1, d2]);

        let dirty_cols: Vec<(usize, NaiveDate)> = days
            .iter()
            .enumerate()
            .filter_map(|(i, &d)| dirty.contains(&d).then_some((i, d)))
            .collect();
        let dirty_events =
            build_dirty_timed_events(&visible, Some(&orig.id), Some(&updated), &dirty_cols, limit);
        // 无关日期 d3 的事件不应被克隆进入脏集
        assert!(!dirty_events.iter().any(|e| e.id == "d3_ev"));
        // 前一日跨午夜尾段落入 d1 的事件必须保留
        assert!(dirty_events.iter().any(|e| e.id == "overnight_prev"));

        let full_live = build_full_live_events(&visible, Some(&orig.id), Some(&updated));
        for &(_, day) in &dirty_cols {
            let delta_blocks = layout_day_timed_ext(&dirty_events, day, false, limit);
            let full_blocks = layout_day_timed_ext(&full_live, day, false, limit);
            assert_eq!(delta_blocks.len(), full_blocks.len());
            for (a, b) in delta_blocks.iter().zip(full_blocks.iter()) {
                assert_eq!((a.start_min, a.end_min, a.sub_col, a.sub_cols), (b.start_min, b.end_min, b.sub_col, b.sub_cols));
            }
        }
    }

    #[test]
    fn collect_timed_event_days_falls_back_for_recurring_and_skips_all_day() {
        let d0 = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut recurring = sample_timed_event("r", d0, 540, 600);
        recurring.recurrence = Recurrence::Weekly;
        let mut dirty = Vec::new();
        assert!(!collect_timed_event_days(&recurring, DAY_MINUTES, &mut dirty));

        let mut all_day = sample_timed_event("ad", d0, 0, 60);
        all_day.all_day = true;
        all_day.recurrence = Recurrence::Daily;
        dirty.clear();
        assert!(collect_timed_event_days(&all_day, DAY_MINUTES, &mut dirty));
        assert!(dirty.is_empty());
    }
}

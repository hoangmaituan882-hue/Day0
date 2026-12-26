use std::f32::consts::PI;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, Pixels, StatefulInteractiveElement, Styled, Window, canvas, div, point,
    prelude::FluentBuilder, px, relative, rgb,
};
use crate::kit::spring;
use crate::kit::{Icon, Sizable, StyledExt, h_flex, input::Input, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{
    AppLang, CalendarColor, CalendarEvent, Recurrence, format_duration_short, format_minutes,
    weekday_short,
};
use day0_core::nlp::{CandidateTier, NlTargetKind, NlTokenKind, SlotCandidate, TimeConstraint};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::editor::format_rule_summary;
use crate::ui::glass::{
    glass_capsule_shadows, glass_panel_shadows, render_glass_ambient_layer, render_glass_top_rim,
};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, card_nudge_y, cascade_in, smoothstep};

const COMPOSER_W: f32 = 676.0;
const BUFFER_PRESETS: [u16; 4] = [15, 30, 45, 60];
const DURATION_CYCLE: [u16; 5] = [30, 45, 60, 90, 120];

/// 自然语言排期界面三态：
/// - `Idle`：空闲态（通过左上角 `+` 按钮或 `Ctrl+K` 唤起）
/// - `Composing`：双栏约束自然语言浮窗（左栏输入+微型周热力图，右栏硬/软约束双向联动）
/// - `Picking`：主网格沉浸式候选落位态（底部缩回单行摘要条，网格直接高亮绿/黄/红候选时段）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NlMode {
    Idle,
    Composing,
    Picking,
}

/// 候选时段等级配色（复刻视频绿/黄/红三档清透色板，明暗双主题校准）。
pub(crate) fn candidate_tier_colors(tier: CandidateTier, dark: bool) -> (Hsla, Hsla) {
    if dark {
        match tier {
            CandidateTier::Perfect => (rgb(0x1ea861).into(), rgb(0xecfdf5).into()),
            CandidateTier::Good => (rgb(0xcf9325).into(), rgb(0xfffbeb).into()),
            CandidateTier::Fallback => (rgb(0xc6655c).into(), rgb(0xfff1f2).into()),
        }
    } else {
        match tier {
            CandidateTier::Perfect => (rgb(0x38d27e).into(), rgb(0x0b3b23).into()),
            CandidateTier::Good => (rgb(0xfbd167).into(), rgb(0x4a2d05).into()),
            CandidateTier::Fallback => (rgb(0xfac0b8).into(), rgb(0x5b1d17).into()),
        }
    }
}

/// 纯矢量绘制圆角矩形（用于热力图微型日程色条，零位图、任意 DPI 锐利）。
fn paint_rounded_rect(
    window: &mut Window,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Hsla,
) {
    if w <= 0.4 || h <= 0.4 {
        return;
    }
    let rr = r.min(w * 0.5).min(h * 0.5);
    let mut b = PathBuilder::fill();
    if rr < 0.6 {
        b.move_to(point(px(x), px(y)));
        b.line_to(point(px(x + w), px(y)));
        b.line_to(point(px(x + w), px(y + h)));
        b.line_to(point(px(x), px(y + h)));
        b.close();
    } else {
        let corners = [
            (x + w - rr, y + rr, -PI * 0.5, 0.0),
            (x + w - rr, y + h - rr, 0.0, PI * 0.5),
            (x + rr, y + h - rr, PI * 0.5, PI),
            (x + rr, y + rr, PI, PI * 1.5),
        ];
        let segs = 3;
        let mut first = true;
        for (cx, cy, a0, a1) in corners {
            for s in 0..=segs {
                let a = a0 + (a1 - a0) * (s as f32 / segs as f32);
                let pt = point(px(cx + a.cos() * rr), px(cy + a.sin() * rr));
                if first {
                    b.move_to(pt);
                    first = false;
                } else {
                    b.line_to(pt);
                }
            }
        }
        b.close();
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 绘制填充圆（用于硬约束实心点 `●` 与软约束柔焦光晕点 `◎`）。
fn paint_filled_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    if r <= 0.3 || color.a <= 0.004 {
        return;
    }
    let steps = 16;
    let mut b = PathBuilder::fill();
    for i in 0..steps {
        let a = (i as f32 / steps as f32) * PI * 2.0;
        let pt = point(px(cx + a.cos() * r), px(cy + a.sin() * r));
        if i == 0 {
            b.move_to(pt);
        } else {
            b.line_to(pt);
        }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 复刻视频的「硬约束实心点 `●` ↔ 软约束柔焦光晕点 `◎`」物理插值图标。
fn paint_constraint_dot(bounds: Bounds<Pixels>, soft_t: f32, ink: Hsla, window: &mut Window) {
    let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let t = soft_t.clamp(0.0, 1.0);

    if t > 0.02 {
        let rings: [(f32, f32); 4] = [
            (4.5 + 4.0 * t, 0.07 * t),
            (4.4 + 2.8 * t, 0.13 * t),
            (4.2 + 1.5 * t, 0.22 * t),
            (3.9 + 0.5 * t, 0.34 * t),
        ];
        for (radius, alpha) in rings {
            paint_filled_circle(window, cx, cy, radius, ink.alpha(alpha));
        }
    }

    let core_r = 4.6 - 1.5 * t;
    let core_alpha = 0.92 - 0.14 * t;
    paint_filled_circle(window, cx, cy, core_r, ink.alpha(core_alpha));
}

/// 升级版「实时微型周热力缩略图」：
/// - 每列底部与顶部时间基准对齐 07:00–22:00，带极淡 12:00 午间参考线与今日红线
/// - 目标指定日轨道微微提亮，已有日程为中性淡灰圆角条
/// - 求解出的绿 / 黄 / 红候选微条实时亮起，首位推荐同时画出淡绿准备/收尾微条
#[allow(clippy::too_many_arguments)]
fn paint_mini_week_heatmap(
    bounds: Bounds<Pixels>,
    days: &[NaiveDate],
    target_day: Option<NaiveDate>,
    today: NaiveDate,
    now_mins: u16,
    events: &[CalendarEvent],
    candidates: &[SlotCandidate],
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if days.is_empty() || w < 40.0 || h < 24.0 {
        return;
    }

    let col_count = days.len().clamp(1, 7);
    let gap = 5.0_f32;
    let col_w = ((w - gap * (col_count as f32 - 1.0)) / col_count as f32).max(12.0);
    let track_bg: Hsla = if dark {
        rgb(0x23252e).into()
    } else {
        rgb(0xf4f5f8).into()
    };
    let track_focus: Hsla = if dark {
        rgb(0x2a2d38).into()
    } else {
        rgb(0xebedf2).into()
    };
    let busy_col: Hsla = if dark {
        rgb(0x3b3f4e).into()
    } else {
        rgb(0xdcdfe6).into()
    };
    let buf_col: Hsla = if dark {
        Hsla::from(rgb(0x166534)).alpha(0.85)
    } else {
        rgb(0xbbf7d0).into()
    };
    let guide_col: Hsla = if dark {
        gpui::white().alpha(0.05)
    } else {
        gpui::black().alpha(0.045)
    };

    let min_m = 7.0 * 60.0_f32;
    let max_m = 22.0 * 60.0_f32;
    let span_m = max_m - min_m;
    let pad_y = 4.0_f32;
    let inner_h = (h - pad_y * 2.0).max(12.0);

    let to_y = |mins: u16| -> f32 {
        let ratio = ((mins as f32 - min_m) / span_m).clamp(0.0, 1.0);
        oy + pad_y + ratio * inner_h
    };

    let noon_y = to_y(12 * 60);
    let evening_y = to_y(18 * 60);
    let top_cand_id = candidates.first().map(|c| c.id);

    for (idx, &day) in days.iter().take(col_count).enumerate() {
        let cx = ox + idx as f32 * (col_w + gap);
        let is_target = target_day == Some(day);
        paint_rounded_rect(
            window,
            cx,
            oy,
            col_w,
            h,
            5.0,
            if is_target { track_focus } else { track_bg },
        );

        // 极淡的 12:00 / 18:00 水平分段线，一眼区分上午/下午/晚上
        for gy in [noon_y, evening_y] {
            let mut line = PathBuilder::stroke(px(0.8));
            line.move_to(point(px(cx + 3.0), px(gy)));
            line.line_to(point(px(cx + col_w - 3.0), px(gy)));
            if let Ok(path) = line.build() {
                window.paint_path(path, guide_col);
            }
        }

        // 1. 当天已有日程（零克隆直接扫描绘制中性淡灰圆角块，避免每帧重复排序与分列布局）
        for ev in events {
            if ev.all_day || !ev.matches_occurrence(day) {
                continue;
            }
            let y0 = to_y(ev.start_min);
            let y1 = to_y(ev.effective_end_min());
            let bh = (y1 - y0).max(3.5);
            paint_rounded_rect(window, cx + 2.5, y0, col_w - 5.0, bh, 2.0, busy_col);
        }

        // 2. 今日当前时刻红细线
        if day == today && now_mins >= 7 * 60 && now_mins <= 22 * 60 {
            let ny = to_y(now_mins);
            let mut line = PathBuilder::stroke(px(1.2));
            line.move_to(point(px(cx + 2.0), px(ny)));
            line.line_to(point(px(cx + col_w - 2.0), px(ny)));
            if let Ok(path) = line.build() {
                window.paint_path(path, pal.now_red.alpha(0.75));
            }
        }

        // 3. 当前求解出的绿 / 黄 / 红候选微条（首位推荐附带准备/收尾淡绿微条）
        for cand in candidates.iter().filter(|c| c.date == day) {
            if top_cand_id == Some(cand.id) {
                for slot_opt in [cand.prep_slot, cand.followup_slot] {
                    if let Some((bs, be)) = slot_opt {
                        let y0 = to_y(bs);
                        let y1 = to_y(be);
                        paint_rounded_rect(
                            window,
                            cx + 2.5,
                            y0,
                            col_w - 5.0,
                            (y1 - y0).max(3.0),
                            1.8,
                            buf_col,
                        );
                    }
                }
            }
            let (fill_col, _) = candidate_tier_colors(cand.tier, dark);
            let y0 = to_y(cand.start_min);
            let y1 = to_y(cand.end_min);
            let bh = (y1 - y0).max(5.0);
            paint_rounded_rect(window, cx + 2.0, y0, col_w - 4.0, bh, 2.5, fill_col);
        }
    }
}

/// 绘制自然语言识别词底部的精致虚线下划线（复刻视频 `on Tuesday` / `in the morning` 视觉）。
fn paint_dotted_underline(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let x0 = f32::from(bounds.origin.x);
    let x1 = x0 + f32::from(bounds.size.width);
    let y = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let mut x = x0 + 1.0;
    while x < x1 - 1.0 {
        paint_filled_circle(window, x, y, 0.9, color);
        x += 3.6;
    }
}

impl Day0App {
    /// 获取微型周热力图展示的 5–7 天窗口（若用户指定日期在当前视窗之外，自动以该日期所在周展示）。
    fn heatmap_days(&self) -> Vec<NaiveDate> {
        let mut days = self.visible_days();
        if let Some(target) = self.nl_spec.date {
            if !days.contains(&target) {
                let offset_mon = target.weekday().num_days_from_monday() as i64;
                let week_start = target - Duration::days(offset_mon);
                return (0..5).map(|i| week_start + Duration::days(i)).collect();
            }
        }
        if days.len() > 7 {
            days.truncate(7);
        }
        if days.len() < 5 {
            let start = days.first().copied().unwrap_or(self.anchor_date);
            days = (0..5).map(|i| start + Duration::days(i)).collect();
        }
        days
    }

    /// 居中双栏自然语言约束浮窗（零多余底白、左栏输入+带日期轴周热力图、右栏硬/软约束+色板+CTA）。
    pub(crate) fn render_nl_composer_modal(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let reduce = cx.reduce_motion();
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let is_open = self.nl_mode == NlMode::Composing;
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);
        let modal_w = COMPOSER_W.min((vp_w - 32.0).max(360.0));
        let est_modal_h = 376.0_f32;
        let modal_left = ((vp_w - modal_w) * 0.5).max(16.0);
        let modal_top = ((vp_h - est_modal_h) * 0.46)
            .clamp(44.0, (vp_h - est_modal_h - 14.0).max(44.0));

        let open_elapsed = self.nl_opened_at.map(|t| t.elapsed().as_secs_f32());
        let nudge_elapsed = self.nl_nudge_at.map(|t| t.elapsed().as_secs_f32());
        let flash_elapsed = self.nl_flash_at.map(|t| t.elapsed().as_secs_f32());

        if !reduce
            && (open_elapsed.is_some_and(|e| e < 0.52)
                || nudge_elapsed.is_some_and(|e| e < 0.72)
                || flash_elapsed.is_some_and(|e| e < 0.75))
        {
            window.request_animation_frame();
        }

        let day_soft_t = spring(
            "day0-nl-day-soft",
            if self.nl_spec.day_soft { 1.0 } else { 0.0 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let time_soft_t = spring(
            "day0-nl-time-soft",
            if self.nl_spec.time_soft { 1.0 } else { 0.0 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let is_todo_mode = self.nl_spec.target == NlTargetKind::Todo;
        let target_slide = if reduce {
            if is_todo_mode { 1.0 } else { 0.0 }
        } else {
            spring(
                "day0-nl-target-slide",
                if is_todo_mode { 1.0_f32 } else { 0.0_f32 },
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(0.0, 1.0)
        };

        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - open_t.clamp(0.0, 1.0)) * 12.0
        };
        let nudge_y = card_nudge_y(nudge_elapsed, 0.42, reduce);
        let card_opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.82, open_t.clamp(0.0, 1.0))
        };

        let raw_text = self.nl_input.read(cx).value().trim().to_string();
        let has_input = !raw_text.is_empty();
        let cand_count = self.nl_candidates.len();
        let is_all_day = !is_todo_mode && self.nl_spec.all_day;
        let todo_unscheduled = is_todo_mode && self.nl_spec.time.is_none();
        let exact_instant = has_input
            && self.nl_spec.is_exact_single()
            && cand_count == 1
            && self.nl_candidates[0].tier == CandidateTier::Perfect;

        let cta_enabled = has_input && (todo_unscheduled || cand_count > 0);
        let cta_label = if !has_input {
            if is_todo_mode {
                txt.nl_create_todo.to_string()
            } else {
                txt.nl_cta_idle.to_string()
            }
        } else if todo_unscheduled {
            txt.nl_create_todo.to_string()
        } else if is_todo_mode && exact_instant {
            txt.nl_create_todo_sched.to_string()
        } else if exact_instant {
            txt.nl_create_now.to_string()
        } else {
            UiText::nl_show_times(lang, cand_count)
        };

        let flash_alpha = if reduce {
            0.0
        } else {
            match flash_elapsed {
                Some(t) if t < 0.72 => {
                    let up = smoothstep(0.0, 0.12, t);
                    let down = 1.0 - smoothstep(0.28, 0.72, t);
                    up * down
                }
                _ => 0.0,
            }
        };

        let heatmap_days = self.heatmap_days();
        let heatmap_header_days = heatmap_days.clone();
        let visible_events = self.visible_events_rc();
        let cands_snapshot = if is_all_day || todo_unscheduled {
            Vec::new()
        } else {
            self.nl_candidates.clone()
        };
        let top_cand_preview = if has_input && !todo_unscheduled {
            self.nl_candidates.first().cloned()
        } else {
            None
        };

        let has_date = self.nl_spec.date.is_some();
        let has_time = self.nl_spec.time.is_some();
        let target_day = self.nl_spec.date;
        let today = self.today;
        let tomorrow = today + Duration::days(1);
        let now_mins = self.now_mins;
        let location = self.nl_spec.location.clone();
        let recurrence = self.nl_spec.recurrence;
        let rec_summary = recurrence.is_recurring().then(|| {
            format_rule_summary(
                target_day.unwrap_or(today),
                recurrence,
                self.nl_spec.recurrence_rule.as_ref(),
                lang,
            )
        });
        let priority = self.nl_spec.priority.unwrap_or(0);
        let notes_preview = self.nl_spec.notes.trim().to_string();
        let relative_offset = self.nl_spec.relative_offset_mins;

        let day_val = match self.nl_spec.date {
            Some(d) if d == today => txt.today.to_string(),
            Some(d) if d == tomorrow => txt.tomorrow.to_string(),
            Some(d) => format!("{} {}/{}", weekday_short(d, lang), d.month(), d.day()),
            None => {
                if is_todo_mode {
                    txt.todo_no_date.to_string()
                } else {
                    txt.nl_any_day.to_string()
                }
            }
        };
        let time_val = if is_all_day {
            txt.all_day.to_string()
        } else {
            match self.nl_spec.time {
                Some(TimeConstraint::Exact(m)) => {
                    let end_m =
                        (m + self.nl_spec.duration_mins).min(day0_core::model::MAX_DAY_END_MINS);
                    format!("{}–{}", format_minutes(m), format_minutes(end_m))
                }
                Some(TimeConstraint::Window { kind, .. }) => kind.label(lang).to_string(),
                None => {
                    if is_todo_mode {
                        txt.nl_unscheduled.to_string()
                    } else {
                        txt.nl_any_time.to_string()
                    }
                }
            }
        };
        let dur_val = format_duration_short(self.nl_spec.duration_mins);
        let prep_mins = self.nl_spec.prep_mins;
        let prep_kind = self.nl_spec.prep_kind;
        let followup_mins = self.nl_spec.followup_mins;
        let selected_color = self.nl_spec.color;
        let cc_sel = pal.card_styled(selected_color, dark, self.prefs.card_style);

        let tokens = self.nl_spec.tokens.clone();
        let flash_kind = self.nl_flash_kind;
        let seg_track_bg = if is_glass { g.pill_track } else { pal.bg_pill };
        let seg_thumb_bg = if is_glass {
            g.pill_thumb
        } else {
            pal.bg_elevated
        };

        let (left_y, left_op) = cascade_in(open_elapsed, 0, 0.035, 4.0, reduce);
        let (right_y, right_op) = cascade_in(open_elapsed, 1, 0.035, 4.0, reduce);

        let scrim: Hsla = if dark {
            gpui::black().alpha(0.38 * open_t.clamp(0.0, 1.0))
        } else {
            Hsla::from(rgb(0xf4f5f7)).alpha(0.68 * open_t.clamp(0.0, 1.0))
        };

        div()
            .id("nl-composer-backdrop")
            .absolute()
            .inset_0()
            .bg(scrim)
            .when(is_open, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_nl_composer(window, cx);
                    }),
                )
            })
            .child(
                div()
                    .id("nl-composer-card")
                    .absolute()
                    .left(px(modal_left))
                    .top(px(modal_top + slide_y + nudge_y))
                    .w(px(modal_w))
                    .px(px(24.0))
                    .py(px(22.0))
                    .rounded(px(20.0))
                    .bg(if is_glass {
                        g.popover_bg
                    } else {
                        pal.bg_elevated
                    })
                    .border_1()
                    .border_color(if is_glass { g.border } else { pal.border })
                    .when(is_glass, |el| {
                        el.shadow(glass_panel_shadows(&g))
                            .child(render_glass_ambient_layer(
                                modal_left,
                                modal_top + slide_y + nudge_y,
                                modal_w,
                                est_modal_h,
                                20.0,
                                44.0,
                                if dark { 0.30 } else { 0.36 },
                                &self.glass_blobs.borrow(),
                                reduce,
                            ))
                            .child(render_glass_top_rim(16.0, g.rim_light))
                    })
                    .when(!is_glass, |el| el.shadow_2xl())
                    .opacity(card_opacity)
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    // 右上角极简关闭按钮
                    .child(
                        div()
                            .id("nl-close-btn")
                            .absolute()
                            .top(px(12.0))
                            .right(px(12.0))
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(999.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(pal.bg_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_nl_composer(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(13.0))
                                    .text_color(pal.text_muted),
                            ),
                    )
                    // 双栏主体（内容驱动高度，零底部悬空留白）
                    .child(
                        h_flex()
                            .w_full()
                            .items_stretch()
                            .gap(px(22.0))
                            // 左栏：彩条自然语言输入 + 虚线识别胶囊 + 首位推荐预览 + 带日期头实时周热力图
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .pr(px(22.0))
                                    .border_r_1()
                                    .border_color(pal.border.alpha(0.65))
                                    .justify_between()
                                    .gap(px(16.0))
                                    .mt(px(left_y))
                                    .opacity(left_op)
                                    .child(
                                        v_flex()
                                            .gap(px(10.0))
                                            // 顶部轻量「日程 | 待办」弹簧分段开关（自然语言自动联动，也可手动切换）
                                            .child(
                                                h_flex().items_center().child(
                                                    div()
                                                        .relative()
                                                        .w(px(116.0))
                                                        .h(px(26.0))
                                                        .p(px(2.0))
                                                        .rounded(px(999.0))
                                                        .bg(seg_track_bg)
                                                        .when(is_glass, |el| {
                                                            el.border_1().border_color(g.border)
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .absolute()
                                                                .top(px(2.0))
                                                                .bottom(px(2.0))
                                                                .left(px(
                                                                    2.0 + target_slide * 56.0,
                                                                ))
                                                                .w(px(56.0))
                                                                .rounded(px(999.0))
                                                                .bg(seg_thumb_bg)
                                                                .when(is_glass, |el| {
                                                                    el.shadow(
                                                                        glass_capsule_shadows(&g),
                                                                    )
                                                                })
                                                                .when(!is_glass, |el| {
                                                                    el.shadow_xs()
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("nl-tab-event")
                                                                .relative()
                                                                .flex_1()
                                                                .h_full()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(if !is_todo_mode {
                                                                    pal.text_primary
                                                                } else {
                                                                    pal.text_secondary
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.set_nl_target(
                                                                            NlTargetKind::Event,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(txt.nl_tab_event),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("nl-tab-todo")
                                                                .relative()
                                                                .flex_1()
                                                                .h_full()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(if is_todo_mode {
                                                                    pal.text_primary
                                                                } else {
                                                                    pal.text_secondary
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.set_nl_target(
                                                                            NlTargetKind::Todo,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(txt.nl_tab_todo),
                                                        ),
                                                ),
                                            )
                                            // Calico 同源竖向色条 + 无边框大字自然语言输入
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .w(px(3.5))
                                                            .h(px(24.0))
                                                            .rounded(px(999.0))
                                                            .flex_shrink_0()
                                                            .bg(cc_sel.bar),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(17.0))
                                                            .font_medium()
                                                            .child(
                                                                Input::new(&self.nl_input)
                                                                    .appearance(false)
                                                                    .large(),
                                                            ),
                                                    ),
                                            )
                                            // 已识别约束词条（带精致虚线下划线，右栏双向修改时柔和绿光闪烁）
                                            .when(!tokens.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .w_full()
                                                        .pl(px(13.0))
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap_x(px(8.0))
                                                        .gap_y(px(5.0))
                                                        .children(tokens.into_iter().enumerate().map(
                                                            |(idx, tok)| {
                                                                let is_flashing = flash_alpha > 0.01
                                                                    && flash_kind == Some(tok.kind);
                                                                let dot_col = if is_flashing {
                                                                    Hsla::from(rgb(0x16a34a))
                                                                } else {
                                                                    match tok.kind {
                                                                        NlTokenKind::Location => {
                                                                            pal.today_badge_bg
                                                                                .alpha(0.8)
                                                                        }
                                                                        NlTokenKind::Recurrence
                                                                        | NlTokenKind::AllDay => {
                                                                            Hsla::from(rgb(0x0ea5e9))
                                                                                .alpha(0.8)
                                                                        }
                                                                        NlTokenKind::Priority => {
                                                                            pal.now_red.alpha(0.85)
                                                                        }
                                                                        NlTokenKind::Todo => {
                                                                            cc_sel.bar.alpha(0.85)
                                                                        }
                                                                        _ => pal
                                                                            .text_muted
                                                                            .alpha(0.65),
                                                                    }
                                                                };
                                                                let glow_bg: Hsla = if is_flashing {
                                                                    Hsla::from(rgb(0x86efac))
                                                                        .alpha(0.42 * flash_alpha)
                                                                } else {
                                                                    gpui::transparent_black()
                                                                };
                                                                v_flex()
                                                                    .id(("nl-tok", idx))
                                                                    .px(px(3.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(glow_bg)
                                                                    .child(
                                                                        div()
                                                                            .text_xs()
                                                                            .font_medium()
                                                                            .text_color(pal.text_secondary)
                                                                            .child(tok.text),
                                                                    )
                                                                    .child(
                                                                        canvas(
                                                                            |_, _, _| {},
                                                                            move |b, _, w, _| {
                                                                                paint_dotted_underline(
                                                                                    b, dot_col, w,
                                                                                );
                                                                            },
                                                                        )
                                                                        .w_full()
                                                                        .h(px(3.0)),
                                                                    )
                                                            },
                                                        )),
                                                )
                                            })
                                            // 实时结构化结果预览卡：清晰呈现提取后的纯净标题 + 时间/时长/地点/重复/优先级（零 `·` 拼接）
                                            .when(has_input && (top_cand_preview.is_some() || todo_unscheduled), |el| {
                                                let clean_title = if self.nl_spec.title.is_empty() {
                                                    txt.untitled_event.to_string()
                                                } else {
                                                    self.nl_spec.title.clone()
                                                };
                                                let loc_chip = location.clone();
                                                let rec_label = rec_summary.clone();
                                                let prio_chip: Option<(&'static str, Hsla)> =
                                                    if is_todo_mode && priority >= 2 {
                                                        Some((txt.nl_prio_urgent, pal.now_red))
                                                    } else if is_todo_mode && priority == 1 {
                                                        Some((
                                                            txt.nl_prio_important,
                                                            pal.today_badge_bg,
                                                        ))
                                                    } else {
                                                        None
                                                    };
                                                let rel_chip = relative_offset
                                                    .map(|m| UiText::nl_relative_from_now(lang, m));

                                                let (dot_col, date_part, time_part, dur_chip) =
                                                    if let Some(best) = top_cand_preview {
                                                        let (dc, _) =
                                                            candidate_tier_colors(best.tier, dark);
                                                        let dp = format!(
                                                            "{} {}/{}",
                                                            weekday_short(best.date, lang),
                                                            best.date.month(),
                                                            best.date.day(),
                                                        );
                                                        let tp = if is_all_day {
                                                            txt.all_day.to_string()
                                                        } else {
                                                            format!(
                                                                "{}–{}",
                                                                format_minutes(best.start_min),
                                                                format_minutes(best.end_min),
                                                            )
                                                        };
                                                        let dc_lbl = (!is_all_day).then(|| {
                                                            format_duration_short(
                                                                best.end_min
                                                                    .saturating_sub(best.start_min)
                                                                    .max(15),
                                                            )
                                                        });
                                                        (dc, dp, tp, dc_lbl)
                                                    } else {
                                                        (
                                                            cc_sel.bar,
                                                            txt.nl_tab_todo.to_string(),
                                                            day_val.clone(),
                                                            None,
                                                        )
                                                    };

                                                el.child(
                                                    div().w_full().pl(px(13.0)).child(
                                                        v_flex()
                                                            .w_full()
                                                            .px_3()
                                                            .py_2()
                                                            .rounded(px(10.0))
                                                            .bg(pal.bg_pill.alpha(if dark {
                                                                0.72
                                                            } else {
                                                                0.82
                                                            }))
                                                            .gap(px(4.0))
                                                            // 第一行：提取后的纯净标题
                                                            .child(
                                                                h_flex()
                                                                    .w_full()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .gap_2()
                                                                    .child(
                                                                        h_flex()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .items_center()
                                                                            .gap(px(7.0))
                                                                            .child(if is_todo_mode {
                                                                                div()
                                                                                    .w(px(12.0))
                                                                                    .h(px(12.0))
                                                                                    .rounded(px(999.0))
                                                                                    .border_1()
                                                                                    .border_color(
                                                                                        cc_sel.bar,
                                                                                    )
                                                                                    .flex_shrink_0()
                                                                            } else {
                                                                                div()
                                                                                    .w(px(7.0))
                                                                                    .h(px(7.0))
                                                                                    .rounded(px(999.0))
                                                                                    .flex_shrink_0()
                                                                                    .bg(dot_col)
                                                                            })
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .min_w_0()
                                                                                    .text_size(px(
                                                                                        13.0,
                                                                                    ))
                                                                                    .font_semibold()
                                                                                    .text_color(
                                                                                        pal.text_primary,
                                                                                    )
                                                                                    .truncate()
                                                                                    .child(
                                                                                        clean_title,
                                                                                    ),
                                                                            ),
                                                                    )
                                                                    .when_some(
                                                                        prio_chip,
                                                                        |row, (pl, pc)| {
                                                                            row.child(
                                                                                div()
                                                                                    .px_1p5()
                                                                                    .py(px(0.5))
                                                                                    .rounded(px(5.0))
                                                                                    .bg(pc.alpha(
                                                                                        if dark {
                                                                                            0.22
                                                                                        } else {
                                                                                            0.12
                                                                                        },
                                                                                    ))
                                                                                    .text_size(px(
                                                                                        10.5,
                                                                                    ))
                                                                                    .font_medium()
                                                                                    .text_color(pc)
                                                                                    .child(pl),
                                                                            )
                                                                        },
                                                                    ),
                                                            )
                                                            // 第二行：时间、时长、地点、重复
                                                            .child(
                                                                h_flex()
                                                                    .w_full()
                                                                    .items_center()
                                                                    .flex_wrap()
                                                                    .gap_x(px(9.0))
                                                                    .gap_y(px(3.0))
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(11.5))
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.text_secondary,
                                                                            )
                                                                            .child(date_part),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(11.5))
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.text_primary,
                                                                            )
                                                                            .child(time_part),
                                                                    )
                                                                    .when_some(
                                                                        dur_chip,
                                                                        |row, d_str| {
                                                                            row.child(
                                                                                div()
                                                                                    .text_size(px(
                                                                                        11.0,
                                                                                    ))
                                                                                    .text_color(
                                                                                        pal.text_muted,
                                                                                    )
                                                                                    .child(d_str),
                                                                            )
                                                                        },
                                                                    )
                                                                    .when_some(rel_chip, |row, rc| {
                                                                        row.child(
                                                                            div()
                                                                                .text_size(px(11.0))
                                                                                .text_color(
                                                                                    pal.today_badge_bg,
                                                                                )
                                                                                .child(rc),
                                                                        )
                                                                    })
                                                                    .when_some(loc_chip, |row, loc| {
                                                                        row.child(
                                                                            div()
                                                                                .text_size(px(11.0))
                                                                                .text_color(
                                                                                    pal.text_secondary,
                                                                                )
                                                                                .child(loc),
                                                                        )
                                                                    })
                                                                    .when_some(
                                                                        rec_label,
                                                                        |row, rl| {
                                                                            row.child(
                                                                                h_flex()
                                                                                    .items_center()
                                                                                    .gap(px(3.0))
                                                                                    .child(
                                                                                        Icon::new(
                                                                                            IconName::Repeat2,
                                                                                        )
                                                                                        .size(px(
                                                                                            11.0,
                                                                                        ))
                                                                                        .text_color(
                                                                                            pal.text_muted,
                                                                                        ),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .text_size(
                                                                                                px(11.0),
                                                                                            )
                                                                                            .text_color(
                                                                                                pal.text_secondary,
                                                                                            )
                                                                                            .child(rl),
                                                                                    ),
                                                                            )
                                                                        },
                                                                    ),
                                                            ),
                                                    ),
                                                )
                                            }),
                                    )
                                    // 左下角：升级版带日期列头的实时微型周热力缩略图（占满左栏底宽）
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap(px(5.0))
                                            // 微型日期列头（清晰对应每列热力轨道）
                                            .child(
                                                h_flex().w_full().gap(px(5.0)).children(
                                                    heatmap_header_days.into_iter().map(|d| {
                                                        let is_today = d == today;
                                                        let is_target = target_day == Some(d);
                                                        h_flex()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .h(px(18.0))
                                                            .rounded(px(5.0))
                                                            .bg(if is_target {
                                                                pal.bg_pill
                                                            } else {
                                                                gpui::transparent_black()
                                                            })
                                                            .items_center()
                                                            .justify_center()
                                                            .gap(px(2.5))
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .font_medium()
                                                                    .text_color(if is_today {
                                                                        pal.today_badge_bg
                                                                    } else if is_target {
                                                                        pal.text_primary
                                                                    } else {
                                                                        pal.text_muted
                                                                    })
                                                                    .child(weekday_short(d, lang)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .font_semibold()
                                                                    .text_color(if is_today {
                                                                        pal.today_badge_bg
                                                                    } else if is_target {
                                                                        pal.text_primary
                                                                    } else {
                                                                        pal.text_secondary
                                                                    })
                                                                    .child(format!("{}", d.day())),
                                                            )
                                                    }),
                                                ),
                                            )
                                            // 微型热力时间轨道画布
                                            .child(
                                                canvas(
                                                    |_, _, _| {},
                                                    move |b, _, w, _| {
                                                        paint_mini_week_heatmap(
                                                            b,
                                                            &heatmap_days,
                                                            target_day,
                                                            today,
                                                            now_mins,
                                                            &visible_events,
                                                            &cands_snapshot,
                                                            dark,
                                                            pal,
                                                            w,
                                                        );
                                                    },
                                                )
                                                .w_full()
                                                .h(px(88.0)),
                                            ),
                                    ),
                            )
                            // 右栏：自适应属性表（日程：日期/时段/时长/地点/重复/颜色/准备收尾；待办：截止/排期/优先级/地点/备注/颜色）+ 主 CTA
                            .child(
                                v_flex()
                                    .w(px(258.0))
                                    .flex_shrink_0()
                                    .pt(px(10.0))
                                    .justify_between()
                                    .gap(px(14.0))
                                    .mt(px(right_y))
                                    .opacity(right_op)
                                    .child(
                                        v_flex()
                                            .gap(px(2.0))
                                            // ── 日程模式属性行 ──
                                            .when(!is_todo_mode, |col| {
                                                col.child(self.render_constraint_row(
                                                    "nl-row-day",
                                                    txt.nl_row_day,
                                                    day_val.clone(),
                                                    has_date,
                                                    has_date.then_some((day_soft_t, true)),
                                                    pal,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .id("nl-row-time")
                                                        .w_full()
                                                        .h(px(30.0))
                                                        .px_2()
                                                        .rounded(px(8.0))
                                                        .hover(|s| s.bg(pal.bg_hover))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if this.nl_spec.all_day
                                                                    || this.nl_spec.time.is_none()
                                                                {
                                                                    this.toggle_nl_all_day(cx);
                                                                } else {
                                                                    this.toggle_nl_time_soft(
                                                                        window, cx,
                                                                    );
                                                                }
                                                            },
                                                        ))
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .child(
                                                                    div()
                                                                        .w(px(42.0))
                                                                        .text_xs()
                                                                        .text_color(pal.text_muted)
                                                                        .child(txt.nl_row_time),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_sm()
                                                                        .when(
                                                                            has_time || is_all_day,
                                                                            |t| {
                                                                                t.font_semibold()
                                                                                    .text_color(
                                                                                        pal.text_primary,
                                                                                    )
                                                                            },
                                                                        )
                                                                        .when(
                                                                            !has_time
                                                                                && !is_all_day,
                                                                            |t| {
                                                                                t.text_color(
                                                                                    pal.text_muted,
                                                                                )
                                                                            },
                                                                        )
                                                                        .child(time_val.clone()),
                                                                ),
                                                        )
                                                        .when(has_time && !is_all_day, |el| {
                                                            el.child(
                                                                canvas(
                                                                    |_, _, _| {},
                                                                    move |b, _, w, _| {
                                                                        paint_constraint_dot(
                                                                            b,
                                                                            time_soft_t,
                                                                            pal.text_primary,
                                                                            w,
                                                                        );
                                                                    },
                                                                )
                                                                .w(px(22.0))
                                                                .h(px(22.0)),
                                                            )
                                                        })
                                                        .when(!has_time || is_all_day, |el| {
                                                            el.child(
                                                                div()
                                                                    .px_1p5()
                                                                    .h(px(20.0))
                                                                    .rounded(px(6.0))
                                                                    .bg(if is_all_day {
                                                                        pal.today_badge_bg.alpha(
                                                                            if dark {
                                                                                0.22
                                                                            } else {
                                                                                0.12
                                                                            },
                                                                        )
                                                                    } else {
                                                                        pal.bg_pill
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .text_size(px(10.5))
                                                                    .font_medium()
                                                                    .text_color(if is_all_day {
                                                                        pal.today_badge_bg
                                                                    } else {
                                                                        pal.text_secondary
                                                                    })
                                                                    .child(txt.all_day),
                                                            )
                                                        }),
                                                )
                                                // 时长行（全天模式隐藏）
                                                .when(!is_all_day, |col| {
                                                    col.child(
                                                        div()
                                                            .id("nl-row-dur")
                                                            .w_full()
                                                            .h(px(30.0))
                                                            .px_2()
                                                            .rounded(px(8.0))
                                                            .cursor_pointer()
                                                            .hover(|s| s.bg(pal.bg_hover))
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.cycle_nl_duration(
                                                                        window, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(
                                                                h_flex()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .child(
                                                                        div()
                                                                            .w(px(42.0))
                                                                            .text_xs()
                                                                            .text_color(
                                                                                pal.text_muted,
                                                                            )
                                                                            .child(
                                                                                txt.nl_row_length,
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_sm()
                                                                            .font_semibold()
                                                                            .text_color(
                                                                                pal.text_primary,
                                                                            )
                                                                            .child(dur_val.clone()),
                                                                    ),
                                                            )
                                                            .child(
                                                                canvas(
                                                                    |_, _, _| {},
                                                                    move |b, _, w, _| {
                                                                        paint_constraint_dot(
                                                                            b,
                                                                            0.0,
                                                                            pal.text_primary,
                                                                            w,
                                                                        );
                                                                    },
                                                                )
                                                                .w(px(22.0))
                                                                .h(px(22.0)),
                                                            ),
                                                    )
                                                })
                                                // 重复行（仅在有重复规则时出现，点击循环）
                                                .when(recurrence != Recurrence::None, |col| {
                                                    col.child(
                                                        div()
                                                            .id("nl-row-repeat")
                                                            .w_full()
                                                            .h(px(30.0))
                                                            .px_2()
                                                            .rounded(px(8.0))
                                                            .cursor_pointer()
                                                            .hover(|s| s.bg(pal.bg_hover))
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.cycle_nl_recurrence(cx);
                                                                },
                                                            ))
                                                            .child(
                                                                h_flex()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .child(
                                                                        div()
                                                                            .w(px(42.0))
                                                                            .text_xs()
                                                                            .text_color(
                                                                                pal.text_muted,
                                                                            )
                                                                            .child(
                                                                                txt.nl_row_repeat,
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_sm()
                                                                            .font_semibold()
                                                                            .text_color(
                                                                                pal.text_primary,
                                                                            )
                                                                            .truncate()
                                                                            .child(
                                                                                rec_summary
                                                                                    .clone()
                                                                                    .unwrap_or_else(
                                                                                        || {
                                                                                            recurrence
                                                                                                .label_for(
                                                                                                    lang,
                                                                                                )
                                                                                                .to_string()
                                                                                        },
                                                                                    ),
                                                                            ),
                                                                    ),
                                                            )
                                                            .child(
                                                                Icon::new(IconName::Repeat2)
                                                                    .size(px(13.0))
                                                                    .text_color(pal.text_muted),
                                                            ),
                                                    )
                                                })
                                            })
                                            // ── 待办模式属性行 ──
                                            .when(is_todo_mode, |col| {
                                                let due_is_today = target_day == Some(today);
                                                let due_is_tomorrow = target_day == Some(tomorrow);
                                                let due_is_none = target_day.is_none();
                                                let due_is_custom = target_day.is_some()
                                                    && !due_is_today
                                                    && !due_is_tomorrow;
                                                let chip_active_bg = pal.today_badge_bg.alpha(
                                                    if dark { 0.22 } else { 0.12 },
                                                );
                                                let chip_idle_bg = pal.bg_pill;

                                                col.child(
                                                    h_flex()
                                                        .w_full()
                                                        .min_h(px(30.0))
                                                        .px_2()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .w(px(42.0))
                                                                .flex_shrink_0()
                                                                .text_xs()
                                                                .text_color(pal.text_muted)
                                                                .child(txt.nl_row_due),
                                                        )
                                                        .child(
                                                            h_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .items_center()
                                                                .flex_wrap()
                                                                .gap(px(4.0))
                                                                .when(due_is_custom, |row| {
                                                                    row.child(
                                                                        div()
                                                                            .px_2()
                                                                            .h(px(22.0))
                                                                            .rounded(px(6.0))
                                                                            .bg(chip_active_bg)
                                                                            .flex()
                                                                            .items_center()
                                                                            .text_size(px(11.0))
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.today_badge_bg,
                                                                            )
                                                                            .child(day_val.clone()),
                                                                    )
                                                                })
                                                                .child(
                                                                    div()
                                                                        .id("nl-due-today")
                                                                        .px_2()
                                                                        .h(px(22.0))
                                                                        .rounded(px(6.0))
                                                                        .bg(if due_is_today {
                                                                            chip_active_bg
                                                                        } else {
                                                                            chip_idle_bg
                                                                        })
                                                                        .cursor_pointer()
                                                                        .flex()
                                                                        .items_center()
                                                                        .text_size(px(11.0))
                                                                        .font_medium()
                                                                        .text_color(
                                                                            if due_is_today {
                                                                                pal.today_badge_bg
                                                                            } else {
                                                                                pal.text_secondary
                                                                            },
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.set_nl_due_date(
                                                                                    Some(today),
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                        .child(txt.today),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id("nl-due-tomorrow")
                                                                        .px_2()
                                                                        .h(px(22.0))
                                                                        .rounded(px(6.0))
                                                                        .bg(if due_is_tomorrow {
                                                                            chip_active_bg
                                                                        } else {
                                                                            chip_idle_bg
                                                                        })
                                                                        .cursor_pointer()
                                                                        .flex()
                                                                        .items_center()
                                                                        .text_size(px(11.0))
                                                                        .font_medium()
                                                                        .text_color(
                                                                            if due_is_tomorrow {
                                                                                pal.today_badge_bg
                                                                            } else {
                                                                                pal.text_secondary
                                                                            },
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.set_nl_due_date(
                                                                                    Some(tomorrow),
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                        .child(txt.tomorrow),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id("nl-due-none")
                                                                        .px_2()
                                                                        .h(px(22.0))
                                                                        .rounded(px(6.0))
                                                                        .bg(if due_is_none {
                                                                            chip_active_bg
                                                                        } else {
                                                                            chip_idle_bg
                                                                        })
                                                                        .cursor_pointer()
                                                                        .flex()
                                                                        .items_center()
                                                                        .text_size(px(11.0))
                                                                        .font_medium()
                                                                        .text_color(
                                                                            if due_is_none {
                                                                                pal.today_badge_bg
                                                                            } else {
                                                                                pal.text_secondary
                                                                            },
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            |this, _, _, cx| {
                                                                                this.set_nl_due_date(
                                                                                    None, cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                        .child(txt.todo_no_date),
                                                                ),
                                                        ),
                                                )
                                                // 待办排期行（当输入含时间或可切换不排期时展示）
                                                .when(
                                                    has_time || self.nl_skip_schedule_override,
                                                    |col| {
                                                        col.child(
                                                            div()
                                                                .id("nl-todo-sched-row")
                                                                .w_full()
                                                                .h(px(30.0))
                                                                .px_2()
                                                                .rounded(px(8.0))
                                                                .cursor_pointer()
                                                                .hover(|s| s.bg(pal.bg_hover))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.toggle_nl_todo_schedule(
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(
                                                                    h_flex()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .child(
                                                                            div()
                                                                                .w(px(42.0))
                                                                                .text_xs()
                                                                                .text_color(
                                                                                    pal.text_muted,
                                                                                )
                                                                                .child(
                                                                                    txt.nl_row_schedule,
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_sm()
                                                                                .when(
                                                                                    has_time,
                                                                                    |t| {
                                                                                        t.font_semibold()
                                                                                            .text_color(
                                                                                                pal.text_primary,
                                                                                            )
                                                                                    },
                                                                                )
                                                                                .when(
                                                                                    !has_time,
                                                                                    |t| {
                                                                                        t.text_color(
                                                                                            pal.text_muted,
                                                                                        )
                                                                                    },
                                                                                )
                                                                                .child(
                                                                                    time_val.clone(),
                                                                                ),
                                                                        ),
                                                                )
                                                                .child(
                                                                    Icon::new(if has_time {
                                                                        IconName::X
                                                                    } else {
                                                                        IconName::CalendarPlus
                                                                    })
                                                                    .size(px(12.0))
                                                                    .text_color(pal.text_muted),
                                                                ),
                                                        )
                                                    },
                                                )
                                                // 待办优先级行（普通 / 重要 / 紧急）
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .h(px(30.0))
                                                        .px_2()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .w(px(42.0))
                                                                .flex_shrink_0()
                                                                .text_xs()
                                                                .text_color(pal.text_muted)
                                                                .child(txt.nl_row_priority),
                                                        )
                                                        .child(
                                                            h_flex().items_center().gap(px(4.0)).children(
                                                                [
                                                                    (0_u8, txt.nl_prio_normal),
                                                                    (1_u8, txt.nl_prio_important),
                                                                    (2_u8, txt.nl_prio_urgent),
                                                                ]
                                                                .into_iter()
                                                                .map(|(p, label)| {
                                                                    let active = priority == p;
                                                                    let (bg, fg) = if !active {
                                                                        (
                                                                            pal.bg_pill,
                                                                            pal.text_secondary,
                                                                        )
                                                                    } else if p == 2 {
                                                                        (
                                                                            pal.now_red.alpha(
                                                                                if dark {
                                                                                    0.24
                                                                                } else {
                                                                                    0.14
                                                                                },
                                                                            ),
                                                                            pal.now_red,
                                                                        )
                                                                    } else if p == 1 {
                                                                        (
                                                                            pal.today_badge_bg
                                                                                .alpha(if dark {
                                                                                    0.24
                                                                                } else {
                                                                                    0.14
                                                                                }),
                                                                            pal.today_badge_bg,
                                                                        )
                                                                    } else {
                                                                        (
                                                                            pal.bg_hover,
                                                                            pal.text_primary,
                                                                        )
                                                                    };
                                                                    div()
                                                                        .id(("nl-prio", p as usize))
                                                                        .px_2()
                                                                        .h(px(22.0))
                                                                        .rounded(px(6.0))
                                                                        .bg(bg)
                                                                        .cursor_pointer()
                                                                        .flex()
                                                                        .items_center()
                                                                        .text_size(px(11.0))
                                                                        .font_medium()
                                                                        .text_color(fg)
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.set_nl_priority(
                                                                                    p, cx,
                                                                                );
                                                                            },
                                                                        ))
                                                                        .child(label)
                                                                }),
                                                            ),
                                                        ),
                                                )
                                            })
                                            // ── 通用：地点行（仅识别出地点时显示）──
                                            .when_some(location, |col, loc| {
                                                col.child(
                                                    h_flex()
                                                        .w_full()
                                                        .h(px(28.0))
                                                        .px_2()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .w(px(42.0))
                                                                .flex_shrink_0()
                                                                .text_xs()
                                                                .text_color(pal.text_muted)
                                                                .child(txt.nl_row_location),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_sm()
                                                                .font_semibold()
                                                                .text_color(pal.text_primary)
                                                                .truncate()
                                                                .child(loc),
                                                        ),
                                                )
                                            })
                                            // ── 通用：备注行（仅识别出备注时显示）──
                                            .when(!notes_preview.is_empty(), |col| {
                                                col.child(
                                                    h_flex()
                                                        .w_full()
                                                        .h(px(26.0))
                                                        .px_2()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .w(px(42.0))
                                                                .flex_shrink_0()
                                                                .text_xs()
                                                                .text_color(pal.text_muted)
                                                                .child(txt.nl_row_notes),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_xs()
                                                                .text_color(pal.text_secondary)
                                                                .truncate()
                                                                .child(notes_preview),
                                                        ),
                                                )
                                            })
                                            // 颜色行（与上方属性行对齐同一标签轴，整齐克制）
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .h(px(30.0))
                                                    .px_2()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .w(px(42.0))
                                                            .text_xs()
                                                            .text_color(pal.text_muted)
                                                            .child(txt.color_label),
                                                    )
                                                    .child(h_flex().items_center().gap(px(4.5)).children(
                                                        CalendarColor::ALL.into_iter().enumerate().map(
                                                            |(idx, color)| {
                                                                let cc = pal.card_styled(
                                                                    color,
                                                                    dark,
                                                                    self.prefs.card_style,
                                                                );
                                                                let active = selected_color == color;
                                                                div()
                                                                    .id(("nl-col", idx))
                                                                    .w(px(14.0))
                                                                    .h(px(14.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(cc.bar)
                                                                    .cursor_pointer()
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.nl_color_override =
                                                                                Some(color);
                                                                            this.refresh_nl_solver(cx);
                                                                        },
                                                                    ))
                                                                    .when(active, |d| {
                                                                        d.child(
                                                                            div()
                                                                                .w(px(5.0))
                                                                                .h(px(5.0))
                                                                                .rounded(px(999.0))
                                                                                .bg(gpui::white()),
                                                                        )
                                                                    })
                                                            },
                                                        ),
                                                    )),
                                            )
                                            // 可选：会前准备块展开条（仅日程非全天显示）
                                            .when(!is_todo_mode && !is_all_day, |col| {
                                                col.when_some(prep_mins, |el, pm| {
                                                    let kind_lbl = prep_kind
                                                        .or_default_prep()
                                                        .label_for(lang);
                                                    let val_str = format!(
                                                        "{kind_lbl} {}",
                                                        format_duration_short(pm)
                                                    );
                                                    el.child(self.render_buffer_row(
                                                        "nl-prep-row",
                                                        txt.nl_row_prep,
                                                        val_str,
                                                        pm,
                                                        true,
                                                        pal,
                                                        cx,
                                                    ))
                                                })
                                                .when_some(followup_mins, |el, fm| {
                                                    el.child(self.render_buffer_row(
                                                        "nl-fu-row",
                                                        txt.nl_row_followup,
                                                        UiText::nl_followup_value(lang, fm),
                                                        fm,
                                                        false,
                                                        pal,
                                                        cx,
                                                    ))
                                                })
                                                .when(
                                                    prep_mins.is_none() || followup_mins.is_none(),
                                                    |el| {
                                                        el.child(
                                                            h_flex()
                                                                .pt(px(8.0))
                                                                .px_1()
                                                                .gap(px(6.0))
                                                                .flex_wrap()
                                                                .when(prep_mins.is_none(), |c| {
                                                                    c.child(
                                                                        div()
                                                                            .id("nl-add-prep")
                                                                            .h(px(26.0))
                                                                            .px_2p5()
                                                                            .rounded(px(999.0))
                                                                            .bg(pal.bg_pill)
                                                                            .border_1()
                                                                            .border_color(
                                                                                pal.border
                                                                                    .alpha(0.75),
                                                                            )
                                                                            .hover(|s| {
                                                                                s.bg(pal.bg_hover)
                                                                            })
                                                                            .cursor_pointer()
                                                                            .flex()
                                                                            .items_center()
                                                                            .text_xs()
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.text_secondary,
                                                                            )
                                                                            .on_click(cx.listener(
                                                                                |this,
                                                                                 _,
                                                                                 window,
                                                                                 cx| {
                                                                                    this.set_nl_prep(
                                                                                        Some(30),
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                },
                                                                            ))
                                                                            .child(txt.nl_chip_prep),
                                                                    )
                                                                })
                                                                .when(followup_mins.is_none(), |c| {
                                                                    c.child(
                                                                        div()
                                                                            .id("nl-add-fu")
                                                                            .h(px(26.0))
                                                                            .px_2p5()
                                                                            .rounded(px(999.0))
                                                                            .bg(pal.bg_pill)
                                                                            .border_1()
                                                                            .border_color(
                                                                                pal.border
                                                                                    .alpha(0.75),
                                                                            )
                                                                            .hover(|s| {
                                                                                s.bg(pal.bg_hover)
                                                                            })
                                                                            .cursor_pointer()
                                                                            .flex()
                                                                            .items_center()
                                                                            .text_xs()
                                                                            .font_medium()
                                                                            .text_color(
                                                                                pal.text_secondary,
                                                                            )
                                                                            .on_click(cx.listener(
                                                                                |this,
                                                                                 _,
                                                                                 window,
                                                                                 cx| {
                                                                                    this.set_nl_followup(
                                                                                        Some(30),
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                },
                                                                            ))
                                                                            .child(
                                                                                txt.nl_chip_followup,
                                                                            ),
                                                                    )
                                                                }),
                                                        )
                                                    },
                                                )
                                            }),
                                    )
                                    // 右下角深色主按钮（紧贴底部，零悬空留白）
                                    .child(
                                        h_flex().w_full().justify_end().child(
                                            div()
                                                .id("nl-primary-cta")
                                                .h(px(34.0))
                                                .px_4()
                                                .rounded(px(999.0))
                                                .bg(if cta_enabled {
                                                    pal.text_primary
                                                } else {
                                                    pal.bg_pill
                                                })
                                                .text_color(if cta_enabled {
                                                    pal.bg_window
                                                } else {
                                                    pal.text_muted
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_semibold()
                                                .when(cta_enabled, |b| {
                                                    b.cursor_pointer()
                                                        .shadow_sm()
                                                        .hover(|s| s.opacity(0.9))
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.submit_nl_composer(window, cx);
                                                            },
                                                        ))
                                                })
                                                .child(cta_label),
                                        ),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_constraint_row(
        &self,
        id: &'static str,
        label: &'static str,
        value: String,
        is_set: bool,
        soft_toggle: Option<(f32, bool)>,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .w_full()
            .h(px(30.0))
            .px_2()
            .rounded(px(8.0))
            .when(soft_toggle.is_some(), |el| el.hover(|s| s.bg(pal.bg_hover)))
            .flex()
            .items_center()
            .justify_between()
            .when_some(soft_toggle, |el, (_, is_day)| {
                el.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                    if is_day {
                        this.toggle_nl_day_soft(window, cx);
                    } else {
                        this.toggle_nl_time_soft(window, cx);
                    }
                }))
            })
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(42.0))
                            .text_xs()
                            .text_color(pal.text_muted)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_sm()
                            .when(is_set, |t| t.font_semibold().text_color(pal.text_primary))
                            .when(!is_set, |t| t.text_color(pal.text_muted))
                            .child(value),
                    ),
            )
            .when_some(soft_toggle, |el, (soft_t, _)| {
                el.child(
                    div()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |b, _, w, _| {
                                    paint_constraint_dot(b, soft_t, pal.text_primary, w);
                                },
                            )
                            .w(px(22.0))
                            .h(px(22.0)),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_buffer_row(
        &self,
        id: &'static str,
        label: &'static str,
        value: String,
        mins: u16,
        is_prep: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let mint_active: Hsla = if dark {
            rgb(0x1ea861).into()
        } else {
            rgb(0x38d27e).into()
        };
        let mint_soft: Hsla = if dark {
            rgb(0x15472d).into()
        } else {
            rgb(0xbbf7d0).into()
        };

        v_flex()
            .id(id)
            .w_full()
            .mt(px(4.0))
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(pal.bg_pill.alpha(0.75))
            .gap(px(6.0))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(40.0))
                                    .text_xs()
                                    .text_color(pal.text_muted)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(pal.text_primary)
                                    .child(value),
                            ),
                    )
                    .child(
                        div()
                            .id(if is_prep { "nl-rm-prep" } else { "nl-rm-fu" })
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(999.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(pal.bg_hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if is_prep {
                                    this.set_nl_prep(None, window, cx);
                                } else {
                                    this.set_nl_followup(None, window, cx);
                                }
                            }))
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(11.0))
                                    .text_color(pal.text_muted),
                            ),
                    ),
            )
            // 迷你主块 + 缓冲块可视化档位条（15m / 30m / 45m / 60m）
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(4.0))
                    .when(!is_prep, |el| {
                        el.child(
                            div()
                                .w(px(24.0))
                                .h(px(20.0))
                                .rounded(px(5.0))
                                .bg(mint_active)
                                .flex_shrink_0(),
                        )
                    })
                    .child(h_flex().flex_1().gap(px(3.0)).children(
                        BUFFER_PRESETS.into_iter().map(|preset| {
                            let active = mins == preset;
                            let chip_id = if is_prep {
                                ("nl-prep-p", preset as usize)
                            } else {
                                ("nl-fu-p", preset as usize)
                            };
                            div()
                                .id(chip_id)
                                .flex_1()
                                .h(px(20.0))
                                .rounded(px(5.0))
                                .bg(if active { mint_soft } else { pal.bg_elevated })
                                .border_1()
                                .border_color(if active {
                                    mint_active.alpha(0.65)
                                } else {
                                    pal.border.alpha(0.6)
                                })
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .font_medium()
                                .text_color(if active {
                                    if dark {
                                        rgb(0xecfdf5).into()
                                    } else {
                                        rgb(0x0b3b23).into()
                                    }
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_prep {
                                        this.set_nl_prep(Some(preset), window, cx);
                                    } else {
                                        this.set_nl_followup(Some(preset), window, cx);
                                    }
                                }))
                                .child(format_duration_short(preset))
                        }),
                    ))
                    .when(is_prep, |el| {
                        el.child(
                            div()
                                .w(px(24.0))
                                .h(px(20.0))
                                .rounded(px(5.0))
                                .bg(mint_active)
                                .flex_shrink_0(),
                        )
                    }),
            )
            .into_any_element()
    }

    /// 主网格候选落位态的底部极简摘要浮条（点「编辑」无缝回到双栏浮窗，点「×」退出）。
    pub(crate) fn render_nl_picking_bar(
        &self,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let query = self.nl_input.read(cx).value().trim().to_string();
        let count_badge = UiText::nl_times_badge(lang, self.nl_candidates.len());

        div()
            .id("nl-picking-bar")
            .absolute()
            .bottom(px(16.0))
            .left(relative(0.5))
            .ml(px(-248.0))
            .w(px(496.0))
            .h(px(42.0))
            .pl_3p5()
            .pr_2()
            .rounded(px(999.0))
            .bg(if is_glass {
                g.popover_bg
            } else {
                pal.bg_elevated
            })
            .border_1()
            .border_color(if is_glass { g.border } else { pal.border })
            .when(is_glass, |el| {
                el.shadow(glass_panel_shadows(&g))
                    .child(render_glass_top_rim(18.0, g.rim_light))
            })
            .when(!is_glass, |el| el.shadow_xl())
            .occlude()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded(px(999.0))
                            .flex_shrink_0()
                            .bg(rgb(0x38d27e)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .truncate()
                            .child(query),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .px_2()
                            .py(px(2.5))
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .text_size(px(11.0))
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .child(count_badge),
                    )
                    .child(
                        div()
                            .id("nl-picking-edit")
                            .h(px(28.0))
                            .px_2p5()
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_nl_composer(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::Pencil)
                                    .size(px(11.0))
                                    .text_color(pal.text_secondary),
                            )
                            .child(txt.nl_edit),
                    )
                    .child(
                        div()
                            .id("nl-picking-cancel")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(999.0))
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_nl_composer(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(13.0))
                                    .text_color(pal.text_secondary),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// 供 `cycle_nl_duration` 使用的常用时长阶梯。
    pub(crate) fn next_duration_step(current: u16) -> u16 {
        for &d in &DURATION_CYCLE {
            if d > current {
                return d;
            }
        }
        DURATION_CYCLE[0]
    }
}

/// 辅助：将自然语言文本中的某个软偏好前缀（`尽量` / `できれば`）干净地插入或移除。
pub(crate) fn rewrite_soft_cue(
    raw: &str,
    token_text: Option<&str>,
    make_soft: bool,
    lang: AppLang,
) -> String {
    let cue = match lang {
        AppLang::Zh => "尽量",
        AppLang::Ja => "できれば",
    };
    let Some(tok) = token_text.filter(|t| !t.is_empty()) else {
        return raw.to_string();
    };
    let Some(pos) = raw.find(tok) else {
        return raw.to_string();
    };
    let prefix = &raw[..pos];
    let rest = &raw[pos..];

    if make_soft {
        if prefix.ends_with("尽量")
            || prefix.ends_with("最好")
            || prefix.ends_with("できれば")
            || prefix.to_lowercase().ends_with("ideally ")
        {
            return raw.to_string();
        }
        let sep = if !prefix.is_empty() && !prefix.ends_with(char::is_whitespace) {
            " "
        } else {
            ""
        };
        format!("{prefix}{sep}{cue}{rest}")
    } else {
        for soft_word in ["尽量", "最好", "できれば", "ideally ", "Ideally "] {
            if let Some(stripped) = prefix.strip_suffix(soft_word) {
                return format!("{stripped}{rest}")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        raw.to_string()
    }
}

/// 辅助：将准备/收尾片段同步写回自然语言输入框，实现右栏 → 左栏双向实时联动。
pub(crate) fn rewrite_buffer_phrase(
    raw: &str,
    existing_token: Option<&str>,
    mins: Option<u16>,
    is_prep: bool,
    lang: AppLang,
) -> String {
    let replacement = mins.map(|m| match (lang, is_prep) {
        (AppLang::Zh, true) => format!("提前{m}分钟准备"),
        (AppLang::Zh, false) => format!("留{m}分钟收尾"),
        (AppLang::Ja, true) => format!("{m}分準備"),
        (AppLang::Ja, false) => format!("{m}分振り返り"),
    });

    let mut out = if let Some(tok) = existing_token.filter(|t| !t.is_empty()) {
        if let Some(pos) = raw.find(tok) {
            let mut s = raw.to_string();
            match &replacement {
                Some(rep) => s.replace_range(pos..pos + tok.len(), rep),
                None => s.replace_range(pos..pos + tok.len(), " "),
            }
            s
        } else if let Some(rep) = replacement {
            let trimmed = raw.trim_end();
            if trimmed.is_empty() {
                rep
            } else {
                format!("{trimmed} {rep}")
            }
        } else {
            raw.to_string()
        }
    } else if let Some(rep) = replacement {
        let trimmed = raw.trim_end();
        if trimmed.is_empty() {
            rep
        } else {
            format!("{trimmed} {rep}")
        }
    } else {
        raw.to_string()
    };

    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    out
}

/// 辅助：将时长修改写回自然语言输入框。
pub(crate) fn rewrite_duration_phrase(
    raw: &str,
    existing_token: Option<&str>,
    mins: u16,
    lang: AppLang,
) -> String {
    let phrase = match (lang, mins) {
        (AppLang::Zh, 30) => "30分钟".to_string(),
        (AppLang::Zh, 45) => "45分钟".to_string(),
        (AppLang::Zh, 60) => "1小时".to_string(),
        (AppLang::Zh, 90) => "1.5小时".to_string(),
        (AppLang::Zh, 120) => "2小时".to_string(),
        (AppLang::Zh, m) => format!("{m}分钟"),
        (AppLang::Ja, 30) => "30分".to_string(),
        (AppLang::Ja, 45) => "45分".to_string(),
        (AppLang::Ja, 60) => "1時間".to_string(),
        (AppLang::Ja, 90) => "1.5時間".to_string(),
        (AppLang::Ja, 120) => "2時間".to_string(),
        (AppLang::Ja, m) => format!("{m}分"),
    };

    let out = if let Some(tok) = existing_token.filter(|t| !t.is_empty()) {
        if let Some(pos) = raw.find(tok) {
            let mut s = raw.to_string();
            s.replace_range(pos..pos + tok.len(), &phrase);
            s
        } else {
            format!("{} {phrase}", raw.trim_end())
        }
    } else {
        let trimmed = raw.trim_end();
        if trimmed.is_empty() {
            phrase
        } else {
            format!("{trimmed} {phrase}")
        }
    };
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

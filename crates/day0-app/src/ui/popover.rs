use chrono::{Datelike, Duration};
use gpui::{
    Bounds, Context, CursorStyle, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, PathBuilder, Pixels, ScrollDelta, ScrollEvent,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::FluentBuilder, px,
    relative,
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

use day0_core::model::{
    CalendarColor, MAX_DAY_END_MINS, PrepKind, Recurrence, UiTheme, format_duration_short,
    weekday_short,
};

use crate::assets::{EVENT_ICON_CATALOG, prep_kind_icon, resolve_event_icon};
use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, RulerDrag};
use crate::ui::editor::EventDraft;
use crate::ui::glass::{
    glass_panel_shadows, render_glass_ambient_layer, render_glass_top_rim,
};
use crate::ui::i18n::UiText;
use crate::ui::motion::{
    SPRING_CONTROL, SPRING_OVER, SPRING_REEL, card_nudge_y, cascade_in, estimate_pill_width,
    smoothstep,
};

const POPOVER_W: f32 = 368.0;
const POPOVER_EST_H: f32 = 430.0;

fn format_time_padded(mins: u16) -> String {
    let clamped = mins.min(MAX_DAY_END_MINS);
    if clamped <= 24 * 60 {
        format!("{:02}:{:02}", clamped / 60, clamped % 60)
    } else {
        let over = clamped - 24 * 60;
        format!("+{:02}:{:02}", over / 60, over % 60)
    }
}

fn scroll_step_sign(ev: &ScrollEvent) -> i32 {
    let dy = match ev.delta {
        ScrollDelta::Lines(p) => p.y,
        ScrollDelta::Pixels(p) => f32::from(p.y),
    };
    if dy > 0.05 {
        -1
    } else if dy < -0.05 {
        1
    } else {
        0
    }
}

/// 计算机械刻度尺当前可视分钟范围 `[min_m, max_m]`（保持固定 210m 宽视野，超长时长平滑右移）。
fn ruler_window_mins(current_dur: f32) -> (f32, f32) {
    let max_m = (current_dur + 75.0).max(210.0);
    let min_m = (max_m - 210.0).max(0.0);
    (min_m, max_m)
}

/// 120fps 纯矢量机械刻度尺时长拨盘（展开态独占空间，与收起态标签彻底错峰，零重叠）。
fn paint_duration_ruler(
    bounds: Bounds<Pixels>,
    needle_dur: f32,
    alpha: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    if alpha <= 0.02 {
        return;
    }
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w < 24.0 || h < 14.0 {
        return;
    }

    let (min_m, max_m) = ruler_window_mins(needle_dur);
    let span = (max_m - min_m).max(1.0);
    let first_tick = ((min_m / 5.0).ceil() as i32) * 5;
    let last_tick = ((max_m / 5.0).floor() as i32) * 5;
    let pad_x = 14.0_f32;
    let usable_w = (w - pad_x * 2.0).max(1.0);
    // 刻度主体放在下半区，顶部 14px 干净留给 `30m / 1h / 1.5h / 2h / 3h` 标尺数字
    let cy = oy + 16.0 + (h - 22.0) * 0.5;

    let lit_col: Hsla = if dark {
        pal.text_primary.alpha(0.86 * alpha)
    } else {
        pal.text_primary.alpha(0.78 * alpha)
    };
    let dim_col: Hsla = if dark {
        pal.text_muted.alpha(0.32 * alpha)
    } else {
        pal.text_muted.alpha(0.28 * alpha)
    };
    let needle_col = pal.today_badge_bg;

    let mut m = first_tick;
    while m <= last_tick {
        let ratio = (m as f32 - min_m) / span;
        let x = ox + pad_x + ratio * usable_w;
        let edge_fade = (ratio / 0.08).min((1.0 - ratio) / 0.08).clamp(0.0, 1.0);
        if edge_fade >= 0.04 {
            let is_major = m % 30 == 0;
            let is_quarter = m % 15 == 0;
            let tick_h = if is_major {
                18.0
            } else if is_quarter {
                13.0
            } else {
                9.0
            };
            let tick_w = if is_major { 1.4 } else { 1.0 };
            let col = if m as f32 <= needle_dur + 0.5 {
                lit_col.alpha(lit_col.a * edge_fade)
            } else {
                dim_col.alpha(dim_col.a * edge_fade)
            };

            let mut line = PathBuilder::stroke(px(tick_w));
            line.move_to(point(px(x), px(cy - tick_h * 0.5)));
            line.line_to(point(px(x), px(cy + tick_h * 0.5)));
            if let Ok(path) = line.build() {
                window.paint_path(path, col);
            }
        }
        m += 5;
    }

    // 丝滑弹簧跟随的珊瑚橙指针与底部小三角游标
    let needle_ratio = ((needle_dur - min_m) / span).clamp(0.0, 1.0);
    let needle_x = ox + pad_x + needle_ratio * usable_w;
    let mut needle = PathBuilder::stroke(px(2.2));
    needle.move_to(point(px(needle_x), px(cy - 10.5)));
    needle.line_to(point(px(needle_x), px(cy + 10.5)));
    if let Ok(path) = needle.build() {
        window.paint_path(path, needle_col.alpha(alpha));
    }

    let tri_y = oy + h - 3.0;
    let tri_sz = 3.8;
    let mut tri = PathBuilder::fill();
    tri.move_to(point(px(needle_x), px(tri_y - tri_sz)));
    tri.line_to(point(px(needle_x + tri_sz), px(tri_y)));
    tri.line_to(point(px(needle_x - tri_sz), px(tri_y)));
    tri.close();
    if let Ok(path) = tri.build() {
        window.paint_path(path, needle_col.alpha(alpha));
    }
}

impl Day0App {
    /// Calico 质感轻浮层编辑卡：复刻统一弹簧曲线（SPRING_CONTROL / SPRING_REEL / SPRING_OVER）、
    /// 无边框大字标题、基线对齐双列大时间、滑动预设胶囊、零重叠展开式机械刻度尺。
    pub(crate) fn render_event_popover(
        &self,
        draft: &EventDraft,
        pop_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let glass_tokens = is_glass.then(|| pal.glass(dark));
        let reduce = cx.reduce_motion();
        let is_edit = draft.id.is_some();
        let all_day = draft.all_day;
        let selected_color = draft.color;
        let selected_rec = draft.recurrence;
        let is_secondary = draft.secondary;
        let draft_prep_mins = if all_day { 0 } else { draft.prep_mins };
        let draft_prep_kind = if draft_prep_mins == 0 {
            PrepKind::None
        } else {
            draft.prep_kind.or_default_prep()
        };
        let draft_card_style = self.prefs.card_style.resolve_for(draft.solid_accent);
        let cc_sel = pal.card_styled(selected_color, dark, draft_card_style);
        let duration = draft.duration_mins();
        let scrubbing = self.ruler_drag.is_some();
        let ruler_active = scrubbing || self.ruler_expanded;
        let time_picker_mode = if all_day { 0 } else { self.popover_time_picker };
        let time_picker_open = matches!(time_picker_mode, 1 | 2);
        let icon_picker_open = self.popover_icon_picker;
        let live_title = self.draft_title_input.read(cx).value().to_string();
        let resolved_icon = resolve_event_icon(draft.icon.as_deref(), &live_title);
        let solid_style = draft_card_style == day0_core::model::CardStyle::Solid;

        // 驱动级联入场与触感微回弹（仅动画活跃期内请求帧，静止零开销）
        let open_elapsed = self.popover_opened_at.map(|t| t.elapsed().as_secs_f32());
        let nudge_elapsed = self.popover_nudge_at.map(|t| t.elapsed().as_secs_f32());
        if !reduce
            && (open_elapsed.is_some_and(|e| e < 0.55) || nudge_elapsed.is_some_and(|e| e < 0.72))
        {
            window.request_animation_frame();
        }

        // 复用与快捷设置气泡一致的 SPRING_REEL (380ms) / SPRING_CONTROL (320ms) / SPRING_OVER (220ms)
        let ruler_t = spring(
            "day0-ruler-dial",
            if ruler_active { 1.0_f32 } else { 0.0_f32 },
            SPRING_REEL,
            window,
            cx,
        );
        let needle_dur = spring(
            "day0-ruler-needle",
            duration as f32,
            SPRING_OVER,
            window,
            cx,
        );

        let preset_slot: Option<usize> = if all_day {
            Some(3)
        } else {
            match duration {
                15 => Some(0),
                30 => Some(1),
                60 => Some(2),
                _ => None,
            }
        };
        let preset_target = preset_slot.unwrap_or(2) as f32;
        let preset_slide = spring("day0-ed-preset-slide", preset_target, SPRING_CONTROL, window, cx);
        let preset_vis = spring(
            "day0-ed-preset-vis",
            if preset_slot.is_some() { 1.0_f32 } else { 0.0_f32 },
            SPRING_OVER,
            window,
            cx,
        );

        let rec_idx = Recurrence::ALL
            .iter()
            .position(|&r| r == selected_rec)
            .unwrap_or(0);
        let rec_slide = spring("day0-ed-rec-slide", rec_idx as f32, SPRING_CONTROL, window, cx);

        // 抽屉展开统一采用临界阻尼 SPRING_CONTROL（零过冲抖动）+ 固定内高裁切，彻底消除整卡与文字抽搐
        let time_picker_t = spring(
            "day0-ed-time-picker",
            if time_picker_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let icon_picker_t = spring(
            "day0-ed-icon-picker",
            if icon_picker_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let ed_dur_text = format_duration_short(duration);
        let ed_dur_target_w = estimate_pill_width(&ed_dur_text, 10.5, 8.0);
        let ed_dur_pill_w = if reduce {
            ed_dur_target_w
        } else {
            spring("day0-ed-dur-w", ed_dur_target_w, SPRING_CONTROL, window, cx).max(28.0)
        };
        let start_hero_color = if time_picker_mode == 1 {
            pal.today_badge_bg
        } else {
            pal.text_primary
        };
        let end_hero_color = if ruler_active || time_picker_mode == 2 {
            pal.today_badge_bg
        } else {
            pal.text_primary
        };
        let start_hero_el = self.numeric_rolls.render(
            "ed-start",
            &format_time_padded(draft.start_min),
            draft.start_min as i32,
            24.0,
            29.0,
            FontWeight::BOLD,
            start_hero_color,
            reduce,
            window,
        );
        let end_hero_el = self.numeric_rolls.render(
            "ed-end",
            &format_time_padded(draft.end_min),
            draft.end_min as i32,
            24.0,
            29.0,
            FontWeight::BOLD,
            end_hero_color,
            reduce,
            window,
        );
        let ed_dur_pill_el = self.numeric_rolls.render(
            "ed-dur-pill",
            &ed_dur_text,
            duration as i32,
            10.5,
            15.0,
            FontWeight::SEMIBOLD,
            pal.today_badge_bg,
            reduce,
            window,
        );
        let ed_dur_row_el = self.numeric_rolls.render(
            "ed-dur-row",
            &ed_dur_text,
            duration as i32,
            12.0,
            16.0,
            FontWeight::SEMIBOLD,
            pal.text_primary,
            reduce,
            window,
        );

        let win_size = window.viewport_size();
        let win_w = f32::from(win_size.width).max(600.0);
        let win_h = f32::from(win_size.height).max(460.0);
        let pt_height_t = if reduce {
            if time_picker_open { 1.0 } else { 0.0 }
        } else {
            time_picker_t.clamp(0.0, 1.0)
        };
        let ip_height_t = if reduce {
            if icon_picker_open { 1.0 } else { 0.0 }
        } else {
            icon_picker_t.clamp(0.0, 1.0)
        };
        let rt_height_t = if reduce {
            if ruler_active { 1.0 } else { 0.0 }
        } else {
            ruler_t.clamp(0.0, 1.0)
        };
        let day_end_h = self.prefs.clamped_day_end_hour() as u16;
        let day_end_mins = self.prefs.day_end_mins();
        let has_late_picker_row = matches!(time_picker_mode, 2 | 3) && day_end_h > 24;
        let picker_outer_h = if has_late_picker_row { 193.0_f32 } else { 164.0_f32 };
        let picker_inner_h = if has_late_picker_row { 185.0_f32 } else { 156.0_f32 };
        let prep_extra_h = if !all_day && draft_prep_mins > 0 {
            28.0
        } else {
            0.0
        };
        let dynamic_est_h = POPOVER_EST_H
            + picker_outer_h * pt_height_t
            + 164.0 * ip_height_t
            + 18.0 * rt_height_t
            + prep_extra_h;
        let card_max_h = (win_h - 68.0).max(320.0);
        let body_max_h = (card_max_h - 72.0).max(240.0);
        let clamped_est_h = dynamic_est_h.min(card_max_h);

        let is_open = self.draft.is_some();
        let (left, top) = match draft.anchor {
            Some(pt) => {
                let ax = f32::from(pt.x);
                let ay = f32::from(pt.y);
                let prefer_right = ax + 24.0 + POPOVER_W <= win_w - 14.0;
                let raw_x = if prefer_right {
                    ax + 24.0
                } else {
                    ax - POPOVER_W - 24.0
                };
                let x = raw_x.clamp(14.0, (win_w - POPOVER_W - 14.0).max(14.0));
                let y = (ay - 48.0).clamp(52.0, (win_h - clamped_est_h - 14.0).max(52.0));
                (x, y)
            }
            None => (
                ((win_w - POPOVER_W) * 0.5).max(14.0),
                ((win_h - clamped_est_h) * 0.40).max(48.0),
            ),
        };

        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - pop_t.clamp(0.0, 1.0)) * 10.0
        };
        let nudge_y = card_nudge_y(nudge_elapsed, 0.55, reduce);
        let card_opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.82, pop_t.clamp(0.0, 1.0))
        };
        let pill_surface = if dark {
            gpui::white().alpha(0.06)
        } else {
            pal.bg_pill
        };

        let (c0_y, c0_o) = cascade_in(open_elapsed, 0, 0.028, 6.0, reduce);
        let (c1_y, c1_o) = cascade_in(open_elapsed, 1, 0.028, 6.0, reduce);
        let (c2_y, c2_o) = cascade_in(open_elapsed, 2, 0.028, 6.0, reduce);
        let (c3_y, c3_o) = cascade_in(open_elapsed, 3, 0.028, 6.0, reduce);
        let (c4_y, c4_o) = cascade_in(open_elapsed, 4, 0.028, 6.0, reduce);

        let rt = if reduce {
            if ruler_active { 1.0 } else { 0.0 }
        } else {
            ruler_t.clamp(0.0, 1.0)
        };
        // 严格错峰交叉淡变：收起态标签 (0..0.38 淡出) 与 展开态刻度尺 (0.28..1.0 淡入) 永不重叠
        let label_alpha = (1.0 - rt * 2.6).clamp(0.0, 1.0);
        let dial_alpha = ((rt - 0.24) / 0.76).clamp(0.0, 1.0);

        let (min_m, max_m) = ruler_window_mins(needle_dur);
        let span_m = (max_m - min_m).max(1.0);
        let scale_marks: Vec<(f32, &'static str)> = [
            (30.0, "30m"),
            (60.0, "1h"),
            (90.0, "1.5h"),
            (120.0, "2h"),
            (150.0, "2.5h"),
            (180.0, "3h"),
            (240.0, "4h"),
            (300.0, "5h"),
            (360.0, "6h"),
        ]
        .into_iter()
        .filter(|(m, _)| *m >= min_m + 14.0 && *m <= max_m - 14.0)
        .map(|(m, lbl)| ((m - min_m) / span_m, lbl))
        .collect();

        div()
            .id("popover-backdrop")
            .absolute()
            .inset_0()
            .when(scrubbing, |el| el.cursor(CursorStyle::ResizeLeftRight))
            .bg(if draft.anchor.is_some() {
                gpui::transparent_black()
            } else {
                gpui::black().alpha(if dark {
                    0.34 * card_opacity
                } else {
                    0.12 * card_opacity
                })
            })
            .when(is_open, |el| {
                el.occlude()
                    .on_mouse_move(cx.listener(Self::on_ruler_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_ruler_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_ruler_mouse_up))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_draft(window, cx);
                        }),
                    )
            })
            .child(
                v_flex()
                    .id("editor-card")
                    .absolute()
                    .left(px(left))
                    .top(px(top + slide_y + nudge_y))
                    .w(px(POPOVER_W))
                    .max_h(px(card_max_h))
                    .p_4()
                    .rounded(px(18.0))
                    .when_some(glass_tokens, |el, g| {
                        el.bg(g.popover_bg)
                            .border_1()
                            .border_color(g.border)
                            .shadow(glass_panel_shadows(&g))
                    })
                    .when(glass_tokens.is_none(), |el| {
                        el.bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .shadow_xl()
                    })
                    .opacity(card_opacity)
                    .when(scrubbing, |el| el.cursor(CursorStyle::ResizeLeftRight))
                    .gap_3()
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_move(cx.listener(Self::on_ruler_mouse_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_ruler_mouse_up))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(|_, _, cx| cx.stop_propagation())
                    })
                    .when_some(glass_tokens, |el, g| {
                        let blobs = self.glass_blobs.borrow();
                        el.child(render_glass_ambient_layer(
                            left,
                            top + slide_y + nudge_y,
                            POPOVER_W,
                            clamped_est_h,
                            18.0,
                            40.0,
                            if dark { 0.30 } else { 0.36 },
                            &blobs,
                            reduce,
                        ))
                        .child(render_glass_top_rim(12.0, g.rim_light))
                    })
                    // ─── 1. 极简顶栏：左上圆形 ×（编辑态附红垃圾桶）/ 右上珊瑚橙 ↑ 确认 ───
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .id("close-editor")
                                            .w(px(28.0))
                                            .h(px(28.0))
                                            .rounded(px(999.0))
                                            .bg(pill_surface)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(is_open, |el| {
                                                el.cursor_pointer()
                                                    .hover(|s| s.bg(pal.bg_hover))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.close_draft(window, cx);
                                                    }))
                                            })
                                            .child(
                                                Icon::new(IconName::X)
                                                    .size(px(14.0))
                                                    .text_color(pal.text_secondary),
                                            ),
                                    )
                                    .when(is_edit, |el| {
                                        el.child(
                                            div()
                                                .id("ed-delete")
                                                .w(px(28.0))
                                                .h(px(28.0))
                                                .rounded(px(999.0))
                                                .bg(pill_surface)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(is_open, |e| {
                                                    e.cursor_pointer()
                                                        .hover(|s| s.bg(pal.now_red.alpha(0.14)))
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.delete_draft(window, cx);
                                                            },
                                                        ))
                                                })
                                                .child(
                                                    Icon::new(IconName::Trash)
                                                        .size(px(13.0))
                                                        .text_color(pal.now_red),
                                                ),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("ed-save")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(999.0))
                                    .bg(pal.today_badge_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .shadow_xs()
                                    .when(is_open, |el| {
                                        el.cursor_pointer()
                                            .hover(|s| s.bg(pal.today_badge_bg.alpha(0.88)))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_draft(window, cx);
                                            }))
                                    })
                                    .child(
                                        Icon::new(IconName::ArrowUp)
                                            .size(px(14.0))
                                            .text_color(gpui::white()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("editor-body-scroll")
                            .w_full()
                            .max_h(px(body_max_h))
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap_3()
                                    .pb(px(1.0))
                    // ─── 2. 内联图标徽标 + 标题直输（贴合行内表情/图标输入感）+ 零抽搐图标选择器 ───
                    .child(
                        v_flex()
                            .relative()
                            .top(px(c0_y))
                            .opacity(c0_o)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .pb_2()
                                    .border_b_1()
                                    .border_color(pal.grid_line)
                                    .child({
                                        let has_icon = resolved_icon.is_some();
                                        let chip_bg = if has_icon {
                                            cc_sel.bg
                                        } else if solid_style {
                                            cc_sel.bg.alpha(if dark { 0.28 } else { 0.34 })
                                        } else {
                                            cc_sel.bg.alpha(if dark { 0.55 } else { 0.72 })
                                        };
                                        let chip_hover_bg = if has_icon {
                                            cc_sel.bg
                                        } else if solid_style {
                                            cc_sel.bg.alpha(if dark { 0.52 } else { 0.62 })
                                        } else {
                                            cc_sel.bg_hover
                                        };
                                        div()
                                            .id("ed-icon-trigger")
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(6.5))
                                            .flex_shrink_0()
                                            .bg(chip_bg)
                                            .border_1()
                                            .border_color(if icon_picker_open {
                                                pal.today_badge_bg.alpha(0.75)
                                            } else if !has_icon && !solid_style {
                                                cc_sel.border.alpha(0.55)
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(is_open, |el| {
                                                el.cursor_pointer()
                                                    .hover(move |s| {
                                                        if icon_picker_open {
                                                            s
                                                        } else {
                                                            s.bg(chip_hover_bg)
                                                        }
                                                    })
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.popover_icon_picker =
                                                            !this.popover_icon_picker;
                                                        if this.popover_icon_picker {
                                                            this.ruler_expanded = false;
                                                            if this.popover_time_picker == 2 {
                                                                this.popover_time_picker = 3;
                                                            } else if this.popover_time_picker == 1
                                                            {
                                                                this.popover_time_picker = 0;
                                                            }
                                                        }
                                                        cx.notify();
                                                    }))
                                            })
                                            .child(match resolved_icon {
                                                Some(ic) => Icon::new(ic)
                                                    .size(px(13.5))
                                                    .text_color(if solid_style {
                                                        cc_sel.title
                                                    } else {
                                                        cc_sel.bar
                                                    }),
                                                None => Icon::new(IconName::Palette)
                                                    .size(px(12.5))
                                                    .text_color(if draft.icon.as_deref() == Some("") {
                                                        pal.text_muted.alpha(0.7)
                                                    } else if solid_style {
                                                        cc_sel.title.alpha(0.68)
                                                    } else {
                                                        cc_sel.bar.alpha(0.75)
                                                    }),
                                            })
                                    })
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.draft_title_input)
                                                .appearance(false)
                                                .large()
                                                .px_0()
                                                .py_0()
                                                .h(px(30.0)),
                                        ),
                                    ),
                            )
                            // 固定内高裁切抽屉（外框裁切高度 0..164px，内部 156px 网格纹丝不动，彻底零抽搐）
                            .when(ip_height_t > 0.003, |col| {
                                let icon_is_auto = draft.icon.is_none();
                                let icon_is_none = draft.icon.as_deref() == Some("");
                                let selected_key = draft.icon.as_deref();
                                let inner_opacity = smoothstep(0.0, 0.58, ip_height_t);
                                let inner_slide_y = (ip_height_t - 1.0) * 8.0;
                                col.child(
                                    div()
                                        .w_full()
                                        .h(px(164.0 * ip_height_t))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .relative()
                                                .top(px(inner_slide_y))
                                                .w_full()
                                                .h(px(164.0))
                                                .pt(px(8.0))
                                                .opacity(inner_opacity)
                                                .child(
                                                    v_flex()
                                                        .w_full()
                                                        .h(px(156.0))
                                                        .p_2()
                                                        .rounded(px(12.0))
                                                        .bg(pill_surface)
                                                        .border_1()
                                                        .border_color(pal.border.alpha(0.75))
                                                        .gap_1()
                                                        // 顶部：自动匹配 / 隐藏图标
                                                        .child(
                                                            h_flex()
                                                                .w_full()
                                                                .h(px(24.0))
                                                                .gap_1()
                                                                .child(
                                                                    h_flex()
                                                                        .id("ed-ic-auto")
                                                                        .flex_1()
                                                                        .h_full()
                                                                        .rounded(px(7.0))
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .gap_1()
                                                                        .bg(if icon_is_auto {
                                                                            pal.today_badge_bg
                                                                        } else {
                                                                            pal.bg_elevated
                                                                        })
                                                                        .text_size(px(11.0))
                                                                        .font_semibold()
                                                                        .text_color(if icon_is_auto {
                                                                            gpui::white().into()
                                                                        } else {
                                                                            pal.text_secondary
                                                                        })
                                                                        .when(is_open, |el| {
                                                                            el.cursor_pointer()
                                                                                .when(!icon_is_auto, |e| {
                                                                                    e.hover(|s| {
                                                                                        s.bg(pal.bg_hover)
                                                                                    })
                                                                                })
                                                                                .on_click(cx.listener(
                                                                                    |this, _, _, cx| {
                                                                                        if let Some(d) =
                                                                                            &mut this.draft
                                                                                        {
                                                                                            d.icon = None;
                                                                                            cx.notify();
                                                                                        }
                                                                                    },
                                                                                ))
                                                                        })
                                                                        .child(
                                                                            Icon::new(
                                                                                IconName::Palette,
                                                                            )
                                                                            .size(px(11.5)),
                                                                        )
                                                                        .child(txt.icon_auto),
                                                                )
                                                                .child(
                                                                    h_flex()
                                                                        .id("ed-ic-none")
                                                                        .flex_1()
                                                                        .h_full()
                                                                        .rounded(px(7.0))
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .gap_1()
                                                                        .bg(if icon_is_none {
                                                                            pal.today_badge_bg
                                                                        } else {
                                                                            pal.bg_elevated
                                                                        })
                                                                        .text_size(px(11.0))
                                                                        .font_semibold()
                                                                        .text_color(if icon_is_none {
                                                                            gpui::white().into()
                                                                        } else {
                                                                            pal.text_secondary
                                                                        })
                                                                        .when(is_open, |el| {
                                                                            el.cursor_pointer()
                                                                                .when(!icon_is_none, |e| {
                                                                                    e.hover(|s| {
                                                                                        s.bg(pal.bg_hover)
                                                                                    })
                                                                                })
                                                                                .on_click(cx.listener(
                                                                                    |this, _, _, cx| {
                                                                                        if let Some(d) =
                                                                                            &mut this.draft
                                                                                        {
                                                                                            d.icon = Some(
                                                                                                String::new(),
                                                                                            );
                                                                                            cx.notify();
                                                                                        }
                                                                                    },
                                                                                ))
                                                                        })
                                                                        .child(
                                                                            Icon::new(IconName::X)
                                                                                .size(px(11.5)),
                                                                        )
                                                                        .child(txt.icon_none),
                                                                ),
                                                        )
                                                        // 6×4 精选图标直选矩阵（每行固定 25px 绝不挤压跳动）
                                                        .children({
                                                            let mut rows = Vec::with_capacity(4);
                                                            for row in 0..4 {
                                                                let mut cells =
                                                                    Vec::with_capacity(6);
                                                                for col_i in 0..6 {
                                                                    let idx = row * 6 + col_i;
                                                                    let (key, ic) =
                                                                        EVENT_ICON_CATALOG[idx];
                                                                    let sel =
                                                                        selected_key == Some(key)
                                                                            || (icon_is_auto
                                                                                && resolved_icon
                                                                                    == Some(ic));
                                                                    cells.push(
                                                                        div()
                                                                            .id(("ed-ic-cell", idx))
                                                                            .flex_1()
                                                                            .h_full()
                                                                            .rounded(px(7.0))
                                                                            .bg(if sel {
                                                                                pal.today_badge_bg
                                                                            } else {
                                                                                gpui::transparent_black()
                                                                            })
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .when(is_open, |el| {
                                                                                el.cursor_pointer()
                                                                                    .when(!sel, |e| {
                                                                                        e.hover(|s| {
                                                                                            s.bg(
                                                                                                pal.bg_elevated,
                                                                                            )
                                                                                        })
                                                                                    })
                                                                                    .on_click(cx.listener(
                                                                                        move |this,
                                                                                              _,
                                                                                              _,
                                                                                              cx| {
                                                                                            if let Some(d) =
                                                                                                &mut this
                                                                                                    .draft
                                                                                            {
                                                                                                d.icon =
                                                                                                    Some(
                                                                                                        key.to_string(),
                                                                                                    );
                                                                                                cx.notify();
                                                                                            }
                                                                                        },
                                                                                    ))
                                                                            })
                                                                            .child(
                                                                                Icon::new(ic)
                                                                                    .size(px(14.5))
                                                                                    .text_color(
                                                                                        if sel {
                                                                                            gpui::white()
                                                                                        } else {
                                                                                            pal.text_primary
                                                                                        },
                                                                                    ),
                                                                            ),
                                                                    );
                                                                }
                                                                rows.push(
                                                                    h_flex()
                                                                        .w_full()
                                                                        .h(px(25.0))
                                                                        .gap_1()
                                                                        .children(cells),
                                                                );
                                                            }
                                                            rows
                                                        }),
                                                ),
                                        ),
                                )
                            }),
                    )
                    // ─── 3. 基线严格对齐的 Calico 双列大号时间（点击展开内联时间选择器 + 滚轮微调） ───
                    .when(!all_day, |el| {
                        let date_text = format!(
                            "{}/{} {}",
                            draft.start_date.month(),
                            draft.start_date.day(),
                            weekday_short(draft.start_date, lang)
                        );
                        let end_display_date = if draft.end_min > 24 * 60 {
                            draft.start_date + Duration::days(1)
                        } else {
                            draft.start_date
                        };
                        let end_date_text = format!(
                            "{}/{} {}",
                            end_display_date.month(),
                            end_display_date.day(),
                            weekday_short(end_display_date, lang)
                        );
                        let start_active = time_picker_mode == 1;
                        let end_active = time_picker_mode == 2;
                        let picker_is_end = matches!(time_picker_mode, 2 | 3);
                        let pt_val = pt_height_t;
                        let active_mins = if picker_is_end {
                            draft.end_min
                        } else {
                            draft.start_min
                        };
                        let active_hour = active_mins / 60;
                        let active_rem_min = active_mins % 60;
                        let min_allowed_hour = if picker_is_end {
                            (draft.start_min + 15) / 60
                        } else {
                            0
                        };
                        let end_base_hour = (draft.end_min / 60).min(day_end_h);

                        el.child(
                            v_flex()
                                .relative()
                                .top(px(c1_y))
                                .opacity(c1_o)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .px_0p5()
                                        // 开始列（点击展开开始时间选择器 + 滚轮微调）
                                        .child(
                                            v_flex()
                                                .id("ed-start-hero")
                                                .flex_1()
                                                .px_2()
                                                .py_1p5()
                                                .rounded(px(12.0))
                                                .bg(if start_active {
                                                    pal.today_badge_bg.alpha(0.10)
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .border_1()
                                                .border_color(if start_active {
                                                    pal.today_badge_bg.alpha(0.45)
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(is_open, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| {
                                                            if start_active {
                                                                s
                                                            } else {
                                                                s.bg(pill_surface)
                                                            }
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.popover_time_picker =
                                                                if this.popover_time_picker == 1 {
                                                                    0
                                                                } else {
                                                                    1
                                                                };
                                                            this.popover_icon_picker = false;
                                                            this.ruler_expanded = false;
                                                            cx.notify();
                                                        }))
                                                        .on_scroll(cx.listener(
                                                            |this, ev: &ScrollEvent, _, cx| {
                                                                let sign = scroll_step_sign(ev);
                                                                if sign != 0 {
                                                                    let step = if ev.modifiers.alt {
                                                                        5
                                                                    } else {
                                                                        15
                                                                    };
                                                                    if let Some(d) = &mut this.draft
                                                                    {
                                                                        let lim =
                                                                            this.prefs.day_end_mins();
                                                                        d.shift_start_min(
                                                                            sign * step,
                                                                            lim,
                                                                        );
                                                                        cx.notify();
                                                                    }
                                                                }
                                                            },
                                                        ))
                                                })
                                                .child(
                                                    h_flex()
                                                        .h(px(22.0))
                                                        .items_center()
                                                        .gap_0p5()
                                                        .when(is_open, |el| {
                                                            el.on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| cx.stop_propagation(),
                                                            )
                                                        })
                                                        .child(
                                                            Button::new("ed-day-prev")
                                                                .ghost()
                                                                .xsmall()
                                                                .icon(IconName::ChevronLeft)
                                                                .when(is_open, |b| {
                                                                    b.on_click(cx.listener(
                                                                        |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                d.shift_date(-1);
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(pal.text_secondary)
                                                                .child(date_text.clone()),
                                                        )
                                                        .child(
                                                            Button::new("ed-day-next")
                                                                .ghost()
                                                                .xsmall()
                                                                .icon(IconName::ChevronRight)
                                                                .when(is_open, |b| {
                                                                    b.on_click(cx.listener(
                                                                        |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                d.shift_date(1);
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .mt(px(2.0))
                                                        .pl(px(4.0))
                                                        .child(start_hero_el),
                                                ),
                                        )
                                        .child(
                                            Icon::new(IconName::ChevronRight)
                                                .size(px(14.0))
                                                .text_color(pal.text_muted),
                                        )
                                        // 结束列（点击展开结束时间选择器 + 滚轮微调；拉刻度尺时切换为实时时长胶囊）
                                        .child(
                                            v_flex()
                                                .id("ed-end-hero")
                                                .flex_1()
                                                .items_end()
                                                .px_2p5()
                                                .py_1p5()
                                                .rounded(px(12.0))
                                                .bg(if end_active {
                                                    pal.today_badge_bg.alpha(0.10)
                                                } else if ruler_active {
                                                    pal.today_badge_bg.alpha(0.08 * rt)
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .border_1()
                                                .border_color(if end_active {
                                                    pal.today_badge_bg.alpha(0.45)
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .when(is_open, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| {
                                                            if end_active {
                                                                s
                                                            } else {
                                                                s.bg(pill_surface)
                                                            }
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.popover_time_picker =
                                                                if this.popover_time_picker == 2 {
                                                                    3
                                                                } else {
                                                                    2
                                                                };
                                                            this.popover_icon_picker = false;
                                                            this.ruler_expanded = false;
                                                            cx.notify();
                                                        }))
                                                        .on_scroll(cx.listener(
                                                            |this, ev: &ScrollEvent, _, cx| {
                                                                let sign = scroll_step_sign(ev);
                                                                if sign != 0 {
                                                                    let step = if ev.modifiers.alt {
                                                                        5
                                                                    } else {
                                                                        15
                                                                    };
                                                                    if let Some(d) = &mut this.draft
                                                                    {
                                                                        let lim =
                                                                            this.prefs.day_end_mins();
                                                                        d.shift_end_min(
                                                                            sign * step,
                                                                            lim,
                                                                        );
                                                                        cx.notify();
                                                                    }
                                                                }
                                                            },
                                                        ))
                                                })
                                                .child(
                                                    h_flex()
                                                        .h(px(22.0))
                                                        .items_center()
                                                        .justify_end()
                                                        .child(if ruler_active || end_active {
                                                            div()
                                                                .w(px(ed_dur_pill_w))
                                                                .h(px(19.0))
                                                                .rounded(px(999.0))
                                                                .bg(pal.today_badge_bg.alpha(0.16))
                                                                .overflow_hidden()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(ed_dur_pill_el)
                                                        } else {
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(if draft.end_min > 24 * 60 {
                                                                    pal.today_badge_bg
                                                                } else {
                                                                    pal.text_muted
                                                                })
                                                                .child(end_date_text)
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .mt(px(2.0))
                                                        .child(end_hero_el),
                                                ),
                                        ),
                                )
                                // 点击开始/结束时间原地平滑展开的内联时刻盘：
                                // 外框纯裁切高度（0..164px），内部保持固定 156px（每行固定 25px），彻底消除展开/收缩时的文字与整卡抽搐
                                .when(pt_val > 0.003, |col| {
                                    let inner_opacity = smoothstep(0.0, 0.58, pt_val);
                                    let inner_slide_y = (pt_val - 1.0) * 8.0;
                                    col.child(
                                        div()
                                            .w_full()
                                            .h(px(picker_outer_h * pt_val))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .relative()
                                                    .top(px(inner_slide_y))
                                                    .w_full()
                                                    .h(px(picker_outer_h))
                                                    .pt(px(8.0))
                                                    .opacity(inner_opacity)
                                                    .child(
                                                        v_flex()
                                                            .w_full()
                                                            .h(px(picker_inner_h))
                                                            .p_2()
                                                            .rounded(px(12.0))
                                                            .bg(pill_surface)
                                                            .border_1()
                                                            .border_color(pal.border.alpha(0.75))
                                                            .gap_1()
                                                            // 顶部：-15m / :00 :15 :30 :45 / +15m
                                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .h(px(24.0))
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .id("ed-tp-minus")
                                                            .w(px(40.0))
                                                            .h_full()
                                                            .rounded(px(7.0))
                                                            .bg(pal.bg_elevated)
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_size(px(10.5))
                                                            .font_semibold()
                                                            .text_color(pal.text_secondary)
                                                            .when(is_open, |el| {
                                                                el.cursor_pointer()
                                                                    .hover(|s| s.bg(pal.bg_hover))
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            let lim = this
                                                                                .prefs
                                                                                .day_end_mins();
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                if picker_is_end {
                                                                                    d.shift_end_min(
                                                                                        -15, lim,
                                                                                    );
                                                                                } else {
                                                                                    d.shift_start_min(
                                                                                        -15, lim,
                                                                                    );
                                                                                }
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                            })
                                                            .child("-15m"),
                                                    )
                                                    .children(
                                                        [0_u16, 15, 30, 45].into_iter().map(|m| {
                                                            let sel = active_mins <= day_end_mins
                                                                && active_rem_min == m
                                                                && !(active_mins == day_end_mins && m > 0);
                                                            let disabled = picker_is_end
                                                                && ((end_base_hour * 60 + m)
                                                                    < draft.start_min + 15
                                                                    || (end_base_hour * 60 + m)
                                                                        > day_end_mins);
                                                            div()
                                                                .id(("ed-tp-min", m as usize))
                                                                .flex_1()
                                                                .h_full()
                                                                .rounded(px(7.0))
                                                                .bg(if sel {
                                                                    pal.today_badge_bg
                                                                } else {
                                                                    pal.bg_elevated
                                                                })
                                                                .when(is_open && !sel && !disabled, |el| {
                                                                    el.hover(|s| {
                                                                        s.bg(pal.bg_hover)
                                                                    })
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .when(is_open && !disabled, |el| {
                                                                    el.cursor_pointer()
                                                                })
                                                                .opacity(if disabled {
                                                                    0.32
                                                                } else {
                                                                    1.0
                                                                })
                                                                .text_size(px(11.0))
                                                                .font_semibold()
                                                                .text_color(if sel {
                                                                    gpui::white().into()
                                                                } else {
                                                                    pal.text_primary
                                                                })
                                                                .when(is_open && !disabled, |el| {
                                                                    el.on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            let lim = this.prefs.day_end_mins();
                                                                            let max_h = this.prefs.clamped_day_end_hour() as u16;
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                if picker_is_end {
                                                                                    let h =
                                                                                        (d.end_min
                                                                                            / 60)
                                                                                            .min(max_h);
                                                                                    let next = (h
                                                                                        * 60
                                                                                        + m)
                                                                                        .clamp(
                                                                                            d.start_min
                                                                                                + 15,
                                                                                            lim,
                                                                                        );
                                                                                    d.end_min =
                                                                                        next;
                                                                                } else {
                                                                                    let dur =
                                                                                        d.duration_mins();
                                                                                    let h =
                                                                                        (d.start_min
                                                                                            / 60)
                                                                                            .min(23);
                                                                                    let next = (h
                                                                                        * 60
                                                                                        + m)
                                                                                        .min(
                                                                                            24 * 60
                                                                                                - 15,
                                                                                        );
                                                                                    d.start_min =
                                                                                        next;
                                                                                    d.end_min =
                                                                                        (next + dur)
                                                                                            .min(lim);
                                                                                }
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                })
                                                                .child(format!(":{m:02}"))
                                                        }),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("ed-tp-plus")
                                                            .w(px(40.0))
                                                            .h_full()
                                                            .rounded(px(7.0))
                                                            .bg(pal.bg_elevated)
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_size(px(10.5))
                                                            .font_semibold()
                                                            .text_color(pal.text_secondary)
                                                            .when(is_open, |el| {
                                                                el.cursor_pointer()
                                                                    .hover(|s| s.bg(pal.bg_hover))
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            let lim = this
                                                                                .prefs
                                                                                .day_end_mins();
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                if picker_is_end {
                                                                                    d.shift_end_min(
                                                                                        15, lim,
                                                                                    );
                                                                                } else {
                                                                                    d.shift_start_min(
                                                                                        15, lim,
                                                                                    );
                                                                                }
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                            })
                                                            .child("+15m"),
                                                    ),
                                            )
                                            // 6×4 小时直选矩阵（00..23）+ 可选深夜延展行（24..=day_end_h）
                                            .children({
                                                let mut hour_rows = Vec::with_capacity(5);
                                                for row in 0_u16..4 {
                                                    let mut cells = Vec::with_capacity(6);
                                                    for col_i in 0_u16..6 {
                                                        let h = row * 6 + col_i;
                                                        let sel = active_hour == h;
                                                        let disabled =
                                                            picker_is_end && h < min_allowed_hour;
                                                        cells.push(
                                                            div()
                                                                .id(("ed-tp-hr", h as usize))
                                                                .flex_1()
                                                                .h_full()
                                                                .rounded(px(6.5))
                                                                .bg(if sel {
                                                                    pal.today_badge_bg
                                                                } else {
                                                                    gpui::transparent_black()
                                                                })
                                                                .when(is_open && !sel && !disabled, |el| {
                                                                    el.hover(|s| {
                                                                        s.bg(pal.bg_elevated)
                                                                    })
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .when(is_open && !disabled, |el| {
                                                                    el.cursor_pointer()
                                                                })
                                                                .opacity(if disabled {
                                                                    0.30
                                                                } else {
                                                                    1.0
                                                                })
                                                                .text_size(px(11.0))
                                                                .font_semibold()
                                                                .text_color(if sel {
                                                                    gpui::white().into()
                                                                } else {
                                                                    pal.text_primary
                                                                })
                                                                .when(is_open && !disabled, |el| {
                                                                    el.on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            let lim = this.prefs.day_end_mins();
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                if picker_is_end {
                                                                                    let rem =
                                                                                        d.end_min
                                                                                            % 60;
                                                                                    let next = (h
                                                                                        * 60
                                                                                        + rem)
                                                                                        .clamp(
                                                                                            d.start_min
                                                                                                + 15,
                                                                                            lim,
                                                                                        );
                                                                                    d.end_min =
                                                                                        next;
                                                                                } else {
                                                                                    let dur =
                                                                                        d.duration_mins();
                                                                                    let rem =
                                                                                        d.start_min
                                                                                            % 60;
                                                                                    let next = (h
                                                                                        * 60
                                                                                        + rem)
                                                                                        .min(
                                                                                            24 * 60
                                                                                                - 15,
                                                                                        );
                                                                                    d.start_min =
                                                                                        next;
                                                                                    d.end_min =
                                                                                        (next + dur)
                                                                                            .min(lim);
                                                                                }
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                })
                                                                .child(format!("{h:02}")),
                                                        );
                                                    }
                                                    hour_rows.push(
                                                        h_flex()
                                                            .w_full()
                                                            .h(px(25.0))
                                                            .gap_1()
                                                            .children(cells),
                                                    );
                                                }
                                                if has_late_picker_row {
                                                    let mut late_cells = Vec::new();
                                                    for h in 24_u16..=day_end_h {
                                                        let sel = active_hour == h;
                                                        let lbl = if h == 24 {
                                                            "24:00".to_string()
                                                        } else {
                                                            format!("+{:02}", h - 24)
                                                        };
                                                        late_cells.push(
                                                            div()
                                                                .id(("ed-tp-late-hr", h as usize))
                                                                .flex_1()
                                                                .h_full()
                                                                .rounded(px(6.5))
                                                                .bg(if sel {
                                                                    pal.today_badge_bg
                                                                } else {
                                                                    pal.bg_elevated.alpha(0.65)
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .text_size(px(10.5))
                                                                .font_semibold()
                                                                .text_color(if sel {
                                                                    gpui::white().into()
                                                                } else {
                                                                    pal.today_badge_bg
                                                                })
                                                                .when(is_open, |el| {
                                                                    el.cursor_pointer()
                                                                        .when(!sel, |e| {
                                                                            e.hover(|s| {
                                                                                s.bg(
                                                                                    pal.bg_elevated,
                                                                                )
                                                                            })
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                let lim = this
                                                                                    .prefs
                                                                                    .day_end_mins();
                                                                                if let Some(d) =
                                                                                    &mut this.draft
                                                                                {
                                                                                    let rem = if h
                                                                                        == day_end_h
                                                                                    {
                                                                                        0
                                                                                    } else {
                                                                                        d.end_min
                                                                                            % 60
                                                                                    };
                                                                                    d.end_min = (h
                                                                                        * 60
                                                                                        + rem)
                                                                                        .clamp(
                                                                                            d.start_min
                                                                                                + 15,
                                                                                            lim,
                                                                                        );
                                                                                    cx.notify();
                                                                                }
                                                                            },
                                                                        ))
                                                                })
                                                                .child(lbl),
                                                        );
                                                    }
                                                    hour_rows.push(
                                                        h_flex()
                                                            .w_full()
                                                            .h(px(25.0))
                                                            .gap_1()
                                                            .children(late_cells),
                                                    );
                                                }
                                                hour_rows
                                            }),
                                                    ),
                                            ),
                                    )
                                }),
                        )
                    })
                    // 全天模式日期跨度行
                    .when(all_day, |el| {
                        let span_days = (draft.end_date - draft.start_date).num_days() + 1;
                        el.child(
                            h_flex()
                                .relative()
                                .top(px(c1_y))
                                .opacity(c1_o)
                                .items_center()
                                .justify_between()
                                .px_2p5()
                                .py_2()
                                .rounded(px(12.0))
                                .bg(pill_surface)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new("ed-ad-prev")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::ChevronLeft)
                                                .when(is_open, |b| {
                                                    b.on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.shift_date(-1);
                                                            cx.notify();
                                                        }
                                                    }))
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(pal.text_primary)
                                                .child(if draft.end_date > draft.start_date {
                                                    format!(
                                                        "{}/{} → {}/{}",
                                                        draft.start_date.month(),
                                                        draft.start_date.day(),
                                                        draft.end_date.month(),
                                                        draft.end_date.day()
                                                    )
                                                } else {
                                                    format!(
                                                        "{}/{} {}",
                                                        draft.start_date.month(),
                                                        draft.start_date.day(),
                                                        weekday_short(draft.start_date, lang)
                                                    )
                                                }),
                                        )
                                        .child(
                                            Button::new("ed-ad-next")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::ChevronRight)
                                                .when(is_open, |b| {
                                                    b.on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.shift_date(1);
                                                            cx.notify();
                                                        }
                                                    }))
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new("ed-span-minus")
                                                .ghost()
                                                .xsmall()
                                                .label(UiText::day_minus_one(lang))
                                                .when(is_open, |b| {
                                                    b.on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.adjust_end_span(-1);
                                                            cx.notify();
                                                        }
                                                    }))
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_secondary)
                                                .child(UiText::span_days_label(lang, span_days)),
                                        )
                                        .child(
                                            Button::new("ed-span-plus")
                                                .ghost()
                                                .xsmall()
                                                .label(UiText::day_plus_one(lang))
                                                .when(is_open, |b| {
                                                    b.on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.adjust_end_span(1);
                                                            cx.notify();
                                                        }
                                                    }))
                                                }),
                                        ),
                                ),
                        )
                    })
                    // ─── 4. 带弹簧滑块的快捷时长胶囊 [ 15m | 30m | 1h | 全天 ] ───
                    .child(
                        div()
                            .relative()
                            .top(px(c2_y))
                            .opacity(c2_o)
                            .h(px(34.0))
                            .p(px(3.0))
                            .rounded(px(11.0))
                            .bg(pill_surface)
                            .flex()
                            .items_center()
                            // 复用快捷设置气泡同款 320ms 白色浮起滑块（自定义时长时柔和淡出）
                            .child(
                                div()
                                    .absolute()
                                    .top(px(3.0))
                                    .bottom(px(3.0))
                                    .left(relative((preset_slide.clamp(0.0, 3.0) * 0.25) + 0.009))
                                    .w(relative(0.232))
                                    .rounded(px(8.0))
                                    .bg(pal.bg_pill_active)
                                    .shadow_xs()
                                    .opacity(preset_vis.clamp(0.0, 1.0)),
                            )
                            .children([(15_u16, "15m"), (30, "30m"), (60, "1h")].into_iter().map(
                                |(mins, label)| {
                                    let active = !all_day && duration == mins;
                                    div()
                                        .id(("ed-preset", mins as usize))
                                        .relative()
                                        .flex_1()
                                        .h_full()
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(if active {
                                            pal.text_primary
                                        } else {
                                            pal.text_secondary
                                        })
                                        .when(is_open, |el| {
                                            el.cursor_pointer().on_click(cx.listener(
                                                move |this, _, _, cx| {
                                                    let lim = this.prefs.day_end_mins();
                                                    if let Some(d) = &mut this.draft {
                                                        d.all_day = false;
                                                        d.set_duration(mins, lim);
                                                        this.ruler_expanded = false;
                                                        this.popover_icon_picker = false;
                                                        if this.popover_time_picker == 2 {
                                                            this.popover_time_picker = 3;
                                                        } else {
                                                            this.popover_time_picker = 0;
                                                        }
                                                        this.trigger_popover_nudge();
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                        })
                                        .child(label)
                                },
                            ))
                            .child(
                                div()
                                    .id("ed-allday-toggle")
                                    .relative()
                                    .flex_1()
                                    .h_full()
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(if all_day {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    })
                                    .when(is_open, |el| {
                                        el.cursor_pointer().on_click(cx.listener(
                                            |this, _, _, cx| {
                                                if let Some(d) = &mut this.draft {
                                                    d.all_day = !d.all_day;
                                                    this.ruler_expanded = false;
                                                    this.popover_time_picker = 0;
                                                    this.popover_icon_picker = false;
                                                    this.trigger_popover_nudge();
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                    })
                                    .child(txt.all_day),
                            ),
                    )
                    // ─── 5. 零重叠展开式机械刻度尺：收起态纯净标签 ↔ 按住/点开弹簧展开 120fps 精密刻度盘 ───
                    .when(!all_day, |el| {
                        let dial_h = 36.0 + 18.0 * rt;
                        el.child(
                            div()
                                .id("ed-duration-ruler")
                                .relative()
                                .top(px(c3_y))
                                .opacity(c3_o)
                                .w_full()
                                .h(px(dial_h))
                                .rounded(px(12.0))
                                .bg(if rt > 0.25 {
                                    pal.bg_window
                                } else {
                                    pill_surface
                                })
                                .border_1()
                                .border_color(if rt > 0.25 {
                                    pal.today_badge_bg.alpha(0.45 * rt)
                                } else {
                                    gpui::transparent_black()
                                })
                                .overflow_hidden()
                                .when(is_open, |el| {
                                    el.cursor(CursorStyle::ResizeLeftRight)
                                        .hover(|s| {
                                            if rt <= 0.25 {
                                                s.bg(pal.bg_hover)
                                            } else {
                                                s
                                            }
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.popover_icon_picker = false;
                                                if this.popover_time_picker == 2 {
                                                    this.popover_time_picker = 3;
                                                } else if this.popover_time_picker == 1 {
                                                    this.popover_time_picker = 0;
                                                }
                                                this.ruler_drag = Some(RulerDrag {
                                                    origin_x: f32::from(ev.position.x),
                                                    origin_duration: duration,
                                                    moved: false,
                                                });
                                                cx.notify();
                                            }),
                                        )
                                        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                                            let sign = scroll_step_sign(ev);
                                            if sign != 0 {
                                                let step = if ev.modifiers.alt { 5 } else { 15 };
                                                let lim = this.prefs.day_end_mins();
                                                if let Some(d) = &mut this.draft {
                                                    d.adjust_duration(-sign * step, lim);
                                                    cx.notify();
                                                }
                                            }
                                        }))
                                })
                                // 展开态精密机械刻度尺 + 顶部整点刻度标签（仅在淡出收起标签后出现，零重叠）
                                .when(dial_alpha > 0.01, |r| {
                                    r.child(
                                        canvas(
                                            |_, _, _| {},
                                            move |bounds, _, window, _| {
                                                paint_duration_ruler(
                                                    bounds,
                                                    needle_dur,
                                                    dial_alpha,
                                                    dark,
                                                    pal,
                                                    window,
                                                );
                                            },
                                        )
                                        .size_full(),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(3.0))
                                            .left(px(14.0))
                                            .right(px(14.0))
                                            .h(px(12.0))
                                            .opacity(dial_alpha)
                                            .children(scale_marks.into_iter().map(
                                                |(ratio, lbl)| {
                                                    div()
                                                        .absolute()
                                                        .left(relative(ratio))
                                                        .ml(px(-11.0))
                                                        .w(px(22.0))
                                                        .flex()
                                                        .justify_center()
                                                        .text_size(px(9.0))
                                                        .font_medium()
                                                        .text_color(pal.text_muted)
                                                        .child(lbl)
                                                },
                                            )),
                                    )
                                })
                                // 收起态纯净标签：`↔ 时长           1h`（彻底不与刻度尺同框）
                                .when(label_alpha > 0.01, |r| {
                                    r.child(
                                        h_flex()
                                            .absolute()
                                            .inset_0()
                                            .px_3()
                                            .items_center()
                                            .justify_between()
                                            .opacity(label_alpha)
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        Icon::new(IconName::MoveHorizontal)
                                                            .size(px(12.0))
                                                            .text_color(pal.text_muted),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(pal.text_secondary)
                                                            .child(txt.duration_label),
                                                    ),
                                            )
                                            .child(ed_dur_row_el),
                                    )
                                }),
                        )
                    })
                    // ─── 6. 圆角胶囊属性区：颜色 / 重复（带弹簧滑块） / 无框胶囊备注 ───
                    .child(
                        v_flex()
                            .relative()
                            .top(px(c4_y))
                            .opacity(c4_o)
                            .gap_2p5()
                            .child(
                                h_flex()
                                    .h(px(36.0))
                                    .px_3()
                                    .rounded(px(12.0))
                                    .bg(pill_surface)
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(pal.text_secondary)
                                            .child(txt.color_label),
                                    )
                                    .child(h_flex().gap(px(5.0)).children(
                                        CalendarColor::ALL.into_iter().enumerate().map(
                                            |(c_idx, col)| {
                                                let solid_mode = solid_style;
                                                let cc = pal.card_styled(
                                                    col,
                                                    dark,
                                                    draft_card_style,
                                                );
                                                let active = selected_color == col;
                                                let ring_col = if active {
                                                    if solid_mode {
                                                        cc.title.alpha(0.75)
                                                    } else {
                                                        cc.bar
                                                    }
                                                } else if solid_mode {
                                                    cc.bg
                                                } else {
                                                    cc.border
                                                };
                                                let dot_col = if solid_mode {
                                                    cc.title
                                                } else {
                                                    cc.bar
                                                };
                                                div()
                                                    .id(("ed-col", c_idx))
                                                    .w(px(18.0))
                                                    .h(px(18.0))
                                                    .rounded(px(999.0))
                                                    .bg(cc.bg)
                                                    .border_2()
                                                    .border_color(ring_col)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .when(is_open, |el| {
                                                        el.cursor_pointer().on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if let Some(d) = &mut this.draft {
                                                                    d.color = col;
                                                                    this.trigger_popover_nudge();
                                                                    cx.notify();
                                                                }
                                                            },
                                                        ))
                                                    })
                                                    .when(active, |el| {
                                                        el.child(
                                                            div()
                                                                .w(px(6.0))
                                                                .h(px(6.0))
                                                                .rounded(px(999.0))
                                                                .bg(dot_col),
                                                        )
                                                    })
                                            },
                                        ),
                                    )),
                            )
                            // 开始前行程 / 准备时间（仅定时事件显示，附属于当前事项）
                            .when(!all_day, |col| {
                                col.child(
                                    v_flex()
                                        .w_full()
                                        .px_2p5()
                                        .py_2()
                                        .rounded(px(12.0))
                                        .bg(pill_surface)
                                        .gap_1p5()
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .gap_1p5()
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .text_color(pal.text_secondary)
                                                        .child(txt.prep_label),
                                                )
                                                .child(h_flex().gap(px(3.0)).children(
                                                    PrepKind::ALL.into_iter().enumerate().map(
                                                        |(p_idx, kind)| {
                                                            let active = draft_prep_kind == kind;
                                                            let ic_opt = prep_kind_icon(kind);
                                                            h_flex()
                                                                .id(("ed-prep-kind", p_idx))
                                                                .h(px(24.0))
                                                                .px(px(if ic_opt.is_some() {
                                                                    6.5
                                                                } else {
                                                                    8.0
                                                                }))
                                                                .rounded(px(7.0))
                                                                .items_center()
                                                                .gap(px(3.0))
                                                                .bg(if active {
                                                                    pal.bg_pill_active
                                                                } else {
                                                                    gpui::transparent_black()
                                                                })
                                                                .when(active, |el| el.shadow_xs())
                                                                .when(is_open, |el| {
                                                                    el.cursor_pointer().hover(|s| {
                                                                        s.bg(if active {
                                                                            pal.bg_pill_active
                                                                        } else {
                                                                            pal.bg_hover
                                                                        })
                                                                    })
                                                                })
                                                                .when_some(ic_opt, |r, ic| {
                                                                    r.child(
                                                                        Icon::new(ic)
                                                                            .size(px(11.0))
                                                                            .text_color(if active {
                                                                                cc_sel.bar
                                                                            } else {
                                                                                pal.text_muted
                                                                            }),
                                                                    )
                                                                })
                                                                .child(
                                                                    div()
                                                                        .text_size(px(10.5))
                                                                        .font_medium()
                                                                        .text_color(if active {
                                                                            pal.text_primary
                                                                        } else {
                                                                            pal.text_secondary
                                                                        })
                                                                        .child(
                                                                            kind.label_for(lang),
                                                                        ),
                                                                )
                                                                .when(is_open, |el| {
                                                                    el.on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                if kind
                                                                                    == PrepKind::None
                                                                                    || (d.prep_kind
                                                                                        == kind
                                                                                        && d.prep_mins
                                                                                            > 0)
                                                                                {
                                                                                    d.prep_mins = 0;
                                                                                    d.prep_kind =
                                                                                        PrepKind::None;
                                                                                } else {
                                                                                    d.prep_kind =
                                                                                        kind;
                                                                                    if d.prep_mins
                                                                                        == 0
                                                                                    {
                                                                                        d.prep_mins =
                                                                                            30;
                                                                                    }
                                                                                }
                                                                                this.trigger_popover_nudge();
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                })
                                                        },
                                                    ),
                                                )),
                                        )
                                        .when(draft_prep_mins > 0, |box_col| {
                                            const PREP_PRESETS: [u16; 5] = [15, 30, 45, 60, 90];
                                            let custom_active =
                                                !PREP_PRESETS.contains(&draft_prep_mins);
                                            box_col.child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_end()
                                                    .gap(px(4.0))
                                                    .when(custom_active, |row| {
                                                        row.child(
                                                            div()
                                                                .h(px(22.0))
                                                                .px_2()
                                                                .rounded(px(6.5))
                                                                .bg(cc_sel.bar.alpha(0.16))
                                                                .flex()
                                                                .items_center()
                                                                .text_size(px(10.5))
                                                                .font_semibold()
                                                                .text_color(cc_sel.bar)
                                                                .child(format_duration_short(
                                                                    draft_prep_mins,
                                                                )),
                                                        )
                                                    })
                                                    .children(
                                                        PREP_PRESETS.into_iter().enumerate().map(
                                                            |(idx, mins)| {
                                                                let active =
                                                                    draft_prep_mins == mins;
                                                                div()
                                                                    .id(("ed-prep-dur", idx))
                                                                    .h(px(22.0))
                                                                    .px_2()
                                                                    .rounded(px(6.5))
                                                                    .bg(if active {
                                                                        pal.bg_pill_active
                                                                    } else {
                                                                        gpui::transparent_black()
                                                                    })
                                                                    .when(active, |el| {
                                                                        el.shadow_xs()
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .text_size(px(10.5))
                                                                    .font_medium()
                                                                    .text_color(if active {
                                                                        pal.text_primary
                                                                    } else {
                                                                        pal.text_muted
                                                                    })
                                                                    .when(is_open, |el| {
                                                                        el.cursor_pointer()
                                                                            .hover(|s| {
                                                                                s.bg(if active {
                                                                                    pal.bg_pill_active
                                                                                } else {
                                                                                    pal.bg_hover
                                                                                })
                                                                            })
                                                                            .on_click(cx.listener(
                                                                                move |this,
                                                                                      _,
                                                                                      _,
                                                                                      cx| {
                                                                                    if let Some(d) =
                                                                                        &mut this
                                                                                            .draft
                                                                                    {
                                                                                        d.prep_mins =
                                                                                            mins;
                                                                                        if !d
                                                                                            .prep_kind
                                                                                            .is_active()
                                                                                        {
                                                                                            d.prep_kind =
                                                                                                PrepKind::Prep;
                                                                                        }
                                                                                        this.trigger_popover_nudge();
                                                                                        cx.notify();
                                                                                    }
                                                                                },
                                                                            ))
                                                                    })
                                                                    .child(format_duration_short(
                                                                        mins,
                                                                    ))
                                                            },
                                                        ),
                                                    ),
                                            )
                                        }),
                                )
                            })
                            // 重复频率五段弹簧滑动胶囊 + 次要折叠胶囊
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .h(px(30.0))
                                            .p(px(2.5))
                                            .rounded(px(10.0))
                                            .bg(pill_surface)
                                            .flex()
                                            .items_center()
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.5))
                                                    .bottom(px(2.5))
                                                    .left(relative(
                                                        (rec_slide.clamp(0.0, 4.0) * 0.20) + 0.008,
                                                    ))
                                                    .w(relative(0.184))
                                                    .rounded(px(7.5))
                                                    .bg(pal.bg_pill_active)
                                                    .shadow_xs(),
                                            )
                                            .children(
                                                Recurrence::ALL.into_iter().enumerate().map(
                                                    |(r_idx, rec)| {
                                                        let active = selected_rec == rec;
                                                        div()
                                                            .id(("ed-rec", r_idx))
                                                            .relative()
                                                            .flex_1()
                                                            .h_full()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_size(px(11.0))
                                                            .font_medium()
                                                            .text_color(if active {
                                                                pal.text_primary
                                                            } else {
                                                                pal.text_secondary
                                                            })
                                                            .when(is_open, |el| {
                                                                el.cursor_pointer().on_click(
                                                                    cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            if let Some(d) =
                                                                                &mut this.draft
                                                                            {
                                                                                d.recurrence = rec;
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ),
                                                                )
                                                            })
                                                            .child(rec.label_for(lang))
                                                    },
                                                ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("ed-secondary")
                                            .px_2p5()
                                            .h(px(30.0))
                                            .rounded(px(10.0))
                                            .bg(if is_secondary {
                                                pal.accent.alpha(0.16)
                                            } else {
                                                pill_surface
                                            })
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(if is_secondary {
                                                pal.accent
                                            } else {
                                                pal.text_muted
                                            })
                                            .when(is_open, |el| {
                                                el.cursor_pointer().on_click(cx.listener(
                                                    |this, _, _, cx| {
                                                        if let Some(d) = &mut this.draft {
                                                            d.secondary = !d.secondary;
                                                            cx.notify();
                                                        }
                                                    },
                                                ))
                                            })
                                            .child(txt.fold_in_focus),
                                    ),
                            )
                            // 无边框圆角浅灰胶囊备注行（与上面属性行语言完全统一）
                            .child(
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(12.0))
                                    .bg(pill_surface)
                                    .child(
                                        Input::new(&self.draft_notes_input)
                                            .appearance(false)
                                            .small(),
                                    ),
                            ),
                    ),
                            ),
                    ),
            )
    }
}

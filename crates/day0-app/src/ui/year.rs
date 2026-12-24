use std::cell::Cell;
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, CursorStyle, Edges, Font, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, PaintQuad,
    ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, TextAlign,
    TextRun, Window, canvas, div, point, prelude::FluentBuilder, px, size,
};
use crate::kit::{StyledExt, h_flex, scroll::ScrollableElement, v_flex};

use day0_core::layout::YearCalendarIndex;
use day0_core::model::AppLang;

use crate::palette::{Day0GlassTokens, Day0Palette};
use crate::ui::app::Day0App;
use crate::ui::glass::{GlassColorBlob, glass_capsule_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::smoothstep;

const MAX_YEAR_GLASS_BLOBS: usize = 12;
const WEEKDAY_H: f32 = 14.0;
const CELL_H: f32 = 22.5;
const ROW_GAP: f32 = 1.5;
const ROW_STRIDE: f32 = CELL_H + ROW_GAP;
const GRID_H: f32 = 6.0 * CELL_H + 5.0 * ROW_GAP;

const DAY_LABELS: [&str; 31] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17",
    "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
];

thread_local! {
    /// 年视图当前悬停格 `(year, month_idx, slot)`，仅在跨格或离场时触发局部重绘，零静止开销。
    static YEAR_HOVER_CELL: Cell<Option<(i32, usize, usize)>> = const { Cell::new(None) };
}

fn hit_test_month_cell(
    bounds: Bounds<Pixels>,
    pos: Point<Pixels>,
    leading_blanks: usize,
    days_len: usize,
) -> Option<usize> {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let lx = f32::from(pos.x - bounds.origin.x);
    let ly = f32::from(pos.y - bounds.origin.y);
    if lx < 0.0 || ly < 0.0 || lx >= w || ly >= h {
        return None;
    }
    let col = ((lx / (w / 7.0)).floor() as usize).min(6);
    let row = (ly / ROW_STRIDE).floor() as usize;
    if row >= 6 {
        return None;
    }
    if ly - row as f32 * ROW_STRIDE > CELL_H {
        return None;
    }
    let slot = row * 7 + col;
    if slot < leading_blanks || slot >= leading_blanks + days_len {
        return None;
    }
    Some(slot)
}

impl Day0App {
    /// 全年 12 个月总览视图：响应式 2–4 列等高月卡 + 12 块月度 Canvas 直接绘制（跨天连贯色带 + 多色日程圆点 + 单击速览 / 双击下钻）。
    pub(crate) fn render_year_view(
        &mut self,
        avail_w: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let txt = UiText::of(lang);
        let year = self.anchor_date.year();
        let today = self.today;
        let selected_date = self.selected_date;
        let peeked_day = self.day_peek.as_ref().map(|(d, _, _)| *d);

        // 切换视图时的 200ms 平滑淡入（遵守 reduce_motion）
        let reveal_op = if reduce {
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

        let index = self.cached_year_index(year);
        let col_count = ((avail_w - 40.0) / 228.0).floor().clamp(2.0, 4.0) as usize;
        let row_count = 12usize.div_ceil(col_count);

        // 液态玻璃主题下采集少量代表性色块，为速览浮卡提供轻柔色彩透射
        if is_glass {
            let container_w = (avail_w - 40.0).min(1160.0).max(400.0);
            let start_x = ((avail_w - container_w) * 0.5).max(20.0);
            let gap = 12.0_f32;
            let card_w = (container_w - (col_count.saturating_sub(1) as f32) * gap)
                / (col_count as f32);
            let card_h = 208.0_f32;
            let mut blobs = self.glass_blobs.borrow_mut();
            let blob_alpha = if dark { 0.22 } else { 0.28 };
            for (m_idx, mc) in index.months.iter().enumerate() {
                if blobs.len() >= MAX_YEAR_GLASS_BLOBS {
                    break;
                }
                let dominant = mc
                    .days
                    .iter()
                    .find_map(|c| c.multi_day_band.as_ref().map(|b| b.color))
                    .or_else(|| mc.days.iter().find_map(|c| c.dots.first().copied()));
                if let Some(color) = dominant {
                    let r = m_idx / col_count;
                    let c = m_idx % col_count;
                    blobs.push(GlassColorBlob {
                        x: start_x + c as f32 * (card_w + gap) + 16.0,
                        y: 124.0 + r as f32 * (card_h + gap) + 56.0,
                        w: (card_w - 32.0).max(80.0),
                        h: 36.0,
                        color: pal.card(color, dark).bar.alpha(blob_alpha),
                    });
                }
            }
        }

        let (nav_x, nav_op) = self.evaluate_nav_slide(reduce, window);
        let zoom_hud_overlay = self.render_zoom_hud_overlay(pal, window, cx);
        let card_hover_bg = if is_glass { g.row_hover } else { pal.bg_hover };
        let day_hover_bg = if is_glass {
            g.row_hover
        } else {
            pal.bg_hover.alpha(0.75)
        };
        let active_pill_bg = if is_glass {
            g.row_selected
        } else {
            pal.bg_pill
        };

        let mut card_rows = Vec::with_capacity(row_count);
        for row_i in 0..row_count {
            let mut row_cards = Vec::with_capacity(col_count);
            for col_i in 0..col_count {
                let m_idx = row_i * col_count + col_i;
                if m_idx >= index.months.len() {
                    row_cards.push(div().flex_1().min_w_0().into_any_element());
                    continue;
                }
                row_cards.push(render_year_month_card(
                    m_idx,
                    Rc::clone(&index),
                    year,
                    today,
                    selected_date,
                    peeked_day,
                    lang,
                    dark,
                    is_glass,
                    self.prefs.sharp_card_corners,
                    txt.mini_weekdays,
                    pal,
                    &g,
                    card_hover_bg,
                    day_hover_bg,
                    active_pill_bg,
                    cx,
                ));
            }
            card_rows.push(h_flex().w_full().gap_3().children(row_cards));
        }

        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .child(
                div()
                    .id("cal-year-scroll")
                    .w_full()
                    .h_full()
                    .min_w_0()
                    .bg(pal.bg_window)
                    .overflow_y_scrollbar()
                    .on_scroll(cx.listener(Self::handle_calendar_scroll))
                    .child(
                        v_flex()
                            .relative()
                            .left(px(nav_x))
                            .opacity(nav_op)
                            .w_full()
                            .max_w(px(1200.0))
                            .mx_auto()
                            .px_5()
                            .py_3()
                            .gap_3()
                            .children(card_rows),
                    ),
            )
            .when_some(zoom_hud_overlay, |el, hud| el.child(hud))
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_year_month_card(
    m_idx: usize,
    index: Rc<YearCalendarIndex>,
    year: i32,
    today: NaiveDate,
    selected_date: NaiveDate,
    peeked_day: Option<NaiveDate>,
    lang: AppLang,
    dark: bool,
    is_glass: bool,
    sharp_card_corners: bool,
    mini_weekdays: [&'static str; 7],
    pal: Day0Palette,
    g: &Day0GlassTokens,
    card_hover_bg: Hsla,
    day_hover_bg: Hsla,
    active_pill_bg: Hsla,
    cx: &mut Context<Day0App>,
) -> AnyElement {
    let mc = &index.months[m_idx];
    let month = mc.month;
    let leading_blanks = mc.leading_blanks;
    let days_len = mc.days.len();
    let is_current_month = year == today.year() && month == today.month();
    let first_day = NaiveDate::from_ymd_opt(year, month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 1, 1).unwrap());
    let border_color = if is_current_month {
        pal.today_badge_bg.alpha(if is_glass { 0.52 } else { 0.48 })
    } else if is_glass {
        g.border
    } else {
        pal.grid_line
    };

    // 星期栏使用单块 14px Canvas 零子元素绘制，减少 84 个静态 div
    let weekday_muted = pal.text_muted;
    let weekday_weekend = pal.text_muted.alpha(0.68);
    let weekdays_canvas = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let w = f32::from(bounds.size.width);
            if w <= 0.0 {
                return;
            }
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let col_w = w / 7.0;
            let base_font = window.text_style().font();
            let font = Font {
                weight: FontWeight::MEDIUM,
                ..base_font
            };
            for (c, label) in mini_weekdays.iter().enumerate() {
                let text = SharedString::new_static(label);
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color: if c >= 5 { weekday_weekend } else { weekday_muted },
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(text, px(9.5), &[run], None);
                let _ = shaped.paint(
                    point(px(ox + c as f32 * col_w), px(oy)),
                    px(WEEKDAY_H),
                    TextAlign::Center,
                    Some(px(col_w)),
                    window,
                    cx,
                );
            }
        },
    )
    .w_full()
    .h(px(WEEKDAY_H));

    // 单月 6×7 日格 Canvas + prepaint 坐标采集，全月仅 1 个交互元素与 1 个画布
    let grid_bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let prepaint_bounds = Rc::clone(&grid_bounds);
    let click_bounds = Rc::clone(&grid_bounds);
    let move_bounds = Rc::clone(&grid_bounds);
    let index_for_paint = Rc::clone(&index);

    let month_grid_canvas = canvas(
        move |bounds, _, _| {
            prepaint_bounds.set(bounds);
        },
        move |bounds, _, window, cx| {
            let Some(mc) = index_for_paint.months.get(m_idx) else {
                return;
            };
            let w = f32::from(bounds.size.width);
            if w <= 0.0 {
                return;
            }
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let col_w = w / 7.0;
            let mouse_in_grid = bounds.contains(&window.mouse_position());
            let hovered_slot = if mouse_in_grid {
                YEAR_HOVER_CELL
                    .with(|c| c.get())
                    .filter(|(hy, hm, _)| *hy == year && *hm == m_idx)
                    .map(|(_, _, s)| s)
            } else {
                None
            };

            let base_font = window.text_style().font();
            let font_medium = Font {
                weight: FontWeight::MEDIUM,
                ..base_font.clone()
            };
            let font_semibold = Font {
                weight: FontWeight::SEMIBOLD,
                ..base_font
            };

            let band_r = if sharp_card_corners { 0.0_f32 } else { 5.0_f32 };
            let band_alpha = if dark { 0.30_f32 } else { 0.22_f32 };
            let peek_border = pal.today_badge_bg.alpha(0.60);
            let sel_border = pal.today_badge_bg.alpha(0.42);
            let badge_size = 16.5_f32;
            let dot_d = 3.2_f32;
            let dot_gap = 2.0_f32;

            for (day_idx, cell) in mc.days.iter().enumerate() {
                let slot = mc.leading_blanks + day_idx;
                if slot >= 42 {
                    break;
                }
                let r = slot / 7;
                let c = slot % 7;
                let cx0 = ox + c as f32 * col_w;
                let cx1 = ox + (c + 1) as f32 * col_w;
                let cw = cx1 - cx0;
                let cy0 = oy + r as f32 * ROW_STRIDE;

                let d = cell.date;
                let is_today = d == today;
                let is_peeked = peeked_day == Some(d);
                let is_selected = d == selected_date && !is_today && !is_peeked;
                let is_weekend = c >= 5;

                // 1. 跨多天全天事件连贯色带层（严格贴合数字行高度，不遮挡下方日程色点）
                if let Some(band) = cell.multi_day_band.as_ref() {
                    let bc = pal.card(band.color, dark);
                    let left_inset = if band.continues_left { 0.0 } else { 2.0 };
                    let right_inset = if band.continues_right { 0.0 } else { 2.0 };
                    let bx0 = cx0 + left_inset;
                    let bw = (cx1 - right_inset - bx0).max(0.0);
                    let rl = px(if band.continues_left { 0.0 } else { band_r });
                    let rr = px(if band.continues_right { 0.0 } else { band_r });
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(point(px(bx0), px(cy0 + 0.5)), size(px(bw), px(17.0))),
                        corner_radii: Corners {
                            top_left: rl,
                            top_right: rr,
                            bottom_right: rr,
                            bottom_left: rl,
                        },
                        background: bc.bar.alpha(band_alpha).into(),
                        border_widths: Edges::default(),
                        border_color: gpui::transparent_black(),
                        border_style: BorderStyle::Solid,
                    });
                }

                // 2. 单元格悬停柔底
                if hovered_slot == Some(slot) {
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(point(px(cx0), px(cy0)), size(px(cw), px(CELL_H))),
                        corner_radii: Corners::all(px(5.0)),
                        background: day_hover_bg.into(),
                        border_widths: Edges::default(),
                        border_color: gpui::transparent_black(),
                        border_style: BorderStyle::Solid,
                    });
                }

                // 3. 今日珊瑚红圆胶囊 / 速览或选中圆环
                let badge_x = cx0 + (cw - badge_size) * 0.5;
                let badge_y = cy0 + 0.75;
                if is_today {
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            point(px(badge_x), px(badge_y)),
                            size(px(badge_size), px(badge_size)),
                        ),
                        corner_radii: Corners::all(px(999.0)),
                        background: pal.today_badge_bg.into(),
                        border_widths: Edges::default(),
                        border_color: gpui::transparent_black(),
                        border_style: BorderStyle::Solid,
                    });
                } else if is_peeked || is_selected {
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            point(px(badge_x), px(badge_y)),
                            size(px(badge_size), px(badge_size)),
                        ),
                        corner_radii: Corners::all(px(999.0)),
                        background: active_pill_bg.into(),
                        border_widths: Edges::all(px(1.0)),
                        border_color: if is_peeked { peek_border } else { sel_border },
                        border_style: BorderStyle::Solid,
                    });
                }

                // 4. 日期数字（静态字符串零分配）
                let num_color = if is_today {
                    pal.today_badge_fg
                } else if is_peeked || is_selected {
                    pal.text_primary
                } else if is_weekend {
                    pal.text_secondary
                } else {
                    pal.text_primary
                };
                let label = SharedString::new_static(
                    DAY_LABELS[(d.day() as usize).saturating_sub(1).min(30)],
                );
                let run = TextRun {
                    len: label.len(),
                    font: if is_today {
                        font_semibold.clone()
                    } else {
                        font_medium.clone()
                    },
                    color: num_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(label, px(10.0), &[run], None);
                let _ = shaped.paint(
                    point(px(badge_x), px(badge_y)),
                    px(badge_size),
                    TextAlign::Center,
                    Some(px(badge_size)),
                    window,
                    cx,
                );

                // 5. 最多 3 颗多色日程小圆点
                let dot_count = cell.dots.len().min(3);
                if dot_count > 0 {
                    let total_w = dot_count as f32 * dot_d + (dot_count - 1) as f32 * dot_gap;
                    let start_x = cx0 + (cw - total_w) * 0.5;
                    let dot_y = cy0 + 18.15;
                    for (i, col) in cell.dots.iter().take(3).enumerate() {
                        window.paint_quad(PaintQuad {
                            bounds: Bounds::new(
                                point(px(start_x + i as f32 * (dot_d + dot_gap)), px(dot_y)),
                                size(px(dot_d), px(dot_d)),
                            ),
                            corner_radii: Corners::all(px(999.0)),
                            background: pal.card(*col, dark).bar.into(),
                            border_widths: Edges::default(),
                            border_color: gpui::transparent_black(),
                            border_style: BorderStyle::Solid,
                        });
                    }
                }
            }
        },
    )
    .w_full()
    .h(px(GRID_H));

    let is_hovering_valid_cell = YEAR_HOVER_CELL.with(|cell| {
        cell.get()
            .is_some_and(|(hy, hm, _)| hy == year && hm == m_idx)
    });

    v_flex()
        .relative()
        .flex_1()
        .min_w_0()
        .px_3()
        .py_2p5()
        .rounded(px(14.0))
        .bg(if is_glass {
            g.button_bg
        } else {
            pal.bg_elevated
        })
        .border_1()
        .border_color(border_color)
        .when(is_glass, |el| el.shadow(glass_capsule_shadows(g)))
        .gap_1p5()
        .when(is_glass, |el| {
            el.child(render_glass_top_rim(12.0, g.rim_light))
        })
        // 月份标题头（点击下钻月视图，去除非可操作计数，用色点与连贯色带直觉呈现忙闲）
        .child(
            h_flex()
                .id(("cal-yr-m", m_idx))
                .w_full()
                .px_1()
                .py(px(2.0))
                .rounded(px(6.0))
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(card_hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.drill_to_month_view(first_day, cx);
                }))
                .child(
                    div()
                        .text_sm()
                        .font_bold()
                        .text_color(if is_current_month {
                            pal.today_badge_bg
                        } else {
                            pal.text_primary
                        })
                        .child(UiText::month_name(lang, month)),
                ),
        )
        // 星期栏
        .child(weekdays_canvas)
        // 固定 6 行 × 7 列日格 Canvas（保证同行所有月卡等高对齐，标准桌面一屏完整展示 4×3 十二个月）
        .child(
            div()
                .id(("cal-yr-grid", m_idx))
                .w_full()
                .h(px(GRID_H))
                .cursor(if is_hovering_valid_cell {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::Arrow
                })
                .on_mouse_move(cx.listener(move |_this, ev: &MouseMoveEvent, _window, cx| {
                    let hit =
                        hit_test_month_cell(move_bounds.get(), ev.position, leading_blanks, days_len)
                            .map(|slot| (year, m_idx, slot));
                    let changed = YEAR_HOVER_CELL.with(|cell| {
                        if cell.get() != hit {
                            cell.set(hit);
                            true
                        } else {
                            false
                        }
                    });
                    if changed {
                        cx.notify();
                    }
                }))
                .on_hover(cx.listener(move |_this, hovered: &bool, _window, cx| {
                    if !*hovered {
                        let cleared = YEAR_HOVER_CELL.with(|cell| {
                            if cell
                                .get()
                                .is_some_and(|(hy, hm, _)| hy == year && hm == m_idx)
                            {
                                cell.set(None);
                                true
                            } else {
                                false
                            }
                        });
                        if cleared {
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                        let Some(slot) = hit_test_month_cell(
                            click_bounds.get(),
                            ev.position,
                            leading_blanks,
                            days_len,
                        ) else {
                            return;
                        };
                        let day_num = (slot - leading_blanks + 1) as u32;
                        let Some(d) = NaiveDate::from_ymd_opt(year, month, day_num) else {
                            return;
                        };
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            this.drill_to_day_grid(d, cx);
                        } else {
                            this.selected_date = d;
                            this.open_day_peek(d, ev.position, cx);
                        }
                    }),
                )
                .child(month_grid_canvas),
        )
        .into_any_element()
}

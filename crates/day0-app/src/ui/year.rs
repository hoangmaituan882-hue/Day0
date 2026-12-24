use chrono::{Datelike, NaiveDate};
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{StyledExt, h_flex, scroll::ScrollableElement, v_flex};

use day0_core::layout::YearMonthModel;
use day0_core::model::AppLang;

use crate::palette::{Day0GlassTokens, Day0Palette};
use crate::ui::app::Day0App;
use crate::ui::glass::{GlassColorBlob, glass_capsule_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::smoothstep;

const MAX_YEAR_GLASS_BLOBS: usize = 12;

impl Day0App {
    /// 全年 12 个月总览视图：响应式 2–4 列等高月卡 + 跨天连贯色带 + 多色日程圆点 + 单击速览 / 双击下钻。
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
                let Some(mc) = index.months.get(m_idx) else {
                    row_cards.push(div().flex_1().min_w_0().into_any_element());
                    continue;
                };
                row_cards.push(render_year_month_card(
                    m_idx,
                    mc,
                    year,
                    today,
                    selected_date,
                    peeked_day,
                    lang,
                    dark,
                    is_glass,
                    self.prefs.sharp_card_corners,
                    &txt,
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
    mc: &YearMonthModel,
    year: i32,
    today: NaiveDate,
    selected_date: NaiveDate,
    peeked_day: Option<NaiveDate>,
    lang: AppLang,
    dark: bool,
    is_glass: bool,
    sharp_card_corners: bool,
    txt: &UiText,
    pal: Day0Palette,
    g: &Day0GlassTokens,
    card_hover_bg: Hsla,
    day_hover_bg: Hsla,
    active_pill_bg: Hsla,
    cx: &mut Context<Day0App>,
) -> AnyElement {
        let is_current_month = year == today.year() && mc.month == today.month();
        let first_day = NaiveDate::from_ymd_opt(year, mc.month, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 1, 1).unwrap());
        let border_color = if is_current_month {
            pal.today_badge_bg.alpha(if is_glass { 0.52 } else { 0.48 })
        } else if is_glass {
            g.border
        } else {
            pal.grid_line
        };

        let mut grid_rows = Vec::with_capacity(6);
        for r in 0..6usize {
            let mut cells = Vec::with_capacity(7);
            for c in 0..7usize {
                let slot = r * 7 + c;
                if slot < mc.leading_blanks || slot >= mc.leading_blanks + mc.days.len() {
                    cells.push(div().flex_1().h(px(22.5)).into_any_element());
                    continue;
                }

                let cell = &mc.days[slot - mc.leading_blanks];
                let d = cell.date;
                let is_today = d == today;
                let is_peeked = peeked_day == Some(d);
                let is_selected = d == selected_date && !is_today && !is_peeked;
                let is_weekend = c >= 5;

                // 跨多天全天事件连贯色带层（严格贴合数字行高度，不遮挡下方日程色点）
                let band_el = cell.multi_day_band.as_ref().map(|band| {
                    let bc = pal.card(band.color, dark);
                    let band_bg = bc.bar.alpha(if dark { 0.30 } else { 0.22 });
                    let left_inset = if band.continues_left { 0.0 } else { 2.0 };
                    let right_inset = if band.continues_right { 0.0 } else { 2.0 };
                    let band_r = if sharp_card_corners { 0.0 } else { 5.0 };
                    div()
                        .absolute()
                        .top(px(0.5))
                        .left(px(left_inset))
                        .right(px(right_inset))
                        .h(px(17.0))
                        .bg(band_bg)
                        .when(band.continues_left && band.continues_right, |el| {
                            el.rounded(px(0.0))
                        })
                        .when(!band.continues_left, |el| el.rounded_l(px(band_r)))
                        .when(!band.continues_right, |el| el.rounded_r(px(band_r)))
                });

                let num_color = if is_today {
                    pal.today_badge_fg
                } else if is_peeked || is_selected {
                    pal.text_primary
                } else if is_weekend {
                    pal.text_secondary
                } else {
                    pal.text_primary
                };

                let num_badge = div()
                    .w(px(16.5))
                    .h(px(16.5))
                    .rounded(px(999.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .font_medium()
                    .text_color(num_color)
                    .when(is_today, |el| el.bg(pal.today_badge_bg).font_semibold())
                    .when(is_peeked && !is_today, |el| {
                        el.bg(active_pill_bg)
                            .border_1()
                            .border_color(pal.today_badge_bg.alpha(0.60))
                    })
                    .when(is_selected, |el| {
                        el.bg(active_pill_bg)
                            .border_1()
                            .border_color(pal.today_badge_bg.alpha(0.42))
                    })
                    .child(format!("{}", d.day()));

                let dots_row = h_flex()
                    .h(px(4.0))
                    .items_center()
                    .justify_center()
                    .gap(px(2.0))
                    .children(cell.dots.iter().take(3).map(|col| {
                        div()
                            .w(px(3.2))
                            .h(px(3.2))
                            .rounded(px(999.0))
                            .bg(pal.card(*col, dark).bar)
                    }));

                cells.push(
                    div()
                        .id(("cal-yr-d", m_idx * 42 + slot))
                        .relative()
                        .flex_1()
                        .h(px(22.5))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                if ev.click_count >= 2 {
                                    this.drill_to_day_grid(d, cx);
                                } else {
                                    this.selected_date = d;
                                    this.open_day_peek(d, ev.position, cx);
                                }
                            }),
                        )
                        .when_some(band_el, |el, b| el.child(b))
                        .child(
                            v_flex()
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(5.0))
                                .items_center()
                                .justify_center()
                                .gap(px(0.5))
                                .hover(|s| s.bg(day_hover_bg))
                                .child(num_badge)
                                .child(dots_row),
                        )
                        .into_any_element(),
                );
            }
            // 横向零间距确保连续跨天色带无缝衔接
            grid_rows.push(h_flex().w_full().gap_0().children(cells));
        }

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
                            .child(UiText::month_name(lang, mc.month)),
                    ),
            )
            // 星期栏
            .child(
                h_flex()
                    .w_full()
                    .gap_0()
                    .children(txt.mini_weekdays.iter().enumerate().map(|(c, label)| {
                        div()
                            .flex_1()
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(9.5))
                            .font_medium()
                            .text_color(if c >= 5 {
                                pal.text_muted.alpha(0.68)
                            } else {
                                pal.text_muted
                            })
                            .child(*label)
                    })),
            )
            // 固定 6 行 × 7 列日格（保证同行所有月卡等高对齐，标准桌面一屏完整展示 4×3 十二个月）
            .child(v_flex().w_full().gap(px(1.5)).children(grid_rows))
            .into_any_element()
}

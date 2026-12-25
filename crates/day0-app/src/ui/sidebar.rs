use std::collections::HashMap;
use std::rc::Rc;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use crate::kit::{
    Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    h_flex,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::lunar::lunar_short_label;
use day0_core::model::{CalendarColor, ScreenTimeRange, ViewMode};

use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, win_supports_native_mica};
use crate::ui::glass::render_glass_ambient_layer;
use crate::ui::i18n::UiText;

impl Day0App {
    pub(crate) fn render_left_sidebar(
        &mut self,
        pal: Day0Palette,
        width: f32,
        _left_t: f32,
        body_h: f32,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let show_lunar = self.prefs.show_lunar;
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let reduce = cx.reduce_motion();
        let g = pal.glass(dark);
        let first_of_month = self.mini_month;
        let first_wd = first_of_month.weekday().num_days_from_monday() as i64;
        let grid_start = first_of_month - Duration::days(first_wd);
        // 收集迷你月历 42 天内每天最多 3 颗按日程色系排列的多色圆点（按月/版本/筛选掩码 O(1) 缓存命中）
        let cache_key = (first_of_month, self.events_rev, self.hidden_colors_bitmask());
        let cached_dots = self
            .sidebar_dots_cache
            .borrow()
            .as_ref()
            .filter(|(k, _)| *k == cache_key)
            .map(|(_, map)| Rc::clone(map));
        let day_dots = match cached_dots {
            Some(map) => map,
            None => {
                let visible_events = self.visible_events_rc();
                let mut map: HashMap<NaiveDate, Vec<CalendarColor>> = HashMap::with_capacity(42);
                for offset in 0..42 {
                    let d = grid_start + Duration::days(offset);
                    let mut cols: Vec<CalendarColor> = Vec::new();
                    for ev in visible_events.iter() {
                        let hit = if ev.recurrence.is_recurring() {
                            ev.recurrence.matches_day(ev.start_date, d)
                        } else {
                            d >= ev.start_date && d <= ev.end_date.max(ev.start_date)
                        };
                        if hit {
                            cols.push(ev.color);
                            if cols.len() >= 3 {
                                break;
                            }
                        }
                    }
                    if !cols.is_empty() {
                        map.insert(d, cols);
                    }
                }
                let rc = Rc::new(map);
                *self.sidebar_dots_cache.borrow_mut() = Some((cache_key, Rc::clone(&rc)));
                rc
            }
        };

        let inner_w = 228.0;
        let compact_h = body_h < 460.0;
        let sel_bg = if is_glass { g.row_selected } else { pal.bg_pill };
        let hover_bg = if is_glass { g.row_hover } else { pal.bg_hover };
        let divider_col = if is_glass { g.divider } else { pal.border };

        let ym_label = format!("{}年{}月", first_of_month.year(), first_of_month.month());
        let mm_title = self.numeric_rolls.render(
            "mini-month-title",
            &ym_label,
            first_of_month.year() * 12 + first_of_month.month() as i32,
            12.0,
            16.0,
            FontWeight::SEMIBOLD,
            pal.text_primary,
            reduce,
            window,
        );
        let (mm_x, mm_op) = self.evaluate_mini_month_slide(reduce, window);

        let content = v_flex()
            .relative()
            .w(px(inner_w))
            .h_full()
            .px_3()
            .py(px(if compact_h { 8.0 } else { 12.0 }))
            .gap(px(if compact_h { 8.0 } else { 16.0 }))
            // 迷你月历
            .child(
                v_flex()
                    .gap(px(if compact_h { 4.0 } else { 8.0 }))
                    .child(
                        h_flex()
                            .pl_2()
                            .items_center()
                            .justify_between()
                            .child(mm_title)
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("mini-prev")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::ChevronLeft)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.step_mini_month(-1, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("mini-next")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::ChevronRight)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.step_mini_month(1, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        h_flex().w_full().children(txt.mini_weekdays.into_iter().map(|wd| {
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .text_xs()
                                .text_color(pal.text_muted)
                                .child(wd)
                        })),
                    )
                    .child(
                        div().w_full().overflow_hidden().child(
                            v_flex()
                                .relative()
                                .left(px(mm_x))
                                .opacity(mm_op)
                                .gap(px(if compact_h { 1.0 } else { 2.0 }))
                                .children((0..6).map(|week| {
                        h_flex().w_full().children((0..7).map(|wd| {
                            let day = grid_start + Duration::days(week * 7 + wd);
                            let in_month = day.month() == first_of_month.month();
                            let is_today = day == self.today;
                            let is_sel = day == self.selected_date;
                            let dots: &[CalendarColor] =
                                day_dots.get(&day).map(Vec::as_slice).unwrap_or(&[]);
                            let has_st_record = self.prefs.screen_time_enabled
                                && (self.prefs.view_mode == ViewMode::ScreenTime
                                    || self.prefs.grid_compare_screen_time)
                                && self.screen_time.is_active_day(day);
                            let lunar = if show_lunar {
                                Some(lunar_short_label(day, lang))
                            } else {
                                None
                            };
                            let has_dots = (!dots.is_empty() || has_st_record) && !show_lunar;
                            let dots_el = has_dots.then(|| {
                                h_flex()
                                    .mt(px(0.5))
                                    .gap(px(2.0))
                                    .items_center()
                                    .justify_center()
                                    .when(
                                        self.prefs.view_mode == ViewMode::ScreenTime
                                            && has_st_record,
                                        |row| {
                                            let st_dot = if is_today {
                                                pal.today_badge_fg.alpha(0.92)
                                            } else {
                                                pal.today_badge_bg
                                            };
                                            row.child(
                                                div()
                                                    .w(px(3.5))
                                                    .h(px(3.5))
                                                    .rounded(px(999.0))
                                                    .bg(st_dot),
                                            )
                                        },
                                    )
                                    .when(
                                        self.prefs.view_mode != ViewMode::ScreenTime,
                                        |row| {
                                            row.children(dots.iter().copied().map(|col| {
                                                let dot_c = if is_today {
                                                    pal.today_badge_fg.alpha(0.88)
                                                } else {
                                                    pal.card(col, dark).bar
                                                };
                                                div()
                                                    .w(px(3.5))
                                                    .h(px(3.5))
                                                    .rounded(px(999.0))
                                                    .bg(dot_c)
                                            }))
                                            .when(has_st_record, |r| {
                                                let st_dot = if is_today {
                                                    pal.today_badge_fg.alpha(0.75)
                                                } else {
                                                    gpui::rgb(0x3B82F6).into()
                                                };
                                                r.child(
                                                    div()
                                                        .w(px(3.0))
                                                        .h(px(3.0))
                                                        .rounded(px(999.0))
                                                        .bg(st_dot),
                                                )
                                            })
                                        },
                                    )
                            });
                            let make_day_num = || {
                                div()
                                    .text_xs()
                                    .line_height(px(12.0))
                                    .font_medium()
                                    .text_color(if is_today {
                                        pal.today_badge_fg
                                    } else if in_month {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    })
                                    .child(format!("{}", day.day()))
                            };
                            let cell_h = if show_lunar {
                                32.0
                            } else if compact_h {
                                24.0
                            } else {
                                26.0
                            };
                            div()
                                .id(("mini-day", (week * 7 + wd) as usize))
                                .flex_1()
                                .h(px(cell_h))
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .when(show_lunar, |el| {
                                    el.rounded(px(8.0))
                                        .bg(if is_today {
                                            pal.today_badge_bg
                                        } else if is_sel {
                                            sel_bg
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(move |s| if is_today { s } else { s.bg(hover_bg) })
                                        .child(make_day_num())
                                        .when_some(lunar, |e, l| {
                                            e.child(
                                                div()
                                                    .text_size(px(8.5))
                                                    .text_color(if is_today {
                                                        pal.today_badge_fg.alpha(0.85)
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .child(l),
                                            )
                                        })
                                })
                                .when(!show_lunar, |el| {
                                    el.child(
                                        div()
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded(px(999.0))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .justify_center()
                                            .bg(if is_today {
                                                pal.today_badge_bg
                                            } else if is_sel {
                                                sel_bg
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .hover(move |s| {
                                                if is_today { s } else { s.bg(hover_bg) }
                                            })
                                            .child(make_day_num())
                                            .when_some(dots_el, |badge, d| badge.child(d)),
                                    )
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.anchor_date = day;
                                    this.selected_date = day;
                                    this.wheel_pan_px = 0.0;
                                    this.pan_settle = None;
                                    this.day_peek = None;
                                    this.screen_time.inspected = None;
                                    this.screen_time.bucket_menu_open = false;
                                    if day.month() != this.mini_month.month()
                                        || day.year() != this.mini_month.year()
                                    {
                                        this.mini_month =
                                            NaiveDate::from_ymd_opt(day.year(), day.month(), 1)
                                                .unwrap_or(day);
                                    }
                                    if this.nl_mode != crate::ui::nl_composer::NlMode::Idle {
                                        this.refresh_nl_solver(cx);
                                    }
                                    if this.prefs.view_mode == ViewMode::ScreenTime {
                                        if matches!(
                                            this.prefs.screen_time_range,
                                            ScreenTimeRange::Month | ScreenTimeRange::Year
                                        ) {
                                            this.set_screen_time_range(ScreenTimeRange::Day, cx);
                                            return;
                                        }
                                        this.st_pending_scroll = true;
                                    }
                                    cx.notify();
                                }))
                        }))
                    })),
                        ),
                    ),
            )
            // 日历色系筛选（10 色紧凑排布，小屏自动滚动不截断）
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(divider_col)
                    .child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_muted)
                            .child(txt.calendar_categories),
                    )
                    .child(
                        div()
                            .id("sidebar-color-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(v_flex().gap(px(2.0)).children(
                                CalendarColor::ALL.into_iter().enumerate().map(|(c_idx, col)| {
                                    let cc = pal.card(col, dark);
                                    let visible = !self.hidden_colors.contains(&col);
                                    div()
                                        .id(("filter-color", c_idx))
                                        .h(px(25.0))
                                        .px_2()
                                        .rounded(px(if is_glass { 8.0 } else { 6.0 }))
                                        .bg(gpui::transparent_black())
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if this.hidden_colors.contains(&col) {
                                                this.hidden_colors.remove(&col);
                                            } else {
                                                this.hidden_colors.insert(col);
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(12.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(cc.bar)
                                                .bg(if visible {
                                                    cc.bar
                                                } else {
                                                    gpui::transparent_black()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if visible {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                })
                                                .child(col.label_for(lang)),
                                        )
                                }),
                            )),
                    ),
            )
            // 底部快捷工具栏（左下设置入口 + 右下向上箭头视图选项按钮，参考图一致）
            .child(
                h_flex()
                    .w_full()
                    .h(px(34.0))
                    .flex_shrink_0()
                    .pt_2()
                    .border_t_1()
                    .border_color(divider_col)
                    .items_center()
                    .justify_between()
                    .child({
                        let has_conflict_dot = self.backup_runtime.pending_conflict.is_some();
                        div()
                            .id("sidebar-bottom-settings")
                            .relative()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings_window(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::Settings)
                                    .size(px(14.5))
                                    .text_color(pal.text_secondary),
                            )
                            .when(has_conflict_dot, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(2.0))
                                        .right(px(2.0))
                                        .w(px(6.5))
                                        .h(px(6.5))
                                        .rounded(px(999.0))
                                        .bg(gpui::rgb(crate::ui::conflict_sheet::CONFLICT_AMBER)),
                                )
                            })
                    })
                    .child(
                        div()
                            .id("sidebar-view-menu-btn")
                            .relative()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(7.5))
                            .bg(if self.view_menu_open {
                                pal.today_badge_bg
                            } else {
                                sel_bg
                            })
                            .hover(|s| {
                                s.bg(if self.view_menu_open {
                                    pal.today_badge_bg
                                } else {
                                    hover_bg
                                })
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_view_menu(cx);
                            }))
                            .child(
                                Icon::new(if self.view_menu_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronUp
                                })
                                .size(px(14.0))
                                .text_color(if self.view_menu_open {
                                    gpui::white().into()
                                } else {
                                    pal.text_primary
                                }),
                            )
                            .child(self.view_menu_btn_bounds.overlay()),
                    ),
            );

        if is_glass {
            let blobs = self.glass_blobs.borrow();
            let drawer_surface = if win_supports_native_mica() {
                g.drawer_bg
            } else {
                g.drawer_opaque_bg
            };
            div()
                .relative()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .bg(drawer_surface)
                .border_r_1()
                .border_color(g.border)
                .on_scroll(|_, _, cx| cx.stop_propagation())
                // 仅在侧栏靠右内缘投射网格首列卡片的极柔和彩色云雾（复刻视频左栏边缘柔光，零锐字重影）
                .child(render_glass_ambient_layer(
                    0.0,
                    46.0,
                    width,
                    body_h,
                    0.0,
                    50.0,
                    if dark { 0.22 } else { 0.26 },
                    &blobs,
                    reduce,
                ))
                .child(content)
        } else {
            div()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .bg(pal.bg_sidebar)
                .border_r_1()
                .border_color(pal.border)
                .child(content)
        }
    }
}

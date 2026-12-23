use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Sizable, StyledExt,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::lunar::lunar_short_label;
use day0_core::model::{CalendarColor, ScreenTimeRange, ViewMode};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::i18n::UiText;

impl Day0App {
    pub(crate) fn render_left_sidebar(
        &self,
        pal: Day0Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let show_lunar = self.prefs.show_lunar;
        let first_of_month = self.mini_month;
        let first_wd = first_of_month.weekday().num_days_from_monday() as i64;
        let grid_start = first_of_month - Duration::days(first_wd);
        // 收集迷你月历 42 天内每天最多 3 颗按日程色系排列的多色圆点（Calico 同款）
        let mut day_dots: HashMap<NaiveDate, Vec<CalendarColor>> = HashMap::with_capacity(42);
        for offset in 0..42 {
            let d = grid_start + Duration::days(offset);
            let mut cols: Vec<CalendarColor> = Vec::new();
            for ev in &self.events {
                if self.hidden_colors.contains(&ev.color) {
                    continue;
                }
                let hit = if ev.recurrence.is_recurring() {
                    ev.recurrence.matches_day(ev.start_date, d)
                } else {
                    d >= ev.start_date && d <= ev.end_date.max(ev.start_date)
                };
                if hit && cols.len() < 3 {
                    cols.push(ev.color);
                }
            }
            if !cols.is_empty() {
                day_dots.insert(d, cols);
            }
        }

        div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(pal.bg_sidebar)
            .border_r_1()
            .border_color(pal.border)
            .child(
                v_flex()
                    .w(px(228.0))
                    .h_full()
                    .p_3()
                    .gap_4()
                    // 迷你月历
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(pal.text_primary)
                                            .child(format!(
                                                "{}年{}月",
                                                first_of_month.year(),
                                                first_of_month.month()
                                            )),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .child(
                                                Button::new("mini-prev")
                                                    .ghost()
                                                    .xsmall()
                                                    .icon(IconName::ChevronLeft)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let prev =
                                                            this.mini_month - Duration::days(1);
                                                        this.mini_month = NaiveDate::from_ymd_opt(
                                                            prev.year(),
                                                            prev.month(),
                                                            1,
                                                        )
                                                        .unwrap_or(prev);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new("mini-next")
                                                    .ghost()
                                                    .xsmall()
                                                    .icon(IconName::ChevronRight)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let next =
                                                            this.mini_month + Duration::days(32);
                                                        this.mini_month = NaiveDate::from_ymd_opt(
                                                            next.year(),
                                                            next.month(),
                                                            1,
                                                        )
                                                        .unwrap_or(next);
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex().w_full().children(
                                    txt.mini_weekdays.into_iter().map(
                                        |wd| {
                                            div()
                                                .flex_1()
                                                .flex()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(pal.text_muted)
                                                .child(wd)
                                        },
                                    ),
                                ),
                            )
                            .child(v_flex().gap(px(2.0)).children((0..6).map(|week| {
                                h_flex().w_full().children((0..7).map(|wd| {
                                    let day = grid_start + Duration::days(week * 7 + wd);
                                    let in_month = day.month() == first_of_month.month();
                                    let is_today = day == self.today;
                                    let is_sel = day == self.selected_date;
                                    let dots = day_dots.get(&day).cloned().unwrap_or_default();
                                    let has_st_record = (self.prefs.view_mode
                                        == ViewMode::ScreenTime
                                        || self.prefs.grid_compare_screen_time)
                                        && self.screen_time.is_active_day(day);
                                    let lunar = if show_lunar {
                                        Some(lunar_short_label(day, lang))
                                    } else {
                                        None
                                    };
                                    div()
                                        .id(("mini-day", (week * 7 + wd) as usize))
                                        .flex_1()
                                        .h(px(if show_lunar { 32.0 } else { 26.0 }))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(if show_lunar { 8.0 } else { 999.0 }))
                                        .cursor_pointer()
                                        .bg(if is_today {
                                            pal.today_badge_bg
                                        } else if is_sel {
                                            pal.bg_pill
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|s| {
                                            if is_today {
                                                s
                                            } else {
                                                s.bg(pal.bg_hover)
                                            }
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.anchor_date = day;
                                            this.selected_date = day;
                                            this.screen_time.inspected = None;
                                            this.screen_time.bucket_menu_open = false;
                                            if day.month() != this.mini_month.month()
                                                || day.year() != this.mini_month.year()
                                            {
                                                this.mini_month = NaiveDate::from_ymd_opt(
                                                    day.year(),
                                                    day.month(),
                                                    1,
                                                )
                                                .unwrap_or(day);
                                            }
                                            if this.prefs.view_mode == ViewMode::ScreenTime {
                                                if matches!(
                                                    this.prefs.screen_time_range,
                                                    ScreenTimeRange::Month | ScreenTimeRange::Year
                                                ) {
                                                    this.set_screen_time_range(
                                                        ScreenTimeRange::Day,
                                                        cx,
                                                    );
                                                    return;
                                                }
                                                this.st_pending_scroll = true;
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if is_today {
                                                    pal.today_badge_fg
                                                } else if in_month {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                })
                                                .child(format!("{}", day.day())),
                                        )
                                        .when_some(lunar, |el, l| {
                                            el.child(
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
                                        .when((!dots.is_empty() || has_st_record) && !show_lunar, |el| {
                                            el.child(
                                                h_flex()
                                                    .mt(px(1.0))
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
                                                        self.prefs.view_mode
                                                            != ViewMode::ScreenTime,
                                                        |row| {
                                                            row.children(dots.into_iter().map(
                                                                |col| {
                                                                    let dot_c = if is_today {
                                                                        pal.today_badge_fg
                                                                            .alpha(0.88)
                                                                    } else {
                                                                        pal.card(
                                                                            col,
                                                                            self.prefs.dark_mode,
                                                                        )
                                                                        .bar
                                                                    };
                                                                    div()
                                                                        .w(px(3.5))
                                                                        .h(px(3.5))
                                                                        .rounded(px(999.0))
                                                                        .bg(dot_c)
                                                                },
                                                            ))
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
                                                    ),
                                            )
                                        })
                                }))
                            }))),
                    )
                    // 日历色系筛选
                    .child(
                        v_flex()
                            .gap_1p5()
                            .pt_2()
                            .border_t_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(pal.text_muted)
                                    .child(txt.calendar_categories),
                            )
                            .children(CalendarColor::ALL.into_iter().enumerate().map(
                                |(c_idx, col)| {
                                    let cc = pal.card(col, self.prefs.dark_mode);
                                    let visible = !self.hidden_colors.contains(&col);
                                    div()
                                        .id(("filter-color", c_idx))
                                        .h(px(28.0))
                                        .px_2()
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(pal.bg_hover))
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
                                                .text_color(if visible {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                })
                                                .child(col.label_for(lang)),
                                        )
                                },
                            )),
                    ),
            )
    }
}

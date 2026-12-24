use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{
    AppLang, GridScrollStep, MonthAdjacentEvents, MonthPastEvents, MonthScrollDirection,
    MonthSortOrder, ViewMode,
};
use day0_core::screen_time::BUCKET_GRANULARITIES;

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::glass::{glass_panel_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::smoothstep;

/// 侧边栏底部「视图选项」二级浮层标识。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMenuSub {
    MonthScroll,
    MonthAdjacent,
    MonthPast,
    MonthSort,
    MonthItemsCap,
    GridScrollStep,
    GridDays,
    GridDayEnd,
    GridPast,
    GridScreenTimeBucket,
}

impl Day0App {
    /// 左侧边栏底部向上箭头触发的「当前视图专属设置」浮层（即时预览，选中后不关闭以便连续试选）。
    pub(crate) fn render_view_options_menu(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let reduce = cx.reduce_motion();
        let is_open = self.view_menu_open;
        let t = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        let slide_y = (1.0 - t) * 8.0;
        let opacity = if reduce { t } else { smoothstep(0.0, 0.85, t) };

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(600.0);
        let vp_h = f32::from(vp.height).max(460.0);
        let menu_w = 264.0_f32;
        let view_mode = self.prefs.view_mode;

        let est_h: f32 = match view_mode {
            ViewMode::Month => 322.0,
            ViewMode::Grid => {
                if self.prefs.screen_time_enabled {
                    341.0
                } else {
                    271.0
                }
            }
            ViewMode::Year | ViewMode::Agenda => 94.0,
            ViewMode::ScreenTime => 108.0,
        };
        let menu_max_h = (vp_h - 68.0).max(180.0);
        let actual_menu_h = est_h.min(menu_max_h);

        let btn = self.view_menu_btn_bounds.get();
        let has_btn = f32::from(btn.size.width) > 4.0 && f32::from(btn.size.height) > 4.0;
        let left = if has_btn {
            (f32::from(btn.origin.x) - 18.0).clamp(10.0, (vp_w - menu_w - 10.0).max(10.0))
        } else {
            16.0
        };
        let menu_bottom = if has_btn {
            (vp_h - f32::from(btn.origin.y) + 8.0).clamp(12.0, (vp_h - 140.0).max(12.0))
        } else {
            52.0
        };
        let top =
            (vp_h - menu_bottom - actual_menu_h).clamp(48.0, (vp_h - actual_menu_h - 12.0).max(48.0));

        let surface_bg: Hsla = if is_glass {
            g.popover_bg
        } else {
            pal.bg_elevated
        };
        let surface_border: Hsla = if is_glass { g.border } else { pal.border };
        let divider_col: Hsla = if is_glass { g.divider } else { pal.grid_line };
        let row_hover: Hsla = if is_glass { g.row_hover } else { pal.bg_hover };
        let accent = pal.today_badge_bg;
        let active_sub = self.view_menu_sub;

        let caption = match view_mode {
            ViewMode::Month => txt.vm_scope_month,
            ViewMode::Grid => txt.vm_scope_grid,
            ViewMode::Year => txt.vm_scope_year,
            ViewMode::Agenda => txt.vm_scope_agenda,
            ViewMode::ScreenTime => txt.vm_scope_screen_time,
        };

        // 构造主菜单项并记录激活二级菜单的相对纵向偏移（外框 padding 6px + 标题行 26px = 32px）
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut active_sub_offset_y: f32 = 32.0;
        let mut cur_y: f32 = 32.0;

        let push_divider = |rows: &mut Vec<AnyElement>, cur_y: &mut f32| {
            rows.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(4.0))
                    .bg(divider_col)
                    .into_any_element(),
            );
            *cur_y += 9.0;
        };

        match view_mode {
            ViewMode::Month => {
                // 1. 滚动方向
                if active_sub == Some(ViewMenuSub::MonthScroll) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-scroll",
                    ViewMenuSub::MonthScroll,
                    txt.vm_month_scroll,
                    month_scroll_label(lang, self.prefs.month_scroll_direction),
                    active_sub == Some(ViewMenuSub::MonthScroll),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                // 2. 上个月和下个月的事件
                if active_sub == Some(ViewMenuSub::MonthAdjacent) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-adj",
                    ViewMenuSub::MonthAdjacent,
                    txt.vm_month_adjacent,
                    month_adjacent_label(lang, self.prefs.month_adjacent_events),
                    active_sub == Some(ViewMenuSub::MonthAdjacent),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                // 3. 过去的事件
                if active_sub == Some(ViewMenuSub::MonthPast) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-past",
                    ViewMenuSub::MonthPast,
                    txt.vm_month_past,
                    month_past_label(lang, self.prefs.month_past_events),
                    active_sub == Some(ViewMenuSub::MonthPast),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                push_divider(&mut rows, &mut cur_y);

                // 4. 标题：最多两行（勾选开关，点击即时刷新）
                rows.push(self.vm_check_row(
                    "vm-row-twolines",
                    self.prefs.month_title_two_lines,
                    txt.vm_month_two_lines,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.view_menu_sub = None;
                        this.set_month_title_two_lines(!this.prefs.month_title_two_lines, cx);
                    }),
                    cx,
                ));
                cur_y += 28.0;

                // 5. 时间置于标题后（与设置双向同步）
                rows.push(self.vm_check_row(
                    "vm-row-timeafter",
                    self.prefs.month_time_after_title,
                    txt.vm_month_time_after,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.view_menu_sub = None;
                        this.set_month_time_after_title(!this.prefs.month_time_after_title, cx);
                    }),
                    cx,
                ));
                cur_y += 28.0;

                push_divider(&mut rows, &mut cur_y);

                // 6. 排序顺序
                if active_sub == Some(ViewMenuSub::MonthSort) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-sort",
                    ViewMenuSub::MonthSort,
                    txt.vm_month_sort,
                    month_sort_label(lang, self.prefs.month_sort_order),
                    active_sub == Some(ViewMenuSub::MonthSort),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                // 7. 每日项目数量
                if active_sub == Some(ViewMenuSub::MonthItemsCap) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-cap",
                    ViewMenuSub::MonthItemsCap,
                    txt.vm_month_items_cap,
                    month_cap_label(lang, self.prefs.month_items_per_day),
                    active_sub == Some(ViewMenuSub::MonthItemsCap),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
            }
            ViewMode::Grid => {
                if active_sub == Some(ViewMenuSub::GridScrollStep) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-grid-step",
                    ViewMenuSub::GridScrollStep,
                    txt.vm_grid_scroll_step,
                    grid_step_label(txt, self.prefs.grid_scroll_step),
                    active_sub == Some(ViewMenuSub::GridScrollStep),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                if active_sub == Some(ViewMenuSub::GridDays) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-grid-days",
                    ViewMenuSub::GridDays,
                    txt.pref_days,
                    UiText::span_trigger_label(lang, self.prefs.days_count),
                    active_sub == Some(ViewMenuSub::GridDays),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                if active_sub == Some(ViewMenuSub::GridDayEnd) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-grid-end",
                    ViewMenuSub::GridDayEnd,
                    txt.pref_day_end,
                    UiText::day_end_option_label(lang, self.prefs.clamped_day_end_hour()),
                    active_sub == Some(ViewMenuSub::GridDayEnd),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                if active_sub == Some(ViewMenuSub::GridPast) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-grid-past",
                    ViewMenuSub::GridPast,
                    txt.vm_month_past,
                    month_past_label(lang, self.prefs.grid_past_events),
                    active_sub == Some(ViewMenuSub::GridPast),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
                cur_y += 42.0;

                push_divider(&mut rows, &mut cur_y);

                rows.push(self.vm_check_row(
                    "vm-row-grid-time-bot",
                    self.prefs.card_time_at_bottom,
                    txt.vm_grid_time_bottom,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.view_menu_sub = None;
                        this.set_card_time_at_bottom(!this.prefs.card_time_at_bottom, cx);
                    }),
                    cx,
                ));
                cur_y += 28.0;
                rows.push(self.vm_check_row(
                    "vm-row-grid-focus",
                    self.prefs.focus_mask,
                    txt.pref_fold_secondary,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.view_menu_sub = None;
                        this.prefs.focus_mask = !this.prefs.focus_mask;
                        this.store.save_prefs(&this.prefs);
                        cx.notify();
                    }),
                    cx,
                ));
                cur_y += 28.0;
                if self.prefs.screen_time_enabled {
                    rows.push(self.vm_check_row(
                        "vm-row-grid-compare",
                        self.prefs.grid_compare_screen_time,
                        txt.vm_grid_compare,
                        is_open,
                        row_hover,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.view_menu_sub = None;
                            this.toggle_grid_compare_screen_time(cx);
                        }),
                        cx,
                    ));
                    cur_y += 28.0;
                    if active_sub == Some(ViewMenuSub::GridScreenTimeBucket) {
                        active_sub_offset_y = cur_y;
                    }
                    rows.push(self.vm_sub_row(
                        "vm-row-grid-st-bucket",
                        ViewMenuSub::GridScreenTimeBucket,
                        txt.vm_grid_st_bucket,
                        st_bucket_current_label(
                            txt,
                            self.prefs.st_bucket_auto,
                            self.effective_screen_time_bucket_mins(),
                            self.prefs.screen_time_bucket_mins,
                        ),
                        active_sub == Some(ViewMenuSub::GridScreenTimeBucket),
                        is_open,
                        accent,
                        row_hover,
                        pal,
                        cx,
                    ));
                }
            }
            ViewMode::Year => {
                rows.push(self.vm_check_row(
                    "vm-row-yr-lunar",
                    self.prefs.show_lunar,
                    txt.menu_lunar,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.set_show_lunar(!this.prefs.show_lunar, cx);
                    }),
                    cx,
                ));
                rows.push(self.vm_check_row(
                    "vm-row-yr-focus",
                    self.prefs.focus_mask,
                    txt.pref_fold_secondary,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.prefs.focus_mask = !this.prefs.focus_mask;
                        this.store.save_prefs(&this.prefs);
                        cx.notify();
                    }),
                    cx,
                ));
            }
            ViewMode::Agenda => {
                rows.push(self.vm_check_row(
                    "vm-row-ag-lunar",
                    self.prefs.show_lunar,
                    txt.menu_lunar,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.set_show_lunar(!this.prefs.show_lunar, cx);
                    }),
                    cx,
                ));
                rows.push(self.vm_check_row(
                    "vm-row-ag-focus",
                    self.prefs.focus_mask,
                    txt.pref_fold_secondary,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.prefs.focus_mask = !this.prefs.focus_mask;
                        this.store.save_prefs(&this.prefs);
                        cx.notify();
                    }),
                    cx,
                ));
            }
            ViewMode::ScreenTime => {
                rows.push(self.vm_check_row(
                    "vm-row-st-away",
                    self.prefs.st_day_fold_away,
                    txt.st_fold_away,
                    is_open,
                    row_hover,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.view_menu_sub = None;
                        this.set_st_day_fold_away(!this.prefs.st_day_fold_away, cx);
                    }),
                    cx,
                ));
                cur_y += 28.0;
                if active_sub == Some(ViewMenuSub::GridScreenTimeBucket) {
                    active_sub_offset_y = cur_y;
                }
                rows.push(self.vm_sub_row(
                    "vm-row-st-bucket",
                    ViewMenuSub::GridScreenTimeBucket,
                    txt.vm_grid_st_bucket,
                    st_bucket_current_label(
                        txt,
                        self.prefs.st_bucket_auto,
                        self.effective_screen_time_bucket_mins(),
                        self.prefs.screen_time_bucket_mins,
                    ),
                    active_sub == Some(ViewMenuSub::GridScreenTimeBucket),
                    is_open,
                    accent,
                    row_hover,
                    pal,
                    cx,
                ));
            }
        }

        // 右侧弹出的二级选项浮层（点击任意选项即时刷新月视图，不关闭菜单方便连续尝试）
        let sub_panel = active_sub.and_then(|sub| {
            let sub_w = 152.0_f32;
            let items: Vec<AnyElement> = match sub {
                ViewMenuSub::MonthScroll => MonthScrollDirection::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, dir)| {
                        let active = self.prefs.month_scroll_direction == dir;
                        self.vm_sub_option(
                            ("vm-opt-scroll", i),
                            active,
                            month_scroll_label(lang, dir),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_month_scroll_direction(dir, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::MonthAdjacent => MonthAdjacentEvents::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, mode)| {
                        let active = self.prefs.month_adjacent_events == mode;
                        self.vm_sub_option(
                            ("vm-opt-adj", i),
                            active,
                            month_adjacent_label(lang, mode),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_month_adjacent_events(mode, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::MonthPast => MonthPastEvents::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, mode)| {
                        let active = self.prefs.month_past_events == mode;
                        self.vm_sub_option(
                            ("vm-opt-past", i),
                            active,
                            month_past_label(lang, mode),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_month_past_events(mode, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::MonthSort => MonthSortOrder::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, ord)| {
                        let active = self.prefs.month_sort_order == ord;
                        self.vm_sub_option(
                            ("vm-opt-sort", i),
                            active,
                            month_sort_label(lang, ord),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_month_sort_order(ord, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::MonthItemsCap => [0u8, 3, 4, 5, 6, 7, 8, 9, 10]
                    .into_iter()
                    .enumerate()
                    .map(|(i, cap)| {
                        let active = self.prefs.month_items_per_day == cap;
                        self.vm_sub_option(
                            ("vm-opt-cap", i),
                            active,
                            month_cap_label(lang, cap),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_month_items_per_day(cap, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::GridScrollStep => GridScrollStep::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, step)| {
                        let active = self.prefs.grid_scroll_step == step;
                        self.vm_sub_option(
                            ("vm-opt-gstep", i),
                            active,
                            grid_step_label(txt, step),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_grid_scroll_step(step, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::GridDays => [1usize, 3, 5, 7, 8, 14]
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| {
                        let active = self.prefs.days_count == n;
                        self.vm_sub_option(
                            ("vm-opt-gdays", i),
                            active,
                            UiText::span_trigger_label(lang, n),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_days_count(n, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::GridDayEnd => [24u8, 25, 26, 27, 28]
                    .into_iter()
                    .enumerate()
                    .map(|(i, end_h)| {
                        let active = self.prefs.clamped_day_end_hour() == end_h;
                        self.vm_sub_option(
                            ("vm-opt-gend", i),
                            active,
                            UiText::day_end_option_label(lang, end_h),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_day_end_hour(end_h, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::GridPast => MonthPastEvents::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, mode)| {
                        let active = self.prefs.grid_past_events == mode;
                        self.vm_sub_option(
                            ("vm-opt-gpast", i),
                            active,
                            month_past_label(lang, mode),
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_grid_past_events(mode, cx);
                            }),
                        )
                    })
                    .collect(),
                ViewMenuSub::GridScreenTimeBucket => {
                    let eff = self.effective_screen_time_bucket_mins();
                    let auto_compact = if eff >= 60 {
                        "1h".to_string()
                    } else {
                        format!("{eff}m")
                    };
                    let mut list: Vec<AnyElement> = Vec::with_capacity(BUCKET_GRANULARITIES.len() + 1);
                    list.push(self.vm_sub_option(
                        ("vm-opt-st-bucket", 0),
                        self.prefs.st_bucket_auto,
                        format!("{} ({auto_compact})", txt.st_bucket_auto),
                        is_open,
                        row_hover,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.set_screen_time_bucket_auto(cx);
                        }),
                    ));
                    for (i, m) in BUCKET_GRANULARITIES.into_iter().enumerate() {
                        let active =
                            !self.prefs.st_bucket_auto && self.prefs.screen_time_bucket_mins == m;
                        let lbl = if m >= 60 {
                            "1 h".to_string()
                        } else {
                            format!("{m} min")
                        };
                        list.push(self.vm_sub_option(
                            ("vm-opt-st-bucket", i + 1),
                            active,
                            lbl,
                            is_open,
                            row_hover,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_screen_time_bucket_mins(m, cx);
                            }),
                        ));
                    }
                    list
                }
            };
            if items.is_empty() {
                return None;
            }
            let sub_max_h = (vp_h - 68.0).max(140.0);
            let sub_h = (items.len() as f32 * 28.0 + 10.0).min(sub_max_h);
            let raw_sub_left = left + menu_w + 3.0;
            let sub_left = if raw_sub_left + sub_w + 10.0 <= vp_w {
                raw_sub_left
            } else {
                (left - sub_w - 3.0).max(10.0)
            };
            let sub_top = (top + active_sub_offset_y)
                .clamp(48.0, (vp_h - sub_h - 12.0).max(48.0));

            Some(
                v_flex()
                    .id("view-menu-submenu")
                    .absolute()
                    .left(px(sub_left))
                    .top(px(sub_top + slide_y))
                    .w(px(sub_w))
                    .max_h(px(sub_max_h))
                    .p(px(5.0))
                    .rounded(px(12.0))
                    .bg(surface_bg)
                    .border_1()
                    .border_color(surface_border)
                    .when(is_glass, |el| el.shadow(glass_panel_shadows(&g)))
                    .when(!is_glass, |el| el.shadow_xl())
                    .opacity(opacity)
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .child(
                        div()
                            .id("view-menu-submenu-scroll")
                            .w_full()
                            .max_h(px((sub_max_h - 10.0).max(120.0)))
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().children(items)),
                    )
                    .when(is_glass, |el| el.child(render_glass_top_rim(10.0, g.rim_light)))
                    .into_any_element(),
            )
        });

        div()
            .id("view-options-backdrop")
            .absolute()
            .inset_0()
            .when(is_open, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.close_view_menu(cx);
                    }),
                )
            })
            .child(
                v_flex()
                    .id("view-options-card")
                    .absolute()
                    .left(px(left))
                    .bottom(px(menu_bottom - slide_y))
                    .w(px(menu_w))
                    .max_h(px(menu_max_h))
                    .p(px(6.0))
                    .rounded(px(14.0))
                    .bg(surface_bg)
                    .border_1()
                    .border_color(surface_border)
                    .when(is_glass, |el| el.shadow(glass_panel_shadows(&g)))
                    .when(!is_glass, |el| el.shadow_xl())
                    .opacity(opacity)
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    // 顶部克制范围说明
                    .child(
                        div()
                            .w_full()
                            .h(px(26.0))
                            .flex_shrink_0()
                            .px_2p5()
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .text_color(pal.text_muted)
                            .child(caption),
                    )
                    .child(
                        div()
                            .id("view-options-scroll")
                            .w_full()
                            .max_h(px((menu_max_h - 38.0).max(120.0)))
                            .overflow_y_scrollbar()
                            .child(v_flex().w_full().children(rows)),
                    )
                    .when(is_glass, |el| el.child(render_glass_top_rim(12.0, g.rim_light))),
            )
            .when_some(sub_panel, |el, sub| el.child(sub))
    }

    #[allow(clippy::too_many_arguments)]
    fn vm_sub_row(
        &self,
        id: &'static str,
        sub: ViewMenuSub,
        title: &'static str,
        current_value: String,
        active: bool,
        is_open: bool,
        accent: Hsla,
        row_hover: Hsla,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .w_full()
            .h(px(42.0))
            .px_2p5()
            .rounded(px(8.0))
            .bg(if active {
                accent
            } else {
                gpui::transparent_black()
            })
            .items_center()
            .justify_between()
            .gap_2()
            .when(is_open, |el| {
                el.cursor_pointer()
                    .when(!active, |e| e.hover(move |s| s.bg(row_hover)))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.view_menu_sub != Some(sub) {
                            this.view_menu_sub = Some(sub);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view_menu_sub = if this.view_menu_sub == Some(sub) {
                            None
                        } else {
                            Some(sub)
                        };
                        cx.notify();
                    }))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .pl(px(18.0))
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(if active {
                                gpui::white().into()
                            } else {
                                pal.text_primary
                            })
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(if active {
                                gpui::white().alpha(0.82)
                            } else {
                                pal.text_muted
                            })
                            .truncate()
                            .child(current_value),
                    ),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(px(12.5))
                    .text_color(if active {
                        gpui::white()
                    } else {
                        pal.text_muted
                    }),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn vm_check_row(
        &self,
        id: &'static str,
        checked: bool,
        label: &'static str,
        is_open: bool,
        row_hover: Hsla,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .w_full()
            .h(px(28.0))
            .px_2p5()
            .rounded(px(8.0))
            .items_center()
            .gap(px(6.0))
            .when(is_open, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(row_hover))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if *hovered && this.view_menu_sub.is_some() {
                            this.view_menu_sub = None;
                            cx.notify();
                        }
                    }))
                    .on_click(on_click)
            })
            .child(
                div()
                    .w(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |el| {
                        el.child(
                            Icon::new(IconName::Check)
                                .size(px(12.0))
                                .text_color(pal.text_primary),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn vm_sub_option(
        &self,
        id: (&'static str, usize),
        checked: bool,
        label: String,
        is_open: bool,
        row_hover: Hsla,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .w_full()
            .h(px(28.0))
            .px_2()
            .rounded(px(7.0))
            .items_center()
            .gap(px(6.0))
            .when(is_open, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(row_hover))
                    .on_click(on_click)
            })
            .child(
                div()
                    .w(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |el| {
                        el.child(
                            Icon::new(IconName::Check)
                                .size(px(12.0))
                                .text_color(pal.today_badge_bg),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(label),
            )
            .into_any_element()
    }
}

fn st_bucket_current_label(txt: UiText, auto: bool, eff_mins: u16, fixed_mins: u16) -> String {
    if auto {
        let compact = if eff_mins >= 60 {
            "1h".to_string()
        } else {
            format!("{eff_mins}m")
        };
        format!("{} ({compact})", txt.st_bucket_auto)
    } else if fixed_mins >= 60 {
        "1 h".to_string()
    } else {
        format!("{fixed_mins} min")
    }
}

fn grid_step_label(txt: UiText, step: GridScrollStep) -> String {
    match step {
        GridScrollStep::OneDay => txt.grid_step_one_day,
        GridScrollStep::HalfPage => txt.grid_step_half_page,
        GridScrollStep::Page => txt.grid_step_page,
    }
    .to_string()
}

fn month_scroll_label(lang: AppLang, dir: MonthScrollDirection) -> String {
    match (lang, dir) {
        (AppLang::Zh, MonthScrollDirection::Vertical) => "上下",
        (AppLang::Zh, MonthScrollDirection::Horizontal) => "左右",
        (AppLang::Ja, MonthScrollDirection::Vertical) => "上下",
        (AppLang::Ja, MonthScrollDirection::Horizontal) => "左右",
    }
    .to_string()
}

fn month_adjacent_label(lang: AppLang, mode: MonthAdjacentEvents) -> String {
    match (lang, mode) {
        (AppLang::Zh, MonthAdjacentEvents::Show) => "显示",
        (AppLang::Zh, MonthAdjacentEvents::Fade) => "淡出",
        (AppLang::Zh, MonthAdjacentEvents::Hide) => "隐藏",
        (AppLang::Ja, MonthAdjacentEvents::Show) => "表示",
        (AppLang::Ja, MonthAdjacentEvents::Fade) => "薄く表示",
        (AppLang::Ja, MonthAdjacentEvents::Hide) => "非表示",
    }
    .to_string()
}

fn month_past_label(lang: AppLang, mode: MonthPastEvents) -> String {
    match (lang, mode) {
        (AppLang::Zh, MonthPastEvents::Normal) => "正常",
        (AppLang::Zh, MonthPastEvents::Dim) => "半透明",
        (AppLang::Zh, MonthPastEvents::Gray) => "灰色",
        (AppLang::Ja, MonthPastEvents::Normal) => "標準",
        (AppLang::Ja, MonthPastEvents::Dim) => "半透明",
        (AppLang::Ja, MonthPastEvents::Gray) => "グレー",
    }
    .to_string()
}

fn month_sort_label(lang: AppLang, order: MonthSortOrder) -> String {
    match (lang, order) {
        (AppLang::Zh, MonthSortOrder::Time) => "时间",
        (AppLang::Zh, MonthSortOrder::Color) => "颜色",
        (AppLang::Zh, MonthSortOrder::Title) => "标题",
        (AppLang::Zh, MonthSortOrder::Calendar) => "日历",
        (AppLang::Ja, MonthSortOrder::Time) => "時刻",
        (AppLang::Ja, MonthSortOrder::Color) => "カラー",
        (AppLang::Ja, MonthSortOrder::Title) => "タイトル",
        (AppLang::Ja, MonthSortOrder::Calendar) => "カレンダー",
    }
    .to_string()
}

fn month_cap_label(lang: AppLang, cap: u8) -> String {
    match (lang, cap) {
        (AppLang::Zh, 0) => "全部".to_string(),
        (AppLang::Zh, n) => format!("{n} 项"),
        (AppLang::Ja, 0) => "すべて".to_string(),
        (AppLang::Ja, n) => format!("{n}件"),
    }
}

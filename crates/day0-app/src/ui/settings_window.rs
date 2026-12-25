use gpui::{
    AnyElement, Context, CursorStyle, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window, div, img,
    prelude::FluentBuilder, px, relative, rgb,
};
use crate::kit::spring;
use crate::kit::{
    Icon, Sizable, StyledExt, h_flex, input::Input, scroll::ScrollableElement, slider::Slider,
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::backup::{BackupInterval, RestoreMode};
use day0_core::model::{
    AppLang, CalendarColor, CardStyle, ColorScheme, GridScrollStep, UiTheme, ViewMode,
};
use day0_core::storage::{custom_data_dir, env_data_dir_override};

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::app::{DEFAULT_HOUR_HEIGHT, Day0App};
use crate::ui::backup_sync::{format_relative_time, resolve_backups_dir_for_db};
use crate::ui::conflict_sheet::{CONFLICT_AMBER, conflict_amber_text};
use crate::ui::glass::{
    glass_capsule_shadows, glass_panel_shadows, render_glass_ambient_layer, render_glass_top_rim,
};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, SPRING_REEL, cascade_in, smoothstep};
use crate::ui::updater::UpdateStatus;

const WIN_W: f32 = 592.0;
const LABEL_COL_W: f32 = 114.0;
const DAY_OPTIONS: [usize; 6] = [1, 3, 5, 7, 8, 14];
const GITHUB_REPO_URL: &str = "https://github.com/hoangmaituan882-hue/Day0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Calendar,
    Privacy,
    Appearance,
    Sync,
    Data,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Calendar,
        Self::Privacy,
        Self::Appearance,
        Self::Sync,
        Self::Data,
        Self::About,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Calendar => 1,
            Self::Privacy => 2,
            Self::Appearance => 3,
            Self::Sync => 4,
            Self::Data => 5,
            Self::About => 6,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Calendar => IconName::Calendar,
            Self::Privacy => IconName::Hand,
            Self::Appearance => IconName::Contrast,
            Self::Sync => IconName::Cloud,
            Self::Data => IconName::Database,
            Self::About => IconName::Info,
        }
    }

    pub fn label(self, txt: UiText) -> &'static str {
        match self {
            Self::General => txt.tab_general,
            Self::Calendar => txt.tab_calendar,
            Self::Privacy => txt.tab_privacy,
            Self::Appearance => txt.tab_appearance,
            Self::Sync => txt.tab_sync,
            Self::Data => txt.tab_data,
            Self::About => txt.tab_about,
        }
    }
}

impl Day0App {
    /// macOS 原生风格设置窗口（居中浮窗，支持标题栏拖拽移动、顶部图标工具栏、珊瑚橙高亮与双列偏好表单）。
    pub(crate) fn render_settings_window(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let reduce = cx.reduce_motion();
        let active_tab = self.prefs_tab;
        let dragging = self.prefs_drag.is_some();

        let tab_elapsed = self.prefs_tab_at.map(|t| t.elapsed().as_secs_f32());
        if !reduce && tab_elapsed.is_some_and(|e| e < 0.45) {
            window.request_animation_frame();
        }

        // 顶部图标栏选中底卡弹簧滑动（复用 SPRING_CONTROL 320ms）
        let tab_slide = spring(
            "day0-prefs-tab-slide",
            active_tab.index() as f32,
            SPRING_CONTROL,
            window,
            cx,
        );
        let is_glass = self.is_glass();
        let g = pal.glass(dark);

        let is_open = self.prefs_window_open;
        let win_size = window.viewport_size();
        let win_w = f32::from(win_size.width).max(600.0);
        let win_h = f32::from(win_size.height).max(460.0);
        let est_h = match active_tab {
            SettingsTab::General => 296.0,
            SettingsTab::Calendar => {
                if self.prefs.weather_enabled {
                    520.0
                } else {
                    468.0
                }
            }
            SettingsTab::Privacy => 360.0,
            SettingsTab::Appearance => 540.0,
            SettingsTab::Sync => {
                let extra_icloud = if self.sync_provider_tab == 1 && self.icloud_cfg.is_connected() {
                    (self.icloud_cfg.calendars.len().min(4) as f32) * 30.0
                } else {
                    0.0
                };
                420.0
                    + extra_icloud
                    + (self.google_cfg.ics_feeds.len().min(4) as f32) * 30.0
            }
            SettingsTab::Data => {
                let extra_restore = if self.backup_runtime.pending_restore.is_some() {
                    68.0
                } else {
                    0.0
                };
                let extra_conflict = if self.backup_cfg.server_enabled
                    && self.backup_runtime.pending_conflict.is_some()
                {
                    74.0
                } else {
                    0.0
                };
                let extra_snaps = if self.backup_runtime.snapshots_open {
                    let rows = self.backup_runtime.local_snapshots.len().clamp(1, 5) as f32;
                    rows * 30.0 + 16.0
                } else {
                    0.0
                };
                let extra_server = if self.backup_cfg.server_enabled {
                    132.0
                } else {
                    0.0
                };
                let extra_st = if self.prefs.screen_time_enabled {
                    96.0
                } else {
                    0.0
                };
                436.0 + extra_restore + extra_conflict + extra_snaps + extra_server + extra_st
            }
            SettingsTab::About => 430.0,
        };
        let shell_w = WIN_W.min((win_w - 24.0).max(460.0));
        let max_body_h = (win_h - 172.0).clamp(240.0, 520.0);
        let shell_h = est_h.min(max_body_h + 102.0);
        let max_top = (win_h - shell_h - 16.0).max(42.0);
        let base_left = ((win_w - shell_w) * 0.5).max(12.0);
        let base_top = (win_h * 0.16).clamp(42.0, max_top);
        let cur_left = (base_left + f32::from(self.prefs_offset.x))
            .clamp(12.0, (win_w - shell_w - 12.0).max(12.0));
        let cur_top = (base_top + f32::from(self.prefs_offset.y)).clamp(42.0, max_top);

        let ot = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        let slide_y = (1.0 - ot) * 10.0;
        let opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.82, ot)
        };

        let header_bg: Hsla = if is_glass {
            g.chrome_bg
        } else if dark {
            rgb(0x202126).into()
        } else {
            rgb(0xfafafa).into()
        };
        let body_bg: Hsla = if is_glass {
            g.popover_bg
        } else if dark {
            rgb(0x18191d).into()
        } else {
            gpui::white().into()
        };
        let active_tile_bg: Hsla = if is_glass {
            g.pill_thumb
        } else if dark {
            gpui::white().alpha(0.10)
        } else {
            gpui::white().into()
        };
        let pill_bg: Hsla = if is_glass {
            g.pill_track
        } else if dark {
            gpui::white().alpha(0.07)
        } else {
            pal.bg_pill
        };
        let thumb_bg: Hsla = if is_glass {
            g.pill_thumb
        } else if dark {
            gpui::white().alpha(0.16)
        } else {
            gpui::white().into()
        };
        let accent = pal.today_badge_bg;

        // 仅按当前激活标签按需驱动对应分段弹簧，避免每帧空跑非活跃标签的 12 组弹簧状态机
        let body_content = match active_tab {
            SettingsTab::General => {
                let lang_slide = spring(
                    "day0-prefs-lang-slide",
                    if lang == AppLang::Ja { 1.0_f32 } else { 0.0_f32 },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                self.render_tab_general(lang_slide, pill_bg, thumb_bg, tab_elapsed, txt, pal, cx)
            }
            SettingsTab::Calendar => {
                let view_slide = spring(
                    "day0-prefs-view-slide",
                    match self.prefs.view_mode {
                        ViewMode::Grid | ViewMode::Month | ViewMode::Year => 0.0_f32,
                        ViewMode::Agenda => 1.0_f32,
                        ViewMode::ScreenTime => 2.0_f32,
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let month_time_slide = spring(
                    "day0-prefs-month-time-slide",
                    if self.prefs.month_time_after_title {
                        1.0_f32
                    } else {
                        0.0_f32
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let grid_step_slide = spring(
                    "day0-prefs-grid-step-slide",
                    self.prefs.grid_scroll_step.index() as f32,
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                self.render_tab_calendar(
                    view_slide,
                    month_time_slide,
                    grid_step_slide,
                    pill_bg,
                    thumb_bg,
                    accent,
                    tab_elapsed,
                    txt,
                    pal,
                    cx,
                )
            }
            SettingsTab::Privacy => {
                self.render_tab_privacy(accent, tab_elapsed, txt, pal, cx)
            }
            SettingsTab::Appearance => {
                let theme_slide = spring(
                    "day0-prefs-theme-slide",
                    if dark { 1.0_f32 } else { 0.0_f32 },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let ui_theme_slide = spring(
                    "day0-prefs-ui-theme-slide",
                    if is_glass { 1.0_f32 } else { 0.0_f32 },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let corners_slide = spring(
                    "day0-prefs-corners-slide",
                    if self.prefs.sharp_card_corners {
                        1.0_f32
                    } else {
                        0.0_f32
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let card_time_slide = spring(
                    "day0-prefs-card-time-slide",
                    if self.prefs.card_time_at_bottom {
                        1.0_f32
                    } else {
                        0.0_f32
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                self.render_tab_appearance(
                    theme_slide,
                    ui_theme_slide,
                    corners_slide,
                    card_time_slide,
                    pill_bg,
                    thumb_bg,
                    accent,
                    tab_elapsed,
                    txt,
                    pal,
                    cx,
                )
            }
            SettingsTab::Sync => {
                let sync_provider_slide = spring(
                    "day0-prefs-sync-provider-slide",
                    if self.sync_provider_tab == 1 {
                        1.0_f32
                    } else {
                        0.0_f32
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                self.render_tab_sync(
                    sync_provider_slide,
                    pill_bg,
                    thumb_bg,
                    accent,
                    tab_elapsed,
                    txt,
                    pal,
                    cx,
                )
            }
            SettingsTab::Data => {
                let backup_interval_slide = spring(
                    "day0-prefs-backup-interval-slide",
                    self.backup_cfg.interval.index() as f32,
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                let backup_server_slide = spring(
                    "day0-prefs-backup-server-slide",
                    if self.backup_cfg.server_enabled {
                        1.0_f32
                    } else {
                        0.0_f32
                    },
                    SPRING_CONTROL,
                    window,
                    cx,
                );
                self.render_tab_data(
                    backup_interval_slide,
                    backup_server_slide,
                    pill_bg,
                    thumb_bg,
                    accent,
                    tab_elapsed,
                    txt,
                    pal,
                    cx,
                )
            }
            SettingsTab::About => self.render_tab_about(pill_bg, accent, tab_elapsed, txt, pal, cx),
        };

        div()
            .id("prefs-window-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().alpha(if dark { 0.36 * ot } else { 0.14 * ot }))
            .when(is_open, |el| {
                el.occlude()
                    .on_mouse_move(cx.listener(Self::on_prefs_drag_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_settings_window(window, cx);
                        }),
                    )
            })
            .child(
                v_flex()
                    .id("prefs-window-shell")
                    .absolute()
                    .left(px(cur_left))
                    .top(px(cur_top + slide_y))
                    .w(px(shell_w))
                    .rounded(px(16.0))
                    .bg(body_bg)
                    .border_1()
                    .border_color(if is_glass {
                        g.border
                    } else if dark {
                        gpui::white().alpha(0.12)
                    } else {
                        gpui::black().alpha(0.11)
                    })
                    .when(is_glass, |el| {
                        el.shadow(glass_panel_shadows(&g))
                            .child(render_glass_ambient_layer(
                                cur_left,
                                cur_top + slide_y,
                                shell_w,
                                shell_h,
                                16.0,
                                44.0,
                                if dark { 0.30 } else { 0.34 },
                                &self.glass_blobs.borrow(),
                                reduce,
                            ))
                    })
                    .when(!is_glass, |el| el.shadow_xl())
                    .overflow_hidden()
                    .opacity(opacity)
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_move(cx.listener(Self::on_prefs_drag_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    // ─── 1. macOS 设置窗口顶栏 + 水平图标工具栏（rounded_t 贴合外框圆角，彻底消除上方直角） ───
                    .child(
                        v_flex()
                            .relative()
                            .w_full()
                            .rounded_t(px(15.0))
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(if is_glass { g.divider } else { pal.border })
                            // 标题行（可拖拽移动窗口）
                            .child(
                                h_flex()
                                    .id("prefs-titlebar")
                                    .relative()
                                    .w_full()
                                    .h(px(34.0))
                                    .px_3p5()
                                    .items_center()
                                    .justify_between()
                                    .cursor(if dragging {
                                        CursorStyle::ClosedHand
                                    } else {
                                        CursorStyle::OpenHand
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.prefs_drag = Some((ev.position, this.prefs_offset));
                                            cx.notify();
                                        }),
                                    )
                                    // 居中当前标签大标题（先绘置底，绝不遮挡左上红点关闭热区）
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(pal.text_primary)
                                            .child(active_tab.label(txt)),
                                    )
                                    // 左上角 macOS 三圆点（红点置顶可点击关闭）
                                    .child(
                                        h_flex()
                                            .relative()
                                            .items_center()
                                            .gap(px(7.5))
                                            .child(
                                                div()
                                                    .id("prefs-close-dot")
                                                    .w(px(12.0))
                                                    .h(px(12.0))
                                                    .rounded(px(999.0))
                                                    .bg(rgb(0xff5f57))
                                                    .hover(|s| s.bg(rgb(0xe04840)))
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, _, cx| cx.stop_propagation(),
                                                    )
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.close_settings_window(window, cx);
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .w(px(12.0))
                                                    .h(px(12.0))
                                                    .rounded(px(999.0))
                                                    .bg(if dark {
                                                        gpui::white().alpha(0.14)
                                                    } else {
                                                        gpui::black().alpha(0.11)
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w(px(12.0))
                                                    .h(px(12.0))
                                                    .rounded(px(999.0))
                                                    .bg(if dark {
                                                        gpui::white().alpha(0.14)
                                                    } else {
                                                        gpui::black().alpha(0.11)
                                                    }),
                                            ),
                                    )
                                    .child(div().w(px(52.0))),
                            )
                            // 图标分段工具栏（选中项珊瑚橙图标 + 文字，白色浮起卡片弹簧跟随）
                            .child(
                                div().px_3().pb_2p5().pt_0p5().child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(56.0))
                                        .flex()
                                        .items_center()
                                        // 滑动浮起白底卡片（按 7 个标签精确居中分配槽位）
                                        .child({
                                            let n = SettingsTab::ALL.len() as f32;
                                            let slot = 1.0 / n;
                                            div()
                                                .absolute()
                                                .top(px(1.0))
                                                .bottom(px(1.0))
                                                .left(relative(
                                                    tab_slide.clamp(0.0, n - 1.0) * slot + 0.008,
                                                ))
                                                .w(relative(slot - 0.016))
                                                .rounded(px(10.0))
                                                .bg(active_tile_bg)
                                                .border_1()
                                                .border_color(if dark {
                                                    gpui::white().alpha(0.08)
                                                } else {
                                                    gpui::black().alpha(0.06)
                                                })
                                                .shadow_xs()
                                        })
                                        .children(SettingsTab::ALL.into_iter().map(|tab| {
                                            let selected = tab == active_tab;
                                            let has_update_dot = tab == SettingsTab::About
                                                && self.updater.has_unskipped_update(
                                                    &self.prefs.skipped_update_version,
                                                );
                                            let has_conflict_dot = tab == SettingsTab::Data
                                                && self.backup_runtime.pending_conflict.is_some();
                                            let fg = if selected {
                                                accent
                                            } else {
                                                pal.text_secondary
                                            };
                                            v_flex()
                                                .id(("prefs-tab", tab.index()))
                                                .relative()
                                                .flex_1()
                                                .min_w_0()
                                                .px_0p5()
                                                .h_full()
                                                .rounded(px(10.0))
                                                .items_center()
                                                .justify_center()
                                                .gap(px(4.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_settings_tab(tab, cx);
                                                }))
                                                .child(
                                                    div()
                                                        .relative()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            Icon::new(tab.icon())
                                                                .size(px(20.0))
                                                                .text_color(fg),
                                                        )
                                                        .when(has_update_dot, |el| {
                                                            el.child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(-2.0))
                                                                    .right(px(-3.0))
                                                                    .w(px(6.5))
                                                                    .h(px(6.5))
                                                                    .rounded(px(999.0))
                                                                    .bg(accent),
                                                            )
                                                        })
                                                        .when(has_conflict_dot, |el| {
                                                            el.child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(-2.0))
                                                                    .right(px(-3.0))
                                                                    .w(px(6.5))
                                                                    .h(px(6.5))
                                                                    .rounded(px(999.0))
                                                                    .bg(rgb(CONFLICT_AMBER)),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .max_w_full()
                                                        .truncate()
                                                        .text_size(px(11.0))
                                                        .font_medium()
                                                        .text_color(fg)
                                                        .child(tab.label(txt)),
                                                )
                                        })),
                                ),
                            ),
                    )
                    // ─── 2. 右对齐标签 + 左对齐控件的经典 macOS 偏好表单区（超高自适应滚动防 14 寸屏裁切） ───
                    .child(
                        div()
                            .id("prefs-body-scroll")
                            .relative()
                            .w_full()
                            .max_h(px(max_body_h))
                            .overflow_y_scrollbar()
                            .px_6()
                            .py_5()
                            .child(body_content),
                    )
                    .when(is_glass, |el| el.child(render_glass_top_rim(12.0, g.rim_light))),
            )
    }

    fn pref_divider(&self, pal: Day0Palette) -> AnyElement {
        div()
            .w_full()
            .h(px(1.0))
            .my(px(2.0))
            .bg(pal.grid_line)
            .into_any_element()
    }

    fn pref_row(
        &self,
        label: &str,
        row_idx: usize,
        elapsed: Option<f32>,
        reduce: bool,
        pal: Day0Palette,
        control: impl IntoElement,
    ) -> AnyElement {
        let (dy, op) = cascade_in(elapsed, row_idx, 0.026, 5.0, reduce);
        h_flex()
            .relative()
            .top(px(dy))
            .opacity(op)
            .w_full()
            .items_start()
            .gap_3p5()
            .child(
                div()
                    .w(px(LABEL_COL_W))
                    .flex_shrink_0()
                    .pt(px(4.0))
                    .flex()
                    .justify_end()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_secondary)
                    .child(format!("{label}：")),
            )
            .child(div().flex_1().min_w_0().child(control))
            .into_any_element()
    }

    /// 1:1 复刻参考图中的珊瑚橙圆角方框勾选控件。
    #[allow(clippy::too_many_arguments)]
    fn mac_checkbox(
        &self,
        id: (&'static str, usize),
        checked: bool,
        label: String,
        dot_color: Option<Hsla>,
        accent: Hsla,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .h(px(24.0))
            .items_center()
            .gap_2()
            .cursor_pointer()
            .on_click(on_click)
            .child(
                div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded(px(4.5))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if checked {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .border_1()
                    .border_color(if checked { accent } else { pal.border })
                    .when(checked, |el| {
                        el.child(
                            Icon::new(IconName::Check)
                                .size(px(11.0))
                                .text_color(gpui::white()),
                        )
                    }),
            )
            .when_some(dot_color, |el, dc| {
                el.child(div().w(px(8.0)).h(px(8.0)).rounded(px(999.0)).bg(dc))
            })
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_general(
        &self,
        lang_slide: f32,
        pill_bg: Hsla,
        thumb_bg: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;

        v_flex()
            .gap_4()
            .child(self.pref_row(
                txt.menu_language,
                0,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + lang_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(AppLang::ALL.into_iter().enumerate().map(|(i, code)| {
                        let active = lang == code;
                        div()
                            .id(("prefs-lang", i))
                            .relative()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_xs()
                            .font_medium()
                            .text_color(if active {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_language(code, window, cx);
                            }))
                            .child(code.native_name())
                    })),
            ))
            .child(self.pref_row(
                txt.menu_shortcuts,
                1,
                elapsed,
                reduce,
                pal,
                v_flex()
                    .w(px(240.0))
                    .p_2p5()
                    .rounded(px(10.0))
                    .bg(pill_bg)
                    .gap(px(5.0))
                    .children(txt.shortcuts.into_iter().map(|(keys, desc)| {
                        h_flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .child(div().text_color(pal.text_secondary).child(desc))
                            .child(
                                div()
                                    .px_1p5()
                                    .py(px(1.0))
                                    .rounded(px(4.5))
                                    .bg(pal.bg_elevated)
                                    .text_size(px(10.5))
                                    .font_medium()
                                    .text_color(pal.text_primary)
                                    .child(keys),
                            )
                    })),
            ))
            .child(self.pref_row(
                txt.pref_onboarding,
                2,
                elapsed,
                reduce,
                pal,
                h_flex().child(
                    div()
                        .id("prefs-replay-onboarding")
                        .h(px(28.0))
                        .px_3()
                        .rounded(px(8.0))
                        .bg(pill_bg)
                        .hover(|s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_medium()
                        .text_color(pal.text_primary)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.replay_onboarding(cx);
                        }))
                        .child(
                            Icon::new(IconName::Play)
                                .size(px(12.0))
                                .text_color(pal.today_badge_bg),
                        )
                        .child(txt.pref_replay_onboarding),
                ),
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_calendar(
        &self,
        view_slide: f32,
        month_time_slide: f32,
        grid_step_slide: f32,
        pill_bg: Hsla,
        thumb_bg: Hsla,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;

        v_flex()
            .gap_3p5()
            .child(self.pref_row(
                txt.pref_days,
                0,
                elapsed,
                reduce,
                pal,
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .children(DAY_OPTIONS.into_iter().map(|n| {
                        let active = self.prefs.days_count == n;
                        div()
                            .id(("prefs-days", n))
                            .h(px(26.0))
                            .px_2p5()
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if active { accent } else { pill_bg })
                            .text_xs()
                            .font_semibold()
                            .text_color(if active {
                                gpui::white().into()
                            } else {
                                pal.text_primary
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_days_count(n, cx);
                            }))
                            .child(UiText::span_trigger_label(lang, n))
                    })),
            ))
            .child(self.pref_row(
                txt.pref_day_end,
                1,
                elapsed,
                reduce,
                pal,
                {
                    let cur_end_h = self.prefs.clamped_day_end_hour();
                    let end_readout = if cur_end_h <= 24 {
                        "24:00".to_string()
                    } else {
                        format!("+{}", cur_end_h - 24)
                    };
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_start()
                        .gap_2p5()
                        .child(
                            Slider::new(&self.day_end_slider)
                                .flex_1()
                                .min_w_0()
                                .max_w(px(236.0))
                                .ticks(5)
                                .accent(accent)
                                .allow_unclipped_overlay(self.prefs_window_open)
                                .format_value(|v| {
                                    let h = v.round() as u8;
                                    if h <= 24 {
                                        "24:00".to_string()
                                    } else {
                                        format!("+{}", h - 24)
                                    }
                                }),
                        )
                        .child(
                            div()
                                .mt(px(1.5))
                                .min_w(px(46.0))
                                .h(px(22.0))
                                .px_2()
                                .rounded(px(6.5))
                                .bg(pill_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .text_xs()
                                .font_semibold()
                                .text_color(pal.text_secondary)
                                .child(end_readout),
                        )
                },
            ))
            .child(self.pref_row(
                txt.vm_grid_scroll_step,
                2,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(234.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + grid_step_slide.clamp(0.0, 2.0) * 76.33))
                            .w(px(76.33))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (GridScrollStep::OneDay, txt.grid_step_one_day),
                            (GridScrollStep::HalfPage, txt.grid_step_half_page),
                            (GridScrollStep::Page, txt.grid_step_page),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (step, label))| {
                            let active = self.prefs.grid_scroll_step == step;
                            div()
                                .id(("prefs-grid-step", i))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_grid_scroll_step(step, cx);
                                }))
                                .child(label)
                        }),
                    ),
            ))
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.pref_view_mode,
                3,
                elapsed,
                reduce,
                pal,
                {
                    let st_enabled = self.prefs.screen_time_enabled;
                    let items: Vec<(ViewMode, &'static str)> = if st_enabled {
                        vec![
                            (ViewMode::Grid, txt.pref_view_grid),
                            (ViewMode::Agenda, txt.pref_view_agenda),
                            (ViewMode::ScreenTime, txt.pref_view_screen_time),
                        ]
                    } else {
                        vec![
                            (ViewMode::Grid, txt.pref_view_grid),
                            (ViewMode::Agenda, txt.pref_view_agenda),
                        ]
                    };
                    div()
                        .relative()
                        .w(px(if st_enabled { 234.0 } else { 158.0 }))
                        .h(px(28.0))
                        .p(px(2.5))
                        .rounded(px(9.0))
                        .bg(pill_bg)
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .absolute()
                                .top(px(2.5))
                                .bottom(px(2.5))
                                .left(px(if st_enabled {
                                    2.5 + view_slide.clamp(0.0, 2.0) * 76.33
                                } else {
                                    2.5 + view_slide.clamp(0.0, 1.0) * 76.5
                                }))
                                .w(px(if st_enabled { 76.33 } else { 76.5 }))
                                .rounded(px(7.0))
                                .bg(thumb_bg)
                                .shadow_xs(),
                        )
                        .children(items.into_iter().enumerate().map(|(i, (mode, label))| {
                            let active = self.prefs.view_mode == mode
                                || (mode == ViewMode::Grid
                                    && matches!(
                                        self.prefs.view_mode,
                                        ViewMode::Month | ViewMode::Year
                                    ));
                            div()
                                .id(("prefs-vm", i))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_view_mode(mode, cx);
                                }))
                                .child(label)
                        }))
                },
            ))
            .child(self.pref_row(
                txt.pref_month_time_pos,
                4,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + month_time_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (false, txt.pref_month_time_before),
                            (true, txt.pref_month_time_after),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (after, label))| {
                            let active = self.prefs.month_time_after_title == after;
                            div()
                                .id(("prefs-month-time", i))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_month_time_after_title(after, cx);
                                }))
                                .child(label)
                        }),
                    ),
            ))
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.pref_weather,
                5,
                elapsed,
                reduce,
                pal,
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(self.mac_checkbox(
                        ("prefs-weather-on", 0),
                        self.prefs.weather_enabled,
                        txt.pref_enable_weather.to_string(),
                        None,
                        accent,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.set_weather_enabled(!this.prefs.weather_enabled, cx);
                        }),
                    ))
                    .when(self.prefs.weather_enabled, |col| {
                        let city_label = if self.prefs.weather_city_name.is_empty() {
                            match lang {
                                AppLang::Zh => "北京市".to_string(),
                                AppLang::Ja => "東京".to_string(),
                            }
                        } else {
                            self.prefs.weather_city_name.clone()
                        };
                        let status_badge: Option<&'static str> = if self.weather.loading {
                            Some(txt.pref_weather_loading)
                        } else if self.weather.error.is_some() {
                            Some(txt.pref_weather_error)
                        } else {
                            None
                        };
                        let results = self.weather.search_results.clone();
                        col.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    h_flex()
                                        .h(px(26.0))
                                        .px_2()
                                        .rounded(px(7.0))
                                        .bg(pill_bg)
                                        .items_center()
                                        .gap_1()
                                        .flex_shrink_0()
                                        .child(
                                            Icon::new(IconName::MapPin)
                                                .size(px(11.5))
                                                .text_color(accent),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_primary)
                                                .child(city_label),
                                        ),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&self.weather_city_input)
                                            .xsmall()
                                            .cleanable(true),
                                    ),
                                )
                                .child(
                                    div()
                                        .id("prefs-weather-refresh")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(7.0))
                                        .bg(pill_bg)
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .child(
                                            Icon::new(IconName::RotateCcw)
                                                .size(px(12.0))
                                                .text_color(pal.text_secondary),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.refresh_weather_forecast(cx);
                                        })),
                                )
                                .when_some(status_badge, |row, msg| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(10.5))
                                            .text_color(if self.weather.error.is_some() {
                                                pal.now_red
                                            } else {
                                                pal.text_muted
                                            })
                                            .child(msg),
                                    )
                                }),
                        )
                        .when(!results.is_empty(), |box_col| {
                            box_col.child(
                                v_flex()
                                    .w_full()
                                    .p_1()
                                    .rounded(px(9.0))
                                    .bg(pal.bg_window)
                                    .border_1()
                                    .border_color(pal.border)
                                    .gap(px(1.0))
                                    .children(results.into_iter().take(5).enumerate().map(
                                        |(ci, city)| {
                                            let city_click = city.clone();
                                            h_flex()
                                                .id(("prefs-weather-city", ci))
                                                .w_full()
                                                .h(px(26.0))
                                                .px_2()
                                                .rounded(px(6.0))
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(pal.bg_hover))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(pal.text_primary)
                                                        .truncate()
                                                        .child(city.name),
                                                )
                                                .when(!city.affiliation.is_empty(), |r| {
                                                    r.child(
                                                        div()
                                                            .text_size(px(10.5))
                                                            .text_color(pal.text_muted)
                                                            .truncate()
                                                            .child(city.affiliation),
                                                    )
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.select_weather_city(
                                                            city_click.clone(),
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                        },
                                    )),
                            )
                        })
                    }),
            ))
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.pref_panels,
                6,
                elapsed,
                reduce,
                pal,
                v_flex()
                    .gap_1p5()
                    .child(self.mac_checkbox(
                        ("prefs-chk", 0),
                        self.prefs.show_lunar,
                        txt.menu_lunar.to_string(),
                        None,
                        accent,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.set_show_lunar(!this.prefs.show_lunar, cx);
                        }),
                    ))
                    .child(self.mac_checkbox(
                        ("prefs-chk", 1),
                        self.prefs.sidebar_open,
                        txt.pref_left_calendar.to_string(),
                        None,
                        accent,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.prefs.sidebar_open = !this.prefs.sidebar_open;
                            this.store.save_prefs(&this.prefs);
                            cx.notify();
                        }),
                    ))
                    .child(self.mac_checkbox(
                        ("prefs-chk", 2),
                        self.prefs.todo_open,
                        txt.pref_right_todo.to_string(),
                        None,
                        accent,
                        pal,
                        cx.listener(|this, _, _, cx| {
                            this.prefs.todo_open = !this.prefs.todo_open;
                            this.store.save_prefs(&this.prefs);
                            cx.notify();
                        }),
                    )),
            ))
            .into_any_element()
    }

    fn render_tab_privacy(
        &self,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;

        v_flex()
            .gap_4()
            .child(self.pref_row(
                txt.pref_focus_fold,
                0,
                elapsed,
                reduce,
                pal,
                self.mac_checkbox(
                    ("prefs-priv", 0),
                    self.prefs.focus_mask,
                    txt.pref_fold_secondary.to_string(),
                    None,
                    accent,
                    pal,
                    cx.listener(|this, _, _, cx| {
                        this.prefs.focus_mask = !this.prefs.focus_mask;
                        this.store.save_prefs(&this.prefs);
                        cx.notify();
                    }),
                ),
            ))
            .child(self.pref_row(
                txt.pref_visible_calendars,
                1,
                elapsed,
                reduce,
                pal,
                v_flex().gap_1p5().children({
                    let mut rows: Vec<AnyElement> = Vec::new();
                    for chunk in CalendarColor::ALL.chunks(2) {
                        let mut pair: Vec<AnyElement> = Vec::with_capacity(2);
                        for &col in chunk {
                            let idx = CalendarColor::ALL
                                .iter()
                                .position(|&c| c == col)
                                .unwrap_or(0);
                            let visible = !self.hidden_colors.contains(&col);
                            let dot = pal.card(col, self.prefs.dark_mode).bar;
                            pair.push(
                                div().flex_1().min_w_0().child(self.mac_checkbox(
                                    ("prefs-cal-vis", idx),
                                    visible,
                                    col.label_for(lang).to_string(),
                                    Some(dot),
                                    accent,
                                    pal,
                                    cx.listener(move |this, _, _, cx| {
                                        if this.hidden_colors.contains(&col) {
                                            this.hidden_colors.remove(&col);
                                        } else {
                                            this.hidden_colors.insert(col);
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .into_any_element(),
                            );
                        }
                        rows.push(h_flex().w_full().gap_2().children(pair).into_any_element());
                    }
                    rows
                }),
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_appearance(
        &self,
        theme_slide: f32,
        ui_theme_slide: f32,
        corners_slide: f32,
        card_time_slide: f32,
        pill_bg: Hsla,
        thumb_bg: Hsla,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let ui_theme = self.prefs.ui_theme;
        let zoom_pct = (self.prefs.hour_height / DEFAULT_HOUR_HEIGHT * 100.0).round() as i32;
        let card_style = self.prefs.card_style;
        let preview_time_bottom = self.prefs.card_time_at_bottom;
        let preview_r = self.prefs.card_radius(5.0);
        let preview_mixed_r = self.prefs.card_radius(4.5);
        let preview_bar_r = self.prefs.card_radius(999.0);
        let classic_mint = pal.card(CalendarColor::Mint, dark);
        let solid_mint = pal.card_solid(CalendarColor::Mint, dark);

        v_flex()
            .gap_4()
            .child(self.pref_row(
                txt.menu_theme,
                0,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + theme_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (false, IconName::Sun, txt.pref_light),
                            (true, IconName::Moon, txt.pref_dark),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (is_dark, icon, label))| {
                            let active = dark == is_dark;
                            h_flex()
                                .id(("prefs-theme", i))
                                .relative()
                                .flex_1()
                                .h_full()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_dark_mode(is_dark, window, cx);
                                }))
                                .child(Icon::new(icon).size(px(12.5)))
                                .child(label)
                        }),
                    ),
            ))
            .child(self.pref_row(
                txt.pref_ui_theme,
                1,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + ui_theme_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .when(is_glass, |el| el.shadow(glass_capsule_shadows(&g)))
                            .when(!is_glass, |el| el.shadow_xs()),
                    )
                    .children(
                        [
                            (UiTheme::Minimal, txt.pref_theme_minimal),
                            (UiTheme::Glass, txt.pref_theme_glass),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (mode, label))| {
                            let active = ui_theme == mode;
                            div()
                                .id(("prefs-ui-theme", i))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_ui_theme(mode, window, cx);
                                }))
                                .child(label)
                        }),
                    ),
            ))
            .child(self.pref_row(
                txt.menu_density,
                2,
                elapsed,
                reduce,
                pal,
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .gap_2p5()
                    .child(
                        Slider::new(&self.density_slider)
                            .flex_1()
                            .min_w_0()
                            .max_w(px(236.0))
                            .ticks(5)
                            .accent(accent)
                            .allow_unclipped_overlay(self.prefs_window_open)
                            .leading_icon(IconName::Minus)
                            .trailing_icon(IconName::Plus)
                            .format_value(|v| {
                                let pct = (v / DEFAULT_HOUR_HEIGHT * 100.0).round() as i32;
                                format!("{pct}%")
                            }),
                    )
                    .child(
                        div()
                            .id("prefs-density-readout")
                            .mt(px(1.5))
                            .min_w(px(46.0))
                            .h(px(22.0))
                            .px_2()
                            .rounded(px(6.5))
                            .bg(pill_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .cursor_pointer()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_density_preset(1, window, cx);
                            }))
                            .child(format!("{zoom_pct}%")),
                    ),
            ))
            // 卡片样式：三微型可视化预览卡（柔和 / 色块 / 混合）
            .child(self.pref_row(
                txt.pref_card_style,
                3,
                elapsed,
                reduce,
                pal,
                h_flex().gap_2p5().children(
                    [
                        (CardStyle::Classic, txt.pref_card_classic),
                        (CardStyle::Solid, txt.pref_card_solid),
                        (CardStyle::Mixed, txt.pref_card_mixed),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (style, label))| {
                        let selected = card_style == style;
                        v_flex()
                            .id(("prefs-card-style", idx))
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_card_style(style, cx);
                            }))
                            .child(
                                div()
                                    .w(px(100.0))
                                    .h(px(54.0))
                                    .p(px(6.5))
                                    .rounded(px(10.0))
                                    .bg(pal.bg_window)
                                    .border_2()
                                    .border_color(if selected {
                                        accent
                                    } else {
                                        pal.border
                                    })
                                    .flex()
                                    .items_center()
                                    .child(match style {
                                        CardStyle::Classic => {
                                            // 微缩「柔和」卡：淡粉彩底 + 左侧圆角竖条 + 两条占位线
                                            div()
                                                .w_full()
                                                .h(px(34.0))
                                                .rounded(px(preview_r))
                                                .bg(classic_mint.bg)
                                                .border_1()
                                                .border_color(classic_mint.border.alpha(0.6))
                                                .flex()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .py(px(3.0))
                                                        .pl(px(3.0))
                                                        .child(
                                                            div()
                                                                .w(px(3.0))
                                                                .h_full()
                                                                .rounded(px(preview_bar_r))
                                                                .bg(classic_mint.bar),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .pl(px(6.0))
                                                        .pr(px(6.0))
                                                        .gap(px(4.5))
                                                        .when(!preview_time_bottom, |c| {
                                                            c.child(
                                                                div()
                                                                    .w(px(26.0))
                                                                    .h(px(3.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(classic_mint
                                                                        .meta
                                                                        .alpha(0.65)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .w(px(46.0))
                                                                    .h(px(4.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(classic_mint
                                                                        .title
                                                                        .alpha(0.85)),
                                                            )
                                                        })
                                                        .when(preview_time_bottom, |c| {
                                                            c.child(
                                                                div()
                                                                    .w(px(46.0))
                                                                    .h(px(4.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(classic_mint
                                                                        .title
                                                                        .alpha(0.85)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .w(px(34.0))
                                                                    .h(px(3.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(classic_mint
                                                                        .meta
                                                                        .alpha(0.65)),
                                                            )
                                                        }),
                                                )
                                        }
                                        CardStyle::Solid => {
                                            // 微缩「色块」卡：无色条高饱和青绿纯色块 + 深墨图标点与标题线（底部时间模式附底行时间占位）
                                            v_flex()
                                                .w_full()
                                                .h(px(34.0))
                                                .px(px(7.0))
                                                .py(px(if preview_time_bottom { 5.5 } else { 0.0 }))
                                                .rounded(px(preview_r))
                                                .bg(solid_mint.bg)
                                                .justify_center()
                                                .when(preview_time_bottom, |el| el.justify_between())
                                                .child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap(px(5.0))
                                                        .child(
                                                            Icon::new(IconName::Cross)
                                                                .size(px(10.5))
                                                                .text_color(solid_mint.title),
                                                        )
                                                        .child(
                                                            div()
                                                                .w(px(44.0))
                                                                .h(px(4.5))
                                                                .rounded(px(999.0))
                                                                .bg(solid_mint.title.alpha(0.88)),
                                                        ),
                                                )
                                                .when(preview_time_bottom, |el| {
                                                    el.child(
                                                        div()
                                                            .w(px(32.0))
                                                            .h(px(3.0))
                                                            .rounded(px(999.0))
                                                            .bg(solid_mint.title.alpha(0.55)),
                                                    )
                                                })
                                        }
                                        CardStyle::Mixed => {
                                            // 微缩「混合」卡：柔和与色块并排共存，直观表达单卡右键切换强调
                                            div()
                                                .w_full()
                                                .h(px(34.0))
                                                .flex()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .h_full()
                                                        .rounded(px(preview_mixed_r))
                                                        .bg(classic_mint.bg)
                                                        .border_1()
                                                        .border_color(classic_mint.border.alpha(0.6))
                                                        .flex()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .h_full()
                                                                .py(px(3.0))
                                                                .pl(px(2.5))
                                                                .child(
                                                                    div()
                                                                        .w(px(2.5))
                                                                        .h_full()
                                                                        .rounded(px(preview_bar_r))
                                                                        .bg(classic_mint.bar),
                                                                ),
                                                        )
                                                        .child(
                                                            v_flex()
                                                                .flex_1()
                                                                .pl(px(4.0))
                                                                .pr(px(3.0))
                                                                .gap(px(3.5))
                                                                .when(!preview_time_bottom, |c| {
                                                                    c.child(
                                                                        div()
                                                                            .w(px(14.0))
                                                                            .h(px(2.5))
                                                                            .rounded(px(999.0))
                                                                            .bg(classic_mint
                                                                                .meta
                                                                                .alpha(0.65)),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .w(px(22.0))
                                                                            .h(px(3.5))
                                                                            .rounded(px(999.0))
                                                                            .bg(classic_mint
                                                                                .title
                                                                                .alpha(0.85)),
                                                                    )
                                                                })
                                                                .when(preview_time_bottom, |c| {
                                                                    c.child(
                                                                        div()
                                                                            .w(px(22.0))
                                                                            .h(px(3.5))
                                                                            .rounded(px(999.0))
                                                                            .bg(classic_mint
                                                                                .title
                                                                                .alpha(0.85)),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .w(px(18.0))
                                                                            .h(px(2.5))
                                                                            .rounded(px(999.0))
                                                                            .bg(classic_mint
                                                                                .meta
                                                                                .alpha(0.65)),
                                                                    )
                                                                }),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .h_full()
                                                        .px(px(5.0))
                                                        .py(px(if preview_time_bottom {
                                                            5.5
                                                        } else {
                                                            0.0
                                                        }))
                                                        .rounded(px(preview_mixed_r))
                                                        .bg(solid_mint.bg)
                                                        .justify_center()
                                                        .when(preview_time_bottom, |el| {
                                                            el.justify_between()
                                                        })
                                                        .child(
                                                            h_flex()
                                                                .items_center()
                                                                .gap(px(3.5))
                                                                .child(
                                                                    Icon::new(IconName::Cross)
                                                                        .size(px(9.0))
                                                                        .text_color(
                                                                            solid_mint.title,
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .w(px(18.0))
                                                                        .h(px(4.0))
                                                                        .rounded(px(999.0))
                                                                        .bg(solid_mint
                                                                            .title
                                                                            .alpha(0.88)),
                                                                ),
                                                        )
                                                        .when(preview_time_bottom, |el| {
                                                            el.child(
                                                                div()
                                                                    .w(px(16.0))
                                                                    .h(px(2.5))
                                                                    .rounded(px(999.0))
                                                                    .bg(solid_mint
                                                                        .title
                                                                        .alpha(0.55)),
                                                            )
                                                        }),
                                                )
                                        }
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if selected {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    })
                                    .child(label),
                            )
                    }),
                ),
            ))
            // 卡片圆角：圆角 / 直角（同步生效于全部视图的事项卡片）
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.pref_card_corners,
                4,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + corners_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (false, txt.pref_corners_rounded),
                            (true, txt.pref_corners_sharp),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (sharp, label))| {
                            let active = self.prefs.sharp_card_corners == sharp;
                            div()
                                .id(("prefs-corners", idx))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_sharp_card_corners(sharp, cx);
                                }))
                                .child(label)
                        }),
                    ),
            ))
            // 卡片时间位置：顶部（开始时刻） / 底部（完整起止时间，通用生效于柔和/色块/混合卡片）
            .child(self.pref_row(
                txt.pref_card_time_pos,
                5,
                elapsed,
                reduce,
                pal,
                div()
                    .relative()
                    .w(px(210.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + card_time_slide.clamp(0.0, 1.0) * 102.5))
                            .w(px(102.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (false, txt.pref_card_time_top),
                            (true, txt.pref_card_time_bottom),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (at_bottom, label))| {
                            let active = self.prefs.card_time_at_bottom == at_bottom;
                            div()
                                .id(("prefs-card-time", idx))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_card_time_at_bottom(at_bottom, cx);
                                }))
                                .child(label)
                        }),
                    ),
            ))
            // 配色方案：Day0 粉彩 / Apple 苹果日历 HIG / Microsoft 微软日历 Fluent
            .child(self.pref_row(
                txt.pref_color_scheme,
                6,
                elapsed,
                reduce,
                pal,
                h_flex().gap_2().children(
                    [
                        (ColorScheme::Day0, txt.pref_scheme_day0),
                        (ColorScheme::Apple, txt.pref_scheme_apple),
                        (ColorScheme::Microsoft, txt.pref_scheme_microsoft),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (scheme, label))| {
                        let selected = self.prefs.color_scheme == scheme;
                        let preview_pal = pal.with_scheme(scheme);
                        let swatches = [
                            CalendarColor::Coral,
                            CalendarColor::Amber,
                            CalendarColor::Sun,
                            CalendarColor::Mint,
                            CalendarColor::Sky,
                            CalendarColor::Lavender,
                        ];
                        v_flex()
                            .id(("prefs-color-scheme", idx))
                            .flex_1()
                            .px_2p5()
                            .py_2()
                            .rounded(px(10.0))
                            .bg(pal.bg_window)
                            .border_2()
                            .border_color(if selected { accent } else { pal.border })
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .items_center()
                            .gap_1p5()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_color_scheme(scheme, cx);
                            }))
                            .child(h_flex().items_center().gap(px(4.0)).children(
                                swatches.into_iter().map(|c| {
                                    let cc = preview_pal.card_styled(c, dark, card_style);
                                    div()
                                        .w(px(10.0))
                                        .h(px(10.0))
                                        .rounded(px(999.0))
                                        .bg(cc.bar)
                                }),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if selected {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    })
                                    .child(label),
                            )
                    }),
                ),
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_sync(
        &self,
        sync_provider_slide: f32,
        pill_bg: Hsla,
        thumb_bg: Hsla,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let reduce = cx.reduce_motion();
        let gcal_connected = self.google_cfg.is_oauth_connected();
        let icloud_connected = self.icloud_cfg.is_connected();
        let is_apple = self.sync_provider_tab == 1;
        let waiting = self.google_sync.oauth_waiting;
        let icloud_connecting = self.icloud_sync.connecting;
        let gcal_syncing = self.google_sync.syncing;
        let icloud_syncing = self.icloud_sync.syncing;
        let has_any_ics = self
            .google_cfg
            .ics_feeds
            .iter()
            .any(|f| f.enabled && !f.url.trim().is_empty());

        // 顶部紧凑服务分段胶囊（Google 日历 | Apple 日历，已连接服务旁带绿色状态点）
        let provider_switcher = div()
            .relative()
            .w_full()
            .h(px(28.0))
            .p(px(2.5))
            .rounded(px(8.0))
            .bg(pill_bg)
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .top(px(2.5))
                    .bottom(px(2.5))
                    .left(relative(sync_provider_slide.clamp(0.0, 1.0) * 0.5 + 0.006))
                    .w(relative(0.488))
                    .rounded(px(6.0))
                    .bg(thumb_bg)
                    .shadow_xs(),
            )
            .child(
                h_flex()
                    .id("prefs-sync-prov-google")
                    .relative()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .text_xs()
                    .font_medium()
                    .text_color(if !is_apple {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_sync_provider_tab(0, cx);
                    }))
                    .when(gcal_connected, |el| {
                        el.child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(999.0))
                                .bg(rgb(0x22C55E)),
                        )
                    })
                    .child(txt.sync_provider_google),
            )
            .child(
                h_flex()
                    .id("prefs-sync-prov-apple")
                    .relative()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .text_xs()
                    .font_medium()
                    .text_color(if is_apple {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_sync_provider_tab(1, cx);
                    }))
                    .when(icloud_connected, |el| {
                        el.child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(999.0))
                                .bg(rgb(0x22C55E)),
                        )
                    })
                    .child(txt.sync_provider_apple),
            );

        let provider_body: AnyElement = if !is_apple {
            if gcal_connected {
                let email = if self.google_cfg.account_email.trim().is_empty() {
                    "primary".to_string()
                } else {
                    self.google_cfg.account_email.clone()
                };
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .h(px(28.0))
                            .px_2p5()
                            .rounded(px(8.0))
                            .bg(pill_bg)
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded(px(999.0))
                                    .flex_shrink_0()
                                    .bg(rgb(0x22C55E)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_primary)
                                    .child(email),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .id("prefs-gcal-sync-now")
                                    .h(px(27.0))
                                    .px_3()
                                    .rounded(px(7.5))
                                    .bg(accent)
                                    .hover(|s| s.opacity(0.9))
                                    .cursor_pointer()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(gpui::white())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sync_google_now(cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::RotateCcw)
                                            .size(px(12.0))
                                            .text_color(gpui::white()),
                                    )
                                    .child(if gcal_syncing {
                                        txt.sync_syncing
                                    } else {
                                        txt.sync_now
                                    }),
                            )
                            .child(
                                h_flex()
                                    .id("prefs-gcal-disconnect")
                                    .h(px(27.0))
                                    .px_3()
                                    .rounded(px(7.5))
                                    .bg(pill_bg)
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .items_center()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_secondary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.disconnect_google(cx);
                                    }))
                                    .child(txt.sync_disconnect),
                            ),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .gap_2()
                    .child(Input::new(&self.gcal_client_id_input).xsmall().cleanable(true))
                    .child(
                        Input::new(&self.gcal_client_secret_input)
                            .xsmall()
                            .cleanable(true),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                h_flex()
                                    .id("prefs-gcal-connect")
                                    .h(px(27.0))
                                    .px_3()
                                    .rounded(px(7.5))
                                    .bg(accent)
                                    .hover(|s| s.opacity(0.9))
                                    .cursor_pointer()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(gpui::white())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_google_oauth(cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::Cloud)
                                            .size(px(12.5))
                                            .text_color(gpui::white()),
                                    )
                                    .child(if waiting {
                                        txt.sync_waiting_auth
                                    } else {
                                        txt.sync_connect_google
                                    }),
                            )
                            .when(waiting, |row| {
                                row.child(
                                    h_flex()
                                        .id("prefs-gcal-cancel")
                                        .h(px(27.0))
                                        .px_2p5()
                                        .rounded(px(7.5))
                                        .bg(pill_bg)
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .items_center()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_secondary)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_google_oauth(cx);
                                        }))
                                        .child(txt.sync_cancel),
                                )
                            }),
                    )
                    .into_any_element()
            }
        } else if icloud_connected {
            let apple_id = self.icloud_cfg.apple_id.clone();
            let write_href = self
                .icloud_cfg
                .write_calendar_href()
                .unwrap_or("")
                .to_string();
            let cals = self.icloud_cfg.calendars.clone();
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .h(px(28.0))
                        .px_2p5()
                        .rounded(px(8.0))
                        .bg(pill_bg)
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded(px(999.0))
                                .flex_shrink_0()
                                .bg(rgb(0x22C55E)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_primary)
                                .child(apple_id),
                        ),
                )
                .child(
                    v_flex().gap_1().children(cals.into_iter().enumerate().map(|(idx, cal)| {
                        let href_dot = cal.href.clone();
                        let href_toggle = cal.href.clone();
                        let href_write = cal.href.clone();
                        let is_write = cal.href == write_href;
                        let dot_color = pal.card(cal.color, dark).bar;
                        h_flex()
                            .h(px(26.0))
                            .px_2()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id(("prefs-icloud-dot", idx))
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded(px(999.0))
                                    .flex_shrink_0()
                                    .bg(dot_color)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.cycle_icloud_calendar_color(&href_dot, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id(("prefs-icloud-toggle", idx))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if cal.enabled {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_icloud_calendar(&href_toggle, cx);
                                    }))
                                    .child(cal.name),
                            )
                            .child(
                                div()
                                    .id(("prefs-icloud-write", idx))
                                    .px_1p5()
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .text_size(px(10.0))
                                    .font_medium()
                                    .bg(if is_write {
                                        accent.alpha(if dark { 0.24 } else { 0.14 })
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .text_color(if is_write { accent } else { pal.text_muted })
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_icloud_default_write_calendar(&href_write, cx);
                                    }))
                                    .child(txt.sync_default_write),
                            )
                    })),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .id("prefs-icloud-sync-now")
                                .h(px(27.0))
                                .px_3()
                                .rounded(px(7.5))
                                .bg(accent)
                                .hover(|s| s.opacity(0.9))
                                .cursor_pointer()
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .font_semibold()
                                .text_color(gpui::white())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sync_icloud_now(cx);
                                }))
                                .child(
                                    Icon::new(IconName::RotateCcw)
                                        .size(px(12.0))
                                        .text_color(gpui::white()),
                                )
                                .child(if icloud_syncing {
                                    txt.sync_syncing
                                } else {
                                    txt.sync_now
                                }),
                        )
                        .child(
                            h_flex()
                                .id("prefs-icloud-disconnect")
                                .h(px(27.0))
                                .px_3()
                                .rounded(px(7.5))
                                .bg(pill_bg)
                                .hover(|s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .items_center()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.disconnect_icloud(cx);
                                }))
                                .child(txt.sync_disconnect),
                        ),
                )
                .into_any_element()
        } else {
            v_flex()
                .gap_2()
                .child(Input::new(&self.icloud_apple_id_input).xsmall().cleanable(true))
                .child(
                    Input::new(&self.icloud_app_password_input)
                        .xsmall()
                        .cleanable(true),
                )
                .child(
                    h_flex().gap_2().items_center().child(
                        h_flex()
                            .id("prefs-icloud-connect")
                            .h(px(27.0))
                            .px_3()
                            .rounded(px(7.5))
                            .bg(accent)
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_semibold()
                            .text_color(gpui::white())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.connect_icloud(cx);
                            }))
                            .child(
                                Icon::new(IconName::Cloud)
                                    .size(px(12.5))
                                    .text_color(gpui::white()),
                            )
                            .child(if icloud_connecting {
                                txt.sync_connecting
                            } else {
                                txt.sync_connect_icloud
                            }),
                    ),
                )
                .into_any_element()
        };

        let accounts_control = v_flex().gap_2().child(provider_switcher).child(provider_body);

        let feeds_list = self.google_cfg.ics_feeds.clone();
        let ics_control = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .w(px(88.0))
                            .flex_shrink_0()
                            .child(Input::new(&self.ics_name_input).xsmall()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.ics_url_input).xsmall().cleanable(true)),
                    )
                    .child(
                        h_flex()
                            .id("prefs-ics-add")
                            .h(px(26.0))
                            .px_2p5()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex_shrink_0()
                            .items_center()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_ics_feed(window, cx);
                            }))
                            .child(txt.sync_ics_add),
                    ),
            )
            .when(!feeds_list.is_empty(), |col| {
                col.child(
                    v_flex().gap_1().children(feeds_list.into_iter().enumerate().map(
                        |(idx, feed)| {
                            let fid_color = feed.id.clone();
                            let fid_toggle = feed.id.clone();
                            let fid_del = feed.id.clone();
                            let dot_color = pal.card(feed.color, dark).bar;
                            h_flex()
                                .h(px(28.0))
                                .px_2()
                                .rounded(px(7.5))
                                .bg(pill_bg)
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id(("prefs-ics-dot", idx))
                                        .w(px(10.0))
                                        .h(px(10.0))
                                        .rounded(px(999.0))
                                        .flex_shrink_0()
                                        .bg(dot_color)
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.cycle_ics_feed_color(&fid_color, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .id(("prefs-ics-toggle", idx))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(if feed.enabled {
                                            pal.text_primary
                                        } else {
                                            pal.text_muted
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_ics_feed(&fid_toggle, cx);
                                        }))
                                        .child(feed.name),
                                )
                                .child(
                                    div()
                                        .id(("prefs-ics-del", idx))
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(6.0))
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_ics_feed(&fid_del, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Trash)
                                                .size(px(12.0))
                                                .text_color(pal.text_muted),
                                        ),
                                )
                        },
                    )),
                )
            });

        let active_err = if is_apple {
            self.icloud_sync
                .error
                .as_ref()
                .or(self.google_sync.error.as_ref())
        } else {
            self.google_sync
                .error
                .as_ref()
                .or(self.icloud_sync.error.as_ref())
        };
        let active_summary = if is_apple {
            self.icloud_sync
                .last_sync_summary
                .as_ref()
                .or(self.google_sync.last_sync_summary.as_ref())
        } else {
            self.google_sync
                .last_sync_summary
                .as_ref()
                .or(self.icloud_sync.last_sync_summary.as_ref())
        };
        let status_msg: Option<(String, bool)> = if let Some(err) = active_err {
            Some((err.clone(), true))
        } else if gcal_syncing || icloud_syncing {
            Some((txt.sync_syncing.to_string(), false))
        } else {
            active_summary.map(|s| (s.clone(), false))
        };

        let export_control = h_flex()
            .gap_2()
            .items_center()
            .child(
                h_flex()
                    .id("prefs-export-ics")
                    .h(px(26.0))
                    .px_3()
                    .rounded(px(7.0))
                    .bg(pill_bg)
                    .hover(|s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .items_center()
                    .gap_1p5()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_calendar_ics(cx);
                    }))
                    .child(Icon::new(IconName::Download).size(px(12.5)))
                    .child(txt.sync_export_ics),
            )
            .when(has_any_ics && !gcal_connected, |row| {
                row.child(
                    h_flex()
                        .id("prefs-ics-sync-now")
                        .h(px(26.0))
                        .px_2p5()
                        .rounded(px(7.0))
                        .bg(pill_bg)
                        .hover(|s| s.bg(pal.bg_hover))
                        .cursor_pointer()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .font_medium()
                        .text_color(pal.text_primary)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sync_google_now(cx);
                        }))
                        .child(Icon::new(IconName::RotateCcw).size(px(11.5)))
                        .child(txt.sync_now),
                )
            })
            .when_some(status_msg, |row, (msg, is_err)| {
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(if is_err { pal.now_red } else { pal.text_muted })
                        .child(msg),
                )
            });

        v_flex()
            .gap_3p5()
            .child(self.pref_row(
                txt.sync_accounts_section,
                0,
                elapsed,
                reduce,
                pal,
                accounts_control,
            ))
            .child(self.pref_row(txt.sync_ics_section, 1, elapsed, reduce, pal, ics_control))
            .child(self.pref_row(
                txt.sync_export_section,
                2,
                elapsed,
                reduce,
                pal,
                export_control,
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_data(
        &self,
        backup_interval_slide: f32,
        backup_server_slide: f32,
        pill_bg: Hsla,
        thumb_bg: Hsla,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let reduce = cx.reduce_motion();
        let db = self.store.db_path();
        let db_str = db.display().to_string();
        let has_custom_data_dir =
            env_data_dir_override().is_none() && custom_data_dir().is_some();
        let (ev_stat, todo_stat) = match lang {
            AppLang::Zh => (
                format!("{} 条日程", self.events.len()),
                format!("{} 项待办", self.todos.len()),
            ),
            AppLang::Ja => (
                format!("予定 {}件", self.events.len()),
                format!("タスク {}件", self.todos.len()),
            ),
        };

        let db_control = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(pill_bg)
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .truncate()
                            .child(db_str),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_2()
                            .text_size(px(11.0))
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child(ev_stat)
                            .child(todo_stat),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("prefs-change-data-folder")
                            .h(px(26.0))
                            .px_3()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_data_folder(window, cx);
                            }))
                            .child(Icon::new(IconName::FolderOpen).size(px(13.0)))
                            .child(txt.pref_change_folder),
                    )
                    .child(
                        div()
                            .id("prefs-open-folder")
                            .h(px(26.0))
                            .px_3()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_data_folder(window, cx);
                            }))
                            .child(txt.pref_open_folder),
                    )
                    .when(has_custom_data_dir, |row| {
                        row.child(
                            div()
                                .id("prefs-reset-data-folder")
                                .h(px(26.0))
                                .px_2p5()
                                .rounded(px(7.0))
                                .hover(|s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reset_data_folder(window, cx);
                                }))
                                .child(txt.pref_reset_default),
                        )
                    })
                    .child(
                        div()
                            .id("prefs-backup-export")
                            .h(px(26.0))
                            .px_3()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_backup_file(cx);
                            }))
                            .child(Icon::new(IconName::Download).size(px(12.5)))
                            .child(txt.backup_export),
                    )
                    .child(
                        div()
                            .id("prefs-backup-restore")
                            .h(px(26.0))
                            .px_3()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_restore_backup_file(cx);
                            }))
                            .child(Icon::new(IconName::RotateCcw).size(px(12.0)))
                            .child(txt.backup_restore),
                    ),
            )
            .when(!self.backup_cfg.server_enabled, |col| {
                let local_notice: Option<(String, bool)> =
                    if let Some(err) = &self.backup_runtime.error {
                        Some((err.clone(), true))
                    } else {
                        self.backup_runtime
                            .status_msg
                            .as_ref()
                            .map(|m| (m.clone(), false))
                    };
                col.when_some(local_notice, |c, (msg, is_err)| {
                    c.child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(if is_err { pal.now_red } else { pal.text_muted })
                            .child(msg),
                    )
                })
            })
            .when_some(self.backup_runtime.pending_restore.as_ref(), |col, pending| {
                let (p_ev, p_td) = match lang {
                    AppLang::Zh => (
                        format!("{} 条日程", pending.envelope.stats.events_count),
                        format!("{} 项待办", pending.envelope.stats.todos_count),
                    ),
                    AppLang::Ja => (
                        format!("予定 {}件", pending.envelope.stats.events_count),
                        format!("タスク {}件", pending.envelope.stats.todos_count),
                    ),
                };
                col.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .p_2p5()
                        .rounded(px(9.0))
                        .bg(pill_bg)
                        .border_1()
                        .border_color(accent.alpha(0.35))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(pal.text_primary)
                                        .child(pending.source_label.clone()),
                                )
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .gap_2()
                                        .text_size(px(11.0))
                                        .text_color(pal.text_secondary)
                                        .child(p_ev)
                                        .child(p_td),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .id("prefs-backup-confirm-merge")
                                        .h(px(25.0))
                                        .px_2p5()
                                        .rounded(px(7.0))
                                        .bg(accent)
                                        .hover(|s| s.opacity(0.9))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(gpui::white())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_restore_backup(
                                                RestoreMode::Merge,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(txt.backup_restore_merge),
                                )
                                .child(
                                    div()
                                        .id("prefs-backup-confirm-replace")
                                        .h(px(25.0))
                                        .px_2p5()
                                        .rounded(px(7.0))
                                        .bg(pal.now_red.alpha(if dark { 0.22 } else { 0.12 }))
                                        .hover(|s| {
                                            s.bg(pal.now_red.alpha(if dark { 0.32 } else { 0.20 }))
                                        })
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.now_red)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_restore_backup(
                                                RestoreMode::Replace,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(txt.backup_restore_replace),
                                )
                                .child(
                                    div()
                                        .id("prefs-backup-confirm-cancel")
                                        .h(px(25.0))
                                        .px_2p5()
                                        .rounded(px(7.0))
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_secondary)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_restore_backup(cx);
                                        }))
                                        .child(txt.sync_cancel),
                                ),
                        ),
                )
            });

        let auto_enabled = self.backup_cfg.auto_enabled;
        let has_custom_backup_dir = !self.backup_cfg.local_dir.trim().is_empty();
        let backup_dir_str = resolve_backups_dir_for_db(db, &self.backup_cfg.local_dir)
            .display()
            .to_string();
        let snap_count = self.backup_runtime.local_snapshots.len();
        let snaps_open = self.backup_runtime.snapshots_open;
        let last_local_rel = format_relative_time(self.backup_cfg.last_local_backup_ts, lang);
        let auto_control = v_flex()
            .gap_2()
            .child(self.mac_checkbox(
                ("prefs-backup-auto-enabled", 0),
                auto_enabled,
                txt.backup_auto_enable.to_string(),
                None,
                accent,
                pal,
                cx.listener(|this, _, _, cx| {
                    this.set_backup_auto_enabled(!this.backup_cfg.auto_enabled, cx);
                }),
            ))
            .when(auto_enabled, |col| {
                col.child(
                    div()
                        .relative()
                        .w(px(164.0))
                        .h(px(28.0))
                        .p(px(2.5))
                        .rounded(px(9.0))
                        .bg(pill_bg)
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .absolute()
                                .top(px(2.5))
                                .bottom(px(2.5))
                                .left(px(2.5 + backup_interval_slide.clamp(0.0, 1.0) * 79.5))
                                .w(px(79.5))
                                .rounded(px(7.0))
                                .bg(thumb_bg)
                                .shadow_xs(),
                        )
                        .children(BackupInterval::ALL.into_iter().enumerate().map(
                            |(idx, interval)| {
                                let active = self.backup_cfg.interval == interval;
                                let label = match interval {
                                    BackupInterval::Hourly => txt.backup_hourly,
                                    BackupInterval::Daily => txt.backup_daily,
                                };
                                div()
                                    .id(("prefs-backup-interval", idx))
                                    .relative()
                                    .flex_1()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if active {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_backup_interval(interval, cx);
                                    }))
                                    .child(label)
                            },
                        )),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(pill_bg)
                            .text_size(px(11.0))
                            .text_color(pal.text_secondary)
                            .truncate()
                            .child(backup_dir_str),
                    )
                    .child(
                        div()
                            .id("prefs-change-backup-folder")
                            .h(px(26.0))
                            .px_2p5()
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_backup_folder(cx);
                            }))
                            .child(txt.pref_change_folder),
                    )
                    .child(
                        div()
                            .id("prefs-open-backup-folder")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(7.0))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_backup_folder(cx);
                            }))
                            .child(
                                Icon::new(IconName::FolderOpen)
                                    .size(px(12.5))
                                    .text_color(pal.text_secondary),
                            ),
                    )
                    .when(has_custom_backup_dir, |row| {
                        row.child(
                            div()
                                .id("prefs-reset-backup-folder")
                                .h(px(26.0))
                                .px_2()
                                .rounded(px(7.0))
                                .hover(|s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.reset_backup_folder(cx);
                                }))
                                .child(txt.pref_reset_default),
                        )
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .id("prefs-backup-snapshots-toggle")
                            .h(px(24.0))
                            .px_2()
                            .rounded(px(6.5))
                            .bg(pill_bg)
                            .hover(|s| s.bg(pal.bg_hover))
                            .cursor_pointer()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_backup_snapshots(cx);
                            }))
                            .child(
                                Icon::new(if snaps_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(12.0))
                                .text_color(pal.text_secondary),
                            )
                            .child(format!("{} ({snap_count})", txt.backup_snapshots)),
                    )
                    .when_some(last_local_rel, |row, rel| {
                        row.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(pal.text_muted)
                                .child(rel),
                        )
                    }),
            )
            .when(snaps_open, |col| {
                if self.backup_runtime.local_snapshots.is_empty() {
                    col.child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(7.5))
                            .bg(pill_bg)
                            .text_size(px(11.0))
                            .text_color(pal.text_muted)
                            .child(txt.backup_no_snapshots),
                    )
                } else {
                    let snaps = self.backup_runtime.local_snapshots.clone();
                    col.child(
                        v_flex()
                            .id("prefs-backup-snapshots-list")
                            .max_h(px(136.0))
                            .overflow_y_scrollbar()
                            .gap_1()
                            .children(snaps.into_iter().enumerate().map(|(idx, snap)| {
                                let restore_path = snap.path.clone();
                                let count_label =
                                    format!("{} / {}", snap.events_count, snap.todos_count);
                                h_flex()
                                    .h(px(26.0))
                                    .px_2()
                                    .rounded(px(7.0))
                                    .bg(pill_bg)
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .child(snap.created_at_label),
                                    )
                                    .when(snap.is_safety, |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .py(px(1.0))
                                                .rounded(px(4.5))
                                                .bg(accent.alpha(if dark { 0.22 } else { 0.14 }))
                                                .text_size(px(10.0))
                                                .font_medium()
                                                .text_color(accent)
                                                .child(txt.backup_safety_tag),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(10.5))
                                            .text_color(pal.text_muted)
                                            .child(count_label),
                                    )
                                    .child(
                                        div()
                                            .id(("prefs-backup-snap-restore", idx))
                                            .h(px(20.0))
                                            .px_2()
                                            .rounded(px(5.5))
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(accent)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_local_snapshot_for_restore(
                                                    restore_path.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child(txt.backup_restore_btn),
                                    )
                            })),
                    )
                }
            });

        let server_enabled = self.backup_cfg.server_enabled;
        let busy = self.backup_runtime.busy;
        let server_status: Option<(String, bool)> = if let Some(err) = &self.backup_runtime.error {
            Some((err.clone(), true))
        } else if let Some(msg) = &self.backup_runtime.status_msg {
            Some((msg.clone(), false))
        } else {
            format_relative_time(self.backup_cfg.last_remote_backup_ts, lang).map(|r| (r, false))
        };
        let server_control = v_flex()
            .gap_2()
            .child(
                div()
                    .relative()
                    .w(px(164.0))
                    .h(px(28.0))
                    .p(px(2.5))
                    .rounded(px(9.0))
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.5))
                            .bottom(px(2.5))
                            .left(px(2.5 + backup_server_slide.clamp(0.0, 1.0) * 79.5))
                            .w(px(79.5))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (false, txt.backup_server_off),
                            (true, txt.backup_server_selfhosted),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (enabled, label))| {
                            let active = server_enabled == enabled;
                            div()
                                .id(("prefs-backup-server-mode", idx))
                                .relative()
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_xs()
                                .font_medium()
                                .text_color(if active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_backup_server_enabled(enabled, cx);
                                }))
                                .child(label)
                        }),
                    ),
            )
            .when(server_enabled, |col| {
                col.child(
                    Input::new(&self.backup_server_url_input)
                        .xsmall()
                        .cleanable(true),
                )
                .child(
                    Input::new(&self.backup_server_token_input)
                        .xsmall()
                        .cleanable(true),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            h_flex()
                                .id("prefs-backup-now")
                                .h(px(26.0))
                                .px_3()
                                .rounded(px(7.0))
                                .bg(accent)
                                .when(!busy, |el| el.hover(|s| s.opacity(0.9)).cursor_pointer())
                                .when(busy, |el| el.opacity(0.6))
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .font_semibold()
                                .text_color(gpui::white())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if !busy {
                                        this.run_backup_now(window, cx);
                                    }
                                }))
                                .child(
                                    Icon::new(IconName::Cloud)
                                        .size(px(12.5))
                                        .text_color(gpui::white()),
                                )
                                .child(if busy {
                                    txt.backup_backing_up
                                } else {
                                    txt.backup_now
                                }),
                        )
                        .child(
                            h_flex()
                                .id("prefs-backup-restore-remote")
                                .h(px(26.0))
                                .px_3()
                                .rounded(px(7.0))
                                .bg(pill_bg)
                                .when(!busy, |el| {
                                    el.hover(|s| s.bg(pal.bg_hover)).cursor_pointer()
                                })
                                .when(busy, |el| el.opacity(0.6))
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_primary)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if !busy {
                                        this.restore_from_backup_server(window, cx);
                                    }
                                }))
                                .child(Icon::new(IconName::Download).size(px(12.0)))
                                .child(txt.backup_restore_remote),
                        ),
                )
                .when_some(server_status, |c, (msg, is_err)| {
                    c.child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(if is_err { pal.now_red } else { pal.text_muted })
                            .child(msg),
                    )
                })
                .when_some(self.backup_runtime.pending_conflict.as_ref(), |c, conflict| {
                    let amber: Hsla = rgb(CONFLICT_AMBER).into();
                    let amber_text = conflict_amber_text(dark);
                    let emerald: Hsla = if dark {
                        rgb(0x34D399).into()
                    } else {
                        rgb(0x16A34A).into()
                    };
                    let raw_dev = conflict.diff.remote_device.trim();
                    let dev_name = if raw_dev.is_empty() {
                        let env_dev = conflict.envelope.device_name.trim();
                        if env_dev.is_empty() {
                            txt.conflict_remote_fallback.to_string()
                        } else {
                            env_dev.to_string()
                        }
                    } else {
                        raw_dev.to_string()
                    };
                    let conflicts_count = conflict.diff.summary.conflicts_count;
                    let is_rollback_badge =
                        conflicts_count == 0 && conflict.diff.remote_rolled_back;
                    let added_total =
                        conflict.diff.summary.local_added + conflict.diff.summary.remote_added;

                    c.child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .p_2p5()
                            .rounded(px(10.0))
                            .bg(pill_bg)
                            .border_1()
                            .border_color(amber.alpha(if dark { 0.34 } else { 0.28 }))
                            .items_center()
                            .justify_between()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1p5()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .rounded(px(999.0))
                                                    .flex_shrink_0()
                                                    .bg(amber),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(pal.text_primary)
                                                    .child(txt.conflict_title),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .text_color(pal.text_secondary)
                                                    .child(dev_name),
                                            ),
                                    )
                                    .when(
                                        conflicts_count > 0
                                            || is_rollback_badge
                                            || added_total > 0,
                                        |col| {
                                            col.child(
                                                h_flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .when(conflicts_count > 0, |row| {
                                                        row.child(
                                                            div()
                                                                .px_1p5()
                                                                .py(px(1.5))
                                                                .rounded(px(999.0))
                                                                .bg(amber.alpha(if dark {
                                                                    0.22
                                                                } else {
                                                                    0.14
                                                                }))
                                                                .text_size(px(10.5))
                                                                .font_medium()
                                                                .text_color(amber_text)
                                                                .child(
                                                                    UiText::conflict_count_badge(
                                                                        lang,
                                                                        conflicts_count,
                                                                    ),
                                                                ),
                                                        )
                                                    })
                                                    .when(is_rollback_badge, |row| {
                                                        row.child(
                                                            div()
                                                                .px_1p5()
                                                                .py(px(1.5))
                                                                .rounded(px(999.0))
                                                                .bg(amber.alpha(if dark {
                                                                    0.22
                                                                } else {
                                                                    0.14
                                                                }))
                                                                .text_size(px(10.5))
                                                                .font_medium()
                                                                .text_color(amber_text)
                                                                .child(txt.conflict_badge_rollback),
                                                        )
                                                    })
                                                    .when(added_total > 0, |row| {
                                                        row.child(
                                                            div()
                                                                .px_1p5()
                                                                .py(px(1.5))
                                                                .rounded(px(999.0))
                                                                .bg(emerald.alpha(if dark {
                                                                    0.18
                                                                } else {
                                                                    0.12
                                                                }))
                                                                .text_size(px(10.5))
                                                                .font_medium()
                                                                .text_color(emerald)
                                                                .child(
                                                                    UiText::conflict_added_badge(
                                                                        lang,
                                                                        added_total,
                                                                    ),
                                                                ),
                                                        )
                                                    }),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                div()
                                    .id("prefs-backup-open-conflict-sheet")
                                    .flex_shrink_0()
                                    .h(px(26.0))
                                    .px_3()
                                    .rounded(px(7.0))
                                    .bg(accent)
                                    .hover(|s| s.opacity(0.9))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(gpui::white())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_conflict_sheet(window, cx);
                                    }))
                                    .child(txt.conflict_resolve_btn),
                            ),
                    )
                })
            });

        v_flex()
            .gap_3p5()
            .child(self.pref_row(txt.pref_database, 0, elapsed, reduce, pal, db_control))
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.backup_auto_section,
                1,
                elapsed,
                reduce,
                pal,
                auto_control,
            ))
            .child(self.pref_divider(pal))
            .child(self.pref_row(
                txt.backup_server_section,
                2,
                elapsed,
                reduce,
                pal,
                server_control,
            ))
            .child(self.pref_divider(pal))
            .child({
                let st_enabled = self.prefs.screen_time_enabled;
                let connected = self.screen_time.is_connected();
                let st_dir = self.screen_time.data_dir_display();
                let st_err = (!connected)
                    .then(|| self.screen_time.last_error().map(ToString::to_string))
                    .flatten();
                self.pref_row(
                    txt.st_clipflow_source,
                    3,
                    elapsed,
                    reduce,
                    pal,
                    v_flex()
                        .gap_2()
                        .child(self.mac_checkbox(
                            ("prefs-st-enabled", 0),
                            st_enabled,
                            txt.pref_enable_screen_time.to_string(),
                            None,
                            accent,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                this.set_screen_time_enabled(!this.prefs.screen_time_enabled, cx);
                            }),
                        ))
                        .when(st_enabled, |col| {
                            col.child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .pt(px(2.0))
                                    .child(
                                        div()
                                            .w(px(7.5))
                                            .h(px(7.5))
                                            .rounded(px(999.0))
                                            .bg(if connected {
                                                rgb(0x22C55E)
                                            } else {
                                                rgb(0x9CA3AF)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .child(if connected {
                                                txt.st_connected
                                            } else {
                                                txt.st_disconnected
                                            }),
                                    ),
                            )
                            .when_some(st_dir.clone(), |el, dir| {
                                el.child(
                                    div()
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded(px(8.0))
                                        .bg(pill_bg)
                                        .text_size(px(11.0))
                                        .text_color(pal.text_secondary)
                                        .truncate()
                                        .child(dir),
                                )
                            })
                            .when_some(st_err, |el, err| {
                                el.child(
                                    div()
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded(px(8.0))
                                        .bg(pill_bg)
                                        .text_size(px(10.5))
                                        .text_color(pal.text_muted)
                                        .truncate()
                                        .child(err),
                                )
                            })
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("prefs-st-redetect")
                                            .h(px(26.0))
                                            .px_3()
                                            .rounded(px(7.0))
                                            .bg(pill_bg)
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.screen_time.reconnect(
                                                    this.prefs.clipflow_data_dir.as_deref(),
                                                    this.prefs.lang,
                                                );
                                                this.st_pending_scroll = true;
                                                cx.notify();
                                            }))
                                            .child(Icon::new(IconName::Activity).size(px(12.5)))
                                            .child(txt.st_redetect),
                                    )
                                    .when(connected, |row| {
                                        row.child(
                                            div()
                                                .id("prefs-st-open-folder")
                                                .h(px(26.0))
                                                .px_3()
                                                .rounded(px(7.0))
                                                .bg(pill_bg)
                                                .hover(|s| s.bg(pal.bg_hover))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .gap_1p5()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_primary)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.open_clipflow_data_folder(cx);
                                                }))
                                                .child(
                                                    Icon::new(IconName::FolderOpen).size(px(12.5)),
                                                )
                                                .child(txt.pref_open_folder),
                                        )
                                    }),
                            )
                        }),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_about(
        &self,
        pill_bg: Hsla,
        accent: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let reduce = cx.reduce_motion();
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.032, 8.0, reduce);
        let (u_y, u_o) = cascade_in(elapsed, 1, 0.036, 9.0, reduce);
        let (g_y, g_o) = cascade_in(elapsed, 2, 0.040, 10.0, reduce);
        let (f_y, f_o) = cascade_in(elapsed, 3, 0.044, 8.0, reduce);

        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let card_border = if dark {
            gpui::white().alpha(0.08)
        } else {
            pal.border.alpha(0.85)
        };

        let (update_status_text, update_has_new, update_is_err) = match &self.updater.status {
            UpdateStatus::Idle | UpdateStatus::UpToDate => (txt.update_up_to_date.to_string(), false, false),
            UpdateStatus::Checking => (txt.update_checking.to_string(), false, false),
            UpdateStatus::Available(info) => (
                format!("{} v{}", txt.update_available_prefix, info.version),
                true,
                false,
            ),
            UpdateStatus::Downloading {
                downloaded, total, ..
            } => {
                let s = if *total > 0 {
                    let pct = ((*downloaded as f64 / *total as f64) * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u32;
                    format!("{} {pct}%", txt.update_downloading)
                } else {
                    format!("{}…", txt.update_downloading)
                };
                (s, true, false)
            }
            UpdateStatus::Installing { .. } => (txt.update_installing.to_string(), true, false),
            UpdateStatus::Error(err) => (err.clone(), false, true),
        };
        let update_busy = self.updater.is_busy();
        let auto_update_on = self.prefs.auto_check_updates;
        let toggle_track_bg = if auto_update_on {
            accent
        } else if dark {
            gpui::white().alpha(0.16)
        } else {
            gpui::black().alpha(0.14)
        };

        let feat_tile = |icon: IconName,
                         color: CalendarColor,
                         title: &'static str,
                         desc: &'static str| {
            let cc = pal.card_styled(color, dark, CardStyle::Classic);
            h_flex()
                .flex_1()
                .min_w_0()
                .p_2p5()
                .rounded(px(11.0))
                .bg(pill_bg)
                .border_1()
                .border_color(card_border)
                .items_start()
                .gap_2p5()
                .child(
                    div()
                        .mt(px(1.0))
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(7.5))
                        .bg(cc.bg)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(13.5)).text_color(cc.bar)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(pal.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(pal.text_secondary)
                                .child(desc),
                        ),
                )
        };

        v_flex()
            .w_full()
            .gap_3p5()
            // 1. 顶部品牌标识 + 版本徽章 + 简介
            .child(
                h_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .w(px(62.0))
                            .h(px(62.0))
                            .rounded(px(15.0))
                            .shadow_md()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(APP_ICON_ASSET).w(px(62.0)).h(px(62.0))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(19.0))
                                            .font_bold()
                                            .text_color(pal.text_primary)
                                            .child("Day0"),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.5))
                                            .rounded(px(999.0))
                                            .bg(pill_bg)
                                            .border_1()
                                            .border_color(card_border)
                                            .text_size(px(10.5))
                                            .font_semibold()
                                            .text_color(pal.text_secondary)
                                            .child(version),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(px(18.0))
                                    .text_color(pal.text_secondary)
                                    .child(txt.about_intro),
                            ),
                    ),
            )
            // 1.5 软件更新与更新公告卡片
            .child(
                v_flex()
                    .relative()
                    .top(px(u_y))
                    .opacity(u_o)
                    .w_full()
                    .px_3p5()
                    .py_2p5()
                    .rounded(px(11.0))
                    .bg(pill_bg)
                    .border_1()
                    .border_color(if update_has_new {
                        accent.alpha(0.45)
                    } else {
                        card_border
                    })
                    .gap_2()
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
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(7.0))
                                            .h(px(7.0))
                                            .rounded(px(999.0))
                                            .flex_shrink_0()
                                            .bg(if update_is_err {
                                                rgb(0xEF4444).into()
                                            } else if update_has_new {
                                                accent
                                            } else {
                                                rgb(0x10B981).into()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(pal.text_primary)
                                            .child(txt.update_section),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.5))
                                            .text_color(if update_is_err {
                                                rgb(if dark { 0xFCA5A5 } else { 0xDC2626 }).into()
                                            } else if update_has_new {
                                                accent
                                            } else {
                                                pal.text_secondary
                                            })
                                            .truncate()
                                            .child(update_status_text),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .id("prefs-about-release-notes")
                                            .h(px(25.0))
                                            .px_2p5()
                                            .rounded(px(7.0))
                                            .bg(if dark {
                                                gpui::white().alpha(0.07)
                                            } else {
                                                gpui::black().alpha(0.045)
                                            })
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.5))
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_update_modal(true, cx);
                                            }))
                                            .child(txt.update_notes_btn),
                                    )
                                    .child(
                                        div()
                                            .id("prefs-about-check-update")
                                            .h(px(25.0))
                                            .px_2p5()
                                            .rounded(px(7.0))
                                            .bg(if update_has_new {
                                                accent
                                            } else {
                                                accent.alpha(if dark { 0.18 } else { 0.11 })
                                            })
                                            .when(update_has_new || !update_busy, |el| {
                                                el.hover(|s| {
                                                    s.bg(if update_has_new {
                                                        rgb(0xDC4F06).into()
                                                    } else {
                                                        accent.alpha(if dark { 0.26 } else { 0.17 })
                                                    })
                                                })
                                                .cursor_pointer()
                                            })
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.5))
                                            .font_semibold()
                                            .text_color(if update_has_new {
                                                gpui::white()
                                            } else {
                                                accent
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if update_has_new {
                                                    this.open_update_modal(false, cx);
                                                } else if !this.updater.is_busy() {
                                                    this.check_for_updates(true, cx);
                                                }
                                            }))
                                            .child(if update_has_new {
                                                txt.update_now
                                            } else if update_busy {
                                                txt.update_checking
                                            } else {
                                                txt.update_check_btn
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .pt_1p5()
                            .border_t_1()
                            .border_color(pal.grid_line)
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.text_secondary)
                                    .child(txt.update_auto_check),
                            )
                            .child(
                                div()
                                    .id("prefs-about-auto-update-toggle")
                                    .w(px(34.0))
                                    .h(px(19.0))
                                    .rounded(px(999.0))
                                    .bg(toggle_track_bg)
                                    .cursor_pointer()
                                    .p(px(2.0))
                                    .flex()
                                    .items_center()
                                    .when(auto_update_on, |el| el.justify_end())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prefs.auto_check_updates =
                                            !this.prefs.auto_check_updates;
                                        this.store.save_prefs(&this.prefs);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(15.0))
                                            .h(px(15.0))
                                            .rounded(px(999.0))
                                            .bg(gpui::white())
                                            .shadow_xs(),
                                    ),
                            ),
                    ),
            )
            // 2. 2×2 核心特性速览卡片
            .child(
                v_flex()
                    .relative()
                    .top(px(g_y))
                    .opacity(g_o)
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(feat_tile(
                                IconName::CalendarPlus,
                                CalendarColor::Amber,
                                txt.about_feat_nlp_title,
                                txt.about_feat_nlp_desc,
                            ))
                            .child(feat_tile(
                                IconName::Columns3,
                                CalendarColor::Mint,
                                txt.about_feat_zoom_title,
                                txt.about_feat_zoom_desc,
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(feat_tile(
                                IconName::Hand,
                                CalendarColor::Sky,
                                txt.about_feat_drag_title,
                                txt.about_feat_drag_desc,
                            ))
                            .child(feat_tile(
                                IconName::Database,
                                CalendarColor::Lavender,
                                txt.about_feat_local_title,
                                txt.about_feat_local_desc,
                            )),
                    ),
            )
            // 3. 技术栈徽章 + GitHub 仓库入口
            .child(
                h_flex()
                    .relative()
                    .top(px(f_y))
                    .opacity(f_o)
                    .w_full()
                    .pt_2p5()
                    .border_t_1()
                    .border_color(pal.grid_line)
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child("GPL-3.0"),
                    )
                    .child(
                        h_flex()
                            .id("prefs-about-github")
                            .h(px(27.0))
                            .px_3()
                            .rounded(px(8.0))
                            .bg(accent.alpha(if dark { 0.18 } else { 0.11 }))
                            .border_1()
                            .border_color(accent.alpha(0.38))
                            .hover(|s| s.bg(accent.alpha(if dark { 0.26 } else { 0.17 })))
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .text_xs()
                            .font_semibold()
                            .text_color(accent)
                            .on_click(cx.listener(|this, _, _, _| {
                                this.open_external_url(GITHUB_REPO_URL);
                            }))
                            .child(txt.about_github)
                            .child(
                                Icon::new(IconName::ExternalLink)
                                    .size(px(11.5))
                                    .text_color(accent),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// 暴露给 `Day0App::render()` 的统一设置窗口打开弹簧配置。
pub(crate) const PREFS_OPEN_SPRING: crate::kit::Spring = SPRING_REEL;

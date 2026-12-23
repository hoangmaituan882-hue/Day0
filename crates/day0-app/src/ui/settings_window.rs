use gpui::{
    AnyElement, Context, CursorStyle, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, Window, div, img,
    prelude::FluentBuilder, px, relative, rgb,
};
use gpui_base::spring;
use gpui_component::{Icon, StyledExt, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{AppLang, CalendarColor, CardStyle, ViewMode};
use day0_core::storage::db_file_path;

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, SPRING_REEL, cascade_in};

const WIN_W: f32 = 556.0;
const LABEL_COL_W: f32 = 128.0;
const DAY_OPTIONS: [usize; 6] = [1, 3, 5, 7, 8, 14];
const GITHUB_REPO_URL: &str = "https://github.com/hoangmaituan882-hue/Day0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Calendar,
    Privacy,
    Appearance,
    Data,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Calendar,
        Self::Privacy,
        Self::Appearance,
        Self::Data,
        Self::About,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Calendar => 1,
            Self::Privacy => 2,
            Self::Appearance => 3,
            Self::Data => 4,
            Self::About => 5,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Calendar => IconName::Calendar,
            Self::Privacy => IconName::Hand,
            Self::Appearance => IconName::Contrast,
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
        let lang_slide = spring(
            "day0-prefs-lang-slide",
            if lang == AppLang::Ja { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let view_slide = spring(
            "day0-prefs-view-slide",
            match self.prefs.view_mode {
                ViewMode::Grid => 0.0_f32,
                ViewMode::Agenda => 1.0_f32,
                ViewMode::ScreenTime => 2.0_f32,
            },
            SPRING_CONTROL,
            window,
            cx,
        );
        let theme_slide = spring(
            "day0-prefs-theme-slide",
            if dark { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let density_slide = spring(
            "day0-prefs-density-slide",
            self.current_density_index() as f32,
            SPRING_CONTROL,
            window,
            cx,
        );

        let win_size = window.viewport_size();
        let win_w = f32::from(win_size.width).max(600.0);
        let win_h = f32::from(win_size.height).max(460.0);
        let base_left = ((win_w - WIN_W) * 0.5).max(16.0);
        let base_top = (win_h * 0.16).clamp(52.0, (win_h - 320.0).max(52.0));
        let cur_left = (base_left + f32::from(self.prefs_offset.x))
            .clamp(12.0, (win_w - WIN_W - 12.0).max(12.0));
        let cur_top = (base_top + f32::from(self.prefs_offset.y))
            .clamp(38.0, (win_h - 220.0).max(38.0));

        let ot = if reduce {
            1.0
        } else {
            open_t.clamp(0.0, 1.0)
        };
        let slide_y = (1.0 - ot) * 10.0;
        let opacity = ot.clamp(0.15, 1.0);

        let header_bg: Hsla = if dark {
            rgb(0x202126).into()
        } else {
            rgb(0xfafafa).into()
        };
        let body_bg: Hsla = if dark {
            rgb(0x18191d).into()
        } else {
            gpui::white().into()
        };
        let active_tile_bg: Hsla = if dark {
            gpui::white().alpha(0.10)
        } else {
            gpui::white().into()
        };
        let pill_bg: Hsla = if dark {
            gpui::white().alpha(0.07)
        } else {
            pal.bg_pill
        };
        let thumb_bg: Hsla = if dark {
            gpui::white().alpha(0.16)
        } else {
            gpui::white().into()
        };
        let accent = pal.today_badge_bg;

        let body_content = match active_tab {
            SettingsTab::General => {
                self.render_tab_general(lang_slide, pill_bg, thumb_bg, tab_elapsed, txt, pal, cx)
            }
            SettingsTab::Calendar => self.render_tab_calendar(
                view_slide,
                pill_bg,
                thumb_bg,
                accent,
                tab_elapsed,
                txt,
                pal,
                cx,
            ),
            SettingsTab::Privacy => {
                self.render_tab_privacy(accent, tab_elapsed, txt, pal, cx)
            }
            SettingsTab::Appearance => self.render_tab_appearance(
                theme_slide,
                density_slide,
                pill_bg,
                thumb_bg,
                accent,
                tab_elapsed,
                txt,
                pal,
                cx,
            ),
            SettingsTab::Data => self.render_tab_data(pill_bg, tab_elapsed, txt, pal, cx),
            SettingsTab::About => self.render_tab_about(pill_bg, accent, tab_elapsed, txt, pal, cx),
        };

        div()
            .id("prefs-window-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::black().alpha(if dark { 0.36 * ot } else { 0.14 * ot }))
            .on_mouse_move(cx.listener(Self::on_prefs_drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_settings_window(window, cx);
                }),
            )
            .child(
                v_flex()
                    .id("prefs-window-shell")
                    .absolute()
                    .left(px(cur_left))
                    .top(px(cur_top + slide_y))
                    .w(px(WIN_W))
                    .rounded(px(16.0))
                    .bg(body_bg)
                    .border_1()
                    .border_color(if dark {
                        gpui::white().alpha(0.12)
                    } else {
                        gpui::black().alpha(0.11)
                    })
                    .shadow_xl()
                    .overflow_hidden()
                    .opacity(opacity)
                    .occlude()
                    .on_mouse_move(cx.listener(Self::on_prefs_drag_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_prefs_drag_up))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // ─── 1. macOS 设置窗口顶栏 + 水平图标工具栏（rounded_t 贴合外框圆角，彻底消除上方直角） ───
                    .child(
                        v_flex()
                            .w_full()
                            .rounded_t(px(15.0))
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(pal.border)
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
                                div().px_4().pb_2p5().pt_0p5().child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(56.0))
                                        .flex()
                                        .items_center()
                                        // 滑动浮起白底卡片（按 6 个标签精确居中分配槽位）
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
                                            let fg = if selected {
                                                accent
                                            } else {
                                                pal.text_secondary
                                            };
                                            v_flex()
                                                .id(("prefs-tab", tab.index()))
                                                .relative()
                                                .flex_1()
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
                                                    Icon::new(tab.icon())
                                                        .size(px(20.0))
                                                        .text_color(fg),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_medium()
                                                        .text_color(fg)
                                                        .child(tab.label(txt)),
                                                )
                                        })),
                                ),
                            ),
                    )
                    // ─── 2. 右对齐标签 + 左对齐控件的经典 macOS 偏好表单区 ───
                    .child(div().w_full().px_6().py_5().child(body_content)),
            )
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
                    .w(px(180.0))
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
                            .left(px(2.5 + lang_slide.clamp(0.0, 1.0) * 87.5))
                            .w(px(87.5))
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
                txt.pref_view_mode,
                1,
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
                            .left(px(2.5 + view_slide.clamp(0.0, 2.0) * 76.33))
                            .w(px(76.33))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [
                            (ViewMode::Grid, txt.pref_view_grid),
                            (ViewMode::Agenda, txt.pref_view_agenda),
                            (ViewMode::ScreenTime, txt.pref_view_screen_time),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (mode, label))| {
                            let active = self.prefs.view_mode == mode;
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
                        }),
                    ),
            ))
            .child(self.pref_row(
                txt.pref_panels,
                2,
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
                    let mut list: Vec<AnyElement> = Vec::with_capacity(CalendarColor::ALL.len());
                    for (idx, col) in CalendarColor::ALL.into_iter().enumerate() {
                        let visible = !self.hidden_colors.contains(&col);
                        let dot = pal
                            .card_styled(col, self.prefs.dark_mode, self.prefs.card_style)
                            .bar;
                        list.push(self.mac_checkbox(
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
                        ));
                    }
                    list
                }),
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab_appearance(
        &self,
        theme_slide: f32,
        density_slide: f32,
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
        let density_idx = self.current_density_index();
        let card_style = self.prefs.card_style;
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
                    .w(px(180.0))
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
                            .left(px(2.5 + theme_slide.clamp(0.0, 1.0) * 87.5))
                            .w(px(87.5))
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
                txt.menu_density,
                1,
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
                            .left(px(2.5 + density_slide.clamp(0.0, 2.0) * 76.33))
                            .w(px(76.33))
                            .rounded(px(7.0))
                            .bg(thumb_bg)
                            .shadow_xs(),
                    )
                    .children(
                        [txt.pref_compact, txt.pref_standard, txt.pref_spacious]
                            .into_iter()
                            .enumerate()
                            .map(|(idx, label)| {
                                let active = density_idx == idx;
                                div()
                                    .id(("prefs-dens", idx))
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
                                        this.set_density_preset(idx, window, cx);
                                    }))
                                    .child(label)
                            }),
                    ),
            ))
            // 卡片样式：双微型可视化预览卡（柔和带色条 vs 饱满纯色块）
            .child(self.pref_row(
                txt.pref_card_style,
                2,
                elapsed,
                reduce,
                pal,
                h_flex().gap_3().children(
                    [
                        (CardStyle::Classic, txt.pref_card_classic),
                        (CardStyle::Solid, txt.pref_card_solid),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (style, label))| {
                        let selected = card_style == style;
                        let is_solid = style == CardStyle::Solid;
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
                                    .w(px(110.0))
                                    .h(px(54.0))
                                    .p(px(7.0))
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
                                    .child(if !is_solid {
                                        // 微缩「柔和」卡：淡粉彩底 + 左侧圆角竖条 + 两条占位线
                                        div()
                                            .w_full()
                                            .h(px(34.0))
                                            .rounded(px(5.0))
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
                                                            .rounded(px(999.0))
                                                            .bg(classic_mint.bar),
                                                    ),
                                            )
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .pl(px(6.0))
                                                    .pr(px(8.0))
                                                    .gap(px(4.5))
                                                    .child(
                                                        div()
                                                            .w(px(28.0))
                                                            .h(px(3.0))
                                                            .rounded(px(999.0))
                                                            .bg(classic_mint.meta.alpha(0.65)),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(px(54.0))
                                                            .h(px(4.0))
                                                            .rounded(px(999.0))
                                                            .bg(classic_mint.title.alpha(0.85)),
                                                    ),
                                            )
                                    } else {
                                        // 微缩「色块」卡：无色条高饱和青绿纯色块 + 深墨图标点与标题线
                                        div()
                                            .w_full()
                                            .h(px(34.0))
                                            .px(px(8.0))
                                            .rounded(px(5.0))
                                            .bg(solid_mint.bg)
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .child(
                                                Icon::new(IconName::Cross)
                                                    .size(px(10.5))
                                                    .text_color(solid_mint.title),
                                            )
                                            .child(
                                                div()
                                                    .w(px(50.0))
                                                    .h(px(4.5))
                                                    .rounded(px(999.0))
                                                    .bg(solid_mint.title.alpha(0.88)),
                                            )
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
            .into_any_element()
    }

    fn render_tab_data(
        &self,
        pill_bg: Hsla,
        elapsed: Option<f32>,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let db = db_file_path();
        let db_str = db.display().to_string();
        let stats = match self.prefs.lang {
            AppLang::Zh => format!("{} 条日程 · {} 项待办", self.events.len(), self.todos.len()),
            AppLang::Ja => format!("予定 {}件 · タスク {}件", self.events.len(), self.todos.len()),
        };

        v_flex()
            .gap_3p5()
            .child(self.pref_row(
                txt.pref_database,
                0,
                elapsed,
                reduce,
                pal,
                v_flex()
                    .gap_2()
                    .child(
                        div()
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
                        h_flex().child(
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
                                .child(Icon::new(IconName::FolderOpen).size(px(13.0)))
                                .child(txt.pref_open_folder),
                        ),
                    ),
            ))
            .child(self.pref_row(
                txt.pref_storage_stats,
                1,
                elapsed,
                reduce,
                pal,
                div()
                    .pt(px(4.0))
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(stats),
            ))
            .child({
                let connected = self.screen_time.is_connected();
                let st_dir = self.screen_time.data_dir_display();
                let st_err = (!connected)
                    .then(|| self.screen_time.last_error().map(ToString::to_string))
                    .flatten();
                self.pref_row(
                    txt.st_clipflow_source,
                    2,
                    elapsed,
                    reduce,
                    pal,
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .pt(px(4.0))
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
                                            .child(Icon::new(IconName::FolderOpen).size(px(12.5)))
                                            .child(txt.pref_open_folder),
                                    )
                                }),
                        ),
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
        let (g_y, g_o) = cascade_in(elapsed, 1, 0.040, 10.0, reduce);
        let (f_y, f_o) = cascade_in(elapsed, 2, 0.044, 8.0, reduce);

        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let card_border = if dark {
            gpui::white().alpha(0.08)
        } else {
            pal.border.alpha(0.85)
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
                                    )
                                    .child(
                                        h_flex()
                                            .ml_1()
                                            .items_center()
                                            .gap(px(4.5))
                                            .children(CalendarColor::ALL.into_iter().map(|c| {
                                                let cc = pal.card_styled(c, dark, CardStyle::Solid);
                                                div()
                                                    .w(px(6.0))
                                                    .h(px(6.0))
                                                    .rounded(px(999.0))
                                                    .bg(cc.bg)
                                            })),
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
                                IconName::Sparkles,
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
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .children(["Rust · GPUI 0.3", "SQLite WAL", "GPL-3.0"].into_iter().map(
                                |tag| {
                                    div()
                                        .px_2()
                                        .py(px(2.5))
                                        .rounded(px(6.0))
                                        .bg(pill_bg)
                                        .text_size(px(10.5))
                                        .font_medium()
                                        .text_color(pal.text_muted)
                                        .child(tag)
                                },
                            )),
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
pub(crate) const PREFS_OPEN_SPRING: gpui_base::Spring = SPRING_REEL;

use std::f32::consts::PI;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, Pixels, StatefulInteractiveElement, Styled, Window, canvas, div,
    img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, rgb,
};
use gpui_component::{Icon, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{AppLang, CalendarColor, CardStyle, ViewMode};

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::i18n::UiText;
use crate::ui::motion::{cascade_in, smoothstep};

const INTRO_HOLD_END: f32 = 0.60;
const INTRO_PORTAL_DUR: f32 = 0.78;
const INTRO_TOTAL_SECS: f32 = 1.65;
const STEP_ANIM_SECS: f32 = 0.45;
const CLOSE_ANIM_SECS: f32 = 0.28;

/// 向 `PathBuilder` 追加一条连续曲率 macOS 超椭圆（`n = 5.0`）闭合轮廓。
/// `ccw = true` 时按逆时针写入，配合 `FillRule::EvenOdd` 用于在幕布中镂空中心传送门或图标内洞。
fn append_squircle(
    b: &mut PathBuilder,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    ccw: bool,
    steps: usize,
) {
    let exp = 2.0 / 5.0_f32;
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let theta = if ccw { -frac * 2.0 * PI } else { frac * 2.0 * PI };
        let ct = theta.cos();
        let st = theta.sin();
        let x = cx + half_w * ct.signum() * ct.abs().powf(exp);
        let y = cy + half_h * st.signum() * st.abs().powf(exp);
        if i == 0 {
            b.move_to(point(px(x), px(y)));
        } else {
            b.line_to(point(px(x), px(y)));
        }
    }
    b.close();
}

/// 追加圆角矩形轮廓（用于开场白色 Day0 剪影里的胶囊孔与竖条饰点）。
fn append_rrect(b: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let rr = r.min(w * 0.5).min(h * 0.5);
    let corners = [
        (x + w - rr, y + rr, -PI * 0.5, 0.0),
        (x + w - rr, y + h - rr, 0.0, PI * 0.5),
        (x + rr, y + h - rr, PI * 0.5, PI),
        (x + rr, y + rr, PI, PI * 1.5),
    ];
    let mut first = true;
    for (acx, acy, a0, a1) in corners {
        for s in 0..=5 {
            let a = a0 + (a1 - a0) * (s as f32 / 5.0);
            let pt = point(px(acx + a.cos() * rr), px(acy + a.sin() * rr));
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

/// 追加椭圆轮廓（用于开场白色 Day0 剪影中心的几何 `0` 外环与内洞）。
fn append_ellipse(b: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32, steps: usize) {
    for i in 0..=steps {
        let a = (i as f32 / steps as f32) * 2.0 * PI;
        let pt = point(px(cx + a.cos() * rx), px(cy + a.sin() * ry));
        if i == 0 {
            b.move_to(pt);
        } else {
            b.line_to(pt);
        }
    }
    b.close();
}

/// 绘制全屏 macOS 落日极光幕布与中心扩张 Day0 超椭圆传送门（复刻参考视频的惊艳开场转场）。
fn paint_intro_curtain(
    bounds: Bounds<Pixels>,
    intro_t: f32,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width).max(300.0);
    let h = f32::from(bounds.size.height).max(300.0);
    let cx = ox + w * 0.5;
    let cy = oy + h * 0.5 - 32.0;

    let portal_u = ((intro_t - INTRO_HOLD_END) / INTRO_PORTAL_DUR).clamp(0.0, 1.0);
    let curtain_alpha = if portal_u > 0.84 {
        (1.0 - (portal_u - 0.84) / 0.16).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if curtain_alpha <= 0.005 {
        return;
    }

    // 1. 幕布外框 + 中心扩张超椭圆镂空（EvenOdd 传送门直接透出下方真实欢迎页！）
    let max_diag = w.hypot(h) * 0.72;
    let mut curtain = PathBuilder::fill();
    curtain.move_to(point(px(ox - 4.0), px(oy - 4.0)));
    curtain.line_to(point(px(ox + w + 4.0), px(oy - 4.0)));
    curtain.line_to(point(px(ox + w + 4.0), px(oy + h + 4.0)));
    curtain.line_to(point(px(ox - 4.0), px(oy + h + 4.0)));
    curtain.close();

    if portal_u > 0.001 {
        let ease = portal_u * portal_u * (3.0 - 2.0 * portal_u);
        let portal_half = 42.0 + (max_diag - 42.0) * ease.powf(2.15);
        append_squircle(&mut curtain, cx, cy, portal_half, portal_half, true, 64);
    }

    // 主渐变：天际紫蓝（左下）→ 珊瑚橙金（右上），高度贴合 Day0 品牌暖色系与参考视频观感
    let bg_main = linear_gradient(
        52.0,
        linear_color_stop(Hsla::from(rgb(0x4F7BFF)).alpha(curtain_alpha), 0.0),
        linear_color_stop(Hsla::from(rgb(0xFF7A1A)).alpha(curtain_alpha), 1.0),
    );
    if let Ok(path) = curtain.build() {
        window.paint_path(path, bg_main);
    }

    // 叠加第二层斜向洋红珊瑚柔光（同步镂空同一传送门，营造三色极光层次感）
    let mut glow = PathBuilder::fill();
    glow.move_to(point(px(ox - 4.0), px(oy - 4.0)));
    glow.line_to(point(px(ox + w + 4.0), px(oy - 4.0)));
    glow.line_to(point(px(ox + w + 4.0), px(oy + h + 4.0)));
    glow.line_to(point(px(ox - 4.0), px(oy + h + 4.0)));
    glow.close();
    if portal_u > 0.001 {
        let ease = portal_u * portal_u * (3.0 - 2.0 * portal_u);
        let portal_half = 42.0 + (max_diag - 42.0) * ease.powf(2.15);
        append_squircle(&mut glow, cx, cy, portal_half, portal_half, true, 64);
    }
    let bg_accent = linear_gradient(
        142.0,
        linear_color_stop(Hsla::from(rgb(0xEC4899)).alpha(0.46 * curtain_alpha), 0.0),
        linear_color_stop(Hsla::from(rgb(0xFFB830)).alpha(0.42 * curtain_alpha), 1.0),
    );
    if let Ok(path) = glow.build() {
        window.paint_path(path, bg_accent);
    }

    // 2. 开场白色雕塑感 Day0 徽章剪影（弹入停顿，随后在传送门破开前 20% 丝滑融化为彩色真图标）
    let emblem_in = (intro_t / 0.42).clamp(0.0, 1.0);
    // 轻盈弹性过冲曲线（0.66 → 1.04 → 1.00）
    let pop_scale = if emblem_in < 0.72 {
        let u = emblem_in / 0.72;
        let ease = 1.0 - (1.0 - u).powi(3);
        0.66 + (1.04 - 0.66) * ease
    } else {
        let u = (emblem_in - 0.72) / 0.28;
        1.04 - 0.04 * smoothstep(0.0, 1.0, u)
    };
    let emblem_alpha = smoothstep(0.0, 0.22, intro_t) * (1.0 - smoothstep(0.0, 0.22, portal_u));
    if emblem_alpha > 0.01 {
        let half = 44.0 * pop_scale;

        // 柔和悬空投影
        let mut sh = PathBuilder::fill();
        append_squircle(&mut sh, cx, cy + 5.0 * pop_scale, half, half, false, 48);
        if let Ok(p) = sh.build() {
            window.paint_path(p, gpui::black().alpha(0.16 * emblem_alpha));
        }

        // 白色超椭圆本体 + 顶部双胶囊孔 + 中心几何 "0" 与右下竖条镂空（与真图标轮廓 1:1 呼应）
        let mut sym = PathBuilder::fill();
        append_squircle(&mut sym, cx, cy, half, half, false, 48);
        // 顶部两个极简横向胶囊孔
        let pin_w = half * 0.28;
        let pin_h = half * 0.095;
        let pin_y = cy - half * 0.66;
        append_rrect(&mut sym, cx - half * 0.42 - pin_w * 0.5, pin_y, pin_w, pin_h, pin_h * 0.5);
        append_rrect(&mut sym, cx + half * 0.42 - pin_w * 0.5, pin_y, pin_w, pin_h, pin_h * 0.5);
        // 顶栏细分割槽
        let sep_y = cy - half * 0.42;
        append_rrect(&mut sym, cx - half * 0.86, sep_y, half * 1.72, half * 0.055, half * 0.025);
        // 中央雕塑感 "0"（外椭圆镂空 + 内椭圆实心回填，EvenOdd 自动成环！）
        let zero_cy = cy + half * 0.16;
        append_ellipse(&mut sym, cx - half * 0.04, zero_cy, half * 0.34, half * 0.45, 36);
        append_ellipse(&mut sym, cx - half * 0.04, zero_cy, half * 0.18, half * 0.29, 32);
        // 右下标志性竖条微胶囊镂空
        append_rrect(
            &mut sym,
            cx + half * 0.38,
            zero_cy + half * 0.12,
            half * 0.11,
            half * 0.30,
            half * 0.055,
        );
        if let Ok(p) = sym.build() {
            window.paint_path(p, gpui::white().alpha(0.96 * emblem_alpha));
        }
    }
}

impl Day0App {
    /// 随时重播首次启动开场动画与新手引导（供设置页调用）。
    pub(crate) fn replay_onboarding(&mut self, cx: &mut Context<Self>) {
        self.prefs_window_open = false;
        self.settings_open = false;
        self.span_menu_open = false;
        self.draft = None;
        self.onboarding_open = true;
        self.onboarding_step = 0;
        self.onboarding_started_at = Some(Instant::now());
        self.onboarding_step_at = Some(Instant::now());
        self.onboarding_closing_at = None;
        cx.notify();
    }

    /// 切换引导步骤并触发错峰入场过渡。
    pub(crate) fn set_onboarding_step(&mut self, step: u8, cx: &mut Context<Self>) {
        let clamped = step.min(2);
        if self.onboarding_step != clamped {
            self.onboarding_step = clamped;
            self.onboarding_step_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// 完成或跳过新手引导：持久化标记并触发柔和淡出收尾进入主日历。
    pub(crate) fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.has_completed_onboarding {
            self.prefs.has_completed_onboarding = true;
            self.store.save_prefs(&self.prefs);
        }
        if cx.reduce_motion() {
            self.onboarding_open = false;
            self.onboarding_closing_at = None;
        } else if self.onboarding_closing_at.is_none() {
            self.onboarding_closing_at = Some(Instant::now());
        }
        cx.notify();
    }

    /// 渲染全屏开场动画 + 三步交互式 macOS 新手引导浮层（静止零 CPU 开销）。
    pub(crate) fn render_onboarding_overlay(
        &mut self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.onboarding_open {
            return None;
        }

        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let accent = pal.today_badge_bg;

        // 退场过渡检查
        let close_t = if let Some(closed_at) = self.onboarding_closing_at {
            let e = closed_at.elapsed().as_secs_f32();
            if reduce || e >= CLOSE_ANIM_SECS {
                self.onboarding_open = false;
                self.onboarding_closing_at = None;
                return None;
            }
            window.request_animation_frame();
            (e / CLOSE_ANIM_SECS).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let intro_t = if reduce {
            INTRO_TOTAL_SECS + 1.0
        } else {
            self.onboarding_started_at
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(INTRO_TOTAL_SECS + 1.0)
        };
        let step_elapsed = if reduce {
            None
        } else {
            self.onboarding_step_at.map(|t| t.elapsed().as_secs_f32())
        };

        let intro_active = !reduce && intro_t < INTRO_TOTAL_SECS;
        let step_animating = step_elapsed.is_some_and(|e| e < STEP_ANIM_SECS);
        if intro_active || step_animating {
            window.request_animation_frame();
        }

        let overlay_opacity = 1.0 - smoothstep(0.0, 1.0, close_t);
        let close_shift_y = -smoothstep(0.0, 1.0, close_t) * 14.0;
        let step = self.onboarding_step;

        let card_surface = if dark {
            Hsla::from(rgb(0x1D1F25))
        } else {
            Hsla::from(rgb(0xF6F6F8))
        };
        let tile_surface = if dark {
            Hsla::from(rgb(0x262932))
        } else {
            gpui::white()
        };

        // 欢迎页内容随传送门展开柔和浮现
        let welcome_reveal = if reduce || step != 0 {
            1.0
        } else {
            smoothstep(INTRO_HOLD_END + 0.08, INTRO_HOLD_END + 0.52, intro_t)
        };

        let step_body = match step {
            0 => self.render_onboarding_welcome(welcome_reveal, accent, txt, pal, cx),
            1 => self.render_onboarding_style(
                step_elapsed,
                reduce,
                dark,
                accent,
                card_surface,
                tile_surface,
                txt,
                pal,
                cx,
            ),
            _ => self.render_onboarding_gestures(
                step_elapsed,
                reduce,
                dark,
                accent,
                card_surface,
                tile_surface,
                txt,
                pal,
                cx,
            ),
        };

        let top_bar_opacity = if reduce {
            1.0
        } else {
            smoothstep(INTRO_HOLD_END + 0.35, INTRO_HOLD_END + 0.72, intro_t)
        };

        Some(
            div()
                .id("day0-onboarding-overlay")
                .absolute()
                .inset_0()
                .occlude()
                .bg(pal.bg_window)
                .opacity(overlay_opacity)
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // 顶栏复用原生 TitleBar（保留窗口拖拽与最小化/关闭热区，交互点与跳过按钮 `.occlude()` 防吞点击）
                .child(
                    TitleBar::new()
                        .bg(gpui::transparent_black())
                        .child(
                            h_flex()
                                .w_full()
                                .pr_2()
                                .items_center()
                                .justify_between()
                                .opacity(top_bar_opacity)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(6.5))
                                        .child(
                                            img(APP_ICON_ASSET)
                                                .w(px(16.0))
                                                .h(px(16.0))
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(pal.text_secondary)
                                                .child("Day0"),
                                        ),
                                )
                                // 三步进度胶囊点（支持直接点击切步）
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .occlude()
                                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                                            window.prevent_default();
                                        })
                                        .children((0..3u8).map(|i| {
                                            let active = i == step;
                                            div()
                                                .id(("ob-dot", i as usize))
                                                .w(px(if active { 18.0 } else { 6.0 }))
                                                .h(px(6.0))
                                                .rounded(px(999.0))
                                                .cursor_pointer()
                                                .bg(if active {
                                                    accent
                                                } else {
                                                    pal.border
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.set_onboarding_step(i, cx);
                                                }))
                                        })),
                                )
                                .child(
                                    div()
                                        .id("ob-top-skip")
                                        .occlude()
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(7.0))
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_muted)
                                        .hover(|s| {
                                            s.bg(pal.bg_hover).text_color(pal.text_primary)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                                            window.prevent_default();
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.finish_onboarding(cx);
                                        }))
                                        .child(txt.ob_skip),
                                ),
                        ),
                )
                // 中央内容舞台
                .child(
                    div()
                        .relative()
                        .top(px(close_shift_y))
                        .flex_1()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .pb(px(28.0))
                        .child(step_body),
                )
                // 开场极光幕布 + 扩张超椭圆传送门（位于顶层，完整展开后零绘制开销）
                .when(intro_t < INTRO_HOLD_END + INTRO_PORTAL_DUR + 0.04, |el| {
                    el.child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                paint_intro_curtain(bounds, intro_t, window);
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_onboarding_welcome(
        &self,
        reveal: f32,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon_y = (1.0 - reveal) * 8.0;
        let text_op = smoothstep(0.28, 0.92, reveal);
        let text_y = (1.0 - text_op) * 10.0;
        let btn_op = smoothstep(0.48, 1.0, reveal);
        let btn_y = (1.0 - btn_op) * 10.0;

        v_flex()
            .items_center()
            .gap_4()
            // 居中高清 macOS Liquid Glass 应用图标
            .child(
                div()
                    .relative()
                    .top(px(icon_y))
                    .w(px(96.0))
                    .h(px(96.0))
                    .rounded(px(22.0))
                    .shadow_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img(APP_ICON_ASSET).w(px(96.0)).h(px(96.0))),
            )
            // 标题 + 六色微点品牌呼吸条
            .child(
                v_flex()
                    .relative()
                    .top(px(text_y))
                    .opacity(text_op)
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_bold()
                            .text_color(pal.text_primary)
                            .child(txt.ob_welcome_title),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.0))
                            .children(CalendarColor::ALL.into_iter().map(|c| {
                                let cc = pal.card_styled(c, self.prefs.dark_mode, CardStyle::Solid);
                                div()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded(px(999.0))
                                    .bg(cc.bg)
                            })),
                    ),
            )
            // 主操作胶囊 + 跳过
            .child(
                v_flex()
                    .relative()
                    .top(px(btn_y))
                    .opacity(btn_op)
                    .mt_3()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .id("ob-welcome-next")
                            .h(px(36.0))
                            .px_5()
                            .rounded(px(999.0))
                            .bg(accent)
                            .hover(|s| s.bg(accent.alpha(0.90)))
                            .shadow_md()
                            .items_center()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .text_sm()
                            .font_semibold()
                            .text_color(gpui::white())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_onboarding_step(1, cx);
                            }))
                            .child(txt.ob_continue)
                            .child(
                                Icon::new(IconName::ArrowRight)
                                    .size(px(14.0))
                                    .text_color(gpui::white()),
                            ),
                    )
                    .child(
                        div()
                            .id("ob-welcome-skip")
                            .px_3()
                            .py_1()
                            .rounded(px(7.0))
                            .cursor_pointer()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_muted)
                            .hover(|s| s.text_color(pal.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.finish_onboarding(cx);
                            }))
                            .child(txt.ob_skip),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_onboarding_style(
        &self,
        elapsed: Option<f32>,
        reduce: bool,
        dark: bool,
        accent: Hsla,
        card_surface: Hsla,
        tile_surface: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.035, 10.0, reduce);
        let (b_y, b_o) = cascade_in(elapsed, 1, 0.045, 12.0, reduce);
        let (f_y, f_o) = cascade_in(elapsed, 2, 0.045, 8.0, reduce);

        let is_solid = self.prefs.card_style == CardStyle::Solid;
        let days_cur = self.prefs.days_count;
        let view_cur = self.prefs.view_mode;
        let lang_cur = self.prefs.lang;

        v_flex()
            .items_center()
            .gap_4()
            // 顶部双层微徽章（迷你 Day0 图标 + 珊瑚调色板徽标，致敬参考视频外观页）
            .child(
                v_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(40.0))
                                    .h(px(40.0))
                                    .rounded(px(10.0))
                                    .shadow_md()
                                    .child(img(APP_ICON_ASSET).w(px(40.0)).h(px(40.0))),
                            )
                            .child(
                                div()
                                    .ml(px(-8.0))
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(10.0))
                                    .bg(linear_gradient(
                                        135.0,
                                        linear_color_stop(Hsla::from(rgb(0xF97316)), 0.0),
                                        linear_color_stop(Hsla::from(rgb(0xEC4899)), 1.0),
                                    ))
                                    .shadow_md()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Palette)
                                            .size(px(18.0))
                                            .text_color(gpui::white()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_bold()
                            .text_color(pal.text_primary)
                            .child(txt.ob_style_title),
                    ),
            )
            // 一体化 macOS 视觉预览卡片（点击即刻实时生效）
            .child(
                v_flex()
                    .relative()
                    .top(px(b_y))
                    .opacity(b_o)
                    .w(px(556.0))
                    .p_4()
                    .rounded(px(18.0))
                    .bg(card_surface)
                    .border_1()
                    .border_color(pal.border.alpha(0.8))
                    .gap_3p5()
                    // Row 1: 主题外观（浅色/深色） + 卡片样式（柔和/色块）
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_4()
                            // 左侧：主题
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_theme),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2p5()
                                            .child(self.ob_theme_tile(
                                                "ob-theme-light",
                                                false,
                                                !dark,
                                                txt.pref_light,
                                                accent,
                                                pal,
                                                cx,
                                            ))
                                            .child(self.ob_theme_tile(
                                                "ob-theme-dark",
                                                true,
                                                dark,
                                                txt.pref_dark,
                                                accent,
                                                pal,
                                                cx,
                                            )),
                                    ),
                            )
                            // 中间细竖分隔线
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h(px(90.0))
                                    .mt(px(4.0))
                                    .bg(pal.grid_line),
                            )
                            // 右侧：卡片样式
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.pref_card_style),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2p5()
                                            .child(self.ob_card_style_tile(
                                                "ob-card-classic",
                                                CardStyle::Classic,
                                                !is_solid,
                                                txt.pref_card_classic,
                                                accent,
                                                tile_surface,
                                                dark,
                                                pal,
                                                cx,
                                            ))
                                            .child(self.ob_card_style_tile(
                                                "ob-card-solid",
                                                CardStyle::Solid,
                                                is_solid,
                                                txt.pref_card_solid,
                                                accent,
                                                tile_surface,
                                                dark,
                                                pal,
                                                cx,
                                            )),
                                    ),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(pal.grid_line))
                    // Row 2: 可见天数线框预览（1 / 3 / 5 / 7 天） + 网格/议程
                    .child(
                        v_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_secondary)
                                    .child(txt.pref_view_mode),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .children([1usize, 3, 5, 7].into_iter().map(|d| {
                                        let active =
                                            view_cur == ViewMode::Grid && days_cur == d;
                                        self.ob_days_tile(
                                            d,
                                            active,
                                            UiText::span_option_label(lang_cur, d),
                                            accent,
                                            tile_surface,
                                            pal,
                                            cx,
                                        )
                                    }))
                                    .child(self.ob_agenda_tile(
                                        view_cur == ViewMode::Agenda,
                                        txt.pref_view_agenda,
                                        accent,
                                        tile_surface,
                                        pal,
                                        cx,
                                    )),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(pal.grid_line))
                    // Row 3: 语言实时切换
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_secondary)
                                    .child(txt.menu_language),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .children(AppLang::ALL.into_iter().enumerate().map(
                                        |(i, code)| {
                                            let active = lang_cur == code;
                                            div()
                                                .id(("ob-lang", i))
                                                .px_3p5()
                                                .h(px(30.0))
                                                .rounded(px(9.0))
                                                .bg(if active {
                                                    accent.alpha(if dark { 0.22 } else { 0.12 })
                                                } else {
                                                    tile_surface
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    accent
                                                } else {
                                                    pal.border.alpha(0.7)
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(if active {
                                                    accent
                                                } else {
                                                    pal.text_primary
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.pick_language(code, window, cx);
                                                    },
                                                ))
                                                .child(code.native_name())
                                        },
                                    )),
                            ),
                    ),
            )
            // 底部返回 + 继续
            .child(self.render_onboarding_nav(
                1,
                f_y,
                f_o,
                accent,
                card_surface,
                txt.ob_continue,
                pal,
                cx,
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn ob_theme_tile(
        &self,
        id: &'static str,
        is_dark_tile: bool,
        selected: bool,
        label: &'static str,
        accent: Hsla,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let win_bg = if is_dark_tile {
            Hsla::from(rgb(0x16181D))
        } else {
            gpui::white()
        };
        let side_bg = if is_dark_tile {
            Hsla::from(rgb(0x21242C))
        } else {
            Hsla::from(rgb(0xF3F4F6))
        };
        let grad = if is_dark_tile {
            linear_gradient(
                135.0,
                linear_color_stop(Hsla::from(rgb(0x1E293B)), 0.0),
                linear_color_stop(Hsla::from(rgb(0x4F46E5)), 1.0),
            )
        } else {
            linear_gradient(
                135.0,
                linear_color_stop(Hsla::from(rgb(0x38BDF8)), 0.0),
                linear_color_stop(Hsla::from(rgb(0xFB923C)), 1.0),
            )
        };

        v_flex()
            .id(id)
            .items_center()
            .gap(px(5.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_dark_mode(is_dark_tile, window, cx);
            }))
            .child(
                div()
                    .w(px(96.0))
                    .h(px(64.0))
                    .p(px(2.5))
                    .rounded(px(13.0))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .child(
                        div()
                            .size_full()
                            .rounded(px(9.5))
                            .bg(grad)
                            .p(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                // 迷你 Day0 窗口缩略预览
                                h_flex()
                                    .size_full()
                                    .rounded(px(5.5))
                                    .bg(win_bg)
                                    .shadow_sm()
                                    .overflow_hidden()
                                    .child(
                                        v_flex()
                                            .w(px(20.0))
                                            .h_full()
                                            .bg(side_bg)
                                            .rounded_l(px(5.5))
                                            .p(px(3.5))
                                            .gap(px(2.5))
                                            .child(
                                                h_flex()
                                                    .gap(px(2.0))
                                                    .child(div().w(px(3.0)).h(px(3.0)).rounded(px(99.0)).bg(Hsla::from(rgb(0xEF4444))))
                                                    .child(div().w(px(3.0)).h(px(3.0)).rounded(px(99.0)).bg(Hsla::from(rgb(0xF59E0B))))
                                                    .child(div().w(px(3.0)).h(px(3.0)).rounded(px(99.0)).bg(Hsla::from(rgb(0x22C55E)))),
                                            )
                                            .child(div().w(px(12.0)).h(px(3.0)).rounded(px(2.0)).bg(accent.alpha(0.75)))
                                            .child(div().w(px(10.0)).h(px(2.5)).rounded(px(2.0)).bg(Hsla::from(rgb(0x9CA3AF)).alpha(0.45))),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .h_full()
                                            .p(px(4.5))
                                            .gap(px(3.5))
                                            .child(div().w(px(34.0)).h(px(9.0)).rounded(px(3.0)).bg(Hsla::from(rgb(0xF5B73B))))
                                            .child(div().w(px(26.0)).h(px(8.0)).rounded(px(3.0)).bg(Hsla::from(rgb(0x10B981))))
                                            .child(div().w(px(30.0)).h(px(7.0)).rounded(px(3.0)).bg(Hsla::from(rgb(0x818CF8)))),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_medium()
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn ob_card_style_tile(
        &self,
        id: &'static str,
        style: CardStyle,
        selected: bool,
        label: &'static str,
        accent: Hsla,
        tile_surface: Hsla,
        dark: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c1 = pal.card_styled(CalendarColor::Amber, dark, style);
        let c2 = pal.card_styled(CalendarColor::Mint, dark, style);
        let solid = style == CardStyle::Solid;

        v_flex()
            .id(id)
            .flex_1()
            .items_center()
            .gap(px(5.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_card_style(style, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(64.0))
                    .p(px(2.5))
                    .rounded(px(13.0))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(9.5))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(7.0))
                            .justify_center()
                            .gap(px(5.0))
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(20.0))
                                    .rounded(px(5.0))
                                    .bg(c1.bg)
                                    .px(px(4.5))
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(!solid, |r| {
                                        r.child(
                                            div()
                                                .w(px(2.5))
                                                .h(px(12.0))
                                                .rounded(px(99.0))
                                                .bg(c1.bar),
                                        )
                                    })
                                    .when(solid, |r| {
                                        r.child(
                                            Icon::new(IconName::Briefcase)
                                                .size(px(9.5))
                                                .text_color(c1.title),
                                        )
                                    })
                                    .child(
                                        div()
                                            .w(px(42.0))
                                            .h(px(4.5))
                                            .rounded(px(99.0))
                                            .bg(c1.title.alpha(0.82)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w(px(82.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .bg(c2.bg)
                                    .px(px(4.5))
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(!solid, |r| {
                                        r.child(
                                            div()
                                                .w(px(2.5))
                                                .h(px(11.0))
                                                .rounded(px(99.0))
                                                .bg(c2.bar),
                                        )
                                    })
                                    .when(solid, |r| {
                                        r.child(
                                            Icon::new(IconName::Footprints)
                                                .size(px(9.5))
                                                .text_color(c2.title),
                                        )
                                    })
                                    .child(
                                        div()
                                            .w(px(34.0))
                                            .h(px(4.0))
                                            .rounded(px(99.0))
                                            .bg(c2.title.alpha(0.82)),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_medium()
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn ob_days_tile(
        &self,
        days: usize,
        selected: bool,
        label: String,
        accent: Hsla,
        tile_surface: Hsla,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id(("ob-days", days))
            .flex_1()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.prefs.view_mode = ViewMode::Grid;
                this.set_days_count(days, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(44.0))
                    .p(px(2.0))
                    .rounded(px(11.0))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .child(
                        h_flex()
                            .size_full()
                            .rounded(px(7.5))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(5.0))
                            .gap(px(2.5))
                            .children((0..days.min(5)).map(|i| {
                                div()
                                    .flex_1()
                                    .h_full()
                                    .rounded(px(2.5))
                                    .bg(if i == 0 {
                                        accent.alpha(if selected { 0.32 } else { 0.18 })
                                    } else {
                                        pal.grid_line
                                    })
                            })),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .font_medium()
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn ob_agenda_tile(
        &self,
        selected: bool,
        label: &'static str,
        accent: Hsla,
        tile_surface: Hsla,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id("ob-view-agenda")
            .flex_1()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.prefs.view_mode = ViewMode::Agenda;
                this.store.save_prefs(&this.prefs);
                cx.notify();
            }))
            .child(
                div()
                    .w_full()
                    .h(px(44.0))
                    .p(px(2.0))
                    .rounded(px(11.0))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(7.5))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(6.0))
                            .justify_center()
                            .gap(px(3.5))
                            .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(accent.alpha(0.5)))
                            .child(div().w(px(52.0)).h(px(3.5)).rounded(px(2.0)).bg(pal.grid_line))
                            .child(div().w(px(40.0)).h(px(3.5)).rounded(px(2.0)).bg(pal.grid_line)),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .font_medium()
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    })
                    .child(label),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_onboarding_gestures(
        &self,
        elapsed: Option<f32>,
        reduce: bool,
        dark: bool,
        accent: Hsla,
        card_surface: Hsla,
        tile_surface: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.035, 10.0, reduce);
        let (g_y, g_o) = cascade_in(elapsed, 1, 0.045, 12.0, reduce);
        let (f_y, f_o) = cascade_in(elapsed, 2, 0.045, 8.0, reduce);

        let amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Solid);
        let emerald = pal.card_styled(CalendarColor::Mint, dark, CardStyle::Solid);
        let indigo = pal.card_styled(CalendarColor::Lavender, dark, CardStyle::Solid);

        let feature_card = |title: &'static str, key_badge: &'static str, visual: AnyElement| {
            v_flex()
                .flex_1()
                .p_3p5()
                .rounded(px(15.0))
                .bg(card_surface)
                .border_1()
                .border_color(pal.border.alpha(0.75))
                .gap_3()
                .child(
                    div()
                        .w_full()
                        .h(px(64.0))
                        .rounded(px(10.0))
                        .bg(tile_surface)
                        .border_1()
                        .border_color(pal.grid_line)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(visual),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(pal.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(tile_surface)
                                .border_1()
                                .border_color(pal.border.alpha(0.7))
                                .text_size(px(10.5))
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .child(key_badge),
                        ),
                )
        };

        // 4 个手势微缩图（让 UI 自己说话，遵循 macOS HIG 零冗长解释文案）
        let vis_drag = h_flex()
            .items_end()
            .gap(px(6.0))
            .child(
                div()
                    .px(px(7.0))
                    .h(px(18.0))
                    .rounded(px(999.0))
                    .bg(amber.bg)
                    .flex()
                    .items_center()
                    .text_size(px(10.0))
                    .font_bold()
                    .text_color(amber.title)
                    .child("6:15"),
            )
            .child(
                v_flex()
                    .w(px(106.0))
                    .h(px(40.0))
                    .rounded(px(7.0))
                    .bg(amber.bg)
                    .p(px(6.0))
                    .justify_between()
                    .child(
                        div()
                            .w(px(52.0))
                            .h(px(5.0))
                            .rounded(px(99.0))
                            .bg(amber.title.alpha(0.75)),
                    )
                    .child(
                        h_flex().justify_end().child(
                            div()
                                .px(px(5.0))
                                .h(px(13.0))
                                .rounded(px(999.0))
                                .bg(amber.title.alpha(0.16))
                                .flex()
                                .items_center()
                                .text_size(px(9.0))
                                .font_semibold()
                                .text_color(amber.title)
                                .child("2h"),
                        ),
                    ),
            )
            .into_any_element();

        let vis_nl = h_flex()
            .px_2p5()
            .h(px(30.0))
            .rounded(px(999.0))
            .bg(pal.bg_pill)
            .border_1()
            .border_color(accent.alpha(0.45))
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded(px(999.0))
                    .bg(accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Sparkles)
                            .size(px(10.0))
                            .text_color(gpui::white()),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(txt.ob_feat_nl_sample),
            )
            .into_any_element();

        let vis_resize = v_flex()
            .w(px(124.0))
            .h(px(42.0))
            .rounded(px(7.0))
            .bg(emerald.bg)
            .px(px(7.0))
            .py(px(5.0))
            .justify_between()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Icon::new(IconName::Dumbbell)
                            .size(px(10.5))
                            .text_color(emerald.title),
                    )
                    .child(
                        div()
                            .w(px(56.0))
                            .h(px(5.0))
                            .rounded(px(99.0))
                            .bg(emerald.title.alpha(0.75)),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_center()
                    .child(
                        div()
                            .w(px(24.0))
                            .h(px(3.0))
                            .rounded(px(999.0))
                            .bg(emerald.title.alpha(0.42)),
                    ),
            )
            .into_any_element();

        let vis_focus = h_flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(30.0))
                    .h(px(30.0))
                    .rounded(px(9.0))
                    .bg(pal.bg_pill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Eye)
                            .size(px(14.0))
                            .text_color(pal.text_primary),
                    ),
            )
            .child(
                h_flex()
                    .h(px(30.0))
                    .px_2p5()
                    .rounded(px(9.0))
                    .bg(indigo.bg)
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        Icon::new(IconName::ListTodo)
                            .size(px(13.0))
                            .text_color(indigo.title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_bold()
                            .text_color(indigo.title)
                            .child("3"),
                    ),
            )
            .into_any_element();

        v_flex()
            .items_center()
            .gap_4()
            .child(
                v_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .w(px(40.0))
                            .h(px(40.0))
                            .rounded(px(10.0))
                            .shadow_md()
                            .child(img(APP_ICON_ASSET).w(px(40.0)).h(px(40.0))),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_bold()
                            .text_color(pal.text_primary)
                            .child(txt.ob_gestures_title),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .top(px(g_y))
                    .opacity(g_o)
                    .w(px(556.0))
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(feature_card(txt.ob_feat_drag, txt.ob_feat_drag_key, vis_drag))
                            .child(feature_card(txt.ob_feat_nl, "Ctrl+K", vis_nl)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(feature_card(
                                txt.ob_feat_resize,
                                txt.ob_feat_resize_key,
                                vis_resize,
                            ))
                            .child(feature_card(
                                txt.ob_feat_focus,
                                txt.ob_feat_focus_key,
                                vis_focus,
                            )),
                    ),
            )
            .child(self.render_onboarding_nav(
                2,
                f_y,
                f_o,
                accent,
                card_surface,
                txt.ob_start,
                pal,
                cx,
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_onboarding_nav(
        &self,
        step: u8,
        dy: f32,
        op: f32,
        accent: Hsla,
        card_surface: Hsla,
        cta_label: &'static str,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .relative()
            .top(px(dy))
            .opacity(op)
            .mt_1()
            .items_center()
            .gap_2p5()
            .child(
                div()
                    .id(("ob-back", step as usize))
                    .w(px(34.0))
                    .h(px(34.0))
                    .rounded(px(999.0))
                    .bg(card_surface)
                    .border_1()
                    .border_color(pal.border.alpha(0.75))
                    .hover(|s| s.bg(pal.bg_hover))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_onboarding_step(step.saturating_sub(1), cx);
                    }))
                    .child(
                        Icon::new(IconName::ArrowLeft)
                            .size(px(14.0))
                            .text_color(pal.text_secondary),
                    ),
            )
            .child(
                h_flex()
                    .id(("ob-primary", step as usize))
                    .h(px(34.0))
                    .px_5()
                    .rounded(px(999.0))
                    .bg(accent)
                    .hover(|s| s.bg(accent.alpha(0.90)))
                    .shadow_md()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .text_xs()
                    .font_semibold()
                    .text_color(gpui::white())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if step < 2 {
                            this.set_onboarding_step(step + 1, cx);
                        } else {
                            this.finish_onboarding(cx);
                        }
                    }))
                    .child(cta_label)
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .size(px(13.5))
                            .text_color(gpui::white()),
                    ),
            )
            .into_any_element()
    }
}

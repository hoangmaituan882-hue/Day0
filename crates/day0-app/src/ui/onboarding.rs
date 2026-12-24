use std::f32::consts::PI;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, Pixels, StatefulInteractiveElement, Styled, Window, canvas, div,
    img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, rgb,
};
use crate::kit::{Icon, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{AppLang, AppPrefs, CalendarColor, CardStyle, ColorScheme, UiTheme, ViewMode};

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::i18n::UiText;
use crate::ui::motion::{cascade_in, smoothstep};

pub const ONBOARDING_STEP_COUNT: u8 = 4;

const INTRO_HOLD_END: f32 = 0.58;
const INTRO_PORTAL_DUR: f32 = 0.76;
const CLOSE_ANIM_SECS: f32 = 0.28;

/// 斜视 3D 实时预览背景 + 交互剧场的连续插值动画状态。
/// 引导打开且未开启减弱动效时丝滑播放；关闭引导后 0 RAF、0% CPU。
#[derive(Clone, Debug)]
pub struct OnboardingPreviewAnim {
    pub dark_t: f32,
    pub solid_t: f32,
    pub mixed_t: f32,
    pub glass_t: f32,
    pub agenda_t: f32,
    pub month_t: f32,
    pub col_w_t: f32,
    pub zoom_t: f32,
    pub backdrop_vis: f32,
    pub backdrop_phase: f32,
    pub last_tick: Option<Instant>,
    pub ripple_at: Option<Instant>,
    pub ripple_color: Hsla,
    /// Step 2 / Step 3 共 8 张微动画剧场卡片各自的点击重播相位偏移
    pub card_phase_origin: [f32; 8],
}

impl OnboardingPreviewAnim {
    pub fn from_prefs(prefs: &AppPrefs) -> Self {
        Self {
            dark_t: if prefs.dark_mode { 1.0 } else { 0.0 },
            solid_t: if prefs.card_style == CardStyle::Solid {
                1.0
            } else {
                0.0
            },
            mixed_t: if prefs.card_style == CardStyle::Mixed {
                1.0
            } else {
                0.0
            },
            glass_t: if prefs.ui_theme == UiTheme::Glass {
                1.0
            } else {
                0.0
            },
            agenda_t: if prefs.view_mode == ViewMode::Agenda {
                1.0
            } else {
                0.0
            },
            month_t: if matches!(prefs.view_mode, ViewMode::Month | ViewMode::Year) {
                1.0
            } else {
                0.0
            },
            col_w_t: target_col_width_for_days(prefs.days_count),
            zoom_t: target_zoom_for_view(prefs.view_mode, prefs.days_count),
            backdrop_vis: 0.42,
            backdrop_phase: 0.0,
            last_tick: None,
            ripple_at: None,
            ripple_color: Hsla::from(rgb(0xF97316)),
            card_phase_origin: [0.0; 8],
        }
    }

    pub fn trigger_ripple(&mut self, color: Hsla) {
        self.ripple_at = Some(Instant::now());
        self.ripple_color = color;
    }

    pub fn replay_card(&mut self, idx: usize, color: Hsla) {
        if idx < self.card_phase_origin.len() {
            self.card_phase_origin[idx] = self.backdrop_phase;
        }
        self.trigger_ripple(color);
    }

    pub fn sync_from_prefs(&mut self, prefs: &AppPrefs, step: u8, reduce: bool) -> f32 {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.035))
            .unwrap_or(1.0 / 60.0);

        let target_dark = if prefs.dark_mode { 1.0_f32 } else { 0.0_f32 };
        let target_solid = if prefs.card_style == CardStyle::Solid {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_mixed = if prefs.card_style == CardStyle::Mixed {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_glass = if prefs.ui_theme == UiTheme::Glass {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_agenda = if prefs.view_mode == ViewMode::Agenda {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_month = if matches!(prefs.view_mode, ViewMode::Month | ViewMode::Year) {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_col_w = target_col_width_for_days(prefs.days_count);
        let target_zoom = target_zoom_for_view(prefs.view_mode, prefs.days_count);
        let target_vis = match step {
            0 => 0.44_f32,
            1 => 1.00_f32,
            2 => 0.56_f32,
            _ => 0.52_f32,
        };

        if reduce {
            self.dark_t = target_dark;
            self.solid_t = target_solid;
            self.mixed_t = target_mixed;
            self.glass_t = target_glass;
            self.agenda_t = target_agenda;
            self.month_t = target_month;
            self.col_w_t = target_col_w;
            self.zoom_t = target_zoom;
            self.backdrop_vis = target_vis;
            self.last_tick = None;
            return 0.0;
        }

        let k_fast = 1.0 - (-9.5 * dt).exp();
        let k_med = 1.0 - (-7.2 * dt).exp();
        self.dark_t += (target_dark - self.dark_t) * k_fast;
        self.solid_t += (target_solid - self.solid_t) * k_fast;
        self.mixed_t += (target_mixed - self.mixed_t) * k_fast;
        self.glass_t += (target_glass - self.glass_t) * k_fast;
        self.agenda_t += (target_agenda - self.agenda_t) * k_med;
        self.month_t += (target_month - self.month_t) * k_med;
        self.col_w_t += (target_col_w - self.col_w_t) * k_med;
        self.zoom_t += (target_zoom - self.zoom_t) * k_med;
        self.backdrop_vis += (target_vis - self.backdrop_vis) * k_med;

        for (val, tgt, eps) in [
            (&mut self.dark_t, target_dark, 0.002),
            (&mut self.solid_t, target_solid, 0.002),
            (&mut self.mixed_t, target_mixed, 0.002),
            (&mut self.glass_t, target_glass, 0.002),
            (&mut self.agenda_t, target_agenda, 0.002),
            (&mut self.month_t, target_month, 0.002),
            (&mut self.col_w_t, target_col_w, 0.08),
            (&mut self.zoom_t, target_zoom, 0.001),
            (&mut self.backdrop_vis, target_vis, 0.002),
        ] {
            if (*val - tgt).abs() < eps {
                *val = tgt;
            }
        }

        self.backdrop_phase += dt;
        self.last_tick = Some(now);
        dt
    }
}

#[inline]
fn target_col_width_for_days(days: usize) -> f32 {
    match days {
        0..=1 => 244.0,
        2..=3 => 182.0,
        4..=5 => 146.0,
        _ => 118.0,
    }
}

#[inline]
fn target_zoom_for_view(view: ViewMode, days: usize) -> f32 {
    if matches!(view, ViewMode::Agenda | ViewMode::Month | ViewMode::Year) {
        return 1.0;
    }
    match days {
        0..=1 => 1.07,
        2..=3 => 1.02,
        4..=5 => 0.98,
        _ => 0.94,
    }
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    1.0 - (1.0 - u).powi(3)
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) * 0.5
    }
}

/// 在线性 RGBA 空间平滑混合两种 `Hsla` 颜色（避免色相环绕出现彩虹杂色）。
#[inline]
fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ra: gpui::Rgba = a.into();
    let rb: gpui::Rgba = b.into();
    gpui::Rgba {
        r: ra.r + (rb.r - ra.r) * t,
        g: ra.g + (rb.g - ra.g) * t,
        b: ra.b + (rb.b - ra.b) * t,
        a: ra.a + (rb.a - ra.a) * t,
    }
    .into()
}

/// 2.5D 斜视透视相机（约 -11° 倾斜 + 20° 景深仰角 + 微呼吸浮动）。
#[derive(Clone, Copy)]
struct ObliqueCam {
    cx: f32,
    cy: f32,
    sr: f32,
    cr: f32,
    sp: f32,
    cp: f32,
    focal: f32,
    zoom: f32,
}

impl ObliqueCam {
    fn new(cx: f32, cy: f32, time_s: f32, zoom: f32, reduce: bool) -> Self {
        let breath_roll = if reduce {
            0.0
        } else {
            (time_s * 0.24).sin() * 0.55
        };
        let breath_pitch = if reduce {
            0.0
        } else {
            (time_s * 0.19).cos() * 0.75
        };
        let roll = (-11.0 + breath_roll).to_radians();
        let pitch = (20.4 + breath_pitch).to_radians();
        let (sr, cr) = roll.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        Self {
            cx,
            cy,
            sr,
            cr,
            sp,
            cp,
            focal: 1520.0,
            zoom,
        }
    }

    #[inline]
    fn project(&self, u: f32, v: f32) -> (f32, f32, f32) {
        let rx = u * self.cr - v * self.sr;
        let ry = u * self.sr + v * self.cr;
        let y3 = ry * self.cp;
        let z3 = ry * self.sp;
        let persp = self.focal / (self.focal - z3).max(520.0);
        (
            self.cx + rx * persp * self.zoom,
            self.cy + y3 * persp * self.zoom,
            persp,
        )
    }
}

/// 在斜视透视平面上绘制带圆角的 3D 透视四边形。
#[allow(clippy::too_many_arguments)]
fn paint_oblique_rrect(
    window: &mut Window,
    cam: &ObliqueCam,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    color: Hsla,
) {
    if color.a <= 0.004 || u1 <= u0 + 0.5 || v1 <= v0 + 0.5 {
        return;
    }
    let rr = r.min((u1 - u0) * 0.5).min((v1 - v0) * 0.5);
    let corners = [
        (u1 - rr, v0 + rr, -PI * 0.5, 0.0),
        (u1 - rr, v1 - rr, 0.0, PI * 0.5),
        (u0 + rr, v1 - rr, PI * 0.5, PI),
        (u0 + rr, v0 + rr, PI, PI * 1.5),
    ];
    let mut b = PathBuilder::fill();
    let mut first = true;
    for (acx, acy, a0, a1) in corners {
        for s in 0..=3 {
            let a = a0 + (a1 - a0) * (s as f32 / 3.0);
            let (sx, sy, _) = cam.project(acx + a.cos() * rr, acy + a.sin() * rr);
            let pt = point(px(sx), px(sy));
            if first {
                b.move_to(pt);
                first = false;
            } else {
                b.line_to(pt);
            }
        }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 绘制普通屏幕空间圆角矩形（供 8 个交互微动画剧场使用）。
fn paint_screen_rrect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, r: f32, color: Hsla) {
    if color.a <= 0.004 || w <= 0.5 || h <= 0.5 {
        return;
    }
    let mut b = PathBuilder::fill();
    append_rrect(&mut b, x, y, w, h, r);
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// 绘制屏幕空间椭圆。
fn paint_screen_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    if color.a <= 0.004 || r <= 0.2 {
        return;
    }
    let mut b = PathBuilder::fill();
    append_ellipse(&mut b, cx, cy, r, r, 24);
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// 绘制极简风格 macOS 白色描边指针（用于拖拽/调时/点击交互剧场）。
fn paint_mini_cursor(window: &mut Window, x: f32, y: f32, alpha: f32, dark: bool) {
    if alpha <= 0.02 {
        return;
    }
    let pts = [
        (0.0_f32, 0.0_f32),
        (0.0, 12.0),
        (3.2, 9.2),
        (5.6, 13.4),
        (7.4, 12.5),
        (5.0, 8.3),
        (9.0, 8.2),
    ];
    // 柔影外衬
    let mut outer = PathBuilder::fill();
    for (i, (dx, dy)) in pts.iter().enumerate() {
        let pt = point(px(x + dx * 1.12 - 0.5), px(y + dy * 1.12 - 0.3));
        if i == 0 {
            outer.move_to(pt);
        } else {
            outer.line_to(pt);
        }
    }
    outer.close();
    if let Ok(p) = outer.build() {
        window.paint_path(
            p,
            if dark {
                gpui::black().alpha(0.65 * alpha)
            } else {
                gpui::white().alpha(0.95 * alpha)
            },
        );
    }
    // 指针本体
    let mut inner = PathBuilder::fill();
    for (i, (dx, dy)) in pts.iter().enumerate() {
        let pt = point(px(x + *dx), px(y + *dy));
        if i == 0 {
            inner.move_to(pt);
        } else {
            inner.line_to(pt);
        }
    }
    inner.close();
    if let Ok(p) = inner.build() {
        window.paint_path(
            p,
            if dark {
                gpui::white().alpha(0.96 * alpha)
            } else {
                Hsla::from(rgb(0x18181B)).alpha(0.94 * alpha)
            },
        );
    }
}

/// 在斜视透视平面上绘制柔焦移轴卡片。
#[allow(clippy::too_many_arguments)]
fn paint_soft_oblique_card(
    window: &mut Window,
    cam: &ObliqueCam,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    bg: Hsla,
    bar: Hsla,
    border: Hsla,
    title: Hsla,
    meta: Hsla,
    solid_t: f32,
    blur_factor: f32,
    alpha_mul: f32,
    has_subline: bool,
    seed: usize,
) {
    if alpha_mul <= 0.015 {
        return;
    }
    let halo_e1 = 4.2 + blur_factor * 5.2;
    let halo_e2 = 1.9 + blur_factor * 2.2;
    paint_oblique_rrect(
        window,
        cam,
        u0 - halo_e1,
        v0 - halo_e1,
        u1 + halo_e1,
        v1 + halo_e1,
        r + halo_e1 * 0.65,
        bg.alpha(bg.a * alpha_mul * (0.14 + blur_factor * 0.11)),
    );
    paint_oblique_rrect(
        window,
        cam,
        u0 - halo_e2,
        v0 - halo_e2,
        u1 + halo_e2,
        v1 + halo_e2,
        r + halo_e2 * 0.55,
        bg.alpha(bg.a * alpha_mul * (0.34 + blur_factor * 0.08)),
    );
    let rim_vis = (1.0 - solid_t) * alpha_mul * (1.0 - blur_factor * 0.65) * 0.55;
    if rim_vis > 0.02 {
        paint_oblique_rrect(
            window,
            cam,
            u0 - 0.85,
            v0 - 0.85,
            u1 + 0.85,
            v1 + 0.85,
            r + 0.7,
            border.alpha(rim_vis),
        );
    }
    let body_a = bg.a * alpha_mul * (0.94 - blur_factor * 0.22);
    paint_oblique_rrect(window, cam, u0, v0, u1, v1, r, bg.alpha(body_a));

    let bar_vis = (1.0 - solid_t) * alpha_mul * (0.96 - blur_factor * 0.26);
    if bar_vis > 0.02 && (v1 - v0) > 14.0 {
        paint_oblique_rrect(
            window,
            cam,
            u0 + 3.5,
            v0 + 4.0,
            u0 + 6.9,
            v1 - 4.0,
            1.8,
            bar.alpha(bar_vis),
        );
    }

    let card_w = u1 - u0;
    let card_h = v1 - v0;
    let content_left = u0 + lerp_f32(12.0, 9.0, solid_t);
    let icon_vis = solid_t * alpha_mul * (0.82 - blur_factor * 0.28);
    if icon_vis > 0.02 && card_w > 46.0 && card_h > 20.0 {
        paint_oblique_rrect(
            window,
            cam,
            content_left,
            v0 + 8.0,
            content_left + 8.5,
            v0 + 16.5,
            2.6,
            title.alpha(icon_vis * 0.62),
        );
    }

    let text_alpha = alpha_mul * (0.58 - blur_factor * 0.28);
    if text_alpha > 0.02 && card_w > 44.0 && card_h > 22.0 {
        let title_x0 = content_left + lerp_f32(0.0, 12.5, solid_t);
        let title_frac = 0.44 + ((seed * 37) % 30) as f32 * 0.01;
        let title_x1 = (title_x0 + (u1 - title_x0 - 10.0) * title_frac).max(title_x0 + 14.0);
        let title_y0 = v0 + lerp_f32(16.0, 9.5, solid_t);
        paint_oblique_rrect(
            window,
            cam,
            title_x0,
            title_y0,
            title_x1,
            title_y0 + 5.2,
            2.6,
            title.alpha(text_alpha * 0.80),
        );
        if (1.0 - solid_t) > 0.05 && card_h > 30.0 {
            let t_x1 = (content_left + 34.0).min(u1 - 10.0);
            paint_oblique_rrect(
                window,
                cam,
                content_left,
                v0 + 7.5,
                t_x1,
                v0 + 11.2,
                1.8,
                meta.alpha((1.0 - solid_t) * text_alpha * 0.76),
            );
        }
        if has_subline && card_h > 50.0 {
            let sub_y0 = title_y0 + 11.0;
            let sub_x1 = (title_x0 + (u1 - title_x0 - 14.0) * 0.48).max(title_x0 + 12.0);
            paint_oblique_rrect(
                window,
                cam,
                title_x0,
                sub_y0,
                sub_x1,
                sub_y0 + 3.8,
                1.9,
                title.alpha(text_alpha * 0.36),
            );
        }
    }
}

struct SampleBlock {
    col_off: i32,
    start_h: f32,
    dur_h: f32,
    sub_col: u8,
    sub_cols: u8,
    color: CalendarColor,
    breathing: bool,
}

const SAMPLE_BLOCKS: &[SampleBlock] = &[
    SampleBlock { col_off: -4, start_h: 0.4, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: -4, start_h: 2.3, dur_h: 1.2, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: -4, start_h: 4.1, dur_h: 2.0, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: -4, start_h: 6.7, dur_h: 1.4, sub_col: 0, sub_cols: 1, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: -3, start_h: 0.8, dur_h: 1.3, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: -3, start_h: 2.5, dur_h: 1.8, sub_col: 0, sub_cols: 2, color: CalendarColor::Coral, breathing: false },
    SampleBlock { col_off: -3, start_h: 2.8, dur_h: 1.3, sub_col: 1, sub_cols: 2, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: -3, start_h: 4.9, dur_h: 1.9, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: true },
    SampleBlock { col_off: -3, start_h: 7.3, dur_h: 1.2, sub_col: 0, sub_cols: 1, color: CalendarColor::Slate, breathing: false },
    SampleBlock { col_off: -2, start_h: 0.2, dur_h: 1.6, sub_col: 0, sub_cols: 1, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: -2, start_h: 2.2, dur_h: 1.1, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: -2, start_h: 3.7, dur_h: 2.1, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: -2, start_h: 6.2, dur_h: 1.7, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: -1, start_h: 1.0, dur_h: 1.4, sub_col: 0, sub_cols: 1, color: CalendarColor::Coral, breathing: false },
    SampleBlock { col_off: -1, start_h: 3.0, dur_h: 1.7, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: -1, start_h: 5.4, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: 0, start_h: 0.6, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: 0, start_h: 2.6, dur_h: 2.0, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: 0, start_h: 5.1, dur_h: 1.4, sub_col: 0, sub_cols: 1, color: CalendarColor::Coral, breathing: false },
    SampleBlock { col_off: 0, start_h: 7.0, dur_h: 1.3, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: 1, start_h: 0.3, dur_h: 1.3, sub_col: 0, sub_cols: 1, color: CalendarColor::Slate, breathing: false },
    SampleBlock { col_off: 1, start_h: 2.1, dur_h: 1.8, sub_col: 0, sub_cols: 1, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: 1, start_h: 4.4, dur_h: 1.6, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: 1, start_h: 6.4, dur_h: 1.6, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: 2, start_h: 0.9, dur_h: 1.7, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: 2, start_h: 3.1, dur_h: 1.4, sub_col: 0, sub_cols: 2, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: 2, start_h: 3.4, dur_h: 1.5, sub_col: 1, sub_cols: 2, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: 2, start_h: 5.5, dur_h: 1.9, sub_col: 0, sub_cols: 1, color: CalendarColor::Coral, breathing: true },
    SampleBlock { col_off: 3, start_h: 0.5, dur_h: 1.4, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: 3, start_h: 2.4, dur_h: 2.1, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
    SampleBlock { col_off: 3, start_h: 4.9, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Lavender, breathing: false },
    SampleBlock { col_off: 3, start_h: 6.9, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Amber, breathing: false },
    SampleBlock { col_off: 4, start_h: 1.1, dur_h: 1.6, sub_col: 0, sub_cols: 1, color: CalendarColor::Coral, breathing: false },
    SampleBlock { col_off: 4, start_h: 3.3, dur_h: 1.5, sub_col: 0, sub_cols: 1, color: CalendarColor::Sky, breathing: false },
    SampleBlock { col_off: 4, start_h: 5.4, dur_h: 2.0, sub_col: 0, sub_cols: 1, color: CalendarColor::Mint, breathing: false },
];

/// 绘制斜视 3D 实时流动预览背景：
/// 响应浅/深色、极简/液态玻璃、Day0/Apple/Microsoft 配色、柔和/色块/混合样式、天数/月视图/议程视图！
#[allow(clippy::too_many_arguments)]
fn paint_oblique_live_backdrop(
    bounds: Bounds<Pixels>,
    time_s: f32,
    scheme: ColorScheme,
    dark_t: f32,
    solid_t: f32,
    mixed_t: f32,
    glass_t: f32,
    agenda_t: f32,
    month_t: f32,
    col_w: f32,
    zoom: f32,
    vis: f32,
    reduce: bool,
    ripple: Option<(f32, Hsla)>,
    window: &mut Window,
) {
    if vis <= 0.01 {
        return;
    }

    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width).max(400.0);
    let h = f32::from(bounds.size.height).max(320.0);
    let cx = ox + w * 0.5;
    let cy = oy + h * 0.5;

    let pal_light = Day0Palette::for_theme(false, scheme);
    let pal_dark = Day0Palette::for_theme(true, scheme);
    let bg_base = lerp_hsla(pal_light.bg_window, pal_dark.bg_window, dark_t);
    let grid_line = lerp_hsla(pal_light.grid_line, pal_dark.grid_line, dark_t);
    let now_red = lerp_hsla(pal_light.now_red, pal_dark.now_red, dark_t);
    let today_orange = lerp_hsla(pal_light.today_badge_bg, pal_dark.today_badge_bg, dark_t);
    let pill_muted = lerp_hsla(pal_light.bg_pill, pal_dark.bg_pill, dark_t);

    // 1. 柔和空气底光（切换液态玻璃时增加清透冷暖光晕层次）
    let ambient_a = (lerp_f32(0.06, 0.11, dark_t) + glass_t * 0.05) * vis;
    let ambient_grad = linear_gradient(
        125.0 + glass_t * 18.0,
        linear_color_stop(Hsla::from(rgb(0x60A5FA)).alpha(ambient_a), 0.0),
        linear_color_stop(Hsla::from(rgb(0xFB923C)).alpha(ambient_a * 1.15), 1.0),
    );
    let mut full = PathBuilder::fill();
    full.move_to(point(px(ox), px(oy)));
    full.line_to(point(px(ox + w), px(oy)));
    full.line_to(point(px(ox + w), px(oy + h)));
    full.line_to(point(px(ox), px(oy + h)));
    full.close();
    if let Ok(p) = full.build() {
        window.paint_path(p, ambient_grad);
    }

    let cam = ObliqueCam::new(cx, cy + 12.0, time_s, zoom, reduce);
    let hour_h = 74.0_f32;
    let cycle_h = 9.0 * hour_h;
    let scroll_v = (time_s * 13.5) % cycle_h;
    let drift_u = (time_s * 0.28).sin() * 18.0;
    let morph_wave_diag = ripple.map(|(rt, _)| -560.0 + rt * 1160.0);

    // 2. 网格模式层（日/多日视图）
    let grid_vis = ((1.0 - agenda_t) * (1.0 - month_t)).clamp(0.0, 1.0) * vis;
    if grid_vis > 0.01 {
        let half_cols = 5i32;
        let span_u = (half_cols as f32 + 0.5) * col_w;
        let span_v = 700.0_f32;

        let line_col = grid_line.alpha(lerp_f32(0.85, 0.65, dark_t) * grid_vis);
        for c in -half_cols..=half_cols {
            let u = c as f32 * col_w - col_w * 0.5 + drift_u;
            paint_oblique_rrect(window, &cam, u - 0.6, -span_v, u + 0.6, span_v, 0.0, line_col);
        }

        let first_h_line = -span_v - (scroll_v % hour_h);
        let mut hv = first_h_line;
        while hv < span_v {
            paint_oblique_rrect(
                window,
                &cam,
                -span_u + drift_u,
                hv - 0.55,
                span_u + drift_u,
                hv + 0.55,
                0.0,
                line_col.alpha(line_col.a * 0.78),
            );
            hv += hour_h;
        }

        let shimmer_wave = ((time_s * 0.52).sin() * 0.5 + 0.5) * 1040.0 - 520.0;
        for rep in -1..=1i32 {
            let rep_off = rep as f32 * cycle_h - scroll_v - cycle_h * 0.5;
            for (idx, sb) in SAMPLE_BLOCKS.iter().enumerate() {
                let mut v0 = sb.start_h * hour_h + rep_off + 2.0;
                let mut dur_px = sb.dur_h * hour_h - 4.5;
                let breath_phase = if sb.breathing {
                    ((time_s * 1.05 + idx as f32).sin() * 0.5 + 0.5).powf(1.35)
                } else {
                    0.0
                };
                if sb.breathing {
                    dur_px += breath_phase * 28.0;
                }
                let v1 = v0 + dur_px;
                if v1 < -span_v - 40.0 || v0 > span_v + 40.0 {
                    continue;
                }

                let col_u0 = sb.col_off as f32 * col_w - col_w * 0.5 + drift_u;
                let sub_w = col_w / sb.sub_cols as f32;
                let u0 = col_u0 + sb.sub_col as f32 * sub_w + 3.5;
                let u1 = col_u0 + (sb.sub_col as f32 + 1.0) * sub_w - 3.5;

                let (psx, psy, persp) = cam.project((u0 + u1) * 0.5, (v0 + v1) * 0.5);
                if psx < ox - 180.0
                    || psx > ox + w + 180.0
                    || psy < oy - 160.0
                    || psy > oy + h + 160.0
                {
                    continue;
                }
                let edge_dist =
                    (((psx - cx) / (w * 0.52)).hypot((psy - cy) / (h * 0.55))).clamp(0.0, 1.4);
                let blur_factor = ((persp - 1.0).abs() * 3.1
                    + (edge_dist - 0.56).max(0.0) * 0.48)
                    .clamp(0.08, 1.0);

                let diag_pos = (u0 + v0) * 0.65;
                let wave_boost =
                    (1.0 - ((diag_pos - shimmer_wave).abs() / 220.0).clamp(0.0, 1.0)) * 0.10;
                let morph_lift = morph_wave_diag
                    .map(|mw| {
                        let d = ((diag_pos - mw).abs() / 170.0).clamp(0.0, 1.0);
                        (1.0 - d) * (1.0 - d)
                    })
                    .unwrap_or(0.0);
                let alpha_mul = ((0.86 - blur_factor * 0.24) + wave_boost + morph_lift * 0.10)
                    .clamp(0.22, 0.96)
                    * grid_vis;

                // 混合样式：重点卡片呈现色块、普通卡片保持柔和
                let per_card_solid = (solid_t
                    + if sb.breathing || idx % 3 == 0 {
                        mixed_t
                    } else {
                        0.0
                    })
                .clamp(0.0, 1.0);

                let lc = pal_light.card_styled(sb.color, false, CardStyle::Classic);
                let ls = pal_light.card_styled(sb.color, false, CardStyle::Solid);
                let dc = pal_dark.card_styled(sb.color, true, CardStyle::Classic);
                let ds = pal_dark.card_styled(sb.color, true, CardStyle::Solid);
                let bg_c = lerp_hsla(
                    lerp_hsla(lc.bg, ls.bg, per_card_solid),
                    lerp_hsla(dc.bg, ds.bg, per_card_solid),
                    dark_t,
                );
                let bar_c = lerp_hsla(
                    lerp_hsla(lc.bar, ls.bar, per_card_solid),
                    lerp_hsla(dc.bar, ds.bar, per_card_solid),
                    dark_t,
                );
                let border_c = lerp_hsla(
                    lerp_hsla(lc.border, ls.border, per_card_solid),
                    lerp_hsla(dc.border, ds.border, per_card_solid),
                    dark_t,
                );
                let title_c = lerp_hsla(
                    lerp_hsla(lc.title, ls.title, per_card_solid),
                    lerp_hsla(dc.title, ds.title, per_card_solid),
                    dark_t,
                );
                let meta_c = lerp_hsla(
                    lerp_hsla(lc.meta, ls.meta, per_card_solid),
                    lerp_hsla(dc.meta, ds.meta, per_card_solid),
                    dark_t,
                );

                let micro_float =
                    (time_s * 0.65 + sb.col_off as f32 * 0.9 + idx as f32 * 0.4).sin() * 2.4
                        - morph_lift * 6.5;
                v0 += micro_float;
                paint_soft_oblique_card(
                    window,
                    &cam,
                    u0,
                    v0,
                    u1,
                    v1 + micro_float,
                    8.5,
                    bg_c,
                    bar_c,
                    border_c,
                    title_c,
                    meta_c,
                    per_card_solid,
                    blur_factor,
                    alpha_mul,
                    sb.dur_h >= 1.5,
                    idx,
                );

                if sb.breathing && (u1 - u0) > 64.0 {
                    let pill_v = v1 + micro_float - 10.0;
                    let pill_col = lerp_hsla(bar_c, bg_c, per_card_solid);
                    paint_oblique_rrect(
                        window,
                        &cam,
                        u0 - 44.0,
                        pill_v - 8.5,
                        u0 - 6.0,
                        pill_v + 8.5,
                        8.5,
                        pill_col.alpha(alpha_mul * 0.90),
                    );
                    let dur_w = 24.0 + breath_phase * 10.0;
                    paint_oblique_rrect(
                        window,
                        &cam,
                        u1 - dur_w - 7.0,
                        v1 + micro_float - 18.0,
                        u1 - 7.0,
                        v1 + micro_float - 6.0,
                        6.0,
                        title_c.alpha(alpha_mul * 0.22),
                    );
                }
            }
        }

        // 流动鲜红当前时刻线与胶囊
        let now_v = (time_s * 0.35).sin() * 92.0 - 24.0;
        paint_oblique_rrect(
            window,
            &cam,
            -span_u + drift_u,
            now_v - 1.15,
            span_u + drift_u,
            now_v + 1.15,
            0.0,
            now_red.alpha(0.62 * grid_vis),
        );
        let red_pill_u = -2.5 * col_w + drift_u;
        paint_oblique_rrect(
            window,
            &cam,
            red_pill_u - 44.0,
            now_v - 9.5,
            red_pill_u - 4.0,
            now_v + 9.5,
            9.5,
            now_red.alpha(0.84 * grid_vis),
        );
        let (dot_sx, dot_sy, dot_p) = cam.project(red_pill_u + 1.0, now_v);
        paint_screen_circle(window, dot_sx, dot_sy, 4.2 * dot_p, now_red.alpha(0.88 * grid_vis));

        // 顶部列头日期胶囊带
        let hdr_v = -298.0_f32;
        for c in -half_cols..=half_cols {
            let cu = c as f32 * col_w + drift_u;
            let pill_hw = (col_w * 0.28).clamp(24.0, 44.0);
            let is_today = c == -2 || c == 2;
            let hdr_col = if is_today {
                today_orange.alpha(0.74 * grid_vis)
            } else {
                pill_muted.alpha(lerp_f32(0.85, 0.70, dark_t) * grid_vis)
            };
            paint_oblique_rrect(
                window,
                &cam,
                cu - pill_hw,
                hdr_v - 9.0,
                cu + pill_hw,
                hdr_v + 9.0,
                9.0,
                hdr_col,
            );
        }
    }

    // 2.5. 月视图斜视网格层（选择「月」时，背景丝滑变形为 7×5 立体月历网格与跨日色带！）
    let month_vis = month_t * vis;
    if month_vis > 0.01 {
        let cell_w = 148.0_f32;
        let cell_h = 114.0_f32;
        let cols = 7i32;
        let rows = 5i32;
        let total_w = cols as f32 * cell_w;
        let total_h = rows as f32 * cell_h;
        let u_start = -total_w * 0.5 + drift_u * 0.7;
        let v_start = -total_h * 0.5 - ((time_s * 10.0) % cell_h) + cell_h * 0.5;
        let line_col = grid_line.alpha(lerp_f32(0.85, 0.65, dark_t) * month_vis);

        for c in 0..=cols {
            let u = u_start + c as f32 * cell_w;
            paint_oblique_rrect(
                window,
                &cam,
                u - 0.6,
                v_start - cell_h,
                u + 0.6,
                v_start + total_h + cell_h,
                0.0,
                line_col,
            );
        }
        for r in -1..=(rows + 1) {
            let v = v_start + r as f32 * cell_h;
            paint_oblique_rrect(
                window,
                &cam,
                u_start,
                v - 0.6,
                u_start + total_w,
                v + 0.6,
                0.0,
                line_col,
            );
        }

        for r in -1..=rows {
            for c in 0..cols {
                let u0 = u_start + c as f32 * cell_w + 5.0;
                let v0 = v_start + r as f32 * cell_h + 5.0;
                let cell_idx = ((r + 2) * 7 + c) as usize;
                let is_today = r == 1 && (c == 1 || c == 5);
                // 日期圆点
                paint_oblique_rrect(
                    window,
                    &cam,
                    u0 + cell_w - 30.0,
                    v0 + 2.0,
                    u0 + cell_w - 14.0,
                    v0 + 18.0,
                    8.0,
                    if is_today {
                        today_orange.alpha(0.88 * month_vis)
                    } else {
                        pill_muted.alpha(0.75 * month_vis)
                    },
                );
                // 2 条事件迷你胶囊
                for k in 0..2usize {
                    if (cell_idx + k * 3) % 4 == 0 {
                        continue;
                    }
                    let color = CalendarColor::ALL[(cell_idx + k * 2) % CalendarColor::ALL.len()];
                    let per_solid = (solid_t + if k == 0 { mixed_t } else { 0.0 }).clamp(0.0, 1.0);
                    let lc = pal_light.card_styled(color, false, CardStyle::Classic);
                    let ls = pal_light.card_styled(color, false, CardStyle::Solid);
                    let dc = pal_dark.card_styled(color, true, CardStyle::Classic);
                    let ds = pal_dark.card_styled(color, true, CardStyle::Solid);
                    let bg_c = lerp_hsla(
                        lerp_hsla(lc.bg, ls.bg, per_solid),
                        lerp_hsla(dc.bg, ds.bg, per_solid),
                        dark_t,
                    );
                    let bar_c = lerp_hsla(
                        lerp_hsla(lc.bar, ls.bar, per_solid),
                        lerp_hsla(dc.bar, ds.bar, per_solid),
                        dark_t,
                    );
                    let pv0 = v0 + 24.0 + k as f32 * 24.0;
                    paint_oblique_rrect(
                        window,
                        &cam,
                        u0,
                        pv0,
                        u0 + cell_w - 14.0,
                        pv0 + 18.0,
                        5.0,
                        bg_c.alpha(0.82 * month_vis),
                    );
                    if per_solid < 0.7 {
                        paint_oblique_rrect(
                            window,
                            &cam,
                            u0 + 2.5,
                            pv0 + 3.0,
                            u0 + 5.0,
                            pv0 + 15.0,
                            1.5,
                            bar_c.alpha((1.0 - per_solid) * 0.9 * month_vis),
                        );
                    }
                }
            }
        }
    }

    // 3. 议程流模式层
    let agenda_vis = agenda_t * vis;
    if agenda_vis > 0.01 {
        let row_h = 54.0_f32;
        let row_gap = 12.0_f32;
        let step_v = row_h + row_gap;
        let agenda_cycle = 10.0 * step_v;
        let ag_scroll = (time_s * 16.0) % agenda_cycle;

        for lane in [-1i32, 0, 1] {
            let lane_cx = lane as f32 * 365.0 + drift_u * 0.8;
            for rep in -1..=1i32 {
                for idx in 0..10usize {
                    let v0 = idx as f32 * step_v + rep as f32 * agenda_cycle
                        - ag_scroll
                        - agenda_cycle * 0.5;
                    let v1 = v0 + row_h;
                    if v1 < -620.0 || v0 > 620.0 {
                        continue;
                    }
                    let u0 = lane_cx - 165.0;
                    let u1 = lane_cx + 165.0;
                    let color =
                        CalendarColor::ALL[(idx + (lane + 2) as usize) % CalendarColor::ALL.len()];
                    let per_solid =
                        (solid_t + if idx % 3 == 0 { mixed_t } else { 0.0 }).clamp(0.0, 1.0);
                    let lc = pal_light.card_styled(color, false, CardStyle::Classic);
                    let ls = pal_light.card_styled(color, false, CardStyle::Solid);
                    let dc = pal_dark.card_styled(color, true, CardStyle::Classic);
                    let ds = pal_dark.card_styled(color, true, CardStyle::Solid);
                    let bg_c = lerp_hsla(
                        lerp_hsla(lc.bg, ls.bg, per_solid),
                        lerp_hsla(dc.bg, ds.bg, per_solid),
                        dark_t,
                    );
                    let bar_c = lerp_hsla(
                        lerp_hsla(lc.bar, ls.bar, per_solid),
                        lerp_hsla(dc.bar, ds.bar, per_solid),
                        dark_t,
                    );
                    let border_c = lerp_hsla(
                        lerp_hsla(lc.border, ls.border, per_solid),
                        lerp_hsla(dc.border, ds.border, per_solid),
                        dark_t,
                    );
                    let title_c = lerp_hsla(
                        lerp_hsla(lc.title, ls.title, per_solid),
                        lerp_hsla(dc.title, ds.title, per_solid),
                        dark_t,
                    );
                    let meta_c = lerp_hsla(
                        lerp_hsla(lc.meta, ls.meta, per_solid),
                        lerp_hsla(dc.meta, ds.meta, per_solid),
                        dark_t,
                    );

                    let (psx, psy, persp) = cam.project(lane_cx, (v0 + v1) * 0.5);
                    if psx < ox - 200.0
                        || psx > ox + w + 200.0
                        || psy < oy - 160.0
                        || psy > oy + h + 160.0
                    {
                        continue;
                    }
                    let edge_dist =
                        (((psx - cx) / (w * 0.52)).hypot((psy - cy) / (h * 0.55))).clamp(0.0, 1.4);
                    let blur_factor = ((persp - 1.0).abs() * 3.1
                        + (edge_dist - 0.56).max(0.0) * 0.48)
                        .clamp(0.08, 1.0);
                    let diag_pos = (u0 + v0) * 0.65;
                    let morph_lift = morph_wave_diag
                        .map(|mw| {
                            let d = ((diag_pos - mw).abs() / 170.0).clamp(0.0, 1.0);
                            (1.0 - d) * (1.0 - d)
                        })
                        .unwrap_or(0.0);
                    let lift_y = -morph_lift * 6.5;
                    let alpha_mul =
                        (0.84 - blur_factor * 0.22 + morph_lift * 0.10).clamp(0.24, 0.96)
                            * agenda_vis;

                    paint_soft_oblique_card(
                        window,
                        &cam,
                        u0,
                        v0 + lift_y,
                        u1,
                        v1 + lift_y,
                        11.0,
                        bg_c,
                        bar_c,
                        border_c,
                        title_c,
                        meta_c,
                        per_solid,
                        blur_factor,
                        alpha_mul,
                        false,
                        idx + 7,
                    );
                    paint_oblique_rrect(
                        window,
                        &cam,
                        u1 - 54.0,
                        v0 + lift_y + 18.0,
                        u1 - 12.0,
                        v0 + lift_y + 34.0,
                        8.0,
                        title_c.alpha(alpha_mul * 0.18),
                    );
                }
            }
        }
    }

    // 3.5. 液态玻璃质感柔光扫掠（仅 glass_t > 0 时浮现清透云母镜面流光）
    if glass_t > 0.02 {
        let sweep = ((time_s * 0.42).sin() * 0.5 + 0.5) * w * 1.4 - w * 0.2;
        let sheen_a = glass_t * lerp_f32(0.18, 0.08, dark_t) * vis;
        let mut band = PathBuilder::fill();
        band.move_to(point(px(ox + sweep - 120.0), px(oy)));
        band.line_to(point(px(ox + sweep + 80.0), px(oy)));
        band.line_to(point(px(ox + sweep - 180.0), px(oy + h)));
        band.line_to(point(px(ox + sweep - 380.0), px(oy + h)));
        band.close();
        if let Ok(p) = band.build() {
            window.paint_path(p, gpui::white().alpha(sheen_a));
        }
    }

    // 4. 切换选项时的温柔扩散涟漪
    if let Some((rt, rcol)) = ripple {
        if rt > 0.0 && rt < 1.0 {
            let ease = 1.0 - (1.0 - rt).powi(3);
            let outer_r = 210.0 + ease * w.hypot(h) * 0.44;
            let ring_w = 54.0 * (1.0 - rt * 0.65);
            let a = (1.0 - rt) * (1.0 - rt) * 0.20 * vis;
            if a > 0.005 {
                let mut ring = PathBuilder::fill();
                append_ellipse(&mut ring, cx, cy, outer_r, outer_r * 0.78, 56);
                append_ellipse(
                    &mut ring,
                    cx,
                    cy,
                    (outer_r - ring_w).max(10.0),
                    ((outer_r - ring_w) * 0.78).max(8.0),
                    48,
                );
                if let Ok(p) = ring.build() {
                    window.paint_path(p, rcol.alpha(a));
                }
            }
        }
    }

    // 5. 移轴光学柔雾 + 顶底景深淡雾 + 中央舞台羽化垫
    let mut veil = PathBuilder::fill();
    veil.move_to(point(px(ox), px(oy)));
    veil.line_to(point(px(ox + w), px(oy)));
    veil.line_to(point(px(ox + w), px(oy + h)));
    veil.line_to(point(px(ox), px(oy + h)));
    veil.close();
    if let Ok(p) = veil.build() {
        window.paint_path(p, bg_base.alpha(lerp_f32(0.16, 0.12, dark_t) * vis));
    }

    let mut top_mist = PathBuilder::fill();
    top_mist.move_to(point(px(ox), px(oy)));
    top_mist.line_to(point(px(ox + w), px(oy)));
    top_mist.line_to(point(px(ox + w), px(oy + 132.0)));
    top_mist.line_to(point(px(ox), px(oy + 132.0)));
    top_mist.close();
    let top_grad = linear_gradient(
        180.0,
        linear_color_stop(bg_base.alpha(0.90 * vis), 0.0),
        linear_color_stop(bg_base.alpha(0.0), 1.0),
    );
    if let Ok(p) = top_mist.build() {
        window.paint_path(p, top_grad);
    }

    let bot_h = 112.0_f32;
    let mut bot_mist = PathBuilder::fill();
    bot_mist.move_to(point(px(ox), px(oy + h - bot_h)));
    bot_mist.line_to(point(px(ox + w), px(oy + h - bot_h)));
    bot_mist.line_to(point(px(ox + w), px(oy + h)));
    bot_mist.line_to(point(px(ox), px(oy + h)));
    bot_mist.close();
    let bot_grad = linear_gradient(
        180.0,
        linear_color_stop(bg_base.alpha(0.0), 0.0),
        linear_color_stop(bg_base.alpha(0.68 * vis), 1.0),
    );
    if let Ok(p) = bot_mist.build() {
        window.paint_path(p, bot_grad);
    }

    let stage_cy = cy - 4.0;
    let mist_layers: [(f32, f32, f32); 4] = [
        (405.0, 325.0, 0.16),
        (358.0, 286.0, 0.24),
        (314.0, 250.0, 0.34),
        (274.0, 218.0, 0.44),
    ];
    for (rx, ry, a) in mist_layers {
        let mut el = PathBuilder::fill();
        append_ellipse(&mut el, cx, stage_cy, rx, ry, 52);
        if let Ok(p) = el.build() {
            window.paint_path(p, bg_base.alpha(a * vis));
        }
    }
}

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

/// 绘制全屏 macOS 落日极光幕布与中心扩张 Day0 超椭圆传送门。
fn paint_intro_curtain(bounds: Bounds<Pixels>, intro_t: f32, window: &mut Window) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width).max(300.0);
    let h = f32::from(bounds.size.height).max(300.0);
    let cx = ox + w * 0.5;
    let cy = oy + 34.0 + (h - 62.0) * 0.5 - 66.0;

    let portal_u = ((intro_t - INTRO_HOLD_END) / INTRO_PORTAL_DUR).clamp(0.0, 1.0);
    let curtain_alpha = if portal_u > 0.84 {
        (1.0 - (portal_u - 0.84) / 0.16).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if curtain_alpha <= 0.005 {
        return;
    }

    let max_diag = w.hypot(h) * 0.78;
    let mut curtain = PathBuilder::fill();
    curtain.move_to(point(px(ox - 4.0), px(oy - 4.0)));
    curtain.line_to(point(px(ox + w + 4.0), px(oy - 4.0)));
    curtain.line_to(point(px(ox + w + 4.0), px(oy + h + 4.0)));
    curtain.line_to(point(px(ox - 4.0), px(oy + h + 4.0)));
    curtain.close();

    if portal_u > 0.001 {
        let ease = portal_u * portal_u * (3.0 - 2.0 * portal_u);
        let portal_half = 44.0 + (max_diag - 44.0) * ease.powf(2.15);
        append_squircle(&mut curtain, cx, cy, portal_half, portal_half, true, 64);
    }

    let bg_main = linear_gradient(
        52.0,
        linear_color_stop(Hsla::from(rgb(0x4F7BFF)).alpha(curtain_alpha), 0.0),
        linear_color_stop(Hsla::from(rgb(0xFF7A1A)).alpha(curtain_alpha), 1.0),
    );
    if let Ok(path) = curtain.build() {
        window.paint_path(path, bg_main);
    }

    let mut glow = PathBuilder::fill();
    glow.move_to(point(px(ox - 4.0), px(oy - 4.0)));
    glow.line_to(point(px(ox + w + 4.0), px(oy - 4.0)));
    glow.line_to(point(px(ox + w + 4.0), px(oy + h + 4.0)));
    glow.line_to(point(px(ox - 4.0), px(oy + h + 4.0)));
    glow.close();
    if portal_u > 0.001 {
        let ease = portal_u * portal_u * (3.0 - 2.0 * portal_u);
        let portal_half = 44.0 + (max_diag - 44.0) * ease.powf(2.15);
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

    let emblem_in = (intro_t / 0.42).clamp(0.0, 1.0);
    let pop_scale = if emblem_in < 0.72 {
        let u = emblem_in / 0.72;
        0.66 + (1.04 - 0.66) * ease_out_cubic(u)
    } else {
        let u = (emblem_in - 0.72) / 0.28;
        1.04 - 0.04 * smoothstep(0.0, 1.0, u)
    };
    let emblem_alpha = smoothstep(0.0, 0.22, intro_t) * (1.0 - smoothstep(0.0, 0.22, portal_u));
    if emblem_alpha > 0.01 {
        let half = 46.0 * pop_scale;

        let mut sh = PathBuilder::fill();
        append_squircle(&mut sh, cx, cy + 5.0 * pop_scale, half, half, false, 48);
        if let Ok(p) = sh.build() {
            window.paint_path(p, gpui::black().alpha(0.16 * emblem_alpha));
        }

        let mut sym = PathBuilder::fill();
        append_squircle(&mut sym, cx, cy, half, half, false, 48);
        let pin_w = half * 0.28;
        let pin_h = half * 0.095;
        let pin_y = cy - half * 0.66;
        append_rrect(
            &mut sym,
            cx - half * 0.42 - pin_w * 0.5,
            pin_y,
            pin_w,
            pin_h,
            pin_h * 0.5,
        );
        append_rrect(
            &mut sym,
            cx + half * 0.42 - pin_w * 0.5,
            pin_y,
            pin_w,
            pin_h,
            pin_h * 0.5,
        );
        let sep_y = cy - half * 0.42;
        append_rrect(
            &mut sym,
            cx - half * 0.86,
            sep_y,
            half * 1.72,
            half * 0.055,
            half * 0.025,
        );
        let zero_cy = cy + half * 0.16;
        append_ellipse(
            &mut sym,
            cx - half * 0.04,
            zero_cy,
            half * 0.34,
            half * 0.45,
            36,
        );
        append_ellipse(
            &mut sym,
            cx - half * 0.04,
            zero_cy,
            half * 0.18,
            half * 0.29,
            32,
        );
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

// ───────────────────────── 8 个活体微动画交互剧场 Canvas 绘制器 ─────────────────────────

/// 剧场 1：拖拉新建 + 液态时间胶囊（指针沿时间轴下拉，琥珀卡片延展 + 左侧液态时刻胶囊随行）
fn paint_demo_drag_create(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Solid);
    let cycle = (t % 3.6) / 3.6;

    // 3 条整点参考横线
    for i in 0..3 {
        let ly = oy + 18.0 + i as f32 * 26.0;
        paint_screen_rrect(
            window,
            ox + 12.0,
            ly,
            w - 24.0,
            1.0,
            0.0,
            pal.grid_line.alpha(0.9),
        );
    }

    // 0..0.14 指针入场 -> 0.14..0.64 下拉延展 -> 0.64..0.86 定格展示 -> 0.86..1.0 柔和淡出
    let drag_p = ease_in_out_cubic(((cycle - 0.14) / 0.50).clamp(0.0, 1.0));
    let card_alpha = if cycle < 0.12 {
        smoothstep(0.04, 0.12, cycle)
    } else if cycle > 0.86 {
        1.0 - smoothstep(0.86, 0.98, cycle)
    } else {
        1.0
    };

    let card_x = ox + 72.0;
    let card_w = (w - 94.0).max(96.0);
    let card_y = oy + 14.0;
    let card_h = lerp_f32(18.0, h - 26.0, drag_p);

    // 拉伸中的琥珀卡片本体
    paint_screen_rrect(
        window,
        card_x,
        card_y,
        card_w,
        card_h,
        7.5,
        amber.bg.alpha(card_alpha),
    );
    // 顶部标题骨架条
    paint_screen_rrect(
        window,
        card_x + 9.0,
        card_y + 7.0,
        (card_w * 0.48).min(68.0),
        4.5,
        2.2,
        amber.title.alpha(0.78 * card_alpha),
    );
    // 右下角时长胶囊
    if card_h > 28.0 {
        let dur_w = lerp_f32(22.0, 32.0, drag_p);
        paint_screen_rrect(
            window,
            card_x + card_w - dur_w - 7.0,
            card_y + card_h - 15.0,
            dur_w,
            10.0,
            5.0,
            amber.title.alpha(0.22 * card_alpha),
        );
    }

    // 左侧液态时间胶囊（紧贴底边随拖移下沉）
    let pill_y = (card_y + card_h - 8.5).clamp(oy + 10.0, oy + h - 19.0);
    paint_screen_rrect(
        window,
        card_x - 46.0,
        pill_y,
        40.0,
        16.0,
        8.0,
        amber.bg.alpha(card_alpha),
    );
    // 胶囊内极简时间点阵骨架
    paint_screen_rrect(
        window,
        card_x - 38.0,
        pill_y + 6.0,
        24.0,
        4.0,
        2.0,
        amber.title.alpha(0.86 * card_alpha),
    );

    // 底部拖拽指针
    let cur_a = if cycle < 0.74 {
        smoothstep(0.0, 0.10, cycle)
    } else {
        1.0 - smoothstep(0.74, 0.86, cycle)
    };
    paint_mini_cursor(
        window,
        card_x + card_w * 0.52,
        card_y + card_h - 2.0,
        cur_a,
        dark,
    );
}

/// 剧场 3：出行准备条 + 边缘 5 分钟磁吸调时
fn paint_demo_prep_resize(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let emerald_c = pal.card_styled(CalendarColor::Mint, dark, CardStyle::Classic);
    let cycle = (t % 4.2) / 4.2;

    // 前半段：拉长上方虚线出行准备条；后半段：拉伸底部边缘微调时长
    let prep_p = if cycle < 0.42 {
        ease_in_out_cubic((cycle / 0.34).clamp(0.0, 1.0))
    } else if cycle < 0.88 {
        1.0
    } else {
        1.0 - ease_in_out_cubic(((cycle - 0.88) / 0.12).clamp(0.0, 1.0))
    };
    let resize_p = if cycle < 0.46 {
        0.0
    } else if cycle < 0.84 {
        ease_in_out_cubic(((cycle - 0.46) / 0.30).clamp(0.0, 1.0))
    } else {
        1.0 - ease_in_out_cubic(((cycle - 0.84) / 0.14).clamp(0.0, 1.0))
    };

    let card_x = ox + 36.0;
    let card_w = (w - 72.0).max(120.0);
    let main_y = oy + 34.0;
    let prep_h = lerp_f32(10.0, 24.0, prep_p);
    let main_h = lerp_f32(28.0, (h - 44.0).max(38.0), resize_p);

    // 左侧 5m 磁吸刻度线（拉伸时依次亮起）
    for i in 0..5 {
        let ty = main_y + 16.0 + i as f32 * 6.5;
        if ty > oy + h - 8.0 {
            break;
        }
        let lit = (main_y + main_h) >= ty - 2.0;
        paint_screen_rrect(
            window,
            card_x - 12.0,
            ty,
            if lit { 7.0 } else { 4.0 },
            1.6,
            0.8,
            if lit {
                emerald_c.bar.alpha(0.85)
            } else {
                pal.border.alpha(0.7)
            },
        );
    }

    // 附着于顶部的出行准备条（浅底 + 左侧虚线彩条）
    let prep_y = main_y - prep_h;
    paint_screen_rrect(
        window,
        card_x,
        prep_y,
        card_w,
        prep_h,
        6.0,
        emerald_c.bg.alpha(0.68),
    );
    let mut dy = prep_y + 2.0;
    while dy + 3.0 < main_y - 1.0 {
        paint_screen_rrect(
            window,
            card_x + 2.5,
            dy,
            2.6,
            3.2,
            1.2,
            emerald_c.bar.alpha(0.90),
        );
        dy += 5.5;
    }
    // 准备条内小图标点 + 时长条
    if prep_h > 13.0 {
        paint_screen_circle(
            window,
            card_x + 13.0,
            prep_y + prep_h * 0.5,
            3.0,
            emerald_c.bar.alpha(0.82),
        );
        paint_screen_rrect(
            window,
            card_x + 20.0,
            prep_y + prep_h * 0.5 - 2.0,
            lerp_f32(18.0, 32.0, prep_p),
            4.0,
            2.0,
            emerald_c.meta.alpha(0.75),
        );
    }

    // 主日程卡片本体
    paint_screen_rrect(window, card_x, main_y, card_w, main_h, 6.5, emerald_c.bg);
    paint_screen_rrect(
        window,
        card_x + 2.5,
        main_y + 3.0,
        2.8,
        (main_h - 6.0).max(4.0),
        1.4,
        emerald_c.bar,
    );
    paint_screen_rrect(
        window,
        card_x + 12.0,
        main_y + 8.0,
        card_w * 0.48,
        5.0,
        2.5,
        emerald_c.title.alpha(0.84),
    );
    // 底部拖拽手柄胶囊
    paint_screen_rrect(
        window,
        card_x + card_w * 0.5 - 12.0,
        main_y + main_h - 5.5,
        24.0,
        2.6,
        1.3,
        emerald_c.bar.alpha(0.55),
    );

    // 指针先拉顶边再滑至底边拉伸
    let (cx, cy) = if cycle < 0.42 {
        (card_x + card_w * 0.55, prep_y + 1.0)
    } else if cycle < 0.48 {
        let u = ease_in_out_cubic((cycle - 0.42) / 0.06);
        (
            card_x + card_w * 0.55,
            lerp_f32(prep_y + 1.0, main_y + main_h - 1.0, u),
        )
    } else {
        (card_x + card_w * 0.55, main_y + main_h - 1.0)
    };
    paint_mini_cursor(window, cx, cy, 0.95, dark);
}

/// 剧场 4：待办双向拖拽 + 聚光灯定位（右抽屉拖入日历 -> 聚光灯压暗其余卡片 -> 拖回待办）
fn paint_demo_todo_spotlight(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let lav = pal.card_styled(CalendarColor::Lavender, dark, CardStyle::Solid);
    let sky = pal.card_styled(CalendarColor::Sky, dark, CardStyle::Classic);
    let amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Classic);

    let cycle = (t % 4.6) / 4.6;
    let split_x = ox + w * 0.60;

    // 聚光灯阶段（0.34..0.62）时压暗其余卡片
    let spot = if cycle >= 0.34 && cycle <= 0.62 {
        let u = (cycle - 0.34) / 0.28;
        if u < 0.22 {
            smoothstep(0.0, 0.22, u)
        } else if u > 0.72 {
            1.0 - smoothstep(0.72, 1.0, u)
        } else {
            1.0
        }
    } else {
        0.0
    };
    let sib_alpha = lerp_f32(0.95, 0.26, spot);

    // 右侧待办抽屉底板（返程拖入时柔和亮起）
    let drop_glow = if cycle > 0.68 && cycle < 0.90 {
        let u = (cycle - 0.68) / 0.22;
        (u * PI).sin()
    } else {
        0.0
    };
    paint_screen_rrect(
        window,
        split_x + 4.0,
        oy + 7.0,
        w - (split_x - ox) - 10.0,
        h - 14.0,
        8.0,
        lerp_hsla(
            pal.bg_window.alpha(0.65),
            lav.bg.alpha(0.22),
            drop_glow,
        ),
    );
    // 抽屉内另一条静止待办
    let drawer_x = split_x + 10.0;
    let drawer_w = (ox + w - drawer_x - 12.0).max(46.0);
    paint_screen_rrect(
        window,
        drawer_x,
        oy + 46.0,
        drawer_w,
        24.0,
        6.0,
        pal.bg_pill.alpha(sib_alpha),
    );
    paint_screen_circle(
        window,
        drawer_x + 10.0,
        oy + 58.0,
        3.5,
        pal.border.alpha(sib_alpha),
    );
    paint_screen_rrect(
        window,
        drawer_x + 18.0,
        oy + 56.0,
        (drawer_w - 26.0).max(14.0),
        4.0,
        2.0,
        pal.text_muted.alpha(0.45 * sib_alpha),
    );

    // 左侧日历区域的两张同列卡片
    let cal_x = ox + 12.0;
    let cal_w = (split_x - cal_x - 10.0).max(70.0);
    paint_screen_rrect(
        window,
        cal_x,
        oy + 10.0,
        cal_w * 0.47,
        26.0,
        6.0,
        sky.bg.alpha(sib_alpha),
    );
    paint_screen_rrect(
        window,
        cal_x + 2.5,
        oy + 13.0,
        2.4,
        20.0,
        1.2,
        sky.bar.alpha(sib_alpha),
    );
    paint_screen_rrect(
        window,
        cal_x + cal_w * 0.53,
        oy + 52.0,
        cal_w * 0.47,
        26.0,
        6.0,
        amber.bg.alpha(sib_alpha),
    );
    paint_screen_rrect(
        window,
        cal_x + cal_w * 0.53 + 2.5,
        oy + 55.0,
        2.4,
        20.0,
        1.2,
        amber.bar.alpha(sib_alpha),
    );

    // 移动中的薰衣草任务卡片位置插值（抽屉顶部 <-> 日历目标格）
    let home_x = drawer_x;
    let home_y = oy + 14.0;
    let home_w = drawer_w;
    let home_h = 24.0_f32;
    let slot_x = cal_x + cal_w * 0.53;
    let slot_y = oy + 14.0;
    let slot_w = cal_w * 0.47;
    let slot_h = 30.0_f32;

    let (travel, dragging) = if cycle < 0.08 {
        (0.0, false)
    } else if cycle < 0.30 {
        (ease_in_out_cubic((cycle - 0.08) / 0.22), true)
    } else if cycle < 0.66 {
        (1.0, false)
    } else if cycle < 0.88 {
        (1.0 - ease_in_out_cubic((cycle - 0.66) / 0.22), true)
    } else {
        (0.0, false)
    };

    let arc_y = if dragging {
        -(travel * PI).sin() * 8.0
    } else {
        -spot * 2.5
    };
    let fx = lerp_f32(home_x, slot_x, travel);
    let fy = lerp_f32(home_y, slot_y, travel) + arc_y;
    let fw = lerp_f32(home_w, slot_w, travel);
    let fh = lerp_f32(home_h, slot_h, travel);

    // 聚光灯亮环 / 拖拽悬浮影
    if spot > 0.02 {
        paint_screen_rrect(
            window,
            fx - 3.0,
            fy - 3.0,
            fw + 6.0,
            fh + 6.0,
            9.0,
            lav.bg.alpha(0.32 * spot),
        );
    } else if dragging {
        paint_screen_rrect(
            window,
            fx + 2.0,
            fy + 4.0,
            fw,
            fh,
            7.0,
            gpui::black().alpha(if dark { 0.35 } else { 0.14 }),
        );
    }

    paint_screen_rrect(window, fx, fy, fw, fh, 6.5, lav.bg);
    paint_screen_rrect(
        window,
        fx + 8.0,
        fy + fh * 0.5 - 2.2,
        (fw - 18.0).max(14.0),
        4.4,
        2.2,
        lav.title.alpha(0.86),
    );

    if dragging {
        paint_mini_cursor(window, fx + fw * 0.58, fy + fh * 0.62, 0.96, dark);
    }
}

/// 剧场 5：丝滑单日传送带 & 视角呼吸缩放
fn paint_demo_conveyor_zoom(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    // 连续平滑左移的 1 天传送带（每 1.3s 推进 1 列）
    let col_w = 50.0_f32;
    let shift = (t * 28.0) % col_w;
    let density_zoom = 1.0 + (t * 1.15).sin() * 0.12;
    let colors = [
        CalendarColor::Sky,
        CalendarColor::Mint,
        CalendarColor::Amber,
        CalendarColor::Lavender,
        CalendarColor::Coral,
    ];

    let cols = (w / col_w).ceil() as i32 + 2;
    let base_idx = ((t * 28.0) / col_w).floor() as i32;
    for i in 0..cols {
        let x0 = ox + i as f32 * col_w - shift;
        let x1 = x0 + col_w;
        if x1 < ox + 4.0 || x0 > ox + w - 4.0 {
            continue;
        }
        // 左右边缘柔和淡入淡出
        let center_x = (x0 + x1) * 0.5;
        let edge_fade = ((center_x - ox) / 28.0)
            .min((ox + w - center_x) / 28.0)
            .clamp(0.0, 1.0);
        if edge_fade <= 0.02 {
            continue;
        }

        // 列分割线
        paint_screen_rrect(
            window,
            x0,
            oy + 8.0,
            1.0,
            h - 16.0,
            0.0,
            pal.grid_line.alpha(0.85 * edge_fade),
        );

        let day_id = (base_idx + i).rem_euclid(5) as usize;
        let is_today = day_id == 2;
        // 列头日期点
        paint_screen_rrect(
            window,
            x0 + col_w * 0.5 - 9.0,
            oy + 10.0,
            18.0,
            7.0,
            3.5,
            if is_today {
                pal.today_badge_bg.alpha(0.92 * edge_fade)
            } else {
                pal.border.alpha(0.85 * edge_fade)
            },
        );

        // 随 density_zoom 呼吸的日程块
        let c1 = pal.card_styled(colors[day_id], dark, CardStyle::Classic);
        let top1 = oy + 24.0 + ((day_id * 11) % 18) as f32;
        let h1 = (24.0 * density_zoom).min(oy + h - top1 - 8.0);
        if h1 > 8.0 {
            let cx0 = x0.max(ox + 4.0) + 3.0;
            let cw = (x1.min(ox + w - 4.0) - cx0 - 3.0).max(0.0);
            if cw > 6.0 {
                paint_screen_rrect(window, cx0, top1, cw, h1, 5.0, c1.bg.alpha(edge_fade));
                paint_screen_rrect(
                    window,
                    cx0 + 2.0,
                    top1 + 3.0,
                    2.4,
                    (h1 - 6.0).max(3.0),
                    1.2,
                    c1.bar.alpha(edge_fade),
                );
            }
        }
    }
}

/// 剧场 6：月视图天气预报、场景图标与单格深色高亮
fn paint_demo_month_weather(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let pad_x = 14.0_f32;
    let pad_y = 10.0_f32;
    let gap = 6.0_f32;
    let cw = (w - pad_x * 2.0 - gap * 2.0) / 3.0;
    let ch = h - pad_y * 2.0;

    let cycle = (t % 4.0) / 4.0;
    // 第 3 格在 0.35..0.82 切换为单格深色强调模式
    let dark_cell_t = if cycle > 0.35 && cycle < 0.82 {
        let u = (cycle - 0.35) / 0.47;
        if u < 0.18 {
            ease_out_cubic(u / 0.18)
        } else if u > 0.80 {
            1.0 - ease_out_cubic((u - 0.80) / 0.20)
        } else {
            1.0
        }
    } else {
        0.0
    };
    // 第 2 格天气晴日微呼吸 + 飞机/出行小圆标弹入
    let icon_pop = ease_out_cubic(((cycle - 0.10) / 0.22).clamp(0.0, 1.0));

    let colors = [CalendarColor::Sky, CalendarColor::Amber, CalendarColor::Mint];
    let cell_base = if dark {
        Hsla::from(rgb(0x1E2028))
    } else {
        gpui::white()
    };
    let dark_highlight = if dark {
        Hsla::from(rgb(0x313646))
    } else {
        Hsla::from(rgb(0x1E2028))
    };

    for i in 0..3usize {
        let cx = ox + pad_x + i as f32 * (cw + gap);
        let cy = oy + pad_y;
        let is_dark_cell = i == 2;
        let bg = if is_dark_cell {
            lerp_hsla(cell_base, dark_highlight, dark_cell_t)
        } else {
            cell_base
        };
        paint_screen_rrect(window, cx, cy, cw, ch, 7.5, bg);

        // 右上角日期圆徽标
        let date_col = if i == 0 {
            pal.today_badge_bg
        } else if is_dark_cell && dark_cell_t > 0.5 {
            gpui::white().alpha(0.22)
        } else {
            pal.bg_pill
        };
        paint_screen_circle(window, cx + cw - 11.0, cy + 11.0, 6.0, date_col);

        // 左上角天气图标 + 温度条（对称排布）
        if i == 0 {
            // 晴天太阳微脉冲
            let r = 3.8 + (t * 2.4).sin() * 0.4;
            paint_screen_circle(
                window,
                cx + 11.0,
                cy + 11.0,
                r,
                Hsla::from(rgb(0xF59E0B)),
            );
            paint_screen_rrect(
                window,
                cx + 18.0,
                cy + 9.0,
                16.0,
                4.0,
                2.0,
                pal.text_muted.alpha(0.55),
            );
        } else if i == 1 {
            // 蓝云 + 弹入的出行标记胶囊
            paint_screen_rrect(
                window,
                cx + 8.0,
                cy + 8.0,
                10.0,
                6.0,
                3.0,
                Hsla::from(rgb(0x38BDF8)),
            );
            let badge_s = lerp_f32(0.0, 1.0, icon_pop);
            if badge_s > 0.05 {
                paint_screen_rrect(
                    window,
                    cx + 21.0,
                    cy + 7.5,
                    11.0 * badge_s,
                    7.0 * badge_s,
                    3.5,
                    pal.today_badge_bg.alpha(0.24 * badge_s),
                );
            }
        } else {
            // 夜间星月小点
            paint_screen_circle(
                window,
                cx + 11.0,
                cy + 11.0,
                3.6,
                lerp_hsla(
                    Hsla::from(rgb(0x60A5FA)),
                    Hsla::from(rgb(0xFBBF24)),
                    dark_cell_t,
                ),
            );
        }

        // 格子底部两条事项条
        let cc = pal.card_styled(colors[i], dark || (is_dark_cell && dark_cell_t > 0.5), CardStyle::Classic);
        paint_screen_rrect(window, cx + 6.0, cy + 25.0, cw - 12.0, 13.0, 4.0, cc.bg);
        paint_screen_rrect(window, cx + 8.0, cy + 27.5, 2.2, 8.0, 1.1, cc.bar);
        paint_screen_rrect(
            window,
            cx + 6.0,
            cy + 42.0,
            (cw - 12.0) * 0.78,
            12.0,
            4.0,
            cc.bg.alpha(0.75),
        );
    }
}

/// 剧场 7：本地加密保险库 + 多端同步与自托管备份脉冲（直线连接、方正节点、无浮夸光晕）
fn paint_demo_sync_backup(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let hub_x = ox + 46.0;
    let hub_y = oy + h * 0.5;
    let right_x = ox + w - 42.0;
    let lane_ys = [oy + 20.0, oy + h * 0.5, oy + h - 20.0];
    let lane_colors = [
        pal.card_styled(CalendarColor::Mint, dark, CardStyle::Solid).bg,
        pal.card_styled(CalendarColor::Sky, dark, CardStyle::Solid).bg,
        pal.card_styled(CalendarColor::Amber, dark, CardStyle::Solid).bg,
    ];

    let mid_x = (hub_x + right_x) * 0.5 - 8.0;

    // 主干直线（中央数据库 -> 分叉总线 -> 三条直线到达本地快照 / 云日历 / 自托管服务器）
    paint_screen_rrect(
        window,
        hub_x + 14.0,
        hub_y - 0.8,
        mid_x - (hub_x + 14.0),
        1.6,
        0.0,
        pal.border,
    );
    paint_screen_rrect(
        window,
        mid_x - 0.8,
        lane_ys[0],
        1.6,
        lane_ys[2] - lane_ys[0],
        0.0,
        pal.border,
    );

    for (i, &ly) in lane_ys.iter().enumerate() {
        paint_screen_rrect(
            window,
            mid_x,
            ly - 0.8,
            right_x - 14.0 - mid_x,
            1.6,
            0.0,
            pal.border,
        );

        // 错峰沿折线移动的数据包方块
        let p = ((t * 0.55 + i as f32 * 0.33) % 1.0).clamp(0.0, 1.0);
        let (px_pos, py_pos) = if p < 0.32 {
            let u = p / 0.32;
            (lerp_f32(hub_x + 14.0, mid_x, u), hub_y)
        } else if p < 0.56 {
            let u = (p - 0.32) / 0.24;
            (mid_x, lerp_f32(hub_y, ly, u))
        } else {
            let u = (p - 0.56) / 0.44;
            (lerp_f32(mid_x, right_x - 14.0, u), ly)
        };
        paint_screen_rrect(
            window,
            px_pos - 3.5,
            py_pos - 3.5,
            7.0,
            7.0,
            2.0,
            lane_colors[i],
        );

        // 右侧目标节点（到达瞬间轻微放大反馈）
        let arrived = if p > 0.88 {
            ((p - 0.88) / 0.12 * PI).sin()
        } else {
            0.0
        };
        let nw = 28.0 + arrived * 2.5;
        let nh = 16.0 + arrived * 1.5;
        paint_screen_rrect(
            window,
            right_x - nw * 0.5,
            ly - nh * 0.5,
            nw,
            nh,
            5.0,
            lerp_hsla(
                if dark {
                    Hsla::from(rgb(0x272A36))
                } else {
                    gpui::white()
                },
                lane_colors[i].alpha(0.25),
                arrived,
            ),
        );
        paint_screen_rrect(
            window,
            right_x - 8.0,
            ly - 2.2,
            16.0,
            4.4,
            2.0,
            lane_colors[i],
        );
    }

    // 左侧 Day0 SQLite 核心节点
    paint_screen_rrect(
        window,
        hub_x - 16.0,
        hub_y - 16.0,
        32.0,
        32.0,
        9.0,
        pal.today_badge_bg,
    );
    paint_screen_rrect(
        window,
        hub_x - 7.0,
        hub_y - 5.0,
        14.0,
        3.0,
        1.5,
        gpui::white().alpha(0.92),
    );
    paint_screen_rrect(
        window,
        hub_x - 7.0,
        hub_y + 2.0,
        14.0,
        3.0,
        1.5,
        gpui::white().alpha(0.75),
    );
}

/// 剧场 8：专注折叠次要事项 + 屏幕时间密度对照滑入
fn paint_demo_focus_compare(
    bounds: Bounds<Pixels>,
    t: f32,
    dark: bool,
    pal: Day0Palette,
    window: &mut Window,
) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let cycle = (t % 4.2) / 4.2;
    let fold_p = if cycle < 0.25 {
        ease_in_out_cubic(cycle / 0.25)
    } else if cycle < 0.68 {
        1.0
    } else {
        1.0 - ease_in_out_cubic(((cycle - 0.68) / 0.24).clamp(0.0, 1.0))
    };

    let primary = pal.card_styled(CalendarColor::Sky, dark, CardStyle::Solid);
    let muted = pal.card_styled(CalendarColor::Slate, dark, CardStyle::Classic);

    // 右侧对照条随 fold_p 优雅滑开（宽度 0 -> 46px）
    let st_w = lerp_f32(0.0, 48.0, fold_p);
    let left_x = ox + 16.0;
    let left_w = (w - 32.0 - st_w - if st_w > 2.0 { 8.0 } else { 0.0 }).max(90.0);

    // 顶部主事项保持高聚焦不动
    paint_screen_rrect(window, left_x, oy + 12.0, left_w, 22.0, 6.0, primary.bg);
    paint_screen_rrect(
        window,
        left_x + 8.0,
        oy + 20.5,
        (left_w * 0.45).min(64.0),
        4.5,
        2.2,
        primary.title.alpha(0.86),
    );

    // 底部 2 条次要事项平滑收拢为一个极简胶囊
    let y1 = lerp_f32(oy + 40.0, oy + 42.0, fold_p);
    let y2 = lerp_f32(oy + 59.0, oy + 42.0, fold_p);
    let sub_h = lerp_f32(15.0, 16.0, fold_p);
    let sub_w = lerp_f32(left_w, 66.0, fold_p);

    if fold_p < 0.96 {
        paint_screen_rrect(
            window,
            left_x,
            y2,
            sub_w,
            sub_h,
            5.0,
            muted.bg.alpha(1.0 - fold_p),
        );
    }
    paint_screen_rrect(
        window,
        left_x,
        y1,
        sub_w,
        sub_h,
        lerp_f32(5.0, 8.0, fold_p),
        lerp_hsla(muted.bg, pal.bg_pill, fold_p),
    );
    paint_screen_rrect(
        window,
        left_x + 8.0,
        y1 + sub_h * 0.5 - 2.0,
        lerp_f32(44.0, 32.0, fold_p),
        4.0,
        2.0,
        pal.text_secondary.alpha(0.70),
    );

    // 右侧屏幕时间分时段彩色柱条
    if st_w > 4.0 {
        let sx = ox + w - 16.0 - st_w;
        let segs = [
            (12.0_f32, 22.0_f32, CalendarColor::Mint),
            (37.0, 16.0, CalendarColor::Amber),
            (56.0, 18.0, CalendarColor::Lavender),
        ];
        for (sy, sh, col) in segs {
            if oy + sy + sh > oy + h - 6.0 {
                continue;
            }
            let sc = pal.card_styled(col, dark, CardStyle::Classic);
            paint_screen_rrect(
                window,
                sx,
                oy + sy,
                st_w,
                sh,
                5.0,
                sc.bg.alpha(fold_p),
            );
            paint_screen_rrect(
                window,
                sx + 2.5,
                oy + sy + 3.0,
                2.5,
                (sh - 6.0).max(4.0),
                1.2,
                sc.bar.alpha(fold_p),
            );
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
        let now = Instant::now();
        self.onboarding_started_at = Some(now);
        self.onboarding_step_at = Some(now);
        self.onboarding_closing_at = None;
        self.onboarding_preview_anim = OnboardingPreviewAnim::from_prefs(&self.prefs);
        cx.notify();
    }

    /// 切换引导步骤并触发错峰入场过渡。
    pub(crate) fn set_onboarding_step(&mut self, step: u8, cx: &mut Context<Self>) {
        let clamped = step.min(ONBOARDING_STEP_COUNT - 1);
        if self.onboarding_step != clamped {
            self.onboarding_step = clamped;
            self.onboarding_step_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// 完成或跳过新手引导：持久化标记并触发柔和淡出收尾进入主日历（关闭后 0 RAF）。
    pub(crate) fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.has_completed_onboarding {
            self.prefs.has_completed_onboarding = true;
            self.prefs.last_seen_announcement_version =
                crate::ui::updater::CURRENT_VERSION.to_string();
            self.store.save_prefs(&self.prefs);
        }
        if cx.reduce_motion() {
            self.onboarding_open = false;
            self.onboarding_closing_at = None;
            self.onboarding_preview_anim.last_tick = None;
        } else if self.onboarding_closing_at.is_none() {
            self.onboarding_closing_at = Some(Instant::now());
        }
        cx.notify();
    }

    /// 渲染全屏开场动画 + 斜视 3D 实时流动预览背景 + 四步交互式 macOS 新手引导浮层。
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
        let scheme = self.prefs.color_scheme;
        let txt = UiText::of(lang);
        let accent = pal.today_badge_bg;
        let step = self.onboarding_step;

        let close_t = if let Some(closed_at) = self.onboarding_closing_at {
            let e = closed_at.elapsed().as_secs_f32();
            if reduce || e >= CLOSE_ANIM_SECS {
                self.onboarding_open = false;
                self.onboarding_closing_at = None;
                self.onboarding_preview_anim.last_tick = None;
                return None;
            }
            window.request_animation_frame();
            (e / CLOSE_ANIM_SECS).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let _ = self
            .onboarding_preview_anim
            .sync_from_prefs(&self.prefs, step, reduce);

        let intro_t = if reduce {
            INTRO_HOLD_END + INTRO_PORTAL_DUR + 1.0
        } else {
            self.onboarding_started_at
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(INTRO_HOLD_END + INTRO_PORTAL_DUR + 1.0)
        };
        let step_elapsed = if reduce {
            None
        } else {
            self.onboarding_step_at.map(|t| t.elapsed().as_secs_f32())
        };

        let ripple_param = self.onboarding_preview_anim.ripple_at.and_then(|t| {
            let u = t.elapsed().as_secs_f32() / 0.68;
            if u < 1.0 && !reduce {
                Some((u, self.onboarding_preview_anim.ripple_color))
            } else {
                None
            }
        });
        if self
            .onboarding_preview_anim
            .ripple_at
            .is_some_and(|t| t.elapsed().as_secs_f32() >= 0.7)
        {
            self.onboarding_preview_anim.ripple_at = None;
        }

        // 引导展开期间且未开启减弱动效时持续驱动 3D 斜视流动画与 8 个微动画剧场；
        // 关闭引导后立即返回 None，彻底归零 0 RAF / 0% CPU。
        if !reduce {
            window.request_animation_frame();
        } else {
            self.onboarding_preview_anim.last_tick = None;
        }

        let time_s = if reduce {
            1.85
        } else {
            self.onboarding_preview_anim.backdrop_phase
        };

        let bg_dark_t = self.onboarding_preview_anim.dark_t;
        let bg_solid_t = self.onboarding_preview_anim.solid_t;
        let bg_mixed_t = self.onboarding_preview_anim.mixed_t;
        let bg_glass_t = self.onboarding_preview_anim.glass_t;
        let bg_agenda_t = self.onboarding_preview_anim.agenda_t;
        let bg_month_t = self.onboarding_preview_anim.month_t;
        let bg_col_w = self.onboarding_preview_anim.col_w_t;
        let bg_zoom = self.onboarding_preview_anim.zoom_t;
        let bg_vis = self.onboarding_preview_anim.backdrop_vis;
        let card_origins = self.onboarding_preview_anim.card_phase_origin;

        let overlay_opacity = 1.0 - smoothstep(0.0, 1.0, close_t);
        let close_shift_y = -smoothstep(0.0, 1.0, close_t) * 14.0;

        let card_alpha = lerp_f32(if dark { 0.94 } else { 0.94 }, if dark { 0.80 } else { 0.82 }, bg_glass_t);
        let card_surface = if dark {
            Hsla::from(rgb(0x1B1D24)).alpha(card_alpha)
        } else {
            gpui::white().alpha(card_alpha)
        };
        let tile_surface = if dark {
            Hsla::from(rgb(0x252832)).alpha(lerp_f32(1.0, 0.84, bg_glass_t))
        } else {
            Hsla::from(rgb(0xF6F7F9)).alpha(lerp_f32(1.0, 0.86, bg_glass_t))
        };

        let welcome_reveal = if reduce || step != 0 {
            1.0
        } else {
            smoothstep(INTRO_HOLD_END + 0.08, INTRO_HOLD_END + 0.52, intro_t)
        };

        let step_body = match step {
            0 => self.render_onboarding_welcome(welcome_reveal, time_s, reduce, accent, txt, pal, cx),
            1 => self.render_onboarding_style(
                step_elapsed,
                reduce,
                dark,
                accent,
                card_surface,
                tile_surface,
                txt,
                pal,
                window,
                cx,
            ),
            2 => self.render_onboarding_gestures(
                step_elapsed,
                time_s,
                card_origins,
                reduce,
                dark,
                accent,
                card_surface,
                tile_surface,
                txt,
                pal,
                cx,
            ),
            _ => self.render_onboarding_workflow(
                step_elapsed,
                time_s,
                card_origins,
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

        let smooth_window_bg = lerp_hsla(
            Day0Palette::for_theme(false, scheme).bg_window,
            Day0Palette::for_theme(true, scheme).bg_window,
            bg_dark_t,
        );

        Some(
            div()
                .id("day0-onboarding-overlay")
                .absolute()
                .inset_0()
                .occlude()
                .bg(smooth_window_bg)
                .opacity(overlay_opacity)
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // 0. 底层：斜视 3D 实时流动朦胧预览背景
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            paint_oblique_live_backdrop(
                                bounds,
                                time_s,
                                scheme,
                                bg_dark_t,
                                bg_solid_t,
                                bg_mixed_t,
                                bg_glass_t,
                                bg_agenda_t,
                                bg_month_t,
                                bg_col_w,
                                bg_zoom,
                                bg_vis,
                                reduce,
                                ripple_param,
                                window,
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                // 1. 顶栏复用原生 TitleBar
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
                                // 四步进度胶囊点（支持直接点击切换）
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .occlude()
                                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                                            window.prevent_default();
                                        })
                                        .children((0..ONBOARDING_STEP_COUNT).map(|i| {
                                            let active = i == step;
                                            div()
                                                .id(("ob-dot", i as usize))
                                                .w(px(if active { 20.0 } else { 6.0 }))
                                                .h(px(6.0))
                                                .rounded(px(999.0))
                                                .cursor_pointer()
                                                .bg(if active { accent } else { pal.border })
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
                // 2. 中央悬浮前景舞台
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
                        .pb(px(24.0))
                        .child(step_body),
                )
                // 3. 顶层开场极光幕布 + 扩张超椭圆传送门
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

    #[allow(clippy::too_many_arguments)]
    fn render_onboarding_welcome(
        &self,
        reveal: f32,
        time_s: f32,
        reduce: bool,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let float_y = if reduce {
            0.0
        } else {
            (time_s * 1.55).sin() * 2.8 * reveal
        };
        let icon_y = (1.0 - reveal) * 6.0 + float_y;
        let text_op = smoothstep(0.28, 0.92, reveal);
        let text_y = (1.0 - text_op) * 10.0;
        let btn_op = smoothstep(0.48, 1.0, reveal);
        let btn_y = (1.0 - btn_op) * 10.0;

        v_flex()
            .items_center()
            .gap_4()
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
                    // 呼吸波浪语义色点（随时间柔和起伏，直观展现 Day0 10 色体系）
                    .child(
                        h_flex()
                            .h(px(14.0))
                            .items_center()
                            .gap(px(6.0))
                            .children(CalendarColor::ALL.into_iter().enumerate().map(|(i, c)| {
                                let cc =
                                    pal.card_styled(c, self.prefs.dark_mode, CardStyle::Solid);
                                let wave = if reduce {
                                    0.0
                                } else {
                                    (time_s * 2.6 - i as f32 * 0.45).sin()
                                };
                                let dy = -wave * 2.4;
                                let sz = 6.5 + (wave * 0.5 + 0.5) * 1.5;
                                div()
                                    .relative()
                                    .top(px(dy))
                                    .w(px(sz))
                                    .h(px(sz))
                                    .rounded(px(999.0))
                                    .bg(cc.bg.alpha(0.76 + (wave * 0.5 + 0.5) * 0.24))
                            })),
                    ),
            )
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
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.035, 10.0, reduce);
        let (b_y, b_o) = cascade_in(elapsed, 1, 0.045, 12.0, reduce);
        let (f_y, f_o) = cascade_in(elapsed, 2, 0.045, 8.0, reduce);

        let card_style_cur = self.prefs.card_style;
        let ui_theme_cur = self.prefs.ui_theme;
        let scheme_cur = self.prefs.color_scheme;
        let days_cur = self.prefs.days_count;
        let view_cur = self.prefs.view_mode;
        let lang_cur = self.prefs.lang;

        v_flex()
            .items_center()
            .gap_3p5()
            .child(
                v_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(38.0))
                                    .h(px(38.0))
                                    .rounded(px(10.0))
                                    .shadow_md()
                                    .child(img(APP_ICON_ASSET).w(px(38.0)).h(px(38.0))),
                            )
                            .child(
                                div()
                                    .ml(px(-10.0))
                                    .mt(px(4.0))
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .rounded(px(10.0))
                                    .border_2()
                                    .border_color(pal.bg_window)
                                    .bg(accent)
                                    .shadow_md()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Palette)
                                            .size(px(15.5))
                                            .text_color(gpui::white()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(21.0))
                            .font_bold()
                            .text_color(pal.text_primary)
                            .child(txt.ob_style_title),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .top(px(b_y))
                    .opacity(b_o)
                    .w(px(580.0))
                    .p_4()
                    .rounded(px(18.0))
                    .bg(card_surface)
                    .border_1()
                    .border_color(if dark {
                        gpui::white().alpha(0.12)
                    } else {
                        pal.border.alpha(0.88)
                    })
                    .shadow_xl()
                    .gap_3()
                    .child(
                        div()
                            .absolute()
                            .top(px(0.5))
                            .left(px(16.0))
                            .right(px(16.0))
                            .h(px(1.0))
                            .rounded(px(999.0))
                            .bg(gpui::white().alpha(if dark { 0.14 } else { 0.90 })),
                    )
                    // Row 1: 浅/深主题 + 柔和/色块/混合卡片
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_4()
                            .child(
                                v_flex()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_theme),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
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
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h(px(82.0))
                                    .mt(px(4.0))
                                    .bg(pal.grid_line),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.pref_card_style),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(self.ob_card_style_tile(
                                                "ob-card-classic",
                                                CardStyle::Classic,
                                                card_style_cur == CardStyle::Classic,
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
                                                card_style_cur == CardStyle::Solid,
                                                txt.pref_card_solid,
                                                accent,
                                                tile_surface,
                                                dark,
                                                pal,
                                                cx,
                                            ))
                                            .child(self.ob_card_style_tile(
                                                "ob-card-mixed",
                                                CardStyle::Mixed,
                                                card_style_cur == CardStyle::Mixed,
                                                txt.pref_card_mixed,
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
                    // Row 2: 材质（极简 / 液态玻璃）+ 配色方案（Day0 / Apple / Microsoft）
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.pref_ui_theme),
                                    )
                                    .child(h_flex().gap_1p5().children(
                                        [
                                            (UiTheme::Minimal, txt.pref_theme_minimal),
                                            (UiTheme::Glass, txt.pref_theme_glass),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(i, (mode, label))| {
                                            let active = ui_theme_cur == mode;
                                            div()
                                                .id(("ob-ui-theme", i))
                                                .px_2p5()
                                                .h(px(28.0))
                                                .rounded(px(8.0))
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
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if active {
                                                    accent
                                                } else {
                                                    pal.text_primary
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.onboarding_preview_anim
                                                            .trigger_ripple(Hsla::from(rgb(
                                                                0x38BDF8,
                                                            )));
                                                        this.set_ui_theme(mode, window, cx);
                                                    },
                                                ))
                                                .child(label)
                                        }),
                                    )),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_secondary)
                                            .child(txt.pref_color_scheme),
                                    )
                                    .child(h_flex().gap_1p5().children(
                                        [
                                            (ColorScheme::Day0, txt.pref_scheme_day0),
                                            (ColorScheme::Apple, txt.pref_scheme_apple),
                                            (ColorScheme::Microsoft, txt.pref_scheme_microsoft),
                                        ]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(i, (sc, label))| {
                                            let active = scheme_cur == sc;
                                            let sp = Day0Palette::for_theme(dark, sc);
                                            let dot1 = sp
                                                .card_styled(
                                                    CalendarColor::Coral,
                                                    dark,
                                                    CardStyle::Solid,
                                                )
                                                .bg;
                                            let dot2 = sp
                                                .card_styled(
                                                    CalendarColor::Sky,
                                                    dark,
                                                    CardStyle::Solid,
                                                )
                                                .bg;
                                            h_flex()
                                                .id(("ob-scheme", i))
                                                .px_2p5()
                                                .h(px(28.0))
                                                .rounded(px(8.0))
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
                                                .items_center()
                                                .gap_1p5()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(if active {
                                                    accent
                                                } else {
                                                    pal.text_primary
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.onboarding_preview_anim
                                                        .trigger_ripple(dot2);
                                                    this.set_color_scheme(sc, cx);
                                                }))
                                                .child(
                                                    h_flex()
                                                        .gap(px(2.5))
                                                        .child(
                                                            div()
                                                                .w(px(6.0))
                                                                .h(px(6.0))
                                                                .rounded(px(99.0))
                                                                .bg(dot1),
                                                        )
                                                        .child(
                                                            div()
                                                                .w(px(6.0))
                                                                .h(px(6.0))
                                                                .rounded(px(99.0))
                                                                .bg(dot2),
                                                        ),
                                                )
                                                .child(label)
                                        }),
                                    )),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(pal.grid_line))
                    // Row 3: 视图（1/3/5/7 天 + 月 + 议程）
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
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
                                        let active = view_cur == ViewMode::Grid && days_cur == d;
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
                                    .child(self.ob_month_tile(
                                        matches!(view_cur, ViewMode::Month | ViewMode::Year),
                                        txt.pref_view_month,
                                        accent,
                                        tile_surface,
                                        pal,
                                        cx,
                                    ))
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
                    // Row 4: 语言实时切换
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
                                                .h(px(28.0))
                                                .rounded(px(8.0))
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
                                                        this.onboarding_preview_anim
                                                            .trigger_ripple(accent);
                                                        this.pick_language(code, window, cx);
                                                    },
                                                ))
                                                .child(code.native_name())
                                        },
                                    )),
                            ),
                    ),
            )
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
            .gap(px(4.5))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.onboarding_preview_anim.trigger_ripple(if is_dark_tile {
                    Hsla::from(rgb(0x818CF8))
                } else {
                    Hsla::from(rgb(0xFB923C))
                });
                this.set_dark_mode(is_dark_tile, window, cx);
            }))
            .child(
                div()
                    .w(px(92.0))
                    .h(px(60.0))
                    .p(px(2.5))
                    .rounded(px(12.5))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        div()
                            .size_full()
                            .rounded(px(9.0))
                            .bg(grad)
                            .p(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                h_flex()
                                    .size_full()
                                    .rounded(px(5.0))
                                    .bg(win_bg)
                                    .shadow_sm()
                                    .overflow_hidden()
                                    .child(
                                        v_flex()
                                            .w(px(18.0))
                                            .h_full()
                                            .bg(side_bg)
                                            .rounded_l(px(5.0))
                                            .p(px(3.0))
                                            .gap(px(2.5))
                                            .child(
                                                h_flex()
                                                    .gap(px(1.8))
                                                    .child(div().w(px(2.8)).h(px(2.8)).rounded(px(99.0)).bg(Hsla::from(rgb(0xEF4444))))
                                                    .child(div().w(px(2.8)).h(px(2.8)).rounded(px(99.0)).bg(Hsla::from(rgb(0xF59E0B))))
                                                    .child(div().w(px(2.8)).h(px(2.8)).rounded(px(99.0)).bg(Hsla::from(rgb(0x22C55E)))),
                                            )
                                            .child(div().w(px(11.0)).h(px(2.8)).rounded(px(2.0)).bg(accent.alpha(0.75)))
                                            .child(div().w(px(9.0)).h(px(2.4)).rounded(px(2.0)).bg(Hsla::from(rgb(0x9CA3AF)).alpha(0.45))),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .h_full()
                                            .p(px(4.0))
                                            .gap(px(3.0))
                                            .child(div().w(px(32.0)).h(px(8.0)).rounded(px(2.5)).bg(Hsla::from(rgb(0xF5B73B))))
                                            .child(div().w(px(24.0)).h(px(7.0)).rounded(px(2.5)).bg(Hsla::from(rgb(0x10B981))))
                                            .child(div().w(px(28.0)).h(px(6.5)).rounded(px(2.5)).bg(Hsla::from(rgb(0x818CF8)))),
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
        let row1_solid = style == CardStyle::Solid;
        let row2_solid = matches!(style, CardStyle::Solid | CardStyle::Mixed);
        let c1 = pal.card_styled(
            CalendarColor::Amber,
            dark,
            if row1_solid {
                CardStyle::Solid
            } else {
                CardStyle::Classic
            },
        );
        let c2 = pal.card_styled(
            CalendarColor::Mint,
            dark,
            if row2_solid {
                CardStyle::Solid
            } else {
                CardStyle::Classic
            },
        );

        v_flex()
            .id(id)
            .flex_1()
            .items_center()
            .gap(px(4.5))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(match style {
                    CardStyle::Solid => Hsla::from(rgb(0xF5B73B)),
                    CardStyle::Mixed => Hsla::from(rgb(0x3B82F6)),
                    CardStyle::Classic => Hsla::from(rgb(0x10B981)),
                });
                this.set_card_style(style, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(60.0))
                    .p(px(2.5))
                    .rounded(px(12.5))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(9.0))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(6.5))
                            .justify_center()
                            .gap(px(4.5))
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(18.0))
                                    .rounded(px(4.5))
                                    .bg(c1.bg)
                                    .px(px(5.0))
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(!row1_solid, |r| {
                                        r.child(
                                            div()
                                                .w(px(2.5))
                                                .h(px(11.0))
                                                .rounded(px(99.0))
                                                .bg(c1.bar),
                                        )
                                    })
                                    .when(row1_solid, |r| {
                                        r.child(
                                            Icon::new(IconName::Briefcase)
                                                .size(px(9.0))
                                                .text_color(c1.title),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .max_w(px(42.0))
                                            .h(px(4.0))
                                            .rounded(px(99.0))
                                            .bg(c1.title.alpha(0.82)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .h(px(17.0))
                                    .rounded(px(4.5))
                                    .bg(c2.bg)
                                    .px(px(5.0))
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(!row2_solid, |r| {
                                        r.child(
                                            div()
                                                .w(px(2.5))
                                                .h(px(10.0))
                                                .rounded(px(99.0))
                                                .bg(c2.bar),
                                        )
                                    })
                                    .when(row2_solid, |r| {
                                        r.child(
                                            Icon::new(IconName::Footprints)
                                                .size(px(9.0))
                                                .text_color(c2.title),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .max_w(px(30.0))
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
        let col_gap = if days >= 7 { 1.2 } else { 2.2 };
        v_flex()
            .id(("ob-days", days))
            .flex_1()
            .items_center()
            .gap(px(3.5))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(accent);
                this.prefs.view_mode = ViewMode::Grid;
                this.set_days_count(days, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(40.0))
                    .p(px(2.0))
                    .rounded(px(10.5))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        h_flex()
                            .size_full()
                            .rounded(px(7.0))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(4.5))
                            .gap(px(col_gap))
                            .children((0..days).map(|i| {
                                let bar_h = match (i + days) % 3 {
                                    0 => 10.0,
                                    1 => 14.0,
                                    _ => 7.0,
                                };
                                v_flex()
                                    .flex_1()
                                    .h_full()
                                    .rounded(px(2.0))
                                    .bg(if i == 0 {
                                        accent.alpha(if selected { 0.24 } else { 0.14 })
                                    } else {
                                        pal.grid_line.alpha(0.85)
                                    })
                                    .p(px(1.2))
                                    .justify_start()
                                    .when(days <= 5 && i % 2 == 0, |col| {
                                        col.child(
                                            div()
                                                .mt(px(if i == 0 { 2.0 } else { 7.0 }))
                                                .w_full()
                                                .h(px(bar_h))
                                                .rounded(px(1.5))
                                                .bg(if i == 0 {
                                                    accent.alpha(0.55)
                                                } else {
                                                    Hsla::from(rgb(0x10B981)).alpha(0.45)
                                                }),
                                        )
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
    fn ob_month_tile(
        &self,
        selected: bool,
        label: &'static str,
        accent: Hsla,
        tile_surface: Hsla,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id("ob-view-month")
            .flex_1()
            .items_center()
            .gap(px(3.5))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(accent);
                this.set_view_mode(ViewMode::Month, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(40.0))
                    .p(px(2.0))
                    .rounded(px(10.5))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(7.0))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(4.5))
                            .gap(px(2.0))
                            .children((0..3usize).map(|r| {
                                h_flex().flex_1().gap(px(2.0)).children((0..4usize).map(|c| {
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .rounded(px(1.5))
                                        .bg(if r == 1 && c == 1 {
                                            accent.alpha(0.60)
                                        } else {
                                            pal.grid_line.alpha(0.95)
                                        })
                                }))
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
            .gap(px(3.5))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(accent);
                this.set_view_mode(ViewMode::Agenda, cx);
            }))
            .child(
                div()
                    .w_full()
                    .h(px(40.0))
                    .p(px(2.0))
                    .rounded(px(10.5))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(7.0))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(5.5))
                            .justify_center()
                            .gap(px(3.0))
                            .child(div().w_full().h(px(3.5)).rounded(px(2.0)).bg(accent.alpha(0.55)))
                            .child(div().w(px(44.0)).h(px(3.0)).rounded(px(2.0)).bg(pal.grid_line))
                            .child(div().w(px(34.0)).h(px(3.0)).rounded(px(2.0)).bg(pal.grid_line)),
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
    fn ob_demo_card(
        &self,
        card_idx: usize,
        title: &'static str,
        key_badge: &'static str,
        ripple_color: Hsla,
        dark: bool,
        card_surface: Hsla,
        tile_surface: Hsla,
        pal: Day0Palette,
        visual: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id(("ob-demo-card", card_idx))
            .flex_1()
            .p_3()
            .rounded(px(15.0))
            .bg(card_surface)
            .border_1()
            .border_color(if dark {
                gpui::white().alpha(0.11)
            } else {
                pal.border.alpha(0.85)
            })
            .hover(|s| s.border_color(ripple_color.alpha(0.55)))
            .shadow_lg()
            .gap_2p5()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim
                    .replay_card(card_idx, ripple_color);
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(88.0))
                    .rounded(px(10.0))
                    .bg(tile_surface)
                    .border_1()
                    .border_color(pal.grid_line)
                    .overflow_hidden()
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
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_primary)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.7))
                            .text_size(px(10.0))
                            .font_medium()
                            .text_color(pal.text_secondary)
                            .child(key_badge),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_onboarding_gestures(
        &self,
        elapsed: Option<f32>,
        time_s: f32,
        card_origins: [f32; 8],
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

        let t0 = if reduce { 1.8 } else { (time_s - card_origins[0]).max(0.0) };
        let t1 = if reduce { 2.5 } else { (time_s - card_origins[1]).max(0.0) };
        let t2 = if reduce { 2.1 } else { (time_s - card_origins[2]).max(0.0) };
        let t3 = if reduce { 2.2 } else { (time_s - card_origins[3]).max(0.0) };

        let amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Solid).bg;
        let emerald = pal.card_styled(CalendarColor::Mint, dark, CardStyle::Solid).bg;
        let lav = pal.card_styled(CalendarColor::Lavender, dark, CardStyle::Solid).bg;

        // 剧场 1：拖拉新建 + 液态时间胶囊
        let vis_drag = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_drag_create(bounds, t0, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        // 剧场 2：自然语言打字机 + 语义令牌芯片弹入 + 自动排程槽位
        let nl_cycle = (t1 % 4.0) / 4.0;
        let full_chars: Vec<char> = txt.ob_feat_nl_sample.chars().collect();
        let typed_count = if nl_cycle < 0.45 {
            ((nl_cycle / 0.45) * full_chars.len() as f32).ceil() as usize
        } else {
            full_chars.len()
        };
        let typed_str: String = full_chars.into_iter().take(typed_count).collect();
        let caret_on = !reduce && ((t1 * 3.2).sin() > 0.0) && nl_cycle < 0.62;
        let tok1_o = smoothstep(0.42, 0.52, nl_cycle);
        let tok2_o = smoothstep(0.50, 0.60, nl_cycle);
        let tok3_o = smoothstep(0.58, 0.68, nl_cycle);
        let chip_sky = pal.card_styled(CalendarColor::Sky, dark, CardStyle::Classic);
        let chip_amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Classic);
        let chip_mint = pal.card_styled(CalendarColor::Mint, dark, CardStyle::Classic);

        let vis_nl = v_flex()
            .w_full()
            .px_3()
            .gap_2()
            .items_center()
            .justify_center()
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.0))
                    .px_2()
                    .rounded(px(999.0))
                    .bg(pal.bg_window)
                    .border_1()
                    .border_color(accent.alpha(0.50))
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .w(px(17.0))
                            .h(px(17.0))
                            .rounded(px(999.0))
                            .bg(accent)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::CalendarPlus)
                                    .size(px(9.5))
                                    .text_color(gpui::white()),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_medium()
                                    .text_color(pal.text_primary)
                                    .truncate()
                                    .child(typed_str),
                            )
                            .when(caret_on, |r| {
                                r.child(
                                    div()
                                        .ml(px(1.0))
                                        .w(px(1.5))
                                        .h(px(11.0))
                                        .rounded(px(1.0))
                                        .bg(accent),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .relative()
                            .top(px((1.0 - tok1_o) * 6.0))
                            .opacity(tok1_o)
                            .px_2()
                            .h(px(19.0))
                            .rounded(px(6.0))
                            .bg(chip_sky.bg)
                            .flex()
                            .items_center()
                            .text_size(px(10.0))
                            .font_medium()
                            .text_color(chip_sky.title)
                            .child(txt.ob_feat_nl_tok_day),
                    )
                    .child(
                        div()
                            .relative()
                            .top(px((1.0 - tok2_o) * 6.0))
                            .opacity(tok2_o)
                            .px_2()
                            .h(px(19.0))
                            .rounded(px(6.0))
                            .bg(chip_amber.bg)
                            .flex()
                            .items_center()
                            .text_size(px(10.0))
                            .font_semibold()
                            .text_color(chip_amber.title)
                            .child("15:00"),
                    )
                    .child(
                        div()
                            .relative()
                            .top(px((1.0 - tok3_o) * 6.0))
                            .opacity(tok3_o)
                            .px_2()
                            .h(px(19.0))
                            .rounded(px(6.0))
                            .bg(chip_mint.bg)
                            .flex()
                            .items_center()
                            .text_size(px(10.0))
                            .font_medium()
                            .text_color(chip_mint.title)
                            .child(txt.ob_feat_nl_tok_place),
                    ),
            )
            .into_any_element();

        // 剧场 3：出行准备条 + 5 分钟边缘调时
        let vis_resize = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_prep_resize(bounds, t2, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        // 剧场 4：待办双向拖拽 + 聚光灯定位
        let vis_focus = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_todo_spotlight(bounds, t3, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        v_flex()
            .items_center()
            .gap_3p5()
            .child(
                v_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(38.0))
                            .h(px(38.0))
                            .rounded(px(10.0))
                            .shadow_md()
                            .child(img(APP_ICON_ASSET).w(px(38.0)).h(px(38.0))),
                    )
                    .child(
                        div()
                            .text_size(px(21.0))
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
                    .w(px(580.0))
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(self.ob_demo_card(
                                0,
                                txt.ob_feat_drag,
                                txt.ob_feat_drag_key,
                                amber,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_drag,
                                cx,
                            ))
                            .child(self.ob_demo_card(
                                1,
                                txt.ob_feat_nl,
                                "Ctrl+K",
                                accent,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_nl,
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(self.ob_demo_card(
                                2,
                                txt.ob_feat_resize,
                                txt.ob_feat_resize_key,
                                emerald,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_resize,
                                cx,
                            ))
                            .child(self.ob_demo_card(
                                3,
                                txt.ob_feat_focus,
                                txt.ob_feat_focus_key,
                                lav,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_focus,
                                cx,
                            )),
                    ),
            )
            .child(self.render_onboarding_nav(
                2,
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
    fn render_onboarding_workflow(
        &self,
        elapsed: Option<f32>,
        time_s: f32,
        card_origins: [f32; 8],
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

        let t4 = if reduce { 1.4 } else { (time_s - card_origins[4]).max(0.0) };
        let t5 = if reduce { 2.2 } else { (time_s - card_origins[5]).max(0.0) };
        let t6 = if reduce { 1.6 } else { (time_s - card_origins[6]).max(0.0) };
        let t7 = if reduce { 2.0 } else { (time_s - card_origins[7]).max(0.0) };

        let sky = pal.card_styled(CalendarColor::Sky, dark, CardStyle::Solid).bg;
        let amber = pal.card_styled(CalendarColor::Amber, dark, CardStyle::Solid).bg;
        let mint = pal.card_styled(CalendarColor::Mint, dark, CardStyle::Solid).bg;

        let vis_glide = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_conveyor_zoom(bounds, t4, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        let vis_month = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_month_weather(bounds, t5, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        let vis_sync = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_sync_backup(bounds, t6, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        let vis_compare = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_demo_focus_compare(bounds, t7, dark, pal, window);
            },
        )
        .size_full()
        .into_any_element();

        v_flex()
            .items_center()
            .gap_3p5()
            .child(
                v_flex()
                    .relative()
                    .top(px(h_y))
                    .opacity(h_o)
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(38.0))
                            .h(px(38.0))
                            .rounded(px(10.0))
                            .shadow_md()
                            .child(img(APP_ICON_ASSET).w(px(38.0)).h(px(38.0))),
                    )
                    .child(
                        div()
                            .text_size(px(21.0))
                            .font_bold()
                            .text_color(pal.text_primary)
                            .child(txt.ob_workflow_title),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .top(px(g_y))
                    .opacity(g_o)
                    .w(px(580.0))
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(self.ob_demo_card(
                                4,
                                txt.ob_feat_glide,
                                txt.ob_feat_glide_key,
                                sky,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_glide,
                                cx,
                            ))
                            .child(self.ob_demo_card(
                                5,
                                txt.ob_feat_month,
                                txt.ob_feat_month_key,
                                amber,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_month,
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(self.ob_demo_card(
                                6,
                                txt.ob_feat_sync,
                                txt.ob_feat_sync_key,
                                mint,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_sync,
                                cx,
                            ))
                            .child(self.ob_demo_card(
                                7,
                                txt.ob_feat_compare,
                                txt.ob_feat_compare_key,
                                accent,
                                dark,
                                card_surface,
                                tile_surface,
                                pal,
                                vis_compare,
                                cx,
                            )),
                    ),
            )
            .child(self.render_onboarding_nav(
                3,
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
        let is_last = step + 1 >= ONBOARDING_STEP_COUNT;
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
                    .border_color(pal.border.alpha(0.85))
                    .shadow_sm()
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
                        if !is_last {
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

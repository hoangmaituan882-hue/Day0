use std::f32::consts::PI;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, Pixels, StatefulInteractiveElement, Styled, Window, canvas, div,
    img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, rgb,
};
use gpui_component::{Icon, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{AppLang, AppPrefs, CalendarColor, CardStyle, ViewMode};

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

/// 斜视 3D 实时预览背景的连续插值动画状态（随外观/卡片/视图/语言选择丝滑变形，仅在引导开启时运行）。
#[derive(Clone, Debug)]
pub struct OnboardingPreviewAnim {
    pub dark_t: f32,
    pub solid_t: f32,
    pub agenda_t: f32,
    pub col_w_t: f32,
    pub zoom_t: f32,
    pub backdrop_vis: f32,
    pub last_tick: Option<Instant>,
    pub ripple_at: Option<Instant>,
    pub ripple_color: Hsla,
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
            agenda_t: if prefs.view_mode == ViewMode::Agenda {
                1.0
            } else {
                0.0
            },
            col_w_t: target_col_width_for_days(prefs.days_count),
            zoom_t: target_zoom_for_view(prefs.view_mode, prefs.days_count),
            backdrop_vis: 0.34,
            last_tick: None,
            ripple_at: None,
            ripple_color: Hsla::from(rgb(0xF97316)),
        }
    }

    pub fn trigger_ripple(&mut self, color: Hsla) {
        self.ripple_at = Some(Instant::now());
        self.ripple_color = color;
    }

    pub fn sync_from_prefs(&mut self, prefs: &AppPrefs, step: u8, reduce: bool) -> f32 {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.035))
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);

        let target_dark = if prefs.dark_mode { 1.0_f32 } else { 0.0_f32 };
        let target_solid = if prefs.card_style == CardStyle::Solid {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_agenda = if prefs.view_mode == ViewMode::Agenda {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_col_w = target_col_width_for_days(prefs.days_count);
        let target_zoom = target_zoom_for_view(prefs.view_mode, prefs.days_count);
        let target_vis = match step {
            0 => 0.40_f32, // 欢迎页：传送门破开后边缘柔和浮现斜视日历氛围，焦点留在中心图标
            1 => 1.00_f32, // 定制外观与视图页：斜视实时预览完整绽放，所选即所见
            _ => 0.62_f32, // 核心手势页：柔和退至背景氛围层，衬托 2×2 手势卡
        };

        if reduce {
            self.dark_t = target_dark;
            self.solid_t = target_solid;
            self.agenda_t = target_agenda;
            self.col_w_t = target_col_w;
            self.zoom_t = target_zoom;
            self.backdrop_vis = target_vis;
        } else {
            let k_fast = 1.0 - (-9.5 * dt).exp();
            let k_med = 1.0 - (-7.0 * dt).exp();
            self.dark_t += (target_dark - self.dark_t) * k_fast;
            self.solid_t += (target_solid - self.solid_t) * k_fast;
            self.agenda_t += (target_agenda - self.agenda_t) * k_med;
            self.col_w_t += (target_col_w - self.col_w_t) * k_med;
            self.zoom_t += (target_zoom - self.zoom_t) * k_med;
            self.backdrop_vis += (target_vis - self.backdrop_vis) * k_med;

            if (self.dark_t - target_dark).abs() < 0.002 {
                self.dark_t = target_dark;
            }
            if (self.solid_t - target_solid).abs() < 0.002 {
                self.solid_t = target_solid;
            }
            if (self.agenda_t - target_agenda).abs() < 0.002 {
                self.agenda_t = target_agenda;
            }
            if (self.col_w_t - target_col_w).abs() < 0.08 {
                self.col_w_t = target_col_w;
            }
            if (self.zoom_t - target_zoom).abs() < 0.001 {
                self.zoom_t = target_zoom;
            }
            if (self.backdrop_vis - target_vis).abs() < 0.002 {
                self.backdrop_vis = target_vis;
            }
        }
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
    if view == ViewMode::Agenda {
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

/// 2.5D 斜视透视相机（参考图 3：约 -11° 倾斜 + 20° 景深仰角 + 微呼吸浮动，营造 Apple 级空间立体纵深）。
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

/// 在斜视透视平面上绘制柔焦移轴卡片（三层光学散景羽化 + 精致柔和边线 + 本体，复刻图 3 朦胧焦外质感）。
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
    // 1. 三层光学移轴散景羽化（越远离中段焦平面，散景晕开半径越大，柔和朦胧感极自然）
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
    // 2. Classic 精致微描边底衬（焦点中段呈现细腻边界，散焦处随 blur_factor 自然隐去）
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
    // 3. 卡片本体
    let body_a = bg.a * alpha_mul * (0.94 - blur_factor * 0.22);
    paint_oblique_rrect(window, cam, u0, v0, u1, v1, r, bg.alpha(body_a));

    // 4. Classic 柔和样式左侧 3px 圆角彩条（切到 Solid 时丝滑淡隐）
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

    // 5. Solid 色块样式左上角极简小图标微粒（切到 Solid 时柔和浮现）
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

    // 6. 标题骨架条与次级时间骨架条（抽象高辨识排版，绝不与前景文字产生阅读冲突）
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
        // Classic 顶部细时刻条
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
        // 较高卡片的第二条柔光次行骨架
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

/// 静态样本卡片原型（6 色柔和交替，覆盖不同时长与重叠分列，形成丰富真实的日历织锦）。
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
    // 左侧视觉焦点列（最易被用户从卡片两侧欣赏）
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
    // 右侧视觉焦点列（丰富的色彩韵律与分列卡片）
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
/// - 随主题（浅/深）、卡片样式（柔和/色块）、可见天数（列宽+景深微缩）与视图（网格↔议程）实时平滑变形；
/// - 真实对称移轴景深散焦 + 顶底柔和雾化 + 中央紧贴浮窗的羽化雾垫，画面丰富灵动且与定制窗口 0 信息冲突。
#[allow(clippy::too_many_arguments)]
fn paint_oblique_live_backdrop(
    bounds: Bounds<Pixels>,
    time_s: f32,
    dark_t: f32,
    solid_t: f32,
    agenda_t: f32,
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

    let pal_light = Day0Palette::for_mode(false);
    let pal_dark = Day0Palette::for_mode(true);
    let bg_base = lerp_hsla(pal_light.bg_window, pal_dark.bg_window, dark_t);
    let grid_line = lerp_hsla(pal_light.grid_line, pal_dark.grid_line, dark_t);
    let now_red = lerp_hsla(pal_light.now_red, pal_dark.now_red, dark_t);
    let today_orange = lerp_hsla(pal_light.today_badge_bg, pal_dark.today_badge_bg, dark_t);
    let pill_muted = lerp_hsla(pal_light.bg_pill, pal_dark.bg_pill, dark_t);

    // 1. 柔和空气氛围底光（浅色呈现晴空暖晨感，深色呈现静谧靛蓝暖琥珀星夜感）
    let ambient_a = lerp_f32(0.06, 0.11, dark_t) * vis;
    let ambient_grad = linear_gradient(
        125.0,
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
    let cycle_h = 9.0 * hour_h; // 9 小时无缝循环高度（666px）
    let scroll_v = (time_s * 14.5) % cycle_h;
    let drift_u = (time_s * 0.28).sin() * 20.0;
    // 切换外观/卡片/视图时的斜向波浪（沿对角线从左上掠向右下，令背景卡片如丝绸般顺次响应！）
    let morph_wave_diag = ripple.map(|(rt, _)| -560.0 + rt * 1160.0);

    // 2. 网格模式层（随 agenda_t 0→1 柔和淡出）
    let grid_vis = (1.0 - agenda_t) * vis;
    if grid_vis > 0.01 {
        let half_cols = 5i32;
        let span_u = (half_cols as f32 + 0.5) * col_w;
        let span_v = 700.0_f32;

        // 2a. 斜视垂直列分割线
        let line_col = grid_line.alpha(lerp_f32(0.85, 0.65, dark_t) * grid_vis);
        for c in -half_cols..=half_cols {
            let u = c as f32 * col_w - col_w * 0.5 + drift_u;
            paint_oblique_rrect(window, &cam, u - 0.6, -span_v, u + 0.6, span_v, 0.0, line_col);
        }

        // 2b. 斜视整点横线（无缝向上流动）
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

        // 2c. 多列流动日程卡片（支持 Classic ↔ Solid 与 Light ↔ Dark 四角双线性实时插值）
        let shimmer_wave = ((time_s * 0.52).sin() * 0.5 + 0.5) * 1040.0 - 520.0;
        for rep in -1..=1i32 {
            let rep_off = rep as f32 * cycle_h - scroll_v - cycle_h * 0.5;
            for (idx, sb) in SAMPLE_BLOCKS.iter().enumerate() {
                let mut v0 = sb.start_h * hour_h + rep_off + 2.0;
                let mut dur_px = sb.dur_h * hour_h - 4.5;
                // 两侧焦点列的精选呼吸卡片模拟实时拖拽伸缩，并附着液态时间胶囊与右下时长微胶囊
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

                // 计算投影屏幕位置以施加真实的对称移轴景深朦胧感（焦平面横穿中段，上下与四角自然散焦）
                let (psx, psy, persp) = cam.project((u0 + u1) * 0.5, (v0 + v1) * 0.5);
                if psx < ox - 180.0 || psx > ox + w + 180.0 || psy < oy - 160.0 || psy > oy + h + 160.0 {
                    continue;
                }
                let edge_dist = (((psx - cx) / (w * 0.52)).hypot((psy - cy) / (h * 0.55))).clamp(0.0, 1.4);
                let blur_factor =
                    ((persp - 1.0).abs() * 3.1 + (edge_dist - 0.56).max(0.0) * 0.48).clamp(0.08, 1.0);

                // 斜向流光呼吸波 + 点击选项时的丝绸级联浮起波
                let diag_pos = (u0 + v0) * 0.65;
                let wave_boost = (1.0 - ((diag_pos - shimmer_wave).abs() / 220.0).clamp(0.0, 1.0)) * 0.10;
                let morph_lift = morph_wave_diag
                    .map(|mw| {
                        let d = ((diag_pos - mw).abs() / 170.0).clamp(0.0, 1.0);
                        (1.0 - d) * (1.0 - d)
                    })
                    .unwrap_or(0.0);
                let alpha_mul =
                    ((0.86 - blur_factor * 0.24) + wave_boost + morph_lift * 0.10).clamp(0.22, 0.96)
                        * grid_vis;

                // 四角双线性插值色板（Light/Dark × Classic/Solid），切换瞬间丝滑渐变无跳变
                let lc = pal_light.card_styled(sb.color, false, CardStyle::Classic);
                let ls = pal_light.card_styled(sb.color, false, CardStyle::Solid);
                let dc = pal_dark.card_styled(sb.color, true, CardStyle::Classic);
                let ds = pal_dark.card_styled(sb.color, true, CardStyle::Solid);
                let bg_c = lerp_hsla(lerp_hsla(lc.bg, ls.bg, solid_t), lerp_hsla(dc.bg, ds.bg, solid_t), dark_t);
                let bar_c = lerp_hsla(lerp_hsla(lc.bar, ls.bar, solid_t), lerp_hsla(dc.bar, ds.bar, solid_t), dark_t);
                let border_c = lerp_hsla(lerp_hsla(lc.border, ls.border, solid_t), lerp_hsla(dc.border, ds.border, solid_t), dark_t);
                let title_c = lerp_hsla(lerp_hsla(lc.title, ls.title, solid_t), lerp_hsla(dc.title, ds.title, solid_t), dark_t);
                let meta_c = lerp_hsla(lerp_hsla(lc.meta, ls.meta, solid_t), lerp_hsla(dc.meta, ds.meta, solid_t), dark_t);

                // 微漂浮错位 + 切选项时的轻微上浮回弹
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
                    solid_t,
                    blur_factor,
                    alpha_mul,
                    sb.dur_h >= 1.5,
                    idx,
                );

                // 呼吸卡片左侧附着 Day0 招牌液态时间胶囊 + 右下角极简时长微胶囊
                if sb.breathing && (u1 - u0) > 64.0 {
                    let pill_v = v1 + micro_float - 10.0;
                    let pill_col = lerp_hsla(bar_c, bg_c, solid_t);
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

        // 2d. 流动的鲜红当前时刻线、光晕圆点与呼吸红胶囊（穿梭于斜视网格之间）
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
        let mut dot = PathBuilder::fill();
        append_ellipse(&mut dot, dot_sx, dot_sy, 4.2 * dot_p, 4.2 * dot_p, 20);
        if let Ok(p) = dot.build() {
            window.paint_path(p, now_red.alpha(0.88 * grid_vis));
        }

        // 2e. 顶部斜视浮动列头日期胶囊带（切换 1/3/5/7 天时随列宽丝滑舒展/聚拢！）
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

    // 3. 议程流模式层（切换到「议程」时，斜视预览平滑变形为三列斜向日程流卡片！）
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
                    let v0 = idx as f32 * step_v + rep as f32 * agenda_cycle - ag_scroll - agenda_cycle * 0.5;
                    let v1 = v0 + row_h;
                    if v1 < -620.0 || v0 > 620.0 {
                        continue;
                    }
                    let u0 = lane_cx - 165.0;
                    let u1 = lane_cx + 165.0;
                    let color = CalendarColor::ALL[(idx + (lane + 2) as usize) % CalendarColor::ALL.len()];
                    let lc = pal_light.card_styled(color, false, CardStyle::Classic);
                    let ls = pal_light.card_styled(color, false, CardStyle::Solid);
                    let dc = pal_dark.card_styled(color, true, CardStyle::Classic);
                    let ds = pal_dark.card_styled(color, true, CardStyle::Solid);
                    let bg_c = lerp_hsla(lerp_hsla(lc.bg, ls.bg, solid_t), lerp_hsla(dc.bg, ds.bg, solid_t), dark_t);
                    let bar_c = lerp_hsla(lerp_hsla(lc.bar, ls.bar, solid_t), lerp_hsla(dc.bar, ds.bar, solid_t), dark_t);
                    let border_c = lerp_hsla(lerp_hsla(lc.border, ls.border, solid_t), lerp_hsla(dc.border, ds.border, solid_t), dark_t);
                    let title_c = lerp_hsla(lerp_hsla(lc.title, ls.title, solid_t), lerp_hsla(dc.title, ds.title, solid_t), dark_t);
                    let meta_c = lerp_hsla(lerp_hsla(lc.meta, ls.meta, solid_t), lerp_hsla(dc.meta, ds.meta, solid_t), dark_t);

                    let (psx, psy, persp) = cam.project(lane_cx, (v0 + v1) * 0.5);
                    if psx < ox - 200.0 || psx > ox + w + 200.0 || psy < oy - 160.0 || psy > oy + h + 160.0 {
                        continue;
                    }
                    let edge_dist = (((psx - cx) / (w * 0.52)).hypot((psy - cy) / (h * 0.55))).clamp(0.0, 1.4);
                    let blur_factor =
                        ((persp - 1.0).abs() * 3.1 + (edge_dist - 0.56).max(0.0) * 0.48).clamp(0.08, 1.0);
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
                        solid_t,
                        blur_factor,
                        alpha_mul,
                        false,
                        idx + 7,
                    );
                    // 右侧极简时长胶囊骨架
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

    // 4. 切换选项时的温柔扩散涟漪（点击主题/卡片/视图/语言时从中央向外柔波扩散）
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

    // 5. 移轴光学柔雾 + 顶底景深淡雾 + 紧贴中央定制台的羽化垫（两侧预览鲜活通透，前景定制窗 0 冲突！）
    // 5a. 全屏轻盈柔光空气雾（给整个斜视画面统一蒙上一层清透朦胧胶片感，不发灰不死白）
    let mut veil = PathBuilder::fill();
    veil.move_to(point(px(ox), px(oy)));
    veil.line_to(point(px(ox + w), px(oy)));
    veil.line_to(point(px(ox + w), px(oy + h)));
    veil.line_to(point(px(ox), px(oy + h)));
    veil.close();
    if let Ok(p) = veil.build() {
        window.paint_path(p, bg_base.alpha(lerp_f32(0.16, 0.12, dark_t) * vis));
    }

    // 5b. 顶部远景淡雾渐变（复刻图 3 上缘朦胧景深 + 保证顶栏 Day0 标志、进度点与「跳过」绝对清晰）
    let mut top_mist = PathBuilder::fill();
    top_mist.move_to(point(px(ox), px(oy)));
    top_mist.line_to(point(px(ox + w), px(oy)));
    top_mist.line_to(point(px(ox + w), px(oy + 136.0)));
    top_mist.line_to(point(px(ox), px(oy + 136.0)));
    top_mist.close();
    let top_grad = linear_gradient(
        180.0,
        linear_color_stop(bg_base.alpha(0.90 * vis), 0.0),
        linear_color_stop(bg_base.alpha(0.0), 1.0),
    );
    if let Ok(p) = top_mist.build() {
        window.paint_path(p, top_grad);
    }

    // 5c. 底部近景散焦淡雾渐变（复刻图 3 底缘柔焦虚化感，收束画面纵深）
    let bot_h = 118.0_f32;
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

    // 5d. 精准贴合中央定制台（560×440）的 4 层同心柔雾羽化垫：
    // 保证标题、定制卡片和底部按钮后方纯净无干扰，同时彻底释放左右两侧广阔的斜视实时画布！
    let stage_cy = cy - 4.0;
    let mist_layers: [(f32, f32, f32); 4] = [
        (390.0, 315.0, 0.16),
        (345.0, 278.0, 0.24),
        (305.0, 244.0, 0.34),
        (268.0, 212.0, 0.44),
    ];
    for (rx, ry, a) in mist_layers {
        let mut el = PathBuilder::fill();
        append_ellipse(&mut el, cx, stage_cy, rx, ry, 52);
        if let Ok(p) = el.build() {
            window.paint_path(p, bg_base.alpha(a * vis));
        }
    }
}

/// 向 `PathBuilder` 追加一条连续曲率 macOS 超椭圆（`n = 5.0`）闭合轮廓。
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

/// 追加椭圆轮廓（用于开场剪影中心 `0` 与柔光雾垫）。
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

/// 绘制全屏 macOS 落日极光幕布与中心扩张 Day0 超椭圆传送门（精确对齐下方彩色图标中心）。
fn paint_intro_curtain(bounds: Bounds<Pixels>, intro_t: f32, window: &mut Window) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width).max(300.0);
    let h = f32::from(bounds.size.height).max(300.0);
    let cx = ox + w * 0.5;
    // 对齐 Step 0 居中舞台内 `96×96` 主图标的实际光学圆心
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

    // 白色雕塑感 Day0 剪影（弹入后随传送门破开丝滑交接给下方真彩色图标）
    let emblem_in = (intro_t / 0.42).clamp(0.0, 1.0);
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
        let clamped = step.min(2);
        if self.onboarding_step != clamped {
            self.onboarding_step = clamped;
            self.onboarding_step_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// 完成或跳过新手引导：持久化标记并触发柔和淡出收尾进入主日历（关闭后零动画帧消耗）。
    pub(crate) fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.has_completed_onboarding {
            self.prefs.has_completed_onboarding = true;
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

    /// 渲染全屏开场动画 + 斜视 3D 实时流动预览背景 + 三步交互式 macOS 新手引导浮层。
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
        let step = self.onboarding_step;

        // 退场过渡检查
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

        let _dt = self
            .onboarding_preview_anim
            .sync_from_prefs(&self.prefs, step, reduce);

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

        // 引导展开期间且未开启减弱动效：驱动斜视背景 60fps 持续丝滑流动与选项变形（关闭引导即 0% CPU）
        if !reduce {
            window.request_animation_frame();
        } else if step_elapsed.is_some_and(|e| e < STEP_ANIM_SECS) {
            window.request_animation_frame();
        }

        let time_s = if reduce {
            3.2
        } else {
            self.onboarding_started_at
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(0.0)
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

        let bg_dark_t = self.onboarding_preview_anim.dark_t;
        let bg_solid_t = self.onboarding_preview_anim.solid_t;
        let bg_agenda_t = self.onboarding_preview_anim.agenda_t;
        let bg_col_w = self.onboarding_preview_anim.col_w_t;
        let bg_zoom = self.onboarding_preview_anim.zoom_t;
        let bg_vis = self.onboarding_preview_anim.backdrop_vis;

        let overlay_opacity = 1.0 - smoothstep(0.0, 1.0, close_t);
        let close_shift_y = -smoothstep(0.0, 1.0, close_t) * 14.0;

        // 磨砂感浮窗表面（与柔和斜视背景形成清晰的前后景层级，信息零干扰）
        let card_surface = if dark {
            Hsla::from(rgb(0x1B1D24)).alpha(0.94)
        } else {
            gpui::white().alpha(0.93)
        };
        let tile_surface = if dark {
            Hsla::from(rgb(0x252832))
        } else {
            Hsla::from(rgb(0xF6F7F9))
        };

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

        let smooth_window_bg = lerp_hsla(
            Day0Palette::for_mode(false).bg_window,
            Day0Palette::for_mode(true).bg_window,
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
                // 0. 底层：斜视 3D 实时流动朦胧预览背景（随定制选项丝滑变色/换卡风/切列数/切议程！）
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            paint_oblique_live_backdrop(
                                bounds,
                                time_s,
                                bg_dark_t,
                                bg_solid_t,
                                bg_agenda_t,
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
                // 1. 顶栏复用原生 TitleBar（保留窗口拖拽与系统按钮热区）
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
                        .pb(px(28.0))
                        .child(step_body),
                )
                // 3. 顶层开场极光幕布 + 扩张超椭圆传送门（展开完毕零绘制开销）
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
        let icon_y = (1.0 - reveal) * 6.0;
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
            // 顶部双层贴纸徽章（迷你 Day0 图标 + 贴边分离环调色板徽标）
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
                                    .ml(px(-10.0))
                                    .mt(px(4.0))
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(10.5))
                                    .border_2()
                                    .border_color(pal.bg_window)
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
                                            .size(px(16.5))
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
            // 悬浮磨砂质感 macOS 定制卡片（高对比清澈留白 + 顶部内缩 1px 玻璃高光，背景斜视流动画随点击实时联动！）
            .child(
                v_flex()
                    .relative()
                    .top(px(b_y))
                    .opacity(b_o)
                    .w(px(560.0))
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
                    .gap_3p5()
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
                    // Row 1: 主题外观（浅色/深色） + 卡片样式（柔和/色块）
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_4()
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
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h(px(88.0))
                                    .mt(px(4.0))
                                    .bg(pal.grid_line),
                            )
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
                    // Row 2: 可见天数真实列数线框（1 / 3 / 5 / 7 天） + 议程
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
                                                .when(!active, |el| {
                                                    el.hover(|s| {
                                                        s.border_color(accent.alpha(0.45))
                                                    })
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
            .gap(px(5.0))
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
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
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
                this.onboarding_preview_anim.trigger_ripple(if solid {
                    Hsla::from(rgb(0xF5B73B))
                } else {
                    Hsla::from(rgb(0x10B981))
                });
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
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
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
                                    .px(px(5.0))
                                    .items_center()
                                    .gap(px(4.5))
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
                                            .w(px(48.0))
                                            .h(px(4.5))
                                            .rounded(px(99.0))
                                            .bg(c1.title.alpha(0.82)),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w(px(86.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .bg(c2.bg)
                                    .px(px(5.0))
                                    .items_center()
                                    .gap(px(4.5))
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
                                            .w(px(36.0))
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
        // 真实还原 1 / 3 / 5 / 7 列线框密度，避免 5 天与 7 天视觉雷同
        let col_gap = if days >= 7 { 1.5 } else { 2.5 };
        v_flex()
            .id(("ob-days", days))
            .flex_1()
            .items_center()
            .gap(px(4.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(accent);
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
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
                    })
                    .child(
                        h_flex()
                            .size_full()
                            .rounded(px(7.5))
                            .bg(tile_surface)
                            .border_1()
                            .border_color(pal.border.alpha(0.65))
                            .p(px(5.0))
                            .gap(px(col_gap))
                            .children((0..days).map(|i| {
                                let bar_h = match (i + days) % 3 {
                                    0 => 11.0,
                                    1 => 15.0,
                                    _ => 8.0,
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
                                    .p(px(1.5))
                                    .justify_start()
                                    .when(days <= 5 && i % 2 == 0, |col| {
                                        col.child(
                                            div()
                                                .mt(px(if i == 0 { 2.0 } else { 8.0 }))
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.onboarding_preview_anim.trigger_ripple(accent);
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
                    .when(!selected, |el| {
                        el.hover(|s| s.border_color(accent.alpha(0.42)))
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
                            .child(div().w_full().h(px(4.0)).rounded(px(2.0)).bg(accent.alpha(0.55)))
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
                .border_color(if dark {
                    gpui::white().alpha(0.11)
                } else {
                    pal.border.alpha(0.85)
                })
                .shadow_lg()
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
                h_flex().w_full().justify_center().child(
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
                    .w(px(560.0))
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(feature_card(
                                txt.ob_feat_drag,
                                txt.ob_feat_drag_key,
                                vis_drag,
                            ))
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

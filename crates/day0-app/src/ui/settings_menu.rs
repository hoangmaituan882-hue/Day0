use std::f32::consts::{FRAC_PI_4, PI};

use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, Pixels, StatefulInteractiveElement, Styled, Window, canvas, div, point,
    prelude::FluentBuilder, px, rgb,
};
use gpui_base::spring;
use gpui_component::{Icon, StyledExt, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::AppLang;

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::glass::{
    glass_capsule_shadows, glass_panel_shadows, render_glass_ambient_layer, render_glass_top_rim,
};
use crate::ui::i18n::UiText;
use crate::ui::motion::{
    GLOBE_SPIN_SECS, LAND_AWAY, LAND_STAY, LAND_WAIT, SPRING_CONTROL, SPRING_OVER, SPRING_REEL,
    card_nudge_y, chance, glide, row_wave_y, smoothstep,
};

const MENU_W: f32 = 248.0;
const LAND_H: f32 = 124.0;
const REEL_ROW_H: f32 = 32.0;
const REEL_PAD: f32 = 4.0;
const REEL_COLLAPSED_W: f32 = 104.0;
const REEL_EXPANDED_W: f32 = 152.0;

pub(crate) const DENSITY_PRESETS: [f32; 3] = [46.0, 62.0, 82.0];

/// 绘制一根任意角度的圆头抗锯齿细线段（胶囊多边形，在任何 DPI 与角度下都保持平滑圆头）。
fn paint_round_segment(
    window: &mut Window,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    thickness: f32,
    color: Hsla,
) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let r = thickness * 0.5;
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let base_angle = dy.atan2(dx);

    let mut b = PathBuilder::fill();
    // 右端半圆 (base_angle - PI/2 -> base_angle + PI/2)
    let cap_steps = 6;
    for i in 0..=cap_steps {
        let a = base_angle - PI * 0.5 + (i as f32 / cap_steps as f32) * PI;
        let pt = point(px(x2 + a.cos() * r), px(y2 + a.sin() * r));
        if i == 0 {
            b.move_to(pt);
        } else {
            b.line_to(pt);
        }
    }
    // 左端半圆 (base_angle + PI/2 -> base_angle + 3*PI/2)
    for i in 0..=cap_steps {
        let a = base_angle + PI * 0.5 + (i as f32 / cap_steps as f32) * PI;
        let pt = point(px(x1 + a.cos() * r), px(y1 + a.sin() * r));
        b.line_to(pt);
    }
    let _ = (nx, ny);
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 绘制填充椭圆（用于樱花花瓣、孔明灯柔光等纯矢量微元素）。
fn paint_rotated_ellipse(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    angle: f32,
    color: Hsla,
) {
    let ca = angle.cos();
    let sa = angle.sin();
    let steps = 10;
    let mut b = PathBuilder::fill();
    for i in 0..steps {
        let theta = (i as f32 / steps as f32) * PI * 2.0;
        let lx = theta.cos() * rx;
        let ly = theta.sin() * ry;
        let x = cx + lx * ca - ly * sa;
        let y = cy + lx * sa + ly * ca;
        let pt = point(px(x), px(y));
        if i == 0 {
            b.move_to(pt);
        } else {
            b.line_to(pt);
        }
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 计算顶栏 `=` 两条线在语言切换波浪到达时的轻微收缩（对应 `MOVES.line`）。
fn trigger_line_scale(elapsed: Option<f32>, line_idx: usize, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let Some(t) = elapsed else { return 1.0 };
    let delay = 0.420 + line_idx as f32 * 0.090;
    let dur = 0.640;
    let local = t - delay;
    if local <= 0.0 || local >= dur {
        return 1.0;
    }
    let u = local / dur;
    if u < 0.40 {
        1.0 - 0.55 * smoothstep(0.0, 0.40, u)
    } else {
        0.45 + 0.55 * smoothstep(0.40, 1.0, u)
    }
}

/// 计算 3D 小地球仪在 1.5s 内的 360° 自转角度（严格复用 `icons.tsx` 缓动公式）。
fn globe_turn_deg(elapsed: Option<f32>, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    let Some(t_sec) = elapsed else { return 0.0 };
    if t_sec <= 0.0 || t_sec >= GLOBE_SPIN_SECS {
        return 0.0;
    }
    let t = (t_sec / GLOBE_SPIN_SECS).clamp(0.0, 1.0);
    let ease = if t < 0.3 {
        (t * t) / 0.51
    } else {
        1.0 - (1.0 - t).powi(3) * (1.0 - 0.09 / 0.51) / 0.343
    };
    360.0 * ease
}

/// 绘制纯矢量 3D 经线自转小地球仪（源自 `icons.tsx` `Globe` 与 `meridian` 公式）。
fn paint_globe(bounds: Bounds<Pixels>, turn_deg: f32, color: Hsla, window: &mut Window) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let cx = ox + w * 0.5;
    let cy = oy + h * 0.5;
    let r = (w.min(h) * 0.5 - 1.1).max(3.5);

    // 外圆轮廓
    let mut ring = PathBuilder::stroke(px(1.25));
    let segs = 28;
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * PI * 2.0;
        let pt = point(px(cx + a.cos() * r), px(cy + a.sin() * r));
        if i == 0 {
            ring.move_to(pt);
        } else {
            ring.line_to(pt);
        }
    }
    if let Ok(path) = ring.build() {
        window.paint_path(path, color);
    }

    // 赤道线
    let mut eq = PathBuilder::stroke(px(1.15));
    eq.move_to(point(px(cx - r), px(cy)));
    eq.line_to(point(px(cx + r), px(cy)));
    if let Ok(path) = eq.build() {
        window.paint_path(path, color);
    }

    // 4 条 3D 经线：正面 100% 不透明，背面 28% 透明透出
    for &lon in &[25.0_f32, -25.0, 155.0, 205.0] {
        let angle = (lon + turn_deg).to_radians();
        let x_scale = angle.sin();
        let near = angle.cos() > 0.0;
        let line_color = if near { color } else { color.alpha(0.28) };
        let mut m = PathBuilder::stroke(px(1.15));
        let steps = 16;
        for s in 0..=steps {
            // 从北极 (-PI/2) 到南极 (+PI/2)
            let phi = -PI * 0.5 + (s as f32 / steps as f32) * PI;
            let px_x = cx + phi.cos() * x_scale * r;
            let px_y = cy + phi.sin() * r;
            let pt = point(px(px_x), px(px_y));
            if s == 0 {
                m.move_to(pt);
            } else {
                m.line_to(pt);
            }
        }
        if let Ok(path) = m.build() {
            window.paint_path(path, line_color);
        }
    }
}

/// 方案 B：纯 Rust GPUI 矢量极简剪影彩蛋（零外部图片，按 `land.tsx` 节奏 1.8s 浮现后优雅退回分割线下）。
fn paint_country_silhouette(
    bounds: Bounds<Pixels>,
    lang: AppLang,
    elapsed: f32,
    dark: bool,
    window: &mut Window,
) {
    let since = elapsed - LAND_WAIT;
    if since < 0.0 {
        return;
    }
    let leaving = if since > LAND_STAY {
        since - LAND_STAY
    } else {
        -1.0
    };
    if leaving >= LAND_AWAY {
        return;
    }

    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let base_y = oy + h;

    let part_out = |late: f32| -> f32 {
        if leaving < 0.0 {
            0.0
        } else {
            smoothstep(0.0, 0.44, leaving - (0.16 - late).max(0.0) * 0.7).powf(1.2)
        }
    };
    let rise_offset = |late: f32| -> (f32, f32) {
        let t = since - late;
        let out = part_out(late);
        let down = ((1.0 - glide(t)) + out) * h * 1.02;
        let alpha = smoothstep(0.0, 0.38, t) * (1.0 - out);
        (down, alpha)
    };

    match lang {
        AppLang::Ja => {
            // 1. 富士山剪影 + 顶峰雪帽（右半区构图，给左侧菜单字留白）
            let (fuji_dy, fuji_a) = rise_offset(0.0);
            if fuji_a > 0.01 {
                let fuji_col: Hsla = if dark {
                    rgb(0x889ec4).into()
                } else {
                    rgb(0x6e85aa).into()
                };
                let snow_col: Hsla = if dark {
                    rgb(0xf1f5f9).into()
                } else {
                    rgb(0xffffff).into()
                };
                let mut m = PathBuilder::fill();
                m.move_to(point(px(ox + w * 0.42), px(base_y + fuji_dy)));
                m.curve_to(
                    point(px(ox + w * 0.71), px(oy + 30.0 + fuji_dy)),
                    point(px(ox + w * 0.62), px(oy + 88.0 + fuji_dy)),
                );
                m.line_to(point(px(ox + w * 0.77), px(oy + 30.0 + fuji_dy)));
                m.curve_to(
                    point(px(ox + w * 1.06), px(base_y + fuji_dy)),
                    point(px(ox + w * 0.86), px(oy + 88.0 + fuji_dy)),
                );
                m.close();
                if let Ok(path) = m.build() {
                    window.paint_path(path, fuji_col.alpha((if dark { 0.34 } else { 0.25 }) * fuji_a));
                }

                // 雪帽锯齿
                let mut snow = PathBuilder::fill();
                snow.move_to(point(px(ox + w * 0.71), px(oy + 30.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.77), px(oy + 30.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.835), px(oy + 56.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.79), px(oy + 49.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.745), px(oy + 58.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.705), px(oy + 49.0 + fuji_dy)));
                snow.line_to(point(px(ox + w * 0.65), px(oy + 55.0 + fuji_dy)));
                snow.close();
                if let Ok(path) = snow.build() {
                    window.paint_path(path, snow_col.alpha((if dark { 0.48 } else { 0.72 }) * fuji_a));
                }
            }

            // 2. 五重塔剪影（右缘优雅叠层）
            let (pag_dy, pag_a) = rise_offset(0.10);
            if pag_a > 0.01 {
                let pag_col: Hsla = if dark {
                    rgb(0xc86452).into()
                } else {
                    rgb(0x9e3f32).into()
                };
                let cx = ox + w * 0.885;
                let a = (if dark { 0.42 } else { 0.32 }) * pag_a;
                // 塔尖相轮
                paint_round_segment(window, cx, oy + 52.0 + pag_dy, cx, oy + 64.0 + pag_dy, 1.8, pag_col.alpha(a));
                // 五层飞檐 + 塔身
                for tier in 0..5 {
                    let y = oy + 66.0 + tier as f32 * 10.5 + pag_dy;
                    let half_w = 8.5 + tier as f32 * 2.2;
                    let mut roof = PathBuilder::fill();
                    roof.move_to(point(px(cx - half_w), px(y + 2.5)));
                    roof.line_to(point(px(cx - half_w * 0.55), px(y - 1.5)));
                    roof.line_to(point(px(cx + half_w * 0.55), px(y - 1.5)));
                    roof.line_to(point(px(cx + half_w), px(y + 2.5)));
                    roof.line_to(point(px(cx + half_w * 0.62), px(y + 4.0)));
                    roof.line_to(point(px(cx - half_w * 0.62), px(y + 4.0)));
                    roof.close();
                    if let Ok(p) = roof.build() {
                        window.paint_path(p, pag_col.alpha(a));
                    }
                    let mut body = PathBuilder::fill();
                    let bw = half_w * 0.44;
                    body.add_polygon(
                        &[
                            point(px(cx - bw), px(y + 3.5)),
                            point(px(cx + bw), px(y + 3.5)),
                            point(px(cx + bw), px(y + 10.5)),
                            point(px(cx - bw), px(y + 10.5)),
                        ],
                        true,
                    );
                    if let Ok(p) = body.build() {
                        window.paint_path(p, pag_col.alpha(a * 0.78));
                    }
                }
            }

            // 3. 朱红鸟居剪影（中右）
            let (torii_dy, torii_a) = rise_offset(0.15);
            if torii_a > 0.01 {
                let red: Hsla = rgb(0xd94b38).into();
                let a = (if dark { 0.46 } else { 0.36 }) * torii_a;
                let tx = ox + w * 0.66;
                let ty = oy + 93.0 + torii_dy;
                // 顶部笠木（微翘）
                let mut kasagi = PathBuilder::fill();
                kasagi.move_to(point(px(tx - 16.0), px(ty - 1.5)));
                kasagi.curve_to(
                    point(px(tx + 16.0), px(ty - 1.5)),
                    point(px(tx), px(ty + 2.2)),
                );
                kasagi.line_to(point(px(tx + 14.0), px(ty + 2.8)));
                kasagi.line_to(point(px(tx - 14.0), px(ty + 2.8)));
                kasagi.close();
                if let Ok(p) = kasagi.build() {
                    window.paint_path(p, red.alpha(a));
                }
                // 贯木 + 两根柱子
                paint_round_segment(window, tx - 11.5, ty + 7.5, tx + 11.5, ty + 7.5, 2.2, red.alpha(a));
                paint_round_segment(window, tx - 8.2, ty + 2.5, tx - 9.0, base_y + torii_dy, 2.5, red.alpha(a));
                paint_round_segment(window, tx + 8.2, ty + 2.5, tx + 9.0, base_y + torii_dy, 2.5, red.alpha(a));
            }

            // 4. 新干线高架轨道与流线列车飞驰（沿分割线从左向右滑过）
            let t_train = (since - 0.05).max(0.0);
            let out_train = part_out(0.05);
            let train_a = smoothstep(0.0, 0.30, t_train) * (1.0 - out_train);
            if train_a > 0.01 {
                let rail_col: Hsla = if dark {
                    rgb(0x94a3b8).into()
                } else {
                    rgb(0x64748b).into()
                };
                paint_round_segment(
                    window,
                    ox,
                    base_y - 2.0,
                    ox + w,
                    base_y - 2.0,
                    1.6,
                    rail_col.alpha(0.24 * train_a),
                );
                let u = (t_train / 1.95).clamp(0.0, 1.2);
                let head_x = ox - 40.0 + (w + 150.0) * u;
                let ty = base_y - 3.0;
                let body_col: Hsla = if dark {
                    rgb(0xe2e8f0).into()
                } else {
                    rgb(0xf8fafc).into()
                };
                let stripe_col: Hsla = rgb(0x2563eb).into();
                let mut nose = PathBuilder::fill();
                nose.move_to(point(px(head_x - 86.0), px(ty)));
                nose.line_to(point(px(head_x - 86.0), px(ty - 6.8)));
                nose.line_to(point(px(head_x - 16.0), px(ty - 6.8)));
                nose.curve_to(
                    point(px(head_x), px(ty - 1.2)),
                    point(px(head_x - 4.0), px(ty - 6.2)),
                );
                nose.line_to(point(px(head_x), px(ty)));
                nose.close();
                if let Ok(p) = nose.build() {
                    window.paint_path(p, body_col.alpha(0.88 * train_a));
                }
                paint_round_segment(
                    window,
                    head_x - 84.0,
                    ty - 2.6,
                    head_x - 6.0,
                    ty - 2.6,
                    1.4,
                    stripe_col.alpha(0.65 * train_a),
                );
            }

            // 5. 漫天飘落樱花瓣（30 片，严格复刻 `land.tsx` petals 物理轨迹）
            let t_petals = since - 0.08;
            let out_petals = part_out(0.08);
            if t_petals > 0.0 && out_petals < 0.99 {
                let sakura: Hsla = if dark {
                    rgb(0xf9a8be).into()
                } else {
                    rgb(0xf08da8).into()
                };
                for n in 0..30 {
                    let near = chance(n, 1);
                    let rx = 1.6 + near * near * 2.2;
                    let ry = rx * 0.56;
                    let fall = 28.0 + near * 38.0;
                    let drift = 18.0 + near * 28.0;
                    let begin = chance(n, 2) * 1.05 - 0.32;
                    let own = t_petals - begin.max(0.0);
                    if own <= 0.0 {
                        continue;
                    }
                    let px_x = ox
                        + chance(n, 3) * (w + 55.0)
                        - drift * own
                        + (own * (2.6 + chance(n, 4) * 2.0) + n as f32).sin() * (2.0 + near * 3.0);
                    let px_y = oy
                        - 6.0
                        + (-begin).max(0.0) * 140.0 * chance(n, 5)
                        + fall * own * (1.0 + own * 0.12)
                        + (own * 3.4 + n as f32).cos() * 1.6;
                    if px_x < ox - 10.0 || px_x > ox + w + 10.0 || px_y > base_y + 6.0 {
                        continue;
                    }
                    let a = smoothstep(0.0, 0.35, own) * (1.0 - out_petals) * (0.36 + near * 0.34);
                    let rot = chance(n, 8) * 6.28 + own * (chance(n, 9) - 0.5) * 3.2;
                    paint_rotated_ellipse(window, px_x, px_y, rx, ry, rot, sakura.alpha(a));
                }
            }
        }
        AppLang::Zh => {
            // 1. 水墨远山剪影（两层柔雾山脊，右半区舒展）
            let (hill1_dy, hill1_a) = rise_offset(0.0);
            if hill1_a > 0.01 {
                let ink1: Hsla = if dark {
                    rgb(0x7c8ea3).into()
                } else {
                    rgb(0x64788c).into()
                };
                let mut m1 = PathBuilder::fill();
                m1.move_to(point(px(ox + w * 0.36), px(base_y + hill1_dy)));
                m1.curve_to(
                    point(px(ox + w * 0.64), px(oy + 76.0 + hill1_dy)),
                    point(px(ox + w * 0.50), px(oy + 74.0 + hill1_dy)),
                );
                m1.curve_to(
                    point(px(ox + w * 0.88), px(oy + 58.0 + hill1_dy)),
                    point(px(ox + w * 0.78), px(oy + 56.0 + hill1_dy)),
                );
                m1.curve_to(
                    point(px(ox + w * 1.05), px(base_y + hill1_dy)),
                    point(px(ox + w * 0.98), px(oy + 72.0 + hill1_dy)),
                );
                m1.close();
                if let Ok(p) = m1.build() {
                    window.paint_path(p, ink1.alpha((if dark { 0.24 } else { 0.17 }) * hill1_a));
                }
            }

            let (hill2_dy, hill2_a) = rise_offset(0.05);
            if hill2_a > 0.01 {
                let ink2: Hsla = if dark {
                    rgb(0x5b6c80).into()
                } else {
                    rgb(0x47596b).into()
                };
                let mut m2 = PathBuilder::fill();
                m2.move_to(point(px(ox + w * 0.50), px(base_y + hill2_dy)));
                m2.curve_to(
                    point(px(ox + w * 0.76), px(oy + 88.0 + hill2_dy)),
                    point(px(ox + w * 0.64), px(oy + 86.0 + hill2_dy)),
                );
                m2.curve_to(
                    point(px(ox + w * 1.04), px(base_y + hill2_dy)),
                    point(px(ox + w * 0.92), px(oy + 90.0 + hill2_dy)),
                );
                m2.close();
                if let Ok(p) = m2.build() {
                    window.paint_path(p, ink2.alpha((if dark { 0.26 } else { 0.19 }) * hill2_a));
                }
            }

            // 2. 天坛祈年殿三重攒尖檐剪影（右侧主体）
            let (tmp_dy, tmp_a) = rise_offset(0.09);
            if tmp_a > 0.01 {
                let roof_blue: Hsla = if dark {
                    rgb(0x6087c2).into()
                } else {
                    rgb(0x36598a).into()
                };
                let gold: Hsla = rgb(0xdca742).into();
                let a = (if dark { 0.44 } else { 0.34 }) * tmp_a;
                let cx = ox + w * 0.80;
                // 宝顶金尖
                paint_round_segment(window, cx, oy + 46.0 + tmp_dy, cx, oy + 55.0 + tmp_dy, 2.2, gold.alpha(a * 1.25));
                // 上中下三重圆檐
                let tiers: [(f32, f32, f32); 3] = [
                    (oy + 55.0 + tmp_dy, 15.0, 9.0),
                    (oy + 69.0 + tmp_dy, 22.0, 8.5),
                    (oy + 83.0 + tmp_dy, 29.0, 9.0),
                ];
                for (ty, hw, rh) in tiers {
                    let mut roof = PathBuilder::fill();
                    roof.move_to(point(px(cx), px(ty - 3.0)));
                    roof.line_to(point(px(cx + hw), px(ty + rh)));
                    roof.line_to(point(px(cx - hw), px(ty + rh)));
                    roof.close();
                    if let Ok(p) = roof.build() {
                        window.paint_path(p, roof_blue.alpha(a));
                    }
                    let mut wall = PathBuilder::fill();
                    let bw = hw * 0.62;
                    wall.add_polygon(
                        &[
                            point(px(cx - bw), px(ty + rh)),
                            point(px(cx + bw), px(ty + rh)),
                            point(px(cx + bw), px(ty + rh + 6.0)),
                            point(px(cx - bw), px(ty + rh + 6.0)),
                        ],
                        true,
                    );
                    if let Ok(p) = wall.build() {
                        window.paint_path(p, roof_blue.alpha(a * 0.65));
                    }
                }
                // 汉白玉三层底座
                let base_col: Hsla = if dark {
                    rgb(0xcbd5e1).into()
                } else {
                    rgb(0x94a3b8).into()
                };
                for step in 0..3 {
                    let sy = oy + 98.0 + step as f32 * 8.0 + tmp_dy;
                    let sw = 24.0 + step as f32 * 7.5;
                    let mut terrace = PathBuilder::fill();
                    terrace.add_polygon(
                        &[
                            point(px(cx - sw), px(sy)),
                            point(px(cx + sw), px(sy)),
                            point(px(cx + sw), px(sy + 6.0)),
                            point(px(cx - sw), px(sy + 6.0)),
                        ],
                        true,
                    );
                    if let Ok(p) = terrace.build() {
                        window.paint_path(p, base_col.alpha(a * 0.65));
                    }
                }
            }

            // 3. 飘升孔明灯（5 盏暖光灯笼，对应 `land.tsx` `zh` lantern0..3 的 `float` 轨迹）
            let lanterns: [(f32, f32, f32, f32, f32); 5] = [
                (0.55, 62.0, 0.12, 0.0, 5.2),
                (0.68, 36.0, 0.16, 0.7, 4.4),
                (0.89, 28.0, 0.20, 2.4, 3.8),
                (0.47, 30.0, 0.24, 1.3, 3.3),
                (0.94, 58.0, 0.14, 1.9, 4.0),
            ];
            let lantern_body: Hsla = rgb(0xe45a3c).into();
            let lantern_glow: Hsla = rgb(0xf6b94c).into();
            for (fx, fy, late, sway, sz) in lanterns {
                let t = since - late;
                let out = part_out(late);
                let a = smoothstep(0.0, 0.55, t) * (1.0 - out);
                if a <= 0.01 {
                    continue;
                }
                let y = oy + fy + (1.0 - smoothstep(0.0, 1.0, t)) * 26.0 - since * 5.2 - out * 16.0;
                let x = ox + w * fx + (since * 1.1 + sway * 2.0).sin() * 2.4;
                // 柔和外圈暖光
                paint_rotated_ellipse(
                    window,
                    x,
                    y + sz * 0.2,
                    sz * 1.45,
                    sz * 1.45,
                    0.0,
                    lantern_glow.alpha((if dark { 0.28 } else { 0.22 }) * a),
                );
                // 孔明灯主体轮廓
                let mut body = PathBuilder::fill();
                body.move_to(point(px(x - sz * 0.78), px(y - sz * 0.3)));
                body.curve_to(
                    point(px(x + sz * 0.78), px(y - sz * 0.3)),
                    point(px(x), px(y - sz * 1.25)),
                );
                body.line_to(point(px(x + sz * 0.48), px(y + sz * 0.85)));
                body.line_to(point(px(x - sz * 0.48), px(y + sz * 0.85)));
                body.close();
                if let Ok(p) = body.build() {
                    window.paint_path(p, lantern_body.alpha((if dark { 0.72 } else { 0.58 }) * a));
                }
                // 底部灯芯微亮点
                paint_rotated_ellipse(
                    window,
                    x,
                    y + sz * 0.58,
                    sz * 0.32,
                    sz * 0.26,
                    0.0,
                    lantern_glow.alpha(0.85 * a),
                );
            }
        }
    }
}

impl Day0App {
    /// 顶栏右上角圆形双横线 `=` 按钮：展开时平滑交叉变成 `×`，切换语言时同步轻弹呼吸。
    pub(crate) fn render_settings_trigger(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let elapsed = self.lang_anim_elapsed();
        let s0 = trigger_line_scale(elapsed, 0, reduce);
        let s1 = trigger_line_scale(elapsed, 1, reduce);
        let t = if reduce {
            if self.settings_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        let ink = if self.settings_open {
            pal.text_primary
        } else {
            pal.text_secondary
        };

        if !reduce && elapsed.is_some_and(|e| e < LAND_WAIT + LAND_STAY + LAND_AWAY) {
            window.request_animation_frame();
        }

        let is_glass = self.is_glass();
        let g = pal.glass(self.prefs.dark_mode);
        let btn_size = if is_glass { 31.0 } else { 28.0 };
        let btn_bg = if is_glass {
            if self.settings_open {
                g.pill_track
            } else {
                g.button_bg
            }
        } else if self.settings_open {
            pal.bg_pill
        } else {
            gpui::transparent_black()
        };
        let btn_hover = if is_glass {
            g.button_hover
        } else {
            pal.bg_hover
        };

        div()
            .id("toggle-settings-menu")
            .relative()
            .w(px(btn_size))
            .h(px(btn_size))
            .rounded(px(999.0))
            .bg(btn_bg)
            .when(is_glass, |el| {
                el.border_1()
                    .border_color(g.border)
                    .shadow(glass_capsule_shadows(&g))
            })
            .hover(move |s| s.bg(btn_hover))
            .cursor_pointer()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_settings_menu(window, cx);
            }))
            .child(self.settings_btn_bounds.overlay())
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let cx_pt = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                        let cy_pt = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                        let half_base = 6.0_f32;
                        let sep = 2.65 * (1.0 - t);

                        // 上横线 → 顺时针旋转 +45°
                        let a0 = t * FRAC_PI_4;
                        let h0 = half_base * s0;
                        let dx0 = a0.cos() * h0;
                        let dy0 = a0.sin() * h0;
                        paint_round_segment(
                            window,
                            cx_pt - dx0,
                            cy_pt - sep - dy0,
                            cx_pt + dx0,
                            cy_pt - sep + dy0,
                            1.7,
                            ink,
                        );

                        // 下横线 → 逆时针旋转 -45°
                        let a1 = -t * FRAC_PI_4;
                        let h1 = half_base * s1;
                        let dx1 = a1.cos() * h1;
                        let dy1 = a1.sin() * h1;
                        paint_round_segment(
                            window,
                            cx_pt - dx1,
                            cy_pt + sep - dy1,
                            cx_pt + dx1,
                            cy_pt + sep + dy1,
                            1.7,
                            ink,
                        );
                    },
                )
                .w(px(20.0))
                .h(px(20.0)),
            )
    }

    pub(crate) fn lang_anim_elapsed(&self) -> Option<f32> {
        self.lang_switch_at.map(|at| at.elapsed().as_secs_f32())
    }

    pub(crate) fn current_density_index(&self) -> usize {
        let h = self.prefs.hour_height;
        if h < 54.0 {
            0
        } else if h < 72.0 {
            1
        } else {
            2
        }
    }

    /// 快捷设置气泡浮层（1:1 致敬 UI Library `CountryMenu`：大圆角两段式 + 极简国家剪影彩蛋 + 原地生长 `LangReel` + 3D 旋转地球仪 + 波浪连锁微动）。
    pub(crate) fn render_settings_menu(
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
        let elapsed = self.lang_anim_elapsed();

        let total_anim = LAND_WAIT + LAND_STAY + LAND_AWAY;
        if !reduce && elapsed.is_some_and(|e| e < total_anim) {
            window.request_animation_frame();
        }

        // 统一复用 Day0 物理弹簧规范（SPRING_CONTROL 320ms / SPRING_REEL 380ms / SPRING_OVER 220ms）
        let theme_slide = spring(
            "day0-seg-theme",
            if dark { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let lunar_slide = spring(
            "day0-seg-lunar",
            if self.prefs.show_lunar { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let density_idx = self.current_density_index();
        let density_slide = spring(
            "day0-seg-density",
            density_idx as f32,
            SPRING_CONTROL,
            window,
            cx,
        );

        // LangReel 原地生长胶囊卷轴弹簧（0.0 = 收起 28px，1.0 = 原地长高成列表）
        let reel_t = spring(
            "day0-lang-reel-open",
            if self.lang_reel_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_REEL,
            window,
            cx,
        );
        let reel_over_y = spring(
            "day0-lang-reel-over",
            (self.lang_reel_hover as f32) * REEL_ROW_H,
            SPRING_OVER,
            window,
            cx,
        );

        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let card_bg = if is_glass {
            g.popover_bg
        } else if dark {
            rgb(0x141414).into()
        } else {
            pal.bg_elevated
        };
        let tint_bg: Hsla = if is_glass {
            g.row_hover
        } else if dark {
            gpui::white().alpha(0.07)
        } else {
            gpui::black().alpha(0.055)
        };
        let solid_pill: Hsla = if is_glass {
            g.button_bg
        } else if dark {
            rgb(0x242424).into()
        } else {
            rgb(0xf2f2f2).into()
        };
        let thumb_bg: Hsla = if is_glass {
            g.pill_thumb
        } else if dark {
            gpui::white().alpha(0.16)
        } else {
            gpui::white().into()
        };

        let is_open = self.settings_open;
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - open_t.clamp(0.0, 1.0)) * -8.0
        };
        let nudge_y = card_nudge_y(elapsed, 1.0, reduce);
        let card_opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.85, open_t.clamp(0.0, 1.0))
        };

        let show_land = !reduce && elapsed.is_some_and(|e| e < total_anim);
        let land_elapsed = elapsed.unwrap_or(99.0);
        let globe_deg = globe_turn_deg(elapsed, reduce);

        let win_size = window.viewport_size();
        let win_w = f32::from(win_size.width).max(600.0);
        let win_h = f32::from(win_size.height).max(460.0);
        let est_menu_h = 290.0
            + if self.shortcuts_expanded { 196.0 } else { 0.0 }
            + if self.lang_reel_open { 44.0 } else { 0.0 };
        let max_top = (win_h - est_menu_h - 12.0).max(46.0);
        let btn_bounds = self.settings_btn_bounds.get();
        let btn_w = f32::from(btn_bounds.size.width);
        let (card_left, card_top) = if btn_w > 1.0 {
            let right_edge = f32::from(btn_bounds.origin.x + btn_bounds.size.width);
            let left = (right_edge - MENU_W).clamp(12.0, (win_w - MENU_W - 12.0).max(12.0));
            let raw_top = f32::from(btn_bounds.origin.y + btn_bounds.size.height) + 8.0;
            (left, raw_top.clamp(46.0, max_top))
        } else {
            let left = if is_glass {
                (win_w - MENU_W - 118.0).max(12.0)
            } else {
                (win_w - MENU_W - 144.0).max(12.0)
            };
            let raw_top: f32 = if is_glass { 52.0 } else { 40.0 };
            (left, raw_top.clamp(46.0, max_top))
        };

        let row_y = |from_bottom: usize| row_wave_y(elapsed, from_bottom, reduce);

        div()
            .id("settings-menu-backdrop")
            .absolute()
            .inset_0()
            .when(is_open, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_settings_menu(window, cx);
                    }),
                )
            })
            .child(
                div()
                    .id("settings-menu-card")
                    .absolute()
                    .top(px(card_top + slide_y + nudge_y))
                    .left(px(card_left))
                    .w(px(MENU_W))
                    .p(px(5.0))
                    .rounded(px(18.0))
                    .bg(card_bg)
                    .border_1()
                    .border_color(if is_glass {
                        g.border
                    } else if dark {
                        gpui::white().alpha(0.13)
                    } else {
                        gpui::black().alpha(0.10)
                    })
                    .when(is_glass, |el| {
                        el.shadow(glass_panel_shadows(&g)).child(
                            render_glass_ambient_layer(
                                card_left,
                                card_top,
                                MENU_W,
                                est_menu_h,
                                18.0,
                                38.0,
                                if dark { 0.30 } else { 0.34 },
                                &self.glass_blobs.borrow(),
                                reduce,
                            ),
                        )
                        .child(render_glass_top_rim(12.0, g.rim_light))
                    })
                    .when(!is_glass, |el| el.shadow_xl())
                    .opacity(card_opacity)
                    .when(is_open, |el| {
                        el.occlude().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if this.lang_reel_open {
                                    this.lang_reel_open = false;
                                    cx.notify();
                                }
                            }),
                        )
                    })
                    // 方案 B：上半区背景层极简国家剪影彩蛋（仅切换语言后 1.8s 浮现再退回分割线下）
                    .when(show_land, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(px(LAND_H))
                                .rounded_t(px(17.0))
                                .overflow_hidden()
                                .child(
                                    canvas(
                                        |_, _, _| {},
                                        move |bounds, _, window, _| {
                                            paint_country_silhouette(
                                                bounds,
                                                lang,
                                                land_elapsed,
                                                dark,
                                                window,
                                            );
                                        },
                                    )
                                    .size_full(),
                                ),
                        )
                    })
                    .child(
                        v_flex()
                            .relative()
                            .w_full()
                            // ─── 上半区：3 条高频动作行（严格保持 3 行 = 124px 精准对齐剪影底边） ───
                            .child(self.render_menu_action_row(
                                "menu-open-settings",
                                IconName::Settings,
                                txt.menu_settings,
                                Some("Ctrl+,"),
                                row_y(6),
                                tint_bg,
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.open_settings_window(window, cx);
                                }),
                            ))
                            .child(self.render_menu_action_row(
                                "menu-shortcuts",
                                IconName::Keyboard,
                                txt.menu_shortcuts,
                                Some(if self.shortcuts_expanded { "−" } else { "?" }),
                                row_y(5),
                                tint_bg,
                                pal,
                                cx.listener(|this, _, _, cx| {
                                    this.shortcuts_expanded = !this.shortcuts_expanded;
                                    this.lang_reel_open = false;
                                    cx.notify();
                                }),
                            ))
                            .when(self.shortcuts_expanded, |el| {
                                el.child(
                                    v_flex()
                                        .mx(px(6.0))
                                        .mb(px(4.0))
                                        .px_2p5()
                                        .py_2()
                                        .rounded(px(10.0))
                                        .bg(tint_bg)
                                        .gap(px(4.0))
                                        .children(txt.shortcuts.into_iter().map(|(keys, desc)| {
                                            h_flex()
                                                .items_center()
                                                .justify_between()
                                                .text_size(px(11.0))
                                                .child(
                                                    div()
                                                        .text_color(pal.text_secondary)
                                                        .child(desc),
                                                )
                                                .child(
                                                    div()
                                                        .font_medium()
                                                        .text_color(pal.text_muted)
                                                        .child(keys),
                                                )
                                        })),
                                )
                            })
                            .child(self.render_menu_action_row(
                                "menu-open-data",
                                IconName::FolderOpen,
                                txt.menu_open_data,
                                None,
                                row_y(4),
                                tint_bg,
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.open_data_folder(window, cx);
                                }),
                            ))
                            // ─── 1px 极细分割线 ───
                            .child(
                                div()
                                    .h(px(1.0))
                                    .my(px(5.0))
                                    .mx(px(6.0))
                                    .bg(tint_bg),
                            )
                            // ─── 下半区 1：主题双段滑动胶囊 [ ☀ | ☾ ] ───
                            .child(
                                h_flex()
                                    .relative()
                                    .top(px(row_y(3)))
                                    .h(px(38.0))
                                    .pl(px(10.0))
                                    .pr(px(4.0))
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_theme),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .w(px(74.0))
                                            .h(px(28.0))
                                            .p(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(tint_bg)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.0))
                                                    .left(px(2.0 + theme_slide * 35.0))
                                                    .w(px(35.0))
                                                    .h(px(24.0))
                                                    .rounded(px(8.0))
                                                    .bg(thumb_bg)
                                                    .shadow_xs(),
                                            )
                                            .child(
                                                div()
                                                    .id("menu-theme-light")
                                                    .relative()
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.set_dark_mode(false, window, cx);
                                                    }))
                                                    .child(
                                                        Icon::new(IconName::Sun)
                                                            .size(px(14.0))
                                                            .text_color(if !dark {
                                                                pal.text_primary
                                                            } else {
                                                                pal.text_muted
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("menu-theme-dark")
                                                    .relative()
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.set_dark_mode(true, window, cx);
                                                    }))
                                                    .child(
                                                        Icon::new(IconName::Moon)
                                                            .size(px(14.0))
                                                            .text_color(if dark {
                                                                pal.text_primary
                                                            } else {
                                                                pal.text_muted
                                                            }),
                                                    ),
                                            ),
                                    ),
                            )
                            // ─── 下半区 2：农历显示双段滑动胶囊 [ 关 | 开 ] ───
                            .child(
                                h_flex()
                                    .relative()
                                    .top(px(row_y(2)))
                                    .h(px(38.0))
                                    .pl(px(10.0))
                                    .pr(px(4.0))
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_lunar),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .w(px(74.0))
                                            .h(px(28.0))
                                            .p(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(tint_bg)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.0))
                                                    .left(px(2.0 + lunar_slide * 35.0))
                                                    .w(px(35.0))
                                                    .h(px(24.0))
                                                    .rounded(px(8.0))
                                                    .bg(thumb_bg)
                                                    .shadow_xs(),
                                            )
                                            .child(
                                                div()
                                                    .id("menu-lunar-off")
                                                    .relative()
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(if !self.prefs.show_lunar {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_show_lunar(false, cx);
                                                    }))
                                                    .child(txt.off),
                                            )
                                            .child(
                                                div()
                                                    .id("menu-lunar-on")
                                                    .relative()
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(if self.prefs.show_lunar {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_show_lunar(true, cx);
                                                    }))
                                                    .child(txt.on),
                                            ),
                                    ),
                            )
                            // ─── 下半区 3：时间格密度三段竖条胶囊（致敬 `Columns` 竖条图标） ───
                            .child(
                                h_flex()
                                    .relative()
                                    .top(px(row_y(1)))
                                    .h(px(38.0))
                                    .pl(px(10.0))
                                    .pr(px(4.0))
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_density),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .w(px(104.0))
                                            .h(px(28.0))
                                            .p(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(tint_bg)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.0))
                                                    .left(px(2.0 + density_slide * 33.33))
                                                    .w(px(33.33))
                                                    .h(px(24.0))
                                                    .rounded(px(8.0))
                                                    .bg(thumb_bg)
                                                    .shadow_xs(),
                                            )
                                            .children([0usize, 1, 2].into_iter().map(|idx| {
                                                let active = density_idx == idx;
                                                let bar_count = idx + 2; // 2 / 3 / 4 条
                                                let col = if active {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                };
                                                div()
                                                    .id(("menu-density", idx))
                                                    .relative()
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap(px(2.0))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.set_density_preset(
                                                                idx, window, cx,
                                                            );
                                                        },
                                                    ))
                                                    .children((0..bar_count).map(|b| {
                                                        // 切换语言波浪到达时，密度竖条依次轻轻缩放回弹（对应 MOVES.bar）
                                                        let h_scale = if reduce {
                                                            1.0
                                                        } else if let Some(el) = elapsed {
                                                            let local = el - (0.09 + b as f32 * 0.07);
                                                            if local > 0.0 && local < 0.62 {
                                                                let u = local / 0.62;
                                                                if u < 0.35 {
                                                                    1.0 - 0.55 * smoothstep(0.0, 0.35, u)
                                                                } else if u < 0.70 {
                                                                    0.45 + 0.67 * smoothstep(0.35, 0.70, u)
                                                                } else {
                                                                    1.12 - 0.12 * smoothstep(0.70, 1.0, u)
                                                                }
                                                            } else {
                                                                1.0
                                                            }
                                                        } else {
                                                            1.0
                                                        };
                                                        div()
                                                            .w(px(2.2))
                                                            .h(px(11.0 * h_scale))
                                                            .rounded(px(1.0))
                                                            .bg(col)
                                                    }))
                                            })),
                                    ),
                            )
                            // ─── 下半区 4：语言标签行（右侧留给绝对定位的 LangReel 原地生长胶囊） ───
                            .child(
                                h_flex()
                                    .relative()
                                    .top(px(row_y(0)))
                                    .h(px(38.0))
                                    .pl(px(10.0))
                                    .pr(px(4.0))
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(pal.text_secondary)
                                            .child(txt.menu_language),
                                    ),
                            ),
                    )
                    // ─── LangReel：锚定在右下角、原地生长盖住菜单下方的语言卷轴 + 3D 经线旋转地球仪 ───
                    .child(self.render_lang_reel(
                        reel_t,
                        reel_over_y,
                        globe_deg,
                        solid_pill,
                        tint_bg,
                        dark,
                        pal,
                        cx,
                    )),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_menu_action_row(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        badge: Option<&'static str>,
        wave_y: f32,
        tint_bg: Hsla,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .relative()
            .top(px(wave_y))
            .w_full()
            .h(px(38.0))
            .px(px(10.0))
            .rounded(px(13.0))
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(move |s| s.bg(tint_bg))
            .on_click(on_click)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Icon::new(icon)
                            .size(px(16.0))
                            .text_color(pal.text_secondary),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .child(label),
                    ),
            )
            .when_some(badge, |el, b| {
                el.child(
                    div()
                        .px_1p5()
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .bg(tint_bg)
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(b),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_lang_reel(
        &self,
        reel_t: f32,
        over_y: f32,
        globe_deg: f32,
        solid_pill: Hsla,
        tint_bg: Hsla,
        dark: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let langs = AppLang::ALL;
        let active_idx = langs
            .iter()
            .position(|&l| l == self.prefs.lang)
            .unwrap_or(0);
        let t = if cx.reduce_motion() {
            if self.lang_reel_open { 1.0 } else { 0.0 }
        } else {
            reel_t.clamp(0.0, 1.0)
        };

        let expanded_h = langs.len() as f32 * REEL_ROW_H + REEL_PAD * 2.0;
        let width = REEL_COLLAPSED_W + (REEL_EXPANDED_W - REEL_COLLAPSED_W) * t;
        let height = 28.0 + (expanded_h - 28.0) * t;
        let radius = 10.0 + 4.0 * t;

        // 收起时把当前选中行精准对准 28px 胶囊纵中心，展开时归零露出全部选项（源自 `country-menu.tsx` `shift`）
        let collapsed_shift = 14.0 - (active_idx as f32 * REEL_ROW_H + REEL_ROW_H * 0.5 + REEL_PAD);
        let list_y = collapsed_shift * (1.0 - t);

        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let reel_bg: Hsla = if t > 0.35 {
            if is_glass {
                g.popover_bg
            } else if dark {
                rgb(0x1c1c1c).into()
            } else {
                gpui::white().into()
            }
        } else {
            solid_pill
        };
        let border_col: Hsla = if t > 0.2 {
            if dark {
                gpui::white().alpha(0.16 * t)
            } else {
                gpui::black().alpha(0.13 * t)
            }
        } else {
            gpui::transparent_black()
        };

        let is_open = self.lang_reel_open;
        let globe_alpha = (1.0 - t * 2.2).clamp(0.0, 1.0);
        let globe_color = pal.text_secondary.alpha(globe_alpha);

        div()
            .id("day0-lang-reel")
            .absolute()
            .right(px(9.0))
            .bottom(px(10.0))
            .w(px(width))
            .h(px(height))
            .rounded(px(radius))
            .bg(reel_bg)
            .border_1()
            .border_color(border_col)
            .when(t > 0.25, |el| el.shadow_lg())
            .overflow_hidden()
            .cursor_pointer()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.lang_reel_open {
                    this.lang_reel_hover = active_idx;
                    this.lang_reel_open = true;
                    cx.notify();
                }
            }))
            // 选项列表容器
            .child(
                div()
                    .absolute()
                    .top(px(list_y))
                    .left_0()
                    .w(px(REEL_EXPANDED_W))
                    .p(px(REEL_PAD))
                    // 跟手滑动的悬停高亮底条（`over`）
                    .when(t > 0.08, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(REEL_PAD + over_y))
                                .left(px(REEL_PAD))
                                .w(px(REEL_EXPANDED_W - REEL_PAD * 2.0))
                                .h(px(REEL_ROW_H))
                                .rounded(px(10.0))
                                .bg(tint_bg)
                                .opacity(t),
                        )
                    })
                    .children(langs.into_iter().enumerate().map(|(i, code)| {
                        let is_selected = i == active_idx;
                        let row_alpha = if is_selected { 1.0 } else { t };
                        h_flex()
                            .id(("lang-opt", i))
                            .relative()
                            .w_full()
                            .h(px(REEL_ROW_H))
                            .pl(px(8.0))
                            .pr(px(10.0))
                            .items_center()
                            .justify_between()
                            .opacity(row_alpha)
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.lang_reel_open && this.lang_reel_hover != i {
                                    this.lang_reel_hover = i;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if is_open {
                                    cx.stop_propagation();
                                    this.pick_language(code, window, cx);
                                }
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_primary)
                                    .child(code.native_name()),
                            )
                            .when(is_selected && t > 0.35, |el| {
                                el.child(
                                    Icon::new(IconName::Check)
                                        .size(px(13.0))
                                        .text_color(pal.text_primary.alpha(t)),
                                )
                            })
                    })),
            )
            // 收起态右侧 3D 经线自转小地球仪（展开时淡出，切换语言时完整旋转 360°）
            .when(globe_alpha > 0.02, |el| {
                el.child(
                    div()
                        .absolute()
                        .right(px(8.0))
                        .bottom(px(6.5))
                        .w(px(14.0))
                        .h(px(14.0))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| {
                                    paint_globe(bounds, globe_deg, globe_color, window);
                                },
                            )
                            .size_full(),
                        ),
                )
            })
            .into_any_element()
    }
}

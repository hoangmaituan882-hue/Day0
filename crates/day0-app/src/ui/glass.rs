use gpui::{
    AnyElement, BoxShadow, Hsla, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, point, px,
};

use crate::palette::Day0GlassTokens;

const MAX_AMBIENT_BLOBS: usize = 5;

#[derive(Clone, Copy)]
struct ConsolidatedBlob {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Hsla,
    weight: f32,
}

#[inline]
fn hues_close(a: Hsla, b: Hsla) -> bool {
    // 灰阶/低饱和色按亮度归组，高饱和色按环形色相角归组
    if a.s < 0.12 && b.s < 0.12 {
        return (a.l - b.l).abs() < 0.22;
    }
    let dh = (a.h - b.h).abs();
    let wrap_dh = dh.min(1.0 - dh);
    wrap_dh < 0.08 && (a.s - b.s).abs() < 0.28
}

/// 将与目标玻璃区域交叠的底层色块按「邻近同色合并 + 覆盖面积加权 Top-N」精炼为最多 `MAX_AMBIENT_BLOBS` 团代表色云，
/// 保持温暖毛玻璃透色观感的同时把每面超大高斯模糊 `BoxShadow` 数量缩减约 65–70%。
#[allow(clippy::too_many_arguments)]
fn consolidate_ambient_blobs(
    surface_x: f32,
    surface_y: f32,
    surface_w: f32,
    surface_h: f32,
    pad_l: f32,
    pad_t: f32,
    pad_r: f32,
    pad_b: f32,
    merge_gap: f32,
    blobs: &[GlassColorBlob],
) -> Vec<ConsolidatedBlob> {
    let surface_r = surface_x + surface_w;
    let surface_b = surface_y + surface_h;
    let s_l = surface_x - pad_l;
    let s_t = surface_y - pad_t;
    let s_r = surface_r + pad_r;
    let s_b = surface_b + pad_b;

    let mut clusters: Vec<ConsolidatedBlob> = Vec::with_capacity(MAX_AMBIENT_BLOBS * 2);

    for b in blobs {
        let b_r = b.x + b.w;
        let b_b = b.y + b.h;
        if b_r < s_l || b.x > s_r || b_b < s_t || b.y > s_b {
            continue;
        }
        let ov_w = (b_r.min(surface_r) - b.x.max(surface_x)).max(0.0);
        let ov_h = (b_b.min(surface_b) - b.y.max(surface_y)).max(0.0);
        let bleed_w = (b_r.min(s_r) - b.x.max(s_l)).max(0.0);
        let bleed_h = (b_b.min(s_b) - b.y.max(s_t)).max(0.0);
        let weight = (ov_w * ov_h + bleed_w * bleed_h * 0.15) * b.color.a.max(0.05);
        if weight <= 1.0 {
            continue;
        }

        let mut merged = false;
        for c in &mut clusters {
            if !hues_close(c.color, b.color) {
                continue;
            }
            let c_r = c.x + c.w;
            let c_b = c.y + c.h;
            let gap_x = (b.x - c_r).max(c.x - b_r).max(0.0);
            let gap_y = (b.y - c_b).max(c.y - b_b).max(0.0);
            if gap_x > merge_gap || gap_y > merge_gap {
                continue;
            }
            let nx0 = c.x.min(b.x);
            let ny0 = c.y.min(b.y);
            let nx1 = c_r.max(b_r);
            let ny1 = c_b.max(b_b);
            let union_area = (nx1 - nx0) * (ny1 - ny0);
            let sum_area = c.w * c.h + b.w * b.h;
            if union_area > sum_area * 2.4 + 4096.0 {
                continue;
            }
            let max_a = c.color.a.max(b.color.a);
            if weight > c.weight {
                c.color = b.color.alpha(max_a);
            } else {
                c.color = c.color.alpha(max_a);
            }
            c.x = nx0;
            c.y = ny0;
            c.w = nx1 - nx0;
            c.h = ny1 - ny0;
            c.weight += weight;
            merged = true;
            break;
        }

        if !merged {
            clusters.push(ConsolidatedBlob {
                x: b.x,
                y: b.y,
                w: b.w,
                h: b.h,
                color: b.color,
                weight,
            });
        }
    }

    if clusters.len() > MAX_AMBIENT_BLOBS {
        clusters.sort_unstable_by(|a, b| b.weight.total_cmp(&a.weight));
        clusters.truncate(MAX_AMBIENT_BLOBS);
    }
    clusters
}

/// 屏幕坐标系下的可见色块快照（仅在 `UiTheme::Glass` 下每帧采集，用于驱动顶栏渐进模糊与悬浮毛玻璃透色）。
#[derive(Clone, Copy, Debug)]
pub struct GlassColorBlob {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Hsla,
}

/// 浮雕玻璃圆形 / 胶囊按钮与分段滑块阴影（轻柔外影 + 顶部 1px 内镜面高光）。
pub fn glass_capsule_shadows(g: &Day0GlassTokens) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: g.shadow_capsule,
            offset: point(px(0.0), px(1.5)),
            blur_radius: px(5.5),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: g.rim_light,
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(1.0),
            spread_radius: px(0.0),
            inset: true,
        },
    ]
}

/// 悬浮玻璃抽屉与弹窗阴影（双层环境悬浮投影 + 顶部内镜面高光）。
pub fn glass_panel_shadows(g: &Day0GlassTokens) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: g.shadow_panel,
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(32.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: g.shadow_capsule,
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: g.rim_light,
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(1.5),
            spread_radius: px(0.0),
            inset: true,
        },
    ]
}

/// 贴顶 1px 内缩镜面高光条（严格遵守 DESIGN.md 圆角红线，左右内缩避开外圆角）。
pub fn render_glass_top_rim(inset_x: f32, rim: Hsla) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left(px(inset_x))
        .right(px(inset_x))
        .h(px(1.0))
        .rounded(px(999.0))
        .bg(rim)
        .into_any_element()
}

/// 局部色彩毛玻璃底层：将与悬浮面 `(surface_x, surface_y, surface_w, surface_h)` 交叠的底层日程/屏幕时间色块
/// 精炼为最多 5 团代表色云并用 GPU 解析高斯 `BoxShadow` 投影为柔和彩色光雾，裁切在圆角容器内，零帧缓冲拷贝、静止 0% CPU。
#[allow(clippy::too_many_arguments)]
pub fn render_glass_ambient_layer(
    surface_x: f32,
    surface_y: f32,
    surface_w: f32,
    surface_h: f32,
    radius: f32,
    blur_px: f32,
    tint_alpha: f32,
    blobs: &[GlassColorBlob],
    reduce_motion: bool,
) -> AnyElement {
    if reduce_motion
        || blobs.is_empty()
        || surface_w <= 2.0
        || surface_h <= 2.0
        || tint_alpha <= 0.005
        || blur_px <= 0.5
    {
        return div().into_any_element();
    }

    let pad = blur_px * 0.6;
    let selected = consolidate_ambient_blobs(
        surface_x,
        surface_y,
        surface_w,
        surface_h,
        pad,
        pad,
        pad,
        pad,
        blur_px.max(24.0) * 1.4,
        blobs,
    );
    if selected.is_empty() {
        return div().into_any_element();
    }

    let mut nodes: Vec<AnyElement> = Vec::with_capacity(selected.len());
    for b in selected {
        let local_x = b.x - surface_x;
        let local_y = b.y - surface_y;
        let w = b.w.max(14.0);
        let h = b.h.max(14.0);
        let shadow_col = b.color.alpha((b.color.a * tint_alpha).clamp(0.05, 0.44));
        nodes.push(
            div()
                .absolute()
                .left(px(local_x))
                .top(px(local_y))
                .w(px(w))
                .h(px(h))
                .rounded(px((w.min(h) * 0.35).clamp(8.0, 24.0)))
                .shadow(vec![BoxShadow {
                    color: shadow_col,
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(blur_px * 1.15),
                    spread_radius: px(blur_px * 0.18),
                    inset: false,
                }])
                .into_any_element(),
        );
    }

    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .children(nodes)
        .into_any_element()
}

/// 顶部滚动渐进式模糊层（Scroll Edge Progressive Blur）：
/// 将刚滚入星期列头 / 全天带背后的日程色块精炼投影为最多 5 团递进虚化彩色云雾，再覆上从底到顶渐进乳白/石墨渐变玻璃幕布。
#[allow(clippy::too_many_arguments)]
pub fn render_progressive_header_glass(
    header_x: f32,
    header_y: f32,
    header_w: f32,
    header_h: f32,
    blobs: &[GlassColorBlob],
    g: &Day0GlassTokens,
    dark: bool,
    reduce_motion: bool,
) -> AnyElement {
    let curtain_opaque = g.scroll_fade_top.a >= 0.985 && g.scroll_fade_bot.a >= 0.985;
    let mut nodes: Vec<AnyElement> = Vec::new();
    if !reduce_motion && !curtain_opaque && !blobs.is_empty() && header_w > 2.0 && header_h > 2.0 {
        let tint_alpha = if dark { 0.36 } else { 0.42 };
        let selected = consolidate_ambient_blobs(
            header_x, header_y, header_w, header_h, 24.0, 24.0, 24.0, 14.0, 42.0, blobs,
        );
        nodes.reserve(selected.len());

        for b in selected {
            let local_x = b.x - header_x;
            let local_y = b.y - header_y;
            let w = b.w.max(12.0);
            let h = b.h.max(14.0);
            // 越深入顶栏上方越虚化，贴近底沿保留更清晰的色块层次感
            let depth = 1.0 - ((local_y + h * 0.5) / header_h.max(1.0)).clamp(0.0, 1.0);
            let blur = 18.0 + depth * 22.0;
            let alpha = (tint_alpha * (1.0 - depth * 0.30)).clamp(0.12, 0.44);
            nodes.push(
                div()
                    .absolute()
                    .left(px(local_x))
                    .top(px(local_y))
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(8.0))
                    .shadow(vec![BoxShadow {
                        color: b.color.alpha(alpha),
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(blur),
                        spread_radius: px(5.0),
                        inset: false,
                    }])
                    .into_any_element(),
            );
        }
    }

    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children(nodes)
        // 渐进式乳白 / 深石墨玻璃幕布（上方高不透保障标题清晰，下方柔透显出滑入色块雾气）
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(g.scroll_fade_top, 0.0),
                    linear_color_stop(g.scroll_fade_bot, 1.0),
                )),
        )
        // 底沿 1px 玻璃折光微边
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(1.0))
                .bg(g.border),
        )
        .into_any_element()
}

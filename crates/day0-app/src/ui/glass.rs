use gpui::{
    AnyElement, BoxShadow, Hsla, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, point, px,
};

use crate::palette::Day0GlassTokens;

const MAX_AMBIENT_BLOBS: usize = 14;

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
/// 用 GPU 解析高斯 `BoxShadow` 投影为柔和彩色光雾，裁切在圆角容器内，零帧缓冲拷贝、静止 0% CPU。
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
    if reduce_motion || blobs.is_empty() || surface_w <= 2.0 || surface_h <= 2.0 {
        return div().into_any_element();
    }

    let pad = blur_px * 0.6;
    let s_l = surface_x - pad;
    let s_t = surface_y - pad;
    let s_r = surface_x + surface_w + pad;
    let s_b = surface_y + surface_h + pad;

    let mut nodes: Vec<AnyElement> = Vec::new();
    for b in blobs {
        if nodes.len() >= MAX_AMBIENT_BLOBS {
            break;
        }
        let b_r = b.x + b.w;
        let b_b = b.y + b.h;
        if b_r < s_l || b.x > s_r || b_b < s_t || b.y > s_b {
            continue;
        }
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

    if nodes.is_empty() {
        return div().into_any_element();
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
/// 将刚滚入星期列头 / 全天带背后的日程色块投影为两层递进虚化彩色云雾，再覆上从底到顶渐进乳白/石墨渐变玻璃幕布。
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
    let mut nodes: Vec<AnyElement> = Vec::new();
    if !reduce_motion && !blobs.is_empty() && header_w > 2.0 && header_h > 2.0 {
        let s_l = header_x - 24.0;
        let s_r = header_x + header_w + 24.0;
        let s_t = header_y - 24.0;
        let s_b = header_y + header_h + 14.0;
        let tint_alpha = if dark { 0.36 } else { 0.42 };

        for b in blobs {
            if nodes.len() >= MAX_AMBIENT_BLOBS {
                break;
            }
            if b.x + b.w < s_l || b.x > s_r || b.y + b.h < s_t || b.y > s_b {
                continue;
            }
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

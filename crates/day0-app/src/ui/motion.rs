use std::time::Duration;

use gpui_base::Spring;

/// Day0 统一物理弹簧与时序规范（复刻自 UI Library `CountryMenu` + Apple iOS 曲线）：
/// - `SPRING_CONTROL` (320ms, damping 1.0)：对齐 `cubic-bezier(.32, .72, 0, 1)`，用于分段胶囊滑块、开关、小按钮变形
/// - `SPRING_REEL`    (380ms, damping 0.96)：对齐 `LangReel` 原地生长胶囊、浮层入场、刻度尺展开
/// - `SPRING_OVER`    (220ms, damping 1.0)：对齐跟手悬停高亮底条 `over` 与刻度尺游标跟随
/// - `SPRING_PANEL`   (360ms, damping 1.0)：对齐左右侧栏、待办抽屉、议程速览面板平滑展开收起
pub const SPRING_CONTROL: Spring = Spring::new(Duration::from_millis(320)).with_damping(1.0);
pub const SPRING_REEL: Spring = Spring::new(Duration::from_millis(380)).with_damping(0.96);
pub const SPRING_OVER: Spring = Spring::new(Duration::from_millis(220)).with_damping(1.0);
pub const SPRING_PANEL: Spring = Spring::new(Duration::from_millis(360)).with_damping(1.0);

/// 国家剪影彩蛋与地球仪时序常量（严格保持原 `land.tsx` & `icons.tsx` 节奏）。
pub const LAND_WAIT: f32 = 0.10;
pub const LAND_STAY: f32 = 1.80;
pub const LAND_AWAY: f32 = 0.56;
pub const GLOBE_SPIN_SECS: f32 = 1.50;

pub fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    if (b - a).abs() < 1e-6 {
        return if v >= b { 1.0 } else { 0.0 };
    }
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 缓起无回弹曲线：`1 - (1 + 7.5t) * e^(-7.5t)`（源自 `land.tsx` `glide`）。
pub fn glide(t: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else {
        1.0 - (1.0 + t * 7.5) * (-t * 7.5).exp()
    }
}

/// 确定性伪随机分布（源自 `land.tsx` `chance`）。
pub fn chance(i: usize, k: usize) -> f32 {
    let v = ((i as f32) * 127.1 + (k as f32) * 311.7).sin() * 43758.5453;
    v - v.floor()
}

/// 整卡轻压回弹（源自 `country-menu.tsx` `720ms` card nudge），支持按 `strength` 缩放振幅。
pub fn card_nudge_y(elapsed: Option<f32>, strength: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    let Some(t) = elapsed else { return 0.0 };
    if t <= 0.0 || t >= 0.72 {
        return 0.0;
    }
    let u = t / 0.72;
    let raw = if u < 0.28 {
        2.0 * smoothstep(0.0, 0.28, u)
    } else if u < 0.66 {
        2.0 - 2.6 * smoothstep(0.28, 0.66, u)
    } else {
        -0.6 * (1.0 - smoothstep(0.66, 1.0, u))
    };
    raw * strength
}

/// 自下而上每行错开 45ms 轻轻抬升 `-3px` 再落回（源自 `country-menu.tsx` `560ms` row wave）。
pub fn row_wave_y(elapsed: Option<f32>, row_from_bottom: usize, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    let Some(t) = elapsed else { return 0.0 };
    let delay = 0.060 + row_from_bottom as f32 * 0.045;
    let dur = 0.560;
    let local = t - delay;
    if local <= 0.0 || local >= dur {
        return 0.0;
    }
    let u = local / dur;
    if u < 0.38 {
        -3.0 * smoothstep(0.0, 0.38, u)
    } else {
        -3.0 * (1.0 - smoothstep(0.38, 1.0, u))
    }
}

/// 轻盈级联入场（浮层/速览面板各分区错开 `step_secs` 沿 `glide` 上浮并淡入，遵守减弱动效）。
/// 返回 `(offset_y_px, opacity)`。
pub fn cascade_in(
    elapsed: Option<f32>,
    idx: usize,
    step_secs: f32,
    travel_px: f32,
    reduce_motion: bool,
) -> (f32, f32) {
    if reduce_motion {
        return (0.0, 1.0);
    }
    let Some(t) = elapsed else {
        return (0.0, 1.0);
    };
    let local = t - idx as f32 * step_secs;
    if local <= 0.0 {
        return (travel_px, 0.0);
    }
    let p = glide(local * 1.45).clamp(0.0, 1.0);
    let op = smoothstep(0.0, 0.18, local);
    ((1.0 - p) * travel_px, op)
}

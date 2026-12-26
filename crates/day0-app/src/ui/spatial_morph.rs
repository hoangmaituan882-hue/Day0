use std::f32::consts::{PI, TAU};
use std::time::Instant;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use day0_core::layout::month_grid_dates;

use crate::ui::motion::smoothstep;

/// 桌面端连续空间缩放变形的响应时间（秒），对应高频视图切换 ≤340ms 的紧致物理手感。
const MORPH_SPRING_RESPONSE_SECS: f32 = 0.30;
/// 离散点击 / 快捷键 / Alt+滚轮采用临界阻尼（零回弹过冲）。
const MORPH_DAMPING_DISCRETE: f32 = 1.0;
/// 触控板捏合松手继承指尖速度，采用轻度欠阻尼带来自然动量落地感。
const MORPH_DAMPING_GESTURE: f32 = 0.88;
/// 减弱动效模式下 160ms 纯线性透明度交叉淡入淡出。
const REDUCED_MOTION_FADE_SECS: f32 = 0.16;
/// 落地焦点高光脉冲时长（240ms）。
const FOCAL_PULSE_SECS: f32 = 0.24;
/// 网格下限橡皮筋阻力累积重置超时（220ms）。
const OVERSHOOT_RESET_SECS: f32 = 0.22;
/// 单帧物理步长上限，防止窗口休眠或偶发卡顿破坏数值稳定。
const MAX_STEP_DT_SECS: f32 = 0.05;

/// 连续空间变形几何矩形（相对主画布左上角的像素坐标系）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MorphRect {
    #[inline]
    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }

    #[inline]
    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }
}

/// 日 / 周时间轴 (`t = 0.0`) ↔ 月视图 (`t = 1.0`) 连续空间缩放变形状态与物理驱动器。
///
/// 所有位移、尺寸、圆角、霜雾与透明度全部派生自唯一标量 `t`，保证 1:1 跟手、
/// 速度交接与 100% 随时可打断无跳变。
#[derive(Clone, Debug)]
pub struct SpatialMorphState {
    /// 变形进度：`0.0` = Grid 时间轴，`1.0` = Month 月视图。
    pub t: f32,
    /// 当前进度速度（`dt / ds`）。
    pub velocity: f32,
    /// 弹簧目标值（`0.0` 或 `1.0`）。
    pub target: f32,
    /// 是否处于双层空间变形进行态（静止态严格为 `false`，零额外布局开销）。
    pub active: bool,
    /// 是否正由触控板捏合 1:1 实时驱动。
    pub dragging: bool,
    /// 是否由手势松手启动（选用 `0.88` 阻尼比继承指尖动量；离散触发选用 `1.0` 临界阻尼）。
    pub gesture_momentum: bool,
    /// 上一次物理步进或手势采样时间戳。
    pub last_tick: Instant,
    /// 空间锚定焦点日期。
    pub focal_date: NaiveDate,
    /// 变形期间锁定的月视图年份与月份（防止跨月周行在变形中途切月）。
    pub month_year: i32,
    pub month_num: u32,
    /// 变形期间锁定的网格视图起始锚定日期。
    pub grid_anchor: NaiveDate,
    /// 变形期间锁定的网格列数（`1..=14`）。
    pub grid_days_count: usize,
    /// 网格缩至最小密度后继续向内捏合的橡皮筋阻力累积量。
    pub pinch_overshoot: f32,
    /// 上一次橡皮筋阻力累积时间戳。
    pub pinch_overshoot_at: Option<Instant>,
    /// 变形落地后的 240ms 焦点日期柔和光环脉冲状态。
    pub focal_pulse: Option<(NaiveDate, Instant)>,
}

impl SpatialMorphState {
    pub fn new(initial_date: NaiveDate) -> Self {
        Self {
            t: 0.0,
            velocity: 0.0,
            target: 0.0,
            active: false,
            dragging: false,
            gesture_momentum: false,
            last_tick: Instant::now(),
            focal_date: initial_date,
            month_year: initial_date.year(),
            month_num: initial_date.month(),
            grid_anchor: initial_date,
            grid_days_count: 7,
            pinch_overshoot: 0.0,
            pinch_overshoot_at: None,
            focal_pulse: None,
        }
    }

    /// 离散触发（顶栏切换 / 快捷键 `M` / `Alt+滚轮` / 月视图双击日期）：
    /// - 若正在变形中途，直接从当前实时 `t` 与实时 `velocity` 无跳变接管转向；
    /// - 静止态则从对应端点 (`0.0` 或 `1.0`) 临界阻尼启动。
    #[allow(clippy::too_many_arguments)]
    pub fn start_discrete(
        &mut self,
        to_month: bool,
        focal_date: NaiveDate,
        month_year: i32,
        month_num: u32,
        grid_anchor: NaiveDate,
        days_count: usize,
        now: Instant,
    ) {
        if !self.active {
            self.t = if to_month { 0.0 } else { 1.0 };
            self.velocity = 0.0;
        }
        self.target = if to_month { 1.0 } else { 0.0 };
        self.active = true;
        self.dragging = false;
        self.gesture_momentum = false;
        self.last_tick = now;
        self.focal_date = focal_date;
        self.month_year = month_year;
        self.month_num = month_num.clamp(1, 12);
        self.grid_anchor = grid_anchor;
        self.grid_days_count = days_count.clamp(1, 14);
        self.pinch_overshoot = 0.0;
        self.pinch_overshoot_at = None;
        self.focal_pulse = None;
    }

    /// 触控板双指捏合 1:1 跟手接管 / 更新：
    /// - 若已有在途弹簧动画，立即空中捕获当前 `self.t` 转为跟手拖曳，不跳变、不重置焦点锚；
    /// - 若从静止进入，按 `start_from_month` 初始化起点与锚点，随后 1:1 增量推进并平滑估计速度。
    #[allow(clippy::too_many_arguments)]
    pub fn begin_or_update_gesture(
        &mut self,
        delta_t: f32,
        start_from_month: bool,
        focal_date: NaiveDate,
        month_year: i32,
        month_num: u32,
        grid_anchor: NaiveDate,
        days_count: usize,
        now: Instant,
    ) {
        if !delta_t.is_finite() {
            return;
        }
        let was_dragging = self.active && self.dragging;
        if !self.active {
            self.t = if start_from_month { 1.0 } else { 0.0 };
            self.velocity = 0.0;
            self.focal_date = focal_date;
            self.month_year = month_year;
            self.month_num = month_num.clamp(1, 12);
            self.grid_anchor = grid_anchor;
            self.grid_days_count = days_count.clamp(1, 14);
            self.last_tick = now;
            self.active = true;
            self.focal_pulse = None;
        }

        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32();
        let next_t = (self.t + delta_t).clamp(0.0, 1.0);
        let applied = next_t - self.t;

        if dt > 0.001 && dt < 0.25 {
            let inst_v = (applied / dt).clamp(-12.0, 12.0);
            self.velocity = if was_dragging {
                self.velocity * 0.55 + inst_v * 0.45
            } else {
                inst_v
            };
        } else if applied.abs() > 1e-5 {
            let inst_v = (applied / 0.016).clamp(-12.0, 12.0);
            self.velocity = if was_dragging {
                self.velocity * 0.65 + inst_v * 0.35
            } else {
                inst_v
            };
        }

        self.t = next_t;
        self.dragging = true;
        self.gesture_momentum = true;
        self.target = project_morph_target(self.t, self.velocity);
        self.last_tick = now;
    }

    /// 捏合松手或停手 140ms 防抖触发：按 Apple 动量投影决定落入月视图 (`true`) 或回到时间轴 (`false`)。
    pub fn release_gesture(&mut self, now: Instant) -> bool {
        if !self.active {
            return self.t >= 0.5;
        }
        let target = project_morph_target(self.t, self.velocity);
        self.target = target;
        self.dragging = false;
        self.gesture_momentum = true;
        self.last_tick = now;
        target >= 0.5
    }

    /// 系统取消触摸手势时无提交平滑弹回当前停留视图。
    pub fn cancel_gesture_back(&mut self, stay_month: bool, now: Instant) {
        if !self.active {
            return;
        }
        self.target = if stay_month { 1.0 } else { 0.0 };
        self.dragging = false;
        self.gesture_momentum = false;
        self.last_tick = now;
    }

    /// 切往年视图 / 议程 / 屏幕时间等非 Grid↔Month 视图时立即清理在途变形。
    pub fn cancel(&mut self) {
        self.active = false;
        self.dragging = false;
        self.gesture_momentum = false;
        self.velocity = 0.0;
        self.pinch_overshoot = 0.0;
        self.pinch_overshoot_at = None;
        self.focal_pulse = None;
    }

    /// 在最小行高阻力区累积向内捏合过冲（间隔超过 220ms 自动清零），返回最新累积量。
    pub fn accumulate_overshoot(&mut self, amount: f32, now: Instant) -> f32 {
        if !amount.is_finite() {
            return self.pinch_overshoot;
        }
        if self
            .pinch_overshoot_at
            .is_some_and(|prev| now.saturating_duration_since(prev).as_secs_f32() > OVERSHOOT_RESET_SECS)
        {
            self.pinch_overshoot = 0.0;
        }
        self.pinch_overshoot = (self.pinch_overshoot + amount.max(0.0)).min(2.0);
        self.pinch_overshoot_at = Some(now);
        self.pinch_overshoot
    }

    #[inline]
    pub fn reset_overshoot(&mut self) {
        self.pinch_overshoot = 0.0;
        self.pinch_overshoot_at = None;
    }

    /// 步进单帧物理弹簧（或减弱动效 160ms 线性渐变）。
    /// 返回 `true` 表示仍在动画需请求下一帧，`false` 表示已收敛（或由手指拖曳静止保持）。
    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> bool {
        if !self.active {
            return false;
        }
        if !self.t.is_finite() || !self.velocity.is_finite() {
            let safe_target = if self.target.is_finite() {
                self.target.clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.target = safe_target;
            self.t = safe_target;
            self.velocity = 0.0;
            self.active = false;
            self.dragging = false;
            self.gesture_momentum = false;
            return false;
        }
        if self.dragging {
            self.last_tick = now;
            return false;
        }

        let dt = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.0, MAX_STEP_DT_SECS);
        self.last_tick = now;

        if reduce_motion {
            let diff = self.target - self.t;
            let max_step = dt / REDUCED_MOTION_FADE_SECS;
            if diff.abs() <= max_step || diff.abs() < 0.002 {
                self.t = self.target;
                self.velocity = 0.0;
                self.active = false;
                self.dragging = false;
                self.gesture_momentum = false;
                self.focal_pulse = None;
                return false;
            }
            self.t = (self.t + diff.signum() * max_step).clamp(0.0, 1.0);
            self.velocity = 0.0;
            return true;
        }

        if dt > 0.0 {
            let omega = TAU / MORPH_SPRING_RESPONSE_SECS;
            let zeta = if self.gesture_momentum {
                MORPH_DAMPING_GESTURE
            } else {
                MORPH_DAMPING_DISCRETE
            };
            let x0 = self.t - self.target;
            let v0 = self.velocity;

            let (x_next, v_next) = if zeta >= 1.0 {
                // 临界阻尼解析解（零过冲、帧率无关、绝对稳定）
                let e = (-omega * dt).exp();
                let c = v0 + omega * x0;
                let x = (x0 + c * dt) * e;
                let v = (v0 - omega * c * dt) * e;
                (x, v)
            } else {
                // 欠阻尼解析解（`zeta = 0.88`，自然继承手势初速度落地）
                let wd = omega * (1.0 - zeta * zeta).sqrt();
                let e = (-zeta * omega * dt).exp();
                let c1 = x0;
                let c2 = (v0 + zeta * omega * x0) / wd;
                let (sin_t, cos_t) = (wd * dt).sin_cos();
                let x = e * (c1 * cos_t + c2 * sin_t);
                let v = e * ((c2 * wd - c1 * zeta * omega) * cos_t
                    - (c1 * wd + c2 * zeta * omega) * sin_t);
                (x, v)
            };

            self.t = self.target + x_next;
            self.velocity = v_next;
            if !self.t.is_finite() || !self.velocity.is_finite() {
                let safe_target = if self.target.is_finite() {
                    self.target.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.target = safe_target;
                self.t = safe_target;
                self.velocity = 0.0;
                self.active = false;
                self.dragging = false;
                self.gesture_momentum = false;
                return false;
            }
        }

        if (self.t - self.target).abs() < 0.0015 && self.velocity.abs() < 0.015 {
            self.t = self.target;
            self.velocity = 0.0;
            self.active = false;
            self.dragging = false;
            self.gesture_momentum = false;
            self.focal_pulse = Some((self.focal_date, now));
            return false;
        }

        true
    }

    /// 240ms 落地焦点柔和光环脉冲强度（`0.0..=1.0`），减弱动效或超时严格返回 `0.0`。
    pub fn focal_pulse_strength(&self, date: NaiveDate, reduce_motion: bool, now: Instant) -> f32 {
        if reduce_motion {
            return 0.0;
        }
        let Some((pulse_date, started_at)) = self.focal_pulse else {
            return 0.0;
        };
        if pulse_date != date {
            return 0.0;
        }
        let elapsed = now.saturating_duration_since(started_at).as_secs_f32();
        if elapsed < 0.0 || elapsed >= FOCAL_PULSE_SECS {
            return 0.0;
        }
        let u = (elapsed / FOCAL_PULSE_SECS).clamp(0.0, 1.0);
        ((PI * u).sin() * (1.0 - 0.35 * u)).clamp(0.0, 1.0)
    }

    pub fn has_active_focal_pulse(&self, reduce_motion: bool, now: Instant) -> bool {
        if reduce_motion {
            return false;
        }
        self.focal_pulse.is_some_and(|(_, started_at)| {
            now.saturating_duration_since(started_at).as_secs_f32() < FOCAL_PULSE_SECS
        })
    }

    pub fn prune_focal_pulse(&mut self, reduce_motion: bool, now: Instant) {
        if reduce_motion
            || self.focal_pulse.is_some_and(|(_, started_at)| {
                now.saturating_duration_since(started_at).as_secs_f32() >= FOCAL_PULSE_SECS
            })
        {
            self.focal_pulse = None;
        }
    }

    /// 变形期间是否由月视图主导（`t >= 0.5`），用于唯一写入 `glass_blobs` 消除毛玻璃闪烁。
    #[inline]
    pub fn is_month_dominant(&self) -> bool {
        self.t >= 0.5
    }

    /// 网格小时横线提前退场不透明度（`t ∈ [0.0, 0.42]` 淡至 0，避免压缩摩尔纹）。
    #[inline]
    pub fn hour_line_morph_alpha(&self) -> f32 {
        if !self.active {
            return 1.0;
        }
        1.0 - smoothstep(0.0, 0.42, self.t.clamp(0.0, 1.0))
    }

    /// 月视图底层透明度（`smoothstep(0.15, 0.80, t)`）。
    #[inline]
    pub fn month_opacity(&self) -> f32 {
        smoothstep(0.15, 0.80, self.t.clamp(0.0, 1.0))
    }

    /// 前景时间轴外壳透明度（`1.0 - smoothstep(0.72, 1.0, t)`）。
    #[inline]
    pub fn grid_opacity(&self) -> f32 {
        1.0 - smoothstep(0.72, 1.0, self.t.clamp(0.0, 1.0))
    }

    /// Liquid Glass 焦平面霜雾透明度（中点 `t = 0.5` 达峰值，两端严格归零）。
    #[inline]
    pub fn frost_veil_alpha(&self, dark: bool) -> f32 {
        let tc = self.t.clamp(0.0, 1.0);
        4.0 * tc * (1.0 - tc) * if dark { 0.10 } else { 0.14 }
    }
}

/// 生成按任意 `week_start` 对齐的月网格日期（周一对齐直接复用 `day0_core::layout::month_grid_dates`）。
fn month_grid_dates_aligned(month_year: i32, month_num: u32, week_start: Weekday) -> Vec<NaiveDate> {
    if week_start == Weekday::Mon {
        return month_grid_dates(month_year, month_num);
    }
    let clamped_year = month_year.clamp(1, 9999);
    let clamped_month = month_num.clamp(1, 12);
    let first = NaiveDate::from_ymd_opt(clamped_year, clamped_month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("2026-01-01 valid"));
    let (ny, nm) = if first.month() == 12 {
        (first.year() + 1, 1)
    } else {
        (first.year(), first.month() + 1)
    };
    let next_month_first =
        NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(first + Duration::days(31));
    let last = next_month_first - Duration::days(1);

    let ws = week_start.num_days_from_monday() as i64;
    let lead = (first.weekday().num_days_from_monday() as i64 - ws).rem_euclid(7);
    let start = first - Duration::days(lead);
    let last_col = (last.weekday().num_days_from_monday() as i64 - ws).rem_euclid(7);
    let trail = 6 - last_col;
    let end = last + Duration::days(trail);

    let count = ((end - start).num_days() + 1).max(28) as usize;
    (0..count)
        .map(|i| start + Duration::days(i as i64))
        .collect()
}

/// 计算 `focal_date` 在目标月视图中的精确焦点矩形：
/// - `days_count == 1`：单日单元格 `(col_idx * col_w, weekday_hdr_h + row_idx * row_h, col_w, row_h)`；
/// - `days_count >= 3`（及所有多日视图）：整周横行 `(0.0, weekday_hdr_h + row_idx * row_h, canvas_w, row_h)`；
/// - 若 `focal_date` 不在月网格内则优雅回退至居中格/居中行，且对零/极小/非法尺寸安全保护。
#[allow(clippy::too_many_arguments)]
pub fn compute_focal_rect(
    focal_date: NaiveDate,
    month_year: i32,
    month_num: u32,
    week_start: Weekday,
    canvas_w: f32,
    canvas_h: f32,
    weekday_hdr_h: f32,
    days_count: usize,
) -> MorphRect {
    let safe_w = if canvas_w.is_finite() {
        canvas_w.max(1.0)
    } else {
        1.0
    };
    let safe_hdr = if weekday_hdr_h.is_finite() {
        weekday_hdr_h.max(0.0)
    } else {
        0.0
    };
    let safe_h = if canvas_h.is_finite() {
        canvas_h.max(safe_hdr + 1.0)
    } else {
        safe_hdr + 1.0
    };
    let body_h = (safe_h - safe_hdr).max(1.0);

    let grid = month_grid_dates_aligned(month_year, month_num, week_start);
    let weeks = (grid.len() / 7).max(1);
    let col_w = (safe_w / 7.0).max(1.0);
    let row_h = (body_h / weeks as f32).max(1.0);

    let (row_idx, col_idx) = match grid.iter().position(|&d| d == focal_date) {
        Some(idx) => (idx / 7, idx % 7),
        None => (weeks / 2, 3),
    };

    let y = safe_hdr + row_idx as f32 * row_h;
    if days_count <= 1 {
        MorphRect {
            x: col_idx as f32 * col_w,
            y,
            w: col_w,
            h: row_h,
        }
    } else {
        MorphRect {
            x: 0.0,
            y,
            w: safe_w,
            h: row_h,
        }
    }
}

/// 线性插值全画布视口与月视图焦点矩形（保留微小物理过冲手感并保证宽高严格 `>= 1.0`）。
pub fn interpolate_rect(viewport: MorphRect, target: MorphRect, t: f32) -> MorphRect {
    let t = if t.is_finite() {
        t.clamp(-0.06, 1.06)
    } else {
        0.0
    };
    MorphRect {
        x: viewport.x + (target.x - viewport.x) * t,
        y: viewport.y + (target.y - viewport.y) * t,
        w: (viewport.w + (target.w - viewport.w) * t).max(1.0),
        h: (viewport.h + (target.h - viewport.h) * t).max(1.0),
    }
}

/// 计算月视图底层围绕 `focal` 中心点由 `1.06 → 1.00` 温和微缩落位的几何矩形（配合 `overflow_hidden` 零矩阵开销）。
pub fn month_underlay_rect(viewport: MorphRect, focal: MorphRect, t_clamped: f32) -> MorphRect {
    let tc = t_clamped.clamp(0.0, 1.0);
    let scale = 1.0 + 0.06 * (1.0 - tc);
    let cx = focal.center_x();
    let cy = focal.center_y();
    MorphRect {
        x: viewport.x + cx * (1.0 - scale),
        y: viewport.y + cy * (1.0 - scale),
        w: (viewport.w * scale).max(1.0),
        h: (viewport.h * scale).max(1.0),
    }
}

/// iOS / macOS UIScrollView 风格渐进橡皮筋阻尼映射。
pub fn rubberband(overshoot: f32, dim: f32) -> f32 {
    if !overshoot.is_finite() || !dim.is_finite() || dim <= 1e-6 {
        return 0.0;
    }
    (overshoot * dim * 0.55) / (dim + 0.55 * overshoot.abs())
}

/// Apple 动量投影目标判定：按松手瞬间进度与速度预测 140ms 后落点。
pub fn project_morph_target(t: f32, velocity: f32) -> f32 {
    let proj = t + velocity * 0.14;
    if proj >= 0.5 { 1.0 } else { 0.0 }
}

/// 根据焦点日期与目标列数计算网格起始锚定日，确保焦点日始终落在可见列且 7/14 天与月视图周一列完美对齐。
pub fn compute_grid_anchor_for_focal(focal_date: NaiveDate, days_count: usize) -> NaiveDate {
    let count = days_count.clamp(1, 14);
    if count == 1 {
        return focal_date;
    }
    let dow = focal_date.weekday().num_days_from_monday() as i64;
    let mon = focal_date - Duration::days(dow);
    match count {
        7 | 8 | 14 => mon,
        5 => {
            if dow < 5 {
                mon
            } else {
                mon + Duration::days(2)
            }
        }
        _ => focal_date - Duration::days((count as i64 - 1) / 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration as StdDuration;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid test date")
    }

    fn approx(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn focal_rect_single_day_vs_week_row_monday_and_sunday_starts() {
        // 2026-06-01 is Monday (5-week Monday-start grid: Jun 1..Jul 5)
        let r_1d_mon = compute_focal_rect(d(2026, 6, 1), 2026, 6, Weekday::Mon, 700.0, 530.0, 30.0, 1);
        assert!(approx(r_1d_mon.x, 0.0, 1e-3));
        assert!(approx(r_1d_mon.y, 30.0, 1e-3));
        assert!(approx(r_1d_mon.w, 100.0, 1e-3));
        assert!(approx(r_1d_mon.h, 100.0, 1e-3));

        // 2026-06-18 is Thursday (row 2, col 3 in Monday-start)
        let r_1d_mid = compute_focal_rect(d(2026, 6, 18), 2026, 6, Weekday::Mon, 700.0, 530.0, 30.0, 1);
        assert!(approx(r_1d_mid.x, 300.0, 1e-3));
        assert!(approx(r_1d_mid.y, 230.0, 1e-3));
        assert!(approx(r_1d_mid.w, 100.0, 1e-3));
        assert!(approx(r_1d_mid.h, 100.0, 1e-3));

        // 5-day and 7-day morphs target the entire focal week row
        let r_5d = compute_focal_rect(d(2026, 6, 18), 2026, 6, Weekday::Mon, 700.0, 530.0, 30.0, 5);
        let r_7d = compute_focal_rect(d(2026, 6, 18), 2026, 6, Weekday::Mon, 700.0, 530.0, 30.0, 7);
        assert_eq!(r_5d, r_7d);
        assert!(approx(r_7d.x, 0.0, 1e-3));
        assert!(approx(r_7d.y, 230.0, 1e-3));
        assert!(approx(r_7d.w, 700.0, 1e-3));
        assert!(approx(r_7d.h, 100.0, 1e-3));

        // 2026-03-01 is Sunday:
        // - Under Monday-start: Mar 1 is row 0, col 6, spanning 6 weeks (Feb 23..Apr 5)
        let r_sun_in_mon_grid =
            compute_focal_rect(d(2026, 3, 1), 2026, 3, Weekday::Mon, 700.0, 630.0, 30.0, 1);
        assert!(approx(r_sun_in_mon_grid.x, 600.0, 1e-3));
        assert!(approx(r_sun_in_mon_grid.y, 30.0, 1e-3));
        assert!(approx(r_sun_in_mon_grid.h, 100.0, 1e-3));

        // - Under Sunday-start: Mar 1 is row 0, col 0, spanning 5 weeks (Mar 1..Apr 4)
        let r_sun_in_sun_grid =
            compute_focal_rect(d(2026, 3, 1), 2026, 3, Weekday::Sun, 700.0, 530.0, 30.0, 1);
        assert!(approx(r_sun_in_sun_grid.x, 0.0, 1e-3));
        assert!(approx(r_sun_in_sun_grid.y, 30.0, 1e-3));
        assert!(approx(r_sun_in_sun_grid.h, 100.0, 1e-3));

        // Boundary date outside month grid falls back safely to center cell/row
        let r_out_1d = compute_focal_rect(d(2025, 1, 15), 2026, 6, Weekday::Mon, 700.0, 530.0, 30.0, 1);
        assert!(approx(r_out_1d.x, 300.0, 1e-3));
        assert!(approx(r_out_1d.y, 230.0, 1e-3));

        // Tiny / zero dimensions never panic or produce NaN
        let r_tiny = compute_focal_rect(d(2026, 6, 15), 2026, 6, Weekday::Mon, 0.0, 0.0, 30.0, 1);
        assert!(r_tiny.w >= 1.0 && r_tiny.h >= 1.0 && r_tiny.x.is_finite() && r_tiny.y.is_finite());
    }

    #[test]
    fn rubberband_monotonicity_symmetry_and_bounds() {
        let dim = 200.0;
        assert_eq!(rubberband(0.0, dim), 0.0);
        assert_eq!(rubberband(50.0, 0.0), 0.0);

        let samples = [1.0, 10.0, 50.0, 200.0, 1000.0, 100_000.0];
        let mut prev = 0.0;
        for s in samples {
            let v = rubberband(s, dim);
            assert!(v > prev, "rubberband must be strictly increasing");
            assert!(v < dim, "rubberband must stay strictly below dim");
            assert!(approx(rubberband(-s, dim), -v, 1e-5));
            prev = v;
        }
    }

    #[test]
    fn momentum_projection_matches_apple_thresholds() {
        assert_eq!(project_morph_target(0.35, 2.0), 1.0);
        assert_eq!(project_morph_target(0.65, -2.0), 0.0);
        assert_eq!(project_morph_target(0.49, 0.0), 0.0);
        assert_eq!(project_morph_target(0.50, 0.0), 1.0);
        assert_eq!(project_morph_target(0.20, 0.5), 0.0);
        assert_eq!(project_morph_target(0.80, -0.5), 1.0);
    }

    #[test]
    fn mid_flight_interruption_and_reversal_is_continuous() {
        let t0 = Instant::now();
        let focal = d(2026, 4, 15);
        let mut m = SpatialMorphState::new(focal);
        m.start_discrete(true, focal, 2026, 4, d(2026, 4, 13), 7, t0);

        // Advance frame-by-frame until t crosses ~0.35
        let mut now = t0;
        while m.active && m.t < 0.35 {
            now += StdDuration::from_millis(8);
            m.step(now, false);
        }
        let live_t = m.t;
        let live_v = m.velocity;
        assert!(live_t >= 0.30 && live_t < 0.65, "expected mid-flight t, got {live_t}");
        assert!(live_v > 0.5, "expected positive live velocity, got {live_v}");

        // Interrupt mid-flight and reverse back toward Grid (0.0)
        m.start_discrete(false, focal, 2026, 4, d(2026, 4, 13), 7, now);
        assert!(m.active);
        assert_eq!(m.target, 0.0);
        assert_eq!(m.t, live_t, "reversal must preserve exact live t without jumping");
        assert_eq!(m.velocity, live_v, "reversal must preserve exact live velocity");

        // Step until settled back at 0.0
        let mut frames = 0;
        while m.step(now + StdDuration::from_millis(8), false) {
            now += StdDuration::from_millis(8);
            frames += 1;
            assert!(frames < 200, "spring must settle promptly");
        }
        now += StdDuration::from_millis(8);
        assert!(!m.active);
        assert_eq!(m.t, 0.0);
        assert_eq!(m.velocity, 0.0);
        assert!(m.focal_pulse.is_some());
        // Pulse peaks around mid-240ms and decays to 0 after 240ms
        let mid_pulse = m.focal_pulse_strength(focal, false, now + StdDuration::from_millis(100));
        assert!(mid_pulse > 0.5);
        assert_eq!(
            m.focal_pulse_strength(focal, false, now + StdDuration::from_millis(250)),
            0.0
        );
        assert_eq!(
            m.focal_pulse_strength(focal, true, now + StdDuration::from_millis(100)),
            0.0
        );
    }

    #[test]
    fn gesture_catch_mid_flight_and_release_with_momentum() {
        let t0 = Instant::now();
        let focal = d(2026, 5, 10);
        let mut m = SpatialMorphState::new(focal);
        m.start_discrete(true, focal, 2026, 5, d(2026, 5, 4), 7, t0);

        let t1 = t0 + StdDuration::from_millis(40);
        m.step(t1, false);
        let caught_t = m.t;
        assert!(caught_t > 0.05 && caught_t < 0.7);

        // User catches mid-air with fingers and flings toward Month
        let t2 = t1 + StdDuration::from_millis(16);
        m.begin_or_update_gesture(0.08, false, focal, 2026, 5, d(2026, 5, 4), 7, t2);
        assert!(m.dragging);
        assert!(approx(m.t, (caught_t + 0.08).min(1.0), 1e-4));
        assert!(m.velocity > 1.0);

        let commit_month = m.release_gesture(t2);
        assert!(commit_month);
        assert!(!m.dragging);
        assert!(m.gesture_momentum);

        let mut now = t2;
        let mut frames = 0;
        while m.step(now + StdDuration::from_millis(8), false) {
            now += StdDuration::from_millis(8);
            frames += 1;
            assert!(frames < 240, "underdamped gesture spring must settle promptly");
        }
        assert!(!m.active);
        assert_eq!(m.t, 1.0);
    }

    #[test]
    fn reduced_motion_linear_fade_settles_in_160ms_without_overshoot() {
        let t0 = Instant::now();
        let focal = d(2026, 4, 20);
        let mut m = SpatialMorphState::new(focal);
        m.start_discrete(true, focal, 2026, 4, d(2026, 4, 20), 1, t0);

        // After 80ms (halfway through 160ms)
        let t_half = t0 + StdDuration::from_millis(80);
        let still = m.step(t_half, true);
        assert!(still);
        // dt was clamped to 50ms per single step, so step in 20ms increments for exact 160ms test
        let mut m2 = SpatialMorphState::new(focal);
        m2.start_discrete(true, focal, 2026, 4, d(2026, 4, 20), 1, t0);
        let mut now = t0;
        for step_idx in 1..=7 {
            now += StdDuration::from_millis(20);
            let running = m2.step(now, true);
            assert!(running, "should still be fading at {}ms", step_idx * 20);
            assert!(approx(m2.t, (step_idx as f32 * 20.0) / 160.0, 0.01));
            assert!(m2.t >= 0.0 && m2.t <= 1.0);
        }
        now += StdDuration::from_millis(20); // 160ms total
        let running = m2.step(now, true);
        assert!(!running);
        assert!(!m2.active);
        assert_eq!(m2.t, 1.0);
        assert_eq!(m2.focal_pulse, None);
    }

    #[test]
    fn month_underlay_keeps_focal_center_fixed_and_settles_flush() {
        let vp = MorphRect {
            x: 0.0,
            y: 0.0,
            w: 1000.0,
            h: 600.0,
        };
        let focal = MorphRect {
            x: 200.0,
            y: 150.0,
            w: 140.0,
            h: 100.0,
        };
        let r0 = month_underlay_rect(vp, focal, 0.0);
        assert!(approx(r0.w, 1060.0, 1e-3));
        assert!(approx(r0.h, 636.0, 1e-3));
        // Focal center in unscaled coordinates (cx, cy) maps back to exact (cx, cy)
        assert!(approx(r0.x + focal.center_x() * 1.06, focal.center_x(), 1e-3));
        assert!(approx(r0.y + focal.center_y() * 1.06, focal.center_y(), 1e-3));

        let r1 = month_underlay_rect(vp, focal, 1.0);
        assert_eq!(r1, vp);
    }

    #[test]
    fn grid_anchor_for_focal_always_contains_focal_date() {
        let dates = [
            d(2026, 4, 13), // Mon
            d(2026, 4, 15), // Wed
            d(2026, 4, 17), // Fri
            d(2026, 4, 18), // Sat
            d(2026, 4, 19), // Sun
        ];
        for focal in dates {
            for count in 1..=14 {
                let anchor = compute_grid_anchor_for_focal(focal, count);
                let end = anchor + Duration::days(count as i64 - 1);
                assert!(
                    focal >= anchor && focal <= end,
                    "focal {focal} not in [{anchor}..={end}] for count={count}"
                );
            }
        }
    }

    #[test]
    fn non_finite_delta_never_poisons_morph_or_locks_active() {
        let t0 = Instant::now();
        let focal = d(2026, 4, 15);
        let mut m = SpatialMorphState::new(focal);

        // Non-finite gesture deltas are ignored cleanly from idle state
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            m.begin_or_update_gesture(bad, false, focal, 2026, 4, d(2026, 4, 13), 7, t0);
            assert!(!m.active);
            assert!(!m.dragging);
            assert!(m.t.is_finite() && m.velocity.is_finite());
            assert_eq!(m.accumulate_overshoot(bad, t0), 0.0);
        }

        // Non-finite gesture deltas mid-gesture do not corrupt t or velocity
        m.begin_or_update_gesture(0.30, false, focal, 2026, 4, d(2026, 4, 13), 7, t0);
        let saved_t = m.t;
        let saved_v = m.velocity;
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            m.begin_or_update_gesture(
                bad,
                false,
                focal,
                2026,
                4,
                d(2026, 4, 13),
                7,
                t0 + StdDuration::from_millis(16),
            );
            assert_eq!(m.t, saved_t);
            assert_eq!(m.velocity, saved_v);
        }

        // If state is ever externally poisoned with NaN/Inf, step() resets cleanly and unlocks active
        m.dragging = false;
        m.target = 1.0;
        m.t = f32::NAN;
        m.velocity = f32::INFINITY;
        let still_running = m.step(t0 + StdDuration::from_millis(32), false);
        assert!(!still_running);
        assert!(!m.active);
        assert!(!m.dragging);
        assert_eq!(m.t, 1.0);
        assert_eq!(m.velocity, 0.0);
    }
}

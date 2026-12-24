use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Instant;

use chrono::NaiveDate;
use gpui::{
    AnyElement, Bounds, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled,
    Window, canvas, div, point, px,
};

use day0_core::model::{CalendarColor, format_minutes};

use crate::ui::motion::NumericRollBank;

/// 拖拽激活期：对重叠事件簇重排子列，使被拖拽（或刚落位）的卡片始终位于最右列，
/// 其余静止卡片左缘纹丝不动地锚定在左侧时间槽旁，仅右缘平滑内收，杜绝左右跳位混乱。
pub fn rebalance_preferred_right(
    blocks: &mut [day0_core::layout::PlacedGridBlock],
    prefer_right_id: Option<&str>,
) {
    let Some(pref_id) = prefer_right_id else {
        return;
    };
    let Some(pref_idx) = blocks.iter().position(|b| match &b.kind {
        day0_core::layout::GridBlockKind::Event { event } => event.id == pref_id,
        _ => false,
    }) else {
        return;
    };
    let total_cols = blocks[pref_idx].sub_cols;
    if total_cols <= 1 {
        return;
    }
    let target_col = total_cols - 1;
    let cur_col = blocks[pref_idx].sub_col;
    if cur_col == target_col {
        return;
    }

    let mut in_cluster = vec![false; blocks.len()];
    in_cluster[pref_idx] = true;
    loop {
        let mut added = false;
        for i in 0..blocks.len() {
            if in_cluster[i] {
                continue;
            }
            let overlaps = (0..blocks.len()).any(|j| {
                in_cluster[j]
                    && blocks[i].start_min < blocks[j].end_min
                    && blocks[j].start_min < blocks[i].end_min
            });
            if overlaps {
                in_cluster[i] = true;
                added = true;
            }
        }
        if !added {
            break;
        }
    }

    let mut others: Vec<usize> = (0..blocks.len())
        .filter(|&i| in_cluster[i] && i != pref_idx)
        .collect();
    others.sort_by_key(|&i| (blocks[i].start_min, std::cmp::Reverse(blocks[i].end_min)));

    let mut col_ends = vec![0_u16; total_cols.saturating_sub(1)];
    let mut can_pack_left = true;
    let mut assigned: Vec<(usize, usize)> = Vec::with_capacity(others.len());
    for idx in others {
        let s = blocks[idx].start_min;
        let e = blocks[idx].end_min;
        if let Some(c) = col_ends.iter().position(|&end_m| end_m <= s) {
            col_ends[c] = e;
            assigned.push((idx, c));
        } else {
            can_pack_left = false;
            break;
        }
    }

    if can_pack_left {
        blocks[pref_idx].sub_col = target_col;
        for (idx, col) in assigned {
            blocks[idx].sub_col = col;
        }
    } else {
        for (i, blk) in blocks.iter_mut().enumerate() {
            if !in_cluster[i] {
                continue;
            }
            if blk.sub_col == cur_col {
                blk.sub_col = target_col;
            } else if blk.sub_col == target_col {
                blk.sub_col = cur_col;
            }
        }
    }
}

/// 单张卡片的 4 自由度临界阻尼弹簧几何状态（用于冲突分列实时优雅避让）。
#[derive(Clone, Copy, Debug)]
pub struct CardSpringGeom {
    pub left_pct: f32,
    pub left_vel: f32,
    pub width_pct: f32,
    pub width_vel: f32,
    pub top: f32,
    pub top_vel: f32,
    pub height: f32,
    pub height_vel: f32,
    last_seen_gen: u64,
}

impl CardSpringGeom {
    pub fn snapped(left_pct: f32, width_pct: f32, top: f32, height: f32) -> Self {
        Self {
            left_pct,
            left_vel: 0.0,
            width_pct,
            width_vel: 0.0,
            top,
            top_vel: 0.0,
            height,
            height_vel: 0.0,
            last_seen_gen: 0,
        }
    }

    #[inline]
    fn is_animating(&self) -> bool {
        self.left_vel.abs() >= 0.001
            || self.width_vel.abs() >= 0.001
            || self.top_vel.abs() >= 0.001
            || self.height_vel.abs() >= 0.001
    }
}

/// 临界阻尼弹簧解析步进（苹果 WWDC `damping = 1.0`，零过冲、可任意中断重定向）。
#[inline]
pub fn step_critically_damped(
    pos: &mut f32,
    vel: &mut f32,
    target: f32,
    omega: f32,
    dt: f32,
) -> bool {
    let x0 = *pos - target;
    if x0.abs() < 0.0005 && vel.abs() < 0.001 {
        *pos = target;
        *vel = 0.0;
        return false;
    }
    let exp = (-omega * dt).exp();
    let v0 = *vel;
    let next_x = (x0 + (v0 + omega * x0) * dt) * exp;
    let next_v = (v0 - (v0 + omega * x0) * omega * dt) * exp;
    *pos = target + next_x;
    *vel = next_v;
    next_x.abs() >= 0.0005 || next_v.abs() >= 0.001
}

/// 网格卡片弹簧流布局缓存：仅在产生位移动画时请求帧刷新，静止时零 CPU 开销；
/// 内置帧代龄清理与日期窗口裁剪，杜绝长周期翻周/翻月导致缓存无限膨胀。
#[derive(Default)]
pub struct CardFlowAnimator {
    pub map: HashMap<(String, NaiveDate), CardSpringGeom>,
    pub last_tick: Option<Instant>,
    frame_gen: u64,
    last_sweep_gen: u64,
}

impl CardFlowAnimator {
    #[allow(clippy::too_many_arguments)]
    pub fn step_card(
        &mut self,
        key: (String, NaiveDate),
        target_left: f32,
        target_width: f32,
        target_top: f32,
        target_height: f32,
        dt: f32,
        is_dragged: bool,
        snap_vertical: bool,
    ) -> (f32, f32, f32, f32, bool) {
        let cur_gen = self.frame_gen;
        let entry = self
            .map
            .entry(key)
            .or_insert_with(|| {
                CardSpringGeom::snapped(target_left, target_width, target_top, target_height)
            });
        entry.last_seen_gen = cur_gen;

        let moving_l = step_critically_damped(
            &mut entry.left_pct,
            &mut entry.left_vel,
            target_left,
            21.0,
            dt,
        );
        let moving_w = step_critically_damped(
            &mut entry.width_pct,
            &mut entry.width_vel,
            target_width,
            21.0,
            dt,
        );

        let (moving_t, moving_h) = if snap_vertical {
            // 密度缩放弹簧驱动期间，卡片纵坐标/高度与小时线、红线 1:1 严格锁帧同步，杜绝二次弹簧滞后
            entry.top = target_top;
            entry.top_vel = 0.0;
            entry.height = target_height;
            entry.height_vel = 0.0;
            (false, false)
        } else {
            let omega_v = if is_dragged { 30.0 } else { 22.0 };
            let mt = step_critically_damped(
                &mut entry.top,
                &mut entry.top_vel,
                target_top,
                omega_v,
                dt,
            );
            let mh = step_critically_damped(
                &mut entry.height,
                &mut entry.height_vel,
                target_height,
                omega_v,
                dt,
            );
            (mt, mh)
        };

        let moving = moving_l || moving_w || moving_t || moving_h;
        (
            entry.left_pct,
            entry.width_pct,
            entry.top,
            entry.height,
            moving,
        )
    }

    pub fn next_dt(&mut self) -> f32 {
        self.frame_gen = self.frame_gen.wrapping_add(1);
        if self.map.len() > 256 && self.frame_gen.wrapping_sub(self.last_sweep_gen) >= 16 {
            self.sweep_stale(64);
        }
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.032))
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);
        dt
    }

    pub fn clear_idle_clock(&mut self) {
        self.last_tick = None;
        if self.map.len() > 128 {
            self.sweep_stale(64);
        }
    }

    /// 裁剪可见日期窗口 `[min_day, max_day]` 之外的卡片弹簧缓存，并在静止或多余桶容量过大时自动缩容。
    #[allow(dead_code)]
    pub fn prune_outside(&mut self, min_day: NaiveDate, max_day: NaiveDate) {
        self.map
            .retain(|(_, day), _| *day >= min_day && *day <= max_day);
        let any_animating = self.map.values().any(CardSpringGeom::is_animating);
        if !any_animating && self.map.capacity() > 128 {
            self.map.shrink_to(self.map.len().max(64));
        } else if self.map.capacity() > 256 && self.map.len() * 2 < self.map.capacity() {
            self.map.shrink_to(128.max(self.map.len() * 2));
        }
    }

    fn sweep_stale(&mut self, max_age_frames: u64) {
        let cur_gen = self.frame_gen;
        self.last_sweep_gen = cur_gen;
        self.map
            .retain(|_, geom| cur_gen.wrapping_sub(geom.last_seen_gen) <= max_age_frames);
        if self.map.capacity() > 256 && self.map.len() * 2 < self.map.capacity() {
            self.map.shrink_to(128.max(self.map.len() * 2));
        }
    }
}

/// 卡片左缘精确几何（用于 G1 相切液态桥融接、防越界裁切以及弧线飞回时的深度没入坐标）。
#[derive(Clone, Copy, Debug)]
pub struct CardEdgeGeom {
    /// 卡片外框左边缘（网格内容坐标系）
    pub card_left: f32,
    /// 卡片外框顶边缘
    pub card_top: f32,
    /// 卡片外框底边缘
    pub card_bot: f32,
    /// 当前卡片样式是否为纯色块 (`CardStyle::Solid`)
    pub solid: bool,
    /// 附着端是否为底角（拉伸底边/向下拖拉新建时为 true；移动/拉伸顶边为 false）
    pub is_bottom: bool,
}

impl CardEdgeGeom {
    /// 液态桥在卡片侧的实际水平切入壁面坐标：
    /// - 纯色块：卡片外框左壁 `card_left`
    /// - 经典卡片：左侧 3px 圆角竖色条左壁 `card_left + 3.2`
    #[inline]
    pub fn wall_x(self) -> f32 {
        if self.solid {
            self.card_left
        } else {
            self.card_left + 3.2
        }
    }

    /// 液态水滴完全没入卡片内部（彻底隐没于同色体中）的吸收中心点。
    #[inline]
    pub fn absorb_point(self) -> (f32, f32) {
        let x = if self.solid {
            self.card_left + 7.5
        } else {
            self.card_left + 4.7
        };
        let inset = if self.solid { 7.0 } else { 5.5 };
        let lo = (self.card_top + inset).min((self.card_top + self.card_bot) * 0.5);
        let hi = (self.card_bot - inset).max((self.card_top + self.card_bot) * 0.5);
        let y = if self.is_bottom { hi } else { lo };
        (x, y)
    }

    /// 液态桥视觉中心高度（卡片顶角或底角内缩圆角半径处）。
    #[inline]
    pub fn corner_y(self) -> f32 {
        let inset = if self.solid { 6.5 } else { 5.5 };
        let lo = (self.card_top + inset).min((self.card_top + self.card_bot) * 0.5);
        let hi = (self.card_bot - inset).max((self.card_top + self.card_bot) * 0.5);
        if self.is_bottom { hi } else { lo }
    }
}

/// 液态时间胶囊物理状态机：
/// - 拖拽激活：水滴从卡片角/色条中挤出并飞抵时间轴，近距保留 G1 相切凹弧液态桥，远距断颈独立悬停；
/// - 释放瞬间：文字速隐、胶囊收束成水滴；近距沿液态桥原地吸回，远距沿上扬弧线加速飞返，
///   临近卡片时自动绽开相迎液态桥并深入卡片内部完全融没，零悬浮淡出残影。
#[derive(Clone, Debug)]
pub enum LiquidPillState {
    Hidden,
    Active {
        launch_at: Instant,
        gutter_y: f32,
        gutter_vel_y: f32,
        launch_from_x: f32,
        launch_from_y: f32,
        live_x: f32,
        live_y: f32,
        live_w: f32,
        edge: CardEdgeGeom,
        bridge_blend: f32,
        target_key: (String, NaiveDate),
        minutes: u16,
        color: CalendarColor,
    },
    Retracting {
        started_at: Instant,
        duration: f32,
        from_x: f32,
        from_y: f32,
        from_w: f32,
        edge: CardEdgeGeom,
        bridge_blend: f32,
        target_key: (String, NaiveDate),
        minutes: u16,
        color: CalendarColor,
    },
}

impl Default for LiquidPillState {
    fn default() -> Self {
        Self::Hidden
    }
}

/// 单帧评估出的液态胶囊可视化几何与融合参数。
#[derive(Clone, Copy, Debug)]
pub struct LiquidPillFrame {
    pub cx: f32,
    pub cy: f32,
    pub width: f32,
    pub height: f32,
    pub label_alpha: f32,
    pub body_alpha: f32,
    /// 物理投影强度（飞回触碰卡片前降至 0，使水滴顺滑沉入卡片平面而非浮在表面）
    pub shadow_alpha: f32,
    /// 投影垂直偏移（抛物线中段轻微拉高，落地贴平）
    pub shadow_y_lift: f32,
    /// 顶部高光强度（收缩融没前柔和消隐）
    pub specular_alpha: f32,
    /// 供时间轴整点文字做距离避让渐隐的强度（0..1）
    pub gutter_presence: f32,
    /// 若近距离粘连或飞回触达卡片磁吸区，提供精确卡片壁面几何绘制 G1 相切液态桥
    pub bridge_edge: Option<CardEdgeGeom>,
    /// 液态桥生长/收束柔和过渡系数（0..1）
    pub bridge_blend: f32,
    pub minutes: u16,
    pub color: CalendarColor,
    /// 当前附着卡片是否以饱和色块样式渲染（用于混合模式下按单卡匹配液态胶囊配色）
    pub solid: bool,
    pub still_animating: bool,
}

const PILL_FULL_H: f32 = 22.0;
const BRIDGE_BREAK_GAP: f32 = 36.0;
const LAUNCH_SECS: f32 = 0.23;

#[inline]
fn pill_target_width(minutes: u16) -> f32 {
    // 4 字符时刻（如 `6:15`）取 46px，5 字符时刻（如 `17:45`）取 50px，与 11px 粗体逐位数字居中饱满匹配
    if minutes >= 10 * 60 { 50.0 } else { 46.0 }
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn quad_bezier_pt(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
    )
}

#[inline]
fn cubic_bezier_pt(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    (
        uu * u * p0.0 + 3.0 * uu * t * p1.0 + 3.0 * u * tt * p2.0 + tt * t * p3.0,
        uu * u * p0.1 + 3.0 * uu * t * p1.1 + 3.0 * u * tt * p2.1 + tt * t * p3.1,
    )
}

/// 表面张力磁吸回程曲线：起飞柔和不突兀，中段轻盈掠弧，末段略带加速磁吸沉入卡片。
#[inline]
fn retract_flight_ease(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    0.64 * ease_in_out_cubic(x) + 0.36 * (x * x)
}

fn eval_retract_pos(from: (f32, f32), to: (f32, f32), raw_t: f32) -> (f32, f32, f32) {
    let u = retract_flight_ease(raw_t);
    let dist = (to.0 - from.0).hypot(to.1 - from.1).max(1.0);
    let arc_lift = if dist > 48.0 {
        -(dist * 0.105).clamp(16.0, 44.0)
    } else {
        0.0
    };
    // 控制点略偏终点（0.53），让远距弧线呈优雅降落切角滑入卡片角
    let ctrl = (
        from.0 + (to.0 - from.0) * 0.53,
        from.1 + (to.1 - from.1) * 0.48 + arc_lift,
    );
    let (cx, cy) = quad_bezier_pt(from, ctrl, to, u);
    (cx, cy, dist)
}

impl LiquidPillState {
    /// 若当前处于飞回融入阶段，返回目标卡片标识以实时追踪仍在弹簧回正中的卡片边缘。
    pub fn retracting_key(&self) -> Option<(&str, NaiveDate)> {
        match self {
            LiquidPillState::Retracting { target_key, .. } => {
                Some((target_key.0.as_str(), target_key.1))
            }
            _ => None,
        }
    }

    /// 返回当前液态胶囊正在绑定（拖拽中或正在吸回融入中）的卡片标识，用于锁定卡片颜色零色差。
    pub fn bound_key(&self) -> Option<(&str, NaiveDate)> {
        match self {
            LiquidPillState::Active { target_key, .. }
            | LiquidPillState::Retracting { target_key, .. } => {
                Some((target_key.0.as_str(), target_key.1))
            }
            LiquidPillState::Hidden => None,
        }
    }

    /// 开始释放回吸动画：保留原附着角（顶角或底角）与距离自适应时长，近距直接沿液态桥吸回，远距走弧线飞返融入。
    pub fn trigger_retract(&mut self) {
        if let LiquidPillState::Active {
            live_x,
            live_y,
            live_w,
            edge,
            bridge_blend,
            target_key,
            minutes,
            color,
            ..
        } = self.clone()
        {
            let (to_x, to_y) = edge.absorb_point();
            let dist = (to_x - live_x).hypot(to_y - live_y);
            let duration = if dist < 48.0 {
                0.20
            } else {
                (0.26 + (dist / 850.0) * 0.12).clamp(0.26, 0.38)
            };
            *self = LiquidPillState::Retracting {
                started_at: Instant::now(),
                duration,
                from_x: live_x,
                from_y: live_y,
                from_w: live_w.max(12.0),
                edge,
                bridge_blend,
                target_key,
                minutes,
                color,
            };
        }
    }

    /// 每帧同步活跃拖拽目标（及回程中卡片实时边缘）并评估胶囊几何。
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_frame(
        &mut self,
        active_target: Option<ActivePillTarget>,
        retract_live_edge: Option<CardEdgeGeom>,
        gutter_center_x: f32,
        dt: f32,
    ) -> Option<LiquidPillFrame> {
        if let Some(t) = active_target {
            match self {
                LiquidPillState::Active {
                    gutter_y,
                    gutter_vel_y,
                    edge,
                    target_key,
                    minutes,
                    color,
                    ..
                } => {
                    step_critically_damped(gutter_y, gutter_vel_y, t.target_y, 28.0, dt);
                    *edge = t.edge;
                    *target_key = t.target_key;
                    *minutes = t.minutes;
                    *color = t.color;
                }
                LiquidPillState::Retracting {
                    from_x,
                    from_y,
                    started_at,
                    duration,
                    edge,
                    bridge_blend,
                    ..
                } => {
                    // 可中断物理：飞回半途再次抓起卡片，从水滴当前弧线位置无缝反弹出
                    let raw_t = (started_at.elapsed().as_secs_f32() / *duration).clamp(0.0, 1.0);
                    let to = edge.absorb_point();
                    let (cur_x, cur_y, _) = eval_retract_pos((*from_x, *from_y), to, raw_t);
                    let prev_blend = *bridge_blend;
                    *self = LiquidPillState::Active {
                        launch_at: Instant::now(),
                        gutter_y: t.target_y,
                        gutter_vel_y: 0.0,
                        launch_from_x: cur_x,
                        launch_from_y: cur_y,
                        live_x: cur_x,
                        live_y: cur_y,
                        live_w: 12.0,
                        edge: t.edge,
                        bridge_blend: prev_blend,
                        target_key: t.target_key,
                        minutes: t.minutes,
                        color: t.color,
                    };
                }
                LiquidPillState::Hidden => {
                    let (ax, ay) = t.edge.absorb_point();
                    *self = LiquidPillState::Active {
                        launch_at: Instant::now(),
                        gutter_y: t.target_y,
                        gutter_vel_y: 0.0,
                        launch_from_x: ax,
                        launch_from_y: ay,
                        live_x: ax,
                        live_y: ay,
                        live_w: 12.0,
                        edge: t.edge,
                        bridge_blend: 0.0,
                        target_key: t.target_key,
                        minutes: t.minutes,
                        color: t.color,
                    };
                }
            }
        } else if matches!(self, LiquidPillState::Active { .. }) {
            self.trigger_retract();
        }

        match self {
            LiquidPillState::Hidden => None,
            LiquidPillState::Active {
                launch_at,
                gutter_y,
                gutter_vel_y,
                launch_from_x,
                launch_from_y,
                live_x,
                live_y,
                live_w,
                edge,
                bridge_blend,
                minutes,
                color,
                ..
            } => {
                let raw_t = (launch_at.elapsed().as_secs_f32() / LAUNCH_SECS).clamp(0.0, 1.0);
                let u = ease_out_cubic(raw_t);
                let dist = ((*launch_from_x - gutter_center_x).hypot(*launch_from_y - *gutter_y))
                    .max(1.0);
                let arc_lift = if dist > 54.0 {
                    -(dist * 0.08).clamp(12.0, 28.0)
                } else {
                    0.0
                };
                let ctrl = (
                    (*launch_from_x + gutter_center_x) * 0.5,
                    (*launch_from_y + *gutter_y) * 0.5 + arc_lift,
                );
                let (cx, cy) = quad_bezier_pt(
                    (*launch_from_x, *launch_from_y),
                    ctrl,
                    (gutter_center_x, *gutter_y),
                    u,
                );
                *live_x = cx;
                *live_y = cy;

                let inflate = ((u - 0.14) / 0.86).clamp(0.0, 1.0);
                let target_full_w = pill_target_width(*minutes);
                let width = if raw_t < 1.0 {
                    12.0 + (target_full_w - 12.0) * ease_out_cubic(inflate)
                } else {
                    // 4↔5 字符跨段（如 `9:45 ↔ 10:00`）柔和伸缩，杜绝宽幅硬跳
                    let mut next_w = *live_w + (target_full_w - *live_w) * (1.0 - (-24.0 * dt).exp());
                    if (next_w - target_full_w).abs() < 0.08 {
                        next_w = target_full_w;
                    }
                    next_w
                };
                *live_w = width;
                let height = 10.0 + (PILL_FULL_H - 10.0) * ease_out_cubic(inflate);
                let label_alpha = ((u - 0.30) / 0.52).clamp(0.0, 1.0);
                let gutter_presence = ((u - 0.32) / 0.68).clamp(0.0, 1.0);
                let shadow_alpha = smoothstep(0.08, 0.42, u);
                let specular_alpha = smoothstep(0.20, 0.72, u);

                let gap = edge.wall_x() - (cx + width * 0.5);
                let dy = (edge.corner_y() - cy).abs();
                let want_bridge = gap > -4.0 && gap < BRIDGE_BREAK_GAP && dy < 34.0;
                let blend_target = if want_bridge { 1.0_f32 } else { 0.0_f32 };
                let blend_rate = if want_bridge { 20.0 } else { 24.0 };
                *bridge_blend += (blend_target - *bridge_blend) * (1.0 - (-blend_rate * dt).exp());
                if (*bridge_blend - blend_target).abs() < 0.008 {
                    *bridge_blend = blend_target;
                }
                let bridge_edge = if *bridge_blend > 0.01 && gap > -4.0 && gap < BRIDGE_BREAK_GAP {
                    Some(*edge)
                } else {
                    None
                };

                let still_animating = raw_t < 1.0
                    || gutter_vel_y.abs() > 0.05
                    || (width - target_full_w).abs() > 0.08
                    || (*bridge_blend - blend_target).abs() > 0.01;
                Some(LiquidPillFrame {
                    cx,
                    cy,
                    width,
                    height,
                    label_alpha,
                    body_alpha: 1.0,
                    shadow_alpha,
                    shadow_y_lift: 2.0,
                    specular_alpha,
                    gutter_presence,
                    bridge_edge,
                    bridge_blend: *bridge_blend,
                    minutes: *minutes,
                    color: *color,
                    solid: edge.solid,
                    still_animating,
                })
            }
            LiquidPillState::Retracting {
                started_at,
                duration,
                from_x,
                from_y,
                from_w,
                edge,
                bridge_blend,
                minutes,
                color,
                ..
            } => {
                // 实时追踪卡片回正动画，杜绝飞返水滴落空或偏位
                if let Some(live_e) = retract_live_edge {
                    *edge = live_e;
                }
                let raw_t = started_at.elapsed().as_secs_f32() / *duration;
                if raw_t >= 1.0 {
                    *self = LiquidPillState::Hidden;
                    return None;
                }

                let to = edge.absorb_point();
                let (cx, cy, dist) = eval_retract_pos((*from_x, *from_y), to, raw_t);
                let is_far_arc = dist > 48.0;

                // 文字在起飞前 22% 干净退场，让水滴回归纯粹液态体
                let label_alpha = (1.0 - raw_t / 0.22).clamp(0.0, 1.0);

                // 分段液态收束：
                // 0.00..0.38：胶囊快速收缩成丰满水珠；
                // 0.38..0.76：飞行水珠保持清晰液态感（远距微拉伸）；
                // 0.76..1.00：深入卡片体内并缩融至与色条/圆角齐平。
                let (end_w, end_h) = if edge.solid {
                    (5.0_f32, 5.0_f32)
                } else {
                    (3.0_f32, 7.0_f32)
                };
                let start_w = *from_w;
                let (width, height) = if is_far_arc {
                    let s1 = ease_out_cubic((raw_t / 0.36).clamp(0.0, 1.0));
                    let s2 = smoothstep(0.72, 1.0, raw_t);
                    let mid_w = 15.0;
                    let mid_h = 11.5;
                    let w = (start_w + (mid_w - start_w) * s1) * (1.0 - s2) + end_w * s2;
                    let h = (PILL_FULL_H + (mid_h - PILL_FULL_H) * s1) * (1.0 - s2) + end_h * s2;
                    (w, h)
                } else {
                    let s = ease_out_cubic(raw_t);
                    let w = start_w + (end_w - start_w) * s;
                    let h = PILL_FULL_H + (end_h - PILL_FULL_H) * s;
                    (w, h)
                };

                // 触碰卡片前提前降落并消隐投影，水滴沉入卡片平面而非浮于卡片上方
                let shadow_alpha = if is_far_arc {
                    1.0 - smoothstep(0.56, 0.80, raw_t)
                } else {
                    1.0 - smoothstep(0.18, 0.64, raw_t)
                };
                let shadow_y_lift = if is_far_arc {
                    2.0 + 3.2 * (PI * raw_t).sin()
                } else {
                    2.0 * (1.0 - raw_t)
                };
                let specular_alpha = ((width - 13.0) / 18.0).clamp(0.0, 1.0);
                // 仅在彻底进入卡片内部后（88%..100%）柔顺收尾淡出，绝不在卡片外悬空渐隐
                let body_alpha = if raw_t > 0.88 {
                    (1.0 - (raw_t - 0.88) / 0.12).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let gutter_presence = (1.0 - raw_t / 0.38).clamp(0.0, 1.0);

                // 无论是近距原地吸回，还是远距弧线飞返刚进入磁吸区（gap < 36px），
                // 平滑生长相迎液态桥接住水滴，实现“亲吻—拉颈—完全吞没”的液态融并
                let gap = edge.wall_x() - (cx + width * 0.5);
                let dy = (edge.corner_y() - cy).abs();
                let want_bridge =
                    gap > -4.0 && gap < BRIDGE_BREAK_GAP && dy < 32.0 && raw_t < 0.88;
                let blend_target = if want_bridge { 1.0_f32 } else { 0.0_f32 };
                *bridge_blend += (blend_target - *bridge_blend) * (1.0 - (-22.0 * dt).exp());
                let bridge_edge = if *bridge_blend > 0.01 && gap > -4.0 && gap < BRIDGE_BREAK_GAP {
                    Some(*edge)
                } else {
                    None
                };

                Some(LiquidPillFrame {
                    cx,
                    cy,
                    width,
                    height,
                    label_alpha,
                    body_alpha,
                    shadow_alpha,
                    shadow_y_lift,
                    specular_alpha,
                    gutter_presence,
                    bridge_edge,
                    bridge_blend: *bridge_blend,
                    minutes: *minutes,
                    color: *color,
                    solid: edge.solid,
                    still_animating: true,
                })
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct ActivePillTarget {
    pub target_y: f32,
    pub edge: CardEdgeGeom,
    pub target_key: (String, NaiveDate),
    pub minutes: u16,
    pub color: CalendarColor,
}

fn paint_rrect(window: &mut Window, x: f32, y: f32, w: f32, h: f32, r: f32, color: Hsla) {
    if w <= 0.4 || h <= 0.4 || color.a <= 0.004 {
        return;
    }
    let rr = r.min(w * 0.5).min(h * 0.5);
    let mut b = PathBuilder::fill();
    let corners = [
        (x + w - rr, y + rr, -PI * 0.5, 0.0),
        (x + w - rr, y + h - rr, 0.0, PI * 0.5),
        (x + rr, y + h - rr, PI * 0.5, PI),
        (x + rr, y + rr, PI, PI * 1.5),
    ];
    let segs = 5;
    let mut first = true;
    for (cx, cy, a0, a1) in corners {
        for s in 0..=segs {
            let a = a0 + (a1 - a0) * (s as f32 / segs as f32);
            let pt = point(px(cx + a.cos() * rr), px(cy + a.sin() * rr));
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

/// 解析法 G1 相切三次贝塞尔液态桥：
/// - 胶囊侧严格沿右侧半圆帽切线平滑引出，零折角；
/// - 色块卡片 (`solid = true`)：内侧切入左壁面、外侧平滑相切于顶/底边圆角，严守 `[card_top, card_bot]` 绝不外凸突刺；
/// - 经典卡片 (`solid = false`)：精准融接进左侧 3px 圆角竖色条 `[card_top+4, card_bot-4]`，贴合色条上下圆帽与右壁，零越界零双线。
#[allow(clippy::too_many_arguments)]
fn paint_metaball_bridge(
    window: &mut Window,
    pill_cx: f32,
    pill_cy: f32,
    pill_w: f32,
    pill_h: f32,
    ox: f32,
    oy: f32,
    edge: CardEdgeGeom,
    bridge_blend: f32,
    color: Hsla,
) {
    let pr = (pill_h * 0.5).max(2.0);
    let rcx = pill_cx + (pill_w * 0.5 - pr).max(0.0);
    let pill_right = rcx + pr;
    let wall_x = ox + edge.wall_x();
    let card_top = oy + edge.card_top;
    let card_bot = oy + edge.card_bot;
    let card_h = (card_bot - card_top).max(12.0);

    let gap = wall_x - pill_right;
    if rcx >= wall_x - 1.5 || gap <= -4.0 || gap >= BRIDGE_BREAK_GAP {
        return;
    }

    // 随间距拉大平滑细颈断颈；随桥身生长系数 bridge_blend 柔和展开/吸合，杜绝闪现与反向折返
    let raw_k = (1.0 - (gap.max(0.0) / BRIDGE_BREAK_GAP)).clamp(0.0, 1.0);
    let blend = bridge_blend.clamp(0.0, 1.0);
    let k = raw_k * (0.38 + 0.62 * blend);
    let far_fade = smoothstep(0.0, 0.24, raw_k);
    let enter_fade = smoothstep(-4.0, 1.5, gap);
    let fill_col = color.alpha(color.a * far_fade * enter_fade * blend);
    if fill_col.a <= 0.004 {
        return;
    }

    // 卡片侧上下边界与内埋锚定几何：
    // - 纯色块：埋入卡片圆角内实现零抗锯齿发丝缝；
    // - 经典卡片：仅内埋至 3px 竖色条中轴线 (+1.5px)，任意 Windows DPI 下绝不戳出彩条右边缘露出硬直角！
    let (limit_top, limit_bot, corner_r, bury_x) = if edge.solid {
        let r = 6.5_f32.min(card_h * 0.45);
        (card_top, card_bot, r, wall_x + r + 2.5 * k)
    } else {
        let bt = (card_top + 4.0).min(card_top + card_h * 0.35);
        let bb = (card_bot - 4.0).max(card_bot - card_h * 0.35);
        let r = 1.4_f32.min((bb - bt) * 0.45);
        (bt, bb, r, wall_x + 1.5)
    };

    let span_eff = gap.max(2.0);
    let max_h1 = (pr * 0.72).max(1.5);
    let fillet_len = (if edge.solid { 11.5 } else { 10.5 }) * k;
    let steps = 16;

    // 根据是底角附着还是顶角附着构造互为镜像的 G1 相切上下轮廓（满足 Bernstein 单调不交保证）
    let (
        p_top,
        cp1_top,
        cp2_top,
        c_top,
        c_bot,
        cp2_bot,
        cp1_bot,
        p_bot,
        inner_top,
        inner_bot,
        arc_center,
        arc_start_a,
        arc_end_a,
    ) = if edge.is_bottom {
        // ── 底角附着（底边拉伸 / 拖拉新建）：上轮廓切入左壁，下轮廓平滑托平切入底边/色条底帽 ──
        let a_top = -(0.20 + 0.80 * k);
        let a_bot = 0.20 + 0.56 * k;
        let pt = (rcx + pr * a_top.cos(), pill_cy + pr * a_top.sin());
        let pb = (rcx + pr * a_bot.cos(), pill_cy + pr * a_bot.sin());

        // 胶囊帽切线：控制柄限幅在 pr*0.72 内，确保 cp1_t.y < pill_cy < cp1_b.y 恒成立零交叉
        let h1_top = (span_eff * 0.42 + 2.0 * k).clamp(1.5, max_h1);
        let h1_bot = (span_eff * 0.44 + 2.0 * k).clamp(1.5, max_h1);
        let cp1_t = (
            (pt.0 + (-a_top.sin()) * h1_top).min(wall_x),
            (pt.1 + a_top.cos() * h1_top).min(pill_cy - 0.8),
        );
        let cp1_b = (
            (pb.0 + a_bot.sin() * h1_bot).min(wall_x),
            (pb.1 + (-a_bot.cos()) * h1_bot).max(pill_cy + 0.8),
        );

        let y_join = (limit_bot - corner_r - fillet_len).max(limit_top + corner_r);
        let ct = (wall_x, y_join);
        let h2_top = ((limit_bot - y_join) * 0.52).clamp(2.0, 11.0);
        let cp2_t = (wall_x, (y_join + h2_top).min(limit_bot - 1.2));

        let cb_x = if edge.solid {
            wall_x + corner_r + 2.2 * k
        } else {
            wall_x + corner_r
        };
        let cb = (cb_x, limit_bot);
        let h2_bot = ((cb_x - pb.0) * 0.48).clamp(2.5, 13.0);
        let cp2_b = ((cb_x - h2_bot).max(pb.0), limit_bot);

        let in_t = (bury_x, y_join);
        let in_b = (bury_x, (limit_bot - corner_r).max(y_join));
        let arc_c: Option<(f32, f32)> = None;
        (
            pt,
            cp1_t,
            cp2_t,
            ct,
            cb,
            cp2_b,
            cp1_b,
            pb,
            in_t,
            in_b,
            arc_c,
            0.0_f32,
            PI * 0.5,
        )
    } else {
        // ── 顶角附着（拖拽移动 / 顶边拉伸）：上轮廓平滑切入顶边/色条顶帽，下轮廓切入左壁 ──
        let a_top = -(0.20 + 0.56 * k);
        let a_bot = 0.20 + 0.80 * k;
        let pt = (rcx + pr * a_top.cos(), pill_cy + pr * a_top.sin());
        let pb = (rcx + pr * a_bot.cos(), pill_cy + pr * a_bot.sin());

        let h1_top = (span_eff * 0.44 + 2.0 * k).clamp(1.5, max_h1);
        let h1_bot = (span_eff * 0.42 + 2.0 * k).clamp(1.5, max_h1);
        let cp1_t = (
            (pt.0 + (-a_top.sin()) * h1_top).min(wall_x),
            (pt.1 + a_top.cos() * h1_top).min(pill_cy - 0.8),
        );
        let cp1_b = (
            (pb.0 + a_bot.sin() * h1_bot).min(wall_x),
            (pb.1 + (-a_bot.cos()) * h1_bot).max(pill_cy + 0.8),
        );

        let ct_x = if edge.solid {
            wall_x + corner_r + 2.2 * k
        } else {
            wall_x + corner_r
        };
        let ct = (ct_x, limit_top);
        let h2_top = ((ct_x - pt.0) * 0.48).clamp(2.5, 13.0);
        let cp2_t = ((ct_x - h2_top).max(pt.0), limit_top);

        let y_join = (limit_top + corner_r + fillet_len).min(limit_bot - corner_r);
        let cb = (wall_x, y_join);
        let h2_bot = ((y_join - limit_top) * 0.52).clamp(2.0, 11.0);
        let cp2_b = (wall_x, (y_join - h2_bot).max(limit_top + 1.2));

        let in_t = (bury_x, (limit_top + corner_r).min(y_join));
        let in_b = (bury_x, y_join);
        let arc_c: Option<(f32, f32)> = None;
        (
            pt,
            cp1_t,
            cp2_t,
            ct,
            cb,
            cp2_b,
            cp1_b,
            pb,
            in_t,
            in_b,
            arc_c,
            -PI * 0.5,
            0.0_f32,
        )
    };

    let mut b = PathBuilder::fill();
    b.move_to(point(px(p_top.0), px(p_top.1)));
    // 上轮廓：胶囊上肩 -> 卡片上锚点
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = cubic_bezier_pt(p_top, cp1_top, cp2_top, c_top, t);
        b.line_to(point(px(x), px(y)));
    }
    // 卡片侧内埋闭合（经典卡片沿色条右壁与圆帽精确贴合，纯色块浅埋圆角内实现零抗锯齿缝隙）
    if edge.is_bottom {
        b.line_to(point(px(inner_top.0), px(inner_top.1)));
        b.line_to(point(px(inner_bot.0), px(inner_bot.1)));
        if let Some((acx, acy)) = arc_center {
            for i in 1..=4 {
                let a = arc_start_a + (arc_end_a - arc_start_a) * (i as f32 / 4.0);
                b.line_to(point(px(acx + a.cos() * corner_r), px(acy + a.sin() * corner_r)));
            }
        }
        b.line_to(point(px(c_bot.0), px(c_bot.1)));
    } else {
        if let Some((acx, acy)) = arc_center {
            for i in 1..=4 {
                let a = arc_start_a + (arc_end_a - arc_start_a) * (i as f32 / 4.0);
                b.line_to(point(px(acx + a.cos() * corner_r), px(acy + a.sin() * corner_r)));
            }
        }
        b.line_to(point(px(inner_top.0), px(inner_top.1)));
        b.line_to(point(px(inner_bot.0), px(inner_bot.1)));
        b.line_to(point(px(c_bot.0), px(c_bot.1)));
    }
    // 下轮廓：卡片下锚点 -> 胶囊下肩
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = cubic_bezier_pt(c_bot, cp2_bot, cp1_bot, p_bot, t);
        b.line_to(point(px(x), px(y)));
    }
    // 经胶囊右半圆圆心闭合，深埋于同色胶囊内彻底杜绝接缝
    b.line_to(point(px(rcx), px(pill_cy)));
    b.close();

    if let Ok(path) = b.build() {
        window.paint_path(path, fill_col);
    }
}

/// 渲染覆盖整个 24 小时滚动行的液态时间胶囊浮层（矢量水滴 + G1 液态桥 + 顶高光 + 投影 + Apple 滚动时刻字）。
#[allow(clippy::too_many_arguments)]
pub fn render_liquid_pill_overlay(
    frame: LiquidPillFrame,
    pill_bg: Hsla,
    pill_fg: Hsla,
    specular: Hsla,
    dark: bool,
    numeric_rolls: &NumericRollBank,
    reduce_motion: bool,
    window: &mut Window,
) -> AnyElement {
    let pill_left = frame.cx - frame.width * 0.5;
    let pill_top = frame.cy - frame.height * 0.5;
    let time_str = format_minutes(frame.minutes);
    let label_el = numeric_rolls.render(
        "liquid-pill-time",
        &time_str,
        frame.minutes as i32,
        11.0,
        15.0,
        FontWeight::BOLD,
        pill_fg,
        reduce_motion,
        window,
    );

    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let cx = ox + frame.cx;
                    let cy = oy + frame.cy;
                    let x = cx - frame.width * 0.5;
                    let y = cy - frame.height * 0.5;
                    let r = frame.height * 0.5;
                    let a = frame.body_alpha;

                    // 1. 柔和物理漫反射投影（飞返着陆前平滑消退至 0，无缝沉入卡片平面）
                    let sh_a = frame.shadow_alpha * a;
                    if sh_a > 0.01 {
                        let sh_base = if dark { 0.34 } else { 0.16 };
                        let lift = frame.shadow_y_lift;
                        paint_rrect(
                            window,
                            x - 1.0,
                            y + lift + 1.5,
                            frame.width + 2.0,
                            frame.height,
                            r + 1.0,
                            gpui::black().alpha(sh_base * 0.42 * sh_a),
                        );
                        paint_rrect(
                            window,
                            x,
                            y + lift,
                            frame.width,
                            frame.height,
                            r,
                            gpui::black().alpha(sh_base * 0.62 * sh_a),
                        );
                    }

                    // 2. 近距离 / 磁吸相迎 G1 相切凹弧液态桥（带柔和生长/收束过渡）
                    if let Some(edge) = frame.bridge_edge {
                        paint_metaball_bridge(
                            window,
                            cx,
                            cy,
                            frame.width,
                            frame.height,
                            ox,
                            oy,
                            edge,
                            frame.bridge_blend,
                            pill_bg.alpha(a),
                        );
                    }

                    // 3. 胶囊主色体
                    paint_rrect(window, x, y, frame.width, frame.height, r, pill_bg.alpha(a));

                    // 4. 顶部 1px 微亮内高光（随水滴收束柔和淡隐）
                    let spec_a = specular.a * frame.specular_alpha * a;
                    if frame.width > 14.0 && spec_a > 0.008 {
                        paint_rrect(
                            window,
                            x + 3.5,
                            y + 1.0,
                            (frame.width - 7.0).max(2.0),
                            1.5,
                            0.9,
                            specular.alpha(spec_a),
                        );
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .left(px(pill_left))
                .top(px(pill_top))
                .w(px(frame.width))
                .h(px(frame.height))
                .rounded(px(frame.height * 0.5))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .opacity(frame.label_alpha * frame.body_alpha)
                .child(label_el),
        )
        .into_any_element()
}

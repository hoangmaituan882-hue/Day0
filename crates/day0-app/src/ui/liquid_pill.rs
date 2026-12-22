use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Instant;

use chrono::NaiveDate;
use gpui::{
    AnyElement, Bounds, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled, Window,
    canvas, div, point, px,
};
use gpui_component::StyledExt;

use day0_core::model::{CalendarColor, format_minutes};

/// 拖拽激活期：对重叠事件簇重排子列，使被拖拽（或刚落位）的卡片始终位于最右列，
/// 其余静止卡片左缘纹丝不动地锚定在左侧时间槽旁，仅右缘平滑内收，杜绝左右跳位混乱。
pub fn rebalance_preferred_right(
    blocks: &mut [day0_core::layout::PlacedGridBlock],
    prefer_right_id: Option<&str>,
) {
    let Some(pref_id) = prefer_right_id else {
        return;
    };
    // 找到包含 pref_id 的连通重叠簇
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

    // 找出与 pref_idx 属于同一重叠簇的索引集合（通过区间连通扩展）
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

    // 将静止事件按贪心算法优先塞入左侧 0..(total_cols - 1) 列，pref_idx 固定置最右列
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
        // 回退：至少将 cur_col 与 target_col 互换，确保被拖卡落到最右列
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
        }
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

/// 网格卡片弹簧流布局缓存：仅在产生位移动画时请求帧刷新，静止时零 CPU 开销。
#[derive(Default)]
pub struct CardFlowAnimator {
    pub map: HashMap<(String, NaiveDate), CardSpringGeom>,
    pub last_tick: Option<Instant>,
}

impl CardFlowAnimator {
    /// 计算并步进指定卡片的弹簧几何；返回 `(left_pct, width_pct, top, height, still_animating)`。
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
    ) -> (f32, f32, f32, f32, bool) {
        let entry = self
            .map
            .entry(key)
            .or_insert_with(|| CardSpringGeom::snapped(target_left, target_width, target_top, target_height));

        // 水平列避让（left / width）：柔和苹果临界阻尼弹簧（约 280ms 落稳）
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

        // 纵向位置与高度：被拖拽卡高刚度水银滑移（平滑消除生硬 15m 阶梯跳变），非拖拽卡柔和跟进
        let omega_v = if is_dragged { 30.0 } else { 22.0 };
        let moving_t = step_critically_damped(
            &mut entry.top,
            &mut entry.top_vel,
            target_top,
            omega_v,
            dt,
        );
        let moving_h = step_critically_damped(
            &mut entry.height,
            &mut entry.height_vel,
            target_height,
            omega_v,
            dt,
        );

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
    }
}

/// 液态时间胶囊物理状态机：
/// - 拖拽激活：水滴从卡片角（左上 / 左下）挤出或弹射飞抵时间轴，近距保留凹弧液态拉丝桥，远距断颈独立悬停；
/// - 释放瞬间：文字速隐、水滴收缩，近距沿液态桥吸回，远距沿轻微上扬弧线飞越其他日程并融入卡片左上角。
#[derive(Clone, Debug)]
pub enum LiquidPillState {
    Hidden,
    Active {
        launch_at: Instant,
        /// 胶囊当前在时间槽的弹簧纵坐标
        gutter_y: f32,
        gutter_vel_y: f32,
        /// 胶囊起始弹出坐标（卡片左上或左下角）
        launch_from_x: f32,
        launch_from_y: f32,
        /// 最新渲染帧中胶囊实际屏幕中心（用于任意时刻中断/释放时无缝续接）
        live_x: f32,
        live_y: f32,
        /// 卡片当前实时锚点与左上角坐标（底边拉伸松手时依然飞回卡片左上角）
        card_anchor_x: f32,
        card_anchor_y: f32,
        card_top_left_x: f32,
        card_top_left_y: f32,
        minutes: u16,
        color: CalendarColor,
    },
    Retracting {
        started_at: Instant,
        from_x: f32,
        from_y: f32,
        to_x: f32,
        to_y: f32,
        minutes: u16,
        color: CalendarColor,
    },
}

impl Default for LiquidPillState {
    fn default() -> Self {
        Self::Hidden
    }
}

/// 单帧评估出的液态胶囊可视化几何与文字不透明度。
#[derive(Clone, Copy, Debug)]
pub struct LiquidPillFrame {
    pub cx: f32,
    pub cy: f32,
    pub width: f32,
    pub height: f32,
    pub label_alpha: f32,
    pub body_alpha: f32,
    /// 供时间轴整点文字做距离避让渐隐的强度（0..1）
    pub gutter_presence: f32,
    /// 若近距离粘连，给出卡片锚点坐标用于绘制凹弧形液态桥
    pub bridge_anchor: Option<(f32, f32)>,
    pub minutes: u16,
    pub color: CalendarColor,
    pub still_animating: bool,
}

const PILL_FULL_W: f32 = 46.0;
const PILL_FULL_H: f32 = 21.0;
const BRIDGE_BREAK_GAP: f32 = 38.0;
const LAUNCH_SECS: f32 = 0.24;
const RETRACT_SECS: f32 = 0.27;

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
fn quad_bezier_pt(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
    )
}

impl LiquidPillState {
    /// 开始释放回吸动画（无论拖拽在顶边、主体还是底边，均飞回卡片左上角）。
    pub fn trigger_retract(&mut self) {
        if let LiquidPillState::Active {
            live_x,
            live_y,
            card_top_left_x,
            card_top_left_y,
            minutes,
            color,
            ..
        } = *self
        {
            *self = LiquidPillState::Retracting {
                started_at: Instant::now(),
                from_x: live_x,
                from_y: live_y,
                to_x: card_top_left_x,
                to_y: card_top_left_y,
                minutes,
                color,
            };
        }
    }

    /// 每帧同步活跃拖拽目标并评估胶囊几何（返回 `None` 表示彻底隐藏）。
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_frame(
        &mut self,
        active_target: Option<ActivePillTarget>,
        gutter_center_x: f32,
        dt: f32,
    ) -> Option<LiquidPillFrame> {
        // 若外部有活跃拖拽目标，同步或初始化 Active 态
        if let Some(t) = active_target {
            match self {
                LiquidPillState::Active {
                    gutter_y,
                    gutter_vel_y,
                    card_anchor_x,
                    card_anchor_y,
                    card_top_left_x,
                    card_top_left_y,
                    minutes,
                    color,
                    ..
                } => {
                    step_critically_damped(gutter_y, gutter_vel_y, t.target_y, 28.0, dt);
                    *card_anchor_x = t.card_anchor_x;
                    *card_anchor_y = t.card_anchor_y;
                    *card_top_left_x = t.card_top_left_x;
                    *card_top_left_y = t.card_top_left_y;
                    *minutes = t.minutes;
                    *color = t.color;
                }
                LiquidPillState::Retracting { from_x, from_y, started_at, to_x, to_y, .. } => {
                    // 可中断物理：若用户在水滴飞回半途再次抓起卡片，直接从当前飞行点反弹出！
                    let p = (started_at.elapsed().as_secs_f32() / RETRACT_SECS).clamp(0.0, 1.0);
                    let cur_x = *from_x + (*to_x - *from_x) * ease_in_out_cubic(p);
                    let cur_y = *from_y + (*to_y - *from_y) * ease_in_out_cubic(p);
                    *self = LiquidPillState::Active {
                        launch_at: Instant::now(),
                        gutter_y: t.target_y,
                        gutter_vel_y: 0.0,
                        launch_from_x: cur_x,
                        launch_from_y: cur_y,
                        live_x: cur_x,
                        live_y: cur_y,
                        card_anchor_x: t.card_anchor_x,
                        card_anchor_y: t.card_anchor_y,
                        card_top_left_x: t.card_top_left_x,
                        card_top_left_y: t.card_top_left_y,
                        minutes: t.minutes,
                        color: t.color,
                    };
                }
                LiquidPillState::Hidden => {
                    *self = LiquidPillState::Active {
                        launch_at: Instant::now(),
                        gutter_y: t.target_y,
                        gutter_vel_y: 0.0,
                        launch_from_x: t.card_anchor_x,
                        launch_from_y: t.card_anchor_y,
                        live_x: t.card_anchor_x,
                        live_y: t.card_anchor_y,
                        card_anchor_x: t.card_anchor_x,
                        card_anchor_y: t.card_anchor_y,
                        card_top_left_x: t.card_top_left_x,
                        card_top_left_y: t.card_top_left_y,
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
                card_anchor_x,
                card_anchor_y,
                minutes,
                color,
                ..
            } => {
                let raw_t = (launch_at.elapsed().as_secs_f32() / LAUNCH_SECS).clamp(0.0, 1.0);
                let u = ease_out_cubic(raw_t);
                let dist = ((*launch_from_x - gutter_center_x).hypot(*launch_from_y - *gutter_y)).max(1.0);
                let arc_lift = if dist > 56.0 {
                    -(dist * 0.075).min(24.0)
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

                // 水滴起飞时从卡片圆角挤出，落地时间槽后平滑膨胀展开
                let inflate = ((u - 0.18) / 0.82).clamp(0.0, 1.0);
                let width = 16.0 + (PILL_FULL_W - 16.0) * ease_out_cubic(inflate);
                let height = 11.0 + (PILL_FULL_H - 11.0) * ease_out_cubic(inflate);
                let label_alpha = ((u - 0.32) / 0.55).clamp(0.0, 1.0);
                let gutter_presence = ((u - 0.35) / 0.65).clamp(0.0, 1.0);

                let gap = *card_anchor_x - (cx + width * 0.5);
                let dy = (*card_anchor_y - cy).abs();
                let bridge_anchor = if gap < BRIDGE_BREAK_GAP && dy < 32.0 {
                    Some((*card_anchor_x, *card_anchor_y))
                } else {
                    None
                };

                let still_animating = raw_t < 1.0 || gutter_vel_y.abs() > 0.05;
                Some(LiquidPillFrame {
                    cx,
                    cy,
                    width,
                    height,
                    label_alpha,
                    body_alpha: 1.0,
                    gutter_presence,
                    bridge_anchor,
                    minutes: *minutes,
                    color: *color,
                    still_animating,
                })
            }
            LiquidPillState::Retracting {
                started_at,
                from_x,
                from_y,
                to_x,
                to_y,
                minutes,
                color,
            } => {
                let raw_t = started_at.elapsed().as_secs_f32() / RETRACT_SECS;
                if raw_t >= 1.0 {
                    *self = LiquidPillState::Hidden;
                    return None;
                }
                let u = ease_in_out_cubic(raw_t);
                let dist = ((*to_x - *from_x).hypot(*to_y - *from_y)).max(1.0);
                let arc_lift = if dist > 56.0 {
                    -(dist * 0.09).min(28.0)
                } else {
                    0.0
                };
                let ctrl = (
                    (*from_x + *to_x) * 0.5,
                    (*from_y + *to_y) * 0.5 + arc_lift,
                );
                let (cx, cy) = quad_bezier_pt((*from_x, *from_y), ctrl, (*to_x, *to_y), u);

                // 文字先在首 24% 速隐，水滴在飞行中平滑缩成精致圆豆并没入卡片左上角
                let label_alpha = (1.0 - raw_t / 0.24).clamp(0.0, 1.0);
                let shrink = (raw_t / 0.85).clamp(0.0, 1.0);
                let width = PILL_FULL_W + (12.0 - PILL_FULL_W) * ease_out_cubic(shrink);
                let height = PILL_FULL_H + (10.0 - PILL_FULL_H) * ease_out_cubic(shrink);
                let body_alpha = if raw_t > 0.84 {
                    (1.0 - (raw_t - 0.84) / 0.16).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let gutter_presence = (1.0 - raw_t / 0.45).clamp(0.0, 1.0);

                let gap = *to_x - (cx + width * 0.5);
                let dy = (*to_y - cy).abs();
                let bridge_anchor = if gap < BRIDGE_BREAK_GAP && dy < 28.0 && raw_t < 0.78 {
                    Some((*to_x, *to_y))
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
                    gutter_presence,
                    bridge_anchor,
                    minutes: *minutes,
                    color: *color,
                    still_animating: true,
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ActivePillTarget {
    pub target_y: f32,
    pub card_anchor_x: f32,
    pub card_anchor_y: f32,
    pub card_top_left_x: f32,
    pub card_top_left_y: f32,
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
    let segs = 4;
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

/// 解析法绘制「胶囊右端 ↔ 卡片圆角」弧肩液态拉丝桥（复刻 `z1_ooze_start` 与 `m3_split_col` 精致斜弧）。
fn paint_metaball_bridge(
    window: &mut Window,
    pill_cx: f32,
    pill_cy: f32,
    pill_w: f32,
    pill_h: f32,
    anchor_x: f32,
    anchor_y: f32,
    color: Hsla,
) {
    let pr = pill_h * 0.5;
    let p_right = pill_cx + pill_w * 0.5 - 3.0;
    let c_left = anchor_x + 3.0;
    let gap = c_left - p_right;
    if gap <= -8.0 || gap >= BRIDGE_BREAK_GAP + 6.0 {
        return;
    }
    let k = (1.0 - (gap.max(0.0) / BRIDGE_BREAK_GAP)).clamp(0.0, 1.0);
    let k2 = k * k;

    // 胶囊中心对准卡片顶/底线，anchor 偏入卡片 6px，形成视频里自然下弯/上翘的液态肩颈
    let dy_dir = (anchor_y - pill_cy).signum();
    let p_attach_y = pill_cy + dy_dir * (pr * 0.18);
    let p_half_h = pr * (0.30 + 0.40 * k);
    let c_half_h = 2.8 + 6.2 * k;
    let mid_x = p_right + gap * 0.50;
    let mid_y = (p_attach_y + anchor_y) * 0.5;
    let waist = 1.0 + 3.2 * k2;

    let p_top = (p_right - 2.5, p_attach_y - p_half_h);
    let ctrl_top = (mid_x, mid_y - waist);
    let c_top = (c_left + 2.5, anchor_y - c_half_h);

    let c_bot = (c_left + 2.5, anchor_y + c_half_h);
    let ctrl_bot = (mid_x, mid_y + waist);
    let p_bot = (p_right - 2.5, p_attach_y + p_half_h);

    let steps = 12;
    let mut b = PathBuilder::fill();
    b.move_to(point(px(p_top.0), px(p_top.1)));
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = quad_bezier_pt(p_top, ctrl_top, c_top, t);
        b.line_to(point(px(x), px(y)));
    }
    b.line_to(point(px(c_bot.0), px(c_bot.1)));
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = quad_bezier_pt(c_bot, ctrl_bot, p_bot, t);
        b.line_to(point(px(x), px(y)));
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// 渲染覆盖整个 24 小时滚动行的液态时间胶囊浮层（矢量水滴 + 液态桥 + 顶高光 + 投影 + 时间字）。
pub fn render_liquid_pill_overlay(
    frame: LiquidPillFrame,
    pill_bg: Hsla,
    pill_fg: Hsla,
    specular: Hsla,
    dark: bool,
) -> AnyElement {
    let pill_left = frame.cx - frame.width * 0.5;
    let pill_top = frame.cy - frame.height * 0.5;
    let time_str = format_minutes(frame.minutes);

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

                    // 1. 柔和物理漫反射投影
                    let sh_base = if dark { 0.34 } else { 0.16 };
                    paint_rrect(
                        window,
                        x - 1.0,
                        y + 3.5,
                        frame.width + 2.0,
                        frame.height,
                        r + 1.0,
                        gpui::black().alpha(sh_base * 0.45 * a),
                    );
                    paint_rrect(
                        window,
                        x,
                        y + 2.0,
                        frame.width,
                        frame.height,
                        r,
                        gpui::black().alpha(sh_base * 0.65 * a),
                    );

                    // 2. 近距离液态凹弧拉丝桥
                    if let Some((ax, ay)) = frame.bridge_anchor {
                        paint_metaball_bridge(
                            window,
                            cx,
                            cy,
                            frame.width,
                            frame.height,
                            ox + ax,
                            oy + ay,
                            pill_bg.alpha(a),
                        );
                    }

                    // 3. 胶囊主色体
                    paint_rrect(window, x, y, frame.width, frame.height, r, pill_bg.alpha(a));

                    // 4. 顶部 1px 微亮内高光（还原视频里顶光打亮的雕塑质感）
                    if frame.width > 16.0 {
                        paint_rrect(
                            window,
                            x + 3.0,
                            y + 1.0,
                            (frame.width - 6.0).max(2.0),
                            1.6,
                            1.0,
                            specular.alpha(specular.a * a),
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
                .text_size(px(10.5))
                .font_bold()
                .text_color(pill_fg)
                .child(time_str),
        )
        .into_any_element()
}

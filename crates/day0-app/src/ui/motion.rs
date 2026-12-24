use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, Window, div,
    px,
};
use crate::kit::Spring;
use crate::kit::h_flex;

/// Day0 统一物理弹簧与时序规范（复刻自 UI Library `CountryMenu` + Apple iOS 曲线）：
/// - `SPRING_CONTROL` (320ms, damping 1.0)：对齐 `cubic-bezier(.32, .72, 0, 1)`，用于分段胶囊滑块、开关、小按钮变形、胶囊尺寸
/// - `SPRING_REEL`    (380ms, damping 0.96)：对齐 `LangReel` 原地生长胶囊、浮层入场、刻度尺展开
/// - `SPRING_OVER`    (220ms, damping 1.0)：对齐跟手悬停高亮底条 `over`、胶囊显隐与刻度尺游标跟随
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

/// 估算极简数字胶囊内容宽度（与 `NumericRollBank` 逐字符槽位宽度保持 1:1 匹配，供 `gpui_base::spring` 驱动平滑宽幅变形）。
pub fn estimate_pill_width(text: &str, font_size: f32, pad_x: f32) -> f32 {
    let text_w: f32 = text
        .chars()
        .map(|ch| match ch {
            ' ' => (font_size * 0.28).round().max(2.5),
            '0'..='9' => (font_size * 0.62).ceil(),
            ':' | '.' => (font_size * 0.34).ceil(),
            'm' | 'w' | 'M' | 'W' => (font_size * 0.90).ceil(),
            'h' | 'd' => (font_size * 0.64).ceil(),
            c if c.is_ascii() => (font_size * 0.58).ceil(),
            _ => (font_size * 1.04).ceil(),
        })
        .sum();
    (text_w + pad_x * 2.0 + 3.0).ceil()
}

#[derive(Clone, Debug)]
struct NumericRollTrack {
    prev_text: String,
    curr_text: String,
    curr_val: i32,
    changed_at: Option<Instant>,
    /// `+1.0` = 增大（旧字上滚退场，新字自下而上滚入）；`-1.0` = 减小（旧字下滚退场，新字自上而下滚入）
    direction: f32,
}

const ROLL_SLOT_SECS: f32 = 0.21;
const ROLL_STAGGER_SECS: f32 = 0.015;
const ASCII_PRINTABLE: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

/// 将常见单字符零分配映射为静态 `SharedString`，消除 `NumericRollBank` 逐字槽位每帧大量短字符串堆分配。
#[inline]
fn char_shared_str(ch: char) -> SharedString {
    if ch.is_ascii() {
        let b = ch as u8;
        if (0x20..=0x7e).contains(&b) {
            let i = (b - 0x20) as usize;
            return SharedString::new_static(&ASCII_PRINTABLE[i..i + 1]);
        }
    }
    match ch {
        '–' => SharedString::new_static("–"),
        '—' => SharedString::new_static("—"),
        '·' => SharedString::new_static("·"),
        '×' => SharedString::new_static("×"),
        '年' => SharedString::new_static("年"),
        '月' => SharedString::new_static("月"),
        '日' => SharedString::new_static("日"),
        '周' => SharedString::new_static("周"),
        '天' => SharedString::new_static("天"),
        '时' => SharedString::new_static("时"),
        '分' => SharedString::new_static("分"),
        '秒' => SharedString::new_static("秒"),
        '時' => SharedString::new_static("時"),
        '週' => SharedString::new_static("週"),
        _ => SharedString::from(ch.to_string()),
    }
}

/// 复刻 Apple SwiftUI `.contentTransition(.numericText())` 的逐位数字滚动引擎：
/// - 相同位保持纹丝不动，仅发生变化的数字沿增减方向（上/下）错峰顺滑滚动；
/// - 长度变化（如 `2h ↔ 2h 15m`）保留公共前缀不动，仅滚入/滚出差异尾段，配合外层弹簧宽幅丝滑伸缩；
/// - 滚动态与静止态统一复用零分配 `char_cell` 逐字符槽位，保证停手 0px 位移、静止 0% CPU 开销，严格遵守 `reduce_motion`。
#[derive(Default)]
pub struct NumericRollBank {
    tracks: RefCell<HashMap<&'static str, NumericRollTrack>>,
}

impl NumericRollBank {
    /// 切换不同对象（如重新打开编辑浮层）时重置指定轨道，避免跨日程误滚。
    pub fn reset(&self, key: &'static str) {
        self.tracks.borrow_mut().remove(key);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        key: &'static str,
        text: &str,
        numeric_val: i32,
        font_size: f32,
        line_height: f32,
        weight: FontWeight,
        color: Hsla,
        reduce_motion: bool,
        window: &mut Window,
    ) -> AnyElement {
        let now = Instant::now();
        let active_roll = {
            let mut map = self.tracks.borrow_mut();
            match map.get_mut(key) {
                None => {
                    map.insert(
                        key,
                        NumericRollTrack {
                            prev_text: text.to_string(),
                            curr_text: text.to_string(),
                            curr_val: numeric_val,
                            changed_at: None,
                            direction: 1.0,
                        },
                    );
                    None
                }
                Some(tr) => {
                    if tr.curr_text != text {
                        tr.prev_text.clear();
                        tr.prev_text.push_str(&tr.curr_text);
                        tr.curr_text.clear();
                        tr.curr_text.push_str(text);
                        tr.direction = if numeric_val >= tr.curr_val { 1.0 } else { -1.0 };
                        tr.curr_val = numeric_val;
                        tr.changed_at = if reduce_motion { None } else { Some(now) };
                    }
                    if reduce_motion {
                        tr.changed_at = None;
                        None
                    } else {
                        tr.changed_at.map(|t| {
                            (
                                tr.prev_text.clone(),
                                tr.curr_text.clone(),
                                now.duration_since(t).as_secs_f32(),
                                tr.direction,
                            )
                        })
                    }
                }
            }
        };

        let Some((prev_text, curr_text, elapsed, dir)) = active_roll else {
            return Self::plain_node(text, font_size, line_height, weight, color);
        };

        let prev_chars: Vec<char> = prev_text.chars().collect();
        let curr_chars: Vec<char> = curr_text.chars().collect();
        let equal_len = prev_chars.len() == curr_chars.len();
        let max_dur = if equal_len {
            let changed_cnt = prev_chars
                .iter()
                .zip(curr_chars.iter())
                .filter(|(a, b)| a != b)
                .count();
            ROLL_SLOT_SECS + (changed_cnt.saturating_sub(1).min(5) as f32) * ROLL_STAGGER_SECS
        } else {
            ROLL_SLOT_SECS
        };

        if elapsed >= max_dur {
            if let Some(tr) = self.tracks.borrow_mut().get_mut(key) {
                tr.changed_at = None;
            }
            return Self::plain_node(&curr_text, font_size, line_height, weight, color);
        }

        window.request_animation_frame();
        let travel = line_height * 0.72;

        // 1. 等长逐字符差分（如 `17:30 → 17:45`、`2h 30m → 2h 45m`）：仅变更位独立滚动，其余位纹丝不动；
        //    静止与滚动复用完全一致的 `char_cell` 槽位布局，杜绝停手收尾时整串数字突然收缩跳变。
        if equal_len {
            let mut change_idx = 0usize;
            let mut children: Vec<AnyElement> = Vec::with_capacity(curr_chars.len());
            for (&old_c, &new_c) in prev_chars.iter().zip(curr_chars.iter()) {
                if old_c == new_c {
                    children.push(Self::char_cell(new_c, font_size, line_height, weight, color));
                } else {
                    let delay = (change_idx as f32) * ROLL_STAGGER_SECS;
                    change_idx += 1;
                    let local = ((elapsed - delay) / ROLL_SLOT_SECS).clamp(0.0, 1.0);
                    let p = 1.0 - (1.0 - local).powi(3);
                    let out_y = -dir * p * travel;
                    let out_a = (1.0 - p * 1.25).clamp(0.0, 1.0);
                    let in_y = dir * (1.0 - p) * travel;
                    let in_a = smoothstep(0.0, 0.72, p);

                    let mut slot = div()
                        .relative()
                        .h(px(line_height))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(
                            div()
                                .relative()
                                .top(px(in_y))
                                .opacity(in_a)
                                .child(Self::char_cell(
                                    new_c,
                                    font_size,
                                    line_height,
                                    weight,
                                    color,
                                )),
                        );
                    if out_a > 0.01 {
                        slot = slot.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(out_y))
                                .opacity(out_a)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Self::char_cell(
                                    old_c,
                                    font_size,
                                    line_height,
                                    weight,
                                    color,
                                )),
                        );
                    }
                    children.push(slot.into_any_element());
                }
            }
            return h_flex()
                .h(px(line_height))
                .items_center()
                .justify_center()
                .children(children)
                .into_any_element();
        }

        // 2. 不等长切换（如 `2h → 2h 15m`、`45m → 1h`、`9:45 → 10:00`）：公共前缀与差异尾段均保持 `char_cell` 一致排布
        let prefix_len = prev_chars
            .iter()
            .zip(curr_chars.iter())
            .take_while(|(a, b)| a == b)
            .count();

        let local = (elapsed / ROLL_SLOT_SECS).clamp(0.0, 1.0);
        let p = 1.0 - (1.0 - local).powi(3);
        let out_y = -dir * p * travel;
        let out_a = (1.0 - p * 1.25).clamp(0.0, 1.0);
        let in_y = dir * (1.0 - p) * travel;
        let in_a = smoothstep(0.0, 0.72, p);

        let mut row = h_flex()
            .h(px(line_height))
            .items_center()
            .justify_center();

        for &ch in &curr_chars[..prefix_len] {
            row = row.child(Self::char_cell(ch, font_size, line_height, weight, color));
        }

        let mut tail_slot = div()
            .relative()
            .h(px(line_height))
            .overflow_hidden()
            .flex()
            .items_center()
            .flex_shrink_0();

        let new_tail = &curr_chars[prefix_len..];
        let old_tail = &prev_chars[prefix_len..];

        if !new_tail.is_empty() {
            tail_slot = tail_slot.child(
                h_flex()
                    .relative()
                    .h(px(line_height))
                    .top(px(in_y))
                    .opacity(in_a)
                    .items_center()
                    .children(
                        new_tail
                            .iter()
                            .map(|&ch| Self::char_cell(ch, font_size, line_height, weight, color)),
                    ),
            );
        }
        if !old_tail.is_empty() && out_a > 0.01 {
            tail_slot = tail_slot.child(
                h_flex()
                    .absolute()
                    .left_0()
                    .h(px(line_height))
                    .top(px(out_y))
                    .opacity(out_a)
                    .items_center()
                    .children(
                        old_tail
                            .iter()
                            .map(|&ch| Self::char_cell(ch, font_size, line_height, weight, color)),
                    ),
            );
        }

        row.child(tail_slot).into_any_element()
    }

    fn char_cell(
        ch: char,
        font_size: f32,
        line_height: f32,
        weight: FontWeight,
        color: Hsla,
    ) -> AnyElement {
        if ch == ' ' {
            return div()
                .w(px((font_size * 0.28).round().max(2.5)))
                .h(px(line_height))
                .flex_shrink_0()
                .into_any_element();
        }
        div()
            .h(px(line_height))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .text_size(px(font_size))
            .line_height(px(line_height))
            .font_weight(weight)
            .text_color(color)
            .child(char_shared_str(ch))
            .into_any_element()
    }

    fn plain_node(
        text: &str,
        font_size: f32,
        line_height: f32,
        weight: FontWeight,
        color: Hsla,
    ) -> AnyElement {
        h_flex()
            .h(px(line_height))
            .items_center()
            .justify_center()
            .children(
                text.chars()
                    .map(|ch| Self::char_cell(ch, font_size, line_height, weight, color)),
            )
            .into_any_element()
    }
}

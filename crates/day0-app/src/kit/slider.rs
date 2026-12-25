use std::cell::{Cell, RefCell};
use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, Entity, EventEmitter, Font, FontFeatures,
    FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, PathBuilder, Pixels, Point, Refineable as _, RenderOnce,
    Rgba, SharedString, SpringConfig, SpringState, StyleRefinement, Styled, TextAlign, TextRun,
    Window, canvas, deferred, div, hsla, point, prelude::FluentBuilder as _, px, rgb, white,
};
use gpui_kit_assets::IconName;

use crate::kit::layout::{Icon, Sizable as _, Theme};

/// Number of samples per quadrant of the pill ↔ teardrop morph contour (64 total).
const QUADRANT_SAMPLES: usize = 16;
const CONTOUR_POINTS: usize = QUADRANT_SAMPLES * 4;
/// Number of line segments sampled along each cubic Bézier bowstring track half.
const RIBBON_SEGMENTS: usize = 24;
/// Maximum clamped frame delta so frame drops or window sleep never destabilize springs.
const MAX_FRAME_DT_SECS: f32 = 0.05;

/// Default vibrant orange accent matching Day0 brand & reference motion spec.
const DEFAULT_ACCENT_HEX: u32 = 0xF26B1D;
/// Priority for deferred unclipped active-slider overlay (above scroll containers & popovers).
const ACTIVE_OVERLAY_PRIORITY: usize = 95;

/// Slider value wrapper matching Day0's event contract.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderValue {
    Single(f32),
}

impl SliderValue {
    #[inline]
    pub fn start(self) -> f32 {
        match self {
            Self::Single(v) => v,
        }
    }
}

impl From<f32> for SliderValue {
    #[inline]
    fn from(value: f32) -> Self {
        Self::Single(value)
    }
}

/// Events emitted by [`SliderState`] on user interaction.
#[derive(Clone, Debug, PartialEq)]
pub enum SliderEvent {
    Change(SliderValue),
}

#[derive(Clone, Copy, Debug)]
struct SliderMetrics {
    track_h: f32,
    pill_w: f32,
    pill_h: f32,
    pill_stroke: f32,
    drop_r: f32,
    tip_offset: f32,
    max_bend: f32,
    tick_r: f32,
    tick_dy: f32,
    font_size: f32,
    container_h: f32,
}

impl SliderMetrics {
    const STANDARD: Self = Self {
        track_h: 4.5,
        pill_w: 30.0,
        pill_h: 19.0,
        pill_stroke: 2.0,
        drop_r: 17.0,
        tip_offset: 3.5,
        max_bend: 22.0,
        tick_r: 1.8,
        tick_dy: 12.5,
        font_size: 12.5,
        container_h: 32.0,
    };

    const COMPACT: Self = Self {
        track_h: 3.4,
        pill_w: 21.0,
        pill_h: 13.5,
        pill_stroke: 1.7,
        drop_r: 14.0,
        tip_offset: 2.5,
        max_bend: 12.0,
        tick_r: 1.4,
        tick_dy: 9.5,
        font_size: 10.5,
        container_h: 22.0,
    };

    #[inline]
    const fn for_mode(compact: bool) -> Self {
        if compact {
            Self::COMPACT
        } else {
            Self::STANDARD
        }
    }

    #[inline]
    fn track_cy(&self, bounds: Bounds<Pixels>, has_ticks: bool) -> f32 {
        let oy = f32::from(bounds.origin.y);
        let h = f32::from(bounds.size.height);
        if has_ticks {
            oy + 12.5
        } else {
            oy + h * 0.5
        }
    }

    /// Clamps `bend_y` within `[-max_bend, +max_bend]` while preserving at least `6px`
    /// headroom from the top edge of the window when the teardrop is raised.
    #[inline]
    fn clamp_bend_headroom(&self, raw_bend_y: f32, track_cy: f32) -> f32 {
        let drop_rise = 2.56 * self.drop_r - self.tip_offset;
        let min_for_top = (6.0 - (track_cy - drop_rise)).clamp(-self.max_bend, 0.0);
        raw_bend_y.clamp(min_for_top, self.max_bend)
    }
}

#[inline]
fn spring_config(response_ms: u64, damping: f32) -> SpringConfig {
    let response_secs = (response_ms as f32) * 0.001;
    let w = std::f32::consts::TAU / response_secs;
    SpringConfig::new(w * w, 2.0 * damping * w, 1.0)
}

#[inline]
fn morph_open_spring() -> SpringConfig {
    spring_config(240, 0.84)
}

#[inline]
fn morph_close_spring() -> SpringConfig {
    spring_config(240, 0.88)
}

#[inline]
fn bowstring_pluck_spring() -> SpringConfig {
    spring_config(340, 0.44)
}

#[inline]
fn ratio_glide_spring() -> SpringConfig {
    spring_config(110, 1.0)
}

#[inline]
fn tilt_sway_spring() -> SpringConfig {
    spring_config(220, 0.68)
}

#[derive(Clone, Copy, Debug)]
struct SpringChannel {
    position: f32,
    velocity: f32,
    target: f32,
    updated_at: Instant,
}

impl SpringChannel {
    fn new(initial: f32) -> Self {
        Self {
            position: initial,
            velocity: 0.0,
            target: initial,
            updated_at: Instant::now(),
        }
    }

    fn snap(&mut self, value: f32, now: Instant) {
        self.position = value;
        self.velocity = 0.0;
        self.target = value;
        self.updated_at = now;
    }

    fn retarget(&mut self, target: f32, now: Instant) {
        if (self.target - target).abs() > f32::EPSILON {
            self.target = target;
            self.updated_at = now;
        }
    }

    /// Advances the spring toward `target` and returns `(position, is_moving)`.
    /// Resting fast-path performs zero state writes and never requests animation frames.
    fn advance(
        &mut self,
        target: f32,
        config: SpringConfig,
        epsilon: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        if !target.is_finite() {
            let safe = if self.position.is_finite() {
                self.position
            } else {
                0.0
            };
            self.snap(safe, now);
            return (safe, false);
        }
        if !self.position.is_finite() || !self.velocity.is_finite() {
            self.snap(target, now);
            return (target, false);
        }
        if self.position == target && self.velocity == 0.0 && self.target == target {
            return (target, false);
        }
        if reduce_motion {
            self.snap(target, now);
            return (target, false);
        }
        let dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .clamp(0.0, MAX_FRAME_DT_SECS);
        let stepped = if dt > 0.0 {
            config.step(
                SpringState {
                    position: self.position,
                    velocity: self.velocity,
                },
                target,
                dt,
            )
        } else {
            SpringState {
                position: self.position,
                velocity: self.velocity,
            }
        };
        if !stepped.position.is_finite() || !stepped.velocity.is_finite() {
            self.snap(target, now);
            return (target, false);
        }
        let settled = (stepped.position - target).abs() <= epsilon
            && stepped.velocity.abs() <= epsilon * 10.0;
        if settled {
            self.snap(target, now);
            (target, false)
        } else {
            self.position = stepped.position;
            self.velocity = stepped.velocity;
            self.target = target;
            self.updated_at = now;
            (stepped.position, true)
        }
    }
}

#[derive(Clone, Debug)]
struct SliderMotion {
    morph: SpringChannel,
    bend_y: SpringChannel,
    visual_ratio: SpringChannel,
    tilt: SpringChannel,
    target_bend_y: f32,
    target_tilt: f32,
    grab_bend_offset: f32,
    grab_start_y: f32,
    grab_offset_x: f32,
    last_pointer_x: f32,
    last_bend_y: f32,
    bend_vel: f32,
    last_move_at: Option<Instant>,
    compact: bool,
    has_ticks: bool,
}

impl SliderMotion {
    fn new(initial_ratio: f32) -> Self {
        Self {
            morph: SpringChannel::new(0.0),
            bend_y: SpringChannel::new(0.0),
            visual_ratio: SpringChannel::new(initial_ratio),
            tilt: SpringChannel::new(0.0),
            target_bend_y: 0.0,
            target_tilt: 0.0,
            grab_bend_offset: 0.0,
            grab_start_y: 0.0,
            grab_offset_x: 0.0,
            last_pointer_x: 0.0,
            last_bend_y: 0.0,
            bend_vel: 0.0,
            last_move_at: None,
            compact: false,
            has_ticks: true,
        }
    }
}

/// Progressive rubber-band vertical resistance:
/// monotonic, zero at 0, antisymmetric, asymptotically bounded below `max_bend`.
#[inline]
pub(crate) fn rubberband(dy: f32, max_bend: f32) -> f32 {
    if max_bend <= 0.0 || !dy.is_finite() || dy == 0.0 {
        return 0.0;
    }
    let abs_dy = dy.abs();
    dy.signum() * (abs_dy * max_bend * 0.55) / (max_bend + 0.55 * abs_dy)
}

/// Smoothly decays a captured mid-pluck `grab_bend_offset` to `0.0` over `18.0px` of
/// vertical pointer travel so re-grabbing a rebounding bowstring never teleports `bend_y`.
#[inline]
fn blend_regrab_bend(
    raw_target_bend: f32,
    grab_bend_offset: &mut f32,
    grab_start_y: f32,
    pointer_y: f32,
) -> f32 {
    if grab_bend_offset.abs() > 0.05 {
        let v_travel = (pointer_y - grab_start_y).abs();
        let blend = (1.0 - v_travel / 18.0).clamp(0.0, 1.0);
        let blended = raw_target_bend + *grab_bend_offset * blend;
        if blend <= 0.0 {
            *grab_bend_offset = 0.0;
        }
        blended
    } else {
        *grab_bend_offset = 0.0;
        raw_target_bend
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn rotate_point_cs(
    x: f32,
    y: f32,
    pivot_x: f32,
    pivot_y: f32,
    cos_a: f32,
    sin_a: f32,
) -> (f32, f32) {
    let dx = x - pivot_x;
    let dy = y - pivot_y;
    (
        pivot_x + dx * cos_a - dy * sin_a,
        pivot_y + dx * sin_a + dy * cos_a,
    )
}

/// Interpolates two HSLA colors in RGBA space to prevent hue-wheel rainbow artifacts
/// when cross-fading white/neutral surfaces into vibrant accent hues.
#[inline]
fn lerp_rgba(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ra: Rgba = a.into();
    let rb: Rgba = b.into();
    Rgba {
        r: lerp_f32(ra.r, rb.r, t),
        g: lerp_f32(ra.g, rb.g, t),
        b: lerp_f32(ra.b, rb.b, t),
        a: lerp_f32(ra.a, rb.a, t),
    }
    .into()
}

/// Evaluates the upper-right quadrant `(dx >= 0, y)` of a horizontal stadium pill
/// parameterized by uniform arc length from top-center (`u = 0`) to right equator (`u = 1`).
#[inline]
fn pill_top_right(u: f32, anchor_y: f32, pill_w: f32, pill_h: f32) -> (f32, f32) {
    let r = pill_h * 0.5;
    let s = ((pill_w - pill_h) * 0.5).max(0.0);
    let l_arc = r * FRAC_PI_2;
    let l_total = s + l_arc;
    let d = u.clamp(0.0, 1.0) * l_total;
    if d <= s {
        (d, anchor_y - r)
    } else {
        let a = -FRAC_PI_2 + ((d - s) / l_arc.max(1e-5)) * FRAC_PI_2;
        (s + r * a.cos(), anchor_y + r * a.sin())
    }
}

/// Evaluates the lower-right quadrant `(dx >= 0, y)` of a horizontal stadium pill
/// from right equator (`u = 0`) to bottom-center (`u = 1`).
#[inline]
fn pill_bot_right(u: f32, anchor_y: f32, pill_w: f32, pill_h: f32) -> (f32, f32) {
    let r = pill_h * 0.5;
    let s = ((pill_w - pill_h) * 0.5).max(0.0);
    let l_arc = r * FRAC_PI_2;
    let l_total = s + l_arc;
    let d = u.clamp(0.0, 1.0) * l_total;
    if d <= l_arc {
        let a = (d / l_arc.max(1e-5)) * FRAC_PI_2;
        (s + r * a.cos(), anchor_y + r * a.sin())
    } else {
        ((s - (d - l_arc)).max(0.0), anchor_y + r)
    }
}

/// Evaluates the upper-right semicircular bulb `(dx >= 0, y)` of the upright teardrop pin
/// from top-center (`u = 0`) to right equator (`u = 1`).
#[inline]
fn drop_top_right(u: f32, belly_cy: f32, r: f32) -> (f32, f32) {
    let a = -FRAC_PI_2 + u.clamp(0.0, 1.0) * FRAC_PI_2;
    (r * a.cos(), belly_cy + r * a.sin())
}

/// Evaluates the lower-right cubic Bézier curve `(dx >= 0, y)` of the upright teardrop pin
/// from right equator `(r, belly_cy)` with vertical tangent to smooth rounded bottom apex `(0, tip_y)`.
#[inline]
fn drop_bot_right(u: f32, belly_cy: f32, tip_y: f32, r: f32) -> (f32, f32) {
    let t = u.clamp(0.0, 1.0);
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;

    let p0x = r;
    let p0y = belly_cy;
    let c1x = r;
    let c1y = belly_cy + 0.62 * r;
    let c2x = 0.34 * r;
    let c2y = tip_y;
    let p3x = 0.0;
    let p3y = tip_y;

    let x = mt2 * mt * p0x + 3.0 * mt2 * t * c1x + 3.0 * mt * t2 * c2x + t2 * t * p3x;
    let y = mt2 * mt * p0y + 3.0 * mt2 * t * c1y + 3.0 * mt * t2 * c2y + t2 * t * p3y;
    (x, y)
}

/// Builds a 64-vertex clockwise contour starting at top-center, smoothly morphing
/// between horizontal stadium pill (`morph = 0.0`) and upright teardrop pin (`morph = 1.0`).
fn build_morphed_contour(
    cx: f32,
    anchor_y: f32,
    morph: f32,
    metrics: SliderMetrics,
) -> [(f32, f32); CONTOUR_POINTS] {
    let m = morph.clamp(-0.08, 1.12);
    let r = metrics.drop_r;
    let tip_y = anchor_y + metrics.tip_offset;
    let belly_cy = tip_y - 1.56 * r;
    let inv_q = 1.0 / (QUADRANT_SAMPLES as f32);

    let mut pts = [(cx, anchor_y); CONTOUR_POINTS];

    for k in 0..QUADRANT_SAMPLES {
        let u = (k as f32) * inv_q;
        let u_rev = 1.0 - u;

        // Quadrant 0: top-center -> right equator
        let (p0x, p0y) = pill_top_right(u, anchor_y, metrics.pill_w, metrics.pill_h);
        let (d0x, d0y) = drop_top_right(u, belly_cy, r);
        pts[k] = (cx + lerp_f32(p0x, d0x, m), lerp_f32(p0y, d0y, m));

        // Quadrant 1: right equator -> bottom-center
        let (p1x, p1y) = pill_bot_right(u, anchor_y, metrics.pill_w, metrics.pill_h);
        let (d1x, d1y) = drop_bot_right(u, belly_cy, tip_y, r);
        pts[QUADRANT_SAMPLES + k] = (cx + lerp_f32(p1x, d1x, m), lerp_f32(p1y, d1y, m));

        // Quadrant 2: bottom-center -> left equator (exact X mirror of Q1)
        let (p2x, p2y) = pill_bot_right(u_rev, anchor_y, metrics.pill_w, metrics.pill_h);
        let (d2x, d2y) = drop_bot_right(u_rev, belly_cy, tip_y, r);
        pts[QUADRANT_SAMPLES * 2 + k] = (cx - lerp_f32(p2x, d2x, m), lerp_f32(p2y, d2y, m));

        // Quadrant 3: left equator -> top-center (exact X mirror of Q0)
        let (p3x, p3y) = pill_top_right(u_rev, anchor_y, metrics.pill_w, metrics.pill_h);
        let (d3x, d3y) = drop_top_right(u_rev, belly_cy, r);
        pts[QUADRANT_SAMPLES * 3 + k] = (cx - lerp_f32(p3x, d3x, m), lerp_f32(p3y, d3y, m));
    }

    pts
}

/// Offsets a clockwise 64-vertex contour along each vertex's outward unit normal
/// (`delta > 0` expands outward for soft drop shadows; `delta < 0` insets inward for fill).
fn offset_contour(
    pts: &[(f32, f32); CONTOUR_POINTS],
    delta: f32,
    offset_y: f32,
) -> [(f32, f32); CONTOUR_POINTS] {
    let mut out = *pts;
    for i in 0..CONTOUR_POINTS {
        let prev = pts[(i + CONTOUR_POINTS - 1) % CONTOUR_POINTS];
        let next = pts[(i + 1) % CONTOUR_POINTS];
        let tx = next.0 - prev.0;
        let ty = next.1 - prev.1;
        let len = (tx * tx + ty * ty).sqrt();
        if len > 1e-5 {
            let nx = ty / len;
            let ny = -tx / len;
            out[i] = (pts[i].0 + nx * delta, pts[i].1 + ny * delta + offset_y);
        } else {
            out[i] = (pts[i].0, pts[i].1 + offset_y);
        }
    }
    out
}

fn paint_closed_contour(window: &mut Window, pts: &[(f32, f32); CONTOUR_POINTS], color: Hsla) {
    if color.a <= 0.003 {
        return;
    }
    let mut builder = PathBuilder::fill();
    builder.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        builder.line_to(point(px(x), px(y)));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn paint_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    if r <= 0.1 || color.a <= 0.003 {
        return;
    }
    const SEGS: usize = 16;
    let mut builder = PathBuilder::fill();
    for i in 0..SEGS {
        let a = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

#[inline]
fn cubic_bezier_pt(
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;
    let x = mt2 * mt * p0.0 + 3.0 * mt2 * t * c1.0 + 3.0 * mt * t2 * c2.0 + t2 * t * p3.0;
    let y = mt2 * mt * p0.1 + 3.0 * mt2 * t * c1.1 + 3.0 * mt * t2 * c2.1 + t2 * t * p3.1;
    (x, y)
}

#[inline]
fn cubic_bezier_tan(
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let mt = 1.0 - t;
    let dx =
        3.0 * mt * mt * (c1.0 - p0.0) + 6.0 * mt * t * (c2.0 - c1.0) + 3.0 * t * t * (p3.0 - c2.0);
    let dy =
        3.0 * mt * mt * (c1.1 - p0.1) + 6.0 * mt * t * (c2.1 - c1.1) + 3.0 * t * t * (p3.1 - c2.1);
    (dx, dy)
}

/// Picks dark ink on bright accents (e.g. `CalendarColor::Sun`) and white on darker accents
/// using approximate sRGB relative luminance.
#[inline]
fn teardrop_ink_color(accent: Hsla) -> Hsla {
    let rgba = Rgba::from(accent);
    let lum = 0.2126 * rgba.r + 0.7152 * rgba.g + 0.0722 * rgba.b;
    if lum > 0.54 {
        rgb(0x1c1e24).into()
    } else {
        white()
    }
}

/// Paints a smooth filled rounded-cap ribbon along a cubic Bézier curve,
/// eliminating stroke miter spikes across all DPIs and bend angles.
fn paint_bezier_ribbon(
    window: &mut Window,
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p3: (f32, f32),
    half_w: f32,
    color: Hsla,
) {
    if !p0.0.is_finite()
        || !p0.1.is_finite()
        || !c1.0.is_finite()
        || !c1.1.is_finite()
        || !c2.0.is_finite()
        || !c2.1.is_finite()
        || !p3.0.is_finite()
        || !p3.1.is_finite()
        || !half_w.is_finite()
        || half_w <= 0.1
        || color.a <= 0.003
    {
        return;
    }
    let chord_dx = p3.0 - p0.0;
    let chord_dy = p3.1 - p0.1;
    if chord_dx * chord_dx + chord_dy * chord_dy < 0.04 {
        paint_circle(window, p0.0, p0.1, half_w, color);
        return;
    }

    let mut spine = [(0.0_f32, 0.0_f32); RIBBON_SEGMENTS + 1];
    let mut tans = [(1.0_f32, 0.0_f32); RIBBON_SEGMENTS + 1];

    for k in 0..=RIBBON_SEGMENTS {
        let t = (k as f32) / (RIBBON_SEGMENTS as f32);
        spine[k] = cubic_bezier_pt(p0, c1, c2, p3, t);
        let (dx, dy) = cubic_bezier_tan(p0, c1, c2, p3, t);
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1e-4 {
            tans[k] = (dx / len, dy / len);
        } else {
            let chord_len = (chord_dx * chord_dx + chord_dy * chord_dy).sqrt().max(1e-5);
            tans[k] = (chord_dx / chord_len, chord_dy / chord_len);
        }
    }

    let mut builder = PathBuilder::fill();

    // Top edge from start to end
    for k in 0..=RIBBON_SEGMENTS {
        let (tx, ty) = tans[k];
        let (nx, ny) = (-ty, tx);
        let pt = point(px(spine[k].0 - nx * half_w), px(spine[k].1 - ny * half_w));
        if k == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }

    // Semicircular end cap around p3 sweeping from -n_end through +t_end to +n_end
    const CAP_STEPS: usize = 6;
    let (end_tx, end_ty) = tans[RIBBON_SEGMENTS];
    let (end_nx, end_ny) = (-end_ty, end_tx);
    let end_p = spine[RIBBON_SEGMENTS];
    for s in 1..CAP_STEPS {
        let theta = (s as f32 / CAP_STEPS as f32) * PI;
        let ct = theta.cos();
        let st = theta.sin();
        let dir_x = -end_nx * ct + end_tx * st;
        let dir_y = -end_ny * ct + end_ty * st;
        builder.line_to(point(
            px(end_p.0 + dir_x * half_w),
            px(end_p.1 + dir_y * half_w),
        ));
    }

    // Bottom edge from end back to start
    for k in (0..=RIBBON_SEGMENTS).rev() {
        let (tx, ty) = tans[k];
        let (nx, ny) = (-ty, tx);
        builder.line_to(point(
            px(spine[k].0 + nx * half_w),
            px(spine[k].1 + ny * half_w),
        ));
    }

    // Semicircular start cap around p0 sweeping from +n_start through -t_start to -n_start
    let (st_tx, st_ty) = tans[0];
    let (st_nx, st_ny) = (-st_ty, st_tx);
    let st_p = spine[0];
    for s in 1..CAP_STEPS {
        let theta = (s as f32 / CAP_STEPS as f32) * PI;
        let ct = theta.cos();
        let st = theta.sin();
        let dir_x = st_nx * ct - st_tx * st;
        let dir_y = st_ny * ct - st_ty * st;
        builder.line_to(point(
            px(st_p.0 + dir_x * half_w),
            px(st_p.1 + dir_y * half_w),
        ));
    }

    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Paints a whisper-subtle inner top specular rim crescent along the upper bulb
/// (`α ∈ [-130°, -50°]`, inset `2.5px` inside the teardrop rim), rotated around `(thumb_x, anchor_y)`.
#[allow(clippy::too_many_arguments)]
fn paint_specular_crescent(
    window: &mut Window,
    thumb_x: f32,
    anchor_y: f32,
    morph: f32,
    m_unit: f32,
    cos_a: f32,
    sin_a: f32,
    has_tilt: bool,
    metrics: SliderMetrics,
    dark: bool,
) {
    let spec_alpha = (if dark { 0.16 } else { 0.22 }) * smoothstep(0.25, 0.90, m_unit);
    if spec_alpha <= 0.003 {
        return;
    }

    const SEGMENTS: usize = 16;
    let m = morph.clamp(-0.08, 1.12);
    let inset = 2.5_f32;
    let r_drop = (metrics.drop_r - inset).max(2.0);
    let tip_y = anchor_y + metrics.tip_offset;
    let belly_cy = tip_y - 1.56 * metrics.drop_r;
    let pill_w_in = (metrics.pill_w - inset * 2.0).max(2.0);
    let pill_h_in = (metrics.pill_h - inset * 2.0).max(2.0);

    let start_rad = (-130.0_f32).to_radians();
    let end_rad = (-50.0_f32).to_radians();

    let mut spine = [(0.0_f32, 0.0_f32); SEGMENTS + 1];
    for (k, slot) in spine.iter_mut().enumerate() {
        let t = (k as f32) / (SEGMENTS as f32);
        let alpha = lerp_f32(start_rad, end_rad, t);
        let delta = alpha + FRAC_PI_2;
        let u = (delta.abs() / FRAC_PI_2).clamp(0.0, 1.0);
        let sign = if delta < 0.0 { -1.0 } else { 1.0 };

        let (px_r, py_r) = pill_top_right(u, anchor_y, pill_w_in, pill_h_in);
        let (dx_r, dy_r) = drop_top_right(u, belly_cy, r_drop);
        let ux = thumb_x + sign * lerp_f32(px_r, dx_r, m);
        let uy = lerp_f32(py_r, dy_r, m);

        *slot = if has_tilt {
            rotate_point_cs(ux, uy, thumb_x, anchor_y, cos_a, sin_a)
        } else {
            (ux, uy)
        };
    }

    let max_half_w = 0.55_f32;
    let mut upper = [(0.0_f32, 0.0_f32); SEGMENTS + 1];
    let mut lower = [(0.0_f32, 0.0_f32); SEGMENTS + 1];

    for k in 0..=SEGMENTS {
        let prev = spine[k.saturating_sub(1)];
        let next = spine[(k + 1).min(SEGMENTS)];
        let tx = next.0 - prev.0;
        let ty = next.1 - prev.1;
        let len = (tx * tx + ty * ty).sqrt();
        let (nx, ny) = if len > 1e-5 {
            (-ty / len, tx / len)
        } else {
            (0.0, -1.0)
        };
        let t = (k as f32) / (SEGMENTS as f32);
        let hw = if k == 0 || k == SEGMENTS {
            0.0
        } else {
            max_half_w * (PI * t).sin().max(0.0).sqrt()
        };
        upper[k] = (spine[k].0 + nx * hw, spine[k].1 + ny * hw);
        lower[k] = (spine[k].0 - nx * hw, spine[k].1 - ny * hw);
    }

    let mut builder = PathBuilder::fill();
    builder.move_to(point(px(upper[0].0), px(upper[0].1)));
    for &(x, y) in &upper[1..] {
        builder.line_to(point(px(x), px(y)));
    }
    for &(x, y) in lower[1..SEGMENTS].iter().rev() {
        builder.line_to(point(px(x), px(y)));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, white().alpha(spec_alpha));
    }
}

/// Paints the complete slider geometry (ticks, bowstring track, drop shadows, morphing contour,
/// and teardrop numeric readout) into `window` at `bounds`.
#[allow(clippy::too_many_arguments)]
fn paint_slider_visuals(
    bounds: Bounds<Pixels>,
    visual_ratio: f32,
    morph: f32,
    bend_y: f32,
    tilt_rad: f32,
    metrics: SliderMetrics,
    tick_count: usize,
    dark: bool,
    accent: Hsla,
    formatted_label: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if !w.is_finite() || !h.is_finite() || w <= 2.0 || h <= 2.0 {
        return;
    }

    let visual_ratio = if visual_ratio.is_finite() {
        visual_ratio
    } else {
        0.0
    };
    let morph = if morph.is_finite() { morph } else { 0.0 };
    let bend_y = if bend_y.is_finite() { bend_y } else { 0.0 };
    let tilt_rad = if tilt_rad.is_finite() { tilt_rad } else { 0.0 };

    let ox = f32::from(bounds.origin.x);
    let has_ticks = tick_count > 0;
    let track_cy = metrics.track_cy(bounds, has_ticks);
    let half_track = metrics.track_h * 0.5;
    let pill_hw = metrics.pill_w * 0.5;

    let thumb_x0 = (ox + pill_hw).min(ox + w * 0.5);
    let thumb_x1 = (ox + w - pill_hw).max(thumb_x0);
    let track_x0 = thumb_x0;
    let track_x1 = thumb_x1;

    let r_clamped = visual_ratio.clamp(0.0, 1.0);
    let thumb_x = lerp_f32(thumb_x0, thumb_x1, r_clamped);
    let anchor_y = track_cy + bend_y;

    // 1. Optional subtle circular tick dots anchored below the straight track baseline
    if tick_count >= 2 {
        let base_alpha = 0.22;
        let tick_l = if dark { 1.0 } else { 0.0 };
        let tick_y = track_cy + metrics.tick_dy;
        let denom = (tick_count - 1) as f32;
        for i in 0..tick_count {
            let tick_t = (i as f32) / denom;
            let tx = lerp_f32(thumb_x0, thumb_x1, tick_t);
            let near = (r_clamped - tick_t).abs() < 0.035;
            let r = if near {
                metrics.tick_r + 0.35
            } else {
                metrics.tick_r
            };
            let alpha = if near { base_alpha + 0.16 } else { base_alpha };
            paint_circle(window, tx, tick_y, r, hsla(0.0, 0.0, tick_l, alpha));
        }
    } else if tick_count == 1 {
        let tick_color = if dark {
            hsla(0.0, 0.0, 1.0, 0.22)
        } else {
            hsla(0.0, 0.0, 0.0, 0.22)
        };
        paint_circle(
            window,
            (thumb_x0 + thumb_x1) * 0.5,
            track_cy + metrics.tick_dy,
            metrics.tick_r,
            tick_color,
        );
    }

    // 2. Elastic bowstring track: right muted cubic Bézier + left active cubic Bézier.
    // Endpoints align 1:1 with thumb centers/ticks; ultra-short side segments smoothly
    // taper their outer endpoint toward `anchor_y` to eliminate vertical sliver pop-in.
    let inactive_color = if dark {
        hsla(0.0, 0.0, 1.0, 0.16)
    } else {
        hsla(0.0, 0.0, 0.0, 0.12)
    };

    let dx_r = track_x1 - thumb_x;
    if dx_r > 0.4 {
        let taper_r = (dx_r / 10.0).clamp(0.0, 1.0);
        let right_end_y = lerp_f32(anchor_y, track_cy, taper_r);
        let mid_r = (thumb_x + track_x1) * 0.5;
        paint_bezier_ribbon(
            window,
            (thumb_x, anchor_y),
            (mid_r, anchor_y),
            (mid_r, right_end_y),
            (track_x1, right_end_y),
            half_track,
            inactive_color,
        );
    }

    let dx_l = thumb_x - track_x0;
    if dx_l > 0.4 {
        let taper_l = (dx_l / 10.0).clamp(0.0, 1.0);
        let left_end_y = lerp_f32(anchor_y, track_cy, taper_l);
        let mid_l = (track_x0 + thumb_x) * 0.5;
        paint_bezier_ribbon(
            window,
            (track_x0, left_end_y),
            (mid_l, left_end_y),
            (mid_l, anchor_y),
            (thumb_x, anchor_y),
            half_track,
            accent,
        );
    }

    // 3. Morphing 64-vertex stadium pill <-> upright teardrop contour (with inertial sway)
    let mut contour = build_morphed_contour(thumb_x, anchor_y, morph, metrics);
    let m_unit = morph.clamp(0.0, 1.0);
    let angle = tilt_rad * m_unit;
    let has_tilt = angle.abs() > 1e-4;
    let (sin_a, cos_a) = if has_tilt {
        angle.sin_cos()
    } else {
        (0.0, 1.0)
    };
    if has_tilt {
        for pt in &mut contour {
            *pt = rotate_point_cs(pt.0, pt.1, thumb_x, anchor_y, cos_a, sin_a);
        }
    }

    // Multi-layer soft vector drop shadow behind the morphing contour
    let shadow_layers: [(f32, f32, f32); 3] = [
        (
            lerp_f32(2.2, 4.6, m_unit),
            lerp_f32(2.0, 5.5, m_unit),
            if dark { 0.14 } else { 0.065 },
        ),
        (
            lerp_f32(1.0, 2.3, m_unit),
            lerp_f32(1.2, 3.0, m_unit),
            if dark { 0.18 } else { 0.085 },
        ),
        (
            0.35,
            lerp_f32(0.6, 1.4, m_unit),
            if dark { 0.16 } else { 0.08 },
        ),
    ];
    for (expand, dy, alpha) in shadow_layers {
        let shadow_pts = offset_contour(&contour, expand, dy);
        paint_closed_contour(window, &shadow_pts, hsla(0.0, 0.0, 0.0, alpha));
    }

    // Warm accent shadow halo matching the lifted teardrop glow
    if m_unit > 0.05 {
        let glow_pts = offset_contour(
            &contour,
            lerp_f32(1.2, 3.8, m_unit),
            lerp_f32(1.2, 3.2, m_unit),
        );
        let glow_alpha = (if dark { 0.24 } else { 0.17 }) * m_unit;
        paint_closed_contour(window, &glow_pts, accent.alpha(glow_alpha));
    }

    // Outer solid accent silhouette (serves as resting border and full teardrop body)
    paint_closed_contour(window, &contour, accent);

    // Inner surface fill cross-fades cleanly white -> warm pale accent tint -> solid accent
    let fill_t = smoothstep(0.08, 0.88, m_unit);
    if fill_t < 0.995 {
        let rest_fill: Hsla = if dark { rgb(0x2B2E36).into() } else { white() };
        let inner_color = lerp_rgba(rest_fill, accent, fill_t);
        let inset = metrics.pill_stroke * (1.0 - fill_t * 0.65);
        let inner_pts = offset_contour(&contour, -inset, 0.0);
        paint_closed_contour(window, &inner_pts, inner_color);
    }

    // Whisper-subtle inner top specular rim crescent along the upper teardrop bulb
    if m_unit > 0.25 {
        paint_specular_crescent(
            window, thumb_x, anchor_y, morph, m_unit, cos_a, sin_a, has_tilt, metrics, dark,
        );
    }

    // 4. Centered crisp white semibold tabular numeric value inside the teardrop belly
    let text_alpha = smoothstep(0.30, 0.82, m_unit);
    if text_alpha > 0.01 && !formatted_label.is_empty() {
        let tip_y = anchor_y + metrics.tip_offset;
        let belly_cy = tip_y - 1.56 * metrics.drop_r;
        let text_cy = lerp_f32(anchor_y, belly_cy, m_unit);
        let (label_cx, label_cy) = if has_tilt {
            rotate_point_cs(thumb_x, text_cy, thumb_x, anchor_y, cos_a, sin_a)
        } else {
            (thumb_x, text_cy)
        };

        let base_font = window.text_style().font();
        let font = Font {
            weight: FontWeight::SEMIBOLD,
            features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
            ..base_font
        };
        let label = SharedString::from(formatted_label.to_string());
        let label_len = label.len();
        let text_color = teardrop_ink_color(accent).alpha(text_alpha);
        let make_run = || TextRun {
            len: label_len,
            font: font.clone(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };

        let mut font_sz = metrics.font_size;
        let mut shaped = window
            .text_system()
            .shape_line(label.clone(), px(font_sz), &[make_run()], None);
        let max_inner_w = metrics.drop_r * 1.68;
        let measured_w = f32::from(shaped.width);
        if measured_w > max_inner_w && measured_w > 1.0 {
            font_sz = (font_sz * (max_inner_w / measured_w)).clamp(8.0, font_sz);
            shaped = window
                .text_system()
                .shape_line(label, px(font_sz), &[make_run()], None);
        }

        let box_w = metrics.drop_r * 2.0;
        let line_h = font_sz * 1.2;
        let origin = point(px(label_cx - box_w * 0.5), px(label_cy - line_h * 0.5));
        let _ = shaped.paint(
            origin,
            px(line_h),
            TextAlign::Center,
            Some(px(box_w)),
            window,
            cx,
        );
    }
}

/// Stateful model backing a [`Slider`].
///
/// Each rendered slider instance owns its own `Entity<SliderState>` containing isolated
/// bounds, drag state, and spring physics channels.
pub struct SliderState {
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: Rc<Cell<bool>>,
    motion: Rc<RefCell<SliderMotion>>,
}

impl Default for SliderState {
    fn default() -> Self {
        Self::new()
    }
}

impl EventEmitter<SliderEvent> for SliderState {}

impl SliderState {
    pub fn new() -> Self {
        Self {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 0.0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            dragging: Rc::new(Cell::new(false)),
            motion: Rc::new(RefCell::new(SliderMotion::new(0.0))),
        }
    }

    pub fn min(mut self, min: f32) -> Self {
        self.min = if min.is_finite() { min } else { 0.0 };
        self.value = self.clamp_and_snap(self.value);
        let ratio = self.ratio();
        self.motion.borrow_mut().visual_ratio = SpringChannel::new(ratio);
        self
    }

    pub fn max(mut self, max: f32) -> Self {
        self.max = if max.is_finite() { max } else { 0.0 };
        self.value = self.clamp_and_snap(self.value);
        let ratio = self.ratio();
        self.motion.borrow_mut().visual_ratio = SpringChannel::new(ratio);
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = if step.is_finite() && step > 0.0 {
            step
        } else {
            0.0
        };
        self.value = self.clamp_and_snap(self.value);
        let ratio = self.ratio();
        self.motion.borrow_mut().visual_ratio = SpringChannel::new(ratio);
        self
    }

    pub fn default_value(mut self, value: f32) -> Self {
        self.value = self.clamp_and_snap(value);
        let ratio = self.ratio();
        self.motion.borrow_mut().visual_ratio = SpringChannel::new(ratio);
        self
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Programmatically updates the slider value without emitting [`SliderEvent::Change`].
    pub fn set_value(&mut self, value: f32, _window: &mut Window, cx: &mut Context<Self>) {
        self.sync_value(value, cx);
    }

    /// Programmatically updates the slider value without requiring a [`Window`] reference
    /// and without emitting [`SliderEvent::Change`].
    pub fn sync_value(&mut self, value: f32, cx: &mut Context<Self>) {
        let next = self.clamp_and_snap(value);
        if !self.value.is_finite() || (self.value - next).abs() > f32::EPSILON {
            self.value = next;
            let ratio = self.ratio();
            self.motion.borrow_mut().visual_ratio.snap(ratio, Instant::now());
            cx.notify();
        }
    }

    /// Immediately cancels any active drag or spring overlay animation, snapping
    /// morph and bowstring bend back to resting state (`0.0`).
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.reset_drag_state();
        cx.notify();
    }

    fn reset_drag_state(&mut self) {
        self.dragging.set(false);
        let now = Instant::now();
        let mut m = self.motion.borrow_mut();
        m.morph.snap(0.0, now);
        m.bend_y.snap(0.0, now);
        m.tilt.snap(0.0, now);
        m.target_bend_y = 0.0;
        m.target_tilt = 0.0;
        m.grab_bend_offset = 0.0;
        m.grab_start_y = 0.0;
        m.grab_offset_x = 0.0;
        m.last_pointer_x = 0.0;
        m.last_bend_y = 0.0;
        m.bend_vel = 0.0;
        m.last_move_at = None;
    }

    /// Nudges the slider down (`dir < 0`) or up (`dir > 0`) by 1 step on discrete ranges
    /// or ~10% of the span on fine ranges, emitting [`SliderEvent::Change`].
    pub fn nudge(&mut self, dir: f32, cx: &mut Context<Self>) {
        if let Some(next) = self.compute_nudge(dir) {
            self.value = next;
            let target_ratio = self.ratio();
            self.motion
                .borrow_mut()
                .visual_ratio
                .retarget(target_ratio, Instant::now());
            cx.emit(SliderEvent::Change(SliderValue::Single(next)));
            cx.notify();
        }
    }

    fn compute_nudge(&self, dir: f32) -> Option<f32> {
        let (lo, hi) = self.normalized_range();
        let span = hi - lo;
        if !span.is_finite() || span <= f32::EPSILON || !dir.is_finite() || dir == 0.0 {
            return None;
        }
        let delta = if self.step > 0.0 && self.step.is_finite() {
            let steps_total = span / self.step;
            if steps_total <= 20.0 {
                dir.signum() * self.step
            } else {
                let jump_steps = (span * 0.10 / self.step).round().max(1.0);
                dir.signum() * jump_steps * self.step
            }
        } else {
            dir.signum() * span * 0.10
        };
        let base = self.clamp_and_snap(self.value);
        let next = self.clamp_and_snap(base + delta);
        if (base - next).abs() > f32::EPSILON {
            Some(next)
        } else {
            None
        }
    }

    #[inline]
    fn normalized_range(&self) -> (f32, f32) {
        let a = if self.min.is_finite() { self.min } else { 0.0 };
        let b = if self.max.is_finite() { self.max } else { 0.0 };
        if a <= b { (a, b) } else { (b, a) }
    }

    #[inline]
    fn clamp_and_snap(&self, value: f32) -> f32 {
        let (lo, hi) = self.normalized_range();
        if !value.is_finite() {
            return lo;
        }
        let clamped = value.clamp(lo, hi);
        if self.step > 0.0 && self.step.is_finite() {
            let steps = ((clamped - lo) / self.step).round();
            let snapped = lo + steps * self.step;
            if snapped.is_finite() {
                snapped.clamp(lo, hi)
            } else {
                clamped
            }
        } else {
            clamped
        }
    }

    #[inline]
    fn ratio(&self) -> f32 {
        let (lo, hi) = self.normalized_range();
        let span = hi - lo;
        if !span.is_finite() || span <= f32::EPSILON || !self.value.is_finite() {
            0.0
        } else {
            let r = (self.value - lo) / span;
            if r.is_finite() {
                r.clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }

    #[inline]
    fn is_coarse_discrete(&self) -> bool {
        let (lo, hi) = self.normalized_range();
        let span = hi - lo;
        span.is_finite()
            && self.step > 0.0
            && self.step.is_finite()
            && (span / self.step) <= 8.0 + 1e-4
    }

    fn begin_drag(&mut self, pos: Point<Pixels>, reduce_motion: bool, cx: &mut Context<Self>) {
        let changed = self.begin_drag_at(pos, reduce_motion, Instant::now());
        if changed {
            cx.emit(SliderEvent::Change(SliderValue::Single(self.value)));
        }
        cx.notify();
    }

    fn begin_drag_at(&mut self, pos: Point<Pixels>, reduce_motion: bool, now: Instant) -> bool {
        self.dragging.set(true);
        let bounds = self.bounds.get();
        let (compact, has_ticks) = {
            let m = self.motion.borrow();
            (m.compact, m.has_ticks)
        };
        let metrics = SliderMetrics::for_mode(compact);
        let track_cy = metrics.track_cy(bounds, has_ticks);
        let width = f32::from(bounds.size.width);
        let ox = f32::from(bounds.origin.x);
        let pointer_x = f32::from(pos.x);
        let raw_pointer_y = f32::from(pos.y);
        let pointer_y = if raw_pointer_y.is_finite() {
            raw_pointer_y
        } else {
            track_cy
        };
        let pill_hw = metrics.pill_w * 0.5;

        let grabbed_thumb = if width.is_finite() && width > 1.0 && pointer_x.is_finite() {
            let thumb_x0 = (ox + pill_hw).min(ox + width * 0.5);
            let thumb_x1 = (ox + width - pill_hw).max(thumb_x0);
            let thumb_x = lerp_f32(thumb_x0, thumb_x1, self.ratio());
            if (pointer_x - thumb_x).abs() <= pill_hw + 6.0 {
                Some((pointer_x - thumb_x).clamp(-pill_hw, pill_hw))
            } else {
                None
            }
        } else {
            None
        };

        {
            let mut m = self.motion.borrow_mut();
            m.grab_offset_x = grabbed_thumb.unwrap_or(0.0);
            m.target_tilt = 0.0;
            m.bend_vel = 0.0;
            m.last_pointer_x = if pointer_x.is_finite() { pointer_x } else { 0.0 };
            m.last_move_at = Some(now);

            if reduce_motion {
                m.morph.snap(1.0, now);
                m.target_bend_y = 0.0;
                m.bend_y.snap(0.0, now);
                m.tilt.snap(0.0, now);
                m.last_bend_y = 0.0;
                m.grab_bend_offset = 0.0;
                m.grab_start_y = pointer_y;
            } else {
                let (live_bend, _) =
                    m.bend_y
                        .advance(0.0, bowstring_pluck_spring(), 0.04, now, false);
                let initial_target = metrics.clamp_bend_headroom(
                    rubberband(pointer_y - track_cy, metrics.max_bend),
                    track_cy,
                );
                m.grab_start_y = pointer_y;
                m.grab_bend_offset = live_bend - initial_target;
                m.target_bend_y = live_bend;
                m.bend_y.snap(live_bend, now);
                m.last_bend_y = live_bend;
                m.morph.retarget(1.0, now);
            }
        }

        if grabbed_thumb.is_some() {
            // Preserve exact value on thumb press so the pill blooms in-place without jumping.
            false
        } else {
            self.update_pointer_at(pos, reduce_motion, now)
        }
    }

    fn update_from_pointer(
        &mut self,
        pos: Point<Pixels>,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        if self.update_pointer_at(pos, reduce_motion, Instant::now()) {
            cx.emit(SliderEvent::Change(SliderValue::Single(self.value)));
            cx.notify();
        }
    }

    fn update_pointer_at(&mut self, pos: Point<Pixels>, reduce_motion: bool, now: Instant) -> bool {
        let bounds = self.bounds.get();
        let width = f32::from(bounds.size.width);
        if !width.is_finite() || width <= 1.0 {
            return false;
        }
        let pointer_x = f32::from(pos.x);
        let pointer_y = f32::from(pos.y);
        if !pointer_x.is_finite() || !pointer_y.is_finite() {
            return false;
        }
        let (compact, has_ticks, grab_offset_x) = {
            let m = self.motion.borrow();
            (m.compact, m.has_ticks, m.grab_offset_x)
        };
        let metrics = SliderMetrics::for_mode(compact);
        let ox = f32::from(bounds.origin.x);
        let pill_hw = metrics.pill_w * 0.5;
        let thumb_x0 = (ox + pill_hw).min(ox + width * 0.5);
        let thumb_x1 = (ox + width - pill_hw).max(thumb_x0);
        let travel = (thumb_x1 - thumb_x0).max(1.0);

        let effective_x = pointer_x - grab_offset_x;
        let ratio = ((effective_x - thumb_x0) / travel).clamp(0.0, 1.0);
        let (lo, hi) = self.normalized_range();
        let raw = lo + ratio * (hi - lo);
        let next = self.clamp_and_snap(raw);
        let changed = !self.value.is_finite() || (self.value - next).abs() > f32::EPSILON;
        if changed {
            self.value = next;
        }

        let snapped_ratio = self.ratio();
        let track_cy = metrics.track_cy(bounds, has_ticks);
        let raw_target_bend = if reduce_motion {
            0.0
        } else {
            let raw_dy = pointer_y - track_cy;
            metrics.clamp_bend_headroom(rubberband(raw_dy, metrics.max_bend), track_cy)
        };

        {
            let mut m = self.motion.borrow_mut();
            let bend = if reduce_motion {
                m.grab_bend_offset = 0.0;
                0.0
            } else {
                let start_y = m.grab_start_y;
                let blended = blend_regrab_bend(
                    raw_target_bend,
                    &mut m.grab_bend_offset,
                    start_y,
                    pointer_y,
                );
                metrics.clamp_bend_headroom(blended, track_cy)
            };

            if reduce_motion {
                m.target_tilt = 0.0;
                m.tilt.snap(0.0, now);
                m.bend_vel = 0.0;
                m.last_bend_y = 0.0;
                m.last_pointer_x = pointer_x;
                m.last_move_at = Some(now);
            } else {
                match m.last_move_at {
                    None => {
                        m.last_pointer_x = pointer_x;
                        m.last_bend_y = bend;
                        m.last_move_at = Some(now);
                    }
                    Some(prev_at) => {
                        let dt = now.saturating_duration_since(prev_at).as_secs_f32();
                        if (0.002..=0.12).contains(&dt) {
                            let vx = (pointer_x - m.last_pointer_x) / dt;
                            if vx.is_finite() {
                                let raw_tilt = (-vx * 0.00024).clamp(-0.17, 0.17);
                                let next_tilt =
                                    (m.target_tilt * 0.45 + raw_tilt * 0.55).clamp(-0.17, 0.17);
                                if m.tilt.velocity == 0.0
                                    && (m.tilt.position - m.tilt.target).abs() <= f32::EPSILON
                                {
                                    m.tilt.retarget(next_tilt, now);
                                }
                                m.target_tilt = next_tilt;
                            }
                            let v_y = ((bend - m.last_bend_y) / dt).clamp(-850.0, 850.0);
                            if v_y.is_finite() {
                                m.bend_vel = (m.bend_vel * 0.45 + v_y * 0.55).clamp(-850.0, 850.0);
                            }
                            m.last_pointer_x = pointer_x;
                            m.last_bend_y = bend;
                            m.last_move_at = Some(now);
                        } else if dt > 0.12 {
                            m.target_tilt = 0.0;
                            m.bend_vel = 0.0;
                            m.last_pointer_x = pointer_x;
                            m.last_bend_y = bend;
                            m.last_move_at = Some(now);
                        }
                    }
                }
            }

            m.target_bend_y = bend;
            m.bend_y.snap(bend, now);
            if reduce_motion || !self.is_coarse_discrete() {
                m.visual_ratio.snap(snapped_ratio, now);
            } else {
                m.visual_ratio.retarget(snapped_ratio, now);
            }
        }

        changed
    }

    fn end_drag(&mut self, reduce_motion: bool, cx: &mut Context<Self>) {
        if self.end_drag_at(reduce_motion, Instant::now()) {
            cx.notify();
        }
    }

    fn end_drag_at(&mut self, reduce_motion: bool, now: Instant) -> bool {
        if !self.dragging.replace(false) {
            return false;
        }
        let mut m = self.motion.borrow_mut();
        let stale_move = m
            .last_move_at
            .map(|t| now.saturating_duration_since(t).as_secs_f32() > 0.045)
            .unwrap_or(true);
        let release_bend_vel = if reduce_motion || stale_move || !m.bend_vel.is_finite() {
            0.0
        } else {
            m.bend_vel.clamp(-850.0, 850.0)
        };

        m.target_bend_y = 0.0;
        m.grab_bend_offset = 0.0;
        m.grab_start_y = 0.0;
        m.grab_offset_x = 0.0;
        m.target_tilt = 0.0;
        m.bend_vel = 0.0;
        m.last_bend_y = 0.0;
        m.last_move_at = None;

        if reduce_motion {
            m.morph.snap(0.0, now);
            m.bend_y.snap(0.0, now);
            m.tilt.snap(0.0, now);
        } else {
            m.morph.retarget(0.0, now);
            m.bend_y.velocity = release_bend_vel;
            m.bend_y.updated_at = now;
            m.bend_y.retarget(0.0, now);
            m.tilt.retarget(0.0, now);
        }
        true
    }
}

/// Elastic bowstring morphing slider modeled 1:1 on the teardrop-balloon interaction:
/// - Resting horizontal stadium pill with accent border and optional baseline tick dots.
/// - Press/drag smoothly morphs the 64-vertex contour into an upright solid teardrop pin
///   carrying a crisp tabular value readout.
/// - Vertical drag bends the track like an elastic bowstring with progressive rubber-band
///   resistance and releases with an underdamped guitar-string pluck.
#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    style: StyleRefinement,
    compact: bool,
    accent: Option<Hsla>,
    ticks: Option<usize>,
    leading_icon: Option<IconName>,
    trailing_icon: Option<IconName>,
    formatter: Option<Arc<dyn Fn(f32) -> String>>,
    allow_unclipped_overlay: bool,
}

impl Slider {
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            style: StyleRefinement::default(),
            compact: false,
            accent: None,
            ticks: None,
            leading_icon: None,
            trailing_icon: None,
            formatter: None,
            allow_unclipped_overlay: true,
        }
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn accent(mut self, color: impl Into<Hsla>) -> Self {
        self.accent = Some(color.into());
        self
    }

    pub fn ticks(mut self, count: usize) -> Self {
        self.ticks = Some(count);
        self
    }

    pub fn leading_icon(mut self, icon: IconName) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: IconName) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn format_value(mut self, f: impl Fn(f32) -> String + 'static) -> Self {
        self.formatter = Some(Arc::new(f));
        self
    }

    /// Controls whether the slider may paint into the deferred unclipped overlay pass
    /// and accept pointer interaction. Set to `false` when fading out or occluded by a modal.
    pub fn allow_unclipped_overlay(mut self, allow: bool) -> Self {
        self.allow_unclipped_overlay = allow;
        self
    }
}

impl Styled for Slider {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Renders a crisp flanking icon glyph, drawing optically matched vector bars for
/// `IconName::Minus` / `IconName::Plus` so both render sharply without requiring
/// additional bundled SVG assets.
fn render_flanking_glyph(icon: IconName, color: Hsla) -> impl IntoElement {
    match icon {
        IconName::Minus => div()
            .w(px(12.0))
            .h(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(9.0)).h(px(1.6)).rounded_full().bg(color))
            .into_any_element(),
        IconName::Plus => div()
            .w(px(12.0))
            .h(px(12.0))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(9.0)).h(px(1.6)).rounded_full().bg(color))
            .child(
                div()
                    .absolute()
                    .w(px(1.6))
                    .h(px(9.0))
                    .rounded_full()
                    .bg(color),
            )
            .into_any_element(),
        other => Icon::new(other).xsmall().text_color(color).into_any_element(),
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let reduce_motion = cx.reduce_motion();
        let metrics = SliderMetrics::for_mode(self.compact);
        let tick_count = self.ticks.unwrap_or(if self.compact { 0 } else { 5 });
        let has_ticks = tick_count > 0;
        let accent: Hsla = self.accent.unwrap_or_else(|| rgb(DEFAULT_ACCENT_HEX).into());
        let allow_overlay = self.allow_unclipped_overlay;

        // End drag immediately on focus loss (e.g. Alt+Tab) or when disabled/occluded
        // so a teardrop can never get stuck on screen.
        if self.state.read(cx).dragging.get() && (!window.is_window_active() || !allow_overlay) {
            self.state.update(cx, |s, cx| s.cancel_drag(cx));
        }

        let state_ref = self.state.read(cx);
        let target_ratio = state_ref.ratio();
        let current_val = state_ref.value();
        let bounds_cell = Rc::clone(&state_ref.bounds);
        let dragging_cell = Rc::clone(&state_ref.dragging);
        let motion_rc = Rc::clone(&state_ref.motion);
        let is_dragging = dragging_cell.get();
        let coarse = state_ref.is_coarse_discrete();

        let now = Instant::now();
        let (morph_val, bend_val, visual_ratio, tilt_val, is_animating, bend_moving) = {
            let mut m = motion_rc.borrow_mut();
            m.compact = self.compact;
            m.has_ticks = has_ticks;

            let morph_target = if is_dragging { 1.0 } else { 0.0 };
            let morph_cfg = if is_dragging {
                morph_open_spring()
            } else {
                morph_close_spring()
            };
            let (morph_pos, morph_moving) =
                m.morph
                    .advance(morph_target, morph_cfg, 1e-3, now, reduce_motion);

            let (bend_pos, bend_moving) = if is_dragging {
                let b = if reduce_motion { 0.0 } else { m.target_bend_y };
                m.bend_y.snap(b, now);
                (b, false)
            } else {
                m.bend_y
                    .advance(0.0, bowstring_pluck_spring(), 0.04, now, reduce_motion)
            };

            let (vis_ratio, ratio_moving) = if is_dragging && !coarse {
                m.visual_ratio.snap(target_ratio, now);
                (target_ratio, false)
            } else {
                m.visual_ratio.advance(
                    target_ratio,
                    ratio_glide_spring(),
                    1e-3,
                    now,
                    reduce_motion,
                )
            };

            let (tilt_pos, tilt_moving) = if is_dragging {
                if reduce_motion {
                    m.target_tilt = 0.0;
                    m.tilt.snap(0.0, now);
                    (0.0, false)
                } else {
                    if m.last_move_at
                        .is_some_and(|t| now.saturating_duration_since(t).as_secs_f32() > 0.045)
                    {
                        m.target_tilt = 0.0;
                    }
                    let target = m.target_tilt;
                    let (pos, moving) =
                        m.tilt.advance(target, tilt_sway_spring(), 1e-3, now, false);
                    (pos, moving || target.abs() > 1e-3)
                }
            } else {
                m.target_tilt = 0.0;
                m.tilt
                    .advance(0.0, tilt_sway_spring(), 1e-3, now, reduce_motion)
            };

            (
                morph_pos,
                bend_pos,
                vis_ratio,
                tilt_pos,
                morph_moving || bend_moving || ratio_moving || tilt_moving,
                bend_moving,
            )
        };

        if is_animating {
            window.request_animation_frame();
        }

        let is_active = is_dragging
            || morph_val > 0.002
            || bend_val.abs() > 0.05
            || bend_moving
            || tilt_val.abs() > 0.002;
        let use_overlay = is_active && allow_overlay;
        let formatted_label = if is_active {
            match &self.formatter {
                Some(f) => f(current_val),
                None => format!("{}", current_val.round() as i32),
            }
        } else {
            String::new()
        };

        let container_h = if has_ticks {
            metrics.container_h
        } else if self.compact {
            metrics.container_h
        } else {
            24.0
        };

        let at_min = target_ratio <= 1e-4;
        let at_max = target_ratio >= 1.0 - 1e-4;
        let icon_color = if dark {
            hsla(0.0, 0.0, 1.0, 0.50)
        } else {
            hsla(0.0, 0.0, 0.0, 0.45)
        };
        let icon_disabled_color = icon_color.alpha(icon_color.a * 0.42);
        let icon_hover_bg = if dark {
            hsla(0.0, 0.0, 1.0, 0.09)
        } else {
            hsla(0.0, 0.0, 0.0, 0.06)
        };
        let icon_top_offset = if has_ticks { 3.5 } else { (container_h - 18.0) * 0.5 };

        let state_down = self.state.clone();
        let state_paint = self.state.clone();
        let dragging_paint = Rc::clone(&dragging_cell);
        let bounds_prepaint = Rc::clone(&bounds_cell);
        let bounds_overlay = Rc::clone(&bounds_cell);
        let label_inline = formatted_label.clone();

        let track_box = div()
            .flex_1()
            .min_w(px(36.0))
            .h(px(container_h))
            .relative()
            .when(allow_overlay, |el| {
                el.cursor(if is_dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .occlude()
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    let reduce = cx.reduce_motion();
                    state_down.update(cx, |s, cx| s.begin_drag(event.position, reduce, cx));
                    window.refresh();
                })
            })
            // Inline canvas: always captures bounds, registers capture-phase drag listeners
            // when interactive, and paints directly inline when resting or when overlay is suppressed.
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        bounds_prepaint.set(bounds);
                    },
                    move |bounds, (), window, cx| {
                        if allow_overlay {
                            let state_move = state_paint.clone();
                            let dragging_move = Rc::clone(&dragging_paint);
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase != DispatchPhase::Capture || !dragging_move.get() {
                                        return;
                                    }
                                    let reduce = cx.reduce_motion();
                                    if !window.is_window_active()
                                        || event.pressed_button != Some(MouseButton::Left)
                                    {
                                        state_move.update(cx, |s, cx| s.end_drag(reduce, cx));
                                        window.refresh();
                                        return;
                                    }
                                    state_move.update(cx, |s, cx| {
                                        s.update_from_pointer(event.position, reduce, cx)
                                    });
                                    window.refresh();
                                    cx.stop_propagation();
                                },
                            );

                            let state_up = state_paint.clone();
                            let dragging_up = Rc::clone(&dragging_paint);
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture
                                        && event.button == MouseButton::Left
                                        && dragging_up.get()
                                    {
                                        let reduce = cx.reduce_motion();
                                        state_up.update(cx, |s, cx| s.end_drag(reduce, cx));
                                        window.refresh();
                                    }
                                },
                            );
                        }

                        if !use_overlay {
                            let inline_morph = if is_active { morph_val } else { 0.0 };
                            let inline_bend = if is_active { bend_val } else { 0.0 };
                            let inline_tilt = if is_active { tilt_val } else { 0.0 };
                            paint_slider_visuals(
                                bounds,
                                visual_ratio,
                                inline_morph,
                                inline_bend,
                                inline_tilt,
                                metrics,
                                tick_count,
                                dark,
                                accent,
                                &label_inline,
                                window,
                                cx,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            // When active (dragging, morphing, or bowstring plucking) and overlay is allowed,
            // draw in a deferred top-priority pass with no ancestor content mask so scroll
            // containers & tight toolbars never clip the rising teardrop or bowstring bend.
            .when(use_overlay, |el| {
                el.child(
                    deferred(
                        canvas(
                            |_, _, _| {},
                            move |fallback_bounds, (), window, cx| {
                                let captured = bounds_overlay.get();
                                let paint_bounds = if f32::from(captured.size.width) > 1.0 {
                                    captured
                                } else {
                                    fallback_bounds
                                };
                                window.with_content_mask(None, |window| {
                                    paint_slider_visuals(
                                        paint_bounds,
                                        visual_ratio,
                                        morph_val,
                                        bend_val,
                                        tilt_val,
                                        metrics,
                                        tick_count,
                                        dark,
                                        accent,
                                        &formatted_label,
                                        window,
                                        cx,
                                    );
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .with_priority(ACTIVE_OVERLAY_PRIORITY),
                )
            });

        let mut root = div()
            .when(
                self.style.flex_grow.is_none() && self.style.size.width.is_none(),
                |el| el.w_full(),
            )
            .h(px(container_h))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(4.0))
            .when_some(self.leading_icon, |row, icon| {
                let state_dec = self.state.clone();
                let color = if at_min {
                    icon_disabled_color
                } else {
                    icon_color
                };
                row.child(
                    div()
                        .id(("slider-dec", self.state.entity_id()))
                        .mt(px(icon_top_offset))
                        .size(px(18.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(allow_overlay && !at_min, |el| {
                            el.cursor_pointer()
                                .hover(move |s| s.bg(icon_hover_bg))
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    state_dec.update(cx, |s, cx| s.nudge(-1.0, cx));
                                    window.refresh();
                                })
                        })
                        .child(render_flanking_glyph(icon, color)),
                )
            })
            .child(track_box)
            .when_some(self.trailing_icon, |row, icon| {
                let state_inc = self.state.clone();
                let color = if at_max {
                    icon_disabled_color
                } else {
                    icon_color
                };
                row.child(
                    div()
                        .id(("slider-inc", self.state.entity_id()))
                        .mt(px(icon_top_offset))
                        .size(px(18.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(allow_overlay && !at_max, |el| {
                            el.cursor_pointer()
                                .hover(move |s| s.bg(icon_hover_bg))
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    state_inc.update(cx, |s, cx| s.nudge(1.0, cx));
                                    window.refresh();
                                })
                        })
                        .child(render_flanking_glyph(icon, color)),
                )
            });

        root.style().refine(&self.style);
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rubberband_monotonic_bounded_and_antisymmetric() {
        let max_bend = 22.0_f32;
        assert_eq!(rubberband(0.0, max_bend), 0.0);

        let samples = [0.0_f32, 2.0, 8.0, 20.0, 60.0, 250.0, 10_000.0];
        let mut prev = -1.0_f32;
        for &dy in &samples {
            let b = rubberband(dy, max_bend);
            assert!(b.is_finite());
            assert!(b > prev, "rubberband must be strictly increasing at dy={dy}");
            assert!(
                b < max_bend,
                "rubberband({dy}, {max_bend}) = {b} must stay strictly below max_bend"
            );
            let neg = rubberband(-dy, max_bend);
            assert!(
                (b + neg).abs() < 1e-5,
                "rubberband must be antisymmetric at dy={dy}: {b} vs {neg}"
            );
            prev = b;
        }
        assert!(
            rubberband(10_000.0, max_bend) > max_bend * 0.99,
            "rubberband must approach max_bend asymptotically"
        );
    }

    #[test]
    fn contour_pill_and_teardrop_are_finite_symmetric_and_well_formed() {
        let cx = 120.0_f32;
        let anchor_y = 80.0_f32;

        for metrics in [SliderMetrics::STANDARD, SliderMetrics::COMPACT] {
            for morph in [0.0_f32, 0.5, 1.0] {
                let pts = build_morphed_contour(cx, anchor_y, morph, metrics);

                // All points finite
                for (i, &(x, y)) in pts.iter().enumerate() {
                    assert!(
                        x.is_finite() && y.is_finite(),
                        "non-finite point at idx={i}, morph={morph}"
                    );
                }

                // Top-center and bottom-center sit on center axis
                assert!((pts[0].0 - cx).abs() < 1e-4);
                assert!((pts[CONTOUR_POINTS / 2].0 - cx).abs() < 1e-4);

                // Exact mirror symmetry across cx for all paired vertices
                for k in 1..(CONTOUR_POINTS / 2) {
                    let right = pts[k];
                    let left = pts[CONTOUR_POINTS - k];
                    assert!(
                        ((right.0 - cx) + (left.0 - cx)).abs() < 1e-3,
                        "X asymmetry at k={k}, morph={morph}: left={left:?}, right={right:?}"
                    );
                    assert!(
                        (right.1 - left.1).abs() < 1e-3,
                        "Y asymmetry at k={k}, morph={morph}: left={left:?}, right={right:?}"
                    );
                }
            }

            // Pill (m = 0): exact dimensions centered at (cx, anchor_y)
            let pill = build_morphed_contour(cx, anchor_y, 0.0, metrics);
            assert!((pill[0].1 - (anchor_y - metrics.pill_h * 0.5)).abs() < 1e-3);
            assert!((pill[CONTOUR_POINTS / 2].1 - (anchor_y + metrics.pill_h * 0.5)).abs() < 1e-3);
            assert!((pill[QUADRANT_SAMPLES].0 - (cx + metrics.pill_w * 0.5)).abs() < 1e-3);

            // Teardrop (m = 1): bulb top above belly, rounded bottom apex near anchor_y + tip_offset
            let drop = build_morphed_contour(cx, anchor_y, 1.0, metrics);
            let expected_tip_y = anchor_y + metrics.tip_offset;
            let expected_belly_cy = expected_tip_y - 1.56 * metrics.drop_r;
            let expected_top_y = expected_belly_cy - metrics.drop_r;

            assert!((drop[0].1 - expected_top_y).abs() < 1e-3);
            assert!(drop[0].1 < expected_belly_cy);
            assert!((drop[CONTOUR_POINTS / 2].1 - expected_tip_y).abs() < 1e-3);

            // Rounded horizontal-tangent apex: neighbor vertices have much larger |dx| than |dy|
            let apex = drop[CONTOUR_POINTS / 2];
            let adj = drop[CONTOUR_POINTS / 2 - 1];
            let dx = (adj.0 - apex.0).abs();
            let dy = (apex.1 - adj.1).abs();
            assert!(
                dx > dy * 2.0,
                "teardrop apex must be smoothly rounded, not a razor needle: dx={dx}, dy={dy}"
            );
        }
    }

    #[test]
    fn underdamped_bowstring_spring_overshoots_once_and_settles_within_two_seconds() {
        let cfg = bowstring_pluck_spring();
        let mut state = SpringState {
            position: 20.0,
            velocity: 0.0,
        };
        let dt = 1.0 / 120.0;
        let mut min_pos = state.position;
        let mut settled_at_step = None;

        for step in 1..=240 {
            state = cfg.step(state, 0.0, dt);
            min_pos = min_pos.min(state.position);
            if state.position.abs() <= 0.04 && state.velocity.abs() <= 0.4 {
                settled_at_step = Some(step);
                break;
            }
        }

        assert!(
            min_pos < -1.5,
            "underdamped bowstring spring must visibly overshoot 0.0, got min_pos={min_pos}"
        );
        assert!(
            settled_at_step.is_some(),
            "bowstring spring failed to settle within 2s: final={state:?}"
        );
    }

    #[test]
    fn clamp_and_snap_handles_continuous_and_discrete_ranges() {
        // Continuous-like zoom density range: 32..112 step 2
        let zoom = SliderState::new().min(32.0).max(112.0).step(2.0);
        assert_eq!(zoom.clamp_and_snap(10.0), 32.0);
        assert_eq!(zoom.clamp_and_snap(32.0), 32.0);
        assert_eq!(zoom.clamp_and_snap(62.0), 62.0);
        assert_eq!(zoom.clamp_and_snap(62.9), 62.0);
        assert_eq!(zoom.clamp_and_snap(63.1), 64.0);
        assert_eq!(zoom.clamp_and_snap(200.0), 112.0);

        // Coarse discrete late-night day-end range: 24..28 step 1
        let day_end = SliderState::new().min(24.0).max(28.0).step(1.0);
        assert_eq!(day_end.clamp_and_snap(20.0), 24.0);
        assert_eq!(day_end.clamp_and_snap(24.4), 24.0);
        assert_eq!(day_end.clamp_and_snap(24.6), 25.0);
        assert_eq!(day_end.clamp_and_snap(26.0), 26.0);
        assert_eq!(day_end.clamp_and_snap(27.8), 28.0);
        assert_eq!(day_end.clamp_and_snap(31.0), 28.0);
    }

    #[test]
    fn non_finite_inputs_never_panic_and_stay_finite() {
        let s = SliderState::new()
            .min(f32::NAN)
            .max(f32::INFINITY)
            .step(f32::NAN)
            .default_value(f32::NEG_INFINITY);
        assert!(s.value().is_finite());
        assert!(s.ratio().is_finite());
        assert_eq!(s.value(), 0.0);
        assert_eq!(s.ratio(), 0.0);
        assert_eq!(s.clamp_and_snap(f32::NAN), 0.0);
        assert_eq!(s.clamp_and_snap(f32::INFINITY), 0.0);
        assert_eq!(s.compute_nudge(f32::NAN), None);
        assert_eq!(s.compute_nudge(f32::INFINITY), None);

        let finite_range = SliderState::new().min(10.0).max(50.0).step(5.0);
        assert_eq!(finite_range.clamp_and_snap(f32::NAN), 10.0);
        assert_eq!(finite_range.clamp_and_snap(f32::INFINITY), 10.0);
        assert_eq!(finite_range.clamp_and_snap(f32::NEG_INFINITY), 10.0);
        assert_eq!(finite_range.compute_nudge(f32::NAN), None);

        let mut ch = SpringChannel::new(0.5);
        let (pos, moving) = ch.advance(
            f32::NAN,
            morph_open_spring(),
            1e-3,
            Instant::now(),
            false,
        );
        assert!(pos.is_finite());
        assert!(!moving);
    }

    #[test]
    fn cancel_drag_resets_dragging_and_motion_channels() {
        let mut s = SliderState::new().min(0.0).max(100.0).default_value(40.0);
        let now = Instant::now();
        s.dragging.set(true);
        {
            let mut m = s.motion.borrow_mut();
            m.morph.position = 0.85;
            m.morph.velocity = 4.2;
            m.morph.target = 1.0;
            m.bend_y.position = -14.0;
            m.bend_y.velocity = 18.0;
            m.bend_y.target = -14.0;
            m.target_bend_y = -14.0;
            m.grab_bend_offset = -6.5;
            m.grab_start_y = 120.0;
            m.grab_offset_x = 11.0;
            m.tilt.position = 0.12;
            m.tilt.velocity = -0.8;
            m.tilt.target = 0.14;
            m.target_tilt = 0.14;
            m.last_pointer_x = 88.0;
            m.last_bend_y = -14.0;
            m.bend_vel = 320.0;
            m.last_move_at = Some(now);
            m.morph.updated_at = now;
            m.bend_y.updated_at = now;
            m.tilt.updated_at = now;
        }

        s.reset_drag_state();

        assert!(!s.dragging.get());
        let m = s.motion.borrow();
        assert_eq!(m.morph.position, 0.0);
        assert_eq!(m.morph.velocity, 0.0);
        assert_eq!(m.morph.target, 0.0);
        assert_eq!(m.bend_y.position, 0.0);
        assert_eq!(m.bend_y.velocity, 0.0);
        assert_eq!(m.bend_y.target, 0.0);
        assert_eq!(m.tilt.position, 0.0);
        assert_eq!(m.tilt.velocity, 0.0);
        assert_eq!(m.tilt.target, 0.0);
        assert_eq!(m.target_bend_y, 0.0);
        assert_eq!(m.target_tilt, 0.0);
        assert_eq!(m.grab_bend_offset, 0.0);
        assert_eq!(m.grab_start_y, 0.0);
        assert_eq!(m.grab_offset_x, 0.0);
        assert_eq!(m.last_pointer_x, 0.0);
        assert_eq!(m.last_bend_y, 0.0);
        assert_eq!(m.bend_vel, 0.0);
        assert!(m.last_move_at.is_none());
    }

    #[test]
    fn reversed_min_max_keeps_ratio_and_nudge_consistent() {
        let mut s = SliderState::new()
            .min(100.0)
            .max(0.0)
            .step(10.0)
            .default_value(50.0);
        assert!((s.ratio() - 0.5).abs() < 1e-5);
        assert_eq!(s.clamp_and_snap(-20.0), 0.0);
        assert_eq!(s.clamp_and_snap(140.0), 100.0);

        let before_ratio = s.ratio();
        let up = s.compute_nudge(1.0).expect("positive nudge must move");
        s.value = up;
        assert!(
            s.ratio() > before_ratio,
            "nudge(+1) must increase visual ratio even when min > max"
        );

        let mid_ratio = s.ratio();
        let down = s.compute_nudge(-1.0).expect("negative nudge must move");
        s.value = down;
        assert!(
            s.ratio() < mid_ratio,
            "nudge(-1) must decrease visual ratio even when min > max"
        );
    }

    #[test]
    fn spring_channel_advance_steps_toward_new_target_immediately() {
        let start = Instant::now();
        let mut ch = SpringChannel {
            position: 0.0,
            velocity: 0.0,
            target: 0.0,
            updated_at: start,
        };
        let next_frame = start + std::time::Duration::from_millis(16);
        let (pos, moving) = ch.advance(1.0, morph_open_spring(), 1e-3, next_frame, false);
        assert!(moving);
        assert!(
            pos > 0.0,
            "spring must move toward passed target=1.0 on the very first step, got {pos}"
        );
        assert_eq!(ch.target, 1.0);
    }

    #[test]
    fn teardrop_ink_uses_dark_text_on_bright_sun_accent_and_white_on_orange() {
        let orange: Hsla = rgb(DEFAULT_ACCENT_HEX).into();
        let sun: Hsla = rgb(0xFACC15).into();
        let dark_ink: Hsla = rgb(0x1c1e24).into();

        assert_eq!(teardrop_ink_color(orange), white());
        assert_eq!(teardrop_ink_color(sun), dark_ink);
    }

    #[test]
    fn regrab_mid_pluck_handoff_preserves_live_bend_and_decays_over_18px() {
        let live_bend = -12.0_f32;
        let initial_target = 4.0_f32;
        let grab_start_y = 100.0_f32;
        let mut offset = live_bend - initial_target; // -16.0

        // At 0px travel: exact preservation of live_bend (zero teleport)
        let at_0 = blend_regrab_bend(initial_target, &mut offset, grab_start_y, 100.0);
        assert!((at_0 - live_bend).abs() < 1e-5);

        // At 9px vertical travel: half blended out
        let at_9 = blend_regrab_bend(initial_target, &mut offset, grab_start_y, 109.0);
        assert!((at_9 - (initial_target + (-16.0) * 0.5)).abs() < 1e-5);

        // At 18px vertical travel: fully blended to raw target and offset cleared
        let at_18 = blend_regrab_bend(6.5, &mut offset, grab_start_y, 118.0);
        assert!((at_18 - 6.5).abs() < 1e-5);
        assert_eq!(offset, 0.0);
    }

    #[test]
    fn thumb_edge_grab_preserves_value_and_reaches_full_track_extents() {
        let mut s = SliderState::new()
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .default_value(50.0);
        let bounds = Bounds {
            origin: point(px(10.0), px(0.0)),
            size: gpui::size(px(200.0), px(32.0)),
        };
        s.bounds.set(bounds);

        let pill_hw = SliderMetrics::STANDARD.pill_w * 0.5;
        let thumb_x0 = 10.0 + pill_hw;
        let thumb_x1 = 10.0 + 200.0 - pill_hw;
        let thumb_x = lerp_f32(thumb_x0, thumb_x1, 0.5);
        let track_cy = 12.5;
        let t0 = Instant::now();

        // 1. Grab near right edge of pill (+12px): value must NOT jump on press
        let changed = s.begin_drag_at(point(px(thumb_x + 12.0), px(track_cy)), false, t0);
        assert!(!changed, "pressing on thumb must not mutate value");
        assert_eq!(s.value(), 50.0);
        assert!((s.motion.borrow().grab_offset_x - 12.0).abs() < 1e-5);

        // Dragging to both outer track edges still cleanly reaches 0.0 and 1.0
        s.update_pointer_at(
            point(px(10.0), px(track_cy)),
            false,
            t0 + std::time::Duration::from_millis(16),
        );
        assert_eq!(s.ratio(), 0.0);
        assert_eq!(s.value(), 0.0);

        s.update_pointer_at(
            point(px(210.0), px(track_cy)),
            false,
            t0 + std::time::Duration::from_millis(32),
        );
        assert_eq!(s.ratio(), 1.0);
        assert_eq!(s.value(), 100.0);

        s.end_drag_at(false, t0 + std::time::Duration::from_millis(48));
        assert_eq!(s.motion.borrow().grab_offset_x, 0.0);

        // 2. Grab inside ±(pill_hw + 6) tolerance halo: offset clamps to ±pill_hw,
        // preserves value on press, and still reaches both 0.0 and 1.0 at track edges.
        for delta in [pill_hw + 4.0, -(pill_hw + 4.0)] {
            s.value = 50.0;
            let t = t0 + std::time::Duration::from_millis(80);
            let jumped = s.begin_drag_at(point(px(thumb_x + delta), px(track_cy)), false, t);
            assert!(!jumped, "halo thumb grab (delta={delta}) must not jump value");
            assert_eq!(s.value(), 50.0);
            let offset = s.motion.borrow().grab_offset_x;
            assert!(
                offset.abs() <= pill_hw + 1e-5,
                "grab_offset_x must stay clamped within ±pill_hw, got {offset}"
            );

            s.update_pointer_at(
                point(px(10.0), px(track_cy)),
                false,
                t + std::time::Duration::from_millis(16),
            );
            assert_eq!(s.ratio(), 0.0);

            s.update_pointer_at(
                point(px(210.0), px(track_cy)),
                false,
                t + std::time::Duration::from_millis(32),
            );
            assert_eq!(s.ratio(), 1.0);

            s.end_drag_at(false, t + std::time::Duration::from_millis(48));
        }

        // 3. Clicking empty track outside the thumb halo immediately jumps with zero offset
        s.value = 50.0;
        let t_jump = t0 + std::time::Duration::from_millis(200);
        let jumped = s.begin_drag_at(point(px(180.0), px(track_cy)), false, t_jump);
        assert!(jumped, "clicking empty track should jump immediately");
        assert_eq!(s.motion.borrow().grab_offset_x, 0.0);
        assert!(s.value() > 85.0);
    }

    #[test]
    fn inertial_tilt_sway_is_bounded_and_settles_to_zero() {
        let mut s = SliderState::new()
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .default_value(50.0);
        s.bounds.set(Bounds {
            origin: point(px(0.0), px(0.0)),
            size: gpui::size(px(300.0), px(32.0)),
        });

        let mut now = Instant::now();
        let step_dt = std::time::Duration::from_millis(8);
        s.begin_drag_at(point(px(150.0), px(12.5)), false, now);

        // Aggressive rightward scrub -> negative pendulum trail, target clamped to ±0.17 rad
        let mut max_abs_target = 0.0_f32;
        let mut min_tilt = 0.0_f32;
        for i in 1..=10 {
            now += step_dt;
            let x = 150.0 + (i as f32) * 80.0;
            s.update_pointer_at(point(px(x), px(12.5)), false, now);
            let mut m = s.motion.borrow_mut();
            let target = m.target_tilt;
            assert!(
                target.abs() <= 0.17 + 1e-6,
                "target_tilt exceeded ±0.17 rad: {target}"
            );
            max_abs_target = max_abs_target.max(target.abs());
            let (pos, _) = m.tilt.advance(target, tilt_sway_spring(), 1e-3, now, false);
            min_tilt = min_tilt.min(pos);
        }
        assert!(
            min_tilt < -0.04,
            "fast rightward drag should sway teardrop negative, got min_tilt={min_tilt}"
        );
        assert!(max_abs_target <= 0.17 + 1e-6);

        // Aggressive leftward reversal -> positive target clamped to ±0.17 rad
        for i in 1..=6 {
            now += step_dt;
            let x = 950.0 - (i as f32) * 120.0;
            s.update_pointer_at(point(px(x), px(12.5)), false, now);
            let mut m = s.motion.borrow_mut();
            let target = m.target_tilt;
            assert!(
                target.abs() <= 0.17 + 1e-6,
                "reversed target_tilt exceeded ±0.17 rad: {target}"
            );
            let _ = m.tilt.advance(target, tilt_sway_spring(), 1e-3, now, false);
        }

        // Release and verify tilt settles cleanly to exact 0.0 within 2s
        s.end_drag_at(false, now);
        assert_eq!(s.motion.borrow().target_tilt, 0.0);

        let mut settled = false;
        for _ in 1..=240 {
            now += step_dt;
            let mut m = s.motion.borrow_mut();
            let (pos, moving) = m.tilt.advance(0.0, tilt_sway_spring(), 1e-3, now, false);
            assert!(pos.is_finite());
            if !moving {
                assert_eq!(pos, 0.0);
                assert_eq!(m.tilt.velocity, 0.0);
                settled = true;
                break;
            }
        }
        assert!(settled, "tilt sway failed to settle cleanly to 0.0 within 2s");
    }

    #[test]
    fn release_velocity_handoff_carries_pluck_momentum_and_settles_within_two_seconds() {
        let bounds = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: gpui::size(px(200.0), px(32.0)),
        };
        let step_dt = std::time::Duration::from_millis(8);
        let t0 = Instant::now();

        // Slider A: bent downward, held still for >45ms before release (zero release velocity)
        let mut paused = SliderState::new()
            .min(0.0)
            .max(100.0)
            .default_value(50.0);
        paused.bounds.set(bounds);
        paused.begin_drag_at(point(px(100.0), px(12.5)), false, t0);
        paused.update_pointer_at(point(px(100.0), px(72.5)), false, t0 + step_dt);
        let t_pause_end = t0 + step_dt + std::time::Duration::from_millis(60);
        paused.end_drag_at(false, t_pause_end);
        assert_eq!(
            paused.motion.borrow().bend_y.velocity,
            0.0,
            "paused release >45ms must clear bend velocity to 0"
        );

        // Slider B: pulled deeply downward, paused briefly, then whipped back upward
        // through the exact same release bend height (strong negative release velocity)
        let mut flicked = SliderState::new()
            .min(0.0)
            .max(100.0)
            .default_value(50.0);
        flicked.bounds.set(bounds);
        flicked.begin_drag_at(point(px(100.0), px(12.5)), false, t0);
        flicked.update_pointer_at(point(px(100.0), px(220.0)), false, t0 + step_dt);
        let t_hold = t0 + step_dt + std::time::Duration::from_millis(140);
        flicked.update_pointer_at(point(px(100.0), px(220.0)), false, t_hold);
        let whip_dt = std::time::Duration::from_millis(6);
        flicked.update_pointer_at(point(px(100.0), px(130.0)), false, t_hold + whip_dt);
        flicked.update_pointer_at(point(px(100.0), px(72.5)), false, t_hold + whip_dt * 2);
        let t_flick_end = t_hold + whip_dt * 2 + std::time::Duration::from_millis(4);
        flicked.end_drag_at(false, t_flick_end);

        let paused_start_pos = paused.motion.borrow().bend_y.position;
        let flicked_start_pos = flicked.motion.borrow().bend_y.position;
        let flicked_start_vel = flicked.motion.borrow().bend_y.velocity;
        assert!(
            (paused_start_pos - flicked_start_pos).abs() < 1e-4,
            "both sliders should release from identical bend height: {paused_start_pos} vs {flicked_start_pos}"
        );
        assert!(
            flicked_start_vel < -250.0 && flicked_start_vel >= -850.0,
            "flicked release should seed strong clamped upward velocity, got {flicked_start_vel}"
        );

        // Advance both bowstring pluck springs at 120Hz for up to 2 seconds
        let mut min_paused = paused_start_pos;
        let mut min_flicked = flicked_start_pos;
        let mut paused_settled = false;
        let mut flicked_settled = false;
        let mut now_a = t_pause_end;
        let mut now_b = t_flick_end;

        for _ in 1..=240 {
            now_a += step_dt;
            now_b += step_dt;
            if !paused_settled {
                let mut ma = paused.motion.borrow_mut();
                let (pos, moving) =
                    ma.bend_y
                        .advance(0.0, bowstring_pluck_spring(), 0.04, now_a, false);
                min_paused = min_paused.min(pos);
                if !moving {
                    assert_eq!(pos, 0.0);
                    paused_settled = true;
                }
            }
            if !flicked_settled {
                let mut mb = flicked.motion.borrow_mut();
                let (pos, moving) =
                    mb.bend_y
                        .advance(0.0, bowstring_pluck_spring(), 0.04, now_b, false);
                min_flicked = min_flicked.min(pos);
                if !moving {
                    assert_eq!(pos, 0.0);
                    flicked_settled = true;
                }
            }
        }

        assert!(
            min_flicked < min_paused - 2.0,
            "seeded release velocity must amplify pluck overshoot: flicked={min_flicked}, paused={min_paused}"
        );
        assert!(paused_settled, "paused pluck spring must settle within 2s");
        assert!(flicked_settled, "flicked pluck spring must settle within 2s");
    }
}

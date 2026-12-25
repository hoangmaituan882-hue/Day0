use std::time::Instant;

use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, Edges, Hsla, InteractiveElement,
    IntoElement, MouseButton, PaintQuad, ParentElement, StatefulInteractiveElement, Styled,
    Window, canvas, div, prelude::FluentBuilder, px, rgb,
};

use crate::kit::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{
    AppLang, CalendarEvent, CardStyle, TodoItem, format_duration_short, format_minutes,
};
use day0_core::sync_diff::{
    ConflictResolutionChoice, EventConflictItem, EventConflictKind, GlobalResolutionOverride,
    SafeChangeAction, SafeChangeItem, SyncSide, TodoConflictItem, TodoConflictKind,
};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::backup_sync::{PendingServerConflict, list_local_backup_snapshots};
use crate::ui::glass::{glass_capsule_shadows, glass_panel_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_REEL, smoothstep};
use crate::ui::settings_window::SettingsTab;

pub(crate) const CONFLICT_AMBER: u32 = 0xE89B2D;
pub(crate) const CONFLICT_AMBER_TEXT_LIGHT: u32 = 0xB4690E;
pub(crate) const CONFLICT_SHEET_SPRING: crate::kit::Spring = SPRING_REEL;

#[inline]
pub(crate) fn conflict_amber_text(dark: bool) -> Hsla {
    if dark {
        rgb(CONFLICT_AMBER).into()
    } else {
        rgb(CONFLICT_AMBER_TEXT_LIGHT).into()
    }
}

const SHEET_W: f32 = 610.0;

fn dashed_border_overlay(color: Hsla, radius: f32, width: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui::Pixels>, _, window, _| {
            window.paint_quad(PaintQuad {
                bounds,
                corner_radii: Corners::all(px(radius)),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(width)),
                border_color: color,
                border_style: BorderStyle::Dashed,
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn remote_device_display<'a>(conflict: &'a PendingServerConflict, txt: UiText) -> &'a str {
    let raw = conflict.diff.remote_device.trim();
    if raw.is_empty() {
        let env_dev = conflict.envelope.device_name.trim();
        if env_dev.is_empty() {
            txt.conflict_remote_fallback
        } else {
            env_dev
        }
    } else {
        raw
    }
}

fn format_event_time_range(ev: &CalendarEvent, txt: UiText) -> String {
    if ev.all_day {
        txt.all_day.to_string()
    } else {
        format!("{}–{}", format_minutes(ev.start_min), format_minutes(ev.end_min))
    }
}

fn format_event_date_span(lang: AppLang, ev: &CalendarEvent) -> String {
    let start = UiText::conflict_date_short(lang, ev.start_date);
    if ev.end_date > ev.start_date {
        let end = UiText::conflict_date_short(lang, ev.end_date);
        format!("{start}–{end}")
    } else {
        start
    }
}

fn has_field(fields: &[String], name: &str) -> bool {
    fields.iter().any(|f| f == name)
}

impl Day0App {
    #[inline]
    pub(crate) fn is_conflict_sheet_open(&self) -> bool {
        self.backup_runtime
            .pending_conflict
            .as_ref()
            .is_some_and(|c| c.sheet_open)
    }

    pub(crate) fn open_conflict_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_pending_conflict_diff();
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.sheet_open = true;
            conflict.overflow_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn open_conflict_sheet_from_pill(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_window(window, cx);
        self.prefs_tab = SettingsTab::Data;
        self.prefs_tab_at = Some(Instant::now());
        let bdir = self.active_backups_dir();
        self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
        self.refresh_pending_conflict_diff();
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.sheet_open = true;
            conflict.overflow_open = false;
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn close_conflict_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            if conflict.sheet_open || conflict.overflow_open {
                conflict.sheet_open = false;
                conflict.overflow_open = false;
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
        }
    }

    pub(crate) fn dismiss_conflict_banner(&mut self, cx: &mut Context<Self>) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            if !conflict.banner_dismissed {
                conflict.banner_dismissed = true;
                cx.notify();
            }
        }
    }

    pub(crate) fn set_conflict_choice(
        &mut self,
        conflict_id: String,
        choice: ConflictResolutionChoice,
        cx: &mut Context<Self>,
    ) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.overflow_open = false;
            conflict.choices.insert(conflict_id, choice);
            cx.notify();
        }
    }

    pub(crate) fn toggle_conflict_safe_change(
        &mut self,
        change_id: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.overflow_open = false;
            if !conflict.excluded_safe_ids.remove(&change_id) {
                conflict.excluded_safe_ids.insert(change_id);
            }
            cx.notify();
        }
    }

    pub(crate) fn toggle_conflict_safe_expanded(&mut self, cx: &mut Context<Self>) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.overflow_open = false;
            conflict.safe_expanded = !conflict.safe_expanded;
            cx.notify();
        }
    }

    pub(crate) fn toggle_conflict_overflow(&mut self, cx: &mut Context<Self>) {
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            conflict.overflow_open = !conflict.overflow_open;
            cx.notify();
        }
    }

    /// 主窗口顶中柔和浮层胶囊（非阻断，仅胶囊本身响应点击；点击“查看”跳转设置数据页并打开视觉冲突解决页）。
    pub(crate) fn render_conflict_floating_pill(
        &self,
        vis_t: f32,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let conflict = self.backup_runtime.pending_conflict.as_ref()?;
        let active = !conflict.banner_dismissed && !conflict.sheet_open;
        let reduce = cx.reduce_motion();
        let t = if reduce {
            if active { 1.0 } else { 0.0 }
        } else {
            vis_t.clamp(0.0, 1.0)
        };
        if t <= 0.02 {
            return None;
        }

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let amber: Hsla = rgb(CONFLICT_AMBER).into();
        let amber_text = conflict_amber_text(dark);
        let accent = pal.today_badge_bg;
        let conflicts_count = conflict.diff.summary.conflicts_count;
        let slide_y = if reduce { 0.0 } else { (1.0 - t) * 8.0 };

        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(86.0 - slide_y))
                .flex()
                .justify_center()
                .opacity(smoothstep(0.0, 0.85, t))
                .child(
                    h_flex()
                        .id("conflict-floating-pill")
                        .occlude()
                        .items_center()
                        .gap_2()
                        .h(px(34.0))
                        .pl_3()
                        .pr_1p5()
                        .rounded(px(999.0))
                        .bg(if is_glass {
                            g.popover_bg
                        } else {
                            pal.bg_elevated
                        })
                        .border_1()
                        .border_color(if is_glass {
                            g.border
                        } else if dark {
                            gpui::white().alpha(0.11)
                        } else {
                            pal.border
                        })
                        .when(is_glass, |el| el.shadow(glass_capsule_shadows(&g)))
                        .when(!is_glass, |el| el.shadow_md())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded(px(999.0))
                                .flex_shrink_0()
                                .bg(amber),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(pal.text_primary)
                                .child(txt.conflict_title),
                        )
                        .when(conflicts_count > 0, |el| {
                            el.child(
                                div()
                                    .h(px(18.0))
                                    .min_w(px(18.0))
                                    .px_1p5()
                                    .rounded(px(999.0))
                                    .bg(amber.alpha(if dark { 0.22 } else { 0.14 }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.5))
                                    .font_semibold()
                                    .text_color(amber_text)
                                    .child(format!("{conflicts_count}")),
                            )
                        })
                        .child(
                            div()
                                .id("conflict-pill-review")
                                .h(px(22.0))
                                .px_2p5()
                                .rounded(px(999.0))
                                .bg(accent)
                                .hover(|s| s.opacity(0.9))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_size(px(11.0))
                                .font_semibold()
                                .text_color(gpui::white())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_conflict_sheet_from_pill(window, cx);
                                }))
                                .child(txt.conflict_review),
                        )
                        .child(
                            div()
                                .id("conflict-pill-dismiss")
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(999.0))
                                .hover(|s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dismiss_conflict_banner(cx);
                                }))
                                .child(
                                    Icon::new(IconName::X)
                                        .size(px(11.0))
                                        .text_color(pal.text_muted),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// 视觉并排同步冲突解决弹窗（macOS 原生克制工艺，真实 Day0 日程卡片 + 迷你时间轴槽位 + 按项勾选）。
    pub(crate) fn render_conflict_sheet(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let conflict = self.backup_runtime.pending_conflict.as_ref()?;
        let is_open = conflict.sheet_open;
        let reduce = cx.reduce_motion();
        let ot = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        if !is_open && ot <= 0.03 {
            return None;
        }

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let amber: Hsla = rgb(CONFLICT_AMBER).into();
        let amber_text = conflict_amber_text(dark);
        let emerald: Hsla = if dark {
            rgb(0x34D399).into()
        } else {
            rgb(0x16A34A).into()
        };
        let accent = pal.today_badge_bg;
        let busy = self.backup_runtime.busy;

        let vp = window.viewport_size();
        let win_w = f32::from(vp.width).max(520.0);
        let win_h = f32::from(vp.height).max(420.0);
        let shell_w = SHEET_W.min((win_w - 32.0).max(460.0));
        let max_shell_h = (win_h - 64.0).clamp(360.0, 680.0);
        let slide_y = if reduce { 0.0 } else { (1.0 - ot) * 12.0 };
        let opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.85, ot)
        };

        let surface_bg: Hsla = if is_glass {
            g.popover_bg
        } else if dark {
            rgb(0x18191d).into()
        } else {
            gpui::white().into()
        };
        let header_bg: Hsla = if is_glass {
            g.chrome_bg
        } else if dark {
            rgb(0x202126).into()
        } else {
            rgb(0xfafafa).into()
        };
        let group_bg: Hsla = if dark {
            gpui::white().alpha(0.035)
        } else {
            rgb(0xf8f9fb).into()
        };
        let pill_bg: Hsla = if is_glass {
            g.pill_track
        } else if dark {
            gpui::white().alpha(0.075)
        } else {
            pal.bg_pill
        };
        let border_col: Hsla = if is_glass {
            g.border
        } else if dark {
            gpui::white().alpha(0.11)
        } else {
            gpui::black().alpha(0.10)
        };

        let remote_dev = remote_device_display(conflict, txt).to_string();
        let conflicts_count = conflict.diff.summary.conflicts_count;
        let has_item_conflicts =
            !conflict.diff.event_conflicts.is_empty() || !conflict.diff.todo_conflicts.is_empty();
        let is_rollback_only = conflict.diff.remote_rolled_back && !has_item_conflicts;
        let added_total =
            conflict.diff.summary.local_added + conflict.diff.summary.remote_added;
        let overflow_open = conflict.overflow_open;
        let safe_expanded = conflict.safe_expanded;

        let event_cards: Vec<AnyElement> = conflict
            .diff
            .event_conflicts
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let choice = conflict
                    .choices
                    .get(&item.conflict_id)
                    .copied()
                    .unwrap_or(item.default_choice);
                self.render_event_conflict_card(
                    idx,
                    item,
                    choice,
                    &remote_dev,
                    group_bg,
                    pill_bg,
                    amber,
                    accent,
                    txt,
                    pal,
                    cx,
                )
            })
            .collect();

        let todo_cards: Vec<AnyElement> = conflict
            .diff
            .todo_conflicts
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let choice = conflict
                    .choices
                    .get(&item.conflict_id)
                    .copied()
                    .unwrap_or(item.default_choice);
                self.render_todo_conflict_card(
                    idx,
                    item,
                    choice,
                    &remote_dev,
                    group_bg,
                    pill_bg,
                    accent,
                    txt,
                    pal,
                    cx,
                )
            })
            .collect();

        let safe_rows: Vec<AnyElement> = if safe_expanded {
            conflict
                .diff
                .safe_changes
                .iter()
                .enumerate()
                .map(|(idx, sc)| {
                    let included = !conflict.excluded_safe_ids.contains(&sc.change_id);
                    self.render_safe_change_row(
                        idx,
                        sc,
                        included,
                        !is_rollback_only,
                        &remote_dev,
                        emerald,
                        accent,
                        txt,
                        pal,
                        cx,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let safe_count = conflict.diff.safe_changes.len();

        Some(
            div()
                .id("conflict-sheet-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::black().alpha(if dark { 0.40 * ot } else { 0.22 * ot }))
                .flex()
                .items_center()
                .justify_center()
                .when(is_open, |el| {
                    el.occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_conflict_sheet(window, cx);
                        }),
                    )
                })
                .child(
                    v_flex()
                        .id("conflict-sheet-shell")
                        .relative()
                        .top(px(slide_y))
                        .w(px(shell_w))
                        .max_h(px(max_shell_h))
                        .rounded(px(16.0))
                        .bg(surface_bg)
                        .border_1()
                        .border_color(border_col)
                        .when(is_glass, |el| el.shadow(glass_panel_shadows(&g)))
                        .when(!is_glass, |el| el.shadow_xl())
                        .overflow_hidden()
                        .opacity(opacity)
                        .when(is_open, |el| {
                            el.occlude().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(c) =
                                        this.backup_runtime.pending_conflict.as_mut()
                                    {
                                        if c.overflow_open {
                                            c.overflow_open = false;
                                            cx.notify();
                                        }
                                    }
                                }),
                            )
                        })
                        // ─── 1. Header ───
                        .child(
                            h_flex()
                                .w_full()
                                .flex_shrink_0()
                                .px_5()
                                .py_3p5()
                                .bg(header_bg)
                                .border_b_1()
                                .border_color(if is_glass { g.divider } else { pal.grid_line })
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .w(px(7.5))
                                                .h(px(7.5))
                                                .rounded(px(999.0))
                                                .flex_shrink_0()
                                                .bg(amber),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(15.0))
                                                .font_semibold()
                                                .text_color(pal.text_primary)
                                                .child(txt.conflict_title),
                                        )
                                        .when(conflicts_count > 0, |el| {
                                            el.child(
                                                div()
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded(px(999.0))
                                                    .bg(amber.alpha(if dark {
                                                        0.20
                                                    } else {
                                                        0.13
                                                    }))
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(amber_text)
                                                    .child(UiText::conflict_count_badge(
                                                        lang,
                                                        conflicts_count,
                                                    )),
                                            )
                                        })
                                        .when(
                                            conflicts_count == 0
                                                && conflict.diff.remote_rolled_back,
                                            |el| {
                                                el.child(
                                                    div()
                                                        .px_2()
                                                        .py(px(2.0))
                                                        .rounded(px(999.0))
                                                        .bg(amber.alpha(if dark {
                                                            0.20
                                                        } else {
                                                            0.13
                                                        }))
                                                        .text_size(px(11.0))
                                                        .font_medium()
                                                        .text_color(amber_text)
                                                        .child(txt.conflict_badge_rollback),
                                                )
                                            },
                                        )
                                        .when(added_total > 0, |el| {
                                            el.child(
                                                div()
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded(px(999.0))
                                                    .bg(emerald.alpha(if dark {
                                                        0.18
                                                    } else {
                                                        0.12
                                                    }))
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(emerald)
                                                    .child(UiText::conflict_added_badge(
                                                        lang,
                                                        added_total,
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .h(px(24.0))
                                                .px_2p5()
                                                .gap_1p5()
                                                .rounded(px(999.0))
                                                .bg(pill_bg)
                                                .items_center()
                                                .text_size(px(11.0))
                                                .child(
                                                    div()
                                                        .font_medium()
                                                        .text_color(pal.text_primary)
                                                        .child(txt.conflict_local),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(pal.text_muted)
                                                        .child("vs"),
                                                )
                                                .child(
                                                    div()
                                                        .max_w(px(120.0))
                                                        .truncate()
                                                        .font_medium()
                                                        .text_color(pal.text_primary)
                                                        .child(remote_dev.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("conflict-sheet-close")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded(px(999.0))
                                                .bg(pill_bg)
                                                .hover(|s| s.bg(pal.bg_hover))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_conflict_sheet(window, cx);
                                                }))
                                                .child(
                                                    Icon::new(IconName::X)
                                                        .size(px(12.5))
                                                        .text_color(pal.text_secondary),
                                                ),
                                        ),
                                ),
                        )
                        // ─── 2. Column Sub-Header ───
                        .when(has_item_conflicts, |shell| {
                            shell.child(
                                h_flex()
                                    .w_full()
                                    .flex_shrink_0()
                                    .px_5()
                                    .py_1p5()
                                    .border_b_1()
                                    .border_color(pal.grid_line)
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .pl_3()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(pal.text_muted)
                                            .child(txt.conflict_local),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .pl_1()
                                            .truncate()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(pal.text_muted)
                                            .child(remote_dev.clone()),
                                    ),
                            )
                        })
                        // ─── 3. Scrollable Body ───
                        .child(
                            div()
                                .id("conflict-sheet-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .px_5()
                                .py_4()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .gap_3()
                                        // 3a. Rollback Decision Card (rollback-only with 0 item conflicts)
                                        .when(is_rollback_only, |col| {
                                            col.child(
                                                v_flex()
                                                    .w_full()
                                                    .gap_3()
                                                    .p_3p5()
                                                    .rounded(px(12.0))
                                                    .bg(amber.alpha(if dark {
                                                        0.14
                                                    } else {
                                                        0.08
                                                    }))
                                                    .border_1()
                                                    .border_color(amber.alpha(if dark {
                                                        0.32
                                                    } else {
                                                        0.26
                                                    }))
                                                    .child(
                                                        h_flex()
                                                            .w_full()
                                                            .gap_2()
                                                            .items_center()
                                                            .child(
                                                                div()
                                                                    .w(px(6.5))
                                                                    .h(px(6.5))
                                                                    .rounded(px(999.0))
                                                                    .flex_shrink_0()
                                                                    .bg(amber),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(pal.text_primary)
                                                                    .child(
                                                                        txt.conflict_rollback_notice,
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .w_full()
                                                            .gap_2()
                                                            .child(
                                                                h_flex()
                                                                    .id("conflict-rollback-keep-local")
                                                                    .flex_1()
                                                                    .h(px(34.0))
                                                                    .px_3()
                                                                    .rounded(px(9.0))
                                                                    .bg(accent)
                                                                    .when(!busy, |el| {
                                                                        el.hover(|s| s.opacity(0.9))
                                                                            .cursor_pointer()
                                                                    })
                                                                    .when(busy, |el| {
                                                                        el.opacity(0.65)
                                                                    })
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(gpui::white())
                                                                    .on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            if !busy {
                                                                                this.apply_conflict_resolution(
                                                                                    Some(
                                                                                        GlobalResolutionOverride::UseAllLocal,
                                                                                    ),
                                                                                    window,
                                                                                    cx,
                                                                                );
                                                                            }
                                                                        },
                                                                    ))
                                                                    .child(
                                                                        txt.conflict_use_all_local,
                                                                    ),
                                                            )
                                                            .child(
                                                                h_flex()
                                                                    .id("conflict-rollback-use-remote")
                                                                    .flex_1()
                                                                    .h(px(34.0))
                                                                    .px_3()
                                                                    .rounded(px(9.0))
                                                                    .bg(pal.now_red.alpha(if dark {
                                                                        0.16
                                                                    } else {
                                                                        0.10
                                                                    }))
                                                                    .border_1()
                                                                    .border_color(pal.now_red.alpha(
                                                                        if dark {
                                                                            0.34
                                                                        } else {
                                                                            0.24
                                                                        },
                                                                    ))
                                                                    .when(!busy, |el| {
                                                                        el.hover(move |s| {
                                                                            s.bg(pal.now_red.alpha(
                                                                                if dark {
                                                                                    0.24
                                                                                } else {
                                                                                    0.16
                                                                                },
                                                                            ))
                                                                        })
                                                                        .cursor_pointer()
                                                                    })
                                                                    .when(busy, |el| {
                                                                        el.opacity(0.65)
                                                                    })
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(pal.now_red)
                                                                    .on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            if !busy {
                                                                                this.apply_conflict_resolution(
                                                                                    Some(
                                                                                        GlobalResolutionOverride::UseAllRemote,
                                                                                    ),
                                                                                    window,
                                                                                    cx,
                                                                                );
                                                                            }
                                                                        },
                                                                    ))
                                                                    .child(
                                                                        txt.conflict_use_all_remote,
                                                                    ),
                                                            ),
                                                    ),
                                            )
                                        })
                                        // 3a'. Remote Rollback Notice (when paired with item conflicts)
                                        .when(
                                            conflict.diff.remote_rolled_back && has_item_conflicts,
                                            |col| {
                                                col.child(
                                                    h_flex()
                                                        .w_full()
                                                        .px_3()
                                                        .py_2()
                                                        .gap_2()
                                                        .rounded(px(10.0))
                                                        .bg(amber.alpha(if dark {
                                                            0.16
                                                        } else {
                                                            0.10
                                                        }))
                                                        .border_1()
                                                        .border_color(amber.alpha(0.30))
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .w(px(6.5))
                                                                .h(px(6.5))
                                                                .rounded(px(999.0))
                                                                .flex_shrink_0()
                                                                .bg(amber),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(pal.text_primary)
                                                                .child(
                                                                    txt.conflict_rollback_notice,
                                                                ),
                                                        ),
                                                )
                                            },
                                        )
                                        // 3b. Event Conflict Cards
                                        .children(event_cards)
                                        // 3c. Todo Conflict Cards
                                        .children(todo_cards)
                                        // 3d. Safe Additions & Changes Accordion
                                        .when(safe_count > 0, |col| {
                                            col.child(
                                                v_flex()
                                                    .w_full()
                                                    .rounded(px(11.0))
                                                    .bg(group_bg)
                                                    .border_1()
                                                    .border_color(pal.grid_line)
                                                    .px_3()
                                                    .py_2()
                                                    .child(
                                                        h_flex()
                                                            .id("conflict-safe-toggle")
                                                            .w_full()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .font_medium()
                                                            .text_color(pal.text_secondary)
                                                            .hover(|s| {
                                                                s.text_color(pal.text_primary)
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.toggle_conflict_safe_expanded(cx);
                                                                },
                                                            ))
                                                            .child(
                                                                Icon::new(if safe_expanded {
                                                                    IconName::ChevronDown
                                                                } else {
                                                                    IconName::ChevronRight
                                                                })
                                                                .size(px(12.0))
                                                                .text_color(pal.text_muted),
                                                            )
                                                            .child(
                                                                UiText::conflict_other_changes_label(
                                                                    lang,
                                                                    safe_count,
                                                                ),
                                                            ),
                                                    )
                                                    .when(safe_expanded, |box_el| {
                                                        box_el.child(
                                                            v_flex()
                                                                .w_full()
                                                                .mt_2()
                                                                .pt_1p5()
                                                                .border_t_1()
                                                                .border_color(pal.grid_line)
                                                                .gap_1()
                                                                .children(safe_rows),
                                                        )
                                                    }),
                                            )
                                        }),
                                ),
                        )
                        // ─── 4. Sticky Bottom Action Bar ───
                        .child(
                            h_flex()
                                .w_full()
                                .flex_shrink_0()
                                .px_5()
                                .py_3()
                                .bg(header_bg)
                                .border_t_1()
                                .border_color(if is_glass { g.divider } else { pal.grid_line })
                                .items_center()
                                .when(!is_rollback_only, |bar| bar.justify_between())
                                .when(is_rollback_only, |bar| bar.justify_end())
                                .when(!is_rollback_only, |bar| {
                                    bar.child(
                                        div()
                                            .id("conflict-overflow-btn")
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(8.0))
                                            .bg(if overflow_open {
                                                pal.bg_hover
                                            } else {
                                                pill_bg
                                            })
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(pal.text_secondary)
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_conflict_overflow(cx);
                                            }))
                                            .child(
                                                h_flex().items_center().gap(px(2.5)).children(
                                                    (0..3).map(|_| {
                                                        div()
                                                            .w(px(3.0))
                                                            .h(px(3.0))
                                                            .rounded(px(999.0))
                                                            .bg(pal.text_secondary)
                                                    }),
                                                ),
                                            ),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("conflict-cancel-btn")
                                                .h(px(30.0))
                                                .px_3p5()
                                                .rounded(px(8.0))
                                                .bg(pill_bg)
                                                .hover(|s| s.bg(pal.bg_hover))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_primary)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_conflict_sheet(window, cx);
                                                }))
                                                .child(txt.sync_cancel),
                                        )
                                        .when(!is_rollback_only, |row| {
                                            row.child(
                                                h_flex()
                                                    .id("conflict-apply-btn")
                                                    .h(px(30.0))
                                                    .px_4()
                                                    .rounded(px(8.0))
                                                    .bg(accent)
                                                    .when(!busy, |el| {
                                                        el.hover(|s| s.opacity(0.9))
                                                            .cursor_pointer()
                                                    })
                                                    .when(busy, |el| el.opacity(0.65))
                                                    .items_center()
                                                    .gap_1p5()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(gpui::white())
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            if !busy {
                                                                this.apply_conflict_resolution(
                                                                    None, window, cx,
                                                                );
                                                            }
                                                        },
                                                    ))
                                                    .when(busy, |el| {
                                                        el.child(
                                                            Icon::new(IconName::RotateCcw)
                                                                .size(px(12.0))
                                                                .text_color(gpui::white()),
                                                        )
                                                    })
                                                    .child(if busy {
                                                        txt.sync_syncing
                                                    } else {
                                                        txt.conflict_apply_sync
                                                    }),
                                            )
                                        }),
                                ),
                        )
                        // ─── Overflow Popover (Global Overrides) ───
                        .when(overflow_open && !is_rollback_only, |shell| {
                            shell.child(
                                v_flex()
                                    .id("conflict-overflow-popover")
                                    .absolute()
                                    .bottom(px(50.0))
                                    .left(px(20.0))
                                    .w(px(168.0))
                                    .p_1()
                                    .gap_0p5()
                                    .rounded(px(10.0))
                                    .bg(if is_glass {
                                        g.popover_bg
                                    } else {
                                        pal.bg_elevated
                                    })
                                    .border_1()
                                    .border_color(border_col)
                                    .shadow_lg()
                                    .occlude()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        div()
                                            .id("conflict-override-remote")
                                            .w_full()
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(7.0))
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .when(!busy, |el| el.cursor_pointer())
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if !busy {
                                                    this.apply_conflict_resolution(
                                                        Some(
                                                            GlobalResolutionOverride::UseAllRemote,
                                                        ),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(txt.conflict_use_all_remote),
                                    )
                                    .child(
                                        div()
                                            .id("conflict-override-local")
                                            .w_full()
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(7.0))
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .when(!busy, |el| el.cursor_pointer())
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if !busy {
                                                    this.apply_conflict_resolution(
                                                        Some(
                                                            GlobalResolutionOverride::UseAllLocal,
                                                        ),
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(txt.conflict_use_all_local),
                                    ),
                            )
                        })
                        .when(is_glass, |el| {
                            el.child(render_glass_top_rim(12.0, g.rim_light))
                        }),
                )
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_event_conflict_card(
        &self,
        idx: usize,
        item: &EventConflictItem,
        choice: ConflictResolutionChoice,
        remote_dev: &str,
        group_bg: Hsla,
        pill_bg: Hsla,
        amber: Hsla,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let sample_ev = item.local.as_ref().or(item.remote.as_ref());
        let date_label = sample_ev
            .map(|e| format_event_date_span(lang, e))
            .unwrap_or_default();
        let time_label = sample_ev
            .map(|e| format_event_time_range(e, txt))
            .unwrap_or_default();

        let (badge_text, badge_fg, badge_bg) = match item.kind {
            EventConflictKind::ExactTimeCollision => (
                txt.conflict_badge_time,
                conflict_amber_text(dark),
                amber.alpha(if dark { 0.20 } else { 0.14 }),
            ),
            EventConflictKind::DuplicateEvent => (
                txt.conflict_badge_dup,
                pal.accent,
                pal.accent.alpha(if dark { 0.20 } else { 0.12 }),
            ),
            EventConflictKind::BothModified => (
                txt.conflict_badge_both_mod,
                pal.accent,
                pal.accent.alpha(if dark { 0.20 } else { 0.12 }),
            ),
            EventConflictKind::EditDelete => (
                txt.conflict_badge_deleted,
                pal.now_red,
                pal.now_red.alpha(if dark { 0.20 } else { 0.12 }),
            ),
        };

        let show_keep_both = matches!(
            item.kind,
            EventConflictKind::ExactTimeCollision | EventConflictKind::BothModified
        );
        let is_keep_both = choice == ConflictResolutionChoice::KeepBoth;
        let cid_both = item.conflict_id.clone();

        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_primary)
                            .child(date_label),
                    )
                    .when(
                        !matches!(item.kind, EventConflictKind::BothModified)
                            && !time_label.is_empty(),
                        |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .font_medium()
                                    .text_color(pal.text_secondary)
                                    .child(time_label.clone()),
                            )
                        },
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(badge_bg)
                            .text_size(px(10.5))
                            .font_medium()
                            .text_color(badge_fg)
                            .child(badge_text),
                    )
                    .when(show_keep_both, |el| {
                        el.child(
                            h_flex()
                                .id(("conflict-ev-both", idx))
                                .h(px(20.0))
                                .px_2()
                                .gap_1()
                                .rounded(px(999.0))
                                .bg(if is_keep_both { accent } else { pill_bg })
                                .hover(|s| {
                                    if is_keep_both {
                                        s.opacity(0.92)
                                    } else {
                                        s.bg(pal.bg_hover)
                                    }
                                })
                                .cursor_pointer()
                                .items_center()
                                .text_size(px(10.5))
                                .font_medium()
                                .text_color(if is_keep_both {
                                    gpui::white().into()
                                } else {
                                    pal.text_secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_conflict_choice(
                                        cid_both.clone(),
                                        ConflictResolutionChoice::KeepBoth,
                                        cx,
                                    );
                                }))
                                .when(is_keep_both, |p| {
                                    p.child(
                                        Icon::new(IconName::Check)
                                            .size(px(10.0))
                                            .text_color(gpui::white()),
                                    )
                                })
                                .child(txt.conflict_keep_both),
                        )
                    }),
            );

        let body: AnyElement = match item.kind {
            EventConflictKind::ExactTimeCollision | EventConflictKind::DuplicateEvent => {
                let local_selected = matches!(
                    choice,
                    ConflictResolutionChoice::KeepLocal | ConflictResolutionChoice::KeepBoth
                );
                let remote_selected = matches!(
                    choice,
                    ConflictResolutionChoice::KeepRemote | ConflictResolutionChoice::KeepBoth
                );
                let is_all_day = sample_ev.is_some_and(|e| e.all_day);
                let start_axis = sample_ev
                    .map(|e| format_minutes(e.start_min))
                    .unwrap_or_default();
                let end_axis = sample_ev
                    .map(|e| format_minutes(e.end_min))
                    .unwrap_or_default();
                let cid_l = item.conflict_id.clone();
                let cid_r = item.conflict_id.clone();

                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_2()
                    // Left 44px mini calendar time-axis gutter
                    .child(
                        v_flex()
                            .w(px(44.0))
                            .flex_shrink_0()
                            .pr_1()
                            .justify_between()
                            .items_end()
                            .text_size(px(10.0))
                            .text_color(pal.text_muted)
                            .when(is_all_day, |g| {
                                g.justify_center().child(txt.all_day)
                            })
                            .when(!is_all_day, |g| {
                                g.child(start_axis).child(end_axis)
                            }),
                    )
                    // Mini time slot with hairlines + 2 authentic Day0 colored event cards side-by-side
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .py_1p5()
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(1.0))
                                    .bg(pal.grid_line),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(1.0))
                                    .bg(pal.grid_line),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_stretch()
                                    .gap_2()
                                    .child(match &item.local {
                                        Some(ev) => self.render_day0_event_tile(
                                            ("conflict-ev-l", idx),
                                            ev,
                                            local_selected,
                                            &[],
                                            false,
                                            accent,
                                            txt,
                                            pal,
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_conflict_choice(
                                                    cid_l.clone(),
                                                    ConflictResolutionChoice::KeepLocal,
                                                    cx,
                                                );
                                            }),
                                        ),
                                        None => div().flex_1().into_any_element(),
                                    })
                                    .child(match &item.remote {
                                        Some(ev) => self.render_day0_event_tile(
                                            ("conflict-ev-r", idx),
                                            ev,
                                            remote_selected,
                                            &[],
                                            false,
                                            accent,
                                            txt,
                                            pal,
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_conflict_choice(
                                                    cid_r.clone(),
                                                    ConflictResolutionChoice::KeepRemote,
                                                    cx,
                                                );
                                            }),
                                        ),
                                        None => div().flex_1().into_any_element(),
                                    }),
                            ),
                    )
                    .into_any_element()
            }
            EventConflictKind::BothModified => {
                let local_selected = matches!(
                    choice,
                    ConflictResolutionChoice::KeepLocal | ConflictResolutionChoice::KeepBoth
                );
                let remote_selected = matches!(
                    choice,
                    ConflictResolutionChoice::KeepRemote | ConflictResolutionChoice::KeepBoth
                );
                let cid_l = item.conflict_id.clone();
                let cid_r = item.conflict_id.clone();

                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_2()
                    .child(match &item.local {
                        Some(ev) => self.render_day0_event_tile(
                            ("conflict-ev-l", idx),
                            ev,
                            local_selected,
                            &item.changed_fields,
                            true,
                            accent,
                            txt,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_l.clone(),
                                    ConflictResolutionChoice::KeepLocal,
                                    cx,
                                );
                            }),
                        ),
                        None => div().flex_1().into_any_element(),
                    })
                    .child(match &item.remote {
                        Some(ev) => self.render_day0_event_tile(
                            ("conflict-ev-r", idx),
                            ev,
                            remote_selected,
                            &item.changed_fields,
                            true,
                            accent,
                            txt,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_r.clone(),
                                    ConflictResolutionChoice::KeepRemote,
                                    cx,
                                );
                            }),
                        ),
                        None => div().flex_1().into_any_element(),
                    })
                    .into_any_element()
            }
            EventConflictKind::EditDelete => {
                let cid_l = item.conflict_id.clone();
                let cid_r = item.conflict_id.clone();
                let local_tile = match &item.local {
                    Some(ev) => {
                        let sel = choice == ConflictResolutionChoice::KeepLocal;
                        self.render_day0_event_tile(
                            ("conflict-ev-l", idx),
                            ev,
                            sel,
                            &[],
                            false,
                            accent,
                            txt,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_l.clone(),
                                    ConflictResolutionChoice::KeepLocal,
                                    cx,
                                );
                            }),
                        )
                    }
                    None => {
                        let sel = choice == ConflictResolutionChoice::Delete;
                        self.render_deleted_ghost_tile(
                            ("conflict-ev-l", idx),
                            UiText::conflict_deleted_on(lang, txt.conflict_local),
                            sel,
                            accent,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_l.clone(),
                                    ConflictResolutionChoice::Delete,
                                    cx,
                                );
                            }),
                        )
                    }
                };
                let remote_tile = match &item.remote {
                    Some(ev) => {
                        let sel = choice == ConflictResolutionChoice::KeepRemote;
                        self.render_day0_event_tile(
                            ("conflict-ev-r", idx),
                            ev,
                            sel,
                            &[],
                            false,
                            accent,
                            txt,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_r.clone(),
                                    ConflictResolutionChoice::KeepRemote,
                                    cx,
                                );
                            }),
                        )
                    }
                    None => {
                        let sel = choice == ConflictResolutionChoice::Delete;
                        self.render_deleted_ghost_tile(
                            ("conflict-ev-r", idx),
                            UiText::conflict_deleted_on(lang, remote_dev),
                            sel,
                            accent,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                this.set_conflict_choice(
                                    cid_r.clone(),
                                    ConflictResolutionChoice::Delete,
                                    cx,
                                );
                            }),
                        )
                    }
                };

                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_2()
                    .child(local_tile)
                    .child(remote_tile)
                    .into_any_element()
            }
        };

        v_flex()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(px(12.0))
            .bg(group_bg)
            .border_1()
            .border_color(pal.grid_line)
            .child(header)
            .child(body)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_day0_event_tile(
        &self,
        id: (&'static str, usize),
        ev: &CalendarEvent,
        selected: bool,
        changed_fields: &[String],
        show_field_details: bool,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let eff_style = match self.prefs.card_style {
            CardStyle::Mixed => {
                if ev.solid_accent {
                    CardStyle::Solid
                } else {
                    CardStyle::Classic
                }
            }
            s => s,
        };
        let is_solid = eff_style == CardStyle::Solid;
        let cc = pal.card_styled(ev.color, dark, eff_style);
        let corner_r = if self.prefs.sharp_card_corners {
            4.5
        } else {
            9.0
        };
        let highlight_bg = if is_solid {
            cc.title.alpha(0.16)
        } else {
            accent.alpha(if dark { 0.24 } else { 0.16 })
        };

        let title_str = if ev.title.trim().is_empty() {
            txt.untitled_event.to_string()
        } else {
            ev.title.clone()
        };
        let time_str = format_event_time_range(ev, txt);
        let date_changed = show_field_details && has_field(changed_fields, "date");
        let time_changed = show_field_details && has_field(changed_fields, "time");
        let title_changed = show_field_details && has_field(changed_fields, "title");
        let notes_changed = show_field_details && has_field(changed_fields, "notes");
        let prep_changed = show_field_details && has_field(changed_fields, "prep");
        let rec_changed = show_field_details && has_field(changed_fields, "recurrence");
        let done_changed = show_field_details && has_field(changed_fields, "completed");
        let show_notes = !ev.notes.trim().is_empty() && (notes_changed || !show_field_details);

        div()
            .id(id)
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(px(58.0))
            .rounded(px(corner_r))
            .bg(cc.bg)
            .hover(move |s| s.bg(cc.bg_hover))
            .border(px(if selected { 1.5 } else { 1.0 }))
            .border_color(if selected { accent } else { cc.border })
            .when(!selected, |el| el.opacity(0.42))
            .cursor_pointer()
            .on_click(on_click)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .h_full()
                    .items_stretch()
                    .p_2()
                    .gap_2()
                    // Authentic Day0 vertical left color bar (Classic / Mixed)
                    .when(!is_solid, |row| {
                        row.child(
                            div()
                                .w(px(3.5))
                                .flex_shrink_0()
                                .rounded(px(999.0))
                                .bg(cc.bar),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .pr_5()
                            .child(
                                h_flex()
                                    .max_w_full()
                                    .items_center()
                                    .gap_1p5()
                                    .when(ev.completed || done_changed, |row| {
                                        row.child(
                                            div()
                                                .w(px(12.5))
                                                .h(px(12.5))
                                                .rounded(px(999.0))
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .bg(if ev.completed {
                                                    cc.bar
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .border(px(1.25))
                                                .border_color(if done_changed {
                                                    accent
                                                } else {
                                                    cc.bar
                                                })
                                                .when(ev.completed, |c| {
                                                    c.child(
                                                        Icon::new(IconName::Check)
                                                            .size(px(8.0))
                                                            .text_color(gpui::white()),
                                                    )
                                                }),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .when(title_changed, |t| {
                                                t.px_1p5()
                                                    .py(px(0.5))
                                                    .rounded(px(4.5))
                                                    .bg(highlight_bg)
                                            })
                                            .truncate()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cc.title)
                                            .when(!selected || ev.completed, |t| t.line_through())
                                            .child(title_str),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1()
                                    .when(date_changed, |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .py(px(0.5))
                                                .rounded(px(4.5))
                                                .bg(highlight_bg)
                                                .text_size(px(10.5))
                                                .font_medium()
                                                .text_color(cc.title)
                                                .child(format_event_date_span(lang, ev)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .when(time_changed, |t| {
                                                t.px_1p5()
                                                    .py(px(0.5))
                                                    .rounded(px(4.5))
                                                    .bg(highlight_bg)
                                                    .font_medium()
                                                    .text_color(cc.title)
                                            })
                                            .text_size(px(10.5))
                                            .text_color(cc.meta)
                                            .child(time_str),
                                    )
                                    .when(prep_changed && ev.prep_mins > 0, |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .py(px(0.5))
                                                .rounded(px(4.5))
                                                .bg(highlight_bg)
                                                .text_size(px(10.0))
                                                .font_medium()
                                                .text_color(cc.title)
                                                .child(format!(
                                                    "{} {}",
                                                    format_duration_short(ev.prep_mins),
                                                    ev.prep_kind.label_for(lang)
                                                )),
                                        )
                                    })
                                    .when(rec_changed && ev.recurrence.is_recurring(), |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .py(px(0.5))
                                                .rounded(px(4.5))
                                                .bg(highlight_bg)
                                                .text_size(px(10.0))
                                                .font_medium()
                                                .text_color(cc.title)
                                                .child(ev.recurrence.label_for(lang)),
                                        )
                                    }),
                            )
                            .when(show_notes, |col| {
                                col.child(
                                    div()
                                        .max_w_full()
                                        .when(notes_changed, |n| {
                                            n.px_1p5()
                                                .py(px(0.5))
                                                .rounded(px(4.5))
                                                .bg(highlight_bg)
                                        })
                                        .truncate()
                                        .text_size(px(10.5))
                                        .text_color(cc.meta)
                                        .child(ev.notes.trim().replace('\n', " ")),
                                )
                            }),
                    ),
            )
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(999.0))
                        .bg(accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Check)
                                .size(px(10.0))
                                .text_color(gpui::white()),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_deleted_ghost_tile(
        &self,
        id: (&'static str, usize),
        label: String,
        selected: bool,
        accent: Hsla,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let corner_r = if self.prefs.sharp_card_corners {
            4.5
        } else {
            9.0
        };
        let border_col = if selected {
            accent
        } else if dark {
            gpui::white().alpha(0.18)
        } else {
            gpui::black().alpha(0.16)
        };
        let bg = if selected {
            accent.alpha(if dark { 0.12 } else { 0.06 })
        } else {
            gpui::transparent_black()
        };

        div()
            .id(id)
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(px(58.0))
            .rounded(px(corner_r))
            .bg(bg)
            .when(!selected, |el| el.opacity(0.55))
            .hover(|s| s.bg(pal.bg_hover))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .px_3()
            .on_click(on_click)
            .child(dashed_border_overlay(
                border_col,
                corner_r,
                if selected { 1.5 } else { 1.0 },
            ))
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::Trash)
                            .size(px(12.0))
                            .text_color(if selected {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .font_medium()
                            .text_color(if selected {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            })
                            .child(label),
                    ),
            )
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(999.0))
                        .bg(accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Check)
                                .size(px(10.0))
                                .text_color(gpui::white()),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_todo_conflict_card(
        &self,
        idx: usize,
        item: &TodoConflictItem,
        choice: ConflictResolutionChoice,
        remote_dev: &str,
        group_bg: Hsla,
        pill_bg: Hsla,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let (badge_text, badge_fg, badge_bg) = match item.kind {
            TodoConflictKind::BothModified => (
                txt.conflict_badge_both_mod,
                pal.accent,
                pal.accent.alpha(if dark { 0.20 } else { 0.12 }),
            ),
            TodoConflictKind::EditDelete => (
                txt.conflict_badge_deleted,
                pal.now_red,
                pal.now_red.alpha(if dark { 0.20 } else { 0.12 }),
            ),
            TodoConflictKind::DuplicateTodo => (
                txt.conflict_badge_dup,
                pal.accent,
                pal.accent.alpha(if dark { 0.20 } else { 0.12 }),
            ),
        };

        let show_keep_both = matches!(item.kind, TodoConflictKind::BothModified);
        let is_keep_both = choice == ConflictResolutionChoice::KeepBoth;
        let cid_both = item.conflict_id.clone();
        let cid_l = item.conflict_id.clone();
        let cid_r = item.conflict_id.clone();

        let local_tile = match &item.local {
            Some(td) => {
                let sel = matches!(
                    choice,
                    ConflictResolutionChoice::KeepLocal | ConflictResolutionChoice::KeepBoth
                );
                self.render_todo_tile(
                    ("conflict-td-l", idx),
                    td,
                    sel,
                    &item.changed_fields,
                    accent,
                    txt,
                    pal,
                    cx.listener(move |this, _, _, cx| {
                        this.set_conflict_choice(
                            cid_l.clone(),
                            ConflictResolutionChoice::KeepLocal,
                            cx,
                        );
                    }),
                )
            }
            None => {
                let sel = choice == ConflictResolutionChoice::Delete;
                self.render_deleted_ghost_tile(
                    ("conflict-td-l", idx),
                    UiText::conflict_deleted_on(lang, txt.conflict_local),
                    sel,
                    accent,
                    pal,
                    cx.listener(move |this, _, _, cx| {
                        this.set_conflict_choice(
                            cid_l.clone(),
                            ConflictResolutionChoice::Delete,
                            cx,
                        );
                    }),
                )
            }
        };

        let remote_tile = match &item.remote {
            Some(td) => {
                let sel = matches!(
                    choice,
                    ConflictResolutionChoice::KeepRemote | ConflictResolutionChoice::KeepBoth
                );
                self.render_todo_tile(
                    ("conflict-td-r", idx),
                    td,
                    sel,
                    &item.changed_fields,
                    accent,
                    txt,
                    pal,
                    cx.listener(move |this, _, _, cx| {
                        this.set_conflict_choice(
                            cid_r.clone(),
                            ConflictResolutionChoice::KeepRemote,
                            cx,
                        );
                    }),
                )
            }
            None => {
                let sel = choice == ConflictResolutionChoice::Delete;
                self.render_deleted_ghost_tile(
                    ("conflict-td-r", idx),
                    UiText::conflict_deleted_on(lang, remote_dev),
                    sel,
                    accent,
                    pal,
                    cx.listener(move |this, _, _, cx| {
                        this.set_conflict_choice(
                            cid_r.clone(),
                            ConflictResolutionChoice::Delete,
                            cx,
                        );
                    }),
                )
            }
        };

        v_flex()
            .w_full()
            .gap_2()
            .p_3()
            .rounded(px(12.0))
            .bg(group_bg)
            .border_1()
            .border_color(pal.grid_line)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Icon::new(IconName::ListTodo)
                                    .size(px(12.5))
                                    .text_color(pal.text_muted),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(pal.text_primary)
                                    .child(txt.todo_list),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(badge_bg)
                                    .text_size(px(10.5))
                                    .font_medium()
                                    .text_color(badge_fg)
                                    .child(badge_text),
                            )
                            .when(show_keep_both, |el| {
                                el.child(
                                    h_flex()
                                        .id(("conflict-td-both", idx))
                                        .h(px(20.0))
                                        .px_2()
                                        .gap_1()
                                        .rounded(px(999.0))
                                        .bg(if is_keep_both { accent } else { pill_bg })
                                        .hover(|s| {
                                            if is_keep_both {
                                                s.opacity(0.92)
                                            } else {
                                                s.bg(pal.bg_hover)
                                            }
                                        })
                                        .cursor_pointer()
                                        .items_center()
                                        .text_size(px(10.5))
                                        .font_medium()
                                        .text_color(if is_keep_both {
                                            gpui::white().into()
                                        } else {
                                            pal.text_secondary
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_conflict_choice(
                                                cid_both.clone(),
                                                ConflictResolutionChoice::KeepBoth,
                                                cx,
                                            );
                                        }))
                                        .when(is_keep_both, |p| {
                                            p.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(10.0))
                                                    .text_color(gpui::white()),
                                            )
                                        })
                                        .child(txt.conflict_keep_both),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_2()
                    .child(local_tile)
                    .child(remote_tile),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_todo_tile(
        &self,
        id: (&'static str, usize),
        todo: &TodoItem,
        selected: bool,
        changed_fields: &[String],
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let cc = pal.card(todo.color, dark);
        let tile_bg: Hsla = if dark {
            gpui::white().alpha(0.05)
        } else {
            gpui::white().into()
        };
        let highlight_bg = accent.alpha(if dark { 0.22 } else { 0.14 });
        let title_changed = has_field(changed_fields, "title");
        let due_changed = has_field(changed_fields, "due_date");
        let notes_changed = has_field(changed_fields, "notes");
        let prio_changed = has_field(changed_fields, "priority");
        let prio_label = match todo.priority {
            1 => txt.nl_prio_important,
            2.. => txt.nl_prio_urgent,
            _ => txt.nl_prio_normal,
        };
        let title_str = if todo.title.trim().is_empty() {
            txt.untitled_event.to_string()
        } else {
            todo.title.clone()
        };

        div()
            .id(id)
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(px(50.0))
            .p_2p5()
            .rounded(px(9.0))
            .bg(tile_bg)
            .hover(|s| s.bg(pal.bg_hover))
            .border(px(if selected { 1.5 } else { 1.0 }))
            .border_color(if selected { accent } else { pal.border })
            .when(!selected, |el| el.opacity(0.42))
            .cursor_pointer()
            .on_click(on_click)
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_2()
                    .pr_5()
                    .child(
                        div()
                            .mt(px(1.5))
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(999.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if todo.completed {
                                cc.bar
                            } else {
                                gpui::transparent_black()
                            })
                            .border(px(1.5))
                            .border_color(cc.bar)
                            .when(todo.completed, |c| {
                                c.child(
                                    Icon::new(IconName::Check)
                                        .size(px(9.0))
                                        .text_color(gpui::white()),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .max_w_full()
                                    .when(title_changed, |t| {
                                        t.px_1p5()
                                            .py(px(0.5))
                                            .rounded(px(4.5))
                                            .bg(highlight_bg)
                                    })
                                    .truncate()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_primary)
                                    .when(!selected || todo.completed, |t| t.line_through())
                                    .child(title_str),
                            )
                            .when(todo.due_date.is_some() || prio_changed, |col| {
                                col.child(
                                    h_flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_1()
                                        .when_some(todo.due_date, |row, d| {
                                            row.child(
                                                div()
                                                    .px_1p5()
                                                    .py(px(0.5))
                                                    .rounded(px(4.5))
                                                    .bg(if due_changed {
                                                        highlight_bg
                                                    } else {
                                                        pal.bg_pill
                                                    })
                                                    .text_size(px(10.0))
                                                    .font_medium()
                                                    .text_color(if due_changed {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_secondary
                                                    })
                                                    .child(UiText::conflict_date_short(lang, d)),
                                            )
                                        })
                                        .when(prio_changed, |row| {
                                            row.child(
                                                div()
                                                    .px_1p5()
                                                    .py(px(0.5))
                                                    .rounded(px(4.5))
                                                    .bg(highlight_bg)
                                                    .text_size(px(10.0))
                                                    .font_medium()
                                                    .text_color(pal.text_primary)
                                                    .child(prio_label),
                                            )
                                        }),
                                )
                            })
                            .when(notes_changed && !todo.notes.trim().is_empty(), |col| {
                                col.child(
                                    div()
                                        .max_w_full()
                                        .px_1p5()
                                        .py(px(0.5))
                                        .rounded(px(4.5))
                                        .bg(highlight_bg)
                                        .truncate()
                                        .text_size(px(10.5))
                                        .text_color(pal.text_secondary)
                                        .child(todo.notes.trim().replace('\n', " ")),
                                )
                            }),
                    ),
            )
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(999.0))
                        .bg(accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Check)
                                .size(px(10.0))
                                .text_color(gpui::white()),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_safe_change_row(
        &self,
        idx: usize,
        sc: &SafeChangeItem,
        included: bool,
        interactive: bool,
        remote_dev: &str,
        emerald: Hsla,
        accent: Hsla,
        txt: UiText,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let side_label = match sc.side {
            SyncSide::Local => txt.conflict_local.to_string(),
            SyncSide::Remote => {
                let trimmed = remote_dev.trim();
                if trimmed.is_empty() {
                    txt.conflict_remote_fallback.to_string()
                } else {
                    trimmed.to_string()
                }
            }
        };
        let (act_label, act_fg, act_bg) = match sc.action {
            SafeChangeAction::Added => (
                txt.conflict_safe_added,
                emerald,
                emerald.alpha(if dark { 0.18 } else { 0.12 }),
            ),
            SafeChangeAction::Modified => (
                txt.conflict_safe_modified,
                pal.accent,
                pal.accent.alpha(if dark { 0.18 } else { 0.12 }),
            ),
            SafeChangeAction::Deleted => (
                txt.conflict_safe_deleted,
                pal.now_red,
                pal.now_red.alpha(if dark { 0.18 } else { 0.12 }),
            ),
        };

        let (title, meta) = if let Some(ev) = &sc.event {
            let t = if ev.title.trim().is_empty() {
                txt.untitled_event.to_string()
            } else {
                ev.title.clone()
            };
            let date = UiText::conflict_date_short(lang, ev.start_date);
            let time = format_event_time_range(ev, txt);
            (t, format!("{date} {time}"))
        } else if let Some(td) = &sc.todo {
            let t = if td.title.trim().is_empty() {
                txt.untitled_event.to_string()
            } else {
                td.title.clone()
            };
            let meta = td
                .due_date
                .map(|d| UiText::conflict_date_short(lang, d))
                .unwrap_or_default();
            (t, meta)
        } else {
            (String::new(), String::new())
        };

        let change_id = sc.change_id.clone();

        h_flex()
            .id(("conflict-safe-row", idx))
            .w_full()
            .h(px(28.0))
            .px_1p5()
            .gap_2()
            .rounded(px(7.0))
            .items_center()
            .when(interactive, |row| {
                row.hover(|s| s.bg(pal.bg_hover))
                    .when(!included, |el| el.opacity(0.45))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_conflict_safe_change(change_id.clone(), cx);
                    }))
            })
            .when(interactive, |row| {
                row.child(
                    div()
                        .w(px(14.5))
                        .h(px(14.5))
                        .rounded(px(4.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if included {
                            accent
                        } else {
                            gpui::transparent_black()
                        })
                        .border_1()
                        .border_color(if included { accent } else { pal.border })
                        .when(included, |el| {
                            el.child(
                                Icon::new(IconName::Check)
                                    .size(px(10.0))
                                    .text_color(gpui::white()),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(96.0))
                    .truncate()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded(px(4.5))
                    .bg(pal.bg_pill)
                    .text_size(px(10.0))
                    .font_medium()
                    .text_color(pal.text_secondary)
                    .child(side_label),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded(px(4.5))
                    .bg(act_bg)
                    .text_size(px(10.0))
                    .font_medium()
                    .text_color(act_fg)
                    .child(act_label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(title),
            )
            .when(!meta.is_empty(), |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.5))
                        .text_color(pal.text_muted)
                        .child(meta),
                )
            })
            .into_any_element()
    }
}

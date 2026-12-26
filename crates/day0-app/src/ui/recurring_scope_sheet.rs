use chrono::NaiveDate;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb,
};
use crate::kit::{Icon, StyledExt, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::CalendarEvent;
use day0_core::recurrence::{RecurringMutationOp, RecurringScope};

use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::glass::{glass_panel_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, smoothstep};

pub(crate) const RECURRING_SHEET_SPRING: crate::kit::Spring = SPRING_CONTROL;
const SHEET_W: f32 = 296.0;
const CTX_MENU_W: f32 = 172.0;

/// 待确认的重复日程范围操作（Apple Calendar HIG 极简确认卡片状态）。
#[derive(Clone, Debug)]
pub struct PendingRecurringAction {
    pub master_id: String,
    pub occurrence_date: NaiveDate,
    pub op: RecurringMutationOp,
    pub label: String,
    pub is_first_occurrence: bool,
    pub focused_idx: usize,
}

impl PendingRecurringAction {
    pub fn new(
        master: &CalendarEvent,
        occurrence_date: NaiveDate,
        op: RecurringMutationOp,
        label: impl Into<String>,
    ) -> Self {
        Self {
            master_id: master.id.clone(),
            occurrence_date,
            op,
            label: label.into(),
            is_first_occurrence: !day0_core::recurrence::has_occurrences_before(
                master,
                occurrence_date,
            ),
            focused_idx: 0,
        }
    }

    #[inline]
    pub fn is_delete(&self) -> bool {
        matches!(self.op, RecurringMutationOp::Delete)
    }

    /// 首日发生仅提供 2 个选项（仅此日程 / 所有日程）；后续发生提供 3 个选项（含此日程及之后）。
    pub fn scope_choices(&self) -> Vec<RecurringScope> {
        if self.is_first_occurrence {
            vec![RecurringScope::This, RecurringScope::All]
        } else {
            vec![
                RecurringScope::This,
                RecurringScope::Following,
                RecurringScope::All,
            ]
        }
    }

    /// 包含底部「取消」按钮在内的键盘导航总数。
    #[inline]
    pub fn total_choices(&self) -> usize {
        self.scope_choices().len() + 1
    }

    pub fn move_focus(&mut self, delta: isize) {
        let total = self.total_choices() as isize;
        if total <= 0 {
            self.focused_idx = 0;
            return;
        }
        let next = (self.focused_idx as isize + delta).rem_euclid(total);
        self.focused_idx = next as usize;
    }

    pub fn focused_scope(&self) -> Option<RecurringScope> {
        self.scope_choices().get(self.focused_idx).copied()
    }
}

/// 独立重复例外卡片右键上下文菜单（提供切换样式 / 恢复为系列默认 / 删除）。
#[derive(Clone, Debug)]
pub struct EventContextMenu {
    pub event_id: String,
    pub anchor: Point<Pixels>,
}

fn scope_button_label(scope: RecurringScope, txt: UiText) -> &'static str {
    match scope {
        RecurringScope::This => txt.rec_scope_this,
        RecurringScope::Following => txt.rec_scope_following,
        RecurringScope::All => txt.rec_scope_all,
    }
}

impl Day0App {
    /// Apple Calendar HIG 居中重复范围确认 Sheet（296px 宽，14px 圆角，零解释文案）。
    pub(crate) fn render_recurring_scope_sheet(
        &self,
        open_t: f32,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_open = self.pending_recurring_action.is_some();
        let reduce = cx.reduce_motion();
        let ot = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        if !is_open && ot <= 0.03 {
            return None;
        }
        let pending = self
            .pending_recurring_action
            .as_ref()
            .or(self.pending_recurring_last.as_ref())?;

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let is_delete = pending.is_delete();
        let scopes = pending.scope_choices();
        let cancel_idx = scopes.len();
        let focused_idx = pending.focused_idx;

        let title = if is_delete {
            txt.rec_sheet_delete_title
        } else {
            txt.rec_sheet_edit_title
        };

        let surface_bg: Hsla = if is_glass {
            g.popover_bg
        } else if dark {
            rgb(0x1f2026).into()
        } else {
            gpui::white().into()
        };
        let border_col: Hsla = if is_glass {
            g.border
        } else if dark {
            gpui::white().alpha(0.12)
        } else {
            gpui::black().alpha(0.10)
        };
        let neutral_btn_bg: Hsla = if dark {
            gpui::white().alpha(0.08)
        } else {
            pal.bg_pill
        };
        let neutral_btn_hover: Hsla = if dark {
            gpui::white().alpha(0.13)
        } else {
            pal.bg_hover
        };
        let destructive_bg: Hsla = pal.now_red.alpha(if dark { 0.22 } else { 0.11 });
        let destructive_hover: Hsla = pal.now_red.alpha(if dark { 0.30 } else { 0.18 });
        let accent = pal.today_badge_bg;

        let slide_y = if reduce { 0.0 } else { (1.0 - ot) * 10.0 };
        let opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.85, ot)
        };
        let backdrop_alpha = if dark { 0.32 * ot } else { 0.18 * ot };

        Some(
            div()
                .id("recurring-scope-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::black().alpha(backdrop_alpha))
                .flex()
                .items_center()
                .justify_center()
                .when(is_open, |el| {
                    el.occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.dismiss_recurring_scope_sheet(window, cx);
                        }),
                    )
                })
                .child(
                    v_flex()
                        .id("recurring-scope-card")
                        .relative()
                        .top(px(slide_y))
                        .w(px(SHEET_W))
                        .p_4()
                        .rounded(px(14.0))
                        .bg(surface_bg)
                        .border_1()
                        .border_color(border_col)
                        .when(is_glass, |el| {
                            el.shadow(glass_panel_shadows(&g))
                                .child(render_glass_top_rim(12.0, g.rim_light))
                        })
                        .when(!is_glass, |el| el.shadow_xl())
                        .opacity(opacity)
                        .gap_3()
                        .when(is_open, |el| {
                            el.occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        })
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .text_size(px(14.0))
                                .font_semibold()
                                .text_color(pal.text_primary)
                                .child(title),
                        )
                        .child(
                            v_flex()
                                .w_full()
                                .gap_1p5()
                                .children(scopes.into_iter().enumerate().map(|(idx, scope)| {
                                    let is_focused = focused_idx == idx;
                                    let is_primary_edit = !is_delete && idx == 0;
                                    let btn_bg = if is_delete {
                                        destructive_bg
                                    } else if is_primary_edit {
                                        accent
                                    } else {
                                        neutral_btn_bg
                                    };
                                    let btn_hover = if is_delete {
                                        destructive_hover
                                    } else if is_primary_edit {
                                        accent.alpha(0.90)
                                    } else {
                                        neutral_btn_hover
                                    };
                                    let btn_fg: Hsla = if is_delete {
                                        pal.now_red
                                    } else if is_primary_edit {
                                        gpui::white().into()
                                    } else {
                                        pal.text_primary
                                    };
                                    let ring_col: Hsla = if is_focused {
                                        if is_delete {
                                            pal.now_red.alpha(0.75)
                                        } else if is_primary_edit {
                                            gpui::white().alpha(0.55)
                                        } else {
                                            accent.alpha(0.75)
                                        }
                                    } else {
                                        gpui::transparent_black()
                                    };

                                    div()
                                        .id(("rec-scope-btn", idx))
                                        .w_full()
                                        .h(px(34.0))
                                        .px_3()
                                        .rounded(px(9.0))
                                        .bg(btn_bg)
                                        .border(px(if is_focused { 1.5 } else { 1.0 }))
                                        .border_color(ring_col)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(13.0))
                                        .font_medium()
                                        .text_color(btn_fg)
                                        .when(is_open, |el| {
                                            el.cursor_pointer()
                                                .hover(move |s| s.bg(btn_hover))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.apply_recurring_mutation_scope(
                                                            scope, window, cx,
                                                        );
                                                    },
                                                ))
                                        })
                                        .child(scope_button_label(scope, txt))
                                })),
                        )
                        .child(
                            div()
                                .id("rec-scope-cancel")
                                .mt(px(2.0))
                                .w_full()
                                .h(px(34.0))
                                .px_3()
                                .rounded(px(9.0))
                                .bg(neutral_btn_bg)
                                .border(px(if focused_idx == cancel_idx { 1.5 } else { 1.0 }))
                                .border_color(if focused_idx == cancel_idx {
                                    accent.alpha(0.75)
                                } else {
                                    gpui::transparent_black()
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .when(is_open, |el| {
                                    el.cursor_pointer()
                                        .hover(move |s| s.bg(neutral_btn_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.dismiss_recurring_scope_sheet(window, cx);
                                        }))
                                })
                                .child(txt.sync_cancel),
                        ),
                )
                .into_any_element(),
        )
    }

    /// 独立例外卡片右键菜单（切换样式 / 恢复为系列默认 / 删除）。
    pub(crate) fn render_event_context_menu(
        &self,
        pal: Day0Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.event_context_menu.as_ref()?;
        let ev = self.find_event_by_id(&menu.event_id)?;
        let is_exception = ev.is_recurring_exception();

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(320.0);
        let vp_h = f32::from(vp.height).max(240.0);
        let est_h = if is_exception { 108.0_f32 } else { 76.0_f32 };
        let x = f32::from(menu.anchor.x).clamp(10.0, (vp_w - CTX_MENU_W - 10.0).max(10.0));
        let y = f32::from(menu.anchor.y).clamp(48.0, (vp_h - est_h - 10.0).max(48.0));

        let surface_bg: Hsla = if is_glass {
            g.popover_bg
        } else {
            pal.bg_elevated
        };
        let border_col: Hsla = if is_glass { g.border } else { pal.border };
        let hover_bg: Hsla = if is_glass { g.row_hover } else { pal.bg_hover };

        let id_style = menu.event_id.clone();
        let id_reset = menu.event_id.clone();
        let id_del = menu.event_id.clone();

        Some(
            div()
                .id("event-ctx-menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.event_context_menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.event_context_menu = None;
                        cx.notify();
                    }),
                )
                .child(
                    v_flex()
                        .id("event-ctx-menu-card")
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(CTX_MENU_W))
                        .p_1()
                        .rounded(px(10.0))
                        .bg(surface_bg)
                        .border_1()
                        .border_color(border_col)
                        .when(is_glass, |el| el.shadow(glass_panel_shadows(&g)))
                        .when(!is_glass, |el| el.shadow_lg())
                        .gap(px(1.0))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .child(
                            h_flex()
                                .id("ctx-ev-style")
                                .w_full()
                                .h(px(28.0))
                                .px_2p5()
                                .rounded(px(6.5))
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.event_context_menu = None;
                                    this.cycle_event_card_visual_on(&id_style, None, window, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Palette)
                                        .size(px(12.5))
                                        .text_color(pal.text_secondary),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_primary)
                                        .child(txt.rec_ctx_style),
                                ),
                        )
                        .when(is_exception, |col| {
                            col.child(
                                h_flex()
                                    .id("ctx-ev-reset-ex")
                                    .w_full()
                                    .h(px(28.0))
                                    .px_2p5()
                                    .rounded(px(6.5))
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.event_context_menu = None;
                                        this.reset_recurring_exception(&id_reset, cx);
                                    }))
                                    .child(
                                        Icon::new(IconName::RotateCcw)
                                            .size(px(12.5))
                                            .text_color(pal.today_badge_bg),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .child(txt.rec_reset_exception),
                                    ),
                            )
                        })
                        .child(div().w_full().h(px(1.0)).my(px(2.0)).bg(pal.grid_line))
                        .child(
                            h_flex()
                                .id("ctx-ev-delete")
                                .w_full()
                                .h(px(28.0))
                                .px_2p5()
                                .rounded(px(6.5))
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(|s| s.bg(pal.now_red.alpha(if dark { 0.22 } else { 0.12 })))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.event_context_menu = None;
                                    this.delete_event_by_id(&id_del, cx);
                                }))
                                .child(
                                    Icon::new(IconName::Trash)
                                        .size(px(12.5))
                                        .text_color(pal.now_red),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.now_red)
                                        .child(txt.rec_ctx_delete),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use day0_core::model::{CalendarColor, PrepKind, Recurrence};

    fn sample_master(start: NaiveDate) -> CalendarEvent {
        CalendarEvent {
            id: "master-1".to_string(),
            title: "Standup".to_string(),
            notes: String::new(),
            start_date: start,
            end_date: start,
            all_day: false,
            start_min: 540,
            end_min: 570,
            color: CalendarColor::Mint,
            recurrence: Recurrence::Daily,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        }
    }

    #[test]
    fn pending_action_shows_two_scopes_on_first_occurrence_and_three_on_later() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let master = sample_master(start);

        let first = PendingRecurringAction::new(
            &master,
            start,
            RecurringMutationOp::Delete,
            "删除重复日程",
        );
        assert!(first.is_first_occurrence);
        assert!(first.is_delete());
        assert_eq!(
            first.scope_choices(),
            vec![RecurringScope::This, RecurringScope::All]
        );
        assert_eq!(first.total_choices(), 3); // 2 scopes + Cancel

        let middle_day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut middle = PendingRecurringAction::new(
            &master,
            middle_day,
            RecurringMutationOp::Update {
                event: master.clone(),
            },
            "更新重复日程",
        );
        assert!(!middle.is_first_occurrence);
        assert!(!middle.is_delete());
        assert_eq!(
            middle.scope_choices(),
            vec![
                RecurringScope::This,
                RecurringScope::Following,
                RecurringScope::All,
            ]
        );
        assert_eq!(middle.total_choices(), 4); // 3 scopes + Cancel

        // Keyboard cycling wraps cleanly across scope options and Cancel
        assert_eq!(middle.focused_scope(), Some(RecurringScope::This));
        middle.move_focus(1);
        assert_eq!(middle.focused_scope(), Some(RecurringScope::Following));
        middle.move_focus(1);
        assert_eq!(middle.focused_scope(), Some(RecurringScope::All));
        middle.move_focus(1);
        assert_eq!(middle.focused_scope(), None); // Cancel
        middle.move_focus(1);
        assert_eq!(middle.focused_scope(), Some(RecurringScope::This));
        middle.move_focus(-1);
        assert_eq!(middle.focused_scope(), None); // Wrap back to Cancel
    }

    #[test]
    fn weekdays_starting_saturday_shows_two_scopes_on_monday_and_three_on_tuesday() {
        // 2026-01-03 is Saturday; Monday 2026-01-05 is the first actual Weekdays occurrence
        let sat = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
        let mon = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let tue = NaiveDate::from_ymd_opt(2026, 1, 6).unwrap();

        let mut master = sample_master(sat);
        master.recurrence = Recurrence::Weekdays;

        let on_mon = PendingRecurringAction::new(
            &master,
            mon,
            RecurringMutationOp::Delete,
            "删除重复日程",
        );
        assert!(on_mon.is_first_occurrence);
        assert_eq!(
            on_mon.scope_choices(),
            vec![RecurringScope::This, RecurringScope::All]
        );

        let on_tue = PendingRecurringAction::new(
            &master,
            tue,
            RecurringMutationOp::Delete,
            "删除重复日程",
        );
        assert!(!on_tue.is_first_occurrence);
        assert_eq!(
            on_tue.scope_choices(),
            vec![
                RecurringScope::This,
                RecurringScope::Following,
                RecurringScope::All,
            ]
        );
    }
}

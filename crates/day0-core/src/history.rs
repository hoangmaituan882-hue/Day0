use crate::model::{CalendarEvent, TodoItem};

const MAX_HISTORY: usize = 100;

/// 可撤销 / 重做的用户操作命令（移动、改时长、新建、删除、全天调整、待办排期）。
#[derive(Clone, Debug)]
pub enum UndoAction {
    UpsertEvent {
        label: &'static str,
        before: Option<CalendarEvent>,
        after: CalendarEvent,
    },
    DeleteEvent {
        label: &'static str,
        removed: CalendarEvent,
    },
    CreateBatch {
        label: &'static str,
        created: Vec<CalendarEvent>,
    },
    ScheduleTodo {
        label: &'static str,
        todo_before: TodoItem,
        todo_after: TodoItem,
        event: CalendarEvent,
    },
    DeleteTodo {
        label: &'static str,
        removed_todo: TodoItem,
        linked_event: Option<CalendarEvent>,
    },
    UnscheduleTodo {
        label: &'static str,
        todo_before: TodoItem,
        todo_after: TodoItem,
        removed_event: CalendarEvent,
    },
    ConvertEventToTodo {
        label: &'static str,
        removed_event: Option<CalendarEvent>,
        created_todo: TodoItem,
    },
    CreateTodo {
        label: &'static str,
        created_todo: TodoItem,
        linked_event: Option<CalendarEvent>,
    },
    MutateEventSet {
        label: String,
        before: Vec<CalendarEvent>,
        after: Vec<CalendarEvent>,
    },
}

impl UndoAction {
    pub fn label(&self) -> &str {
        match self {
            Self::UpsertEvent { label, .. }
            | Self::DeleteEvent { label, .. }
            | Self::CreateBatch { label, .. }
            | Self::ScheduleTodo { label, .. }
            | Self::DeleteTodo { label, .. }
            | Self::UnscheduleTodo { label, .. }
            | Self::ConvertEventToTodo { label, .. }
            | Self::CreateTodo { label, .. } => label,
            Self::MutateEventSet { label, .. } => label.as_str(),
        }
    }
}

/// 纯内存撤销 / 重做历史栈（上限 100 步）。
#[derive(Clone, Debug, Default)]
pub struct HistoryStack {
    undo: Vec<UndoAction>,
    redo: Vec<UndoAction>,
}

impl HistoryStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, action: UndoAction) {
        self.redo.clear();
        self.undo.push(action);
        if self.undo.len() > MAX_HISTORY {
            let excess = self.undo.len() - MAX_HISTORY;
            self.undo.drain(0..excess);
        }
    }

    pub fn pop_undo(&mut self) -> Option<UndoAction> {
        let act = self.undo.pop()?;
        self.redo.push(act.clone());
        Some(act)
    }

    pub fn pop_redo(&mut self) -> Option<UndoAction> {
        let act = self.redo.pop()?;
        self.undo.push(act.clone());
        Some(act)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::model::{CalendarColor, Recurrence};

    fn dummy_event(id: &str, start_min: u16) -> CalendarEvent {
        let d = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        CalendarEvent {
            id: id.into(),
            title: "测试".into(),
            notes: String::new(),
            start_date: d,
            end_date: d,
            all_day: false,
            start_min,
            end_min: start_min + 60,
            color: CalendarColor::Mint,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: crate::model::PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        }
    }

    #[test]
    fn undo_redo_and_branch_clear() {
        let mut h = HistoryStack::new();
        assert!(!h.can_undo());

        h.push(UndoAction::UpsertEvent {
            label: "移动日程",
            before: Some(dummy_event("1", 540)),
            after: dummy_event("1", 600),
        });
        assert!(h.can_undo());
        assert!(!h.can_redo());

        let u = h.pop_undo().unwrap();
        assert_eq!(u.label(), "移动日程");
        assert!(!h.can_undo());
        assert!(h.can_redo());

        let r = h.pop_redo().unwrap();
        assert_eq!(r.label(), "移动日程");
        assert!(h.can_undo());

        // 撤销后再推入新操作，redo 栈必须清空
        let _ = h.pop_undo();
        assert!(h.can_redo());
        h.push(UndoAction::DeleteEvent {
            label: "删除日程",
            removed: dummy_event("1", 540),
        });
        assert!(!h.can_redo());
        assert_eq!(h.pop_undo().unwrap().label(), "删除日程");
    }

    #[test]
    fn history_caps_at_max_entries() {
        let mut h = HistoryStack::new();
        for i in 0..120u16 {
            h.push(UndoAction::UpsertEvent {
                label: "调整时长",
                before: None,
                after: dummy_event("e", (i * 5) % 1200),
            });
        }
        let mut count = 0;
        while h.pop_undo().is_some() {
            count += 1;
        }
        assert_eq!(count, MAX_HISTORY);
    }

    #[test]
    fn todo_cascade_and_unschedule_actions_roundtrip() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let ev = dummy_event("ev-todo-1", 600);
        let todo_sched = TodoItem {
            id: "t-1".into(),
            title: "交付整理".into(),
            notes: String::new(),
            due_date: Some(d),
            priority: 1,
            color: CalendarColor::Amber,
            completed: false,
            scheduled_event_id: Some(ev.id.clone()),
            created_at_ms: 1,
        };
        let mut todo_unsched = todo_sched.clone();
        todo_unsched.scheduled_event_id = None;

        let mut h = HistoryStack::new();
        h.push(UndoAction::DeleteTodo {
            label: "删除待办",
            removed_todo: todo_sched.clone(),
            linked_event: Some(ev.clone()),
        });
        h.push(UndoAction::UnscheduleTodo {
            label: "退回待办",
            todo_before: todo_sched,
            todo_after: todo_unsched.clone(),
            removed_event: ev,
        });
        h.push(UndoAction::ConvertEventToTodo {
            label: "转为待办",
            removed_event: None,
            created_todo: todo_unsched,
        });

        assert_eq!(h.pop_undo().unwrap().label(), "转为待办");
        assert_eq!(h.pop_undo().unwrap().label(), "退回待办");
        assert_eq!(h.pop_undo().unwrap().label(), "删除待办");
        assert_eq!(h.pop_redo().unwrap().label(), "删除待办");
    }

    #[test]
    fn mutate_event_set_action_roundtrip() {
        let mut h = HistoryStack::new();
        h.push(UndoAction::MutateEventSet {
            label: "更新重复日程".into(),
            before: vec![dummy_event("m1", 540)],
            after: vec![dummy_event("m1", 540), dummy_event("ex1", 600)],
        });
        let u = h.pop_undo().unwrap();
        assert_eq!(u.label(), "更新重复日程");
        let r = h.pop_redo().unwrap();
        assert_eq!(r.label(), "更新重复日程");
    }
}

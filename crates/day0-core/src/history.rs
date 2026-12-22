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
}

impl UndoAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::UpsertEvent { label, .. }
            | Self::DeleteEvent { label, .. }
            | Self::CreateBatch { label, .. }
            | Self::ScheduleTodo { label, .. } => label,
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
}

//! Cross-platform 3-way Sync Diff & Conflict Resolution Engine (pure memory, zero extra deps).

use std::collections::{BTreeMap, BTreeSet};

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::backup::BackupEnvelope;
use crate::model::{AppPrefs, CalendarEvent, TodoItem};

// ───────────────────────── Public Types ─────────────────────────

/// Last-synced local baseline snapshot stored in SQLite `kv["backup_sync_base"]`
/// (strictly local, never exported inside `.day0backup`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncBaseSnapshot {
    pub rev: u64,
    pub events: Vec<CalendarEvent>,
    pub todos: Vec<TodoItem>,
}

impl PartialEq for SyncBaseSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev
            && self.events.len() == other.events.len()
            && self.todos.len() == other.todos.len()
            && self
                .events
                .iter()
                .zip(other.events.iter())
                .all(|(a, b)| events_equal(a, b))
            && self
                .todos
                .iter()
                .zip(other.todos.iter())
                .all(|(a, b)| todos_equal(a, b))
    }
}

impl Eq for SyncBaseSnapshot {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncSide {
    Local,
    Remote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolutionChoice {
    KeepLocal,
    KeepRemote,
    KeepBoth,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalResolutionOverride {
    UseAllLocal,
    UseAllRemote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventConflictKind {
    ExactTimeCollision,
    DuplicateEvent,
    BothModified,
    EditDelete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoConflictKind {
    BothModified,
    EditDelete,
    DuplicateTodo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafeChangeAction {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventConflictItem {
    pub conflict_id: String,
    pub kind: EventConflictKind,
    pub local: Option<CalendarEvent>,
    pub remote: Option<CalendarEvent>,
    pub changed_fields: Vec<String>,
    pub default_choice: ConflictResolutionChoice,
}

impl PartialEq for EventConflictItem {
    fn eq(&self, other: &Self) -> bool {
        self.conflict_id == other.conflict_id
            && self.kind == other.kind
            && opt_events_equal(&self.local, &other.local)
            && opt_events_equal(&self.remote, &other.remote)
            && self.changed_fields == other.changed_fields
            && self.default_choice == other.default_choice
    }
}

impl Eq for EventConflictItem {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoConflictItem {
    pub conflict_id: String,
    pub kind: TodoConflictKind,
    pub local: Option<TodoItem>,
    pub remote: Option<TodoItem>,
    pub changed_fields: Vec<String>,
    pub default_choice: ConflictResolutionChoice,
}

impl PartialEq for TodoConflictItem {
    fn eq(&self, other: &Self) -> bool {
        self.conflict_id == other.conflict_id
            && self.kind == other.kind
            && opt_todos_equal(&self.local, &other.local)
            && opt_todos_equal(&self.remote, &other.remote)
            && self.changed_fields == other.changed_fields
            && self.default_choice == other.default_choice
    }
}

impl Eq for TodoConflictItem {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SafeChangeItem {
    pub change_id: String,
    pub side: SyncSide,
    pub action: SafeChangeAction,
    pub event: Option<CalendarEvent>,
    pub todo: Option<TodoItem>,
}

impl PartialEq for SafeChangeItem {
    fn eq(&self, other: &Self) -> bool {
        self.change_id == other.change_id
            && self.side == other.side
            && self.action == other.action
            && opt_events_equal(&self.event, &other.event)
            && opt_todos_equal(&self.todo, &other.todo)
    }
}

impl Eq for SafeChangeItem {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDiffSummary {
    pub conflicts_count: usize,
    pub event_conflicts_count: usize,
    pub todo_conflicts_count: usize,
    pub local_added: usize,
    pub remote_added: usize,
    pub local_modified: usize,
    pub remote_modified: usize,
    pub local_deleted: usize,
    pub remote_deleted: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncDiffReport {
    pub has_base: bool,
    pub remote_rolled_back: bool,
    pub remote_rev: u64,
    pub remote_device: String,
    pub remote_exported_at: String,
    pub newer_side: SyncSide,
    pub can_auto_merge: bool,
    pub summary: SyncDiffSummary,
    pub event_conflicts: Vec<EventConflictItem>,
    pub todo_conflicts: Vec<TodoConflictItem>,
    pub safe_changes: Vec<SafeChangeItem>,
}

impl PartialEq for SyncDiffReport {
    fn eq(&self, other: &Self) -> bool {
        self.has_base == other.has_base
            && self.remote_rolled_back == other.remote_rolled_back
            && self.remote_rev == other.remote_rev
            && self.remote_device == other.remote_device
            && self.remote_exported_at == other.remote_exported_at
            && self.newer_side == other.newer_side
            && self.can_auto_merge == other.can_auto_merge
            && self.summary == other.summary
            && self.event_conflicts == other.event_conflicts
            && self.todo_conflicts == other.todo_conflicts
            && self.safe_changes == other.safe_changes
    }
}

impl Eq for SyncDiffReport {}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionRequest {
    #[serde(default)]
    pub choices: BTreeMap<String, ConflictResolutionChoice>,
    #[serde(default)]
    pub excluded_safe_ids: BTreeSet<String>,
    #[serde(default)]
    pub global_override: Option<GlobalResolutionOverride>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedSyncData {
    pub events: Vec<CalendarEvent>,
    pub todos: Vec<TodoItem>,
    pub prefs: AppPrefs,
}

// ───────────────────────── Field Comparison Helpers ─────────────────────────

/// Exhaustive comparison across all persisted fields of `CalendarEvent`.
pub fn events_equal(a: &CalendarEvent, b: &CalendarEvent) -> bool {
    let CalendarEvent {
        id: a_id,
        title: a_title,
        notes: a_notes,
        start_date: a_start_date,
        end_date: a_end_date,
        all_day: a_all_day,
        start_min: a_start_min,
        end_min: a_end_min,
        color: a_color,
        recurrence: a_recurrence,
        todo_id: a_todo_id,
        completed: a_completed,
        secondary: a_secondary,
        icon: a_icon,
        solid_accent: a_solid_accent,
        prep_mins: a_prep_mins,
        prep_kind: a_prep_kind,
        striped: a_striped,
        external_source: a_external_source,
        external_id: a_external_id,
        recurrence_rule: a_recurrence_rule,
        recurrence_parent_id: a_recurrence_parent_id,
        original_start_date: a_original_start_date,
    } = a;
    let CalendarEvent {
        id: b_id,
        title: b_title,
        notes: b_notes,
        start_date: b_start_date,
        end_date: b_end_date,
        all_day: b_all_day,
        start_min: b_start_min,
        end_min: b_end_min,
        color: b_color,
        recurrence: b_recurrence,
        todo_id: b_todo_id,
        completed: b_completed,
        secondary: b_secondary,
        icon: b_icon,
        solid_accent: b_solid_accent,
        prep_mins: b_prep_mins,
        prep_kind: b_prep_kind,
        striped: b_striped,
        external_source: b_external_source,
        external_id: b_external_id,
        recurrence_rule: b_recurrence_rule,
        recurrence_parent_id: b_recurrence_parent_id,
        original_start_date: b_original_start_date,
    } = b;
    a_id == b_id
        && a_title == b_title
        && a_notes == b_notes
        && a_start_date == b_start_date
        && a_end_date == b_end_date
        && a_all_day == b_all_day
        && a_start_min == b_start_min
        && a_end_min == b_end_min
        && a_color == b_color
        && a_recurrence == b_recurrence
        && a_todo_id == b_todo_id
        && a_completed == b_completed
        && a_secondary == b_secondary
        && a_icon == b_icon
        && a_solid_accent == b_solid_accent
        && a_prep_mins == b_prep_mins
        && a_prep_kind == b_prep_kind
        && a_striped == b_striped
        && a_external_source == b_external_source
        && a_external_id == b_external_id
        && a_recurrence_rule == b_recurrence_rule
        && a_recurrence_parent_id == b_recurrence_parent_id
        && a_original_start_date == b_original_start_date
}

/// Exhaustive comparison across all persisted fields of `TodoItem`.
pub fn todos_equal(a: &TodoItem, b: &TodoItem) -> bool {
    let TodoItem {
        id: a_id,
        title: a_title,
        notes: a_notes,
        due_date: a_due_date,
        priority: a_priority,
        color: a_color,
        completed: a_completed,
        scheduled_event_id: a_scheduled_event_id,
        created_at_ms: a_created_at_ms,
    } = a;
    let TodoItem {
        id: b_id,
        title: b_title,
        notes: b_notes,
        due_date: b_due_date,
        priority: b_priority,
        color: b_color,
        completed: b_completed,
        scheduled_event_id: b_scheduled_event_id,
        created_at_ms: b_created_at_ms,
    } = b;
    a_id == b_id
        && a_title == b_title
        && a_notes == b_notes
        && a_due_date == b_due_date
        && a_priority == b_priority
        && a_color == b_color
        && a_completed == b_completed
        && a_scheduled_event_id == b_scheduled_event_id
        && a_created_at_ms == b_created_at_ms
}

fn opt_events_equal(a: &Option<CalendarEvent>, b: &Option<CalendarEvent>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => events_equal(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn opt_todos_equal(a: &Option<TodoItem>, b: &Option<TodoItem>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => todos_equal(x, y),
        (None, None) => true,
        _ => false,
    }
}

pub fn normalize_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn same_event_schedule(a: &CalendarEvent, b: &CalendarEvent) -> bool {
    if a.all_day != b.all_day {
        return false;
    }
    if a.all_day {
        a.start_date == b.start_date && a.end_date == b.end_date
    } else {
        a.start_date == b.start_date
            && a.end_date == b.end_date
            && a.start_min == b.start_min
            && a.end_min == b.end_min
    }
}

fn diff_event_fields(a: &CalendarEvent, b: &CalendarEvent) -> Vec<String> {
    let mut out = Vec::new();
    if a.title != b.title {
        out.push("title".to_string());
    }
    if a.start_date != b.start_date || a.end_date != b.end_date {
        out.push("date".to_string());
    }
    if a.all_day != b.all_day || a.start_min != b.start_min || a.end_min != b.end_min {
        out.push("time".to_string());
    }
    if a.notes != b.notes {
        out.push("notes".to_string());
    }
    if a.color != b.color {
        out.push("color".to_string());
    }
    if a.recurrence != b.recurrence
        || a.recurrence_rule != b.recurrence_rule
        || a.recurrence_parent_id != b.recurrence_parent_id
        || a.original_start_date != b.original_start_date
    {
        out.push("recurrence".to_string());
    }
    if a.prep_mins != b.prep_mins || a.prep_kind != b.prep_kind {
        out.push("prep".to_string());
    }
    if a.completed != b.completed {
        out.push("completed".to_string());
    }
    if a.secondary != b.secondary
        || a.icon != b.icon
        || a.solid_accent != b.solid_accent
        || a.striped != b.striped
    {
        out.push("style".to_string());
    }
    out
}

fn diff_todo_fields(a: &TodoItem, b: &TodoItem) -> Vec<String> {
    let mut out = Vec::new();
    if a.title != b.title {
        out.push("title".to_string());
    }
    if a.notes != b.notes {
        out.push("notes".to_string());
    }
    if a.due_date != b.due_date {
        out.push("due_date".to_string());
    }
    if a.priority != b.priority {
        out.push("priority".to_string());
    }
    if a.color != b.color {
        out.push("color".to_string());
    }
    if a.completed != b.completed {
        out.push("completed".to_string());
    }
    if a.scheduled_event_id != b.scheduled_event_id {
        out.push("scheduled".to_string());
    }
    out
}

fn newer_choice(newer_side: SyncSide) -> ConflictResolutionChoice {
    match newer_side {
        SyncSide::Local => ConflictResolutionChoice::KeepLocal,
        SyncSide::Remote => ConflictResolutionChoice::KeepRemote,
    }
}

fn safe_change_id(entity: &str, action: SafeChangeAction, side: SyncSide, id: &str) -> String {
    let act = match action {
        SafeChangeAction::Added => "add",
        SafeChangeAction::Modified => "mod",
        SafeChangeAction::Deleted => "del",
    };
    let s = match side {
        SyncSide::Local => "local",
        SyncSide::Remote => "remote",
    };
    format!("safe:{entity}:{act}:{s}:{id}")
}

fn strip_event_exdates(ev: &CalendarEvent) -> CalendarEvent {
    let mut copy = ev.clone();
    if let Some(mut rule) = copy.recurrence_rule.take() {
        rule.exdates.clear();
        copy.recurrence_rule = rule.normalized();
    }
    copy
}

/// If both sides only added disjoint `exdates` to the same recurring master (all other fields
/// identical to `base`), merges their `exdates` union automatically without raising a conflict.
fn try_auto_merge_disjoint_exdates(
    base: &CalendarEvent,
    local: &CalendarEvent,
    remote: &CalendarEvent,
) -> Option<CalendarEvent> {
    if !base.recurrence.is_recurring() {
        return None;
    }
    let b_core = strip_event_exdates(base);
    if !events_equal(&b_core, &strip_event_exdates(local))
        || !events_equal(&b_core, &strip_event_exdates(remote))
    {
        return None;
    }
    let b_ex: BTreeSet<chrono::NaiveDate> = base
        .recurrence_rule
        .as_ref()
        .map(|r| r.exdates.iter().copied().collect())
        .unwrap_or_default();
    let l_ex: BTreeSet<chrono::NaiveDate> = local
        .recurrence_rule
        .as_ref()
        .map(|r| r.exdates.iter().copied().collect())
        .unwrap_or_default();
    let r_ex: BTreeSet<chrono::NaiveDate> = remote
        .recurrence_rule
        .as_ref()
        .map(|r| r.exdates.iter().copied().collect())
        .unwrap_or_default();

    // Must be pure additions relative to base, and disjoint across local vs remote.
    if !b_ex.is_subset(&l_ex) || !b_ex.is_subset(&r_ex) {
        return None;
    }
    let l_added: BTreeSet<_> = l_ex.difference(&b_ex).copied().collect();
    let r_added: BTreeSet<_> = r_ex.difference(&b_ex).copied().collect();
    if l_added.is_empty() || r_added.is_empty() || !l_added.is_disjoint(&r_added) {
        return None;
    }

    let mut merged = base.clone();
    let mut rule = merged.recurrence_rule.take().unwrap_or_default();
    rule.exdates = b_ex
        .union(&l_ex)
        .copied()
        .collect::<BTreeSet<_>>()
        .union(&r_ex)
        .copied()
        .collect();
    merged.recurrence_rule = rule.normalized();
    Some(merged)
}

fn sort_events_canonical(events: &mut [CalendarEvent]) {
    events.sort_by(|a, b| {
        a.start_date
            .cmp(&b.start_date)
            .then(a.start_min.cmp(&b.start_min))
            .then(a.id.cmp(&b.id))
    });
}

fn sort_todos_canonical(todos: &mut [TodoItem]) {
    todos.sort_by(|a, b| a.id.cmp(&b.id));
}

// ───────────────────────── 3-Way Diff Engine ─────────────────────────

pub fn compute_sync_diff(
    base: Option<&SyncBaseSnapshot>,
    local_events: &[CalendarEvent],
    local_todos: &[TodoItem],
    local_last_edit_ts: i64,
    remote: &BackupEnvelope,
    remote_rev: u64,
    last_remote_rev: u64,
) -> SyncDiffReport {
    let remote_ts = DateTime::parse_from_rfc3339(remote.exported_at.trim())
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let newer_side = if remote_ts >= local_last_edit_ts {
        SyncSide::Remote
    } else {
        SyncSide::Local
    };
    let remote_rolled_back =
        remote_rev > 0 && last_remote_rev > 0 && remote_rev < last_remote_rev;

    let mut event_conflicts: Vec<EventConflictItem> = Vec::new();
    let mut todo_conflicts: Vec<TodoConflictItem> = Vec::new();
    let mut safe_changes: Vec<SafeChangeItem> = Vec::new();

    // ── 1. Events ID Pass (3-way when base exists, 2-way fallback otherwise) ──
    let local_ev_map: BTreeMap<&str, &CalendarEvent> =
        local_events.iter().map(|e| (e.id.as_str(), e)).collect();
    let remote_ev_map: BTreeMap<&str, &CalendarEvent> = remote
        .data
        .events
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let base_ev_map: BTreeMap<&str, &CalendarEvent> = base
        .map(|b| b.events.iter().map(|e| (e.id.as_str(), e)).collect())
        .unwrap_or_default();

    let mut all_ev_ids: BTreeSet<&str> = BTreeSet::new();
    all_ev_ids.extend(local_ev_map.keys().copied());
    all_ev_ids.extend(remote_ev_map.keys().copied());
    all_ev_ids.extend(base_ev_map.keys().copied());

    // Surviving events whose schedule was added or moved on one side (for Decision B collision pass).
    let mut local_slot_changers: Vec<&CalendarEvent> = Vec::new();
    let mut remote_slot_changers: Vec<&CalendarEvent> = Vec::new();

    for id in all_ev_ids {
        let l = local_ev_map.get(id).copied();
        let r = remote_ev_map.get(id).copied();
        let b = base_ev_map.get(id).copied();

        if base.is_some() {
            let local_same_as_base = match (l, b) {
                (Some(lv), Some(bv)) => events_equal(lv, bv),
                (None, None) => true,
                _ => false,
            };
            let remote_same_as_base = match (r, b) {
                (Some(rv), Some(bv)) => events_equal(rv, bv),
                (None, None) => true,
                _ => false,
            };

            if local_same_as_base && remote_same_as_base {
                continue;
            }
            if local_same_as_base {
                // Only remote changed relative to base -> safe change.
                match (r, b) {
                    (Some(rv), None) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Added,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Added,
                            event: Some(rv.clone()),
                            todo: None,
                        });
                        remote_slot_changers.push(rv);
                    }
                    (Some(rv), Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Modified,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Modified,
                            event: Some(rv.clone()),
                            todo: None,
                        });
                        if !same_event_schedule(rv, bv) {
                            remote_slot_changers.push(rv);
                        }
                    }
                    (None, Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Deleted,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Deleted,
                            event: Some(l.unwrap_or(bv).clone()),
                            todo: None,
                        });
                    }
                    (None, None) => {}
                }
                continue;
            }
            if remote_same_as_base {
                // Only local changed relative to base -> safe change.
                match (l, b) {
                    (Some(lv), None) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Added,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Added,
                            event: Some(lv.clone()),
                            todo: None,
                        });
                        local_slot_changers.push(lv);
                    }
                    (Some(lv), Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Modified,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Modified,
                            event: Some(lv.clone()),
                            todo: None,
                        });
                        if !same_event_schedule(lv, bv) {
                            local_slot_changers.push(lv);
                        }
                    }
                    (None, Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Deleted,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Deleted,
                            event: Some(r.unwrap_or(bv).clone()),
                            todo: None,
                        });
                    }
                    (None, None) => {}
                }
                continue;
            }

            // Both sides differ from base.
            match (l, r) {
                (Some(lv), Some(rv)) => {
                    if events_equal(lv, rv) {
                        // Converged identically on both sides.
                        continue;
                    }
                    if let Some(bv) = b
                        && let Some(merged) = try_auto_merge_disjoint_exdates(bv, lv, rv)
                    {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "ev",
                                SafeChangeAction::Modified,
                                newer_side,
                                id,
                            ),
                            side: newer_side,
                            action: SafeChangeAction::Modified,
                            event: Some(merged),
                            todo: None,
                        });
                        continue;
                    }
                    event_conflicts.push(EventConflictItem {
                        conflict_id: format!("ev:mod:{id}"),
                        kind: EventConflictKind::BothModified,
                        local: Some(lv.clone()),
                        remote: Some(rv.clone()),
                        changed_fields: diff_event_fields(lv, rv),
                        default_choice: newer_choice(newer_side),
                    });
                }
                (Some(lv), None) => {
                    let changed_fields = b.map(|bv| diff_event_fields(bv, lv)).unwrap_or_default();
                    let default_choice = if newer_side == SyncSide::Local {
                        ConflictResolutionChoice::KeepLocal
                    } else {
                        ConflictResolutionChoice::Delete
                    };
                    event_conflicts.push(EventConflictItem {
                        conflict_id: format!("ev:ed:{id}"),
                        kind: EventConflictKind::EditDelete,
                        local: Some(lv.clone()),
                        remote: None,
                        changed_fields,
                        default_choice,
                    });
                }
                (None, Some(rv)) => {
                    let changed_fields = b.map(|bv| diff_event_fields(bv, rv)).unwrap_or_default();
                    let default_choice = if newer_side == SyncSide::Remote {
                        ConflictResolutionChoice::KeepRemote
                    } else {
                        ConflictResolutionChoice::Delete
                    };
                    event_conflicts.push(EventConflictItem {
                        conflict_id: format!("ev:ed:{id}"),
                        kind: EventConflictKind::EditDelete,
                        local: None,
                        remote: Some(rv.clone()),
                        changed_fields,
                        default_choice,
                    });
                }
                (None, None) => {
                    // Both deleted the item relative to base -> converged cleanly.
                }
            }
        } else {
            // 2-way fallback (no base snapshot).
            match (l, r) {
                (Some(lv), Some(rv)) => {
                    if events_equal(lv, rv) {
                        continue;
                    }
                    event_conflicts.push(EventConflictItem {
                        conflict_id: format!("ev:mod:{id}"),
                        kind: EventConflictKind::BothModified,
                        local: Some(lv.clone()),
                        remote: Some(rv.clone()),
                        changed_fields: diff_event_fields(lv, rv),
                        default_choice: newer_choice(newer_side),
                    });
                }
                (Some(lv), None) => {
                    safe_changes.push(SafeChangeItem {
                        change_id: safe_change_id(
                            "ev",
                            SafeChangeAction::Added,
                            SyncSide::Local,
                            id,
                        ),
                        side: SyncSide::Local,
                        action: SafeChangeAction::Added,
                        event: Some(lv.clone()),
                        todo: None,
                    });
                    local_slot_changers.push(lv);
                }
                (None, Some(rv)) => {
                    safe_changes.push(SafeChangeItem {
                        change_id: safe_change_id(
                            "ev",
                            SafeChangeAction::Added,
                            SyncSide::Remote,
                            id,
                        ),
                        side: SyncSide::Remote,
                        action: SafeChangeAction::Added,
                        event: Some(rv.clone()),
                        todo: None,
                    });
                    remote_slot_changers.push(rv);
                }
                (None, None) => {}
            }
        }
    }

    // ── 2. Decision B: Exact-Same-Time Event Collision & Duplicate Pass ──
    local_slot_changers.sort_by(|a, b| {
        a.start_date
            .cmp(&b.start_date)
            .then((!a.all_day).cmp(&(!b.all_day)))
            .then(a.start_min.cmp(&b.start_min))
            .then(a.id.cmp(&b.id))
    });
    remote_slot_changers.sort_by(|a, b| {
        a.start_date
            .cmp(&b.start_date)
            .then((!a.all_day).cmp(&(!b.all_day)))
            .then(a.start_min.cmp(&b.start_min))
            .then(a.id.cmp(&b.id))
    });

    let mut matched_local_ev_ids: BTreeSet<&str> = BTreeSet::new();
    let mut matched_remote_ev_ids: BTreeSet<&str> = BTreeSet::new();

    // Pass 2a: Pair DuplicateEvent (exact same slot + identical normalized title) first,
    // covering both timed events and all-day events.
    for &lv in &local_slot_changers {
        if matched_local_ev_ids.contains(lv.id.as_str()) {
            continue;
        }
        let l_norm = normalize_title(&lv.title);
        if l_norm.is_empty() {
            continue;
        }
        for &rv in &remote_slot_changers {
            if lv.id == rv.id || matched_remote_ev_ids.contains(rv.id.as_str()) {
                continue;
            }
            if !same_event_schedule(lv, rv) {
                continue;
            }
            if l_norm != normalize_title(&rv.title) {
                continue;
            }
            if let (Some(bl), Some(br)) = (
                base_ev_map.get(lv.id.as_str()),
                base_ev_map.get(rv.id.as_str()),
            )
                && same_event_schedule(bl, br) {
                    continue;
                }
            matched_local_ev_ids.insert(lv.id.as_str());
            matched_remote_ev_ids.insert(rv.id.as_str());
            event_conflicts.push(EventConflictItem {
                conflict_id: format!("ev:dup:{}|{}", lv.id, rv.id),
                kind: EventConflictKind::DuplicateEvent,
                local: Some(lv.clone()),
                remote: Some(rv.clone()),
                changed_fields: diff_event_fields(lv, rv),
                default_choice: newer_choice(newer_side),
            });
            break;
        }
    }

    // Pass 2b: Pair ExactTimeCollision (timed events only, exact same start/end date & min, different title).
    for &lv in &local_slot_changers {
        if lv.all_day || matched_local_ev_ids.contains(lv.id.as_str()) {
            continue;
        }
        for &rv in &remote_slot_changers {
            if rv.all_day || lv.id == rv.id || matched_remote_ev_ids.contains(rv.id.as_str()) {
                continue;
            }
            if !same_event_schedule(lv, rv) {
                continue;
            }
            if let (Some(bl), Some(br)) = (
                base_ev_map.get(lv.id.as_str()),
                base_ev_map.get(rv.id.as_str()),
            )
                && same_event_schedule(bl, br) {
                    continue;
                }
            matched_local_ev_ids.insert(lv.id.as_str());
            matched_remote_ev_ids.insert(rv.id.as_str());
            event_conflicts.push(EventConflictItem {
                conflict_id: format!("ev:time:{}|{}", lv.id, rv.id),
                kind: EventConflictKind::ExactTimeCollision,
                local: Some(lv.clone()),
                remote: Some(rv.clone()),
                changed_fields: diff_event_fields(lv, rv),
                default_choice: ConflictResolutionChoice::KeepBoth,
            });
            break;
        }
    }

    // Remove promoted event pairs from safe_changes so each appears once cleanly in event_conflicts.
    if !matched_local_ev_ids.is_empty() || !matched_remote_ev_ids.is_empty() {
        safe_changes.retain(|sc| match (&sc.event, sc.side) {
            (Some(ev), SyncSide::Local) => !matched_local_ev_ids.contains(ev.id.as_str()),
            (Some(ev), SyncSide::Remote) => !matched_remote_ev_ids.contains(ev.id.as_str()),
            _ => true,
        });
    }

    // ── 3. Todos ID Pass (3-way when base exists, 2-way fallback otherwise) ──
    let local_td_map: BTreeMap<&str, &TodoItem> =
        local_todos.iter().map(|t| (t.id.as_str(), t)).collect();
    let remote_td_map: BTreeMap<&str, &TodoItem> = remote
        .data
        .todos
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();
    let base_td_map: BTreeMap<&str, &TodoItem> = base
        .map(|b| b.todos.iter().map(|t| (t.id.as_str(), t)).collect())
        .unwrap_or_default();

    let mut all_td_ids: BTreeSet<&str> = BTreeSet::new();
    all_td_ids.extend(local_td_map.keys().copied());
    all_td_ids.extend(remote_td_map.keys().copied());
    all_td_ids.extend(base_td_map.keys().copied());

    let mut local_added_todos: Vec<&TodoItem> = Vec::new();
    let mut remote_added_todos: Vec<&TodoItem> = Vec::new();

    for id in all_td_ids {
        let l = local_td_map.get(id).copied();
        let r = remote_td_map.get(id).copied();
        let b = base_td_map.get(id).copied();

        if base.is_some() {
            let local_same_as_base = match (l, b) {
                (Some(lv), Some(bv)) => todos_equal(lv, bv),
                (None, None) => true,
                _ => false,
            };
            let remote_same_as_base = match (r, b) {
                (Some(rv), Some(bv)) => todos_equal(rv, bv),
                (None, None) => true,
                _ => false,
            };

            if local_same_as_base && remote_same_as_base {
                continue;
            }
            if local_same_as_base {
                match (r, b) {
                    (Some(rv), None) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Added,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Added,
                            event: None,
                            todo: Some(rv.clone()),
                        });
                        remote_added_todos.push(rv);
                    }
                    (Some(rv), Some(_)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Modified,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Modified,
                            event: None,
                            todo: Some(rv.clone()),
                        });
                    }
                    (None, Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Deleted,
                                SyncSide::Remote,
                                id,
                            ),
                            side: SyncSide::Remote,
                            action: SafeChangeAction::Deleted,
                            event: None,
                            todo: Some(l.unwrap_or(bv).clone()),
                        });
                    }
                    (None, None) => {}
                }
                continue;
            }
            if remote_same_as_base {
                match (l, b) {
                    (Some(lv), None) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Added,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Added,
                            event: None,
                            todo: Some(lv.clone()),
                        });
                        local_added_todos.push(lv);
                    }
                    (Some(lv), Some(_)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Modified,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Modified,
                            event: None,
                            todo: Some(lv.clone()),
                        });
                    }
                    (None, Some(bv)) => {
                        safe_changes.push(SafeChangeItem {
                            change_id: safe_change_id(
                                "td",
                                SafeChangeAction::Deleted,
                                SyncSide::Local,
                                id,
                            ),
                            side: SyncSide::Local,
                            action: SafeChangeAction::Deleted,
                            event: None,
                            todo: Some(r.unwrap_or(bv).clone()),
                        });
                    }
                    (None, None) => {}
                }
                continue;
            }

            // Both sides differ from base.
            match (l, r) {
                (Some(lv), Some(rv)) => {
                    if todos_equal(lv, rv) {
                        continue;
                    }
                    todo_conflicts.push(TodoConflictItem {
                        conflict_id: format!("td:mod:{id}"),
                        kind: TodoConflictKind::BothModified,
                        local: Some(lv.clone()),
                        remote: Some(rv.clone()),
                        changed_fields: diff_todo_fields(lv, rv),
                        default_choice: newer_choice(newer_side),
                    });
                }
                (Some(lv), None) => {
                    let changed_fields = b.map(|bv| diff_todo_fields(bv, lv)).unwrap_or_default();
                    let default_choice = if newer_side == SyncSide::Local {
                        ConflictResolutionChoice::KeepLocal
                    } else {
                        ConflictResolutionChoice::Delete
                    };
                    todo_conflicts.push(TodoConflictItem {
                        conflict_id: format!("td:ed:{id}"),
                        kind: TodoConflictKind::EditDelete,
                        local: Some(lv.clone()),
                        remote: None,
                        changed_fields,
                        default_choice,
                    });
                }
                (None, Some(rv)) => {
                    let changed_fields = b.map(|bv| diff_todo_fields(bv, rv)).unwrap_or_default();
                    let default_choice = if newer_side == SyncSide::Remote {
                        ConflictResolutionChoice::KeepRemote
                    } else {
                        ConflictResolutionChoice::Delete
                    };
                    todo_conflicts.push(TodoConflictItem {
                        conflict_id: format!("td:ed:{id}"),
                        kind: TodoConflictKind::EditDelete,
                        local: None,
                        remote: Some(rv.clone()),
                        changed_fields,
                        default_choice,
                    });
                }
                (None, None) => {}
            }
        } else {
            // 2-way fallback.
            match (l, r) {
                (Some(lv), Some(rv)) => {
                    if todos_equal(lv, rv) {
                        continue;
                    }
                    todo_conflicts.push(TodoConflictItem {
                        conflict_id: format!("td:mod:{id}"),
                        kind: TodoConflictKind::BothModified,
                        local: Some(lv.clone()),
                        remote: Some(rv.clone()),
                        changed_fields: diff_todo_fields(lv, rv),
                        default_choice: newer_choice(newer_side),
                    });
                }
                (Some(lv), None) => {
                    safe_changes.push(SafeChangeItem {
                        change_id: safe_change_id(
                            "td",
                            SafeChangeAction::Added,
                            SyncSide::Local,
                            id,
                        ),
                        side: SyncSide::Local,
                        action: SafeChangeAction::Added,
                        event: None,
                        todo: Some(lv.clone()),
                    });
                    local_added_todos.push(lv);
                }
                (None, Some(rv)) => {
                    safe_changes.push(SafeChangeItem {
                        change_id: safe_change_id(
                            "td",
                            SafeChangeAction::Added,
                            SyncSide::Remote,
                            id,
                        ),
                        side: SyncSide::Remote,
                        action: SafeChangeAction::Added,
                        event: None,
                        todo: Some(rv.clone()),
                    });
                    remote_added_todos.push(rv);
                }
                (None, None) => {}
            }
        }
    }

    // ── 4. DuplicateTodo Pass (both sides added todos with same normalized title & due_date) ──
    let mut matched_local_td_ids: BTreeSet<&str> = BTreeSet::new();
    let mut matched_remote_td_ids: BTreeSet<&str> = BTreeSet::new();

    for &lv in &local_added_todos {
        if matched_local_td_ids.contains(lv.id.as_str()) {
            continue;
        }
        let l_norm = normalize_title(&lv.title);
        if l_norm.is_empty() {
            continue;
        }
        for &rv in &remote_added_todos {
            if lv.id == rv.id || matched_remote_td_ids.contains(rv.id.as_str()) {
                continue;
            }
            if lv.due_date == rv.due_date && l_norm == normalize_title(&rv.title) {
                matched_local_td_ids.insert(lv.id.as_str());
                matched_remote_td_ids.insert(rv.id.as_str());
                todo_conflicts.push(TodoConflictItem {
                    conflict_id: format!("td:dup:{}|{}", lv.id, rv.id),
                    kind: TodoConflictKind::DuplicateTodo,
                    local: Some(lv.clone()),
                    remote: Some(rv.clone()),
                    changed_fields: diff_todo_fields(lv, rv),
                    default_choice: newer_choice(newer_side),
                });
                break;
            }
        }
    }

    if !matched_local_td_ids.is_empty() || !matched_remote_td_ids.is_empty() {
        safe_changes.retain(|sc| match (&sc.todo, sc.side) {
            (Some(td), SyncSide::Local) => !matched_local_td_ids.contains(td.id.as_str()),
            (Some(td), SyncSide::Remote) => !matched_remote_td_ids.contains(td.id.as_str()),
            _ => true,
        });
    }

    // ── 5. Deterministic Chronological / Clean Sorting ──
    event_conflicts.sort_by(|a, b| {
        let ea = a.local.as_ref().or(a.remote.as_ref());
        let eb = b.local.as_ref().or(b.remote.as_ref());
        let ka = ea.map(|e| (e.start_date, !e.all_day, e.start_min));
        let kb = eb.map(|e| (e.start_date, !e.all_day, e.start_min));
        ka.cmp(&kb).then(a.conflict_id.cmp(&b.conflict_id))
    });

    todo_conflicts.sort_by(|a, b| {
        let ta = a.local.as_ref().or(a.remote.as_ref());
        let tb = b.local.as_ref().or(b.remote.as_ref());
        let ka = ta.map(|t| (t.due_date.is_none(), t.due_date, t.title.as_str()));
        let kb = tb.map(|t| (t.due_date.is_none(), t.due_date, t.title.as_str()));
        ka.cmp(&kb).then(a.conflict_id.cmp(&b.conflict_id))
    });

    safe_changes.sort_by(|a, b| {
        let a_is_todo = a.event.is_none();
        let b_is_todo = b.event.is_none();
        a_is_todo.cmp(&b_is_todo).then_with(|| {
            if let (Some(ea), Some(eb)) = (&a.event, &b.event) {
                ea.start_date
                    .cmp(&eb.start_date)
                    .then((!ea.all_day).cmp(&(!eb.all_day)))
                    .then(ea.start_min.cmp(&eb.start_min))
                    .then(a.change_id.cmp(&b.change_id))
            } else if let (Some(ta), Some(tb)) = (&a.todo, &b.todo) {
                ta.title.cmp(&tb.title).then(a.change_id.cmp(&b.change_id))
            } else {
                a.change_id.cmp(&b.change_id)
            }
        })
    });

    // ── 6. Summary & Decision A Auto-Merge Flag ──
    let mut summary = SyncDiffSummary {
        conflicts_count: event_conflicts.len() + todo_conflicts.len(),
        event_conflicts_count: event_conflicts.len(),
        todo_conflicts_count: todo_conflicts.len(),
        ..SyncDiffSummary::default()
    };
    for sc in &safe_changes {
        match (sc.side, sc.action) {
            (SyncSide::Local, SafeChangeAction::Added) => summary.local_added += 1,
            (SyncSide::Remote, SafeChangeAction::Added) => summary.remote_added += 1,
            (SyncSide::Local, SafeChangeAction::Modified) => summary.local_modified += 1,
            (SyncSide::Remote, SafeChangeAction::Modified) => summary.remote_modified += 1,
            (SyncSide::Local, SafeChangeAction::Deleted) => summary.local_deleted += 1,
            (SyncSide::Remote, SafeChangeAction::Deleted) => summary.remote_deleted += 1,
        }
    }

    let can_auto_merge = !remote_rolled_back
        && event_conflicts.is_empty()
        && todo_conflicts.is_empty()
        && (base.is_some() || safe_changes.is_empty());

    SyncDiffReport {
        has_base: base.is_some(),
        remote_rolled_back,
        remote_rev,
        remote_device: remote.device_name.clone(),
        remote_exported_at: remote.exported_at.clone(),
        newer_side,
        can_auto_merge,
        summary,
        event_conflicts,
        todo_conflicts,
        safe_changes,
    }
}

// ───────────────────────── Resolution Engine ─────────────────────────

fn make_unique_copy_id(base_id: &str, used_ids: &mut BTreeSet<String>) -> String {
    let first = format!("{base_id}-remote");
    if used_ids.insert(first.clone()) {
        return first;
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base_id}-remote-{n}");
        if used_ids.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}

pub fn apply_sync_resolution(
    base: Option<&SyncBaseSnapshot>,
    local_events: &[CalendarEvent],
    local_todos: &[TodoItem],
    local_prefs: &AppPrefs,
    remote: &BackupEnvelope,
    diff: &SyncDiffReport,
    req: &ResolutionRequest,
) -> ResolvedSyncData {
    match req.global_override {
        Some(GlobalResolutionOverride::UseAllLocal) => {
            let mut events = local_events.to_vec();
            let mut todos = local_todos.to_vec();
            sort_events_canonical(&mut events);
            sort_todos_canonical(&mut todos);
            return ResolvedSyncData {
                events,
                todos,
                prefs: local_prefs.clone(),
            };
        }
        Some(GlobalResolutionOverride::UseAllRemote) => {
            let mut events = remote.data.events.clone();
            let mut todos = remote.data.todos.clone();
            sort_events_canonical(&mut events);
            sort_todos_canonical(&mut todos);
            let mut prefs = remote.data.prefs.clone();
            prefs.clipflow_data_dir = local_prefs.clipflow_data_dir.clone();
            return ResolvedSyncData {
                events,
                todos,
                prefs,
            };
        }
        None => {}
    }

    let local_ev_map: BTreeMap<&str, &CalendarEvent> =
        local_events.iter().map(|e| (e.id.as_str(), e)).collect();
    let remote_ev_map: BTreeMap<&str, &CalendarEvent> = remote
        .data
        .events
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let base_ev_map: BTreeMap<&str, &CalendarEvent> = base
        .map(|b| b.events.iter().map(|e| (e.id.as_str(), e)).collect())
        .unwrap_or_default();
    let local_td_map: BTreeMap<&str, &TodoItem> =
        local_todos.iter().map(|t| (t.id.as_str(), t)).collect();
    let remote_td_map: BTreeMap<&str, &TodoItem> = remote
        .data
        .todos
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();

    // Collect all event & todo IDs handled by safe_changes or conflicts.
    let mut handled_ev_ids: BTreeSet<&str> = BTreeSet::new();
    let mut handled_td_ids: BTreeSet<&str> = BTreeSet::new();
    for sc in &diff.safe_changes {
        if let Some(ev) = &sc.event {
            handled_ev_ids.insert(ev.id.as_str());
        }
        if let Some(td) = &sc.todo {
            handled_td_ids.insert(td.id.as_str());
        }
    }
    for ec in &diff.event_conflicts {
        if let Some(ev) = &ec.local {
            handled_ev_ids.insert(ev.id.as_str());
        }
        if let Some(ev) = &ec.remote {
            handled_ev_ids.insert(ev.id.as_str());
        }
    }
    for tc in &diff.todo_conflicts {
        if let Some(td) = &tc.local {
            handled_td_ids.insert(td.id.as_str());
        }
        if let Some(td) = &tc.remote {
            handled_td_ids.insert(td.id.as_str());
        }
    }

    // Track all known IDs so KeepBoth on same-ID conflicts never collides with any existing ID.
    let mut used_ev_ids: BTreeSet<String> = local_ev_map
        .keys()
        .chain(remote_ev_map.keys())
        .map(|s| (*s).to_string())
        .collect();
    let mut used_td_ids: BTreeSet<String> = local_td_map
        .keys()
        .chain(remote_td_map.keys())
        .map(|s| (*s).to_string())
        .collect();

    // ── 1. Seed unchanged / converged items ──
    let mut final_events: BTreeMap<String, CalendarEvent> = BTreeMap::new();
    for (&id, &lv) in &local_ev_map {
        if !handled_ev_ids.contains(id)
            && remote_ev_map.get(id).is_some_and(|rv| events_equal(lv, rv))
        {
            final_events.insert(id.to_string(), lv.clone());
        }
    }

    let mut final_todos: BTreeMap<String, TodoItem> = BTreeMap::new();
    for (&id, &lv) in &local_td_map {
        if !handled_td_ids.contains(id)
            && remote_td_map.get(id).is_some_and(|rv| todos_equal(lv, rv))
        {
            final_todos.insert(id.to_string(), lv.clone());
        }
    }

    // Track events originating from remote and any remote master IDs renamed during KeepBoth,
    // so remote child exceptions stay attached to the matching renamed master copy.
    let mut remote_origin_ev_ids: BTreeSet<String> = BTreeSet::new();
    let mut renamed_remote_masters: BTreeMap<String, String> = BTreeMap::new();

    // ── 2. Apply safe changes (honoring excluded_safe_ids) ──
    for sc in &diff.safe_changes {
        let excluded = req.excluded_safe_ids.contains(&sc.change_id);
        if let Some(ev) = &sc.event {
            match (sc.action, excluded) {
                (SafeChangeAction::Added | SafeChangeAction::Modified, false) => {
                    if sc.side == SyncSide::Remote {
                        remote_origin_ev_ids.insert(ev.id.clone());
                    }
                    final_events.insert(ev.id.clone(), ev.clone());
                }
                (SafeChangeAction::Deleted, false) => {
                    // Deletion accepted: omit.
                }
                (SafeChangeAction::Added, true) => {
                    // Addition excluded: omit.
                }
                (SafeChangeAction::Deleted, true) => {
                    // Deletion excluded: keep surviving item.
                    if sc.side == SyncSide::Local {
                        remote_origin_ev_ids.insert(ev.id.clone());
                    }
                    final_events.insert(ev.id.clone(), ev.clone());
                }
                (SafeChangeAction::Modified, true) => {
                    // Modification excluded: revert to the unmodified opposite side.
                    let revert = match sc.side {
                        SyncSide::Local => remote_ev_map.get(ev.id.as_str()).copied(),
                        SyncSide::Remote => local_ev_map.get(ev.id.as_str()).copied(),
                    };
                    if let Some(orig) = revert {
                        if sc.side == SyncSide::Local {
                            remote_origin_ev_ids.insert(orig.id.clone());
                        }
                        final_events.insert(orig.id.clone(), orig.clone());
                    }
                }
            }
        }
        if let Some(td) = &sc.todo {
            match (sc.action, excluded) {
                (SafeChangeAction::Added | SafeChangeAction::Modified, false) => {
                    final_todos.insert(td.id.clone(), td.clone());
                }
                (SafeChangeAction::Deleted, false) => {}
                (SafeChangeAction::Added, true) => {}
                (SafeChangeAction::Deleted, true) => {
                    final_todos.insert(td.id.clone(), td.clone());
                }
                (SafeChangeAction::Modified, true) => {
                    let revert = match sc.side {
                        SyncSide::Local => remote_td_map.get(td.id.as_str()).copied(),
                        SyncSide::Remote => local_td_map.get(td.id.as_str()).copied(),
                    };
                    if let Some(orig) = revert {
                        final_todos.insert(orig.id.clone(), orig.clone());
                    }
                }
            }
        }
    }

    // ── 3. Apply event conflict resolutions ──
    for ec in &diff.event_conflicts {
        let choice = req
            .choices
            .get(&ec.conflict_id)
            .copied()
            .unwrap_or(ec.default_choice);
        match choice {
            ConflictResolutionChoice::KeepLocal => {
                if let Some(lv) = &ec.local {
                    final_events.insert(lv.id.clone(), lv.clone());
                }
                if ec.kind == EventConflictKind::ExactTimeCollision
                    && let Some(rv) = &ec.remote
                    && ec.local.as_ref().is_none_or(|lv| lv.id != rv.id)
                    && let Some(prev) = local_ev_map
                        .get(rv.id.as_str())
                        .copied()
                        .or_else(|| base_ev_map.get(rv.id.as_str()).copied())
                {
                    final_events.insert(prev.id.clone(), prev.clone());
                }
            }
            ConflictResolutionChoice::KeepRemote => {
                if let Some(rv) = &ec.remote {
                    remote_origin_ev_ids.insert(rv.id.clone());
                    final_events.insert(rv.id.clone(), rv.clone());
                }
                if ec.kind == EventConflictKind::ExactTimeCollision
                    && let Some(lv) = &ec.local
                    && ec.remote.as_ref().is_none_or(|rv| rv.id != lv.id)
                    && let Some(prev) = remote_ev_map
                        .get(lv.id.as_str())
                        .copied()
                        .or_else(|| base_ev_map.get(lv.id.as_str()).copied())
                {
                    remote_origin_ev_ids.insert(prev.id.clone());
                    final_events.insert(prev.id.clone(), prev.clone());
                }
            }
            ConflictResolutionChoice::KeepBoth => {
                if let Some(lv) = &ec.local {
                    final_events.insert(lv.id.clone(), lv.clone());
                }
                if let Some(rv) = &ec.remote {
                    if ec.local.as_ref().is_some_and(|lv| lv.id == rv.id) {
                        let mut copy = rv.clone();
                        copy.id = make_unique_copy_id(&rv.id, &mut used_ev_ids);
                        copy.todo_id = None;
                        if rv.recurrence.is_recurring() {
                            renamed_remote_masters.insert(rv.id.clone(), copy.id.clone());
                        }
                        remote_origin_ev_ids.insert(copy.id.clone());
                        final_events.insert(copy.id.clone(), copy);
                    } else {
                        remote_origin_ev_ids.insert(rv.id.clone());
                        final_events.insert(rv.id.clone(), rv.clone());
                    }
                }
            }
            ConflictResolutionChoice::Delete => {}
        }
    }

    // ── 4. Apply todo conflict resolutions ──
    for tc in &diff.todo_conflicts {
        let choice = req
            .choices
            .get(&tc.conflict_id)
            .copied()
            .unwrap_or(tc.default_choice);
        match choice {
            ConflictResolutionChoice::KeepLocal => {
                if let Some(lv) = &tc.local {
                    final_todos.insert(lv.id.clone(), lv.clone());
                }
            }
            ConflictResolutionChoice::KeepRemote => {
                if let Some(rv) = &tc.remote {
                    final_todos.insert(rv.id.clone(), rv.clone());
                }
            }
            ConflictResolutionChoice::KeepBoth => {
                if let Some(lv) = &tc.local {
                    final_todos.insert(lv.id.clone(), lv.clone());
                }
                if let Some(rv) = &tc.remote {
                    if tc.local.as_ref().is_some_and(|lv| lv.id == rv.id) {
                        let mut copy = rv.clone();
                        copy.id = make_unique_copy_id(&rv.id, &mut used_td_ids);
                        copy.scheduled_event_id = None;
                        final_todos.insert(copy.id.clone(), copy);
                    } else {
                        final_todos.insert(rv.id.clone(), rv.clone());
                    }
                }
            }
            ConflictResolutionChoice::Delete => {}
        }
    }

    // ── 5. Reconcile broken event <-> todo links & recurring parent pointers ──
    if !renamed_remote_masters.is_empty() {
        for ev in final_events.values_mut() {
            if remote_origin_ev_ids.contains(&ev.id)
                && let Some(pid) = ev.recurrence_parent_id.as_deref()
                && let Some(new_pid) = renamed_remote_masters.get(pid)
            {
                ev.recurrence_parent_id = Some(new_pid.clone());
            }
        }
    }
    let surviving_recurring_ids: BTreeSet<String> = final_events
        .values()
        .filter(|e| e.recurrence.is_recurring())
        .map(|e| e.id.clone())
        .collect();
    for ev in final_events.values_mut() {
        if let Some(tid) = ev.todo_id.as_deref()
            && !final_todos.contains_key(tid) {
                ev.todo_id = None;
            }
        if let Some(pid) = ev.recurrence_parent_id.as_deref()
            && (pid == ev.id || !surviving_recurring_ids.contains(pid))
        {
            ev.recurrence_parent_id = None;
            ev.original_start_date = None;
        }
    }
    for td in final_todos.values_mut() {
        if let Some(eid) = td.scheduled_event_id.as_deref()
            && !final_events.contains_key(eid) {
                td.scheduled_event_id = None;
            }
    }

    let mut events: Vec<CalendarEvent> = final_events.into_values().collect();
    let mut todos: Vec<TodoItem> = final_todos.into_values().collect();
    sort_events_canonical(&mut events);
    sort_todos_canonical(&mut todos);

    let prefs = match diff.newer_side {
        SyncSide::Local => local_prefs.clone(),
        SyncSide::Remote => {
            let mut p = remote.data.prefs.clone();
            p.clipflow_data_dir = local_prefs.clipflow_data_dir.clone();
            p
        }
    };

    ResolvedSyncData {
        events,
        todos,
        prefs,
    }
}

// ───────────────────────── Unit Tests ─────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::build_backup_envelope;
    use crate::model::{CalendarColor, PrepKind, Recurrence};
    use chrono::NaiveDate;

    fn d(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn mk_ev(
        id: &str,
        title: &str,
        date: NaiveDate,
        start_min: u16,
        end_min: u16,
    ) -> CalendarEvent {
        CalendarEvent {
            id: id.to_string(),
            title: title.to_string(),
            notes: String::new(),
            start_date: date,
            end_date: date,
            all_day: false,
            start_min,
            end_min,
            color: CalendarColor::Sky,
            recurrence: Recurrence::None,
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

    fn mk_allday(id: &str, title: &str, date: NaiveDate) -> CalendarEvent {
        let mut ev = mk_ev(id, title, date, 0, 0);
        ev.all_day = true;
        ev
    }

    fn mk_todo(id: &str, title: &str, due: Option<NaiveDate>) -> TodoItem {
        TodoItem {
            id: id.to_string(),
            title: title.to_string(),
            notes: String::new(),
            due_date: due,
            priority: 1,
            color: CalendarColor::Amber,
            completed: false,
            scheduled_event_id: None,
            created_at_ms: 1_700_000_000_000,
        }
    }

    fn mk_remote(
        events: Vec<CalendarEvent>,
        todos: Vec<TodoItem>,
        exported_at: &str,
    ) -> BackupEnvelope {
        let mut env =
            build_backup_envelope(&events, &todos, &AppPrefs::default(), "Remote-Phone").unwrap();
        env.exported_at = exported_at.to_string();
        env
    }

    #[test]
    fn clean_three_way_auto_merge_preserves_adds_and_honors_delete() {
        let day = d(2026, 12, 25);
        let ev_keep = mk_ev("ev-base-keep", "Daily Standup", day, 9 * 60, 9 * 60 + 30);
        let ev_del = mk_ev("ev-base-del", "Old Sync", day, 11 * 60, 12 * 60);
        let base = SyncBaseSnapshot {
            rev: 5,
            events: vec![ev_keep.clone(), ev_del.clone()],
            todos: vec![],
        };

        // Local adds morning event; untouched base events remain.
        let ev_local_add = mk_ev("ev-local-am", "Morning Run", day, 7 * 60, 8 * 60);
        let local_events = vec![ev_keep.clone(), ev_del.clone(), ev_local_add.clone()];

        // Remote adds evening event and deletes ev-base-del.
        let ev_remote_add = mk_ev("ev-remote-pm", "Dinner", day, 19 * 60, 20 * 60);
        let remote = mk_remote(
            vec![ev_keep.clone(), ev_remote_add.clone()],
            vec![],
            "2026-12-25T10:00:00Z",
        );

        let report = compute_sync_diff(
            Some(&base),
            &local_events,
            &[],
            1_700_000_000,
            &remote,
            6,
            5,
        );
        assert!(report.has_base);
        assert!(!report.remote_rolled_back);
        assert!(report.can_auto_merge);
        assert_eq!(report.summary.conflicts_count, 0);
        assert_eq!(report.summary.local_added, 1);
        assert_eq!(report.summary.remote_added, 1);
        assert_eq!(report.summary.remote_deleted, 1);

        let resolved = apply_sync_resolution(
            Some(&base),
            &local_events,
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &ResolutionRequest::default(),
        );
        let ids: Vec<&str> = resolved.events.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["ev-local-am", "ev-base-keep", "ev-remote-pm"]);
        assert!(!ids.contains(&"ev-base-del"));
    }

    #[test]
    fn exact_time_collision_different_titles_defaults_keep_both_and_resolves_all_choices() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 2,
            events: vec![],
            todos: vec![],
        };
        let ev_l = mk_ev("ev-l", "Dentist", day, 14 * 60, 15 * 60);
        let ev_r = mk_ev("ev-r", "Design Review", day, 14 * 60, 15 * 60);
        let remote = mk_remote(vec![ev_r.clone()], vec![], "2026-12-25T10:00:00Z");

        let report = compute_sync_diff(
            Some(&base),
            std::slice::from_ref(&ev_l),
            &[],
            1_700_000_000,
            &remote,
            3,
            2,
        );
        assert!(!report.can_auto_merge);
        assert_eq!(report.event_conflicts.len(), 1);
        let c = &report.event_conflicts[0];
        assert_eq!(c.conflict_id, "ev:time:ev-l|ev-r");
        assert_eq!(c.kind, EventConflictKind::ExactTimeCollision);
        assert_eq!(c.default_choice, ConflictResolutionChoice::KeepBoth);
        assert!(report.safe_changes.is_empty());

        // Default -> KeepBoth
        let res_both = apply_sync_resolution(
            Some(&base),
            std::slice::from_ref(&ev_l),
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &ResolutionRequest::default(),
        );
        assert_eq!(res_both.events.len(), 2);

        // KeepLocal
        let mut req_l = ResolutionRequest::default();
        req_l
            .choices
            .insert(c.conflict_id.clone(), ConflictResolutionChoice::KeepLocal);
        let res_l = apply_sync_resolution(
            Some(&base),
            std::slice::from_ref(&ev_l),
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &req_l,
        );
        assert_eq!(res_l.events.len(), 1);
        assert_eq!(res_l.events[0].id, "ev-l");

        // KeepRemote
        let mut req_r = ResolutionRequest::default();
        req_r
            .choices
            .insert(c.conflict_id.clone(), ConflictResolutionChoice::KeepRemote);
        let res_r = apply_sync_resolution(
            Some(&base),
            &[ev_l],
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &req_r,
        );
        assert_eq!(res_r.events.len(), 1);
        assert_eq!(res_r.events[0].id, "ev-r");
    }

    #[test]
    fn overlapping_but_different_times_are_not_flagged_decision_b() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![],
            todos: vec![],
        };
        let ev_l = mk_ev("ev-l", "Call A", day, 14 * 60, 15 * 60);
        let ev_r = mk_ev("ev-r", "Call B", day, 14 * 60 + 30, 15 * 60 + 30);
        let remote = mk_remote(vec![ev_r], vec![], "2026-12-25T10:00:00Z");

        let report = compute_sync_diff(
            Some(&base),
            &[ev_l],
            &[],
            1_700_000_000,
            &remote,
            2,
            1,
        );
        assert!(report.can_auto_merge);
        assert!(report.event_conflicts.is_empty());
        assert_eq!(report.summary.local_added, 1);
        assert_eq!(report.summary.remote_added, 1);
    }

    #[test]
    fn duplicate_event_exact_time_same_title_defaults_to_newer_side_and_deduplicates() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 4,
            events: vec![],
            todos: vec![],
        };
        let mut ev_l = mk_ev("ev-l", "  Team   Sync ", day, 14 * 60, 15 * 60);
        ev_l.notes = "local notes".to_string();
        let mut ev_r = mk_ev("ev-r", "team sync", day, 14 * 60, 15 * 60);
        ev_r.notes = "remote notes".to_string();

        // Remote timestamp = 2026-12-25T10:00:00Z (1798192800); local_last_edit_ts is newer!
        let remote_ts = DateTime::parse_from_rfc3339("2026-12-25T10:00:00Z")
            .unwrap()
            .timestamp();
        let remote = mk_remote(vec![ev_r.clone()], vec![], "2026-12-25T10:00:00Z");

        let report_local_newer = compute_sync_diff(
            Some(&base),
            &[ev_l.clone()],
            &[],
            remote_ts + 60,
            &remote,
            5,
            4,
        );
        assert_eq!(report_local_newer.newer_side, SyncSide::Local);
        assert!(!report_local_newer.can_auto_merge);
        assert_eq!(report_local_newer.event_conflicts.len(), 1);
        let c = &report_local_newer.event_conflicts[0];
        assert_eq!(c.conflict_id, "ev:dup:ev-l|ev-r");
        assert_eq!(c.kind, EventConflictKind::DuplicateEvent);
        assert_eq!(c.default_choice, ConflictResolutionChoice::KeepLocal);

        let resolved = apply_sync_resolution(
            Some(&base),
            &[ev_l.clone()],
            &[],
            &AppPrefs::default(),
            &remote,
            &report_local_newer,
            &ResolutionRequest::default(),
        );
        assert_eq!(resolved.events.len(), 1);
        assert_eq!(resolved.events[0].id, "ev-l");
        assert_eq!(resolved.events[0].notes, "local notes");

        // When remote is newer -> default_choice == KeepRemote
        let report_remote_newer = compute_sync_diff(
            Some(&base),
            &[ev_l],
            &[],
            remote_ts - 60,
            &remote,
            5,
            4,
        );
        assert_eq!(report_remote_newer.newer_side, SyncSide::Remote);
        assert_eq!(
            report_remote_newer.event_conflicts[0].default_choice,
            ConflictResolutionChoice::KeepRemote
        );
    }

    #[test]
    fn all_day_different_titles_not_flagged_and_same_title_is_duplicate() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![],
            todos: vec![],
        };

        // Different titles -> NOT flagged
        let l1 = mk_allday("ad-l1", "Christmas", day);
        let r1 = mk_allday("ad-r1", "Company Holiday", day);
        let remote1 = mk_remote(vec![r1], vec![], "2026-12-25T10:00:00Z");
        let rep1 = compute_sync_diff(Some(&base), &[l1], &[], 0, &remote1, 2, 1);
        assert!(rep1.can_auto_merge);
        assert!(rep1.event_conflicts.is_empty());

        // Identical normalized title -> DuplicateEvent
        let l2 = mk_allday("ad-l2", " Christmas ", day);
        let r2 = mk_allday("ad-r2", "christmas", day);
        let remote2 = mk_remote(vec![r2], vec![], "2026-12-25T10:00:00Z");
        let rep2 = compute_sync_diff(Some(&base), &[l2], &[], 0, &remote2, 2, 1);
        assert!(!rep2.can_auto_merge);
        assert_eq!(rep2.event_conflicts.len(), 1);
        assert_eq!(
            rep2.event_conflicts[0].kind,
            EventConflictKind::DuplicateEvent
        );
        assert_eq!(rep2.event_conflicts[0].conflict_id, "ev:dup:ad-l2|ad-r2");
    }

    #[test]
    fn untouched_pair_sharing_slot_in_base_has_zero_false_alarm() {
        let day = d(2026, 12, 25);
        let ev_a = mk_ev("ev-a", "Slot A", day, 14 * 60, 15 * 60);
        let ev_b = mk_ev("ev-b", "Slot B", day, 14 * 60, 15 * 60);
        let base = SyncBaseSnapshot {
            rev: 3,
            events: vec![ev_a.clone(), ev_b.clone()],
            todos: vec![],
        };
        let ev_local_other = mk_ev("ev-l-other", "Morning", day, 8 * 60, 9 * 60);
        let ev_remote_other = mk_ev("ev-r-other", "Evening", day, 20 * 60, 21 * 60);
        let remote = mk_remote(
            vec![ev_a.clone(), ev_b.clone(), ev_remote_other],
            vec![],
            "2026-12-25T10:00:00Z",
        );

        let report = compute_sync_diff(
            Some(&base),
            &[ev_a, ev_b, ev_local_other],
            &[],
            0,
            &remote,
            4,
            3,
        );
        assert!(report.can_auto_merge);
        assert!(report.event_conflicts.is_empty());
    }

    #[test]
    fn both_modified_same_id_reports_changed_fields_and_newer_default() {
        let day = d(2026, 12, 25);
        let base_ev = mk_ev("ev-1", "Original", day, 10 * 60, 11 * 60);
        let base = SyncBaseSnapshot {
            rev: 7,
            events: vec![base_ev.clone()],
            todos: vec![],
        };

        let mut local_ev = base_ev.clone();
        local_ev.title = "Local Title".to_string();
        local_ev.start_min = 10 * 60 + 30;
        local_ev.end_min = 11 * 60 + 30;

        let mut remote_ev = base_ev;
        remote_ev.title = "Remote Title".to_string();
        remote_ev.start_min = 11 * 60;
        remote_ev.end_min = 12 * 60;

        let remote = mk_remote(vec![remote_ev], vec![], "2026-12-25T10:00:00Z");
        let report = compute_sync_diff(Some(&base), &[local_ev.clone()], &[], 0, &remote, 8, 7);

        assert!(!report.can_auto_merge);
        assert_eq!(report.newer_side, SyncSide::Remote);
        assert_eq!(report.event_conflicts.len(), 1);
        let c = &report.event_conflicts[0];
        assert_eq!(c.conflict_id, "ev:mod:ev-1");
        assert_eq!(c.kind, EventConflictKind::BothModified);
        assert_eq!(c.changed_fields, vec!["title", "time"]);
        assert_eq!(c.default_choice, ConflictResolutionChoice::KeepRemote);

        // KeepBoth on same-id BothModified assigns a deterministic non-colliding ID to remote copy
        let mut req = ResolutionRequest::default();
        req.choices
            .insert(c.conflict_id.clone(), ConflictResolutionChoice::KeepBoth);
        let resolved = apply_sync_resolution(
            Some(&base),
            &[local_ev],
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &req,
        );
        assert_eq!(resolved.events.len(), 2);
        assert!(resolved.events.iter().any(|e| e.id == "ev-1"));
        assert!(resolved.events.iter().any(|e| e.id == "ev-1-remote"));
    }

    #[test]
    fn edit_delete_conflict_respects_newer_side_and_choices() {
        let day = d(2026, 12, 25);
        let base_ev = mk_ev("ev-ed", "Standup", day, 9 * 60, 9 * 60 + 30);
        let base = SyncBaseSnapshot {
            rev: 2,
            events: vec![base_ev.clone()],
            todos: vec![],
        };
        let mut local_edited = base_ev;
        local_edited.notes = "Updated agenda".to_string();

        let remote_ts = DateTime::parse_from_rfc3339("2026-12-25T10:00:00Z")
            .unwrap()
            .timestamp();
        let remote = mk_remote(vec![], vec![], "2026-12-25T10:00:00Z");

        // Local is newer -> default KeepLocal
        let rep_local = compute_sync_diff(
            Some(&base),
            &[local_edited.clone()],
            &[],
            remote_ts + 30,
            &remote,
            3,
            2,
        );
        assert!(!rep_local.can_auto_merge);
        assert_eq!(rep_local.event_conflicts.len(), 1);
        assert_eq!(rep_local.event_conflicts[0].conflict_id, "ev:ed:ev-ed");
        assert_eq!(
            rep_local.event_conflicts[0].kind,
            EventConflictKind::EditDelete
        );
        assert_eq!(rep_local.event_conflicts[0].changed_fields, vec!["notes"]);
        assert_eq!(
            rep_local.event_conflicts[0].default_choice,
            ConflictResolutionChoice::KeepLocal
        );

        // Remote is newer -> default Delete
        let rep_remote = compute_sync_diff(
            Some(&base),
            &[local_edited.clone()],
            &[],
            remote_ts - 30,
            &remote,
            3,
            2,
        );
        assert_eq!(
            rep_remote.event_conflicts[0].default_choice,
            ConflictResolutionChoice::Delete
        );
        let resolved_del = apply_sync_resolution(
            Some(&base),
            &[local_edited],
            &[],
            &AppPrefs::default(),
            &remote,
            &rep_remote,
            &ResolutionRequest::default(),
        );
        assert!(resolved_del.events.is_empty());
    }

    #[test]
    fn remote_rolled_back_disables_auto_merge_even_with_zero_conflicts() {
        let day = d(2026, 12, 25);
        let ev = mk_ev("ev-1", "Shared", day, 9 * 60, 10 * 60);
        let base = SyncBaseSnapshot {
            rev: 10,
            events: vec![ev.clone()],
            todos: vec![],
        };
        let remote = mk_remote(vec![ev.clone()], vec![], "2026-12-25T10:00:00Z");

        let report = compute_sync_diff(Some(&base), &[ev], &[], 0, &remote, 7, 10);
        assert!(report.remote_rolled_back);
        assert_eq!(report.summary.conflicts_count, 0);
        assert!(!report.can_auto_merge);
    }

    #[test]
    fn two_way_fallback_detects_same_id_diff_and_exact_time_collision() {
        let day = d(2026, 12, 25);
        let mut l_shared = mk_ev("ev-shared", "Shared L", day, 9 * 60, 10 * 60);
        l_shared.color = CalendarColor::Mint;
        let r_shared = mk_ev("ev-shared", "Shared R", day, 9 * 60, 10 * 60);

        let l_col = mk_ev("ev-l-col", "Lunch A", day, 12 * 60, 13 * 60);
        let r_col = mk_ev("ev-r-col", "Lunch B", day, 12 * 60, 13 * 60);
        let l_only = mk_ev("ev-l-safe", "Gym", day, 18 * 60, 19 * 60);

        let remote = mk_remote(vec![r_shared, r_col], vec![], "2026-12-25T10:00:00Z");
        let report = compute_sync_diff(
            None,
            &[l_shared, l_col, l_only],
            &[],
            0,
            &remote,
            4,
            0,
        );
        assert!(!report.has_base);
        assert!(!report.can_auto_merge);
        assert_eq!(report.event_conflicts.len(), 2);
        assert_eq!(report.event_conflicts[0].conflict_id, "ev:mod:ev-shared");
        assert_eq!(
            report.event_conflicts[0].kind,
            EventConflictKind::BothModified
        );
        assert_eq!(
            report.event_conflicts[1].conflict_id,
            "ev:time:ev-l-col|ev-r-col"
        );
        assert_eq!(
            report.event_conflicts[1].kind,
            EventConflictKind::ExactTimeCollision
        );
        assert_eq!(report.safe_changes.len(), 1);
        assert_eq!(report.safe_changes[0].change_id, "safe:ev:add:local:ev-l-safe");
    }

    #[test]
    fn resolution_cleans_up_broken_event_todo_links_and_detects_duplicate_todo() {
        let day = d(2026, 12, 25);
        let mut ev_linked = mk_ev("ev-linked", "Write Spec", day, 10 * 60, 11 * 60);
        ev_linked.todo_id = Some("td-dropped".to_string());
        let mut td_dropped = mk_todo("td-dropped", "Write Spec", Some(day));
        td_dropped.scheduled_event_id = Some("ev-linked".to_string());

        let mut td_kept = mk_todo("td-kept", "Review PR", Some(day));
        td_kept.scheduled_event_id = Some("ev-dropped".to_string());
        let mut ev_dropped = mk_ev("ev-dropped", "Review PR", day, 15 * 60, 16 * 60);
        ev_dropped.todo_id = Some("td-kept".to_string());

        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![ev_linked.clone(), ev_dropped.clone()],
            todos: vec![td_dropped.clone(), td_kept.clone()],
        };

        // Local adds a todo; Remote adds duplicate todo with same title & due_date;
        // Remote deletes td-dropped (safe) & Local deletes ev-dropped (safe).
        let td_dup_l = mk_todo("td-dup-l", "Buy Milk", Some(day));
        let td_dup_r = mk_todo("td-dup-r", "  buy   milk ", Some(day));

        let local_events = vec![ev_linked.clone()];
        let local_todos = vec![td_dropped.clone(), td_kept.clone(), td_dup_l.clone()];
        let remote = mk_remote(
            vec![ev_linked.clone(), ev_dropped.clone()],
            vec![td_kept.clone(), td_dup_r.clone()],
            "2026-12-25T10:00:00Z",
        );

        let report = compute_sync_diff(
            Some(&base),
            &local_events,
            &local_todos,
            0,
            &remote,
            2,
            1,
        );
        assert!(!report.can_auto_merge);
        assert_eq!(report.todo_conflicts.len(), 1);
        assert_eq!(report.todo_conflicts[0].kind, TodoConflictKind::DuplicateTodo);
        assert_eq!(
            report.todo_conflicts[0].conflict_id,
            "td:dup:td-dup-l|td-dup-r"
        );

        let resolved = apply_sync_resolution(
            Some(&base),
            &local_events,
            &local_todos,
            &AppPrefs::default(),
            &remote,
            &report,
            &ResolutionRequest::default(),
        );
        // ev-linked survived, td-dropped was safely deleted -> ev-linked.todo_id cleared!
        let ev_l_res = resolved
            .events
            .iter()
            .find(|e| e.id == "ev-linked")
            .expect("ev-linked kept");
        assert_eq!(ev_l_res.todo_id, None);
        // td-kept survived, ev-dropped was safely deleted -> td-kept.scheduled_event_id cleared!
        let td_k_res = resolved
            .todos
            .iter()
            .find(|t| t.id == "td-kept")
            .expect("td-kept kept");
        assert_eq!(td_k_res.scheduled_event_id, None);
        // Duplicate todo deduplicated to newer side (remote: td-dup-r)
        assert!(resolved.todos.iter().any(|t| t.id == "td-dup-r"));
        assert!(!resolved.todos.iter().any(|t| t.id == "td-dup-l"));
    }

    #[test]
    fn excluded_safe_changes_and_global_overrides_behave_cleanly() {
        let day = d(2026, 12, 25);
        let ev_base = mk_ev("ev-base", "Base Title", day, 9 * 60, 10 * 60);
        let ev_to_del = mk_ev("ev-del", "Keep Me", day, 11 * 60, 12 * 60);
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![ev_base.clone(), ev_to_del.clone()],
            todos: vec![],
        };

        let mut ev_remote_mod = ev_base.clone();
        ev_remote_mod.title = "Remote Modified".to_string();
        let ev_remote_add = mk_ev("ev-r-add", "Unwanted Remote Add", day, 16 * 60, 17 * 60);

        let local_prefs = AppPrefs {
            clipflow_data_dir: Some("C:\\LocalClip".to_string()),
            dark_mode: false,
            ..Default::default()
        };

        let mut remote = mk_remote(
            vec![ev_remote_mod, ev_remote_add],
            vec![],
            "2026-12-25T10:00:00Z",
        );
        remote.data.prefs.dark_mode = true;

        let report = compute_sync_diff(
            Some(&base),
            &[ev_base.clone(), ev_to_del.clone()],
            &[],
            0,
            &remote,
            2,
            1,
        );
        assert!(report.can_auto_merge);
        assert_eq!(report.safe_changes.len(), 3);

        // Exclude all 3 remote safe changes -> local state preserved!
        let mut req_excl = ResolutionRequest::default();
        for sc in &report.safe_changes {
            req_excl.excluded_safe_ids.insert(sc.change_id.clone());
        }
        let res_excl = apply_sync_resolution(
            Some(&base),
            &[ev_base.clone(), ev_to_del.clone()],
            &[],
            &local_prefs,
            &remote,
            &report,
            &req_excl,
        );
        assert_eq!(res_excl.events.len(), 2);
        assert_eq!(
            res_excl
                .events
                .iter()
                .find(|e| e.id == "ev-base")
                .unwrap()
                .title,
            "Base Title"
        );
        assert!(res_excl.events.iter().any(|e| e.id == "ev-del"));
        assert_eq!(
            res_excl.prefs.clipflow_data_dir.as_deref(),
            Some("C:\\LocalClip")
        );

        // UseAllRemote preserves clipflow_data_dir
        let req_remote = ResolutionRequest {
            global_override: Some(GlobalResolutionOverride::UseAllRemote),
            ..ResolutionRequest::default()
        };
        let res_remote = apply_sync_resolution(
            Some(&base),
            &[ev_base.clone(), ev_to_del.clone()],
            &[],
            &local_prefs,
            &remote,
            &report,
            &req_remote,
        );
        assert!(res_remote.prefs.dark_mode);
        assert_eq!(
            res_remote.prefs.clipflow_data_dir.as_deref(),
            Some("C:\\LocalClip")
        );
        assert!(res_remote.events.iter().any(|e| e.id == "ev-r-add"));

        // UseAllLocal keeps local events & prefs intact
        let req_local = ResolutionRequest {
            global_override: Some(GlobalResolutionOverride::UseAllLocal),
            ..ResolutionRequest::default()
        };
        let res_local = apply_sync_resolution(
            Some(&base),
            &[ev_base, ev_to_del],
            &[],
            &local_prefs,
            &remote,
            &report,
            &req_local,
        );
        assert!(!res_local.prefs.dark_mode);
        assert_eq!(res_local.events.len(), 2);
    }

    #[test]
    fn rescheduled_event_collides_with_added_event_and_same_device_pair_has_no_false_alarm() {
        let day = d(2026, 12, 25);
        let ev_r_orig = mk_ev("ev-r-move", "Client Sync", day, 10 * 60, 11 * 60);
        let base = SyncBaseSnapshot {
            rev: 3,
            events: vec![ev_r_orig.clone()],
            todos: vec![],
        };

        // Case A: Local adds ev-l-new at 14:00-15:00 while Remote moves ev-r-move to 14:00-15:00 -> ExactTimeCollision!
        let ev_l_new = mk_ev("ev-l-new", "Dentist", day, 14 * 60, 15 * 60);
        let mut ev_r_moved = ev_r_orig.clone();
        ev_r_moved.start_min = 14 * 60;
        ev_r_moved.end_min = 15 * 60;
        let remote_a = mk_remote(vec![ev_r_moved], vec![], "2026-12-25T10:00:00Z");

        let rep_a = compute_sync_diff(
            Some(&base),
            &[ev_r_orig.clone(), ev_l_new],
            &[],
            0,
            &remote_a,
            4,
            3,
        );
        assert!(!rep_a.can_auto_merge);
        assert_eq!(rep_a.event_conflicts.len(), 1);
        assert_eq!(
            rep_a.event_conflicts[0].conflict_id,
            "ev:time:ev-l-new|ev-r-move"
        );
        assert_eq!(
            rep_a.event_conflicts[0].kind,
            EventConflictKind::ExactTimeCollision
        );

        // Case B: Local intentionally adds TWO events at 14:00-15:00 on the same device (remote didn't touch 14:00) -> zero false alarm!
        let ev_l1 = mk_ev("ev-l-1", "Task 1", day, 14 * 60, 15 * 60);
        let ev_l2 = mk_ev("ev-l-2", "Task 2", day, 14 * 60, 15 * 60);
        let remote_b = mk_remote(vec![ev_r_orig.clone()], vec![], "2026-12-25T10:00:00Z");
        let rep_b = compute_sync_diff(
            Some(&base),
            &[ev_r_orig, ev_l1, ev_l2],
            &[],
            0,
            &remote_b,
            4,
            3,
        );
        assert!(rep_b.can_auto_merge);
        assert!(rep_b.event_conflicts.is_empty());
    }

    #[test]
    fn duplicate_event_pairs_before_exact_time_collision_in_same_slot() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![],
            todos: vec![],
        };
        let l1 = mk_ev("ev-l1", "Standup", day, 14 * 60, 15 * 60);
        let l2 = mk_ev("ev-l2", "Code Review", day, 14 * 60, 15 * 60);
        let r1 = mk_ev("ev-r1", "Design Sync", day, 14 * 60, 15 * 60);
        let r2 = mk_ev("ev-r2", " standup ", day, 14 * 60, 15 * 60);
        let remote = mk_remote(vec![r1, r2], vec![], "2026-12-25T10:00:00Z");

        let report = compute_sync_diff(Some(&base), &[l1, l2], &[], 0, &remote, 2, 1);
        assert!(!report.can_auto_merge);
        assert_eq!(report.event_conflicts.len(), 2);
        assert!(report.event_conflicts.iter().any(|c| {
            c.conflict_id == "ev:dup:ev-l1|ev-r2" && c.kind == EventConflictKind::DuplicateEvent
        }));
        assert!(report.event_conflicts.iter().any(|c| {
            c.conflict_id == "ev:time:ev-l2|ev-r1"
                && c.kind == EventConflictKind::ExactTimeCollision
        }));
        assert!(report.safe_changes.is_empty());
    }

    #[test]
    fn untitled_events_same_slot_fall_through_to_exact_time_collision_not_duplicate() {
        let day = d(2026, 12, 25);
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![],
            todos: vec![],
        };
        let l_ev = mk_ev("ev-l-blank", "", day, 14 * 60, 15 * 60);
        let r_ev = mk_ev("ev-r-blank", "   ", day, 14 * 60, 15 * 60);
        let remote = mk_remote(vec![r_ev], vec![], "2026-12-25T10:00:00Z");

        let report = compute_sync_diff(Some(&base), std::slice::from_ref(&l_ev), &[], 0, &remote, 2, 1);
        assert!(!report.can_auto_merge);
        assert_eq!(report.event_conflicts.len(), 1);
        let c = &report.event_conflicts[0];
        assert_eq!(c.conflict_id, "ev:time:ev-l-blank|ev-r-blank");
        assert_eq!(c.kind, EventConflictKind::ExactTimeCollision);
        assert_eq!(c.default_choice, ConflictResolutionChoice::KeepBoth);

        let resolved = apply_sync_resolution(
            Some(&base),
            &[l_ev],
            &[],
            &AppPrefs::default(),
            &remote,
            &report,
            &ResolutionRequest::default(),
        );
        assert_eq!(resolved.events.len(), 2);

        // Two untitled all-day events also must not silently deduplicate via DuplicateEvent.
        let l_ad = mk_allday("ad-l-blank", "", day);
        let r_ad = mk_allday("ad-r-blank", "   ", day);
        let remote_ad = mk_remote(vec![r_ad], vec![], "2026-12-25T10:00:00Z");
        let rep_ad = compute_sync_diff(Some(&base), &[l_ad], &[], 0, &remote_ad, 2, 1);
        assert!(rep_ad.can_auto_merge);
        assert!(rep_ad.event_conflicts.is_empty());
        assert_eq!(rep_ad.safe_changes.len(), 2);
    }

    #[test]
    fn two_way_fallback_without_base_blocks_auto_merge_when_unilateral_changes_exist() {
        let day = d(2026, 12, 25);
        let ev_shared = mk_ev("ev-shared", "Standup", day, 9 * 60, 10 * 60);
        let ev_remote_only = mk_ev("ev-r-only", "Deleted Locally?", day, 15 * 60, 16 * 60);

        // Unilateral item without base cannot distinguish deletion vs addition -> must NOT auto-merge
        let remote_diff = mk_remote(
            vec![ev_shared.clone(), ev_remote_only],
            vec![],
            "2026-12-25T10:00:00Z",
        );
        let rep_diff = compute_sync_diff(
            None,
            std::slice::from_ref(&ev_shared),
            &[],
            0,
            &remote_diff,
            5,
            4,
        );
        assert!(!rep_diff.has_base);
        assert!(rep_diff.event_conflicts.is_empty());
        assert_eq!(rep_diff.safe_changes.len(), 1);
        assert!(!rep_diff.can_auto_merge);

        // Identical datasets without base (safe_changes empty) may still auto-merge cleanly
        let remote_same = mk_remote(vec![ev_shared.clone()], vec![], "2026-12-25T10:00:00Z");
        let rep_same = compute_sync_diff(None, &[ev_shared], &[], 0, &remote_same, 5, 4);
        assert!(!rep_same.has_base);
        assert!(rep_same.safe_changes.is_empty());
        assert!(rep_same.can_auto_merge);
    }

    #[test]
    fn exact_time_collision_rejecting_rescheduled_existing_event_restores_pre_move_slot() {
        let day = d(2026, 12, 25);
        let ev_r_orig = mk_ev("ev-r-move", "Client Sync", day, 10 * 60, 11 * 60);
        let ev_l_orig = mk_ev("ev-l-move", "Design Review", day, 9 * 60, 10 * 60);
        let base = SyncBaseSnapshot {
            rev: 3,
            events: vec![ev_r_orig.clone(), ev_l_orig.clone()],
            todos: vec![],
        };

        // Case 1: Local adds ev-l-new at 14:00-15:00 while Remote moves pre-existing ev-r-move from 10:00 to 14:00.
        // User chooses KeepLocal -> ev-l-new stays at 14:00 AND ev-r-move is restored to 10:00-11:00 (NOT deleted!).
        let ev_l_new = mk_ev("ev-l-new", "Dentist", day, 14 * 60, 15 * 60);
        let mut ev_r_moved = ev_r_orig.clone();
        ev_r_moved.start_min = 14 * 60;
        ev_r_moved.end_min = 15 * 60;
        let local_1 = vec![ev_r_orig.clone(), ev_l_orig.clone(), ev_l_new.clone()];
        let remote_1 = mk_remote(
            vec![ev_r_moved, ev_l_orig.clone()],
            vec![],
            "2026-12-25T10:00:00Z",
        );

        let rep_1 = compute_sync_diff(Some(&base), &local_1, &[], 0, &remote_1, 4, 3);
        assert_eq!(rep_1.event_conflicts.len(), 1);
        let cid_1 = rep_1.event_conflicts[0].conflict_id.clone();
        assert_eq!(
            rep_1.event_conflicts[0].kind,
            EventConflictKind::ExactTimeCollision
        );

        let mut req_keep_local = ResolutionRequest::default();
        req_keep_local
            .choices
            .insert(cid_1, ConflictResolutionChoice::KeepLocal);
        let res_1 = apply_sync_resolution(
            Some(&base),
            &local_1,
            &[],
            &AppPrefs::default(),
            &remote_1,
            &rep_1,
            &req_keep_local,
        );
        assert!(res_1.events.iter().any(|e| e.id == "ev-l-new" && e.start_min == 14 * 60));
        let restored_r = res_1
            .events
            .iter()
            .find(|e| e.id == "ev-r-move")
            .expect("pre-existing rescheduled remote event must not be deleted");
        assert_eq!(restored_r.start_min, 10 * 60);
        assert_eq!(restored_r.end_min, 11 * 60);

        // Case 2 (symmetric): Local moves pre-existing ev-l-move from 09:00 to 16:00 while Remote adds ev-r-new at 16:00.
        // User chooses KeepRemote -> ev-r-new stays at 16:00 AND ev-l-move is restored to 09:00-10:00!
        let mut ev_l_moved = ev_l_orig.clone();
        ev_l_moved.start_min = 16 * 60;
        ev_l_moved.end_min = 17 * 60;
        let ev_r_new = mk_ev("ev-r-new", "Gym", day, 16 * 60, 17 * 60);
        let local_2 = vec![ev_r_orig.clone(), ev_l_moved];
        let remote_2 = mk_remote(
            vec![ev_r_orig, ev_l_orig, ev_r_new],
            vec![],
            "2026-12-25T10:00:00Z",
        );

        let rep_2 = compute_sync_diff(Some(&base), &local_2, &[], 0, &remote_2, 4, 3);
        assert_eq!(rep_2.event_conflicts.len(), 1);
        let cid_2 = rep_2.event_conflicts[0].conflict_id.clone();

        let mut req_keep_remote = ResolutionRequest::default();
        req_keep_remote
            .choices
            .insert(cid_2, ConflictResolutionChoice::KeepRemote);
        let res_2 = apply_sync_resolution(
            Some(&base),
            &local_2,
            &[],
            &AppPrefs::default(),
            &remote_2,
            &rep_2,
            &req_keep_remote,
        );
        assert!(res_2.events.iter().any(|e| e.id == "ev-r-new" && e.start_min == 16 * 60));
        let restored_l = res_2
            .events
            .iter()
            .find(|e| e.id == "ev-l-move")
            .expect("pre-existing rescheduled local event must not be deleted");
        assert_eq!(restored_l.start_min, 9 * 60);
        assert_eq!(restored_l.end_min, 10 * 60);
    }

    #[test]
    fn disjoint_exdates_auto_merge_and_recurring_parent_pointers_reconcile() {
        use crate::model::RecurrenceRule;

        let d1 = d(2026, 12, 1);
        let d2 = d(2026, 12, 2);
        let d3 = d(2026, 12, 3);
        let d4 = d(2026, 12, 4);

        // 1. Disjoint exdates additions on the same recurring master auto-merge with 0 conflicts
        let mut base_master = mk_ev("rec-m", "Standup", d1, 9 * 60, 9 * 60 + 30);
        base_master.recurrence = Recurrence::Daily;
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![base_master.clone()],
            todos: vec![],
        };

        let mut local_master = base_master.clone();
        local_master.recurrence_rule = Some(RecurrenceRule {
            exdates: vec![d2],
            ..Default::default()
        });
        let mut local_ex = mk_ev("ex-l", "Standup (Moved L)", d2, 11 * 60, 11 * 60 + 30);
        local_ex.recurrence_parent_id = Some("rec-m".into());
        local_ex.original_start_date = Some(d2);

        let mut remote_master = base_master.clone();
        remote_master.recurrence_rule = Some(RecurrenceRule {
            exdates: vec![d3],
            ..Default::default()
        });
        let mut remote_ex = mk_ev("ex-r", "Standup (Moved R)", d3, 14 * 60, 14 * 60 + 30);
        remote_ex.recurrence_parent_id = Some("rec-m".into());
        remote_ex.original_start_date = Some(d3);

        let remote = mk_remote(
            vec![remote_master, remote_ex],
            vec![],
            "2026-12-01T10:00:00Z",
        );
        let rep = compute_sync_diff(
            Some(&base),
            &[local_master, local_ex],
            &[],
            0,
            &remote,
            2,
            1,
        );
        assert!(rep.can_auto_merge);
        assert!(rep.event_conflicts.is_empty());

        let resolved = apply_sync_resolution(
            Some(&base),
            &[],
            &[],
            &AppPrefs::default(),
            &remote,
            &rep,
            &ResolutionRequest::default(),
        );
        let merged_m = resolved.events.iter().find(|e| e.id == "rec-m").unwrap();
        assert_eq!(
            merged_m.recurrence_rule.as_ref().unwrap().exdates,
            vec![d2, d3]
        );
        assert!(resolved.events.iter().any(|e| e.id == "ex-l"));
        assert!(resolved.events.iter().any(|e| e.id == "ex-r"));

        // 2. Deleted master cleans up broken recurrence_parent_id on surviving exception,
        //    and KeepBoth on a conflicting master re-points remote child exception to copied master ID
        let mut m2_base = mk_ev("rec-k", "Sync", d1, 10 * 60, 11 * 60);
        m2_base.recurrence = Recurrence::Weekly;
        let mut m3_base = mk_ev("rec-del", "Old Series", d1, 15 * 60, 16 * 60);
        m3_base.recurrence = Recurrence::Weekly;
        let mut orphan_ex = mk_ev("ex-orphan", "Kept Local", d4, 15 * 60, 16 * 60);
        orphan_ex.recurrence_parent_id = Some("rec-del".into());
        orphan_ex.original_start_date = Some(d4);

        let base2 = SyncBaseSnapshot {
            rev: 2,
            events: vec![m2_base.clone(), m3_base.clone()],
            todos: vec![],
        };

        let mut m2_local = m2_base.clone();
        m2_local.title = "Sync Local".into();
        let mut m2_remote = m2_base.clone();
        m2_remote.title = "Sync Remote".into();
        let mut r_child = mk_ev("ex-r-child", "Remote Child", d4, 12 * 60, 13 * 60);
        r_child.recurrence_parent_id = Some("rec-k".into());
        r_child.original_start_date = Some(d4);

        // Local adds orphan_ex (child of rec-del); Remote deletes rec-del and adds r_child (child of rec-k)
        let remote2 = mk_remote(
            vec![m2_remote, r_child],
            vec![],
            "2026-12-01T12:00:00Z",
        );
        let rep2 = compute_sync_diff(
            Some(&base2),
            &[m2_local.clone(), m3_base.clone(), orphan_ex.clone()],
            &[],
            0,
            &remote2,
            3,
            2,
        );
        assert_eq!(rep2.event_conflicts.len(), 1);
        assert_eq!(rep2.event_conflicts[0].conflict_id, "ev:mod:rec-k");

        let mut req2 = ResolutionRequest::default();
        req2.choices
            .insert("ev:mod:rec-k".into(), ConflictResolutionChoice::KeepBoth);
        let res2 = apply_sync_resolution(
            Some(&base2),
            &[m2_local, m3_base, orphan_ex],
            &[],
            &AppPrefs::default(),
            &remote2,
            &rep2,
            &req2,
        );
        // rec-del was safely deleted -> ex-orphan survives as clean standalone event!
        let ex_orph = res2.events.iter().find(|e| e.id == "ex-orphan").unwrap();
        assert_eq!(ex_orph.recurrence_parent_id, None);
        assert_eq!(ex_orph.original_start_date, None);
        // KeepBoth renamed remote master to rec-k-remote -> remote child follows rec-k-remote!
        assert!(res2.events.iter().any(|e| e.id == "rec-k-remote"));
        let ex_rc = res2.events.iter().find(|e| e.id == "ex-r-child").unwrap();
        assert_eq!(ex_rc.recurrence_parent_id.as_deref(), Some("rec-k-remote"));
    }

    #[test]
    fn parent_converted_to_non_recurring_clears_child_exception_linkage() {
        let d1 = d(2026, 12, 1);
        let d2 = d(2026, 12, 2);

        let mut base_master = mk_ev("rec-once", "Standup", d1, 9 * 60, 9 * 60 + 30);
        base_master.recurrence = Recurrence::Daily;
        let base = SyncBaseSnapshot {
            rev: 1,
            events: vec![base_master.clone()],
            todos: vec![],
        };

        // Local adds an exception linked to rec-once
        let mut local_ex = mk_ev("ex-local", "Standup Special", d2, 11 * 60, 11 * 60 + 30);
        local_ex.recurrence_parent_id = Some("rec-once".into());
        local_ex.original_start_date = Some(d2);

        // Remote converts rec-once to Recurrence::None
        let mut remote_master = base_master.clone();
        remote_master.recurrence = Recurrence::None;
        remote_master.recurrence_rule = None;
        let remote = mk_remote(vec![remote_master], vec![], "2026-12-01T12:00:00Z");

        let rep = compute_sync_diff(
            Some(&base),
            &[base_master.clone(), local_ex.clone()],
            &[],
            0,
            &remote,
            2,
            1,
        );
        let resolved = apply_sync_resolution(
            Some(&base),
            &[base_master, local_ex],
            &[],
            &AppPrefs::default(),
            &remote,
            &rep,
            &ResolutionRequest::default(),
        );

        let master_after = resolved.events.iter().find(|e| e.id == "rec-once").unwrap();
        assert_eq!(master_after.recurrence, Recurrence::None);
        let ex_after = resolved.events.iter().find(|e| e.id == "ex-local").unwrap();
        assert_eq!(ex_after.recurrence_parent_id, None);
        assert_eq!(ex_after.original_start_date, None);
    }
}

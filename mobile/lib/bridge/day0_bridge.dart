import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:io';

import 'package:ffi/ffi.dart';

import '../models/day0_models.dart';

typedef _Day0CallNative =
    ffi.Pointer<Utf8> Function(
      ffi.Pointer<Utf8> method,
      ffi.Pointer<Utf8> payload,
    );
typedef _Day0CallDart =
    ffi.Pointer<Utf8> Function(
      ffi.Pointer<Utf8> method,
      ffi.Pointer<Utf8> payload,
    );

typedef _Day0FreeNative = ffi.Void Function(ffi.Pointer<Utf8> ptr);
typedef _Day0FreeDart = void Function(ffi.Pointer<Utf8> ptr);

/// 极薄原生 Dart FFI 1.0 桥接：零宏膨胀，直连纯 Rust `day0-core`（Android `.so` / iOS 静态库 / Windows `.dll`）。
class Day0Bridge {
  Day0Bridge._(this._call, this._free);

  final _Day0CallDart _call;
  final _Day0FreeDart _free;

  static Day0Bridge? _instance;

  static void resetForTest() {
    _instance = null;
  }

  static Day0Bridge open({String? customLibraryPath}) {
    if (_instance != null) return _instance!;
    final ffi.DynamicLibrary lib;
    if (customLibraryPath != null) {
      lib = ffi.DynamicLibrary.open(customLibraryPath);
    } else if (Platform.isAndroid) {
      lib = ffi.DynamicLibrary.open('libday0_ffi.so');
    } else if (Platform.isIOS || Platform.isMacOS) {
      lib = ffi.DynamicLibrary.process();
    } else if (Platform.isWindows) {
      lib = ffi.DynamicLibrary.open('day0_ffi.dll');
    } else {
      lib = ffi.DynamicLibrary.open('libday0_ffi.so');
    }

    final callFn = lib.lookupFunction<_Day0CallNative, _Day0CallDart>(
      'day0_call',
    );
    final freeFn = lib.lookupFunction<_Day0FreeNative, _Day0FreeDart>(
      'day0_free_string',
    );
    _instance = Day0Bridge._(callFn, freeFn);
    return _instance!;
  }

  Map<String, dynamic> invoke(String method, Map<String, dynamic> payload) {
    final payloadJson = jsonEncode(payload);
    ffi.Pointer<Utf8>? mPtr;
    ffi.Pointer<Utf8>? pPtr;
    try {
      mPtr = method.toNativeUtf8();
      pPtr = payloadJson.toNativeUtf8();
      final resPtr = _call(mPtr, pPtr);
      try {
        final jsonStr = resPtr.toDartString();
        final decoded = jsonDecode(jsonStr) as Map<String, dynamic>;
        if (decoded['ok'] == false) {
          throw StateError('day0_ffi[$method]: ${decoded['error']}');
        }
        return decoded;
      } finally {
        _free(resPtr);
      }
    } finally {
      if (mPtr != null) calloc.free(mPtr);
      if (pPtr != null) calloc.free(pPtr);
    }
  }

  // ───────────────────────── 存储生命周期与快照 ─────────────────────────

  ({int eventsRev, int todosRev, int screenTimeRev}) initDb(String dbPath) {
    final res = invoke('init_db', {'path': dbPath});
    return (
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
      screenTimeRev: (res['screen_time_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    List<CalendarEvent> events,
    List<TodoItem> todos,
    AppPrefs prefs,
    MobileUiState? mobileUiState,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
    int screenTimeRev,
  })
  snapshot() {
    final res = invoke('snapshot', const {});
    final events = ((res['events'] as List<dynamic>?) ?? const [])
        .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
        .toList();
    final todos = ((res['todos'] as List<dynamic>?) ?? const [])
        .map((t) => TodoItem.fromJson(t as Map<String, dynamic>))
        .toList();
    final prefs = AppPrefs.fromJson(res['prefs'] as Map<String, dynamic>);

    MobileUiState? mobileUiState;
    final rawUi = res['mobile_ui_state'];
    if (rawUi is Map<String, dynamic>) {
      mobileUiState = MobileUiState.fromJson(rawUi);
    } else if (rawUi is String && rawUi.trim().isNotEmpty) {
      final decoded = jsonDecode(rawUi);
      if (decoded is Map<String, dynamic>) {
        mobileUiState = MobileUiState.fromJson(decoded);
      }
    }

    return (
      events: events,
      todos: todos,
      prefs: prefs,
      mobileUiState: mobileUiState,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
      screenTimeRev: (res['screen_time_rev'] as num?)?.toInt() ?? 0,
    );
  }

  void flush() {
    invoke('flush', const {});
  }

  void shrinkMemory() {
    invoke('shrink_memory', const {});
  }

  void saveMobileUiState(MobileUiState state) {
    invoke('save_mobile_ui_state', {'state': state.toJson()});
  }

  // ───────────────────────── 日程与待办 CRUD + 撤销重做 ─────────────────────────

  ({
    TodoItem? syncedTodo,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  upsertEvent(CalendarEvent event, {bool? recordUndo, String? label}) {
    final req = <String, dynamic>{'event': event.toJson()};
    if (recordUndo != null) req['record_undo'] = recordUndo;
    if (label != null) req['label'] = label;
    final res = invoke('upsert_event', req);
    return (
      syncedTodo: res['synced_todo'] is Map<String, dynamic>
          ? TodoItem.fromJson(res['synced_todo'] as Map<String, dynamic>)
          : null,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    TodoItem? unlinkedTodo,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  deleteEvent(String id, {bool? recordUndo}) {
    final req = <String, dynamic>{'id': id};
    if (recordUndo != null) req['record_undo'] = recordUndo;
    final res = invoke('delete_event', req);
    return (
      unlinkedTodo: res['unlinked_todo'] is Map<String, dynamic>
          ? TodoItem.fromJson(res['unlinked_todo'] as Map<String, dynamic>)
          : null,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  int applyEventBatch({
    List<CalendarEvent> upserts = const [],
    List<String> deleteIds = const [],
  }) {
    final res = invoke('apply_event_batch', {
      'upserts': upserts.map((e) => e.toJson()).toList(),
      'delete_ids': deleteIds,
    });
    return (res['events_rev'] as num?)?.toInt() ?? 0;
  }

  ({
    List<CalendarEvent> events,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    String? primaryEventId,
  })
  mutateRecurringEvent({
    required String masterId,
    required DateTime occurrenceDate,
    RecurringScope scope = RecurringScope.thisOnly,
    required RecurringMutationOp op,
    CalendarEvent? event,
    String? label,
    bool recordUndo = true,
  }) {
    final req = <String, dynamic>{
      'master_id': masterId,
      'occurrence_date': formatIsoDate(dateOnly(occurrenceDate)),
      'scope': scope.toJson(),
      'op': op.toJson(),
      'record_undo': recordUndo,
    };
    if (event != null) req['event'] = event.toJson();
    if (label != null && label.trim().isNotEmpty) req['label'] = label.trim();
    final res = invoke('mutate_recurring_event', req);
    return (
      events: ((res['events'] as List<dynamic>?) ?? const [])
          .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
          .toList(),
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      primaryEventId: res['primary_event_id'] as String?,
    );
  }

  ({
    CalendarEvent? syncedEvent,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  upsertTodo(TodoItem todo, {bool? recordUndo}) {
    final req = <String, dynamic>{'todo': todo.toJson()};
    if (recordUndo != null) req['record_undo'] = recordUndo;
    final res = invoke('upsert_todo', req);
    return (
      syncedEvent: res['synced_event'] is Map<String, dynamic>
          ? CalendarEvent.fromJson(res['synced_event'] as Map<String, dynamic>)
          : null,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    String? deletedEventId,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  deleteTodo(String id, {bool? deleteLinkedEvent, bool? recordUndo}) {
    final req = <String, dynamic>{'id': id};
    if (deleteLinkedEvent != null) {
      req['delete_linked_event'] = deleteLinkedEvent;
    }
    if (recordUndo != null) req['record_undo'] = recordUndo;
    final res = invoke('delete_todo', req);
    return (
      deletedEventId: res['deleted_event_id'] as String?,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    TodoItem todo,
    CalendarEvent event,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  scheduleTodo({
    required String todoId,
    required DateTime date,
    required int startMin,
    required int endMin,
    bool? allDay,
  }) {
    final req = <String, dynamic>{
      'todo_id': todoId,
      'date': formatIsoDate(date),
      'start_min': startMin,
      'end_min': endMin,
    };
    if (allDay != null) req['all_day'] = allDay;
    final res = invoke('schedule_todo', req);
    return (
      todo: TodoItem.fromJson(res['todo'] as Map<String, dynamic>),
      event: CalendarEvent.fromJson(res['event'] as Map<String, dynamic>),
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    TodoItem todo,
    String? removedEventId,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  unscheduleTodo(String todoId) {
    final res = invoke('unschedule_todo', {'todo_id': todoId});
    return (
      todo: TodoItem.fromJson(res['todo'] as Map<String, dynamic>),
      removedEventId: res['removed_event_id'] as String?,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    TodoItem todo,
    String? removedEventId,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  convertEventToTodo(String eventId, {bool? removeEvent}) {
    final req = <String, dynamic>{'event_id': eventId};
    if (removeEvent != null) req['remove_event'] = removeEvent;
    final res = invoke('convert_event_to_todo', req);
    return (
      todo: TodoItem.fromJson(res['todo'] as Map<String, dynamic>),
      removedEventId: res['removed_event_id'] as String?,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  ({
    bool applied,
    String? label,
    List<CalendarEvent> events,
    List<TodoItem> todos,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  undo(AppLang lang) => _undoOrRedo('undo', lang);

  ({
    bool applied,
    String? label,
    List<CalendarEvent> events,
    List<TodoItem> todos,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  redo(AppLang lang) => _undoOrRedo('redo', lang);

  ({
    bool applied,
    String? label,
    List<CalendarEvent> events,
    List<TodoItem> todos,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  _undoOrRedo(String method, AppLang lang) {
    final res = invoke(method, {'lang': lang.toJson()});
    return (
      applied: (res['applied'] as bool?) ?? false,
      label: res['label'] as String?,
      events: ((res['events'] as List<dynamic>?) ?? const [])
          .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
          .toList(),
      todos: ((res['todos'] as List<dynamic>?) ?? const [])
          .map((t) => TodoItem.fromJson(t as Map<String, dynamic>))
          .toList(),
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  AppPrefs savePrefs(AppPrefs prefs) {
    final res = invoke('save_prefs', {'prefs': prefs.toJson()});
    final raw = res['prefs'];
    if (raw is Map<String, dynamic>) {
      return AppPrefs.fromJson(raw);
    }
    return prefs;
  }

  // ───────────────────────── 布局引擎与农历 ─────────────────────────

  LayoutAdaptiveResult layoutAdaptive({
    required List<DateTime> days,
    required double hourHeight,
    required double colWidth,
    required bool focusMask,
    required Set<CalendarColor> hiddenColors,
    int dayEndHour = 24,
  }) {
    final res = invoke('layout_adaptive', {
      'days': days.map(formatIsoDate).toList(),
      'hour_height': hourHeight,
      'col_width': colWidth,
      'focus_mask': focusMask,
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
      'day_end_hour': dayEndHour.clamp(24, maxDayEndHour),
    });
    return LayoutAdaptiveResult.fromJson(res);
  }

  List<MonthWeekLayout> layoutMonth({
    required int year,
    required int month,
    required bool focusMask,
    MonthSortOrder sortOrder = MonthSortOrder.time,
    Set<CalendarColor> hiddenColors = const {},
  }) {
    final res = invoke('layout_month', {
      'year': year,
      'month': month,
      'focus_mask': focusMask,
      'sort_order': sortOrder.toJson(),
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    });
    return ((res['weeks'] as List<dynamic>?) ?? const [])
        .map((w) => MonthWeekLayout.fromJson(w as Map<String, dynamic>))
        .toList();
  }

  YearCalendarIndex yearIndex({
    required int year,
    required bool focusMask,
    Set<CalendarColor> hiddenColors = const {},
  }) {
    final res = invoke('year_index', {
      'year': year,
      'focus_mask': focusMask,
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    });
    return YearCalendarIndex.fromJson(res['index'] as Map<String, dynamic>);
  }

  List<CalendarEvent> eventsForDay({
    required DateTime day,
    MonthSortOrder sortOrder = MonthSortOrder.time,
    Set<CalendarColor> hiddenColors = const {},
  }) {
    final res = invoke('events_for_day', {
      'day': formatIsoDate(day),
      'sort_order': sortOrder.toJson(),
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    });
    return ((res['events'] as List<dynamic>?) ?? const [])
        .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
        .toList();
  }

  List<String> lunarLabels(List<DateTime> days, AppLang lang) {
    final res = invoke('lunar_labels', {
      'days': days.map(formatIsoDate).toList(),
      'lang': lang.toJson(),
    });
    return ((res['labels'] as List<dynamic>?) ?? const [])
        .map((e) => e as String)
        .toList();
  }

  // ───────────────────────── 自然语言约束求解 ─────────────────────────

  ({ParsedSchedule spec, List<SlotCandidate> candidates}) parseAndSolveNl({
    required String input,
    required List<DateTime> visibleDays,
    required DateTime today,
    required int nowMins,
    required AppLang lang,
    bool? daySoft,
    bool? timeSoft,
    int? durationMins,
    int? prepMins,
    bool hasPrepOverride = false,
    PrepKind? prepKind,
    int? followupMins,
    bool hasFollowupOverride = false,
    CalendarColor? color,
    NlTargetKind? target,
    bool? allDay,
    Recurrence? recurrence,
    RecurrenceRule? recurrenceRule,
    bool hasRecurrenceRuleOverride = false,
    required Set<CalendarColor> hiddenColors,
  }) {
    final req = <String, dynamic>{
      'input': input,
      'visible_days': visibleDays.map(formatIsoDate).toList(),
      'today': formatIsoDate(today),
      'now_mins': nowMins,
      'lang': lang.toJson(),
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    };
    if (daySoft != null) req['day_soft'] = daySoft;
    if (timeSoft != null) req['time_soft'] = timeSoft;
    if (durationMins != null) req['duration_mins'] = durationMins;
    if (hasPrepOverride || prepMins != null) req['prep_mins'] = prepMins;
    if (prepKind != null) req['prep_kind'] = prepKind.toJson();
    if (hasFollowupOverride || followupMins != null) {
      req['followup_mins'] = followupMins;
    }
    if (color != null) req['color'] = color.toJson();
    if (target != null) req['target'] = target.toJson();
    if (allDay != null) req['all_day'] = allDay;
    if (recurrence != null) req['recurrence'] = recurrence.toJson();
    if (hasRecurrenceRuleOverride || recurrenceRule != null) {
      req['recurrence_rule'] = recurrenceRule?.normalized()?.toJson();
    }

    final res = invoke('parse_solve_nl', req);
    return (
      spec: ParsedSchedule.fromJson(res['spec'] as Map<String, dynamic>),
      candidates: ((res['candidates'] as List<dynamic>?) ?? const [])
          .map((c) => SlotCandidate.fromJson(c as Map<String, dynamic>))
          .toList(),
    );
  }

  ({
    List<CalendarEvent> createdEvents,
    TodoItem? createdTodo,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })
  commitNl({
    required ParsedSchedule spec,
    SlotCandidate? candidate,
    required AppLang lang,
    String? icon,
    bool solidAccent = false,
    bool striped = false,
    bool secondary = false,
  }) {
    final req = <String, dynamic>{
      'spec': spec.rawJson,
      'lang': lang.toJson(),
    };
    if (candidate != null) req['candidate'] = candidate.rawJson;
    if (icon != null) req['icon'] = icon;
    if (solidAccent) req['solid_accent'] = true;
    if (striped) req['striped'] = true;
    if (secondary) req['secondary'] = true;
    final res = invoke('commit_nl', req);
    final rawEvents =
        (res['created_events'] as List<dynamic>?) ??
        (res['created'] as List<dynamic>?) ??
        const [];
    return (
      createdEvents: rawEvents
          .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
          .toList(),
      createdTodo: res['created_todo'] is Map<String, dynamic>
          ? TodoItem.fromJson(res['created_todo'] as Map<String, dynamic>)
          : null,
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
    );
  }

  List<CalendarEvent> commitNlCandidate({
    required ParsedSchedule spec,
    required SlotCandidate candidate,
    required AppLang lang,
    String? icon,
    bool solidAccent = false,
    bool striped = false,
    bool secondary = false,
  }) {
    return commitNl(
      spec: spec,
      candidate: candidate,
      lang: lang,
      icon: icon,
      solidAccent: solidAccent,
      striped: striped,
      secondary: secondary,
    ).createdEvents;
  }

  // ───────────────────────── 备份与恢复 ─────────────────────────

  BackupConfig loadBackupConfig() {
    final res = invoke('load_backup_config', const {});
    final raw = res['config'];
    if (raw is Map<String, dynamic>) {
      return BackupConfig.fromJson(raw);
    }
    return const BackupConfig();
  }

  void saveBackupConfig(BackupConfig config) {
    invoke('save_backup_config', {'config': config.toJson()});
  }

  String backupFingerprint() {
    final res = invoke('backup_fingerprint', const {});
    return (res['fingerprint'] as String?) ?? '';
  }

  ({
    String json,
    String checksum,
    int eventsCount,
    int todosCount,
    String exportedAt,
    bool hasScreenTime,
    String? screenTimeChecksum,
  })
  backupExport({String? deviceName, bool includeScreenTime = true}) {
    final req = <String, dynamic>{'include_screen_time': includeScreenTime};
    if (deviceName != null) req['device_name'] = deviceName;
    final res = invoke('backup_export', req);
    return (
      json: (res['json'] as String?) ?? '',
      checksum: (res['checksum'] as String?) ?? '',
      eventsCount: (res['events_count'] as num?)?.toInt() ?? 0,
      todosCount: (res['todos_count'] as num?)?.toInt() ?? 0,
      exportedAt: (res['exported_at'] as String?) ?? '',
      hasScreenTime: (res['has_screen_time'] as bool?) ?? false,
      screenTimeChecksum: res['screen_time_checksum'] as String?,
    );
  }

  BackupInspectInfo backupInspect(String raw) {
    final res = invoke('backup_inspect', {'raw': raw});
    return BackupInspectInfo.fromJson(res);
  }

  ({
    int restoredEvents,
    int restoredTodos,
    String? safetyPath,
    List<CalendarEvent> events,
    List<TodoItem> todos,
    AppPrefs prefs,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
    int screenTimeRev,
    bool hasScreenTime,
  })
  backupRestore({
    required String raw,
    required RestoreMode mode,
    String? safetyBackupDir,
    String? deviceName,
  }) {
    final req = <String, dynamic>{'raw': raw, 'mode': mode.toJson()};
    if (safetyBackupDir != null) req['safety_backup_dir'] = safetyBackupDir;
    if (deviceName != null) req['device_name'] = deviceName;
    final res = invoke('backup_restore', req);
    return (
      restoredEvents: (res['restored_events'] as num?)?.toInt() ?? 0,
      restoredTodos: (res['restored_todos'] as num?)?.toInt() ?? 0,
      safetyPath: res['safety_path'] as String?,
      events: ((res['events'] as List<dynamic>?) ?? const [])
          .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
          .toList(),
      todos: ((res['todos'] as List<dynamic>?) ?? const [])
          .map((t) => TodoItem.fromJson(t as Map<String, dynamic>))
          .toList(),
      prefs: AppPrefs.fromJson(res['prefs'] as Map<String, dynamic>),
      canUndo: (res['can_undo'] as bool?) ?? false,
      canRedo: (res['can_redo'] as bool?) ?? false,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
      todosRev: (res['todos_rev'] as num?)?.toInt() ?? 0,
      screenTimeRev: (res['screen_time_rev'] as num?)?.toInt() ?? 0,
      hasScreenTime: (res['has_screen_time'] as bool?) ?? false,
    );
  }

  List<String> backupGfsPrune(
    List<BackupSnapshotSlot> slots, {
    DateTime? nowUtc,
  }) {
    final req = <String, dynamic>{
      'slots': slots.map((s) => s.toJson()).toList(),
    };
    if (nowUtc != null) {
      req['now_utc'] = nowUtc.toUtc().toIso8601String();
    }
    final res = invoke('backup_gfs_prune', req);
    return ((res['pruned_ids'] as List<dynamic>?) ?? const [])
        .map((e) => e as String)
        .toList();
  }

  int backupSaveSyncBase(int rev, {String? raw}) {
    final req = <String, dynamic>{'rev': rev};
    if (raw != null && raw.isNotEmpty) {
      req['raw'] = raw;
    }
    final res = invoke('backup_save_sync_base', req);
    final data = (res['data'] as Map<String, dynamic>?) ?? res;
    return (data['saved_rev'] as num?)?.toInt() ?? rev;
  }

  SyncDiffReport backupDiff({
    required String remoteRaw,
    required int remoteRev,
    int? lastRemoteRev,
    int? localEditTs,
  }) {
    final req = <String, dynamic>{
      'remote_raw': remoteRaw,
      'remote_rev': remoteRev,
    };
    if (lastRemoteRev != null) req['last_remote_rev'] = lastRemoteRev;
    if (localEditTs != null) req['local_edit_ts'] = localEditTs;
    final res = invoke('backup_diff', req);
    final data = (res['data'] as Map<String, dynamic>?) ?? res;
    return SyncDiffReport.fromJson(data);
  }

  BackupResolveResult backupResolveConflict({
    required String remoteRaw,
    required int remoteRev,
    int? lastRemoteRev,
    int? localEditTs,
    ConflictResolutionRequest resolution = const ConflictResolutionRequest(),
    String? safetyBackupDir,
    String? deviceName,
  }) {
    final req = <String, dynamic>{
      'remote_raw': remoteRaw,
      'remote_rev': remoteRev,
      'resolution': resolution.toJson(),
    };
    if (lastRemoteRev != null) req['last_remote_rev'] = lastRemoteRev;
    if (localEditTs != null) req['local_edit_ts'] = localEditTs;
    if (safetyBackupDir != null) req['safety_backup_dir'] = safetyBackupDir;
    if (deviceName != null) req['device_name'] = deviceName;
    final res = invoke('backup_resolve_conflict', req);
    final data = (res['data'] as Map<String, dynamic>?) ?? res;
    return BackupResolveResult.fromJson(data);
  }

  // ───────────────────────── 天气解析 ─────────────────────────

  List<WeatherCity> weatherParseCities(String raw) {
    final res = invoke('weather_parse_cities', {'raw': raw});
    return ((res['cities'] as List<dynamic>?) ?? const [])
        .map((c) => WeatherCity.fromJson(c as Map<String, dynamic>))
        .toList();
  }

  List<DailyWeather> weatherParseForecast({
    required String raw,
    required DateTime today,
  }) {
    final res = invoke('weather_parse_forecast', {
      'raw': raw,
      'today': formatIsoDate(today),
    });
    return ((res['days'] as List<dynamic>?) ?? const [])
        .map((d) => DailyWeather.fromJson(d as Map<String, dynamic>))
        .toList();
  }

  // ───────────────────────── 更新解析与内置公告 ─────────────────────────

  ({
    bool hasUpdate,
    bool isTrustedUrl,
    ReleaseInfo release,
    List<ReleaseNoteBlock> noteBlocks,
  })
  updaterParseRelease({
    required String raw,
    required String currentVersion,
    required String platform,
  }) {
    final res = invoke('updater_parse_release', {
      'raw': raw,
      'current_version': currentVersion,
      'platform': platform,
    });
    return (
      hasUpdate: (res['has_update'] as bool?) ?? false,
      isTrustedUrl: (res['is_trusted_url'] as bool?) ?? false,
      release: ReleaseInfo.fromJson(res['release'] as Map<String, dynamic>),
      noteBlocks: ((res['note_blocks'] as List<dynamic>?) ?? const [])
          .map((b) => ReleaseNoteBlock.fromJson(b as Map<String, dynamic>))
          .toList(),
    );
  }

  ({String title, List<ReleaseNoteBlock> blocks}) updaterBundledNotes(
    AppLang lang,
  ) {
    final res = invoke('updater_bundled_notes', {'lang': lang.toJson()});
    return (
      title: (res['title'] as String?) ?? '',
      blocks: ((res['blocks'] as List<dynamic>?) ?? const [])
          .map((b) => ReleaseNoteBlock.fromJson(b as Map<String, dynamic>))
          .toList(),
    );
  }

  // ───────────────────────── iCalendar (.ics) 与外部日历配置 ─────────────────────────

  ({int upserted, int deleted, int eventsRev}) icsParseAndApply({
    required String raw,
    required String feedId,
    required CalendarColor color,
  }) {
    final res = invoke('ics_parse_and_apply', {
      'raw': raw,
      'feed_id': feedId,
      'color': color.toJson(),
    });
    return (
      upserted: (res['upserted'] as num?)?.toInt() ?? 0,
      deleted: (res['deleted'] as num?)?.toInt() ?? 0,
      eventsRev: (res['events_rev'] as num?)?.toInt() ?? 0,
    );
  }

  String icsExport() {
    final res = invoke('ics_export', const {});
    return (res['ics'] as String?) ?? '';
  }

  GoogleCalendarConfig loadGoogleConfig() {
    final res = invoke('load_google_config', const {});
    final raw = res['config'];
    if (raw is Map<String, dynamic>) {
      return GoogleCalendarConfig.fromJson(raw);
    }
    return const GoogleCalendarConfig();
  }

  void saveGoogleConfig(GoogleCalendarConfig config) {
    invoke('save_google_config', {'config': config.toJson()});
  }

  // ───────────────────────── 屏幕时间按需读取（FFI 1.1） ─────────────────────────

  StMeta stMeta({AppLang? lang}) {
    final req = <String, dynamic>{};
    if (lang != null) req['lang'] = lang.toJson();
    final res = invoke('st_meta', req);
    return StMeta.fromJson(res);
  }

  ({int screenTimeRev, List<StDayView> days}) stRangeDays({
    required DateTime startDate,
    required DateTime endDate,
    int? bucketMins,
    int? mergeGapMins,
    int? maxLanes,
    AppLang? lang,
  }) {
    final req = <String, dynamic>{
      'start_date': formatIsoDate(startDate),
      'end_date': formatIsoDate(endDate),
    };
    if (bucketMins != null) req['bucket_mins'] = bucketMins;
    if (mergeGapMins != null) req['merge_gap_mins'] = mergeGapMins;
    if (maxLanes != null) req['max_lanes'] = maxLanes;
    if (lang != null) req['lang'] = lang.toJson();
    final res = invoke('st_range_days', req);
    return (
      screenTimeRev: (res['screen_time_rev'] as num?)?.toInt() ?? 0,
      days: ((res['days'] as List<dynamic>?) ?? const [])
          .map((d) => StDayView.fromJson(d as Map<String, dynamic>))
          .toList(),
    );
  }

  ({int screenTimeRev, List<StDaySummary> days}) stSummaries({
    required DateTime startDate,
    required DateTime endDate,
    AppLang? lang,
  }) {
    final req = <String, dynamic>{
      'start_date': formatIsoDate(startDate),
      'end_date': formatIsoDate(endDate),
    };
    if (lang != null) req['lang'] = lang.toJson();
    final res = invoke('st_summaries', req);
    return (
      screenTimeRev: (res['screen_time_rev'] as num?)?.toInt() ?? 0,
      days: ((res['days'] as List<dynamic>?) ?? const [])
          .map((d) => StDaySummary.fromJson(d as Map<String, dynamic>))
          .toList(),
    );
  }

  int stClear() {
    final res = invoke('st_clear', const {});
    return (res['screen_time_rev'] as num?)?.toInt() ?? 0;
  }
}

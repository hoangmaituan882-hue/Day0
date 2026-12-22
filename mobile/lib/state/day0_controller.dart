import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import '../bridge/day0_bridge.dart';
import '../models/day0_models.dart';

class Day0Controller extends ChangeNotifier {
  Day0Controller({Day0Bridge? bridge}) {
    _bridge = bridge;
  }

  Day0Bridge? _bridge;
  bool initialized = false;
  String? initError;

  List<CalendarEvent> events = [];
  List<TodoItem> todos = [];
  AppPrefs prefs = const AppPrefs();

  MobileViewMode viewMode = MobileViewMode.timeline;
  DateTime today = dateOnly(DateTime.now());
  int nowMins = DateTime.now().hour * 60 + DateTime.now().minute;
  DateTime selectedDate = dateOnly(DateTime.now());
  DateTime focusedMonth = DateTime(DateTime.now().year, DateTime.now().month);

  // 时间轴双向双指捏合状态（1–7 天 × 24–108 px/h）
  int timelineDays = 1;
  double timelineHourHeight = 62.0;

  final Set<CalendarColor> hiddenColors = {};

  // 底部非阻塞三段式 Peek 详情状态（不挡列表，点另一条无缝切换）
  CalendarEvent? peekEvent;
  DateTime? peekEventDate;
  bool peekExpanded = false;

  // 自然语言候选落位态（时间轴直接高亮绿/黄/红候选时段）
  bool nlPicking = false;
  String nlPickingQuery = '';
  ParsedSchedule? nlSpec;
  List<SlotCandidate> nlCandidates = [];
  int? nlSelectedCandidateId;

  // 底部自动收隐控制（时间轴滚动时丝滑隐藏导航层，仅留居中 Now 胶囊）
  bool dockCollapsed = false;

  // Week Grid Bento 状态：迷你月历在 0..7 中的槽位 & 每日（0=周日..6=周六）卡片尺寸
  int weekGridMiniCalSlot = 0;
  final Map<int, WeekCardSize> weekGridDaySizes = {};

  WeekCardSize weekCardSizeFor(int weekdayIndex) =>
      weekGridDaySizes[weekdayIndex] ?? WeekCardSize.medium;

  void setWeekCardSize(int weekdayIndex, WeekCardSize size) {
    if (weekGridDaySizes[weekdayIndex] == size) return;
    weekGridDaySizes[weekdayIndex] = size;
    notifyListeners();
  }

  void setWeekGridMiniCalSlot(int slot) {
    final clamped = slot.clamp(0, 7);
    if (weekGridMiniCalSlot == clamped) return;
    weekGridMiniCalSlot = clamped;
    notifyListeners();
  }

  Timer? _clockTimer;
  final Map<String, String> _lunarCache = {};

  Future<void> init({String? customDbPath}) async {
    try {
      _bridge ??= Day0Bridge.open();
      final dbPath =
          customDbPath ??
          '${(await getApplicationDocumentsDirectory()).path}/day0.db';
      _bridge!.initDb(dbPath);
      _reloadSnapshot();
      timelineDays = prefs.daysCount.clamp(1, 7);
      timelineHourHeight = prefs.hourHeight.clamp(24.0, 108.0);
      initialized = true;
      _startClock();
      notifyListeners();
    } catch (e) {
      initError = e.toString();
      notifyListeners();
    }
  }

  void _startClock() {
    _clockTimer?.cancel();
    _clockTimer = Timer.periodic(const Duration(seconds: 30), (_) {
      final now = DateTime.now();
      today = dateOnly(now);
      nowMins = now.hour * 60 + now.minute;
      notifyListeners();
    });
  }

  @override
  void dispose() {
    _clockTimer?.cancel();
    super.dispose();
  }

  void _reloadSnapshot() {
    final snap = _bridge!.snapshot();
    events = snap.events;
    todos = snap.todos;
    prefs = snap.prefs;
  }

  List<CalendarEvent> get visibleEvents =>
      events.where((e) => !hiddenColors.contains(e.color)).toList();

  int get pendingTodoCount => todos.where((t) => !t.completed).length;

  void setViewMode(MobileViewMode mode) {
    if (viewMode == mode) return;
    viewMode = mode;
    dockCollapsed = false;
    if (mode != MobileViewMode.timeline) {
      exitNlPicking();
    }
    notifyListeners();
  }

  void setDockCollapsed(bool collapsed) {
    if (dockCollapsed == collapsed) return;
    dockCollapsed = collapsed;
    notifyListeners();
  }

  void selectDate(DateTime day) {
    selectedDate = dateOnly(day);
    focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    notifyListeners();
  }

  void jumpToday() {
    final now = DateTime.now();
    today = dateOnly(now);
    nowMins = now.hour * 60 + now.minute;
    selectedDate = today;
    focusedMonth = DateTime(today.year, today.month);
    notifyListeners();
  }

  void setTimelineZoom({int? days, double? hourHeight, bool persist = false}) {
    var changed = false;
    if (days != null) {
      final clamped = days.clamp(1, 7);
      if (timelineDays != clamped) {
        timelineDays = clamped;
        changed = true;
      }
    }
    if (hourHeight != null) {
      final clamped = hourHeight.clamp(24.0, 108.0);
      if ((timelineHourHeight - clamped).abs() > 0.25) {
        timelineHourHeight = clamped;
        changed = true;
      }
    }
    if (persist) {
      prefs = prefs.copyWith(
        daysCount: timelineDays,
        hourHeight: timelineHourHeight,
      );
      _bridge?.savePrefs(prefs);
    }
    if (changed) notifyListeners();
  }

  LayoutAdaptiveResult layoutAdaptive({
    required List<DateTime> days,
    required double hourHeight,
    required double colWidth,
  }) {
    if (_bridge == null || !initialized) {
      return const LayoutAdaptiveResult(
        allDay: [],
        allDayLanes: 0,
        columns: [],
      );
    }
    return _bridge!.layoutAdaptive(
      days: days,
      hourHeight: hourHeight,
      colWidth: colWidth,
      focusMask: prefs.focusMask,
      hiddenColors: hiddenColors,
    );
  }

  List<CalendarEvent> eventsForDay(DateTime day) {
    final d = dateOnly(day);
    final res = visibleEvents.where((ev) {
      if (ev.allDay) {
        if (ev.recurrence.isRecurring) {
          return ev.recurrence.matchesDay(ev.startDate, d);
        }
        final sd = dateOnly(ev.startDate);
        final ed = dateOnly(ev.endDate).isBefore(sd) ? sd : dateOnly(ev.endDate);
        return !d.isBefore(sd) && !d.isAfter(ed);
      }
      return ev.recurrence.matchesDay(ev.startDate, d);
    }).toList();
    res.sort((a, b) {
      if (a.allDay != b.allDay) return a.allDay ? -1 : 1;
      final c = a.startMin.compareTo(b.startMin);
      return c != 0 ? c : a.title.compareTo(b.title);
    });
    return res;
  }

  /// 获取今日当前进行中或下一场日程（用于手机底部「下一场倒计时」迷你胶囊）。
  ({CalendarEvent event, bool isOngoing, int diffMins})? get upNextInfo {
    final todayTimed = eventsForDay(today).where((e) => !e.allDay).toList();
    for (final ev in todayTimed) {
      if (nowMins >= ev.startMin && nowMins < ev.endMin) {
        return (event: ev, isOngoing: true, diffMins: ev.endMin - nowMins);
      }
    }
    for (final ev in todayTimed) {
      if (ev.startMin > nowMins) {
        return (event: ev, isOngoing: false, diffMins: ev.startMin - nowMins);
      }
    }
    return null;
  }

  String lunarLabel(DateTime day) {
    final key = '${prefs.lang.toJson()}:${formatIsoDate(day)}';
    final cached = _lunarCache[key];
    if (cached != null) return cached;
    if (_bridge == null || !initialized) return '';
    final list = _bridge!.lunarLabels([day], prefs.lang);
    final val = list.isNotEmpty ? list.first : '';
    _lunarCache[key] = val;
    return val;
  }

  void openPeek(CalendarEvent event, DateTime day, {bool expanded = false}) {
    peekEvent = event;
    peekEventDate = dateOnly(day);
    peekExpanded = expanded;
    notifyListeners();
  }

  void setPeekExpanded(bool expanded) {
    if (peekExpanded == expanded) return;
    peekExpanded = expanded;
    notifyListeners();
  }

  void closePeek() {
    if (peekEvent == null) return;
    peekEvent = null;
    peekEventDate = null;
    peekExpanded = false;
    notifyListeners();
  }

  void upsertEvent(CalendarEvent ev) {
    _bridge!.upsertEvent(ev);
    final idx = events.indexWhere((e) => e.id == ev.id);
    if (idx >= 0) {
      events[idx] = ev;
    } else {
      events.add(ev);
    }
    if (peekEvent?.id == ev.id) {
      peekEvent = ev;
    }
    if (ev.todoId != null) {
      final tidx = todos.indexWhere((t) => t.id == ev.todoId);
      if (tidx >= 0 && todos[tidx].completed != ev.completed) {
        final next = todos[tidx].copyWith(completed: ev.completed);
        todos[tidx] = next;
        _bridge!.upsertTodo(next);
      }
    }
    notifyListeners();
  }

  void deleteEvent(String id) {
    _bridge!.deleteEvent(id);
    events.removeWhere((e) => e.id == id);
    if (peekEvent?.id == id) {
      peekEvent = null;
      peekExpanded = false;
    }
    for (var i = 0; i < todos.length; i++) {
      if (todos[i].scheduledEventId == id) {
        final next = TodoItem(
          id: todos[i].id,
          title: todos[i].title,
          notes: todos[i].notes,
          dueDate: todos[i].dueDate,
          priority: todos[i].priority,
          color: todos[i].color,
          completed: todos[i].completed,
          scheduledEventId: null,
          createdAtMs: todos[i].createdAtMs,
        );
        todos[i] = next;
        _bridge!.upsertTodo(next);
      }
    }
    notifyListeners();
  }

  void addTodo(String title) {
    final trimmed = title.trim();
    if (trimmed.isEmpty) return;
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final todo = TodoItem(
      id: 'todo-$nowMs',
      title: trimmed,
      dueDate: selectedDate,
      priority: 1,
      color: CalendarColor.amber,
      createdAtMs: nowMs,
    );
    _bridge!.upsertTodo(todo);
    todos.insert(0, todo);
    notifyListeners();
  }

  void toggleTodo(String id) {
    final idx = todos.indexWhere((t) => t.id == id);
    if (idx < 0) return;
    final next = todos[idx].copyWith(completed: !todos[idx].completed);
    todos[idx] = next;
    _bridge!.upsertTodo(next);
    if (next.scheduledEventId != null) {
      final eidx = events.indexWhere((e) => e.id == next.scheduledEventId);
      if (eidx >= 0) {
        final nextEv = events[eidx].copyWith(completed: next.completed);
        events[eidx] = nextEv;
        _bridge!.upsertEvent(nextEv);
      }
    }
    notifyListeners();
  }

  void deleteTodo(String id) {
    _bridge!.deleteTodo(id);
    todos.removeWhere((t) => t.id == id);
    notifyListeners();
  }

  void scheduleTodoAuto(String todoId) {
    final idx = todos.indexWhere((t) => t.id == todoId);
    if (idx < 0) return;
    final todo = todos[idx];
    final target = todo.dueDate ?? selectedDate;
    final dayTimed = eventsForDay(target).where((e) => !e.allDay).toList();
    var start = target == today
        ? (((nowMins ~/ 60) + 1).clamp(8, 22) * 60)
        : 9 * 60;
    while (start + 60 <= 23 * 60) {
      final clash = dayTimed.any(
        (e) => e.startMin < start + 60 && e.endMin > start,
      );
      if (!clash) break;
      start += 30;
    }
    final evId = 'ev-${DateTime.now().millisecondsSinceEpoch}';
    final ev = CalendarEvent(
      id: evId,
      title: todo.title,
      notes: todo.notes,
      startDate: target,
      endDate: target,
      startMin: start,
      endMin: (start + 60).clamp(15, 24 * 60),
      color: todo.color,
      todoId: todo.id,
      completed: todo.completed,
    );
    _bridge!.upsertEvent(ev);
    events.add(ev);
    final updated = todo.copyWith(scheduledEventId: evId, dueDate: target);
    todos[idx] = updated;
    _bridge!.upsertTodo(updated);
    selectedDate = target;
    notifyListeners();
  }

  // ───────────────────────── 自然语言约束求解 ─────────────────────────

  ({ParsedSchedule spec, List<SlotCandidate> candidates}) solveNl({
    required String input,
    required List<DateTime> visibleDays,
    bool? daySoft,
    bool? timeSoft,
    int? durationMins,
    int? prepMins,
    bool hasPrepOverride = false,
    int? followupMins,
    bool hasFollowupOverride = false,
    CalendarColor? color,
  }) {
    return _bridge!.parseAndSolveNl(
      input: input,
      visibleDays: visibleDays,
      today: today,
      nowMins: nowMins,
      lang: prefs.lang,
      daySoft: daySoft,
      timeSoft: timeSoft,
      durationMins: durationMins,
      prepMins: prepMins,
      hasPrepOverride: hasPrepOverride,
      followupMins: followupMins,
      hasFollowupOverride: hasFollowupOverride,
      color: color,
      hiddenColors: hiddenColors,
    );
  }

  void enterNlPicking({
    required String query,
    required ParsedSchedule spec,
    required List<SlotCandidate> candidates,
  }) {
    nlPicking = true;
    nlPickingQuery = query;
    nlSpec = spec;
    nlCandidates = candidates;
    nlSelectedCandidateId = candidates.isNotEmpty ? candidates.first.id : null;
    viewMode = MobileViewMode.timeline;
    dockCollapsed = false;
    if (candidates.isNotEmpty) {
      selectedDate = candidates.first.date;
      focusedMonth = DateTime(selectedDate.year, selectedDate.month);
      if (timelineDays < 3 &&
          candidates.map((c) => formatIsoDate(c.date)).toSet().length > 1) {
        timelineDays = 3;
      }
    }
    notifyListeners();
  }

  void selectNlCandidate(int candId) {
    if (nlSelectedCandidateId == candId) return;
    nlSelectedCandidateId = candId;
    notifyListeners();
  }

  void commitNlCandidate(SlotCandidate candidate, {ParsedSchedule? spec}) {
    final activeSpec = spec ?? nlSpec;
    if (activeSpec == null) return;
    final created = _bridge!.commitNlCandidate(
      spec: activeSpec,
      candidate: candidate,
      lang: prefs.lang,
    );
    events.addAll(created);
    selectedDate = candidate.date;
    focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    exitNlPicking();
  }

  void exitNlPicking() {
    if (!nlPicking) return;
    nlPicking = false;
    nlPickingQuery = '';
    nlSpec = null;
    nlCandidates = [];
    nlSelectedCandidateId = null;
    notifyListeners();
  }

  // ───────────────────────── 偏好与设置 ─────────────────────────

  void updatePrefs(AppPrefs next) {
    prefs = next;
    _bridge?.savePrefs(prefs);
    _lunarCache.clear();
    notifyListeners();
  }

  void toggleHiddenColor(CalendarColor c) {
    if (hiddenColors.contains(c)) {
      hiddenColors.remove(c);
    } else {
      hiddenColors.add(c);
    }
    notifyListeners();
  }
}

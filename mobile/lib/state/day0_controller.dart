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
  Day0Bridge? get bridge => _bridge;

  bool initialized = false;
  String? initError;

  List<CalendarEvent> events = [];
  List<TodoItem> todos = [];
  AppPrefs prefs = const AppPrefs();
  MobileUiState mobileUiState = const MobileUiState();

  int eventsRev = 0;
  int todosRev = 0;
  int screenTimeRev = 0;
  int _prefsRev = 0;
  int get prefsRev => _prefsRev;
  String _lastSyncablePrefsSig = const AppPrefs().syncableSignature;
  String get syncablePrefsSignature => prefs.syncableSignature;
  int syncRestoreEpoch = 0;
  bool canUndo = false;
  bool canRedo = false;
  String? lastUndoToast;
  bool _disposed = false;
  bool get isDisposed => _disposed;

  MobileViewMode viewMode = MobileViewMode.timeline;
  DateTime today = dateOnly(DateTime.now());
  int nowMins = DateTime.now().hour * 60 + DateTime.now().minute;
  DateTime selectedDate = dateOnly(DateTime.now());
  DateTime focusedMonth = DateTime(DateTime.now().year, DateTime.now().month);

  // 时间轴双向双指捏合状态（1–7 天 × 24–108 px/h，持久化至 mobile_ui_state 不污染桌面端 AppPrefs）
  int timelineDays = 1;
  double timelineHourHeight = 62.0;

  final Set<CalendarColor> hiddenColors = {};

  // 底部非阻塞三段式 Peek 详情状态（不挡列表，点另一条无缝切换；日程 Peek 与屏幕时间 Peek 严格互斥）
  CalendarEvent? peekEvent;
  DateTime? peekEventDate;
  bool peekExpanded = false;
  StInspectorItem? peekStItem;
  bool peekStExpanded = false;

  // 自然语言候选落位态（时间轴直接高亮绿/黄/红候选时段）
  bool nlPicking = false;
  String nlPickingQuery = '';
  ParsedSchedule? nlSpec;
  List<SlotCandidate> nlCandidates = [];
  int? nlSelectedCandidateId;
  ({String? icon, bool solidAccent, bool striped, bool secondary})?
  nlEventOverrides;

  // 底部自动收隐控制（时间轴滚动时丝滑隐藏导航层，仅留居中 Now 胶囊）
  bool dockCollapsed = false;

  // Week Grid Bento 状态：迷你月历在 0..7 中的槽位 & 每日（0=周日..6=周六）卡片尺寸
  int weekGridMiniCalSlot = 0;
  final Map<int, WeekCardSize> weekGridDaySizes = {};

  // 按 eventsRev 自动失效的增量布局缓存
  int _cacheEventsRev = -1;
  final Map<String, LayoutAdaptiveResult> _adaptiveCache = {};
  final Map<String, List<MonthWeekLayout>> _monthCache = {};
  final Map<String, YearCalendarIndex> _yearCache = {};
  final Map<String, List<CalendarEvent>> _eventsForDayCache = {};

  // 屏幕时间按需懒加载有界缓存（冷启动零开销；随 screenTimeRev / lang 失效）
  int _stCacheRev = -1;
  AppLang? _stCacheLang;
  StMeta? _stMetaCache;
  final Map<String, List<StDayView>> _stRangeDaysCache = {};
  final Map<String, Map<String, StDaySummary>> _stSummariesCache = {};

  Timer? _clockTimer;
  final Map<String, String> _lunarCache = {};

  WeekCardSize weekCardSizeFor(int weekdayIndex) =>
      weekGridDaySizes[weekdayIndex] ?? WeekCardSize.medium;

  void setWeekCardSize(int weekdayIndex, WeekCardSize size) {
    if (weekGridDaySizes[weekdayIndex] == size) return;
    weekGridDaySizes[weekdayIndex] = size;
    _persistMobileUiState();
    notifyListeners();
  }

  void setWeekGridMiniCalSlot(int slot) {
    final clamped = slot.clamp(0, 7);
    if (weekGridMiniCalSlot == clamped) return;
    weekGridMiniCalSlot = clamped;
    _persistMobileUiState();
    notifyListeners();
  }

  void setMonthSplitMode(bool splitMode) {
    if (mobileUiState.monthSplitMode == splitMode) return;
    mobileUiState = mobileUiState.copyWith(monthSplitMode: splitMode);
    _persistMobileUiState();
    notifyListeners();
  }

  MobileDockStyle get dockStyle => mobileUiState.dockStyle;

  void setDockStyle(MobileDockStyle style) {
    if (mobileUiState.dockStyle == style) return;
    mobileUiState = mobileUiState.copyWith(dockStyle: style);
    if (style == MobileDockStyle.compact) {
      dockCollapsed = false;
    }
    _persistMobileUiState();
    notifyListeners();
  }

  double dockBottomClearance({
    required double bottomSafe,
    bool includePeek = true,
    double extra = 16.0,
  }) {
    if (includePeek && (peekEvent != null || peekStItem != null)) {
      return 190.0 + bottomSafe;
    }
    final dockHeight = dockStyle == MobileDockStyle.compact ? 58.0 : 98.0;
    return dockHeight + extra + bottomSafe;
  }

  ScreenTimeRange get stRange => mobileUiState.stRange;

  void setStRange(ScreenTimeRange range) {
    if (mobileUiState.stRange == range && peekStItem == null) return;
    mobileUiState = mobileUiState.copyWith(stRange: range);
    peekStItem = null;
    peekStExpanded = false;
    _persistMobileUiState();
    notifyListeners();
  }

  int get stMobileMaxLanes => mobileUiState.stMobileMaxLanes.clamp(3, 5);

  void setStMobileMaxLanes(int lanes) {
    final clamped = lanes.clamp(3, 5);
    if (mobileUiState.stMobileMaxLanes == clamped) return;
    mobileUiState = mobileUiState.copyWith(stMobileMaxLanes: clamped);
    _persistMobileUiState();
    notifyListeners();
  }

  void setScreenTimeEnabled(bool enabled) {
    final nextCompare = (!enabled || !prefs.screenTimeEnabled)
        ? false
        : prefs.gridCompareScreenTime;
    updatePrefs(
      prefs.copyWith(
        screenTimeEnabled: enabled,
        gridCompareScreenTime: nextCompare,
      ),
    );
  }

  void _clearStCaches() {
    _stMetaCache = null;
    _stRangeDaysCache.clear();
    _stSummariesCache.clear();
    _stCacheRev = -1;
    _stCacheLang = null;
  }

  void _ensureStCacheFresh() {
    if (_stCacheRev != screenTimeRev || _stCacheLang != prefs.lang) {
      _clearStCaches();
      _stCacheRev = screenTimeRev;
      _stCacheLang = prefs.lang;
    }
  }

  void _enforceScreenTimeDisabledInvariant() {
    if (prefs.screenTimeEnabled) return;
    if (viewMode == MobileViewMode.screenTime) {
      viewMode = MobileViewMode.timeline;
      _persistMobileUiState();
    }
    peekStItem = null;
    peekStExpanded = false;
    _clearStCaches();
  }

  Future<void> init({String? customDbPath}) async {
    try {
      _bridge ??= Day0Bridge.open();
      final dbPath =
          customDbPath ??
          '${(await getApplicationDocumentsDirectory()).path}/day0.db';
      final initRes = _bridge!.initDb(dbPath);
      eventsRev = initRes.eventsRev;
      todosRev = initRes.todosRev;
      screenTimeRev = initRes.screenTimeRev;
      _reloadSnapshot();
      timelineDays = mobileUiState.timelineDays.clamp(1, 7);
      timelineHourHeight = mobileUiState.timelineHourHeight.clamp(24.0, 108.0);
      viewMode = MobileViewMode.fromJson(mobileUiState.viewMode);
      weekGridMiniCalSlot = mobileUiState.weekGridMiniCalSlot.clamp(0, 7);
      weekGridDaySizes
        ..clear()
        ..addAll(mobileUiState.weekGridDaySizes);
      if (dockStyle == MobileDockStyle.compact) {
        dockCollapsed = false;
      }
      initialized = true;
      _enforceScreenTimeDisabledInvariant();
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
    _disposed = true;
    _clockTimer?.cancel();
    super.dispose();
  }

  void _invalidateLayoutCaches() {
    _adaptiveCache.clear();
    _monthCache.clear();
    _yearCache.clear();
    _eventsForDayCache.clear();
    _cacheEventsRev = eventsRev;
  }

  void _ensureCacheFresh() {
    if (_cacheEventsRev != eventsRev) {
      _invalidateLayoutCaches();
    }
  }

  void _syncMeta({
    int? nextEventsRev,
    int? nextTodosRev,
    bool? nextCanUndo,
    bool? nextCanRedo,
    bool forceInvalidateLayout = false,
  }) {
    final revChanged = nextEventsRev != null && nextEventsRev != eventsRev;
    if (nextEventsRev != null) eventsRev = nextEventsRev;
    if (nextTodosRev != null) todosRev = nextTodosRev;
    if (nextCanUndo != null) canUndo = nextCanUndo;
    if (nextCanRedo != null) canRedo = nextCanRedo;
    if (revChanged || forceInvalidateLayout) {
      _invalidateLayoutCaches();
    }
  }

  void _persistMobileUiState() {
    mobileUiState = mobileUiState.copyWith(
      timelineDays: timelineDays,
      timelineHourHeight: timelineHourHeight,
      viewMode: viewMode.toJson(),
      weekGridMiniCalSlot: weekGridMiniCalSlot,
      weekGridDaySizes: Map<int, WeekCardSize>.from(weekGridDaySizes),
    );
    if (initialized && _bridge != null) {
      _bridge!.saveMobileUiState(mobileUiState);
    }
  }

  void _reloadSnapshot() {
    final snap = _bridge!.snapshot();
    final stRevChanged = snap.screenTimeRev != screenTimeRev;
    final langChanged = snap.prefs.lang != prefs.lang;
    events = snap.events;
    todos = snap.todos;
    prefs = snap.prefs;
    _lastSyncablePrefsSig = prefs.syncableSignature;
    screenTimeRev = snap.screenTimeRev;
    mobileUiState = snap.mobileUiState ?? const MobileUiState();
    if (dockStyle == MobileDockStyle.compact) {
      dockCollapsed = false;
    }
    if (stRevChanged || langChanged) {
      _clearStCaches();
      if (stRevChanged) {
        peekStItem = null;
        peekStExpanded = false;
      }
    }
    _syncMeta(
      nextEventsRev: snap.eventsRev,
      nextTodosRev: snap.todosRev,
      nextCanUndo: snap.canUndo,
      nextCanRedo: snap.canRedo,
      forceInvalidateLayout: true,
    );
    _reconcilePeekEvent();
    _enforceScreenTimeDisabledInvariant();
  }

  void reloadSnapshot() {
    if (_bridge == null || !initialized) return;
    _reloadSnapshot();
    _lunarCache.clear();
    notifyListeners();
  }

  void _reconcilePeekEvent() {
    final active = peekEvent;
    if (active == null) return;
    final idx = events.indexWhere((e) => e.id == active.id);
    if (idx >= 0) {
      peekEvent = events[idx];
    } else {
      peekEvent = null;
      peekEventDate = null;
      peekExpanded = false;
    }
  }

  void _replaceOrAddEventInMemory(CalendarEvent ev) {
    final idx = events.indexWhere((e) => e.id == ev.id);
    if (idx >= 0) {
      events[idx] = ev;
    } else {
      events.add(ev);
    }
    if (peekEvent?.id == ev.id) {
      peekEvent = ev;
    }
  }

  void _replaceOrInsertTodoInMemory(TodoItem todo) {
    final idx = todos.indexWhere((t) => t.id == todo.id);
    if (idx >= 0) {
      todos[idx] = todo;
    } else {
      todos.insert(0, todo);
    }
  }

  String get _hiddenColorsKey {
    if (hiddenColors.isEmpty) return '';
    final names = hiddenColors.map((c) => c.name).toList()..sort();
    return names.join(',');
  }

  List<CalendarEvent> get visibleEvents =>
      events.where((e) => !hiddenColors.contains(e.color)).toList();

  int get pendingTodoCount => todos.where((t) => !t.completed).length;

  void setViewMode(MobileViewMode mode) {
    if (mode == MobileViewMode.screenTime && !prefs.screenTimeEnabled) return;
    if (viewMode == mode) return;
    viewMode = mode;
    dockCollapsed = false;
    if (mode == MobileViewMode.screenTime &&
        dateOnly(selectedDate).isAfter(dateOnly(today))) {
      selectedDate = dateOnly(today);
      focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    }
    if (mode != MobileViewMode.timeline) {
      exitNlPicking();
    }
    if (mode != MobileViewMode.screenTime && mode != MobileViewMode.timeline) {
      peekStItem = null;
      peekStExpanded = false;
    }
    _persistMobileUiState();
    notifyListeners();
  }

  void setDockCollapsed(bool collapsed) {
    if (dockStyle == MobileDockStyle.compact && collapsed) return;
    if (dockCollapsed == collapsed) return;
    dockCollapsed = collapsed;
    notifyListeners();
  }

  void selectDate(DateTime day) {
    selectedDate = dateOnly(day);
    focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    notifyListeners();
  }

  void setFocusedMonth(DateTime month) {
    final next = DateTime(month.year, month.month);
    if (focusedMonth.year == next.year && focusedMonth.month == next.month) {
      return;
    }
    focusedMonth = next;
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
      _persistMobileUiState();
    }
    if (changed) notifyListeners();
  }

  // ───────────────────────── 增量缓存布局接口 ─────────────────────────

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
    _ensureCacheFresh();
    final dayEndHour = prefs.clampedDayEndHour;
    final key =
        '$eventsRev|${days.map(formatIsoDate).join(',')}|${hourHeight.toStringAsFixed(1)}|${colWidth.toStringAsFixed(1)}|${prefs.focusMask}|$dayEndHour|$_hiddenColorsKey';
    final cached = _adaptiveCache[key];
    if (cached != null) return cached;

    final result = _bridge!.layoutAdaptive(
      days: days,
      hourHeight: hourHeight,
      colWidth: colWidth,
      focusMask: prefs.focusMask,
      hiddenColors: hiddenColors,
      dayEndHour: dayEndHour,
    );
    if (_adaptiveCache.length >= 48) _adaptiveCache.clear();
    _adaptiveCache[key] = result;
    return result;
  }

  List<MonthWeekLayout> layoutMonth(
    int year,
    int month, {
    MonthSortOrder? sortOrder,
  }) {
    if (_bridge == null || !initialized) return const [];
    _ensureCacheFresh();
    final effectiveSort = sortOrder ?? prefs.monthSortOrder;
    final key =
        '$eventsRev|$year-$month|${prefs.focusMask}|${effectiveSort.name}|$_hiddenColorsKey';
    final cached = _monthCache[key];
    if (cached != null) return cached;

    final weeks = _bridge!.layoutMonth(
      year: year,
      month: month,
      focusMask: prefs.focusMask,
      sortOrder: effectiveSort,
      hiddenColors: hiddenColors,
    );
    if (_monthCache.length >= 24) _monthCache.clear();
    _monthCache[key] = weeks;
    return weeks;
  }

  YearCalendarIndex yearIndex(int year) {
    if (_bridge == null || !initialized) {
      return YearCalendarIndex(year: year, totalEvents: 0, months: const []);
    }
    _ensureCacheFresh();
    final key = '$eventsRev|$year|${prefs.focusMask}|$_hiddenColorsKey';
    final cached = _yearCache[key];
    if (cached != null) return cached;

    final index = _bridge!.yearIndex(
      year: year,
      focusMask: prefs.focusMask,
      hiddenColors: hiddenColors,
    );
    if (_yearCache.length >= 6) _yearCache.clear();
    _yearCache[key] = index;
    return index;
  }

  static int _calendarSourceRank(CalendarEvent ev) {
    final src = ev.externalSource;
    if (src == null || src.isEmpty) return 0;
    if (src.startsWith('gcal:')) return 1;
    if (src.startsWith('icloud:')) return 2;
    return 3;
  }

  static int _compareTimedEvents(
    CalendarEvent a,
    CalendarEvent b,
    MonthSortOrder sortOrder,
  ) {
    int compareByTime() {
      final cs = a.startMin.compareTo(b.startMin);
      if (cs != 0) return cs;
      final ce = b.effectiveEndMin.compareTo(a.effectiveEndMin);
      return ce != 0 ? ce : a.title.compareTo(b.title);
    }

    switch (sortOrder) {
      case MonthSortOrder.time:
        return compareByTime();
      case MonthSortOrder.color:
        final cc = a.color.index.compareTo(b.color.index);
        return cc != 0 ? cc : compareByTime();
      case MonthSortOrder.title:
        final ct = a.title.toLowerCase().compareTo(b.title.toLowerCase());
        return ct != 0 ? ct : compareByTime();
      case MonthSortOrder.calendar:
        final cr = _calendarSourceRank(a).compareTo(_calendarSourceRank(b));
        if (cr != 0) return cr;
        final cs = (a.externalSource ?? '').compareTo(b.externalSource ?? '');
        if (cs != 0) return cs;
        final cc = a.color.index.compareTo(b.color.index);
        return cc != 0 ? cc : compareByTime();
    }
  }

  List<CalendarEvent> eventsForDay(
    DateTime day, {
    MonthSortOrder? sortOrder,
    bool applyFocusMask = false,
  }) {
    _ensureCacheFresh();
    final d = dateOnly(day);
    final effectiveSort = sortOrder ?? prefs.monthSortOrder;
    final key =
        '$eventsRev|${formatIsoDate(d)}|${effectiveSort.name}|$_hiddenColorsKey';
    var res = _eventsForDayCache[key];
    if (res == null) {
      res = visibleEvents.where((ev) => ev.matchesOccurrence(d)).toList();
      res.sort((a, b) {
        if (a.allDay != b.allDay) return a.allDay ? -1 : 1;
        if (a.allDay && b.allDay) {
          final cs = a.startMin.compareTo(b.startMin);
          if (cs != 0) return cs;
          final ce = b.endMin.compareTo(a.endMin);
          return ce != 0 ? ce : a.title.compareTo(b.title);
        }
        return _compareTimedEvents(a, b, effectiveSort);
      });
      if (_eventsForDayCache.length >= 128) _eventsForDayCache.clear();
      _eventsForDayCache[key] = res;
    }
    if (applyFocusMask && prefs.focusMask) {
      return res.where((e) => !e.secondary).toList();
    }
    return res;
  }

  /// 获取今日当前进行中或下一场日程（用于手机底部「下一场倒计时」迷你胶囊）。
  ({CalendarEvent event, bool isOngoing, int diffMins})? get upNextInfo {
    final todayTimed = eventsForDay(
      today,
      sortOrder: MonthSortOrder.time,
      applyFocusMask: true,
    ).where((e) => !e.allDay).toList();
    for (final ev in todayTimed) {
      final effEnd = ev.effectiveEndMin;
      if (nowMins >= ev.startMin && nowMins < effEnd) {
        return (event: ev, isOngoing: true, diffMins: effEnd - nowMins);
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

  // ───────────────────────── Peek 详情状态 ─────────────────────────

  void openPeek(CalendarEvent event, DateTime day, {bool expanded = false}) {
    peekStItem = null;
    peekStExpanded = false;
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

  void openStPeek(StInspectorItem item) {
    peekEvent = null;
    peekEventDate = null;
    peekExpanded = false;
    peekStItem = item;
    peekStExpanded = false;
    dockCollapsed = false;
    notifyListeners();
  }

  void setStPeekExpanded(bool expanded) {
    if (peekStExpanded == expanded) return;
    peekStExpanded = expanded;
    notifyListeners();
  }

  void closeStPeek() {
    if (peekStItem == null) return;
    peekStItem = null;
    peekStExpanded = false;
    notifyListeners();
  }

  // ───────────────────────── 屏幕时间按需读取与有界缓存 ─────────────────────────

  StMeta? stMeta() {
    if (_bridge == null || !initialized) return null;
    _ensureStCacheFresh();
    if (_stMetaCache != null) return _stMetaCache;
    final meta = _bridge!.stMeta(lang: prefs.lang);
    if (meta.screenTimeRev != screenTimeRev) {
      screenTimeRev = meta.screenTimeRev;
      _clearStCaches();
      _stCacheRev = screenTimeRev;
      _stCacheLang = prefs.lang;
    }
    _stMetaCache = meta;
    return meta;
  }

  List<StDayView> stRangeDays({
    required DateTime start,
    required DateTime end,
    int? bucketMins,
    int? mergeGapMins,
    int? maxLanes,
  }) {
    if (!prefs.screenTimeEnabled || _bridge == null || !initialized) {
      return const [];
    }
    final s = dateOnly(start);
    final e = dateOnly(end);
    if (e.isBefore(s)) return const [];
    _ensureStCacheFresh();
    final key =
        '$screenTimeRev|${prefs.lang.toJson()}|${formatIsoDate(s)}|${formatIsoDate(e)}|${bucketMins ?? ''}|${mergeGapMins ?? ''}|${maxLanes ?? ''}';
    final cached = _stRangeDaysCache[key];
    if (cached != null) return cached;

    final res = _bridge!.stRangeDays(
      startDate: s,
      endDate: e,
      bucketMins: bucketMins,
      mergeGapMins: mergeGapMins,
      maxLanes: maxLanes,
      lang: prefs.lang,
    );
    if (res.screenTimeRev != screenTimeRev) {
      screenTimeRev = res.screenTimeRev;
      _clearStCaches();
      _stCacheRev = screenTimeRev;
      _stCacheLang = prefs.lang;
    }
    if (_stRangeDaysCache.length >= 16) {
      _stRangeDaysCache.remove(_stRangeDaysCache.keys.first);
    }
    final storeKey =
        '$screenTimeRev|${prefs.lang.toJson()}|${formatIsoDate(s)}|${formatIsoDate(e)}|${bucketMins ?? ''}|${mergeGapMins ?? ''}|${maxLanes ?? ''}';
    _stRangeDaysCache[storeKey] = res.days;
    return res.days;
  }

  Map<String, StDaySummary> stSummaries({
    required DateTime start,
    required DateTime end,
  }) {
    if (!prefs.screenTimeEnabled || _bridge == null || !initialized) {
      return const {};
    }
    final s = dateOnly(start);
    final e = dateOnly(end);
    if (e.isBefore(s)) return const {};
    _ensureStCacheFresh();
    final key =
        '$screenTimeRev|${prefs.lang.toJson()}|${formatIsoDate(s)}|${formatIsoDate(e)}';
    final cached = _stSummariesCache[key];
    if (cached != null) return cached;

    final res = _bridge!.stSummaries(
      startDate: s,
      endDate: e,
      lang: prefs.lang,
    );
    if (res.screenTimeRev != screenTimeRev) {
      screenTimeRev = res.screenTimeRev;
      _clearStCaches();
      _stCacheRev = screenTimeRev;
      _stCacheLang = prefs.lang;
    }
    final map = <String, StDaySummary>{
      for (final d in res.days) formatIsoDate(d.date): d,
    };
    if (_stSummariesCache.length >= 8) {
      _stSummariesCache.remove(_stSummariesCache.keys.first);
    }
    final storeKey =
        '$screenTimeRev|${prefs.lang.toJson()}|${formatIsoDate(s)}|${formatIsoDate(e)}';
    _stSummariesCache[storeKey] = map;
    return map;
  }

  void clearScreenTime() {
    if (_bridge != null && initialized) {
      screenTimeRev = _bridge!.stClear();
    } else {
      screenTimeRev += 1;
    }
    _clearStCaches();
    peekStItem = null;
    peekStExpanded = false;
    notifyListeners();
  }

  // ───────────────────────── 日程与待办变更（带 Rust 原子同步与撤销栈） ─────────────────────────

  void upsertEvent(CalendarEvent ev, {bool recordUndo = true, String? label}) {
    if (_bridge != null) {
      final res = _bridge!.upsertEvent(
        ev,
        recordUndo: recordUndo,
        label: label,
      );
      _replaceOrAddEventInMemory(ev);
      if (res.syncedTodo != null) {
        _replaceOrInsertTodoInMemory(res.syncedTodo!);
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: true,
      );
    } else {
      _replaceOrAddEventInMemory(ev);
      if (ev.todoId != null) {
        final tidx = todos.indexWhere((t) => t.id == ev.todoId);
        if (tidx >= 0 && todos[tidx].completed != ev.completed) {
          todos[tidx] = todos[tidx].copyWith(completed: ev.completed);
        }
      }
      _syncMeta(nextEventsRev: eventsRev + 1, forceInvalidateLayout: true);
    }
    notifyListeners();
  }

  void deleteEvent(String id, {bool recordUndo = true}) {
    if (_bridge != null) {
      final res = _bridge!.deleteEvent(id, recordUndo: recordUndo);
      events.removeWhere((e) => e.id == id);
      if (peekEvent?.id == id) {
        peekEvent = null;
        peekEventDate = null;
        peekExpanded = false;
      }
      if (res.unlinkedTodo != null) {
        _replaceOrInsertTodoInMemory(res.unlinkedTodo!);
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: true,
      );
    } else {
      events.removeWhere((e) => e.id == id);
      if (peekEvent?.id == id) {
        peekEvent = null;
        peekEventDate = null;
        peekExpanded = false;
      }
      for (var i = 0; i < todos.length; i++) {
        if (todos[i].scheduledEventId == id) {
          todos[i] = todos[i].copyWith(clearScheduledEventId: true);
        }
      }
      _syncMeta(nextEventsRev: eventsRev + 1, forceInvalidateLayout: true);
    }
    notifyListeners();
  }

  static int _offlineMutSeq = 0;

  String _nextOfflineEventId() {
    while (true) {
      _offlineMutSeq += 1;
      final candidate =
          'ev-rec-${DateTime.now().microsecondsSinceEpoch}-$_offlineMutSeq';
      if (!events.any((e) => e.id == candidate)) return candidate;
    }
  }

  static CalendarEvent _withAddedExdate(CalendarEvent ev, DateTime date) {
    final base = ev.recurrenceRule ?? const RecurrenceRule();
    final nextRule = base
        .copyWith(exdates: [...base.exdates, formatIsoDate(dateOnly(date))])
        .normalized();
    return ev.copyWith(
      recurrenceRule: nextRule,
      clearRecurrenceRule: nextRule == null,
    );
  }

  static CalendarEvent _withRemovedExdate(CalendarEvent ev, String isoDate) {
    final base = ev.recurrenceRule;
    if (base == null) return ev;
    final nextRule = base
        .copyWith(exdates: base.exdates.where((d) => d != isoDate).toList())
        .normalized();
    return ev.copyWith(
      recurrenceRule: nextRule,
      clearRecurrenceRule: nextRule == null,
    );
  }

  void _reconcilePeekAfterRecurringMutation({
    required String masterId,
    required DateTime occ,
    required RecurringScope scope,
    required RecurringMutationOp op,
    required String? primaryEventId,
    CalendarEvent? updatedEvent,
  }) {
    final active = peekEvent;
    if (active == null) return;
    if (active.id == masterId) {
      if (op == RecurringMutationOp.delete) {
        final peekDay = peekEventDate != null ? dateOnly(peekEventDate!) : null;
        final removedViewed =
            scope == RecurringScope.all ||
            (scope == RecurringScope.thisOnly && peekDay == occ) ||
            (scope == RecurringScope.following &&
                peekDay != null &&
                !peekDay.isBefore(occ));
        if (removedViewed) {
          peekEvent = null;
          peekEventDate = null;
          peekExpanded = false;
          return;
        }
      } else if (primaryEventId != null) {
        final idx = events.indexWhere((e) => e.id == primaryEventId);
        if (idx >= 0) {
          peekEvent = events[idx];
          if (op == RecurringMutationOp.update &&
              scope == RecurringScope.thisOnly) {
            peekEventDate = dateOnly(events[idx].startDate);
          } else if (op == RecurringMutationOp.update &&
              updatedEvent != null &&
              (scope == RecurringScope.following ||
                  scope == RecurringScope.all)) {
            peekEventDate = dateOnly(updatedEvent.startDate);
          } else if (op == RecurringMutationOp.resetException) {
            peekEventDate = occ;
          }
          return;
        }
      }
    }
    _reconcilePeekEvent();
  }

  /// 原子变更重复日程（支持 `this` / `following` / `all` × `update` / `delete` 与 `reset_exception`）。
  String? mutateRecurringEvent({
    required String masterId,
    required DateTime occurrenceDate,
    RecurringScope scope = RecurringScope.thisOnly,
    required RecurringMutationOp op,
    CalendarEvent? event,
    String? label,
    bool recordUndo = true,
  }) {
    final occ = dateOnly(occurrenceDate);
    if (_bridge != null) {
      final res = _bridge!.mutateRecurringEvent(
        masterId: masterId,
        occurrenceDate: occ,
        scope: scope,
        op: op,
        event: event,
        label: label,
        recordUndo: recordUndo,
      );
      events = res.events;
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: true,
      );
      _reconcilePeekAfterRecurringMutation(
        masterId: masterId,
        occ: occ,
        scope: scope,
        op: op,
        primaryEventId: res.primaryEventId,
        updatedEvent: event,
      );
      notifyListeners();
      return res.primaryEventId;
    }

    // 纯 Dart 离线回退实现（与 `day0-core::recurrence::plan_recurring_mutation` 语义 1:1 对齐）
    final targetIdx = events.indexWhere((e) => e.id == masterId);
    if (targetIdx < 0) return null;
    final target = events[targetIdx];
    final occIso = formatIsoDate(occ);
    String? primaryId;

    void applyUpdateAll(CalendarEvent updated) {
      final deltaDays = calendarDaysBetween(occ, dateOnly(updated.startDate));
      final spanDays = calendarDaysBetween(
        dateOnly(updated.startDate),
        dateOnly(updated.endDate),
      );
      final clampedSpan = spanDays < 0 ? 0 : spanDays;
      final shiftedStart = DateTime(
        target.startDate.year,
        target.startDate.month,
        target.startDate.day + deltaDays,
      );
      final shiftedEnd = DateTime(
        shiftedStart.year,
        shiftedStart.month,
        shiftedStart.day + clampedSpan,
      );

      RecurrenceRule? nextRule;
      if (updated.recurrence.isRecurring) {
        final masterEnd = target.recurrenceRule?.end ?? const RecurrenceEnd.never();
        var rule = updated.recurrenceRule ?? const RecurrenceRule();
        if (rule.exdates.isEmpty &&
            target.recurrenceRule != null &&
            target.recurrenceRule!.exdates.isNotEmpty) {
          rule = rule.copyWith(exdates: target.recurrenceRule!.exdates);
        }
        if (deltaDays != 0) {
          final shiftedEx = [
            for (final iso in rule.exdates)
              formatIsoDate(
                DateTime(
                  parseIsoDate(iso).year,
                  parseIsoDate(iso).month,
                  parseIsoDate(iso).day + deltaDays,
                ),
              ),
          ];
          var nextEnd = rule.end;
          if (rule.end.isUntil && rule.end == masterEnd) {
            final u = rule.end.untilDate!;
            nextEnd = RecurrenceEnd.until(
              DateTime(u.year, u.month, u.day + deltaDays),
            );
          }
          rule = rule.copyWith(exdates: shiftedEx, end: nextEnd);
        }
        nextRule = rule.normalized();
      }

      final newMaster = updated.copyWith(
        id: target.id,
        startDate: shiftedStart,
        endDate: shiftedEnd,
        recurrenceRule: nextRule,
        clearRecurrenceRule: nextRule == null,
        clearRecurrenceParent: true,
      );
      _replaceOrAddEventInMemory(newMaster);

      if (!newMaster.recurrence.isRecurring) {
        for (var i = 0; i < events.length; i++) {
          if (events[i].recurrenceParentId == target.id) {
            events[i] = events[i].copyWith(clearRecurrenceParent: true);
          }
        }
      } else if (deltaDays != 0) {
        for (var i = 0; i < events.length; i++) {
          final ch = events[i];
          if (ch.recurrenceParentId == target.id &&
              ch.originalStartDate != null &&
              ch.originalStartDate!.isNotEmpty) {
            final origD = parseIsoDate(ch.originalStartDate!);
            events[i] = ch.copyWith(
              originalStartDate: formatIsoDate(
                DateTime(origD.year, origD.month, origD.day + deltaDays),
              ),
            );
          }
        }
      }
      primaryId = target.id;
    }

    void applyDeleteAll() {
      events.removeWhere(
        (e) => e.id == target.id || e.recurrenceParentId == target.id,
      );
      primaryId = null;
    }

    if (op == RecurringMutationOp.resetException) {
      final parentId = target.recurrenceParentId;
      final origIso = target.originalStartDate;
      if (parentId == null || parentId.isEmpty || origIso == null) return null;
      final pIdx = events.indexWhere((e) => e.id == parentId);
      if (pIdx < 0) return null;
      events[pIdx] = _withRemovedExdate(events[pIdx], origIso);
      events.removeWhere((e) => e.id == target.id);
      primaryId = parentId;
    } else if (!target.recurrence.isRecurring) {
      if (op == RecurringMutationOp.delete) {
        events.removeWhere((e) => e.id == target.id);
        primaryId = null;
      } else if (op == RecurringMutationOp.update && event != null) {
        final sd = dateOnly(event.startDate);
        final ed = dateOnly(event.endDate).isBefore(sd)
            ? sd
            : dateOnly(event.endDate);
        final normRule = event.recurrence.isRecurring
            ? event.recurrenceRule?.normalized()
            : null;
        _replaceOrAddEventInMemory(
          event.copyWith(
            id: target.id,
            startDate: sd,
            endDate: ed,
            recurrenceRule: normRule,
            clearRecurrenceRule: normRule == null,
          ),
        );
        primaryId = target.id;
      }
    } else if (op == RecurringMutationOp.update && event != null) {
      switch (scope) {
        case RecurringScope.thisOnly:
          final updatedMaster = _withAddedExdate(target, occ);
          final sd = dateOnly(event.startDate);
          final ed = dateOnly(event.endDate).isBefore(sd)
              ? sd
              : dateOnly(event.endDate);
          final newId = _nextOfflineEventId();
          final exception = event.copyWith(
            id: newId,
            startDate: sd,
            endDate: ed,
            recurrence: Recurrence.none,
            clearRecurrenceRule: true,
            recurrenceParentId: target.id,
            originalStartDate: occIso,
            clearExternal: true,
          );
          _replaceOrAddEventInMemory(updatedMaster);
          _replaceOrAddEventInMemory(exception);
          primaryId = newId;
        case RecurringScope.following:
          if (isFirstOccurrenceOf(target, occ)) {
            applyUpdateAll(event);
          } else {
            final priorCount = countOccurrencesStrictlyBefore(target, occ);
            final oldCount = target.recurrenceRule?.end.isCount == true
                ? target.recurrenceRule!.end.countValue
                : null;
            final prevDay = DateTime(occ.year, occ.month, occ.day - 1);
            final oldBase = target.recurrenceRule ?? const RecurrenceRule();
            final truncatedRule = oldBase
                .copyWith(
                  end: RecurrenceEnd.until(prevDay),
                  exdates: oldBase.exdates
                      .where((iso) => parseIsoDate(iso).isBefore(occ))
                      .toList(),
                )
                .normalized();
            final truncatedMaster = target.copyWith(
              recurrenceRule: truncatedRule,
              clearRecurrenceRule: truncatedRule == null,
            );

            final newId = _nextOfflineEventId();
            final newStart = dateOnly(event.startDate);
            final rawEnd = dateOnly(event.endDate);
            final newEnd = rawEnd.isBefore(newStart) ? newStart : rawEnd;

            RecurrenceRule? newRule;
            if (event.recurrence.isRecurring) {
              var nr = event.recurrenceRule ?? const RecurrenceRule();
              if (nr.exdates.isEmpty && target.recurrenceRule != null) {
                nr = nr.copyWith(
                  exdates: target.recurrenceRule!.exdates
                      .where((iso) => !parseIsoDate(iso).isBefore(newStart))
                      .toList(),
                );
              } else {
                nr = nr.copyWith(
                  exdates: nr.exdates
                      .where((iso) => !parseIsoDate(iso).isBefore(newStart))
                      .toList(),
                );
              }
              if (oldCount != null &&
                  nr.end.isCount &&
                  nr.end.countValue == oldCount) {
                final rem = oldCount - priorCount;
                nr = nr.copyWith(end: RecurrenceEnd.count(rem < 1 ? 1 : rem));
              }
              newRule = nr.normalized();
            }

            var newMaster = event.copyWith(
              id: newId,
              startDate: newStart,
              endDate: newEnd,
              recurrenceRule: newRule,
              clearRecurrenceRule: newRule == null,
              clearRecurrenceParent: true,
              clearExternal: true,
            );

            for (var i = 0; i < events.length; i++) {
              final ch = events[i];
              if (ch.recurrenceParentId == target.id &&
                  ch.originalStartDate != null &&
                  !parseIsoDate(ch.originalStartDate!).isBefore(occ)) {
                if (newMaster.recurrence.isRecurring) {
                  events[i] = ch.copyWith(recurrenceParentId: newId);
                  final origD = parseIsoDate(ch.originalStartDate!);
                  if (newMaster.matchesOccurrence(origD)) {
                    newMaster = _withAddedExdate(newMaster, origD);
                  }
                } else {
                  events[i] = ch.copyWith(clearRecurrenceParent: true);
                }
              }
            }

            _replaceOrAddEventInMemory(truncatedMaster);
            _replaceOrAddEventInMemory(newMaster);
            primaryId = newId;
          }
        case RecurringScope.all:
          applyUpdateAll(event);
      }
    } else if (op == RecurringMutationOp.delete) {
      switch (scope) {
        case RecurringScope.thisOnly:
          _replaceOrAddEventInMemory(_withAddedExdate(target, occ));
          primaryId = target.id;
        case RecurringScope.following:
          if (isFirstOccurrenceOf(target, occ)) {
            applyDeleteAll();
          } else {
            final prevDay = DateTime(occ.year, occ.month, occ.day - 1);
            final oldBase = target.recurrenceRule ?? const RecurrenceRule();
            final truncatedRule = oldBase
                .copyWith(
                  end: RecurrenceEnd.until(prevDay),
                  exdates: oldBase.exdates
                      .where((iso) => parseIsoDate(iso).isBefore(occ))
                      .toList(),
                )
                .normalized();
            _replaceOrAddEventInMemory(
              target.copyWith(
                recurrenceRule: truncatedRule,
                clearRecurrenceRule: truncatedRule == null,
              ),
            );
            events.removeWhere(
              (e) =>
                  e.recurrenceParentId == target.id &&
                  e.originalStartDate != null &&
                  !parseIsoDate(e.originalStartDate!).isBefore(occ),
            );
            primaryId = target.id;
          }
        case RecurringScope.all:
          applyDeleteAll();
      }
    }

    _syncMeta(nextEventsRev: eventsRev + 1, forceInvalidateLayout: true);
    _reconcilePeekAfterRecurringMutation(
      masterId: masterId,
      occ: occ,
      scope: scope,
      op: op,
      primaryEventId: primaryId,
      updatedEvent: event,
    );
    notifyListeners();
    return primaryId;
  }

  void toggleEventSolidAccent(String eventId) {
    final idx = events.indexWhere((e) => e.id == eventId);
    if (idx < 0) return;
    final ev = events[idx];
    upsertEvent(
      ev.copyWith(solidAccent: !ev.solidAccent),
      label: 'toggle_style',
    );
  }

  void toggleEventStriped(String eventId) {
    final idx = events.indexWhere((e) => e.id == eventId);
    if (idx < 0) return;
    final ev = events[idx];
    upsertEvent(ev.copyWith(striped: !ev.striped), label: 'toggle_style');
  }

  void setEventPrep(
    String eventId, {
    required int prepMins,
    PrepKind prepKind = PrepKind.prep,
  }) {
    final idx = events.indexWhere((e) => e.id == eventId);
    if (idx < 0) return;
    final ev = events[idx];
    final clamped = prepMins.clamp(0, maxPrepMins);
    final effectiveKind = clamped == 0 ? PrepKind.none : prepKind.orDefaultPrep;
    upsertEvent(
      ev.copyWith(prepMins: clamped, prepKind: effectiveKind),
      label: 'prep',
    );
  }

  void upsertTodo(TodoItem todo, {bool recordUndo = true}) {
    if (_bridge != null) {
      final res = _bridge!.upsertTodo(todo, recordUndo: recordUndo);
      _replaceOrInsertTodoInMemory(todo);
      if (res.syncedEvent != null) {
        _replaceOrAddEventInMemory(res.syncedEvent!);
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: res.syncedEvent != null,
      );
    } else {
      _replaceOrInsertTodoInMemory(todo);
      if (todo.scheduledEventId != null) {
        final eidx = events.indexWhere((e) => e.id == todo.scheduledEventId);
        if (eidx >= 0) {
          events[eidx] = events[eidx].copyWith(completed: todo.completed);
        }
      }
      _syncMeta(nextTodosRev: todosRev + 1, forceInvalidateLayout: true);
    }
    notifyListeners();
  }

  void addTodo(
    String title, {
    DateTime? dueDate,
    int priority = 1,
    CalendarColor color = CalendarColor.amber,
    String notes = '',
  }) {
    final trimmed = title.trim();
    if (trimmed.isEmpty) return;
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final todo = TodoItem(
      id: 'todo-$nowMs',
      title: trimmed,
      notes: notes,
      dueDate: dueDate ?? selectedDate,
      priority: priority,
      color: color,
      createdAtMs: nowMs,
    );
    upsertTodo(todo);
  }

  void toggleTodo(String id) {
    final idx = todos.indexWhere((t) => t.id == id);
    if (idx < 0) return;
    final next = todos[idx].copyWith(completed: !todos[idx].completed);
    upsertTodo(next);
  }

  void deleteTodo(
    String id, {
    bool deleteLinkedEvent = true,
    bool recordUndo = true,
  }) {
    final removedIdx = todos.indexWhere((t) => t.id == id);
    final linkedEvId = removedIdx >= 0
        ? todos[removedIdx].scheduledEventId
        : null;

    if (_bridge != null) {
      final res = _bridge!.deleteTodo(
        id,
        deleteLinkedEvent: deleteLinkedEvent,
        recordUndo: recordUndo,
      );
      todos.removeWhere((t) => t.id == id);
      if (res.deletedEventId != null) {
        events.removeWhere((e) => e.id == res.deletedEventId);
        if (peekEvent?.id == res.deletedEventId) {
          peekEvent = null;
          peekEventDate = null;
          peekExpanded = false;
        }
      } else if (!deleteLinkedEvent && linkedEvId != null) {
        final eidx = events.indexWhere((e) => e.id == linkedEvId);
        if (eidx >= 0 && events[eidx].todoId == id) {
          final unlinked = events[eidx].copyWith(clearTodoId: true);
          events[eidx] = unlinked;
          if (peekEvent?.id == linkedEvId) {
            peekEvent = unlinked;
          }
        }
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout:
            res.deletedEventId != null || (!deleteLinkedEvent && linkedEvId != null),
      );
    } else {
      todos.removeWhere((t) => t.id == id);
      if (deleteLinkedEvent && linkedEvId != null) {
        events.removeWhere((e) => e.id == linkedEvId);
      } else if (!deleteLinkedEvent && linkedEvId != null) {
        final eidx = events.indexWhere((e) => e.id == linkedEvId);
        if (eidx >= 0 && events[eidx].todoId == id) {
          events[eidx] = events[eidx].copyWith(clearTodoId: true);
        }
      }
      _reconcilePeekEvent();
      _syncMeta(nextTodosRev: todosRev + 1, forceInvalidateLayout: true);
    }
    notifyListeners();
  }

  void scheduleTodo({
    required String todoId,
    required DateTime date,
    required int startMin,
    required int endMin,
    bool allDay = false,
  }) {
    final target = dateOnly(date);
    if (_bridge != null) {
      final res = _bridge!.scheduleTodo(
        todoId: todoId,
        date: target,
        startMin: startMin,
        endMin: endMin,
        allDay: allDay,
      );
      _replaceOrInsertTodoInMemory(res.todo);
      _replaceOrAddEventInMemory(res.event);
      selectedDate = target;
      focusedMonth = DateTime(target.year, target.month);
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: true,
      );
    } else {
      final idx = todos.indexWhere((t) => t.id == todoId);
      if (idx < 0) return;
      final todo = todos[idx];
      final evId = 'ev-${DateTime.now().millisecondsSinceEpoch}';
      final ev = CalendarEvent(
        id: evId,
        title: todo.title,
        notes: todo.notes,
        startDate: target,
        endDate: target,
        allDay: allDay,
        startMin: startMin,
        endMin: endMin,
        color: todo.color,
        todoId: todo.id,
        completed: todo.completed,
      );
      events.add(ev);
      todos[idx] = todo.copyWith(scheduledEventId: evId, dueDate: target);
      selectedDate = target;
      focusedMonth = DateTime(target.year, target.month);
      _syncMeta(
        nextEventsRev: eventsRev + 1,
        nextTodosRev: todosRev + 1,
        forceInvalidateLayout: true,
      );
    }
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
        (e) => e.startMin < start + 60 && e.effectiveEndMin > start,
      );
      if (!clash) break;
      start += 30;
    }
    scheduleTodo(
      todoId: todo.id,
      date: target,
      startMin: start,
      endMin: (start + 60).clamp(15, 24 * 60),
    );
  }

  void unscheduleTodo(String todoId) {
    if (_bridge != null) {
      final res = _bridge!.unscheduleTodo(todoId);
      _replaceOrInsertTodoInMemory(res.todo);
      if (res.removedEventId != null) {
        events.removeWhere((e) => e.id == res.removedEventId);
        if (peekEvent?.id == res.removedEventId) {
          peekEvent = null;
          peekEventDate = null;
          peekExpanded = false;
        }
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: true,
      );
    } else {
      final idx = todos.indexWhere((t) => t.id == todoId);
      if (idx < 0) return;
      final evId = todos[idx].scheduledEventId;
      todos[idx] = todos[idx].copyWith(clearScheduledEventId: true);
      if (evId != null) {
        events.removeWhere((e) => e.id == evId);
      }
      _reconcilePeekEvent();
      _syncMeta(
        nextEventsRev: eventsRev + 1,
        nextTodosRev: todosRev + 1,
        forceInvalidateLayout: true,
      );
    }
    notifyListeners();
  }

  TodoItem? convertEventToTodo(String eventId, {bool removeEvent = false}) {
    if (_bridge != null) {
      final res = _bridge!.convertEventToTodo(
        eventId,
        removeEvent: removeEvent,
      );
      _replaceOrInsertTodoInMemory(res.todo);
      if (res.removedEventId != null) {
        events.removeWhere((e) => e.id == res.removedEventId);
        for (var i = 0; i < todos.length; i++) {
          if (todos[i].scheduledEventId == res.removedEventId) {
            todos[i] = todos[i].copyWith(clearScheduledEventId: true);
          }
        }
        if (peekEvent?.id == res.removedEventId) {
          peekEvent = null;
          peekEventDate = null;
          peekExpanded = false;
        }
      }
      _syncMeta(
        nextEventsRev: res.eventsRev,
        nextTodosRev: res.todosRev,
        nextCanUndo: res.canUndo,
        nextCanRedo: res.canRedo,
        forceInvalidateLayout: res.removedEventId != null,
      );
      notifyListeners();
      return res.todo;
    }

    final idx = events.indexWhere((e) => e.id == eventId);
    if (idx < 0) return null;
    final ev = events[idx];
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final todo = TodoItem(
      id: 'todo-$nowMs',
      title: ev.title,
      notes: ev.notes,
      dueDate: ev.startDate,
      priority: 1,
      color: ev.color,
      completed: ev.completed,
      scheduledEventId: null,
      createdAtMs: nowMs,
    );
    todos.insert(0, todo);
    if (removeEvent) {
      events.removeAt(idx);
      for (var i = 0; i < todos.length; i++) {
        if (todos[i].scheduledEventId == eventId) {
          todos[i] = todos[i].copyWith(clearScheduledEventId: true);
        }
      }
      if (peekEvent?.id == eventId) {
        peekEvent = null;
        peekEventDate = null;
        peekExpanded = false;
      }
    }
    _syncMeta(
      nextEventsRev: eventsRev + 1,
      nextTodosRev: todosRev + 1,
      forceInvalidateLayout: true,
    );
    notifyListeners();
    return todo;
  }

  /// 批量写入/删除日程并同步内存与布局缓存（适用于外部同步或批量导入）。
  void applyEventBatch({
    List<CalendarEvent> upserts = const [],
    List<String> deleteIds = const [],
  }) {
    if (_bridge != null) {
      final nextRev = _bridge!.applyEventBatch(
        upserts: upserts,
        deleteIds: deleteIds,
      );
      if (deleteIds.isNotEmpty) {
        final delSet = deleteIds.toSet();
        events.removeWhere((e) => delSet.contains(e.id));
      }
      for (final ev in upserts) {
        _replaceOrAddEventInMemory(ev);
      }
      _reconcilePeekEvent();
      _syncMeta(nextEventsRev: nextRev, forceInvalidateLayout: true);
    } else {
      if (deleteIds.isNotEmpty) {
        final delSet = deleteIds.toSet();
        events.removeWhere((e) => delSet.contains(e.id));
      }
      for (final ev in upserts) {
        _replaceOrAddEventInMemory(ev);
      }
      _reconcilePeekEvent();
      _syncMeta(nextEventsRev: eventsRev + 1, forceInvalidateLayout: true);
    }
    notifyListeners();
  }

  /// 解析并应用只读 `.ics` 订阅源，自动重载快照与全部缓存。
  ({int upserted, int deleted}) icsParseAndApply({
    required String raw,
    required String feedId,
    required CalendarColor color,
  }) {
    if (_bridge == null || !initialized) {
      return (upserted: 0, deleted: 0);
    }
    final res = _bridge!.icsParseAndApply(
      raw: raw,
      feedId: feedId,
      color: color,
    );
    _reloadSnapshot();
    _reconcilePeekEvent();
    notifyListeners();
    return (upserted: res.upserted, deleted: res.deleted);
  }

  /// 恢复 `.day0backup` 快照（合并或整库替换），同步刷新内存、偏好、历史栈与所有布局缓存。
  ({int restoredEvents, int restoredTodos, String? safetyPath}) backupRestore({
    required String raw,
    required RestoreMode mode,
    String? safetyBackupDir,
    String? deviceName,
  }) {
    if (_bridge == null || !initialized) {
      throw StateError('Day0Controller not initialized');
    }
    final res = _bridge!.backupRestore(
      raw: raw,
      mode: mode,
      safetyBackupDir: safetyBackupDir,
      deviceName: deviceName,
    );
    events = res.events;
    todos = res.todos;
    prefs = res.prefs;
    _lastSyncablePrefsSig = prefs.syncableSignature;
    screenTimeRev = res.screenTimeRev;
    _clearStCaches();
    peekStItem = null;
    peekStExpanded = false;
    _reconcilePeekEvent();
    _lunarCache.clear();
    _syncMeta(
      nextEventsRev: res.eventsRev,
      nextTodosRev: res.todosRev,
      nextCanUndo: res.canUndo,
      nextCanRedo: res.canRedo,
      forceInvalidateLayout: true,
    );
    _enforceScreenTimeDisabledInvariant();
    syncRestoreEpoch += 1;
    notifyListeners();
    return (
      restoredEvents: res.restoredEvents,
      restoredTodos: res.restoredTodos,
      safetyPath: res.safetyPath,
    );
  }

  /// 保存或清除本地三向同步基线快照（`rev == 0` 时清除；提供 `raw` 时从指定快照解析，避免并发编辑漂移）。
  int backupSaveSyncBase(int rev, {String? raw}) {
    if (_bridge == null || !initialized) return 0;
    return _bridge!.backupSaveSyncBase(rev, raw: raw);
  }

  /// 执行三向冲突解决并同步刷新内存、偏好、历史栈与全部布局/屏幕时间缓存。
  BackupResolveResult backupResolveConflict({
    required String remoteRaw,
    required int remoteRev,
    int? lastRemoteRev,
    int? localEditTs,
    ConflictResolutionRequest resolution = const ConflictResolutionRequest(),
    String? safetyBackupDir,
    String? deviceName,
  }) {
    if (_bridge == null || !initialized) {
      throw StateError('Day0Controller not initialized');
    }
    final res = _bridge!.backupResolveConflict(
      remoteRaw: remoteRaw,
      remoteRev: remoteRev,
      lastRemoteRev: lastRemoteRev,
      localEditTs: localEditTs,
      resolution: resolution,
      safetyBackupDir: safetyBackupDir,
      deviceName: deviceName,
    );
    events = res.events;
    todos = res.todos;
    prefs = res.prefs;
    _lastSyncablePrefsSig = prefs.syncableSignature;
    screenTimeRev = res.screenTimeRev;
    _clearStCaches();
    peekStItem = null;
    peekStExpanded = false;
    _reconcilePeekEvent();
    _lunarCache.clear();
    _syncMeta(
      nextEventsRev: res.eventsRev,
      nextTodosRev: res.todosRev,
      nextCanUndo: res.canUndo,
      nextCanRedo: res.canRedo,
      forceInvalidateLayout: true,
    );
    _enforceScreenTimeDisabledInvariant();
    syncRestoreEpoch += 1;
    notifyListeners();
    return res;
  }

  bool undo() {
    if (_bridge == null || !initialized) return false;
    final res = _bridge!.undo(prefs.lang);
    if (res.applied) {
      events = res.events;
      todos = res.todos;
      lastUndoToast = res.label;
      _reconcilePeekEvent();
    }
    _syncMeta(
      nextEventsRev: res.eventsRev,
      nextTodosRev: res.todosRev,
      nextCanUndo: res.canUndo,
      nextCanRedo: res.canRedo,
      forceInvalidateLayout: res.applied,
    );
    notifyListeners();
    return res.applied;
  }

  bool redo() {
    if (_bridge == null || !initialized) return false;
    final res = _bridge!.redo(prefs.lang);
    if (res.applied) {
      events = res.events;
      todos = res.todos;
      lastUndoToast = res.label;
      _reconcilePeekEvent();
    }
    _syncMeta(
      nextEventsRev: res.eventsRev,
      nextTodosRev: res.todosRev,
      nextCanUndo: res.canUndo,
      nextCanRedo: res.canRedo,
      forceInvalidateLayout: res.applied,
    );
    notifyListeners();
    return res.applied;
  }

  void clearUndoToast() {
    if (lastUndoToast == null) return;
    lastUndoToast = null;
    notifyListeners();
  }

  void flush() {
    _bridge?.flush();
  }

  void shrinkMemory() {
    _clearStCaches();
    _bridge?.shrinkMemory();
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
    PrepKind? prepKind,
    int? followupMins,
    bool hasFollowupOverride = false,
    CalendarColor? color,
    NlTargetKind? target,
    bool? allDay,
    Recurrence? recurrence,
    RecurrenceRule? recurrenceRule,
    bool hasRecurrenceRuleOverride = false,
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
      prepKind: prepKind,
      followupMins: followupMins,
      hasFollowupOverride: hasFollowupOverride,
      color: color,
      target: target,
      allDay: allDay,
      recurrence: recurrence,
      recurrenceRule: recurrenceRule,
      hasRecurrenceRuleOverride: hasRecurrenceRuleOverride,
      hiddenColors: hiddenColors,
    );
  }

  void enterNlPicking({
    required String query,
    required ParsedSchedule spec,
    required List<SlotCandidate> candidates,
    ({String? icon, bool solidAccent, bool striped, bool secondary})?
    eventOverrides,
  }) {
    nlPicking = true;
    nlPickingQuery = query;
    nlSpec = spec;
    nlCandidates = candidates;
    nlSelectedCandidateId = candidates.isNotEmpty ? candidates.first.id : null;
    nlEventOverrides = eventOverrides;
    peekEvent = null;
    peekEventDate = null;
    peekExpanded = false;
    peekStItem = null;
    peekStExpanded = false;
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

  ({
    List<CalendarEvent> createdEvents,
    TodoItem? createdTodo,
    bool canUndo,
    bool canRedo,
    int eventsRev,
    int todosRev,
  })?
  commitNl({
    ParsedSchedule? spec,
    SlotCandidate? candidate,
    ({String? icon, bool solidAccent, bool striped, bool secondary})?
    eventOverrides,
  }) {
    final activeSpec = spec ?? nlSpec;
    if (activeSpec == null || _bridge == null) return null;
    final overrides = eventOverrides ?? nlEventOverrides;
    final res = _bridge!.commitNl(
      spec: activeSpec,
      candidate: candidate,
      lang: prefs.lang,
      icon: overrides?.icon,
      solidAccent: overrides?.solidAccent ?? false,
      striped: overrides?.striped ?? false,
      secondary: overrides?.secondary ?? false,
    );
    for (final ev in res.createdEvents) {
      _replaceOrAddEventInMemory(ev);
    }
    if (res.createdTodo != null) {
      _replaceOrInsertTodoInMemory(res.createdTodo!);
    }
    if (candidate != null) {
      selectedDate = dateOnly(candidate.date);
      focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    } else if (res.createdEvents.isNotEmpty) {
      selectedDate = dateOnly(res.createdEvents.first.startDate);
      focusedMonth = DateTime(selectedDate.year, selectedDate.month);
    }
    _syncMeta(
      nextEventsRev: res.eventsRev,
      nextTodosRev: res.todosRev,
      nextCanUndo: res.canUndo,
      nextCanRedo: res.canRedo,
      forceInvalidateLayout: true,
    );
    if (nlPicking) {
      nlPicking = false;
      nlPickingQuery = '';
      nlSpec = null;
      nlCandidates = [];
      nlSelectedCandidateId = null;
      nlEventOverrides = null;
    }
    notifyListeners();
    return res;
  }

  void commitNlCandidate(
    SlotCandidate candidate, {
    ParsedSchedule? spec,
    ({String? icon, bool solidAccent, bool striped, bool secondary})?
    eventOverrides,
  }) {
    commitNl(
      spec: spec,
      candidate: candidate,
      eventOverrides: eventOverrides,
    );
  }

  void exitNlPicking() {
    if (!nlPicking) return;
    nlPicking = false;
    nlPickingQuery = '';
    nlSpec = null;
    nlCandidates = [];
    nlSelectedCandidateId = null;
    nlEventOverrides = null;
    notifyListeners();
  }

  // ───────────────────────── 偏好与设置 ─────────────────────────

  void updatePrefs(AppPrefs next) {
    final prevSig = _lastSyncablePrefsSig;
    final langChanged = next.lang != prefs.lang;
    prefs = _bridge?.savePrefs(next) ?? next;
    final nextSig = prefs.syncableSignature;
    if (nextSig != prevSig) {
      _lastSyncablePrefsSig = nextSig;
      _prefsRev += 1;
    }
    _lunarCache.clear();
    if (langChanged) {
      _clearStCaches();
    }
    _invalidateLayoutCaches();
    _enforceScreenTimeDisabledInvariant();
    notifyListeners();
  }

  void toggleMonthDarkDay(DateTime day) {
    final key = formatIsoDate(day);
    final next = Set<String>.from(prefs.monthDarkDays);
    if (!next.remove(key)) {
      next.add(key);
    }
    updatePrefs(prefs.copyWith(monthDarkDays: next));
  }

  void setDayIcon(DateTime day, String? iconKey) {
    final key = formatIsoDate(day);
    final next = Map<String, String>.from(prefs.dayIcons);
    if (iconKey == null || iconKey.trim().isEmpty) {
      next.remove(key);
    } else {
      next[key] = iconKey.trim();
    }
    updatePrefs(prefs.copyWith(dayIcons: next));
  }

  void toggleHiddenColor(CalendarColor c) {
    if (hiddenColors.contains(c)) {
      hiddenColors.remove(c);
    } else {
      hiddenColors.add(c);
    }
    _invalidateLayoutCaches();
    notifyListeners();
  }
}

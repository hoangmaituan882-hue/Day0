import 'package:flutter/foundation.dart';

enum AppLang {
  zh,
  ja;

  static AppLang fromJson(String? s) => s == 'ja' ? AppLang.ja : AppLang.zh;
  String toJson() => name;
  String get nativeName => this == AppLang.zh ? '简体中文' : '日本語';
}

enum CardStyle {
  classic,
  solid;

  static CardStyle fromJson(String? s) =>
      s == 'solid' ? CardStyle.solid : CardStyle.classic;
  String toJson() => name;
}

enum CalendarColor {
  mint,
  amber,
  lavender,
  coral,
  sky,
  slate;

  static CalendarColor fromJson(String? s) => CalendarColor.values.firstWhere(
    (c) => c.name == s,
    orElse: () => CalendarColor.mint,
  );
  String toJson() => name;

  String labelFor(AppLang lang) {
    return switch ((lang, this)) {
      (AppLang.zh, CalendarColor.mint) => '日常 / 健康',
      (AppLang.zh, CalendarColor.amber) => '工作 / 交付',
      (AppLang.zh, CalendarColor.lavender) => '生活 / 个人',
      (AppLang.zh, CalendarColor.coral) => '重要 / 焦点',
      (AppLang.zh, CalendarColor.sky) => '学习 / 探索',
      (AppLang.zh, CalendarColor.slate) => '其他 / 占位',
      (AppLang.ja, CalendarColor.mint) => '日常・健康',
      (AppLang.ja, CalendarColor.amber) => '仕事・納品',
      (AppLang.ja, CalendarColor.lavender) => '暮らし・個人',
      (AppLang.ja, CalendarColor.coral) => '重要・集中',
      (AppLang.ja, CalendarColor.sky) => '学習・探求',
      (AppLang.ja, CalendarColor.slate) => 'その他',
    };
  }
}

enum Recurrence {
  none,
  daily,
  weekdays,
  weekly,
  monthly;

  static Recurrence fromJson(String? s) => Recurrence.values.firstWhere(
    (r) => r.name == s,
    orElse: () => Recurrence.none,
  );
  String toJson() => name;
  bool get isRecurring => this != Recurrence.none;

  String labelFor(AppLang lang) {
    return switch ((lang, this)) {
      (AppLang.zh, Recurrence.none) => '不重复',
      (AppLang.zh, Recurrence.daily) => '每天',
      (AppLang.zh, Recurrence.weekdays) => '工作日',
      (AppLang.zh, Recurrence.weekly) => '每周',
      (AppLang.zh, Recurrence.monthly) => '每月',
      (AppLang.ja, Recurrence.none) => 'なし',
      (AppLang.ja, Recurrence.daily) => '毎日',
      (AppLang.ja, Recurrence.weekdays) => '平日',
      (AppLang.ja, Recurrence.weekly) => '毎週',
      (AppLang.ja, Recurrence.monthly) => '毎月',
    };
  }

  bool matchesDay(DateTime origin, DateTime day) {
    final o = dateOnly(origin);
    final d = dateOnly(day);
    if (d.isBefore(o)) return false;
    return switch (this) {
      Recurrence.none => d == o,
      Recurrence.daily => true,
      Recurrence.weekdays => d.weekday <= 5,
      Recurrence.weekly => d.weekday == o.weekday,
      Recurrence.monthly => d.day == o.day,
    };
  }
}

enum MobileViewMode { list, split, timeline, weekGrid }

enum WeekCardSize {
  small,
  medium,
  large;

  double get height => switch (this) {
    WeekCardSize.small => 84.0,
    WeekCardSize.medium => 142.0,
    WeekCardSize.large => 204.0,
  };

  int get maxVisibleEvents => switch (this) {
    WeekCardSize.small => 1,
    WeekCardSize.medium => 3,
    WeekCardSize.large => 6,
  };
}

@immutable
class CalendarEvent {
  final String id;
  final String title;
  final String notes;
  final DateTime startDate;
  final DateTime endDate;
  final bool allDay;
  final int startMin;
  final int endMin;
  final CalendarColor color;
  final Recurrence recurrence;
  final String? todoId;
  final bool completed;
  final bool secondary;

  const CalendarEvent({
    required this.id,
    required this.title,
    this.notes = '',
    required this.startDate,
    required this.endDate,
    this.allDay = false,
    required this.startMin,
    required this.endMin,
    this.color = CalendarColor.mint,
    this.recurrence = Recurrence.none,
    this.todoId,
    this.completed = false,
    this.secondary = false,
  });

  int get durationMins => (endMin - startMin).clamp(15, 24 * 60);

  String get timeRangeLabel =>
      '${formatMinutes(startMin)} – ${formatMinutes(endMin)}';

  CalendarEvent copyWith({
    String? id,
    String? title,
    String? notes,
    DateTime? startDate,
    DateTime? endDate,
    bool? allDay,
    int? startMin,
    int? endMin,
    CalendarColor? color,
    Recurrence? recurrence,
    String? todoId,
    bool? completed,
    bool? secondary,
  }) {
    return CalendarEvent(
      id: id ?? this.id,
      title: title ?? this.title,
      notes: notes ?? this.notes,
      startDate: startDate ?? this.startDate,
      endDate: endDate ?? this.endDate,
      allDay: allDay ?? this.allDay,
      startMin: startMin ?? this.startMin,
      endMin: endMin ?? this.endMin,
      color: color ?? this.color,
      recurrence: recurrence ?? this.recurrence,
      todoId: todoId ?? this.todoId,
      completed: completed ?? this.completed,
      secondary: secondary ?? this.secondary,
    );
  }

  factory CalendarEvent.fromJson(Map<String, dynamic> m) {
    final sd = parseIsoDate(m['start_date'] as String);
    final ed = parseIsoDate(m['end_date'] as String);
    return CalendarEvent(
      id: m['id'] as String,
      title: m['title'] as String,
      notes: (m['notes'] as String?) ?? '',
      startDate: sd,
      endDate: ed,
      allDay: (m['all_day'] as bool?) ?? false,
      startMin: (m['start_min'] as num).toInt(),
      endMin: (m['end_min'] as num).toInt(),
      color: CalendarColor.fromJson(m['color'] as String?),
      recurrence: Recurrence.fromJson(m['recurrence'] as String?),
      todoId: m['todo_id'] as String?,
      completed: (m['completed'] as bool?) ?? false,
      secondary: (m['secondary'] as bool?) ?? false,
    );
  }

  Map<String, dynamic> toJson() => {
    'id': id,
    'title': title,
    'notes': notes,
    'start_date': formatIsoDate(startDate),
    'end_date': formatIsoDate(endDate),
    'all_day': allDay,
    'start_min': startMin,
    'end_min': endMin,
    'color': color.toJson(),
    'recurrence': recurrence.toJson(),
    'todo_id': todoId,
    'completed': completed,
    'secondary': secondary,
  };
}

@immutable
class TodoItem {
  final String id;
  final String title;
  final String notes;
  final DateTime? dueDate;
  final int priority;
  final CalendarColor color;
  final bool completed;
  final String? scheduledEventId;
  final int createdAtMs;

  const TodoItem({
    required this.id,
    required this.title,
    this.notes = '',
    this.dueDate,
    this.priority = 1,
    this.color = CalendarColor.amber,
    this.completed = false,
    this.scheduledEventId,
    required this.createdAtMs,
  });

  TodoItem copyWith({
    String? title,
    String? notes,
    DateTime? dueDate,
    int? priority,
    CalendarColor? color,
    bool? completed,
    String? scheduledEventId,
  }) {
    return TodoItem(
      id: id,
      title: title ?? this.title,
      notes: notes ?? this.notes,
      dueDate: dueDate ?? this.dueDate,
      priority: priority ?? this.priority,
      color: color ?? this.color,
      completed: completed ?? this.completed,
      scheduledEventId: scheduledEventId ?? this.scheduledEventId,
      createdAtMs: createdAtMs,
    );
  }

  factory TodoItem.fromJson(Map<String, dynamic> m) => TodoItem(
    id: m['id'] as String,
    title: m['title'] as String,
    notes: (m['notes'] as String?) ?? '',
    dueDate: m['due_date'] != null ? parseIsoDate(m['due_date'] as String) : null,
    priority: (m['priority'] as num?)?.toInt() ?? 0,
    color: CalendarColor.fromJson(m['color'] as String?),
    completed: (m['completed'] as bool?) ?? false,
    scheduledEventId: m['scheduled_event_id'] as String?,
    createdAtMs: (m['created_at_ms'] as num?)?.toInt() ?? 0,
  );

  Map<String, dynamic> toJson() => {
    'id': id,
    'title': title,
    'notes': notes,
    'due_date': dueDate != null ? formatIsoDate(dueDate!) : null,
    'priority': priority,
    'color': color.toJson(),
    'completed': completed,
    'scheduled_event_id': scheduledEventId,
    'created_at_ms': createdAtMs,
  };
}

@immutable
class AppPrefs {
  final int daysCount;
  final double hourHeight;
  final bool sidebarOpen;
  final bool todoOpen;
  final String viewMode;
  final bool darkMode;
  final bool focusMask;
  final bool showLunar;
  final AppLang lang;
  final CardStyle cardStyle;

  const AppPrefs({
    this.daysCount = 1,
    this.hourHeight = 62.0,
    this.sidebarOpen = false,
    this.todoOpen = false,
    this.viewMode = 'grid',
    this.darkMode = false,
    this.focusMask = false,
    this.showLunar = false,
    this.lang = AppLang.zh,
    this.cardStyle = CardStyle.classic,
  });

  AppPrefs copyWith({
    int? daysCount,
    double? hourHeight,
    bool? darkMode,
    bool? focusMask,
    bool? showLunar,
    AppLang? lang,
    CardStyle? cardStyle,
  }) {
    return AppPrefs(
      daysCount: daysCount ?? this.daysCount,
      hourHeight: hourHeight ?? this.hourHeight,
      sidebarOpen: sidebarOpen,
      todoOpen: todoOpen,
      viewMode: viewMode,
      darkMode: darkMode ?? this.darkMode,
      focusMask: focusMask ?? this.focusMask,
      showLunar: showLunar ?? this.showLunar,
      lang: lang ?? this.lang,
      cardStyle: cardStyle ?? this.cardStyle,
    );
  }

  factory AppPrefs.fromJson(Map<String, dynamic> m) => AppPrefs(
    daysCount: (m['days_count'] as num?)?.toInt() ?? 1,
    hourHeight: (m['hour_height'] as num?)?.toDouble() ?? 62.0,
    sidebarOpen: (m['sidebar_open'] as bool?) ?? false,
    todoOpen: (m['todo_open'] as bool?) ?? false,
    viewMode: (m['view_mode'] as String?) ?? 'grid',
    darkMode: (m['dark_mode'] as bool?) ?? false,
    focusMask: (m['focus_mask'] as bool?) ?? false,
    showLunar: (m['show_lunar'] as bool?) ?? false,
    lang: AppLang.fromJson(m['lang'] as String?),
    cardStyle: CardStyle.fromJson(m['card_style'] as String?),
  );

  Map<String, dynamic> toJson() => {
    'days_count': daysCount,
    'hour_height': hourHeight,
    'sidebar_open': sidebarOpen,
    'todo_open': todoOpen,
    'view_mode': viewMode,
    'dark_mode': darkMode,
    'focus_mask': focusMask,
    'show_lunar': showLunar,
    'lang': lang.toJson(),
    'card_style': cardStyle.toJson(),
  };
}

@immutable
class AllDaySpan {
  final String eventId;
  final String title;
  final CalendarColor color;
  final int colStart;
  final int colSpan;
  final int lane;
  final int totalDays;

  const AllDaySpan({
    required this.eventId,
    required this.title,
    required this.color,
    required this.colStart,
    required this.colSpan,
    required this.lane,
    required this.totalDays,
  });

  factory AllDaySpan.fromJson(Map<String, dynamic> m) => AllDaySpan(
    eventId: m['event_id'] as String,
    title: m['title'] as String,
    color: CalendarColor.fromJson(m['color'] as String?),
    colStart: (m['col_start'] as num).toInt(),
    colSpan: (m['col_span'] as num).toInt(),
    lane: (m['lane'] as num).toInt(),
    totalDays: (m['total_days'] as num).toInt(),
  );
}

@immutable
class AdaptiveGridBlock {
  final bool isCluster;
  final CalendarEvent? event;
  final List<CalendarEvent> clusterEvents;
  final int clusterCount;
  final int startMin;
  final int endMin;
  final int subCol;
  final int subCols;

  const AdaptiveGridBlock({
    required this.isCluster,
    this.event,
    this.clusterEvents = const [],
    this.clusterCount = 0,
    required this.startMin,
    required this.endMin,
    required this.subCol,
    required this.subCols,
  });

  factory AdaptiveGridBlock.fromJson(Map<String, dynamic> m) {
    final kind = m['kind'] as Map<String, dynamic>;
    final isCluster = kind['type'] == 'cluster';
    return AdaptiveGridBlock(
      isCluster: isCluster,
      event: isCluster
          ? null
          : CalendarEvent.fromJson(kind['event'] as Map<String, dynamic>),
      clusterEvents: isCluster
          ? ((kind['events'] as List<dynamic>?) ?? const [])
              .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
              .toList()
          : const [],
      clusterCount: isCluster ? (kind['count'] as num).toInt() : 0,
      startMin: (m['start_min'] as num).toInt(),
      endMin: (m['end_min'] as num).toInt(),
      subCol: (m['sub_col'] as num).toInt(),
      subCols: (m['sub_cols'] as num).toInt(),
    );
  }
}

@immutable
class LayoutAdaptiveResult {
  final List<AllDaySpan> allDay;
  final int allDayLanes;
  final List<List<AdaptiveGridBlock>> columns;

  const LayoutAdaptiveResult({
    required this.allDay,
    required this.allDayLanes,
    required this.columns,
  });

  factory LayoutAdaptiveResult.fromJson(Map<String, dynamic> m) =>
      LayoutAdaptiveResult(
        allDay: ((m['all_day'] as List<dynamic>?) ?? const [])
            .map((e) => AllDaySpan.fromJson(e as Map<String, dynamic>))
            .toList(),
        allDayLanes: (m['all_day_lanes'] as num?)?.toInt() ?? 0,
        columns: ((m['columns'] as List<dynamic>?) ?? const [])
            .map(
              (col) => (col as List<dynamic>)
                  .map(
                    (b) =>
                        AdaptiveGridBlock.fromJson(b as Map<String, dynamic>),
                  )
                  .toList(),
            )
            .toList(),
      );
}

@immutable
class NlToken {
  final String kind;
  final String text;
  const NlToken({required this.kind, required this.text});

  factory NlToken.fromJson(Map<String, dynamic> m) =>
      NlToken(kind: m['kind'] as String, text: m['text'] as String);
}

enum CandidateTier {
  perfect,
  good,
  fallback;

  static CandidateTier fromJson(String? s) => switch (s) {
    'perfect' => CandidateTier.perfect,
    'good' => CandidateTier.good,
    _ => CandidateTier.fallback,
  };
}

@immutable
class ConstraintCheck {
  final String label;
  final bool satisfied;
  const ConstraintCheck({required this.label, required this.satisfied});

  factory ConstraintCheck.fromJson(Map<String, dynamic> m) => ConstraintCheck(
    label: m['label'] as String,
    satisfied: m['satisfied'] as bool,
  );
}

@immutable
class SlotCandidate {
  final int id;
  final DateTime date;
  final int startMin;
  final int endMin;
  final (int, int)? prepSlot;
  final (int, int)? followupSlot;
  final CandidateTier tier;
  final List<ConstraintCheck> checks;
  final Map<String, dynamic> rawJson;

  const SlotCandidate({
    required this.id,
    required this.date,
    required this.startMin,
    required this.endMin,
    this.prepSlot,
    this.followupSlot,
    required this.tier,
    required this.checks,
    required this.rawJson,
  });

  factory SlotCandidate.fromJson(Map<String, dynamic> m) {
    (int, int)? parseTuple(dynamic v) {
      if (v is List && v.length == 2) {
        return ((v[0] as num).toInt(), (v[1] as num).toInt());
      }
      return null;
    }

    return SlotCandidate(
      id: (m['id'] as num).toInt(),
      date: parseIsoDate(m['date'] as String),
      startMin: (m['start_min'] as num).toInt(),
      endMin: (m['end_min'] as num).toInt(),
      prepSlot: parseTuple(m['prep_slot']),
      followupSlot: parseTuple(m['followup_slot']),
      tier: CandidateTier.fromJson(m['tier'] as String?),
      checks: ((m['checks'] as List<dynamic>?) ?? const [])
          .map((c) => ConstraintCheck.fromJson(c as Map<String, dynamic>))
          .toList(),
      rawJson: m,
    );
  }
}

@immutable
class ParsedSchedule {
  final String title;
  final DateTime? date;
  final bool daySoft;
  final Map<String, dynamic>? time;
  final bool timeSoft;
  final int durationMins;
  final int? prepMins;
  final int? followupMins;
  final Recurrence recurrence;
  final CalendarColor color;
  final List<NlToken> tokens;
  final Map<String, dynamic> rawJson;

  const ParsedSchedule({
    required this.title,
    this.date,
    this.daySoft = false,
    this.time,
    this.timeSoft = false,
    this.durationMins = 60,
    this.prepMins,
    this.followupMins,
    this.recurrence = Recurrence.none,
    this.color = CalendarColor.amber,
    this.tokens = const [],
    this.rawJson = const {},
  });

  bool get isExactSingle =>
      time != null && time!['type'] == 'exact' && !daySoft && !timeSoft;

  String timeDisplay(AppLang lang) {
    if (time == null) return lang == AppLang.zh ? '任意时段' : '指定なし';
    if (time!['type'] == 'exact') {
      return formatMinutes((time!['value'] as num).toInt());
    }
    final v = time!['value'] as Map<String, dynamic>;
    final kind = v['kind'] as String?;
    return switch ((lang, kind)) {
      (AppLang.zh, 'early_morning') => '7–10点',
      (AppLang.zh, 'morning') => '8–12点',
      (AppLang.zh, 'noon') => '12–14点',
      (AppLang.zh, 'afternoon') => '13–18点',
      (AppLang.zh, 'evening') => '18–22点',
      (AppLang.ja, 'early_morning') => '7–10時',
      (AppLang.ja, 'morning') => '8–12時',
      (AppLang.ja, 'noon') => '12–14時',
      (AppLang.ja, 'afternoon') => '13–18時',
      (AppLang.ja, 'evening') => '18–22時',
      _ => '${formatMinutes((v['start_min'] as num).toInt())}–${formatMinutes((v['end_min'] as num).toInt())}',
    };
  }

  factory ParsedSchedule.fromJson(Map<String, dynamic> m) => ParsedSchedule(
    title: (m['title'] as String?) ?? '',
    date: m['date'] != null ? parseIsoDate(m['date'] as String) : null,
    daySoft: (m['day_soft'] as bool?) ?? false,
    time: m['time'] as Map<String, dynamic>?,
    timeSoft: (m['time_soft'] as bool?) ?? false,
    durationMins: (m['duration_mins'] as num?)?.toInt() ?? 60,
    prepMins: (m['prep_mins'] as num?)?.toInt(),
    followupMins: (m['followup_mins'] as num?)?.toInt(),
    recurrence: Recurrence.fromJson(m['recurrence'] as String?),
    color: CalendarColor.fromJson(m['color'] as String?),
    tokens: ((m['tokens'] as List<dynamic>?) ?? const [])
        .map((t) => NlToken.fromJson(t as Map<String, dynamic>))
        .toList(),
    rawJson: m,
  );
}

// ───────────────────────── 日期与时间纯工具函数 ─────────────────────────

DateTime dateOnly(DateTime d) => DateTime(d.year, d.month, d.day);

DateTime parseIsoDate(String s) {
  final parts = s.split('-');
  return DateTime(
    int.parse(parts[0]),
    int.parse(parts[1]),
    int.parse(parts[2]),
  );
}

String formatIsoDate(DateTime d) =>
    '${d.year.toString().padLeft(4, '0')}-${d.month.toString().padLeft(2, '0')}-${d.day.toString().padLeft(2, '0')}';

String formatMinutes(int mins) {
  final clamped = mins.clamp(0, 24 * 60);
  final h = clamped ~/ 60;
  final m = clamped % 60;
  return '$h:${m.toString().padLeft(2, '0')}';
}

String formatMinutesPadded(int mins) {
  final clamped = mins.clamp(0, 24 * 60);
  final h = clamped ~/ 60;
  final m = clamped % 60;
  return '${h.toString().padLeft(2, '0')}:${m.toString().padLeft(2, '0')}';
}

String formatDurationShort(int mins) {
  final h = mins ~/ 60;
  final m = mins % 60;
  if (h == 0) return '${m}m';
  if (m == 0) return '${h}h';
  return '${h}h ${m.toString().padLeft(2, '0')}m';
}

String weekdayShort(DateTime d, AppLang lang) {
  const zh = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
  const ja = ['月', '火', '水', '木', '金', '土', '日'];
  return (lang == AppLang.zh ? zh : ja)[d.weekday - 1];
}

String weekdaySingle(DateTime d, AppLang lang) {
  const zh = ['一', '二', '三', '四', '五', '六', '日'];
  const ja = ['月', '火', '水', '木', '金', '土', '日'];
  return (lang == AppLang.zh ? zh : ja)[d.weekday - 1];
}

String weekdayLong(DateTime d, AppLang lang) {
  const zh = ['星期一', '星期二', '星期三', '星期四', '星期五', '星期六', '星期日'];
  const ja = ['月曜日', '火曜日', '水曜日', '木曜日', '金曜日', '土曜日', '日曜日'];
  return (lang == AppLang.zh ? zh : ja)[d.weekday - 1];
}

int isoWeekNumber(DateTime date) {
  final d = DateTime.utc(date.year, date.month, date.day);
  final dayOfYear = d.difference(DateTime.utc(d.year, 1, 1)).inDays + 1;
  final woy = ((dayOfYear - d.weekday + 10) / 7).floor();
  return woy < 1 ? 52 : (woy > 53 ? 1 : woy);
}

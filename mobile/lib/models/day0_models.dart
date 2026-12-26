import 'dart:convert';

import 'package:flutter/foundation.dart';

const int maxPrepMins = 180;
const int maxDayEndHour = 28;
const int maxDayEndMins = maxDayEndHour * 60;

enum AppLang {
  zh,
  ja;

  static AppLang fromJson(String? s) => s == 'ja' ? AppLang.ja : AppLang.zh;
  String toJson() => name;
  String get nativeName => this == AppLang.zh ? '简体中文' : '日本語';
}

enum CardStyle {
  classic,
  solid,
  mixed;

  static CardStyle fromJson(String? s) => switch (s?.toLowerCase()) {
    'solid' => CardStyle.solid,
    'mixed' => CardStyle.mixed,
    _ => CardStyle.classic,
  };
  String toJson() => name;

  bool isSolidFor(bool solidAccent) => switch (this) {
    CardStyle.classic => false,
    CardStyle.solid => true,
    CardStyle.mixed => solidAccent,
  };

  CardStyle resolveFor(bool solidAccent) =>
      isSolidFor(solidAccent) ? CardStyle.solid : CardStyle.classic;
}

/// 日程卡片配色方案（命名 `Day0ColorScheme` 以避免与 Flutter Material `ColorScheme` 冲突）。
enum Day0ColorScheme {
  day0,
  apple,
  microsoft;

  static Day0ColorScheme fromJson(String? s) => switch (s?.toLowerCase()) {
    'apple' => Day0ColorScheme.apple,
    'microsoft' => Day0ColorScheme.microsoft,
    _ => Day0ColorScheme.day0,
  };
  String toJson() => name;
}

/// 10 种语义日历色系（与桌面端 `day0-core::model::CalendarColor` 光谱顺序与别名 1:1 对齐）。
enum CalendarColor {
  coral,
  amber,
  sun,
  mint,
  teal,
  sky,
  lavender,
  rose,
  mocha,
  slate;

  static CalendarColor fromJson(String? s) => switch (s?.toLowerCase()) {
    'coral' || 'red' => CalendarColor.coral,
    'amber' || 'orange' => CalendarColor.amber,
    'sun' || 'yellow' || 'gold' => CalendarColor.sun,
    'mint' || 'green' => CalendarColor.mint,
    'teal' || 'cyan' => CalendarColor.teal,
    'sky' || 'blue' => CalendarColor.sky,
    'lavender' || 'purple' => CalendarColor.lavender,
    'rose' || 'pink' || 'maroon' => CalendarColor.rose,
    'mocha' || 'brown' => CalendarColor.mocha,
    'slate' || 'gray' || 'grey' => CalendarColor.slate,
    _ => CalendarColor.mint,
  };
  String toJson() => name;

  String labelFor(AppLang lang) {
    return switch ((lang, this)) {
      (AppLang.zh, CalendarColor.coral) => '重要 / 焦点',
      (AppLang.zh, CalendarColor.amber) => '工作 / 交付',
      (AppLang.zh, CalendarColor.sun) => '提醒 / 灵感',
      (AppLang.zh, CalendarColor.mint) => '日常 / 健康',
      (AppLang.zh, CalendarColor.teal) => '专注 / 深度',
      (AppLang.zh, CalendarColor.sky) => '学习 / 探索',
      (AppLang.zh, CalendarColor.lavender) => '生活 / 个人',
      (AppLang.zh, CalendarColor.rose) => '社交 / 约会',
      (AppLang.zh, CalendarColor.mocha) => '家庭 / 事务',
      (AppLang.zh, CalendarColor.slate) => '其他 / 占位',
      (AppLang.ja, CalendarColor.coral) => '重要・集中',
      (AppLang.ja, CalendarColor.amber) => '仕事・納品',
      (AppLang.ja, CalendarColor.sun) => 'リマインド',
      (AppLang.ja, CalendarColor.mint) => '日常・健康',
      (AppLang.ja, CalendarColor.teal) => 'フォーカス',
      (AppLang.ja, CalendarColor.sky) => '学習・探求',
      (AppLang.ja, CalendarColor.lavender) => '暮らし・個人',
      (AppLang.ja, CalendarColor.rose) => '予定・交流',
      (AppLang.ja, CalendarColor.mocha) => '家族・管理',
      (AppLang.ja, CalendarColor.slate) => 'その他',
    };
  }
}

enum Recurrence {
  none,
  daily,
  weekdays,
  weekly,
  monthly,
  yearly;

  static Recurrence fromJson(String? s) => switch (s?.toLowerCase()) {
    'daily' => Recurrence.daily,
    'weekdays' => Recurrence.weekdays,
    'weekly' => Recurrence.weekly,
    'monthly' => Recurrence.monthly,
    'yearly' => Recurrence.yearly,
    _ => Recurrence.none,
  };
  String toJson() => name;
  bool get isRecurring => this != Recurrence.none;

  String labelFor(AppLang lang) {
    return switch ((lang, this)) {
      (AppLang.zh, Recurrence.none) => '不重复',
      (AppLang.zh, Recurrence.daily) => '每天',
      (AppLang.zh, Recurrence.weekdays) => '工作日',
      (AppLang.zh, Recurrence.weekly) => '每周',
      (AppLang.zh, Recurrence.monthly) => '每月',
      (AppLang.zh, Recurrence.yearly) => '每年',
      (AppLang.ja, Recurrence.none) => 'なし',
      (AppLang.ja, Recurrence.daily) => '毎日',
      (AppLang.ja, Recurrence.weekdays) => '平日',
      (AppLang.ja, Recurrence.weekly) => '毎週',
      (AppLang.ja, Recurrence.monthly) => '毎月',
      (AppLang.ja, Recurrence.yearly) => '毎年',
    };
  }

  bool matchesDay(DateTime origin, DateTime day) {
    final o = dateOnly(origin);
    final d = dateOnly(day);
    if (d.isBefore(o)) return false;
    final dim = daysInMonth(d.year, d.month);
    final clampedDay = o.day < dim ? o.day : dim;
    return switch (this) {
      Recurrence.none => d == o,
      Recurrence.daily => true,
      Recurrence.weekdays => d.weekday <= 5,
      Recurrence.weekly => d.weekday == o.weekday,
      Recurrence.monthly => d.day == clampedDay,
      Recurrence.yearly => d.month == o.month && d.day == clampedDay,
    };
  }
}

enum MonthlyRuleModeKind { dayOfMonth, nthWeekday }

/// 月重复模式（与 `day0-core::model::MonthlyRuleMode` 1:1 对齐）。
@immutable
class MonthlyRuleMode {
  final MonthlyRuleModeKind kind;
  final int nth;
  final int weekday;

  const MonthlyRuleMode.dayOfMonth()
    : kind = MonthlyRuleModeKind.dayOfMonth,
      nth = 1,
      weekday = 0;

  const MonthlyRuleMode.nthWeekday({required this.nth, required this.weekday})
    : kind = MonthlyRuleModeKind.nthWeekday;

  bool get isDefault => kind == MonthlyRuleModeKind.dayOfMonth;
  bool get isNthWeekday => kind == MonthlyRuleModeKind.nthWeekday;

  MonthlyRuleMode normalized() {
    if (isDefault) return const MonthlyRuleMode.dayOfMonth();
    final cleanNth = (nth >= 1 && nth <= 4) ? nth : (nth < 0 ? -1 : 4);
    final cleanWd = weekday.clamp(0, 6);
    return MonthlyRuleMode.nthWeekday(nth: cleanNth, weekday: cleanWd);
  }

  factory MonthlyRuleMode.fromJson(Map<String, dynamic>? m) {
    if (m == null) return const MonthlyRuleMode.dayOfMonth();
    if (m['type'] == 'nth_weekday') {
      return MonthlyRuleMode.nthWeekday(
        nth: (m['nth'] as num?)?.toInt() ?? 1,
        weekday: (m['weekday'] as num?)?.toInt() ?? 0,
      ).normalized();
    }
    return const MonthlyRuleMode.dayOfMonth();
  }

  Map<String, dynamic> toJson() {
    if (isDefault) return const {'type': 'day_of_month'};
    final n = normalized();
    return {'type': 'nth_weekday', 'nth': n.nth, 'weekday': n.weekday};
  }

  @override
  bool operator ==(Object other) {
    if (identical(this, other)) return true;
    if (other is! MonthlyRuleMode) return false;
    if (kind != other.kind) return false;
    if (isDefault) return true;
    return nth == other.nth && weekday == other.weekday;
  }

  @override
  int get hashCode =>
      isDefault ? Object.hash(kind, 0) : Object.hash(kind, nth, weekday);
}

enum RecurrenceEndKind { never, until, count }

/// 重复结束条件（与 `day0-core::model::RecurrenceEnd` 1:1 对齐）。
@immutable
class RecurrenceEnd {
  final RecurrenceEndKind kind;
  final DateTime? untilDate;
  final int? countValue;

  const RecurrenceEnd.never()
    : kind = RecurrenceEndKind.never,
      untilDate = null,
      countValue = null;

  RecurrenceEnd.until(DateTime date)
    : kind = RecurrenceEndKind.until,
      untilDate = dateOnly(date),
      countValue = null;

  const RecurrenceEnd.count(int count)
    : kind = RecurrenceEndKind.count,
      untilDate = null,
      countValue = count;

  bool get isNever => kind == RecurrenceEndKind.never;
  bool get isUntil => kind == RecurrenceEndKind.until;
  bool get isCount => kind == RecurrenceEndKind.count;

  factory RecurrenceEnd.fromJson(Map<String, dynamic>? m) {
    if (m == null) return const RecurrenceEnd.never();
    return switch (m['type']) {
      'until' when m['value'] is String => RecurrenceEnd.until(
        parseIsoDate(m['value'] as String),
      ),
      'count' when m['value'] is num => RecurrenceEnd.count(
        (m['value'] as num).toInt(),
      ),
      _ => const RecurrenceEnd.never(),
    };
  }

  Map<String, dynamic> toJson() => switch (kind) {
    RecurrenceEndKind.never => const {'type': 'never'},
    RecurrenceEndKind.until => {
      'type': 'until',
      'value': formatIsoDate(untilDate!),
    },
    RecurrenceEndKind.count => {'type': 'count', 'value': countValue!},
  };

  @override
  bool operator ==(Object other) {
    if (identical(this, other)) return true;
    if (other is! RecurrenceEnd) return false;
    if (kind != other.kind) return false;
    return switch (kind) {
      RecurrenceEndKind.never => true,
      RecurrenceEndKind.until =>
        untilDate != null &&
            other.untilDate != null &&
            dateOnly(untilDate!) == dateOnly(other.untilDate!),
      RecurrenceEndKind.count => countValue == other.countValue,
    };
  }

  @override
  int get hashCode => switch (kind) {
    RecurrenceEndKind.never => Object.hash(kind, 0),
    RecurrenceEndKind.until => Object.hash(
      kind,
      untilDate != null ? formatIsoDate(untilDate!) : '',
    ),
    RecurrenceEndKind.count => Object.hash(kind, countValue),
  };
}

List<String> _normalizeExdates(List<String> raw) {
  if (raw.isEmpty) return const [];
  final set = <String>{};
  for (final s in raw) {
    final trimmed = s.trim();
    if (trimmed.isNotEmpty) {
      set.add(trimmed);
    }
  }
  if (set.isEmpty) return const [];
  final list = set.toList()..sort();
  return List.unmodifiable(list);
}

/// 高级重复规则（与 `day0-core::model::RecurrenceRule` 线格式 1:1 对齐，全默认规范化为 `null`）。
@immutable
class RecurrenceRule {
  final int interval;
  final int byWeekdays;
  final MonthlyRuleMode monthlyMode;
  final RecurrenceEnd end;
  final List<String> exdates;

  const RecurrenceRule({
    this.interval = 1,
    this.byWeekdays = 0,
    this.monthlyMode = const MonthlyRuleMode.dayOfMonth(),
    this.end = const RecurrenceEnd.never(),
    this.exdates = const [],
  });

  RecurrenceRule copyWith({
    int? interval,
    int? byWeekdays,
    MonthlyRuleMode? monthlyMode,
    RecurrenceEnd? end,
    List<String>? exdates,
  }) {
    return RecurrenceRule(
      interval: interval ?? this.interval,
      byWeekdays: byWeekdays ?? this.byWeekdays,
      monthlyMode: monthlyMode ?? this.monthlyMode,
      end: end ?? this.end,
      exdates: exdates ?? this.exdates,
    );
  }

  RecurrenceRule? normalized() {
    final cleanInterval = interval.clamp(1, 99);
    final cleanMask = byWeekdays & 0x7F;
    final cleanMonthly = monthlyMode.normalized();
    final cleanExdates = _normalizeExdates(exdates);
    if (cleanInterval == 1 &&
        cleanMask == 0 &&
        cleanMonthly.isDefault &&
        end.isNever &&
        cleanExdates.isEmpty) {
      return null;
    }
    return RecurrenceRule(
      interval: cleanInterval,
      byWeekdays: cleanMask,
      monthlyMode: cleanMonthly,
      end: end,
      exdates: cleanExdates,
    );
  }

  factory RecurrenceRule.fromJson(Map<String, dynamic> m) {
    final rawEx = (m['exdates'] as List<dynamic>?) ?? const [];
    final exList = <String>[
      for (final item in rawEx)
        if (item is String && item.trim().isNotEmpty) item.trim(),
    ];
    return RecurrenceRule(
      interval: ((m['interval'] as num?)?.toInt() ?? 1).clamp(1, 99),
      byWeekdays: ((m['by_weekdays'] as num?)?.toInt() ?? 0) & 0x7F,
      monthlyMode: MonthlyRuleMode.fromJson(
        m['monthly_mode'] as Map<String, dynamic>?,
      ),
      end: RecurrenceEnd.fromJson(m['end'] as Map<String, dynamic>?),
      exdates: _normalizeExdates(exList),
    );
  }

  Map<String, dynamic> toJson() {
    final cleanInterval = interval.clamp(1, 99);
    final cleanMask = byWeekdays & 0x7F;
    final cleanMonthly = monthlyMode.normalized();
    final cleanExdates = _normalizeExdates(exdates);
    final out = <String, dynamic>{};
    if (cleanInterval != 1) out['interval'] = cleanInterval;
    if (cleanMask != 0) out['by_weekdays'] = cleanMask;
    if (!cleanMonthly.isDefault) out['monthly_mode'] = cleanMonthly.toJson();
    if (!end.isNever) out['end'] = end.toJson();
    if (cleanExdates.isNotEmpty) out['exdates'] = cleanExdates;
    return out;
  }

  @override
  bool operator ==(Object other) {
    if (identical(this, other)) return true;
    if (other is! RecurrenceRule) return false;
    return interval == other.interval &&
        byWeekdays == other.byWeekdays &&
        monthlyMode == other.monthlyMode &&
        end == other.end &&
        listEquals(exdates, other.exdates);
  }

  @override
  int get hashCode => Object.hash(
    interval,
    byWeekdays,
    monthlyMode,
    end,
    Object.hashAll(exdates),
  );
}

enum RecurringScope {
  thisOnly,
  following,
  all;

  String toJson() => switch (this) {
    RecurringScope.thisOnly => 'this',
    RecurringScope.following => 'following',
    RecurringScope.all => 'all',
  };

  static RecurringScope fromJson(String? s) => switch (s?.toLowerCase()) {
    'following' => RecurringScope.following,
    'all' => RecurringScope.all,
    _ => RecurringScope.thisOnly,
  };
}

enum RecurringMutationOp {
  update,
  delete,
  resetException;

  String toJson() => switch (this) {
    RecurringMutationOp.update => 'update',
    RecurringMutationOp.delete => 'delete',
    RecurringMutationOp.resetException => 'reset_exception',
  };
}

/// 定时事项开始前行程 / 准备时间类型（与 `day0-core::model::PrepKind` 1:1 对齐）。
enum PrepKind {
  none,
  drive,
  bike,
  walk,
  transit,
  prep;

  static const List<PrepKind> activeValues = [
    PrepKind.drive,
    PrepKind.bike,
    PrepKind.walk,
    PrepKind.transit,
    PrepKind.prep,
  ];

  static PrepKind fromJson(String? s) => switch (s?.toLowerCase()) {
    'drive' || 'car' => PrepKind.drive,
    'bike' || 'cycling' => PrepKind.bike,
    'walk' || 'foot' => PrepKind.walk,
    'transit' || 'train' || 'bus' || 'subway' => PrepKind.transit,
    'prep' || 'buffer' => PrepKind.prep,
    _ => PrepKind.none,
  };
  String toJson() => name;

  bool get isActive => this != PrepKind.none;
  PrepKind get orDefaultPrep => this == PrepKind.none ? PrepKind.prep : this;

  String labelFor(AppLang lang) {
    return switch ((lang, this)) {
      (AppLang.zh, PrepKind.none) => '无',
      (AppLang.zh, PrepKind.drive) => '驾车',
      (AppLang.zh, PrepKind.bike) => '骑行',
      (AppLang.zh, PrepKind.walk) => '步行',
      (AppLang.zh, PrepKind.transit) => '乘车',
      (AppLang.zh, PrepKind.prep) => '准备',
      (AppLang.ja, PrepKind.none) => 'なし',
      (AppLang.ja, PrepKind.drive) => '車',
      (AppLang.ja, PrepKind.bike) => '自転車',
      (AppLang.ja, PrepKind.walk) => '徒歩',
      (AppLang.ja, PrepKind.transit) => '電車',
      (AppLang.ja, PrepKind.prep) => '準備',
    };
  }
}

enum MonthAdjacentEvents {
  show,
  fade,
  hide;

  static MonthAdjacentEvents fromJson(String? s) => switch (s?.toLowerCase()) {
    'show' => MonthAdjacentEvents.show,
    'hide' => MonthAdjacentEvents.hide,
    _ => MonthAdjacentEvents.fade,
  };
  String toJson() => name;
}

enum MonthPastEvents {
  normal,
  dim,
  gray;

  static MonthPastEvents fromJson(String? s) => switch (s?.toLowerCase()) {
    'dim' => MonthPastEvents.dim,
    'gray' || 'grey' => MonthPastEvents.gray,
    _ => MonthPastEvents.normal,
  };
  String toJson() => name;
}

enum MonthSortOrder {
  time,
  color,
  title,
  calendar;

  static MonthSortOrder fromJson(String? s) => switch (s?.toLowerCase()) {
    'color' => MonthSortOrder.color,
    'title' => MonthSortOrder.title,
    'calendar' => MonthSortOrder.calendar,
    _ => MonthSortOrder.time,
  };
  String toJson() => name;
}

enum MonthScrollDirection {
  vertical,
  horizontal;

  static MonthScrollDirection fromJson(String? s) => switch (s?.toLowerCase()) {
    'horizontal' => MonthScrollDirection.horizontal,
    _ => MonthScrollDirection.vertical,
  };
  String toJson() => name;
}

enum NlTargetKind {
  event,
  todo;

  static NlTargetKind fromJson(String? s) =>
      s?.toLowerCase() == 'todo' ? NlTargetKind.todo : NlTargetKind.event;
  String toJson() => name;
}

enum WeatherKind {
  sunny,
  partlyCloudy,
  cloudy,
  rain,
  storm,
  snow,
  fog,
  wind;

  static WeatherKind fromJson(String? s) => switch (s?.toLowerCase()) {
    'sunny' => WeatherKind.sunny,
    'partly_cloudy' || 'partlycloudy' => WeatherKind.partlyCloudy,
    'cloudy' => WeatherKind.cloudy,
    'rain' => WeatherKind.rain,
    'storm' => WeatherKind.storm,
    'snow' => WeatherKind.snow,
    'fog' => WeatherKind.fog,
    'wind' => WeatherKind.wind,
    _ => WeatherKind.cloudy,
  };

  String toJson() => switch (this) {
    WeatherKind.partlyCloudy => 'partly_cloudy',
    _ => name,
  };
}

enum BackupInterval {
  hourly,
  daily;

  static BackupInterval fromJson(String? s) =>
      s?.toLowerCase() == 'daily' ? BackupInterval.daily : BackupInterval.hourly;
  String toJson() => name;
}

enum RestoreMode {
  merge,
  replace;

  static RestoreMode fromJson(String? s) =>
      s?.toLowerCase() == 'replace' ? RestoreMode.replace : RestoreMode.merge;
  String toJson() => name;
}

enum MobileViewMode {
  list,
  split,
  timeline,
  weekGrid,
  screenTime;

  static MobileViewMode fromJson(String? s) => switch (s?.toLowerCase()) {
    'list' => MobileViewMode.list,
    'split' => MobileViewMode.split,
    'weekgrid' || 'week_grid' => MobileViewMode.weekGrid,
    'screen_time' || 'screentime' => MobileViewMode.screenTime,
    _ => MobileViewMode.timeline,
  };
  String toJson() => switch (this) {
    MobileViewMode.screenTime => 'screen_time',
    _ => name,
  };
}

enum ScreenTimeRange {
  day,
  week,
  month,
  year;

  static ScreenTimeRange fromJson(String? s) => switch (s?.toLowerCase()) {
    'week' => ScreenTimeRange.week,
    'month' => ScreenTimeRange.month,
    'year' => ScreenTimeRange.year,
    _ => ScreenTimeRange.day,
  };
  String toJson() => name;
}

enum MobileDockStyle {
  standard,
  compact;

  static MobileDockStyle fromJson(String? s) =>
      s?.toLowerCase() == 'compact'
          ? MobileDockStyle.compact
          : MobileDockStyle.standard;
  String toJson() => name;
}

enum WeekCardSize {
  small,
  medium,
  large;

  static WeekCardSize fromJson(String? s) => switch (s?.toLowerCase()) {
    'small' => WeekCardSize.small,
    'large' => WeekCardSize.large,
    _ => WeekCardSize.medium,
  };
  String toJson() => name;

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

// ───────────────────────── 核心无损数据模型 ─────────────────────────

Map<String, dynamic> _extractExtra(
  Map<String, dynamic> source,
  Set<String> knownKeys,
) {
  final extra = <String, dynamic>{};
  for (final entry in source.entries) {
    if (!knownKeys.contains(entry.key)) {
      extra[entry.key] = entry.value;
    }
  }
  return extra;
}

@immutable
class CalendarEvent {
  static const Set<String> _knownKeys = {
    'id',
    'title',
    'notes',
    'start_date',
    'end_date',
    'all_day',
    'start_min',
    'end_min',
    'color',
    'recurrence',
    'todo_id',
    'completed',
    'secondary',
    'icon',
    'solid_accent',
    'prep_mins',
    'prep_kind',
    'striped',
    'external_source',
    'external_id',
    'recurrence_rule',
    'recurrence_parent_id',
    'original_start_date',
  };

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
  final String? icon;
  final bool solidAccent;
  final int prepMins;
  final PrepKind prepKind;
  final bool striped;
  final String? externalSource;
  final String? externalId;
  final RecurrenceRule? recurrenceRule;
  final String? recurrenceParentId;
  final String? originalStartDate;
  final Map<String, dynamic> rawExtra;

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
    this.icon,
    this.solidAccent = false,
    this.prepMins = 0,
    this.prepKind = PrepKind.none,
    this.striped = false,
    this.externalSource,
    this.externalId,
    this.recurrenceRule,
    this.recurrenceParentId,
    this.originalStartDate,
    this.rawExtra = const {},
  });

  bool get isRecurringException =>
      recurrenceParentId != null && recurrenceParentId!.isNotEmpty;

  bool matchesOccurrence(DateTime day) => _matchesOccurrenceImpl(this, day);

  String recurrenceSummary(AppLang lang) => formatRecurrenceSummary(
    recurrence: recurrence,
    startDate: startDate,
    rule: recurrenceRule,
    lang: lang,
  );

  int get effectivePrepMins {
    if (allDay || prepMins <= 0) return 0;
    final capped = prepMins < maxPrepMins ? prepMins : maxPrepMins;
    return capped < startMin ? capped : startMin;
  }

  PrepKind get effectivePrepKind =>
      effectivePrepMins == 0 ? PrepKind.none : prepKind.orDefaultPrep;

  int get effectiveEndMin {
    final sd = dateOnly(startDate);
    final ed = dateOnly(endDate);
    final rawEnd = (!allDay && ed.isAfter(sd) && endMin < startMin)
        ? 24 * 60 + endMin
        : endMin;
    final minEnd = startMin + 15;
    final floored = rawEnd > minEnd ? rawEnd : minEnd;
    return floored < maxDayEndMins ? floored : maxDayEndMins;
  }

  int get durationMins {
    final diff = effectiveEndMin - startMin;
    return diff < 15 ? 15 : diff;
  }

  String get timeRangeLabel =>
      '${formatMinutes(startMin)} – ${formatMinutes(effectiveEndMin)}';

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
    bool clearTodoId = false,
    bool? completed,
    bool? secondary,
    String? icon,
    bool clearIcon = false,
    bool? solidAccent,
    int? prepMins,
    PrepKind? prepKind,
    bool? striped,
    String? externalSource,
    String? externalId,
    bool clearExternal = false,
    RecurrenceRule? recurrenceRule,
    bool clearRecurrenceRule = false,
    String? recurrenceParentId,
    String? originalStartDate,
    bool clearRecurrenceParent = false,
    Map<String, dynamic>? rawExtra,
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
      todoId: clearTodoId ? null : (todoId ?? this.todoId),
      completed: completed ?? this.completed,
      secondary: secondary ?? this.secondary,
      icon: clearIcon ? null : (icon ?? this.icon),
      solidAccent: solidAccent ?? this.solidAccent,
      prepMins: prepMins ?? this.prepMins,
      prepKind: prepKind ?? this.prepKind,
      striped: striped ?? this.striped,
      externalSource: clearExternal
          ? null
          : (externalSource ?? this.externalSource),
      externalId: clearExternal ? null : (externalId ?? this.externalId),
      recurrenceRule: clearRecurrenceRule
          ? null
          : (recurrenceRule ?? this.recurrenceRule),
      recurrenceParentId: clearRecurrenceParent
          ? null
          : (recurrenceParentId ?? this.recurrenceParentId),
      originalStartDate: clearRecurrenceParent
          ? null
          : (originalStartDate ?? this.originalStartDate),
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory CalendarEvent.fromJson(Map<String, dynamic> m) {
    final sd = parseIsoDate(m['start_date'] as String);
    final ed = parseIsoDate(m['end_date'] as String);
    final rawRule = m['recurrence_rule'];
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
      icon: m['icon'] as String?,
      solidAccent: (m['solid_accent'] as bool?) ?? false,
      prepMins: (m['prep_mins'] as num?)?.toInt() ?? 0,
      prepKind: PrepKind.fromJson(m['prep_kind'] as String?),
      striped: (m['striped'] as bool?) ?? false,
      externalSource: m['external_source'] as String?,
      externalId: m['external_id'] as String?,
      recurrenceRule: rawRule is Map<String, dynamic>
          ? RecurrenceRule.fromJson(rawRule).normalized()
          : null,
      recurrenceParentId: m['recurrence_parent_id'] as String?,
      originalStartDate: m['original_start_date'] as String?,
      rawExtra: _extractExtra(m, _knownKeys),
    );
  }

  Map<String, dynamic> toJson() {
    final normalizedRule = recurrence.isRecurring
        ? recurrenceRule?.normalized()
        : null;
    final parentId = recurrenceParentId;
    final origStart = originalStartDate;
    return {
      ...rawExtra,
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
      'icon': icon,
      'solid_accent': solidAccent,
      'prep_mins': prepMins,
      'prep_kind': prepKind.toJson(),
      'striped': striped,
      'external_source': externalSource,
      'external_id': externalId,
      if (normalizedRule != null) 'recurrence_rule': normalizedRule.toJson(),
      if (parentId != null && parentId.isNotEmpty)
        'recurrence_parent_id': parentId,
      if (origStart != null && origStart.isNotEmpty)
        'original_start_date': origStart,
    };
  }
}

@immutable
class TodoItem {
  static const Set<String> _knownKeys = {
    'id',
    'title',
    'notes',
    'due_date',
    'priority',
    'color',
    'completed',
    'scheduled_event_id',
    'created_at_ms',
  };

  final String id;
  final String title;
  final String notes;
  final DateTime? dueDate;
  final int priority;
  final CalendarColor color;
  final bool completed;
  final String? scheduledEventId;
  final int createdAtMs;
  final Map<String, dynamic> rawExtra;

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
    this.rawExtra = const {},
  });

  TodoItem copyWith({
    String? title,
    String? notes,
    DateTime? dueDate,
    bool clearDueDate = false,
    int? priority,
    CalendarColor? color,
    bool? completed,
    String? scheduledEventId,
    bool clearScheduledEventId = false,
    Map<String, dynamic>? rawExtra,
  }) {
    return TodoItem(
      id: id,
      title: title ?? this.title,
      notes: notes ?? this.notes,
      dueDate: clearDueDate ? null : (dueDate ?? this.dueDate),
      priority: priority ?? this.priority,
      color: color ?? this.color,
      completed: completed ?? this.completed,
      scheduledEventId: clearScheduledEventId
          ? null
          : (scheduledEventId ?? this.scheduledEventId),
      createdAtMs: createdAtMs,
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory TodoItem.fromJson(Map<String, dynamic> m) => TodoItem(
    id: m['id'] as String,
    title: m['title'] as String,
    notes: (m['notes'] as String?) ?? '',
    dueDate: m['due_date'] != null
        ? parseIsoDate(m['due_date'] as String)
        : null,
    priority: (m['priority'] as num?)?.toInt() ?? 0,
    color: CalendarColor.fromJson(m['color'] as String?),
    completed: (m['completed'] as bool?) ?? false,
    scheduledEventId: m['scheduled_event_id'] as String?,
    createdAtMs: (m['created_at_ms'] as num?)?.toInt() ?? 0,
    rawExtra: _extractExtra(m, _knownKeys),
  );

  Map<String, dynamic> toJson() => {
    ...rawExtra,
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
  static const Set<String> _knownKeys = {
    'days_count',
    'hour_height',
    'sidebar_open',
    'todo_open',
    'view_mode',
    'dark_mode',
    'focus_mask',
    'show_lunar',
    'lang',
    'card_style',
    'color_scheme',
    'day_end_hour',
    'sharp_card_corners',
    'card_time_at_bottom',
    'grid_past_events',
    'month_time_after_title',
    'month_adjacent_events',
    'month_past_events',
    'month_items_per_day',
    'month_sort_order',
    'month_title_two_lines',
    'month_scroll_direction',
    'month_dark_days',
    'day_icons',
    'weather_enabled',
    'weather_city_name',
    'weather_location_key',
    'weather_lat',
    'weather_lon',
    'has_completed_onboarding',
    'screen_time_enabled',
    'grid_compare_screen_time',
    'screen_time_bucket_mins',
    'st_bucket_auto',
    'st_day_fold_away',
    'st_day_merge_mins',
    'auto_check_updates',
    'skipped_update_version',
    'last_seen_announcement_version',
  };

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
  final Day0ColorScheme colorScheme;
  final int dayEndHour;
  final bool sharpCardCorners;
  final bool cardTimeAtBottom;
  final MonthPastEvents gridPastEvents;
  final bool monthTimeAfterTitle;
  final MonthAdjacentEvents monthAdjacentEvents;
  final MonthPastEvents monthPastEvents;
  final int monthItemsPerDay;
  final MonthSortOrder monthSortOrder;
  final bool monthTitleTwoLines;
  final MonthScrollDirection monthScrollDirection;
  final Set<String> monthDarkDays;
  final Map<String, String> dayIcons;
  final bool weatherEnabled;
  final String weatherCityName;
  final String weatherLocationKey;
  final String weatherLat;
  final String weatherLon;
  final bool hasCompletedOnboarding;
  final bool screenTimeEnabled;
  final bool gridCompareScreenTime;
  final int screenTimeBucketMins;
  final bool stBucketAuto;
  final bool stDayFoldAway;
  final int stDayMergeMins;
  final bool autoCheckUpdates;
  final String skippedUpdateVersion;
  final String lastSeenAnnouncementVersion;
  final Map<String, dynamic> rawExtra;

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
    this.colorScheme = Day0ColorScheme.day0,
    this.dayEndHour = 24,
    this.sharpCardCorners = false,
    this.cardTimeAtBottom = false,
    this.gridPastEvents = MonthPastEvents.normal,
    this.monthTimeAfterTitle = false,
    this.monthAdjacentEvents = MonthAdjacentEvents.fade,
    this.monthPastEvents = MonthPastEvents.normal,
    this.monthItemsPerDay = 0,
    this.monthSortOrder = MonthSortOrder.time,
    this.monthTitleTwoLines = true,
    this.monthScrollDirection = MonthScrollDirection.vertical,
    this.monthDarkDays = const {},
    this.dayIcons = const {},
    this.weatherEnabled = false,
    this.weatherCityName = '北京市',
    this.weatherLocationKey = 'weathercn:101010100',
    this.weatherLat = '39.904',
    this.weatherLon = '116.408',
    this.hasCompletedOnboarding = false,
    this.screenTimeEnabled = true,
    this.gridCompareScreenTime = false,
    this.screenTimeBucketMins = 15,
    this.stBucketAuto = true,
    this.stDayFoldAway = true,
    this.stDayMergeMins = 5,
    this.autoCheckUpdates = true,
    this.skippedUpdateVersion = '',
    this.lastSeenAnnouncementVersion = '',
    this.rawExtra = const {},
  });

  int get clampedDayEndHour => dayEndHour.clamp(24, maxDayEndHour);
  int get dayEndMins => clampedDayEndHour * 60;
  double cardRadius(double rounded) => sharpCardCorners ? 0.0 : rounded;
  bool isMonthDarkDay(DateTime day) =>
      monthDarkDays.contains(formatIsoDate(day));
  String? dayIconFor(DateTime day) => dayIcons[formatIsoDate(day)];

  /// 规范序列化所有可跨设备同步的偏好字段（排除本机引导/更新跳过/公告状态等纯本机字段）。
  String get syncableSignature {
    final sortedDarkDays = monthDarkDays.toList()..sort();
    final sortedIconKeys = dayIcons.keys.toList()..sort();
    final sortedDayIcons = <String, String>{
      for (final k in sortedIconKeys) k: dayIcons[k]!,
    };
    return jsonEncode(<String, dynamic>{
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
      'color_scheme': colorScheme.toJson(),
      'day_end_hour': clampedDayEndHour,
      'sharp_card_corners': sharpCardCorners,
      'card_time_at_bottom': cardTimeAtBottom,
      'grid_past_events': gridPastEvents.toJson(),
      'month_time_after_title': monthTimeAfterTitle,
      'month_adjacent_events': monthAdjacentEvents.toJson(),
      'month_past_events': monthPastEvents.toJson(),
      'month_items_per_day': monthItemsPerDay,
      'month_sort_order': monthSortOrder.toJson(),
      'month_title_two_lines': monthTitleTwoLines,
      'month_scroll_direction': monthScrollDirection.toJson(),
      'month_dark_days': sortedDarkDays,
      'day_icons': sortedDayIcons,
      'weather_enabled': weatherEnabled,
      'weather_city_name': weatherCityName,
      'weather_location_key': weatherLocationKey,
      'weather_lat': weatherLat,
      'weather_lon': weatherLon,
      'screen_time_enabled': screenTimeEnabled,
      'grid_compare_screen_time': gridCompareScreenTime,
      'screen_time_bucket_mins': screenTimeBucketMins,
      'st_bucket_auto': stBucketAuto,
      'st_day_fold_away': stDayFoldAway,
      'st_day_merge_mins': stDayMergeMins,
      'auto_check_updates': autoCheckUpdates,
    });
  }

  AppPrefs copyWith({
    int? daysCount,
    double? hourHeight,
    bool? sidebarOpen,
    bool? todoOpen,
    String? viewMode,
    bool? darkMode,
    bool? focusMask,
    bool? showLunar,
    AppLang? lang,
    CardStyle? cardStyle,
    Day0ColorScheme? colorScheme,
    int? dayEndHour,
    bool? sharpCardCorners,
    bool? cardTimeAtBottom,
    MonthPastEvents? gridPastEvents,
    bool? monthTimeAfterTitle,
    MonthAdjacentEvents? monthAdjacentEvents,
    MonthPastEvents? monthPastEvents,
    int? monthItemsPerDay,
    MonthSortOrder? monthSortOrder,
    bool? monthTitleTwoLines,
    MonthScrollDirection? monthScrollDirection,
    Set<String>? monthDarkDays,
    Map<String, String>? dayIcons,
    bool? weatherEnabled,
    String? weatherCityName,
    String? weatherLocationKey,
    String? weatherLat,
    String? weatherLon,
    bool? hasCompletedOnboarding,
    bool? screenTimeEnabled,
    bool? gridCompareScreenTime,
    int? screenTimeBucketMins,
    bool? stBucketAuto,
    bool? stDayFoldAway,
    int? stDayMergeMins,
    bool? autoCheckUpdates,
    String? skippedUpdateVersion,
    String? lastSeenAnnouncementVersion,
    Map<String, dynamic>? rawExtra,
  }) {
    return AppPrefs(
      daysCount: daysCount ?? this.daysCount,
      hourHeight: hourHeight ?? this.hourHeight,
      sidebarOpen: sidebarOpen ?? this.sidebarOpen,
      todoOpen: todoOpen ?? this.todoOpen,
      viewMode: viewMode ?? this.viewMode,
      darkMode: darkMode ?? this.darkMode,
      focusMask: focusMask ?? this.focusMask,
      showLunar: showLunar ?? this.showLunar,
      lang: lang ?? this.lang,
      cardStyle: cardStyle ?? this.cardStyle,
      colorScheme: colorScheme ?? this.colorScheme,
      dayEndHour: dayEndHour ?? this.dayEndHour,
      sharpCardCorners: sharpCardCorners ?? this.sharpCardCorners,
      cardTimeAtBottom: cardTimeAtBottom ?? this.cardTimeAtBottom,
      gridPastEvents: gridPastEvents ?? this.gridPastEvents,
      monthTimeAfterTitle: monthTimeAfterTitle ?? this.monthTimeAfterTitle,
      monthAdjacentEvents: monthAdjacentEvents ?? this.monthAdjacentEvents,
      monthPastEvents: monthPastEvents ?? this.monthPastEvents,
      monthItemsPerDay: monthItemsPerDay ?? this.monthItemsPerDay,
      monthSortOrder: monthSortOrder ?? this.monthSortOrder,
      monthTitleTwoLines: monthTitleTwoLines ?? this.monthTitleTwoLines,
      monthScrollDirection: monthScrollDirection ?? this.monthScrollDirection,
      monthDarkDays: monthDarkDays ?? this.monthDarkDays,
      dayIcons: dayIcons ?? this.dayIcons,
      weatherEnabled: weatherEnabled ?? this.weatherEnabled,
      weatherCityName: weatherCityName ?? this.weatherCityName,
      weatherLocationKey: weatherLocationKey ?? this.weatherLocationKey,
      weatherLat: weatherLat ?? this.weatherLat,
      weatherLon: weatherLon ?? this.weatherLon,
      hasCompletedOnboarding:
          hasCompletedOnboarding ?? this.hasCompletedOnboarding,
      screenTimeEnabled: screenTimeEnabled ?? this.screenTimeEnabled,
      gridCompareScreenTime:
          gridCompareScreenTime ?? this.gridCompareScreenTime,
      screenTimeBucketMins: screenTimeBucketMins ?? this.screenTimeBucketMins,
      stBucketAuto: stBucketAuto ?? this.stBucketAuto,
      stDayFoldAway: stDayFoldAway ?? this.stDayFoldAway,
      stDayMergeMins: stDayMergeMins ?? this.stDayMergeMins,
      autoCheckUpdates: autoCheckUpdates ?? this.autoCheckUpdates,
      skippedUpdateVersion: skippedUpdateVersion ?? this.skippedUpdateVersion,
      lastSeenAnnouncementVersion:
          lastSeenAnnouncementVersion ?? this.lastSeenAnnouncementVersion,
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory AppPrefs.fromJson(Map<String, dynamic> m) {
    final darkDays = <String>{};
    final rawDarkDays = m['month_dark_days'];
    if (rawDarkDays is List<dynamic>) {
      for (final d in rawDarkDays) {
        if (d is String && d.isNotEmpty) darkDays.add(d);
      }
    }

    final icons = <String, String>{};
    final rawIcons = m['day_icons'];
    if (rawIcons is Map<String, dynamic>) {
      for (final entry in rawIcons.entries) {
        final val = entry.value;
        if (val is String && val.isNotEmpty) {
          icons[entry.key] = val;
        }
      }
    }

    return AppPrefs(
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
      colorScheme: Day0ColorScheme.fromJson(m['color_scheme'] as String?),
      dayEndHour: (m['day_end_hour'] as num?)?.toInt() ?? 24,
      sharpCardCorners: (m['sharp_card_corners'] as bool?) ?? false,
      cardTimeAtBottom: (m['card_time_at_bottom'] as bool?) ?? false,
      gridPastEvents: MonthPastEvents.fromJson(
        m['grid_past_events'] as String?,
      ),
      monthTimeAfterTitle: (m['month_time_after_title'] as bool?) ?? false,
      monthAdjacentEvents: MonthAdjacentEvents.fromJson(
        m['month_adjacent_events'] as String?,
      ),
      monthPastEvents: MonthPastEvents.fromJson(
        m['month_past_events'] as String?,
      ),
      monthItemsPerDay: (m['month_items_per_day'] as num?)?.toInt() ?? 0,
      monthSortOrder: MonthSortOrder.fromJson(m['month_sort_order'] as String?),
      monthTitleTwoLines: (m['month_title_two_lines'] as bool?) ?? true,
      monthScrollDirection: MonthScrollDirection.fromJson(
        m['month_scroll_direction'] as String?,
      ),
      monthDarkDays: darkDays,
      dayIcons: icons,
      weatherEnabled: (m['weather_enabled'] as bool?) ?? false,
      weatherCityName: (m['weather_city_name'] as String?) ?? '北京市',
      weatherLocationKey:
          (m['weather_location_key'] as String?) ?? 'weathercn:101010100',
      weatherLat: (m['weather_lat'] as String?) ?? '39.904',
      weatherLon: (m['weather_lon'] as String?) ?? '116.408',
      hasCompletedOnboarding: (m['has_completed_onboarding'] as bool?) ?? false,
      screenTimeEnabled: (m['screen_time_enabled'] as bool?) ?? true,
      gridCompareScreenTime: (m['grid_compare_screen_time'] as bool?) ?? false,
      screenTimeBucketMins:
          (m['screen_time_bucket_mins'] as num?)?.toInt() ?? 15,
      stBucketAuto: (m['st_bucket_auto'] as bool?) ?? true,
      stDayFoldAway: (m['st_day_fold_away'] as bool?) ?? true,
      stDayMergeMins: (m['st_day_merge_mins'] as num?)?.toInt() ?? 5,
      autoCheckUpdates: (m['auto_check_updates'] as bool?) ?? true,
      skippedUpdateVersion: (m['skipped_update_version'] as String?) ?? '',
      lastSeenAnnouncementVersion:
          (m['last_seen_announcement_version'] as String?) ?? '',
      rawExtra: _extractExtra(m, _knownKeys),
    );
  }

  Map<String, dynamic> toJson() {
    final sortedDarkDays = monthDarkDays.toList()..sort();
    return {
      ...rawExtra,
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
      'color_scheme': colorScheme.toJson(),
      'day_end_hour': clampedDayEndHour,
      'sharp_card_corners': sharpCardCorners,
      'card_time_at_bottom': cardTimeAtBottom,
      'grid_past_events': gridPastEvents.toJson(),
      'month_time_after_title': monthTimeAfterTitle,
      'month_adjacent_events': monthAdjacentEvents.toJson(),
      'month_past_events': monthPastEvents.toJson(),
      'month_items_per_day': monthItemsPerDay,
      'month_sort_order': monthSortOrder.toJson(),
      'month_title_two_lines': monthTitleTwoLines,
      'month_scroll_direction': monthScrollDirection.toJson(),
      'month_dark_days': sortedDarkDays,
      'day_icons': Map<String, String>.from(dayIcons),
      'weather_enabled': weatherEnabled,
      'weather_city_name': weatherCityName,
      'weather_location_key': weatherLocationKey,
      'weather_lat': weatherLat,
      'weather_lon': weatherLon,
      'has_completed_onboarding': hasCompletedOnboarding,
      'screen_time_enabled': screenTimeEnabled,
      'grid_compare_screen_time': gridCompareScreenTime,
      'screen_time_bucket_mins': screenTimeBucketMins,
      'st_bucket_auto': stBucketAuto,
      'st_day_fold_away': stDayFoldAway,
      'st_day_merge_mins': stDayMergeMins,
      'auto_check_updates': autoCheckUpdates,
      'skipped_update_version': skippedUpdateVersion,
      'last_seen_announcement_version': lastSeenAnnouncementVersion,
    };
  }
}

/// 手机端本地视口状态（独立存放在 `kv["mobile_ui_state"]`，避免跨设备备份覆盖桌面端视口）。
@immutable
class MobileUiState {
  static const Set<String> _knownKeys = {
    'timeline_days',
    'timeline_hour_height',
    'view_mode',
    'month_split_mode',
    'week_grid_mini_cal_slot',
    'week_grid_day_sizes',
    'dock_style',
    'st_range',
    'st_mobile_max_lanes',
  };

  final int timelineDays;
  final double timelineHourHeight;
  final String viewMode;
  final bool monthSplitMode;
  final int weekGridMiniCalSlot;
  final Map<int, WeekCardSize> weekGridDaySizes;
  final MobileDockStyle dockStyle;
  final ScreenTimeRange stRange;
  final int stMobileMaxLanes;
  final Map<String, dynamic> rawExtra;

  const MobileUiState({
    this.timelineDays = 1,
    this.timelineHourHeight = 62.0,
    this.viewMode = 'timeline',
    this.monthSplitMode = true,
    this.weekGridMiniCalSlot = 0,
    this.weekGridDaySizes = const {},
    this.dockStyle = MobileDockStyle.standard,
    this.stRange = ScreenTimeRange.day,
    this.stMobileMaxLanes = 4,
    this.rawExtra = const {},
  });

  MobileUiState copyWith({
    int? timelineDays,
    double? timelineHourHeight,
    String? viewMode,
    bool? monthSplitMode,
    int? weekGridMiniCalSlot,
    Map<int, WeekCardSize>? weekGridDaySizes,
    MobileDockStyle? dockStyle,
    ScreenTimeRange? stRange,
    int? stMobileMaxLanes,
    Map<String, dynamic>? rawExtra,
  }) {
    return MobileUiState(
      timelineDays: timelineDays ?? this.timelineDays,
      timelineHourHeight: timelineHourHeight ?? this.timelineHourHeight,
      viewMode: viewMode ?? this.viewMode,
      monthSplitMode: monthSplitMode ?? this.monthSplitMode,
      weekGridMiniCalSlot: weekGridMiniCalSlot ?? this.weekGridMiniCalSlot,
      weekGridDaySizes: weekGridDaySizes ?? this.weekGridDaySizes,
      dockStyle: dockStyle ?? this.dockStyle,
      stRange: stRange ?? this.stRange,
      stMobileMaxLanes: (stMobileMaxLanes ?? this.stMobileMaxLanes).clamp(3, 5),
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory MobileUiState.fromJson(Map<String, dynamic> m) {
    final sizes = <int, WeekCardSize>{};
    final rawSizes = m['week_grid_day_sizes'];
    if (rawSizes is Map<String, dynamic>) {
      for (final entry in rawSizes.entries) {
        final idx = int.tryParse(entry.key);
        if (idx != null) {
          sizes[idx] = WeekCardSize.fromJson(entry.value as String?);
        }
      }
    }
    return MobileUiState(
      timelineDays: ((m['timeline_days'] as num?)?.toInt() ?? 1).clamp(1, 7),
      timelineHourHeight:
          ((m['timeline_hour_height'] as num?)?.toDouble() ?? 62.0).clamp(
            24.0,
            108.0,
          ),
      viewMode: (m['view_mode'] as String?) ?? 'timeline',
      monthSplitMode: (m['month_split_mode'] as bool?) ?? true,
      weekGridMiniCalSlot:
          ((m['week_grid_mini_cal_slot'] as num?)?.toInt() ?? 0).clamp(0, 7),
      weekGridDaySizes: sizes,
      dockStyle: MobileDockStyle.fromJson(m['dock_style'] as String?),
      stRange: ScreenTimeRange.fromJson(m['st_range'] as String?),
      stMobileMaxLanes: ((m['st_mobile_max_lanes'] as num?)?.toInt() ?? 4)
          .clamp(3, 5),
      rawExtra: _extractExtra(m, _knownKeys),
    );
  }

  Map<String, dynamic> toJson() => {
    ...rawExtra,
    'timeline_days': timelineDays,
    'timeline_hour_height': timelineHourHeight,
    'view_mode': viewMode,
    'month_split_mode': monthSplitMode,
    'week_grid_mini_cal_slot': weekGridMiniCalSlot,
    'week_grid_day_sizes': {
      for (final entry in weekGridDaySizes.entries)
        entry.key.toString(): entry.value.toJson(),
    },
    'dock_style': dockStyle.toJson(),
    'st_range': stRange.toJson(),
    'st_mobile_max_lanes': stMobileMaxLanes.clamp(3, 5),
  };
}

// ───────────────────────── 时间轴 / 月视图 / 年视图布局模型 ─────────────────────────

@immutable
class AllDaySpan {
  final String eventId;
  final String title;
  final CalendarColor color;
  final String? icon;
  final bool solidAccent;
  final bool striped;
  final int colStart;
  final int colSpan;
  final int lane;
  final int totalDays;
  final bool continuesLeft;
  final bool continuesRight;

  const AllDaySpan({
    required this.eventId,
    required this.title,
    required this.color,
    this.icon,
    this.solidAccent = false,
    this.striped = false,
    required this.colStart,
    required this.colSpan,
    required this.lane,
    required this.totalDays,
    this.continuesLeft = false,
    this.continuesRight = false,
  });

  factory AllDaySpan.fromJson(Map<String, dynamic> m) => AllDaySpan(
    eventId: m['event_id'] as String,
    title: m['title'] as String,
    color: CalendarColor.fromJson(m['color'] as String?),
    icon: m['icon'] as String?,
    solidAccent: (m['solid_accent'] as bool?) ?? false,
    striped: (m['striped'] as bool?) ?? false,
    colStart: (m['col_start'] as num).toInt(),
    colSpan: (m['col_span'] as num).toInt(),
    lane: (m['lane'] as num).toInt(),
    totalDays: (m['total_days'] as num).toInt(),
    continuesLeft: (m['continues_left'] as bool?) ?? false,
    continuesRight: (m['continues_right'] as bool?) ?? false,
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
class MonthTimedItem {
  final CalendarEvent? event;
  final int clusterCount;
  final int startMin;
  final int endMin;

  MonthTimedItem.event(CalendarEvent ev)
    : event = ev,
      clusterCount = 0,
      startMin = ev.startMin,
      endMin = ev.effectiveEndMin;

  const MonthTimedItem.secondaryCluster({
    required this.clusterCount,
    required this.startMin,
    required this.endMin,
  }) : event = null;

  bool get isCluster => event == null;

  factory MonthTimedItem.fromJson(Map<String, dynamic> m) {
    if (m.containsKey('Event') && m['Event'] is Map<String, dynamic>) {
      return MonthTimedItem.event(
        CalendarEvent.fromJson(m['Event'] as Map<String, dynamic>),
      );
    }
    if (m.containsKey('SecondaryCluster') &&
        m['SecondaryCluster'] is Map<String, dynamic>) {
      final c = m['SecondaryCluster'] as Map<String, dynamic>;
      return MonthTimedItem.secondaryCluster(
        clusterCount: (c['count'] as num).toInt(),
        startMin: (c['start_min'] as num).toInt(),
        endMin: (c['end_min'] as num).toInt(),
      );
    }
    final tag = (m['type'] ?? m['kind']) as String?;
    if (tag == 'secondary_cluster' || tag == 'cluster') {
      return MonthTimedItem.secondaryCluster(
        clusterCount: (m['count'] as num).toInt(),
        startMin: (m['start_min'] as num).toInt(),
        endMin: (m['end_min'] as num).toInt(),
      );
    }
    if (m['event'] is Map<String, dynamic>) {
      return MonthTimedItem.event(
        CalendarEvent.fromJson(m['event'] as Map<String, dynamic>),
      );
    }
    return MonthTimedItem.event(CalendarEvent.fromJson(m));
  }
}

@immutable
class MonthWeekLayout {
  final List<DateTime> days;
  final List<AllDaySpan> allDaySpans;
  final int allDayLanes;
  final List<List<MonthTimedItem>> dayTimed;

  const MonthWeekLayout({
    required this.days,
    required this.allDaySpans,
    required this.allDayLanes,
    required this.dayTimed,
  });

  factory MonthWeekLayout.fromJson(Map<String, dynamic> m) => MonthWeekLayout(
    days: ((m['days'] as List<dynamic>?) ?? const [])
        .map((d) => parseIsoDate(d as String))
        .toList(),
    allDaySpans: ((m['all_day_spans'] as List<dynamic>?) ?? const [])
        .map((s) => AllDaySpan.fromJson(s as Map<String, dynamic>))
        .toList(),
    allDayLanes: (m['all_day_lanes'] as num?)?.toInt() ?? 0,
    dayTimed: ((m['day_timed'] as List<dynamic>?) ?? const [])
        .map(
          (col) => (col as List<dynamic>)
              .map(
                (item) =>
                    MonthTimedItem.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
        )
        .toList(),
  );
}

@immutable
class YearBandCell {
  final String eventId;
  final CalendarColor color;
  final bool continuesLeft;
  final bool continuesRight;

  const YearBandCell({
    required this.eventId,
    required this.color,
    required this.continuesLeft,
    required this.continuesRight,
  });

  factory YearBandCell.fromJson(Map<String, dynamic> m) => YearBandCell(
    eventId: m['event_id'] as String,
    color: CalendarColor.fromJson(m['color'] as String?),
    continuesLeft: (m['continues_left'] as bool?) ?? false,
    continuesRight: (m['continues_right'] as bool?) ?? false,
  );
}

@immutable
class YearDayCell {
  final DateTime date;
  final int eventCount;
  final List<CalendarColor> dots;
  final YearBandCell? multiDayBand;

  const YearDayCell({
    required this.date,
    required this.eventCount,
    required this.dots,
    this.multiDayBand,
  });

  factory YearDayCell.fromJson(Map<String, dynamic> m) => YearDayCell(
    date: parseIsoDate(m['date'] as String),
    eventCount: (m['event_count'] as num?)?.toInt() ?? 0,
    dots: ((m['dots'] as List<dynamic>?) ?? const [])
        .map((c) => CalendarColor.fromJson(c as String?))
        .toList(),
    multiDayBand: m['multi_day_band'] is Map<String, dynamic>
        ? YearBandCell.fromJson(m['multi_day_band'] as Map<String, dynamic>)
        : null,
  );
}

@immutable
class YearMonthModel {
  final int year;
  final int month;
  final int leadingBlanks;
  final int daysInMonth;
  final int totalEvents;
  final List<YearDayCell> days;

  const YearMonthModel({
    required this.year,
    required this.month,
    required this.leadingBlanks,
    required this.daysInMonth,
    required this.totalEvents,
    required this.days,
  });

  factory YearMonthModel.fromJson(Map<String, dynamic> m) => YearMonthModel(
    year: (m['year'] as num).toInt(),
    month: (m['month'] as num).toInt(),
    leadingBlanks: (m['leading_blanks'] as num?)?.toInt() ?? 0,
    daysInMonth: (m['days_in_month'] as num?)?.toInt() ?? 0,
    totalEvents: (m['total_events'] as num?)?.toInt() ?? 0,
    days: ((m['days'] as List<dynamic>?) ?? const [])
        .map((d) => YearDayCell.fromJson(d as Map<String, dynamic>))
        .toList(),
  );
}

@immutable
class YearCalendarIndex {
  final int year;
  final int totalEvents;
  final List<YearMonthModel> months;

  const YearCalendarIndex({
    required this.year,
    required this.totalEvents,
    required this.months,
  });

  factory YearCalendarIndex.fromJson(Map<String, dynamic> m) =>
      YearCalendarIndex(
        year: (m['year'] as num).toInt(),
        totalEvents: (m['total_events'] as num?)?.toInt() ?? 0,
        months: ((m['months'] as List<dynamic>?) ?? const [])
            .map((mm) => YearMonthModel.fromJson(mm as Map<String, dynamic>))
            .toList(),
      );
}

// ───────────────────────── 自然语言约束求解模型 ─────────────────────────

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
  final bool hasExplicitDuration;
  final int? prepMins;
  final PrepKind prepKind;
  final int? followupMins;
  final Recurrence recurrence;
  final RecurrenceRule? recurrenceRule;
  final CalendarColor color;
  final List<NlToken> tokens;
  final NlTargetKind target;
  final bool allDay;
  final String? location;
  final String notes;
  final int? priority;
  final bool noDate;
  final int? relativeOffsetMins;
  final bool hasExplicitColor;
  final Map<String, dynamic> rawJson;

  const ParsedSchedule({
    required this.title,
    this.date,
    this.daySoft = false,
    this.time,
    this.timeSoft = false,
    this.durationMins = 60,
    this.hasExplicitDuration = false,
    this.prepMins,
    this.prepKind = PrepKind.none,
    this.followupMins,
    this.recurrence = Recurrence.none,
    this.recurrenceRule,
    this.color = CalendarColor.amber,
    this.tokens = const [],
    this.target = NlTargetKind.event,
    this.allDay = false,
    this.location,
    this.notes = '',
    this.priority,
    this.noDate = false,
    this.relativeOffsetMins,
    this.hasExplicitColor = false,
    this.rawJson = const {},
  });

  bool get isExactSingle {
    final isExactTime = time != null && time!['type'] == 'exact';
    return switch (target) {
      NlTargetKind.todo =>
        time == null || (isExactTime && !daySoft && !timeSoft),
      NlTargetKind.event =>
        (allDay && !daySoft) || (isExactTime && !daySoft && !timeSoft),
    };
  }

  String composedNotes(AppLang lang) {
    final trimmedLoc = location?.trim() ?? '';
    final locLine = trimmedLoc.isEmpty
        ? null
        : (lang == AppLang.zh ? '地点：$trimmedLoc' : '場所：$trimmedLoc');
    final extra = notes.trim();
    if (locLine != null && extra.isNotEmpty) return '$locLine\n$extra';
    if (locLine != null) return locLine;
    return extra;
  }

  String timeDisplay(AppLang lang) {
    if (allDay) return lang == AppLang.zh ? '全天' : '終日';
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
      _ =>
        '${formatMinutes((v['start_min'] as num).toInt())}–${formatMinutes((v['end_min'] as num).toInt())}',
    };
  }

  factory ParsedSchedule.fromJson(Map<String, dynamic> m) => ParsedSchedule(
    title: (m['title'] as String?) ?? '',
    date: m['date'] != null ? parseIsoDate(m['date'] as String) : null,
    daySoft: (m['day_soft'] as bool?) ?? false,
    time: m['time'] as Map<String, dynamic>?,
    timeSoft: (m['time_soft'] as bool?) ?? false,
    durationMins: (m['duration_mins'] as num?)?.toInt() ?? 60,
    hasExplicitDuration: (m['has_explicit_duration'] as bool?) ?? false,
    prepMins: (m['prep_mins'] as num?)?.toInt(),
    prepKind: PrepKind.fromJson(m['prep_kind'] as String?),
    followupMins: (m['followup_mins'] as num?)?.toInt(),
    recurrence: Recurrence.fromJson(m['recurrence'] as String?),
    recurrenceRule: m['recurrence_rule'] is Map<String, dynamic>
        ? RecurrenceRule.fromJson(
            m['recurrence_rule'] as Map<String, dynamic>,
          ).normalized()
        : null,
    color: CalendarColor.fromJson(m['color'] as String?),
    tokens: ((m['tokens'] as List<dynamic>?) ?? const [])
        .map((t) => NlToken.fromJson(t as Map<String, dynamic>))
        .toList(),
    target: NlTargetKind.fromJson(m['target'] as String?),
    allDay: (m['all_day'] as bool?) ?? false,
    location: m['location'] as String?,
    notes: (m['notes'] as String?) ?? '',
    priority: (m['priority'] as num?)?.toInt(),
    noDate: (m['no_date'] as bool?) ?? false,
    relativeOffsetMins: (m['relative_offset_mins'] as num?)?.toInt(),
    hasExplicitColor: (m['has_explicit_color'] as bool?) ?? false,
    rawJson: m,
  );
}

// ───────────────────────── 备份 / 天气 / 更新 / 外部日历模型 ─────────────────────────

@immutable
class BackupConfig {
  static const Set<String> _knownKeys = {
    'auto_enabled',
    'interval',
    'local_dir',
    'server_enabled',
    'server_url',
    'server_token',
    'device_name',
    'last_local_backup_ts',
    'last_remote_backup_ts',
    'last_remote_rev',
    'last_local_edit_ts',
  };

  final bool autoEnabled;
  final BackupInterval interval;
  final String localDir;
  final bool serverEnabled;
  final String serverUrl;
  final String serverToken;
  final String deviceName;
  final int lastLocalBackupTs;
  final int lastRemoteBackupTs;
  final int lastRemoteRev;
  final int lastLocalEditTs;
  final Map<String, dynamic> rawExtra;

  const BackupConfig({
    this.autoEnabled = true,
    this.interval = BackupInterval.hourly,
    this.localDir = '',
    this.serverEnabled = false,
    this.serverUrl = '',
    this.serverToken = '',
    this.deviceName = 'Day0-Mobile',
    this.lastLocalBackupTs = 0,
    this.lastRemoteBackupTs = 0,
    this.lastRemoteRev = 0,
    this.lastLocalEditTs = 0,
    this.rawExtra = const {},
  });

  bool get hasValidServer {
    if (!serverEnabled || serverToken.trim().isEmpty) return false;
    final uri = Uri.tryParse(serverUrl.trim());
    if (uri == null) return false;
    final scheme = uri.scheme.toLowerCase();
    return (scheme == 'https' || scheme == 'http') && uri.host.isNotEmpty;
  }

  String get normalizedServerUrl =>
      serverUrl.trim().replaceFirst(RegExp(r'/+$'), '');

  BackupConfig copyWith({
    bool? autoEnabled,
    BackupInterval? interval,
    String? localDir,
    bool? serverEnabled,
    String? serverUrl,
    String? serverToken,
    String? deviceName,
    int? lastLocalBackupTs,
    int? lastRemoteBackupTs,
    int? lastRemoteRev,
    int? lastLocalEditTs,
    Map<String, dynamic>? rawExtra,
  }) {
    return BackupConfig(
      autoEnabled: autoEnabled ?? this.autoEnabled,
      interval: interval ?? this.interval,
      localDir: localDir ?? this.localDir,
      serverEnabled: serverEnabled ?? this.serverEnabled,
      serverUrl: serverUrl ?? this.serverUrl,
      serverToken: serverToken ?? this.serverToken,
      deviceName: deviceName ?? this.deviceName,
      lastLocalBackupTs: lastLocalBackupTs ?? this.lastLocalBackupTs,
      lastRemoteBackupTs: lastRemoteBackupTs ?? this.lastRemoteBackupTs,
      lastRemoteRev: lastRemoteRev ?? this.lastRemoteRev,
      lastLocalEditTs: lastLocalEditTs ?? this.lastLocalEditTs,
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory BackupConfig.fromJson(Map<String, dynamic> m) => BackupConfig(
    autoEnabled: (m['auto_enabled'] as bool?) ?? true,
    interval: BackupInterval.fromJson(m['interval'] as String?),
    localDir: (m['local_dir'] as String?) ?? '',
    serverEnabled: (m['server_enabled'] as bool?) ?? false,
    serverUrl: (m['server_url'] as String?) ?? '',
    serverToken: (m['server_token'] as String?) ?? '',
    deviceName: (m['device_name'] as String?) ?? 'Day0-Mobile',
    lastLocalBackupTs: (m['last_local_backup_ts'] as num?)?.toInt() ?? 0,
    lastRemoteBackupTs: (m['last_remote_backup_ts'] as num?)?.toInt() ?? 0,
    lastRemoteRev: (m['last_remote_rev'] as num?)?.toInt() ?? 0,
    lastLocalEditTs: (m['last_local_edit_ts'] as num?)?.toInt() ?? 0,
    rawExtra: _extractExtra(m, _knownKeys),
  );

  Map<String, dynamic> toJson() => {
    ...rawExtra,
    'auto_enabled': autoEnabled,
    'interval': interval.toJson(),
    'local_dir': localDir,
    'server_enabled': serverEnabled,
    'server_url': serverUrl,
    'server_token': serverToken,
    'device_name': deviceName,
    'last_local_backup_ts': lastLocalBackupTs,
    'last_remote_backup_ts': lastRemoteBackupTs,
    'last_remote_rev': lastRemoteRev,
    'last_local_edit_ts': lastLocalEditTs,
  };
}

@immutable
class BackupInspectInfo {
  final int schemaVersion;
  final String exportedAt;
  final String deviceName;
  final String checksum;
  final int eventsCount;
  final int todosCount;
  final bool hasScreenTime;
  final int screenTimeDays;
  final String? screenTimeChecksum;

  const BackupInspectInfo({
    required this.schemaVersion,
    required this.exportedAt,
    required this.deviceName,
    required this.checksum,
    required this.eventsCount,
    required this.todosCount,
    this.hasScreenTime = false,
    this.screenTimeDays = 0,
    this.screenTimeChecksum,
  });

  factory BackupInspectInfo.fromJson(Map<String, dynamic> m) =>
      BackupInspectInfo(
        schemaVersion: (m['schema_version'] as num?)?.toInt() ?? 1,
        exportedAt: (m['exported_at'] as String?) ?? '',
        deviceName: (m['device_name'] as String?) ?? '',
        checksum: (m['checksum'] as String?) ?? '',
        eventsCount: (m['events_count'] as num?)?.toInt() ?? 0,
        todosCount: (m['todos_count'] as num?)?.toInt() ?? 0,
        hasScreenTime: (m['has_screen_time'] as bool?) ?? false,
        screenTimeDays: (m['screen_time_days'] as num?)?.toInt() ?? 0,
        screenTimeChecksum: m['screen_time_checksum'] as String?,
      );
}

@immutable
class BackupSnapshotSlot {
  final String id;
  final DateTime createdAtUtc;
  final bool isSafety;

  const BackupSnapshotSlot({
    required this.id,
    required this.createdAtUtc,
    this.isSafety = false,
  });

  Map<String, dynamic> toJson() => {
    'id': id,
    'created_at_utc': createdAtUtc.toUtc().toIso8601String(),
    'is_safety': isSafety,
  };
}

// ───────────────────────── 三向同步差异与冲突解决模型 ─────────────────────────

enum SyncSide {
  local,
  remote;

  static SyncSide fromJson(String? s) =>
      s?.toLowerCase() == 'remote' ? SyncSide.remote : SyncSide.local;
  String toJson() => name;
}

enum ConflictResolutionChoice {
  keepLocal,
  keepRemote,
  keepBoth,
  delete;

  static ConflictResolutionChoice fromJson(String? s) =>
      switch (s?.toLowerCase()) {
        'keep_remote' => ConflictResolutionChoice.keepRemote,
        'keep_both' => ConflictResolutionChoice.keepBoth,
        'delete' => ConflictResolutionChoice.delete,
        _ => ConflictResolutionChoice.keepLocal,
      };

  String toJson() => switch (this) {
    ConflictResolutionChoice.keepLocal => 'keep_local',
    ConflictResolutionChoice.keepRemote => 'keep_remote',
    ConflictResolutionChoice.keepBoth => 'keep_both',
    ConflictResolutionChoice.delete => 'delete',
  };
}

enum GlobalResolutionOverride {
  useAllLocal,
  useAllRemote;

  static GlobalResolutionOverride? fromJson(String? s) =>
      switch (s?.toLowerCase()) {
        'use_all_local' => GlobalResolutionOverride.useAllLocal,
        'use_all_remote' => GlobalResolutionOverride.useAllRemote,
        _ => null,
      };

  String toJson() => switch (this) {
    GlobalResolutionOverride.useAllLocal => 'use_all_local',
    GlobalResolutionOverride.useAllRemote => 'use_all_remote',
  };
}

enum EventConflictKind {
  exactTimeCollision,
  duplicateEvent,
  bothModified,
  editDelete;

  static EventConflictKind fromJson(String? s) => switch (s?.toLowerCase()) {
    'exact_time_collision' => EventConflictKind.exactTimeCollision,
    'duplicate_event' => EventConflictKind.duplicateEvent,
    'edit_delete' => EventConflictKind.editDelete,
    _ => EventConflictKind.bothModified,
  };

  String toJson() => switch (this) {
    EventConflictKind.exactTimeCollision => 'exact_time_collision',
    EventConflictKind.duplicateEvent => 'duplicate_event',
    EventConflictKind.bothModified => 'both_modified',
    EventConflictKind.editDelete => 'edit_delete',
  };
}

enum TodoConflictKind {
  bothModified,
  editDelete,
  duplicateTodo;

  static TodoConflictKind fromJson(String? s) => switch (s?.toLowerCase()) {
    'edit_delete' => TodoConflictKind.editDelete,
    'duplicate_todo' => TodoConflictKind.duplicateTodo,
    _ => TodoConflictKind.bothModified,
  };

  String toJson() => switch (this) {
    TodoConflictKind.bothModified => 'both_modified',
    TodoConflictKind.editDelete => 'edit_delete',
    TodoConflictKind.duplicateTodo => 'duplicate_todo',
  };
}

enum SafeChangeAction {
  added,
  modified,
  deleted;

  static SafeChangeAction fromJson(String? s) => switch (s?.toLowerCase()) {
    'modified' => SafeChangeAction.modified,
    'deleted' => SafeChangeAction.deleted,
    _ => SafeChangeAction.added,
  };

  String toJson() => name;
}

@immutable
class EventConflictItem {
  final String conflictId;
  final EventConflictKind kind;
  final CalendarEvent? local;
  final CalendarEvent? remote;
  final List<String> changedFields;
  final ConflictResolutionChoice defaultChoice;

  const EventConflictItem({
    required this.conflictId,
    required this.kind,
    this.local,
    this.remote,
    this.changedFields = const [],
    required this.defaultChoice,
  });

  factory EventConflictItem.fromJson(Map<String, dynamic> m) =>
      EventConflictItem(
        conflictId: (m['conflict_id'] as String?) ?? '',
        kind: EventConflictKind.fromJson(m['kind'] as String?),
        local: m['local'] is Map<String, dynamic>
            ? CalendarEvent.fromJson(m['local'] as Map<String, dynamic>)
            : null,
        remote: m['remote'] is Map<String, dynamic>
            ? CalendarEvent.fromJson(m['remote'] as Map<String, dynamic>)
            : null,
        changedFields: ((m['changed_fields'] as List<dynamic>?) ?? const [])
            .map((e) => e as String)
            .toList(growable: false),
        defaultChoice: ConflictResolutionChoice.fromJson(
          m['default_choice'] as String?,
        ),
      );
}

@immutable
class TodoConflictItem {
  final String conflictId;
  final TodoConflictKind kind;
  final TodoItem? local;
  final TodoItem? remote;
  final List<String> changedFields;
  final ConflictResolutionChoice defaultChoice;

  const TodoConflictItem({
    required this.conflictId,
    required this.kind,
    this.local,
    this.remote,
    this.changedFields = const [],
    required this.defaultChoice,
  });

  factory TodoConflictItem.fromJson(Map<String, dynamic> m) => TodoConflictItem(
    conflictId: (m['conflict_id'] as String?) ?? '',
    kind: TodoConflictKind.fromJson(m['kind'] as String?),
    local: m['local'] is Map<String, dynamic>
        ? TodoItem.fromJson(m['local'] as Map<String, dynamic>)
        : null,
    remote: m['remote'] is Map<String, dynamic>
        ? TodoItem.fromJson(m['remote'] as Map<String, dynamic>)
        : null,
    changedFields: ((m['changed_fields'] as List<dynamic>?) ?? const [])
        .map((e) => e as String)
        .toList(growable: false),
    defaultChoice: ConflictResolutionChoice.fromJson(
      m['default_choice'] as String?,
    ),
  );
}

@immutable
class SafeChangeItem {
  final String changeId;
  final SyncSide side;
  final SafeChangeAction action;
  final CalendarEvent? event;
  final TodoItem? todo;

  const SafeChangeItem({
    required this.changeId,
    required this.side,
    required this.action,
    this.event,
    this.todo,
  });

  factory SafeChangeItem.fromJson(Map<String, dynamic> m) => SafeChangeItem(
    changeId: (m['change_id'] as String?) ?? '',
    side: SyncSide.fromJson(m['side'] as String?),
    action: SafeChangeAction.fromJson(m['action'] as String?),
    event: m['event'] is Map<String, dynamic>
        ? CalendarEvent.fromJson(m['event'] as Map<String, dynamic>)
        : null,
    todo: m['todo'] is Map<String, dynamic>
        ? TodoItem.fromJson(m['todo'] as Map<String, dynamic>)
        : null,
  );
}

@immutable
class SyncDiffSummary {
  final int conflictsCount;
  final int eventConflictsCount;
  final int todoConflictsCount;
  final int localAdded;
  final int remoteAdded;
  final int localModified;
  final int remoteModified;
  final int localDeleted;
  final int remoteDeleted;

  const SyncDiffSummary({
    this.conflictsCount = 0,
    this.eventConflictsCount = 0,
    this.todoConflictsCount = 0,
    this.localAdded = 0,
    this.remoteAdded = 0,
    this.localModified = 0,
    this.remoteModified = 0,
    this.localDeleted = 0,
    this.remoteDeleted = 0,
  });

  int get totalAdded => localAdded + remoteAdded;
  int get totalSafeChanges =>
      localAdded +
      remoteAdded +
      localModified +
      remoteModified +
      localDeleted +
      remoteDeleted;

  factory SyncDiffSummary.fromJson(Map<String, dynamic> m) => SyncDiffSummary(
    conflictsCount: (m['conflicts_count'] as num?)?.toInt() ?? 0,
    eventConflictsCount: (m['event_conflicts_count'] as num?)?.toInt() ?? 0,
    todoConflictsCount: (m['todo_conflicts_count'] as num?)?.toInt() ?? 0,
    localAdded: (m['local_added'] as num?)?.toInt() ?? 0,
    remoteAdded: (m['remote_added'] as num?)?.toInt() ?? 0,
    localModified: (m['local_modified'] as num?)?.toInt() ?? 0,
    remoteModified: (m['remote_modified'] as num?)?.toInt() ?? 0,
    localDeleted: (m['local_deleted'] as num?)?.toInt() ?? 0,
    remoteDeleted: (m['remote_deleted'] as num?)?.toInt() ?? 0,
  );
}

@immutable
class SyncDiffReport {
  final bool hasBase;
  final bool remoteRolledBack;
  final int remoteRev;
  final String remoteDevice;
  final String remoteExportedAt;
  final SyncSide newerSide;
  final bool canAutoMerge;
  final SyncDiffSummary summary;
  final List<EventConflictItem> eventConflicts;
  final List<TodoConflictItem> todoConflicts;
  final List<SafeChangeItem> safeChanges;

  const SyncDiffReport({
    required this.hasBase,
    required this.remoteRolledBack,
    required this.remoteRev,
    required this.remoteDevice,
    required this.remoteExportedAt,
    required this.newerSide,
    required this.canAutoMerge,
    required this.summary,
    this.eventConflicts = const [],
    this.todoConflicts = const [],
    this.safeChanges = const [],
  });

  factory SyncDiffReport.fromJson(Map<String, dynamic> m) => SyncDiffReport(
    hasBase: (m['has_base'] as bool?) ?? false,
    remoteRolledBack: (m['remote_rolled_back'] as bool?) ?? false,
    remoteRev: (m['remote_rev'] as num?)?.toInt() ?? 0,
    remoteDevice: (m['remote_device'] as String?) ?? '',
    remoteExportedAt: (m['remote_exported_at'] as String?) ?? '',
    newerSide: SyncSide.fromJson(m['newer_side'] as String?),
    canAutoMerge: (m['can_auto_merge'] as bool?) ?? false,
    summary: m['summary'] is Map<String, dynamic>
        ? SyncDiffSummary.fromJson(m['summary'] as Map<String, dynamic>)
        : const SyncDiffSummary(),
    eventConflicts: ((m['event_conflicts'] as List<dynamic>?) ?? const [])
        .map((e) => EventConflictItem.fromJson(e as Map<String, dynamic>))
        .toList(growable: false),
    todoConflicts: ((m['todo_conflicts'] as List<dynamic>?) ?? const [])
        .map((t) => TodoConflictItem.fromJson(t as Map<String, dynamic>))
        .toList(growable: false),
    safeChanges: ((m['safe_changes'] as List<dynamic>?) ?? const [])
        .map((s) => SafeChangeItem.fromJson(s as Map<String, dynamic>))
        .toList(growable: false),
  );
}

@immutable
class ConflictResolutionRequest {
  final Map<String, ConflictResolutionChoice> choices;
  final List<String> excludedSafeIds;
  final GlobalResolutionOverride? globalOverride;

  const ConflictResolutionRequest({
    this.choices = const {},
    this.excludedSafeIds = const [],
    this.globalOverride,
  });

  Map<String, dynamic> toJson() => {
    'choices': {for (final e in choices.entries) e.key: e.value.toJson()},
    'excluded_safe_ids': excludedSafeIds,
    if (globalOverride != null) 'global_override': globalOverride!.toJson(),
  };
}

@immutable
class BackupResolveResult {
  final int restoredEvents;
  final int restoredTodos;
  final String? safetyPath;
  final List<CalendarEvent> events;
  final List<TodoItem> todos;
  final AppPrefs prefs;
  final bool canUndo;
  final bool canRedo;
  final int eventsRev;
  final int todosRev;
  final int screenTimeRev;
  final bool hasScreenTime;
  final String fingerprint;
  final String remoteFingerprint;
  final String exportJson;
  final String? screenTimeChecksum;

  const BackupResolveResult({
    required this.restoredEvents,
    required this.restoredTodos,
    this.safetyPath,
    required this.events,
    required this.todos,
    required this.prefs,
    required this.canUndo,
    required this.canRedo,
    required this.eventsRev,
    required this.todosRev,
    required this.screenTimeRev,
    required this.hasScreenTime,
    required this.fingerprint,
    this.remoteFingerprint = '',
    required this.exportJson,
    this.screenTimeChecksum,
  });

  factory BackupResolveResult.fromJson(Map<String, dynamic> m) =>
      BackupResolveResult(
        restoredEvents: (m['restored_events'] as num?)?.toInt() ?? 0,
        restoredTodos: (m['restored_todos'] as num?)?.toInt() ?? 0,
        safetyPath: m['safety_path'] as String?,
        events: ((m['events'] as List<dynamic>?) ?? const [])
            .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
            .toList(),
        todos: ((m['todos'] as List<dynamic>?) ?? const [])
            .map((t) => TodoItem.fromJson(t as Map<String, dynamic>))
            .toList(),
        prefs: AppPrefs.fromJson(m['prefs'] as Map<String, dynamic>),
        canUndo: (m['can_undo'] as bool?) ?? false,
        canRedo: (m['can_redo'] as bool?) ?? false,
        eventsRev: (m['events_rev'] as num?)?.toInt() ?? 0,
        todosRev: (m['todos_rev'] as num?)?.toInt() ?? 0,
        screenTimeRev: (m['screen_time_rev'] as num?)?.toInt() ?? 0,
        hasScreenTime: (m['has_screen_time'] as bool?) ?? false,
        fingerprint: (m['fingerprint'] as String?) ?? '',
        remoteFingerprint: (m['remote_fingerprint'] as String?) ?? '',
        exportJson: (m['export_json'] as String?) ?? '',
        screenTimeChecksum: m['screen_time_checksum'] as String?,
      );
}

@immutable
class WeatherCity {
  final String name;
  final String affiliation;
  final String locationKey;
  final String latitude;
  final String longitude;

  const WeatherCity({
    required this.name,
    required this.affiliation,
    required this.locationKey,
    required this.latitude,
    required this.longitude,
  });

  bool get isGlobal => !locationKey.startsWith('weathercn:');

  factory WeatherCity.fromJson(Map<String, dynamic> m) => WeatherCity(
    name: (m['name'] as String?) ?? '',
    affiliation: (m['affiliation'] as String?) ?? '',
    locationKey: (m['location_key'] as String?) ?? '',
    latitude: (m['latitude'] as String?) ?? '0',
    longitude: (m['longitude'] as String?) ?? '0',
  );

  Map<String, dynamic> toJson() => {
    'name': name,
    'affiliation': affiliation,
    'location_key': locationKey,
    'latitude': latitude,
    'longitude': longitude,
  };
}

@immutable
class DailyWeather {
  final DateTime date;
  final int code;
  final WeatherKind kind;
  final int tempHigh;
  final int tempLow;

  const DailyWeather({
    required this.date,
    required this.code,
    required this.kind,
    required this.tempHigh,
    required this.tempLow,
  });

  String get shortTemp => '$tempHigh°';
  String get rangeTemp => '$tempHigh°/$tempLow°';

  factory DailyWeather.fromJson(Map<String, dynamic> m) => DailyWeather(
    date: parseIsoDate(m['date'] as String),
    code: (m['code'] as num?)?.toInt() ?? 2,
    kind: WeatherKind.fromJson(m['kind'] as String?),
    tempHigh: (m['temp_high'] as num?)?.toInt() ?? 0,
    tempLow: (m['temp_low'] as num?)?.toInt() ?? 0,
  );

  Map<String, dynamic> toJson() => {
    'date': formatIsoDate(date),
    'code': code,
    'kind': kind.toJson(),
    'temp_high': tempHigh,
    'temp_low': tempLow,
  };
}

@immutable
class ReleaseInfo {
  final String tagName;
  final String version;
  final String title;
  final String body;
  final String htmlUrl;
  final String publishedAt;
  final String publishedDate;
  final String? assetName;
  final String? downloadUrl;
  final int assetSize;
  final String? sha256;

  const ReleaseInfo({
    required this.tagName,
    required this.version,
    required this.title,
    required this.body,
    required this.htmlUrl,
    required this.publishedAt,
    required this.publishedDate,
    this.assetName,
    this.downloadUrl,
    this.assetSize = 0,
    this.sha256,
  });

  factory ReleaseInfo.fromJson(Map<String, dynamic> m) => ReleaseInfo(
    tagName: (m['tag_name'] as String?) ?? '',
    version: (m['version'] as String?) ?? '',
    title: (m['title'] as String?) ?? '',
    body: (m['body'] as String?) ?? '',
    htmlUrl: (m['html_url'] as String?) ?? '',
    publishedAt: (m['published_at'] as String?) ?? '',
    publishedDate: (m['published_date'] as String?) ?? '',
    assetName: m['asset_name'] as String?,
    downloadUrl: m['download_url'] as String?,
    assetSize: (m['asset_size'] as num?)?.toInt() ?? 0,
    sha256: m['sha256'] as String?,
  );
}

enum ReleaseNoteBlockKind {
  heading,
  bullet,
  paragraph;

  static ReleaseNoteBlockKind fromJson(String? s) => switch (s?.toLowerCase()) {
    'heading' => ReleaseNoteBlockKind.heading,
    'bullet' => ReleaseNoteBlockKind.bullet,
    _ => ReleaseNoteBlockKind.paragraph,
  };
  String toJson() => name;
}

@immutable
class ReleaseNoteBlock {
  final ReleaseNoteBlockKind kind;
  final String text;

  const ReleaseNoteBlock({required this.kind, required this.text});

  factory ReleaseNoteBlock.fromJson(Map<String, dynamic> m) => ReleaseNoteBlock(
    kind: ReleaseNoteBlockKind.fromJson(m['kind'] as String?),
    text: (m['text'] as String?) ?? '',
  );

  Map<String, dynamic> toJson() => {'kind': kind.toJson(), 'text': text};
}

@immutable
class IcsFeedConfig {
  final String id;
  final String name;
  final String url;
  final CalendarColor color;
  final bool enabled;

  const IcsFeedConfig({
    required this.id,
    required this.name,
    required this.url,
    this.color = CalendarColor.sky,
    this.enabled = true,
  });

  IcsFeedConfig copyWith({
    String? name,
    String? url,
    CalendarColor? color,
    bool? enabled,
  }) {
    return IcsFeedConfig(
      id: id,
      name: name ?? this.name,
      url: url ?? this.url,
      color: color ?? this.color,
      enabled: enabled ?? this.enabled,
    );
  }

  factory IcsFeedConfig.fromJson(Map<String, dynamic> m) => IcsFeedConfig(
    id: (m['id'] as String?) ?? '',
    name: (m['name'] as String?) ?? '',
    url: (m['url'] as String?) ?? '',
    color: CalendarColor.fromJson(m['color'] as String?),
    enabled: (m['enabled'] as bool?) ?? true,
  );

  Map<String, dynamic> toJson() => {
    'id': id,
    'name': name,
    'url': url,
    'color': color.toJson(),
    'enabled': enabled,
  };
}

@immutable
class GoogleCalendarConfig {
  static const Set<String> _knownKeys = {
    'enabled',
    'client_id',
    'client_secret',
    'access_token',
    'refresh_token',
    'token_expires_at',
    'account_email',
    'calendar_id',
    'ics_feeds',
  };

  final bool enabled;
  final String clientId;
  final String clientSecret;
  final String accessToken;
  final String refreshToken;
  final int tokenExpiresAt;
  final String accountEmail;
  final String calendarId;
  final List<IcsFeedConfig> icsFeeds;
  final Map<String, dynamic> rawExtra;

  const GoogleCalendarConfig({
    this.enabled = false,
    this.clientId = '',
    this.clientSecret = '',
    this.accessToken = '',
    this.refreshToken = '',
    this.tokenExpiresAt = 0,
    this.accountEmail = '',
    this.calendarId = 'primary',
    this.icsFeeds = const [],
    this.rawExtra = const {},
  });

  GoogleCalendarConfig copyWith({
    bool? enabled,
    String? clientId,
    String? clientSecret,
    String? accessToken,
    String? refreshToken,
    int? tokenExpiresAt,
    String? accountEmail,
    String? calendarId,
    List<IcsFeedConfig>? icsFeeds,
    Map<String, dynamic>? rawExtra,
  }) {
    return GoogleCalendarConfig(
      enabled: enabled ?? this.enabled,
      clientId: clientId ?? this.clientId,
      clientSecret: clientSecret ?? this.clientSecret,
      accessToken: accessToken ?? this.accessToken,
      refreshToken: refreshToken ?? this.refreshToken,
      tokenExpiresAt: tokenExpiresAt ?? this.tokenExpiresAt,
      accountEmail: accountEmail ?? this.accountEmail,
      calendarId: calendarId ?? this.calendarId,
      icsFeeds: icsFeeds ?? this.icsFeeds,
      rawExtra: rawExtra ?? this.rawExtra,
    );
  }

  factory GoogleCalendarConfig.fromJson(Map<String, dynamic> m) =>
      GoogleCalendarConfig(
        enabled: (m['enabled'] as bool?) ?? false,
        clientId: (m['client_id'] as String?) ?? '',
        clientSecret: (m['client_secret'] as String?) ?? '',
        accessToken: (m['access_token'] as String?) ?? '',
        refreshToken: (m['refresh_token'] as String?) ?? '',
        tokenExpiresAt: (m['token_expires_at'] as num?)?.toInt() ?? 0,
        accountEmail: (m['account_email'] as String?) ?? '',
        calendarId: (m['calendar_id'] as String?) ?? 'primary',
        icsFeeds: ((m['ics_feeds'] as List<dynamic>?) ?? const [])
            .map((f) => IcsFeedConfig.fromJson(f as Map<String, dynamic>))
            .toList(),
        rawExtra: _extractExtra(m, _knownKeys),
      );

  Map<String, dynamic> toJson() => {
    ...rawExtra,
    'enabled': enabled,
    'client_id': clientId,
    'client_secret': clientSecret,
    'access_token': accessToken,
    'refresh_token': refreshToken,
    'token_expires_at': tokenExpiresAt,
    'account_email': accountEmail,
    'calendar_id': calendarId,
    'ics_feeds': icsFeeds.map((f) => f.toJson()).toList(),
  };
}

// ───────────────────────── 屏幕时间 FFI 1.1 视图模型 ─────────────────────────

@immutable
class StCategoryMeta {
  final String id;
  final String name;
  final int colorHex;

  const StCategoryMeta({
    required this.id,
    required this.name,
    required this.colorHex,
  });

  factory StCategoryMeta.fromJson(Map<String, dynamic> m) => StCategoryMeta(
    id: (m['id'] as String?) ?? '',
    name: (m['name'] as String?) ?? '',
    colorHex: (m['color_hex'] as num?)?.toInt() ?? 0x64748B,
  );
}

@immutable
class StMeta {
  final bool hasData;
  final String? exportedAt;
  final String? sourceDevice;
  final String? checksum;
  final int totalDays;
  final int detailDays;
  final DateTime? earliestDate;
  final DateTime? latestDate;
  final DateTime? latestDetailDate;
  final List<StCategoryMeta> categories;
  final int screenTimeRev;

  const StMeta({
    required this.hasData,
    this.exportedAt,
    this.sourceDevice,
    this.checksum,
    this.totalDays = 0,
    this.detailDays = 0,
    this.earliestDate,
    this.latestDate,
    this.latestDetailDate,
    this.categories = const [],
    this.screenTimeRev = 0,
  });

  factory StMeta.fromJson(Map<String, dynamic> m) => StMeta(
    hasData: (m['has_data'] as bool?) ?? false,
    exportedAt: m['exported_at'] as String?,
    sourceDevice: m['source_device'] as String?,
    checksum: m['checksum'] as String?,
    totalDays: (m['total_days'] as num?)?.toInt() ?? 0,
    detailDays: (m['detail_days'] as num?)?.toInt() ?? 0,
    earliestDate: m['earliest_date'] is String
        ? parseIsoDate(m['earliest_date'] as String)
        : null,
    latestDate: m['latest_date'] is String
        ? parseIsoDate(m['latest_date'] as String)
        : null,
    latestDetailDate: m['latest_detail_date'] is String
        ? parseIsoDate(m['latest_detail_date'] as String)
        : null,
    categories: ((m['categories'] as List<dynamic>?) ?? const [])
        .map((c) => StCategoryMeta.fromJson(c as Map<String, dynamic>))
        .toList(),
    screenTimeRev: (m['screen_time_rev'] as num?)?.toInt() ?? 0,
  );
}

@immutable
class StCategoryShare {
  final String id;
  final String name;
  final int colorHex;
  final int durationMs;

  const StCategoryShare({
    required this.id,
    required this.name,
    required this.colorHex,
    required this.durationMs,
  });

  factory StCategoryShare.fromJson(Map<String, dynamic> m) => StCategoryShare(
    id: (m['id'] as String?) ?? '',
    name: (m['name'] as String?) ?? '',
    colorHex: (m['color_hex'] as num?)?.toInt() ?? 0x64748B,
    durationMs: (m['duration_ms'] as num?)?.toInt() ?? 0,
  );
}

@immutable
class StDomainUsage {
  final String domain;
  final String friendlyName;
  final int durationMs;

  const StDomainUsage({
    required this.domain,
    required this.friendlyName,
    required this.durationMs,
  });

  factory StDomainUsage.fromJson(Map<String, dynamic> m) => StDomainUsage(
    domain: (m['domain'] as String?) ?? '',
    friendlyName: (m['friendly_name'] as String?) ?? '',
    durationMs: (m['duration_ms'] as num?)?.toInt() ?? 0,
  );
}

@immutable
class StAppUsage {
  final String exeKey;
  final String displayName;
  final String categoryId;
  final String categoryName;
  final int categoryColor;
  final int durationMs;
  final bool isBrowser;
  final List<StDomainUsage> domains;
  final String? primaryTitle;

  const StAppUsage({
    required this.exeKey,
    required this.displayName,
    required this.categoryId,
    required this.categoryName,
    required this.categoryColor,
    required this.durationMs,
    this.isBrowser = false,
    this.domains = const [],
    this.primaryTitle,
  });

  factory StAppUsage.fromJson(Map<String, dynamic> m) => StAppUsage(
    exeKey: (m['exe_key'] as String?) ?? '',
    displayName: (m['display_name'] as String?) ?? '',
    categoryId: (m['category_id'] as String?) ?? '',
    categoryName: (m['category_name'] as String?) ?? '',
    categoryColor: (m['category_color'] as num?)?.toInt() ?? 0x64748B,
    durationMs: (m['duration_ms'] as num?)?.toInt() ?? 0,
    isBrowser: (m['is_browser'] as bool?) ?? false,
    domains: ((m['domains'] as List<dynamic>?) ?? const [])
        .map((d) => StDomainUsage.fromJson(d as Map<String, dynamic>))
        .toList(),
    primaryTitle: m['primary_title'] as String?,
  );
}

@immutable
class StBlock {
  final DateTime date;
  final int startMin;
  final int endMin;
  final String dominantCatId;
  final String dominantCatName;
  final int dominantColor;
  final int activeMs;
  final String? primaryTitle;
  final CalendarColor suggestedColor;
  final String suggestedTitle;
  final List<StCategoryShare> categories;
  final List<StAppUsage> apps;

  const StBlock({
    required this.date,
    required this.startMin,
    required this.endMin,
    required this.dominantCatId,
    required this.dominantCatName,
    required this.dominantColor,
    required this.activeMs,
    this.primaryTitle,
    required this.suggestedColor,
    required this.suggestedTitle,
    this.categories = const [],
    this.apps = const [],
  });

  factory StBlock.fromJson(Map<String, dynamic> m) => StBlock(
    date: parseIsoDate(m['date'] as String),
    startMin: (m['start_min'] as num?)?.toInt() ?? 0,
    endMin: (m['end_min'] as num?)?.toInt() ?? 0,
    dominantCatId: (m['dominant_cat_id'] as String?) ?? '',
    dominantCatName: (m['dominant_cat_name'] as String?) ?? '',
    dominantColor: (m['dominant_color'] as num?)?.toInt() ?? 0x64748B,
    activeMs: (m['active_ms'] as num?)?.toInt() ?? 0,
    primaryTitle: m['primary_title'] as String?,
    suggestedColor: CalendarColor.fromJson(m['suggested_color'] as String?),
    suggestedTitle: (m['suggested_title'] as String?) ?? '',
    categories: ((m['categories'] as List<dynamic>?) ?? const [])
        .map((c) => StCategoryShare.fromJson(c as Map<String, dynamic>))
        .toList(),
    apps: ((m['apps'] as List<dynamic>?) ?? const [])
        .map((a) => StAppUsage.fromJson(a as Map<String, dynamic>))
        .toList(),
  );
}

@immutable
class StThreadSummary {
  final String key;
  final String name;
  final int colorIndex;
  final String? domain;
  final int durationMs;
  final String categoryId;
  final String categoryName;
  final int categoryColor;

  const StThreadSummary({
    required this.key,
    required this.name,
    required this.colorIndex,
    this.domain,
    required this.durationMs,
    required this.categoryId,
    required this.categoryName,
    required this.categoryColor,
  });

  factory StThreadSummary.fromJson(Map<String, dynamic> m) => StThreadSummary(
    key: (m['key'] as String?) ?? '',
    name: (m['name'] as String?) ?? '',
    colorIndex: (m['color_index'] as num?)?.toInt() ?? 0,
    domain: m['domain'] as String?,
    durationMs: (m['duration_ms'] as num?)?.toInt() ?? 0,
    categoryId: (m['category_id'] as String?) ?? '',
    categoryName: (m['category_name'] as String?) ?? '',
    categoryColor: (m['category_color'] as num?)?.toInt() ?? 0x64748B,
  );
}

@immutable
class StLaneBlock {
  final String threadKey;
  final String threadName;
  final int colorIndex;
  final double startMinF;
  final double endMinF;
  final int activeMs;
  final String title;
  final String appName;
  final String exeKey;
  final String? domain;
  final String categoryId;
  final String categoryName;
  final int categoryColor;
  final int sessionCount;
  final bool isRest;
  final CalendarColor suggestedColor;
  final String suggestedTitle;

  const StLaneBlock({
    required this.threadKey,
    required this.threadName,
    required this.colorIndex,
    required this.startMinF,
    required this.endMinF,
    required this.activeMs,
    required this.title,
    required this.appName,
    required this.exeKey,
    this.domain,
    required this.categoryId,
    required this.categoryName,
    required this.categoryColor,
    this.sessionCount = 1,
    this.isRest = false,
    required this.suggestedColor,
    required this.suggestedTitle,
  });

  factory StLaneBlock.fromJson(Map<String, dynamic> m) => StLaneBlock(
    threadKey: (m['thread_key'] as String?) ?? '',
    threadName: (m['thread_name'] as String?) ?? '',
    colorIndex: (m['color_index'] as num?)?.toInt() ?? 0,
    startMinF: (m['start_min_f'] as num?)?.toDouble() ?? 0.0,
    endMinF: (m['end_min_f'] as num?)?.toDouble() ?? 0.0,
    activeMs: (m['active_ms'] as num?)?.toInt() ?? 0,
    title: (m['title'] as String?) ?? '',
    appName: (m['app_name'] as String?) ?? '',
    exeKey: (m['exe_key'] as String?) ?? '',
    domain: m['domain'] as String?,
    categoryId: (m['category_id'] as String?) ?? '',
    categoryName: (m['category_name'] as String?) ?? '',
    categoryColor: (m['category_color'] as num?)?.toInt() ?? 0x64748B,
    sessionCount: (m['session_count'] as num?)?.toInt() ?? 1,
    isRest: (m['is_rest'] as bool?) ?? false,
    suggestedColor: CalendarColor.fromJson(m['suggested_color'] as String?),
    suggestedTitle: (m['suggested_title'] as String?) ?? '',
  );
}

@immutable
class StAwayGap {
  final double startMinF;
  final double endMinF;
  final int durationMs;

  const StAwayGap({
    required this.startMinF,
    required this.endMinF,
    required this.durationMs,
  });

  factory StAwayGap.fromJson(Map<String, dynamic> m) => StAwayGap(
    startMinF: (m['start_min_f'] as num?)?.toDouble() ?? 0.0,
    endMinF: (m['end_min_f'] as num?)?.toDouble() ?? 0.0,
    durationMs: (m['duration_ms'] as num?)?.toInt() ?? 0,
  );
}

@immutable
class StDayView {
  final DateTime date;
  final int totalActiveMs;
  final int? firstActiveMin;
  final int? lastActiveMin;
  final bool hasDetail;
  final List<StCategoryShare> categories;
  final List<StThreadSummary> threads;
  final List<List<StLaneBlock>> lanes;
  final List<StAwayGap> awayGaps;
  final List<StBlock> blocks;

  const StDayView({
    required this.date,
    required this.totalActiveMs,
    this.firstActiveMin,
    this.lastActiveMin,
    required this.hasDetail,
    this.categories = const [],
    this.threads = const [],
    this.lanes = const [],
    this.awayGaps = const [],
    this.blocks = const [],
  });

  factory StDayView.fromJson(Map<String, dynamic> m) => StDayView(
    date: parseIsoDate(m['date'] as String),
    totalActiveMs: (m['total_active_ms'] as num?)?.toInt() ?? 0,
    firstActiveMin: (m['first_active_min'] as num?)?.toInt(),
    lastActiveMin: (m['last_active_min'] as num?)?.toInt(),
    hasDetail: (m['has_detail'] as bool?) ?? false,
    categories: ((m['categories'] as List<dynamic>?) ?? const [])
        .map((c) => StCategoryShare.fromJson(c as Map<String, dynamic>))
        .toList(),
    threads: ((m['threads'] as List<dynamic>?) ?? const [])
        .map((t) => StThreadSummary.fromJson(t as Map<String, dynamic>))
        .toList(),
    lanes: ((m['lanes'] as List<dynamic>?) ?? const [])
        .map(
          (lane) => (lane as List<dynamic>)
              .map((b) => StLaneBlock.fromJson(b as Map<String, dynamic>))
              .toList(),
        )
        .toList(),
    awayGaps: ((m['away_gaps'] as List<dynamic>?) ?? const [])
        .map((g) => StAwayGap.fromJson(g as Map<String, dynamic>))
        .toList(),
    blocks: ((m['blocks'] as List<dynamic>?) ?? const [])
        .map((b) => StBlock.fromJson(b as Map<String, dynamic>))
        .toList(),
  );
}

@immutable
class StDaySummary {
  final DateTime date;
  final int totalActiveMs;
  final int? dominantColor;
  final List<StCategoryShare> categories;

  const StDaySummary({
    required this.date,
    required this.totalActiveMs,
    this.dominantColor,
    this.categories = const [],
  });

  factory StDaySummary.fromJson(Map<String, dynamic> m) => StDaySummary(
    date: parseIsoDate(m['date'] as String),
    totalActiveMs: (m['total_active_ms'] as num?)?.toInt() ?? 0,
    dominantColor: (m['dominant_color'] as num?)?.toInt(),
    categories: ((m['categories'] as List<dynamic>?) ?? const [])
        .map((c) => StCategoryShare.fromJson(c as Map<String, dynamic>))
        .toList(),
  );
}

@immutable
class StInspectorItem {
  final DateTime date;
  final int startMin;
  final int endMin;
  final String title;
  final String? primaryTitle;
  final String categoryName;
  final int categoryColor;
  final int activeMs;
  final CalendarColor suggestedColor;
  final String suggestedTitle;
  final List<StCategoryShare> categories;
  final List<StAppUsage> apps;

  const StInspectorItem({
    required this.date,
    required this.startMin,
    required this.endMin,
    required this.title,
    this.primaryTitle,
    required this.categoryName,
    required this.categoryColor,
    required this.activeMs,
    required this.suggestedColor,
    required this.suggestedTitle,
    this.categories = const [],
    this.apps = const [],
  });

  factory StInspectorItem.fromBlock(StBlock b) {
    final start = b.startMin.clamp(0, 24 * 60 - 1);
    final end = b.endMin.clamp(start + 1, 24 * 60);
    final title = b.suggestedTitle.trim().isNotEmpty
        ? b.suggestedTitle.trim()
        : (b.dominantCatName.trim().isNotEmpty
              ? b.dominantCatName.trim()
              : b.dominantCatId);
    final trimmedPrimary = b.primaryTitle?.trim();
    return StInspectorItem(
      date: dateOnly(b.date),
      startMin: start,
      endMin: end,
      title: title,
      primaryTitle:
          (trimmedPrimary != null &&
              trimmedPrimary.isNotEmpty &&
              trimmedPrimary != title)
          ? trimmedPrimary
          : null,
      categoryName: b.dominantCatName,
      categoryColor: b.dominantColor,
      activeMs: b.activeMs,
      suggestedColor: b.suggestedColor,
      suggestedTitle: b.suggestedTitle,
      categories: b.categories,
      apps: b.apps,
    );
  }

  factory StInspectorItem.fromLaneBlock(
    DateTime date,
    StLaneBlock b, {
    required bool isDark,
  }) {
    final start = b.startMinF.floor().clamp(0, 24 * 60 - 1);
    final end = b.endMinF.ceil().clamp(start + 1, 24 * 60);
    final threadTitle = b.threadName.trim();
    final blockTitle = b.title.trim();
    final appDisplay = b.appName.trim();
    final title = threadTitle.isNotEmpty
        ? threadTitle
        : (blockTitle.isNotEmpty
              ? blockTitle
              : (appDisplay.isNotEmpty ? appDisplay : b.suggestedTitle));
    final primaryTitle = (blockTitle.isNotEmpty && blockTitle != title)
        ? blockTitle
        : null;
    final accentHex = b.isRest
        ? b.categoryColor
        : stThreadAccentHex(b.colorIndex, isDark);

    final domain = b.domain?.trim();
    final domains = (domain != null && domain.isNotEmpty)
        ? [
            StDomainUsage(
              domain: domain,
              friendlyName: threadTitle.isNotEmpty ? threadTitle : domain,
              durationMs: b.activeMs,
            ),
          ]
        : const <StDomainUsage>[];

    final resolvedAppName = appDisplay.isNotEmpty
        ? appDisplay
        : (threadTitle.isNotEmpty
              ? threadTitle
              : (domain != null && domain.isNotEmpty ? domain : b.exeKey));
    final apps =
        (resolvedAppName.isNotEmpty ||
            b.exeKey.isNotEmpty ||
            domains.isNotEmpty)
        ? [
            StAppUsage(
              exeKey: b.exeKey,
              displayName: resolvedAppName,
              categoryId: b.categoryId,
              categoryName: b.categoryName,
              categoryColor: b.categoryColor,
              durationMs: b.activeMs,
              isBrowser: domains.isNotEmpty,
              domains: domains,
              primaryTitle: blockTitle.isNotEmpty ? blockTitle : null,
            ),
          ]
        : const <StAppUsage>[];

    final categories = b.categoryName.isNotEmpty || b.categoryId.isNotEmpty
        ? [
            StCategoryShare(
              id: b.categoryId,
              name: b.categoryName,
              colorHex: b.categoryColor,
              durationMs: b.activeMs,
            ),
          ]
        : const <StCategoryShare>[];

    return StInspectorItem(
      date: dateOnly(date),
      startMin: start,
      endMin: end,
      title: title,
      primaryTitle: primaryTitle,
      categoryName: b.categoryName,
      categoryColor: accentHex,
      activeMs: b.activeMs,
      suggestedColor: b.suggestedColor,
      suggestedTitle: b.suggestedTitle.trim().isNotEmpty
          ? b.suggestedTitle
          : title,
      categories: categories,
      apps: apps,
    );
  }
}

const List<int> kStThreadPaletteLight = [
  0x2563EB,
  0xC2521A,
  0xB8390E,
  0x8B2FC9,
  0x168A6E,
  0x0E7490,
  0xC0267D,
  0xB45309,
  0x4F46E5,
  0x475569,
];

const List<int> kStThreadPaletteDark = [
  0x3B82F6,
  0xD96B27,
  0xD94E28,
  0xA855F7,
  0x10B981,
  0x06B6D4,
  0xEC4899,
  0xF59E0B,
  0x6366F1,
  0x64748B,
];

int stThreadAccentHex(int colorIndex, bool dark) {
  final palette = dark ? kStThreadPaletteDark : kStThreadPaletteLight;
  final idx = colorIndex < 0 ? 0 : colorIndex % palette.length;
  return palette[idx];
}

int adaptiveStBucketMins(double hourHeight) =>
    hourHeight < 44 ? 60 : (hourHeight < 68 ? 30 : 15);

String formatDurationMs(int ms) {
  if (ms <= 0) return '0m';
  final totalSecs = ms ~/ 1000;
  if (totalSecs < 60) {
    return totalSecs <= 0 ? '0m' : '${totalSecs}s';
  }
  final totalMins = (totalSecs + 30) ~/ 60;
  final h = totalMins ~/ 60;
  final m = totalMins % 60;
  if (h == 0) return '${m}m';
  if (m == 0) return '${h}h';
  return '${h}h ${m}m';
}

String formatHoursCompact(int ms) {
  if (ms <= 0) return '0m';
  final totalSecs = ms ~/ 1000;
  if (totalSecs < 60) {
    return totalSecs <= 0 ? '0m' : '${totalSecs}s';
  }
  final totalMins = (totalSecs + 30) ~/ 60;
  if (totalMins < 60) return '${totalMins}m';
  final hours = ms / 3600000.0;
  final formatted = hours.toStringAsFixed(1);
  return formatted.endsWith('.0')
      ? '${formatted.substring(0, formatted.length - 2)}h'
      : '${formatted}h';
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
  final clamped = mins.clamp(0, maxDayEndMins);
  if (clamped <= 24 * 60) {
    final h = clamped ~/ 60;
    final m = clamped % 60;
    return '$h:${m.toString().padLeft(2, '0')}';
  }
  final over = clamped - 24 * 60;
  final h = over ~/ 60;
  final m = over % 60;
  return '+$h:${m.toString().padLeft(2, '0')}';
}

String formatMinutesPadded(int mins) {
  final clamped = mins.clamp(0, maxDayEndMins);
  if (clamped <= 24 * 60) {
    final h = clamped ~/ 60;
    final m = clamped % 60;
    return '${h.toString().padLeft(2, '0')}:${m.toString().padLeft(2, '0')}';
  }
  final over = clamped - 24 * 60;
  final h = over ~/ 60;
  final m = over % 60;
  return '+$h:${m.toString().padLeft(2, '0')}';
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
  final thu = d.add(Duration(days: 4 - d.weekday));
  final jan1 = DateTime.utc(thu.year, 1, 1);
  return (thu.difference(jan1).inDays ~/ 7) + 1;
}

// ───────────────────────── 重复规则数学与 1:1 Rust 镜像评估 ─────────────────────────

const int _kWeekdaysMask = 0x1F; // Mon..=Fri (bits 0..=4)

bool isLeapYear(int year) =>
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);

int daysInMonth(int year, int month) => switch (month) {
  1 || 3 || 5 || 7 || 8 || 10 || 12 => 31,
  4 || 6 || 9 || 11 => 30,
  2 => isLeapYear(year) ? 29 : 28,
  _ => 30,
};

DateTime? nthWeekdayInMonth(int year, int month, int nth, int weekday) {
  if (weekday < 0 || weekday > 6 || month < 1 || month > 12) return null;
  final dim = daysInMonth(year, month);
  if (nth == -1) {
    final last = DateTime(year, month, dim);
    final lastWd = last.weekday - 1;
    final diff = (lastWd - weekday) % 7;
    return DateTime(year, month, dim - diff);
  }
  if (nth >= 1 && nth <= 4) {
    final first = DateTime(year, month, 1);
    final firstWd = first.weekday - 1;
    final offset = (weekday - firstWd) % 7;
    final day = 1 + offset + (nth - 1) * 7;
    return day <= dim ? DateTime(year, month, day) : null;
  }
  return null;
}

({int nth, bool isLast}) weekdayOccurrenceInMonth(DateTime date) {
  final day = date.day;
  final nth = ((day - 1) ~/ 7) + 1;
  final isLast = day + 7 > daysInMonth(date.year, date.month);
  return (nth: nth, isLast: isLast);
}

int calendarDaysBetween(DateTime from, DateTime to) => DateTime.utc(
  to.year,
  to.month,
  to.day,
).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

DateTime _mondayOfWeek(DateTime d) =>
    DateTime(d.year, d.month, d.day - (d.weekday - 1));

int _popcount7(int mask) {
  var m = mask & 0x7F;
  var count = 0;
  while (m != 0) {
    count += m & 1;
    m >>= 1;
  }
  return count;
}

int _weeklyEffectiveMask(Recurrence rec, DateTime origin, int byWeekdays) {
  return switch (rec) {
    Recurrence.weekdays => _kWeekdaysMask,
    Recurrence.weekly =>
      (byWeekdays & 0x7F) != 0
          ? (byWeekdays & 0x7F)
          : (1 << (origin.weekday - 1)),
    _ => 0,
  };
}

({
  int interval,
  int byWeekdays,
  MonthlyRuleMode monthlyMode,
  RecurrenceEnd end,
  List<String> exdates,
})
_effectiveRuleParams(RecurrenceRule? rule) {
  if (rule == null) {
    return (
      interval: 1,
      byWeekdays: 0,
      monthlyMode: const MonthlyRuleMode.dayOfMonth(),
      end: const RecurrenceEnd.never(),
      exdates: const [],
    );
  }
  return (
    interval: rule.interval.clamp(1, 99),
    byWeekdays: rule.byWeekdays & 0x7F,
    monthlyMode: rule.monthlyMode.normalized(),
    end: rule.end,
    exdates: rule.exdates,
  );
}

bool _ruleMatchesDay(
  Recurrence rec,
  DateTime origin,
  DateTime day,
  int interval,
  int byWeekdays,
  MonthlyRuleMode monthlyMode,
) {
  if (day.isBefore(origin)) return false;
  final step = interval.clamp(1, 99);
  switch (rec) {
    case Recurrence.none:
      return false;
    case Recurrence.daily:
      return calendarDaysBetween(origin, day) % step == 0;
    case Recurrence.weekdays:
    case Recurrence.weekly:
      final mask = _weeklyEffectiveMask(rec, origin, byWeekdays);
      final dayWd = day.weekday - 1;
      if ((mask & (1 << dayWd)) == 0) return false;
      final weeksDiff =
          calendarDaysBetween(_mondayOfWeek(origin), _mondayOfWeek(day)) ~/ 7;
      return weeksDiff >= 0 && weeksDiff % step == 0;
    case Recurrence.monthly:
      final monthsDiff =
          (day.year - origin.year) * 12 + (day.month - origin.month);
      if (monthsDiff < 0 || monthsDiff % step != 0) return false;
      if (monthlyMode.isDefault) {
        final dim = daysInMonth(day.year, day.month);
        return day.day == (origin.day < dim ? origin.day : dim);
      }
      final target = nthWeekdayInMonth(
        day.year,
        day.month,
        monthlyMode.nth,
        monthlyMode.weekday,
      );
      return target != null && target == day;
    case Recurrence.yearly:
      final yearsDiff = day.year - origin.year;
      if (yearsDiff < 0 || yearsDiff % step != 0 || day.month != origin.month) {
        return false;
      }
      final dim = daysInMonth(day.year, day.month);
      return day.day == (origin.day < dim ? origin.day : dim);
  }
}

int _occurrenceIndexBeforeExdates(
  Recurrence rec,
  DateTime origin,
  DateTime day,
  int interval,
  int byWeekdays,
  MonthlyRuleMode monthlyMode,
) {
  final step = interval.clamp(1, 99);
  switch (rec) {
    case Recurrence.none:
      return 0;
    case Recurrence.daily:
      return calendarDaysBetween(origin, day) ~/ step;
    case Recurrence.weekdays:
    case Recurrence.weekly:
      final mask = _weeklyEffectiveMask(rec, origin, byWeekdays);
      final origWd = origin.weekday - 1;
      final dayWd = day.weekday - 1;
      final weeksDiff =
          calendarDaysBetween(_mondayOfWeek(origin), _mondayOfWeek(day)) ~/ 7;
      final k = weeksDiff ~/ step;
      final origBeforeMask = (1 << origWd) - 1;
      final dayBeforeMask = (1 << dayWd) - 1;
      if (k == 0) {
        return _popcount7(mask & (dayBeforeMask & ~origBeforeMask));
      }
      final firstWeek = _popcount7(mask & ~origBeforeMask);
      final fullWeeks = (k - 1) * _popcount7(mask);
      final lastWeek = _popcount7(mask & dayBeforeMask);
      return firstWeek + fullWeeks + lastWeek;
    case Recurrence.monthly:
      final monthsDiff =
          (day.year - origin.year) * 12 + (day.month - origin.month);
      final k = monthsDiff ~/ step;
      if (monthlyMode.isDefault) return k;
      final cand0 = nthWeekdayInMonth(
        origin.year,
        origin.month,
        monthlyMode.nth,
        monthlyMode.weekday,
      );
      final month0Hit = cand0 != null && !cand0.isBefore(origin);
      return month0Hit ? k : (k > 0 ? k - 1 : 0);
    case Recurrence.yearly:
      return (day.year - origin.year) ~/ step;
  }
}

bool _matchesOccurrenceImpl(CalendarEvent ev, DateTime day) {
  final d = dateOnly(day);
  final origin = dateOnly(ev.startDate);
  if (!ev.recurrence.isRecurring) {
    final ed = dateOnly(ev.endDate).isBefore(origin)
        ? origin
        : dateOnly(ev.endDate);
    return !d.isBefore(origin) && !d.isAfter(ed);
  }
  if (d.isBefore(origin)) return false;

  final p = _effectiveRuleParams(ev.recurrenceRule);
  if (p.exdates.isNotEmpty && p.exdates.contains(formatIsoDate(d))) {
    return false;
  }
  if (p.end.isUntil && d.isAfter(dateOnly(p.end.untilDate!))) {
    return false;
  }
  if (!_ruleMatchesDay(
    ev.recurrence,
    origin,
    d,
    p.interval,
    p.byWeekdays,
    p.monthlyMode,
  )) {
    return false;
  }
  if (p.end.isCount) {
    final limit = p.end.countValue ?? 0;
    if (limit <= 0) return false;
    final idx = _occurrenceIndexBeforeExdates(
      ev.recurrence,
      origin,
      d,
      p.interval,
      p.byWeekdays,
      p.monthlyMode,
    );
    if (idx >= limit) return false;
  }
  return true;
}

/// 严格早于 `cutoff`（且 `>= ev.startDate`）的序列次数（扣除 `exdates` 之前，与 Rust 1:1 对齐）。
int countOccurrencesStrictlyBefore(CalendarEvent ev, DateTime cutoff) {
  final origin = dateOnly(ev.startDate);
  final cut = dateOnly(cutoff);
  if (!ev.recurrence.isRecurring || !cut.isAfter(origin)) return 0;

  final lastDay = DateTime(cut.year, cut.month, cut.day - 1);
  final p = _effectiveRuleParams(ev.recurrenceRule);
  final step = p.interval;

  switch (ev.recurrence) {
    case Recurrence.none:
      return 0;
    case Recurrence.daily:
      return (calendarDaysBetween(origin, lastDay) ~/ step) + 1;
    case Recurrence.weekdays:
    case Recurrence.weekly:
      final mask = _weeklyEffectiveMask(ev.recurrence, origin, p.byWeekdays);
      final origWd = origin.weekday - 1;
      final lastWd = lastDay.weekday - 1;
      final origBeforeMask = (1 << origWd) - 1;
      final lastInclMask = (1 << (lastWd + 1)) - 1;
      final weeksDiff =
          calendarDaysBetween(_mondayOfWeek(origin), _mondayOfWeek(lastDay)) ~/
          7;
      final fullActivePeriods = weeksDiff ~/ step;
      final lastWeekIsActive = weeksDiff % step == 0;
      if (fullActivePeriods == 0) {
        if (lastWeekIsActive) {
          return _popcount7(mask & (lastInclMask & ~origBeforeMask));
        }
        return _popcount7(mask & ~origBeforeMask);
      }
      final firstWeek = _popcount7(mask & ~origBeforeMask);
      final perWeek = _popcount7(mask);
      if (lastWeekIsActive) {
        return firstWeek +
            (fullActivePeriods - 1) * perWeek +
            _popcount7(mask & lastInclMask);
      }
      return firstWeek + fullActivePeriods * perWeek;
    case Recurrence.monthly:
      final monthsDiff =
          (lastDay.year - origin.year) * 12 + (lastDay.month - origin.month);
      final k = monthsDiff ~/ step;
      final totalM = origin.year * 12 + (origin.month - 1) + k * step;
      final ly = totalM ~/ 12;
      final lm = (totalM % 12) + 1;
      DateTime? candInMonth(int y, int m) {
        if (p.monthlyMode.isDefault) {
          final dim = daysInMonth(y, m);
          return DateTime(y, m, origin.day < dim ? origin.day : dim);
        }
        return nthWeekdayInMonth(
          y,
          m,
          p.monthlyMode.nth,
          p.monthlyMode.weekday,
        );
      }

      var total = k + 1;
      if (p.monthlyMode.isNthWeekday) {
        final c0 = nthWeekdayInMonth(
          origin.year,
          origin.month,
          p.monthlyMode.nth,
          p.monthlyMode.weekday,
        );
        if (c0 == null || c0.isBefore(origin)) {
          total = total > 0 ? total - 1 : 0;
        }
      }
      final lastCand = candInMonth(ly, lm);
      if (lastCand != null && lastCand.isAfter(lastDay)) {
        total = total > 0 ? total - 1 : 0;
      }
      return total;
    case Recurrence.yearly:
      final yearsDiff = lastDay.year - origin.year;
      final k = yearsDiff ~/ step;
      final lastActiveY = origin.year + k * step;
      final dim = daysInMonth(lastActiveY, origin.month);
      final lastCand = DateTime(
        lastActiveY,
        origin.month,
        origin.day < dim ? origin.day : dim,
      );
      var total = k + 1;
      if (lastCand.isAfter(lastDay)) {
        total = total > 0 ? total - 1 : 0;
      }
      return total;
  }
}

/// 判断给定实例日期是否属于重复序列的首个实例（用于智能隐藏「此日程及之后」）。
bool isFirstOccurrenceOf(CalendarEvent ev, DateTime occurrenceDate) {
  final occ = dateOnly(occurrenceDate);
  final start = dateOnly(ev.startDate);
  if (!occ.isAfter(start)) return true;
  return countOccurrencesStrictlyBefore(ev, occ) == 0;
}

/// 生成极简中/日双语重复摘要（1:1 对齐 Rust `format_recurrence_summary`，无中点拼接符）。
String formatRecurrenceSummary({
  required Recurrence recurrence,
  required DateTime startDate,
  RecurrenceRule? rule,
  required AppLang lang,
}) {
  if (!recurrence.isRecurring) return recurrence.labelFor(lang);
  final p = _effectiveRuleParams(rule);
  final zh = lang == AppLang.zh;
  final origin = dateOnly(startDate);
  final interval = p.interval;

  String base;
  switch (recurrence) {
    case Recurrence.none:
      base = recurrence.labelFor(lang);
    case Recurrence.daily:
      base = zh
          ? (interval == 1 ? '每天' : '每 $interval 天')
          : (interval == 1 ? '毎日' : '$interval日ごと');
    case Recurrence.weekdays:
      base = zh
          ? (interval == 1 ? '工作日' : '每 $interval 周 工作日')
          : (interval == 1 ? '平日' : '$interval週間ごと 平日');
    case Recurrence.weekly:
      final origBit = 1 << (origin.weekday - 1);
      final prefix = zh
          ? (interval == 1 ? '每周' : '每 $interval 周')
          : (interval == 1 ? '毎週' : '$interval週間ごと');
      if (p.byWeekdays != 0 && p.byWeekdays != origBit) {
        const namesZh = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
        const namesJa = ['月', '火', '水', '木', '金', '土', '日'];
        final names = zh ? namesZh : namesJa;
        final parts = <String>[
          for (var i = 0; i < 7; i++)
            if ((p.byWeekdays & (1 << i)) != 0) names[i],
        ];
        base = parts.isEmpty ? prefix : '$prefix ${parts.join('、')}';
      } else {
        base = prefix;
      }
    case Recurrence.monthly:
      final prefix = zh
          ? (interval == 1 ? '每月' : '每 $interval 个月')
          : (interval == 1 ? '毎月' : '$intervalか月ごと');
      if (p.monthlyMode.isDefault) {
        base = prefix;
      } else {
        final wdIdx = p.monthlyMode.weekday.clamp(0, 6);
        final nth = p.monthlyMode.nth;
        if (zh) {
          const names = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
          final ord = nth == -1 ? '最后一个' : '第$nth个';
          base = '$prefix$ord${names[wdIdx]}';
        } else {
          const names = ['月曜', '火曜', '水曜', '木曜', '金曜', '土曜', '日曜'];
          final ord = nth == -1 ? '最終' : '第$nth';
          base = '$prefix$ord${names[wdIdx]}';
        }
      }
    case Recurrence.yearly:
      base = zh
          ? (interval == 1 ? '每年' : '每 $interval 年')
          : (interval == 1 ? '毎年' : '$interval年ごと');
  }

  switch (p.end.kind) {
    case RecurrenceEndKind.never:
      return base;
    case RecurrenceEndKind.until:
      final u = dateOnly(p.end.untilDate!);
      return zh
          ? '$base，至 ${u.year}/${u.month}/${u.day}'
          : '$base、${u.year}/${u.month}/${u.day}まで';
    case RecurrenceEndKind.count:
      final n = p.end.countValue ?? 1;
      return zh ? '$base，共 $n 次' : '$base、計$n回';
  }
}

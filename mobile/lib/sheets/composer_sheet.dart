import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/elastic_slider.dart';
import 'recurring_scope_sheet.dart';

enum _InlineDrawer { none, startWheel, endWheel, iconPicker, prepPicker }

/// Day0 NL Composer 2.0（日程 + 待办双模新建/编辑抽屉）：
/// - 吸顶操作栏（左 `×` / 中 `日程 | 待办` 滑动分段胶囊 / 右珊瑚橙 `↑`），软键盘弹出永不滚走；
/// - 严格互斥的内联抽屉（开始/结束 24–28h 物理滚轮、24 枚 6×4 图标盘、行程/准备时间盘）；
/// - 0ms 实时自然语言识别（自动切换日程/待办、虚线下划线词条、硬 `●`/软 `◎`、地点/重复/全天/准备/收尾、5 日热力缩略图）；
/// - 15m/30m/1h/全天 ↔ Haptic 5m 机械刻度尺拨盘、2×5 十色色板、斜纹与混合色块开关。
class Day0ComposerSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final CalendarEvent? editing;
  final DateTime? occurrenceDate;
  final DateTime initialDate;
  final int initialStartMin;
  final int initialEndMin;
  final String? initialNlQuery;
  final bool initialTodoMode;
  final String? initialTitle;
  final String? initialNotes;
  final CalendarColor? initialColor;

  const Day0ComposerSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.editing,
    this.occurrenceDate,
    required this.initialDate,
    required this.initialStartMin,
    required this.initialEndMin,
    this.initialNlQuery,
    this.initialTodoMode = false,
    this.initialTitle,
    this.initialNotes,
    this.initialColor,
  });

  @override
  State<Day0ComposerSheet> createState() => _Day0ComposerSheetState();
}

class _Day0ComposerSheetState extends State<Day0ComposerSheet> {
  late final TextEditingController _titleCtrl;
  late final TextEditingController _notesCtrl;
  late final FocusNode _titleFocus;
  late final FocusNode _notesFocus;

  late bool _todoMode;
  late bool _manualTabLocked;

  // 日程编辑字段
  late DateTime _date;
  late int _startMin;
  late int _endMin;
  late bool _allDay;
  late CalendarColor _color;
  late Recurrence _recurrence;
  RecurrenceRule? _recurrenceRule;
  bool _manualRecurrencePicked = false;
  late bool _secondary;
  String? _iconKey;
  late bool _solidAccent;
  late bool _striped;
  late int _prepMins;
  late PrepKind _prepKind;
  IconData? _lastInferredIcon;

  // 内嵌重复规则子页状态（单一底卡内滑动切换，严禁二级弹窗）
  bool _recurrenceSubpageOpen = false;
  bool _customRecExpanded = false;
  Recurrence _customFreq = Recurrence.weekly;
  int _customInterval = 1;
  int _customByWeekdays = 0;
  MonthlyRuleMode _customMonthlyMode = const MonthlyRuleMode.dayOfMonth();
  RecurrenceEndKind _customEndKind = RecurrenceEndKind.never;
  late DateTime _customUntilDate;
  int _customCount = 10;

  // 待办编辑字段
  int _todoPriority = 0;
  DateTime? _todoDueDate;
  bool _manualPriorityPicked = false;
  bool _manualDuePicked = false;

  // 严格互斥内联抽屉状态（DESIGN.md §3.2）
  _InlineDrawer _drawer = _InlineDrawer.none;
  FixedExtentScrollController? _dayWheelCtrl;
  FixedExtentScrollController? _hourWheelCtrl;
  FixedExtentScrollController? _minWheelCtrl;
  late DateTime _wheelBaseDay;
  late int _wheelDayCount;

  // 机械刻度尺滑动拨盘状态（5m 精度 + 30m/1h 物理卡顿感）
  bool _rulerScrubbing = false;
  bool _customIntervalMode = false;
  double _rulerOriginX = 0;
  int _rulerOriginDur = 60;

  // 自然语言实时求解结果与约束覆盖
  ParsedSchedule? _nlSpec;
  List<SlotCandidate> _nlCands = [];
  bool? _daySoftOverride;
  bool? _timeSoftOverride;
  int? _prepOverride;
  bool _hasPrepOverride = false;
  PrepKind? _prepKindOverride;
  int? _followupOverride;
  bool _hasFollowupOverride = false;
  bool? _allDayOverride;
  int? _manualDurationOverride;
  bool _manualTimeEdited = false;
  bool _manualColorPicked = false;
  bool _manualPrepPicked = false;
  late final bool _isPrefilled;

  static const int _minDurationMins = 15;
  static const int _maxStartMin = 23 * 60 + 45;

  static int _rawEventEndMin(CalendarEvent e) {
    final sd = dateOnly(e.startDate);
    final ed = dateOnly(e.endDate);
    if (!e.allDay && ed.isAfter(sd) && e.endMin < e.startMin) {
      return 24 * 60 + e.endMin;
    }
    return e.endMin;
  }

  bool get _isEdit => widget.editing != null;
  int get _maxDayEndHour {
    final prefEnd = widget.controller.prefs.clampedDayEndHour;
    final editing = widget.editing;
    if (editing == null) return prefEnd;
    final editEndHour = (_rawEventEndMin(editing) / 60).ceil();
    return math.max(prefEnd, editEndHour).clamp(24, maxDayEndHour);
  }

  int get _maxDayEndMins => _maxDayEndHour * 60;

  ({DateTime baseDay, int dayCount}) _computeDateWheelBounds(DateTime anchor) {
    final today = dateOnly(widget.controller.today);
    final minDefault = _addDays(today, -30);
    final maxDefault = _addDays(today, 150);
    final minForDate = _addDays(anchor, -30);
    final maxForDate = _addDays(anchor, 30);
    final baseDay = minForDate.isBefore(minDefault) ? minForDate : minDefault;
    final endDay = maxForDate.isAfter(maxDefault) ? maxForDate : maxDefault;
    return (baseDay: baseDay, dayCount: _daysBetween(baseDay, endDay) + 1);
  }

  static DateTime _addDays(DateTime d, int delta) =>
      DateTime(d.year, d.month, d.day + delta);

  static DateTime _addMonthsClamped(DateTime d, int monthsDelta) {
    final total = d.year * 12 + (d.month - 1) + monthsDelta;
    final y = total ~/ 12;
    final m = (total % 12) + 1;
    final dim = daysInMonth(y, m);
    return DateTime(y, m, d.day < dim ? d.day : dim);
  }

  static int _daysBetween(DateTime from, DateTime to) {
    final a = DateTime.utc(from.year, from.month, from.day);
    final b = DateTime.utc(to.year, to.month, to.day);
    return b.difference(a).inDays;
  }

  static Color _swatchCheckColor(CalendarColor col, Color swatchFill) {
    if (col == CalendarColor.sun) return const Color(0xFF1C1E24);
    return swatchFill.computeLuminance() > 0.48
        ? const Color(0xFF1C1E24)
        : Colors.white;
  }

  @override
  void initState() {
    super.initState();
    final e = widget.editing;
    _isPrefilled = !_isEdit && widget.initialTitle != null;
    final hasPrefill = _isPrefilled;
    _todoMode = !_isEdit && widget.initialTodoMode;
    _manualTabLocked = !_isEdit && widget.initialTodoMode;

    _titleCtrl = TextEditingController(
      text: e?.title ?? widget.initialTitle ?? widget.initialNlQuery ?? '',
    );
    _notesCtrl = TextEditingController(
      text: e?.notes ?? (hasPrefill ? (widget.initialNotes ?? '') : ''),
    );
    _titleFocus = FocusNode()..addListener(_onFocusChanged);
    _notesFocus = FocusNode()..addListener(_onFocusChanged);

    _date = dateOnly(
      (e != null && e.recurrence.isRecurring && widget.occurrenceDate != null)
          ? widget.occurrenceDate!
          : (e?.startDate ?? widget.initialDate),
    );
    _customUntilDate = _addMonthsClamped(_date, 1);
    final initialWheelBounds = _computeDateWheelBounds(_date);
    _wheelBaseDay = initialWheelBounds.baseDay;
    _wheelDayCount = initialWheelBounds.dayCount;
    final rawStart = e?.startMin ?? widget.initialStartMin;
    final maxStart = math.min(_maxStartMin, _maxDayEndMins - _minDurationMins);
    _startMin = rawStart.clamp(0, maxStart);
    final rawEnd = _isEdit ? _rawEventEndMin(e!) : widget.initialEndMin;
    _endMin = rawEnd.clamp(_startMin + _minDurationMins, _maxDayEndMins);
    _allDay = e?.allDay ?? false;
    _color =
        e?.color ??
        (hasPrefill ? widget.initialColor : null) ??
        (_todoMode ? CalendarColor.amber : CalendarColor.mint);
    if (hasPrefill) {
      _manualColorPicked = widget.initialColor != null;
      _manualTimeEdited = true;
    }
    _recurrence = e?.recurrence ?? Recurrence.none;
    _recurrenceRule = e?.recurrenceRule?.normalized();
    _secondary = e?.secondary ?? false;
    _iconKey = e?.icon;
    _solidAccent = e?.solidAccent ?? false;
    _striped = e?.striped ?? false;
    _prepMins = e?.effectivePrepMins ?? 0;
    _prepKind = e?.effectivePrepKind ?? PrepKind.none;
    _lastInferredIcon = inferEventIcon(_titleCtrl.text);

    _todoDueDate = dateOnly(widget.initialDate);

    _titleCtrl.addListener(_onTitleChanged);
    if (!_isEdit && !hasPrefill && _titleCtrl.text.trim().isNotEmpty) {
      _refreshNl(notify: false);
    }

    final dur = (_endMin - _startMin).clamp(15, 8 * 60);
    _customIntervalMode = !_allDay && dur != 15 && dur != 30 && dur != 60;
  }

  @override
  void dispose() {
    _dayWheelCtrl?.dispose();
    _hourWheelCtrl?.dispose();
    _minWheelCtrl?.dispose();
    _titleFocus.removeListener(_onFocusChanged);
    _notesFocus.removeListener(_onFocusChanged);
    _titleFocus.dispose();
    _notesFocus.dispose();
    _titleCtrl.removeListener(_onTitleChanged);
    _titleCtrl.dispose();
    _notesCtrl.dispose();
    super.dispose();
  }

  void _onFocusChanged() {
    if ((_titleFocus.hasFocus || _notesFocus.hasFocus) &&
        _drawer != _InlineDrawer.none) {
      setState(() => _drawer = _InlineDrawer.none);
    }
  }

  void _prepareWheelControllers(bool isStart) {
    final activeMin = isStart ? _startMin : _endMin;
    final bounds = _computeDateWheelBounds(_date);
    _wheelBaseDay = bounds.baseDay;
    _wheelDayCount = bounds.dayCount;
    final dayIdx = _daysBetween(
      _wheelBaseDay,
      _date,
    ).clamp(0, _wheelDayCount - 1);
    final maxH = isStart ? 23 : _maxDayEndHour;
    final h = (activeMin ~/ 60).clamp(0, maxH);
    final s = (!isStart && h >= _maxDayEndHour)
        ? 0
        : (isStart && h >= 23)
        ? ((activeMin % 60) ~/ 5).clamp(0, 9)
        : ((activeMin % 60) ~/ 5).clamp(0, 11);

    final oldDay = _dayWheelCtrl;
    final oldHour = _hourWheelCtrl;
    final oldMin = _minWheelCtrl;
    _dayWheelCtrl = FixedExtentScrollController(initialItem: dayIdx);
    _hourWheelCtrl = FixedExtentScrollController(initialItem: h);
    _minWheelCtrl = FixedExtentScrollController(initialItem: s);

    if (oldDay != null || oldHour != null || oldMin != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        oldDay?.dispose();
        oldHour?.dispose();
        oldMin?.dispose();
      });
    }
  }

  void _toggleDrawer(_InlineDrawer target) {
    HapticFeedback.selectionClick();
    if (_drawer == target) {
      setState(() => _drawer = _InlineDrawer.none);
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    if (target == _InlineDrawer.startWheel ||
        target == _InlineDrawer.endWheel) {
      _prepareWheelControllers(target == _InlineDrawer.startWheel);
    }
    setState(() {
      _drawer = target;
      _rulerScrubbing = false;
    });
  }

  void _onSelectTab(int idx) {
    final nextTodo = idx == 1;
    if (_todoMode == nextTodo && _manualTabLocked) return;
    setState(() {
      _todoMode = nextTodo;
      _manualTabLocked = true;
      _drawer = _InlineDrawer.none;
      _rulerScrubbing = false;
      if (!_manualColorPicked && !_hasNlTokens) {
        _color = nextTodo ? CalendarColor.amber : CalendarColor.mint;
      }
    });
    if (!_isEdit && !_isPrefilled && _titleCtrl.text.trim().isNotEmpty) {
      _refreshNl();
    }
  }

  void _onTitleChanged() {
    if (_isEdit || _isPrefilled) {
      final inferred = inferEventIcon(_titleCtrl.text);
      if (_iconKey == null && inferred != _lastInferredIcon) {
        _lastInferredIcon = inferred;
      }
      setState(() {});
      return;
    }
    _daySoftOverride = null;
    _timeSoftOverride = null;
    _manualDurationOverride = null;
    _manualTimeEdited = false;
    if (!_manualPrepPicked) {
      _prepOverride = null;
      _hasPrepOverride = false;
      _prepKindOverride = null;
    }
    _followupOverride = null;
    _hasFollowupOverride = false;
    _allDayOverride = null;
    if (_titleCtrl.text.trim().isEmpty) {
      _manualTabLocked = widget.initialTodoMode;
    }
    _refreshNl();
  }

  List<DateTime> _heatmapDays() {
    final anchor = _nlSpec?.date ?? widget.controller.selectedDate;
    final mon = _addDays(anchor, -(anchor.weekday - 1));
    return List.generate(5, (i) => _addDays(mon, i));
  }

  void _refreshNl({bool notify = true}) {
    final raw = _titleCtrl.text.trim();
    if (raw.isEmpty || widget.controller.bridge == null) {
      void clearState() {
        _nlSpec = null;
        _nlCands = [];
        _lastInferredIcon = inferEventIcon(raw);
        if (!_manualRecurrencePicked) {
          _recurrence = Recurrence.none;
          _recurrenceRule = null;
        }
      }

      if (notify) {
        setState(clearState);
      } else {
        clearState();
      }
      return;
    }

    final days = _heatmapDays();
    final res = widget.controller.solveNl(
      input: raw,
      visibleDays: days,
      daySoft: _daySoftOverride,
      timeSoft: _timeSoftOverride,
      durationMins: _manualDurationOverride,
      prepMins: _prepOverride,
      hasPrepOverride: _hasPrepOverride,
      prepKind: _prepKindOverride,
      followupMins: _followupOverride,
      hasFollowupOverride: _hasFollowupOverride,
      color: _manualColorPicked ? _color : null,
      target: _manualTabLocked
          ? (_todoMode ? NlTargetKind.todo : NlTargetKind.event)
          : null,
      allDay: _allDayOverride,
      recurrence: _manualRecurrencePicked ? _recurrence : null,
      recurrenceRule: _manualRecurrencePicked ? _recurrenceRule : null,
      hasRecurrenceRuleOverride: _manualRecurrencePicked,
    );

    void applyResult() {
      _nlSpec = res.spec;
      _nlCands = res.candidates;
      _lastInferredIcon = inferEventIcon(
        res.spec.title.isNotEmpty ? res.spec.title : raw,
      );

      if (!_manualTabLocked) {
        _todoMode = res.spec.target == NlTargetKind.todo;
        if (_todoMode && _drawer != _InlineDrawer.none) {
          _drawer = _InlineDrawer.none;
        }
      }
      if (!_manualColorPicked && res.spec.tokens.isNotEmpty) {
        _color = res.spec.color;
      }

      if (_todoMode) {
        if (!_manualDuePicked) {
          if (res.spec.noDate) {
            _todoDueDate = null;
          } else if (res.spec.date != null) {
            _todoDueDate = res.spec.date;
          }
        }
        if (!_manualPriorityPicked && res.spec.priority != null) {
          _todoPriority = res.spec.priority!.clamp(0, 2);
        }
      } else {
        if (!_manualTimeEdited) {
          if (res.spec.date != null) _date = res.spec.date!;
          if (_allDayOverride == null) {
            _allDay = res.spec.allDay;
          }
          if (!res.spec.allDay) {
            final effDur = _manualDurationOverride ?? res.spec.durationMins;
            if (res.spec.time != null && res.spec.time!['type'] == 'exact') {
              _startMin = (res.spec.time!['value'] as num).toInt().clamp(
                0,
                _maxStartMin,
              );
              _endMin = (_startMin + effDur).clamp(
                _startMin + _minDurationMins,
                _maxDayEndMins,
              );
            } else if (_manualDurationOverride != null ||
                res.spec.tokens.any((t) => t.kind == 'duration')) {
              _endMin = (_startMin + effDur).clamp(
                _startMin + _minDurationMins,
                _maxDayEndMins,
              );
            }
          }
        }
        if (!_manualRecurrencePicked) {
          _recurrence = res.spec.recurrence;
          _recurrenceRule = res.spec.recurrence.isRecurring
              ? res.spec.recurrenceRule?.normalized()
              : null;
        }
        if (!_manualPrepPicked) {
          _prepMins = (res.spec.prepMins ?? 0).clamp(0, maxPrepMins);
          _prepKind = _prepMins > 0
              ? res.spec.prepKind.orDefaultPrep
              : PrepKind.none;
        }
      }
    }

    if (notify) {
      setState(applyResult);
    } else {
      applyResult();
    }
  }

  bool get _hasNlTokens =>
      !_isEdit && !_isPrefilled && _nlSpec != null && _nlSpec!.tokens.isNotEmpty;

  int get _durationMins =>
      (_endMin - _startMin).clamp(_minDurationMins, 12 * 60);

  void _setDuration(int mins) {
    final d = mins.clamp(_minDurationMins, 8 * 60);
    setState(() {
      _allDay = false;
      _allDayOverride = null;
      _manualDurationOverride = d;
      _endMin = (_startMin + d).clamp(
        _startMin + _minDurationMins,
        _maxDayEndMins,
      );
    });
    if (_hasNlTokens) {
      _refreshNl();
    }
  }

  ParsedSchedule _buildEffectiveSpec(
    ParsedSchedule base, {
    required bool asTodo,
  }) {
    final map = Map<String, dynamic>.from(base.rawJson);
    final extraNotes = _notesCtrl.text.trim();
    final baseNotes = base.notes.trim();
    final mergedNotes = extraNotes.isEmpty
        ? baseNotes
        : (baseNotes.isEmpty || baseNotes == extraNotes
              ? extraNotes
              : '$baseNotes\n$extraNotes');

    map['target'] = asTodo
        ? NlTargetKind.todo.toJson()
        : NlTargetKind.event.toJson();
    map['color'] = _color.toJson();
    map['notes'] = mergedNotes;

    if (asTodo) {
      map['all_day'] = false;
      map['priority'] = _todoPriority;
      map['no_date'] = _todoDueDate == null;
      map['date'] = _todoDueDate != null ? formatIsoDate(_todoDueDate!) : null;
    } else {
      map['recurrence'] = _recurrence.toJson();
      final normRule = _recurrence.isRecurring
          ? _recurrenceRule?.normalized()
          : null;
      if (normRule != null) {
        map['recurrence_rule'] = normRule.toJson();
      } else {
        map.remove('recurrence_rule');
      }
      map['all_day'] = _allDay;
      if (_allDay || _prepMins <= 0) {
        map['prep_mins'] = null;
        map['prep_kind'] = PrepKind.none.toJson();
      } else {
        map['prep_mins'] = _prepMins.clamp(1, maxPrepMins);
        map['prep_kind'] = _prepKind.orDefaultPrep.toJson();
      }
      if (_allDay) {
        map['date'] = formatIsoDate(_date);
      }
    }
    return ParsedSchedule.fromJson(map);
  }

  bool get _isPresetBiweekly {
    if (_recurrence != Recurrence.weekly) return false;
    final r = _recurrenceRule;
    if (r == null || r.interval != 2 || !r.end.isNever) return false;
    final origBit = 1 << (_date.weekday - 1);
    return r.byWeekdays == 0 || r.byWeekdays == origBit;
  }

  bool _isSimplePreset(Recurrence rec) {
    if (_recurrence != rec) return false;
    if (rec == Recurrence.none) return true;
    final r = _recurrenceRule;
    if (r == null) return true;
    if (r.interval != 1 || !r.end.isNever) return false;
    if (rec == Recurrence.weekly) {
      final origBit = 1 << (_date.weekday - 1);
      return r.byWeekdays == 0 || r.byWeekdays == origBit;
    }
    if (rec == Recurrence.monthly) {
      return r.monthlyMode.isDefault;
    }
    return r.byWeekdays == 0 && r.monthlyMode.isDefault;
  }

  bool get _isCustomRecurrenceActive {
    if (!_recurrence.isRecurring) return false;
    if (_isPresetBiweekly) return false;
    return !_isSimplePreset(_recurrence);
  }

  void _seedCustomDraftFromCurrent() {
    _customFreq = switch (_recurrence) {
      Recurrence.daily => Recurrence.daily,
      Recurrence.monthly => Recurrence.monthly,
      Recurrence.yearly => Recurrence.yearly,
      _ => Recurrence.weekly,
    };
    final r = _recurrenceRule;
    _customInterval = (r?.interval ?? 1).clamp(1, 99);
    if (_recurrence == Recurrence.weekdays) {
      _customByWeekdays = 0x1F;
    } else if (_recurrence == Recurrence.weekly &&
        r != null &&
        r.byWeekdays != 0) {
      _customByWeekdays = r.byWeekdays & 0x7F;
    } else {
      _customByWeekdays = 1 << (_date.weekday - 1);
    }
    _customMonthlyMode = (_recurrence == Recurrence.monthly && r != null)
        ? r.monthlyMode.normalized()
        : const MonthlyRuleMode.dayOfMonth();
    final end = r?.end ?? const RecurrenceEnd.never();
    _customEndKind = end.kind;
    _customUntilDate = end.isUntil && end.untilDate != null
        ? dateOnly(end.untilDate!)
        : _addMonthsClamped(_date, 1);
    _customCount = end.isCount && end.countValue != null
        ? end.countValue!.clamp(1, 999)
        : 10;
  }

  RecurrenceRule? _buildCustomDraftRule({bool includeExistingExdates = true}) {
    final origBit = 1 << (_date.weekday - 1);
    final rawMask = _customByWeekdays & 0x7F;
    final effMask = _customFreq == Recurrence.weekly
        ? (rawMask == 0 || rawMask == origBit ? 0 : rawMask)
        : 0;
    final effMonthly = _customFreq == Recurrence.monthly
        ? _customMonthlyMode.normalized()
        : const MonthlyRuleMode.dayOfMonth();
    final effEnd = switch (_customEndKind) {
      RecurrenceEndKind.never => const RecurrenceEnd.never(),
      RecurrenceEndKind.until => RecurrenceEnd.until(
        _customUntilDate.isBefore(_date) ? _date : _customUntilDate,
      ),
      RecurrenceEndKind.count => RecurrenceEnd.count(_customCount.clamp(1, 999)),
    };
    final exdates = includeExistingExdates
        ? (widget.editing?.recurrenceRule?.exdates ?? const <String>[])
        : const <String>[];
    return RecurrenceRule(
      interval: _customInterval.clamp(1, 99),
      byWeekdays: effMask,
      monthlyMode: effMonthly,
      end: effEnd,
      exdates: exdates,
    ).normalized();
  }

  void _openRecurrenceSubpage() {
    HapticFeedback.selectionClick();
    FocusManager.instance.primaryFocus?.unfocus();
    _seedCustomDraftFromCurrent();
    setState(() {
      _drawer = _InlineDrawer.none;
      _rulerScrubbing = false;
      _customRecExpanded = _isCustomRecurrenceActive;
      _recurrenceSubpageOpen = true;
    });
  }

  void _applyQuickRecurrencePreset(Recurrence rec, {int interval = 1}) {
    HapticFeedback.selectionClick();
    final preservedExdates = rec.isRecurring
        ? (widget.editing?.recurrenceRule?.exdates ?? const <String>[])
        : const <String>[];
    final nextRule = rec.isRecurring
        ? RecurrenceRule(
            interval: interval,
            exdates: preservedExdates,
          ).normalized()
        : null;
    setState(() {
      _recurrence = rec;
      _recurrenceRule = nextRule;
      _manualRecurrencePicked = true;
      _customRecExpanded = false;
      _recurrenceSubpageOpen = false;
    });
    if (_hasNlTokens) _refreshNl();
  }

  void _commitCustomRecurrence() {
    HapticFeedback.selectionClick();
    final nextRule = _buildCustomDraftRule(includeExistingExdates: true);
    setState(() {
      _recurrence = _customFreq;
      _recurrenceRule = nextRule;
      _manualRecurrencePicked = true;
      _recurrenceSubpageOpen = false;
    });
    if (_hasNlTokens) _refreshNl();
  }

  Future<void> _deleteEditingEvent() async {
    final orig = widget.editing;
    if (orig == null) return;
    final c = widget.controller;
    if (orig.recurrence.isRecurring) {
      final occDate = dateOnly(widget.occurrenceDate ?? orig.startDate);
      final scope = await showRecurringScopeSheet(
        context,
        pal: widget.pal,
        txt: widget.txt,
        isDelete: true,
        isFirstOccurrence: isFirstOccurrenceOf(orig, occDate),
      );
      if (!mounted || scope == null) return;
      HapticFeedback.mediumImpact();
      c.mutateRecurringEvent(
        masterId: orig.id,
        occurrenceDate: occDate,
        scope: scope,
        op: RecurringMutationOp.delete,
      );
      Navigator.of(context).pop();
      return;
    }
    HapticFeedback.mediumImpact();
    c.deleteEvent(orig.id);
    Navigator.of(context).pop();
  }

  bool _hasEditingRecurringParent() {
    final orig = widget.editing;
    return orig != null &&
        orig.isRecurringException &&
        widget.controller.events.any((e) => e.id == orig.recurrenceParentId);
  }

  void _resetEditingException() {
    final orig = widget.editing;
    if (orig == null || !_hasEditingRecurringParent()) return;
    final occDate = orig.originalStartDate != null
        ? parseIsoDate(orig.originalStartDate!)
        : _date;
    HapticFeedback.mediumImpact();
    try {
      widget.controller.mutateRecurringEvent(
        masterId: orig.id,
        occurrenceDate: occDate,
        op: RecurringMutationOp.resetException,
      );
    } on StateError {
      // Parent disappeared concurrently; fail safely without crashing UI.
    }
    if (mounted) {
      Navigator.of(context).pop();
    }
  }

  void _submit() {
    if (!_isEdit && _todoMode) {
      _submitTodo();
    } else {
      _submitEvent();
    }
  }

  void _submitTodo() {
    final c = widget.controller;
    final rawTitle = _titleCtrl.text.trim();

    if (_hasNlTokens && c.bridge != null) {
      final effectiveSpec = _buildEffectiveSpec(_nlSpec!, asTodo: true);
      if (effectiveSpec.time != null && _nlCands.isNotEmpty) {
        final exactPerfect =
            effectiveSpec.isExactSingle &&
            _nlCands.length == 1 &&
            _nlCands.first.tier == CandidateTier.perfect;
        if (exactPerfect) {
          HapticFeedback.mediumImpact();
          c.commitNl(spec: effectiveSpec, candidate: _nlCands.first);
          Navigator.of(context).pop();
          return;
        }
        HapticFeedback.lightImpact();
        c.enterNlPicking(
          query: rawTitle,
          spec: effectiveSpec,
          candidates: _nlCands,
        );
        Navigator.of(context).pop();
        return;
      }
      HapticFeedback.mediumImpact();
      c.commitNl(spec: effectiveSpec, candidate: null);
      Navigator.of(context).pop();
      return;
    }

    final title = rawTitle.isEmpty ? widget.txt.untitled : rawTitle;
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final todo = TodoItem(
      id: 'todo-$nowMs',
      title: title,
      notes: _notesCtrl.text.trim(),
      dueDate: _todoDueDate,
      priority: _todoPriority,
      color: _color,
      createdAtMs: nowMs,
    );
    HapticFeedback.mediumImpact();
    c.upsertTodo(todo);
    Navigator.of(context).pop();
  }

  Future<void> _submitEvent() async {
    final c = widget.controller;
    final rawTitle = _titleCtrl.text.trim();

    if (_isEdit) {
      final orig = widget.editing!;
      final origSpanDays = orig.allDay
          ? math.max(
              DateTime.utc(
                orig.endDate.year,
                orig.endDate.month,
                orig.endDate.day,
              ).difference(
                DateTime.utc(
                  orig.startDate.year,
                  orig.startDate.month,
                  orig.startDate.day,
                ),
              ).inDays,
              0,
            )
          : 0;
      final title = rawTitle.isEmpty ? widget.txt.untitled : rawTitle;
      final normRule = _recurrence.isRecurring
          ? _recurrenceRule?.normalized()
          : null;
      final ev = orig.copyWith(
        title: title,
        notes: _notesCtrl.text.trim(),
        startDate: _date,
        endDate: _allDay ? _addDays(_date, origSpanDays) : _date,
        allDay: _allDay,
        startMin: _allDay ? 0 : _startMin,
        endMin: _allDay ? 0 : _endMin,
        color: _color,
        recurrence: _recurrence,
        recurrenceRule: normRule,
        clearRecurrenceRule: normRule == null,
        secondary: _secondary,
        icon: _iconKey,
        clearIcon: _iconKey == null,
        solidAccent: _solidAccent,
        prepMins: _allDay ? 0 : _prepMins,
        prepKind: _allDay || _prepMins == 0
            ? PrepKind.none
            : _prepKind.orDefaultPrep,
        striped: _striped,
      );
      if (orig.recurrence.isRecurring) {
        final occDate = dateOnly(widget.occurrenceDate ?? orig.startDate);
        final scope = await showRecurringScopeSheet(
          context,
          pal: widget.pal,
          txt: widget.txt,
          isDelete: false,
          isFirstOccurrence: isFirstOccurrenceOf(orig, occDate),
        );
        if (!mounted || scope == null) return;
        HapticFeedback.mediumImpact();
        c.mutateRecurringEvent(
          masterId: orig.id,
          occurrenceDate: occDate,
          scope: scope,
          op: RecurringMutationOp.update,
          event: ev,
        );
        c.selectDate(_date);
        Navigator.of(context).pop();
        return;
      }
      HapticFeedback.mediumImpact();
      c.upsertEvent(ev);
      c.selectDate(_date);
      Navigator.of(context).pop();
      return;
    }

    if (!_manualTimeEdited &&
        _hasNlTokens &&
        c.bridge != null &&
        (_nlCands.isNotEmpty || _allDay)) {
      final effectiveSpec = _buildEffectiveSpec(_nlSpec!, asTodo: false);
      final eventOverrides = (
        icon: _iconKey,
        solidAccent: _solidAccent,
        striped: _striped,
        secondary: _secondary,
      );
      final exactPerfect =
          (_allDay && !effectiveSpec.daySoft) ||
          (effectiveSpec.isExactSingle &&
              _nlCands.length == 1 &&
              _nlCands.first.tier == CandidateTier.perfect);
      if (exactPerfect) {
        HapticFeedback.mediumImpact();
        c.commitNl(
          spec: effectiveSpec,
          candidate: _nlCands.isNotEmpty ? _nlCands.first : null,
          eventOverrides: eventOverrides,
        );
        Navigator.of(context).pop();
        return;
      }
      if (_nlCands.isNotEmpty) {
        HapticFeedback.lightImpact();
        c.enterNlPicking(
          query: rawTitle,
          spec: effectiveSpec,
          candidates: _nlCands,
          eventOverrides: eventOverrides,
        );
        Navigator.of(context).pop();
        return;
      }
    }

    final nlTitle = _hasNlTokens ? _nlSpec?.title.trim() : null;
    final title = (nlTitle != null && nlTitle.isNotEmpty)
        ? nlTitle
        : (rawTitle.isEmpty ? widget.txt.untitled : rawTitle);
    final nlLocationNotes = _nlSpec?.composedNotes(widget.controller.prefs.lang);
    final manualNotes = _notesCtrl.text.trim();
    final combinedNotes = (nlLocationNotes != null &&
            nlLocationNotes.isNotEmpty &&
            manualNotes.isNotEmpty &&
            !nlLocationNotes.contains(manualNotes))
        ? '$nlLocationNotes\n$manualNotes'
        : (manualNotes.isNotEmpty ? manualNotes : (nlLocationNotes ?? ''));

    final normRule = _recurrence.isRecurring
        ? _recurrenceRule?.normalized()
        : null;
    final ev = CalendarEvent(
      id: 'ev-${DateTime.now().millisecondsSinceEpoch}',
      title: title,
      notes: combinedNotes,
      startDate: _date,
      endDate: _date,
      allDay: _allDay,
      startMin: _allDay ? 0 : _startMin,
      endMin: _allDay ? 0 : _endMin,
      color: _color,
      recurrence: _recurrence,
      recurrenceRule: normRule,
      secondary: _secondary,
      icon: _iconKey,
      solidAccent: _solidAccent,
      prepMins: _allDay ? 0 : _prepMins,
      prepKind: _allDay || _prepMins == 0
          ? PrepKind.none
          : _prepKind.orDefaultPrep,
      striped: _striped,
    );
    HapticFeedback.mediumImpact();
    c.upsertEvent(ev);
    c.selectDate(_date);
    Navigator.of(context).pop();
  }

  IconData? _resolvedPreviewIcon() => resolveEventIcon(
    CalendarEvent(
      id: '',
      title: _nlSpec != null && _nlSpec!.title.isNotEmpty
          ? _nlSpec!.title
          : _titleCtrl.text,
      startDate: _date,
      endDate: _date,
      startMin: _startMin,
      endMin: _endMin,
      icon: _iconKey,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final txt = widget.txt;
    final prefs = widget.controller.prefs;
    final lang = prefs.lang;
    final reduce = day0ReduceMotion(context);
    final screenH = MediaQuery.sizeOf(context).height;
    final viewInsets = MediaQuery.viewInsetsOf(context).bottom;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    final pinnedHeader = Padding(
      padding: const EdgeInsets.fromLTRB(18, 12, 18, 10),
      child: Row(
        children: [
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => Navigator.of(context).pop(),
            child: Container(
              width: 34,
              height: 34,
              decoration: BoxDecoration(
                color: pal.bgPill,
                shape: BoxShape.circle,
              ),
              child: Icon(
                Icons.close_rounded,
                size: 18,
                color: pal.textSecondary,
              ),
            ),
          ),
          Expanded(
            child: _isEdit
                ? const SizedBox.shrink()
                : Center(
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 168),
                        child: SlidingSegmentedPill(
                          labels: [txt.nlTabEvent, txt.nlTabTodo],
                          selectedIndex: _todoMode ? 1 : 0,
                          onSelected: _onSelectTab,
                          pal: pal,
                          height: 34,
                          fontSize: 12.5,
                        ),
                      ),
                    ),
                  ),
          ),
          if (_isEdit) ...[
            GestureDetector(
              key: const ValueKey('composer-delete-btn'),
              behavior: HitTestBehavior.opaque,
              onTap: _deleteEditingEvent,
              child: Container(
                width: 34,
                height: 34,
                decoration: BoxDecoration(
                  color: pal.bgPill,
                  shape: BoxShape.circle,
                ),
                child: Icon(
                  Icons.delete_outline_rounded,
                  size: 18,
                  color: pal.nowRed,
                ),
              ),
            ),
            const SizedBox(width: 8),
          ],
          GestureDetector(
            key: const ValueKey('composer-submit-btn'),
            behavior: HitTestBehavior.opaque,
            onTap: _submit,
            child: Container(
              width: 36,
              height: 36,
              decoration: BoxDecoration(
                color: pal.todayBadgeBg,
                shape: BoxShape.circle,
              ),
              child: const Icon(
                Icons.arrow_upward_rounded,
                size: 19,
                color: Colors.white,
              ),
            ),
          ),
        ],
      ),
    );

    final mainPage = Column(
      key: const ValueKey('composer-page-main'),
      mainAxisSize: MainAxisSize.min,
      children: [
        pinnedHeader,
        Divider(
          height: 1,
          thickness: 1,
          color: pal.border.withValues(alpha: 0.45),
        ),
        Flexible(
          child: SingleChildScrollView(
            physics: const BouncingScrollPhysics(),
            padding: const EdgeInsets.fromLTRB(18, 12, 18, 18),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                _buildSharedTitleRow(pal, txt, prefs, reduce),
                if (!_isEdit && _todoMode)
                  _buildTodoBody(pal, txt, lang, reduce)
                else
                  _buildEventBody(pal, txt, lang, prefs, reduce),
              ],
            ),
          ),
        ),
      ],
    );

    return PopScope(
      canPop: !_recurrenceSubpageOpen,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && _recurrenceSubpageOpen) {
          HapticFeedback.selectionClick();
          setState(() => _recurrenceSubpageOpen = false);
        }
      },
      child: AnimatedPadding(
        duration: reduce ? Duration.zero : const Duration(milliseconds: 160),
        curve: kDay0CurveOut,
        padding: EdgeInsets.only(bottom: math.max(viewInsets, bottomSafe)),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: screenH * 0.90),
          child: Container(
            decoration: BoxDecoration(
              color: pal.bgElevated,
              borderRadius: const BorderRadius.vertical(
                top: Radius.circular(28),
              ),
            ),
            child: AnimatedSwitcher(
              duration: reduce ? Duration.zero : kDay0DurationSheet,
              switchInCurve: kDay0CurveOut,
              switchOutCurve: Curves.easeInCubic,
              layoutBuilder: (currentChild, previousChildren) => Stack(
                alignment: Alignment.topCenter,
                children: [...previousChildren, ?currentChild],
              ),
              transitionBuilder: (child, animation) {
                if (reduce) return child;
                final isSubpage =
                    child.key == const ValueKey('composer-page-recurrence');
                final beginDx = isSubpage ? 0.14 : -0.10;
                return FadeTransition(
                  opacity: animation,
                  child: SlideTransition(
                    position: Tween<Offset>(
                      begin: Offset(beginDx, 0),
                      end: Offset.zero,
                    ).animate(animation),
                    child: child,
                  ),
                );
              },
              child: _recurrenceSubpageOpen
                  ? _buildRecurrenceSubpage(pal, txt, lang, reduce)
                  : mainPage,
            ),
          ),
        ),
      ),
    );
  }

  // ───────────────────────── 共享标题输入行（切换日程/待办不中断输入法） ─────────────────────────

  Widget _buildSharedTitleRow(
    Day0Palette pal,
    UiText txt,
    AppPrefs prefs,
    bool reduce,
  ) {
    final isTodo = !_isEdit && _todoMode;
    final ccSel = pal.cardStyled(
      _color,
      prefs.cardStyle,
      solidAccent: _solidAccent,
    );
    final classicBar = pal.card(_color).bar;
    final previewIcon = _resolvedPreviewIcon();
    final iconPickerOpen = !isTodo && _drawer == _InlineDrawer.iconPicker;
    final animDur = reduce ? Duration.zero : kDay0DurationControl;

    return Row(
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        AnimatedSwitcher(
          duration: animDur,
          child: isTodo
              ? Container(
                  key: const ValueKey('lead-todo'),
                  width: 22,
                  height: 22,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    border: Border.all(color: classicBar, width: 2.0),
                  ),
                )
              : Container(
                  key: const ValueKey('lead-event'),
                  width: 4,
                  height: 28,
                  decoration: BoxDecoration(
                    color: ccSel.bar,
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
        ),
        const SizedBox(width: 12),
        Expanded(
          child: TextField(
            controller: _titleCtrl,
            focusNode: _titleFocus,
            autofocus: !_isEdit,
            style: TextStyle(
              fontSize: 20,
              fontWeight: FontWeight.w700,
              color: pal.textPrimary,
            ),
            decoration: InputDecoration(
              hintText: isTodo
                  ? txt.todoPlaceholder
                  : (_isEdit ? txt.newEvent : txt.nlPlaceholder),
              hintStyle: TextStyle(
                fontSize: 20,
                fontWeight: FontWeight.w500,
                color: pal.textMuted,
              ),
              border: InputBorder.none,
              isDense: true,
              contentPadding: EdgeInsets.zero,
            ),
            textInputAction: TextInputAction.done,
            onSubmitted: (_) => _submit(),
          ),
        ),
        if (!isTodo) ...[
          const SizedBox(width: 8),
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => _toggleDrawer(_InlineDrawer.iconPicker),
            child: AnimatedContainer(
              duration: animDur,
              width: 32,
              height: 32,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: iconPickerOpen
                    ? classicBar.withValues(alpha: 0.16)
                    : pal.bgPill,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(
                  color: iconPickerOpen
                      ? classicBar.withValues(alpha: 0.55)
                      : Colors.transparent,
                  width: 1.0,
                ),
              ),
              child: Icon(
                previewIcon ??
                    (_iconKey == ''
                        ? Icons.do_not_disturb_on_outlined
                        : Icons.category_outlined),
                size: 17,
                color: previewIcon != null
                    ? (_iconKey != null ? classicBar : pal.textPrimary)
                    : pal.textMuted,
              ),
            ),
          ),
        ],
      ],
    );
  }

  // ───────────────────────── 日程模式主体 ─────────────────────────

  Widget _buildEventBody(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    AppPrefs prefs,
    bool reduce,
  ) {
    final classicBar = pal.card(_color).bar;
    final iconPickerOpen = _drawer == _InlineDrawer.iconPicker;
    final wheelOpen =
        _drawer == _InlineDrawer.startWheel ||
        _drawer == _InlineDrawer.endWheel;
    final prepOpen = _drawer == _InlineDrawer.prepPicker;
    final animDur = reduce ? Duration.zero : kDay0DurationControl;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        // 1. 内联 6×4 图标选择盘（互斥展开）
        AnimatedSize(
          duration: animDur,
          curve: kDay0CurveOut,
          alignment: Alignment.topCenter,
          child: iconPickerOpen
              ? _buildIconPickerDrawer(pal, lang, classicBar)
              : const SizedBox.shrink(),
        ),
        // 2. 自然语言实时求解面板（检测到词条时平滑展开）
        AnimatedSize(
          duration: animDur,
          curve: kDay0CurveOut,
          alignment: Alignment.topCenter,
          child: _hasNlTokens
              ? _buildEventNlLivePanel(pal, txt, lang)
              : const SizedBox.shrink(),
        ),
        const SizedBox(height: 16),
        // 3. 双列大号开始/结束时间块 + 内联 24–28h 滚轮
        if (!_allDay) ...[
          _buildDualTimeRow(pal, txt, animDur),
          AnimatedSize(
            duration: reduce ? Duration.zero : const Duration(milliseconds: 240),
            curve: kDay0CurveOut,
            alignment: Alignment.topCenter,
            child: wheelOpen
                ? _buildCalicoTimeWheel(pal)
                : const SizedBox.shrink(),
          ),
          const SizedBox(height: 12),
        ],
        // 4. 15m | 30m | 1h | 全天 ↔ Haptic 5m 机械刻度尺拨盘
        _buildDurationPresetOrRuler(pal, txt, reduce),
        // 5. 开始前行程 / 准备时间单行触发条 + 内联面板
        if (!_allDay) ...[
          const SizedBox(height: 12),
          _buildPrepRowAndDrawer(pal, txt, lang, classicBar, prepOpen, animDur),
        ],
        const SizedBox(height: 12),
        // 6. 2×5 十色色板矩阵
        _buildColorGrid(
          pal: pal,
          selected: _color,
          cardStyle: prefs.cardStyle,
          onPick: (col) {
            HapticFeedback.selectionClick();
            setState(() {
              _color = col;
              _manualColorPicked = true;
            });
            if (_hasNlTokens) _refreshNl();
          },
        ),
        const SizedBox(height: 10),
        // 7. iOS 分组重复入口行（或单次例外「恢复为系列默认」行）
        if (_hasEditingRecurringParent())
          _buildResetExceptionRow(pal, txt)
        else
          _buildRecurrenceTriggerRow(pal, txt, lang, classicBar),
        const SizedBox(height: 10),
        // 8. 视觉选项带：次要 + 斜纹 + (混合模式下)色块强调
        _buildOptionsStrip(pal, txt, lang, prefs, classicBar),
        const SizedBox(height: 10),
        // 9. 备注
        _buildNotesBox(pal, txt),
      ],
    );
  }

  Widget _buildIconPickerDrawer(
    Day0Palette pal,
    AppLang lang,
    Color accent,
  ) {
    final autoLabel = lang == AppLang.zh ? '自动' : '自動';
    final noneLabel = lang == AppLang.zh ? '无' : 'なし';

    Widget modeChip(String label, bool active, VoidCallback onTap) {
      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
          decoration: BoxDecoration(
            color: active ? accent.withValues(alpha: 0.16) : pal.bgPill,
            borderRadius: BorderRadius.circular(999),
            border: Border.all(
              color: active
                  ? accent.withValues(alpha: 0.55)
                  : Colors.transparent,
              width: 0.9,
            ),
          ),
          child: Text(
            label,
            style: TextStyle(
              fontSize: 11.5,
              fontWeight: FontWeight.w600,
              color: active ? pal.textPrimary : pal.textSecondary,
            ),
          ),
        ),
      );
    }

    return Container(
      margin: const EdgeInsets.only(top: 10),
      padding: const EdgeInsets.fromLTRB(10, 10, 10, 8),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: pal.border.withValues(alpha: 0.7)),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              modeChip(autoLabel, _iconKey == null, () {
                HapticFeedback.selectionClick();
                setState(() => _iconKey = null);
              }),
              const SizedBox(width: 6),
              modeChip(noneLabel, _iconKey == '', () {
                HapticFeedback.selectionClick();
                setState(() => _iconKey = '');
              }),
            ],
          ),
          const SizedBox(height: 8),
          for (var r = 0; r < 4; r++) ...[
            if (r > 0) const SizedBox(height: 6),
            Row(
              children: [
                for (var c = 0; c < 6; c++) ...[
                  if (c > 0) const SizedBox(width: 6),
                  Expanded(
                    child: _buildIconCell(
                      entry: kEventIconCatalog[r * 6 + c],
                      selected: _iconKey == kEventIconCatalog[r * 6 + c].key,
                      pal: pal,
                      accent: accent,
                    ),
                  ),
                ],
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildIconCell({
    required Day0IconEntry entry,
    required bool selected,
    required Day0Palette pal,
    required Color accent,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        setState(() {
          _iconKey = entry.key;
          _drawer = _InlineDrawer.none;
        });
      },
      child: Container(
        height: 36,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: selected ? accent.withValues(alpha: 0.18) : pal.bgElevated,
          borderRadius: BorderRadius.circular(10),
          border: Border.all(
            color: selected
                ? accent.withValues(alpha: 0.65)
                : pal.border.withValues(alpha: 0.45),
            width: 0.9,
          ),
        ),
        child: Icon(
          entry.icon,
          size: 18,
          color: selected ? accent : pal.textSecondary,
        ),
      ),
    );
  }

  Widget _buildDualTimeRow(
    Day0Palette pal,
    UiText txt,
    Duration animDur,
  ) {
    final startOpen = _drawer == _InlineDrawer.startWheel;
    final endOpen = _drawer == _InlineDrawer.endWheel;
    final endDisplayDate = _endMin > 24 * 60 ? _addDays(_date, 1) : _date;

    return Row(
      children: [
        Expanded(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => _toggleDrawer(_InlineDrawer.startWheel),
            child: AnimatedContainer(
              duration: animDur,
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: startOpen ? pal.bgPill : Colors.transparent,
                borderRadius: BorderRadius.circular(14),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Container(
                        width: 15,
                        height: 15,
                        decoration: BoxDecoration(
                          color: startOpen ? pal.textPrimary : pal.textMuted,
                          shape: BoxShape.circle,
                        ),
                        child: Icon(
                          Icons.north_east_rounded,
                          size: 10,
                          color: pal.bgElevated,
                        ),
                      ),
                      const SizedBox(width: 5),
                      Text(
                        txt.starts,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w500,
                          color: startOpen ? pal.textPrimary : pal.textMuted,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Text(
                    txt.fullDayPill(_date),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const SizedBox(height: 1),
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerLeft,
                    child: Text(
                      formatMinutesPadded(_startMin),
                      style: TextStyle(
                        fontSize: 28,
                        fontWeight: FontWeight.w800,
                        letterSpacing: -0.6,
                        color: pal.textPrimary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.only(top: 18, left: 4, right: 4),
          child: Icon(
            Icons.chevron_right_rounded,
            size: 18,
            color: pal.textMuted,
          ),
        ),
        Expanded(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => _toggleDrawer(_InlineDrawer.endWheel),
            child: AnimatedContainer(
              duration: animDur,
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: endOpen ? pal.bgPill : Colors.transparent,
                borderRadius: BorderRadius.circular(14),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Container(
                        width: 15,
                        height: 15,
                        decoration: BoxDecoration(
                          color: endOpen ? pal.textPrimary : pal.textMuted,
                          shape: BoxShape.circle,
                        ),
                        child: Icon(
                          Icons.south_east_rounded,
                          size: 10,
                          color: pal.bgElevated,
                        ),
                      ),
                      const SizedBox(width: 5),
                      Text(
                        txt.ends,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w500,
                          color: endOpen ? pal.textPrimary : pal.textMuted,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  AnimatedSwitcher(
                    duration: const Duration(milliseconds: 150),
                    child: _rulerScrubbing
                        ? Container(
                            key: const ValueKey('dur-pill'),
                            padding: const EdgeInsets.symmetric(
                              horizontal: 7,
                              vertical: 1,
                            ),
                            decoration: BoxDecoration(
                              color: pal.bgPill,
                              borderRadius: BorderRadius.circular(6),
                            ),
                            child: Text(
                              formatDurationShort(_durationMins),
                              style: TextStyle(
                                fontSize: 11,
                                fontWeight: FontWeight.w700,
                                color: pal.textPrimary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          )
                        : Text(
                            key: const ValueKey('end-date'),
                            txt.fullDayPill(endDisplayDate),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11.5,
                              fontWeight: FontWeight.w600,
                              color: pal.textSecondary,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                  ),
                  const SizedBox(height: 1),
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerRight,
                    child: Text(
                      formatMinutesPadded(_endMin),
                      style: TextStyle(
                        fontSize: 28,
                        fontWeight: FontWeight.w800,
                        letterSpacing: -0.6,
                        color: pal.textPrimary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildCalicoTimeWheel(Day0Palette pal) {
    final isStart = _drawer == _InlineDrawer.startWheel;
    final wheelId = isStart ? 1 : 2;
    final maxH = isStart ? 23 : _maxDayEndHour;
    final activeMin = isStart ? _startMin : _endMin;
    final activeHour = (activeMin ~/ 60).clamp(0, maxH);
    final atMaxEndHour = !isStart && activeHour >= _maxDayEndHour;
    final atMaxStartHour = isStart && activeHour >= 23;
    final activeStep = atMaxEndHour
        ? 0
        : atMaxStartHour
        ? ((activeMin % 60) ~/ 5).clamp(0, 9)
        : ((activeMin % 60) ~/ 5).clamp(0, 11);
    final baseDay = _wheelBaseDay;
    final dayCount = _wheelDayCount;
    final dayIndex = _daysBetween(baseDay, _date).clamp(0, dayCount - 1);

    void applyTime(DateTime nextDate, int h, int m5) {
      final effM5 = (!isStart && h >= _maxDayEndHour)
          ? 0
          : (isStart && h >= 23 && m5 > 9)
          ? 9
          : m5;
      final mins = h * 60 + effM5 * 5;
      final clampedStart = isStart ? mins.clamp(0, _maxStartMin) : _startMin;
      final clampedEnd = !isStart
          ? mins.clamp(_startMin + _minDurationMins, _maxDayEndMins)
          : _endMin;
      HapticFeedback.selectionClick();
      setState(() {
        _manualTimeEdited = true;
        _date = nextDate;
        if (isStart) {
          final dur = _durationMins;
          _startMin = clampedStart;
          _endMin = (_startMin + dur).clamp(
            _startMin + _minDurationMins,
            _maxDayEndMins,
          );
        } else {
          _endMin = clampedEnd;
        }
        _customIntervalMode =
            !_allDay &&
            _durationMins != 15 &&
            _durationMins != 30 &&
            _durationMins != 60;
      });
      if (isStart && h >= 23 && m5 > 9) {
        final ctrl = _minWheelCtrl;
        if (ctrl != null && ctrl.hasClients && ctrl.selectedItem != 9) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted &&
                identical(_minWheelCtrl, ctrl) &&
                _drawer == _InlineDrawer.startWheel &&
                ctrl.hasClients &&
                ctrl.selectedItem != 9) {
              ctrl.jumpToItem(9);
            }
          });
        }
      } else if (!isStart && h >= _maxDayEndHour) {
        final ctrl = _minWheelCtrl;
        if (ctrl != null && ctrl.hasClients && ctrl.selectedItem != 0) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted &&
                identical(_minWheelCtrl, ctrl) &&
                _drawer == _InlineDrawer.endWheel &&
                ctrl.hasClients &&
                ctrl.selectedItem != 0) {
              ctrl.jumpToItem(0);
            }
          });
        }
      } else if (!isStart && clampedEnd > mins) {
        final clampedH = (clampedEnd ~/ 60).clamp(0, _maxDayEndHour);
        final clampedS = clampedH >= _maxDayEndHour
            ? 0
            : ((clampedEnd % 60) ~/ 5).clamp(0, 11);
        final hourCtrl = _hourWheelCtrl;
        final minCtrl = _minWheelCtrl;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted || _drawer != _InlineDrawer.endWheel) return;
          if (hourCtrl != null &&
              identical(_hourWheelCtrl, hourCtrl) &&
              hourCtrl.hasClients &&
              hourCtrl.selectedItem != clampedH) {
            hourCtrl.jumpToItem(clampedH);
          }
          if (minCtrl != null &&
              identical(_minWheelCtrl, minCtrl) &&
              minCtrl.hasClients &&
              minCtrl.selectedItem != clampedS) {
            minCtrl.jumpToItem(clampedS);
          }
        });
      }
    }

    String hourLabel(int h) {
      if (h <= 24) return h.toString().padLeft(2, '0');
      return '+${h - 24}';
    }

    return Container(
      key: ValueKey('wheel-$wheelId'),
      height: 152,
      margin: const EdgeInsets.only(top: 10),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
      ),
      child: Stack(
        alignment: Alignment.center,
        children: [
          Container(
            height: 34,
            margin: const EdgeInsets.symmetric(horizontal: 6),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(9),
            ),
          ),
          ShaderMask(
            shaderCallback: (bounds) => const LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [
                Colors.transparent,
                Colors.black,
                Colors.black,
                Colors.transparent,
              ],
              stops: [0.0, 0.24, 0.76, 1.0],
            ).createShader(bounds),
            blendMode: BlendMode.dstIn,
            child: Row(
              children: [
                // 日期滚轮（DST 安全日期加法）
                Expanded(
                  flex: 3,
                  child: ListWheelScrollView.useDelegate(
                    controller: _dayWheelCtrl,
                    itemExtent: 34,
                    diameterRatio: 1.35,
                    perspective: 0.0025,
                    physics: const FixedExtentScrollPhysics(),
                    onSelectedItemChanged: (idx) => applyTime(
                      _addDays(baseDay, idx),
                      activeHour,
                      activeStep,
                    ),
                    childDelegate: ListWheelChildBuilderDelegate(
                      childCount: dayCount,
                      builder: (_, idx) {
                        final d = _addDays(baseDay, idx);
                        final sel = idx == dayIndex;
                        return Center(
                          child: Text(
                            d == widget.controller.today
                                ? widget.txt.today
                                : widget.txt.fullDayPill(d),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 14.5,
                              fontWeight: sel
                                  ? FontWeight.w700
                                  : FontWeight.w400,
                              color: sel ? pal.textPrimary : pal.textMuted,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                  ),
                ),
                // 小时滚轮（结束时间支持 0..dayEndHour，次日显示 +1..+4）
                Expanded(
                  flex: 1,
                  child: ListWheelScrollView.useDelegate(
                    controller: _hourWheelCtrl,
                    itemExtent: 34,
                    diameterRatio: 1.35,
                    perspective: 0.0025,
                    physics: const FixedExtentScrollPhysics(),
                    onSelectedItemChanged: (h) =>
                        applyTime(_date, h, activeStep),
                    childDelegate: ListWheelChildBuilderDelegate(
                      childCount: maxH + 1,
                      builder: (_, h) {
                        final sel = h == activeHour;
                        return Center(
                          child: Text(
                            hourLabel(h),
                            style: TextStyle(
                              fontSize: 15.5,
                              fontWeight: sel
                                  ? FontWeight.w700
                                  : FontWeight.w400,
                              color: sel ? pal.textPrimary : pal.textMuted,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                  ),
                ),
                // 分钟滚轮（5m 步进；达到最大日结束小时时锁定 00）
                Expanded(
                  flex: 1,
                  child: ListWheelScrollView.useDelegate(
                    controller: _minWheelCtrl,
                    itemExtent: 34,
                    diameterRatio: 1.35,
                    perspective: 0.0025,
                    physics: const FixedExtentScrollPhysics(),
                    onSelectedItemChanged: (s) =>
                        applyTime(_date, activeHour, s),
                    childDelegate: ListWheelChildBuilderDelegate(
                      childCount: 12,
                      builder: (_, s) {
                        final sel = s == activeStep;
                        final disabled =
                            (atMaxEndHour && s > 0) ||
                            (atMaxStartHour && s > 9);
                        return Center(
                          child: Text(
                            (s * 5).toString().padLeft(2, '0'),
                            style: TextStyle(
                              fontSize: 15.5,
                              fontWeight: sel
                                  ? FontWeight.w700
                                  : FontWeight.w400,
                              color: disabled
                                  ? pal.textMuted.withValues(alpha: 0.25)
                                  : (sel ? pal.textPrimary : pal.textMuted),
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildDurationPresetOrRuler(
    Day0Palette pal,
    UiText txt,
    bool reduce,
  ) {
    final presets = <(String, int?)>[
      ('15m', 15),
      ('30m', 30),
      ('1h', 60),
      (txt.allDay, null),
    ];

    return GestureDetector(
      onHorizontalDragStart: (d) {
        HapticFeedback.lightImpact();
        FocusManager.instance.primaryFocus?.unfocus();
        setState(() {
          _rulerScrubbing = true;
          _allDay = false;
          _allDayOverride = null;
          _drawer = _InlineDrawer.none;
          _rulerOriginX = d.localPosition.dx;
          _rulerOriginDur = _durationMins.clamp(_minDurationMins, 6 * 60);
        });
      },
      onHorizontalDragUpdate: (d) {
        final dx = d.localPosition.dx - _rulerOriginX;
        final deltaMins = (dx / 6.0).round() * 5;
        final next = (_rulerOriginDur + deltaMins).clamp(
          _minDurationMins,
          6 * 60,
        );
        if (next != _durationMins) {
          if (next % 30 == 0) {
            HapticFeedback.lightImpact();
          } else {
            HapticFeedback.selectionClick();
          }
          _setDuration(next);
        }
      },
      onHorizontalDragEnd: (_) => setState(() {
        _rulerScrubbing = false;
        _customIntervalMode =
            _durationMins != 15 && _durationMins != 30 && _durationMins != 60;
      }),
      onHorizontalDragCancel: () => setState(() => _rulerScrubbing = false),
      child: AnimatedContainer(
        duration: reduce ? Duration.zero : kDay0DurationControl,
        curve: kDay0CurveOut,
        height: _rulerScrubbing ? 56 : 40,
        padding: EdgeInsets.all(_rulerScrubbing ? 0 : 3),
        decoration: BoxDecoration(
          color: _rulerScrubbing ? pal.bgElevated : pal.bgPill,
          borderRadius: BorderRadius.circular(13),
          border: _rulerScrubbing
              ? Border.all(color: pal.border.withValues(alpha: 0.7))
              : null,
        ),
        child: _rulerScrubbing
            ? CustomPaint(
                size: const Size(double.infinity, 56),
                painter: _MechanicalRulerPainter(
                  durationMins: _durationMins,
                  tickColor: pal.textPrimary,
                  mutedColor: pal.textMuted,
                  needleColor: pal.todayBadgeBg,
                ),
              )
            : _customIntervalMode && !_allDay
            ? GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  setState(() => _customIntervalMode = false);
                },
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: Row(
                    children: [
                      Icon(
                        Icons.swap_horiz_rounded,
                        size: 16,
                        color: pal.textSecondary,
                      ),
                      const SizedBox(width: 8),
                      Text(
                        txt.interval,
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w500,
                          color: pal.textPrimary,
                        ),
                      ),
                      const Spacer(),
                      Text(
                        formatDurationShort(_durationMins),
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w700,
                          color: pal.textPrimary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                      const SizedBox(width: 4),
                      Icon(
                        Icons.unfold_more_rounded,
                        size: 15,
                        color: pal.textMuted,
                      ),
                    ],
                  ),
                ),
              )
            : Row(
                children: [
                  for (final item in presets)
                    Expanded(
                      child: GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          if (item.$2 == null) {
                            setState(() {
                              _allDay = !_allDay;
                              _allDayOverride = _allDay;
                              _drawer = _InlineDrawer.none;
                            });
                            if (_hasNlTokens) _refreshNl();
                          } else {
                            setState(() => _drawer = _InlineDrawer.none);
                            _setDuration(item.$2!);
                          }
                        },
                        child: AnimatedContainer(
                          duration: reduce
                              ? Duration.zero
                              : const Duration(milliseconds: 180),
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: (item.$2 == null && _allDay) ||
                                    (item.$2 != null &&
                                        !_allDay &&
                                        _durationMins == item.$2)
                                ? pal.bgPillActive
                                : Colors.transparent,
                            borderRadius: BorderRadius.circular(10),
                          ),
                          child: Text(
                            item.$1,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 12.5,
                              fontWeight: FontWeight.w600,
                              color: pal.textPrimary,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
      ),
    );
  }

  Widget _buildPrepRowAndDrawer(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    Color accent,
    bool open,
    Duration animDur,
  ) {
    final active = _prepMins > 0;
    final activeKind = active ? _prepKind.orDefaultPrep : PrepKind.none;
    final summaryText = active
        ? '${activeKind.labelFor(lang)} ${formatDurationShort(_prepMins)}'
        : PrepKind.none.labelFor(lang);

    void updatePrep(int mins, PrepKind kind, {bool haptic = true}) {
      if (haptic) {
        HapticFeedback.selectionClick();
      }
      setState(() {
        _manualPrepPicked = true;
        _prepMins = mins.clamp(0, maxPrepMins);
        _prepKind = _prepMins == 0 ? PrepKind.none : kind.orDefaultPrep;
        _hasPrepOverride = true;
        _prepOverride = _prepMins > 0 ? _prepMins : null;
        _prepKindOverride = _prepKind;
      });
      if (_hasNlTokens) _refreshNl();
    }

    return Container(
      decoration: BoxDecoration(
        color: pal.bgPill.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(14),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => _toggleDrawer(_InlineDrawer.prepPicker),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              child: Row(
                children: [
                  Icon(
                    active ? prepKindIcon(activeKind) : Icons.schedule_rounded,
                    size: 16,
                    color: active ? accent : pal.textSecondary,
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      txt.prepTime,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w500,
                        color: pal.textSecondary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    summaryText,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: active ? accent : pal.textMuted,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const SizedBox(width: 4),
                  Icon(
                    open
                        ? Icons.expand_less_rounded
                        : Icons.expand_more_rounded,
                    size: 16,
                    color: pal.textMuted,
                  ),
                ],
              ),
            ),
          ),
          AnimatedSize(
            duration: animDur,
            curve: kDay0CurveOut,
            alignment: Alignment.topCenter,
            child: !open
                ? const SizedBox.shrink()
                : Padding(
                    padding: const EdgeInsets.fromLTRB(12, 0, 12, 10),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Divider(
                          height: 1,
                          thickness: 1,
                          color: pal.border.withValues(alpha: 0.5),
                        ),
                        const SizedBox(height: 8),
                        SingleChildScrollView(
                          scrollDirection: Axis.horizontal,
                          physics: const BouncingScrollPhysics(),
                          child: Row(
                            children: [
                              for (final kind in PrepKind.values) ...[
                                GestureDetector(
                                  behavior: HitTestBehavior.opaque,
                                  onTap: () {
                                    if (kind == PrepKind.none) {
                                      updatePrep(0, PrepKind.none);
                                    } else {
                                      updatePrep(
                                        _prepMins > 0 ? _prepMins : 30,
                                        kind,
                                      );
                                    }
                                  },
                                  child: Container(
                                    margin: const EdgeInsets.only(right: 6),
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 10,
                                      vertical: 6,
                                    ),
                                    decoration: BoxDecoration(
                                      color: activeKind == kind
                                          ? accent.withValues(alpha: 0.16)
                                          : pal.bgElevated,
                                      borderRadius: BorderRadius.circular(999),
                                      border: Border.all(
                                        color: activeKind == kind
                                            ? accent.withValues(alpha: 0.55)
                                            : pal.border.withValues(alpha: 0.6),
                                        width: 0.9,
                                      ),
                                    ),
                                    child: Row(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        if (kind != PrepKind.none) ...[
                                          Icon(
                                            prepKindIcon(kind),
                                            size: 13.5,
                                            color: activeKind == kind
                                                ? accent
                                                : pal.textSecondary,
                                          ),
                                          const SizedBox(width: 4),
                                        ],
                                        Text(
                                          kind.labelFor(lang),
                                          style: TextStyle(
                                            fontSize: 11.5,
                                            fontWeight: FontWeight.w600,
                                            color: activeKind == kind
                                                ? pal.textPrimary
                                                : pal.textSecondary,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                        if (active) ...[
                          const SizedBox(height: 8),
                          Day0ElasticSlider(
                            key: const ValueKey('composer-prep-slider'),
                            min: 5,
                            max: 180,
                            step: 5,
                            value: _prepMins.clamp(5, 180).toDouble(),
                            pal: pal,
                            accentColor: accent,
                            tickCount: 5,
                            labelBuilder: (v) => formatDurationShort(v.round()),
                            showRestingValue: true,
                            semanticsLabel: txt.prepTime,
                            onChanged: (v) => updatePrep(
                              v.round(),
                              _prepKind.orDefaultPrep,
                              haptic: false,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
          ),
        ],
      ),
    );
  }

  Widget _buildColorGrid({
    required Day0Palette pal,
    required CalendarColor selected,
    required CardStyle cardStyle,
    required ValueChanged<CalendarColor> onPick,
  }) {
    final row1 = CalendarColor.values.sublist(0, 5);
    final row2 = CalendarColor.values.sublist(5, 10);

    Widget buildRow(List<CalendarColor> colors) {
      return Row(
        children: [
          for (final col in colors)
            Expanded(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () => onPick(col),
                child: SizedBox(
                  height: 36,
                  child: Center(
                    child: Builder(
                      builder: (_) {
                        final fill = pal.cardStyled(col, cardStyle).bar;
                        final isSel = selected == col;
                        final checkColor = _swatchCheckColor(col, fill);
                        return Container(
                          width: 28,
                          height: 28,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: fill,
                            shape: BoxShape.circle,
                            border: isSel
                                ? Border.all(
                                    color: pal.textPrimary.withValues(
                                      alpha: 0.32,
                                    ),
                                    width: 1.8,
                                  )
                                : null,
                          ),
                          child: isSel
                              ? Icon(
                                  Icons.check_rounded,
                                  size: 16,
                                  color: checkColor,
                                )
                              : null,
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: pal.bgPill.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(14),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          buildRow(row1),
          const SizedBox(height: 6),
          buildRow(row2),
        ],
      ),
    );
  }

  Widget _buildRecurrenceTriggerRow(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    Color accent,
  ) {
    final active = _recurrence.isRecurring;
    final summary = formatRecurrenceSummary(
      recurrence: _recurrence,
      startDate: _date,
      rule: _recurrenceRule,
      lang: lang,
    );
    return GestureDetector(
      key: const ValueKey('composer-rec-row'),
      behavior: HitTestBehavior.opaque,
      onTap: _openRecurrenceSubpage,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
        decoration: BoxDecoration(
          color: pal.bgPill.withValues(alpha: 0.72),
          borderRadius: BorderRadius.circular(14),
        ),
        child: Row(
          children: [
            Icon(
              Icons.repeat_rounded,
              size: 16,
              color: active ? accent : pal.textSecondary,
            ),
            const SizedBox(width: 8),
            Text(
              txt.repeat,
              style: TextStyle(
                fontSize: 13,
                fontWeight: FontWeight.w500,
                color: pal.textSecondary,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                summary,
                textAlign: TextAlign.end,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 12.5,
                  fontWeight: FontWeight.w600,
                  color: active ? accent : pal.textMuted,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
            ),
            const SizedBox(width: 4),
            Icon(Icons.chevron_right_rounded, size: 17, color: pal.textMuted),
          ],
        ),
      ),
    );
  }

  Widget _buildResetExceptionRow(Day0Palette pal, UiText txt) {
    return GestureDetector(
      key: const ValueKey('composer-reset-exception-row'),
      behavior: HitTestBehavior.opaque,
      onTap: _resetEditingException,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
        decoration: BoxDecoration(
          color: pal.bgPill.withValues(alpha: 0.72),
          borderRadius: BorderRadius.circular(14),
        ),
        child: Row(
          children: [
            Icon(Icons.restore_rounded, size: 16, color: pal.accent),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                txt.resetRecurringException,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w600,
                  color: pal.accent,
                ),
              ),
            ),
            const SizedBox(width: 4),
            Icon(Icons.chevron_right_rounded, size: 17, color: pal.textMuted),
          ],
        ),
      ),
    );
  }

  // ───────────────────────── 内嵌重复规则子页（单一底卡内零嵌套弹窗） ─────────────────────────

  Widget _buildRecurrenceSubpage(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    bool reduce,
  ) {
    final accent = pal.card(_color).bar;
    final dividerColor = pal.border.withValues(alpha: pal.dark ? 0.65 : 0.7);
    final animDur = reduce ? Duration.zero : kDay0DurationControl;
    final customRule = _buildCustomDraftRule(includeExistingExdates: false);
    final liveSummary = formatRecurrenceSummary(
      recurrence: _customFreq,
      startDate: _date,
      rule: customRule,
      lang: lang,
    );

    final presets = <(String, String, bool, VoidCallback)>[
      (
        'none',
        Recurrence.none.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.none),
        () => _applyQuickRecurrencePreset(Recurrence.none),
      ),
      (
        'daily',
        Recurrence.daily.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.daily),
        () => _applyQuickRecurrencePreset(Recurrence.daily),
      ),
      (
        'weekdays',
        Recurrence.weekdays.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.weekdays),
        () => _applyQuickRecurrencePreset(Recurrence.weekdays),
      ),
      (
        'weekly',
        Recurrence.weekly.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.weekly),
        () => _applyQuickRecurrencePreset(Recurrence.weekly),
      ),
      (
        'biweekly',
        txt.repeatEveryTwoWeeks,
        !_customRecExpanded && _isPresetBiweekly,
        () => _applyQuickRecurrencePreset(Recurrence.weekly, interval: 2),
      ),
      (
        'monthly',
        Recurrence.monthly.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.monthly),
        () => _applyQuickRecurrencePreset(Recurrence.monthly),
      ),
      (
        'yearly',
        Recurrence.yearly.labelFor(lang),
        !_customRecExpanded && _isSimplePreset(Recurrence.yearly),
        () => _applyQuickRecurrencePreset(Recurrence.yearly),
      ),
    ];

    return Column(
      key: const ValueKey('composer-page-recurrence'),
      mainAxisSize: MainAxisSize.min,
      children: [
        // 顶部返回栏
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 12, 18, 10),
          child: Row(
            children: [
              GestureDetector(
                key: const ValueKey('composer-rec-back'),
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  setState(() => _recurrenceSubpageOpen = false);
                },
                child: Container(
                  width: 34,
                  height: 34,
                  decoration: BoxDecoration(
                    color: pal.bgPill,
                    shape: BoxShape.circle,
                  ),
                  child: Icon(
                    Icons.chevron_left_rounded,
                    size: 21,
                    color: pal.textPrimary,
                  ),
                ),
              ),
              Expanded(
                child: Center(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    child: Text(
                      txt.repeat,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 16,
                        fontWeight: FontWeight.w700,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                ),
              ),
              if (_customRecExpanded)
                GestureDetector(
                  key: const ValueKey('composer-rec-done'),
                  behavior: HitTestBehavior.opaque,
                  onTap: _commitCustomRecurrence,
                  child: Container(
                    height: 34,
                    padding: const EdgeInsets.symmetric(horizontal: 13),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: pal.todayBadgeBg,
                      borderRadius: BorderRadius.circular(999),
                    ),
                    child: Text(
                      txt.repeatDone,
                      maxLines: 1,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w600,
                        color: pal.todayBadgeFg,
                      ),
                    ),
                  ),
                )
              else
                const SizedBox(width: 34),
            ],
          ),
        ),
        Divider(
          height: 1,
          thickness: 1,
          color: pal.border.withValues(alpha: 0.45),
        ),
        Flexible(
          child: SingleChildScrollView(
            physics: const BouncingScrollPhysics(),
            padding: const EdgeInsets.fromLTRB(18, 12, 18, 20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                // 快捷预设分组卡
                Container(
                  decoration: BoxDecoration(
                    color: pal.bgPill.withValues(alpha: 0.72),
                    borderRadius: BorderRadius.circular(14),
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (var i = 0; i < presets.length; i++) ...[
                        if (i > 0)
                          Divider(
                            height: 0.6,
                            thickness: 0.6,
                            indent: 14,
                            endIndent: 14,
                            color: dividerColor,
                          ),
                        _buildRecPresetRow(
                          key: ValueKey('composer-rec-preset-${presets[i].$1}'),
                          label: presets[i].$2,
                          selected: presets[i].$3,
                          accent: accent,
                          pal: pal,
                          onTap: presets[i].$4,
                        ),
                      ],
                      Divider(
                        height: 0.6,
                        thickness: 0.6,
                        indent: 14,
                        endIndent: 14,
                        color: dividerColor,
                      ),
                      GestureDetector(
                        key: const ValueKey('composer-rec-preset-custom'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          setState(() {
                            _customRecExpanded = !_customRecExpanded;
                            if (_customRecExpanded && _customByWeekdays == 0) {
                              _customByWeekdays = 1 << (_date.weekday - 1);
                            }
                          });
                        },
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(minHeight: 42),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 14,
                              vertical: 10,
                            ),
                            child: Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    txt.repeatCustom,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 13.5,
                                      fontWeight: _customRecExpanded
                                          ? FontWeight.w600
                                          : FontWeight.w500,
                                      color: _customRecExpanded
                                          ? accent
                                          : pal.textPrimary,
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 8),
                                Icon(
                                  _customRecExpanded
                                      ? Icons.expand_less_rounded
                                      : Icons.expand_more_rounded,
                                  size: 18,
                                  color: _customRecExpanded
                                      ? accent
                                      : pal.textMuted,
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                // 内联自定义规则卡片
                AnimatedSize(
                  duration: animDur,
                  curve: kDay0CurveOut,
                  alignment: Alignment.topCenter,
                  child: _customRecExpanded
                      ? Padding(
                          padding: const EdgeInsets.only(top: 12),
                          child: _buildCustomRecurrenceCard(
                            pal: pal,
                            txt: txt,
                            lang: lang,
                            accent: accent,
                            dividerColor: dividerColor,
                            liveSummary: liveSummary,
                          ),
                        )
                      : const SizedBox.shrink(),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildRecPresetRow({
    required Key key,
    required String label,
    required bool selected,
    required Color accent,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 42),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 13.5,
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                    color: selected ? accent : pal.textPrimary,
                  ),
                ),
              ),
              if (selected)
                Icon(Icons.check_rounded, size: 17, color: accent),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildCustomRecurrenceCard({
    required Day0Palette pal,
    required UiText txt,
    required AppLang lang,
    required Color accent,
    required Color dividerColor,
    required String liveSummary,
  }) {
    final freqValues = const [
      Recurrence.daily,
      Recurrence.weekly,
      Recurrence.monthly,
      Recurrence.yearly,
    ];
    final freqIdx = freqValues.indexOf(_customFreq).clamp(0, 3);
    final wdLabels = lang == AppLang.zh
        ? const ['一', '二', '三', '四', '五', '六', '日']
        : const ['月', '火', '水', '木', '金', '土', '日'];
    final activeMask = _customByWeekdays != 0
        ? (_customByWeekdays & 0x7F)
        : (1 << (_date.weekday - 1));
    final occ = weekdayOccurrenceInMonth(_date);
    final defaultNth = occ.isLast ? -1 : occ.nth.clamp(1, 4);
    final nthChoice = _customMonthlyMode.isNthWeekday
        ? _customMonthlyMode.nth
        : defaultNth;
    final wdChoice = _customMonthlyMode.isNthWeekday
        ? _customMonthlyMode.weekday
        : (_date.weekday - 1);

    final endIdx = switch (_customEndKind) {
      RecurrenceEndKind.never => 0,
      RecurrenceEndKind.until => 1,
      RecurrenceEndKind.count => 2,
    };

    Widget stepperBtn({
      required Key key,
      required IconData icon,
      required bool enabled,
      required VoidCallback onTap,
    }) {
      return GestureDetector(
        key: key,
        behavior: HitTestBehavior.opaque,
        onTap: enabled ? onTap : null,
        child: Container(
          width: 32,
          height: 30,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: pal.bgElevated,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: pal.border.withValues(alpha: 0.7)),
          ),
          child: Icon(
            icon,
            size: 16,
            color: enabled
                ? pal.textPrimary
                : pal.textMuted.withValues(alpha: 0.4),
          ),
        ),
      );
    }

    return Container(
      key: const ValueKey('composer-rec-custom-card'),
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: pal.bgPill.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(14),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          // 1. 频率四段胶囊：天 | 周 | 月 | 年
          SlidingSegmentedPill(
            key: const ValueKey('composer-rec-freq'),
            labels: [
              txt.repeatUnitDay,
              txt.repeatUnitWeek,
              txt.repeatUnitMonth,
              txt.repeatUnitYear,
            ],
            selectedIndex: freqIdx,
            pal: pal,
            height: 34,
            fontSize: 12.5,
            trackColor: pal.bgSidebar,
            onSelected: (idx) {
              setState(() {
                _customFreq = freqValues[idx];
                if (_customFreq == Recurrence.weekly &&
                    _customByWeekdays == 0) {
                  _customByWeekdays = 1 << (_date.weekday - 1);
                }
              });
            },
          ),
          const SizedBox(height: 12),
          // 2. 间隔步进器（1..=99，等宽数字）
          Row(
            children: [
              Expanded(
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (lang == AppLang.zh) ...[
                      Text(
                        txt.repeatEveryPrefix,
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w500,
                          color: pal.textSecondary,
                        ),
                      ),
                      const SizedBox(width: 6),
                    ],
                    Container(
                      constraints: const BoxConstraints(minWidth: 32),
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 4,
                      ),
                      alignment: Alignment.center,
                      decoration: BoxDecoration(
                        color: pal.bgElevated,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(
                          color: pal.border.withValues(alpha: 0.7),
                        ),
                      ),
                      child: Text(
                        '$_customInterval',
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w700,
                          color: pal.textPrimary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                    const SizedBox(width: 6),
                    Flexible(
                      child: Text(
                        txt.repeatIntervalUnit(_customFreq),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w500,
                          color: pal.textSecondary,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              stepperBtn(
                key: const ValueKey('composer-rec-interval-dec'),
                icon: Icons.remove_rounded,
                enabled: _customInterval > 1,
                onTap: () {
                  HapticFeedback.selectionClick();
                  setState(
                    () => _customInterval = (_customInterval - 1).clamp(1, 99),
                  );
                },
              ),
              const SizedBox(width: 6),
              stepperBtn(
                key: const ValueKey('composer-rec-interval-inc'),
                icon: Icons.add_rounded,
                enabled: _customInterval < 99,
                onTap: () {
                  HapticFeedback.selectionClick();
                  setState(
                    () => _customInterval = (_customInterval + 1).clamp(1, 99),
                  );
                },
              ),
            ],
          ),
          // 3. 每周 7 枚圆形星期按钮（至少保留 1 项）
          if (_customFreq == Recurrence.weekly) ...[
            const SizedBox(height: 12),
            Row(
              children: [
                for (var i = 0; i < 7; i++)
                  Expanded(
                    child: Center(
                      child: GestureDetector(
                        key: ValueKey('composer-rec-wd-$i'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          final bit = 1 << i;
                          final nextMask = activeMask ^ bit;
                          if (nextMask == 0) {
                            HapticFeedback.lightImpact();
                            return;
                          }
                          HapticFeedback.selectionClick();
                          setState(() => _customByWeekdays = nextMask);
                        },
                        child: AnimatedContainer(
                          duration: const Duration(milliseconds: 140),
                          width: 32,
                          height: 32,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: (activeMask & (1 << i)) != 0
                                ? accent
                                : pal.bgElevated,
                            shape: BoxShape.circle,
                            border: Border.all(
                              color: (activeMask & (1 << i)) != 0
                                  ? accent
                                  : pal.border.withValues(alpha: 0.7),
                              width: 0.9,
                            ),
                          ),
                          child: Padding(
                            padding: const EdgeInsets.all(2),
                            child: FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Text(
                                wdLabels[i],
                                maxLines: 1,
                                style: TextStyle(
                                  fontSize: 12,
                                  fontWeight: FontWeight.w600,
                                  color: (activeMask & (1 << i)) != 0
                                      ? _swatchCheckColor(_color, accent)
                                      : pal.textSecondary,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ],
          // 4. 每月二选一（每月 d 日 vs 每月第 nth 个周 w / 最后一个周 w）
          if (_customFreq == Recurrence.monthly) ...[
            const SizedBox(height: 12),
            Container(
              decoration: BoxDecoration(
                color: pal.bgElevated,
                borderRadius: BorderRadius.circular(11),
                border: Border.all(color: pal.border.withValues(alpha: 0.65)),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _buildMonthlyRadioRow(
                    key: const ValueKey('composer-rec-monthly-dom'),
                    label: txt.repeatMonthlyOnDay(_date.day),
                    selected: _customMonthlyMode.isDefault,
                    accent: accent,
                    pal: pal,
                    onTap: () {
                      HapticFeedback.selectionClick();
                      setState(
                        () => _customMonthlyMode =
                            const MonthlyRuleMode.dayOfMonth(),
                      );
                    },
                  ),
                  Divider(
                    height: 0.6,
                    thickness: 0.6,
                    indent: 12,
                    endIndent: 12,
                    color: dividerColor,
                  ),
                  _buildMonthlyRadioRow(
                    key: const ValueKey('composer-rec-monthly-nth'),
                    label: txt.repeatMonthlyNthWeekday(nthChoice, wdChoice),
                    selected: _customMonthlyMode.isNthWeekday,
                    accent: accent,
                    pal: pal,
                    onTap: () {
                      HapticFeedback.selectionClick();
                      setState(
                        () => _customMonthlyMode = MonthlyRuleMode.nthWeekday(
                          nth: nthChoice,
                          weekday: wdChoice,
                        ),
                      );
                    },
                  ),
                ],
              ),
            ),
          ],
          const SizedBox(height: 12),
          Divider(height: 0.6, thickness: 0.6, color: dividerColor),
          const SizedBox(height: 12),
          // 5. 结束条件：永不 | 日期 | 次数
          SlidingSegmentedPill(
            key: const ValueKey('composer-rec-end-seg'),
            labels: [
              txt.repeatEndNever,
              txt.repeatEndDate,
              txt.repeatEndCount,
            ],
            selectedIndex: endIdx,
            pal: pal,
            height: 34,
            fontSize: 12.5,
            trackColor: pal.bgSidebar,
            onSelected: (idx) {
              setState(() {
                _customEndKind = switch (idx) {
                  1 => RecurrenceEndKind.until,
                  2 => RecurrenceEndKind.count,
                  _ => RecurrenceEndKind.never,
                };
                if (_customEndKind == RecurrenceEndKind.until &&
                    _customUntilDate.isBefore(_date)) {
                  _customUntilDate = _addMonthsClamped(_date, 1);
                }
              });
            },
          ),
          if (_customEndKind == RecurrenceEndKind.until) ...[
            const SizedBox(height: 10),
            Row(
              children: [
                Expanded(
                  child: Text(
                    '${_customUntilDate.year}/${_customUntilDate.month}/${_customUntilDate.day}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w700,
                      color: pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                stepperBtn(
                  key: const ValueKey('composer-rec-until-dec'),
                  icon: Icons.remove_rounded,
                  enabled: _customUntilDate.isAfter(_date),
                  onTap: () {
                    HapticFeedback.selectionClick();
                    final next = _addDays(_customUntilDate, -1);
                    setState(
                      () => _customUntilDate = next.isBefore(_date)
                          ? _date
                          : next,
                    );
                  },
                ),
                const SizedBox(width: 6),
                stepperBtn(
                  key: const ValueKey('composer-rec-until-inc'),
                  icon: Icons.add_rounded,
                  enabled: true,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(
                      () => _customUntilDate = _addDays(_customUntilDate, 1),
                    );
                  },
                ),
              ],
            ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                _untilQuickPill(
                  label: txt.repeatQuickWeek,
                  pal: pal,
                  onTap: () => setState(
                    () => _customUntilDate = _addDays(_date, 7),
                  ),
                ),
                _untilQuickPill(
                  label: txt.repeatQuickMonth,
                  pal: pal,
                  onTap: () => setState(
                    () => _customUntilDate = _addMonthsClamped(_date, 1),
                  ),
                ),
                _untilQuickPill(
                  label: txt.repeatQuickThreeMonths,
                  pal: pal,
                  onTap: () => setState(
                    () => _customUntilDate = _addMonthsClamped(_date, 3),
                  ),
                ),
                _untilQuickPill(
                  label: txt.repeatQuickYear,
                  pal: pal,
                  onTap: () => setState(
                    () => _customUntilDate = _addMonthsClamped(_date, 12),
                  ),
                ),
              ],
            ),
          ] else if (_customEndKind == RecurrenceEndKind.count) ...[
            const SizedBox(height: 10),
            Row(
              children: [
                Expanded(
                  child: Text(
                    txt.repeatTimesUnit(_customCount),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w700,
                      color: pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                stepperBtn(
                  key: const ValueKey('composer-rec-count-dec'),
                  icon: Icons.remove_rounded,
                  enabled: _customCount > 1,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(
                      () => _customCount = (_customCount - 1).clamp(1, 999),
                    );
                  },
                ),
                const SizedBox(width: 6),
                stepperBtn(
                  key: const ValueKey('composer-rec-count-inc'),
                  icon: Icons.add_rounded,
                  enabled: _customCount < 999,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(
                      () => _customCount = (_customCount + 1).clamp(1, 999),
                    );
                  },
                ),
              ],
            ),
          ],
          const SizedBox(height: 12),
          // 6. 单行实时摘要（零中点、零说明段落）
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
            decoration: BoxDecoration(
              color: pal.bgElevated,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: pal.border.withValues(alpha: 0.65)),
            ),
            child: Row(
              children: [
                Icon(Icons.repeat_rounded, size: 14, color: accent),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(
                    liveSummary,
                    key: const ValueKey('composer-rec-live-summary'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildMonthlyRadioRow({
    required Key key,
    required String label,
    required bool selected,
    required Color accent,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 40),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
          child: Row(
            children: [
              Icon(
                selected
                    ? Icons.radio_button_checked_rounded
                    : Icons.radio_button_unchecked_rounded,
                size: 16,
                color: selected ? accent : pal.textMuted,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                    color: selected ? pal.textPrimary : pal.textSecondary,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _untilQuickPill({
    required String label,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        onTap();
      },
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(color: pal.border.withValues(alpha: 0.7)),
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11.5,
            fontWeight: FontWeight.w600,
            color: pal.textSecondary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
    );
  }

  Widget _buildOptionsStrip(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    AppPrefs prefs,
    Color accent,
  ) {
    return Wrap(
      spacing: 6,
      runSpacing: 6,
      children: [
        _optionToggleChip(
          label: txt.secondary,
          active: _secondary,
          accent: pal.todayBadgeBg,
          pal: pal,
          onTap: () {
            HapticFeedback.selectionClick();
            setState(() => _secondary = !_secondary);
          },
        ),
        _optionToggleChip(
          label: txt.striped,
          icon: Icons.texture_rounded,
          active: _striped,
          accent: accent,
          pal: pal,
          onTap: () {
            HapticFeedback.selectionClick();
            setState(() => _striped = !_striped);
          },
        ),
        if (prefs.cardStyle == CardStyle.mixed)
          _optionToggleChip(
            label: txt.solidAccent,
            icon: Icons.format_color_fill_rounded,
            active: _solidAccent,
            accent: accent,
            pal: pal,
            onTap: () {
              HapticFeedback.selectionClick();
              setState(() => _solidAccent = !_solidAccent);
            },
          ),
      ],
    );
  }

  Widget _optionToggleChip({
    required String label,
    IconData? icon,
    required bool active,
    required Color accent,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 7),
        decoration: BoxDecoration(
          color: active ? accent.withValues(alpha: 0.16) : pal.bgPill,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: active ? accent.withValues(alpha: 0.5) : Colors.transparent,
            width: 0.9,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (icon != null) ...[
              Icon(
                icon,
                size: 13,
                color: active ? accent : pal.textSecondary,
              ),
              const SizedBox(width: 4),
            ],
            Text(
              label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: active ? accent : pal.textSecondary,
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildNotesBox(Day0Palette pal, UiText txt) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
      decoration: BoxDecoration(
        color: pal.bgPill.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(14),
      ),
      child: TextField(
        controller: _notesCtrl,
        focusNode: _notesFocus,
        maxLines: 3,
        minLines: 1,
        style: TextStyle(fontSize: 13.5, color: pal.textPrimary),
        decoration: InputDecoration(
          hintText: txt.notesPlaceholder,
          hintStyle: TextStyle(fontSize: 13.5, color: pal.textMuted),
          border: InputBorder.none,
          isDense: true,
          contentPadding: EdgeInsets.zero,
        ),
      ),
    );
  }

  // ───────────────────────── 待办模式主体 ─────────────────────────

  Widget _buildTodoBody(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    bool reduce,
  ) {
    final accent = pal.card(_color).bar;
    final today = widget.controller.today;
    final tomorrow = _addDays(today, 1);
    final thisWeekOffset = today.weekday >= DateTime.saturday
        ? 7
        : (DateTime.sunday - today.weekday);
    final thisWeekEnd = _addDays(today, thisWeekOffset);

    final prioLabels = lang == AppLang.zh
        ? const ['普通', '重要', '紧急']
        : const ['通常', '重要', '緊急'];
    final dueChips = <(String, DateTime?)>[
      (txt.today, today),
      (lang == AppLang.zh ? '明天' : '明日', tomorrow),
      (lang == AppLang.zh ? '本周' : '今週', thisWeekEnd),
      (lang == AppLang.zh ? '无日期' : '日付なし', null),
    ];

    bool isDueSelected(DateTime? target) {
      if (target == null) return _todoDueDate == null;
      return _todoDueDate != null && dateOnly(_todoDueDate!) == target;
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        // 1. 待办实时 NL 解析胶囊（截止日、可选排期时段、优先级、地点）
        AnimatedSize(
          duration: reduce ? Duration.zero : kDay0DurationControl,
          curve: kDay0CurveOut,
          alignment: Alignment.topCenter,
          child: _hasNlTokens
              ? _buildTodoNlLivePanel(pal, txt, lang, prioLabels)
              : const SizedBox.shrink(),
        ),
        const SizedBox(height: 16),
        // 3. 优先级三段滑动胶囊
        SlidingSegmentedPill(
          labels: prioLabels,
          selectedIndex: _todoPriority.clamp(0, 2),
          onSelected: (i) {
            setState(() {
              _todoPriority = i;
              _manualPriorityPicked = true;
            });
          },
          pal: pal,
          height: 36,
          fontSize: 12.5,
        ),
        const SizedBox(height: 12),
        // 4. 快捷截止日期胶囊（今天 / 明天 / 本周 / 无日期，全 DST 安全）
        Row(
          children: [
            for (var i = 0; i < dueChips.length; i++) ...[
              if (i > 0) const SizedBox(width: 6),
              Expanded(
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(() {
                      _todoDueDate = dueChips[i].$2;
                      _manualDuePicked = true;
                    });
                  },
                  child: Container(
                    height: 34,
                    alignment: Alignment.center,
                    padding: const EdgeInsets.symmetric(horizontal: 4),
                    decoration: BoxDecoration(
                      color: isDueSelected(dueChips[i].$2)
                          ? pal.textPrimary
                          : pal.bgPill,
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Text(
                      dueChips[i].$1,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w600,
                        color: isDueSelected(dueChips[i].$2)
                            ? pal.bgWindow
                            : pal.textSecondary,
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ],
        ),
        if (_todoDueDate != null &&
            !dueChips.any((c) => isDueSelected(c.$2))) ...[
          const SizedBox(height: 8),
          _semanticMetaChip(
            icon: Icons.event_rounded,
            label: txt.fullDayPill(_todoDueDate!),
            pal: pal,
            accent: accent,
          ),
        ],
        const SizedBox(height: 12),
        // 5. 2×5 十色色板
        _buildColorGrid(
          pal: pal,
          selected: _color,
          cardStyle: widget.controller.prefs.cardStyle,
          onPick: (col) {
            HapticFeedback.selectionClick();
            setState(() {
              _color = col;
              _manualColorPicked = true;
            });
            if (_hasNlTokens) _refreshNl();
          },
        ),
        const SizedBox(height: 10),
        // 6. 备注
        _buildNotesBox(pal, txt),
      ],
    );
  }

  Widget _buildTodoNlLivePanel(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
    List<String> prioLabels,
  ) {
    final spec = _nlSpec!;
    final noDateLbl = lang == AppLang.zh ? '无日期' : '日付なし';
    final hasSlot = spec.time != null;
    final slotLabel = hasSlot
        ? (_nlCands.isNotEmpty
              ? '${formatMinutes(_nlCands.first.startMin)}–${formatMinutes(_nlCands.first.endMin)}'
              : spec.timeDisplay(lang))
        : null;

    return Container(
      margin: const EdgeInsets.only(top: 12),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: pal.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          _buildDottedTokensWrap(spec.tokens, pal),
          const SizedBox(height: 8),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              if (spec.noDate)
                _semanticMetaChip(
                  icon: Icons.event_busy_rounded,
                  label: noDateLbl,
                  pal: pal,
                )
              else if (spec.date != null)
                _semanticMetaChip(
                  icon: Icons.event_rounded,
                  label: txt.compactDayHeader(spec.date!),
                  pal: pal,
                ),
              if (slotLabel != null)
                _semanticMetaChip(
                  icon: Icons.schedule_rounded,
                  label: slotLabel,
                  pal: pal,
                  accent: pal.card(_color).bar,
                ),
              if (spec.priority != null)
                _semanticMetaChip(
                  icon: Icons.flag_rounded,
                  label: prioLabels[spec.priority!.clamp(0, 2)],
                  pal: pal,
                  accent: spec.priority! >= 2
                      ? pal.nowRed
                      : (spec.priority == 1
                            ? pal.card(CalendarColor.amber).bar
                            : null),
                ),
              if (spec.location != null && spec.location!.trim().isNotEmpty)
                _semanticMetaChip(
                  icon: Icons.place_outlined,
                  label: spec.location!.trim(),
                  pal: pal,
                ),
            ],
          ),
        ],
      ),
    );
  }

  // ───────────────────────── 日程模式 NL 实时面板 ─────────────────────────

  Widget _buildEventNlLivePanel(
    Day0Palette pal,
    UiText txt,
    AppLang lang,
  ) {
    final spec = _nlSpec!;
    final days = _heatmapDays();
    final exactPerfect =
        _manualTimeEdited ||
        (spec.allDay && !spec.daySoft) ||
        (spec.isExactSingle &&
            _nlCands.length == 1 &&
            _nlCands.first.tier == CandidateTier.perfect);

    return Container(
      margin: const EdgeInsets.only(top: 12),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: pal.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          // 虚线下划线词条
          _buildDottedTokensWrap(spec.tokens, pal),
          const SizedBox(height: 8),
          // 硬 ● ↔ 软 ◎ 约束切换 + 地点/重复/全天词条（自动换行杜绝 360px 溢出）
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              if (spec.date != null)
                _softToggleChip(
                  label: txt.compactDayHeader(spec.date!),
                  soft: spec.daySoft,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    _daySoftOverride = !spec.daySoft;
                    _refreshNl();
                  },
                ),
              if (spec.allDay)
                _semanticMetaChip(
                  icon: Icons.wb_sunny_outlined,
                  label: txt.allDay,
                  pal: pal,
                )
              else if (spec.time != null)
                _softToggleChip(
                  label: spec.timeDisplay(lang),
                  soft: spec.timeSoft,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    _timeSoftOverride = !spec.timeSoft;
                    _refreshNl();
                  },
                ),
              if (spec.location != null && spec.location!.trim().isNotEmpty)
                _semanticMetaChip(
                  icon: Icons.place_outlined,
                  label: spec.location!.trim(),
                  pal: pal,
                ),
              if (spec.recurrence.isRecurring)
                _semanticMetaChip(
                  icon: Icons.repeat_rounded,
                  label: formatRecurrenceSummary(
                    recurrence: spec.recurrence,
                    startDate: spec.date ?? _date,
                    rule: spec.recurrenceRule,
                    lang: lang,
                  ),
                  pal: pal,
                ),
            ],
          ),
          if (!spec.allDay) ...[
            const SizedBox(height: 8),
            Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                _bufferChip(
                  icon: spec.prepMins != null
                      ? prepKindIcon(spec.prepKind.orDefaultPrep)
                      : null,
                  label: spec.prepMins != null
                      ? '${spec.prepKind.orDefaultPrep.labelFor(lang)} ${formatDurationShort(spec.prepMins!)}'
                      : txt.addPrepChip,
                  active: spec.prepMins != null,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    final nextMins = spec.prepMins == null ? 30 : null;
                    _manualPrepPicked = true;
                    _hasPrepOverride = true;
                    _prepOverride = nextMins;
                    _prepKindOverride = nextMins == null
                        ? PrepKind.none
                        : _prepKind.orDefaultPrep;
                    _prepMins = nextMins ?? 0;
                    _prepKind = _prepKindOverride!;
                    _refreshNl();
                  },
                ),
                _bufferChip(
                  label: spec.followupMins != null
                      ? '${txt.followupRow} ${formatDurationShort(spec.followupMins!)}'
                      : txt.addFollowupChip,
                  active: spec.followupMins != null,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    _hasFollowupOverride = true;
                    _followupOverride = spec.followupMins == null ? 30 : null;
                    _refreshNl();
                  },
                ),
              ],
            ),
          ],
          const SizedBox(height: 10),
          // 左 5 日微型热力缩略图 + 右高对比单主按钮 CTA
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SizedBox(
                  height: 50,
                  child: CustomPaint(
                    painter: _MiniHeatmapPainter(
                      days: days,
                      controller: widget.controller,
                      candidates: _nlCands,
                      pal: pal,
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 10),
              FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor:
                      (_nlCands.isNotEmpty || spec.allDay || _manualTimeEdited)
                      ? pal.textPrimary
                      : pal.bgPill,
                  foregroundColor:
                      (_nlCands.isNotEmpty || spec.allDay || _manualTimeEdited)
                      ? pal.bgWindow
                      : pal.textMuted,
                  shape: const StadiumBorder(),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 13,
                    vertical: 10,
                  ),
                ),
                onPressed:
                    (_nlCands.isEmpty && !spec.allDay && !_manualTimeEdited)
                    ? null
                    : _submit,
                child: Text(
                  exactPerfect
                      ? txt.createNow
                      : txt.showTimes(_nlCands.length),
                  style: const TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    fontFeatures: [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildDottedTokensWrap(List<NlToken> tokens, Day0Palette pal) {
    return Wrap(
      spacing: 8,
      runSpacing: 6,
      children: [
        for (final tok in tokens)
          CustomPaint(
            painter: _DottedUnderlinePainter(
              color: pal.textMuted.withValues(alpha: 0.72),
            ),
            child: Padding(
              padding: const EdgeInsets.only(bottom: 3),
              child: Text(
                tok.text,
                style: TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w600,
                  color: pal.textSecondary,
                ),
              ),
            ),
          ),
      ],
    );
  }

  Widget _semanticMetaChip({
    required IconData icon,
    required String label,
    required Day0Palette pal,
    Color? accent,
  }) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
      decoration: BoxDecoration(
        color: accent != null ? accent.withValues(alpha: 0.14) : pal.bgElevated,
        borderRadius: BorderRadius.circular(999),
        border: Border.all(
          color: accent != null ? accent.withValues(alpha: 0.4) : pal.border,
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 12.5, color: accent ?? pal.textSecondary),
          const SizedBox(width: 4),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 150),
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: FontWeight.w600,
                color: accent ?? pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _softToggleChip({
    required String label,
    required bool soft,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(color: pal.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            const SizedBox(width: 6),
            SizedBox(
              width: 14,
              height: 14,
              child: CustomPaint(
                painter: _ConstraintDotPainter(
                  soft: soft,
                  color: pal.textPrimary,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _bufferChip({
    IconData? icon,
    required String label,
    required bool active,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    final fg = active
        ? (pal.dark ? const Color(0xFF86EFAC) : const Color(0xFF0B3B23))
        : pal.textSecondary;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: active
              ? const Color(0xFF38D27E).withValues(alpha: 0.22)
              : pal.bgPill,
          borderRadius: BorderRadius.circular(999),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (icon != null) ...[
              Icon(icon, size: 12.5, color: fg),
              const SizedBox(width: 4),
            ],
            Text(
              label,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: FontWeight.w600,
                color: fg,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _DottedUnderlinePainter extends CustomPainter {
  final Color color;
  const _DottedUnderlinePainter({required this.color});

  @override
  void paint(Canvas canvas, Size size) {
    final y = size.height - 0.8;
    final paint = Paint()
      ..color = color
      ..strokeWidth = 1.4
      ..strokeCap = StrokeCap.round;
    const step = 4.2;
    for (double x = 1.0; x < size.width - 0.5; x += step) {
      canvas.drawLine(Offset(x, y), Offset(math.min(x + 1.2, size.width), y), paint);
    }
  }

  @override
  bool shouldRepaint(covariant _DottedUnderlinePainter old) => old.color != color;
}

class _MechanicalRulerPainter extends CustomPainter {
  final int durationMins;
  final Color tickColor;
  final Color mutedColor;
  final Color needleColor;

  _MechanicalRulerPainter({
    required this.durationMins,
    required this.tickColor,
    required this.mutedColor,
    required this.needleColor,
  });

  @override
  void paint(Canvas canvas, Size size) {
    const windowMins = 180.0;
    final minM = math.max(0.0, durationMins - 90.0);
    final maxM = minM + windowMins;
    const padX = 10.0;
    final usableW = math.max(size.width - padX * 2, 40.0);
    const tickTop = 17.0;
    final tickBottom = size.height - 10.0;

    String markLabel(int m) {
      if (m == 30) return '30';
      if (m % 60 == 0) return '${m ~/ 60}h';
      final hrs = m / 60.0;
      return '${hrs.toStringAsFixed(1)}h';
    }

    for (var m = (minM / 5).ceil() * 5; m <= maxM; m += 5) {
      final ratio = (m - minM) / windowMins;
      final x = padX + ratio * usableW;
      final isMajor = m % 30 == 0 && m > 0;
      final isSelected = m == durationMins;
      final passed = m <= durationMins;

      final paint = Paint()
        ..color = isSelected
            ? needleColor
            : passed
            ? tickColor.withValues(alpha: isMajor ? 0.92 : 0.72)
            : mutedColor.withValues(alpha: isMajor ? 0.55 : 0.32)
        ..strokeWidth = isSelected ? 2.0 : (isMajor ? 1.55 : 1.1)
        ..strokeCap = StrokeCap.round;

      final t0 = isMajor ? tickTop - 2.0 : tickTop + 2.0;
      final t1 = isMajor ? tickBottom + 1.0 : tickBottom - 2.0;
      canvas.drawLine(Offset(x, t0), Offset(x, t1), paint);

      if (isMajor) {
        final tp = TextPainter(
          text: TextSpan(
            text: markLabel(m),
            style: TextStyle(
              fontSize: 9.5,
              fontWeight: isSelected ? FontWeight.w700 : FontWeight.w600,
              color: isSelected
                  ? needleColor
                  : passed
                  ? tickColor.withValues(alpha: 0.85)
                  : mutedColor.withValues(alpha: 0.65),
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          textDirection: TextDirection.ltr,
        )..layout();
        tp.paint(canvas, Offset(x - tp.width / 2, 2.0));
        tp.dispose();
      }
    }

    final nx =
        padX + ((durationMins - minM) / windowMins).clamp(0.0, 1.0) * usableW;
    final tri = Path()
      ..moveTo(nx, size.height - 8.0)
      ..lineTo(nx - 3.6, size.height - 2.5)
      ..lineTo(nx + 3.6, size.height - 2.5)
      ..close();
    canvas.drawPath(tri, Paint()..color = needleColor);
  }

  @override
  bool shouldRepaint(covariant _MechanicalRulerPainter old) =>
      old.durationMins != durationMins;
}

class _ConstraintDotPainter extends CustomPainter {
  final bool soft;
  final Color color;
  _ConstraintDotPainter({required this.soft, required this.color});

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    if (soft) {
      for (final ring in const [(6.8, 0.08), (5.5, 0.16), (4.2, 0.30)]) {
        canvas.drawCircle(
          center,
          ring.$1,
          Paint()..color = color.withValues(alpha: ring.$2),
        );
      }
      canvas.drawCircle(
        center,
        2.7,
        Paint()..color = color.withValues(alpha: 0.85),
      );
    } else {
      canvas.drawCircle(
        center,
        4.2,
        Paint()..color = color.withValues(alpha: 0.92),
      );
    }
  }

  @override
  bool shouldRepaint(covariant _ConstraintDotPainter old) => old.soft != soft;
}

class _MiniHeatmapPainter extends CustomPainter {
  final List<DateTime> days;
  final Day0Controller controller;
  final List<SlotCandidate> candidates;
  final Day0Palette pal;

  _MiniHeatmapPainter({
    required this.days,
    required this.controller,
    required this.candidates,
    required this.pal,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (days.isEmpty) return;
    const gap = 4.0;
    final colW = (size.width - gap * (days.length - 1)) / days.length;
    final trackPaint = Paint()
      ..color = pal.dark ? const Color(0xFF282B34) : const Color(0xFFECEEF3);
    final busyPaint = Paint()
      ..color = pal.dark ? const Color(0xFF424758) : const Color(0xFFD6DAE4);

    double toY(int mins) {
      final r = ((mins - 7 * 60) / (15 * 60)).clamp(0.0, 1.0);
      return 3.0 + r * (size.height - 6.0);
    }

    for (var i = 0; i < days.length; i++) {
      final d = days[i];
      final x = i * (colW + gap);
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(x, 0, colW, size.height),
          const Radius.circular(4),
        ),
        trackPaint,
      );
      for (final ev in controller.eventsForDay(d).where((e) => !e.allDay)) {
        final y0 = toY(ev.startMin);
        final y1 = toY(ev.effectiveEndMin);
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x + 2, y0, colW - 4, math.max(y1 - y0, 3.0)),
            const Radius.circular(1.5),
          ),
          busyPaint,
        );
      }
      for (final cand in candidates.where((c) => dateOnly(c.date) == d)) {
        final (fill, _) = pal.candidateColors(cand.tier);
        final y0 = toY(cand.startMin);
        final y1 = toY(cand.endMin);
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x + 1.5, y0, colW - 3, math.max(y1 - y0, 4.5)),
            const Radius.circular(2),
          ),
          Paint()..color = fill,
        );
      }
    }
  }

  @override
  bool shouldRepaint(covariant _MiniHeatmapPainter old) => true;
}

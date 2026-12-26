import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../sheets/day_marker_popover.dart';
import '../sheets/recurring_scope_sheet.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import 'list_view.dart';
import 'widgets/event_card_visuals.dart';

/// 统一月视图（Full Grid 桌面级整月网格 ↔ Split 紧凑点阵分屏）：
/// - 全网格模式：横/纵翻月、双指捏合缩小至年视图、跨天连贯全天条、单日深浅色格 240ms 平滑反转、
///   单槽日期图标/7日天气、长按拖拽跨日改期、点击单日速览、长按呼出日期标记底卡；
/// - 分屏模式：可折叠 1 周/整月点阵月历（支持深浅色格与日期图标）+ 当日极简议程流。
class Day0MonthView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;
  final VoidCallback onZoomOutToYear;
  final void Function(DateTime day) onOpenDayInTimeline;
  final void Function(DateTime day) onCreateEvent;
  final void Function(CalendarEvent ev) onEditEvent;
  final void Function(CalendarEvent ev, DateTime occurrenceDate)?
  onEditOccurrence;
  final ValueChanged<DateTime>? onSpatialMorphBegin;
  final void Function(double morphT)? onSpatialMorphUpdate;
  final void Function(double velocity)? onSpatialMorphEnd;
  final ValueListenable<DateTime?>? focalPulseDate;
  final ValueListenable<double>? focalPulseProgress;
  final ValueChanged<bool>? onSplitCollapsedChanged;

  const Day0MonthView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherByDate = const {},
    required this.onZoomOutToYear,
    required this.onOpenDayInTimeline,
    required this.onCreateEvent,
    required this.onEditEvent,
    this.onEditOccurrence,
    this.onSpatialMorphBegin,
    this.onSpatialMorphUpdate,
    this.onSpatialMorphEnd,
    this.focalPulseDate,
    this.focalPulseProgress,
    this.onSplitCollapsedChanged,
  });

  @override
  State<Day0MonthView> createState() => _Day0MonthViewState();
}

class _Day0MonthViewState extends State<Day0MonthView> {
  @override
  Widget build(BuildContext context) {
    final splitMode = widget.controller.mobileUiState.monthSplitMode;
    final reduce = day0ReduceMotion(context);

    return AnimatedSwitcher(
      duration: reduce ? Duration.zero : kDay0DurationControl,
      switchInCurve: kDay0CurveOut,
      switchOutCurve: Curves.easeInCubic,
      child: splitMode
          ? _MonthSplitBody(
              key: const ValueKey('month-mode-split'),
              controller: widget.controller,
              pal: widget.pal,
              txt: widget.txt,
              weatherByDate: widget.weatherByDate,
              onZoomOutToYear: widget.onZoomOutToYear,
              onSpatialMorphBegin: widget.onSpatialMorphBegin,
              onSpatialMorphUpdate: widget.onSpatialMorphUpdate,
              onSpatialMorphEnd: widget.onSpatialMorphEnd,
              focalPulseDate: widget.focalPulseDate,
              focalPulseProgress: widget.focalPulseProgress,
              onSplitCollapsedChanged: widget.onSplitCollapsedChanged,
            )
          : _MonthFullGridBody(
              key: const ValueKey('month-mode-grid'),
              controller: widget.controller,
              pal: widget.pal,
              txt: widget.txt,
              weatherByDate: widget.weatherByDate,
              onZoomOutToYear: widget.onZoomOutToYear,
              onOpenDayInTimeline: widget.onOpenDayInTimeline,
              onCreateEvent: widget.onCreateEvent,
              onEditEvent: widget.onEditEvent,
              onEditOccurrence: widget.onEditOccurrence,
              onSpatialMorphBegin: widget.onSpatialMorphBegin,
              onSpatialMorphUpdate: widget.onSpatialMorphUpdate,
              onSpatialMorphEnd: widget.onSpatialMorphEnd,
              focalPulseDate: widget.focalPulseDate,
              focalPulseProgress: widget.focalPulseProgress,
            ),
    );
  }
}

// ───────────────────────── 1. 全网格月视图 ─────────────────────────

class _MonthDragPayload {
  final CalendarEvent event;
  DateTime originDay;

  _MonthDragPayload({required this.event, required this.originDay});
}

class _TimedStripPlan {
  int lines;
  final int neededLines;
  final bool stacked;
  double height;

  _TimedStripPlan({
    required this.lines,
    required this.neededLines,
    required this.stacked,
    required this.height,
  });
}

class _MonthFullGridBody extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;
  final VoidCallback onZoomOutToYear;
  final void Function(DateTime day) onOpenDayInTimeline;
  final void Function(DateTime day) onCreateEvent;
  final void Function(CalendarEvent ev) onEditEvent;
  final void Function(CalendarEvent ev, DateTime occurrenceDate)?
  onEditOccurrence;
  final ValueChanged<DateTime>? onSpatialMorphBegin;
  final void Function(double morphT)? onSpatialMorphUpdate;
  final void Function(double velocity)? onSpatialMorphEnd;
  final ValueListenable<DateTime?>? focalPulseDate;
  final ValueListenable<double>? focalPulseProgress;

  const _MonthFullGridBody({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.weatherByDate,
    required this.onZoomOutToYear,
    required this.onOpenDayInTimeline,
    required this.onCreateEvent,
    required this.onEditEvent,
    this.onEditOccurrence,
    this.onSpatialMorphBegin,
    this.onSpatialMorphUpdate,
    this.onSpatialMorphEnd,
    this.focalPulseDate,
    this.focalPulseProgress,
  });

  @override
  State<_MonthFullGridBody> createState() => _MonthFullGridBodyState();
}

class _MonthFullGridBodyState extends State<_MonthFullGridBody> {
  static const int _basePage = 1200;
  static const double _weekdayHeaderH = 24.0;
  static const double _cellHeaderH = 21.0;
  static const double _allDayTopY = 21.5;
  static const double _allDayBarH = 14.5;
  static const double _allDayLaneH = 16.0;
  static const double _stripSingleH = 15.0;
  static const double _stripTwoLineH = 26.0;
  static const double _stripGap = 1.5;
  static const double _overflowRowH = 13.0;

  late final DateTime _anchorMonth;
  late PageController _pageController;
  late MonthScrollDirection _lastScrollDir;
  int _animToken = 0;
  int? _animTargetPage;

  // 原始双指捏合追踪：缩小至年视图 + 张开原地空间变形进时间轴（避免与 PageView 竞技场冲突）
  final GlobalKey _gridKey = GlobalKey();
  final Map<int, Offset> _activePointers = {};
  double _pinchStartSpan = 0.0;
  bool _pinchTriggered = false;
  bool _multiTouchLock = false;
  bool _morphActive = false;
  double _morphT = 1.0;
  double _morphVelocity = 0.0;
  DateTime? _lastMorphSampleAt;

  @override
  void initState() {
    super.initState();
    final fm = widget.controller.focusedMonth;
    _anchorMonth = DateTime(fm.year, fm.month, 1);
    _lastScrollDir = widget.controller.prefs.monthScrollDirection;
    _pageController = PageController(initialPage: _basePage);
  }

  @override
  void didUpdateWidget(covariant _MonthFullGridBody oldWidget) {
    super.didUpdateWidget(oldWidget);
    final fm = widget.controller.focusedMonth;
    final targetPage = _basePage + _monthDiff(_anchorMonth, fm);
    final nextScrollDir = widget.controller.prefs.monthScrollDirection;
    if (nextScrollDir != _lastScrollDir) {
      _lastScrollDir = nextScrollDir;
      _animToken++;
      _animTargetPage = null;
      final oldCtrl = _pageController;
      _pageController = PageController(initialPage: targetPage);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        oldCtrl.dispose();
      });
      return;
    }
    if (_pageController.hasClients) {
      if (_animTargetPage == targetPage) return;
      final currentPage = _pageController.page?.round() ?? _basePage;
      if (currentPage != targetPage || _animTargetPage != null) {
        final token = ++_animToken;
        if (day0ReduceMotion(context) || (currentPage - targetPage).abs() > 24) {
          _animTargetPage = targetPage;
          _pageController.jumpToPage(targetPage);
          if (_animToken == token) {
            _animTargetPage = null;
          }
        } else {
          _animTargetPage = targetPage;
          _pageController
              .animateToPage(
                targetPage,
                duration: const Duration(milliseconds: 260),
                curve: kDay0CurveOut,
              )
              .whenComplete(() {
                if (mounted && token == _animToken) {
                  _animTargetPage = null;
                }
              });
        }
      }
    }
  }

  @override
  void dispose() {
    _pageController.dispose();
    super.dispose();
  }

  static int _monthDiff(DateTime from, DateTime to) =>
      (to.year - from.year) * 12 + (to.month - from.month);

  DateTime _monthForPage(int page) =>
      DateTime(_anchorMonth.year, _anchorMonth.month + (page - _basePage), 1);

  static int _dayDiff(DateTime to, DateTime from) => DateTime.utc(
    to.year,
    to.month,
    to.day,
  ).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

  DailyWeather? _weatherForDay(DateTime day) {
    if (!widget.controller.prefs.weatherEnabled) return null;
    final diff = _dayDiff(day, widget.controller.today);
    if (diff < 0 || diff > 6) return null;
    return widget.weatherByDate[formatIsoDate(day)];
  }

  DateTime _focalDayFromGlobalMidpoint(Offset globalMidpoint) {
    final fallback = dateOnly(widget.controller.selectedDate);
    final ctx = _gridKey.currentContext;
    if (ctx == null) return fallback;
    final box = ctx.findRenderObject();
    if (box is! RenderBox ||
        !box.hasSize ||
        box.size.width <= 0 ||
        box.size.height <= 0) {
      return fallback;
    }
    final local = box.globalToLocal(globalMidpoint);
    final currentPage = _pageController.hasClients
        ? (_pageController.page?.round() ?? _basePage)
        : _basePage;
    final monthStart = _monthForPage(currentPage);
    final first = DateTime(monthStart.year, monthStart.month, 1);
    final last = DateTime(monthStart.year, monthStart.month + 1, 0);
    final lead = first.weekday - 1;
    final gridStart = DateTime(monthStart.year, monthStart.month, 1 - lead);
    final weeksCount = (((lead + last.day) + 6) ~/ 7).clamp(4, 6);

    final col = ((local.dx / box.size.width) * 7.0).floor().clamp(0, 6);
    final row = ((local.dy / box.size.height) * weeksCount).floor().clamp(
      0,
      weeksCount - 1,
    );
    return DateTime(
      gridStart.year,
      gridStart.month,
      gridStart.day + row * 7 + col,
    );
  }

  void _onPointerDown(PointerDownEvent e) {
    _activePointers[e.pointer] = e.position;
    if (_activePointers.length == 2) {
      final pts = _activePointers.values.toList(growable: false);
      _pinchStartSpan = (pts[0] - pts[1]).distance;
      _pinchTriggered = false;
      _morphActive = false;
      _morphT = 1.0;
      _morphVelocity = 0.0;
      _lastMorphSampleAt = null;
      if (!_multiTouchLock) {
        setState(() => _multiTouchLock = true);
      }
    }
  }

  void _onPointerMove(PointerMoveEvent e) {
    if (!_activePointers.containsKey(e.pointer)) return;
    _activePointers[e.pointer] = e.position;
    if (_activePointers.length == 2 && _pinchStartSpan > 24.0) {
      final pts = _activePointers.values.toList(growable: false);
      final span = (pts[0] - pts[1]).distance;
      final scale = span / _pinchStartSpan;

      if (_morphActive) {
        final nextT = (1.0 - ((scale - 1.04) / 0.70)).clamp(0.0, 1.0);
        final now = DateTime.now();
        if (_lastMorphSampleAt != null) {
          final dt = now.difference(_lastMorphSampleAt!).inMicroseconds / 1e6;
          if (dt > 0.002 && dt < 0.12) {
            final instVel = (nextT - _morphT) / dt;
            _morphVelocity = _morphVelocity * 0.55 + instVel * 0.45;
          }
        }
        _lastMorphSampleAt = now;
        _morphT = nextT;
        widget.onSpatialMorphUpdate?.call(nextT);
        return;
      }

      if (!_pinchTriggered) {
        if (scale < 0.82) {
          _pinchTriggered = true;
          HapticFeedback.selectionClick();
          widget.onZoomOutToYear();
        } else if (scale > 1.04 && widget.onSpatialMorphBegin != null) {
          _morphActive = true;
          _morphT = 1.0;
          _morphVelocity = 0.0;
          _lastMorphSampleAt = DateTime.now();
          final midpoint = (pts[0] + pts[1]) * 0.5;
          final focalDay = _focalDayFromGlobalMidpoint(midpoint);
          HapticFeedback.selectionClick();
          widget.onSpatialMorphBegin!(focalDay);
          final nextT = (1.0 - ((scale - 1.04) / 0.70)).clamp(0.0, 1.0);
          _morphT = nextT;
          widget.onSpatialMorphUpdate?.call(nextT);
        }
      }
    }
  }

  void _onPointerUpOrCancel(PointerEvent e) {
    _activePointers.remove(e.pointer);
    if (_morphActive && _activePointers.length < 2) {
      final vel = _morphVelocity;
      _morphActive = false;
      _morphVelocity = 0.0;
      _morphT = 1.0;
      _lastMorphSampleAt = null;
      widget.onSpatialMorphEnd?.call(vel);
    }
    if (_activePointers.isEmpty) {
      _pinchTriggered = false;
      _pinchStartSpan = 0.0;
      if (_multiTouchLock && mounted) {
        setState(() => _multiTouchLock = false);
      }
    }
  }

  void _moveEventToDay(_MonthDragPayload payload, DateTime targetDay) {
    final delta = _dayDiff(targetDay, payload.originDay);
    if (delta == 0) return;
    final ev = payload.event;
    if (ev.recurrence.isRecurring) {
      unawaited(_moveRecurringEventToDay(ev, payload.originDay, targetDay));
      return;
    }
    final nextStart = DateTime(
      ev.startDate.year,
      ev.startDate.month,
      ev.startDate.day + delta,
    );
    final nextEnd = DateTime(
      ev.endDate.year,
      ev.endDate.month,
      ev.endDate.day + delta,
    );
    HapticFeedback.lightImpact();
    widget.controller.upsertEvent(
      ev.copyWith(startDate: nextStart, endDate: nextEnd),
      label: 'move',
    );
    widget.controller.selectDate(targetDay);
  }

  Future<void> _moveRecurringEventToDay(
    CalendarEvent ev,
    DateTime originDay,
    DateTime targetDay,
  ) async {
    final occ = dateOnly(originDay);
    final target = dateOnly(targetDay);
    final scope = await showRecurringScopeSheet(
      context,
      pal: widget.pal,
      txt: widget.txt,
      isDelete: false,
      isFirstOccurrence: isFirstOccurrenceOf(ev, occ),
    );
    if (!mounted || scope == null) return;
    final spanDays = math.max(_dayDiff(ev.endDate, ev.startDate), 0);
    final updated = ev.copyWith(
      startDate: target,
      endDate: DateTime(target.year, target.month, target.day + spanDays),
    );
    HapticFeedback.lightImpact();
    widget.controller.mutateRecurringEvent(
      masterId: ev.id,
      occurrenceDate: occ,
      scope: scope,
      op: RecurringMutationOp.update,
      event: updated,
      label: 'move',
    );
    widget.controller.selectDate(target);
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final prefs = c.prefs;
    final wkHeaders = prefs.lang == AppLang.zh
        ? const ['一', '二', '三', '四', '五', '六', '日']
        : const ['月', '火', '水', '木', '金', '土', '日'];
    final scrollAxis = prefs.monthScrollDirection == MonthScrollDirection.horizontal
        ? Axis.horizontal
        : Axis.vertical;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final dockClearance = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      includePeek: true,
      extra: 6.0,
    );

    return Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: _onPointerDown,
      onPointerMove: _onPointerMove,
      onPointerUp: _onPointerUpOrCancel,
      onPointerCancel: _onPointerUpOrCancel,
      child: Container(
        color: pal.bgWindow,
        child: Column(
          children: [
            // 星期列头
            Container(
              height: _weekdayHeaderH,
              decoration: BoxDecoration(
                color: pal.bgWindow,
                border: Border(
                  bottom: BorderSide(color: pal.gridLine, width: 0.7),
                ),
              ),
              child: Row(
                children: [
                  for (var i = 0; i < 7; i++)
                    Expanded(
                      child: Center(
                        child: Text(
                          wkHeaders[i],
                          style: TextStyle(
                            fontSize: 11,
                            fontWeight: FontWeight.w500,
                            color: i >= 5
                                ? pal.textMuted.withValues(alpha: 0.72)
                                : pal.textMuted,
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
            // 可滑动整月网格
            Expanded(
              child: Padding(
                padding: EdgeInsets.only(bottom: dockClearance),
                child: KeyedSubtree(
                  key: _gridKey,
                  child: PageView.builder(
                    key: ValueKey(scrollAxis),
                    controller: _pageController,
                    scrollDirection: scrollAxis,
                    physics: _multiTouchLock
                        ? const NeverScrollableScrollPhysics()
                        : const BouncingScrollPhysics(),
                    onPageChanged: (page) {
                      if (_animTargetPage != null) return;
                      final m = _monthForPage(page);
                      if (c.focusedMonth.year == m.year &&
                          c.focusedMonth.month == m.month) {
                        return;
                      }
                      HapticFeedback.selectionClick();
                      final targetDay =
                          (m.year == c.today.year && m.month == c.today.month)
                          ? c.today
                          : m;
                      c.selectDate(targetDay);
                    },
                    itemBuilder: (context, page) {
                      final monthStart = _monthForPage(page);
                      return _buildMonthPage(context, monthStart);
                    },
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildMonthPage(BuildContext context, DateTime monthStart) {
    final c = widget.controller;
    final cachedWeeks = c.layoutMonth(monthStart.year, monthStart.month);
    final weeks = cachedWeeks.isNotEmpty
        ? cachedWeeks
        : _buildFallbackMonthWeeks(c, monthStart.year, monthStart.month);
    final eventById = <String, CalendarEvent>{
      for (final e in c.events) e.id: e,
    };

    return LayoutBuilder(
      builder: (context, constraints) {
        final gridW = constraints.maxWidth;
        final gridH = constraints.maxHeight;
        final weeksCount = math.max(weeks.length, 1);
        final colW = gridW / 7.0;
        final rowH = math.max(gridH / weeksCount, 0.0);

        return Column(
          children: [
            for (var rIdx = 0; rIdx < weeks.length; rIdx++)
              Expanded(
                child: _buildWeekRow(
                  context: context,
                  week: weeks[rIdx],
                  rowIdx: rIdx,
                  monthStart: monthStart,
                  colW: colW,
                  rowH: rowH,
                  eventById: eventById,
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildWeekRow({
    required BuildContext context,
    required MonthWeekLayout week,
    required int rowIdx,
    required DateTime monthStart,
    required double colW,
    required double rowH,
    required Map<String, CalendarEvent> eventById,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final prefs = c.prefs;
    final itemsCap = prefs.monthItemsPerDay;
    final adjMode = prefs.monthAdjacentEvents;
    final availBodyH = math.max(rowH - _allDayTopY - 1.5, 0.0);
    final maxTotalSlots = (availBodyH / _allDayLaneH).floor();
    var maxAdCap = maxTotalSlots <= 0
        ? 0
        : (maxTotalSlots == 1 ? 1 : math.min(maxTotalSlots, 2));
    if (itemsCap > 0) {
      maxAdCap = math.min(maxAdCap, itemsCap);
    }
    final visibleAdLanes = math.min(week.allDayLanes, maxAdCap);

    // 过滤并按邻月策略裁切全天跨天条
    final spanOverlays = <Widget>[];
    for (final span in week.allDaySpans) {
      if (span.lane >= visibleAdLanes) continue;
      final rawEnd = (span.colStart + span.colSpan).clamp(0, 7);
      int effStart = span.colStart.clamp(0, 6);
      int effEnd = rawEnd;
      if (adjMode == MonthAdjacentEvents.hide) {
        int? firstIn;
        int? lastIn;
        for (var col = effStart; col < effEnd && col < week.days.length; col++) {
          if (week.days[col].month == monthStart.month) {
            firstIn ??= col;
            lastIn = col;
          }
        }
        if (firstIn == null || lastIn == null) continue;
        effStart = firstIn;
        effEnd = lastIn + 1;
      }
      final effSpan = effEnd - effStart;
      if (effSpan <= 0) continue;

      spanOverlays.add(
        _buildAllDaySpanBar(
          context: context,
          span: span,
          weekDays: week.days,
          monthStart: monthStart,
          effStart: effStart,
          effEnd: effEnd,
          rawEnd: rawEnd,
          colW: colW,
          fullEvent: eventById[span.eventId],
        ),
      );
    }

    return Container(
      decoration: BoxDecoration(
        border: rowIdx > 0
            ? Border(top: BorderSide(color: pal.gridLine, width: 0.6))
            : null,
      ),
      child: Stack(
        clipBehavior: Clip.hardEdge,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (var col = 0; col < 7 && col < week.days.length; col++)
                Expanded(
                  child: _buildDayCell(
                    context: context,
                    day: week.days[col],
                    col: col,
                    week: week,
                    monthStart: monthStart,
                    visibleAdLanes: visibleAdLanes,
                    colW: colW,
                    rowH: rowH,
                  ),
                ),
            ],
          ),
          ...spanOverlays,
        ],
      ),
    );
  }

  Widget _buildAllDaySpanBar({
    required BuildContext context,
    required AllDaySpan span,
    required List<DateTime> weekDays,
    required DateTime monthStart,
    required int effStart,
    required int effEnd,
    required int rawEnd,
    required double colW,
    required CalendarEvent? fullEvent,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final prefs = c.prefs;
    final toggledSurface = pal.toggledCellSurface();
    final effSpan = effEnd - effStart;

    var anyInMonth = false;
    var anyInverted = false;
    for (var col = effStart; col < effEnd && col < weekDays.length; col++) {
      if (weekDays[col].month == monthStart.month) anyInMonth = true;
      if (prefs.isMonthDarkDay(weekDays[col])) anyInverted = true;
    }
    final singleInverted = effSpan == 1 && anyInverted;
    final spanPal = singleInverted ? toggledSurface.cardPalette : pal;
    final spanDark = spanPal.dark;

    final lastDay = weekDays[(effEnd - 1).clamp(0, weekDays.length - 1)];
    final isPast = lastDay.isBefore(c.today);
    final pastMode = prefs.monthPastEvents;
    final effColor = (isPast && pastMode == MonthPastEvents.gray)
        ? CalendarColor.slate
        : span.color;

    final solid = prefs.cardStyle.isSolidFor(span.solidAccent);
    final cc = spanPal.cardStyled(
      effColor,
      prefs.cardStyle,
      solidAccent: span.solidAccent,
    );
    final classicCc = spanPal.card(effColor);
    final isStriped = span.striped;
    final isDone = fullEvent?.completed ?? false;

    Color bg;
    if (isStriped) {
      bg = stripedCardBg(cc: cc, isSolid: solid, dark: spanDark);
    } else if (!solid && spanDark) {
      bg = cc.bg.withValues(alpha: 0.92);
    } else {
      bg = cc.bg;
    }
    // 跨越多列且穿越深色反转格时提升不透明度至 0.94，防止文字与反色底混浊失真
    if (effSpan > 1 && anyInverted) {
      final blendFactor = isStriped ? 0.56 : 0.88;
      bg = (Color.lerp(pal.bgWindow, bg, blendFactor) ?? bg).withValues(
        alpha: 0.94,
      );
    }

    final fg = (isStriped && solid) ? classicCc.title : cc.title;
    final barColor = (isStriped && solid) ? classicCc.bar : cc.bar;

    final contL = span.continuesLeft || effStart > span.colStart;
    final contR = span.continuesRight || effEnd < rawEnd;
    final rL = prefs.cardRadius(contL ? 1.5 : 4.0);
    final rR = prefs.cardRadius(contR ? 1.5 : 4.0);
    final showLeftBar = !solid && !contL;

    double opacity = 1.0;
    if (!anyInMonth && prefs.monthAdjacentEvents == MonthAdjacentEvents.fade) {
      opacity *= 0.42;
    }
    if (isDone) opacity *= 0.55;
    if (isPast) {
      opacity *= switch (pastMode) {
        MonthPastEvents.normal => 1.0,
        MonthPastEvents.dim => 0.50,
        MonthPastEvents.gray => 0.78,
      };
    }

    final leftInset = contL ? 0.0 : 2.0;
    final rightInset = contR ? 0.0 : 2.0;
    final leftPx = effStart * colW + leftInset;
    final widthPx = math.max(effSpan * colW - leftInset - rightInset, 8.0);
    final topPx = _allDayTopY + span.lane * _allDayLaneH;
    final radius = BorderRadius.horizontal(
      left: Radius.circular(rL),
      right: Radius.circular(rR),
    );

    final barContent = Opacity(
      opacity: opacity,
      child: Container(
        height: _allDayBarH,
        decoration: BoxDecoration(
          borderRadius: radius,
          border: (!solid || isStriped)
              ? Border.all(
                  color: solid
                      ? cc.bg.withValues(alpha: 0.58)
                      : cc.border.withValues(alpha: spanDark ? 0.62 : 0.52),
                  width: 0.6,
                )
              : null,
        ),
        child: ClipRRect(
          borderRadius: radius,
          child: Stack(
            children: [
              Positioned.fill(child: ColoredBox(color: bg)),
              if (isStriped)
                Positioned.fill(
                  child: CustomPaint(
                    painter: DiagonalStripesPainter(
                      stripeColor: solid
                          ? cc.bg.withValues(alpha: 0.28)
                          : barColor.withValues(alpha: spanDark ? 0.22 : 0.14),
                      stripeWidth: 3.2,
                      pitch: 7.5,
                    ),
                  ),
                ),
              if (showLeftBar)
                Positioned(
                  left: 0,
                  top: 1.5,
                  bottom: 1.5,
                  width: 2.2,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: barColor,
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(999.0),
                      ),
                    ),
                  ),
                ),
              Padding(
                padding: EdgeInsets.only(
                  left: showLeftBar ? 4.5 : 4.0,
                  right: 3.5,
                ),
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: Text(
                    span.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 9.5,
                      height: 1.15,
                      fontWeight: FontWeight.w600,
                      color: fg,
                      decoration: isDone ? TextDecoration.lineThrough : null,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );

    final tappableBar = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTapUp: (details) {
        final relCol = colW > 0
            ? ((details.localPosition.dx + leftInset) / colW)
                  .floor()
                  .clamp(0, effSpan - 1)
            : 0;
        final tappedDay =
            weekDays[(effStart + relCol).clamp(0, weekDays.length - 1)];
        HapticFeedback.selectionClick();
        c.selectDate(tappedDay);
        showDayPeekSheet(
          context,
          controller: c,
          pal: pal,
          txt: widget.txt,
          day: tappedDay,
          weather: _weatherForDay(tappedDay),
          onOpenDayInTimeline: () => widget.onOpenDayInTimeline(tappedDay),
          onCreateEvent: widget.onCreateEvent,
          onSelectEvent: (ev, occDay) {
            if (widget.onEditOccurrence != null) {
              widget.onEditOccurrence!(ev, occDay);
            } else {
              widget.onEditEvent(ev);
            }
          },
        );
      },
      child: barContent,
    );
    final interactiveBar = fullEvent == null
        ? tappableBar
        : _AllDaySpanDraggable(
            event: fullEvent,
            weekDays: weekDays,
            effStart: effStart,
            effSpan: effSpan,
            colW: colW,
            leftInset: leftInset,
            feedback: _buildDragFeedbackPill(fullEvent, pal, prefs),
            childWhenDragging: Opacity(opacity: 0.30, child: barContent),
            child: tappableBar,
          );

    return Positioned(
      key: ValueKey('allday-${span.eventId}-$effStart-${span.lane}'),
      left: leftPx,
      top: topPx,
      width: widthPx,
      height: _allDayBarH,
      child: interactiveBar,
    );
  }

  Widget _buildDayCell({
    required BuildContext context,
    required DateTime day,
    required int col,
    required MonthWeekLayout week,
    required DateTime monthStart,
    required int visibleAdLanes,
    required double colW,
    required double rowH,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final prefs = c.prefs;
    final inMonth = day.month == monthStart.month;
    final adjMode = prefs.monthAdjacentEvents;
    final hideAdjacent = !inMonth && adjMode == MonthAdjacentEvents.hide;
    final isToday = day == c.today;
    final isSelected = day == c.selectedDate && !isToday;
    final isWeekend = col >= 5;
    final isPastDay = day.isBefore(c.today);

    final isToggled = prefs.isMonthDarkDay(day);
    final toggled = pal.toggledCellSurface();
    final cellPal = isToggled ? toggled.cardPalette : pal;
    final cellDark = cellPal.dark;
    final normalBg = isWeekend
        ? pal.bgSidebar.withValues(alpha: pal.dark ? 0.28 : 0.42)
        : pal.bgWindow;
    final cellBg = isToggled
        ? (isWeekend ? toggled.weekendBg : toggled.cellBg)
        : normalBg;
    final reduce = day0ReduceMotion(context);
    final cellAnimDur = reduce
        ? Duration.zero
        : const Duration(milliseconds: 240);

    // 本列实际占用的可见全天通道高度 + 隐藏全天条计数
    var colMaxAdLane = 0;
    var colVisibleAdCount = 0;
    var hiddenAdCount = 0;
    if (!hideAdjacent) {
      for (final s in week.allDaySpans) {
        if (col >= s.colStart && col < s.colStart + s.colSpan) {
          if (s.lane < visibleAdLanes) {
            colVisibleAdCount++;
            if (s.lane + 1 > colMaxAdLane) colMaxAdLane = s.lane + 1;
          } else {
            hiddenAdCount++;
          }
        }
      }
    }

    final timedItems = (!hideAdjacent && col < week.dayTimed.length)
        ? week.dayTimed[col]
        : const <MonthTimedItem>[];
    final itemsCap = prefs.monthItemsPerDay;
    final capTimedLimit = itemsCap > 0
        ? math.max(itemsCap - colVisibleAdCount, 0)
        : timedItems.length;
    final adReserveH = colMaxAdLane * _allDayLaneH + (colMaxAdLane > 0 ? 1.5 : 0.0);
    final availTimedH = math.max(rowH - _cellHeaderH - adReserveH - 3.0, 0.0);

    // 第一遍：公平优先按单行高度最大化可见事件条数
    int countHiddenTimed(int skipN) {
      var sum = 0;
      for (var i = skipN; i < timedItems.length; i++) {
        final it = timedItems[i];
        sum += it.isCluster ? it.clusterCount : 1;
      }
      return sum;
    }

    double singleStackH(int count, bool withOverflow) {
      if (count == 0) return withOverflow ? _overflowRowH : 0.0;
      return count * _stripSingleH +
          (count - 1) * _stripGap +
          (withOverflow ? (_stripGap + _overflowRowH) : 0.0);
    }

    final cappedTarget = math.min(timedItems.length, capTimedLimit);
    final forcedOverflow = hiddenAdCount > 0 || cappedTarget < timedItems.length;
    int showCount;
    int hiddenTotal;
    if (singleStackH(cappedTarget, forcedOverflow) <= availTimedH) {
      showCount = cappedTarget;
      hiddenTotal = hiddenAdCount + countHiddenTimed(cappedTarget);
    } else {
      var fitN = 0;
      while (fitN < cappedTarget &&
          singleStackH(fitN + 1, true) <= availTimedH) {
        fitN++;
      }
      showCount = fitN;
      hiddenTotal = hiddenAdCount + countHiddenTimed(fitN);
    }

    final overflowInHeader =
        hiddenTotal > 0 && singleStackH(showCount, true) > availTimedH;
    final showOverflowRow = hiddenTotal > 0 && !overflowInHeader;

    // 第二遍：盈余高度自动升级 2 行标题（遵循 prefs.monthTitleTwoLines）
    final baseUsedH = singleStackH(showCount, showOverflowRow);
    var spareH = math.max(availTimedH - baseUsedH, 0.0);
    final maxLinesPref = prefs.monthTitleTwoLines ? 2 : 1;
    final narrowCell = colW < 62.0;
    final stripTextW = math.max(colW - 10.0, 18.0);

    final plans = <_TimedStripPlan>[];
    for (var i = 0; i < showCount; i++) {
      final it = timedItems[i];
      if (it.isCluster || it.event == null) {
        plans.add(
          _TimedStripPlan(
            lines: 1,
            neededLines: 1,
            stacked: false,
            height: _stripSingleH,
          ),
        );
      } else {
        final needed = maxLinesPref > 1
            ? estimateWrappedLines(it.event!.title, stripTextW, 9.5).clamp(1, 2)
            : 1;
        plans.add(
          _TimedStripPlan(
            lines: 1,
            neededLines: narrowCell && maxLinesPref > 1 ? 2 : needed,
            stacked: narrowCell && maxLinesPref > 1,
            height: _stripSingleH,
          ),
        );
      }
    }

    if (maxLinesPref > 1) {
      const extraCost = _stripTwoLineH - _stripSingleH;
      for (final plan in plans) {
        if (plan.lines < plan.neededLines && spareH >= extraCost) {
          plan.lines = 2;
          plan.height = _stripTwoLineH;
          spareH = math.max(spareH - extraCost, 0.0);
        }
      }
    }

    // 顶行右侧单槽图标：自定义日期图标 > 未来 7 天天气图标
    final customIconKey = !hideAdjacent ? prefs.dayIconFor(day) : null;
    final customIcon = customIconKey != null ? lookupDayIcon(customIconKey) : null;
    final dayWeather = !hideAdjacent ? _weatherForDay(day) : null;
    final weatherVis = dayWeather != null
        ? weatherIconAndColor(dayWeather.kind, cellDark)
        : null;
    final lunar = (!hideAdjacent && prefs.showLunar) ? c.lunarLabel(day) : '';

    final dayNumOpacity = (!inMonth && !isToday)
        ? switch (adjMode) {
            MonthAdjacentEvents.show => cellDark ? 0.72 : 0.62,
            MonthAdjacentEvents.fade => cellDark ? 0.50 : 0.40,
            MonthAdjacentEvents.hide => 0.0,
          }
        : 1.0;

    return DragTarget<_MonthDragPayload>(
      onWillAcceptWithDetails: (details) =>
          !hideAdjacent && details.data.originDay != day,
      onAcceptWithDetails: (details) => _moveEventToDay(details.data, day),
      builder: (ctx, candidateData, rejectedData) {
        final isDropHover = candidateData.isNotEmpty;

        return GestureDetector(
          key: inMonth ? ValueKey('month-cell-${formatIsoDate(day)}') : null,
          behavior: HitTestBehavior.opaque,
          onTap: hideAdjacent
              ? null
              : () {
                  HapticFeedback.selectionClick();
                  c.selectDate(day);
                  showDayPeekSheet(
                    context,
                    controller: c,
                    pal: pal,
                    txt: txt,
                    day: day,
                    weather: _weatherForDay(day),
                    onOpenDayInTimeline: () => widget.onOpenDayInTimeline(day),
                    onCreateEvent: widget.onCreateEvent,
                    onSelectEvent: (ev, occDay) {
                      if (widget.onEditOccurrence != null) {
                        widget.onEditOccurrence!(ev, occDay);
                      } else {
                        widget.onEditEvent(ev);
                      }
                    },
                  );
                },
          onLongPress: hideAdjacent
              ? null
              : () {
                  HapticFeedback.mediumImpact();
                  c.selectDate(day);
                  showDayMarkerSheet(
                    context,
                    controller: c,
                    pal: pal,
                    txt: txt,
                    day: day,
                    allowDarkCell: true,
                  );
                },
          child: AnimatedContainer(
            duration: cellAnimDur,
            curve: kDay0CurveOut,
            decoration: BoxDecoration(
              color: isDropHover ? cellPal.bgPill : cellBg,
              border: Border(
                left: col > 0
                    ? BorderSide(
                        color: isToggled
                            ? toggled.border.withValues(alpha: 0.72)
                            : pal.gridLine,
                        width: 0.6,
                      )
                    : BorderSide.none,
              ),
            ),
            child: Stack(
              children: [
                if (isDropHover)
                  Positioned.fill(
                    child: IgnorePointer(
                      child: Container(
                        margin: const EdgeInsets.all(1.5),
                        decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(5),
                          border: Border.all(
                            color: cellPal.textSecondary.withValues(
                              alpha: 0.42,
                            ),
                            width: 1.2,
                          ),
                        ),
                      ),
                    ),
                  ),
                if (widget.focalPulseDate != null &&
                    widget.focalPulseProgress != null)
                  Positioned.fill(
                    child: IgnorePointer(
                      child: AnimatedBuilder(
                        animation: Listenable.merge([
                          widget.focalPulseDate!,
                          widget.focalPulseProgress!,
                        ]),
                        builder: (context, _) {
                          final pd = widget.focalPulseDate!.value;
                          final pv = widget.focalPulseProgress!.value;
                          if (pd == null ||
                              pv <= 0.01 ||
                              dateOnly(pd) != dateOnly(day)) {
                            return const SizedBox.shrink();
                          }
                          return Container(
                            margin: const EdgeInsets.all(1.5),
                            decoration: BoxDecoration(
                              color: cellPal.todayBadgeBg.withValues(
                                alpha: (cellPal.dark ? 0.22 : 0.14) * pv,
                              ),
                              borderRadius: BorderRadius.circular(6),
                              border: Border.all(
                                color: cellPal.todayBadgeBg.withValues(
                                  alpha: (cellPal.dark ? 0.72 : 0.56) * pv,
                                ),
                                width: 1.5,
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ),
                if (!hideAdjacent)
                  ClipRect(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        // 顶行：左日号（今日珊瑚橙胶囊）+ 可选农历 + 右单槽 10.5px 图标
                        SizedBox(
                          height: _cellHeaderH,
                          child: Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 2.5),
                            child: Row(
                              children: [
                                Opacity(
                                  opacity: dayNumOpacity,
                                  child: Container(
                                    constraints: const BoxConstraints(
                                      minWidth: 17,
                                    ),
                                    height: 17,
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 3.5,
                                    ),
                                    alignment: Alignment.center,
                                    decoration: BoxDecoration(
                                      color: isToday
                                          ? cellPal.todayBadgeBg
                                          : isSelected
                                          ? cellPal.bgPill
                                          : Colors.transparent,
                                      borderRadius: BorderRadius.circular(999),
                                    ),
                                    child: Text(
                                      '${day.day}',
                                      style: TextStyle(
                                        fontSize: 11.5,
                                        height: 1.0,
                                        fontWeight: isToday
                                            ? FontWeight.w700
                                            : FontWeight.w600,
                                        color: isToday
                                            ? cellPal.todayBadgeFg
                                            : isWeekend
                                            ? cellPal.textSecondary
                                            : cellPal.textPrimary,
                                        fontFeatures: const [
                                          FontFeature.tabularFigures(),
                                        ],
                                      ),
                                    ),
                                  ),
                                ),
                                if (lunar.isNotEmpty)
                                  Expanded(
                                    child: Padding(
                                      padding: const EdgeInsets.only(left: 2),
                                      child: Opacity(
                                        opacity: inMonth ? 1.0 : 0.48,
                                        child: Text(
                                          lunar,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: TextStyle(
                                            fontSize: 8.5,
                                            color: cellPal.textMuted,
                                          ),
                                        ),
                                      ),
                                    ),
                                  )
                                else
                                  const Spacer(),
                                if (overflowInHeader)
                                  Text(
                                    '+$hiddenTotal',
                                    style: TextStyle(
                                      fontSize: 8.5,
                                      fontWeight: FontWeight.w700,
                                      color: cellPal.textSecondary,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  )
                                else if (customIcon != null)
                                  Opacity(
                                    opacity: inMonth ? 1.0 : 0.48,
                                    child: Icon(
                                      customIcon,
                                      size: 10.5,
                                      color: cellPal.todayBadgeBg,
                                    ),
                                  )
                                else if (weatherVis != null)
                                  Opacity(
                                    opacity: inMonth ? 1.0 : 0.48,
                                    child: Icon(
                                      weatherVis.icon,
                                      size: 10.5,
                                      color: weatherVis.color,
                                    ),
                                  ),
                              ],
                            ),
                          ),
                        ),
                        // 日程条容器（按本列全天条数精确让位）
                        Expanded(
                          child: Opacity(
                            opacity:
                                (!inMonth &&
                                    adjMode == MonthAdjacentEvents.fade)
                                ? 0.42
                                : 1.0,
                            child: Padding(
                              padding: EdgeInsets.fromLTRB(
                                2,
                                adReserveH,
                                2,
                                1,
                              ),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  for (var i = 0; i < showCount; i++) ...[
                                    if (i > 0) const SizedBox(height: _stripGap),
                                    _buildTimedStrip(
                                      item: timedItems[i],
                                      plan: plans[i],
                                      day: day,
                                      colW: colW,
                                      isPastDay: isPastDay,
                                      cellPal: cellPal,
                                    ),
                                  ],
                                  if (showOverflowRow) ...[
                                    if (showCount > 0)
                                      const SizedBox(height: _stripGap),
                                    SizedBox(
                                      height: _overflowRowH,
                                      child: Padding(
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: 2,
                                        ),
                                        child: Align(
                                          alignment: Alignment.centerLeft,
                                          child: Text(
                                            '+$hiddenTotal',
                                            maxLines: 1,
                                            style: TextStyle(
                                              fontSize: 9,
                                              fontWeight: FontWeight.w600,
                                              color: cellPal.textSecondary,
                                              fontFeatures: const [
                                                FontFeature.tabularFigures(),
                                              ],
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ],
                                ],
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _buildTimedStrip({
    required MonthTimedItem item,
    required _TimedStripPlan plan,
    required DateTime day,
    required double colW,
    required bool isPastDay,
    required Day0Palette cellPal,
  }) {
    final prefs = widget.controller.prefs;
    final txt = widget.txt;
    final radius = prefs.cardRadius(3.5);

    if (item.isCluster || item.event == null) {
      return Container(
        height: plan.height,
        padding: const EdgeInsets.symmetric(horizontal: 3),
        decoration: BoxDecoration(
          color: cellPal.bgPill,
          borderRadius: BorderRadius.circular(radius),
        ),
        alignment: Alignment.centerLeft,
        child: Text(
          txt.clusterCount(item.clusterCount),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: 8.5,
            fontWeight: FontWeight.w600,
            color: cellPal.textSecondary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      );
    }

    final ev = item.event!;
    final pastMode = prefs.monthPastEvents;
    final effColor = (isPastDay && pastMode == MonthPastEvents.gray)
        ? CalendarColor.slate
        : ev.color;
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final cc = cellPal.cardStyled(
      effColor,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = cellPal.card(effColor);
    final isStriped = ev.striped;
    final cellDark = cellPal.dark;

    final bg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: cellDark)
        : solid
        ? cc.bg
        : cc.bg.withValues(alpha: cellDark ? 0.90 : 0.66);
    final titleColor = (isStriped && solid) ? classicCc.title : cc.title;
    final timeColor = solid
        ? (isStriped ? classicCc.meta : cc.meta.withValues(alpha: 0.92))
        : (cellDark || prefs.monthTimeAfterTitle
              ? cc.meta
              : cellPal.textMuted);
    final barColor = (isStriped && solid) ? classicCc.bar : cc.bar;

    double opacity = ev.completed ? 0.55 : 1.0;
    if (isPastDay) {
      opacity *= switch (pastMode) {
        MonthPastEvents.normal => 1.0,
        MonthPastEvents.dim => 0.50,
        MonthPastEvents.gray => 0.78,
      };
    }

    final timeStr = formatMinutes(ev.startMin);
    final timeAfter = prefs.monthTimeAfterTitle;
    final showInlineTime = colW >= 62.0;

    Widget inner;
    if (plan.lines == 2 && plan.stacked) {
      // 手机窄列 2 行模式：时间与标题分行，清晰响应「时间置后」开关
      final timeRow = Row(
        mainAxisAlignment: timeAfter
            ? MainAxisAlignment.end
            : MainAxisAlignment.start,
        children: [
          if (!timeAfter && !solid) ...[
            Container(
              width: 4,
              height: 4,
              decoration: BoxDecoration(
                color: barColor,
                shape: BoxShape.circle,
              ),
            ),
            const SizedBox(width: 2.5),
          ],
          Flexible(
            child: Text(
              timeStr,
              maxLines: 1,
              softWrap: false,
              overflow: TextOverflow.clip,
              style: TextStyle(
                fontSize: 8.0,
                height: 1.05,
                fontWeight: FontWeight.w500,
                color: timeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      );
      final titleRow = Row(
        children: [
          if (timeAfter && !solid) ...[
            Container(
              width: 2.0,
              height: 9.0,
              decoration: BoxDecoration(
                color: barColor,
                borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
              ),
            ),
            const SizedBox(width: 2.5),
          ],
          Expanded(
            child: Text(
              ev.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 9.5,
                height: 1.12,
                fontWeight: solid ? FontWeight.w600 : FontWeight.w500,
                color: titleColor,
                decoration: ev.completed ? TextDecoration.lineThrough : null,
              ),
            ),
          ),
        ],
      );
      inner = Column(
        mainAxisAlignment: MainAxisAlignment.center,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: timeAfter
            ? [titleRow, const SizedBox(height: 1), timeRow]
            : [timeRow, const SizedBox(height: 1), titleRow],
      );
    } else if (plan.lines == 2) {
      // 宽列 2 行模式：标题折行，时间位于首行左或右
      inner = Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (!solid) ...[
            Container(
              width: timeAfter ? 2.0 : 4.5,
              height: timeAfter ? 10.0 : 4.5,
              margin: EdgeInsets.only(top: timeAfter ? 1.5 : 3.5),
              decoration: BoxDecoration(
                color: barColor,
                borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
              ),
            ),
            const SizedBox(width: 3),
          ],
          if (!timeAfter) ...[
            Text(
              timeStr,
              style: TextStyle(
                fontSize: 8.5,
                height: 1.2,
                fontWeight: FontWeight.w500,
                color: timeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            const SizedBox(width: 3),
          ],
          Expanded(
            child: Text(
              ev.title,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 9.5,
                height: 1.15,
                fontWeight: solid ? FontWeight.w600 : FontWeight.w500,
                color: titleColor,
                decoration: ev.completed ? TextDecoration.lineThrough : null,
              ),
            ),
          ),
          if (timeAfter) ...[
            const SizedBox(width: 3),
            Text(
              timeStr,
              style: TextStyle(
                fontSize: 8.5,
                height: 1.2,
                fontWeight: FontWeight.w500,
                color: timeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ],
      );
    } else {
      // 单行紧致条
      inner = Row(
        children: [
          if (!solid) ...[
            Container(
              width: 2.0,
              height: 9.0,
              decoration: BoxDecoration(
                color: barColor,
                borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
              ),
            ),
            const SizedBox(width: 2.5),
          ],
          if (showInlineTime && !timeAfter) ...[
            Text(
              timeStr,
              style: TextStyle(
                fontSize: 8.5,
                fontWeight: FontWeight.w500,
                color: timeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            const SizedBox(width: 2.5),
          ],
          Expanded(
            child: Text(
              ev.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 9.5,
                height: 1.1,
                fontWeight: solid ? FontWeight.w600 : FontWeight.w500,
                color: titleColor,
                decoration: ev.completed ? TextDecoration.lineThrough : null,
              ),
            ),
          ),
          if (showInlineTime && timeAfter) ...[
            const SizedBox(width: 2.5),
            Text(
              timeStr,
              style: TextStyle(
                fontSize: 8.5,
                fontWeight: FontWeight.w500,
                color: timeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
          if (showInlineTime &&
              (ev.recurrence.isRecurring || ev.isRecurringException)) ...[
            const SizedBox(width: 2),
            Icon(
              Icons.repeat_rounded,
              size: 8.5,
              color: timeColor.withValues(
                alpha: ev.isRecurringException ? 0.42 : 0.85,
              ),
            ),
          ],
        ],
      );
    }

    final stripWidget = Opacity(
      opacity: opacity,
      child: Container(
        height: plan.height,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(radius),
          border: (isStriped && solid)
              ? Border.all(color: cc.bg.withValues(alpha: 0.55), width: 0.6)
              : (!solid && cellDark)
              ? Border.all(color: cc.border.withValues(alpha: 0.52), width: 0.5)
              : null,
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(radius),
          child: Stack(
            children: [
              Positioned.fill(child: ColoredBox(color: bg)),
              if (isStriped)
                Positioned.fill(
                  child: CustomPaint(
                    painter: DiagonalStripesPainter(
                      stripeColor: solid
                          ? cc.bg.withValues(alpha: 0.28)
                          : barColor.withValues(alpha: cellDark ? 0.22 : 0.14),
                      stripeWidth: 3.2,
                      pitch: 7.5,
                    ),
                  ),
                ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 1),
                child: inner,
              ),
            ],
          ),
        ),
      ),
    );

    return LongPressDraggable<_MonthDragPayload>(
      data: _MonthDragPayload(event: ev, originDay: day),
      onDragStarted: () => HapticFeedback.mediumImpact(),
      feedback: _buildDragFeedbackPill(ev, widget.pal, prefs),
      childWhenDragging: Opacity(opacity: 0.30, child: stripWidget),
      child: stripWidget,
    );
  }

  Widget _buildDragFeedbackPill(
    CalendarEvent ev,
    Day0Palette pal,
    AppPrefs prefs,
  ) {
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    return Material(
      color: Colors.transparent,
      child: Container(
        constraints: const BoxConstraints(maxWidth: 148),
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: solid ? cc.bg : pal.bgElevated,
          borderRadius: BorderRadius.circular(prefs.cardRadius(8.0)),
          border: Border.all(
            color: solid ? cc.border : cc.bar.withValues(alpha: 0.65),
            width: 1.0,
          ),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: pal.dark ? 0.42 : 0.16),
              blurRadius: 14,
              offset: const Offset(0, 5),
            ),
          ],
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (!solid) ...[
              Container(
                width: 3,
                height: 12,
                decoration: BoxDecoration(
                  color: cc.bar,
                  borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
                ),
              ),
              const SizedBox(width: 6),
            ],
            Flexible(
              child: Text(
                ev.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 11.5,
                  fontWeight: FontWeight.w600,
                  color: solid ? cc.title : pal.textPrimary,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// 跨天全天条拖拽包装器：通过 `Listener.onPointerDown` 记录实际按下的列，
/// 使长按拖拽多日全天条时以被抓列对应日期作为 `originDay`，而非固定取首列。
class _AllDaySpanDraggable extends StatefulWidget {
  final CalendarEvent event;
  final List<DateTime> weekDays;
  final int effStart;
  final int effSpan;
  final double colW;
  final double leftInset;
  final Widget feedback;
  final Widget childWhenDragging;
  final Widget child;

  const _AllDaySpanDraggable({
    required this.event,
    required this.weekDays,
    required this.effStart,
    required this.effSpan,
    required this.colW,
    required this.leftInset,
    required this.feedback,
    required this.childWhenDragging,
    required this.child,
  });

  @override
  State<_AllDaySpanDraggable> createState() => _AllDaySpanDraggableState();
}

class _AllDaySpanDraggableState extends State<_AllDaySpanDraggable> {
  int _grabbedRelCol = 0;
  late _MonthDragPayload _payload;

  DateTime _originDayFor(int relCol) {
    final safeRel = relCol.clamp(0, widget.effSpan - 1);
    return widget.weekDays[(widget.effStart + safeRel).clamp(
      0,
      widget.weekDays.length - 1,
    )];
  }

  @override
  void initState() {
    super.initState();
    _payload = _MonthDragPayload(
      event: widget.event,
      originDay: _originDayFor(_grabbedRelCol),
    );
  }

  @override
  void didUpdateWidget(covariant _AllDaySpanDraggable oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.event.id != widget.event.id ||
        oldWidget.effStart != widget.effStart ||
        oldWidget.effSpan != widget.effSpan ||
        oldWidget.weekDays.first != widget.weekDays.first) {
      _grabbedRelCol = 0;
    }
    _payload = _MonthDragPayload(
      event: widget.event,
      originDay: _originDayFor(_grabbedRelCol),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: (e) {
        final relCol = widget.colW > 0
            ? ((e.localPosition.dx + widget.leftInset) / widget.colW)
                  .floor()
                  .clamp(0, widget.effSpan - 1)
            : 0;
        _grabbedRelCol = relCol;
        _payload.originDay = _originDayFor(relCol);
      },
      child: LongPressDraggable<_MonthDragPayload>(
        data: _payload,
        onDragStarted: () => HapticFeedback.mediumImpact(),
        feedback: widget.feedback,
        childWhenDragging: widget.childWhenDragging,
        child: widget.child,
      ),
    );
  }
}

/// 离线无 FFI 桥接（如纯 Dart Widget 测试）时的轻量本地月布局回退。
List<MonthWeekLayout> _buildFallbackMonthWeeks(
  Day0Controller c,
  int year,
  int month,
) {
  final first = DateTime(year, month, 1);
  final last = DateTime(year, month + 1, 0);
  final lead = first.weekday - 1;
  final gridStart = DateTime(year, month, 1 - lead);
  final totalDays = lead + last.day;
  final weeksCount = ((totalDays + 6) ~/ 7).clamp(4, 6);
  final weeks = <MonthWeekLayout>[];

  for (var w = 0; w < weeksCount; w++) {
    final days = List<DateTime>.generate(
      7,
      (i) => DateTime(
        gridStart.year,
        gridStart.month,
        gridStart.day + w * 7 + i,
      ),
    );
    final weekStart = days.first;
    final weekEnd = days.last;

    // 全天跨天条
    final adEvents = <CalendarEvent>[];
    for (final ev in c.visibleEvents) {
      if (!ev.allDay) continue;
      if (ev.recurrence.isRecurring) {
        for (var col = 0; col < 7; col++) {
          if (ev.matchesOccurrence(days[col])) {
            adEvents.add(ev.copyWith(startDate: days[col], endDate: days[col]));
          }
        }
      } else {
        final sd = dateOnly(ev.startDate);
        final ed = dateOnly(ev.endDate).isBefore(sd) ? sd : dateOnly(ev.endDate);
        if (!ed.isBefore(weekStart) && !sd.isAfter(weekEnd)) {
          adEvents.add(ev);
        }
      }
    }

    final laneEnds = <int>[];
    final spans = <AllDaySpan>[];
    for (final ev in adEvents) {
      final sd = dateOnly(ev.startDate);
      final ed = dateOnly(ev.endDate).isBefore(sd) ? sd : dateOnly(ev.endDate);
      final colStart = sd.isBefore(weekStart)
          ? 0
          : DateTime.utc(sd.year, sd.month, sd.day)
                .difference(
                  DateTime.utc(weekStart.year, weekStart.month, weekStart.day),
                )
                .inDays
                .clamp(0, 6);
      final colEnd = ed.isAfter(weekEnd)
          ? 6
          : DateTime.utc(ed.year, ed.month, ed.day)
                .difference(
                  DateTime.utc(weekStart.year, weekStart.month, weekStart.day),
                )
                .inDays
                .clamp(0, 6);
      var lane = 0;
      while (lane < laneEnds.length && laneEnds[lane] >= colStart) {
        lane++;
      }
      if (lane == laneEnds.length) {
        laneEnds.add(colEnd);
      } else {
        laneEnds[lane] = colEnd;
      }
      final totalSpanDays =
          DateTime.utc(ed.year, ed.month, ed.day)
              .difference(DateTime.utc(sd.year, sd.month, sd.day))
              .inDays +
          1;
      spans.add(
        AllDaySpan(
          eventId: ev.id,
          title: ev.title,
          color: ev.color,
          icon: ev.icon,
          solidAccent: ev.solidAccent,
          striped: ev.striped,
          colStart: colStart,
          colSpan: colEnd - colStart + 1,
          lane: lane,
          totalDays: totalSpanDays,
          continuesLeft: sd.isBefore(weekStart),
          continuesRight: ed.isAfter(weekEnd),
        ),
      );
    }

    // 每日定时日程
    final dayTimed = <List<MonthTimedItem>>[];
    for (final d in days) {
      final timed = c
          .eventsForDay(d, sortOrder: c.prefs.monthSortOrder)
          .where((e) => !e.allDay)
          .toList();
      if (c.prefs.focusMask) {
        final primary = <MonthTimedItem>[];
        final sec = <CalendarEvent>[];
        for (final ev in timed) {
          if (ev.secondary) {
            sec.add(ev);
          } else {
            primary.add(MonthTimedItem.event(ev));
          }
        }
        if (sec.isNotEmpty) {
          primary.add(
            MonthTimedItem.secondaryCluster(
              clusterCount: sec.length,
              startMin: sec.first.startMin,
              endMin: sec.last.effectiveEndMin,
            ),
          );
        }
        dayTimed.add(primary);
      } else {
        dayTimed.add([for (final ev in timed) MonthTimedItem.event(ev)]);
      }
    }

    weeks.add(
      MonthWeekLayout(
        days: days,
        allDaySpans: spans,
        allDayLanes: laneEnds.length,
        dayTimed: dayTimed,
      ),
    );
  }
  return weeks;
}

// ───────────────────────── 2. 分屏月视图（紧凑点阵月历 + 当日议程流） ─────────────────────────

/// 边缘返回护栏与多指锁定兼容的 1:1 跟手翻页物理（保证首帧同步拦截边缘滑动与双指手势）。
class _MonthEdgeGuardedPagePhysics extends BouncingScrollPhysics {
  final bool Function() isLocked;

  const _MonthEdgeGuardedPagePhysics({
    required this.isLocked,
    super.parent,
  });

  @override
  _MonthEdgeGuardedPagePhysics applyTo(ScrollPhysics? ancestor) =>
      _MonthEdgeGuardedPagePhysics(
        isLocked: isLocked,
        parent: buildParent(ancestor),
      );

  @override
  bool shouldAcceptUserOffset(ScrollMetrics position) =>
      !isLocked() && super.shouldAcceptUserOffset(position);

  @override
  double applyPhysicsToUserOffset(ScrollMetrics position, double offset) =>
      isLocked() ? 0.0 : super.applyPhysicsToUserOffset(position, offset);

  @override
  Tolerance toleranceFor(ScrollMetrics metrics) {
    final base = super.toleranceFor(metrics);
    if (!isLocked()) return base;
    return Tolerance(
      distance: base.distance,
      time: base.time,
      velocity: double.infinity,
    );
  }
}

class _MonthSplitBody extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;
  final VoidCallback onZoomOutToYear;
  final ValueChanged<DateTime>? onSpatialMorphBegin;
  final void Function(double morphT)? onSpatialMorphUpdate;
  final void Function(double velocity)? onSpatialMorphEnd;
  final ValueListenable<DateTime?>? focalPulseDate;
  final ValueListenable<double>? focalPulseProgress;
  final ValueChanged<bool>? onSplitCollapsedChanged;

  const _MonthSplitBody({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherByDate = const {},
    required this.onZoomOutToYear,
    this.onSpatialMorphBegin,
    this.onSpatialMorphUpdate,
    this.onSpatialMorphEnd,
    this.focalPulseDate,
    this.focalPulseProgress,
    this.onSplitCollapsedChanged,
  });

  @override
  State<_MonthSplitBody> createState() => _MonthSplitBodyState();
}

class _MonthSplitBodyState extends State<_MonthSplitBody> {
  static const int _calBasePage = 10000;
  static const int _dayBasePage = 100000;

  bool _weekCollapsed = false;
  bool _showEnded = false;

  late final DateTime _anchorMonth;
  late final DateTime _anchorWeekMonday;
  late final DateTime _anchorDay;
  late final PageController _calPageCtrl;
  late final PageController _dayPageCtrl;
  late final ScrollPhysics _topPagerPhysics;
  late final ScrollPhysics _bottomPagerPhysics;

  int _calCurrentPage = _calBasePage;
  int _dayCurrentPage = _dayBasePage;
  int _calAnimToken = 0;
  int _dayAnimToken = 0;
  int? _calAnimTargetPage;
  int? _dayAnimTargetPage;
  bool _programmaticCalJump = false;
  bool _programmaticDayJump = false;
  bool _inSyncCalJump = false;
  bool _inSyncDayJump = false;
  bool _calPendingSync = false;
  bool _dayPendingSync = false;
  bool _syncScheduled = false;
  late DateTime _lastSyncedCalDate;
  late DateTime _lastSyncedDayDate;

  // 顶部月历/周条：Android 13–15 边缘预测返回护栏 + 双指捏合（缩小进年视图 / 张开原地空间变形进时间轴）
  final GlobalKey _calGridKey = GlobalKey();
  final Map<int, Offset> _topPointers = {};
  double _pinchStartSpan = 0.0;
  bool _pinchTriggered = false;
  bool _topWasMultiTouch = false;
  bool _topPagerLocked = false;
  bool _morphActive = false;
  double _morphT = 1.0;
  double _morphVelocity = 0.0;
  DateTime? _lastMorphSampleAt;

  // 底部当日议程流：Android 13–15 边缘预测返回护栏 + 多指锁定追踪
  final Map<int, Offset> _bottomPointers = {};
  bool _bottomPagerLocked = false;

  static DateTime _mondayOf(DateTime d) {
    final clean = dateOnly(d);
    return DateTime(clean.year, clean.month, clean.day - (clean.weekday - 1));
  }

  static int _dayDiff(DateTime to, DateTime from) => DateTime.utc(
    to.year,
    to.month,
    to.day,
  ).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

  static int _monthDiff(DateTime from, DateTime to) =>
      (to.year - from.year) * 12 + (to.month - from.month);

  DateTime _monthForPage(int page) =>
      DateTime(_anchorMonth.year, _anchorMonth.month + (page - _calBasePage), 1);

  int _monthPageForDate(DateTime d) =>
      _calBasePage + _monthDiff(_anchorMonth, d);

  DateTime _weekMondayForPage(int page) => DateTime(
    _anchorWeekMonday.year,
    _anchorWeekMonday.month,
    _anchorWeekMonday.day + (page - _calBasePage) * 7,
  );

  int _weekPageForDate(DateTime d) =>
      _calBasePage + (_dayDiff(_mondayOf(d), _anchorWeekMonday) ~/ 7);

  DateTime _dayForPage(int page) => DateTime(
    _anchorDay.year,
    _anchorDay.month,
    _anchorDay.day + (page - _dayBasePage),
  );

  int _dayPageForDate(DateTime d) =>
      _dayBasePage + _dayDiff(dateOnly(d), _anchorDay);

  bool _isTopPagerLocked() => _topPagerLocked;
  bool _isBottomPagerLocked() => _bottomPagerLocked;

  @override
  void initState() {
    super.initState();
    final initial = dateOnly(widget.controller.selectedDate);
    final fm = widget.controller.focusedMonth;
    _anchorMonth = DateTime(fm.year, fm.month, 1);
    _anchorWeekMonday = _mondayOf(initial);
    _anchorDay = initial;
    _lastSyncedCalDate = initial;
    _lastSyncedDayDate = initial;
    _calPageCtrl = PageController(initialPage: _calBasePage);
    _dayPageCtrl = PageController(initialPage: _dayBasePage);
    _topPagerPhysics = _MonthEdgeGuardedPagePhysics(
      isLocked: _isTopPagerLocked,
    );
    _bottomPagerPhysics = _MonthEdgeGuardedPagePhysics(
      isLocked: _isBottomPagerLocked,
    );
    widget.controller.addListener(_onControllerChanged);
  }

  @override
  void didUpdateWidget(covariant _MonthSplitBody oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerChanged);
      widget.controller.addListener(_onControllerChanged);
    }
    final sel = dateOnly(widget.controller.selectedDate);
    if (sel != _lastSyncedCalDate || sel != _lastSyncedDayDate) {
      _scheduleSyncIfNeeded();
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerChanged);
    _calPageCtrl.dispose();
    _dayPageCtrl.dispose();
    super.dispose();
  }

  void _onControllerChanged() {
    if (!mounted) return;
    setState(() {});
    final sel = dateOnly(widget.controller.selectedDate);
    if (sel != _lastSyncedCalDate || sel != _lastSyncedDayDate) {
      _scheduleSyncIfNeeded();
    }
  }

  void _scheduleSyncIfNeeded() {
    final sel = dateOnly(widget.controller.selectedDate);
    final needCal = sel != _lastSyncedCalDate || _calPendingSync;
    final needDay = sel != _lastSyncedDayDate || _dayPendingSync;
    if (!needCal && !needDay) return;

    var canRunNow = false;
    if (needCal) {
      if (_topPointers.isNotEmpty) {
        _calPendingSync = true;
      } else {
        canRunNow = true;
      }
    }
    if (needDay) {
      if (_bottomPointers.isNotEmpty) {
        _dayPendingSync = true;
      } else {
        canRunNow = true;
      }
    }
    if (!canRunNow || _syncScheduled) return;
    _syncScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _syncScheduled = false;
      _syncPagersToSelectedDate();
    });
  }

  void _syncPagersToSelectedDate() {
    if (!mounted) return;
    final sel = dateOnly(widget.controller.selectedDate);
    final reduce = day0ReduceMotion(context);

    // 1. 同步顶部月历/周条翻页器
    if (!_calPageCtrl.hasClients || _topPointers.isNotEmpty) {
      if (sel != _lastSyncedCalDate) {
        _calPendingSync = true;
      }
    } else {
      _calPendingSync = false;
      final targetCalPage = _weekCollapsed
          ? _weekPageForDate(sel)
          : _monthPageForDate(sel);
      if (_calAnimTargetPage == targetCalPage) {
        _lastSyncedCalDate = sel;
      } else {
        final liveCalPage = _calPageCtrl.page?.round() ?? _calCurrentPage;
        if (liveCalPage != targetCalPage || _calAnimTargetPage != null) {
          final dist = (targetCalPage - liveCalPage).abs();
          final token = ++_calAnimToken;
          _programmaticCalJump = true;
          _calCurrentPage = targetCalPage;
          _lastSyncedCalDate = sel;
          if (dist <= 1 && !reduce) {
            _calAnimTargetPage = targetCalPage;
            _calPageCtrl
                .animateToPage(
                  targetCalPage,
                  duration: kDay0DurationControl,
                  curve: kDay0CurveOut,
                )
                .whenComplete(() {
                  if (_calAnimToken == token) {
                    _calAnimTargetPage = null;
                    _programmaticCalJump = false;
                  }
                });
          } else {
            _calAnimTargetPage = targetCalPage;
            _inSyncCalJump = true;
            try {
              _calPageCtrl.jumpToPage(targetCalPage);
            } finally {
              _inSyncCalJump = false;
            }
            if (_calAnimToken == token) {
              _calAnimTargetPage = null;
              _programmaticCalJump = false;
            }
          }
        } else {
          _calCurrentPage = targetCalPage;
          _lastSyncedCalDate = sel;
        }
      }
    }

    // 2. 同步底部 ±1 天议程翻页器
    if (!_dayPageCtrl.hasClients || _bottomPointers.isNotEmpty) {
      if (sel != _lastSyncedDayDate) {
        _dayPendingSync = true;
      }
    } else {
      _dayPendingSync = false;
      final targetDayPage = _dayPageForDate(sel);
      if (_dayAnimTargetPage == targetDayPage) {
        _lastSyncedDayDate = sel;
      } else {
        final liveDayPage = _dayPageCtrl.page?.round() ?? _dayCurrentPage;
        if (liveDayPage != targetDayPage || _dayAnimTargetPage != null) {
          final dist = (targetDayPage - liveDayPage).abs();
          final token = ++_dayAnimToken;
          _programmaticDayJump = true;
          _dayCurrentPage = targetDayPage;
          _lastSyncedDayDate = sel;
          if (dist <= 3 && !reduce) {
            _dayAnimTargetPage = targetDayPage;
            _dayPageCtrl
                .animateToPage(
                  targetDayPage,
                  duration: kDay0DurationControl,
                  curve: kDay0CurveOut,
                )
                .whenComplete(() {
                  if (_dayAnimToken == token) {
                    _dayAnimTargetPage = null;
                    _programmaticDayJump = false;
                  }
                });
          } else {
            _dayAnimTargetPage = targetDayPage;
            _inSyncDayJump = true;
            try {
              _dayPageCtrl.jumpToPage(targetDayPage);
            } finally {
              _inSyncDayJump = false;
            }
            if (_dayAnimToken == token) {
              _dayAnimTargetPage = null;
              _programmaticDayJump = false;
            }
          }
        } else {
          _dayCurrentPage = targetDayPage;
          _lastSyncedDayDate = sel;
        }
      }
    }
  }

  DateTime _dateForCalPage(int page, DateTime refDate) {
    if (_weekCollapsed) {
      final weekMonday = _weekMondayForPage(page);
      final weekdayOffset = refDate.weekday - 1;
      return DateTime(
        weekMonday.year,
        weekMonday.month,
        weekMonday.day + weekdayOffset,
      );
    }
    final nextMonth = _monthForPage(page);
    final daysInNewMonth = DateTime(nextMonth.year, nextMonth.month + 1, 0).day;
    final clampedDay = math.min(refDate.day, daysInNewMonth);
    return DateTime(nextMonth.year, nextMonth.month, clampedDay);
  }

  bool _handleCalScrollEnd(ScrollEndNotification n) {
    if (n.metrics.axis != Axis.horizontal) return false;
    if (_inSyncCalJump || !_calPageCtrl.hasClients) return false;
    final settledPage = _calPageCtrl.page?.round();
    if (settledPage == null) return false;
    if (_programmaticCalJump) {
      if (_calAnimTargetPage == settledPage) {
        _calCurrentPage = settledPage;
        _calAnimTargetPage = null;
        _programmaticCalJump = false;
        return false;
      }
      _calAnimToken++;
      _calAnimTargetPage = null;
      _programmaticCalJump = false;
    }
    _calCurrentPage = settledPage;
    final c = widget.controller;
    final sel = dateOnly(c.selectedDate);
    final expectedPage = _weekCollapsed
        ? _weekPageForDate(sel)
        : _monthPageForDate(sel);
    if (settledPage == expectedPage) return false;
    final nextDate = _dateForCalPage(settledPage, sel);
    if (nextDate == sel) return false;
    _lastSyncedCalDate = nextDate;
    c.selectDate(nextDate);
    return false;
  }

  bool _handleDayScrollEnd(ScrollEndNotification n) {
    if (n.metrics.axis != Axis.horizontal) return false;
    if (_inSyncDayJump || !_dayPageCtrl.hasClients) return false;
    final settledPage = _dayPageCtrl.page?.round();
    if (settledPage == null) return false;
    if (_programmaticDayJump) {
      if (_dayAnimTargetPage == settledPage) {
        _dayCurrentPage = settledPage;
        _dayAnimTargetPage = null;
        _programmaticDayJump = false;
        return false;
      }
      _dayAnimToken++;
      _dayAnimTargetPage = null;
      _programmaticDayJump = false;
    }
    _dayCurrentPage = settledPage;
    final c = widget.controller;
    final sel = dateOnly(c.selectedDate);
    final nextDay = _dayForPage(settledPage);
    if (nextDay == sel) return false;
    _lastSyncedDayDate = nextDay;
    c.selectDate(nextDay);
    return false;
  }

  void _setWeekCollapsed(bool collapsed) {
    if (_weekCollapsed == collapsed) return;
    HapticFeedback.selectionClick();
    final sel = dateOnly(widget.controller.selectedDate);
    final targetPage = collapsed
        ? _weekPageForDate(sel)
        : _monthPageForDate(sel);
    _calAnimToken++;
    _calAnimTargetPage = null;
    _programmaticCalJump = true;
    _calCurrentPage = targetPage;
    _lastSyncedCalDate = sel;
    _calPendingSync = false;
    setState(() => _weekCollapsed = collapsed);
    widget.onSplitCollapsedChanged?.call(collapsed);
    if (_calPageCtrl.hasClients) {
      _inSyncCalJump = true;
      try {
        _calPageCtrl.jumpToPage(targetPage);
      } finally {
        _inSyncCalJump = false;
      }
    }
    _programmaticCalJump = false;
  }

  List<DateTime> _monthCells(DateTime month) {
    final first = DateTime(month.year, month.month, 1);
    final lead = first.weekday - 1; // 周一起始
    return List<DateTime>.generate(
      42,
      (i) => DateTime(month.year, month.month, 1 - lead + i),
    );
  }

  List<DateTime> _weekCellsFromMonday(DateTime weekMonday) =>
      List<DateTime>.generate(
        7,
        (i) => DateTime(weekMonday.year, weekMonday.month, weekMonday.day + i),
      );

  DailyWeather? _weatherForDay(DateTime day) {
    if (!widget.controller.prefs.weatherEnabled) return null;
    final today = widget.controller.today;
    final diff = _dayDiff(day, today);
    if (diff < 0 || diff > 6) return null;
    return widget.weatherByDate[formatIsoDate(day)];
  }

  DateTime _focalDayFromGlobalMidpoint(Offset globalMidpoint) {
    final fallback = dateOnly(widget.controller.selectedDate);
    final ctx = _calGridKey.currentContext;
    if (ctx == null) return fallback;
    final box = ctx.findRenderObject();
    if (box is! RenderBox ||
        !box.hasSize ||
        box.size.width <= 24.0 ||
        box.size.height <= 0.0) {
      return fallback;
    }
    final local = box.globalToLocal(globalMidpoint);
    final innerW = box.size.width - 24.0;
    final col = (((local.dx - 12.0) / innerW) * 7.0).floor().clamp(0, 6);
    final livePage = _calPageCtrl.hasClients
        ? (_calPageCtrl.page?.round() ?? _calCurrentPage)
        : _calCurrentPage;
    if (_weekCollapsed) {
      final monday = _weekMondayForPage(livePage);
      return DateTime(monday.year, monday.month, monday.day + col);
    }
    final monthStart = _monthForPage(livePage);
    final first = DateTime(monthStart.year, monthStart.month, 1);
    final lead = first.weekday - 1;
    final gridStart = DateTime(monthStart.year, monthStart.month, 1 - lead);
    final row = ((local.dy / box.size.height) * 6.0).floor().clamp(0, 5);
    return DateTime(
      gridStart.year,
      gridStart.month,
      gridStart.day + row * 7 + col,
    );
  }

  void _onTopPointerDown(
    PointerDownEvent e, {
    required double width,
    required double leftGuard,
    required double rightGuard,
  }) {
    _topPointers[e.pointer] = e.position;
    if (_topPointers.length == 1) {
      _topWasMultiTouch = false;
    } else if (_topPointers.length >= 2) {
      _topWasMultiTouch = true;
    }
    if (_topPointers.length == 2) {
      final pts = _topPointers.values.toList(growable: false);
      _pinchStartSpan = (pts[0] - pts[1]).distance;
      _pinchTriggered = false;
      _morphActive = false;
      _morphT = 1.0;
      _morphVelocity = 0.0;
      _lastMorphSampleAt = null;
    }
    final inEdge =
        e.localPosition.dx < leftGuard ||
        e.localPosition.dx > width - rightGuard;
    final nextLock = _topPagerLocked || inEdge || _topPointers.length >= 2;
    if (nextLock != _topPagerLocked) {
      setState(() => _topPagerLocked = nextLock);
    }
  }

  void _onTopPointerMove(PointerMoveEvent e) {
    if (!_topPointers.containsKey(e.pointer)) return;
    _topPointers[e.pointer] = e.position;
    if (_topPointers.length == 2 && _pinchStartSpan > 24.0) {
      final pts = _topPointers.values.toList(growable: false);
      final span = (pts[0] - pts[1]).distance;
      final scale = span / _pinchStartSpan;

      if (_morphActive) {
        final nextT = (1.0 - ((scale - 1.04) / 0.70)).clamp(0.0, 1.0);
        final now = DateTime.now();
        if (_lastMorphSampleAt != null) {
          final dt = now.difference(_lastMorphSampleAt!).inMicroseconds / 1e6;
          if (dt > 0.002 && dt < 0.12) {
            final instVel = (nextT - _morphT) / dt;
            _morphVelocity = _morphVelocity * 0.55 + instVel * 0.45;
          }
        }
        _lastMorphSampleAt = now;
        _morphT = nextT;
        widget.onSpatialMorphUpdate?.call(nextT);
        return;
      }

      if (!_pinchTriggered) {
        if (scale < 0.82) {
          _pinchTriggered = true;
          HapticFeedback.selectionClick();
          widget.onZoomOutToYear();
        } else if (scale > 1.04 && widget.onSpatialMorphBegin != null) {
          _morphActive = true;
          _morphT = 1.0;
          _morphVelocity = 0.0;
          _lastMorphSampleAt = DateTime.now();
          final midpoint = (pts[0] + pts[1]) * 0.5;
          final focalDay = _focalDayFromGlobalMidpoint(midpoint);
          HapticFeedback.selectionClick();
          widget.onSpatialMorphBegin!(focalDay);
          final nextT = (1.0 - ((scale - 1.04) / 0.70)).clamp(0.0, 1.0);
          _morphT = nextT;
          widget.onSpatialMorphUpdate?.call(nextT);
        }
      }
    }
  }

  void _onTopPointerUpOrCancel(PointerEvent e) {
    _topPointers.remove(e.pointer);
    if (_morphActive && _topPointers.length < 2) {
      final vel = _morphVelocity;
      _morphActive = false;
      _morphVelocity = 0.0;
      _morphT = 1.0;
      _lastMorphSampleAt = null;
      widget.onSpatialMorphEnd?.call(vel);
    }
    if (_topPointers.isEmpty) {
      _pinchTriggered = false;
      _pinchStartSpan = 0.0;
      if (_topPagerLocked && mounted) {
        setState(() => _topPagerLocked = false);
      }
      if (_calPendingSync) {
        _scheduleSyncIfNeeded();
      }
    }
  }

  void _onBottomPointerDown(
    PointerDownEvent e, {
    required double width,
    required double leftGuard,
    required double rightGuard,
  }) {
    _bottomPointers[e.pointer] = e.position;
    final inEdge =
        e.localPosition.dx < leftGuard ||
        e.localPosition.dx > width - rightGuard;
    final nextLock =
        _bottomPagerLocked || inEdge || _bottomPointers.length >= 2;
    if (nextLock != _bottomPagerLocked) {
      setState(() => _bottomPagerLocked = nextLock);
    }
  }

  void _onBottomPointerUpOrCancel(PointerEvent e) {
    _bottomPointers.remove(e.pointer);
    if (_bottomPointers.isEmpty) {
      if (_bottomPagerLocked && mounted) {
        setState(() => _bottomPagerLocked = false);
      }
      if (_dayPendingSync) {
        _scheduleSyncIfNeeded();
      }
    }
  }

  Widget _buildCalendarPage({
    required BuildContext context,
    required int page,
    required Day0Palette pal,
    required UiText txt,
    required bool reduce,
  }) {
    final c = widget.controller;
    final prefs = c.prefs;
    final toggled = pal.toggledCellSurface();
    final DateTime? pageMonth = _weekCollapsed ? null : _monthForPage(page);
    final cells = _weekCollapsed
        ? _weekCellsFromMonday(_weekMondayForPage(page))
        : _monthCells(pageMonth!);

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12),
      child: GridView.builder(
        padding: EdgeInsets.zero,
        physics: const NeverScrollableScrollPhysics(),
        gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: 7,
          mainAxisExtent: 44,
        ),
        itemCount: cells.length,
        itemBuilder: (context, idx) {
          final d = cells[idx];
          final inMonth =
              _weekCollapsed ||
              (d.year == pageMonth!.year && d.month == pageMonth.month);
          final isToday = d == c.today;
          final isSelected = d == c.selectedDate;
          final isDarkCell = prefs.isMonthDarkDay(d);
          final cellPal = isDarkCell ? toggled.cardPalette : pal;
          final dayIconKey = prefs.dayIconFor(d);
          final dayIcon = dayIconKey != null ? lookupDayIcon(dayIconKey) : null;
          final cellWeather = dayIcon == null ? _weatherForDay(d) : null;
          final cellWeatherVis = cellWeather != null
              ? weatherIconAndColor(cellWeather.kind, cellPal.dark)
              : null;
          final dayEvents = c.eventsForDay(d, applyFocusMask: true);
          final dots = <Color>[];
          for (final ev in dayEvents) {
            dots.add(
              cellPal
                  .cardStyled(
                    ev.color,
                    prefs.cardStyle,
                    solidAccent: ev.solidAccent,
                  )
                  .bar,
            );
            if (dots.length == 4) break;
          }

          return GestureDetector(
            key: inMonth ? ValueKey('month-cell-${formatIsoDate(d)}') : null,
            behavior: HitTestBehavior.opaque,
            onTap: () {
              HapticFeedback.selectionClick();
              c.selectDate(d);
            },
            onLongPress: () {
              HapticFeedback.mediumImpact();
              c.selectDate(d);
              showDayMarkerSheet(
                context,
                controller: c,
                pal: pal,
                txt: txt,
                day: d,
                allowDarkCell: true,
              );
            },
            child: AnimatedContainer(
              duration: reduce
                  ? Duration.zero
                  : const Duration(milliseconds: 240),
              curve: kDay0CurveOut,
              margin: const EdgeInsets.all(1.5),
              decoration: BoxDecoration(
                color: isDarkCell ? toggled.cellBg : Colors.transparent,
                borderRadius: BorderRadius.circular(10),
              ),
              child: Stack(
                alignment: Alignment.center,
                children: [
                  if (widget.focalPulseDate != null &&
                      widget.focalPulseProgress != null)
                    Positioned.fill(
                      child: IgnorePointer(
                        child: AnimatedBuilder(
                          animation: Listenable.merge([
                            widget.focalPulseDate!,
                            widget.focalPulseProgress!,
                          ]),
                          builder: (context, _) {
                            final pd = widget.focalPulseDate!.value;
                            final pv = widget.focalPulseProgress!.value;
                            if (pd == null ||
                                pv <= 0.01 ||
                                dateOnly(pd) != dateOnly(d)) {
                              return const SizedBox.shrink();
                            }
                            return DecoratedBox(
                              decoration: BoxDecoration(
                                color: cellPal.todayBadgeBg.withValues(
                                  alpha: (cellPal.dark ? 0.22 : 0.14) * pv,
                                ),
                                borderRadius: BorderRadius.circular(10),
                                border: Border.all(
                                  color: cellPal.todayBadgeBg.withValues(
                                    alpha: (cellPal.dark ? 0.72 : 0.56) * pv,
                                  ),
                                  width: 1.5,
                                ),
                              ),
                            );
                          },
                        ),
                      ),
                    ),
                  Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      AnimatedContainer(
                        duration: reduce
                            ? Duration.zero
                            : const Duration(milliseconds: 160),
                        width: 26,
                        height: 26,
                        alignment: Alignment.center,
                        decoration: BoxDecoration(
                          color: isToday
                              ? cellPal.todayBadgeBg
                              : isSelected
                              ? cellPal.textPrimary
                              : Colors.transparent,
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          '${d.day}',
                          style: TextStyle(
                            fontSize: 12.5,
                            fontWeight: isToday || isSelected
                                ? FontWeight.w700
                                : FontWeight.w500,
                            color: isToday
                                ? cellPal.todayBadgeFg
                                : isSelected
                                ? cellPal.bgWindow
                                : inMonth
                                ? cellPal.textPrimary
                                : cellPal.textMuted.withValues(alpha: 0.45),
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      const SizedBox(height: 3),
                      SizedBox(
                        height: 5,
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            for (final dot in dots)
                              Container(
                                width: 4.5,
                                height: 4.5,
                                margin: const EdgeInsets.symmetric(
                                  horizontal: 1,
                                ),
                                decoration: BoxDecoration(
                                  color: dot,
                                  shape: BoxShape.circle,
                                ),
                              ),
                          ],
                        ),
                      ),
                    ],
                  ),
                  if (dayIcon != null)
                    Positioned(
                      top: 2,
                      right: 3,
                      child: Icon(
                        dayIcon,
                        size: 8.5,
                        color: cellPal.todayBadgeBg,
                      ),
                    )
                  else if (cellWeatherVis != null)
                    Positioned(
                      top: 2,
                      right: 3,
                      child: Icon(
                        cellWeatherVis.icon,
                        size: 8.5,
                        color: cellWeatherVis.color,
                      ),
                    ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final prefs = c.prefs;
    final reduce = day0ReduceMotion(context);
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final sysInsets = MediaQuery.systemGestureInsetsOf(context);
    final leftGuard = math.max(24.0, sysInsets.left);
    final rightGuard = math.max(24.0, sysInsets.right);
    final agendaBottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 22.0,
    );
    final wkHeaders = prefs.lang == AppLang.zh
        ? const ['一', '二', '三', '四', '五', '六', '日']
        : const ['月', '火', '水', '木', '金', '土', '日'];

    final sel = dateOnly(c.selectedDate);
    if (sel != _lastSyncedCalDate || sel != _lastSyncedDayDate) {
      _scheduleSyncIfNeeded();
    }

    return Column(
      children: [
        // 上半区：1:1 跟手翻月/翻周的可折叠点阵月历（含边缘返回护栏、双指捏合缩小至年视图与深浅色格）
        LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth;
            return Listener(
              behavior: HitTestBehavior.translucent,
              onPointerDown: (e) => _onTopPointerDown(
                e,
                width: width,
                leftGuard: leftGuard,
                rightGuard: rightGuard,
              ),
              onPointerMove: _onTopPointerMove,
              onPointerUp: _onTopPointerUpOrCancel,
              onPointerCancel: _onTopPointerUpOrCancel,
              child: GestureDetector(
                onVerticalDragEnd: (details) {
                  if (_topWasMultiTouch || _topPointers.length >= 2) return;
                  final vy = details.primaryVelocity ?? 0;
                  if (vy < -180 && !_weekCollapsed) {
                    _setWeekCollapsed(true);
                  } else if (vy > 180 && _weekCollapsed) {
                    _setWeekCollapsed(false);
                  }
                },
                child: Container(
                  color: pal.bgWindow,
                  padding: const EdgeInsets.only(top: 6, bottom: 4),
                  child: Column(
                    children: [
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        child: Row(
                          children: [
                            for (final w in wkHeaders)
                              Expanded(
                                child: Center(
                                  child: Text(
                                    w,
                                    style: TextStyle(
                                      fontSize: 11,
                                      fontWeight: FontWeight.w500,
                                      color: pal.textMuted,
                                    ),
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ),
                      const SizedBox(height: 6),
                      AnimatedContainer(
                        key: _calGridKey,
                        height: _weekCollapsed ? 44.0 : 264.0,
                        duration: reduce
                            ? Duration.zero
                            : const Duration(milliseconds: 260),
                        curve: kDay0CurveOut,
                        child: NotificationListener<ScrollNotification>(
                          onNotification: (n) {
                            if (n.metrics.axis == Axis.horizontal &&
                                n is ScrollStartNotification &&
                                n.dragDetails != null) {
                              _programmaticCalJump = false;
                              _calAnimTargetPage = null;
                              _calAnimToken++;
                            }
                            return false;
                          },
                          child: NotificationListener<ScrollEndNotification>(
                            onNotification: _handleCalScrollEnd,
                            child: PageView.builder(
                              key: const ValueKey('split-calendar-pager'),
                              controller: _calPageCtrl,
                              physics: _topPagerLocked
                                  ? const NeverScrollableScrollPhysics()
                                  : _topPagerPhysics,
                              onPageChanged: (page) {
                                _calCurrentPage = page;
                                if (_programmaticCalJump) return;
                                final sel = dateOnly(c.selectedDate);
                                final nextDate = _dateForCalPage(page, sel);
                                if (nextDate == sel) return;
                                HapticFeedback.selectionClick();
                                _lastSyncedCalDate = nextDate;
                                c.selectDate(nextDate);
                              },
                              itemBuilder: (context, page) =>
                                  _buildCalendarPage(
                                    context: context,
                                    page: page,
                                    pal: pal,
                                    txt: txt,
                                    reduce: reduce,
                                  ),
                            ),
                          ),
                        ),
                      ),
                      // 极简拖拽把手（点一下切换月/周折叠）
                      GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () => _setWeekCollapsed(!_weekCollapsed),
                        child: Padding(
                          padding: const EdgeInsets.only(top: 4, bottom: 6),
                          child: Container(
                            width: 34,
                            height: 3.5,
                            decoration: BoxDecoration(
                              color: pal.border,
                              borderRadius: BorderRadius.circular(999),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        ),
        Divider(height: 1, thickness: 0.7, color: pal.gridLine),
        // 下半区：1:1 跟手 ±1 天当日极简议程流（含边缘返回护栏）
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final width = constraints.maxWidth;
              return Listener(
                behavior: HitTestBehavior.translucent,
                onPointerDown: (e) => _onBottomPointerDown(
                  e,
                  width: width,
                  leftGuard: leftGuard,
                  rightGuard: rightGuard,
                ),
                onPointerUp: _onBottomPointerUpOrCancel,
                onPointerCancel: _onBottomPointerUpOrCancel,
                child: NotificationListener<ScrollNotification>(
                  onNotification: (n) {
                    if (n.metrics.axis == Axis.horizontal &&
                        n is ScrollStartNotification &&
                        n.dragDetails != null) {
                      _programmaticDayJump = false;
                      _dayAnimTargetPage = null;
                      _dayAnimToken++;
                    }
                    return false;
                  },
                  child: NotificationListener<ScrollEndNotification>(
                    onNotification: _handleDayScrollEnd,
                    child: PageView.builder(
                      key: const ValueKey('split-agenda-pager'),
                      controller: _dayPageCtrl,
                      physics: _bottomPagerLocked
                          ? const NeverScrollableScrollPhysics()
                          : _bottomPagerPhysics,
                      onPageChanged: (page) {
                        _dayCurrentPage = page;
                        if (_programmaticDayJump) return;
                        final nextDay = _dayForPage(page);
                        if (nextDay == dateOnly(c.selectedDate)) return;
                        HapticFeedback.selectionClick();
                        _lastSyncedDayDate = nextDay;
                        c.selectDate(nextDay);
                      },
                      itemBuilder: (context, page) {
                        final pageDay = _dayForPage(page);
                        return SingleChildScrollView(
                          key: PageStorageKey(
                            'split-agenda-${formatIsoDate(pageDay)}',
                          ),
                          physics: const BouncingScrollPhysics(
                            parent: AlwaysScrollableScrollPhysics(),
                          ),
                          padding: EdgeInsets.fromLTRB(
                            16,
                            14,
                            16,
                            agendaBottomPad,
                          ),
                          child: DayAgendaSection(
                            day: pageDay,
                            controller: c,
                            pal: pal,
                            txt: txt,
                            weatherByDate: widget.weatherByDate,
                            showEndedToday: _showEnded,
                            onToggleEnded: () =>
                                setState(() => _showEnded = !_showEnded),
                          ),
                        );
                      },
                    ),
                  ),
                ),
              );
            },
          ),
        ),
      ],
    );
  }
}

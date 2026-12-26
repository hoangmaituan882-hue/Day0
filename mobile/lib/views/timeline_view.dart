import 'dart:async';
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../sheets/recurring_scope_sheet.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import 'liquid_time_pill.dart';
import 'widgets/event_card_visuals.dart';

/// 复刻 Calico 手机端时间轴核心交互：
/// 1. 纵向双指捏合缩放小时高度（24–108 px/h）+ 实时语义 LOD 灰卡合并/拆开
/// 2. 横向双指捏合连续切换 1–7 天 + 线性马达轻震 + 列头 3 档响应式变形 + 窄列智能聚合
/// 3. 滚动自动收隐底部导航层（最大化视野）
/// 4. 柔和 / 色块 / 混搭 / 斜纹卡片 + 24–28h 深夜延展 + 行程/准备时间帽顶部拖拽 + 自然语言候选时段直选
class Day0TimelineView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;
  final void Function(DateTime date, int startMin, int endMin) onCreateAtSlot;
  final void Function(DateTime day, Offset globalPos)? onDayHeaderLongPress;
  final ValueChanged<DateTime>? onSpatialMorphBegin;
  final void Function(double morphT)? onSpatialMorphUpdate;
  final void Function(double velocity)? onSpatialMorphEnd;
  final ValueListenable<DateTime?>? focalPulseDate;
  final ValueListenable<double>? focalPulseProgress;

  const Day0TimelineView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherByDate = const {},
    required this.onCreateAtSlot,
    this.onDayHeaderLongPress,
    this.onSpatialMorphBegin,
    this.onSpatialMorphUpdate,
    this.onSpatialMorphEnd,
    this.focalPulseDate,
    this.focalPulseProgress,
  });

  @override
  State<Day0TimelineView> createState() => _Day0TimelineViewState();
}

enum _CardDragKind { move, resizeBottom, resizePrep }

class _ActiveCardDrag {
  final CalendarEvent original;
  final DateTime originDay;
  final _CardDragKind kind;
  DateTime targetDay;
  int targetStartMin;
  int targetEndMin;
  int targetPrepMins;

  _ActiveCardDrag({
    required this.original,
    required this.originDay,
    required this.kind,
    required this.targetDay,
    required this.targetStartMin,
    required this.targetEndMin,
    required this.targetPrepMins,
  });

  bool get isResizeBottom => kind == _CardDragKind.resizeBottom;
  bool get isResizePrep => kind == _CardDragKind.resizePrep;

  int get anchorMin => switch (kind) {
    _CardDragKind.resizeBottom => targetEndMin,
    _CardDragKind.resizePrep =>
      (targetStartMin - targetPrepMins).clamp(0, maxDayEndMins),
    _CardDragKind.move => targetStartMin,
  };
}

enum _PinchAxis { undecided, horizontalDays, verticalDensity, spatialMorph }

class _TimelineStBlock {
  final StBlock block;
  final int displayStartMin;
  final int displayEndMin;

  const _TimelineStBlock({
    required this.block,
    required this.displayStartMin,
    required this.displayEndMin,
  });
}

class _Day0TimelineViewState extends State<Day0TimelineView>
    with TickerProviderStateMixin {
  static const double _gutterW = 48.0;
  static const double _pillFullW = 44.0;
  static const double _pillFullH = 21.0;
  static const double _minHourH = 24.0;
  static const double _maxHourH = 108.0;
  static const double _defaultHourH = 62.0;
  double _currentBottomPad = 120.0;

  late final ScrollController _scrollCtrl;
  late final AnimationController _pillLaunchCtrl;
  late final AnimationController _pillRetractCtrl;
  late final AnimationController _densitySpringCtrl;
  late final Ticker _springTicker;
  Duration _lastSpringElapsed = Duration.zero;

  // 原始多指双指捏合状态（绕开 SingleChildScrollView 垂直手势竞技场劫持，1:1 丝滑跟手）
  final Map<int, Offset> _activePointers = {};
  final Map<int, Offset> _activeLocalPointers = {};
  bool _pinchActive = false;
  bool _wasMultiTouch = false;
  _PinchAxis _pinchAxis = _PinchAxis.undecided;
  double _liveHourH = _defaultHourH;
  double _pinchStartHourH = _defaultHourH;
  double _pinchStartSpan = 100.0;
  double _pinchStartDx = 0.0;
  double _pinchStartDy = 0.0;
  double _pinchFocalHour = 9.0;
  double _pinchFocalLocalY = 200.0;
  double _pinchVelocityH = 0.0;
  DateTime? _lastPinchSampleAt;
  int _pinchStartDays = 1;
  bool _pinchWasClustered = false;
  bool _pinchPassedDefault = false;
  bool _pinchHitEdge = false;
  bool _springAnchorFocal = false;
  int _densityAnimToken = 0;
  double? _pendingAnchorScroll;
  double _morphStartSpan = 100.0;
  double _morphT = 0.0;
  double _morphVelocity = 0.0;
  DateTime? _lastMorphSampleAt;
  bool _morphFromHorizontal = false;
  double _lastGridW = 300.0;
  String? _zoomHudText;
  bool _zoomHudIsDensity = false;
  Timer? _hudTimer;
  double _lastScrollOffset = 0.0;
  double _horizSwipeAccum = 0.0;

  // 直接拖拽 / 底边拉长时长 / 顶帽调节准备时长 + 液态时间胶囊状态
  _ActiveCardDrag? _cardDrag;
  int? _dragPointer;
  Offset? _dragStartGlobal;
  List<DateTime> _lastDisplayDays = const [];
  String? _lastMovedEventId;
  double _dragOriginStartY = 0.0;
  double _dragOriginEndY = 0.0;
  double _dragOriginPrepY = 0.0;
  double _resizeAccumDy = 0.0;
  int _dragOriginColIdx = 0;
  double _lastColW = 300.0;

  // 液态胶囊飞行与实时弹簧追踪（让分列跨滑时液态颈实时拉断与重融）
  Offset _launchFrom = Offset.zero;
  Offset _livePillPos = Offset.zero;
  Offset _targetCardAnchor = Offset.zero;
  Offset _animCardAnchor = Offset.zero;
  Offset _lastCardTopLeft = Offset.zero;
  double _targetPillY = 0.0;
  double _animPillY = 0.0;
  double? _activeCardTop;
  double? _activeCardBot;
  bool _activeCardIsSolid = false;
  bool _activeCardTranslucentEdge = false;
  Offset _retractFrom = Offset.zero;
  Offset _retractTo = Offset.zero;
  int _retractMinutes = 0;
  CalendarColor _retractColor = CalendarColor.mint;
  bool _retractSolidAccent = false;
  bool _retractIsSolid = false;
  bool _retractTranslucentEdge = false;
  double? _retractCardTop;
  double? _retractCardBot;
  String? _retractEventId;
  Map<String, List<_TimelineStBlock>> _lastCompareStBlocks = const {};

  static ({double eventTrackW, double gap, double stTrackW, bool isDualTrack})
  _columnTrackMetrics({required double colW, required double colCompareT}) {
    final isDualTrack = colW >= 120.0;
    if (colCompareT <= 0.0) {
      return (
        eventTrackW: colW,
        gap: 0.0,
        stTrackW: 0.0,
        isDualTrack: isDualTrack,
      );
    }
    if (isDualTrack) {
      final eventTrackW = lerpDouble(colW, colW * 0.54, colCompareT)!;
      final gap = 3.0 * colCompareT;
      final stTrackW = (colW - eventTrackW - gap).clamp(0.0, colW);
      return (
        eventTrackW: eventTrackW,
        gap: gap,
        stTrackW: stTrackW,
        isDualTrack: true,
      );
    }
    final ribbonW = lerpDouble(
      0.0,
      (colW * 0.14).clamp(8.0, 14.0),
      colCompareT,
    )!;
    final gap = ribbonW > 0.0 ? 2.0 : 0.0;
    final eventTrackW = (colW - ribbonW - gap).clamp(18.0, colW);
    return (
      eventTrackW: eventTrackW,
      gap: gap,
      stTrackW: ribbonW,
      isDualTrack: false,
    );
  }

  static bool _isStBlockSelected(StBlock blk, StInspectorItem? peek) {
    if (peek == null) return false;
    final start = blk.startMin.clamp(0, 24 * 60 - 1);
    final end = blk.endMin.clamp(start + 1, 24 * 60);
    return dateOnly(peek.date) == dateOnly(blk.date) &&
        peek.startMin == start &&
        peek.endMin == end;
  }

  static ({double top, double height}) _computeStBlockGeom({
    required _TimelineStBlock entry,
    required int? nextDisplayStartMin,
    required double hourH,
    required bool isDualTrack,
  }) {
    final startY = (entry.displayStartMin / 60.0) * hourH;
    final endY =
        (math.max(entry.displayEndMin, entry.displayStartMin + 1) / 60.0) *
        hourH;
    final spanPx = math.max(endY - startY, 2.0);
    final vGap = spanPx < 18.0 ? 0.5 : 1.0;
    final top = startY + vGap;
    final rawH = math.max(spanPx - vGap * 2.0, 2.5);
    final maxNonOverlap = nextDisplayStartMin != null
        ? math.max(
            (nextDisplayStartMin / 60.0) * hourH -
                top -
                (spanPx < 18.0 ? 0.75 : 1.25),
            2.0,
          )
        : double.infinity;
    final minH = isDualTrack
        ? (rawH >= 14.5 ? 18.0 : math.max(rawH, 5.0))
        : 6.0;
    final height = math.min(math.max(rawH, minH), maxNonOverlap);
    return (top: top, height: height);
  }

  static _TimelineStBlock? _hitTestStBlock({
    required double localY,
    required List<_TimelineStBlock> stBlocks,
    required double hourH,
    required bool isDualTrack,
  }) {
    _TimelineStBlock? closest;
    double bestDist = 6.0;
    for (var i = 0; i < stBlocks.length; i++) {
      final entry = stBlocks[i];
      final nextStart = i + 1 < stBlocks.length
          ? stBlocks[i + 1].displayStartMin
          : null;
      final geom = _computeStBlockGeom(
        entry: entry,
        nextDisplayStartMin: nextStart,
        hourH: hourH,
        isDualTrack: isDualTrack,
      );
      if (localY >= geom.top && localY <= geom.top + geom.height) {
        return entry;
      }
      final dist = localY < geom.top
          ? geom.top - localY
          : localY - (geom.top + geom.height);
      if (dist <= bestDist) {
        bestDist = dist;
        closest = entry;
      }
    }
    return closest;
  }

  Map<String, List<_TimelineStBlock>> _resolveCompareStBlocks({
    required List<DateTime> days,
    required double hourH,
    required int dayEndHour,
    required bool globalCompare,
  }) {
    final c = widget.controller;
    if (!c.prefs.screenTimeEnabled) {
      _lastCompareStBlocks = const {};
      return const {};
    }
    if (!globalCompare) {
      return _lastCompareStBlocks;
    }
    final nonFuture = [
      for (final d in days)
        if (!dateOnly(d).isAfter(c.today)) dateOnly(d),
    ];
    if (nonFuture.isEmpty) {
      _lastCompareStBlocks = const {};
      return const {};
    }
    nonFuture.sort((a, b) => a.compareTo(b));
    final minDay = nonFuture.first;
    final maxNonFuture = nonFuture.last;
    var maxQueryDay = maxNonFuture;
    if (dayEndHour > 24) {
      final nextDay = _addDays(maxNonFuture, 1);
      if (!nextDay.isAfter(c.today)) {
        maxQueryDay = nextDay;
      }
    }
    final effBucket = c.prefs.stBucketAuto
        ? adaptiveStBucketMins(hourH.clamp(_minHourH, _maxHourH))
        : c.prefs.screenTimeBucketMins;
    final queried = c.stRangeDays(
      start: minDay,
      end: maxQueryDay,
      bucketMins: effBucket,
    );
    final byIso = <String, StDayView>{
      for (final dv in queried) formatIsoDate(dv.date): dv,
    };
    final overnightLimit = dayEndHour > 24 ? (dayEndHour - 24) * 60 : 0;
    final result = <String, List<_TimelineStBlock>>{};
    for (final d in nonFuture) {
      final iso = formatIsoDate(d);
      final list = <_TimelineStBlock>[];
      final dv = byIso[iso];
      if (dv != null) {
        for (final blk in dv.blocks) {
          final s = blk.startMin.clamp(0, 24 * 60 - 1);
          final e = blk.endMin.clamp(s + 1, 24 * 60);
          list.add(
            _TimelineStBlock(
              block: blk,
              displayStartMin: s,
              displayEndMin: e,
            ),
          );
        }
      }
      if (overnightLimit > 0) {
        final nextDay = _addDays(d, 1);
        if (!nextDay.isAfter(c.today)) {
          final nextDv = byIso[formatIsoDate(nextDay)];
          if (nextDv != null) {
            for (final blk in nextDv.blocks) {
              if (blk.startMin >= overnightLimit) continue;
              final s = blk.startMin.clamp(0, overnightLimit - 1);
              final e = math.min(blk.endMin, overnightLimit);
              if (e <= s) continue;
              list.add(
                _TimelineStBlock(
                  block: blk,
                  displayStartMin: s + 24 * 60,
                  displayEndMin: e + 24 * 60,
                ),
              );
            }
          }
        }
      }
      result[iso] = list;
    }
    _lastCompareStBlocks = result;
    return result;
  }

  static DateTime _addDays(DateTime d, int offset) =>
      DateTime(d.year, d.month, d.day + offset);

  static int _dayDiff(DateTime to, DateTime from) => DateTime.utc(
    to.year,
    to.month,
    to.day,
  ).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

  static int _blockVisualStart(AdaptiveGridBlock b) =>
      (!b.isCluster && b.event != null && b.startMin == b.event!.startMin)
      ? (b.startMin - b.event!.effectivePrepMins).clamp(0, b.startMin)
      : b.startMin;

  int get _dayEndHour => widget.controller.prefs.clampedDayEndHour;
  int get _dayEndMins => _dayEndHour * 60;

  @override
  void initState() {
    super.initState();
    _liveHourH = widget.controller.timelineHourHeight.clamp(
      _minHourH,
      _maxHourH,
    );
    final initOffset = (_liveHourH * 6.5).clamp(0.0, 1400.0);
    _scrollCtrl = ScrollController(initialScrollOffset: initOffset);
    _pillLaunchCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 240),
    )..addListener(() {
      if (mounted) setState(() {});
    });
    _pillRetractCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 270),
    )..addListener(() {
      if (mounted) setState(() {});
    });
    _densitySpringCtrl = AnimationController.unbounded(vsync: this)
      ..addListener(_onDensitySpringTick);
    _springTicker = createTicker(_onSpringTick);
  }

  @override
  void didUpdateWidget(covariant Day0TimelineView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_pinchActive && !_densitySpringCtrl.isAnimating) {
      final ctrlH = widget.controller.timelineHourHeight.clamp(
        _minHourH,
        _maxHourH,
      );
      if ((_liveHourH - ctrlH).abs() > 0.3) {
        _liveHourH = ctrlH;
      }
    }
  }

  @override
  void dispose() {
    _hudTimer?.cancel();
    _springTicker.dispose();
    _densitySpringCtrl.dispose();
    _pillLaunchCtrl.dispose();
    _pillRetractCtrl.dispose();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _onSpringTick(Duration elapsed) {
    final dt = ((elapsed - _lastSpringElapsed).inMicroseconds / 1e6).clamp(
      0.001,
      0.032,
    );
    _lastSpringElapsed = elapsed;
    if (_cardDrag == null) {
      _springTicker.stop();
      return;
    }
    final alphaY = 1.0 - math.exp(-26.0 * dt);
    final alphaX = 1.0 - math.exp(-18.0 * dt);
    final nextPillY = _animPillY + (_targetPillY - _animPillY) * alphaY;
    final nextAx =
        _animCardAnchor.dx + (_targetCardAnchor.dx - _animCardAnchor.dx) * alphaX;
    final nextAy =
        _animCardAnchor.dy + (_targetCardAnchor.dy - _animCardAnchor.dy) * alphaY;
    final moved =
        (nextPillY - _animPillY).abs() > 0.1 ||
        (nextAx - _animCardAnchor.dx).abs() > 0.1 ||
        (nextAy - _animCardAnchor.dy).abs() > 0.1;
    _animPillY = nextPillY;
    _animCardAnchor = Offset(nextAx, nextAy);
    if (moved && mounted) {
      setState(() {});
    }
  }

  static Offset _quadBezier(Offset p0, Offset p1, Offset p2, double t) {
    final u = 1.0 - t;
    return Offset(
      u * u * p0.dx + 2 * u * t * p1.dx + t * t * p2.dx,
      u * u * p0.dy + 2 * u * t * p1.dy + t * t * p2.dy,
    );
  }

  bool _isDraggedClone(CalendarEvent? ev) =>
      _cardDrag != null &&
      ev != null &&
      _cardDrag!.original.id == ev.id &&
      (!_cardDrag!.original.recurrence.isRecurring ||
          !ev.recurrence.isRecurring);

  void _startCardDrag(
    CalendarEvent ev,
    DateTime day, {
    required _CardDragKind kind,
    required int colIdx,
    required double colW,
    required double hourH,
    required Offset cardAnchorInGrid,
    required Offset cardTopLeftInGrid,
    Offset? globalOrigin,
  }) {
    if (_pinchActive || _wasMultiTouch) return;
    HapticFeedback.mediumImpact();
    int? dragPtr;
    if (_activePointers.length == 1) {
      dragPtr = _activePointers.keys.first;
    } else if (globalOrigin != null && _activePointers.isNotEmpty) {
      var bestDist = double.infinity;
      for (final entry in _activePointers.entries) {
        final d = (entry.value - globalOrigin).distance;
        if (d < bestDist) {
          bestDist = d;
          dragPtr = entry.key;
        }
      }
    }
    _dragPointer = dragPtr;
    _dragStartGlobal =
        globalOrigin ?? (dragPtr != null ? _activePointers[dragPtr] : null);
    final effEnd = ev.effectiveEndMin;
    final effPrep = ev.effectivePrepMins;
    final dayEndMins = _dayEndMins;
    final totalGridH = hourH * _dayEndHour;
    _lastColW = colW;
    _dragOriginColIdx = colIdx;
    _dragOriginStartY = (ev.startMin / 60.0) * hourH;
    _dragOriginEndY = (math.min(effEnd, dayEndMins) / 60.0) * hourH;
    _dragOriginPrepY = ((ev.startMin - effPrep) / 60.0) * hourH;
    _resizeAccumDy = 0.0;

    final isSolid = widget.controller.prefs.cardStyle.isSolidFor(
      ev.solidAccent,
    );
    final cardTop = (ev.startMin / 60.0) * hourH + 1.0;
    final dispEnd = effEnd <= dayEndMins
        ? math.max(effEnd, ev.startMin + 15)
        : math.max(24 * 60, ev.startMin + 15);
    final cardH =
        (((dispEnd - ev.startMin).clamp(15, dayEndMins) / 60.0) * hourH - 2.0)
            .clamp(20.0, 2800.0);
    final rawPrepH = effPrep > 0 ? (effPrep / 60.0) * hourH : 0.0;
    final effPrepH = effPrep > 0
        ? math.min(math.max(rawPrepH, 16.0), math.max(0.0, cardTop))
        : 0.0;
    final showPrep = effPrep > 0 && effPrepH >= 12.0;
    final outerTop = showPrep
        ? (cardTop - effPrepH).clamp(0.0, totalGridH)
        : cardTop;
    _activeCardTop = kind == _CardDragKind.resizePrep ? outerTop : cardTop;
    _activeCardBot = cardTop + cardH;
    _activeCardIsSolid = isSolid;
    _activeCardTranslucentEdge =
        ev.striped || (isSolid && kind == _CardDragKind.resizePrep && showPrep);

    // 若水滴正在回吸半途再次抓起，直接从当前飞行点无缝反弹出（Apple 可中断物理）
    final startFrom = _pillRetractCtrl.isAnimating
        ? _livePillPos
        : cardAnchorInGrid;
    _pillRetractCtrl.stop();
    _retractEventId = null;
    _launchFrom = startFrom;
    _targetCardAnchor = cardAnchorInGrid;
    _animCardAnchor = cardAnchorInGrid;
    _lastCardTopLeft = cardTopLeftInGrid;
    final edgeY = switch (kind) {
      _CardDragKind.resizeBottom => _dragOriginEndY,
      _CardDragKind.resizePrep => _dragOriginPrepY,
      _CardDragKind.move => _dragOriginStartY,
    };
    _targetPillY = edgeY.clamp(11.0, totalGridH - 11.0);
    _animPillY = _targetPillY;

    setState(() {
      _cardDrag = _ActiveCardDrag(
        original: ev,
        originDay: day,
        kind: kind,
        targetDay: day,
        targetStartMin: ev.startMin,
        targetEndMin: effEnd,
        targetPrepMins: effPrep,
      );
    });
    _lastSpringElapsed = Duration.zero;
    if (!_springTicker.isActive) {
      _springTicker.start();
    }
    _pillLaunchCtrl.forward(from: 0.0);
  }

  void _updateCardDrag(Offset totalDelta, List<DateTime> days, double hourH) {
    final drag = _cardDrag;
    if (drag == null) return;
    final dayEndMins = _dayEndMins;

    var changed = false;
    if (drag.isResizePrep) {
      final step = hourH >= 72.0 ? 5.0 : 15.0;
      final maxPrep = math.min(maxPrepMins, drag.targetStartMin);
      final rawTopY = _dragOriginPrepY + totalDelta.dy;
      final rawTopMin = ((rawTopY / hourH) * 60.0 / step).round() * step.toInt();
      final snappedPrep = (drag.targetStartMin - rawTopMin).clamp(0, maxPrep);
      if (snappedPrep != drag.targetPrepMins) {
        drag.targetPrepMins = snappedPrep;
        changed = true;
      }
    } else if (drag.isResizeBottom) {
      final maxEnd = math.max(dayEndMins, drag.original.effectiveEndMin);
      final rawEndY = _dragOriginEndY + totalDelta.dy;
      final rawMin = (rawEndY / hourH) * 60.0;
      final minEnd = math.min(drag.targetStartMin + 15, maxEnd);
      final snapped = ((rawMin / 15.0).round() * 15).clamp(
        minEnd,
        maxEnd,
      );
      if (snapped != drag.targetEndMin) {
        drag.targetEndMin = snapped;
        changed = true;
      }
    } else {
      final dur = drag.original.durationMins;
      final rawStartY = _dragOriginStartY + totalDelta.dy;
      final rawMin = (rawStartY / hourH) * 60.0;
      final maxEnd = math.max(dayEndMins, drag.original.effectiveEndMin);
      final maxStart = math.min(
        (maxEnd - dur).clamp(0, maxEnd - 15),
        24 * 60 - 15,
      );
      final snapped = ((rawMin / 15.0).round() * 15).clamp(0, maxStart);
      if (snapped != drag.targetStartMin) {
        drag.targetStartMin = snapped;
        drag.targetEndMin = (snapped + dur).clamp(snapped + 15, maxEnd);
        changed = true;
      }
      if (days.length > 1 && _lastColW > 20) {
        final colShift = (totalDelta.dx / _lastColW).round();
        final nextCol = (_dragOriginColIdx + colShift).clamp(
          0,
          days.length - 1,
        );
        final nextDay = days[nextCol];
        if (nextDay != drag.targetDay) {
          drag.targetDay = nextDay;
          changed = true;
        }
      }
    }

    if (changed) {
      HapticFeedback.selectionClick();
      setState(() {});
    }
  }

  void _finishCardDrag({required bool commit}) {
    final drag = _cardDrag;
    if (drag == null) return;
    _cardDrag = null;
    _dragPointer = null;
    _dragStartGlobal = null;
    if (_springTicker.isActive) {
      _springTicker.stop();
    }

    // 保留原附着角飞回（底边拉长吸回底角，顶帽调节吸回顶帽角，移动吸回左上角）
    _retractFrom = _livePillPos;
    _retractTo = drag.isResizeBottom || drag.isResizePrep
        ? _targetCardAnchor
        : _lastCardTopLeft;
    _retractMinutes = drag.anchorMin;
    _retractColor = drag.original.color;
    _retractSolidAccent = drag.original.solidAccent;
    _retractIsSolid = _activeCardIsSolid;
    _retractTranslucentEdge = _activeCardTranslucentEdge;
    _retractCardTop = _activeCardTop;
    _retractCardBot = _activeCardBot;
    _retractEventId = drag.original.id;
    _pillLaunchCtrl.stop();
    _pillRetractCtrl.forward(from: 0.0);

    if (commit) {
      final orig = drag.original;
      if (drag.isResizePrep) {
        if (orig.effectivePrepMins != drag.targetPrepMins) {
          if (orig.recurrence.isRecurring) {
            unawaited(_commitRecurringCardDrag(orig, drag));
          } else {
            _lastMovedEventId = orig.id;
            HapticFeedback.lightImpact();
            widget.controller.setEventPrep(
              orig.id,
              prepMins: drag.targetPrepMins,
              prepKind: drag.targetPrepMins == 0
                  ? PrepKind.none
                  : orig.prepKind.orDefaultPrep,
            );
          }
        }
      } else {
        final deltaDays = _dayDiff(drag.targetDay, drag.originDay);
        if (deltaDays != 0 ||
            orig.startMin != drag.targetStartMin ||
            orig.effectiveEndMin != drag.targetEndMin) {
          if (orig.recurrence.isRecurring) {
            unawaited(_commitRecurringCardDrag(orig, drag));
          } else {
            _lastMovedEventId = orig.id;
            HapticFeedback.lightImpact();
            widget.controller.upsertEvent(
              orig.copyWith(
                startDate: drag.targetDay,
                endDate: drag.targetDay,
                startMin: drag.targetStartMin,
                endMin: drag.targetEndMin,
              ),
            );
          }
        }
      }
    }
    setState(() {});
  }

  Future<void> _commitRecurringCardDrag(
    CalendarEvent orig,
    _ActiveCardDrag drag,
  ) async {
    final occ = dateOnly(drag.originDay);
    final scope = await showRecurringScopeSheet(
      context,
      pal: widget.pal,
      txt: widget.txt,
      isDelete: false,
      isFirstOccurrence: isFirstOccurrenceOf(orig, occ),
    );
    if (!mounted || scope == null) return;
    _lastMovedEventId = orig.id;
    HapticFeedback.lightImpact();
    if (drag.isResizePrep) {
      final spanDays = math.max(_dayDiff(orig.endDate, orig.startDate), 0);
      final updated = orig.copyWith(
        startDate: occ,
        endDate: _addDays(occ, spanDays),
        prepMins: drag.targetPrepMins,
        prepKind: drag.targetPrepMins == 0
            ? PrepKind.none
            : orig.prepKind.orDefaultPrep,
      );
      widget.controller.mutateRecurringEvent(
        masterId: orig.id,
        occurrenceDate: occ,
        scope: scope,
        op: RecurringMutationOp.update,
        event: updated,
        label: 'prep',
      );
    } else {
      final target = dateOnly(drag.targetDay);
      final updated = orig.copyWith(
        startDate: target,
        endDate: target,
        startMin: drag.targetStartMin,
        endMin: drag.targetEndMin,
      );
      widget.controller.mutateRecurringEvent(
        masterId: orig.id,
        occurrenceDate: occ,
        scope: scope,
        op: RecurringMutationOp.update,
        event: updated,
        label: drag.isResizeBottom ? 'resize_bottom' : 'move',
      );
    }
  }

  /// 拖拽期单日实时冲突分列排版（与 Rust `layout_day_timed_ext` 算法一致，支持 24–28h 深夜延展与准备时间避让）。
  List<AdaptiveGridBlock> _layoutLiveDayBlocks(
    DateTime day,
    _ActiveCardDrag drag,
  ) {
    final c = widget.controller;
    final dayEndMins = _dayEndMins;
    final prevDay = _addDays(day, -1);
    final raw = <(CalendarEvent, int, int)>[];

    for (final ev in c.visibleEvents) {
      if (ev.allDay) continue;
      if (ev.id == drag.original.id && ev.recurrence.isRecurring) {
        final draggedItem = ev.copyWith(
          startDate: drag.targetDay,
          endDate: drag.targetDay,
          recurrence: Recurrence.none,
          clearRecurrenceRule: true,
          startMin: drag.targetStartMin,
          endMin: drag.targetEndMin,
          prepMins: drag.targetPrepMins,
          prepKind: drag.targetPrepMins == 0
              ? PrepKind.none
              : ev.prepKind.orDefaultPrep,
        );
        final dragEffEnd = draggedItem.effectiveEndMin;
        final dragDispEnd = dragEffEnd <= dayEndMins
            ? math.max(dragEffEnd, draggedItem.startMin + 15)
            : math.max(24 * 60, draggedItem.startMin + 15);
        final dragHasTail = dragEffEnd > dayEndMins;
        final dragTailEnd = dragHasTail
            ? (dragEffEnd - 24 * 60).clamp(15, 24 * 60)
            : 0;
        if (dateOnly(day) == dateOnly(drag.targetDay)) {
          raw.add((draggedItem, draggedItem.startMin, dragDispEnd));
        }
        if (dragHasTail && dateOnly(prevDay) == dateOnly(drag.targetDay)) {
          raw.add((draggedItem, 0, dragTailEnd));
        }
        final origEffEnd = ev.effectiveEndMin;
        final origDispEnd = origEffEnd <= dayEndMins
            ? math.max(origEffEnd, ev.startMin + 15)
            : math.max(24 * 60, ev.startMin + 15);
        final origHasTail = origEffEnd > dayEndMins;
        final origTailEnd = origHasTail
            ? (origEffEnd - 24 * 60).clamp(15, 24 * 60)
            : 0;
        if (dateOnly(day) != dateOnly(drag.originDay) &&
            ev.matchesOccurrence(day)) {
          raw.add((ev, ev.startMin, origDispEnd));
        }
        if (origHasTail &&
            dateOnly(prevDay) != dateOnly(drag.originDay) &&
            ev.matchesOccurrence(prevDay)) {
          raw.add((ev, 0, origTailEnd));
        }
        continue;
      }

      final CalendarEvent item;
      if (ev.id == drag.original.id) {
        item = ev.copyWith(
          startDate: drag.targetDay,
          endDate: drag.targetDay,
          startMin: drag.targetStartMin,
          endMin: drag.targetEndMin,
          prepMins: drag.targetPrepMins,
          prepKind: drag.targetPrepMins == 0
              ? PrepKind.none
              : ev.prepKind.orDefaultPrep,
        );
      } else {
        item = ev;
      }

      final effEnd = item.effectiveEndMin;
      final dispEnd = effEnd <= dayEndMins
          ? math.max(effEnd, item.startMin + 15)
          : math.max(24 * 60, item.startMin + 15);
      final hasTail = effEnd > dayEndMins;
      final tailEnd = hasTail ? (effEnd - 24 * 60).clamp(15, 24 * 60) : 0;

      if (item.matchesOccurrence(day)) {
        raw.add((item, item.startMin, dispEnd));
      }
      if (hasTail && item.matchesOccurrence(prevDay)) {
        raw.add((item, 0, tailEnd));
      }
    }

    int visualStart((CalendarEvent, int, int) entry) {
      final (ev, s, _) = entry;
      return s == ev.startMin ? (s - ev.effectivePrepMins).clamp(0, s) : s;
    }

    raw.sort((a, b) {
      final cs = visualStart(a).compareTo(visualStart(b));
      if (cs != 0) return cs;
      final ce = b.$3.compareTo(a.$3);
      return ce != 0 ? ce : a.$1.title.compareTo(b.$1.title);
    });

    final out = <AdaptiveGridBlock>[];
    var i = 0;
    while (i < raw.length) {
      var clusterEnd = raw[i].$3;
      var j = i + 1;
      while (j < raw.length && visualStart(raw[j]) < clusterEnd) {
        if (raw[j].$3 > clusterEnd) clusterEnd = raw[j].$3;
        j++;
      }
      final colEnds = <int>[];
      final assigned = <(CalendarEvent, int, int, int)>[];
      for (var k = i; k < j; k++) {
        final (ev, s, e) = raw[k];
        final vStart = visualStart(raw[k]);
        var chosen = -1;
        for (var col = 0; col < colEnds.length; col++) {
          if (colEnds[col] <= vStart) {
            colEnds[col] = e;
            chosen = col;
            break;
          }
        }
        if (chosen < 0) {
          chosen = colEnds.length;
          colEnds.add(e);
        }
        assigned.add((ev, s, e, chosen));
      }
      final totalCols = colEnds.length.clamp(1, 8);
      for (final (ev, s, e, subCol) in assigned) {
        out.add(
          AdaptiveGridBlock(
            isCluster: false,
            event: ev,
            startMin: s,
            endMin: e,
            subCol: subCol,
            subCols: totalCols,
          ),
        );
      }
      i = j;
    }
    return _rebalancePreferredRight(
      out,
      drag.original.id,
      preferNonRecurring: drag.original.recurrence.isRecurring,
    );
  }

  /// 冲突分列重排：被拖拽（或刚落位）卡片固定置最右列，静止卡片左缘纹丝不动锚定在时间槽旁。
  List<AdaptiveGridBlock> _rebalancePreferredRight(
    List<AdaptiveGridBlock> blocks,
    String? preferRightId, {
    bool preferNonRecurring = false,
  }) {
    if (preferRightId == null || blocks.length < 2) return blocks;
    final prefIdx = blocks.indexWhere(
      (b) =>
          !b.isCluster &&
          b.event?.id == preferRightId &&
          (!preferNonRecurring || !b.event!.recurrence.isRecurring),
    );
    if (prefIdx < 0) return blocks;
    final totalCols = blocks[prefIdx].subCols;
    if (totalCols <= 1) return blocks;
    final targetCol = totalCols - 1;
    final curCol = blocks[prefIdx].subCol;
    if (curCol == targetCol) return blocks;

    final inCluster = List<bool>.filled(blocks.length, false);
    inCluster[prefIdx] = true;
    var added = true;
    while (added) {
      added = false;
      for (var i = 0; i < blocks.length; i++) {
        if (inCluster[i]) continue;
        for (var j = 0; j < blocks.length; j++) {
          if (inCluster[j] &&
              _blockVisualStart(blocks[i]) < blocks[j].endMin &&
              _blockVisualStart(blocks[j]) < blocks[i].endMin) {
            inCluster[i] = true;
            added = true;
            break;
          }
        }
      }
    }

    final others = <int>[
      for (var i = 0; i < blocks.length; i++)
        if (inCluster[i] && i != prefIdx) i,
    ]..sort((a, b) {
      final cs = _blockVisualStart(blocks[a]).compareTo(
        _blockVisualStart(blocks[b]),
      );
      return cs != 0 ? cs : blocks[b].endMin.compareTo(blocks[a].endMin);
    });

    final colEnds = List<int>.filled(totalCols - 1, 0);
    final reassigned = <int, int>{};
    var canPackLeft = true;
    for (final idx in others) {
      final vStart = _blockVisualStart(blocks[idx]);
      var chosen = -1;
      for (var c = 0; c < colEnds.length; c++) {
        if (colEnds[c] <= vStart) {
          colEnds[c] = blocks[idx].endMin;
          chosen = c;
          break;
        }
      }
      if (chosen < 0) {
        canPackLeft = false;
        break;
      }
      reassigned[idx] = chosen;
    }

    return List<AdaptiveGridBlock>.generate(blocks.length, (i) {
      final b = blocks[i];
      if (!inCluster[i]) return b;
      int nextCol = b.subCol;
      if (canPackLeft) {
        nextCol = i == prefIdx ? targetCol : (reassigned[i] ?? b.subCol);
      } else if (b.subCol == curCol) {
        nextCol = targetCol;
      } else if (b.subCol == targetCol) {
        nextCol = curCol;
      }
      if (nextCol == b.subCol) return b;
      return AdaptiveGridBlock(
        isCluster: b.isCluster,
        event: b.event,
        clusterEvents: b.clusterEvents,
        clusterCount: b.clusterCount,
        startMin: b.startMin,
        endMin: b.endMin,
        subCol: nextCol,
        subCols: b.subCols,
      );
    });
  }

  LiquidPillFrame? _computeLiquidPillFrame(double hourH) {
    const gutterCx = _gutterW * 0.5;
    final totalH = hourH * _dayEndHour;
    final drag = _cardDrag;

    if (drag != null) {
      final u = Curves.easeOutCubic.transform(_pillLaunchCtrl.value);
      final targetY = _animPillY.clamp(11.0, totalH - 11.0);
      final dest = Offset(gutterCx, targetY);
      final dist = (_launchFrom - dest).distance;
      final arcLift = dist > 56.0 ? -math.min(24.0, dist * 0.075) : 0.0;
      final ctrl = Offset(
        (_launchFrom.dx + dest.dx) * 0.5,
        (_launchFrom.dy + dest.dy) * 0.5 + arcLift,
      );
      final pos = _quadBezier(_launchFrom, ctrl, dest, u);
      _livePillPos = pos;

      final inflate = ((u - 0.18) / 0.82).clamp(0.0, 1.0);
      final w = 16.0 + (_pillFullW - 16.0) * Curves.easeOutCubic.transform(inflate);
      final h = 11.0 + (_pillFullH - 11.0) * Curves.easeOutCubic.transform(inflate);
      final labelAlpha = ((u - 0.32) / 0.55).clamp(0.0, 1.0);
      final gutterPresence = ((u - 0.35) / 0.65).clamp(0.0, 1.0);

      final gap = _animCardAnchor.dx - (pos.dx + w * 0.5);
      final dy = (_animCardAnchor.dy - pos.dy).abs();
      final bridgeAnchor =
          (gap < LiquidTimePillPainter.bridgeBreakGap && dy < 32.0)
          ? _animCardAnchor
          : null;

      final anchorDyShift = _animCardAnchor.dy - _targetCardAnchor.dy;
      final animCardTop = _activeCardTop != null
          ? _activeCardTop! + anchorDyShift
          : null;
      final animCardBot = _activeCardBot != null
          ? _activeCardBot! + anchorDyShift
          : null;

      return LiquidPillFrame(
        cx: pos.dx,
        cy: pos.dy,
        width: w,
        height: h,
        labelAlpha: labelAlpha,
        bodyAlpha: 1.0,
        gutterPresence: gutterPresence,
        bridgeAnchor: bridgeAnchor,
        minutes: drag.anchorMin,
        color: drag.original.color,
        isSolid: _activeCardIsSolid,
        cardTop: animCardTop,
        cardBot: animCardBot,
        isTranslucentEdge: _activeCardTranslucentEdge,
      );
    }

    if (_pillRetractCtrl.isAnimating) {
      final rawT = _pillRetractCtrl.value;
      final u = Curves.easeInOutCubic.transform(rawT);
      final dist = (_retractTo - _retractFrom).distance;
      final arcLift = dist > 56.0 ? -math.min(28.0, dist * 0.09) : 0.0;
      final ctrl = Offset(
        (_retractFrom.dx + _retractTo.dx) * 0.5,
        (_retractFrom.dy + _retractTo.dy) * 0.5 + arcLift,
      );
      final pos = _quadBezier(_retractFrom, ctrl, _retractTo, u);
      _livePillPos = pos;

      final labelAlpha = (1.0 - rawT / 0.24).clamp(0.0, 1.0);
      final shrink = (rawT / 0.85).clamp(0.0, 1.0);
      final w = _pillFullW + (12.0 - _pillFullW) * Curves.easeOutCubic.transform(shrink);
      final h = _pillFullH + (10.0 - _pillFullH) * Curves.easeOutCubic.transform(shrink);
      final bodyAlpha = rawT > 0.84
          ? (1.0 - (rawT - 0.84) / 0.16).clamp(0.0, 1.0)
          : 1.0;
      final gutterPresence = (1.0 - rawT / 0.45).clamp(0.0, 1.0);

      final gap = _retractTo.dx - (pos.dx + w * 0.5);
      final dy = (_retractTo.dy - pos.dy).abs();
      final bridgeAnchor =
          (gap < LiquidTimePillPainter.bridgeBreakGap &&
              dy < 28.0 &&
              rawT < 0.78)
          ? _retractTo
          : null;

      return LiquidPillFrame(
        cx: pos.dx,
        cy: pos.dy,
        width: w,
        height: h,
        labelAlpha: labelAlpha,
        bodyAlpha: bodyAlpha,
        gutterPresence: gutterPresence,
        bridgeAnchor: bridgeAnchor,
        minutes: _retractMinutes,
        color: _retractColor,
        isSolid: _retractIsSolid,
        cardTop: _retractCardTop,
        cardBot: _retractCardBot,
        isTranslucentEdge: _retractTranslucentEdge,
      );
    }

    return null;
  }

  void _flashZoomHud(String text, {bool isDensity = false}) {
    _hudTimer?.cancel();
    _zoomHudIsDensity = isDensity;
    if (_zoomHudText != text) {
      setState(() => _zoomHudText = text);
    }
    _hudTimer = Timer(
      Duration(milliseconds: isDensity ? 680 : 900),
      () {
        if (mounted && !_pinchActive) {
          setState(() => _zoomHudText = null);
        }
      },
    );
  }

  String _formatDensityHud(double hourH) {
    final ratio = (hourH / _defaultHourH).clamp(0.35, 2.0);
    return '${ratio.toStringAsFixed(1)}×';
  }

  /// Apple 风格越界橡皮筋阻尼映射：超出 [24, 108] px/h 时柔和吃力不撞死墙，松手弹簧回弹。
  static double _applyDensityRubberBand(double rawH) {
    if (rawH < _minHourH) {
      final excess = _minHourH - rawH;
      return _minHourH - 5.5 * (1.0 - math.exp(-excess / 18.0));
    }
    if (rawH > _maxHourH) {
      final excess = rawH - _maxHourH;
      return _maxHourH + 18.0 * (1.0 - math.exp(-excess / 42.0));
    }
    return rawH;
  }

  void _syncScrollForHourHeight(double nextH, {required double focalLocalY}) {
    if (!_scrollCtrl.hasClients) return;
    final pos = _scrollCtrl.position;
    final newMaxScroll =
        (nextH * _dayEndHour + _currentBottomPad - pos.viewportDimension).clamp(
          0.0,
          double.infinity,
        );
    final desired = (_pinchFocalHour * nextH - focalLocalY).clamp(
      0.0,
      newMaxScroll,
    );
    _pendingAnchorScroll = desired;
    // 若当前 maxScrollExtent 已足够，立即同帧跳转；放大超出旧 maxScrollExtent 时在当帧布局后精确补位
    if (desired <= pos.maxScrollExtent) {
      _scrollCtrl.jumpTo(desired);
    } else {
      _scrollCtrl.jumpTo(pos.maxScrollExtent);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final target = _pendingAnchorScroll;
        if (!mounted || target == null || !_scrollCtrl.hasClients) return;
        final clamped = target.clamp(
          0.0,
          _scrollCtrl.position.maxScrollExtent,
        );
        if ((_scrollCtrl.offset - clamped).abs() > 0.4) {
          _scrollCtrl.jumpTo(clamped);
        }
      });
    }
  }

  void _onDensitySpringTick() {
    if (!mounted) return;
    final nextH = _densitySpringCtrl.value.clamp(
      _minHourH - 6.0,
      _maxHourH + 20.0,
    );
    setState(() {
      _liveHourH = nextH;
      if (_springAnchorFocal) {
        _syncScrollForHourHeight(nextH, focalLocalY: _pinchFocalLocalY);
      }
    });
  }

  void _animateHourHeightTo(
    double targetH, {
    double velocity = 0.0,
    bool anchorFocal = true,
    bool persistOnDone = true,
  }) {
    final token = ++_densityAnimToken;
    final clampedTarget = targetH.clamp(_minHourH, _maxHourH);
    _springAnchorFocal = anchorFocal;
    _densitySpringCtrl.stop();

    if (day0ReduceMotion(context) ||
        ((_liveHourH - clampedTarget).abs() < 0.25 && velocity.abs() < 4.0)) {
      setState(() {
        _liveHourH = clampedTarget;
        if (anchorFocal) {
          _syncScrollForHourHeight(clampedTarget, focalLocalY: _pinchFocalLocalY);
        }
      });
      if (persistOnDone) {
        widget.controller.setTimelineZoom(
          hourHeight: clampedTarget,
          persist: true,
        );
      }
      return;
    }

    // Apple 临界阻尼弹簧（零过冲、速度无缝衔接、随时可中断）
    const spring = SpringDescription(mass: 1.0, stiffness: 320.0, damping: 35.8);
    final sim = SpringSimulation(
      spring,
      _liveHourH,
      clampedTarget,
      velocity.clamp(-240.0, 240.0),
    );
    _densitySpringCtrl.animateWith(sim).whenCompleteOrCancel(() {
      if (!mounted || _pinchActive || token != _densityAnimToken) return;
      _liveHourH = clampedTarget;
      _pendingAnchorScroll = null;
      if (persistOnDone) {
        widget.controller.setTimelineZoom(
          hourHeight: clampedTarget,
          persist: true,
        );
      }
      setState(() {});
    });
  }

  DateTime _focalDayForLocalX(double localX) {
    final days = _visibleDays();
    if (days.isEmpty) return widget.controller.selectedDate;
    if (days.length == 1) return days.first;
    final colW = (_lastGridW / days.length).clamp(1.0, 2000.0);
    final idx = ((localX - _gutterW) / colW).floor().clamp(0, days.length - 1);
    return days[idx];
  }

  void _enterSpatialMorph({
    required double currSpan,
    required double localFocalX,
    required bool fromHorizontal,
  }) {
    if (widget.onSpatialMorphBegin == null) return;
    final focalDay = _focalDayForLocalX(localFocalX);
    HapticFeedback.lightImpact();
    _pinchAxis = _PinchAxis.spatialMorph;
    _morphFromHorizontal = fromHorizontal;
    _morphStartSpan = currSpan.clamp(24.0, 2000.0);
    _morphT = 0.0;
    _morphVelocity = 0.0;
    _lastMorphSampleAt = DateTime.now();
    _hudTimer?.cancel();
    if (_zoomHudText != null) {
      setState(() => _zoomHudText = null);
    }
    widget.onSpatialMorphBegin!(focalDay);
  }

  void _beginRawPinch() {
    final keys = _activePointers.keys.take(2).toList(growable: false);
    if (keys.length < 2) return;
    // 若正在弹性回弹或惯性滑行，立即可中断并从当前高度无缝接管
    _densityAnimToken++;
    _densitySpringCtrl.stop();
    final p1 = _activePointers[keys[0]]!;
    final p2 = _activePointers[keys[1]]!;
    final lp1 = _activeLocalPointers[keys[0]] ?? p1;
    final lp2 = _activeLocalPointers[keys[1]] ?? p2;
    final localFocal = (lp1 + lp2) * 0.5;
    final dx = (p1.dx - p2.dx).abs();
    final dy = (p1.dy - p2.dy).abs();
    final span = (p1 - p2).distance.clamp(24.0, 2000.0);
    final scrollOff = _scrollCtrl.hasClients ? _scrollCtrl.offset : 0.0;

    setState(() {
      _pinchActive = true;
      _wasMultiTouch = true;
      _pinchAxis = _PinchAxis.undecided;
      _pinchStartHourH = _liveHourH.clamp(_minHourH, _maxHourH);
      _pinchStartSpan = span;
      _pinchStartDx = dx;
      _pinchStartDy = dy;
      _pinchFocalLocalY = localFocal.dy;
      _pinchFocalHour = ((scrollOff + localFocal.dy) / _pinchStartHourH).clamp(
        0.0,
        _dayEndHour.toDouble(),
      );
      _pinchVelocityH = 0.0;
      _lastPinchSampleAt = DateTime.now();
      _pinchStartDays = widget.controller.timelineDays;
      _pinchWasClustered = _pinchStartHourH <= 31.0;
      _pinchPassedDefault = (_pinchStartHourH - _defaultHourH).abs() <= 2.5;
      _pinchHitEdge = false;
      _morphT = 0.0;
      _morphVelocity = 0.0;
      _lastMorphSampleAt = null;
    });
  }

  void _updateRawPinch() {
    if (!_pinchActive || _activePointers.length < 2) return;
    final keys = _activePointers.keys.take(2).toList(growable: false);
    if (keys.length < 2) return;
    final p1 = _activePointers[keys[0]]!;
    final p2 = _activePointers[keys[1]]!;
    final lp1 = _activeLocalPointers[keys[0]] ?? p1;
    final lp2 = _activeLocalPointers[keys[1]] ?? p2;
    final localFocal = (lp1 + lp2) * 0.5;
    final currDx = (p1.dx - p2.dx).abs();
    final currDy = (p1.dy - p2.dy).abs();
    final currSpan = (p1 - p2).distance.clamp(16.0, 2000.0);
    final c = widget.controller;

    if (_pinchAxis == _PinchAxis.spatialMorph) {
      final ratio = (currSpan / _morphStartSpan).clamp(0.15, 2.0);
      final spanRange = _morphFromHorizontal ? 0.48 : 0.45;
      final nextT = ((1.0 - ratio) / spanRange).clamp(0.0, 1.0);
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

    // 1. 基于真实像素跨度增量锁定主轴（彻底消除窄横距除法放大误判，斜向自然捏合直入纵向密度缩放）
    if (_pinchAxis == _PinchAxis.undecided) {
      final dSpanX = (currDx - _pinchStartDx).abs();
      final dSpanY = (currDy - _pinchStartDy).abs();
      final dSpanTotal = (currSpan - _pinchStartSpan).abs();
      if (dSpanTotal < 8.0 && dSpanX < 10.0 && dSpanY < 10.0) {
        return;
      }
      final isHorizontal =
          dSpanX > dSpanY * 1.25 && math.max(currDx, _pinchStartDx) > 36.0;
      _pinchAxis = isHorizontal
          ? _PinchAxis.horizontalDays
          : _PinchAxis.verticalDensity;
      // 锁轴瞬间重标定基准跨度，消除过死区后的初始 8px 阶跃
      _pinchStartSpan = currSpan.clamp(24.0, 2000.0);
      _pinchStartHourH = _liveHourH.clamp(_minHourH, _maxHourH);
      final scrollOff = _scrollCtrl.hasClients ? _scrollCtrl.offset : 0.0;
      _pinchFocalLocalY = localFocal.dy;
      _pinchFocalHour = ((scrollOff + localFocal.dy) / _pinchStartHourH).clamp(
        0.0,
        _dayEndHour.toDouble(),
      );
      _lastPinchSampleAt = DateTime.now();
      return;
    }

    if (_pinchAxis == _PinchAxis.horizontalDays) {
      // 横向双指捏合：连续变天数 1 ↔ 7（向内捏显示更多天，向外张开聚焦更少天）
      final scale = (currSpan / _pinchStartSpan).clamp(0.25, 4.0);
      final rawDays = (_pinchStartDays / scale).round();
      final nextDays = rawDays.clamp(1, 7);
      if (nextDays != c.timelineDays) {
        HapticFeedback.selectionClick();
        c.setTimelineZoom(days: nextDays);
        _flashZoomHud(widget.txt.daysBadge(nextDays));
        if (nextDays == 7) {
          _pinchStartSpan = currSpan.clamp(24.0, 2000.0);
          _pinchStartDays = 7;
        }
        return;
      }
      // Path A：已在 7 天视图继续向内捏合越过 0.86，无缝交接至月视图连续空间变形
      if (c.timelineDays == 7 &&
          widget.onSpatialMorphBegin != null &&
          (currSpan / _pinchStartSpan) < 0.86) {
        _enterSpatialMorph(
          currSpan: currSpan,
          localFocalX: localFocal.dx,
          fromHorizontal: true,
        );
      }
      return;
    }

    // 纵向 / 斜向双指捏合：以两指间实时焦点时刻为钉点 1:1 丝滑缩放每小时密度（含橡皮筋越界阻尼 + 焦点随指微移）
    final scale = (currSpan / _pinchStartSpan).clamp(0.20, 5.0);
    final rawH = _pinchStartHourH * scale;
    // Path B：突破 24px 下限橡皮筋深区（rawH < 18.5）无缝交接至月视图连续空间变形
    if (rawH < _minHourH - 5.5 && widget.onSpatialMorphBegin != null) {
      _enterSpatialMorph(
        currSpan: currSpan,
        localFocalX: localFocal.dx,
        fromHorizontal: false,
      );
      return;
    }
    final nextH = _applyDensityRubberBand(rawH);

    // 计算平滑指尖缩放速度（用于松手微惯性滑行）
    final now = DateTime.now();
    if (_lastPinchSampleAt != null) {
      final dt = now.difference(_lastPinchSampleAt!).inMicroseconds / 1e6;
      if (dt > 0.002 && dt < 0.12) {
        final instVel = (nextH - _liveHourH) / dt;
        _pinchVelocityH = _pinchVelocityH * 0.55 + instVel * 0.45;
      }
    }
    _lastPinchSampleAt = now;

    // 触感反馈：越过 31px 聚簇折叠线轻震、掠过 1.0× 标准密度轻嗒、触及上下极值柔和提示
    final nowClustered = nextH <= 31.0;
    if (nowClustered != _pinchWasClustered) {
      _pinchWasClustered = nowClustered;
      HapticFeedback.lightImpact();
    }
    final nearDefault = (nextH - _defaultHourH).abs() <= 2.2;
    if (nearDefault && !_pinchPassedDefault) {
      _pinchPassedDefault = true;
      HapticFeedback.selectionClick();
    } else if (!nearDefault && (nextH - _defaultHourH).abs() > 5.0) {
      _pinchPassedDefault = false;
    }
    final atEdge = rawH < _minHourH || rawH > _maxHourH;
    if (atEdge && !_pinchHitEdge) {
      _pinchHitEdge = true;
      HapticFeedback.selectionClick();
    } else if (!atEdge) {
      _pinchHitEdge = false;
    }

    _pinchFocalLocalY = localFocal.dy;
    setState(() {
      _liveHourH = nextH;
      _syncScrollForHourHeight(nextH, focalLocalY: localFocal.dy);
    });
    _flashZoomHud(_formatDensityHud(nextH), isDensity: true);
  }

  void _endRawPinch() {
    if (!_pinchActive) return;
    final axis = _pinchAxis;
    final vel = _pinchVelocityH;
    final morphVel = _morphVelocity;
    _pinchActive = false;
    _pinchAxis = _PinchAxis.undecided;
    _pinchVelocityH = 0.0;
    _morphVelocity = 0.0;
    _morphT = 0.0;
    _lastMorphSampleAt = null;

    final c = widget.controller;
    if (axis == _PinchAxis.spatialMorph) {
      final fromHoriz = _morphFromHorizontal;
      _liveHourH = _liveHourH.clamp(_minHourH, _maxHourH);
      if (fromHoriz) {
        c.setTimelineZoom(days: c.timelineDays, persist: true);
      } else {
        c.setTimelineZoom(hourHeight: _liveHourH, persist: true);
      }
      widget.onSpatialMorphEnd?.call(morphVel);
      setState(() {});
      return;
    }
    if (axis == _PinchAxis.verticalDensity) {
      // 若越界则弹簧回弹至极值；在有效范围内松手带温和微惯性滑停（并轻吸至 1.0× 附近防微偏）
      double targetH;
      if (_liveHourH < _minHourH) {
        targetH = _minHourH;
      } else if (_liveHourH > _maxHourH) {
        targetH = _maxHourH;
      } else {
        targetH = (_liveHourH + vel * 0.045).clamp(_minHourH, _maxHourH);
        if ((targetH - _defaultHourH).abs() < 2.4 && vel.abs() < 35.0) {
          targetH = _defaultHourH;
        }
      }
      _animateHourHeightTo(
        targetH,
        velocity: vel.clamp(-160.0, 160.0),
        anchorFocal: true,
        persistOnDone: true,
      );
      _hudTimer?.cancel();
      _hudTimer = Timer(const Duration(milliseconds: 620), () {
        if (mounted && !_pinchActive) {
          setState(() => _zoomHudText = null);
        }
      });
    } else if (axis == _PinchAxis.horizontalDays) {
      c.setTimelineZoom(days: c.timelineDays, persist: true);
      setState(() {});
    } else {
      setState(() {});
    }
  }

  void _onRawPointerDown(PointerDownEvent e) {
    if (_cardDrag != null) return;
    _activePointers[e.pointer] = e.position;
    _activeLocalPointers[e.pointer] = e.localPosition;
    if (_activePointers.length >= 2 && !_pinchActive) {
      _beginRawPinch();
    }
  }

  void _onRawPointerMove(PointerMoveEvent e) {
    if (_cardDrag != null && e.pointer == _dragPointer) {
      _activePointers[e.pointer] = e.position;
      _activeLocalPointers[e.pointer] = e.localPosition;
      final startGlobal = _dragStartGlobal;
      if (startGlobal != null) {
        final delta = e.position - startGlobal;
        _updateCardDrag(
          (_cardDrag!.isResizeBottom || _cardDrag!.isResizePrep)
              ? Offset(0, delta.dy)
              : delta,
          _lastDisplayDays.isNotEmpty ? _lastDisplayDays : _visibleDays(),
          _liveHourH,
        );
      }
      return;
    }
    if (!_activePointers.containsKey(e.pointer)) return;
    _activePointers[e.pointer] = e.position;
    _activeLocalPointers[e.pointer] = e.localPosition;
    if (_pinchActive && _activePointers.length >= 2) {
      _updateRawPinch();
    }
  }

  void _onRawPointerUpOrCancel(PointerEvent e) {
    if (_cardDrag != null && e.pointer == _dragPointer) {
      _activePointers.remove(e.pointer);
      _activeLocalPointers.remove(e.pointer);
      _dragPointer = null;
      _dragStartGlobal = null;
      _finishCardDrag(commit: e is PointerUpEvent);
      return;
    }
    _activePointers.remove(e.pointer);
    _activeLocalPointers.remove(e.pointer);
    if (_pinchActive && _activePointers.length < 2) {
      _endRawPinch();
    }
    if (_activePointers.isEmpty && _wasMultiTouch) {
      // 等全部手指彻底离屏再解锁滚动与单指横滑，杜绝松双指最后 30ms 误触发滚动/切天
      setState(() => _wasMultiTouch = false);
    }
  }

  List<DateTime> _visibleDays() {
    final c = widget.controller;
    final count = c.timelineDays.clamp(1, 7);
    final anchor = c.selectedDate;
    return List.generate(count, (i) => _addDays(anchor, i));
  }

  void _shiftDays(int delta) {
    final c = widget.controller;
    final step = c.timelineDays >= 5 ? 7 : c.timelineDays;
    HapticFeedback.selectionClick();
    c.selectDate(_addDays(c.selectedDate, delta * step));
  }

  void _onHorizontalSwipeStart(DragStartDetails details) {
    _horizSwipeAccum = 0.0;
  }

  void _onHorizontalSwipeUpdate(DragUpdateDetails details) {
    if (_cardDrag != null || _pinchActive || _wasMultiTouch) return;
    _horizSwipeAccum += details.delta.dx;
  }

  void _onHorizontalSwipeEnd(DragEndDetails details) {
    final dx = _horizSwipeAccum;
    _horizSwipeAccum = 0.0;
    if (_cardDrag != null || _pinchActive || _wasMultiTouch) return;
    final vx = details.primaryVelocity ?? 0.0;
    if (vx.abs() > 240.0) {
      _shiftDays(vx < 0 ? 1 : -1);
    } else if (dx.abs() > 58.0) {
      _shiftDays(dx < 0 ? 1 : -1);
    }
  }

  bool _onScrollNotification(ScrollNotification n) {
    if (n is ScrollUpdateNotification && n.metrics.axis == Axis.vertical) {
      final dy = n.metrics.pixels - _lastScrollOffset;
      _lastScrollOffset = n.metrics.pixels;
      if (dy > 8.0 && !widget.controller.dockCollapsed) {
        widget.controller.setDockCollapsed(true);
      } else if (dy < -12.0 && widget.controller.dockCollapsed) {
        widget.controller.setDockCollapsed(false);
      }
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final days = _visibleDays();
    final hourH = _liveHourH;
    final dayEndHour = c.prefs.clampedDayEndHour;
    final dayEndMins = dayEndHour * 60;
    final totalGridH = hourH * dayEndHour;
    final densityLive = _pinchActive || _densitySpringCtrl.isAnimating;
    final picking = c.nlPicking;
    final reduce = day0ReduceMotion(context);
    final globalCompare =
        c.prefs.screenTimeEnabled && c.prefs.gridCompareScreenTime && !picking;
    final bottomClearance = c.dockBottomClearance(
      bottomSafe: MediaQuery.paddingOf(context).bottom,
      extra: 22.0,
    );
    _currentBottomPad = bottomClearance;

    return LayoutBuilder(
      builder: (context, constraints) {
        final gridW = (constraints.maxWidth - _gutterW).clamp(120.0, 2000.0);
        _lastGridW = gridW;
        final targetColW = gridW / days.length;

        return Stack(
          children: [
            TweenAnimationBuilder<double>(
              tween: Tween<double>(
                begin: days.length.toDouble(),
                end: days.length.toDouble(),
              ),
              duration: reduce ? Duration.zero : kDay0DurationControl,
              curve: kDay0CurveOut,
              builder: (context, animDays, _) {
                final clampedAnimDays = animDays.clamp(1.0, 7.0);
                final displayCount = math
                    .max(days.length, clampedAnimDays.ceil())
                    .clamp(1, 7);
                final displayDays = displayCount == days.length
                    ? days
                    : List.generate(
                        displayCount,
                        (i) => _addDays(c.selectedDate, i),
                      );
                _lastDisplayDays = displayDays;
                final colW = gridW / clampedAnimDays;
                final spanFactor = (displayCount / clampedAnimDays).clamp(
                  1.0,
                  7.0,
                );
                final hasNonFutureDay = displayDays.any(
                  (d) => !dateOnly(d).isAfter(c.today),
                );
                final showNow = displayDays.any((d) => d == c.today);
                final stBlocksByDay = _resolveCompareStBlocks(
                  days: displayDays,
                  hourH: hourH,
                  dayEndHour: dayEndHour,
                  globalCompare: globalCompare,
                );
                final layout = c.layoutAdaptive(
                  days: displayDays,
                  hourHeight: hourH.clamp(_minHourH, _maxHourH),
                  colWidth: targetColW,
                );
                final allDayH = layout.allDayLanes > 0
                    ? layout.allDayLanes * 24.0 + 10.0
                    : 0.0;

                final drag = _cardDrag;
                final perDayBlocks = <List<AdaptiveGridBlock>>[];
                for (var i = 0; i < displayDays.length; i++) {
                  final colBlocks = drag != null
                      ? _layoutLiveDayBlocks(displayDays[i], drag)
                      : _rebalancePreferredRight(
                          i < layout.columns.length
                              ? layout.columns[i]
                              : const <AdaptiveGridBlock>[],
                          _lastMovedEventId,
                        );
                  perDayBlocks.add(colBlocks);
                }

                return TweenAnimationBuilder<double>(
                  tween: Tween<double>(
                    begin: globalCompare ? 1.0 : 0.0,
                    end: globalCompare ? 1.0 : 0.0,
                  ),
                  duration: reduce ? Duration.zero : kDay0DurationControl,
                  curve: kDay0CurveOut,
                  onEnd: () {
                    if (!globalCompare && _lastCompareStBlocks.isNotEmpty) {
                      _lastCompareStBlocks = const {};
                    }
                  },
                  builder: (context, globalCompareT, _) {
                    final compareAnimating =
                        globalCompareT > 0.001 && globalCompareT < 0.999;

                    // 若正在拖拽/拉伸某日程卡，同步该卡在真实规划轨宽度内的锚点坐标给液态时间胶囊
                    if (drag != null) {
                      for (var i = 0; i < displayDays.length; i++) {
                        if (dateOnly(displayDays[i]) !=
                            dateOnly(drag.targetDay)) {
                          continue;
                        }
                        final isFutureDay = dateOnly(
                          displayDays[i],
                        ).isAfter(c.today);
                        final colCompareT = isFutureDay ? 0.0 : globalCompareT;
                        final metrics = _columnTrackMetrics(
                          colW: colW,
                          colCompareT: colCompareT,
                        );
                        for (final b in perDayBlocks[i]) {
                          final ev = b.event;
                          final isTailBlock =
                              ev != null &&
                              (b.startMin != ev.startMin ||
                                  (ev.effectiveEndMin > dayEndMins &&
                                      b.startMin == 0 &&
                                      b.endMin < 24 * 60));
                          if (!b.isCluster &&
                              !isTailBlock &&
                              ev?.id == drag.original.id &&
                              (!drag.original.recurrence.isRecurring ||
                                  !ev!.recurrence.isRecurring) &&
                              b.startMin == drag.targetStartMin) {
                            final subW =
                                metrics.eventTrackW / b.subCols.clamp(1, 8);
                            final cardLeft =
                                _gutterW + i * colW + b.subCol * subW + 2.0;
                            final cardTop = (b.startMin / 60.0) * hourH + 1.0;
                            final cardH =
                                (((b.endMin - b.startMin).clamp(
                                              15,
                                              dayEndMins,
                                            ) /
                                            60.0) *
                                        hourH -
                                    2.0)
                                    .clamp(20.0, 2800.0);
                            final effPrepMins = drag.targetPrepMins.clamp(
                              0,
                              math.min(maxPrepMins, drag.targetStartMin),
                            );
                            final rawPrepH = effPrepMins > 0
                                ? (effPrepMins / 60.0) * hourH
                                : 0.0;
                            final effPrepH = effPrepMins > 0
                                ? math.min(
                                    math.max(rawPrepH, 16.0),
                                    math.max(0.0, cardTop),
                                  )
                                : 0.0;
                            final showPrep =
                                effPrepMins > 0 && effPrepH >= 12.0;
                            final outerTop = showPrep
                                ? (cardTop - effPrepH).clamp(0.0, totalGridH)
                                : cardTop;
                            final cardBot = cardTop + cardH;
                            final prepTopY = outerTop;
                            final topY = cardTop + 5.5;
                            final botY = math.max(topY, cardBot - 5.5);
                            final isSolid = c.prefs.cardStyle.isSolidFor(
                              drag.original.solidAccent,
                            );
                            _lastCardTopLeft = Offset(cardLeft, topY);
                            _activeCardTop = drag.isResizePrep
                                ? outerTop
                                : cardTop;
                            _activeCardBot = cardBot;
                            _activeCardIsSolid = isSolid;
                            _activeCardTranslucentEdge =
                                drag.original.striped ||
                                (isSolid && drag.isResizePrep && showPrep);
                            _targetCardAnchor = Offset(
                              cardLeft,
                              drag.isResizePrep
                                  ? prepTopY + 5.5
                                  : (drag.isResizeBottom ? botY : topY),
                            );
                            final edgeY = drag.isResizePrep
                                ? prepTopY
                                : (drag.isResizeBottom ? cardBot : cardTop);
                            _targetPillY = edgeY.clamp(
                              11.0,
                              totalGridH - 11.0,
                            );
                            break;
                          }
                        }
                        break;
                      }
                    }

                    final pillFrame = _computeLiquidPillFrame(hourH);
                    final pillSolidAccent = drag != null
                        ? drag.original.solidAccent
                        : _retractSolidAccent;
                    final pillColors = pillFrame != null
                        ? pal.liquidPillColors(
                            pillFrame.color,
                            c.prefs.cardStyle,
                            solidAccent: pillSolidAccent,
                          )
                        : null;
                    final pillFade = pillFrame != null
                        ? (pillFrame.cy, pillFrame.gutterPresence)
                        : null;

                    return Column(
                      children: [
                        // 1. 响应式 3 档日期列头（1天完整胶囊 / 2-3天单行 / 4-7天双行方角标）+ 对照副标
                        _buildDayHeaders(
                          displayDays,
                          colW,
                          pal,
                          txt,
                          targetCount: days.length,
                          spanFactor: spanFactor,
                          globalCompareT: globalCompareT,
                          hasNonFutureDay: hasNonFutureDay,
                        ),
                        // 2. 全天跨天通栏区
                        if (allDayH > 0)
                          _buildAllDayStrip(
                            displayDays,
                            layout,
                            allDayH,
                            colW,
                            pal,
                            txt,
                          ),
                        Divider(height: 1, thickness: 0.7, color: pal.gridLine),
                        // 3. 24–28 小时可缩放时间网格（原始多指双向捏合：纵向密度 1:1 丝滑缩放 + 横向 1–7 天 + 滚动自动收隐底栏）
                        Expanded(
                          child: Listener(
                            behavior: HitTestBehavior.translucent,
                            onPointerDown: _onRawPointerDown,
                            onPointerMove: _onRawPointerMove,
                            onPointerUp: _onRawPointerUpOrCancel,
                            onPointerCancel: _onRawPointerUpOrCancel,
                            child: GestureDetector(
                              behavior: HitTestBehavior.translucent,
                              onHorizontalDragStart:
                                  (_cardDrag == null &&
                                      !_pinchActive &&
                                      !_wasMultiTouch)
                                  ? _onHorizontalSwipeStart
                                  : null,
                              onHorizontalDragUpdate:
                                  (_cardDrag == null &&
                                      !_pinchActive &&
                                      !_wasMultiTouch)
                                  ? _onHorizontalSwipeUpdate
                                  : null,
                              onHorizontalDragEnd:
                                  (_cardDrag == null &&
                                      !_pinchActive &&
                                      !_wasMultiTouch)
                                  ? _onHorizontalSwipeEnd
                                  : null,
                              child: NotificationListener<ScrollNotification>(
                                onNotification: _onScrollNotification,
                                child: SingleChildScrollView(
                                  controller: _scrollCtrl,
                                  physics:
                                      (_cardDrag != null ||
                                          _pinchActive ||
                                          _wasMultiTouch)
                                      ? const NeverScrollableScrollPhysics()
                                      : const BouncingScrollPhysics(
                                          parent:
                                              AlwaysScrollableScrollPhysics(),
                                        ),
                                  padding: EdgeInsets.only(
                                    bottom: bottomClearance,
                                  ),
                                  child: SizedBox(
                                    height: totalGridH,
                                    child: Stack(
                                      clipBehavior: Clip.none,
                                      children: [
                                        Row(
                                          crossAxisAlignment:
                                              CrossAxisAlignment.start,
                                          children: [
                                            _buildTimeGutter(
                                              hourH,
                                              dayEndHour,
                                              showNow,
                                              pal,
                                              pillFade: pillFade,
                                            ),
                                            Expanded(
                                              child: ClipRect(
                                                child: Stack(
                                                  clipBehavior: Clip.none,
                                                  children: [
                                                    FractionallySizedBox(
                                                      alignment:
                                                          Alignment.topLeft,
                                                      widthFactor: spanFactor,
                                                      child: Row(
                                                        children: [
                                                          for (
                                                            var i = 0;
                                                            i <
                                                                displayDays
                                                                    .length;
                                                            i++
                                                          )
                                                            Expanded(
                                                              child: Builder(
                                                                builder: (_) {
                                                                  final d =
                                                                      displayDays[i];
                                                                  final isFutureDay =
                                                                      dateOnly(
                                                                        d,
                                                                      ).isAfter(
                                                                        c.today,
                                                                      );
                                                                  final colCompareT =
                                                                      isFutureDay
                                                                      ? 0.0
                                                                      : globalCompareT;
                                                                  final dayStBlocks =
                                                                      isFutureDay
                                                                      ? const <_TimelineStBlock>[]
                                                                      : (stBlocksByDay[formatIsoDate(
                                                                              d,
                                                                            )] ??
                                                                            const <_TimelineStBlock>[]);
                                                                  return _buildDayColumn(
                                                                    day: d,
                                                                    days:
                                                                        displayDays,
                                                                    colIdx: i,
                                                                    colW: colW,
                                                                    hourH:
                                                                        hourH,
                                                                    dayEndHour:
                                                                        dayEndHour,
                                                                    densityLive:
                                                                        densityLive,
                                                                    compareAnimating:
                                                                        compareAnimating,
                                                                    reduceMotion:
                                                                        reduce,
                                                                    colCompareT:
                                                                        colCompareT,
                                                                    stBlocks:
                                                                        dayStBlocks,
                                                                    blocks:
                                                                        perDayBlocks[i],
                                                                    picking:
                                                                        picking,
                                                                    pal: pal,
                                                                    txt: txt,
                                                                  );
                                                                },
                                                              ),
                                                            ),
                                                        ],
                                                      ),
                                                    ),
                                                    // 自然语言选位态：选中候选块身旁的 ✓ / ✕ 约束核对浮卡
                                                    if (picking)
                                                      _buildNlChecklistOverlay(
                                                        displayDays,
                                                        colW,
                                                        hourH,
                                                        dayEndHour,
                                                        pal,
                                                        txt,
                                                      ),
                                                  ],
                                                ),
                                              ),
                                            ),
                                          ],
                                        ),
                                        // 顶层跨列液态时间胶囊（近距凹弧拉丝桥 ↔ 远距离体弧线飞回/弹射）
                                        if (pillFrame != null &&
                                            pillColors != null)
                                          Positioned.fill(
                                            child: IgnorePointer(
                                              child: CustomPaint(
                                                painter: LiquidTimePillPainter(
                                                  frame: pillFrame,
                                                  pillBg: pillColors.bg,
                                                  pillFg: pillColors.fg,
                                                  specular: pillColors.specular,
                                                  dark: pal.dark,
                                                ),
                                              ),
                                            ),
                                          ),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    );
                  },
                );
              },
            ),
            // 右上角双指捏合实时天数档位徽标（平滑淡入淡出缩放，复刻 `f_76` 的 `5 days` / `7 days`）
            Positioned(
              top: 6,
              right: 14,
              child: IgnorePointer(
                child: AnimatedSwitcher(
                  duration: const Duration(milliseconds: 180),
                  switchInCurve: Curves.easeOutCubic,
                  switchOutCurve: Curves.easeInCubic,
                  transitionBuilder: (child, anim) => FadeTransition(
                    opacity: anim,
                    child: ScaleTransition(
                      scale: Tween<double>(begin: 0.9, end: 1.0).animate(anim),
                      child: child,
                    ),
                  ),
                  child: _zoomHudText == null
                      ? const SizedBox.shrink(key: ValueKey('hud-empty'))
                      : Container(
                          key: ValueKey(
                            _zoomHudIsDensity
                                ? 'hud-density'
                                : 'hud-$_zoomHudText',
                          ),
                          padding: const EdgeInsets.symmetric(
                            horizontal: 10,
                            vertical: 4,
                          ),
                          decoration: BoxDecoration(
                            color: pal.textPrimary,
                            borderRadius: BorderRadius.circular(999),
                            boxShadow: [
                              BoxShadow(
                                color: Colors.black.withValues(alpha: 0.14),
                                blurRadius: 10,
                                offset: const Offset(0, 3),
                              ),
                            ],
                          ),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              if (_zoomHudIsDensity) ...[
                                Icon(
                                  Icons.unfold_more_rounded,
                                  size: 13,
                                  color: pal.bgWindow.withValues(alpha: 0.85),
                                ),
                                const SizedBox(width: 3),
                              ],
                              Text(
                                _zoomHudText!,
                                style: TextStyle(
                                  fontSize: 11.5,
                                  fontWeight: FontWeight.w600,
                                  color: pal.bgWindow,
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }

  Widget _buildDayHeaders(
    List<DateTime> days,
    double colW,
    Day0Palette pal,
    UiText txt, {
    required int targetCount,
    required double spanFactor,
    required double globalCompareT,
    required bool hasNonFutureDay,
  }) {
    final c = widget.controller;
    final count = targetCount;
    final showLunar = c.prefs.showLunar;
    final showCompareSubHeader =
        colW >= 120.0 && hasNonFutureDay && globalCompareT > 0.001;
    final pulseDateListenable = widget.focalPulseDate;
    final pulseProgListenable = widget.focalPulseProgress;

    return Container(
      color: pal.bgWindow,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Padding(
            padding: EdgeInsets.only(
              left: _gutterW,
              right: 6,
              top: 6,
              bottom: showCompareSubHeader ? 4 : (count >= 4 ? 8 : 7),
            ),
            child: ClipRect(
              child: FractionallySizedBox(
                alignment: Alignment.centerLeft,
                widthFactor: spanFactor,
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final d in days)
                      Expanded(
                        child: GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            c.selectDate(d);
                            if (count > 1) {
                              HapticFeedback.selectionClick();
                              c.setTimelineZoom(days: 1, persist: true);
                            }
                          },
                          onLongPressStart: widget.onDayHeaderLongPress == null
                              ? null
                              : (details) {
                                  HapticFeedback.mediumImpact();
                                  widget.onDayHeaderLongPress!(
                                    d,
                                    details.globalPosition,
                                  );
                                },
                          child: _wrapWithFocalPulseHalo(
                            day: d,
                            pal: pal,
                            pulseDateListenable: pulseDateListenable,
                            pulseProgListenable: pulseProgListenable,
                            child: _buildSingleDayHeader(
                              d,
                              count,
                              showLunar,
                              pal,
                              txt,
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (showCompareSubHeader)
            ClipRect(
              child: Align(
                alignment: Alignment.topCenter,
                heightFactor: globalCompareT.clamp(0.0, 1.0),
                child: Opacity(
                  opacity: globalCompareT.clamp(0.0, 1.0),
                  child: Padding(
                    padding: const EdgeInsets.only(left: _gutterW, bottom: 4),
                    child: SizedBox(
                      height: 16,
                      child: ClipRect(
                        child: FractionallySizedBox(
                          alignment: Alignment.centerLeft,
                          widthFactor: spanFactor,
                          child: Row(
                            children: [
                              for (final d in days)
                                Expanded(
                                  child: dateOnly(d).isAfter(c.today)
                                      ? const SizedBox.shrink()
                                      : Row(
                                          children: [
                                            Expanded(
                                              flex: 54,
                                              child: Center(
                                                child: FittedBox(
                                                  fit: BoxFit.scaleDown,
                                                  child: Text(
                                                    txt.stComparePlan,
                                                    maxLines: 1,
                                                    style: TextStyle(
                                                      fontSize: 10,
                                                      fontWeight:
                                                          FontWeight.w600,
                                                      color: pal.textMuted,
                                                    ),
                                                  ),
                                                ),
                                              ),
                                            ),
                                            const SizedBox(width: 3),
                                            Expanded(
                                              flex: 46,
                                              child: Center(
                                                child: FittedBox(
                                                  fit: BoxFit.scaleDown,
                                                  child: Text(
                                                    txt.stCompareActual,
                                                    maxLines: 1,
                                                    style: TextStyle(
                                                      fontSize: 10,
                                                      fontWeight:
                                                          FontWeight.w600,
                                                      color: pal.textMuted,
                                                    ),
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
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _wrapWithFocalPulseHalo({
    required DateTime day,
    required Day0Palette pal,
    required ValueListenable<DateTime?>? pulseDateListenable,
    required ValueListenable<double>? pulseProgListenable,
    required Widget child,
  }) {
    if (pulseDateListenable == null || pulseProgListenable == null) {
      return child;
    }
    return AnimatedBuilder(
      animation: Listenable.merge([pulseDateListenable, pulseProgListenable]),
      builder: (context, inner) {
        final pd = pulseDateListenable.value;
        final pv = pulseProgListenable.value;
        if (pd == null || pv <= 0.01 || dateOnly(pd) != dateOnly(day)) {
          return inner!;
        }
        return DecoratedBox(
          decoration: BoxDecoration(
            color: pal.todayBadgeBg.withValues(
              alpha: (pal.dark ? 0.22 : 0.14) * pv,
            ),
            borderRadius: BorderRadius.circular(12),
            border: Border.all(
              color: pal.todayBadgeBg.withValues(
                alpha: (pal.dark ? 0.68 : 0.52) * pv,
              ),
              width: 1.4,
            ),
          ),
          child: inner,
        );
      },
      child: child,
    );
  }

  DailyWeather? _weatherForDay(DateTime day) {
    if (!widget.controller.prefs.weatherEnabled) return null;
    final diff = _dayDiff(day, widget.controller.today);
    if (diff < 0 || diff > 6) return null;
    return widget.weatherByDate[formatIsoDate(day)];
  }

  Widget _buildSingleDayHeader(
    DateTime d,
    int count,
    bool showLunar,
    Day0Palette pal,
    UiText txt,
  ) {
    final c = widget.controller;
    final isToday = d == c.today;
    final lunar = showLunar ? c.lunarLabel(d) : '';
    final dayIconKey = c.prefs.dayIconFor(d);
    final dayIcon = dayIconKey != null ? lookupDayIcon(dayIconKey) : null;
    final weather = _weatherForDay(d);
    final weatherVis = weather != null
        ? weatherIconAndColor(weather.kind, pal.dark)
        : null;

    if (count == 1) {
      // 1 天完整居中胶囊（今日珊瑚橙底白字，非今日柔和灰底）+ 可选右侧天气区间
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          FittedBox(
            fit: BoxFit.scaleDown,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 5,
                  ),
                  decoration: BoxDecoration(
                    color: isToday ? pal.todayBadgeBg : pal.bgPill,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        txt.fullDayPill(d),
                        style: TextStyle(
                          fontSize: 12.5,
                          fontWeight: FontWeight.w600,
                          color: isToday ? pal.todayBadgeFg : pal.textPrimary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                      if (dayIcon != null) ...[
                        const SizedBox(width: 5),
                        Icon(
                          dayIcon,
                          size: 11.5,
                          color: isToday
                              ? pal.todayBadgeFg.withValues(alpha: 0.9)
                              : pal.textMuted,
                        ),
                      ],
                    ],
                  ),
                ),
                if (weather != null && weatherVis != null) ...[
                  const SizedBox(width: 8),
                  Icon(weatherVis.icon, size: 14, color: weatherVis.color),
                  const SizedBox(width: 3),
                  Text(
                    weather.rangeTemp,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ],
            ),
          ),
          if (lunar.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Text(
                lunar,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 10, color: pal.textMuted),
              ),
            ),
        ],
      );
    }

    if (count <= 3) {
      // 2–3 天简洁单行 + 可选紧凑天气短温/农历副行
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
            decoration: BoxDecoration(
              color: isToday ? pal.todayBadgeBg : Colors.transparent,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    txt.compactDayHeader(d),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w600,
                      color: isToday ? pal.todayBadgeFg : pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                if (dayIcon != null) ...[
                  const SizedBox(width: 3.5),
                  Icon(
                    dayIcon,
                    size: 11.5,
                    color: isToday
                        ? pal.todayBadgeFg.withValues(alpha: 0.9)
                        : pal.textMuted,
                  ),
                ],
              ],
            ),
          ),
          if ((weather != null && weatherVis != null) || lunar.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: FittedBox(
                fit: BoxFit.scaleDown,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (weather != null && weatherVis != null) ...[
                      Icon(
                        weatherVis.icon,
                        size: 11.5,
                        color: weatherVis.color,
                      ),
                      const SizedBox(width: 2),
                      Text(
                        weather.shortTemp,
                        style: TextStyle(
                          fontSize: 10.5,
                          fontWeight: FontWeight.w600,
                          color: pal.textSecondary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ],
                    if (weather != null && lunar.isNotEmpty)
                      const SizedBox(width: 5),
                    if (lunar.isNotEmpty)
                      Text(
                        lunar,
                        style: TextStyle(fontSize: 9.5, color: pal.textMuted),
                      ),
                  ],
                ),
              ),
            ),
        ],
      );
    }

    // 4–7 天双行圆角方角标（复刻 `f_76` 的 `Wed / [11]`）+ 可选 12px 天气图标
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        FittedBox(
          fit: BoxFit.scaleDown,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Text(
                weekdaySingle(d, c.prefs.lang),
                style: TextStyle(
                  fontSize: 10.5,
                  fontWeight: FontWeight.w500,
                  color: isToday ? pal.todayBadgeBg : pal.textMuted,
                ),
              ),
              if (dayIcon != null) ...[
                const SizedBox(width: 2),
                Icon(
                  dayIcon,
                  size: 10,
                  color: isToday ? pal.todayBadgeBg : pal.textMuted,
                ),
              ],
            ],
          ),
        ),
        const SizedBox(height: 3),
        Container(
          width: 26,
          height: 24,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: isToday ? pal.todayBadgeBg : Colors.transparent,
            borderRadius: BorderRadius.circular(7),
          ),
          child: Text(
            '${d.day}',
            style: TextStyle(
              fontSize: 12.5,
              fontWeight: FontWeight.w700,
              color: isToday ? pal.todayBadgeFg : pal.textPrimary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
        if (weather != null && weatherVis != null)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Icon(weatherVis.icon, size: 12, color: weatherVis.color),
          ),
      ],
    );
  }

  Widget _buildAllDayStrip(
    List<DateTime> days,
    LayoutAdaptiveResult layout,
    double allDayH,
    double colW,
    Day0Palette pal,
    UiText txt,
  ) {
    final c = widget.controller;
    final prefs = c.prefs;
    final pastMode = prefs.gridPastEvents;

    return Container(
      height: allDayH,
      color: pal.bgWindow,
      child: Row(
        children: [
          SizedBox(
            width: _gutterW,
            child: Align(
              alignment: Alignment.centerRight,
              child: Padding(
                padding: const EdgeInsets.only(right: 6),
                child: Text(
                  txt.allDay,
                  style: TextStyle(fontSize: 10, color: pal.textMuted),
                ),
              ),
            ),
          ),
          Expanded(
            child: ClipRect(
              child: Stack(
                children: [
                  for (final span in layout.allDay)
                  Positioned(
                    top: 4 + span.lane * 24.0,
                    left: span.colStart * colW + 2,
                    width: (span.colSpan * colW - 4).clamp(24.0, 2000.0),
                    height: 20,
                    child: Builder(
                      builder: (_) {
                        final endDayIdx = (span.colStart + span.colSpan - 1)
                            .clamp(0, days.length - 1);
                        final isPastSpan =
                            dateOnly(days[endDayIdx]).isBefore(c.today);
                        final effColor =
                            (isPastSpan && pastMode == MonthPastEvents.gray)
                            ? CalendarColor.slate
                            : span.color;
                        final pastOpacity = isPastSpan
                            ? switch (pastMode) {
                                MonthPastEvents.normal => 1.0,
                                MonthPastEvents.dim => 0.52,
                                MonthPastEvents.gray => 0.78,
                              }
                            : 1.0;
                        final spanSolid = prefs.cardStyle.isSolidFor(
                          span.solidAccent,
                        );
                        final cc = pal.cardStyled(
                          effColor,
                          prefs.cardStyle,
                          solidAccent: span.solidAccent,
                        );
                        final classicCc = pal.card(effColor);
                        final ev = c.events.cast<CalendarEvent?>().firstWhere(
                          (e) => e?.id == span.eventId,
                          orElse: () => null,
                        );
                        final spanIcon = ev == null
                            ? null
                            : (spanSolid
                                  ? resolveEventIcon(ev)
                                  : (ev.icon != null && ev.icon!.isNotEmpty
                                        ? resolveEventIcon(ev)
                                        : null));
                        final pillRadius = prefs.cardRadius(999.0);
                        final isStriped = span.striped && !c.nlPicking;
                        final pillBg = c.nlPicking
                            ? pal.bgPill
                            : (isStriped
                                  ? stripedCardBg(
                                      cc: cc,
                                      isSolid: spanSolid,
                                      dark: pal.dark,
                                    )
                                  : cc.bg);
                        final pillFg = c.nlPicking
                            ? pal.textMuted
                            : (isStriped
                                  ? stripedCardTitleColor(
                                      classicCc: classicCc,
                                      cc: cc,
                                      isSolid: spanSolid,
                                    )
                                  : cc.title);

                        return GestureDetector(
                          onTap: ev == null
                              ? null
                              : () => c.openPeek(ev, days[span.colStart]),
                          child: Opacity(
                            opacity: c.nlPicking ? 1.0 : pastOpacity,
                            child: ClipRRect(
                              borderRadius: BorderRadius.circular(pillRadius),
                              child: Stack(
                                alignment: Alignment.centerLeft,
                                children: [
                                  Positioned.fill(
                                    child: ColoredBox(color: pillBg),
                                  ),
                                  if (isStriped)
                                    Positioned.fill(
                                      child: CustomPaint(
                                        painter: DiagonalStripesPainter(
                                          stripeColor: spanSolid
                                              ? cc.bg.withValues(alpha: 0.28)
                                              : cc.bar.withValues(
                                                  alpha: pal.dark ? 0.22 : 0.14,
                                                ),
                                        ),
                                      ),
                                    ),
                                  Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 7,
                                    ),
                                    child: Row(
                                      children: [
                                        if (spanIcon != null)
                                          Padding(
                                            padding: const EdgeInsets.only(
                                              right: 4,
                                            ),
                                            child: Icon(
                                              spanIcon,
                                              size: 11,
                                              color: c.nlPicking
                                                  ? pal.textMuted
                                                  : (spanSolid
                                                        ? pillFg
                                                        : cc.bar),
                                            ),
                                          ),
                                        Expanded(
                                          child: Text(
                                            span.title,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: TextStyle(
                                              fontSize: 11,
                                              fontWeight: FontWeight.w600,
                                              color: pillFg,
                                            ),
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        );
                      },
                    ),
                  ),
              ],
            ),
          ),
          ),
        ],
      ),
    );
  }

  Widget _buildTimeGutter(
    double hourH,
    int dayEndHour,
    bool showNow,
    Day0Palette pal, {
    (double, double)? pillFade,
  }) {
    final c = widget.controller;
    final totalGridH = hourH * dayEndHour;
    final nowTop = (c.nowMins / 60.0) * hourH;
    // 随密度压缩平滑淡隐奇数整点（37 → 27 px/h），零突兀闪烁
    final oddHourFade = ((hourH - 27.0) / 10.0).clamp(0.0, 1.0);

    double fadeForY(double y, {double maxFade = 0.94}) {
      if (pillFade == null) return 1.0;
      final dy = (y - pillFade.$1).abs();
      final prox = ((dy - 8.0) / 22.0).clamp(0.0, 1.0);
      return (1.0 - (1.0 - prox) * pillFade.$2 * maxFade).clamp(0.04, 1.0);
    }

    return SizedBox(
      width: _gutterW,
      height: totalGridH,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          for (var h = 1; h <= dayEndHour; h++)
            if ((h < dayEndHour || dayEndHour > 24) &&
                (h.isEven || h >= 24 || oddHourFade > 0.02))
              Builder(
                builder: (_) {
                  final y = h * hourH;
                  // 鲜红当前时刻胶囊 8..19px 邻近淡隐避让（DESIGN.md §3.3）
                  final nowProx = showNow
                      ? (((y - nowTop).abs() - 8.0) / 11.0).clamp(0.0, 1.0)
                      : 1.0;
                  final oddMult = (h.isEven || h >= 24) ? 1.0 : oddHourFade;
                  final opacity = fadeForY(y) * nowProx * oddMult;
                  final isMidnight = h == 24 && dayEndHour > 24;
                  final topPos = h == dayEndHour
                      ? (y - 12.0).clamp(0.0, totalGridH - 13.0)
                      : y - 6.5;
                  return Positioned(
                    top: topPos,
                    right: 6,
                    child: Opacity(
                      opacity: opacity,
                      child: Text(
                        formatMinutes(h * 60),
                        style: TextStyle(
                          fontSize: 10,
                          fontWeight: isMidnight
                              ? FontWeight.w600
                              : FontWeight.w400,
                          color: isMidnight
                              ? pal.todayBadgeBg.withValues(alpha: 0.82)
                              : pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                  );
                },
              ),
          // 鲜红当前时刻胶囊（仅今日可见时显示，液态胶囊靠近时自动淡避）
          if (showNow)
            Positioned(
              top: (nowTop - 9.0).clamp(0.0, totalGridH - 18.0),
              left: 3,
              right: 3,
              child: Opacity(
                opacity: fadeForY(nowTop, maxFade: 0.78),
                child: Container(
                  height: 18,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: pal.nowRed,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    formatMinutes(c.nowMins),
                    style: const TextStyle(
                      fontSize: 9.5,
                      fontWeight: FontWeight.w700,
                      color: Colors.white,
                      fontFeatures: [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildDayColumn({
    required DateTime day,
    required List<DateTime> days,
    required int colIdx,
    required double colW,
    required double hourH,
    required int dayEndHour,
    required bool densityLive,
    required bool compareAnimating,
    required bool reduceMotion,
    required double colCompareT,
    required List<_TimelineStBlock> stBlocks,
    required List<AdaptiveGridBlock> blocks,
    required bool picking,
    required Day0Palette pal,
    required UiText txt,
  }) {
    final c = widget.controller;
    final dayEndMins = dayEndHour * 60;
    final totalGridH = hourH * dayEndHour;
    final isToday = day == c.today;
    final nowTop = (c.nowMins / 60.0) * hourH;
    final metrics = _columnTrackMetrics(colW: colW, colCompareT: colCompareT);
    final showStTrack = colCompareT > 0.001 && metrics.stTrackW > 1.0;
    final dayCandidates = picking
        ? c.nlCandidates.where((cand) => dateOnly(cand.date) == day).toList()
        : const <SlotCandidate>[];
    final selectedCand = picking && c.nlSelectedCandidateId != null
        ? dayCandidates.cast<SlotCandidate?>().firstWhere(
            (x) => x?.id == c.nlSelectedCandidateId,
            orElse: () => null,
          )
        : null;

    // 正在拖拽的卡片置顶绘制，确保其抬起阴影不被相邻分列卡片盖住
    final normalBlocks = <AdaptiveGridBlock>[];
    final liftedBlocks = <AdaptiveGridBlock>[];
    for (final b in blocks) {
      if (!b.isCluster && _isDraggedClone(b.event)) {
        liftedBlocks.add(b);
      } else {
        normalBlocks.add(b);
      }
    }
    final orderedBlocks = [...normalBlocks, ...liftedBlocks];

    void createFromLocalPos(Offset localPos, {required bool heavy}) {
      if (colCompareT > 0.05 && localPos.dx >= metrics.eventTrackW) return;
      final rawMin = (localPos.dy / hourH) * 60.0;
      final snappedRaw = ((rawMin / 15).round() * 15).clamp(0, dayEndMins - 15);
      final DateTime targetDay;
      final int start;
      if (snappedRaw >= 24 * 60) {
        targetDay = _addDays(day, 1);
        start = (snappedRaw - 24 * 60).clamp(0, 24 * 60 - 15);
      } else {
        targetDay = day;
        start = snappedRaw.clamp(0, 24 * 60 - 15);
      }
      if (heavy) {
        HapticFeedback.mediumImpact();
      } else {
        HapticFeedback.lightImpact();
      }
      widget.onCreateAtSlot(
        targetDay,
        start,
        (start + 60).clamp(start + 15, dayEndMins),
      );
    }

    return GestureDetector(
      behavior: HitTestBehavior.translucent,
      onDoubleTapDown: (picking || _pinchActive || _wasMultiTouch)
          ? null
          : (d) => createFromLocalPos(d.localPosition, heavy: false),
      onLongPressStart: (picking || _pinchActive || _wasMultiTouch)
          ? null
          : (d) => createFromLocalPos(d.localPosition, heavy: true),
      child: Container(
        height: totalGridH,
        decoration: BoxDecoration(
          border: colIdx > 0
              ? Border(left: BorderSide(color: pal.gridLine, width: 0.7))
              : null,
        ),
        child: Stack(
          clipBehavior: Clip.none,
          children: [
            // 24:00 之后深夜延展区 2.2% 柔和底纹
            if (dayEndHour > 24)
              Positioned(
                top: 24 * hourH,
                left: 0,
                right: 0,
                height: (dayEndHour - 24) * hourH,
                child: IgnorePointer(
                  child: ColoredBox(
                    color: (pal.dark ? Colors.white : Colors.black).withValues(
                      alpha: 0.022,
                    ),
                  ),
                ),
              ),
            // 整点极细小时分隔线（含 24:00 1px 午夜分界线）
            for (var h = 1; h < dayEndHour; h++)
              Positioned(
                top: h * hourH,
                left: 0,
                right: 0,
                child: Container(
                  height: h == 24 ? 1.0 : 0.65,
                  color: h == 24 ? pal.border : pal.gridLine,
                ),
              ),
            if (hourH > 78.0)
              for (var h = 0; h < dayEndHour; h++)
                Positioned(
                  top: (h + 0.5) * hourH,
                  left: 0,
                  right: 0,
                  child: Container(
                    height: 0.5,
                    color: pal.gridLine.withValues(
                      alpha: (((hourH - 78.0) / 18.0).clamp(0.0, 1.0)) * 0.48,
                    ),
                  ),
                ),
            // 屏幕时间对照右轨（双轨卡片 / 窄列右缘律动色带，仅今日与历史日挂载）
            if (showStTrack)
              _buildStCompareTrack(
                colW: colW,
                totalGridH: totalGridH,
                metrics: metrics,
                colCompareT: colCompareT,
                hourH: hourH,
                stBlocks: stBlocks,
                pal: pal,
              ),
            // 真实日程块 / 双向缩放动态聚合灰卡
            for (final blk in orderedBlocks)
              _buildAdaptiveBlock(
                blk: blk,
                day: day,
                days: days,
                colIdx: colIdx,
                colW: colW,
                trackW: metrics.eventTrackW,
                hourH: hourH,
                dayEndHour: dayEndHour,
                densityLive: densityLive,
                compareAnimating: compareAnimating,
                reduceMotion: reduceMotion,
                picking: picking,
                pal: pal,
                txt: txt,
              ),
            // 自然语言选位态：当前选中候选块的淡绿准备/收尾预览块
            if (selectedCand != null)
              ..._buildBufferPreviewBlocks(selectedCand, hourH, pal, txt),
            // 自然语言选位态：绿/黄/红候选时段块
            for (final cand in dayCandidates)
              _buildNlCandidateBlock(cand, hourH, pal),
            // 今日鲜红色当前时间横线 + 左端小圆点
            if (isToday) ...[
              Positioned(
                top: nowTop - 0.9,
                left: 0,
                right: 0,
                child: Container(height: 1.8, color: pal.nowRed),
              ),
              Positioned(
                top: nowTop - 3.5,
                left: -3.5,
                child: Container(
                  width: 7,
                  height: 7,
                  decoration: BoxDecoration(
                    color: pal.nowRed,
                    shape: BoxShape.circle,
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _buildStCompareTrack({
    required double colW,
    required double totalGridH,
    required ({double eventTrackW, double gap, double stTrackW, bool isDualTrack})
    metrics,
    required double colCompareT,
    required double hourH,
    required List<_TimelineStBlock> stBlocks,
    required Day0Palette pal,
  }) {
    final c = widget.controller;
    final isDualTrack = metrics.isDualTrack;
    final targetStW = isDualTrack
        ? (colW - colW * 0.54 - 3.0).clamp(24.0, colW)
        : (colW * 0.14).clamp(8.0, 14.0);

    Widget buildCardsStack(double layoutW) => SizedBox(
      width: layoutW,
      height: totalGridH,
      child: Stack(
        children: [
          for (var i = 0; i < stBlocks.length; i++)
            _buildStBlockCard(
              entry: stBlocks[i],
              nextDisplayStartMin: i + 1 < stBlocks.length
                  ? stBlocks[i + 1].displayStartMin
                  : null,
              trackW: layoutW,
              hourH: hourH,
              isDualTrack: isDualTrack,
              pal: pal,
            ),
        ],
      ),
    );

    return Positioned(
      top: 0,
      bottom: 0,
      left: metrics.eventTrackW + metrics.gap,
      width: metrics.stTrackW,
      child: Opacity(
        opacity: colCompareT.clamp(0.0, 1.0),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapUp: (_pinchActive || _wasMultiTouch || _cardDrag != null)
              ? null
              : (details) {
                  final hit = _hitTestStBlock(
                    localY: details.localPosition.dy,
                    stBlocks: stBlocks,
                    hourH: hourH,
                    isDualTrack: isDualTrack,
                  );
                  if (hit != null) {
                    HapticFeedback.selectionClick();
                    c.openStPeek(StInspectorItem.fromBlock(hit.block));
                  } else if (c.peekStItem != null) {
                    HapticFeedback.selectionClick();
                    c.closeStPeek();
                  }
                },
          child: Container(
            decoration: BoxDecoration(
              color: isDualTrack
                  ? pal.bgSidebar.withValues(alpha: pal.dark ? 0.24 : 0.34)
                  : Colors.transparent,
              border: Border(
                left: BorderSide(
                  color: pal.gridLine.withValues(
                    alpha: isDualTrack ? 0.90 : 0.50,
                  ),
                  width: isDualTrack ? 0.8 : 0.5,
                ),
              ),
            ),
            child: ClipRect(
              child: isDualTrack
                  ? OverflowBox(
                      alignment: Alignment.topLeft,
                      minWidth: targetStW,
                      maxWidth: targetStW,
                      child: buildCardsStack(targetStW),
                    )
                  : buildCardsStack(metrics.stTrackW),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildStBlockCard({
    required _TimelineStBlock entry,
    required int? nextDisplayStartMin,
    required double trackW,
    required double hourH,
    required bool isDualTrack,
    required Day0Palette pal,
  }) {
    final c = widget.controller;
    final blk = entry.block;
    final geom = _computeStBlockGeom(
      entry: entry,
      nextDisplayStartMin: nextDisplayStartMin,
      hourH: hourH,
      isDualTrack: isDualTrack,
    );
    final isSelected = _isStBlockSelected(blk, c.peekStItem);
    final accent = Color(0xFF000000 | (blk.dominantColor & 0x00FFFFFF));

    void onTapBlock() {
      if (_pinchActive || _wasMultiTouch || _cardDrag != null) return;
      HapticFeedback.selectionClick();
      c.openStPeek(StInspectorItem.fromBlock(blk));
    }

    if (!isDualTrack) {
      return Positioned(
        top: geom.top,
        left: 1.5,
        right: 1.5,
        height: geom.height,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: onTapBlock,
          child: Container(
            decoration: BoxDecoration(
              color: accent.withValues(
                alpha: isSelected ? 1.0 : (pal.dark ? 0.80 : 0.74),
              ),
              borderRadius: BorderRadius.circular(999),
              border: isSelected
                  ? Border.all(
                      color: pal.dark ? Colors.white : pal.textPrimary,
                      width: 1.3,
                    )
                  : null,
              boxShadow: isSelected
                  ? [
                      BoxShadow(
                        color: accent.withValues(alpha: 0.45),
                        blurRadius: 5,
                        spreadRadius: 0.5,
                      ),
                    ]
                  : null,
            ),
          ),
        ),
      );
    }

    final textScale = MediaQuery.textScalerOf(context).scale(1.0).clamp(
      1.0,
      2.0,
    );
    final bg = accent.withValues(
      alpha: isSelected ? (pal.dark ? 0.32 : 0.23) : (pal.dark ? 0.22 : 0.15),
    );
    final borderCol = isSelected
        ? accent
        : accent.withValues(alpha: pal.dark ? 0.36 : 0.26);
    final titleFg = pal.dark
        ? const Color(0xFFEEF2FA)
        : const Color(0xFF1D222C);
    final label = blk.suggestedTitle.trim().isNotEmpty
        ? blk.suggestedTitle.trim()
        : (blk.dominantCatName.trim().isNotEmpty
              ? blk.dominantCatName.trim()
              : blk.dominantCatId);
    final radius = c.prefs.cardRadius(
      geom.height < 15.0 ? (geom.height * 0.45).clamp(2.0, 4.5) : 6.0,
    );
    final cardW = (trackW - 4.0).clamp(12.0, 2000.0);
    final showDuration = geom.height >= (34.0 * textScale) && cardW >= 44.0;
    final titleMaxLines = geom.height >= (56.0 * textScale) ? 2 : 1;

    return Positioned(
      top: geom.top,
      left: 2.0,
      right: 2.0,
      height: geom.height,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTapBlock,
        child: Container(
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(radius),
            border: Border.all(
              color: borderCol,
              width: isSelected ? 1.6 : 0.8,
            ),
            boxShadow: isSelected
                ? [
                    BoxShadow(
                      color: accent.withValues(alpha: pal.dark ? 0.36 : 0.24),
                      blurRadius: 6,
                      spreadRadius: 0.5,
                    ),
                  ]
                : null,
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(radius),
            child: Stack(
              children: [
                if (geom.height >= 6.0)
                  Positioned(
                    left: 2.5,
                    top: geom.height < 15.0 ? 1.5 : 3.0,
                    bottom: geom.height < 15.0 ? 1.5 : 3.0,
                    width: 2.5,
                    child: Container(
                      decoration: BoxDecoration(
                        color: accent,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                  ),
                if (geom.height >= 14.5)
                  Positioned.fill(
                    child: Padding(
                      padding: EdgeInsets.fromLTRB(
                        8.0,
                        geom.height < 24.0 ? 1.0 : 3.0,
                        4.5,
                        geom.height < 24.0 ? 1.0 : 3.0,
                      ),
                      child: ClipRect(
                        child: geom.height < 24.0 * textScale
                            ? Align(
                                alignment: Alignment.centerLeft,
                                child: Text(
                                  label,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 9.5,
                                    height: 1.15,
                                    fontWeight: FontWeight.w600,
                                    color: titleFg,
                                  ),
                                ),
                              )
                            : Column(
                                mainAxisSize: MainAxisSize.min,
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Flexible(
                                    child: Text(
                                      label,
                                      maxLines: titleMaxLines,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: cardW < 92.0 ? 10.0 : 11.0,
                                        height: 1.2,
                                        fontWeight: FontWeight.w600,
                                        color: titleFg,
                                      ),
                                    ),
                                  ),
                                  if (showDuration)
                                    Padding(
                                      padding: const EdgeInsets.only(top: 1.5),
                                      child: Text(
                                        formatDurationMs(blk.activeMs),
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: TextStyle(
                                          fontSize: 9.5,
                                          height: 1.15,
                                          fontWeight: FontWeight.w500,
                                          color: pal.textSecondary,
                                          fontFeatures: const [
                                            FontFeature.tabularFigures(),
                                          ],
                                        ),
                                      ),
                                    ),
                                ],
                              ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildAdaptiveBlock({
    required AdaptiveGridBlock blk,
    required DateTime day,
    required List<DateTime> days,
    required int colIdx,
    required double colW,
    required double trackW,
    required double hourH,
    required int dayEndHour,
    required bool densityLive,
    required bool compareAnimating,
    required bool reduceMotion,
    required bool picking,
    required Day0Palette pal,
    required UiText txt,
  }) {
    final c = widget.controller;
    final prefs = c.prefs;
    final dayEndMins = dayEndHour * 60;
    final top = (blk.startMin / 60.0) * hourH + 1.0;
    final rawH =
        ((blk.endMin - blk.startMin).clamp(15, dayEndMins) / 60.0) * hourH -
        2.0;
    final h = rawH.clamp(20.0, 2800.0);
    final subW = trackW / blk.subCols.clamp(1, 8);
    final left = blk.subCol * subW + 2.0;
    final width = (subW - 4.0).clamp(18.0, 2000.0);
    final compact = h < 42.0;
    final ultraNarrow = width < 82.0;

    // 1. 双向捏合动态聚合成的中性灰汇总块
    if (blk.isCluster) {
      final dur = blk.endMin - blk.startMin;
      final clusterRadius = prefs.cardRadius(8.0);
      return Positioned(
        top: top,
        left: left,
        width: width,
        height: h,
        child: GestureDetector(
          onTap: () {
            HapticFeedback.lightImpact();
            if (blk.clusterEvents.isNotEmpty) {
              if (c.timelineDays > 1) {
                c.selectDate(day);
                c.setTimelineZoom(days: 1, persist: true);
                if (_liveHourH < 54.0) {
                  _pinchFocalHour =
                      ((blk.startMin + blk.endMin) * 0.5 / 60.0).clamp(
                        0.0,
                        dayEndHour.toDouble(),
                      );
                  _pinchFocalLocalY = _scrollCtrl.hasClients
                      ? (_scrollCtrl.position.viewportDimension * 0.36)
                      : 200.0;
                  _animateHourHeightTo(_defaultHourH);
                }
              } else if (_liveHourH <= 34.0) {
                _pinchFocalHour =
                    ((blk.startMin + blk.endMin) * 0.5 / 60.0).clamp(
                      0.0,
                      dayEndHour.toDouble(),
                    );
                _pinchFocalLocalY = _scrollCtrl.hasClients
                    ? (_scrollCtrl.position.viewportDimension * 0.36)
                    : 200.0;
                _animateHourHeightTo(_defaultHourH);
              } else {
                c.openPeek(blk.clusterEvents.first, day);
              }
            }
          },
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            padding: EdgeInsets.symmetric(
              horizontal: ultraNarrow ? 4 : 8,
              vertical: compact ? 2 : 5,
            ),
            decoration: BoxDecoration(
              color: pal.dark
                  ? const Color(0xFF282B34)
                  : const Color(0xFFECEEF2),
              borderRadius: BorderRadius.circular(clusterRadius),
              border: Border.all(
                color: pal.border.withValues(alpha: 0.7),
                width: 0.8,
              ),
            ),
            child: ClipRect(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          txt.clusterCount(blk.clusterCount),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: ultraNarrow ? 10 : 11.5,
                            fontWeight: FontWeight.w700,
                            color: pal.textPrimary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      if (!ultraNarrow)
                        Flexible(
                          flex: 0,
                          child: Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 5,
                              vertical: 1,
                            ),
                            decoration: BoxDecoration(
                              color: pal.bgWindow.withValues(alpha: 0.75),
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Text(
                              formatDurationShort(dur),
                              maxLines: 1,
                              style: TextStyle(
                                fontSize: 9.5,
                                fontWeight: FontWeight.w600,
                                color: pal.textSecondary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                  if (!compact)
                    Padding(
                      padding: const EdgeInsets.only(top: 1.5),
                      child: Text(
                        '${formatMinutes(blk.startMin)}–${formatMinutes(blk.endMin)}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 9.5,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    final ev = blk.event!;
    // 候选落位态：已有日程自动褪色为中性淡灰
    if (picking) {
      return Positioned(
        top: top,
        left: left,
        width: width,
        height: h,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
          decoration: BoxDecoration(
            color: pal.dark ? const Color(0xFF23252D) : const Color(0xFFF1F2F5),
            borderRadius: BorderRadius.circular(prefs.cardRadius(6.0)),
          ),
          child: Text(
            ev.title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 11,
              fontWeight: FontWeight.w500,
              color: pal.textMuted,
            ),
          ),
        ),
      );
    }

    final isTail =
        blk.startMin != ev.startMin ||
        (ev.effectiveEndMin > dayEndMins &&
            blk.startMin == 0 &&
            blk.endMin < 24 * 60);
    final isSelected = c.peekEvent?.id == ev.id;
    final isDraggedClone = _isDraggedClone(ev);
    final isDragging = !isTail && isDraggedClone;
    final isResizing = isDragging && (_cardDrag?.isResizeBottom ?? false);
    final isResizingPrep = isDragging && (_cardDrag?.isResizePrep ?? false);
    final isLiquidBound =
        !isTail &&
        (isDragging ||
            (_pillRetractCtrl.isAnimating && _retractEventId == ev.id));

    // 历史日事件淡化 / 灰化（仅针对严格早于今日的日程）
    final isPastDay = dateOnly(day).isBefore(c.today);
    final pastMode = prefs.gridPastEvents;
    final isPast = isPastDay && !isDragging && !isSelected;
    final effColor = (isPast && pastMode == MonthPastEvents.gray)
        ? CalendarColor.slate
        : ev.color;
    final pastOpacity = isPast
        ? switch (pastMode) {
            MonthPastEvents.normal => 1.0,
            MonthPastEvents.dim => 0.52,
            MonthPastEvents.gray => 0.78,
          }
        : 1.0;

    final isSolid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final cc = pal.cardStyled(
      effColor,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(effColor);
    final isStriped = ev.striped;
    final radius = prefs.cardRadius(isSolid ? 7.0 : 6.0);

    // 锁定纯净底色（拖拽与液态回吸期间严禁切换 cc.bgHover，杜绝与胶囊产生色差断层）
    final cardBg = isStriped
        ? stripedCardBg(cc: cc, isSolid: isSolid, dark: pal.dark)
        : cc.bg;
    final titleColor = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: isSolid)
        : cc.title;
    final metaColor = isStriped ? classicCc.meta : cc.meta;
    final specularTop = Colors.white.withValues(alpha: pal.dark ? 0.22 : 0.34);

    // 准备 / 行程时间帽几何
    final activePrepMins = isTail
        ? 0
        : (isResizingPrep && _cardDrag != null
              ? _cardDrag!.targetPrepMins
              : ev.effectivePrepMins);
    final rawPrepH = activePrepMins > 0
        ? (activePrepMins / 60.0) * hourH
        : 0.0;
    final prepH = activePrepMins > 0
        ? math.min(math.max(rawPrepH, 16.0), math.max(0.0, top))
        : 0.0;
    final showPrep = activePrepMins > 0 && prepH >= 12.0;
    final prepKind = activePrepMins > 0
        ? ev.prepKind.orDefaultPrep
        : PrepKind.none;

    final outerTop = showPrep ? (top - prepH).clamp(0.0, double.infinity) : top;
    final outerH = showPrep ? h + prepH : h;

    final cardLeftInGrid = _gutterW + colIdx * colW + left;
    final cardTopY = top + 5.5;
    final prepTopY = outerTop + 5.5;
    final cardBotY = math.max(cardTopY, top + h - 5.5);
    final canBottomResize =
        isResizing || (!isTail && !ultraNarrow && h >= 28.0 && isSelected);
    final canPrepDrag =
        isResizingPrep || (!isTail && !ultraNarrow && isSelected);
    final topHitH = outerH >= 56.0 ? 24.0 : math.min(24.0, outerH * 0.44);
    final botHitH = h >= 56.0 ? 24.0 : math.min(24.0, h * 0.44);

    final posAnimDur =
        (densityLive || compareAnimating || reduceMotion || isResizingPrep)
        ? Duration.zero
        : Duration(milliseconds: isDragging ? 80 : 240);

    // 图标解析：Solid 使用 resolveEventIcon，Classic 仅显示用户主动指定的自定义图标
    final evIcon = isSolid
        ? resolveEventIcon(ev)
        : (ev.icon != null && ev.icon!.isNotEmpty
              ? resolveEventIcon(ev)
              : null);

    // 自适应标题排版 + 底部时间开关 + 右下角拉伸时长胶囊防遮挡校验
    final timeAtBottom = prefs.cardTimeAtBottom;
    final showBottomTime = timeAtBottom && h >= 34.0 && !ultraNarrow;
    final showClassicTopTime = !isSolid && !timeAtBottom && !compact && !ultraNarrow;
    final wantClassicInlineTime =
        !isSolid && !timeAtBottom && compact && !ultraNarrow;

    final padX = isSolid
        ? (ultraNarrow ? 4.0 : 7.5)
        : (ultraNarrow ? 3.5 : 6.0);
    final padY = isSolid
        ? (compact ? 2.0 : 5.0)
        : (compact ? 1.5 : 4.0);
    final leftBarAllowance = isSolid ? 0.0 : 6.0;
    final iconW = (evIcon != null && !ultraNarrow) ? 16.5 : 0.0;
    final showRecIcon =
        (ev.recurrence.isRecurring || ev.isRecurringException) && !ultraNarrow;
    final recW = showRecIcon ? 14.0 : 0.0;
    final availTitleW =
        (width - leftBarAllowance - padX * 2 - iconW - recW).clamp(8.0, 2000.0);
    final availTitleH = (showBottomTime && isSolid)
        ? math.max(h - 14.0, 18.0)
        : h;
    final titleLayout = fitCardTitleLayout(
      title: ev.title,
      availWidth: availTitleW,
      availHeight: availTitleH,
      isSolid: isSolid,
      defaultFontSize: ultraNarrow ? 10.5 : 12.0,
      hasInlineTime: wantClassicInlineTime,
    );

    final durMins = (blk.endMin - blk.startMin).clamp(15, dayEndMins);
    final durLabel = formatDurationShort(durMins);
    final estPillW = durLabel.length * 6.0 + 12.0;
    final showResizePill =
        isResizing &&
        resizeDurPillFits(
          title: ev.title,
          cardWidth: width,
          cardHeight: h,
          pillWidth: estPillW,
          fontSize: titleLayout.fontSize,
          isSolid: isSolid,
          timeAtBottom: timeAtBottom,
          textAvailWidth: availTitleW,
        );

    final availTimeW = (width - leftBarAllowance - padX * 2 -
            (showResizePill ? estPillW + 8.0 : 0.0))
        .clamp(18.0, 2000.0);
    final adaptiveTimeText = formatBottomTimeAdaptive(
      startMin: blk.startMin,
      endMin: blk.endMin,
      availWidth: availTimeW,
    );

    // 统一外边框（液态绑定期严禁加黑框或粗色条双竖线）
    final BoxBorder? outerBorder;
    if (isSolid) {
      if (isLiquidBound) {
        outerBorder = null;
      } else if (isSelected) {
        outerBorder = Border.all(
          color: titleColor.withValues(alpha: 0.78),
          width: 1.4,
        );
      } else if (isStriped) {
        outerBorder = Border.all(
          color: cc.bg.withValues(alpha: 0.58),
          width: 1.0,
        );
      } else if (showPrep) {
        outerBorder = Border.all(
          color: cc.bg.withValues(alpha: pal.dark ? 0.52 : 0.48),
          width: 0.8,
        );
      } else {
        outerBorder = null;
      }
    } else {
      if (isLiquidBound) {
        outerBorder = Border.all(
          color: cc.border.withValues(alpha: 0.78),
          width: 0.9,
        );
      } else if (isSelected) {
        outerBorder = Border.all(color: cc.bar, width: 1.3);
      } else {
        outerBorder = Border.all(
          color: cc.border.withValues(alpha: 0.55),
          width: 0.7,
        );
      }
    }

    final titleRow = Row(
      crossAxisAlignment: compact
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.start,
      children: [
        if (evIcon != null && !ultraNarrow)
          Padding(
            padding: EdgeInsets.only(right: 4.5, top: compact ? 0 : 1),
            child: Icon(
              evIcon,
              size: titleLayout.fontSize <= 10.0 ? 10.5 : 12.0,
              color: isSolid ? titleColor : cc.bar,
            ),
          ),
        Expanded(
          child: Text(
            ev.title,
            maxLines: titleLayout.maxLines,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: titleLayout.fontSize,
              fontWeight: FontWeight.w600,
              height: 1.22,
              color: titleColor,
              decoration: ev.completed ? TextDecoration.lineThrough : null,
            ),
          ),
        ),
        if (wantClassicInlineTime && titleLayout.showInlineTime) ...[
          const SizedBox(width: 4),
          Text(
            formatMinutes(blk.startMin),
            style: TextStyle(
              fontSize: 9.5,
              color: metaColor,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
        if (showRecIcon)
          Padding(
            padding: EdgeInsets.only(left: 3, top: compact ? 0 : 1.5),
            child: Icon(
              Icons.repeat_rounded,
              size: 10.5,
              color: metaColor.withValues(
                alpha: ev.isRecurringException ? 0.42 : 0.85,
              ),
            ),
          ),
      ],
    );

    final Widget mainContent = Padding(
      padding: EdgeInsets.symmetric(horizontal: padX, vertical: padY),
      child: ClipRect(
        child: compact && !showBottomTime
            ? Align(alignment: Alignment.centerLeft, child: titleRow)
            : Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisAlignment: showBottomTime
                    ? MainAxisAlignment.spaceBetween
                    : MainAxisAlignment.start,
                children: [
                  Flexible(child: titleRow),
                  if (showClassicTopTime)
                    Padding(
                      padding: const EdgeInsets.only(top: 1.5),
                      child: Text(
                        adaptiveTimeText,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 10,
                          color: metaColor,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                  if (showBottomTime)
                    Padding(
                      padding: EdgeInsets.only(
                        top: 2,
                        right: showResizePill ? estPillW + 8.0 : 0.0,
                      ),
                      child: Text(
                        adaptiveTimeText,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 10,
                          fontWeight: FontWeight.w500,
                          color: metaColor.withValues(alpha: 0.92),
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                ],
              ),
      ),
    );

    final Widget mainCardBody = Stack(
      children: [
        Positioned.fill(child: ColoredBox(color: cardBg)),
        if (isStriped)
          Positioned.fill(
            child: CustomPaint(
              painter: DiagonalStripesPainter(
                stripeColor: isSolid
                    ? cc.bg.withValues(alpha: 0.28)
                    : cc.bar.withValues(alpha: pal.dark ? 0.22 : 0.14),
              ),
            ),
          ),
        if (isDragging && !showPrep)
          Positioned(
            top: 0,
            left: isSolid ? 4 : 6,
            right: 4,
            height: 1.2,
            child: Container(color: specularTop),
          ),
        if (isSolid)
          Positioned.fill(child: mainContent)
        else
          Positioned.fill(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.only(left: 3, top: 3, bottom: 3),
                  child: Container(
                    width: 3,
                    decoration: BoxDecoration(
                      color: cc.bar,
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(999.0),
                      ),
                    ),
                  ),
                ),
                Expanded(child: mainContent),
              ],
            ),
          ),
        // 拉伸时长时右下角浮现极简时长小胶囊（仅 resizeDurPillFits 为真时绘出，DESIGN.md §2.1）
        if (showResizePill)
          Positioned(
            right: 5.5,
            bottom: 4.5,
            child: _buildResizeDurPill(
              durLabel: durLabel,
              isSolid: isSolid,
              cc: cc,
              titleColor: titleColor,
              dark: pal.dark,
            ),
          ),
      ],
    );

    return AnimatedPositioned(
      key: ValueKey(
        isTail
            ? (isDraggedClone
                  ? 'ev-drag-tail-${ev.id}-${formatIsoDate(day)}'
                  : 'ev-tail-${ev.id}-${formatIsoDate(day)}')
            : (isDraggedClone ? 'ev-drag-${ev.id}' : 'ev-${ev.id}'),
      ),
      duration: posAnimDur,
      curve: Curves.easeOutCubic,
      top: outerTop,
      left: left,
      width: width,
      height: outerH,
      child: Opacity(
        opacity: pastOpacity,
        child: Stack(
          children: [
            Positioned.fill(
              child: GestureDetector(
                onTap: () {
                  HapticFeedback.selectionClick();
                  c.openPeek(ev, isTail ? _addDays(day, -1) : day);
                },
                onLongPressStart: isTail
                    ? null
                    : (d) => _startCardDrag(
                        ev,
                        day,
                        kind: _CardDragKind.move,
                        colIdx: colIdx,
                        colW: colW,
                        hourH: hourH,
                        cardAnchorInGrid: Offset(cardLeftInGrid, cardTopY),
                        cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
                        globalOrigin: d.globalPosition,
                      ),
                onLongPressMoveUpdate: isTail
                    ? null
                    : (d) {
                        if (_dragPointer == null) {
                          _updateCardDrag(d.offsetFromOrigin, days, hourH);
                        }
                      },
                onLongPressEnd: isTail
                    ? null
                    : (_) {
                        if (_dragPointer == null) {
                          _finishCardDrag(commit: true);
                        }
                      },
                onLongPressCancel: isTail
                    ? null
                    : () {
                        if (_dragPointer == null) {
                          _finishCardDrag(commit: false);
                        }
                      },
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 160),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(radius),
                    border: outerBorder,
                    boxShadow: isDragging
                        ? [
                            BoxShadow(
                              color: Colors.black.withValues(
                                alpha: pal.dark ? 0.42 : 0.17,
                              ),
                              blurRadius: 14,
                              offset: const Offset(0, 6),
                            ),
                          ]
                        : null,
                  ),
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(radius),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (showPrep)
                          SizedBox(
                            height: prepH,
                            child: _buildPrepCap(
                              prepMins: activePrepMins,
                              prepKind: prepKind,
                              prepH: prepH,
                              width: width,
                              isSolid: isSolid,
                              cc: cc,
                              classicCc: classicCc,
                              dark: pal.dark,
                              specularTop: isDragging ? specularTop : null,
                            ),
                          ),
                        Expanded(child: mainCardBody),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            // 顶部行程 / 准备时长拖拽手柄（24px 隐形热区，仅选中态展示，拖拽期保活不断触，点击/长按穿透）
            if (canPrepDrag)
              Positioned(
                key: ValueKey('prep-handle-${ev.id}'),
                top: 0,
                left: 0,
                right: 0,
                height: topHitH,
                child: GestureDetector(
                  behavior: HitTestBehavior.translucent,
                  onVerticalDragStart: (d) => _startCardDrag(
                    ev,
                    day,
                    kind: _CardDragKind.resizePrep,
                    colIdx: colIdx,
                    colW: colW,
                    hourH: hourH,
                    cardAnchorInGrid: Offset(cardLeftInGrid, prepTopY),
                    cardTopLeftInGrid: Offset(cardLeftInGrid, prepTopY),
                    globalOrigin: d.globalPosition,
                  ),
                  onVerticalDragUpdate: (d) {
                    if (_cardDrag == null || _dragPointer != null) return;
                    _resizeAccumDy += d.delta.dy;
                    _updateCardDrag(Offset(0, _resizeAccumDy), days, hourH);
                  },
                  onVerticalDragEnd: (_) {
                    if (_dragPointer == null) _finishCardDrag(commit: true);
                  },
                  onVerticalDragCancel: () {
                    if (_dragPointer == null) _finishCardDrag(commit: false);
                  },
                  child: IgnorePointer(
                    child: Align(
                      alignment: Alignment.topCenter,
                      child: Container(
                        width: 20,
                        height: 2.5,
                        margin: const EdgeInsets.only(top: 3),
                        decoration: BoxDecoration(
                          color: (isSolid ? classicCc.bar : cc.bar).withValues(
                            alpha: (isSelected || isResizingPrep) ? 0.58 : 0.32,
                          ),
                          borderRadius: BorderRadius.circular(999),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            // 底边拉伸手柄（22×3px 胶囊 + 24px 隐形热区，仅选中态展示，拖拽期保活，点击/长按穿透，静置零压字红线 DESIGN.md §2.3）
            if (canBottomResize)
              Positioned(
                key: ValueKey('bot-handle-${ev.id}'),
                bottom: 0,
                left: 0,
                right: 0,
                height: botHitH,
                child: GestureDetector(
                  behavior: HitTestBehavior.translucent,
                  onVerticalDragStart: (d) => _startCardDrag(
                    ev,
                    day,
                    kind: _CardDragKind.resizeBottom,
                    colIdx: colIdx,
                    colW: colW,
                    hourH: hourH,
                    cardAnchorInGrid: Offset(cardLeftInGrid, cardBotY),
                    cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
                    globalOrigin: d.globalPosition,
                  ),
                  onVerticalDragUpdate: (d) {
                    if (_cardDrag == null || _dragPointer != null) return;
                    _resizeAccumDy += d.delta.dy;
                    _updateCardDrag(Offset(0, _resizeAccumDy), days, hourH);
                  },
                  onVerticalDragEnd: (_) {
                    if (_dragPointer == null) _finishCardDrag(commit: true);
                  },
                  onVerticalDragCancel: () {
                    if (_dragPointer == null) _finishCardDrag(commit: false);
                  },
                  child: IgnorePointer(
                    child: Align(
                      alignment: Alignment.bottomCenter,
                      child: Container(
                        width: 22,
                        height: 3,
                        margin: const EdgeInsets.only(bottom: 3),
                        decoration: BoxDecoration(
                          color: (isSolid ? titleColor : cc.bar).withValues(
                            alpha: 0.48,
                          ),
                          borderRadius: BorderRadius.circular(999),
                        ),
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

  Widget _buildPrepCap({
    required int prepMins,
    required PrepKind prepKind,
    required double prepH,
    required double width,
    required bool isSolid,
    required CardColors cc,
    required CardColors classicCc,
    required bool dark,
    Color? specularTop,
  }) {
    final capBg = isSolid
        ? cc.bg.withValues(alpha: dark ? 0.24 : 0.18)
        : cc.bg.withValues(alpha: dark ? 0.58 : 0.72);
    final iconColor = isSolid ? classicCc.title : cc.bar;
    final labelColor = isSolid ? classicCc.title : cc.meta;
    final durText = formatDurationShort(prepMins);
    final stacked = prepH >= 36.0 && width >= 46.0;
    final ultraNarrow = width < 52.0;

    return Stack(
      children: [
        Positioned.fill(child: ColoredBox(color: capBg)),
        if (isSolid)
          Positioned.fill(
            child: CustomPaint(
              painter: SolidPrepHatchPainter(
                lineColor: cc.bg.withValues(alpha: dark ? 0.28 : 0.24),
              ),
            ),
          )
        else
          Positioned(
            left: 3,
            top: 2,
            bottom: 2,
            width: 3,
            child: CustomPaint(
              painter: PrepDashedBarPainter(color: cc.bar),
            ),
          ),
        if (specularTop != null)
          Positioned(
            top: 0,
            left: 4,
            right: 4,
            height: 1.2,
            child: Container(color: specularTop),
          ),
        // 底部分隔细线，清晰界定准备期与日程正式开始时刻
        Positioned(
          left: isSolid ? 0 : 9,
          right: isSolid ? 0 : 4,
          bottom: 0,
          height: 1,
          child: ColoredBox(
            color: (isSolid ? cc.bg : cc.bar).withValues(alpha: 0.34),
          ),
        ),
        Positioned.fill(
          child: Padding(
            padding: EdgeInsets.fromLTRB(
              isSolid ? (ultraNarrow ? 4 : 7) : (ultraNarrow ? 8 : 10),
              stacked ? 5 : 1,
              ultraNarrow ? 3 : 6,
              1,
            ),
            child: ClipRect(
              child: stacked
                  ? Column(
                      mainAxisAlignment: MainAxisAlignment.start,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Icon(prepKindIcon(prepKind), size: 11.5, color: iconColor),
                        const SizedBox(height: 1.5),
                        Text(
                          durText,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 10,
                            fontWeight: FontWeight.w600,
                            color: labelColor,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ],
                    )
                  : Row(
                      crossAxisAlignment: CrossAxisAlignment.center,
                      children: [
                        Icon(
                          prepKindIcon(prepKind),
                          size: ultraNarrow ? 9.5 : 10.5,
                          color: iconColor,
                        ),
                        if (!ultraNarrow) ...[
                          const SizedBox(width: 3.5),
                          Flexible(
                            child: Text(
                              durText,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: 9.5,
                                fontWeight: FontWeight.w600,
                                color: labelColor,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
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
    );
  }

  Widget _buildResizeDurPill({
    required String durLabel,
    required bool isSolid,
    required CardColors cc,
    required Color titleColor,
    required bool dark,
  }) {
    return Container(
      height: 17,
      padding: const EdgeInsets.symmetric(horizontal: 6),
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: isSolid
            ? titleColor.withValues(alpha: 0.14)
            : cc.bar.withValues(alpha: dark ? 0.24 : 0.16),
        borderRadius: BorderRadius.circular(999),
      ),
      child: Text(
        durLabel,
        maxLines: 1,
        style: TextStyle(
          fontSize: 9.5,
          fontWeight: FontWeight.w700,
          color: titleColor,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    );
  }

  List<Widget> _buildBufferPreviewBlocks(
    SlotCandidate cand,
    double hourH,
    Day0Palette pal,
    UiText txt,
  ) {
    final c = widget.controller;
    final title = c.nlSpec?.title.isNotEmpty == true
        ? c.nlSpec!.title
        : txt.newEvent;
    final bufBg = pal.dark
        ? const Color(0xFF14532D).withValues(alpha: 0.8)
        : const Color(0xFFBBF7D0);
    final bufFg = pal.dark ? const Color(0xFFDCFCE7) : const Color(0xFF14532D);

    final out = <Widget>[];
    for (final item in [
      (cand.prepSlot, txt.prepSuffix),
      (cand.followupSlot, txt.followupSuffix),
    ]) {
      final slot = item.$1;
      if (slot == null) continue;
      final top = (slot.$1 / 60.0) * hourH + 1.0;
      final h = (((slot.$2 - slot.$1).clamp(15, 240) / 60.0) * hourH - 2.0)
          .clamp(20.0, 200.0);
      out.add(
        Positioned(
          top: top,
          left: 3,
          right: 3,
          height: h,
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 7),
            alignment: Alignment.centerLeft,
            decoration: BoxDecoration(
              color: bufBg,
              borderRadius: BorderRadius.circular(c.prefs.cardRadius(7.0)),
            ),
            child: Row(
              children: [
                Flexible(
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w600,
                      color: bufFg,
                    ),
                  ),
                ),
                const SizedBox(width: 5),
                Text(
                  item.$2,
                  style: TextStyle(
                    fontSize: 10,
                    fontWeight: FontWeight.w500,
                    color: bufFg.withValues(alpha: 0.8),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    }
    return out;
  }

  Widget _buildNlCandidateBlock(
    SlotCandidate cand,
    double hourH,
    Day0Palette pal,
  ) {
    final c = widget.controller;
    final (fill, fg) = pal.candidateColors(cand.tier);
    final selected = c.nlSelectedCandidateId == cand.id;
    final top = (cand.startMin / 60.0) * hourH + 1.0;
    final h = (((cand.endMin - cand.startMin).clamp(20, 480) / 60.0) * hourH -
            2.0)
        .clamp(24.0, 400.0);

    return Positioned(
      top: top,
      left: 3,
      right: 3,
      height: h,
      child: GestureDetector(
        onTap: () {
          HapticFeedback.lightImpact();
          if (selected) {
            c.commitNlCandidate(cand);
          } else {
            c.selectNlCandidate(cand.id);
          }
        },
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
          decoration: BoxDecoration(
            color: fill,
            borderRadius: BorderRadius.circular(c.prefs.cardRadius(7.0)),
            border: selected
                ? Border.all(color: pal.textPrimary, width: 1.8)
                : null,
            boxShadow: selected
                ? [
                    BoxShadow(
                      color: Colors.black.withValues(alpha: 0.14),
                      blurRadius: 10,
                      offset: const Offset(0, 3),
                    ),
                  ]
                : null,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '${formatMinutes(cand.startMin)}–${formatMinutes(cand.endMin)}',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 11,
                  fontWeight: FontWeight.w700,
                  color: fg,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              if (h >= 42 && (c.nlSpec?.title.isNotEmpty ?? false))
                Text(
                  c.nlSpec!.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 10.5,
                    fontWeight: FontWeight.w500,
                    color: fg.withValues(alpha: 0.84),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildNlChecklistOverlay(
    List<DateTime> days,
    double colW,
    double hourH,
    int dayEndHour,
    Day0Palette pal,
    UiText txt,
  ) {
    final c = widget.controller;
    final selId = c.nlSelectedCandidateId;
    if (selId == null) return const SizedBox.shrink();
    final cand = c.nlCandidates.cast<SlotCandidate?>().firstWhere(
      (x) => x?.id == selId,
      orElse: () => null,
    );
    if (cand == null || cand.checks.isEmpty) return const SizedBox.shrink();
    final colIdx = days.indexWhere((d) => d == dateOnly(cand.date));
    if (colIdx < 0) return const SizedBox.shrink();

    const cardW = 164.0;
    final totalW = colW * days.length;
    final preferRight = (colIdx + 1) * colW + cardW + 8 <= totalW;
    final left = preferRight
        ? (colIdx + 1) * colW + 6
        : (colIdx * colW - cardW - 6).clamp(6.0, (totalW - cardW - 6).clamp(6.0, 2000.0));
    final top = ((cand.startMin / 60.0) * hourH).clamp(
      8.0,
      (hourH * dayEndHour - 180.0).clamp(8.0, 2800.0),
    );
    final okCol = pal.dark ? const Color(0xFF4ADE80) : const Color(0xFF16A34A);

    return Positioned(
      top: top,
      left: left,
      width: cardW,
      child: Container(
        padding: const EdgeInsets.all(10),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: pal.border),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: 0.14),
              blurRadius: 16,
              offset: const Offset(0, 6),
            ),
          ],
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final chk in cand.checks)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Row(
                  children: [
                    Icon(
                      chk.satisfied ? Icons.check_rounded : Icons.close_rounded,
                      size: 13,
                      color: chk.satisfied ? okCol : pal.textMuted,
                    ),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        chk.label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w500,
                          color: chk.satisfied
                              ? pal.textPrimary
                              : pal.textMuted,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            const SizedBox(height: 6),
            SizedBox(
              width: double.infinity,
              height: 28,
              child: FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor: pal.textPrimary,
                  foregroundColor: pal.bgWindow,
                  padding: EdgeInsets.zero,
                  shape: const StadiumBorder(),
                ),
                onPressed: () {
                  HapticFeedback.mediumImpact();
                  c.commitNlCandidate(cand);
                },
                child: Text(
                  txt.createNow,
                  style: const TextStyle(
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

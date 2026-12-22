import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';
import 'liquid_time_pill.dart';

/// 复刻 Calico 手机端时间轴核心交互：
/// 1. 纵向双指捏合缩放小时高度（24–108 px/h）+ 实时语义 LOD 灰卡合并/拆开
/// 2. 横向双指捏合连续切换 1–7 天 + 线性马达轻震 + 列头 3 档响应式变形 + 窄列智能聚合
/// 3. 滚动自动收隐底部导航层（最大化视野）
/// 4. 柔和 / 色块（无色条 + 仅显标题 + 自动图标）双卡片样式 + 自然语言候选时段直选
class Day0TimelineView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(DateTime date, int startMin, int endMin) onCreateAtSlot;

  const Day0TimelineView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onCreateAtSlot,
  });

  @override
  State<Day0TimelineView> createState() => _Day0TimelineViewState();
}

class _ActiveCardDrag {
  final CalendarEvent original;
  final DateTime originDay;
  final bool isResizeBottom;
  DateTime targetDay;
  int targetStartMin;
  int targetEndMin;

  _ActiveCardDrag({
    required this.original,
    required this.originDay,
    required this.isResizeBottom,
    required this.targetDay,
    required this.targetStartMin,
    required this.targetEndMin,
  });

  int get anchorMin => isResizeBottom ? targetEndMin : targetStartMin;
  int get durationMins => (targetEndMin - targetStartMin).clamp(15, 24 * 60);
}

enum _PinchAxis { undecided, horizontalDays, verticalDensity }

class _Day0TimelineViewState extends State<Day0TimelineView>
    with TickerProviderStateMixin {
  static const double _gutterW = 48.0;
  static const double _pillFullW = 44.0;
  static const double _pillFullH = 21.0;
  static const double _minHourH = 24.0;
  static const double _maxHourH = 108.0;
  static const double _defaultHourH = 62.0;
  static const double _bottomPad = 120.0;

  late final ScrollController _scrollCtrl;
  late final AnimationController _pillLaunchCtrl;
  late final AnimationController _pillRetractCtrl;
  late final AnimationController _densitySpringCtrl;
  late final Ticker _springTicker;
  Duration _lastSpringElapsed = Duration.zero;

  // 原始多指双指捏合状态（绕开 SingleChildScrollView 垂直手势竞技场劫持，1:1 丝滑跟手）
  final Map<int, Offset> _activePointers = {};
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
  double? _pendingAnchorScroll;
  String? _zoomHudText;
  bool _zoomHudIsDensity = false;
  Timer? _hudTimer;
  double _lastScrollOffset = 0.0;
  double _horizSwipeAccum = 0.0;

  // 直接拖拽 / 底边拉长时长 + 液态时间胶囊状态（1:1 复刻桌面端与参考视频）
  _ActiveCardDrag? _cardDrag;
  String? _lastMovedEventId;
  double _dragOriginStartY = 0.0;
  double _dragOriginEndY = 0.0;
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
  Offset _retractFrom = Offset.zero;
  Offset _retractTo = Offset.zero;
  int _retractMinutes = 0;
  CalendarColor _retractColor = CalendarColor.mint;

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

  void _startCardDrag(
    CalendarEvent ev,
    DateTime day, {
    required bool isResizeBottom,
    required int colIdx,
    required double colW,
    required double hourH,
    required Offset cardAnchorInGrid,
    required Offset cardTopLeftInGrid,
  }) {
    if (_pinchActive || _wasMultiTouch) return;
    HapticFeedback.mediumImpact();
    _lastColW = colW;
    _dragOriginColIdx = colIdx;
    _dragOriginStartY = (ev.startMin / 60.0) * hourH;
    _dragOriginEndY = (ev.endMin / 60.0) * hourH;
    _resizeAccumDy = 0.0;

    // 若水滴正在回吸半途再次抓起，直接从当前飞行点无缝反弹出（Apple 可中断物理）
    final startFrom = _pillRetractCtrl.isAnimating
        ? _livePillPos
        : cardAnchorInGrid;
    _pillRetractCtrl.stop();
    _launchFrom = startFrom;
    _targetCardAnchor = cardAnchorInGrid;
    _animCardAnchor = cardAnchorInGrid;
    _lastCardTopLeft = cardTopLeftInGrid;
    final edgeY = isResizeBottom ? _dragOriginEndY : _dragOriginStartY;
    _targetPillY = edgeY.clamp(11.0, hourH * 24.0 - 11.0);
    _animPillY = _targetPillY;

    setState(() {
      _cardDrag = _ActiveCardDrag(
        original: ev,
        originDay: day,
        isResizeBottom: isResizeBottom,
        targetDay: day,
        targetStartMin: ev.startMin,
        targetEndMin: ev.endMin,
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

    var changed = false;
    if (drag.isResizeBottom) {
      final rawEndY = _dragOriginEndY + totalDelta.dy;
      final rawMin = (rawEndY / hourH) * 60.0;
      final snapped = ((rawMin / 15.0).round() * 15).clamp(
        drag.targetStartMin + 15,
        24 * 60,
      );
      if (snapped != drag.targetEndMin) {
        drag.targetEndMin = snapped;
        changed = true;
      }
    } else {
      final dur = drag.original.durationMins;
      final rawStartY = _dragOriginStartY + totalDelta.dy;
      final rawMin = (rawStartY / hourH) * 60.0;
      final snapped = ((rawMin / 15.0).round() * 15).clamp(0, 24 * 60 - dur);
      if (snapped != drag.targetStartMin) {
        drag.targetStartMin = snapped;
        drag.targetEndMin = (snapped + dur).clamp(15, 24 * 60);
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
    if (_springTicker.isActive) {
      _springTicker.stop();
    }

    // 无论移动或底边拉长，松手水滴一律飞回卡片左上角（复刻视频 `m4_fly_back` / `m5_v2_retract`）
    _retractFrom = _livePillPos;
    _retractTo = _lastCardTopLeft;
    _retractMinutes = drag.anchorMin;
    _retractColor = drag.original.color;
    _pillLaunchCtrl.stop();
    _pillRetractCtrl.forward(from: 0.0);

    if (commit) {
      final orig = drag.original;
      final deltaDays = drag.targetDay.difference(drag.originDay).inDays;
      if (deltaDays != 0 ||
          orig.startMin != drag.targetStartMin ||
          orig.endMin != drag.targetEndMin) {
        _lastMovedEventId = orig.id;
        HapticFeedback.lightImpact();
        final nextStartDate = orig.recurrence.isRecurring
            ? orig.startDate.add(Duration(days: deltaDays))
            : drag.targetDay;
        final nextEndDate = orig.recurrence.isRecurring
            ? orig.endDate.add(Duration(days: deltaDays))
            : drag.targetDay;
        widget.controller.upsertEvent(
          orig.copyWith(
            startDate: nextStartDate,
            endDate: nextEndDate,
            startMin: drag.targetStartMin,
            endMin: drag.targetEndMin,
          ),
        );
      }
    }
    setState(() {});
  }

  /// 拖拽期单日实时冲突分列排版（与 Rust `layout_day_timed` 算法一致，用于拖动中无缝弹簧避让）。
  List<AdaptiveGridBlock> _layoutLiveDayBlocks(
    DateTime day,
    _ActiveCardDrag drag,
  ) {
    final c = widget.controller;
    final raw = <CalendarEvent>[];
    for (final ev in c.visibleEvents) {
      if (ev.allDay) continue;
      if (ev.id == drag.original.id) {
        final deltaDays = drag.targetDay.difference(drag.originDay).inDays;
        final shiftedStart = ev.recurrence.isRecurring
            ? ev.startDate.add(Duration(days: deltaDays))
            : drag.targetDay;
        final matches = ev.recurrence.isRecurring
            ? ev.recurrence.matchesDay(shiftedStart, day)
            : dateOnly(drag.targetDay) == dateOnly(day);
        if (matches) {
          raw.add(
            ev.copyWith(
              startDate: shiftedStart,
              endDate: shiftedStart,
              startMin: drag.targetStartMin,
              endMin: drag.targetEndMin,
            ),
          );
        }
      } else if (ev.recurrence.matchesDay(ev.startDate, day)) {
        raw.add(ev);
      }
    }
    raw.sort((a, b) {
      final cs = a.startMin.compareTo(b.startMin);
      if (cs != 0) return cs;
      final ce = b.endMin.compareTo(a.endMin);
      return ce != 0 ? ce : a.title.compareTo(b.title);
    });

    final out = <AdaptiveGridBlock>[];
    var i = 0;
    while (i < raw.length) {
      var clusterEnd = raw[i].endMin;
      var j = i + 1;
      while (j < raw.length && raw[j].startMin < clusterEnd) {
        if (raw[j].endMin > clusterEnd) clusterEnd = raw[j].endMin;
        j++;
      }
      final colEnds = <int>[];
      final assigned = <(CalendarEvent, int)>[];
      for (var k = i; k < j; k++) {
        final ev = raw[k];
        var chosen = -1;
        for (var col = 0; col < colEnds.length; col++) {
          if (colEnds[col] <= ev.startMin) {
            colEnds[col] = ev.endMin;
            chosen = col;
            break;
          }
        }
        if (chosen < 0) {
          chosen = colEnds.length;
          colEnds.add(ev.endMin);
        }
        assigned.add((ev, chosen));
      }
      final totalCols = colEnds.length.clamp(1, 8);
      for (final (ev, subCol) in assigned) {
        out.add(
          AdaptiveGridBlock(
            isCluster: false,
            event: ev,
            startMin: ev.startMin,
            endMin: ev.endMin,
            subCol: subCol,
            subCols: totalCols,
          ),
        );
      }
      i = j;
    }
    return _rebalancePreferredRight(out, drag.original.id);
  }

  /// 冲突分列重排：被拖拽（或刚落位）卡片固定置最右列，静止卡片左缘纹丝不动锚定在时间槽旁。
  List<AdaptiveGridBlock> _rebalancePreferredRight(
    List<AdaptiveGridBlock> blocks,
    String? preferRightId,
  ) {
    if (preferRightId == null || blocks.length < 2) return blocks;
    final prefIdx = blocks.indexWhere(
      (b) => !b.isCluster && b.event?.id == preferRightId,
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
              blocks[i].startMin < blocks[j].endMin &&
              blocks[j].startMin < blocks[i].endMin) {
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
      final cs = blocks[a].startMin.compareTo(blocks[b].startMin);
      return cs != 0 ? cs : blocks[b].endMin.compareTo(blocks[a].endMin);
    });

    final colEnds = List<int>.filled(totalCols - 1, 0);
    final reassigned = <int, int>{};
    var canPackLeft = true;
    for (final idx in others) {
      var chosen = -1;
      for (var c = 0; c < colEnds.length; c++) {
        if (colEnds[c] <= blocks[idx].startMin) {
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
    final totalH = hourH * 24.0;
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
    final newMaxScroll = (nextH * 24.0 + _bottomPad - pos.viewportDimension)
        .clamp(0.0, double.infinity);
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
    final clampedTarget = targetH.clamp(_minHourH, _maxHourH);
    _springAnchorFocal = anchorFocal;
    _densitySpringCtrl.stop();

    if ((_liveHourH - clampedTarget).abs() < 0.25 && velocity.abs() < 4.0) {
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
      if (!mounted || _pinchActive) return;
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

  void _beginRawPinch() {
    final pts = _activePointers.values.take(2).toList();
    if (pts.length < 2) return;
    // 若正在弹性回弹或惯性滑行，立即可中断并从当前高度无缝接管
    _densitySpringCtrl.stop();
    final p1 = pts[0];
    final p2 = pts[1];
    final focal = (p1 + p2) * 0.5;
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
      _pinchFocalLocalY = focal.dy;
      _pinchFocalHour = ((scrollOff + focal.dy) / _pinchStartHourH).clamp(
        0.0,
        24.0,
      );
      _pinchVelocityH = 0.0;
      _lastPinchSampleAt = DateTime.now();
      _pinchStartDays = widget.controller.timelineDays;
      _pinchWasClustered = _pinchStartHourH <= 31.0;
      _pinchPassedDefault = (_pinchStartHourH - _defaultHourH).abs() <= 2.5;
      _pinchHitEdge = false;
    });
  }

  void _updateRawPinch() {
    if (!_pinchActive || _activePointers.length < 2) return;
    final pts = _activePointers.values.take(2).toList();
    final p1 = pts[0];
    final p2 = pts[1];
    final focal = (p1 + p2) * 0.5;
    final currDx = (p1.dx - p2.dx).abs();
    final currDy = (p1.dy - p2.dy).abs();
    final currSpan = (p1 - p2).distance.clamp(16.0, 2000.0);
    final c = widget.controller;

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
      _pinchFocalLocalY = focal.dy;
      _pinchFocalHour = ((scrollOff + focal.dy) / _pinchStartHourH).clamp(
        0.0,
        24.0,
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
      }
      return;
    }

    // 纵向 / 斜向双指捏合：以两指间实时焦点时刻为钉点 1:1 丝滑缩放每小时密度（含橡皮筋越界阻尼 + 焦点随指微移）
    final scale = (currSpan / _pinchStartSpan).clamp(0.20, 5.0);
    final rawH = _pinchStartHourH * scale;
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

    _pinchFocalLocalY = focal.dy;
    setState(() {
      _liveHourH = nextH;
      _syncScrollForHourHeight(nextH, focalLocalY: focal.dy);
    });
    _flashZoomHud(_formatDensityHud(nextH), isDensity: true);
  }

  void _endRawPinch() {
    if (!_pinchActive) return;
    final axis = _pinchAxis;
    final vel = _pinchVelocityH;
    _pinchActive = false;
    _pinchAxis = _PinchAxis.undecided;
    _pinchVelocityH = 0.0;

    final c = widget.controller;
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
    _activePointers[e.pointer] = e.localPosition;
    if (_activePointers.length >= 2 && !_pinchActive) {
      _beginRawPinch();
    }
  }

  void _onRawPointerMove(PointerMoveEvent e) {
    if (!_activePointers.containsKey(e.pointer)) return;
    _activePointers[e.pointer] = e.localPosition;
    if (_pinchActive && _activePointers.length >= 2) {
      _updateRawPinch();
    }
  }

  void _onRawPointerUpOrCancel(PointerEvent e) {
    _activePointers.remove(e.pointer);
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
    return List.generate(count, (i) => anchor.add(Duration(days: i)));
  }

  void _shiftDays(int delta) {
    final c = widget.controller;
    final step = c.timelineDays >= 5 ? 7 : c.timelineDays;
    HapticFeedback.selectionClick();
    c.selectDate(c.selectedDate.add(Duration(days: delta * step)));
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
    final densityLive = _pinchActive || _densitySpringCtrl.isAnimating;
    final picking = c.nlPicking;

    return LayoutBuilder(
      builder: (context, constraints) {
        final gridW = (constraints.maxWidth - _gutterW).clamp(120.0, 2000.0);
        final colW = gridW / days.length;
        final layout = c.layoutAdaptive(
          days: days,
          hourHeight: hourH.clamp(_minHourH, _maxHourH),
          colWidth: colW,
        );
        final allDayH = layout.allDayLanes > 0
            ? layout.allDayLanes * 24.0 + 10.0
            : 0.0;

        // 若正在拖拽/拉伸某日程卡，按实时冲突排布并同步该卡锚点坐标给液态时间胶囊
        final drag = _cardDrag;
        final perDayBlocks = <List<AdaptiveGridBlock>>[];
        for (var i = 0; i < days.length; i++) {
          final colBlocks = drag != null
              ? _layoutLiveDayBlocks(days[i], drag)
              : _rebalancePreferredRight(
                  i < layout.columns.length
                      ? layout.columns[i]
                      : const <AdaptiveGridBlock>[],
                  _lastMovedEventId,
                );
          if (drag != null && dateOnly(days[i]) == dateOnly(drag.targetDay)) {
            for (final b in colBlocks) {
              if (!b.isCluster && b.event?.id == drag.original.id) {
                final subW = colW / b.subCols.clamp(1, 8);
                final cardLeft = _gutterW + i * colW + b.subCol * subW + 2.0;
                final cardTop = (b.startMin / 60.0) * hourH + 1.0;
                final cardH =
                    (((b.endMin - b.startMin).clamp(15, 24 * 60) / 60.0) *
                                hourH -
                            2.0)
                        .clamp(20.0, 2400.0);
                final topY = cardTop + 5.5;
                final botY = math.max(topY, cardTop + cardH - 5.5);
                _lastCardTopLeft = Offset(cardLeft, topY);
                _targetCardAnchor = Offset(
                  cardLeft,
                  drag.isResizeBottom ? botY : topY,
                );
                _targetPillY = (drag.isResizeBottom ? cardTop + cardH : cardTop)
                    .clamp(11.0, hourH * 24.0 - 11.0);
                break;
              }
            }
          }
          perDayBlocks.add(colBlocks);
        }

        final pillFrame = _computeLiquidPillFrame(hourH);
        final pillColors = pillFrame != null
            ? pal.liquidPillColors(pillFrame.color, c.prefs.cardStyle)
            : null;
        final pillFade = pillFrame != null
            ? (pillFrame.cy, pillFrame.gutterPresence)
            : null;

        return Stack(
          children: [
            Column(
              children: [
                // 1. 响应式 3 档日期列头（1天完整胶囊 / 2-3天单行 / 4-7天双行方角标）
                _buildDayHeaders(days, colW, pal, txt),
                // 2. 全天跨天通栏区
                if (allDayH > 0)
                  _buildAllDayStrip(days, layout, allDayH, colW, pal, txt),
                Divider(height: 1, thickness: 0.7, color: pal.gridLine),
                // 3. 24 小时可缩放时间网格（原始多指双向捏合：纵向密度 1:1 丝滑缩放 + 横向 1–7 天 + 滚动自动收隐底栏）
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
                          (_cardDrag == null && !_pinchActive && !_wasMultiTouch)
                          ? _onHorizontalSwipeStart
                          : null,
                      onHorizontalDragUpdate:
                          (_cardDrag == null && !_pinchActive && !_wasMultiTouch)
                          ? _onHorizontalSwipeUpdate
                          : null,
                      onHorizontalDragEnd:
                          (_cardDrag == null && !_pinchActive && !_wasMultiTouch)
                          ? _onHorizontalSwipeEnd
                          : null,
                      child: NotificationListener<ScrollNotification>(
                        onNotification: _onScrollNotification,
                        child: SingleChildScrollView(
                          controller: _scrollCtrl,
                          physics: (_cardDrag != null || _pinchActive || _wasMultiTouch)
                              ? const NeverScrollableScrollPhysics()
                              : const BouncingScrollPhysics(
                                  parent: AlwaysScrollableScrollPhysics(),
                                ),
                          padding: const EdgeInsets.only(bottom: _bottomPad),
                          child: SizedBox(
                            height: hourH * 24.0,
                            child: Stack(
                              clipBehavior: Clip.none,
                              children: [
                                Row(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    _buildTimeGutter(
                                      hourH,
                                      pal,
                                      pillFade: pillFade,
                                    ),
                                    Expanded(
                                      child: Stack(
                                        clipBehavior: Clip.none,
                                        children: [
                                          Row(
                                            children: [
                                              for (var i = 0; i < days.length; i++)
                                                Expanded(
                                                  child: _buildDayColumn(
                                                    day: days[i],
                                                    days: days,
                                                    colIdx: i,
                                                    colW: colW,
                                                    hourH: hourH,
                                                    densityLive: densityLive,
                                                    blocks: perDayBlocks[i],
                                                    picking: picking,
                                                    pal: pal,
                                                    txt: txt,
                                                  ),
                                                ),
                                            ],
                                          ),
                                          // 自然语言选位态：选中候选块身旁的 ✓ / ✕ 约束核对浮卡
                                          if (picking)
                                            _buildNlChecklistOverlay(
                                              days,
                                              colW,
                                              hourH,
                                              pal,
                                              txt,
                                            ),
                                        ],
                                      ),
                                    ),
                                  ],
                                ),
                                // 顶层跨列液态时间胶囊（近距凹弧拉丝桥 ↔ 远距离体弧线飞回/弹射）
                                if (pillFrame != null && pillColors != null)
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
    UiText txt,
  ) {
    final c = widget.controller;
    final count = days.length;
    final showLunar = c.prefs.showLunar;

    return Container(
      padding: EdgeInsets.only(
        left: _gutterW,
        right: 6,
        top: 6,
        bottom: count >= 4 ? 8 : 7,
      ),
      color: pal.bgWindow,
      child: Row(
        children: [
          for (final d in days)
            Expanded(
              child: GestureDetector(
                onTap: () {
                  c.selectDate(d);
                  if (count > 1) {
                    HapticFeedback.selectionClick();
                    c.setTimelineZoom(days: 1, persist: true);
                  }
                },
                child: _buildSingleDayHeader(d, count, showLunar, pal, txt),
              ),
            ),
        ],
      ),
    );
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

    if (count == 1) {
      // 1 天完整居中胶囊（今日珊瑚橙底白字，非今日柔和灰底）
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 5),
            decoration: BoxDecoration(
              color: isToday ? pal.todayBadgeBg : pal.bgPill,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Text(
              txt.fullDayPill(d),
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: FontWeight.w600,
                color: isToday ? pal.todayBadgeFg : pal.textPrimary,
              ),
            ),
          ),
          if (lunar.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Text(
                lunar,
                style: TextStyle(fontSize: 10, color: pal.textMuted),
              ),
            ),
        ],
      );
    }

    if (count <= 3) {
      // 2–3 天简洁单行
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
            decoration: BoxDecoration(
              color: isToday ? pal.todayBadgeBg : Colors.transparent,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Text(
              txt.compactDayHeader(d),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: FontWeight.w600,
                color: isToday ? pal.todayBadgeFg : pal.textPrimary,
              ),
            ),
          ),
          if (lunar.isNotEmpty)
            Text(lunar, style: TextStyle(fontSize: 9.5, color: pal.textMuted)),
        ],
      );
    }

    // 4–7 天双行圆角方角标（复刻 `f_76` 的 `Wed / [11]`）
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          weekdaySingle(d, c.prefs.lang),
          style: TextStyle(
            fontSize: 10.5,
            fontWeight: FontWeight.w500,
            color: isToday ? pal.todayBadgeBg : pal.textMuted,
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
            ),
          ),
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
    final solid = c.prefs.cardStyle == CardStyle.solid;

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
                        final cc = pal.cardStyled(span.color, c.prefs.cardStyle);
                        final ev = c.events.cast<CalendarEvent?>().firstWhere(
                          (e) => e?.id == span.eventId,
                          orElse: () => null,
                        );
                        return GestureDetector(
                          onTap: ev == null
                              ? null
                              : () => c.openPeek(ev, days[span.colStart]),
                          child: Container(
                            padding: const EdgeInsets.symmetric(horizontal: 7),
                            decoration: BoxDecoration(
                              color: c.nlPicking
                                  ? pal.bgPill
                                  : cc.bg,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            alignment: Alignment.centerLeft,
                            child: Row(
                              children: [
                                if (solid && inferEventIcon(span.title) != null)
                                  Padding(
                                    padding: const EdgeInsets.only(right: 4),
                                    child: Icon(
                                      inferEventIcon(span.title),
                                      size: 11,
                                      color: c.nlPicking
                                          ? pal.textMuted
                                          : cc.title,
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
                                      color: c.nlPicking
                                          ? pal.textMuted
                                          : cc.title,
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildTimeGutter(
    double hourH,
    Day0Palette pal, {
    (double, double)? pillFade,
  }) {
    final c = widget.controller;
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
      height: hourH * 24.0,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          for (var h = 1; h < 24; h++)
            if (h.isEven || oddHourFade > 0.02)
              Positioned(
                top: h * hourH - 6.5,
                right: 6,
                child: Opacity(
                  opacity:
                      fadeForY(h * hourH) * (h.isEven ? 1.0 : oddHourFade),
                  child: Text(
                    '$h:00',
                    style: TextStyle(
                      fontSize: 10,
                      color: pal.textMuted,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ),
          // 鲜红当前时刻胶囊（复刻 `f_02` 的 `9:41` 胶囊，液态胶囊靠近时自动淡避）
          Positioned(
            top: (nowTop - 9.0).clamp(0.0, hourH * 24.0 - 18.0),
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
    required bool densityLive,
    required List<AdaptiveGridBlock> blocks,
    required bool picking,
    required Day0Palette pal,
    required UiText txt,
  }) {
    final c = widget.controller;
    final isToday = day == c.today;
    final nowTop = (c.nowMins / 60.0) * hourH;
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
      if (!b.isCluster && _cardDrag?.original.id == b.event?.id) {
        liftedBlocks.add(b);
      } else {
        normalBlocks.add(b);
      }
    }
    final orderedBlocks = [...normalBlocks, ...liftedBlocks];

    return GestureDetector(
      behavior: HitTestBehavior.translucent,
      onDoubleTapDown: (picking || _pinchActive || _wasMultiTouch)
          ? null
          : (d) {
              final rawMin = (d.localPosition.dy / hourH) * 60.0;
              final start = ((rawMin / 15).round() * 15).clamp(0, 23 * 60);
              HapticFeedback.lightImpact();
              widget.onCreateAtSlot(day, start, (start + 60).clamp(15, 24 * 60));
            },
      onLongPressStart: (picking || _pinchActive || _wasMultiTouch)
          ? null
          : (d) {
              final rawMin = (d.localPosition.dy / hourH) * 60.0;
              final start = ((rawMin / 15).round() * 15).clamp(0, 23 * 60);
              HapticFeedback.mediumImpact();
              widget.onCreateAtSlot(day, start, (start + 60).clamp(15, 24 * 60));
            },
      child: Container(
        height: hourH * 24.0,
        decoration: BoxDecoration(
          border: colIdx > 0
              ? Border(left: BorderSide(color: pal.gridLine, width: 0.7))
              : null,
        ),
        child: Stack(
          clipBehavior: Clip.none,
          children: [
            // 24 条极细小时分隔线（拉高密度 > 78px/h 时平滑浮现极淡半小时辅助线）
            for (var h = 1; h < 24; h++)
              Positioned(
                top: h * hourH,
                left: 0,
                right: 0,
                child: Container(height: 0.65, color: pal.gridLine),
              ),
            if (hourH > 78.0)
              for (var h = 0; h < 24; h++)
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
            // 真实日程块 / 双向缩放动态聚合灰卡
            for (final blk in orderedBlocks)
              _buildAdaptiveBlock(
                blk: blk,
                day: day,
                days: days,
                colIdx: colIdx,
                colW: colW,
                hourH: hourH,
                densityLive: densityLive,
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

  Widget _buildAdaptiveBlock({
    required AdaptiveGridBlock blk,
    required DateTime day,
    required List<DateTime> days,
    required int colIdx,
    required double colW,
    required double hourH,
    required bool densityLive,
    required bool picking,
    required Day0Palette pal,
    required UiText txt,
  }) {
    final c = widget.controller;
    final top = (blk.startMin / 60.0) * hourH + 1.0;
    final rawH =
        ((blk.endMin - blk.startMin).clamp(15, 24 * 60) / 60.0) * hourH - 2.0;
    final h = rawH.clamp(20.0, 2400.0);
    final subW = colW / blk.subCols.clamp(1, 8);
    final left = blk.subCol * subW + 2.0;
    final width = (subW - 4.0).clamp(18.0, 2000.0);
    final compact = h < 42.0;
    final ultraNarrow = width < 82.0;

    // 1. 双向捏合动态聚合成的中性灰汇总块（复刻 `f_55` / `f_76` 的 `2 events · 3h`）
    if (blk.isCluster) {
      final dur = blk.endMin - blk.startMin;
      return Positioned(
        top: top,
        left: left,
        width: width,
        height: h,
        child: GestureDetector(
          onTap: () {
            HapticFeedback.lightImpact();
            if (blk.clusterEvents.isNotEmpty) {
              // 点灰卡：若处于窄列直接聚焦到该日并平滑展开密度；若已是单日则弹簧拉大小时高度
              if (c.timelineDays > 1) {
                c.selectDate(day);
                c.setTimelineZoom(days: 1, persist: true);
                if (_liveHourH < 54.0) {
                  _pinchFocalHour =
                      ((blk.startMin + blk.endMin) * 0.5 / 60.0).clamp(
                        0.0,
                        24.0,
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
                      24.0,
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
              borderRadius: BorderRadius.circular(8),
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
            borderRadius: BorderRadius.circular(7),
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

    final solid = c.prefs.cardStyle == CardStyle.solid;
    final cc = pal.cardStyled(ev.color, c.prefs.cardStyle);
    final isSelected = c.peekEvent?.id == ev.id;
    final isDragging = _cardDrag?.original.id == ev.id;
    final isResizing = isDragging && (_cardDrag?.isResizeBottom ?? false);
    final cardLeftInGrid = _gutterW + colIdx * colW + left;
    final cardTopY = top + 5.5;
    final cardBotY = math.max(cardTopY, top + h - 5.5);
    final canResize = !ultraNarrow && h >= 28.0;
    final durLabel = formatDurationShort(ev.durationMins);
    final specularTop = Colors.white.withValues(alpha: pal.dark ? 0.22 : 0.34);

    final posAnimDur = densityLive
        ? Duration.zero
        : Duration(milliseconds: isDragging ? 80 : 240);

    // 样式二：纯色块（无左侧色条、高饱和纯色 + 深墨字 + 仅显标题 + 自动线框图标 + 长按拖拽/底边拉长）
    if (solid) {
      final autoIcon = inferEventIcon(ev.title);
      return AnimatedPositioned(
        key: ValueKey('ev-${ev.id}'),
        duration: posAnimDur,
        curve: Curves.easeOutCubic,
        top: top,
        left: left,
        width: width,
        height: h,
        child: GestureDetector(
          onTap: () {
            HapticFeedback.selectionClick();
            c.openPeek(ev, day);
          },
          onLongPressStart: (_) => _startCardDrag(
            ev,
            day,
            isResizeBottom: false,
            colIdx: colIdx,
            colW: colW,
            hourH: hourH,
            cardAnchorInGrid: Offset(cardLeftInGrid, cardTopY),
            cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
          ),
          onLongPressMoveUpdate: (d) =>
              _updateCardDrag(d.offsetFromOrigin, days, hourH),
          onLongPressEnd: (_) => _finishCardDrag(commit: true),
          onLongPressCancel: () => _finishCardDrag(commit: false),
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            decoration: BoxDecoration(
              color: isDragging ? cc.bgHover : cc.bg,
              borderRadius: BorderRadius.circular(7),
              border: (isSelected || isDragging)
                  ? Border.all(
                      color: cc.title.withValues(
                        alpha: isDragging ? 0.58 : 0.78,
                      ),
                      width: isDragging ? 1.2 : 1.4,
                    )
                  : null,
              boxShadow: isDragging
                  ? [
                      BoxShadow(
                        color: Colors.black.withValues(
                          alpha: pal.dark ? 0.42 : 0.18,
                        ),
                        blurRadius: 14,
                        offset: const Offset(0, 6),
                      ),
                    ]
                  : null,
            ),
            child: Stack(
              children: [
                // 抬起态顶部 1px 微亮内高光
                if (isDragging)
                  Positioned(
                    top: 0,
                    left: 3,
                    right: 3,
                    height: 1.2,
                    child: Container(color: specularTop),
                  ),
                Padding(
                  padding: EdgeInsets.symmetric(
                    horizontal: ultraNarrow ? 4 : 7.5,
                    vertical: compact ? 2 : 5,
                  ),
                  child: Align(
                    alignment: compact
                        ? Alignment.centerLeft
                        : Alignment.topLeft,
                    child: Row(
                      crossAxisAlignment: compact
                          ? CrossAxisAlignment.center
                          : CrossAxisAlignment.start,
                      children: [
                        if (autoIcon != null && !ultraNarrow)
                          Padding(
                            padding: EdgeInsets.only(
                              right: 4.5,
                              top: compact ? 0 : 1,
                            ),
                            child: Icon(autoIcon, size: 12.5, color: cc.title),
                          ),
                        Expanded(
                          child: Text(
                            ev.title,
                            maxLines:
                                compact ? 1 : (h / 16).floor().clamp(1, 5),
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: ultraNarrow ? 10 : 12,
                              fontWeight: FontWeight.w600,
                              height: 1.25,
                              color: cc.title,
                              decoration: ev.completed
                                  ? TextDecoration.lineThrough
                                  : null,
                            ),
                          ),
                        ),
                        if (isResizing)
                          Container(
                            margin: const EdgeInsets.only(left: 4),
                            padding: const EdgeInsets.symmetric(
                              horizontal: 5,
                              vertical: 1,
                            ),
                            decoration: BoxDecoration(
                              color: cc.title.withValues(alpha: 0.14),
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Text(
                              durLabel,
                              style: TextStyle(
                                fontSize: 9.5,
                                fontWeight: FontWeight.w700,
                                color: cc.title,
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
                // 底边隐形拉长手柄（滑动即拉长时长 + 触发底角液态时间胶囊）
                if (canResize)
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    height: 12,
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onVerticalDragStart: (_) => _startCardDrag(
                        ev,
                        day,
                        isResizeBottom: true,
                        colIdx: colIdx,
                        colW: colW,
                        hourH: hourH,
                        cardAnchorInGrid: Offset(cardLeftInGrid, cardBotY),
                        cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
                      ),
                      onVerticalDragUpdate: (d) {
                        if (_cardDrag == null) return;
                        _resizeAccumDy += d.delta.dy;
                        _updateCardDrag(
                          Offset(0, _resizeAccumDy),
                          days,
                          hourH,
                        );
                      },
                      onVerticalDragEnd: (_) => _finishCardDrag(commit: true),
                      onVerticalDragCancel: () =>
                          _finishCardDrag(commit: false),
                      child: const SizedBox.expand(),
                    ),
                  ),
              ],
            ),
          ),
        ),
      );
    }

    // 样式一：柔和 Calico（浅粉彩底 + 左侧内嵌圆角胶囊色条 + 长按拖拽换时 + 底边拉长时长）
    return AnimatedPositioned(
      key: ValueKey('ev-${ev.id}'),
      duration: posAnimDur,
      curve: Curves.easeOutCubic,
      top: top,
      left: left,
      width: width,
      height: h,
      child: GestureDetector(
        onTap: () {
          HapticFeedback.selectionClick();
          c.openPeek(ev, day);
        },
        onLongPressStart: (_) => _startCardDrag(
          ev,
          day,
          isResizeBottom: false,
          colIdx: colIdx,
          colW: colW,
          hourH: hourH,
          cardAnchorInGrid: Offset(cardLeftInGrid, cardTopY),
          cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
        ),
        onLongPressMoveUpdate: (d) =>
            _updateCardDrag(d.offsetFromOrigin, days, hourH),
        onLongPressEnd: (_) => _finishCardDrag(commit: true),
        onLongPressCancel: () => _finishCardDrag(commit: false),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          decoration: BoxDecoration(
            color: isDragging ? cc.bgHover : cc.bg,
            borderRadius: BorderRadius.circular(7),
            border: Border.all(
              color: (isSelected || isDragging)
                  ? cc.bar
                  : cc.border.withValues(alpha: 0.55),
              width: (isSelected || isDragging) ? 1.3 : 0.7,
            ),
            boxShadow: isDragging
                ? [
                    BoxShadow(
                      color: Colors.black.withValues(
                        alpha: pal.dark ? 0.42 : 0.16,
                      ),
                      blurRadius: 14,
                      offset: const Offset(0, 6),
                    ),
                  ]
                : null,
          ),
          child: Stack(
            children: [
              if (isDragging)
                Positioned(
                  top: 0,
                  left: 5,
                  right: 3,
                  height: 1.2,
                  child: Container(color: specularTop),
                ),
              Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(left: 3, top: 3, bottom: 3),
                    child: Container(
                      width: 3,
                      decoration: BoxDecoration(
                        color: cc.bar,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                  ),
                  Expanded(
                    child: Padding(
                      padding: EdgeInsets.symmetric(
                        horizontal: ultraNarrow ? 3.5 : 6,
                        vertical: compact ? 1.5 : 4,
                      ),
                      child: compact
                          ? Align(
                              alignment: Alignment.centerLeft,
                              child: Text(
                                isResizing
                                    ? '${ev.title} · $durLabel'
                                    : ev.title,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: ultraNarrow ? 9.5 : 11,
                                  fontWeight: FontWeight.w600,
                                  color: cc.title,
                                  decoration: ev.completed
                                      ? TextDecoration.lineThrough
                                      : null,
                                ),
                              ),
                            )
                          : Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  children: [
                                    Expanded(
                                      child: Text(
                                        ev.title,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: TextStyle(
                                          fontSize: ultraNarrow ? 10 : 12,
                                          fontWeight: FontWeight.w600,
                                          color: cc.title,
                                          decoration: ev.completed
                                              ? TextDecoration.lineThrough
                                              : null,
                                        ),
                                      ),
                                    ),
                                    if (!ultraNarrow && width >= 96)
                                      Container(
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: 5,
                                          vertical: 1,
                                        ),
                                        decoration: BoxDecoration(
                                          color: pal.bgWindow.withValues(
                                            alpha: 0.55,
                                          ),
                                          borderRadius: BorderRadius.circular(
                                            999,
                                          ),
                                        ),
                                        child: Text(
                                          durLabel,
                                          style: TextStyle(
                                            fontSize: 9.5,
                                            fontWeight: FontWeight.w600,
                                            color: cc.meta,
                                          ),
                                        ),
                                      ),
                                  ],
                                ),
                                if (!ultraNarrow)
                                  Text(
                                    isResizing
                                        ? '${ev.timeRangeLabel} · $durLabel'
                                        : ev.timeRangeLabel,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 10,
                                      color: cc.meta,
                                    ),
                                  ),
                              ],
                            ),
                    ),
                  ),
                ],
              ),
              // 底边隐形拉伸热区（含极轻圆角短横条，向上/下拖即触发底角液态时间胶囊与实时避让）
              if (canResize)
                Positioned(
                  left: 8,
                  right: 4,
                  bottom: 0,
                  height: 12,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onVerticalDragStart: (_) => _startCardDrag(
                      ev,
                      day,
                      isResizeBottom: true,
                      colIdx: colIdx,
                      colW: colW,
                      hourH: hourH,
                      cardAnchorInGrid: Offset(cardLeftInGrid, cardBotY),
                      cardTopLeftInGrid: Offset(cardLeftInGrid, cardTopY),
                    ),
                    onVerticalDragUpdate: (d) {
                      if (_cardDrag == null) return;
                      _resizeAccumDy += d.delta.dy;
                      _updateCardDrag(
                        Offset(0, _resizeAccumDy),
                        days,
                        hourH,
                      );
                    },
                    onVerticalDragEnd: (_) => _finishCardDrag(commit: true),
                    onVerticalDragCancel: () =>
                        _finishCardDrag(commit: false),
                    child: Align(
                      alignment: Alignment.bottomCenter,
                      child: Container(
                        width: 20,
                        height: 2,
                        margin: const EdgeInsets.only(bottom: 2.5),
                        decoration: BoxDecoration(
                          color: cc.bar.withValues(alpha: 0.42),
                          borderRadius: BorderRadius.circular(999),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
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
              borderRadius: BorderRadius.circular(7),
            ),
            child: Text(
              '$title · ${item.$2}',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 10.5,
                fontWeight: FontWeight.w600,
                color: bufFg,
              ),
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
            borderRadius: BorderRadius.circular(7),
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
      (hourH * 24.0 - 180.0).clamp(8.0, 2000.0),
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

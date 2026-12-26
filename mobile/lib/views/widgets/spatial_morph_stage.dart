import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';

import '../../models/day0_models.dart';
import '../../theme/day0_motion.dart';
import '../../theme/day0_palette.dart';

/// Smooth Hermite interpolation mapping [v] over `[a, b]` to `[0.0, 1.0]`.
double morphSmoothstep(double a, double b, double v) {
  if (b == a) return v >= b ? 1.0 : 0.0;
  final x = ((v - a) / (b - a)).clamp(0.0, 1.0);
  return x * x * (3.0 - 2.0 * x);
}

/// Apple-style gesture momentum projection deciding whether a spatial morph
/// settles into Month (`1.0`) or returns to Timeline (`0.0`).
double projectMorphTarget(double t, double velocity) {
  return (t + velocity * 0.14) >= 0.5 ? 1.0 : 0.0;
}

/// Computes the destination focal rectangle inside `Day0MonthView` for
/// [focalDate] in [visibleMonth], matching both split-calendar and full-grid
/// layouts.
///
/// - [weekStart] accepts ISO weekdays (`1` = Monday .. `7` = Sunday) as well as
///   `0` for Sunday.
/// - `daysCount <= 1` anchors to the single day cell; `daysCount >= 2` anchors
///   to the full week row.
/// - Safely falls back to the center row/cell if [focalDate] is outside the
///   visible month grid and guards against zero or tiny stage sizes.
Rect computeMonthFocalRect({
  required DateTime focalDate,
  required DateTime visibleMonth,
  required int weekStart,
  required Size stageSize,
  required double weekdayHeaderHeight,
  required int daysCount,
  required bool splitMode,
  bool splitCollapsed = false,
}) {
  final stageW = (stageSize.width.isFinite && stageSize.width > 0.0)
      ? stageSize.width
      : 1.0;
  final stageH = (stageSize.height.isFinite && stageSize.height > 0.0)
      ? stageSize.height
      : 1.0;

  final normStart = weekStart == 0 ? 7 : (((weekStart - 1) % 7 + 7) % 7) + 1;
  final cleanFocal = dateOnly(focalDate);

  // Match `_MonthSplitBody` (`horizontal: 12`, collapsed 1 row × 44 = 44 or
  // expanded 6 rows × `mainAxisExtent: 44` = 264) vs `_MonthFullGridBody`
  // (full width, `stageH - weekdayHeaderHeight`).
  final gridLeft = splitMode ? math.min(12.0, stageW * 0.08) : 0.0;
  final gridW = math.max(stageW - gridLeft * 2.0, 1.0);
  final safeHeaderH =
      (weekdayHeaderHeight.isFinite && weekdayHeaderHeight > 0.0)
          ? weekdayHeaderHeight
          : 0.0;
  final gridTop = math.min(safeHeaderH, stageH * 0.5);
  final availH = math.max(stageH - gridTop, 1.0);
  final colW = gridW / 7.0;

  if (splitMode && splitCollapsed) {
    final colIdx = (cleanFocal.weekday - normStart + 7) % 7;
    final rowH = math.min(44.0, availH);
    if (daysCount <= 1) {
      return Rect.fromLTWH(gridLeft + colIdx * colW, gridTop, colW, rowH);
    }
    return Rect.fromLTWH(gridLeft, gridTop, gridW, rowH);
  }

  final monthFirst = DateTime(visibleMonth.year, visibleMonth.month, 1);
  final monthLast = DateTime(visibleMonth.year, visibleMonth.month + 1, 0);
  final lead = (monthFirst.weekday - normStart + 7) % 7;
  final gridStart = DateTime(visibleMonth.year, visibleMonth.month, 1 - lead);

  final weeksCount = splitMode
      ? 6
      : (((lead + monthLast.day) + 6) ~/ 7).clamp(4, 6);
  final totalCells = weeksCount * 7;

  final offsetDays = DateTime.utc(
    cleanFocal.year,
    cleanFocal.month,
    cleanFocal.day,
  ).difference(
    DateTime.utc(gridStart.year, gridStart.month, gridStart.day),
  ).inDays;

  final int rowIdx;
  final int colIdx;
  if (offsetDays >= 0 && offsetDays < totalCells) {
    rowIdx = offsetDays ~/ 7;
    colIdx = offsetDays % 7;
  } else {
    rowIdx = weeksCount ~/ 2;
    colIdx = 3;
  }

  final gridH = splitMode ? math.min(264.0, availH) : availH;
  final rowH = gridH / weeksCount;
  final top = gridTop + rowIdx * rowH;

  if (daysCount <= 1) {
    return Rect.fromLTWH(gridLeft + colIdx * colW, top, colW, rowH);
  }
  return Rect.fromLTWH(gridLeft, top, gridW, rowH);
}

/// Controller driving continuous Day/Week ↔ Month spatial pinch-to-morph state.
///
/// - [progress]: `0.0` = Timeline, `1.0` = Month. Written directly per pointer
///   move with zero widget-tree `setState`.
/// - [active]: `true` strictly while gesture-tracking or spring/linear settling,
///   ensuring single-view mounting and zero idle overhead at rest.
/// - [focalPulseDate] / [focalPulseProgress]: 240ms landing accent halo on the
///   destination day cell (Month) or column header (Timeline).
class Day0SpatialMorphController {
  Day0SpatialMorphController({
    bool initialIsMonth = false,
    DateTime? initialFocalDate,
    int initialFocalDaysCount = 1,
    bool initialSplitMode = true,
  }) : progress = ValueNotifier<double>(initialIsMonth ? 1.0 : 0.0),
       active = ValueNotifier<bool>(false),
       focalPulseDate = ValueNotifier<DateTime?>(null),
       focalPulseProgress = ValueNotifier<double>(0.0),
       focalDate = dateOnly(initialFocalDate ?? DateTime.now()),
       focalDaysCount = initialFocalDaysCount.clamp(1, 7),
       splitMode = initialSplitMode,
       _targetProgress = initialIsMonth ? 1.0 : 0.0;

  final ValueNotifier<double> progress;
  final ValueNotifier<bool> active;
  final ValueNotifier<DateTime?> focalPulseDate;
  final ValueNotifier<double> focalPulseProgress;

  DateTime focalDate;
  int focalDaysCount;
  bool splitMode;

  bool _gestureTracking = false;
  bool _gestureOriginMonth = false;
  double _targetProgress;
  bool _disposed = false;

  _Day0SpatialMorphStageState? _host;

  bool get isGestureTracking => _gestureTracking;
  bool get gestureOriginMonth => _gestureOriginMonth;
  double get targetProgress => _targetProgress;

  void _attach(_Day0SpatialMorphStageState host) {
    _host = host;
  }

  void _detach(_Day0SpatialMorphStageState host) {
    if (identical(_host, host)) {
      _host = null;
    }
  }

  /// Animates continuously from the LIVE [progress] and LIVE velocity to
  /// [target] (`0.0` = Timeline, `1.0` = Month).
  void animateTo(
    double target, {
    required DateTime focalDate,
    required int daysCount,
    required bool reduceMotion,
    bool gestureMomentum = false,
    double velocity = 0.0,
    VoidCallback? onCommit,
  }) {
    if (_disposed) return;
    final clampedTarget = target.clamp(0.0, 1.0);
    this.focalDate = dateOnly(focalDate);
    focalDaysCount = daysCount.clamp(1, 7);
    _gestureTracking = false;
    _targetProgress = clampedTarget;

    final host = _host;
    if (host == null) {
      progress.value = clampedTarget;
      onCommit?.call();
      if (active.value) active.value = false;
      return;
    }

    final from = progress.value.clamp(0.0, 1.0);
    final liveVel = (host._morphCtrl.isAnimating && velocity == 0.0)
        ? host._morphCtrl.velocity
        : velocity;

    host._stopPulse();

    if ((from - clampedTarget).abs() < 1e-4 && liveVel.abs() < 1e-3) {
      host._stopMorphAnim();
      progress.value = clampedTarget;
      onCommit?.call();
      if (active.value) active.value = false;
      return;
    }

    // Activate dual-mount BEFORE committing viewMode so the stage stays mounted
    // continuously across the mode switch without snapping.
    if (!active.value) {
      active.value = true;
    }
    onCommit?.call();

    host._runMorphAnimation(
      from: from,
      to: clampedTarget,
      velocity: liveVel,
      reduceMotion: reduceMotion,
      gestureMomentum: gestureMomentum,
    );
  }

  /// Begins 1:1 finger tracking, seamlessly catching any in-flight animation
  /// from its LIVE [progress] without jumping.
  void beginGesture({
    required double initialT,
    required DateTime focalDate,
    required int daysCount,
  }) {
    if (_disposed) return;
    final startT = active.value
        ? progress.value.clamp(0.0, 1.0)
        : initialT.clamp(0.0, 1.0);
    _host?._stopMorphAnim();
    _host?._stopPulse();
    this.focalDate = dateOnly(focalDate);
    focalDaysCount = daysCount.clamp(1, 7);
    _gestureTracking = true;
    _gestureOriginMonth = initialT >= 0.5;
    _targetProgress = startT >= 0.5 ? 1.0 : 0.0;
    progress.value = startT;
    if (!active.value) {
      active.value = true;
    }
  }

  /// Updates [progress] directly during an active gesture (zero `setState`).
  void updateGesture(double nextT) {
    if (_disposed) return;
    final clamped = nextT.clamp(0.0, 1.0);
    if (progress.value != clamped) {
      progress.value = clamped;
    }
  }

  /// Completes an active gesture using Apple momentum projection and settles
  /// with a velocity-seeded spring (or 160ms linear fade under `reduceMotion`).
  void endGesture({
    required double velocity,
    required bool reduceMotion,
    required ValueChanged<bool> onCommitToMonth,
  }) {
    if (_disposed) return;
    final target = projectMorphTarget(progress.value, velocity);
    final toMonth = target >= 0.5;
    _gestureTracking = false;
    animateTo(
      target,
      focalDate: focalDate,
      daysCount: focalDaysCount,
      reduceMotion: reduceMotion,
      gestureMomentum: true,
      velocity: velocity,
      onCommit: () => onCommitToMonth(toMonth),
    );
  }

  /// Aligns resting progress cleanly when jumping in/out from unrelated modes
  /// (`list`, `weekGrid`, `screenTime`, `YearView`) with zero stale artifacts.
  void syncRestMode({required bool isMonth}) {
    if (_disposed) return;
    final target = isMonth ? 1.0 : 0.0;
    _gestureTracking = false;
    _targetProgress = target;
    _host?._stopMorphAnim();
    _host?._stopPulse();
    progress.value = target;
    if (active.value) {
      active.value = false;
    }
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _host = null;
    progress.dispose();
    active.dispose();
    focalPulseDate.dispose();
    focalPulseProgress.dispose();
  }
}

/// Continuous spatial pinch-to-morph host bridging `Day0TimelineView` (`0.0`)
/// and `Day0MonthView` (`1.0`).
///
/// - At rest (`!controller.active.value`), mounts ONLY the active single view.
/// - During transitions, reparents the originating view via stable [GlobalKey]s
///   inside the same [LayoutBuilder] so active pointer streams, scroll offsets,
///   and inner state survive untouched, while caching built subtrees outside
///   [AnimatedBuilder] so moving `progress` never rebuilds child trees.
class Day0SpatialMorphStage extends StatefulWidget {
  final Day0SpatialMorphController controller;
  final bool isMonthAtRest;
  final DateTime visibleMonth;
  final int weekStart;
  final bool splitMode;
  final bool splitCollapsed;
  final Day0Palette pal;
  final Widget Function(BuildContext) timelineBuilder;
  final Widget Function(BuildContext) monthBuilder;

  const Day0SpatialMorphStage({
    super.key,
    required this.controller,
    required this.isMonthAtRest,
    required this.visibleMonth,
    required this.weekStart,
    required this.splitMode,
    this.splitCollapsed = false,
    required this.pal,
    required this.timelineBuilder,
    required this.monthBuilder,
  });

  @override
  State<Day0SpatialMorphStage> createState() => _Day0SpatialMorphStageState();
}

class _Day0SpatialMorphStageState extends State<Day0SpatialMorphStage>
    with TickerProviderStateMixin {
  static final SpringDescription _tapSpring =
      SpringDescription.withDampingRatio(
        mass: 1.0,
        stiffness: 360.0,
        ratio: 1.0,
      );

  static final SpringDescription _gestureSpring =
      SpringDescription.withDampingRatio(
        mass: 1.0,
        stiffness: 360.0,
        ratio: 0.88,
      );

  static const Tolerance _morphTolerance = Tolerance(
    distance: 0.002,
    velocity: 0.015,
  );

  final GlobalKey _timelineSlotKey = GlobalKey(debugLabel: 'morph-timeline');
  final GlobalKey _monthSlotKey = GlobalKey(debugLabel: 'morph-month');

  late final AnimationController _morphCtrl;
  late final AnimationController _pulseCtrl;
  int _animToken = 0;

  @override
  void initState() {
    super.initState();
    _morphCtrl = AnimationController.unbounded(
      vsync: this,
      value: widget.controller.progress.value.clamp(0.0, 1.0),
    )..addListener(_onMorphTick);
    _pulseCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 240),
    )
      ..addListener(_onPulseTick)
      ..addStatusListener(_onPulseStatus);

    widget.controller._attach(this);
    widget.controller.active.addListener(_onActiveChanged);
    if (!widget.controller.active.value) {
      final expected = widget.isMonthAtRest ? 1.0 : 0.0;
      widget.controller.progress.value = expected;
      widget.controller._targetProgress = expected;
    }
  }

  @override
  void didUpdateWidget(covariant Day0SpatialMorphStage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.active.removeListener(_onActiveChanged);
      oldWidget.controller._detach(this);
      widget.controller._attach(this);
      widget.controller.active.addListener(_onActiveChanged);
    }
    if (!widget.controller.active.value) {
      final expected = widget.isMonthAtRest ? 1.0 : 0.0;
      if ((widget.controller.progress.value - expected).abs() > 1e-4) {
        widget.controller.progress.value = expected;
      }
      widget.controller._targetProgress = expected;
    }
  }

  @override
  void dispose() {
    _animToken++;
    widget.controller.active.removeListener(_onActiveChanged);
    widget.controller._detach(this);
    _morphCtrl.removeListener(_onMorphTick);
    _morphCtrl.dispose();
    _pulseCtrl.removeListener(_onPulseTick);
    _pulseCtrl.removeStatusListener(_onPulseStatus);
    _pulseCtrl.dispose();
    super.dispose();
  }

  void _onActiveChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  void _onMorphTick() {
    if (widget.controller._disposed) return;
    final clamped = _morphCtrl.value.clamp(0.0, 1.0);
    if (widget.controller.progress.value != clamped) {
      widget.controller.progress.value = clamped;
    }
  }

  void _onPulseTick() {
    if (widget.controller._disposed) return;
    final u = _pulseCtrl.value.clamp(0.0, 1.0);
    final pulse = u < 0.30
        ? Curves.easeOutCubic.transform(u / 0.30)
        : (1.0 - Curves.easeInOutCubic.transform((u - 0.30) / 0.70));
    widget.controller.focalPulseProgress.value = pulse.clamp(0.0, 1.0);
  }

  void _onPulseStatus(AnimationStatus status) {
    if (widget.controller._disposed) return;
    if (status == AnimationStatus.completed ||
        status == AnimationStatus.dismissed) {
      widget.controller.focalPulseProgress.value = 0.0;
      widget.controller.focalPulseDate.value = null;
    }
  }

  void _stopMorphAnim() {
    _animToken++;
    if (_morphCtrl.isAnimating) {
      _morphCtrl.stop();
    }
  }

  void _stopPulse() {
    if (_pulseCtrl.isAnimating) {
      _pulseCtrl.stop();
    }
    if (!widget.controller._disposed) {
      if (widget.controller.focalPulseProgress.value != 0.0) {
        widget.controller.focalPulseProgress.value = 0.0;
      }
      if (widget.controller.focalPulseDate.value != null) {
        widget.controller.focalPulseDate.value = null;
      }
    }
  }

  void _triggerFocalPulse() {
    if (!mounted || widget.controller._disposed) return;
    widget.controller.focalPulseDate.value = widget.controller.focalDate;
    widget.controller.focalPulseProgress.value = 0.0;
    _pulseCtrl.forward(from: 0.0);
  }

  void _runMorphAnimation({
    required double from,
    required double to,
    required double velocity,
    required bool reduceMotion,
    required bool gestureMomentum,
  }) {
    final token = ++_animToken;
    _morphCtrl.stop();
    _morphCtrl.value = from;

    final TickerFuture future;
    if (reduceMotion) {
      final dist = (to - from).abs();
      final ms = (160.0 * dist).round().clamp(16, 160);
      future = _morphCtrl.animateTo(
        to,
        duration: Duration(milliseconds: ms),
        curve: Curves.linear,
      );
    } else {
      final spring = gestureMomentum ? _gestureSpring : _tapSpring;
      final sim = SpringSimulation(
        spring,
        from,
        to,
        velocity.clamp(-14.0, 14.0),
        tolerance: _morphTolerance,
      );
      future = _morphCtrl.animateWith(sim);
    }

    future.whenCompleteOrCancel(() {
      if (!mounted || token != _animToken || widget.controller._disposed) {
        return;
      }
      widget.controller.progress.value = to;
      if (widget.controller.active.value) {
        widget.controller.active.value = false;
      }
      if (!reduceMotion) {
        _triggerFocalPulse();
      }
    });
  }

  Widget _buildMorphStack({
    required Size stageSize,
    required double t,
    required bool reduce,
    required Widget monthChild,
    required Widget timelineChild,
  }) {
    final ctrl = widget.controller;
    final stageW = stageSize.width;
    final stageH = stageSize.height;

    final bool ignoreTimeline;
    final bool ignoreMonth;
    if (ctrl.isGestureTracking) {
      ignoreTimeline = ctrl.gestureOriginMonth;
      ignoreMonth = !ctrl.gestureOriginMonth;
    } else {
      final headingToMonth = ctrl.targetProgress >= 0.5;
      ignoreTimeline = headingToMonth;
      ignoreMonth = !headingToMonth;
    }

    if (reduce || stageW < 1.0 || stageH < 1.0) {
      return Stack(
        fit: StackFit.expand,
        children: [
          Positioned.fill(
            key: const ValueKey('morph-layer-month'),
            child: IgnorePointer(
              ignoring: ignoreMonth,
              child: Opacity(opacity: t.clamp(0.0, 1.0), child: monthChild),
            ),
          ),
          Positioned.fill(
            key: const ValueKey('morph-layer-timeline'),
            child: IgnorePointer(
              ignoring: ignoreTimeline,
              child: Opacity(
                opacity: (1.0 - t).clamp(0.0, 1.0),
                child: timelineChild,
              ),
            ),
          ),
        ],
      );
    }

    final viewportRect = Rect.fromLTWH(0.0, 0.0, stageW, stageH);
    final focalRect = computeMonthFocalRect(
      focalDate: ctrl.focalDate,
      visibleMonth: widget.visibleMonth,
      weekStart: widget.weekStart,
      stageSize: stageSize,
      weekdayHeaderHeight: widget.splitMode ? 27.0 : 24.0,
      daysCount: ctrl.focalDaysCount,
      splitMode: widget.splitMode,
      splitCollapsed: widget.splitCollapsed,
    );

    final currentRect = Rect.lerp(viewportRect, focalRect, t) ?? viewportRect;
    final currW = currentRect.width.clamp(1.0, stageW);
    final currH = currentRect.height.clamp(1.0, stageH);
    final sx = (currW / stageW).clamp(0.05, 1.0);
    final sy = (currH / stageH).clamp(0.05, 1.0);

    final alignX = ((focalRect.center.dx / stageW) * 2.0 - 1.0).clamp(
      -1.0,
      1.0,
    );
    final alignY = ((focalRect.center.dy / stageH) * 2.0 - 1.0).clamp(
      -1.0,
      1.0,
    );
    final monthScale = lerpDouble(1.06, 1.0, t)!;
    final monthOpacity = morphSmoothstep(0.15, 0.80, t);

    final peak = (4.0 * t * (1.0 - t)).clamp(0.0, 1.0);
    final timelineOpacity = (1.0 - morphSmoothstep(0.72, 1.0, t)).clamp(
      0.0,
      1.0,
    );
    final radius = BorderRadius.circular(12.0 * t);
    final specularColor = Color.lerp(
      widget.pal.border,
      const Color(0xFFFFFFFF),
      widget.pal.dark ? 0.45 : 0.65,
    )!;
    final borderAlpha = ((widget.pal.dark ? 0.55 : 0.70) * peak).clamp(
      0.0,
      1.0,
    );

    return Stack(
      fit: StackFit.expand,
      children: [
        // 1. Month underlay: inverse scale 1.06 -> 1.00 anchored on focalRect.center
        Positioned.fill(
          key: const ValueKey('morph-layer-month'),
          child: IgnorePointer(
            ignoring: ignoreMonth,
            child: ClipRect(
              child: Opacity(
                opacity: monthOpacity,
                child: Transform.scale(
                  scale: monthScale,
                  alignment: Alignment(alignX, alignY),
                  child: monthChild,
                ),
              ),
            ),
          ),
        ),
        // 2. Liquid Glass focal-plane frost veil peaking gently at t = 0.5
        if (peak >= 0.04)
          Positioned.fill(
            key: const ValueKey('morph-layer-veil'),
            child: IgnorePointer(
              child: ClipRect(
                child: BackdropFilter(
                  filter: ImageFilter.blur(
                    sigmaX: 5.5 * peak,
                    sigmaY: 5.5 * peak,
                  ),
                  child: ColoredBox(
                    color: widget.pal.bgWindow.withValues(
                      alpha: (widget.pal.dark ? 0.14 : 0.18) * peak,
                    ),
                  ),
                ),
              ),
            ),
          ),
        // 3. Lead Timeline foreground: viewportRect <-> focalRect with full-stage inner layout
        Positioned(
          key: const ValueKey('morph-layer-timeline'),
          left: currentRect.left,
          top: currentRect.top,
          width: currW,
          height: currH,
          child: IgnorePointer(
            ignoring: ignoreTimeline,
            child: Opacity(
              opacity: timelineOpacity,
              child: ClipRRect(
                borderRadius: radius,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    OverflowBox(
                      key: const ValueKey('morph-timeline-content'),
                      alignment: Alignment.topLeft,
                      minWidth: stageW,
                      maxWidth: stageW,
                      minHeight: stageH,
                      maxHeight: stageH,
                      child: Transform(
                        alignment: Alignment.topLeft,
                        transform: Matrix4.diagonal3Values(sx, sy, 1.0),
                        child: timelineChild,
                      ),
                    ),
                    if (borderAlpha > 0.01)
                      Positioned.fill(
                        key: const ValueKey('morph-timeline-border'),
                        child: IgnorePointer(
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              borderRadius: radius,
                              border: Border.all(
                                color: specularColor.withValues(
                                  alpha: borderAlpha,
                                ),
                                width: 1.0,
                              ),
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
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ctrl = widget.controller;
    final isActive = ctrl.active.value;

    return LayoutBuilder(
      builder: (context, constraints) {
        final stageSize = Size(
          constraints.maxWidth.isFinite ? constraints.maxWidth : 0.0,
          constraints.maxHeight.isFinite ? constraints.maxHeight : 0.0,
        );

        if (!isActive) {
          return widget.isMonthAtRest
              ? KeyedSubtree(
                  key: _monthSlotKey,
                  child: widget.monthBuilder(context),
                )
              : KeyedSubtree(
                  key: _timelineSlotKey,
                  child: widget.timelineBuilder(context),
                );
        }

        final reduce = day0ReduceMotion(context);
        // Build inner views ONCE per morph activation/parent update so progress
        // ticks never trigger child subtree rebuilds.
        final monthChild = KeyedSubtree(
          key: _monthSlotKey,
          child: widget.monthBuilder(context),
        );
        final timelineChild = KeyedSubtree(
          key: _timelineSlotKey,
          child: widget.timelineBuilder(context),
        );

        return AnimatedBuilder(
          animation: ctrl.progress,
          builder: (context, _) => _buildMorphStack(
            stageSize: stageSize,
            t: ctrl.progress.value.clamp(0.0, 1.0),
            reduce: reduce,
            monthChild: monthChild,
            timelineChild: timelineChild,
          ),
        );
      },
    );
  }
}

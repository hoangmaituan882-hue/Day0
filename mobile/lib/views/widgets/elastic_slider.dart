import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../theme/day0_motion.dart';
import '../../theme/day0_palette.dart';

/// Rubber-band resistance mapping raw vertical pointer displacement [dy] into
/// `(-maxBend, +maxBend)` with smooth asymptotic tension.
@visibleForTesting
double elasticSliderRubberBand(double dy, double maxBend) {
  if (!maxBend.isFinite || maxBend <= 0.0 || !dy.isFinite || dy == 0.0) {
    return 0.0;
  }
  final absDy = dy.abs();
  return dy.sign * (absDy * maxBend * 0.55) / (maxBend + 0.55 * absDy);
}

Offset _evalCubic(Offset p0, Offset c1, Offset c2, Offset p3, double t) {
  final mt = 1.0 - t;
  final mt2 = mt * mt;
  final t2 = t * t;
  final a = mt2 * mt;
  final b = 3.0 * mt2 * t;
  final c = 3.0 * mt * t2;
  final d = t2 * t;
  return Offset(
    a * p0.dx + b * c1.dx + c * c2.dx + d * p3.dx,
    a * p0.dy + b * c1.dy + c * c2.dy + d * p3.dy,
  );
}

/// Generates a 64-vertex (4 × [segmentsPerQuadrant]) clockwise contour
/// interpolating smoothly between the resting horizontal stadium pill
/// (`morph = 0.0`) and the upright teardrop pin balloon (`morph = 1.0`).
@visibleForTesting
List<Offset> elasticSliderContourPoints({
  required double cx,
  required double anchorY,
  required double morph,
  bool compact = false,
  int segmentsPerQuadrant = 16,
}) {
  final n = segmentsPerQuadrant < 2 ? 2 : segmentsPerQuadrant;
  final safeCx = cx.isFinite ? cx : 0.0;
  final safeAnchorY = anchorY.isFinite ? anchorY : 0.0;
  final m = morph.isFinite ? morph.clamp(-0.08, 1.12) : 0.0;

  // Resting stadium pill dimensions (34×22 standard / 26×17 compact).
  final pillHalfW = compact ? 13.0 : 17.0;
  final pillHalfH = compact ? 8.5 : 11.0;
  final pillStraight = pillHalfW - pillHalfH;
  final pillArcLen = (math.pi * 0.5) * pillHalfH;
  final pillQuadLen = pillStraight + pillArcLen;

  // Morphed upright teardrop pin dimensions.
  final dropR = compact ? 16.0 : 19.5;
  final tipY = safeAnchorY + (compact ? 3.5 : 4.5);
  final bellyCy = tipY - 1.56 * dropR;

  final dropRightEq = Offset(safeCx + dropR, bellyCy);
  final dropRightC1 = Offset(safeCx + dropR, bellyCy + 0.62 * dropR);
  final dropRightC2 = Offset(safeCx + 0.34 * dropR, tipY);
  final dropTip = Offset(safeCx, tipY);
  final dropLeftC1 = Offset(safeCx - 0.34 * dropR, tipY);
  final dropLeftC2 = Offset(safeCx - dropR, bellyCy + 0.62 * dropR);
  final dropLeftEq = Offset(safeCx - dropR, bellyCy);

  final points = List<Offset>.filled(n * 4, Offset.zero);

  // Quadrant 0: 12 o'clock -> 3 o'clock
  for (var i = 0; i < n; i++) {
    final u = i / n;
    final d = u * pillQuadLen;
    final Offset pillPt;
    if (d <= pillStraight) {
      pillPt = Offset(safeCx + d, safeAnchorY - pillHalfH);
    } else {
      final theta = -math.pi * 0.5 + (d - pillStraight) / pillHalfH;
      pillPt = Offset(
        safeCx + pillStraight + pillHalfH * math.cos(theta),
        safeAnchorY + pillHalfH * math.sin(theta),
      );
    }
    final dropTheta = -math.pi * 0.5 + u * (math.pi * 0.5);
    final dropPt = Offset(
      safeCx + dropR * math.cos(dropTheta),
      bellyCy + dropR * math.sin(dropTheta),
    );
    points[i] = Offset.lerp(pillPt, dropPt, m)!;
  }

  // Quadrant 1: 3 o'clock -> 6 o'clock
  for (var i = 0; i < n; i++) {
    final u = i / n;
    final d = u * pillQuadLen;
    final Offset pillPt;
    if (d <= pillArcLen) {
      final theta = d / pillHalfH;
      pillPt = Offset(
        safeCx + pillStraight + pillHalfH * math.cos(theta),
        safeAnchorY + pillHalfH * math.sin(theta),
      );
    } else {
      pillPt = Offset(
        safeCx + pillStraight - (d - pillArcLen),
        safeAnchorY + pillHalfH,
      );
    }
    final dropPt = _evalCubic(dropRightEq, dropRightC1, dropRightC2, dropTip, u);
    points[n + i] = Offset.lerp(pillPt, dropPt, m)!;
  }

  // Quadrant 2: 6 o'clock -> 9 o'clock
  for (var i = 0; i < n; i++) {
    final u = i / n;
    final d = u * pillQuadLen;
    final Offset pillPt;
    if (d <= pillStraight) {
      pillPt = Offset(safeCx - d, safeAnchorY + pillHalfH);
    } else {
      final theta = math.pi * 0.5 + (d - pillStraight) / pillHalfH;
      pillPt = Offset(
        safeCx - pillStraight + pillHalfH * math.cos(theta),
        safeAnchorY + pillHalfH * math.sin(theta),
      );
    }
    final dropPt = _evalCubic(dropTip, dropLeftC1, dropLeftC2, dropLeftEq, u);
    points[2 * n + i] = Offset.lerp(pillPt, dropPt, m)!;
  }

  // Quadrant 3: 9 o'clock -> 12 o'clock
  for (var i = 0; i < n; i++) {
    final u = i / n;
    final d = u * pillQuadLen;
    final Offset pillPt;
    if (d <= pillArcLen) {
      final theta = math.pi + d / pillHalfH;
      pillPt = Offset(
        safeCx - pillStraight + pillHalfH * math.cos(theta),
        safeAnchorY + pillHalfH * math.sin(theta),
      );
    } else {
      pillPt = Offset(
        safeCx - pillStraight + (d - pillArcLen),
        safeAnchorY - pillHalfH,
      );
    }
    final dropTheta = math.pi + u * (math.pi * 0.5);
    final dropPt = Offset(
      safeCx + dropR * math.cos(dropTheta),
      bellyCy + dropR * math.sin(dropTheta),
    );
    points[3 * n + i] = Offset.lerp(pillPt, dropPt, m)!;
  }

  return points;
}

/// Smart 2D pan recognizer for [Day0ElasticSlider]:
/// - Pointer-down on/near the thumb pill ([isOnThumb] returns true) claims the
///   arena immediately for instant teardrop pop and full 2D bowstring bend,
///   never stolen by parent `SingleChildScrollView` or `ModalBottomSheet`.
/// - Pointer-down on the empty track away from the thumb observes motion until
///   displacement exceeds `kTouchSlop * 0.55` (~10px): horizontal-dominant
///   drags claim the arena for jump+2D-scrub; vertical-dominant drags reject
///   cleanly so parent scroll views scroll without mutating the slider.
class _ElasticSliderPanRecognizer extends PanGestureRecognizer {
  _ElasticSliderPanRecognizer({
    super.debugOwner,
    required this.isOnThumb,
  });

  bool Function(Offset localPosition) isOnThumb;

  int? _trackedPointer;
  Offset? _downLocalPos;
  bool _decided = false;
  Duration? lastEventTimeStamp;

  @override
  bool hasSufficientGlobalDistanceToAccept(
    PointerDeviceKind pointerDeviceKind,
    double? deviceTouchSlop,
  ) {
    // Arena resolution is explicitly governed by thumb-hit or directional slop.
    return false;
  }

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    if (_trackedPointer == null) {
      _trackedPointer = event.pointer;
      _downLocalPos = event.localPosition;
      lastEventTimeStamp = event.timeStamp;
      if (isOnThumb(event.localPosition)) {
        _decided = true;
        resolve(GestureDisposition.accepted);
      } else {
        _decided = false;
      }
    }
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event.pointer == _trackedPointer) {
      lastEventTimeStamp = event.timeStamp;
    }
    if (!_decided &&
        event.pointer == _trackedPointer &&
        _downLocalPos != null &&
        event is PointerMoveEvent) {
      final delta = event.localPosition - _downLocalPos!;
      final slop = (gestureSettings?.touchSlop ?? kTouchSlop) * 0.55;
      if (delta.distance > slop) {
        _decided = true;
        if (delta.dx.abs() >= delta.dy.abs()) {
          resolve(GestureDisposition.accepted);
        } else {
          resolve(GestureDisposition.rejected);
          return;
        }
      }
    }
    super.handleEvent(event);
  }

  @override
  void acceptGesture(int pointer) {
    _decided = true;
    super.acceptGesture(pointer);
  }

  @override
  void didStopTrackingLastPointer(int pointer) {
    _trackedPointer = null;
    _downLocalPos = null;
    _decided = false;
    super.didStopTrackingLastPointer(pointer);
  }
}

/// Elastic bowstring morphing slider modeled 1:1 on Day0's tactile fluid spec:
/// - Resting horizontal stadium pill (`34×22` / `26×17` compact) with neutral
///   baseline tick dots below the rounded track;
/// - Press/drag liquid 64-vertex morph into an upright teardrop pin balloon
///   driven by a real `SpringSimulation`, keeping the live tabular value above
///   the user's finger;
/// - 2D vertical rubber-band bowstring track bending with underdamped pluck
///   rebound on release, fully interruptible mid-bounce and rendered unclipped
///   via `OverlayPortal` while active (zero overlay cost at rest).
class Day0ElasticSlider extends StatefulWidget {
  final double value;
  final double min;
  final double max;
  final double? step;
  final int? divisions;
  final ValueChanged<double> onChanged;
  final ValueChanged<double>? onChangeEnd;
  final Day0Palette pal;
  final Color? accentColor;
  final String Function(double value)? labelBuilder;
  final IconData? leadingIcon;
  final IconData? trailingIcon;
  final int tickCount;
  final bool compact;
  final String? semanticsLabel;
  final bool showRestingValue;
  final double? defaultValue;

  const Day0ElasticSlider({
    super.key,
    required this.value,
    required this.min,
    required this.max,
    this.step,
    this.divisions,
    required this.onChanged,
    this.onChangeEnd,
    required this.pal,
    this.accentColor,
    this.labelBuilder,
    this.leadingIcon,
    this.trailingIcon,
    this.tickCount = 5,
    this.compact = false,
    this.semanticsLabel,
    this.showRestingValue = false,
    this.defaultValue,
  });

  @override
  State<Day0ElasticSlider> createState() => _Day0ElasticSliderState();
}

class _Day0ElasticSliderState extends State<Day0ElasticSlider>
    with TickerProviderStateMixin {
  static const SpringDescription _kMorphSpring = SpringDescription(
    mass: 1.0,
    stiffness: 360.0,
    damping: 31.0,
  );

  static const SpringDescription _kPluckSpring = SpringDescription(
    mass: 1.0,
    stiffness: 420.0,
    damping: 18.0,
  );

  static const SpringDescription _kTiltSpring = SpringDescription(
    mass: 1.0,
    stiffness: 360.0,
    damping: 24.0,
  );

  static const Tolerance _kMorphTolerance = Tolerance(
    distance: 0.001,
    velocity: 0.005,
  );

  static const Tolerance _kBendTolerance = Tolerance(
    distance: 0.05,
    velocity: 0.5,
  );

  static const double _kOverflowX = 42.0;
  static const double _kOverflowTop = 104.0;
  static const double _kOverflowBottom = 64.0;

  late final AnimationController _morphCtrl;
  late final AnimationController _bendCtrl;
  late final AnimationController _ratioCtrl;
  late final AnimationController _tiltCtrl;
  late final ValueNotifier<int> _paintTick;
  late final Listenable _repaintListenable;
  final LayerLink _layerLink = LayerLink();
  final OverlayPortalController _overlayCtrl = OverlayPortalController();
  final GlobalKey _trackKey = GlobalKey();

  bool _reduceMotion = false;
  bool _hasOverlay = false;
  bool _dragging = false;
  double _trackWidth = 0.0;
  double? _topRoomAboveTrack;
  double _dragValue = 0.0;
  double _lastEmittedValue = 0.0;
  double _ratioTarget = 0.0;
  Offset? _tapDownLocalPos;

  // 1:1 grab offset, inertial pendulum sway, and bowstring velocity handoff.
  double _grabOffsetX = 0.0;
  double _grabBendOffset = 0.0;
  double _grabStartDy = 0.0;
  int _lastMoveTimeMs = 0;
  double _lastLocalDx = 0.0;
  double _lastBendY = 0.0;
  double _bendVel = 0.0;
  bool _hasPointerClock = false;
  Timer? _tiltSettleTimer;

  double get _safeMin => widget.min.isFinite ? widget.min : 0.0;
  double get _safeMax => widget.max.isFinite ? widget.max : 0.0;
  double get _lo => math.min(_safeMin, _safeMax);
  double get _hi => math.max(_safeMin, _safeMax);
  double get _span {
    final s = _hi - _lo;
    return s.isFinite && s > 0.0 ? s : 0.0;
  }
  double get _maxBend => widget.compact ? 16.0 : 26.0;
  double get _trackBoxH => widget.compact ? 32.0 : 38.0;
  double get _trackCy => widget.compact ? 14.5 : 18.0;
  double get _pillHalfW => widget.compact ? 13.0 : 17.0;

  double get _effectiveStep {
    if (widget.step != null && widget.step! > 0.0 && widget.step!.isFinite) {
      return widget.step!;
    }
    if (widget.divisions != null && widget.divisions! > 0 && _span > 0.0) {
      return _span / widget.divisions!;
    }
    return 0.0;
  }

  double _clampOnly(double raw) {
    if (!raw.isFinite) return _lo;
    return raw.clamp(_lo, _hi);
  }

  double _clampAndSnap(double raw) {
    final clamped = _clampOnly(raw);
    final s = _effectiveStep;
    if (s > 0.0) {
      final quotient = (clamped - _lo) / s;
      if (!quotient.isFinite) return clamped;
      final steps = quotient.round();
      return (_lo + steps * s).clamp(_lo, _hi);
    }
    return clamped;
  }

  double _ratioForValue(double v) {
    if (_span <= 1e-9 || !v.isFinite) return 0.0;
    final r = (v - _lo) / _span;
    return r.isFinite ? r.clamp(0.0, 1.0) : 0.0;
  }

  String _formatLabel(double v) {
    final safe = v.isFinite ? v : _lo;
    final builder = widget.labelBuilder;
    if (builder != null) return builder(safe);
    return safe.round().toString();
  }

  double get _displayValue => _dragging ? _dragValue : _clampOnly(widget.value);

  bool get _isOverlayShowing => _hasOverlay && _overlayCtrl.isShowing;

  double _liveTrackWidth() {
    final leaderW = _layerLink.leaderSize?.width;
    if (leaderW != null && leaderW.isFinite && leaderW > 1.0) {
      return leaderW;
    }
    return _trackWidth;
  }

  bool _isPointOnThumb(Offset localPosition) {
    final w = _liveTrackWidth();
    if (!w.isFinite || w <= 1.0) return true;
    final pad = math.min(_pillHalfW, w * 0.45);
    final usable = w - pad * 2.0;
    final ratio = _ratioCtrl.value.isFinite
        ? _ratioCtrl.value.clamp(0.0, 1.0)
        : 0.0;
    final thumbX = usable <= 1.0 ? pad : pad + ratio * usable;
    return (localPosition.dx - thumbX).abs() <= 28.0;
  }

  void _animateRatioTo(double targetRatio) {
    if (_ratioCtrl.isAnimating && (_ratioTarget - targetRatio).abs() <= 1e-4) {
      return;
    }
    _ratioTarget = targetRatio;
    if ((_ratioCtrl.value - targetRatio).abs() <= 1e-4 &&
        !_ratioCtrl.isAnimating) {
      _ratioCtrl.value = targetRatio;
      return;
    }
    if (_reduceMotion) {
      _ratioCtrl.stop();
      _ratioCtrl.value = targetRatio;
      return;
    }
    final cur = _ratioCtrl.value;
    final vel = _ratioCtrl.isAnimating
        ? _ratioCtrl.velocity.clamp(-8.0, 8.0)
        : 0.0;
    _ratioCtrl.stop();
    _ratioCtrl.value = cur;
    _ratioCtrl.animateWith(
      SpringSimulation(
        kDay0SpringControl,
        cur,
        targetRatio,
        vel,
        tolerance: _kMorphTolerance,
      ),
    );
  }

  int _eventTimeMs(Duration? sourceTimeStamp) {
    final usePointer =
        sourceTimeStamp != null && sourceTimeStamp > Duration.zero;
    if (usePointer) {
      if (!_hasPointerClock) {
        _hasPointerClock = true;
        _lastMoveTimeMs = 0;
      }
      return sourceTimeStamp.inMilliseconds;
    }
    if (_hasPointerClock) {
      return _lastMoveTimeMs;
    }
    final frameMs =
        SchedulerBinding.instance.currentSystemFrameTimeStamp.inMilliseconds;
    if (frameMs > 0) return frameMs;
    return DateTime.now().millisecondsSinceEpoch;
  }

  void _springTiltTo(double targetTilt) {
    if (_reduceMotion) {
      _tiltCtrl.stop();
      _tiltCtrl.value = 0.0;
      return;
    }
    final cur = _tiltCtrl.value;
    final vel = _tiltCtrl.isAnimating
        ? _tiltCtrl.velocity.clamp(-6.0, 6.0)
        : 0.0;
    if ((cur - targetTilt).abs() <= 0.001 && vel.abs() <= 0.005) {
      _tiltCtrl.stop();
      _tiltCtrl.value = targetTilt;
      return;
    }
    _tiltCtrl.stop();
    _tiltCtrl.value = cur;
    _tiltCtrl.animateWith(
      SpringSimulation(
        _kTiltSpring,
        cur,
        targetTilt,
        vel,
        tolerance: _kMorphTolerance,
      ),
    );
  }

  @override
  void initState() {
    super.initState();
    final initial = _clampOnly(widget.value);
    _dragValue = initial;
    _lastEmittedValue = initial;
    _ratioTarget = _ratioForValue(initial);
    _paintTick = ValueNotifier<int>(0);

    _morphCtrl = AnimationController.unbounded(vsync: this, value: 0.0)
      ..addStatusListener(_onSpringStatus);
    _bendCtrl = AnimationController.unbounded(vsync: this, value: 0.0)
      ..addStatusListener(_onSpringStatus);
    _ratioCtrl = AnimationController.unbounded(
      vsync: this,
      value: _ratioTarget,
    );
    _tiltCtrl = AnimationController.unbounded(vsync: this, value: 0.0)
      ..addStatusListener(_onSpringStatus);
    _repaintListenable = Listenable.merge([
      _morphCtrl,
      _bendCtrl,
      _ratioCtrl,
      _tiltCtrl,
      _paintTick,
    ]);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _reduceMotion = day0ReduceMotion(context);
    _hasOverlay = Overlay.maybeOf(context) != null;
  }

  @override
  void didUpdateWidget(covariant Day0ElasticSlider oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_dragging) {
      final clamped = _clampOnly(widget.value);
      _dragValue = clamped;
      _lastEmittedValue = clamped;
      final targetRatio = _ratioForValue(clamped);
      if ((_ratioCtrl.value - targetRatio).abs() > 1e-4 ||
          (_ratioCtrl.isAnimating &&
              (_ratioTarget - targetRatio).abs() > 1e-4)) {
        _animateRatioTo(targetRatio);
      }
      _bumpPaint();
    }
  }

  @override
  void dispose() {
    _tiltSettleTimer?.cancel();
    _tiltSettleTimer = null;
    _morphCtrl.removeStatusListener(_onSpringStatus);
    _bendCtrl.removeStatusListener(_onSpringStatus);
    _tiltCtrl.removeStatusListener(_onSpringStatus);
    _morphCtrl.dispose();
    _bendCtrl.dispose();
    _ratioCtrl.dispose();
    _tiltCtrl.dispose();
    _paintTick.dispose();
    super.dispose();
  }

  void _bumpPaint() {
    _paintTick.value++;
  }

  void _onSpringStatus(AnimationStatus status) {
    if (status == AnimationStatus.completed ||
        status == AnimationStatus.dismissed) {
      _checkSettled();
    }
  }

  void _checkSettled() {
    if (!mounted || _dragging) return;
    final morphSettled =
        !_morphCtrl.isAnimating && _morphCtrl.value.abs() <= 0.002;
    final bendSettled =
        !_bendCtrl.isAnimating && _bendCtrl.value.abs() <= 0.05;
    final tiltSettled =
        !_tiltCtrl.isAnimating && _tiltCtrl.value.abs() <= 0.002;
    if (morphSettled && bendSettled && tiltSettled) {
      _morphCtrl.value = 0.0;
      _bendCtrl.value = 0.0;
      _tiltCtrl.value = 0.0;
      if (_overlayCtrl.isShowing) {
        _overlayCtrl.hide();
      }
      _bumpPaint();
    }
  }

  void _measureTopRoom() {
    if (!mounted) return;
    final ro = _trackKey.currentContext?.findRenderObject();
    if (ro is RenderBox && ro.hasSize && ro.attached) {
      final globalTop = ro.localToGlobal(Offset.zero).dy;
      final topSafe = MediaQuery.paddingOf(context).top + 6.0;
      _topRoomAboveTrack = globalTop - topSafe;
    }
  }

  double _rawRatioFromLocalDx(double dx) {
    final w = _liveTrackWidth();
    if (!w.isFinite || w <= 1.0) return _ratioCtrl.value;
    final pad = math.min(_pillHalfW, w * 0.45);
    final usable = w - pad * 2.0;
    if (usable <= 1.0) return 0.0;
    return ((dx - pad) / usable).clamp(0.0, 1.0);
  }

  void _applyPointerHorizontal(double dx, {required bool emitHaptic}) {
    final ratio = _rawRatioFromLocalDx(dx);
    _ratioCtrl.stop();
    _ratioCtrl.value = ratio;
    _ratioTarget = ratio;
    final rawVal = _lo + ratio * _span;
    final snapped = _clampAndSnap(rawVal);
    _dragValue = snapped;
    if ((snapped - _lastEmittedValue).abs() > 1e-6) {
      _lastEmittedValue = snapped;
      if (emitHaptic) {
        HapticFeedback.selectionClick();
      }
      widget.onChanged(snapped);
    }
  }

  void _handleTrackTap(Offset localPosition) {
    if (_dragging) return;
    final ratio = _rawRatioFromLocalDx(localPosition.dx);
    final snapped = _clampAndSnap(_lo + ratio * _span);
    final targetRatio = _ratioForValue(snapped);
    final prevResting = _clampOnly(widget.value);
    _dragValue = snapped;
    _animateRatioTo(targetRatio);
    if ((snapped - prevResting).abs() > 1e-6 ||
        (snapped - _lastEmittedValue).abs() > 1e-6) {
      _lastEmittedValue = snapped;
      HapticFeedback.selectionClick();
      widget.onChanged(snapped);
      widget.onChangeEnd?.call(snapped);
    }
    _bumpPaint();
  }

  void _beginInteraction(Offset localPosition, {Duration? sourceTimeStamp}) {
    _measureTopRoom();

    // Capture live spring state BEFORE stopping so mid-bounce re-grabs never jump.
    final curMorph = _morphCtrl.value;
    final curMorphVel = _morphCtrl.isAnimating
        ? _morphCtrl.velocity.clamp(-8.0, 8.0)
        : 0.0;
    final curBend = _reduceMotion ? 0.0 : _bendCtrl.value;

    _tiltSettleTimer?.cancel();
    _tiltSettleTimer = null;

    _morphCtrl.stop();
    _bendCtrl.stop();
    _ratioCtrl.stop();

    _dragging = true;
    _lastEmittedValue = _clampOnly(widget.value);
    _dragValue = _lastEmittedValue;
    _hasPointerClock = false;
    _lastMoveTimeMs = _eventTimeMs(sourceTimeStamp);
    _lastLocalDx = localPosition.dx;
    _bendVel = 0.0;

    // Preserve live bendY on initial grab; blend out smoothly as finger moves.
    _grabStartDy = localPosition.dy;
    final initialTargetBend = _reduceMotion
        ? 0.0
        : elasticSliderRubberBand(localPosition.dy - _trackCy, _maxBend);
    _grabBendOffset = curBend - initialTargetBend;
    _bendCtrl.value = curBend;
    _lastBendY = curBend;

    // 1:1 grab-offset preservation: pressing on/near the thumb blooms in-place
    // without mutating the value; dragging from empty track jumps immediately.
    final w = _liveTrackWidth();
    var grabbedOnThumb = !w.isFinite || w <= 1.0;
    var thumbX = 0.0;
    if (!grabbedOnThumb) {
      final pad = math.min(_pillHalfW, w * 0.45);
      final usable = w - pad * 2.0;
      final curRatio = _ratioCtrl.value.isFinite
          ? _ratioCtrl.value.clamp(0.0, 1.0)
          : 0.0;
      thumbX = usable <= 1.0 ? pad : pad + curRatio * usable;
      grabbedOnThumb = (localPosition.dx - thumbX).abs() <= _pillHalfW + 8.0;
    }

    if (grabbedOnThumb) {
      _grabOffsetX = (!w.isFinite || w <= 1.0)
          ? 0.0
          : (localPosition.dx - thumbX).clamp(-_pillHalfW, _pillHalfW);
      _ratioTarget = _ratioCtrl.value.isFinite
          ? _ratioCtrl.value.clamp(0.0, 1.0)
          : 0.0;
      HapticFeedback.selectionClick();
    } else {
      _grabOffsetX = 0.0;
      _applyPointerHorizontal(localPosition.dx, emitHaptic: true);
    }

    if (_hasOverlay && !_overlayCtrl.isShowing) {
      _overlayCtrl.show();
    }

    if (_reduceMotion) {
      _morphCtrl.value = 1.0;
      _tiltCtrl.stop();
      _tiltCtrl.value = 0.0;
    } else {
      _morphCtrl.value = curMorph;
      _morphCtrl.animateWith(
        SpringSimulation(
          _kMorphSpring,
          curMorph,
          1.0,
          curMorphVel,
          tolerance: _kMorphTolerance,
        ),
      );
      _springTiltTo(0.0);
    }
    _bumpPaint();
  }

  void _updateInteraction(Offset localPosition, {Duration? sourceTimeStamp}) {
    if (!_dragging) return;
    _measureTopRoom();
    _applyPointerHorizontal(localPosition.dx - _grabOffsetX, emitHaptic: true);

    if (_reduceMotion) {
      _bendCtrl.value = 0.0;
      _bendVel = 0.0;
      _tiltSettleTimer?.cancel();
      _tiltSettleTimer = null;
      _tiltCtrl.stop();
      _tiltCtrl.value = 0.0;
    } else {
      final targetBend = elasticSliderRubberBand(
        localPosition.dy - _trackCy,
        _maxBend,
      );
      if (_grabBendOffset.abs() > 0.05) {
        final travel = (localPosition.dy - _grabStartDy).abs();
        final blend = (1.0 - travel / 18.0).clamp(0.0, 1.0);
        _bendCtrl.value = targetBend + _grabBendOffset * blend;
        if (blend <= 0.0) _grabBendOffset = 0.0;
      } else {
        _bendCtrl.value = targetBend;
      }

      final newBend = _bendCtrl.value;
      final nowMs = _eventTimeMs(sourceTimeStamp);
      final dt = (nowMs - _lastMoveTimeMs) / 1000.0;
      if (dt >= 0.002 && dt <= 0.12) {
        final vx = (localPosition.dx - _lastLocalDx) / dt;
        final targetTilt = (-vx * 0.00024).clamp(-0.17, 0.17);
        _springTiltTo(targetTilt);
        _tiltSettleTimer?.cancel();
        _tiltSettleTimer = Timer(const Duration(milliseconds: 60), () {
          _tiltSettleTimer = null;
          if (!mounted || !_dragging) return;
          _springTiltTo(0.0);
        });

        final instVy = ((newBend - _lastBendY) / dt).clamp(-850.0, 850.0);
        _bendVel = _bendVel * 0.45 + instVy * 0.55;

        _lastMoveTimeMs = nowMs;
        _lastLocalDx = localPosition.dx;
        _lastBendY = newBend;
      } else if (dt > 0.12 || dt < 0.0) {
        _bendVel = 0.0;
        _lastMoveTimeMs = nowMs;
        _lastLocalDx = localPosition.dx;
        _lastBendY = newBend;
      }
    }
    _bumpPaint();
  }

  void _endInteraction({Duration? sourceTimeStamp, bool cancelled = false}) {
    if (!_dragging) return;
    _dragging = false;
    _grabOffsetX = 0.0;
    _grabBendOffset = 0.0;
    _tiltSettleTimer?.cancel();
    _tiltSettleTimer = null;

    final endMs = _eventTimeMs(sourceTimeStamp);
    final idleMs = endMs - _lastMoveTimeMs;
    final releaseVel = (cancelled || idleMs > 45 || idleMs < 0)
        ? 0.0
        : _bendVel.clamp(-850.0, 850.0);
    _bendVel = 0.0;
    _hasPointerClock = false;

    final snapped = _dragValue;
    final targetRatio = _ratioForValue(snapped);

    if (_reduceMotion) {
      _morphCtrl.stop();
      _bendCtrl.stop();
      _ratioCtrl.stop();
      _tiltCtrl.stop();
      _morphCtrl.value = 0.0;
      _bendCtrl.value = 0.0;
      _tiltCtrl.value = 0.0;
      _ratioCtrl.value = targetRatio;
      _ratioTarget = targetRatio;
      _checkSettled();
    } else {
      // Morph teardrop smoothly back to resting horizontal pill.
      final curMorph = _morphCtrl.value;
      final curMorphVel = _morphCtrl.isAnimating
          ? _morphCtrl.velocity.clamp(-8.0, 8.0)
          : 0.0;
      _morphCtrl.stop();
      if (curMorph.abs() > 0.002 || curMorphVel.abs() > 0.005) {
        _morphCtrl.value = curMorph;
        _morphCtrl.animateWith(
          SpringSimulation(
            _kMorphSpring,
            curMorph,
            0.0,
            curMorphVel,
            tolerance: _kMorphTolerance,
          ),
        );
      } else {
        _morphCtrl.value = 0.0;
      }

      // Underdamped bowstring pluck release spring with velocity handoff.
      final curBend = _bendCtrl.value;
      _bendCtrl.stop();
      if (curBend.abs() > 0.05 || releaseVel.abs() > 25.0) {
        _bendCtrl.value = curBend;
        _bendCtrl.animateWith(
          SpringSimulation(
            _kPluckSpring,
            curBend,
            0.0,
            releaseVel,
            tolerance: _kBendTolerance,
          ),
        );
      } else {
        _bendCtrl.value = 0.0;
      }

      // Inertial teardrop pendulum sway settles back upright.
      _springTiltTo(0.0);

      // Settle thumb smoothly onto exact snapped position.
      _animateRatioTo(targetRatio);

      _checkSettled();
    }

    _bumpPaint();
    widget.onChangeEnd?.call(snapped);
  }

  void _resetToDefault() {
    final rawDefault = widget.defaultValue;
    if (rawDefault == null || !rawDefault.isFinite || _dragging) return;
    final target = _clampOnly(rawDefault);
    final current = _clampOnly(widget.value);
    if ((current - target).abs() <= 1e-4) return;
    HapticFeedback.lightImpact();
    _dragValue = target;
    _lastEmittedValue = target;
    _animateRatioTo(_ratioForValue(target));
    widget.onChanged(target);
    widget.onChangeEnd?.call(target);
    _bumpPaint();
  }

  double _nudgeStep() {
    if (_span <= 1e-9) return 0.0;
    final s = _effectiveStep;
    if (s > 0.0) {
      if (_span / s <= 10.0) return s;
      final count = ((_span * 0.12) / s).round().clamp(1, 1000);
      return count * s;
    }
    return _span * 0.12;
  }

  void _nudge(int dir) {
    final delta = _nudgeStep();
    if (delta <= 0.0) return;
    final current = _clampOnly(widget.value);
    final next = _clampAndSnap(current + dir * delta);
    if ((next - current).abs() > 1e-6) {
      HapticFeedback.selectionClick();
      _dragValue = next;
      _lastEmittedValue = next;
      widget.onChanged(next);
      widget.onChangeEnd?.call(next);
    }
  }

  Widget _buildNudgeIcon(IconData icon, int dir, bool disabled) {
    final pal = widget.pal;
    final size = widget.compact ? 15.0 : 17.0;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: disabled ? null : () => _nudge(dir),
      child: SizedBox(
        width: widget.compact ? 24.0 : 28.0,
        height: _trackBoxH,
        child: Center(
          child: Icon(
            icon,
            size: size,
            color: disabled
                ? pal.textMuted.withValues(alpha: 0.42)
                : pal.textSecondary,
          ),
        ),
      ),
    );
  }

  Widget _buildRestingValuePill({
    required Day0Palette pal,
    required Color accent,
    required String displayLabel,
    required bool hasDefault,
    required bool isModified,
  }) {
    final textChild = FittedBox(
      fit: BoxFit.scaleDown,
      child: Text(
        displayLabel,
        maxLines: 1,
        softWrap: false,
        style: TextStyle(
          fontSize: widget.compact ? 11.0 : 11.5,
          fontWeight: FontWeight.w600,
          color: pal.textPrimary,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    );
    final pillW = widget.compact ? 46.0 : 52.0;
    final pillH = widget.compact ? 24.0 : 26.0;
    if (!hasDefault) {
      return Container(
        width: pillW,
        height: pillH,
        padding: const EdgeInsets.symmetric(horizontal: 5.0),
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: pal.bgPill,
          borderRadius: BorderRadius.circular(8.0),
        ),
        child: textChild,
      );
    }
    return GestureDetector(
      key: const ValueKey('elastic-slider-value-pill'),
      behavior: HitTestBehavior.opaque,
      onTap: isModified ? _resetToDefault : null,
      child: SizedBox(
        height: _trackBoxH,
        child: Center(
          child: AnimatedContainer(
            duration: _reduceMotion ? Duration.zero : kDay0DurationControl,
            curve: kDay0CurveOut,
            width: pillW,
            height: pillH,
            padding: const EdgeInsets.symmetric(horizontal: 5.0),
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: isModified
                  ? accent.withValues(alpha: pal.dark ? 0.22 : 0.14)
                  : pal.bgPill,
              borderRadius: BorderRadius.circular(8.0),
              border: Border.all(
                color: isModified
                    ? accent.withValues(alpha: pal.dark ? 0.38 : 0.28)
                    : Colors.transparent,
                width: 0.9,
              ),
            ),
            child: textChild,
          ),
        ),
      ),
    );
  }

  Widget _buildOverlayChild(BuildContext overlayContext) {
    final boxW = _liveTrackWidth();
    if (!boxW.isFinite || boxW <= 1.0) return const SizedBox.shrink();
    final totalW = boxW + _kOverflowX * 2.0;
    final totalH = _trackBoxH + _kOverflowTop + _kOverflowBottom;
    return IgnorePointer(
      child: OverflowBox(
        alignment: Alignment.topLeft,
        minWidth: 0.0,
        maxWidth: double.infinity,
        minHeight: 0.0,
        maxHeight: double.infinity,
        child: CompositedTransformFollower(
          link: _layerLink,
          showWhenUnlinked: false,
          targetAnchor: Alignment.topLeft,
          followerAnchor: Alignment.topLeft,
          offset: const Offset(-_kOverflowX, -_kOverflowTop),
          child: SizedBox(
            width: totalW,
            height: totalH,
            child: CustomPaint(
              size: Size(totalW, totalH),
              painter: _ElasticSliderPainter(
                repaint: _repaintListenable,
                morphGetter: () => _morphCtrl.value,
                bendGetter: () => _bendCtrl.value,
                ratioGetter: () => _ratioCtrl.value,
                tiltGetter: () => _tiltCtrl.value,
                labelGetter: () => _formatLabel(_displayValue),
                topRoomGetter: () => _topRoomAboveTrack,
                overlayShowingGetter: () => _isOverlayShowing,
                trackWidthGetter: _liveTrackWidth,
                pal: widget.pal,
                accent: widget.accentColor ?? widget.pal.todayBadgeBg,
                tickCount: widget.tickCount,
                compact: widget.compact,
                trackSize: Size(boxW, _trackBoxH),
                originOffset: const Offset(_kOverflowX, _kOverflowTop),
                isOverlayPass: true,
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    _reduceMotion = day0ReduceMotion(context);
    if (_reduceMotion) {
      _tiltSettleTimer?.cancel();
      _tiltSettleTimer = null;
      if (_tiltCtrl.isAnimating || _tiltCtrl.value != 0.0) {
        _tiltCtrl.stop();
        _tiltCtrl.value = 0.0;
      }
    }
    final hasOverlay = Overlay.maybeOf(context) != null;
    _hasOverlay = hasOverlay;

    final pal = widget.pal;
    final accent = widget.accentColor ?? pal.todayBadgeBg;
    final current = _displayValue;
    final displayLabel = _formatLabel(current);
    final atMin = (current - _lo).abs() <= 1e-6;
    final atMax = (_hi - current).abs() <= 1e-6;
    final double? resetTarget =
        widget.defaultValue != null && widget.defaultValue!.isFinite
        ? _clampOnly(widget.defaultValue!)
        : null;
    final isModified =
        resetTarget != null && (current - resetTarget).abs() > 1e-4;
    final step = _nudgeStep();
    final increasedLabel = _formatLabel(_clampAndSnap(current + step));
    final decreasedLabel = _formatLabel(_clampAndSnap(current - step));
    final tapSlop =
        (MediaQuery.maybeGestureSettingsOf(context)?.touchSlop ?? kTouchSlop) *
        0.55;

    Widget trackInteractive = LayoutBuilder(
      builder: (context, constraints) {
        final w = constraints.hasBoundedWidth
            ? constraints.maxWidth
            : (widget.compact ? 140.0 : 200.0);
        final widthChanged = (_trackWidth - w).abs() > 0.5;
        _trackWidth = w;
        if (widthChanged && _isOverlayShowing) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted && _isOverlayShowing) {
              _bumpPaint();
            }
          });
        }
        return RawGestureDetector(
          behavior: HitTestBehavior.opaque,
          gestures: <Type, GestureRecognizerFactory>{
            _ElasticSliderPanRecognizer:
                GestureRecognizerFactoryWithHandlers<
                  _ElasticSliderPanRecognizer
                >(
                  () => _ElasticSliderPanRecognizer(
                    debugOwner: this,
                    isOnThumb: _isPointOnThumb,
                  ),
                  (instance) {
                    instance.isOnThumb = _isPointOnThumb;
                    instance.dragStartBehavior = DragStartBehavior.down;
                    instance.onStart = (d) => _beginInteraction(
                      d.localPosition,
                      sourceTimeStamp:
                          d.sourceTimeStamp ?? instance.lastEventTimeStamp,
                    );
                    instance.onUpdate = (d) => _updateInteraction(
                      d.localPosition,
                      sourceTimeStamp:
                          d.sourceTimeStamp ?? instance.lastEventTimeStamp,
                    );
                    instance.onEnd = (_) => _endInteraction(
                      sourceTimeStamp: instance.lastEventTimeStamp,
                    );
                    instance.onCancel = () => _endInteraction(cancelled: true);
                  },
                ),
            TapGestureRecognizer:
                GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
                  () => TapGestureRecognizer(debugOwner: this),
                  (instance) {
                    instance.onTapDown = (d) =>
                        _tapDownLocalPos = d.localPosition;
                    instance.onTapUp = (d) {
                      final down = _tapDownLocalPos;
                      _tapDownLocalPos = null;
                      if (down == null ||
                          (d.localPosition - down).distance <= tapSlop) {
                        _handleTrackTap(d.localPosition);
                      }
                    };
                    instance.onTapCancel = () => _tapDownLocalPos = null;
                  },
                ),
          },
          child: SizedBox(
            key: _trackKey,
            width: w,
            height: _trackBoxH,
            child: CustomPaint(
              size: Size(w, _trackBoxH),
              painter: _ElasticSliderPainter(
                repaint: _repaintListenable,
                morphGetter: () => _morphCtrl.value,
                bendGetter: () => _bendCtrl.value,
                ratioGetter: () => _ratioCtrl.value,
                tiltGetter: () => _tiltCtrl.value,
                labelGetter: () => _formatLabel(_displayValue),
                topRoomGetter: () => _topRoomAboveTrack,
                overlayShowingGetter: () => _isOverlayShowing,
                trackWidthGetter: () => w,
                pal: pal,
                accent: accent,
                tickCount: widget.tickCount,
                compact: widget.compact,
                trackSize: Size(w, _trackBoxH),
                originOffset: Offset.zero,
                isOverlayPass: false,
              ),
            ),
          ),
        );
      },
    );

    trackInteractive = CompositedTransformTarget(
      link: _layerLink,
      child: trackInteractive,
    );

    if (hasOverlay) {
      trackInteractive = OverlayPortal(
        controller: _overlayCtrl,
        overlayChildBuilder: _buildOverlayChild,
        child: trackInteractive,
      );
    }

    return Semantics(
      slider: true,
      label: widget.semanticsLabel,
      value: displayLabel,
      increasedValue: increasedLabel,
      decreasedValue: decreasedLabel,
      onIncrease: () => _nudge(1),
      onDecrease: () => _nudge(-1),
      child: SizedBox(
        height: _trackBoxH,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            Expanded(
              child: Directionality(
                textDirection: TextDirection.ltr,
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.center,
                  children: [
                    if (widget.leadingIcon != null) ...[
                      _buildNudgeIcon(widget.leadingIcon!, -1, atMin),
                      const SizedBox(width: 2),
                    ],
                    Expanded(child: trackInteractive),
                    if (widget.trailingIcon != null) ...[
                      const SizedBox(width: 2),
                      _buildNudgeIcon(widget.trailingIcon!, 1, atMax),
                    ],
                  ],
                ),
              ),
            ),
            if (widget.showRestingValue) ...[
              const SizedBox(width: 8),
              _buildRestingValuePill(
                pal: pal,
                accent: accent,
                displayLabel: displayLabel,
                hasDefault: resetTarget != null,
                isModified: isModified,
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _ElasticSliderPainter extends CustomPainter {
  final double Function() morphGetter;
  final double Function() bendGetter;
  final double Function() ratioGetter;
  final double Function() tiltGetter;
  final String Function() labelGetter;
  final double? Function() topRoomGetter;
  final bool Function() overlayShowingGetter;
  final double Function() trackWidthGetter;
  final Day0Palette pal;
  final Color accent;
  final int tickCount;
  final bool compact;
  final Size trackSize;
  final Offset originOffset;
  final bool isOverlayPass;

  _ElasticSliderPainter({
    required super.repaint,
    required this.morphGetter,
    required this.bendGetter,
    required this.ratioGetter,
    required this.tiltGetter,
    required this.labelGetter,
    required this.topRoomGetter,
    required this.overlayShowingGetter,
    required this.trackWidthGetter,
    required this.pal,
    required this.accent,
    required this.tickCount,
    required this.compact,
    required this.trackSize,
    required this.originOffset,
    required this.isOverlayPass,
  });

  static double _smoothstep(double edge0, double edge1, double x) {
    final t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
  }

  @override
  void paint(Canvas canvas, Size size) {
    final liveW = isOverlayPass ? trackWidthGetter() : size.width;
    final w = (liveW.isFinite && liveW > 2.0) ? liveW : trackSize.width;
    if (!w.isFinite || w <= 2.0) return;

    final pillHalfW = compact ? 13.0 : 17.0;
    final pad = math.min(pillHalfW, w * 0.45);
    final trackLeft = pad;
    final trackRight = w - pad;
    final trackSpan = trackRight - trackLeft;
    if (trackSpan <= 1.0) return;

    final trackCy = compact ? 14.5 : 18.0;
    final overlayShowing = overlayShowingGetter();
    final rawRatio = ratioGetter();
    final ratio = rawRatio.isFinite ? rawRatio.clamp(0.0, 1.0) : 0.0;

    canvas.save();
    canvas.translate(originOffset.dx, originOffset.dy);

    // 1. Static baseline tick dots (painted ONLY on the inline pass).
    if (!isOverlayPass && tickCount > 0) {
      final dotY = trackCy + (compact ? 12.0 : 14.5);
      final baseR = compact ? 1.7 : 2.0;
      final baseColor = pal.dark ? Colors.white : Colors.black;
      final baseAlpha = pal.dark ? 0.22 : 0.18;
      final dotPaint = Paint()
        ..color = baseColor.withValues(alpha: baseAlpha)
        ..style = PaintingStyle.fill
        ..isAntiAlias = true;

      if (tickCount == 1) {
        canvas.drawCircle(
          Offset((trackLeft + trackRight) * 0.5, dotY),
          baseR,
          dotPaint,
        );
      } else {
        final activeDotPaint = Paint()
          ..color = baseColor.withValues(alpha: baseAlpha + 0.16)
          ..style = PaintingStyle.fill
          ..isAntiAlias = true;
        for (var i = 0; i < tickCount; i++) {
          final t = i / (tickCount - 1);
          final x = trackLeft + t * trackSpan;
          final isNear = (ratio - t).abs() < 0.035;
          canvas.drawCircle(
            Offset(x, dotY),
            isNear ? baseR + 0.35 : baseR,
            isNear ? activeDotPaint : dotPaint,
          );
        }
      }
    }

    // Inline pass skips active track & thumb whenever the overlay pass owns them.
    final drawActive = isOverlayPass || !overlayShowing;
    if (!drawActive) {
      canvas.restore();
      return;
    }

    final rawMorph = morphGetter();
    final morph = rawMorph.isFinite ? rawMorph : 0.0;
    final rawBend = bendGetter();
    final bendY = rawBend.isFinite ? rawBend : 0.0;
    final thumbX = trackLeft + ratio * trackSpan;
    final anchorY = trackCy + bendY;
    final trackStroke = compact ? 4.0 : 5.0;

    // 2. 2D Elastic Bowstring Track (inactive right segment, then active left).
    // Smoothly taper endpoint Y when dx < 6px so short stubs near 0%/100% never
    // pop in abruptly as a vertical bar during deep vertical bends.
    final inactiveColor = pal.dark
        ? Colors.white.withValues(alpha: 0.16)
        : Colors.black.withValues(alpha: 0.12);

    final dxR = trackRight - thumbX;
    if (dxR > 0.4) {
      final tR = (dxR / 6.0).clamp(0.0, 1.0);
      final endY = ui.lerpDouble(anchorY, trackCy, tR)!;
      final midR = thumbX + dxR * 0.5;
      final rightPath = Path()
        ..moveTo(thumbX, anchorY)
        ..cubicTo(midR, anchorY, midR, endY, trackRight, endY);
      canvas.drawPath(
        rightPath,
        Paint()
          ..color = inactiveColor
          ..style = PaintingStyle.stroke
          ..strokeWidth = trackStroke
          ..strokeCap = StrokeCap.round
          ..isAntiAlias = true,
      );
    }

    final dxL = thumbX - trackLeft;
    if (dxL > 0.4) {
      final tL = (dxL / 6.0).clamp(0.0, 1.0);
      final startY = ui.lerpDouble(anchorY, trackCy, tL)!;
      final midL = trackLeft + dxL * 0.5;
      final leftPath = Path()
        ..moveTo(trackLeft, startY)
        ..cubicTo(midL, startY, midL, anchorY, thumbX, anchorY);
      canvas.drawPath(
        leftPath,
        Paint()
          ..color = accent
          ..style = PaintingStyle.stroke
          ..strokeWidth = trackStroke
          ..strokeCap = StrokeCap.round
          ..isAntiAlias = true,
      );
    }

    // 3. Soft top safe-area clamping when near the top of the screen.
    final mClamped = morph.clamp(0.0, 1.0);
    final dropR = compact ? 16.0 : 19.5;
    final tipOffset = compact ? 3.5 : 4.5;
    var safeShiftY = 0.0;
    final topRoom = topRoomGetter();
    if (isOverlayPass && topRoom != null && mClamped > 0.01) {
      final fullDropTop = anchorY + tipOffset - 1.56 * dropR - dropR - 2.0;
      if (fullDropTop < -topRoom) {
        safeShiftY = (-topRoom - fullDropTop).clamp(0.0, 56.0) * mClamped;
      }
    }

    // 4. 64-vertex quadrant-aligned liquid contour path.
    final contourAnchorY = anchorY + safeShiftY;
    final pts = elasticSliderContourPoints(
      cx: thumbX,
      anchorY: contourAnchorY,
      morph: morph,
      compact: compact,
    );
    final shapePath = Path()..moveTo(pts.first.dx, pts.first.dy);
    for (var i = 1; i < pts.length; i++) {
      shapePath.lineTo(pts[i].dx, pts[i].dy);
    }
    shapePath.close();

    // Inertial pendulum sway pivoted 1:1 around the droplet tip on the bowstring.
    final rawTilt = tiltGetter();
    final tiltRad = (rawTilt.isFinite ? rawTilt : 0.0) * mClamped;
    final hasTilt = tiltRad.abs() > 0.001;
    if (hasTilt) {
      canvas.save();
      canvas.translate(thumbX, contourAnchorY);
      canvas.rotate(tiltRad);
      canvas.translate(-thumbX, -contourAnchorY);
    }

    // 5. Soft multi-layer elevation shadow.
    final ambientDy = ui.lerpDouble(1.5, 4.0, mClamped)!;
    final ambientBlur = ui.lerpDouble(3.5, 8.5, mClamped)!;
    canvas.save();
    canvas.translate(0.0, ambientDy);
    canvas.drawPath(
      shapePath,
      Paint()
        ..color = Colors.black.withValues(alpha: pal.dark ? 0.34 : 0.14)
        ..style = PaintingStyle.fill
        ..maskFilter = MaskFilter.blur(BlurStyle.normal, ambientBlur),
    );
    canvas.restore();

    if (mClamped > 0.05) {
      final glowDy = ui.lerpDouble(1.0, 3.0, mClamped)!;
      final glowBlur = ui.lerpDouble(2.5, 7.0, mClamped)!;
      canvas.save();
      canvas.translate(0.0, glowDy);
      canvas.drawPath(
        shapePath,
        Paint()
          ..color = accent.withValues(alpha: (pal.dark ? 0.28 : 0.22) * mClamped)
          ..style = PaintingStyle.fill
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, glowBlur),
      );
      canvas.restore();
    }

    // 6. Morphing fill (white / bgElevated -> warm transition -> solid accent) + border.
    final surfaceFill = pal.dark ? pal.bgElevated : const Color(0xFFFFFFFF);
    final fillT = Curves.easeInOut.transform(mClamped);
    final fillColor = Color.lerp(surfaceFill, accent, fillT)!;
    canvas.drawPath(
      shapePath,
      Paint()
        ..color = fillColor
        ..style = PaintingStyle.fill
        ..isAntiAlias = true,
    );
    canvas.drawPath(
      shapePath,
      Paint()
        ..color = accent
        ..style = PaintingStyle.stroke
        ..strokeWidth = compact ? 2.0 : 2.2
        ..strokeJoin = StrokeJoin.round
        ..isAntiAlias = true,
    );

    // Whisper-subtle inner top specular crescent along the upper teardrop bulb.
    if (mClamped > 0.25) {
      final specAlpha =
          (pal.dark ? 0.16 : 0.22) * _smoothstep(0.25, 0.90, mClamped);
      if (specAlpha > 0.004) {
        final pillHalfH = compact ? 8.5 : 11.0;
        final mContour = morph.clamp(-0.08, 1.12);
        final bellyCy = contourAnchorY + tipOffset - 1.56 * dropR;
        final specCy = ui.lerpDouble(contourAnchorY, bellyCy, mContour)!;
        final specR = ui.lerpDouble(pillHalfH, dropR, mContour)! - 2.5;
        if (specR > 1.0) {
          canvas.drawArc(
            Rect.fromCircle(center: Offset(thumbX, specCy), radius: specR),
            -130.0 * math.pi / 180.0,
            80.0 * math.pi / 180.0,
            false,
            Paint()
              ..color = Colors.white.withValues(alpha: specAlpha)
              ..style = PaintingStyle.stroke
              ..strokeWidth = 1.1
              ..strokeCap = StrokeCap.round
              ..isAntiAlias = true,
          );
        }
      }
    }

    // 7. Centered tabular value readout inside the rising teardrop bulb.
    final labelAlpha = _smoothstep(0.30, 0.82, mClamped);
    if (labelAlpha > 0.01) {
      final text = labelGetter();
      final onAccent = accent.computeLuminance() > 0.52
          ? const Color(0xFF1C1E24)
          : const Color(0xFFFFFFFF);
      final bellyCy = contourAnchorY + tipOffset - 1.56 * dropR;
      final mContour = morph.clamp(-0.08, 1.12);
      final labelCy = ui.lerpDouble(contourAnchorY, bellyCy, mContour)!;

      final maxLabelW = dropR * 2.0 - 5.5;
      var fontSize = compact
          ? (text.length <= 2 ? 11.5 : (text.length <= 3 ? 10.5 : 9.2))
          : (text.length <= 2 ? 13.5 : (text.length <= 3 ? 12.2 : 10.8));

      TextPainter layoutText(double sizePx) => TextPainter(
        text: TextSpan(
          text: text,
          style: TextStyle(
            fontSize: sizePx,
            fontWeight: FontWeight.w600,
            height: 1.0,
            color: onAccent.withValues(alpha: labelAlpha),
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        maxLines: 1,
        textDirection: TextDirection.ltr,
      )..layout();

      var tp = layoutText(fontSize);
      if (tp.width > maxLabelW && tp.width > 0.0) {
        final scaledSize = (fontSize * (maxLabelW / tp.width)).clamp(7.0, fontSize);
        tp = layoutText(scaledSize);
      }

      tp.paint(canvas, Offset(thumbX - tp.width * 0.5, labelCy - tp.height * 0.5));
    }

    if (hasTilt) {
      canvas.restore();
    }

    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _ElasticSliderPainter oldDelegate) =>
      oldDelegate.pal != pal ||
      oldDelegate.accent != accent ||
      oldDelegate.tickCount != tickCount ||
      oldDelegate.compact != compact ||
      oldDelegate.trackSize != trackSize ||
      oldDelegate.originOffset != originOffset ||
      oldDelegate.isOverlayPass != isOverlayPass;
}

import 'package:flutter/physics.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'day0_palette.dart';

/// Day0 统一临界阻尼弹簧参数（质量 1.0，刚度 320，阻尼 35.8，零过冲跟手）。
const SpringDescription kDay0SpringControl = SpringDescription(
  mass: 1.0,
  stiffness: 320.0,
  damping: 35.8,
);

/// 控件微交互标准时长（分段胶囊滑块、状态切换）。
const Duration kDay0DurationControl = Duration(milliseconds: 220);

/// 底卡与面板入退场标准时长。
const Duration kDay0DurationSheet = Duration(milliseconds: 260);

/// 统一缓出曲线。
const Curve kDay0CurveOut = Curves.easeOutCubic;

/// 检查系统无障碍「减弱动态效果」开关。
bool day0ReduceMotion(BuildContext context) =>
    MediaQuery.disableAnimationsOf(context);

/// 固定等宽槽位滑动分段胶囊：
/// - 选中态与未选中态均锁定 `FontWeight.w600`，杜绝切换字重导致的水平宽度抖动（DESIGN.md §5.3）；
/// - 由 `kDay0SpringControl` 临界阻尼弹簧驱动，支持中途打断无缝续接与可选 1:1 横向拖滑切换；
/// - 系统开启减弱动效时瞬切终态。
class SlidingSegmentedPill extends StatefulWidget {
  final List<String> labels;
  final int? selectedIndex;
  final ValueChanged<int> onSelected;
  final Day0Palette pal;
  final double height;
  final double fontSize;
  final Color? trackColor;
  final Color? thumbColor;
  final bool enableHorizontalScrub;
  final ValueChanged<double>? onScrubProgress;
  final VoidCallback? onScrubEnd;

  const SlidingSegmentedPill({
    super.key,
    required this.labels,
    required this.selectedIndex,
    required this.onSelected,
    required this.pal,
    this.height = 34,
    this.fontSize = 12.5,
    this.trackColor,
    this.thumbColor,
    this.enableHorizontalScrub = false,
    this.onScrubProgress,
    this.onScrubEnd,
  });

  @override
  State<SlidingSegmentedPill> createState() => _SlidingSegmentedPillState();
}

class _SlidingSegmentedPillState extends State<SlidingSegmentedPill>
    with SingleTickerProviderStateMixin {
  late final AnimationController _springCtrl;
  late final ValueNotifier<double> _thumbPos;
  bool _reduceMotion = false;
  bool _dragging = false;
  int? _lastHapticSlot;
  int? _springTargetSlot;

  int get _count => widget.labels.length;

  bool get _hasSelection =>
      widget.selectedIndex != null && widget.selectedIndex! >= 0 && _count > 0;

  int get _safeIndex =>
      _hasSelection ? widget.selectedIndex!.clamp(0, _count - 1) : 0;

  @override
  void initState() {
    super.initState();
    final initialPos = _safeIndex.toDouble();
    _thumbPos = ValueNotifier<double>(initialPos);
    _springCtrl = AnimationController.unbounded(vsync: this, value: initialPos)
      ..addListener(_onSpringTick);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _reduceMotion = day0ReduceMotion(context);
  }

  @override
  void didUpdateWidget(covariant SlidingSegmentedPill oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_count == 0) {
      if (_dragging) {
        _dragging = false;
        _lastHapticSlot = null;
        widget.onScrubEnd?.call();
      }
      _springCtrl.stop();
      _springTargetSlot = null;
      _thumbPos.value = 0.0;
      return;
    }

    var dragAborted = false;
    if ((!widget.enableHorizontalScrub || _count <= 1) && _dragging) {
      _dragging = false;
      _lastHapticSlot = null;
      dragAborted = true;
      widget.onScrubEnd?.call();
    }

    final oldCount = oldWidget.labels.length;
    final oldHasSel =
        oldWidget.selectedIndex != null &&
        oldWidget.selectedIndex! >= 0 &&
        oldCount > 0;
    final oldSafeIdx = oldHasSel
        ? oldWidget.selectedIndex!.clamp(0, oldCount - 1)
        : 0;
    final newHasSel = _hasSelection;
    final newSafeIdx = _safeIndex;

    if (oldCount != _count) {
      final maxIdx = (_count - 1).toDouble();
      final clamped = _thumbPos.value.clamp(0.0, maxIdx);
      if (_lastHapticSlot != null) {
        _lastHapticSlot = _lastHapticSlot!.clamp(0, _count - 1);
      }
      final invalidSpringTarget =
          _springCtrl.isAnimating &&
          (_springTargetSlot == null ||
              _springTargetSlot! >= _count ||
              !newHasSel ||
              _springTargetSlot != newSafeIdx);
      if (_thumbPos.value != clamped || invalidSpringTarget) {
        _springCtrl.stop();
        _springTargetSlot = null;
        _springCtrl.value = clamped;
        _thumbPos.value = clamped;
        if (!_dragging && newHasSel) {
          final target = newSafeIdx.toDouble();
          if ((clamped - target).abs() > 1e-4) {
            _springTo(target, targetSlot: newSafeIdx);
          }
          return;
        }
      }
    }

    if (_dragging) return;

    if (newHasSel &&
        _springCtrl.isAnimating &&
        _springTargetSlot == newSafeIdx &&
        newSafeIdx < _count) {
      return;
    }

    if (!oldHasSel && newHasSel) {
      _snapTo(newSafeIdx.toDouble());
    } else if (newHasSel && (oldSafeIdx != newSafeIdx || dragAborted)) {
      final currentVel = _springCtrl.isAnimating
          ? _springCtrl.velocity.clamp(-12.0, 12.0)
          : 0.0;
      _springTo(
        newSafeIdx.toDouble(),
        velocity: currentVel,
        targetSlot: newSafeIdx,
      );
    } else if (dragAborted) {
      _springTo(newSafeIdx.toDouble(), targetSlot: newSafeIdx);
    }
  }

  @override
  void dispose() {
    _springCtrl.removeListener(_onSpringTick);
    _springCtrl.dispose();
    _thumbPos.dispose();
    super.dispose();
  }

  void _onSpringTick() {
    _thumbPos.value = _springCtrl.value;
  }

  void _snapTo(double target) {
    _springCtrl.stop();
    _springTargetSlot = null;
    _springCtrl.value = target;
    _thumbPos.value = target;
  }

  void _springTo(double target, {double velocity = 0.0, int? targetSlot}) {
    if (_reduceMotion) {
      _snapTo(target);
      return;
    }
    final from = _thumbPos.value;
    if ((from - target).abs() < 1e-4 && velocity.abs() < 1e-3) {
      _snapTo(target);
      return;
    }
    _springTargetSlot = targetSlot;
    _springCtrl.stop();
    _springCtrl.value = from;
    final sim = SpringSimulation(kDay0SpringControl, from, target, velocity);
    _springCtrl.animateWith(sim);
  }

  double _rubberBandPos(double raw, int count) {
    final maxSlot = (count - 1).toDouble();
    if (raw < 0.0) {
      final d = -raw;
      return -(0.16 * d) / (d + 0.5);
    }
    if (raw > maxSlot) {
      final d = raw - maxSlot;
      return maxSlot + (0.16 * d) / (d + 0.5);
    }
    return raw;
  }

  double _posFromDx(double dx, double slotW, int count) {
    final raw = ((dx - 3.0) / slotW) - 0.5;
    return _rubberBandPos(raw, count);
  }

  void _handleDragStart(DragStartDetails details, double slotW, int count) {
    if (slotW <= 0 || count <= 1) return;
    _springCtrl.stop();
    _springTargetSlot = null;
    final wasHidden = !_hasSelection;
    _dragging = true;
    final pos = _posFromDx(details.localPosition.dx, slotW, count);
    final nearestSlot = pos.round().clamp(0, count - 1);
    if (_hasSelection && nearestSlot != _safeIndex) {
      HapticFeedback.selectionClick();
    }
    _lastHapticSlot = nearestSlot;
    _springCtrl.value = pos;
    _thumbPos.value = pos;
    if (wasHidden) {
      setState(() {});
    }
    widget.onScrubProgress?.call(pos);
  }

  void _handleDragUpdate(DragUpdateDetails details, double slotW, int count) {
    if (!_dragging || slotW <= 0 || count <= 1) return;
    final pos = _posFromDx(details.localPosition.dx, slotW, count);
    _springCtrl.value = pos;
    _thumbPos.value = pos;
    final nearestSlot = pos.round().clamp(0, count - 1);
    if (nearestSlot != _lastHapticSlot) {
      _lastHapticSlot = nearestSlot;
      HapticFeedback.selectionClick();
    }
    widget.onScrubProgress?.call(pos);
  }

  void _handleDragEnd(DragEndDetails details, double slotW, int count) {
    if (!_dragging) return;
    final wasHidden = !_hasSelection;
    _dragging = false;
    final pos = _thumbPos.value;
    final vx = details.velocity.pixelsPerSecond.dx;
    final velocitySlots = slotW > 0 ? (vx / slotW) : 0.0;
    final targetSlot = (pos + velocitySlots * 0.08).round().clamp(0, count - 1);
    if (targetSlot != _lastHapticSlot) {
      HapticFeedback.selectionClick();
    }
    _lastHapticSlot = null;
    _springTo(
      targetSlot.toDouble(),
      velocity: velocitySlots.clamp(-12.0, 12.0),
      targetSlot: targetSlot,
    );
    if (!_hasSelection || targetSlot != _safeIndex) {
      widget.onSelected(targetSlot);
    }
    if (wasHidden) {
      setState(() {});
    }
    widget.onScrubEnd?.call();
  }

  void _handleDragCancel() {
    if (!_dragging) return;
    final wasHidden = !_hasSelection;
    _dragging = false;
    _lastHapticSlot = null;
    _springTo(_safeIndex.toDouble(), targetSlot: _safeIndex);
    if (wasHidden) {
      setState(() {});
    }
    widget.onScrubEnd?.call();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.labels.isEmpty) {
      return SizedBox(height: widget.height);
    }
    final count = _count;
    final hasSelection = _hasSelection;
    final safeIndex = _safeIndex;
    final reduce = day0ReduceMotion(context);
    _reduceMotion = reduce;
    final dur = reduce ? Duration.zero : kDay0DurationControl;
    final canScrub = widget.enableHorizontalScrub && count > 1;
    final pal = widget.pal;

    return LayoutBuilder(
      builder: (context, constraints) {
        final hasBoundedWidth = constraints.hasBoundedWidth;
        final trackW = hasBoundedWidth
            ? (constraints.maxWidth - 6.0).clamp(0.0, double.infinity)
            : 0.0;
        final slotW = (hasBoundedWidth && count > 0) ? trackW / count : 0.0;

        Widget pill = Container(
          height: widget.height,
          padding: const EdgeInsets.all(3),
          clipBehavior: Clip.antiAlias,
          decoration: BoxDecoration(
            color: widget.trackColor ?? pal.bgPill,
            borderRadius: BorderRadius.circular(11),
          ),
          child: ValueListenableBuilder<double>(
            valueListenable: _thumbPos,
            builder: (context, thumbPos, _) {
              final showThumb = hasSelection || _dragging;
              final thumbOffsetX = hasBoundedWidth ? thumbPos * slotW : 0.0;
              return Stack(
                children: [
                  Positioned.fill(
                    child: AnimatedOpacity(
                      opacity: showThumb ? 1.0 : 0.0,
                      duration: dur,
                      curve: kDay0CurveOut,
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: Transform.translate(
                          offset: Offset(thumbOffsetX, 0),
                          child: SizedBox(
                            width: slotW,
                            height: double.infinity,
                            child: DecoratedBox(
                              decoration: BoxDecoration(
                                color: widget.thumbColor ?? pal.bgPillActive,
                                borderRadius: BorderRadius.circular(8),
                                boxShadow: [
                                  BoxShadow(
                                    color: Colors.black.withValues(
                                      alpha: pal.dark ? 0.24 : 0.07,
                                    ),
                                    blurRadius: 4,
                                    offset: const Offset(0, 1),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                  Row(
                    children: [
                      for (var i = 0; i < count; i++)
                        Expanded(
                          child: GestureDetector(
                            behavior: HitTestBehavior.opaque,
                            onTap: () {
                              if (!hasSelection || i != safeIndex) {
                                HapticFeedback.selectionClick();
                              }
                              widget.onSelected(i);
                            },
                            child: Center(
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 3,
                                ),
                                child: FittedBox(
                                  fit: BoxFit.scaleDown,
                                  child: Text(
                                    widget.labels[i],
                                    maxLines: 1,
                                    softWrap: false,
                                    style: TextStyle(
                                      fontSize: widget.fontSize,
                                      fontWeight: FontWeight.w600,
                                      color: showThumb
                                          ? Color.lerp(
                                              pal.textSecondary,
                                              pal.textPrimary,
                                              1.0 -
                                                  (i - thumbPos).abs().clamp(
                                                    0.0,
                                                    1.0,
                                                  ),
                                            )
                                          : pal.textSecondary,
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
              );
            },
          ),
        );

        if (canScrub) {
          pill = GestureDetector(
            behavior: HitTestBehavior.opaque,
            onHorizontalDragStart: (d) => _handleDragStart(d, slotW, count),
            onHorizontalDragUpdate: (d) => _handleDragUpdate(d, slotW, count),
            onHorizontalDragEnd: (d) => _handleDragEnd(d, slotW, count),
            onHorizontalDragCancel: _handleDragCancel,
            child: pill,
          );
        }

        return pill;
      },
    );
  }
}

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';

/// 手机端独立 4 粒度屏幕时间视图（日并行泳道 / 周 7 列聚合 / 月分类热力网格 / 年 2×6 十二月热力卡）：
/// - 全部 4 个粒度均配备 Android 13–15 边缘预测返回护栏、多指锁定、未来日期禁滑（iOS 橡皮筋回弹）与外部日期无回环同步；
/// - 日/周时间轴支持双指纵向捏合无级缩放（周视图自动联动 `adaptiveStBucketMins`）；
/// - 严格遵循极简 HIG 文案与 `day0ReduceMotion` 无障碍减弱动效。
class Day0ScreenTimeView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final VoidCallback onOpenBackupSettings;

  const Day0ScreenTimeView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onOpenBackupSettings,
  });

  @override
  State<Day0ScreenTimeView> createState() => _Day0ScreenTimeViewState();
}

class _Day0ScreenTimeViewState extends State<Day0ScreenTimeView> {
  static const double _dayMinHourH = 36.0;
  static const double _dayMaxHourH = 112.0;
  static const double _dayDefaultHourH = 56.0;

  static const double _weekMinHourH = 28.0;
  static const double _weekMaxHourH = 96.0;
  static const double _weekDefaultHourH = 48.0;

  double _dayHourH = _dayDefaultHourH;
  double _weekHourH = _weekDefaultHourH;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_onControllerChanged);
  }

  @override
  void didUpdateWidget(covariant Day0ScreenTimeView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerChanged);
      widget.controller.addListener(_onControllerChanged);
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerChanged);
    super.dispose();
  }

  void _onControllerChanged() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final meta = c.stMeta();
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    if (meta == null || !meta.hasData) {
      return _buildNotSyncedEmpty(c, pal, txt, bottomSafe);
    }

    final reduce = day0ReduceMotion(context);
    final range = c.stRange;
    final isDay = range == ScreenTimeRange.day;
    final foldAway = c.prefs.stDayFoldAway;
    final dur = reduce ? Duration.zero : kDay0DurationControl;

    return Container(
      color: pal.bgWindow,
      child: Column(
        children: [
          // 1. 顶部 4 粒度分段胶囊 + 日视图折叠离开开关（44pt）
          SizedBox(
            height: 44.0,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(12, 4, 12, 6),
              child: Row(
                children: [
                  Expanded(
                    child: SlidingSegmentedPill(
                      key: const ValueKey('st-range-pill'),
                      labels: [
                        txt.stRangeDay,
                        txt.stRangeWeek,
                        txt.stRangeMonth,
                        txt.stRangeYear,
                      ],
                      selectedIndex: range.index,
                      pal: pal,
                      height: 32,
                      fontSize: 12.0,
                      onSelected: (i) =>
                          c.setStRange(ScreenTimeRange.values[i]),
                    ),
                  ),
                  AnimatedSize(
                    duration: dur,
                    curve: kDay0CurveOut,
                    alignment: Alignment.centerRight,
                    child: AnimatedSwitcher(
                      duration: dur,
                      switchInCurve: kDay0CurveOut,
                      switchOutCurve: Curves.easeInCubic,
                      transitionBuilder: (child, anim) {
                        if (reduce) return child;
                        return FadeTransition(
                          opacity: anim,
                          child: ScaleTransition(
                            scale: Tween<double>(
                              begin: 0.94,
                              end: 1.0,
                            ).animate(anim),
                            child: child,
                          ),
                        );
                      },
                      child: isDay
                          ? Padding(
                              key: const ValueKey('st-fold-away-wrap'),
                              padding: const EdgeInsets.only(left: 8),
                              child: _FoldAwayTogglePill(
                                key: const ValueKey('st-fold-away-toggle'),
                                label: txt.stFoldAway,
                                active: foldAway,
                                pal: pal,
                                onTap: () {
                                  HapticFeedback.selectionClick();
                                  c.updatePrefs(
                                    c.prefs.copyWith(stDayFoldAway: !foldAway),
                                  );
                                },
                              ),
                            )
                          : const SizedBox.shrink(
                              key: ValueKey('st-fold-away-none'),
                            ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          // 2. 四粒度主体视图切换（淡入 + 0.985→1.0 微缩放）
          Expanded(
            child: AnimatedSwitcher(
              duration: dur,
              switchInCurve: kDay0CurveOut,
              switchOutCurve: Curves.easeInCubic,
              transitionBuilder: (child, animation) {
                if (reduce) return child;
                return FadeTransition(
                  opacity: animation,
                  child: ScaleTransition(
                    scale: Tween<double>(
                      begin: 0.985,
                      end: 1.0,
                    ).animate(animation),
                    child: child,
                  ),
                );
              },
              child: switch (range) {
                ScreenTimeRange.day => _StDayRangeView(
                  key: const ValueKey('st-sub-day'),
                  controller: c,
                  pal: pal,
                  txt: txt,
                  meta: meta,
                  hourHeight: _dayHourH,
                  minHourHeight: _dayMinHourH,
                  maxHourHeight: _dayMaxHourH,
                  onHourHeightChanged: (next) {
                    final clamped = next.clamp(_dayMinHourH, _dayMaxHourH);
                    if ((_dayHourH - clamped).abs() > 0.1) {
                      setState(() => _dayHourH = clamped);
                    }
                  },
                ),
                ScreenTimeRange.week => _StWeekRangeView(
                  key: const ValueKey('st-sub-week'),
                  controller: c,
                  pal: pal,
                  txt: txt,
                  hourHeight: _weekHourH,
                  minHourHeight: _weekMinHourH,
                  maxHourHeight: _weekMaxHourH,
                  onHourHeightChanged: (next) {
                    final clamped = next.clamp(_weekMinHourH, _weekMaxHourH);
                    if ((_weekHourH - clamped).abs() > 0.1) {
                      setState(() => _weekHourH = clamped);
                    }
                  },
                ),
                ScreenTimeRange.month => _StMonthRangeView(
                  key: const ValueKey('st-sub-month'),
                  controller: c,
                  pal: pal,
                  txt: txt,
                ),
                ScreenTimeRange.year => _StYearRangeView(
                  key: const ValueKey('st-sub-year'),
                  controller: c,
                  pal: pal,
                  txt: txt,
                ),
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildNotSyncedEmpty(
    Day0Controller c,
    Day0Palette pal,
    UiText txt,
    double bottomSafe,
  ) {
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 16.0,
    );
    return Container(
      color: pal.bgWindow,
      child: Padding(
        padding: EdgeInsets.fromLTRB(24, 0, 24, bottomPad),
        child: Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 56,
                height: 56,
                decoration: BoxDecoration(
                  color: pal.bgPill,
                  borderRadius: BorderRadius.circular(18),
                  border: Border.all(color: pal.gridLine, width: 0.8),
                ),
                child: Icon(
                  Icons.bar_chart_rounded,
                  size: 28,
                  color: pal.textMuted,
                ),
              ),
              const SizedBox(height: 14),
              Text(
                txt.stNotSynced,
                textAlign: TextAlign.center,
                style: TextStyle(
                  fontSize: 15,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
              const SizedBox(height: 16),
              GestureDetector(
                key: const ValueKey('st-go-sync-btn'),
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  widget.onOpenBackupSettings();
                },
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 18,
                    vertical: 10,
                  ),
                  decoration: BoxDecoration(
                    color: pal.accent,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const Icon(
                        Icons.sync_rounded,
                        size: 16,
                        color: Colors.white,
                      ),
                      const SizedBox(width: 6),
                      Flexible(
                        child: Text(
                          txt.stGoSync,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            fontSize: 13.5,
                            fontWeight: FontWeight.w600,
                            color: Colors.white,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _FoldAwayTogglePill extends StatelessWidget {
  final String label;
  final bool active;
  final Day0Palette pal;
  final VoidCallback onTap;

  const _FoldAwayTogglePill({
    super.key,
    required this.label,
    required this.active,
    required this.pal,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final bg = active
        ? pal.accent.withValues(alpha: pal.dark ? 0.24 : 0.13)
        : pal.bgPill;
    final fg = active ? pal.accent : pal.textSecondary;
    final border = active
        ? pal.accent.withValues(alpha: pal.dark ? 0.48 : 0.34)
        : pal.gridLine;

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 112),
        child: Container(
          height: 32,
          padding: const EdgeInsets.symmetric(horizontal: 9),
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: border, width: 0.8),
          ),
          child: Center(
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    active
                        ? Icons.unfold_less_rounded
                        : Icons.unfold_more_rounded,
                    size: 14,
                    color: fg,
                  ),
                  const SizedBox(width: 3),
                  Text(
                    label,
                    maxLines: 1,
                    softWrap: false,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w600,
                      color: fg,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// ───────────────────────── 共享纯日期与颜色工具 ─────────────────────────

DateTime _addDays(DateTime d, int offset) =>
    DateTime(d.year, d.month, d.day + offset);

int _dayDiff(DateTime to, DateTime from) => DateTime.utc(
  to.year,
  to.month,
  to.day,
).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

DateTime _mondayOf(DateTime d) {
  final clean = dateOnly(d);
  return DateTime(clean.year, clean.month, clean.day - (clean.weekday - 1));
}

int _monthDiff(DateTime from, DateTime to) =>
    (to.year - from.year) * 12 + (to.month - from.month);

Color _hexColor(int rgb) => Color(0xFF000000 | (rgb & 0xFFFFFF));

/// WCAG 亮度自适应热力格数字前景色（按 `bgElevated` 混合后的真实感知亮度切换高对比黑白字）。
Color _heatmapCellTextColor(int colorHex, double alpha, bool dark) {
  final r = ((colorHex >> 16) & 0xFF) / 255.0;
  final g = ((colorHex >> 8) & 0xFF) / 255.0;
  final b = (colorHex & 0xFF) / 255.0;
  final bg = dark ? 0.14 : 0.98;
  final br = r * alpha + bg * (1.0 - alpha);
  final bgC = g * alpha + bg * (1.0 - alpha);
  final bb = b * alpha + bg * (1.0 - alpha);
  final lum = 0.2126 * br + 0.7152 * bgC + 0.0722 * bb;
  if (lum < 0.54) {
    return Colors.white.withValues(alpha: 0.95);
  }
  return const Color(0xFF1A1E28).withValues(alpha: 0.90);
}

bool _matchesLaneBlock(StInspectorItem? peek, DateTime day, StLaneBlock b) {
  if (peek == null) return false;
  if (dateOnly(peek.date) != dateOnly(day)) return false;
  final start = b.startMinF.floor().clamp(0, 24 * 60 - 1);
  final end = b.endMinF.ceil().clamp(start + 1, 24 * 60);
  return peek.startMin == start &&
      peek.endMin == end &&
      peek.activeMs == b.activeMs;
}

bool _matchesWeekBlock(StInspectorItem? peek, StBlock b) {
  if (peek == null) return false;
  if (dateOnly(peek.date) != dateOnly(b.date)) return false;
  final start = b.startMin.clamp(0, 24 * 60 - 1);
  final end = b.endMin.clamp(start + 1, 24 * 60);
  return peek.startMin == start &&
      peek.endMin == end &&
      peek.activeMs == b.activeMs;
}

// ───────────────────────── 共享多段分类占比条 ─────────────────────────

class _StCategoryProportionBar extends StatelessWidget {
  final List<StCategoryShare> categories;
  final int totalMs;
  final double height;
  final Day0Palette pal;
  final int maxSegments;

  const _StCategoryProportionBar({
    required this.categories,
    required this.totalMs,
    required this.height,
    required this.pal,
    this.maxSegments = 6,
  });

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: height,
      width: double.infinity,
      child: CustomPaint(
        painter: _CategoryBarPainter(
          categories: categories,
          totalMs: totalMs,
          pal: pal,
          maxSegments: maxSegments,
        ),
      ),
    );
  }
}

class _CategoryBarPainter extends CustomPainter {
  final List<StCategoryShare> categories;
  final int totalMs;
  final Day0Palette pal;
  final int maxSegments;

  const _CategoryBarPainter({
    required this.categories,
    required this.totalMs,
    required this.pal,
    required this.maxSegments,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0.5 || size.height <= 0.5) return;
    final radius = Radius.circular(size.height * 0.5);
    final trackRect = Offset.zero & size;
    final trackRRect = RRect.fromRectAndRadius(trackRect, radius);

    canvas.drawRRect(
      trackRRect,
      Paint()..color = pal.bgPill.withValues(alpha: pal.dark ? 0.72 : 0.85),
    );

    if (totalMs <= 0 || categories.isEmpty) return;

    final positive = [
      for (final c in categories)
        if (c.durationMs > 0) c,
    ];
    if (positive.isEmpty) return;

    final shown = positive.length > maxSegments
        ? positive.sublist(0, maxSegments)
        : positive;
    final shownSum = shown.fold<int>(0, (acc, c) => acc + c.durationMs);
    final denom = math.max(totalMs, shownSum);
    if (denom <= 0) return;

    canvas.save();
    canvas.clipRRect(trackRRect);

    final gap = size.width >= 48.0 ? 1.5 : 0.8;
    var cursorX = 0.0;
    final paint = Paint()..style = PaintingStyle.fill;

    for (var i = 0; i < shown.length; i++) {
      final seg = shown[i];
      final frac = seg.durationMs / denom;
      final isLast = i == shown.length - 1;
      final remaining = size.width - cursorX;
      if (remaining <= 0.2) break;
      final rawW = isLast
          ? math.min(remaining, math.max(size.width * frac, 1.5))
          : size.width * frac;
      final segW = math.max(rawW - (isLast ? 0.0 : gap), 1.0);
      paint.color = _hexColor(seg.colorHex);
      canvas.drawRect(
        Rect.fromLTWH(cursorX, 0.0, math.min(segW, remaining), size.height),
        paint,
      );
      cursorX += segW + gap;
    }

    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _CategoryBarPainter oldDelegate) =>
      oldDelegate.totalMs != totalMs ||
      oldDelegate.categories != categories ||
      oldDelegate.pal.dark != pal.dark ||
      oldDelegate.maxSegments != maxSegments;
}

// ───────────────────────── 共享边缘护栏水平翻页器（全 4 粒度复用） ─────────────────────────

class _StEdgeGuardedPagePhysics extends BouncingScrollPhysics {
  final bool Function() isLocked;

  const _StEdgeGuardedPagePhysics({required this.isLocked, super.parent});

  @override
  _StEdgeGuardedPagePhysics applyTo(ScrollPhysics? ancestor) =>
      _StEdgeGuardedPagePhysics(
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

class _StEdgeGuardedPager extends StatefulWidget {
  final Key pagerKey;
  final Day0Controller controller;
  final int initialPage;
  final int targetPage;
  final int itemCount;
  final ValueChanged<int> onPageSettled;
  final Widget Function(BuildContext context, int page) itemBuilder;

  const _StEdgeGuardedPager({
    required this.pagerKey,
    required this.controller,
    required this.initialPage,
    required this.targetPage,
    required this.itemCount,
    required this.onPageSettled,
    required this.itemBuilder,
  });

  @override
  State<_StEdgeGuardedPager> createState() => _StEdgeGuardedPagerState();
}

class _StEdgeGuardedPagerState extends State<_StEdgeGuardedPager> {
  late final PageController _pageCtrl;
  late final ScrollPhysics _activePhysics;

  int _currentPage = 0;
  int _animToken = 0;
  int? _animTargetPage;
  bool _programmaticJump = false;
  bool _inSyncJump = false;
  bool _pendingSync = false;
  bool _syncScheduled = false;
  late int _lastSyncedTarget;

  // Android 13–15 边缘预测返回护栏 + 多指捏合锁定
  final Map<int, Offset> _activePointers = {};
  bool _pagerLocked = false;
  double _lastVerticalScroll = 0.0;

  bool _isLocked() => _pagerLocked;

  int get _clampedTarget =>
      widget.targetPage.clamp(0, math.max(0, widget.itemCount - 1));

  @override
  void initState() {
    super.initState();
    final int maxPage = math.max(0, widget.itemCount - 1);
    final int init = widget.initialPage.clamp(0, maxPage);
    _currentPage = init;
    _lastSyncedTarget = _clampedTarget;
    _pageCtrl = PageController(initialPage: init);
    _activePhysics = _StEdgeGuardedPagePhysics(isLocked: _isLocked);
  }

  @override
  void didUpdateWidget(covariant _StEdgeGuardedPager oldWidget) {
    super.didUpdateWidget(oldWidget);
    final nextTarget = _clampedTarget;
    if (nextTarget != _lastSyncedTarget) {
      _scheduleSyncIfNeeded();
    }
  }

  @override
  void dispose() {
    _pageCtrl.dispose();
    super.dispose();
  }

  void _scheduleSyncIfNeeded() {
    if (_activePointers.isNotEmpty) {
      _pendingSync = true;
      return;
    }
    final target = _clampedTarget;
    if (_animTargetPage == target) {
      _lastSyncedTarget = target;
      _pendingSync = false;
      return;
    }
    if (_pageCtrl.hasClients) {
      final livePage = _pageCtrl.page?.round() ?? _currentPage;
      if (livePage == target && _animTargetPage == null) {
        _currentPage = target;
        _lastSyncedTarget = target;
        _pendingSync = false;
        return;
      }
    }
    if (_syncScheduled) return;
    _syncScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _syncScheduled = false;
      _syncPageToTarget();
    });
  }

  void _syncPageToTarget() {
    if (!mounted) return;
    if (!_pageCtrl.hasClients || _activePointers.isNotEmpty) {
      _pendingSync = true;
      return;
    }
    final target = _clampedTarget;
    _pendingSync = false;
    if (_animTargetPage == target) {
      _lastSyncedTarget = target;
      return;
    }
    final livePage = _pageCtrl.page?.round() ?? _currentPage;
    if (livePage == target && _animTargetPage == null) {
      _currentPage = target;
      _lastSyncedTarget = target;
      return;
    }
    final distance = (target - livePage).abs();
    final reduce = day0ReduceMotion(context);
    final token = ++_animToken;
    _programmaticJump = true;
    _currentPage = target;
    _lastSyncedTarget = target;
    if (distance <= 1 && !reduce) {
      _animTargetPage = target;
      _pageCtrl
          .animateToPage(
            target,
            duration: kDay0DurationControl,
            curve: kDay0CurveOut,
          )
          .whenComplete(() {
            if (_animToken == token) {
              _animTargetPage = null;
              _programmaticJump = false;
            }
          });
    } else {
      _animTargetPage = target;
      _inSyncJump = true;
      try {
        _pageCtrl.jumpToPage(target);
      } finally {
        _inSyncJump = false;
      }
      if (_animToken == token) {
        _animTargetPage = null;
        _programmaticJump = false;
      }
    }
  }

  bool _handleScrollEnd(ScrollEndNotification n) {
    if (n.metrics.axis != Axis.horizontal) return false;
    if (_inSyncJump || !_pageCtrl.hasClients) return false;
    final settledPage = _pageCtrl.page?.round();
    if (settledPage == null) return false;
    if (_programmaticJump) {
      if (_animTargetPage == settledPage) {
        _currentPage = settledPage;
        _animTargetPage = null;
        _programmaticJump = false;
        return false;
      }
      _animToken++;
      _animTargetPage = null;
      _programmaticJump = false;
    }
    _currentPage = settledPage;
    if (settledPage == _clampedTarget) return false;
    _lastSyncedTarget = settledPage;
    widget.onPageSettled(settledPage);
    return false;
  }

  void _handlePointerDown(
    PointerDownEvent e, {
    required double width,
    required double leftGuard,
    required double rightGuard,
  }) {
    _activePointers[e.pointer] = e.position;
    final inEdge =
        e.localPosition.dx < leftGuard ||
        e.localPosition.dx > width - rightGuard;
    final nextLock = _pagerLocked || inEdge || _activePointers.length >= 2;
    if (nextLock != _pagerLocked) {
      setState(() => _pagerLocked = nextLock);
    }
  }

  void _handlePointerUpOrCancel(PointerEvent e) {
    _activePointers.remove(e.pointer);
    if (_activePointers.isEmpty) {
      if (_pagerLocked && mounted) {
        setState(() => _pagerLocked = false);
      }
      if (_pendingSync) {
        _pendingSync = false;
        _scheduleSyncIfNeeded();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final sysInsets = MediaQuery.systemGestureInsetsOf(context);
    final leftGuard = math.max(24.0, sysInsets.left);
    final rightGuard = math.max(24.0, sysInsets.right);

    if (_clampedTarget != _lastSyncedTarget) {
      _scheduleSyncIfNeeded();
    }

    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        return Listener(
          behavior: HitTestBehavior.translucent,
          onPointerDown: (e) => _handlePointerDown(
            e,
            width: width,
            leftGuard: leftGuard,
            rightGuard: rightGuard,
          ),
          onPointerUp: _handlePointerUpOrCancel,
          onPointerCancel: _handlePointerUpOrCancel,
          child: NotificationListener<ScrollNotification>(
            onNotification: (n) {
              if (n.metrics.axis == Axis.horizontal) {
                if (n is ScrollStartNotification && n.dragDetails != null) {
                  _programmaticJump = false;
                  _animTargetPage = null;
                  _animToken++;
                }
                return false;
              }
              if (n.metrics.axis == Axis.vertical &&
                  _activePointers.length < 2) {
                if (n is ScrollStartNotification) {
                  _lastVerticalScroll = n.metrics.pixels;
                } else if (n is ScrollUpdateNotification) {
                  final dy = n.metrics.pixels - _lastVerticalScroll;
                  _lastVerticalScroll = n.metrics.pixels;
                  if (dy > 10 && !c.dockCollapsed) {
                    c.setDockCollapsed(true);
                  } else if (dy < -12 && c.dockCollapsed) {
                    c.setDockCollapsed(false);
                  }
                }
              }
              return false;
            },
            child: NotificationListener<ScrollEndNotification>(
              onNotification: _handleScrollEnd,
              child: PageView.builder(
                key: widget.pagerKey,
                controller: _pageCtrl,
                itemCount: widget.itemCount,
                physics: _pagerLocked
                    ? const NeverScrollableScrollPhysics()
                    : _activePhysics,
                onPageChanged: (page) {
                  _currentPage = page;
                  if (_programmaticJump) return;
                  if (page == _clampedTarget) return;
                  HapticFeedback.selectionClick();
                  _lastSyncedTarget = page;
                  widget.onPageSettled(page);
                },
                itemBuilder: widget.itemBuilder,
              ),
            ),
          ),
        );
      },
    );
  }
}

// ───────────────────────── 粒度 1：日视图（并行线程泳道） ─────────────────────────

class _FoldedAwayBand {
  final double startMin;
  final double endMin;
  final int durationMs;
  final double yTop;

  const _FoldedAwayBand({
    required this.startMin,
    required this.endMin,
    required this.durationMs,
    required this.yTop,
  });
}

class _LaneTimeMapper {
  static const double awayBandH = 28.0;
  static const double topPad = 10.0;
  static const double bottomPad = 12.0;

  final double effHourH;
  final bool foldActive;
  final List<_FoldedAwayBand> bands;
  final double totalHeight;

  const _LaneTimeMapper({
    required this.effHourH,
    required this.foldActive,
    required this.bands,
    required this.totalHeight,
  });

  double get pxPerMin => effHourH / 60.0;

  factory _LaneTimeMapper.build({
    required double baseHourH,
    required bool foldAway,
    required List<StAwayGap> awayGaps,
  }) {
    final validGaps = <({double startMin, double endMin, int durationMs})>[];
    if (foldAway && awayGaps.isNotEmpty) {
      final sorted = List<StAwayGap>.from(awayGaps)
        ..sort((a, b) => a.startMinF.compareTo(b.startMinF));
      var cursorMin = 0.0;
      for (final g in sorted) {
        final gs = g.startMinF.clamp(0.0, 1440.0);
        final ge = g.endMinF.clamp(0.0, 1440.0);
        if (ge <= gs + 1.0 || gs < cursorMin) continue;
        validGaps.add((startMin: gs, endMin: ge, durationMs: g.durationMs));
        cursorMin = ge;
      }
    }

    final active = validGaps.isNotEmpty;
    final effHourH = active ? baseHourH * 2.0 : baseHourH;
    final pxPerMin = effHourH / 60.0;

    if (!active) {
      return _LaneTimeMapper(
        effHourH: effHourH,
        foldActive: false,
        bands: const [],
        totalHeight: topPad + 24.0 * effHourH + bottomPad,
      );
    }

    final bands = <_FoldedAwayBand>[];
    var cursorMin = 0.0;
    var cursorY = topPad;
    for (final g in validGaps) {
      cursorY += (g.startMin - cursorMin) * pxPerMin;
      bands.add(
        _FoldedAwayBand(
          startMin: g.startMin,
          endMin: g.endMin,
          durationMs: g.durationMs,
          yTop: cursorY,
        ),
      );
      cursorY += awayBandH;
      cursorMin = g.endMin;
    }
    cursorY += (1440.0 - cursorMin) * pxPerMin + bottomPad;

    return _LaneTimeMapper(
      effHourH: effHourH,
      foldActive: true,
      bands: bands,
      totalHeight: math.max(cursorY, 240.0),
    );
  }

  double yOf(double minF) {
    final m = minF.clamp(0.0, 1440.0);
    var cMin = 0.0;
    var cY = topPad;
    for (final b in bands) {
      if (m <= b.startMin) {
        return cY + (m - cMin) * pxPerMin;
      }
      if (m < b.endMin) {
        final frac = (m - b.startMin) / math.max(b.endMin - b.startMin, 0.01);
        return b.yTop + frac * awayBandH;
      }
      cMin = b.endMin;
      cY = b.yTop + awayBandH;
    }
    return cY + (m - cMin) * pxPerMin;
  }

  double minOf(double y) {
    if (y <= topPad) return 0.0;
    var cMin = 0.0;
    var cY = topPad;
    for (final b in bands) {
      if (y <= b.yTop) {
        return (cMin + (y - cY) / pxPerMin).clamp(0.0, 1440.0);
      }
      final bBot = b.yTop + awayBandH;
      if (y < bBot) {
        final frac = (y - b.yTop) / awayBandH;
        return (b.startMin + frac * (b.endMin - b.startMin)).clamp(0.0, 1440.0);
      }
      cMin = b.endMin;
      cY = bBot;
    }
    return (cMin + (y - cY) / pxPerMin).clamp(0.0, 1440.0);
  }

  bool skipsHourTick(int hour) {
    if (!foldActive) return false;
    final m = hour * 60.0;
    final y = yOf(m);
    for (final b in bands) {
      if (m > b.startMin && m < b.endMin) return true;
      if (y >= b.yTop - 7.0 && y <= b.yTop + awayBandH + 7.0) return true;
    }
    return false;
  }
}

class _StDayRangeView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final StMeta meta;
  final double hourHeight;
  final double minHourHeight;
  final double maxHourHeight;
  final ValueChanged<double> onHourHeightChanged;

  const _StDayRangeView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.meta,
    required this.hourHeight,
    required this.minHourHeight,
    required this.maxHourHeight,
    required this.onHourHeightChanged,
  });

  @override
  State<_StDayRangeView> createState() => _StDayRangeViewState();
}

class _StDayRangeViewState extends State<_StDayRangeView> {
  static const int _baseIndex = 36500;
  late final DateTime _anchorToday;

  @override
  void initState() {
    super.initState();
    _anchorToday = dateOnly(widget.controller.today);
  }

  DateTime _dayForPage(int page) => _addDays(_anchorToday, page - _baseIndex);

  int _pageForDay(DateTime d) => _baseIndex + _dayDiff(dateOnly(d), _anchorToday);

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final today = dateOnly(c.today);
    final todayPage = _pageForDay(today);
    final maxPage = math.max(0, todayPage);
    final itemCount = maxPage + 1;
    final targetPage = _pageForDay(c.selectedDate).clamp(0, maxPage);

    return _StEdgeGuardedPager(
      pagerKey: const ValueKey('st-day-pager'),
      controller: c,
      initialPage: targetPage,
      targetPage: targetPage,
      itemCount: itemCount,
      onPageSettled: (page) {
        final nextDay = _dayForPage(page);
        if (!nextDay.isAfter(today) && nextDay != dateOnly(c.selectedDate)) {
          c.selectDate(nextDay);
        }
      },
      itemBuilder: (context, page) {
        final day = _dayForPage(page);
        return _StDayPage(
          key: ValueKey('st-day-page-${formatIsoDate(day)}'),
          day: day,
          controller: c,
          pal: widget.pal,
          txt: widget.txt,
          meta: widget.meta,
          hourHeight: widget.hourHeight,
          minHourHeight: widget.minHourHeight,
          maxHourHeight: widget.maxHourHeight,
          onHourHeightChanged: widget.onHourHeightChanged,
        );
      },
    );
  }
}

class _StDayPage extends StatefulWidget {
  final DateTime day;
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final StMeta meta;
  final double hourHeight;
  final double minHourHeight;
  final double maxHourHeight;
  final ValueChanged<double> onHourHeightChanged;

  const _StDayPage({
    super.key,
    required this.day,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.meta,
    required this.hourHeight,
    required this.minHourHeight,
    required this.maxHourHeight,
    required this.onHourHeightChanged,
  });

  @override
  State<_StDayPage> createState() => _StDayPageState();
}

class _StDayPageState extends State<_StDayPage> {
  static const double _gutterW = 44.0;
  static const double _rightEdgePad = 6.0;

  late final ScrollController _scrollCtrl;
  bool _hasAutoScrolled = false;
  bool _lastFoldAway = true;

  // 双指纵向捏合缩放
  final Map<int, Offset> _pinchPointers = {};
  bool _pinchActive = false;
  double _pinchStartSpan = 0.0;
  double _pinchStartHourH = 56.0;
  double _pinchFocalMin = 8 * 60.0;
  double _pinchFocalLocalY = 120.0;
  double? _pendingAnchorScroll;
  String? _zoomHudText;
  Timer? _hudTimer;

  StDayView? _queryDayView() {
    final c = widget.controller;
    final list = c.stRangeDays(
      start: widget.day,
      end: widget.day,
      bucketMins: 15,
      mergeGapMins: c.prefs.stDayMergeMins,
      maxLanes: c.stMobileMaxLanes,
    );
    return list.isNotEmpty ? list.first : null;
  }

  _LaneTimeMapper _buildMapper(StDayView? dayView, {double? hourH, bool? fold}) {
    return _LaneTimeMapper.build(
      baseHourH: hourH ?? widget.hourHeight,
      foldAway: fold ?? widget.controller.prefs.stDayFoldAway,
      awayGaps: dayView?.awayGaps ?? const [],
    );
  }

  double _initialTargetScroll(StDayView? dayView, _LaneTimeMapper mapper) {
    final startMin = ((dayView?.firstActiveMin ?? 8 * 60) - 30)
        .clamp(0, 23 * 60)
        .toDouble();
    return math.max(0.0, mapper.yOf(startMin) - _LaneTimeMapper.topPad);
  }

  @override
  void initState() {
    super.initState();
    _lastFoldAway = widget.controller.prefs.stDayFoldAway;
    final dv = _queryDayView();
    final mapper = _buildMapper(dv);
    final initOffset = _initialTargetScroll(dv, mapper);
    _hasAutoScrolled = dv != null && dv.totalActiveMs > 0 && dv.lanes.isNotEmpty;
    _scrollCtrl = ScrollController(initialScrollOffset: initOffset);
  }

  @override
  void didUpdateWidget(covariant _StDayPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    final nextFold = widget.controller.prefs.stDayFoldAway;
    if (nextFold != _lastFoldAway) {
      final oldFold = _lastFoldAway;
      _lastFoldAway = nextFold;
      final dv = _queryDayView();
      if (_scrollCtrl.hasClients && dv != null && dv.lanes.isNotEmpty) {
        final oldMapper = _buildMapper(dv, fold: oldFold);
        final anchorMin = oldMapper.minOf(_scrollCtrl.offset + 28.0);
        final newMapper = _buildMapper(dv, fold: nextFold);
        final desired = math.max(0.0, newMapper.yOf(anchorMin) - 28.0);
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted || !_scrollCtrl.hasClients) return;
          final clamped = desired.clamp(
            0.0,
            _scrollCtrl.position.maxScrollExtent,
          );
          _scrollCtrl.jumpTo(clamped);
        });
      }
    }
  }

  @override
  void dispose() {
    _hudTimer?.cancel();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _flashZoomHud(double hourH) {
    _hudTimer?.cancel();
    final ratio = (hourH / 56.0).clamp(0.5, 2.2);
    final nextText = '${ratio.toStringAsFixed(1)}×';
    if (_zoomHudText != nextText) {
      setState(() => _zoomHudText = nextText);
    }
    _hudTimer = Timer(const Duration(milliseconds: 650), () {
      if (mounted && !_pinchActive) {
        setState(() => _zoomHudText = null);
      }
    });
  }

  void _syncScrollAfterZoom(double desiredOffset) {
    if (!_scrollCtrl.hasClients) return;
    _pendingAnchorScroll = desiredOffset;
    final pos = _scrollCtrl.position;
    if (desiredOffset <= pos.maxScrollExtent) {
      _scrollCtrl.jumpTo(desiredOffset.clamp(0.0, pos.maxScrollExtent));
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

  void _onPinchDown(PointerDownEvent e, _LaneTimeMapper mapper) {
    _pinchPointers[e.pointer] = e.localPosition;
    if (_pinchPointers.length == 2) {
      final pts = _pinchPointers.values.toList(growable: false);
      _pinchStartSpan = (pts[0] - pts[1]).distance;
      _pinchStartHourH = widget.hourHeight;
      _pinchFocalLocalY = (pts[0].dy + pts[1].dy) * 0.5;
      final curScroll = _scrollCtrl.hasClients ? _scrollCtrl.offset : 0.0;
      _pinchFocalMin = mapper.minOf(curScroll + _pinchFocalLocalY);
      if (!_pinchActive) {
        setState(() => _pinchActive = true);
      }
    }
  }

  void _onPinchMove(PointerMoveEvent e, StDayView dayView) {
    if (!_pinchPointers.containsKey(e.pointer)) return;
    _pinchPointers[e.pointer] = e.localPosition;
    if (!_pinchActive || _pinchPointers.length != 2) return;
    final pts = _pinchPointers.values.toList(growable: false);
    final span = (pts[0] - pts[1]).distance;
    if (_pinchStartSpan < 16.0) {
      if (span >= 16.0) {
        _pinchStartSpan = span;
      }
      return;
    }
    final nextH = (_pinchStartHourH * (span / _pinchStartSpan)).clamp(
      widget.minHourHeight,
      widget.maxHourHeight,
    );
    final focalLocalY = (pts[0].dy + pts[1].dy) * 0.5;
    final nextMapper = _buildMapper(dayView, hourH: nextH);
    final desiredScroll = math.max(0.0, nextMapper.yOf(_pinchFocalMin) - focalLocalY);
    widget.onHourHeightChanged(nextH);
    _syncScrollAfterZoom(desiredScroll);
    _flashZoomHud(nextH);
  }

  void _onPinchEnd(PointerEvent e) {
    _pinchPointers.remove(e.pointer);
    if (_pinchPointers.length < 2 && _pinchActive) {
      _pendingAnchorScroll = null;
      if (mounted) {
        setState(() => _pinchActive = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 22.0,
    );
    final dayView = _queryDayView();

    if (dayView == null || dayView.totalActiveMs <= 0) {
      return _buildEmptyDay(c, pal, txt, bottomPad);
    }

    if (dayView.lanes.isEmpty) {
      return _buildSummaryOnlyDay(dayView, pal, bottomPad);
    }

    final mapper = _buildMapper(dayView);
    if (!_hasAutoScrolled) {
      _hasAutoScrolled = true;
      final target = _initialTargetScroll(dayView, mapper);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_scrollCtrl.hasClients) return;
        _scrollCtrl.jumpTo(
          target.clamp(0.0, _scrollCtrl.position.maxScrollExtent),
        );
      });
    }

    final maxLanes = c.stMobileMaxLanes;
    final laneCount = dayView.lanes.length;
    final hasRest = dayView.threads.length > maxLanes && laneCount == maxLanes;
    final isToday = widget.day == dateOnly(c.today);
    final nowMins = c.nowMins;
    final peek = c.peekStItem;
    final cardRadius = c.prefs.cardRadius(7.0);
    final textScale = MediaQuery.textScalerOf(context).scale(1.0).clamp(1.0, 2.0);

    return Column(
      children: [
        // 顶部固定区：6pt 分类占比条 + 46pt 泳道列头
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 2, 12, 4),
          child: _StCategoryProportionBar(
            categories: dayView.categories,
            totalMs: dayView.totalActiveMs,
            height: 6.0,
            pal: pal,
          ),
        ),
        Container(
          height: 46.0,
          decoration: BoxDecoration(
            color: pal.bgWindow,
            border: Border(
              bottom: BorderSide(color: pal.gridLine, width: 0.7),
            ),
          ),
          child: Row(
            children: [
              SizedBox(
                width: _gutterW,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 4),
                  child: Center(
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        formatHoursCompact(dayView.totalActiveMs),
                        maxLines: 1,
                        softWrap: false,
                        style: TextStyle(
                          fontSize: 10.0,
                          fontWeight: FontWeight.w600,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              for (var col = 0; col < laneCount; col++)
                Expanded(
                  child: _buildLaneHeaderCell(
                    col: col,
                    dayView: dayView,
                    isOther: hasRest && col == laneCount - 1,
                    pal: pal,
                    txt: txt,
                  ),
                ),
              const SizedBox(width: _rightEdgePad),
            ],
          ),
        ),
        // 纵向滚动并行泳道画布（含双指捏合缩放 + 折叠离开胶囊）
        Expanded(
          child: Stack(
            children: [
              Listener(
                behavior: HitTestBehavior.translucent,
                onPointerDown: (e) => _onPinchDown(e, mapper),
                onPointerMove: (e) => _onPinchMove(e, dayView),
                onPointerUp: _onPinchEnd,
                onPointerCancel: _onPinchEnd,
                child: SingleChildScrollView(
                  controller: _scrollCtrl,
                  physics: _pinchActive
                      ? const NeverScrollableScrollPhysics()
                      : const BouncingScrollPhysics(
                          parent: AlwaysScrollableScrollPhysics(),
                        ),
                  padding: EdgeInsets.only(bottom: bottomPad),
                  child: LayoutBuilder(
                    builder: (context, constraints) {
                      final totalW = constraints.maxWidth;
                      final lanesW = math.max(
                        1.0,
                        totalW - _gutterW - _rightEdgePad,
                      );
                      final colW = lanesW / laneCount;

                      return SizedBox(
                        width: totalW,
                        height: mapper.totalHeight,
                        child: Stack(
                          clipBehavior: Clip.none,
                          children: [
                            // 1. 底层网格、时间刻度、今日红线与未来半透明遮罩（轻点空白画布收起 Peek）
                            Positioned.fill(
                              child: GestureDetector(
                                behavior: HitTestBehavior.opaque,
                                onTap: () {
                                  if (c.peekStItem != null) {
                                    HapticFeedback.selectionClick();
                                    c.closeStPeek();
                                  }
                                },
                                child: CustomPaint(
                                  painter: _StDayGridPainter(
                                    mapper: mapper,
                                    gutterW: _gutterW,
                                    rightPad: _rightEdgePad,
                                    laneCount: laneCount,
                                    isToday: isToday,
                                    nowMins: nowMins,
                                    pal: pal,
                                  ),
                                ),
                              ),
                            ),
                            // 2. 并行线程泳道卡片
                            for (var col = 0; col < laneCount; col++)
                              for (final blk in dayView.lanes[col])
                                _buildLaneCard(
                                  blk: blk,
                                  col: col,
                                  colW: colW,
                                  mapper: mapper,
                                  cardRadius: cardRadius,
                                  selected: _matchesLaneBlock(
                                    peek,
                                    widget.day,
                                    blk,
                                  ),
                                  textScale: textScale,
                                  pal: pal,
                                  c: c,
                                ),
                            // 3. 折叠离开虚线胶囊（横跨全部泳道，轻点切换折叠状态）
                            for (final band in mapper.bands)
                              Positioned(
                                left: _gutterW + 4.0,
                                right: _rightEdgePad + 2.0,
                                top: band.yTop + 2.0,
                                height: _LaneTimeMapper.awayBandH - 4.0,
                                child: _AwayGapCapsule(
                                  label: txt.stAwayLabel(
                                    (band.durationMs / 60000.0).round(),
                                  ),
                                  pal: pal,
                                  onTap: () {
                                    HapticFeedback.selectionClick();
                                    c.updatePrefs(
                                      c.prefs.copyWith(
                                        stDayFoldAway: !c.prefs.stDayFoldAway,
                                      ),
                                    );
                                  },
                                ),
                              ),
                          ],
                        ),
                      );
                    },
                  ),
                ),
              ),
              if (_zoomHudText != null)
                Positioned(
                  top: 10,
                  right: 12,
                  child: IgnorePointer(
                    child: _ZoomHudBadge(label: _zoomHudText!, pal: pal),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildLaneHeaderCell({
    required int col,
    required StDayView dayView,
    required bool isOther,
    required Day0Palette pal,
    required UiText txt,
  }) {
    final Color dotColor;
    final String label;
    final int durMs;

    if (!isOther && col < dayView.threads.length) {
      final t = dayView.threads[col];
      dotColor = _hexColor(stThreadAccentHex(t.colorIndex, pal.dark));
      label = t.name.trim().isNotEmpty ? t.name.trim() : txt.stOther;
      durMs = t.durationMs;
    } else {
      dotColor = pal.textMuted;
      label = txt.stOther;
      durMs = dayView.threads
          .skip(col)
          .fold<int>(0, (acc, t) => acc + t.durationMs);
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
      decoration: BoxDecoration(
        border: Border(
          left: BorderSide(
            color: pal.gridLine.withValues(alpha: 0.75),
            width: 0.6,
          ),
        ),
      ),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Flexible(
            child: Row(
              children: [
                Container(
                  width: 6,
                  height: 6,
                  decoration: BoxDecoration(
                    color: dotColor,
                    shape: BoxShape.circle,
                  ),
                ),
                const SizedBox(width: 4),
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.5,
                      height: 1.15,
                      fontWeight: FontWeight.w600,
                      color: pal.textPrimary,
                    ),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 2),
          Flexible(
            child: Padding(
              padding: const EdgeInsets.only(left: 10),
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerLeft,
                child: Text(
                  formatHoursCompact(durMs),
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 10.0,
                    height: 1.1,
                    fontWeight: FontWeight.w500,
                    color: pal.textMuted,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildLaneCard({
    required StLaneBlock blk,
    required int col,
    required double colW,
    required _LaneTimeMapper mapper,
    required double cardRadius,
    required bool selected,
    required double textScale,
    required Day0Palette pal,
    required Day0Controller c,
  }) {
    final yTop = mapper.yOf(blk.startMinF);
    final yBot = mapper.yOf(blk.endMinF);
    final cardH = math.max(yBot - yTop - 1.5, 12.0);
    final maxTop = math.max(0.0, mapper.totalHeight - cardH);
    final clampedTop = yTop.clamp(0.0, maxTop);
    final left = _gutterW + col * colW + 2.5;
    final width = math.max(colW - 5.0, 8.0);

    final accent = blk.isRest
        ? _hexColor(blk.categoryColor)
        : _hexColor(stThreadAccentHex(blk.colorIndex, pal.dark));
    final fill = accent.withValues(
      alpha: pal.dark ? (selected ? 0.34 : 0.22) : (selected ? 0.22 : 0.13),
    );
    final borderColor = selected
        ? accent
        : accent.withValues(alpha: pal.dark ? 0.34 : 0.24);
    final titleText = blk.title.trim().isNotEmpty
        ? blk.title.trim()
        : (blk.threadName.trim().isNotEmpty
              ? blk.threadName.trim()
              : blk.appName.trim());

    final innerH = math.max(0.0, cardH - 4.0);
    final twoLineThreshold = 34.0 * textScale + 4.0;

    Widget? content;
    if (cardH >= 36.0) {
      final canTwoLines = innerH >= twoLineThreshold;
      final durMaxH = math.min(13.5 * textScale, innerH * 0.42);
      content = Padding(
        padding: const EdgeInsets.fromLTRB(5.5, 2.0, 4.0, 2.0),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Flexible(
              child: Text(
                titleText,
                maxLines: canTwoLines ? 2 : 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 10.5,
                  height: 1.15,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
            ),
            const SizedBox(height: 1.5),
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: durMaxH),
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerLeft,
                child: Text(
                  formatHoursCompact(blk.activeMs),
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 9.5,
                    height: 1.1,
                    fontWeight: FontWeight.w500,
                    color: pal.textSecondary,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ),
          ],
        ),
      );
    } else if (cardH >= 20.0) {
      content = Padding(
        padding: const EdgeInsets.fromLTRB(5.5, 1.5, 4.0, 1.5),
        child: Align(
          alignment: Alignment.centerLeft,
          child: FittedBox(
            fit: BoxFit.scaleDown,
            alignment: Alignment.centerLeft,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: math.max(10.0, width - 12.0),
              ),
              child: Text(
                titleText,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 10.0,
                  height: 1.1,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
            ),
          ),
        ),
      );
    }

    return Positioned(
      left: left,
      top: clampedTop,
      width: width,
      height: cardH,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {
          HapticFeedback.selectionClick();
          c.openStPeek(
            StInspectorItem.fromLaneBlock(
              widget.day,
              blk,
              isDark: pal.dark,
            ),
          );
        },
        child: ClipRRect(
          borderRadius: BorderRadius.circular(cardRadius),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: fill,
              borderRadius: BorderRadius.circular(cardRadius),
              border: Border.all(
                color: borderColor,
                width: selected ? 1.5 : 0.65,
              ),
            ),
            child: Stack(
              children: [
                Positioned(
                  left: 0,
                  top: 0,
                  bottom: 0,
                  width: 2.5,
                  child: ColoredBox(color: accent),
                ),
                if (content != null)
                  Positioned.fill(
                    left: 2.5,
                    child: ClipRect(child: content),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildEmptyDay(
    Day0Controller c,
    Day0Palette pal,
    UiText txt,
    double bottomPad,
  ) {
    final latest = widget.meta.latestDetailDate ?? widget.meta.latestDate;
    return Padding(
      padding: EdgeInsets.fromLTRB(24, 0, 24, bottomPad),
      child: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.hourglass_empty_rounded,
              size: 28,
              color: pal.textMuted,
            ),
            const SizedBox(height: 10),
            Text(
              txt.stNoDataDay,
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: 14.5,
                fontWeight: FontWeight.w600,
                color: pal.textSecondary,
              ),
            ),
            if (latest != null) ...[
              const SizedBox(height: 14),
              GestureDetector(
                key: const ValueKey('st-jump-latest-btn'),
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  final today = dateOnly(c.today);
                  final target = dateOnly(latest);
                  c.selectDate(target.isAfter(today) ? today : target);
                },
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 15,
                    vertical: 8,
                  ),
                  decoration: BoxDecoration(
                    color: pal.bgPill,
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(color: pal.border, width: 0.8),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(
                        Icons.history_rounded,
                        size: 15,
                        color: pal.accent,
                      ),
                      const SizedBox(width: 5),
                      Flexible(
                        child: Text(
                          txt.stJumpLatest,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 13.0,
                            fontWeight: FontWeight.w600,
                            color: pal.accent,
                          ),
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
    );
  }

  /// 历史汇总日（有当日总时长与分类占比，但超出逐分钟明细保留窗）的极简分类总览。
  Widget _buildSummaryOnlyDay(
    StDayView dayView,
    Day0Palette pal,
    double bottomPad,
  ) {
    final cats = [
      for (final c in dayView.categories)
        if (c.durationMs > 0) c,
    ]..sort((a, b) => b.durationMs.compareTo(a.durationMs));

    return SingleChildScrollView(
      physics: const BouncingScrollPhysics(
        parent: AlwaysScrollableScrollPhysics(),
      ),
      padding: EdgeInsets.fromLTRB(16, 10, 16, bottomPad),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            formatDurationMs(dayView.totalActiveMs),
            style: TextStyle(
              fontSize: 22,
              fontWeight: FontWeight.w700,
              color: pal.textPrimary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          const SizedBox(height: 10),
          _StCategoryProportionBar(
            categories: cats,
            totalMs: dayView.totalActiveMs,
            height: 8.0,
            pal: pal,
          ),
          const SizedBox(height: 14),
          for (final cat in cats)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Row(
                children: [
                  Container(
                    width: 8,
                    height: 8,
                    decoration: BoxDecoration(
                      color: _hexColor(cat.colorHex),
                      shape: BoxShape.circle,
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      cat.name.isNotEmpty ? cat.name : cat.id,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    formatDurationMs(cat.durationMs),
                    style: TextStyle(
                      fontSize: 13.0,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _StDayGridPainter extends CustomPainter {
  final _LaneTimeMapper mapper;
  final double gutterW;
  final double rightPad;
  final int laneCount;
  final bool isToday;
  final int nowMins;
  final Day0Palette pal;

  const _StDayGridPainter({
    required this.mapper,
    required this.gutterW,
    required this.rightPad,
    required this.laneCount,
    required this.isToday,
    required this.nowMins,
    required this.pal,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= gutterW || size.height <= 0) return;
    final rightEdge = size.width - rightPad;
    final lanesW = rightEdge - gutterW;
    final colW = lanesW / math.max(laneCount, 1);

    final gridPaint = Paint()
      ..color = pal.gridLine
      ..strokeWidth = 0.7;
    final colPaint = Paint()
      ..color = pal.gridLine.withValues(alpha: 0.7)
      ..strokeWidth = 0.6;

    // 1. 纵向泳道细分隔线
    for (var i = 0; i <= laneCount; i++) {
      final x = gutterW + i * colW;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), colPaint);
    }

    // 2. 整点横线与左侧 44pt 时间刻度（自动跳过折叠离开段内刻度，杜绝重影碰撞）
    final tp = TextPainter(
      textDirection: TextDirection.ltr,
      textAlign: TextAlign.right,
    );
    final tickStyle = TextStyle(
      fontSize: 9.5,
      fontWeight: FontWeight.w500,
      color: pal.textMuted,
      fontFeatures: const [FontFeature.tabularFigures()],
    );

    for (var h = 0; h < 24; h++) {
      if (mapper.skipsHourTick(h)) continue;
      final y = mapper.yOf(h * 60.0);
      canvas.drawLine(Offset(gutterW, y), Offset(rightEdge, y), gridPaint);

      tp.text = TextSpan(
        text: '${h.toString().padLeft(2, '0')}:00',
        style: tickStyle,
      );
      tp.layout(maxWidth: gutterW - 6.0);
      tp.paint(canvas, Offset(gutterW - tp.width - 6.0, y - tp.height * 0.5));
    }
    tp.dispose();

    // 3. 今日未来时间柔和暗纱 + 当前时刻珊瑚红线
    if (isToday) {
      final nowY = mapper.yOf(nowMins.toDouble());
      if (nowY < size.height) {
        canvas.drawRect(
          Rect.fromLTRB(gutterW, nowY, rightEdge, size.height),
          Paint()
            ..color = pal.dark
                ? Colors.black.withValues(alpha: 0.22)
                : pal.bgPill.withValues(alpha: 0.42),
        );
      }
      final nowPaint = Paint()
        ..color = pal.nowRed
        ..strokeWidth = 1.4;
      canvas.drawLine(Offset(gutterW, nowY), Offset(rightEdge, nowY), nowPaint);
      canvas.drawCircle(
        Offset(gutterW, nowY),
        3.0,
        Paint()..color = pal.nowRed,
      );
    }
  }

  @override
  bool shouldRepaint(covariant _StDayGridPainter oldDelegate) {
    if (oldDelegate.mapper.effHourH != mapper.effHourH ||
        oldDelegate.mapper.foldActive != mapper.foldActive ||
        oldDelegate.mapper.totalHeight != mapper.totalHeight ||
        oldDelegate.mapper.bands.length != mapper.bands.length ||
        oldDelegate.laneCount != laneCount ||
        oldDelegate.isToday != isToday ||
        oldDelegate.nowMins != nowMins ||
        oldDelegate.pal.dark != pal.dark) {
      return true;
    }
    for (var i = 0; i < mapper.bands.length; i++) {
      final a = oldDelegate.mapper.bands[i];
      final b = mapper.bands[i];
      if (a.startMin != b.startMin || a.endMin != b.endMin) {
        return true;
      }
    }
    return false;
  }
}

class _AwayGapCapsule extends StatelessWidget {
  final String label;
  final Day0Palette pal;
  final VoidCallback onTap;

  const _AwayGapCapsule({
    required this.label,
    required this.pal,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: CustomPaint(
        painter: _DashedCapsulePainter(
          fillColor: pal.bgPill.withValues(alpha: pal.dark ? 0.72 : 0.86),
          strokeColor: pal.border,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: Center(
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    Icons.bedtime_outlined,
                    size: 12.5,
                    color: pal.textMuted,
                  ),
                  const SizedBox(width: 5),
                  Text(
                    label,
                    maxLines: 1,
                    softWrap: false,
                    style: TextStyle(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _DashedCapsulePainter extends CustomPainter {
  final Color fillColor;
  final Color strokeColor;

  const _DashedCapsulePainter({
    required this.fillColor,
    required this.strokeColor,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 2 || size.height <= 2) return;
    final rect = Rect.fromLTWH(0.5, 0.5, size.width - 1.0, size.height - 1.0);
    final rrect = RRect.fromRectAndRadius(
      rect,
      Radius.circular(size.height * 0.5),
    );
    canvas.drawRRect(rrect, Paint()..color = fillColor);

    final path = Path()..addRRect(rrect);
    final dashPaint = Paint()
      ..color = strokeColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.0;

    const dashLen = 4.5;
    const gapLen = 3.5;
    for (final metric in path.computeMetrics()) {
      var dist = 0.0;
      while (dist < metric.length) {
        final next = math.min(dist + dashLen, metric.length);
        canvas.drawPath(metric.extractPath(dist, next), dashPaint);
        dist = next + gapLen;
      }
    }
  }

  @override
  bool shouldRepaint(covariant _DashedCapsulePainter oldDelegate) =>
      oldDelegate.fillColor != fillColor ||
      oldDelegate.strokeColor != strokeColor;
}

class _ZoomHudBadge extends StatelessWidget {
  final String label;
  final Day0Palette pal;

  const _ZoomHudBadge({required this.label, required this.pal});

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
      decoration: BoxDecoration(
        color: pal.bgElevated.withValues(alpha: 0.92),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: pal.border, width: 0.8),
        boxShadow: [
          BoxShadow(
            color: Colors.black.withValues(alpha: pal.dark ? 0.30 : 0.08),
            blurRadius: 8,
            offset: const Offset(0, 2),
          ),
        ],
      ),
      child: Text(
        label,
        style: TextStyle(
          fontSize: 11.0,
          fontWeight: FontWeight.w600,
          color: pal.textPrimary,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    );
  }
}

// ───────────────────────── 粒度 2：周视图（7 列 Hindsight 分桶时间轴） ─────────────────────────

class _StWeekRangeView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final double hourHeight;
  final double minHourHeight;
  final double maxHourHeight;
  final ValueChanged<double> onHourHeightChanged;

  const _StWeekRangeView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.hourHeight,
    required this.minHourHeight,
    required this.maxHourHeight,
    required this.onHourHeightChanged,
  });

  @override
  State<_StWeekRangeView> createState() => _StWeekRangeViewState();
}

class _StWeekRangeViewState extends State<_StWeekRangeView> {
  static const int _baseIndex = 5200;
  late final DateTime _anchorWeekMonday;

  @override
  void initState() {
    super.initState();
    _anchorWeekMonday = _mondayOf(widget.controller.today);
  }

  DateTime _weekMondayForPage(int page) =>
      _addDays(_anchorWeekMonday, (page - _baseIndex) * 7);

  int _pageForDate(DateTime d) =>
      _baseIndex + (_dayDiff(_mondayOf(d), _anchorWeekMonday) ~/ 7);

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final today = dateOnly(c.today);
    final todayWeekPage = _pageForDate(today);
    final maxPage = math.max(0, todayWeekPage);
    final itemCount = maxPage + 1;
    final targetPage = _pageForDate(c.selectedDate).clamp(0, maxPage);

    return _StEdgeGuardedPager(
      pagerKey: const ValueKey('st-week-pager'),
      controller: c,
      initialPage: targetPage,
      targetPage: targetPage,
      itemCount: itemCount,
      onPageSettled: (page) {
        final weekMon = _weekMondayForPage(page);
        final offset = dateOnly(c.selectedDate).weekday - 1;
        var nextDate = _addDays(weekMon, offset);
        if (nextDate.isAfter(today)) {
          nextDate = today;
        }
        if (nextDate != dateOnly(c.selectedDate)) {
          c.selectDate(nextDate);
        }
      },
      itemBuilder: (context, page) {
        final weekMon = _weekMondayForPage(page);
        return _StWeekPage(
          key: ValueKey('st-week-page-${formatIsoDate(weekMon)}'),
          weekMonday: weekMon,
          controller: c,
          pal: widget.pal,
          txt: widget.txt,
          hourHeight: widget.hourHeight,
          minHourHeight: widget.minHourHeight,
          maxHourHeight: widget.maxHourHeight,
          onHourHeightChanged: widget.onHourHeightChanged,
        );
      },
    );
  }
}

class _StWeekPage extends StatefulWidget {
  final DateTime weekMonday;
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final double hourHeight;
  final double minHourHeight;
  final double maxHourHeight;
  final ValueChanged<double> onHourHeightChanged;

  const _StWeekPage({
    super.key,
    required this.weekMonday,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.hourHeight,
    required this.minHourHeight,
    required this.maxHourHeight,
    required this.onHourHeightChanged,
  });

  @override
  State<_StWeekPage> createState() => _StWeekPageState();
}

class _StWeekPageState extends State<_StWeekPage> {
  static const double _gutterW = 40.0;
  static const double _rightEdgePad = 4.0;
  static const double _topPad = 8.0;
  static const double _botPad = 10.0;

  late final ScrollController _scrollCtrl;

  // 双指纵向捏合缩放
  final Map<int, Offset> _pinchPointers = {};
  bool _pinchActive = false;
  double _pinchStartSpan = 0.0;
  double _pinchStartHourH = 48.0;
  double _pinchFocalMin = 8 * 60.0;
  double? _pendingAnchorScroll;
  String? _zoomHudText;
  Timer? _hudTimer;

  int get _effectiveBucket {
    final p = widget.controller.prefs;
    return p.stBucketAuto
        ? adaptiveStBucketMins(widget.hourHeight)
        : p.screenTimeBucketMins;
  }

  List<DateTime> get _weekDays => List<DateTime>.generate(
    7,
    (i) => _addDays(widget.weekMonday, i),
  );

  Map<String, StDayView> _queryWeekMap() {
    final days = _weekDays;
    final raw = widget.controller.stRangeDays(
      start: days.first,
      end: days.last,
      bucketMins: _effectiveBucket,
      mergeGapMins: 0,
      maxLanes: 4,
    );
    return {for (final d in raw) formatIsoDate(d.date): d};
  }

  @override
  void initState() {
    super.initState();
    final map = _queryWeekMap();
    int? earliestMin;
    for (final dv in map.values) {
      final fm = dv.firstActiveMin;
      if (fm != null && (earliestMin == null || fm < earliestMin)) {
        earliestMin = fm;
      }
    }
    final targetMin = ((earliestMin ?? 8 * 60) - 30).clamp(0, 23 * 60);
    final initOffset = (targetMin / 60.0) * widget.hourHeight;
    _scrollCtrl = ScrollController(initialScrollOffset: initOffset);
  }

  @override
  void dispose() {
    _hudTimer?.cancel();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _flashZoomHud(double hourH) {
    _hudTimer?.cancel();
    final bucket = widget.controller.prefs.stBucketAuto
        ? adaptiveStBucketMins(hourH)
        : widget.controller.prefs.screenTimeBucketMins;
    final nextText = '${bucket}m';
    if (_zoomHudText != nextText) {
      setState(() => _zoomHudText = nextText);
    }
    _hudTimer = Timer(const Duration(milliseconds: 650), () {
      if (mounted && !_pinchActive) {
        setState(() => _zoomHudText = null);
      }
    });
  }

  void _syncScrollAfterZoom(double desiredOffset) {
    if (!_scrollCtrl.hasClients) return;
    _pendingAnchorScroll = desiredOffset;
    final pos = _scrollCtrl.position;
    if (desiredOffset <= pos.maxScrollExtent) {
      _scrollCtrl.jumpTo(desiredOffset.clamp(0.0, pos.maxScrollExtent));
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

  void _onPinchDown(PointerDownEvent e) {
    _pinchPointers[e.pointer] = e.localPosition;
    if (_pinchPointers.length == 2) {
      final pts = _pinchPointers.values.toList(growable: false);
      _pinchStartSpan = (pts[0] - pts[1]).distance;
      _pinchStartHourH = widget.hourHeight;
      final focalLocalY = (pts[0].dy + pts[1].dy) * 0.5;
      final curScroll = _scrollCtrl.hasClients ? _scrollCtrl.offset : 0.0;
      _pinchFocalMin =
          (((curScroll + focalLocalY - _topPad) / widget.hourHeight) * 60.0)
              .clamp(0.0, 1440.0);
      if (!_pinchActive) {
        setState(() => _pinchActive = true);
      }
    }
  }

  void _onPinchMove(PointerMoveEvent e) {
    if (!_pinchPointers.containsKey(e.pointer)) return;
    _pinchPointers[e.pointer] = e.localPosition;
    if (!_pinchActive || _pinchPointers.length != 2) return;
    final pts = _pinchPointers.values.toList(growable: false);
    final span = (pts[0] - pts[1]).distance;
    if (_pinchStartSpan < 16.0) {
      if (span >= 16.0) {
        _pinchStartSpan = span;
      }
      return;
    }
    final nextH = (_pinchStartHourH * (span / _pinchStartSpan)).clamp(
      widget.minHourHeight,
      widget.maxHourHeight,
    );
    final focalLocalY = (pts[0].dy + pts[1].dy) * 0.5;
    final desired = math.max(
      0.0,
      _topPad + (_pinchFocalMin / 60.0) * nextH - focalLocalY,
    );
    widget.onHourHeightChanged(nextH);
    _syncScrollAfterZoom(desired);
    _flashZoomHud(nextH);
  }

  void _onPinchEnd(PointerEvent e) {
    _pinchPointers.remove(e.pointer);
    if (_pinchPointers.length < 2 && _pinchActive) {
      _pendingAnchorScroll = null;
      if (mounted) {
        setState(() => _pinchActive = false);
      }
    }
  }

  StBlock? _hitTestWeekBlock({
    required Offset localPos,
    required double totalWidth,
    required List<DateTime> days,
    required List<StDayView?> dayViews,
    required DateTime today,
  }) {
    final colsW = totalWidth - _gutterW - _rightEdgePad;
    if (colsW <= 0 || localPos.dx < _gutterW || localPos.dx > totalWidth - _rightEdgePad) {
      return null;
    }
    final colW = colsW / 7.0;
    final col = ((localPos.dx - _gutterW) / colW).floor().clamp(0, 6);
    if (days[col].isAfter(today)) return null;
    final dv = dayViews[col];
    if (dv == null || dv.blocks.isEmpty) return null;

    final tapY = localPos.dy;
    final tapMin = ((tapY - _topPad) / widget.hourHeight) * 60.0;

    // 1. 精确命中区间
    for (final b in dv.blocks) {
      if (tapMin >= b.startMin && tapMin <= b.endMin) {
        return b;
      }
    }

    // 2. 容差命中极薄时间块（±8pt）
    StBlock? nearest;
    var bestDist = 8.0;
    for (final b in dv.blocks) {
      final top = _topPad + (b.startMin / 60.0) * widget.hourHeight;
      final bot = _topPad + (b.endMin / 60.0) * widget.hourHeight;
      final dist = tapY < top ? top - tapY : (tapY > bot ? tapY - bot : 0.0);
      if (dist < bestDist) {
        bestDist = dist;
        nearest = b;
      }
    }
    return nearest;
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final today = dateOnly(c.today);
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 22.0,
    );

    final days = _weekDays;
    final map = _queryWeekMap();
    final dayViews = [for (final d in days) map[formatIsoDate(d)]];
    var weekTotalMs = 0;
    for (var i = 0; i < days.length; i++) {
      if (days[i].isAfter(today)) continue;
      weekTotalMs += dayViews[i]?.totalActiveMs ?? 0;
    }
    final canvasH = _topPad + 24.0 * widget.hourHeight + _botPad;
    final cardRadius = c.prefs.cardRadius(5.0);

    return Column(
      children: [
        // 顶部固定 7 列周头（点非未来日直接下钻日视图）
        Container(
          decoration: BoxDecoration(
            color: pal.bgWindow,
            border: Border(
              bottom: BorderSide(color: pal.gridLine, width: 0.7),
            ),
          ),
          child: Row(
            children: [
              SizedBox(
                width: _gutterW,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 3),
                  child: Center(
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        weekTotalMs > 0 ? formatHoursCompact(weekTotalMs) : '',
                        maxLines: 1,
                        softWrap: false,
                        style: TextStyle(
                          fontSize: 9.5,
                          fontWeight: FontWeight.w600,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              for (var i = 0; i < 7; i++)
                Expanded(
                  child: _buildWeekHeaderCol(
                    day: days[i],
                    today: today,
                    totalMs: dayViews[i]?.totalActiveMs ?? 0,
                    c: c,
                    pal: pal,
                  ),
                ),
              const SizedBox(width: _rightEdgePad),
            ],
          ),
        ),
        // 纵向滚动 7 列单 Painter 高性能画布（支持双指缩放与坐标命中点击）
        Expanded(
          child: Stack(
            children: [
              Listener(
                behavior: HitTestBehavior.translucent,
                onPointerDown: _onPinchDown,
                onPointerMove: _onPinchMove,
                onPointerUp: _onPinchEnd,
                onPointerCancel: _onPinchEnd,
                child: SingleChildScrollView(
                  controller: _scrollCtrl,
                  physics: _pinchActive
                      ? const NeverScrollableScrollPhysics()
                      : const BouncingScrollPhysics(
                          parent: AlwaysScrollableScrollPhysics(),
                        ),
                  padding: EdgeInsets.only(bottom: bottomPad),
                  child: LayoutBuilder(
                    builder: (context, constraints) {
                      final totalW = constraints.maxWidth;
                      return GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTapUp: (details) {
                          final hit = _hitTestWeekBlock(
                            localPos: details.localPosition,
                            totalWidth: totalW,
                            days: days,
                            dayViews: dayViews,
                            today: today,
                          );
                          if (hit != null) {
                            HapticFeedback.selectionClick();
                            c.openStPeek(StInspectorItem.fromBlock(hit));
                          } else if (c.peekStItem != null) {
                            HapticFeedback.selectionClick();
                            c.closeStPeek();
                          }
                        },
                        child: SizedBox(
                          width: totalW,
                          height: canvasH,
                          child: CustomPaint(
                            painter: _StWeekTimelinePainter(
                              days: days,
                              dayViews: dayViews,
                              today: today,
                              nowMins: c.nowMins,
                              hourHeight: widget.hourHeight,
                              gutterW: _gutterW,
                              rightPad: _rightEdgePad,
                              topPad: _topPad,
                              cardRadius: cardRadius,
                              peekItem: c.peekStItem,
                              pal: pal,
                            ),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
              if (_zoomHudText != null)
                Positioned(
                  top: 10,
                  right: 12,
                  child: IgnorePointer(
                    child: _ZoomHudBadge(label: _zoomHudText!, pal: pal),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildWeekHeaderCol({
    required DateTime day,
    required DateTime today,
    required int totalMs,
    required Day0Controller c,
    required Day0Palette pal,
  }) {
    final isToday = day == today;
    final isFuture = day.isAfter(today);
    final isWeekend = day.weekday >= 6;
    final hasData = !isFuture && totalMs > 0;

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: isFuture
          ? null
          : () {
              HapticFeedback.selectionClick();
              c.selectDate(day);
              c.setStRange(ScreenTimeRange.day);
            },
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 1, vertical: 5),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(
                weekdaySingle(day, c.prefs.lang),
                maxLines: 1,
                softWrap: false,
                style: TextStyle(
                  fontSize: 10.0,
                  height: 1.1,
                  fontWeight: FontWeight.w500,
                  color: isToday
                      ? pal.todayBadgeBg
                      : (isFuture || isWeekend)
                      ? pal.textMuted
                      : pal.textSecondary,
                ),
              ),
            ),
            const SizedBox(height: 2.5),
            SizedBox(
              width: 22,
              height: 22,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: isToday ? pal.todayBadgeBg : Colors.transparent,
                  shape: BoxShape.circle,
                ),
                child: Center(
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Text(
                      '${day.day}',
                      maxLines: 1,
                      softWrap: false,
                      style: TextStyle(
                        fontSize: 11.5,
                        height: 1.0,
                        fontWeight: isToday ? FontWeight.w700 : FontWeight.w600,
                        color: isToday
                            ? pal.todayBadgeFg
                            : isFuture
                            ? pal.textMuted.withValues(alpha: 0.65)
                            : pal.textPrimary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(height: 2),
            FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(
                hasData ? formatHoursCompact(totalMs) : '–',
                maxLines: 1,
                softWrap: false,
                style: TextStyle(
                  fontSize: 9.5,
                  height: 1.1,
                  fontWeight: hasData ? FontWeight.w600 : FontWeight.w400,
                  color: hasData
                      ? pal.textSecondary
                      : pal.textMuted.withValues(alpha: 0.55),
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _StWeekTimelinePainter extends CustomPainter {
  final List<DateTime> days;
  final List<StDayView?> dayViews;
  final DateTime today;
  final int nowMins;
  final double hourHeight;
  final double gutterW;
  final double rightPad;
  final double topPad;
  final double cardRadius;
  final StInspectorItem? peekItem;
  final Day0Palette pal;

  const _StWeekTimelinePainter({
    required this.days,
    required this.dayViews,
    required this.today,
    required this.nowMins,
    required this.hourHeight,
    required this.gutterW,
    required this.rightPad,
    required this.topPad,
    required this.cardRadius,
    required this.peekItem,
    required this.pal,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= gutterW || size.height <= 0) return;
    final rightEdge = size.width - rightPad;
    final colsW = rightEdge - gutterW;
    final colW = colsW / 7.0;

    // 1. 未来列与今日未来半透明暗纱
    final futurePaint = Paint()
      ..color = pal.dark
          ? Colors.black.withValues(alpha: 0.20)
          : pal.bgPill.withValues(alpha: 0.45);
    for (var i = 0; i < 7; i++) {
      final d = days[i];
      final x0 = gutterW + i * colW;
      if (d.isAfter(today)) {
        canvas.drawRect(
          Rect.fromLTWH(x0, 0, colW, size.height),
          futurePaint,
        );
      } else if (d == today) {
        final nowY = topPad + (nowMins / 60.0) * hourHeight;
        if (nowY < size.height) {
          canvas.drawRect(
            Rect.fromLTRB(x0, nowY, x0 + colW, size.height),
            futurePaint,
          );
        }
      }
    }

    // 2. 纵列细分隔线
    final colPaint = Paint()
      ..color = pal.gridLine.withValues(alpha: 0.72)
      ..strokeWidth = 0.6;
    for (var i = 0; i <= 7; i++) {
      final x = gutterW + i * colW;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), colPaint);
    }

    // 3. 整点横线与左侧 40pt 时刻数字
    final gridPaint = Paint()
      ..color = pal.gridLine
      ..strokeWidth = 0.65;
    final tp = TextPainter(
      textDirection: TextDirection.ltr,
      textAlign: TextAlign.right,
    );
    final tickStyle = TextStyle(
      fontSize: 9.0,
      fontWeight: FontWeight.w500,
      color: pal.textMuted,
      fontFeatures: const [FontFeature.tabularFigures()],
    );

    for (var h = 0; h < 24; h++) {
      final y = topPad + h * hourHeight;
      canvas.drawLine(Offset(gutterW, y), Offset(rightEdge, y), gridPaint);
      tp.text = TextSpan(
        text: '${h.toString().padLeft(2, '0')}:00',
        style: tickStyle,
      );
      tp.layout(maxWidth: gutterW - 5.0);
      tp.paint(canvas, Offset(gutterW - tp.width - 5.0, y - tp.height * 0.5));
    }

    // 4. 7 列 Hindsight 分桶色块（柔和底 + 2pt 左侧色条 + 选中高亮环 + 自适应标签）
    final blockTp = TextPainter(
      textDirection: TextDirection.ltr,
      maxLines: 1,
      ellipsis: '…',
    );
    final fillPaint = Paint()..style = PaintingStyle.fill;
    final barPaint = Paint()..style = PaintingStyle.fill;
    final ringPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5;

    for (var col = 0; col < 7; col++) {
      if (days[col].isAfter(today)) continue;
      final dv = dayViews[col];
      if (dv == null || dv.blocks.isEmpty) continue;
      final colX0 = gutterW + col * colW + 1.5;
      final pillW = math.max(colW - 3.0, 4.0);

      for (final b in dv.blocks) {
        final yTop = topPad + (b.startMin / 60.0) * hourHeight + 0.75;
        final yBot = topPad + (b.endMin / 60.0) * hourHeight - 0.75;
        final pillH = math.max(yBot - yTop, 4.0);
        final rect = Rect.fromLTWH(colX0, yTop, pillW, pillH);
        final rrect = RRect.fromRectAndRadius(
          rect,
          Radius.circular(cardRadius),
        );
        final domColor = _hexColor(b.dominantColor);
        final selected = _matchesWeekBlock(peekItem, b);

        fillPaint.color = domColor.withValues(
          alpha: pal.dark ? (selected ? 0.38 : 0.26) : (selected ? 0.26 : 0.16),
        );
        canvas.drawRRect(rrect, fillPaint);

        // 2pt 左侧实心色条（裁剪至圆角边界）
        canvas.save();
        canvas.clipRRect(rrect);
        barPaint.color = domColor;
        canvas.drawRect(Rect.fromLTWH(colX0, yTop, 2.0, pillH), barPaint);
        canvas.restore();

        if (selected) {
          ringPaint.color = domColor;
          canvas.drawRRect(rrect.deflate(0.6), ringPaint);
        }

        // 高度充足时绘制紧凑标题/时长
        final availTextW = pillW - 5.5;
        if (availTextW >= 18.0 && pillH >= 15.0) {
          if (pillH >= 28.0) {
            final label = b.suggestedTitle.trim().isNotEmpty
                ? b.suggestedTitle.trim()
                : b.dominantCatName;
            blockTp.text = TextSpan(
              text: label,
              style: TextStyle(
                fontSize: 8.5,
                height: 1.1,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
              ),
            );
            blockTp.layout(maxWidth: availTextW);
            blockTp.paint(canvas, Offset(colX0 + 4.0, yTop + 2.5));

            blockTp.text = TextSpan(
              text: formatHoursCompact(b.activeMs),
              style: TextStyle(
                fontSize: 8.0,
                height: 1.05,
                fontWeight: FontWeight.w500,
                color: pal.textSecondary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            );
            blockTp.layout(maxWidth: availTextW);
            if (yTop + 14.5 + blockTp.height <= yTop + pillH - 1.5) {
              blockTp.paint(canvas, Offset(colX0 + 4.0, yTop + 14.0));
            }
          } else {
            blockTp.text = TextSpan(
              text: formatHoursCompact(b.activeMs),
              style: TextStyle(
                fontSize: 8.0,
                height: 1.0,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            );
            blockTp.layout(maxWidth: availTextW);
            blockTp.paint(
              canvas,
              Offset(colX0 + 4.0, yTop + (pillH - blockTp.height) * 0.5),
            );
          }
        }
      }
    }
    blockTp.dispose();
    tp.dispose();

    // 5. 今日当前时刻珊瑚红线
    for (var i = 0; i < 7; i++) {
      if (days[i] != today) continue;
      final nowY = topPad + (nowMins / 60.0) * hourHeight;
      final x0 = gutterW + i * colW;
      canvas.drawLine(
        Offset(x0, nowY),
        Offset(x0 + colW, nowY),
        Paint()
          ..color = pal.nowRed
          ..strokeWidth = 1.5,
      );
      canvas.drawCircle(
        Offset(x0, nowY),
        2.8,
        Paint()..color = pal.nowRed,
      );
      break;
    }
  }

  @override
  bool shouldRepaint(covariant _StWeekTimelinePainter oldDelegate) {
    if (oldDelegate.hourHeight != hourHeight ||
        oldDelegate.nowMins != nowMins ||
        oldDelegate.today != today ||
        oldDelegate.cardRadius != cardRadius ||
        oldDelegate.peekItem != peekItem ||
        oldDelegate.pal.dark != pal.dark ||
        oldDelegate.dayViews.length != dayViews.length) {
      return true;
    }
    for (var i = 0; i < dayViews.length; i++) {
      if (!identical(oldDelegate.dayViews[i], dayViews[i])) {
        return true;
      }
    }
    return false;
  }
}

// ───────────────────────── 粒度 3：月视图（7 列全月分类热力网格） ─────────────────────────

class _StMonthRangeView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const _StMonthRangeView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<_StMonthRangeView> createState() => _StMonthRangeViewState();
}

class _StMonthRangeViewState extends State<_StMonthRangeView> {
  static const int _baseIndex = 1200;
  late final DateTime _anchorMonth;

  @override
  void initState() {
    super.initState();
    final t = widget.controller.today;
    _anchorMonth = DateTime(t.year, t.month, 1);
  }

  DateTime _monthForPage(int page) =>
      DateTime(_anchorMonth.year, _anchorMonth.month + (page - _baseIndex), 1);

  int _pageForMonth(DateTime d) =>
      _baseIndex + _monthDiff(_anchorMonth, DateTime(d.year, d.month, 1));

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final today = dateOnly(c.today);
    final todayMonthPage = _pageForMonth(today);
    final maxPage = math.max(0, todayMonthPage);
    final itemCount = maxPage + 1;
    final targetPage = _pageForMonth(c.selectedDate).clamp(0, maxPage);

    return _StEdgeGuardedPager(
      pagerKey: const ValueKey('st-month-pager'),
      controller: c,
      initialPage: targetPage,
      targetPage: targetPage,
      itemCount: itemCount,
      onPageSettled: (page) {
        final m = _monthForPage(page);
        final daysInMonth = DateTime(m.year, m.month + 1, 0).day;
        var next = DateTime(
          m.year,
          m.month,
          math.min(c.selectedDate.day, daysInMonth),
        );
        if (next.isAfter(today)) {
          next = today;
        }
        if (next != dateOnly(c.selectedDate)) {
          c.selectDate(next);
        }
      },
      itemBuilder: (context, page) {
        final monthFirst = _monthForPage(page);
        return _buildMonthPage(context, monthFirst, c, widget.pal);
      },
    );
  }

  Widget _buildMonthPage(
    BuildContext context,
    DateTime monthFirst,
    Day0Controller c,
    Day0Palette pal,
  ) {
    final today = dateOnly(c.today);
    final gridStart = _mondayOf(monthFirst);
    final gridDays = List<DateTime>.generate(
      42,
      (i) => _addDays(gridStart, i),
    );
    final summaries = c.stSummaries(start: gridDays.first, end: gridDays.last);
    final wkHeaders = c.prefs.lang == AppLang.zh
        ? const ['一', '二', '三', '四', '五', '六', '日']
        : const ['月', '火', '水', '木', '金', '土', '日'];
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final bottomClearance = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 12.0,
    );
    final cellRadius = c.prefs.cardRadius(8.0);

    return Column(
      children: [
        // 星期头
        Container(
          height: 24.0,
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
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        wkHeaders[i],
                        maxLines: 1,
                        softWrap: false,
                        style: TextStyle(
                          fontSize: 11.0,
                          fontWeight: FontWeight.w500,
                          color: i >= 5
                              ? pal.textMuted.withValues(alpha: 0.75)
                              : pal.textMuted,
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
        // 6×7 响应式全月热力格（自然贴合 Dock 上沿，永不溢出）
        Expanded(
          child: Padding(
            padding: EdgeInsets.fromLTRB(6, 5, 6, bottomClearance),
            child: Column(
              children: [
                for (var row = 0; row < 6; row++) ...[
                  if (row > 0) const SizedBox(height: 4),
                  Expanded(
                    child: Row(
                      children: [
                        for (var col = 0; col < 7; col++) ...[
                          if (col > 0) const SizedBox(width: 4),
                          Expanded(
                            child: _buildMonthCell(
                              day: gridDays[row * 7 + col],
                              month: monthFirst.month,
                              today: today,
                              summary:
                                  summaries[formatIsoDate(
                                    gridDays[row * 7 + col],
                                  )],
                              cellRadius: cellRadius,
                              c: c,
                              pal: pal,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildMonthCell({
    required DateTime day,
    required int month,
    required DateTime today,
    required StDaySummary? summary,
    required double cellRadius,
    required Day0Controller c,
    required Day0Palette pal,
  }) {
    final inMonth = day.month == month;
    final isToday = day == today;
    final isFuture = day.isAfter(today);
    final effectiveSummary = isFuture ? null : summary;
    final totalMs = effectiveSummary?.totalActiveMs ?? 0;
    final hasData = totalMs > 0;

    Color bgColor;
    if (hasData && effectiveSummary?.dominantColor != null) {
      final hours = (totalMs / 3600000.0).clamp(0.0, 10.0);
      final intensity = (hours / 10.0).clamp(0.0, 1.0);
      final alpha = pal.dark
          ? (0.11 + intensity * 0.24)
          : (0.06 + intensity * 0.18);
      bgColor = _hexColor(
        effectiveSummary!.dominantColor!,
      ).withValues(alpha: inMonth ? alpha : alpha * 0.45);
    } else if (isFuture) {
      bgColor = pal.bgChrome.withValues(alpha: pal.dark ? 0.40 : 0.65);
    } else if (!inMonth) {
      bgColor = Colors.transparent;
    } else {
      bgColor = pal.bgElevated;
    }

    final borderColor = isToday
        ? pal.todayBadgeBg.withValues(alpha: 0.78)
        : inMonth
        ? pal.gridLine
        : pal.gridLine.withValues(alpha: 0.45);

    final topCats = hasData
        ? (List<StCategoryShare>.from(
              effectiveSummary!.categories.where((s) => s.durationMs > 0),
            )..sort((a, b) => b.durationMs.compareTo(a.durationMs)))
        : const <StCategoryShare>[];

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: isFuture
          ? null
          : () {
              HapticFeedback.selectionClick();
              c.selectDate(day);
              c.setStRange(ScreenTimeRange.day);
            },
      child: Container(
        padding: const EdgeInsets.fromLTRB(3.5, 3, 3.5, 3.5),
        decoration: BoxDecoration(
          color: bgColor,
          borderRadius: BorderRadius.circular(cellRadius),
          border: Border.all(
            color: borderColor,
            width: isToday ? 1.15 : 0.65,
          ),
        ),
        child: Column(
          children: [
            // 顶部日号（今日高亮圆标，邻月/未来淡化）
            SizedBox(
              height: 17,
              child: Center(
                child: isToday
                    ? Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 5,
                          vertical: 1,
                        ),
                        decoration: BoxDecoration(
                          color: pal.todayBadgeBg,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: FittedBox(
                          fit: BoxFit.scaleDown,
                          child: Text(
                            '${day.day}',
                            maxLines: 1,
                            softWrap: false,
                            style: TextStyle(
                              fontSize: 10.0,
                              height: 1.0,
                              fontWeight: FontWeight.w700,
                              color: pal.todayBadgeFg,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                      )
                    : FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          '${day.day}',
                          maxLines: 1,
                          softWrap: false,
                          style: TextStyle(
                            fontSize: 10.5,
                            height: 1.0,
                            fontWeight: inMonth
                                ? FontWeight.w600
                                : FontWeight.w400,
                            color: isFuture
                                ? pal.textMuted.withValues(alpha: 0.45)
                                : inMonth
                                ? pal.textPrimary
                                : pal.textMuted.withValues(alpha: 0.65),
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
              ),
            ),
            // 中部等宽紧凑时长
            Expanded(
              child: Center(
                child: hasData
                    ? FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          formatHoursCompact(totalMs),
                          maxLines: 1,
                          softWrap: false,
                          style: TextStyle(
                            fontSize: 11.0,
                            height: 1.0,
                            fontWeight: FontWeight.w700,
                            color: inMonth
                                ? pal.textPrimary
                                : pal.textSecondary.withValues(alpha: 0.7),
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      )
                    : const SizedBox.shrink(),
              ),
            ),
            // 底部 6pt 分类占比条（最多 4 段）
            if (hasData)
              _StCategoryProportionBar(
                categories: topCats,
                totalMs: totalMs,
                height: 6.0,
                pal: pal,
                maxSegments: 4,
              )
            else
              const SizedBox(height: 6.0),
          ],
        ),
      ),
    );
  }
}

// ───────────────────────── 粒度 4：年视图（2×6 十二月热力卡） ─────────────────────────

class _StYearMonthData {
  final int year;
  final int month;
  final int leadingBlanks;
  final int daysInMonth;
  final int totalMs;
  final List<StCategoryShare> categories;
  final List<StDaySummary?> daySummaries;

  const _StYearMonthData({
    required this.year,
    required this.month,
    required this.leadingBlanks,
    required this.daysInMonth,
    required this.totalMs,
    required this.categories,
    required this.daySummaries,
  });
}

class _StYearRangeView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const _StYearRangeView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<_StYearRangeView> createState() => _StYearRangeViewState();
}

class _StYearRangeViewState extends State<_StYearRangeView> {
  static const int _baseIndex = 100;
  static const double _cellH = 17.5;
  static const double _cellGap = 2.5;
  static const double _gridH = 6.0 * _cellH + 5.0 * _cellGap;

  late final int _anchorYear;

  @override
  void initState() {
    super.initState();
    _anchorYear = widget.controller.today.year;
  }

  int _yearForPage(int page) => _anchorYear + (page - _baseIndex);

  int _pageForYear(int year) => _baseIndex + (year - _anchorYear);

  DateTime? _hitTestMonthDay(
    Offset localPos,
    double width,
    _StYearMonthData data,
  ) {
    if (width <= 0.0) return null;
    final lx = localPos.dx;
    final ly = localPos.dy;
    if (lx < 0.0 || ly < 0.0 || lx >= width || ly >= _gridH) return null;
    final cellW = (width - 6.0 * _cellGap) / 7.0;
    if (cellW <= 0.0) return null;
    final colStride = cellW + _cellGap;
    final col = (lx / colStride).floor();
    if (col < 0 || col >= 7 || lx - col * colStride > cellW) return null;
    final rowStride = _cellH + _cellGap;
    final row = (ly / rowStride).floor();
    if (row < 0 || row >= 6 || ly - row * rowStride > _cellH) return null;
    final slot = row * 7 + col;
    final dayIdx = slot - data.leadingBlanks;
    if (dayIdx < 0 || dayIdx >= data.daysInMonth) return null;
    return DateTime(data.year, data.month, dayIdx + 1);
  }

  List<_StYearMonthData> _buildYearMonths(
    int year,
    DateTime today,
    Map<String, StDaySummary> summaries,
  ) {
    final months = <_StYearMonthData>[];
    for (var m = 1; m <= 12; m++) {
      final first = DateTime(year, m, 1);
      final leadingBlanks = first.weekday - 1;
      final daysInMonth = DateTime(year, m + 1, 0).day;
      var monthTotalMs = 0;
      final catTotals = <String, ({String name, int colorHex, int ms})>{};
      final daySummaries = <StDaySummary?>[];

      for (var dNum = 1; dNum <= daysInMonth; dNum++) {
        final d = DateTime(year, m, dNum);
        if (d.isAfter(today)) {
          daySummaries.add(null);
          continue;
        }
        final s = summaries[formatIsoDate(d)];
        daySummaries.add(s);
        if (s != null && s.totalActiveMs > 0) {
          monthTotalMs += s.totalActiveMs;
          for (final c in s.categories) {
            if (c.durationMs <= 0) continue;
            final prev = catTotals[c.id];
            catTotals[c.id] = (
              name: prev?.name ?? c.name,
              colorHex: prev?.colorHex ?? c.colorHex,
              ms: (prev?.ms ?? 0) + c.durationMs,
            );
          }
        }
      }

      final sortedCats = [
        for (final entry in catTotals.entries)
          StCategoryShare(
            id: entry.key,
            name: entry.value.name,
            colorHex: entry.value.colorHex,
            durationMs: entry.value.ms,
          ),
      ]..sort((a, b) => b.durationMs.compareTo(a.durationMs));

      months.add(
        _StYearMonthData(
          year: year,
          month: m,
          leadingBlanks: leadingBlanks,
          daysInMonth: daysInMonth,
          totalMs: monthTotalMs,
          categories: sortedCats,
          daySummaries: daySummaries,
        ),
      );
    }
    return months;
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final today = dateOnly(c.today);
    final todayYearPage = _pageForYear(today.year);
    final maxPage = math.max(0, todayYearPage);
    final itemCount = maxPage + 1;
    final targetPage = _pageForYear(c.selectedDate.year).clamp(0, maxPage);

    return _StEdgeGuardedPager(
      pagerKey: const ValueKey('st-year-pager'),
      controller: c,
      initialPage: targetPage,
      targetPage: targetPage,
      itemCount: itemCount,
      onPageSettled: (page) {
        final yr = _yearForPage(page);
        final sel = dateOnly(c.selectedDate);
        final daysInMonth = DateTime(yr, sel.month + 1, 0).day;
        var next = DateTime(yr, sel.month, math.min(sel.day, daysInMonth));
        if (next.isAfter(today)) {
          next = today;
        }
        if (next != sel) {
          c.selectDate(next);
        }
      },
      itemBuilder: (context, page) {
        final yr = _yearForPage(page);
        return _buildYearPage(context, yr, c, widget.pal);
      },
    );
  }

  Widget _buildYearPage(
    BuildContext context,
    int year,
    Day0Controller c,
    Day0Palette pal,
  ) {
    final today = dateOnly(c.today);
    final summaries = c.stSummaries(
      start: DateTime(year, 1, 1),
      end: DateTime(year, 12, 31),
    );
    final months = _buildYearMonths(year, today, summaries);
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 22.0,
    );

    return SingleChildScrollView(
      key: PageStorageKey('st-year-scroll-$year'),
      physics: const BouncingScrollPhysics(
        parent: AlwaysScrollableScrollPhysics(),
      ),
      padding: EdgeInsets.fromLTRB(12, 4, 12, bottomPad),
      child: Column(
        children: [
          for (var row = 0; row < 6; row++) ...[
            if (row > 0) const SizedBox(height: 10),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: _buildYearMonthCard(
                    data: months[row * 2],
                    today: today,
                    c: c,
                    pal: pal,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: _buildYearMonthCard(
                    data: months[row * 2 + 1],
                    today: today,
                    c: c,
                    pal: pal,
                  ),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildYearMonthCard({
    required _StYearMonthData data,
    required DateTime today,
    required Day0Controller c,
    required Day0Palette pal,
  }) {
    final isCurrentMonth =
        data.year == today.year && data.month == today.month;
    final isFutureMonth = DateTime(data.year, data.month, 1).isAfter(today);

    return Container(
      padding: const EdgeInsets.fromLTRB(9, 8, 9, 8),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: isCurrentMonth
              ? pal.todayBadgeBg.withValues(alpha: 0.48)
              : pal.gridLine,
          width: isCurrentMonth ? 1.1 : 0.8,
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          // 月份头：点击下钻该月视图
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: isFutureMonth
                ? null
                : () {
                    HapticFeedback.selectionClick();
                    c.selectDate(DateTime(data.year, data.month, 1));
                    c.setStRange(ScreenTimeRange.month);
                  },
            child: Padding(
              padding: const EdgeInsets.fromLTRB(2, 0, 2, 6),
              child: Row(
                children: [
                  Text(
                    '${data.month}月',
                    style: TextStyle(
                      fontSize: 13.0,
                      fontWeight: FontWeight.w700,
                      color: isCurrentMonth
                          ? pal.todayBadgeBg
                          : isFutureMonth
                          ? pal.textMuted
                          : pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerRight,
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: Alignment.centerRight,
                        child: Text(
                          data.totalMs > 0
                              ? formatHoursCompact(data.totalMs)
                              : '',
                          maxLines: 1,
                          softWrap: false,
                          style: TextStyle(
                            fontSize: 10.5,
                            fontWeight: FontWeight.w600,
                            color: pal.textMuted,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          // 6×7 热力日格（单 CustomPainter + 精确坐标命中直接下钻日视图）
          LayoutBuilder(
            builder: (context, constraints) {
              final w = constraints.maxWidth;
              return GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTapUp: (details) {
                  final hit = _hitTestMonthDay(details.localPosition, w, data);
                  if (hit != null && !hit.isAfter(today)) {
                    HapticFeedback.selectionClick();
                    c.selectDate(hit);
                    c.setStRange(ScreenTimeRange.day);
                  }
                },
                child: SizedBox(
                  width: w,
                  height: _gridH,
                  child: CustomPaint(
                    painter: _StYearMonthHeatmapPainter(
                      data: data,
                      today: today,
                      pal: pal,
                      cellH: _cellH,
                      gap: _cellGap,
                    ),
                  ),
                ),
              );
            },
          ),
          const SizedBox(height: 6),
          // 月度分类占比细条（3.5pt）
          _StCategoryProportionBar(
            categories: data.categories,
            totalMs: data.totalMs,
            height: 3.5,
            pal: pal,
            maxSegments: 5,
          ),
        ],
      ),
    );
  }
}

class _StYearMonthHeatmapPainter extends CustomPainter {
  final _StYearMonthData data;
  final DateTime today;
  final Day0Palette pal;
  final double cellH;
  final double gap;

  const _StYearMonthHeatmapPainter({
    required this.data,
    required this.today,
    required this.pal,
    required this.cellH,
    required this.gap,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0.0 || size.height <= 0.0) return;
    final cellW = (size.width - 6.0 * gap) / 7.0;
    if (cellW <= 0.0) return;
    final colStride = cellW + gap;
    final rowStride = cellH + gap;

    final fillPaint = Paint()..style = PaintingStyle.fill;
    final todayRingPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.15
      ..color = pal.todayBadgeBg;
    final emptyFill = pal.bgPill.withValues(alpha: pal.dark ? 0.55 : 0.72);
    final futureFill = pal.bgPill.withValues(alpha: pal.dark ? 0.25 : 0.36);

    final tp = TextPainter(
      textDirection: TextDirection.ltr,
      textAlign: TextAlign.center,
    );

    for (var dayIdx = 0; dayIdx < data.daysInMonth; dayIdx++) {
      final slot = data.leadingBlanks + dayIdx;
      if (slot >= 42) break;
      final r = slot ~/ 7;
      final c = slot % 7;
      final x0 = c * colStride;
      final y0 = r * rowStride;
      final rect = Rect.fromLTWH(x0, y0, cellW, cellH);
      final rrect = RRect.fromRectAndRadius(rect, const Radius.circular(3.5));

      final day = DateTime(data.year, data.month, dayIdx + 1);
      final isToday = day == today;
      final isFuture = day.isAfter(today);
      final summary = dayIdx < data.daySummaries.length
          ? data.daySummaries[dayIdx]
          : null;

      final Color fgColor;
      if (!isFuture &&
          summary != null &&
          summary.totalActiveMs > 0 &&
          summary.dominantColor != null) {
        final t = (summary.totalActiveMs / (10.0 * 3600000.0)).clamp(0.0, 1.0);
        final alpha = (0.26 + t * 0.66).clamp(0.26, 0.92);
        fillPaint.color = _hexColor(
          summary.dominantColor!,
        ).withValues(alpha: alpha);
        fgColor = _heatmapCellTextColor(
          summary.dominantColor!,
          alpha,
          pal.dark,
        );
      } else {
        fillPaint.color = isFuture ? futureFill : emptyFill;
        fgColor = isFuture
            ? pal.textMuted.withValues(alpha: 0.45)
            : pal.textMuted;
      }

      canvas.drawRRect(rrect, fillPaint);
      if (isToday) {
        canvas.drawRRect(rrect.deflate(0.55), todayRingPaint);
      }

      tp.text = TextSpan(
        text: '${dayIdx + 1}',
        style: TextStyle(
          fontSize: 8.5,
          height: 1.0,
          fontWeight: isToday ? FontWeight.w700 : FontWeight.w500,
          color: fgColor,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      );
      tp.layout(minWidth: cellW, maxWidth: cellW);
      tp.paint(canvas, Offset(x0, y0 + (cellH - tp.height) * 0.5));
    }
    tp.dispose();
  }

  @override
  bool shouldRepaint(covariant _StYearMonthHeatmapPainter oldDelegate) =>
      oldDelegate.data != data ||
      oldDelegate.today != today ||
      oldDelegate.pal.dark != pal.dark;
}

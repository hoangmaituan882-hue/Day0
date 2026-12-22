import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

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

class _Day0TimelineViewState extends State<Day0TimelineView> {
  static const double _gutterW = 46.0;

  late final ScrollController _scrollCtrl;
  double _pinchStartHourH = 62.0;
  double _pinchFocalHour = 9.0;
  int _pinchStartDays = 1;
  bool _pinchWasClustered = false;
  String? _zoomHudText;
  Timer? _hudTimer;
  double _lastScrollOffset = 0.0;
  double _horizDragAccum = 0.0;
  double _vertDragAccum = 0.0;

  @override
  void initState() {
    super.initState();
    final initOffset = (widget.controller.timelineHourHeight * 6.5).clamp(
      0.0,
      1400.0,
    );
    _scrollCtrl = ScrollController(initialScrollOffset: initOffset);
  }

  @override
  void dispose() {
    _hudTimer?.cancel();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _flashZoomHud(String text) {
    _hudTimer?.cancel();
    setState(() => _zoomHudText = text);
    _hudTimer = Timer(const Duration(milliseconds: 900), () {
      if (mounted) setState(() => _zoomHudText = null);
    });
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

  void _onScaleStart(ScaleStartDetails details) {
    _pinchStartHourH = widget.controller.timelineHourHeight;
    final scrollOff = _scrollCtrl.hasClients ? _scrollCtrl.offset : 0.0;
    _pinchFocalHour =
        ((scrollOff + details.localFocalPoint.dy) / _pinchStartHourH).clamp(
          0.0,
          24.0,
        );
    _pinchStartDays = widget.controller.timelineDays;
    _pinchWasClustered = _pinchStartHourH <= 31.0;
    _horizDragAccum = 0.0;
    _vertDragAccum = 0.0;
  }

  void _onScaleUpdate(ScaleUpdateDetails details) {
    final c = widget.controller;
    if (details.pointerCount >= 2) {
      final vDelta = (details.verticalScale - 1.0).abs();
      final hDelta = (details.horizontalScale - 1.0).abs();

      if (hDelta > vDelta * 1.15 && hDelta > 0.06) {
        // 横向双指捏合：连续变天数 1 -> 2 -> 3 -> 4 -> 5 -> 6 -> 7
        // 向内捏（scale < 1）显示更多天，向外张开（scale > 1）聚焦更少天
        final rawDays = (_pinchStartDays / details.horizontalScale).round();
        final nextDays = rawDays.clamp(1, 7);
        if (nextDays != c.timelineDays) {
          HapticFeedback.selectionClick();
          c.setTimelineZoom(days: nextDays);
          _flashZoomHud(widget.txt.daysBadge(nextDays));
        }
      } else if (vDelta > 0.04) {
        // 纵向双指捏合：以两指焦点时刻为锚点实时缩放每小时高度，跨过 31px 触发动态聚簇微震
        final nextH = (_pinchStartHourH * details.verticalScale).clamp(
          24.0,
          108.0,
        );
        final nowClustered = nextH <= 31.0;
        if (nowClustered != _pinchWasClustered) {
          _pinchWasClustered = nowClustered;
          HapticFeedback.lightImpact();
        }
        c.setTimelineZoom(hourHeight: nextH);
        if (_scrollCtrl.hasClients) {
          final maxScroll = _scrollCtrl.position.maxScrollExtent;
          final anchored =
              (_pinchFocalHour * nextH - details.localFocalPoint.dy).clamp(
                0.0,
                maxScroll,
              );
          _scrollCtrl.jumpTo(anchored);
        }
      }
    } else if (details.pointerCount == 1) {
      _horizDragAccum += details.focalPointDelta.dx;
      _vertDragAccum += details.focalPointDelta.dy.abs();
    }
  }

  void _onScaleEnd(ScaleEndDetails details) {
    final c = widget.controller;
    if (_horizDragAccum.abs() > 64.0 &&
        _horizDragAccum.abs() > _vertDragAccum * 1.35) {
      _shiftDays(_horizDragAccum < 0 ? 1 : -1);
    }
    _horizDragAccum = 0.0;
    _vertDragAccum = 0.0;
    c.setTimelineZoom(
      days: c.timelineDays,
      hourHeight: c.timelineHourHeight,
      persist: true,
    );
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
    final hourH = c.timelineHourHeight;
    final picking = c.nlPicking;

    return LayoutBuilder(
      builder: (context, constraints) {
        final gridW = (constraints.maxWidth - _gutterW).clamp(120.0, 2000.0);
        final colW = gridW / days.length;
        final layout = c.layoutAdaptive(
          days: days,
          hourHeight: hourH,
          colWidth: colW,
        );
        final allDayH = layout.allDayLanes > 0
            ? layout.allDayLanes * 24.0 + 10.0
            : 0.0;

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
                // 3. 24 小时可缩放时间网格（双向双指捏合 + 滚动自动收起底栏）
                Expanded(
                  child: GestureDetector(
                    behavior: HitTestBehavior.translucent,
                    onScaleStart: _onScaleStart,
                    onScaleUpdate: _onScaleUpdate,
                    onScaleEnd: _onScaleEnd,
                    child: NotificationListener<ScrollNotification>(
                      onNotification: _onScrollNotification,
                      child: SingleChildScrollView(
                        controller: _scrollCtrl,
                        physics: const BouncingScrollPhysics(
                          parent: AlwaysScrollableScrollPhysics(),
                        ),
                        padding: const EdgeInsets.only(bottom: 120),
                        child: SizedBox(
                          height: hourH * 24.0,
                          child: Row(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              _buildTimeGutter(hourH, pal),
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
                                              colIdx: i,
                                              colW: colW,
                                              hourH: hourH,
                                              blocks: i < layout.columns.length
                                                  ? layout.columns[i]
                                                  : const [],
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
                          key: ValueKey('hud-$_zoomHudText'),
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
                          child: Text(
                            _zoomHudText!,
                            style: TextStyle(
                              fontSize: 11.5,
                              fontWeight: FontWeight.w600,
                              color: pal.bgWindow,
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

  Widget _buildTimeGutter(double hourH, Day0Palette pal) {
    final c = widget.controller;
    final nowTop = (c.nowMins / 60.0) * hourH;
    final showEveryOther = hourH < 32.0;

    return SizedBox(
      width: _gutterW,
      height: hourH * 24.0,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          for (var h = 1; h < 24; h++)
            if (!showEveryOther || h % 2 == 0)
              Positioned(
                top: h * hourH - 6.5,
                right: 6,
                child: Text(
                  '$h:00',
                  style: TextStyle(
                    fontSize: 10,
                    color: pal.textMuted,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
          // 鲜红当前时刻胶囊（复刻 `f_02` 的 `9:41` 胶囊）
          Positioned(
            top: (nowTop - 9.0).clamp(0.0, hourH * 24.0 - 18.0),
            left: 3,
            right: 3,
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
        ],
      ),
    );
  }

  Widget _buildDayColumn({
    required DateTime day,
    required int colIdx,
    required double colW,
    required double hourH,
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

    return GestureDetector(
      behavior: HitTestBehavior.translucent,
      onDoubleTapDown: picking
          ? null
          : (d) {
              final rawMin = (d.localPosition.dy / hourH) * 60.0;
              final start = ((rawMin / 15).round() * 15).clamp(0, 23 * 60);
              HapticFeedback.lightImpact();
              widget.onCreateAtSlot(day, start, (start + 60).clamp(15, 24 * 60));
            },
      onLongPressStart: picking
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
            // 24 条极细小时分隔线
            for (var h = 1; h < 24; h++)
              Positioned(
                top: h * hourH,
                left: 0,
                right: 0,
                child: Container(height: 0.65, color: pal.gridLine),
              ),
            // 真实日程块 / 双向缩放动态聚合灰卡
            for (final blk in blocks)
              _buildAdaptiveBlock(
                blk: blk,
                day: day,
                colW: colW,
                hourH: hourH,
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
    required double colW,
    required double hourH,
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
              // 点灰卡：若处于窄列直接聚焦到该日展开；若已是单日则弹开首位日程或拉大小时高度
              if (c.timelineDays > 1) {
                c.selectDate(day);
                c.setTimelineZoom(days: 1, hourHeight: 62.0, persist: true);
              } else if (c.timelineHourHeight <= 34.0) {
                c.setTimelineZoom(hourHeight: 62.0, persist: true);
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

    // 样式二：纯色块（无左侧色条、高饱和纯色 + 深墨字 + 仅显标题 + 自动线框图标）
    if (solid) {
      final autoIcon = inferEventIcon(ev.title);
      return Positioned(
        top: top,
        left: left,
        width: width,
        height: h,
        child: GestureDetector(
          onTap: () {
            HapticFeedback.selectionClick();
            c.openPeek(ev, day);
          },
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            padding: EdgeInsets.symmetric(
              horizontal: ultraNarrow ? 4 : 7.5,
              vertical: compact ? 2 : 5,
            ),
            decoration: BoxDecoration(
              color: cc.bg,
              borderRadius: BorderRadius.circular(7),
              border: isSelected
                  ? Border.all(
                      color: cc.title.withValues(alpha: 0.78),
                      width: 1.4,
                    )
                  : null,
            ),
            alignment: compact ? Alignment.centerLeft : Alignment.topLeft,
            child: Row(
              crossAxisAlignment: compact
                  ? CrossAxisAlignment.center
                  : CrossAxisAlignment.start,
              children: [
                if (autoIcon != null && !ultraNarrow)
                  Padding(
                    padding: EdgeInsets.only(right: 4.5, top: compact ? 0 : 1),
                    child: Icon(autoIcon, size: 12.5, color: cc.title),
                  ),
                Expanded(
                  child: Text(
                    ev.title,
                    maxLines: compact ? 1 : (h / 16).floor().clamp(1, 5),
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
              ],
            ),
          ),
        ),
      );
    }

    // 样式一：柔和 Calico（浅粉彩底 + 左侧内嵌圆角胶囊色条 + 右上角时长小标）
    return Positioned(
      top: top,
      left: left,
      width: width,
      height: h,
      child: GestureDetector(
        onTap: () {
          HapticFeedback.selectionClick();
          c.openPeek(ev, day);
        },
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          decoration: BoxDecoration(
            color: cc.bg,
            borderRadius: BorderRadius.circular(7),
            border: Border.all(
              color: isSelected ? cc.bar : cc.border.withValues(alpha: 0.55),
              width: isSelected ? 1.3 : 0.7,
            ),
          ),
          child: Row(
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
                            ev.title,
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
                                      borderRadius: BorderRadius.circular(999),
                                    ),
                                    child: Text(
                                      formatDurationShort(ev.durationMins),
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
                                ev.timeRangeLabel,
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

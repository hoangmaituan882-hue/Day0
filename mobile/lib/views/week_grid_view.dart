import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_palette.dart';
import 'widgets/event_card_visuals.dart';

/// 复刻 Calico 手机端「周格（Week Grid）」2×4 交互式 Bento 卡片视图：
/// 1. 7 张日卡 + 1 张迷你月历卡组成 2 列瀑布流 Bento 网格，左右滑整周翻页；
/// 2. 迷你月历支持点击/手指拖扫整行周胶囊实时切换周次，长按可 1:1 自由拖拽换位且日卡实时平滑避让；
/// 3. 轻点任意日卡放大为可左右滑切的整日聚焦卡片（今日进行中事件高亮实时进度条）；
/// 4. 长按任意日卡呼出毛玻璃上下文菜单（新建日程 / 单独调节小·中·大卡片尺寸并平滑重排）。
class Day0WeekGridView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(DateTime date) onCreateForDate;

  const Day0WeekGridView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onCreateForDate,
  });

  @override
  State<Day0WeekGridView> createState() => _Day0WeekGridViewState();
}

class _Day0WeekGridViewState extends State<Day0WeekGridView> {
  static const int _basePage = 5000;
  late final PageController _weekPager;
  late DateTime _anchorSunday;
  int _animToken = 0;
  int? _animTargetPage;

  // 轻点放大日卡（0..6 = 周日..周六），null 表示未展开
  int? _expandedDayIdx;
  PageController? _expandedPager;

  // 长按拖拽迷你月历卡的实时浮层状态（保持同一子树不卸载，确保 1:1 跟手不断触）
  bool _draggingMiniCal = false;
  Offset _dragOriginTopLeft = Offset.zero;
  Offset _dragDelta = Offset.zero;
  Size _dragCardSize = const Size(170, 142);

  // 当前周页 8 张卡片的最新布局矩形（供拖拽迷你月历做最近槽位命中）
  final List<Rect> _slotRects = [];

  @override
  void initState() {
    super.initState();
    _anchorSunday = _sundayOf(widget.controller.today);
    final initialWeekDelta = _weeksBetween(
      _anchorSunday,
      _sundayOf(widget.controller.selectedDate),
    );
    _weekPager = PageController(initialPage: _basePage + initialWeekDelta);
  }

  @override
  void didUpdateWidget(covariant Day0WeekGridView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final targetPage =
        _basePage +
        _weeksBetween(_anchorSunday, _sundayOf(widget.controller.selectedDate));
    if (!_weekPager.hasClients) return;
    if (_animTargetPage == targetPage) return;
    final livePage = _weekPager.page?.round() ?? _basePage;
    if (livePage == targetPage && _animTargetPage == null) return;
    final token = ++_animToken;
    _animTargetPage = targetPage;
    _weekPager
        .animateToPage(
          targetPage,
          duration: const Duration(milliseconds: 260),
          curve: Curves.easeOutCubic,
        )
        .whenComplete(() {
          if (_animToken == token) {
            _animTargetPage = null;
          }
        });
  }

  @override
  void dispose() {
    _weekPager.dispose();
    _expandedPager?.dispose();
    super.dispose();
  }

  static DateTime _addDays(DateTime d, int days) =>
      DateTime(d.year, d.month, d.day + days);

  static DateTime _sundayOf(DateTime d) {
    final clean = dateOnly(d);
    final offset = clean.weekday % 7; // 周日=0, 周一=1 .. 周六=6
    return _addDays(clean, -offset);
  }

  static int _weeksBetween(DateTime fromSun, DateTime toSun) {
    final a = DateTime.utc(fromSun.year, fromSun.month, fromSun.day);
    final b = DateTime.utc(toSun.year, toSun.month, toSun.day);
    return b.difference(a).inDays ~/ 7;
  }

  void _openExpandedDay(int dayIdx) {
    HapticFeedback.lightImpact();
    _expandedPager?.dispose();
    _expandedPager = PageController(
      initialPage: dayIdx.clamp(0, 6),
      viewportFraction: 0.90,
    );
    setState(() => _expandedDayIdx = dayIdx.clamp(0, 6));
  }

  void _closeExpandedDay() {
    if (_expandedDayIdx == null) return;
    HapticFeedback.selectionClick();
    setState(() => _expandedDayIdx = null);
  }

  Future<void> _openCardContextMenu(
    BuildContext context,
    DateTime day,
    int dayIdx,
  ) async {
    HapticFeedback.mediumImpact();
    final pal = widget.pal;
    final txt = widget.txt;
    final c = widget.controller;

    await showGeneralDialog<void>(
      context: context,
      barrierDismissible: true,
      barrierLabel: 'close',
      barrierColor: Colors.black.withValues(alpha: pal.dark ? 0.48 : 0.24),
      transitionDuration: const Duration(milliseconds: 210),
      transitionBuilder: (_, anim, _, child) {
        final curved = CurvedAnimation(
          parent: anim,
          curve: Curves.easeOutCubic,
        );
        return FadeTransition(
          opacity: curved,
          child: ScaleTransition(
            scale: Tween<double>(begin: 0.93, end: 1.0).animate(curved),
            child: child,
          ),
        );
      },
      pageBuilder: (dialogCtx, _, _) {
        var sizeExpanded = true;
        return StatefulBuilder(
          builder: (ctx, setDialogState) {
            final currentSize = c.weekCardSizeFor(dayIdx);
            final sizes = <(WeekCardSize, String)>[
              (WeekCardSize.small, txt.sizeSmall),
              (WeekCardSize.medium, txt.sizeMedium),
              (WeekCardSize.large, txt.sizeLarge),
            ];
            return Center(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 32),
                child: Material(
                  color: Colors.transparent,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      // 顶部高亮日卡迷你预览
                      SizedBox(
                        width: 210,
                        height: 112,
                        child: _buildDayCardContent(
                          day: day,
                          dayIdx: dayIdx,
                          size: WeekCardSize.small,
                          elevated: true,
                        ),
                      ),
                      const SizedBox(height: 12),
                      // 毛玻璃操作菜单
                      ClipRRect(
                        borderRadius: BorderRadius.circular(18),
                        child: BackdropFilter(
                          filter: ImageFilter.blur(sigmaX: 20, sigmaY: 20),
                          child: Container(
                            width: 236,
                            decoration: BoxDecoration(
                              color: pal.bgElevated.withValues(alpha: 0.92),
                              borderRadius: BorderRadius.circular(18),
                              border: Border.all(color: pal.border),
                              boxShadow: [
                                BoxShadow(
                                  color: Colors.black.withValues(
                                    alpha: pal.dark ? 0.45 : 0.16,
                                  ),
                                  blurRadius: 28,
                                  offset: const Offset(0, 10),
                                ),
                              ],
                            ),
                            child: Column(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                InkWell(
                                  onTap: () {
                                    HapticFeedback.lightImpact();
                                    Navigator.of(dialogCtx).pop();
                                    widget.onCreateForDate(day);
                                  },
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 16,
                                      vertical: 13,
                                    ),
                                    child: Row(
                                      children: [
                                        Icon(
                                          Icons.event_available_rounded,
                                          size: 18,
                                          color: pal.textPrimary,
                                        ),
                                        const SizedBox(width: 10),
                                        Text(
                                          txt.newEvent,
                                          style: TextStyle(
                                            fontSize: 14.5,
                                            fontWeight: FontWeight.w600,
                                            color: pal.textPrimary,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                                Divider(
                                  height: 1,
                                  thickness: 0.7,
                                  color: pal.border,
                                ),
                                InkWell(
                                  onTap: () {
                                    HapticFeedback.selectionClick();
                                    setDialogState(
                                      () => sizeExpanded = !sizeExpanded,
                                    );
                                  },
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 16,
                                      vertical: 12,
                                    ),
                                    child: Row(
                                      children: [
                                        Text(
                                          txt.sizeLabel,
                                          style: TextStyle(
                                            fontSize: 14.5,
                                            fontWeight: FontWeight.w600,
                                            color: pal.textPrimary,
                                          ),
                                        ),
                                        const Spacer(),
                                        Icon(
                                          sizeExpanded
                                              ? Icons.keyboard_arrow_down_rounded
                                              : Icons.chevron_right_rounded,
                                          size: 18,
                                          color: pal.textMuted,
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                                if (sizeExpanded) ...[
                                  Divider(
                                    height: 1,
                                    thickness: 0.5,
                                    color: pal.border.withValues(alpha: 0.6),
                                  ),
                                  for (final item in sizes)
                                    InkWell(
                                      onTap: () {
                                        HapticFeedback.selectionClick();
                                        c.setWeekCardSize(dayIdx, item.$1);
                                        Navigator.of(dialogCtx).pop();
                                      },
                                      child: Padding(
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: 16,
                                          vertical: 11,
                                        ),
                                        child: Row(
                                          children: [
                                            SizedBox(
                                              width: 22,
                                              child: currentSize == item.$1
                                                  ? Icon(
                                                      Icons.check_rounded,
                                                      size: 16,
                                                      color: pal.todayBadgeBg,
                                                    )
                                                  : null,
                                            ),
                                            Text(
                                              item.$2,
                                              style: TextStyle(
                                                fontSize: 14,
                                                fontWeight:
                                                    currentSize == item.$1
                                                    ? FontWeight.w700
                                                    : FontWeight.w500,
                                                color: pal.textPrimary,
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
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final activeSunday = _sundayOf(widget.controller.selectedDate);
    final activeDays = List.generate(
      7,
      (i) => _addDays(activeSunday, i),
    );

    final c = widget.controller;
    final shellHasOverlay =
        c.nlPicking || c.peekEvent != null || c.peekStItem != null;

    return PopScope(
      canPop: _expandedDayIdx == null || shellHasOverlay,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && !shellHasOverlay && _expandedDayIdx != null) {
          _closeExpandedDay();
        }
      },
      child: Container(
        color: pal.dark ? const Color(0xFF111216) : const Color(0xFFF6F7F9),
        child: Stack(
          children: [
            // 1. 整周水平滑动分页 Bento 网格
            PageView.builder(
              controller: _weekPager,
              physics: _draggingMiniCal
                  ? const NeverScrollableScrollPhysics()
                  : const BouncingScrollPhysics(),
              onPageChanged: (page) {
                if (_animTargetPage != null) return;
                final deltaWeeks = page - _basePage;
                final sun = _addDays(_anchorSunday, deltaWeeks * 7);
                HapticFeedback.selectionClick();
                widget.controller.selectDate(sun);
              },
              itemBuilder: (context, page) {
                final sun = _addDays(_anchorSunday, (page - _basePage) * 7);
                return _buildWeekBentoPage(context, sun);
              },
            ),
            // 2. 轻点某日放大后的左右滑切聚焦日卡浮层（保留底栏可见，复刻 `wg_expanded` / `wg_today_exp`）
            if (_expandedDayIdx != null && _expandedPager != null)
              _buildExpandedDayOverlay(context, activeDays),
          ],
        ),
      ),
    );
  }

  Widget _buildWeekBentoPage(BuildContext context, DateTime weekSunday) {
    final c = widget.controller;
    final days = List.generate(7, (i) => _addDays(weekSunday, i));
    final miniSlot = c.weekGridMiniCalSlot.clamp(0, 7);

    // 构造 8 项顺序列表：-1 表示迷你月历卡，0..6 表示周日..周六
    final order = <int>[0, 1, 2, 3, 4, 5, 6];
    order.insert(miniSlot, -1);

    return LayoutBuilder(
      builder: (context, constraints) {
        const padH = 10.0;
        const gap = 8.0;
        final cardW = ((constraints.maxWidth - padH * 2 - gap) / 2.0).clamp(
          110.0,
          420.0,
        );

        // 贪心双列 Bento 排布（每个日卡按自身 Small/Medium/Large 高度平滑流式排版）
        var leftY = 8.0;
        var rightY = 8.0;
        final itemRects = <int, Rect>{};
        final orderedRects = <Rect>[];

        for (final item in order) {
          final h = item == -1
              ? WeekCardSize.medium.height
              : c.weekCardSizeFor(item).height;
          final inLeft = leftY <= rightY;
          final x = inLeft ? padH : padH + cardW + gap;
          final y = inLeft ? leftY : rightY;
          final rect = Rect.fromLTWH(x, y, cardW, h);
          itemRects[item] = rect;
          orderedRects.add(rect);
          if (inLeft) {
            leftY += h + gap;
          } else {
            rightY += h + gap;
          }
        }

        // 记录当前活动周槽位矩形供迷你月历拖拽命中
        if (_sundayOf(c.selectedDate) == weekSunday) {
          _slotRects
            ..clear()
            ..addAll(orderedRects);
        }

        final contentH =
            (leftY > rightY ? leftY : rightY) +
            c.dockBottomClearance(
              bottomSafe: MediaQuery.paddingOf(context).bottom,
              extra: 28.0,
            );

        return SingleChildScrollView(
          physics: _draggingMiniCal
              ? const NeverScrollableScrollPhysics()
              : const BouncingScrollPhysics(
                  parent: AlwaysScrollableScrollPhysics(),
                ),
          child: SizedBox(
            height: contentH,
            width: constraints.maxWidth,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                // 7 张日卡
                for (var dayIdx = 0; dayIdx < 7; dayIdx++)
                  _buildPositionedDayCard(
                    context: context,
                    day: days[dayIdx],
                    dayIdx: dayIdx,
                    rect: itemRects[dayIdx]!,
                  ),
                // 迷你月历卡（始终保持同一 AnimatedPositioned 节点挂载在最顶层，确保长按拖拽不断触且 1:1 跟手）
                AnimatedPositioned(
                  key: const ValueKey('mini-cal-bento'),
                  duration: _draggingMiniCal
                      ? Duration.zero
                      : const Duration(milliseconds: 280),
                  curve: Curves.easeOutCubic,
                  left: _draggingMiniCal
                      ? (_dragOriginTopLeft.dx + _dragDelta.dx).clamp(
                          4.0,
                          constraints.maxWidth - _dragCardSize.width - 4.0,
                        )
                      : itemRects[-1]!.left,
                  top: _draggingMiniCal
                      ? (_dragOriginTopLeft.dy + _dragDelta.dy).clamp(
                          4.0,
                          contentH - _dragCardSize.height - 4.0,
                        )
                      : itemRects[-1]!.top,
                  width: _draggingMiniCal
                      ? _dragCardSize.width
                      : itemRects[-1]!.width,
                  height: _draggingMiniCal
                      ? _dragCardSize.height
                      : itemRects[-1]!.height,
                  child: AnimatedScale(
                    duration: const Duration(milliseconds: 180),
                    curve: Curves.easeOutCubic,
                    scale: _draggingMiniCal ? 1.04 : 1.0,
                    child: _buildMiniMonthCard(
                      weekSunday: weekSunday,
                      cardRect: itemRects[-1]!,
                      floating: _draggingMiniCal,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _buildPositionedDayCard({
    required BuildContext context,
    required DateTime day,
    required int dayIdx,
    required Rect rect,
  }) {
    final size = widget.controller.weekCardSizeFor(dayIdx);
    return AnimatedPositioned(
      key: ValueKey('wg-day-$dayIdx'),
      duration: const Duration(milliseconds: 280),
      curve: Curves.easeOutCubic,
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      child: GestureDetector(
        onTap: () => _openExpandedDay(dayIdx),
        onLongPress: () => _openCardContextMenu(context, day, dayIdx),
        child: _buildDayCardContent(
          day: day,
          dayIdx: dayIdx,
          size: size,
          elevated: false,
        ),
      ),
    );
  }

  Widget _buildDayCardContent({
    required DateTime day,
    required int dayIdx,
    required WeekCardSize size,
    required bool elevated,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final isToday = day == c.today;
    final events = c.eventsForDay(day, applyFocusMask: true);
    final maxVisible = size.maxVisibleEvents;
    final shown = events.take(maxVisible).toList();
    final overflow = events.length - shown.length;
    final dayIconKey = c.prefs.dayIconFor(day);
    final dayIcon = dayIconKey != null ? lookupDayIcon(dayIconKey) : null;

    return Container(
      padding: const EdgeInsets.fromLTRB(9, 8, 9, 8),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(
          color: isToday
              ? pal.todayBadgeBg.withValues(alpha: pal.dark ? 0.35 : 0.22)
              : pal.border.withValues(alpha: 0.7),
          width: isToday ? 1.0 : 0.7,
        ),
        boxShadow: [
          BoxShadow(
            color: Colors.black.withValues(
              alpha: elevated
                  ? (pal.dark ? 0.42 : 0.16)
                  : (pal.dark ? 0.22 : 0.035),
            ),
            blurRadius: elevated ? 22 : 8,
            offset: Offset(0, elevated ? 8 : 2),
          ),
        ],
      ),
      child: ClipRect(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // 卡片头部：星期左 + 可选日期图标，日号右（今日珊瑚橙方角标）
            Row(
              children: [
                Text(
                  weekdayShort(day, c.prefs.lang),
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w700,
                    color: isToday ? pal.todayBadgeBg : pal.textPrimary,
                  ),
                ),
                if (dayIcon != null) ...[
                  const SizedBox(width: 4),
                  Icon(
                    dayIcon,
                    size: 11.5,
                    color: isToday ? pal.todayBadgeBg : pal.textMuted,
                  ),
                ],
                const Spacer(),
                if (isToday)
                  Container(
                    width: 22,
                    height: 22,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: pal.todayBadgeBg,
                      borderRadius: BorderRadius.circular(6.5),
                    ),
                    child: Text(
                      '${day.day}',
                      style: TextStyle(
                        fontSize: 11.5,
                        fontWeight: FontWeight.w700,
                        color: pal.todayBadgeFg,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  )
                else
                  Text(
                    '${day.day}',
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textMuted,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 6),
            // 日程微列表（今日进行中事件采用高对比全宽实色胶囊，复刻 `wg_home.png`）
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (final ev in shown) ...[
                    _buildMiniEventRow(
                      ev,
                      isToday: isToday,
                      solid: c.prefs.cardStyle.isSolidFor(ev.solidAccent),
                    ),
                    const SizedBox(height: 3.5),
                  ],
                  if (overflow > 0)
                    Padding(
                      padding: const EdgeInsets.only(top: 1, left: 2),
                      child: Text(
                        '+$overflow',
                        style: TextStyle(
                          fontSize: 10,
                          fontWeight: FontWeight.w600,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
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
  }

  Widget _buildMiniEventRow(
    CalendarEvent ev, {
    required bool isToday,
    required bool solid,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final prefs = c.prefs;
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(ev.color);
    final isStriped = ev.striped;
    final ongoing =
        isToday &&
        !ev.allDay &&
        c.nowMins >= ev.startMin &&
        c.nowMins < ev.effectiveEndMin;

    if (ongoing) {
      final ongoingRadius = prefs.cardRadius(6.0);
      final pill = pal.liquidPillColors(
        ev.color,
        prefs.cardStyle,
        solidAccent: ev.solidAccent,
      );
      return ClipRRect(
        borderRadius: BorderRadius.circular(ongoingRadius),
        child: Stack(
          children: [
            Positioned.fill(child: ColoredBox(color: pill.bg)),
            if (isStriped)
              Positioned.fill(
                child: CustomPaint(
                  painter: DiagonalStripesPainter(
                    stripeColor: pill.fg.withValues(alpha: 0.16),
                  ),
                ),
              ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 3),
              child: Row(
                children: [
                  Container(
                    width: 2,
                    height: 10,
                    decoration: BoxDecoration(
                      color: pill.fg.withValues(alpha: 0.8),
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(999.0),
                      ),
                    ),
                  ),
                  const SizedBox(width: 4),
                  Expanded(
                    child: Text(
                      ev.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w700,
                        color: pill.fg,
                      ),
                    ),
                  ),
                  const SizedBox(width: 4),
                  Text(
                    formatMinutesPadded(ev.startMin),
                    style: TextStyle(
                      fontSize: 9.5,
                      fontWeight: FontWeight.w600,
                      color: pill.fg.withValues(alpha: 0.9),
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

    final icon = solid
        ? resolveEventIcon(ev)
        : (ev.icon != null && ev.icon!.isNotEmpty
            ? resolveEventIcon(ev)
            : null);
    final badgeBg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark)
        : cc.bg;
    final badgeFg = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: solid)
        : cc.title;

    final row = Row(
      children: [
        if (!solid)
          Container(
            width: 2.5,
            height: 12,
            decoration: BoxDecoration(
              color: cc.bar,
              borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
            ),
          )
        else
          Container(
            width: 13,
            height: 13,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: badgeBg,
              borderRadius: BorderRadius.circular(prefs.cardRadius(3.5)),
              border: isStriped
                  ? Border.all(
                      color: cc.bg.withValues(alpha: 0.55),
                      width: 0.7,
                    )
                  : null,
            ),
            child: icon != null
                ? Icon(icon, size: 8.5, color: badgeFg)
                : Container(
                    width: 4,
                    height: 4,
                    decoration: BoxDecoration(
                      color: badgeFg,
                      shape: BoxShape.circle,
                    ),
                  ),
          ),
        const SizedBox(width: 4.5),
        if (!solid && icon != null) ...[
          Icon(icon, size: 9.5, color: cc.bar),
          const SizedBox(width: 3),
        ],
        Expanded(
          child: Text(
            ev.title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 10.5,
              fontWeight: FontWeight.w500,
              color: pal.textPrimary,
              decoration: ev.completed ? TextDecoration.lineThrough : null,
            ),
          ),
        ),
        if (!ev.allDay) ...[
          const SizedBox(width: 4),
          Text(
            formatMinutesPadded(ev.startMin),
            style: TextStyle(
              fontSize: 9.5,
              color: pal.textMuted,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
      ],
    );

    if (!isStriped) return row;

    final pillRadius = prefs.cardRadius(4.5);
    final baseBg = stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark);
    return ClipRRect(
      borderRadius: BorderRadius.circular(pillRadius),
      child: Stack(
        children: [
          Positioned.fill(
            child: ColoredBox(
              color: baseBg.withValues(alpha: baseBg.a * 0.55),
            ),
          ),
          Positioned.fill(
            child: CustomPaint(
              painter: DiagonalStripesPainter(
                stripeColor: solid
                    ? cc.bg.withValues(alpha: 0.24)
                    : cc.bar.withValues(alpha: pal.dark ? 0.18 : 0.12),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 1),
            child: row,
          ),
        ],
      ),
    );
  }

  /// 交互式迷你月历 Bento 卡：
  /// - 轻点 / 纵横滑扫任意日期行 → 实时高亮周行胶囊并瞬间切到该周（复刻 `wg_scrub_week`）
  /// - 长按后 1:1 拖拽 → 在 2×4 Bento 网格中自由停靠任意槽位（复刻 `wg_drag_cal`）
  Widget _buildMiniMonthCard({
    required DateTime weekSunday,
    required Rect cardRect,
    required bool floating,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    // 取该周周三所在月份作为迷你月历显示月份
    final repDay = _addDays(weekSunday, 3);
    final monthFirst = DateTime(repDay.year, repDay.month, 1);
    final lead = monthFirst.weekday % 7; // 周日=0
    final gridStart = _addDays(monthFirst, -lead);
    final rows = List.generate(
      5,
      (r) => List.generate(7, (col) => _addDays(gridStart, r * 7 + col)),
    );
    // 若该月跨到第 6 行，自动扩成 6 行
    final lastShown = rows.last.last;
    final nextRowFirst = _addDays(lastShown, 1);
    if (nextRowFirst.month == repDay.month) {
      rows.add(
        List.generate(7, (col) => _addDays(nextRowFirst, col)),
      );
    }

    final wkLabels = c.prefs.lang == AppLang.zh
        ? const ['日', '一', '二', '三', '四', '五', '六']
        : const ['日', '月', '火', '水', '木', '金', '土'];

    void scrubAtLocalY(double localY, double totalH) {
      const headerH = 22.0;
      final bodyH = (totalH - headerH).clamp(40.0, 300.0);
      final rowIdx = (((localY - headerH) / bodyH) * rows.length).floor().clamp(
        0,
        rows.length - 1,
      );
      final targetSun = rows[rowIdx].first;
      if (_sundayOf(c.selectedDate) != targetSun) {
        HapticFeedback.selectionClick();
        c.selectDate(targetSun);
      }
    }

    return GestureDetector(
      // 轻点或滑扫周行：实时切换整周
      onTapUp: (d) => scrubAtLocalY(d.localPosition.dy, cardRect.height),
      onVerticalDragUpdate: (d) =>
          scrubAtLocalY(d.localPosition.dy, cardRect.height),
      // 长按提起：1:1 自由拖拽整张迷你月历卡在 Bento 网格换位（基于 offsetFromOrigin 零漂移）
      onLongPressStart: (_) {
        HapticFeedback.mediumImpact();
        setState(() {
          _draggingMiniCal = true;
          _dragCardSize = cardRect.size;
          _dragOriginTopLeft = cardRect.topLeft;
          _dragDelta = Offset.zero;
        });
      },
      onLongPressMoveUpdate: (d) {
        if (!_draggingMiniCal) return;
        final delta = d.offsetFromOrigin;
        final cardCenter = Offset(
          _dragOriginTopLeft.dx + delta.dx + _dragCardSize.width / 2,
          _dragOriginTopLeft.dy + delta.dy + _dragCardSize.height / 2,
        );
        setState(() => _dragDelta = delta);
        // 寻找最近的 Bento 槽位并实时驱动其余 7 张日卡重排
        if (_slotRects.isNotEmpty) {
          var bestIdx = c.weekGridMiniCalSlot;
          var bestDist = double.infinity;
          for (var i = 0; i < _slotRects.length; i++) {
            final dist = (_slotRects[i].center - cardCenter).distanceSquared;
            if (dist < bestDist) {
              bestDist = dist;
              bestIdx = i;
            }
          }
          if (bestIdx != c.weekGridMiniCalSlot) {
            HapticFeedback.selectionClick();
            c.setWeekGridMiniCalSlot(bestIdx);
          }
        }
      },
      onLongPressEnd: (_) {
        if (!_draggingMiniCal) return;
        HapticFeedback.lightImpact();
        setState(() {
          _draggingMiniCal = false;
          _dragDelta = Offset.zero;
        });
      },
      onLongPressCancel: () {
        if (_draggingMiniCal) {
          setState(() {
            _draggingMiniCal = false;
            _dragDelta = Offset.zero;
          });
        }
      },
      child: Container(
        padding: const EdgeInsets.fromLTRB(6, 7, 6, 6),
        decoration: BoxDecoration(
          color: floating
              ? pal.bgElevated.withValues(alpha: 0.94)
              : pal.bgElevated,
          borderRadius: BorderRadius.circular(16),
          border: Border.all(
            color: floating
                ? pal.todayBadgeBg.withValues(alpha: 0.45)
                : pal.border.withValues(alpha: 0.7),
            width: floating ? 1.2 : 0.7,
          ),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(
                alpha: floating
                    ? (pal.dark ? 0.48 : 0.18)
                    : (pal.dark ? 0.22 : 0.035),
              ),
              blurRadius: floating ? 24 : 8,
              offset: Offset(0, floating ? 10 : 2),
            ),
          ],
        ),
        child: Column(
          children: [
            // 星期首字母头
            Row(
              children: [
                for (var i = 0; i < 7; i++)
                  Expanded(
                    child: Center(
                      child: Text(
                        wkLabels[i],
                        style: TextStyle(
                          fontSize: 9,
                          fontWeight: i == c.today.weekday % 7
                              ? FontWeight.w800
                              : FontWeight.w500,
                          color: i == c.today.weekday % 7
                              ? pal.textPrimary
                              : pal.textMuted,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 3),
            // 日期行（当前激活周带整行圆角胶囊背景）
            Expanded(
              child: Column(
                children: [
                  for (final row in rows)
                    Expanded(
                      child: Container(
                        margin: const EdgeInsets.symmetric(vertical: 0.5),
                        decoration: BoxDecoration(
                          color: row.first == weekSunday
                              ? pal.bgPill
                              : Colors.transparent,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Row(
                          children: [
                            for (final d in row)
                              Expanded(
                                child: Center(
                                  child: d == c.today
                                      ? Container(
                                          width: 17,
                                          height: 17,
                                          alignment: Alignment.center,
                                          decoration: BoxDecoration(
                                            color: pal.todayBadgeBg,
                                            borderRadius: BorderRadius.circular(
                                              5,
                                            ),
                                          ),
                                          child: Text(
                                            '${d.day}',
                                            style: TextStyle(
                                              fontSize: 9.5,
                                              fontWeight: FontWeight.w700,
                                              color: pal.todayBadgeFg,
                                              fontFeatures: const [
                                                FontFeature.tabularFigures(),
                                              ],
                                            ),
                                          ),
                                        )
                                      : Text(
                                          '${d.day}',
                                          style: TextStyle(
                                            fontSize: 9.5,
                                            fontWeight:
                                                row.first == weekSunday
                                                ? FontWeight.w700
                                                : FontWeight.w500,
                                            color: d.month == repDay.month
                                                ? pal.textPrimary
                                                : pal.textMuted.withValues(
                                                    alpha: 0.4,
                                                  ),
                                            fontFeatures: const [
                                              FontFeature.tabularFigures(),
                                            ],
                                          ),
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
          ],
        ),
      ),
    );
  }

  /// 轻点任意日卡后展开的整日聚焦滑切卡片（复刻 `wg_expanded.png` & `wg_today_exp.png`）
  Widget _buildExpandedDayOverlay(BuildContext context, List<DateTime> days) {
    final pal = widget.pal;
    final txt = widget.txt;
    final c = widget.controller;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    return Positioned.fill(
      child: GestureDetector(
        onTap: _closeExpandedDay,
        child: Container(
          color: Colors.black.withValues(alpha: pal.dark ? 0.56 : 0.30),
          padding: EdgeInsets.only(
            top: 6,
            bottom: c.dockBottomClearance(
              bottomSafe: bottomSafe,
              extra: 14.0,
            ),
          ),
          child: PageView.builder(
            controller: _expandedPager,
            physics: const BouncingScrollPhysics(),
            itemCount: days.length,
            onPageChanged: (idx) {
              HapticFeedback.selectionClick();
              setState(() => _expandedDayIdx = idx);
              c.selectDate(days[idx]);
            },
            itemBuilder: (context, idx) {
              final day = days[idx];
              final isToday = day == c.today;
              final events = c.eventsForDay(day, applyFocusMask: true);
              final dayIconKey = c.prefs.dayIconFor(day);
              final dayIcon = dayIconKey != null
                  ? lookupDayIcon(dayIconKey)
                  : null;

              return Padding(
                padding: const EdgeInsets.symmetric(horizontal: 6),
                child: GestureDetector(
                  onTap: () {}, // 拦截点击避免穿透关闭
                  onVerticalDragEnd: (d) {
                    if ((d.primaryVelocity ?? 0) > 260) {
                      _closeExpandedDay();
                    }
                  },
                  child: Container(
                    padding: const EdgeInsets.fromLTRB(18, 14, 18, 14),
                    decoration: BoxDecoration(
                      color: pal.bgElevated,
                      borderRadius: BorderRadius.circular(26),
                      border: Border.all(color: pal.border),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(
                            alpha: pal.dark ? 0.48 : 0.16,
                          ),
                          blurRadius: 28,
                          offset: const Offset(0, 10),
                        ),
                      ],
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        // 顶部左 `×` / 右 `+`
                        Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            GestureDetector(
                              onTap: _closeExpandedDay,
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
                                  color: pal.textPrimary,
                                ),
                              ),
                            ),
                            GestureDetector(
                              onTap: () {
                                HapticFeedback.lightImpact();
                                _closeExpandedDay();
                                widget.onCreateForDate(day);
                              },
                              child: Container(
                                width: 34,
                                height: 34,
                                decoration: BoxDecoration(
                                  color: pal.bgPill,
                                  shape: BoxShape.circle,
                                ),
                                child: Icon(
                                  Icons.add_rounded,
                                  size: 20,
                                  color: pal.textPrimary,
                                ),
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 16),
                        // 星期大字 + 可选日期图标 + 右侧大日期/今日橙色圆角方标
                        Row(
                          children: [
                            Text(
                              weekdayShort(day, c.prefs.lang),
                              style: TextStyle(
                                fontSize: 25,
                                fontWeight: FontWeight.w800,
                                letterSpacing: -0.4,
                                color: pal.textPrimary,
                              ),
                            ),
                            if (dayIcon != null) ...[
                              const SizedBox(width: 8),
                              Icon(
                                dayIcon,
                                size: 17,
                                color: isToday
                                    ? pal.todayBadgeBg
                                    : pal.textMuted,
                              ),
                            ],
                            const Spacer(),
                            if (isToday)
                              Container(
                                width: 36,
                                height: 36,
                                alignment: Alignment.center,
                                decoration: BoxDecoration(
                                  color: pal.todayBadgeBg,
                                  borderRadius: BorderRadius.circular(10),
                                ),
                                child: Text(
                                  '${day.day}',
                                  style: TextStyle(
                                    fontSize: 19,
                                    fontWeight: FontWeight.w800,
                                    color: pal.todayBadgeFg,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                  ),
                                ),
                              )
                            else
                              Text(
                                '${day.day}',
                                style: TextStyle(
                                  fontSize: 25,
                                  fontWeight: FontWeight.w500,
                                  color: pal.textPrimary,
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                          ],
                        ),
                        const SizedBox(height: 16),
                        // 事件详情流
                        Expanded(
                          child: events.isEmpty
                              ? Center(
                                  child: Text(
                                    txt.noEvents,
                                    style: TextStyle(
                                      fontSize: 14,
                                      color: pal.textMuted,
                                    ),
                                  ),
                                )
                              : ListView.separated(
                                  physics: const BouncingScrollPhysics(),
                                  itemCount: events.length,
                                  separatorBuilder: (_, _) => Divider(
                                    height: 1,
                                    thickness: 0.6,
                                    color: pal.gridLine,
                                  ),
                                  itemBuilder: (_, eIdx) {
                                    final ev = events[eIdx];
                                    return _buildExpandedEventItem(
                                      ev,
                                      day: day,
                                      isToday: isToday,
                                      solid: c.prefs.cardStyle.isSolidFor(
                                        ev.solidAccent,
                                      ),
                                    );
                                  },
                                ),
                        ),
                        // 底部居中日程数量
                        Center(
                          child: Padding(
                            padding: const EdgeInsets.only(top: 6),
                            child: Text(
                              events.isEmpty
                                  ? txt.noEvents
                                  : txt.eventCount(events.length),
                              style: TextStyle(
                                fontSize: 12,
                                fontWeight: FontWeight.w500,
                                color: pal.textMuted,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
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
        ),
      ),
    );
  }

  Widget _buildExpandedEventItem(
    CalendarEvent ev, {
    required DateTime day,
    required bool isToday,
    required bool solid,
  }) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final prefs = c.prefs;
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(ev.color);
    final isStriped = ev.striped;
    final icon = solid
        ? resolveEventIcon(ev)
        : (ev.icon != null && ev.icon!.isNotEmpty
            ? resolveEventIcon(ev)
            : null);
    final ongoing =
        isToday &&
        !ev.allDay &&
        c.nowMins >= ev.startMin &&
        c.nowMins < ev.effectiveEndMin;

    if (ongoing) {
      final elapsed = (c.nowMins - ev.startMin).clamp(0, ev.durationMins);
      final ongoingRadius = prefs.cardRadius(13.0);
      final pill = pal.liquidPillColors(
        ev.color,
        prefs.cardStyle,
        solidAccent: ev.solidAccent,
      );
      return GestureDetector(
        onTap: () {
          HapticFeedback.selectionClick();
          _closeExpandedDay();
          c.openPeek(ev, day);
        },
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: 6),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(ongoingRadius),
            child: Stack(
              children: [
                Positioned.fill(child: ColoredBox(color: pill.bg)),
                if (isStriped)
                  Positioned.fill(
                    child: CustomPaint(
                      painter: DiagonalStripesPainter(
                        stripeColor: pill.fg.withValues(alpha: 0.16),
                      ),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 10),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Text(
                            '${txt.nowPrefix} ${formatMinutes(c.nowMins)}',
                            style: TextStyle(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: pill.fg.withValues(alpha: 0.88),
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                          const Spacer(),
                          Text(
                            txt.elapsedDuration(elapsed),
                            style: TextStyle(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: pill.fg.withValues(alpha: 0.88),
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 5),
                      Row(
                        children: [
                          Icon(
                            icon ?? Icons.chevron_right_rounded,
                            size: icon != null ? 15 : 18,
                            color: pill.fg.withValues(alpha: 0.92),
                          ),
                          const SizedBox(width: 4),
                          Expanded(
                            child: Text(
                              ev.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: 15,
                                fontWeight: FontWeight.w700,
                                color: pill.fg,
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          Text(
                            '${formatMinutesPadded(ev.startMin)} – ${formatMinutesPadded(ev.effectiveEndMin)}',
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.w600,
                              color: pill.fg.withValues(alpha: 0.92),
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    }

    final badgeBg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark)
        : cc.bg;
    final badgeFg = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: solid)
        : cc.title;

    final rowContent = Padding(
      padding: EdgeInsets.symmetric(
        horizontal: isStriped ? 8 : 0,
        vertical: isStriped ? 9 : 12,
      ),
      child: Row(
        children: [
          if (!solid)
            Container(
              width: 3.5,
              height: 22,
              decoration: BoxDecoration(
                color: cc.bar,
                borderRadius: BorderRadius.circular(prefs.cardRadius(999.0)),
              ),
            )
          else
            Container(
              width: 22,
              height: 22,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: badgeBg,
                borderRadius: BorderRadius.circular(prefs.cardRadius(6.0)),
                border: isStriped
                    ? Border.all(
                        color: cc.bg.withValues(alpha: 0.55),
                        width: 0.8,
                      )
                    : null,
              ),
              child: icon != null
                  ? Icon(icon, size: 12.5, color: badgeFg)
                  : Container(
                      width: 6,
                      height: 6,
                      decoration: BoxDecoration(
                        color: badgeFg,
                        shape: BoxShape.circle,
                      ),
                    ),
            ),
          const SizedBox(width: 10),
          if (!solid && icon != null) ...[
            Icon(icon, size: 14, color: cc.bar),
            const SizedBox(width: 5),
          ],
          Expanded(
            child: Text(
              ev.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 15,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
                decoration: ev.completed ? TextDecoration.lineThrough : null,
              ),
            ),
          ),
          if (ev.recurrence.isRecurring || ev.isRecurringException) ...[
            const SizedBox(width: 6),
            Icon(
              Icons.repeat_rounded,
              size: 13.5,
              color: pal.textMuted.withValues(
                alpha: ev.isRecurringException ? 0.42 : 0.88,
              ),
            ),
          ],
          const SizedBox(width: 10),
          if (ev.allDay)
            Text(
              txt.allDay,
              style: TextStyle(fontSize: 12, color: pal.textMuted),
            )
          else
            Text.rich(
              TextSpan(
                children: [
                  TextSpan(
                    text: formatMinutesPadded(ev.startMin),
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w700,
                      color: pal.textSecondary,
                    ),
                  ),
                  TextSpan(
                    text: ' – ${formatMinutesPadded(ev.effectiveEndMin)}',
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w400,
                      color: pal.textMuted,
                    ),
                  ),
                ],
              ),
              style: const TextStyle(
                fontFeatures: [FontFeature.tabularFigures()],
              ),
            ),
        ],
      ),
    );

    final baseBg = stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark);

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        _closeExpandedDay();
        c.openPeek(ev, day);
      },
      child: !isStriped
          ? rowContent
          : Container(
              margin: const EdgeInsets.symmetric(vertical: 4),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(prefs.cardRadius(9.0)),
                border: Border.all(
                  color: (solid ? cc.bg : cc.border).withValues(alpha: 0.45),
                  width: 0.8,
                ),
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(prefs.cardRadius(9.0)),
                child: Stack(
                  children: [
                    Positioned.fill(
                      child: ColoredBox(
                        color: baseBg.withValues(alpha: baseBg.a * 0.55),
                      ),
                    ),
                    Positioned.fill(
                      child: CustomPaint(
                        painter: DiagonalStripesPainter(
                          stripeColor: solid
                              ? cc.bg.withValues(alpha: 0.24)
                              : cc.bar.withValues(
                                  alpha: pal.dark ? 0.18 : 0.11,
                                ),
                        ),
                      ),
                    ),
                    rowContent,
                  ],
                ),
              ),
            ),
    );
  }
}

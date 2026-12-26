import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import 'widgets/event_card_visuals.dart';

/// 边缘返回护栏与多指锁定兼容的 1:1 跟手翻页物理（保证首帧同步拦截边缘滑动与双指手势）。
class _ListEdgeGuardedPagePhysics extends BouncingScrollPhysics {
  final bool Function() isLocked;

  const _ListEdgeGuardedPagePhysics({
    required this.isLocked,
    super.parent,
  });

  @override
  _ListEdgeGuardedPagePhysics applyTo(ScrollPhysics? ancestor) =>
      _ListEdgeGuardedPagePhysics(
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

/// 复刻 Calico 手机端「列表」无限留白议程流：
/// - 极简留白 + 事件间 `空闲 2h` 提示 + 今日 `已结束` 折叠 + 珊瑚红 `即将开始`
/// - 1:1 跟手水平整周分页（ISO 周一起始 ±7 天，时间对称），含 Android 13–15 边缘预测返回护栏
/// - 点击任意日程弹出底部非阻塞 Peek 详情条，列表仍可继续滑动点选其他日程
class Day0ListView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;

  const Day0ListView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherByDate = const {},
  });

  @override
  State<Day0ListView> createState() => _Day0ListViewState();
}

class _Day0ListViewState extends State<Day0ListView> {
  static const int _basePage = 10000;

  late final DateTime _anchorWeekMonday;
  late final PageController _pageCtrl;
  late final ScrollPhysics _activePagerPhysics;

  int _currentPage = _basePage;
  int _animToken = 0;
  int? _animTargetPage;
  bool _programmaticJump = false;
  bool _inSyncJump = false;
  bool _pendingSync = false;
  bool _syncScheduled = false;
  late DateTime _lastSyncedDate;

  // Android 13–15 边缘预测返回护栏 + 多指锁定追踪
  final Map<int, Offset> _activePointers = {};
  bool _pagerLocked = false;

  bool _showEndedToday = false;
  double _lastScroll = 0.0;

  static DateTime _mondayOf(DateTime d) {
    final clean = dateOnly(d);
    return DateTime(clean.year, clean.month, clean.day - (clean.weekday - 1));
  }

  static int _dayDiff(DateTime to, DateTime from) => DateTime.utc(
    to.year,
    to.month,
    to.day,
  ).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

  DateTime _weekMondayForPage(int page) => DateTime(
    _anchorWeekMonday.year,
    _anchorWeekMonday.month,
    _anchorWeekMonday.day + (page - _basePage) * 7,
  );

  int _pageForDate(DateTime d) =>
      _basePage + (_dayDiff(_mondayOf(d), _anchorWeekMonday) ~/ 7);

  bool _isPagerLocked() => _pagerLocked;

  @override
  void initState() {
    super.initState();
    final initial = dateOnly(widget.controller.selectedDate);
    _anchorWeekMonday = _mondayOf(initial);
    _lastSyncedDate = initial;
    _pageCtrl = PageController(initialPage: _basePage);
    _activePagerPhysics = _ListEdgeGuardedPagePhysics(isLocked: _isPagerLocked);
    widget.controller.addListener(_onControllerChanged);
  }

  @override
  void didUpdateWidget(covariant Day0ListView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerChanged);
      widget.controller.addListener(_onControllerChanged);
    }
    final sel = dateOnly(widget.controller.selectedDate);
    if (sel != _lastSyncedDate) {
      _scheduleSyncIfNeeded();
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerChanged);
    _pageCtrl.dispose();
    super.dispose();
  }

  void _onControllerChanged() {
    if (!mounted) return;
    setState(() {});
    final sel = dateOnly(widget.controller.selectedDate);
    if (sel != _lastSyncedDate) {
      _scheduleSyncIfNeeded();
    }
  }

  void _scheduleSyncIfNeeded() {
    if (_activePointers.isNotEmpty) {
      _pendingSync = true;
      return;
    }
    final sel = dateOnly(widget.controller.selectedDate);
    final targetPage = _pageForDate(sel);
    if (_animTargetPage == targetPage) {
      _lastSyncedDate = sel;
      _pendingSync = false;
      return;
    }
    if (_pageCtrl.hasClients) {
      final livePage = _pageCtrl.page?.round() ?? _currentPage;
      if (livePage == targetPage && _animTargetPage == null) {
        _currentPage = targetPage;
        _lastSyncedDate = sel;
        _pendingSync = false;
        return;
      }
    }
    if (_syncScheduled) return;
    _syncScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _syncScheduled = false;
      _syncPageToSelectedDate();
    });
  }

  void _syncPageToSelectedDate() {
    if (!mounted) return;
    if (!_pageCtrl.hasClients || _activePointers.isNotEmpty) {
      _pendingSync = true;
      return;
    }
    final sel = dateOnly(widget.controller.selectedDate);
    final targetPage = _pageForDate(sel);
    _pendingSync = false;
    if (_animTargetPage == targetPage) {
      _lastSyncedDate = sel;
      return;
    }
    final livePage = _pageCtrl.page?.round() ?? _currentPage;
    if (livePage == targetPage && _animTargetPage == null) {
      _currentPage = targetPage;
      _lastSyncedDate = sel;
      return;
    }
    final distance = (targetPage - livePage).abs();
    final reduce = day0ReduceMotion(context);
    final token = ++_animToken;
    _programmaticJump = true;
    _currentPage = targetPage;
    _lastSyncedDate = sel;
    if (distance <= 1 && !reduce) {
      _animTargetPage = targetPage;
      _pageCtrl
          .animateToPage(
            targetPage,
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
      _animTargetPage = targetPage;
      _inSyncJump = true;
      try {
        _pageCtrl.jumpToPage(targetPage);
      } finally {
        _inSyncJump = false;
      }
      if (_animToken == token) {
        _animTargetPage = null;
        _programmaticJump = false;
      }
    }
  }

  bool _handleWeekScrollEnd(ScrollEndNotification n) {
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
    final c = widget.controller;
    final sel = dateOnly(c.selectedDate);
    if (settledPage == _pageForDate(sel)) return false;
    final weekMonday = _weekMondayForPage(settledPage);
    final weekdayOffset = sel.weekday - 1;
    final nextDate = DateTime(
      weekMonday.year,
      weekMonday.month,
      weekMonday.day + weekdayOffset,
    );
    if (nextDate == sel) return false;
    _lastSyncedDate = nextDate;
    c.selectDate(nextDate);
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
    final pal = widget.pal;
    final txt = widget.txt;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final sysInsets = MediaQuery.systemGestureInsetsOf(context);
    final leftGuard = math.max(24.0, sysInsets.left);
    final rightGuard = math.max(24.0, sysInsets.right);
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 22.0,
    );

    final sel = dateOnly(c.selectedDate);
    if (sel != _lastSyncedDate) {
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
                  // 用户中途接管手势时立即取消程序化跳转标记，确保完全可中断
                  _programmaticJump = false;
                  _animTargetPage = null;
                  _animToken++;
                }
                return false;
              }
              if (n.metrics.axis == Axis.vertical) {
                if (n is ScrollStartNotification) {
                  _lastScroll = n.metrics.pixels;
                } else if (n is ScrollUpdateNotification) {
                  final dy = n.metrics.pixels - _lastScroll;
                  _lastScroll = n.metrics.pixels;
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
              onNotification: _handleWeekScrollEnd,
              child: PageView.builder(
                key: const ValueKey('list-week-pager'),
                controller: _pageCtrl,
                physics: _pagerLocked
                    ? const NeverScrollableScrollPhysics()
                    : _activePagerPhysics,
                onPageChanged: (page) {
                  _currentPage = page;
                  if (_programmaticJump) return;
                  final weekMonday = _weekMondayForPage(page);
                  final weekdayOffset = c.selectedDate.weekday - 1;
                  final nextDate = DateTime(
                    weekMonday.year,
                    weekMonday.month,
                    weekMonday.day + weekdayOffset,
                  );
                  if (nextDate == dateOnly(c.selectedDate)) return;
                  HapticFeedback.selectionClick();
                  _lastSyncedDate = nextDate;
                  c.selectDate(nextDate);
                },
                itemBuilder: (context, page) {
                  final weekMonday = _weekMondayForPage(page);
                  final days = List<DateTime>.generate(
                    7,
                    (i) => DateTime(
                      weekMonday.year,
                      weekMonday.month,
                      weekMonday.day + i,
                    ),
                  );
                  return ListView.builder(
                    key: PageStorageKey(
                      'list-week-${formatIsoDate(weekMonday)}',
                    ),
                    physics: const BouncingScrollPhysics(
                      parent: AlwaysScrollableScrollPhysics(),
                    ),
                    padding: EdgeInsets.fromLTRB(16, 8, 16, bottomPad),
                    itemCount: days.length,
                    itemBuilder: (context, index) {
                      final day = days[index];
                      return DayAgendaSection(
                        day: day,
                        controller: c,
                        pal: pal,
                        txt: txt,
                        weatherByDate: widget.weatherByDate,
                        showEndedToday: _showEndedToday,
                        onToggleEnded: () =>
                            setState(() => _showEndedToday = !_showEndedToday),
                      );
                    },
                  );
                },
              ),
            ),
          ),
        );
      },
    );
  }
}

/// 列表视图与分屏视图共用的单日极简 Calico 议程块。
class DayAgendaSection extends StatelessWidget {
  final DateTime day;
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Map<String, DailyWeather> weatherByDate;
  final bool showEndedToday;
  final VoidCallback onToggleEnded;
  final bool showDateHeader;

  const DayAgendaSection({
    super.key,
    required this.day,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherByDate = const {},
    required this.showEndedToday,
    required this.onToggleEnded,
    this.showDateHeader = true,
  });

  @override
  Widget build(BuildContext context) {
    final c = controller;
    final isToday = day == c.today;
    final dayEvents = c.eventsForDay(
      day,
      sortOrder: MonthSortOrder.time,
      applyFocusMask: true,
    );
    final allDay = dayEvents.where((e) => e.allDay).toList();
    final timed = dayEvents.where((e) => !e.allDay).toList();

    final ended = isToday
        ? timed.where((e) => e.effectiveEndMin <= c.nowMins).toList()
        : const <CalendarEvent>[];
    final active = isToday
        ? timed.where((e) => e.effectiveEndMin > c.nowMins).toList()
        : timed;
    final displayTimed = (isToday && showEndedToday) ? timed : active;
    final freeGaps = List<int>.filled(displayTimed.length, 0);
    var maxEndMin = -1;
    for (var i = 0; i < displayTimed.length; i++) {
      final ev = displayTimed[i];
      if (i > 0 && ev.startMin > maxEndMin) {
        freeGaps[i] = ev.startMin - maxEndMin;
      }
      if (ev.effectiveEndMin > maxEndMin) {
        maxEndMin = ev.effectiveEndMin;
      }
    }
    final upNextId = isToday && active.isNotEmpty ? active.first.id : null;
    final lunar = c.prefs.showLunar ? c.lunarLabel(day) : '';
    final dayIconKey = c.prefs.dayIconFor(day);
    final dayIcon = dayIconKey != null ? lookupDayIcon(dayIconKey) : null;
    DailyWeather? dayWeather;
    if (c.prefs.weatherEnabled) {
      final diff = DateTime.utc(day.year, day.month, day.day)
          .difference(DateTime.utc(c.today.year, c.today.month, c.today.day))
          .inDays;
      if (diff >= 0 && diff <= 6) {
        dayWeather = weatherByDate[formatIsoDate(day)];
      }
    }
    final weatherVis = dayWeather != null
        ? weatherIconAndColor(dayWeather.kind, pal.dark)
        : null;

    return Padding(
      padding: EdgeInsets.only(bottom: showDateHeader ? 20 : 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (showDateHeader)
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: Alignment.centerLeft,
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.center,
                          children: [
                            Text(
                              '${day.month.toString().padLeft(2, '0')}/${day.day.toString().padLeft(2, '0')}',
                              maxLines: 1,
                              softWrap: false,
                              style: TextStyle(
                                fontSize: 16,
                                fontWeight: FontWeight.w700,
                                color: isToday
                                    ? pal.todayBadgeBg
                                    : pal.textPrimary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                            const SizedBox(width: 8),
                            Text(
                              weekdayLong(day, c.prefs.lang),
                              maxLines: 1,
                              softWrap: false,
                              style: TextStyle(
                                fontSize: 12.5,
                                fontWeight: FontWeight.w500,
                                color: pal.textSecondary,
                              ),
                            ),
                            if (dayIcon != null) ...[
                              const SizedBox(width: 6),
                              Icon(
                                dayIcon,
                                size: 12.5,
                                color: isToday
                                    ? pal.todayBadgeBg
                                    : pal.textMuted,
                              ),
                            ],
                            if (isToday) ...[
                              const SizedBox(width: 8),
                              Container(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 7,
                                  vertical: 1.5,
                                ),
                                decoration: BoxDecoration(
                                  color: pal.todayBadgeBg.withValues(
                                    alpha: 0.14,
                                  ),
                                  borderRadius: BorderRadius.circular(999),
                                ),
                                child: Text(
                                  txt.today,
                                  maxLines: 1,
                                  softWrap: false,
                                  style: TextStyle(
                                    fontSize: 10.5,
                                    fontWeight: FontWeight.w600,
                                    color: pal.todayBadgeBg,
                                  ),
                                ),
                              ),
                            ],
                            if (lunar.isNotEmpty) ...[
                              const SizedBox(width: 8),
                              Text(
                                lunar,
                                maxLines: 1,
                                softWrap: false,
                                style: TextStyle(
                                  fontSize: 11,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
                          ],
                        ),
                      ),
                    ),
                  ),
                  if (dayWeather != null && weatherVis != null) ...[
                    const SizedBox(width: 8),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 120),
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: Alignment.centerRight,
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Icon(
                              weatherVis.icon,
                              size: 13.5,
                              color: weatherVis.color,
                            ),
                            const SizedBox(width: 3),
                            Text(
                              dayWeather.rangeTemp,
                              maxLines: 1,
                              softWrap: false,
                              style: TextStyle(
                                fontSize: 11.5,
                                fontWeight: FontWeight.w500,
                                color: pal.textSecondary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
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
          // 全天胶囊
          for (final ev in allDay) _buildAllDayRow(ev),
          // 今日已结束折叠行（标签 + 6px 间距 + 等宽数字计数徽章，严禁 `·` 拼接）
          if (isToday && ended.isNotEmpty)
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () {
                HapticFeedback.selectionClick();
                onToggleEnded();
              },
              child: Container(
                margin: const EdgeInsets.only(bottom: 8),
                padding: const EdgeInsets.symmetric(vertical: 8),
                decoration: BoxDecoration(
                  border: Border(
                    bottom: BorderSide(color: pal.gridLine, width: 0.7),
                  ),
                ),
                child: Row(
                  children: [
                    Icon(
                      Icons.history_rounded,
                      size: 16,
                      color: pal.textMuted,
                    ),
                    const SizedBox(width: 8),
                    Text(
                      txt.ended,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w500,
                        color: pal.textMuted,
                      ),
                    ),
                    const SizedBox(width: 6),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 6,
                        vertical: 1,
                      ),
                      decoration: BoxDecoration(
                        color: pal.bgPill,
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        '${ended.length}',
                        style: TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w600,
                          color: pal.textSecondary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                    const Spacer(),
                    Icon(
                      showEndedToday
                          ? Icons.keyboard_arrow_down_rounded
                          : Icons.chevron_right_rounded,
                      size: 17,
                      color: pal.textMuted,
                    ),
                  ],
                ),
              ),
            ),
          if (allDay.isEmpty && displayTimed.isEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 8),
              child: Text(
                txt.noEvents,
                style: TextStyle(fontSize: 12.5, color: pal.textMuted),
              ),
            ),
          // 定时事件 + 事件间极简空闲间隙
          for (var i = 0; i < displayTimed.length; i++) ...[
            if (freeGaps[i] >= 30)
              Padding(
                padding: const EdgeInsets.only(left: 58, top: 2, bottom: 8),
                child: Text(
                  txt.freeGap(freeGaps[i]),
                  style: TextStyle(
                    fontSize: 11,
                    color: pal.textMuted,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            _buildTimedRow(
              displayTimed[i],
              isUpNext: displayTimed[i].id == upNextId,
              isOngoing:
                  isToday &&
                  c.nowMins >= displayTimed[i].startMin &&
                  c.nowMins < displayTimed[i].effectiveEndMin,
              isEnded: isToday && displayTimed[i].effectiveEndMin <= c.nowMins,
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildAllDayRow(CalendarEvent ev) {
    final prefs = controller.prefs;
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(ev.color);
    final isStriped = ev.striped;
    final selected = controller.peekEvent?.id == ev.id;
    final radius = prefs.cardRadius(10.0);
    final bg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark)
        : cc.bg;
    final titleColor = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: solid)
        : cc.title;
    final metaColor = isStriped ? classicCc.meta : cc.meta;
    final icon = solid
        ? resolveEventIcon(ev)
        : (ev.icon != null && ev.icon!.isNotEmpty
            ? resolveEventIcon(ev)
            : null);

    return GestureDetector(
      onTap: () {
        HapticFeedback.selectionClick();
        controller.openPeek(ev, day);
      },
      child: Container(
        margin: const EdgeInsets.only(bottom: 6),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(radius),
          border: selected
              ? Border.all(
                  color: solid ? titleColor.withValues(alpha: 0.72) : cc.bar,
                  width: 1.4,
                )
              : (isStriped && solid
                  ? Border.all(
                      color: cc.bg.withValues(alpha: 0.52),
                      width: 0.9,
                    )
                  : null),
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
                          : cc.bar.withValues(alpha: pal.dark ? 0.22 : 0.14),
                    ),
                  ),
                ),
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 7,
                ),
                child: Row(
                  children: [
                    SizedBox(
                      width: 44,
                      child: Text(
                        txt.allDay,
                        style: TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w500,
                          color: metaColor,
                        ),
                      ),
                    ),
                    if (!solid) ...[
                      Container(
                        width: 3.5,
                        height: 14,
                        decoration: BoxDecoration(
                          color: cc.bar,
                          borderRadius: BorderRadius.circular(
                            prefs.cardRadius(999.0),
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                    if (icon != null) ...[
                      Icon(
                        icon,
                        size: 13,
                        color: solid ? titleColor : cc.bar,
                      ),
                      const SizedBox(width: 6),
                    ],
                    Expanded(
                      child: Text(
                        ev.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 13.5,
                          fontWeight: FontWeight.w600,
                          color: titleColor,
                        ),
                      ),
                    ),
                    if (ev.recurrence.isRecurring || ev.isRecurringException)
                      Padding(
                        padding: const EdgeInsets.only(left: 6),
                        child: Icon(
                          Icons.repeat_rounded,
                          size: 13,
                          color: metaColor.withValues(
                            alpha: ev.isRecurringException ? 0.42 : 0.85,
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
  }

  Widget _buildTimedRow(
    CalendarEvent ev, {
    required bool isUpNext,
    required bool isOngoing,
    required bool isEnded,
  }) {
    final prefs = controller.prefs;
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(ev.color);
    final isStriped = ev.striped;
    final selected = controller.peekEvent?.id == ev.id;
    final icon = solid
        ? resolveEventIcon(ev)
        : (ev.icon != null && ev.icon!.isNotEmpty
            ? resolveEventIcon(ev)
            : null);

    if (isOngoing) {
      final elapsed = (controller.nowMins - ev.startMin).clamp(
        0,
        ev.durationMins,
      );
      final ongoingRadius = prefs.cardRadius(13.0);
      final pill = pal.liquidPillColors(
        ev.color,
        prefs.cardStyle,
        solidAccent: ev.solidAccent,
      );
      return GestureDetector(
        onTap: () {
          HapticFeedback.selectionClick();
          controller.openPeek(ev, day);
        },
        child: Container(
          margin: const EdgeInsets.only(bottom: 8),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(ongoingRadius),
            border: selected
                ? Border.all(color: pal.textPrimary, width: 1.4)
                : null,
          ),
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
                  padding: const EdgeInsets.fromLTRB(12, 9, 12, 10),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Text(
                            '${txt.nowPrefix} ${formatMinutes(controller.nowMins)}',
                            style: TextStyle(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: pill.fg.withValues(alpha: 0.9),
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
                              color: pill.fg.withValues(alpha: 0.9),
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 4),
                      Row(
                        children: [
                          Icon(
                            icon ?? Icons.chevron_right_rounded,
                            size: icon != null ? 15 : 17,
                            color: pill.fg.withValues(alpha: 0.92),
                          ),
                          const SizedBox(width: 4),
                          Expanded(
                            child: Text(
                              ev.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: 14.5,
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

    final rowRadius = prefs.cardRadius(12.0);
    final iconRadius = prefs.cardRadius(6.0);
    final barRadius = prefs.cardRadius(999.0);
    final iconBg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark)
        : cc.bg;
    final iconFg = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: solid)
        : cc.title;

    final rowBody = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
      child: Opacity(
        opacity: isEnded ? 0.52 : 1.0,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            // 左侧起止时刻双行
            SizedBox(
              width: 46,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    formatMinutesPadded(ev.startMin),
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  Text(
                    formatMinutesPadded(ev.effectiveEndMin),
                    style: TextStyle(
                      fontSize: 11,
                      color: pal.textMuted,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 6),
            // 竖向色条（柔和模式）或迷你色块图标（色块模式）
            if (!solid)
              Container(
                width: 3.5,
                height: 32,
                decoration: BoxDecoration(
                  color: cc.bar,
                  borderRadius: BorderRadius.circular(barRadius),
                ),
              )
            else
              Container(
                width: 22,
                height: 22,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: iconBg,
                  borderRadius: BorderRadius.circular(iconRadius),
                  border: isStriped
                      ? Border.all(
                          color: cc.bg.withValues(alpha: 0.55),
                          width: 0.8,
                        )
                      : null,
                ),
                child: icon != null
                    ? Icon(icon, size: 12.5, color: iconFg)
                    : Container(
                        width: 6,
                        height: 6,
                        decoration: BoxDecoration(
                          color: iconFg,
                          shape: BoxShape.circle,
                        ),
                      ),
              ),
            const SizedBox(width: 10),
            // 标题与即将开始红标
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (isUpNext)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 3),
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 6,
                          vertical: 1,
                        ),
                        decoration: BoxDecoration(
                          color: pal.nowRed,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          txt.upNext,
                          style: const TextStyle(
                            fontSize: 9.5,
                            fontWeight: FontWeight.w700,
                            color: Colors.white,
                          ),
                        ),
                      ),
                    ),
                  Row(
                    children: [
                      if (!solid && icon != null) ...[
                        Icon(icon, size: 13.5, color: cc.bar),
                        const SizedBox(width: 5),
                      ],
                      Expanded(
                        child: Text(
                          ev.title,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 14.5,
                            fontWeight: FontWeight.w600,
                            color: pal.textPrimary,
                            decoration: ev.completed
                                ? TextDecoration.lineThrough
                                : null,
                          ),
                        ),
                      ),
                    ],
                  ),
                  if (ev.recurrence.isRecurring)
                    Padding(
                      padding: const EdgeInsets.only(top: 1.5),
                      child: Text(
                        ev.recurrenceSummary(prefs.lang),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w500,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                ],
              ),
            ),
            if (ev.effectivePrepMins > 0)
              Padding(
                padding: const EdgeInsets.only(left: 6),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(
                      prepKindIcon(ev.effectivePrepKind),
                      size: 12,
                      color: pal.textMuted,
                    ),
                    const SizedBox(width: 2.5),
                    Text(
                      formatDurationShort(ev.effectivePrepMins),
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textMuted,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ],
                ),
              ),
            if (ev.recurrence.isRecurring || ev.isRecurringException)
              Padding(
                padding: const EdgeInsets.only(left: 6),
                child: Icon(
                  Icons.repeat_rounded,
                  size: 14,
                  color: pal.textMuted.withValues(
                    alpha: ev.isRecurringException ? 0.42 : 1.0,
                  ),
                ),
              ),
          ],
        ),
      ),
    );

    final baseBg = stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark);

    return GestureDetector(
      onTap: () {
        HapticFeedback.selectionClick();
        controller.openPeek(ev, day);
      },
      child: Container(
        margin: const EdgeInsets.only(bottom: 6),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(rowRadius),
          border: isStriped
              ? Border.all(
                  color: (solid ? cc.bg : cc.border).withValues(alpha: 0.45),
                  width: 0.8,
                )
              : null,
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(rowRadius),
          child: Stack(
            children: [
              Positioned.fill(
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 160),
                  color: isStriped
                      ? baseBg.withValues(
                          alpha: baseBg.a * (selected ? 0.9 : 0.55),
                        )
                      : (selected ? pal.bgPill : Colors.transparent),
                ),
              ),
              if (isStriped)
                Positioned.fill(
                  child: CustomPaint(
                    painter: DiagonalStripesPainter(
                      stripeColor: solid
                          ? cc.bg.withValues(alpha: 0.22)
                          : cc.bar.withValues(alpha: pal.dark ? 0.18 : 0.11),
                    ),
                  ),
                ),
              rowBody,
            ],
          ),
        ),
      ),
    );
  }
}

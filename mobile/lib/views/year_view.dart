import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../sheets/day_marker_popover.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';

/// 12 个月全景年视图（2 列 × 6 行响应式月卡 + 单块轻量 `CustomPainter` 日格）：
/// - 支持左右滑动翻年与顶栏快捷前/后翻年；
/// - 每张月卡用 `_YearMonthCanvasPainter` 直接绘制连续跨天全天色带、日期数字与最多 3 颗光谱日程点；
/// - 点击月卡标题下钻月视图，点击具体日格按坐标命中并弹出单日速览底卡。
class Day0YearView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final int year;
  final Map<String, DailyWeather> weatherByDate;
  final ValueChanged<int> onYearChanged;
  final void Function(int year, int month) onSelectMonth;
  final void Function(DateTime day) onOpenDayInTimeline;
  final void Function(DateTime day) onCreateEvent;
  final void Function(CalendarEvent ev) onEditEvent;
  final void Function(CalendarEvent ev, DateTime occurrenceDate)?
  onEditOccurrence;

  const Day0YearView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.year,
    this.weatherByDate = const {},
    required this.onYearChanged,
    required this.onSelectMonth,
    required this.onOpenDayInTimeline,
    required this.onCreateEvent,
    required this.onEditEvent,
    this.onEditOccurrence,
  });

  @override
  State<Day0YearView> createState() => _Day0YearViewState();
}

class _Day0YearViewState extends State<Day0YearView> {
  static const int _basePage = 500;
  static const double _weekdayHeaderH = 14.0;
  static const double _weekdayGap = 2.0;
  static const double _cellH = 21.0;
  static const double _rowGap = 1.5;
  static const double _rowStride = _cellH + _rowGap;
  static const double _gridTopY = _weekdayHeaderH + _weekdayGap;
  static const double _gridH = 6.0 * _cellH + 5.0 * _rowGap;
  static const double _canvasTotalH = _gridTopY + _gridH;

  late final int _anchorYear;
  late final PageController _pageController;
  int _animToken = 0;
  int? _animTargetPage;

  @override
  void initState() {
    super.initState();
    _anchorYear = widget.year;
    _pageController = PageController(initialPage: _basePage);
  }

  @override
  void didUpdateWidget(covariant Day0YearView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final targetPage = _basePage + (widget.year - _anchorYear);
    if (_pageController.hasClients) {
      if (_animTargetPage == targetPage) return;
      final curPage = _pageController.page?.round() ?? _basePage;
      if (curPage != targetPage || _animTargetPage != null) {
        final token = ++_animToken;
        if (day0ReduceMotion(context) || (curPage - targetPage).abs() > 10) {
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

  DailyWeather? _weatherForDay(DateTime day) {
    if (!widget.controller.prefs.weatherEnabled) return null;
    final diff = DateTime.utc(day.year, day.month, day.day)
        .difference(
          DateTime.utc(
            widget.controller.today.year,
            widget.controller.today.month,
            widget.controller.today.day,
          ),
        )
        .inDays;
    if (diff < 0 || diff > 6) return null;
    return widget.weatherByDate[formatIsoDate(day)];
  }

  DateTime? _hitTestDay(
    Offset localPos,
    double width,
    YearMonthModel model,
  ) {
    if (width <= 0.0) return null;
    final lx = localPos.dx;
    final ly = localPos.dy - _gridTopY;
    if (lx < 0.0 || ly < 0.0 || lx >= width || ly >= _gridH) return null;
    final col = (lx / (width / 7.0)).floor().clamp(0, 6);
    final row = (ly / _rowStride).floor();
    if (row < 0 || row >= 6) return null;
    if (ly - row * _rowStride > _cellH) return null;
    final slot = row * 7 + col;
    final dayIdx = slot - model.leadingBlanks;
    if (dayIdx < 0 || dayIdx >= model.days.length) return null;
    return model.days[dayIdx].date;
  }

  void _openDayPeek(BuildContext context, DateTime day) {
    final c = widget.controller;
    HapticFeedback.selectionClick();
    c.selectDate(day);
    showDayPeekSheet(
      context,
      controller: c,
      pal: widget.pal,
      txt: widget.txt,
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
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;

    return Container(
      color: pal.bgWindow,
      child: Column(
        children: [
          // 简洁年份切换头（前一年 / 年份大字 / 后一年）
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
            child: Row(
              children: [
                _yearNavBtn(
                  key: const ValueKey('year-prev-btn'),
                  icon: Icons.chevron_left_rounded,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    widget.onYearChanged(widget.year - 1);
                  },
                ),
                Expanded(
                  child: Center(
                    child: Text(
                      '${widget.year}年',
                      style: TextStyle(
                        fontSize: 16,
                        fontWeight: FontWeight.w700,
                        color: widget.year == widget.controller.today.year
                            ? pal.todayBadgeBg
                            : pal.textPrimary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ),
                _yearNavBtn(
                  key: const ValueKey('year-next-btn'),
                  icon: Icons.chevron_right_rounded,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    widget.onYearChanged(widget.year + 1);
                  },
                ),
              ],
            ),
          ),
          // 水平滑动切换年份，内部纵向滚动 2×6 十二个月卡
          Expanded(
            child: PageView.builder(
              controller: _pageController,
              physics: const BouncingScrollPhysics(),
              onPageChanged: (page) {
                if (_animTargetPage != null) return;
                final nextYear = _anchorYear + (page - _basePage);
                if (nextYear != widget.year) {
                  HapticFeedback.selectionClick();
                  widget.onYearChanged(nextYear);
                }
              },
              itemBuilder: (context, page) {
                final pageYear = _anchorYear + (page - _basePage);
                return _buildYearPage(context, pageYear);
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _yearNavBtn({
    required Key key,
    required IconData icon,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        width: 30,
        height: 30,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: pal.bgPill,
          borderRadius: BorderRadius.circular(9),
        ),
        child: Icon(icon, size: 18, color: pal.textSecondary),
      ),
    );
  }

  Widget _buildYearPage(BuildContext context, int pageYear) {
    final c = widget.controller;
    final cached = c.yearIndex(pageYear);
    final index = cached.months.length == 12
        ? cached
        : _buildFallbackYearIndex(c, pageYear);
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final bottomPad = c.dockBottomClearance(
      bottomSafe: bottomSafe,
      extra: 20.0,
    );

    return SingleChildScrollView(
      physics: const BouncingScrollPhysics(
        parent: AlwaysScrollableScrollPhysics(),
      ),
      padding: EdgeInsets.fromLTRB(12, 2, 12, bottomPad),
      child: Column(
        children: [
          for (var row = 0; row < 6; row++) ...[
            if (row > 0) const SizedBox(height: 10),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: _buildMonthCard(
                    context,
                    index.months[row * 2],
                    pageYear,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: _buildMonthCard(
                    context,
                    index.months[row * 2 + 1],
                    pageYear,
                  ),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildMonthCard(
    BuildContext context,
    YearMonthModel model,
    int pageYear,
  ) {
    final c = widget.controller;
    final pal = widget.pal;
    final prefs = c.prefs;
    final isCurrentMonth =
        pageYear == c.today.year && model.month == c.today.month;

    return Container(
      padding: const EdgeInsets.fromLTRB(8, 8, 8, 7),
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
          // 月份标题头：点击下钻月视图
          GestureDetector(
            key: ValueKey('year-month-header-$pageYear-${model.month}'),
            behavior: HitTestBehavior.opaque,
            onTap: () {
              HapticFeedback.selectionClick();
              widget.onSelectMonth(pageYear, model.month);
            },
            child: Padding(
              padding: const EdgeInsets.fromLTRB(3, 1, 1, 5),
              child: Row(
                children: [
                  Text(
                    '${model.month}月',
                    style: TextStyle(
                      fontSize: 13.5,
                      fontWeight: FontWeight.w700,
                      color: isCurrentMonth
                          ? pal.todayBadgeBg
                          : pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const Spacer(),
                  Icon(
                    Icons.chevron_right_rounded,
                    size: 14,
                    color: pal.textMuted,
                  ),
                ],
              ),
            ),
          ),
          // 6×7 轻量 CustomPainter 日格 + 精确坐标命中点击速览
          LayoutBuilder(
            builder: (ctx, box) {
              final canvasW = box.maxWidth;
              return GestureDetector(
                key: ValueKey('year-month-grid-$pageYear-${model.month}'),
                behavior: HitTestBehavior.opaque,
                onTapUp: (details) {
                  final hit = _hitTestDay(
                    details.localPosition,
                    canvasW,
                    model,
                  );
                  if (hit != null) {
                    _openDayPeek(context, hit);
                  }
                },
                child: SizedBox(
                  width: canvasW,
                  height: _canvasTotalH,
                  child: CustomPaint(
                    painter: _YearMonthCanvasPainter(
                      model: model,
                      today: c.today,
                      selectedDate: c.selectedDate,
                      pal: pal,
                      lang: prefs.lang,
                      bandRadius: prefs.cardRadius(3.0),
                    ),
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

/// 单月 6×7 紧凑画布：星期栏 + 跨天全天连续色带 + 日号（今日珊瑚圆标）+ 最多 3 颗光谱色点。
class _YearMonthCanvasPainter extends CustomPainter {
  final YearMonthModel model;
  final DateTime today;
  final DateTime selectedDate;
  final Day0Palette pal;
  final AppLang lang;
  final double bandRadius;

  const _YearMonthCanvasPainter({
    required this.model,
    required this.today,
    required this.selectedDate,
    required this.pal,
    required this.lang,
    required this.bandRadius,
  });

  static const double _weekdayHeaderH = 14.0;
  static const double _gridTopY = 16.0;
  static const double _rowStride = 22.5;
  static const List<String> _zhWeekdays = ['一', '二', '三', '四', '五', '六', '日'];
  static const List<String> _jaWeekdays = ['月', '火', '水', '木', '金', '土', '日'];

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0.0 || size.height <= 0.0) return;
    final colW = size.width / 7.0;
    final wkLabels = lang == AppLang.zh ? _zhWeekdays : _jaWeekdays;
    final tp = TextPainter(
      textDirection: TextDirection.ltr,
      textAlign: TextAlign.center,
    );

    // 1. 星期小字行
    for (var c = 0; c < 7; c++) {
      tp.text = TextSpan(
        text: wkLabels[c],
        style: TextStyle(
          fontSize: 8.5,
          fontWeight: FontWeight.w500,
          color: c >= 5
              ? pal.textMuted.withValues(alpha: 0.68)
              : pal.textMuted,
        ),
      );
      tp.layout(minWidth: colW, maxWidth: colW);
      tp.paint(canvas, Offset(c * colW, (_weekdayHeaderH - tp.height) * 0.5));
    }

    // 2. 6×7 日期格（连续跨天色带 → 今日/选中圆标 → 9.5pt 等宽数字 → 最多 3 颗光谱色点）
    final bandAlpha = pal.dark ? 0.30 : 0.22;
    const badgeSize = 15.5;
    const dotD = 2.8;
    const dotGap = 1.6;
    final bandPaint = Paint()..style = PaintingStyle.fill;
    final badgePaint = Paint()..style = PaintingStyle.fill;
    final ringPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.9;
    final dotPaint = Paint()..style = PaintingStyle.fill;

    for (var dayIdx = 0; dayIdx < model.days.length; dayIdx++) {
      final slot = model.leadingBlanks + dayIdx;
      if (slot >= 42) break;
      final r = slot ~/ 7;
      final c = slot % 7;
      final cx0 = c * colW;
      final cx1 = (c + 1) * colW;
      final cw = cx1 - cx0;
      final cy0 = _gridTopY + r * _rowStride;

      final cell = model.days[dayIdx];
      final d = cell.date;
      final isToday = d == today;
      final isSelected = d == selectedDate && !isToday;
      final isWeekend = c >= 5;

      // 2.1 连续跨多天全天色带
      final band = cell.multiDayBand;
      if (band != null) {
        final leftInset = band.continuesLeft ? 0.0 : 1.5;
        final rightInset = band.continuesRight ? 0.0 : 1.5;
        final bx0 = cx0 + leftInset;
        final bw = math.max(cx1 - rightInset - bx0, 0.0);
        final rL = Radius.circular(band.continuesLeft ? 0.0 : bandRadius);
        final rR = Radius.circular(band.continuesRight ? 0.0 : bandRadius);
        bandPaint.color = pal.card(band.color).bar.withValues(alpha: bandAlpha);
        canvas.drawRRect(
          RRect.fromRectAndCorners(
            Rect.fromLTWH(bx0, cy0 + 0.5, bw, 15.5),
            topLeft: rL,
            bottomLeft: rL,
            topRight: rR,
            bottomRight: rR,
          ),
          bandPaint,
        );
      }

      // 2.2 今日珊瑚圆标 / 选中柔环
      final badgeCenter = Offset(cx0 + cw * 0.5, cy0 + 0.5 + badgeSize * 0.5);
      if (isToday) {
        badgePaint.color = pal.todayBadgeBg;
        canvas.drawCircle(badgeCenter, badgeSize * 0.5, badgePaint);
      } else if (isSelected) {
        badgePaint.color = pal.bgPill;
        canvas.drawCircle(badgeCenter, badgeSize * 0.5, badgePaint);
        ringPaint.color = pal.todayBadgeBg.withValues(alpha: 0.45);
        canvas.drawCircle(badgeCenter, badgeSize * 0.5 - 0.45, ringPaint);
      }

      // 2.3 日期数字（9.5pt 等宽数字）
      final numColor = isToday
          ? pal.todayBadgeFg
          : isSelected
          ? pal.textPrimary
          : isWeekend
          ? pal.textSecondary
          : pal.textPrimary;
      tp.text = TextSpan(
        text: '${d.day}',
        style: TextStyle(
          fontSize: 9.5,
          height: 1.0,
          fontWeight: isToday ? FontWeight.w700 : FontWeight.w500,
          color: numColor,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      );
      tp.layout(minWidth: cw, maxWidth: cw);
      tp.paint(
        canvas,
        Offset(cx0, badgeCenter.dy - tp.height * 0.5),
      );

      // 2.4 最多 3 颗光谱日程小圆点
      final dotCount = math.min(cell.dots.length, 3);
      if (dotCount > 0) {
        final totalW = dotCount * dotD + (dotCount - 1) * dotGap;
        final startX = cx0 + (cw - totalW) * 0.5;
        final dotCy = cy0 + 18.4;
        for (var i = 0; i < dotCount; i++) {
          dotPaint.color = pal.card(cell.dots[i]).bar;
          canvas.drawCircle(
            Offset(startX + i * (dotD + dotGap) + dotD * 0.5, dotCy),
            dotD * 0.5,
            dotPaint,
          );
        }
      }
    }
    tp.dispose();
  }

  @override
  bool shouldRepaint(covariant _YearMonthCanvasPainter oldDelegate) =>
      oldDelegate.model != model ||
      oldDelegate.today != today ||
      oldDelegate.selectedDate != selectedDate ||
      oldDelegate.pal.dark != pal.dark ||
      oldDelegate.pal.scheme != pal.scheme ||
      oldDelegate.lang != lang ||
      oldDelegate.bandRadius != bandRadius;
}

/// 无 FFI 桥接（纯 Dart 测试）时的 12 个月索引轻量回退构造器。
YearCalendarIndex _buildFallbackYearIndex(Day0Controller c, int year) {
  final months = <YearMonthModel>[];
  var yearTotal = 0;

  for (var m = 1; m <= 12; m++) {
    final first = DateTime(year, m, 1);
    final daysInMonth = DateTime(year, m + 1, 0).day;
    final leadingBlanks = first.weekday - 1;
    final cells = <YearDayCell>[];
    var monthTotal = 0;

    for (var dNum = 1; dNum <= daysInMonth; dNum++) {
      final day = DateTime(year, m, dNum);
      final dayEvs = c.eventsForDay(day, sortOrder: MonthSortOrder.time);
      final filtered = c.prefs.focusMask
          ? dayEvs.where((e) => !e.secondary).toList()
          : dayEvs;
      monthTotal += filtered.length;

      YearBandCell? band;
      final dots = <CalendarColor>[];
      for (final ev in filtered) {
        if (ev.allDay && !ev.recurrence.isRecurring) {
          final sd = dateOnly(ev.startDate);
          final ed = dateOnly(ev.endDate).isBefore(sd)
              ? sd
              : dateOnly(ev.endDate);
          if (ed.isAfter(sd) && band == null) {
            band = YearBandCell(
              eventId: ev.id,
              color: ev.color,
              continuesLeft: day.isAfter(sd),
              continuesRight: day.isBefore(ed),
            );
            continue;
          }
        }
        if (dots.length < 3 && !dots.contains(ev.color)) {
          dots.add(ev.color);
        }
      }
      if (dots.isEmpty && band == null && filtered.isNotEmpty) {
        dots.add(filtered.first.color);
      }

      cells.add(
        YearDayCell(
          date: day,
          eventCount: filtered.length,
          dots: dots,
          multiDayBand: band,
        ),
      );
    }

    yearTotal += monthTotal;
    months.add(
      YearMonthModel(
        year: year,
        month: m,
        leadingBlanks: leadingBlanks,
        daysInMonth: daysInMonth,
        totalEvents: monthTotal,
        days: cells,
      ),
    );
  }

  return YearCalendarIndex(
    year: year,
    totalEvents: yearTotal,
    months: months,
  );
}

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';
import 'list_view.dart';

/// 复刻 Calico 手机端「分屏」视图：
/// - 上半区：紧凑月历（每格 1–3 颗彩色日程点 + 珊瑚橙今日方角标，支持上滑手势折叠成单周 7 天条）
/// - 下半区：当前选中日的极简留白议程流
class Day0SplitView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const Day0SplitView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<Day0SplitView> createState() => _Day0SplitViewState();
}

class _Day0SplitViewState extends State<Day0SplitView> {
  bool _weekCollapsed = false;
  bool _showEnded = false;

  List<DateTime> _monthCells(DateTime month) {
    final first = DateTime(month.year, month.month, 1);
    final lead = first.weekday - 1; // 周一起始
    final gridStart = first.subtract(Duration(days: lead));
    return List.generate(42, (i) => gridStart.add(Duration(days: i)));
  }

  List<DateTime> _weekCells(DateTime day) {
    final mon = day.subtract(Duration(days: day.weekday - 1));
    return List.generate(7, (i) => mon.add(Duration(days: i)));
  }

  void _shiftMonth(int delta) {
    final m = widget.controller.focusedMonth;
    final next = DateTime(m.year, m.month + delta, 1);
    HapticFeedback.selectionClick();
    widget.controller.selectDate(next);
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final cells = _weekCollapsed
        ? _weekCells(c.selectedDate)
        : _monthCells(c.focusedMonth);
    final wkHeaders = c.prefs.lang == AppLang.zh
        ? const ['一', '二', '三', '四', '五', '六', '日']
        : const ['月', '火', '水', '木', '金', '土', '日'];

    return Column(
      children: [
        // 上半区：可手势折叠的月历 / 周历
        GestureDetector(
          onVerticalDragEnd: (details) {
            final vy = details.primaryVelocity ?? 0;
            if (vy < -180 && !_weekCollapsed) {
              HapticFeedback.selectionClick();
              setState(() => _weekCollapsed = true);
            } else if (vy > 180 && _weekCollapsed) {
              HapticFeedback.selectionClick();
              setState(() => _weekCollapsed = false);
            }
          },
          onHorizontalDragEnd: (details) {
            final vx = details.primaryVelocity ?? 0;
            if (vx.abs() < 200) return;
            if (_weekCollapsed) {
              HapticFeedback.selectionClick();
              c.selectDate(c.selectedDate.add(Duration(days: vx < 0 ? 7 : -7)));
            } else {
              _shiftMonth(vx < 0 ? 1 : -1);
            }
          },
          child: Container(
            color: pal.bgWindow,
            padding: const EdgeInsets.fromLTRB(12, 6, 12, 4),
            child: Column(
              children: [
                // 星期头
                Row(
                  children: [
                    for (final w in wkHeaders)
                      Expanded(
                        child: Center(
                          child: Text(
                            w,
                            style: TextStyle(
                              fontSize: 11,
                              fontWeight: FontWeight.w500,
                              color: pal.textMuted,
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: 6),
                // 日期网格（6 行月视图 或 1 行周视图平滑切换）
                AnimatedSize(
                  duration: const Duration(milliseconds: 260),
                  curve: Curves.easeOutCubic,
                  child: GridView.builder(
                    shrinkWrap: true,
                    physics: const NeverScrollableScrollPhysics(),
                    gridDelegate:
                        const SliverGridDelegateWithFixedCrossAxisCount(
                          crossAxisCount: 7,
                          mainAxisExtent: 44,
                        ),
                    itemCount: cells.length,
                    itemBuilder: (context, idx) {
                      final d = cells[idx];
                      final inMonth =
                          _weekCollapsed || d.month == c.focusedMonth.month;
                      final isToday = d == c.today;
                      final isSelected = d == c.selectedDate;
                      final dayEvents = c.eventsForDay(d);
                      final dots = <Color>[];
                      for (final ev in dayEvents) {
                        final col = pal
                            .cardStyled(ev.color, c.prefs.cardStyle)
                            .bar;
                        if (!dots.contains(col)) {
                          dots.add(col);
                          if (dots.length == 3) break;
                        }
                      }

                      return GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          c.selectDate(d);
                        },
                        child: Column(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            AnimatedContainer(
                              duration: const Duration(milliseconds: 160),
                              width: 28,
                              height: 28,
                              alignment: Alignment.center,
                              decoration: BoxDecoration(
                                color: isToday
                                    ? pal.todayBadgeBg
                                    : isSelected
                                    ? pal.textPrimary
                                    : Colors.transparent,
                                borderRadius: BorderRadius.circular(8),
                              ),
                              child: Text(
                                '${d.day}',
                                style: TextStyle(
                                  fontSize: 13,
                                  fontWeight: isToday || isSelected
                                      ? FontWeight.w700
                                      : FontWeight.w500,
                                  color: isToday
                                      ? pal.todayBadgeFg
                                      : isSelected
                                      ? pal.bgWindow
                                      : inMonth
                                      ? pal.textPrimary
                                      : pal.textMuted.withValues(alpha: 0.45),
                                ),
                              ),
                            ),
                            const SizedBox(height: 3),
                            SizedBox(
                              height: 5,
                              child: Row(
                                mainAxisAlignment: MainAxisAlignment.center,
                                children: [
                                  for (final dot in dots)
                                    Container(
                                      width: 4.5,
                                      height: 4.5,
                                      margin: const EdgeInsets.symmetric(
                                        horizontal: 1,
                                      ),
                                      decoration: BoxDecoration(
                                        color: dot,
                                        shape: BoxShape.circle,
                                      ),
                                    ),
                                ],
                              ),
                            ),
                          ],
                        ),
                      );
                    },
                  ),
                ),
                // 极简拖拽把手（点一下也能切换月/周折叠）
                GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(() => _weekCollapsed = !_weekCollapsed);
                  },
                  child: Padding(
                    padding: const EdgeInsets.only(top: 4, bottom: 6),
                    child: Container(
                      width: 34,
                      height: 3.5,
                      decoration: BoxDecoration(
                        color: pal.border,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
        Divider(height: 1, thickness: 0.7, color: pal.gridLine),
        // 下半区：当日极简议程流
        Expanded(
          child: SingleChildScrollView(
            physics: const BouncingScrollPhysics(
              parent: AlwaysScrollableScrollPhysics(),
            ),
            padding: EdgeInsets.fromLTRB(
              16,
              14,
              16,
              c.peekEvent != null ? 190 : 128,
            ),
            child: DayAgendaSection(
              day: c.selectedDate,
              controller: c,
              pal: pal,
              txt: txt,
              showEndedToday: _showEnded,
              onToggleEnded: () => setState(() => _showEnded = !_showEnded),
            ),
          ),
        ),
      ],
    );
  }
}

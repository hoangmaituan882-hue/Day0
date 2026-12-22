import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// 复刻 Calico 手机端「列表」无限留白议程流：
/// - 极简留白 + 事件间 `空闲 2h` 提示 + 今日 `已结束` 折叠 + 珊瑚红 `即将开始`
/// - 点击任意日程弹出底部非阻塞 Peek 详情条，列表仍可继续滑动点选其他日程
class Day0ListView extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const Day0ListView({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<Day0ListView> createState() => _Day0ListViewState();
}

class _Day0ListViewState extends State<Day0ListView> {
  bool _showEndedToday = false;
  double _lastScroll = 0.0;

  @override
  Widget build(BuildContext context) {
    final c = widget.controller;
    final pal = widget.pal;
    final txt = widget.txt;
    final start = c.selectedDate.subtract(const Duration(days: 2));
    final days = List.generate(30, (i) => start.add(Duration(days: i)));

    return NotificationListener<ScrollNotification>(
      onNotification: (n) {
        if (n is ScrollUpdateNotification && n.metrics.axis == Axis.vertical) {
          final dy = n.metrics.pixels - _lastScroll;
          _lastScroll = n.metrics.pixels;
          if (dy > 10 && !c.dockCollapsed) {
            c.setDockCollapsed(true);
          } else if (dy < -12 && c.dockCollapsed) {
            c.setDockCollapsed(false);
          }
        }
        return false;
      },
      child: ListView.builder(
        physics: const BouncingScrollPhysics(
          parent: AlwaysScrollableScrollPhysics(),
        ),
        padding: EdgeInsets.fromLTRB(
          16,
          8,
          16,
          c.peekEvent != null ? 190 : 128,
        ),
        itemCount: days.length,
        itemBuilder: (context, index) {
          final day = days[index];
          return DayAgendaSection(
            day: day,
            controller: c,
            pal: pal,
            txt: txt,
            showEndedToday: _showEndedToday,
            onToggleEnded: () =>
                setState(() => _showEndedToday = !_showEndedToday),
          );
        },
      ),
    );
  }
}

/// 列表视图与分屏视图共用的单日极简 Calico 议程块。
class DayAgendaSection extends StatelessWidget {
  final DateTime day;
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final bool showEndedToday;
  final VoidCallback onToggleEnded;
  final bool showDateHeader;

  const DayAgendaSection({
    super.key,
    required this.day,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.showEndedToday,
    required this.onToggleEnded,
    this.showDateHeader = true,
  });

  @override
  Widget build(BuildContext context) {
    final c = controller;
    final isToday = day == c.today;
    final dayEvents = c.eventsForDay(day);
    final allDay = dayEvents.where((e) => e.allDay).toList();
    final timed = dayEvents.where((e) => !e.allDay).toList();

    final ended = isToday
        ? timed.where((e) => e.endMin <= c.nowMins).toList()
        : const <CalendarEvent>[];
    final active = isToday
        ? timed.where((e) => e.endMin > c.nowMins).toList()
        : timed;
    final displayTimed = (isToday && showEndedToday) ? timed : active;
    final upNextId = isToday && active.isNotEmpty ? active.first.id : null;
    final lunar = c.prefs.showLunar ? c.lunarLabel(day) : '';

    return Padding(
      padding: EdgeInsets.only(bottom: showDateHeader ? 20 : 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (showDateHeader)
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.baseline,
                textBaseline: TextBaseline.alphabetic,
                children: [
                  Text(
                    '${day.month.toString().padLeft(2, '0')}/${day.day.toString().padLeft(2, '0')}',
                    style: TextStyle(
                      fontSize: 16,
                      fontWeight: FontWeight.w700,
                      color: isToday ? pal.todayBadgeBg : pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    weekdayLong(day, c.prefs.lang),
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  if (isToday) ...[
                    const SizedBox(width: 8),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 7,
                        vertical: 1.5,
                      ),
                      decoration: BoxDecoration(
                        color: pal.todayBadgeBg.withValues(alpha: 0.14),
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        txt.today,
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
                      style: TextStyle(fontSize: 11, color: pal.textMuted),
                    ),
                  ],
                ],
              ),
            ),
          // 全天胶囊
          for (final ev in allDay) _buildAllDayRow(ev),
          // 今日已结束折叠行（复刻 `v1_split.png` 的时钟回溯图标 + 右侧箭头 + 细底线）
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
                      '${txt.ended} · ${ended.length}',
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w500,
                        color: pal.textMuted,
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
            if (i > 0) ...[
              if (displayTimed[i].startMin - displayTimed[i - 1].endMin >= 30)
                Padding(
                  padding: const EdgeInsets.only(left: 58, top: 2, bottom: 8),
                  child: Text(
                    txt.freeGap(
                      displayTimed[i].startMin - displayTimed[i - 1].endMin,
                    ),
                    style: TextStyle(fontSize: 11, color: pal.textMuted),
                  ),
                ),
            ],
            _buildTimedRow(
              displayTimed[i],
              isUpNext: displayTimed[i].id == upNextId,
              isOngoing:
                  isToday &&
                  c.nowMins >= displayTimed[i].startMin &&
                  c.nowMins < displayTimed[i].endMin,
              isEnded: isToday && displayTimed[i].endMin <= c.nowMins,
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildAllDayRow(CalendarEvent ev) {
    final cc = pal.cardStyled(ev.color, controller.prefs.cardStyle);
    final selected = controller.peekEvent?.id == ev.id;
    return GestureDetector(
      onTap: () {
        HapticFeedback.selectionClick();
        controller.openPeek(ev, day);
      },
      child: Container(
        margin: const EdgeInsets.only(bottom: 6),
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
        decoration: BoxDecoration(
          color: cc.bg,
          borderRadius: BorderRadius.circular(10),
          border: selected
              ? Border.all(color: cc.bar, width: 1.4)
              : null,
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
                  color: cc.meta,
                ),
              ),
            ),
            if (controller.prefs.cardStyle == CardStyle.classic) ...[
              Container(
                width: 3.5,
                height: 14,
                decoration: BoxDecoration(
                  color: cc.bar,
                  borderRadius: BorderRadius.circular(999),
                ),
              ),
              const SizedBox(width: 8),
            ] else if (inferEventIcon(ev.title) != null) ...[
              Icon(inferEventIcon(ev.title), size: 13, color: cc.title),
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
                  color: cc.title,
                ),
              ),
            ),
          ],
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
    final cc = pal.cardStyled(ev.color, controller.prefs.cardStyle);
    final solid = controller.prefs.cardStyle == CardStyle.solid;
    final selected = controller.peekEvent?.id == ev.id;
    final icon = solid ? inferEventIcon(ev.title) : null;

    if (isOngoing) {
      final elapsed = (controller.nowMins - ev.startMin).clamp(
        0,
        ev.durationMins,
      );
      return GestureDetector(
        onTap: () {
          HapticFeedback.selectionClick();
          controller.openPeek(ev, day);
        },
        child: Container(
          margin: const EdgeInsets.only(bottom: 8),
          padding: const EdgeInsets.fromLTRB(12, 9, 12, 10),
          decoration: BoxDecoration(
            color: cc.bar,
            borderRadius: BorderRadius.circular(13),
            border: selected
                ? Border.all(color: pal.textPrimary, width: 1.4)
                : null,
          ),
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
                      color: Colors.white.withValues(alpha: 0.9),
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const Spacer(),
                  Text(
                    txt.elapsedDuration(elapsed),
                    style: TextStyle(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w600,
                      color: Colors.white.withValues(alpha: 0.9),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 4),
              Row(
                children: [
                  Icon(
                    Icons.chevron_right_rounded,
                    size: 17,
                    color: Colors.white.withValues(alpha: 0.92),
                  ),
                  const SizedBox(width: 2),
                  Expanded(
                    child: Text(
                      ev.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        fontSize: 14.5,
                        fontWeight: FontWeight.w700,
                        color: Colors.white,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    '${formatMinutesPadded(ev.startMin)} – ${formatMinutesPadded(ev.endMin)}',
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: Colors.white.withValues(alpha: 0.92),
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      );
    }

    return GestureDetector(
      onTap: () {
        HapticFeedback.selectionClick();
        controller.openPeek(ev, day);
      },
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        margin: const EdgeInsets.only(bottom: 6),
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
        decoration: BoxDecoration(
          color: selected ? pal.bgPill : Colors.transparent,
          borderRadius: BorderRadius.circular(12),
        ),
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
                      formatMinutesPadded(ev.endMin),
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
                    borderRadius: BorderRadius.circular(999),
                  ),
                )
              else
                Container(
                  width: 22,
                  height: 22,
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: cc.bg,
                    borderRadius: BorderRadius.circular(6),
                  ),
                  child: icon != null
                      ? Icon(icon, size: 12.5, color: cc.title)
                      : Container(
                          width: 6,
                          height: 6,
                          decoration: BoxDecoration(
                            color: cc.title,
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
                    Text(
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
                  ],
                ),
              ),
              if (ev.recurrence.isRecurring)
                Padding(
                  padding: const EdgeInsets.only(left: 6),
                  child: Icon(
                    Icons.repeat_rounded,
                    size: 14,
                    color: pal.textMuted,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

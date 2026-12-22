import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// 复刻 Calico 手机端三段式阻尼底卡（Peek 迷你态 ↔ 全展开含当日迷你上下文时间轴 + 双列 Bento 方块）：
/// - 处于 Peek 态时不遮挡上方日程列表，手指可继续滚动并点选其他日程无感切换内容；
/// - 拖动全程 1:1 跟手位移 + 苹果橡皮筋越界阻力 + 速度预测落位。
class Day0PeekDetailSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(CalendarEvent event) onEdit;

  const Day0PeekDetailSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onEdit,
  });

  @override
  State<Day0PeekDetailSheet> createState() => _Day0PeekDetailSheetState();
}

class _Day0PeekDetailSheetState extends State<Day0PeekDetailSheet> {
  double _dragDy = 0.0;
  bool _dragging = false;

  Day0Controller get controller => widget.controller;
  Day0Palette get pal => widget.pal;
  UiText get txt => widget.txt;

  static double _rubberBand(double offset, double dimension) {
    return (offset * dimension * 0.55) / (dimension + 0.55 * offset.abs());
  }

  @override
  Widget build(BuildContext context) {
    final ev = controller.peekEvent;
    final day = controller.peekEventDate;
    if (ev == null || day == null) return const SizedBox.shrink();

    final expanded = controller.peekExpanded;
    final cc = pal.cardStyled(ev.color, controller.prefs.cardStyle);
    final solid = controller.prefs.cardStyle == CardStyle.solid;
    final bottomInset = MediaQuery.paddingOf(context).bottom;

    // 向上拉过顶边时施加物理橡皮筋阻尼；向下拖时 1:1 跟手
    final visualDy = _dragDy < 0
        ? (expanded ? _rubberBand(_dragDy, 90.0) : _dragDy.clamp(-84.0, 0.0))
        : _dragDy.clamp(0.0, 220.0);

    return Align(
      alignment: Alignment.bottomCenter,
      child: GestureDetector(
        onVerticalDragStart: (_) => setState(() => _dragging = true),
        onVerticalDragUpdate: (details) {
          setState(() => _dragDy += details.delta.dy);
        },
        onVerticalDragEnd: (details) {
          final vy = details.primaryVelocity ?? 0;
          // 苹果动量预测：将瞬时释放速度投影到停稳位移，决定展开 / 收起 / 关闭
          final projected = _dragDy + (vy / 1000.0) * 140.0;
          setState(() {
            _dragging = false;
            _dragDy = 0.0;
          });
          if (projected < -44 && !expanded) {
            HapticFeedback.lightImpact();
            controller.setPeekExpanded(true);
          } else if (projected > 54) {
            HapticFeedback.selectionClick();
            if (expanded && projected < 185) {
              controller.setPeekExpanded(false);
            } else {
              controller.closePeek();
            }
          }
        },
        onVerticalDragCancel: () {
          setState(() {
            _dragging = false;
            _dragDy = 0.0;
          });
        },
        child: AnimatedContainer(
          duration: _dragging ? Duration.zero : const Duration(milliseconds: 280),
          curve: Curves.easeOutCubic,
          transform: Matrix4.translationValues(0, visualDy, 0),
          margin: EdgeInsets.fromLTRB(10, 0, 10, bottomInset + 10),
          padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
          decoration: BoxDecoration(
            color: pal.bgElevated,
            borderRadius: BorderRadius.circular(24),
            border: Border.all(color: pal.border),
            boxShadow: [
              BoxShadow(
                color: Colors.black.withValues(alpha: pal.dark ? 0.45 : 0.14),
                blurRadius: 26,
                offset: const Offset(0, 8),
              ),
            ],
          ),
          child: AnimatedSwitcher(
            duration: const Duration(milliseconds: 180),
            child: Column(
              key: ValueKey('${ev.id}-$expanded'),
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                // 顶部轻拖把手
                Center(
                  child: GestureDetector(
                    onTap: () {
                      HapticFeedback.selectionClick();
                      controller.setPeekExpanded(!expanded);
                    },
                    child: Container(
                      width: 36,
                      height: 4,
                      margin: const EdgeInsets.only(bottom: 10),
                      decoration: BoxDecoration(
                        color: pal.border,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                  ),
                ),
                // 标题行 + 右侧关闭圆钮
                Row(
                  children: [
                    if (!solid)
                      Container(
                        width: 4,
                        height: 22,
                        margin: const EdgeInsets.only(right: 10),
                        decoration: BoxDecoration(
                          color: cc.bar,
                          borderRadius: BorderRadius.circular(999),
                        ),
                      )
                    else
                      Container(
                        width: 22,
                        height: 22,
                        margin: const EdgeInsets.only(right: 9),
                        alignment: Alignment.center,
                        decoration: BoxDecoration(
                          color: cc.bg,
                          borderRadius: BorderRadius.circular(6),
                        ),
                        child: inferEventIcon(ev.title) != null
                            ? Icon(
                                inferEventIcon(ev.title),
                                size: 13,
                                color: cc.title,
                              )
                            : Container(
                                width: 6,
                                height: 6,
                                decoration: BoxDecoration(
                                  color: cc.title,
                                  shape: BoxShape.circle,
                                ),
                              ),
                      ),
                    Expanded(
                      child: GestureDetector(
                        onTap: () => controller.setPeekExpanded(!expanded),
                        child: Text(
                          ev.title,
                          maxLines: expanded ? 2 : 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w700,
                            color: pal.textPrimary,
                          ),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    GestureDetector(
                      onTap: () {
                        HapticFeedback.selectionClick();
                        controller.closePeek();
                      },
                      child: Container(
                        width: 26,
                        height: 26,
                        decoration: BoxDecoration(
                          color: pal.bgPill,
                          shape: BoxShape.circle,
                        ),
                        child: Icon(
                          Icons.close_rounded,
                          size: 15,
                          color: pal.textSecondary,
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 10),
                // Calico 基线对齐双列大时间（10:00 → 11:00）
                if (ev.allDay)
                  Text(
                    '${txt.fullDayPill(ev.startDate)} · ${txt.allDay}',
                    style: TextStyle(
                      fontSize: 13.5,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                    ),
                  )
                else
                  Row(
                    children: [
                      Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            txt.fullDayPill(day),
                            style: TextStyle(
                              fontSize: 11,
                              color: pal.textMuted,
                            ),
                          ),
                          Text(
                            formatMinutesPadded(ev.startMin),
                            style: TextStyle(
                              fontSize: 22,
                              fontWeight: FontWeight.w700,
                              color: pal.textPrimary,
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ],
                      ),
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 14),
                        child: Icon(
                          Icons.arrow_forward_rounded,
                          size: 16,
                          color: pal.textMuted,
                        ),
                      ),
                      Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            formatDurationShort(ev.durationMins),
                            style: TextStyle(
                              fontSize: 11,
                              color: pal.textMuted,
                            ),
                          ),
                          Text(
                            formatMinutesPadded(ev.endMin),
                            style: TextStyle(
                              fontSize: 22,
                              fontWeight: FontWeight.w700,
                              color: pal.textPrimary,
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                // 展开态：嵌入当日迷你上下文时间轴 + 双列 Bento 方块
                if (expanded) ...[
                  if (!ev.allDay) ...[
                    const SizedBox(height: 14),
                    _buildMiniContextTimeline(ev, day),
                  ],
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      Expanded(
                        child: _bentoTile(
                          label: txt.calendar,
                          value: ev.color.labelFor(controller.prefs.lang),
                          dotColor: cc.bar,
                        ),
                      ),
                      const SizedBox(width: 10),
                      Expanded(
                        child: _bentoTile(
                          label: txt.repeat,
                          value: ev.recurrence.labelFor(controller.prefs.lang),
                          icon: Icons.repeat_rounded,
                        ),
                      ),
                    ],
                  ),
                  if (ev.notes.trim().isNotEmpty) ...[
                    const SizedBox(height: 10),
                    Container(
                      width: double.infinity,
                      padding: const EdgeInsets.all(10),
                      decoration: BoxDecoration(
                        color: pal.bgPill.withValues(alpha: 0.7),
                        borderRadius: BorderRadius.circular(12),
                      ),
                      child: Text(
                        ev.notes,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 12.5,
                          color: pal.textSecondary,
                        ),
                      ),
                    ),
                  ],
                ],
                const SizedBox(height: 10),
                // 底栏极简操作（编辑 / 删除 / 展开切换）
                Row(
                  children: [
                    _iconBtn(Icons.edit_outlined, pal.textSecondary, () {
                      HapticFeedback.lightImpact();
                      widget.onEdit(ev);
                    }),
                    const SizedBox(width: 10),
                    _iconBtn(Icons.delete_outline_rounded, pal.nowRed, () {
                      HapticFeedback.mediumImpact();
                      controller.deleteEvent(ev.id);
                    }),
                    const Spacer(),
                    if (ev.todoId != null)
                      GestureDetector(
                        onTap: () {
                          HapticFeedback.selectionClick();
                          controller.upsertEvent(
                            ev.copyWith(completed: !ev.completed),
                          );
                        },
                        child: Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 10,
                            vertical: 5,
                          ),
                          decoration: BoxDecoration(
                            color: ev.completed
                                ? cc.bar.withValues(alpha: 0.2)
                                : pal.bgPill,
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Icon(
                            ev.completed
                                ? Icons.check_circle_rounded
                                : Icons.radio_button_unchecked_rounded,
                            size: 16,
                            color: ev.completed ? cc.bar : pal.textSecondary,
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildMiniContextTimeline(CalendarEvent ev, DateTime day) {
    final winStart = ((ev.startMin - 90).clamp(0, 18 * 60) ~/ 60) * 60;
    final winEnd = (ev.endMin + 90).clamp(winStart + 240, 24 * 60);
    final span = (winEnd - winStart).clamp(120, 24 * 60).toDouble();
    const miniH = 104.0;
    final dayTimed = controller
        .eventsForDay(day)
        .where((e) => !e.allDay && e.endMin > winStart && e.startMin < winEnd)
        .toList();

    return Container(
      height: miniH,
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: pal.border.withValues(alpha: 0.7)),
      ),
      child: Stack(
        children: [
          for (var m = winStart; m <= winEnd; m += 60)
            Positioned(
              top: ((m - winStart) / span) * (miniH - 22) + 4,
              left: 0,
              right: 0,
              child: Row(
                children: [
                  SizedBox(
                    width: 34,
                    child: Text(
                      '${m ~/ 60}:00',
                      style: TextStyle(fontSize: 9.5, color: pal.textMuted),
                    ),
                  ),
                  Expanded(
                    child: Container(height: 0.6, color: pal.gridLine),
                  ),
                ],
              ),
            ),
          for (final ne in dayTimed)
            Builder(
              builder: (_) {
                final cs = ne.startMin.clamp(winStart, winEnd);
                final ce = ne.endMin.clamp(cs + 15, winEnd);
                final top = ((cs - winStart) / span) * (miniH - 22) + 4;
                final h = (((ce - cs) / span) * (miniH - 22)).clamp(18.0, 90.0);
                final isSelf = ne.id == ev.id;
                final ncc = pal.cardStyled(ne.color, controller.prefs.cardStyle);
                final solid = controller.prefs.cardStyle == CardStyle.solid;
                return Positioned(
                  top: top,
                  left: 38,
                  right: 2,
                  height: h,
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    alignment: Alignment.centerLeft,
                    decoration: BoxDecoration(
                      color: isSelf
                          ? ncc.bar
                          : ncc.bg.withValues(alpha: 0.72),
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Text(
                      ne.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w600,
                        color: isSelf
                            ? (solid ? ncc.title : Colors.white)
                            : ncc.title.withValues(alpha: 0.75),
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

  Widget _bentoTile({
    required String label,
    required String value,
    Color? dotColor,
    IconData? icon,
  }) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(13),
        border: Border.all(color: pal.border.withValues(alpha: 0.7)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              if (dotColor != null)
                Container(
                  width: 8,
                  height: 8,
                  margin: const EdgeInsets.only(right: 6),
                  decoration: BoxDecoration(
                    color: dotColor,
                    shape: BoxShape.circle,
                  ),
                ),
              if (icon != null)
                Padding(
                  padding: const EdgeInsets.only(right: 5),
                  child: Icon(icon, size: 12, color: pal.textMuted),
                ),
              Text(
                label,
                style: TextStyle(fontSize: 10.5, color: pal.textMuted),
              ),
            ],
          ),
          const SizedBox(height: 4),
          Text(
            value,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 13,
              fontWeight: FontWeight.w600,
              color: pal.textPrimary,
            ),
          ),
        ],
      ),
    );
  }

  Widget _iconBtn(IconData icon, Color color, VoidCallback onTap) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        width: 34,
        height: 34,
        decoration: BoxDecoration(
          color: pal.bgPill,
          borderRadius: BorderRadius.circular(10),
        ),
        child: Icon(icon, size: 17, color: color),
      ),
    );
  }
}

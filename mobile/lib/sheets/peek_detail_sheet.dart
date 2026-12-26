import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/event_card_visuals.dart';
import 'recurring_scope_sheet.dart';

/// 复刻 Calico 手机端三段式阻尼底卡（Peek 迷你态 ↔ 全展开含当日迷你上下文时间轴 + 双列 Bento 方块）：
/// - 处于 Peek 态时不遮挡上方日程列表，手指可继续滚动并点选其他日程无感切换内容；
/// - 拖动全程 1:1 跟手位移 + 苹果橡皮筋越界阻力 + 速度预测落位。
class Day0PeekDetailSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(CalendarEvent event) onEdit;
  final void Function(CalendarEvent event, DateTime occurrenceDate)?
  onEditOccurrence;

  const Day0PeekDetailSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onEdit,
    this.onEditOccurrence,
  });

  @override
  State<Day0PeekDetailSheet> createState() => _Day0PeekDetailSheetState();
}

class _Day0PeekDetailSheetState extends State<Day0PeekDetailSheet> {
  static const List<int> _prepQuickMins = [0, 15, 30, 45, 60];

  double _dragDy = 0.0;
  bool _dragging = false;

  Day0Controller get controller => widget.controller;
  Day0Palette get pal => widget.pal;
  UiText get txt => widget.txt;

  static double _rubberBand(double offset, double dimension) {
    return (offset * dimension * 0.55) / (dimension + 0.55 * offset.abs());
  }

  void _onVerticalDragStart(DragStartDetails _) {
    setState(() => _dragging = true);
  }

  void _onVerticalDragUpdate(DragUpdateDetails details) {
    setState(() => _dragDy += details.delta.dy);
  }

  void _onVerticalDragEnd(DragEndDetails details, bool expanded) {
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
  }

  void _onVerticalDragCancel() {
    if (!_dragging && _dragDy == 0.0) return;
    setState(() {
      _dragging = false;
      _dragDy = 0.0;
    });
  }

  static DateTime _addDays(DateTime d, int delta) =>
      DateTime(d.year, d.month, d.day + delta);

  Future<void> _mutateVisualField(
    CalendarEvent ev,
    DateTime day, {
    required CalendarEvent Function(CalendarEvent base) transform,
    required String label,
  }) async {
    if (!ev.recurrence.isRecurring) {
      controller.upsertEvent(transform(ev), label: label);
      return;
    }
    final occ = dateOnly(day);
    final scope = await showRecurringScopeSheet(
      context,
      pal: pal,
      txt: txt,
      isDelete: false,
      isFirstOccurrence: isFirstOccurrenceOf(ev, occ),
    );
    if (!mounted || scope == null) return;
    final spanDays = calendarDaysBetween(
      dateOnly(ev.startDate),
      dateOnly(ev.endDate),
    );
    final clampedSpan = spanDays < 0 ? 0 : spanDays;
    final anchored = ev.copyWith(
      startDate: occ,
      endDate: _addDays(occ, clampedSpan),
    );
    controller.mutateRecurringEvent(
      masterId: ev.id,
      occurrenceDate: occ,
      scope: scope,
      op: RecurringMutationOp.update,
      event: transform(anchored),
      label: label,
    );
  }

  Future<void> _handleDelete(CalendarEvent ev, DateTime day) async {
    if (ev.recurrence.isRecurring) {
      final occ = dateOnly(day);
      final scope = await showRecurringScopeSheet(
        context,
        pal: pal,
        txt: txt,
        isDelete: true,
        isFirstOccurrence: isFirstOccurrenceOf(ev, occ),
      );
      if (!mounted || scope == null) return;
      HapticFeedback.mediumImpact();
      controller.mutateRecurringEvent(
        masterId: ev.id,
        occurrenceDate: occ,
        scope: scope,
        op: RecurringMutationOp.delete,
      );
      return;
    }
    HapticFeedback.mediumImpact();
    controller.deleteEvent(ev.id);
  }

  bool _hasRecurringParent(CalendarEvent ev) =>
      ev.isRecurringException &&
      controller.events.any((e) => e.id == ev.recurrenceParentId);

  void _handleResetException(CalendarEvent ev, DateTime day) {
    if (!_hasRecurringParent(ev)) return;
    final occ = ev.originalStartDate != null
        ? parseIsoDate(ev.originalStartDate!)
        : dateOnly(day);
    HapticFeedback.mediumImpact();
    try {
      controller.mutateRecurringEvent(
        masterId: ev.id,
        occurrenceDate: occ,
        op: RecurringMutationOp.resetException,
      );
    } on StateError {
      // Parent disappeared concurrently; fail safely without crashing UI.
    }
  }

  @override
  Widget build(BuildContext context) {
    final ev = controller.peekEvent;
    final day = controller.peekEventDate;
    if (ev == null || day == null) return const SizedBox.shrink();

    final prefs = controller.prefs;
    final expanded = controller.peekExpanded;
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
    final isMixed = prefs.cardStyle == CardStyle.mixed;
    final cc = pal.cardStyled(
      ev.color,
      prefs.cardStyle,
      solidAccent: ev.solidAccent,
    );
    final classicCc = pal.card(ev.color);
    final isStriped = ev.striped;
    final evIcon = solid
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
    final hasLinkedTodo =
        ev.todoId != null && controller.todos.any((t) => t.id == ev.todoId);
    final bottomInset = MediaQuery.paddingOf(context).bottom;
    final maxSheetH = MediaQuery.sizeOf(context).height * 0.78;

    // 向上拉过顶边时施加物理橡皮筋阻尼；向下拖时 1:1 跟手
    final visualDy = _dragDy < 0
        ? (expanded ? _rubberBand(_dragDy, 90.0) : _dragDy.clamp(-84.0, 0.0))
        : _dragDy.clamp(0.0, 220.0);

    final fixedHandleAndHeader = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onVerticalDragStart: _onVerticalDragStart,
      onVerticalDragUpdate: _onVerticalDragUpdate,
      onVerticalDragEnd: (details) => _onVerticalDragEnd(details, expanded),
      onVerticalDragCancel: _onVerticalDragCancel,
      child: Padding(
        padding: const EdgeInsets.only(top: 10, bottom: 10),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // 顶部轻拖把手
            Center(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  controller.setPeekExpanded(!expanded);
                },
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Container(
                    width: 36,
                    height: 4,
                    decoration: BoxDecoration(
                      color: pal.border,
                      borderRadius: BorderRadius.circular(999),
                    ),
                  ),
                ),
              ),
            ),
            // 标题行 + 右侧关闭圆钮
            Row(
              children: [
                if (!solid) ...[
                  Container(
                    width: 4,
                    height: 22,
                    margin: const EdgeInsets.only(right: 10),
                    decoration: BoxDecoration(
                      color: cc.bar,
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(999.0),
                      ),
                    ),
                  ),
                  if (evIcon != null) ...[
                    Icon(evIcon, size: 15, color: cc.bar),
                    const SizedBox(width: 6),
                  ],
                ] else
                  Container(
                    width: 24,
                    height: 24,
                    margin: const EdgeInsets.only(right: 9),
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(6.0),
                      ),
                      border: isStriped
                          ? Border.all(
                              color: cc.bg.withValues(alpha: 0.6),
                              width: 0.9,
                            )
                          : null,
                    ),
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(
                        prefs.cardRadius(6.0),
                      ),
                      child: Stack(
                        alignment: Alignment.center,
                        children: [
                          Positioned.fill(
                            child: ColoredBox(color: badgeBg),
                          ),
                          if (isStriped)
                            Positioned.fill(
                              child: CustomPaint(
                                painter: DiagonalStripesPainter(
                                  stripeColor: cc.bg.withValues(
                                    alpha: 0.30,
                                  ),
                                ),
                              ),
                            ),
                          if (evIcon != null)
                            Icon(evIcon, size: 13.5, color: badgeFg)
                          else
                            Container(
                              width: 6,
                              height: 6,
                              decoration: BoxDecoration(
                                color: badgeFg,
                                shape: BoxShape.circle,
                              ),
                            ),
                        ],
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
                        decoration: ev.completed
                            ? TextDecoration.lineThrough
                            : null,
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
          ],
        ),
      ),
    );

    return Align(
      alignment: Alignment.bottomCenter,
      child: AnimatedContainer(
        duration: _dragging ? Duration.zero : const Duration(milliseconds: 280),
        curve: Curves.easeOutCubic,
        transform: Matrix4.translationValues(0, visualDy, 0),
        margin: EdgeInsets.fromLTRB(10, 0, 10, bottomInset + 10),
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
        constraints: BoxConstraints(maxHeight: maxSheetH),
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
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            fixedHandleAndHeader,
            Flexible(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onVerticalDragStart: _onVerticalDragStart,
                onVerticalDragUpdate: _onVerticalDragUpdate,
                onVerticalDragEnd: (details) =>
                    _onVerticalDragEnd(details, expanded),
                onVerticalDragCancel: _onVerticalDragCancel,
                child: SingleChildScrollView(
                  physics: expanded
                      ? const BouncingScrollPhysics()
                      : const NeverScrollableScrollPhysics(),
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 180),
                    child: Column(
                      key: ValueKey('${ev.id}-$expanded'),
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                  // Calico 基线对齐双列大时间（支持 24–28h `+1:00` 格式，无 `·` 分隔符）
                  if (ev.allDay)
                    Row(
                      children: [
                        Text(
                          txt.fullDayPill(day),
                          style: TextStyle(
                            fontSize: 13.5,
                            fontWeight: FontWeight.w600,
                            color: pal.textSecondary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                        const SizedBox(width: 8),
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: pal.bgPill,
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            txt.allDay,
                            style: TextStyle(
                              fontSize: 11,
                              fontWeight: FontWeight.w600,
                              color: pal.textSecondary,
                            ),
                          ),
                        ),
                      ],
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
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                            Text(
                              formatMinutesPadded(ev.startMin),
                              style: TextStyle(
                                fontSize: 22,
                                fontWeight: FontWeight.w700,
                                color: pal.textPrimary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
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
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                            Text(
                              formatMinutesPadded(ev.effectiveEndMin),
                              style: TextStyle(
                                fontSize: 22,
                                fontWeight: FontWeight.w700,
                                color: pal.textPrimary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          ],
                        ),
                      ],
                    ),
                  const SizedBox(height: 10),
                  // 快捷视觉开关胶囊（Mixed 实色强调 + 斜纹待定 + 单次例外还原）
                  Wrap(
                    spacing: 8,
                    runSpacing: 6,
                    children: [
                      if (isMixed)
                        _toggleChip(
                          label: txt.solidAccent,
                          icon: Icons.format_color_fill_rounded,
                          active: ev.solidAccent,
                          accent: classicCc.bar,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            _mutateVisualField(
                              ev,
                              day,
                              transform: (b) =>
                                  b.copyWith(solidAccent: !b.solidAccent),
                              label: 'toggle_style',
                            );
                          },
                        ),
                      _toggleChip(
                        label: txt.striped,
                        icon: Icons.texture_rounded,
                        active: ev.striped,
                        accent: solid ? classicCc.bar : cc.bar,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          _mutateVisualField(
                            ev,
                            day,
                            transform: (b) => b.copyWith(striped: !b.striped),
                            label: 'toggle_style',
                          );
                        },
                      ),
                      if (_hasRecurringParent(ev))
                        _toggleChip(
                          key: const ValueKey('peek-reset-exception'),
                          label: txt.resetRecurringException,
                          icon: Icons.restore_rounded,
                          active: true,
                          accent: pal.accent,
                          onTap: () => _handleResetException(ev, day),
                        ),
                    ],
                  ),
                  // 定时日程：紧凑行内行程 / 准备时间控件（类型图标 + 0/15m/30m/45m/60m 快捷胶囊）
                  if (!ev.allDay) ...[
                    const SizedBox(height: 10),
                    _buildPrepInlineRow(ev, day, solid ? classicCc.bar : cc.bar),
                  ],
                  // 展开态：嵌入当日迷你上下文时间轴 + 双列 Bento 方块
                  if (expanded) ...[
                    if (!ev.allDay) ...[
                      const SizedBox(height: 12),
                      _buildMiniContextTimeline(ev, day),
                    ],
                    const SizedBox(height: 10),
                    Row(
                      children: [
                        Expanded(
                          child: _bentoTile(
                            label: txt.calendar,
                            value: ev.color.labelFor(prefs.lang),
                            dotColor: classicCc.bar,
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: _bentoTile(
                            label: txt.repeat,
                            value: ev.isRecurringException
                                ? txt.recurringExceptionBadge
                                : ev.recurrenceSummary(prefs.lang),
                            icon: Icons.repeat_rounded,
                            iconOpacity: ev.isRecurringException ? 0.45 : 1.0,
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
                  // 底栏极简操作（编辑 / 删除 / 转待办或撤回排期 / 待办完成）
                  Row(
                    children: [
                      _iconBtn(Icons.edit_outlined, pal.textSecondary, () {
                        HapticFeedback.lightImpact();
                        if (widget.onEditOccurrence != null) {
                          widget.onEditOccurrence!(ev, day);
                        } else {
                          widget.onEdit(ev);
                        }
                      }),
                      const SizedBox(width: 8),
                      _iconBtn(Icons.delete_outline_rounded, pal.nowRed, () {
                        _handleDelete(ev, day);
                      }),
                      const SizedBox(width: 8),
                      Flexible(
                        child: _actionChip(
                          icon: hasLinkedTodo
                              ? Icons.undo_rounded
                              : Icons.checklist_rounded,
                          label: hasLinkedTodo
                              ? txt.unschedule
                              : txt.convertToTodo,
                          onTap: () {
                            HapticFeedback.lightImpact();
                            if (hasLinkedTodo) {
                              controller.unscheduleTodo(ev.todoId!);
                            } else {
                              controller.convertEventToTodo(
                                ev.id,
                                removeEvent: !ev.recurrence.isRecurring,
                              );
                              if (ev.recurrence.isRecurring) {
                                controller.closePeek();
                              }
                            }
                          },
                        ),
                      ),
                      if (ev.todoId != null) ...[
                        const SizedBox(width: 8),
                        GestureDetector(
                          onTap: () {
                            HapticFeedback.selectionClick();
                            controller.upsertEvent(
                              ev.copyWith(completed: !ev.completed),
                            );
                          },
                          child: Container(
                            height: 34,
                            padding: const EdgeInsets.symmetric(horizontal: 10),
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: ev.completed
                                  ? classicCc.bar.withValues(alpha: 0.2)
                                  : pal.bgPill,
                              borderRadius: BorderRadius.circular(10),
                            ),
                            child: Icon(
                              ev.completed
                                  ? Icons.check_circle_rounded
                                  : Icons.radio_button_unchecked_rounded,
                              size: 16,
                              color: ev.completed
                                  ? classicCc.bar
                                  : pal.textSecondary,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _toggleChip({
    Key? key,
    required String label,
    required IconData icon,
    required bool active,
    required Color accent,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 150),
        height: 28,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(
          color: active ? accent.withValues(alpha: 0.16) : pal.bgPill,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: active ? accent.withValues(alpha: 0.55) : Colors.transparent,
            width: 0.9,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              icon,
              size: 13,
              color: active ? accent : pal.textSecondary,
            ),
            const SizedBox(width: 5),
            Text(
              label,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: FontWeight.w600,
                color: active ? pal.textPrimary : pal.textSecondary,
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _actionChip({
    required IconData icon,
    required String label,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        height: 34,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(
          color: pal.bgPill,
          borderRadius: BorderRadius.circular(10),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 15, color: pal.textSecondary),
            const SizedBox(width: 5),
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildPrepInlineRow(CalendarEvent ev, DateTime day, Color accent) {
    final activeMins = ev.effectivePrepMins;
    final activeKind = ev.effectivePrepKind;

    return Container(
      padding: const EdgeInsets.fromLTRB(10, 8, 10, 8),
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
              Text(
                txt.prepTime,
                style: TextStyle(
                  fontSize: 11,
                  fontWeight: FontWeight.w600,
                  color: pal.textMuted,
                ),
              ),
              const Spacer(),
              for (final kind in PrepKind.activeValues) ...[
                GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    final mins = activeMins > 0 ? activeMins : 15;
                    final clamped = mins.clamp(0, maxPrepMins);
                    _mutateVisualField(
                      ev,
                      day,
                      transform: (b) => b.copyWith(
                        prepMins: clamped,
                        prepKind: clamped == 0
                            ? PrepKind.none
                            : kind.orDefaultPrep,
                      ),
                      label: 'prep',
                    );
                  },
                  child: AnimatedContainer(
                    duration: const Duration(milliseconds: 140),
                    width: 26,
                    height: 24,
                    margin: const EdgeInsets.only(left: 4),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: activeMins > 0 && activeKind == kind
                          ? accent.withValues(alpha: 0.18)
                          : pal.bgPill,
                      borderRadius: BorderRadius.circular(7),
                      border: Border.all(
                        color: activeMins > 0 && activeKind == kind
                            ? accent.withValues(alpha: 0.55)
                            : Colors.transparent,
                        width: 0.8,
                      ),
                    ),
                    child: Icon(
                      prepKindIcon(kind),
                      size: 13.5,
                      color: activeMins > 0 && activeKind == kind
                          ? accent
                          : pal.textSecondary,
                    ),
                  ),
                ),
              ],
            ],
          ),
          const SizedBox(height: 7),
          Row(
            children: [
              for (var i = 0; i < _prepQuickMins.length; i++) ...[
                if (i > 0) const SizedBox(width: 5),
                Expanded(
                  child: _buildPrepDurChip(
                    ev: ev,
                    day: day,
                    mins: _prepQuickMins[i],
                    active: activeMins == _prepQuickMins[i],
                    accent: accent,
                  ),
                ),
              ],
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildPrepDurChip({
    required CalendarEvent ev,
    required DateTime day,
    required int mins,
    required bool active,
    required Color accent,
  }) {
    final label = mins == 0 ? '0' : '${mins}m';
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        final clamped = mins.clamp(0, maxPrepMins);
        _mutateVisualField(
          ev,
          day,
          transform: (b) => b.copyWith(
            prepMins: clamped,
            prepKind: clamped == 0
                ? PrepKind.none
                : b.prepKind.orDefaultPrep,
          ),
          label: 'prep',
        );
      },
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 140),
        height: 26,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: active ? accent.withValues(alpha: 0.18) : pal.bgPill,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: active ? accent.withValues(alpha: 0.55) : Colors.transparent,
            width: 0.8,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11,
            fontWeight: FontWeight.w600,
            color: active ? pal.textPrimary : pal.textSecondary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
    );
  }

  Widget _buildMiniContextTimeline(CalendarEvent ev, DateTime day) {
    final prefs = controller.prefs;
    final dayEndMins = prefs.dayEndMins;
    final effEnd = ev.effectiveEndMin;
    final maxBound = dayEndMins > effEnd ? dayEndMins : effEnd;
    final winStart = ((ev.startMin - 90).clamp(0, maxBound - 240) ~/ 60) * 60;
    final winEnd = (effEnd + 90).clamp(winStart + 240, maxBound);
    final span = (winEnd - winStart).clamp(120, maxBound).toDouble();
    final tickStep = (((span / 60.0) / 4.0).ceil().clamp(1, 6)) * 60;
    const miniH = 104.0;
    final dayTimed = controller
        .eventsForDay(day)
        .where(
          (e) => !e.allDay && e.effectiveEndMin > winStart && e.startMin < winEnd,
        )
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
          for (var m = winStart; m <= winEnd; m += tickStep)
            Positioned(
              top: ((m - winStart) / span) * (miniH - 22) + 4,
              left: 0,
              right: 0,
              child: Row(
                children: [
                  SizedBox(
                    width: 36,
                    child: Text(
                      formatMinutes(m),
                      style: TextStyle(
                        fontSize: 9.5,
                        color: pal.textMuted,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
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
                final rawCe = ne.effectiveEndMin.clamp(winStart, winEnd);
                final minCe = cs + 15 < winEnd ? cs + 15 : winEnd;
                final ce = rawCe < minCe ? minCe : rawCe;
                final top = ((cs - winStart) / span) * (miniH - 22) + 4;
                final h = (((ce - cs) / span) * (miniH - 22)).clamp(18.0, 90.0);
                final isSelf = ne.id == ev.id;
                final ncc = pal.cardStyled(
                  ne.color,
                  prefs.cardStyle,
                  solidAccent: ne.solidAccent,
                );
                final nClassicCc = pal.card(ne.color);
                final solid = prefs.cardStyle.isSolidFor(ne.solidAccent);
                final pill = isSelf
                    ? pal.liquidPillColors(
                        ne.color,
                        prefs.cardStyle,
                        solidAccent: ne.solidAccent,
                      )
                    : null;
                final radius = prefs.cardRadius(6.0);
                final fill = isSelf
                    ? (ne.striped
                        ? stripedCardBg(
                            cc: ncc,
                            isSolid: solid,
                            dark: pal.dark,
                          )
                        : pill!.bg)
                    : (ne.striped
                        ? stripedCardBg(
                            cc: ncc,
                            isSolid: solid,
                            dark: pal.dark,
                          )
                        : ncc.bg.withValues(alpha: 0.72));
                final fg = isSelf
                    ? (ne.striped
                        ? stripedCardTitleColor(
                            classicCc: nClassicCc,
                            cc: ncc,
                            isSolid: solid,
                          )
                        : pill!.fg)
                    : (ne.striped
                        ? stripedCardTitleColor(
                            classicCc: nClassicCc,
                            cc: ncc,
                            isSolid: solid,
                          ).withValues(alpha: 0.8)
                        : ncc.title.withValues(alpha: 0.75));
                return Positioned(
                  top: top,
                  left: 40,
                  right: 2,
                  height: h,
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(radius),
                    child: Stack(
                      alignment: Alignment.centerLeft,
                      children: [
                        Positioned.fill(child: ColoredBox(color: fill)),
                        if (ne.striped)
                          Positioned.fill(
                            child: CustomPaint(
                              painter: DiagonalStripesPainter(
                                stripeColor: solid
                                    ? ncc.bg.withValues(alpha: 0.28)
                                    : ncc.bar.withValues(
                                        alpha: pal.dark ? 0.22 : 0.14,
                                      ),
                              ),
                            ),
                          ),
                        Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 8),
                          child: Text(
                            ne.title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: fg,
                            ),
                          ),
                        ),
                      ],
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
    double iconOpacity = 1.0,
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
                  child: Icon(
                    icon,
                    size: 12,
                    color: pal.textMuted.withValues(alpha: iconOpacity),
                  ),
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

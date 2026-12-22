import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// 待办抽屉底卡（新增、勾选同步、一键排入空闲日程、左滑删除）。
class Day0TodoSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const Day0TodoSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<Day0TodoSheet> createState() => _Day0TodoSheetState();
}

class _Day0TodoSheetState extends State<Day0TodoSheet> {
  final _ctrl = TextEditingController();

  @override
  void dispose() {
    _ctrl.dispose();
    super.dispose();
  }

  void _add() {
    final text = _ctrl.text.trim();
    if (text.isEmpty) return;
    HapticFeedback.lightImpact();
    widget.controller.addTodo(text);
    _ctrl.clear();
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final txt = widget.txt;
    final viewInsets = MediaQuery.viewInsetsOf(context).bottom;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final todos = widget.controller.todos;
        return Container(
          height: MediaQuery.sizeOf(context).height * 0.72,
          padding: EdgeInsets.fromLTRB(
            18,
            12,
            18,
            viewInsets > 0 ? viewInsets + 10 : bottomSafe + 16,
          ),
          decoration: BoxDecoration(
            color: pal.bgElevated,
            borderRadius: const BorderRadius.vertical(top: Radius.circular(26)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Center(
                child: Container(
                  width: 36,
                  height: 4,
                  margin: const EdgeInsets.only(bottom: 12),
                  decoration: BoxDecoration(
                    color: pal.border,
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
              ),
              Text(
                '${txt.todos} · ${widget.controller.pendingTodoCount}',
                style: TextStyle(
                  fontSize: 17,
                  fontWeight: FontWeight.w700,
                  color: pal.textPrimary,
                ),
              ),
              const SizedBox(height: 12),
              Row(
                children: [
                  Expanded(
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 12,
                        vertical: 8,
                      ),
                      decoration: BoxDecoration(
                        color: pal.bgPill,
                        borderRadius: BorderRadius.circular(12),
                      ),
                      child: TextField(
                        controller: _ctrl,
                        style: TextStyle(fontSize: 14, color: pal.textPrimary),
                        decoration: InputDecoration(
                          hintText: txt.todoPlaceholder,
                          hintStyle: TextStyle(
                            fontSize: 14,
                            color: pal.textMuted,
                          ),
                          border: InputBorder.none,
                          isDense: true,
                          contentPadding: EdgeInsets.zero,
                        ),
                        onSubmitted: (_) => _add(),
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  GestureDetector(
                    onTap: _add,
                    child: Container(
                      width: 38,
                      height: 38,
                      decoration: BoxDecoration(
                        color: pal.textPrimary,
                        borderRadius: BorderRadius.circular(12),
                      ),
                      child: Icon(
                        Icons.add_rounded,
                        size: 20,
                        color: pal.bgWindow,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 12),
              Expanded(
                child: ListView.separated(
                  physics: const BouncingScrollPhysics(),
                  itemCount: todos.length,
                  separatorBuilder: (_, _) => const SizedBox(height: 6),
                  itemBuilder: (context, idx) {
                    final t = todos[idx];
                    final cc = pal.cardStyled(
                      t.color,
                      widget.controller.prefs.cardStyle,
                    );
                    return Dismissible(
                      key: ValueKey(t.id),
                      direction: DismissDirection.endToStart,
                      onDismissed: (_) => widget.controller.deleteTodo(t.id),
                      background: Container(
                        alignment: Alignment.centerRight,
                        padding: const EdgeInsets.only(right: 16),
                        decoration: BoxDecoration(
                          color: pal.nowRed.withValues(alpha: 0.16),
                          borderRadius: BorderRadius.circular(12),
                        ),
                        child: Icon(
                          Icons.delete_outline_rounded,
                          color: pal.nowRed,
                        ),
                      ),
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 10,
                        ),
                        decoration: BoxDecoration(
                          color: pal.bgSidebar,
                          borderRadius: BorderRadius.circular(12),
                          border: Border.all(
                            color: pal.border.withValues(alpha: 0.7),
                          ),
                        ),
                        child: Row(
                          children: [
                            GestureDetector(
                              onTap: () {
                                HapticFeedback.selectionClick();
                                widget.controller.toggleTodo(t.id);
                              },
                              child: Container(
                                width: 20,
                                height: 20,
                                decoration: BoxDecoration(
                                  shape: BoxShape.circle,
                                  color: t.completed
                                      ? cc.bar
                                      : Colors.transparent,
                                  border: Border.all(color: cc.bar, width: 1.6),
                                ),
                                child: t.completed
                                    ? const Icon(
                                        Icons.check_rounded,
                                        size: 13,
                                        color: Colors.white,
                                      )
                                    : null,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Text(
                                t.title,
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w500,
                                  color: t.completed
                                      ? pal.textMuted
                                      : pal.textPrimary,
                                  decoration: t.completed
                                      ? TextDecoration.lineThrough
                                      : null,
                                ),
                              ),
                            ),
                            if (!t.completed)
                              GestureDetector(
                                onTap: t.scheduledEventId != null
                                    ? null
                                    : () {
                                        HapticFeedback.lightImpact();
                                        widget.controller.scheduleTodoAuto(t.id);
                                      },
                                child: Container(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 9,
                                    vertical: 4,
                                  ),
                                  decoration: BoxDecoration(
                                    color: t.scheduledEventId != null
                                        ? cc.bg
                                        : pal.bgPill,
                                    borderRadius: BorderRadius.circular(999),
                                  ),
                                  child: Text(
                                    t.scheduledEventId != null
                                        ? txt.scheduled
                                        : txt.schedule,
                                    style: TextStyle(
                                      fontSize: 11,
                                      fontWeight: FontWeight.w600,
                                      color: t.scheduledEventId != null
                                          ? cc.title
                                          : pal.textSecondary,
                                    ),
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
        );
      },
    );
  }
}

/// 极速离线日程搜索底卡。
class Day0SearchSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const Day0SearchSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  State<Day0SearchSheet> createState() => _Day0SearchSheetState();
}

class _Day0SearchSheetState extends State<Day0SearchSheet> {
  final _ctrl = TextEditingController();
  String _query = '';

  @override
  void dispose() {
    _ctrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final txt = widget.txt;
    final q = _query.trim().toLowerCase();
    final hits = q.isEmpty
        ? widget.controller.visibleEvents.take(12).toList()
        : widget.controller.visibleEvents
              .where(
                (e) =>
                    e.title.toLowerCase().contains(q) ||
                    e.notes.toLowerCase().contains(q),
              )
              .toList();

    return Container(
      height: MediaQuery.sizeOf(context).height * 0.72,
      padding: const EdgeInsets.fromLTRB(18, 12, 18, 16),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: const BorderRadius.vertical(top: Radius.circular(26)),
      ),
      child: Column(
        children: [
          Container(
            width: 36,
            height: 4,
            margin: const EdgeInsets.only(bottom: 12),
            decoration: BoxDecoration(
              color: pal.border,
              borderRadius: BorderRadius.circular(999),
            ),
          ),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(14),
            ),
            child: Row(
              children: [
                Icon(Icons.search_rounded, size: 18, color: pal.textMuted),
                const SizedBox(width: 8),
                Expanded(
                  child: TextField(
                    controller: _ctrl,
                    autofocus: true,
                    style: TextStyle(fontSize: 15, color: pal.textPrimary),
                    decoration: InputDecoration(
                      hintText: txt.search,
                      hintStyle: TextStyle(fontSize: 15, color: pal.textMuted),
                      border: InputBorder.none,
                      isDense: true,
                      contentPadding: EdgeInsets.zero,
                    ),
                    onChanged: (v) => setState(() => _query = v),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: ListView.separated(
              physics: const BouncingScrollPhysics(),
              itemCount: hits.length,
              separatorBuilder: (_, _) => const SizedBox(height: 6),
              itemBuilder: (context, idx) {
                final ev = hits[idx];
                final cc = pal.cardStyled(
                  ev.color,
                  widget.controller.prefs.cardStyle,
                );
                return GestureDetector(
                  onTap: () {
                    HapticFeedback.selectionClick();
                    Navigator.of(context).pop();
                    widget.controller.selectDate(ev.startDate);
                    widget.controller.openPeek(ev, ev.startDate);
                  },
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 10,
                    ),
                    decoration: BoxDecoration(
                      color: pal.bgSidebar,
                      borderRadius: BorderRadius.circular(12),
                    ),
                    child: Row(
                      children: [
                        Container(
                          width: 3.5,
                          height: 28,
                          decoration: BoxDecoration(
                            color: cc.bar,
                            borderRadius: BorderRadius.circular(999),
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                ev.title,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w600,
                                  color: pal.textPrimary,
                                ),
                              ),
                              Text(
                                '${txt.fullDayPill(ev.startDate)} · ${ev.allDay ? txt.allDay : ev.timeRangeLabel}',
                                style: TextStyle(
                                  fontSize: 11.5,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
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
    );
  }
}

import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/event_card_visuals.dart';

/// 极速离线日程与待办全局搜索底卡（支持 10 色 / 混合 / 斜纹 / 直角 / 场景图标与等宽数字排版）。
class Day0SearchSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(CalendarEvent ev, DateTime day)? onJumpToEvent;

  const Day0SearchSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.onJumpToEvent,
  });

  @override
  State<Day0SearchSheet> createState() => _Day0SearchSheetState();
}

class _Day0SearchSheetState extends State<Day0SearchSheet> {
  final _ctrl = TextEditingController();
  String _query = '';

  static Color _swatchCheckColor(CalendarColor col, Color swatchFill) {
    if (col == CalendarColor.sun) return const Color(0xFF1C1E24);
    return swatchFill.computeLuminance() > 0.48
        ? const Color(0xFF1C1E24)
        : Colors.white;
  }

  @override
  void dispose() {
    _ctrl.dispose();
    super.dispose();
  }

  CalendarEvent? _linkedEvent(TodoItem todo) {
    final evId = todo.scheduledEventId;
    if (evId == null) return null;
    for (final ev in widget.controller.events) {
      if (ev.id == evId) return ev;
    }
    return null;
  }

  void _jumpToEvent(BuildContext context, CalendarEvent ev) {
    FocusManager.instance.primaryFocus?.unfocus();
    Navigator.of(context).pop();
    if (widget.onJumpToEvent != null) {
      widget.onJumpToEvent!(ev, ev.startDate);
    } else {
      widget.controller.selectDate(ev.startDate);
      widget.controller.openPeek(ev, ev.startDate);
    }
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final txt = widget.txt;
    final reduce = day0ReduceMotion(context);
    final screenH = MediaQuery.sizeOf(context).height;
    final viewInsets = MediaQuery.viewInsetsOf(context).bottom;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final prefs = widget.controller.prefs;
        final lang = prefs.lang;
        final q = _query.trim().toLowerCase();

        final List<CalendarEvent> eventHits;
        if (q.isEmpty) {
          final sorted = List<CalendarEvent>.from(
            widget.controller.visibleEvents,
          )..sort((a, b) {
              final cd = dateOnly(a.startDate).compareTo(dateOnly(b.startDate));
              if (cd != 0) return cd;
              return a.startMin.compareTo(b.startMin);
            });
          eventHits = sorted.take(12).toList();
        } else {
          eventHits = widget.controller.visibleEvents
              .where(
                (e) =>
                    e.title.toLowerCase().contains(q) ||
                    e.notes.toLowerCase().contains(q),
              )
              .toList()
            ..sort((a, b) {
              final cd = dateOnly(a.startDate).compareTo(dateOnly(b.startDate));
              if (cd != 0) return cd;
              return a.startMin.compareTo(b.startMin);
            });
        }

        final List<TodoItem> todoHits = q.isEmpty
            ? widget.controller.todos
                  .where((t) => !t.completed)
                  .take(6)
                  .toList()
            : widget.controller.todos
                  .where(
                    (t) =>
                        t.title.toLowerCase().contains(q) ||
                        t.notes.toLowerCase().contains(q),
                  )
                  .toList();

        final availH = math.max(screenH - viewInsets - 24.0, 220.0);
        final sheetH = math.min(screenH * 0.78, availH);
        final hasAny = eventHits.isNotEmpty || todoHits.isNotEmpty;

        return AnimatedPadding(
          duration: reduce ? Duration.zero : const Duration(milliseconds: 160),
          curve: kDay0CurveOut,
          padding: EdgeInsets.only(bottom: viewInsets),
          child: Container(
            height: sheetH,
            decoration: BoxDecoration(
              color: pal.bgElevated,
              borderRadius: const BorderRadius.vertical(
                top: Radius.circular(26),
              ),
            ),
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(18, 12, 18, 12),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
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
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 9,
                        ),
                        decoration: BoxDecoration(
                          color: pal.bgPill,
                          borderRadius: BorderRadius.circular(14),
                        ),
                        child: Row(
                          children: [
                            Icon(
                              Icons.search_rounded,
                              size: 18,
                              color: pal.textMuted,
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: TextField(
                                controller: _ctrl,
                                autofocus: true,
                                style: TextStyle(
                                  fontSize: 15,
                                  color: pal.textPrimary,
                                ),
                                decoration: InputDecoration(
                                  hintText: txt.search,
                                  hintStyle: TextStyle(
                                    fontSize: 15,
                                    color: pal.textMuted,
                                  ),
                                  border: InputBorder.none,
                                  isDense: true,
                                  contentPadding: EdgeInsets.zero,
                                ),
                                onChanged: (v) => setState(() => _query = v),
                              ),
                            ),
                            if (_query.isNotEmpty) ...[
                              const SizedBox(width: 6),
                              GestureDetector(
                                behavior: HitTestBehavior.opaque,
                                onTap: () {
                                  HapticFeedback.selectionClick();
                                  _ctrl.clear();
                                  setState(() => _query = '');
                                },
                                child: Icon(
                                  Icons.close_rounded,
                                  size: 17,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
                Divider(
                  height: 1,
                  thickness: 1,
                  color: pal.border.withValues(alpha: 0.45),
                ),
                Expanded(
                  child: !hasAny
                      ? Center(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Icon(
                                Icons.search_off_rounded,
                                size: 28,
                                color: pal.textMuted.withValues(alpha: 0.55),
                              ),
                              const SizedBox(height: 6),
                              Text(
                                lang == AppLang.zh ? '无匹配结果' : '一致する項目なし',
                                style: TextStyle(
                                  fontSize: 13,
                                  fontWeight: FontWeight.w500,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
                          ),
                        )
                      : ListView(
                          physics: const BouncingScrollPhysics(),
                          keyboardDismissBehavior:
                              ScrollViewKeyboardDismissBehavior.onDrag,
                          padding: EdgeInsets.fromLTRB(
                            18,
                            10,
                            18,
                            viewInsets > 0 ? 12 : bottomSafe + 16,
                          ),
                          children: [
                            if (eventHits.isNotEmpty) ...[
                              _sectionHeader(
                                label: txt.nlTabEvent,
                                count: eventHits.length,
                                pal: pal,
                              ),
                              const SizedBox(height: 6),
                              for (var i = 0; i < eventHits.length; i++) ...[
                                if (i > 0) const SizedBox(height: 6),
                                _buildEventTile(
                                  context: context,
                                  ev: eventHits[i],
                                  pal: pal,
                                  txt: txt,
                                  prefs: prefs,
                                  showNotesSnippet: q.isNotEmpty,
                                ),
                              ],
                            ],
                            if (todoHits.isNotEmpty) ...[
                              if (eventHits.isNotEmpty)
                                const SizedBox(height: 14),
                              _sectionHeader(
                                label: txt.todos,
                                count: todoHits.length,
                                pal: pal,
                              ),
                              const SizedBox(height: 6),
                              for (var i = 0; i < todoHits.length; i++) ...[
                                if (i > 0) const SizedBox(height: 6),
                                _buildTodoTile(
                                  context: context,
                                  todo: todoHits[i],
                                  pal: pal,
                                  txt: txt,
                                  prefs: prefs,
                                  lang: lang,
                                ),
                              ],
                            ],
                          ],
                        ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _sectionHeader({
    required String label,
    required int count,
    required Day0Palette pal,
  }) {
    return Row(
      children: [
        Text(
          label,
          style: TextStyle(
            fontSize: 12,
            fontWeight: FontWeight.w600,
            color: pal.textMuted,
          ),
        ),
        const SizedBox(width: 6),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
          decoration: BoxDecoration(
            color: pal.bgPill,
            borderRadius: BorderRadius.circular(999),
          ),
          child: Text(
            '$count',
            style: TextStyle(
              fontSize: 11,
              fontWeight: FontWeight.w600,
              color: pal.textSecondary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildEventTile({
    required BuildContext context,
    required CalendarEvent ev,
    required Day0Palette pal,
    required UiText txt,
    required AppPrefs prefs,
    required bool showNotesSnippet,
  }) {
    final solid = prefs.cardStyle.isSolidFor(ev.solidAccent);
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
    final cardRadius = prefs.cardRadius(12.0);

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        _jumpToEvent(context, ev);
      },
      child: ClipRRect(
        borderRadius: BorderRadius.circular(cardRadius),
        child: Stack(
          children: [
            Positioned.fill(
              child: ColoredBox(color: pal.bgSidebar),
            ),
            if (isStriped)
              Positioned.fill(
                child: CustomPaint(
                  painter: DiagonalStripesPainter(
                    stripeColor: classicCc.bar.withValues(
                      alpha: pal.dark ? 0.10 : 0.08,
                    ),
                  ),
                ),
              ),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(cardRadius),
                border: Border.all(
                  color: pal.border.withValues(alpha: 0.65),
                ),
              ),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  if (!solid) ...[
                    Container(
                      width: 3.5,
                      height: 30,
                      decoration: BoxDecoration(
                        color: cc.bar,
                        borderRadius: BorderRadius.circular(
                          prefs.cardRadius(999.0),
                        ),
                      ),
                    ),
                    const SizedBox(width: 10),
                    if (evIcon != null) ...[
                      Icon(evIcon, size: 15, color: cc.bar),
                      const SizedBox(width: 6),
                    ],
                  ] else ...[
                    Container(
                      width: 26,
                      height: 26,
                      margin: const EdgeInsets.only(right: 10),
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(
                          prefs.cardRadius(7.0),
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
                          prefs.cardRadius(7.0),
                        ),
                        child: Stack(
                          alignment: Alignment.center,
                          children: [
                            Positioned.fill(child: ColoredBox(color: badgeBg)),
                            if (isStriped)
                              Positioned.fill(
                                child: CustomPaint(
                                  painter: DiagonalStripesPainter(
                                    stripeColor: cc.bg.withValues(alpha: 0.30),
                                  ),
                                ),
                              ),
                            if (evIcon != null)
                              Icon(evIcon, size: 14, color: badgeFg)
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
                  ],
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          ev.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w600,
                            color: pal.textPrimary,
                            decoration: ev.completed
                                ? TextDecoration.lineThrough
                                : null,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Wrap(
                          spacing: 8,
                          runSpacing: 2,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Text(
                              txt.fullDayPill(ev.startDate),
                              style: TextStyle(
                                fontSize: 11.5,
                                color: pal.textMuted,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                            Text(
                              ev.allDay ? txt.allDay : ev.timeRangeLabel,
                              style: TextStyle(
                                fontSize: 11.5,
                                fontWeight: FontWeight.w500,
                                color: pal.textSecondary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                            if (ev.effectivePrepMins > 0)
                              Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Icon(
                                    prepKindIcon(ev.effectivePrepKind),
                                    size: 11.5,
                                    color: pal.textMuted,
                                  ),
                                  const SizedBox(width: 2),
                                  Text(
                                    formatDurationShort(ev.effectivePrepMins),
                                    style: TextStyle(
                                      fontSize: 11,
                                      color: pal.textMuted,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                          ],
                        ),
                        if (showNotesSnippet &&
                            ev.notes.trim().isNotEmpty) ...[
                          const SizedBox(height: 2),
                          Text(
                            ev.notes.trim().replaceAll('\n', ' '),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11.5,
                              color: pal.textMuted,
                            ),
                          ),
                        ],
                      ],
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

  Widget _buildTodoTile({
    required BuildContext context,
    required TodoItem todo,
    required Day0Palette pal,
    required UiText txt,
    required AppPrefs prefs,
    required AppLang lang,
  }) {
    final classicBar = pal.card(todo.color).bar;
    final cc = pal.cardStyled(todo.color, prefs.cardStyle);
    final linkedEv = _linkedEvent(todo);
    final today = widget.controller.today;
    final overdue =
        !todo.completed &&
        todo.dueDate != null &&
        dateOnly(todo.dueDate!).isBefore(today);
    final cardRadius = prefs.cardRadius(12.0);

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        if (linkedEv != null) {
          _jumpToEvent(context, linkedEv);
        } else {
          widget.controller.toggleTodo(todo.id);
        }
      },
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
        decoration: BoxDecoration(
          color: pal.bgSidebar,
          borderRadius: BorderRadius.circular(cardRadius),
          border: Border.all(color: pal.border.withValues(alpha: 0.65)),
        ),
        child: Row(
          children: [
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () {
                HapticFeedback.selectionClick();
                widget.controller.toggleTodo(todo.id);
              },
              child: Container(
                width: 20,
                height: 20,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: todo.completed ? classicBar : Colors.transparent,
                  border: Border.all(color: classicBar, width: 1.7),
                ),
                child: todo.completed
                    ? Icon(
                        Icons.check_rounded,
                        size: 13,
                        color: _swatchCheckColor(todo.color, classicBar),
                      )
                    : null,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    todo.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w600,
                      color: todo.completed ? pal.textMuted : pal.textPrimary,
                      decoration: todo.completed
                          ? TextDecoration.lineThrough
                          : null,
                    ),
                  ),
                  if (todo.priority >= 1 ||
                      todo.dueDate != null ||
                      linkedEv != null) ...[
                    const SizedBox(height: 3),
                    Wrap(
                      spacing: 6,
                      runSpacing: 2,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        if (todo.priority >= 1)
                          Container(
                            width: 6,
                            height: 6,
                            decoration: BoxDecoration(
                              color: todo.priority >= 2
                                  ? pal.nowRed
                                  : pal.card(CalendarColor.amber).bar,
                              shape: BoxShape.circle,
                            ),
                          ),
                        if (todo.dueDate != null)
                          Text(
                            dateOnly(todo.dueDate!) == today
                                ? txt.today
                                : '${todo.dueDate!.month}/${todo.dueDate!.day} ${weekdayShort(todo.dueDate!, lang)}',
                            style: TextStyle(
                              fontSize: 11.5,
                              fontWeight: overdue
                                  ? FontWeight.w600
                                  : FontWeight.w500,
                              color: overdue ? pal.nowRed : pal.textMuted,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        if (linkedEv != null)
                          Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 6,
                              vertical: 1.5,
                            ),
                            decoration: BoxDecoration(
                              color: cc.bg,
                              borderRadius: BorderRadius.circular(
                                prefs.cardRadius(5.0),
                              ),
                            ),
                            child: Text(
                              linkedEv.allDay
                                  ? txt.allDay
                                  : formatMinutes(linkedEv.startMin),
                              style: TextStyle(
                                fontSize: 11,
                                fontWeight: FontWeight.w600,
                                color: cc.title,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          ),
                      ],
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';

/// 待办抽屉底卡（3-Tab 筛选、快速自然语言新建、一键排期/退回、原地手风琴快速编辑、左滑删除，零弹窗嵌套）。
class Day0TodoSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(CalendarEvent ev, DateTime day)? onJumpToEvent;

  const Day0TodoSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.onJumpToEvent,
  });

  @override
  State<Day0TodoSheet> createState() => _Day0TodoSheetState();
}

class _Day0TodoSheetState extends State<Day0TodoSheet> {
  final _quickAddCtrl = TextEditingController();
  final _editNotesCtrl = TextEditingController();
  final _editNotesFocus = FocusNode();

  int _tabIndex = 0; // 0=未完成, 1=今天, 2=已完成
  String? _expandedTodoId;
  String _lastSavedNotes = '';
  Timer? _notesDebounce;

  static DateTime _addDays(DateTime d, int delta) =>
      DateTime(d.year, d.month, d.day + delta);

  static Color _swatchCheckColor(CalendarColor col, Color swatchFill) {
    if (col == CalendarColor.sun) return const Color(0xFF1C1E24);
    return swatchFill.computeLuminance() > 0.48
        ? const Color(0xFF1C1E24)
        : Colors.white;
  }

  @override
  void initState() {
    super.initState();
    _editNotesFocus.addListener(() {
      if (!_editNotesFocus.hasFocus) {
        _flushPendingNotes();
      }
    });
  }

  @override
  void dispose() {
    _notesDebounce?.cancel();
    _notesDebounce = null;
    final pendingId = _expandedTodoId;
    final pendingText = _editNotesCtrl.text.trim();
    final ctrl = widget.controller;
    final dirty = pendingId != null && pendingText != _lastSavedNotes;
    _lastSavedNotes = pendingText;
    _quickAddCtrl.dispose();
    _editNotesCtrl.dispose();
    _editNotesFocus.dispose();
    super.dispose();
    if (dirty) {
      Future.microtask(() {
        final idx = ctrl.todos.indexWhere((t) => t.id == pendingId);
        if (idx < 0) return;
        final cur = ctrl.todos[idx];
        if (cur.notes.trim() == pendingText) return;
        ctrl.upsertTodo(cur.copyWith(notes: pendingText));
      });
    }
  }

  List<DateTime> _visibleWeekDays() {
    final anchor = widget.controller.selectedDate;
    final mon = _addDays(anchor, -(anchor.weekday - 1));
    return List.generate(5, (i) => _addDays(mon, i));
  }

  void _quickAdd() {
    final text = _quickAddCtrl.text.trim();
    if (text.isEmpty) return;
    HapticFeedback.lightImpact();

    if (widget.controller.bridge != null) {
      final res = widget.controller.solveNl(
        input: text,
        visibleDays: _visibleWeekDays(),
        target: NlTargetKind.todo,
      );
      if (res.spec.tokens.isNotEmpty) {
        final cand = (res.spec.time != null && res.candidates.isNotEmpty)
            ? res.candidates.first
            : null;
        widget.controller.commitNl(spec: res.spec, candidate: cand);
        _quickAddCtrl.clear();
        if (_tabIndex == 2) setState(() => _tabIndex = 0);
        return;
      }
    }

    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final todo = TodoItem(
      id: 'todo-$nowMs',
      title: text,
      notes: '',
      dueDate: _tabIndex == 1 ? widget.controller.today : null,
      priority: 0,
      color: CalendarColor.amber,
      createdAtMs: nowMs,
    );
    widget.controller.upsertTodo(todo);
    _quickAddCtrl.clear();
    if (_tabIndex == 2) setState(() => _tabIndex = 0);
  }

  void _flushPendingNotes() {
    _notesDebounce?.cancel();
    _notesDebounce = null;
    final id = _expandedTodoId;
    if (id == null) return;
    final nextNotes = _editNotesCtrl.text.trim();
    if (nextNotes == _lastSavedNotes) return;
    final idx = widget.controller.todos.indexWhere((t) => t.id == id);
    if (idx < 0) return;
    _lastSavedNotes = nextNotes;
    widget.controller.upsertTodo(
      widget.controller.todos[idx].copyWith(notes: nextNotes),
    );
  }

  void _scheduleNotesSave() {
    _notesDebounce?.cancel();
    _notesDebounce = Timer(const Duration(milliseconds: 350), () {
      if (mounted) _flushPendingNotes();
    });
  }

  void _collapseEditor() {
    _flushPendingNotes();
    if (_expandedTodoId != null) {
      FocusManager.instance.primaryFocus?.unfocus();
      setState(() => _expandedTodoId = null);
    }
  }

  void _toggleExpand(TodoItem todo) {
    HapticFeedback.selectionClick();
    if (_expandedTodoId == todo.id) {
      _collapseEditor();
      return;
    }
    _flushPendingNotes();
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _expandedTodoId = todo.id;
      _editNotesCtrl.text = todo.notes;
      _lastSavedNotes = todo.notes.trim();
    });
  }

  CalendarEvent? _linkedEvent(TodoItem todo) {
    final evId = todo.scheduledEventId;
    if (evId == null) return null;
    for (final ev in widget.controller.events) {
      if (ev.id == evId) return ev;
    }
    return null;
  }

  List<TodoItem> _filteredTodos() {
    final today = widget.controller.today;
    final items = widget.controller.todos.where((t) {
      switch (_tabIndex) {
        case 0:
          return !t.completed;
        case 1:
          if (t.completed) return false;
          final dueHit =
              t.dueDate != null && !dateOnly(t.dueDate!).isAfter(today);
          if (dueHit) return true;
          final linked = _linkedEvent(t);
          return linked != null && dateOnly(linked.startDate) == today;
        default:
          return t.completed;
      }
    }).toList();

    items.sort((a, b) {
      if (_tabIndex == 2) {
        return b.createdAtMs.compareTo(a.createdAtMs);
      }
      final cp = b.priority.compareTo(a.priority);
      if (cp != 0) return cp;
      if (a.dueDate != null && b.dueDate != null) {
        final cd = dateOnly(a.dueDate!).compareTo(dateOnly(b.dueDate!));
        if (cd != 0) return cd;
      } else if (a.dueDate != null) {
        return -1;
      } else if (b.dueDate != null) {
        return 1;
      }
      return b.createdAtMs.compareTo(a.createdAtMs);
    });
    return items;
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
        final filtered = _filteredTodos();
        final pending = widget.controller.pendingTodoCount;
        final availH = math.max(screenH - viewInsets - 24.0, 220.0);
        final sheetH = math.min(screenH * 0.78, availH);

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
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                // 吸顶头部：把手 + 标题/待办计数胶囊 + 快捷新建输入框 + 3-Tab 筛选
                Padding(
                  padding: const EdgeInsets.fromLTRB(18, 12, 18, 10),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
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
                      Row(
                        children: [
                          Text(
                            txt.todos,
                            style: TextStyle(
                              fontSize: 18,
                              fontWeight: FontWeight.w700,
                              color: pal.textPrimary,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 8,
                              vertical: 2,
                            ),
                            decoration: BoxDecoration(
                              color: pal.bgPill,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Text(
                              '$pending',
                              style: TextStyle(
                                fontSize: 12,
                                fontWeight: FontWeight.w600,
                                color: pal.textSecondary,
                                fontFeatures: const [
                                  FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      Row(
                        children: [
                          Expanded(
                            child: Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 12,
                                vertical: 9,
                              ),
                              decoration: BoxDecoration(
                                color: pal.bgPill,
                                borderRadius: BorderRadius.circular(12),
                              ),
                              child: TextField(
                                controller: _quickAddCtrl,
                                style: TextStyle(
                                  fontSize: 14,
                                  color: pal.textPrimary,
                                ),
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
                                textInputAction: TextInputAction.done,
                                onSubmitted: (_) => _quickAdd(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          GestureDetector(
                            behavior: HitTestBehavior.opaque,
                            onTap: _quickAdd,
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
                      const SizedBox(height: 10),
                      SlidingSegmentedPill(
                        labels: [txt.todoActive, txt.todoToday, txt.todoDone],
                        selectedIndex: _tabIndex,
                        onSelected: (i) {
                          _flushPendingNotes();
                          setState(() {
                            _tabIndex = i;
                            _expandedTodoId = null;
                          });
                        },
                        pal: pal,
                        height: 34,
                        fontSize: 12.5,
                      ),
                    ],
                  ),
                ),
                Divider(
                  height: 1,
                  thickness: 1,
                  color: pal.border.withValues(alpha: 0.45),
                ),
                // 待办列表
                Expanded(
                  child: filtered.isEmpty
                      ? Center(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Icon(
                                _tabIndex == 2
                                    ? Icons.check_circle_outline_rounded
                                    : Icons.checklist_rounded,
                                size: 28,
                                color: pal.textMuted.withValues(alpha: 0.55),
                              ),
                              const SizedBox(height: 6),
                              Text(
                                _tabIndex == 2
                                    ? txt.todoDone
                                    : (_tabIndex == 1
                                          ? txt.todoToday
                                          : txt.todos),
                                style: TextStyle(
                                  fontSize: 13,
                                  fontWeight: FontWeight.w500,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
                          ),
                        )
                      : ListView.separated(
                          physics: const BouncingScrollPhysics(),
                          padding: EdgeInsets.fromLTRB(
                            18,
                            10,
                            18,
                            (viewInsets > 0 ? 12 : bottomSafe + 16),
                          ),
                          itemCount: filtered.length,
                          separatorBuilder: (_, _) => const SizedBox(height: 8),
                          itemBuilder: (context, idx) => _buildTodoRow(
                            context: context,
                            todo: filtered[idx],
                            pal: pal,
                            txt: txt,
                            prefs: prefs,
                            lang: lang,
                            reduce: reduce,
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

  Widget _buildTodoRow({
    required BuildContext context,
    required TodoItem todo,
    required Day0Palette pal,
    required UiText txt,
    required AppPrefs prefs,
    required AppLang lang,
    required bool reduce,
  }) {
    final cc = pal.cardStyled(todo.color, prefs.cardStyle);
    final classicBar = pal.card(todo.color).bar;
    final linkedEv = _linkedEvent(todo);
    final expanded = _expandedTodoId == todo.id;
    final today = widget.controller.today;
    final overdue =
        !todo.completed &&
        todo.dueDate != null &&
        dateOnly(todo.dueDate!).isBefore(today);
    final radius = prefs.cardRadius(14.0);
    final animDur = reduce ? Duration.zero : kDay0DurationControl;

    String formatDue(DateTime d) {
      final dn = dateOnly(d);
      if (dn == today) return txt.today;
      return '${dn.month}/${dn.day} ${weekdayShort(dn, lang)}';
    }

    String formatScheduledChip(CalendarEvent ev) {
      final d = dateOnly(ev.startDate);
      final timePart = ev.allDay ? txt.allDay : formatMinutes(ev.startMin);
      if (d == today) return timePart;
      return '${d.month}/${d.day} $timePart';
    }

    final hasMeta =
        todo.priority >= 1 || todo.dueDate != null || linkedEv != null;

    return Dismissible(
      key: ValueKey('todo-${todo.id}'),
      direction: DismissDirection.endToStart,
      onDismissed: (_) {
        if (_expandedTodoId == todo.id) {
          _notesDebounce?.cancel();
          _expandedTodoId = null;
        }
        HapticFeedback.mediumImpact();
        widget.controller.deleteTodo(todo.id, deleteLinkedEvent: true);
      },
      background: Container(
        alignment: Alignment.centerRight,
        padding: const EdgeInsets.only(right: 18),
        decoration: BoxDecoration(
          color: pal.nowRed.withValues(alpha: 0.16),
          borderRadius: BorderRadius.circular(radius),
        ),
        child: Icon(Icons.delete_outline_rounded, color: pal.nowRed),
      ),
      child: AnimatedContainer(
        duration: animDur,
        curve: kDay0CurveOut,
        decoration: BoxDecoration(
          color: pal.bgSidebar,
          borderRadius: BorderRadius.circular(radius),
          border: Border.all(
            color: expanded
                ? classicBar.withValues(alpha: 0.45)
                : pal.border.withValues(alpha: 0.7),
          ),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            // 主行（点击整行切换原地手风琴展开）
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => _toggleExpand(todo),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(10, 10, 10, 10),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.center,
                  children: [
                    // 左侧完成勾选圆环
                    GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        widget.controller.toggleTodo(todo.id);
                      },
                      child: SizedBox(
                        width: 28,
                        height: 28,
                        child: Center(
                          child: Container(
                            width: 20,
                            height: 20,
                            decoration: BoxDecoration(
                              shape: BoxShape.circle,
                              color: todo.completed
                                  ? classicBar
                                  : Colors.transparent,
                              border: Border.all(color: classicBar, width: 1.7),
                            ),
                            child: todo.completed
                                ? Icon(
                                    Icons.check_rounded,
                                    size: 13,
                                    color: _swatchCheckColor(
                                      todo.color,
                                      classicBar,
                                    ),
                                  )
                                : null,
                          ),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    // 中间标题 + 元数据行（零 `·` 拼接）
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            todo.title,
                            maxLines: expanded ? 3 : 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 14,
                              fontWeight: FontWeight.w600,
                              color: todo.completed
                                  ? pal.textMuted
                                  : pal.textPrimary,
                              decoration: todo.completed
                                  ? TextDecoration.lineThrough
                                  : null,
                            ),
                          ),
                          if (hasMeta) ...[
                            const SizedBox(height: 4),
                            Wrap(
                              spacing: 6,
                              runSpacing: 4,
                              crossAxisAlignment: WrapCrossAlignment.center,
                              children: [
                                if (todo.priority >= 1)
                                  Container(
                                    width: 6.5,
                                    height: 6.5,
                                    decoration: BoxDecoration(
                                      color: todo.priority >= 2
                                          ? pal.nowRed
                                          : pal.card(CalendarColor.amber).bar,
                                      shape: BoxShape.circle,
                                    ),
                                  ),
                                if (todo.dueDate != null)
                                  Text(
                                    formatDue(todo.dueDate!),
                                    style: TextStyle(
                                      fontSize: 11.5,
                                      fontWeight: overdue
                                          ? FontWeight.w600
                                          : FontWeight.w500,
                                      color: overdue
                                          ? pal.nowRed
                                          : pal.textMuted,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                if (linkedEv != null)
                                  GestureDetector(
                                    behavior: HitTestBehavior.opaque,
                                    onTap: () {
                                      HapticFeedback.selectionClick();
                                      _flushPendingNotes();
                                      Navigator.of(context).pop();
                                      if (widget.onJumpToEvent != null) {
                                        widget.onJumpToEvent!(
                                          linkedEv,
                                          linkedEv.startDate,
                                        );
                                      } else {
                                        widget.controller.selectDate(
                                          linkedEv.startDate,
                                        );
                                        widget.controller.openPeek(
                                          linkedEv,
                                          linkedEv.startDate,
                                        );
                                      }
                                    },
                                    child: Container(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 6,
                                        vertical: 2,
                                      ),
                                      decoration: BoxDecoration(
                                        color: cc.bg,
                                        borderRadius: BorderRadius.circular(
                                          prefs.cardRadius(6.0),
                                        ),
                                      ),
                                      child: Row(
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                          Icon(
                                            Icons.schedule_rounded,
                                            size: 11,
                                            color: cc.title,
                                          ),
                                          const SizedBox(width: 3),
                                          Text(
                                            formatScheduledChip(linkedEv),
                                            style: TextStyle(
                                              fontSize: 11,
                                              fontWeight: FontWeight.w600,
                                              color: cc.title,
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
                            ),
                          ],
                        ],
                      ),
                    ),
                    // 右侧排期 / 退回待办动作胶囊
                    if (!todo.completed) ...[
                      const SizedBox(width: 8),
                      if (linkedEv == null)
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            HapticFeedback.lightImpact();
                            _flushPendingNotes();
                            widget.controller.scheduleTodoAuto(todo.id);
                          },
                          child: Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 9,
                              vertical: 5,
                            ),
                            decoration: BoxDecoration(
                              color: pal.bgPill,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Text(
                              txt.schedule,
                              style: TextStyle(
                                fontSize: 11.5,
                                fontWeight: FontWeight.w600,
                                color: pal.textSecondary,
                              ),
                            ),
                          ),
                        )
                      else
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            HapticFeedback.lightImpact();
                            widget.controller.unscheduleTodo(todo.id);
                          },
                          child: Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 8,
                              vertical: 5,
                            ),
                            decoration: BoxDecoration(
                              color: pal.bgPill,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Icon(
                                  Icons.undo_rounded,
                                  size: 12.5,
                                  color: pal.textSecondary,
                                ),
                                const SizedBox(width: 3),
                                Text(
                                  txt.unschedule,
                                  style: TextStyle(
                                    fontSize: 11,
                                    fontWeight: FontWeight.w600,
                                    color: pal.textSecondary,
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
            // 原地手风琴快速编辑区（零嵌套弹窗）
            AnimatedCrossFade(
              duration: animDur,
              sizeCurve: kDay0CurveOut,
              crossFadeState: expanded
                  ? CrossFadeState.showSecond
                  : CrossFadeState.showFirst,
              firstChild: const SizedBox.shrink(),
              secondChild: expanded
                  ? _buildInlineEditor(
                      todo: todo,
                      pal: pal,
                      txt: txt,
                      prefs: prefs,
                      lang: lang,
                    )
                  : const SizedBox.shrink(),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildInlineEditor({
    required TodoItem todo,
    required Day0Palette pal,
    required UiText txt,
    required AppPrefs prefs,
    required AppLang lang,
  }) {
    final today = widget.controller.today;
    final tomorrow = _addDays(today, 1);
    final prioLabels = lang == AppLang.zh
        ? const ['普通', '重要', '紧急']
        : const ['通常', '重要', '緊急'];
    final dueOptions = <(String, DateTime?)>[
      (txt.today, today),
      (lang == AppLang.zh ? '明天' : '明日', tomorrow),
      (lang == AppLang.zh ? '无' : 'なし', null),
    ];

    bool dueMatches(DateTime? target) {
      if (target == null) return todo.dueDate == null;
      return todo.dueDate != null && dateOnly(todo.dueDate!) == target;
    }

    final row1 = CalendarColor.values.sublist(0, 5);
    final row2 = CalendarColor.values.sublist(5, 10);

    Widget colorRow(List<CalendarColor> cols) {
      return Row(
        children: [
          for (final col in cols)
            Expanded(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  _flushPendingNotes();
                  final latestNotes = _editNotesCtrl.text.trim();
                  _lastSavedNotes = latestNotes;
                  widget.controller.upsertTodo(
                    todo.copyWith(color: col, notes: latestNotes),
                  );
                },
                child: SizedBox(
                  height: 32,
                  child: Center(
                    child: Builder(
                      builder: (_) {
                        final fill = pal.cardStyled(col, prefs.cardStyle).bar;
                        final isSel = todo.color == col;
                        return Container(
                          width: 24,
                          height: 24,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: fill,
                            shape: BoxShape.circle,
                            border: isSel
                                ? Border.all(
                                    color: pal.textPrimary.withValues(
                                      alpha: 0.32,
                                    ),
                                    width: 1.6,
                                  )
                                : null,
                          ),
                          child: isSel
                              ? Icon(
                                  Icons.check_rounded,
                                  size: 14,
                                  color: _swatchCheckColor(col, fill),
                                )
                              : null,
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    }

    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Divider(
            height: 1,
            thickness: 1,
            color: pal.border.withValues(alpha: 0.55),
          ),
          const SizedBox(height: 10),
          // 截止日快捷芯片（今天 / 明天 / 无）
          Row(
            children: [
              for (var i = 0; i < dueOptions.length; i++) ...[
                if (i > 0) const SizedBox(width: 6),
                Expanded(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: () {
                      HapticFeedback.selectionClick();
                      _flushPendingNotes();
                      final latestNotes = _editNotesCtrl.text.trim();
                      _lastSavedNotes = latestNotes;
                      final d = dueOptions[i].$2;
                      widget.controller.upsertTodo(
                        todo.copyWith(
                          dueDate: d,
                          clearDueDate: d == null,
                          notes: latestNotes,
                        ),
                      );
                    },
                    child: Container(
                      height: 30,
                      alignment: Alignment.center,
                      decoration: BoxDecoration(
                        color: dueMatches(dueOptions[i].$2)
                            ? pal.textPrimary
                            : pal.bgPill,
                        borderRadius: BorderRadius.circular(9),
                      ),
                      child: Text(
                        dueOptions[i].$1,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w600,
                          color: dueMatches(dueOptions[i].$2)
                              ? pal.bgWindow
                              : pal.textSecondary,
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ],
          ),
          const SizedBox(height: 8),
          // 优先级三段切换
          SlidingSegmentedPill(
            labels: prioLabels,
            selectedIndex: todo.priority.clamp(0, 2),
            onSelected: (p) {
              _flushPendingNotes();
              final latestNotes = _editNotesCtrl.text.trim();
              _lastSavedNotes = latestNotes;
              widget.controller.upsertTodo(
                todo.copyWith(priority: p, notes: latestNotes),
              );
            },
            pal: pal,
            height: 30,
            fontSize: 11.5,
          ),
          const SizedBox(height: 8),
          // 2×5 十色选择器
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
            decoration: BoxDecoration(
              color: pal.bgElevated,
              borderRadius: BorderRadius.circular(11),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                colorRow(row1),
                const SizedBox(height: 4),
                colorRow(row2),
              ],
            ),
          ),
          const SizedBox(height: 8),
          // 备注内联输入框（防抖自动保存 + 失焦/提交立即落盘）
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
            decoration: BoxDecoration(
              color: pal.bgElevated,
              borderRadius: BorderRadius.circular(10),
            ),
            child: TextField(
              controller: _editNotesCtrl,
              focusNode: _editNotesFocus,
              minLines: 1,
              maxLines: 3,
              style: TextStyle(fontSize: 13, color: pal.textPrimary),
              decoration: InputDecoration(
                hintText: txt.notesPlaceholder,
                hintStyle: TextStyle(fontSize: 13, color: pal.textMuted),
                border: InputBorder.none,
                isDense: true,
                contentPadding: EdgeInsets.zero,
              ),
              onChanged: (_) => _scheduleNotesSave(),
              onSubmitted: (_) => _flushPendingNotes(),
            ),
          ),
        ],
      ),
    );
  }
}

import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// 复刻 Calico 手机端新建抽屉 + Day0 自然语言约束引擎二合一：
/// - 顶部 `×` / 珊瑚橙 `↑` 提交圆钮 + 竖色条无边框大字输入框
/// - 0ms 实时自然语言识别：带虚线词条、硬 `●` ↔ 软 `◎` 光晕切换、+30m 准备/收尾、微型周热力缩略图
/// - 双列大号时间（点击原地展开 iOS 滚轮时间选择器）
/// - `15m | 30m | 1h | 全天` 分段胶囊（手指按住左右滑扫原地展开 Haptic 机械刻度尺拨盘）
class Day0ComposerSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final CalendarEvent? editing;
  final DateTime initialDate;
  final int initialStartMin;
  final int initialEndMin;
  final String? initialNlQuery;

  const Day0ComposerSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.editing,
    required this.initialDate,
    required this.initialStartMin,
    required this.initialEndMin,
    this.initialNlQuery,
  });

  @override
  State<Day0ComposerSheet> createState() => _Day0ComposerSheetState();
}

class _Day0ComposerSheetState extends State<Day0ComposerSheet> {
  late final TextEditingController _titleCtrl;
  late final TextEditingController _notesCtrl;

  late DateTime _date;
  late int _startMin;
  late int _endMin;
  late bool _allDay;
  late CalendarColor _color;
  late Recurrence _recurrence;
  late bool _secondary;

  // Inline iOS 时间滚轮展开状态：0=关闭，1=调开始，2=调结束
  int _wheelMode = 0;

  // 机械刻度尺滑动拨盘状态（按住时长胶囊左右滑扫）
  bool _rulerScrubbing = false;
  double _rulerOriginX = 0;
  int _rulerOriginDur = 60;

  // 自然语言实时求解结果与硬/软约束覆盖
  ParsedSchedule? _nlSpec;
  List<SlotCandidate> _nlCands = [];
  bool? _daySoftOverride;
  bool? _timeSoftOverride;
  int? _prepOverride;
  bool _hasPrepOverride = false;
  int? _followupOverride;
  bool _hasFollowupOverride = false;
  bool _manualColorPicked = false;

  bool get _isEdit => widget.editing != null;

  @override
  void initState() {
    super.initState();
    final e = widget.editing;
    _titleCtrl = TextEditingController(
      text: e?.title ?? widget.initialNlQuery ?? '',
    );
    _notesCtrl = TextEditingController(text: e?.notes ?? '');
    _date = dateOnly(e?.startDate ?? widget.initialDate);
    _startMin = e?.startMin ?? widget.initialStartMin;
    _endMin = e?.endMin ?? widget.initialEndMin;
    _allDay = e?.allDay ?? false;
    _color = e?.color ?? CalendarColor.mint;
    _recurrence = e?.recurrence ?? Recurrence.none;
    _secondary = e?.secondary ?? false;
    _titleCtrl.addListener(_onTitleChanged);
    if (!_isEdit && _titleCtrl.text.trim().isNotEmpty) {
      _refreshNl();
    }
  }

  @override
  void dispose() {
    _titleCtrl.removeListener(_onTitleChanged);
    _titleCtrl.dispose();
    _notesCtrl.dispose();
    super.dispose();
  }

  void _onTitleChanged() {
    if (_isEdit) return;
    _daySoftOverride = null;
    _timeSoftOverride = null;
    _prepOverride = null;
    _hasPrepOverride = false;
    _followupOverride = null;
    _hasFollowupOverride = false;
    _refreshNl();
  }

  List<DateTime> _heatmapDays() {
    final anchor = _nlSpec?.date ?? widget.controller.selectedDate;
    final mon = anchor.subtract(Duration(days: anchor.weekday - 1));
    return List.generate(5, (i) => mon.add(Duration(days: i)));
  }

  void _refreshNl() {
    final raw = _titleCtrl.text.trim();
    if (raw.isEmpty) {
      setState(() {
        _nlSpec = null;
        _nlCands = [];
      });
      return;
    }
    final days = _heatmapDays();
    final res = widget.controller.solveNl(
      input: raw,
      visibleDays: days,
      daySoft: _daySoftOverride,
      timeSoft: _timeSoftOverride,
      prepMins: _prepOverride,
      hasPrepOverride: _hasPrepOverride,
      followupMins: _followupOverride,
      hasFollowupOverride: _hasFollowupOverride,
      color: _manualColorPicked ? _color : null,
    );
    setState(() {
      _nlSpec = res.spec;
      _nlCands = res.candidates;
      if (!_manualColorPicked && res.spec.tokens.isNotEmpty) {
        _color = res.spec.color;
      }
      if (res.spec.date != null) _date = res.spec.date!;
      if (res.spec.time != null && res.spec.time!['type'] == 'exact') {
        _startMin = (res.spec.time!['value'] as num).toInt();
        _endMin = (_startMin + res.spec.durationMins).clamp(15, 24 * 60);
      } else if (res.spec.tokens.any((t) => t.kind == 'duration')) {
        _endMin = (_startMin + res.spec.durationMins).clamp(15, 24 * 60);
      }
      if (res.spec.recurrence.isRecurring) {
        _recurrence = res.spec.recurrence;
      }
    });
  }

  bool get _hasNlTokens =>
      !_isEdit && _nlSpec != null && _nlSpec!.tokens.isNotEmpty;

  int get _durationMins => (_endMin - _startMin).clamp(15, 8 * 60);

  void _setDuration(int mins) {
    final d = mins.clamp(15, 8 * 60);
    setState(() {
      _allDay = false;
      _endMin = (_startMin + d).clamp(_startMin + 15, 24 * 60);
    });
  }

  void _submit() {
    final c = widget.controller;
    final rawTitle = _titleCtrl.text.trim();

    // 若触发自然语言约束且存在模糊/多候选（含准备/收尾块）：直接进入时间轴候选落位态
    if (_hasNlTokens && _nlCands.isNotEmpty) {
      final exactPerfect =
          _nlSpec!.isExactSingle &&
          _nlCands.length == 1 &&
          _nlCands.first.tier == CandidateTier.perfect;
      if (exactPerfect) {
        HapticFeedback.mediumImpact();
        c.commitNlCandidate(_nlCands.first, spec: _nlSpec);
        Navigator.of(context).pop();
        return;
      }
      HapticFeedback.lightImpact();
      c.enterNlPicking(
        query: rawTitle,
        spec: _nlSpec!,
        candidates: _nlCands,
      );
      Navigator.of(context).pop();
      return;
    }

    final title = rawTitle.isEmpty ? widget.txt.untitled : rawTitle;
    final ev = CalendarEvent(
      id: widget.editing?.id ?? 'ev-${DateTime.now().millisecondsSinceEpoch}',
      title: title,
      notes: _notesCtrl.text.trim(),
      startDate: _date,
      endDate: _date,
      allDay: _allDay,
      startMin: _startMin,
      endMin: _endMin,
      color: _color,
      recurrence: _recurrence,
      todoId: widget.editing?.todoId,
      completed: widget.editing?.completed ?? false,
      secondary: _secondary,
    );
    HapticFeedback.mediumImpact();
    c.upsertEvent(ev);
    c.selectDate(_date);
    Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) {
    final pal = widget.pal;
    final txt = widget.txt;
    final ccSel = pal.cardStyled(_color, widget.controller.prefs.cardStyle);
    final viewInsets = MediaQuery.viewInsetsOf(context).bottom;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    return Container(
      margin: const EdgeInsets.only(top: 52),
      padding: EdgeInsets.only(bottom: math.max(viewInsets, bottomSafe)),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: const BorderRadius.vertical(top: Radius.circular(28)),
      ),
      child: SingleChildScrollView(
        physics: const BouncingScrollPhysics(),
        padding: const EdgeInsets.fromLTRB(20, 14, 20, 20),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            // 1. 顶部操作行（左 ×，右珊瑚橙 ↑）
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                GestureDetector(
                  onTap: () => Navigator.of(context).pop(),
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
                      color: pal.textSecondary,
                    ),
                  ),
                ),
                GestureDetector(
                  onTap: _submit,
                  child: Container(
                    width: 36,
                    height: 36,
                    decoration: BoxDecoration(
                      color: pal.todayBadgeBg,
                      shape: BoxShape.circle,
                    ),
                    child: const Icon(
                      Icons.arrow_upward_rounded,
                      size: 19,
                      color: Colors.white,
                    ),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 16),
            // 2. Calico 竖向色条 + 无边框大字标题 / 自然语言输入框
            Row(
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                Container(
                  width: 4,
                  height: 28,
                  decoration: BoxDecoration(
                    color: ccSel.bar,
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: TextField(
                    controller: _titleCtrl,
                    autofocus: !_isEdit,
                    style: TextStyle(
                      fontSize: 20,
                      fontWeight: FontWeight.w700,
                      color: pal.textPrimary,
                    ),
                    decoration: InputDecoration(
                      hintText: _isEdit ? txt.newEvent : txt.nlPlaceholder,
                      hintStyle: TextStyle(
                        fontSize: 20,
                        fontWeight: FontWeight.w500,
                        color: pal.textMuted,
                      ),
                      border: InputBorder.none,
                      isDense: true,
                      contentPadding: EdgeInsets.zero,
                    ),
                    textInputAction: TextInputAction.done,
                    onSubmitted: (_) => _submit(),
                  ),
                ),
              ],
            ),
            // 3. 自然语言实时约束面板（当检测到自然语言词条时自动丝滑展开）
            if (_hasNlTokens) _buildNlLivePanel(pal, txt),
            const SizedBox(height: 18),
            // 4. Calico 基线对齐双列大时间（点一下原地展开 iOS 滚轮时间选择器）
            if (!_allDay) ...[
              Row(
                children: [
                  Expanded(
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        setState(() => _wheelMode = _wheelMode == 1 ? 0 : 1);
                      },
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${txt.starts} · ${txt.fullDayPill(_date)}',
                            style: TextStyle(
                              fontSize: 11.5,
                              color: _wheelMode == 1
                                  ? pal.todayBadgeBg
                                  : pal.textMuted,
                            ),
                          ),
                          const SizedBox(height: 2),
                          Text(
                            formatMinutesPadded(_startMin),
                            style: TextStyle(
                              fontSize: 28,
                              fontWeight: FontWeight.w700,
                              color: _wheelMode == 1
                                  ? pal.todayBadgeBg
                                  : pal.textPrimary,
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.only(top: 14, left: 6, right: 6),
                    child: Icon(
                      Icons.chevron_right_rounded,
                      size: 18,
                      color: pal.textMuted,
                    ),
                  ),
                  Expanded(
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        setState(() => _wheelMode = _wheelMode == 2 ? 0 : 2);
                      },
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.end,
                        children: [
                          Text(
                            '${txt.ends} · ${formatDurationShort(_durationMins)}',
                            style: TextStyle(
                              fontSize: 11.5,
                              color: _wheelMode == 2
                                  ? pal.todayBadgeBg
                                  : pal.textMuted,
                            ),
                          ),
                          const SizedBox(height: 2),
                          Text(
                            formatMinutesPadded(_endMin),
                            style: TextStyle(
                              fontSize: 28,
                              fontWeight: FontWeight.w700,
                              color: _wheelMode == 2
                                  ? pal.todayBadgeBg
                                  : pal.textPrimary,
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
              // 复刻 Calico 三列物理滚轮时间选择器（日期 / 时 / 5分步进 + 线性马达微震）
              AnimatedSize(
                duration: const Duration(milliseconds: 240),
                curve: Curves.easeOutCubic,
                child: _wheelMode == 0
                    ? const SizedBox.shrink()
                    : _buildCalicoTimeWheel(pal),
              ),
            ],
            const SizedBox(height: 14),
            // 5. Calico 分段时长胶囊 ↔ 手指左右滑扫原地变形 Haptic 机械刻度尺（复刻 `v1_1` 帧 12）
            _buildDurationPresetOrRuler(pal, txt),
            const SizedBox(height: 16),
            // 6. 分类色板行
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
              decoration: BoxDecoration(
                color: pal.bgPill.withValues(alpha: 0.72),
                borderRadius: BorderRadius.circular(14),
              ),
              child: Row(
                children: [
                  Text(
                    txt.calendar,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  const Spacer(),
                  for (final col in CalendarColor.values)
                    GestureDetector(
                      onTap: () {
                        HapticFeedback.selectionClick();
                        setState(() {
                          _color = col;
                          _manualColorPicked = true;
                        });
                        if (_hasNlTokens) _refreshNl();
                      },
                      child: Container(
                        width: 24,
                        height: 24,
                        margin: const EdgeInsets.only(left: 8),
                        alignment: Alignment.center,
                        decoration: BoxDecoration(
                          color: pal
                              .cardStyled(col, widget.controller.prefs.cardStyle)
                              .bar,
                          shape: BoxShape.circle,
                        ),
                        child: _color == col
                            ? Container(
                                width: 8,
                                height: 8,
                                decoration: const BoxDecoration(
                                  color: Colors.white,
                                  shape: BoxShape.circle,
                                ),
                              )
                            : null,
                      ),
                    ),
                ],
              ),
            ),
            const SizedBox(height: 10),
            // 7. 重复规则胶囊 + 次要折叠开关
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final rec in Recurrence.values)
                    GestureDetector(
                      onTap: () {
                        HapticFeedback.selectionClick();
                        setState(() => _recurrence = rec);
                      },
                      child: Container(
                        margin: const EdgeInsets.only(right: 6),
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 7,
                        ),
                        decoration: BoxDecoration(
                          color: _recurrence == rec
                              ? pal.textPrimary
                              : pal.bgPill,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          rec.labelFor(widget.controller.prefs.lang),
                          style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.w600,
                            color: _recurrence == rec
                                ? pal.bgWindow
                                : pal.textSecondary,
                          ),
                        ),
                      ),
                    ),
                  GestureDetector(
                    onTap: () {
                      HapticFeedback.selectionClick();
                      setState(() => _secondary = !_secondary);
                    },
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 12,
                        vertical: 7,
                      ),
                      decoration: BoxDecoration(
                        color: _secondary
                            ? pal.todayBadgeBg.withValues(alpha: 0.16)
                            : pal.bgPill,
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        txt.secondary,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                          color: _secondary
                              ? pal.todayBadgeBg
                              : pal.textSecondary,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 10),
            // 8. 备注
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              decoration: BoxDecoration(
                color: pal.bgPill.withValues(alpha: 0.72),
                borderRadius: BorderRadius.circular(14),
              ),
              child: TextField(
                controller: _notesCtrl,
                maxLines: 2,
                minLines: 1,
                style: TextStyle(fontSize: 13.5, color: pal.textPrimary),
                decoration: InputDecoration(
                  hintText: txt.notesPlaceholder,
                  hintStyle: TextStyle(fontSize: 13.5, color: pal.textMuted),
                  border: InputBorder.none,
                  isDense: true,
                  contentPadding: EdgeInsets.zero,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildCalicoTimeWheel(Day0Palette pal) {
    final activeMin = _wheelMode == 1 ? _startMin : _endMin;
    final activeHour = (activeMin ~/ 60).clamp(0, 23);
    final activeStep = ((activeMin % 60) ~/ 5).clamp(0, 11);
    final baseDay = widget.controller.today.subtract(const Duration(days: 30));
    final dayIndex = _date.difference(baseDay).inDays.clamp(0, 180);

    void applyTime(DateTime nextDate, int h, int m5) {
      final mins = h * 60 + m5 * 5;
      HapticFeedback.selectionClick();
      setState(() {
        _date = nextDate;
        if (_wheelMode == 1) {
          final dur = _durationMins;
          _startMin = mins.clamp(0, 23 * 60 + 45);
          _endMin = (_startMin + dur).clamp(_startMin + 15, 24 * 60);
        } else {
          _endMin = mins.clamp(_startMin + 15, 24 * 60);
        }
      });
    }

    return Container(
      key: ValueKey('wheel-$_wheelMode'),
      height: 144,
      margin: const EdgeInsets.only(top: 10),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(14),
      ),
      child: Stack(
        alignment: Alignment.center,
        children: [
          Container(
            height: 34,
            margin: const EdgeInsets.symmetric(horizontal: 10),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(9),
            ),
          ),
          Row(
            children: [
              // 日期滚轮
              Expanded(
                flex: 3,
                child: ListWheelScrollView.useDelegate(
                  controller: FixedExtentScrollController(
                    initialItem: dayIndex,
                  ),
                  itemExtent: 34,
                  perspective: 0.003,
                  physics: const FixedExtentScrollPhysics(),
                  onSelectedItemChanged: (idx) => applyTime(
                    baseDay.add(Duration(days: idx)),
                    activeHour,
                    activeStep,
                  ),
                  childDelegate: ListWheelChildBuilderDelegate(
                    childCount: 181,
                    builder: (_, idx) {
                      final d = baseDay.add(Duration(days: idx));
                      final sel = idx == dayIndex;
                      return Center(
                        child: Text(
                          widget.txt.fullDayPill(d),
                          style: TextStyle(
                            fontSize: 13.5,
                            fontWeight: sel ? FontWeight.w700 : FontWeight.w400,
                            color: sel ? pal.textPrimary : pal.textMuted,
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
              // 小时滚轮
              Expanded(
                flex: 1,
                child: ListWheelScrollView.useDelegate(
                  controller: FixedExtentScrollController(
                    initialItem: activeHour,
                  ),
                  itemExtent: 34,
                  perspective: 0.003,
                  physics: const FixedExtentScrollPhysics(),
                  onSelectedItemChanged: (h) => applyTime(_date, h, activeStep),
                  childDelegate: ListWheelChildBuilderDelegate(
                    childCount: 24,
                    builder: (_, h) {
                      final sel = h == activeHour;
                      return Center(
                        child: Text(
                          h.toString().padLeft(2, '0'),
                          style: TextStyle(
                            fontSize: 15,
                            fontWeight: sel ? FontWeight.w700 : FontWeight.w400,
                            color: sel ? pal.textPrimary : pal.textMuted,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
              // 分钟滚轮（5m 步进）
              Expanded(
                flex: 1,
                child: ListWheelScrollView.useDelegate(
                  controller: FixedExtentScrollController(
                    initialItem: activeStep,
                  ),
                  itemExtent: 34,
                  perspective: 0.003,
                  physics: const FixedExtentScrollPhysics(),
                  onSelectedItemChanged: (s) => applyTime(_date, activeHour, s),
                  childDelegate: ListWheelChildBuilderDelegate(
                    childCount: 12,
                    builder: (_, s) {
                      final sel = s == activeStep;
                      return Center(
                        child: Text(
                          (s * 5).toString().padLeft(2, '0'),
                          style: TextStyle(
                            fontSize: 15,
                            fontWeight: sel ? FontWeight.w700 : FontWeight.w400,
                            color: sel ? pal.textPrimary : pal.textMuted,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildDurationPresetOrRuler(Day0Palette pal, UiText txt) {
    final presets = <(String, int?)>[
      ('15m', 15),
      ('30m', 30),
      ('1h', 60),
      (txt.allDay, null),
    ];

    return GestureDetector(
      onHorizontalDragStart: (d) {
        HapticFeedback.lightImpact();
        setState(() {
          _rulerScrubbing = true;
          _allDay = false;
          _rulerOriginX = d.localPosition.dx;
          _rulerOriginDur = _durationMins;
        });
      },
      onHorizontalDragUpdate: (d) {
        final dx = d.localPosition.dx - _rulerOriginX;
        final deltaMins = (dx / 12.0).round() * 15;
        final next = (_rulerOriginDur + deltaMins).clamp(15, 6 * 60);
        if (next != _durationMins) {
          HapticFeedback.selectionClick();
          _setDuration(next);
        }
      },
      onHorizontalDragEnd: (_) => setState(() => _rulerScrubbing = false),
      onHorizontalDragCancel: () => setState(() => _rulerScrubbing = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOutCubic,
        height: _rulerScrubbing ? 52 : 38,
        padding: const EdgeInsets.all(3),
        decoration: BoxDecoration(
          color: pal.bgPill,
          borderRadius: BorderRadius.circular(13),
        ),
        child: _rulerScrubbing
            ? Stack(
                alignment: Alignment.center,
                children: [
                  CustomPaint(
                    size: const Size(double.infinity, 44),
                    painter: _MechanicalRulerPainter(
                      durationMins: _durationMins,
                      tickColor: pal.textPrimary,
                      mutedColor: pal.textMuted,
                      needleColor: pal.todayBadgeBg,
                    ),
                  ),
                  Positioned(
                    right: 10,
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 3,
                      ),
                      decoration: BoxDecoration(
                        color: pal.bgElevated,
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        formatDurationShort(_durationMins),
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w700,
                          color: pal.textPrimary,
                        ),
                      ),
                    ),
                  ),
                ],
              )
            : Row(
                children: [
                  for (final item in presets)
                    Expanded(
                      child: GestureDetector(
                        onTap: () {
                          HapticFeedback.selectionClick();
                          if (item.$2 == null) {
                            setState(() {
                              _allDay = !_allDay;
                              _wheelMode = 0;
                            });
                          } else {
                            _setDuration(item.$2!);
                          }
                        },
                        child: AnimatedContainer(
                          duration: const Duration(milliseconds: 180),
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: (item.$2 == null && _allDay) ||
                                    (item.$2 != null &&
                                        !_allDay &&
                                        _durationMins == item.$2)
                                ? pal.bgPillActive
                                : Colors.transparent,
                            borderRadius: BorderRadius.circular(10),
                          ),
                          child: Text(
                            item.$1,
                            style: TextStyle(
                              fontSize: 12.5,
                              fontWeight: FontWeight.w600,
                              color: pal.textPrimary,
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

  Widget _buildNlLivePanel(Day0Palette pal, UiText txt) {
    final spec = _nlSpec!;
    final days = _heatmapDays();
    final exactPerfect =
        spec.isExactSingle &&
        _nlCands.length == 1 &&
        _nlCands.first.tier == CandidateTier.perfect;

    return Container(
      margin: const EdgeInsets.only(top: 14),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: pal.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // 虚线下划线识别词条
          Wrap(
            spacing: 8,
            runSpacing: 6,
            children: [
              for (final tok in spec.tokens)
                Container(
                  padding: const EdgeInsets.only(bottom: 2),
                  decoration: BoxDecoration(
                    border: Border(
                      bottom: BorderSide(
                        color: pal.textMuted.withValues(alpha: 0.7),
                        width: 1.3,
                        style: BorderStyle.solid,
                      ),
                    ),
                  ),
                  child: Text(
                    tok.text,
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                    ),
                  ),
                ),
            ],
          ),
          const SizedBox(height: 10),
          // 硬 ● ↔ 软 ◎ 约束切换 + 准备/收尾胶囊
          Row(
            children: [
              if (spec.date != null)
                _softToggleChip(
                  label:
                      '${weekdayShort(spec.date!, widget.controller.prefs.lang)} ${spec.date!.month}/${spec.date!.day}',
                  soft: spec.daySoft,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    _daySoftOverride = !spec.daySoft;
                    _refreshNl();
                  },
                ),
              if (spec.time != null) ...[
                const SizedBox(width: 6),
                _softToggleChip(
                  label: spec.timeDisplay(widget.controller.prefs.lang),
                  soft: spec.timeSoft,
                  pal: pal,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    _timeSoftOverride = !spec.timeSoft;
                    _refreshNl();
                  },
                ),
              ],
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              _bufferChip(
                label: spec.prepMins != null
                    ? '${txt.prepRow} ${formatDurationShort(spec.prepMins!)}'
                    : txt.addPrepChip,
                active: spec.prepMins != null,
                pal: pal,
                onTap: () {
                  HapticFeedback.selectionClick();
                  _hasPrepOverride = true;
                  _prepOverride = spec.prepMins == null ? 30 : null;
                  _refreshNl();
                },
              ),
              _bufferChip(
                label: spec.followupMins != null
                    ? '${txt.followupRow} ${formatDurationShort(spec.followupMins!)}'
                    : txt.addFollowupChip,
                active: spec.followupMins != null,
                pal: pal,
                onTap: () {
                  HapticFeedback.selectionClick();
                  _hasFollowupOverride = true;
                  _followupOverride = spec.followupMins == null ? 30 : null;
                  _refreshNl();
                },
              ),
            ],
          ),
          const SizedBox(height: 10),
          // 左微型周热力图 + 右高对比深色 CTA
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SizedBox(
                  height: 52,
                  child: CustomPaint(
                    painter: _MiniHeatmapPainter(
                      days: days,
                      controller: widget.controller,
                      candidates: _nlCands,
                      pal: pal,
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              FilledButton(
                style: FilledButton.styleFrom(
                  backgroundColor: _nlCands.isNotEmpty
                      ? pal.textPrimary
                      : pal.bgPill,
                  foregroundColor: _nlCands.isNotEmpty
                      ? pal.bgWindow
                      : pal.textMuted,
                  shape: const StadiumBorder(),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 10,
                  ),
                ),
                onPressed: _nlCands.isEmpty ? null : _submit,
                child: Text(
                  exactPerfect
                      ? txt.createNow
                      : txt.showTimes(_nlCands.length),
                  style: const TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _softToggleChip({
    required String label,
    required bool soft,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(color: pal.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
              ),
            ),
            const SizedBox(width: 7),
            SizedBox(
              width: 14,
              height: 14,
              child: CustomPaint(
                painter: _ConstraintDotPainter(soft: soft, color: pal.textPrimary),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _bufferChip({
    required String label,
    required bool active,
    required Day0Palette pal,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: active
              ? const Color(0xFF38D27E).withValues(alpha: 0.22)
              : pal.bgPill,
          borderRadius: BorderRadius.circular(999),
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11.5,
            fontWeight: FontWeight.w600,
            color: active
                ? (pal.dark ? const Color(0xFF86EFAC) : const Color(0xFF0B3B23))
                : pal.textSecondary,
          ),
        ),
      ),
    );
  }
}

class _MechanicalRulerPainter extends CustomPainter {
  final int durationMins;
  final Color tickColor;
  final Color mutedColor;
  final Color needleColor;

  _MechanicalRulerPainter({
    required this.durationMins,
    required this.tickColor,
    required this.mutedColor,
    required this.needleColor,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final maxM = math.max(durationMins + 60.0, 180.0);
    final minM = math.max(maxM - 180.0, 0.0);
    final span = math.max(maxM - minM, 1.0);
    final padX = 12.0;
    final usableW = math.max(size.width - padX * 2 - 52, 20.0);
    final cy = size.height * 0.5;

    for (var m = (minM / 5).ceil() * 5; m <= maxM; m += 5) {
      final ratio = (m - minM) / span;
      final x = padX + ratio * usableW;
      final isMajor = m % 30 == 0;
      final isQuarter = m % 15 == 0;
      final h = isMajor ? 18.0 : (isQuarter ? 13.0 : 8.0);
      final paint = Paint()
        ..color = m <= durationMins
            ? tickColor.withValues(alpha: 0.78)
            : mutedColor.withValues(alpha: 0.35)
        ..strokeWidth = isMajor ? 1.5 : 1.0
        ..strokeCap = StrokeCap.round;
      canvas.drawLine(Offset(x, cy - h / 2), Offset(x, cy + h / 2), paint);
    }

    final nx = padX + ((durationMins - minM) / span).clamp(0.0, 1.0) * usableW;
    final needlePaint = Paint()
      ..color = needleColor
      ..strokeWidth = 2.4
      ..strokeCap = StrokeCap.round;
    canvas.drawLine(Offset(nx, cy - 12), Offset(nx, cy + 12), needlePaint);
  }

  @override
  bool shouldRepaint(covariant _MechanicalRulerPainter old) =>
      old.durationMins != durationMins;
}

class _ConstraintDotPainter extends CustomPainter {
  final bool soft;
  final Color color;
  _ConstraintDotPainter({required this.soft, required this.color});

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    if (soft) {
      for (final ring in const [(6.8, 0.08), (5.5, 0.16), (4.2, 0.30)]) {
        canvas.drawCircle(
          center,
          ring.$1,
          Paint()..color = color.withValues(alpha: ring.$2),
        );
      }
      canvas.drawCircle(center, 2.7, Paint()..color = color.withValues(alpha: 0.85));
    } else {
      canvas.drawCircle(center, 4.2, Paint()..color = color.withValues(alpha: 0.92));
    }
  }

  @override
  bool shouldRepaint(covariant _ConstraintDotPainter old) => old.soft != soft;
}

class _MiniHeatmapPainter extends CustomPainter {
  final List<DateTime> days;
  final Day0Controller controller;
  final List<SlotCandidate> candidates;
  final Day0Palette pal;

  _MiniHeatmapPainter({
    required this.days,
    required this.controller,
    required this.candidates,
    required this.pal,
  });

  @override
  void paint(Canvas canvas, Size size) {
    if (days.isEmpty) return;
    const gap = 4.0;
    final colW = (size.width - gap * (days.length - 1)) / days.length;
    final trackPaint = Paint()
      ..color = pal.dark ? const Color(0xFF282B34) : const Color(0xFFECEEF3);
    final busyPaint = Paint()
      ..color = pal.dark ? const Color(0xFF424758) : const Color(0xFFD6DAE4);

    double toY(int mins) {
      final r = ((mins - 7 * 60) / (15 * 60)).clamp(0.0, 1.0);
      return 3.0 + r * (size.height - 6.0);
    }

    for (var i = 0; i < days.length; i++) {
      final d = days[i];
      final x = i * (colW + gap);
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(x, 0, colW, size.height),
          const Radius.circular(4),
        ),
        trackPaint,
      );
      for (final ev in controller.eventsForDay(d).where((e) => !e.allDay)) {
        final y0 = toY(ev.startMin);
        final y1 = toY(ev.endMin);
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x + 2, y0, colW - 4, math.max(y1 - y0, 3.0)),
            const Radius.circular(1.5),
          ),
          busyPaint,
        );
      }
      for (final cand in candidates.where((c) => dateOnly(c.date) == d)) {
        final (fill, _) = pal.candidateColors(cand.tier);
        final y0 = toY(cand.startMin);
        final y1 = toY(cand.endMin);
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x + 1.5, y0, colW - 3, math.max(y1 - y0, 4.5)),
            const Radius.circular(2),
          ),
          Paint()..color = fill,
        );
      }
    }
  }

  @override
  bool shouldRepaint(covariant _MiniHeatmapPainter old) => true;
}

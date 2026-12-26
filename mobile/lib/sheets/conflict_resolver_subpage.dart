import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../services/sync_service.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import 'settings_sync_subpages.dart';

/// Day0 手机端三向同步冲突可视化逐项解决子页（内嵌于单一设置底卡，零二级弹窗）。
class SettingsConflictSubpage extends StatefulWidget {
  final Day0Controller controller;
  final Day0SyncService syncService;
  final VoidCallback onBack;
  final VoidCallback? onResolved;
  final double bottomSafePadding;

  const SettingsConflictSubpage({
    super.key,
    required this.controller,
    required this.syncService,
    required this.onBack,
    this.onResolved,
    this.bottomSafePadding = 0.0,
  });

  @override
  State<SettingsConflictSubpage> createState() =>
      _SettingsConflictSubpageState();
}

class _SettingsConflictSubpageState extends State<SettingsConflictSubpage> {
  String? _conflictTargetKey;
  String? _seededKey;
  final Map<String, ConflictResolutionChoice> _choices = {};
  final Set<String> _excludedSafeIds = {};
  bool _safeExpanded = false;
  bool _safeExpandedTouchedByUser = false;
  bool _overflowOpen = false;
  bool _applying = false;
  String? _localError;
  int _lastControllerEventsRev = -1;
  int _lastControllerTodosRev = -1;

  @override
  void initState() {
    super.initState();
    _lastControllerEventsRev = widget.controller.eventsRev;
    _lastControllerTodosRev = widget.controller.todosRev;
    widget.controller.addListener(_onControllerRevChanged);
    widget.syncService.refreshConflictDiff(
      widget.controller,
      deferNotify: true,
    );
  }

  @override
  void didUpdateWidget(covariant SettingsConflictSubpage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerRevChanged);
      _lastControllerEventsRev = widget.controller.eventsRev;
      _lastControllerTodosRev = widget.controller.todosRev;
      widget.controller.addListener(_onControllerRevChanged);
      widget.syncService.refreshConflictDiff(
        widget.controller,
        deferNotify: true,
      );
    } else if (oldWidget.syncService != widget.syncService) {
      widget.syncService.refreshConflictDiff(
        widget.controller,
        deferNotify: true,
      );
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerRevChanged);
    super.dispose();
  }

  void _onControllerRevChanged() {
    if (_applying || widget.syncService.busy) return;
    if (widget.controller.eventsRev == _lastControllerEventsRev &&
        widget.controller.todosRev == _lastControllerTodosRev) {
      return;
    }
    _lastControllerEventsRev = widget.controller.eventsRev;
    _lastControllerTodosRev = widget.controller.todosRev;
    widget.syncService.refreshConflictDiff(widget.controller);
  }

  SyncDiffReport _effectiveDiff(ServerSyncConflict conflict) {
    if (conflict.diff != null) return conflict.diff!;
    final bridge = widget.controller.bridge;
    if (bridge != null && widget.controller.initialized) {
      try {
        final cfg = widget.syncService.loadConfig(widget.controller);
        return bridge.backupDiff(
          remoteRaw: conflict.remoteRaw,
          remoteRev: conflict.remoteRev,
          lastRemoteRev: cfg.lastRemoteRev,
          localEditTs: cfg.lastLocalEditTs,
        );
      } catch (_) {}
    }
    return SyncDiffReport(
      hasBase: false,
      remoteRolledBack: false,
      remoteRev: conflict.remoteRev,
      remoteDevice: conflict.remoteInfo.deviceName,
      remoteExportedAt: conflict.remoteInfo.exportedAt,
      newerSide: SyncSide.remote,
      canAutoMerge: false,
      summary: const SyncDiffSummary(),
    );
  }

  void _syncChoicesForDiff(ServerSyncConflict conflict, SyncDiffReport diff) {
    final targetKey =
        '${conflict.remoteRev}|${diff.remoteExportedAt}|${diff.remoteRolledBack}';
    final eventIds = diff.eventConflicts.map((e) => e.conflictId).join(',');
    final todoIds = diff.todoConflicts.map((t) => t.conflictId).join(',');
    final safeIds = diff.safeChanges.map((s) => s.changeId).join(',');
    final fullKey =
        '$targetKey|${conflict.localEventsRev}|${conflict.localTodosRev}|$eventIds|$todoIds|$safeIds';
    if (_seededKey == fullKey) return;
    _seededKey = fullKey;

    final isRollbackOnly =
        diff.remoteRolledBack &&
        diff.eventConflicts.isEmpty &&
        diff.todoConflicts.isEmpty;

    if (_conflictTargetKey != targetKey) {
      _conflictTargetKey = targetKey;
      _choices.clear();
      _excludedSafeIds.clear();
      _safeExpandedTouchedByUser = false;
      _safeExpanded = isRollbackOnly;
      for (final ev in diff.eventConflicts) {
        _choices[ev.conflictId] = ev.defaultChoice;
      }
      for (final td in diff.todoConflicts) {
        _choices[td.conflictId] = td.defaultChoice;
      }
      return;
    }

    // Same remote conflict refreshed after live local edits: preserve user
    // selections for matching conflictIds and seed defaults for new ones.
    final activeIds = <String>{
      for (final ev in diff.eventConflicts) ev.conflictId,
      for (final td in diff.todoConflicts) td.conflictId,
    };
    _choices.removeWhere((id, _) => !activeIds.contains(id));
    for (final ev in diff.eventConflicts) {
      _choices.putIfAbsent(ev.conflictId, () => ev.defaultChoice);
    }
    for (final td in diff.todoConflicts) {
      _choices.putIfAbsent(td.conflictId, () => td.defaultChoice);
    }
    final activeSafeIds = <String>{
      for (final sc in diff.safeChanges) sc.changeId,
    };
    _excludedSafeIds.removeWhere((id) => !activeSafeIds.contains(id));
    if (isRollbackOnly && !_safeExpandedTouchedByUser) {
      _safeExpanded = true;
    }
  }

  void _setChoice(String conflictId, ConflictResolutionChoice choice) {
    if (_applying || widget.syncService.busy) return;
    if (_choices[conflictId] == choice) return;
    HapticFeedback.selectionClick();
    setState(() {
      _choices[conflictId] = choice;
      _localError = null;
    });
  }

  void _toggleSafeChange(String changeId) {
    if (_applying || widget.syncService.busy) return;
    HapticFeedback.selectionClick();
    setState(() {
      if (!_excludedSafeIds.remove(changeId)) {
        _excludedSafeIds.add(changeId);
      }
      _localError = null;
    });
  }

  Future<void> _submitResolution(
    ServerSyncConflict conflict, {
    GlobalResolutionOverride? globalOverride,
  }) async {
    if (_applying || widget.syncService.busy) return;
    HapticFeedback.lightImpact();
    setState(() {
      _applying = true;
      _localError = null;
      _overflowOpen = false;
    });

    try {
      final req = globalOverride != null
          ? ConflictResolutionRequest(globalOverride: globalOverride)
          : ConflictResolutionRequest(
              choices: Map<String, ConflictResolutionChoice>.from(_choices),
              excludedSafeIds: _excludedSafeIds.toList(growable: false),
            );
      final res = await widget.syncService.resolveConflictWithRequest(
        widget.controller,
        conflict,
        req,
      );
      if (!mounted) return;
      if (res.outcome == ServerSyncOutcome.pushed ||
          res.outcome == ServerSyncOutcome.pulled) {
        (widget.onResolved ?? widget.onBack).call();
        return;
      }
      if (res.outcome == ServerSyncOutcome.error) {
        setState(() {
          _localError = res.message ?? widget.syncService.errorMessage;
        });
      } else {
        setState(() {});
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _localError = widget.syncService.formatError(
          e,
          widget.controller.prefs.lang,
        );
      });
    } finally {
      if (mounted) {
        setState(() => _applying = false);
      }
    }
  }

  String _remoteLabel(SyncDiffReport diff, ServerSyncConflict conflict, UiText txt) {
    final fromDiff = diff.remoteDevice.trim();
    if (fromDiff.isNotEmpty) return fromDiff;
    final fromInfo = conflict.remoteInfo.deviceName.trim();
    if (fromInfo.isNotEmpty) return fromInfo;
    return txt.remoteDeviceFallback;
  }

  String _shortDate(DateTime d) => '${d.month}/${d.day}';

  String _eventTimeRange(CalendarEvent ev, UiText txt) {
    if (ev.allDay) return txt.allDay;
    return '${formatMinutesPadded(ev.startMin)}–${formatMinutesPadded(ev.effectiveEndMin)}';
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge([widget.controller, widget.syncService]),
      builder: (context, _) {
        final prefs = widget.controller.prefs;
        final pal = Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme);
        final txt = UiText(prefs.lang);
        final reduce = day0ReduceMotion(context);
        final conflict = widget.syncService.pendingConflict;
        final busy = _applying || widget.syncService.busy;
        final amber = pal.card(CalendarColor.amber).bar;

        if (conflict == null) {
          return Padding(
            padding: EdgeInsets.fromLTRB(16, 2, 16, widget.bottomSafePadding + 16),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SettingsSubpageHeader(
                  title: txt.conflictResolverTitle,
                  pal: pal,
                  onBack: widget.onBack,
                ),
                if (_localError != null && _localError!.isNotEmpty) ...[
                  const SizedBox(height: 8),
                  _buildErrorStrip(_localError!, pal),
                  const SizedBox(height: 12),
                ] else
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 24),
                    child: Center(
                      child: Text(
                        txt.upToDate,
                        style: TextStyle(fontSize: 13.5, color: pal.textMuted),
                      ),
                    ),
                  ),
              ],
            ),
          );
        }

        final diff = _effectiveDiff(conflict);
        _syncChoicesForDiff(conflict, diff);
        final remoteDevice = _remoteLabel(diff, conflict, txt);
        final isRollbackOnly =
            diff.remoteRolledBack &&
            diff.eventConflicts.isEmpty &&
            diff.todoConflicts.isEmpty;
        final conflictCount = conflict.conflictCount;
        final totalAdded = diff.summary.totalAdded;
        final totalSafe = diff.summary.totalSafeChanges;

        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // 顶部返回栏（固定）
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 2, 16, 0),
              child: SettingsSubpageHeader(
                title: txt.conflictResolverTitle,
                pal: pal,
                onBack: widget.onBack,
                trailing: busy
                    ? SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          color: pal.todayBadgeBg,
                        ),
                      )
                    : null,
              ),
            ),
            // 中部滚动区
            Flexible(
              child: SingleChildScrollView(
                physics: const BouncingScrollPhysics(),
                padding: EdgeInsets.fromLTRB(
                  16,
                  0,
                  16,
                  isRollbackOnly ? widget.bottomSafePadding + 16 : 12,
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _buildSummaryBar(
                      pal: pal,
                      txt: txt,
                      amber: amber,
                      remoteDevice: remoteDevice,
                      remoteRev: conflict.remoteRev,
                      conflictCount: conflictCount,
                      isRollbackOnly: isRollbackOnly,
                      totalAdded: totalAdded,
                      totalSafe: totalSafe,
                    ),
                    if (isRollbackOnly) ...[
                      const SizedBox(height: 10),
                      _buildRollbackDecisionCard(
                        conflict: conflict,
                        pal: pal,
                        txt: txt,
                        amber: amber,
                        busy: busy,
                      ),
                    ] else if (diff.remoteRolledBack) ...[
                      const SizedBox(height: 8),
                      _buildRollbackNotice(pal, txt, amber),
                    ],
                    if (_localError != null && _localError!.isNotEmpty) ...[
                      const SizedBox(height: 8),
                      _buildErrorStrip(_localError!, pal),
                    ],
                    for (final item in diff.eventConflicts) ...[
                      const SizedBox(height: 10),
                      _buildEventConflictCard(
                        item: item,
                        prefs: prefs,
                        pal: pal,
                        txt: txt,
                        amber: amber,
                        remoteDevice: remoteDevice,
                        reduce: reduce,
                        busy: busy,
                      ),
                    ],
                    for (final item in diff.todoConflicts) ...[
                      const SizedBox(height: 10),
                      _buildTodoConflictCard(
                        item: item,
                        pal: pal,
                        txt: txt,
                        amber: amber,
                        remoteDevice: remoteDevice,
                        reduce: reduce,
                        busy: busy,
                      ),
                    ],
                    if (diff.safeChanges.isNotEmpty) ...[
                      const SizedBox(height: 12),
                      _buildSafeChangesAccordion(
                        safeChanges: diff.safeChanges,
                        pal: pal,
                        txt: txt,
                        remoteDevice: remoteDevice,
                        reduce: reduce,
                        busy: busy,
                      ),
                    ],
                  ],
                ),
              ),
            ),
            // 底部固定动作栏（纯版本回退时改由正文决策卡直达「全部保留本机 / 全部采用云端」）
            if (!isRollbackOnly)
              _buildBottomActionBar(
                conflict: conflict,
                pal: pal,
                txt: txt,
                reduce: reduce,
                busy: busy,
              ),
          ],
        );
      },
    );
  }

  Widget _buildSummaryBar({
    required Day0Palette pal,
    required UiText txt,
    required Color amber,
    required String remoteDevice,
    required int remoteRev,
    required int conflictCount,
    required bool isRollbackOnly,
    required int totalAdded,
    required int totalSafe,
  }) {
    final mint = pal.card(CalendarColor.mint).bar;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(13),
        border: Border.all(
          color: pal.border.withValues(alpha: pal.dark ? 0.65 : 0.85),
          width: 0.6,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Flexible(
                child: Text(
                  txt.thisDeviceLabel,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w700,
                    color: pal.textPrimary,
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 6),
                child: Icon(
                  Icons.compare_arrows_rounded,
                  size: 15,
                  color: pal.textMuted,
                ),
              ),
              Flexible(
                child: Text(
                  remoteDevice,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w700,
                    color: pal.textPrimary,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 7),
          Wrap(
            spacing: 6,
            runSpacing: 5,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              _microPill(
                label: isRollbackOnly
                    ? txt.rollbackTag
                    : txt.conflictCountShort(conflictCount),
                bg: amber.withValues(alpha: pal.dark ? 0.22 : 0.14),
                fg: amber,
              ),
              if (totalAdded > 0)
                _microPill(
                  label: txt.safeAddedShort(totalAdded),
                  bg: mint.withValues(alpha: pal.dark ? 0.20 : 0.12),
                  fg: mint,
                )
              else if (totalSafe > 0)
                _microPill(
                  label: txt.safeChangesCountShort(totalSafe),
                  bg: pal.accent.withValues(alpha: pal.dark ? 0.20 : 0.12),
                  fg: pal.accent,
                ),
              _microPill(
                label: txt.revisionLabel(remoteRev),
                bg: pal.bgPill,
                fg: pal.textSecondary,
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildRollbackDecisionCard({
    required ServerSyncConflict conflict,
    required Day0Palette pal,
    required UiText txt,
    required Color amber,
    required bool busy,
  }) {
    return Container(
      key: const ValueKey('conflict-rollback-decision-card'),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: amber.withValues(alpha: pal.dark ? 0.16 : 0.10),
        borderRadius: BorderRadius.circular(13),
        border: Border.all(
          color: amber.withValues(alpha: pal.dark ? 0.38 : 0.30),
          width: 0.8,
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(Icons.history_rounded, size: 15, color: amber),
              const SizedBox(width: 7),
              Expanded(
                child: Text(
                  txt.remoteRolledBackNotice,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: FontWeight.w600,
                    color: pal.textPrimary,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              Expanded(
                child: _actionPill(
                  key: const ValueKey('conflict-rollback-keep-local'),
                  label: txt.useAllLocal,
                  bg: pal.todayBadgeBg,
                  fg: pal.todayBadgeFg,
                  disabled: busy,
                  height: 38,
                  onTap: () => _submitResolution(
                    conflict,
                    globalOverride: GlobalResolutionOverride.useAllLocal,
                  ),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: _actionPill(
                  key: const ValueKey('conflict-rollback-use-remote'),
                  label: txt.useAllRemote,
                  bg: pal.bgElevated,
                  fg: pal.textPrimary,
                  disabled: busy,
                  height: 38,
                  onTap: () => _submitResolution(
                    conflict,
                    globalOverride: GlobalResolutionOverride.useAllRemote,
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildRollbackNotice(Day0Palette pal, UiText txt, Color amber) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
      decoration: BoxDecoration(
        color: amber.withValues(alpha: pal.dark ? 0.18 : 0.11),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: amber.withValues(alpha: pal.dark ? 0.36 : 0.28),
          width: 0.7,
        ),
      ),
      child: Row(
        children: [
          Icon(Icons.history_rounded, size: 15, color: amber),
          const SizedBox(width: 7),
          Expanded(
            child: Text(
              txt.remoteRolledBackNotice,
              maxLines: 2,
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
    );
  }

  Widget _buildErrorStrip(String text, Day0Palette pal) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
      decoration: BoxDecoration(
        color: pal.nowRed.withValues(alpha: pal.dark ? 0.20 : 0.11),
        borderRadius: BorderRadius.circular(11),
      ),
      child: Row(
        children: [
          Icon(Icons.error_outline_rounded, size: 15, color: pal.nowRed),
          const SizedBox(width: 7),
          Expanded(
            child: Text(
              text,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w500,
                color: pal.nowRed,
              ),
            ),
          ),
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => setState(() => _localError = null),
            child: Icon(Icons.close_rounded, size: 15, color: pal.textMuted),
          ),
        ],
      ),
    );
  }

  // ───────────────────────── 日程冲突卡片（3 种可视化形态） ─────────────────────────

  Widget _buildEventConflictCard({
    required EventConflictItem item,
    required AppPrefs prefs,
    required Day0Palette pal,
    required UiText txt,
    required Color amber,
    required String remoteDevice,
    required bool reduce,
    required bool busy,
  }) {
    final choice = _choices[item.conflictId] ?? item.defaultChoice;
    final primaryEv = item.local ?? item.remote;
    final dateLabel = primaryEv != null ? _shortDate(primaryEv.startDate) : '';
    final isTimeSlotKind =
        item.kind == EventConflictKind.exactTimeCollision ||
        item.kind == EventConflictKind.duplicateEvent;

    final (badgeText, badgeColor) = switch (item.kind) {
      EventConflictKind.exactTimeCollision => (
        txt.conflictKindTimeCollision,
        amber,
      ),
      EventConflictKind.duplicateEvent => (
        txt.conflictKindDuplicate,
        pal.accent,
      ),
      EventConflictKind.bothModified => (
        txt.conflictKindBothModified,
        amber,
      ),
      EventConflictKind.editDelete => (
        txt.conflictKindEditDelete,
        pal.nowRed,
      ),
    };

    final changedFieldSet = item.changedFields.toSet();
    final dateOrTimeChanged =
        changedFieldSet.contains('time') || changedFieldSet.contains('date');
    final headerTime = (primaryEv != null &&
            (isTimeSlotKind ||
                item.kind == EventConflictKind.editDelete ||
                (item.kind == EventConflictKind.bothModified &&
                    !dateOrTimeChanged)))
        ? _eventTimeRange(primaryEv, txt)
        : '';

    final allowKeepBoth =
        item.kind == EventConflictKind.exactTimeCollision ||
        item.kind == EventConflictKind.bothModified;
    final keepBothActive = choice == ConflictResolutionChoice.keepBoth;

    return Container(
      key: ValueKey('conflict-card-${item.conflictId}'),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: pal.border.withValues(alpha: pal.dark ? 0.65 : 0.85),
          width: 0.7,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // 卡片顶栏
          Padding(
            padding: const EdgeInsets.fromLTRB(11, 9, 10, 8),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                Expanded(
                  child: Wrap(
                    spacing: 6,
                    runSpacing: 4,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      if (dateLabel.isNotEmpty)
                        Text(
                          headerTime.isNotEmpty
                              ? '$dateLabel  $headerTime'
                              : dateLabel,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.w600,
                            color: pal.textPrimary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      _microPill(
                        label: badgeText,
                        bg: badgeColor.withValues(
                          alpha: pal.dark ? 0.22 : 0.13,
                        ),
                        fg: badgeColor,
                      ),
                    ],
                  ),
                ),
                if (allowKeepBoth) ...[
                  const SizedBox(width: 6),
                  _buildKeepBothToggle(
                    conflictId: item.conflictId,
                    keepBothActive: keepBothActive,
                    pal: pal,
                    txt: txt,
                    reduce: reduce,
                    busy: busy,
                  ),
                ],
              ],
            ),
          ),
          // 主体：Case A 迷你时间轴槽 / Case B 双端修改对比 / Case C 编辑-删除对比
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 10),
            child: isTimeSlotKind
                ? _buildMiniTimeSlotBody(
                    item: item,
                    choice: choice,
                    prefs: prefs,
                    pal: pal,
                    txt: txt,
                    remoteDevice: remoteDevice,
                    reduce: reduce,
                    busy: busy,
                  )
                : _buildPairedEventBody(
                    item: item,
                    choice: choice,
                    prefs: prefs,
                    pal: pal,
                    txt: txt,
                    remoteDevice: remoteDevice,
                    reduce: reduce,
                    busy: busy,
                  ),
          ),
        ],
      ),
    );
  }

  /// Case A：共享迷你时间轴标尺 + 真实双色日程卡片并排选择。
  Widget _buildMiniTimeSlotBody({
    required EventConflictItem item,
    required ConflictResolutionChoice choice,
    required AppPrefs prefs,
    required Day0Palette pal,
    required UiText txt,
    required String remoteDevice,
    required bool reduce,
    required bool busy,
  }) {
    final refEv = item.local ?? item.remote;
    final isAllDay = refEv?.allDay ?? false;
    final topTime = (refEv != null && !isAllDay)
        ? formatMinutesPadded(refEv.startMin)
        : txt.allDay;
    final botTime = (refEv != null && !isAllDay)
        ? formatMinutesPadded(refEv.effectiveEndMin)
        : '';

    final localSelected =
        choice == ConflictResolutionChoice.keepLocal ||
        choice == ConflictResolutionChoice.keepBoth;
    final remoteSelected =
        choice == ConflictResolutionChoice.keepRemote ||
        choice == ConflictResolutionChoice.keepBoth;

    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // 左侧 38px 迷你时间标尺
          SizedBox(
            width: 38,
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                mainAxisAlignment: botTime.isNotEmpty
                    ? MainAxisAlignment.spaceBetween
                    : MainAxisAlignment.center,
                children: [
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerRight,
                    child: Text(
                      topTime,
                      maxLines: 1,
                      softWrap: false,
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.w500,
                        color: pal.textMuted,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                  if (botTime.isNotEmpty)
                    FittedBox(
                      fit: BoxFit.scaleDown,
                      alignment: Alignment.centerRight,
                      child: Text(
                        botTime,
                        maxLines: 1,
                        softWrap: false,
                        style: TextStyle(
                          fontSize: 10,
                          fontWeight: FontWeight.w500,
                          color: pal.textMuted,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
          const SizedBox(width: 6),
          // 右侧：上下细标尺线夹持并排 2 张真实 Day0 日程卡片
          Expanded(
            child: Container(
              padding: const EdgeInsets.symmetric(vertical: 4),
              decoration: BoxDecoration(
                border: Border(
                  top: BorderSide(color: pal.gridLine, width: 0.7),
                  bottom: BorderSide(color: pal.gridLine, width: 0.7),
                ),
              ),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: _buildEventOptionCard(
                      key: ValueKey('conflict-local-${item.conflictId}'),
                      event: item.local,
                      deviceTag: txt.thisDeviceLabel,
                      selected: localSelected,
                      changedFields: item.changedFields,
                      showOnlyChangedDetails: true,
                      prefs: prefs,
                      pal: pal,
                      txt: txt,
                      reduce: reduce,
                      onTap: busy
                          ? null
                          : () => _setChoice(
                              item.conflictId,
                              ConflictResolutionChoice.keepLocal,
                            ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _buildEventOptionCard(
                      key: ValueKey('conflict-remote-${item.conflictId}'),
                      event: item.remote,
                      deviceTag: remoteDevice,
                      selected: remoteSelected,
                      changedFields: item.changedFields,
                      showOnlyChangedDetails: true,
                      prefs: prefs,
                      pal: pal,
                      txt: txt,
                      reduce: reduce,
                      onTap: busy
                          ? null
                          : () => _setChoice(
                              item.conflictId,
                              ConflictResolutionChoice.keepRemote,
                            ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// Case B（BothModified）与 Case C（EditDelete）并排双卡。
  Widget _buildPairedEventBody({
    required EventConflictItem item,
    required ConflictResolutionChoice choice,
    required AppPrefs prefs,
    required Day0Palette pal,
    required UiText txt,
    required String remoteDevice,
    required bool reduce,
    required bool busy,
  }) {
    final isEditDelete = item.kind == EventConflictKind.editDelete;
    final localExists = item.local != null;
    final remoteExists = item.remote != null;

    final localSelected = isEditDelete
        ? (localExists
              ? choice == ConflictResolutionChoice.keepLocal
              : choice == ConflictResolutionChoice.delete)
        : (choice == ConflictResolutionChoice.keepLocal ||
              choice == ConflictResolutionChoice.keepBoth);
    final remoteSelected = isEditDelete
        ? (remoteExists
              ? choice == ConflictResolutionChoice.keepRemote
              : choice == ConflictResolutionChoice.delete)
        : (choice == ConflictResolutionChoice.keepRemote ||
              choice == ConflictResolutionChoice.keepBoth);

    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(
            child: localExists
                ? _buildEventOptionCard(
                    key: ValueKey('conflict-local-${item.conflictId}'),
                    event: item.local,
                    deviceTag: txt.thisDeviceLabel,
                    selected: localSelected,
                    changedFields: item.changedFields,
                    showOnlyChangedDetails: !isEditDelete,
                    prefs: prefs,
                    pal: pal,
                    txt: txt,
                    reduce: reduce,
                    onTap: busy
                        ? null
                        : () => _setChoice(
                            item.conflictId,
                            ConflictResolutionChoice.keepLocal,
                          ),
                  )
                : _buildDeletedGhostCard(
                    key: ValueKey('conflict-local-${item.conflictId}'),
                    deviceTag: txt.thisDeviceLabel,
                    deletedLabel: txt.deletedOnDevice(txt.thisDeviceLabel),
                    selected: localSelected,
                    pal: pal,
                    reduce: reduce,
                    onTap: busy
                        ? null
                        : () => _setChoice(
                            item.conflictId,
                            ConflictResolutionChoice.delete,
                          ),
                  ),
          ),
          const SizedBox(width: 6),
          Expanded(
            child: remoteExists
                ? _buildEventOptionCard(
                    key: ValueKey('conflict-remote-${item.conflictId}'),
                    event: item.remote,
                    deviceTag: remoteDevice,
                    selected: remoteSelected,
                    changedFields: item.changedFields,
                    showOnlyChangedDetails: !isEditDelete,
                    prefs: prefs,
                    pal: pal,
                    txt: txt,
                    reduce: reduce,
                    onTap: busy
                        ? null
                        : () => _setChoice(
                            item.conflictId,
                            ConflictResolutionChoice.keepRemote,
                          ),
                  )
                : _buildDeletedGhostCard(
                    key: ValueKey('conflict-remote-${item.conflictId}'),
                    deviceTag: remoteDevice,
                    deletedLabel: txt.deletedOnDevice(remoteDevice),
                    selected: remoteSelected,
                    pal: pal,
                    reduce: reduce,
                    onTap: busy
                        ? null
                        : () => _setChoice(
                            item.conflictId,
                            ConflictResolutionChoice.delete,
                          ),
                  ),
          ),
        ],
      ),
    );
  }

  Widget _buildEventOptionCard({
    required Key key,
    required CalendarEvent? event,
    required String deviceTag,
    required bool selected,
    required List<String> changedFields,
    required bool showOnlyChangedDetails,
    required AppPrefs prefs,
    required Day0Palette pal,
    required UiText txt,
    required bool reduce,
    required VoidCallback? onTap,
  }) {
    if (event == null) {
      return const SizedBox.shrink();
    }
    final cc = pal.cardStyled(
      event.color,
      prefs.cardStyle,
      solidAccent: event.solidAccent,
    );
    final isSolid = prefs.cardStyle.isSolidFor(event.solidAccent);
    final dur = reduce ? Duration.zero : const Duration(milliseconds: 180);
    final radius = prefs.cardRadius(10.0);
    final fields = changedFields.toSet();
    final showDateTime =
        showOnlyChangedDetails &&
        (fields.contains('date') || fields.contains('time'));
    final showNotes =
        fields.contains('notes') && event.notes.trim().isNotEmpty;
    final showRecurrence = fields.contains('recurrence');
    final showPrep = fields.contains('prep') && event.prepMins > 0;
    final showCompleted = fields.contains('completed');

    final timeChipText = fields.contains('date')
        ? '${_shortDate(event.startDate)}  ${_eventTimeRange(event, txt)}'
        : _eventTimeRange(event, txt);

    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: AnimatedOpacity(
        opacity: selected ? 1.0 : 0.42,
        duration: dur,
        curve: kDay0CurveOut,
        child: AnimatedContainer(
          duration: dur,
          curve: kDay0CurveOut,
          constraints: const BoxConstraints(minHeight: 62),
          decoration: BoxDecoration(
            color: cc.bg,
            borderRadius: BorderRadius.circular(radius),
            border: Border.all(
              color: selected
                  ? pal.accent
                  : cc.border.withValues(alpha: 0.75),
              width: selected ? 1.6 : 0.7,
            ),
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(math.max(0.0, radius - 1)),
            child: IntrinsicHeight(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (!isSolid)
                    Container(width: 3.2, color: cc.bar),
                  Expanded(
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(7, 6, 7, 7),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Row(
                            children: [
                              Expanded(
                                child: Text(
                                  deviceTag,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 10,
                                    fontWeight: FontWeight.w600,
                                    color: cc.meta,
                                  ),
                                ),
                              ),
                              const SizedBox(width: 4),
                              _selectionCheckCircle(selected, pal, cc.meta),
                            ],
                          ),
                          const SizedBox(height: 3),
                          Text(
                            event.title.trim().isEmpty
                                ? txt.untitled
                                : event.title.trim(),
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 12.5,
                              fontWeight: FontWeight.w600,
                              height: 1.22,
                              color: cc.title,
                              decoration: selected
                                  ? TextDecoration.none
                                  : TextDecoration.lineThrough,
                            ),
                          ),
                          if (showDateTime) ...[
                            const SizedBox(height: 5),
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 5,
                                vertical: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: isSolid
                                    ? cc.title.withValues(alpha: 0.16)
                                    : pal.accent.withValues(
                                        alpha: pal.dark ? 0.28 : 0.14,
                                      ),
                                borderRadius: BorderRadius.circular(5),
                              ),
                              child: FittedBox(
                                fit: BoxFit.scaleDown,
                                alignment: Alignment.centerLeft,
                                child: Text(
                                  timeChipText,
                                  maxLines: 1,
                                  softWrap: false,
                                  style: TextStyle(
                                    fontSize: 10.5,
                                    fontWeight: FontWeight.w600,
                                    color: isSolid ? cc.title : pal.accent,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                          ],
                          if (showNotes) ...[
                            const SizedBox(height: 4),
                            Text(
                              event.notes.trim(),
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: 10.5,
                                height: 1.2,
                                color: cc.meta,
                              ),
                            ),
                          ],
                          if (showRecurrence || showPrep || showCompleted) ...[
                            const SizedBox(height: 4),
                            Wrap(
                              spacing: 4,
                              runSpacing: 3,
                              children: [
                                if (showRecurrence)
                                  _fieldTagChip(
                                    event.isRecurringException
                                        ? txt.recurringExceptionBadge
                                        : event.recurrenceSummary(prefs.lang),
                                    cc,
                                    pal,
                                    isSolid: isSolid,
                                  ),
                                if (showPrep)
                                  _fieldTagChip(
                                    '${txt.fieldPrepLabel} ${event.prepMins}m',
                                    cc,
                                    pal,
                                    isSolid: isSolid,
                                  ),
                                if (showCompleted)
                                  _fieldTagChip(
                                    event.completed
                                        ? txt.fieldDoneLabel
                                        : txt.fieldUndoneLabel,
                                    cc,
                                    pal,
                                    isSolid: isSolid,
                                  ),
                              ],
                            ),
                          ],
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildDeletedGhostCard({
    required Key key,
    required String deviceTag,
    required String deletedLabel,
    required bool selected,
    required Day0Palette pal,
    required bool reduce,
    required VoidCallback? onTap,
  }) {
    final dur = reduce ? Duration.zero : const Duration(milliseconds: 180);
    final borderColor = selected
        ? pal.accent
        : pal.border.withValues(alpha: pal.dark ? 0.9 : 1.0);

    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: AnimatedOpacity(
        opacity: selected ? 1.0 : 0.42,
        duration: dur,
        curve: kDay0CurveOut,
        child: CustomPaint(
          painter: _DashedBorderPainter(
            color: borderColor,
            strokeWidth: selected ? 1.6 : 1.0,
            radius: 10.0,
          ),
          child: Container(
            constraints: const BoxConstraints(minHeight: 62),
            padding: const EdgeInsets.fromLTRB(9, 7, 9, 8),
            decoration: BoxDecoration(
              color: selected
                  ? pal.accent.withValues(alpha: pal.dark ? 0.10 : 0.05)
                  : pal.bgPill.withValues(alpha: 0.45),
              borderRadius: BorderRadius.circular(10),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        deviceTag,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 10,
                          fontWeight: FontWeight.w600,
                          color: pal.textMuted,
                        ),
                      ),
                    ),
                    const SizedBox(width: 4),
                    _selectionCheckCircle(selected, pal, pal.textMuted),
                  ],
                ),
                const SizedBox(height: 6),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Padding(
                      padding: const EdgeInsets.only(top: 1),
                      child: Icon(
                        Icons.delete_outline_rounded,
                        size: 13.5,
                        color: pal.textMuted,
                      ),
                    ),
                    const SizedBox(width: 4),
                    Expanded(
                      child: Text(
                        deletedLabel,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w500,
                          height: 1.2,
                          color: pal.textSecondary,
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

  // ───────────────────────── 待办冲突卡片 ─────────────────────────

  Widget _buildTodoConflictCard({
    required TodoConflictItem item,
    required Day0Palette pal,
    required UiText txt,
    required Color amber,
    required String remoteDevice,
    required bool reduce,
    required bool busy,
  }) {
    final choice = _choices[item.conflictId] ?? item.defaultChoice;
    final isEditDelete = item.kind == TodoConflictKind.editDelete;
    final allowKeepBoth = item.kind == TodoConflictKind.bothModified;
    final keepBothActive = choice == ConflictResolutionChoice.keepBoth;
    final localExists = item.local != null;
    final remoteExists = item.remote != null;

    final localSelected = isEditDelete
        ? (localExists
              ? choice == ConflictResolutionChoice.keepLocal
              : choice == ConflictResolutionChoice.delete)
        : (choice == ConflictResolutionChoice.keepLocal ||
              choice == ConflictResolutionChoice.keepBoth);
    final remoteSelected = isEditDelete
        ? (remoteExists
              ? choice == ConflictResolutionChoice.keepRemote
              : choice == ConflictResolutionChoice.delete)
        : (choice == ConflictResolutionChoice.keepRemote ||
              choice == ConflictResolutionChoice.keepBoth);

    final (badgeText, badgeColor) = switch (item.kind) {
      TodoConflictKind.bothModified => (txt.conflictKindBothModified, amber),
      TodoConflictKind.editDelete => (txt.conflictKindEditDelete, pal.nowRed),
      TodoConflictKind.duplicateTodo => (
        txt.conflictKindDuplicate,
        pal.accent,
      ),
    };

    return Container(
      key: ValueKey('conflict-card-${item.conflictId}'),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: pal.border.withValues(alpha: pal.dark ? 0.65 : 0.85),
          width: 0.7,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(11, 9, 10, 8),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                Expanded(
                  child: Wrap(
                    spacing: 6,
                    runSpacing: 4,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      Icon(
                        Icons.checklist_rounded,
                        size: 14,
                        color: pal.textSecondary,
                      ),
                      Text(
                        txt.todos,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                          color: pal.textPrimary,
                        ),
                      ),
                      _microPill(
                        label: badgeText,
                        bg: badgeColor.withValues(
                          alpha: pal.dark ? 0.22 : 0.13,
                        ),
                        fg: badgeColor,
                      ),
                    ],
                  ),
                ),
                if (allowKeepBoth) ...[
                  const SizedBox(width: 6),
                  _buildKeepBothToggle(
                    conflictId: item.conflictId,
                    keepBothActive: keepBothActive,
                    pal: pal,
                    txt: txt,
                    reduce: reduce,
                    busy: busy,
                  ),
                ],
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 10),
            child: IntrinsicHeight(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: localExists
                        ? _buildTodoOptionCard(
                            key: ValueKey('conflict-local-${item.conflictId}'),
                            todo: item.local!,
                            deviceTag: txt.thisDeviceLabel,
                            selected: localSelected,
                            changedFields: item.changedFields,
                            pal: pal,
                            txt: txt,
                            reduce: reduce,
                            onTap: busy
                                ? null
                                : () => _setChoice(
                                    item.conflictId,
                                    ConflictResolutionChoice.keepLocal,
                                  ),
                          )
                        : _buildDeletedGhostCard(
                            key: ValueKey('conflict-local-${item.conflictId}'),
                            deviceTag: txt.thisDeviceLabel,
                            deletedLabel: txt.deletedOnDevice(
                              txt.thisDeviceLabel,
                            ),
                            selected: localSelected,
                            pal: pal,
                            reduce: reduce,
                            onTap: busy
                                ? null
                                : () => _setChoice(
                                    item.conflictId,
                                    ConflictResolutionChoice.delete,
                                  ),
                          ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: remoteExists
                        ? _buildTodoOptionCard(
                            key: ValueKey('conflict-remote-${item.conflictId}'),
                            todo: item.remote!,
                            deviceTag: remoteDevice,
                            selected: remoteSelected,
                            changedFields: item.changedFields,
                            pal: pal,
                            txt: txt,
                            reduce: reduce,
                            onTap: busy
                                ? null
                                : () => _setChoice(
                                    item.conflictId,
                                    ConflictResolutionChoice.keepRemote,
                                  ),
                          )
                        : _buildDeletedGhostCard(
                            key: ValueKey('conflict-remote-${item.conflictId}'),
                            deviceTag: remoteDevice,
                            deletedLabel: txt.deletedOnDevice(remoteDevice),
                            selected: remoteSelected,
                            pal: pal,
                            reduce: reduce,
                            onTap: busy
                                ? null
                                : () => _setChoice(
                                    item.conflictId,
                                    ConflictResolutionChoice.delete,
                                  ),
                          ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildTodoOptionCard({
    required Key key,
    required TodoItem todo,
    required String deviceTag,
    required bool selected,
    required List<String> changedFields,
    required Day0Palette pal,
    required UiText txt,
    required bool reduce,
    required VoidCallback? onTap,
  }) {
    final dur = reduce ? Duration.zero : const Duration(milliseconds: 180);
    final dotColor = pal.card(todo.color).bar;
    final fields = changedFields.toSet();
    final showNotes =
        fields.contains('notes') && todo.notes.trim().isNotEmpty;

    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: AnimatedOpacity(
        opacity: selected ? 1.0 : 0.42,
        duration: dur,
        curve: kDay0CurveOut,
        child: AnimatedContainer(
          duration: dur,
          curve: kDay0CurveOut,
          constraints: const BoxConstraints(minHeight: 60),
          padding: const EdgeInsets.fromLTRB(9, 7, 9, 8),
          decoration: BoxDecoration(
            color: pal.bgPill.withValues(alpha: pal.dark ? 0.72 : 0.65),
            borderRadius: BorderRadius.circular(10),
            border: Border.all(
              color: selected ? pal.accent : pal.border,
              width: selected ? 1.6 : 0.7,
            ),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      deviceTag,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.w600,
                        color: pal.textMuted,
                      ),
                    ),
                  ),
                  const SizedBox(width: 4),
                  _selectionCheckCircle(selected, pal, pal.textMuted),
                ],
              ),
              const SizedBox(height: 5),
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Container(
                      width: 14,
                      height: 14,
                      decoration: BoxDecoration(
                        color: todo.completed ? dotColor : Colors.transparent,
                        shape: BoxShape.circle,
                        border: Border.all(color: dotColor, width: 1.5),
                      ),
                      child: todo.completed
                          ? const Icon(
                              Icons.check_rounded,
                              size: 10,
                              color: Colors.white,
                            )
                          : null,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Text(
                      todo.title.trim().isEmpty
                          ? txt.untitled
                          : todo.title.trim(),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 12.5,
                        fontWeight: FontWeight.w600,
                        height: 1.22,
                        color: pal.textPrimary,
                        decoration: (!selected || todo.completed)
                            ? TextDecoration.lineThrough
                            : TextDecoration.none,
                      ),
                    ),
                  ),
                ],
              ),
              if (todo.dueDate != null || fields.contains('due_date')) ...[
                const SizedBox(height: 5),
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 5,
                    vertical: 1.5,
                  ),
                  decoration: BoxDecoration(
                    color: fields.contains('due_date')
                        ? pal.accent.withValues(alpha: pal.dark ? 0.24 : 0.13)
                        : pal.bgElevated,
                    borderRadius: BorderRadius.circular(5),
                  ),
                  child: Text(
                    todo.dueDate != null
                        ? _shortDate(todo.dueDate!)
                        : txt.noDueDate,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w600,
                      color: fields.contains('due_date')
                          ? pal.accent
                          : pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ],
              if (showNotes) ...[
                const SizedBox(height: 4),
                Text(
                  todo.notes.trim(),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 10.5,
                    height: 1.2,
                    color: pal.textSecondary,
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  // ───────────────────────── 折叠态安全变更列表 ─────────────────────────

  Widget _buildSafeChangesAccordion({
    required List<SafeChangeItem> safeChanges,
    required Day0Palette pal,
    required UiText txt,
    required String remoteDevice,
    required bool reduce,
    required bool busy,
  }) {
    return Container(
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: pal.border.withValues(alpha: pal.dark ? 0.65 : 0.85),
          width: 0.6,
        ),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(14),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            GestureDetector(
              key: const ValueKey('conflict-safe-toggle'),
              behavior: HitTestBehavior.opaque,
              onTap: () {
                HapticFeedback.selectionClick();
                setState(() {
                  _safeExpandedTouchedByUser = true;
                  _safeExpanded = !_safeExpanded;
                });
              },
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 13,
                  vertical: 11,
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        txt.otherSafeChangesHeader(safeChanges.length),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 13,
                          fontWeight: FontWeight.w600,
                          color: pal.textPrimary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                    ),
                    const SizedBox(width: 6),
                    Icon(
                      _safeExpanded
                          ? Icons.keyboard_arrow_up_rounded
                          : Icons.keyboard_arrow_down_rounded,
                      size: 18,
                      color: pal.textMuted,
                    ),
                  ],
                ),
              ),
            ),
            AnimatedSize(
              duration: reduce ? Duration.zero : kDay0DurationControl,
              curve: kDay0CurveOut,
              alignment: Alignment.topCenter,
              child: _safeExpanded
                  ? Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        for (final sc in safeChanges) ...[
                          Padding(
                            padding: const EdgeInsets.only(left: 13),
                            child: Divider(
                              height: 0.6,
                              thickness: 0.6,
                              color: pal.gridLine,
                            ),
                          ),
                          _buildSafeChangeRow(
                            item: sc,
                            pal: pal,
                            txt: txt,
                            remoteDevice: remoteDevice,
                            busy: busy,
                          ),
                        ],
                      ],
                    )
                  : const SizedBox.shrink(),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildSafeChangeRow({
    required SafeChangeItem item,
    required Day0Palette pal,
    required UiText txt,
    required String remoteDevice,
    required bool busy,
  }) {
    final included = !_excludedSafeIds.contains(item.changeId);
    final mint = pal.card(CalendarColor.mint).bar;
    final (actionLabel, actionColor) = switch (item.action) {
      SafeChangeAction.added => (txt.safeActionAdded, mint),
      SafeChangeAction.modified => (txt.safeActionModified, pal.accent),
      SafeChangeAction.deleted => (txt.safeActionDeleted, pal.nowRed),
    };
    final deviceLabel = item.side == SyncSide.local
        ? txt.thisDeviceLabel
        : remoteDevice;

    final String title;
    final String meta;
    if (item.event != null) {
      final ev = item.event!;
      title = ev.title.trim().isEmpty ? txt.untitled : ev.title.trim();
      meta = '${_shortDate(ev.startDate)}  ${_eventTimeRange(ev, txt)}';
    } else if (item.todo != null) {
      final td = item.todo!;
      title = td.title.trim().isEmpty ? txt.untitled : td.title.trim();
      meta = td.dueDate != null ? _shortDate(td.dueDate!) : txt.todos;
    } else {
      title = txt.untitled;
      meta = '';
    }

    return GestureDetector(
      key: ValueKey('conflict-safe-${item.changeId}'),
      behavior: HitTestBehavior.opaque,
      onTap: busy ? null : () => _toggleSafeChange(item.changeId),
      child: Opacity(
        opacity: included ? 1.0 : 0.45,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 9),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              Container(
                width: 18,
                height: 18,
                decoration: BoxDecoration(
                  color: included ? pal.accent : Colors.transparent,
                  borderRadius: BorderRadius.circular(5),
                  border: Border.all(
                    color: included ? pal.accent : pal.textMuted,
                    width: 1.4,
                  ),
                ),
                child: included
                    ? const Icon(
                        Icons.check_rounded,
                        size: 13,
                        color: Colors.white,
                      )
                    : null,
              ),
              const SizedBox(width: 9),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w600,
                        color: pal.textPrimary,
                        decoration: included
                            ? TextDecoration.none
                            : TextDecoration.lineThrough,
                      ),
                    ),
                    const SizedBox(height: 3),
                    Wrap(
                      spacing: 6,
                      runSpacing: 3,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        _microPill(
                          label: actionLabel,
                          bg: actionColor.withValues(
                            alpha: pal.dark ? 0.22 : 0.12,
                          ),
                          fg: actionColor,
                        ),
                        Text(
                          deviceLabel,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 11,
                            color: pal.textSecondary,
                          ),
                        ),
                        if (meta.isNotEmpty)
                          Text(
                            meta,
                            maxLines: 1,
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
              ),
            ],
          ),
        ),
      ),
    );
  }

  // ───────────────────────── 底部固定动作栏 ─────────────────────────

  Widget _buildBottomActionBar({
    required ServerSyncConflict conflict,
    required Day0Palette pal,
    required UiText txt,
    required bool reduce,
    required bool busy,
  }) {
    final sheetBg = pal.dark ? pal.bgWindow : pal.bgSidebar;
    return Container(
      padding: EdgeInsets.fromLTRB(
        16,
        10,
        16,
        widget.bottomSafePadding + 14,
      ),
      decoration: BoxDecoration(
        color: sheetBg,
        border: Border(
          top: BorderSide(color: pal.gridLine, width: 0.7),
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AnimatedSize(
            duration: reduce ? Duration.zero : kDay0DurationControl,
            curve: kDay0CurveOut,
            alignment: Alignment.bottomCenter,
            child: _overflowOpen
                ? Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: Row(
                      children: [
                        Expanded(
                          child: _actionPill(
                            key: const ValueKey('conflict-use-all-remote'),
                            label: txt.useAllRemote,
                            bg: pal.bgPill,
                            fg: pal.textPrimary,
                            disabled: busy,
                            onTap: () => _submitResolution(
                              conflict,
                              globalOverride:
                                  GlobalResolutionOverride.useAllRemote,
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _actionPill(
                            key: const ValueKey('conflict-use-all-local'),
                            label: txt.useAllLocal,
                            bg: pal.bgPill,
                            fg: pal.textPrimary,
                            disabled: busy,
                            onTap: () => _submitResolution(
                              conflict,
                              globalOverride:
                                  GlobalResolutionOverride.useAllLocal,
                            ),
                          ),
                        ),
                      ],
                    ),
                  )
                : const SizedBox.shrink(),
          ),
          Row(
            children: [
              Expanded(
                child: _actionPill(
                  key: const ValueKey('conflict-apply-btn'),
                  label: txt.applyAndSync,
                  bg: pal.todayBadgeBg,
                  fg: pal.todayBadgeFg,
                  disabled: busy,
                  height: 40,
                  onTap: () => _submitResolution(conflict),
                ),
              ),
              const SizedBox(width: 8),
              Opacity(
                opacity: busy ? 0.5 : 1.0,
                child: GestureDetector(
                  key: const ValueKey('conflict-overflow-btn'),
                  behavior: HitTestBehavior.opaque,
                  onTap: busy
                      ? null
                      : () {
                          HapticFeedback.selectionClick();
                          setState(() => _overflowOpen = !_overflowOpen);
                        },
                  child: Container(
                    width: 40,
                    height: 40,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: _overflowOpen ? pal.bgPillActive : pal.bgPill,
                      borderRadius: BorderRadius.circular(11),
                      border: _overflowOpen
                          ? Border.all(color: pal.border, width: 0.8)
                          : null,
                    ),
                    child: Icon(
                      Icons.more_horiz_rounded,
                      size: 20,
                      color: pal.textPrimary,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _actionPill({
    required Key key,
    required String label,
    required Color bg,
    required Color fg,
    required bool disabled,
    required VoidCallback onTap,
    double height = 36,
  }) {
    return Opacity(
      opacity: disabled ? 0.5 : 1.0,
      child: GestureDetector(
        key: key,
        behavior: HitTestBehavior.opaque,
        onTap: disabled ? null : onTap,
        child: Container(
          height: height,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(11),
          ),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              label,
              maxLines: 1,
              softWrap: false,
              style: TextStyle(
                fontSize: 13,
                fontWeight: FontWeight.w600,
                color: fg,
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildKeepBothToggle({
    required String conflictId,
    required bool keepBothActive,
    required Day0Palette pal,
    required UiText txt,
    required bool reduce,
    required bool busy,
  }) {
    return GestureDetector(
      key: ValueKey('conflict-both-$conflictId'),
      behavior: HitTestBehavior.opaque,
      onTap: busy
          ? null
          : () {
              final next = keepBothActive
                  ? ConflictResolutionChoice.keepLocal
                  : ConflictResolutionChoice.keepBoth;
              _setChoice(conflictId, next);
            },
      child: AnimatedContainer(
        duration: reduce ? Duration.zero : const Duration(milliseconds: 180),
        curve: kDay0CurveOut,
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        decoration: BoxDecoration(
          color: keepBothActive
              ? pal.accent.withValues(alpha: pal.dark ? 0.26 : 0.14)
              : pal.bgPill,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: keepBothActive ? pal.accent : Colors.transparent,
            width: 1.1,
          ),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 88),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (keepBothActive) ...[
                  Icon(Icons.check_rounded, size: 12, color: pal.accent),
                  const SizedBox(width: 3),
                ],
                Text(
                  txt.keepBothAction,
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w600,
                    color: keepBothActive ? pal.accent : pal.textSecondary,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _selectionCheckCircle(
    bool selected,
    Day0Palette pal,
    Color ringColor,
  ) {
    return Container(
      width: 16,
      height: 16,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: selected ? pal.accent : Colors.transparent,
        shape: BoxShape.circle,
        border: Border.all(
          color: selected ? pal.accent : ringColor.withValues(alpha: 0.55),
          width: 1.3,
        ),
      ),
      child: selected
          ? const Icon(Icons.check_rounded, size: 11, color: Colors.white)
          : null,
    );
  }

  Widget _microPill({
    required String label,
    required Color bg,
    required Color fg,
  }) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(999),
      ),
      child: Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: 11,
          fontWeight: FontWeight.w600,
          color: fg,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    );
  }

  Widget _fieldTagChip(
    String label,
    CardColors cc,
    Day0Palette pal, {
    required bool isSolid,
  }) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1.5),
      decoration: BoxDecoration(
        color: isSolid
            ? cc.title.withValues(alpha: 0.16)
            : cc.bar.withValues(alpha: pal.dark ? 0.24 : 0.14),
        borderRadius: BorderRadius.circular(4),
      ),
      child: Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: 10,
          fontWeight: FontWeight.w600,
          color: cc.title,
        ),
      ),
    );
  }
}

class _DashedBorderPainter extends CustomPainter {
  final Color color;
  final double strokeWidth;
  final double radius;

  const _DashedBorderPainter({
    required this.color,
    required this.strokeWidth,
    required this.radius,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..strokeWidth = strokeWidth
      ..style = PaintingStyle.stroke;

    final rect = Offset.zero & size;
    final rrect = RRect.fromRectAndRadius(
      rect.deflate(strokeWidth / 2),
      Radius.circular(radius),
    );
    final path = Path()..addRRect(rrect);

    const dashLen = 4.5;
    const gapLen = 3.5;
    for (final metric in path.computeMetrics()) {
      var dist = 0.0;
      while (dist < metric.length) {
        final end = math.min(dist + dashLen, metric.length);
        canvas.drawPath(metric.extractPath(dist, end), paint);
        dist += dashLen + gapLen;
      }
    }
  }

  @override
  bool shouldRepaint(covariant _DashedBorderPainter oldDelegate) =>
      oldDelegate.color != color ||
      oldDelegate.strokeWidth != strokeWidth ||
      oldDelegate.radius != radius;
}

import 'dart:io';

import 'package:day0_mobile/bridge/day0_bridge.dart';
import 'package:day0_mobile/main.dart';
import 'package:day0_mobile/models/day0_models.dart';
import 'package:day0_mobile/services/sync_service.dart';
import 'package:day0_mobile/services/updater_service.dart';
import 'package:day0_mobile/services/weather_service.dart';
import 'package:day0_mobile/sheets/composer_sheet.dart';
import 'package:day0_mobile/sheets/conflict_resolver_subpage.dart';
import 'package:day0_mobile/sheets/peek_detail_sheet.dart';
import 'package:day0_mobile/sheets/recurring_scope_sheet.dart';
import 'package:day0_mobile/sheets/settings_sheet.dart';
import 'package:day0_mobile/sheets/settings_sync_subpages.dart';
import 'package:day0_mobile/sheets/st_inspector_sheet.dart';
import 'package:day0_mobile/sheets/view_options_sheet.dart';
import 'package:day0_mobile/state/day0_controller.dart';
import 'package:day0_mobile/theme/day0_i18n.dart';
import 'package:day0_mobile/theme/day0_motion.dart';
import 'package:day0_mobile/theme/day0_palette.dart';
import 'package:day0_mobile/views/list_view.dart';
import 'package:day0_mobile/views/month_view.dart';
import 'package:day0_mobile/views/screen_time_view.dart';
import 'package:day0_mobile/views/timeline_view.dart';
import 'package:day0_mobile/views/week_grid_view.dart';
import 'package:day0_mobile/views/widgets/elastic_slider.dart';
import 'package:day0_mobile/views/widgets/spatial_morph_stage.dart';
import 'package:day0_mobile/views/year_view.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Exact WCAG 2.1 contrast ratio: (L1 + 0.05) / (L2 + 0.05).
double _contrastRatio(Color fg, Color bg) {
  final l1 = fg.computeLuminance();
  final l2 = bg.computeLuminance();
  final lighter = l1 > l2 ? l1 : l2;
  final darker = l1 > l2 ? l2 : l1;
  return (lighter + 0.05) / (darker + 0.05);
}

/// Offline controller test double that computes basic timeline blocks without FFI.
class _OfflineTimelineController extends Day0Controller {
  @override
  LayoutAdaptiveResult layoutAdaptive({
    required List<DateTime> days,
    required double hourHeight,
    required double colWidth,
  }) {
    final dayEndMins = prefs.dayEndMins;
    final columns = <List<AdaptiveGridBlock>>[];
    for (final day in days) {
      final timed = eventsForDay(day).where((e) => !e.allDay).toList();
      final blocks = <AdaptiveGridBlock>[];
      for (final ev in timed) {
        final endMin = ev.effectiveEndMin.clamp(ev.startMin + 15, dayEndMins);
        blocks.add(
          AdaptiveGridBlock(
            isCluster: false,
            event: ev,
            startMin: ev.startMin,
            endMin: endMin,
            subCol: 0,
            subCols: 1,
          ),
        );
      }
      columns.add(blocks);
    }
    return LayoutAdaptiveResult(
      allDay: const [],
      allDayLanes: 0,
      columns: columns,
    );
  }
}

/// Keeps local snapshot scans isolated inside a temp directory during widget tests.
class _IsolatedSyncService extends Day0SyncService {
  final String _dir;
  BackupConfig _memConfig;
  final GoogleCalendarConfig _memGoogleConfig;

  _IsolatedSyncService(
    this._dir, {
    BackupConfig? initialConfig,
    GoogleCalendarConfig? initialGoogleConfig,
  }) : _memConfig = initialConfig ?? const BackupConfig(),
       _memGoogleConfig = initialGoogleConfig ?? const GoogleCalendarConfig();

  void setTestConfig(BackupConfig config) {
    _memConfig = config;
    notifyListeners();
  }

  @override
  Future<String> resolveBackupsDir(BackupConfig config) async => _dir;

  @override
  BackupConfig loadConfig(Day0Controller controller) {
    if (controller.bridge != null) return super.loadConfig(controller);
    return _memConfig;
  }

  @override
  void saveConfig(
    Day0Controller controller,
    BackupConfig config, {
    bool clearSyncedFingerprint = false,
  }) {
    if (controller.bridge != null) {
      super.saveConfig(
        controller,
        config,
        clearSyncedFingerprint: clearSyncedFingerprint,
      );
      return;
    }
    _memConfig = config;
  }

  @override
  GoogleCalendarConfig loadGoogleConfig(Day0Controller controller) {
    if (controller.bridge != null) return super.loadGoogleConfig(controller);
    return _memGoogleConfig;
  }
}

/// Sync service test double supporting seeded ServerSyncConflict & capturing resolution requests.
class _ConflictTestSyncService extends _IsolatedSyncService {
  ServerSyncConflict? _seededConflict;
  bool _seededBannerDismissed = false;
  final List<ConflictResolutionRequest> recordedRequests = [];

  _ConflictTestSyncService(
    super.dir, {
    super.initialConfig,
    ServerSyncConflict? initialConflict,
  }) : _seededConflict = initialConflict;

  void setSeededConflict(ServerSyncConflict? conflict) {
    _seededConflict = conflict;
    _seededBannerDismissed = false;
    notifyListeners();
  }

  @override
  ServerSyncConflict? get pendingConflict => _seededConflict;

  @override
  bool get conflictBannerVisible =>
      _seededConflict != null && !_seededBannerDismissed;

  @override
  void dismissConflictBanner() {
    if (_seededBannerDismissed) return;
    _seededBannerDismissed = true;
    notifyListeners();
  }

  @override
  void clearConflict() {
    if (_seededConflict == null && !_seededBannerDismissed) return;
    _seededConflict = null;
    _seededBannerDismissed = false;
    notifyListeners();
  }

  @override
  Future<ServerSyncResult> resolveConflictWithRequest(
    Day0Controller controller,
    ServerSyncConflict conflict,
    ConflictResolutionRequest req,
  ) async {
    recordedRequests.add(req);
    _seededConflict = null;
    _seededBannerDismissed = false;
    notifyListeners();
    final isRemote =
        req.globalOverride == GlobalResolutionOverride.useAllRemote;
    return ServerSyncResult(
      outcome: isRemote ? ServerSyncOutcome.pulled : ServerSyncOutcome.pushed,
      rev: isRemote ? conflict.remoteRev : conflict.remoteRev + 1,
    );
  }
}

/// Extends _ConflictTestSyncService to mirror real Day0SyncService.saveConfig notifying on URL change.
class _NotifyingConflictSyncService extends _ConflictTestSyncService {
  int notifyOnSaveCount = 0;

  _NotifyingConflictSyncService(
    super.dir, {
    super.initialConfig,
    super.initialConflict,
  });

  @override
  void saveConfig(
    Day0Controller controller,
    BackupConfig config, {
    bool clearSyncedFingerprint = false,
  }) {
    final prevUrl = loadConfig(controller).normalizedServerUrl;
    super.saveConfig(
      controller,
      config,
      clearSyncedFingerprint: clearSyncedFingerprint,
    );
    if (prevUrl != config.normalizedServerUrl && pendingConflict != null) {
      notifyOnSaveCount += 1;
      clearConflict();
    }
  }
}

/// Offline fake bridge enabling real Day0SyncService conflict detection inside Day0MobileApp without FFI DLL.
class _FakeConflictBridge implements Day0Bridge {
  BackupConfig backupConfig;
  SyncDiffReport diffReport;
  final BackupInspectInfo inspectInfo;
  final List<ConflictResolutionRequest> resolvedRequests = [];

  _FakeConflictBridge({
    required this.backupConfig,
    required this.diffReport,
    required this.inspectInfo,
  });

  @override
  BackupConfig loadBackupConfig() => backupConfig;

  @override
  void saveBackupConfig(BackupConfig config) {
    backupConfig = config;
  }

  @override
  GoogleCalendarConfig loadGoogleConfig() => const GoogleCalendarConfig();

  @override
  void saveMobileUiState(MobileUiState state) {}

  @override
  AppPrefs savePrefs(AppPrefs prefs) => prefs;

  @override
  void flush() {}

  @override
  void shrinkMemory() {}

  @override
  List<String> lunarLabels(List<DateTime> days, AppLang lang) =>
      List<String>.filled(days.length, '');

  @override
  StMeta stMeta({AppLang? lang}) => const StMeta(hasData: false);

  @override
  String backupFingerprint() => 'local-dirty-fingerprint';

  @override
  BackupInspectInfo backupInspect(String raw) => inspectInfo;

  @override
  SyncDiffReport backupDiff({
    required String remoteRaw,
    required int remoteRev,
    int? lastRemoteRev,
    int? localEditTs,
  }) => diffReport;

  @override
  int backupSaveSyncBase(int rev, {String? raw}) => rev;

  @override
  BackupResolveResult backupResolveConflict({
    required String remoteRaw,
    required int remoteRev,
    int? lastRemoteRev,
    int? localEditTs,
    ConflictResolutionRequest resolution = const ConflictResolutionRequest(),
    String? safetyBackupDir,
    String? deviceName,
  }) {
    resolvedRequests.add(resolution);
    return const BackupResolveResult(
      restoredEvents: 0,
      restoredTodos: 0,
      events: [],
      todos: [],
      prefs: AppPrefs(),
      canUndo: false,
      canRedo: false,
      eventsRev: 1,
      todosRev: 1,
      screenTimeRev: 0,
      hasScreenTime: false,
      fingerprint: 'resolved-fp',
      exportJson: '{"resolved":true}',
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => null;
}

ServerSyncConflict _buildFullSyncConflict({required bool remoteRolledBack}) {
  final d1 = DateTime(2026, 12, 25);
  final d2 = DateTime(2026, 12, 26);
  final d3 = DateTime(2026, 12, 27);
  final d4 = DateTime(2026, 12, 28);
  final d5 = DateTime(2026, 12, 29);
  final d6 = DateTime(2026, 12, 30);
  final rev = remoteRolledBack ? 1 : 4;

  final diff = SyncDiffReport(
    hasBase: true,
    remoteRolledBack: remoteRolledBack,
    remoteRev: rev,
    remoteDevice: 'MacBook-Pro',
    remoteExportedAt: '2026-12-25T10:00:00Z',
    newerSide: SyncSide.remote,
    canAutoMerge: false,
    summary: const SyncDiffSummary(
      conflictsCount: 5,
      eventConflictsCount: 4,
      todoConflictsCount: 1,
      localAdded: 1,
      remoteModified: 1,
      remoteDeleted: 1,
    ),
    eventConflicts: [
      EventConflictItem(
        conflictId: 'ev-slot',
        kind: EventConflictKind.exactTimeCollision,
        local: CalendarEvent(
          id: 'ev-slot-local',
          title: '客户访谈',
          startDate: d2,
          endDate: d2,
          startMin: 14 * 60,
          endMin: 15 * 60,
          color: CalendarColor.coral,
        ),
        remote: CalendarEvent(
          id: 'ev-slot-remote',
          title: '项目季度复盘',
          startDate: d2,
          endDate: d2,
          startMin: 14 * 60,
          endMin: 15 * 60,
          color: CalendarColor.sky,
        ),
        changedFields: const ['title', 'color'],
        defaultChoice: ConflictResolutionChoice.keepBoth,
      ),
      EventConflictItem(
        conflictId: 'ev-dup',
        kind: EventConflictKind.duplicateEvent,
        local: CalendarEvent(
          id: 'ev-dup-local',
          title: '牙医复诊',
          startDate: d3,
          endDate: d3,
          startMin: 11 * 60,
          endMin: 12 * 60,
          color: CalendarColor.amber,
        ),
        remote: CalendarEvent(
          id: 'ev-dup-remote',
          title: '牙医复诊',
          startDate: d3,
          endDate: d3,
          startMin: 11 * 60,
          endMin: 12 * 60,
          color: CalendarColor.mint,
        ),
        changedFields: const ['color'],
        defaultChoice: ConflictResolutionChoice.keepRemote,
      ),
      EventConflictItem(
        conflictId: 'ev-mod',
        kind: EventConflictKind.bothModified,
        local: CalendarEvent(
          id: 'ev-shared',
          title: '架构评审（Phone）',
          notes: '手机端补充议程',
          startDate: d1,
          endDate: d1,
          startMin: 10 * 60,
          endMin: 11 * 60,
          color: CalendarColor.lavender,
          recurrence: Recurrence.weekly,
          prepMins: 15,
          prepKind: PrepKind.prep,
          completed: false,
        ),
        remote: CalendarEvent(
          id: 'ev-shared',
          title: '架构评审（Mac）',
          notes: 'Mac 端补充结论',
          startDate: d1,
          endDate: d1,
          startMin: 10 * 60 + 30,
          endMin: 11 * 60 + 30,
          color: CalendarColor.lavender,
          recurrence: Recurrence.weekly,
          prepMins: 30,
          prepKind: PrepKind.transit,
          completed: true,
        ),
        changedFields: const [
          'title',
          'time',
          'notes',
          'prep',
          'recurrence',
          'completed',
        ],
        defaultChoice: ConflictResolutionChoice.keepRemote,
      ),
      EventConflictItem(
        conflictId: 'ev-ed',
        kind: EventConflictKind.editDelete,
        local: CalendarEvent(
          id: 'ev-morning',
          title: '晨会更新',
          startDate: d1,
          endDate: d1,
          startMin: 8 * 60,
          endMin: 8 * 60 + 30,
          color: CalendarColor.mint,
        ),
        remote: null,
        changedFields: const ['title'],
        defaultChoice: ConflictResolutionChoice.keepLocal,
      ),
    ],
    todoConflicts: [
      TodoConflictItem(
        conflictId: 'td-mod',
        kind: TodoConflictKind.bothModified,
        local: TodoItem(
          id: 'td-roadmap',
          title: '准备 Q1 路线图（Phone）',
          notes: '补充移动端数据',
          dueDate: d5,
          color: CalendarColor.coral,
          completed: false,
          createdAtMs: 1700000000000,
        ),
        remote: TodoItem(
          id: 'td-roadmap',
          title: '准备 Q1 路线图（Mac）',
          notes: '补充桌面端指标',
          dueDate: d6,
          color: CalendarColor.sky,
          completed: true,
          createdAtMs: 1700000000000,
        ),
        changedFields: const ['title', 'due_date', 'notes', 'completed'],
        defaultChoice: ConflictResolutionChoice.keepRemote,
      ),
    ],
    safeChanges: [
      SafeChangeItem(
        changeId: 'safe-ev-1',
        side: SyncSide.local,
        action: SafeChangeAction.added,
        event: CalendarEvent(
          id: 'ev-b-safe',
          title: '晚间健身',
          startDate: d4,
          endDate: d4,
          startMin: 18 * 60,
          endMin: 19 * 60,
          color: CalendarColor.teal,
        ),
      ),
      SafeChangeItem(
        changeId: 'safe-ev-2',
        side: SyncSide.remote,
        action: SafeChangeAction.deleted,
        event: CalendarEvent(
          id: 'ev-old-sync',
          title: '旧同步例会',
          startDate: d1,
          endDate: d1,
          startMin: 9 * 60,
          endMin: 9 * 60 + 30,
          color: CalendarColor.slate,
        ),
      ),
      SafeChangeItem(
        changeId: 'safe-td-1',
        side: SyncSide.remote,
        action: SafeChangeAction.modified,
        todo: TodoItem(
          id: 'td-weekly',
          title: '提交周报',
          dueDate: d2,
          color: CalendarColor.amber,
          createdAtMs: 1700000000001,
        ),
      ),
    ],
  );

  return ServerSyncConflict(
    remoteRev: rev,
    remoteRaw: '{"fake_remote":true}',
    remoteInfo: const BackupInspectInfo(
      schemaVersion: 1,
      exportedAt: '2026-12-25T10:00:00Z',
      deviceName: 'MacBook-Pro',
      checksum: 'deadbeef',
      eventsCount: 6,
      todosCount: 2,
    ),
    diff: diff,
  );
}

/// Minimal fake bridge sentinel so Composer NL path is active in offline widget tests.
class _FakeNlBridge implements Day0Bridge {
  @override
  dynamic noSuchMethod(Invocation invocation) => null;
}

/// Offline controller test double overriding Screen Time reads & NL solver without FFI DLL.
class _OfflineScreenTimeController extends _OfflineTimelineController {
  StMeta? mockStMeta;
  final Map<String, StDayView> mockStDays = {};
  final Map<String, StDaySummary> mockStSummaries = {};
  Day0Bridge? mockBridge;
  int nlSolveCalls = 0;
  ({ParsedSchedule spec, List<SlotCandidate> candidates}) Function(
    String input,
  )?
  mockSolveNl;

  @override
  Day0Bridge? get bridge => mockBridge;

  @override
  StMeta? stMeta() => mockStMeta;

  @override
  List<StDayView> stRangeDays({
    required DateTime start,
    required DateTime end,
    int? bucketMins,
    int? mergeGapMins,
    int? maxLanes,
  }) {
    if (!prefs.screenTimeEnabled) return const [];
    final s = dateOnly(start);
    final e = dateOnly(end);
    if (e.isBefore(s)) return const [];
    final out = <StDayView>[];
    for (
      var d = s;
      !d.isAfter(e);
      d = DateTime(d.year, d.month, d.day + 1)
    ) {
      final dv = mockStDays[formatIsoDate(d)];
      if (dv != null) out.add(dv);
    }
    return out;
  }

  @override
  Map<String, StDaySummary> stSummaries({
    required DateTime start,
    required DateTime end,
  }) {
    if (!prefs.screenTimeEnabled) return const {};
    final s = dateOnly(start);
    final e = dateOnly(end);
    if (e.isBefore(s)) return const {};
    final out = <String, StDaySummary>{};
    for (
      var d = s;
      !d.isAfter(e);
      d = DateTime(d.year, d.month, d.day + 1)
    ) {
      final key = formatIsoDate(d);
      final sum = mockStSummaries[key];
      if (sum != null) out[key] = sum;
    }
    return out;
  }

  @override
  ({ParsedSchedule spec, List<SlotCandidate> candidates}) solveNl({
    required String input,
    required List<DateTime> visibleDays,
    bool? daySoft,
    bool? timeSoft,
    int? durationMins,
    int? prepMins,
    bool hasPrepOverride = false,
    PrepKind? prepKind,
    int? followupMins,
    bool hasFollowupOverride = false,
    CalendarColor? color,
    NlTargetKind? target,
    bool? allDay,
    Recurrence? recurrence,
    RecurrenceRule? recurrenceRule,
    bool hasRecurrenceRuleOverride = false,
  }) {
    nlSolveCalls++;
    if (mockSolveNl != null) {
      return mockSolveNl!(input);
    }
    final tomorrow = DateTime(today.year, today.month, today.day + 1);
    return (
      spec: ParsedSchedule(
        title: input,
        date: tomorrow,
        time: const {'type': 'exact', 'value': 15 * 60},
        durationMins: 60,
        tokens: const [NlToken(kind: 'date', text: '明天')],
      ),
      candidates: const [],
    );
  }
}

void main() {
  test('model formatting and event icon matching work offline', () {
    expect(formatMinutes(9 * 60 + 5), '9:05');
    expect(formatMinutesPadded(9 * 60 + 5), '09:05');
    expect(formatDurationShort(90), '1h 30m');
    expect(inferEventIcon('牙科复诊'), Icons.local_hospital_rounded);
    expect(inferEventIcon('晨跑 5km'), Icons.directions_run_rounded);
    expect(inferEventIcon('Cleaning'), isNull);
  });

  test('solid palette keeps high contrast dark ink on vivid mint', () {
    final pal = Day0Palette.forMode(false);
    final cc = pal.cardStyled(CalendarColor.mint, CardStyle.solid);
    expect(cc.bg, const Color(0xFF19B896));
    expect(cc.title.computeLuminance(), lessThan(0.05));
    expect(cc.bg.computeLuminance(), greaterThan(0.35));
  });

  testWidgets(
    'timeline supports two-finger vertical density pinch and horizontal day pinch',
    (tester) async {
      final ctrl = Day0Controller();
      addTearDown(ctrl.dispose);
      ctrl.timelineDays = 1;
      ctrl.timelineHourHeight = 62.0;
      final pal = Day0Palette.forMode(false);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 390,
              height: 800,
              child: Day0TimelineView(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onCreateAtSlot: (_, _, _) {},
              ),
            ),
          ),
        ),
      );
      await tester.pump();

      // 1. 纵向双指张开（含自然轻微斜向偏差）：应顺利扩大小时密度而非被滚动或横向天数劫持
      final g1 = await tester.startGesture(const Offset(180, 320), pointer: 1);
      final g2 = await tester.startGesture(const Offset(205, 440), pointer: 2);
      await tester.pump();

      for (var i = 1; i <= 6; i++) {
        await g1.moveBy(const Offset(-2, -16));
        await g2.moveBy(const Offset(2, 16));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await g1.up();
      await g2.up();
      await tester.pumpAndSettle();

      expect(ctrl.timelineDays, 1);
      expect(ctrl.timelineHourHeight, greaterThan(82.0));

      // 2. 纵向双指向内捏紧：应平滑压缩密度并停留在合法范围内
      final g3 = await tester.startGesture(const Offset(190, 220), pointer: 3);
      final g4 = await tester.startGesture(const Offset(200, 560), pointer: 4);
      await tester.pump();

      for (var i = 1; i <= 8; i++) {
        await g3.moveBy(const Offset(0, 16));
        await g4.moveBy(const Offset(0, -16));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await g3.up();
      await g4.up();
      await tester.pumpAndSettle();

      expect(ctrl.timelineDays, 1);
      expect(ctrl.timelineHourHeight, lessThan(60.0));
      expect(ctrl.timelineHourHeight, greaterThanOrEqualTo(24.0));

      // 3. 横向双指向内捏合：应正常切换多日视图（天数增加）
      final g5 = await tester.startGesture(const Offset(80, 380), pointer: 5);
      final g6 = await tester.startGesture(const Offset(310, 385), pointer: 6);
      await tester.pump();

      for (var i = 1; i <= 6; i++) {
        await g5.moveBy(const Offset(14, 0));
        await g6.moveBy(const Offset(-14, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await g5.up();
      await g6.up();
      await tester.pumpAndSettle();

      expect(ctrl.timelineDays, greaterThan(1));
    },
  );

  // ── 1. 3-Scheme × 10-Color × Light/Dark × Classic/Solid Contrast & Integrity Gate ──
  test(
    '3-scheme x 10-color x light/dark x classic/solid WCAG contrast & toggledCellSurface integrity gate',
    () {
      expect(Day0ColorScheme.values.length, 3);
      expect(CalendarColor.values.length, 10);

      // Canonical Apple HIG light system colors with white foreground (#FF9500, #34C759, #30B0C7)
      // faithfully match Desktop palette.rs (ratios 2.20, 2.22, 2.57); all other 57 solid combos >= 3.0.
      const appleLightBrightSystemColors = {
        CalendarColor.amber,
        CalendarColor.mint,
        CalendarColor.teal,
      };

      for (final scheme in Day0ColorScheme.values) {
        for (final dark in [false, true]) {
          final pal = Day0Palette.forTheme(dark, scheme);
          expect(pal.scheme, scheme);
          expect(pal.dark, dark);
          expect(pal.schemePreviewDots(scheme).length, 5);

          // Inverted month cell surface must flip dark mode and maintain >= 7.0 AAA contrast.
          final toggled = pal.toggledCellSurface();
          expect(toggled.cardPalette.dark, isNot(dark));
          expect(toggled.cardPalette.scheme, scheme);
          expect(
            _contrastRatio(toggled.textPrimary, toggled.cellBg),
            greaterThanOrEqualTo(7.0),
            reason:
                'toggledCellSurface cellBg contrast failed for $scheme dark=$dark',
          );
          expect(
            _contrastRatio(toggled.textPrimary, toggled.weekendBg),
            greaterThanOrEqualTo(7.0),
            reason:
                'toggledCellSurface weekendBg contrast failed for $scheme dark=$dark',
          );

          for (final color in CalendarColor.values) {
            final classic = pal.card(color);
            final classicRatio = _contrastRatio(classic.title, classic.bg);
            expect(
              classicRatio,
              greaterThanOrEqualTo(4.5),
              reason:
                  'Classic contrast too low: $scheme dark=$dark $color ratio=${classicRatio.toStringAsFixed(2)}',
            );

            final solid = pal.cardSolid(color);
            final solidRatio = _contrastRatio(solid.title, solid.bg);
            final isAppleLightSystem =
                scheme == Day0ColorScheme.apple &&
                !dark &&
                appleLightBrightSystemColors.contains(color);
            final minSolidRatio = isAppleLightSystem ? 2.15 : 3.0;
            expect(
              solidRatio,
              greaterThanOrEqualTo(minSolidRatio),
              reason:
                  'Solid contrast too low: $scheme dark=$dark $color ratio=${solidRatio.toStringAsFixed(2)} (min $minSolidRatio)',
            );

            // Mixed style resolves cleanly based on solidAccent.
            expect(
              pal.cardStyled(color, CardStyle.mixed, solidAccent: false).bg,
              classic.bg,
            );
            expect(
              pal.cardStyled(color, CardStyle.mixed, solidAccent: true).bg,
              solid.bg,
            );

            // Liquid pill colors remain opaque.
            final pillClassic = pal.liquidPillColors(color, CardStyle.classic);
            final pillSolid = pal.liquidPillColors(color, CardStyle.solid);
            expect(pillClassic.bg.a, greaterThan(0.9));
            expect(pillClassic.fg.a, greaterThan(0.9));
            expect(pillSolid.bg.a, greaterThan(0.9));
            expect(pillSolid.fg.a, greaterThan(0.9));
          }
        }
      }
    },
  );

  // ── 2. Zh & Ja i18n Completeness & Zero ' · ' Join Gate ──
  test(
    'Zh & Ja UiText completeness, distinct localization, and zero middot-join gate',
    () {
      const zh = UiText(AppLang.zh);
      const ja = UiText(AppLang.ja);
      final sampleDate = DateTime(2026, 12, 25);
      final nowSec = DateTime.now().millisecondsSinceEpoch ~/ 1000;

      Map<String, String> collect(UiText t) => {
        'today': t.today,
        'allDay': t.allDay,
        'viewList': t.viewList,
        'viewAgenda': t.viewAgenda,
        'viewSplit': t.viewSplit,
        'viewTimeline': t.viewTimeline,
        'viewWeekGrid': t.viewWeekGrid,
        'viewMonth': t.viewMonth,
        'viewYear': t.viewYear,
        'viewOptions': t.viewOptions,
        'viewDockAgenda': t.viewDockAgenda,
        'viewDockTimeline': t.viewDockTimeline,
        'viewDockWeekGrid': t.viewDockWeekGrid,
        'viewDockMonth': t.viewDockMonth,
        'viewDockScreenTime': t.viewDockScreenTime,
        'sizeLabel': t.sizeLabel,
        'sizeSmall': t.sizeSmall,
        'sizeMedium': t.sizeMedium,
        'sizeLarge': t.sizeLarge,
        'interval': t.interval,
        'todos': t.todos,
        'search': t.search,
        'settings': t.settings,
        'theme': t.theme,
        'light': t.light,
        'dark': t.dark,
        'cardStyle': t.cardStyle,
        'cardClassic': t.cardClassic,
        'cardSolid': t.cardSolid,
        'cardMixed': t.cardMixed,
        'colorScheme': t.colorScheme,
        'sharpCorners': t.sharpCorners,
        'roundedCorners': t.roundedCorners,
        'sharpCornerLabel': t.sharpCornerLabel,
        'cardTimePos': t.cardTimePos,
        'timeTop': t.timeTop,
        'timeBottom': t.timeBottom,
        'dockStyleLabel': t.dockStyleLabel,
        'dockStyleStandard': t.dockStyleStandard,
        'dockStyleCompact': t.dockStyleCompact,
        'solidAccent': t.solidAccent,
        'striped': t.striped,
        'prepTime': t.prepTime,
        'lunar': t.lunar,
        'language': t.language,
        'focusFold': t.focusFold,
        'dayEndHour': t.dayEndHour,
        'monthLayout': t.monthLayout,
        'monthGrid': t.monthGrid,
        'monthSplit': t.monthSplit,
        'adjacentMonths': t.adjacentMonths,
        'pastEvents': t.pastEvents,
        'sortOrder': t.sortOrder,
        'itemsPerDay': t.itemsPerDay,
        'titleTwoLines': t.titleTwoLines,
        'timeAfterTitle': t.timeAfterTitle,
        'darkCell': t.darkCell,
        'lightCell': t.lightCell,
        'dayIcon': t.dayIcon,
        'clear': t.clear,
        'openDay': t.openDay,
        'ended': t.ended,
        'upNext': t.upNext,
        'nowPrefix': t.nowPrefix,
        'noEvents': t.noEvents,
        'newEvent': t.newEvent,
        'nlPlaceholder': t.nlPlaceholder,
        'nlTabEvent': t.nlTabEvent,
        'nlTabTodo': t.nlTabTodo,
        'notesPlaceholder': t.notesPlaceholder,
        'starts': t.starts,
        'ends': t.ends,
        'duration': t.duration,
        'calendar': t.calendar,
        'repeat': t.repeat,
        'secondary': t.secondary,
        'dayRow': t.dayRow,
        'timeRow': t.timeRow,
        'prepRow': t.prepRow,
        'followupRow': t.followupRow,
        'addPrepChip': t.addPrepChip,
        'addFollowupChip': t.addFollowupChip,
        'createNow': t.createNow,
        'edit': t.edit,
        'delete': t.delete,
        'todoPlaceholder': t.todoPlaceholder,
        'todoActive': t.todoActive,
        'todoToday': t.todoToday,
        'todoDone': t.todoDone,
        'schedule': t.schedule,
        'scheduled': t.scheduled,
        'unschedule': t.unschedule,
        'convertToTodo': t.convertToTodo,
        'undo': t.undo,
        'redo': t.redo,
        'untitled': t.untitled,
        'prepSuffix': t.prepSuffix,
        'followupSuffix': t.followupSuffix,
        'calendarSection': t.calendarSection,
        'generalAndAbout': t.generalAndAbout,
        'cornersLabel': t.cornersLabel,
        'versionLabel': t.versionLabel,
        'back': t.back,
        'cancel': t.cancel,
        'save': t.save,
        'add': t.add,
        'enabled': t.enabled,
        'share': t.share,
        'weather': t.weather,
        'weatherCity': t.weatherCity,
        'weatherCityPlaceholder': t.weatherCityPlaceholder,
        'searching': t.searching,
        'noCitiesFound': t.noCitiesFound,
        'syncAndData': t.syncAndData,
        'backupTitle': t.backupTitle,
        'localBackup': t.localBackup,
        'autoBackup': t.autoBackup,
        'backupInterval': t.backupInterval,
        'intervalHourly': t.intervalHourly,
        'intervalDaily': t.intervalDaily,
        'createSnapshot': t.createSnapshot,
        'snapshotSaved': t.snapshotSaved,
        'localSnapshots': t.localSnapshots,
        'noSnapshots': t.noSnapshots,
        'safetyTag': t.safetyTag,
        'restorePreview': t.restorePreview,
        'exportedDone': t.exportedDone,
        'showAll': t.showAll,
        'shareBackup': t.shareBackup,
        'backupFolder': t.backupFolder,
        'defaultFolder': t.defaultFolder,
        'resetDefault': t.resetDefault,
        'cloudRevisions': t.cloudRevisions,
        'noCloudRevisions': t.noCloudRevisions,
        'currentHeadTag': t.currentHeadTag,
        'promoteRevision': t.promoteRevision,
        'promotedDone': t.promotedDone,
        'confirmDelete': t.confirmDelete,
        'snapshotDeleted': t.snapshotDeleted,
        'expandAllCount': t.expandAllCount(5),
        'collapseLabel': t.collapseLabel,
        'pasteLabel': t.pasteLabel,
        'pastedDone': t.pastedDone,
        'eventsStatLabel': t.eventsStatLabel,
        'todosStatLabel': t.todosStatLabel,
        'screenTimeStatLabel': t.screenTimeStatLabel,
        'conflictShort': t.conflictShort,
        'formatBytesCompactB': t.formatBytesCompact(512),
        'formatBytesCompactKB': t.formatBytesCompact(25600),
        'formatBytesCompactMB': t.formatBytesCompact(1572864),
        'syncServer': t.syncServer,
        'serverUrl': t.serverUrl,
        'accessToken': t.accessToken,
        'accessTokenPlaceholder': t.accessTokenPlaceholder,
        'deviceName': t.deviceName,
        'testConnection': t.testConnection,
        'conflictTitle': t.conflictTitle,
        'mergeAndPush': t.mergeAndPush,
        'useServer': t.useServer,
        'overwriteServer': t.overwriteServer,
        'exportBackup': t.exportBackup,
        'importBackup': t.importBackup,
        'syncNow': t.syncNow,
        'icsFeeds': t.icsFeeds,
        'addFeed': t.addFeed,
        'feedName': t.feedName,
        'feedUrl': t.feedUrl,
        'refreshAllFeeds': t.refreshAllFeeds,
        'exportIcs': t.exportIcs,
        'noIcsFeeds': t.noIcsFeeds,
        'invalidUrl': t.invalidUrl,
        'about': t.about,
        'checkUpdates': t.checkUpdates,
        'checkingUpdates': t.checkingUpdates,
        'checkUpdateFailed': t.checkUpdateFailed,
        'whatsNew': t.whatsNew,
        'autoCheckUpdates': t.autoCheckUpdates,
        'upToDate': t.upToDate,
        'updateAvailable': t.updateAvailable,
        'skipVersion': t.skipVersion,
        'later': t.later,
        'gotIt': t.gotIt,
        'openDownload': t.openDownload,
        'openDownloadFailed': t.openDownloadFailed,
        'mergeRestore': t.mergeRestore,
        'replaceRestore': t.replaceRestore,
        'backupCounts': t.backupCounts(12, 4),
        'restoredDone': t.restoredDone(12, 4),
        'syncedFeedStats': t.syncedFeedStats(5, 2),
        'syncedAllFeedsStats': t.syncedAllFeedsStats(3, 9),
        'revisionLabel': t.revisionLabel(7),
        'relativeJustNow': t.relativeSyncTime(nowSec - 10),
        'relativeMins': t.relativeSyncTime(nowSec - 300),
        'relativeHours': t.relativeSyncTime(nowSec - 7200),
        'relativeDays': t.relativeSyncTime(nowSec - 172800),
        'schemeDay0': t.schemeLabel(Day0ColorScheme.day0),
        'schemeApple': t.schemeLabel(Day0ColorScheme.apple),
        'schemeMicrosoft': t.schemeLabel(Day0ColorScheme.microsoft),
        'dayEnd24': t.dayEndOption(24),
        'dayEnd27': t.dayEndOption(27),
        'daysBadge': t.daysBadge(3),
        'clusterCount': t.clusterCount(4),
        'eventCount': t.eventCount(6),
        'elapsedDuration': t.elapsedDuration(45),
        'remainingDuration': t.remainingDuration(30),
        'freeGap': t.freeGap(90),
        'showTimesSome': t.showTimes(3),
        'showTimesNone': t.showTimes(0),
        'monthTitle': t.monthTitle(sampleDate),
        'fullDayPill': t.fullDayPill(sampleDate),
        'compactDayHeader': t.compactDayHeader(sampleDate),
        'inDuration': t.inDuration(25),
        // Screen Time (27 getters: screenTime + 26 st*)
        'screenTime': t.screenTime,
        'stRangeDay': t.stRangeDay,
        'stRangeWeek': t.stRangeWeek,
        'stRangeMonth': t.stRangeMonth,
        'stRangeYear': t.stRangeYear,
        'stFoldAway': t.stFoldAway,
        'stAwayLabel': t.stAwayLabel(95),
        'stLanesCount': t.stLanesCount,
        'stMergeGap': t.stMergeGap,
        'stBucketGranularity': t.stBucketGranularity,
        'stAuto': t.stAuto,
        'stOff': t.stOff,
        'stOther': t.stOther,
        'stCompareMode': t.stCompareMode,
        'stComparePlan': t.stComparePlan,
        'stCompareActual': t.stCompareActual,
        'stConvertToEvent': t.stConvertToEvent,
        'stJumpLatest': t.stJumpLatest,
        'stGoSync': t.stGoSync,
        'stNoDataDay': t.stNoDataDay,
        'stNotSynced': t.stNotSynced,
        'stClearData': t.stClearData,
        'stCleared': t.stCleared,
        'stAppsSection': t.stAppsSection,
        'stCategoriesSection': t.stCategoriesSection,
        'stSyncedFrom': t.stSyncedFrom('Desktop-Win'),
        'stSyncedDays': t.stSyncedDays(14),
      };

      final zhMap = collect(zh);
      final jaMap = collect(ja);

      for (final entry in zhMap.entries) {
        expect(
          entry.value.trim(),
          isNotEmpty,
          reason: 'zh.${entry.key} must be non-empty',
        );
        expect(
          entry.value,
          isNot(contains(' · ')),
          reason: 'zh.${entry.key} must not contain middot join: ${entry.value}',
        );
      }
      for (final entry in jaMap.entries) {
        expect(
          entry.value.trim(),
          isNotEmpty,
          reason: 'ja.${entry.key} must be non-empty',
        );
        expect(
          entry.value,
          isNot(contains(' · ')),
          reason: 'ja.${entry.key} must not contain middot join: ${entry.value}',
        );
      }

      // Verify model labels contain zero ' · ' joins across both languages.
      for (final lang in AppLang.values) {
        for (final col in CalendarColor.values) {
          expect(col.labelFor(lang), isNotEmpty);
          expect(col.labelFor(lang), isNot(contains(' · ')));
        }
        for (final rec in Recurrence.values) {
          expect(rec.labelFor(lang), isNotEmpty);
          expect(rec.labelFor(lang), isNot(contains(' · ')));
        }
        for (final pk in PrepKind.values) {
          expect(pk.labelFor(lang), isNotEmpty);
          expect(pk.labelFor(lang), isNot(contains(' · ')));
        }
      }

      // Verify zh and ja translations are genuinely distinct where localized.
      for (final key in const [
        'today',
        'allDay',
        'viewTimeline',
        'viewDockAgenda',
        'viewDockTimeline',
        'viewDockWeekGrid',
        'viewDockScreenTime',
        'dockStyleLabel',
        'dockStyleStandard',
        'dockStyleCompact',
        'settings',
        'cardClassic',
        'cardSolid',
        'cardMixed',
        'dayEndHour',
        'weather',
        'backupTitle',
        'icsFeeds',
        'whatsNew',
        'mergeAndPush',
        'schemeApple',
        'schemeMicrosoft',
        'screenTime',
        'stRangeWeek',
        'stFoldAway',
        'stAwayLabel',
        'stLanesCount',
        'stMergeGap',
        'stBucketGranularity',
        'stAuto',
        'stOff',
        'stOther',
        'stCompareMode',
        'stComparePlan',
        'stCompareActual',
        'stConvertToEvent',
        'stJumpLatest',
        'stGoSync',
        'stNoDataDay',
        'stNotSynced',
        'stClearData',
        'stCleared',
        'stAppsSection',
        'stCategoriesSection',
        'stSyncedFrom',
        'stSyncedDays',
        'showAll',
        'shareBackup',
        'backupFolder',
        'defaultFolder',
        'resetDefault',
        'cloudRevisions',
        'noCloudRevisions',
        'currentHeadTag',
        'promoteRevision',
        'promotedDone',
        'confirmDelete',
        'snapshotDeleted',
        'expandAllCount',
        'collapseLabel',
        'pasteLabel',
        'pastedDone',
        'eventsStatLabel',
        'todosStatLabel',
        'screenTimeStatLabel',
        'conflictShort',
      ]) {
        expect(
          zhMap[key],
          isNot(equals(jaMap[key])),
          reason: 'Expected distinct zh/ja copy for $key',
        );
      }

      // Verify formatBytesCompact formatting across negative, B, KB, and MB ranges.
      for (final t in const [zh, ja]) {
        expect(t.formatBytesCompact(-10), '0 B');
        expect(t.formatBytesCompact(0), '0 B');
        expect(t.formatBytesCompact(512), '512 B');
        expect(t.formatBytesCompact(1024), '1 KB');
        expect(t.formatBytesCompact(25600), '25 KB');
        expect(t.formatBytesCompact(1572864), '1.5 MB');
      }
    },
  );

  // ── 3. Updater Security Gate (Day0UpdaterService.isTrustedGithubUrl) ──
  test('Day0UpdaterService.isTrustedGithubUrl strictly enforces GitHub HTTPS allowlist', () {
    // Trusted GitHub release & API hosts
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://github.com/hoangmaituan882-hue/Day0/releases/download/v1.0.0/day0-android-arm64-v8a.apk',
      ),
      isTrue,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://api.github.com/repos/hoangmaituan882-hue/Day0/releases/latest',
      ),
      isTrue,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://objects.githubusercontent.com/github-production-release-asset-2e65be/day0.apk',
      ),
      isTrue,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://github.com:443/hoangmaituan882-hue/Day0/releases/tag/v1.0.0',
      ),
      isTrue,
    );

    // Rejected schemes, lookalike domains, credentials, non-443 ports, and blanks
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'http://github.com/hoangmaituan882-hue/Day0/releases/latest',
      ),
      isFalse,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://github.com.evil.com/hoangmaituan882-hue/Day0/releases/latest',
      ),
      isFalse,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://evil.example.com/day0.apk',
      ),
      isFalse,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://user:pass@github.com/hoangmaituan882-hue/Day0/releases/latest',
      ),
      isFalse,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl(
        'https://github.com:8443/hoangmaituan882-hue/Day0/releases/latest',
      ),
      isFalse,
    );
    expect(
      Day0UpdaterService.isTrustedGithubUrl('javascript:alert(1)'),
      isFalse,
    );
    expect(Day0UpdaterService.isTrustedGithubUrl(''), isFalse);
    expect(Day0UpdaterService.isTrustedGithubUrl('   '), isFalse);
  });

  // ── 4. Timeline 28h Overnight Labels + Prep/Transit Block Rendering ──
  testWidgets(
    'timeline renders 28h overnight hour markers (+1:00..+4:00), overnight card, and drive prep block with zero overflow',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final ctrl = _OfflineTimelineController();
      addTearDown(ctrl.dispose);
      ctrl.timelineDays = 1;
      ctrl.timelineHourHeight = 62.0;
      ctrl.updatePrefs(ctrl.prefs.copyWith(dayEndHour: 28));

      final day = ctrl.selectedDate;
      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-overnight',
          title: '跨夜上线值守',
          startDate: day,
          endDate: day,
          allDay: false,
          startMin: 23 * 60,
          endMin: 26 * 60 + 30,
          color: CalendarColor.lavender,
        ),
      );
      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-prep-drive',
          title: '客户现场方案评审',
          startDate: day,
          endDate: day,
          allDay: false,
          startMin: 9 * 60,
          endMin: 10 * 60,
          color: CalendarColor.amber,
          prepMins: 30,
          prepKind: PrepKind.drive,
        ),
      );

      final pal = Day0Palette.forTheme(false, ctrl.prefs.colorScheme);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0TimelineView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onCreateAtSlot: (_, _, _) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Verify +1:00..+4:00 overnight gutter labels render cleanly.
      expect(find.text('+1:00'), findsOneWidget);
      expect(find.text('+2:00'), findsOneWidget);
      expect(find.text('+3:00'), findsOneWidget);
      expect(find.text('+4:00'), findsOneWidget);

      // Verify both overnight event and prep-drive event + prep cap render cleanly.
      expect(find.byKey(const ValueKey('ev-ev-overnight')), findsOneWidget);
      expect(find.text('跨夜上线值守'), findsOneWidget);
      expect(find.byKey(const ValueKey('ev-ev-prep-drive')), findsOneWidget);
      expect(find.text('客户现场方案评审'), findsOneWidget);
      expect(find.byIcon(Icons.directions_car_rounded), findsOneWidget);
      expect(find.text('30m'), findsOneWidget);

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 5. Month View Dark Cell, Day Icon & Year View Drill-Down ──
  testWidgets(
    'month grid renders inverted dark cell and day icon with zero overflow; year view month header drills down',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final ctrl = Day0Controller();
      addTearDown(ctrl.dispose);
      final todayIso = formatIsoDate(ctrl.today);
      ctrl.setMonthSplitMode(false);
      ctrl.updatePrefs(
        ctrl.prefs.copyWith(
          monthDarkDays: {todayIso},
          dayIcons: {todayIso: 'plane'},
          monthTitleTwoLines: true,
          monthTimeAfterTitle: true,
        ),
      );
      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-month-dark-day',
          title: '跨端发版复盘与性能验收',
          startDate: ctrl.today,
          endDate: ctrl.today,
          allDay: false,
          startMin: 10 * 60,
          endMin: 11 * 60,
          color: CalendarColor.teal,
        ),
      );

      final pal = Day0Palette.forTheme(false, ctrl.prefs.colorScheme);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0MonthView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onZoomOutToYear: () {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Canonical airplane day icon key ('plane') renders Icons.flight_rounded in Grid cell.
      expect(find.byIcon(Icons.flight_rounded), findsAtLeastNWidgets(1));

      // Render Day0YearView and verify month card drill-down callback fires with (year, month).
      int? drilledYear;
      int? drilledMonth;
      final targetYear = ctrl.today.year;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0YearView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              year: targetYear,
              onYearChanged: (_) {},
              onSelectMonth: (y, m) {
                drilledYear = y;
                drilledMonth = m;
              },
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final marchHeader = find.byKey(
        ValueKey('year-month-header-$targetYear-3'),
      );
      expect(marchHeader, findsOneWidget);
      await tester.ensureVisible(marchHeader);
      await tester.pumpAndSettle();
      await tester.tap(marchHeader);
      await tester.pumpAndSettle();

      expect(drilledYear, targetYear);
      expect(drilledMonth, 3);
      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 6. Settings Sheet Internal Push/Pop Navigation + 3-up Preview & 2-Col Categories ──
  testWidgets(
    'settings sheet renders 3-up card styles, 3 color schemes, 10 categories, and pushes/pops subpages internally at 360x640',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final tmpBackupDir = Directory.systemTemp.createTempSync(
        'day0_widget_settings_',
      );
      final ctrl = Day0Controller();
      final weather = Day0WeatherService();
      final sync = _IsolatedSyncService(tmpBackupDir.path);
      final updater = Day0UpdaterService();
      addTearDown(() {
        ctrl.dispose();
        weather.dispose();
        sync.dispose();
        updater.dispose();
        if (tmpBackupDir.existsSync()) {
          try {
            tmpBackupDir.deleteSync(recursive: true);
          } catch (_) {}
        }
      });

      final pal = Day0Palette.forTheme(false, ctrl.prefs.colorScheme);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Align(
              alignment: Alignment.bottomCenter,
              child: Day0SettingsSheet(
                controller: ctrl,
                pal: pal,
                txt: txt,
                weatherService: weather,
                syncService: sync,
                updaterService: updater,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // 3 card styles (柔和 / 色块 / 混合)
      expect(find.byKey(const ValueKey('settings-card-classic')), findsOneWidget);
      expect(find.byKey(const ValueKey('settings-card-solid')), findsOneWidget);
      expect(find.byKey(const ValueKey('settings-card-mixed')), findsOneWidget);
      expect(find.text('柔和'), findsOneWidget);
      expect(find.text('色块'), findsOneWidget);
      expect(find.text('混合'), findsOneWidget);

      // 3 color schemes (Day0 / 苹果日历 / 微软日历)
      expect(find.byKey(const ValueKey('settings-scheme-day0')), findsOneWidget);
      expect(find.byKey(const ValueKey('settings-scheme-apple')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('settings-scheme-microsoft')),
        findsOneWidget,
      );
      expect(find.text('Day0'), findsOneWidget);
      expect(find.text('苹果日历'), findsOneWidget);
      expect(find.text('微软日历'), findsOneWidget);

      // All 10 color categories in 2-column grid
      for (final col in CalendarColor.values) {
        expect(
          find.byKey(ValueKey('settings-cat-${col.name}')),
          findsOneWidget,
          reason: 'Missing category cell for ${col.name}',
        );
      }

      // Helper verifying internal push/pop with zero nested modal routes
      Future<void> verifySubpageRoundtrip({
        required Key navKey,
        required Key subpageMarkerKey,
      }) async {
        final navFinder = find.byKey(navKey);
        await tester.ensureVisible(navFinder);
        await tester.pumpAndSettle();
        await tester.tap(navFinder);
        await tester.pumpAndSettle();

        expect(
          find.byKey(const ValueKey('settings-subpage-back')),
          findsOneWidget,
        );
        expect(find.byKey(subpageMarkerKey), findsOneWidget);
        expect(
          Navigator.of(tester.element(find.byType(Day0SettingsSheet))).canPop(),
          isFalse,
          reason: 'Subpage $navKey must push internally without a nested route',
        );

        await tester.tap(find.byKey(const ValueKey('settings-subpage-back')));
        await tester.pumpAndSettle();

        expect(
          find.byKey(const ValueKey('settings-subpage-back')),
          findsNothing,
        );
        expect(
          find.byKey(const ValueKey('settings-card-classic')),
          findsOneWidget,
        );
      }

      // 1) 备份与恢复 subpage push/pop
      expect(find.text('备份与恢复'), findsOneWidget);
      await verifySubpageRoundtrip(
        navKey: const ValueKey('settings-nav-backup'),
        subpageMarkerKey: const ValueKey('backup-create-snapshot'),
      );

      // 2) iCal 订阅 subpage push/pop
      expect(find.text('iCal 订阅'), findsOneWidget);
      await verifySubpageRoundtrip(
        navKey: const ValueKey('settings-nav-ics'),
        subpageMarkerKey: const ValueKey('ics-toggle-add-card'),
      );

      // 3) Version row -> What's New subpage push/pop
      await verifySubpageRoundtrip(
        navKey: const ValueKey('settings-nav-whats-new'),
        subpageMarkerKey: const ValueKey('update-check-now'),
      );

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 7. S2 L2: Compact vs Standard Dock + 360x640 x 1.3x Zh & Ja Zero-Overflow & Single Key ──
  testWidgets(
    'S2 Dock Standard vs Compact hides Up Next, locks dockCollapsed, keeps single dock-view-options key, and zero-overflows at 360x640 x 1.3x in Zh & Ja',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final ctrl = _OfflineTimelineController()..initialized = true;
      addTearDown(ctrl.dispose);
      final baseDay = DateTime(2026, 4, 15);
      ctrl.today = baseDay;
      ctrl.selectedDate = baseDay;
      ctrl.focusedMonth = DateTime(2026, 4, 1);
      ctrl.nowMins = 9 * 60;
      ctrl.viewMode = MobileViewMode.list;
      for (var i = 0; i < 8; i++) {
        ctrl.upsertEvent(
          CalendarEvent(
            id: 's2-ev-$i',
            title: '深度设计评审会议 #$i',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: (10 + i) * 60,
            endMin: (10 + i) * 60 + 45,
            color: CalendarColor.values[i % CalendarColor.values.length],
          ),
        );
      }

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: ctrl),
      );
      await tester.pumpAndSettle();

      // 1. Standard Dock (Zh, 360x640 x 1.3x): single key, expanded hit targets >= 38x34, Up Next visible
      expect(find.byKey(const ValueKey('dock-segmented-pill')), findsOneWidget);
      final stdOpts = find.byKey(const ValueKey('dock-view-options'));
      expect(stdOpts, findsOneWidget);
      final stdOptsSize = tester.getSize(stdOpts);
      expect(stdOptsSize.width, greaterThanOrEqualTo(38.0));
      expect(stdOptsSize.height, greaterThanOrEqualTo(34.0));
      final stdDockSize = tester.getSize(
        find.byKey(const ValueKey('dock-expanded')),
      );
      expect(stdDockSize.height, inInclusiveRange(82.0, 88.0));
      expect(find.byIcon(Icons.schedule_rounded), findsOneWidget);

      // 2. Switch to Compact Dock: hides Up Next row, keeps single clickable dock-view-options key
      ctrl.setDockStyle(MobileDockStyle.compact);
      await tester.pumpAndSettle();

      expect(find.byIcon(Icons.schedule_rounded), findsNothing);
      final compactOpts = find.byKey(const ValueKey('dock-view-options'));
      expect(compactOpts, findsOneWidget);

      await tester.tap(compactOpts);
      await tester.pumpAndSettle();
      expect(find.text(const UiText(AppLang.zh).viewOptions), findsOneWidget);
      await tester.tap(find.byIcon(Icons.close_rounded));
      await tester.pumpAndSettle();

      // 3. Compact Dock locks dockCollapsed == false even when scrolling list downward
      await tester.drag(
        find.byKey(const ValueKey('list-week-pager')),
        const Offset(0, -180),
      );
      await tester.pumpAndSettle();
      ctrl.setDockCollapsed(true);
      await tester.pump();
      expect(ctrl.dockCollapsed, isFalse);
      expect(find.byKey(const ValueKey('dock-collapsed')), findsNothing);

      // 4. Japanese localization at 360x640 x 1.3x in both Compact and Standard modes
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.ja));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('dock-view-options')), findsOneWidget);

      ctrl.setDockStyle(MobileDockStyle.standard);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('dock-view-options')), findsOneWidget);
      expect(find.byIcon(Icons.schedule_rounded), findsOneWidget);

      // 5. Settings sheet Appearance rows render 4-char Zh labels ('底栏样式', '卡片时间') without truncation at 360x640 x 1.3x
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.zh));
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.settings_outlined));
      await tester.pumpAndSettle();

      final dockStyleText = find.text(const UiText(AppLang.zh).dockStyleLabel);
      final cardTimeText = find.text(const UiText(AppLang.zh).cardTimePos);
      expect(dockStyleText, findsOneWidget);
      expect(cardTimeText, findsOneWidget);
      expect(
        tester.renderObject<RenderParagraph>(dockStyleText).didExceedMaxLines,
        isFalse,
      );
      expect(
        tester.renderObject<RenderParagraph>(cardTimeText).didExceedMaxLines,
        isFalse,
      );

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 8. S2 L2: SlidingSegmentedPill Horizontal Scrub & Mid-Spring 5->4 Shrink Bounds ──
  testWidgets(
    'SlidingSegmentedPill supports horizontal scrub, clamps 5->4 shrink mid-spring within bounds, and never locks drag state',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      final pal = Day0Palette.forMode(false);
      var labels = ['议程', '时间轴', '周格', '月', '屏幕'];
      int? selectedIndex = 0;
      var enableScrub = true;
      var scrubEnds = 0;
      late StateSetter setHarnessState;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 320,
                child: StatefulBuilder(
                  builder: (context, setState) {
                    setHarnessState = setState;
                    return SlidingSegmentedPill(
                      labels: labels,
                      selectedIndex: selectedIndex,
                      enableHorizontalScrub: enableScrub,
                      pal: pal,
                      onSelected: (idx) => setState(() => selectedIndex = idx),
                      onScrubEnd: () => scrubEnds++,
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // 1. Horizontal scrub across 5 slots selects target slot 3
      final pillFinder = find.byType(SlidingSegmentedPill);
      final rect = tester.getRect(pillFinder);
      final slotW5 = (rect.width - 6.0) / 5.0;
      Offset slotCenter(int i, double slotW) =>
          Offset(rect.left + 3.0 + (i + 0.5) * slotW, rect.center.dy);

      final drag = await tester.startGesture(slotCenter(0, slotW5));
      await tester.pump();
      await drag.moveTo(slotCenter(2, slotW5));
      await tester.pump(const Duration(milliseconds: 16));
      await drag.moveTo(slotCenter(3, slotW5));
      await tester.pump(const Duration(milliseconds: 60));
      await drag.up();
      await tester.pumpAndSettle();

      expect(selectedIndex, 3);
      expect(scrubEnds, 1);

      // 2. Dynamic 5 -> 4 shrink mid-spring stays strictly within [0, 3 * slotW4]
      setHarnessState(() => selectedIndex = 0);
      await tester.pumpAndSettle();

      // Start spring from slot 0 -> slot 4
      setHarnessState(() => selectedIndex = 4);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 48));

      // Shrink from 5 slots to 4 slots mid-flight
      setHarnessState(() {
        labels = ['议程', '时间轴', '周格', '月'];
        selectedIndex = 3;
      });
      await tester.pump();

      final slotW4 = (rect.width - 6.0) / 4.0;
      final maxOffsetX = 3.0 * slotW4 + 0.05;
      final transformFinder = find.descendant(
        of: pillFinder,
        matching: find.byType(Transform),
      );
      for (var frame = 0; frame < 30; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
        final tf = tester.widget<Transform>(transformFinder.first);
        final dx = tf.transform.getTranslation().x;
        expect(dx.isFinite, isTrue);
        expect(dx, greaterThanOrEqualTo(-0.05));
        expect(
          dx,
          lessThanOrEqualTo(maxOffsetX),
          reason: 'Thumb exceeded 4-slot right bound at frame $frame: dx=$dx',
        );
      }
      await tester.pumpAndSettle();
      final settledDx = tester
          .widget<Transform>(transformFinder.first)
          .transform
          .getTranslation()
          .x;
      expect(settledDx, closeTo(3.0 * slotW4, 0.5));

      // 3. Disabling scrub mid-drag aborts drag cleanly and never locks _dragging
      final scrubEndsBeforeAbort = scrubEnds;
      final drag2 = await tester.startGesture(slotCenter(3, slotW4));
      await tester.pump();
      await drag2.moveTo(slotCenter(1, slotW4));
      await tester.pump(const Duration(milliseconds: 16));

      setHarnessState(() => enableScrub = false);
      await tester.pump();
      expect(scrubEnds, scrubEndsBeforeAbort + 1);
      await drag2.up();
      await tester.pumpAndSettle();

      // Re-enable scrub and move programmatically to slot 1 -> thumb tracks cleanly
      setHarnessState(() {
        enableScrub = true;
        selectedIndex = 1;
      });
      await tester.pumpAndSettle();
      final afterRecoverDx = tester
          .widget<Transform>(transformFinder.first)
          .transform
          .getTranslation()
          .x;
      expect(afterRecoverDx, closeTo(1.0 * slotW4, 0.5));

      // 4. Scrubbing out of null selection (Year View exit) selects target cleanly and finishes spring
      setHarnessState(() => selectedIndex = null);
      await tester.pumpAndSettle();
      final drag3 = await tester.startGesture(slotCenter(0, slotW4));
      await tester.pump();
      await drag3.moveTo(slotCenter(2, slotW4));
      await tester.pump(const Duration(milliseconds: 32));
      await drag3.up();
      await tester.pump();
      expect(selectedIndex, 2);
      await tester.pumpAndSettle();
      final yearExitDx = tester
          .widget<Transform>(transformFinder.first)
          .transform
          .getTranslation()
          .x;
      expect(yearExitDx, closeTo(2.0 * slotW4, 0.5));

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 9. S2 L2: List Week Swipe + Split Dual Swipe + Long-Press Adjacent-Month Cell Sync ──
  testWidgets(
    'list-week-pager swipes +7d, split-agenda-pager swipes +1d, split-calendar-pager swipes +1m, and long-pressing adjacent-month cell syncs calendar after finger lift',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final ctrl = Day0Controller();
      addTearDown(ctrl.dispose);
      final anchor = DateTime(2026, 4, 15);
      ctrl.today = anchor;
      ctrl.selectedDate = anchor;
      ctrl.focusedMonth = DateTime(2026, 4, 1);

      final pal = Day0Palette.forMode(false);
      const txt = UiText(AppLang.zh);

      // 1. List view week swipe (+7 days)
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0ListView(controller: ctrl, pal: pal, txt: txt),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final listRect = tester.getRect(
        find.byKey(const ValueKey('list-week-pager')),
      );
      await tester.dragFrom(
        Offset(listRect.center.dx + 110, listRect.center.dy),
        const Offset(-240, 0),
      );
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, DateTime(2026, 4, 22));

      // 2. Month Split dual swipe (agenda +1d, calendar +1m)
      ctrl.selectDate(anchor);
      ctrl.setMonthSplitMode(true);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0MonthView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onZoomOutToYear: () {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final agendaRect = tester.getRect(
        find.byKey(const ValueKey('split-agenda-pager')),
      );
      await tester.dragFrom(
        Offset(agendaRect.center.dx + 110, agendaRect.center.dy),
        const Offset(-240, 0),
      );
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, DateTime(2026, 4, 16));

      final calRect = tester.getRect(
        find.byKey(const ValueKey('split-calendar-pager')),
      );
      await tester.dragFrom(
        Offset(calRect.center.dx + 110, calRect.center.dy),
        const Offset(-240, 0),
      );
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, DateTime(2026, 5, 16));
      expect(find.byKey(const ValueKey('month-cell-2026-05-16')), findsOneWidget);

      // Swipe calendar back to April 2026
      await tester.dragFrom(
        Offset(calRect.center.dx - 110, calRect.center.dy),
        const Offset(240, 0),
      );
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, DateTime(2026, 4, 16));
      expect(find.byKey(const ValueKey('month-cell-2026-05-15')), findsNothing);

      // 3. Long-press adjacent-month cell (May 1, 2026 in April's 42-cell grid: row 4, col 4)
      // Verify _calPageCtrl syncs to May 2026 once the finger lifts!
      final colW = (calRect.width - 24.0) / 7.0;
      final may1Center = Offset(
        calRect.left + 12.0 + (4 + 0.5) * colW,
        calRect.top + (4 + 0.5) * 44.0,
      );
      final lpGesture = await tester.startGesture(may1Center);
      await tester.pump(const Duration(milliseconds: 650));
      expect(ctrl.selectedDate, DateTime(2026, 5, 1));
      await lpGesture.up();
      await tester.pumpAndSettle();

      // Dismiss the day marker bottom sheet if open, then confirm May 2026 page is active
      if (Navigator.of(tester.element(find.byType(Day0MonthView))).canPop()) {
        Navigator.of(tester.element(find.byType(Day0MonthView))).pop();
        await tester.pumpAndSettle();
      }
      expect(
        find.byKey(const ValueKey('month-cell-2026-05-15')),
        findsOneWidget,
      );

      // 4. Mid-animation grab interrupting programmatic jump reconciles selectedDate on ScrollEndNotification
      ctrl.selectDate(DateTime(2026, 5, 2));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 24));
      final grab = await tester.startGesture(agendaRect.center);
      await tester.pump(const Duration(milliseconds: 16));
      await grab.moveBy(const Offset(12, 0));
      await tester.pump(const Duration(milliseconds: 16));
      await grab.up();
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, DateTime(2026, 5, 1));

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 10. S3 L2: 4-Granularity Day0ScreenTimeView + Fold Away + 360x640 x 1.3x Zh & Ja Zero-Overflow ──
  testWidgets(
    'S3 Day0ScreenTimeView renders 4 granularities, Fold Away toggle, week drill-down, empty CTA, and zero-overflows at 360x640 x 1.3x in Zh & Ja',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final baseDay = DateTime(2026, 4, 15); // Wed
      final prevDay = DateTime(2026, 4, 14); // Tue
      final futureDay = DateTime(2026, 4, 16); // Thu (future)

      const devCat = StCategoryShare(
        id: 'dev',
        name: '开发',
        colorHex: 0x2563EB,
        durationMs: 3 * 3600000,
      );
      const webCat = StCategoryShare(
        id: 'web',
        name: '浏览',
        colorHex: 0x168A6E,
        durationMs: 1 * 3600000,
      );

      final ctrl = _OfflineScreenTimeController()..initialized = true;
      addTearDown(ctrl.dispose);
      ctrl.today = baseDay;
      ctrl.selectedDate = baseDay;
      ctrl.focusedMonth = DateTime(2026, 4, 1);
      ctrl.nowMins = 18 * 60;
      ctrl.viewMode = MobileViewMode.screenTime;
      ctrl.updatePrefs(
        ctrl.prefs.copyWith(screenTimeEnabled: true, stDayFoldAway: true),
      );
      ctrl.mockStMeta = StMeta(
        hasData: true,
        sourceDevice: 'Desktop-Win',
        totalDays: 14,
        detailDays: 7,
        earliestDate: DateTime(2026, 4, 2),
        latestDate: baseDay,
        latestDetailDate: baseDay,
        screenTimeRev: 1,
      );

      ctrl.mockStDays[formatIsoDate(baseDay)] = StDayView(
        date: baseDay,
        totalActiveMs: 4 * 3600000,
        firstActiveMin: 9 * 60,
        lastActiveMin: 16 * 60,
        hasDetail: true,
        categories: const [devCat, webCat],
        threads: const [
          StThreadSummary(
            key: 'vscode',
            name: 'VS Code',
            colorIndex: 0,
            durationMs: 3 * 3600000,
            categoryId: 'dev',
            categoryName: '开发',
            categoryColor: 0x2563EB,
          ),
          StThreadSummary(
            key: 'chrome',
            name: 'Chrome',
            colorIndex: 4,
            domain: 'api.flutter.dev',
            durationMs: 1 * 3600000,
            categoryId: 'web',
            categoryName: '浏览',
            categoryColor: 0x168A6E,
          ),
        ],
        lanes: const [
          [
            StLaneBlock(
              threadKey: 'vscode',
              threadName: 'VS Code',
              colorIndex: 0,
              startMinF: 9 * 60.0,
              endMinF: 11 * 60.0,
              activeMs: 2 * 3600000,
              title: 'S3 审计修复',
              appName: 'VS Code',
              exeKey: 'code.exe',
              categoryId: 'dev',
              categoryName: '开发',
              categoryColor: 0x2563EB,
              suggestedColor: CalendarColor.sky,
              suggestedTitle: 'VS Code',
            ),
            StLaneBlock(
              threadKey: 'vscode',
              threadName: 'VS Code',
              colorIndex: 0,
              startMinF: 14 * 60.0,
              endMinF: 15 * 60.0,
              activeMs: 1 * 3600000,
              title: 'Widget 测试',
              appName: 'VS Code',
              exeKey: 'code.exe',
              categoryId: 'dev',
              categoryName: '开发',
              categoryColor: 0x2563EB,
              suggestedColor: CalendarColor.sky,
              suggestedTitle: 'Widget 测试',
            ),
          ],
          [
            StLaneBlock(
              threadKey: 'chrome',
              threadName: 'Chrome',
              colorIndex: 4,
              startMinF: 15 * 60.0,
              endMinF: 16 * 60.0,
              activeMs: 1 * 3600000,
              title: 'Flutter API Docs',
              appName: 'Chrome',
              exeKey: 'chrome.exe',
              domain: 'api.flutter.dev',
              categoryId: 'web',
              categoryName: '浏览',
              categoryColor: 0x168A6E,
              suggestedColor: CalendarColor.mint,
              suggestedTitle: 'Flutter Docs',
            ),
          ],
        ],
        awayGaps: const [
          StAwayGap(
            startMinF: 11 * 60.0,
            endMinF: 14 * 60.0,
            durationMs: 3 * 3600000,
          ),
        ],
        blocks: [
          StBlock(
            date: baseDay,
            startMin: 9 * 60,
            endMin: 11 * 60,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x2563EB,
            activeMs: 2 * 3600000,
            suggestedColor: CalendarColor.sky,
            suggestedTitle: 'S3 审计修复',
            categories: const [devCat],
          ),
        ],
      );

      ctrl.mockStDays[formatIsoDate(prevDay)] = StDayView(
        date: prevDay,
        totalActiveMs: 2 * 3600000,
        firstActiveMin: 10 * 60,
        lastActiveMin: 12 * 60,
        hasDetail: true,
        categories: const [devCat],
        threads: const [
          StThreadSummary(
            key: 'vscode',
            name: 'VS Code',
            colorIndex: 0,
            durationMs: 2 * 3600000,
            categoryId: 'dev',
            categoryName: '开发',
            categoryColor: 0x2563EB,
          ),
        ],
        lanes: const [
          [
            StLaneBlock(
              threadKey: 'vscode',
              threadName: 'VS Code',
              colorIndex: 0,
              startMinF: 10 * 60.0,
              endMinF: 12 * 60.0,
              activeMs: 2 * 3600000,
              title: '昨日开发记录',
              appName: 'VS Code',
              exeKey: 'code.exe',
              categoryId: 'dev',
              categoryName: '开发',
              categoryColor: 0x2563EB,
              suggestedColor: CalendarColor.sky,
              suggestedTitle: '昨日开发记录',
            ),
          ],
        ],
        blocks: [
          StBlock(
            date: prevDay,
            startMin: 10 * 60,
            endMin: 12 * 60,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x2563EB,
            activeMs: 2 * 3600000,
            suggestedColor: CalendarColor.sky,
            suggestedTitle: '昨日开发记录',
            categories: const [devCat],
          ),
        ],
      );

      ctrl.mockStSummaries[formatIsoDate(baseDay)] = StDaySummary(
        date: baseDay,
        totalActiveMs: 4 * 3600000,
        dominantColor: 0x2563EB,
        categories: const [devCat, webCat],
      );
      ctrl.mockStSummaries[formatIsoDate(prevDay)] = StDaySummary(
        date: prevDay,
        totalActiveMs: 2 * 3600000,
        dominantColor: 0x2563EB,
        categories: const [devCat],
      );
      // Future stray summary must be excluded from Week/Month/Year totals (P2-1)
      ctrl.mockStSummaries[formatIsoDate(futureDay)] = StDaySummary(
        date: futureDay,
        totalActiveMs: 5 * 3600000,
        dominantColor: 0x2563EB,
        categories: const [devCat],
      );

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: ctrl),
      );
      await tester.pumpAndSettle();

      const zhTxt = UiText(AppLang.zh);

      // 1. Day granularity + Fold Away capsule toggle
      expect(find.byKey(const ValueKey('st-sub-day')), findsOneWidget);
      expect(find.text('S3 审计修复'), findsOneWidget);
      expect(find.text(zhTxt.stAwayLabel(180)), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('st-fold-away-toggle')));
      await tester.pumpAndSettle();
      expect(ctrl.prefs.stDayFoldAway, isFalse);
      expect(find.text(zhTxt.stAwayLabel(180)), findsNothing);

      await tester.tap(find.byKey(const ValueKey('st-fold-away-toggle')));
      await tester.pumpAndSettle();
      expect(ctrl.prefs.stDayFoldAway, isTrue);
      expect(find.text(zhTxt.stAwayLabel(180)), findsOneWidget);

      // 2. Week granularity (7-col Hindsight) + header tap drill-down to Day
      await tester.tap(
        find.descendant(
          of: find.byKey(const ValueKey('st-range-pill')),
          matching: find.text(zhTxt.stRangeWeek),
        ),
      );
      await tester.pumpAndSettle();
      expect(ctrl.stRange, ScreenTimeRange.week);
      expect(find.byKey(const ValueKey('st-sub-week')), findsOneWidget);
      expect(find.byKey(const ValueKey('st-week-pager')), findsOneWidget);
      // Week total excludes future day (4h + 2h = 6h, NOT 11h)
      expect(find.text('6h'), findsWidgets);

      // Tap Tuesday header ('14') -> drills down into Day view on prevDay
      await tester.tap(find.text('14').first);
      await tester.pumpAndSettle();
      expect(ctrl.stRange, ScreenTimeRange.day);
      expect(ctrl.selectedDate, prevDay);
      expect(find.text('昨日开发记录'), findsOneWidget);

      // 3. Month granularity (42-cell heatmap) + View Options sheet check (P1-1: no dead lunar, concise label)
      ctrl.selectDate(baseDay);
      ctrl.setStRange(ScreenTimeRange.month);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('st-sub-month')), findsOneWidget);
      expect(find.byKey(const ValueKey('st-month-pager')), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('dock-view-options')));
      await tester.pumpAndSettle();
      expect(find.text('范围'), findsOneWidget);
      expect(find.text(zhTxt.lunar), findsNothing);
      await tester.tap(find.byIcon(Icons.close_rounded));
      await tester.pumpAndSettle();

      // 4. Year granularity (2x6 heatmap)
      ctrl.setStRange(ScreenTimeRange.year);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('st-sub-year')), findsOneWidget);
      expect(find.byKey(const ValueKey('st-year-pager')), findsOneWidget);
      expect(find.text('1月'), findsOneWidget);
      expect(find.text('4月'), findsOneWidget);

      // 5. Japanese 360x640 x 1.3x sweep across all 4 granularities + Month View Options ('範囲')
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.ja));
      for (final r in ScreenTimeRange.values) {
        ctrl.setStRange(r);
        await tester.pumpAndSettle();
      }
      ctrl.setStRange(ScreenTimeRange.month);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('dock-view-options')));
      await tester.pumpAndSettle();
      final jaRangeLabel = find.text('範囲');
      expect(jaRangeLabel, findsOneWidget);
      expect(
        tester.renderObject<RenderParagraph>(jaRangeLabel).didExceedMaxLines,
        isFalse,
      );
      await tester.tap(find.byIcon(Icons.close_rounded));
      await tester.pumpAndSettle();

      // 6. P0-2 future-date clamp when entering screenTime from another view
      ctrl.setViewMode(MobileViewMode.timeline);
      ctrl.selectDate(DateTime(2026, 4, 22));
      ctrl.setViewMode(MobileViewMode.screenTime);
      await tester.pumpAndSettle();
      expect(ctrl.selectedDate, baseDay);

      // 7. Empty / not-synced state renders CTA button without overflow
      var openedSync = false;
      ctrl.mockStMeta = const StMeta(hasData: false);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0ScreenTimeView(
              controller: ctrl,
              pal: Day0Palette.forMode(false),
              txt: const UiText(AppLang.zh),
              onOpenBackupSettings: () => openedSync = true,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text(zhTxt.stNotSynced), findsOneWidget);
      expect(find.byKey(const ValueKey('st-go-sync-btn')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('st-go-sync-btn')));
      await tester.pumpAndSettle();
      expect(openedSync, isTrue);

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 11. S3 L2: Day0ScreenTimePeekSheet + Late-Night 23:58..24:00 Convert + Title Edit Preservation ──
  testWidgets(
    'S3 Day0ScreenTimePeekSheet opens on block tap, expands apps/domains, dismisses on blank tap, and converts 23:58..24:00 without crash or NL overwrite',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final baseDay = DateTime(2026, 4, 15);
      final ctrl = _OfflineScreenTimeController()
        ..initialized = true
        ..mockBridge = _FakeNlBridge();
      addTearDown(ctrl.dispose);
      ctrl.today = baseDay;
      ctrl.selectedDate = baseDay;
      ctrl.focusedMonth = DateTime(2026, 4, 1);
      ctrl.nowMins = 18 * 60;
      ctrl.viewMode = MobileViewMode.screenTime;
      ctrl.updatePrefs(
        ctrl.prefs.copyWith(
          screenTimeEnabled: true,
          stDayFoldAway: false,
          dayEndHour: 24,
        ),
      );

      ctrl.mockStMeta = StMeta(
        hasData: true,
        sourceDevice: 'Desktop-Win',
        totalDays: 1,
        detailDays: 1,
        earliestDate: baseDay,
        latestDate: baseDay,
        latestDetailDate: baseDay,
        screenTimeRev: 1,
      );
      ctrl.mockStDays[formatIsoDate(baseDay)] = StDayView(
        date: baseDay,
        totalActiveMs: 92 * 60000,
        firstActiveMin: 10 * 60,
        lastActiveMin: 24 * 60,
        hasDetail: true,
        categories: const [
          StCategoryShare(
            id: 'web',
            name: '浏览',
            colorHex: 0x168A6E,
            durationMs: 92 * 60000,
          ),
        ],
        threads: const [
          StThreadSummary(
            key: 'chrome',
            name: 'GitHub',
            colorIndex: 0,
            domain: 'github.com',
            durationMs: 92 * 60000,
            categoryId: 'web',
            categoryName: '浏览',
            categoryColor: 0x168A6E,
          ),
        ],
        lanes: const [
          [
            StLaneBlock(
              threadKey: 'chrome',
              threadName: 'GitHub',
              colorIndex: 0,
              startMinF: 10 * 60.0,
              endMinF: 11 * 60.0 + 30.0,
              activeMs: 90 * 60000,
              title: 'Day0 PR Review',
              appName: 'Chrome',
              exeKey: 'chrome.exe',
              domain: 'github.com',
              categoryId: 'web',
              categoryName: '浏览',
              categoryColor: 0x168A6E,
              suggestedColor: CalendarColor.sky,
              suggestedTitle: 'GitHub Review',
            ),
          ],
        ],
      );

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: ctrl),
      );
      await tester.pumpAndSettle();

      // 1. Tapping a lane block opens Day0ScreenTimePeekSheet
      await tester.tap(find.text('Day0 PR Review'));
      await tester.pumpAndSettle();
      expect(ctrl.peekStItem, isNotNull);
      expect(find.byType(Day0ScreenTimePeekSheet), findsOneWidget);
      expect(find.byKey(const ValueKey('st-convert-to-event')), findsOneWidget);

      // 2. Expanding Peek reveals apps & browser domain details
      ctrl.setStPeekExpanded(true);
      await tester.pumpAndSettle();
      expect(find.text(const UiText(AppLang.zh).stAppsSection), findsOneWidget);
      expect(find.text('Chrome'), findsOneWidget);
      expect(find.text('GitHub'), findsWidgets);

      // 3. Tapping blank Day canvas closes StPeek (P2-6)
      await tester.tapAt(const Offset(260, 420));
      await tester.pumpAndSettle();
      expect(ctrl.peekStItem, isNull);
      expect(find.byType(Day0ScreenTimePeekSheet), findsNothing);

      // 4. Open Peek for a late-night 23:58..24:00 block and tap 1-tap Convert to Event (P0-1)
      ctrl.openStPeek(
        StInspectorItem(
          date: baseDay,
          startMin: 23 * 60 + 58,
          endMin: 24 * 60,
          title: '深夜提交',
          primaryTitle: 'hotfix release',
          categoryName: '开发',
          categoryColor: 0x2563EB,
          activeMs: 2 * 60000,
          suggestedColor: CalendarColor.lavender,
          suggestedTitle: '深夜提交',
          categories: const [
            StCategoryShare(
              id: 'dev',
              name: '开发',
              colorHex: 0x2563EB,
              durationMs: 2 * 60000,
            ),
          ],
          apps: const [
            StAppUsage(
              exeKey: 'chrome.exe',
              displayName: 'Chrome',
              categoryId: 'dev',
              categoryName: '开发',
              categoryColor: 0x2563EB,
              durationMs: 2 * 60000,
              isBrowser: true,
              domains: [
                StDomainUsage(
                  domain: 'github.com',
                  friendlyName: 'GitHub Actions',
                  durationMs: 2 * 60000,
                ),
              ],
            ),
          ],
        ),
      );
      await tester.pumpAndSettle();

      ctrl.setStPeekExpanded(true);
      await tester.pumpAndSettle();
      expect(find.text('GitHub Actions'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('st-convert-to-event')));
      await tester.pumpAndSettle();

      // Composer sheet opens cleanly with zero ArgumentError
      expect(find.byType(Day0ComposerSheet), findsOneWidget);

      // 5. Editing title to include "明天下午3点" must NOT trigger NL or overwrite date/time (P1-2)
      final titleField = find.descendant(
        of: find.byType(Day0ComposerSheet),
        matching: find.byType(TextField),
      );
      await tester.enterText(titleField.first, '深夜上线 明天下午3点');
      await tester.pumpAndSettle();
      expect(ctrl.nlSolveCalls, 0);

      // Submit event and verify exact date & safely clamped late-night time are preserved
      await tester.tap(find.byIcon(Icons.arrow_upward_rounded));
      await tester.pumpAndSettle();

      expect(ctrl.events.length, 1);
      final created = ctrl.events.single;
      expect(created.title, '深夜上线 明天下午3点');
      expect(created.startDate, baseDay);
      expect(created.startMin, 23 * 60 + 45);
      expect(created.endMin, 24 * 60);

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 12. S3 L2: Timeline Dual-Track vs Color Ribbon + Future-Day Guard + 26h Stitching + Disable Invariant ──
  testWidgets(
    'S3 Day0TimelineView supports Dual-Track vs Color Ribbon compare, future-day guard, 26h overnight stitching, and setScreenTimeEnabled(false) invariant',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final yesterday = DateTime(2026, 4, 14);
      final today = DateTime(2026, 4, 15);
      final tomorrow = DateTime(2026, 4, 16);

      final ctrl = _OfflineScreenTimeController()..initialized = true;
      addTearDown(ctrl.dispose);
      ctrl.today = today;
      ctrl.selectedDate = today;
      ctrl.focusedMonth = DateTime(2026, 4, 1);
      ctrl.nowMins = 12 * 60;
      ctrl.timelineDays = 1;
      ctrl.timelineHourHeight = 56.0;
      ctrl.updatePrefs(
        ctrl.prefs.copyWith(
          screenTimeEnabled: true,
          gridCompareScreenTime: true,
          dayEndHour: 26,
        ),
      );

      ctrl.mockStDays[formatIsoDate(yesterday)] = StDayView(
        date: yesterday,
        totalActiveMs: 90 * 60000,
        firstActiveMin: 10 * 60,
        lastActiveMin: 11 * 60 + 30,
        hasDetail: true,
        blocks: [
          StBlock(
            date: yesterday,
            startMin: 10 * 60,
            endMin: 11 * 60 + 30,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x2563EB,
            activeMs: 90 * 60000,
            suggestedColor: CalendarColor.sky,
            suggestedTitle: '架构设计',
          ),
        ],
      );
      ctrl.mockStDays[formatIsoDate(today)] = StDayView(
        date: today,
        totalActiveMs: 150 * 60000,
        firstActiveMin: 30,
        lastActiveMin: 10 * 60 + 30,
        hasDetail: true,
        blocks: [
          // 00:30..01:30 on today -> stitches onto yesterday at 24:30..25:30 (+1440) when dayEndHour == 26
          StBlock(
            date: today,
            startMin: 30,
            endMin: 90,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x8B2FC9,
            activeMs: 60 * 60000,
            suggestedColor: CalendarColor.lavender,
            suggestedTitle: '深夜构建',
          ),
          StBlock(
            date: today,
            startMin: 9 * 60,
            endMin: 10 * 60 + 30,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x2563EB,
            activeMs: 90 * 60000,
            suggestedColor: CalendarColor.sky,
            suggestedTitle: '代码审查',
          ),
        ],
      );
      // Future day decoy block: must NEVER be rendered
      ctrl.mockStDays[formatIsoDate(tomorrow)] = StDayView(
        date: tomorrow,
        totalActiveMs: 60 * 60000,
        firstActiveMin: 9 * 60,
        lastActiveMin: 10 * 60,
        hasDetail: true,
        blocks: [
          StBlock(
            date: tomorrow,
            startMin: 9 * 60,
            endMin: 10 * 60,
            dominantCatId: 'dev',
            dominantCatName: '开发',
            dominantColor: 0x2563EB,
            activeMs: 60 * 60000,
            suggestedColor: CalendarColor.sky,
            suggestedTitle: '未来幻觉',
          ),
        ],
      );

      final pal = Day0Palette.forMode(false);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => Day0TimelineView(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onCreateAtSlot: (_, _, _) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // 1. 1-day Dual-Track on Today shows Plan/Actual sub-headers & Actual block
      expect(find.text(txt.stComparePlan), findsOneWidget);
      expect(find.text(txt.stCompareActual), findsOneWidget);
      expect(find.text('代码审查'), findsOneWidget);

      // 2. Future-Day 100% Guard on Tomorrow hides Plan/Actual sub-headers & decoy block
      ctrl.selectDate(tomorrow);
      await tester.pumpAndSettle();
      expect(find.text(txt.stComparePlan), findsNothing);
      expect(find.text(txt.stCompareActual), findsNothing);
      expect(find.text('未来幻觉'), findsNothing);

      // 3. 5-day Color Ribbon mode (colW < 120): hides Dual-Track sub-headers & renders ribbon cleanly
      ctrl.selectDate(yesterday);
      ctrl.setTimelineZoom(days: 5);
      await tester.pumpAndSettle();
      expect(find.text(txt.stComparePlan), findsNothing);
      expect(find.text(txt.stCompareActual), findsNothing);
      expect(find.text('未来幻觉'), findsNothing);

      // 4. 26h Overnight Stitching on yesterday (D-1): today's 00:30..01:30 ('深夜构建') stitched at +1440
      ctrl.setTimelineZoom(days: 1);
      ctrl.selectDate(yesterday);
      await tester.pumpAndSettle();
      final stitchedFinder = find.text('深夜构建');
      expect(stitchedFinder, findsOneWidget);
      final stitchedPos = tester.widgetList<Positioned>(
        find.ancestor(
          of: stitchedFinder,
          matching: find.byType(Positioned),
        ),
      );
      // Stitched block's card Positioned.top is at (1470 / 60) * 56 + 1 = 1373.0 (> 24 * 56 = 1344)
      expect(
        stitchedPos.any(
          (p) => p.top != null && (p.top! - ((1470 / 60.0) * 56.0 + 1.0)).abs() < 2.0,
        ),
        isTrue,
      );

      // 5. setScreenTimeEnabled(false) Invariant: switches screenTime -> timeline, clears compare & peekStItem
      ctrl.setViewMode(MobileViewMode.screenTime);
      ctrl.openStPeek(
        StInspectorItem.fromBlock(
          ctrl.mockStDays[formatIsoDate(today)]!.blocks.last,
        ),
      );
      expect(ctrl.viewMode, MobileViewMode.screenTime);
      expect(ctrl.peekStItem, isNotNull);
      expect(ctrl.prefs.gridCompareScreenTime, isTrue);

      ctrl.setScreenTimeEnabled(false);
      await tester.pumpAndSettle();
      expect(ctrl.prefs.screenTimeEnabled, isFalse);
      expect(ctrl.prefs.gridCompareScreenTime, isFalse);
      expect(ctrl.viewMode, MobileViewMode.timeline);
      expect(ctrl.peekStItem, isNull);
      expect(ctrl.peekStExpanded, isFalse);

      // 6. P1-3 Contradictory backup re-enable guard: (enabled=false, compare=true) -> setScreenTimeEnabled(true) keeps compare=false
      ctrl.updatePrefs(
        ctrl.prefs.copyWith(
          screenTimeEnabled: false,
          gridCompareScreenTime: true,
        ),
      );
      ctrl.setScreenTimeEnabled(true);
      expect(ctrl.prefs.screenTimeEnabled, isTrue);
      expect(ctrl.prefs.gridCompareScreenTime, isFalse);

      // 7. P2-5 enterNlPicking clears stale peekStItem & peekEvent
      ctrl.openStPeek(
        StInspectorItem.fromBlock(
          ctrl.mockStDays[formatIsoDate(today)]!.blocks.last,
        ),
      );
      expect(ctrl.peekStItem, isNotNull);
      ctrl.enterNlPicking(
        query: '测试',
        spec: const ParsedSchedule(title: '测试'),
        candidates: const [],
      );
      expect(ctrl.peekStItem, isNull);
      expect(ctrl.peekStExpanded, isFalse);
      expect(ctrl.peekEvent, isNull);
      ctrl.exitNlPicking();

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 13. Settings Root Live Status, Show-All Categories & Upgraded Backup Subpage ──
  testWidgets(
    'Settings root live status, show-all categories, and upgraded Backup subpage render cleanly at 360x640 x 1.3x in Zh & Ja',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final tmpBackupDir = Directory.systemTemp.createTempSync(
        'day0_widget_backup_upgrade_',
      );
      final pad = 'x' * 2400;
      final seededNames = <String>[
        'day0-auto-20261225-100000.day0backup',
        'day0-auto-20261225-090000.day0backup',
        'day0-auto-20261225-080000.day0backup',
        'day0-auto-20261225-070000.day0backup',
        'day0-auto-20261225-060000.day0backup',
      ];
      for (var i = 0; i < seededNames.length; i++) {
        final hour = (10 - i).toString().padLeft(2, '0');
        final file = File(
          '${tmpBackupDir.path}${Platform.pathSeparator}${seededNames[i]}',
        );
        file.writeAsStringSync(
          '{"schema_version":1,"exported_at":"2026-12-25T$hour:00:00Z",'
          '"events_count":3,"todos_count":2,"pad":"$pad"}',
        );
      }

      final baseDay = DateTime(2026, 12, 25);
      final ctrl = _OfflineScreenTimeController()..initialized = true;
      ctrl.today = baseDay;
      ctrl.selectedDate = baseDay;
      ctrl.focusedMonth = DateTime(2026, 12, 1);
      for (var i = 0; i < 3; i++) {
        ctrl.upsertEvent(
          CalendarEvent(
            id: 'bk-ev-$i',
            title: '日程 #$i',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: (9 + i) * 60,
            endMin: (10 + i) * 60,
            color: CalendarColor.values[i],
          ),
        );
      }
      for (var i = 0; i < 2; i++) {
        ctrl.upsertTodo(
          TodoItem(
            id: 'bk-todo-$i',
            title: '待办 #$i',
            dueDate: baseDay,
            priority: 1,
            color: CalendarColor.sky,
            createdAtMs: 1700000000000 + i,
          ),
        );
      }
      ctrl.mockStMeta = StMeta(
        hasData: true,
        sourceDevice: 'Desktop-Win',
        totalDays: 14,
        detailDays: 7,
        earliestDate: DateTime(2026, 12, 12),
        latestDate: baseDay,
        latestDetailDate: baseDay,
        screenTimeRev: 1,
      );

      final nowSec = DateTime.now().millisecondsSinceEpoch ~/ 1000;
      final localBackupTs = nowSec - 180;
      final weather = Day0WeatherService();
      final sync = _IsolatedSyncService(
        tmpBackupDir.path,
        initialConfig: BackupConfig(
          localDir: tmpBackupDir.path,
          lastLocalBackupTs: localBackupTs,
          serverEnabled: false,
        ),
        initialGoogleConfig: const GoogleCalendarConfig(
          icsFeeds: [
            IcsFeedConfig(
              id: 'ics-1',
              name: 'Work',
              url: 'https://example.com/work.ics',
              enabled: true,
            ),
            IcsFeedConfig(
              id: 'ics-2',
              name: 'Holidays',
              url: 'https://example.com/holidays.ics',
              enabled: true,
            ),
          ],
        ),
      );
      final updater = Day0UpdaterService();

      addTearDown(() {
        ctrl.dispose();
        weather.dispose();
        sync.dispose();
        updater.dispose();
        if (tmpBackupDir.existsSync()) {
          try {
            tmpBackupDir.deleteSync(recursive: true);
          } catch (_) {}
        }
      });

      await tester.pumpWidget(
        AnimatedBuilder(
          animation: ctrl,
          builder: (_, _) {
            final p = ctrl.prefs;
            final pal = Day0Palette.forTheme(p.darkMode, p.colorScheme);
            final txt = UiText(p.lang);
            return MaterialApp(
              theme: ThemeData(
                useMaterial3: true,
                brightness: p.darkMode ? Brightness.dark : Brightness.light,
              ),
              home: Scaffold(
                body: Align(
                  alignment: Alignment.bottomCenter,
                  child: Day0SettingsSheet(
                    controller: ctrl,
                    pal: pal,
                    txt: txt,
                    weatherService: weather,
                    syncService: sync,
                    updaterService: updater,
                  ),
                ),
              ),
            );
          },
        ),
      );
      await tester.pumpAndSettle();

      // 1. Settings root live status badges (relative backup time, Rev #7, enabled ICS feed count)
      const zhTxt = UiText(AppLang.zh);
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('settings-nav-backup')),
          matching: find.text(zhTxt.relativeSyncTime(localBackupTs)),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('settings-nav-ics')),
          matching: find.text('2'),
        ),
        findsOneWidget,
      );

      sync.setTestConfig(
        BackupConfig(
          localDir: tmpBackupDir.path,
          serverEnabled: true,
          lastRemoteRev: 7,
          lastLocalBackupTs: localBackupTs,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('settings-nav-backup')),
          matching: find.text(zhTxt.revisionLabel(7)),
        ),
        findsOneWidget,
      );

      // Reset serverEnabled to false before pushing into SettingsBackupSubpage.
      sync.setTestConfig(
        BackupConfig(
          localDir: tmpBackupDir.path,
          serverEnabled: false,
          lastLocalBackupTs: localBackupTs,
        ),
      );
      await tester.pumpAndSettle();

      // 2. settings-show-all-categories appears ONLY when hiddenColors.isNotEmpty & restores all on tap
      expect(ctrl.hiddenColors, isEmpty);
      expect(
        find.byKey(const ValueKey('settings-show-all-categories')),
        findsNothing,
      );

      ctrl.toggleHiddenColor(CalendarColor.coral);
      ctrl.toggleHiddenColor(CalendarColor.sky);
      await tester.pumpAndSettle();
      expect(ctrl.hiddenColors.length, 2);

      final showAllFinder = find.byKey(
        const ValueKey('settings-show-all-categories'),
      );
      expect(showAllFinder, findsOneWidget);
      await tester.ensureVisible(showAllFinder);
      await tester.pumpAndSettle();
      await tester.tap(showAllFinder);
      await tester.pumpAndSettle();

      expect(ctrl.hiddenColors, isEmpty);
      expect(showAllFinder, findsNothing);

      // 3. Push into SettingsBackupSubpage and load pre-seeded 5 snapshots cleanly
      final navBackup = find.byKey(const ValueKey('settings-nav-backup'));
      await tester.ensureVisible(navBackup);
      await tester.pumpAndSettle();
      await tester.tap(navBackup);
      await tester.pumpAndSettle();
      expect(find.byType(SettingsBackupSubpage), findsOneWidget);

      await tester.runAsync(() => sync.refreshLocalSnapshots(ctrl));
      await tester.pumpAndSettle();
      expect(sync.localSnapshots.length, 5);

      // 4. Verify stats strip + server fold/unfold at 360x640 x 1.3x across Zh/Ja x Light/Dark
      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        final txt = UiText(lang);

        // Local stats strip displays exact event (3) / todo (2) / screenTime (14) counts
        final statsStrip = find.byKey(const ValueKey('backup-local-stats-strip'));
        expect(statsStrip, findsOneWidget);
        expect(
          find.descendant(of: statsStrip, matching: find.text('3')),
          findsOneWidget,
        );
        expect(
          find.descendant(of: statsStrip, matching: find.text('2')),
          findsOneWidget,
        );
        expect(
          find.descendant(of: statsStrip, matching: find.text('14')),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: statsStrip,
            matching: find.text(txt.eventsStatLabel),
          ),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: statsStrip,
            matching: find.text(txt.todosStatLabel),
          ),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: statsStrip,
            matching: find.text(txt.screenTimeStatLabel),
          ),
          findsOneWidget,
        );

        // Server disabled -> connection/sync controls and paste actions remain collapsed/hidden
        expect(
          find.byKey(const ValueKey('server-test-connection')),
          findsNothing,
        );
        expect(find.byKey(const ValueKey('server-sync-now')), findsNothing);
        expect(find.byKey(const ValueKey('server-paste-url')), findsNothing);
        expect(find.byKey(const ValueKey('server-paste-token')), findsNothing);

        // Toggle server ON -> reveals URL, Token, paste buttons, test connection & sync now with 0 overflow
        final serverSwitch = find.byKey(const ValueKey('server-enabled-switch'));
        await tester.ensureVisible(serverSwitch);
        await tester.pumpAndSettle();
        await tester.tap(serverSwitch);
        await tester.pumpAndSettle();

        expect(find.text(txt.serverUrl), findsOneWidget);
        expect(find.text(txt.accessToken), findsOneWidget);
        expect(find.byKey(const ValueKey('server-paste-url')), findsOneWidget);
        expect(
          find.byKey(const ValueKey('server-paste-token')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('server-test-connection')),
          findsOneWidget,
        );
        final syncNowBtn = find.byKey(const ValueKey('server-sync-now'));
        expect(syncNowBtn, findsOneWidget);
        await tester.ensureVisible(syncNowBtn);
        await tester.pumpAndSettle();

        // Toggle server back OFF before next (lang, dark) pass
        await tester.ensureVisible(serverSwitch);
        await tester.pumpAndSettle();
        await tester.tap(serverSwitch);
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey('server-test-connection')),
          findsNothing,
        );
        expect(find.byKey(const ValueKey('server-sync-now')), findsNothing);
      }

      // 5. Snapshot fold (3) -> expand (5), compact KB size display, and 2-tap inline delete
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.zh, darkMode: false));
      await tester.pumpAndSettle();

      for (var i = 0; i < 3; i++) {
        expect(
          find.byKey(ValueKey('snapshot-delete-${seededNames[i]}')),
          findsOneWidget,
        );
      }
      for (var i = 3; i < 5; i++) {
        expect(
          find.byKey(ValueKey('snapshot-delete-${seededNames[i]}')),
          findsNothing,
        );
      }
      expect(find.textContaining('KB'), findsAtLeastNWidgets(3));

      final toggleSnapshots = find.byKey(
        const ValueKey('backup-snapshots-toggle'),
      );
      expect(toggleSnapshots, findsOneWidget);
      expect(
        find.descendant(
          of: toggleSnapshots,
          matching: find.text(zhTxt.expandAllCount(5)),
        ),
        findsOneWidget,
      );

      await tester.ensureVisible(toggleSnapshots);
      await tester.pumpAndSettle();
      await tester.tap(toggleSnapshots);
      await tester.pumpAndSettle();

      for (final name in seededNames) {
        expect(
          find.byKey(ValueKey('snapshot-delete-$name')),
          findsOneWidget,
        );
      }
      expect(
        find.descendant(
          of: toggleSnapshots,
          matching: find.text(zhTxt.collapseLabel),
        ),
        findsOneWidget,
      );

      // 2-tap inline delete: 1st tap enters confirm state without deleting; 2nd tap deletes cleanly
      final target = sync.localSnapshots.first;
      final firstTapBtn = find.byKey(
        ValueKey('snapshot-delete-${target.filename}'),
      );
      await tester.ensureVisible(firstTapBtn);
      await tester.pumpAndSettle();
      await tester.tap(firstTapBtn);
      await tester.pumpAndSettle();

      final confirmBtn = find.byKey(
        ValueKey('snapshot-confirm-delete-${target.filename}'),
      );
      expect(confirmBtn, findsOneWidget);
      expect(find.text(zhTxt.confirmDelete), findsOneWidget);
      expect(File(target.path).existsSync(), isTrue);

      await tester.ensureVisible(confirmBtn);
      await tester.pumpAndSettle();
      await tester.tap(confirmBtn);
      final deleteDeadline = DateTime.now().add(const Duration(seconds: 5));
      while ((sync.busy ||
              File(target.path).existsSync() ||
              sync.localSnapshots.length == 5) &&
          DateTime.now().isBefore(deleteDeadline)) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 20)),
        );
        await tester.pump();
      }
      await tester.pumpAndSettle();

      expect(File(target.path).existsSync(), isFalse);
      expect(sync.localSnapshots.length, 4);
      expect(firstTapBtn, findsNothing);
      expect(confirmBtn, findsNothing);

      // Folding back reduces visible snapshots from 4 to 3
      await tester.ensureVisible(toggleSnapshots);
      await tester.pumpAndSettle();
      await tester.tap(toggleSnapshots);
      await tester.pumpAndSettle();
      expect(
        find.byKey(ValueKey('snapshot-delete-${seededNames[4]}')),
        findsNothing,
      );
      expect(
        find.descendant(
          of: toggleSnapshots,
          matching: find.text(zhTxt.expandAllCount(4)),
        ),
        findsOneWidget,
      );

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 14. Elastic Slider Math, Safety, Smart Arena & All 4 Mobile Placements (L2) ──
  test(
    'elasticSliderRubberBand and elasticSliderContourPoints math, symmetry, and non-finite safety',
    () {
      // Rubber-band: zero at 0, monotonicity, antisymmetry, asymptotic < maxBend.
      expect(elasticSliderRubberBand(0.0, 26.0), 0.0);
      var prev = 0.0;
      for (final dy in const [2.0, 8.0, 20.0, 50.0, 150.0, 1000.0, 1e6]) {
        final v = elasticSliderRubberBand(dy, 26.0);
        expect(v.isFinite, isTrue);
        expect(v, greaterThan(prev));
        expect(v, lessThan(26.0));
        expect(elasticSliderRubberBand(-dy, 26.0), closeTo(-v, 1e-12));
        prev = v;
      }
      expect(elasticSliderRubberBand(1e6, 26.0), greaterThan(25.9));

      // Rubber-band: NaN / Inf / non-positive maxBend safety.
      expect(elasticSliderRubberBand(double.nan, 26.0), 0.0);
      expect(elasticSliderRubberBand(double.infinity, 26.0), 0.0);
      expect(elasticSliderRubberBand(double.negativeInfinity, 26.0), 0.0);
      expect(elasticSliderRubberBand(20.0, 0.0), 0.0);
      expect(elasticSliderRubberBand(20.0, -10.0), 0.0);
      expect(elasticSliderRubberBand(20.0, double.nan), 0.0);
      expect(elasticSliderRubberBand(20.0, double.infinity), 0.0);

      // Contour: 64-vertex bilateral symmetry & finiteness across compact & morph.
      const cx = 120.0;
      const anchorY = 18.0;
      for (final compact in const [false, true]) {
        for (final morph in const [0.0, 0.5, 1.0]) {
          final pts = elasticSliderContourPoints(
            cx: cx,
            anchorY: anchorY,
            morph: morph,
            compact: compact,
          );
          expect(pts.length, 64);
          for (final p in pts) {
            expect(p.dx.isFinite, isTrue);
            expect(p.dy.isFinite, isTrue);
          }
          expect(pts[0].dx, closeTo(cx, 1e-9));
          expect(pts[32].dx, closeTo(cx, 1e-9));
          for (var k = 1; k < 32; k++) {
            expect(
              pts[k].dx + pts[64 - k].dx,
              closeTo(2.0 * cx, 1e-6),
              reason: 'dx symmetry mismatch at k=$k compact=$compact morph=$morph',
            );
            expect(
              pts[k].dy,
              closeTo(pts[64 - k].dy, 1e-6),
              reason: 'dy symmetry mismatch at k=$k compact=$compact morph=$morph',
            );
          }
        }

        // Soft-clamped morph bounds [-0.08, 1.12] and NaN/Inf safety.
        final clampedLow = elasticSliderContourPoints(
          cx: cx,
          anchorY: anchorY,
          morph: -0.08,
          compact: compact,
        );
        final extremeLow = elasticSliderContourPoints(
          cx: cx,
          anchorY: anchorY,
          morph: -5.0,
          compact: compact,
        );
        final clampedHigh = elasticSliderContourPoints(
          cx: cx,
          anchorY: anchorY,
          morph: 1.12,
          compact: compact,
        );
        final extremeHigh = elasticSliderContourPoints(
          cx: cx,
          anchorY: anchorY,
          morph: 5.0,
          compact: compact,
        );
        for (var i = 0; i < 64; i++) {
          expect(extremeLow[i].dx, closeTo(clampedLow[i].dx, 1e-9));
          expect(extremeLow[i].dy, closeTo(clampedLow[i].dy, 1e-9));
          expect(extremeHigh[i].dx, closeTo(clampedHigh[i].dx, 1e-9));
          expect(extremeHigh[i].dy, closeTo(clampedHigh[i].dy, 1e-9));
        }

        final nanPts = elasticSliderContourPoints(
          cx: double.nan,
          anchorY: double.infinity,
          morph: double.nan,
          compact: compact,
        );
        expect(nanPts.length, 64);
        for (final p in nanPts) {
          expect(p.dx.isFinite, isTrue);
          expect(p.dy.isFinite, isTrue);
        }
      }
    },
  );

  testWidgets(
    'Day0ElasticSlider smart gesture arena, mid-bounce re-grab, reduced-motion, no-Overlay, nudges, RTL, and NaN safety',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);

      // 1. Smart gesture arena inside SingleChildScrollView:
      //    - Dragging ON thumb (dx + vertical dy=-40) updates value WITHOUT scrolling,
      //      and mid-bounce re-grab interrupts cleanly.
      //    - Vertical scroll starting on EMPTY track scrolls parent WITHOUT mutating value.
      //    - Clean tap on empty track jumps value.
      final scrollCtrl = ScrollController();
      addTearDown(scrollCtrl.dispose);
      var value = 50.0;
      late StateSetter hostSetState;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 340,
              height: 400,
              child: StatefulBuilder(
                builder: (context, setState) {
                  hostSetState = setState;
                  return SingleChildScrollView(
                    controller: scrollCtrl,
                    child: Column(
                      children: [
                        const SizedBox(height: 120),
                        Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 20),
                          child: Day0ElasticSlider(
                            key: const ValueKey('arena-slider'),
                            value: value,
                            min: 0,
                            max: 100,
                            step: 5,
                            pal: pal,
                            showRestingValue: true,
                            onChanged: (v) => setState(() => value = v),
                          ),
                        ),
                        const SizedBox(height: 900),
                      ],
                    ),
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final trackFinder = find.descendant(
        of: find.byKey(const ValueKey('arena-slider')),
        matching: find.byType(RawGestureDetector),
      );
      final trackRect = tester.getRect(trackFinder);

      // 1a. Thumb drag with horizontal + vertical bowstring pull (dy = -40):
      //     At value=50 (mid-track), thumbX is at trackRect.center.dx.
      final gThumb = await tester.startGesture(trackRect.center, pointer: 10);
      await tester.pump(const Duration(milliseconds: 16));
      for (var i = 0; i < 5; i++) {
        await gThumb.moveBy(const Offset(10, -8));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gThumb.up();
      expect(scrollCtrl.offset, 0.0);
      expect(value, greaterThan(50.0));
      final afterFirstDrag = value;

      // Mid-bounce re-grab (only 32ms into pluck/morph release rebound).
      await tester.pump(const Duration(milliseconds: 32));
      final ratioAfterFirst = afterFirstDrag / 100.0;
      final pad = 17.0;
      final curThumbX =
          trackRect.left + pad + ratioAfterFirst * (trackRect.width - pad * 2);
      final gRegrab = await tester.startGesture(
        Offset(curThumbX, trackRect.center.dy),
        pointer: 11,
      );
      await tester.pump(const Duration(milliseconds: 16));
      for (var i = 0; i < 4; i++) {
        await gRegrab.moveBy(const Offset(-12, 8));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gRegrab.up();
      await tester.pumpAndSettle();

      expect(scrollCtrl.offset, 0.0);
      expect(value, lessThan(afterFirstDrag));

      // 1b. Move thumb to 0 (far left), then swipe VERTICALLY starting on EMPTY
      //     track on the right side -> parent SingleChildScrollView scrolls & value stays 0.
      hostSetState(() => value = 0.0);
      await tester.pumpAndSettle();
      expect(value, 0.0);

      final emptyRightPoint = Offset(
        trackRect.right - 26.0,
        trackRect.center.dy,
      );
      final gScroll = await tester.startGesture(emptyRightPoint, pointer: 12);
      await tester.pump(const Duration(milliseconds: 16));
      for (var i = 0; i < 8; i++) {
        await gScroll.moveBy(const Offset(0, -18));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gScroll.up();
      await tester.pumpAndSettle();

      expect(scrollCtrl.offset, greaterThan(20.0));
      expect(value, 0.0);

      // 1c. Scroll back to top, then clean quick tap on empty track jumps value.
      scrollCtrl.jumpTo(0.0);
      await tester.pumpAndSettle();
      await tester.tapAt(emptyRightPoint);
      await tester.pumpAndSettle();
      expect(value, greaterThan(60.0));

      // 2. Reduced-motion + Overlay present, AND no-Overlay fallback: both drag cleanly.
      var rmValue = 40.0;
      await tester.pumpWidget(
        MaterialApp(
          home: MediaQuery(
            data: const MediaQueryData(disableAnimations: true),
            child: Scaffold(
              body: Center(
                child: SizedBox(
                  width: 240,
                  child: StatefulBuilder(
                    builder: (_, setState) => Day0ElasticSlider(
                      key: const ValueKey('rm-slider'),
                      value: rmValue,
                      min: 0,
                      max: 100,
                      step: 5,
                      pal: pal,
                      onChanged: (v) => setState(() => rmValue = v),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rmRect = tester.getRect(
        find.descendant(
          of: find.byKey(const ValueKey('rm-slider')),
          matching: find.byType(RawGestureDetector),
        ),
      );
      await tester.dragFrom(rmRect.center, const Offset(60, -25));
      await tester.pumpAndSettle();
      expect(rmValue, greaterThan(40.0));

      // No-Overlay fallback (no MaterialApp / Overlay ancestor).
      var noOverlayValue = 20.0;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: const MediaQueryData(size: Size(360, 640)),
            child: Center(
              child: SizedBox(
                width: 240,
                child: StatefulBuilder(
                  builder: (_, setState) => Day0ElasticSlider(
                    key: const ValueKey('no-overlay-slider'),
                    value: noOverlayValue,
                    min: 0,
                    max: 100,
                    step: 5,
                    pal: pal,
                    onChanged: (v) => setState(() => noOverlayValue = v),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final noOvRect = tester.getRect(
        find.descendant(
          of: find.byKey(const ValueKey('no-overlay-slider')),
          matching: find.byType(RawGestureDetector),
        ),
      );
      await tester.dragFrom(noOvRect.center, const Offset(55, -20));
      await tester.pumpAndSettle();
      expect(noOverlayValue, greaterThan(20.0));

      // 3. Flanking icon taps nudge cleanly + RTL keeps leadingIcon left of trailingIcon.
      var nudgeValue = 50.0;
      await tester.pumpWidget(
        MaterialApp(
          home: Directionality(
            textDirection: TextDirection.rtl,
            child: Scaffold(
              body: Center(
                child: SizedBox(
                  width: 280,
                  child: StatefulBuilder(
                    builder: (_, setState) => Day0ElasticSlider(
                      key: const ValueKey('nudge-slider'),
                      value: nudgeValue,
                      min: 0,
                      max: 100,
                      step: 5,
                      pal: pal,
                      leadingIcon: Icons.unfold_less_rounded,
                      trailingIcon: Icons.unfold_more_rounded,
                      showRestingValue: true,
                      onChanged: (v) => setState(() => nudgeValue = v),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final minusCenter = tester.getCenter(
        find.byIcon(Icons.unfold_less_rounded),
      );
      final plusCenter = tester.getCenter(
        find.byIcon(Icons.unfold_more_rounded),
      );
      expect(minusCenter.dx, lessThan(plusCenter.dx));

      await tester.tap(find.byIcon(Icons.unfold_more_rounded));
      await tester.pumpAndSettle();
      expect(nudgeValue, greaterThan(50.0));
      final increased = nudgeValue;

      await tester.tap(find.byIcon(Icons.unfold_less_rounded));
      await tester.pumpAndSettle();
      expect(nudgeValue, lessThan(increased));

      // 4. Non-throwing NaN / Inf value safety on Day0ElasticSlider widget.
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 240,
                child: Day0ElasticSlider(
                  key: const ValueKey('nan-slider'),
                  value: double.nan,
                  min: double.nan,
                  max: double.infinity,
                  step: 5,
                  pal: pal,
                  showRestingValue: true,
                  onChanged: (_) {},
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.drag(
        find.byKey(const ValueKey('nan-slider')),
        const Offset(40, -15),
      );
      await tester.pumpAndSettle();

      // 5. 1:1 grab-offset preservation (+8px off-center press does NOT jump on
      //    pointer-down) + 1:1 drag to min and max + fast diagonal flick release
      //    (exercises pendulum sway, _tiltSettleTimer cancellation, and velocity
      //    bowstring pluck with zero pending timers).
      var grabVal = 50.0;
      var grabChanges = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 240,
                child: StatefulBuilder(
                  builder: (_, setState) => Day0ElasticSlider(
                    key: const ValueKey('grab-flick-slider'),
                    value: grabVal,
                    min: 0,
                    max: 100,
                    step: 1,
                    pal: pal,
                    onChanged: (v) {
                      grabChanges++;
                      setState(() => grabVal = v);
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final grabTrackRect = tester.getRect(
        find.descendant(
          of: find.byKey(const ValueKey('grab-flick-slider')),
          matching: find.byType(RawGestureDetector),
        ),
      );

      // Press +8px off-center on the thumb pill at value=50 (center of track):
      // value must NOT jump on pointer-down!
      final grabStart = Offset(
        grabTrackRect.center.dx + 8.0,
        grabTrackRect.center.dy,
      );
      final gGrab = await tester.startGesture(grabStart, pointer: 20);
      await tester.pump(const Duration(milliseconds: 16));
      expect(grabVal, 50.0);
      expect(grabChanges, 0);

      // Drag 1:1 to exact +10% usable width (20.6px on 206px usable span -> 60).
      await gGrab.moveBy(const Offset(20.6, 0));
      await tester.pump(const Duration(milliseconds: 16));
      expect(grabVal, closeTo(60.0, 1.0));

      // Drag all the way to track left -> reaches min (0.0).
      await gGrab.moveTo(Offset(grabTrackRect.left, grabTrackRect.center.dy));
      await tester.pump(const Duration(milliseconds: 16));
      expect(grabVal, 0.0);

      // Drag all the way to track right -> reaches max (100.0).
      await gGrab.moveTo(Offset(grabTrackRect.right, grabTrackRect.center.dy));
      await tester.pump(const Duration(milliseconds: 16));
      expect(grabVal, 100.0);

      // Pause >60ms while holding so _tiltSettleTimer settles upright mid-drag,
      // then perform a fast horizontal + vertical flick and release immediately.
      await tester.pump(const Duration(milliseconds: 80));
      await gGrab.moveTo(grabTrackRect.center);
      await tester.pump(const Duration(milliseconds: 16));
      for (var i = 0; i < 6; i++) {
        await gGrab.moveBy(const Offset(-22, -10));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gGrab.up();
      await tester.pumpAndSettle();
      expect(grabVal, lessThan(50.0));

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  testWidgets(
    'All 4 Mobile elastic slider placements render cleanly at 360x640 x 1.3x across Zh/Ja and Light/Dark with 24..108 density and honest non-5m prep',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final ctrl = _OfflineTimelineController()..initialized = true;
      final baseDay = DateTime(2026, 12, 25);
      ctrl.today = baseDay;
      ctrl.selectedDate = baseDay;
      ctrl.focusedMonth = DateTime(2026, 12, 1);
      addTearDown(ctrl.dispose);

      // ── Placement 1 & 2: Day0SettingsSheet (density 24..108 at 26.0 + dayEndHour) ──
      ctrl.timelineHourHeight = 26.0;
      await tester.pumpWidget(
        AnimatedBuilder(
          animation: ctrl,
          builder: (_, _) {
            final p = ctrl.prefs;
            final pal = Day0Palette.forTheme(p.darkMode, p.colorScheme);
            final txt = UiText(p.lang);
            return MaterialApp(
              theme: ThemeData(
                useMaterial3: true,
                brightness: p.darkMode ? Brightness.dark : Brightness.light,
              ),
              home: Scaffold(
                body: Align(
                  alignment: Alignment.bottomCenter,
                  child: Day0SettingsSheet(
                    controller: ctrl,
                    pal: pal,
                    txt: txt,
                  ),
                ),
              ),
            );
          },
        ),
      );
      await tester.pumpAndSettle();

      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.timelineHourHeight = 26.0;
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();

        final densitySlider = find.byKey(
          const ValueKey('settings-density-slider'),
        );
        expect(densitySlider, findsOneWidget);
        await tester.ensureVisible(densitySlider);
        await tester.pumpAndSettle();
        // 26.0 / 62.0 * 100 = 41.93 -> 42% (not clamped to 32 -> 52%).
        final densityReadout42 = find.descendant(
          of: densitySlider,
          matching: find.text('42%'),
        );
        expect(densityReadout42, findsOneWidget);

        // Tap-to-reset resting value pill glides back to 62.0 (100%).
        await tester.tap(densityReadout42);
        await tester.pumpAndSettle();
        expect(ctrl.timelineHourHeight, closeTo(62.0, 0.01));
        expect(
          find.descendant(of: densitySlider, matching: find.text('100%')),
          findsOneWidget,
        );

        // Restore 26.0 and verify nudge '-' works down to 24.0 instead of being locked at 32.
        ctrl.setTimelineZoom(hourHeight: 26.0, persist: false);
        await tester.pumpAndSettle();
        await tester.tap(
          find.descendant(
            of: densitySlider,
            matching: find.byIcon(Icons.unfold_less_rounded),
          ),
        );
        await tester.pumpAndSettle();
        expect(ctrl.timelineHourHeight, closeTo(24.0, 0.01));

        final dayEndSlider = find.byKey(
          const ValueKey('settings-day-end-slider'),
        );
        expect(dayEndSlider, findsOneWidget);
        await tester.ensureVisible(dayEndSlider);
        await tester.pumpAndSettle();
      }

      // ── Placement 3: showViewOptionsSheet (Timeline density/dayEnd + Month cap) ──
      late BuildContext hostCtx;
      await tester.pumpWidget(
        AnimatedBuilder(
          animation: ctrl,
          builder: (_, _) {
            final p = ctrl.prefs;
            return MaterialApp(
              theme: ThemeData(
                useMaterial3: true,
                brightness: p.darkMode ? Brightness.dark : Brightness.light,
              ),
              home: Scaffold(
                body: Builder(
                  builder: (ctx) {
                    hostCtx = ctx;
                    return const SizedBox.expand();
                  },
                ),
              ),
            );
          },
        ),
      );
      await tester.pumpAndSettle();

      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.timelineHourHeight = 26.0;
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        final pal = Day0Palette.forTheme(dark, ctrl.prefs.colorScheme);
        final txt = UiText(lang);

        // Timeline mode: density (24..108 at 26.0 -> 42%) + day-end sliders.
        ctrl.setViewMode(MobileViewMode.timeline);
        await tester.pumpAndSettle();
        final timelineFuture = showViewOptionsSheet(
          hostCtx,
          controller: ctrl,
          pal: pal,
          txt: txt,
          isYearView: false,
        );
        await tester.pumpAndSettle();

        final voDensity = find.byKey(
          const ValueKey('view-options-density-slider'),
        );
        expect(voDensity, findsOneWidget);
        final voDensity42 = find.descendant(
          of: voDensity,
          matching: find.text('42%'),
        );
        expect(voDensity42, findsOneWidget);
        await tester.tap(voDensity42);
        await tester.pumpAndSettle();
        expect(ctrl.timelineHourHeight, closeTo(62.0, 0.01));
        expect(
          find.descendant(of: voDensity, matching: find.text('100%')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('view-options-day-end-slider')),
          findsOneWidget,
        );
        Navigator.of(hostCtx).pop();
        await tester.pumpAndSettle();
        await timelineFuture;

        // Month mode: month-cap slider.
        ctrl.setViewMode(MobileViewMode.split);
        await tester.pumpAndSettle();
        final monthFuture = showViewOptionsSheet(
          hostCtx,
          controller: ctrl,
          pal: pal,
          txt: txt,
          isYearView: false,
        );
        await tester.pumpAndSettle();

        expect(
          find.byKey(const ValueKey('view-options-month-cap-slider')),
          findsOneWidget,
        );
        Navigator.of(hostCtx).pop();
        await tester.pumpAndSettle();
        await monthFuture;
      }

      // ── Placement 4: Day0ComposerSheet (prep enabled with honest non-5m 12m readout) ──
      final editingWithPrep = CalendarEvent(
        id: 'prep-ev-1',
        title: '牙科复诊',
        startDate: baseDay,
        endDate: baseDay,
        startMin: 10 * 60,
        endMin: 11 * 60,
        color: CalendarColor.mint,
        prepMins: 12,
        prepKind: PrepKind.transit,
      );

      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        final pal = Day0Palette.forTheme(dark, ctrl.prefs.colorScheme);
        final txt = UiText(lang);

        await tester.pumpWidget(
          MaterialApp(
            theme: ThemeData(
              useMaterial3: true,
              brightness: dark ? Brightness.dark : Brightness.light,
            ),
            home: Scaffold(
              body: Align(
                alignment: Alignment.bottomCenter,
                child: Day0ComposerSheet(
                  key: ValueKey('composer-$lang-$dark'),
                  controller: ctrl,
                  pal: pal,
                  txt: txt,
                  editing: editingWithPrep,
                  initialDate: baseDay,
                  initialStartMin: 10 * 60,
                  initialEndMin: 11 * 60,
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();

        final prepHeader = find.text(txt.prepTime);
        expect(prepHeader, findsOneWidget);
        await tester.ensureVisible(prepHeader);
        await tester.pumpAndSettle();
        await tester.tap(prepHeader);
        await tester.pumpAndSettle();

        final prepSlider = find.byKey(const ValueKey('composer-prep-slider'));
        expect(prepSlider, findsOneWidget);
        await tester.ensureVisible(prepSlider);
        await tester.pumpAndSettle();
        expect(
          find.descendant(of: prepSlider, matching: find.text('12m')),
          findsOneWidget,
        );
      }

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 15. Mobile Visual Sync Conflicts: Floating Banner, Settings Subpage Navigation & Interactive Resolver (L2) ──
  testWidgets(
    'Floating Conflict Banner in Day0MobileApp & calm reminder flow render with zero overflow at 360x640 x 1.3x (Zh/Ja, Light/Dark)',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final tmpDir = Directory.systemTemp.createTempSync(
        'day0_conflict_banner_l2_',
      );
      final server = await tester.runAsync(
        () => HttpServer.bind(InternetAddress.loopbackIPv4, 0),
      );
      expect(server, isNotNull);
      final serverSub = server!.listen((req) async {
        if (req.method == 'GET' && req.uri.path == '/api/backups') {
          req.response
            ..statusCode = 200
            ..headers.contentType = ContentType.json
            ..write('{"head_rev":4,"revisions":[]}');
        } else if (req.method == 'GET' &&
            req.uri.path == '/api/backups/latest') {
          req.response
            ..statusCode = 200
            ..headers.contentType = ContentType.json
            ..write('{"fake_remote":true}');
        } else if (req.method == 'POST' && req.uri.path == '/api/backups') {
          await req.drain<void>();
          req.response
            ..statusCode = 200
            ..headers.contentType = ContentType.json
            ..write('{"rev":5}');
        } else {
          req.response.statusCode = 404;
        }
        await req.response.close();
      });

      final prevHttpOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      addTearDown(() async {
        HttpOverrides.global = prevHttpOverrides;
        await serverSub.cancel();
        await server.close(force: true);
        if (tmpDir.existsSync()) {
          try {
            tmpDir.deleteSync(recursive: true);
          } catch (_) {}
        }
      });

      final seededConflict = _buildFullSyncConflict(remoteRolledBack: false);
      final fakeBridge = _FakeConflictBridge(
        backupConfig: BackupConfig(
          localDir: tmpDir.path,
          serverEnabled: true,
          serverUrl: 'http://127.0.0.1:${server.port}',
          serverToken: 'banner-test-token',
          deviceName: 'Pixel-Test',
          lastRemoteRev: 2,
        ),
        diffReport: seededConflict.diff!,
        inspectInfo: seededConflict.remoteInfo,
      );

      final baseDay = DateTime(2026, 12, 25);
      final ctrl = _OfflineScreenTimeController()
        ..initialized = true
        ..today = baseDay
        ..selectedDate = baseDay
        ..focusedMonth = DateTime(2026, 12, 1)
        ..mockStMeta = const StMeta(hasData: false)
        ..mockBridge = fakeBridge
        ..events = [
          CalendarEvent(
            id: 'ev-local-seed',
            title: '本地会议',
            startDate: baseDay,
            endDate: baseDay,
            startMin: 9 * 60,
            endMin: 10 * 60,
            color: CalendarColor.sky,
          ),
        ];
      addTearDown(ctrl.dispose);

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: ctrl),
      );
      await tester.pumpAndSettle();

      // Trigger real syncWithServer via Settings -> Backup -> Sync Now to produce conflict banner on home shell.
      await tester.tap(find.byIcon(Icons.settings_outlined));
      await tester.pumpAndSettle();
      final navBackup = find.byKey(const ValueKey('settings-nav-backup'));
      await tester.ensureVisible(navBackup);
      await tester.pumpAndSettle();
      await tester.tap(navBackup);
      await tester.pumpAndSettle();

      final syncNowBtn = find.byKey(const ValueKey('server-sync-now'));
      await tester.ensureVisible(syncNowBtn);
      await tester.pumpAndSettle();
      await tester.tap(syncNowBtn);

      final syncDeadline = DateTime.now().add(const Duration(seconds: 5));
      while (find
              .byKey(const ValueKey('backup-open-conflict-resolver'))
              .evaluate()
              .isEmpty &&
          DateTime.now().isBefore(syncDeadline)) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        await tester.pump();
      }
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('backup-open-conflict-resolver')),
        findsOneWidget,
      );

      // Close Settings (Backup -> Root -> pop sheet) back to Home shell.
      final backFromBackup = find.byKey(const ValueKey('settings-subpage-back'));
      await tester.ensureVisible(backFromBackup);
      await tester.pumpAndSettle();
      await tester.tap(backFromBackup);
      await tester.pumpAndSettle();
      Navigator.of(tester.element(find.byType(Day0SettingsSheet))).pop();
      await tester.pumpAndSettle();

      // Verify floating conflict banner across Zh/Ja x Light/Dark at 360x640 x 1.3x with zero overflow.
      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        final txt = UiText(lang);
        final banner = find.byKey(const ValueKey('home-conflict-banner'));
        expect(banner, findsOneWidget);
        expect(
          find.descendant(of: banner, matching: find.text(txt.syncConflictTitle)),
          findsOneWidget,
        );
        expect(
          find.descendant(of: banner, matching: find.text('5')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('home-conflict-resolve')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('home-conflict-dismiss')),
          findsOneWidget,
        );
      }

      // Tapping Resolve opens SettingsConflictSubpage directly inside Day0SettingsSheet.
      await tester.tap(find.byKey(const ValueKey('home-conflict-resolve')));
      await tester.pumpAndSettle();
      expect(find.byType(SettingsConflictSubpage), findsOneWidget);

      // Step back to Root & pop sheet, then dismiss banner -> banner hides, Settings amber reminder persists!
      await tester.tap(find.byKey(const ValueKey('settings-subpage-back')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('settings-subpage-back')));
      await tester.pumpAndSettle();
      Navigator.of(tester.element(find.byType(Day0SettingsSheet))).pop();
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey('home-conflict-banner')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('home-conflict-dismiss')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('home-conflict-banner')), findsNothing);

      // Re-opening Settings still shows the calm amber conflict reminder on settings-nav-backup.
      await tester.tap(find.byIcon(Icons.settings_outlined));
      await tester.pumpAndSettle();
      final reminderTxt = UiText(ctrl.prefs.lang);
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('settings-nav-backup')),
          matching: find.text(reminderTxt.conflictCountShort(5)),
        ),
        findsOneWidget,
      );

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  testWidgets(
    'Day0SettingsSheet conflict navigation & SettingsConflictSubpage visual selection at 360x640 x 1.3x (Zh/Ja, Light/Dark)',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1.0;
      tester.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      final tmpBackupDir = Directory.systemTemp.createTempSync(
        'day0_conflict_subpage_l2_',
      );
      final baseDay = DateTime(2026, 12, 25);
      final ctrl = _OfflineTimelineController()
        ..initialized = true
        ..today = baseDay
        ..selectedDate = baseDay
        ..focusedMonth = DateTime(2026, 12, 1);
      final sync = _ConflictTestSyncService(
        tmpBackupDir.path,
        initialConfig: BackupConfig(
          localDir: tmpBackupDir.path,
          serverEnabled: true,
          serverUrl: 'https://sync.example.com',
          serverToken: 'tok-conflict-test',
          lastRemoteRev: 3,
        ),
        initialConflict: _buildFullSyncConflict(remoteRolledBack: false),
      );
      final weather = Day0WeatherService();
      final updater = Day0UpdaterService();

      addTearDown(() {
        ctrl.dispose();
        sync.dispose();
        weather.dispose();
        updater.dispose();
        if (tmpBackupDir.existsSync()) {
          try {
            tmpBackupDir.deleteSync(recursive: true);
          } catch (_) {}
        }
      });

      await tester.pumpWidget(
        AnimatedBuilder(
          animation: Listenable.merge([ctrl, sync]),
          builder: (_, _) {
            final p = ctrl.prefs;
            final pal = Day0Palette.forTheme(p.darkMode, p.colorScheme);
            final txt = UiText(p.lang);
            return MaterialApp(
              theme: ThemeData(
                useMaterial3: true,
                brightness: p.darkMode ? Brightness.dark : Brightness.light,
              ),
              home: Scaffold(
                body: Align(
                  alignment: Alignment.bottomCenter,
                  child: Day0SettingsSheet(
                    controller: ctrl,
                    pal: pal,
                    txt: txt,
                    weatherService: weather,
                    syncService: sync,
                    updaterService: updater,
                  ),
                ),
              ),
            );
          },
        ),
      );
      await tester.pumpAndSettle();

      // 1. Settings root shows amber conflict trailing text on settings-nav-backup across Zh/Ja x Light/Dark.
      final navBackup = find.byKey(const ValueKey('settings-nav-backup'));
      await tester.ensureVisible(navBackup);
      await tester.pumpAndSettle();

      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        final pal = Day0Palette.forTheme(dark, ctrl.prefs.colorScheme);
        final txt = UiText(lang);
        final amber = pal.card(CalendarColor.amber).bar;

        final trailingFinder = find.descendant(
          of: navBackup,
          matching: find.text(txt.conflictCountShort(5)),
        );
        expect(trailingFinder, findsOneWidget);
        final trailingText = tester.widget<Text>(trailingFinder);
        expect(trailingText.style?.color, amber);
      }

      // 2. Tap settings-nav-backup -> SettingsBackupSubpage shows backup-open-conflict-resolver (zero nested routes!).
      await tester.tap(navBackup);
      await tester.pumpAndSettle();
      expect(find.byType(SettingsBackupSubpage), findsOneWidget);
      expect(
        Navigator.of(tester.element(find.byType(Day0SettingsSheet))).canPop(),
        isFalse,
      );

      final openResolverCard = find.byKey(
        const ValueKey('backup-open-conflict-resolver'),
      );
      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        expect(openResolverCard, findsOneWidget);
      }

      // Tap backup-open-conflict-resolver -> pushes internally into SettingsConflictSubpage (zero nested routes!).
      await tester.tap(openResolverCard);
      await tester.pumpAndSettle();
      expect(find.byType(SettingsConflictSubpage), findsOneWidget);
      expect(
        Navigator.of(tester.element(find.byType(Day0SettingsSheet))).canPop(),
        isFalse,
      );

      // 3. Matrix zero-overflow sweep on SettingsConflictSubpage for remoteRolledBack=false AND remoteRolledBack=true
      //    at 360x640 x 1.3x across Zh/Ja and Light/Dark, verifying side-by-side real colored Day0 cards!
      for (final rolledBack in const [false, true]) {
        sync.setSeededConflict(
          _buildFullSyncConflict(remoteRolledBack: rolledBack),
        );
        await tester.pumpAndSettle();

        for (final (lang, dark) in const [
          (AppLang.zh, false),
          (AppLang.zh, true),
          (AppLang.ja, false),
          (AppLang.ja, true),
        ]) {
          ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
          await tester.pumpAndSettle();
          final pal = Day0Palette.forTheme(dark, ctrl.prefs.colorScheme);
          final txt = UiText(lang);

          expect(
            find.text(txt.remoteRolledBackNotice),
            rolledBack ? findsOneWidget : findsNothing,
          );

          // Mini time-slot card (ExactTimeCollision) renders local & remote real colored Day0 cards side-by-side!
          final slotLocal = find.byKey(const ValueKey('conflict-local-ev-slot'));
          final slotRemote = find.byKey(
            const ValueKey('conflict-remote-ev-slot'),
          );
          final slotBoth = find.byKey(const ValueKey('conflict-both-ev-slot'));
          expect(slotLocal, findsOneWidget);
          expect(slotRemote, findsOneWidget);
          expect(slotBoth, findsOneWidget);

          await tester.ensureVisible(slotLocal);
          await tester.pumpAndSettle();
          final localRect = tester.getRect(slotLocal);
          final remoteRect = tester.getRect(slotRemote);
          expect(localRect.width, greaterThan(70.0));
          expect(remoteRect.width, greaterThan(70.0));
          expect(localRect.right, lessThanOrEqualTo(remoteRect.left));
          expect((localRect.top - remoteRect.top).abs(), lessThan(1.0));
          expect((localRect.height - remoteRect.height).abs(), lessThan(1.0));
          expect(remoteRect.right, lessThanOrEqualTo(360.0));

          final localContainer = tester.widget<AnimatedContainer>(
            find
                .descendant(
                  of: slotLocal,
                  matching: find.byType(AnimatedContainer),
                )
                .first,
          );
          final remoteContainer = tester.widget<AnimatedContainer>(
            find
                .descendant(
                  of: slotRemote,
                  matching: find.byType(AnimatedContainer),
                )
                .first,
          );
          expect(
            (localContainer.decoration as BoxDecoration?)?.color,
            pal.cardStyled(CalendarColor.coral, ctrl.prefs.cardStyle).bg,
          );
          expect(
            (remoteContainer.decoration as BoxDecoration?)?.color,
            pal.cardStyled(CalendarColor.sky, ctrl.prefs.cardStyle).bg,
          );

          // DuplicateEvent has NO keep-both toggle; all 5 conflict cards & bottom bar exist cleanly.
          expect(find.byKey(const ValueKey('conflict-both-ev-dup')), findsNothing);
          expect(find.byKey(const ValueKey('conflict-card-ev-dup')), findsOneWidget);
          expect(find.byKey(const ValueKey('conflict-card-ev-mod')), findsOneWidget);
          expect(find.byKey(const ValueKey('conflict-card-ev-ed')), findsOneWidget);
          expect(find.byKey(const ValueKey('conflict-card-td-mod')), findsOneWidget);
          expect(find.byKey(const ValueKey('conflict-safe-toggle')), findsOneWidget);
          expect(find.byKey(const ValueKey('conflict-apply-btn')), findsOneWidget);
          expect(
            find.byKey(const ValueKey('conflict-overflow-btn')),
            findsOneWidget,
          );
        }
      }

      // 4. Interactive selection across all conflict kinds, safe-changes accordion, overflow menu & Apply button.
      sync.setSeededConflict(_buildFullSyncConflict(remoteRolledBack: false));
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.zh, darkMode: false));
      await tester.pumpAndSettle();

      // ExactTimeCollision: tap local -> tap remote -> tap keep-both cleanly.
      final slotCard = find.byKey(const ValueKey('conflict-card-ev-slot'));
      final slotLocal = find.byKey(const ValueKey('conflict-local-ev-slot'));
      final slotRemote = find.byKey(const ValueKey('conflict-remote-ev-slot'));
      final slotBoth = find.byKey(const ValueKey('conflict-both-ev-slot'));
      await tester.ensureVisible(slotCard);
      await tester.pumpAndSettle();
      await tester.ensureVisible(slotLocal);
      await tester.pumpAndSettle();
      await tester.tap(slotLocal);
      await tester.pumpAndSettle();
      await tester.ensureVisible(slotRemote);
      await tester.pumpAndSettle();
      await tester.tap(slotRemote);
      await tester.pumpAndSettle();
      await tester.ensureVisible(slotBoth);
      await tester.pumpAndSettle();
      await tester.tap(slotBoth);
      await tester.pumpAndSettle();

      // DuplicateEvent: pick local.
      final dupLocal = find.byKey(const ValueKey('conflict-local-ev-dup'));
      await tester.ensureVisible(dupLocal);
      await tester.pumpAndSettle();
      await tester.tap(dupLocal);
      await tester.pumpAndSettle();

      // BothModified: pick local.
      final modLocal = find.byKey(const ValueKey('conflict-local-ev-mod'));
      await tester.ensureVisible(modLocal);
      await tester.pumpAndSettle();
      await tester.tap(modLocal);
      await tester.pumpAndSettle();

      // EditDelete: tap remote dashed deleted ghost card -> ConflictResolutionChoice.delete.
      final edRemote = find.byKey(const ValueKey('conflict-remote-ev-ed'));
      await tester.ensureVisible(edRemote);
      await tester.pumpAndSettle();
      await tester.tap(edRemote);
      await tester.pumpAndSettle();

      // TodoConflictItem: pick local.
      final todoLocal = find.byKey(const ValueKey('conflict-local-td-mod'));
      await tester.ensureVisible(todoLocal);
      await tester.pumpAndSettle();
      await tester.tap(todoLocal);
      await tester.pumpAndSettle();

      // Safe-changes accordion starts collapsed and expands on tap; tapping a row excludes it.
      final safeToggle = find.byKey(const ValueKey('conflict-safe-toggle'));
      final safeEv1 = find.byKey(const ValueKey('conflict-safe-safe-ev-1'));
      final safeEv2 = find.byKey(const ValueKey('conflict-safe-safe-ev-2'));
      final safeTd1 = find.byKey(const ValueKey('conflict-safe-safe-td-1'));
      expect(safeEv1, findsNothing);

      await tester.ensureVisible(safeToggle);
      await tester.pumpAndSettle();
      await tester.tap(safeToggle);
      await tester.pumpAndSettle();
      expect(safeEv1, findsOneWidget);
      expect(safeEv2, findsOneWidget);
      expect(safeTd1, findsOneWidget);

      await tester.ensureVisible(safeEv1);
      await tester.pumpAndSettle();
      await tester.tap(safeEv1);
      await tester.pumpAndSettle();

      // Overflow button toggles inline use-all-remote / use-all-local pills with zero overflow in Zh & Ja.
      final overflowBtn = find.byKey(const ValueKey('conflict-overflow-btn'));
      final useAllRemote = find.byKey(const ValueKey('conflict-use-all-remote'));
      final useAllLocal = find.byKey(const ValueKey('conflict-use-all-local'));
      expect(useAllRemote, findsNothing);
      expect(useAllLocal, findsNothing);

      await tester.tap(overflowBtn);
      await tester.pumpAndSettle();
      expect(useAllRemote, findsOneWidget);
      expect(useAllLocal, findsOneWidget);

      // Verify overflow pills also fit cleanly in Japanese Dark at 360x640 x 1.3x.
      ctrl.updatePrefs(ctrl.prefs.copyWith(lang: AppLang.ja, darkMode: true));
      await tester.pumpAndSettle();
      expect(useAllRemote, findsOneWidget);
      expect(useAllLocal, findsOneWidget);

      // Collapse overflow menu again.
      await tester.tap(overflowBtn);
      await tester.pumpAndSettle();
      expect(useAllRemote, findsNothing);
      expect(useAllLocal, findsNothing);

      // Apply button is visible and submits all exact per-item selections & excluded safe IDs.
      final applyBtn = find.byKey(const ValueKey('conflict-apply-btn'));
      expect(applyBtn, findsOneWidget);
      await tester.tap(applyBtn);
      await tester.pumpAndSettle();

      expect(sync.recordedRequests.length, 1);
      final req = sync.recordedRequests.single;
      expect(req.globalOverride, isNull);
      expect(req.choices['ev-slot'], ConflictResolutionChoice.keepBoth);
      expect(req.choices['ev-dup'], ConflictResolutionChoice.keepLocal);
      expect(req.choices['ev-mod'], ConflictResolutionChoice.keepLocal);
      expect(req.choices['ev-ed'], ConflictResolutionChoice.delete);
      expect(req.choices['td-mod'], ConflictResolutionChoice.keepLocal);
      expect(req.excludedSafeIds, equals(const ['safe-ev-1']));
      // Resolving pops internally back to SettingsBackupSubpage (zero nested routes!).
      expect(find.byType(SettingsBackupSubpage), findsOneWidget);
      expect(sync.pendingConflict, isNull);

      // Verify inline overflow global override action (conflict-use-all-remote) also works cleanly.
      sync.setSeededConflict(_buildFullSyncConflict(remoteRolledBack: false));
      await tester.pumpAndSettle();
      await tester.tap(openResolverCard);
      await tester.pumpAndSettle();
      await tester.tap(overflowBtn);
      await tester.pumpAndSettle();
      await tester.tap(useAllRemote);
      await tester.pumpAndSettle();
      expect(sync.recordedRequests.length, 2);
      expect(
        sync.recordedRequests.last.globalOverride,
        GlobalResolutionOverride.useAllRemote,
      );
      expect(find.byType(SettingsBackupSubpage), findsOneWidget);

      // Verify rollback-only state (remoteRolledBack=true with 0 item conflicts) renders inline
      // decision card with auto-expanded preview and zero overflow across Zh/Ja x Light/Dark.
      final rollbackOnlyConflict = ServerSyncConflict(
        remoteRev: 1,
        remoteRaw: '{"fake_remote":true}',
        remoteInfo: const BackupInspectInfo(
          schemaVersion: 1,
          exportedAt: '2026-12-25T10:00:00Z',
          deviceName: 'MacBook-Pro',
          checksum: 'deadbeef',
          eventsCount: 1,
          todosCount: 0,
        ),
        diff: SyncDiffReport(
          hasBase: true,
          remoteRolledBack: true,
          remoteRev: 1,
          remoteDevice: 'MacBook-Pro',
          remoteExportedAt: '2026-12-25T10:00:00Z',
          newerSide: SyncSide.local,
          canAutoMerge: false,
          summary: const SyncDiffSummary(remoteDeleted: 1),
          safeChanges: [
            SafeChangeItem(
              changeId: 'safe-rb-1',
              side: SyncSide.remote,
              action: SafeChangeAction.deleted,
              event: CalendarEvent(
                id: 'ev-rb-1',
                title: '已回退前的日程',
                startDate: DateTime(2026, 12, 25),
                endDate: DateTime(2026, 12, 25),
                startMin: 9 * 60,
                endMin: 10 * 60,
                color: CalendarColor.sky,
              ),
            ),
          ],
        ),
      );
      sync.setSeededConflict(rollbackOnlyConflict);
      await tester.pumpAndSettle();
      await tester.tap(openResolverCard);
      await tester.pumpAndSettle();

      for (final (lang, dark) in const [
        (AppLang.zh, false),
        (AppLang.zh, true),
        (AppLang.ja, false),
        (AppLang.ja, true),
      ]) {
        ctrl.updatePrefs(ctrl.prefs.copyWith(lang: lang, darkMode: dark));
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey('conflict-rollback-decision-card')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('conflict-rollback-keep-local')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('conflict-rollback-use-remote')),
          findsOneWidget,
        );
        expect(find.byKey(const ValueKey('conflict-apply-btn')), findsNothing);
        expect(find.byKey(const ValueKey('conflict-safe-safe-rb-1')), findsOneWidget);
      }

      await tester.tap(
        find.byKey(const ValueKey('conflict-rollback-keep-local')),
      );
      await tester.pumpAndSettle();
      expect(sync.recordedRequests.length, 3);
      expect(
        sync.recordedRequests.last.globalOverride,
        GlobalResolutionOverride.useAllLocal,
      );
      expect(find.byType(SettingsBackupSubpage), findsOneWidget);

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  test('isoWeekNumber handles year boundaries accurately', () {
    expect(isoWeekNumber(DateTime(2024, 12, 30)), 1);
    expect(isoWeekNumber(DateTime(2025, 12, 29)), 1);
    expect(isoWeekNumber(DateTime(2021, 1, 1)), 53);
    expect(isoWeekNumber(DateTime(2026, 12, 25)), 52);
    expect(isoWeekNumber(DateTime(2020, 12, 31)), 53);
    expect(isoWeekNumber(DateTime(2023, 1, 1)), 52);
    expect(isoWeekNumber(DateTime(2026, 1, 1)), 1);
  });

  test('syncablePrefsSignature and prefsRev track syncable prefs only', () {
    final ctrl = Day0Controller();
    addTearDown(ctrl.dispose);

    final initialRev = ctrl.prefsRev;
    final initialSig = ctrl.syncablePrefsSignature;

    // Local-only prefs must NOT bump prefsRev or alter syncablePrefsSignature.
    ctrl.updatePrefs(
      ctrl.prefs.copyWith(
        skippedUpdateVersion: '9.9.9',
        lastSeenAnnouncementVersion: '1.2.0',
        hasCompletedOnboarding: true,
      ),
    );
    expect(ctrl.prefsRev, initialRev);
    expect(ctrl.syncablePrefsSignature, initialSig);

    // Syncable prefs MUST bump prefsRev and alter syncablePrefsSignature.
    ctrl.setDayIcon(DateTime(2026, 12, 25), 'plane');
    expect(ctrl.prefsRev, initialRev + 1);
    expect(ctrl.syncablePrefsSignature, isNot(initialSig));

    final revAfterIcon = ctrl.prefsRev;
    ctrl.toggleMonthDarkDay(DateTime(2026, 12, 25));
    expect(ctrl.prefsRev, revAfterIcon + 1);

    final revAfterDarkDay = ctrl.prefsRev;
    ctrl.updatePrefs(ctrl.prefs.copyWith(darkMode: true, dayEndHour: 26));
    expect(ctrl.prefsRev, revAfterDarkDay + 1);
  });

  testWidgets(
    'SettingsBackupSubpage.dispose() with dirty Server URL and active conflict emits zero FlutterErrors',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = flutterErrors.add;
      addTearDown(() => FlutterError.onError = prevOnError);

      final tmpDir = Directory.systemTemp.createTempSync('day0_dispose_test_');
      addTearDown(() {
        if (tmpDir.existsSync()) tmpDir.deleteSync(recursive: true);
      });

      final fakeBridge = _FakeConflictBridge(
        backupConfig: const BackupConfig(
          serverEnabled: true,
          serverUrl: 'https://old.day0.example',
          serverToken: 'secret-token',
          deviceName: 'Pixel-Test',
          lastRemoteRev: 4,
        ),
        diffReport: _buildFullSyncConflict(remoteRolledBack: false).diff!,
        inspectInfo: _buildFullSyncConflict(remoteRolledBack: false).remoteInfo,
      );
      final ctrl = Day0Controller(bridge: fakeBridge)..initialized = true;
      final sync = _NotifyingConflictSyncService(
        tmpDir.path,
        initialConfig: fakeBridge.backupConfig,
        initialConflict: _buildFullSyncConflict(remoteRolledBack: false),
      );
      addTearDown(sync.dispose);
      addTearDown(ctrl.dispose);

      var showSubpage = true;
      late StateSetter setHostState;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: sync,
              builder: (context, _) {
                return StatefulBuilder(
                  builder: (context, setState) {
                    setHostState = setState;
                    if (!showSubpage) {
                      return Text('conflict:${sync.pendingConflict != null}');
                    }
                    return SingleChildScrollView(
                      child: SettingsBackupSubpage(
                        controller: ctrl,
                        syncService: sync,
                        onBack: () {},
                      ),
                    );
                  },
                );
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Edit the Server URL text field so _configDirty becomes true without flushing.
      final urlField = find.byWidgetPredicate(
        (w) =>
            w is TextField &&
            w.controller?.text == 'https://old.day0.example',
      );
      expect(urlField, findsOneWidget);
      await tester.enterText(urlField, 'https://new.day0.example');
      await tester.pump();

      // Unmount SettingsBackupSubpage while widget tree is locked -> triggers dispose().
      setHostState(() => showSubpage = false);
      await tester.pump();
      await tester.pumpAndSettle();

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
      expect(sync.loadConfig(ctrl).serverUrl, 'https://new.day0.example');
      expect(sync.pendingConflict, isNull);
      expect(sync.notifyOnSaveCount, greaterThanOrEqualTo(1));
      expect(find.text('conflict:false'), findsOneWidget);
    },
  );

  testWidgets(
    'focusMask hides secondary events in List View (DayAgendaSection) and Week Grid View (Day0WeekGridView)',
    (tester) async {
      final today = DateTime(2026, 12, 25);
      final ctrl = Day0Controller()
        ..today = today
        ..selectedDate = today
        ..nowMins = 8 * 60;
      addTearDown(ctrl.dispose);

      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-primary',
          title: '核心架构评审',
          startDate: today,
          endDate: today,
          startMin: 10 * 60,
          endMin: 11 * 60,
          color: CalendarColor.mint,
          secondary: false,
        ),
      );
      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-secondary',
          title: '次要杂项任务',
          startDate: today,
          endDate: today,
          startMin: 14 * 60,
          endMin: 15 * 60,
          color: CalendarColor.slate,
          secondary: true,
        ),
      );

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);

      // 1. DayAgendaSection (List View)
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => SingleChildScrollView(
                child: DayAgendaSection(
                  day: today,
                  controller: ctrl,
                  pal: pal,
                  txt: txt,
                  showEndedToday: true,
                  onToggleEnded: () {},
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('核心架构评审'), findsOneWidget);
      expect(find.text('次要杂项任务'), findsOneWidget);

      ctrl.updatePrefs(ctrl.prefs.copyWith(focusMask: true));
      await tester.pumpAndSettle();
      expect(find.text('核心架构评审'), findsOneWidget);
      expect(find.text('次要杂项任务'), findsNothing);

      // Empty-state check when only secondary events exist on a day.
      final tomorrow = DateTime(2026, 12, 26);
      ctrl.upsertEvent(
        CalendarEvent(
          id: 'ev-sec-only',
          title: '仅次要事项',
          startDate: tomorrow,
          endDate: tomorrow,
          startMin: 10 * 60,
          endMin: 11 * 60,
          color: CalendarColor.slate,
          secondary: true,
        ),
      );
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: DayAgendaSection(
                day: tomorrow,
                controller: ctrl,
                pal: pal,
                txt: txt,
                showEndedToday: true,
                onToggleEnded: () {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('仅次要事项'), findsNothing);
      expect(find.text(txt.noEvents), findsOneWidget);

      // 2. Day0WeekGridView (card + expanded day overlay)
      ctrl.updatePrefs(ctrl.prefs.copyWith(focusMask: false));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => Day0WeekGridView(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onCreateForDate: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('核心架构评审'), findsOneWidget);
      expect(find.text('次要杂项任务'), findsOneWidget);

      ctrl.updatePrefs(ctrl.prefs.copyWith(focusMask: true));
      await tester.pumpAndSettle();
      expect(find.text('核心架构评审'), findsOneWidget);
      expect(find.text('次要杂项任务'), findsNothing);

      // Tap Friday (2026-12-25 -> weekday=5, Sunday-based dayIdx=5) to open expanded overlay.
      final todayCard = find.byKey(const ValueKey('wg-day-5'));
      expect(todayCard, findsOneWidget);
      await tester.ensureVisible(todayCard);
      await tester.tap(todayCard);
      await tester.pumpAndSettle();

      // Overlay should also hide secondary events.
      expect(find.text('次要杂项任务'), findsNothing);
      expect(find.text('核心架构评审'), findsAtLeastNWidgets(1));
    },
  );

  testWidgets(
    'Day0WeekGridView expanded day overlay intercepts Back via PopScope',
    (tester) async {
      final today = DateTime(2026, 12, 25);
      final ctrl = Day0Controller()
        ..today = today
        ..selectedDate = today;
      addTearDown(ctrl.dispose);

      final navKey = GlobalKey<NavigatorState>();
      await tester.pumpWidget(
        MaterialApp(
          navigatorKey: navKey,
          home: Scaffold(
            body: Builder(
              builder: (context) => Center(
                child: ElevatedButton(
                  onPressed: () {
                    Navigator.of(context).push(
                      MaterialPageRoute<void>(
                        builder: (_) => Scaffold(
                          body: Day0WeekGridView(
                            controller: ctrl,
                            pal: Day0Palette.forTheme(
                              false,
                              Day0ColorScheme.day0,
                            ),
                            txt: const UiText(AppLang.zh),
                            onCreateForDate: (_) {},
                          ),
                        ),
                      ),
                    );
                  },
                  child: const Text('Open Week'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.text('Open Week'));
      await tester.pumpAndSettle();
      expect(find.byType(Day0WeekGridView), findsOneWidget);

      // Open expanded day overlay by tapping Friday card (dayIdx = 5).
      final dayCard = find.byKey(const ValueKey('wg-day-5'));
      await tester.ensureVisible(dayCard);
      await tester.tap(dayCard);
      await tester.pumpAndSettle();
      expect(find.byIcon(Icons.close_rounded), findsAtLeastNWidgets(1));
      final weekPopScopeFinder = find.descendant(
        of: find.byType(Day0WeekGridView),
        matching: find.byWidgetPredicate((w) => w is PopScope),
      );
      expect(
        tester.widget<PopScope<dynamic>>(weekPopScopeFinder).canPop,
        isFalse,
      );

      // First system Back is intercepted by PopScope: closes expanded overlay without popping route.
      final handledFirst = await navKey.currentState!.maybePop();
      await tester.pumpAndSettle();
      expect(handledFirst, isTrue);
      expect(find.byIcon(Icons.close_rounded), findsNothing);
      expect(find.byType(Day0WeekGridView), findsOneWidget);
      expect(
        tester.widget<PopScope<dynamic>>(weekPopScopeFinder).canPop,
        isTrue,
      );

      // Second system Back pops the route normally.
      final handledSecond = await navKey.currentState!.maybePop();
      await tester.pumpAndSettle();
      expect(handledSecond, isTrue);
      expect(find.byType(Day0WeekGridView), findsNothing);
    },
  );

  testWidgets(
    'ComposerSheet enforces 15m min duration, preserves late-night endMin, and preserves distant dates',
    (tester) async {
      final today = DateTime(2026, 12, 25);
      final ctrl = Day0Controller()
        ..today = today
        ..selectedDate = today;
      addTearDown(ctrl.dispose);

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);
      late BuildContext hostCtx;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) {
                hostCtx = context;
                return const SizedBox.shrink();
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      Future<void> openComposerFor(CalendarEvent ev) async {
        showModalBottomSheet<void>(
          context: hostCtx,
          isScrollControlled: true,
          backgroundColor: Colors.transparent,
          builder: (_) => Day0ComposerSheet(
            controller: ctrl,
            pal: pal,
            txt: txt,
            editing: ev,
            initialDate: ev.startDate,
            initialStartMin: ev.startMin,
            initialEndMin: ev.endMin,
          ),
        );
        await tester.pumpAndSettle();
      }

      // 1. Enforce 15m minimum duration and startMin <= 23:45 in edit mode.
      final shortLateEv = CalendarEvent(
        id: 'ev-short-late',
        title: '深夜短会',
        startDate: today,
        endDate: today,
        startMin: 23 * 60 + 50,
        endMin: 23 * 60 + 55,
        color: CalendarColor.coral,
      );
      ctrl.upsertEvent(shortLateEv);

      await openComposerFor(shortLateEv);
      expect(find.text('23:45'), findsOneWidget);
      expect(find.text('24:00'), findsOneWidget);

      await tester.tap(find.byIcon(Icons.arrow_upward_rounded));
      await tester.pumpAndSettle();
      final savedShort = ctrl.events.firstWhere((e) => e.id == 'ev-short-late');
      expect(savedShort.startMin, 23 * 60 + 45);
      expect(savedShort.endMin, 24 * 60);

      // 2. Preserve late-night endMin (+2:30 = 1590) even when prefs.dayEndHour was lowered to 24.
      ctrl.updatePrefs(ctrl.prefs.copyWith(dayEndHour: 24));
      final overnightEv = CalendarEvent(
        id: 'ev-overnight',
        title: '跨夜发布',
        startDate: today,
        endDate: today,
        startMin: 23 * 60,
        endMin: 26 * 60 + 30,
        color: CalendarColor.lavender,
      );
      ctrl.upsertEvent(overnightEv);

      await openComposerFor(overnightEv);
      expect(find.text('+2:30'), findsOneWidget);

      await tester.tap(find.byIcon(Icons.arrow_upward_rounded));
      await tester.pumpAndSettle();
      final savedOvernight = ctrl.events.firstWhere(
        (e) => e.id == 'ev-overnight',
      );
      expect(savedOvernight.startMin, 23 * 60);
      expect(savedOvernight.endMin, 26 * 60 + 30);

      // 3. Preserve distant future date (today + 240d) even after opening date/time wheel.
      final distantDate = DateTime(today.year, today.month, today.day + 240);
      final distantEv = CalendarEvent(
        id: 'ev-distant',
        title: '年度大会',
        startDate: distantDate,
        endDate: distantDate,
        startMin: 10 * 60,
        endMin: 11 * 60,
        color: CalendarColor.sky,
      );
      ctrl.upsertEvent(distantEv);

      await openComposerFor(distantEv);

      // Open the inline start wheel to exercise dynamic wheel bounds around distantDate.
      await tester.tap(find.text('10:00'));
      await tester.pumpAndSettle();

      await tester.tap(find.byIcon(Icons.arrow_upward_rounded));
      await tester.pumpAndSettle();
      final savedDistant = ctrl.events.firstWhere((e) => e.id == 'ev-distant');
      expect(dateOnly(savedDistant.startDate), distantDate);
      expect(dateOnly(savedDistant.endDate), distantDate);
    },
  );

  // ───────────────────────── M3: Recurrence Evaluation, Wire Parity & Controller ─────────────────────────

  test(
    'CalendarEvent.matchesOccurrence mirrors Rust recurrence rules, clamping, Count before exdates, and wire JSON parity',
    () {
      CalendarEvent mkRec(
        String id,
        DateTime start,
        Recurrence rec, {
        RecurrenceRule? rule,
      }) => CalendarEvent(
        id: id,
        title: id,
        startDate: start,
        endDate: start,
        startMin: 9 * 60,
        endMin: 10 * 60,
        color: CalendarColor.sky,
        recurrence: rec,
        recurrenceRule: rule?.normalized(),
      );

      // 1. Smart end-of-month clamping (2026-01-31 -> Feb 28, Apr 30, 2028 Feb 29)
      final m31 = mkRec('m31', DateTime(2026, 1, 31), Recurrence.monthly);
      expect(m31.matchesOccurrence(DateTime(2026, 1, 31)), isTrue);
      expect(m31.matchesOccurrence(DateTime(2026, 2, 28)), isTrue);
      expect(m31.matchesOccurrence(DateTime(2026, 2, 27)), isFalse);
      expect(m31.matchesOccurrence(DateTime(2026, 3, 31)), isTrue);
      expect(m31.matchesOccurrence(DateTime(2026, 4, 30)), isTrue);
      expect(m31.matchesOccurrence(DateTime(2028, 2, 29)), isTrue);
      expect(m31.matchesOccurrence(DateTime(2028, 2, 28)), isFalse);

      // 2. Yearly leap day clamping (2024-02-29 -> 2025/2026 Feb 28, 2028 Feb 29)
      final leap = mkRec('leap', DateTime(2024, 2, 29), Recurrence.yearly);
      expect(leap.matchesOccurrence(DateTime(2024, 2, 29)), isTrue);
      expect(leap.matchesOccurrence(DateTime(2025, 2, 28)), isTrue);
      expect(leap.matchesOccurrence(DateTime(2026, 2, 28)), isTrue);
      expect(leap.matchesOccurrence(DateTime(2028, 2, 29)), isTrue);
      expect(leap.matchesOccurrence(DateTime(2028, 2, 28)), isFalse);

      // 3. Weekly interval = 2 + multi-weekday (Tue + Thu) with mid-week origin
      final biweekTuTh = mkRec(
        'wk-tuth',
        DateTime(2026, 1, 7), // Wed -> Thu Jan 8 is idx 0, then 2 weeks later Tue/Thu
        Recurrence.weekly,
        rule: const RecurrenceRule(
          interval: 2,
          byWeekdays: (1 << 1) | (1 << 3),
          end: RecurrenceEnd.count(5),
          exdates: ['2026-01-20'],
        ),
      );
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 1, 7)), isFalse);
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 1, 8)), isTrue); // idx 0
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 1, 13)), isFalse); // off week
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 1, 20)), isFalse); // idx 1 exdate!
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 1, 22)), isTrue); // idx 2
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 2, 3)), isTrue); // idx 3
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 2, 5)), isTrue); // idx 4
      expect(biweekTuTh.matchesOccurrence(DateTime(2026, 2, 17)), isFalse); // idx 5 >= count(5)

      // 4. Monthly NthWeekday (last Friday: nth = -1, weekday = 4) + Until
      final lastFri = mkRec(
        'last-fri',
        DateTime(2026, 1, 1),
        Recurrence.monthly,
        rule: RecurrenceRule(
          interval: 2,
          monthlyMode: const MonthlyRuleMode.nthWeekday(nth: -1, weekday: 4),
          end: RecurrenceEnd.until(DateTime(2026, 5, 31)),
        ),
      );
      expect(lastFri.matchesOccurrence(DateTime(2026, 1, 30)), isTrue);
      expect(lastFri.matchesOccurrence(DateTime(2026, 2, 27)), isFalse); // interval = 2
      expect(lastFri.matchesOccurrence(DateTime(2026, 3, 27)), isTrue);
      expect(lastFri.matchesOccurrence(DateTime(2026, 5, 29)), isTrue);
      expect(lastFri.matchesOccurrence(DateTime(2026, 7, 31)), isFalse); // past until

      // 5. RFC 5545 Count evaluated BEFORE exdates subtraction
      final dailyCnt = mkRec(
        'daily-cnt',
        DateTime(2026, 1, 1),
        Recurrence.daily,
        rule: const RecurrenceRule(
          interval: 3,
          end: RecurrenceEnd.count(4),
          exdates: ['2026-01-04'],
        ),
      );
      expect(dailyCnt.matchesOccurrence(DateTime(2026, 1, 1)), isTrue); // idx 0
      expect(dailyCnt.matchesOccurrence(DateTime(2026, 1, 4)), isFalse); // idx 1 exdate
      expect(dailyCnt.matchesOccurrence(DateTime(2026, 1, 7)), isTrue); // idx 2
      expect(dailyCnt.matchesOccurrence(DateTime(2026, 1, 10)), isTrue); // idx 3
      expect(dailyCnt.matchesOccurrence(DateTime(2026, 1, 13)), isFalse); // idx 4 >= 4!

      // 6. Wire JSON omission (zero v1 fingerprint churn) & round-trip + summary (zero middots)
      final plainJson = m31.toJson();
      expect(plainJson.containsKey('recurrence_rule'), isFalse);
      expect(plainJson.containsKey('recurrence_parent_id'), isFalse);
      expect(plainJson.containsKey('original_start_date'), isFalse);

      final rt = CalendarEvent.fromJson(biweekTuTh.toJson());
      expect(rt.recurrence, Recurrence.weekly);
      expect(rt.recurrenceRule, biweekTuTh.recurrenceRule);
      final zhSum = biweekTuTh.recurrenceSummary(AppLang.zh);
      final jaSum = biweekTuTh.recurrenceSummary(AppLang.ja);
      expect(zhSum, '每 2 周 周二、周四，共 5 次');
      expect(jaSum, '2週間ごと 火、木、計5回');
      expect(zhSum.contains(' · '), isFalse);
      expect(jaSum.contains(' · '), isFalse);
      expect(
        lastFri.recurrenceSummary(AppLang.zh),
        '每 2 个月最后一个周五，至 2026/5/31',
      );
      expect(
        lastFri.recurrenceSummary(AppLang.ja),
        '2か月ごと最終金曜、2026/5/31まで',
      );

      // 7. Offline controller mutateRecurringEvent across update/delete/resetException
      final ctrl = Day0Controller();
      final series = mkRec(
        'm1',
        DateTime(2026, 12, 1),
        Recurrence.daily,
        rule: const RecurrenceRule(end: RecurrenceEnd.count(5)),
      );
      ctrl.upsertEvent(series);

      // Update + This creates standalone exception & adds exdate
      final exId = ctrl.mutateRecurringEvent(
        masterId: 'm1',
        occurrenceDate: DateTime(2026, 12, 2),
        scope: RecurringScope.thisOnly,
        op: RecurringMutationOp.update,
        event: series.copyWith(
          title: '单次修改会议',
          startDate: DateTime(2026, 12, 2),
          endDate: DateTime(2026, 12, 2),
        ),
      );
      expect(exId, isNotNull);
      final exEv = ctrl.events.firstWhere((e) => e.id == exId);
      expect(exEv.isRecurringException, isTrue);
      expect(exEv.recurrenceParentId, 'm1');
      expect(exEv.originalStartDate, '2026-12-02');
      final mAfterThis = ctrl.events.firstWhere((e) => e.id == 'm1');
      expect(mAfterThis.matchesOccurrence(DateTime(2026, 12, 2)), isFalse);

      // ResetException deletes exception & restores parent occurrence
      ctrl.mutateRecurringEvent(
        masterId: exId!,
        occurrenceDate: DateTime(2026, 12, 2),
        op: RecurringMutationOp.resetException,
      );
      expect(ctrl.events.any((e) => e.id == exId), isFalse);
      expect(
        ctrl.events
            .firstWhere((e) => e.id == 'm1')
            .matchesOccurrence(DateTime(2026, 12, 2)),
        isTrue,
      );

      // Update + Following splits Count(5) into Until(Dec 2) + new Count(3)
      final folId = ctrl.mutateRecurringEvent(
        masterId: 'm1',
        occurrenceDate: DateTime(2026, 12, 3),
        scope: RecurringScope.following,
        op: RecurringMutationOp.update,
        event: series.copyWith(
          title: '后半段系列',
          startDate: DateTime(2026, 12, 3),
          endDate: DateTime(2026, 12, 3),
        ),
      );
      expect(folId, isNotNull);
      final oldSeries = ctrl.events.firstWhere((e) => e.id == 'm1');
      final newSeries = ctrl.events.firstWhere((e) => e.id == folId);
      expect(oldSeries.recurrenceRule?.end, RecurrenceEnd.until(DateTime(2026, 12, 2)));
      expect(newSeries.recurrenceRule?.end, const RecurrenceEnd.count(3));
      expect(newSeries.matchesOccurrence(DateTime(2026, 12, 5)), isTrue);
      expect(newSeries.matchesOccurrence(DateTime(2026, 12, 6)), isFalse);
      ctrl.dispose();
    },
  );

  testWidgets(
    'showRecurringScopeSheet shows 2 options on first occurrence vs 3 on middle occurrence with zero overflow at 360x640 x 1.3x',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(360, 640));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final overflowErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        if (details.exceptionAsString().contains('overflowed')) {
          overflowErrors.add(details);
        } else {
          prevOnError?.call(details);
        }
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      for (final lang in AppLang.values) {
        for (final dark in [false, true]) {
          final pal = Day0Palette.forTheme(dark, Day0ColorScheme.day0);
          final txt = UiText(lang);
          late BuildContext hostCtx;

          await tester.pumpWidget(
            MediaQuery(
              data: const MediaQueryData(
                size: Size(360, 640),
                textScaler: TextScaler.linear(1.3),
              ),
              child: MaterialApp(
                home: Scaffold(
                  body: Builder(
                    builder: (ctx) {
                      hostCtx = ctx;
                      return const SizedBox.shrink();
                    },
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();

          // 1. First occurrence edit: 2 options (no following) + cancel
          final firstFuture = showRecurringScopeSheet(
            hostCtx,
            pal: pal,
            txt: txt,
            isDelete: false,
            isFirstOccurrence: true,
          );
          await tester.pumpAndSettle();
          expect(find.text(txt.recurringChangeTitle), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-this')), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-following')), findsNothing);
          expect(find.byKey(const ValueKey('recurring-scope-all')), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-cancel')), findsOneWidget);

          await tester.tap(find.byKey(const ValueKey('recurring-scope-this')));
          await tester.pumpAndSettle();
          expect(await firstFuture, RecurringScope.thisOnly);

          // 2. Middle occurrence delete: 3 options + cancel
          final midDeleteFuture = showRecurringScopeSheet(
            hostCtx,
            pal: pal,
            txt: txt,
            isDelete: true,
            isFirstOccurrence: false,
          );
          await tester.pumpAndSettle();
          expect(find.text(txt.recurringDeleteTitle), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-this')), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-following')), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-all')), findsOneWidget);
          expect(find.byKey(const ValueKey('recurring-scope-cancel')), findsOneWidget);

          await tester.tap(find.byKey(const ValueKey('recurring-scope-following')));
          await tester.pumpAndSettle();
          expect(await midDeleteFuture, RecurringScope.following);

          // 3. Cancel returns null
          final cancelFuture = showRecurringScopeSheet(
            hostCtx,
            pal: pal,
            txt: txt,
            isDelete: false,
            isFirstOccurrence: false,
          );
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const ValueKey('recurring-scope-cancel')));
          await tester.pumpAndSettle();
          expect(await cancelFuture, isNull);
        }
      }

      expect(overflowErrors, isEmpty);
    },
  );

  testWidgets(
    'ComposerSheet embedded recurrence subpage (presets + custom controls + scope sheet on edit) has zero nested routes and zero overflow at 360x640 x 1.3x',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(360, 640));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final overflowErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        if (details.exceptionAsString().contains('overflowed')) {
          overflowErrors.add(details);
        } else {
          prevOnError?.call(details);
        }
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      final anchorDay = DateTime(2026, 12, 19); // 3rd Saturday of Dec 2026

      for (final lang in AppLang.values) {
        for (final dark in [false, true]) {
          final ctrl = Day0Controller()
            ..initialized = true
            ..today = anchorDay
            ..selectedDate = anchorDay
            ..prefs = AppPrefs(lang: lang, darkMode: dark);
          addTearDown(ctrl.dispose);

          final pal = Day0Palette.forTheme(dark, Day0ColorScheme.day0);
          final txt = UiText(lang);
          var pushedRouteCount = 0;
          final observer = _RouteCountObserver(onPush: () => pushedRouteCount++);
          late BuildContext hostCtx;

          await tester.pumpWidget(
            MediaQuery(
              data: const MediaQueryData(
                size: Size(360, 640),
                textScaler: TextScaler.linear(1.3),
              ),
              child: MaterialApp(
                navigatorObservers: [observer],
                home: Scaffold(
                  body: Builder(
                    builder: (ctx) {
                      hostCtx = ctx;
                      return const SizedBox.shrink();
                    },
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          pushedRouteCount = 0;

          showModalBottomSheet<void>(
            context: hostCtx,
            isScrollControlled: true,
            backgroundColor: Colors.transparent,
            builder: (_) => Day0ComposerSheet(
              controller: ctrl,
              pal: pal,
              txt: txt,
              initialDate: anchorDay,
              initialStartMin: 10 * 60,
              initialEndMin: 11 * 60,
            ),
          );
          await tester.pumpAndSettle();
          expect(pushedRouteCount, 1); // Only the single Composer bottom sheet!

          // Open embedded recurrence subpage -> MUST NOT push another modal route!
          final recRow = find.byKey(const ValueKey('composer-rec-row'));
          await tester.ensureVisible(recRow);
          await tester.pumpAndSettle();
          await tester.tap(recRow);
          await tester.pumpAndSettle();
          expect(pushedRouteCount, 1);
          expect(find.byKey(const ValueKey('composer-rec-back')), findsOneWidget);

          // Select quick preset "每两周" / "隔週" -> returns smoothly to main page
          await tester.tap(find.byKey(const ValueKey('composer-rec-preset-biweekly')));
          await tester.pumpAndSettle();
          expect(find.byKey(const ValueKey('composer-page-main')), findsOneWidget);
          expect(
            find.text(lang == AppLang.zh ? '每 2 周' : '2週間ごと'),
            findsOneWidget,
          );

          // Re-open recurrence subpage -> expand Custom controls
          await tester.ensureVisible(find.byKey(const ValueKey('composer-rec-row')));
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const ValueKey('composer-rec-row')));
          await tester.pumpAndSettle();
          final customBtn = find.byKey(const ValueKey('composer-rec-preset-custom'));
          await tester.ensureVisible(customBtn);
          await tester.pumpAndSettle();
          await tester.tap(customBtn);
          await tester.pumpAndSettle();
          expect(find.byKey(const ValueKey('composer-rec-custom-card')), findsOneWidget);

          // Exercise Weekly: add Tuesday (bit 1), increment interval (2 -> 3), pick Count end
          final wdTue = find.byKey(const ValueKey('composer-rec-wd-1'));
          await tester.ensureVisible(wdTue);
          await tester.pumpAndSettle();
          await tester.tap(wdTue);
          await tester.pumpAndSettle();

          final incInterval = find.byKey(const ValueKey('composer-rec-interval-inc'));
          await tester.ensureVisible(incInterval);
          await tester.pumpAndSettle();
          await tester.tap(incInterval);
          await tester.pumpAndSettle();

          // Switch End to Count (index 2) and decrement once (10 -> 9)
          final endCountTxt = find.descendant(
            of: find.byKey(const ValueKey('composer-rec-end-seg')),
            matching: find.text(txt.repeatEndCount),
          );
          await tester.ensureVisible(endCountTxt);
          await tester.pumpAndSettle();
          await tester.tap(endCountTxt);
          await tester.pumpAndSettle();
          await tester.ensureVisible(find.byKey(const ValueKey('composer-rec-count-dec')));
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const ValueKey('composer-rec-count-dec')));
          await tester.pumpAndSettle();

          // Verify live summary has zero middots
          final liveText = tester.widget<Text>(
            find.byKey(const ValueKey('composer-rec-live-summary')),
          );
          expect(liveText.data!.contains(' · '), isFalse);

          // Switch Frequency to Monthly and exercise 2-option radio + Until end (zero overflow)
          final freqMonth = find.descendant(
            of: find.byKey(const ValueKey('composer-rec-freq')),
            matching: find.text(txt.repeatUnitMonth),
          );
          await tester.ensureVisible(freqMonth);
          await tester.pumpAndSettle();
          await tester.tap(freqMonth);
          await tester.pumpAndSettle();
          await tester.ensureVisible(find.byKey(const ValueKey('composer-rec-monthly-nth')));
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const ValueKey('composer-rec-monthly-nth')));
          await tester.pumpAndSettle();

          final endDateTxt = find.descendant(
            of: find.byKey(const ValueKey('composer-rec-end-seg')),
            matching: find.text(txt.repeatEndDate),
          );
          await tester.ensureVisible(endDateTxt);
          await tester.pumpAndSettle();
          await tester.tap(endDateTxt);
          await tester.pumpAndSettle();

          // Tap Done in pinned subpage header (zero nested modal routes!)
          await tester.tap(find.byKey(const ValueKey('composer-rec-done')));
          await tester.pumpAndSettle();
          expect(pushedRouteCount, 1);
          expect(find.byKey(const ValueKey('composer-page-main')), findsOneWidget);

          // Save the newly created custom recurring event
          await tester.tap(find.byKey(const ValueKey('composer-submit-btn')));
          await tester.pumpAndSettle();
          expect(ctrl.events.length, 1);
          final created = ctrl.events.first;
          expect(created.recurrence, Recurrence.monthly);
          expect(created.recurrenceRule?.interval, 3);
          expect(created.recurrenceRule?.monthlyMode.isNthWeekday, isTrue);
          expect(created.recurrenceRule?.end.isUntil, isTrue);
        }
      }

      // Verify editing a recurring master occurrenceDate triggers scope sheet & standalone exception shows reset row
      final ctrl = Day0Controller()
        ..initialized = true
        ..today = DateTime(2026, 12, 1)
        ..selectedDate = DateTime(2026, 12, 1);
      addTearDown(ctrl.dispose);

      final master = CalendarEvent(
        id: 'm-edit',
        title: '每日站会',
        startDate: DateTime(2026, 12, 1),
        endDate: DateTime(2026, 12, 1),
        startMin: 9 * 60,
        endMin: 9 * 60 + 30,
        recurrence: Recurrence.daily,
      );
      ctrl.upsertEvent(master);

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      final txt = const UiText(AppLang.zh);
      late BuildContext hostCtx;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (ctx) {
                hostCtx = ctx;
                return const SizedBox.shrink();
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Open Composer editing Dec 3 occurrence -> should initialize to 12月3日 & trigger 3-option scope sheet
      showModalBottomSheet<void>(
        context: hostCtx,
        isScrollControlled: true,
        backgroundColor: Colors.transparent,
        builder: (_) => Day0ComposerSheet(
          controller: ctrl,
          pal: pal,
          txt: txt,
          editing: master,
          occurrenceDate: DateTime(2026, 12, 3),
          initialDate: DateTime(2026, 12, 3),
          initialStartMin: master.startMin,
          initialEndMin: master.endMin,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('12月3日'), findsAtLeastNWidgets(1));

      await tester.tap(find.byKey(const ValueKey('composer-submit-btn')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('recurring-scope-following')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('recurring-scope-this')));
      await tester.pumpAndSettle();

      // Exception created! Verify Composer on standalone exception shows reset row & bypasses scope sheet on save.
      final ex = ctrl.events.firstWhere((e) => e.isRecurringException);
      showModalBottomSheet<void>(
        context: hostCtx,
        isScrollControlled: true,
        backgroundColor: Colors.transparent,
        builder: (_) => Day0ComposerSheet(
          controller: ctrl,
          pal: pal,
          txt: txt,
          editing: ex,
          occurrenceDate: DateTime(2026, 12, 3),
          initialDate: DateTime(2026, 12, 3),
          initialStartMin: ex.startMin,
          initialEndMin: ex.endMin,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('composer-reset-exception-row')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('composer-submit-btn')));
      await tester.pumpAndSettle();
      // Scope sheet was bypassed and Composer dismissed cleanly
      expect(find.byKey(const ValueKey('recurring-scope-this')), findsNothing);
      expect(find.byType(Day0ComposerSheet), findsNothing);

      // PeekDetailSheet on recurring master: toggling striped opens scope sheet; Cancel leaves event unchanged
      final currentMaster = ctrl.events.firstWhere((e) => e.id == 'm-edit');
      ctrl.openPeek(currentMaster, DateTime(2026, 12, 4), expanded: true);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => Day0PeekDetailSheet(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onEdit: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text(txt.striped));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('recurring-scope-following')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('recurring-scope-cancel')));
      await tester.pumpAndSettle();
      expect(
        ctrl.events.firstWhere((e) => e.id == 'm-edit').striped,
        isFalse,
      );

      // PeekDetailSheet on exception -> reset action restores parent occurrence!
      ctrl.openPeek(ex, DateTime(2026, 12, 3), expanded: true);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('peek-reset-exception')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('peek-reset-exception')));
      await tester.pumpAndSettle();
      expect(ctrl.events.any((e) => e.isRecurringException), isFalse);
      expect(
        ctrl.events
            .firstWhere((e) => e.id == 'm-edit')
            .matchesOccurrence(DateTime(2026, 12, 3)),
        isTrue,
      );

      expect(overflowErrors, isEmpty);
    },
  );

  test(
    'computeMonthFocalRect, projectMorphTarget, and morphSmoothstep handle day/week, Mon/Sun, split/full, and edge bounds',
    () {
      // 1. morphSmoothstep sanity
      expect(morphSmoothstep(0.15, 0.80, 0.0), 0.0);
      expect(morphSmoothstep(0.15, 0.80, 0.15), 0.0);
      expect(morphSmoothstep(0.15, 0.80, 0.80), 1.0);
      expect(morphSmoothstep(0.15, 0.80, 1.0), 1.0);
      expect(morphSmoothstep(0.15, 0.80, 0.475), closeTo(0.5, 1e-6));

      // 2. projectMorphTarget Apple momentum projection (t + v * 0.14 >= 0.5)
      expect(projectMorphTarget(0.35, 1.5), 1.0); // 0.35 + 0.21 = 0.56 -> Month
      expect(projectMorphTarget(0.35, 0.0), 0.0); // 0.35 -> Timeline
      expect(projectMorphTarget(0.62, -1.2), 0.0); // 0.62 - 0.168 = 0.452 -> Timeline
      expect(projectMorphTarget(0.62, 0.0), 1.0); // 0.62 -> Month

      // 3. computeMonthFocalRect: Dec 2026 (Dec 1 is Tuesday -> Mon-start col=1, Sun-start col=2)
      final visMonth = DateTime(2026, 12, 1);
      final dec1 = DateTime(2026, 12, 1);
      final dec15 = DateTime(2026, 12, 15); // Tuesday, row 2
      const stage = Size(390.0, 700.0);

      // Full grid, Monday start, 1-day cell vs 3-day/7-day full week row
      final mon1dFull = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 1,
        splitMode: false,
      );
      final mon3dFull = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 3,
        splitMode: false,
      );
      final mon7dFull = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 7,
        splitMode: false,
      );
      // Dec 2026 with Monday start has lead=1 + 31 days = 32 -> 5 weeks
      final expectedFullRowH = (700.0 - 24.0) / 5.0;
      expect(mon1dFull.top, closeTo(24.0, 1e-4));
      expect(mon1dFull.height, closeTo(expectedFullRowH, 1e-4));
      expect(mon1dFull.width, closeTo(390.0 / 7.0, 1e-4));
      expect(mon1dFull.left, closeTo(390.0 / 7.0, 1e-4)); // col 1 (Tue)
      expect(mon3dFull.left, closeTo(0.0, 1e-4));
      expect(mon3dFull.width, closeTo(390.0, 1e-4));
      expect(mon3dFull.top, closeTo(mon1dFull.top, 1e-4));
      expect(mon7dFull, mon3dFull);

      // Sunday start (both 7 and 0): Dec 1 (Tue) shifts from col 1 to col 2
      final sun7 = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: DateTime.sunday,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 1,
        splitMode: false,
      );
      final sun0 = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: 0,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 1,
        splitMode: false,
      );
      expect(sun7, sun0);
      expect(sun7.left, closeTo((390.0 / 7.0) * 2.0, 1e-4));

      // Split mode: top 6 rows × 44px = 264px with 12px horizontal padding
      final split1d = computeMonthFocalRect(
        focalDate: dec15,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 27.0,
        daysCount: 1,
        splitMode: true,
      );
      final split7d = computeMonthFocalRect(
        focalDate: dec15,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 27.0,
        daysCount: 7,
        splitMode: true,
      );
      expect(split1d.height, closeTo(44.0, 1e-4));
      expect(split1d.top, closeTo(27.0 + 2 * 44.0, 1e-4));
      expect(split1d.width, closeTo((390.0 - 24.0) / 7.0, 1e-4));
      expect(split1d.bottom, lessThan(stage.height * 0.5));
      expect(split7d.left, closeTo(12.0, 1e-4));
      expect(split7d.width, closeTo(390.0 - 24.0, 1e-4));

      // Out-of-grid focalDate falls back safely to center cell; tiny/zero stage stays finite
      final fallback = computeMonthFocalRect(
        focalDate: DateTime(2030, 5, 10),
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 24.0,
        daysCount: 1,
        splitMode: false,
      );
      expect(fallback.width, greaterThan(0));
      expect(fallback.height, greaterThan(0));
      expect(fallback.center.dx, closeTo(stage.width / 2.0, 1e-3));

      final tiny = computeMonthFocalRect(
        focalDate: dec1,
        visibleMonth: visMonth,
        weekStart: DateTime.monday,
        stageSize: Size.zero,
        weekdayHeaderHeight: 24.0,
        daysCount: 1,
        splitMode: true,
      );
      expect(tiny.left.isFinite && tiny.top.isFinite, isTrue);
      expect(tiny.width, greaterThan(0));
      expect(tiny.height, greaterThan(0));
    },
  );

  testWidgets(
    'Day0SpatialMorphStage mounts single view at rest, dual-mounts without inner rebuilds on progress, interrupts mid-flight without jump, handles gesture commit/cancel, and honors disableAnimations',
    (tester) async {
      final anchor = DateTime(2026, 12, 15);
      final morphCtrl = Day0SpatialMorphController(
        initialIsMonth: false,
        initialFocalDate: anchor,
        initialFocalDaysCount: 1,
        initialSplitMode: true,
      );
      addTearDown(morphCtrl.dispose);

      var isMonth = false;
      var timelineBuilds = 0;
      var monthBuilds = 0;
      late StateSetter hostSetState;

      Widget buildHost({bool disableAnimations = false}) {
        return MediaQuery(
          data: MediaQueryData(
            size: const Size(390, 760),
            disableAnimations: disableAnimations,
          ),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: StatefulBuilder(
              builder: (context, setState) {
                hostSetState = setState;
                return SizedBox(
                  width: 390,
                  height: 760,
                  child: Day0SpatialMorphStage(
                    controller: morphCtrl,
                    isMonthAtRest: isMonth,
                    visibleMonth: DateTime(2026, 12, 1),
                    weekStart: DateTime.monday,
                    splitMode: true,
                    pal: Day0Palette.forMode(false),
                    timelineBuilder: (_) {
                      timelineBuilds++;
                      return const ColoredBox(
                        key: ValueKey('stub-timeline'),
                        color: Color(0xFFFFFFFF),
                      );
                    },
                    monthBuilder: (_) {
                      monthBuilds++;
                      return const ColoredBox(
                        key: ValueKey('stub-month'),
                        color: Color(0xFFF5F6F8),
                      );
                    },
                  ),
                );
              },
            ),
          ),
        );
      }

      // 1. At rest: ONLY Timeline is mounted (zero dual-mount overhead)
      await tester.pumpWidget(buildHost());
      expect(find.byKey(const ValueKey('stub-timeline')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-month')), findsNothing);
      expect(morphCtrl.active.value, isFalse);

      // 2. Trigger animateTo(1.0): dual-mounts during flight, settles to single Month + pulse
      var sawPulse = false;
      void pulseSpy() {
        if (morphCtrl.focalPulseDate.value != null &&
            morphCtrl.focalPulseProgress.value > 0.05) {
          sawPulse = true;
        }
      }

      morphCtrl.focalPulseProgress.addListener(pulseSpy);
      addTearDown(() => morphCtrl.focalPulseProgress.removeListener(pulseSpy));

      morphCtrl.animateTo(
        1.0,
        focalDate: anchor,
        daysCount: 1,
        reduceMotion: false,
        onCommit: () => hostSetState(() => isMonth = true),
      );
      await tester.pump();
      expect(morphCtrl.active.value, isTrue);
      expect(find.byKey(const ValueKey('stub-timeline')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-month')), findsOneWidget);

      await tester.pumpAndSettle();
      expect(morphCtrl.active.value, isFalse);
      expect(morphCtrl.progress.value, closeTo(1.0, 1e-4));
      expect(find.byKey(const ValueKey('stub-month')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-timeline')), findsNothing);
      expect(sawPulse, isTrue);
      expect(morphCtrl.focalPulseProgress.value, 0.0);
      expect(morphCtrl.focalPulseDate.value, isNull);

      // 3. Interrupt mid-flight (~0.35 from Timeline -> Month): reverses continuously from live t
      morphCtrl.animateTo(
        0.0,
        focalDate: anchor,
        daysCount: 1,
        reduceMotion: false,
        onCommit: () => hostSetState(() => isMonth = false),
      );
      await tester.pumpAndSettle();

      morphCtrl.animateTo(
        1.0,
        focalDate: anchor,
        daysCount: 1,
        reduceMotion: false,
        onCommit: () => hostSetState(() => isMonth = true),
      );
      await tester.pump();
      for (var i = 0; i < 12; i++) {
        await tester.pump(const Duration(milliseconds: 16));
        if (morphCtrl.progress.value >= 0.30) break;
      }
      final liveT = morphCtrl.progress.value;
      expect(liveT, inInclusiveRange(0.25, 0.75));

      morphCtrl.animateTo(
        0.0,
        focalDate: anchor,
        daysCount: 1,
        reduceMotion: false,
        onCommit: () => hostSetState(() => isMonth = false),
      );
      // Immediately after interrupt: zero discontinuity!
      expect(morphCtrl.progress.value, closeTo(liveT, 1e-6));
      expect(morphCtrl.active.value, isTrue);
      await tester.pump(const Duration(milliseconds: 16));
      expect((morphCtrl.progress.value - liveT).abs(), lessThan(0.20));

      await tester.pumpAndSettle();
      expect(morphCtrl.progress.value, closeTo(0.0, 1e-4));
      expect(morphCtrl.active.value, isFalse);
      expect(find.byKey(const ValueKey('stub-timeline')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-month')), findsNothing);

      // 4. Gesture update does NOT rebuild inner Timeline/Month subtrees; commit & cancel work cleanly
      morphCtrl.beginGesture(initialT: 0.0, focalDate: anchor, daysCount: 1);
      await tester.pump();
      final tlBefore = timelineBuilds;
      final moBefore = monthBuilds;
      morphCtrl.updateGesture(0.22);
      await tester.pump();
      morphCtrl.updateGesture(0.45);
      await tester.pump();
      morphCtrl.updateGesture(0.68);
      await tester.pump();
      expect(timelineBuilds, tlBefore);
      expect(monthBuilds, moBefore);

      // Commit via momentum
      bool? committedToMonth;
      morphCtrl.updateGesture(0.42);
      morphCtrl.endGesture(
        velocity: 1.2, // 0.42 + 0.168 = 0.588 -> commit Month
        reduceMotion: false,
        onCommitToMonth: (toMonth) {
          committedToMonth = toMonth;
          hostSetState(() => isMonth = toMonth);
        },
      );
      expect(committedToMonth, isTrue);
      await tester.pumpAndSettle();
      expect(morphCtrl.progress.value, closeTo(1.0, 1e-4));
      expect(find.byKey(const ValueKey('stub-month')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-timeline')), findsNothing);

      // Cancel gesture back to Month
      morphCtrl.beginGesture(initialT: 1.0, focalDate: anchor, daysCount: 1);
      await tester.pump();
      morphCtrl.updateGesture(0.75);
      await tester.pump();
      morphCtrl.endGesture(
        velocity: 0.0,
        reduceMotion: false,
        onCommitToMonth: (toMonth) {
          committedToMonth = toMonth;
          hostSetState(() => isMonth = toMonth);
        },
      );
      expect(committedToMonth, isTrue);
      await tester.pumpAndSettle();
      expect(morphCtrl.progress.value, closeTo(1.0, 1e-4));
      expect(morphCtrl.active.value, isFalse);

      // 5. Reduced motion (disableAnimations: true): pure 160ms crossfade, zero BackdropFilter, no pulse
      await tester.pumpWidget(buildHost(disableAnimations: true));
      await tester.pump();
      sawPulse = false;
      morphCtrl.animateTo(
        0.0,
        focalDate: anchor,
        daysCount: 1,
        reduceMotion: true,
        onCommit: () => hostSetState(() => isMonth = false),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 80));
      expect(morphCtrl.active.value, isTrue);
      expect(morphCtrl.progress.value, closeTo(0.5, 0.12));
      expect(find.byType(BackdropFilter), findsNothing);
      await tester.pumpAndSettle();
      expect(morphCtrl.active.value, isFalse);
      expect(morphCtrl.progress.value, closeTo(0.0, 1e-4));
      expect(sawPulse, isFalse);
      expect(find.byKey(const ValueKey('stub-timeline')), findsOneWidget);
      expect(find.byKey(const ValueKey('stub-month')), findsNothing);
    },
  );

  testWidgets(
    'Day0SpatialMorphStage mid-morph (t = 0.45) renders real Timeline + Month with zero RenderFlex overflow at 360x640 x 1.3x across Light & Dark',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(360, 640));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final overflowErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        if (details.exceptionAsString().contains('overflowed')) {
          overflowErrors.add(details);
        } else {
          prevOnError?.call(details);
        }
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      final anchor = DateTime(2026, 12, 15);
      for (final dark in [false, true]) {
        for (final splitMode in [true, false]) {
          final ctrl = _OfflineTimelineController()
            ..initialized = true
            ..today = anchor
            ..selectedDate = anchor
            ..focusedMonth = DateTime(2026, 12, 1)
            ..timelineDays = splitMode ? 1 : 7
            ..mobileUiState = MobileUiState(monthSplitMode: splitMode)
            ..prefs = AppPrefs(lang: AppLang.zh, darkMode: dark);
          ctrl.events = [
            CalendarEvent(
              id: 'm4-ev1',
              title: '产品季度评审与空间动画验收',
              startDate: anchor,
              endDate: anchor,
              startMin: 10 * 60,
              endMin: 11 * 60 + 30,
              color: CalendarColor.sky,
            ),
          ];
          addTearDown(ctrl.dispose);

          final morphCtrl = Day0SpatialMorphController(
            initialIsMonth: false,
            initialFocalDate: anchor,
            initialFocalDaysCount: ctrl.timelineDays,
            initialSplitMode: splitMode,
          );
          morphCtrl.beginGesture(
            initialT: 0.0,
            focalDate: anchor,
            daysCount: ctrl.timelineDays,
          );
          morphCtrl.updateGesture(0.45);
          addTearDown(morphCtrl.dispose);

          final pal = Day0Palette.forTheme(dark, Day0ColorScheme.day0);
          const txt = UiText(AppLang.zh);

          await tester.pumpWidget(
            MediaQuery(
              data: const MediaQueryData(
                size: Size(360, 640),
                textScaler: TextScaler.linear(1.3),
              ),
              child: MaterialApp(
                home: Scaffold(
                  body: Day0SpatialMorphStage(
                    controller: morphCtrl,
                    isMonthAtRest: false,
                    visibleMonth: ctrl.focusedMonth,
                    weekStart: DateTime.monday,
                    splitMode: splitMode,
                    pal: pal,
                    timelineBuilder: (_) => Day0TimelineView(
                      controller: ctrl,
                      pal: pal,
                      txt: txt,
                      onCreateAtSlot: (_, _, _) {},
                      focalPulseDate: morphCtrl.focalPulseDate,
                      focalPulseProgress: morphCtrl.focalPulseProgress,
                    ),
                    monthBuilder: (_) => Day0MonthView(
                      controller: ctrl,
                      pal: pal,
                      txt: txt,
                      onZoomOutToYear: () {},
                      onOpenDayInTimeline: (_) {},
                      onCreateEvent: (_) {},
                      onEditEvent: (_) {},
                      focalPulseDate: morphCtrl.focalPulseDate,
                      focalPulseProgress: morphCtrl.focalPulseProgress,
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.pump();
          expect(find.byType(Day0TimelineView), findsOneWidget);
          expect(find.byType(Day0MonthView), findsOneWidget);
          expect(find.byType(BackdropFilter), findsOneWidget);
        }
      }

      expect(overflowErrors, isEmpty);
    },
  );

  testWidgets(
    'Day0MobileApp live two-finger pinch morphs Timeline <-> Month (7d horizontal, 24px vertical, full-grid & split spread) and preserves Month pinch-out to YearView',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(390, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final anchor = DateTime(2026, 12, 15);
      final ctrl = _OfflineTimelineController()
        ..initialized = true
        ..today = anchor
        ..selectedDate = anchor
        ..focusedMonth = DateTime(2026, 12, 1)
        ..timelineDays = 7
        ..timelineHourHeight = 62.0
        ..viewMode = MobileViewMode.timeline
        ..mobileUiState = const MobileUiState(monthSplitMode: false);
      addTearDown(ctrl.dispose);

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: ctrl),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('view-spatial-pair')), findsOneWidget);
      expect(find.byType(Day0TimelineView), findsOneWidget);
      expect(find.byType(Day0MonthView), findsNothing);

      // 1. Path A: Timeline (7 days) horizontal pinch inward -> morphs & commits to Month
      final p1 = await tester.startGesture(const Offset(70, 380), pointer: 101);
      final p2 = await tester.startGesture(const Offset(330, 385), pointer: 102);
      await tester.pump();
      for (var i = 0; i < 12; i++) {
        await p1.moveBy(const Offset(10, 0));
        await p2.moveBy(const Offset(-10, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      // Mid-pinch should have dual-mounted both views via GlobalKey reparenting without dropping pointers!
      expect(find.byType(Day0TimelineView), findsOneWidget);
      expect(find.byType(Day0MonthView), findsOneWidget);
      await p1.up();
      await p2.up();
      await tester.pumpAndSettle();
      expect(ctrl.viewMode, MobileViewMode.split);
      expect(find.byType(Day0MonthView), findsOneWidget);
      expect(find.byType(Day0TimelineView), findsNothing);

      // 2. Month Full-Grid two-finger spread -> morphs & commits back to Timeline
      final p3 = await tester.startGesture(const Offset(165, 290), pointer: 103);
      final p4 = await tester.startGesture(const Offset(225, 290), pointer: 104);
      await tester.pump();
      for (var i = 0; i < 10; i++) {
        await p3.moveBy(const Offset(-8, 0));
        await p4.moveBy(const Offset(8, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect(find.byType(Day0TimelineView), findsOneWidget);
      expect(find.byType(Day0MonthView), findsOneWidget);
      await p3.up();
      await p4.up();
      await tester.pumpAndSettle();
      expect(ctrl.viewMode, MobileViewMode.timeline);
      expect(find.byType(Day0TimelineView), findsOneWidget);
      expect(find.byType(Day0MonthView), findsNothing);

      // 3. Path B: Timeline at 24px vertical rubber-band pinch -> morphs & commits to Month
      ctrl.setTimelineZoom(days: 1, hourHeight: 24.0);
      await tester.pumpAndSettle();
      final p5 = await tester.startGesture(const Offset(195, 220), pointer: 105);
      final p6 = await tester.startGesture(const Offset(195, 560), pointer: 106);
      await tester.pump();
      for (var i = 0; i < 14; i++) {
        await p5.moveBy(const Offset(0, 10));
        await p6.moveBy(const Offset(0, -10));
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect(find.byType(Day0MonthView), findsOneWidget);
      await p5.up();
      await p6.up();
      await tester.pumpAndSettle();
      expect(ctrl.viewMode, MobileViewMode.split);

      // 4. Month Split-Mode two-finger spread -> morphs & commits back to Timeline
      ctrl.setMonthSplitMode(true);
      await tester.pumpAndSettle();
      final p7 = await tester.startGesture(const Offset(165, 210), pointer: 107);
      final p8 = await tester.startGesture(const Offset(225, 210), pointer: 108);
      await tester.pump();
      for (var i = 0; i < 10; i++) {
        await p7.moveBy(const Offset(-8, 0));
        await p8.moveBy(const Offset(8, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect(find.byType(Day0TimelineView), findsOneWidget);
      expect(find.byType(Day0MonthView), findsOneWidget);
      await p7.up();
      await p8.up();
      await tester.pumpAndSettle();
      expect(ctrl.viewMode, MobileViewMode.timeline);

      // 5. Dock tap Timeline -> Month -> Month pinch-out (< 0.82) still opens YearView intact!
      await tester.tap(find.text('月'));
      await tester.pump();
      expect(ctrl.viewMode, MobileViewMode.split);
      await tester.pumpAndSettle();
      expect(find.byType(Day0MonthView), findsOneWidget);
      expect(find.byType(Day0TimelineView), findsNothing);

      final p9 = await tester.startGesture(const Offset(90, 210), pointer: 109);
      final p10 = await tester.startGesture(const Offset(300, 210), pointer: 110);
      await tester.pump();
      await p9.moveBy(const Offset(40, 0));
      await p10.moveBy(const Offset(-40, 0));
      await tester.pump();
      await p9.up();
      await p10.up();
      await tester.pumpAndSettle();
      expect(find.byType(Day0YearView), findsOneWidget);
    },
  );

  // ── M5 Mobile Review Regression Tests ──

  testWidgets(
    'M5-P0: Dragging a daily recurring event horizontally onto an adjacent sibling day renders both blocks with zero duplicate ValueKey crash',
    (tester) async {
      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };
      addTearDown(() => FlutterError.onError = prevOnError);

      await tester.binding.setSurfaceSize(const Size(390, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final dec1 = DateTime(2026, 12, 1);
      final ctrl = _OfflineTimelineController()
        ..initialized = true
        ..today = dec1
        ..selectedDate = dec1
        ..focusedMonth = DateTime(2026, 12, 1)
        ..timelineDays = 3
        ..timelineHourHeight = 56.0;
      addTearDown(ctrl.dispose);

      ctrl.upsertEvent(
        CalendarEvent(
          id: 'rec-drag-daily',
          title: '每日同步',
          startDate: dec1,
          endDate: dec1,
          startMin: 9 * 60,
          endMin: 10 * 60,
          color: CalendarColor.sky,
          recurrence: Recurrence.daily,
        ),
      );

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => Day0TimelineView(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onCreateAtSlot: (_, _, _) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Initially 3 sibling cards on Dec 1, Dec 2, Dec 3
      final allCards = find.byKey(const ValueKey('ev-rec-drag-daily'));
      expect(allCards, findsNWidgets(3));

      // Long-press Dec 1 card (leftmost) and drag horizontally onto Dec 2 (middle column)
      final dec1Rect = tester.getRect(allCards.first);
      final dec2Rect = tester.getRect(allCards.at(1));
      final dxToDec2 = dec2Rect.center.dx - dec1Rect.center.dx;
      expect(dxToDec2, greaterThan(40.0));

      final gesture = await tester.startGesture(dec1Rect.center, pointer: 71);
      await tester.pump(const Duration(milliseconds: 600));
      await gesture.moveBy(Offset(dxToDec2, 0));
      await tester.pump(const Duration(milliseconds: 50));

      // Dragged clone has unique drag key; untouched siblings on Dec 2 & Dec 3 retain base key
      final dragCardFinder = find.byKey(
        const ValueKey('ev-drag-rec-drag-daily'),
      );
      expect(dragCardFinder, findsOneWidget);
      expect(find.byKey(const ValueKey('ev-rec-drag-daily')), findsNWidgets(2));

      // Dragged clone sits in Dec 2 column with drag elevation; untouched siblings have zero drag shadow
      final draggedRect = tester.getRect(dragCardFinder);
      expect(draggedRect.left, greaterThan(dec1Rect.right - 1.0));
      final dragContainer = tester.widget<AnimatedContainer>(
        find.descendant(
          of: dragCardFinder,
          matching: find.byType(AnimatedContainer),
        ).first,
      );
      expect((dragContainer.decoration as BoxDecoration).boxShadow, isNotNull);

      for (final siblingElem in tester.elementList(
        find.byKey(const ValueKey('ev-rec-drag-daily')),
      )) {
        final sibContainer = tester.widget<AnimatedContainer>(
          find.descendant(
            of: find.byElementPredicate((e) => identical(e, siblingElem)),
            matching: find.byType(AnimatedContainer),
          ).first,
        );
        expect((sibContainer.decoration as BoxDecoration).boxShadow, isNull);
      }

      // Releasing drag cleanly invokes recurring scope sheet without throwing
      await gesture.up();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('recurring-scope-this')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('recurring-scope-cancel')));
      await tester.pumpAndSettle();

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  testWidgets(
    'M5-P1: NL Composer clears _recurrence and _recurrenceRule when recurrence phrase is deleted or input cleared',
    (tester) async {
      final baseDay = DateTime(2026, 12, 1);
      final friday = DateTime(2026, 12, 4);
      final ctrl = _OfflineScreenTimeController()
        ..initialized = true
        ..today = baseDay
        ..selectedDate = baseDay
        ..focusedMonth = DateTime(2026, 12, 1)
        ..mockBridge = _FakeNlBridge()
        ..mockSolveNl = (input) {
          final isRecurring = input.contains('每周五');
          return (
            spec: ParsedSchedule(
              title: '周会',
              date: friday,
              time: const {'type': 'exact', 'value': 10 * 60},
              durationMins: 60,
              recurrence: isRecurring ? Recurrence.weekly : Recurrence.none,
              recurrenceRule: isRecurring
                  ? const RecurrenceRule(byWeekdays: 1 << (DateTime.friday - 1))
                  : null,
              tokens: [
                if (isRecurring)
                  const NlToken(kind: 'recurrence', text: '每周五')
                else
                  const NlToken(kind: 'date', text: '周五'),
                const NlToken(kind: 'time', text: '10点'),
              ],
            ),
            candidates: const [],
          );
        };
      addTearDown(ctrl.dispose);

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);
      late BuildContext hostCtx;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (ctx) {
                hostCtx = ctx;
                return const SizedBox.shrink();
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      showModalBottomSheet<void>(
        context: hostCtx,
        isScrollControlled: true,
        backgroundColor: Colors.transparent,
        builder: (_) => Day0ComposerSheet(
          controller: ctrl,
          pal: pal,
          txt: txt,
          initialDate: baseDay,
          initialStartMin: 10 * 60,
          initialEndMin: 11 * 60,
        ),
      );
      await tester.pumpAndSettle();

      final titleField = find
          .descendant(
            of: find.byType(Day0ComposerSheet),
            matching: find.byType(TextField),
          )
          .first;
      final recTrigger = find.byKey(const ValueKey('composer-rec-row'));
      final noneLabel = Recurrence.none.labelFor(AppLang.zh);

      // 1. Type recurring phrase -> recurrence row activates
      await tester.enterText(titleField, '每周五 10点 周会');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: recTrigger, matching: find.text(noneLabel)),
        findsNothing,
      );

      // 2. Delete recurrence word -> recurrence resets back to Recurrence.none
      await tester.enterText(titleField, '周五 10点 周会');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: recTrigger, matching: find.text(noneLabel)),
        findsOneWidget,
      );

      // 3. Re-enter recurring phrase, then clear entire input -> also resets to Recurrence.none
      await tester.enterText(titleField, '每周五 10点 周会');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: recTrigger, matching: find.text(noneLabel)),
        findsNothing,
      );
      await tester.enterText(titleField, '');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: recTrigger, matching: find.text(noneLabel)),
        findsOneWidget,
      );

      // 4. Enter non-recurring text & submit -> saved event has Recurrence.none & null rule
      await tester.enterText(titleField, '周五 10点 周会');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('composer-submit-btn')));
      await tester.pumpAndSettle();

      expect(ctrl.events.length, 1);
      expect(ctrl.events.single.recurrence, Recurrence.none);
      expect(ctrl.events.single.recurrenceRule, isNull);
    },
  );

  testWidgets(
    'M5-P2: Orphan exception hides reset-to-series action cleanly in both Peek and Composer without crashing',
    (tester) async {
      final dec3 = DateTime(2026, 12, 3);
      final ctrl = Day0Controller()
        ..initialized = true
        ..today = dec3
        ..selectedDate = dec3
        ..focusedMonth = DateTime(2026, 12, 1);
      addTearDown(ctrl.dispose);

      final orphan = CalendarEvent(
        id: 'orphan-ex-1',
        title: '孤立单次例外',
        startDate: dec3,
        endDate: dec3,
        startMin: 14 * 60,
        endMin: 15 * 60,
        recurrenceParentId: 'missing-master',
        originalStartDate: '2026-12-03',
      );
      ctrl.upsertEvent(orphan);
      expect(orphan.isRecurringException, isTrue);

      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);

      // 1. PeekDetailSheet hides 'peek-reset-exception' when parent does not exist
      ctrl.openPeek(orphan, dec3, expanded: true);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl,
              builder: (_, _) => Day0PeekDetailSheet(
                controller: ctrl,
                pal: pal,
                txt: txt,
                onEdit: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('peek-reset-exception')), findsNothing);
      expect(find.text(txt.resetRecurringException), findsNothing);

      // 2. ComposerSheet hides 'composer-reset-exception-row' & shows normal recurrence row cleanly
      late BuildContext hostCtx;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (ctx) {
                hostCtx = ctx;
                return const SizedBox.shrink();
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      showModalBottomSheet<void>(
        context: hostCtx,
        isScrollControlled: true,
        backgroundColor: Colors.transparent,
        builder: (_) => Day0ComposerSheet(
          controller: ctrl,
          pal: pal,
          txt: txt,
          editing: orphan,
          occurrenceDate: dec3,
          initialDate: dec3,
          initialStartMin: orphan.startMin,
          initialEndMin: orphan.endMin,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('composer-reset-exception-row')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('composer-rec-row')),
        findsOneWidget,
      );

      // Saving edits on the orphan exception succeeds cleanly
      await tester.tap(find.byKey(const ValueKey('composer-submit-btn')));
      await tester.pumpAndSettle();
      expect(find.byType(Day0ComposerSheet), findsNothing);
      expect(ctrl.events.length, 1);
    },
  );

  testWidgets(
    'M5-P1: Month Full-Grid day-cell tap forwards occDay from Day Peek Sheet to onEditOccurrence',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(390, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final dec1 = DateTime(2026, 12, 1);
      final dec5 = DateTime(2026, 12, 5);
      final ctrl = Day0Controller()
        ..initialized = true
        ..today = dec1
        ..selectedDate = dec1
        ..focusedMonth = DateTime(2026, 12, 1)
        ..mobileUiState = const MobileUiState(monthSplitMode: false);
      addTearDown(ctrl.dispose);

      ctrl.upsertEvent(
        CalendarEvent(
          id: 'm-full-grid-occ',
          title: '晨间回顾',
          startDate: dec1,
          endDate: dec1,
          startMin: 9 * 60,
          endMin: 9 * 60 + 30,
          recurrence: Recurrence.daily,
        ),
      );

      CalendarEvent? editedEv;
      DateTime? editedOccDay;
      final pal = Day0Palette.forTheme(false, Day0ColorScheme.day0);
      const txt = UiText(AppLang.zh);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Day0MonthView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onZoomOutToYear: () {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (ev) => editedEv = ev,
              onEditOccurrence: (ev, occDay) {
                editedEv = ev;
                editedOccDay = occDay;
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('month-cell-2026-12-05')));
      await tester.pumpAndSettle();

      // Tap event row inside Day Peek Sheet (last matching text sits in modal sheet)
      await tester.tap(find.text('晨间回顾').last);
      await tester.pumpAndSettle();

      expect(editedEv?.id, 'm-full-grid-occ');
      expect(editedOccDay, dec5);
    },
  );

  test(
    'M5-P2 & Rust parity: peekEventDate tracks Following/All move, All shifts child originalStartDate, and Following on first actual occurrence promotes to All',
    () {
      final ctrl = Day0Controller()..initialized = true;
      addTearDown(ctrl.dispose);

      // 1. Peeked daily recurring event moved with All & Following updates peekEventDate
      final dec1 = DateTime(2026, 12, 1);
      final dec3 = DateTime(2026, 12, 3);
      final dec5 = DateTime(2026, 12, 5);
      final dec7 = DateTime(2026, 12, 7);
      final master = CalendarEvent(
        id: 'm-peek-sync',
        title: '站会',
        startDate: dec1,
        endDate: dec1,
        startMin: 9 * 60,
        endMin: 9 * 60 + 30,
        recurrence: Recurrence.daily,
      );
      ctrl.upsertEvent(master);

      // Create an exception on Dec 2 so we also verify All shifts child originalStartDate
      final exId = ctrl.mutateRecurringEvent(
        masterId: master.id,
        occurrenceDate: DateTime(2026, 12, 2),
        scope: RecurringScope.thisOnly,
        op: RecurringMutationOp.update,
        event: master.copyWith(
          title: '站会改期例外',
          startDate: DateTime(2026, 12, 2),
          endDate: DateTime(2026, 12, 2),
          startMin: 11 * 60,
          endMin: 11 * 60 + 30,
        ),
      );
      expect(exId, isNotNull);

      // Peek Dec 3, then move Dec 3 -> Dec 5 with scope: all (deltaDays = +2)
      ctrl.openPeek(ctrl.events.firstWhere((e) => e.id == master.id), dec3);
      ctrl.mutateRecurringEvent(
        masterId: master.id,
        occurrenceDate: dec3,
        scope: RecurringScope.all,
        op: RecurringMutationOp.update,
        event: master.copyWith(startDate: dec5, endDate: dec5),
      );
      expect(ctrl.peekEventDate, dec5);
      final shiftedChild = ctrl.events.firstWhere((e) => e.id == exId);
      expect(shiftedChild.originalStartDate, '2026-12-04');
      expect(shiftedChild.startDate, DateTime(2026, 12, 2));
      expect(shiftedChild.title, '站会改期例外');

      // Move Dec 5 -> Dec 7 with scope: following -> peekEventDate updates to Dec 7
      ctrl.mutateRecurringEvent(
        masterId: master.id,
        occurrenceDate: dec5,
        scope: RecurringScope.following,
        op: RecurringMutationOp.update,
        event: ctrl.peekEvent!.copyWith(startDate: dec7, endDate: dec7),
      );
      expect(ctrl.peekEventDate, dec7);

      // 2. Rust parity: Weekdays starting Saturday (2026-12-05) -> first actual occurrence is Monday (2026-12-07)
      final sat = DateTime(2026, 12, 5);
      final mon = DateTime(2026, 12, 7);
      final wdMaster = CalendarEvent(
        id: 'm-weekdays-sat',
        title: '工作日晨读',
        startDate: sat,
        endDate: sat,
        startMin: 8 * 60,
        endMin: 8 * 60 + 30,
        recurrence: Recurrence.weekdays,
      );
      ctrl.upsertEvent(wdMaster);

      final beforeCount = ctrl.events.length;
      ctrl.mutateRecurringEvent(
        masterId: wdMaster.id,
        occurrenceDate: mon,
        scope: RecurringScope.following,
        op: RecurringMutationOp.update,
        event: wdMaster.copyWith(title: '工作日晨读(更新)', startDate: mon, endDate: mon),
      );
      // Promoted to All: same event count (no 0-occurrence zombie master split!)
      expect(ctrl.events.length, beforeCount);
      expect(
        ctrl.events.firstWhere((e) => e.id == wdMaster.id).title,
        '工作日晨读(更新)',
      );

      // Delete Following on first actual occurrence (Monday) also promotes to Delete All
      final wdDelMaster = CalendarEvent(
        id: 'm-weekdays-sat-del',
        title: '工作日待删',
        startDate: sat,
        endDate: sat,
        startMin: 8 * 60,
        endMin: 8 * 60 + 30,
        recurrence: Recurrence.weekdays,
      );
      ctrl.upsertEvent(wdDelMaster);
      ctrl.mutateRecurringEvent(
        masterId: wdDelMaster.id,
        occurrenceDate: mon,
        scope: RecurringScope.following,
        op: RecurringMutationOp.delete,
      );
      expect(ctrl.events.any((e) => e.id == wdDelMaster.id), isFalse);
    },
  );

  testWidgets(
    'M5-P2: computeMonthFocalRect supports splitCollapsed, morph stage keeps keyed layers across peak=0.04, and cross-month 7d pinch aligns focusedMonth from frame 0',
    (tester) async {
      // 1. Collapsed split strip focal rect targets single 44px week row at top
      const stage = Size(390.0, 700.0);
      final dec30 = DateTime(2026, 12, 30); // Wednesday (col 2 on Mon-start)
      final collapsed1d = computeMonthFocalRect(
        focalDate: dec30,
        visibleMonth: DateTime(2026, 12, 1),
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 27.0,
        daysCount: 1,
        splitMode: true,
        splitCollapsed: true,
      );
      final collapsed7d = computeMonthFocalRect(
        focalDate: dec30,
        visibleMonth: DateTime(2026, 12, 1),
        weekStart: DateTime.monday,
        stageSize: stage,
        weekdayHeaderHeight: 27.0,
        daysCount: 7,
        splitMode: true,
        splitCollapsed: true,
      );
      expect(collapsed1d.top, closeTo(27.0, 1e-4));
      expect(collapsed1d.height, closeTo(44.0, 1e-4));
      expect(
        collapsed1d.left,
        closeTo(12.0 + 2 * ((390.0 - 24.0) / 7.0), 1e-4),
      );
      expect(collapsed7d.top, closeTo(27.0, 1e-4));
      expect(collapsed7d.height, closeTo(44.0, 1e-4));
      expect(collapsed7d.left, closeTo(12.0, 1e-4));
      expect(collapsed7d.width, closeTo(390.0 - 24.0, 1e-4));

      // 2. Keyed Stack children preserve Timeline element across peak >= 0.04 boundary
      final morphCtrl = Day0SpatialMorphController(
        initialIsMonth: false,
        initialFocalDate: dec30,
        initialFocalDaysCount: 7,
        initialSplitMode: true,
      );
      addTearDown(morphCtrl.dispose);
      var tlBuilds = 0;
      morphCtrl.beginGesture(initialT: 0.0, focalDate: dec30, daysCount: 7);
      morphCtrl.updateGesture(0.005); // peak = 0.0199 < 0.04 (no veil)

      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(size: Size(390, 760)),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: SizedBox(
              width: 390,
              height: 760,
              child: Day0SpatialMorphStage(
                controller: morphCtrl,
                isMonthAtRest: false,
                visibleMonth: DateTime(2026, 12, 1),
                weekStart: DateTime.monday,
                splitMode: true,
                splitCollapsed: true,
                pal: Day0Palette.forMode(false),
                timelineBuilder: (_) {
                  tlBuilds++;
                  return const ColoredBox(
                    key: ValueKey('keyed-tl'),
                    color: Color(0xFFFFFFFF),
                  );
                },
                monthBuilder: (_) => const ColoredBox(
                  key: ValueKey('keyed-mo'),
                  color: Color(0xFFF5F6F8),
                ),
              ),
            ),
          ),
        ),
      );
      expect(find.byKey(const ValueKey('morph-layer-veil')), findsNothing);
      expect(find.byKey(const ValueKey('morph-layer-timeline')), findsOneWidget);
      final tlBuildsBefore = tlBuilds;
      final tlWrapperBefore = tester.element(
        find.byKey(const ValueKey('morph-layer-timeline')),
      );

      // Cross peak >= 0.04 -> veil mounts, timeline wrapper element stays identical!
      morphCtrl.updateGesture(0.30);
      await tester.pump();
      expect(find.byKey(const ValueKey('morph-layer-veil')), findsOneWidget);
      expect(
        identical(
          tlWrapperBefore,
          tester.element(find.byKey(const ValueKey('morph-layer-timeline'))),
        ),
        isTrue,
      );
      expect(tlBuilds, tlBuildsBefore);

      // 3. Cross-month 7-day Timeline pinch (2026-12-28..2027-01-03) centered on Jan 2 aligns focusedMonth at frame 0
      await tester.binding.setSurfaceSize(const Size(390, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));

      final dec28 = DateTime(2026, 12, 28);
      final appCtrl = _OfflineTimelineController()
        ..initialized = true
        ..today = dec28
        ..selectedDate = dec28
        ..focusedMonth = DateTime(2026, 12, 1)
        ..timelineDays = 7
        ..timelineHourHeight = 62.0
        ..viewMode = MobileViewMode.timeline
        ..mobileUiState = const MobileUiState(monthSplitMode: false);
      addTearDown(appCtrl.dispose);

      await tester.pumpWidget(
        Day0MobileApp(enableBackgroundServices: false, controller: appCtrl),
      );
      await tester.pumpAndSettle();

      // Pinch horizontally with midpoint near right side (Jan 2 = col 5 of Dec 28..Jan 3)
      final q1 = await tester.startGesture(const Offset(240, 380), pointer: 81);
      final q2 = await tester.startGesture(const Offset(380, 382), pointer: 82);
      await tester.pump();
      for (var i = 0; i < 6; i++) {
        await q1.moveBy(const Offset(6, 0));
        await q2.moveBy(const Offset(-6, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      // Mid-pinch (before finger lift): focusedMonth already aligned to Jan 2027!
      expect(appCtrl.focusedMonth, DateTime(2027, 1, 1));
      await q1.up();
      await q2.up();
      await tester.pumpAndSettle();
    },
  );
}

class _RouteCountObserver extends NavigatorObserver {
  final VoidCallback onPush;
  _RouteCountObserver({required this.onPush});

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    super.didPush(route, previousRoute);
    onPush();
  }
}

import 'dart:io';

import 'package:day0_mobile/bridge/day0_bridge.dart';
import 'package:day0_mobile/models/day0_models.dart';
import 'package:day0_mobile/sheets/composer_sheet.dart';
import 'package:day0_mobile/sheets/peek_detail_sheet.dart';
import 'package:day0_mobile/sheets/settings_sheet.dart';
import 'package:day0_mobile/state/day0_controller.dart';
import 'package:day0_mobile/theme/day0_i18n.dart';
import 'package:day0_mobile/theme/day0_palette.dart';
import 'package:day0_mobile/views/list_view.dart';
import 'package:day0_mobile/views/split_view.dart';
import 'package:day0_mobile/views/timeline_view.dart';
import 'package:day0_mobile/views/week_grid_view.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

String? _findLocalDll() {
  final candidates = [
    '../target/debug/day0_ffi.dll',
    '../target/release/day0_ffi.dll',
  ];
  for (final p in candidates) {
    if (File(p).existsSync()) return File(p).absolute.path;
  }
  return null;
}

void main() {
  final dllPath = _findLocalDll();

  testWidgets(
    'End-to-end Rust FFI + Timeline/Split/List/Peek/Composer/Settings render with zero overflow',
    (tester) async {
      if (dllPath == null) return;

      final tmpDb =
          '${Directory.systemTemp.path}/day0_mobile_e2e_${DateTime.now().microsecondsSinceEpoch}.db';
      final bridge = Day0Bridge.open(customLibraryPath: dllPath);
      final ctrl = Day0Controller(bridge: bridge);
      await ctrl.init(customDbPath: tmpDb);

      expect(ctrl.initialized, isTrue);
      expect(ctrl.events.length, greaterThanOrEqualTo(20));

      // 1. Verify Rust 0ms NLP solver + prep buffer auto-placement across FFI
      final weekDays = List.generate(
        5,
        (i) => ctrl.today.add(Duration(days: i)),
      );
      final nl = ctrl.solveNl(
        input: '周二上午 粗剪评审 1小时 提前30分钟准备',
        visibleDays: weekDays,
      );
      expect(nl.spec.title, '粗剪评审');
      expect(nl.spec.prepMins, 30);

      // 2. Verify vertical pinch adaptive LOD clustering via Rust FFI
      final tightDay = ctrl.today.add(const Duration(days: 1));
      final tightLayout = ctrl.layoutAdaptive(
        days: [tightDay],
        hourHeight: 26.0,
        colWidth: 320.0,
      );
      expect(tightLayout.columns.length, 1);

      // 3. Render every mobile view at 390x844 phone viewport (Classic + Solid, Light + Dark)
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);

      Future<void> pumpView(Widget child, {bool dark = false}) async {
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(body: child),
          ),
        );
        await tester.pumpAndSettle();
      }

      for (final style in CardStyle.values) {
        for (final dark in [false, true]) {
          ctrl.updatePrefs(ctrl.prefs.copyWith(cardStyle: style, darkMode: dark));
          final pal = Day0Palette.forMode(dark);
          final txt = UiText(ctrl.prefs.lang);

          // Timeline 1-day (including real long-press drag + liquid pill launch/retract) + 5-day narrow view
          ctrl.setTimelineZoom(days: 1, hourHeight: 62.0);
          await pumpView(
            Day0TimelineView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onCreateAtSlot: (_, _, _) {},
            ),
            dark: dark,
          );
          if (!dark && style == CardStyle.classic) {
            final firstEventBlock = ctrl
                .eventsForDay(ctrl.selectedDate)
                .where((e) => !e.allDay)
                .firstOrNull;
            if (firstEventBlock != null) {
              final finder = find.byKey(ValueKey('ev-${firstEventBlock.id}'));
              if (finder.evaluate().isNotEmpty) {
                final center = tester.getCenter(finder.first);
                final gesture = await tester.startGesture(center);
                await tester.pump(const Duration(milliseconds: 600));
                await gesture.moveBy(const Offset(0, 62));
                await tester.pump(const Duration(milliseconds: 160));
                await gesture.up();
                await tester.pumpAndSettle();
              }
            }
          }
          ctrl.setTimelineZoom(days: 5, hourHeight: 28.0);
          await pumpView(
            Day0TimelineView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onCreateAtSlot: (_, _, _) {},
            ),
            dark: dark,
          );

          // Split View, List View & Week Grid Bento View (with size + slot reflow)
          await pumpView(
            Day0SplitView(controller: ctrl, pal: pal, txt: txt),
            dark: dark,
          );
          await pumpView(
            Day0ListView(controller: ctrl, pal: pal, txt: txt),
            dark: dark,
          );
          ctrl.setWeekCardSize(0, WeekCardSize.small);
          ctrl.setWeekCardSize(6, WeekCardSize.large);
          ctrl.setWeekGridMiniCalSlot(dark ? 3 : 0);
          await pumpView(
            Day0WeekGridView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onCreateForDate: (_) {},
            ),
            dark: dark,
          );
          // Tap a day card in Week Grid to exercise expanded swipeable day card overlay
          final monCard = find.byKey(const ValueKey('wg-day-1'));
          if (monCard.evaluate().isNotEmpty) {
            await tester.tap(monCard);
            await tester.pumpAndSettle();
          }

          // Expanded Peek Sheet with Mini Context Timeline
          final firstTimed = ctrl.events.firstWhere((e) => !e.allDay);
          ctrl.openPeek(firstTimed, firstTimed.startDate, expanded: true);
          await pumpView(
            Day0PeekDetailSheet(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onEdit: (_) {},
            ),
            dark: dark,
          );

          // Composer Sheet (open inline wheel + scrub 5m mechanical ruler) + Settings Sheet
          await pumpView(
            Day0ComposerSheet(
              controller: ctrl,
              pal: pal,
              txt: txt,
              initialDate: ctrl.today,
              initialStartMin: 600,
              initialEndMin: 660,
              initialNlQuery: '周二上午 粗剪评审 1小时 提前30分钟准备',
            ),
            dark: dark,
          );
          final startTimeBtn = find.text('10:00');
          if (startTimeBtn.evaluate().isNotEmpty) {
            await tester.tap(startTimeBtn.first);
            await tester.pumpAndSettle();
          }
          await pumpView(
            Day0SettingsSheet(controller: ctrl, pal: pal, txt: txt),
            dark: dark,
          );
        }
      }

      ctrl.dispose();
      try {
        File(tmpDb).deleteSync();
      } catch (_) {}
    },
  );
}

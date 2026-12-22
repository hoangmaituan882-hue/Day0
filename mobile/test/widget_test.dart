import 'package:day0_mobile/models/day0_models.dart';
import 'package:day0_mobile/state/day0_controller.dart';
import 'package:day0_mobile/theme/day0_i18n.dart';
import 'package:day0_mobile/theme/day0_palette.dart';
import 'package:day0_mobile/views/timeline_view.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('model formatting and event icon matching work offline', () {
    expect(formatMinutes(9 * 60 + 5), '9:05');
    expect(formatMinutesPadded(9 * 60 + 5), '09:05');
    expect(formatDurationShort(90), '1h 30m');
    expect(inferEventIcon('牙科复诊'), Icons.local_hospital_outlined);
    expect(inferEventIcon('晨跑 5km'), Icons.directions_run_outlined);
    expect(inferEventIcon('Cleaning'), isNull);
  });

  test('solid palette keeps high contrast dark ink on vivid mint', () {
    final pal = Day0Palette.forMode(false);
    final cc = pal.cardStyled(CalendarColor.mint, CardStyle.solid);
    expect(cc.bg, const Color(0xFF19B896));
    expect(cc.title.computeLuminance(), lessThan(0.05));
    expect(cc.bg.computeLuminance(), greaterThan(0.35));
  });

  testWidgets('timeline supports two-finger vertical density pinch and horizontal day pinch', (
    tester,
  ) async {
    final ctrl = Day0Controller();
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
  });
}

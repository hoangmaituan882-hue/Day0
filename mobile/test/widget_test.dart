import 'package:day0_mobile/models/day0_models.dart';
import 'package:day0_mobile/theme/day0_palette.dart';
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
}

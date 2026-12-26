import 'dart:convert';
import 'dart:io';

import 'package:day0_mobile/bridge/day0_bridge.dart';
import 'package:day0_mobile/models/day0_models.dart';
import 'package:day0_mobile/services/sync_service.dart';
import 'package:day0_mobile/services/updater_service.dart';
import 'package:day0_mobile/services/weather_service.dart';
import 'package:day0_mobile/sheets/composer_sheet.dart';
import 'package:day0_mobile/sheets/day_marker_popover.dart';
import 'package:day0_mobile/sheets/peek_detail_sheet.dart';
import 'package:day0_mobile/sheets/search_sheet.dart';
import 'package:day0_mobile/sheets/settings_sheet.dart';
import 'package:day0_mobile/sheets/todo_sheet.dart';
import 'package:day0_mobile/sheets/update_sheet.dart';
import 'package:day0_mobile/sheets/view_options_sheet.dart';
import 'package:day0_mobile/state/day0_controller.dart';
import 'package:day0_mobile/theme/day0_i18n.dart';
import 'package:day0_mobile/theme/day0_palette.dart';
import 'package:day0_mobile/views/list_view.dart';
import 'package:day0_mobile/views/month_view.dart';
import 'package:day0_mobile/views/timeline_view.dart';
import 'package:day0_mobile/views/week_grid_view.dart';
import 'package:day0_mobile/views/year_view.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

String _resolveLocalFfiLib() {
  final envOverride = Platform.environment['DAY0_FFI_LIB'];
  if (envOverride != null && envOverride.trim().isNotEmpty) {
    final f = File(envOverride.trim());
    if (!f.existsSync()) {
      fail('DAY0_FFI_LIB points to missing file: ${f.path}');
    }
    return f.absolute.path;
  }
  final fileName = Platform.isWindows
      ? 'day0_ffi.dll'
      : (Platform.isMacOS ? 'libday0_ffi.dylib' : 'libday0_ffi.so');
  final candidates = [
    '../target/debug/$fileName',
    '../target/release/$fileName',
  ];
  for (final p in candidates) {
    if (File(p).existsSync()) return File(p).absolute.path;
  }
  fail(
    'day0_ffi shared library not found. Run `cargo build -p day0-ffi` or set DAY0_FFI_LIB before running flutter test.',
  );
}

String _resolveLocalServerBin() {
  final envOverride = Platform.environment['DAY0_SERVER_BIN'];
  if (envOverride != null && envOverride.trim().isNotEmpty) {
    final f = File(envOverride.trim());
    if (!f.existsSync()) {
      fail('DAY0_SERVER_BIN points to missing file: ${f.path}');
    }
    return f.absolute.path;
  }
  final binName = Platform.isWindows ? 'day0-server.exe' : 'day0-server';
  final candidates = [
    '../target/debug/$binName',
    '../target/release/$binName',
  ];
  for (final p in candidates) {
    if (File(p).existsSync()) return File(p).absolute.path;
  }
  fail(
    'day0-server binary not found. Run `cargo build -p day0-server` or set DAY0_SERVER_BIN before running flutter test.',
  );
}

Future<void> _deleteTempDirReliably(Directory dir) async {
  if (!dir.existsSync()) return;
  for (var attempt = 0; attempt < 8; attempt++) {
    try {
      dir.deleteSync(recursive: true);
      return;
    } catch (_) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
  }
}

void _clearAllStoreData(Day0Controller ctrl) {
  final evIds = ctrl.events.map((e) => e.id).toList();
  if (evIds.isNotEmpty) {
    ctrl.applyEventBatch(deleteIds: evIds);
  }
  final todoIds = ctrl.todos.map((t) => t.id).toList();
  for (final id in todoIds) {
    ctrl.deleteTodo(id, deleteLinkedEvent: true, recordUndo: false);
  }
}

double _measureP95Ms(void Function() fn, {int warmup = 3, int runs = 20}) {
  for (var i = 0; i < warmup; i++) {
    fn();
  }
  final samples = <double>[];
  final sw = Stopwatch();
  for (var i = 0; i < runs; i++) {
    sw
      ..reset()
      ..start();
    fn();
    sw.stop();
    samples.add(sw.elapsedMicroseconds / 1000.0);
  }
  samples.sort();
  final p95Idx = ((runs * 0.95).ceil() - 1).clamp(0, runs - 1);
  return samples[p95Idx];
}

Future<void> _waitForServerHealth(
  String baseUrl, {
  required List<String> serverLogs,
  Duration timeout = const Duration(seconds: 5),
}) async {
  final deadline = DateTime.now().add(timeout);
  final uri = Uri.parse('$baseUrl/api/health');
  Object? lastErr;
  while (DateTime.now().isBefore(deadline)) {
    final client = HttpClient()
      ..connectionTimeout = const Duration(milliseconds: 500);
    try {
      final req = await client.getUrl(uri);
      req.headers.set(HttpHeaders.connectionHeader, 'close');
      final resp = await req.close().timeout(const Duration(seconds: 1));
      await resp.drain<void>();
      if (resp.statusCode == 200) {
        return;
      }
      lastErr = 'HTTP ${resp.statusCode}';
    } catch (e) {
      lastErr = e;
    } finally {
      client.close(force: true);
    }
    await Future<void>.delayed(const Duration(milliseconds: 60));
  }
  fail(
    'day0-server did not become healthy at $uri within ${timeout.inSeconds}s '
    '(last error: $lastErr). Logs:\n${serverLogs.join('\n')}',
  );
}

Map<String, DailyWeather> _mockSevenDayWeather(DateTime today) {
  const kinds = [
    WeatherKind.sunny,
    WeatherKind.partlyCloudy,
    WeatherKind.cloudy,
    WeatherKind.rain,
    WeatherKind.storm,
    WeatherKind.snow,
    WeatherKind.wind,
  ];
  final out = <String, DailyWeather>{};
  for (var i = 0; i < 7; i++) {
    final d = DateTime(today.year, today.month, today.day + i);
    out[formatIsoDate(d)] = DailyWeather(
      date: d,
      code: i,
      kind: kinds[i % kinds.length],
      tempHigh: 22 - i,
      tempLow: 11 - i,
    );
  }
  return out;
}

/// Pure-Dart FIPS 180-4 SHA-256 (zero external deps, exact parity with `day0_core::backup::sha256_hex`).
String _sha256Hex(List<int> data) {
  const k = <int>[
    0x428a2f98,
    0x71374491,
    0xb5c0fbcf,
    0xe9b5dba5,
    0x3956c25b,
    0x59f111f1,
    0x923f82a4,
    0xab1c5ed5,
    0xd807aa98,
    0x12835b01,
    0x243185be,
    0x550c7dc3,
    0x72be5d74,
    0x80deb1fe,
    0x9bdc06a7,
    0xc19bf174,
    0xe49b69c1,
    0xefbe4786,
    0x0fc19dc6,
    0x240ca1cc,
    0x2de92c6f,
    0x4a7484aa,
    0x5cb0a9dc,
    0x76f988da,
    0x983e5152,
    0xa831c66d,
    0xb00327c8,
    0xbf597fc7,
    0xc6e00bf3,
    0xd5a79147,
    0x06ca6351,
    0x14292967,
    0x27b70a85,
    0x2e1b2138,
    0x4d2c6dfc,
    0x53380d13,
    0x650a7354,
    0x766a0abb,
    0x81c2c92e,
    0x92722c85,
    0xa2bfe8a1,
    0xa81a664b,
    0xc24b8b70,
    0xc76c51a3,
    0xd192e819,
    0xd6990624,
    0xf40e3585,
    0x106aa070,
    0x19a4c116,
    0x1e376c08,
    0x2748774c,
    0x34b0bcb5,
    0x391c0cb3,
    0x4ed8aa4a,
    0x5b9cca4f,
    0x682e6ff3,
    0x748f82ee,
    0x78a5636f,
    0x84c87814,
    0x8cc70208,
    0x90befffa,
    0xa4506ceb,
    0xbef9a3f7,
    0xc67178f2,
  ];
  final h = <int>[
    0x6a09e667,
    0xbb67ae85,
    0x3c6ef372,
    0xa54ff53a,
    0x510e527f,
    0x9b05688c,
    0x1f83d9ab,
    0x5be0cd19,
  ];

  int rotr(int x, int n) => (x >>> n) | ((x << (32 - n)) & 0xffffffff);

  final bitLen = data.length * 8;
  final paddedLen = ((data.length + 9 + 63) ~/ 64) * 64;
  final msg = List<int>.filled(paddedLen, 0);
  for (var i = 0; i < data.length; i++) {
    msg[i] = data[i] & 0xff;
  }
  msg[data.length] = 0x80;
  for (var i = 0; i < 8; i++) {
    msg[paddedLen - 1 - i] = (bitLen >>> (i * 8)) & 0xff;
  }

  final w = List<int>.filled(64, 0);
  for (var off = 0; off < paddedLen; off += 64) {
    for (var i = 0; i < 16; i++) {
      final j = off + i * 4;
      w[i] =
          ((msg[j] << 24) |
              (msg[j + 1] << 16) |
              (msg[j + 2] << 8) |
              msg[j + 3]) &
          0xffffffff;
    }
    for (var i = 16; i < 64; i++) {
      final s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      final s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) & 0xffffffff;
    }

    var a = h[0];
    var b = h[1];
    var c = h[2];
    var d = h[3];
    var e = h[4];
    var f = h[5];
    var g = h[6];
    var hh = h[7];

    for (var i = 0; i < 64; i++) {
      final s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
      final ch = (e & f) ^ ((~e & 0xffffffff) & g);
      final temp1 = (hh + s1 + ch + k[i] + w[i]) & 0xffffffff;
      final s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
      final maj = (a & b) ^ (a & c) ^ (b & c);
      final temp2 = (s0 + maj) & 0xffffffff;

      hh = g;
      g = f;
      f = e;
      e = (d + temp1) & 0xffffffff;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) & 0xffffffff;
    }

    h[0] = (h[0] + a) & 0xffffffff;
    h[1] = (h[1] + b) & 0xffffffff;
    h[2] = (h[2] + c) & 0xffffffff;
    h[3] = (h[3] + d) & 0xffffffff;
    h[4] = (h[4] + e) & 0xffffffff;
    h[5] = (h[5] + f) & 0xffffffff;
    h[6] = (h[6] + g) & 0xffffffff;
    h[7] = (h[7] + hh) & 0xffffffff;
  }

  final buf = StringBuffer();
  for (final word in h) {
    buf.write(word.toRadixString(16).padLeft(8, '0'));
  }
  return buf.toString();
}

Future<({int statusCode, String body})> _rawHttpRequest({
  required String method,
  required Uri uri,
  Map<String, String> headers = const {},
  String? body,
}) async {
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 5);
  try {
    final req = await client.openUrl(method, uri);
    req.followRedirects = false;
    req.headers.set(HttpHeaders.connectionHeader, 'close');
    for (final entry in headers.entries) {
      req.headers.set(entry.key, entry.value);
    }
    if (body != null) {
      final bytes = utf8.encode(body);
      req.contentLength = bytes.length;
      req.add(bytes);
    }
    final resp = await req.close().timeout(const Duration(seconds: 10));
    final respBody = await resp.transform(utf8.decoder).join();
    return (statusCode: resp.statusCode, body: respBody);
  } finally {
    client.close(force: true);
  }
}

/// Builds a canonical `ScreenTimeSyncSnapshot` JSON map matching Rust `serde_json::to_string`
/// field order and `skip_serializing_if` rules (365 daily summaries + 30 detailed days).
Map<String, dynamic> _buildRealistic30d365dScreenTimeSnapshot(
  DateTime latestDate,
) {
  final categories = <Map<String, dynamic>>[
    {'id': 'development', 'name': '开发编程', 'color': 0x4C7DF0},
    {'id': 'ai', 'name': 'AI 助手', 'color': 0x8B5CF6},
    {'id': 'browsing', 'name': '网页浏览', 'color': 0x0EA5E9},
    {'id': 'communication', 'name': '沟通协作', 'color': 0x10B981},
    {'id': 'design', 'name': '设计与创作', 'color': 0xEC4899},
    {'id': 'video', 'name': '影音视频', 'color': 0xEA8C38},
  ];

  final apps = <Map<String, dynamic>>[
    {'exe': 'code.exe', 'name': 'VS Code', 'cat': 0},
    {'exe': 'windowsterminal.exe', 'name': 'Windows Terminal', 'cat': 0},
    {'exe': 'chrome.exe', 'name': 'Google Chrome', 'cat': 2, 'browser': true},
    {'exe': 'claude.exe', 'name': 'Claude Desktop', 'cat': 1},
    {'exe': 'figma.exe', 'name': 'Figma', 'cat': 4},
    {'exe': 'slack.exe', 'name': 'Slack', 'cat': 3},
    {'exe': 'wechat.exe', 'name': 'WeChat', 'cat': 3},
    {'exe': 'potplayer.exe', 'name': 'PotPlayer', 'cat': 5},
  ];

  final threads = <Map<String, dynamic>>[
    {'key': 'repo:day0-core', 'name': 'day0-core', 'cat': 0, 'color_idx': 0},
    {
      'key': 'site:github.com',
      'name': 'GitHub',
      'cat': 2,
      'color_idx': 1,
      'domain': 'github.com',
    },
    {'key': 'app:claude', 'name': 'Claude Specs', 'cat': 1, 'color_idx': 3},
    {
      'key': 'app:figma-ui',
      'name': 'CompactDockFigma',
      'cat': 4,
      'color_idx': 6,
    },
    {
      'key': 'site:youtube.com',
      'name': 'YouTubeClips',
      'cat': 5,
      'color_idx': 7,
      'domain': 'youtube.com',
    },
  ];

  final summaries = <Map<String, dynamic>>[];
  final days = <Map<String, dynamic>>[];
  const activeHours = <int>[9, 10, 11, 13, 14, 15, 16, 17];

  for (var i = 0; i < 365; i++) {
    final dayDate = DateTime(
      latestDate.year,
      latestDate.month,
      latestDate.day - (364 - i),
    );
    final iso = formatIsoDate(dayDate);
    final isDetail = i >= 335; // Last 30 days carry full detail.

    if (!isDetail) {
      final devSec = 7200 + (i % 7) * 600;
      final aiSec = 3600 + (i % 5) * 420;
      final browseSec = 2700 + (i % 4) * 300;
      final commSec = 1800 + (i % 3) * 240;
      final designSec = 1500 + (i % 6) * 180;
      final videoSec = 900 + (i % 4) * 180;
      final cats = <List<int>>[
        [0, devSec],
        [1, aiSec],
        [2, browseSec],
        [3, commSec],
        [4, designSec],
        [5, videoSec],
      ]..sort((a, b) => b[1] != a[1] ? b[1].compareTo(a[1]) : a[0].compareTo(b[0]));
      final totalSec =
          devSec + aiSec + browseSec + commSec + designSec + videoSec;
      summaries.add({'d': iso, 'sec': totalSec, 'cats': cats});
      continue;
    }

    final blocks = <Map<String, dynamic>>[];
    final moments = <Map<String, dynamic>>[];
    final catTotals = <int, int>{};

    void addBlock({
      required int startMin,
      required int endMin,
      required int domCat,
      required int sec,
      required List<List<int>> blockCats,
      required List<Map<String, dynamic>> blockApps,
      required String title,
    }) {
      for (final pair in blockCats) {
        catTotals[pair[0]] = (catTotals[pair[0]] ?? 0) + pair[1];
      }
      blocks.add({
        's': startMin,
        'e': endMin,
        'cat': domCat,
        'sec': sec,
        'cats': blockCats,
        'apps': blockApps,
        'title': title,
      });
    }

    for (var hIdx = 0; hIdx < activeHours.length; hIdx++) {
      final h = activeHours[hIdx];
      final baseM = h * 60;
      if (hIdx.isEven) {
        addBlock(
          startMin: baseM,
          endMin: baseM + 15,
          domCat: 0,
          sec: 840,
          blockCats: const [
            [0, 840],
          ],
          blockApps: const [
            {'app': 0, 'sec': 600, 'title': 'screen_time_sync.rs'},
            {'app': 1, 'sec': 240, 'title': 'cargo test -p day0-ffi'},
          ],
          title: 'screen_time_sync.rs',
        );
        addBlock(
          startMin: baseM + 15,
          endMin: baseM + 30,
          domCat: 2,
          sec: 660,
          blockCats: const [
            [2, 660],
          ],
          blockApps: const [
            {
              'app': 2,
              'sec': 660,
              'doms': [
                ['github.com', 420],
                ['docs.rs', 240],
              ],
              'title': 'PR #42 - day0',
            },
          ],
          title: 'PR #42 - day0',
        );
        addBlock(
          startMin: baseM + 30,
          endMin: baseM + 45,
          domCat: 1,
          sec: 780,
          blockCats: const [
            [1, 780],
          ],
          blockApps: const [
            {'app': 3, 'sec': 780, 'title': 'Architecture Review'},
          ],
          title: 'Architecture Review',
        );
        addBlock(
          startMin: baseM + 45,
          endMin: baseM + 60,
          domCat: 3,
          sec: 600,
          blockCats: const [
            [3, 600],
          ],
          blockApps: const [
            {'app': 5, 'sec': 360, 'title': '#eng-sync'},
            {'app': 6, 'sec': 240, 'title': 'Release Group'},
          ],
          title: '#eng-sync',
        );
      } else {
        addBlock(
          startMin: baseM,
          endMin: baseM + 15,
          domCat: 4,
          sec: 660,
          blockCats: const [
            [4, 660],
          ],
          blockApps: const [
            {'app': 4, 'sec': 660, 'title': 'Compact Dock Spec'},
          ],
          title: 'Compact Dock Spec',
        );
        addBlock(
          startMin: baseM + 15,
          endMin: baseM + 30,
          domCat: 1,
          sec: 860,
          blockCats: const [
            [1, 860],
          ],
          blockApps: const [
            {'app': 3, 'sec': 860, 'title': 'FFI Latency Notes'},
          ],
          title: 'FFI Latency Notes',
        );
        addBlock(
          startMin: baseM + 30,
          endMin: baseM + 45,
          domCat: 0,
          sec: 720,
          blockCats: const [
            [0, 720],
          ],
          blockApps: const [
            {'app': 0, 'sec': 720, 'title': 'day0_controller.dart'},
          ],
          title: 'day0_controller.dart',
        );
        addBlock(
          startMin: baseM + 45,
          endMin: baseM + 60,
          domCat: 5,
          sec: 540,
          blockCats: const [
            [5, 540],
          ],
          blockApps: const [
            {'app': 7, 'sec': 540, 'title': 'Motion Design Session'},
          ],
          title: 'Motion Design Session',
        );
      }

      // 5 moments/hour × 8 hours = 40 moments/day across all 5 parallel threads.
      // First two moments share thread 0 with a 1.5m gap so lane merging runs cleanly.
      final baseTenths = h * 600;
      moments.add({
        'th': 0,
        'app': 0,
        's': baseTenths,
        'e': baseTenths + 110,
        'sec': 660,
        't': 'screen_time_sync.rs',
      });
      moments.add({
        'th': 0,
        'app': 1,
        's': baseTenths + 125,
        'e': baseTenths + 210,
        'sec': 510,
        't': 'cargo test -p day0-ffi',
      });
      moments.add({
        'th': 1,
        'app': 2,
        's': baseTenths + 220,
        'e': baseTenths + 330,
        'sec': 660,
        't': 'GitHub PR Review',
      });
      moments.add({
        'th': 2,
        'app': 3,
        's': baseTenths + 340,
        'e': baseTenths + 460,
        'sec': 720,
        't': 'Claude Code Plan',
      });
      if (hIdx.isEven) {
        moments.add({
          'th': 3,
          'app': 4,
          's': baseTenths + 480,
          'e': baseTenths + 570,
          'sec': 540,
          't': 'CompactDockFigma',
        });
      } else {
        moments.add({
          'th': 4,
          'app': 7,
          's': baseTenths + 480,
          'e': baseTenths + 570,
          'sec': 540,
          't': 'YouTubeClips',
        });
      }
    }

    final sortedCats = catTotals.entries.map((e) => [e.key, e.value]).toList()
      ..sort((a, b) => b[1] != a[1] ? b[1].compareTo(a[1]) : a[0].compareTo(b[0]));
    final totalSec = catTotals.values.fold<int>(0, (acc, v) => acc + v);

    summaries.add({'d': iso, 'sec': totalSec, 'cats': sortedCats});
    days.add({
      'd': iso,
      'sec': totalSec,
      'first_m': 540,
      'last_m': 1080,
      'cats': sortedCats,
      'gaps': const [
        [7200, 7800, 3600],
      ],
      'blocks': blocks,
      'moments': moments,
    });
  }

  return {
    'schema_version': 1,
    'exported_at': '2026-12-25T14:30:00+08:00',
    'source_device': 'Workstation-Win11',
    'categories': categories,
    'apps': apps,
    'threads': threads,
    'summaries': summaries,
    'days': days,
  };
}

void main() {
  // ── 1. FFI Performance Baselines & Incremental Cache Invalidation ──
  test('FFI performance baselines meet p95 latency budgets', () async {
    final libPath = _resolveLocalFfiLib();
    final tmpDir = Directory.systemTemp.createTempSync('day0_e2e_perf_');
    addTearDown(() => _deleteTempDirReliably(tmpDir));
    final tmpDb = '${tmpDir.path}${Platform.pathSeparator}day0.db';
    final bridge = Day0Bridge.open(customLibraryPath: libPath);
    final ctrl = Day0Controller(bridge: bridge);

    addTearDown(() {
      ctrl.dispose();
      try {
        bridge.initDb(':memory:');
      } catch (_) {}
    });

    await ctrl.init(customDbPath: tmpDb);
    _clearAllStoreData(ctrl);

    // Seed 200 events across 14 days + 300 more spread across the year (500 total).
    final baseDay = DateTime(2026, 10, 5);
    final batch = <CalendarEvent>[];
    for (var i = 0; i < 200; i++) {
      final d = baseDay.add(Duration(days: i % 14));
      final isAllDay = i % 15 == 0;
      final slot = (i ~/ 14) % 12;
      final startMin = 8 * 60 + slot * 75;
      batch.add(
        CalendarEvent(
          id: 'perf-14d-$i',
          title: '密集日程 #$i',
          startDate: d,
          endDate: isAllDay ? d.add(const Duration(days: 1)) : d,
          allDay: isAllDay,
          startMin: isAllDay ? 0 : startMin,
          endMin: isAllDay ? 0 : (startMin + 60),
          color: CalendarColor.values[i % CalendarColor.values.length],
          prepMins: (!isAllDay && i % 7 == 0) ? 15 : 0,
          prepKind: (!isAllDay && i % 7 == 0) ? PrepKind.drive : PrepKind.none,
        ),
      );
    }
    final yearStart = DateTime(2026, 1, 1);
    for (var i = 0; i < 300; i++) {
      final d = yearStart.add(Duration(days: (i * 365) ~/ 300));
      final startMin = 9 * 60 + (i % 8) * 60;
      batch.add(
        CalendarEvent(
          id: 'perf-year-$i',
          title: '全年事件 #$i',
          startDate: d,
          endDate: d,
          allDay: i % 20 == 0,
          startMin: i % 20 == 0 ? 0 : startMin,
          endMin: i % 20 == 0 ? 0 : (startMin + 45),
          color: CalendarColor.values[i % CalendarColor.values.length],
        ),
      );
    }
    ctrl.applyEventBatch(upserts: batch);
    expect(ctrl.events.length, 500);

    final week7 = List.generate(7, (i) => baseDay.add(Duration(days: i)));
    final week5 = week7.take(5).toList();

    // Measure raw FFI latency (bypassing Dart controller cache) over 20 runs after 3 warm-ups.
    final p95Adaptive = _measureP95Ms(() {
      final res = bridge.layoutAdaptive(
        days: week7,
        hourHeight: 62.0,
        colWidth: 55.0,
        focusMask: false,
        hiddenColors: const {},
        dayEndHour: 28,
      );
      expect(res.columns.length, 7);
    });

    final p95Month = _measureP95Ms(() {
      final weeks = bridge.layoutMonth(
        year: 2026,
        month: 10,
        focusMask: false,
      );
      expect(weeks.length, greaterThanOrEqualTo(5));
    });

    final coldYearSw = Stopwatch()..start();
    final coldYearIdx = bridge.yearIndex(year: 2026, focusMask: false);
    coldYearSw.stop();
    final coldYearMs = coldYearSw.elapsedMicroseconds / 1000.0;
    expect(coldYearIdx.months.length, 12);
    expect(coldYearIdx.totalEvents, greaterThanOrEqualTo(400));

    // Toggle focusMask across iterations to bypass Rust's single-entry year_cache and measure true cold builds.
    var flipFocus = false;
    final p95YearCold = _measureP95Ms(() {
      flipFocus = !flipFocus;
      final idx = bridge.yearIndex(year: 2026, focusMask: flipFocus);
      expect(idx.months.length, 12);
    });

    final p95YearCached = _measureP95Ms(() {
      final idx = bridge.yearIndex(year: 2026, focusMask: false);
      expect(idx.months.length, 12);
    });

    final p95Nl = _measureP95Ms(() {
      final nl = bridge.parseAndSolveNl(
        input: '周二上午 粗剪评审 1小时 提前30分钟准备',
        visibleDays: week5,
        today: baseDay,
        nowMins: 9 * 60,
        lang: AppLang.zh,
        hiddenColors: const {},
      );
      expect(nl.spec.title, '粗剪评审');
      expect(nl.spec.prepMins, 30);
    });

    debugPrint(
      '[FFI Perf p95] '
      'layoutAdaptive(7d)=${p95Adaptive.toStringAsFixed(2)}ms (<15ms) | '
      'layoutMonth(42d)=${p95Month.toStringAsFixed(2)}ms (<20ms) | '
      'yearIndex(365d/500ev) first=${coldYearMs.toStringAsFixed(2)}ms '
      'coldP95=${p95YearCold.toStringAsFixed(2)}ms cachedP95=${p95YearCached.toStringAsFixed(2)}ms (<40ms) | '
      'parseAndSolveNl(5d)=${p95Nl.toStringAsFixed(2)}ms (<25ms)',
    );

    expect(p95Adaptive, lessThan(15.0));
    expect(p95Month, lessThan(20.0));
    expect(coldYearMs, lessThan(40.0));
    expect(p95YearCold, lessThan(40.0));
    expect(p95YearCached, lessThan(25.0));
    expect(p95Nl, lessThan(25.0));

    // Verify eventsRev-keyed incremental cache hits return identical instances and invalidate on mutation.
    final cachedAdaptive1 = ctrl.layoutAdaptive(
      days: week7,
      hourHeight: 62.0,
      colWidth: 55.0,
    );
    final cachedAdaptive2 = ctrl.layoutAdaptive(
      days: week7,
      hourHeight: 62.0,
      colWidth: 55.0,
    );
    expect(identical(cachedAdaptive1, cachedAdaptive2), isTrue);

    final cachedMonth1 = ctrl.layoutMonth(2026, 10);
    final cachedMonth2 = ctrl.layoutMonth(2026, 10);
    expect(identical(cachedMonth1, cachedMonth2), isTrue);

    final cachedYear1 = ctrl.yearIndex(2026);
    final cachedYear2 = ctrl.yearIndex(2026);
    expect(identical(cachedYear1, cachedYear2), isTrue);

    ctrl.upsertEvent(
      CalendarEvent(
        id: 'perf-invalidate-trigger',
        title: 'Cache Invalidation Trigger',
        startDate: baseDay,
        endDate: baseDay,
        allDay: false,
        startMin: 11 * 60,
        endMin: 12 * 60,
        color: CalendarColor.coral,
      ),
    );

    final cachedAdaptive3 = ctrl.layoutAdaptive(
      days: week7,
      hourHeight: 62.0,
      colWidth: 55.0,
    );
    expect(identical(cachedAdaptive1, cachedAdaptive3), isFalse);
    expect(identical(cachedMonth1, ctrl.layoutMonth(2026, 10)), isFalse);
    expect(identical(cachedYear1, ctrl.yearIndex(2026)), isFalse);
  });

  // ── 2. Desktop <-> Mobile Golden Fixture Lossless Roundtrip & Live day0-server Loopback Sync ──
  test(
    'Desktop <-> Mobile golden fixture lossless roundtrip and live day0-server loopback sync',
    () async {
      final libPath = _resolveLocalFfiLib();
      final serverBin = _resolveLocalServerBin();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);

      final tmpDir = Directory.systemTemp.createTempSync('day0_e2e_sync_');
      final srvDir = Directory('${tmpDir.path}${Platform.pathSeparator}server')
        ..createSync(recursive: true);
      final mobileBackupsDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}mobile_backups',
      )..createSync(recursive: true);

      final desktopDb = '${tmpDir.path}${Platform.pathSeparator}desktop.db';
      final mobileDb = '${tmpDir.path}${Platform.pathSeparator}mobile.db';
      final desktopVerifyDb =
          '${tmpDir.path}${Platform.pathSeparator}desktop_verify.db';

      // Acquire an ephemeral free loopback port.
      final probeSocket = await ServerSocket.bind(
        InternetAddress.loopbackIPv4,
        0,
      );
      final port = probeSocket.port;
      await probeSocket.close();

      const bearerToken = 'test-bearer-token-123';
      const icsToken = 'test-ics-token-456';
      final serverUrl = 'http://127.0.0.1:$port';

      final serverLogs = <String>[];
      final proc = await Process.start(serverBin, [
        '--host',
        '127.0.0.1',
        '--port',
        '$port',
        '--data-dir',
        srvDir.path,
        '--token',
        bearerToken,
        '--ics-token',
        icsToken,
      ]);
      final stdoutSub = proc.stdout
          .transform(utf8.decoder)
          .listen(serverLogs.add);
      final stderrSub = proc.stderr
          .transform(utf8.decoder)
          .listen(serverLogs.add);

      final syncService = Day0SyncService();
      final activeCtrls = <Day0Controller>[];

      addTearDown(() async {
        for (final c in activeCtrls) {
          c.dispose();
        }
        syncService.dispose();
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        proc.kill();
        try {
          await proc.exitCode.timeout(const Duration(seconds: 3));
        } catch (_) {}
        await stdoutSub.cancel();
        await stderrSub.cancel();
        await _deleteTempDirReliably(tmpDir);
      });

      // Ensure dart:io HttpClient talks to live 127.0.0.1 even if testWidgets set HttpOverrides.global.
      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      try {
        await _waitForServerHealth(serverUrl, serverLogs: serverLogs);

        final baseDate = DateTime(2026, 12, 21);

        // ── Step 1: Desktop Golden Fixture Seed & Push rev 1 ──
        final desktopCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(desktopCtrl);
        await desktopCtrl.init(customDbPath: desktopDb);
        _clearAllStoreData(desktopCtrl);

        // All 10 CalendarColors
        final colorEvents = <CalendarEvent>[
          for (var i = 0; i < CalendarColor.values.length; i++)
            CalendarEvent(
              id: 'ev-color-${CalendarColor.values[i].name}',
              title: 'Color ${CalendarColor.values[i].name}',
              startDate: baseDate.add(Duration(days: i % 5)),
              endDate: baseDate.add(Duration(days: i % 5)),
              allDay: false,
              startMin: 8 * 60 + (i % 5) * 60,
              endMin: 9 * 60 + (i % 5) * 60,
              color: CalendarColor.values[i],
            ),
        ];

        // Rich event with explicit hidden icon (''), drive prep, solidAccent, striped
        final richEvent = CalendarEvent(
          id: 'ev-golden-rich',
          title: '客户方案交付',
          notes: '携带原型设备',
          startDate: baseDate,
          endDate: baseDate,
          allDay: false,
          startMin: 10 * 60,
          endMin: 11 * 60 + 30,
          color: CalendarColor.coral,
          icon: '',
          solidAccent: true,
          striped: true,
          prepMins: 35,
          prepKind: PrepKind.drive,
        );

        // Overnight weekly recurring event (23:00–+2:30 => 1380..1590)
        final overnightEvent = CalendarEvent(
          id: 'ev-golden-overnight',
          title: '跨夜发布值班',
          startDate: baseDate,
          endDate: baseDate,
          allDay: false,
          startMin: 1380,
          endMin: 1590,
          color: CalendarColor.lavender,
          recurrence: Recurrence.weekly,
        );

        // 4-day all-day span
        final spanEvent = CalendarEvent(
          id: 'ev-golden-span',
          title: '东京冬季出差',
          startDate: baseDate,
          endDate: baseDate.add(const Duration(days: 3)),
          allDay: true,
          startMin: 0,
          endMin: 0,
          color: CalendarColor.teal,
        );

        // External GCal + iCloud events
        final gcalEvent = CalendarEvent(
          id: 'ev-golden-gcal',
          title: 'GCal Design Sync',
          startDate: baseDate.add(const Duration(days: 1)),
          endDate: baseDate.add(const Duration(days: 1)),
          allDay: false,
          startMin: 15 * 60,
          endMin: 16 * 60,
          color: CalendarColor.sky,
          externalSource: 'gcal:primary',
          externalId: 'gcal-uid-42',
        );
        final icloudEvent = CalendarEvent(
          id: 'ev-golden-icloud',
          title: 'iCloud Family Dinner',
          startDate: baseDate.add(const Duration(days: 2)),
          endDate: baseDate.add(const Duration(days: 2)),
          allDay: false,
          startMin: 18 * 60,
          endMin: 19 * 60 + 30,
          color: CalendarColor.rose,
          externalSource: 'icloud:home',
          externalId: 'icloud-uid-99',
        );

        desktopCtrl.applyEventBatch(
          upserts: [
            ...colorEvents,
            richEvent,
            overnightEvent,
            spanEvent,
            gcalEvent,
            icloudEvent,
          ],
        );

        // Linked Todo + CalendarEvent pair
        desktopCtrl.upsertTodo(
          TodoItem(
            id: 'todo-golden-linked',
            title: '核对发布清单',
            dueDate: baseDate,
            priority: 2,
            color: CalendarColor.amber,
            createdAtMs: 1700000000000,
          ),
        );
        desktopCtrl.scheduleTodo(
          todoId: 'todo-golden-linked',
          date: baseDate,
          startMin: 14 * 60,
          endMin: 15 * 60,
        );

        // Desktop prefs including non-default Desktop-only fields & sensitive local path
        desktopCtrl.updatePrefs(
          desktopCtrl.prefs.copyWith(
            colorScheme: Day0ColorScheme.apple,
            cardStyle: CardStyle.mixed,
            dayEndHour: 27,
            sharpCardCorners: true,
            cardTimeAtBottom: true,
            monthTimeAfterTitle: true,
            monthDarkDays: const {'2026-12-25'},
            dayIcons: const {'2026-12-25': 'plane'},
            weatherEnabled: true,
            screenTimeEnabled: false,
            gridCompareScreenTime: true,
            rawExtra: {
              ...desktopCtrl.prefs.rawExtra,
              'clipflow_data_dir': 'C:/Secret/ClipFlow',
            },
          ),
        );
        expect(
          bridge.snapshot().prefs.rawExtra['clipflow_data_dir'],
          'C:/Secret/ClipFlow',
        );

        final rev1Export = bridge.backupExport(deviceName: 'Desktop-Win');
        expect(rev1Export.json, contains('"screen_time_enabled": false'));
        expect(rev1Export.json, contains('"grid_compare_screen_time": true'));
        expect(rev1Export.json, isNot(contains('C:/Secret/ClipFlow')));

        final rev1 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev1Export.json,
        );
        expect(rev1, 1);
        desktopCtrl.flush();

        // ── Step 2: Mobile Fresh Pull rev 1 ──
        final mobileCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(mobileCtrl);
        await mobileCtrl.init(customDbPath: mobileDb);
        _clearAllStoreData(mobileCtrl);
        expect(mobileCtrl.events, isEmpty);
        expect(mobileCtrl.todos, isEmpty);

        syncService.saveConfig(
          mobileCtrl,
          BackupConfig(
            localDir: mobileBackupsDir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Mobile-Android',
          ),
        );

        final pullRes = await syncService.syncWithServer(mobileCtrl);
        expect(pullRes.outcome, ServerSyncOutcome.pulled);
        expect(pullRes.rev, 1);

        // Verify EVERY golden field survived lossless pull.
        final pulledColors = mobileCtrl.events.map((e) => e.color).toSet();
        expect(pulledColors, containsAll(CalendarColor.values));

        final pulledRich = mobileCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-rich',
        );
        expect(pulledRich.prepMins, 35);
        expect(pulledRich.prepKind, PrepKind.drive);
        expect(pulledRich.solidAccent, isTrue);
        expect(pulledRich.striped, isTrue);
        expect(pulledRich.icon, '');

        final pulledOvernight = mobileCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-overnight',
        );
        expect(pulledOvernight.startMin, 1380);
        expect(pulledOvernight.endMin, 1590);
        expect(pulledOvernight.recurrence, Recurrence.weekly);

        final pulledSpan = mobileCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-span',
        );
        expect(pulledSpan.allDay, isTrue);
        expect(pulledSpan.endDate.difference(pulledSpan.startDate).inDays, 3);

        final pulledGcal = mobileCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-gcal',
        );
        expect(pulledGcal.externalSource, 'gcal:primary');
        expect(pulledGcal.externalId, 'gcal-uid-42');

        final pulledIcloud = mobileCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-icloud',
        );
        expect(pulledIcloud.externalSource, 'icloud:home');
        expect(pulledIcloud.externalId, 'icloud-uid-99');

        final pulledTodo = mobileCtrl.todos.firstWhere(
          (t) => t.id == 'todo-golden-linked',
        );
        expect(pulledTodo.scheduledEventId, isNotNull);
        expect(
          mobileCtrl.events.any((e) => e.id == pulledTodo.scheduledEventId),
          isTrue,
        );

        expect(mobileCtrl.prefs.colorScheme, Day0ColorScheme.apple);
        expect(mobileCtrl.prefs.cardStyle, CardStyle.mixed);
        expect(mobileCtrl.prefs.dayEndHour, 27);
        expect(mobileCtrl.prefs.sharpCardCorners, isTrue);
        expect(mobileCtrl.prefs.cardTimeAtBottom, isTrue);
        expect(mobileCtrl.prefs.monthTimeAfterTitle, isTrue);
        expect(mobileCtrl.prefs.monthDarkDays, contains('2026-12-25'));
        expect(mobileCtrl.prefs.dayIcons['2026-12-25'], 'plane');
        expect(mobileCtrl.prefs.weatherEnabled, isTrue);
        expect(mobileCtrl.prefs.screenTimeEnabled, isFalse);
        expect(mobileCtrl.prefs.gridCompareScreenTime, isTrue);

        // ── Step 3: Mobile Edits & Push rev 2 ──
        mobileCtrl.upsertEvent(
          pulledGcal.copyWith(title: 'GCal Updated on Mobile'),
        );
        mobileCtrl.toggleTodo('todo-golden-linked');
        mobileCtrl.updatePrefs(mobileCtrl.prefs.copyWith(darkMode: true));
        mobileCtrl.upsertEvent(
          CalendarEvent(
            id: 'ev-mobile-sun-transit',
            title: '机场快线通勤',
            startDate: baseDate.add(const Duration(days: 4)),
            endDate: baseDate.add(const Duration(days: 4)),
            allDay: false,
            startMin: 11 * 60,
            endMin: 12 * 60,
            color: CalendarColor.sun,
            prepKind: PrepKind.transit,
            prepMins: 45,
          ),
        );

        final pushRes = await syncService.syncWithServer(mobileCtrl);
        expect(pushRes.outcome, ServerSyncOutcome.pushed);
        expect(pushRes.rev, 2);
        mobileCtrl.flush();

        // ── Step 4: Desktop Pull rev 2 Lossless Check ──
        final rev2Raw = await syncService.downloadLatestBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
        );
        final desktopVerifyCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(desktopVerifyCtrl);
        await desktopVerifyCtrl.init(customDbPath: desktopVerifyDb);
        desktopVerifyCtrl.backupRestore(
          raw: rev2Raw,
          mode: RestoreMode.replace,
        );

        final verifyGcal = desktopVerifyCtrl.events.firstWhere(
          (e) => e.externalId == 'gcal-uid-42',
        );
        expect(verifyGcal.title, 'GCal Updated on Mobile');
        expect(verifyGcal.externalSource, 'gcal:primary');

        final verifyIcloud = desktopVerifyCtrl.events.firstWhere(
          (e) => e.externalId == 'icloud-uid-99',
        );
        expect(verifyIcloud.title, 'iCloud Family Dinner');
        expect(verifyIcloud.externalSource, 'icloud:home');

        final verifyRich = desktopVerifyCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-rich',
        );
        expect(verifyRich.icon, isNotNull);
        expect(verifyRich.icon, '');
        expect(verifyRich.prepMins, 35);
        expect(verifyRich.prepKind, PrepKind.drive);
        expect(verifyRich.solidAccent, isTrue);
        expect(verifyRich.striped, isTrue);

        final verifyOvernight = desktopVerifyCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-overnight',
        );
        expect(verifyOvernight.startMin, 1380);
        expect(verifyOvernight.endMin, 1590);
        expect(verifyOvernight.recurrence, Recurrence.weekly);

        final verifySpan = desktopVerifyCtrl.events.firstWhere(
          (e) => e.id == 'ev-golden-span',
        );
        expect(verifySpan.allDay, isTrue);
        expect(verifySpan.endDate.difference(verifySpan.startDate).inDays, 3);

        expect(desktopVerifyCtrl.prefs.darkMode, isTrue);
        expect(desktopVerifyCtrl.prefs.colorScheme, Day0ColorScheme.apple);
        expect(desktopVerifyCtrl.prefs.cardStyle, CardStyle.mixed);
        expect(desktopVerifyCtrl.prefs.dayEndHour, 27);
        expect(desktopVerifyCtrl.prefs.sharpCardCorners, isTrue);
        expect(desktopVerifyCtrl.prefs.cardTimeAtBottom, isTrue);
        expect(desktopVerifyCtrl.prefs.monthTimeAfterTitle, isTrue);
        expect(desktopVerifyCtrl.prefs.monthDarkDays, contains('2026-12-25'));
        expect(desktopVerifyCtrl.prefs.dayIcons['2026-12-25'], 'plane');
        expect(desktopVerifyCtrl.prefs.screenTimeEnabled, isFalse);
        expect(desktopVerifyCtrl.prefs.gridCompareScreenTime, isTrue);

        final verifySun = desktopVerifyCtrl.events.firstWhere(
          (e) => e.id == 'ev-mobile-sun-transit',
        );
        expect(verifySun.color, CalendarColor.sun);
        expect(verifySun.prepKind, PrepKind.transit);
        expect(verifySun.prepMins, 45);

        final verifyTodo = desktopVerifyCtrl.todos.firstWhere(
          (t) => t.id == 'todo-golden-linked',
        );
        expect(verifyTodo.completed, isTrue);

        // ── Step 5: Decision-A Silent 3-Way Auto-Merge + Genuine Visual Conflict + Rollback Protection ──
        // Upload a competing rev 3 from Desktop containing disjoint 'Desktop Competing Event'.
        desktopVerifyCtrl.upsertEvent(
          CalendarEvent(
            id: 'ev-desktop-competing',
            title: 'Desktop Competing Event',
            startDate: baseDate.add(const Duration(days: 5)),
            endDate: baseDate.add(const Duration(days: 5)),
            allDay: false,
            startMin: 16 * 60,
            endMin: 17 * 60,
            color: CalendarColor.mocha,
          ),
        );
        final rev3Export = bridge.backupExport(deviceName: 'Desktop-Win');
        final rev3 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev3Export.json,
        );
        expect(rev3, 3);
        desktopVerifyCtrl.flush();

        // Reopen Mobile DB (still at lastRemoteRev == 2) and add disjoint offline local event.
        final mobileCtrl2 = Day0Controller(bridge: bridge);
        activeCtrls.add(mobileCtrl2);
        await mobileCtrl2.init(customDbPath: mobileDb);
        expect(syncService.loadConfig(mobileCtrl2).lastRemoteRev, 2);

        mobileCtrl2.upsertEvent(
          CalendarEvent(
            id: 'ev-mobile-offline',
            title: 'Mobile Offline Event',
            startDate: baseDate.add(const Duration(days: 6)),
            endDate: baseDate.add(const Duration(days: 6)),
            allDay: false,
            startMin: 13 * 60,
            endMin: 14 * 60,
            color: CalendarColor.mint,
          ),
        );

        // Decision A: disjoint changes on both sides silently 3-way auto-merge & push rev 4!
        final autoMergeRes = await syncService.syncWithServer(mobileCtrl2);
        expect(autoMergeRes.outcome, ServerSyncOutcome.pushed);
        expect(autoMergeRes.rev, 4);
        expect(autoMergeRes.conflict, isNull);
        expect(syncService.pendingConflict, isNull);
        expect(
          mobileCtrl2.events.any((e) => e.title == 'Mobile Offline Event'),
          isTrue,
        );
        expect(
          mobileCtrl2.events.any((e) => e.title == 'Desktop Competing Event'),
          isTrue,
        );
        mobileCtrl2.flush();

        // Now create a genuine conflict (same event modified on both sides + exact-same-time slot collision)
        // and verify syncWithServer surfaces populated SyncDiffReport & resolves cleanly via resolveConflictWithRequest.
        final rev4Raw = await syncService.downloadLatestBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
        );
        final desktopCtrl3 = Day0Controller(bridge: bridge);
        activeCtrls.add(desktopCtrl3);
        await desktopCtrl3.init(customDbPath: desktopVerifyDb);
        desktopCtrl3.backupRestore(raw: rev4Raw, mode: RestoreMode.replace);

        final desktopShared = desktopCtrl3.events.firstWhere(
          (e) => e.id == 'ev-desktop-competing',
        );
        desktopCtrl3.upsertEvent(
          desktopShared.copyWith(title: 'Desktop Competing Event (Win)'),
          recordUndo: false,
        );
        desktopCtrl3.upsertEvent(
          CalendarEvent(
            id: 'ev-desktop-slot-clash',
            title: 'Desktop Slot Review',
            startDate: baseDate.add(const Duration(days: 7)),
            endDate: baseDate.add(const Duration(days: 7)),
            allDay: false,
            startMin: 13 * 60,
            endMin: 14 * 60,
            color: CalendarColor.sky,
          ),
          recordUndo: false,
        );
        final rev5Export = bridge.backupExport(deviceName: 'Desktop-Win');
        final rev5 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev5Export.json,
          expectedHeadRev: 4,
        );
        expect(rev5, 5);
        desktopCtrl3.flush();

        final mobileCtrl3 = Day0Controller(bridge: bridge);
        activeCtrls.add(mobileCtrl3);
        await mobileCtrl3.init(customDbPath: mobileDb);
        expect(syncService.loadConfig(mobileCtrl3).lastRemoteRev, 4);

        final mobileShared = mobileCtrl3.events.firstWhere(
          (e) => e.id == 'ev-desktop-competing',
        );
        mobileCtrl3.upsertEvent(
          mobileShared.copyWith(title: 'Desktop Competing Event (Mobile)'),
          recordUndo: false,
        );
        mobileCtrl3.upsertEvent(
          CalendarEvent(
            id: 'ev-mobile-slot-clash',
            title: 'Mobile Slot Sync',
            startDate: baseDate.add(const Duration(days: 7)),
            endDate: baseDate.add(const Duration(days: 7)),
            allDay: false,
            startMin: 13 * 60,
            endMin: 14 * 60,
            color: CalendarColor.coral,
          ),
          recordUndo: false,
        );

        final conflictRes = await syncService.syncWithServer(mobileCtrl3);
        expect(conflictRes.outcome, ServerSyncOutcome.conflict);
        expect(conflictRes.conflict, isNotNull);
        expect(conflictRes.conflict!.remoteRev, 5);
        final diff = conflictRes.conflict!.diff;
        expect(diff, isNotNull);
        expect(diff!.canAutoMerge, isFalse);
        final bothModItem = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.bothModified,
        );
        final timeClashItem = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.exactTimeCollision,
        );
        expect(bothModItem.changedFields, contains('title'));
        expect(timeClashItem.defaultChoice, ConflictResolutionChoice.keepBoth);

        final resolvedRes = await syncService.resolveConflictWithRequest(
          mobileCtrl3,
          conflictRes.conflict!,
          ConflictResolutionRequest(
            choices: {
              bothModItem.conflictId: ConflictResolutionChoice.keepLocal,
              timeClashItem.conflictId: ConflictResolutionChoice.keepBoth,
            },
          ),
        );
        expect(resolvedRes.outcome, ServerSyncOutcome.pushed);
        expect(resolvedRes.rev, 6);
        expect(syncService.pendingConflict, isNull);
        expect(
          mobileCtrl3.events.any((e) => e.title == 'Mobile Offline Event'),
          isTrue,
        );
        expect(
          mobileCtrl3.events.any(
            (e) =>
                e.id == 'ev-desktop-competing' &&
                e.title == 'Desktop Competing Event (Mobile)',
          ),
          isTrue,
        );
        expect(
          mobileCtrl3.events.any((e) => e.id == 'ev-desktop-slot-clash'),
          isTrue,
        );
        expect(
          mobileCtrl3.events.any((e) => e.id == 'ev-mobile-slot-clash'),
          isTrue,
        );

        // Promote rev 1 on server -> Mobile must surface conflict instead of silently rolling back.
        final promotedHead = await syncService.promoteBackupRevision(
          serverUrl: serverUrl,
          token: bearerToken,
          rev: 1,
        );
        expect(promotedHead, 1);

        final rollbackRes = await syncService.syncWithServer(mobileCtrl3);
        expect(rollbackRes.outcome, ServerSyncOutcome.conflict);
        expect(rollbackRes.conflict?.remoteRev, 1);
        expect(rollbackRes.conflict?.diff?.remoteRolledBack, isTrue);
        syncService.clearConflict();

        // ── Step 6: Negative Security, Merge Preservation & Live ICS Feed Verification ──
        final badAuth = await syncService.testServerConnection(
          serverUrl: serverUrl,
          token: 'wrong-token-999',
          lang: AppLang.zh,
        );
        expect(badAuth.ok, isFalse);

        // Tamper 1 byte in exported payload -> SHA-256 checksum verification must reject it.
        final validExport = bridge.backupExport(deviceName: 'Mobile-Android');
        final tampered = validExport.json.replaceFirst(
          'Mobile Offline Event',
          'Mobile Offline EvenX',
        );
        expect(tampered, isNot(equals(validExport.json)));
        expect(
          () => bridge.backupInspect(tampered),
          throwsA(isA<StateError>()),
        );

        // RestoreMode.merge preserves unsynced local events while importing remote events.
        mobileCtrl3.deleteEvent('ev-golden-icloud', recordUndo: false);
        mobileCtrl3.upsertEvent(
          CalendarEvent(
            id: 'ev-merge-local-only',
            title: 'Unsynced Local Event',
            startDate: baseDate,
            endDate: baseDate,
            allDay: false,
            startMin: 7 * 60,
            endMin: 8 * 60,
            color: CalendarColor.slate,
          ),
        );
        expect(
          mobileCtrl3.events.any((e) => e.id == 'ev-golden-icloud'),
          isFalse,
        );
        mobileCtrl3.backupRestore(
          raw: rev1Export.json,
          mode: RestoreMode.merge,
        );
        expect(
          mobileCtrl3.events.any((e) => e.id == 'ev-merge-local-only'),
          isTrue,
        );
        expect(
          mobileCtrl3.events.any((e) => e.id == 'ev-golden-icloud'),
          isTrue,
        );

        // Live self-hosted ICS feed subscription sync.
        final feed = IcsFeedConfig(
          id: 'srv-ics',
          name: 'SelfHosted',
          url: '$serverUrl/api/ics/$icsToken/day0.ics',
          color: CalendarColor.sky,
        );
        final icsRes = await syncService.syncIcsFeed(mobileCtrl3, feed);
        expect(icsRes.upserted, greaterThan(0));
        expect(
          mobileCtrl3.events.any((e) => e.externalSource == 'ics:srv-ics'),
          isTrue,
        );
      } finally {
        HttpOverrides.global = prevOverrides;
      }
    },
  );

  // ── 3. Cold Restart Persistence + Real Drag Move & Overnight Resize Persist to SQLite ──
  testWidgets(
    'Cold restart persistence + real drag move and overnight resize persist to SQLite',
    (tester) async {
      final libPath = _resolveLocalFfiLib();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);
      final tmpDir = Directory.systemTemp.createTempSync('day0_e2e_persist_');
      final tmpDb = '${tmpDir.path}${Platform.pathSeparator}day0.db';

      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };

      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;

      final ctrls = <Day0Controller>[];
      addTearDown(() async {
        FlutterError.onError = prevOnError;
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
        for (final c in ctrls) {
          c.dispose();
        }
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        await _deleteTempDirReliably(tmpDir);
      });

      final ctrl1 = Day0Controller(bridge: bridge);
      ctrls.add(ctrl1);
      await ctrl1.init(customDbPath: tmpDb);
      _clearAllStoreData(ctrl1);

      final testDay = dateOnly(ctrl1.today);
      final nextDay = testDay.add(const Duration(days: 1));
      ctrl1.selectDate(testDay);
      ctrl1.updatePrefs(
        ctrl1.prefs.copyWith(
          dayEndHour: 28,
          colorScheme: Day0ColorScheme.microsoft,
          cardStyle: CardStyle.mixed,
          sharpCardCorners: true,
          cardTimeAtBottom: true,
          monthDarkDays: {formatIsoDate(testDay)},
          dayIcons: {formatIsoDate(testDay): 'plane'},
        ),
      );

      // Seed all 10 colors, all 7 extended fields, explicit hidden icon '', prepMins, and 26:30 endMin.
      final seedBatch = <CalendarEvent>[
        for (var i = 0; i < CalendarColor.values.length; i++)
          CalendarEvent(
            id: 'cold-color-${CalendarColor.values[i].name}',
            title: 'Cold ${CalendarColor.values[i].name}',
            startDate: nextDay.add(Duration(days: i + 1)),
            endDate: nextDay.add(Duration(days: i + 1)),
            allDay: false,
            startMin: 10 * 60,
            endMin: 11 * 60,
            color: CalendarColor.values[i],
          ),
        CalendarEvent(
          id: 'cold-full-fields',
          title: '全字段跨夜持久化测试',
          notes: 'SQLite 7字段校验',
          startDate: nextDay,
          endDate: nextDay,
          allDay: false,
          startMin: 23 * 60,
          endMin: 26 * 60 + 30,
          color: CalendarColor.coral,
          icon: '',
          solidAccent: true,
          prepMins: 40,
          prepKind: PrepKind.transit,
          striped: true,
          externalSource: 'gcal:work',
          externalId: 'cold-ext-77',
        ),
        CalendarEvent(
          id: 'ev-e2e-drag-target',
          title: 'E2E Drag Target',
          startDate: testDay,
          endDate: testDay,
          allDay: false,
          startMin: 9 * 60,
          endMin: 10 * 60,
          color: CalendarColor.sky,
        ),
        CalendarEvent(
          id: 'ev-e2e-overnight-resize',
          title: 'Overnight Resize Target',
          startDate: testDay,
          endDate: testDay,
          allDay: false,
          startMin: 23 * 60,
          endMin: 24 * 60,
          color: CalendarColor.lavender,
        ),
      ];
      ctrl1.applyEventBatch(upserts: seedBatch);
      ctrl1.flush();

      // Cold restart: drop DB handle via ':memory:', reopen same day0.db in fresh controller.
      bridge.initDb(':memory:');
      final ctrl2 = Day0Controller(bridge: bridge);
      ctrls.add(ctrl2);
      await ctrl2.init(customDbPath: tmpDb);

      expect(
        ctrl2.events.map((e) => e.color).toSet(),
        containsAll(CalendarColor.values),
      );
      final coldRich = ctrl2.events.firstWhere(
        (e) => e.id == 'cold-full-fields',
      );
      expect(coldRich.icon, '');
      expect(coldRich.solidAccent, isTrue);
      expect(coldRich.prepMins, 40);
      expect(coldRich.prepKind, PrepKind.transit);
      expect(coldRich.striped, isTrue);
      expect(coldRich.externalSource, 'gcal:work');
      expect(coldRich.externalId, 'cold-ext-77');
      expect(coldRich.endMin, 26 * 60 + 30);

      expect(ctrl2.prefs.dayEndHour, 28);
      expect(ctrl2.prefs.colorScheme, Day0ColorScheme.microsoft);
      expect(ctrl2.prefs.cardStyle, CardStyle.mixed);
      expect(ctrl2.prefs.sharpCardCorners, isTrue);
      expect(ctrl2.prefs.cardTimeAtBottom, isTrue);
      expect(ctrl2.prefs.monthDarkDays, contains(formatIsoDate(testDay)));
      expect(ctrl2.prefs.dayIcons[formatIsoDate(testDay)], 'plane');

      // Render Timeline 1-day at 390x844 with dayEndHour=28.
      ctrl2.selectDate(testDay);
      ctrl2.setTimelineZoom(days: 1, hourHeight: 62.0);
      final pal = Day0Palette.forTheme(false, ctrl2.prefs.colorScheme);
      final txt = UiText(ctrl2.prefs.lang);

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: ctrl2,
              builder: (_, _) => Day0TimelineView(
                controller: ctrl2,
                pal: pal,
                txt: txt,
                onCreateAtSlot: (_, _, _) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // 1) Real long-press drag move of 09:00-10:00 card down by +1h.
      final dragFinder = find.byKey(const ValueKey('ev-ev-e2e-drag-target'));
      expect(dragFinder, findsOneWidget);
      final beforeStart = ctrl2.events
          .firstWhere((e) => e.id == 'ev-e2e-drag-target')
          .startMin;
      final dragGesture = await tester.startGesture(
        tester.getCenter(dragFinder),
      );
      await tester.pump(const Duration(milliseconds: 600));
      await dragGesture.moveBy(const Offset(0, 62));
      await tester.pump(const Duration(milliseconds: 160));
      await dragGesture.up();
      await tester.pumpAndSettle();

      final afterMoveMem = ctrl2.events
          .firstWhere((e) => e.id == 'ev-e2e-drag-target')
          .startMin;
      expect(afterMoveMem, greaterThan(beforeStart));
      final afterMoveDb = bridge
          .snapshot()
          .events
          .firstWhere((e) => e.id == 'ev-e2e-drag-target')
          .startMin;
      expect(afterMoveDb, equals(afterMoveMem));

      // 2) Real overnight bottom-handle resize past 24:00 into 25:30+ and persist to SQLite.
      final timelineScroll = tester.widget<SingleChildScrollView>(
        find.descendant(
          of: find.byType(Day0TimelineView),
          matching: find.byType(SingleChildScrollView),
        ),
      );
      final sc = timelineScroll.controller!;
      sc.jumpTo(sc.position.maxScrollExtent);
      await tester.pumpAndSettle();

      final resizeEv = ctrl2.events.firstWhere(
        (e) => e.id == 'ev-e2e-overnight-resize',
      );
      ctrl2.openPeek(resizeEv, testDay);
      await tester.pumpAndSettle();

      final botHandle = find.byKey(
        const ValueKey('bot-handle-ev-e2e-overnight-resize'),
      );
      expect(botHandle, findsOneWidget);
      await tester.drag(botHandle, const Offset(0, 93));
      await tester.pumpAndSettle();

      final afterResizeMem = ctrl2.events
          .firstWhere((e) => e.id == 'ev-e2e-overnight-resize')
          .endMin;
      expect(afterResizeMem, greaterThan(24 * 60));

      // Reopen SQLite from disk (bypassing in-RAM FfiEngine) to prove both gestures persisted cleanly.
      ctrl2.flush();
      bridge.initDb(':memory:');
      bridge.initDb(tmpDb);
      final diskSnap = bridge.snapshot();
      final diskMovedStart = diskSnap.events
          .firstWhere((e) => e.id == 'ev-e2e-drag-target')
          .startMin;
      final diskResizedEnd = diskSnap.events
          .firstWhere((e) => e.id == 'ev-e2e-overnight-resize')
          .endMin;
      expect(diskMovedStart, equals(afterMoveMem));
      expect(diskResizedEnd, equals(afterResizeMem));
      expect(diskResizedEnd, greaterThan(24 * 60));

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 4. Full Matrix Zero-Overflow Sweep Across 360x640 & 390x844 Viewports ──
  testWidgets(
    'Full matrix zero-overflow sweep across 360x640 and 390x844 viewports',
    (tester) async {
      final libPath = _resolveLocalFfiLib();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);
      final tmpDir = Directory.systemTemp.createTempSync('day0_e2e_matrix_');
      final tmpDb = '${tmpDir.path}${Platform.pathSeparator}day0.db';
      final backupsDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}backups',
      )..createSync(recursive: true);

      final flutterErrors = <FlutterErrorDetails>[];
      final prevOnError = FlutterError.onError;
      FlutterError.onError = (details) {
        flutterErrors.add(details);
        prevOnError?.call(details);
      };

      final ctrl = Day0Controller(bridge: bridge);
      final weatherSvc = Day0WeatherService();
      final syncSvc = Day0SyncService();
      final updaterSvc = Day0UpdaterService();

      addTearDown(() async {
        FlutterError.onError = prevOnError;
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
        ctrl.dispose();
        weatherSvc.dispose();
        syncSvc.dispose();
        updaterSvc.dispose();
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        await _deleteTempDirReliably(tmpDir);
      });

      await ctrl.init(customDbPath: tmpDb);
      syncSvc.saveConfig(ctrl, BackupConfig(localDir: backupsDir.path));

      final today = ctrl.today;
      final todayIso = formatIsoDate(today);
      final tomorrowIso = formatIsoDate(today.add(const Duration(days: 1)));
      final weatherByDate = _mockSevenDayWeather(today);

      // Seed rich events (overnight, prep, striped, solidAccent, multi-day all-day) for dense UI stress.
      ctrl.applyEventBatch(
        upserts: [
          CalendarEvent(
            id: 'matrix-prep',
            title: '跨端发布评审会与兼容性验收',
            startDate: today,
            endDate: today,
            allDay: false,
            startMin: 9 * 60,
            endMin: 10 * 60 + 30,
            color: CalendarColor.coral,
            prepMins: 30,
            prepKind: PrepKind.drive,
            solidAccent: true,
          ),
          CalendarEvent(
            id: 'matrix-striped',
            title: '斜纹弹性专注时段',
            startDate: today,
            endDate: today,
            allDay: false,
            startMin: 13 * 60,
            endMin: 14 * 60 + 30,
            color: CalendarColor.teal,
            striped: true,
          ),
          CalendarEvent(
            id: 'matrix-overnight',
            title: '深夜版本发布窗口',
            startDate: today,
            endDate: today,
            allDay: false,
            startMin: 23 * 60,
            endMin: 26 * 60,
            color: CalendarColor.lavender,
            recurrence: Recurrence.weekly,
          ),
          CalendarEvent(
            id: 'matrix-allday-span',
            title: '移动端 v1.0 冲刺周',
            startDate: today,
            endDate: today.add(const Duration(days: 3)),
            allDay: true,
            startMin: 0,
            endMin: 0,
            color: CalendarColor.sun,
            solidAccent: true,
          ),
        ],
      );

      // Covering matrix hitting ALL 3 schemes × ALL 3 card styles × Light/Dark × zh/ja × sharp/timeBottom on BOTH viewports.
      const configs = [
        (
          scheme: Day0ColorScheme.day0,
          style: CardStyle.classic,
          dark: false,
          lang: AppLang.zh,
          sharp: false,
          timeBottom: false,
        ),
        (
          scheme: Day0ColorScheme.day0,
          style: CardStyle.solid,
          dark: true,
          lang: AppLang.ja,
          sharp: true,
          timeBottom: true,
        ),
        (
          scheme: Day0ColorScheme.apple,
          style: CardStyle.mixed,
          dark: false,
          lang: AppLang.ja,
          sharp: true,
          timeBottom: false,
        ),
        (
          scheme: Day0ColorScheme.apple,
          style: CardStyle.classic,
          dark: true,
          lang: AppLang.zh,
          sharp: false,
          timeBottom: true,
        ),
        (
          scheme: Day0ColorScheme.microsoft,
          style: CardStyle.solid,
          dark: false,
          lang: AppLang.zh,
          sharp: false,
          timeBottom: true,
        ),
        (
          scheme: Day0ColorScheme.microsoft,
          style: CardStyle.mixed,
          dark: true,
          lang: AppLang.ja,
          sharp: true,
          timeBottom: false,
        ),
      ];

      const viewports = [Size(360, 640), Size(390, 844)];
      tester.view.devicePixelRatio = 1.0;

      Future<void> pumpView(Widget child, {required bool dark}) async {
        await tester.pumpWidget(
          MaterialApp(
            theme: ThemeData(
              useMaterial3: true,
              brightness: dark ? Brightness.dark : Brightness.light,
            ),
            home: Scaffold(body: child),
          ),
        );
        await tester.pumpAndSettle();
      }

      for (var vIdx = 0; vIdx < viewports.length; vIdx++) {
        tester.view.physicalSize = viewports[vIdx];

        for (var cIdx = 0; cIdx < configs.length; cIdx++) {
          final cfg = configs[cIdx];
          ctrl.updatePrefs(
            ctrl.prefs.copyWith(
              colorScheme: cfg.scheme,
              cardStyle: cfg.style,
              darkMode: cfg.dark,
              lang: cfg.lang,
              dayEndHour: 28,
              sharpCardCorners: cfg.sharp,
              cardTimeAtBottom: cfg.timeBottom,
              weatherEnabled: true,
              monthDarkDays: {todayIso, tomorrowIso},
              dayIcons: {todayIso: 'plane'},
              monthTitleTwoLines: true,
              monthTimeAfterTitle: cIdx.isOdd,
            ),
          );
          final pal = Day0Palette.forTheme(cfg.dark, cfg.scheme);
          final txt = UiText(cfg.lang);

          // 1. Timeline 1-day & 7-day with weather
          ctrl.setTimelineZoom(days: 1, hourHeight: 62.0);
          await pumpView(
            Day0TimelineView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              weatherByDate: weatherByDate,
              onCreateAtSlot: (_, _, _) {},
            ),
            dark: cfg.dark,
          );

          ctrl.setTimelineZoom(days: 7, hourHeight: 28.0);
          await pumpView(
            Day0TimelineView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              weatherByDate: weatherByDate,
              onCreateAtSlot: (_, _, _) {},
            ),
            dark: cfg.dark,
          );

          // 2. Month View (Grid & Split) with weather, dark cell & day icon
          ctrl.setMonthSplitMode(false);
          await pumpView(
            Day0MonthView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              weatherByDate: weatherByDate,
              onZoomOutToYear: () {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
            dark: cfg.dark,
          );
          ctrl.setMonthSplitMode(true);
          await pumpView(
            Day0MonthView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              weatherByDate: weatherByDate,
              onZoomOutToYear: () {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
            dark: cfg.dark,
          );

          // 3. Year View
          await pumpView(
            Day0YearView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              year: today.year,
              weatherByDate: weatherByDate,
              onYearChanged: (_) {},
              onSelectMonth: (_, _) {},
              onOpenDayInTimeline: (_) {},
              onCreateEvent: (_) {},
              onEditEvent: (_) {},
            ),
            dark: cfg.dark,
          );

          // 4. List View with weather
          await pumpView(
            Day0ListView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              weatherByDate: weatherByDate,
            ),
            dark: cfg.dark,
          );

          // 5. Week Grid View (including expanded day)
          ctrl.setWeekCardSize(0, WeekCardSize.small);
          ctrl.setWeekCardSize(6, WeekCardSize.large);
          ctrl.setWeekGridMiniCalSlot(cfg.dark ? 3 : 0);
          await pumpView(
            Day0WeekGridView(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onCreateForDate: (_) {},
            ),
            dark: cfg.dark,
          );
          final monCard = find.byKey(const ValueKey('wg-day-1'));
          expect(monCard, findsOneWidget);
          await tester.ensureVisible(monCard);
          await tester.pumpAndSettle();
          await tester.tap(monCard);
          await tester.pumpAndSettle();
          expect(find.byIcon(Icons.close_rounded), findsAtLeastNWidgets(1));

          // 6. Expanded Peek Detail Sheet
          final firstTimed = ctrl.events.firstWhere((e) => !e.allDay);
          ctrl.openPeek(firstTimed, firstTimed.startDate, expanded: true);
          await pumpView(
            Day0PeekDetailSheet(
              controller: ctrl,
              pal: pal,
              txt: txt,
              onEdit: (_) {},
            ),
            dark: cfg.dark,
          );

          // 7. Composer Sheet (Event mode + inline wheel + Todo mode)
          await pumpView(
            Day0ComposerSheet(
              controller: ctrl,
              pal: pal,
              txt: txt,
              initialDate: today,
              initialStartMin: 600,
              initialEndMin: 660,
              initialNlQuery: cfg.lang == AppLang.zh
                  ? '周二上午 粗剪评审 1小时 提前30分钟准备'
                  : '火曜午前 レビュー 1時間 準備30分',
            ),
            dark: cfg.dark,
          );
          final startTimeBtn = find.text('10:00');
          expect(startTimeBtn, findsAtLeastNWidgets(1));
          await tester.ensureVisible(startTimeBtn.first);
          await tester.pumpAndSettle();
          await tester.tap(startTimeBtn.first);
          await tester.pumpAndSettle();
          expect(find.byKey(const ValueKey('wheel-1')), findsOneWidget);

          await pumpView(
            Day0ComposerSheet(
              key: const ValueKey('composer-todo-mode'),
              controller: ctrl,
              pal: pal,
              txt: txt,
              initialDate: today,
              initialStartMin: 600,
              initialEndMin: 660,
              initialTodoMode: true,
            ),
            dark: cfg.dark,
          );
          expect(find.byKey(const ValueKey('lead-todo')), findsOneWidget);

          // 8. Todo Sheet & Search Sheet
          await pumpView(
            Day0TodoSheet(controller: ctrl, pal: pal, txt: txt),
            dark: cfg.dark,
          );
          await pumpView(
            Day0SearchSheet(controller: ctrl, pal: pal, txt: txt),
            dark: cfg.dark,
          );

          // 9. Settings Sheet (root + Backup + iCal + What's New subpages)
          await pumpView(
            Align(
              alignment: Alignment.bottomCenter,
              child: Day0SettingsSheet(
                controller: ctrl,
                pal: pal,
                txt: txt,
                weatherService: weatherSvc,
                syncService: syncSvc,
                updaterService: updaterSvc,
              ),
            ),
            dark: cfg.dark,
          );
          for (final navKey in const [
            ValueKey('settings-nav-backup'),
            ValueKey('settings-nav-ics'),
            ValueKey('settings-nav-whats-new'),
          ]) {
            final row = find.byKey(navKey);
            await tester.ensureVisible(row);
            await tester.pumpAndSettle();
            await tester.tap(row);
            await tester.pumpAndSettle();
            final back = find.byKey(const ValueKey('settings-subpage-back'));
            expect(back, findsOneWidget);
            await tester.tap(back);
            await tester.pumpAndSettle();
          }

          // 10. Standalone Day0WhatsNewBody + View Options & Day Marker bottom sheets at 360x640 / 390x844
          await pumpView(
            SingleChildScrollView(
              padding: const EdgeInsets.all(16),
              child: Day0WhatsNewBody(
                controller: ctrl,
                updater: updaterSvc,
                standalone: true,
                onClose: () {},
              ),
            ),
            dark: cfg.dark,
          );
          if (cIdx == 0) {
            await pumpView(
              Builder(
                builder: (sheetCtx) => Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    GestureDetector(
                      key: const ValueKey('open-view-opts'),
                      behavior: HitTestBehavior.opaque,
                      onTap: () => showViewOptionsSheet(
                        sheetCtx,
                        controller: ctrl,
                        pal: pal,
                        txt: txt,
                        isYearView: false,
                      ),
                      child: const SizedBox(
                        width: 80,
                        height: 44,
                        child: Text('Opts'),
                      ),
                    ),
                    GestureDetector(
                      key: const ValueKey('open-day-marker'),
                      behavior: HitTestBehavior.opaque,
                      onTap: () => showDayMarkerSheet(
                        sheetCtx,
                        controller: ctrl,
                        day: today,
                        pal: pal,
                        txt: txt,
                        allowDarkCell: true,
                      ),
                      child: const SizedBox(
                        width: 80,
                        height: 44,
                        child: Text('Marker'),
                      ),
                    ),
                  ],
                ),
              ),
              dark: cfg.dark,
            );
            await tester.tap(find.byKey(const ValueKey('open-view-opts')));
            await tester.pumpAndSettle();
            expect(find.text(txt.viewOptions), findsOneWidget);
            Navigator.of(
              tester.element(find.byKey(const ValueKey('open-view-opts'))),
            ).pop();
            await tester.pumpAndSettle();

            await tester.tap(find.byKey(const ValueKey('open-day-marker')));
            await tester.pumpAndSettle();
            expect(
              find.text(pal.dark ? txt.lightCell : txt.darkCell),
              findsOneWidget,
            );
            Navigator.of(
              tester.element(find.byKey(const ValueKey('open-day-marker'))),
            ).pop();
            await tester.pumpAndSettle();
          }
        }
      }

      expect(
        flutterErrors,
        isEmpty,
        reason: flutterErrors.map((e) => e.exceptionAsString()).join('\n'),
      );
    },
  );

  // ── 5. L3 Screen Time 30d+365d Desktop<->Server<->Mobile E2E, p95 Latency & Compact Dock Persistence ──
  test(
    'L3 Screen Time 30d+365d Desktop<->Server<->Mobile E2E, p95 latency, preservation, optimistic lock & Compact Dock persistence',
    () async {
      // Verify pure-Dart FIPS 180-4 SHA-256 matches NIST test vectors.
      expect(
        _sha256Hex(utf8.encode('')),
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      );
      expect(
        _sha256Hex(utf8.encode('abc')),
        'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
      );

      final libPath = _resolveLocalFfiLib();
      final serverBin = _resolveLocalServerBin();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);

      final tmpDir = Directory.systemTemp.createTempSync('day0_e2e_st_l3_');
      final srvDir = Directory('${tmpDir.path}${Platform.pathSeparator}server')
        ..createSync(recursive: true);
      final mobileBackupsDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}mobile_backups',
      )..createSync(recursive: true);

      final desktopSeedDb =
          '${tmpDir.path}${Platform.pathSeparator}desktop_seed.db';
      final mobileDb = '${tmpDir.path}${Platform.pathSeparator}mobile_st.db';

      // Acquire an ephemeral free loopback port.
      final probeSocket = await ServerSocket.bind(
        InternetAddress.loopbackIPv4,
        0,
      );
      final port = probeSocket.port;
      await probeSocket.close();

      const bearerToken = 'l3-st-bearer-token-789';
      const icsToken = 'l3-st-ics-token-321';
      final serverUrl = 'http://127.0.0.1:$port';

      final serverLogs = <String>[];
      final proc = await Process.start(serverBin, [
        '--host',
        '127.0.0.1',
        '--port',
        '$port',
        '--data-dir',
        srvDir.path,
        '--token',
        bearerToken,
        '--ics-token',
        icsToken,
      ]);
      final stdoutSub = proc.stdout
          .transform(utf8.decoder)
          .listen(serverLogs.add);
      final stderrSub = proc.stderr
          .transform(utf8.decoder)
          .listen(serverLogs.add);

      final syncService = Day0SyncService();
      final activeCtrls = <Day0Controller>[];

      addTearDown(() async {
        for (final c in activeCtrls) {
          c.dispose();
        }
        syncService.dispose();
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        proc.kill();
        try {
          await proc.exitCode.timeout(const Duration(seconds: 3));
        } catch (_) {}
        await stdoutSub.cancel();
        await stderrSub.cancel();
        await _deleteTempDirReliably(tmpDir);
      });

      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      try {
        await _waitForServerHealth(serverUrl, serverLogs: serverLogs);

        final latestDate = DateTime(2026, 12, 25);
        final earliestDate = DateTime(
          latestDate.year,
          latestDate.month,
          latestDate.day - 364,
        );
        final weekStart = DateTime(
          latestDate.year,
          latestDate.month,
          latestDate.day - 6,
        );
        final sum42Start = DateTime(
          latestDate.year,
          latestDate.month,
          latestDate.day - 41,
        );

        // ── Step 1-2: Build Desktop BackupEnvelope + Realistic 30d+365d ScreenTimeSyncSnapshot ──
        final desktopCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(desktopCtrl);
        await desktopCtrl.init(customDbPath: desktopSeedDb);
        _clearAllStoreData(desktopCtrl);

        desktopCtrl.upsertEvent(
          CalendarEvent(
            id: 'ev-desktop-baseline',
            title: '跨端周例会',
            notes: 'Desktop baseline event',
            startDate: latestDate,
            endDate: latestDate,
            allDay: false,
            startMin: 10 * 60,
            endMin: 11 * 60,
            color: CalendarColor.sky,
          ),
          recordUndo: false,
        );
        expect(desktopCtrl.prefs.screenTimeEnabled, isTrue);

        final baseExport = bridge.backupExport(
          deviceName: 'Workstation-Win11',
          includeScreenTime: false,
        );
        final stSnapshotMap = _buildRealistic30d365dScreenTimeSnapshot(
          latestDate,
        );
        final stCanonicalJson = jsonEncode(stSnapshotMap);
        final stChecksum = _sha256Hex(utf8.encode(stCanonicalJson));

        final envMap = jsonDecode(baseExport.json) as Map<String, dynamic>;
        envMap['screen_time'] = stSnapshotMap;
        envMap['screen_time_checksum'] = stChecksum;
        final desktopBackupJson = jsonEncode(envMap);
        desktopCtrl.flush();

        // Verify Rust FFI backupInspect validates both calendar & Screen Time SHA-256 checksums.
        final inspectedRev1 = bridge.backupInspect(desktopBackupJson);
        expect(inspectedRev1.hasScreenTime, isTrue);
        expect(inspectedRev1.screenTimeDays, 365);
        expect(inspectedRev1.screenTimeChecksum, stChecksum);

        // ── Step 3: Verify 30d+365d Payload Size << 6.0 MB ──
        final payloadBytes = utf8.encode(desktopBackupJson).length;
        final payloadKb = payloadBytes / 1024.0;
        final payloadMb = payloadBytes / (1024.0 * 1024.0);
        debugPrint(
          '[L3 Screen Time Payload] 30d+365d .day0backup size = '
          '${payloadKb.toStringAsFixed(1)} KB '
          '(${payloadMb.toStringAsFixed(3)} MB, budget < 6.0 MB)',
        );
        expect(payloadBytes, lessThan(6 * 1024 * 1024));

        // ── Step 4: Optimistic Lock Upload (X-Expected-Head-Rev: 0 -> 201, stale 0 -> 409) ──
        final uploadUri = Uri.parse('$serverUrl/api/backups');
        final uploadResp1 = await _rawHttpRequest(
          method: 'POST',
          uri: uploadUri,
          headers: {
            HttpHeaders.authorizationHeader: 'Bearer $bearerToken',
            HttpHeaders.contentTypeHeader: 'application/json; charset=utf-8',
            'X-Expected-Head-Rev': '0',
          },
          body: desktopBackupJson,
        );
        expect(
          uploadResp1.statusCode,
          201,
          reason: 'Expected 201 on rev #1 upload, got: ${uploadResp1.body}',
        );
        final uploadJson1 =
            jsonDecode(uploadResp1.body) as Map<String, dynamic>;
        expect(uploadJson1['rev'], 1);
        expect(uploadJson1['screen_time_checksum'], stChecksum);

        final staleResp = await _rawHttpRequest(
          method: 'POST',
          uri: uploadUri,
          headers: {
            HttpHeaders.authorizationHeader: 'Bearer $bearerToken',
            HttpHeaders.contentTypeHeader: 'application/json; charset=utf-8',
            'X-Expected-Head-Rev': '0',
          },
          body: desktopBackupJson,
        );
        expect(
          staleResp.statusCode,
          409,
          reason:
              'Expected 409 Conflict on stale X-Expected-Head-Rev: 0, got: ${staleResp.body}',
        );
        final staleJson = jsonDecode(staleResp.body) as Map<String, dynamic>;
        expect(staleJson['head_rev'], 1);

        // ── Step 5: Mobile Pull rev #1, Verify Screen Time Reconstruction, Re-bucketing, i18n & FFI p95 ──
        final mobileCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(mobileCtrl);
        await mobileCtrl.init(customDbPath: mobileDb);
        _clearAllStoreData(mobileCtrl);
        expect(mobileCtrl.events, isEmpty);

        syncService.saveConfig(
          mobileCtrl,
          BackupConfig(
            localDir: mobileBackupsDir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Mobile-Pixel',
          ),
        );

        final pullRes = await syncService.syncWithServer(mobileCtrl);
        expect(pullRes.outcome, ServerSyncOutcome.pulled);
        expect(pullRes.rev, 1);

        final meta = mobileCtrl.stMeta();
        expect(meta, isNotNull);
        expect(meta!.hasData, isTrue);
        expect(meta.sourceDevice, 'Workstation-Win11');
        expect(meta.totalDays, 365);
        expect(meta.detailDays, 30);
        expect(meta.checksum, stChecksum);

        final day1List = mobileCtrl.stRangeDays(
          start: latestDate,
          end: latestDate,
          bucketMins: 15,
          mergeGapMins: 5,
          maxLanes: 4,
        );
        expect(day1List.length, 1);
        final day1 = day1List.single;
        expect(day1.hasDetail, isTrue);
        expect(day1.threads.length, 5);
        expect(day1.lanes.length, 4);
        final allLaneBlocks = day1.lanes.expand((l) => l).toList();
        expect(allLaneBlocks.isNotEmpty, isTrue);
        expect(allLaneBlocks.any((b) => b.sessionCount >= 2), isTrue);
        expect(allLaneBlocks.length, lessThan(40));
        expect(day1.awayGaps.length, 1);
        expect(day1.awayGaps.single.startMinF, closeTo(720.0, 0.1));
        expect(day1.awayGaps.single.endMinF, closeTo(780.0, 0.1));
        expect(day1.blocks.length, 32);
        expect(
          day1.blocks.any(
            (b) => b.apps.any(
              (a) =>
                  a.isBrowser && a.domains.any((d) => d.domain == 'github.com'),
            ),
          ),
          isTrue,
        );

        // Verify 30m and 60m re-bucketing reduce block count cleanly.
        final blocks30 = mobileCtrl
            .stRangeDays(
              start: latestDate,
              end: latestDate,
              bucketMins: 30,
              mergeGapMins: 5,
              maxLanes: 4,
            )
            .single
            .blocks;
        final blocks60 = mobileCtrl
            .stRangeDays(
              start: latestDate,
              end: latestDate,
              bucketMins: 60,
              mergeGapMins: 5,
              maxLanes: 4,
            )
            .single
            .blocks;
        expect(day1.blocks.length, greaterThan(blocks30.length));
        expect(blocks30.length, greaterThan(blocks60.length));
        expect(blocks60, isNotEmpty);

        // Verify switching lang to AppLang.ja localizes category names ('開発' etc.).
        mobileCtrl.updatePrefs(mobileCtrl.prefs.copyWith(lang: AppLang.ja));
        final jaMeta = mobileCtrl.stMeta()!;
        expect(
          jaMeta.categories.any((c) => c.id == 'development' && c.name == '開発'),
          isTrue,
        );
        expect(
          jaMeta.categories.any(
            (c) => c.id == 'browsing' && c.name == 'ブラウジング',
          ),
          isTrue,
        );
        final jaDay = mobileCtrl
            .stRangeDays(
              start: latestDate,
              end: latestDate,
              bucketMins: 15,
              mergeGapMins: 5,
              maxLanes: 4,
            )
            .single;
        expect(
          jaDay.categories.any((c) => c.id == 'development' && c.name == '開発'),
          isTrue,
        );
        expect(
          jaDay.blocks.any(
            (b) => b.dominantCatId == 'development' && b.dominantCatName == '開発',
          ),
          isTrue,
        );
        // Switch back to Zh and confirm cache invalidates back to '开发编程'.
        mobileCtrl.updatePrefs(mobileCtrl.prefs.copyWith(lang: AppLang.zh));
        expect(
          mobileCtrl.stMeta()!.categories.any(
            (c) => c.id == 'development' && c.name == '开发编程',
          ),
          isTrue,
        );

        // Verify 365d summaries return all 365 days.
        final sums365 = mobileCtrl.stSummaries(
          start: earliestDate,
          end: latestDate,
        );
        expect(sums365.length, 365);

        // Measure REAL Rust FFI + SQLite p95 latencies (direct bridge calls bypassing Dart cache).
        bridge.shrinkMemory();
        final cold1dSw = Stopwatch()..start();
        final cold1d = bridge.stRangeDays(
          startDate: latestDate,
          endDate: latestDate,
          bucketMins: 15,
          mergeGapMins: 5,
          maxLanes: 4,
          lang: AppLang.zh,
        );
        cold1dSw.stop();
        expect(cold1d.days.length, 1);
        final cold1dMs = cold1dSw.elapsedMicroseconds / 1000.0;

        final p95StDay1 = _measureP95Ms(() {
          final res = bridge.stRangeDays(
            startDate: latestDate,
            endDate: latestDate,
            bucketMins: 15,
            mergeGapMins: 5,
            maxLanes: 4,
            lang: AppLang.zh,
          );
          expect(res.days.length, 1);
        });

        bridge.shrinkMemory();
        final cold7dSw = Stopwatch()..start();
        final cold7d = bridge.stRangeDays(
          startDate: weekStart,
          endDate: latestDate,
          bucketMins: 30,
          mergeGapMins: 5,
          maxLanes: 4,
          lang: AppLang.zh,
        );
        cold7dSw.stop();
        expect(cold7d.days.length, 7);
        final cold7dMs = cold7dSw.elapsedMicroseconds / 1000.0;

        final p95StWeek7 = _measureP95Ms(() {
          final res = bridge.stRangeDays(
            startDate: weekStart,
            endDate: latestDate,
            bucketMins: 30,
            mergeGapMins: 5,
            maxLanes: 4,
            lang: AppLang.zh,
          );
          expect(res.days.length, 7);
        });

        final p95StSum42 = _measureP95Ms(() {
          final res = bridge.stSummaries(
            startDate: sum42Start,
            endDate: latestDate,
            lang: AppLang.zh,
          );
          expect(res.days.length, 42);
        });

        final p95StSum365 = _measureP95Ms(() {
          final res = bridge.stSummaries(
            startDate: earliestDate,
            endDate: latestDate,
            lang: AppLang.zh,
          );
          expect(res.days.length, 365);
        });

        debugPrint(
          '[L3 Screen Time FFI Perf] '
          'stRangeDays(1d) cold=${cold1dMs.toStringAsFixed(2)}ms p95=${p95StDay1.toStringAsFixed(2)}ms (<25ms, target <8ms) | '
          'stRangeDays(7d) cold=${cold7dMs.toStringAsFixed(2)}ms p95=${p95StWeek7.toStringAsFixed(2)}ms (<35ms) | '
          'stSummaries(42d) p95=${p95StSum42.toStringAsFixed(2)}ms (<20ms) | '
          'stSummaries(365d) p95=${p95StSum365.toStringAsFixed(2)}ms (<45ms)',
        );

        expect(p95StDay1, lessThan(25.0));
        expect(p95StWeek7, lessThan(35.0));
        expect(p95StSum42, lessThan(20.0));
        expect(p95StSum365, lessThan(45.0));

        // ── Step 6: Mobile Edit + Push Preserves Desktop Screen Time + .ics Isolation ──
        final srcBlock = day1.blocks.first;
        const convertedTitle = '深度架构复盘会议';
        mobileCtrl.upsertEvent(
          CalendarEvent(
            id: 'ev-st-converted-1',
            title: convertedTitle,
            notes: 'Converted from Screen Time block',
            startDate: srcBlock.date,
            endDate: srcBlock.date,
            allDay: false,
            startMin: srcBlock.startMin,
            endMin: srcBlock.endMin,
            color: srcBlock.suggestedColor,
          ),
          label: 'create',
        );
        expect(mobileCtrl.canUndo, isTrue);

        final pushRes = await syncService.syncWithServer(mobileCtrl);
        expect(pushRes.outcome, ServerSyncOutcome.pushed);
        expect(pushRes.rev, 2);

        final rev2Raw = await syncService.downloadLatestBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
        );
        final rev2Info = bridge.backupInspect(rev2Raw);
        expect(rev2Info.hasScreenTime, isTrue);
        expect(rev2Info.screenTimeDays, 365);
        expect(rev2Info.screenTimeChecksum, stChecksum);

        final icsResp = await _rawHttpRequest(
          method: 'GET',
          uri: Uri.parse('$serverUrl/api/ics/$icsToken/day0.ics'),
        );
        expect(icsResp.statusCode, 200);
        expect(icsResp.body, contains('BEGIN:VCALENDAR'));
        expect(icsResp.body, contains(convertedTitle));
        expect(icsResp.body, contains('跨端周例会'));
        // Zero Screen Time app/thread names leak into .ics feed.
        for (final forbidden in const [
          'VS Code',
          'Windows Terminal',
          'Google Chrome',
          'Claude Desktop',
          'PotPlayer',
          'CompactDockFigma',
          'YouTubeClips',
          'repo:day0-core',
          'Workstation-Win11',
        ]) {
          expect(
            icsResp.body,
            isNot(contains(forbidden)),
            reason: 'Screen Time token "$forbidden" leaked into .ics feed',
          );
        }

        // ── Step 7: Pure Calendar Replace Preserves Synced Screen Time ──
        final calOnlyExport = bridge.backupExport(
          deviceName: 'Mobile-CalOnly',
          includeScreenTime: false,
        );
        expect(calOnlyExport.hasScreenTime, isFalse);
        expect(calOnlyExport.screenTimeChecksum, isNull);
        expect(bridge.backupInspect(calOnlyExport.json).hasScreenTime, isFalse);

        mobileCtrl.backupRestore(
          raw: calOnlyExport.json,
          mode: RestoreMode.replace,
        );
        final metaAfterReplace = mobileCtrl.stMeta();
        expect(metaAfterReplace, isNotNull);
        expect(metaAfterReplace!.hasData, isTrue);
        expect(metaAfterReplace.totalDays, 365);
        expect(metaAfterReplace.detailDays, 30);
        expect(metaAfterReplace.checksum, stChecksum);

        // ── Step 8: Compact Dock + Screen Time Viewport Persistence + shrinkMemory + clearScreenTime ──
        mobileCtrl.setDockStyle(MobileDockStyle.compact);
        mobileCtrl.setStRange(ScreenTimeRange.week);
        mobileCtrl.setStMobileMaxLanes(5);
        mobileCtrl.flush();

        // Re-open the SAME DB from disk with a fresh Day0Controller.
        bridge.initDb(':memory:');
        final reopenedCtrl = Day0Controller(bridge: bridge);
        activeCtrls.add(reopenedCtrl);
        await reopenedCtrl.init(customDbPath: mobileDb);

        expect(reopenedCtrl.dockStyle, MobileDockStyle.compact);
        expect(reopenedCtrl.stRange, ScreenTimeRange.week);
        expect(reopenedCtrl.stMobileMaxLanes, 5);
        expect(reopenedCtrl.prefs.rawExtra.containsKey('dock_style'), isFalse);
        expect(reopenedCtrl.prefs.toJson().containsKey('dock_style'), isFalse);

        // shrinkMemory drops caches; lazy stMeta() reloads cleanly from SQLite.
        reopenedCtrl.shrinkMemory();
        final reloadedMeta = reopenedCtrl.stMeta();
        expect(reloadedMeta, isNotNull);
        expect(reloadedMeta!.hasData, isTrue);
        expect(reloadedMeta.sourceDevice, 'Workstation-Win11');
        expect(reloadedMeta.totalDays, 365);
        expect(reloadedMeta.detailDays, 30);
        expect(reloadedMeta.checksum, stChecksum);

        // clearScreenTime wipes SQLite Screen Time tables & increments screenTimeRev.
        final revBeforeClear = reopenedCtrl.screenTimeRev;
        reopenedCtrl.clearScreenTime();
        expect(reopenedCtrl.screenTimeRev, greaterThan(revBeforeClear));
        final clearedMeta = reopenedCtrl.stMeta();
        expect(clearedMeta, isNotNull);
        expect(clearedMeta!.hasData, isFalse);
        expect(clearedMeta.totalDays, 0);
        expect(clearedMeta.detailDays, 0);
      } finally {
        HttpOverrides.global = prevOverrides;
      }
    },
  );

  // ── 6. L3 Backup Server Cloud Revisions Time-Machine, Empty-Server head_rev=null, HTTP 409 Lock, Snapshot Delete & Auto-Sync ──
  test(
    'L3 Backup Server Cloud Revisions Time-Machine, Empty-Server head_rev=null, HTTP 409 Lock, Snapshot Delete & Auto-Sync',
    () async {
      final libPath = _resolveLocalFfiLib();
      final serverBin = _resolveLocalServerBin();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);

      final tmpDir = Directory.systemTemp.createTempSync(
        'day0_e2e_backup_upgrade_',
      );
      final srvDir = Directory('${tmpDir.path}${Platform.pathSeparator}server')
        ..createSync(recursive: true);
      final backupsDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}backups',
      )..createSync(recursive: true);
      final snapDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}snapshots',
      )..createSync(recursive: true);
      final outsideDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}outside',
      )..createSync(recursive: true);

      final clientADb = '${tmpDir.path}${Platform.pathSeparator}client_a.db';
      final clientBDb = '${tmpDir.path}${Platform.pathSeparator}client_b.db';

      // Acquire an ephemeral free loopback port.
      final probeSocket = await ServerSocket.bind(
        InternetAddress.loopbackIPv4,
        0,
      );
      final port = probeSocket.port;
      await probeSocket.close();

      const bearerToken = 'l3-backup-upgrade-token-999';
      final serverUrl = 'http://127.0.0.1:$port';

      final serverLogs = <String>[];
      final proc = await Process.start(serverBin, [
        '--host',
        '127.0.0.1',
        '--port',
        '$port',
        '--data-dir',
        srvDir.path,
        '--token',
        bearerToken,
      ]);
      final stdoutSub = proc.stdout
          .transform(utf8.decoder)
          .listen(serverLogs.add);
      final stderrSub = proc.stderr
          .transform(utf8.decoder)
          .listen(serverLogs.add);

      final activeSyncServices = <Day0SyncService>[];
      final activeCtrls = <Day0Controller>[];

      Day0SyncService makeSyncService() {
        final s = Day0SyncService();
        activeSyncServices.add(s);
        return s;
      }

      addTearDown(() async {
        for (final c in activeCtrls) {
          c.dispose();
        }
        for (final s in activeSyncServices) {
          s.dispose();
        }
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        proc.kill();
        try {
          await proc.exitCode.timeout(const Duration(seconds: 3));
        } catch (_) {}
        await stdoutSub.cancel();
        await stderrSub.cancel();
        await _deleteTempDirReliably(tmpDir);
      });

      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      try {
        await _waitForServerHealth(serverUrl, serverLogs: serverLogs);

        final syncService = makeSyncService();
        final baseDay = DateTime(2026, 12, 25);

        // ── Step 1: Empty server (head_rev: null) -> testServerConnection ok & headRev == 0, push rev #1 ──
        final emptyIndexResp = await _rawHttpRequest(
          method: 'GET',
          uri: Uri.parse('$serverUrl/api/backups'),
          headers: {HttpHeaders.authorizationHeader: 'Bearer $bearerToken'},
        );
        expect(emptyIndexResp.statusCode, 200);
        final emptyIndexJson =
            jsonDecode(emptyIndexResp.body) as Map<String, dynamic>;
        expect(emptyIndexJson['head_rev'], isNull);
        expect(emptyIndexJson['revisions'], isEmpty);

        final connRes = await syncService.testServerConnection(
          serverUrl: serverUrl,
          token: bearerToken,
          lang: AppLang.zh,
        );
        expect(connRes.ok, isTrue);
        expect(connRes.headRev, 0);

        final ctrlA = Day0Controller(bridge: bridge);
        activeCtrls.add(ctrlA);
        await ctrlA.init(customDbPath: clientADb);
        _clearAllStoreData(ctrlA);

        ctrlA.upsertEvent(
          CalendarEvent(
            id: 'ev-rev-1',
            title: 'Rev1 Baseline Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 9 * 60,
            endMin: 10 * 60,
            color: CalendarColor.sky,
          ),
          recordUndo: false,
        );
        syncService.saveConfig(
          ctrlA,
          BackupConfig(
            localDir: backupsDir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Mobile-Alpha',
          ),
        );

        final push1 = await syncService.syncWithServer(ctrlA);
        expect(push1.outcome, ServerSyncOutcome.pushed);
        expect(push1.rev, 1);

        // ── Step 2: Second event change -> push rev #2 via syncWithServer ──
        ctrlA.upsertEvent(
          CalendarEvent(
            id: 'ev-rev-2',
            title: 'Rev2 Second Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 11 * 60,
            endMin: 12 * 60,
            color: CalendarColor.mint,
          ),
          recordUndo: false,
        );
        final push2 = await syncService.syncWithServer(ctrlA);
        expect(push2.outcome, ServerSyncOutcome.pushed);
        expect(push2.rev, 2);

        // ── Step 3: listServerRevisions returns headRev == 2 & 2 accurate entries ──
        final listRes = await syncService.listServerRevisions(ctrlA);
        expect(listRes.headRev, 2);
        expect(listRes.revisions.length, 2);
        expect(syncService.remoteHeadRev, 2);
        expect(syncService.remoteRevisions.length, 2);

        final rev1Entry = listRes.revisions.firstWhere((r) => r.rev == 1);
        final rev2Entry = listRes.revisions.firstWhere((r) => r.rev == 2);
        expect(rev1Entry.eventsCount, 1);
        expect(rev1Entry.sizeBytes, greaterThan(0));
        expect(rev1Entry.deviceName, 'Mobile-Alpha');
        expect(rev2Entry.eventsCount, 2);
        expect(rev2Entry.sizeBytes, greaterThan(0));
        expect(rev2Entry.deviceName, 'Mobile-Alpha');

        // ── Step 4: fetchAndInspectServerRevision(ctrlA, 1) matches rev #1 ──
        final inspected1 = await syncService.fetchAndInspectServerRevision(
          ctrlA,
          1,
        );
        expect(inspected1.rev, 1);
        expect(inspected1.name, 'Rev #1');
        expect(inspected1.info.eventsCount, 1);
        expect(inspected1.info.deviceName, 'Mobile-Alpha');

        // ── Step 5: promoteServerRevision(ctrlA, 1) -> headRev == 1 ──
        final promotedHead = await syncService.promoteServerRevision(ctrlA, 1);
        expect(promotedHead, 1);
        expect(syncService.remoteHeadRev, 1);

        final afterPromote = await syncService.listServerRevisions(ctrlA);
        expect(afterPromote.headRev, 1);
        expect(afterPromote.revisions.length, 2);

        // Flush Client A (currently synced at lastRemoteRev == 2) before preparing concurrent Client B payloads.
        ctrlA.flush();

        // ── Step 6: HTTP 409 Optimistic Lock & Non-Clobbering Stale Client Protection ──
        final ctrlB = Day0Controller(bridge: bridge);
        activeCtrls.add(ctrlB);
        await ctrlB.init(customDbPath: clientBDb);
        _clearAllStoreData(ctrlB);
        ctrlB.upsertEvent(
          CalendarEvent(
            id: 'ev-remote-rev3',
            title: 'Remote Rev3 Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 14 * 60,
            endMin: 15 * 60,
            color: CalendarColor.coral,
          ),
          recordUndo: false,
        );
        final rev3Payload = bridge.backupExport(deviceName: 'Desktop-Beta');

        // Prepare rev #4 concurrent payload and rev #6 auto-sync payload while Client B DB is open.
        ctrlB.upsertEvent(
          CalendarEvent(
            id: 'ev-remote-rev4',
            title: 'Concurrent Rev4 Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 16 * 60,
            endMin: 17 * 60,
            color: CalendarColor.amber,
          ),
          recordUndo: false,
        );
        final rev4Payload = bridge.backupExport(deviceName: 'Desktop-Beta');

        ctrlB.upsertEvent(
          CalendarEvent(
            id: 'ev-remote-autosync',
            title: 'Auto-Sync Remote Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 18 * 60,
            endMin: 19 * 60,
            color: CalendarColor.lavender,
          ),
          recordUndo: false,
        );
        final autoSyncRemotePayload = bridge.backupExport(
          deviceName: 'Desktop-Beta',
        );
        ctrlB.flush();

        // Direct push with expectedHeadRev: 1 -> succeeds as rev #3.
        final rev3 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev3Payload.json,
          expectedHeadRev: 1,
        );
        expect(rev3, 3);

        // Repeat push with stale expectedHeadRev: 1 -> HTTP 409 throws cleanly with remote head #3.
        Object? lockErr;
        try {
          await syncService.uploadBackupJson(
            serverUrl: serverUrl,
            token: bearerToken,
            bodyJson: rev3Payload.json,
            expectedHeadRev: 1,
          );
        } catch (e) {
          lockErr = e;
        }
        expect(lockErr, isNotNull);
        expect(syncService.formatError(lockErr!, AppLang.zh), contains('#3'));

        // Reopen stale Client A (still at lastRemoteRev == 2) with an exact-same-time (14:00-15:00) competing edit
        // -> Decision B detects genuine exact-time collision with rev #3's 'Remote Rev3 Event' and never clobbers rev #3.
        final ctrlA2 = Day0Controller(bridge: bridge);
        activeCtrls.add(ctrlA2);
        await ctrlA2.init(customDbPath: clientADb);
        expect(syncService.loadConfig(ctrlA2).lastRemoteRev, 2);

        ctrlA2.upsertEvent(
          CalendarEvent(
            id: 'ev-stale-local',
            title: 'Stale Client Offline Edit',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 14 * 60,
            endMin: 15 * 60,
            color: CalendarColor.teal,
          ),
          recordUndo: false,
        );

        final staleSyncRes = await syncService.syncWithServer(ctrlA2);
        expect(staleSyncRes.outcome, ServerSyncOutcome.conflict);
        expect(staleSyncRes.conflict, isNotNull);
        expect(staleSyncRes.conflict!.remoteRev, 3);
        expect(staleSyncRes.conflict!.diff, isNotNull);
        expect(staleSyncRes.conflict!.diff!.canAutoMerge, isFalse);
        expect(
          staleSyncRes.conflict!.diff!.eventConflicts.any(
            (c) => c.kind == EventConflictKind.exactTimeCollision,
          ),
          isTrue,
        );

        // Concurrent push advances server head 3 -> 4 before user confirms overwrite.
        final rev4 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev4Payload.json,
          expectedHeadRev: 3,
        );
        expect(rev4, 4);

        // resolveConflictOverwriteServer sends stale expectedHeadRev=3 -> HTTP 409 protects rev #4 and surfaces fresh conflict at #4!
        final staleOverwriteRes = await syncService
            .resolveConflictOverwriteServer(ctrlA2);
        expect(staleOverwriteRes.outcome, ServerSyncOutcome.conflict);
        expect(staleOverwriteRes.conflict, isNotNull);
        expect(staleOverwriteRes.conflict!.remoteRev, 4);
        expect(staleOverwriteRes.conflict!.diff, isNotNull);
        expect(
          staleOverwriteRes.conflict!.diff!.eventConflicts.any(
            (c) => c.kind == EventConflictKind.exactTimeCollision,
          ),
          isTrue,
        );

        final listAfterStaleOverwrite = await syncService.listServerRevisions(
          ctrlA2,
        );
        expect(listAfterStaleOverwrite.headRev, 4);

        // Retry overwrite with updated pendingConflict (expectedHeadRev == 4) -> succeeds cleanly as rev #5.
        final cleanOverwriteRes = await syncService
            .resolveConflictOverwriteServer(ctrlA2);
        expect(cleanOverwriteRes.outcome, ServerSyncOutcome.pushed);
        expect(cleanOverwriteRes.rev, 5);
        expect(syncService.loadConfig(ctrlA2).lastRemoteRev, 5);

        // ── Step 7: deleteLocalSnapshot removes valid snapshot & rejects outside-directory paths ──
        final cfgForSnap = syncService.loadConfig(ctrlA2);
        syncService.saveConfig(
          ctrlA2,
          cfgForSnap.copyWith(localDir: snapDir.path),
        );
        expect(await syncService.refreshLocalSnapshots(ctrlA2), isEmpty);

        final snap1 = await syncService.createLocalSnapshot(ctrlA2);
        final snap2 = await syncService.createLocalSnapshot(ctrlA2);
        expect(snap1, isNotNull);
        expect(snap2, isNotNull);
        expect(snap1!.filename, isNot(equals(snap2!.filename)));
        expect(syncService.localSnapshots.length, 2);

        final deletedSnap1 = await syncService.deleteLocalSnapshot(
          ctrlA2,
          snap1,
        );
        expect(deletedSnap1, isTrue);
        expect(File(snap1.path).existsSync(), isFalse);
        expect(File(snap2.path).existsSync(), isTrue);
        expect(syncService.localSnapshots.length, 1);

        // Outside-directory path & parent-traversal path must both be safely rejected.
        final outsideFile = File(
          '${outsideDir.path}${Platform.pathSeparator}outside-secret.day0backup',
        )..writeAsStringSync('{"sentinel":"keep-me"}');
        final outsideEntry = LocalSnapshotEntry(
          path: outsideFile.path,
          filename: 'outside-secret.day0backup',
          createdAtUtc: DateTime.now().toUtc(),
          eventsCount: 0,
          todosCount: 0,
          isSafety: false,
        );
        expect(
          await syncService.deleteLocalSnapshot(ctrlA2, outsideEntry),
          isFalse,
        );
        expect(outsideFile.existsSync(), isTrue);
        expect(outsideFile.readAsStringSync(), '{"sentinel":"keep-me"}');

        final traversalEntry = LocalSnapshotEntry(
          path:
              '${snapDir.path}${Platform.pathSeparator}..${Platform.pathSeparator}outside${Platform.pathSeparator}outside-secret.day0backup',
          filename: 'outside-secret.day0backup',
          createdAtUtc: DateTime.now().toUtc(),
          eventsCount: 0,
          todosCount: 0,
          isSafety: false,
        );
        expect(
          await syncService.deleteLocalSnapshot(ctrlA2, traversalEntry),
          isFalse,
        );
        expect(outsideFile.existsSync(), isTrue);
        expect(syncService.localSnapshots.length, 1);

        // ── Step 8: runAutoSyncIfNeeded non-destructive checks & clean auto-pull ──
        final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
        final baseAutoCfg = syncService.loadConfig(ctrlA2);
        syncService.saveConfig(
          ctrlA2,
          baseAutoCfg.copyWith(
            autoEnabled: true,
            interval: BackupInterval.hourly,
            lastRemoteBackupTs: nowSec,
          ),
        );

        final autoSync1 = makeSyncService();
        // 8a. Interval not elapsed -> returns false without syncing.
        expect(await autoSync1.runAutoSyncIfNeeded(ctrlA2), isFalse);

        // 8b. Interval elapsed, remote unchanged -> up-to-date, returns false.
        syncService.saveConfig(
          ctrlA2,
          syncService
              .loadConfig(ctrlA2)
              .copyWith(lastRemoteBackupTs: nowSec - 7200),
        );
        expect(await autoSync1.runAutoSyncIfNeeded(ctrlA2), isFalse);
        expect(syncService.loadConfig(ctrlA2).lastRemoteRev, 5);

        // 8c. Remote advances to rev #6 while local is clean -> auto-pulls cleanly & returns true!
        final rev6 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: autoSyncRemotePayload.json,
          expectedHeadRev: 5,
        );
        expect(rev6, 6);

        final autoSync2 = makeSyncService();
        final autoPulled = await autoSync2.runAutoSyncIfNeeded(ctrlA2);
        expect(autoPulled, isTrue);
        expect(autoSync2.loadConfig(ctrlA2).lastRemoteRev, 6);
        expect(
          ctrlA2.events.any((e) => e.title == 'Auto-Sync Remote Event'),
          isTrue,
        );
        // Immediately running again returns false (interval not elapsed + already up to date).
        expect(await autoSync2.runAutoSyncIfNeeded(ctrlA2), isFalse);

        // 8d. Genuine conflicting local edit (edits ev-remote-autosync which rev #7 deleted) + unrelated local event
        //     -> non-destructive (returns false, preserves local edits & surfaces conflict with populated SyncDiffReport).
        final autoSyncEv = ctrlA2.events.firstWhere(
          (e) => e.id == 'ev-remote-autosync',
        );
        ctrlA2.upsertEvent(
          autoSyncEv.copyWith(title: 'Auto-Sync Local Edit'),
          recordUndo: false,
        );
        ctrlA2.upsertEvent(
          CalendarEvent(
            id: 'ev-local-preserved',
            title: 'Preserved Unsynced Local Event',
            startDate: baseDay,
            endDate: baseDay,
            allDay: false,
            startMin: 20 * 60,
            endMin: 21 * 60,
            color: CalendarColor.rose,
          ),
          recordUndo: false,
        );
        final rev7 = await syncService.uploadBackupJson(
          serverUrl: serverUrl,
          token: bearerToken,
          bodyJson: rev3Payload.json,
          expectedHeadRev: 6,
        );
        expect(rev7, 7);

        syncService.saveConfig(
          ctrlA2,
          syncService
              .loadConfig(ctrlA2)
              .copyWith(lastRemoteBackupTs: nowSec - 7200),
        );
        final autoSync3 = makeSyncService();
        expect(await autoSync3.runAutoSyncIfNeeded(ctrlA2), isFalse);
        expect(autoSync3.pendingConflict, isNotNull);
        expect(autoSync3.pendingConflict!.remoteRev, 7);
        expect(autoSync3.pendingConflict!.diff, isNotNull);
        expect(autoSync3.pendingConflict!.diff!.canAutoMerge, isFalse);
        expect(
          autoSync3.pendingConflict!.diff!.eventConflicts.any(
            (c) => c.kind == EventConflictKind.editDelete,
          ),
          isTrue,
        );
        expect(
          ctrlA2.events.any((e) => e.title == 'Preserved Unsynced Local Event'),
          isTrue,
        );
      } finally {
        HttpOverrides.global = prevOverrides;
      }
    },
  );

  // ── 7. L3 Sync Freshness, Decision-A 3-Way Auto-Merge, Decision-B Visual Conflicts & Per-Item Resolution ──
  test(
    'L3 Sync Freshness, Decision-A 3-Way Auto-Merge, Decision-B Exact-Same-Time Conflict & Per-Item Visual Resolution',
    () async {
      final libPath = _resolveLocalFfiLib();
      final serverBin = _resolveLocalServerBin();
      final bridge = Day0Bridge.open(customLibraryPath: libPath);

      final tmpDir = Directory.systemTemp.createTempSync('day0_l3_sync_diff_');
      final srvDir = Directory('${tmpDir.path}${Platform.pathSeparator}srv')
        ..createSync(recursive: true);
      final backupsADir =
          Directory('${tmpDir.path}${Platform.pathSeparator}backups_a')
            ..createSync(recursive: true);
      final backupsBDir =
          Directory('${tmpDir.path}${Platform.pathSeparator}backups_b')
            ..createSync(recursive: true);
      final deviceADb =
          '${tmpDir.path}${Platform.pathSeparator}device_a_desktop.db';
      final deviceBDb =
          '${tmpDir.path}${Platform.pathSeparator}device_b_mobile.db';

      final probe = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
      final port = probe.port;
      await probe.close();

      const bearerToken = 'day0-l3-3way-sync-token-2026';
      final serverUrl = 'http://127.0.0.1:$port';

      final serverLogs = <String>[];
      final proc = await Process.start(serverBin, [
        '--host',
        '127.0.0.1',
        '--port',
        '$port',
        '--data-dir',
        srvDir.path,
        '--token',
        bearerToken,
      ]);
      final stdoutSub = proc.stdout
          .transform(utf8.decoder)
          .listen(serverLogs.add);
      final stderrSub = proc.stderr
          .transform(utf8.decoder)
          .listen(serverLogs.add);

      final activeCtrls = <Day0Controller>[];
      final syncA = Day0SyncService();
      final syncB = Day0SyncService();
      Day0Controller? currentCtrl;

      Future<Day0Controller> openDevice(String dbPath) async {
        currentCtrl?.flush();
        final ctrl = Day0Controller(bridge: bridge);
        activeCtrls.add(ctrl);
        await ctrl.init(customDbPath: dbPath);
        currentCtrl = ctrl;
        return ctrl;
      }

      List<String> canonicalEvents(Day0Controller ctrl) {
        final lines = ctrl.events
            .map(
              (e) =>
                  '${e.id}|${e.title}|${formatIsoDate(e.startDate)}|${formatIsoDate(e.endDate)}|${e.allDay}|${e.startMin}|${e.endMin}',
            )
            .toList();
        lines.sort();
        return lines;
      }

      addTearDown(() async {
        currentCtrl?.flush();
        for (final c in activeCtrls) {
          c.dispose();
        }
        syncA.dispose();
        syncB.dispose();
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        proc.kill();
        try {
          await proc.exitCode.timeout(const Duration(seconds: 3));
        } catch (_) {}
        await stdoutSub.cancel();
        await stderrSub.cancel();
        await _deleteTempDirReliably(tmpDir);
      });

      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      try {
        await _waitForServerHealth(serverUrl, serverLogs: serverLogs);

        final day1 = DateTime(2026, 12, 25);
        final day2 = DateTime(2026, 12, 26);
        final day3 = DateTime(2026, 12, 27);
        final day4 = DateTime(2026, 12, 28);

        // ── Step 1 (Sync Baseline): Device A seeds baseline & pushes Rev #1; Device B silently pulls via freshness check ──
        var deviceA = await openDevice(deviceADb);
        _clearAllStoreData(deviceA);
        syncA.saveConfig(
          deviceA,
          BackupConfig(
            localDir: backupsADir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'MacBook-Pro',
          ),
        );
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-shared',
            title: '架构评审',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 10 * 60,
            endMin: 11 * 60,
            color: CalendarColor.sky,
          ),
          recordUndo: false,
        );
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-to-delete',
            title: '旧同步例会',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 9 * 60,
            endMin: 9 * 60 + 30,
            color: CalendarColor.slate,
          ),
          recordUndo: false,
        );
        final push1 = await syncA.syncWithServer(deviceA);
        expect(push1.outcome, ServerSyncOutcome.pushed);
        expect(push1.rev, 1);

        var deviceB = await openDevice(deviceBDb);
        _clearAllStoreData(deviceB);
        syncB.saveConfig(
          deviceB,
          BackupConfig(
            localDir: backupsBDir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Pixel-Phone',
          ),
        );

        final bPulled1 = await syncB.checkServerFreshnessIfNeeded(
          deviceB,
          force: true,
        );
        expect(bPulled1, isTrue);
        expect(syncB.loadConfig(deviceB).lastRemoteRev, 1);
        expect(deviceB.events.any((e) => e.id == 'ev-shared'), isTrue);
        expect(deviceB.events.any((e) => e.id == 'ev-to-delete'), isTrue);
        // Immediate repeat freshness check returns false (cooldown + already up to date).
        expect(await syncB.checkServerFreshnessIfNeeded(deviceB), isFalse);
        expect(
          await syncB.checkServerFreshnessIfNeeded(deviceB, force: true),
          isFalse,
        );

        // ── Step 2 (Decision A Clean 3-Way Auto-Merge + True 3-Way Delete + Non-Exact Overlap Zero False-Alarm) ──
        deviceA = await openDevice(deviceADb);
        expect(syncA.loadConfig(deviceA).lastRemoteRev, 1);
        deviceA.deleteEvent('ev-to-delete', recordUndo: false);
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-a-morning',
            title: '晨会',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 8 * 60,
            endMin: 8 * 60 + 30,
            color: CalendarColor.mint,
          ),
          recordUndo: false,
        );
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-a-overlap',
            title: '设计走查',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 14 * 60,
            endMin: 15 * 60,
            color: CalendarColor.lavender,
          ),
          recordUndo: false,
        );
        final push2 = await syncA.syncWithServer(deviceA);
        expect(push2.outcome, ServerSyncOutcome.pushed);
        expect(push2.rev, 2);

        deviceB = await openDevice(deviceBDb);
        expect(syncB.loadConfig(deviceB).lastRemoteRev, 1);
        deviceB.upsertEvent(
          CalendarEvent(
            id: 'ev-b-evening',
            title: '晚间阅读',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 20 * 60,
            endMin: 21 * 60,
            color: CalendarColor.teal,
          ),
          recordUndo: false,
        );
        // Overlaps ev-a-overlap (14:00-15:00) partially, NOT exact same start/end time -> Decision B must NOT false-alarm!
        deviceB.upsertEvent(
          CalendarEvent(
            id: 'ev-b-overlap',
            title: '产品同步',
            startDate: day1,
            endDate: day1,
            allDay: false,
            startMin: 14 * 60 + 30,
            endMin: 15 * 60 + 30,
            color: CalendarColor.coral,
          ),
          recordUndo: false,
        );

        final autoMergeRes = await syncB.syncWithServer(deviceB);
        expect(autoMergeRes.outcome, ServerSyncOutcome.pushed);
        expect(autoMergeRes.rev, 3);
        expect(autoMergeRes.conflict, isNull);
        expect(syncB.pendingConflict, isNull);
        expect(syncB.conflictBannerVisible, isFalse);
        expect(syncB.loadConfig(deviceB).lastRemoteRev, 3);
        // True 3-way delete: ev-to-delete MUST stay deleted (never resurrected!).
        expect(deviceB.events.any((e) => e.id == 'ev-to-delete'), isFalse);
        for (final id in const [
          'ev-shared',
          'ev-a-morning',
          'ev-a-overlap',
          'ev-b-evening',
          'ev-b-overlap',
        ]) {
          expect(
            deviceB.events.any((e) => e.id == id),
            isTrue,
            reason: 'Expected $id to survive Decision-A auto-merge on Device B',
          );
        }

        // Device A silently pulls Rev #3 via freshness check -> both sides share Rev #3 baseline.
        deviceA = await openDevice(deviceADb);
        final aPulled3 = await syncA.checkServerFreshnessIfNeeded(
          deviceA,
          force: true,
        );
        expect(aPulled3, isTrue);
        expect(syncA.loadConfig(deviceA).lastRemoteRev, 3);
        expect(deviceA.events.any((e) => e.id == 'ev-to-delete'), isFalse);
        for (final id in const [
          'ev-shared',
          'ev-a-morning',
          'ev-a-overlap',
          'ev-b-evening',
          'ev-b-overlap',
        ]) {
          expect(
            deviceA.events.any((e) => e.id == id),
            isTrue,
            reason: 'Expected $id to exist on Device A after Rev #3 freshness pull',
          );
        }

        // ── Step 3 (Decision B Exact-Same-Time Collision + Duplicate + BothModified + EditDelete) ──
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-slot-a',
            title: '项目季度复盘',
            startDate: day2,
            endDate: day2,
            allDay: false,
            startMin: 14 * 60,
            endMin: 15 * 60,
            color: CalendarColor.sky,
          ),
          recordUndo: false,
        );
        deviceA.upsertEvent(
          CalendarEvent(
            id: 'ev-dup-a',
            title: '牙医复诊',
            startDate: day3,
            endDate: day3,
            allDay: false,
            startMin: 11 * 60,
            endMin: 12 * 60,
            color: CalendarColor.mint,
          ),
          recordUndo: false,
        );
        final sharedA = deviceA.events.firstWhere((e) => e.id == 'ev-shared');
        deviceA.upsertEvent(
          sharedA.copyWith(title: '架构评审（Mac）'),
          recordUndo: false,
        );
        deviceA.deleteEvent('ev-a-morning', recordUndo: false);

        final push4 = await syncA.syncWithServer(deviceA);
        expect(push4.outcome, ServerSyncOutcome.pushed);
        expect(push4.rev, 4);

        deviceB = await openDevice(deviceBDb);
        expect(syncB.loadConfig(deviceB).lastRemoteRev, 3);
        deviceB.upsertEvent(
          CalendarEvent(
            id: 'ev-slot-b',
            title: '客户访谈',
            startDate: day2,
            endDate: day2,
            allDay: false,
            startMin: 14 * 60,
            endMin: 15 * 60,
            color: CalendarColor.coral,
          ),
          recordUndo: false,
        );
        deviceB.upsertEvent(
          CalendarEvent(
            id: 'ev-dup-b',
            title: '牙医复诊',
            startDate: day3,
            endDate: day3,
            allDay: false,
            startMin: 11 * 60,
            endMin: 12 * 60,
            color: CalendarColor.amber,
          ),
          recordUndo: false,
        );
        final sharedB = deviceB.events.firstWhere((e) => e.id == 'ev-shared');
        deviceB.upsertEvent(
          sharedB.copyWith(title: '架构评审（Phone）'),
          recordUndo: false,
        );
        final morningB = deviceB.events.firstWhere(
          (e) => e.id == 'ev-a-morning',
        );
        deviceB.upsertEvent(
          morningB.copyWith(title: '晨会更新'),
          recordUndo: false,
        );
        deviceB.upsertEvent(
          CalendarEvent(
            id: 'ev-b-safe',
            title: '健身',
            startDate: day4,
            endDate: day4,
            allDay: false,
            startMin: 18 * 60,
            endMin: 19 * 60,
            color: CalendarColor.teal,
          ),
          recordUndo: false,
        );

        final conflictRes = await syncB.syncWithServer(deviceB);
        expect(conflictRes.outcome, ServerSyncOutcome.conflict);
        expect(conflictRes.conflict, isNotNull);
        expect(conflictRes.conflict!.remoteRev, 4);
        expect(syncB.pendingConflict, isNotNull);
        expect(syncB.conflictBannerVisible, isTrue);

        final diff = conflictRes.conflict!.diff!;
        expect(diff.hasBase, isTrue);
        expect(diff.remoteRolledBack, isFalse);
        expect(diff.canAutoMerge, isFalse);
        expect(diff.remoteDevice, 'MacBook-Pro');
        expect(diff.eventConflicts.length, 4);
        expect(diff.summary.conflictsCount, 4);

        final slotConflict = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.exactTimeCollision,
        );
        expect(slotConflict.defaultChoice, ConflictResolutionChoice.keepBoth);
        expect(slotConflict.local?.id, 'ev-slot-b');
        expect(slotConflict.local?.title, '客户访谈');
        expect(slotConflict.remote?.id, 'ev-slot-a');
        expect(slotConflict.remote?.title, '项目季度复盘');

        final dupConflict = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.duplicateEvent,
        );
        expect(
          dupConflict.defaultChoice,
          anyOf(
            ConflictResolutionChoice.keepRemote,
            ConflictResolutionChoice.keepLocal,
          ),
        );
        expect(
          dupConflict.defaultChoice,
          isNot(ConflictResolutionChoice.keepBoth),
        );
        expect(dupConflict.local?.id, 'ev-dup-b');
        expect(dupConflict.remote?.id, 'ev-dup-a');
        expect(dupConflict.local?.title, '牙医复诊');
        expect(dupConflict.remote?.title, '牙医复诊');

        final bothModConflict = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.bothModified,
        );
        expect(bothModConflict.local?.id, 'ev-shared');
        expect(bothModConflict.local?.title, '架构评审（Phone）');
        expect(bothModConflict.remote?.id, 'ev-shared');
        expect(bothModConflict.remote?.title, '架构评审（Mac）');
        expect(bothModConflict.changedFields, contains('title'));

        final editDelConflict = diff.eventConflicts.firstWhere(
          (c) => c.kind == EventConflictKind.editDelete,
        );
        expect(editDelConflict.local?.id, 'ev-a-morning');
        expect(editDelConflict.local?.title, '晨会更新');
        expect(editDelConflict.remote, isNull);

        expect(
          diff.safeChanges.any(
            (sc) =>
                sc.side == SyncSide.local &&
                sc.action == SafeChangeAction.added &&
                sc.event?.id == 'ev-b-safe' &&
                sc.event?.title == '健身',
          ),
          isTrue,
        );

        // ── Step 4 (Per-Item Resolution via resolveConflictWithRequest & Cross-Device Convergence) ──
        final resolvedRes = await syncB.resolveConflictWithRequest(
          deviceB,
          conflictRes.conflict!,
          ConflictResolutionRequest(
            choices: {
              slotConflict.conflictId: ConflictResolutionChoice.keepBoth,
              dupConflict.conflictId: ConflictResolutionChoice.keepRemote,
              bothModConflict.conflictId: ConflictResolutionChoice.keepLocal,
              editDelConflict.conflictId: ConflictResolutionChoice.keepLocal,
            },
          ),
        );
        expect(resolvedRes.outcome, ServerSyncOutcome.pushed);
        expect(resolvedRes.rev, 5);
        expect(syncB.pendingConflict, isNull);
        expect(syncB.conflictBannerVisible, isFalse);
        expect(syncB.loadConfig(deviceB).lastRemoteRev, 5);

        // Both exact-same-time events kept.
        expect(
          deviceB.events.any(
            (e) => e.id == 'ev-slot-a' && e.title == '项目季度复盘',
          ),
          isTrue,
        );
        expect(
          deviceB.events.any(
            (e) => e.id == 'ev-slot-b' && e.title == '客户访谈',
          ),
          isTrue,
        );
        // Duplicate deduped to ONLY ONE '牙医复诊' (remote kept).
        final dentistEvents = deviceB.events
            .where((e) => e.title == '牙医复诊')
            .toList();
        expect(dentistEvents.length, 1);
        expect(dentistEvents.single.id, 'ev-dup-a');
        // BothModified kept local ('架构评审（Phone）'), EditDelete kept local ('晨会更新'), safe change survived.
        expect(
          deviceB.events.firstWhere((e) => e.id == 'ev-shared').title,
          '架构评审（Phone）',
        );
        expect(
          deviceB.events.firstWhere((e) => e.id == 'ev-a-morning').title,
          '晨会更新',
        );
        expect(
          deviceB.events.any((e) => e.id == 'ev-b-safe' && e.title == '健身'),
          isTrue,
        );
        expect(deviceB.events.any((e) => e.id == 'ev-to-delete'), isFalse);

        final deviceBCanonical = canonicalEvents(deviceB);

        // Device A silently pulls Rev #5 via freshness check and converges 100% identically with Device B!
        deviceA = await openDevice(deviceADb);
        final aPulled5 = await syncA.checkServerFreshnessIfNeeded(
          deviceA,
          force: true,
        );
        expect(aPulled5, isTrue);
        expect(syncA.loadConfig(deviceA).lastRemoteRev, 5);
        expect(canonicalEvents(deviceA), equals(deviceBCanonical));
        expect(
          await syncA.checkServerFreshnessIfNeeded(deviceA, force: true),
          isFalse,
        );
      } finally {
        HttpOverrides.global = prevOverrides;
      }
    },
  );

  test(
    'L3 Recurrence Rust<->Dart Golden Matrix, mutateRecurringEvent Scopes/Undo/Redo & Disjoint EXDATE 3-Way Auto-Sync',
    () async {
      final ffiPath = _resolveLocalFfiLib();
      final serverBin = _resolveLocalServerBin();
      Day0Bridge.resetForTest();
      final bridge = Day0Bridge.open(customLibraryPath: ffiPath);

      final tmpDir = Directory.systemTemp.createTempSync(
        'day0_l3_recurrence_e2e_',
      );
      final matrixDb = '${tmpDir.path}${Platform.pathSeparator}matrix.db';
      final deviceADb = '${tmpDir.path}${Platform.pathSeparator}device_a.db';
      final deviceBDb = '${tmpDir.path}${Platform.pathSeparator}device_b.db';
      final srvDir = Directory('${tmpDir.path}${Platform.pathSeparator}server')
        ..createSync(recursive: true);
      final backupsADir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}backups_a',
      )..createSync(recursive: true);
      final backupsBDir = Directory(
        '${tmpDir.path}${Platform.pathSeparator}backups_b',
      )..createSync(recursive: true);

      final probe = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
      final port = probe.port;
      await probe.close();

      const bearerToken = 'day0-l3-recurrence-sync-token-2026';
      final serverUrl = 'http://127.0.0.1:$port';
      final serverLogs = <String>[];
      final proc = await Process.start(serverBin, [
        '--host',
        '127.0.0.1',
        '--port',
        '$port',
        '--data-dir',
        srvDir.path,
        '--token',
        bearerToken,
      ]);
      final stdoutSub = proc.stdout
          .transform(utf8.decoder)
          .listen(serverLogs.add);
      final stderrSub = proc.stderr
          .transform(utf8.decoder)
          .listen(serverLogs.add);

      final activeCtrls = <Day0Controller>[];
      final syncA = Day0SyncService();
      final syncB = Day0SyncService();
      Day0Controller? currentCtrl;

      Future<Day0Controller> openDevice(String dbPath) async {
        currentCtrl?.flush();
        final ctrl = Day0Controller(bridge: bridge);
        activeCtrls.add(ctrl);
        await ctrl.init(customDbPath: dbPath);
        currentCtrl = ctrl;
        return ctrl;
      }

      addTearDown(() async {
        currentCtrl?.flush();
        for (final c in activeCtrls) {
          c.dispose();
        }
        syncA.dispose();
        syncB.dispose();
        try {
          bridge.initDb(':memory:');
        } catch (_) {}
        proc.kill();
        try {
          await proc.exitCode.timeout(const Duration(seconds: 3));
        } catch (_) {}
        await stdoutSub.cancel();
        await stderrSub.cancel();
        await _deleteTempDirReliably(tmpDir);
      });

      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      try {
        await _waitForServerHealth(serverUrl, serverLogs: serverLogs);

        // ── Part 1: Rust <-> Dart Recurrence Golden Matrix (2024 Leap Year + 2025 Non-Leap Year) ──
        final matrixCtrl = await openDevice(matrixDb);
        _clearAllStoreData(matrixCtrl);

        final goldenEvents = <CalendarEvent>[
          // 1) Monthly 31st with Smart End-of-Month Clamping (2024 Feb 29, 2025 Feb 28, Apr/Jun/Sep/Nov 30)
          CalendarEvent(
            id: 'rec-eom-31',
            title: '月末结账',
            startDate: DateTime(2024, 1, 31),
            endDate: DateTime(2024, 1, 31),
            allDay: false,
            startMin: 9 * 60,
            endMin: 10 * 60,
            color: CalendarColor.coral,
            recurrence: Recurrence.monthly,
            recurrenceRule: const RecurrenceRule(
              interval: 1,
              monthlyMode: MonthlyRuleMode.dayOfMonth(),
            ),
          ),
          // 2) Yearly Leap Day (2024-02-29 -> 2025-02-28)
          CalendarEvent(
            id: 'rec-yearly-leap',
            title: '闰年纪念',
            startDate: DateTime(2024, 2, 29),
            endDate: DateTime(2024, 2, 29),
            allDay: true,
            startMin: 0,
            endMin: 0,
            color: CalendarColor.lavender,
            recurrence: Recurrence.yearly,
          ),
          // 3) Bi-weekly Tue+Thu with RFC 5545 Count(6) evaluated BEFORE exdates
          CalendarEvent(
            id: 'rec-biweekly-count',
            title: '隔周双日复盘',
            startDate: DateTime(2024, 3, 5), // Tuesday
            endDate: DateTime(2024, 3, 5),
            allDay: false,
            startMin: 15 * 60,
            endMin: 16 * 60,
            color: CalendarColor.sky,
            recurrence: Recurrence.weekly,
            recurrenceRule: const RecurrenceRule(
              interval: 2,
              byWeekdays: (1 << 1) | (1 << 3), // Tue + Thu
              end: RecurrenceEnd.count(6),
              exdates: ['2024-03-07'], // exclude 2nd occurrence
            ),
          ),
          // 4) Monthly Last Friday Until 2025-06-30
          CalendarEvent(
            id: 'rec-last-fri',
            title: '月末周五例会',
            startDate: DateTime(2024, 1, 26),
            endDate: DateTime(2024, 1, 26),
            allDay: false,
            startMin: 17 * 60,
            endMin: 18 * 60,
            color: CalendarColor.mint,
            recurrence: Recurrence.monthly,
            recurrenceRule: RecurrenceRule(
              interval: 1,
              monthlyMode: const MonthlyRuleMode.nthWeekday(nth: -1, weekday: 4),
              end: RecurrenceEnd.until(DateTime(2025, 6, 30)),
            ),
          ),
          // 5) Every 3 days with exdate & Until
          CalendarEvent(
            id: 'rec-daily-3',
            title: '三日巡检',
            startDate: DateTime(2024, 4, 1),
            endDate: DateTime(2024, 4, 1),
            allDay: false,
            startMin: 11 * 60,
            endMin: 11 * 60 + 30,
            color: CalendarColor.amber,
            recurrence: Recurrence.daily,
            recurrenceRule: RecurrenceRule(
              interval: 3,
              end: RecurrenceEnd.until(DateTime(2024, 4, 20)),
              exdates: const ['2024-04-07'],
            ),
          ),
        ];

        matrixCtrl.applyEventBatch(upserts: goldenEvents);
        // Verify every single day across 2024 + 2025 (731 days!) matches 100% between Rust FFI yearIndex and Dart matchesOccurrence.
        for (final year in [2024, 2025]) {
          final rustYear = bridge.yearIndex(year: year, focusMask: false);
          final daysInYear = isLeapYear(year) ? 366 : 365;
          var cursor = DateTime(year, 1, 1);
          for (var i = 0; i < daysInYear; i++) {
            final iso = formatIsoDate(cursor);
            final dartIds = goldenEvents
                .where((e) => e.matchesOccurrence(cursor))
                .map((e) => e.id)
                .toList()
              ..sort();
            final rustDayCell =
                rustYear.months[cursor.month - 1].days[cursor.day - 1];
            final rustCount = rustDayCell.eventCount;
            expect(
              rustCount,
              dartIds.length,
              reason:
                  'Rust yearIndex count mismatch on $iso: rust=$rustCount dart=$dartIds',
            );
            // Spot-check exact IDs via Rust events_for_day on every day that has >=1 match or sits on a boundary.
            if (dartIds.isNotEmpty ||
                cursor.day >= 28 ||
                (cursor.month == 3 && cursor.year == 2024)) {
              final rustIds = bridge
                  .eventsForDay(day: cursor)
                  .map((e) => e.id)
                  .toList()
                ..sort();
              expect(
                rustIds,
                equals(dartIds),
                reason: 'Rust events_for_day ID mismatch on $iso',
              );
            }
            cursor = DateTime(cursor.year, cursor.month, cursor.day + 1);
          }
        }

        // Verify specific expected anchor dates on both Rust and Dart.
        expect(
          bridge.eventsForDay(day: DateTime(2024, 2, 29)).map((e) => e.id),
          containsAll(['rec-eom-31', 'rec-yearly-leap']),
        );
        expect(
          bridge.eventsForDay(day: DateTime(2025, 2, 28)).map((e) => e.id),
          containsAll(['rec-eom-31', 'rec-yearly-leap', 'rec-last-fri']),
        );
        // Count(6) before exdate (2024-03-07 excluded): remaining 5 dates are Mar 5, Mar 19, Mar 21, Apr 2, Apr 4 (NOT Apr 16!)
        expect(
          bridge.eventsForDay(day: DateTime(2024, 4, 4)).map((e) => e.id),
          contains('rec-biweekly-count'),
        );
        expect(
          bridge.eventsForDay(day: DateTime(2024, 4, 16)).map((e) => e.id),
          isNot(contains('rec-biweekly-count')),
        );
        // layoutMonth & layoutAdaptive return the exact same recurring instances without crash.
        final feb2025Weeks = bridge.layoutMonth(
          year: 2025,
          month: 2,
          focusMask: false,
        );
        expect(feb2025Weeks, isNotEmpty);
        final adaptiveFeb28 = bridge.layoutAdaptive(
          days: [DateTime(2025, 2, 28)],
          hourHeight: 60.0,
          colWidth: 160.0,
          focusMask: false,
          hiddenColors: const {},
        );
        expect(adaptiveFeb28.columns.single.length, greaterThanOrEqualTo(2));

        // Verify NLP recurrence rule parsing via FFI.
        final nlSolved = bridge.parseAndSolveNl(
          input: '每两周周二四下午3点团队复盘',
          visibleDays: [DateTime(2026, 12, 26)],
          today: DateTime(2026, 12, 26),
          nowMins: 9 * 60,
          lang: AppLang.zh,
          hiddenColors: const {},
        );
        expect(nlSolved.spec.recurrence, Recurrence.weekly);
        expect(nlSolved.spec.recurrenceRule?.interval, 2);
        expect(nlSolved.spec.recurrenceRule?.byWeekdays, (1 << 1) | (1 << 3));

        // ── Part 2: mutateRecurringEvent All Scopes + Preserve Exceptions + ResetException + Atomic Undo/Redo ──
        _clearAllStoreData(matrixCtrl);
        final w1 = DateTime(2026, 12, 28); // Mon
        final w2 = DateTime(2027, 1, 4); // Mon
        final w3 = DateTime(2027, 1, 11); // Mon
        final w4 = DateTime(2027, 1, 18); // Mon
        final master = CalendarEvent(
          id: 'ev-rec-master',
          title: '每周例会',
          startDate: w1,
          endDate: w1,
          allDay: false,
          startMin: 10 * 60,
          endMin: 11 * 60,
          color: CalendarColor.sky,
          recurrence: Recurrence.weekly,
        );
        matrixCtrl.upsertEvent(master, recordUndo: false);

        // 2a) Update THIS on Week 2 -> creates standalone exception + adds w2 to master.exdates
        final editedW2 = master.copyWith(
          title: '每周例会（特别加场）',
          startDate: w2,
          endDate: w2,
          startMin: 14 * 60,
          endMin: 15 * 60,
          recurrence: Recurrence.none,
        );
        final excId = matrixCtrl.mutateRecurringEvent(
          masterId: master.id,
          occurrenceDate: w2,
          scope: RecurringScope.thisOnly,
          op: RecurringMutationOp.update,
          event: editedW2,
          label: 'Edit single occurrence',
        );
        expect(excId, isNotNull);
        final masterAfterThis = matrixCtrl.events.firstWhere(
          (e) => e.id == master.id,
        );
        expect(
          masterAfterThis.recurrenceRule?.exdates,
          contains(formatIsoDate(w2)),
        );
        final excEvent = matrixCtrl.events.firstWhere((e) => e.id == excId);
        expect(excEvent.recurrenceParentId, master.id);
        expect(excEvent.originalStartDate, formatIsoDate(w2));
        expect(excEvent.isRecurringException, isTrue);

        // 2b) Update ALL -> updates master title while PRESERVING customized standalone exception on w2!
        matrixCtrl.mutateRecurringEvent(
          masterId: master.id,
          occurrenceDate: w3,
          scope: RecurringScope.all,
          op: RecurringMutationOp.update,
          event: masterAfterThis.copyWith(
            title: '每周核心例会',
            startDate: w3,
            endDate: w3,
          ),
          label: 'Edit all occurrences',
        );
        expect(
          matrixCtrl.events.firstWhere((e) => e.id == master.id).title,
          '每周核心例会',
        );
        expect(
          matrixCtrl.events.firstWhere((e) => e.id == excId).title,
          '每周例会（特别加场）',
        );

        // 2c) ResetException -> deletes child exception and removes w2 from master.exdates
        matrixCtrl.mutateRecurringEvent(
          masterId: excId!,
          occurrenceDate: w2,
          scope: RecurringScope.thisOnly,
          op: RecurringMutationOp.resetException,
          label: 'Reset exception',
        );
        expect(matrixCtrl.events.any((e) => e.id == excId), isFalse);
        expect(
          matrixCtrl.events
                  .firstWhere((e) => e.id == master.id)
                  .recurrenceRule
                  ?.exdates ??
              const [],
          isEmpty,
        );

        // Atomic Undo restores the child exception + exdate in 1 step; Redo removes it again!
        expect(matrixCtrl.canUndo, isTrue);
        matrixCtrl.undo();
        expect(matrixCtrl.events.any((e) => e.id == excId), isTrue);
        expect(
          matrixCtrl.events
              .firstWhere((e) => e.id == master.id)
              .recurrenceRule
              ?.exdates,
          contains(formatIsoDate(w2)),
        );
        matrixCtrl.redo();
        expect(matrixCtrl.events.any((e) => e.id == excId), isFalse);

        // 2d) Following split on Week 3 -> old master ends on w3 - 1 day, new master starts on w3
        final currentMaster = matrixCtrl.events.firstWhere(
          (e) => e.id == master.id,
        );
        final splitNewId = matrixCtrl.mutateRecurringEvent(
          masterId: master.id,
          occurrenceDate: w3,
          scope: RecurringScope.following,
          op: RecurringMutationOp.update,
          event: currentMaster.copyWith(
            title: '新节奏周会',
            startDate: w3,
            endDate: w3,
            startMin: 16 * 60,
            endMin: 17 * 60,
          ),
          label: 'Split following',
        );
        expect(splitNewId, isNotNull);
        expect(splitNewId, isNot(master.id));
        expect(
          matrixCtrl.events
              .firstWhere((e) => e.id == master.id)
              .matchesOccurrence(w3),
          isFalse,
        );
        expect(
          matrixCtrl.events
              .firstWhere((e) => e.id == splitNewId)
              .matchesOccurrence(w3),
          isTrue,
        );
        expect(
          matrixCtrl.events
              .firstWhere((e) => e.id == splitNewId)
              .matchesOccurrence(w4),
          isTrue,
        );

        // ── Part 3: Live day0-server Disjoint EXDATE 3-Way Auto-Merge (Zero Conflict!) ──
        var deviceA = await openDevice(deviceADb);
        _clearAllStoreData(deviceA);
        syncA.saveConfig(
          deviceA,
          BackupConfig(
            localDir: backupsADir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Mac-Recurrence',
          ),
        );
        deviceA.upsertEvent(master, recordUndo: false);
        final push1 = await syncA.syncWithServer(deviceA);
        expect(push1.outcome, ServerSyncOutcome.pushed);
        expect(push1.rev, 1);

        var deviceB = await openDevice(deviceBDb);
        _clearAllStoreData(deviceB);
        syncB.saveConfig(
          deviceB,
          BackupConfig(
            localDir: backupsBDir.path,
            serverEnabled: true,
            serverUrl: serverUrl,
            serverToken: bearerToken,
            deviceName: 'Phone-Recurrence',
          ),
        );
        expect(
          await syncB.checkServerFreshnessIfNeeded(deviceB, force: true),
          isTrue,
        );
        expect(deviceB.events.any((e) => e.id == master.id), isTrue);

        // Device A deletes only Week 2 -> pushes Rev #2
        deviceA = await openDevice(deviceADb);
        deviceA.mutateRecurringEvent(
          masterId: master.id,
          occurrenceDate: w2,
          scope: RecurringScope.thisOnly,
          op: RecurringMutationOp.delete,
          recordUndo: false,
        );
        final push2 = await syncA.syncWithServer(deviceA);
        expect(push2.outcome, ServerSyncOutcome.pushed);
        expect(push2.rev, 2);

        // Device B concurrently deletes only Week 3 -> 3-way auto-merges disjoint exdates cleanly to Rev #3!
        deviceB = await openDevice(deviceBDb);
        deviceB.mutateRecurringEvent(
          masterId: master.id,
          occurrenceDate: w3,
          scope: RecurringScope.thisOnly,
          op: RecurringMutationOp.delete,
          recordUndo: false,
        );
        final merged3 = await syncB.syncWithServer(deviceB);
        expect(merged3.outcome, ServerSyncOutcome.pushed);
        expect(merged3.rev, 3);
        expect(syncB.pendingConflict, isNull);

        final mergedOnB = deviceB.events.firstWhere((e) => e.id == master.id);
        expect(
          mergedOnB.recurrenceRule?.exdates,
          equals([formatIsoDate(w2), formatIsoDate(w3)]),
        );

        // Device A refreshes and converges with both w2 & w3 excluded.
        deviceA = await openDevice(deviceADb);
        expect(
          await syncA.checkServerFreshnessIfNeeded(deviceA, force: true),
          isTrue,
        );
        final mergedOnA = deviceA.events.firstWhere((e) => e.id == master.id);
        expect(
          mergedOnA.recurrenceRule?.exdates,
          equals([formatIsoDate(w2), formatIsoDate(w3)]),
        );
      } finally {
        HttpOverrides.global = prevOverrides;
      }
    },
  );
}

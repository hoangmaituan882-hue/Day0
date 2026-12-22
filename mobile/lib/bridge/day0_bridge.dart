import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:io';

import 'package:ffi/ffi.dart';

import '../models/day0_models.dart';

typedef _Day0CallNative =
    ffi.Pointer<Utf8> Function(
      ffi.Pointer<Utf8> method,
      ffi.Pointer<Utf8> payload,
    );
typedef _Day0CallDart =
    ffi.Pointer<Utf8> Function(
      ffi.Pointer<Utf8> method,
      ffi.Pointer<Utf8> payload,
    );

typedef _Day0FreeNative = ffi.Void Function(ffi.Pointer<Utf8> ptr);
typedef _Day0FreeDart = void Function(ffi.Pointer<Utf8> ptr);

/// 极薄原生 Dart FFI 桥接：零宏膨胀，直连纯 Rust `day0-core`（Android `.so` / iOS 静态库 / Windows `.dll`）。
class Day0Bridge {
  Day0Bridge._(this._call, this._free);

  final _Day0CallDart _call;
  final _Day0FreeDart _free;

  static Day0Bridge? _instance;

  static Day0Bridge open({String? customLibraryPath}) {
    if (_instance != null) return _instance!;
    final ffi.DynamicLibrary lib;
    if (customLibraryPath != null) {
      lib = ffi.DynamicLibrary.open(customLibraryPath);
    } else if (Platform.isAndroid) {
      lib = ffi.DynamicLibrary.open('libday0_ffi.so');
    } else if (Platform.isIOS || Platform.isMacOS) {
      lib = ffi.DynamicLibrary.process();
    } else if (Platform.isWindows) {
      lib = ffi.DynamicLibrary.open('day0_ffi.dll');
    } else {
      lib = ffi.DynamicLibrary.open('libday0_ffi.so');
    }

    final callFn = lib.lookupFunction<_Day0CallNative, _Day0CallDart>(
      'day0_call',
    );
    final freeFn = lib.lookupFunction<_Day0FreeNative, _Day0FreeDart>(
      'day0_free_string',
    );
    _instance = Day0Bridge._(callFn, freeFn);
    return _instance!;
  }

  Map<String, dynamic> invoke(String method, Map<String, dynamic> payload) {
    final mPtr = method.toNativeUtf8();
    final pPtr = jsonEncode(payload).toNativeUtf8();
    try {
      final resPtr = _call(mPtr, pPtr);
      try {
        final jsonStr = resPtr.toDartString();
        final decoded = jsonDecode(jsonStr) as Map<String, dynamic>;
        if (decoded['ok'] == false) {
          throw StateError('day0_ffi[$method]: ${decoded['error']}');
        }
        return decoded;
      } finally {
        _free(resPtr);
      }
    } finally {
      calloc.free(mPtr);
      calloc.free(pPtr);
    }
  }

  void initDb(String dbPath) {
    invoke('init_db', {'path': dbPath});
  }

  ({List<CalendarEvent> events, List<TodoItem> todos, AppPrefs prefs})
  snapshot() {
    final res = invoke('snapshot', const {});
    final events = ((res['events'] as List<dynamic>?) ?? const [])
        .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
        .toList();
    final todos = ((res['todos'] as List<dynamic>?) ?? const [])
        .map((t) => TodoItem.fromJson(t as Map<String, dynamic>))
        .toList();
    final prefs = AppPrefs.fromJson(res['prefs'] as Map<String, dynamic>);
    return (events: events, todos: todos, prefs: prefs);
  }

  void upsertEvent(CalendarEvent event) {
    invoke('upsert_event', {'event': event.toJson()});
  }

  void deleteEvent(String id) {
    invoke('delete_event', {'id': id});
  }

  void upsertTodo(TodoItem todo) {
    invoke('upsert_todo', {'todo': todo.toJson()});
  }

  void deleteTodo(String id) {
    invoke('delete_todo', {'id': id});
  }

  void savePrefs(AppPrefs prefs) {
    invoke('save_prefs', {'prefs': prefs.toJson()});
  }

  LayoutAdaptiveResult layoutAdaptive({
    required List<DateTime> days,
    required double hourHeight,
    required double colWidth,
    required bool focusMask,
    required Set<CalendarColor> hiddenColors,
  }) {
    final res = invoke('layout_adaptive', {
      'days': days.map(formatIsoDate).toList(),
      'hour_height': hourHeight,
      'col_width': colWidth,
      'focus_mask': focusMask,
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    });
    return LayoutAdaptiveResult.fromJson(res);
  }

  ({ParsedSchedule spec, List<SlotCandidate> candidates}) parseAndSolveNl({
    required String input,
    required List<DateTime> visibleDays,
    required DateTime today,
    required int nowMins,
    required AppLang lang,
    bool? daySoft,
    bool? timeSoft,
    int? durationMins,
    int? prepMins,
    bool hasPrepOverride = false,
    int? followupMins,
    bool hasFollowupOverride = false,
    CalendarColor? color,
    required Set<CalendarColor> hiddenColors,
  }) {
    final req = <String, dynamic>{
      'input': input,
      'visible_days': visibleDays.map(formatIsoDate).toList(),
      'today': formatIsoDate(today),
      'now_mins': nowMins,
      'lang': lang.toJson(),
      'hidden_colors': hiddenColors.map((c) => c.toJson()).toList(),
    };
    if (daySoft != null) req['day_soft'] = daySoft;
    if (timeSoft != null) req['time_soft'] = timeSoft;
    if (durationMins != null) req['duration_mins'] = durationMins;
    if (hasPrepOverride) req['prep_mins'] = prepMins;
    if (hasFollowupOverride) req['followup_mins'] = followupMins;
    if (color != null) req['color'] = color.toJson();

    final res = invoke('parse_solve_nl', req);
    return (
      spec: ParsedSchedule.fromJson(res['spec'] as Map<String, dynamic>),
      candidates: ((res['candidates'] as List<dynamic>?) ?? const [])
          .map((c) => SlotCandidate.fromJson(c as Map<String, dynamic>))
          .toList(),
    );
  }

  List<CalendarEvent> commitNlCandidate({
    required ParsedSchedule spec,
    required SlotCandidate candidate,
    required AppLang lang,
  }) {
    final res = invoke('commit_nl_candidate', {
      'spec': spec.rawJson,
      'candidate': candidate.rawJson,
      'lang': lang.toJson(),
    });
    return ((res['created'] as List<dynamic>?) ?? const [])
        .map((e) => CalendarEvent.fromJson(e as Map<String, dynamic>))
        .toList();
  }

  List<String> lunarLabels(List<DateTime> days, AppLang lang) {
    final res = invoke('lunar_labels', {
      'days': days.map(formatIsoDate).toList(),
      'lang': lang.toJson(),
    });
    return ((res['labels'] as List<dynamic>?) ?? const [])
        .map((e) => e as String)
        .toList();
  }
}

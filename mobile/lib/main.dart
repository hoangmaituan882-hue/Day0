import 'dart:async';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'models/day0_models.dart';
import 'services/sync_service.dart';
import 'services/updater_service.dart';
import 'services/weather_service.dart';
import 'sheets/composer_sheet.dart';
import 'sheets/day_marker_popover.dart';
import 'sheets/peek_detail_sheet.dart';
import 'sheets/search_sheet.dart';
import 'sheets/settings_sheet.dart';
import 'sheets/st_inspector_sheet.dart';
import 'sheets/todo_sheet.dart';
import 'sheets/update_sheet.dart';
import 'sheets/view_options_sheet.dart';
import 'state/day0_controller.dart';
import 'theme/day0_i18n.dart';
import 'theme/day0_motion.dart';
import 'theme/day0_palette.dart';
import 'views/list_view.dart';
import 'views/month_view.dart';
import 'views/screen_time_view.dart';
import 'views/timeline_view.dart';
import 'views/week_grid_view.dart';
import 'views/widgets/spatial_morph_stage.dart';
import 'views/year_view.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const Day0MobileApp());
}

class Day0MobileApp extends StatefulWidget {
  final bool enableBackgroundServices;
  final Day0Controller? controller;

  const Day0MobileApp({
    super.key,
    this.enableBackgroundServices = true,
    this.controller,
  });

  @override
  State<Day0MobileApp> createState() => _Day0MobileAppState();
}

class _Day0MobileAppState extends State<Day0MobileApp>
    with WidgetsBindingObserver {
  late final Day0Controller _controller;
  late final bool _ownsController;
  final Day0WeatherService _weatherService = Day0WeatherService();
  final Day0UpdaterService _updaterService = Day0UpdaterService();
  final Day0SyncService _syncService = Day0SyncService();
  final GlobalKey<NavigatorState> _navKey = GlobalKey<NavigatorState>();

  Timer? _startupTimer;
  Timer? _editSyncDebounceTimer;
  bool _pendingPostEditSync = false;
  bool _hasUnsyncedLocalEdit = false;
  bool _appInForeground = true;
  bool _whatsNewShownThisSession = false;
  bool? _lastWeatherEnabled;
  String? _lastWeatherLocationKey;
  AppLang? _lastWeatherLang;
  String? _lastWeatherTodayIso;
  String? _inFlightWeatherKey;
  int? _lastEventsRev;
  int? _lastTodosRev;
  int? _lastPrefsRev;
  int? _lastSyncRestoreEpoch;

  bool get _bgServicesActive =>
      widget.enableBackgroundServices &&
      Platform.environment['FLUTTER_TEST'] != 'true';

  @override
  void initState() {
    super.initState();
    _ownsController = widget.controller == null;
    _controller = widget.controller ?? Day0Controller();
    WidgetsBinding.instance.addObserver(this);
    _controller.addListener(_onControllerChanged);
    _syncService.addListener(_onSyncServiceChanged);
    unawaited(_bootstrap());
  }

  Future<void> _bootstrap() async {
    if (!_controller.initialized) {
      await _controller.init();
    }
    if (!mounted) return;
    _syncWeatherTracking(_controller.prefs, _controller.today);
    _syncEditTracking();

    try {
      await _updaterService.loadCurrentVersion();
    } catch (_) {}
    if (!mounted || !_controller.initialized || !_bgServicesActive) return;

    if (_controller.prefs.weatherEnabled) {
      _scheduleWeatherRefresh(force: false);
    }
    unawaited(
      _syncService
          .runAutoBackupIfNeeded(_controller)
          .catchError((_) => false)
          .then((_) {
            if (!mounted || !_controller.initialized || !_bgServicesActive) {
              return false;
            }
            return _syncService.checkServerFreshnessIfNeeded(_controller);
          })
          .catchError((_) => false),
    );

    _startupTimer?.cancel();
    _startupTimer = Timer(
      const Duration(milliseconds: 3500),
      _runDelayedStartupChecks,
    );
  }

  String _weatherTriggerKey(AppPrefs p, DateTime today) =>
      '${p.weatherLocationKey.trim()}|${p.lang.toJson()}|${formatIsoDate(dateOnly(today))}';

  void _syncWeatherTracking(AppPrefs p, DateTime today) {
    _lastWeatherEnabled = p.weatherEnabled;
    _lastWeatherLocationKey = p.weatherLocationKey;
    _lastWeatherLang = p.lang;
    _lastWeatherTodayIso = formatIsoDate(dateOnly(today));
  }

  void _syncEditTracking() {
    _lastEventsRev = _controller.eventsRev;
    _lastTodosRev = _controller.todosRev;
    _lastPrefsRev = _controller.prefsRev;
    _lastSyncRestoreEpoch = _controller.syncRestoreEpoch;
  }

  void _schedulePostEditFreshnessSync() {
    _editSyncDebounceTimer?.cancel();
    _editSyncDebounceTimer = Timer(const Duration(seconds: 4), () {
      _editSyncDebounceTimer = null;
      if (!mounted ||
          !_controller.initialized ||
          !_bgServicesActive ||
          !_appInForeground) {
        return;
      }
      if (!_syncService.loadConfig(_controller).hasValidServer ||
          _syncService.pendingConflict != null) {
        _pendingPostEditSync = false;
        _hasUnsyncedLocalEdit = false;
        return;
      }
      if (_syncService.busy) {
        _pendingPostEditSync = true;
        return;
      }
      _pendingPostEditSync = false;
      _hasUnsyncedLocalEdit = false;
      unawaited(
        _syncService
            .checkServerFreshnessIfNeeded(_controller, force: true)
            .catchError((_) => false),
      );
    });
  }

  void _onSyncServiceChanged() {
    if (!_pendingPostEditSync || _syncService.busy) return;
    _pendingPostEditSync = false;
    if (!mounted ||
        !_controller.initialized ||
        !_bgServicesActive ||
        !_appInForeground ||
        _syncService.pendingConflict != null ||
        !_syncService.loadConfig(_controller).hasValidServer) {
      return;
    }
    scheduleMicrotask(() {
      if (!mounted ||
          !_controller.initialized ||
          !_bgServicesActive ||
          !_appInForeground ||
          _syncService.pendingConflict != null ||
          !_syncService.loadConfig(_controller).hasValidServer) {
        return;
      }
      if (_syncService.busy) {
        _pendingPostEditSync = true;
        return;
      }
      _hasUnsyncedLocalEdit = false;
      unawaited(
        _syncService
            .checkServerFreshnessIfNeeded(_controller, force: true)
            .catchError((_) => false),
      );
    });
  }

  void _scheduleWeatherRefresh({required bool force}) {
    if (!mounted || !_controller.initialized || !_bgServicesActive) return;
    final p = _controller.prefs;
    if (!p.weatherEnabled) return;
    final key = _weatherTriggerKey(p, _controller.today);
    if (_weatherService.loading && _inFlightWeatherKey == key) {
      return;
    }
    _inFlightWeatherKey = key;
    unawaited(
      _weatherService
          .refreshForecast(_controller, force: force)
          .catchError((_) {})
          .whenComplete(() {
            if (_inFlightWeatherKey == key) {
              _inFlightWeatherKey = null;
            }
          }),
    );
  }

  void _onControllerChanged() {
    if (!_controller.initialized) return;

    if (_lastEventsRev == null ||
        _lastTodosRev == null ||
        _lastPrefsRev == null) {
      _syncEditTracking();
    } else if (_controller.eventsRev != _lastEventsRev ||
        _controller.todosRev != _lastTodosRev ||
        _controller.prefsRev != _lastPrefsRev) {
      final isSyncRestore =
          _controller.syncRestoreEpoch != _lastSyncRestoreEpoch;
      _syncEditTracking();
      if (!isSyncRestore && _bgServicesActive) {
        _syncService.recordLocalEdit(_controller);
        if (_syncService.loadConfig(_controller).hasValidServer &&
            _syncService.pendingConflict == null) {
          _schedulePostEditFreshnessSync();
        }
      }
    }

    final p = _controller.prefs;
    final todayIso = formatIsoDate(dateOnly(_controller.today));
    if (_lastWeatherEnabled == null) {
      _syncWeatherTracking(p, _controller.today);
      return;
    }
    final enabledChanged = p.weatherEnabled != _lastWeatherEnabled;
    final keyOrLangChanged =
        p.weatherLocationKey != _lastWeatherLocationKey ||
        p.lang != _lastWeatherLang;
    final todayChanged = todayIso != _lastWeatherTodayIso;
    if (!enabledChanged && !keyOrLangChanged && !todayChanged) return;
    _syncWeatherTracking(p, _controller.today);

    if (!p.weatherEnabled) {
      _inFlightWeatherKey = null;
      _weatherService.clearForecast();
    } else if (_bgServicesActive) {
      Future.microtask(() {
        _scheduleWeatherRefresh(force: keyOrLangChanged);
      });
    }
  }

  void _runDelayedStartupChecks() {
    if (!mounted || !_controller.initialized || !_bgServicesActive) return;
    final prefs = _controller.prefs;
    if (!_whatsNewShownThisSession &&
        _updaterService.shouldShowWhatsNew(prefs)) {
      final navState = _navKey.currentState;
      final navCtx = _navKey.currentContext;
      if (navCtx != null &&
          !(navState?.canPop() ?? false) &&
          _controller.peekEvent == null &&
          _controller.peekStItem == null &&
          !_controller.nlPicking) {
        _whatsNewShownThisSession = true;
        showWhatsNewSheet(
          navCtx,
          controller: _controller,
          updater: _updaterService,
          pal: Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme),
          txt: UiText(prefs.lang),
        );
      }
      return;
    }
    if (prefs.autoCheckUpdates) {
      unawaited(
        _updaterService
            .checkForUpdates(_controller, silent: true)
            .catchError((_) {}),
      );
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      _appInForeground = true;
      final now = DateTime.now();
      final nextToday = dateOnly(now);
      final nextMins = now.hour * 60 + now.minute;
      if (_controller.today != nextToday || _controller.nowMins != nextMins) {
        _controller.today = nextToday;
        _controller.nowMins = nextMins;
        if (_controller.initialized) {
          _syncWeatherTracking(_controller.prefs, nextToday);
        }
        if (mounted) {
          setState(() {});
        }
      }
      if (_bgServicesActive && _controller.initialized) {
        if (_controller.prefs.weatherEnabled) {
          _scheduleWeatherRefresh(force: false);
        }
        final forceSync = _hasUnsyncedLocalEdit;
        if (forceSync && _syncService.busy) {
          _pendingPostEditSync = true;
        } else {
          if (forceSync) {
            _hasUnsyncedLocalEdit = false;
          }
          unawaited(
            _syncService
                .checkServerFreshnessIfNeeded(_controller, force: forceSync)
                .catchError((_) => false),
          );
        }
      }
      return;
    }

    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.detached) {
      _appInForeground = false;
      if (_editSyncDebounceTimer != null || _pendingPostEditSync) {
        _hasUnsyncedLocalEdit = true;
      }
      _editSyncDebounceTimer?.cancel();
      _editSyncDebounceTimer = null;
      _pendingPostEditSync = false;
      _controller.flush();
      if (state == AppLifecycleState.paused) {
        if (_bgServicesActive && _controller.initialized) {
          unawaited(
            _syncService
                .runAutoBackupIfNeeded(_controller)
                .catchError((_) => false)
                .whenComplete(() {
                  if (mounted) {
                    _controller.flush();
                    _controller.shrinkMemory();
                  }
                }),
          );
        } else {
          _controller.shrinkMemory();
        }
      }
    }
  }

  @override
  void dispose() {
    _startupTimer?.cancel();
    _editSyncDebounceTimer?.cancel();
    _editSyncDebounceTimer = null;
    _pendingPostEditSync = false;
    WidgetsBinding.instance.removeObserver(this);
    _controller.removeListener(_onControllerChanged);
    _syncService.removeListener(_onSyncServiceChanged);
    _weatherService.dispose();
    _updaterService.dispose();
    _syncService.dispose();
    if (_ownsController) {
      _controller.flush();
      _controller.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final pal = Day0Palette.forTheme(
          _controller.prefs.darkMode,
          _controller.prefs.colorScheme,
        );
        SystemChrome.setSystemUIOverlayStyle(
          pal.dark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark,
        );
        return MaterialApp(
          navigatorKey: _navKey,
          title: 'Day0',
          debugShowCheckedModeBanner: false,
          theme: ThemeData(
            useMaterial3: true,
            brightness: pal.dark ? Brightness.dark : Brightness.light,
            scaffoldBackgroundColor: pal.bgWindow,
            colorScheme: ColorScheme.fromSeed(
              seedColor: pal.todayBadgeBg,
              brightness: pal.dark ? Brightness.dark : Brightness.light,
            ),
          ),
          home: _Day0HomeShell(
            controller: _controller,
            pal: pal,
            weatherService: _weatherService,
            updaterService: _updaterService,
            syncService: _syncService,
          ),
        );
      },
    );
  }
}

class _Day0HomeShell extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final Day0WeatherService weatherService;
  final Day0UpdaterService updaterService;
  final Day0SyncService syncService;

  const _Day0HomeShell({
    required this.controller,
    required this.pal,
    required this.weatherService,
    required this.updaterService,
    required this.syncService,
  });

  @override
  State<_Day0HomeShell> createState() => _Day0HomeShellState();
}

class _Day0HomeShellState extends State<_Day0HomeShell> {
  List<MobileViewMode> get _activeDockModes =>
      controller.prefs.screenTimeEnabled
          ? const [
              MobileViewMode.list,
              MobileViewMode.timeline,
              MobileViewMode.weekGrid,
              MobileViewMode.split,
              MobileViewMode.screenTime,
            ]
          : const [
              MobileViewMode.list,
              MobileViewMode.timeline,
              MobileViewMode.weekGrid,
              MobileViewMode.split,
            ];

  bool _yearViewOpen = false;
  bool _monthSplitCollapsed = false;
  late int _focusedYear;
  late final Day0SpatialMorphController _spatialMorphCtrl;
  double _gestureBaseT = 0.0;

  Day0Controller get controller => widget.controller;
  Day0Palette get pal => widget.pal;
  bool get _showYearView => _yearViewOpen && !controller.nlPicking;
  bool get _isSpatialPairMode =>
      !_showYearView &&
      (controller.viewMode == MobileViewMode.timeline ||
          controller.viewMode == MobileViewMode.split);

  void _onControllerChanged() {
    if (controller.nlPicking && _yearViewOpen && mounted) {
      setState(() => _yearViewOpen = false);
    }
    _spatialMorphCtrl.splitMode = controller.mobileUiState.monthSplitMode;
    if ((!_isSpatialPairMode || !controller.mobileUiState.monthSplitMode) &&
        _monthSplitCollapsed) {
      _monthSplitCollapsed = false;
    }
    if (!_isSpatialPairMode && _spatialMorphCtrl.active.value) {
      _spatialMorphCtrl.syncRestMode(isMonth: false);
    }
  }

  void _onSpatialMorphActiveChanged() {
    if (!_spatialMorphCtrl.active.value &&
        controller.viewMode == MobileViewMode.timeline) {
      final selMonth = DateTime(
        controller.selectedDate.year,
        controller.selectedDate.month,
      );
      if (controller.focusedMonth.year != selMonth.year ||
          controller.focusedMonth.month != selMonth.month) {
        controller.setFocusedMonth(selMonth);
      }
      if (_monthSplitCollapsed && mounted) {
        setState(() => _monthSplitCollapsed = false);
      }
    }
  }

  @override
  void initState() {
    super.initState();
    _focusedYear = controller.selectedDate.year;
    _spatialMorphCtrl = Day0SpatialMorphController(
      initialIsMonth: controller.viewMode == MobileViewMode.split,
      initialFocalDate: controller.selectedDate,
      initialFocalDaysCount: controller.timelineDays,
      initialSplitMode: controller.mobileUiState.monthSplitMode,
    );
    _spatialMorphCtrl.active.addListener(_onSpatialMorphActiveChanged);
    controller.addListener(_onControllerChanged);
  }

  @override
  void didUpdateWidget(covariant _Day0HomeShell oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerChanged);
      widget.controller.addListener(_onControllerChanged);
    }
  }

  @override
  void dispose() {
    controller.removeListener(_onControllerChanged);
    _spatialMorphCtrl.active.removeListener(_onSpatialMorphActiveChanged);
    _spatialMorphCtrl.dispose();
    super.dispose();
  }

  void _openYearView() {
    HapticFeedback.selectionClick();
    controller.closePeek();
    controller.closeStPeek();
    _spatialMorphCtrl.syncRestMode(isMonth: true);
    setState(() {
      _monthSplitCollapsed = false;
      _focusedYear = controller.focusedMonth.year;
      _yearViewOpen = true;
    });
  }

  void _openMonthFromYear(int year, int month) {
    HapticFeedback.selectionClick();
    _spatialMorphCtrl.syncRestMode(isMonth: true);
    controller.selectDate(DateTime(year, month, 1));
    controller.setViewMode(MobileViewMode.split);
    setState(() {
      _focusedYear = year;
      _yearViewOpen = false;
    });
  }

  void _openDayInTimeline(DateTime day) {
    final fromMonth =
        !_yearViewOpen && controller.viewMode == MobileViewMode.split;
    if (fromMonth) {
      final reduce = day0ReduceMotion(context);
      _spatialMorphCtrl.splitMode = controller.mobileUiState.monthSplitMode;
      _spatialMorphCtrl.animateTo(
        0.0,
        focalDate: day,
        daysCount: 1,
        reduceMotion: reduce,
        onCommit: () {
          controller.selectDate(day);
          controller.setTimelineZoom(days: 1);
          controller.setViewMode(MobileViewMode.timeline);
        },
      );
      return;
    }
    _spatialMorphCtrl.syncRestMode(isMonth: false);
    controller.selectDate(day);
    controller.setTimelineZoom(days: 1);
    controller.setViewMode(MobileViewMode.timeline);
    if (_yearViewOpen) {
      setState(() => _yearViewOpen = false);
    }
  }

  void _switchDockMode(MobileViewMode nextMode) {
    final wasYear = _yearViewOpen;
    if (wasYear) {
      setState(() => _yearViewOpen = false);
    }
    final prevMode = controller.viewMode;
    final isPairSwitch =
        !wasYear &&
        ((prevMode == MobileViewMode.timeline &&
                nextMode == MobileViewMode.split) ||
            (prevMode == MobileViewMode.split &&
                nextMode == MobileViewMode.timeline));
    if (isPairSwitch) {
      final toMonth = nextMode == MobileViewMode.split;
      if (toMonth) {
        controller.setFocusedMonth(controller.selectedDate);
        if (!_spatialMorphCtrl.active.value && _monthSplitCollapsed) {
          setState(() => _monthSplitCollapsed = false);
        }
      }
      _spatialMorphCtrl.splitMode = controller.mobileUiState.monthSplitMode;
      _spatialMorphCtrl.animateTo(
        toMonth ? 1.0 : 0.0,
        focalDate: controller.selectedDate,
        daysCount: controller.timelineDays,
        reduceMotion: day0ReduceMotion(context),
        onCommit: () => controller.setViewMode(nextMode),
      );
      return;
    }
    _spatialMorphCtrl.syncRestMode(isMonth: nextMode == MobileViewMode.split);
    controller.setViewMode(nextMode);
  }

  void _openComposer(
    BuildContext context, {
    CalendarEvent? editing,
    DateTime? occurrenceDate,
    DateTime? date,
    int? startMin,
    int? endMin,
    String? initialNlQuery,
    bool initialTodoMode = false,
    String? initialTitle,
    String? initialNotes,
    CalendarColor? initialColor,
  }) {
    final defStart = (((controller.nowMins ~/ 60) + 1).clamp(8, 22)) * 60;
    final resolvedDate = date ?? occurrenceDate ?? controller.selectedDate;
    final resolvedStart = startMin ?? defStart;
    final resolvedEnd = endMin ?? (defStart + 60).clamp(15, 24 * 60);
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) => Day0ComposerSheet(
          controller: controller,
          pal: Day0Palette.forTheme(
            controller.prefs.darkMode,
            controller.prefs.colorScheme,
          ),
          txt: UiText(controller.prefs.lang),
          editing: editing,
          occurrenceDate: occurrenceDate,
          initialDate: resolvedDate,
          initialStartMin: resolvedStart,
          initialEndMin: resolvedEnd,
          initialNlQuery: initialNlQuery,
          initialTodoMode: initialTodoMode,
          initialTitle: initialTitle,
          initialNotes: initialNotes,
          initialColor: initialColor,
        ),
      ),
    ).whenComplete(() {
      if (mounted && controller.nlPicking && _yearViewOpen) {
        setState(() => _yearViewOpen = false);
      }
    });
  }

  void _openSettings(
    BuildContext context, {
    bool openBackupOnStart = false,
    SettingsInitialSubpage initialSubpage = SettingsInitialSubpage.root,
  }) {
    showSettingsSheet(
      context,
      controller: controller,
      pal: Day0Palette.forTheme(
        controller.prefs.darkMode,
        controller.prefs.colorScheme,
      ),
      txt: UiText(controller.prefs.lang),
      weatherService: widget.weatherService,
      syncService: widget.syncService,
      updaterService: widget.updaterService,
      openBackupOnStart: openBackupOnStart,
      initialSubpage: initialSubpage,
    );
  }

  void _openTodos(BuildContext context) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) => Day0TodoSheet(
          controller: controller,
          pal: Day0Palette.forTheme(
            controller.prefs.darkMode,
            controller.prefs.colorScheme,
          ),
          txt: UiText(controller.prefs.lang),
          onJumpToEvent: (ev, day) {
            _spatialMorphCtrl.syncRestMode(isMonth: false);
            controller.selectDate(day);
            if (_yearViewOpen) {
              setState(() => _yearViewOpen = false);
            }
            controller.setViewMode(MobileViewMode.timeline);
            controller.openPeek(ev, day);
          },
        ),
      ),
    );
  }

  void _openSearch(BuildContext context) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) => Day0SearchSheet(
          controller: controller,
          pal: Day0Palette.forTheme(
            controller.prefs.darkMode,
            controller.prefs.colorScheme,
          ),
          txt: UiText(controller.prefs.lang),
          onJumpToEvent: (ev, day) {
            _spatialMorphCtrl.syncRestMode(isMonth: false);
            controller.selectDate(day);
            if (_yearViewOpen) {
              setState(() => _yearViewOpen = false);
            }
            controller.setViewMode(MobileViewMode.timeline);
            controller.openPeek(ev, day);
          },
        ),
      ),
    );
  }

  void _openViewOptions(BuildContext context) {
    HapticFeedback.selectionClick();
    showViewOptionsSheet(
      context,
      controller: controller,
      pal: Day0Palette.forTheme(
        controller.prefs.darkMode,
        controller.prefs.colorScheme,
      ),
      txt: UiText(controller.prefs.lang),
      isYearView: _showYearView,
    );
  }

  @override
  Widget build(BuildContext context) {
    final txt = UiText(controller.prefs.lang);
    if (!controller.initialized) {
      return Scaffold(
        backgroundColor: pal.bgWindow,
        body: Center(
          child: controller.initError != null
              ? Padding(
                  padding: const EdgeInsets.all(24),
                  child: Text(
                    controller.initError!,
                    style: TextStyle(color: pal.nowRed, fontSize: 13),
                  ),
                )
              : CircularProgressIndicator(
                  strokeWidth: 2.2,
                  color: pal.todayBadgeBg,
                ),
        ),
      );
    }

    final showYearView = _showYearView;
    final hasOverlayToPop =
        controller.nlPicking ||
        controller.peekEvent != null ||
        controller.peekStItem != null ||
        showYearView;
    final reduce = day0ReduceMotion(context);

    return AnimatedBuilder(
      animation: Listenable.merge([
        widget.weatherService,
        widget.updaterService,
        widget.syncService,
      ]),
      builder: (context, _) {
        final weatherByDate = controller.prefs.weatherEnabled
            ? widget.weatherService.forecastByDate
            : const <String, DailyWeather>{};

        return PopScope(
          canPop: !hasOverlayToPop,
          onPopInvokedWithResult: (didPop, _) {
            if (didPop) return;
            if (controller.nlPicking) {
              controller.exitNlPicking();
            } else if (controller.peekEvent != null) {
              controller.closePeek();
            } else if (controller.peekStItem != null) {
              controller.closeStPeek();
            } else if (showYearView) {
              setState(() => _yearViewOpen = false);
            }
          },
          child: Scaffold(
            backgroundColor: pal.bgWindow,
            body: SafeArea(
              bottom: false,
              child: Stack(
                children: [
                  Column(
                    children: [
                      _buildTopBar(context, txt, reduce, showYearView),
                      _buildConflictBanner(context, txt, reduce),
                      Expanded(
                        child: AnimatedSwitcher(
                          duration: reduce
                              ? Duration.zero
                              : const Duration(milliseconds: 240),
                          switchInCurve: kDay0CurveOut,
                          switchOutCurve: Curves.easeInCubic,
                          transitionBuilder: (child, anim) {
                            if (reduce) return child;
                            return FadeTransition(
                              opacity: anim,
                              child: ScaleTransition(
                                scale: Tween<double>(
                                  begin: 0.985,
                                  end: 1.0,
                                ).animate(anim),
                                child: child,
                              ),
                            );
                          },
                          child: showYearView
                              ? Day0YearView(
                                  key: const ValueKey('view-year'),
                                  controller: controller,
                                  pal: pal,
                                  txt: txt,
                                  year: _focusedYear,
                                  weatherByDate: weatherByDate,
                                  onYearChanged: (y) {
                                    if (_focusedYear != y) {
                                      setState(() => _focusedYear = y);
                                    }
                                  },
                                  onSelectMonth: _openMonthFromYear,
                                  onOpenDayInTimeline: _openDayInTimeline,
                                  onCreateEvent: (d) =>
                                      _openComposer(context, date: d),
                                  onEditEvent: (ev) =>
                                      _openComposer(context, editing: ev),
                                  onEditOccurrence: (ev, occDay) =>
                                      _openComposer(
                                        context,
                                        editing: ev,
                                        occurrenceDate: occDay,
                                      ),
                                )
                              : switch (controller.viewMode) {
                                  MobileViewMode.list => Day0ListView(
                                    key: const ValueKey('view-list'),
                                    controller: controller,
                                    pal: pal,
                                    txt: txt,
                                    weatherByDate: weatherByDate,
                                  ),
                                  MobileViewMode.split ||
                                  MobileViewMode.timeline =>
                                    Day0SpatialMorphStage(
                                      key: const ValueKey('view-spatial-pair'),
                                      controller: _spatialMorphCtrl,
                                      isMonthAtRest:
                                          controller.viewMode ==
                                          MobileViewMode.split,
                                      visibleMonth: controller.focusedMonth,
                                      weekStart: DateTime.monday,
                                      splitMode: controller
                                          .mobileUiState
                                          .monthSplitMode,
                                      splitCollapsed: _monthSplitCollapsed,
                                      pal: pal,
                                      timelineBuilder: (ctx) => Day0TimelineView(
                                        key: const ValueKey('view-timeline'),
                                        controller: controller,
                                        pal: pal,
                                        txt: txt,
                                        weatherByDate: weatherByDate,
                                        onCreateAtSlot: (d, s, e) =>
                                            _openComposer(
                                              context,
                                              date: d,
                                              startMin: s,
                                              endMin: e,
                                            ),
                                        onDayHeaderLongPress: (day, _) {
                                          showDayMarkerSheet(
                                            context,
                                            controller: controller,
                                            pal: Day0Palette.forTheme(
                                              controller.prefs.darkMode,
                                              controller.prefs.colorScheme,
                                            ),
                                            txt: UiText(controller.prefs.lang),
                                            day: day,
                                            allowDarkCell: false,
                                          );
                                        },
                                        onSpatialMorphBegin: (focalDay) {
                                          controller.setFocusedMonth(focalDay);
                                          if (!_spatialMorphCtrl.active.value &&
                                              _monthSplitCollapsed) {
                                            setState(
                                              () =>
                                                  _monthSplitCollapsed = false,
                                            );
                                          }
                                          _spatialMorphCtrl.splitMode =
                                              controller
                                                  .mobileUiState
                                                  .monthSplitMode;
                                          _spatialMorphCtrl.beginGesture(
                                            initialT: 0.0,
                                            focalDate: focalDay,
                                            daysCount: controller.timelineDays,
                                          );
                                          _gestureBaseT =
                                              _spatialMorphCtrl.progress.value;
                                        },
                                        onSpatialMorphUpdate: (morphT) {
                                          final nextT =
                                              _gestureBaseT +
                                              morphT * (1.0 - _gestureBaseT);
                                          _spatialMorphCtrl.updateGesture(
                                            nextT,
                                          );
                                        },
                                        onSpatialMorphEnd: (velocity) {
                                          final scaledVel =
                                              velocity * (1.0 - _gestureBaseT);
                                          _spatialMorphCtrl.endGesture(
                                            velocity: scaledVel,
                                            reduceMotion: day0ReduceMotion(
                                              context,
                                            ),
                                            onCommitToMonth: (toMonth) {
                                              if (toMonth) {
                                                controller.selectDate(
                                                  _spatialMorphCtrl.focalDate,
                                                );
                                                controller.setViewMode(
                                                  MobileViewMode.split,
                                                );
                                              } else {
                                                controller.setViewMode(
                                                  MobileViewMode.timeline,
                                                );
                                              }
                                            },
                                          );
                                        },
                                        focalPulseDate:
                                            _spatialMorphCtrl.focalPulseDate,
                                        focalPulseProgress: _spatialMorphCtrl
                                            .focalPulseProgress,
                                      ),
                                      monthBuilder: (ctx) => Day0MonthView(
                                        key: const ValueKey('view-month'),
                                        controller: controller,
                                        pal: pal,
                                        txt: txt,
                                        weatherByDate: weatherByDate,
                                        onZoomOutToYear: _openYearView,
                                        onOpenDayInTimeline: _openDayInTimeline,
                                        onCreateEvent: (d) =>
                                            _openComposer(context, date: d),
                                        onEditEvent: (ev) =>
                                            _openComposer(context, editing: ev),
                                        onEditOccurrence: (ev, occDay) =>
                                            _openComposer(
                                              context,
                                              editing: ev,
                                              occurrenceDate: occDay,
                                            ),
                                        onSpatialMorphBegin: (focalDay) {
                                          _spatialMorphCtrl.splitMode =
                                              controller
                                                  .mobileUiState
                                                  .monthSplitMode;
                                          _spatialMorphCtrl.beginGesture(
                                            initialT: 1.0,
                                            focalDate: focalDay,
                                            daysCount: controller.timelineDays,
                                          );
                                          _gestureBaseT =
                                              _spatialMorphCtrl.progress.value;
                                        },
                                        onSpatialMorphUpdate: (morphT) {
                                          final nextT = morphT * _gestureBaseT;
                                          _spatialMorphCtrl.updateGesture(
                                            nextT,
                                          );
                                        },
                                        onSpatialMorphEnd: (velocity) {
                                          final scaledVel =
                                              velocity * _gestureBaseT;
                                          _spatialMorphCtrl.endGesture(
                                            velocity: scaledVel,
                                            reduceMotion: day0ReduceMotion(
                                              context,
                                            ),
                                            onCommitToMonth: (toMonth) {
                                              if (!toMonth) {
                                                controller.selectDate(
                                                  _spatialMorphCtrl.focalDate,
                                                );
                                                controller.setViewMode(
                                                  MobileViewMode.timeline,
                                                );
                                              } else {
                                                controller.setViewMode(
                                                  MobileViewMode.split,
                                                );
                                              }
                                            },
                                          );
                                        },
                                        focalPulseDate:
                                            _spatialMorphCtrl.focalPulseDate,
                                        focalPulseProgress: _spatialMorphCtrl
                                            .focalPulseProgress,
                                        onSplitCollapsedChanged: (collapsed) {
                                          if (_monthSplitCollapsed !=
                                                  collapsed &&
                                              mounted) {
                                            setState(
                                              () => _monthSplitCollapsed =
                                                  collapsed,
                                            );
                                          }
                                        },
                                      ),
                                    ),
                                  MobileViewMode.weekGrid => Day0WeekGridView(
                                    key: const ValueKey('view-weekgrid'),
                                    controller: controller,
                                    pal: pal,
                                    txt: txt,
                                    onCreateForDate: (d) =>
                                        _openComposer(context, date: d),
                                  ),
                                  MobileViewMode.screenTime =>
                                    Day0ScreenTimeView(
                                      key: const ValueKey('view-screentime'),
                                      controller: controller,
                                      pal: pal,
                                      txt: txt,
                                      onOpenBackupSettings: () => _openSettings(
                                        context,
                                        openBackupOnStart: true,
                                      ),
                                    ),
                                },
                        ),
                      ),
                    ],
                  ),
                  if (controller.nlPicking)
                    _buildNlPickingBar(context, txt)
                  else if (controller.peekEvent != null)
                    Day0PeekDetailSheet(
                      controller: controller,
                      pal: pal,
                      txt: txt,
                      onEdit: (ev) {
                        final occ = controller.peekEventDate;
                        controller.closePeek();
                        _openComposer(
                          context,
                          editing: ev,
                          occurrenceDate: occ,
                        );
                      },
                      onEditOccurrence: (ev, occ) {
                        controller.closePeek();
                        _openComposer(
                          context,
                          editing: ev,
                          occurrenceDate: occ,
                        );
                      },
                    )
                  else if (controller.peekStItem != null)
                    Day0ScreenTimePeekSheet(
                      controller: controller,
                      pal: pal,
                      txt: txt,
                      onConvertToEvent: (StInspectorItem item) {
                        controller.closeStPeek();
                        final lines = <String>[
                          if (item.primaryTitle != null &&
                              item.primaryTitle!.isNotEmpty &&
                              item.primaryTitle != item.suggestedTitle)
                            item.primaryTitle!,
                          for (final app in item.apps.take(4))
                            '${app.displayName} ${formatDurationMs(app.durationMs)}',
                        ];
                        _openComposer(
                          context,
                          date: item.date,
                          startMin: item.startMin,
                          endMin: item.endMin,
                          initialTitle: item.suggestedTitle,
                          initialNotes: lines.isEmpty ? null : lines.join('\n'),
                          initialColor: item.suggestedColor,
                        );
                      },
                    )
                  else
                    _buildFloatingDock(context, txt, reduce, showYearView),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  static DateTime _isoWeekMonday(DateTime d) {
    final day = dateOnly(d);
    return DateTime(day.year, day.month, day.day - (day.weekday - 1));
  }

  int _sumStSummaries(DateTime start, DateTime end) {
    final today = dateOnly(controller.today);
    var total = 0;
    for (final s in controller.stSummaries(start: start, end: end).values) {
      if (dateOnly(s.date).isAfter(today)) continue;
      total += s.totalActiveMs;
    }
    return total;
  }

  Widget _buildTopBar(
    BuildContext context,
    UiText txt,
    bool reduce,
    bool showYearView,
  ) {
    final activeDate = controller.selectedDate;
    final today = dateOnly(controller.today);
    final stDate = dateOnly(activeDate).isAfter(today)
        ? today
        : dateOnly(activeDate);
    final stWeekNum = isoWeekNumber(stDate);
    final monthAnchor = controller.viewMode == MobileViewMode.split
        ? controller.focusedMonth
        : activeDate;
    final weekNum = isoWeekNumber(activeDate);
    final pending = controller.pendingTodoCount;
    final isOffToday = showYearView
        ? _focusedYear != today.year
        : switch (controller.viewMode) {
            MobileViewMode.split =>
              monthAnchor.year != today.year ||
                  monthAnchor.month != today.month,
            MobileViewMode.screenTime => switch (controller.stRange) {
              ScreenTimeRange.day => stDate != today,
              ScreenTimeRange.week =>
                _isoWeekMonday(stDate) != _isoWeekMonday(today),
              ScreenTimeRange.month =>
                stDate.year != today.year || stDate.month != today.month,
              ScreenTimeRange.year => stDate.year != today.year,
            },
            _ => activeDate != today,
          };

    final Widget titleSlot;
    if (showYearView) {
      titleSlot = Text(
        '$_focusedYear',
        maxLines: 1,
        softWrap: false,
        style: TextStyle(
          fontSize: 22,
          fontWeight: FontWeight.w800,
          letterSpacing: -0.4,
          color: pal.textPrimary,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      );
    } else if (controller.viewMode == MobileViewMode.split) {
      titleSlot = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: _openYearView,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.baseline,
          textBaseline: TextBaseline.alphabetic,
          children: [
            Icon(
              Icons.chevron_left_rounded,
              size: 18,
              color: pal.todayBadgeBg,
            ),
            Text(
              '${monthAnchor.year}',
              style: TextStyle(
                fontSize: 13.5,
                fontWeight: FontWeight.w600,
                color: pal.todayBadgeBg,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            const SizedBox(width: 8),
            Text(
              '${monthAnchor.month}月',
              style: TextStyle(
                fontSize: 20,
                fontWeight: FontWeight.w800,
                letterSpacing: -0.3,
                color: pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      );
    } else if (controller.viewMode == MobileViewMode.screenTime) {
      final String stTitle;
      final String stSub;
      switch (controller.stRange) {
        case ScreenTimeRange.day:
          stTitle =
              '${stDate.month}月${stDate.day}日 ${weekdayShort(stDate, controller.prefs.lang)}';
          final summary = controller.stSummaries(
            start: stDate,
            end: stDate,
          )[formatIsoDate(stDate)];
          stSub = (summary != null && summary.totalActiveMs > 0)
              ? formatDurationMs(summary.totalActiveMs)
              : 'W$stWeekNum';
        case ScreenTimeRange.week:
          final weekMon = _isoWeekMonday(stDate);
          final weekSun = DateTime(
            weekMon.year,
            weekMon.month,
            weekMon.day + 6,
          );
          stTitle =
              '${weekMon.month}/${weekMon.day} – ${weekSun.month}/${weekSun.day}';
          final totalMs = _sumStSummaries(weekMon, weekSun);
          stSub = totalMs > 0
              ? 'W$stWeekNum  ${formatDurationMs(totalMs)}'
              : 'W$stWeekNum';
        case ScreenTimeRange.month:
          stTitle = txt.monthTitle(stDate);
          final totalMs = _sumStSummaries(
            DateTime(stDate.year, stDate.month, 1),
            DateTime(stDate.year, stDate.month + 1, 0),
          );
          stSub = totalMs > 0 ? formatDurationMs(totalMs) : '${stDate.year}';
        case ScreenTimeRange.year:
          stTitle = '${stDate.year}';
          final totalMs = _sumStSummaries(
            DateTime(stDate.year, 1, 1),
            DateTime(stDate.year, 12, 31),
          );
          stSub = totalMs > 0 ? formatDurationMs(totalMs) : txt.screenTime;
      }
      titleSlot = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            stTitle,
            maxLines: 1,
            softWrap: false,
            style: TextStyle(
              fontSize: 20,
              fontWeight: FontWeight.w800,
              letterSpacing: -0.3,
              color: pal.textPrimary,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          Text(
            stSub,
            maxLines: 1,
            softWrap: false,
            style: TextStyle(
              fontSize: 11,
              fontWeight: FontWeight.w500,
              color: pal.textMuted,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
      );
    } else {
      titleSlot = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: _openYearView,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              txt.monthTitle(activeDate),
              maxLines: 1,
              softWrap: false,
              style: TextStyle(
                fontSize: 20,
                fontWeight: FontWeight.w800,
                letterSpacing: -0.3,
                color: pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            Text(
              'W$weekNum',
              maxLines: 1,
              softWrap: false,
              style: TextStyle(
                fontSize: 11,
                fontWeight: FontWeight.w500,
                color: pal.textMuted,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      );
    }

    return Container(
      padding: const EdgeInsets.fromLTRB(16, 8, 12, 6),
      color: pal.bgWindow,
      child: Row(
        children: [
          Expanded(
            child: Align(
              alignment: Alignment.centerLeft,
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerLeft,
                child: titleSlot,
              ),
            ),
          ),
          const SizedBox(width: 8),
          // 条件「今天」胶囊：仅偏离今日时显现，归零即隐去
          AnimatedSwitcher(
            duration: reduce ? Duration.zero : const Duration(milliseconds: 180),
            transitionBuilder: (child, anim) => FadeTransition(
              opacity: anim,
              child: ScaleTransition(
                scale: Tween<double>(begin: 0.9, end: 1.0).animate(anim),
                child: child,
              ),
            ),
            child: isOffToday
                ? GestureDetector(
                    key: const ValueKey('top-today-pill'),
                    onTap: () {
                      HapticFeedback.selectionClick();
                      controller.jumpToday();
                      if (showYearView) {
                        setState(() => _focusedYear = controller.today.year);
                      }
                    },
                    child: Container(
                      height: 30,
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      margin: const EdgeInsets.only(right: 6),
                      decoration: BoxDecoration(
                        color: pal.todayBadgeBg.withValues(
                          alpha: pal.dark ? 0.22 : 0.12,
                        ),
                        borderRadius: BorderRadius.circular(999),
                      ),
                      alignment: Alignment.center,
                      child: Text(
                        txt.today,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                          color: pal.todayBadgeBg,
                        ),
                      ),
                    ),
                  )
                : const SizedBox.shrink(key: ValueKey('top-today-empty')),
          ),
          // 待办计数胶囊（无 `·` 拼接）
          GestureDetector(
            key: const ValueKey('top-todo-pill'),
            onTap: () {
              HapticFeedback.selectionClick();
              _openTodos(context);
            },
            child: Container(
              height: 34,
              padding: const EdgeInsets.symmetric(horizontal: 10),
              margin: const EdgeInsets.only(right: 6),
              decoration: BoxDecoration(
                color: pal.bgPill,
                borderRadius: BorderRadius.circular(999),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    Icons.checklist_rounded,
                    size: 16,
                    color: pal.textSecondary,
                  ),
                  if (pending > 0) ...[
                    const SizedBox(width: 4),
                    Text(
                      '$pending',
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w600,
                        color: pal.textPrimary,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
          // 唯一动作胶囊（+ / 🔍 / ⚙）
          Container(
            height: 34,
            padding: const EdgeInsets.symmetric(horizontal: 3),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                _topCircleBtn(Icons.add_rounded, () {
                  HapticFeedback.lightImpact();
                  _openComposer(context);
                }),
                _topCircleBtn(Icons.search_rounded, () {
                  HapticFeedback.selectionClick();
                  _openSearch(context);
                }),
                _topCircleBtn(
                  Icons.settings_outlined,
                  () {
                    HapticFeedback.selectionClick();
                    _openSettings(context);
                  },
                  showBadgeDot:
                      widget.updaterService.hasUnskippedUpdate(
                        controller.prefs,
                      ) ||
                      widget.syncService.pendingConflict != null,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildConflictBanner(
    BuildContext context,
    UiText txt,
    bool reduce,
  ) {
    final conflict = widget.syncService.conflictBannerVisible
        ? widget.syncService.pendingConflict
        : null;
    final amber = pal.card(CalendarColor.amber).bar;

    return AnimatedSize(
      duration: reduce ? Duration.zero : kDay0DurationControl,
      curve: kDay0CurveOut,
      alignment: Alignment.topCenter,
      child: conflict == null
          ? const SizedBox.shrink()
          : Padding(
              padding: const EdgeInsets.fromLTRB(12, 2, 12, 6),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(14),
                child: BackdropFilter(
                  filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
                  child: Container(
                    key: const ValueKey('home-conflict-banner'),
                    padding: const EdgeInsets.fromLTRB(11, 7, 6, 7),
                    decoration: BoxDecoration(
                      color: pal.bgElevated.withValues(
                        alpha: pal.dark ? 0.90 : 0.92,
                      ),
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(
                        color: amber.withValues(alpha: pal.dark ? 0.45 : 0.38),
                        width: 0.9,
                      ),
                    ),
                    child: Row(
                      children: [
                        Container(
                          width: 8,
                          height: 8,
                          decoration: BoxDecoration(
                            color: amber,
                            shape: BoxShape.circle,
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                            txt.syncConflictTitle,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 13,
                              fontWeight: FontWeight.w600,
                              color: pal.textPrimary,
                            ),
                          ),
                        ),
                        const SizedBox(width: 6),
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: amber.withValues(
                              alpha: pal.dark ? 0.22 : 0.14,
                            ),
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            conflict.isRollbackOnly
                                ? txt.rollbackTag
                                : '${conflict.conflictCount}',
                            maxLines: 1,
                            style: TextStyle(
                              fontSize: 11.5,
                              fontWeight: FontWeight.w700,
                              color: amber,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        GestureDetector(
                          key: const ValueKey('home-conflict-resolve'),
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            _openSettings(
                              context,
                              initialSubpage: SettingsInitialSubpage.conflict,
                            );
                          },
                          child: Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 11,
                              vertical: 5,
                            ),
                            decoration: BoxDecoration(
                              color: pal.todayBadgeBg,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 72),
                              child: FittedBox(
                                fit: BoxFit.scaleDown,
                                child: Text(
                                  txt.resolveAction,
                                  maxLines: 1,
                                  softWrap: false,
                                  style: TextStyle(
                                    fontSize: 12,
                                    fontWeight: FontWeight.w600,
                                    color: pal.todayBadgeFg,
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                        const SizedBox(width: 2),
                        GestureDetector(
                          key: const ValueKey('home-conflict-dismiss'),
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            widget.syncService.dismissConflictBanner();
                          },
                          child: SizedBox(
                            width: 28,
                            height: 28,
                            child: Icon(
                              Icons.close_rounded,
                              size: 16,
                              color: pal.textMuted,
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

  Widget _topCircleBtn(
    IconData icon,
    VoidCallback onTap, {
    bool showBadgeDot = false,
  }) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: SizedBox(
        width: 31,
        height: 32,
        child: Stack(
          alignment: Alignment.center,
          children: [
            Icon(icon, size: 18.5, color: pal.textPrimary),
            if (showBadgeDot)
              Positioned(
                top: 5,
                right: 5,
                child: Container(
                  width: 6,
                  height: 6,
                  decoration: BoxDecoration(
                    color: pal.nowRed,
                    shape: BoxShape.circle,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  /// 4/5 槽动态胶囊浮岛（支持标准双层 / 精简单层单容器形变 + 1:1 横向拖滑切换）。
  Widget _buildFloatingDock(
    BuildContext context,
    UiText txt,
    bool reduce,
    bool showYearView,
  ) {
    final isCompact = controller.dockStyle == MobileDockStyle.compact;
    final collapsed = !isCompact && controller.dockCollapsed && !showYearView;
    final upNext = controller.upNextInfo;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final modes = _activeDockModes;
    final labels = [
      txt.viewDockAgenda,
      txt.viewDockTimeline,
      txt.viewDockWeekGrid,
      txt.viewDockMonth,
      if (controller.prefs.screenTimeEnabled) txt.viewDockScreenTime,
    ];
    final rawIdx = modes.indexOf(controller.viewMode);
    final selectedSlot = rawIdx >= 0 ? rawIdx : 1;
    final dockPillFontSize = controller.prefs.lang == AppLang.ja ? 11.5 : 12.0;

    Widget buildUpNextRow({bool compact = false}) {
      if (upNext == null) {
        return Text(
          txt.noEvents,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          textAlign: TextAlign.center,
          style: TextStyle(
            fontSize: 12,
            fontWeight: FontWeight.w500,
            color: pal.textMuted,
          ),
        );
      }
      final badgeText = upNext.isOngoing
          ? txt.nowPrefix
          : txt.inDuration(upNext.diffMins);
      final badgeColor = upNext.isOngoing ? pal.nowRed : pal.todayBadgeBg;
      return Row(
        mainAxisSize: compact ? MainAxisSize.min : MainAxisSize.max,
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
            decoration: BoxDecoration(
              color: badgeColor.withValues(alpha: pal.dark ? 0.22 : 0.12),
              borderRadius: BorderRadius.circular(999),
            ),
            child: Text(
              badgeText,
              style: TextStyle(
                fontSize: 10.5,
                fontWeight: FontWeight.w600,
                color: badgeColor,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              upNext.event.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: compact ? pal.textPrimary : pal.textSecondary,
              ),
            ),
          ),
        ],
      );
    }

    return Positioned(
      left: 12,
      right: 12,
      bottom: bottomSafe + 10,
      child: MediaQuery.withClampedTextScaling(
        maxScaleFactor: 1.15,
        child: AnimatedSwitcher(
          duration: reduce ? Duration.zero : const Duration(milliseconds: 240),
          switchInCurve: kDay0CurveOut,
          switchOutCurve: Curves.easeInCubic,
          transitionBuilder: (child, anim) {
            if (reduce) return child;
            return FadeTransition(
              opacity: anim,
              child: ScaleTransition(
                scale: Tween<double>(begin: 0.94, end: 1.0).animate(anim),
                alignment: Alignment.bottomCenter,
                child: child,
              ),
            );
          },
          child: collapsed
              ? Center(
                  key: const ValueKey('dock-collapsed'),
                  child: GestureDetector(
                    onTap: () {
                      HapticFeedback.selectionClick();
                      controller.setDockCollapsed(false);
                    },
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(999),
                      child: BackdropFilter(
                        filter: ImageFilter.blur(sigmaX: 18, sigmaY: 18),
                        child: Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 12,
                            vertical: 7,
                          ),
                          decoration: BoxDecoration(
                            color: pal.bgElevated.withValues(alpha: 0.90),
                            borderRadius: BorderRadius.circular(999),
                            border: Border.all(color: pal.border),
                            boxShadow: [
                              BoxShadow(
                                color: Colors.black.withValues(
                                  alpha: pal.dark ? 0.35 : 0.08,
                                ),
                                blurRadius: 14,
                                offset: const Offset(0, 4),
                              ),
                            ],
                          ),
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 240),
                            child: buildUpNextRow(compact: true),
                          ),
                        ),
                      ),
                    ),
                  ),
                )
              : TweenAnimationBuilder<double>(
                  key: const ValueKey('dock-expanded'),
                  tween: Tween<double>(
                    begin: isCompact ? 1.0 : 0.0,
                    end: isCompact ? 1.0 : 0.0,
                  ),
                  duration: reduce ? Duration.zero : kDay0DurationControl,
                  curve: kDay0CurveOut,
                  builder: (context, compactT, _) {
                    final radius = lerpDouble(26.0, 23.0, compactT)!;
                    final padH = lerpDouble(8.0, 5.0, compactT)!;
                    final padTop = lerpDouble(8.0, 5.0, compactT)!;
                    final padBottom = lerpDouble(4.0, 5.0, compactT)!;
                    final bottomFactor = (1.0 - compactT).clamp(0.0, 1.0);
                    final bottomOpacity = (1.0 - compactT * 1.4).clamp(
                      0.0,
                      1.0,
                    );

                    return ClipRRect(
                      borderRadius: BorderRadius.circular(radius),
                      child: BackdropFilter(
                        filter: ImageFilter.blur(sigmaX: 20, sigmaY: 20),
                        child: Container(
                          padding: EdgeInsets.fromLTRB(
                            padH,
                            padTop,
                            padH,
                            padBottom,
                          ),
                          decoration: BoxDecoration(
                            color: pal.bgElevated.withValues(alpha: 0.92),
                            borderRadius: BorderRadius.circular(radius),
                            border: Border.all(color: pal.border),
                            boxShadow: [
                              BoxShadow(
                                color: Colors.black.withValues(
                                  alpha: pal.dark ? 0.42 : 0.11,
                                ),
                                blurRadius: 22,
                                offset: const Offset(0, 8),
                              ),
                            ],
                          ),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Row(
                                children: [
                                  Expanded(
                                    child: SlidingSegmentedPill(
                                      key: const ValueKey('dock-segmented-pill'),
                                      labels: labels,
                                      selectedIndex: showYearView
                                          ? null
                                          : selectedSlot,
                                      enableHorizontalScrub: true,
                                      onSelected: (idx) =>
                                          _switchDockMode(modes[idx]),
                                      pal: pal,
                                      height: 36,
                                      fontSize: dockPillFontSize,
                                    ),
                                  ),
                                  if (isCompact || compactT > 0.001)
                                    ClipRect(
                                      child: Align(
                                        alignment: Alignment.centerRight,
                                        widthFactor: compactT.clamp(0.0, 1.0),
                                        child: Opacity(
                                          opacity: compactT.clamp(0.0, 1.0),
                                          child: IgnorePointer(
                                            ignoring: !isCompact,
                                            child: Padding(
                                              padding: const EdgeInsets.only(
                                                left: 4,
                                              ),
                                              child: GestureDetector(
                                                key: isCompact
                                                    ? const ValueKey(
                                                        'dock-view-options',
                                                      )
                                                    : null,
                                                behavior:
                                                    HitTestBehavior.opaque,
                                                onTap: () =>
                                                    _openViewOptions(context),
                                                child: SizedBox(
                                                  width: 38,
                                                  height: 36,
                                                  child: Center(
                                                    child: Container(
                                                      width: 34,
                                                      height: 34,
                                                      decoration: BoxDecoration(
                                                        color: pal.bgPill,
                                                        shape: BoxShape.circle,
                                                      ),
                                                      alignment:
                                                          Alignment.center,
                                                      child: Icon(
                                                        Icons.tune_rounded,
                                                        size: 17,
                                                        color:
                                                            pal.textSecondary,
                                                      ),
                                                    ),
                                                  ),
                                                ),
                                              ),
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                ],
                              ),
                              if (!isCompact || compactT < 0.999)
                                ClipRect(
                                  child: Align(
                                    alignment: Alignment.topCenter,
                                    heightFactor: bottomFactor,
                                    child: Opacity(
                                      opacity: bottomOpacity,
                                      child: IgnorePointer(
                                        ignoring: isCompact,
                                        child: SizedBox(
                                          height: 34,
                                          child: Row(
                                            children: [
                                              GestureDetector(
                                                behavior:
                                                    HitTestBehavior.opaque,
                                                onTap: () {
                                                  HapticFeedback.selectionClick();
                                                  controller.jumpToday();
                                                  if (showYearView) {
                                                    setState(
                                                      () => _focusedYear =
                                                          controller
                                                              .today
                                                              .year,
                                                    );
                                                  }
                                                },
                                                child: SizedBox(
                                                  width: 38,
                                                  height: 34,
                                                  child: Padding(
                                                    padding:
                                                        const EdgeInsets.only(
                                                          top: 2,
                                                        ),
                                                    child: Center(
                                                      child: Icon(
                                                        Icons.schedule_rounded,
                                                        size: 15.5,
                                                        color:
                                                            upNext?.isOngoing ==
                                                                true
                                                            ? pal.nowRed
                                                            : pal.textMuted,
                                                      ),
                                                    ),
                                                  ),
                                                ),
                                              ),
                                              const SizedBox(width: 2),
                                              Expanded(
                                                child: GestureDetector(
                                                  behavior:
                                                      HitTestBehavior.opaque,
                                                  onTap: upNext == null
                                                      ? null
                                                      : () {
                                                          HapticFeedback.selectionClick();
                                                          if (_yearViewOpen) {
                                                            setState(
                                                              () =>
                                                                  _yearViewOpen =
                                                                      false,
                                                            );
                                                          }
                                                          controller.openPeek(
                                                            upNext.event,
                                                            controller.today,
                                                          );
                                                        },
                                                  child: SizedBox(
                                                    height: 34,
                                                    child: Padding(
                                                      padding:
                                                          const EdgeInsets.only(
                                                            top: 2,
                                                          ),
                                                      child: Center(
                                                        child: buildUpNextRow(),
                                                      ),
                                                    ),
                                                  ),
                                                ),
                                              ),
                                              const SizedBox(width: 2),
                                              GestureDetector(
                                                key: !isCompact
                                                    ? const ValueKey(
                                                        'dock-view-options',
                                                      )
                                                    : null,
                                                behavior:
                                                    HitTestBehavior.opaque,
                                                onTap: () =>
                                                    _openViewOptions(context),
                                                child: SizedBox(
                                                  width: 38,
                                                  height: 34,
                                                  child: Padding(
                                                    padding:
                                                        const EdgeInsets.only(
                                                          top: 2,
                                                        ),
                                                    child: Center(
                                                      child: Icon(
                                                        Icons.tune_rounded,
                                                        size: 17,
                                                        color:
                                                            pal.textSecondary,
                                                      ),
                                                    ),
                                                  ),
                                                ),
                                              ),
                                            ],
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                    );
                  },
                ),
        ),
      ),
    );
  }

  Widget _buildNlPickingBar(BuildContext context, UiText txt) {
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    return Positioned(
      left: 14,
      right: 14,
      bottom: bottomSafe + 12,
      child: Container(
        height: 48,
        padding: const EdgeInsets.fromLTRB(14, 0, 8, 0),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(color: pal.border),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: 0.16),
              blurRadius: 18,
              offset: const Offset(0, 6),
            ),
          ],
        ),
        child: Row(
          children: [
            Container(
              width: 8,
              height: 8,
              decoration: const BoxDecoration(
                color: Color(0xFF38D27E),
                shape: BoxShape.circle,
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                controller.nlPickingQuery,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
            ),
            const SizedBox(width: 6),
            GestureDetector(
              onTap: () {
                final q = controller.nlPickingQuery;
                controller.exitNlPicking();
                _openComposer(context, initialNlQuery: q);
              },
              child: Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 5,
                ),
                decoration: BoxDecoration(
                  color: pal.bgPill,
                  borderRadius: BorderRadius.circular(999),
                ),
                child: Text(
                  txt.edit,
                  style: TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    color: pal.textPrimary,
                  ),
                ),
              ),
            ),
            const SizedBox(width: 4),
            GestureDetector(
              onTap: () => controller.exitNlPicking(),
              child: SizedBox(
                width: 30,
                height: 30,
                child: Icon(
                  Icons.close_rounded,
                  size: 16,
                  color: pal.textSecondary,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

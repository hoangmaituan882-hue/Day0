import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../services/sync_service.dart';
import '../services/updater_service.dart';
import '../services/weather_service.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/elastic_slider.dart';
import 'conflict_resolver_subpage.dart';
import 'settings_sync_subpages.dart';
import 'update_sheet.dart';

enum SettingsInitialSubpage { root, backup, conflict }

enum _SettingsSubpage { root, weatherCity, backup, conflict, icsSync, whatsNew }

Future<void> showSettingsSheet(
  BuildContext context, {
  required Day0Controller controller,
  required Day0Palette pal,
  required UiText txt,
  Day0WeatherService? weatherService,
  Day0SyncService? syncService,
  Day0UpdaterService? updaterService,
  bool openBackupOnStart = false,
  SettingsInitialSubpage initialSubpage = SettingsInitialSubpage.root,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    builder: (_) => Day0SettingsSheet(
      controller: controller,
      pal: pal,
      txt: txt,
      weatherService: weatherService,
      syncService: syncService,
      updaterService: updaterService,
      openBackupOnStart: openBackupOnStart,
      initialSubpage: initialSubpage,
    ),
  );
}

/// Day0 手机端 iOS Inset Grouped 单层设置底卡：
/// - 全部子页（城市搜索 / 备份与同步 / 冲突解决 / iCal 订阅 / 更新公告）均在单一底卡内横向滑入，严禁二级弹窗；
/// - 响应系统返回键：子页先逐级返回（冲突 -> 备份 -> 根设置页），根设置页再收起底卡；
/// - 实时响应主题、配色、语言与更新徽点变化。
class Day0SettingsSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final Day0WeatherService? weatherService;
  final Day0SyncService? syncService;
  final Day0UpdaterService? updaterService;
  final bool openBackupOnStart;
  final SettingsInitialSubpage initialSubpage;

  const Day0SettingsSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    this.weatherService,
    this.syncService,
    this.updaterService,
    this.openBackupOnStart = false,
    this.initialSubpage = SettingsInitialSubpage.root,
  });

  @override
  State<Day0SettingsSheet> createState() => _Day0SettingsSheetState();
}

class _Day0SettingsSheetState extends State<Day0SettingsSheet> {
  final ScrollController _backupScrollController = ScrollController();
  _SettingsSubpage _subpage = _SettingsSubpage.root;
  bool _forward = true;

  @override
  void initState() {
    super.initState();
    if (widget.initialSubpage == SettingsInitialSubpage.conflict &&
        widget.syncService?.pendingConflict != null) {
      _subpage = _SettingsSubpage.conflict;
    } else if ((widget.initialSubpage == SettingsInitialSubpage.backup ||
            widget.openBackupOnStart) &&
        widget.syncService != null) {
      _subpage = _SettingsSubpage.backup;
    }
  }

  @override
  void dispose() {
    final leaving = _subpage;
    if (leaving == _SettingsSubpage.weatherCity) {
      final ws = widget.weatherService;
      if (ws != null) {
        Future.microtask(ws.clearCityResults);
      }
    } else if (leaving == _SettingsSubpage.backup ||
        leaving == _SettingsSubpage.conflict) {
      final ss = widget.syncService;
      if (ss != null) {
        Future.microtask(() {
          ss.clearMessages();
          ss.clearRemoteRevisions();
        });
      }
    } else if (leaving == _SettingsSubpage.icsSync) {
      final ss = widget.syncService;
      if (ss != null) {
        Future.microtask(ss.clearMessages);
      }
    }
    _backupScrollController.dispose();
    super.dispose();
  }

  void _animateBackupScrollToTop() {
    if (!_backupScrollController.hasClients) return;
    if (day0ReduceMotion(context)) {
      _backupScrollController.jumpTo(0.0);
    } else {
      _backupScrollController.animateTo(
        0.0,
        duration: kDay0DurationControl,
        curve: kDay0CurveOut,
      );
    }
  }

  void _clearSubpageState(_SettingsSubpage leaving) {
    if (leaving == _SettingsSubpage.weatherCity) {
      widget.weatherService?.clearCityResults();
    } else if (leaving == _SettingsSubpage.backup) {
      widget.syncService?.clearMessages();
      widget.syncService?.clearRemoteRevisions();
    } else if (leaving == _SettingsSubpage.icsSync) {
      widget.syncService?.clearMessages();
    }
  }

  void _push(_SettingsSubpage target) {
    if (_subpage == target) return;
    HapticFeedback.selectionClick();
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _forward = true;
      _subpage = target;
    });
  }

  void _popSubpage() {
    if (_subpage == _SettingsSubpage.root) return;
    final leaving = _subpage;
    FocusManager.instance.primaryFocus?.unfocus();
    if (leaving == _SettingsSubpage.conflict && widget.syncService != null) {
      setState(() {
        _forward = false;
        _subpage = _SettingsSubpage.backup;
      });
      return;
    }
    _clearSubpageState(leaving);
    setState(() {
      _forward = false;
      _subpage = _SettingsSubpage.root;
    });
  }

  void _onConflictResolved() {
    if (!mounted) return;
    if (widget.initialSubpage == SettingsInitialSubpage.conflict) {
      final nav = Navigator.maybeOf(context);
      if (nav != null && nav.canPop()) {
        nav.pop();
        return;
      }
    }
    _popSubpage();
  }

  @override
  Widget build(BuildContext context) {
    final listenables = <Listenable>[
      widget.controller,
      if (widget.weatherService != null) widget.weatherService!,
      if (widget.syncService != null) widget.syncService!,
      if (widget.updaterService != null) widget.updaterService!,
    ];

    return AnimatedBuilder(
      animation: Listenable.merge(listenables),
      builder: (context, _) {
        final p = widget.controller.prefs;
        final pal = Day0Palette.forTheme(p.darkMode, p.colorScheme);
        final txt = UiText(p.lang);
        final reduce = day0ReduceMotion(context);
        final mq = MediaQuery.of(context);
        final screenH = mq.size.height;
        final viewInsets = mq.viewInsets.bottom;
        final bottomSafe = mq.padding.bottom;
        final availH = math.max(screenH - viewInsets - 24.0, 120.0);
        final maxH = math.min(screenH * 0.88, availH);
        final sheetBackdrop = pal.dark ? pal.bgWindow : pal.bgSidebar;
        final scrollPadding = EdgeInsets.fromLTRB(
          16,
          2,
          16,
          (viewInsets > 0 ? 14 : bottomSafe + 22),
        );

        return PopScope(
          canPop: _subpage == _SettingsSubpage.root,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop && _subpage != _SettingsSubpage.root) {
              _popSubpage();
            }
          },
          child: AnimatedPadding(
            duration: reduce ? Duration.zero : const Duration(milliseconds: 160),
            curve: kDay0CurveOut,
            padding: EdgeInsets.only(bottom: viewInsets),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: maxH),
              child: Container(
                decoration: BoxDecoration(
                  color: sheetBackdrop,
                  borderRadius: const BorderRadius.vertical(
                    top: Radius.circular(26),
                  ),
                  border: Border(
                    top: BorderSide(color: pal.border, width: 0.7),
                  ),
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    // 顶拖把手
                    Container(
                      width: 36,
                      height: 4,
                      margin: const EdgeInsets.only(top: 10, bottom: 10),
                      decoration: BoxDecoration(
                        color: pal.border,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                    // 内部横向滑栈主体
                    Flexible(
                      child: AnimatedSwitcher(
                        duration: reduce ? Duration.zero : kDay0DurationSheet,
                        switchInCurve: kDay0CurveOut,
                        switchOutCurve: Curves.easeInCubic,
                        layoutBuilder: (currentChild, previousChildren) =>
                            Stack(
                              alignment: Alignment.topCenter,
                              children: [
                                ...previousChildren,
                                ?currentChild,
                              ],
                            ),
                        transitionBuilder: (child, animation) {
                          if (reduce) return child;
                          final isIncoming = child.key == ValueKey(_subpage);
                          final beginDx = isIncoming
                              ? (_forward ? 0.14 : -0.14)
                              : (_forward ? -0.10 : 0.10);
                          return FadeTransition(
                            opacity: animation,
                            child: SlideTransition(
                              position: Tween<Offset>(
                                begin: Offset(beginDx, 0),
                                end: Offset.zero,
                              ).animate(animation),
                              child: child,
                            ),
                          );
                        },
                        child: KeyedSubtree(
                          key: ValueKey(_subpage),
                          child: _buildCurrentPage(
                            p,
                            pal,
                            txt,
                            reduce,
                            scrollPadding: scrollPadding,
                            bottomSafe: viewInsets > 0 ? 0.0 : bottomSafe,
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _wrapScrollable(
    Widget child, {
    required EdgeInsets scrollPadding,
    ScrollController? controller,
  }) {
    return SingleChildScrollView(
      controller: controller,
      primary: false,
      physics: const BouncingScrollPhysics(),
      padding: scrollPadding,
      child: child,
    );
  }

  Widget _buildCurrentPage(
    AppPrefs p,
    Day0Palette pal,
    UiText txt,
    bool reduce, {
    required EdgeInsets scrollPadding,
    required double bottomSafe,
  }) {
    switch (_subpage) {
      case _SettingsSubpage.root:
        return _wrapScrollable(
          _buildRootPage(p, pal, txt, reduce),
          scrollPadding: scrollPadding,
        );
      case _SettingsSubpage.weatherCity:
        final ws = widget.weatherService;
        if (ws == null) {
          return _wrapScrollable(
            _buildRootPage(p, pal, txt, reduce),
            scrollPadding: scrollPadding,
          );
        }
        return _wrapScrollable(
          SettingsWeatherCitySubpage(
            controller: widget.controller,
            weatherService: ws,
            onBack: _popSubpage,
          ),
          scrollPadding: scrollPadding,
        );
      case _SettingsSubpage.backup:
        final ss = widget.syncService;
        if (ss == null) {
          return _wrapScrollable(
            _buildRootPage(p, pal, txt, reduce),
            scrollPadding: scrollPadding,
          );
        }
        return _wrapScrollable(
          SettingsBackupSubpage(
            controller: widget.controller,
            syncService: ss,
            onBack: _popSubpage,
            onScrollToTop: _animateBackupScrollToTop,
            onOpenConflict: () => _push(_SettingsSubpage.conflict),
          ),
          scrollPadding: scrollPadding,
          controller: _backupScrollController,
        );
      case _SettingsSubpage.conflict:
        final ss = widget.syncService;
        if (ss == null) {
          return _wrapScrollable(
            _buildRootPage(p, pal, txt, reduce),
            scrollPadding: scrollPadding,
          );
        }
        return SettingsConflictSubpage(
          controller: widget.controller,
          syncService: ss,
          onBack: _popSubpage,
          onResolved: _onConflictResolved,
          bottomSafePadding: bottomSafe,
        );
      case _SettingsSubpage.icsSync:
        final ss = widget.syncService;
        if (ss == null) {
          return _wrapScrollable(
            _buildRootPage(p, pal, txt, reduce),
            scrollPadding: scrollPadding,
          );
        }
        return _wrapScrollable(
          SettingsSyncSubpage(
            controller: widget.controller,
            syncService: ss,
            onBack: _popSubpage,
          ),
          scrollPadding: scrollPadding,
        );
      case _SettingsSubpage.whatsNew:
        final us = widget.updaterService;
        if (us == null) {
          return _wrapScrollable(
            _buildRootPage(p, pal, txt, reduce),
            scrollPadding: scrollPadding,
          );
        }
        return _wrapScrollable(
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SettingsSubpageHeader(
                title: txt.whatsNew,
                pal: pal,
                onBack: _popSubpage,
              ),
              Day0WhatsNewBody(
                controller: widget.controller,
                updater: us,
                standalone: false,
                onClose: _popSubpage,
              ),
            ],
          ),
          scrollPadding: scrollPadding,
        );
    }
  }

  Widget _buildRootPage(
    AppPrefs p,
    Day0Palette pal,
    UiText txt,
    bool reduce,
  ) {
    final c = widget.controller;
    final hasUpdateDot =
        widget.updaterService?.hasUnskippedUpdate(p) ?? false;
    final pendingConflict = widget.syncService?.pendingConflict;
    final hasConflictDot = pendingConflict != null;
    final amber = pal.card(CalendarColor.amber).bar;
    final backupCfg = widget.syncService?.loadConfig(c);
    final gcalCfg = widget.syncService?.loadGoogleConfig(c);
    final String? backupTrailing;
    if (pendingConflict != null) {
      backupTrailing = txt.conflictCountShort(pendingConflict.conflictCount);
    } else if (backupCfg != null &&
        backupCfg.serverEnabled &&
        backupCfg.lastRemoteRev > 0) {
      backupTrailing = txt.revisionLabel(backupCfg.lastRemoteRev);
    } else if (backupCfg != null && backupCfg.lastLocalBackupTs > 0) {
      backupTrailing = txt.relativeSyncTime(backupCfg.lastLocalBackupTs);
    } else {
      backupTrailing = null;
    }
    final enabledFeeds =
        gcalCfg?.icsFeeds.where((f) => f.enabled).length ?? 0;
    final versionText = 'v${widget.updaterService?.currentVersion ?? '1.0.0'}';

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // 顶标题行
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 0, 4, 14),
          child: Text(
            txt.settings,
            style: TextStyle(
              fontSize: 18,
              fontWeight: FontWeight.w700,
              color: pal.textPrimary,
            ),
          ),
        ),

        // 1. 外观分组
        _sectionHeader(txt.theme, pal),
        _groupedCard(
          pal,
          children: [
            // 浅色 / 深色
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 11, 14, 11),
              child: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: Text(
                      txt.theme,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: SlidingSegmentedPill(
                      labels: [txt.light, txt.dark],
                      selectedIndex: p.darkMode ? 1 : 0,
                      pal: pal,
                      height: 32,
                      fontSize: 12.5,
                      onSelected: (idx) {
                        c.updatePrefs(p.copyWith(darkMode: idx == 1));
                      },
                    ),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            // 卡片样式 3-up 预览卡（柔和 / 色块 / 混合）
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 11, 14, 12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    txt.cardStyle,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  const SizedBox(height: 9),
                  _buildCardStylePicker(p, pal, txt, reduce),
                ],
              ),
            ),
            _hairline(pal),
            // 配色方案 3-up 选择卡（5 色点实时预览）
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 11, 14, 12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    txt.colorScheme,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  const SizedBox(height: 9),
                  _buildColorSchemePicker(p, pal, txt, reduce),
                ],
              ),
            ),
            _hairline(pal),
            // 圆角 / 直角
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
              child: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: Text(
                      txt.cornersLabel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: SlidingSegmentedPill(
                      labels: [txt.roundedCorners, txt.sharpCornerLabel],
                      selectedIndex: p.sharpCardCorners ? 1 : 0,
                      pal: pal,
                      height: 32,
                      fontSize: 12.5,
                      onSelected: (idx) {
                        c.updatePrefs(p.copyWith(sharpCardCorners: idx == 1));
                      },
                    ),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            // 卡片时间位置：顶部 / 底部
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
              child: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: Text(
                      txt.cardTimePos,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: SlidingSegmentedPill(
                      labels: [txt.timeTop, txt.timeBottom],
                      selectedIndex: p.cardTimeAtBottom ? 1 : 0,
                      pal: pal,
                      height: 32,
                      fontSize: 12.5,
                      onSelected: (idx) {
                        c.updatePrefs(p.copyWith(cardTimeAtBottom: idx == 1));
                      },
                    ),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            // 底栏样式：标准 / 精简
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
              child: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: Text(
                      txt.dockStyleLabel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: SlidingSegmentedPill(
                      key: const ValueKey('settings-dock-style-pill'),
                      labels: [txt.dockStyleStandard, txt.dockStyleCompact],
                      selectedIndex: c.dockStyle == MobileDockStyle.compact
                          ? 1
                          : 0,
                      pal: pal,
                      height: 32,
                      fontSize: 12.5,
                      onSelected: (idx) {
                        c.setDockStyle(
                          idx == 1
                              ? MobileDockStyle.compact
                              : MobileDockStyle.standard,
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            // 时间轴密度 24..108
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 11),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    txt.density,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  const SizedBox(height: 6),
                  Day0ElasticSlider(
                    key: const ValueKey('settings-density-slider'),
                    min: 24,
                    max: 108,
                    step: 2,
                    value: c.timelineHourHeight.clamp(24.0, 108.0),
                    defaultValue: 62.0,
                    pal: pal,
                    leadingIcon: Icons.unfold_less_rounded,
                    trailingIcon: Icons.unfold_more_rounded,
                    labelBuilder: (v) => '${(v / 62.0 * 100).round()}%',
                    showRestingValue: true,
                    semanticsLabel: txt.density,
                    onChanged: (v) =>
                        c.setTimelineZoom(hourHeight: v, persist: false),
                    onChangeEnd: (v) =>
                        c.setTimelineZoom(hourHeight: v, persist: true),
                  ),
                ],
              ),
            ),
          ],
        ),

        const SizedBox(height: 16),

        // 2. 日历分组
        _sectionHeader(txt.calendarSection, pal),
        _groupedCard(
          pal,
          children: [
            // 日结束 24..28
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 11),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    txt.dayEndHour,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                  const SizedBox(height: 6),
                  Day0ElasticSlider(
                    key: const ValueKey('settings-day-end-slider'),
                    min: 24,
                    max: 28,
                    step: 1,
                    value: p.clampedDayEndHour.toDouble(),
                    pal: pal,
                    tickCount: 5,
                    labelBuilder: (v) =>
                        v.round() <= 24 ? '24:00' : '+${v.round() - 24}',
                    showRestingValue: true,
                    semanticsLabel: txt.dayEndHour,
                    onChanged: (v) =>
                        c.updatePrefs(p.copyWith(dayEndHour: v.round())),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            _switchRow(txt.lunar, p.showLunar, pal, (v) {
              HapticFeedback.selectionClick();
              c.updatePrefs(p.copyWith(showLunar: v));
            }),
            _hairline(pal),
            _switchRow(txt.focusFold, p.focusMask, pal, (v) {
              HapticFeedback.selectionClick();
              c.updatePrefs(p.copyWith(focusMask: v));
            }),
            _hairline(pal),
            _switchRow(txt.weather, p.weatherEnabled, pal, (v) {
              HapticFeedback.selectionClick();
              c.updatePrefs(p.copyWith(weatherEnabled: v));
              if (v) {
                final ws = widget.weatherService;
                if (ws != null) {
                  unawaited(ws.refreshForecast(c, force: true).catchError((_) {}));
                }
              } else {
                widget.weatherService?.clearForecast();
              }
            }),
            if (p.weatherEnabled) ...[
              _hairline(pal),
              _navRow(
                key: const ValueKey('settings-nav-weather-city'),
                label: txt.weatherCity,
                trailingText: p.weatherCityName,
                pal: pal,
                showChevron: widget.weatherService != null,
                onTap: widget.weatherService == null
                    ? null
                    : () => _push(_SettingsSubpage.weatherCity),
              ),
            ],
            _hairline(pal),
            _switchRow(
              txt.screenTime,
              p.screenTimeEnabled,
              pal,
              (v) {
                HapticFeedback.selectionClick();
                c.setScreenTimeEnabled(v);
              },
              key: const ValueKey('settings-screen-time-toggle'),
            ),
          ],
        ),

        const SizedBox(height: 16),

        // 3. 分类分组（10 色 2 列紧凑网格）
        _sectionHeader(
          txt.calendar,
          pal,
          trailing: c.hiddenColors.isNotEmpty
              ? GestureDetector(
                  key: const ValueKey('settings-show-all-categories'),
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    for (final col in c.hiddenColors.toList()) {
                      c.toggleHiddenColor(col);
                    }
                  },
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 4,
                      vertical: 2,
                    ),
                    child: Text(
                      txt.showAll,
                      maxLines: 1,
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w600,
                        color: pal.todayBadgeBg,
                      ),
                    ),
                  ),
                )
              : null,
        ),
        _groupedCard(
          pal,
          children: [
            Padding(
              padding: const EdgeInsets.all(10),
              child: _buildCategoryGrid(p, pal),
            ),
          ],
        ),

        const SizedBox(height: 16),

        // 4. 同步与数据分组
        _sectionHeader(txt.syncAndData, pal),
        _groupedCard(
          pal,
          children: [
            _navRow(
              key: const ValueKey('settings-nav-backup'),
              icon: Icons.cloud_done_outlined,
              label: txt.backupTitle,
              trailingText: backupTrailing,
              trailingColor: hasConflictDot ? amber : null,
              dotColor: hasConflictDot ? amber : null,
              pal: pal,
              showDot: hasConflictDot,
              showChevron: widget.syncService != null,
              onTap: widget.syncService == null
                  ? null
                  : () => _push(_SettingsSubpage.backup),
            ),
            _hairline(pal),
            _navRow(
              key: const ValueKey('settings-nav-ics'),
              icon: Icons.rss_feed_rounded,
              label: txt.icsFeeds,
              trailingText: enabledFeeds > 0 ? '$enabledFeeds' : null,
              pal: pal,
              showChevron: widget.syncService != null,
              onTap: widget.syncService == null
                  ? null
                  : () => _push(_SettingsSubpage.icsSync),
            ),
          ],
        ),

        const SizedBox(height: 16),

        // 5. 通用与关于分组
        _sectionHeader(txt.generalAndAbout, pal),
        _groupedCard(
          pal,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
              child: Row(
                children: [
                  SizedBox(
                    width: 80,
                    child: Text(
                      txt.language,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13.5,
                        fontWeight: FontWeight.w500,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: SlidingSegmentedPill(
                      labels: const ['简体中文', '日本語'],
                      selectedIndex: p.lang == AppLang.zh ? 0 : 1,
                      pal: pal,
                      height: 32,
                      fontSize: 12.5,
                      onSelected: (idx) {
                        c.updatePrefs(
                          p.copyWith(lang: idx == 0 ? AppLang.zh : AppLang.ja),
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
            _hairline(pal),
            _switchRow(txt.autoCheckUpdates, p.autoCheckUpdates, pal, (v) {
              HapticFeedback.selectionClick();
              c.updatePrefs(p.copyWith(autoCheckUpdates: v));
            }),
            _hairline(pal),
            _navRow(
              key: const ValueKey('settings-nav-whats-new'),
              label: txt.versionLabel,
              trailingText: versionText,
              pal: pal,
              showDot: hasUpdateDot,
              showChevron: widget.updaterService != null,
              onTap: widget.updaterService == null
                  ? null
                  : () => _push(_SettingsSubpage.whatsNew),
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildCardStylePicker(
    AppPrefs p,
    Day0Palette pal,
    UiText txt,
    bool reduce,
  ) {
    final classicMint = pal.card(CalendarColor.mint);
    final solidMint = pal.cardSolid(CalendarColor.mint);
    final solidCoral = pal.cardSolid(CalendarColor.coral);
    final r = p.cardRadius(5.0);
    final dur = reduce ? Duration.zero : kDay0DurationControl;

    Widget buildCard({
      required Key key,
      required String label,
      required bool selected,
      required Widget preview,
      required VoidCallback onTap,
    }) {
      return Expanded(
        child: GestureDetector(
          key: key,
          behavior: HitTestBehavior.opaque,
          onTap: () {
            HapticFeedback.selectionClick();
            onTap();
          },
          child: Column(
            children: [
              AnimatedContainer(
                duration: dur,
                curve: kDay0CurveOut,
                padding: const EdgeInsets.all(6),
                decoration: BoxDecoration(
                  color: pal.bgWindow,
                  borderRadius: BorderRadius.circular(11),
                  border: Border.all(
                    color: selected ? pal.todayBadgeBg : pal.border,
                    width: selected ? 1.8 : 0.9,
                  ),
                ),
                child: preview,
              ),
              const SizedBox(height: 5),
              Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 11.5,
                  fontWeight: FontWeight.w600,
                  color: selected ? pal.textPrimary : pal.textSecondary,
                ),
              ),
            ],
          ),
        ),
      );
    }

    return Row(
      children: [
        // 柔和 Classic
        buildCard(
          key: const ValueKey('settings-card-classic'),
          label: txt.cardClassic,
          selected: p.cardStyle == CardStyle.classic,
          preview: Container(
            height: 32,
            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
            decoration: BoxDecoration(
              color: classicMint.bg,
              borderRadius: BorderRadius.circular(r),
              border: Border.all(
                color: classicMint.border.withValues(alpha: 0.65),
                width: 0.7,
              ),
            ),
            child: Row(
              children: [
                Container(
                  width: 3,
                  decoration: BoxDecoration(
                    color: classicMint.bar,
                    borderRadius: BorderRadius.circular(p.cardRadius(99.0)),
                  ),
                ),
                const SizedBox(width: 5),
                Expanded(
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      FractionallySizedBox(
                        widthFactor: 0.52,
                        child: Container(
                          height: 3,
                          decoration: BoxDecoration(
                            color: classicMint.meta.withValues(alpha: 0.65),
                            borderRadius: BorderRadius.circular(99),
                          ),
                        ),
                      ),
                      const SizedBox(height: 4),
                      FractionallySizedBox(
                        widthFactor: 0.86,
                        child: Container(
                          height: 4,
                          decoration: BoxDecoration(
                            color: classicMint.title.withValues(alpha: 0.85),
                            borderRadius: BorderRadius.circular(99),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          onTap: () => widget.controller.updatePrefs(
            p.copyWith(cardStyle: CardStyle.classic),
          ),
        ),
        const SizedBox(width: 8),
        // 色块 Solid
        buildCard(
          key: const ValueKey('settings-card-solid'),
          label: txt.cardSolid,
          selected: p.cardStyle == CardStyle.solid,
          preview: Container(
            height: 32,
            padding: const EdgeInsets.symmetric(horizontal: 7),
            decoration: BoxDecoration(
              color: solidMint.bg,
              borderRadius: BorderRadius.circular(r),
            ),
            child: Row(
              children: [
                Icon(Icons.event_rounded, size: 11, color: solidMint.title),
                const SizedBox(width: 4),
                Expanded(
                  child: FractionallySizedBox(
                    alignment: Alignment.centerLeft,
                    widthFactor: 0.82,
                    child: Container(
                      height: 4.5,
                      decoration: BoxDecoration(
                        color: solidMint.title.withValues(alpha: 0.88),
                        borderRadius: BorderRadius.circular(99),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          onTap: () => widget.controller.updatePrefs(
            p.copyWith(cardStyle: CardStyle.solid),
          ),
        ),
        const SizedBox(width: 8),
        // 混合 Mixed（上柔和 + 下色块）
        buildCard(
          key: const ValueKey('settings-card-mixed'),
          label: txt.cardMixed,
          selected: p.cardStyle == CardStyle.mixed,
          preview: SizedBox(
            height: 32,
            child: Column(
              children: [
                Expanded(
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 3,
                      vertical: 2,
                    ),
                    decoration: BoxDecoration(
                      color: classicMint.bg,
                      borderRadius: BorderRadius.circular(
                        p.cardRadius(3.5),
                      ),
                    ),
                    child: Row(
                      children: [
                        Container(
                          width: 2.5,
                          decoration: BoxDecoration(
                            color: classicMint.bar,
                            borderRadius: BorderRadius.circular(
                              p.cardRadius(99.0),
                            ),
                          ),
                        ),
                        const SizedBox(width: 4),
                        Expanded(
                          child: FractionallySizedBox(
                            alignment: Alignment.centerLeft,
                            widthFactor: 0.72,
                            child: Container(
                              height: 3,
                              decoration: BoxDecoration(
                                color: classicMint.title.withValues(alpha: 0.8),
                                borderRadius: BorderRadius.circular(99),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
                const SizedBox(height: 3),
                Expanded(
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 5),
                    decoration: BoxDecoration(
                      color: solidCoral.bg,
                      borderRadius: BorderRadius.circular(
                        p.cardRadius(3.5),
                      ),
                    ),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: FractionallySizedBox(
                        widthFactor: 0.68,
                        child: Container(
                          height: 3,
                          decoration: BoxDecoration(
                            color: solidCoral.title.withValues(alpha: 0.88),
                            borderRadius: BorderRadius.circular(99),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          onTap: () => widget.controller.updatePrefs(
            p.copyWith(cardStyle: CardStyle.mixed),
          ),
        ),
      ],
    );
  }

  Widget _buildColorSchemePicker(
    AppPrefs p,
    Day0Palette pal,
    UiText txt,
    bool reduce,
  ) {
    final dur = reduce ? Duration.zero : kDay0DurationControl;
    const schemes = Day0ColorScheme.values;

    return Row(
      children: [
        for (var i = 0; i < schemes.length; i++) ...[
          if (i > 0) const SizedBox(width: 8),
          Expanded(
            child: GestureDetector(
              key: ValueKey('settings-scheme-${schemes[i].name}'),
              behavior: HitTestBehavior.opaque,
              onTap: () {
                HapticFeedback.selectionClick();
                widget.controller.updatePrefs(
                  p.copyWith(colorScheme: schemes[i]),
                );
              },
              child: AnimatedContainer(
                duration: dur,
                curve: kDay0CurveOut,
                padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 9),
                decoration: BoxDecoration(
                  color: pal.bgWindow,
                  borderRadius: BorderRadius.circular(11),
                  border: Border.all(
                    color: p.colorScheme == schemes[i]
                        ? pal.todayBadgeBg
                        : pal.border,
                    width: p.colorScheme == schemes[i] ? 1.8 : 0.9,
                  ),
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Row(
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        for (final dot in pal.schemePreviewDots(schemes[i]))
                          Container(
                            width: 8,
                            height: 8,
                            margin: const EdgeInsets.symmetric(horizontal: 1.8),
                            decoration: BoxDecoration(
                              color: dot,
                              shape: BoxShape.circle,
                            ),
                          ),
                      ],
                    ),
                    const SizedBox(height: 6),
                    FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        txt.schemeLabel(schemes[i]),
                        maxLines: 1,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w600,
                          color: p.colorScheme == schemes[i]
                              ? pal.textPrimary
                              : pal.textSecondary,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }

  Widget _buildCategoryGrid(AppPrefs p, Day0Palette pal) {
    final c = widget.controller;
    const colors = CalendarColor.values;
    final rowCount = (colors.length + 1) ~/ 2;

    Widget buildCell(CalendarColor col) {
      final hidden = c.hiddenColors.contains(col);
      final dotColor = pal.cardStyled(col, p.cardStyle).bar;
      return Expanded(
        child: GestureDetector(
          key: ValueKey('settings-cat-${col.name}'),
          behavior: HitTestBehavior.opaque,
          onTap: () {
            HapticFeedback.selectionClick();
            c.toggleHiddenColor(col);
          },
          child: Container(
            height: 36,
            padding: const EdgeInsets.symmetric(horizontal: 10),
            decoration: BoxDecoration(
              color: hidden
                  ? pal.bgPill.withValues(alpha: 0.42)
                  : pal.bgPill,
              borderRadius: BorderRadius.circular(10),
            ),
            child: Row(
              children: [
                Container(
                  width: 9,
                  height: 9,
                  decoration: BoxDecoration(
                    color: dotColor.withValues(alpha: hidden ? 0.30 : 1.0),
                    shape: BoxShape.circle,
                  ),
                ),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(
                    col.labelFor(p.lang),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w500,
                      color: hidden ? pal.textMuted : pal.textPrimary,
                    ),
                  ),
                ),
                const SizedBox(width: 4),
                Icon(
                  Icons.check_rounded,
                  size: 14,
                  color: hidden
                      ? Colors.transparent
                      : pal.textSecondary.withValues(alpha: 0.8),
                ),
              ],
            ),
          ),
        ),
      );
    }

    return Column(
      children: [
        for (var r = 0; r < rowCount; r++) ...[
          if (r > 0) const SizedBox(height: 7),
          Row(
            children: [
              buildCell(colors[r * 2]),
              const SizedBox(width: 7),
              if (r * 2 + 1 < colors.length)
                buildCell(colors[r * 2 + 1])
              else
                const Expanded(child: SizedBox.shrink()),
            ],
          ),
        ],
      ],
    );
  }

  Widget _sectionHeader(
    String title,
    Day0Palette pal, {
    Widget? trailing,
  }) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(6, 0, 6, 6),
      child: Row(
        children: [
          Expanded(
            child: Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: pal.textSecondary,
              ),
            ),
          ),
          if (trailing != null) ...[
            const SizedBox(width: 8),
            trailing,
          ],
        ],
      ),
    );
  }

  Widget _groupedCard(Day0Palette pal, {required List<Widget> children}) {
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
          children: children,
        ),
      ),
    );
  }

  Widget _hairline(Day0Palette pal) => Padding(
    padding: const EdgeInsets.only(left: 14),
    child: Divider(height: 0.6, thickness: 0.6, color: pal.gridLine),
  );

  Widget _switchRow(
    String label,
    bool value,
    Day0Palette pal,
    ValueChanged<bool> onChanged, {
    Key? key,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: () => onChanged(!value),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 5, 10, 5),
        child: Row(
          children: [
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w500,
                  color: pal.textPrimary,
                ),
              ),
            ),
            Switch.adaptive(
              value: value,
              activeTrackColor: pal.todayBadgeBg,
              onChanged: onChanged,
            ),
          ],
        ),
      ),
    );
  }

  Widget _navRow({
    Key? key,
    IconData? icon,
    required String label,
    String? trailingText,
    Color? trailingColor,
    Color? dotColor,
    required Day0Palette pal,
    bool showDot = false,
    bool showChevron = true,
    VoidCallback? onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
        child: Row(
          children: [
            if (icon != null) ...[
              Icon(icon, size: 18, color: pal.todayBadgeBg),
              const SizedBox(width: 10),
            ],
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w500,
                  color: pal.textPrimary,
                ),
              ),
            ),
            if (trailingText != null && trailingText.isNotEmpty) ...[
              const SizedBox(width: 8),
              Flexible(
                flex: 0,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 120),
                  child: Text(
                    trailingText,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 13,
                      color: trailingColor ?? pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ),
            ],
            if (showDot) ...[
              const SizedBox(width: 7),
              Container(
                width: 7,
                height: 7,
                decoration: BoxDecoration(
                  color: dotColor ?? pal.nowRed,
                  shape: BoxShape.circle,
                ),
              ),
            ],
            if (showChevron) ...[
              const SizedBox(width: 4),
              Icon(
                Icons.chevron_right_rounded,
                size: 18,
                color: pal.textMuted,
              ),
            ],
          ],
        ),
      ),
    );
  }
}

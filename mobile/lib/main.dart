import 'dart:ui';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import 'models/day0_models.dart';
import 'sheets/composer_sheet.dart';
import 'sheets/peek_detail_sheet.dart';
import 'sheets/settings_sheet.dart';
import 'sheets/todo_search_sheets.dart';
import 'state/day0_controller.dart';
import 'theme/day0_i18n.dart';
import 'theme/day0_palette.dart';
import 'views/list_view.dart';
import 'views/split_view.dart';
import 'views/timeline_view.dart';
import 'views/week_grid_view.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const Day0MobileApp());
}

class Day0MobileApp extends StatefulWidget {
  const Day0MobileApp({super.key});

  @override
  State<Day0MobileApp> createState() => _Day0MobileAppState();
}

class _Day0MobileAppState extends State<Day0MobileApp> {
  final _controller = Day0Controller();

  @override
  void initState() {
    super.initState();
    _controller.init();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final pal = Day0Palette.forMode(_controller.prefs.darkMode);
        SystemChrome.setSystemUIOverlayStyle(
          pal.dark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark,
        );
        return MaterialApp(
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
          home: _Day0HomeShell(controller: _controller, pal: pal),
        );
      },
    );
  }
}

class _Day0HomeShell extends StatelessWidget {
  final Day0Controller controller;
  final Day0Palette pal;

  const _Day0HomeShell({required this.controller, required this.pal});

  void _openComposer(
    BuildContext context, {
    CalendarEvent? editing,
    DateTime? date,
    int? startMin,
    int? endMin,
    String? initialNlQuery,
  }) {
    final txt = UiText(controller.prefs.lang);
    final defStart = (((controller.nowMins ~/ 60) + 1).clamp(8, 22)) * 60;
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => Day0ComposerSheet(
        controller: controller,
        pal: pal,
        txt: txt,
        editing: editing,
        initialDate: date ?? controller.selectedDate,
        initialStartMin: startMin ?? defStart,
        initialEndMin: endMin ?? (defStart + 60).clamp(15, 24 * 60),
        initialNlQuery: initialNlQuery,
      ),
    );
  }

  void _openSettings(BuildContext context) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) => Day0SettingsSheet(
          controller: controller,
          pal: Day0Palette.forMode(controller.prefs.darkMode),
          txt: UiText(controller.prefs.lang),
        ),
      ),
    );
  }

  void _openTodos(BuildContext context) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => Day0TodoSheet(
        controller: controller,
        pal: pal,
        txt: UiText(controller.prefs.lang),
      ),
    );
  }

  void _openSearch(BuildContext context) {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (_) => Day0SearchSheet(
        controller: controller,
        pal: pal,
        txt: UiText(controller.prefs.lang),
      ),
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

    return Scaffold(
      backgroundColor: pal.bgWindow,
      body: SafeArea(
        bottom: false,
        child: Stack(
          children: [
            Column(
              children: [
                _buildTopBar(context, txt),
                Expanded(
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 220),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeInCubic,
                    child: switch (controller.viewMode) {
                      MobileViewMode.list => Day0ListView(
                        key: const ValueKey('view-list'),
                        controller: controller,
                        pal: pal,
                        txt: txt,
                      ),
                      MobileViewMode.split => Day0SplitView(
                        key: const ValueKey('view-split'),
                        controller: controller,
                        pal: pal,
                        txt: txt,
                      ),
                      MobileViewMode.timeline => Day0TimelineView(
                        key: const ValueKey('view-timeline'),
                        controller: controller,
                        pal: pal,
                        txt: txt,
                        onCreateAtSlot: (d, s, e) => _openComposer(
                          context,
                          date: d,
                          startMin: s,
                          endMin: e,
                        ),
                      ),
                      MobileViewMode.weekGrid => Day0WeekGridView(
                        key: const ValueKey('view-weekgrid'),
                        controller: controller,
                        pal: pal,
                        txt: txt,
                        onCreateForDate: (d) => _openComposer(
                          context,
                          date: d,
                        ),
                      ),
                    },
                  ),
                ),
              ],
            ),
            // 底部层：自然语言落位摘要条 OR 非阻塞 Peek 详情底卡 OR Calico 双层玻璃浮岛（带自动收隐）
            if (controller.nlPicking)
              _buildNlPickingBar(context, txt)
            else if (controller.peekEvent != null)
              Day0PeekDetailSheet(
                controller: controller,
                pal: pal,
                txt: txt,
                onEdit: (ev) {
                  controller.closePeek();
                  _openComposer(context, editing: ev);
                },
              )
            else
              _buildFloatingDock(context, txt),
          ],
        ),
      ),
    );
  }

  Widget _buildTopBar(BuildContext context, UiText txt) {
    final activeDate = controller.selectedDate;
    final weekNum = isoWeekNumber(activeDate);
    final pending = controller.pendingTodoCount;

    return Container(
      padding: const EdgeInsets.fromLTRB(16, 8, 12, 6),
      color: pal.bgWindow,
      child: Row(
        children: [
          // 左侧：年月大字 + 极淡周数，轻点一键回到今天
          GestureDetector(
            onTap: () {
              HapticFeedback.selectionClick();
              controller.jumpToday();
            },
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  txt.monthTitle(activeDate),
                  style: TextStyle(
                    fontSize: 20,
                    fontWeight: FontWeight.w800,
                    letterSpacing: -0.3,
                    color: pal.textPrimary,
                  ),
                ),
                Text(
                  'W$weekNum',
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w500,
                    color: pal.textMuted,
                  ),
                ),
              ],
            ),
          ),
          const Spacer(),
          // 右侧：待办徽标 + （+ / 🔍）Calico 圆角双胶囊 + 设置 `=`
          GestureDetector(
            onTap: () {
              HapticFeedback.selectionClick();
              _openTodos(context);
            },
            child: Container(
              height: 34,
              padding: const EdgeInsets.symmetric(horizontal: 10),
              margin: const EdgeInsets.only(right: 8),
              decoration: BoxDecoration(
                color: pal.bgPill,
                borderRadius: BorderRadius.circular(999),
              ),
              child: Row(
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
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
          Container(
            height: 34,
            padding: const EdgeInsets.symmetric(horizontal: 4),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Row(
              children: [
                _topCircleBtn(Icons.add_rounded, () {
                  HapticFeedback.lightImpact();
                  _openComposer(context);
                }),
                _topCircleBtn(Icons.search_rounded, () {
                  HapticFeedback.selectionClick();
                  _openSearch(context);
                }),
                _topCircleBtn(Icons.drag_handle_rounded, () {
                  HapticFeedback.selectionClick();
                  _openSettings(context);
                }),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _topCircleBtn(IconData icon, VoidCallback onTap) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: SizedBox(
        width: 32,
        height: 32,
        child: Icon(icon, size: 19, color: pal.textPrimary),
      ),
    );
  }

  /// 复刻 Calico 底部双层玻璃浮岛 + 滚动自动收隐为居中「下一场倒计时」迷你胶囊（`f_02` & `f_31`）。
  Widget _buildFloatingDock(BuildContext context, UiText txt) {
    final collapsed = controller.dockCollapsed;
    final upNext = controller.upNextInfo;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;

    String upNextLabel() {
      if (upNext == null) return txt.noEvents;
      if (upNext.isOngoing) {
        return '${txt.nowPrefix}：${upNext.event.title}';
      }
      return '${txt.inDuration(upNext.diffMins)} · ${upNext.event.title}';
    }

    return Positioned(
      left: 16,
      right: 16,
      bottom: bottomSafe + 12,
      child: AnimatedSwitcher(
        duration: const Duration(milliseconds: 240),
        switchInCurve: Curves.easeOutCubic,
        switchOutCurve: Curves.easeInCubic,
        transitionBuilder: (child, anim) {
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
            // 1. 收起态：仅居中极轻 `Now: ...` 迷你胶囊（点一下立即展开双层浮岛）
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
                          horizontal: 14,
                          vertical: 8,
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
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 6.5,
                              height: 6.5,
                              decoration: BoxDecoration(
                                color: upNext?.isOngoing == true
                                    ? pal.nowRed
                                    : pal.todayBadgeBg,
                                shape: BoxShape.circle,
                              ),
                            ),
                            const SizedBox(width: 7),
                            ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 220),
                              child: Text(
                                upNextLabel(),
                                maxLines: 1,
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
                      ),
                    ),
                  ),
                ),
              )
            // 2. 展开态：Calico 双层圆角玻璃浮岛（上层 4 视图可滑切胶囊 + 下层「下一场倒计时」条）
            : ClipRRect(
                key: const ValueKey('dock-expanded'),
                borderRadius: BorderRadius.circular(26),
                child: BackdropFilter(
                  filter: ImageFilter.blur(sigmaX: 20, sigmaY: 20),
                  child: Container(
                    padding: const EdgeInsets.fromLTRB(8, 8, 8, 8),
                    decoration: BoxDecoration(
                      color: pal.bgElevated.withValues(alpha: 0.92),
                      borderRadius: BorderRadius.circular(26),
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
                        // 上层：Calico 可滑切 4 视图玻璃胶囊轨（自然留白不挤压，适配中/日长标签）
                        Container(
                          height: 38,
                          padding: const EdgeInsets.all(3),
                          decoration: BoxDecoration(
                            color: pal.bgPill,
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: SingleChildScrollView(
                            scrollDirection: Axis.horizontal,
                            physics: const BouncingScrollPhysics(),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                _modeTab(
                                  MobileViewMode.list,
                                  Icons.format_list_bulleted_rounded,
                                  txt.viewList,
                                ),
                                _modeTab(
                                  MobileViewMode.split,
                                  Icons.view_agenda_outlined,
                                  txt.viewSplit,
                                ),
                                _modeTab(
                                  MobileViewMode.timeline,
                                  Icons.view_week_outlined,
                                  txt.viewTimeline,
                                ),
                                _modeTab(
                                  MobileViewMode.weekGrid,
                                  Icons.grid_view_rounded,
                                  txt.viewWeekGrid,
                                ),
                              ],
                            ),
                          ),
                        ),
                        const SizedBox(height: 6),
                        // 下层：手机专属「下一场倒计时」条（轻点打开速览，右侧 … 打开设置）
                        Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 6),
                          child: Row(
                            children: [
                              GestureDetector(
                                onTap: () {
                                  HapticFeedback.selectionClick();
                                  controller.jumpToday();
                                },
                                child: Icon(
                                  Icons.schedule_rounded,
                                  size: 15,
                                  color: upNext?.isOngoing == true
                                      ? pal.nowRed
                                      : pal.textMuted,
                                ),
                              ),
                              const SizedBox(width: 8),
                              Expanded(
                                child: GestureDetector(
                                  onTap: upNext == null
                                      ? null
                                      : () {
                                          HapticFeedback.selectionClick();
                                          controller.openPeek(
                                            upNext.event,
                                            controller.today,
                                          );
                                        },
                                  child: Text(
                                    upNextLabel(),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    textAlign: TextAlign.center,
                                    style: TextStyle(
                                      fontSize: 12,
                                      fontWeight: FontWeight.w500,
                                      color: pal.textSecondary,
                                    ),
                                  ),
                                ),
                              ),
                              const SizedBox(width: 8),
                              GestureDetector(
                                onTap: () {
                                  HapticFeedback.selectionClick();
                                  _openSettings(context);
                                },
                                child: Icon(
                                  Icons.more_horiz_rounded,
                                  size: 18,
                                  color: pal.textMuted,
                                ),
                              ),
                            ],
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

  Widget _modeTab(MobileViewMode mode, IconData icon, String label) {
    final active = controller.viewMode == mode;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        controller.setViewMode(mode);
      },
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 200),
        curve: Curves.easeOutCubic,
        height: 32,
        padding: const EdgeInsets.symmetric(horizontal: 13),
        decoration: BoxDecoration(
          color: active ? pal.bgPillActive : Colors.transparent,
          borderRadius: BorderRadius.circular(999),
          boxShadow: active
              ? [
                  BoxShadow(
                    color: Colors.black.withValues(alpha: 0.07),
                    blurRadius: 6,
                    offset: const Offset(0, 1),
                  ),
                ]
              : null,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            Icon(
              icon,
              size: 14.5,
              color: active ? pal.textPrimary : pal.textMuted,
            ),
            const SizedBox(width: 5),
            Text(
              label,
              maxLines: 1,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: active ? FontWeight.w700 : FontWeight.w500,
                color: active ? pal.textPrimary : pal.textSecondary,
              ),
            ),
          ],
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

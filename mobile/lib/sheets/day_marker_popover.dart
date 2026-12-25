import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_icons.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/event_card_visuals.dart';

/// 单日标记底卡（日期自定义图标 4×4 矩阵 + 月视图深/浅色格反转开关）。
Future<void> showDayMarkerSheet(
  BuildContext context, {
  required Day0Controller controller,
  required Day0Palette pal,
  required UiText txt,
  required DateTime day,
  required bool allowDarkCell,
}) {
  final cleanDay = dateOnly(day);
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(
      alpha: controller.prefs.darkMode ? 0.42 : 0.20,
    ),
    builder: (sheetCtx) {
      return AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) {
          final prefs = controller.prefs;
          final activePal = Day0Palette.forTheme(
            prefs.darkMode,
            prefs.colorScheme,
          );
          final activeTxt = UiText(prefs.lang);
          final activeKey = prefs.dayIconFor(cleanDay);
          final hasIcon = activeKey != null && activeKey.isNotEmpty;
          final isToggledCell = prefs.isMonthDarkDay(cleanDay);
          final bottomSafe = MediaQuery.paddingOf(ctx).bottom;
          final maxH = MediaQuery.sizeOf(ctx).height * 0.82;
          final cellToggleLabel = activePal.dark
              ? activeTxt.lightCell
              : activeTxt.darkCell;
          final cellToggleIcon = activePal.dark
              ? Icons.light_mode_rounded
              : Icons.dark_mode_rounded;
          final reduce = day0ReduceMotion(ctx);
          final animDur = reduce ? Duration.zero : kDay0DurationControl;

          return ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxH),
            child: Container(
              padding: EdgeInsets.fromLTRB(18, 10, 18, bottomSafe + 18),
              decoration: BoxDecoration(
                color: activePal.bgElevated,
                borderRadius: const BorderRadius.vertical(
                  top: Radius.circular(24),
                ),
                border: Border(
                  top: BorderSide(color: activePal.border, width: 0.8),
                ),
              ),
              child: SingleChildScrollView(
                physics: const BouncingScrollPhysics(),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Center(
                      child: Container(
                        width: 36,
                        height: 4,
                        margin: const EdgeInsets.only(bottom: 14),
                        decoration: BoxDecoration(
                          color: activePal.border,
                          borderRadius: BorderRadius.circular(999),
                        ),
                      ),
                    ),
                    // 顶栏：日期标签 + 有图标时显示清除胶囊
                    Row(
                      children: [
                        Expanded(
                          child: Text(
                            activeTxt.fullDayPill(cleanDay),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 16,
                              fontWeight: FontWeight.w700,
                              color: activePal.textPrimary,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                        if (hasIcon) ...[
                          const SizedBox(width: 8),
                          GestureDetector(
                            key: const ValueKey('day-marker-clear'),
                            behavior: HitTestBehavior.opaque,
                            onTap: () {
                              HapticFeedback.selectionClick();
                              controller.setDayIcon(cleanDay, null);
                              Navigator.of(sheetCtx).pop();
                            },
                            child: Container(
                              height: 28,
                              padding: const EdgeInsets.symmetric(
                                horizontal: 11,
                              ),
                              alignment: Alignment.center,
                              decoration: BoxDecoration(
                                color: activePal.bgPill,
                                borderRadius: BorderRadius.circular(999),
                              ),
                              child: Text(
                                activeTxt.clear,
                                style: TextStyle(
                                  fontSize: 12,
                                  fontWeight: FontWeight.w600,
                                  color: activePal.textSecondary,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                    // 月视图专属：单日深/浅色格反转开关
                    if (allowDarkCell) ...[
                      const SizedBox(height: 14),
                      GestureDetector(
                        key: const ValueKey('day-marker-dark-toggle'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          controller.toggleMonthDarkDay(cleanDay);
                        },
                        child: AnimatedContainer(
                          duration: animDur,
                          curve: kDay0CurveOut,
                          height: 46,
                          padding: const EdgeInsets.symmetric(horizontal: 14),
                          decoration: BoxDecoration(
                            color: isToggledCell
                                ? activePal.todayBadgeBg.withValues(
                                    alpha: activePal.dark ? 0.20 : 0.12,
                                  )
                                : activePal.bgPill,
                            borderRadius: BorderRadius.circular(13),
                            border: Border.all(
                              color: isToggledCell
                                  ? activePal.todayBadgeBg.withValues(
                                      alpha: 0.55,
                                    )
                                  : Colors.transparent,
                              width: 1.0,
                            ),
                          ),
                          child: Row(
                            children: [
                              Icon(
                                cellToggleIcon,
                                size: 18,
                                color: isToggledCell
                                    ? activePal.todayBadgeBg
                                    : activePal.textSecondary,
                              ),
                              const SizedBox(width: 10),
                              Expanded(
                                child: Text(
                                  cellToggleLabel,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 13.5,
                                    fontWeight: FontWeight.w600,
                                    color: activePal.textPrimary,
                                  ),
                                ),
                              ),
                              Switch.adaptive(
                                value: isToggledCell,
                                activeTrackColor: activePal.todayBadgeBg,
                                onChanged: (_) {
                                  HapticFeedback.selectionClick();
                                  controller.toggleMonthDarkDay(cleanDay);
                                },
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                    const SizedBox(height: 14),
                    // 4×4 日期图标矩阵（16 枚）
                    GridView.builder(
                      shrinkWrap: true,
                      physics: const NeverScrollableScrollPhysics(),
                      gridDelegate:
                          const SliverGridDelegateWithFixedCrossAxisCount(
                            crossAxisCount: 4,
                            mainAxisSpacing: 8,
                            crossAxisSpacing: 8,
                            mainAxisExtent: 54,
                          ),
                      itemCount: kDayIconCatalog.length,
                      itemBuilder: (context, index) {
                        final entry = kDayIconCatalog[index];
                        final selected = activeKey == entry.key;
                        return GestureDetector(
                          key: ValueKey('day-marker-icon-${entry.key}'),
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            controller.setDayIcon(
                              cleanDay,
                              selected ? null : entry.key,
                            );
                            Navigator.of(sheetCtx).pop();
                          },
                          child: AnimatedContainer(
                            duration: animDur,
                            curve: kDay0CurveOut,
                            padding: const EdgeInsets.symmetric(
                              horizontal: 4,
                              vertical: 6,
                            ),
                            decoration: BoxDecoration(
                              color: selected
                                  ? activePal.todayBadgeBg.withValues(
                                      alpha: activePal.dark ? 0.22 : 0.14,
                                    )
                                  : activePal.bgPill,
                              borderRadius: BorderRadius.circular(12),
                              border: Border.all(
                                color: selected
                                    ? activePal.todayBadgeBg
                                    : Colors.transparent,
                                width: 1.3,
                              ),
                            ),
                            child: Column(
                              mainAxisAlignment: MainAxisAlignment.center,
                              children: [
                                Icon(
                                  entry.icon,
                                  size: 19,
                                  color: selected
                                      ? activePal.todayBadgeBg
                                      : activePal.textPrimary,
                                ),
                                const SizedBox(height: 3),
                                Text(
                                  entry.labelFor(prefs.lang),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 10.5,
                                    fontWeight: FontWeight.w600,
                                    color: selected
                                        ? activePal.todayBadgeBg
                                        : activePal.textSecondary,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        );
                      },
                    ),
                  ],
                ),
              ),
            ),
          );
        },
      );
    },
  );
}

/// 轻盈单日日程速览底卡（供月视图全网格与年视图点击某日时快速预览、新建或跳转时间轴）。
Future<void> showDayPeekSheet(
  BuildContext context, {
  required Day0Controller controller,
  required Day0Palette pal,
  required UiText txt,
  required DateTime day,
  DailyWeather? weather,
  required VoidCallback onOpenDayInTimeline,
  required void Function(DateTime day) onCreateEvent,
  required void Function(CalendarEvent ev, DateTime day) onSelectEvent,
}) {
  final cleanDay = dateOnly(day);
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(
      alpha: controller.prefs.darkMode ? 0.40 : 0.18,
    ),
    builder: (sheetCtx) {
      return AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) {
          final prefs = controller.prefs;
          final activePal = Day0Palette.forTheme(
            prefs.darkMode,
            prefs.colorScheme,
          );
          final activeTxt = UiText(prefs.lang);
          final isToday = cleanDay == controller.today;
          final lunar = prefs.showLunar ? controller.lunarLabel(cleanDay) : '';
          final dayIconKey = prefs.dayIconFor(cleanDay);
          final dayIcon = dayIconKey != null ? lookupDayIcon(dayIconKey) : null;
          final events = controller.eventsForDay(
            cleanDay,
            sortOrder: MonthSortOrder.time,
            applyFocusMask: true,
          );
          final bottomSafe = MediaQuery.paddingOf(ctx).bottom;
          final maxH = MediaQuery.sizeOf(ctx).height * 0.68;

          return ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxH),
            child: Container(
              padding: EdgeInsets.fromLTRB(18, 10, 18, bottomSafe + 16),
              decoration: BoxDecoration(
                color: activePal.bgElevated,
                borderRadius: const BorderRadius.vertical(
                  top: Radius.circular(24),
                ),
                border: Border(
                  top: BorderSide(color: activePal.border, width: 0.8),
                ),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Center(
                    child: Container(
                      width: 36,
                      height: 4,
                      margin: const EdgeInsets.only(bottom: 12),
                      decoration: BoxDecoration(
                        color: activePal.border,
                        borderRadius: BorderRadius.circular(999),
                      ),
                    ),
                  ),
                  // 头部：日期 + 星期 + 可选农历/天气胶囊 + 右侧「+」与「查看当天」珊瑚橙胶囊
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Row(
                              children: [
                                Flexible(
                                  child: Text(
                                    '${cleanDay.month}月${cleanDay.day}日',
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 17,
                                      fontWeight: FontWeight.w700,
                                      color: isToday
                                          ? activePal.todayBadgeBg
                                          : activePal.textPrimary,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 7),
                                Text(
                                  weekdayShort(cleanDay, prefs.lang),
                                  style: TextStyle(
                                    fontSize: 12.5,
                                    fontWeight: FontWeight.w500,
                                    color: activePal.textSecondary,
                                  ),
                                ),
                                if (dayIcon != null) ...[
                                  const SizedBox(width: 5),
                                  Icon(
                                    dayIcon,
                                    size: 13.5,
                                    color: activePal.todayBadgeBg,
                                  ),
                                ],
                              ],
                            ),
                            if (lunar.isNotEmpty || weather != null) ...[
                              const SizedBox(height: 5),
                              Wrap(
                                spacing: 8,
                                runSpacing: 4,
                                crossAxisAlignment: WrapCrossAlignment.center,
                                children: [
                                  if (lunar.isNotEmpty)
                                    Text(
                                      lunar,
                                      style: TextStyle(
                                        fontSize: 11.5,
                                        color: activePal.textMuted,
                                      ),
                                    ),
                                  if (weather != null)
                                    _buildWeatherPill(weather, activePal),
                                ],
                              ),
                            ],
                          ],
                        ),
                      ),
                      const SizedBox(width: 8),
                      // 新建按钮
                      GestureDetector(
                        key: const ValueKey('day-peek-add'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.lightImpact();
                          Navigator.of(sheetCtx).pop();
                          onCreateEvent(cleanDay);
                        },
                        child: Container(
                          width: 32,
                          height: 32,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: activePal.bgPill,
                            shape: BoxShape.circle,
                          ),
                          child: Icon(
                            Icons.add_rounded,
                            size: 18,
                            color: activePal.textPrimary,
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      // 跳转时间轴珊瑚橙主胶囊
                      GestureDetector(
                        key: const ValueKey('day-peek-open-day'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          Navigator.of(sheetCtx).pop();
                          onOpenDayInTimeline();
                        },
                        child: Container(
                          height: 32,
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: activePal.todayBadgeBg,
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            activeTxt.openDay,
                            style: TextStyle(
                              fontSize: 12.5,
                              fontWeight: FontWeight.w600,
                              color: activePal.todayBadgeFg,
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Divider(height: 1, thickness: 0.7, color: activePal.gridLine),
                  const SizedBox(height: 10),
                  // 主体：当日日程滚动列表或极简空态
                  if (events.isEmpty)
                    Padding(
                      padding: const EdgeInsets.symmetric(vertical: 26),
                      child: Center(
                        child: Text(
                          activeTxt.noEvents,
                          style: TextStyle(
                            fontSize: 13,
                            color: activePal.textMuted,
                          ),
                        ),
                      ),
                    )
                  else
                    Flexible(
                      child: ListView.separated(
                        shrinkWrap: true,
                        physics: const BouncingScrollPhysics(),
                        itemCount: events.length,
                        separatorBuilder: (_, _) => const SizedBox(height: 6),
                        itemBuilder: (context, index) {
                          final ev = events[index];
                          return _DayPeekEventRow(
                            event: ev,
                            prefs: prefs,
                            pal: activePal,
                            txt: activeTxt,
                            onTap: () {
                              HapticFeedback.selectionClick();
                              Navigator.of(sheetCtx).pop();
                              onSelectEvent(ev, cleanDay);
                            },
                          );
                        },
                      ),
                    ),
                ],
              ),
            ),
          );
        },
      );
    },
  );
}

Widget _buildWeatherPill(DailyWeather weather, Day0Palette pal) {
  final visual = weatherIconAndColor(weather.kind, pal.dark);
  return Container(
    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2.5),
    decoration: BoxDecoration(
      color: pal.bgPill,
      borderRadius: BorderRadius.circular(999),
    ),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(visual.icon, size: 13, color: visual.color),
        const SizedBox(width: 4),
        Text(
          '${weather.tempHigh}° / ${weather.tempLow}°',
          style: TextStyle(
            fontSize: 11,
            fontWeight: FontWeight.w600,
            color: pal.textSecondary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ],
    ),
  );
}

class _DayPeekEventRow extends StatelessWidget {
  final CalendarEvent event;
  final AppPrefs prefs;
  final Day0Palette pal;
  final UiText txt;
  final VoidCallback onTap;

  const _DayPeekEventRow({
    required this.event,
    required this.prefs,
    required this.pal,
    required this.txt,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final solid = prefs.cardStyle.isSolidFor(event.solidAccent);
    final cc = pal.cardStyled(
      event.color,
      prefs.cardStyle,
      solidAccent: event.solidAccent,
    );
    final classicCc = pal.card(event.color);
    final isStriped = event.striped;
    final radius = prefs.cardRadius(10.0);
    final bg = isStriped
        ? stripedCardBg(cc: cc, isSolid: solid, dark: pal.dark)
        : (solid ? cc.bg : cc.bg.withValues(alpha: pal.dark ? 0.72 : 0.62));
    final titleColor = isStriped
        ? stripedCardTitleColor(classicCc: classicCc, cc: cc, isSolid: solid)
        : cc.title;
    final metaColor = isStriped ? classicCc.meta : cc.meta;
    final icon = solid
        ? resolveEventIcon(event)
        : (event.icon != null && event.icon!.isNotEmpty
              ? resolveEventIcon(event)
              : null);
    final timeLabel = event.allDay
        ? txt.allDay
        : '${formatMinutes(event.startMin)} – ${formatMinutes(event.effectiveEndMin)}';

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Opacity(
        opacity: event.completed ? 0.56 : 1.0,
        child: Container(
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(radius),
            border: isStriped
                ? Border.all(
                    color: (solid ? cc.bg : cc.border).withValues(alpha: 0.52),
                    width: 0.9,
                  )
                : (!solid
                      ? Border.all(
                          color: cc.border.withValues(
                            alpha: pal.dark ? 0.50 : 0.45,
                          ),
                          width: 0.7,
                        )
                      : null),
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(radius),
            child: Stack(
              children: [
                Positioned.fill(child: ColoredBox(color: bg)),
                if (isStriped)
                  Positioned.fill(
                    child: CustomPaint(
                      painter: DiagonalStripesPainter(
                        stripeColor: solid
                            ? cc.bg.withValues(alpha: 0.28)
                            : cc.bar.withValues(
                                alpha: pal.dark ? 0.22 : 0.14,
                              ),
                      ),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 9,
                  ),
                  child: Row(
                    children: [
                      if (!solid) ...[
                        Container(
                          width: 3.5,
                          height: 20,
                          decoration: BoxDecoration(
                            color: isStriped ? classicCc.bar : cc.bar,
                            borderRadius: BorderRadius.circular(
                              prefs.cardRadius(999.0),
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                      ],
                      if (icon != null) ...[
                        Icon(
                          icon,
                          size: 14,
                          color: solid ? titleColor : cc.bar,
                        ),
                        const SizedBox(width: 6),
                      ],
                      Expanded(
                        child: Text(
                          event.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 13.5,
                            fontWeight: FontWeight.w600,
                            color: titleColor,
                            decoration: event.completed
                                ? TextDecoration.lineThrough
                                : null,
                          ),
                        ),
                      ),
                      if (event.effectivePrepMins > 0) ...[
                        const SizedBox(width: 6),
                        Icon(
                          prepKindIcon(event.effectivePrepKind),
                          size: 12,
                          color: metaColor,
                        ),
                        const SizedBox(width: 2),
                        Text(
                          formatDurationShort(event.effectivePrepMins),
                          style: TextStyle(
                            fontSize: 10.5,
                            fontWeight: FontWeight.w500,
                            color: metaColor,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ],
                      const SizedBox(width: 8),
                      Text(
                        timeLabel,
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w600,
                          color: metaColor,
                          fontFeatures: const [FontFeature.tabularFigures()],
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
    );
  }
}

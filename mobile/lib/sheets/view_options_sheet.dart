import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';
import '../views/widgets/elastic_slider.dart';

/// 视图专属快捷选项半透明底卡：
/// - 轻阻隔毛玻璃表面，切换任意选项即时预览且不关闭底卡；
/// - 按当前视图（年 / 时间轴 / 月 / 周格 / 列表）精准裁剪选项，零二级浮层与冗余文案。
Future<void> showViewOptionsSheet(
  BuildContext context, {
  required Day0Controller controller,
  required Day0Palette pal,
  required UiText txt,
  required bool isYearView,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(alpha: 0.12),
    builder: (sheetCtx) {
      return AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) {
          final screenH = MediaQuery.sizeOf(ctx).height;
          final bottomSafe = MediaQuery.paddingOf(ctx).bottom;
          final prefs = controller.prefs;
          final activePal = Day0Palette.forTheme(
            prefs.darkMode,
            prefs.colorScheme,
          );
          final activeTxt = UiText(prefs.lang);

          return ConstrainedBox(
            constraints: BoxConstraints(maxHeight: screenH * 0.54),
            child: ClipRRect(
              borderRadius: const BorderRadius.vertical(
                top: Radius.circular(24),
              ),
              child: BackdropFilter(
                filter: ImageFilter.blur(sigmaX: 22, sigmaY: 22),
                child: Container(
                  padding: EdgeInsets.fromLTRB(16, 10, 16, bottomSafe + 16),
                  decoration: BoxDecoration(
                    color: activePal.bgElevated.withValues(
                      alpha: activePal.dark ? 0.88 : 0.90,
                    ),
                    borderRadius: const BorderRadius.vertical(
                      top: Radius.circular(24),
                    ),
                    border: Border(
                      top: BorderSide(color: activePal.border, width: 0.8),
                    ),
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      // 顶部轻拖把手
                      Container(
                        width: 36,
                        height: 4,
                        margin: const EdgeInsets.only(bottom: 10),
                        decoration: BoxDecoration(
                          color: activePal.border,
                          borderRadius: BorderRadius.circular(999),
                        ),
                      ),
                      // 极简标题行
                      Row(
                        children: [
                          Text(
                            activeTxt.viewOptions,
                            style: TextStyle(
                              fontSize: 15.5,
                              fontWeight: FontWeight.w700,
                              color: activePal.textPrimary,
                            ),
                          ),
                          const Spacer(),
                          GestureDetector(
                            behavior: HitTestBehavior.opaque,
                            onTap: () {
                              HapticFeedback.selectionClick();
                              Navigator.of(sheetCtx).pop();
                            },
                            child: Container(
                              width: 26,
                              height: 26,
                              alignment: Alignment.center,
                              decoration: BoxDecoration(
                                color: activePal.bgPill,
                                shape: BoxShape.circle,
                              ),
                              child: Icon(
                                Icons.close_rounded,
                                size: 15,
                                color: activePal.textSecondary,
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      Flexible(
                        child: SingleChildScrollView(
                          physics: const BouncingScrollPhysics(),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: _buildViewSpecificControls(
                              context: ctx,
                              controller: controller,
                              prefs: prefs,
                              pal: activePal,
                              txt: activeTxt,
                              isYearView: isYearView,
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
    },
  );
}

List<Widget> _buildViewSpecificControls({
  required BuildContext context,
  required Day0Controller controller,
  required AppPrefs prefs,
  required Day0Palette pal,
  required UiText txt,
  required bool isYearView,
}) {
  final zh = prefs.lang == AppLang.zh;

  if (isYearView) {
    return [
      _switchRow(
        label: txt.lunar,
        value: prefs.showLunar,
        pal: pal,
        onChanged: (v) {
          HapticFeedback.selectionClick();
          controller.updatePrefs(prefs.copyWith(showLunar: v));
        },
      ),
      _switchRow(
        label: txt.focusFold,
        value: prefs.focusMask,
        pal: pal,
        onChanged: (v) {
          HapticFeedback.selectionClick();
          controller.updatePrefs(prefs.copyWith(focusMask: v));
        },
      ),
    ];
  }

  switch (controller.viewMode) {
    case MobileViewMode.timeline:
      const dayPresets = [1, 3, 5, 7];
      final curDays = controller.timelineDays;
      final dayIdx = curDays <= 1
          ? 0
          : curDays <= 3
          ? 1
          : curDays <= 5
          ? 2
          : 3;
      final pastIdx = MonthPastEvents.values.indexOf(prefs.gridPastEvents);

      return [
        _labeledRow(
          label: zh ? '天数' : '日数',
          pal: pal,
          control: SlidingSegmentedPill(
            labels: [for (final d in dayPresets) txt.daysBadge(d)],
            selectedIndex: dayIdx,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) {
              controller.setTimelineZoom(days: dayPresets[idx], persist: true);
            },
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.density,
          pal: pal,
          control: Day0ElasticSlider(
            key: const ValueKey('view-options-density-slider'),
            min: 24,
            max: 108,
            step: 2,
            value: controller.timelineHourHeight.clamp(24.0, 108.0),
            defaultValue: 62.0,
            pal: pal,
            compact: true,
            labelBuilder: (v) => '${(v / 62.0 * 100).round()}%',
            showRestingValue: true,
            semanticsLabel: txt.density,
            onChanged: (v) => controller.setTimelineZoom(hourHeight: v),
            onChangeEnd: (v) =>
                controller.setTimelineZoom(hourHeight: v, persist: true),
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.dayEndHour,
          pal: pal,
          control: Day0ElasticSlider(
            key: const ValueKey('view-options-day-end-slider'),
            min: 24,
            max: 28,
            step: 1,
            value: prefs.clampedDayEndHour.toDouble(),
            pal: pal,
            compact: true,
            tickCount: 5,
            labelBuilder: (v) =>
                v.round() <= 24 ? '24:00' : '+${v.round() - 24}',
            showRestingValue: true,
            semanticsLabel: txt.dayEndHour,
            onChanged: (v) =>
                controller.updatePrefs(prefs.copyWith(dayEndHour: v.round())),
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.pastEvents,
          pal: pal,
          control: SlidingSegmentedPill(
            labels: _pastLabels(prefs.lang),
            selectedIndex: pastIdx < 0 ? 0 : pastIdx,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) {
              controller.updatePrefs(
                prefs.copyWith(gridPastEvents: MonthPastEvents.values[idx]),
              );
            },
          ),
        ),
        const SizedBox(height: 8),
        _switchRow(
          label: txt.cardTimePos,
          trailingTag: txt.timeBottom,
          value: prefs.cardTimeAtBottom,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(cardTimeAtBottom: v));
          },
        ),
        _switchRow(
          label: txt.focusFold,
          value: prefs.focusMask,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(focusMask: v));
          },
        ),
        _switchRow(
          label: txt.lunar,
          value: prefs.showLunar,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(showLunar: v));
          },
        ),
        if (prefs.screenTimeEnabled) ...[
          _switchRow(
            label: txt.stCompareMode,
            value: prefs.gridCompareScreenTime,
            pal: pal,
            onChanged: (v) {
              HapticFeedback.selectionClick();
              controller.updatePrefs(prefs.copyWith(gridCompareScreenTime: v));
            },
          ),
          if (prefs.gridCompareScreenTime) ...[
            const SizedBox(height: 6),
            _labeledRow(
              label: txt.stBucketGranularity,
              pal: pal,
              control: _chipBar<int>(
                values: const [0, 15, 30, 60],
                selected: prefs.stBucketAuto
                    ? 0
                    : (const [15, 30, 60].contains(prefs.screenTimeBucketMins)
                          ? prefs.screenTimeBucketMins
                          : 15),
                labelOf: (v) => v == 0 ? txt.stAuto : '${v}m',
                pal: pal,
                reduce: day0ReduceMotion(context),
                onSelected: (v) {
                  HapticFeedback.selectionClick();
                  if (v == 0) {
                    controller.updatePrefs(prefs.copyWith(stBucketAuto: true));
                  } else {
                    controller.updatePrefs(
                      prefs.copyWith(
                        stBucketAuto: false,
                        screenTimeBucketMins: v,
                      ),
                    );
                  }
                },
              ),
            ),
          ],
        ],
      ];

    case MobileViewMode.split:
      final splitMode = controller.mobileUiState.monthSplitMode;
      final adjIdx = MonthAdjacentEvents.values.indexOf(
        prefs.monthAdjacentEvents,
      );
      final pastIdx = MonthPastEvents.values.indexOf(prefs.monthPastEvents);
      const sortValues = [
        MonthSortOrder.time,
        MonthSortOrder.color,
        MonthSortOrder.title,
      ];
      final sortIdx = sortValues.indexOf(prefs.monthSortOrder);
      const capValues = [0, 3, 4, 5, 6];
      final capIdx = capValues.indexOf(prefs.monthItemsPerDay);
      final safeCapIdx = capIdx < 0 ? 0 : capIdx;

      return [
        _labeledRow(
          label: txt.monthLayout,
          pal: pal,
          control: SlidingSegmentedPill(
            labels: [txt.monthGrid, txt.monthSplit],
            selectedIndex: splitMode ? 1 : 0,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) => controller.setMonthSplitMode(idx == 1),
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.adjacentMonths,
          pal: pal,
          control: SlidingSegmentedPill(
            labels: _adjacentLabels(prefs.lang),
            selectedIndex: adjIdx < 0 ? 1 : adjIdx,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) {
              controller.updatePrefs(
                prefs.copyWith(
                  monthAdjacentEvents: MonthAdjacentEvents.values[idx],
                ),
              );
            },
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.pastEvents,
          pal: pal,
          control: SlidingSegmentedPill(
            labels: _pastLabels(prefs.lang),
            selectedIndex: pastIdx < 0 ? 0 : pastIdx,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) {
              controller.updatePrefs(
                prefs.copyWith(monthPastEvents: MonthPastEvents.values[idx]),
              );
            },
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.sortOrder,
          pal: pal,
          control: SlidingSegmentedPill(
            labels: _sortLabels(prefs.lang),
            selectedIndex: sortIdx < 0 ? 0 : sortIdx,
            pal: pal,
            height: 32,
            fontSize: 12,
            onSelected: (idx) {
              controller.updatePrefs(
                prefs.copyWith(monthSortOrder: sortValues[idx]),
              );
            },
          ),
        ),
        const SizedBox(height: 10),
        _labeledRow(
          label: txt.itemsPerDay,
          pal: pal,
          control: Day0ElasticSlider(
            key: const ValueKey('view-options-month-cap-slider'),
            min: 0,
            max: 4,
            step: 1,
            value: safeCapIdx.toDouble(),
            pal: pal,
            compact: true,
            tickCount: 5,
            labelBuilder: (v) {
              final i = v.round().clamp(0, capValues.length - 1);
              return i == 0 ? (zh ? '自动' : '自動') : '${capValues[i]}';
            },
            showRestingValue: true,
            semanticsLabel: txt.itemsPerDay,
            onChanged: (v) {
              final i = v.round().clamp(0, capValues.length - 1);
              controller.updatePrefs(
                prefs.copyWith(monthItemsPerDay: capValues[i]),
              );
            },
          ),
        ),
        const SizedBox(height: 8),
        _switchRow(
          label: txt.titleTwoLines,
          value: prefs.monthTitleTwoLines,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(monthTitleTwoLines: v));
          },
        ),
        _switchRow(
          label: txt.timeAfterTitle,
          value: prefs.monthTimeAfterTitle,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(monthTimeAfterTitle: v));
          },
        ),
        _switchRow(
          label: txt.lunar,
          value: prefs.showLunar,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(showLunar: v));
          },
        ),
      ];

    case MobileViewMode.weekGrid:
      final hasCustomSize = [
        for (var i = 0; i < 7; i++) controller.weekCardSizeFor(i),
      ].any((s) => s != WeekCardSize.medium);

      return [
        _switchRow(
          label: txt.lunar,
          value: prefs.showLunar,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(showLunar: v));
          },
        ),
        _switchRow(
          label: txt.focusFold,
          value: prefs.focusMask,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(focusMask: v));
          },
        ),
        const SizedBox(height: 8),
        GestureDetector(
          key: const ValueKey('view-options-reset-week-sizes'),
          behavior: HitTestBehavior.opaque,
          onTap: () {
            HapticFeedback.selectionClick();
            for (var i = 0; i < 7; i++) {
              controller.setWeekCardSize(i, WeekCardSize.medium);
            }
          },
          child: Container(
            height: 40,
            padding: const EdgeInsets.symmetric(horizontal: 14),
            decoration: BoxDecoration(
              color: pal.bgPill,
              borderRadius: BorderRadius.circular(12),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Icon(
                  Icons.restart_alt_rounded,
                  size: 16,
                  color: hasCustomSize ? pal.textPrimary : pal.textMuted,
                ),
                const SizedBox(width: 6),
                Text(
                  zh ? '重置卡片尺寸' : 'カードサイズをリセット',
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w600,
                    color: hasCustomSize ? pal.textPrimary : pal.textMuted,
                  ),
                ),
              ],
            ),
          ),
        ),
      ];

    case MobileViewMode.list:
      return [
        _switchRow(
          label: txt.lunar,
          value: prefs.showLunar,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(showLunar: v));
          },
        ),
        _switchRow(
          label: txt.focusFold,
          value: prefs.focusMask,
          pal: pal,
          onChanged: (v) {
            HapticFeedback.selectionClick();
            controller.updatePrefs(prefs.copyWith(focusMask: v));
          },
        ),
      ];

    case MobileViewMode.screenTime:
      final reduce = day0ReduceMotion(context);
      switch (controller.stRange) {
        case ScreenTimeRange.day:
          const mergeValues = [0, 2, 5, 15];
          return [
            _switchRow(
              label: txt.stFoldAway,
              value: prefs.stDayFoldAway,
              pal: pal,
              onChanged: (v) {
                HapticFeedback.selectionClick();
                controller.updatePrefs(prefs.copyWith(stDayFoldAway: v));
              },
            ),
            const SizedBox(height: 8),
            _labeledRow(
              label: txt.stLanesCount,
              pal: pal,
              control: SlidingSegmentedPill(
                labels: const ['3', '4', '5'],
                selectedIndex: (controller.stMobileMaxLanes - 3).clamp(0, 2),
                pal: pal,
                height: 32,
                fontSize: 12,
                onSelected: (idx) => controller.setStMobileMaxLanes(idx + 3),
              ),
            ),
            const SizedBox(height: 10),
            _labeledRow(
              label: txt.stMergeGap,
              pal: pal,
              control: _chipBar<int>(
                values: mergeValues,
                selected: mergeValues.contains(prefs.stDayMergeMins)
                    ? prefs.stDayMergeMins
                    : 5,
                labelOf: (v) => v == 0 ? txt.stOff : '${v}m',
                pal: pal,
                reduce: reduce,
                onSelected: (v) {
                  HapticFeedback.selectionClick();
                  controller.updatePrefs(prefs.copyWith(stDayMergeMins: v));
                },
              ),
            ),
          ];

        case ScreenTimeRange.week:
          const bucketValues = [0, 15, 30, 60];
          return [
            _labeledRow(
              label: txt.stBucketGranularity,
              pal: pal,
              control: _chipBar<int>(
                values: bucketValues,
                selected: prefs.stBucketAuto
                    ? 0
                    : (const [15, 30, 60].contains(prefs.screenTimeBucketMins)
                          ? prefs.screenTimeBucketMins
                          : 15),
                labelOf: (v) => v == 0 ? txt.stAuto : '${v}m',
                pal: pal,
                reduce: reduce,
                onSelected: (v) {
                  HapticFeedback.selectionClick();
                  if (v == 0) {
                    controller.updatePrefs(prefs.copyWith(stBucketAuto: true));
                  } else {
                    controller.updatePrefs(
                      prefs.copyWith(
                        stBucketAuto: false,
                        screenTimeBucketMins: v,
                      ),
                    );
                  }
                },
              ),
            ),
          ];

        case ScreenTimeRange.month:
        case ScreenTimeRange.year:
          final rangeIdx = ScreenTimeRange.values.indexOf(controller.stRange);
          return [
            _labeledRow(
              label: zh ? '范围' : '範囲',
              pal: pal,
              control: SlidingSegmentedPill(
                labels: [
                  txt.stRangeDay,
                  txt.stRangeWeek,
                  txt.stRangeMonth,
                  txt.stRangeYear,
                ],
                selectedIndex: rangeIdx < 0 ? 0 : rangeIdx,
                pal: pal,
                height: 32,
                fontSize: 12,
                onSelected: (idx) =>
                    controller.setStRange(ScreenTimeRange.values[idx]),
              ),
            ),
          ];
      }
  }
}

List<String> _adjacentLabels(AppLang lang) => lang == AppLang.zh
    ? const ['显示', '淡出', '隐藏']
    : const ['表示', '薄く', '非表示'];

List<String> _pastLabels(AppLang lang) => lang == AppLang.zh
    ? const ['正常', '半透明', '灰色']
    : const ['標準', '半透明', 'グレー'];

List<String> _sortLabels(AppLang lang) => lang == AppLang.zh
    ? const ['时间', '颜色', '标题']
    : const ['時刻', 'カラー', 'タイトル'];

Widget _labeledRow({
  required String label,
  required Day0Palette pal,
  required Widget control,
}) {
  return Row(
    crossAxisAlignment: CrossAxisAlignment.center,
    children: [
      SizedBox(
        width: 84,
        child: Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: 12.5,
            fontWeight: FontWeight.w500,
            color: pal.textSecondary,
          ),
        ),
      ),
      const SizedBox(width: 10),
      Expanded(child: control),
    ],
  );
}

Widget _chipBar<T>({
  required List<T> values,
  required T selected,
  required String Function(T) labelOf,
  required Day0Palette pal,
  required bool reduce,
  required ValueChanged<T> onSelected,
}) {
  final dur = reduce ? Duration.zero : kDay0DurationControl;
  return Row(
    children: [
      for (var i = 0; i < values.length; i++) ...[
        if (i > 0) const SizedBox(width: 4),
        Expanded(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => onSelected(values[i]),
            child: AnimatedContainer(
              duration: dur,
              curve: kDay0CurveOut,
              height: 32,
              padding: const EdgeInsets.symmetric(horizontal: 3),
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: values[i] == selected ? pal.bgPillActive : pal.bgPill,
                borderRadius: BorderRadius.circular(9),
                border: Border.all(
                  color: values[i] == selected
                      ? pal.border
                      : Colors.transparent,
                  width: 0.9,
                ),
                boxShadow: values[i] == selected
                    ? [
                        BoxShadow(
                          color: Colors.black.withValues(
                            alpha: pal.dark ? 0.24 : 0.06,
                          ),
                          blurRadius: 4,
                          offset: const Offset(0, 1),
                        ),
                      ]
                    : null,
              ),
              child: FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  labelOf(values[i]),
                  maxLines: 1,
                  style: TextStyle(
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                    color: values[i] == selected
                        ? pal.textPrimary
                        : pal.textSecondary,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    ],
  );
}

Widget _switchRow({
  required String label,
  String? trailingTag,
  required bool value,
  required Day0Palette pal,
  required ValueChanged<bool> onChanged,
}) {
  return GestureDetector(
    behavior: HitTestBehavior.opaque,
    onTap: () => onChanged(!value),
    child: SizedBox(
      height: 42,
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 13.5,
                      fontWeight: FontWeight.w500,
                      color: pal.textPrimary,
                    ),
                  ),
                ),
                if (trailingTag != null) ...[
                  const SizedBox(width: 6),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 6,
                      vertical: 1.5,
                    ),
                    decoration: BoxDecoration(
                      color: pal.bgPill,
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Text(
                      trailingTag,
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w600,
                        color: pal.textMuted,
                      ),
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(width: 8),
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

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// Day0 手机端极简设置底卡：浅/深主题、柔和/色块双可视化预览卡、农历、聚焦折叠、中日双语、分类显隐。
class Day0SettingsSheet extends StatelessWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;

  const Day0SettingsSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
  });

  @override
  Widget build(BuildContext context) {
    final p = controller.prefs;
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final classicMint = pal.card(CalendarColor.mint);
    final solidMint = pal.cardSolid(CalendarColor.mint);

    return Container(
      padding: EdgeInsets.fromLTRB(20, 12, 20, bottomSafe + 20),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: const BorderRadius.vertical(top: Radius.circular(26)),
      ),
      child: SingleChildScrollView(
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
                  color: pal.border,
                  borderRadius: BorderRadius.circular(999),
                ),
              ),
            ),
            Text(
              txt.settings,
              style: TextStyle(
                fontSize: 17,
                fontWeight: FontWeight.w700,
                color: pal.textPrimary,
              ),
            ),
            const SizedBox(height: 16),
            // 1. 浅色 / 深色
            _row(
              txt.theme,
              _segmented(
                items: [(txt.light, !p.darkMode), (txt.dark, p.darkMode)],
                onSelect: (idx) {
                  HapticFeedback.selectionClick();
                  controller.updatePrefs(p.copyWith(darkMode: idx == 1));
                },
              ),
            ),
            const SizedBox(height: 14),
            // 2. 卡片样式：双可视化预览卡（柔和 vs 色块）
            _row(
              txt.cardStyle,
              Row(
                children: [
                  Expanded(
                    child: _cardStylePreview(
                      label: txt.cardClassic,
                      selected: p.cardStyle == CardStyle.classic,
                      child: Container(
                        height: 34,
                        decoration: BoxDecoration(
                          color: classicMint.bg,
                          borderRadius: BorderRadius.circular(6),
                          border: Border.all(
                            color: classicMint.border.withValues(alpha: 0.6),
                          ),
                        ),
                        child: Row(
                          children: [
                            Container(
                              width: 3,
                              margin: const EdgeInsets.fromLTRB(3, 3, 6, 3),
                              decoration: BoxDecoration(
                                color: classicMint.bar,
                                borderRadius: BorderRadius.circular(999),
                              ),
                            ),
                            Column(
                              mainAxisAlignment: MainAxisAlignment.center,
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Container(
                                  width: 26,
                                  height: 3,
                                  decoration: BoxDecoration(
                                    color: classicMint.meta.withValues(alpha: 0.65),
                                    borderRadius: BorderRadius.circular(99),
                                  ),
                                ),
                                const SizedBox(height: 4),
                                Container(
                                  width: 48,
                                  height: 4,
                                  decoration: BoxDecoration(
                                    color: classicMint.title.withValues(alpha: 0.85),
                                    borderRadius: BorderRadius.circular(99),
                                  ),
                                ),
                              ],
                            ),
                          ],
                        ),
                      ),
                      onTap: () {
                        HapticFeedback.selectionClick();
                        controller.updatePrefs(
                          p.copyWith(cardStyle: CardStyle.classic),
                        );
                      },
                    ),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: _cardStylePreview(
                      label: txt.cardSolid,
                      selected: p.cardStyle == CardStyle.solid,
                      child: Container(
                        height: 34,
                        padding: const EdgeInsets.symmetric(horizontal: 8),
                        decoration: BoxDecoration(
                          color: solidMint.bg,
                          borderRadius: BorderRadius.circular(6),
                        ),
                        child: Row(
                          children: [
                            Icon(
                              Icons.local_hospital_outlined,
                              size: 12,
                              color: solidMint.title,
                            ),
                            const SizedBox(width: 5),
                            Container(
                              width: 44,
                              height: 4.5,
                              decoration: BoxDecoration(
                                color: solidMint.title.withValues(alpha: 0.88),
                                borderRadius: BorderRadius.circular(99),
                              ),
                            ),
                          ],
                        ),
                      ),
                      onTap: () {
                        HapticFeedback.selectionClick();
                        controller.updatePrefs(
                          p.copyWith(cardStyle: CardStyle.solid),
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 14),
            // 3. 语言（简体中文 / 日本語）
            _row(
              txt.language,
              _segmented(
                items: [
                  ('简体中文', p.lang == AppLang.zh),
                  ('日本語', p.lang == AppLang.ja),
                ],
                onSelect: (idx) {
                  HapticFeedback.selectionClick();
                  controller.updatePrefs(
                    p.copyWith(lang: idx == 0 ? AppLang.zh : AppLang.ja),
                  );
                },
              ),
            ),
            const SizedBox(height: 8),
            // 4. 农历 & 聚焦折叠开关
            _switchRow(txt.lunar, p.showLunar, (v) {
              HapticFeedback.selectionClick();
              controller.updatePrefs(p.copyWith(showLunar: v));
            }),
            _switchRow(txt.focusFold, p.focusMask, (v) {
              HapticFeedback.selectionClick();
              controller.updatePrefs(p.copyWith(focusMask: v));
            }),
            const SizedBox(height: 10),
            // 5. 分类可见性
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                for (final col in CalendarColor.values)
                  GestureDetector(
                    onTap: () {
                      HapticFeedback.selectionClick();
                      controller.toggleHiddenColor(col);
                    },
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 10,
                        vertical: 6,
                      ),
                      decoration: BoxDecoration(
                        color: controller.hiddenColors.contains(col)
                            ? pal.bgPill.withValues(alpha: 0.45)
                            : pal.bgPill,
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Container(
                            width: 8,
                            height: 8,
                            decoration: BoxDecoration(
                              color: pal
                                  .cardStyled(col, p.cardStyle)
                                  .bar
                                  .withValues(
                                    alpha: controller.hiddenColors.contains(col)
                                        ? 0.3
                                        : 1.0,
                                  ),
                              shape: BoxShape.circle,
                            ),
                          ),
                          const SizedBox(width: 6),
                          Text(
                            col.labelFor(p.lang),
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.w500,
                              color: controller.hiddenColors.contains(col)
                                  ? pal.textMuted
                                  : pal.textPrimary,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _row(String label, Widget control) {
    return Row(
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        SizedBox(
          width: 60,
          child: Text(
            label,
            style: TextStyle(
              fontSize: 13,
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

  Widget _segmented({
    required List<(String, bool)> items,
    required void Function(int) onSelect,
  }) {
    return Container(
      height: 34,
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(
        color: pal.bgPill,
        borderRadius: BorderRadius.circular(11),
      ),
      child: Row(
        children: [
          for (var i = 0; i < items.length; i++)
            Expanded(
              child: GestureDetector(
                onTap: () => onSelect(i),
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 180),
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: items[i].$2 ? pal.bgPillActive : Colors.transparent,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Text(
                    items[i].$1,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: items[i].$2
                          ? pal.textPrimary
                          : pal.textSecondary,
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _cardStylePreview({
    required String label,
    required bool selected,
    required Widget child,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      onTap: onTap,
      child: Column(
        children: [
          Container(
            padding: const EdgeInsets.all(7),
            decoration: BoxDecoration(
              color: pal.bgWindow,
              borderRadius: BorderRadius.circular(11),
              border: Border.all(
                color: selected ? pal.todayBadgeBg : pal.border,
                width: selected ? 2.0 : 1.0,
              ),
            ),
            child: child,
          ),
          const SizedBox(height: 5),
          Text(
            label,
            style: TextStyle(
              fontSize: 12,
              fontWeight: FontWeight.w600,
              color: selected ? pal.textPrimary : pal.textSecondary,
            ),
          ),
        ],
      ),
    );
  }

  Widget _switchRow(
    String label,
    bool value,
    ValueChanged<bool> onChanged,
  ) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: [
        Text(
          label,
          style: TextStyle(
            fontSize: 13.5,
            fontWeight: FontWeight.w500,
            color: pal.textPrimary,
          ),
        ),
        Switch.adaptive(
          value: value,
          activeTrackColor: pal.todayBadgeBg,
          onChanged: onChanged,
        ),
      ],
    );
  }
}

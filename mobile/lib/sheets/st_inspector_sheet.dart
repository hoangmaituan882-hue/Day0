import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';

/// 非阻塞三段式屏幕时间底卡（Peek 迷你态 ↔ 展开分类/应用/域名明细态）：
/// - 贴底非阻塞，收起态点击其他屏幕时间块时无缝切换 `controller.peekStItem`；
/// - 顶栏 1:1 跟手拖拽 + 苹果橡皮筋越界阻力 + 速度预测落位。
class Day0ScreenTimePeekSheet extends StatefulWidget {
  final Day0Controller controller;
  final Day0Palette pal;
  final UiText txt;
  final void Function(StInspectorItem item) onConvertToEvent;

  const Day0ScreenTimePeekSheet({
    super.key,
    required this.controller,
    required this.pal,
    required this.txt,
    required this.onConvertToEvent,
  });

  @override
  State<Day0ScreenTimePeekSheet> createState() =>
      _Day0ScreenTimePeekSheetState();
}

class _Day0ScreenTimePeekSheetState extends State<Day0ScreenTimePeekSheet> {
  double _dragDy = 0.0;
  bool _dragging = false;

  Day0Controller get controller => widget.controller;
  Day0Palette get pal => widget.pal;
  UiText get txt => widget.txt;

  static Color _hexColor(int rgb) => Color(0xFF000000 | (rgb & 0x00FFFFFF));

  static double _rubberBand(double offset, double dimension) {
    return (offset * dimension * 0.55) / (dimension + 0.55 * offset.abs());
  }

  void _onVerticalDragStart(DragStartDetails _) {
    setState(() => _dragging = true);
  }

  void _onVerticalDragUpdate(DragUpdateDetails details) {
    setState(() => _dragDy += details.delta.dy);
  }

  void _onVerticalDragEnd(DragEndDetails details, bool expanded) {
    final vy = details.primaryVelocity ?? 0.0;
    final projected = _dragDy + (vy / 1000.0) * 140.0;
    setState(() {
      _dragging = false;
      _dragDy = 0.0;
    });
    if (projected < -44 && !expanded) {
      HapticFeedback.lightImpact();
      controller.setStPeekExpanded(true);
    } else if (projected > 54) {
      HapticFeedback.selectionClick();
      if (expanded && projected < 185) {
        controller.setStPeekExpanded(false);
      } else {
        controller.closeStPeek();
      }
    }
  }

  void _onVerticalDragCancel() {
    if (!_dragging && _dragDy == 0.0) return;
    setState(() {
      _dragging = false;
      _dragDy = 0.0;
    });
  }

  @override
  Widget build(BuildContext context) {
    final item = controller.peekStItem;
    if (item == null) return const SizedBox.shrink();

    final expanded = controller.peekStExpanded;
    final reduce = day0ReduceMotion(context);
    final accent = _hexColor(item.categoryColor);
    final bottomSafe = MediaQuery.paddingOf(context).bottom;
    final screenH = MediaQuery.sizeOf(context).height;
    final maxSheetH = screenH * 0.74;

    final primary = item.primaryTitle?.trim();
    final showPrimary =
        primary != null &&
        primary.isNotEmpty &&
        primary != item.title.trim();

    final visualDy = _dragDy < 0
        ? (expanded ? _rubberBand(_dragDy, 90.0) : _dragDy.clamp(-84.0, 0.0))
        : _dragDy.clamp(0.0, 220.0);

    final badgeFg = pal.dark
        ? Color.lerp(accent, Colors.white, 0.44)!
        : Color.lerp(accent, Colors.black, 0.30)!;

    final hasCategoriesBreakdown = item.categories.length > 1;
    final visibleApps = item.apps.take(12).toList();
    final hasExpandedDetail =
        expanded && (hasCategoriesBreakdown || visibleApps.isNotEmpty);

    final handleAndHeader = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onVerticalDragStart: _onVerticalDragStart,
      onVerticalDragUpdate: _onVerticalDragUpdate,
      onVerticalDragEnd: (details) => _onVerticalDragEnd(details, expanded),
      onVerticalDragCancel: _onVerticalDragCancel,
      child: Padding(
        padding: const EdgeInsets.only(top: 10, bottom: 8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Center(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  HapticFeedback.selectionClick();
                  controller.setStPeekExpanded(!expanded);
                },
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Container(
                    width: 36,
                    height: 4,
                    decoration: BoxDecoration(
                      color: pal.border,
                      borderRadius: BorderRadius.circular(999),
                    ),
                  ),
                ),
              ),
            ),
            Row(
              children: [
                Container(
                  width: 4,
                  height: 22,
                  margin: const EdgeInsets.only(right: 10),
                  decoration: BoxDecoration(
                    color: accent,
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
                Expanded(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: () {
                      HapticFeedback.selectionClick();
                      controller.setStPeekExpanded(!expanded);
                    },
                    child: Text(
                      item.title,
                      maxLines: expanded ? 2 : 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 15.5,
                        fontWeight: FontWeight.w700,
                        color: pal.textPrimary,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                GestureDetector(
                  key: const ValueKey('st-peek-close'),
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    controller.closeStPeek();
                  },
                  child: Container(
                    width: 28,
                    height: 28,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: pal.bgPill,
                      shape: BoxShape.circle,
                    ),
                    child: Icon(
                      Icons.close_rounded,
                      size: 15,
                      color: pal.textSecondary,
                    ),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );

    final summaryBlock = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Wrap(
          spacing: 8,
          runSpacing: 5,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              '${formatMinutes(item.startMin)} – ${formatMinutes(item.endMin)}',
              style: TextStyle(
                fontSize: 13,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
              decoration: BoxDecoration(
                color: accent.withValues(alpha: pal.dark ? 0.24 : 0.14),
                borderRadius: BorderRadius.circular(999),
              ),
              child: Text(
                formatDurationMs(item.activeMs),
                style: TextStyle(
                  fontSize: 11.5,
                  fontWeight: FontWeight.w600,
                  color: badgeFg,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
            ),
            if (item.categoryName.trim().isNotEmpty)
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 168),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 7,
                    vertical: 2,
                  ),
                  decoration: BoxDecoration(
                    color: pal.bgPill,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    item.categoryName.trim(),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w500,
                      color: pal.textSecondary,
                    ),
                  ),
                ),
              ),
          ],
        ),
        if (showPrimary) ...[
          const SizedBox(height: 6),
          Text(
            primary,
            maxLines: expanded ? 2 : 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 12,
              fontWeight: FontWeight.w500,
              color: pal.textSecondary,
            ),
          ),
        ],
        const SizedBox(height: 9),
        _buildCategoryBar(item, accent),
      ],
    );

    final ctaButton = Padding(
      padding: const EdgeInsets.only(top: 11),
      child: GestureDetector(
        key: const ValueKey('st-convert-to-event'),
        behavior: HitTestBehavior.opaque,
        onTap: () {
          HapticFeedback.lightImpact();
          widget.onConvertToEvent(item);
        },
        child: Container(
          width: double.infinity,
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: 14),
          decoration: BoxDecoration(
            color: pal.todayBadgeBg,
            borderRadius: BorderRadius.circular(999),
          ),
          alignment: Alignment.center,
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(
                  Icons.event_available_rounded,
                  size: 16,
                  color: pal.todayBadgeFg,
                ),
                const SizedBox(width: 6),
                Text(
                  txt.stConvertToEvent,
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w600,
                    color: pal.todayBadgeFg,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );

    return Align(
      alignment: Alignment.bottomCenter,
      child: AnimatedContainer(
        duration: (_dragging || reduce) ? Duration.zero : kDay0DurationSheet,
        curve: kDay0CurveOut,
        transform: Matrix4.translationValues(0, visualDy, 0),
        margin: EdgeInsets.fromLTRB(10, 0, 10, bottomSafe + 10),
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
        constraints: BoxConstraints(maxHeight: maxSheetH),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(24),
          border: Border.all(color: pal.border),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: pal.dark ? 0.45 : 0.14),
              blurRadius: 26,
              offset: const Offset(0, 8),
            ),
          ],
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            handleAndHeader,
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onVerticalDragStart: _onVerticalDragStart,
              onVerticalDragUpdate: _onVerticalDragUpdate,
              onVerticalDragEnd: (details) =>
                  _onVerticalDragEnd(details, expanded),
              onVerticalDragCancel: _onVerticalDragCancel,
              child: summaryBlock,
            ),
            if (hasExpandedDetail)
              Flexible(
                child: Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: SingleChildScrollView(
                    physics: const BouncingScrollPhysics(),
                    child: AnimatedSwitcher(
                      duration: reduce
                          ? Duration.zero
                          : const Duration(milliseconds: 180),
                      child: Column(
                        key: ValueKey(
                          '${formatIsoDate(item.date)}-${item.startMin}-${item.endMin}-${item.title}',
                        ),
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (hasCategoriesBreakdown) ...[
                            _buildSectionLabel(txt.stCategoriesSection),
                            const SizedBox(height: 6),
                            _buildCategoryBreakdown(item.categories),
                            if (visibleApps.isNotEmpty)
                              const SizedBox(height: 12),
                          ],
                          if (visibleApps.isNotEmpty) ...[
                            _buildSectionLabel(txt.stAppsSection),
                            const SizedBox(height: 6),
                            _buildAppsBreakdown(visibleApps),
                          ],
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ctaButton,
          ],
        ),
      ),
    );
  }

  Widget _buildCategoryBar(StInspectorItem item, Color fallbackAccent) {
    final segments = item.categories
        .where((c) => c.durationMs > 0)
        .toList(growable: false);
    if (segments.isEmpty) {
      return ClipRRect(
        borderRadius: BorderRadius.circular(999),
        child: SizedBox(
          height: 5,
          width: double.infinity,
          child: ColoredBox(color: fallbackAccent),
        ),
      );
    }
    final totalMs = segments.fold<int>(0, (sum, c) => sum + c.durationMs);
    if (totalMs <= 0) {
      return ClipRRect(
        borderRadius: BorderRadius.circular(999),
        child: SizedBox(
          height: 5,
          width: double.infinity,
          child: ColoredBox(color: fallbackAccent),
        ),
      );
    }

    return ClipRRect(
      borderRadius: BorderRadius.circular(999),
      child: SizedBox(
        height: 5,
        width: double.infinity,
        child: Row(
          children: [
            for (var i = 0; i < segments.length; i++) ...[
              if (i > 0) SizedBox(width: 1.5, child: ColoredBox(color: pal.bgElevated)),
              Expanded(
                flex: math.max(
                  1,
                  ((segments[i].durationMs * 1000) / totalMs).round(),
                ),
                child: ColoredBox(color: _hexColor(segments[i].colorHex)),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _buildSectionLabel(String label) {
    return Text(
      label,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: 11.5,
        fontWeight: FontWeight.w600,
        color: pal.textMuted,
      ),
    );
  }

  Widget _buildCategoryBreakdown(List<StCategoryShare> categories) {
    final totalMs = categories.fold<int>(0, (sum, c) => sum + c.durationMs);
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: pal.border.withValues(alpha: 0.7)),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (var i = 0; i < categories.length; i++) ...[
            if (i > 0)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 6),
                child: Divider(
                  height: 0.6,
                  thickness: 0.6,
                  color: pal.gridLine,
                ),
              ),
            _buildCategoryRow(categories[i], totalMs),
          ],
        ],
      ),
    );
  }

  Widget _buildCategoryRow(StCategoryShare cat, int totalMs) {
    final pct = totalMs > 0
        ? ((cat.durationMs * 100) / totalMs).round().clamp(0, 100)
        : 0;
    return Row(
      children: [
        Container(
          width: 8,
          height: 8,
          decoration: BoxDecoration(
            color: _hexColor(cat.colorHex),
            shape: BoxShape.circle,
          ),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: Text(
            cat.name.trim().isNotEmpty ? cat.name.trim() : cat.id,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 12.5,
              fontWeight: FontWeight.w500,
              color: pal.textPrimary,
            ),
          ),
        ),
        const SizedBox(width: 8),
        Text(
          formatDurationMs(cat.durationMs),
          maxLines: 1,
          softWrap: false,
          style: TextStyle(
            fontSize: 12,
            fontWeight: FontWeight.w600,
            color: pal.textPrimary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        const SizedBox(width: 6),
        ConstrainedBox(
          constraints: const BoxConstraints(minWidth: 32),
          child: Text(
            '$pct%',
            maxLines: 1,
            softWrap: false,
            textAlign: TextAlign.right,
            style: TextStyle(
              fontSize: 11,
              fontWeight: FontWeight.w500,
              color: pal.textMuted,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildAppsBreakdown(List<StAppUsage> apps) {
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: pal.bgSidebar,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: pal.border.withValues(alpha: 0.7)),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (var i = 0; i < apps.length; i++) ...[
            if (i > 0)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 7),
                child: Divider(
                  height: 0.6,
                  thickness: 0.6,
                  color: pal.gridLine,
                ),
              ),
            _buildAppRow(apps[i]),
          ],
        ],
      ),
    );
  }

  Widget _buildAppRow(StAppUsage app) {
    final appPrimary = app.primaryTitle?.trim();
    final showAppPrimary =
        appPrimary != null &&
        appPrimary.isNotEmpty &&
        appPrimary != app.displayName.trim();
    final domains = app.isBrowser
        ? app.domains.take(5).toList(growable: false)
        : const <StDomainUsage>[];

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Container(
              width: 8,
              height: 8,
              decoration: BoxDecoration(
                color: _hexColor(app.categoryColor),
                shape: BoxShape.circle,
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                app.displayName.trim().isNotEmpty
                    ? app.displayName.trim()
                    : app.exeKey,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 12.5,
                  fontWeight: FontWeight.w600,
                  color: pal.textPrimary,
                ),
              ),
            ),
            const SizedBox(width: 8),
            Text(
              formatDurationMs(app.durationMs),
              maxLines: 1,
              softWrap: false,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: pal.textSecondary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
        if (showAppPrimary)
          Padding(
            padding: const EdgeInsets.only(left: 16, top: 2),
            child: Text(
              appPrimary,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 11,
                fontWeight: FontWeight.w400,
                color: pal.textMuted,
              ),
            ),
          ),
        if (domains.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(left: 16, top: 4),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (var j = 0; j < domains.length; j++) ...[
                  if (j > 0) const SizedBox(height: 3),
                  Row(
                    children: [
                      Container(
                        width: 4,
                        height: 4,
                        decoration: BoxDecoration(
                          color: pal.textMuted.withValues(alpha: 0.6),
                          shape: BoxShape.circle,
                        ),
                      ),
                      const SizedBox(width: 6),
                      Expanded(
                        child: Text(
                          domains[j].friendlyName.trim().isNotEmpty
                              ? domains[j].friendlyName.trim()
                              : domains[j].domain,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 11.5,
                            fontWeight: FontWeight.w400,
                            color: pal.textSecondary,
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Text(
                        formatDurationMs(domains[j].durationMs),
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
                ],
              ],
            ),
          ),
      ],
    );
  }
}

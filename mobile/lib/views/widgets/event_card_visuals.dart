import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../models/day0_models.dart';
import '../../theme/day0_palette.dart';

/// 45° 实心斜纹画笔（复刻桌面端 `grid.rs::paint_diagonal_card_stripes` 待定/柔和斜纹卡质感）。
class DiagonalStripesPainter extends CustomPainter {
  final Color stripeColor;
  final double stripeWidth;
  final double pitch;

  const DiagonalStripesPainter({
    required this.stripeColor,
    this.stripeWidth = 4.0,
    this.pitch = 9.5,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final w = size.width;
    final h = size.height;
    if (w <= 1.0 || h <= 1.0 || stripeWidth <= 0.0 || pitch <= 0.0) return;

    canvas.save();
    canvas.clipRect(Offset.zero & size);

    final path = Path();
    for (double d = -h; d < w; d += pitch) {
      path.moveTo(d, h);
      path.lineTo(d + stripeWidth, h);
      path.lineTo(d + h + stripeWidth, 0);
      path.lineTo(d + h, 0);
      path.close();
    }

    canvas.drawPath(
      path,
      Paint()
        ..color = stripeColor
        ..style = PaintingStyle.fill
        ..isAntiAlias = true,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant DiagonalStripesPainter oldDelegate) =>
      oldDelegate.stripeColor != stripeColor ||
      oldDelegate.stripeWidth != stripeWidth ||
      oldDelegate.pitch != pitch;
}

/// 色块模式「开始前行程 / 准备」帽 45° 细斜纹底纹画笔（对应桌面端 `paint_solid_prep_hatch`）。
class SolidPrepHatchPainter extends CustomPainter {
  final Color lineColor;
  final double spacing;
  final double strokeWidth;

  const SolidPrepHatchPainter({
    required this.lineColor,
    this.spacing = 7.0,
    this.strokeWidth = 1.6,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final w = size.width;
    final h = size.height;
    if (w <= 2.0 || h <= 2.0 || spacing <= 0.0 || strokeWidth <= 0.0) return;

    canvas.save();
    canvas.clipRect(Offset.zero & size);

    final halfDx = strokeWidth * math.sqrt1_2;
    final path = Path();
    for (double d = -h; d < w + halfDx; d += spacing) {
      path.moveTo(d - halfDx, h);
      path.lineTo(d + halfDx, h);
      path.lineTo(d + h + halfDx, 0);
      path.lineTo(d + h - halfDx, 0);
      path.close();
    }

    canvas.drawPath(
      path,
      Paint()
        ..color = lineColor
        ..style = PaintingStyle.fill
        ..isAntiAlias = true,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant SolidPrepHatchPainter oldDelegate) =>
      oldDelegate.lineColor != lineColor ||
      oldDelegate.spacing != spacing ||
      oldDelegate.strokeWidth != strokeWidth;
}

/// 柔和模式「开始前行程 / 准备」帽左侧圆角竖虚线条画笔（对应桌面端 `paint_prep_dashed_bar`）。
class PrepDashedBarPainter extends CustomPainter {
  final Color color;
  final double barWidth;
  final double dashLen;
  final double gapLen;

  const PrepDashedBarPainter({
    required this.color,
    this.barWidth = 3.0,
    this.dashLen = 4.5,
    this.gapLen = 3.2,
  });

  @override
  void paint(Canvas canvas, Size size) {
    const double y0 = 2.5;
    final double y1 = size.height - 2.0;
    if (y1 <= y0 || barWidth <= 0.0 || dashLen <= 0.0) return;

    final segW = math.min(barWidth, size.width);
    if (segW <= 0.0) return;

    final radius = Radius.circular(segW * 0.5);
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.fill
      ..isAntiAlias = true;

    double y = y0;
    while (y < y1) {
      final segH = math.min(y1 - y, dashLen);
      if (segH >= 1.5) {
        canvas.drawRRect(
          RRect.fromRectAndRadius(Rect.fromLTWH(0, y, segW, segH), radius),
          paint,
        );
      }
      y += dashLen + gapLen;
    }
  }

  @override
  bool shouldRepaint(covariant PrepDashedBarPainter oldDelegate) =>
      oldDelegate.color != color ||
      oldDelegate.barWidth != barWidth ||
      oldDelegate.dashLen != dashLen ||
      oldDelegate.gapLen != gapLen;
}

/// 估算标题在指定宽度与字号下的折行数（连续 ASCII 单词整体换行，CJK 逐字折行，与桌面端 1:1 一致）。
int estimateWrappedLines(String title, double availWidth, double fontSize) {
  final availW = math.max(availWidth, 1.0);
  final scale = math.max(fontSize / 12.0, 0.1);

  double charW(int rune) {
    if (rune == 0x20) return 3.8 * scale;
    if (rune < 0x80) return 7.2 * scale;
    return 12.4 * scale;
  }

  final runes = title.runes.toList(growable: false);
  var lines = 1;
  var lineW = 0.0;
  var i = 0;

  while (i < runes.length) {
    final r = runes[i];
    if (r == 0x0A) {
      lines++;
      lineW = 0.0;
      i++;
      continue;
    }
    if (r == 0x20) {
      lineW += charW(0x20);
      i++;
      continue;
    }
    if (r < 0x80) {
      var wordW = charW(r);
      i++;
      while (i < runes.length) {
        final nr = runes[i];
        if (nr < 0x80 && nr != 0x20 && nr != 0x0A) {
          wordW += charW(nr);
          i++;
        } else {
          break;
        }
      }
      if (lineW > 0.0 && lineW + wordW > availW) {
        lines++;
        lineW = 0.0;
      }
      if (wordW > availW) {
        final extra = math.max((wordW / availW).ceil() - 1, 0);
        lines += extra;
        lineW = wordW - extra * availW;
      } else {
        lineW += wordW;
      }
    } else {
      final cw = charW(r);
      if (lineW > 0.0 && lineW + cw > availW) {
        lines++;
        lineW = cw;
      } else {
        lineW += cw;
      }
      i++;
    }
  }
  return lines;
}

/// 自适应卡片标题字号、最大行数与内联时刻显隐（忠实移植桌面端 `grid.rs::fit_card_title_layout`）：
/// - 矮卡（`< 36px`）先尝试默认单行无回归；溢出时先回收柔和卡内联时刻并微缩单行；
///   仍溢出则在紧致内边距下缩字号多行填充，底线不低于 `8.5px`。
/// - 常规卡（`>= 36px`）按可用高度温润缩小至 `9.0px` 止步，避免底边裁切。
({double fontSize, int maxLines, bool showInlineTime}) fitCardTitleLayout({
  required String title,
  required double availWidth,
  required double availHeight,
  required bool isSolid,
  double defaultFontSize = 12.0,
  bool hasInlineTime = false,
}) {
  if (availHeight < 36.0) {
    final baseFont = isSolid
        ? defaultFontSize
        : math.min(defaultFontSize, 11.5);
    const inlineTimeReserve = 39.0;

    final defaultAvailW = (hasInlineTime && !isSolid)
        ? math.max(availWidth - inlineTimeReserve, 8.0)
        : math.max(availWidth, 8.0);
    if (estimateWrappedLines(title, defaultAvailW, baseFont) <= 1) {
      return (
        fontSize: baseFont,
        maxLines: 1,
        showInlineTime: hasInlineTime,
      );
    }

    for (final fs in const [12.0, 11.5, 11.0, 10.5, 10.0]) {
      if (fs > baseFont) continue;
      final extraW = fs <= 10.5 ? 4.0 : 0.0;
      if (estimateWrappedLines(title, math.max(availWidth + extraW, 8.0), fs) <=
          1) {
        return (
          fontSize: fs,
          maxLines: 1,
          showInlineTime: isSolid ? hasInlineTime : false,
        );
      }
    }

    final tightPy = availHeight >= 24.5 ? 1.5 : 1.0;
    final innerH = math.max(availHeight - tightPy * 2.0, 12.0);
    final tightW = math.max(availWidth + 5.0, 10.0);
    for (final fs in const [11.0, 10.5, 10.0, 9.5, 9.0, 8.5]) {
      final lh = math.max(fs * 1.12, 9.6);
      final maxLines = (innerH / lh).floor();
      if (maxLines >= 2 && estimateWrappedLines(title, tightW, fs) <= maxLines) {
        return (fontSize: fs, maxLines: maxLines, showInlineTime: false);
      }
    }

    final fallbackLines = math.max((innerH / 9.6).floor(), 1);
    return (fontSize: 8.5, maxLines: fallbackLines, showInlineTime: false);
  }

  final availTitleH = isSolid
      ? math.max(availHeight - 11.0, 15.5)
      : math.max(availHeight - 23.0, 15.5);
  final defaultLh = defaultFontSize * (15.5 / 12.0);
  if (estimateWrappedLines(title, math.max(availWidth, 8.0), defaultFontSize) *
          defaultLh <=
      availTitleH) {
    final maxLines = math.max((availTitleH / defaultLh).floor(), 1);
    return (
      fontSize: defaultFontSize,
      maxLines: maxLines,
      showInlineTime: hasInlineTime,
    );
  }

  final tightAvailH = availTitleH + 4.0;
  final tightW = math.max(availWidth + 4.0, 10.0);
  for (final fs in const [11.0, 10.5, 10.0, 9.5, 9.0]) {
    if (fs > defaultFontSize) continue;
    final lh = fs * 1.20;
    if (estimateWrappedLines(title, tightW, fs) * lh <= tightAvailH) {
      final maxLines = math.max((tightAvailH / lh).floor(), 1);
      return (
        fontSize: fs,
        maxLines: maxLines,
        showInlineTime: hasInlineTime,
      );
    }
  }

  final floorLines = math.max((tightAvailH / 10.8).floor(), 1);
  return (
    fontSize: 9.0,
    maxLines: floorLines,
    showInlineTime: hasInlineTime,
  );
}

/// 按卡片有效宽度自适应格式化底部时间文案，避免窄列出现 `12:3…` 截断。
String formatBottomTimeAdaptive({
  required int startMin,
  required int endMin,
  required double availWidth,
}) {
  final s = formatMinutes(startMin);
  final e = formatMinutes(endMin);
  if (availWidth >= 88.0) return '$s – $e';
  if (availWidth >= 66.0) return '$s–$e';
  return s;
}

/// 精确校验卡片右下角浮动拉伸时长胶囊是否存在零遮挡留白空间（对应 `DESIGN.md §2.1`）。
bool resizeDurPillFits({
  required String title,
  required double cardWidth,
  required double cardHeight,
  required double pillWidth,
  required double fontSize,
  bool isSolid = false,
  bool timeAtBottom = false,
  double verticalGap = 4.0,
  double? textAvailWidth,
}) {
  if (cardWidth < pillWidth + 18.0) return false;
  final textAvailW = math.max(
    textAvailWidth ?? (cardWidth - (isSolid ? 15.0 : 18.0)),
    12.0,
  );
  final lines = estimateWrappedLines(title, textAvailW, fontSize);
  final lineH = math.max(fontSize * 1.29, 13.0);
  final topOffset = (isSolid || timeAtBottom) ? 5.5 : 20.0;
  final contentBottom = topOffset + lines * lineH;
  return cardHeight >= contentBottom + 21.5 + verticalGap;
}

/// 斜纹日程卡底色（半透明清透底，叠加 45° 斜纹后依然保持干净层次）。
Color stripedCardBg({
  required CardColors cc,
  required bool isSolid,
  required bool dark,
}) {
  final alpha = isSolid ? (dark ? 0.26 : 0.22) : (dark ? 0.36 : 0.42);
  return cc.bg.withValues(alpha: alpha);
}

/// 斜纹日程卡标题文字色（Solid+斜纹下使用 `classicCc.title`，确保在半透淡底上维持高对比度）。
Color stripedCardTitleColor({
  required CardColors classicCc,
  required CardColors cc,
  required bool isSolid,
}) => isSolid ? classicCc.title : cc.title;

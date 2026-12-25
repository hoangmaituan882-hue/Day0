import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';

/// 移动端液态时间胶囊单帧渲染参数（与桌面端 `liquid_pill.rs` 同源物理）。
@immutable
class LiquidPillFrame {
  final double cx;
  final double cy;
  final double width;
  final double height;
  final double labelAlpha;
  final double bodyAlpha;
  final double gutterPresence;
  final Offset? bridgeAnchor;
  final int minutes;
  final CalendarColor color;
  final bool isSolid;
  final double? cardTop;
  final double? cardBot;
  final bool isTranslucentEdge;

  const LiquidPillFrame({
    required this.cx,
    required this.cy,
    required this.width,
    required this.height,
    required this.labelAlpha,
    required this.bodyAlpha,
    required this.gutterPresence,
    required this.bridgeAnchor,
    required this.minutes,
    required this.color,
    this.isSolid = false,
    this.cardTop,
    this.cardBot,
    this.isTranslucentEdge = false,
  });
}

/// 解析法绘制「胶囊 ↔ 卡片角」凹弧液态拉丝桥 + 浮雕时间胶囊 + 顶部高光 + 投影。
class LiquidTimePillPainter extends CustomPainter {
  final LiquidPillFrame? frame;
  final Color pillBg;
  final Color pillFg;
  final Color specular;
  final bool dark;

  static const double bridgeBreakGap = 38.0;

  const LiquidTimePillPainter({
    required this.frame,
    required this.pillBg,
    required this.pillFg,
    required this.specular,
    required this.dark,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final f = frame;
    if (f == null || f.bodyAlpha <= 0.01) return;

    final rect = Rect.fromCenter(
      center: Offset(f.cx, f.cy),
      width: f.width,
      height: f.height,
    );
    final radius = Radius.circular(f.height * 0.5);
    final rrect = RRect.fromRectAndRadius(rect, radius);
    final a = f.bodyAlpha;

    // 1. 柔和双层物理投影
    final shBase = dark ? 0.36 : 0.17;
    canvas.drawRRect(
      rrect.shift(const Offset(0, 3.5)).inflate(0.8),
      Paint()
        ..color = Colors.black.withValues(alpha: shBase * 0.45 * a)
        ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 4.5),
    );
    canvas.drawRRect(
      rrect.shift(const Offset(0, 1.5)),
      Paint()
        ..color = Colors.black.withValues(alpha: shBase * 0.65 * a)
        ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 2.0),
    );

    // 2. 近距离凹弧形液态粘连桥（距离超阈值自动拉断为独立水滴）
    final anchor = f.bridgeAnchor;
    if (anchor != null) {
      _paintMetaballBridge(
        canvas,
        pillCx: f.cx,
        pillCy: f.cy,
        pillW: f.width,
        pillH: f.height,
        anchor: anchor,
        color: pillBg.withValues(alpha: a),
        isSolid: f.isSolid,
        cardTop: f.cardTop,
        cardBot: f.cardBot,
        isTranslucentEdge: f.isTranslucentEdge,
      );
    }

    // 3. 胶囊主体
    canvas.drawRRect(rrect, Paint()..color = pillBg.withValues(alpha: a));

    // 4. 顶部 1px 微亮内高光（还原视频顶光打亮的雕塑质感）
    if (f.width > 16.0) {
      final sheenRect = RRect.fromRectAndRadius(
        Rect.fromLTWH(rect.left + 3.0, rect.top + 1.0, f.width - 6.0, 1.5),
        const Radius.circular(1.0),
      );
      canvas.drawRRect(
        sheenRect,
        Paint()..color = specular.withValues(alpha: specular.a * a),
      );
    }

    // 5. 等宽时间标签（裁切在胶囊圆角内随膨胀自然显露，复刻 `z1_ooze_start`）
    if (f.labelAlpha > 0.02) {
      final tp = TextPainter(
        text: TextSpan(
          text: formatMinutes(f.minutes),
          style: TextStyle(
            fontSize: 10.0,
            fontWeight: FontWeight.w700,
            color: pillFg.withValues(alpha: f.labelAlpha * a),
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        textDirection: TextDirection.ltr,
      )..layout();
      canvas.save();
      canvas.clipRRect(rrect);
      tp.paint(
        canvas,
        Offset(f.cx - tp.width * 0.5, f.cy - tp.height * 0.5),
      );
      canvas.restore();
    }
  }

  void _paintMetaballBridge(
    Canvas canvas, {
    required double pillCx,
    required double pillCy,
    required double pillW,
    required double pillH,
    required Offset anchor,
    required Color color,
    required bool isSolid,
    double? cardTop,
    double? cardBot,
    required bool isTranslucentEdge,
  }) {
    final pr = pillH * 0.5;
    final pRight = pillCx + pillW * 0.5 - 3.0;
    final cardLeft = anchor.dx;
    final cLeft = isTranslucentEdge
        ? cardLeft
        : (isSolid ? cardLeft : cardLeft + 3.0);
    // 半透边缘（斜纹卡/色块准备帽）止于 cardLeft；Classic 止于 3px 竖条中线（cardLeft + 4.5）；不透明色块探入 2.5px
    final wallX = isTranslucentEdge
        ? cardLeft
        : (isSolid ? cardLeft + 2.5 : cLeft + 1.5);
    final gap = cLeft - pRight;
    if (wallX <= pRight - 2.5 || gap >= bridgeBreakGap + 6.0) return;

    final k = (1.0 - (math.max(0.0, gap) / bridgeBreakGap)).clamp(0.0, 1.0);
    final k2 = k * k;

    final dyDir = (anchor.dy - pillCy).sign;
    final pAttachY = pillCy + dyDir * (pr * 0.18);
    final pHalfH = pr * (0.30 + 0.40 * k);
    final cHalfH = 2.8 + 6.2 * k;

    var topY = anchor.dy - cHalfH;
    var botY = anchor.dy + cHalfH;
    final minY = cardTop != null ? cardTop + 1.5 : null;
    final maxY = cardBot != null ? cardBot - 1.5 : null;
    if (minY != null && maxY != null && minY <= maxY) {
      topY = topY.clamp(minY, maxY);
      botY = botY.clamp(minY, maxY);
    } else if (minY != null && maxY != null) {
      final mid = (cardTop! + cardBot!) * 0.5;
      topY = mid;
      botY = mid;
    } else {
      if (minY != null) {
        topY = math.max(topY, minY);
        botY = math.max(botY, minY);
      }
      if (maxY != null) {
        topY = math.min(topY, maxY);
        botY = math.min(botY, maxY);
      }
    }

    final midX = (pRight + wallX) * 0.50;
    final midY = (pAttachY + (topY + botY) * 0.5) * 0.5;
    final waist = 1.0 + 3.2 * k2;

    final path = Path()
      ..moveTo(pRight - 2.5, pAttachY - pHalfH)
      ..quadraticBezierTo(midX, midY - waist, wallX, topY)
      ..lineTo(wallX, botY)
      ..quadraticBezierTo(midX, midY + waist, pRight - 2.5, pAttachY + pHalfH)
      ..close();

    canvas.drawPath(path, Paint()..color = color);
  }

  @override
  bool shouldRepaint(covariant LiquidTimePillPainter old) =>
      old.frame != frame ||
      old.pillBg != pillBg ||
      old.pillFg != pillFg ||
      old.dark != dark;
}

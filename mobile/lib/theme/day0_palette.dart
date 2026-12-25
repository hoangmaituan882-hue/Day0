import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';

export 'day0_icons.dart' show inferEventIcon;

/// 与桌面端 `crates/day0-app/src/palette.rs` 逐色 1:1 校准的三套 10 色明/暗双主题色板
/// （Day0 柔和粉彩 / Apple HIG / Microsoft Fluent 2 × Classic 柔和 / Solid 色块）。
@immutable
class Day0Palette {
  final bool dark;
  final Day0ColorScheme scheme;
  final Color bgWindow;
  final Color bgChrome;
  final Color bgSidebar;
  final Color bgElevated;
  final Color bgPill;
  final Color bgPillActive;
  final Color bgHover;
  final Color border;
  final Color gridLine;
  final Color textPrimary;
  final Color textSecondary;
  final Color textMuted;
  final Color todayBadgeBg;
  final Color todayBadgeFg;
  final Color nowRed;
  final Color accent;

  const Day0Palette({
    required this.dark,
    this.scheme = Day0ColorScheme.day0,
    required this.bgWindow,
    required this.bgChrome,
    required this.bgSidebar,
    required this.bgElevated,
    required this.bgPill,
    required this.bgPillActive,
    required this.bgHover,
    required this.border,
    required this.gridLine,
    required this.textPrimary,
    required this.textSecondary,
    required this.textMuted,
    required this.todayBadgeBg,
    required this.todayBadgeFg,
    required this.nowRed,
    required this.accent,
  });

  factory Day0Palette.forTheme(bool dark, Day0ColorScheme scheme) {
    if (dark) {
      return Day0Palette(
        dark: true,
        scheme: scheme,
        bgWindow: const Color(0xFF16171A),
        bgChrome: const Color(0xFF1C1D21),
        bgSidebar: const Color(0xFF1A1B1F),
        bgElevated: const Color(0xFF23252B),
        bgPill: const Color(0xFF262830),
        bgPillActive: const Color(0xFF323540),
        bgHover: const Color(0xFF2A2C34),
        border: const Color(0xFF2D3039),
        gridLine: const Color(0xFF24262E),
        textPrimary: const Color(0xFFF2F4F8),
        textSecondary: const Color(0xFFA3A9B8),
        textMuted: const Color(0xFF6C7282),
        todayBadgeBg: const Color(0xFFF97316),
        todayBadgeFg: const Color(0xFFFFFFFF),
        nowRed: const Color(0xFFF43F5E),
        accent: const Color(0xFF3B82F6),
      );
    }
    return Day0Palette(
      dark: false,
      scheme: scheme,
      bgWindow: const Color(0xFFFFFFFF),
      bgChrome: const Color(0xFFFAFAFA),
      bgSidebar: const Color(0xFFF7F7F9),
      bgElevated: const Color(0xFFFFFFFF),
      bgPill: const Color(0xFFF1F2F5),
      bgPillActive: const Color(0xFFFFFFFF),
      bgHover: const Color(0xFFF3F4F7),
      border: const Color(0xFFE7E9EE),
      gridLine: const Color(0xFFEEEFF3),
      textPrimary: const Color(0xFF1C1E24),
      textSecondary: const Color(0xFF636875),
      textMuted: const Color(0xFF9CA3AF),
      todayBadgeBg: const Color(0xFFF26B1D),
      todayBadgeFg: const Color(0xFFFFFFFF),
      nowRed: const Color(0xFFEA3C48),
      accent: const Color(0xFF2563EB),
    );
  }

  factory Day0Palette.forMode(bool dark) =>
      Day0Palette.forTheme(dark, Day0ColorScheme.day0);

  Day0Palette withScheme(Day0ColorScheme target) =>
      Day0Palette.forTheme(dark, target);

  CardColors card(CalendarColor color) => switch (scheme) {
    Day0ColorScheme.day0 => _cardDay0Classic(color, dark),
    Day0ColorScheme.apple => _cardAppleClassic(color, dark),
    Day0ColorScheme.microsoft => _cardMicrosoftClassic(color, dark),
  };

  CardColors cardSolid(CalendarColor color) => switch (scheme) {
    Day0ColorScheme.day0 => _cardDay0Solid(color, dark),
    Day0ColorScheme.apple => _cardAppleSolid(color, dark),
    Day0ColorScheme.microsoft => _cardMicrosoftSolid(color, dark),
  };

  CardColors cardStyled(
    CalendarColor color,
    CardStyle style, {
    bool solidAccent = false,
  }) => style.isSolidFor(solidAccent) ? cardSolid(color) : card(color);

  /// 方案 A：液态时间胶囊配色（与桌面端 `palette.rs::liquid_pill_colors` 1:1 同步）。
  ({Color bg, Color fg, Color specular}) liquidPillColors(
    CalendarColor color,
    CardStyle style, {
    bool solidAccent = false,
  }) {
    final resolved = style.resolveFor(solidAccent);
    final cc = cardStyled(color, resolved);
    if (resolved == CardStyle.solid) {
      return (
        bg: cc.bg,
        fg: cc.title,
        specular: Colors.white.withValues(alpha: dark ? 0.22 : 0.32),
      );
    }
    final bg = (!dark && color == CalendarColor.slate)
        ? const Color(0xFF4B5563)
        : cc.bar;
    final fg =
        (color == CalendarColor.sun ||
            (dark &&
                (color == CalendarColor.amber ||
                    color == CalendarColor.sky ||
                    color == CalendarColor.slate)))
        ? const Color(0xFF111318)
        : Colors.white;
    return (
      bg: bg,
      fg: fg,
      specular: Colors.white.withValues(alpha: dark ? 0.20 : 0.28),
    );
  }

  /// 月视图单日反转态单元格专属高质感表面与对比色板（对齐 `month.rs::toggled_cell_surface`）。
  ({
    Color cellBg,
    Color weekendBg,
    Color textPrimary,
    Color textSecondary,
    Color border,
    Day0Palette cardPalette,
  })
  toggledCellSurface() {
    final targetDark = !dark;
    final alt = Day0Palette.forTheme(targetDark, scheme);
    return (
      cellBg: targetDark ? const Color(0xFF1B1D24) : const Color(0xFFFAFBFC),
      weekendBg: targetDark
          ? const Color(0xFF22252E)
          : const Color(0xFFF2F4F8),
      textPrimary: alt.textPrimary,
      textSecondary: alt.textSecondary,
      border: alt.border,
      cardPalette: alt,
    );
  }

  /// 设置页配色方案选择器 5 枚代表色点（Coral / Amber / Mint / Sky / Lavender）。
  List<Color> schemePreviewDots(Day0ColorScheme target) {
    final p = Day0Palette.forTheme(dark, target);
    return [
      p.card(CalendarColor.coral).bar,
      p.card(CalendarColor.amber).bar,
      p.card(CalendarColor.mint).bar,
      p.card(CalendarColor.sky).bar,
      p.card(CalendarColor.lavender).bar,
    ];
  }

  (Color fill, Color fg) candidateColors(CandidateTier tier) {
    if (dark) {
      return switch (tier) {
        CandidateTier.perfect => (
          const Color(0xFF1EA861),
          const Color(0xFFECFDF5),
        ),
        CandidateTier.good => (
          const Color(0xFFCF9325),
          const Color(0xFFFFFBEB),
        ),
        CandidateTier.fallback => (
          const Color(0xFFC6655C),
          const Color(0xFFFFF1F2),
        ),
      };
    }
    return switch (tier) {
      CandidateTier.perfect => (
        const Color(0xFF38D27E),
        const Color(0xFF0B3B23),
      ),
      CandidateTier.good => (const Color(0xFFFBD167), const Color(0xFF4A2D05)),
      CandidateTier.fallback => (
        const Color(0xFFFAC0B8),
        const Color(0xFF5B1D17),
      ),
    };
  }

  // ───────────────────────── 1. Day0 柔和粉彩方案（10 色） ─────────────────────────

  static CardColors _cardDay0Classic(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFF3F2124),
          bgHover: Color(0xFF4D282C),
          bar: Color(0xFFFB7185),
          title: Color(0xFFFFE0E4),
          meta: Color(0xFFF2A1AD),
          border: Color(0xFF5B3035),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFF3D2C14),
          bgHover: Color(0xFF4A3619),
          bar: Color(0xFFF59E0B),
          title: Color(0xFFFEE6BC),
          meta: Color(0xFFEAB86A),
          border: Color(0xFF573F1D),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFF3A3314),
          bgHover: Color(0xFF473F18),
          bar: Color(0xFFFACC15),
          title: Color(0xFFFEF3C7),
          meta: Color(0xFFEAD16F),
          border: Color(0xFF574C1D),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF16382B),
          bgHover: Color(0xFF1C4536),
          bar: Color(0xFF22C58B),
          title: Color(0xFFCDF8E5),
          meta: Color(0xFF7ADBB6),
          border: Color(0xFF215240),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF133638),
          bgHover: Color(0xFF184346),
          bar: Color(0xFF2DD4BF),
          title: Color(0xFFCFFAFE),
          meta: Color(0xFF72DBD1),
          border: Color(0xFF1D5256),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF162F42),
          bgHover: Color(0xFF1C3B52),
          bar: Color(0xFF38BDF8),
          title: Color(0xFFD7F1FE),
          meta: Color(0xFF7CC8EB),
          border: Color(0xFF204763),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF252748),
          bgHover: Color(0xFF2E3159),
          bar: Color(0xFF818CF8),
          title: Color(0xFFE0E2FF),
          meta: Color(0xFFA5ABEF),
          border: Color(0xFF373A69),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFF3F1F33),
          bgHover: Color(0xFF4D263E),
          bar: Color(0xFFF472B6),
          title: Color(0xFFFCE7F3),
          meta: Color(0xFFF2A0CA),
          border: Color(0xFF5D2E4B),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFF36291E),
          bgHover: Color(0xFF433325),
          bar: Color(0xFFC09266),
          title: Color(0xFFF3E4D6),
          meta: Color(0xFFD4B08E),
          border: Color(0xFF523E2D),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF2A2D36),
          bgHover: Color(0xFF333742),
          bar: Color(0xFF94A3B8),
          title: Color(0xFFD8DDE8),
          meta: Color(0xFF98A1B3),
          border: Color(0xFF3A3E4A),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFFCBC8),
        bgHover: Color(0xFFFDB9B5),
        bar: Color(0xFFE85952),
        title: Color(0xFF661D1A),
        meta: Color(0xFF8A322E),
        border: Color(0xFFF7B8B4),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFFAD59B),
        bgHover: Color(0xFFF7C982),
        bar: Color(0xFFE59217),
        title: Color(0xFF5A3608),
        meta: Color(0xFF7D4E14),
        border: Color(0xFFF2C580),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFFBEB9C),
        bgHover: Color(0xFFF8E27C),
        bar: Color(0xFFD9A306),
        title: Color(0xFF543C04),
        meta: Color(0xFF78580E),
        border: Color(0xFFF0DA75),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF99E7C3),
        bgHover: Color(0xFF88E1B8),
        bar: Color(0xFF18A96B),
        title: Color(0xFF114932),
        meta: Color(0xFF1C6647),
        border: Color(0xFF84DBB3),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFFA6E5E0),
        bgHover: Color(0xFF91DDD7),
        bar: Color(0xFF0D9488),
        title: Color(0xFF0E4744),
        meta: Color(0xFF176460),
        border: Color(0xFF8AD8D2),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFFBBE4FB),
        bgHover: Color(0xFFA7DBF8),
        bar: Color(0xFF1E94D9),
        title: Color(0xFF113D59),
        meta: Color(0xFF235B7E),
        border: Color(0xFFA7D7F4),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFFC8CAFF),
        bgHover: Color(0xFFBABCFD),
        bar: Color(0xFF6D72E8),
        title: Color(0xFF252866),
        meta: Color(0xFF41458C),
        border: Color(0xFFB8BAF7),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFFBCFE8),
        bgHover: Color(0xFFF9B8DC),
        bar: Color(0xFFDB2777),
        title: Color(0xFF69143D),
        meta: Color(0xFF8E2457),
        border: Color(0xFFF4B6D9),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFFE7D2BC),
        bgHover: Color(0xFFDEC2A4),
        bar: Color(0xFF9A6B42),
        title: Color(0xFF4A2F18),
        meta: Color(0xFF6E4A2B),
        border: Color(0xFFD9BE9F),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFFE3E5EB),
        bgHover: Color(0xFFD7DAE3),
        bar: Color(0xFF9CA3AF),
        title: Color(0xFF3A3F4B),
        meta: Color(0xFF687082),
        border: Color(0xFFD5D8E1),
      ),
    };
  }

  static CardColors _cardDay0Solid(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFFE3736E),
          bgHover: Color(0xFFEE817C),
          bar: Color(0xFFE3736E),
          title: Color(0xFF2E0908),
          meta: Color(0xFF4D1412),
          border: Color(0xFFFFA19C),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFFDDA132),
          bgHover: Color(0xFFE8AD3D),
          bar: Color(0xFFDDA132),
          title: Color(0xFF261602),
          meta: Color(0xFF452905),
          border: Color(0xFFF6C564),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFFE4C236),
          bgHover: Color(0xFFEFCD42),
          bar: Color(0xFFE4C236),
          title: Color(0xFF261D02),
          meta: Color(0xFF473706),
          border: Color(0xFFFAE072),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF20A486),
          bgHover: Color(0xFF26B595),
          bar: Color(0xFF20A486),
          title: Color(0xFF041C16),
          meta: Color(0xFF093329),
          border: Color(0xFF3BD4B1),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF24A5AD),
          bgHover: Color(0xFF2CB5BE),
          bar: Color(0xFF24A5AD),
          title: Color(0xFF041E21),
          meta: Color(0xFF09363B),
          border: Color(0xFF52D4DC),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF41AEE0),
          bgHover: Color(0xFF4FBAEC),
          bar: Color(0xFF41AEE0),
          title: Color(0xFF041E2B),
          meta: Color(0xFF0B354A),
          border: Color(0xFF7AD0F7),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF868AEF),
          bgHover: Color(0xFF969AF7),
          bar: Color(0xFF868AEF),
          title: Color(0xFF0D0E30),
          meta: Color(0xFF1E2157),
          border: Color(0xFFB2B5FF),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFFDF6DA4),
          bgHover: Color(0xFFEB7BB1),
          bar: Color(0xFFDF6DA4),
          title: Color(0xFF2E081A),
          meta: Color(0xFF521432),
          border: Color(0xFFF9A4CD),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFFB3885E),
          bgHover: Color(0xFFC0956B),
          bar: Color(0xFFB3885E),
          title: Color(0xFF211408),
          meta: Color(0xFF3D2612),
          border: Color(0xFFD7B18C),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF8991A3),
          bgHover: Color(0xFF98A0B2),
          bar: Color(0xFF8991A3),
          title: Color(0xFF10131A),
          meta: Color(0xFF232836),
          border: Color(0xFFB2BACB),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFA817B),
        bgHover: Color(0xFFEE706A),
        bar: Color(0xFFFA817B),
        title: Color(0xFF3B0E0C),
        meta: Color(0xFF5E1B18),
        border: Color(0xFFC44640),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFF5B73B),
        bgHover: Color(0xFFE8A82A),
        bar: Color(0xFFF5B73B),
        title: Color(0xFF331F04),
        meta: Color(0xFF57370A),
        border: Color(0xFFB37B0E),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFF6D544),
        bgHover: Color(0xFFE9C732),
        bar: Color(0xFFF6D544),
        title: Color(0xFF362802),
        meta: Color(0xFF5C4608),
        border: Color(0xFFB5950C),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF19B896),
        bgHover: Color(0xFF14A687),
        bar: Color(0xFF19B896),
        title: Color(0xFF052920),
        meta: Color(0xFF0B4235),
        border: Color(0xFF0F7A63),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFF28B8C2),
        bgHover: Color(0xFF1DA8B2),
        bar: Color(0xFF28B8C2),
        title: Color(0xFF04292C),
        meta: Color(0xFF0A4449),
        border: Color(0xFF127A82),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFF49C1F6),
        bgHover: Color(0xFF35B3EB),
        bar: Color(0xFF49C1F6),
        title: Color(0xFF062A3D),
        meta: Color(0xFF0E4460),
        border: Color(0xFF1884B5),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFF989CFF),
        bgHover: Color(0xFF878BF7),
        bar: Color(0xFF989CFF),
        title: Color(0xFF121442),
        meta: Color(0xFF25296B),
        border: Color(0xFF5559C4),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFF47DB7),
        bgHover: Color(0xFFE76AA7),
        bar: Color(0xFFF47DB7),
        title: Color(0xFF3D0923),
        meta: Color(0xFF63163C),
        border: Color(0xFFB83876),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFFC2986D),
        bgHover: Color(0xFFB4885C),
        bar: Color(0xFFC2986D),
        title: Color(0xFF291808),
        meta: Color(0xFF472C12),
        border: Color(0xFF876038),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFFC5CBD6),
        bgHover: Color(0xFFB5BCC9),
        bar: Color(0xFFC5CBD6),
        title: Color(0xFF191D26),
        meta: Color(0xFF3A4252),
        border: Color(0xFF8B93A3),
      ),
    };
  }

  // ───────────────────────── 2. Apple Calendar HIG 系统色方案（macOS / iOS） ─────────────────────────

  static CardColors _cardAppleClassic(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFF3F1B1A),
          bgHover: Color(0xFF4E2120),
          bar: Color(0xFFFF453A),
          title: Color(0xFFFFD2CF),
          meta: Color(0xFFFF8E87),
          border: Color(0xFF632927),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFF3E2A12),
          bgHover: Color(0xFF4D3416),
          bar: Color(0xFFFF9F0A),
          title: Color(0xFFFFE5BD),
          meta: Color(0xFFFFBD59),
          border: Color(0xFF61421B),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFF3C3412),
          bgHover: Color(0xFF4A4016),
          bar: Color(0xFFFFD60A),
          title: Color(0xFFFFF4BD),
          meta: Color(0xFFFFE059),
          border: Color(0xFF5E511B),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF163620),
          bgHover: Color(0xFF1C4429),
          bar: Color(0xFF30D158),
          title: Color(0xFFC8F7D4),
          meta: Color(0xFF7BE495),
          border: Color(0xFF225432),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF14333A),
          bgHover: Color(0xFF194049),
          bar: Color(0xFF40C8E0),
          title: Color(0xFFCAF2FA),
          meta: Color(0xFF7DDCED),
          border: Color(0xFF1F505C),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF122A45),
          bgHover: Color(0xFF173557),
          bar: Color(0xFF0A84FF),
          title: Color(0xFFCCE4FF),
          meta: Color(0xFF70B5FF),
          border: Color(0xFF1B426D),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF301D3E),
          bgHover: Color(0xFF3C244E),
          bar: Color(0xFFBF5AF2),
          title: Color(0xFFEDD6FC),
          meta: Color(0xFFD796F8),
          border: Color(0xFF4C2D63),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFF401824),
          bgHover: Color(0xFF501E2D),
          bar: Color(0xFFFF375F),
          title: Color(0xFFFFCDD8),
          meta: Color(0xFFFF809A),
          border: Color(0xFF662538),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFF332B22),
          bgHover: Color(0xFF40362B),
          bar: Color(0xFFAC8E68),
          title: Color(0xFFEDE4D8),
          meta: Color(0xFFCAB497),
          border: Color(0xFF4F4335),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF2C2C2E),
          bgHover: Color(0xFF38383A),
          bar: Color(0xFF98989D),
          title: Color(0xFFE5E5EA),
          meta: Color(0xFFB0B0B5),
          border: Color(0xFF48484A),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFFDAD8),
        bgHover: Color(0xFFFFC9C6),
        bar: Color(0xFFFF3B30),
        title: Color(0xFF7A120D),
        meta: Color(0xFFA6211B),
        border: Color(0xFFFFBDB9),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFFFE7C7),
        bgHover: Color(0xFFFFDBB0),
        bar: Color(0xFFFF9500),
        title: Color(0xFF754100),
        meta: Color(0xFF9C5900),
        border: Color(0xFFFFD094),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFFFF4C2),
        bgHover: Color(0xFFFFEDA3),
        bar: Color(0xFFE0AE00),
        title: Color(0xFF634B00),
        meta: Color(0xFF8A6900),
        border: Color(0xFFF7E17C),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFFD4F4DC),
        bgHover: Color(0xFFC0EECC),
        bar: Color(0xFF34C759),
        title: Color(0xFF0F5421),
        meta: Color(0xFF1B7333),
        border: Color(0xFFAAE6BA),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFFD2EFF5),
        bgHover: Color(0xFFBDE7F0),
        bar: Color(0xFF30B0C7),
        title: Color(0xFF0C4C57),
        meta: Color(0xFF176978),
        border: Color(0xFFA8DCE8),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFFD4E8FF),
        bgHover: Color(0xFFBDDDFF),
        bar: Color(0xFF007AFF),
        title: Color(0xFF003775),
        meta: Color(0xFF0051AB),
        border: Color(0xFFA8D0FF),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFFEFDBFA),
        bgHover: Color(0xFFE4C6F7),
        bar: Color(0xFFAF52DE),
        title: Color(0xFF521870),
        meta: Color(0xFF732899),
        border: Color(0xFFDAB4F2),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFFFD6DE),
        bgHover: Color(0xFFFFC2CE),
        bar: Color(0xFFFF2D55),
        title: Color(0xFF7A0B22),
        meta: Color(0xFFA61634),
        border: Color(0xFFFFB0C0),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFFEBE2D6),
        bgHover: Color(0xFFE0D3C2),
        bar: Color(0xFFA2845E),
        title: Color(0xFF4D3A24),
        meta: Color(0xFF6E5538),
        border: Color(0xFFD4C3AE),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFFE5E5EA),
        bgHover: Color(0xFFD8D8DF),
        bar: Color(0xFF8E8E93),
        title: Color(0xFF3A3A3C),
        meta: Color(0xFF636366),
        border: Color(0xFFD1D1D6),
      ),
    };
  }

  static CardColors _cardAppleSolid(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFFFF453A),
          bgHover: Color(0xFFFF5B52),
          bar: Color(0xFFFF453A),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFFFE5E3),
          border: Color(0xFFFF7B73),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFFFF9F0A),
          bgHover: Color(0xFFFFAD2E),
          bar: Color(0xFFFF9F0A),
          title: Color(0xFF291700),
          meta: Color(0xFF4A2A00),
          border: Color(0xFFFFBE57),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFFFFD60A),
          bgHover: Color(0xFFFFDF3B),
          bar: Color(0xFFFFD60A),
          title: Color(0xFF292100),
          meta: Color(0xFF4C3D00),
          border: Color(0xFFFFE666),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF30D158),
          bgHover: Color(0xFF47DB6C),
          bar: Color(0xFF30D158),
          title: Color(0xFF04240C),
          meta: Color(0xFF0A4017),
          border: Color(0xFF6CE38A),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF40C8E0),
          bgHover: Color(0xFF57D2E8),
          bar: Color(0xFF40C8E0),
          title: Color(0xFF042329),
          meta: Color(0xFF093C45),
          border: Color(0xFF7ADCF0),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF0A84FF),
          bgHover: Color(0xFF2994FF),
          bar: Color(0xFF0A84FF),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFDBEEFF),
          border: Color(0xFF5CADFF),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFFBF5AF2),
          bgHover: Color(0xFFCA73F5),
          bar: Color(0xFFBF5AF2),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFF4E3FE),
          border: Color(0xFFD796F8),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFFFF375F),
          bgHover: Color(0xFFFF5274),
          bar: Color(0xFFFF375F),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFFFE0E7),
          border: Color(0xFFFF7893),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFFAC8E68),
          bgHover: Color(0xFFB89C78),
          bar: Color(0xFFAC8E68),
          title: Color(0xFF1F170D),
          meta: Color(0xFF3B2C1A),
          border: Color(0xFFCAB497),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF8E8E93),
          bgHover: Color(0xFF9D9DA2),
          bar: Color(0xFF8E8E93),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFE5E5EA),
          border: Color(0xFFB0B0B5),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFF3B30),
        bgHover: Color(0xFFE83127),
        bar: Color(0xFFFF3B30),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFFE5E3),
        border: Color(0xFFC9261D),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFFF9500),
        bgHover: Color(0xFFE88700),
        bar: Color(0xFFFF9500),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFFF1DB),
        border: Color(0xFFC77300),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFFFCC00),
        bgHover: Color(0xFFEBBC00),
        bar: Color(0xFFFFCC00),
        title: Color(0xFF332800),
        meta: Color(0xFF594700),
        border: Color(0xFFC29B00),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF34C759),
        bgHover: Color(0xFF2BB34D),
        bar: Color(0xFF34C759),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFE3FAEA),
        border: Color(0xFF21943E),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFF30B0C7),
        bgHover: Color(0xFF269DB3),
        bar: Color(0xFF30B0C7),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFE0F7FC),
        border: Color(0xFF1D8094),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFF007AFF),
        bgHover: Color(0xFF006BE0),
        bar: Color(0xFF007AFF),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFDBEEFF),
        border: Color(0xFF0057B8),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFFAF52DE),
        bgHover: Color(0xFF9C42C9),
        bar: Color(0xFFAF52DE),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFF4E3FE),
        border: Color(0xFF8231AB),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFFF2D55),
        bgHover: Color(0xFFE82047),
        bar: Color(0xFFFF2D55),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFFE0E7),
        border: Color(0xFFC21537),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFFA2845E),
        bgHover: Color(0xFF917450),
        bar: Color(0xFFA2845E),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFF2EBE1),
        border: Color(0xFF785E3E),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFF8E8E93),
        bgHover: Color(0xFF7C7C82),
        bar: Color(0xFF8E8E93),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFE5E5EA),
        border: Color(0xFF636366),
      ),
    };
  }

  // ───────────────────────── 3. Microsoft Outlook / Fluent 2 日历分类配色方案 ─────────────────────────

  static CardColors _cardMicrosoftClassic(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFF3F2023),
          bgHover: Color(0xFF4D272B),
          bar: Color(0xFFF1707B),
          title: Color(0xFFFCD9DC),
          meta: Color(0xFFF59CA3),
          border: Color(0xFF5E3035),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFF422616),
          bgHover: Color(0xFF522F1C),
          bar: Color(0xFFF98B48),
          title: Color(0xFFFFE0CC),
          meta: Color(0xFFFCB080),
          border: Color(0xFF633A22),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFF3D3213),
          bgHover: Color(0xFF4C3E18),
          bar: Color(0xFFFFD335),
          title: Color(0xFFFFF2C2),
          meta: Color(0xFFFFE070),
          border: Color(0xFF5E4D1E),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF193619),
          bgHover: Color(0xFF204520),
          bar: Color(0xFF54B054),
          title: Color(0xFFD2F2D2),
          meta: Color(0xFF86CF86),
          border: Color(0xFF295729),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF133531),
          bgHover: Color(0xFF18423D),
          bar: Color(0xFF23AD9E),
          title: Color(0xFFC8F2ED),
          meta: Color(0xFF6BD1C6),
          border: Color(0xFF1D524C),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF142C44),
          bgHover: Color(0xFF193754),
          bar: Color(0xFF3998F5),
          title: Color(0xFFD0E7FD),
          meta: Color(0xFF7CBBFA),
          border: Color(0xFF1F456B),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF331C38),
          bgHover: Color(0xFF402347),
          bar: Color(0xFFB151C3),
          title: Color(0xFFF0D6F5),
          meta: Color(0xFFCF8ADA),
          border: Color(0xFF502C59),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFF3F1B21),
          bgHover: Color(0xFF4E2229),
          bar: Color(0xFFE35564),
          title: Color(0xFFFBD6DA),
          meta: Color(0xFFED8B95),
          border: Color(0xFF612932),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFF36261A),
          bgHover: Color(0xFF443021),
          bar: Color(0xFFC68B59),
          title: Color(0xFFF2E0D0),
          meta: Color(0xFFD9AC86),
          border: Color(0xFF543C29),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF2B2B2A),
          bgHover: Color(0xFF363635),
          bar: Color(0xFF8A8886),
          title: Color(0xFFE1DFDD),
          meta: Color(0xFFA6A4A1),
          border: Color(0xFF424140),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFBE0D6),
        bgHover: Color(0xFFF7D0C2),
        bar: Color(0xFFD83B01),
        title: Color(0xFF691D00),
        meta: Color(0xFF942900),
        border: Color(0xFFF0BEAC),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFFDE4D4),
        bgHover: Color(0xFFFBD4BC),
        bar: Color(0xFFF7630C),
        title: Color(0xFF732C00),
        meta: Color(0xFF9E3E04),
        border: Color(0xFFF7C3A3),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFFFF2C2),
        bgHover: Color(0xFFFFE89E),
        bar: Color(0xFFC19C00),
        title: Color(0xFF594800),
        meta: Color(0xFF806700),
        border: Color(0xFFF5DC78),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFFD8EDD8),
        bgHover: Color(0xFFC4E3C4),
        bar: Color(0xFF107C10),
        title: Color(0xFF084008),
        meta: Color(0xFF0D5C0D),
        border: Color(0xFFB0D9B0),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFFD4EEEA),
        bgHover: Color(0xFFBEE6E0),
        bar: Color(0xFF008272),
        title: Color(0xFF00423A),
        meta: Color(0xFF005E53),
        border: Color(0xFFA7DBD3),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFFD6E9FA),
        bgHover: Color(0xFFC0DDF7),
        bar: Color(0xFF0078D4),
        title: Color(0xFF003B6B),
        meta: Color(0xFF005596),
        border: Color(0xFFAAD1F4),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFFEDDAF0),
        bgHover: Color(0xFFE1C4E6),
        bar: Color(0xFF881798),
        title: Color(0xFF450B4D),
        meta: Color(0xFF63116E),
        border: Color(0xFFD4AEDB),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFF7D6D9),
        bgHover: Color(0xFFF2C1C6),
        bar: Color(0xFFB10E1E),
        title: Color(0xFF5C070F),
        meta: Color(0xFF820A16),
        border: Color(0xFFEBACB2),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFFEDE1D6),
        bgHover: Color(0xFFE2D0C0),
        bar: Color(0xFF8E562E),
        title: Color(0xFF472A16),
        meta: Color(0xFF663E21),
        border: Color(0xFFD6BFA9),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFFE6E5E4),
        bgHover: Color(0xFFD8D6D4),
        bar: Color(0xFF605E5C),
        title: Color(0xFF323130),
        meta: Color(0xFF52504E),
        border: Color(0xFFCBC9C7),
      ),
    };
  }

  static CardColors _cardMicrosoftSolid(CalendarColor color, bool dark) {
    if (dark) {
      return switch (color) {
        CalendarColor.coral => const CardColors(
          bg: Color(0xFFD83B01),
          bgHover: Color(0xFFE8470C),
          bar: Color(0xFFD83B01),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFFFE6DC),
          border: Color(0xFFF26F40),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFFE66417),
          bgHover: Color(0xFFF57225),
          bar: Color(0xFFE66417),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFFFE9DB),
          border: Color(0xFFF9965C),
        ),
        CalendarColor.sun => const CardColors(
          bg: Color(0xFFF2BE18),
          bgHover: Color(0xFFFFCB29),
          bar: Color(0xFFF2BE18),
          title: Color(0xFF261D00),
          meta: Color(0xFF4A3900),
          border: Color(0xFFFFE070),
        ),
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF1F8C1F),
          bgHover: Color(0xFF289E28),
          bar: Color(0xFF1F8C1F),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFDDF7DD),
          border: Color(0xFF54B854),
        ),
        CalendarColor.teal => const CardColors(
          bg: Color(0xFF008A7A),
          bgHover: Color(0xFF059C8B),
          bar: Color(0xFF008A7A),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFD6F7F3),
          border: Color(0xFF38BDB0),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF0078D4),
          bgHover: Color(0xFF1888DE),
          bar: Color(0xFF0078D4),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFD9EEFF),
          border: Color(0xFF4EA6EB),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF9425A3),
          bgHover: Color(0xFFA632B5),
          bar: Color(0xFF9425A3),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFF4DCF7),
          border: Color(0xFFC268CE),
        ),
        CalendarColor.rose => const CardColors(
          bg: Color(0xFFC22534),
          bgHover: Color(0xFFD43141),
          bar: Color(0xFFC22534),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFFFDFE2),
          border: Color(0xFFE86471),
        ),
        CalendarColor.mocha => const CardColors(
          bg: Color(0xFF996038),
          bgHover: Color(0xFFAB6D42),
          bar: Color(0xFF996038),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFF5E5D8),
          border: Color(0xFFC4906A),
        ),
        CalendarColor.slate => const CardColors(
          bg: Color(0xFF696765),
          bgHover: Color(0xFF7A7876),
          bar: Color(0xFF696765),
          title: Color(0xFFFFFFFF),
          meta: Color(0xFFE8E6E4),
          border: Color(0xFF969491),
        ),
      };
    }
    return switch (color) {
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFD83B01),
        bgHover: Color(0xFFC23400),
        bar: Color(0xFFD83B01),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFFE6DC),
        border: Color(0xFFA32B00),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFF7630C),
        bgHover: Color(0xFFE05606),
        bar: Color(0xFFF7630C),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFFEBDE),
        border: Color(0xFFBD4702),
      ),
      CalendarColor.sun => const CardColors(
        bg: Color(0xFFFFB900),
        bgHover: Color(0xFFEBA900),
        bar: Color(0xFFFFB900),
        title: Color(0xFF332400),
        meta: Color(0xFF594000),
        border: Color(0xFFC28C00),
      ),
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF107C10),
        bgHover: Color(0xFF0D6B0D),
        bar: Color(0xFF107C10),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFDCF5DC),
        border: Color(0xFF095409),
      ),
      CalendarColor.teal => const CardColors(
        bg: Color(0xFF008272),
        bgHover: Color(0xFF007062),
        bar: Color(0xFF008272),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFD4F5F0),
        border: Color(0xFF00594E),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFF0078D4),
        bgHover: Color(0xFF0068B8),
        bar: Color(0xFF0078D4),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFD9EEFF),
        border: Color(0xFF005496),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFF881798),
        bgHover: Color(0xFF761285),
        bar: Color(0xFF881798),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFF5DCF7),
        border: Color(0xFF5F0D6B),
      ),
      CalendarColor.rose => const CardColors(
        bg: Color(0xFFB10E1E),
        bgHover: Color(0xFF9C0B19),
        bar: Color(0xFFB10E1E),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFFCDCE0),
        border: Color(0xFF800814),
      ),
      CalendarColor.mocha => const CardColors(
        bg: Color(0xFF8E562E),
        bgHover: Color(0xFF7A4926),
        bar: Color(0xFF8E562E),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFF2E3D6),
        border: Color(0xFF633A1D),
      ),
      CalendarColor.slate => const CardColors(
        bg: Color(0xFF605E5C),
        bgHover: Color(0xFF4F4D4B),
        bar: Color(0xFF605E5C),
        title: Color(0xFFFFFFFF),
        meta: Color(0xFFE6E5E4),
        border: Color(0xFF3D3B3A),
      ),
    };
  }
}

/// 顶层便捷助手：返回指定配色方案的 5 枚代表色点（Coral / Amber / Mint / Sky / Lavender）。
List<Color> schemePreviewDots(Day0ColorScheme target, {bool dark = false}) =>
    Day0Palette.forTheme(dark, target).schemePreviewDots(target);

@immutable
class CardColors {
  final Color bg;
  final Color bgHover;
  final Color bar;
  final Color title;
  final Color meta;
  final Color border;

  const CardColors({
    required this.bg,
    required this.bgHover,
    required this.bar,
    required this.title,
    required this.meta,
    required this.border,
  });
}

import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';

/// 与桌面端 `crates/day0-app/src/palette.rs` 逐色 1:1 校准的明/暗双主题色板。
@immutable
class Day0Palette {
  final bool dark;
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

  factory Day0Palette.forMode(bool dark) {
    if (dark) {
      return const Day0Palette(
        dark: true,
        bgWindow: Color(0xFF16171A),
        bgChrome: Color(0xFF1C1D21),
        bgSidebar: Color(0xFF1A1B1F),
        bgElevated: Color(0xFF23252B),
        bgPill: Color(0xFF262830),
        bgPillActive: Color(0xFF323540),
        bgHover: Color(0xFF2A2C34),
        border: Color(0xFF2D3039),
        gridLine: Color(0xFF24262E),
        textPrimary: Color(0xFFF2F4F8),
        textSecondary: Color(0xFFA3A9B8),
        textMuted: Color(0xFF6C7282),
        todayBadgeBg: Color(0xFFF97316),
        todayBadgeFg: Color(0xFFFFFFFF),
        nowRed: Color(0xFFF43F5E),
        accent: Color(0xFF3B82F6),
      );
    }
    return const Day0Palette(
      dark: false,
      bgWindow: Color(0xFFFFFFFF),
      bgChrome: Color(0xFFFAFAFA),
      bgSidebar: Color(0xFFF7F7F9),
      bgElevated: Color(0xFFFFFFFF),
      bgPill: Color(0xFFF1F2F5),
      bgPillActive: Color(0xFFFFFFFF),
      bgHover: Color(0xFFF3F4F7),
      border: Color(0xFFE7E9EE),
      gridLine: Color(0xFFEEEFF3),
      textPrimary: Color(0xFF1C1E24),
      textSecondary: Color(0xFF636875),
      textMuted: Color(0xFF9CA3AF),
      todayBadgeBg: Color(0xFFF26B1D),
      todayBadgeFg: Color(0xFFFFFFFF),
      nowRed: Color(0xFFEA3C48),
      accent: Color(0xFF2563EB),
    );
  }

  CardColors card(CalendarColor color) {
    if (dark) {
      return switch (color) {
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF16382B),
          bgHover: Color(0xFF1C4536),
          bar: Color(0xFF22C58B),
          title: Color(0xFFCDF8E5),
          meta: Color(0xFF7ADBB6),
          border: Color(0xFF215240),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFF3D2C14),
          bgHover: Color(0xFF4A3619),
          bar: Color(0xFFF59E0B),
          title: Color(0xFFFEE6BC),
          meta: Color(0xFFEAB86A),
          border: Color(0xFF573F1D),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF252748),
          bgHover: Color(0xFF2E3159),
          bar: Color(0xFF818CF8),
          title: Color(0xFFE0E2FF),
          meta: Color(0xFFA5ABEF),
          border: Color(0xFF373A69),
        ),
        CalendarColor.coral => const CardColors(
          bg: Color(0xFF3F2124),
          bgHover: Color(0xFF4D282C),
          bar: Color(0xFFFB7185),
          title: Color(0xFFFFE0E4),
          meta: Color(0xFFF2A1AD),
          border: Color(0xFF5B3035),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF162F42),
          bgHover: Color(0xFF1C3B52),
          bar: Color(0xFF38BDF8),
          title: Color(0xFFD7F1FE),
          meta: Color(0xFF7CC8EB),
          border: Color(0xFF204763),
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
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF99E7C3),
        bgHover: Color(0xFF88E1B8),
        bar: Color(0xFF18A96B),
        title: Color(0xFF114932),
        meta: Color(0xFF1C6647),
        border: Color(0xFF84DBB3),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFFAD59B),
        bgHover: Color(0xFFF7C982),
        bar: Color(0xFFE59217),
        title: Color(0xFF5A3608),
        meta: Color(0xFF7D4E14),
        border: Color(0xFFF2C580),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFFC8CAFF),
        bgHover: Color(0xFFBABCFD),
        bar: Color(0xFF6D72E8),
        title: Color(0xFF252866),
        meta: Color(0xFF41458C),
        border: Color(0xFFB8BAF7),
      ),
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFFCBC8),
        bgHover: Color(0xFFFDB9B5),
        bar: Color(0xFFE85952),
        title: Color(0xFF661D1A),
        meta: Color(0xFF8A322E),
        border: Color(0xFFF7B8B4),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFFBBE4FB),
        bgHover: Color(0xFFA7DBF8),
        bar: Color(0xFF1E94D9),
        title: Color(0xFF113D59),
        meta: Color(0xFF235B7E),
        border: Color(0xFFA7D7F4),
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

  CardColors cardSolid(CalendarColor color) {
    if (dark) {
      return switch (color) {
        CalendarColor.mint => const CardColors(
          bg: Color(0xFF20A486),
          bgHover: Color(0xFF26B595),
          bar: Color(0xFF20A486),
          title: Color(0xFF041C16),
          meta: Color(0xFF093329),
          border: Color(0xFF3BD4B1),
        ),
        CalendarColor.amber => const CardColors(
          bg: Color(0xFFDDA132),
          bgHover: Color(0xFFE8AD3D),
          bar: Color(0xFFDDA132),
          title: Color(0xFF261602),
          meta: Color(0xFF452905),
          border: Color(0xFFF6C564),
        ),
        CalendarColor.lavender => const CardColors(
          bg: Color(0xFF868AEF),
          bgHover: Color(0xFF969AF7),
          bar: Color(0xFF868AEF),
          title: Color(0xFF0D0E30),
          meta: Color(0xFF1E2157),
          border: Color(0xFFB2B5FF),
        ),
        CalendarColor.coral => const CardColors(
          bg: Color(0xFFE3736E),
          bgHover: Color(0xFFEE817C),
          bar: Color(0xFFE3736E),
          title: Color(0xFF2E0908),
          meta: Color(0xFF4D1412),
          border: Color(0xFFFFA19C),
        ),
        CalendarColor.sky => const CardColors(
          bg: Color(0xFF41AEE0),
          bgHover: Color(0xFF4FBAEC),
          bar: Color(0xFF41AEE0),
          title: Color(0xFF041E2B),
          meta: Color(0xFF0B354A),
          border: Color(0xFF7AD0F7),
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
      CalendarColor.mint => const CardColors(
        bg: Color(0xFF19B896),
        bgHover: Color(0xFF14A687),
        bar: Color(0xFF19B896),
        title: Color(0xFF052920),
        meta: Color(0xFF0B4235),
        border: Color(0xFF0F7A63),
      ),
      CalendarColor.amber => const CardColors(
        bg: Color(0xFFF5B73B),
        bgHover: Color(0xFFE8A82A),
        bar: Color(0xFFF5B73B),
        title: Color(0xFF331F04),
        meta: Color(0xFF57370A),
        border: Color(0xFFB37B0E),
      ),
      CalendarColor.lavender => const CardColors(
        bg: Color(0xFF989CFF),
        bgHover: Color(0xFF878BF7),
        bar: Color(0xFF989CFF),
        title: Color(0xFF121442),
        meta: Color(0xFF25296B),
        border: Color(0xFF5559C4),
      ),
      CalendarColor.coral => const CardColors(
        bg: Color(0xFFFA817B),
        bgHover: Color(0xFFEE706A),
        bar: Color(0xFFFA817B),
        title: Color(0xFF3B0E0C),
        meta: Color(0xFF5E1B18),
        border: Color(0xFFC44640),
      ),
      CalendarColor.sky => const CardColors(
        bg: Color(0xFF49C1F6),
        bgHover: Color(0xFF35B3EB),
        bar: Color(0xFF49C1F6),
        title: Color(0xFF062A3D),
        meta: Color(0xFF0E4460),
        border: Color(0xFF1884B5),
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

  CardColors cardStyled(CalendarColor color, CardStyle style) =>
      style == CardStyle.solid ? cardSolid(color) : card(color);

  /// 方案 A：液态时间胶囊配色（与桌面端 `palette.rs::liquid_pill_colors` 1:1 同步）。
  ({Color bg, Color fg, Color specular}) liquidPillColors(
    CalendarColor color,
    CardStyle style,
  ) {
    final cc = cardStyled(color, style);
    if (style == CardStyle.solid) {
      return (
        bg: cc.bg,
        fg: cc.title,
        specular: Colors.white.withValues(alpha: dark ? 0.22 : 0.34),
      );
    }
    final bg = (!dark && color == CalendarColor.slate)
        ? const Color(0xFF4B5563)
        : cc.bar;
    final fg = (dark &&
            (color == CalendarColor.amber ||
                color == CalendarColor.sky ||
                color == CalendarColor.slate))
        ? const Color(0xFF111318)
        : Colors.white;
    return (
      bg: bg,
      fg: fg,
      specular: Colors.white.withValues(alpha: dark ? 0.20 : 0.28),
    );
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
      CandidateTier.good => (
        const Color(0xFFFBD167),
        const Color(0xFF4A2D05),
      ),
      CandidateTier.fallback => (
        const Color(0xFFFAC0B8),
        const Color(0xFF5B1D17),
      ),
    };
  }
}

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

/// 0ms 本地日程标题关键词极简线框图标匹配（与桌面端 `assets.rs::infer_event_icon` 同源）。
IconData? inferEventIcon(String title) {
  final s = title.toLowerCase();
  bool has(List<String> kws) => kws.any(s.contains);

  if (has(['牙科', '诊所', '医院', '看病', '复诊', '体检', 'clinic', 'dentist', 'hospital', '病院', '歯医者', '検診'])) {
    return Icons.local_hospital_outlined;
  }
  if (has(['医生', '诊疗', '医疗', 'doctor', 'medical', '診察'])) {
    return Icons.medical_services_outlined;
  }
  if (has(['航班', '飞机', '飞行', '出差', 'flight', 'plane', 'airport', '飛行機', '出張'])) {
    return Icons.flight_outlined;
  }
  if (has(['高铁', '火车', '地铁', '列车', 'train', 'subway', '電車', '新幹線'])) {
    return Icons.train_outlined;
  }
  if (has(['接送', '开车', '打车', '返程', '出行', 'drop off', 'pick up', 'drive', 'car', 'taxi', '車', '送迎'])) {
    return Icons.directions_car_outlined;
  }
  if (has(['礼物', '送礼', '生日', 'present', 'gift', 'birthday', 'プレゼント', '誕生日'])) {
    return Icons.card_giftcard_outlined;
  }
  if (has(['咖啡', '下午茶', '茶歇', 'coffee', 'cafe', 'tea', 'カフェ', 'コーヒー'])) {
    return Icons.coffee_outlined;
  }
  if (has(['午餐', '晚餐', '早餐', '早午餐', '聚餐', '饭局', '吃饭', 'potluck', 'lunch', 'dinner', 'brunch', 'meal', 'ランチ', 'ディナー', '食事'])) {
    return Icons.restaurant_outlined;
  }
  if (has(['聚会', '派对', '节日', '庆功', 'playdate', 'party', 'festival', 'パーティー'])) {
    return Icons.celebration_outlined;
  }
  if (has(['滑雪', '登山', '徒步', '露营', 'ski', 'snow', 'hike', 'camp', 'スキー'])) {
    return Icons.downhill_skiing_outlined;
  }
  if (has(['游泳', '泳池', 'swim', 'pool', '水泳'])) {
    return Icons.pool_outlined;
  }
  if (has(['跑步', '晨跑', '夜跑', '慢跑', '散步', 'run', 'jog', 'walk', 'ランニング'])) {
    return Icons.directions_run_outlined;
  }
  if (has(['力量', '健身', '瑜伽', '拉伸', '锻炼', '训练', 'gym', 'workout', 'fitness', 'yoga', 'ジム', '筋トレ'])) {
    return Icons.fitness_center_outlined;
  }
  if (has(['足球', '篮球', '网球', '羽毛球', '比赛', 'soccer', 'football', 'basketball', 'tennis', 'match', 'サッカー'])) {
    return Icons.sports_soccer_outlined;
  }
  if (has(['家人', '家庭', '探望', '回家', '父母', 'family', 'grandparents', 'home', 'visit', '家族', '実家'])) {
    return Icons.home_outlined;
  }
  if (has(['采购', '购物', '超市', '买菜', 'shop', 'grocery', 'buy', '買い物'])) {
    return Icons.shopping_bag_outlined;
  }
  if (has(['剪辑', '粗剪', '视频', '电影', '放映', 'rough cut', 'video', 'movie', 'film', 'screening', '動画', '映画'])) {
    return Icons.movie_outlined;
  }
  if (has(['摄影', '拍照', '相片', 'photo', 'pic', 'camera', '写真'])) {
    return Icons.photo_camera_outlined;
  }
  if (has(['音乐', '练琴', '演唱', 'concert', 'music', 'piano', '音楽'])) {
    return Icons.music_note_outlined;
  }
  if (has(['理发', '剪发', '美发', 'haircut', 'salon', '美容院'])) {
    return Icons.content_cut_outlined;
  }
  if (has(['邮件', '工单', 'mail', 'email', 'inbox', 'メール'])) {
    return Icons.mail_outlined;
  }
  if (has(['代码', '开发', '编程', '调试', 'code', 'coding', 'dev', 'debug', '開発'])) {
    return Icons.code_outlined;
  }
  if (has(['学习', '阅读', '课程', '读书', '文档', '归档', 'study', 'read', 'book', 'course', 'class', 'research', '勉強', '読書'])) {
    return Icons.menu_book_outlined;
  }
  if (has(['站会', '会议', '评审', '对齐', '复盘', '碰头', '讨论', '沟通', 'standup', 'meeting', 'sync', 'review', 'retro', 'catch-up', 'ミーティング', 'レビュー'])) {
    return Icons.people_outline;
  }
  if (has(['交付', '方案', '客户', '项目', '里程碑', '路线图', 'proposal', 'deliverable', 'client', 'project', 'roadmap', 'deadline', 'プロジェクト', '納品'])) {
    return Icons.work_outline;
  }
  return null;
}

import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';

/// 图标选择器条目（持久化 key + Material 矢量图标 + 极简中/日标签）。
@immutable
class Day0IconEntry {
  final String key;
  final IconData icon;
  final String zh;
  final String ja;

  const Day0IconEntry(this.key, this.icon, this.zh, this.ja);

  String labelFor(AppLang lang) => lang == AppLang.zh ? zh : ja;
}

/// 24 枚精选日程场景图标（6×4 整齐矩阵，覆盖工作、沟通、饮食、运动、出行与生活）。
const List<Day0IconEntry> kEventIconCatalog = [
  Day0IconEntry('calendar', Icons.event_rounded, '日程', '予定'),
  Day0IconEntry('briefcase', Icons.work_rounded, '工作', '仕事'),
  Day0IconEntry('users', Icons.people_rounded, '会议', '会議'),
  Day0IconEntry('video', Icons.videocam_rounded, '视频', 'ビデオ'),
  Day0IconEntry('phone', Icons.phone_rounded, '通话', '通話'),
  Day0IconEntry('coffee', Icons.coffee_rounded, '咖啡', 'カフェ'),
  Day0IconEntry('utensils', Icons.restaurant_rounded, '餐饮', '食事'),
  Day0IconEntry('dumbbell', Icons.fitness_center_rounded, '健身', '運動'),
  Day0IconEntry('heart', Icons.favorite_rounded, '喜爱', '大切'),
  Day0IconEntry('book', Icons.menu_book_rounded, '阅读', '読書'),
  Day0IconEntry('code', Icons.code_rounded, '开发', '開発'),
  Day0IconEntry('music', Icons.music_note_rounded, '音乐', '音楽'),
  Day0IconEntry('film', Icons.movie_rounded, '影音', '映画'),
  Day0IconEntry('plane', Icons.flight_rounded, '航班', '飛行'),
  Day0IconEntry('car', Icons.directions_car_rounded, '出行', '車'),
  Day0IconEntry('home', Icons.home_rounded, '家庭', '家'),
  Day0IconEntry('shopping', Icons.shopping_bag_rounded, '购物', '買物'),
  Day0IconEntry('gift', Icons.card_giftcard_rounded, '礼物', '贈り物'),
  Day0IconEntry('star', Icons.star_rounded, '重要', '重要'),
  Day0IconEntry('flame', Icons.local_fire_department_rounded, '冲刺', '集中'),
  Day0IconEntry('bell', Icons.notifications_rounded, '提醒', '通知'),
  Day0IconEntry('flag', Icons.flag_rounded, '目标', '目標'),
  Day0IconEntry('moon', Icons.bedtime_rounded, '夜间', '夜'),
  Day0IconEntry('sun', Icons.wb_sunny_rounded, '白昼', '晴'),
];

/// 16 枚精选日期标记图标（4×4 矩阵，供月视图与列头单日贴标）。
const List<Day0IconEntry> kDayIconCatalog = [
  Day0IconEntry('plane', Icons.flight_rounded, '出行', '旅行'),
  Day0IconEntry('train', Icons.train_rounded, '铁路', '電車'),
  Day0IconEntry('car', Icons.directions_car_rounded, '驾车', '車'),
  Day0IconEntry('briefcase', Icons.work_rounded, '出差', '仕事'),
  Day0IconEntry('cake', Icons.cake_rounded, '生日', '誕生日'),
  Day0IconEntry('gift', Icons.card_giftcard_rounded, '礼物', '贈り物'),
  Day0IconEntry('heart', Icons.favorite_rounded, '纪念', '記念日'),
  Day0IconEntry('star', Icons.star_rounded, '特别', '特別'),
  Day0IconEntry('sun', Icons.wb_sunny_rounded, '假期', '休日'),
  Day0IconEntry('umbrella', Icons.umbrella_rounded, '雨天', '雨'),
  Day0IconEntry('music', Icons.music_note_rounded, '演出', '音楽'),
  Day0IconEntry('camera', Icons.photo_camera_rounded, '拍照', '写真'),
  Day0IconEntry('dumbbell', Icons.fitness_center_rounded, '运动', '運動'),
  Day0IconEntry('book', Icons.menu_book_rounded, '学习', '勉強'),
  Day0IconEntry('home', Icons.home_rounded, '居家', '在宅'),
  Day0IconEntry('flag', Icons.flag_rounded, '节点', '節目'),
];

const Map<String, IconData> _kExtraEventIconAliases = {
  'mail': Icons.mail_rounded,
  'sparkles': Icons.star_rounded,
  'run': Icons.directions_run_rounded,
  'gym': Icons.fitness_center_rounded,
  'swim': Icons.pool_rounded,
  'ski': Icons.downhill_skiing_rounded,
  'trophy': Icons.emoji_events_rounded,
  'clock': Icons.schedule_rounded,
  'meal': Icons.restaurant_rounded,
  'party': Icons.celebration_rounded,
  'family': Icons.home_rounded,
  'shop': Icons.shopping_bag_rounded,
  'clinic': Icons.local_hospital_rounded,
  'medical': Icons.medical_services_rounded,
  'train': Icons.train_rounded,
  'camera': Icons.photo_camera_rounded,
  'scissors': Icons.content_cut_rounded,
  'luggage': Icons.luggage_rounded,
  'tent': Icons.park_rounded,
  'map_pin': Icons.place_rounded,
  'cake': Icons.cake_rounded,
  'umbrella': Icons.umbrella_rounded,
};

/// 按持久化键查找日程图标（同时兼容桌面端历史扩展键）。
IconData? lookupEventIcon(String key) {
  if (key.isEmpty) return null;
  for (final entry in kEventIconCatalog) {
    if (entry.key == key) return entry.icon;
  }
  return _kExtraEventIconAliases[key];
}

/// 按持久化键查找日期标记图标（优先 16 枚日期目录，兜底日程图标表）。
IconData? lookupDayIcon(String key) {
  if (key.isEmpty) return null;
  for (final entry in kDayIconCatalog) {
    if (entry.key == key) return entry.icon;
  }
  return lookupEventIcon(key);
}

/// 解析日程最终显示的图标：
/// - `ev.icon == ''`：用户显式隐藏图标，永远返回 `null`；
/// - `ev.icon != null && ev.icon!.isNotEmpty`：优先解析用户手动选定的图标；
/// - `ev.icon == null`：按标题关键词 0ms 智能推断，未命中时按 `fallbackDefault` 决定是否回退默认日程图标。
IconData? resolveEventIcon(
  CalendarEvent ev, {
  bool fallbackDefault = false,
}) {
  final explicit = ev.icon;
  if (explicit != null) {
    if (explicit.isEmpty) return null;
    final found = lookupEventIcon(explicit);
    if (found != null) return found;
  }
  final inferred = inferEventIcon(ev.title);
  if (inferred != null) return inferred;
  return fallbackDefault ? Icons.event_rounded : null;
}

/// 0ms 本地日程标题关键词极简图标匹配（中 / 日 / 英，与桌面端 `assets.rs::infer_event_icon` 同源）。
IconData? inferEventIcon(String title) {
  final s = title.toLowerCase();
  bool has(List<String> kws) => kws.any(s.contains);

  if (has([
    '牙科',
    '诊所',
    '医院',
    '看病',
    '复诊',
    '体检',
    'clinic',
    'dentist',
    'hospital',
    '病院',
    '歯医者',
    '検診',
  ])) {
    return Icons.local_hospital_rounded;
  }
  if (has(['医生', '诊疗', '医疗', 'doctor', 'medical', '診察'])) {
    return Icons.medical_services_rounded;
  }
  if (has([
    '航班',
    '飞机',
    '飞行',
    '出差',
    'flight',
    'plane',
    'airport',
    '飛行機',
    '出張',
  ])) {
    return Icons.flight_rounded;
  }
  if (has(['高铁', '火车', '地铁', '列车', 'train', 'subway', '電車', '新幹線'])) {
    return Icons.train_rounded;
  }
  if (has([
    '接送',
    '开车',
    '打车',
    '返程',
    '出行',
    'drop off',
    'pick up',
    'drive',
    'car',
    'taxi',
    '車',
    '送迎',
  ])) {
    return Icons.directions_car_rounded;
  }
  if (has(['礼物', '送礼', '生日', 'present', 'gift', 'birthday', 'プレゼント', '誕生日'])) {
    return Icons.card_giftcard_rounded;
  }
  if (has(['咖啡', '下午茶', '茶歇', 'coffee', 'cafe', 'tea', 'カフェ', 'コーヒー'])) {
    return Icons.coffee_rounded;
  }
  if (has([
    '午餐',
    '晚餐',
    '早餐',
    '早午餐',
    '聚餐',
    '饭局',
    '吃饭',
    'potluck',
    'lunch',
    'dinner',
    'brunch',
    'meal',
    'ランチ',
    'ディナー',
    '食事',
  ])) {
    return Icons.restaurant_rounded;
  }
  if (has(['聚会', '派对', '节日', '庆功', 'playdate', 'party', 'festival', 'パーティー'])) {
    return Icons.celebration_rounded;
  }
  if (has(['滑雪', '登山', '徒步', '露营', 'ski', 'snow', 'hike', 'camp', 'スキー'])) {
    return Icons.downhill_skiing_rounded;
  }
  if (has(['游泳', '泳池', 'swim', 'pool', '水泳'])) {
    return Icons.pool_rounded;
  }
  if (has(['跑步', '晨跑', '夜跑', '慢跑', '散步', 'run', 'jog', 'walk', 'ランニング'])) {
    return Icons.directions_run_rounded;
  }
  if (has([
    '力量',
    '健身',
    '瑜伽',
    '拉伸',
    '锻炼',
    '训练',
    'gym',
    'workout',
    'fitness',
    'yoga',
    'ジム',
    '筋トレ',
  ])) {
    return Icons.fitness_center_rounded;
  }
  if (has([
    '足球',
    '篮球',
    '网球',
    '羽毛球',
    '比赛',
    'soccer',
    'football',
    'basketball',
    'tennis',
    'match',
    'サッカー',
  ])) {
    return Icons.sports_soccer_rounded;
  }
  if (has([
    '家人',
    '家庭',
    '探望',
    '回家',
    '父母',
    'family',
    'grandparents',
    'home',
    'visit',
    '家族',
    '実家',
  ])) {
    return Icons.home_rounded;
  }
  if (has(['采购', '购物', '超市', '买菜', 'shop', 'grocery', 'buy', '買い物'])) {
    return Icons.shopping_bag_rounded;
  }
  if (has([
    '视频会议',
    '线上会议',
    '腾讯会议',
    '飞书会议',
    'zoom',
    'teams',
    'facetime',
    'オンライン会議',
  ])) {
    return Icons.videocam_rounded;
  }
  if (has(['电话', '通话', '致电', '来电', 'call', 'phone', '電話', '通話'])) {
    return Icons.phone_rounded;
  }
  if (has([
    '剪辑',
    '粗剪',
    '视频',
    '电影',
    '放映',
    'rough cut',
    'video',
    'movie',
    'film',
    'screening',
    '動画',
    '映画',
  ])) {
    return Icons.movie_rounded;
  }
  if (has(['摄影', '拍照', '相片', 'photo', 'pic', 'camera', '写真'])) {
    return Icons.photo_camera_rounded;
  }
  if (has(['音乐', '练琴', '演唱', 'concert', 'music', 'piano', '音楽'])) {
    return Icons.music_note_rounded;
  }
  if (has(['理发', '剪发', '美发', 'haircut', 'salon', '美容院'])) {
    return Icons.content_cut_rounded;
  }
  if (has(['邮件', '工单', 'mail', 'email', 'inbox', 'メール'])) {
    return Icons.mail_rounded;
  }
  if (has(['代码', '开发', '编程', '调试', 'code', 'coding', 'dev', 'debug', '開発'])) {
    return Icons.code_rounded;
  }
  if (has([
    '学习',
    '阅读',
    '课程',
    '读书',
    '文档',
    '归档',
    'study',
    'read',
    'book',
    'course',
    'class',
    'research',
    '勉強',
    '読書',
  ])) {
    return Icons.menu_book_rounded;
  }
  if (has([
    '站会',
    '会议',
    '评审',
    '对齐',
    '复盘',
    '碰头',
    '讨论',
    '沟通',
    'standup',
    'meeting',
    'sync',
    'review',
    'retro',
    'catch-up',
    '会議',
    'ミーティング',
    'レビュー',
  ])) {
    return Icons.people_rounded;
  }
  if (has([
    '交付',
    '方案',
    '客户',
    '项目',
    '里程碑',
    '路线图',
    'proposal',
    'deliverable',
    'client',
    'project',
    'roadmap',
    'deadline',
    'プロジェクト',
    '納品',
  ])) {
    return Icons.work_rounded;
  }
  return null;
}

/// 将开始前行程 / 准备类型映射为对应的 Material 矢量图标。
IconData prepKindIcon(PrepKind kind) => switch (kind) {
  PrepKind.drive => Icons.directions_car_rounded,
  PrepKind.bike => Icons.directions_bike_rounded,
  PrepKind.walk => Icons.directions_walk_rounded,
  PrepKind.transit => Icons.directions_transit_rounded,
  PrepKind.prep => Icons.schedule_rounded,
  PrepKind.none => Icons.schedule_rounded,
};

/// 映射天气语义分类至 Material 矢量图标及克制清透的语义色（与桌面端 `weather.rs` 1:1 对齐）。
({IconData icon, Color color}) weatherIconAndColor(
  WeatherKind kind,
  bool dark,
) => switch (kind) {
  WeatherKind.sunny => (
    icon: Icons.wb_sunny_rounded,
    color: Color(dark ? 0xFFFBBF24 : 0xFFE5930B),
  ),
  WeatherKind.partlyCloudy => (
    icon: Icons.wb_cloudy_rounded,
    color: Color(dark ? 0xFFFCD34D : 0xFFD9820B),
  ),
  WeatherKind.cloudy => (
    icon: Icons.cloud_rounded,
    color: Color(dark ? 0xFF94A3B8 : 0xFF64748B),
  ),
  WeatherKind.rain => (
    icon: Icons.water_drop_rounded,
    color: Color(dark ? 0xFF60A5FA : 0xFF2563EB),
  ),
  WeatherKind.storm => (
    icon: Icons.thunderstorm_rounded,
    color: Color(dark ? 0xFFA78BFA : 0xFF7C3AED),
  ),
  WeatherKind.snow => (
    icon: Icons.ac_unit_rounded,
    color: Color(dark ? 0xFF67E8F9 : 0xFF0891B2),
  ),
  WeatherKind.fog => (
    icon: Icons.foggy,
    color: Color(dark ? 0xFF9CA3AF : 0xFF6B7280),
  ),
  WeatherKind.wind => (
    icon: Icons.air_rounded,
    color: Color(dark ? 0xFFF59E0B : 0xFFB45309),
  ),
};

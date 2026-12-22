import '../models/day0_models.dart';

/// 极简 macOS / iOS 风格双语文案（简体中文 / 日本語），杜绝冗余解释文字。
class UiText {
  final AppLang lang;
  const UiText(this.lang);

  bool get _zh => lang == AppLang.zh;

  String get today => _zh ? '今天' : '今日';
  String get allDay => _zh ? '全天' : '終日';
  String get viewList => _zh ? '列表' : 'リスト';
  String get viewSplit => _zh ? '分屏' : '分割';
  String get viewTimeline => _zh ? '时间轴' : 'タイムライン';
  String get viewWeekGrid => _zh ? '周格' : '週グリッド';
  String get sizeLabel => _zh ? '尺寸' : 'サイズ';
  String get sizeSmall => _zh ? '小' : '小';
  String get sizeMedium => _zh ? '中' : '中';
  String get sizeLarge => _zh ? '大' : '大';
  String get interval => _zh ? '时长' : '長さ';
  String get todos => _zh ? '待办' : 'タスク';
  String get search => _zh ? '搜索' : '検索';
  String get settings => _zh ? '设置' : '設定';
  String get theme => _zh ? '外观' : '外観';
  String get light => _zh ? '浅色' : 'ライト';
  String get dark => _zh ? '深色' : 'ダーク';
  String get cardStyle => _zh ? '卡片' : 'カード';
  String get cardClassic => _zh ? '柔和' : 'ソフト';
  String get cardSolid => _zh ? '色块' : 'ソリッド';
  String get lunar => _zh ? '农历' : '旧暦';
  String get language => _zh ? '语言' : '言語';
  String get focusFold => _zh ? '聚焦折叠' : '集中モード';
  String get ended => _zh ? '已结束' : '終了済';
  String get upNext => _zh ? '即将开始' : '次の予定';
  String get nowPrefix => _zh ? '现在' : '進行中';
  String get noEvents => _zh ? '无日程' : '予定なし';
  String get newEvent => _zh ? '新日程' : '新規予定';
  String get nlPlaceholder => _zh ? '日程或自然语言…' : '予定を入力…';
  String get notesPlaceholder => _zh ? '备注' : 'メモ';
  String get starts => _zh ? '开始' : '開始';
  String get ends => _zh ? '结束' : '終了';
  String get duration => _zh ? '时长' : '長さ';
  String get calendar => _zh ? '分类' : '分類';
  String get repeat => _zh ? '重复' : '繰り返し';
  String get secondary => _zh ? '次要' : '副次';
  String get dayRow => _zh ? '日期' : '日付';
  String get timeRow => _zh ? '时段' : '時間';
  String get prepRow => _zh ? '准备' : '準備';
  String get followupRow => _zh ? '收尾' : '振り返り';
  String get addPrepChip => _zh ? '+ 30m 准备' : '+ 30分 準備';
  String get addFollowupChip => _zh ? '+ 30m 收尾' : '+ 30分 振り返り';
  String get createNow => _zh ? '立即创建' : '今すぐ作成';
  String get edit => _zh ? '编辑' : '編集';
  String get delete => _zh ? '删除' : '削除';
  String get todoPlaceholder => _zh ? '新待办…' : '新規タスク…';
  String get schedule => _zh ? '排期' : '予定';
  String get scheduled => _zh ? '已排期' : '予定済';
  String get untitled => _zh ? '未命名' : '無題';
  String get prepSuffix => _zh ? '准备' : '準備';
  String get followupSuffix => _zh ? '收尾' : '振り返り';

  String daysBadge(int count) => _zh ? '$count 天' : '$count日';
  String clusterCount(int count) => _zh ? '$count 项' : '$count件';
  String eventCount(int count) => _zh ? '$count 项日程' : '$count件の予定';
  String elapsedDuration(int mins) => _zh
      ? '已过 ${formatDurationShort(mins)}'
      : '${formatDurationShort(mins)}経過';
  String remainingDuration(int mins) => _zh
      ? '剩余 ${formatDurationShort(mins)}'
      : '残り${formatDurationShort(mins)}';
  String freeGap(int mins) => _zh
      ? '空闲 ${formatDurationShort(mins)}'
      : '空き ${formatDurationShort(mins)}';
  String showTimes(int count) {
    if (count == 0) return _zh ? '无空闲时段' : '候補なし';
    return _zh ? '查看 $count 个时段' : '$count件の候補';
  }
  String monthTitle(DateTime d) => '${d.year}年${d.month}月';
  String fullDayPill(DateTime d) => _zh
      ? '${d.month}月${d.day}日 ${weekdayShort(d, lang)}'
      : '${d.month}月${d.day}日 (${weekdayShort(d, lang)})';
  String compactDayHeader(DateTime d) =>
      '${weekdayShort(d, lang)} ${d.month}/${d.day}';
  String inDuration(int mins) => _zh
      ? '${formatDurationShort(mins)} 后'
      : '${formatDurationShort(mins)}後';
}

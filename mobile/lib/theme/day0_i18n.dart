import '../models/day0_models.dart';

/// 极简 macOS / iOS 风格双语文案（简体中文 / 日本語），杜绝冗余解释文字与 `·` 拼接符。
class UiText {
  final AppLang lang;
  const UiText(this.lang);

  bool get _zh => lang == AppLang.zh;

  // ── 基础导航与视图 ──
  String get today => _zh ? '今天' : '今日';
  String get allDay => _zh ? '全天' : '終日';
  String get viewList => _zh ? '列表' : 'リスト';
  String get viewAgenda => _zh ? '议程' : 'リスト';
  String get viewSplit => _zh ? '分屏' : '分割';
  String get viewTimeline => _zh ? '时间轴' : 'タイムライン';
  String get viewWeekGrid => _zh ? '周格' : '週グリッド';
  String get viewMonth => _zh ? '月' : '月';
  String get viewYear => _zh ? '年' : '年';
  String get viewOptions => _zh ? '视图选项' : '表示オプション';
  String get viewDockAgenda => _zh ? '议程' : 'リスト';
  String get viewDockTimeline => _zh ? '时间轴' : '日軸';
  String get viewDockWeekGrid => _zh ? '周格' : '週格';
  String get viewDockMonth => _zh ? '月' : '月';
  String get viewDockScreenTime => _zh ? '屏幕' : '画面';

  String get sizeLabel => _zh ? '尺寸' : 'サイズ';
  String get sizeSmall => _zh ? '小' : '小';
  String get sizeMedium => _zh ? '中' : '中';
  String get sizeLarge => _zh ? '大' : '大';
  String get interval => _zh ? '时长' : '長さ';
  String get todos => _zh ? '待办' : 'タスク';
  String get search => _zh ? '搜索' : '検索';
  String get settings => _zh ? '设置' : '設定';

  // ── 外观与卡片样式 ──
  String get theme => _zh ? '外观' : '外観';
  String get light => _zh ? '浅色' : 'ライト';
  String get dark => _zh ? '深色' : 'ダーク';
  String get cardStyle => _zh ? '卡片' : 'カード';
  String get cardClassic => _zh ? '柔和' : 'ソフト';
  String get cardSolid => _zh ? '色块' : 'ソリッド';
  String get cardMixed => _zh ? '混合' : 'ミックス';
  String get colorScheme => _zh ? '配色' : 'カラー';
  String get sharpCorners => _zh ? '直角卡片' : '角丸なし';
  String get roundedCorners => _zh ? '圆角' : '角丸';
  String get sharpCornerLabel => _zh ? '直角' : '直角';
  String get cardTimePos => _zh ? '卡片时间' : '時刻位置';
  String get timeTop => _zh ? '顶部' : '上部';
  String get timeBottom => _zh ? '底部' : '下部';
  String get dockStyleLabel => _zh ? '底栏样式' : 'ドック';
  String get dockStyleStandard => _zh ? '标准' : '標準';
  String get dockStyleCompact => _zh ? '精简' : 'コンパクト';
  String get density => _zh ? '密度' : '密度';
  String get solidAccent => _zh ? '色块强调' : '塗りつぶし';
  String get striped => _zh ? '斜纹' : '斜線';
  String get prepTime => _zh ? '开始前准备' : '移動・準備';

  String get lunar => _zh ? '农历' : '旧暦';
  String get language => _zh ? '语言' : '言語';
  String get focusFold => _zh ? '聚焦折叠' : '集中モード';

  // ── 日历与月视图选项 ──
  String get dayEndHour => _zh ? '日结束' : '日の区切り';
  String get monthLayout => _zh ? '月布局' : '月表示';
  String get monthGrid => _zh ? '网格' : 'グリッド';
  String get monthSplit => _zh ? '分屏' : '分割';
  String get adjacentMonths => _zh ? '邻月事件' : '前後の月';
  String get pastEvents => _zh ? '过去事件' : '過去の予定';
  String get sortOrder => _zh ? '排序' : '並び替え';
  String get itemsPerDay => _zh ? '每日上限' : '1日の件数';
  String get titleTwoLines => _zh ? '标题两行' : 'タイトル2行';
  String get timeAfterTitle => _zh ? '时间置后' : '時刻を後ろ';
  String get darkCell => _zh ? '深色格' : 'ダーク表示';
  String get lightCell => _zh ? '浅色格' : 'ライト表示';
  String get dayIcon => _zh ? '日期图标' : '日付アイコン';
  String get clear => _zh ? '清除' : 'クリア';
  String get openDay => _zh ? '查看当天' : 'この日を開く';

  // ── 日程编辑、NL 2.0、待办与撤销 ──
  String get ended => _zh ? '已结束' : '終了済';
  String get upNext => _zh ? '即将开始' : '次の予定';
  String get nowPrefix => _zh ? '现在' : '進行中';
  String get noEvents => _zh ? '无日程' : '予定なし';
  String get newEvent => _zh ? '新日程' : '新規予定';
  String get nlPlaceholder => _zh ? '日程或自然语言…' : '予定を入力…';
  String get nlTabEvent => _zh ? '日程' : '予定';
  String get nlTabTodo => _zh ? '待办' : 'タスク';
  String get notesPlaceholder => _zh ? '备注' : 'メモ';
  String get starts => _zh ? '开始' : '開始';
  String get ends => _zh ? '结束' : '終了';
  String get duration => _zh ? '时长' : '長さ';
  String get calendar => _zh ? '分类' : '分類';
  String get repeat => _zh ? '重复' : '繰り返し';
  String get repeatEveryTwoWeeks => _zh ? '每两周' : '隔週';
  String get repeatCustom => _zh ? '自定义' : 'カスタム';
  String get repeatFrequency => _zh ? '频率' : '頻度';
  String get repeatUnitDay => _zh ? '天' : '日';
  String get repeatUnitWeek => _zh ? '周' : '週';
  String get repeatUnitMonth => _zh ? '月' : '月';
  String get repeatUnitYear => _zh ? '年' : '年';
  String get repeatEndLabel => _zh ? '结束' : '終了';
  String get repeatEndNever => _zh ? '永不' : 'なし';
  String get repeatEndDate => _zh ? '日期' : '日付';
  String get repeatEndCount => _zh ? '次数' : '回数';
  String get repeatDone => _zh ? '完成' : '完了';
  String get repeatEveryPrefix => _zh ? '每' : '間隔';
  String repeatIntervalUnit(Recurrence rec) => switch ((lang, rec)) {
    (AppLang.zh, Recurrence.daily) => '天',
    (AppLang.zh, Recurrence.weekly) => '周',
    (AppLang.zh, Recurrence.monthly) => '个月',
    (AppLang.zh, Recurrence.yearly) => '年',
    (AppLang.ja, Recurrence.daily) => '日ごと',
    (AppLang.ja, Recurrence.weekly) => '週間ごと',
    (AppLang.ja, Recurrence.monthly) => 'か月ごと',
    (AppLang.ja, Recurrence.yearly) => '年ごと',
    _ => _zh ? '周' : '週間ごと',
  };
  String repeatMonthlyOnDay(int day) => _zh ? '每月 $day 日' : '毎月$day日';
  String repeatMonthlyNthWeekday(int nth, int weekday) {
    final wd = weekday.clamp(0, 6);
    if (_zh) {
      const names = ['一', '二', '三', '四', '五', '六', '日'];
      return nth == -1 ? '每月最后一个周${names[wd]}' : '每月第 $nth 个周${names[wd]}';
    }
    const names = ['月', '火', '水', '木', '金', '土', '日'];
    return nth == -1 ? '毎月最終${names[wd]}曜' : '毎月第$nth${names[wd]}曜';
  }
  String repeatTimesUnit(int n) => _zh ? '$n 次' : '$n回';
  String get repeatQuickWeek => _zh ? '+1周' : '+1週';
  String get repeatQuickMonth => _zh ? '+1月' : '+1か月';
  String get repeatQuickThreeMonths => _zh ? '+3月' : '+3か月';
  String get repeatQuickYear => _zh ? '+1年' : '+1年';
  String get recurringChangeTitle => _zh ? '更改重复日程' : '繰り返し予定を変更';
  String get recurringDeleteTitle => _zh ? '删除重复日程' : '繰り返し予定を削除';
  String get recurringScopeThis => _zh ? '仅此日程' : 'この予定のみ';
  String get recurringScopeFollowing => _zh ? '此日程及之后' : 'これ以降の予定';
  String get recurringScopeAll => _zh ? '所有日程' : 'すべての予定';
  String get resetRecurringException => _zh ? '恢复为系列默认' : 'シリーズの初期設定に戻す';
  String get recurringExceptionBadge => _zh ? '单次修改' : '個別変更';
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
  String get todoActive => _zh ? '未完成' : '未完了';
  String get todoToday => _zh ? '今天' : '今日';
  String get todoDone => _zh ? '已完成' : '完了';
  String get schedule => _zh ? '排期' : '予定';
  String get scheduled => _zh ? '已排期' : '予定済';
  String get unschedule => _zh ? '退回待办' : 'タスクに戻す';
  String get convertToTodo => _zh ? '转为待办' : 'タスクに変換';
  String get undo => _zh ? '撤销' : '元に戻す';
  String get redo => _zh ? '重做' : 'やり直す';
  String get untitled => _zh ? '未命名' : '無題';
  String get prepSuffix => _zh ? '准备' : '準備';
  String get followupSuffix => _zh ? '收尾' : '振り返り';

  // ── 天气、同步、备份与更新 ──
  String get calendarSection => _zh ? '日历' : 'カレンダー';
  String get generalAndAbout => _zh ? '通用与关于' : '一般と情報';
  String get cornersLabel => _zh ? '圆角' : '角丸';
  String get versionLabel => _zh ? '版本' : 'バージョン';
  String get back => _zh ? '返回' : '戻る';
  String get cancel => _zh ? '取消' : 'キャンセル';
  String get save => _zh ? '保存' : '保存';
  String get add => _zh ? '添加' : '追加';
  String get enabled => _zh ? '启用' : '有効';
  String get share => _zh ? '分享' : '共有';

  String get weather => _zh ? '未来 7 天天气' : '7日間天気';
  String get weatherCity => _zh ? '城市' : '都市';
  String get weatherCityPlaceholder => _zh ? '搜索城市' : '都市を検索';
  String get searching => _zh ? '搜索中…' : '検索中…';
  String get noCitiesFound => _zh ? '无匹配城市' : '都市が見つかりません';

  String get syncAndData => _zh ? '同步与数据' : '同期とデータ';
  String get backupTitle => _zh ? '备份与恢复' : 'バックアップ';
  String get localBackup => _zh ? '本地备份' : 'ローカルバックアップ';
  String get autoBackup => _zh ? '自动备份' : '自動バックアップ';
  String get backupInterval => _zh ? '频率' : '間隔';
  String get intervalHourly => _zh ? '每小时' : '毎時';
  String get intervalDaily => _zh ? '每日' : '毎日';
  String get createSnapshot => _zh ? '立即快照' : 'スナップショット';
  String get snapshotSaved => _zh ? '快照已保存' : 'スナップショット保存済';
  String get localSnapshots => _zh ? '本地快照' : 'ローカル履歴';
  String get noSnapshots => _zh ? '暂无快照' : '履歴なし';
  String get safetyTag => _zh ? '保护' : '保護';
  String get restorePreview => _zh ? '确认恢复' : '復元を確認';
  String get exportedDone => _zh ? '已导出' : '書き出し完了';
  String get showAll => _zh ? '全部显示' : 'すべて表示';
  String get shareBackup => _zh ? '分享备份' : 'バックアップを共有';
  String get backupFolder => _zh ? '同步目录' : '保存先';
  String get defaultFolder => _zh ? '默认目录' : 'デフォルト';
  String get resetDefault => _zh ? '恢复默认' : '初期設定';
  String get cloudRevisions => _zh ? '云端历史' : 'クラウド履歴';
  String get noCloudRevisions => _zh ? '暂无云端版本' : 'クラウド履歴なし';
  String get currentHeadTag => _zh ? '当前' : '最新';
  String get promoteRevision => _zh ? '设为最新' : '最新に設定';
  String get promotedDone => _zh ? '已设为最新版本' : '最新に設定しました';
  String get confirmDelete => _zh ? '确认删除' : '削除確認';
  String get snapshotDeleted => _zh ? '已删除快照' : 'スナップショットを削除';
  String expandAllCount(int count) =>
      _zh ? '展开全部 $count 份' : 'すべて表示 ($count)';
  String get collapseLabel => _zh ? '收起' : '折りたたむ';
  String get pasteLabel => _zh ? '粘贴' : '貼付';
  String get pastedDone => _zh ? '已粘贴' : '貼り付けました';
  String get eventsStatLabel => _zh ? '日程' : '予定';
  String get todosStatLabel => _zh ? '待办' : 'タスク';
  String get screenTimeStatLabel => _zh ? '屏幕' : '画面';
  String get conflictShort => _zh ? '有冲突' : '競合あり';

  String formatBytesCompact(int bytes) {
    final b = bytes < 0 ? 0 : bytes;
    if (b < 1024) return '$b B';
    if (b < 1024 * 1024) return '${(b / 1024).toStringAsFixed(0)} KB';
    return '${(b / (1024 * 1024)).toStringAsFixed(1)} MB';
  }

  String get syncServer => _zh ? '自托管服务器' : 'セルフホスト';
  String get serverUrl => _zh ? '服务器地址' : 'サーバーURL';
  String get serverUrlPlaceholder => 'https://day0.example.com';
  String get accessToken => _zh ? '访问令牌' : 'トークン';
  String get accessTokenPlaceholder => _zh ? '输入令牌' : 'トークンを入力';
  String get deviceName => _zh ? '设备名称' : 'デバイス名';
  String get testConnection => _zh ? '测试连接' : '接続テスト';
  String get conflictTitle => _zh ? '同步冲突' : '同期の競合';
  String get syncConflictTitle => _zh ? '同步冲突' : '同期の競合';
  String get resolveAction => _zh ? '处理' : '解決';
  String conflictCountShort(int count) =>
      _zh ? '$count 处冲突' : '$count件の競合';
  String get rollbackTag => _zh ? '版本回退' : 'ロールバック';
  String get conflictResolverTitle => _zh ? '解决同步冲突' : '競合を解決';
  String get thisDeviceLabel => _zh ? '本机' : 'この端末';
  String get remoteDeviceFallback => _zh ? '云端' : 'クラウド';
  String safeAddedShort(int count) => _zh ? '+$count 新增' : '+$count 追加';
  String safeChangesCountShort(int count) =>
      _zh ? '+$count 变更' : '+$count 変更';
  String get remoteRolledBackNotice =>
      _zh ? '云端版本较旧，请确认保留内容' : 'クラウド版が古いため内容を確認してください';
  String get conflictKindTimeCollision => _zh ? '时间冲突' : '時刻重複';
  String get conflictKindDuplicate => _zh ? '重复' : '重複';
  String get conflictKindBothModified => _zh ? '双端修改' : '双方で編集';
  String get conflictKindEditDelete => _zh ? '已删除' : '削除済';
  String get keepBothAction => _zh ? '都保留' : '両方残す';
  String deletedOnDevice(String device) =>
      _zh ? '已在 $device 删除' : '$device で削除済';
  String otherSafeChangesHeader(int count) =>
      _zh ? '其他新增与变更 ($count)' : 'その他の変更 ($count)';
  String get safeActionAdded => _zh ? '+ 新增' : '+ 追加';
  String get safeActionModified => _zh ? '修改' : '変更';
  String get safeActionDeleted => _zh ? '− 删除' : '− 削除';
  String get applyAndSync => _zh ? '应用并同步' : '適用して同期';
  String get useAllRemote => _zh ? '全部采用云端' : 'すべてクラウド優先';
  String get useAllLocal => _zh ? '全部保留本机' : 'すべてローカル優先';
  String get noDueDate => _zh ? '无截止日期' : '期限なし';
  String get fieldNotesLabel => _zh ? '备注' : 'メモ';
  String get fieldRepeatLabel => _zh ? '重复' : '繰り返し';
  String get fieldPrepLabel => _zh ? '准备' : '準備';
  String get fieldDoneLabel => _zh ? '已完成' : '完了';
  String get fieldUndoneLabel => _zh ? '未完成' : '未完了';
  String get conflictResolvedDone => _zh ? '冲突已解决并同步' : '競合を解決して同期しました';
  String get mergeAndPush => _zh ? '合并并上传' : '統合して送信';
  String get useServer => _zh ? '使用云端' : 'サーバー優先';
  String get overwriteServer => _zh ? '覆盖云端' : 'ローカルで上書き';

  String get exportBackup => _zh ? '导出备份' : '書き出し';
  String get importBackup => _zh ? '导入恢复' : '復元';
  String get syncNow => _zh ? '立即同步' : '今すぐ同期';
  String get icsFeeds => _zh ? 'iCal 订阅' : 'iCal 購読';
  String get addFeed => _zh ? '添加订阅' : '購読を追加';
  String get feedName => _zh ? '名称' : '名称';
  String get feedUrl => _zh ? '订阅链接' : 'URL';
  String get feedUrlPlaceholder => 'https://example.com/calendar.ics';
  String get refreshAllFeeds => _zh ? '刷新全部订阅' : 'すべて更新';
  String get exportIcs => _zh ? '导出 .ics' : '.ics 書き出し';
  String get noIcsFeeds => _zh ? '暂无订阅' : '購読なし';
  String get invalidUrl => _zh ? '链接格式无效' : 'URLが無効です';

  String get about => _zh ? '关于' : 'このアプリについて';
  String get checkUpdates => _zh ? '检查更新' : '更新を確認';
  String get checkingUpdates => _zh ? '正在检查…' : '確認中…';
  String get checkUpdateFailed => _zh ? '检查失败' : '確認に失敗';
  String get whatsNew => _zh ? '更新公告' : '更新のお知らせ';
  String get autoCheckUpdates => _zh ? '自动检查更新' : '起動時に自動確認';
  String get upToDate => _zh ? '已是最新版本' : '最新です';
  String get updateAvailable => _zh ? '发现新版本' : '新バージョン';
  String get skipVersion => _zh ? '跳过此版本' : 'スキップ';
  String get later => _zh ? '稍后' : 'あとで';
  String get gotIt => _zh ? '知道了' : '了解';
  String get openDownload => _zh ? '前往下载' : 'ダウンロード';
  String get openDownloadFailed =>
      _zh ? '无法打开下载链接' : 'ダウンロードリンクを開けません';
  String get mergeRestore => _zh ? '合并恢复' : '統合復元';
  String get replaceRestore => _zh ? '整库替换' : 'すべて置換';

  // ── 屏幕时间 ──
  String get screenTime => _zh ? '屏幕时间' : 'スクリーンタイム';
  String get stRangeDay => _zh ? '日' : '日';
  String get stRangeWeek => _zh ? '周' : '週';
  String get stRangeMonth => _zh ? '月' : '月';
  String get stRangeYear => _zh ? '年' : '年';
  String get stFoldAway => _zh ? '折叠离开' : '離席を折畳';
  String stAwayLabel(int mins) => _zh
      ? '离开 ${formatDurationShort(mins)}'
      : '離席 ${formatDurationShort(mins)}';
  String get stLanesCount => _zh ? '并行列数' : 'レーン数';
  String get stMergeGap => _zh ? '合并间隔' : '結合間隔';
  String get stBucketGranularity => _zh ? '聚合粒度' : '集計単位';
  String get stAuto => _zh ? '自动' : '自動';
  String get stOff => _zh ? '关' : 'オフ';
  String get stOther => _zh ? '其他' : 'その他';
  String get stCompareMode => _zh ? '屏幕对照' : '実績比較';
  String get stComparePlan => _zh ? '规划' : '予定';
  String get stCompareActual => _zh ? '实际' : '実績';
  String get stConvertToEvent => _zh ? '转为日程' : '予定に変換';
  String get stJumpLatest => _zh ? '最近记录' : '最新の記録';
  String get stGoSync => _zh ? '备份与同步' : 'バックアップと同期';
  String get stNoDataDay => _zh ? '当日无记录' : '記録なし';
  String get stNotSynced => _zh ? '尚未同步屏幕时间' : '未同期';
  String get stClearData => _zh ? '清除屏幕时间' : 'データを消去';
  String get stCleared => _zh ? '已清除屏幕时间' : '消去しました';
  String get stAppsSection => _zh ? '应用明细' : 'アプリ内訳';
  String get stCategoriesSection => _zh ? '分类占比' : 'カテゴリ内訳';
  String stSyncedFrom(String device) => _zh ? '来自 $device' : '$device から同期';
  String stSyncedDays(int count) => _zh ? '已同步 $count 天' : '$count日分を同期済';

  // ── 动态格式化 ──
  String backupCounts(int events, int todos) =>
      _zh ? '$events 日程  $todos 待办' : '予定 $events  タスク $todos';

  String restoredDone(int events, int todos) => _zh
      ? '已恢复 $events 日程  $todos 待办'
      : '予定 $events  タスク $todos を復元';

  String syncedFeedStats(int upserted, int deleted) =>
      _zh ? '更新 $upserted  移除 $deleted' : '更新 $upserted  削除 $deleted';

  String syncedAllFeedsStats(int feeds, int upserted) =>
      _zh ? '已同步 $feeds 个订阅  更新 $upserted' : '$feeds件同期  更新 $upserted';

  String revisionLabel(int rev) => 'Rev #$rev';

  String relativeSyncTime(int epochSec) {
    if (epochSec <= 0) return '';
    final diff = DateTime.now().millisecondsSinceEpoch ~/ 1000 - epochSec;
    if (diff < 60) return _zh ? '刚刚' : 'たった今';
    final mins = diff ~/ 60;
    if (mins < 60) return _zh ? '$mins 分钟前' : '$mins分前';
    final hours = mins ~/ 60;
    if (hours < 24) return _zh ? '$hours 小时前' : '$hours時間前';
    final days = hours ~/ 24;
    return _zh ? '$days 天前' : '$days日前';
  }

  String schemeLabel(Day0ColorScheme scheme) => switch (scheme) {
    Day0ColorScheme.day0 => 'Day0',
    Day0ColorScheme.apple => _zh ? '苹果日历' : 'Apple',
    Day0ColorScheme.microsoft => _zh ? '微软日历' : 'Microsoft',
  };

  String dayEndOption(int endHour) {
    if (endHour <= 24) return '0:00';
    final h = endHour - 24;
    return _zh ? '次日 $h:00' : '翌 $h:00';
  }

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

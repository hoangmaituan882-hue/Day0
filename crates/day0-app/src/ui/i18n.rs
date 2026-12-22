use day0_core::model::AppLang;

/// Day0 界面静态本地化文案（简体中文 / 日本語），遵循 macOS 极简克制规范。
#[derive(Clone, Copy)]
pub struct UiText {
    pub today: &'static str,
    pub all_day: &'static str,
    pub todo_list: &'static str,
    pub todo_placeholder: &'static str,
    pub todo_tab_active: &'static str,
    pub todo_tab_today: &'static str,
    pub todo_tab_done: &'static str,
    pub todo_empty: &'static str,
    pub todo_scheduled: &'static str,
    pub todo_schedule_btn: &'static str,
    pub new_event: &'static str,
    pub untitled_event: &'static str,
    pub title_placeholder: &'static str,
    pub notes_placeholder: &'static str,
    pub duration_label: &'static str,
    pub color_label: &'static str,
    pub icon_auto: &'static str,
    pub icon_none: &'static str,
    pub fold_in_focus: &'static str,
    pub agenda_empty: &'static str,
    pub agenda_ended: &'static str,
    pub agenda_up_next: &'static str,
    pub calendar_categories: &'static str,
    pub mini_weekdays: [&'static str; 7],
    pub shortcuts: [(&'static str, &'static str); 6],
    pub nl_pill_placeholder: &'static str,
    pub nl_row_day: &'static str,
    pub nl_row_time: &'static str,
    pub nl_row_length: &'static str,
    pub nl_row_prep: &'static str,
    pub nl_row_followup: &'static str,
    pub nl_chip_prep: &'static str,
    pub nl_chip_followup: &'static str,
    pub nl_create_now: &'static str,
    pub nl_cta_idle: &'static str,
    pub nl_edit: &'static str,
    pub nl_any_day: &'static str,
    pub nl_any_time: &'static str,
    pub nl_prep_suffix: &'static str,
    pub nl_followup_suffix: &'static str,
    pub nl_created_hint: &'static str,
    pub menu_settings: &'static str,
    pub menu_open_data: &'static str,
    pub menu_shortcuts: &'static str,
    pub menu_theme: &'static str,
    pub menu_lunar: &'static str,
    pub menu_density: &'static str,
    pub menu_language: &'static str,
    pub tab_general: &'static str,
    pub tab_calendar: &'static str,
    pub tab_privacy: &'static str,
    pub tab_appearance: &'static str,
    pub tab_data: &'static str,
    pub pref_view_mode: &'static str,
    pub pref_view_grid: &'static str,
    pub pref_view_agenda: &'static str,
    pub pref_days: &'static str,
    pub pref_panels: &'static str,
    pub pref_left_calendar: &'static str,
    pub pref_right_todo: &'static str,
    pub pref_light: &'static str,
    pub pref_dark: &'static str,
    pub pref_compact: &'static str,
    pub pref_standard: &'static str,
    pub pref_spacious: &'static str,
    pub pref_card_style: &'static str,
    pub pref_card_classic: &'static str,
    pub pref_card_solid: &'static str,
    pub pref_focus_fold: &'static str,
    pub pref_fold_secondary: &'static str,
    pub pref_visible_calendars: &'static str,
    pub pref_database: &'static str,
    pub pref_open_folder: &'static str,
    pub pref_storage_stats: &'static str,
    pub pref_version: &'static str,
    pub off: &'static str,
    pub on: &'static str,
    pub hint_focus_on: &'static str,
    pub hint_focus_off: &'static str,
    pub hint_expanded_all: &'static str,
    pub hint_drag_cancelled: &'static str,
    pub hint_added_todo: &'static str,
    pub hint_deleted_event: &'static str,
    pub hint_opened_data: &'static str,
}

impl UiText {
    pub const fn of(lang: AppLang) -> Self {
        match lang {
            AppLang::Zh => Self {
                today: "今天",
                all_day: "全天",
                todo_list: "待办",
                todo_placeholder: "新待办",
                todo_tab_active: "待办",
                todo_tab_today: "今日",
                todo_tab_done: "已完成",
                todo_empty: "无待办",
                todo_scheduled: "已排期",
                todo_schedule_btn: "排期",
                new_event: "新建日程",
                untitled_event: "未命名",
                title_placeholder: "标题",
                notes_placeholder: "备注",
                duration_label: "时长",
                color_label: "颜色",
                icon_auto: "自动",
                icon_none: "无",
                fold_in_focus: "次要",
                agenda_empty: "无日程",
                agenda_ended: "已结束",
                agenda_up_next: "即将开始",
                calendar_categories: "日历",
                mini_weekdays: ["一", "二", "三", "四", "五", "六", "日"],
                shortcuts: [
                    ("Ctrl+K", "自然语言"),
                    ("Ctrl+,", "设置"),
                    ("N / T", "新建 / 今天"),
                    ("Ctrl+Z", "撤销"),
                    ("Alt", "5m 微调"),
                    ("[ / ]", "侧栏 / 待办"),
                ],
                nl_pill_placeholder: "安排日程…",
                nl_row_day: "日期",
                nl_row_time: "时段",
                nl_row_length: "时长",
                nl_row_prep: "准备",
                nl_row_followup: "收尾",
                nl_chip_prep: "+ 30m 准备",
                nl_chip_followup: "+ 30m 收尾",
                nl_create_now: "立即创建",
                nl_cta_idle: "查看时段",
                nl_edit: "编辑",
                nl_any_day: "任意",
                nl_any_time: "任意时段",
                nl_prep_suffix: "准备",
                nl_followup_suffix: "收尾",
                nl_created_hint: "已创建",
                menu_settings: "设置…",
                menu_open_data: "数据目录",
                menu_shortcuts: "快捷键",
                menu_theme: "主题",
                menu_lunar: "农历",
                menu_density: "密度",
                menu_language: "语言",
                tab_general: "通用",
                tab_calendar: "日历",
                tab_privacy: "隐私",
                tab_appearance: "外观",
                tab_data: "数据",
                pref_view_mode: "视图",
                pref_view_grid: "网格",
                pref_view_agenda: "议程",
                pref_days: "可见天数",
                pref_panels: "面板",
                pref_left_calendar: "左侧月历",
                pref_right_todo: "右侧待办",
                pref_light: "浅色",
                pref_dark: "深色",
                pref_compact: "紧凑",
                pref_standard: "标准",
                pref_spacious: "舒展",
                pref_card_style: "卡片",
                pref_card_classic: "柔和",
                pref_card_solid: "色块",
                pref_focus_fold: "聚焦模式",
                pref_fold_secondary: "折叠次要日程",
                pref_visible_calendars: "可见分类",
                pref_database: "数据库",
                pref_open_folder: "打开目录",
                pref_storage_stats: "统计",
                pref_version: "版本",
                off: "关",
                on: "开",
                hint_focus_on: "聚焦折叠",
                hint_focus_off: "显示全部",
                hint_expanded_all: "已展开",
                hint_drag_cancelled: "已取消",
                hint_added_todo: "已添加",
                hint_deleted_event: "已删除",
                hint_opened_data: "已打开目录",
            },
            AppLang::Ja => Self {
                today: "今日",
                all_day: "終日",
                todo_list: "タスク",
                todo_placeholder: "新規タスク",
                todo_tab_active: "未完了",
                todo_tab_today: "今日",
                todo_tab_done: "完了",
                todo_empty: "なし",
                todo_scheduled: "予定済",
                todo_schedule_btn: "予定",
                new_event: "新規予定",
                untitled_event: "無題",
                title_placeholder: "タイトル",
                notes_placeholder: "メモ",
                duration_label: "長さ",
                color_label: "カラー",
                icon_auto: "自動",
                icon_none: "なし",
                fold_in_focus: "副次",
                agenda_empty: "予定なし",
                agenda_ended: "終了済",
                agenda_up_next: "次の予定",
                calendar_categories: "カレンダー",
                mini_weekdays: ["月", "火", "水", "木", "金", "土", "日"],
                shortcuts: [
                    ("Ctrl+K", "自然言語"),
                    ("Ctrl+,", "設定"),
                    ("N / T", "新規 / 今日"),
                    ("Ctrl+Z", "元に戻す"),
                    ("Alt", "5分刻み"),
                    ("[ / ]", "パネル"),
                ],
                nl_pill_placeholder: "予定を入力…",
                nl_row_day: "日付",
                nl_row_time: "時間",
                nl_row_length: "長さ",
                nl_row_prep: "準備",
                nl_row_followup: "振り返り",
                nl_chip_prep: "+ 30分 準備",
                nl_chip_followup: "+ 30分 振り返り",
                nl_create_now: "今すぐ作成",
                nl_cta_idle: "候補を見る",
                nl_edit: "編集",
                nl_any_day: "指定なし",
                nl_any_time: "指定なし",
                nl_prep_suffix: "準備",
                nl_followup_suffix: "振り返り",
                nl_created_hint: "作成しました",
                menu_settings: "設定…",
                menu_open_data: "データフォルダ",
                menu_shortcuts: "ショートカット",
                menu_theme: "テーマ",
                menu_lunar: "旧暦",
                menu_density: "密度",
                menu_language: "言語",
                tab_general: "一般",
                tab_calendar: "カレンダー",
                tab_privacy: "プライバシー",
                tab_appearance: "外観",
                tab_data: "データ",
                pref_view_mode: "表示",
                pref_view_grid: "グリッド",
                pref_view_agenda: "リスト",
                pref_days: "表示日数",
                pref_panels: "パネル",
                pref_left_calendar: "ミニカレンダー",
                pref_right_todo: "タスク",
                pref_light: "ライト",
                pref_dark: "ダーク",
                pref_compact: "コンパクト",
                pref_standard: "標準",
                pref_spacious: "ゆったり",
                pref_card_style: "カード",
                pref_card_classic: "ソフト",
                pref_card_solid: "ソリッド",
                pref_focus_fold: "集中モード",
                pref_fold_secondary: "副次予定を折りたたむ",
                pref_visible_calendars: "表示分類",
                pref_database: "データベース",
                pref_open_folder: "フォルダを開く",
                pref_storage_stats: "件数",
                pref_version: "バージョン",
                off: "オフ",
                on: "オン",
                hint_focus_on: "集中折りたたみ",
                hint_focus_off: "すべて表示",
                hint_expanded_all: "展開しました",
                hint_drag_cancelled: "キャンセル",
                hint_added_todo: "追加しました",
                hint_deleted_event: "削除しました",
                hint_opened_data: "フォルダを開きました",
            },
        }
    }

    pub fn span_trigger_label(lang: AppLang, days: usize) -> String {
        match lang {
            AppLang::Zh => format!("{days} 天"),
            AppLang::Ja => format!("{days}日"),
        }
    }

    pub fn span_option_label(lang: AppLang, days: usize) -> String {
        Self::span_trigger_label(lang, days)
    }

    pub fn span_days_label(lang: AppLang, days: i64) -> String {
        match lang {
            AppLang::Zh => format!("{days} 天"),
            AppLang::Ja => format!("{days}日間"),
        }
    }

    pub fn cluster_count_label(lang: AppLang, count: usize) -> String {
        match lang {
            AppLang::Zh => format!("{count} 项"),
            AppLang::Ja => format!("{count}件"),
        }
    }

    pub fn day_minus_one(lang: AppLang) -> &'static str {
        match lang {
            AppLang::Zh => "-1 天",
            AppLang::Ja => "-1日",
        }
    }

    pub fn day_plus_one(lang: AppLang) -> &'static str {
        match lang {
            AppLang::Zh => "+1 天",
            AppLang::Ja => "+1日",
        }
    }

    pub fn free_gap_label(lang: AppLang, mins: u16) -> String {
        let dur = day0_core::model::format_duration_short(mins);
        match lang {
            AppLang::Zh => format!("空闲 {dur}"),
            AppLang::Ja => format!("空き {dur}"),
        }
    }

    pub fn nl_show_times(lang: AppLang, count: usize) -> String {
        match (lang, count) {
            (AppLang::Zh, 0) => "无空闲时段".to_string(),
            (AppLang::Zh, n) => format!("查看 {n} 个时段"),
            (AppLang::Ja, 0) => "候補なし".to_string(),
            (AppLang::Ja, n) => format!("{n}件の候補"),
        }
    }

    pub fn nl_times_badge(lang: AppLang, count: usize) -> String {
        match lang {
            AppLang::Zh => format!("{count} 个时段"),
            AppLang::Ja => format!("{count}件"),
        }
    }

    pub fn nl_prep_value(lang: AppLang, mins: u16) -> String {
        let dur = day0_core::model::format_duration_short(mins);
        match lang {
            AppLang::Zh => format!("提前 {dur}"),
            AppLang::Ja => format!("{dur} 前"),
        }
    }

    pub fn nl_followup_value(lang: AppLang, mins: u16) -> String {
        let dur = day0_core::model::format_duration_short(mins);
        match lang {
            AppLang::Zh => format!("会后 {dur}"),
            AppLang::Ja => format!("{dur} 後"),
        }
    }
}

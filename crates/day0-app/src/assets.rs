use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use gpui_kit_assets::{Assets, IconName, icon_assets};

// 按需静态嵌入 Day0 实际用到的 Lucide 图标（替代全量 1600+ SVG 的 AllAssets），
// 显著加快链接速度并缩小最终单二进制体积与常驻只读内存。
/// 内嵌高分辨率 macOS 风格 Day0 应用图标（256×256 透明超椭圆 PNG，供开场动画、标题栏与设置页零延迟渲染）。
pub const APP_ICON_ASSET: &str = "brand/day0-icon.png";
const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/day0-icon.png");

icon_assets!(
    Day0Icons,
    [
        Activity,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        Bike,
        BookOpen,
        Briefcase,
        Cake,
        Calendar,
        CalendarPlus,
        Camera,
        Car,
        Check,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        ChevronsUpDown,
        Clock,
        Cloud,
        CloudFog,
        CloudLightning,
        CloudRain,
        CloudSnow,
        CloudSun,
        Code,
        Coffee,
        Columns2,
        Columns3,
        Contrast,
        Cross,
        Database,
        Dumbbell,
        ExternalLink,
        Eye,
        EyeOff,
        Film,
        Flag,
        FolderOpen,
        Footprints,
        Gift,
        Globe,
        GripVertical,
        Hand,
        Heart,
        HouseHeart,
        Info,
        Keyboard,
        List,
        ListTodo,
        Luggage,
        Mail,
        MapPin,
        Moon,
        MountainSnow,
        MoveHorizontal,
        Music,
        PanelLeft,
        Palette,
        PartyPopper,
        Pencil,
        Plane,
        Play,
        Plus,
        Redo2,
        Repeat2,
        RotateCcw,
        Scissors,
        Settings,
        ShoppingBag,
        Sparkles,
        Star,
        Stethoscope,
        Sun,
        Tent,
        TrainFront,
        Trash,
        Trophy,
        Undo2,
        Users,
        Utensils,
        WavesLadder,
        Wind,
        X,
    ]
);

/// 将行程/准备类型映射为对应的 Lucide 矢量图标。
pub fn prep_kind_icon(kind: day0_core::model::PrepKind) -> Option<IconName> {
    match kind {
        day0_core::model::PrepKind::None => None,
        day0_core::model::PrepKind::Drive => Some(IconName::Car),
        day0_core::model::PrepKind::Bike => Some(IconName::Bike),
        day0_core::model::PrepKind::Walk => Some(IconName::Footprints),
        day0_core::model::PrepKind::Transit => Some(IconName::TrainFront),
        day0_core::model::PrepKind::Prep => Some(IconName::Clock),
    }
}

/// 精选 16 个日期场景标记图标（4×4 矩阵，覆盖出行、里程碑、纪念日、生活与健康，供右键日期快速贴标）。
pub const DAY_ICON_CATALOG: [(&str, IconName); 16] = [
    ("plane", IconName::Plane),
    ("train", IconName::TrainFront),
    ("car", IconName::Car),
    ("luggage", IconName::Luggage),
    ("tent", IconName::Tent),
    ("map_pin", IconName::MapPin),
    ("briefcase", IconName::Briefcase),
    ("flag", IconName::Flag),
    ("cake", IconName::Cake),
    ("party", IconName::PartyPopper),
    ("gift", IconName::Gift),
    ("heart", IconName::Heart),
    ("family", IconName::HouseHeart),
    ("meal", IconName::Utensils),
    ("gym", IconName::Dumbbell),
    ("medical", IconName::Stethoscope),
];

/// 按持久化键解析日期标记图标。
pub fn day_icon_by_key(key: &str) -> Option<IconName> {
    if key.is_empty() {
        return None;
    }
    DAY_ICON_CATALOG
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, icon)| *icon)
        .or_else(|| event_icon_by_key(key))
}

/// 精选 24 个日程场景图标（6×4 整齐矩阵，覆盖工作、运动、餐饮、生活、出行、健康、影音）。
pub const EVENT_ICON_CATALOG: [(&str, IconName); 24] = [
    ("briefcase", IconName::Briefcase),
    ("users", IconName::Users),
    ("code", IconName::Code),
    ("book", IconName::BookOpen),
    ("mail", IconName::Mail),
    ("sparkles", IconName::Sparkles),
    ("run", IconName::Footprints),
    ("gym", IconName::Dumbbell),
    ("swim", IconName::WavesLadder),
    ("ski", IconName::MountainSnow),
    ("trophy", IconName::Trophy),
    ("clock", IconName::Clock),
    ("meal", IconName::Utensils),
    ("coffee", IconName::Coffee),
    ("party", IconName::PartyPopper),
    ("gift", IconName::Gift),
    ("family", IconName::HouseHeart),
    ("shop", IconName::ShoppingBag),
    ("clinic", IconName::Cross),
    ("medical", IconName::Stethoscope),
    ("plane", IconName::Plane),
    ("train", IconName::TrainFront),
    ("car", IconName::Car),
    ("music", IconName::Music),
];

/// 按持久化图标标识解析图标（同时兼容额外已内置的 `film` / `camera` / `scissors`）。
pub fn event_icon_by_key(key: &str) -> Option<IconName> {
    if key.is_empty() {
        return None;
    }
    if let Some((_, icon)) = EVENT_ICON_CATALOG.iter().find(|(k, _)| *k == key) {
        return Some(*icon);
    }
    match key {
        "film" => Some(IconName::Film),
        "camera" => Some(IconName::Camera),
        "scissors" => Some(IconName::Scissors),
        "calendar" => Some(IconName::Calendar),
        _ => None,
    }
}

/// 解析日程最终显示的图标：
/// - `Some("")`：用户显式隐藏图标；
/// - `Some(key)`：优先显示用户手动选择的图标；
/// - `None`：按标题关键词 0ms 智能自动匹配。
pub fn resolve_event_icon(icon_key: Option<&str>, title: &str) -> Option<IconName> {
    match icon_key {
        Some("") => None,
        Some(key) => event_icon_by_key(key).or_else(|| infer_event_icon(title)),
        None => infer_event_icon(title),
    }
}

/// 0ms 本地日程标题关键词极简图标匹配（中 / 日 / 英），未命中返回 `None` 保持纯文字干净观感。
pub fn infer_event_icon(title: &str) -> Option<IconName> {
    let s = title.to_lowercase();
    let has = |kws: &[&str]| kws.iter().any(|k| s.contains(k));

    if has(&["牙科", "诊所", "医院", "看病", "复诊", "体检", "clinic", "dentist", "hospital", "病院", "歯医者", "検診"]) {
        Some(IconName::Cross)
    } else if has(&["医生", "诊疗", "医疗", "doctor", "medical", "診察"]) {
        Some(IconName::Stethoscope)
    } else if has(&["航班", "飞机", "飞行", "出差", "flight", "plane", "airport", "飛行機", "出張"]) {
        Some(IconName::Plane)
    } else if has(&["高铁", "火车", "地铁", "列车", "train", "subway", "電車", "新幹線"]) {
        Some(IconName::TrainFront)
    } else if has(&["接送", "开车", "打车", "返程", "出行", "drop off", "pick up", "drive", "car", "taxi", "車", "送迎"]) {
        Some(IconName::Car)
    } else if has(&["礼物", "送礼", "生日", "present", "gift", "birthday", "プレゼント", "誕生日"]) {
        Some(IconName::Gift)
    } else if has(&["咖啡", "下午茶", "茶歇", "coffee", "cafe", "tea", "カフェ", "コーヒー"]) {
        Some(IconName::Coffee)
    } else if has(&["午餐", "晚餐", "早餐", "早午餐", "聚餐", "饭局", "吃饭", "potluck", "lunch", "dinner", "brunch", "meal", "ランチ", "ディナー", "食事"]) {
        Some(IconName::Utensils)
    } else if has(&["聚会", "派对", "节日", "庆功", "playdate", "party", "festival", "パーティー"]) {
        Some(IconName::PartyPopper)
    } else if has(&["滑雪", "登山", "徒步", "露营", "ski", "snow", "hike", "camp", "スキー"]) {
        Some(IconName::MountainSnow)
    } else if has(&["游泳", "泳池", "swim", "pool", "水泳"]) {
        Some(IconName::WavesLadder)
    } else if has(&["跑步", "晨跑", "夜跑", "慢跑", "散步", "run", "jog", "walk", "ランニング"]) {
        Some(IconName::Footprints)
    } else if has(&["力量", "健身", "瑜伽", "拉伸", "锻炼", "训练", "gym", "workout", "fitness", "yoga", "ジム", "筋トレ"]) {
        Some(IconName::Dumbbell)
    } else if has(&["足球", "篮球", "网球", "羽毛球", "比赛", "soccer", "football", "basketball", "tennis", "match", "サッカー"]) {
        Some(IconName::Trophy)
    } else if has(&["家人", "家庭", "探望", "回家", "父母", "family", "grandparents", "home", "visit", "家族", "実家"]) {
        Some(IconName::HouseHeart)
    } else if has(&["采购", "购物", "超市", "买菜", "shop", "grocery", "buy", "買い物"]) {
        Some(IconName::ShoppingBag)
    } else if has(&["剪辑", "粗剪", "视频", "电影", "放映", "rough cut", "video", "movie", "film", "screening", "動画", "映画"]) {
        Some(IconName::Film)
    } else if has(&["摄影", "拍照", "相片", "photo", "pic", "camera", "写真"]) {
        Some(IconName::Camera)
    } else if has(&["音乐", "练琴", "演唱", "concert", "music", "piano", "音楽"]) {
        Some(IconName::Music)
    } else if has(&["理发", "剪发", "美发", "haircut", "salon", "美容院"]) {
        Some(IconName::Scissors)
    } else if has(&["邮件", "工单", "mail", "email", "inbox", "メール"]) {
        Some(IconName::Mail)
    } else if has(&["代码", "开发", "编程", "调试", "code", "coding", "dev", "debug", "開発"]) {
        Some(IconName::Code)
    } else if has(&["学习", "阅读", "课程", "读书", "文档", "归档", "study", "read", "book", "course", "class", "research", "勉強", "読書"]) {
        Some(IconName::BookOpen)
    } else if has(&["站会", "会议", "评审", "对齐", "复盘", "碰头", "讨论", "沟通", "standup", "meeting", "sync", "review", "retro", "catch-up", "ミーティング", "レビュー"]) {
        Some(IconName::Users)
    } else if has(&["交付", "方案", "客户", "项目", "里程碑", "路线图", "proposal", "deliverable", "client", "project", "roadmap", "deadline", "プロジェクト", "納品"]) {
        Some(IconName::Briefcase)
    } else {
        None
    }
}

/// 组合资源源：优先解析 Day0 专属图标，再回退到 gpui-component 默认控件内置图标。
#[derive(Clone, Copy, Debug, Default)]
pub struct Day0Assets;

impl AssetSource for Day0Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON_ASSET {
            return Ok(Some(Cow::Borrowed(APP_ICON_BYTES)));
        }
        if let Some(data) = Day0Icons.load(path)? {
            return Ok(Some(data));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = Day0Icons.list(path)?;
        for extra in Assets.list(path)? {
            if !items.contains(&extra) {
                items.push(extra);
            }
        }
        Ok(items)
    }
}

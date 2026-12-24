# Day0 设计规范与工程指南（DESIGN.md）

> 本文档沉淀 **Day0**（纯 Rust GPUI 0.3 桌面端 + Flutter & Rust FFI 移动端）在视觉、交互、动效与架构打磨中确立的**硬性红线（禁止）**、**关键避坑点（注意）**以及**可直接复用的组件与模式（复用）**。
> 后续新增功能、调整 UI 或跨端同步时，请先对照本规范执行，避免重复踩坑。

---

## 一、核心设计原则

- **macOS / Apple HIG 极简克制**：界面、图标和空间层次本身要能“说话”，文字保持最精炼的语义标签，把呼吸感与焦点留给时间块和当前时刻线。
- **物理真实与 1:1 跟手**：手势追踪、弹簧回弹、液态融接与逐位数字滚动均遵循苹果临界阻尼物理（零生硬跳变、任意时刻可中断重定向、静止 0% CPU 开销）。
- **单大脑双形态一致**：`day0-core` 作为桌面端与移动端的唯一逻辑大脑；双端共享 6 色体系、Classic（柔和）/ Solid（色块）双卡片样式、液态时间胶囊与 0ms 离线自然语言求解器。

---

## 二、禁止事项（Red Lines）

### 2.1 文案与信息呈现（严格禁止）
- **禁止冗余解释文案**：UI 布局、控件或图标本身已经表达清楚的地方，**绝不添加**引导语、解释性长句、提示副标题（如“点击此处可更换…”、“双指可缩放…”）。
- **禁止拉伸时长挤占标题或截断时间行**：
  - 禁止将拉伸时长胶囊塞进纯色块卡片标题同一行右侧（会挤压标题导致单行突然折两行、窄卡直接挡字）；
  - 禁止将 `· 2h 30m` 拼到柔和卡片顶部 `13:30 – 16:00` 同一行（窄卡会被截断为 `13:30 – 16:00 · 2h 3...`）。
  - **正确做法**：统一浮在卡片**右下角**，并按实际卡片宽、折行后正文底边 Y 与胶囊宽做双重留白校验（`resize_dur_pill_fits`：横向须 `card_w >= pill_w + 18px`，纵向须落在末行文字下方留白区），矮卡或窄列折行会盖字时直接隐去。
- **禁止默认显示农历与冗余装饰**：农历默认关闭（仅设置中手动开启），保持网格清爽留白。

### 2.2 GPUI 0.3 与 Flutter 渲染红线（严格禁止）
- **禁止依赖 GPUI `overflow_hidden()` 做圆角裁切**：GPUI 0.3 的 `overflow_hidden()` 按**矩形**裁切，不会沿父容器 `rounded(R)` 裁切满宽有底色的子元素（会导致顶部/底部出现 90° 硬直角）。
  - **正确做法**：任何贴边有 `bg(...)` 的子容器必须显式补齐匹配圆角（如外框 `rounded(16)` + `border_1()`，顶栏子容器配 `.rounded_t(px(15.0))`）；顶部 1px 高光条必须左右内缩 `5–6px` 并 `rounded(999)`。
- **禁止在同一个元素上链式混用 `.track_scroll(&handle).overflow_y_scrollbar()`**：`gpui-component` 的 `overflow_y_scrollbar()` 内部会新建私有 `ScrollHandle` 并覆写 `.id(...)`，导致外部 `handle` 永远锁死在 `(0, 0)`（程序化滚动、指针锚定密度缩放与自动滚至活跃时段全部失效）。
  - **正确做法**：内层容器写 `.id(...).size_full().overflow_y_scroll().track_scroll(&handle)`，外层 `relative()` 父容器追加 `.vertical_scrollbar(&handle)`；不同视图（如日历网格与屏幕时间轴）必须拆分独立 `ScrollHandle`。
- **禁止给 PNG 图标靠外层 `div().rounded().overflow_hidden()` 切圆角**：同样受矩形裁切限制，必须把 `.rounded(px(...)).object_fit(ObjectFit::Contain)` 直接写在 `img(...)` 上。
- **禁止在动态高度抽屉内放 `.flex_1()` 子行或父级 `.gap_*()`**：
  - 在 `h(px(156.0 * t))` 内放 `.flex_1()` 会让每帧行高被挤压重排，导致展开/收缩期间**文字剧烈抽搐**；
  - 卸载阈值过大（如 `t > 0.02`）叠加父级 `gap_2()` 会导致收缩末尾突然吞掉 `11px`，引起**整个面板跳动抽搐**。
  - **正确做法**：采用「固定内高裁切抽屉范式」（见第四节 4.3）。
- **禁止在移动端用外层 `GestureDetector(onScale...)` 直接包 `SingleChildScrollView` 做纵向密度捏合**：
  - Flutter 手势竞技场中内层垂直滚动会优先抢占纵向双指移动；
  - 禁止用 `horizontalScale / verticalScale` 比例判轴（窄横距除法放大，自然斜向捏合会误触发横向切天数）。
  - **正确做法**：使用原始多指 `Listener` + 真实像素跨度增量锁轴 + 双指落地瞬切 `NeverScrollableScrollPhysics`。
- **禁止将 `hour_height` 硬切而仅对卡片做弹簧**：切换密度时若只靠 `CardFlowAnimator` 缓动卡片、直接改 `hour_h`，网格线、整点刻度和红色当前时刻线/胶囊会瞬间跳跃，与卡片严重脱节。
- **禁止 `NumericRollBank` 滚动态与静止态混用「逐字拆分 `div`」与「整串单节点」**：GPUI `TextMeasure::measure` 会对每个独立文本节点做 `line.width.ceil()` 向上取整；若滚动期逐字拆分、停手收尾切回整串单节点，数字会在停手瞬间水平坍缩跳小（约 4–8px）。
  - **正确做法**：滚动态、不等长尾段与静止态统一复用同一套 `char_cell` 逐字符槽位，静止时仅停帧不换布局结构，保证 `0px` 位移与字宽零跳变。
- **禁止后台空转动画帧**：`window.request_animation_frame()` 或 Flutter `Ticker` 仅允许在弹簧/滚字/拖拽活跃期内驱动，动画收敛后必须自动停帧，静止时保证 0% CPU。
- **禁止 `day0-core` 引入 GUI 依赖**：`day0-core` 严禁依赖 `gpui`、`gpui-component` 或任何平台窗口 crate。

### 2.3 视觉一致性与交互红线（严格禁止）
- **禁止给拖拽目标列或列头铺珊瑚橙蒙版发光**：会与「今天」的珊瑚橙圆标撞色（像同时出现两个“今天”），破坏纯白网格留白。同列拉伸/新建保持 100% 纯白；跨天移动至非今日列时，最多仅在目标列头数字给极淡中性灰圆底（`pal.bg_pill`）。
- **禁止色块卡片拉伸热区铺满宽暗带 & 禁止柔和卡片常驻压字底线**：顶/底拉伸热区平时必须完全隐形，仅悬停到热区时居中柔和浮现一根 `22×2.5px` 圆角微抓手。
- **禁止液态胶囊与绑定卡片出现色差或黑框割裂**：
  - 纯色块卡片在按压、拖拽及液态回吸期间必须锁定为纯净 `cc.bg`（与胶囊 100% 同色，不切暗 `cc.bg_hover`，不加深色外描边）；
  - 柔和卡片拖拽期外框保持柔和 `cc.border`，杜绝深色外框与左侧 3px 彩条并排形成“双竖线”。
- **禁止柔和卡片液态桥埋入彩条右边缘**：3px 彩条内埋超过中轴线在高 DPI 舍入下会戳出彩条右侧露出 1px 90° 硬台阶（只能埋至彩条中轴线 `wall_x + 1.5`）。
- **禁止在 `CardStyle::Solid` 下用 `cc.bar` 绘制选中环/中心点**：Solid 色板中 `cc.bg == cc.bar`，选中态会完全隐身；必须改用高对比 `cc.title`。

---

## 三、注意事项（关键细节与避坑清单）

### 3.1 双卡片样式与图标显示规则
| 维度 | `CardStyle::Classic`（柔和） | `CardStyle::Solid`（色块） |
|---|---|---|
| 底色与文字 | 浅粉彩 `cc.bg` + 深色标题 `cc.title` + 次色时间 `cc.meta` | 高饱和 `cc.bg` + WCAG AAA/AA 极深墨字 `cc.title` |
| 左侧标识 | 内嵌 3px 圆角竖彩条（`cc.bar`，位于 `card_left + 3.2..6.2`） | 无竖彩条，整卡为纯色块 |
| 图标显示 | 默认纯文字；仅用户手动选定图标（`Some(key)`）时在标题前显示 | 显示 `resolve_event_icon`（`None` 自动匹配 / `Some("")` 隐藏 / `Some(key)` 指定） |
| 悬停与拖拽反馈 | 闲置悬停 `cc.bg_hover`；液态绑定期锁定 `cc.bg` + 柔边框 | 闲置悬停 `shadow_sm()` 轻浮起不暗化；拖拽期 `shadow_lg()` + 1px 内缩顶高光 |
| 液态胶囊配色 | `cc.bar` + 白字（浅色 `Slate` 特化为 `#4B5563` 保对比度） | 与卡片完全一致的 `cc.bg` + `cc.title` |

### 3.2 叠层顺序、事件冒泡与面板互斥
- **绝对定位装饰层必须先绘置底**：例如设置窗口顶栏居中标题 `div().absolute().inset_0()` 必须排在左上角三圆点之前，确保不拦截红点关闭热区。
- **嵌套交互按钮双重阻断冒泡**：如编辑浮层开始时间块内的 `< 日期 >` 按钮，必须在日期行 `on_mouse_down` 与按钮 `on_click` 上调用 `cx.stop_propagation()`，避免切日期误触展开时间盘。
- **浮层内联抽屉严格互斥**：编辑浮层中的「图标选择盘」「开始/结束时间盘」「机械时长刻度尺」同一时刻最多展开一个；点开任一个、切换快捷时长或切全天时自动收起另外两个。
- **新建草稿零闪烁无缝停留**：拖拉新建与草稿预览复用同一个 `VIRTUAL_DRAG_ID`，松手打开编辑浮层时卡片原地不消失、不跳列，输入标题/换图标/改时间/改颜色/切全天即时同步网格与全天带。
- **跨事件打开必须重置滚动数字轨道**：打开新/旧日程编辑浮层或新一次拖拽时，调用 `numeric_rolls.reset(...)`，防止上一次的旧数字滚动到新日程的初始数字。

### 3.3 液态时间胶囊与时间轴几何精度
- **三次贝塞尔桥单调不交约束**：胶囊侧切线控制柄限幅在 `<= pr * 0.72`（保证 `cp1_top.y < pill_cy < cp1_bot.y`），无论胶囊在卡片上方、齐平还是弧线斜降切入，均满足 Bernstein 凸包不自交。
- **穿壁消融防折返**：水滴接近卡片壁面进入 `gap <= 1.5 -> -4.0` 区间时通过 `enter_fade` 平滑消融，并在 `rcx >= wall_x - 1.5` 立即停止绘桥，杜绝吸收瞬间桥身反向折返。
- **弧线飞回追踪与投影降落**：释放水滴时保留原附着角（底边拉伸吸回底角），每帧通过 `retracting_key` 追踪仍在弹簧回正中的卡片边缘；触碰卡片前提前把投影降为 0，水滴深入 `absorb_point` 卡片/彩条内部后再淡出收尾。
- **时间槽整点双重避让**：左侧 `1:00..23:00` 整点刻度不仅要避让拖拽中的液态胶囊（`pill_fade`），还必须避让红色当前时刻胶囊（`now_top` 附近 `8..19px` 柔和淡隐），避免 `0:49` 压住 `1:00`。
- **桌面端密度缩放视口锚定 & 修饰键滚轮拦截**：由 `day0-grid-hour-h` 弹簧统一驱动 `hour_h`（`32–112 px/h`），活跃期内卡片 `snap_vertical = true` 与网格线、红线、红胶囊 1:1 锁帧；`Ctrl+滚轮`（及触控板捏合）通过内层 `div().on_scroll(...)` 抢先在 Bubble 阶段 `cx.stop_propagation()` 阻断默认滚动，并将缩放焦点的 `zoom_anchor_y` 精准钉死在指针所在时刻（滑块/预设则按视口 `42%` 中心锚定），掠过 `1.0×`（`62px/h`）自动轻磁吸贴齐。
- **桌面端天数跨度水平弹簧平滑变形**：`day0-grid-days-span` 弹簧连续驱动 `anim_days`（`1.0..14.0`），列头、全天通栏、竖线、日程卡与自然语言浮卡统一按 `relative(col / anim_days)` 与 `relative(1.0 / anim_days)` 像素锁帧水平舒展/收缩，进出列沿右缘 `smoothstep` 淡入淡出，窄列（`< 68px`，如 `14 天`）自动切紧凑双行列头防裁切；`Alt+滚轮` 兼容机械滚轮单格即刻步进与触控板平滑累加防连跳，并复用手机版右上角轻盈悬浮缩放胶囊（`NumericRollBank` + 边界微弹 + 自动淡隐）。

### 3.4 移动端多指手势与动效细节
- **锁轴死区与重标定**：双指移动超过 `8–10px` 死区后按像素跨度增量锁定为横向（`dSpanX > dSpanY * 1.25 && max(dx) > 36`）或纵向密度（含自然斜向捏合），锁轴瞬间重标定基准跨度以消除初始阶跃。
- **卡片零延迟跟随 & 防松手误触**：捏合与弹簧回弹期卡片 `AnimatedPositioned` 切为 `Duration.zero`；`_wasMultiTouch` 必须等到 `_activePointers.isEmpty` 才清零，防止两指先后离屏的 30ms 内误触发滚动、单指横滑切天或长按拖卡。
- **越界橡皮筋 + 临界阻尼滑停**：超出 `24–108 px/h` 用对数橡皮筋阻尼并在松手后以 `SpringSimulation(mass: 1, stiffness: 320, damping: 35.8)` 回弹；正常范围带温和微惯性滑停，掠过 `1.0×`（`62px/h`）与 `31px/h` 聚簇线给轻量触感反馈。

### 3.5 数据兼容与构建注意
- **SQLite 演进必须幂等兼容**：`CalendarEvent` 新增字段一律带 `#[serde(default)]`，`Day0Store::open_at` 启动时用幂等 `let _ = conn.execute("ALTER TABLE ... ADD COLUMN ...", []);` 迁移旧库。
- **Windows 快速编译防锁文件**：链接 `day0.exe` 前需先结束正在运行的 `day0.exe` 进程；设置 `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` 指向 Rust 内置 `rust-lld.exe`，增量编译约 `2–5s`。
- **避免 `cargo check --workspace` 跨目标缓存冲突**：桌面校验使用 `cargo build --bin day0` + `cargo test -p day0-core -p day0-ffi`；移动端校验使用 `flutter analyze` + `flutter test`。
- **无障碍动效开关**：所有自定义弹簧、滚字、级联入场与微回弹必须检查 `cx.reduce_motion()`，开启减弱动效时直接呈现终态。
- **ClipFlow 屏幕时间跨进程只读 WAL 与简洁版并行泳道约束**：
  - 严禁 Day0 对 ClipFlow 的 `chenocr.db` 发起任何写操作或独立 HTTP 轮询；首选 `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX` + `PRAGMA query_only = ON` + `busy_timeout = 5000` 直读 WAL 并发快照，仅在 Windows 遇到未检查点 `-wal` 报 `SQLITE_READONLY_RECOVERY` 时安全回退为 `SQLITE_OPEN_READ_WRITE` 并立刻 `PRAGMA query_only = ON`（仅允许建立 `-shm` 索引，严禁任何写操作）；
  - 多候选探测按优先级遍历（覆盖目录 / 环境变量 / `%LOCALAPPDATA%\ClipFlow\runtime.json` / `data-location.json` / 便携与安装目录）并逐个校验 `sr_sessions` 表存在性与 `(has_sr_sessions, MAX(end_ms), max(mtime(db), mtime(wal)))`，杜绝首个旧无表库阻断历史记录读取；
  - 缓存必须按单日增量 `HashMap<NaiveDate, Arc<ScreenTimeDayData>>` 管理，`PRAGMA data_version` 变化时仅失效 `today` 与 `today - 1d`（保留全部历史日热缓存），年视图 12 月热力卡与迷你月历活跃日集合均按 `(range, data_version, lang)` 缓存，并带 2s 错误退避防空转；
  - 屏幕时间「日视图」对齐 ClipFlow 简洁版并行泳道时间轴（支持 `折叠离开 / 全天`、`列数 4/6/8`、`合并 关/2m/5m/15m`、自动补推 `domain IS NULL` 浏览器站点、过滤截断 `git_repo` 如 `Antigrav...` 与窗口标题清洗），折叠模式下按 `2.6×` 纵向展开活跃时段并在切日时自动滚动定位，彻底避免打开历史日期落入 00:00 空白页；
  - 网格「对照」分轨严禁写死天数阈值，必须以 `avail_w = viewport_w - left_w - right_w` 实时计算的 `col_w = content_w / anim_days` 动态裁决（`>= 120px` 平滑分出 `52%/48%` 计划与真实轨；`< 120px` 自动收束为 `14px` 右缘律动色带）；
  - Day0 以插件形态托管在 `<ClipFlow>/plugins/day0/` 时，无 `portable` 标记默认沿用 `%APPDATA%\Day0\day0.db`，与独立启动共享同一份日程库且插件升级/卸载零丢数据；进程入口带 Win32 命名互斥锁防止双开。

---

## 四、可复用组件与模式清单（Reusable Catalog）

### 4.1 共享核心大脑（`crates/day0-core` — 桌面 & 移动通用）
| 模块 / API | 位置 | 能力说明 |
|---|---|---|
| `layout_all_day` / `layout_day_timed` / `layout_day_timed_adaptive` | [layout.rs](crates/day0-core/src/layout.rs) | 跨天全天排道、重叠贪心分列、聚焦折叠与移动端双向缩放动态 LOD 聚簇 |
| `snap_minutes` / `y_to_exact_minutes` / `compute_drag_create_range` / `compute_resize_top/bottom` | [layout.rs](crates/day0-core/src/layout.rs) | 15m/5m 磁吸、边界钳位与时长拉伸纯数学函数 |
| `parse_nl_schedule` + `solve_candidates` | [nlp.rs](crates/day0-core/src/nlp.rs) | 0ms 离线中/日/英自然语言日程解析、软硬约束评分与前后准备/收尾插空求解 |
| `lunar_short_label` | [lunar.rs](crates/day0-core/src/lunar.rs) | 1900–2100 本地离线农历查表 |
| `HistoryStack` / `UndoAction` | [history.rs](crates/day0-core/src/history.rs) | 100 步可分支清理撤销/重做栈 |
| `Day0Store` | [storage.rs](crates/day0-core/src/storage.rs) | SQLite WAL 存储、便携/安装双路径探测与幂等 Schema 升级 |
| `ClipFlowScreenTimeReader` + `CategoryClassifier` | [screen_time.rs](crates/day0-core/src/screen_time.rs) | 多候选严格只读 SQLite WAL 直连、简洁版并行泳道与精确时刻聚合、历史浏览器站点补推/标题清洗、`5/15/30/60m` Hindsight 分桶与高速 SQL 预聚合汇总 |

### 4.2 桌面端动效与物理原语（`crates/day0-app/src/ui/`）
| 可复用组件 / 常量 | 位置 | 适用场景与用法 |
|---|---|---|
| `SPRING_CONTROL` (320ms, d=1.0) | [motion.rs](crates/day0-app/src/ui/motion.rs) | 分段胶囊滑块、抽屉展开/收起、胶囊宽幅变形、时间轴密度缩放（零过冲首选） |
| `SPRING_OVER` (220ms, d=1.0) | [motion.rs](crates/day0-app/src/ui/motion.rs) | 轻浮微胶囊显隐、刻度尺游标、悬停底条快速跟手 |
| `SPRING_REEL` (380ms, d=0.96) | [motion.rs](crates/day0-app/src/ui/motion.rs) | 原地生长菜单、浮层入场、刻度尺本体展开 |
| `SPRING_PANEL` (360ms, d=1.0) | [motion.rs](crates/day0-app/src/ui/motion.rs) | 侧栏、待办抽屉、议程速览面板展开收起 |
| `NumericRollBank` + `estimate_pill_width` | [motion.rs](crates/day0-app/src/ui/motion.rs) | **Apple `.numericText()` 逐位滚动引擎**：任意动态数字（时长胶囊、液态时刻、浮层大号时间、待办计数）直接调用 `.render(key, text, val, ...)`，自动方向差分滚动 + 前缀锁定 + 静止零开销 |
| `smoothstep` / `glide` / `cascade_in` / `card_nudge_y` / `row_wave_y` | [motion.rs](crates/day0-app/src/ui/motion.rs) | 浮层分区错峰级联入场、切选项微回弹、菜单行波浪 |
| `CardFlowAnimator` + `rebalance_preferred_right` | [liquid_pill.rs](crates/day0-app/src/ui/liquid_pill.rs) | 重叠卡片 4 自由度临界阻尼弹簧避让（支持 `snap_vertical` 与密度弹簧锁帧） |
| `LiquidPillState` + `CardEdgeGeom` + `render_liquid_pill_overlay` | [liquid_pill.rs](crates/day0-app/src/ui/liquid_pill.rs) | G1 三次贝塞尔液态桥、可中断弹射与实时追踪弧线融没胶囊 |
| `BoundsTracker` | [drag.rs](crates/day0-app/src/ui/drag.rs) | 基于 `gpui::canvas` `prepaint` 的零成本绝对坐标采集器，用于任意拖拽/锚点浮层定位 |
| `APP_ICON_ASSET` + Win32 `day0.ico` | [assets.rs](crates/day0-app/src/assets.rs) / [build.rs](crates/day0-app/build.rs) | macOS Liquid Glass 超椭圆图标（内置透明 PNG 供 UI 渲染 + EXE/任务栏资源 ID 1） |
| `render_onboarding_overlay` / `replay_onboarding` | [onboarding.rs](crates/day0-app/src/ui/onboarding.rs) | 首次启动落日极光幕布 + `EvenOdd` 超椭圆传送门、斜视 3D 移轴柔焦实时联动背景（随主题/卡片/天数/议程丝滑变形）与三步新手引导（支持设置页重播） |
| `ScreenTimeRuntime` + `render_st_day_lanes` + `render_st_block_card` | [screen_time.rs](crates/day0-app/src/ui/screen_time.rs) | 按日增量 `Arc` 缓存、简洁版并行泳道日视图（折叠离开/列数/合并/自动定位）、Hindsight 周/月/年三视图、网格「对照」右轨、磨砂详情浮卡与一键「转为日程」 |

### 4.3 桌面端标准 UI 范式（直接复制结构即可）
1. **固定内高零抽搐抽屉（已复用于时间盘 & 图标盘）**：
   ```rust
   // 父容器不设 gap；8px 间距包在固定内高里；使用临界阻尼 SPRING_CONTROL
   if drawer_t > 0.003 {
       div()
           .w_full()
           .h(px(TOTAL_H * drawer_t)) // 外框纯裁切，0..TOTAL_H
           .overflow_hidden()
           .child(
               div()
                   .relative()
                   .top(px((drawer_t - 1.0) * 8.0))
                   .w_full()
                   .h(px(TOTAL_H))    // 内框永远固定像素高度，子行全部固定 h(px(..)) 禁用 flex_1
                   .pt(px(8.0))
                   .opacity(smoothstep(0.0, 0.58, drawer_t))
                   .child(fixed_inner_panel),
           )
   }
   ```
2. **滚动数字 + 弹簧自适应宽幅微胶囊（已复用于卡片右下角时长 & 浮层右上时长）**：
   - `target_w = estimate_pill_width(&text, font_size, pad_x)` → `spring(w_id, target_w, SPRING_CONTROL, window, cx)`；
   - 外壳固定锚点（如 `.right(px(5.5)).bottom(px(4.5))`）+ `.w(px(anim_w)).overflow_hidden()`；
   - 内部直接塞 `self.numeric_rolls.render(...)`。
3. **无干扰悬停居中微抓手（已复用于双样式卡片顶/底拉伸热区）**：
   - 隐形全宽热区加 `.group("ev-res-bot")`；
   - 内部居中 `22×2.5px` 圆角条设 `.opacity(0.0).group_hover("ev-res-bot", |s| s.opacity(1.0))`。

### 4.4 视觉资产与多语言（`crates/day0-app/src/`）
- **色板**：[palette.rs](crates/day0-app/src/palette.rs) — `Day0Palette::for_mode(dark)`、`card_styled(color, dark, style)`、`liquid_pill_colors(color, dark, style)`。
- **图标体系**：[assets.rs](crates/day0-app/src/assets.rs) — `Day0Icons` 按需静态嵌入宏、`EVENT_ICON_CATALOG`（24 枚 6×4 精选图标）、`event_icon_by_key`、`resolve_event_icon`、`infer_event_icon`。
- **双语文案**：[i18n.rs](crates/day0-app/src/ui/i18n.rs) — `UiText::of(lang)`（简体中文 / 日本語，严格极简词条）。

### 4.5 移动端可复用模块（`mobile/lib/`）
- **FFI 桥接**：[day0_bridge.dart](mobile/lib/bridge/day0_bridge.dart) — 直接调用 `libday0_ffi.so` 执行布局、存储、农历与 NLP 求解。
- **原始多指双向捏合引擎**：[timeline_view.dart](mobile/lib/views/timeline_view.dart) — `_onRawPointerDown/Move/UpOrCancel` + `_applyDensityRubberBand` + `_animateHourHeightTo`（可复用于任何可滚动双轴缩放视图）。
- **液态时间胶囊画笔**：[liquid_time_pill.dart](mobile/lib/views/liquid_time_pill.dart) — `LiquidTimePillPainter` 与 `LiquidPillFrame`。
- **可中断三段式底卡 & 机械刻度尺**：[peek_detail_sheet.dart](mobile/lib/sheets/peek_detail_sheet.dart)（1:1 拖拽 + 橡皮筋）、[composer_sheet.dart](mobile/lib/sheets/composer_sheet.dart)（渐隐时间滚轮 + 5m 触感机械刻度尺）。

---

## 五、通用界面与产品设计准则（UI Craft Checklist）

> 适用于 Day0 全部页面、设置、浮层、图表及未来衍生 Web/客户端界面的通用产品设计标准。新增或评审任何界面前，须逐条自检并做减法。

### 5.1 文案（Text）
- **删尽非必要文字**：凡是用户不看也能完成操作的文字一律删除；不要过度解释，尤其避免随处堆砌副标签（sublabels）。
- **单一客户术语**：只用用户能直接理解的词，同一概念在所有界面只保留唯一术语；严禁将代码结构、技术实现细节或内部术语泄露到 UI。
- **次要解释收进 Tooltip**：有帮助但非必读的说明放进悬停提示（tooltip），绝不直接铺在页面上当副标题或文字墙。
- **单页事实不重复**：同一项信息在单个页面上只展示一次。
- **输入框单标签原则**：表单输入框只保留 1 个标签，除展示错误码/报错信息外，不额外添加副标签。
- **直白写实，拒绝花哨**：使用平实字面文案，禁止口号式标语、卖萌标题或「是 X，而非 Y（X, not Y）」句式。
- **按钮直指动作**：按钮直接写明具体动作（如「创建日程」而非模糊的「提交」）。
- **禁用视觉噪音型排版**：不使用眉标（eyebrow labels）、补零编号（`01`、`02`）或全大写英文（ALL CAPS）。
- **禁用分隔符拼接词组**：禁止用 `word · word`、`a | b` 等分隔符硬拼词组，改用贴合内容关系的版面间距与布局表达层级。

### 5.2 极简克制（Less UI）
- **最小化界面元素**：在合理前提下尽可能精简，避免页面拥挤或用文字与控件轰炸用户。
- **剔除低价值数据**：删除用户无法据此采取行动的冗余计数、时间戳、KPI 瓷砖或占比进度条。
- **最少边框、绝不嵌套**：尽量减少描边/边框数量，严禁边框套边框。
- **禁用彩色左边框做装饰**：通用卡片、面板、提示条严禁使用彩色左边框点缀（注：Day0 日程块 `CardStyle::Classic` 内部 3px 圆角竖条属**日历分类语义标识**，不视为装饰，仅限日程卡本身）。
- **徽章仅用于必须注意的异常**：Badge 只在需要用户立刻留意的异常/状态偏离时出现，不用于默认状态或普通元数据。
- **色彩只承载语义**：颜色仅用于传达分类、状态或焦点含义，不做无意义染色。
- **零无意义特效**：禁用无语义发光（glows）、花哨渐变、脉冲闪烁圆点与纯装饰图标。
- **禁用 `IconSparkles`**：严禁滥用星星/魔法棒图标，必须挑选与实际功能语义匹配的图标。
- **隐藏不适用区块**：当前上下文无关的区块直接隐藏；仅当用户能直接补充缺失数据时，才展示带行动按钮（CTA）的空状态。

### 5.3 布局（Layout）
- **亲密性原则（Proximity）**：相关联的元素彼此靠近，不同分组间用明显更大的间距形成自然视觉停顿。
- **控件紧贴作用对象**：每个操作控件紧邻它所改变的内容摆放。
- **首屏优先与窄宽校验**：确保核心内容在 14 英寸笔记本首屏（above the fold）完整呈现，并同步检查窄窗口宽度下的排布。
- **单一视觉主焦点**：每个视图只确立一个主导元素，避免多中心抢焦点。
- **共享容器、用满有效宽度**：复用统一的页面容器；在容器内优先用足可用宽度再换行或截断，不给文本乱加额外 `max-width` 人为收窄。
- **精准对齐、同级等尺**：元素严格对齐基线与边线，同级兄弟控件保持一致尺寸。
- **零布局抖动（No Layout Shift）**：为加载态、悬停态与选中态预先保留空间；**严禁在选中态切换字重（font-weight）**导致同行宽度跳动。

### 5.4 交互行为（Behavior）
- **整行可点、先于悬停可感知**：列表/菜单整行响应点击，且在鼠标悬停前就提供清晰可识别的交互线索。
- **先给摘要、长列表收折**：优先展示精炼摘要，过长列表采用「展开更多（Show more）」截断控制密度。
- **单一匹配骨架屏**：加载态只使用一套与终态布局一致的骨架屏；禁止多层骨架串联，也禁止加载中闪现空状态。
- **单视图仅一个实心主按钮**：每个视图最多保留一个填充色主按钮（Primary Button），明确唯一首要行动。
- **严禁弹窗套弹窗**：绝不在模态窗之上再叠模态窗，改用内联展开、抽屉替换或独立机制。
- **状态可复原 / 可分享**：Web 视图将 Tab 与筛选条件同步至 URL 以支持分享与刷新保留；Day0 原生端对应持久化当前视图、筛选与面板状态，重启无缝复原。

### 5.5 一致性（Consistency）
- **复用组件、全站同步**：优先复用现有标准组件，任何一处视觉或交互改动同步落到所有同类兄弟页面。
- **简洁但不寡淡**：页面保持克制，但需确立一个强有力的视觉锚点。
- **品牌/集成优先用 Logo**：涉及品牌、第三方依赖或外部集成时，能用清晰 Logo 就不堆砌文字。
- **等宽字体严格受限**：仅对字面机器文本（代码、命令、ID）及既定按钮/徽章主题使用等宽字体；下拉菜单与选项列表统一使用正文字体。
- **图表克制清晰**：折线/趋势图采用直线段与方形标记，且始终显式标出孤立数据点。

### 5.6 设计与迭代流程（Paper / Figma / Subframe & Process）
- **大改版先出 3 套异构方案**：遇到大型改版时，先在设计工具中画出约 3 套结构各异的方案，等待确认选型后再动手编码。
- **参考行业标杆**：动手前主动研究 Mobbin 或同级优秀产品的最佳实践与细节。
- **交付前自审再做减法**：展示或交付界面前先站在用户视角批判自检，并再删去一批可省元素。
- **删 UI 必清僵尸代码**：移除任何 UI 元素时，同步清理其背后已废弃的数据管道、状态字段与死代码。

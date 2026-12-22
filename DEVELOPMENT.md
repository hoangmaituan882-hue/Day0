# Day0 开发文档

> **Day0** 是一款纯 Rust + GPU 渲染的极简多日时间块日历与待办桌面工作台（基于 `GPUI 0.3.0` + `gpui-component 1.1.0`），既可作为独立单二进制桌面软件使用，也可通过 GitHub Releases 作为 **ClipFlow 插件商店**的官方伴侣插件按需拉取安装。

---

## 1. 产品定位与设计原则

- **零 WebView2、纯原生 GPU 渲染**：Windows 上基于 Direct3D 11 + DirectWrite 渲染，追求高刷丝滑、低常驻开销与快速启动。
- **极简克制的视觉语言**：对齐现代 macOS 日历（Apple Calendar / Notion Calendar）的留白与层次感；**默认不显示农历与冗余装饰**，把视觉焦点完全留给时间块与当前时刻线。
- **日历与待办一体闭环**：多日时间块网格（1 / 3 / 5 / 7 / 8 / 14 天自由切换）、跨天全天通栏、右侧待办抽屉一键排期，勾选状态双向同步。
- **独立与伴侣双形态**：独立运行时开箱即用；放入 ClipFlow 插件目录时自动启用便携数据模式，不增加 ClipFlow 主包体积与空闲内存。

---

## 2. 技术栈与工具链版本

| 层级 | 技术选型 | 版本 / 说明 |
|---|---|---|
| 编程语言 | Rust (`edition = "2024"`) | 通过 `rust-toolchain.toml` 独立锁定 **`1.100.1`**（不干扰全局其他项目） |
| 图形与窗口引擎 | `gpui` + `gpui_platform` | `=0.3.0`（Windows Direct3D 11 + DirectWrite） |
| 物理动效与基础层 | `gpui-base` | `1.1.0`（提供 `spring` 物理弹簧、`MotionTokens`、`Root` 等） |
| 桌面组件库 | `gpui-component` | `1.1.0`（`TitleBar`、`Input`、`Slider`、`Button`、明暗主题体系） |
| 图标资源 | `gpui-kit-assets` | `1.1.0`（按需 `icon_assets!` 宏静态嵌入，仅打包实际用到的图标） |
| 本地数据库 | `rusqlite` | `0.32`（`bundled` 静态链接 SQLite，WAL 模式） |
| 日期时间 | `chrono` | `0.4`（本地日期与时刻计算） |
| 链接器加速 | Rust 内置 `rust-lld.exe` | 稳定版 Rust 零额外安装，增量链接约 `~0.8s` |

---

## 3. Cargo Workspace 架构与目录结构

项目采用精简 **2-crate Cargo Workspace**，将「纯数据与排版大脑」和「GPU 图形界面壳」彻底解耦：

```text
day0/
├── Cargo.toml                    # Workspace 根配置、共享依赖、dev/release Profile
├── rust-toolchain.toml           # 独立锁定 Rust 1.100.1 (minimal)
├── .cargo/
│   └── config.toml               # 默认 jobs = 8（适配多核且避免页面文件爆内存）
├── dev.ps1                       # 极速热重启开发脚本（监听 crates/ 自动编译并换窗）
├── README.md                     # 项目简介与快速上手
├── DEVELOPMENT.md                # 本开发文档
└── crates/
    ├── day0-core/                # 【大脑层】零 GUI 依赖，单测毫秒级运行
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs            # 模块导出
    │       ├── model.rs          # CalendarEvent / TodoItem / CalendarColor / Recurrence / AppPrefs
    │       ├── history.rs        # 100 步撤销/重做栈 (UndoAction / HistoryStack) + 单元测试
    │       ├── layout.rs         # 全天跨天排道 + 重叠分列 + 聚焦折叠 + 拖拽磁吸纯数学函数 + 单元测试
    │       └── storage.rs        # SQLite (WAL) 初始化、首启示例种子、事件/待办/偏好 CRUD
    └── day0-app/                 # 【界面层】GPUI + gpui-component 桌面端二进制 (day0.exe)
        ├── Cargo.toml
        └── src/
            ├── main.rs           # 进程入口、Day0Assets 注册、窗口创建与 QuitMode
            ├── assets.rs         # 按需静态图标打包 (Day0Icons + Assets 回退)
            ├── palette.rs        # 明/暗双主题精准色板与 6 套柔和粉彩卡片色系
            └── ui/
                ├── mod.rs        # 子模块汇总导出
                ├── app.rs        # Day0App 主工作台、全局快捷键、撤销/重做、60fps 拖拽与边缘滚屏引擎
                ├── drag.rs       # BoundsTracker (gpui::canvas 坐标采集) 与 DragSession 状态机
                ├── grid.rs       # 多日时间块网格、全天通栏拖拽/拉伸、实时时间标尺与预览卡
                ├── sidebar.rs    # 左侧迷你月历、色系过滤与快捷键提示
                ├── todo_drawer.rs# 右侧待办抽屉、直拖排期与悬浮幽灵卡
                ├── agenda.rs     # 议程列表视图
                ├── popover.rs    # 贴靠卡片旁的轻浮层编辑卡 (Anchored Popover，自动避让边界)
                └── editor.rs     # EventDraft 日程新建/编辑草稿状态与时间步进辅助
```

### 分层依赖规则
- **`day0-core`** 严格禁止引入 `gpui`、`gpui-component` 或任何平台窗口依赖，确保核心逻辑可独立测试、改 UI 时零重编。
- **`day0-app`** 仅通过 `day0_core::*` 调用模型、排版/磁吸数学、撤销栈与存储；所有鼠标坐标映射与手势交互集中收口在 `ui/drag.rs` + `ui/app.rs` + `ui/grid.rs`。

---

## 4. 数据存储与 SQLite Schema

### 4.1 数据库文件定位优先级（`day0-core/src/storage.rs`）
1. 环境变量 `DAY0_DATA_DIR`（若设置，则使用 `<DAY0_DATA_DIR>/day0.db`，便于隔离测试与调试）；
2. **便携 / ClipFlow 插件托管模式**：若 `day0.exe` 同级目录存在 `manifest.json` 或 `day0.db`，优先读写同级 `day0.db`（实现插件目录自包含与更新保配置）；
3. **独立安装模式**：默认存放于 `%APPDATA%\Day0\day0.db`。

### 4.2 数据表结构（WAL 模式）
- **`events`**：存储全天跨天事件、定时时间块与 Todo 排期块
  - 主键 `id TEXT`、`title`、`notes`
  - 日期与时段：`start_date` / `end_date`（`YYYY-MM-DD`）、`all_day`（0/1）、`start_min` / `end_min`（`0..=1440`）
  - 展示与规则：`color`（`mint | amber | lavender | coral | sky | slate`）、`recurrence`（`none | daily | weekdays | weekly | monthly`）
  - 联动与折叠：`todo_id TEXT`、`completed`（0/1）、`secondary`（0/1，开启「聚焦折叠」时合并为灰色汇总块）
- **`todos`**：独立待办清单
  - `id`、`title`、`notes`、`due_date`、`priority`（0..2）、`color`、`completed`、`scheduled_event_id`（与 `events` 双向同步勾选态）、`created_at_ms`
- **`kv`**：键值存储
  - `prefs`：序列化后的 `AppPrefs`（可见天数、小时行高缩放、左右侧栏开关、视图模式、明暗主题、聚焦折叠开关）
  - `seeded_v1`：首启示例数据标记（仅首次空库种入，不覆盖用户后续修改）

---

## 5. 核心布局与视觉系统

### 5.1 核心排版算法（`day0-core/src/layout.rs`）
- **跨天全天通栏（`layout_all_day`）**：
  - 将可见日期窗口内的全天事件裁剪到 `[first, last]`，按起始列升序、跨度降序贪心分配水平通道（`lane`），输出 `col_start`、`col_span`、`total_days` 与左右截断标记。
- **单日重叠自动分列（`layout_day_timed` + `assign_overlap_columns`）**：
  - 按重复规则展开命中当日的定时日程；
  - 开启 `focus_mask`（顶栏眼睛图标）时，自动把间隔 ≤ 30 分钟的次要日程聚合为 `GridBlockKind::Cluster` 灰色汇总块（展示事件数、起止时段与总时长）；
  - 使用区间连通分量贪心分列，将重叠卡片切分为等宽子列（`sub_col / sub_cols`），互不遮挡且不浪费宽度。

### 5.2 视觉色板与动效（`palette.rs` & `ui/app.rs`）
- **明/暗双主题**：浅色底采用纯白 `#FFFFFF` 画布 + `#FAFAFA` 顶栏 + `#EEEFF3` 极细网格线；暗色底采用 `#16171A` 阶梯深色表面。
- **卡片视觉规范**：柔和粉彩底色 + 左侧 **`3.5px` 饱和色条** + `6px` 圆角；高度 `< 36px` 的短日程自动切为单行紧凑模式，长日程展示时间段 + 加粗标题 + 重复角标（`Repeat2`）+ Todo 勾选圆框。
- **高亮锚点**：当日日期头采用珊瑚橙圆标 `#F26B1D`；实时当前时间采用鲜红圆角胶囊 `#EA3C48` + `2px` 横贯线（每 30 秒低功耗刷新）。
- **物理弹簧动效**：左侧迷你月历栏（`0 ↔ 228px`）、右侧待办抽屉（`0 ↔ 296px`）、居中双视图胶囊底托均使用 `gpui_base::spring` 配合 `cx.theme().motion_tokens()` 驱动。

---

## 6. 极速开发工作流与编译优化

### 6.1 常用命令

```powershell
# 进入项目目录
cd "e:\123pan\AI xianmu\2030\jtieban\day0"

# 1. 推荐：启动 UI 极速热重启调试（监听 crates/ 下 .rs 保存，约 2 秒自动重编并刷新窗口）
.\dev.ps1

# 2. 单次极速开发构建并启动窗口
.\dev.ps1 -Once

# 3. 仅运行纯逻辑核心单元测试（零 GUI 依赖，约 1.5 秒完成）
cargo test -p day0-core

# 4. 构建发版用 Release 单二进制（开启 opt-level=3 + thin LTO + strip，输出 target/release/day0.exe）
cargo build --release --bin day0
```

### 6.2 为什么能做到 ~2 秒增量刷新 UI
1. **Profile 分离（`Cargo.toml`）**：`[profile.dev]` 对自研代码关闭优化与 PDB 生成（`opt-level = 0`、`debug = 0`、`incremental = true`），而 `[profile.dev.package."*"]` 对 `gpui` / `gpui-component` / `rusqlite` 开启 `opt-level = 2`（一次缓存，运行期满帧）。
2. **`rust-lld` 极速链接（`dev.ps1`）**：自动读取 `rustc --print sysroot` 挂载内置 `rust-lld.exe`，绕开较慢的 MSVC `link.exe`。
3. **8 并发默认配置（`.cargo/config.toml`）**：`jobs = 8` 充分释放多核性能，同时避免默认 32 并发触发 Windows 页面文件不足（`os error 1455`）。
4. **按需图标资源（`assets.rs`）**：用 `icon_assets!` 替代 `AllAssets`，避免打包 1600+ 未用 SVG。

---

## 7. GPUI 0.3.0 / `gpui-component 1.1.0` 关键开发约定与避坑

后续在本仓库继续开发时，务必遵守以下已验证约定：

1. **窗口打开必须 `.await`**：`gpui 0.3.0` 的 `cx.open_window(...)` 返回异步 `Task`，丢弃返回值会导致进程空转无窗口；且应用必须配置 `.with_quit_mode(QuitMode::LastWindowClosed)` 防止关窗残留后台进程。
2. **滚动绑定顺序**：给 `div()` 挂 `ScrollHandle` 时，必须先 `.id(...)` → `.track_scroll(&handle)` → 再 `.overflow_y_scrollbar()`（`Scrollable<E>` 包装后没有 `.track_scroll` 方法）。
3. **可点击元素与 `ElementId`**：`.on_click(...)` 必须作用在带有 `.id(...)` 的同一个 `Stateful<Div>` 上；元组 ID 需使用 `(&str, usize)`（不支持 `(&str, &str)`）。
4. **避免迭代器闭包捕获 `&mut Context<Self>`**：在渲染列表子项且内部调用 `cx.listener(...)` 时，子渲染函数应返回 `AnyElement` 并通过 `for` 循环收集为 `Vec<AnyElement>`，避免 `FnMut` 生命周期报错。
5. **新增图标必须同步登记**：`Day0Assets` 仅内嵌 `Day0Icons` 列表与组件默认图标；新增使用任何 `gpui_kit_assets::IconName::*` 图标时，必须同步添加到 `crates/day0-app/src/assets.rs` 的 `icon_assets!` 宏中，否则界面会静默留白。
6. **避免盲目修改系统全局工具链**：`day0` 依赖 `rust-toolchain.toml` 锁定的 `1.100.1`，与 ClipFlow 主仓工具链互不干扰。
7. **浮层与下拉菜单必须显式 `.occlude()`**：GPUI 中 `absolute()` 定位的浮层默认不阻断后方兄弟节点的命中测试（`HitboxBehavior::Normal`）；所有下拉菜单、编辑浮层及其全屏透明背景层都必须加 `.occlude()`，防止点击穿透到下方的日历时间网格；拖拽激活期间同样挂全屏 `.occlude()` 捕获层锁定指针样式并避免子控件拦截移动事件。
8. **`TitleBar` 内的自定义可点控件必须加 `.occlude()` 与 `window.prevent_default()`**：Windows 上 `TitleBar` 内层挂了 `WindowControlArea::Drag`（命中返回 `HTCAPTION`），未加 `.occlude()` 的普通 `div` 点击会被 Windows 标题栏拖拽循环吞掉松手事件导致 `on_click` 不触发。

---

## 8. 内置快捷键一览

| 快捷键 | 功能 |
|---|---|
| `Ctrl + Z` | 撤销上一次拖拽 / 拉伸 / 新建 / 编辑 / 删除 / 排期操作（最多 100 步） |
| `Ctrl + Shift + Z` / `Ctrl + Y` | 重做已撤销的操作 |
| `Alt`（拖拽期间按住） | 临时切为 **5 分钟精细磁吸**（默认 15 分钟） |
| `N` | 新建日程 |
| `T` | 回到今天 |
| `←` / `→` | 向前 / 向后翻页 |
| `1` / `3` / `5` / `7` / `8` | 切换多日视图天数 |
| `[` | 展开 / 收起左侧迷你月历与分类栏 |
| `]` | 展开 / 收起右侧待办清单抽屉 |
| `Ctrl + D` | 切换浅色 / 深色主题 |
| `Esc` / 鼠标右键 | 取消正在进行的拖拽，或关闭编辑浮层 / 下拉菜单 |

### 直接操纵手势一览（苹果日历语义）

| 区域 | 手势 | 效果 |
|---|---|---|
| 空白时段 | 单击（位移 `< 4px`） | 选中该日期并收起浮层，不误弹新建窗 |
| 空白时段 | 双击 | 立即在该时刻创建 1 小时日程并在旁弹出轻浮层 |
| 空白时段 | 按住上下拖拉（`≥ 4px`） | 双向实时生长自定义时长预览块，松手即弹轻浮层 |
| 定时日程卡 | 单击 / 按住拖拽 | 单击在旁弹出轻浮层编辑；拖拽支持同日换时、跨列换天与边缘自动滚屏 |
| 定时日程卡顶/底边 | 上下拖拽热区 | 实时调整开始或结束时间（最小时长 15 分钟），左侧时间轴同步亮起起止小标尺 |
| 全天跨天胶囊 | 左右拖拽 / 右缘拉伸 | 整条跨天移动或拉伸增减持续天数 |
| 右侧未排期待办卡 | 按住拖入左侧网格 | 悬浮芯片进入网格后实时变形为 1 小时时间块预览，松手即排期并双向同步勾选态 |

---

## 9. ClipFlow 插件商店发布与接入规范

`Day0` 发布为 ClipFlow 官方插件（对应 ClipFlow `src-tauri/src/plugins/mod.rs`）时遵循统一约定：

- **独立 GitHub 仓库**：如 `hoangmaituan882-hue/day0`，根目录提供 `plugin.json`（声明 `id`、`version`、`repo`、`exeName`、`techStack`、`memoryFootprint`、`description`、`assetName`、`downloadUrl`、`sizeBytes`、`sha256`）。
- **GitHub Releases 产物**：上传 `day0-windows-x86_64.zip`（含 `day0.exe`）与 `SHA256SUMS.txt`；ClipFlow 插件商店会自动通过 GitHub Releases API + jsDelivr `plugin.json` 回退拉取最新版本、校验 SHA-256 并安全解压到 `<ClipFlow数据目录>/plugins/day0/`。
- **零数据覆盖**：解压升级时保留目录内的 `day0.db` 与用户配置。

---

## 10. 迭代路线图

- **近期（直接操作手感全面对齐 Apple Calendar / Notion Calendar）— ✅ 已完成**
  - ✅ **阶段 1**：`day0-core` 新增 `history.rs` 撤销/重做栈（`Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` + 顶栏按钮）；拆分 `day0-app/src/ui/*` 子模块并通过 `gpui::canvas`（`BoundsTracker`）采集精确网格坐标。
  - ✅ **阶段 2**：鼠标直接拖拽卡片换时间与跨天（4px 死区、锚点保持、15m 磁吸、`Alt` 5m 微调、原位 30% 残影、目标列头高亮、左侧时间轴目标标尺、60fps 边缘自动滚动）+ 顶/底边拉伸改时长（兼容重复日程）。
  - ✅ **阶段 3**：苹果日历空白时段手势（双击建 1 小时 / 按住拖拉建自定义时长 / 单击静默选日）+ 卡片旁轻浮层编辑卡（自动左右翻转与视口钳制 + 弹簧入场）。
  - ✅ **阶段 4**：全天胶囊跨天拖拽与右边缘拉伸天数 + 右侧 Todo 卡片直接拖入时间网格落块排期。
- **中期（桌面常驻与 ClipFlow 深度联动）**
  - 单实例防多开 + Windows 系统托盘常驻 + 全局快捷键三态呼出（集成至 ClipFlow 插件快捷键设置）；
  - 可选本地 `127.0.0.1` + Token + SSE 伴侣接口，将下一场日程与待办提醒实时推入 ClipFlow 灵动岛；
  - 重复日程单次例外编辑、`.ics` 导入导出与系统提醒通知。

<div align="center">
  <img src="./assets/day0_icon_1024.png" width="112" height="112" alt="Day0" />
  <h1>Day0</h1>
  <p><strong>极简本地优先日历与待办工作台 · Minimalist Local-First Calendar &amp; Todo Workspace</strong></p>
  <p>
    纯 Rust GPU 原生桌面端（GPUI 0.3）与跨平台移动端（Flutter + Rust FFI）共享同一套核心大脑，<br/>
    既可作为极轻独立的桌面/移动日历使用，也支持作为官方伴侣插件联动 <a href="https://github.com/hoangmaituan882-hue/ClipFlow">ClipFlow</a>。
  </p>
  <p>
    <img src="https://img.shields.io/badge/Rust-2024%20%7C%20GPUI%200.3-F97316?style=flat-square&logo=rust&logoColor=white" alt="Rust GPUI 0.3" />
    <img src="https://img.shields.io/badge/Flutter-Android%20%26%20iOS%20FFI-0EA5E9?style=flat-square&logo=flutter&logoColor=white" alt="Flutter FFI" />
    <img src="https://img.shields.io/badge/Storage-SQLite%20WAL%20Local--First-10B981?style=flat-square&logo=sqlite&logoColor=white" alt="SQLite WAL" />
    <img src="https://img.shields.io/badge/License-GPL--3.0-6366F1?style=flat-square" alt="GPL-3.0" />
  </p>
</div>

---

## 核心特性 / Highlights

### 1. 双向物理弹簧缩放与丝滑视图切换
- **水平视图跨度平滑形变**：点击 `1 / 3 / 5 / 7 / 8 / 14 天`、按数字键或使用 `Alt + 滚轮` 时，列头、全天通栏条、分割线与日程卡片以统一临界阻尼弹簧同步水平舒展/收缩，出入列沿右缘自然淡入淡出，随时可中断重定向；窄列（如 `14 天`）自动切紧凑双行列头防裁切。
- **指针锚定显示密度缩放**：桌面端按住 `Ctrl + 滚轮`（或精密触控板双指捏合）可在 `32–112 px/h`（`0.5× ~ 1.8×`）范围内平滑缩放，死死锚定鼠标指针所在时刻不漂移，掠过标准密度 `1.0×` 自动轻磁吸贴齐；右上角浮现复刻自移动端的轻盈数字滚动 HUD 胶囊。
- **移动端原始多指双向捏合**：纵向双指缩放并动态合并/拆开密集灰色聚簇卡片（`layout_day_timed_adaptive`），横向双指在 `1–7 天` 间带触感回弹切换，滚动自动收隐悬浮玻璃底栏。

### 2. 液态时间胶囊与苹果日历级直觉操作
- **无缝拖拽与创建**：空白处双击即建 1 小时，按住拖拉自定义时长，松手后卡片原地停留同步浮层编辑；拖拽卡片移动/跨天或拉伸顶底边缘（按住 `Alt` 解锁 5 分钟精细微调）。
- **G1 连续液态时间胶囊**：拖拽与调时期间，左侧液态胶囊从卡片边缘平滑弹射、以三次贝塞尔液态桥无缝融接，松手沿立体弧线飞回卡片吸收，并辅以 Apple `.numericText()` 风格逐位滚动数字与右下角零遮挡时长胶囊。
- **4 自由度冲突弹簧避让**：重叠日程自动优雅分列，`CardFlowAnimator` 实时驱动相邻卡片弹簧让位，静止时 0% CPU 开销。

### 3. 0ms 离线自然语言排程
- 按 `Ctrl + K` 或点击工具栏 `+`，输入中文 / 日语 / 英语自然语言（如「明晚 7 点左右健身 1 小时，提前 30 分钟准备」），本地 0ms 解析时间、时长、重复、软硬约束与前后缓冲，在主时间轴上以绿/琥珀/珊瑚候选块直接落位。

### 4. 双卡片视觉体系、多视图与斜视 3D 引导
- **柔和 / 色块双卡片风格**：设置中一键切换 **Classic（柔和粉彩 + 3px 圆角竖条）** 与 **Solid（高饱和纯色块 + 24 枚精选场景图标自动匹配/手选）**，同步适配浅色 / 深色主题与简体中文 / 日本語双语界面。
- **多视图与专注工作流**：桌面端支持网格视图、极简留白议程速览面板、全天跨天条拖拽、聚焦折叠次要日程、右侧待办抽屉拖入排期与可选 1900–2100 离线农历；移动端额外提供双列 Bento 周网格与三段式可中断详情底卡。
- **开场传送门与斜视 3D 实时预览引导**：首次启动播放落日极光超椭圆传送门动画，定制页面自带 2.5D 斜视移轴柔焦实时联动背景（随主题、卡片风格、天数与视图实时形变，支持在设置页随时重播）。

### 5. ClipFlow 屏幕时间原生联动与对照复盘
- **只读 SQLite WAL 零开销直连**：自动发现本机 ClipFlow 数据目录（支持环境变量、`runtime.json` 指针与活跃度探测），以只读 WAL 模式读取屏幕时间会话、分类规则与真实应用图标，无需额外后台服务或 HTTP 守护进程。
- **网格「对照」双轨模式**：在日历网格点击「对照」，按当前列宽平滑分出左侧规划日程与右侧真实时间轨迹（含宽屏 7 天视图直接左右对照，超窄列自动收束为右缘律动色带）。
- **独立「屏幕时间」四视图**：顶栏中央三态切换（网格 / 议程 / 屏幕时间），内置 **日 / 周 / 月 / 年** 四视图与 `5m / 15m / 30m / 1h` 粒度切换，点击任意轨迹块弹出分类占比与浏览器子域名详情浮卡，支持一键「转为日程」。

### 6. 本地优先、零云端依赖
- 所有日程、待办与偏好均存储于本地 SQLite WAL 数据库（独立运行与作为 ClipFlow 插件启动共享同一份个人数据，进程级单实例前置聚焦），内置 100 步可分支撤销/重做栈（`Ctrl + Z` / `Ctrl + Shift + Z`）。

---

## 桌面端常用快捷键 / Keyboard & Wheel Shortcuts

| 操作 | 功能 |
| :--- | :--- |
| `Ctrl + K` | 打开离线自然语言排程 |
| `Ctrl + 滚轮` / 触控板捏合 | 以指针时刻为锚点缩放每日显示密度（`0.5× – 1.8×`） |
| `Alt + 滚轮` | 网格切换可见天数（`1–14 天`）/ 屏幕时间切换 `日 ↔ 周 ↔ 月 ↔ 年` |
| `1` / `3` / `5` / `7` / `8` | 网格快速切换天数（屏幕时间模式下 `1–4` 切日/周/月/年） |
| `N` / `T` | 新建日程 / 回到今天 |
| `←` / `→` | 上一周期 / 下一周期 |
| 按住 `Alt` 拖拽边缘 | 5 分钟精细调时（默认 15 分钟磁吸） |
| `[` / `]` | 展开/收起左侧月历与右侧待办抽屉 |
| `Ctrl + Z` / `Ctrl + Shift + Z` | 撤销 / 重做（100 步） |
| `Ctrl + ,` | 打开 macOS 风格设置窗口 |

---

## 仓库架构 / Architecture

```text
day0/
├── crates/
│   ├── day0-core/   # 纯 Rust 跨端共享核心（SQLite WAL、排布与动态聚簇、0ms NLP 求解器、农历、撤销栈）
│   ├── day0-app/    # Windows 纯 Rust GPU 桌面端（GPUI 0.3 + gpui-component 1.1，Direct3D 11 + DirectWrite）
│   └── day0-ffi/    # 轻量 C-ABI 桥接层（cdylib / staticlib，供 Flutter dart:ffi 零拷贝调用）
├── mobile/          # Flutter 3.50+ 跨平台移动端（Android & iOS，直连 libday0_ffi）
├── assets/          # macOS Liquid Glass 超椭圆品牌图标源资源
├── DEVELOPMENT.md   # 开发架构、构建加速与 GPUI 工程约定
└── DESIGN.md        # UI / 动效设计红线、避坑清单与可复用原语目录
```

---

## 快速开始 / Quick Start

```powershell
# 桌面端：极速热重启 UI 开发（rust-lld 增量编译 ~2–3s）
.\dev.ps1

# 仅编译桌面端
cargo build --bin day0

# 运行核心库与 FFI 单元测试
cargo test -p day0-core -p day0-ffi

# 移动端：交叉编译 Android Rust 动态库并构建 APK
.\build_android_rust.ps1 -Release
cd mobile && flutter build apk --debug
```

---

## 文档与许可 / Docs & License

- 工程与构建指南：[DEVELOPMENT.md](./DEVELOPMENT.md)
- 视觉与动效设计规范：[DESIGN.md](./DESIGN.md)
- 开源协议：[GPL-3.0-only](./Cargo.toml)

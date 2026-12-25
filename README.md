<div align="center">
  <img src="./assets/day0_icon_1024.png" width="108" height="108" alt="Day0" />
  <h1>Day0</h1>
  <p><strong>纯 Rust 原生 GPU 极简日历与待办工作台</strong><br/>Minimalist Local-First Calendar &amp; Todo Workspace</p>

  <p>
    <a href="https://github.com/hoangmaituan882-hue/Day0/actions/workflows/ci.yml"><img src="https://github.com/hoangmaituan882-hue/Day0/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="https://github.com/hoangmaituan882-hue/Day0/releases/latest"><img src="https://img.shields.io/github/v/release/hoangmaituan882-hue/Day0?color=EA580C&style=flat-square&label=Release" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Rust-2024%20%7C%20Native%20GPUI%200.3-F97316?style=flat-square&logo=rust&logoColor=white" alt="Rust Native GPUI 0.3" />
    <img src="https://img.shields.io/badge/Storage-SQLite%20WAL-10B981?style=flat-square&logo=sqlite&logoColor=white" alt="SQLite WAL" />
    <img src="https://img.shields.io/badge/License-GPL--3.0-6366F1?style=flat-square" alt="GPL-3.0" />
  </p>

  <p>
    <a href="https://github.com/hoangmaituan882-hue/Day0/releases/latest"><strong>下载正式版 (v1.1.0 · Windows / Android)</strong></a>
    &nbsp;·&nbsp;
    <a href="#核心体验">核心体验</a>
    &nbsp;·&nbsp;
    <a href="#快捷键与手势">快捷键</a>
    &nbsp;·&nbsp;
    <a href="#架构与本地构建">从源码构建</a>
  </p>
</div>

---

## 为什么做 Day0

桌面日历往往在「WebView 套壳的内存膨胀」和「系统日历的交互僵硬」之间妥协。  
**Day0** 基于 **纯 Rust + 原生 GPUI 0.3（Direct3D 11 / DirectWrite）** 构建，移除重型第三方 UI 组件层，核心逻辑与移动端（Flutter + Rust FFI）共享同一套 `day0-core` 引擎——不依赖浏览器内核、不绑定云端账号，开机秒开、拖拽跟手，同时支持作为官方伴侣插件只读直连 [ClipFlow](https://github.com/hoangmaituan882-hue/ClipFlow) 屏幕时间。

| 指标 | Day0 v1.1.0 实测 |
| :--- | :--- |
| **渲染引擎** | 纯 Rust 原生 GPUI 0.3 + 自研 `kit/` 原生控件（零 WebView） |
| **分发包体积** | `~9.2 MB` ZIP 压缩包 / 单文件便携版 `day0.exe` |
| **后台静置占用** | `~1–2 MB` Working Set · `0%` 静置 CPU |
| **自然语言解析** | `0 ms` 离线本地求解（中文 / 日本語 / English） |
| **本地存储与撤销** | SQLite WAL 异步 FIFO 写入 · 100 步可分支撤销/重做 |

---

## 核心体验

### 1. 全景多视图与物理弹簧动效
- **日 / 多日 / 月 / 年 / 议程**：支持 `1 / 3 / 5 / 7 / 8 / 14 天` 水平临界阻尼弹簧平滑形变；月视图支持长标题自动换行、单日深色卡片与独立视图选项菜单；年视图采用 12-Canvas 极速概览并支持双击直达当天。
- **按天丝滑平移 & 深夜事件同日显示**：支持逐日平移保留今日上下文；单日时间轴可延伸至次日 `01:00–04:00`，让深夜跨零点活动完整显示在同一天。
- **指针锚定缩放与开始前准备时间**：`Ctrl + 滚轮` 或双指捏合在 `32–112 px/h` 间锚定指针时刻无漂移缩放；支持为单个定时日程附着出行/准备时间块并直接拖拽调整时长。

### 2. 液态时间胶囊与多风格视觉体系
- **直觉拖拽与冲突避让**：双击创建、拖拉定长、边缘微调（按住 `Alt` 解锁 5 分钟精细刻度）、G1 连续液态时间胶囊与重叠卡片 4 自由度弹簧避让。
- **三套卡片风格 + 多套日历配色**：支持 **Classic（柔和）** / **Solid（色块）** / **Mixed（混合，默认柔和、右键切色块）**，以及右键待定斜纹背景、直角/圆角、底部起止时间、Day0 / Apple / Microsoft 配色、极简纯色与液态玻璃（Mica）双外框、浅色/深色与中/日双语。

### 3. 0ms 离线自然语言排程（中 / 日 / 英）
- 按 `Ctrl + K` 或点击工具栏 `+`，单行输入时间、时长、地点、重复、准备时间或待办属性，实时高亮解析并在时间轴求解空闲候选时段：
  - `明天下午3点在星巴克开会` → 明天 15:00–16:00 · 星巴克
  - `每周一上午10点周会` → 每周一 10:00–11:00
  - `周五中午12:30与凯特共进午餐` / `Meeting at Starbucks tomorrow at 3pm for 2 hours`

### 4. 天气、云端日历、ClipFlow 屏幕时间与数据保护
- **未来 7 天小米天气 & 日期标记**：仅展示今日及未来 7 天天气，支持右键为任意日期添加出行飞机等语义图标。
- **Google & Apple iCloud 双向同步**：支持 Google Calendar OAuth、Apple iCloud (CalDAV) 与 `.ics` 订阅。
- **ClipFlow 屏幕时间对照**：只读 WAL 零开销直连本机 ClipFlow，支持网格双轨「屏幕」对照与独立日/周/月/年复盘。
- **现代化备份与自托管**：支持自定义数据与备份文件夹、`.day0backup` 导入导出、GFS 自动轮转与轻量 `day0-server` 自托管（HTTPS + Token + 只读 ICS 订阅，见 [`deploy/`](./deploy/)）。
- **GitHub 自动更新与更新公告**：内置静默更新检查、版本更新公告弹窗、SHA-256 完整性校验与一键安全重启升级。

---

## 下载与更新

- 前往 [Releases](https://github.com/hoangmaituan882-hue/Day0/releases/latest) 下载 `day0-windows-x86_64.zip`，解压后直接运行 `day0.exe`（绿色单文件，免安装）。
- 后续版本可在应用内 **设置 → 关于 → 软件更新** 一键从 GitHub 拉取并自动校验替换升级。
- 已安装 [ClipFlow](https://github.com/hoangmaituan882-hue/ClipFlow) 的用户也可通过插件商店直接安装联动。

---

## 快捷键与手势

| 操作 | 功能 |
| :--- | :--- |
| `Ctrl + K` | 打开离线自然语言排程 |
| `Ctrl + ,` | 打开设置窗口 |
| `Ctrl + 滚轮` / 触控板捏合 | 指针锚定缩放显示密度（`0.5× – 1.8×`） |
| `Alt + 滚轮` | 切换网格可见天数 / 屏幕时间粒度视图 |
| `1` / `3` / `5` / `7` / `M` / `Y` | 快速切换网格天数、月视图、年视图 |
| `N` / `T` / `←` / `→` | 新建日程 / 回到今天 / 上一周期 / 下一周期 |
| 按住 `Alt` 拖拽边缘 | 5 分钟精细调时（默认 15 分钟磁吸） |
| `[` / `]` | 展开/收起左侧月历与右侧待办抽屉 |
| `Ctrl + Z` / `Ctrl + Shift + Z` | 撤销 / 重做（100 步） |

---

## 架构与本地构建

```text
day0/
├── crates/
│   ├── day0-core/    # 纯 Rust 核心引擎（SQLite WAL 异步队列、排布、NLP 求解、同步/备份/更新解析）
│   ├── day0-app/     # Windows 纯 Rust GPU 桌面端（纯 GPUI 0.3 + 自研 kit/ 原生控件）
│   ├── day0-ffi/     # C-ABI 桥接层（供 Flutter 移动端零拷贝调用）
│   └── day0-server/  # 轻量自托管备份与只读 ICS 服务端
├── mobile/           # Flutter 跨平台移动端（Android & iOS）
├── deploy/           # Docker / Caddy 自托管部署配置
├── .github/workflows/# CI 自动构建测试 & Tag 自动发版工作流
├── DEVELOPMENT.md    # 工程约定与极速构建指南
└── DESIGN.md         # UI 与动效设计红线规范
```

```powershell
# 运行全工作区单元测试
cargo test --workspace

# 极速热重启 UI 开发（rust-lld 增量编译 ~2–3s）
.\dev.ps1

# 编译 Release 单文件桌面端
cargo build --release --bin day0

# 交叉编译 Android Rust FFI 动态库
.\build_android_rust.ps1 -Release
```

---

## 文档与许可

- 开发与架构说明：[DEVELOPMENT.md](./DEVELOPMENT.md)
- 视觉与动效设计规范：[DESIGN.md](./DESIGN.md)
- 开源协议：[GPL-3.0-only](./Cargo.toml)

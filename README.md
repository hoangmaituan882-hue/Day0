# Day0

Minimalist local-first calendar & todo workspace — **Pure-Rust GPU Desktop (GPUI 0.3)** + **Cross-Platform Mobile (Flutter + Rust `day0-core` FFI)**, designed to run standalone or as an official companion plugin in [ClipFlow](https://github.com/hoangmaituan882-hue/ClipFlow).

## Architecture

- [`crates/day0-core`](./crates/day0-core): UI-agnostic Rust core shared by Desktop & Mobile (SQLite WAL storage, overlap & adaptive LOD clustering layout, 0ms offline Zh/Ja/En natural language parser & conflict solver, 1900–2100 lunar calendar, Undo/Redo history).
- [`crates/day0-app`](./crates/day0-app): Windows native GPU desktop client (`GPUI 0.3` + `gpui-component 1.1`, Direct3D 11 + DirectWrite, ~70 MB footprint).
- [`crates/day0-ffi`](./crates/day0-ffi): Lightweight C-ABI bridge (`cdylib` / `staticlib`) exposing `day0-core` directly to Flutter `dart:ffi`.
- [`mobile`](./mobile): Cross-platform Android & iOS client (Flutter 3.50+) replicating Calico mobile interactions:
  - **Bidirectional Timeline Pinch-to-Zoom**: Vertical pinch scales hour height and dynamically merges/splits adjacent events into clean grey cluster cards (`layout_day_timed_adaptive`); horizontal pinch steps `1–7 days` with haptic detents and 3-tier responsive headers; scrolling auto-collapses the floating glass dock into a minimal centered `Up Next` pill.
  - **List / Split / Timeline / Week Grid Views**:
    - **Week Grid**: 2-column Bento grid (7 day cards + interactive mini month calendar with live week scrubbing & long-press drag-to-reorder across slots, per-card `Small / Medium / Large` resizing, and swipeable expanded day card pager with live ongoing event banner).
    - **Non-Blocking 3-Stage Peek Detail Sheet** (1:1 vertical drag with rubber-band resistance + Mini Context Timeline) + **Composer Sheet** (fade-masked 3-column haptic time wheel, 5-minute haptic mechanical duration ruler, and 0ms natural language constraint solver with in-timeline Green/Amber/Coral candidate picking).
  - **Dual Card Styles**: Switch in Settings between **Classic** (pastel fill + inset rounded left bar) and **Solid** (vivid high-contrast color blocks + title-only layout + 0ms automatic keyword icons).

## Quick Start

```powershell
# Desktop: hot-restart UI development (~2–3s incremental rebuild via rust-lld)
.\dev.ps1

# Core & FFI unit tests
cargo test -p day0-core -p day0-ffi

# Mobile: cross-compile Rust libday0_ffi.so (x86_64 + arm64-v8a) & build Android APK
.\build_android_rust.ps1 -Release
cd mobile && flutter build apk --debug
```

See [DEVELOPMENT.md](./DEVELOPMENT.md) for architecture, workspace layout, build optimizations, and GPUI conventions, and [DESIGN.md](./DESIGN.md) for UI/motion red lines, pitfalls, and reusable primitives.

# Day0

Minimalist pure-Rust GPU calendar & todo desktop workspace built with **GPUI 0.3** and **gpui-component 1.1** — designed to run standalone or as an official companion plugin in [ClipFlow](https://github.com/hoangmaituan882-hue/ClipFlow).

## Highlights

- **Pure Rust & Native GPU**: Direct3D 11 + DirectWrite rendering with zero WebView overhead and ~70 MB footprint.
- **Direct Manipulation Grid**: Multi-day time-block grid (`1 / 3 / 5 / 7 / 8 / 14` days), double-click or drag-create custom durations, drag-move across days with edge auto-scroll, top/bottom duration resize, multi-day All-Day bar drag/resize, Todo drag-to-grid scheduling, and full `Ctrl+Z / Ctrl+Shift+Z` Undo/Redo.
- **Constraint-Based Natural Language Scheduling** (`+` / `Ctrl+K`): 0ms offline Chinese / Japanese / English parser with hard `●` ↔ soft `◎` constraint toggling, live mini week heat-map, prep/follow-up buffer auto-placement, and in-grid Green / Amber / Coral candidate picking with `✓ / ✕` constraint checklists.
- **Dual Card Styles**: Switch in **Settings → Appearance** between **Classic** (pastel fill + inset rounded left bar) and **Solid** (vivid high-contrast color blocks + title-only layout + 0ms automatic monochrome keyword icons).
- **Calico-Inspired Polish & Motion**: Unified spring motion system, mechanical expanding duration ruler, minimalist Agenda feed with right-docked Peek Panel & Mini Context Timeline, macOS-style draggable Settings Window (`Ctrl+,`), and Quick Settings popover with `简体中文 / 日本語` i18n and optional lunar dates.
- **Local-First SQLite**: Bundled WAL SQLite database (`day0.db`) with automatic portable mode support.

## Quick Start

```powershell
# Hot-restart UI development (~2–3s incremental rebuild via rust-lld)
.\dev.ps1

# Run pure-logic core unit tests
cargo test -p day0-core

# Build optimized standalone Release binary
cargo build --release --bin day0
```

See [DEVELOPMENT.md](./DEVELOPMENT.md) for architecture, workspace layout, build optimizations, and GPUI conventions.

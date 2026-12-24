use gpui::{
    AnyElement, App, ClickEvent, InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement, Pixels, Refineable as _, RenderOnce, Role, StatefulInteractiveElement as _,
    StyleRefinement, Styled, TitlebarOptions, Window, WindowControlArea, WindowDecorations,
    WindowOptions, div, hsla, point, prelude::FluentBuilder as _, px, rgb, svg, white,
};

use crate::kit::layout::{Theme, h_flex};

/// Default title bar height in logical pixels.
pub const TITLE_BAR_HEIGHT: Pixels = px(34.0);

#[cfg(target_os = "macos")]
const TITLE_BAR_LEFT_PADDING: Pixels = px(80.0);
#[cfg(not(target_os = "macos"))]
const TITLE_BAR_LEFT_PADDING: Pixels = px(12.0);

const WIN_CONTROL_WIDTH: Pixels = px(36.0);

const ICON_MINIMIZE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><path d="M1 5h8v1H1z" fill="#000000"/></svg>"##;
const ICON_MAXIMIZE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><path d="M1 1v8h8V1H1zm1 1h6v6H2V2z" fill="#000000"/></svg>"##;
const ICON_RESTORE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><path d="M3 1v2H1v6h6V7h2V1H3zm1 1h4v4H7V3H4V2zM2 4h4v4H2V4z" fill="#000000"/></svg>"##;
const ICON_CLOSE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><path d="M1.35 0.65L5 4.29 8.65 0.65l0.7 0.7L5.71 5l3.64 3.65-0.7 0.7L5 5.71 1.35 9.35l-0.7-0.7L4.29 5 0.65 1.35z" fill="#000000"/></svg>"##;

#[derive(Default)]
struct TitleBarDragState {
    should_move: bool,
    allow_double_click: bool,
}

#[derive(Clone, Copy)]
enum WindowControlKind {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl WindowControlKind {
    fn id(self) -> &'static str {
        match self {
            Self::Minimize => "day0-win-minimize",
            Self::Maximize => "day0-win-maximize",
            Self::Restore => "day0-win-restore",
            Self::Close => "day0-win-close",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Minimize => "Minimize",
            Self::Maximize => "Maximize",
            Self::Restore => "Restore",
            Self::Close => "Close",
        }
    }

    fn area(self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Maximize | Self::Restore => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }

    fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::Minimize => ICON_MINIMIZE_SVG,
            Self::Maximize => ICON_MAXIMIZE_SVG,
            Self::Restore => ICON_RESTORE_SVG,
            Self::Close => ICON_CLOSE_SVG,
        }
    }

    fn is_close(self) -> bool {
        matches!(self, Self::Close)
    }
}

/// Native frameless caption title bar with drag region and platform window controls.
#[derive(IntoElement)]
pub struct TitleBar {
    style: StyleRefinement,
    children: Vec<AnyElement>,
    window_controls: bool,
}

impl Default for TitleBar {
    fn default() -> Self {
        Self::new()
    }
}

impl TitleBar {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            children: Vec::new(),
            window_controls: true,
        }
    }

    /// Controls whether the right-side Min/Max/Close buttons are rendered on Windows/Linux.
    pub fn window_controls(mut self, visible: bool) -> Self {
        self.window_controls = visible;
        self
    }

    /// Default [`TitlebarOptions`] compatible with [`TitleBar`].
    pub fn title_bar_options() -> TitlebarOptions {
        TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.0), px(12.0))),
        }
    }

    /// Default [`WindowOptions`] for frameless windows rendering a [`TitleBar`].
    ///
    /// Preserves native Windows 10/11 window shadows, rounded corners, Mica/MicaAlt backdrop,
    /// and Snap Layouts (`HTMAXBUTTON`) while keeping macOS app-owned dragging and Linux CSD.
    pub fn window_options() -> WindowOptions {
        WindowOptions {
            titlebar: Some(Self::title_bar_options()),
            app_owns_titlebar_drag: true,
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        }
    }
}

impl Styled for TitleBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for TitleBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

fn render_window_control(kind: WindowControlKind, dark: bool) -> impl IntoElement {
    let is_windows = cfg!(target_os = "windows");
    let is_linux = cfg!(target_os = "linux");

    let fg = if dark {
        hsla(0.0, 0.0, 0.88, 1.0)
    } else {
        hsla(0.0, 0.0, 0.18, 1.0)
    };
    let hover_bg: gpui::Hsla = if kind.is_close() {
        rgb(0xE81123).into()
    } else if dark {
        hsla(0.0, 0.0, 1.0, 0.08)
    } else {
        hsla(0.0, 0.0, 0.0, 0.06)
    };
    let active_bg: gpui::Hsla = if kind.is_close() {
        rgb(0xC50F1F).into()
    } else if dark {
        hsla(0.0, 0.0, 1.0, 0.14)
    } else {
        hsla(0.0, 0.0, 0.0, 0.10)
    };
    let hover_fg = if kind.is_close() { white() } else { fg };

    div()
        .id(kind.id())
        .group(kind.id())
        .role(Role::Button)
        .aria_label(kind.label())
        .flex()
        .flex_shrink_0()
        .w(WIN_CONTROL_WIDTH)
        .h_full()
        .items_center()
        .justify_center()
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .active(move |s| s.bg(active_bg).text_color(hover_fg))
        .when(is_windows, |this| this.window_control_area(kind.area()))
        .when(is_linux, |this| {
            this.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                match kind {
                    WindowControlKind::Minimize => window.minimize_window(),
                    WindowControlKind::Maximize | WindowControlKind::Restore => {
                        window.zoom_window()
                    }
                    WindowControlKind::Close => window.remove_window(),
                }
            })
        })
        .child(
            svg()
                .data(kind.svg_bytes())
                .size(px(10.0))
                .flex_none()
                .text_color(fg)
                .group_hover(kind.id(), move |s| s.text_color(hover_fg)),
        )
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let is_macos = cfg!(target_os = "macos");
        let is_linux = cfg!(target_os = "linux");
        let show_controls = self.window_controls && !is_macos && !cfg!(target_family = "wasm");

        let drag_state = window.use_state(cx, |_, _| TitleBarDragState::default());

        let default_bg = if dark {
            hsla(0.0, 0.0, 0.11, 1.0)
        } else {
            hsla(0.0, 0.0, 0.97, 1.0)
        };
        let default_border = if dark {
            hsla(0.0, 0.0, 1.0, 0.08)
        } else {
            hsla(0.0, 0.0, 0.0, 0.08)
        };
        let default_fg = if dark {
            hsla(0.0, 0.0, 0.90, 1.0)
        } else {
            hsla(0.0, 0.0, 0.15, 1.0)
        };

        let mut bar = div()
            .id("day0-title-bar")
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .h(TITLE_BAR_HEIGHT)
            .pl(TITLE_BAR_LEFT_PADDING)
            .bg(default_bg)
            .border_b_1()
            .border_color(default_border)
            .text_color(default_fg);

        bar.style().refine(&self.style);

        let bar = bar
            .when(is_macos || is_linux, |this| {
                this.on_click(window.listener_for(
                    &drag_state,
                    move |state, event: &ClickEvent, window, _| {
                        if event.click_count() == 2 && state.allow_double_click {
                            if is_macos {
                                window.titlebar_double_click();
                            } else {
                                window.zoom_window();
                            }
                        }
                    },
                ))
            })
            .on_mouse_down_out(window.listener_for(&drag_state, |state, _, _, _| {
                state.should_move = false;
                state.allow_double_click = false;
            }))
            .on_mouse_down(
                MouseButton::Left,
                window.listener_for(&drag_state, |state, _, window, _| {
                    let allowed = !window.default_prevented();
                    state.should_move = allowed;
                    state.allow_double_click = allowed;
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                window.listener_for(&drag_state, |state, _, _, _| {
                    state.should_move = false;
                }),
            )
            .on_mouse_move(window.listener_for(
                &drag_state,
                |state, event: &MouseMoveEvent, window, cx| {
                    if event.pressed_button != Some(MouseButton::Left) {
                        state.should_move = false;
                        return;
                    }
                    if state.should_move {
                        state.should_move = false;
                        cx.stop_active_drag(window);
                        window.start_window_move();
                    }
                },
            ))
            .child(
                h_flex()
                    .id("day0-title-bar-drag")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_between()
                    .window_control_area(WindowControlArea::Drag)
                    .children(self.children),
            )
            .when(show_controls, |this| {
                let max_kind = if window.is_maximized() {
                    WindowControlKind::Restore
                } else {
                    WindowControlKind::Maximize
                };
                this.child(
                    h_flex()
                        .id("day0-window-controls")
                        .flex_shrink_0()
                        .h_full()
                        .items_center()
                        .child(render_window_control(WindowControlKind::Minimize, dark))
                        .child(render_window_control(max_kind, dark))
                        .child(render_window_control(WindowControlKind::Close, dark)),
                )
            });

        div().flex_shrink_0().w_full().child(bar)
    }
}

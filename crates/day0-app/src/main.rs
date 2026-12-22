#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod palette;
mod ui;

use gpui::{AppContext, Bounds, QuitMode, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};

use crate::assets::Day0Assets;
use crate::ui::app::Day0App;

fn main() {
    let app = gpui_platform::application()
        .with_assets(Day0Assets)
        .with_quit_mode(QuitMode::LastWindowClosed);

    app.run(move |cx| {
        gpui_component::init(cx);
        cx.activate(true);

        let bounds = Bounds::centered(None, size(px(1260.0), px(820.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(900.0), px(580.0))),
            ..TitleBar::window_options()
        };

        let opening = cx.open_window(options, |window, cx| {
            window.set_window_title("Day0");
            let view = cx.new(|cx| Day0App::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });

        cx.spawn(async move |cx| {
            if let Err(err) = opening.await {
                eprintln!("Day0 打开窗口失败：{err}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

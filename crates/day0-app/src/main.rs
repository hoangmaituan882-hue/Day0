#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod palette;
mod ui;

use gpui::{AppContext, Bounds, QuitMode, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};

use crate::assets::Day0Assets;
use crate::ui::app::Day0App;

fn main() {
    #[cfg(target_os = "windows")]
    let _single_instance_guard = match win_single_instance::acquire_or_focus_existing() {
        Some(guard) => guard,
        None => return,
    };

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

#[cfg(target_os = "windows")]
mod win_single_instance {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SW_RESTORE: i32 = 9;
    const SW_SHOW: i32 = 5;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *mut c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
        fn IsIconic(h_wnd: *mut c_void) -> i32;
        fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
    }

    pub struct SingleInstanceGuard(*mut c_void);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 进程级单实例互斥锁：从 ClipFlow 侧栏或快捷方式重复唤起 Day0 时自动前置聚焦现有窗口而非双开。
    pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
        let mutex_name = to_wide("Local\\Day0CalendarSingleInstanceMutex");
        let handle = unsafe { CreateMutexW(null_mut(), 0, mutex_name.as_ptr()) };
        if handle.is_null() {
            return Some(SingleInstanceGuard(null_mut()));
        }
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            unsafe {
                CloseHandle(handle);
                let title = to_wide("Day0");
                let hwnd = FindWindowW(null_mut(), title.as_ptr());
                if !hwnd.is_null() {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        ShowWindow(hwnd, SW_SHOW);
                    }
                    SetForegroundWindow(hwnd);
                }
            }
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

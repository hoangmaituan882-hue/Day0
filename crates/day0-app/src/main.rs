#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod kit;
mod palette;
mod ui;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::{AppContext, Bounds, QuitMode, WindowBounds, WindowOptions, px, size};

use crate::assets::Day0Assets;
use crate::kit::TitleBar;
use crate::ui::app::Day0App;

/// 主动紧缩进程堆并向系统交还冷启动着色器编译期（如 NVIDIA `nvgpucomp64.dll`）遗留的一次性工作集页面。
#[cfg(target_os = "windows")]
pub fn trim_process_memory() {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessHeap() -> *mut c_void;
        fn HeapCompact(h_heap: *mut c_void, dw_flags: u32) -> usize;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessWorkingSetSize(
            h_process: *mut c_void,
            dw_minimum_working_set_size: usize,
            dw_maximum_working_set_size: usize,
        ) -> i32;
    }

    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapCompact(heap, 0);
        }
        let handle = GetCurrentProcess();
        if !handle.is_null() {
            let _ = SetProcessWorkingSetSize(handle, usize::MAX, usize::MAX);
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn trim_process_memory() {}

fn main() {
    #[cfg(target_os = "windows")]
    let _single_instance_guard = match win_single_instance::acquire_or_focus_existing() {
        Some(guard) => guard,
        None => return,
    };
    ui::updater::cleanup_stale_update_artifacts();

    let app = gpui_platform::application()
        .with_assets(Day0Assets)
        .with_quit_mode(QuitMode::LastWindowClosed);

    app.run(move |cx| {
        cx.activate(true);

        let bounds = Bounds::centered(None, size(px(1260.0), px(820.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(900.0), px(580.0))),
            ..TitleBar::window_options()
        };

        let opening = cx.open_window(options, |window, cx| {
            window.set_window_title("Day0");
            cx.new(|cx| Day0App::new(window, cx))
        });

        cx.spawn(async move |cx| {
            match opening.await {
                Ok(window_handle) => {
                    // 窗口失焦后延迟 5s 自动紧缩工作集（若 5s 内重新聚焦则借递增代次立即取消，零交互卡顿）
                    let idle_trim_gen = Arc::new(AtomicU64::new(0));
                    let _ = window_handle.update(cx, |_, window, cx| {
                        cx.observe_window_activation(window, move |_, window, cx| {
                            let ticket = idle_trim_gen.fetch_add(1, Ordering::AcqRel) + 1;
                            if !window.is_window_active() {
                                let gen_ref = Arc::clone(&idle_trim_gen);
                                cx.spawn(async move |_, cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_secs(5))
                                        .await;
                                    if gen_ref.load(Ordering::Acquire) != ticket {
                                        return;
                                    }
                                    let still_inactive = window_handle
                                        .update(cx, |_, window, _| !window.is_window_active())
                                        .unwrap_or(false);
                                    if still_inactive && gen_ref.load(Ordering::Acquire) == ticket {
                                        trim_process_memory();
                                    }
                                })
                                .detach();
                            }
                        })
                        .detach();
                    });

                    cx.background_executor()
                        .timer(Duration::from_millis(2500))
                        .await;
                    trim_process_memory();
                }
                Err(err) => {
                    eprintln!("Day0 打开窗口失败：{err}");
                    cx.update(|cx| cx.quit());
                }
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

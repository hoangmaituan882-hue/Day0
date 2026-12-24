use std::collections::BTreeMap;
use std::time::Instant;

use chrono::NaiveDate;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb,
};
use gpui_component::{Icon, StyledExt, h_flex, v_flex};
use gpui_kit_assets::IconName;

use day0_core::weather::{
    DailyWeather, WeatherCity, WeatherKind, is_within_seven_day_forecast,
    parse_xiaomi_city_search, parse_xiaomi_forecast,
};

use crate::assets::DAY_ICON_CATALOG;
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::glass::{glass_panel_shadows, render_glass_top_rim};
use crate::ui::i18n::UiText;
use crate::ui::motion::smoothstep;

/// 小米天气运行时缓存状态（关闭天气开关时保持零网络请求、零后台轮询）。
#[derive(Default)]
pub struct WeatherRuntime {
    pub forecast: BTreeMap<NaiveDate, DailyWeather>,
    pub last_fetched_at: Option<Instant>,
    pub fetched_location_key: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub search_results: Vec<WeatherCity>,
    pub searching: bool,
    pub search_gen: u64,
    pub fetch_gen: u64,
}

impl WeatherRuntime {
    /// 仅返回今日及未来共 7 天（`today..=today+6`）内的天气；过去日期永远返回 `None`。
    pub fn forecast_for(&self, day: NaiveDate, today: NaiveDate) -> Option<&DailyWeather> {
        if !is_within_seven_day_forecast(day, today) {
            return None;
        }
        self.forecast.get(&day)
    }

    pub fn needs_refresh(&self, location_key: &str) -> bool {
        if self.loading {
            return false;
        }
        if self.fetched_location_key.as_deref() != Some(location_key) {
            return true;
        }
        match self.last_fetched_at {
            None => true,
            Some(at) => at.elapsed().as_secs() >= 45 * 60,
        }
    }

    pub fn clear(&mut self) {
        self.forecast.clear();
        self.last_fetched_at = None;
        self.fetched_location_key = None;
        self.loading = false;
        self.error = None;
        self.search_results.clear();
        self.searching = false;
    }
}

/// 右键日期格子（月视图）或列头（日/网格视图）打开的轻量日期标记浮层。
#[derive(Clone, Copy, Debug)]
pub struct DayMarkerPopover {
    pub day: NaiveDate,
    pub anchor: Point<Pixels>,
    /// 月视图打开时允许同浮层一键切换该单日格子的深色模式
    pub allow_dark_cell: bool,
}

/// 映射天气语义分类至 Lucide 矢量图标及克制清透的语义色。
pub fn weather_icon_and_color(kind: WeatherKind, dark: bool) -> (IconName, Hsla) {
    match kind {
        WeatherKind::Sunny => (
            IconName::Sun,
            rgb(if dark { 0xFBBF24 } else { 0xE5930B }).into(),
        ),
        WeatherKind::PartlyCloudy => (
            IconName::CloudSun,
            rgb(if dark { 0xFCD34D } else { 0xD9820B }).into(),
        ),
        WeatherKind::Cloudy => (
            IconName::Cloud,
            rgb(if dark { 0x94A3B8 } else { 0x64748B }).into(),
        ),
        WeatherKind::Rain => (
            IconName::CloudRain,
            rgb(if dark { 0x60A5FA } else { 0x2563EB }).into(),
        ),
        WeatherKind::Storm => (
            IconName::CloudLightning,
            rgb(if dark { 0xA78BFA } else { 0x7C3AED }).into(),
        ),
        WeatherKind::Snow => (
            IconName::CloudSnow,
            rgb(if dark { 0x67E8F9 } else { 0x0891B2 }).into(),
        ),
        WeatherKind::Fog => (
            IconName::CloudFog,
            rgb(if dark { 0x9CA3AF } else { 0x6B7280 }).into(),
        ),
        WeatherKind::Wind => (
            IconName::Wind,
            rgb(if dark { 0xF59E0B } else { 0xB45309 }).into(),
        ),
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 调用小米天气公开城市搜索接口（后台线程同步执行，不阻塞 UI 主线程）。
pub fn fetch_xiaomi_cities(query: &str, locale: &str) -> Result<Vec<WeatherCity>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let path = format!(
        "/wtr-v3/location/city/search?name={}&locale={}",
        percent_encode(q),
        percent_encode(locale)
    );
    let body = https_get_utf8("weatherapi.market.xiaomi.com", &path)?;
    parse_xiaomi_city_search(&body)
}

/// 调用小米天气公开预报接口拉取未来 7 天天气（后台线程同步执行）。
pub fn fetch_xiaomi_forecast(
    location_key: &str,
    lat: &str,
    lon: &str,
    locale: &str,
    fallback_today: NaiveDate,
) -> Result<Vec<DailyWeather>, String> {
    let is_global = if location_key.starts_with("weathercn:") {
        "false"
    } else {
        "true"
    };
    let lat_v = if lat.trim().is_empty() { "0" } else { lat.trim() };
    let lon_v = if lon.trim().is_empty() { "0" } else { lon.trim() };
    let path = format!(
        "/wtr-v3/weather/all?latitude={}&longitude={}&locationKey={}&days=7&appKey=weather20151024&sign=zUFJoAR2ZVrDy1vF3D07&isGlobal={}&locale={}",
        percent_encode(lat_v),
        percent_encode(lon_v),
        percent_encode(location_key),
        is_global,
        percent_encode(locale),
    );
    let body = https_get_utf8("weatherapi.market.xiaomi.com", &path)?;
    parse_xiaomi_forecast(&body, fallback_today)
}

#[cfg(windows)]
fn https_get_utf8(host: &str, path: &str) -> Result<String, String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HInternet = *mut c_void;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: u32,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSetTimeouts(
            h_internet: HInternet,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> i32;
        fn WinHttpConnect(
            h_session: HInternet,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            h_connect: HInternet,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSendRequest(
            h_request: HInternet,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *mut c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;
        fn WinHttpQueryDataAvailable(h_request: HInternet, lpdw_number_of_bytes: *mut u32) -> i32;
        fn WinHttpReadData(
            h_request: HInternet,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> i32;
        fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
    }

    struct HandleGuard(HInternet);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let agent = to_wide("Day0/1.0");
    let host_w = to_wide(host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(path);

    let session_raw = unsafe {
        let h = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if h.is_null() {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        } else {
            h
        }
    };
    if session_raw.is_null() {
        return Err("初始化网络会话失败".to_string());
    }
    let session = HandleGuard(session_raw);

    unsafe {
        WinHttpSetTimeouts(session.0, 6000, 6000, 6000, 8000);
    }

    let connect_raw =
        unsafe { WinHttpConnect(session.0, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) };
    if connect_raw.is_null() {
        return Err("连接小米天气服务失败".to_string());
    }
    let connect = HandleGuard(connect_raw);

    let request_raw = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request_raw.is_null() {
        return Err("创建天气请求失败".to_string());
    }
    let request = HandleGuard(request_raw);

    let sent = unsafe { WinHttpSendRequest(request.0, null(), 0, null_mut(), 0, 0, 0) };
    if sent == 0 {
        return Err("发送天气请求失败".to_string());
    }
    let received = unsafe { WinHttpReceiveResponse(request.0, null_mut()) };
    if received == 0 {
        return Err("接收天气响应失败".to_string());
    }

    let mut bytes = Vec::with_capacity(8192);
    loop {
        let mut avail: u32 = 0;
        let ok_q = unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) };
        if ok_q == 0 || avail == 0 {
            break;
        }
        let chunk_len = avail.min(64 * 1024) as usize;
        let mut buf = vec![0u8; chunk_len];
        let mut read: u32 = 0;
        let ok_r = unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            )
        };
        if ok_r == 0 || read == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..read as usize]);
        if bytes.len() > 2 * 1024 * 1024 {
            break;
        }
    }

    String::from_utf8(bytes).map_err(|e| format!("天气响应编码无效：{e}"))
}

#[cfg(not(windows))]
fn https_get_utf8(_host: &str, _path: &str) -> Result<String, String> {
    Err("当前平台暂不支持内置 HTTPS 请求".to_string())
}

impl Day0App {
    /// 渲染右键日期触发的轻量「日期图标 + 单格深色」浮层（4×4 矢量图标网格，一键即落位并自动收起）。
    pub(crate) fn render_day_marker_popover(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_open = self.day_marker.is_some();
        if !is_open && open_t <= 0.03 {
            return None;
        }
        let marker = self.day_marker.or(self.day_marker_last)?;
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let txt = UiText::of(self.prefs.lang);
        let ot = if reduce { 1.0 } else { open_t.clamp(0.0, 1.0) };
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - smoothstep(0.0, 1.0, ot)) * 6.0
        };

        let day = marker.day;
        let cur_icon = self.prefs.day_icons.get(&day).map(String::as_str);
        let has_icon = cur_icon.is_some();
        let is_dark_toggled = self.prefs.month_dark_days.contains(&day);
        let show_footer = marker.allow_dark_cell || has_icon;

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(360.0);
        let vp_h = f32::from(vp.height).max(280.0);
        let pop_w = 184.0_f32;
        let est_h = if show_footer { 206.0_f32 } else { 166.0_f32 };
        let margin = 12.0_f32;

        let raw_x = f32::from(marker.anchor.x) + 6.0;
        let left = if raw_x + pop_w + margin > vp_w {
            (f32::from(marker.anchor.x) - pop_w - 6.0).max(margin)
        } else {
            raw_x.max(margin)
        }
        .min((vp_w - pop_w - margin).max(margin));
        let raw_y = f32::from(marker.anchor.y) + 6.0;
        let top = if raw_y + est_h + margin > vp_h {
            (f32::from(marker.anchor.y) - est_h - 6.0).max(48.0)
        } else {
            raw_y.max(48.0)
        }
        .min((vp_h - est_h - margin).max(48.0));

        let accent = pal.today_badge_bg;
        let mut icon_rows: Vec<AnyElement> = Vec::with_capacity(4);
        for (row_i, chunk) in DAY_ICON_CATALOG.chunks(4).enumerate() {
            let mut cells: Vec<AnyElement> = Vec::with_capacity(4);
            for (col_i, &(key, icon_name)) in chunk.iter().enumerate() {
                let active = cur_icon == Some(key);
                let key_owned = key.to_string();
                cells.push(
                    div()
                        .id(("day-marker-ic", row_i * 4 + col_i))
                        .flex_1()
                        .h(px(32.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(is_open, |el| el.cursor_pointer())
                        .bg(if active {
                            accent.alpha(if dark { 0.24 } else { 0.14 })
                        } else {
                            gpui::transparent_black()
                        })
                        .when(active, |el| {
                            el.border_1().border_color(accent.alpha(0.65))
                        })
                        .hover(|s| {
                            s.bg(if active {
                                accent.alpha(if dark { 0.30 } else { 0.18 })
                            } else if is_glass {
                                g.row_hover
                            } else {
                                pal.bg_hover
                            })
                        })
                        .child(
                            Icon::new(icon_name)
                                .size(px(15.0))
                                .text_color(if active { accent } else { pal.text_primary }),
                        )
                        .when(is_open, |el| {
                            el.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                                let next = if this
                                    .prefs
                                    .day_icons
                                    .get(&day)
                                    .map(String::as_str)
                                    == Some(key_owned.as_str())
                                {
                                    None
                                } else {
                                    Some(key_owned.clone())
                                };
                                this.set_day_icon(day, next, cx);
                                this.close_day_marker_popover(cx);
                            }))
                        })
                        .into_any_element(),
                );
            }
            icon_rows.push(h_flex().w_full().gap_1().children(cells).into_any_element());
        }

        Some(
            div()
                .id("day-marker-backdrop")
                .absolute()
                .inset_0()
                .when(is_open, |el| {
                    el.occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.close_day_marker_popover(cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.close_day_marker_popover(cx);
                            }),
                        )
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            this.close_day_marker_popover(cx);
                        }))
                })
                .child(
                    v_flex()
                        .id("day-marker-card")
                        .absolute()
                        .left(px(left))
                        .top(px(top + slide_y))
                        .w(px(pop_w))
                        .p_2()
                        .gap_2()
                        .rounded(px(14.0))
                        .overflow_hidden()
                        .when(is_glass, |el| {
                            el.bg(g.popover_bg)
                                .border_1()
                                .border_color(g.border)
                                .shadow(glass_panel_shadows(&g))
                                .child(render_glass_top_rim(12.0, g.rim_light))
                        })
                        .when(!is_glass, |el| {
                            el.bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .shadow_xl()
                        })
                        .opacity(smoothstep(0.0, 0.78, ot))
                        .when(is_open, |el| {
                            el.occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                        })
                        // 4×4 日期矢量图标矩阵
                        .child(v_flex().w_full().gap_1().children(icon_rows))
                        // 底部操作行：月视图「深色格子」切换 + 可选「清除」图标按钮
                        .when(show_footer, |el| {
                            el.child(
                                h_flex()
                                    .w_full()
                                    .pt_1p5()
                                    .border_t_1()
                                    .border_color(if is_glass { g.divider } else { pal.grid_line })
                                    .items_center()
                                    .gap_1()
                                    .when(marker.allow_dark_cell, |row| {
                                        let cell_is_dark = dark ^ is_dark_toggled;
                                        let dark_label = if cell_is_dark {
                                            txt.day_marker_light_cell
                                        } else {
                                            txt.day_marker_dark_cell
                                        };
                                        row.child(
                                            h_flex()
                                                .id("day-marker-dark-toggle")
                                                .flex_1()
                                                .h(px(28.0))
                                                .px_2()
                                                .rounded(px(7.0))
                                                .items_center()
                                                .justify_center()
                                                .gap_1p5()
                                                .bg(if is_dark_toggled {
                                                    accent.alpha(if dark { 0.22 } else { 0.12 })
                                                } else if is_glass {
                                                    g.row_hover
                                                } else {
                                                    pal.bg_pill
                                                })
                                                .when(is_open, |el| {
                                                    el.cursor_pointer().hover(|s| {
                                                        s.bg(if is_glass {
                                                            g.row_selected
                                                        } else {
                                                            pal.bg_hover
                                                        })
                                                    })
                                                })
                                                .child(
                                                    Icon::new(if cell_is_dark {
                                                        IconName::Sun
                                                    } else {
                                                        IconName::Moon
                                                    })
                                                    .size(px(12.5))
                                                    .text_color(if is_dark_toggled {
                                                        accent
                                                    } else {
                                                        pal.text_secondary
                                                    }),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(if is_dark_toggled {
                                                            accent
                                                        } else {
                                                            pal.text_primary
                                                        })
                                                        .child(dark_label),
                                                )
                                                .when(is_open, |el| {
                                                    el.on_click(cx.listener(move |this, _, _, cx| {
                                                        this.toggle_month_day_dark(day, cx);
                                                        this.close_day_marker_popover(cx);
                                                    }))
                                                }),
                                        )
                                    })
                                    .when(has_icon, |row| {
                                        row.child(
                                            h_flex()
                                                .id("day-marker-clear")
                                                .when(!marker.allow_dark_cell, |d| d.flex_1())
                                                .h(px(28.0))
                                                .px_2()
                                                .rounded(px(7.0))
                                                .items_center()
                                                .justify_center()
                                                .gap_1()
                                                .when(is_open, |el| {
                                                    el.cursor_pointer().hover(|s| {
                                                        s.bg(if is_glass {
                                                            g.row_hover
                                                        } else {
                                                            pal.bg_hover
                                                        })
                                                    })
                                                })
                                                .child(
                                                    Icon::new(IconName::X)
                                                        .size(px(12.0))
                                                        .text_color(pal.text_muted),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(pal.text_secondary)
                                                        .child(txt.day_marker_clear_icon),
                                                )
                                                .when(is_open, |el| {
                                                    el.on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_day_icon(day, None, cx);
                                                        this.close_day_marker_popover(cx);
                                                    }))
                                                }),
                                        )
                                    }),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

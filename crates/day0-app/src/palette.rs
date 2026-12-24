use gpui::{Hsla, rgb};

use day0_core::model::{CalendarColor, CardStyle, ColorScheme};

/// 针对参考图及 Apple / Microsoft 配色方案校准的视觉色板（明/暗双主题）。
#[derive(Clone, Copy, Debug)]
pub struct Day0Palette {
    pub scheme: ColorScheme,
    pub bg_window: Hsla,
    pub bg_chrome: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_elevated: Hsla,
    pub bg_pill: Hsla,
    pub bg_pill_active: Hsla,
    pub bg_hover: Hsla,
    pub border: Hsla,
    pub grid_line: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub today_badge_bg: Hsla,
    pub today_badge_fg: Hsla,
    pub now_red: Hsla,
    pub accent: Hsla,
}

#[derive(Clone, Copy, Debug)]
pub struct CardColors {
    pub bg: Hsla,
    pub bg_hover: Hsla,
    pub bar: Hsla,
    pub title: Hsla,
    pub meta: Hsla,
    pub border: Hsla,
}

/// 液态玻璃主题（Mica 云母 + 渐进模糊 + 镜面高光）专属材质色板。
#[derive(Clone, Copy, Debug)]
pub struct Day0GlassTokens {
    /// 子顶栏底色
    pub chrome_bg: Hsla,
    /// 悬浮玻璃左右抽屉主体底色（Win11 Mica 半透 / Win10 零卡顿纯 GPU 珠光磨砂底）
    pub drawer_bg: Hsla,
    pub drawer_opaque_bg: Hsla,
    /// 浮层弹窗 / 下拉菜单毛玻璃主底色
    pub popover_bg: Hsla,
    /// 独立圆形/胶囊玻璃按钮默认底色与悬停底色
    pub button_bg: Hsla,
    pub button_hover: Hsla,
    /// 分段胶囊磨砂槽与凸起选中滑块
    pub pill_track: Hsla,
    pub pill_thumb: Hsla,
    /// 顶部 1px 镜面高光与物理玻璃外描边
    pub rim_light: Hsla,
    pub border: Hsla,
    /// 胶囊内极细竖/横分隔线
    pub divider: Hsla,
    /// 侧栏/菜单玻璃行悬停与选中态
    pub row_hover: Hsla,
    pub row_selected: Hsla,
    /// 玻璃胶囊轻柔投影与悬浮面板大投影
    pub shadow_capsule: Hsla,
    pub shadow_panel: Hsla,
    /// 顶部滚动渐进式模糊幕布（顶缘高不透 → 底缘半透）
    pub scroll_fade_top: Hsla,
    pub scroll_fade_bot: Hsla,
}

impl Day0Palette {
    pub fn for_theme(dark: bool, scheme: ColorScheme) -> Self {
        if dark {
            Self {
                scheme,
                bg_window: rgb(0x16171a).into(),
                bg_chrome: rgb(0x1c1d21).into(),
                bg_sidebar: rgb(0x1a1b1f).into(),
                bg_elevated: rgb(0x23252b).into(),
                bg_pill: rgb(0x262830).into(),
                bg_pill_active: rgb(0x323540).into(),
                bg_hover: rgb(0x2a2c34).into(),
                border: rgb(0x2d3039).into(),
                grid_line: rgb(0x24262e).into(),
                text_primary: rgb(0xf2f4f8).into(),
                text_secondary: rgb(0xa3a9b8).into(),
                text_muted: rgb(0x6c7282).into(),
                today_badge_bg: rgb(0xf97316).into(),
                today_badge_fg: rgb(0xffffff).into(),
                now_red: rgb(0xf43f5e).into(),
                accent: rgb(0x3b82f6).into(),
            }
        } else {
            // 1:1 对齐参考图的清爽纯白呼吸感
            Self {
                scheme,
                bg_window: rgb(0xffffff).into(),
                bg_chrome: rgb(0xfafafa).into(),
                bg_sidebar: rgb(0xf7f7f9).into(),
                bg_elevated: rgb(0xffffff).into(),
                bg_pill: rgb(0xf1f2f5).into(),
                bg_pill_active: rgb(0xffffff).into(),
                bg_hover: rgb(0xf3f4f7).into(),
                border: rgb(0xe7e9ee).into(),
                grid_line: rgb(0xeeeff3).into(),
                text_primary: rgb(0x1c1e24).into(),
                text_secondary: rgb(0x636875).into(),
                text_muted: rgb(0x9ca3af).into(),
                today_badge_bg: rgb(0xf26b1d).into(),
                today_badge_fg: rgb(0xffffff).into(),
                now_red: rgb(0xea3c48).into(),
                accent: rgb(0x2563eb).into(),
            }
        }
    }

    pub fn with_scheme(mut self, scheme: ColorScheme) -> Self {
        self.scheme = scheme;
        self
    }

    /// 返回液态玻璃主题下的全套光学材质 Token（浅色奶白晶透 / 暗色冷石墨 + 亮白顶沿高光）。
    pub fn glass(self, dark: bool) -> Day0GlassTokens {
        if dark {
            Day0GlassTokens {
                chrome_bg: Hsla::from(rgb(0x16171a)).alpha(1.0),
                drawer_bg: Hsla::from(rgb(0x171921)).alpha(0.76),
                drawer_opaque_bg: Hsla::from(rgb(0x1b1d25)).alpha(1.0),
                popover_bg: Hsla::from(rgb(0x1e2029)).alpha(1.0),
                button_bg: Hsla::from(rgb(0x252834)).alpha(0.96),
                button_hover: Hsla::from(rgb(0x2f3342)).alpha(1.0),
                pill_track: Hsla::from(rgb(0x232630)).alpha(1.0),
                pill_thumb: Hsla::from(rgb(0x343846)).alpha(1.0),
                rim_light: gpui::white().alpha(0.14),
                border: gpui::white().alpha(0.10),
                divider: gpui::white().alpha(0.11),
                row_hover: gpui::white().alpha(0.075),
                row_selected: gpui::white().alpha(0.12),
                shadow_capsule: gpui::black().alpha(0.32),
                shadow_panel: gpui::black().alpha(0.50),
                scroll_fade_top: Hsla::from(rgb(0x16171a)).alpha(0.94),
                scroll_fade_bot: Hsla::from(rgb(0x16171a)).alpha(0.76),
            }
        } else {
            Day0GlassTokens {
                chrome_bg: Hsla::from(rgb(0xffffff)).alpha(1.0),
                drawer_bg: Hsla::from(rgb(0xfafafd)).alpha(0.79),
                drawer_opaque_bg: Hsla::from(rgb(0xf5f5f7)).alpha(1.0),
                popover_bg: Hsla::from(rgb(0xfcfdfe)).alpha(1.0),
                button_bg: Hsla::from(rgb(0xffffff)).alpha(0.98),
                button_hover: Hsla::from(rgb(0xf6f7fa)).alpha(1.0),
                pill_track: Hsla::from(rgb(0xecedf1)).alpha(1.0),
                pill_thumb: Hsla::from(rgb(0xffffff)).alpha(1.0),
                rim_light: gpui::white().alpha(0.96),
                border: Hsla::from(rgb(0x0f172a)).alpha(0.095),
                divider: Hsla::from(rgb(0x0f172a)).alpha(0.09),
                row_hover: Hsla::from(rgb(0x0f172a)).alpha(0.055),
                row_selected: Hsla::from(rgb(0x0f172a)).alpha(0.095),
                shadow_capsule: Hsla::from(rgb(0x0f172a)).alpha(0.085),
                shadow_panel: Hsla::from(rgb(0x0f172a)).alpha(0.15),
                scroll_fade_top: Hsla::from(rgb(0xffffff)).alpha(0.94),
                scroll_fade_bot: Hsla::from(rgb(0xffffff)).alpha(0.74),
            }
        }
    }

    pub fn card(self, color: CalendarColor, dark: bool) -> CardColors {
        match self.scheme {
            ColorScheme::Day0 => Self::card_day0_classic(color, dark),
            ColorScheme::Apple => Self::card_apple_classic(color, dark),
            ColorScheme::Microsoft => Self::card_microsoft_classic(color, dark),
        }
    }

    /// 按当前日程卡片风格与配色方案返回色板：
    /// - `CardStyle::Classic` / `CardStyle::Mixed` 默认：柔和色底 + 左侧深色圆角竖条
    /// - `CardStyle::Solid`：高饱和饱满色块 + WCAG 高对比文字
    pub fn card_styled(self, color: CalendarColor, dark: bool, style: CardStyle) -> CardColors {
        match style {
            CardStyle::Classic | CardStyle::Mixed => self.card(color, dark),
            CardStyle::Solid => self.card_solid(color, dark),
        }
    }

    /// 方案 A：液态时间胶囊配色（与被拖日程卡片同色系、高对比可读，近距离液态桥与卡片色条/色块无缝融接）。
    /// 返回 `(pill_bg, pill_fg, specular_edge)`。
    pub fn liquid_pill_colors(
        self,
        color: CalendarColor,
        dark: bool,
        style: CardStyle,
    ) -> (Hsla, Hsla, Hsla) {
        let cc = self.card_styled(color, dark, style);
        match style {
            CardStyle::Solid => (
                cc.bg,
                cc.title,
                gpui::white().alpha(if dark { 0.22 } else { 0.32 }),
            ),
            CardStyle::Classic | CardStyle::Mixed => {
                let bg = if !dark && color == CalendarColor::Slate {
                    rgb(0x4b5563).into()
                } else {
                    cc.bar
                };
                let fg = if color == CalendarColor::Sun
                    || (dark
                        && matches!(
                            color,
                            CalendarColor::Amber | CalendarColor::Sky | CalendarColor::Slate
                        ))
                {
                    rgb(0x111318).into()
                } else {
                    gpui::white()
                };
                (bg, fg, gpui::white().alpha(if dark { 0.20 } else { 0.28 }))
            }
        }
    }

    pub fn card_solid(self, color: CalendarColor, dark: bool) -> CardColors {
        match self.scheme {
            ColorScheme::Day0 => Self::card_day0_solid(color, dark),
            ColorScheme::Apple => Self::card_apple_solid(color, dark),
            ColorScheme::Microsoft => Self::card_microsoft_solid(color, dark),
        }
    }

    // ───────────────────────── 1. Day0 柔和粉彩方案（10 色） ─────────────────────────

    fn card_day0_classic(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0x3f2124).into(),
                    bg_hover: rgb(0x4d282c).into(),
                    bar: rgb(0xfb7185).into(),
                    title: rgb(0xffe0e4).into(),
                    meta: rgb(0xf2a1ad).into(),
                    border: rgb(0x5b3035).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0x3d2c14).into(),
                    bg_hover: rgb(0x4a3619).into(),
                    bar: rgb(0xf59e0b).into(),
                    title: rgb(0xfee6bc).into(),
                    meta: rgb(0xeab86a).into(),
                    border: rgb(0x573f1d).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0x3a3314).into(),
                    bg_hover: rgb(0x473f18).into(),
                    bar: rgb(0xfacc15).into(),
                    title: rgb(0xfef3c7).into(),
                    meta: rgb(0xead16f).into(),
                    border: rgb(0x574c1d).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x16382b).into(),
                    bg_hover: rgb(0x1c4536).into(),
                    bar: rgb(0x22c58b).into(),
                    title: rgb(0xcdf8e5).into(),
                    meta: rgb(0x7adbb6).into(),
                    border: rgb(0x215240).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x133638).into(),
                    bg_hover: rgb(0x184346).into(),
                    bar: rgb(0x2dd4bf).into(),
                    title: rgb(0xcffafe).into(),
                    meta: rgb(0x72dbd1).into(),
                    border: rgb(0x1d5256).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x162f42).into(),
                    bg_hover: rgb(0x1c3b52).into(),
                    bar: rgb(0x38bdf8).into(),
                    title: rgb(0xd7f1fe).into(),
                    meta: rgb(0x7cc8eb).into(),
                    border: rgb(0x204763).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x252748).into(),
                    bg_hover: rgb(0x2e3159).into(),
                    bar: rgb(0x818cf8).into(),
                    title: rgb(0xe0e2ff).into(),
                    meta: rgb(0xa5abef).into(),
                    border: rgb(0x373a69).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0x3f1f33).into(),
                    bg_hover: rgb(0x4d263e).into(),
                    bar: rgb(0xf472b6).into(),
                    title: rgb(0xfce7f3).into(),
                    meta: rgb(0xf2a0ca).into(),
                    border: rgb(0x5d2e4b).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0x36291e).into(),
                    bg_hover: rgb(0x433325).into(),
                    bar: rgb(0xc09266).into(),
                    title: rgb(0xf3e4d6).into(),
                    meta: rgb(0xd4b08e).into(),
                    border: rgb(0x523e2d).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x2a2d36).into(),
                    bg_hover: rgb(0x333742).into(),
                    bar: rgb(0x94a3b8).into(),
                    title: rgb(0xd8dde8).into(),
                    meta: rgb(0x98a1b3).into(),
                    border: rgb(0x3a3e4a).into(),
                },
            }
        } else {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xffcbc8).into(),
                    bg_hover: rgb(0xfdb9b5).into(),
                    bar: rgb(0xe85952).into(),
                    title: rgb(0x661d1a).into(),
                    meta: rgb(0x8a322e).into(),
                    border: rgb(0xf7b8b4).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xfad59b).into(),
                    bg_hover: rgb(0xf7c982).into(),
                    bar: rgb(0xe59217).into(),
                    title: rgb(0x5a3608).into(),
                    meta: rgb(0x7d4e14).into(),
                    border: rgb(0xf2c580).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xfbeb9c).into(),
                    bg_hover: rgb(0xf8e27c).into(),
                    bar: rgb(0xd9a306).into(),
                    title: rgb(0x543c04).into(),
                    meta: rgb(0x78580e).into(),
                    border: rgb(0xf0da75).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x99e7c3).into(),
                    bg_hover: rgb(0x88e1b8).into(),
                    bar: rgb(0x18a96b).into(),
                    title: rgb(0x114932).into(),
                    meta: rgb(0x1c6647).into(),
                    border: rgb(0x84dbb3).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0xa6e5e0).into(),
                    bg_hover: rgb(0x91ddd7).into(),
                    bar: rgb(0x0d9488).into(),
                    title: rgb(0x0e4744).into(),
                    meta: rgb(0x176460).into(),
                    border: rgb(0x8ad8d2).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0xbbe4fb).into(),
                    bg_hover: rgb(0xa7dbf8).into(),
                    bar: rgb(0x1e94d9).into(),
                    title: rgb(0x113d59).into(),
                    meta: rgb(0x235b7e).into(),
                    border: rgb(0xa7d7f4).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xc8caff).into(),
                    bg_hover: rgb(0xbabcfd).into(),
                    bar: rgb(0x6d72e8).into(),
                    title: rgb(0x252866).into(),
                    meta: rgb(0x41458c).into(),
                    border: rgb(0xb8baf7).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xfbcfe8).into(),
                    bg_hover: rgb(0xf9b8dc).into(),
                    bar: rgb(0xdb2777).into(),
                    title: rgb(0x69143d).into(),
                    meta: rgb(0x8e2457).into(),
                    border: rgb(0xf4b6d9).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xe7d2bc).into(),
                    bg_hover: rgb(0xdec2a4).into(),
                    bar: rgb(0x9a6b42).into(),
                    title: rgb(0x4a2f18).into(),
                    meta: rgb(0x6e4a2b).into(),
                    border: rgb(0xd9be9f).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0xe3e5eb).into(),
                    bg_hover: rgb(0xd7dae3).into(),
                    bar: rgb(0x9ca3af).into(),
                    title: rgb(0x3a3f4b).into(),
                    meta: rgb(0x687082).into(),
                    border: rgb(0xd5d8e1).into(),
                },
            }
        }
    }

    fn card_day0_solid(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xe3736e).into(),
                    bg_hover: rgb(0xee817c).into(),
                    bar: rgb(0xe3736e).into(),
                    title: rgb(0x2e0908).into(),
                    meta: rgb(0x4d1412).into(),
                    border: rgb(0xffa19c).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xdda132).into(),
                    bg_hover: rgb(0xe8ad3d).into(),
                    bar: rgb(0xdda132).into(),
                    title: rgb(0x261602).into(),
                    meta: rgb(0x452905).into(),
                    border: rgb(0xf6c564).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xe4c236).into(),
                    bg_hover: rgb(0xefcd42).into(),
                    bar: rgb(0xe4c236).into(),
                    title: rgb(0x261d02).into(),
                    meta: rgb(0x473706).into(),
                    border: rgb(0xfae072).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x20a486).into(),
                    bg_hover: rgb(0x26b595).into(),
                    bar: rgb(0x20a486).into(),
                    title: rgb(0x041c16).into(),
                    meta: rgb(0x093329).into(),
                    border: rgb(0x3bd4b1).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x24a5ad).into(),
                    bg_hover: rgb(0x2cb5be).into(),
                    bar: rgb(0x24a5ad).into(),
                    title: rgb(0x041e21).into(),
                    meta: rgb(0x09363b).into(),
                    border: rgb(0x52d4dc).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x41aee0).into(),
                    bg_hover: rgb(0x4fbaec).into(),
                    bar: rgb(0x41aee0).into(),
                    title: rgb(0x041e2b).into(),
                    meta: rgb(0x0b354a).into(),
                    border: rgb(0x7ad0f7).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x868aef).into(),
                    bg_hover: rgb(0x969af7).into(),
                    bar: rgb(0x868aef).into(),
                    title: rgb(0x0d0e30).into(),
                    meta: rgb(0x1e2157).into(),
                    border: rgb(0xb2b5ff).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xdf6da4).into(),
                    bg_hover: rgb(0xeb7bb1).into(),
                    bar: rgb(0xdf6da4).into(),
                    title: rgb(0x2e081a).into(),
                    meta: rgb(0x521432).into(),
                    border: rgb(0xf9a4cd).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xb3885e).into(),
                    bg_hover: rgb(0xc0956b).into(),
                    bar: rgb(0xb3885e).into(),
                    title: rgb(0x211408).into(),
                    meta: rgb(0x3d2612).into(),
                    border: rgb(0xd7b18c).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x8991a3).into(),
                    bg_hover: rgb(0x98a0b2).into(),
                    bar: rgb(0x8991a3).into(),
                    title: rgb(0x10131a).into(),
                    meta: rgb(0x232836).into(),
                    border: rgb(0xb2bacb).into(),
                },
            }
        } else {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xfa817b).into(),
                    bg_hover: rgb(0xee706a).into(),
                    bar: rgb(0xfa817b).into(),
                    title: rgb(0x3b0e0c).into(),
                    meta: rgb(0x5e1b18).into(),
                    border: rgb(0xc44640).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xf5b73b).into(),
                    bg_hover: rgb(0xe8a82a).into(),
                    bar: rgb(0xf5b73b).into(),
                    title: rgb(0x331f04).into(),
                    meta: rgb(0x57370a).into(),
                    border: rgb(0xb37b0e).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xf6d544).into(),
                    bg_hover: rgb(0xe9c732).into(),
                    bar: rgb(0xf6d544).into(),
                    title: rgb(0x362802).into(),
                    meta: rgb(0x5c4608).into(),
                    border: rgb(0xb5950c).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x19b896).into(),
                    bg_hover: rgb(0x14a687).into(),
                    bar: rgb(0x19b896).into(),
                    title: rgb(0x052920).into(),
                    meta: rgb(0x0b4235).into(),
                    border: rgb(0x0f7a63).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x28b8c2).into(),
                    bg_hover: rgb(0x1da8b2).into(),
                    bar: rgb(0x28b8c2).into(),
                    title: rgb(0x04292c).into(),
                    meta: rgb(0x0a4449).into(),
                    border: rgb(0x127a82).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x49c1f6).into(),
                    bg_hover: rgb(0x35b3eb).into(),
                    bar: rgb(0x49c1f6).into(),
                    title: rgb(0x062a3d).into(),
                    meta: rgb(0x0e4460).into(),
                    border: rgb(0x1884b5).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x989cff).into(),
                    bg_hover: rgb(0x878bf7).into(),
                    bar: rgb(0x989cff).into(),
                    title: rgb(0x121442).into(),
                    meta: rgb(0x25296b).into(),
                    border: rgb(0x5559c4).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xf47db7).into(),
                    bg_hover: rgb(0xe76aa7).into(),
                    bar: rgb(0xf47db7).into(),
                    title: rgb(0x3d0923).into(),
                    meta: rgb(0x63163c).into(),
                    border: rgb(0xb83876).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xc2986d).into(),
                    bg_hover: rgb(0xb4885c).into(),
                    bar: rgb(0xc2986d).into(),
                    title: rgb(0x291808).into(),
                    meta: rgb(0x472c12).into(),
                    border: rgb(0x876038).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0xc5cbd6).into(),
                    bg_hover: rgb(0xb5bcc9).into(),
                    bar: rgb(0xc5cbd6).into(),
                    title: rgb(0x191d26).into(),
                    meta: rgb(0x3a4252).into(),
                    border: rgb(0x8b93a3).into(),
                },
            }
        }
    }

    // ───────────────────────── 2. Apple Calendar HIG 系统色方案（macOS / iOS） ─────────────────────────

    fn card_apple_classic(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            // Apple HIG Dark System Colors (#FF453A / #FF9F0A / #FFD60A / #30D158 / #40C8E0 / #0A84FF / #BF5AF2 / #FF375F / #AC8E68 / #98989D)
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0x3f1b1a).into(),
                    bg_hover: rgb(0x4e2120).into(),
                    bar: rgb(0xff453a).into(),
                    title: rgb(0xffd2cf).into(),
                    meta: rgb(0xff8e87).into(),
                    border: rgb(0x632927).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0x3e2a12).into(),
                    bg_hover: rgb(0x4d3416).into(),
                    bar: rgb(0xff9f0a).into(),
                    title: rgb(0xffe5bd).into(),
                    meta: rgb(0xffbd59).into(),
                    border: rgb(0x61421b).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0x3c3412).into(),
                    bg_hover: rgb(0x4a4016).into(),
                    bar: rgb(0xffd60a).into(),
                    title: rgb(0xfff4bd).into(),
                    meta: rgb(0xffe059).into(),
                    border: rgb(0x5e511b).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x163620).into(),
                    bg_hover: rgb(0x1c4429).into(),
                    bar: rgb(0x30d158).into(),
                    title: rgb(0xc8f7d4).into(),
                    meta: rgb(0x7be495).into(),
                    border: rgb(0x225432).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x14333a).into(),
                    bg_hover: rgb(0x194049).into(),
                    bar: rgb(0x40c8e0).into(),
                    title: rgb(0xcaf2fa).into(),
                    meta: rgb(0x7ddced).into(),
                    border: rgb(0x1f505c).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x122a45).into(),
                    bg_hover: rgb(0x173557).into(),
                    bar: rgb(0x0a84ff).into(),
                    title: rgb(0xcce4ff).into(),
                    meta: rgb(0x70b5ff).into(),
                    border: rgb(0x1b426d).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x301d3e).into(),
                    bg_hover: rgb(0x3c244e).into(),
                    bar: rgb(0xbf5af2).into(),
                    title: rgb(0xedd6fc).into(),
                    meta: rgb(0xd796f8).into(),
                    border: rgb(0x4c2d63).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0x401824).into(),
                    bg_hover: rgb(0x501e2d).into(),
                    bar: rgb(0xff375f).into(),
                    title: rgb(0xffcdd8).into(),
                    meta: rgb(0xff809a).into(),
                    border: rgb(0x662538).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0x332b22).into(),
                    bg_hover: rgb(0x40362b).into(),
                    bar: rgb(0xac8e68).into(),
                    title: rgb(0xede4d8).into(),
                    meta: rgb(0xcab497).into(),
                    border: rgb(0x4f4335).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x2c2c2e).into(),
                    bg_hover: rgb(0x38383a).into(),
                    bar: rgb(0x98989d).into(),
                    title: rgb(0xe5e5ea).into(),
                    meta: rgb(0xb0b0b5).into(),
                    border: rgb(0x48484a).into(),
                },
            }
        } else {
            // Apple HIG Light System Colors (#FF3B30 / #FF9500 / #FFCC00 / #34C759 / #30B0C7 / #007AFF / #AF52DE / #FF2D55 / #A2845E / #8E8E93)
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xffdad8).into(),
                    bg_hover: rgb(0xffc9c6).into(),
                    bar: rgb(0xff3b30).into(),
                    title: rgb(0x7a120d).into(),
                    meta: rgb(0xa6211b).into(),
                    border: rgb(0xffbdb9).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xffe7c7).into(),
                    bg_hover: rgb(0xffdbb0).into(),
                    bar: rgb(0xff9500).into(),
                    title: rgb(0x754100).into(),
                    meta: rgb(0x9c5900).into(),
                    border: rgb(0xffd094).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xfff4c2).into(),
                    bg_hover: rgb(0xffeda3).into(),
                    bar: rgb(0xe0ae00).into(),
                    title: rgb(0x634b00).into(),
                    meta: rgb(0x8a6900).into(),
                    border: rgb(0xf7e17c).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0xd4f4dc).into(),
                    bg_hover: rgb(0xc0eecc).into(),
                    bar: rgb(0x34c759).into(),
                    title: rgb(0x0f5421).into(),
                    meta: rgb(0x1b7333).into(),
                    border: rgb(0xaae6ba).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0xd2eff5).into(),
                    bg_hover: rgb(0xbde7f0).into(),
                    bar: rgb(0x30b0c7).into(),
                    title: rgb(0x0c4c57).into(),
                    meta: rgb(0x176978).into(),
                    border: rgb(0xa8dce8).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0xd4e8ff).into(),
                    bg_hover: rgb(0xbdddff).into(),
                    bar: rgb(0x007aff).into(),
                    title: rgb(0x003775).into(),
                    meta: rgb(0x0051ab).into(),
                    border: rgb(0xa8d0ff).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xefdbfa).into(),
                    bg_hover: rgb(0xe4c6f7).into(),
                    bar: rgb(0xaf52de).into(),
                    title: rgb(0x521870).into(),
                    meta: rgb(0x732899).into(),
                    border: rgb(0xdab4f2).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xffd6de).into(),
                    bg_hover: rgb(0xffc2ce).into(),
                    bar: rgb(0xff2d55).into(),
                    title: rgb(0x7a0b22).into(),
                    meta: rgb(0xa61634).into(),
                    border: rgb(0xffb0c0).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xebe2d6).into(),
                    bg_hover: rgb(0xe0d3c2).into(),
                    bar: rgb(0xa2845e).into(),
                    title: rgb(0x4d3a24).into(),
                    meta: rgb(0x6e5538).into(),
                    border: rgb(0xd4c3ae).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0xe5e5ea).into(),
                    bg_hover: rgb(0xd8d8df).into(),
                    bar: rgb(0x8e8e93).into(),
                    title: rgb(0x3a3a3c).into(),
                    meta: rgb(0x636366).into(),
                    border: rgb(0xd1d1d6).into(),
                },
            }
        }
    }

    fn card_apple_solid(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xff453a).into(),
                    bg_hover: rgb(0xff5b52).into(),
                    bar: rgb(0xff453a).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe5e3).into(),
                    border: rgb(0xff7b73).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xff9f0a).into(),
                    bg_hover: rgb(0xffad2e).into(),
                    bar: rgb(0xff9f0a).into(),
                    title: rgb(0x291700).into(),
                    meta: rgb(0x4a2a00).into(),
                    border: rgb(0xffbe57).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xffd60a).into(),
                    bg_hover: rgb(0xffdf3b).into(),
                    bar: rgb(0xffd60a).into(),
                    title: rgb(0x292100).into(),
                    meta: rgb(0x4c3d00).into(),
                    border: rgb(0xffe666).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x30d158).into(),
                    bg_hover: rgb(0x47db6c).into(),
                    bar: rgb(0x30d158).into(),
                    title: rgb(0x04240c).into(),
                    meta: rgb(0x0a4017).into(),
                    border: rgb(0x6ce38a).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x40c8e0).into(),
                    bg_hover: rgb(0x57d2e8).into(),
                    bar: rgb(0x40c8e0).into(),
                    title: rgb(0x042329).into(),
                    meta: rgb(0x093c45).into(),
                    border: rgb(0x7adcf0).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x0a84ff).into(),
                    bg_hover: rgb(0x2994ff).into(),
                    bar: rgb(0x0a84ff).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xdbeeff).into(),
                    border: rgb(0x5cadff).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xbf5af2).into(),
                    bg_hover: rgb(0xca73f5).into(),
                    bar: rgb(0xbf5af2).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf4e3fe).into(),
                    border: rgb(0xd796f8).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xff375f).into(),
                    bg_hover: rgb(0xff5274).into(),
                    bar: rgb(0xff375f).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe0e7).into(),
                    border: rgb(0xff7893).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xac8e68).into(),
                    bg_hover: rgb(0xb89c78).into(),
                    bar: rgb(0xac8e68).into(),
                    title: rgb(0x1f170d).into(),
                    meta: rgb(0x3b2c1a).into(),
                    border: rgb(0xcab497).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x8e8e93).into(),
                    bg_hover: rgb(0x9d9da2).into(),
                    bar: rgb(0x8e8e93).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe5e5ea).into(),
                    border: rgb(0xb0b0b5).into(),
                },
            }
        } else {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xff3b30).into(),
                    bg_hover: rgb(0xe83127).into(),
                    bar: rgb(0xff3b30).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe5e3).into(),
                    border: rgb(0xc9261d).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xff9500).into(),
                    bg_hover: rgb(0xe88700).into(),
                    bar: rgb(0xff9500).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xfff1db).into(),
                    border: rgb(0xc77300).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xffcc00).into(),
                    bg_hover: rgb(0xebbc00).into(),
                    bar: rgb(0xffcc00).into(),
                    title: rgb(0x332800).into(),
                    meta: rgb(0x594700).into(),
                    border: rgb(0xc29b00).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x34c759).into(),
                    bg_hover: rgb(0x2bb34d).into(),
                    bar: rgb(0x34c759).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe3faea).into(),
                    border: rgb(0x21943e).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x30b0c7).into(),
                    bg_hover: rgb(0x269db3).into(),
                    bar: rgb(0x30b0c7).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe0f7fc).into(),
                    border: rgb(0x1d8094).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x007aff).into(),
                    bg_hover: rgb(0x006be0).into(),
                    bar: rgb(0x007aff).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xdbeeff).into(),
                    border: rgb(0x0057b8).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xaf52de).into(),
                    bg_hover: rgb(0x9c42c9).into(),
                    bar: rgb(0xaf52de).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf4e3fe).into(),
                    border: rgb(0x8231ab).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xff2d55).into(),
                    bg_hover: rgb(0xe82047).into(),
                    bar: rgb(0xff2d55).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe0e7).into(),
                    border: rgb(0xc21537).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xa2845e).into(),
                    bg_hover: rgb(0x917450).into(),
                    bar: rgb(0xa2845e).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf2ebe1).into(),
                    border: rgb(0x785e3e).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x8e8e93).into(),
                    bg_hover: rgb(0x7c7c82).into(),
                    bar: rgb(0x8e8e93).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe5e5ea).into(),
                    border: rgb(0x636366).into(),
                },
            }
        }
    }

    // ───────────────────────── 3. Microsoft Outlook / Fluent 2 日历分类配色方案 ─────────────────────────

    fn card_microsoft_classic(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            // Microsoft Fluent Dark Calendar Category Colors
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0x3f2023).into(),
                    bg_hover: rgb(0x4d272b).into(),
                    bar: rgb(0xf1707b).into(),
                    title: rgb(0xfcd9dc).into(),
                    meta: rgb(0xf59ca3).into(),
                    border: rgb(0x5e3035).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0x422616).into(),
                    bg_hover: rgb(0x522f1c).into(),
                    bar: rgb(0xf98b48).into(),
                    title: rgb(0xffe0cc).into(),
                    meta: rgb(0xfcb080).into(),
                    border: rgb(0x633a22).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0x3d3213).into(),
                    bg_hover: rgb(0x4c3e18).into(),
                    bar: rgb(0xffd335).into(),
                    title: rgb(0xfff2c2).into(),
                    meta: rgb(0xffe070).into(),
                    border: rgb(0x5e4d1e).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x193619).into(),
                    bg_hover: rgb(0x204520).into(),
                    bar: rgb(0x54b054).into(),
                    title: rgb(0xd2f2d2).into(),
                    meta: rgb(0x86cf86).into(),
                    border: rgb(0x295729).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x133531).into(),
                    bg_hover: rgb(0x18423d).into(),
                    bar: rgb(0x23ad9e).into(),
                    title: rgb(0xc8f2ed).into(),
                    meta: rgb(0x6bd1c6).into(),
                    border: rgb(0x1d524c).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x142c44).into(),
                    bg_hover: rgb(0x193754).into(),
                    bar: rgb(0x3998f5).into(),
                    title: rgb(0xd0e7fd).into(),
                    meta: rgb(0x7cbbfa).into(),
                    border: rgb(0x1f456b).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x331c38).into(),
                    bg_hover: rgb(0x402347).into(),
                    bar: rgb(0xb151c3).into(),
                    title: rgb(0xf0d6f5).into(),
                    meta: rgb(0xcf8ada).into(),
                    border: rgb(0x502c59).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0x3f1b21).into(),
                    bg_hover: rgb(0x4e2229).into(),
                    bar: rgb(0xe35564).into(),
                    title: rgb(0xfbd6da).into(),
                    meta: rgb(0xed8b95).into(),
                    border: rgb(0x612932).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0x36261a).into(),
                    bg_hover: rgb(0x443021).into(),
                    bar: rgb(0xc68b59).into(),
                    title: rgb(0xf2e0d0).into(),
                    meta: rgb(0xd9ac86).into(),
                    border: rgb(0x543c29).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x2b2b2a).into(),
                    bg_hover: rgb(0x363635).into(),
                    bar: rgb(0x8a8886).into(),
                    title: rgb(0xe1dfdd).into(),
                    meta: rgb(0xa6a4a1).into(),
                    border: rgb(0x424140).into(),
                },
            }
        } else {
            // Microsoft Outlook Fluent 2 Light Category Palette (#D83B01 / #F7630C / #FFB900 / #107C10 / #008272 / #0078D4 / #881798 / #B10E1E / #8E562E / #505050)
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xfbe0d6).into(),
                    bg_hover: rgb(0xf7d0c2).into(),
                    bar: rgb(0xd83b01).into(),
                    title: rgb(0x691d00).into(),
                    meta: rgb(0x942900).into(),
                    border: rgb(0xf0beac).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xfde4d4).into(),
                    bg_hover: rgb(0xfbd4bc).into(),
                    bar: rgb(0xf7630c).into(),
                    title: rgb(0x732c00).into(),
                    meta: rgb(0x9e3e04).into(),
                    border: rgb(0xf7c3a3).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xfff2c2).into(),
                    bg_hover: rgb(0xffe89e).into(),
                    bar: rgb(0xc19c00).into(),
                    title: rgb(0x594800).into(),
                    meta: rgb(0x806700).into(),
                    border: rgb(0xf5dc78).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0xd8edd8).into(),
                    bg_hover: rgb(0xc4e3c4).into(),
                    bar: rgb(0x107c10).into(),
                    title: rgb(0x084008).into(),
                    meta: rgb(0x0d5c0d).into(),
                    border: rgb(0xb0d9b0).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0xd4eeea).into(),
                    bg_hover: rgb(0xbee6e0).into(),
                    bar: rgb(0x008272).into(),
                    title: rgb(0x00423a).into(),
                    meta: rgb(0x005e53).into(),
                    border: rgb(0xa7dbd3).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0xd6e9fa).into(),
                    bg_hover: rgb(0xc0ddf7).into(),
                    bar: rgb(0x0078d4).into(),
                    title: rgb(0x003b6b).into(),
                    meta: rgb(0x005596).into(),
                    border: rgb(0xaad1f4).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xeddaf0).into(),
                    bg_hover: rgb(0xe1c4e6).into(),
                    bar: rgb(0x881798).into(),
                    title: rgb(0x450b4d).into(),
                    meta: rgb(0x63116e).into(),
                    border: rgb(0xd4aedb).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xf7d6d9).into(),
                    bg_hover: rgb(0xf2c1c6).into(),
                    bar: rgb(0xb10e1e).into(),
                    title: rgb(0x5c070f).into(),
                    meta: rgb(0x820a16).into(),
                    border: rgb(0xebacb2).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0xede1d6).into(),
                    bg_hover: rgb(0xe2d0c0).into(),
                    bar: rgb(0x8e562e).into(),
                    title: rgb(0x472a16).into(),
                    meta: rgb(0x663e21).into(),
                    border: rgb(0xd6bfa9).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0xe6e5e4).into(),
                    bg_hover: rgb(0xd8d6d4).into(),
                    bar: rgb(0x605e5c).into(),
                    title: rgb(0x323130).into(),
                    meta: rgb(0x52504e).into(),
                    border: rgb(0xcbc9c7).into(),
                },
            }
        }
    }

    fn card_microsoft_solid(color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xd83b01).into(),
                    bg_hover: rgb(0xe8470c).into(),
                    bar: rgb(0xd83b01).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe6dc).into(),
                    border: rgb(0xf26f40).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xe66417).into(),
                    bg_hover: rgb(0xf57225).into(),
                    bar: rgb(0xe66417).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe9db).into(),
                    border: rgb(0xf9965c).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xf2be18).into(),
                    bg_hover: rgb(0xffcb29).into(),
                    bar: rgb(0xf2be18).into(),
                    title: rgb(0x261d00).into(),
                    meta: rgb(0x4a3900).into(),
                    border: rgb(0xffe070).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x1f8c1f).into(),
                    bg_hover: rgb(0x289e28).into(),
                    bar: rgb(0x1f8c1f).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xddf7dd).into(),
                    border: rgb(0x54b854).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x008a7a).into(),
                    bg_hover: rgb(0x059c8b).into(),
                    bar: rgb(0x008a7a).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xd6f7f3).into(),
                    border: rgb(0x38bdb0).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x0078d4).into(),
                    bg_hover: rgb(0x1888de).into(),
                    bar: rgb(0x0078d4).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xd9eeff).into(),
                    border: rgb(0x4ea6eb).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x9425a3).into(),
                    bg_hover: rgb(0xa632b5).into(),
                    bar: rgb(0x9425a3).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf4dcf7).into(),
                    border: rgb(0xc268ce).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xc22534).into(),
                    bg_hover: rgb(0xd43141).into(),
                    bar: rgb(0xc22534).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffdfe2).into(),
                    border: rgb(0xe86471).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0x996038).into(),
                    bg_hover: rgb(0xab6d42).into(),
                    bar: rgb(0x996038).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf5e5d8).into(),
                    border: rgb(0xc4906a).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x696765).into(),
                    bg_hover: rgb(0x7a7876).into(),
                    bar: rgb(0x696765).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe8e6e4).into(),
                    border: rgb(0x969491).into(),
                },
            }
        } else {
            match color {
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xd83b01).into(),
                    bg_hover: rgb(0xc23400).into(),
                    bar: rgb(0xd83b01).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffe6dc).into(),
                    border: rgb(0xa32b00).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xf7630c).into(),
                    bg_hover: rgb(0xe05606).into(),
                    bar: rgb(0xf7630c).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xffebde).into(),
                    border: rgb(0xbd4702).into(),
                },
                CalendarColor::Sun => CardColors {
                    bg: rgb(0xffb900).into(),
                    bg_hover: rgb(0xeba900).into(),
                    bar: rgb(0xffb900).into(),
                    title: rgb(0x332400).into(),
                    meta: rgb(0x594000).into(),
                    border: rgb(0xc28c00).into(),
                },
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x107c10).into(),
                    bg_hover: rgb(0x0d6b0d).into(),
                    bar: rgb(0x107c10).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xdcf5dc).into(),
                    border: rgb(0x095409).into(),
                },
                CalendarColor::Teal => CardColors {
                    bg: rgb(0x008272).into(),
                    bg_hover: rgb(0x007062).into(),
                    bar: rgb(0x008272).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xd4f5f0).into(),
                    border: rgb(0x00594e).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x0078d4).into(),
                    bg_hover: rgb(0x0068b8).into(),
                    bar: rgb(0x0078d4).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xd9eeff).into(),
                    border: rgb(0x005496).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x881798).into(),
                    bg_hover: rgb(0x761285).into(),
                    bar: rgb(0x881798).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf5dcf7).into(),
                    border: rgb(0x5f0d6b).into(),
                },
                CalendarColor::Rose => CardColors {
                    bg: rgb(0xb10e1e).into(),
                    bg_hover: rgb(0x9c0b19).into(),
                    bar: rgb(0xb10e1e).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xfcdce0).into(),
                    border: rgb(0x800814).into(),
                },
                CalendarColor::Mocha => CardColors {
                    bg: rgb(0x8e562e).into(),
                    bg_hover: rgb(0x7a4926).into(),
                    bar: rgb(0x8e562e).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xf2e3d6).into(),
                    border: rgb(0x633a1d).into(),
                },
                CalendarColor::Slate => CardColors {
                    bg: rgb(0x605e5c).into(),
                    bg_hover: rgb(0x4f4d4b).into(),
                    bar: rgb(0x605e5c).into(),
                    title: rgb(0xffffff).into(),
                    meta: rgb(0xe6e5e4).into(),
                    border: rgb(0x3d3b3a).into(),
                },
            }
        }
    }
}

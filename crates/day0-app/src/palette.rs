use gpui::{Hsla, rgb};

use day0_core::model::{CalendarColor, CardStyle};

/// 针对参考图逐色校准的视觉色板（明/暗双主题）。
#[derive(Clone, Copy, Debug)]
pub struct Day0Palette {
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

impl Day0Palette {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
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

    pub fn card(self, color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x16382b).into(),
                    bg_hover: rgb(0x1c4536).into(),
                    bar: rgb(0x22c58b).into(),
                    title: rgb(0xcdf8e5).into(),
                    meta: rgb(0x7adbb6).into(),
                    border: rgb(0x215240).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0x3d2c14).into(),
                    bg_hover: rgb(0x4a3619).into(),
                    bar: rgb(0xf59e0b).into(),
                    title: rgb(0xfee6bc).into(),
                    meta: rgb(0xeab86a).into(),
                    border: rgb(0x573f1d).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x252748).into(),
                    bg_hover: rgb(0x2e3159).into(),
                    bar: rgb(0x818cf8).into(),
                    title: rgb(0xe0e2ff).into(),
                    meta: rgb(0xa5abef).into(),
                    border: rgb(0x373a69).into(),
                },
                CalendarColor::Coral => CardColors {
                    bg: rgb(0x3f2124).into(),
                    bg_hover: rgb(0x4d282c).into(),
                    bar: rgb(0xfb7185).into(),
                    title: rgb(0xffe0e4).into(),
                    meta: rgb(0xf2a1ad).into(),
                    border: rgb(0x5b3035).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x162f42).into(),
                    bg_hover: rgb(0x1c3b52).into(),
                    bar: rgb(0x38bdf8).into(),
                    title: rgb(0xd7f1fe).into(),
                    meta: rgb(0x7cc8eb).into(),
                    border: rgb(0x204763).into(),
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
            // 逐色校准参考图：薄荷绿 #97E7C2、暖琥珀 #FBD59B、薰衣草紫 #C8CAFF、中性灰 #E3E5EB
            match color {
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x99e7c3).into(),
                    bg_hover: rgb(0x88e1b8).into(),
                    bar: rgb(0x18a96b).into(),
                    title: rgb(0x114932).into(),
                    meta: rgb(0x1c6647).into(),
                    border: rgb(0x84dbb3).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xfad59b).into(),
                    bg_hover: rgb(0xf7c982).into(),
                    bar: rgb(0xe59217).into(),
                    title: rgb(0x5a3608).into(),
                    meta: rgb(0x7d4e14).into(),
                    border: rgb(0xf2c580).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0xc8caff).into(),
                    bg_hover: rgb(0xbabcfd).into(),
                    bar: rgb(0x6d72e8).into(),
                    title: rgb(0x252866).into(),
                    meta: rgb(0x41458c).into(),
                    border: rgb(0xb8baf7).into(),
                },
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xffcbc8).into(),
                    bg_hover: rgb(0xfdb9b5).into(),
                    bar: rgb(0xe85952).into(),
                    title: rgb(0x661d1a).into(),
                    meta: rgb(0x8a322e).into(),
                    border: rgb(0xf7b8b4).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0xbbe4fb).into(),
                    bg_hover: rgb(0xa7dbf8).into(),
                    bar: rgb(0x1e94d9).into(),
                    title: rgb(0x113d59).into(),
                    meta: rgb(0x235b7e).into(),
                    border: rgb(0xa7d7f4).into(),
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

    /// 按当前日程卡片风格返回色板：
    /// - `CardStyle::Classic`：柔和粉彩 + 左侧深色圆角竖条
    /// - `CardStyle::Solid`：高饱和饱满色块（校准参考图青绿 `#19B896` 等 6 色）+ WCAG AAA/AA 极深墨色文字
    pub fn card_styled(self, color: CalendarColor, dark: bool, style: CardStyle) -> CardColors {
        match style {
            CardStyle::Classic => self.card(color, dark),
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
            CardStyle::Classic => {
                let bg = if !dark && color == CalendarColor::Slate {
                    rgb(0x4b5563).into()
                } else {
                    cc.bar
                };
                let fg = if dark && matches!(color, CalendarColor::Amber | CalendarColor::Sky | CalendarColor::Slate) {
                    rgb(0x111318).into()
                } else {
                    gpui::white()
                };
                (bg, fg, gpui::white().alpha(if dark { 0.20 } else { 0.28 }))
            }
        }
    }

    pub fn card_solid(self, color: CalendarColor, dark: bool) -> CardColors {
        if dark {
            match color {
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x20a486).into(),
                    bg_hover: rgb(0x26b595).into(),
                    bar: rgb(0x20a486).into(),
                    title: rgb(0x041c16).into(),
                    meta: rgb(0x093329).into(),
                    border: rgb(0x3bd4b1).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xdda132).into(),
                    bg_hover: rgb(0xe8ad3d).into(),
                    bar: rgb(0xdda132).into(),
                    title: rgb(0x261602).into(),
                    meta: rgb(0x452905).into(),
                    border: rgb(0xf6c564).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x868aef).into(),
                    bg_hover: rgb(0x969af7).into(),
                    bar: rgb(0x868aef).into(),
                    title: rgb(0x0d0e30).into(),
                    meta: rgb(0x1e2157).into(),
                    border: rgb(0xb2b5ff).into(),
                },
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xe3736e).into(),
                    bg_hover: rgb(0xee817c).into(),
                    bar: rgb(0xe3736e).into(),
                    title: rgb(0x2e0908).into(),
                    meta: rgb(0x4d1412).into(),
                    border: rgb(0xffa19c).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x41aee0).into(),
                    bg_hover: rgb(0x4fbaec).into(),
                    bar: rgb(0x41aee0).into(),
                    title: rgb(0x041e2b).into(),
                    meta: rgb(0x0b354a).into(),
                    border: rgb(0x7ad0f7).into(),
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
                CalendarColor::Mint => CardColors {
                    bg: rgb(0x19b896).into(),
                    bg_hover: rgb(0x14a687).into(),
                    bar: rgb(0x19b896).into(),
                    title: rgb(0x052920).into(),
                    meta: rgb(0x0b4235).into(),
                    border: rgb(0x0f7a63).into(),
                },
                CalendarColor::Amber => CardColors {
                    bg: rgb(0xf5b73b).into(),
                    bg_hover: rgb(0xe8a82a).into(),
                    bar: rgb(0xf5b73b).into(),
                    title: rgb(0x331f04).into(),
                    meta: rgb(0x57370a).into(),
                    border: rgb(0xb37b0e).into(),
                },
                CalendarColor::Lavender => CardColors {
                    bg: rgb(0x989cff).into(),
                    bg_hover: rgb(0x878bf7).into(),
                    bar: rgb(0x989cff).into(),
                    title: rgb(0x121442).into(),
                    meta: rgb(0x25296b).into(),
                    border: rgb(0x5559c4).into(),
                },
                CalendarColor::Coral => CardColors {
                    bg: rgb(0xfa817b).into(),
                    bg_hover: rgb(0xee706a).into(),
                    bar: rgb(0xfa817b).into(),
                    title: rgb(0x3b0e0c).into(),
                    meta: rgb(0x5e1b18).into(),
                    border: rgb(0xc44640).into(),
                },
                CalendarColor::Sky => CardColors {
                    bg: rgb(0x49c1f6).into(),
                    bg_hover: rgb(0x35b3eb).into(),
                    bar: rgb(0x49c1f6).into(),
                    title: rgb(0x062a3d).into(),
                    meta: rgb(0x0e4460).into(),
                    border: rgb(0x1884b5).into(),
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
}

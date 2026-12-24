use gpui::{
    App, Div, FontWeight, Global, Hsla, IntoElement, Refineable as _, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div, px, svg,
};
use gpui_kit_assets::IconName;

/// Horizontal flex row with vertically centered items.
#[track_caller]
#[inline]
pub fn h_flex() -> Div {
    div().flex().flex_row().items_center()
}

/// Vertical flex column.
#[track_caller]
#[inline]
pub fn v_flex() -> Div {
    div().flex().flex_col()
}

/// Ergonomic font-weight and layout helpers on any GPUI [`Styled`] element.
pub trait StyledExt: Styled + Sized {
    #[inline]
    fn refine_style(mut self, style: &StyleRefinement) -> Self {
        self.style().refine(style);
        self
    }

    #[inline]
    fn h_flex(self) -> Self {
        self.flex().flex_row().items_center()
    }

    #[inline]
    fn v_flex(self) -> Self {
        self.flex().flex_col()
    }

    #[inline]
    fn font_thin(self) -> Self {
        self.font_weight(FontWeight::THIN)
    }

    #[inline]
    fn font_extralight(self) -> Self {
        self.font_weight(FontWeight::EXTRA_LIGHT)
    }

    #[inline]
    fn font_light(self) -> Self {
        self.font_weight(FontWeight::LIGHT)
    }

    #[inline]
    fn font_normal(self) -> Self {
        self.font_weight(FontWeight::NORMAL)
    }

    #[inline]
    fn font_medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }

    #[inline]
    fn font_semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }

    #[inline]
    fn font_bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    #[inline]
    fn font_extrabold(self) -> Self {
        self.font_weight(FontWeight::EXTRA_BOLD)
    }

    #[inline]
    fn font_black(self) -> Self {
        self.font_weight(FontWeight::BLACK)
    }
}

impl<E: Styled> StyledExt for E {}

/// Standard control and icon sizing scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Size {
    XSmall,
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    #[inline]
    pub const fn icon_px(self) -> f32 {
        match self {
            Self::XSmall => 12.0,
            Self::Small => 14.0,
            Self::Medium => 16.0,
            Self::Large => 24.0,
        }
    }
}

/// Shared sizing builder trait for kit controls and icons.
pub trait Sizable: Sized {
    fn with_size(self, size: Size) -> Self;

    #[inline]
    fn xsmall(self) -> Self {
        self.with_size(Size::XSmall)
    }

    #[inline]
    fn small(self) -> Self {
        self.with_size(Size::Small)
    }

    #[inline]
    fn medium(self) -> Self {
        self.with_size(Size::Medium)
    }

    #[inline]
    fn large(self) -> Self {
        self.with_size(Size::Large)
    }
}

/// Lightweight SVG icon backed by [`gpui_kit_assets::IconName`].
#[derive(Clone, IntoElement)]
pub struct Icon {
    style: StyleRefinement,
    path: SharedString,
    text_color: Option<Hsla>,
    size: Option<Size>,
}

impl Icon {
    #[inline]
    pub fn new(icon: IconName) -> Self {
        Self {
            style: StyleRefinement::default(),
            path: icon.path(),
            text_color: None,
            size: None,
        }
    }

    #[inline]
    pub fn path(self) -> SharedString {
        self.path
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }

    fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.text_color = Some(color.into());
        self
    }
}

impl Sizable for Icon {
    fn with_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let text_style = window.text_style();
        let color = self.text_color.unwrap_or(text_style.color);
        let has_explicit_size =
            self.style.size.width.is_some() || self.style.size.height.is_some();

        let mut el = svg().path(self.path).flex_none().text_color(color);
        if let Some(size) = self.size {
            el = el.size(px(size.icon_px()));
        } else if !has_explicit_size {
            el = el.size(text_style.font_size.to_pixels(window.rem_size()));
        }
        el.style().refine(&self.style);
        el
    }
}

/// Global light/dark appearance mode read by kit controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// Minimal GPUI global holding the active [`ThemeMode`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Theme {
    pub mode: ThemeMode,
}

impl Global for Theme {}

impl Theme {
    /// Returns `true` when the active kit theme mode is [`ThemeMode::Dark`].
    #[inline]
    pub fn is_dark(cx: &App) -> bool {
        cx.try_global::<Self>()
            .map(|theme| theme.mode == ThemeMode::Dark)
            .unwrap_or(false)
    }

    /// Updates the active [`ThemeMode`] and refreshes open windows when changed.
    pub fn set_mode(mode: ThemeMode, cx: &mut App) {
        if cx
            .try_global::<Self>()
            .is_some_and(|theme| theme.mode == mode)
        {
            return;
        }
        cx.set_global(Self { mode });
        cx.refresh_windows();
    }
}

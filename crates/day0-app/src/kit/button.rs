use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Refineable as _, RenderOnce, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, hsla, prelude::FluentBuilder as _, px, rgb, white,
};
use gpui_kit_assets::IconName;

use crate::kit::layout::{Icon, Sizable, Size, Theme};

/// Visual style variants for [`Button`].
pub trait ButtonVariants: Sized {
    fn ghost(self) -> Self;
    fn primary(self) -> Self;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ButtonVariant {
    #[default]
    Ghost,
    Primary,
}

/// Lightweight native GPUI button supporting icon, label, ghost/primary variants, and TitleBar click safety.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    style: StyleRefinement,
    variant: ButtonVariant,
    size: Size,
    icon: Option<IconName>,
    label: Option<SharedString>,
    disabled: bool,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            variant: ButtonVariant::Ghost,
            size: Size::Medium,
            icon: None,
            label: None,
            disabled: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Sizable for Button {
    fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl ButtonVariants for Button {
    fn ghost(mut self) -> Self {
        self.variant = ButtonVariant::Ghost;
        self
    }

    fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = Theme::is_dark(cx);
        let (height_px, icon_px, text_px, pad_x_px, radius_px) = match self.size {
            Size::XSmall => (24.0, 14.0, 12.0, 8.0, 6.0),
            Size::Small => (28.0, 15.0, 13.0, 10.0, 7.0),
            Size::Medium => (32.0, 16.0, 13.5, 12.0, 8.0),
            Size::Large => (36.0, 16.0, 13.5, 14.0, 8.0),
        };

        let icon_only = self.icon.is_some() && self.label.is_none();

        let (bg, fg, hover_bg, active_bg) = match self.variant {
            ButtonVariant::Ghost => {
                let fg = if dark {
                    hsla(0.0, 0.0, 0.92, 1.0)
                } else {
                    hsla(0.0, 0.0, 0.16, 1.0)
                };
                let hover_bg = if dark {
                    hsla(0.0, 0.0, 1.0, 0.09)
                } else {
                    hsla(0.0, 0.0, 0.0, 0.06)
                };
                let active_bg = if dark {
                    hsla(0.0, 0.0, 1.0, 0.14)
                } else {
                    hsla(0.0, 0.0, 0.0, 0.10)
                };
                (gpui::transparent_black(), fg, hover_bg, active_bg)
            }
            ButtonVariant::Primary => {
                let base: gpui::Hsla = rgb(0xF26B1D).into();
                let hover: gpui::Hsla = if dark {
                    rgb(0xF57C36).into()
                } else {
                    rgb(0xE05E14).into()
                };
                let active: gpui::Hsla = rgb(0xCC530F).into();
                (base, white(), hover, active)
            }
        };

        let mut el = div()
            .id(self.id)
            .flex()
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .h(px(height_px))
            .rounded(px(radius_px))
            .bg(bg)
            .text_color(fg)
            .text_size(px(text_px))
            .font_weight(gpui::FontWeight::MEDIUM)
            .occlude()
            .when(icon_only, |this| this.w(px(height_px)))
            .when(!icon_only, |this| this.px(px(pad_x_px)))
            .when(self.disabled, |this| this.opacity(0.45))
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .active(move |s| s.bg(active_bg))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
            })
            .when(!self.disabled, |this| {
                this.when_some(self.on_click, |this, handler| {
                    this.on_click(move |event, window, cx| {
                        handler(event, window, cx);
                    })
                })
            })
            .when_some(self.icon, |this, icon| {
                this.child(Icon::new(icon).size(px(icon_px)))
            })
            .when_some(self.label, |this, label| this.child(label));

        el.style().refine(&self.style);
        el
    }
}

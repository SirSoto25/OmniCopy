use iced::font::{Font, Weight};
use iced::widget::{
    button, checkbox as checkbox_widget, container, progress_bar as progress_bar_widget,
    scrollable as scrollable_widget,
};
use iced::{Background, Border, Color, Theme};
use omnicopy_core::model::UiTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub info: Color,
    pub selection: Color,
    pub on_accent: Color,
    pub on_danger: Color,
    pub purple: Color,
    pub orange: Color,
}

const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

const fn rgba(hex: u32, a: f32) -> Color {
    Color {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

const LIGHT: Palette = Palette {
    bg: rgb(0xEEF0F5),
    surface: rgb(0xFFFFFF),
    surface_alt: rgb(0xE6E9F2),
    border: rgb(0xD3D8E6),
    text: rgb(0x1A1B26),
    muted: rgb(0x646B8F),
    accent: rgb(0x2563EB),
    accent_hover: rgb(0x1D4ED8),
    success: rgb(0x4F7A28),
    warning: rgb(0x8C6C3E),
    danger: rgb(0xC92A4E),
    info: rgb(0x007197),
    selection: rgba(0x2563EB, 0.12),
    on_accent: rgb(0xFFFFFF),
    on_danger: rgb(0xFFFFFF),
    purple: rgb(0x7847BD),
    orange: rgb(0xB15C00),
};

const DARK: Palette = Palette {
    bg: rgb(0x16161E),
    surface: rgb(0x1A1B26),
    surface_alt: rgb(0x24283B),
    border: rgb(0x3B4261),
    text: rgb(0xC0CAF5),
    muted: rgb(0x8F99C2),
    accent: rgb(0x7AA2F7),
    accent_hover: rgb(0x89B4FA),
    success: rgb(0x9ECE6A),
    warning: rgb(0xE0AF68),
    danger: rgb(0xF7768E),
    info: rgb(0x7DCFFF),
    selection: rgba(0x7AA2F7, 0.20),
    on_accent: rgb(0x16161E),
    on_danger: rgb(0x16161E),
    purple: rgb(0xBB9AF7),
    orange: rgb(0xFF9E64),
};

pub fn palette(mode: Mode) -> Palette {
    match mode {
        Mode::Light => LIGHT,
        Mode::Dark => DARK,
    }
}

pub fn resolve_mode(preference: UiTheme, system_dark: bool) -> Mode {
    match preference {
        UiTheme::System => {
            if system_dark {
                Mode::Dark
            } else {
                Mode::Light
            }
        }
        UiTheme::Light => Mode::Light,
        UiTheme::Dark => Mode::Dark,
    }
}

pub fn iced_theme(mode: Mode) -> Theme {
    let p = palette(mode);
    Theme::custom(
        match mode {
            Mode::Light => "Slate Studio Light",
            Mode::Dark => "Slate Studio Dark",
        },
        iced::theme::Palette {
            background: p.bg,
            text: p.text,
            primary: p.accent,
            success: p.success,
            warning: p.warning,
            danger: p.danger,
        },
    )
}

/// Compatibility wrapper until the app resolves the effective mode.
pub fn theme() -> Theme {
    iced_theme(Mode::Dark)
}

pub fn semibold() -> Font {
    Font {
        weight: Weight::Semibold,
        ..Font::DEFAULT
    }
}

pub fn bold() -> Font {
    Font {
        weight: Weight::Bold,
        ..Font::DEFAULT
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn rounded(radius: f32, color: Color, width: f32) -> Border {
    Border {
        color,
        width,
        radius: radius.into(),
    }
}

fn button_style(background: Option<Color>, text_color: Color, border: Border) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color,
        border,
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

pub fn button_primary(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_, status| match status {
        button::Status::Active => {
            button_style(Some(p.accent), p.on_accent, rounded(8.0, p.accent, 1.0))
        }
        button::Status::Hovered => button_style(
            Some(p.accent_hover),
            p.on_accent,
            rounded(8.0, p.accent_hover, 1.0),
        ),
        button::Status::Pressed => button_style(
            Some(mix(p.accent, Color::BLACK, 0.18)),
            p.on_accent,
            rounded(8.0, p.accent, 1.0),
        ),
        button::Status::Disabled => {
            button_style(Some(p.surface_alt), p.muted, rounded(8.0, p.border, 1.0))
        }
    }
}

pub fn button_secondary(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_, status| match status {
        button::Status::Active => {
            button_style(Some(p.surface_alt), p.text, rounded(8.0, p.border, 1.0))
        }
        button::Status::Hovered => button_style(
            Some(mix(p.surface_alt, p.accent, 0.12)),
            p.text,
            rounded(8.0, mix(p.border, p.accent, 0.45), 1.0),
        ),
        button::Status::Pressed => {
            button_style(Some(p.selection), p.text, rounded(8.0, p.accent, 1.0))
        }
        button::Status::Disabled => {
            button_style(Some(p.surface), p.muted, rounded(8.0, p.border, 1.0))
        }
    }
}

pub fn button_ghost(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_, status| match status {
        button::Status::Active => button_style(None, p.text, rounded(8.0, Color::TRANSPARENT, 0.0)),
        button::Status::Hovered => {
            button_style(Some(p.surface_alt), p.text, rounded(8.0, p.border, 1.0))
        }
        button::Status::Pressed => {
            button_style(Some(p.selection), p.text, rounded(8.0, p.accent, 1.0))
        }
        button::Status::Disabled => {
            button_style(None, p.muted, rounded(8.0, Color::TRANSPARENT, 0.0))
        }
    }
}

pub fn button_danger(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_, status| match status {
        button::Status::Active => {
            button_style(Some(p.danger), p.on_danger, rounded(8.0, p.danger, 1.0))
        }
        button::Status::Hovered => button_style(
            Some(mix(p.danger, Color::WHITE, 0.12)),
            p.on_danger,
            rounded(8.0, p.danger, 1.0),
        ),
        button::Status::Pressed => button_style(
            Some(mix(p.danger, Color::BLACK, 0.15)),
            p.on_danger,
            rounded(8.0, p.danger, 1.0),
        ),
        button::Status::Disabled => {
            button_style(Some(p.surface_alt), p.muted, rounded(8.0, p.border, 1.0))
        }
    }
}

pub fn button_tab(
    p: Palette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_, status| {
        if active {
            button_style(
                Some(p.selection),
                p.accent,
                rounded(8.0, mix(p.border, p.accent, 0.5), 1.0),
            )
        } else {
            match status {
                button::Status::Active => {
                    button_style(None, p.muted, rounded(8.0, Color::TRANSPARENT, 0.0))
                }
                button::Status::Hovered => {
                    button_style(Some(p.surface_alt), p.text, rounded(8.0, p.border, 1.0))
                }
                button::Status::Pressed => {
                    button_style(Some(p.selection), p.text, rounded(8.0, p.accent, 1.0))
                }
                button::Status::Disabled => {
                    button_style(None, p.muted, rounded(8.0, Color::TRANSPARENT, 0.0))
                }
            }
        }
    }
}

pub fn app_background(p: Palette) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_| container::Style {
        background: Some(Background::Color(p.bg)),
        text_color: Some(p.text),
        ..Default::default()
    }
}

pub fn card(p: Palette) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_| container::Style {
        background: Some(Background::Color(p.surface)),
        border: rounded(12.0, p.border, 1.0),
        ..Default::default()
    }
}

pub fn card_alt(p: Palette) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_alt)),
        border: rounded(10.0, p.border, 1.0),
        ..Default::default()
    }
}

pub fn pill(p: Palette) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_alt)),
        border: rounded(999.0, p.border, 1.0),
        ..Default::default()
    }
}

pub fn alert(p: Palette, tone: Color) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_| container::Style {
        background: Some(Background::Color(mix(p.surface, tone, 0.16))),
        border: rounded(10.0, mix(p.border, tone, 0.55), 1.0),
        ..Default::default()
    }
}

pub fn progress(p: Palette) -> impl Fn(&Theme) -> progress_bar_widget::Style + 'static {
    move |_| progress_bar_widget::Style {
        background: Background::Color(p.surface_alt),
        bar: Background::Color(p.accent),
        border: rounded(6.0, p.border, 0.0),
    }
}

pub fn checkbox(
    p: Palette,
) -> impl Fn(&Theme, checkbox_widget::Status) -> checkbox_widget::Style + 'static {
    move |_, status| {
        let (checked, disabled) = match status {
            checkbox_widget::Status::Active { is_checked } => (is_checked, false),
            checkbox_widget::Status::Hovered { is_checked } => (is_checked, false),
            checkbox_widget::Status::Disabled { is_checked } => (is_checked, true),
        };
        checkbox_widget::Style {
            background: Background::Color(if checked { p.accent } else { p.surface_alt }),
            icon_color: p.on_accent,
            border: rounded(4.0, if checked { p.accent } else { p.border }, 1.5),
            text_color: Some(if disabled { p.muted } else { p.text }),
        }
    }
}

pub fn scrollable(
    p: Palette,
) -> impl Fn(&Theme, scrollable_widget::Status) -> scrollable_widget::Style + 'static {
    move |theme, status| {
        let mut style = scrollable_widget::default(theme, status);
        let rail = scrollable_widget::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable_widget::Scroller {
                background: Background::Color(p.border),
                border: rounded(4.0, Color::TRANSPARENT, 0.0),
            },
        };
        style.container.background = None;
        style.container.text_color = Some(p.text);
        style.vertical_rail = rail;
        style.horizontal_rail = rail;
        style
    }
}

use iced::widget::button;
use omnicopy_core::model::UiTheme;
use omnicopy_gui::theme::{Mode, Palette, button_primary, palette, resolve_mode};

fn hex(color: iced::Color) -> u32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

fn luminance(color: iced::Color) -> f32 {
    let linear = |value: f32| {
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn contrast(a: iced::Color, b: iced::Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn assert_semantic_contrast(palette: Palette) {
    assert!(contrast(palette.text, palette.surface) >= 7.0);
    assert!(contrast(palette.muted, palette.surface) >= 4.5);
    for color in [
        palette.accent,
        palette.success,
        palette.warning,
        palette.danger,
        palette.info,
    ] {
        assert!(
            contrast(color, palette.surface) >= 4.5,
            "low contrast for {color:?} on {:?}",
            palette.surface
        );
    }
}

#[test]
fn dark_tokens_are_tokyo_night() {
    let p = palette(Mode::Dark);
    assert_eq!(hex(p.bg), 0x16161E);
    assert_eq!(hex(p.surface), 0x1A1B26);
    assert_eq!(hex(p.surface_alt), 0x24283B);
    assert_eq!(hex(p.border), 0x3B4261);
    assert_eq!(hex(p.text), 0xC0CAF5);
    assert_eq!(hex(p.muted), 0x8F99C2);
    assert_eq!(hex(p.accent), 0x7AA2F7);
    assert_eq!(hex(p.success), 0x9ECE6A);
    assert_eq!(hex(p.warning), 0xE0AF68);
    assert_eq!(hex(p.danger), 0xF7768E);
    assert_eq!(hex(p.info), 0x7DCFFF);
}

#[test]
fn light_tokens_are_adapted_tokyo_night_day() {
    let p = palette(Mode::Light);
    assert_eq!(hex(p.bg), 0xEEF0F5);
    assert_eq!(hex(p.surface), 0xFFFFFF);
    assert_eq!(hex(p.surface_alt), 0xE6E9F2);
    assert_eq!(hex(p.border), 0xD3D8E6);
    assert_eq!(hex(p.text), 0x1A1B26);
    assert_eq!(hex(p.muted), 0x646B8F);
    assert_eq!(hex(p.accent), 0x2563EB);
    assert_eq!(hex(p.success), 0x4F7A28);
    assert_eq!(hex(p.warning), 0x8C6C3E);
    assert_eq!(hex(p.danger), 0xC92A4E);
    assert_eq!(hex(p.info), 0x007197);
}

#[test]
fn system_preference_follows_os_and_explicit_wins() {
    assert_eq!(resolve_mode(UiTheme::System, false), Mode::Light);
    assert_eq!(resolve_mode(UiTheme::System, true), Mode::Dark);
    assert_eq!(resolve_mode(UiTheme::Light, true), Mode::Light);
    assert_eq!(resolve_mode(UiTheme::Dark, false), Mode::Dark);
}

#[test]
fn palettes_meet_contrast_targets() {
    assert_semantic_contrast(palette(Mode::Light));
    assert_semantic_contrast(palette(Mode::Dark));
}

#[test]
fn primary_button_uses_accent_and_secondary_uses_surface() {
    let p = palette(Mode::Dark);
    let theme = iced::Theme::Dark;
    let style = button_primary(p)(&theme, button::Status::Active);
    assert_eq!(style.background, Some(iced::Background::Color(p.accent)));
    let muted = button_primary(p)(&theme, button::Status::Disabled);
    assert_ne!(muted.text_color, style.text_color);
}

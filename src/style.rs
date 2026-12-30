//! The look from the design: colour tokens (light and dark), the Anek fonts, widget styles and icons.

use std::sync::LazyLock;

use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, slider, svg, text, text_editor, text_input};
use iced::font::{Family, Weight};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

/// The design's tokens.
#[derive(Clone, Copy, Debug)]
pub struct Pal {
    pub bg: Color,
    pub paper: Color,
    pub ink: Color,
    pub mute: Color,
    pub line: Color,
    pub brand: Color,
    pub on: Color,
    pub tint: Color,
    pub mark: Color,
    pub markline: Color,
    pub warn: Color,
    pub warnink: Color,
    pub err: Color,
    pub errink: Color,
    pub live: Color,
    pub dock: Color,
}

const fn hex(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const LIGHT: Pal = Pal {
    bg: hex(0xE6ECEF),
    paper: hex(0xFFFFFF),
    ink: hex(0x14212B),
    mute: hex(0x51606B),
    line: hex(0xC9D4DA),
    brand: hex(0x00596B),
    on: hex(0xFFFFFF),
    tint: hex(0xD9E9ED),
    mark: hex(0xFFE2A0),
    markline: hex(0x9A5B00),
    warn: hex(0xFFEBD1),
    warnink: hex(0x7A3B00),
    err: hex(0xFCE3E0),
    errink: hex(0x94201A),
    live: hex(0x66737D),
    dock: hex(0x00596B),
};

pub const DARK: Pal = Pal {
    bg: hex(0x122730),
    paper: hex(0x1A343F),
    ink: hex(0xEDF4F6),
    mute: hex(0xA9BBC4),
    line: hex(0x375562),
    brand: hex(0x86D3E2),
    on: hex(0x06262E),
    tint: hex(0x26495A),
    mark: hex(0x5F4714),
    markline: hex(0xFFC861),
    warn: hex(0x4B3413),
    warnink: hex(0xFFD595),
    err: hex(0x52231F),
    errink: hex(0xFFBDB5),
    live: hex(0xA3B4BD),
    dock: hex(0x006C80),
};

/// On the dock while listening.
pub const WHITE: Color = Color::WHITE;
pub const REC_INK: Color = hex(0x00444F);

pub fn pal(theme: &Theme) -> Pal {
    if theme.extended_palette().is_dark { DARK } else { LIGHT }
}

pub fn theme(dark: bool) -> Theme {
    let p = if dark { DARK } else { LIGHT };
    Theme::custom(
        if dark { "Tamil V2T Dark" } else { "Tamil V2T Light" },
        iced::theme::Palette {
            background: p.bg,
            text: p.ink,
            primary: p.brand,
            success: hex(0x2E7D32),
            warning: p.markline,
            danger: p.errink,
        },
    )
}

// --- fonts

pub const FONT_FILES: [&[u8]; 15] = [
    include_bytes!("../assets/fonts/AnekLatin-Regular.ttf"),
    include_bytes!("../assets/fonts/AnekLatin-Medium.ttf"),
    include_bytes!("../assets/fonts/AnekLatin-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AnekTamil-Regular.ttf"),
    include_bytes!("../assets/fonts/AnekTamil-Medium.ttf"),
    include_bytes!("../assets/fonts/AnekTamil-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AnekTelugu-Regular.ttf"),
    include_bytes!("../assets/fonts/AnekTelugu-Medium.ttf"),
    include_bytes!("../assets/fonts/AnekTelugu-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AnekKannada-Regular.ttf"),
    include_bytes!("../assets/fonts/AnekKannada-Medium.ttf"),
    include_bytes!("../assets/fonts/AnekKannada-SemiBold.ttf"),
    include_bytes!("../assets/fonts/AnekMalayalam-Regular.ttf"),
    include_bytes!("../assets/fonts/AnekMalayalam-Medium.ttf"),
    include_bytes!("../assets/fonts/AnekMalayalam-SemiBold.ttf"),
];

pub const REGULAR: Weight = Weight::Normal;
pub const MEDIUM: Weight = Weight::Medium;
pub const SEMI: Weight = Weight::Semibold;

/// The Anek family for the script `s` is mostly written in (each one also has Latin letters).
pub fn font_for(s: &str, weight: Weight) -> Font {
    let fam = match script(s) {
        Script::Tamil => "Anek Tamil",
        Script::Telugu => "Anek Telugu",
        Script::Kannada => "Anek Kannada",
        Script::Malayalam => "Anek Malayalam",
        Script::Latin => "Anek Latin",
    };
    Font { family: Family::Name(fam), weight, ..Font::DEFAULT }
}

pub const UI_FONT: Font = Font { family: Family::Name("Anek Latin"), weight: Weight::Normal, ..Font::DEFAULT };

#[derive(Clone, Copy, PartialEq, Debug)]
enum Script {
    Latin,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
}

fn script(s: &str) -> Script {
    let mut n = [0usize; 4];
    for c in s.chars() {
        match c as u32 {
            0x0B80..=0x0BFF => n[0] += 1,
            0x0C00..=0x0C7F => n[1] += 1,
            0x0C80..=0x0CFF => n[2] += 1,
            0x0D00..=0x0D7F => n[3] += 1,
            _ => {}
        }
    }
    let (i, &m) = n.iter().enumerate().max_by_key(|x| x.1).unwrap();
    if m == 0 {
        return Script::Latin;
    }
    [Script::Tamil, Script::Telugu, Script::Kannada, Script::Malayalam][i]
}

/// Text in the right font for its script.
pub fn t<'a>(s: impl Into<String>, size: f32, weight: Weight) -> iced::widget::Text<'a> {
    let s: String = s.into();
    let f = font_for(&s, weight);
    text(s).size(size).font(f)
}

/// At most `n` characters, with … when cut.
pub fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n.saturating_sub(1)).collect::<String>() + "…" }
}

// --- containers

pub fn paper(theme: &Theme) -> container::Style {
    let p = pal(theme);
    container::Style {
        background: Some(p.paper.into()),
        text_color: Some(p.ink),
        border: Border { radius: iced::border::Radius::new(8.0).bottom(0.0), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn paper_all(theme: &Theme) -> container::Style {
    let p = pal(theme);
    container::Style {
        background: Some(p.paper.into()),
        text_color: Some(p.ink),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn page(theme: &Theme) -> container::Style {
    let p = pal(theme);
    container::Style { background: Some(p.bg.into()), text_color: Some(p.ink), ..container::Style::default() }
}

pub fn filled(bg: Color, ink: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(bg.into()),
        text_color: Some(ink),
        border: Border { radius: radius.into(), ..Border::default() },
        ..container::Style::default()
    }
}

/// The dock under the paper.
pub fn dock(listening: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let p = pal(theme);
        container::Style {
            background: Some(if listening { p.dock } else { p.paper }.into()),
            text_color: Some(if listening { WHITE } else { p.ink }),
            border: Border { radius: iced::border::Radius::new(8.0).top(0.0), width: 0.0, color: p.line },
            ..container::Style::default()
        }
    }
}

pub fn hline(theme: &Theme) -> container::Style {
    container::Style { background: Some(pal(theme).line.into()), ..container::Style::default() }
}

/// A floating menu.
pub fn menu(theme: &Theme) -> container::Style {
    let p = pal(theme);
    container::Style {
        background: Some(p.paper.into()),
        text_color: Some(p.ink),
        border: Border { radius: 8.0.into(), width: 1.0, color: p.mute },
        shadow: Shadow { color: Color::from_rgba8(8, 40, 50, 0.28), offset: Vector::new(0.0, 10.0), blur_radius: 28.0 },
        ..container::Style::default()
    }
}

pub fn scrim(_: &Theme) -> container::Style {
    container::Style { background: Some(Color::from_rgba8(8, 28, 36, 0.5).into()), ..container::Style::default() }
}

// --- buttons

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    /// Plain (`.b`): no border, tint on hover.
    Plain,
    /// Outlined (`.b.o`).
    Outline,
    /// Primary (`.b.p`).
    Primary,
    /// Selected item in a group or list (tint).
    On,
    /// On the dock while listening: white outline.
    DockLive,
    /// On the dock otherwise: line outline, transparent.
    Dock,
}

pub fn btn(kind: Btn) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = pal(theme);
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let disabled = status == button::Status::Disabled;
        let (bg, ink, border) = match kind {
            Btn::Plain => (if hover { Some(p.tint) } else { None }, p.ink, Border { radius: 6.0.into(), ..Border::default() }),
            Btn::Outline => (Some(if hover { p.tint } else { p.paper }), p.ink, Border { radius: 6.0.into(), width: 1.0, color: p.line }),
            Btn::On => (Some(p.tint), p.ink, Border { radius: 6.0.into(), width: 1.0, color: p.line }),
            Btn::Primary => (
                Some(if hover { lighten(p.brand, 0.12) } else { p.brand }),
                p.on,
                Border { radius: 6.0.into(), ..Border::default() },
            ),
            Btn::DockLive => (
                if hover { Some(Color::from_rgba(1.0, 1.0, 1.0, 0.12)) } else { None },
                WHITE,
                Border { radius: 6.0.into(), width: 1.0, color: Color::from_rgba(1.0, 1.0, 1.0, 0.6) },
            ),
            Btn::Dock => (if hover { Some(p.tint) } else { None }, p.ink, Border { radius: 6.0.into(), width: 1.0, color: p.line }),
        };
        let mut s = button::Style { background: bg.map(Background::Color), text_color: ink, border, shadow: Shadow::default(), snap: true };
        if disabled {
            s.text_color = s.text_color.scale_alpha(0.45);
            s.background = s.background.map(|b| b.scale_alpha(0.45));
            s.border.color = s.border.color.scale_alpha(0.45);
        }
        s
    }
}

/// The big round Start / Stop button.
pub fn rec_btn(listening: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = pal(theme);
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, ink) = if listening { (WHITE, REC_INK) } else { (p.brand, p.on) };
        let bg = if hover { lighten(bg, if listening { -0.06 } else { 0.12 }) } else { bg };
        let mut s = button::Style {
            background: Some(bg.into()),
            text_color: ink,
            border: Border { radius: 32.0.into(), ..Border::default() },
            shadow: Shadow::default(),
            snap: true,
        };
        if status == button::Status::Disabled {
            s.background = Some(bg.scale_alpha(0.45).into());
            s.text_color = ink.scale_alpha(0.7);
        }
        s
    }
}

/// A word to check, in the text: no box, the rich text draws it.
pub fn bare_btn(_: &Theme, _: button::Status) -> button::Style {
    button::Style::default()
}

/// `c` at 45 % over `bg` (disabled): the SVG tint ignores alpha, so the colour is mixed.
pub fn dim(c: Color, bg: Color) -> Color {
    let m = |a: f32, b: f32| a * 0.45 + b * 0.55;
    Color { r: m(c.r, bg.r), g: m(c.g, bg.g), b: m(c.b, bg.b), a: 1.0 }
}

fn lighten(c: Color, k: f32) -> Color {
    let f = |v: f32| if k >= 0.0 { v + (1.0 - v) * k } else { v * (1.0 + k) };
    Color { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
}

// --- inputs

pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = pal(theme);
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: p.paper.into(),
        border: Border { radius: 6.0.into(), width: if focused { 2.0 } else { 1.0 }, color: if focused { p.brand } else { p.mute } },
        icon: p.mute,
        placeholder: p.mute,
        value: p.ink,
        selection: p.tint,
    }
}

pub fn area(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let p = pal(theme);
    let focused = matches!(status, text_editor::Status::Focused { .. });
    text_editor::Style {
        background: p.paper.into(),
        border: Border { radius: 6.0.into(), width: if focused { 2.0 } else { 1.0 }, color: if focused { p.brand } else { p.mute } },
        placeholder: p.mute,
        value: p.ink,
        selection: p.tint,
    }
}

/// A paragraph being edited in place: looks like the text, with a soft frame.
pub fn para_edit(theme: &Theme, _: text_editor::Status) -> text_editor::Style {
    let p = pal(theme);
    text_editor::Style {
        background: p.paper.into(),
        border: Border { radius: 6.0.into(), width: 2.0, color: p.brand },
        placeholder: p.mute,
        value: p.ink,
        selection: p.tint,
    }
}

pub fn check(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let p = pal(theme);
    let on = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Hovered { is_checked } | checkbox::Status::Disabled { is_checked } => is_checked,
    };
    checkbox::Style {
        background: if on { p.brand } else { p.paper }.into(),
        icon_color: p.on,
        border: Border { radius: 3.0.into(), width: if on { 0.0 } else { 1.5 }, color: p.mute },
        text_color: Some(p.ink),
    }
}

pub fn slide(theme: &Theme, _: slider::Status) -> slider::Style {
    let p = pal(theme);
    slider::Style {
        rail: slider::Rail { backgrounds: (p.brand.into(), p.line.into()), width: 6.0, border: Border { radius: 3.0.into(), ..Border::default() } },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 9.0 },
            background: p.mute.into(),
            border_width: 2.0,
            border_color: p.paper,
        },
    }
}

pub fn pick(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = pal(theme);
    let hover = matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened { .. });
    pick_list::Style {
        text_color: p.ink,
        placeholder_color: p.mute,
        handle_color: p.ink,
        background: if hover { p.tint } else { p.paper }.into(),
        border: Border { radius: 6.0.into(), width: 1.0, color: p.mute },
    }
}

pub fn pick_menu(theme: &Theme) -> iced::overlay::menu::Style {
    let p = pal(theme);
    iced::overlay::menu::Style {
        background: p.paper.into(),
        border: Border { radius: 6.0.into(), width: 1.0, color: p.mute },
        text_color: p.ink,
        selected_text_color: p.ink,
        selected_background: p.tint.into(),
        shadow: Shadow::default(),
    }
}

pub fn bar(theme: &Theme) -> progress_bar::Style {
    let p = pal(theme);
    progress_bar::Style { background: p.tint.into(), bar: p.brand.into(), border: Border { radius: 6.0.into(), ..Border::default() } }
}

pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut s = scrollable::default(theme, status);
    let p = pal(theme);
    for r in [&mut s.vertical_rail, &mut s.horizontal_rail] {
        r.background = None;
        r.scroller.background = p.line.into();
        r.border = Border::default();
    }
    s
}

// --- icons (the design's SVG paths, 24×24, stroke 1.8)

fn icon_svg(body: &str, vb: u32) -> svg::Handle {
    svg::Handle::from_memory(
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vb} {vb}" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
        )
        .into_bytes(),
    )
}

macro_rules! icons {
    ($($name:ident = $body:expr;)*) => {
        $(pub static $name: LazyLock<svg::Handle> = LazyLock::new(|| icon_svg($body, 24));)*
    };
}

icons! {
    I_FOLDER = r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#;
    I_COPY = r#"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>"#;
    I_SAVE = r#"<path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 20h14"/>"#;
    I_UNDO = r#"<path d="M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12h-3"/>"#;
    I_REDO = r#"<path d="M16 5l4 4-4 4M20 9H10a6 6 0 0 0 0 12h3"/>"#;
    I_FIND = r#"<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>"#;
    I_INFO = r#"<path d="M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18M12 11v5M12 7.6v.1"/>"#;
    I_WARN = r#"<path d="M12 4L2.8 20h18.4zM12 10v4.5M12 17.2v.1"/>"#;
    I_CLOSE = r#"<path d="M6 6l12 12M18 6L6 18"/>"#;
    I_BACK = r#"<path d="M19 12H5M11 6l-6 6 6 6"/>"#;
    I_MIC = r#"<path d="M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M8.5 21h7"/>"#;
    I_STOP = r#"<path d="M6 6h12v12H6z"/>"#;
    I_UP = r#"<path d="M7 14l5-5 5 5"/>"#;
    I_TICK = r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#;
    I_PLAY = r#"<path d="M8 5l11 7-11 7z"/>"#;
    I_PLAYSTOP = r#"<path d="M7 7h10v10H7z"/>"#;
}


/// An icon in the colour of its surroundings (`ink`), `size` px.
pub fn icon<'a, M: 'a>(h: &LazyLock<svg::Handle>, size: f32, ink: Color) -> iced::Element<'a, M> {
    svg::Svg::new((**h).clone()).width(size).height(size).style(move |_, _| svg::Style { color: Some(ink) }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts() {
        assert_eq!(script("Auto: தமிழ், 92 %"), Script::Tamil);
        assert_eq!(script("ഇന്ന് രാവിലെ wifi"), Script::Malayalam);
        assert_eq!(script("Copy all"), Script::Latin);
        assert_eq!(script("తెలుగు"), Script::Telugu);
        assert_eq!(script("ಕನ್ನಡ"), Script::Kannada);
    }
}

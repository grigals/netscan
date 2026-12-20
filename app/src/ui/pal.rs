//! The colours, light and dark.

use crate::store::{Config, Theme};
use eframe::egui::Color32;
use std::sync::{PoisonError, RwLock};

/// What the colours depend on.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    dark: bool,
    accent: Color32,
    /// How solid the window is, in percent; `None` without glass behind it.
    tint: Option<u8>,
    /// The base text size; every other size is a step from it.
    size: f32,
}

static LOOK: RwLock<Look> = RwLock::new(Look {
    dark: false,
    accent: rgb(0x5b8cff),
    tint: None,
    size: crate::store::TEXT_SIZE,
});

fn look() -> Look {
    *LOOK.read().unwrap_or_else(PoisonError::into_inner)
}

pub fn set(cfg: &Config, system_dark: bool, glass: bool) {
    let dark = match cfg.theme {
        Theme::System => system_dark,
        Theme::Light => false,
        Theme::Dark => true,
    };
    let new = Look {
        dark,
        accent: hex(&cfg.accent),
        tint: glass.then_some(cfg.tint),
        size: cfg.text_size,
    };
    *LOOK.write().unwrap_or_else(PoisonError::into_inner) = new;
}

/// The base text size.
pub fn size() -> f32 {
    look().size
}

pub fn is_dark() -> bool {
    look().dark
}

pub fn is_glass() -> bool {
    look().tint.is_some()
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The colours to choose an accent from.
pub const ACCENTS: [(&str, &str); 8] = [
    ("#5B8CFF", "Blue"),
    ("#3CCB9B", "Green"),
    ("#F2A65A", "Orange"),
    ("#E8618C", "Pink"),
    ("#9B7BFF", "Purple"),
    ("#39B8E6", "Light blue"),
    ("#E2C044", "Yellow"),
    ("#8A94A8", "Grey"),
];

/// A colour such as "#5B8CFF"; the usual blue for anything else.
pub fn hex(text: &str) -> Color32 {
    let digits = text.trim().strip_prefix('#').filter(|d| d.len() == 6);
    rgb(digits
        .and_then(|d| u32::from_str_radix(d, 16).ok())
        .unwrap_or(0x5b8cff))
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn pick(light: Color32, dark: Color32) -> Color32 {
    if is_dark() { dark } else { light }
}

macro_rules! colours {
    ($($name:ident: $light:literal, $dark:literal;)*) => {
        $(pub fn $name() -> Color32 {
            pick(const { rgb($light) }, const { rgb($dark) })
        })*
    };
}

colours! {
    page: 0xf4f6fb, 0x11131b;
    solid: 0xfcfdff, 0x1e212c;
    text: 0x181d2a, 0xf0f3fa;
    muted: 0x525b70, 0xb0b7c8;
    faint: 0x70798e, 0x8a92a6;
    green: 0x148a5c, 0x54d6a0;
    amber: 0xd98a0b, 0xf7be60;
    dark_amber: 0xa86808, 0xf7be60;
    red: 0xc82e3a, 0xff7076;
    gold: 0xd99a06, 0xf5c24b;
}

const INK: Color32 = rgb(0x141c30);

/// Mixed with what is behind: so much white on dark, `light` on light.
fn veil(light: Color32, dark: u8) -> Color32 {
    pick(light, Color32::from_white_alpha(dark))
}

pub fn accent() -> Color32 {
    let l = look();
    if l.dark {
        l.accent
    } else {
        mix(l.accent, Color32::BLACK, 0.12)
    }
}

/// For text and lines in the accent colour.
pub fn blue() -> Color32 {
    let a = accent();
    if is_dark() {
        mix(a, Color32::WHITE, 0.15)
    } else {
        mix(a, Color32::BLACK, 0.18)
    }
}

/// Black or white, whichever reads better on the accent.
pub fn on_accent() -> Color32 {
    let c = accent();
    let light = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if light > 160.0 {
        rgb(0x0c101c)
    } else {
        Color32::WHITE
    }
}

pub fn accent_soft() -> Color32 {
    alpha(accent(), if is_dark() { 46 } else { 40 })
}

pub fn accent_edge() -> Color32 {
    alpha(accent(), 120)
}

pub fn card() -> Color32 {
    veil(Color32::from_white_alpha(150), 13)
}

pub fn hover() -> Color32 {
    veil(Color32::from_white_alpha(225), 24)
}

pub fn row_hover() -> Color32 {
    veil(alpha(INK, 12), 13)
}

pub fn row_striped() -> Color32 {
    veil(alpha(INK, 6), 6)
}

pub fn line() -> Color32 {
    veil(alpha(INK, 24), 20)
}

/// The bright rim of a window.
pub fn rim() -> Color32 {
    veil(Color32::from_white_alpha(200), 40)
}

/// What lies behind the list and the settings.
pub fn panel() -> Color32 {
    pick(
        Color32::from_white_alpha(120),
        Color32::from_black_alpha(52),
    )
}

pub fn field() -> Color32 {
    pick(
        Color32::from_white_alpha(200),
        Color32::from_black_alpha(70),
    )
}

pub fn button() -> Color32 {
    veil(Color32::from_white_alpha(190), 22)
}

/// Behind a row of choices.
pub fn trough() -> Color32 {
    pick(alpha(INK, 20), Color32::from_black_alpha(64))
}

pub fn switch_off() -> Color32 {
    veil(alpha(INK, 46), 34)
}

pub fn badge() -> Color32 {
    alpha(dark_amber(), 40)
}

/// Stands in for the desktop: a base and three spots.
pub fn wallpaper() -> [Color32; 4] {
    let spot = |colour, a| alpha(rgb(colour), a);
    if is_dark() {
        [
            rgb(0x141a3a),
            spot(0x603cbe, 235),
            spot(0x1484aa, 225),
            spot(0xe05c96, 120),
        ]
    } else {
        [
            rgb(0xb0caf6),
            spot(0xceb2fa, 235),
            spot(0xa0e4ec, 225),
            spot(0xe05c96, 70),
        ]
    }
}

/// Over the desktop, or over what stands in for it.
pub fn tint() -> Color32 {
    let Look { dark, tint, .. } = look();
    const WITHOUT_GLASS: u8 = 50;
    let t = f32::from(tint.unwrap_or(WITHOUT_GLASS)) / 100.0;
    let part = |least: f32, most: f32| (least + (most - least) * t) as u8;
    alpha(
        page(),
        if dark {
            part(70.0, 250.0)
        } else {
            part(110.0, 255.0)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_that_is_none_becomes_the_usual_blue() {
        assert_eq!(hex("#3CCB9B"), rgb(0x3ccb9b));
        assert_eq!(
            (hex("teal"), hex("#12"), hex("")),
            (rgb(0x5b8cff), rgb(0x5b8cff), rgb(0x5b8cff))
        );
    }
}

//! Colour values the page can configure and the host can render.
//!
//! GrepConsole lets a user pick any RGB colour (a HEX field plus R/G/B
//! spin boxes, as in its "Choose color" dialog). OpenIDEA's console rules,
//! however, only accept one of the 16 palette *names* (`black` … `bright-white`);
//! a literal `#rrggbb` is silently dropped by the host.
//!
//! This module bridges the two. A [`Color`] keeps the exact RGB the user
//! chose, and [`Color::palette_index`] maps it to the nearest ANSI palette
//! entry, which is what the plugin actually sends to the host so the rule
//! takes effect. Palette names remain valid inputs, so existing stored
//! configurations keep working unchanged.

use crate::rules::COLORS;

/// An exact RGB colour, or a palette name the host understands directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// An exact RGB value, usually entered as `#rrggbb` in the page.
    Rgb(u8, u8, u8),
    /// A palette slot, by index into [`COLORS`].
    Palette(u8),
}

/// Base ANSI palette RGB values. These are the canonical xterm/ANSI-16
/// colours; the IDE themes vary slightly but keep the same hues, so nearest
/// colour matching still picks the intended slot.
pub const PALETTE_RGB: [(u8, u8, u8); 16] = [
    (0x00, 0x00, 0x00), // black
    (0x80, 0x00, 0x00), // red
    (0x00, 0x80, 0x00), // green
    (0x80, 0x80, 0x00), // yellow
    (0x00, 0x00, 0x80), // blue
    (0x80, 0x00, 0x80), // magenta
    (0x00, 0x80, 0x80), // cyan
    (0xc0, 0xc0, 0xc0), // white
    (0x80, 0x80, 0x80), // bright-black
    (0xff, 0x00, 0x00), // bright-red
    (0x00, 0xff, 0x00), // bright-green
    (0xff, 0xff, 0x00), // bright-yellow
    (0x00, 0x00, 0xff), // bright-blue
    (0xff, 0x00, 0xff), // bright-magenta
    (0x00, 0xff, 0xff), // bright-cyan
    (0xff, 0xff, 0xff), // bright-white
];

impl Color {
    /// Parses a configuration colour: `#rgb`, `#rrggbb`, `rgb(r,g,b)` or a
    /// palette name. Whitespace and case are ignored for HEX values.
    pub fn parse(input: &str) -> Option<Self> {
        let text = input.trim();
        if let Some(hex) = text.strip_prefix('#') {
            return match hex.len() {
                3 => {
                    let r = hex.as_bytes()[0];
                    let g = hex.as_bytes()[1];
                    let b = hex.as_bytes()[2];
                    Some(Self::Rgb(expand_nibble(r)?, expand_nibble(g)?, expand_nibble(b)?))
                }
                6 => {
                    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                    Some(Self::Rgb(r, g, b))
                }
                _ => None,
            };
        }
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("rgb(") && lower.ends_with(')') {
            let parts: Vec<&str> = lower[4..lower.len() - 1].split(',').map(str::trim).collect();
            if parts.len() == 3 {
                return Some(Self::Rgb(
                    parts[0].parse().ok()?,
                    parts[1].parse().ok()?,
                    parts[2].parse().ok()?,
                ));
            }
            return None;
        }
        COLORS.iter().position(|c| *c == lower).map(|i| Self::Palette(i as u8))
    }

    /// The exact RGB triple, resolving a palette name through [`PALETTE_RGB`].
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Rgb(r, g, b) => (r, g, b),
            Self::Palette(i) => PALETTE_RGB
                .get(i as usize)
                .copied()
                .unwrap_or((0xff, 0xff, 0xff)),
        }
    }

    /// The canonical `#rrggbb` form, lower case. Used by tests to check the
    /// parsed/normalised value.
    #[cfg(test)]
    pub fn hex(self) -> String {
        let (r, g, b) = self.rgb();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// The palette slot the host should use for this colour. Exact RGB
    /// colours are mapped to the nearest ANSI palette entry, since the host
    /// refuses anything that is not a palette name.
    pub fn palette_index(self) -> u8 {
        match self {
            Self::Palette(i) if (i as usize) < COLORS.len() => i,
            other => {
                let (r, g, b) = other.rgb();
                nearest_palette(r, g, b)
            }
        }
    }

    /// The palette name to send to the host.
    pub fn palette_name(self) -> &'static str {
        COLORS[self.palette_index() as usize]
    }
}

fn expand_nibble(c: u8) -> Option<u8> {
    let v = match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => return None,
    };
    Some(v * 16 + v)
}

/// Nearest palette slot by weighted RGB distance. Green is weighted a little
/// higher because the eye is most sensitive to it; this keeps greys and the
/// bright variants intuitive (e.g. `#ff0000` → `bright-red`, `#808080` →
/// `bright-black`).
pub fn nearest_palette(r: u8, g: u8, b: u8) -> u8 {
    let mut best = 0usize;
    let mut best_dist = u64::MAX;
    for (i, &(pr, pg, pb)) in PALETTE_RGB.iter().enumerate() {
        let dr = i64::from(r) - i64::from(pr);
        let dg = i64::from(g) - i64::from(pg);
        let db = i64::from(b) - i64::from(pb);
        let dist = (dr * dr * 2) as u64 + (dg * dg * 4) as u64 + (db * db * 3) as u64;
        if dist < best_dist {
            best_dist = dist;
            best = i;
        }
    }
    best as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_rgb_and_palette_names() {
        assert_eq!(Color::parse("#ff0000"), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(Color::parse("#F00"), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(Color::parse("rgb(0, 128, 255)"), Some(Color::Rgb(0, 128, 255)));
        assert_eq!(Color::parse(" Bright-Red "), Some(Color::Palette(9)));
        assert_eq!(Color::parse("#gg0000"), None);
        assert_eq!(Color::parse("chartreuse"), None);
        assert_eq!(Color::parse("#12345"), None);
    }

    #[test]
    fn hex_value_is_canonical() {
        assert_eq!(Color::parse("#F00").unwrap().hex(), "#ff0000");
        assert_eq!(Color::parse("bright-cyan").unwrap().hex(), "#00ffff");
    }

    #[test]
    fn maps_exact_colours_to_nearest_palette() {
        assert_eq!(Color::parse("#ff0000").unwrap().palette_name(), "bright-red");
        assert_eq!(Color::parse("#800000").unwrap().palette_name(), "red");
        assert_eq!(Color::parse("#00ff00").unwrap().palette_name(), "bright-green");
        assert_eq!(Color::parse("#ffff00").unwrap().palette_name(), "bright-yellow");
        assert_eq!(Color::parse("#0000ff").unwrap().palette_name(), "bright-blue");
        assert_eq!(Color::parse("#ff00ff").unwrap().palette_name(), "bright-magenta");
        assert_eq!(Color::parse("#00ffff").unwrap().palette_name(), "bright-cyan");
        assert_eq!(Color::parse("#000000").unwrap().palette_name(), "black");
        assert_eq!(Color::parse("#ffffff").unwrap().palette_name(), "bright-white");
    }

    #[test]
    fn palette_names_round_trip() {
        for (i, name) in COLORS.iter().enumerate() {
            let c = Color::parse(name).unwrap();
            assert_eq!(c.palette_index(), i as u8, "{name}");
            assert_eq!(c.palette_name(), *name);
        }
    }
}

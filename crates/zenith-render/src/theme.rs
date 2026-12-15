//! Theme tokens (DESIGN §4.4): every colour a widget draws comes from here.

use tiny_skia::Color;

/// The colour tokens the built-in widgets use so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Widget background tint.
    pub bg: Color,
    /// Frame lines.
    pub panel_line: Color,
    /// Primary meters and text highlights.
    pub accent: Color,
    /// Primary text.
    pub text: Color,
    /// Labels and units.
    pub text_dim: Color,
}

impl Theme {
    /// The built-in skin Zenith Nova, dark (DESIGN §13.1).
    pub fn nova() -> Self {
        Self {
            bg: rgb(0x0A0E1A, 0.55),
            panel_line: rgb(0x1E2A44, 1.0),
            accent: rgb(0x00E5FF, 1.0),
            text: rgb(0xE6F1FF, 1.0),
            text_dim: rgb(0x7A8BA8, 1.0),
        }
    }
}

fn rgb(hex: u32, alpha: f32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgba8(r, g, b, (alpha * 255.0).round() as u8)
}

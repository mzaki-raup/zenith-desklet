//! Fonts and text drawing through `cosmic-text` (DESIGN §13.2).
//!
//! Only the bundled fonts are loaded, never the installed ones: a font
//! database of every system font costs tens of megabytes (§14).

use std::sync::Arc;

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, fontdb};
use tiny_skia::{Color, Pixmap};

/// JetBrainsMono Nerd Font Mono (`bundled:jetbrains-mono-nf`), the mono role.
static JETBRAINS_MONO: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf");

/// The fonts a widget draws with, and the glyph cache that goes with them.
pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    mono: String,
}

impl Fonts {
    /// The bundled mono font. Its bytes stay in the exe's image: the font
    /// database holds a reference, not a copy.
    pub fn bundled() -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(JETBRAINS_MONO)));
        let mono = db
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map(|(name, _)| name.clone())
            .unwrap_or_default();
        Self {
            system: FontSystem::new_with_locale_and_db("en-US".into(), db),
            glyphs: SwashCache::new(),
            mono,
        }
    }

    /// A one-line text in the mono font at `size_px`.
    pub fn mono_line(&mut self, text: &str, size_px: f32) -> Line {
        let mut line = Line {
            buffer: Buffer::new(&mut self.system, Metrics::new(size_px, size_px * 1.25)),
        };
        self.set(&mut line, text);
        line
    }

    /// Replaces the text of `line`, keeping its font and size.
    pub fn set(&mut self, line: &mut Line, text: &str) {
        let attrs = Attrs::new().family(Family::Name(&self.mono));
        let mut b = line.buffer.borrow_with(&mut self.system);
        b.set_text(text, &attrs, Shaping::Advanced, None);
        b.shape_until_scroll(true);
    }

    /// The laid-out width and height of `line`, in pixels.
    pub fn measure(&mut self, line: &mut Line) -> (f32, f32) {
        let mut b = line.buffer.borrow_with(&mut self.system);
        b.layout_runs().fold((0.0, 0.0), |(w, h), run| {
            (w.max(run.line_w), h + run.line_height)
        })
    }

    /// Draws `line` onto `pixmap` with its top-left at (`x`, `y`), blending
    /// each glyph's coverage over what is already there.
    pub fn draw(&mut self, line: &mut Line, pixmap: &mut Pixmap, x: i32, y: i32, color: Color) {
        let c = color.to_color_u8();
        let ink = cosmic_text::Color::rgba(c.red(), c.green(), c.blue(), c.alpha());
        let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
        let pixels = pixmap.pixels_mut();
        let mut b = line.buffer.borrow_with(&mut self.system);
        b.draw(&mut self.glyphs, ink, |gx, gy, w, h, color| {
            let alpha = u32::from(color.a());
            if alpha == 0 {
                return;
            }
            for py in (y + gy)..(y + gy + h as i32) {
                for px in (x + gx)..(x + gx + w as i32) {
                    if px < 0 || py < 0 || px >= width || py >= height {
                        continue;
                    }
                    let i = (py * width + px) as usize;
                    pixels[i] = over(pixels[i], color.r(), color.g(), color.b(), alpha);
                }
            }
        });
    }
}

/// A shaped line of text, reused across redraws so nothing is reallocated.
pub struct Line {
    buffer: Buffer,
}

/// `src` (straight alpha) over a premultiplied `dst`.
fn over(
    dst: tiny_skia::PremultipliedColorU8,
    r: u8,
    g: u8,
    b: u8,
    a: u32,
) -> tiny_skia::PremultipliedColorU8 {
    let inv = 255 - a;
    let mix = |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * inv + 127) / 255) as u8;
    let alpha = ((a * 255 + u32::from(dst.alpha()) * inv + 127) / 255) as u8;
    tiny_skia::PremultipliedColorU8::from_rgba(
        mix(r, dst.red()),
        mix(g, dst.green()),
        mix(b, dst.blue()),
        alpha,
    )
    .expect("premultiplied channels never exceed alpha")
}

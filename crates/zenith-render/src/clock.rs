//! The digital clock widget (DESIGN §7): a tinted panel, cached as the static
//! layer, with the time drawn over it.

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::text::{Face, Fonts, Line};
use crate::theme::{Theme, Token};

/// Text size, padding and corner radius, in DIPs.
const TEXT_DIP: f32 = 28.0;
const PAD_DIP: f32 = 12.0;
const RADIUS_DIP: f32 = 10.0;

/// Draws one clock at one scale. Built again on a theme or DPI change.
pub struct ClockRenderer {
    static_layer: Pixmap,
    frame: Pixmap,
    line: Line,
    text_width: f32,
    static_builds: u32,
}

impl ClockRenderer {
    /// A clock in `face`, sized for `widest`, the longest text the format
    /// can show (`"00:00:00"`, or with the AM/PM designator), at `scale`
    /// (DPI / 96). Its digits are tabular, so the time doesn't shift as it
    /// changes, whatever the font.
    pub fn new(fonts: &mut Fonts, theme: &Theme, scale: f32, widest: &str, face: &Face) -> Self {
        let mut line = fonts.line(face, widest, TEXT_DIP * scale, true);
        let (text_width, text_height) = fonts.measure(&mut line);
        let pad = PAD_DIP * scale;
        let width = (text_width + 2.0 * pad).ceil().max(1.0) as u32;
        let height = (text_height + 2.0 * pad).ceil().max(1.0) as u32;
        let mut clock = Self {
            static_layer: Pixmap::new(width, height).expect("a non-zero size"),
            frame: Pixmap::new(width, height).expect("a non-zero size"),
            line,
            text_width,
            static_builds: 0,
        };
        clock.build_static(theme, scale);
        clock
    }

    /// The size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.frame.width(), self.frame.height())
    }

    /// How many times the static layer was drawn; a new value must not
    /// change it (DESIGN §13.4).
    pub fn static_builds(&self) -> u32 {
        self.static_builds
    }

    /// Draws `text` in the colour of `ink` over the cached panel and returns
    /// the frame.
    pub fn render(&mut self, fonts: &mut Fonts, theme: &Theme, text: &str, ink: Token) -> &Pixmap {
        self.frame
            .data_mut()
            .copy_from_slice(self.static_layer.data());
        fonts.set(&mut self.line, text);
        let (w, h) = fonts.measure(&mut self.line);
        let (fw, fh) = (self.frame.width() as f32, self.frame.height() as f32);
        // Centred; a shorter text (a one-digit hour) stays centred too.
        let x = ((fw - w.min(self.text_width)) / 2.0).round() as i32;
        let y = ((fh - h) / 2.0).round() as i32;
        fonts.draw(&mut self.line, &mut self.frame, x, y, theme.color(ink));
        &self.frame
    }

    fn build_static(&mut self, theme: &Theme, scale: f32) {
        self.static_builds += 1;
        let pixmap = &mut self.static_layer;
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        let inset = 0.5 * scale.max(1.0);
        let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
        let Some(path) = rounded_rect(
            inset,
            inset,
            w - 2.0 * inset,
            h - 2.0 * inset,
            RADIUS_DIP * scale,
        ) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(theme.bg);
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        paint.set_color(theme.panel_line);
        let stroke = Stroke {
            width: scale.max(1.0),
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub(crate) fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::fonts::{FontId, Role};

    fn display(fonts: &mut Fonts) -> Face {
        fonts.face(&FontId::Default, Role::WidgetDisplay)
    }

    fn opaque_pixels(p: &Pixmap) -> usize {
        p.pixels().iter().filter(|c| c.alpha() > 200).count()
    }

    #[test]
    fn the_clock_draws_its_text_over_the_panel() {
        let mut fonts = Fonts::bundled();
        let face = display(&mut fonts);
        let theme = Theme::nova();
        let mut clock = ClockRenderer::new(&mut fonts, &theme, 1.0, "00:00:00", &face);
        let (w, h) = clock.size();
        assert!(w > 100 && h > 30, "{w}x{h}");
        let panel = opaque_pixels(&clock.static_layer);
        let frame = opaque_pixels(clock.render(&mut fonts, &theme, "12:34:56", Token::Accent));
        assert!(
            frame > panel + 100,
            "text added {} opaque pixels",
            frame - panel
        );
    }

    #[test]
    fn a_new_time_does_not_rebuild_the_static_layer() {
        let mut fonts = Fonts::bundled();
        let face = display(&mut fonts);
        let theme = Theme::nova();
        let mut clock = ClockRenderer::new(&mut fonts, &theme, 1.0, "00:00:00", &face);
        let first = clock
            .render(&mut fonts, &theme, "12:34:56", Token::Accent)
            .clone();
        let second = clock
            .render(&mut fonts, &theme, "12:34:57", Token::Accent)
            .clone();
        assert_ne!(first.data(), second.data());
        assert_eq!(clock.static_builds(), 1);
    }

    #[test]
    fn the_text_is_drawn_in_the_colour_of_its_token() {
        let mut fonts = Fonts::bundled();
        let face = display(&mut fonts);
        let theme = Theme::nova().with_accent(10, 200, 30);
        let mut clock = ClockRenderer::new(&mut fonts, &theme, 1.0, "00:00:00", &face);
        // The pixels the text changed, and the strongest of them.
        let mut ink = |token| {
            let panel = clock.static_layer.clone();
            let frame = clock.render(&mut fonts, &theme, "88:88:88", token).clone();
            frame
                .pixels()
                .iter()
                .zip(panel.pixels())
                .filter(|(f, p)| f != p)
                .map(|(f, _)| (f.red(), f.green(), f.blue()))
                .max_by_key(|&(r, g, b)| u32::from(r) + u32::from(g) + u32::from(b))
                .expect("the text changed some pixels")
        };
        let near = |got: (u8, u8, u8), want: tiny_skia::Color| {
            let w = want.to_color_u8();
            let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
            d(got.0, w.red()) <= 12 && d(got.1, w.green()) <= 12 && d(got.2, w.blue()) <= 12
        };
        let accent = ink(Token::Accent);
        assert!(near(accent, theme.accent), "{accent:?}");
        let warn = ink(Token::Warn);
        assert!(near(warn, theme.warn), "{warn:?}");
        let crit = ink(Token::Crit);
        assert!(near(crit, theme.crit), "{crit:?}");
    }

    #[test]
    fn the_size_follows_the_scale_and_the_widest_text() {
        let mut fonts = Fonts::bundled();
        let theme = Theme::nova();
        let face = display(&mut fonts);
        let one = ClockRenderer::new(&mut fonts, &theme, 1.0, "00:00:00", &face).size();
        let two = ClockRenderer::new(&mut fonts, &theme, 2.0, "00:00:00", &face).size();
        let ampm = ClockRenderer::new(&mut fonts, &theme, 1.0, "00:00:00 PM", &face).size();
        assert!(
            (two.0 as i32 - 2 * one.0 as i32).abs() <= 2,
            "{one:?} {two:?}"
        );
        assert!(ampm.0 > one.0);
    }
}

//! Fonts and text drawing through `cosmic-text` (DESIGN §13.2).
//!
//! A font is parsed when something first draws with it, never before: the
//! bundled fonts sit in the exe's image, an installed font's file is found
//! through the platform layer and loaded by name, and nothing ever scans
//! the installed fonts (a database of every system font costs tens of
//! megabytes, §14). The fonts that fill in missing glyphs, the emoji font
//! among them, are loaded when the first glyph is missing.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, Fallback, Family, FontSystem, LayoutGlyph, Metrics, Shaping, SwashCache, fontdb,
};
use tiny_skia::{Color, Pixmap};
use zenith_core::fonts::{Bundled, EmojiStyle, FontId, Role};

static JETBRAINS_MONO: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf");
static FIRA_CODE: &[u8] = include_bytes!("../../../assets/fonts/FiraCodeNerdFontMono-Regular.ttf");
static BITSTROM_WERA: &[u8] =
    include_bytes!("../../../assets/fonts/BitstromWeraNerdFontMono-Regular.ttf");
static ORBITRON: &[u8] = include_bytes!("../../../assets/fonts/Orbitron-VariableFont_wght.ttf");
static NOTO_COLOR_EMOJI: &[u8] = include_bytes!("../../../assets/fonts/NotoColorEmoji.ttf");
static TWEMOJI: &[u8] = include_bytes!("../../../assets/fonts/TwemojiMozilla.ttf");

/// Where a missing glyph is looked for, in this order, after the font the
/// text was set in: the bundled mono font (its icon glyphs, and the Latin,
/// Greek and Cyrillic a display font may lack), Windows' interface font
/// (Arabic and the other scripts it covers), then the emoji font. A family
/// that isn't loaded is skipped.
const GLYPH_FALLBACK: [&str; 6] = [
    "JetBrainsMono Nerd Font Mono",
    "Segoe UI Variable",
    "Segoe UI",
    "Noto Color Emoji",
    "Twemoji Mozilla",
    "Segoe UI Symbol",
];

struct GlyphFallback;

impl Fallback for GlyphFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &GLYPH_FALLBACK
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, _script: unicode_script::Script, _locale: &str) -> &[&'static str] {
        &[]
    }
}

/// The file of a bundled font, as the exe carries it. The settings window
/// hands it to egui; widgets load it through [`Fonts`].
pub fn bundled_bytes(bundled: Bundled) -> &'static [u8] {
    match bundled {
        Bundled::JetBrainsMonoNf => JETBRAINS_MONO,
        Bundled::FiraCodeNf => FIRA_CODE,
        Bundled::BitstromWeraNf => BITSTROM_WERA,
        Bundled::Orbitron => ORBITRON,
    }
}

/// Finds the files of a font family installed on this machine; none if it
/// isn't installed. Supplied by the platform layer.
pub type LocateSystemFont = Box<dyn Fn(&str) -> Vec<PathBuf>>;

/// A chosen font isn't on this PC and another is drawn in its place. The
/// choice itself is kept, so the font comes back when it is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontNotice {
    pub wanted: FontId,
    pub using: FontId,
}

/// A loaded font, to make lines with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    family: Arc<str>,
}

/// The fonts widgets draw with, and the glyph cache that goes with them.
pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    locate: LocateSystemFont,
    emoji: EmojiStyle,
    /// Every id asked for so far: its family in the database, or `None` if
    /// it isn't on this PC.
    loaded: HashMap<FontId, Option<Arc<str>>>,
    fallbacks_loaded: bool,
    noticed: HashSet<FontId>,
    notices: Vec<FontNotice>,
    shapes: u64,
}

/// What a line is drawn in: a colour, and others for parts of it, each by
/// its bytes and in their order.
#[derive(Clone, Debug)]
pub struct Ink {
    pub color: Color,
    pub parts: Vec<(Range<usize>, Color)>,
}

impl From<Color> for Ink {
    fn from(color: Color) -> Self {
        Self {
            color,
            parts: Vec::new(),
        }
    }
}

impl Fonts {
    /// No font is loaded yet. `locate` finds an installed family's files.
    pub fn new(locate: LocateSystemFont, emoji: EmojiStyle) -> Self {
        let db = fontdb::Database::new();
        Self {
            system: FontSystem::new_with_locale_and_db_and_fallback(
                "en-US".into(),
                db,
                GlyphFallback,
            ),
            glyphs: SwashCache::new(),
            locate,
            emoji,
            loaded: HashMap::new(),
            fallbacks_loaded: false,
            noticed: HashSet::new(),
            notices: Vec::new(),
            shapes: 0,
        }
    }

    /// Only the bundled fonts: every installed font counts as missing.
    pub fn bundled() -> Self {
        Self::new(Box::new(|_| Vec::new()), EmojiStyle::default())
    }

    /// The font `id` means for text in `role`. If it isn't on this PC (or
    /// is `default`), the first of the role's defaults that is; a chosen
    /// font that had to be replaced is noted once, here and in the
    /// `render` log.
    pub fn face(&mut self, id: &FontId, role: Role) -> Face {
        if *id != FontId::Default
            && let Some(family) = self.load(id)
        {
            return Face { family };
        }
        for default in role.defaults() {
            let using = FontId::from(*default);
            if let Some(family) = self.load(&using) {
                if *id != FontId::Default && self.noticed.insert(id.clone()) {
                    tracing::warn!(
                        target: "render",
                        "font {id} isn't installed on this PC; using {using}"
                    );
                    self.notices.push(FontNotice {
                        wanted: id.clone(),
                        using,
                    });
                }
                return Face { family };
            }
        }
        // Every role's defaults end in a bundled font (zenith-core tests it).
        let family = self
            .load(&FontId::Bundled(Bundled::JetBrainsMonoNf))
            .expect("the bundled fonts are valid");
        Face { family }
    }

    /// The fonts replaced since the last call, for the user to be told.
    pub fn take_notices(&mut self) -> Vec<FontNotice> {
        std::mem::take(&mut self.notices)
    }

    /// A one-line text in `face` at `size_px`. With `tabular`, every digit
    /// takes the width of the widest one, so a changing number doesn't
    /// move what follows it, whatever the font.
    pub fn line(&mut self, face: &Face, text: &str, size_px: f32, tabular: bool) -> Line {
        let mut line = Line {
            buffer: Buffer::new(&mut self.system, Metrics::new(size_px, size_px * 1.25)),
            family: Arc::clone(&face.family),
            digit_cell: None,
        };
        if tabular {
            self.set(&mut line, "0123456789");
            let widest = line
                .buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter())
                .map(|glyph| glyph.w)
                .fold(0.0, f32::max);
            line.digit_cell = Some(widest);
        }
        self.set(&mut line, text);
        line
    }

    /// Replaces the text of `line`, keeping its font and size.
    pub fn set(&mut self, line: &mut Line, text: &str) {
        self.shape(line, text);
        let missing = line
            .buffer
            .layout_runs()
            .any(|run| run.glyphs.iter().any(|glyph| glyph.glyph_id == 0));
        if missing && !self.fallbacks_loaded {
            self.load_fallbacks();
            for buffer_line in &mut line.buffer.lines {
                buffer_line.reset_shaping();
            }
            self.shape(line, text);
        }
    }

    /// The laid-out width and height of `line`, in pixels.
    pub fn measure(&mut self, line: &mut Line) -> (f32, f32) {
        let width = line.placed(|_, _, _| {});
        let height = line
            .buffer
            .layout_runs()
            .map(|run| run.line_height)
            .sum::<f32>();
        (width, height)
    }

    /// Draws `line` onto `pixmap` with its top-left at (`x`, `y`), blending
    /// each glyph's coverage over what is already there. A colour glyph
    /// (an emoji) keeps its own colours; everything else is drawn in
    /// `color`.
    pub fn draw(&mut self, line: &mut Line, pixmap: &mut Pixmap, x: i32, y: i32, color: Color) {
        let all = (0, 0, pixmap.width() as i32, pixmap.height() as i32);
        self.draw_within(line, pixmap, x, y, &color.into(), all);
    }

    /// [`Fonts::draw`], touching only the pixels inside `clip` (left, top,
    /// right, bottom; the last two are not included).
    pub fn draw_within(
        &mut self,
        line: &mut Line,
        pixmap: &mut Pixmap,
        x: i32,
        y: i32,
        ink: &Ink,
        clip: (i32, i32, i32, i32),
    ) {
        let of = |color: Color| {
            let c = color.to_color_u8();
            cosmic_text::Color::rgba(c.red(), c.green(), c.blue(), c.alpha())
        };
        let plain = of(ink.color);
        let parts = ink.parts.iter().map(|(at, color)| (at, of(*color)));
        let parts: Vec<_> = parts.collect();
        let width = pixmap.width() as i32;
        let (left, top) = (clip.0.max(0), clip.1.max(0));
        let (right, bottom) = (clip.2.min(width), clip.3.min(pixmap.height() as i32));
        let pixels = pixmap.pixels_mut();
        let (system, glyphs) = (&mut self.system, &mut self.glyphs);
        line.placed(|glyph, glyph_x, line_y| {
            let mut placed = glyph.clone();
            placed.x = glyph_x;
            let physical = placed.physical((0.0, line_y), 1.0);
            let part = parts.partition_point(|(at, _)| at.end <= glyph.start);
            let ink = match parts.get(part) {
                Some((at, ink)) if at.contains(&glyph.start) => *ink,
                _ => plain,
            };
            glyphs.with_pixels(system, physical.cache_key, ink, |gx, gy, color| {
                let alpha = u32::from(color.a());
                let (px, py) = (x + physical.x + gx, y + physical.y + gy);
                if alpha == 0 || px < left || py < top || px >= right || py >= bottom {
                    return;
                }
                let i = (py * width + px) as usize;
                pixels[i] = over(pixels[i], color.r(), color.g(), color.b(), alpha);
            });
        });
    }

    /// How many times a text has been shaped. Drawing a text again
    /// unchanged must not raise it.
    pub fn shapes(&self) -> u64 {
        self.shapes
    }

    fn shape(&mut self, line: &mut Line, text: &str) {
        self.shapes += 1;
        let attrs = Attrs::new().family(Family::Name(&line.family));
        let mut b = line.buffer.borrow_with(&mut self.system);
        b.set_text(text, &attrs, Shaping::Advanced, None);
        b.shape_until_scroll(true);
    }

    /// The family `id` is known by in the font database, loading it on
    /// first use. `None` if it isn't on this PC.
    fn load(&mut self, id: &FontId) -> Option<Arc<str>> {
        if let Some(known) = self.loaded.get(id) {
            return known.clone();
        }
        let family = match id {
            FontId::Bundled(bundled) => self.load_bytes(bundled_bytes(*bundled)),
            FontId::System(family) => self.load_system(family),
            // A skin's font is loaded by the skin (M3); nothing asks by
            // this id before then.
            FontId::Skin(_) | FontId::Default => None,
        };
        self.loaded.insert(id.clone(), family.clone());
        family
    }

    /// A font from the exe's image: the database holds a reference to the
    /// bytes, not a copy.
    fn load_bytes(&mut self, bytes: &'static [u8]) -> Option<Arc<str>> {
        let ids = self
            .system
            .db_mut()
            .load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
        self.family_of(&ids, None)
    }

    fn load_system(&mut self, family: &str) -> Option<Arc<str>> {
        let files = (self.locate)(family);
        let db = self.system.db_mut();
        let mut ids = Vec::new();
        for file in &files {
            let before = db.len();
            if let Err(e) = db.load_font_file(file) {
                tracing::warn!(target: "render", "a file of the font {family} could not be read: {e}");
                continue;
            }
            // `load_font_file` doesn't say which faces it added; they are
            // the newest ones.
            let added = db.len() - before;
            ids.extend(db.faces().map(|face| face.id).skip(db.len() - added));
        }
        self.family_of(&ids, Some(family))
    }

    /// The family name to ask the database for to get one of `faces`:
    /// `wanted` if a face carries it, else the first face's own.
    fn family_of(&self, faces: &[fontdb::ID], wanted: Option<&str>) -> Option<Arc<str>> {
        let db = self.system.db();
        let names = |id: &fontdb::ID| db.face(*id).into_iter().flat_map(|f| f.families.iter());
        if let Some(wanted) = wanted
            && let Some((name, _)) = faces
                .iter()
                .flat_map(names)
                .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        {
            return Some(Arc::from(name.as_str()));
        }
        faces
            .iter()
            .flat_map(names)
            .next()
            .map(|(name, _)| Arc::from(name.as_str()))
    }

    /// Loads the fonts of [`GLYPH_FALLBACK`], when the first glyph is
    /// missing from the font a text was set in.
    fn load_fallbacks(&mut self) {
        self.fallbacks_loaded = true;
        self.load(&FontId::Bundled(Bundled::JetBrainsMonoNf));
        // Both: Segoe UI Variable has no Arabic or Hebrew, Segoe UI does.
        self.load(&FontId::System("Segoe UI Variable".into()));
        self.load(&FontId::System("Segoe UI".into()));
        match self.emoji {
            EmojiStyle::NotoColor => {
                self.load_bytes(NOTO_COLOR_EMOJI);
            }
            EmojiStyle::Twemoji => {
                self.load_bytes(TWEMOJI);
            }
            EmojiStyle::Plain => {
                self.load(&FontId::System("Segoe UI Symbol".into()));
            }
        }
    }
}

/// A shaped line of text, reused across redraws so nothing is reallocated.
pub struct Line {
    buffer: Buffer,
    family: Arc<str>,
    /// The width every digit takes, in a tabular line.
    digit_cell: Option<f32>,
}

impl Line {
    /// How many characters of the text no loaded font has a glyph for;
    /// they are drawn as empty boxes.
    pub fn missing_glyphs(&self) -> usize {
        self.buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter())
            .filter(|glyph| glyph.glyph_id == 0)
            .count()
    }

    /// Where each character starts (its byte) and ends (its x), in order.
    pub fn stops(&self) -> Vec<(usize, f32)> {
        let mut stops = Vec::new();
        self.placed(|glyph, x, _| stops.push((glyph.start, x + glyph.w)));
        stops
    }

    /// Calls `f` with each glyph, its x and its line's baseline, and
    /// returns the width. In a tabular line each digit is centred in a
    /// cell of the widest digit's width, and what follows moves with it.
    fn placed(&self, mut f: impl FnMut(&LayoutGlyph, f32, f32)) -> f32 {
        let mut width = 0.0f32;
        for run in self.buffer.layout_runs() {
            match self.digit_cell {
                Some(cell) if !run.rtl => {
                    let mut pen = 0.0;
                    for glyph in run.glyphs {
                        let digit = run
                            .text
                            .get(glyph.start..glyph.end)
                            .is_some_and(|t| t.len() == 1 && t.as_bytes()[0].is_ascii_digit());
                        if digit {
                            f(glyph, pen + (cell - glyph.w) / 2.0, run.line_y);
                            pen += cell;
                        } else {
                            f(glyph, pen, run.line_y);
                            pen += glyph.w;
                        }
                    }
                    width = width.max(pen);
                }
                _ => {
                    for glyph in run.glyphs {
                        f(glyph, glyph.x, run.line_y);
                    }
                    width = width.max(run.line_w);
                }
            }
        }
        width
    }
}

/// `src` (straight alpha) over a premultiplied `dst`.
pub(crate) fn over(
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Held by every test that makes a font fall back. `tracing` decides
    /// once per process whether a log line has a listener, and a test
    /// reaching the line with no subscriber while another installs one can
    /// leave it switched off; the tests take turns instead.
    static FALLBACK_LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn fallback_log() -> std::sync::MutexGuard<'static, ()> {
        FALLBACK_LOG.lock().unwrap_or_else(|e| e.into_inner())
    }

    const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts");

    fn system(family: &str) -> FontId {
        FontId::System(family.into())
    }

    fn bundled(font: Bundled) -> FontId {
        FontId::Bundled(font)
    }

    /// Pixels of `text` drawn in white whose red, green and blue differ:
    /// the colours a colour glyph brought with it.
    fn coloured_pixels(fonts: &mut Fonts, face: &Face, text: &str) -> usize {
        let mut line = fonts.line(face, text, 40.0, false);
        let mut pixmap = Pixmap::new(200, 80).unwrap();
        fonts.draw(&mut line, &mut pixmap, 4, 4, Color::WHITE);
        pixmap
            .pixels()
            .iter()
            .filter(|p| p.alpha() > 0 && (p.red() != p.green() || p.green() != p.blue()))
            .count()
    }

    #[test]
    fn a_font_is_loaded_when_it_is_first_used_and_not_before() {
        let mut fonts = Fonts::bundled();
        assert_eq!(fonts.system.db().len(), 0);
        let mono = fonts.face(&FontId::Default, Role::WidgetMono);
        assert_eq!(&*mono.family, "JetBrainsMono Nerd Font Mono");
        assert_eq!(fonts.system.db().len(), 1);
        // Asked for again, it is the same face, not a second copy.
        fonts.face(&bundled(Bundled::JetBrainsMonoNf), Role::WidgetText);
        assert_eq!(fonts.system.db().len(), 1);
        let display = fonts.face(&FontId::Default, Role::WidgetDisplay);
        assert_eq!(&*display.family, "Orbitron");
        assert_eq!(fonts.system.db().len(), 2);
        assert!(fonts.take_notices().is_empty());
    }

    #[test]
    fn every_bundled_font_draws_text() {
        let mut fonts = Fonts::bundled();
        let mut families = HashSet::new();
        for font in Bundled::ALL {
            let face = fonts.face(&bundled(font), Role::WidgetText);
            let mut line = fonts.line(&face, "12:34", 32.0, true);
            let (w, h) = fonts.measure(&mut line);
            assert!(w > 40.0 && h > 20.0, "{font:?}: {w}x{h}");
            let mut pixmap = Pixmap::new(200, 60).unwrap();
            fonts.draw(&mut line, &mut pixmap, 2, 2, Color::WHITE);
            let inked = pixmap.pixels().iter().filter(|p| p.alpha() > 128).count();
            assert!(inked > 200, "{font:?}: {inked} pixels");
            families.insert(face.family);
        }
        assert_eq!(families.len(), Bundled::ALL.len());
    }

    #[test]
    fn a_missing_system_font_falls_back_to_the_role_default_with_one_notice() {
        let _turn = fallback_log();
        let mut fonts = Fonts::bundled();
        let wanted = system("No Such Font");
        let face = fonts.face(&wanted, Role::WidgetMono);
        assert_eq!(&*face.family, "JetBrainsMono Nerd Font Mono");
        // Asked for again, by this role and by another: still one notice.
        fonts.face(&wanted, Role::WidgetMono);
        fonts.face(&wanted, Role::WidgetDisplay);
        assert_eq!(
            fonts.take_notices(),
            [FontNotice {
                wanted,
                using: bundled(Bundled::JetBrainsMonoNf),
            }]
        );
        assert!(fonts.take_notices().is_empty());
    }

    #[test]
    fn a_role_whose_default_is_missing_uses_the_next_one_without_a_notice() {
        // No installed font at all: widget text ends at the bundled mono.
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::WidgetText);
        assert_eq!(&*face.family, "JetBrainsMono Nerd Font Mono");
        assert!(fonts.take_notices().is_empty());
    }

    /// Counts the `render` warnings logged while it is the default.
    struct Warnings(Arc<AtomicUsize>);

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target() == "render" && *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[test]
    fn a_missing_system_font_is_logged_once() {
        let _turn = fallback_log();
        let logged = Arc::new(AtomicUsize::new(0));
        tracing::subscriber::with_default(Warnings(Arc::clone(&logged)), || {
            let mut fonts = Fonts::bundled();
            for _ in 0..3 {
                fonts.face(&system("No Such Font"), Role::WidgetText);
            }
            assert_eq!(logged.load(Ordering::Relaxed), 1);
            fonts.face(&system("Another Missing Font"), Role::WidgetText);
            assert_eq!(logged.load(Ordering::Relaxed), 2);
        });
    }

    #[test]
    fn an_installed_font_is_loaded_from_the_file_the_platform_names() {
        // A bundled font's file on disk stands in for an installed one.
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let locate: LocateSystemFont = Box::new(move |family| {
            count.fetch_add(1, Ordering::Relaxed);
            if family == "FiraCode Nerd Font Mono" {
                vec![PathBuf::from(ASSETS).join("FiraCodeNerdFontMono-Regular.ttf")]
            } else {
                Vec::new()
            }
        });
        let mut fonts = Fonts::new(locate, EmojiStyle::default());
        // Nothing was looked for until a font was asked for.
        assert_eq!(asked.load(Ordering::Relaxed), 0);
        let id = system("FiraCode Nerd Font Mono");
        let face = fonts.face(&id, Role::WidgetText);
        assert_eq!(&*face.family, "FiraCode Nerd Font Mono");
        assert!(fonts.take_notices().is_empty());
        // The second use doesn't go back to the platform.
        fonts.face(&id, Role::WidgetMono);
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert_eq!(fonts.system.db().len(), 1);
    }

    #[test]
    fn a_font_file_that_is_not_a_font_counts_as_missing() {
        let _turn = fallback_log();
        let locate: LocateSystemFont = Box::new(|_| vec![PathBuf::from(ASSETS).join("README.md")]);
        let mut fonts = Fonts::new(locate, EmojiStyle::default());
        let face = fonts.face(&system("Broken"), Role::WidgetMono);
        assert_eq!(&*face.family, "JetBrainsMono Nerd Font Mono");
        assert_eq!(fonts.take_notices().len(), 1);
    }

    #[test]
    fn an_emoji_is_drawn_in_colour_by_either_emoji_font() {
        for style in [EmojiStyle::NotoColor, EmojiStyle::Twemoji] {
            let mut fonts = Fonts::new(Box::new(|_| Vec::new()), style);
            let face = fonts.face(&FontId::Default, Role::WidgetMono);
            // Plain text loads no emoji font and has no colour in it.
            assert_eq!(coloured_pixels(&mut fonts, &face, "ab"), 0);
            assert_eq!(fonts.system.db().len(), 1);
            let coloured = coloured_pixels(&mut fonts, &face, "a\u{1F600}b");
            assert!(coloured > 300, "{style:?}: {coloured} coloured pixels");
            assert_eq!(fonts.system.db().len(), 2, "{style:?}");
            // In a font that has no emoji of its own, too.
            let orbitron = fonts.face(&FontId::Default, Role::WidgetDisplay);
            let coloured = coloured_pixels(&mut fonts, &orbitron, "1\u{1F319}2");
            assert!(coloured > 300, "{style:?}: {coloured} coloured pixels");
        }
    }

    #[test]
    fn a_glyph_the_font_lacks_comes_from_the_bundled_mono_font() {
        let mut fonts = Fonts::bundled();
        let orbitron = fonts.face(&FontId::Default, Role::WidgetDisplay);
        // Orbitron is Latin only; U+0416 is Cyrillic, U+F017 a Nerd Font icon.
        let mut line = fonts.line(&orbitron, "A\u{0416}\u{F017}", 40.0, false);
        let glyphs: Vec<_> = line
            .buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter())
            .map(|glyph| (glyph.glyph_id, glyph.font_id))
            .collect();
        assert_eq!(glyphs.len(), 3);
        assert_eq!(line.missing_glyphs(), 0);
        assert_ne!(glyphs[0].1, glyphs[1].1);
        assert_eq!(glyphs[1].1, glyphs[2].1);
        let (w, _) = fonts.measure(&mut line);
        assert!(w > 60.0, "{w}");
    }

    #[test]
    fn orbitron_s_weights_are_selected_from_its_one_file() {
        // ADR-015: the variable font's `wght` axis works through cosmic-text.
        let mut fonts = Fonts::bundled();
        let orbitron = fonts.face(&FontId::Default, Role::WidgetDisplay);
        let mut inked = |weight: u16| {
            let mut line = fonts.line(&orbitron, "", 40.0, false);
            let attrs = Attrs::new()
                .family(Family::Name(&orbitron.family))
                .weight(fontdb::Weight(weight));
            line.buffer
                .set_text("ZENITH 0123", &attrs, Shaping::Advanced, None);
            line.buffer.shape_until_scroll(&mut fonts.system, true);
            let mut pixmap = Pixmap::new(500, 80).unwrap();
            fonts.draw(&mut line, &mut pixmap, 4, 4, Color::WHITE);
            pixmap.pixels().iter().filter(|p| p.alpha() > 128).count()
        };
        let (regular, bold, black) = (inked(400), inked(700), inked(900));
        assert!(regular * 5 < bold * 4, "{regular} {bold}");
        assert!(bold < black, "{bold} {black}");
    }

    #[test]
    fn plain_emoji_has_no_colour() {
        let mut fonts = Fonts::new(Box::new(|_| Vec::new()), EmojiStyle::Plain);
        let face = fonts.face(&FontId::Default, Role::WidgetMono);
        assert_eq!(coloured_pixels(&mut fonts, &face, "a\u{1F600}b"), 0);
    }

    #[test]
    fn tabular_digits_take_the_same_width_in_a_font_whose_digits_do_not() {
        let mut fonts = Fonts::bundled();
        let orbitron = fonts.face(&FontId::Default, Role::WidgetDisplay);
        let mut width = |text: &str, tabular: bool| {
            let mut line = fonts.line(&orbitron, text, 40.0, tabular);
            fonts.measure(&mut line).0
        };
        // Orbitron's 1 is about half as wide as its 0.
        assert!(width("11:11:11", false) < 0.8 * width("00:00:00", false));
        let ones = width("11:11:11", true);
        assert!((ones - width("00:00:00", true)).abs() < 0.01);
        assert!((ones - width("12:34:56", true)).abs() < 0.01);
        // Only the digits are put in cells.
        assert!(width("11 PM", true) < width("11 WM", true));
    }

    #[test]
    fn a_tabular_line_reused_for_a_new_text_keeps_its_width() {
        let mut fonts = Fonts::bundled();
        let orbitron = fonts.face(&FontId::Default, Role::WidgetDisplay);
        let mut line = fonts.line(&orbitron, "00:00:00", 40.0, true);
        let before = fonts.measure(&mut line).0;
        fonts.set(&mut line, "11:11:11");
        assert!((fonts.measure(&mut line).0 - before).abs() < 0.01);
    }
}

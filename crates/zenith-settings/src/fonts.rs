//! The shared font picker (docs/specs/settings-app.md §4.5, DESIGN §13.2):
//! Default, the bundled fonts, then the installed families, each drawn in
//! its own face. The installed list, the previews and the window's own font
//! file are all read on one thread, `font-list`, started the first time a
//! picker needs it; `ui()` only shows what has arrived.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, Align2, Rect, Sense, TextureHandle, pos2, vec2};
use zenith_core::fonts::{Bundled, EmojiStyle, FontId, Role};
use zenith_render::Fonts;

/// The files of an installed font family, from the platform layer.
pub type LocateFonts = Arc<dyn Fn(&str) -> Vec<PathBuf> + Send + Sync>;
/// Every installed family's name, sorted; empty if Windows doesn't answer.
/// Blocks: called on the `font-list` thread.
pub type ListFonts = Box<dyn Fn() -> Vec<String> + Send>;

/// A preview's text height in points.
const PREVIEW_POINTS: f32 = 15.0;
const ROW_HEIGHT: f32 = 24.0;
const LIST_HEIGHT: f32 = 264.0;
const PICKER_WIDTH: f32 = 230.0;

/// A picture: width, height and premultiplied RGBA.
type Picture = (u32, u32, Vec<u8>);

enum Job {
    List,
    /// A font's name drawn in that font, `px` pixels high.
    Preview(FontId, f32),
    /// The file of the font the window's own text is drawn in.
    WindowFont(FontId),
}

enum Done {
    Families(Vec<String>),
    Preview(FontId, Option<Picture>),
    WindowFont((String, Vec<u8>)),
}

/// The installed families, as far as the picker knows them.
#[derive(Debug, PartialEq, Eq)]
enum Installed {
    NotAsked,
    Loading,
    Ready(Vec<String>),
    /// Windows gave none.
    Failed,
}

/// What has been asked of the `font-list` thread for each font, and what
/// came back: one request per font, however often its row is shown.
struct Previews<T> {
    slots: HashMap<FontId, Option<T>>,
}

impl<T> Previews<T> {
    fn new() -> Self {
        Self {
            slots: HashMap::new(),
        }
    }

    /// Whether `id`'s preview has to be asked for: true the first time it
    /// is wanted and never again.
    fn want(&mut self, id: &FontId) -> bool {
        if self.slots.contains_key(id) {
            return false;
        }
        self.slots.insert(id.clone(), None);
        true
    }

    /// The preview of `id` arrived; `None` if it could not be drawn.
    fn put(&mut self, id: FontId, preview: Option<T>) {
        self.slots.insert(id, preview);
    }

    fn get(&self, id: &FontId) -> Option<&T> {
        self.slots.get(id).and_then(Option::as_ref)
    }

    /// Forgets every preview, so each is asked for again.
    fn clear(&mut self) {
        self.slots.clear();
    }
}

/// The families whose name contains `query`, whatever the case; all of
/// them for an empty query.
fn filter<'a>(families: &'a [String], query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    families
        .iter()
        .map(String::as_str)
        .filter(|family| query.is_empty() || family.to_lowercase().contains(&query))
        .collect()
}

/// Whether `id` names an installed family that the list, now that it has
/// arrived, does not have.
fn is_missing(id: &FontId, installed: &Installed) -> bool {
    match (id, installed) {
        (FontId::System(family), Installed::Ready(families)) => !families
            .iter()
            .any(|have| have.eq_ignore_ascii_case(family)),
        _ => false,
    }
}

/// The name of the font a role uses when nothing is chosen, for the
/// Default row: the first of its defaults.
pub fn default_name(role: Role) -> &'static str {
    match role.defaults().first() {
        Some(zenith_core::fonts::DefaultFont::System(family)) => family,
        Some(zenith_core::fonts::DefaultFont::Bundled(bundled)) => bundled.name(),
        None => "",
    }
}

/// Every font picker's shared state: the thread, the installed list, the
/// previews and the search text of the picker that is open.
pub struct FontPicker {
    locate: LocateFonts,
    /// Taken when the thread starts.
    list: Option<ListFonts>,
    jobs: Option<Sender<Job>>,
    done_send: Sender<Done>,
    done: Receiver<Done>,
    installed: Installed,
    previews: Previews<TextureHandle>,
    /// The scale the previews were drawn for.
    scale: f32,
    /// The open picker and what is typed in its search box.
    search: (u64, String),
    /// The font the window's text was last set to, or asked to be.
    window_font: FontId,
}

impl FontPicker {
    /// `window_font` is the Settings font the window opened with.
    pub fn new(locate: LocateFonts, list: ListFonts, window_font: FontId) -> Self {
        let (done_send, done) = channel();
        Self {
            locate,
            list: Some(list),
            jobs: None,
            done_send,
            done,
            installed: Installed::NotAsked,
            previews: Previews::new(),
            scale: 0.0,
            search: (0, String::new()),
            window_font,
        }
    }

    /// Hands `job` to the `font-list` thread, starting it at the first
    /// one. A thread that can't start is logged, and the pickers keep to
    /// the bundled fonts.
    fn ask(&mut self, ctx: &egui::Context, job: Job) {
        if self.jobs.is_none() {
            let Some(list) = self.list.take() else {
                return;
            };
            let (jobs, wanted) = channel();
            let (locate, done, wake) = (
                Arc::clone(&self.locate),
                self.done_send.clone(),
                ctx.clone(),
            );
            let started = std::thread::Builder::new()
                .name("font-list".into())
                .spawn(move || {
                    for job in wanted {
                        let answer = work(job, &locate, &list);
                        // The window is gone if this fails: nothing to tell.
                        if done.send(answer).is_err() {
                            return;
                        }
                        wake.request_repaint();
                    }
                });
            match started {
                Ok(_) => self.jobs = Some(jobs),
                Err(e) => {
                    tracing::error!(target: "error", "settings: the font-list thread could not start: {e}");
                    self.installed = Installed::Failed;
                    return;
                }
            }
        }
        if let Some(jobs) = &self.jobs {
            // The thread is gone only with the window.
            let _ = jobs.send(job);
        }
    }

    /// Takes what the thread has made. Returns the window's font when a
    /// new one has been read, for [`crate::look::install`].
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<(String, Vec<u8>)> {
        let mut window_font = None;
        while let Ok(done) = self.done.try_recv() {
            match done {
                Done::Families(families) if families.is_empty() => {
                    tracing::warn!(target: "render", "settings: Windows gave no installed fonts");
                    self.installed = Installed::Failed;
                }
                Done::Families(families) => self.installed = Installed::Ready(families),
                Done::Preview(id, picture) => {
                    let texture = picture.map(|(w, h, rgba)| {
                        let image = egui::ColorImage::from_rgba_premultiplied(
                            [w as usize, h as usize],
                            &rgba,
                        );
                        ctx.load_texture(format!("font {id}"), image, egui::TextureOptions::LINEAR)
                    });
                    self.previews.put(id, texture);
                }
                Done::WindowFont(font) => window_font = Some(font),
            }
        }
        window_font
    }

    /// Asks for the window's font file when the Settings role's font is no
    /// longer the one the window is drawn in.
    pub fn follow_window_font(&mut self, ctx: &egui::Context, chosen: &FontId) {
        if *chosen != self.window_font {
            self.window_font = chosen.clone();
            self.ask(ctx, Job::WindowFont(chosen.clone()));
        }
    }

    /// A button `width` wide showing `current` that opens the list; returns the font
    /// chosen, if one was. `default` is what Default means here ("Segoe UI
    /// Variable", or "the app's font" for a widget).
    pub fn button(
        &mut self,
        ui: &mut egui::Ui,
        salt: impl Hash,
        current: &FontId,
        default: &str,
        width: f32,
    ) -> Option<FontId> {
        let ctx = ui.ctx().clone();
        let scale = ctx.pixels_per_point();
        if (scale - self.scale).abs() > f32::EPSILON {
            // Drawn for another scale: blurry here.
            self.scale = scale;
            self.previews.clear();
        }
        let missing = is_missing(current, &self.installed);
        let shown = match current {
            FontId::Default => format!("Default ({default})"),
            other if missing => format!("{} (missing)", other.name()),
            other => other.name().to_string(),
        };
        let shown = if missing {
            egui::RichText::new(shown).color(ui.visuals().warn_fg_color)
        } else {
            egui::RichText::new(shown)
        };
        let id = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            salt.hash(&mut hasher);
            hasher.finish()
        };
        let mut chosen = None;
        let response = egui::ComboBox::from_id_salt(("font picker", id))
            .width(width)
            .height(LIST_HEIGHT + 80.0)
            .selected_text(shown)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                chosen = self.list(ui, id, current, default);
                if chosen.is_some() {
                    ui.close();
                }
            })
            .response;
        if missing {
            response.on_hover_text("This font isn't installed on this PC; the default is used");
        }
        chosen
    }

    /// The open picker's search box and rows.
    fn list(
        &mut self,
        ui: &mut egui::Ui,
        id: u64,
        current: &FontId,
        default: &str,
    ) -> Option<FontId> {
        let ctx = ui.ctx().clone();
        if self.installed == Installed::NotAsked {
            self.installed = Installed::Loading;
            self.ask(&ctx, Job::List);
        }
        if self.search.0 != id {
            self.search = (id, String::new());
        }
        ui.set_min_width(PICKER_WIDTH);
        ui.add(
            crate::form::line_edit(&mut self.search.1)
                .hint_text("Search fonts")
                .desired_width(f32::INFINITY),
        );
        let query = self.search.1.clone();
        let mut rows: Vec<(FontId, String)> = Vec::new();
        let bundled: Vec<String> = Bundled::ALL.iter().map(|b| b.name().to_string()).collect();
        for name in filter(&bundled, &query) {
            if let Some(b) = Bundled::ALL.into_iter().find(|b| b.name() == name) {
                rows.push((FontId::Bundled(b), name.to_string()));
            }
        }
        if let Installed::Ready(families) = &self.installed {
            rows.extend(
                filter(families, &query)
                    .into_iter()
                    .map(|family| (FontId::System(family.to_string()), family.to_string())),
            );
        }
        rows.sort_by_cached_key(|(_, name)| name.to_lowercase());
        if query.trim().is_empty() {
            rows.insert(0, (FontId::Default, format!("Default ({default})")));
        }
        let mut chosen = None;
        let mut wanted = Vec::new();
        crate::form::dragged(
            egui::ScrollArea::vertical()
                .max_height(LIST_HEIGHT)
                .auto_shrink([false, true]),
        )
        .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            // Only the rows on screen are drawn, and only they ask for
            // a preview.
            for (font, name) in &rows[range] {
                if *font != FontId::Default && self.previews.want(font) {
                    wanted.push(font.clone());
                }
                if self.row(ui, font, name, font == current) {
                    chosen = Some(font.clone());
                }
            }
        });
        for font in wanted {
            let px = PREVIEW_POINTS * self.scale;
            self.ask(&ctx, Job::Preview(font, px));
        }
        match &self.installed {
            Installed::Loading | Installed::NotAsked => {
                ui.weak("Loading installed fonts…");
            }
            Installed::Failed => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Windows gave no installed fonts; only the bundled ones are listed",
                );
            }
            Installed::Ready(_) if rows.is_empty() => {
                ui.weak("No font matches the search");
            }
            Installed::Ready(_) => {}
        }
        chosen
    }

    /// One row: the font's name in its own face once the preview has
    /// arrived, in the window's font until then. Returns whether it was
    /// clicked.
    fn row(&self, ui: &mut egui::Ui, font: &FontId, name: &str, selected: bool) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
        let visuals = ui.visuals();
        if selected {
            ui.painter()
                .rect_filled(rect, 3.0, visuals.selection.bg_fill);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, 3.0, visuals.widgets.hovered.bg_fill);
        }
        let ink = visuals.text_color();
        let left = rect.left() + 6.0;
        match self.previews.get(font) {
            Some(texture) => {
                // Drawn in white for the window's scale: shown at its own
                // size in the text colour.
                let size = texture.resolution_vec2() / self.scale.max(1.0);
                let size = vec2(size.x.min(rect.width() - 12.0), size.y.min(rect.height()));
                let at = Rect::from_min_size(pos2(left, rect.center().y - size.y / 2.0), size);
                let uv = Rect::from_min_max(
                    pos2(0.0, 0.0),
                    pos2(
                        size.x * self.scale.max(1.0) / texture.resolution_vec2().x,
                        size.y * self.scale.max(1.0) / texture.resolution_vec2().y,
                    ),
                );
                ui.painter().image(texture.id(), at, uv, ink);
            }
            None => {
                ui.painter().text(
                    pos2(left, rect.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    egui::TextStyle::Body.resolve(ui.style()),
                    ink,
                );
            }
        }
        response.on_hover_text(name).clicked()
    }
}

/// One job, on the `font-list` thread.
fn work(job: Job, locate: &LocateFonts, list: &ListFonts) -> Done {
    match job {
        Job::List => Done::Families(list()),
        Job::Preview(id, px) => {
            let picture = preview(&id, px, locate);
            Done::Preview(id, picture)
        }
        Job::WindowFont(id) => Done::WindowFont(crate::look::settings_font(&id, &**locate)),
    }
}

/// `id`'s name drawn in that font in white, `px` pixels high; `None` for a
/// family that isn't installed, which is listed by name alone. A set of
/// fonts is made for the one picture and let go, so scrolling the list does
/// not keep every installed font in memory.
fn preview(id: &FontId, px: f32, locate: &LocateFonts) -> Option<Picture> {
    if let FontId::System(family) = id
        && locate(family).is_empty()
    {
        return None;
    }
    let files = Arc::clone(locate);
    let mut fonts = Fonts::new(Box::new(move |family| files(family)), EmojiStyle::Plain);
    let face = fonts.face(id, Role::WidgetText);
    let mut line = fonts.line(&face, id.name(), px.clamp(8.0, 96.0), false);
    let (w, h) = fonts.measure(&mut line);
    let (w, h) = (
        w.ceil().clamp(1.0, 1024.0) as u32,
        h.ceil().clamp(1.0, 256.0) as u32,
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    fonts.draw(&mut line, &mut pixmap, 0, 0, tiny_skia::Color::WHITE);
    Some((w, h, pixmap.take()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(family: &str) -> FontId {
        FontId::System(family.into())
    }

    #[test]
    fn a_preview_is_asked_for_once_per_family() {
        let mut previews: Previews<u32> = Previews::new();
        // The first time a row is on screen it asks; while the picture is
        // being made, and after it has come, it does not.
        assert!(previews.want(&system("Georgia")));
        assert!(!previews.want(&system("Georgia")));
        assert_eq!(previews.get(&system("Georgia")), None);
        // Another family is another picture, and so is a bundled font.
        assert!(previews.want(&system("Verdana")));
        assert!(previews.want(&FontId::Bundled(Bundled::Orbitron)));
        previews.put(system("Georgia"), Some(1));
        previews.put(system("Verdana"), Some(2));
        assert_eq!(previews.get(&system("Georgia")), Some(&1));
        assert_eq!(previews.get(&system("Verdana")), Some(&2));
        assert!(!previews.want(&system("Georgia")));
        // One that could not be drawn is not asked for again either.
        previews.put(FontId::Bundled(Bundled::Orbitron), None);
        assert!(!previews.want(&FontId::Bundled(Bundled::Orbitron)));
        assert_eq!(previews.get(&FontId::Bundled(Bundled::Orbitron)), None);
        // A new scale draws them all again.
        previews.clear();
        assert!(previews.want(&system("Georgia")));
    }

    #[test]
    fn the_search_finds_a_family_by_any_part_of_its_name_whatever_the_case() {
        let families: Vec<String> = ["Arial", "Segoe UI", "Segoe UI Variable", "Yu Gothic UI"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            filter(&families, ""),
            ["Arial", "Segoe UI", "Segoe UI Variable", "Yu Gothic UI"]
        );
        assert_eq!(filter(&families, "  "), filter(&families, ""));
        assert_eq!(
            filter(&families, "segoe"),
            ["Segoe UI", "Segoe UI Variable"]
        );
        assert_eq!(
            filter(&families, " UI "),
            ["Segoe UI", "Segoe UI Variable", "Yu Gothic UI"]
        );
        assert_eq!(filter(&families, "VARI"), ["Segoe UI Variable"]);
        assert_eq!(filter(&families, "comic"), Vec::<&str>::new());
    }

    #[test]
    fn a_chosen_family_that_is_not_in_the_list_is_missing() {
        let ready = Installed::Ready(vec!["Arial".into(), "Segoe UI".into()]);
        assert!(is_missing(&system("Comic Neue"), &ready));
        assert!(!is_missing(&system("segoe ui"), &ready));
        assert!(!is_missing(&FontId::Default, &ready));
        assert!(!is_missing(&FontId::Bundled(Bundled::Orbitron), &ready));
        // Nothing is called missing before the list has come, or without one.
        for unknown in [Installed::NotAsked, Installed::Loading, Installed::Failed] {
            assert!(!is_missing(&system("Comic Neue"), &unknown));
        }
    }

    #[test]
    fn a_preview_is_the_fonts_name_in_white_and_none_for_a_family_not_installed() {
        let none: LocateFonts = Arc::new(|_| Vec::new());
        let (w, h, rgba) =
            preview(&FontId::Bundled(Bundled::Orbitron), 15.0, &none).expect("a bundled font");
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(w > 30 && h >= 15, "{w} x {h}");
        // Ink, and all of it white: the row tints it.
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 200));
        assert!(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] == p[3] && p[1] == p[3] && p[2] == p[3])
        );
        assert_eq!(preview(&system("No Such Family"), 15.0, &none), None);
    }
}

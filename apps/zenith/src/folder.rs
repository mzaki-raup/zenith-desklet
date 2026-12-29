//! What is in a folder on a dock (docs/specs/dock.md §4.11), and the windows
//! of an app that has several (§4.12): read on a thread of its own, and shown
//! in a window that opens as a menu does.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use zenith_core::value::ImageRef;
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::image::Decoded;
use zenith_platform_win::widget::{Clicked, Frame, PxRect, Tick, WidgetContent};
use zenith_platform_win::{icons, shell, window_effect};
use zenith_render::{
    Edge, Face, FolderCards, FolderEntry, FolderHit, FolderView, Fonts, LARGEST, Larger, Opening,
    Spread, Theme,
};

/// The most entries a grid has, and the most that are looked at.
const MOST: usize = 200;
const LOOKED_AT: usize = 5000;
/// Closing takes this much of the time that opening does.
const CLOSES: f32 = 0.6;
/// How long the wheel takes to bring the next one to the front, about.
const GLIDES: f32 = 0.07;
const FRAME: Duration = Duration::from_millis(16);
/// Icons that arrive are drawn this often at most.
const ARRIVE: Duration = Duration::from_millis(80);
/// The pointer rests on an entry once it was there this long, or this long
/// after a larger preview of another was shown.
const RESTS: Duration = Duration::from_millis(350);
const RESTS_AGAIN: Duration = Duration::from_millis(120);
/// A file's preview on its card is up to this many DIPs a side.
const ON_CARD: f32 = 110.0;
/// A larger preview is this far from the view, in DIPs, and comes this fast.
const APART: f32 = 10.0;
const COMES: Duration = Duration::from_millis(130);
/// The commands of its window: Open in File Explorer, and its entries.
pub const EXPLORER: usize = 0;
pub const ENTRY: usize = 1;

/// How a folder is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    As(Spread),
    Explorer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Name,
    Date,
    Kind,
}

fn word<'a>(settings: &'a Settings, key: &str) -> &'a str {
    match settings.get(key) {
        Some(Setting::Text(text)) => text.as_str(),
        _ => "",
    }
}

/// How what the dock with `settings` shows opens: a folder, or the `windows`
/// of an app.
pub fn opening(settings: &Settings, windows: bool) -> Opening {
    let key = if windows {
        "windows_effect"
    } else {
        "folder_effect"
    };
    Opening::parse(word(settings, key)).unwrap_or_default()
}

/// Whether a view of the dock with `settings` has previews on its cards, and
/// a larger one of what the pointer rests on (§4.13).
pub fn previews(settings: &Settings, windows: bool) -> (bool, bool) {
    let (cards, larger) = if windows {
        ("windows_previews", "windows_larger")
    } else {
        ("folder_previews", "folder_larger")
    };
    let on = |key| !matches!(settings.get(key), Some(Setting::Bool(false)));
    (on(cards), on(larger))
}

/// What is in a view, in the order it is shown.
#[derive(Clone)]
pub enum Has {
    Folder(Arc<Listing>),
    Windows(Vec<isize>),
}

impl Has {
    /// The larger picture of the entry `n`, if there is one; `scale` pixels
    /// to a DIP. It may wait for an app or a disk.
    pub fn larger(&self, n: usize, scale: f32) -> Option<ImageRef> {
        let most = (
            (LARGEST.0 * scale).ceil() as u32,
            (LARGEST.1 * scale).ceil() as u32,
        );
        let picture = match self {
            Self::Folder(listing) => listing.preview(n, most.0)?,
            Self::Windows(windows) => window_effect::small_picture(*windows.get(n)?, most)?,
        };
        ImageRef::new(picture.width, picture.height, picture.rgba.into())
    }
}

/// How the dock with `settings` shows a folder.
pub fn chosen(settings: &Settings) -> (View, Order) {
    let view = match word(settings, "folder_view") {
        "explorer" => View::Explorer,
        view => View::As(Spread::parse(view).unwrap_or_default()),
    };
    let order = match word(settings, "folder_order") {
        "date" => Order::Date,
        "kind" => Order::Kind,
        _ => Order::Name,
    };
    (view, order)
}

/// Pictures on their way to the window that shows them: the entry each is of,
/// and whether it is what a window shows or a file's preview, not an icon.
#[derive(Default)]
pub struct Arrivals {
    pictures: Mutex<Vec<(usize, bool, Arc<ImageRef>)>>,
    closed: AtomicBool,
}

impl Arrivals {
    fn add(&self, n: usize, preview: bool, picture: Arc<ImageRef>) {
        let mut pictures = self.pictures.lock().unwrap_or_else(PoisonError::into_inner);
        pictures.push((n, preview, picture));
    }

    fn take(&self) -> Vec<(usize, bool, Arc<ImageRef>)> {
        std::mem::take(&mut *self.pictures.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// Nothing shows them any more.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    /// Fetches a small picture of each of `windows`, at most `most` pixels
    /// large, until it is closed; `told` after each. In memory only
    /// (ADR-048).
    pub fn fetch_windows(&self, windows: &[isize], most: (u32, u32), told: impl Fn()) {
        for (n, window) in windows.iter().enumerate() {
            if self.is_closed() {
                return;
            }
            // One without is shown by its app's icon.
            let picture = window_effect::small_picture(*window, most)
                .and_then(|p| ImageRef::new(p.width, p.height, p.rgba.into()));
            if let Some(picture) = picture {
                self.add(n, true, Arc::new(picture));
                told();
            }
        }
    }
}

/// Where the preview of an entry may come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Previewed {
    /// It is a folder or a shortcut, which has none.
    Nowhere,
    /// Only what Windows kept: the file is not to be fetched for it.
    Kept,
    File,
}

impl Previewed {
    fn of(entry: &shell::FolderEntry) -> Self {
        // Its shown name lacks the ending of a shortcut.
        if entry.folder || shown_name(&entry.name).len() < entry.name.len() {
            Self::Nowhere
        } else if entry.away {
            Self::Kept
        } else {
            Self::File
        }
    }
}

/// A folder as it is shown. Its icons arrive one by one.
pub struct Listing {
    pub folder: PathBuf,
    /// The names as they are shown, and what each opens.
    pub names: Vec<Arc<str>>,
    pub paths: Vec<PathBuf>,
    /// What preview each may have.
    from: Vec<Previewed>,
    /// How many are not shown, in words.
    pub left_out: String,
    pub icons: Arc<Arrivals>,
}

/// What a name is shown as: File Explorer leaves these endings out too.
fn shown_name(name: &str) -> &str {
    let ending = name.rsplit_once('.').filter(|(start, end)| {
        !start.is_empty() && ["lnk", "url"].iter().any(|e| end.eq_ignore_ascii_case(e))
    });
    ending.map_or(name, |(start, _)| start)
}

fn kind_of(name: &str) -> String {
    let ending = Path::new(name).extension();
    ending.map_or(String::new(), |e| e.to_string_lossy().to_lowercase())
}

/// Puts `all` in the order the user has them in.
fn sort(all: &mut [shell::FolderEntry], order: Order) {
    let by_name = |a: &shell::FolderEntry, b: &shell::FolderEntry| {
        let folders = b.folder.cmp(&a.folder);
        folders.then_with(|| shell::compare_names(&a.name, &b.name))
    };
    match order {
        Order::Name => all.sort_by(by_name),
        Order::Date => all.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| by_name(a, b))),
        Order::Kind => all.sort_by(|a, b| {
            let folders = b.folder.cmp(&a.folder);
            let kinds = || kind_of(&a.name).cmp(&kind_of(&b.name));
            folders.then_with(kinds).then_with(|| by_name(a, b))
        }),
    }
}

impl Listing {
    /// Reads `folder` to be shown as `spread`. It may wait for a slow disk.
    pub fn read(folder: &Path, spread: Spread, order: Order) -> std::io::Result<Self> {
        let (mut all, more) = shell::list(folder, LOOKED_AT)?;
        sort(&mut all, order);
        let most = spread.most(false).unwrap_or(MOST);
        let left = all.len().saturating_sub(most);
        all.truncate(most);
        let left_out = match (left, more) {
            (0, false) => String::new(),
            (left, false) => format!("{left} more"),
            (left, true) => format!("more than {left} more"),
        };
        Ok(Self {
            folder: folder.to_owned(),
            names: all.iter().map(|e| Arc::from(shown_name(&e.name))).collect(),
            from: all.iter().map(Previewed::of).collect(),
            paths: all.into_iter().map(|e| e.path).collect(),
            left_out,
            icons: Arc::default(),
        })
    }

    /// The preview of the entry `n`, up to `side` pixels a side.
    fn preview(&self, n: usize, side: u32) -> Option<Decoded> {
        let kept_only = match self.from.get(n)? {
            Previewed::Nowhere => return None,
            Previewed::Kept => true,
            Previewed::File => false,
        };
        icons::preview(&self.paths[n].to_string_lossy(), side, kept_only).ok()
    }

    /// Fetches its icons, up to 60 DIPs a side, `scale` pixels to one, and
    /// with `previews` those after them, until it is closed; `told` when some
    /// are there.
    pub fn fetch(&self, scale: f32, previews: bool, told: impl Fn()) {
        // As large as the largest view has them.
        let side = (60.0 * scale).ceil() as u32;
        let card = (ON_CARD * scale).ceil() as u32;
        let count = self.paths.len();
        let icons = (0..count).map(|n| (n, false));
        let previews = (0..count).filter(|_| previews).map(|n| (n, true));
        let mut last = Instant::now();
        let mut waiting = false;
        for (n, preview) in icons.chain(previews) {
            if self.icons.is_closed() {
                return;
            }
            // One without an icon is shown by a plain plate.
            let picture = if preview {
                self.preview(n, card)
            } else {
                icons::extract(&self.paths[n].to_string_lossy(), side).ok()
            };
            let picture = picture.and_then(|p| ImageRef::new(p.width, p.height, p.rgba.into()));
            let Some(picture) = picture else {
                continue;
            };
            self.icons.add(n, preview, Arc::new(picture));
            waiting = true;
            if last.elapsed() >= ARRIVE {
                told();
                (last, waiting) = (Instant::now(), false);
            }
        }
        if waiting {
            told();
        }
    }

    /// As it is shown, without its icons.
    pub fn entries(&self) -> Vec<FolderEntry> {
        let entry = |name: &Arc<str>| FolderEntry {
            name: Arc::clone(name),
            ..FolderEntry::default()
        };
        self.names.iter().map(entry).collect()
    }
}

/// Told of the entry the pointer rests on and where in the window that is, or
/// that it rests on none any more.
pub type Told = Box<dyn Fn(Option<(usize, (i32, i32))>)>;

/// Waits for the pointer to rest on an entry.
struct Rests {
    told: Told,
    /// The entry it is on, and when it will have rested there.
    on: Option<(usize, Instant)>,
    /// It was told of one.
    shown: bool,
}

impl Rests {
    fn point(&mut self, over: Option<FolderHit>) {
        let wait = if self.shown { RESTS_AGAIN } else { RESTS };
        self.stop();
        if let Some(FolderHit::Entry(n)) = over {
            self.on = Some((n, Instant::now() + wait));
        }
    }

    fn stop(&mut self) {
        self.on = None;
        if std::mem::take(&mut self.shown) {
            (self.told)(None);
        }
    }

    /// Tells of the entry once it is time: how long there is to wait.
    fn wait(&mut self, at: (i32, i32)) -> Option<Duration> {
        let (n, when) = self.on?;
        let left = when.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        self.on = None;
        self.shown = true;
        (self.told)(Some((n, at)));
        None
    }
}

/// The window's content.
pub struct FolderWindow {
    view: FolderView,
    cards: FolderCards,
    arrivals: Arc<Arrivals>,
    face: Face,
    fonts: Rc<RefCell<Fonts>>,
    theme: Theme,
    /// It opens and closes by an animation.
    animated: bool,
    /// It is on its way in or, if `leaves`, out, since this.
    since: Option<Instant>,
    leaves: bool,
    /// The entry that is to be in front, and when that was last nearer.
    to: f32,
    glided: Option<Instant>,
    scale: f32,
    /// Of the wheel, less than a row.
    turned: i32,
    changed: bool,
    picture: Vec<u8>,
    /// Where the pointer was last.
    at: (i32, i32),
    rests: Option<Rests>,
}

impl FolderWindow {
    pub fn new(
        view: FolderView,
        arrivals: Arc<Arrivals>,
        (face, fonts): (Face, Rc<RefCell<Fonts>>),
        theme: Theme,
        animations: bool,
    ) -> Self {
        Self {
            to: view.front,
            view,
            cards: FolderCards::default(),
            arrivals,
            face,
            fonts,
            theme,
            animated: animations,
            since: animations.then(Instant::now),
            leaves: false,
            glided: None,
            scale: 1.0,
            turned: 0,
            changed: true,
            picture: Vec::new(),
            at: (0, 0),
            rests: None,
        }
    }

    /// Has `told` hear of the entry the pointer rests on.
    pub fn tell_of_rest(&mut self, told: Told) {
        self.rests = Some(Rests {
            told,
            on: None,
            shown: false,
        });
    }

    /// Where its corner goes for it to be at `beside`, the point next to the
    /// folder's icon, in `work`: all in pixels, `scale` to a DIP.
    pub fn corner(&self, beside: (f32, f32), work: PxRect, scale: f32) -> (i32, i32) {
        let (w, h) = self.view.size();
        let (w, h) = (w * scale, h * scale);
        let (x, y) = match self.view.edge {
            Edge::Bottom => (beside.0 - self.view.stem() * scale, beside.1 - h),
            Edge::Top => (beside.0 - self.view.stem() * scale, beside.1),
            Edge::Left => (beside.0, beside.1 - h / 2.0),
            Edge::Right => (beside.0 - w, beside.1 - h / 2.0),
        };
        let within = |at: f32, long: f32, from: i32, to: i32| {
            (at.round() as i32).min(to - long.ceil() as i32).max(from)
        };
        (
            within(x, w, work.left, work.right),
            within(y, h, work.top, work.bottom),
        )
    }

    fn hit(&self, at: (i32, i32)) -> Option<FolderHit> {
        self.view
            .hit((at.0 as f32 / self.scale, at.1 as f32 / self.scale))
    }

    fn point(&mut self, over: Option<FolderHit>) -> bool {
        let changed = self.view.over != over;
        self.view.over = over;
        self.changed |= changed;
        if let Some(rests) = self.rests.as_mut().filter(|_| changed) {
            rests.point(over);
        }
        changed
    }

    /// How far on its way it is, from 0 to 1; `None` once it is there.
    fn on_its_way(&self) -> Option<f32> {
        let long = self.view.opening.length().as_secs_f32();
        let long = if self.leaves { long * CLOSES } else { long };
        let t = self.since?.elapsed().as_secs_f32() / long;
        (t < 1.0).then_some(t)
    }

    /// Brings the one that is to be in front nearer: whether it has further
    /// to go.
    fn glide(&mut self) -> bool {
        let Some(last) = self.glided else {
            return false;
        };
        let part = 1.0 - (-last.elapsed().as_secs_f32() / GLIDES).exp();
        self.view.front += (self.to - self.view.front) * part;
        self.changed = true;
        let on = self.animated && (self.to - self.view.front).abs() > 0.004;
        if !on {
            self.view.front = self.to;
        }
        self.glided = on.then(Instant::now);
        on
    }
}

impl Drop for FolderWindow {
    fn drop(&mut self) {
        self.arrivals.close();
    }
}

impl WidgetContent for FolderWindow {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        self.scale = dpi as f32 / 96.0;
        for (n, preview, picture) in self.arrivals.take() {
            self.changed = true;
            self.cards.forget(n);
            if let Some(entry) = self.view.entries.get_mut(n) {
                let to = if preview {
                    &mut entry.picture
                } else {
                    &mut entry.icon
                };
                *to = Some(picture);
            }
        }
        let glided = self.glided.is_some();
        let gliding = self.glide();
        if glided && !gliding && self.view.over.is_some() {
            // Another one is under the pointer now.
            self.point(self.hit(self.at));
        }
        let way = self.on_its_way();
        let at = self.at;
        let rests = self.rests.as_mut().filter(|_| way.is_none() && !gliding);
        let rests = rests.and_then(|rests| rests.wait(at));
        // The last step of the way is drawn too.
        let moved = self.since.is_some();
        if way.is_none() {
            self.since = None;
        }
        if !(redraw || moved || std::mem::take(&mut self.changed)) {
            return Tick {
                frame: None,
                next: rests,
            };
        }
        let through = match (way, self.leaves) {
            (Some(t), false) => t,
            (Some(t), true) => 1.0 - t,
            (None, leaves) => f32::from(u8::from(!leaves)),
        };
        let through = self.view.opening.at(through);
        let mut fonts = self.fonts.borrow_mut();
        let drawn = self.view.draw(
            &self.face,
            &mut fonts,
            &self.theme,
            self.scale,
            through,
            &mut self.cards,
        );
        drop(fonts);
        let next = (way.is_some() || gliding).then_some(FRAME).or(rests);
        let Some(drawn) = drawn else {
            return Tick { frame: None, next };
        };
        let (width, height) = (drawn.width(), drawn.height());
        self.picture = drawn.take();
        Tick {
            frame: Some(Frame {
                width,
                height,
                rgba: &self.picture,
            }),
            next,
        }
    }

    fn snap(&mut self, proposed: PxRect, _: PxRect, _: &[PxRect], _: u32) -> PxRect {
        proposed
    }

    fn pointer(&mut self, over: bool) {
        if !over {
            self.point(None);
        }
    }

    fn moved(&mut self, at: (i32, i32)) -> bool {
        self.at = at;
        self.point(self.hit(at))
    }

    fn wheel(&mut self, at: (i32, i32), delta: i32) -> bool {
        self.turned += delta;
        let rows = self.turned / 120;
        self.turned -= rows * 120;
        if self.view.spread.turns() {
            let last = self.view.entries.len().saturating_sub(1) as f32;
            let to = (self.to - rows as f32).clamp(0.0, last);
            if to != self.to {
                self.to = to;
                if let Some(rests) = &mut self.rests {
                    rests.stop();
                }
                self.glided.get_or_insert_with(Instant::now);
            }
            return true;
        }
        if self.view.scroll(-rows) {
            self.changed = true;
            self.point(self.hit(at));
        }
        true
    }

    fn click(&mut self, at: (i32, i32)) -> Option<Clicked> {
        Some(match self.hit(at) {
            Some(FolderHit::Entry(n)) => Clicked::Command(ENTRY + n),
            Some(FolderHit::Explorer) => Clicked::Command(EXPLORER),
            None => Clicked::Taken,
        })
    }

    fn locale_changed(&mut self) {}

    fn colors_changed(&mut self) {}

    fn leave(&mut self) -> bool {
        self.arrivals.close();
        self.rests = None;
        if self.animated && !self.leaves {
            // Closed on its way in, it goes back from there.
            let left = self.on_its_way().map_or(0.0, |t| 1.0 - t);
            let long = self.view.opening.length().mul_f32(CLOSES * left);
            self.since = Instant::now().checked_sub(long);
            self.leaves = true;
        }
        self.leaves
    }

    fn leaving(&self) -> bool {
        self.leaves && self.on_its_way().is_some()
    }
}

/// Where a larger preview goes: beside a view at `view`, level with the
/// pointer's `y`, on the side with more room, or else above or below it. In
/// `work`, all in pixels, `scale` to a DIP. Also the room it was given, in
/// DIPs; `None` if there is too little everywhere.
pub fn beside(
    larger: &Larger,
    (view, work): (PxRect, PxRect),
    y: i32,
    scale: f32,
) -> Option<((i32, i32), (f32, f32))> {
    let apart = (APART * scale).round() as i32;
    let (wide, high) = (work.right - work.left, work.bottom - work.top);
    let right = (work.right - view.right - apart, high);
    let left = (view.left - work.left - apart, high);
    let above = (wide, view.top - work.top - apart);
    let below = (wide, work.bottom - view.bottom - apart);
    let within = |at: i32, long: i32, from: i32, to: i32| at.min(to - long).max(from);
    let fits = |room: (i32, i32)| {
        let room = (room.0 as f32 / scale, room.1 as f32 / scale);
        let (w, h) = larger.size(room, scale)?;
        Some(((w * scale).ceil() as i32, (h * scale).ceil() as i32, room))
    };
    if let Some((w, h, room)) = fits(if left.0 > right.0 { left } else { right }) {
        let x = if left.0 > right.0 {
            view.left - apart - w
        } else {
            view.right + apart
        };
        return Some(((x, within(y - h / 2, h, work.top, work.bottom)), room));
    }
    let (w, h, room) = fits(if below.1 > above.1 { below } else { above })?;
    let y = if below.1 > above.1 {
        view.bottom + apart
    } else {
        view.top - apart - h
    };
    let middle = (view.left + view.right - w) / 2;
    Some(((within(middle, w, work.left, work.right), y), room))
}

/// The content of the window with a larger preview. It takes no click.
pub struct LargerWindow {
    drawn: Option<(u32, u32, Vec<u8>)>,
    animated: bool,
    since: Instant,
    /// All of it was shown.
    there: bool,
    faded: Vec<u8>,
}

impl LargerWindow {
    /// `drawn` is its picture: width, height and premultiplied RGBA.
    pub fn new(drawn: (u32, u32, Vec<u8>), animated: bool) -> Self {
        Self {
            drawn: Some(drawn),
            animated,
            since: Instant::now(),
            there: false,
            faded: Vec::new(),
        }
    }
}

impl WidgetContent for LargerWindow {
    fn tick(&mut self, _: u32, redraw: bool) -> Tick<'_> {
        let none = Tick {
            frame: None,
            next: None,
        };
        let Some((width, height, pixels)) = &self.drawn else {
            return none;
        };
        if self.there && !redraw {
            return none;
        }
        let t = self.since.elapsed().as_secs_f32() / COMES.as_secs_f32();
        let (rgba, next) = if self.animated && t < 1.0 {
            let part = (t * 255.0) as u32;
            self.faded.clear();
            let faded = pixels.iter().map(|c| (u32::from(*c) * part / 255) as u8);
            self.faded.extend(faded);
            (&self.faded, Some(FRAME))
        } else {
            self.there = true;
            (pixels, None)
        };
        Tick {
            frame: Some(Frame {
                width: *width,
                height: *height,
                rgba,
            }),
            next,
        }
    }

    fn snap(&mut self, proposed: PxRect, _: PxRect, _: &[PxRect], _: u32) -> PxRect {
        proposed
    }

    fn locale_changed(&mut self) {}

    fn colors_changed(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: bool, age: u64) -> shell::FolderEntry {
        shell::FolderEntry {
            name: name.into(),
            path: PathBuf::from(name),
            folder,
            away: false,
            modified: Some(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1000 - age)),
        }
    }

    #[test]
    fn a_folder_is_in_the_order_the_user_chose() {
        let all = [
            entry("Picture 10.png", false, 1),
            entry("notes.txt", false, 5),
            entry("Picture 9.PNG", false, 3),
            entry("Zoo", true, 9),
        ];
        let sorted = |order| {
            let mut all = all.clone();
            sort(&mut all, order);
            all.map(|e| e.name)
        };
        let names = ["Zoo", "notes.txt", "Picture 9.PNG", "Picture 10.png"];
        assert_eq!(sorted(Order::Name), names);
        let dates = ["Picture 10.png", "Picture 9.PNG", "notes.txt", "Zoo"];
        assert_eq!(sorted(Order::Date), dates);
        let kinds = ["Zoo", "Picture 9.PNG", "Picture 10.png", "notes.txt"];
        assert_eq!(sorted(Order::Kind), kinds);
    }

    #[test]
    fn a_grid_shows_200_and_a_fan_9_and_both_say_what_is_left_out() {
        let folder = std::env::temp_dir().join(format!("zenith-folder-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for n in 0..203 {
            std::fs::write(folder.join(format!("{n}.txt")), "").unwrap();
        }
        std::fs::write(folder.join("0 first.lnk"), "").unwrap();
        let grid = Listing::read(&folder, Spread::Grid, Order::Name).unwrap();
        assert_eq!((grid.names.len(), grid.paths.len()), (200, 200));
        assert_eq!(grid.left_out, "4 more");
        let fan = Listing::read(&folder, Spread::Fan, Order::Name).unwrap();
        assert_eq!((fan.names.len(), &*fan.left_out), (9, "195 more"));
        let first = fan.names.iter().position(|name| &**name == "0 first");
        assert!(first.is_some_and(|n| fan.paths[n].ends_with("0 first.lnk")));
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(Listing::read(&folder, Spread::Grid, Order::Name).is_err());
    }

    #[test]
    fn only_a_file_that_is_here_is_opened_for_a_preview() {
        let mut one = entry("film.mp4", false, 1);
        assert_eq!(Previewed::of(&one), Previewed::File);
        one.away = true;
        assert_eq!(Previewed::of(&one), Previewed::Kept);
        assert_eq!(Previewed::of(&entry("Zoo", true, 1)), Previewed::Nowhere);
        assert_eq!(
            Previewed::of(&entry("App.LNK", false, 1)),
            Previewed::Nowhere
        );
    }

    #[test]
    fn previews_are_on_until_they_are_switched_off() {
        let mut settings = Settings::new();
        assert_eq!(previews(&settings, true), (true, true));
        settings.insert("windows_previews".into(), Setting::Bool(false));
        settings.insert("folder_larger".into(), Setting::Bool(false));
        assert_eq!(previews(&settings, true), (false, true));
        assert_eq!(previews(&settings, false), (true, false));
    }

    #[test]
    fn a_larger_preview_is_beside_its_view_and_on_the_screen() {
        let picture = ImageRef::new(960, 540, vec![255; 960 * 540 * 4].into());
        let larger = Larger {
            entry: FolderEntry {
                picture: picture.map(Arc::new),
                ..FolderEntry::default()
            },
        };
        let rect = |left, top, right, bottom| PxRect {
            left,
            top,
            right,
            bottom,
        };
        let work = rect(0, 0, 1920, 1040);
        // Views of a dock below, left, above, one as wide as the screen, and
        // one with little room anywhere.
        for (view, y, scale, on_left) in [
            (rect(700, 500, 1200, 950), 600, 1.0, false),
            (rect(1200, 500, 1700, 950), 940, 1.5, true),
            (rect(90, 100, 600, 900), 110, 2.0, false),
        ] {
            let ((x, top), room) = beside(&larger, (view, work), y, scale).unwrap();
            let (w, h) = larger.size(room, scale).unwrap();
            let (w, h) = ((w * scale) as i32, (h * scale) as i32);
            assert!(x >= 0 && top >= 0 && x + w <= 1920 && top + h <= 1040);
            assert_eq!(x + w <= view.left, on_left);
            assert_eq!(x >= view.right, !on_left);
        }
        let ((_, top), room) = beside(&larger, (rect(10, 600, 1910, 950), work), 700, 1.0).unwrap();
        assert!(top + larger.size(room, 1.0).unwrap().1 as i32 <= 600);
        let ((_, top), _) = beside(&larger, (rect(10, 90, 1910, 500), work), 200, 1.0).unwrap();
        assert!(top >= 500);
        assert!(beside(&larger, (rect(100, 100, 1820, 940), work), 500, 1.0).is_none());
    }

    #[test]
    fn it_tells_once_the_pointer_rests_and_when_it_leaves() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let to = Rc::clone(&heard);
        let mut rests = Rests {
            told: Box::new(move |rests| to.borrow_mut().push(rests.map(|(n, _)| n))),
            on: None,
            shown: false,
        };
        rests.point(Some(FolderHit::Entry(3)));
        assert!(rests.wait((1, 2)).is_some_and(|left| left <= RESTS));
        assert!(heard.borrow().is_empty());
        rests.on = Some((3, Instant::now()));
        assert!(rests.wait((1, 2)).is_none());
        rests.point(Some(FolderHit::Entry(4)));
        assert!(rests.wait((1, 2)).is_some_and(|left| left <= RESTS_AGAIN));
        rests.point(Some(FolderHit::Explorer));
        assert!(rests.wait((1, 2)).is_none());
        assert_eq!(*heard.borrow(), [Some(3), None]);
    }

    #[test]
    fn a_dock_without_a_choice_shows_a_grid_by_name() {
        let mut settings = Settings::new();
        assert_eq!(chosen(&settings), (View::As(Spread::Grid), Order::Name));
        settings.insert("folder_view".into(), Setting::Text("fan".into()));
        settings.insert("folder_order".into(), Setting::Text("date".into()));
        assert_eq!(chosen(&settings), (View::As(Spread::Fan), Order::Date));
        assert_eq!(opening(&settings, false), Opening::Grow);
        settings.insert("windows_effect".into(), Setting::Text("deal".into()));
        assert_eq!(opening(&settings, true), Opening::Deal);
        assert_eq!(opening(&settings, false), Opening::Grow);
        settings.insert("folder_view".into(), Setting::Text("explorer".into()));
        assert_eq!(chosen(&settings).0, View::Explorer);
    }
}

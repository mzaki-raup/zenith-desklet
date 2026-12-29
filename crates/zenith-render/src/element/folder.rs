//! What is in a folder on a dock, or the windows of an app that has several
//! (docs/specs/dock.md §4.11, §4.12): a grid in a panel, a fan of icons that
//! rises from the item's own, or the cards of [`super::spread`].

use std::sync::Arc;

use tiny_skia::{
    FillRule, FilterQuality, Mask, Path, PathBuilder, Pixmap, PixmapPaint, PixmapRef, Stroke,
    Transform,
};
use zenith_core::value::ImageRef;

use super::dock::{Edge, paint_bubble};
use super::spread::{Opening, Pose, Spread};
use super::{Px, cut_to_fit, rounded_rect, solid};
use crate::text::{Face, Fonts};
use crate::theme::{Theme, Token};

/// A grid's cell, and the icon in it.
const CELL: (f32, f32) = (100.0, 92.0);
const ICON: f32 = 48.0;
/// The most cells of a grid that show at once.
const MOST: (usize, usize) = (5, 4);
/// The same of an app's windows, and the line their titles are in.
const WINDOW: (f32, f32) = (216.0, 156.0);
const MOST_WINDOWS: (usize, usize) = (4, 3);
const CAPTION: f32 = 26.0;
const APP: f32 = 16.0;
/// Room for the title's words and for the ones that say how many there are.
const FEWEST_ACROSS: usize = 3;
const PAD: f32 = 10.0;
const TITLE: f32 = 36.0;
const FOOT: f32 = 40.0;
/// Of a fan: from one entry to the next, the icons, and the room left of
/// them for the names.
const STEP: f32 = 54.0;
const FAN_ICON: f32 = 44.0;
const FAN_WINDOW: (f32, f32) = (150.0, 88.0);
const WINDOW_STEP: f32 = 98.0;
const NAMES: f32 = 260.0;
/// How far the entry `n` of a fan leans out: this times n squared.
const BOW: f32 = 0.75;
const AROUND: f32 = 8.0;
const TEXT: f32 = 12.0;
const TITLE_TEXT: f32 = 13.0;
/// The button at a grid's foot.
const BUTTON: f32 = 180.0;
const OPEN: &str = "Open in File Explorer";

/// One thing in a folder.
#[derive(Clone, Debug, Default)]
pub struct FolderEntry {
    pub name: Arc<str>,
    /// `None` until it was fetched.
    pub icon: Option<Arc<ImageRef>>,
    /// What a window shows or a file's preview, once it is known.
    pub picture: Option<Arc<ImageRef>>,
}

/// What a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderHit {
    Entry(usize),
    /// Open in File Explorer.
    Explorer,
}

#[derive(Clone, Debug, Default)]
pub struct FolderView {
    pub title: String,
    pub entries: Vec<FolderEntry>,
    /// How many are not shown, in words; empty if all are.
    pub left_out: String,
    pub spread: Spread,
    pub opening: Opening,
    /// The entries are windows of an app, not what is in a folder.
    pub windows: bool,
    /// The screen edge the dock is on.
    pub edge: Edge,
    /// What the pointer is on.
    pub over: Option<FolderHit>,
    /// The first row of a grid that shows.
    pub top: usize,
    /// The entry in front, where the wheel goes from one to the next; on its
    /// way there it is between two.
    pub front: f32,
}

impl FolderView {
    fn most(&self) -> (usize, usize) {
        if self.windows { MOST_WINDOWS } else { MOST }
    }

    pub(super) fn cell_size(&self) -> (f32, f32) {
        if self.windows { WINDOW } else { CELL }
    }

    /// What a grid has below its cells.
    fn foot(&self) -> f32 {
        if self.windows { PAD } else { FOOT }
    }

    /// Of a fan, an icon's or a picture's size.
    fn fan_picture(&self) -> (f32, f32) {
        if self.windows {
            FAN_WINDOW
        } else {
            (FAN_ICON, FAN_ICON)
        }
    }

    fn step(&self) -> f32 {
        if self.windows { WINDOW_STEP } else { STEP }
    }

    pub(super) fn is_over(&self, n: usize) -> bool {
        self.over == Some(FolderHit::Entry(n))
    }

    pub(super) fn across(&self) -> usize {
        let square = (self.entries.len() as f32).sqrt().ceil() as usize;
        if self.windows {
            return square.clamp(1, MOST_WINDOWS.0);
        }
        square.clamp(FEWEST_ACROSS, MOST.0)
    }

    /// All rows of a grid, and how many show at once.
    pub(super) fn rows(&self) -> (usize, usize) {
        let all = self.entries.len().div_ceil(self.across()).max(1);
        (all, all.min(self.most().1))
    }

    /// Its size in DIPs.
    pub fn size(&self) -> (f32, f32) {
        if self.spread.has_cards() {
            return self.cards_size();
        }
        if self.spread == Spread::Fan {
            let last = self.entries.len() as f32;
            let places = if self.windows { last } else { last + 1.0 };
            let width = AROUND + NAMES + self.fan_picture().0 + BOW * last * last + AROUND;
            return (width.ceil(), places * self.step() + 2.0 * AROUND);
        }
        let (w, h) = (self.across() as f32, self.rows().1 as f32);
        let cell = self.cell_size();
        (w * cell.0 + 2.0 * PAD, TITLE + h * cell.1 + self.foot())
    }

    /// How far from its left the item's icon is, in DIPs.
    pub fn stem(&self) -> f32 {
        if self.spread == Spread::Fan {
            AROUND + NAMES + self.fan_picture().0 / 2.0
        } else {
            self.size().0 / 2.0
        }
    }

    /// Where the icon of the place `n` of a fan is; the one after a folder's
    /// last entry is the way to File Explorer.
    fn fan_icon(&self, n: usize) -> Px {
        let (_, h) = self.size();
        let picture = self.fan_picture();
        let up = AROUND + (n as f32 + 0.5) * self.step();
        let middle = if self.edge == Edge::Top { up } else { h - up };
        Px {
            x: AROUND + NAMES + BOW * (n * n) as f32,
            y: middle - picture.1 / 2.0,
            w: picture.0,
            h: picture.1,
        }
    }

    /// Of a fan, an entry with its name.
    pub(super) fn fan_size(&self) -> (f32, f32) {
        (NAMES + self.fan_picture().0, self.step())
    }

    pub(super) fn fan_poses(&self) -> Vec<Option<Pose>> {
        let (w, _) = self.fan_size();
        let one = |n| {
            let icon = self.fan_icon(n);
            Some(Pose::new(icon.x + icon.w - w / 2.0, icon.y + icon.h / 2.0))
        };
        (0..self.entries.len()).map(one).collect()
    }

    pub(super) fn cell_poses(&self) -> Vec<Option<Pose>> {
        let one = |n| {
            let cell = self.cell(n)?;
            Some(Pose::new(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0))
        };
        (0..self.entries.len()).map(one).collect()
    }

    /// Where the entry `n` of a grid is, if it shows.
    fn cell(&self, n: usize) -> Option<Px> {
        let (across, (_, shown)) = (self.across(), self.rows());
        let row = (n / across).checked_sub(self.top).filter(|r| *r < shown)?;
        let (w, h) = self.cell_size();
        Some(Px {
            x: PAD + (n % across) as f32 * w,
            y: TITLE + row as f32 * h,
            w,
            h,
        })
    }

    /// The button at the foot of a grid.
    fn button(&self) -> Px {
        let (w, h) = self.size();
        Px {
            x: w - PAD - BUTTON,
            y: h - FOOT + 5.0,
            w: BUTTON,
            h: FOOT - 12.0,
        }
    }

    /// What is at `at`, in DIPs from its corner.
    pub fn hit(&self, at: (f32, f32)) -> Option<FolderHit> {
        let (x, y) = at;
        if self.spread.has_cards() {
            if !self.windows && self.pill().holds(x, y) {
                return Some(FolderHit::Explorer);
            }
            return self.card_at(at).map(FolderHit::Entry);
        }
        if self.spread == Spread::Grid {
            if !self.windows && self.button().holds(x, y) {
                return Some(FolderHit::Explorer);
            }
            let on = |n: &usize| self.cell(*n).is_some_and(|cell| cell.holds(x, y));
            return (0..self.entries.len()).find(on).map(FolderHit::Entry);
        }
        let last = self.entries.len();
        let on = |n: &usize| {
            let icon = self.fan_icon(*n);
            let from = icon.y - (self.step() - icon.h) / 2.0;
            let high = from..from + self.step();
            (icon.x - NAMES..icon.x + icon.w).contains(&x) && high.contains(&y)
        };
        let places = if self.windows { last } else { last + 1 };
        let n = (0..places).find(on)?;
        Some(if n == last {
            FolderHit::Explorer
        } else {
            FolderHit::Entry(n)
        })
    }

    /// Goes `rows` on in a grid or honeycomb, or back: whether it moved.
    pub fn scroll(&mut self, rows: i32) -> bool {
        let (all, shown) = self.rows();
        let rows = if matches!(self.spread, Spread::Grid | Spread::Honeycomb) {
            rows
        } else {
            0
        };
        let most = all - shown;
        let to = (self.top as i64 + i64::from(rows)).clamp(0, most as i64) as usize;
        std::mem::replace(&mut self.top, to) != to
    }

    pub(super) fn draw_grid(&self, on: &mut Paper<'_>) {
        self.draw_panel(on);
        for n in 0..self.entries.len() {
            if let Some(cell) = self.cell(n) {
                self.draw_cell(on, n, cell, self.is_over(n));
            }
        }
    }

    /// One cell of a grid.
    pub(super) fn draw_cell(&self, on: &mut Paper<'_>, n: usize, cell: Px, lit: bool) {
        let Some(entry) = self.entries.get(n) else {
            return;
        };
        if lit {
            on.plate(cell);
        }
        if self.windows {
            on.window(entry, cell);
            return;
        }
        let icon = Px {
            x: cell.x + (cell.w - ICON) / 2.0,
            y: cell.y + 8.0,
            w: ICON,
            h: ICON,
        };
        let view = Px {
            x: cell.x + 7.0,
            y: cell.y + 5.0,
            w: cell.w - 14.0,
            h: ICON + 6.0,
        };
        on.file(entry, icon, view, 1.0);
        let name = Px {
            x: cell.x + 5.0,
            y: icon.y + ICON + 4.0,
            w: cell.w - 10.0,
            h: cell.h - ICON - 16.0,
        };
        on.words(&entry.name, name, TEXT, Token::Text, Side::Middle, 1.0);
    }

    /// What a card has on it.
    pub(super) fn draw_inside(&self, on: &mut Paper<'_>, n: usize, card: Px) {
        let Some(entry) = self.entries.get(n) else {
            return;
        };
        if self.windows {
            on.window(entry, card);
            return;
        }
        let icon = Px {
            x: card.x + (card.w - ICON) / 2.0,
            y: card.y + (card.h - ICON - 22.0) / 2.0,
            w: ICON,
            h: ICON,
        };
        let view = Px {
            x: card.x + 7.0,
            y: icon.y - 3.0,
            w: card.w - 14.0,
            h: ICON + 4.0,
        };
        on.file(entry, icon, view, 1.0);
        let name = Px {
            x: card.x + 6.0,
            y: icon.y + ICON + 2.0,
            w: card.w - 12.0,
            h: 20.0,
        };
        on.words(&entry.name, name, TEXT, Token::Text, Side::Middle, 1.0);
    }

    /// As [`Self::draw_inside`], with the icon small in the corner too: that
    /// is what is seen of one under others.
    pub(super) fn draw_playing_card(&self, on: &mut Paper<'_>, n: usize, card: Px) {
        let Some(entry) = self.entries.get(n) else {
            return;
        };
        let small = Px {
            x: card.x + 7.0,
            y: card.y + 7.0,
            w: 20.0,
            h: 20.0,
        };
        on.icon(entry, small, 1.0);
        let icon = Px {
            x: card.x + (card.w - 60.0) / 2.0,
            y: card.y + 34.0,
            w: 60.0,
            h: 60.0,
        };
        let view = Px {
            x: card.x + 8.0,
            y: card.y + 31.0,
            w: card.w - 16.0,
            h: 72.0,
        };
        on.file(entry, icon, view, 1.0);
        let name = Px {
            x: card.x + 7.0,
            y: card.y + card.h - 34.0,
            w: card.w - 14.0,
            h: 22.0,
        };
        on.words(&entry.name, name, TEXT, Token::Text, Side::Middle, 1.0);
    }

    /// A cell of a honeycomb, which a window's picture or a file's preview
    /// fills.
    pub(super) fn draw_hexagon(&self, on: &mut Paper<'_>, n: usize, at: Px, lit: bool) {
        let Some(entry) = self.entries.get(n) else {
            return;
        };
        on.hexagon(at, entry.picture.as_deref(), lit);
        let inside = Px {
            x: at.x + 6.0,
            w: at.w - 12.0,
            ..at
        };
        if !self.windows && entry.picture.is_none() {
            self.draw_inside(on, n, inside);
            return;
        }
        if entry.picture.is_none() {
            let icon = Px {
                x: at.x + (at.w - 64.0) / 2.0,
                y: at.y + (at.h - 64.0) / 2.0 - 12.0,
                w: 64.0,
                h: 64.0,
            };
            on.icon(entry, icon, 1.0);
        }
        let band = Px {
            x: at.x + 12.0,
            y: at.y + at.h * 0.75 - CAPTION - 4.0,
            w: at.w - 24.0,
            h: CAPTION,
        };
        on.bubble(band, 6.0, Token::PanelLine);
        if self.windows {
            on.caption(entry, band);
            return;
        }
        // It is narrow: the name has all of it.
        let name = Px {
            x: band.x + 5.0,
            w: band.w - 10.0,
            ..band
        };
        on.words(&entry.name, name, TEXT, Token::Text, Side::Middle, 1.0);
    }

    /// The way to File Explorer beside cards, and how many are left out.
    pub(super) fn draw_pill(&self, on: &mut Paper<'_>) {
        let lit = self.over == Some(FolderHit::Explorer);
        let line = if lit { Token::Accent } else { Token::PanelLine };
        let ink = if lit { Token::Accent } else { Token::Text };
        let pill = self.pill();
        on.bubble(pill, 6.0, line);
        let more = format!("{OPEN} ({})", self.left_out);
        let words = if self.left_out.is_empty() {
            OPEN
        } else {
            &more
        };
        on.words(words, pill, TEXT, ink, Side::Middle, 1.0);
    }

    /// A grid without its cells.
    pub(super) fn draw_panel(&self, on: &mut Paper<'_>) {
        let (w, h) = self.size();
        let whole = Px {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        on.bubble(whole, 12.0, Token::PanelLine);
        let title = match self.over {
            Some(FolderHit::Entry(n)) => self.entries.get(n).map(|entry| &*entry.name),
            _ => None,
        };
        let bar = Px {
            x: PAD + 4.0,
            y: 2.0,
            w: w - 2.0 * PAD - 8.0,
            h: TITLE - 2.0,
        };
        let title = title.unwrap_or(&self.title);
        on.words(title, bar, TITLE_TEXT, Token::Text, Side::Middle, 1.0);
        if self.entries.is_empty() {
            let middle = Px {
                x: PAD,
                y: TITLE,
                w: w - 2.0 * PAD,
                h: CELL.1,
            };
            let empty = "This folder is empty";
            on.words(empty, middle, TEXT, Token::TextDim, Side::Middle, 1.0);
        }
        if !self.windows {
            let button = self.button();
            let lit = self.over == Some(FolderHit::Explorer);
            let line = if lit { Token::Accent } else { Token::PanelLine };
            on.bubble(button, 6.0, line);
            let ink = if lit { Token::Accent } else { Token::Text };
            on.words(OPEN, button, TEXT, ink, Side::Middle, 1.0);
            let left_out = Px {
                x: PAD + 4.0,
                w: button.x - PAD - 12.0,
                ..button
            };
            on.words(
                &self.left_out,
                left_out,
                TEXT,
                Token::TextDim,
                Side::Left,
                1.0,
            );
        }
        let (all, shown) = self.rows();
        if all > shown {
            // Where it is in all of it.
            let long = shown as f32 * self.cell_size().1 - 8.0;
            let part = long * shown as f32 / all as f32;
            let from = (long - part) * self.top as f32 / (all - shown) as f32;
            let bar = Px {
                x: w - 7.0,
                y: TITLE + 4.0 + from,
                w: 3.0,
                h: part,
            };
            on.fill(bar, 1.5, Token::TextDim, 0.7);
        }
    }

    pub(super) fn draw_fan(&self, on: &mut Paper<'_>, through: f32) {
        let last = self.entries.len();
        let stem = self.fan_icon(0);
        let places = if self.windows { last } else { last + 1 };
        for n in 0..places {
            let there = self.fan_icon(n);
            // Each comes out of the folder, the furthest last.
            let late = 0.35 * n as f32 / (last + 1) as f32;
            let t = ((through - late) / (1.0 - 0.35)).clamp(0.0, 1.0);
            let icon = Px {
                x: stem.x + (there.x - stem.x) * t,
                y: stem.y + (there.y - stem.y) * t,
                ..there
            };
            self.draw_fan_entry(on, n, icon, t);
        }
    }

    /// The entry `n` of a fan by itself, its card being `at`.
    pub(super) fn draw_fan_card(&self, on: &mut Paper<'_>, n: usize, at: Px) {
        let (w, h) = self.fan_picture();
        let icon = Px {
            x: at.x + at.w - w,
            y: at.y + (at.h - h) / 2.0,
            w,
            h,
        };
        self.draw_fan_entry(on, n, icon, 1.0);
    }

    /// The way to File Explorer at a fan's end.
    pub(super) fn draw_fan_end(&self, on: &mut Paper<'_>) {
        if !self.windows {
            let last = self.entries.len();
            self.draw_fan_entry(on, last, self.fan_icon(last), 1.0);
        }
    }

    /// The place `n` of a fan with its icon at `icon`; its name is there once
    /// it has come all of its way, `t` being 1.
    fn draw_fan_entry(&self, on: &mut Paper<'_>, n: usize, icon: Px, t: f32) {
        let entry = self.entries.get(n);
        let hit = entry.map_or(FolderHit::Explorer, |_| FolderHit::Entry(n));
        let lit = self.over == Some(hit);
        let more = format!("{OPEN} ({})", self.left_out);
        let name = match entry {
            Some(entry) => &*entry.name,
            None if self.left_out.is_empty() => OPEN,
            None => &more,
        };
        if let Some(entry) = entry {
            if lit {
                on.plate(icon);
            }
            if self.windows {
                if entry.picture.is_none() && t >= 1.0 {
                    on.bubble(icon, 6.0, Token::PanelLine);
                }
                on.view(entry, icon, t);
            } else {
                on.file(entry, icon, icon, t);
            }
        }
        if t < 1.0 {
            return;
        }
        // The one without an icon has its name where that would be.
        // It is ours, so it is not cut while there is room.
        let (right, most) = if entry.is_some() {
            (icon.x - 6.0, NAMES - 26.0)
        } else {
            (icon.x + icon.w, icon.x + icon.w - 18.0)
        };
        let wide = on.width(name, TEXT).min(most) + 18.0;
        let label = Px {
            x: right - wide,
            y: icon.y + (icon.h - 26.0) / 2.0,
            w: wide,
            h: 26.0,
        };
        let (line, ink) = if lit {
            (Token::Accent, Token::Accent)
        } else {
            (Token::PanelLine, Token::Text)
        };
        on.bubble(label, 6.0, line);
        let inside = Px {
            x: label.x + 8.0,
            w: label.w - 16.0,
            ..label
        };
        on.words(name, inside, TEXT, ink, Side::Middle, 1.0);
    }
}

/// Where words are in their place.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Middle,
}

/// What it is drawn on and with; every place is in DIPs.
pub(super) struct Paper<'a> {
    pub face: &'a Face,
    pub fonts: &'a mut Fonts,
    pub theme: &'a Theme,
    pub scale: f32,
    pub pixmap: &'a mut Pixmap,
}

impl Paper<'_> {
    /// The same with another picture to draw on.
    pub(super) fn onto<'a>(&'a mut self, pixmap: &'a mut Pixmap) -> Paper<'a> {
        Paper {
            face: self.face,
            fonts: self.fonts,
            theme: self.theme,
            scale: self.scale,
            pixmap,
        }
    }

    /// A window in its cell or card: what it shows, and its title below.
    fn window(&mut self, entry: &FolderEntry, cell: Px) {
        let view = Px {
            x: cell.x + 8.0,
            y: cell.y + 8.0,
            w: cell.w - 16.0,
            h: cell.h - CAPTION - 14.0,
        };
        self.view(entry, view, 1.0);
        let below = Px {
            x: cell.x + 6.0,
            y: cell.y + cell.h - CAPTION - 3.0,
            w: cell.w - 12.0,
            h: CAPTION,
        };
        self.caption(entry, below);
    }

    /// What a window shows, as large as it goes into `at`, or its app's icon.
    fn view(&mut self, entry: &FolderEntry, at: Px, shown: f32) {
        let Some(picture) = &entry.picture else {
            self.fill(at, 6.0, Token::TextDim, 0.12 * shown);
            let side = (at.h * 0.6).min(ICON);
            let icon = Px {
                x: at.x + (at.w - side) / 2.0,
                y: at.y + (at.h - side) / 2.0,
                w: side,
                h: side,
            };
            return self.icon(entry, icon, shown);
        };
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let size = (at.w / w).min(at.h / h);
        let at = Px {
            x: at.x + (at.w - w * size) / 2.0,
            y: at.y + (at.h - h * size) / 2.0,
            w: w * size,
            h: h * size,
        };
        self.picture(picture, at, shown, None);
    }

    /// A file's preview, as large as it goes into `view`, or its icon.
    fn file(&mut self, entry: &FolderEntry, icon: Px, view: Px, shown: f32) {
        if entry.picture.is_some() {
            self.view(entry, view, shown);
        } else {
            self.icon(entry, icon, shown);
        }
    }

    /// An entry's icon, if it is known, and its name in one line.
    pub(super) fn caption(&mut self, entry: &FolderEntry, at: Px) {
        if entry.icon.is_none() {
            return self.words(&entry.name, at, TEXT, Token::Text, Side::Middle, 1.0);
        }
        let room = at.w - APP - 18.0;
        let wide = self.width(&entry.name, TEXT).min(room);
        let left = at.x + (at.w - wide - APP - 6.0) / 2.0;
        let icon = Px {
            x: left,
            y: at.y + (at.h - APP) / 2.0,
            w: APP,
            h: APP,
        };
        self.icon(entry, icon, 1.0);
        let words = Px {
            x: left + APP + 6.0,
            w: wide + 1.0,
            ..at
        };
        self.words(&entry.name, words, TEXT, Token::Text, Side::Left, 1.0);
    }

    /// A cell of a honeycomb, filled by `picture` if there is one.
    fn hexagon(&mut self, at: Px, picture: Option<&ImageRef>, lit: bool) {
        let place = self.px(at);
        let edge = self.scale.max(1.0) * if lit { 2.0 } else { 1.0 };
        // A narrow gap to the ones around it.
        let inset = 2.0 * self.scale + edge / 2.0;
        let (w, h) = (place.w / 2.0 - inset, place.h / 2.0 - inset);
        let (x, y) = (place.x + place.w / 2.0, place.y + place.h / 2.0);
        let mut path = PathBuilder::new();
        path.move_to(x, y - h);
        path.line_to(x + w, y - h / 2.0);
        path.line_to(x + w, y + h / 2.0);
        path.line_to(x, y + h);
        path.line_to(x - w, y + h / 2.0);
        path.line_to(x - w, y - h / 2.0);
        path.close();
        let Some(path) = path.finish() else {
            return;
        };
        let none = Transform::identity();
        let mut fill = self.theme.color(Token::Bg);
        fill.set_alpha(0.94);
        let rule = FillRule::Winding;
        self.pixmap.fill_path(&path, &solid(fill), rule, none, None);
        let mask = Mask::new(self.pixmap.width(), self.pixmap.height());
        if let (Some(picture), Some(mut mask)) = (picture, mask) {
            mask.fill_path(&path, rule, true, none);
            let (pw, ph) = (picture.width() as f32, picture.height() as f32);
            let size = (at.w / pw).max(at.h / ph);
            let all = Px {
                x: at.x + (at.w - pw * size) / 2.0,
                y: at.y + (at.h - ph * size) / 2.0,
                w: pw * size,
                h: ph * size,
            };
            self.picture(picture, all, 1.0, Some(&mask));
        }
        if lit {
            let mut color = self.theme.color(Token::Accent);
            color.apply_opacity(0.18);
            self.pixmap
                .fill_path(&path, &solid(color), rule, none, None);
        }
        let line = if lit { Token::Accent } else { Token::PanelLine };
        let stroke = Stroke {
            width: edge,
            ..Stroke::default()
        };
        let line = solid(self.theme.color(line));
        self.pixmap.stroke_path(&path, &line, &stroke, none, None);
    }

    /// A thin line through `points`.
    pub(super) fn line(&mut self, points: &[(f32, f32)], line: Token) {
        let mut path = PathBuilder::new();
        for (n, (x, y)) in points.iter().enumerate() {
            let (x, y) = (x * self.scale, y * self.scale);
            if n == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        self.stroke(path.finish(), line);
    }

    /// A thin circle around `middle`.
    pub(super) fn circle(&mut self, middle: (f32, f32), round: f32, line: Token) {
        let at = (middle.0 * self.scale, middle.1 * self.scale);
        self.stroke(
            PathBuilder::from_circle(at.0, at.1, round * self.scale),
            line,
        );
    }

    fn stroke(&mut self, path: Option<Path>, line: Token) {
        let Some(path) = path else {
            return;
        };
        let stroke = Stroke {
            width: self.scale.max(1.0),
            ..Stroke::default()
        };
        let line = solid(self.theme.color(line));
        let none = Transform::identity();
        self.pixmap.stroke_path(&path, &line, &stroke, none, None);
    }

    fn px(&self, at: Px) -> Px {
        Px {
            x: (at.x * self.scale).round(),
            y: (at.y * self.scale).round(),
            w: (at.w * self.scale).round(),
            h: (at.h * self.scale).round(),
        }
    }

    pub(super) fn bubble(&mut self, at: Px, round: f32, line: Token) {
        let (at, round) = (self.px(at), round * self.scale);
        paint_bubble(at, round, line, self.theme, self.scale, self.pixmap);
    }

    fn fill(&mut self, at: Px, round: f32, token: Token, shown: f32) {
        let at = self.px(at);
        let mut color = self.theme.color(token);
        color.apply_opacity(shown);
        if let Some(path) = rounded_rect(at.x, at.y, at.w, at.h, round * self.scale) {
            let none = Transform::identity();
            let rule = FillRule::Winding;
            self.pixmap
                .fill_path(&path, &solid(color), rule, none, None);
        }
    }

    /// What the pointer is on.
    pub(super) fn plate(&mut self, at: Px) {
        self.fill(at, 8.0, Token::Accent, 0.18);
    }

    /// The entry's icon, or a plain plate until it is there.
    fn icon(&mut self, entry: &FolderEntry, at: Px, shown: f32) {
        let Some(icon) = &entry.icon else {
            let inset = at.w * 0.16;
            let page = Px {
                x: at.x + inset,
                y: at.y + inset,
                w: at.w - 2.0 * inset,
                h: at.h - 2.0 * inset,
            };
            self.fill(page, 6.0, Token::TextDim, 0.35 * shown);
            return;
        };
        let icon = Arc::clone(icon);
        self.picture(&icon, at, shown, None);
    }

    pub(super) fn picture(
        &mut self,
        picture: &ImageRef,
        at: Px,
        shown: f32,
        within: Option<&Mask>,
    ) {
        let at = self.px(at);
        let (w, h) = (picture.width(), picture.height());
        let Some(picture) = PixmapRef::from_bytes(picture.rgba(), w, h) else {
            return;
        };
        let size = (at.w / w as f32).min(at.h / h as f32);
        let paint = PixmapPaint {
            opacity: shown,
            quality: FilterQuality::Bicubic,
            ..PixmapPaint::default()
        };
        let place = Transform::from_scale(size, size).post_translate(at.x, at.y);
        self.pixmap
            .draw_pixmap(0, 0, picture, &paint, place, within);
    }

    /// How wide `words` are, in DIPs.
    fn width(&mut self, words: &str, size: f32) -> f32 {
        let mut line = self.fonts.line(self.face, words, size * self.scale, false);
        self.fonts.measure(&mut line).0 / self.scale
    }

    fn words(&mut self, words: &str, at: Px, size: f32, ink: Token, side: Side, shown: f32) {
        if words.is_empty() {
            return;
        }
        let at = self.px(at);
        let mut line = self.fonts.line(self.face, words, size * self.scale, false);
        let (mut w, h) = self.fonts.measure(&mut line);
        if w > at.w + 1.0 {
            w = cut_to_fit(self.fonts, &mut line, words, at.w);
        }
        let x = match side {
            Side::Left => at.x,
            Side::Middle => at.x + (at.w - w) / 2.0,
        };
        let mut color = self.theme.color(ink);
        color.apply_opacity(shown);
        let clip = (
            at.x as i32 - 1,
            at.y as i32,
            (at.x + at.w).ceil() as i32 + 1,
            (at.y + at.h).ceil() as i32,
        );
        let (x, y) = (x.round() as i32, (at.y + (at.h - h) / 2.0).round() as i32);
        self.fonts
            .draw_within(&mut line, self.pixmap, x, y, &color.into(), clip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(entries: usize, spread: Spread) -> FolderView {
        FolderView {
            entries: vec![FolderEntry::default(); entries],
            spread,
            ..FolderView::default()
        }
    }

    const FAN: usize = 9;

    #[test]
    fn every_entry_of_a_grid_can_be_reached_and_none_twice() {
        for count in [0, 1, 3, 4, 20, 21, 200] {
            let mut view = folder(count, Spread::Grid);
            let mut seen = Vec::new();
            loop {
                for n in 0..count {
                    if let Some(cell) = view.cell(n) {
                        let middle = (cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
                        assert_eq!(view.hit(middle), Some(FolderHit::Entry(n)));
                        seen.push(n);
                    }
                }
                if !view.scroll(MOST.1 as i32) {
                    break;
                }
            }
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), count);
            assert!(!view.scroll(1), "past the end");
            let (w, h) = view.size();
            assert!(w <= 520.0 && h <= 444.0, "{w} by {h}");
            let button = view.button();
            let on = (button.x + 1.0, button.y + 1.0);
            assert_eq!(view.hit(on), Some(FolderHit::Explorer));
        }
    }

    #[test]
    fn a_fan_starts_at_the_folder_and_ends_with_file_explorer() {
        for edge in [Edge::Bottom, Edge::Top] {
            let mut view = folder(FAN, Spread::Fan);
            view.edge = edge;
            let (w, h) = view.size();
            for n in 0..=view.entries.len() {
                let icon = view.fan_icon(n);
                assert!(icon.x >= 0.0 && icon.x + icon.w <= w, "{n}");
                assert!(icon.y >= 0.0 && icon.y + icon.h <= h, "{n}");
                let middle = (icon.x + icon.w / 2.0, icon.y + icon.h / 2.0);
                let on = if n < FAN {
                    FolderHit::Entry(n)
                } else {
                    FolderHit::Explorer
                };
                assert_eq!(view.hit(middle), Some(on));
            }
            let first = view.fan_icon(0);
            assert_eq!(first.x + first.w / 2.0, view.stem());
            let from_edge = if edge == Edge::Top {
                first.y
            } else {
                h - first.y
            };
            assert!(from_edge < STEP + AROUND, "the first is next to the dock");
        }
    }
}

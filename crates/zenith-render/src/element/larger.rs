//! The larger picture of what the pointer rests on in a view of a dock
//! (docs/specs/dock.md §4.13): a file's preview or a window, over its name.

use tiny_skia::Pixmap;

use super::Px;
use super::folder::{FolderEntry, Paper};
use crate::text::{Face, Fonts};
use crate::theme::{Theme, Token};

/// The most and the least room the picture has, in DIPs.
pub const LARGEST: (f32, f32) = (480.0, 360.0);
const LEAST: (f32, f32) = (160.0, 120.0);
const PAD: f32 = 8.0;
const NAME: f32 = 28.0;
/// A small picture is made no more than this much larger.
const GROWS: f32 = 2.0;

pub struct Larger {
    pub entry: FolderEntry,
}

impl Larger {
    /// Its size in DIPs in this much room, `scale` pixels to one; `None`
    /// where there is too little, or nothing to show.
    pub fn size(&self, room: (f32, f32), scale: f32) -> Option<(f32, f32)> {
        let (w, h) = self.seen(room, scale)?;
        Some((w.max(LEAST.0) + 2.0 * PAD, h + PAD + NAME))
    }

    /// The picture's size.
    fn seen(&self, room: (f32, f32), scale: f32) -> Option<(f32, f32)> {
        let picture = self.entry.picture.as_ref()?;
        let most = (
            (room.0 - 2.0 * PAD).min(LARGEST.0),
            (room.1 - PAD - NAME).min(LARGEST.1),
        );
        if most.0 < LEAST.0 || most.1 < LEAST.1 {
            return None;
        }
        let (w, h) = (
            picture.width() as f32 / scale,
            picture.height() as f32 / scale,
        );
        let by = (most.0 / w).min(most.1 / h).min(GROWS);
        Some((w * by, h * by))
    }

    /// Draws it for as much room as [`Self::size`] was given.
    pub fn draw(
        &self,
        face: &Face,
        fonts: &mut Fonts,
        theme: &Theme,
        scale: f32,
        room: (f32, f32),
    ) -> Option<Pixmap> {
        let (w, h) = self.size(room, scale)?;
        let seen = self.seen(room, scale)?;
        let mut pixmap = Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32)?;
        let mut on = Paper {
            face,
            fonts,
            theme,
            scale,
            pixmap: &mut pixmap,
        };
        let whole = Px {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        on.bubble(whole, 10.0, Token::PanelLine);
        let at = Px {
            x: (w - seen.0) / 2.0,
            y: PAD,
            w: seen.0,
            h: seen.1,
        };
        if let Some(picture) = &self.entry.picture {
            on.picture(picture, at, 1.0, None);
        }
        let name = Px {
            x: PAD,
            y: h - NAME,
            w: w - 2.0 * PAD,
            h: NAME,
        };
        on.caption(&self.entry, name);
        Some(pixmap)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use zenith_core::value::ImageRef;

    use super::*;

    fn of(w: u32, h: u32) -> Larger {
        let pixels = vec![255; (w * h * 4) as usize];
        Larger {
            entry: FolderEntry {
                picture: ImageRef::new(w, h, pixels.into()).map(Arc::new),
                ..FolderEntry::default()
            },
        }
    }

    #[test]
    fn it_keeps_its_shape_and_stays_in_its_room() {
        let wide = of(1000, 500);
        assert_eq!(wide.seen((900.0, 900.0), 1.0), Some((480.0, 240.0)));
        assert_eq!(wide.seen((216.0, 900.0), 1.0), Some((200.0, 100.0)));
        assert_eq!(
            of(500, 1000).seen((900.0, 900.0), 1.0),
            Some((180.0, 360.0))
        );
        for room in [(900.0, 900.0), (200.0, 170.0), (300.0, 200.0)] {
            let (w, h) = wide.size(room, 1.5).unwrap();
            assert!(w <= room.0 && h <= room.1, "{room:?}");
        }
        // A small one stays small, and there is still room for its name.
        assert_eq!(of(32, 32).seen((900.0, 900.0), 1.0), Some((64.0, 64.0)));
        assert_eq!(of(32, 32).size((900.0, 900.0), 1.0), Some((176.0, 100.0)));
    }

    #[test]
    fn there_is_none_without_room_or_picture() {
        assert_eq!(of(1000, 500).size((150.0, 900.0), 1.0), None);
        assert_eq!(of(1000, 500).size((900.0, 100.0), 1.0), None);
        let entry = FolderEntry::default();
        assert_eq!(Larger { entry }.size((900.0, 900.0), 1.0), None);
    }
}

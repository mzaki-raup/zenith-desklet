//! The entrance's preview on the Appearance and Desktop pages
//! (docs/specs/settings-app.md §4.4): a widget type's picture that comes in,
//! stays a moment and goes again, drawn by the function the desktop's
//! widgets are drawn by (`zenith_render::entrance`).

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2};
use zenith_core::config::Rgb;
use zenith_core::entrance::{Easing, Entrance};
use zenith_render::entrance::{Step, draw};

use crate::form::{self, icon};

/// How high the preview is.
const HEIGHT: f32 = 130.0;
/// How long the widget is there between coming and going, and gone before
/// the preview shows it again.
const HOLD: Duration = Duration::from_millis(800);
const GONE: Duration = Duration::from_millis(400);

/// A widget's whole picture, premultiplied RGBA.
pub(crate) struct Still {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What is chosen, for the widget type with this id.
#[derive(Clone, PartialEq)]
pub(crate) struct Choice {
    pub type_id: String,
    pub entrance: Entrance,
    pub easing: Easing,
}

/// Where a run of the preview is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Moment {
    /// On its way: how much of the time has gone, 1 to 0 when it leaves.
    Moving(f32),
    /// Whole, for this much longer.
    There(Duration),
    /// Not there, for this much longer.
    Away(Duration),
    Over,
}

fn moment(gone: Duration, length: Duration) -> Moment {
    let leaves = length + HOLD;
    let away = leaves + length;
    let share = |of: Duration| of.as_secs_f32() / length.as_secs_f32();
    if gone < length {
        Moment::Moving(share(gone))
    } else if gone < leaves {
        Moment::There(leaves - gone)
    } else if gone < away {
        Moment::Moving(1.0 - share(gone - leaves))
    } else if gone < away + GONE {
        Moment::Away(away + GONE - gone)
    } else {
        Moment::Over
    }
}

#[derive(Default)]
pub(crate) struct EntrancePreview {
    /// What was chosen the last time it was drawn: another choice plays.
    chosen: Option<Choice>,
    /// When the run began, on egui's clock, and the entrance it plays:
    /// Random's own pick.
    run: Option<(f64, Entrance)>,
    seed: u32,
    texture: Option<TextureHandle>,
    /// The picture the texture holds whole.
    whole: Option<Arc<Still>>,
    frame: Vec<u8>,
}

impl EntrancePreview {
    /// Takes in what is chosen. A run goes on only for the choice it plays;
    /// another entrance or easing for the same widget starts one.
    fn follow(&mut self, choice: Choice, now: f64) {
        if self.chosen.as_ref() == Some(&choice) {
            return;
        }
        let same_widget = self
            .chosen
            .as_ref()
            .is_some_and(|c| c.type_id == choice.type_id);
        let entrance = choice.entrance;
        self.chosen = Some(choice);
        self.run = None;
        if same_widget {
            self.play(entrance, now);
        }
    }

    fn play(&mut self, entrance: Entrance, now: f64) {
        // Any odd step: Random's next is another one than its last.
        self.seed = self.seed.wrapping_add(7);
        self.run = Some((now, entrance.picked(self.seed)));
    }

    /// The preview, `width` wide, and Play under it. `still` is `None` until
    /// Zenith has drawn the picture.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        still: Option<&Arc<Still>>,
        choice: Choice,
        accent: Rgb,
    ) {
        let now = ui.input(|i| i.time);
        let (entrance, easing) = (choice.entrance, choice.easing);
        self.follow(choice, now);
        let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        let visuals = ui.visuals().clone();
        ui.painter()
            .rect_filled(rect, 4.0, visuals.extreme_bg_color);
        match still {
            Some(still) => self.picture(ui, rect.shrink(8.0), still, easing, accent, now),
            None => {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drawing…",
                    egui::TextStyle::Body.resolve(ui.style()),
                    visuals.weak_text_color(),
                );
            }
        }
        let play = form::button_of(ui, icon::RESUME, "Play");
        if ui
            .add_enabled(still.is_some() && entrance != Entrance::None, play)
            .on_hover_text("See it come in and go again, here only")
            .clicked()
        {
            self.play(entrance, now);
            ui.ctx().request_repaint();
        }
    }

    fn picture(
        &mut self,
        ui: &egui::Ui,
        room: Rect,
        still: &Arc<Still>,
        easing: Easing,
        accent: Rgb,
        now: f64,
    ) {
        let at = self.run.map_or(Moment::Over, |(began, _)| {
            let gone = Duration::try_from_secs_f64(now - began).unwrap_or_default();
            moment(gone, easing.length())
        });
        // The window is drawn again only while something moves.
        match at {
            Moment::Moving(_) => ui.ctx().request_repaint(),
            Moment::There(left) | Moment::Away(left) => ui.ctx().request_repaint_after(left),
            Moment::Over => self.run = None,
        }
        if ui.is_rect_visible(room) {
            match (at, self.run) {
                (Moment::Away(_), _) => return,
                (Moment::Moving(time), Some((_, entrance))) => {
                    let step = Step {
                        open: easing.at(time),
                        time,
                        seed: self.seed,
                        scale: ui.ctx().pixels_per_point(),
                        accent: tiny_skia::Color::from_rgba8(accent.0, accent.1, accent.2, 255),
                    };
                    let size = (still.width, still.height);
                    draw(entrance, &step, &still.rgba, size, &mut self.frame);
                    self.whole = None;
                    let frame = std::mem::take(&mut self.frame);
                    self.upload(ui.ctx(), still, &frame);
                    self.frame = frame;
                }
                _ if !self.whole.as_ref().is_some_and(|w| Arc::ptr_eq(w, still)) => {
                    self.upload(ui.ctx(), still, &still.rgba);
                    self.whole = Some(still.clone());
                }
                _ => {}
            }
            if let Some(texture) = &self.texture {
                let size = texture.resolution_vec2();
                let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
                let at = Rect::from_center_size(room.center(), size * scale);
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(texture.id(), at, uv, Color32::WHITE);
            }
        }
    }

    fn upload(&mut self, ctx: &egui::Context, still: &Still, rgba: &[u8]) {
        let size = [still.width as usize, still.height as usize];
        let image = egui::ColorImage::from_rgba_premultiplied(size, rgba);
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => {
                self.texture =
                    Some(ctx.load_texture("entrance preview", image, TextureOptions::LINEAR));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(type_id: &str, entrance: Entrance) -> Choice {
        Choice {
            type_id: type_id.into(),
            entrance,
            easing: Easing::Steady,
        }
    }

    #[test]
    fn a_run_comes_in_stays_goes_and_ends() {
        let ms = Duration::from_millis;
        let at = |gone| moment(ms(gone), ms(700));
        assert_eq!(at(0), Moment::Moving(0.0));
        assert_eq!(at(350), Moment::Moving(0.5));
        assert_eq!(at(700), Moment::There(HOLD));
        assert_eq!(at(1500), Moment::Moving(1.0));
        assert_eq!(at(1850), Moment::Moving(0.5));
        assert_eq!(at(2200), Moment::Away(GONE));
        assert_eq!(at(2600), Moment::Over);
    }

    #[test]
    fn another_choice_plays_and_another_widget_does_not() {
        let mut preview = EntrancePreview::default();
        // Opening the page plays nothing.
        preview.follow(choice("a", Entrance::Grow), 1.0);
        assert_eq!(preview.run, None);
        preview.follow(choice("a", Entrance::Iris), 2.0);
        assert_eq!(preview.run, Some((2.0, Entrance::Iris)));
        // The same choice in the next frame leaves the run alone.
        preview.follow(choice("a", Entrance::Iris), 2.5);
        assert_eq!(preview.run, Some((2.0, Entrance::Iris)));
        preview.follow(choice("b", Entrance::Grow), 3.0);
        assert_eq!(preview.run, None);
    }

    #[test]
    fn random_plays_another_each_time() {
        let mut preview = EntrancePreview::default();
        let mut last = None;
        for n in 0..40 {
            preview.play(Entrance::Random, f64::from(n));
            let (_, now) = preview.run.unwrap();
            assert!(now != Entrance::Random && now != Entrance::None);
            assert_ne!(Some(now), last);
            last = Some(now);
        }
    }
}

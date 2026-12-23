//! What every settings page is built from, so they look alike: a section
//! is a titled card.

use eframe::egui::{self, Margin, RichText};

/// The widest a card grows: past this a row's control is too far from its
/// name to read as one line.
const CARD_MAX_WIDTH: f32 = 920.0;
/// The air under a card, before the next one.
const CARD_GAP: f32 = 10.0;

/// A section of a page: a frame with its title, a rule and its controls.
pub(crate) fn card<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let inner = frame(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(CARD_MAX_WIDTH));
            ui.label(RichText::new(title).strong());
            ui.add_space(2.0);
            ui.separator();
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            add_contents(ui)
        })
        .inner;
    ui.add_space(CARD_GAP);
    inner
}

/// A card's frame without a title, for a list or a view.
pub(crate) fn frame(ui: &egui::Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 10))
}

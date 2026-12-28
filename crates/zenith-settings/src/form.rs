//! What every settings page is built from, so they look alike
//! (docs/specs/settings-app.md §3.1): the gaps, one height for every
//! input, cards, the two-column form grid, buttons and tables. The numbers
//! are HyperStack's, so the owner's apps read as one family.

use eframe::egui::{self, Color32, Margin, RichText, Sense, Vec2, pos2, vec2};

/// The air between the parts of a page: an action row and what is under
/// it, a table and its status line.
pub(crate) const PANE_GAP: f32 = 8.0;
/// The vertical space between two rows of a form.
pub(crate) const ROW_GAP: f32 = 10.0;
/// The gap between options sharing a row (checkboxes, radio buttons), so
/// each reads as its own choice.
pub(crate) const OPTION_GAP: f32 = 18.0;
/// The gap between buttons side by side.
pub(crate) const BUTTON_GAP: f32 = 8.0;
/// How far a sub-setting's label sits in from its parent's.
pub(crate) const SUB_INDENT: f32 = 18.0;
/// How tall every input is: a text field, a dropdown, a button, a slider
/// and the row of a checkbox.
pub(crate) const FIELD_HEIGHT: f32 = 32.0;
/// The label column of a page's form grids, and the gap after it.
pub(crate) const LABEL_WIDTH: f32 = 170.0;
pub(crate) const LABEL_GAP: f32 = 18.0;
/// A text field's inner padding.
const FIELD_MARGIN: Margin = Margin {
    left: 10,
    right: 10,
    top: 7,
    bottom: 7,
};
const BUTTON_PADDING: Vec2 = vec2(12.0, 4.0);
/// A hint's text size.
const HINT_TEXT: f32 = 12.5;
/// How much larger than its label a button's glyph is drawn: the mono
/// font's glyphs are small beside text.
const ICON_GROWTH: f32 = 3.0;

/// The widest a card grows: past this a row's control is too far from its
/// name to read as one line.
const CARD_MAX_WIDTH: f32 = 920.0;
/// The air under a card, before the next one.
const CARD_GAP: f32 = 12.0;
const CARD_RADIUS: u8 = 8;
/// How tall the band with a card's title is.
const BAND_HEIGHT: f32 = 34.0;

/// A table's header row, its text, and how far a title and its cells sit
/// in from the column's left edge.
const HEADER_HEIGHT: f32 = 34.0;
const HEADER_TEXT: f32 = 14.5;
const HEADER_INDENT: f32 = 8.0;

/// Nerd Font glyphs for buttons; the window's fonts end in JetBrains Mono
/// NF, which has them.
pub(crate) mod icon {
    pub const FOLDER: &str = "\u{f07c}";
    pub const REFRESH: &str = "\u{f021}";
    pub const REPORT: &str = "\u{f15c}";
    pub const PAUSE: &str = "\u{f04c}";
    pub const RESUME: &str = "\u{f04b}";
    pub const EXPORT: &str = "\u{f1c6}";
    pub const PICTURE: &str = "\u{f03e}";
    pub const IDENTIFY: &str = "\u{f05b}";
    pub const EDIT: &str = "\u{f040}";
    pub const DUPLICATE: &str = "\u{f0c5}";
    pub const REMOVE: &str = "\u{f1f8}";
    pub const ADD: &str = "\u{f067}";
    pub const UP: &str = "\u{f062}";
    pub const DOWN: &str = "\u{f063}";
    pub const SHOW: &str = "\u{f06e}";
    pub const PERMISSIONS: &str = "\u{f132}";
    pub const YES: &str = "\u{f00c}";
    pub const NO: &str = "\u{f00d}";
}

/// The window's spacing, for both themes: every input one height, one
/// button padding, and nothing that grows under the pointer.
pub(crate) fn style(style: &mut egui::Style) {
    style.spacing.interact_size.y = FIELD_HEIGHT;
    style.spacing.button_padding = BUTTON_PADDING;
    style.spacing.item_spacing.x = BUTTON_GAP;
    style.spacing.slider_width = 200.0;
    // Room for the scroll bar beside a page, so it never lies over a
    // card's edge.
    style.spacing.scroll.floating_allocated_width = 12.0;
    let widgets = &mut style.visuals.widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.expansion = 0.0;
    }
}

/// A page's title.
pub(crate) fn page_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(22.0).strong());
    ui.add_space(ROW_GAP);
}

/// A section of a page: a [`section`] no wider than reads as one line,
/// with air under it.
pub(crate) fn card<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let inner = ui
        .scope(|ui| {
            ui.set_max_width(ui.available_width().min(CARD_MAX_WIDTH));
            titled(ui, title, Margin::symmetric(18, 14), add_contents)
        })
        .inner;
    ui.add_space(CARD_GAP);
    inner
}

/// A section of a pane, a dialog or a page as wide as the window: a shaded
/// card with its title on a band, and its rows [`ROW_GAP`] apart.
pub(crate) fn section<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    titled(ui, title, Margin::same(12), add_contents)
}

fn titled<R>(
    ui: &mut egui::Ui,
    title: &str,
    padding: Margin,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let visuals = ui.visuals().clone();
    let accent = visuals.hyperlink_color;
    let frame = frame(ui).inner_margin(0.0);
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let size = vec2(ui.available_width(), BAND_HEIGHT);
            let (band, response) = ui.allocate_exact_size(size, Sense::hover());
            let top = egui::CornerRadius {
                nw: CARD_RADIUS,
                ne: CARD_RADIUS,
                sw: 0,
                se: 0,
            };
            let painter = ui.painter();
            painter.rect_filled(band, top, crate::look::title_band(&visuals));
            let line = visuals.widgets.noninteractive.bg_stroke;
            painter.hline(band.x_range(), band.bottom(), line);
            let left = band.left() + f32::from(padding.left);
            let mark = egui::Rect::from_center_size(
                pos2(left + 1.5, band.center().y),
                vec2(3.0, BAND_HEIGHT * 0.45),
            );
            painter.rect_filled(mark, 1.5, accent);
            painter.text(
                pos2(left + 12.0, band.center().y),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(HEADER_TEXT),
                visuals.strong_text_color(),
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
            egui::Frame::new()
                .inner_margin(padding)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = ROW_GAP;
                    add_contents(ui)
                })
                .inner
        })
        .inner
}

/// A card's frame without a title, for a list or a view.
pub(crate) fn frame(ui: &egui::Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(CARD_RADIUS)
        .inner_margin(Margin::symmetric(18, 14))
}

/// A form of two columns: each label left-aligned in the first, `labels`
/// wide or as wide as the longest, every control starting at one x in the
/// second. A row ends with `ui.end_row()`.
pub(crate) fn field_grid<R>(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    labels: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([LABEL_GAP, ROW_GAP])
        .min_col_width(labels)
        // A hint's row is as high as its text; a control's is a field high
        // by itself.
        .min_row_height(0.0)
        .show(ui, add_contents)
        .inner
}

/// A row's label in a [`field_grid`], on its control's middle line.
pub(crate) fn label(ui: &mut egui::Ui, text: &str) {
    grid_label(ui, text, 0.0);
}

/// The label of a setting that only applies when the one above it is on:
/// [`label`], a step in.
pub(crate) fn sub_label(ui: &mut egui::Ui, text: &str) {
    grid_label(ui, text, SUB_INDENT);
}

fn grid_label(ui: &mut egui::Ui, text: &str, indent: f32) {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let size = vec2(indent + galley.size().x, FIELD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(
        rect.left() + indent,
        rect.center().y - galley.size().y / 2.0,
    );
    let colour = ui.visuals().text_color();
    ui.painter().galley(at, galley, colour);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// A row outside a grid for a control taller than a field (the colour
/// wheel): its label, `indent` in, level with the control's top, and the
/// control at the grid's control column.
pub(crate) fn tall_row<R>(
    ui: &mut egui::Ui,
    text: &str,
    indent: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = LABEL_GAP;
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_WIDTH, FIELD_HEIGHT), Sense::hover());
        ui.painter().text(
            pos2(rect.left() + indent, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        ui.vertical(add).inner
    })
    .inner
}

/// A [`field_grid`] row with no label: a checkbox, a note or a row of
/// buttons at the control column. Ends the row.
pub(crate) fn control_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_exact_size(Vec2::ZERO, Sense::hover());
    let inner = add(ui);
    ui.end_row();
    inner
}

/// A hint under the row it explains, on a row of its own in a
/// [`field_grid`], at the control column. Call it after the row's
/// `end_row`.
pub(crate) fn row_hint(ui: &mut egui::Ui, text: &str) {
    ui.allocate_exact_size(Vec2::ZERO, Sense::hover());
    hint(ui, text);
    ui.end_row();
}

/// Muted text that says what a control or a card does.
pub(crate) fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).weak().size(HINT_TEXT)).wrap());
}

/// A line that says something went wrong, in the warning colour.
pub(crate) fn warning(ui: &mut egui::Ui, text: &str) {
    let colour = ui.visuals().warn_fg_color;
    ui.add(egui::Label::new(RichText::new(text).color(colour)).wrap());
}

/// A row of mixed controls (a label, a field, a dropdown, buttons) on one
/// middle line: the row is a field high before it opens, which is when
/// egui fixes its height.
pub(crate) fn centred_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(FIELD_HEIGHT);
        add(ui)
    })
    .inner
}

/// [`centred_row`] that goes on to the next line when it runs out of
/// width.
pub(crate) fn centred_row_wrapped<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // In a column of its own: a grid counts a wrapped row as one line high,
    // and the next row would lie over the second line.
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(FIELD_HEIGHT);
            add(ui)
        })
        .inner
    })
    .inner
}

/// A row of checkboxes or radio buttons, [`OPTION_GAP`] apart.
pub(crate) fn options<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    centred_row_wrapped(ui, |ui| {
        ui.spacing_mut().item_spacing.x = OPTION_GAP;
        add(ui)
    })
}

/// A single-line text field as tall as a dropdown or a button beside it.
pub(crate) fn line_edit(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .margin(FIELD_MARGIN)
        .min_size(vec2(0.0, FIELD_HEIGHT))
        .align(egui::Align2::LEFT_CENTER)
}

/// A slider with a rail that shows at its lowest value and a fill behind
/// the handle.
pub(crate) fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        let rail = ui.visuals().widgets.noninteractive.bg_stroke.color;
        ui.visuals_mut().widgets.inactive.bg_fill = rail;
        ui.add(slider.trailing_fill(true))
    })
    .inner
}

/// A button's text: `icon` in the accent, then `label`.
fn button_text(ui: &egui::Ui, icon: &str, label: &str, ink: Color32) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let format = |size: f32, color| egui::TextFormat {
        font_id: egui::FontId::new(size, font.family.clone()),
        color,
        valign: egui::Align::Center,
        ..Default::default()
    };
    if !icon.is_empty() {
        let accent = ui.visuals().hyperlink_color;
        job.append(icon, 0.0, format(font.size + ICON_GROWTH, accent));
        job.append(label, 7.0, format(font.size, ink));
    } else {
        job.append(label, 0.0, format(font.size, ink));
    }
    job
}

/// The one button: a field high, its glyph in the accent before its label.
pub(crate) fn button(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    ui.add(button_of(ui, icon, label))
}

/// [`button`] to hand to `add_enabled`.
pub(crate) fn button_of<'a>(ui: &egui::Ui, icon: &str, label: &str) -> egui::Button<'a> {
    egui::Button::new(button_text(ui, icon, label, ui.visuals().text_color()))
}

/// A button for something that can't be undone, its label in the error
/// colour.
pub(crate) fn danger_button(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    let ink = ui.visuals().error_fg_color;
    ui.add(egui::Button::new(button_text(ui, icon, label, ink)))
}

/// A row's own small action: the glyph alone, square, named by its
/// tooltip. Drawn disabled, never left out, so a column of them lines up.
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    enabled: bool,
    icon: &str,
    tip: &str,
) -> egui::Response {
    let ink = if icon == self::icon::REMOVE {
        ui.visuals().error_fg_color
    } else {
        ui.visuals().hyperlink_color
    };
    let size = egui::TextStyle::Button.resolve(ui.style()).size + ICON_GROWTH;
    let text = RichText::new(icon).size(size).color(ink);
    ui.add_enabled(
        enabled,
        egui::Button::new(text).min_size(Vec2::splat(FIELD_HEIGHT)),
    )
    .on_hover_text(tip)
    .on_disabled_hover_text(tip)
}

/// A table's column: its title and its width. A width of 0 shares what
/// the others leave.
pub(crate) struct Column {
    pub name: &'static str,
    pub width: f32,
}

/// How tall a table row that holds an input or a button is.
pub(crate) const INPUT_ROW_HEIGHT: f32 = FIELD_HEIGHT + 8.0;

/// A table: one accent band behind the header with a rule under it, the
/// titles and each column's cells starting at one x, striped rows
/// `row_height` high, every cell on its row's middle line. With no rows,
/// `empty` is said under the header. `cell(ui, row, column)` draws a cell.
pub(crate) fn table(
    ui: &mut egui::Ui,
    columns: &[Column],
    rows: usize,
    row_height: f32,
    empty: &str,
    mut cell: impl FnMut(&mut egui::Ui, usize, usize),
) {
    let width = ui.available_width();
    let fixed: f32 = columns.iter().map(|c| c.width).sum();
    let shared = columns.iter().filter(|c| c.width == 0.0).count().max(1);
    let each = ((width - fixed) / shared as f32).max(40.0);
    let widths: Vec<f32> = columns
        .iter()
        .map(|c| if c.width == 0.0 { each } else { c.width })
        .collect();
    let visuals = ui.visuals().clone();
    let accent = visuals.hyperlink_color;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (band, _) = ui.allocate_exact_size(vec2(width, HEADER_HEIGHT), Sense::hover());
        let painter = ui.painter().with_clip_rect(band.intersect(ui.clip_rect()));
        painter.rect_filled(band, 0.0, accent.gamma_multiply(0.22));
        painter.hline(
            band.x_range(),
            band.bottom() - 0.5,
            egui::Stroke::new(1.0, accent.gamma_multiply(0.6)),
        );
        let mut x = band.left();
        for (column, w) in columns.iter().zip(&widths) {
            painter.text(
                pos2(x + HEADER_INDENT, band.center().y),
                egui::Align2::LEFT_CENTER,
                column.name,
                egui::FontId::proportional(HEADER_TEXT),
                visuals.strong_text_color(),
            );
            x += w;
        }
        for row in 0..rows {
            let (rect, _) = ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
            if row % 2 == 1 {
                ui.painter()
                    .rect_filled(rect, 0.0, visuals.text_color().gamma_multiply(0.035));
            }
            let mut x = rect.left();
            for (column, w) in widths.iter().enumerate() {
                let inside = egui::Rect::from_min_max(
                    pos2(x + HEADER_INDENT, rect.top()),
                    pos2((x + w - HEADER_INDENT).min(rect.right()), rect.bottom()),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((row, column))
                        .max_rect(inside)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                child.set_clip_rect(inside.intersect(ui.clip_rect()));
                cell(&mut child, row, column);
                x += w;
            }
        }
    });
    if rows == 0 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(HEADER_INDENT);
            hint(ui, empty);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_style_makes_every_input_one_height_and_nothing_grow_on_hover() {
        let mut s = egui::Style::default();
        style(&mut s);
        assert_eq!(s.spacing.interact_size.y, FIELD_HEIGHT);
        assert_eq!(s.spacing.button_padding, BUTTON_PADDING);
        assert_eq!(s.visuals.widgets.hovered.expansion, 0.0);
        assert_eq!(s.visuals.widgets.active.expansion, 0.0);
    }
}

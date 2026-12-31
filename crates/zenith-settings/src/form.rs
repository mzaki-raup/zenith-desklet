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
    pub const SEARCH: &str = "\u{f002}";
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

/// Takes out of pasted text the signs nobody sees, which web pages and
/// Windows' dialogs put into what is copied and which make a path, a colour
/// or a place not what it looks like. Those that join letters and emoji stay.
pub(crate) fn clean_pasted(events: &mut [egui::Event]) {
    for event in events {
        if let egui::Event::Paste(text) = event {
            text.retain(|c| {
                !matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
                    | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
            });
            if text.contains('\u{A0}') {
                *text = text.replace('\u{A0}', " ");
            }
        }
    }
}

/// A path as it was typed or pasted: File Explorer's Copy as Path has it in
/// quotes.
pub(crate) fn path_of(text: &str) -> &str {
    let text = text.trim();
    let inside = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
    inside.unwrap_or(text).trim()
}

/// A single-line text field as tall as a dropdown or a button beside it.
pub(crate) fn line_edit(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .margin(FIELD_MARGIN)
        .min_size(vec2(0.0, FIELD_HEIGHT))
        .align(egui::Align2::LEFT_CENTER)
}

/// A scroll area whose content scrolls when it is held and dragged with the
/// mouse too, not only with the wheel and the bar. What takes a drag itself,
/// such as a slider, keeps it.
pub(crate) fn dragged(area: egui::ScrollArea) -> egui::ScrollArea {
    area.scroll_source(egui::scroll_area::ScrollSource::ALL)
        .on_drag_cursor(egui::CursorIcon::Grabbing)
}

/// [`dragged`], with its text not selectable, so that a drag that begins on
/// a word scrolls as well.
pub(crate) fn scroll<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    dragged(area).show(ui, |ui| {
        ui.style_mut().interaction.selectable_labels = false;
        add(ui)
    })
}

/// For the top of a dropdown's list: a long one scrolls when it is held and
/// dragged with the mouse, as [`dragged`] does for a page; a click still
/// picks.
pub(crate) fn drag_list(ui: &mut egui::Ui) {
    let list = ui.interact(
        ui.clip_rect(),
        ui.scope_id().with("dragged list"),
        Sense::DRAG,
    );
    if list.dragged() {
        ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        let by = vec2(0.0, ui.input(|input| input.pointer.delta().y));
        ui.scroll_with_delta_animation(by, egui::style::ScrollAnimation::none());
    }
}

/// `options` for a dropdown, from A to Z by `title`; one called Default
/// stays on top.
pub(crate) fn a_to_z<T>(
    options: impl IntoIterator<Item = T>,
    title: impl Fn(&T) -> &str,
) -> Vec<T> {
    let mut all: Vec<T> = options.into_iter().collect();
    all.sort_by_cached_key(|option| {
        let title = title(option).to_lowercase();
        let is_default = title == "default" || title.starts_with("default (");
        (!is_default, title)
    });
    all
}

/// How long after a notch the next one counts on from it, in seconds:
/// Zenith may not have answered with the new value yet.
const WHEEL_HOLD: f64 = 0.5;

/// How long after the last notch the pointer can be moved onto a control
/// for the wheel to be its, in seconds: a hand that scrolls a page moves
/// the mouse a little between two notches.
const WHEEL_REST: f32 = 0.3;

/// What the wheel did over a control.
#[derive(Clone, Copy, Debug, Default)]
struct Wheel {
    /// The pointer was moved onto it while nothing scrolled, so the wheel is
    /// for it and not for the page that is passing under the pointer.
    ready: bool,
    /// What a touch pad has turned of the next notch.
    part: f32,
    /// The value the last notch made, and when.
    last: Option<(f64, f64)>,
}

/// Turns the wheel over a slider or a number field into its value, `step` a
/// notch, up for more, and keeps the page still meanwhile.
fn wheel<N: egui::emath::Numeric>(
    ui: &egui::Ui,
    response: &mut egui::Response,
    value: &mut N,
    range: &std::ops::RangeInclusive<N>,
    step: f64,
) {
    let id = response.id.with("wheel");
    let mut state: Wheel = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    if !response.enabled() || !ui.rect_contains_pointer(response.rect) {
        if state.ready {
            ui.data_mut(|data| data.remove::<Wheel>(id));
        }
        return;
    }
    let (moved, scrolls, rested, now, turned) = ui.input(|input| {
        let turned: f32 = input
            .raw
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } if !modifiers.any() => Some(match unit {
                    egui::MouseWheelUnit::Point => delta.y / 50.0,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
                }),
                _ => None,
            })
            .sum();
        let moved = input.pointer.delta() != Vec2::ZERO;
        let rested = input.time_since_last_scroll() > WHEEL_REST;
        (moved, input.is_scrolling(), rested, input.time, turned)
    });
    state.ready |= moved && rested && !scrolls && turned == 0.0;
    if state.ready && (scrolls || turned != 0.0) {
        ui.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
        state.part += turned;
        let notches = state.part.trunc();
        state.part -= notches;
        if notches != 0.0 {
            let from = state
                .last
                .filter(|(_, at)| now - at < WHEEL_HOLD)
                .map_or(value.to_f64(), |(last, _)| last);
            let to = (from + f64::from(notches) * step)
                .clamp(range.start().to_f64(), range.end().to_f64());
            state.last = Some((to, now));
            if to != value.to_f64() {
                *value = N::from_f64(to);
                response.mark_changed();
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// A slider in whole steps, its number followed by `unit`.
pub(crate) fn slider<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    unit: &str,
) -> egui::Response {
    slider_by(ui, value, range, 1.0, unit)
}

/// A slider with a rail that shows at its lowest value and a fill behind
/// the handle, in steps of `step`. The wheel over it moves it too: a step a
/// notch, or a hundredth of a wide range.
pub(crate) fn slider_by<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    step: f64,
    unit: &str,
) -> egui::Response {
    ui.scope(|ui| {
        let rail = ui.visuals().widgets.noninteractive.bg_stroke.color;
        ui.visuals_mut().widgets.inactive.bg_fill = rail;
        let mut slider = egui::Slider::new(value, range.clone())
            .step_by(step)
            .suffix(unit)
            .trailing_fill(true);
        if step < 1.0 {
            slider = slider.fixed_decimals(1);
        }
        let mut response = ui.add(slider);
        let wide = range.end().to_f64() - range.start().to_f64();
        let notch = (wide / 100.0 / step).round().max(1.0) * step;
        wheel(ui, &mut response, value, &range, notch);
        response
    })
    .inner
}

/// A field for a whole number that is dragged, typed in or turned with the
/// wheel, followed by `unit`.
pub(crate) fn number<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    enabled: bool,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    unit: &str,
) -> egui::Response {
    let field = egui::DragValue::new(value)
        .range(range.clone())
        .suffix(unit);
    let mut response = ui.add_enabled(enabled, field);
    wheel(ui, &mut response, value, &range, 1.0);
    response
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

    /// Without it the toolkit has a clipboard of its own, which nothing
    /// copied in another program ever reaches (BUG-0010).
    #[test]
    fn the_window_is_built_with_windows_clipboard() {
        let manifest = include_str!("../Cargo.toml");
        let eframe = manifest.lines().find(|line| line.starts_with("eframe"));
        assert!(eframe.is_some_and(|line| line.contains("\"clipboard\"")));
    }

    #[test]
    fn pasted_text_loses_what_nobody_sees() {
        for (pasted, wanted) in [
            (
                "\u{FEFF}2.9228°\u{A0}N, 101.6572°\u{A0}E\u{200B}",
                "2.9228° N, 101.6572° E",
            ),
            ("\u{202A}C:\\Logs\\app.log\u{202C}", "C:\\Logs\\app.log"),
            ("#00E5FF\u{200E}", "#00E5FF"),
            ("fn main() {\n\tgo();\n}\n", "fn main() {\n\tgo();\n}\n"),
            // What joins an emoji's parts is part of it.
            ("👩\u{200D}💻", "👩\u{200D}💻"),
        ] {
            let mut events = [egui::Event::Paste(pasted.into())];
            clean_pasted(&mut events);
            assert_eq!(events, [egui::Event::Paste(wanted.into())]);
        }
    }

    #[test]
    fn a_path_may_be_in_quotes() {
        for text in [r"C:\My Logs", r#""C:\My Logs""#, " \"C:\\My Logs\" "] {
            assert_eq!(path_of(text), r"C:\My Logs", "{text}");
        }
        assert_eq!(path_of("\""), "\"");
        assert_eq!(path_of(""), "");
    }

    #[test]
    fn a_single_line_field_takes_a_pasted_text_on_one_line() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("field");
        let mut text = String::new();
        for paste in [None, Some("First\r\nSecond\n")] {
            let input = egui::RawInput {
                events: paste
                    .map(|t| egui::Event::Paste(t.into()))
                    .into_iter()
                    .collect(),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                ui.add(line_edit(&mut text).id(id)).request_focus();
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(text.trim(), "First  Second");
    }

    /// Lays a long page out in a small window after `events`, and says how far
    /// it is scrolled. A word fills its left half, a button its right.
    fn scrolled(ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> f32 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(400.0, 300.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut offset = 0.0;
        ctx.run_ui(input, |ui| {
            let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            offset = scroll(ui, area, |ui| {
                for _ in 0..40 {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [180.0, FIELD_HEIGHT],
                            egui::Label::new("Some text on a page"),
                        );
                        ui.add_sized([180.0, FIELD_HEIGHT], egui::Button::new("A Button"));
                    });
                }
            })
            .state
            .clamped_offset()
            .y;
        })
        .drop_without_applying_deltas();
        offset
    }

    #[test]
    fn a_page_scrolls_when_its_text_or_a_button_on_it_is_dragged() {
        for x in [90.0, 280.0] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(style);
            for frame in 0..3 {
                assert_eq!(scrolled(&ctx, f64::from(frame) * 0.1, Vec::new()), 0.0);
            }
            let press = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let (from, to) = (pos2(x, 220.0), pos2(x, 100.0));
            let down = vec![egui::Event::PointerMoved(from), press(from, true)];
            assert_eq!(
                scrolled(&ctx, 0.3, down),
                0.0,
                "a press alone moves nothing"
            );
            for (frame, y) in [(4, 190.0), (5, 160.0), (6, 130.0), (7, 100.0)] {
                scrolled(
                    &ctx,
                    f64::from(frame) * 0.1,
                    vec![egui::Event::PointerMoved(pos2(x, y))],
                );
            }
            let offset = scrolled(&ctx, 0.8, Vec::new());
            assert!((80.0..=125.0).contains(&offset), "from {x}: {offset}");
            scrolled(&ctx, 0.9, vec![press(to, false)]);
        }
    }

    /// One frame of a page of forty rows whose second is a slider, and what
    /// the slider and the page are at after it.
    fn wheeled(
        ctx: &egui::Context,
        time: f64,
        value: &mut i64,
        events: Vec<egui::Event>,
    ) -> (f32, egui::Rect) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(400.0, 300.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut found = (0.0, egui::Rect::NOTHING);
        ctx.run_ui(input, |ui| {
            let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            let out = scroll(ui, area, |ui| {
                ui.add_sized([180.0, FIELD_HEIGHT], egui::Label::new("Above"));
                found.1 = slider(ui, value, 0..=32, " px").rect;
                for _ in 0..40 {
                    ui.add_sized([180.0, FIELD_HEIGHT], egui::Label::new("Below"));
                }
            });
            found.0 = out.state.clamped_offset().y;
        })
        .drop_without_applying_deltas();
        found
    }

    fn turn(notches: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, notches),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_wheel_over_a_slider_moves_it_and_not_the_page() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(style);
        let mut value = 12;
        let (_, rect) = wheeled(&ctx, 0.0, &mut value, Vec::new());
        wheeled(&ctx, 0.1, &mut value, Vec::new());
        let onto = [rect.center() + vec2(0.0, 60.0), rect.center()];
        for (time, at) in [0.15, 0.2].into_iter().zip(onto) {
            wheeled(&ctx, time, &mut value, vec![egui::Event::PointerMoved(at)]);
        }
        wheeled(&ctx, 0.3, &mut value, vec![turn(1.0)]);
        assert_eq!(value, 13);
        // Zenith has not answered yet: the second notch counts on.
        value = 12;
        wheeled(&ctx, 0.35, &mut value, vec![turn(1.0)]);
        assert_eq!(value, 14);
        wheeled(&ctx, 0.4, &mut value, vec![turn(-40.0)]);
        assert_eq!(value, 0, "never past its end");
        let mut offset = 0.0;
        for frame in 0..20 {
            let time = 0.45 + f64::from(frame) * 0.05;
            offset = wheeled(&ctx, time, &mut value, Vec::new()).0;
        }
        assert_eq!((offset, value), (0.0, 0));
    }

    #[test]
    fn a_slider_that_scrolls_under_the_pointer_is_left_alone() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(style);
        let mut value = 12;
        for frame in 0..2 {
            wheeled(&ctx, f64::from(frame) * 0.1, &mut value, Vec::new());
        }
        // The pointer rests where the page is about to bring the slider.
        let down = wheeled(&ctx, 0.2, &mut value, vec![turn(-3.0)]);
        let mut offset = down.0;
        for frame in 0..20 {
            let time = 0.25 + f64::from(frame) * 0.05;
            let over = egui::Event::PointerMoved(pos2(60.0, 60.0));
            offset = wheeled(&ctx, time, &mut value, vec![over, turn(-1.0)]).0;
        }
        assert!(offset > 0.0, "the page scrolls");
        let mut rect = egui::Rect::NOTHING;
        for frame in 0..40 {
            let time = 1.3 + f64::from(frame) * 0.05;
            let over = egui::Event::PointerMoved(pos2(60.0 + (frame % 2) as f32, 60.0));
            (offset, rect) = wheeled(&ctx, time, &mut value, vec![over, turn(3.0)]);
        }
        assert_eq!(offset, 0.0, "and back");
        assert!(rect.contains(pos2(60.0, 60.0)), "{rect:?}");
        assert_eq!(value, 12);
        // Nor does a hand that shakes between two slow notches give it the
        // wheel, once the page has come to rest.
        for n in 0..12 {
            let time = 3.3 + f64::from(n) * 0.2;
            wheeled(&ctx, time, &mut value, vec![turn(1.0)]);
            for (after, x) in [(0.12, 61.0), (0.16, 60.0)] {
                let over = egui::Event::PointerMoved(pos2(x, 60.0));
                wheeled(&ctx, time + after, &mut value, vec![over]);
            }
        }
        assert_eq!(value, 12);
        // Moved again after a pause, it is meant.
        for (time, x) in [(6.5, 62.0), (6.6, 63.0)] {
            let over = egui::Event::PointerMoved(pos2(x, 60.0));
            wheeled(&ctx, time, &mut value, vec![over]);
        }
        wheeled(&ctx, 6.7, &mut value, vec![turn(1.0)]);
        assert_eq!(value, 13);
    }

    #[test]
    fn a_dropdown_goes_from_a_to_z_with_default_on_top() {
        let of = |all: &[&'static str]| a_to_z(all.to_vec(), |name| name);
        assert_eq!(
            of(&["Oval", "arch", "Default", "Circle"]),
            ["Default", "arch", "Circle", "Oval"]
        );
        assert_eq!(
            of(&["Fade", "Defaulted", "Default (Fade)", "Bounce"]),
            ["Default (Fade)", "Bounce", "Defaulted", "Fade"]
        );
    }

    #[test]
    fn a_long_dropdown_list_scrolls_when_it_is_dragged() {
        let ctx = egui::Context::default();
        let frame = |time: f64, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(400.0, 200.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            let (mut offset, mut picked) = (0.0, false);
            ctx.run_ui(input, |ui| {
                // What egui puts round a dropdown's list.
                let out = egui::ScrollArea::vertical().show(ui, |ui| {
                    drag_list(ui);
                    for n in 0..40 {
                        picked |= ui.selectable_label(false, format!("Entry {n}")).clicked();
                    }
                });
                offset = out.state.clamped_offset().y;
            })
            .drop_without_applying_deltas();
            (offset, picked)
        };
        let button = |y, pressed| egui::Event::PointerButton {
            pos: pos2(20.0, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = |y| egui::Event::PointerMoved(pos2(20.0, y));
        frame(0.0, Vec::new());
        frame(0.1, vec![moved(150.0), button(150.0, true)]);
        for (n, y) in [(2, 120.0), (3, 90.0), (4, 60.0)] {
            frame(f64::from(n) * 0.1, vec![moved(y)]);
        }
        let (_, picked) = frame(0.5, vec![button(60.0, false)]);
        assert!(!picked, "a drag picks nothing");
        let (offset, _) = frame(0.6, Vec::new());
        assert!((50.0..=95.0).contains(&offset), "{offset}");
        frame(0.7, vec![button(60.0, true)]);
        assert!(frame(0.8, vec![button(60.0, false)]).1, "a click picks");
    }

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

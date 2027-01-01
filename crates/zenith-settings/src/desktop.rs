//! The Desktop page (docs/specs/settings-app.md §4.2): the monitors in
//! miniature with every widget drawn from its snapshot, dragged to move,
//! its edges to resize, and the selected widget's row underneath.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, RichText, Sense, StrokeKind, TextureHandle,
    TextureOptions, Vec2,
};
use zenith_core::config::{self, Background, OPACITY, Rgb};
use zenith_core::entrance::{Easing, Entrance};
use zenith_core::fonts::Role;
use zenith_core::ipc::{
    Change, ConsoleInfo, InstanceInfo, Kinds, LogLists, Message, RunnerInfo, Snapshot, State,
    TextInfo,
};
use zenith_core::layout::ZOrder;
use zenith_core::snap::Rect;
use zenith_core::widget::{
    ADDRESS_CHARS, LINE_CHARS, OUTLINE_WIDTH_MAX, Outline, Setting, Settings,
};
use zenith_skin::PADDING;
use zenith_skin::pack::{CONSOLE_LIST, CONSOLE_OFF, CONSOLE_SETTING, USER_CONSOLE};

use crate::appearance::{drawn_accent, drawn_secondary};
use crate::fonts::FontPicker;
use crate::form::{self, icon};
use crate::place::{self, Edges};
use crate::preview::{Choice, EntrancePreview, Still};

/// How near an edge, in screen points, a press takes that edge.
const EDGE: f32 = 6.0;
/// The width of the selected widget's pane, right of the drawing, and the
/// gap between the two.
pub(crate) const PANE: f32 = 350.0;
pub(crate) const PANE_GAP: f32 = 12.0;
/// The pane's label column and its dropdowns' width.
const LABEL_WIDTH: f32 = 84.0;
const CONTROL_WIDTH: f32 = 160.0;

pub struct DesktopPage {
    /// Each built-in type's title, by type id.
    pub(crate) titles: BTreeMap<String, String>,
    textures: BTreeMap<String, TextureHandle>,
    /// Each type's picture for the Widgets page's gallery, by the id it
    /// was sent under (`ipc::gallery_id`).
    pub(crate) gallery: BTreeMap<String, TextureHandle>,
    /// The same pictures as they came, for [`Self::entrance_preview`].
    stills: BTreeMap<String, Arc<Still>>,
    preview: EntrancePreview,
    pub(crate) selected: Option<String>,
    /// The widget being renamed on the Widgets page, and what is typed.
    pub(crate) renaming: Option<(String, String)>,
    drag: Option<Drag>,
    /// A drag that ended, shown where it was dropped until the host's next
    /// `State` says where the widget is.
    settling: Option<(String, Rect, u64)>,
    /// The widget Remove is asking about.
    pub(crate) removing: Option<String>,
    /// The backdrop behind each monitor, in the order of `State::monitors`.
    backdrop: Vec<Option<TextureHandle>>,
}

struct Drag {
    id: String,
    start: Rect,
    edges: Edges,
    /// Where the press was, on screen.
    from: Pos2,
    now: Rect,
    /// The last rectangle sent, so an unmoved frame sends nothing.
    sent: Rect,
}

/// What the page asks of the window.
pub enum Ask {
    Send(Message),
    /// Edit Widget…: the Widgets page, with the same widget selected.
    Edit,
    /// Choose Picture… for the widget with this id.
    PickPicture(String),
    /// Edit Sources… for the Log Scroller with this id, called this.
    EditLogs(String, String),
    /// Choose What to Play… for the Code Scroller with this id, called this.
    EditCode(String, String, zenith_core::ipc::CodeInfo),
    /// Items… for the dock with this id, called this.
    EditDock(String, String),
    /// The folder icon packs go in.
    OpenIconPacks,
    /// The folder the user's collections are in.
    OpenConsoles,
    /// New from Template for the Console Runner with this id.
    NewCollection(String),
    /// Edit… for the collection with this file name.
    EditCollection(String),
    /// Find a Place… for the widget with this id, called this: the
    /// setting that holds its coordinates, and its place's name if any.
    FindPlace(String, String, String, Option<String>),
}

/// The text setting that holds the name of a widget's own place, beside
/// the one that holds its coordinates (docs/specs/weather.md §3).
const PLACE_NAME: &str = "place_name";

/// The settings that say whether a Console Runner plays a list, and which.
fn plays_of(runner: &RunnerInfo) -> Settings {
    let text = |text: &str| Setting::Text(text.to_owned());
    let list = runner.order.iter().filter_map(|(n, on)| {
        let id = &runner.collections.get(usize::from(*n))?.id;
        Some(Setting::Text(if *on {
            id.clone()
        } else {
            format!("{CONSOLE_OFF}{id}")
        }))
    });
    Settings::from([
        (
            "plays".to_owned(),
            text(if runner.list { "list" } else { "one" }),
        ),
        ("from".to_owned(), text(runner.from.as_str())),
        ("random".to_owned(), Setting::Bool(runner.random)),
        (CONSOLE_LIST.to_owned(), Setting::List(list.collect())),
    ])
}

/// The places in the order of a list of those it can have.
fn in_list(runner: &RunnerInfo) -> Vec<usize> {
    let own = |n: u8| {
        let one = runner.collections.get(usize::from(n));
        one.is_some_and(|c| runner.from.has(c.id.starts_with(USER_CONSOLE)))
    };
    let order = runner.order.iter().enumerate();
    order
        .filter(|(_, (n, _))| own(*n))
        .map(|(at, _)| at)
        .collect()
}

/// A dropdown of `options`, A to Z.
fn pick<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    (label, id): (&str, &str),
    now: &mut T,
    options: &[(T, &str)],
) {
    form::label(ui, label);
    let named = options.iter().find(|(option, _)| option == now);
    egui::ComboBox::from_id_salt((label, id))
        .width(CONTROL_WIDTH)
        .selected_text(named.map_or("", |(_, name)| name))
        .show_ui(ui, |ui| {
            form::drag_list(ui);
            for (option, name) in form::a_to_z(options.iter(), |one| one.1) {
                ui.selectable_value(now, *option, *name);
            }
        });
    ui.end_row();
}

/// The list a Console Runner plays: a switch, and Move Up and Move Down, on
/// each.
fn playlist(ui: &mut egui::Ui, runner: &mut RunnerInfo, asks: &mut Vec<Ask>) {
    let places = in_list(runner);
    let columns = [
        form::Column {
            name: "On",
            width: 40.0,
        },
        form::Column {
            name: "Collection",
            width: 0.0,
        },
        form::Column {
            name: "",
            width: 3.0 * (form::FIELD_HEIGHT + form::BUTTON_GAP) + 12.0,
        },
    ];
    let mut moved = None;
    let RunnerInfo {
        collections, order, ..
    } = runner;
    form::table(
        ui,
        &columns,
        places.len(),
        form::INPUT_ROW_HEIGHT,
        "You have no collections of your own yet. Make one with New from Template.",
        |ui, row, column| {
            let (n, on) = &mut order[places[row]];
            let one = &collections[usize::from(*n)];
            match column {
                0 => {
                    ui.checkbox(on, "").on_hover_text("Play it in a round");
                }
                1 => {
                    let about = one.wrong.as_ref().unwrap_or(&one.description);
                    ui.add(egui::Label::new(one.name.as_str()).truncate())
                        .on_hover_text(format!("{}\n{about}", one.name).trim_end());
                }
                _ => {
                    if form::icon_button(ui, row > 0, icon::UP, "Move Up").clicked() {
                        moved = Some((places[row], places[row - 1]));
                    }
                    let last = row + 1 == places.len();
                    if form::icon_button(ui, !last, icon::DOWN, "Move Down").clicked() {
                        moved = Some((places[row], places[row + 1]));
                    }
                    let file = one.id.strip_prefix(USER_CONSOLE);
                    let tip = if file.is_some() {
                        "Edit in Notepad"
                    } else {
                        "A built-in collection can't be edited"
                    };
                    if form::icon_button(ui, file.is_some(), icon::EDIT, tip).clicked()
                        && let Some(file) = file
                    {
                        asks.push(Ask::EditCollection(file.to_owned()));
                    }
                }
            }
        },
    );
    if let Some((from, to)) = moved {
        runner.order.swap(from, to);
    }
    for at in in_list(runner) {
        let one = &runner.collections[usize::from(runner.order[at].0)];
        if let Some(wrong) = &one.wrong {
            form::warning(ui, &format!("{}: {wrong}", one.name));
        }
    }
}

/// What a Console Runner plays: one collection, with what it is about or
/// what is wrong with it, or a list of them; and the user's own files.
fn collections(ui: &mut egui::Ui, id: &str, runner: &RunnerInfo, asks: &mut Vec<Ask>) {
    let mut new = runner.clone();
    form::field_grid(ui, ("plays", id), LABEL_WIDTH, |ui| {
        let plays = [(false, "One Collection"), (true, "A List")];
        pick(ui, ("Plays", id), &mut new.list, &plays);
        if new.list {
            let kinds = [
                (Kinds::Both, "Both"),
                (Kinds::BuiltIn, "Built-In"),
                (Kinds::Mine, "My Collections"),
            ];
            pick(ui, ("From", id), &mut new.from, &kinds);
            let orders = [(false, "In Sequence"), (true, "Random")];
            pick(ui, ("Play Order", id), &mut new.random, &orders);
        }
    });
    if new.list {
        playlist(ui, &mut new, asks);
        form::hint(
            ui,
            "A round plays every collection that is on, once. Mode, below, says how many rounds.",
        );
    } else {
        one_collection(ui, id, runner, asks);
    }
    if new != *runner {
        asks.push(Ask::Send(Message::Change {
            id: id.to_owned(),
            change: Change::Plays(LogLists(plays_of(&new))),
        }));
    }
    let now = runner.collections.get(usize::from(runner.current));
    let file = now.and_then(|now| now.id.strip_prefix(USER_CONSOLE));
    form::centred_row_wrapped(ui, |ui| {
        if form::button(ui, icon::ADD, "New from Template")
            .on_hover_text("Writes a file that shows every kind of step, and opens it in Notepad")
            .clicked()
        {
            asks.push(Ask::NewCollection(id.to_owned()));
        }
        if let Some(file) = file.filter(|_| !new.list)
            && form::button(ui, icon::EDIT, "Edit…")
                .on_hover_text(
                    "Opens its file in Notepad; what you save is played from the next round on",
                )
                .clicked()
        {
            asks.push(Ask::EditCollection(file.to_owned()));
        }
        if form::button(ui, icon::FOLDER, "Open Folder").clicked() {
            asks.push(Ask::OpenConsoles);
        }
    });
    form::hint(ui, "It is only a show: nothing it types is ever run.");
}

/// The dropdown of the one a Console Runner plays, and what it is about.
fn one_collection(ui: &mut egui::Ui, id: &str, runner: &RunnerInfo, asks: &mut Vec<Ask>) {
    let Some(now) = runner.collections.get(usize::from(runner.current)) else {
        return;
    };
    let mut chosen = now.id.as_str();
    form::field_grid(ui, ("collection", id), LABEL_WIDTH, |ui| {
        form::label(ui, "Collection");
        egui::ComboBox::from_id_salt(("collection", id))
            .width(CONTROL_WIDTH)
            .selected_text(now.name.as_str())
            .show_ui(ui, |ui| {
                form::drag_list(ui);
                for (title, own) in [("Built-In", false), ("My Collections", true)] {
                    let of = |c: &&ConsoleInfo| c.id.starts_with(USER_CONSOLE) == own;
                    let mut group = runner.collections.iter().filter(of).peekable();
                    if group.peek().is_some() {
                        form::hint(ui, title);
                    }
                    for one in form::a_to_z(group, |one| one.name.as_str()) {
                        ui.selectable_value(&mut chosen, one.id.as_str(), one.name.as_str());
                    }
                }
            });
        ui.end_row();
    });
    if chosen != now.id {
        asks.push(Ask::Send(Message::Change {
            id: id.to_owned(),
            change: Change::Words(CONSOLE_SETTING.into(), chosen.to_owned()),
        }));
    }
    if !now.description.is_empty() {
        form::hint(ui, &now.description);
    }
    if let Some(wrong) = &now.wrong {
        form::warning(ui, wrong);
    }
}

/// Whether `words` can be what `text` holds.
fn fits(text: &TextInfo, words: &str) -> bool {
    if text.address {
        return words.is_empty() || zenith_core::widget::is_address(words);
    }
    !text.place || words.is_empty() || zenith_core::place::parse(words).is_some()
}

/// A text setting's field: what is typed, once it is left or Enter is
/// pressed, if that is another text. What does not fit stays in the field.
fn words_edit(ui: &mut egui::Ui, text: &TextInfo, instance: &str) -> Option<String> {
    let id = egui::Id::unique(("words", &text.setting, instance));
    let typed = ui.data(|d| d.get_temp::<String>(id));
    let mut words = typed.unwrap_or_else(|| text.now.clone());
    let edit = form::line_edit(&mut words)
        .id(id)
        .hint_text(text.default.as_str())
        .char_limit(if text.address {
            ADDRESS_CHARS
        } else {
            LINE_CHARS
        })
        .desired_width(CONTROL_WIDTH);
    let response = ui.add(edit);
    if response.lost_focus() && fits(text, words.trim()) {
        ui.data_mut(|d| d.remove::<String>(id));
        let words = words.trim();
        return (words != text.now).then(|| words.to_owned());
    }
    let wrong = !response.has_focus() && !fits(text, words.trim());
    if response.has_focus() || response.lost_focus() {
        ui.data_mut(|d| d.insert_temp(id, words));
    }
    if wrong {
        ui.end_row();
        ui.allocate_exact_size(egui::Vec2::ZERO, egui::Sense::hover());
        if text.address {
            form::warning(ui, "That is not a feed's address. It begins with https://");
        } else {
            let example = zenith_core::place::EXAMPLE;
            form::warning(ui, &format!("That is not a place. Write it as {example}"));
        }
    }
    None
}

impl DesktopPage {
    pub fn new() -> Self {
        let titles = zenith_skin::built_in()
            .map(|skin| skin.value.1)
            .unwrap_or_default()
            .into_iter()
            .map(|w| (format!("{}/{}", zenith_skin::BUILT_IN_ID, w.id), w.name))
            .collect();
        Self {
            titles,
            textures: BTreeMap::new(),
            gallery: BTreeMap::new(),
            stills: BTreeMap::new(),
            preview: EntrancePreview::default(),
            selected: first_selected(),
            renaming: None,
            drag: None,
            settling: None,
            removing: None,
            backdrop: Vec::new(),
        }
    }

    /// Takes in the backdrop behind each monitor ([`crate::PreviewBackdrop`]).
    pub fn set_backdrop(
        &mut self,
        ctx: &egui::Context,
        pictures: Vec<Option<(u32, u32, Vec<u8>)>>,
    ) {
        self.backdrop = pictures
            .into_iter()
            .enumerate()
            .map(|(n, picture)| {
                let (w, h, rgba) = picture?;
                let image =
                    egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
                Some(ctx.load_texture(format!("backdrop {n}"), image, TextureOptions::LINEAR))
            })
            .collect();
    }

    /// Takes in snapshots the pipe thread received.
    pub fn take(&mut self, ctx: &egui::Context, snapshots: BTreeMap<String, Snapshot>) {
        for (id, snapshot) in snapshots {
            let (width, height, rgba) = (snapshot.width, snapshot.height, rgba(snapshot));
            let image =
                egui::ColorImage::from_rgba_premultiplied([width as usize, height as usize], &rgba);
            // A type's picture for the gallery, not a widget's.
            let textures = if id.starts_with("type:") {
                let still = Still {
                    width,
                    height,
                    rgba,
                };
                self.stills.insert(id.clone(), Arc::new(still));
                &mut self.gallery
            } else {
                &mut self.textures
            };
            match textures.get_mut(&id) {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => {
                    let texture =
                        ctx.load_texture(format!("widget {id}"), image, TextureOptions::LINEAR);
                    textures.insert(id, texture);
                }
            }
        }
    }

    /// The entrance and easing `chosen`, played on the picture of the widget
    /// type `type_id`: a picture of made-up values, so there is one of a
    /// hidden widget too, and never one half way through its own entrance.
    pub(crate) fn entrance_preview(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        state: &State,
        type_id: &str,
        (entrance, easing): (Entrance, Easing),
    ) {
        let still = self.stills.get(&zenith_core::ipc::gallery_id(type_id));
        let choice = Choice {
            type_id: type_id.to_owned(),
            entrance,
            easing,
        };
        self.preview
            .ui(ui, width, still, choice, drawn_accent(state));
    }

    /// Selects the widget `id` on both pages, as a click on it does.
    pub fn select(&mut self, id: String) {
        self.selected = Some(id);
    }

    /// Forgets the pictures: the host went, and its widgets may differ.
    pub fn forget(&mut self) {
        self.textures.clear();
        self.gallery.clear();
        self.stills.clear();
        self.renaming = None;
        self.drag = None;
        self.settling = None;
        self.removing = None;
    }

    /// Draws the page. `state` is `None` while not connected; `seq` counts
    /// the host's `State` messages.
    /// `picking`: the Open dialog is up, so Choose Picture… waits.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&State>,
        seq: u64,
        picking: bool,
        picker: &mut FontPicker,
        asks: &mut Vec<Ask>,
    ) {
        let Some(state) = state else {
            ui.label("Not connected to Zenith — your desktop shows here once it is.");
            return;
        };
        if state.monitors.is_empty() {
            ui.label("Zenith hasn't said where your monitors are yet.");
            return;
        }
        // Instances the host no longer has lose their picture.
        self.textures
            .retain(|id, _| state.instances.iter().any(|i| &i.id == id));
        if self.settling.as_ref().is_some_and(|(_, _, at)| *at != seq) {
            self.settling = None;
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| !state.instances.iter().any(|i| &i.id == id))
        {
            self.selected = None;
        }

        // The drawing on the left, the selected widget's pane on the right.
        let whole = ui.available_rect_before_wrap();
        let mut drawing = whole;
        drawing.max.x = (whole.max.x - PANE - PANE_GAP).max(whole.min.x + 1.0);
        let mut pane = whole;
        pane.min.x = drawing.max.x + PANE_GAP;
        let response = ui.allocate_rect(drawing, Sense::click());
        let painter = ui.painter_at(drawing);
        let view = View::fit(&state.monitors, response.rect);
        let visuals = ui.visuals().clone();

        for (n, monitor) in state.monitors.iter().enumerate() {
            let r = view.screen(monitor.work);
            painter.rect_filled(r, 4.0, visuals.extreme_bg_color);
            if let Some(Some(backdrop)) = self.backdrop.get(n) {
                painter.image(
                    backdrop.id(),
                    r,
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            painter.rect_stroke(
                r,
                4.0,
                visuals.widgets.noninteractive.bg_stroke,
                StrokeKind::Inside,
            );
            painter.text(
                r.left_top() + Vec2::new(8.0, 6.0),
                Align2::LEFT_TOP,
                format!("{} · {}%", n + 1, monitor.dpi * 100 / 96),
                FontId::proportional(12.0),
                visuals.weak_text_color(),
            );
        }

        let shown: Vec<&InstanceInfo> = state
            .instances
            .iter()
            .filter(|i| i.visible && i.rect.is_some())
            .collect();
        if shown.is_empty() {
            painter.text(
                response.rect.center(),
                Align2::CENTER_CENTER,
                "No widgets on the desktop. Add one from the tray.",
                FontId::proportional(14.0),
                visuals.weak_text_color(),
            );
        }
        for instance in &shown {
            let rect = self.rect_of(instance);
            let r = view.screen(rect);
            match self.textures.get(&instance.id) {
                Some(texture) => {
                    painter.image(
                        texture.id(),
                        r,
                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                // Loading: its place and name until its picture comes.
                None => {
                    painter.rect_filled(r, 4.0, visuals.faint_bg_color);
                    painter.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        self.name(instance),
                        FontId::proportional(11.0),
                        visuals.weak_text_color(),
                    );
                }
            }
            if self.selected.as_deref() == Some(instance.id.as_str()) {
                painter.rect_stroke(r, 2.0, visuals.selection.stroke, StrokeKind::Outside);
            }
        }

        // Topmost drawn last takes the pointer first.
        for instance in shown.iter().rev() {
            self.interact(ui, &view, instance, state, asks, seq);
        }
        if response.clicked() {
            self.selected = None;
        }

        self.pane(ui, pane, state, picking, picker, asks, true);
        self.confirm_remove(ui.ctx(), state, asks);
    }

    /// The selected widget's pane in `rect`, the same on the Desktop and
    /// the Widgets page; `edit` adds Edit Widget…, which goes to the latter.
    #[allow(clippy::too_many_arguments, reason = "one call from each page")]
    pub(crate) fn pane(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        state: &State,
        picking: bool,
        picker: &mut FontPicker,
        asks: &mut Vec<Ask>,
        edit: bool,
    ) {
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| state.instances.iter().find(|i| &i.id == id));
        // One framed pane, the same size selected or not, so the page
        // doesn't jump.
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            let ground = ui.visuals().panel_fill;
            form::frame(ui)
                .fill(ground)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(ui.available_height());
                    match selected {
                        Some(instance) => {
                            crate::form::scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
                                    self.row(ui, instance, state, picking, picker, asks, edit);
                                });
                        }
                        None => {
                            ui.centered_and_justified(|ui| {
                                form::hint(
                                    ui,
                                    "Select a widget to change it. Drag it to move it, or its edges to resize it.",
                                );
                            });
                        }
                    }
                });
        });
    }

    /// Where `instance` is drawn: where it is being dragged or was dropped,
    /// else where the host says it is.
    fn rect_of(&self, instance: &InstanceInfo) -> Rect {
        if let Some(drag) = self.drag.as_ref().filter(|d| d.id == instance.id) {
            return drag.now;
        }
        if let Some((_, rect, _)) = self.settling.as_ref().filter(|s| s.0 == instance.id) {
            return *rect;
        }
        instance.rect.unwrap_or(Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        })
    }

    /// What the user calls it, or its type's name and its number until
    /// they name it: "Clock 2".
    pub(crate) fn name(&self, instance: &InstanceInfo) -> String {
        instance.name.clone().unwrap_or_else(|| {
            let title = self
                .titles
                .get(&instance.type_id)
                .map_or(instance.type_id.as_str(), String::as_str);
            match instance.id.rsplit_once('#') {
                Some((_, n)) => format!("{title} {n}"),
                None => title.to_string(),
            }
        })
    }

    fn interact(
        &mut self,
        ui: &egui::Ui,
        view: &View,
        instance: &InstanceInfo,
        state: &State,
        asks: &mut Vec<Ask>,
        seq: u64,
    ) {
        let monitors = &state.monitors;
        let r = view.screen(self.rect_of(instance)).expand(EDGE / 2.0);
        let id = ui.scope_id().with(("widget", &instance.id));
        let response = ui.interact(r, id, Sense::click_and_drag());
        if response.clicked() || response.drag_started() {
            self.selected = Some(instance.id.clone());
        }
        if instance.locked {
            return;
        }
        if let Some(at) = response.hover_pos()
            && self.drag.is_none()
        {
            ui.ctx().set_cursor_icon(cursor(edges_at(r, at)));
        }
        if response.drag_started()
            && let (Some(from), Some(start)) =
                (ui.input(|i| i.pointer.press_origin()), instance.rect)
        {
            self.drag = Some(Drag {
                id: instance.id.clone(),
                start,
                edges: edges_at(r, from),
                from,
                now: start,
                sent: start,
            });
        }
        let Some(drag) = self.drag.as_mut().filter(|d| d.id == instance.id) else {
            return;
        };
        ui.ctx().set_cursor_icon(match cursor(drag.edges) {
            CursorIcon::Grab => CursorIcon::Grabbing,
            other => other,
        });
        if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
            let delta = (at - drag.from) / view.scale;
            let delta = (delta.x.round() as i32, delta.y.round() as i32);
            drag.now = place::dragged(drag.start, drag.edges, delta, instance.min_size, monitors);
            // A move snaps as on the desktop; Alt held makes it freeform,
            // as there.
            if drag.edges.is_move() && !ui.input(|i| i.modifiers.alt) {
                let others: Vec<Rect> = state
                    .instances
                    .iter()
                    .filter(|o| o.id != instance.id && o.visible)
                    .filter_map(|o| o.rect)
                    .collect();
                drag.now = place::snapped(drag.now, &others, monitors, &state.snap);
            }
        }
        let done = response.drag_stopped();
        if drag.now != drag.sent || done {
            drag.sent = drag.now;
            asks.push(Ask::Send(Message::Place {
                id: drag.id.clone(),
                rect: drag.now,
                done,
            }));
        }
        if done {
            self.settling = Some((drag.id.clone(), drag.now, seq));
            self.drag = None;
        }
    }

    /// What its type can be set to of its own, a section for each group its
    /// settings name and one for the rest: a clock's Face, a dock's Hover.
    fn own_settings(&self, ui: &mut egui::Ui, instance: &InstanceInfo, asks: &mut Vec<Ask>) {
        let group_of = |setting: &str| {
            let of = instance.groups.iter().find(|(key, _)| key == setting);
            of.map_or("Options", |(_, group)| group.as_str())
        };
        let mut sections = vec!["Options"];
        for (_, group) in &instance.groups {
            if !sections.contains(&group.as_str()) {
                sections.push(group);
            }
        }
        // The look is the first choice, and has a message of its own.
        let looks = instance.choice.iter().map(|choice| (choice, true));
        let choices: Vec<_> = looks
            .chain(instance.choices.iter().map(|choice| (choice, false)))
            .collect();
        for section in sections {
            let here = |setting: &str| group_of(setting) == section;
            let choices: Vec<_> = choices.iter().filter(|(c, _)| here(&c.setting)).collect();
            let numbers: Vec<_> = instance
                .numbers
                .iter()
                .filter(|n| here(&n.setting))
                .collect();
            let texts: Vec<_> = instance.texts.iter().filter(|t| here(&t.setting)).collect();
            let switches: Vec<_> = instance
                .switches
                .iter()
                .filter(|s| here(&s.setting))
                .collect();
            if choices.is_empty() && numbers.is_empty() && texts.is_empty() && switches.is_empty() {
                continue;
            }
            // The place setting whose Find a Place… was pressed.
            let mut find = None;
            let mut change = |change| {
                asks.push(Ask::Send(Message::Change {
                    id: instance.id.clone(),
                    change,
                }));
            };
            form::section(ui, section, |ui| {
                form::field_grid(
                    ui,
                    ("own settings", section, &instance.id),
                    LABEL_WIDTH,
                    |ui| {
                        for (choice, look) in choices {
                            form::label(ui, choice.title.as_str());
                            let mut current = usize::from(choice.current);
                            egui::ComboBox::from_id_salt((&choice.setting, &instance.id))
                                .width(CONTROL_WIDTH)
                                .selected_text(
                                    choice.options.get(current).map_or("", String::as_str),
                                )
                                .show_ui(ui, |ui| {
                                    crate::form::drag_list(ui);
                                    let all = choice.options.iter().enumerate();
                                    for (i, option) in form::a_to_z(all, |one| one.1.as_str()) {
                                        ui.selectable_value(&mut current, i, option.as_str());
                                    }
                                });
                            if current != usize::from(choice.current) {
                                change(if *look {
                                    Change::Choose(current as u8)
                                } else {
                                    Change::Option(choice.setting.clone(), current as u8)
                                });
                            }
                            ui.end_row();
                        }
                        for text in texts {
                            form::label(ui, text.title.as_str());
                            if let Some(words) = words_edit(ui, text, &instance.id) {
                                change(Change::Words(text.setting.clone(), words));
                            }
                            ui.end_row();
                            if text.place {
                                form::control_row(ui, |ui| {
                                    if form::button(ui, icon::SEARCH, "Find a Place…")
                                        .on_hover_text("Search for a town by its name")
                                        .clicked()
                                    {
                                        find = Some(text.setting.clone());
                                    }
                                });
                            }
                        }
                        for number in numbers {
                            form::label(ui, number.title.as_str());
                            let mut now = number.now;
                            form::centred_row(ui, |ui| {
                                let range = number.min..=number.max;
                                form::slider(ui, &mut now, range, &number.unit);
                                if number.setting == PADDING
                                    && form::icon_button(
                                        ui,
                                        now != number.default,
                                        icon::REFRESH,
                                        "Back to the skin's own padding",
                                    )
                                    .clicked()
                                {
                                    now = number.default;
                                }
                            });
                            if now != number.now {
                                change(Change::Number(number.setting.clone(), now));
                            }
                            ui.end_row();
                        }
                    },
                );
                for switch in switches {
                    let mut on = switch.on;
                    if ui.checkbox(&mut on, switch.title.as_str()).changed() {
                        change(Change::Switch(switch.setting.clone(), on));
                    }
                }
            });
            if let Some(coordinates) = find {
                let named = instance
                    .texts
                    .iter()
                    .find(|text| text.setting == PLACE_NAME);
                asks.push(Ask::FindPlace(
                    instance.id.clone(),
                    self.name(instance),
                    coordinates,
                    named.map(|text| text.setting.clone()),
                ));
            }
        }
    }

    /// The selected widget's pane (DESIGN §9): its name and actions on
    /// top, its settings below in sections, a label and a control a row.
    #[allow(
        clippy::too_many_arguments,
        reason = "what the pane is handed, passed on"
    )]
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        instance: &InstanceInfo,
        state: &State,
        picking: bool,
        picker: &mut FontPicker,
        asks: &mut Vec<Ask>,
        edit: bool,
    ) {
        let change = |asks: &mut Vec<Ask>, change| {
            asks.push(Ask::Send(Message::Change {
                id: instance.id.clone(),
                change,
            }));
        };
        // The pane is narrow: its sliders are too.
        ui.spacing_mut().slider_width = 100.0;
        ui.spacing_mut().item_spacing.y = form::ROW_GAP;

        // The header: what it is, and what can be done with it.
        ui.label(RichText::new(self.name(instance)).strong().size(15.0));
        if let Some(r) = instance.rect {
            form::hint(ui, &format!("{} × {} px", r.width(), r.height()));
        }
        form::centred_row_wrapped(ui, |ui| {
            if form::button(ui, icon::IDENTIFY, "Identify")
                .on_hover_text("Flash it on the desktop")
                .clicked()
            {
                change(asks, Change::Identify);
            }
            if edit
                && form::button(ui, icon::EDIT, "Edit Widget…")
                    .on_hover_text("Its place in the list on the Widgets page")
                    .clicked()
            {
                asks.push(Ask::Edit);
            }
            if ui
                .add_enabled(
                    !zenith_core::ipc::type_is_full(&state.instances, &instance.type_id),
                    form::button_of(ui, icon::DUPLICATE, "Duplicate"),
                )
                .on_disabled_hover_text(zenith_core::ipc::full_hint(&instance.type_id))
                .clicked()
            {
                change(asks, Change::Duplicate);
            }
            if form::danger_button(ui, icon::REMOVE, "Remove").clicked() {
                self.removing = Some(instance.id.clone());
            }
        });

        let grid = |ui: &mut egui::Ui, salt: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            form::field_grid(
                ui,
                ("widget settings", salt, &instance.id),
                LABEL_WIDTH,
                |ui| add(ui),
            );
        };
        form::section(ui, "Behaviour", |ui| {
            grid(ui, "place", &mut |ui| {
                form::label(ui, "Interaction");
                form::options(ui, |ui| {
                    let mut locked = instance.locked;
                    if ui.checkbox(&mut locked, "Lock").changed() {
                        change(asks, Change::Lock(locked));
                    }
                    // Offered only while locked, as in its menu; shown
                    // always so the row doesn't move.
                    let mut through = instance.click_through;
                    let hint = if instance.locked {
                        "Clicks go to the desktop behind it"
                    } else {
                        "Lock it first"
                    };
                    if ui
                        .add_enabled(
                            instance.locked,
                            egui::Checkbox::new(&mut through, "Click-Through"),
                        )
                        .on_hover_text(hint)
                        .on_disabled_hover_text(hint)
                        .changed()
                    {
                        change(asks, Change::ClickThrough(through));
                    }
                });
                ui.end_row();

                form::label(ui, "Layer");
                let mut z = instance.z_order;
                egui::ComboBox::from_id_salt(("z-order", &instance.id))
                    .width(CONTROL_WIDTH)
                    .selected_text(z_order_title(z))
                    .show_ui(ui, |ui| {
                        crate::form::drag_list(ui);
                        let all = [ZOrder::OnDesktop, ZOrder::Normal, ZOrder::Topmost];
                        for option in form::a_to_z(all, |z| z_order_title(*z)) {
                            ui.selectable_value(&mut z, option, z_order_title(option));
                        }
                    });
                if z != instance.z_order {
                    change(asks, Change::ZOrder(z));
                }
                ui.end_row();

                form::label(ui, "Opacity");
                let mut opacity = instance.opacity;
                let slider = form::slider(ui, &mut opacity, OPACITY, " %");
                if slider.changed() && opacity != instance.opacity {
                    change(asks, Change::Opacity(opacity));
                }
                ui.end_row();
            });
            if let Some(note) = &instance.background_note {
                form::warning(ui, note);
            }
        });
        if let Some(runner) = &instance.runner {
            form::section(ui, "Plays", |ui| {
                collections(ui, &instance.id, runner, asks);
            });
        }
        self.own_settings(ui, instance, asks);
        if let Some(logs) = instance.logs {
            form::section(ui, "Logs", |ui| {
                form::hint(ui, &crate::log_sources::summary(logs));
                if form::button(ui, icon::EDIT, "Edit Sources…").clicked() {
                    asks.push(Ask::EditLogs(instance.id.clone(), self.name(instance)));
                }
            });
        }
        if let Some(items) = instance.dock {
            form::section(ui, "Items", |ui| {
                form::hint(ui, &crate::dock_items::summary(items));
                if form::button(ui, icon::EDIT, "Items…").clicked() {
                    asks.push(Ask::EditDock(instance.id.clone(), self.name(instance)));
                }
                if form::button(ui, icon::FOLDER, "Icon Packs Folder")
                    .on_hover_text("Each folder in it with pictures named after apps, such as chrome.png, is a pack")
                    .clicked()
                {
                    asks.push(Ask::OpenIconPacks);
                }
            });
        }
        if let Some(code) = &instance.code {
            form::section(ui, "Plays", |ui| {
                form::hint(ui, &crate::code_source::summary(code));
                if !code.approved {
                    form::warning(
                        ui,
                        "This came with a pack and is not opened until you choose it.",
                    );
                }
                if form::button(ui, icon::EDIT, "Choose What to Play…").clicked() {
                    let name = self.name(instance);
                    asks.push(Ask::EditCode(instance.id.clone(), name, code.clone()));
                }
            });
        }
        form::section(ui, "Colours", |ui| {
            grid(ui, "look", &mut |ui| {
                form::label(ui, "Background");
                {
                    let mut background = instance.background;
                    egui::ComboBox::from_id_salt(("background", &instance.id))
                        .width(CONTROL_WIDTH)
                        .selected_text(background_title(background))
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            for option in form::a_to_z(Background::ALL, |b| background_title(*b)) {
                                ui.selectable_value(
                                    &mut background,
                                    option,
                                    background_title(option),
                                );
                            }
                        });
                    if background != instance.background {
                        change(asks, Change::Background(background));
                    }
                }
                ui.end_row();
                if instance.background == Background::Solid {
                    form::label(ui, "Fill Opacity");
                    let mut percent = instance.background_opacity;
                    let slider = form::slider(ui, &mut percent, 0..=100, " %")
                        .on_hover_text("How much of the panel shows. The text stays whole.");
                    if slider.changed() && percent != instance.background_opacity {
                        change(asks, Change::BackgroundOpacity(percent));
                    }
                    ui.end_row();
                }
                if instance.background == Background::Image {
                    form::label(ui, "Picture");
                    form::centred_row(ui, |ui| {
                        let button = ui
                            .add_enabled(
                                !picking,
                                form::button_of(ui, icon::PICTURE, "Choose Picture…"),
                            )
                            .on_hover_text(
                                instance
                                    .background_image
                                    .as_deref()
                                    .unwrap_or("No picture chosen yet"),
                            );
                        if button.clicked() {
                            asks.push(Ask::PickPicture(instance.id.clone()));
                        }
                        let chosen = instance
                            .background_image
                            .as_deref()
                            .map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p));
                        if let Some(name) = chosen {
                            ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
                        }
                    });
                    ui.end_row();
                }

                form::label(ui, "Accent");
                form::centred_row(ui, |ui| {
                    let mut own = instance.accent.is_some();
                    if ui
                        .checkbox(&mut own, "Own Colour")
                        .on_hover_text("Off follows the accent on the Appearance page")
                        .changed()
                    {
                        // Starts from the accent it is drawn in now; the
                        // swatch beside it changes it.
                        change(asks, Change::Accent(own.then_some(drawn_accent(state))));
                    }
                    if let Some(accent) = instance.accent
                        && let Some(picked) =
                            crate::color::button(ui, ("accent", &instance.id), accent)
                    {
                        change(asks, Change::Accent(Some(picked)));
                    }
                });
                ui.end_row();

                form::label(ui, "Secondary");
                form::centred_row(ui, |ui| {
                    let mut own = instance.secondary.is_some();
                    if ui
                        .checkbox(&mut own, "Own Colour")
                        .on_hover_text("Off follows the secondary colour on the Appearance page")
                        .changed()
                    {
                        // Starts from the colour it is drawn in now.
                        let now = drawn_secondary(state, instance.accent, state.secondary_mode);
                        change(asks, Change::Secondary(own.then_some(now)));
                    }
                    if let Some(secondary) = instance.secondary
                        && let Some(picked) =
                            crate::color::button(ui, ("secondary", &instance.id), secondary)
                    {
                        change(asks, Change::Secondary(Some(picked)));
                    }
                });
                ui.end_row();

                // The colours it is drawn in now: where an own one starts.
                let (text_now, label_now) = drawn_text(state, instance);
                form::label(ui, "Main Text");
                form::centred_row(ui, |ui| {
                    let mut own = instance.text.is_some();
                    if ui
                        .checkbox(&mut own, "Own Colour")
                        .on_hover_text("Off follows Main Text on the Appearance page")
                        .changed()
                    {
                        change(asks, Change::Text(own.then_some(text_now)));
                    }
                    if let Some(text) = instance.text
                        && let Some(picked) = crate::color::button(ui, ("text", &instance.id), text)
                    {
                        change(asks, Change::Text(Some(picked)));
                    }
                });
                ui.end_row();

                form::label(ui, "Label Text");
                form::centred_row(ui, |ui| {
                    let mut own = instance.label.is_some();
                    if ui
                        .checkbox(&mut own, "Own Colour")
                        .on_hover_text("Off follows Label Text on the Appearance page")
                        .changed()
                    {
                        change(asks, Change::Label(own.then_some(label_now)));
                    }
                    if let Some(label) = instance.label
                        && let Some(picked) =
                            crate::color::button(ui, ("label", &instance.id), label)
                    {
                        change(asks, Change::Label(Some(picked)));
                    }
                });
                ui.end_row();

                // Its type's own: Icon Colour.
                for color in &instance.colors {
                    let set = |own| Change::Color(color.setting.clone(), own);
                    form::label(ui, color.title.as_str());
                    form::centred_row(ui, |ui| {
                        let mut own = color.own.is_some();
                        if ui
                            .checkbox(&mut own, "Own Colour")
                            .on_hover_text("Off follows the theme")
                            .changed()
                        {
                            let accent = instance.accent.unwrap_or_else(|| drawn_accent(state));
                            change(asks, set(own.then_some(accent)));
                        }
                        if let Some(now) = color.own
                            && let Some(picked) =
                                crate::color::button(ui, (&color.setting, &instance.id), now)
                        {
                            change(asks, set(Some(picked)));
                        }
                    });
                    ui.end_row();
                }
            });
        });
        form::section(ui, "Entrance", |ui| {
            let plays = state.animations && state.motion.appear;
            let (mut entrance, mut easing) = (instance.entrance, instance.easing);
            grid(ui, "entrance", &mut |ui| {
                form::label(ui, "Comes In");
                ui.add_enabled_ui(plays, |ui| {
                    let app = format!("Default ({})", entrance_title(state.motion.entrance));
                    egui::ComboBox::from_id_salt(("entrance", &instance.id))
                        .width(CONTROL_WIDTH)
                        .selected_text(entrance.map_or(app.as_str(), |e| entrance_title(e)))
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            ui.selectable_value(&mut entrance, None, app.as_str());
                            for option in form::a_to_z(Entrance::ALL, |e| entrance_title(*e)) {
                                ui.selectable_value(
                                    &mut entrance,
                                    Some(option),
                                    entrance_title(option),
                                );
                            }
                        });
                });
                ui.end_row();
                form::label(ui, "Easing");
                ui.add_enabled_ui(plays, |ui| {
                    let app = format!("Default ({})", easing_title(state.motion.easing));
                    egui::ComboBox::from_id_salt(("easing", &instance.id))
                        .width(CONTROL_WIDTH)
                        .selected_text(easing.map_or(app.as_str(), |e| easing_title(e)))
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            ui.selectable_value(&mut easing, None, app.as_str());
                            for option in form::a_to_z(Easing::ALL, |e| easing_title(*e)) {
                                ui.selectable_value(
                                    &mut easing,
                                    Some(option),
                                    easing_title(option),
                                );
                            }
                        });
                });
                ui.end_row();
                if !plays {
                    form::row_hint(ui, "Widget Play-In is off on the Appearance page.");
                }
            });
            if (entrance, easing) != (instance.entrance, instance.easing) {
                change(asks, Change::Entrance(entrance, easing));
            }
            let chosen = (
                entrance.unwrap_or(state.motion.entrance),
                easing.unwrap_or(state.motion.easing),
            );
            ui.add_enabled_ui(plays, |ui| {
                let width = ui.available_width();
                self.entrance_preview(ui, width, state, &instance.type_id, chosen);
            });
        });
        // Its own frame line; off follows the theme's hairline.
        form::section(ui, "Outline", |ui| {
            grid(ui, "outline", &mut |ui| {
                form::label(ui, "Colour");
                form::centred_row(ui, |ui| {
                    let mut own = instance.outline.is_some();
                    if ui
                        .checkbox(&mut own, "Own Outline")
                        .on_hover_text("Off draws the theme's thin frame line")
                        .changed()
                    {
                        // Starts in the accent it is drawn in now.
                        let accent = instance.accent.unwrap_or_else(|| drawn_accent(state));
                        change(asks, Change::Outline(own.then(|| Outline::new(accent))));
                    }
                    if let Some(outline) = instance.outline
                        && let Some(color) =
                            crate::color::button(ui, ("outline", &instance.id), outline.color)
                    {
                        change(asks, Change::Outline(Some(Outline { color, ..outline })));
                    }
                });
                ui.end_row();
                if let Some(outline) = instance.outline {
                    form::label(ui, "Thickness");
                    let mut width = outline.width;
                    let slider =
                        form::slider_by(ui, &mut width, 0.0..=OUTLINE_WIDTH_MAX, 0.5, " px");
                    if slider.changed() && width != outline.width {
                        change(asks, Change::Outline(Some(Outline { width, ..outline })));
                    }
                    ui.end_row();

                    form::label(ui, "Opacity");
                    let mut opacity = outline.opacity;
                    let slider = form::slider(ui, &mut opacity, 0..=100, " %");
                    if slider.changed() && opacity != outline.opacity {
                        change(asks, Change::Outline(Some(Outline { opacity, ..outline })));
                    }
                    ui.end_row();
                }
            });
        });
        // Its own font for each role a widget draws in; Default follows
        // the Appearance page's.
        form::section(ui, "Fonts", |ui| {
            grid(ui, "fonts", &mut |ui| {
                for (role, title) in [
                    (Role::WidgetText, "Text"),
                    (Role::WidgetDisplay, "Display"),
                    (Role::WidgetMono, "Mono"),
                ] {
                    form::label(ui, title);
                    let current = instance.fonts.for_role(role).cloned().unwrap_or_default();
                    if let Some(font) = picker.button(
                        ui,
                        (role.as_str(), &instance.id),
                        &current,
                        "the app's font",
                        CONTROL_WIDTH,
                    ) {
                        change(asks, Change::Font(role, font));
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// Asks before Remove; No is the default, as in the widget's menu.
    pub(crate) fn confirm_remove(
        &mut self,
        ctx: &egui::Context,
        state: &State,
        asks: &mut Vec<Ask>,
    ) {
        let Some(id) = self.removing.clone() else {
            return;
        };
        let Some(instance) = state.instances.iter().find(|i| i.id == id) else {
            self.removing = None;
            return;
        };
        let name = self.name(instance);
        let modal = egui::Modal::new(egui::Id::unique("remove widget")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading("Remove Widget");
            ui.add_space(4.0);
            ui.label(format!(
                "Remove {name} from the desktop? Its settings go with it."
            ));
            ui.add_space(form::ROW_GAP);
            let mut answer = None;
            form::centred_row(ui, |ui| {
                let no = form::button(ui, icon::NO, "No");
                if !ui.memory(|m| m.focused().is_some()) {
                    no.request_focus();
                }
                if no.clicked() {
                    answer = Some(false);
                }
                if form::danger_button(ui, icon::YES, "Yes").clicked() {
                    answer = Some(true);
                }
            });
            answer
        });
        match modal.inner {
            Some(true) => {
                asks.push(Ask::Send(Message::Change {
                    id,
                    change: Change::Remove,
                }));
                self.removing = None;
                self.selected = None;
            }
            Some(false) => self.removing = None,
            None if modal.should_close() => self.removing = None,
            None => {}
        }
    }
}

pub(crate) fn entrance_title(entrance: Entrance) -> &'static str {
    match entrance {
        Entrance::None => "None",
        Entrance::SlideLeft => "Slide from Left",
        Entrance::SlideRight => "Slide from Right",
        Entrance::SlideTop => "Slide from Top",
        Entrance::SlideBottom => "Slide from Bottom",
        Entrance::Grow => "Grow",
        Entrance::Appear => "Appear",
        Entrance::Checker => "Checker",
        Entrance::TvHorizontal => "Old TV, Up and Down",
        Entrance::TvVertical => "Old TV, Sideways",
        Entrance::Glitch => "Glitch",
        Entrance::Hologram => "Hologram",
        Entrance::Rain => "Digital Rain",
        Entrance::Pixelate => "Pixelate",
        Entrance::Iris => "Iris",
        Entrance::Blinds => "Blinds",
        Entrance::Wipe => "Wipe",
        Entrance::Random => "Random",
    }
}

pub(crate) fn easing_title(easing: Easing) -> &'static str {
    match easing {
        Easing::Smooth => "Smooth",
        Easing::Steady => "Steady",
        Easing::Braking => "Braking",
        Easing::SpeedingUp => "Speeding Up",
        Easing::Spring => "Spring",
        Easing::Overshoot => "Overshoot",
        Easing::Bounce => "Bounce",
        Easing::Ticking => "Ticking",
    }
}

/// The list of entrances, for every widget's.
pub(crate) fn entrance_box(ui: &mut egui::Ui, salt: &str, now: &mut Entrance) {
    egui::ComboBox::from_id_salt(salt)
        .width(CONTROL_WIDTH)
        .selected_text(entrance_title(*now))
        .show_ui(ui, |ui| {
            crate::form::drag_list(ui);
            for option in form::a_to_z(Entrance::ALL, |e| entrance_title(*e)) {
                ui.selectable_value(now, option, entrance_title(option));
            }
        });
}

/// The same for the easings.
pub(crate) fn easing_box(ui: &mut egui::Ui, salt: &str, now: &mut Easing) {
    egui::ComboBox::from_id_salt(salt)
        .width(CONTROL_WIDTH)
        .selected_text(easing_title(*now))
        .show_ui(ui, |ui| {
            crate::form::drag_list(ui);
            for option in form::a_to_z(Easing::ALL, |e| easing_title(*e)) {
                ui.selectable_value(now, option, easing_title(option));
            }
        });
}

pub(crate) fn background_title(background: Background) -> &'static str {
    match background {
        Background::Solid => "Solid",
        Background::Transparent => "Transparent",
        Background::Image => "Picture",
        Background::Acrylic => "Acrylic",
        Background::Mica => "Mica",
    }
}

/// The main and label text colours `instance` is drawn in now: its own,
/// else the Appearance page's, else Zenith Nova's.
fn drawn_text(state: &State, instance: &InstanceInfo) -> (Rgb, Rgb) {
    let appearance = config::Appearance {
        text_mode: state.text_mode,
        text: state.text,
        label_mode: state.label_mode,
        label: state.label,
        ..Default::default()
    };
    let (text, label) = config::text_colours(&appearance, instance.text, instance.label);
    (
        text.unwrap_or(config::NOVA_TEXT),
        label.unwrap_or(config::NOVA_LABEL),
    )
}

/// The widget selected when the window opens: none. A debug build selects
/// the one `ZENITH_DEBUG_SELECT` names by its id ("clock#1"), so its pane
/// can be looked at without a click.
fn first_selected() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(id) = std::env::var("ZENITH_DEBUG_SELECT") {
        tracing::warn!(target: "activity", "debug: {id} is selected");
        return Some(id);
    }
    None
}

fn z_order_title(z: ZOrder) -> &'static str {
    match z {
        ZOrder::OnDesktop => "On Desktop",
        ZOrder::Normal => "Normal",
        ZOrder::Topmost => "Always on Top",
    }
}

/// The edges a press at `at` takes on the widget drawn at `r` (its grab
/// area, a little larger than the widget).
fn edges_at(r: egui::Rect, at: Pos2) -> Edges {
    Edges {
        left: at.x - r.left() < EDGE,
        right: r.right() - at.x < EDGE,
        top: at.y - r.top() < EDGE,
        bottom: r.bottom() - at.y < EDGE,
    }
}

fn cursor(edges: Edges) -> CursorIcon {
    match (edges.left || edges.right, edges.top || edges.bottom) {
        (false, false) => CursorIcon::Grab,
        (true, false) => CursorIcon::ResizeHorizontal,
        (false, true) => CursorIcon::ResizeVertical,
        (true, true) if edges.left == edges.top => CursorIcon::ResizeNwSe,
        (true, true) => CursorIcon::ResizeNeSw,
    }
}

/// A snapshot's pixels as egui takes them: premultiplied RGBA from
/// premultiplied BGRA.
fn rgba(snapshot: Snapshot) -> Vec<u8> {
    let mut rgba = snapshot.bgra;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    rgba
}

/// The monitors scaled to fit the page and centred in it.
struct View {
    /// The top-left of all the monitors, in physical pixels.
    origin: (i32, i32),
    /// Screen points per physical pixel.
    scale: f32,
    /// Where `origin` is drawn.
    at: Pos2,
}

impl View {
    fn fit(monitors: &[zenith_core::ipc::Monitor], into: egui::Rect) -> Self {
        let left = monitors.iter().map(|m| m.work.left).min().unwrap_or(0);
        let top = monitors.iter().map(|m| m.work.top).min().unwrap_or(0);
        let right = monitors.iter().map(|m| m.work.right).max().unwrap_or(1);
        let bottom = monitors.iter().map(|m| m.work.bottom).max().unwrap_or(1);
        let (w, h) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
        let room = into.shrink(12.0);
        let scale = (room.width() / w).min(room.height() / h).max(0.01);
        // Centred across, and at the top, level with the pane beside it.
        let at = egui::pos2(room.center().x - w * scale / 2.0, into.top());
        Self {
            origin: (left, top),
            scale,
            at,
        }
    }

    fn screen(&self, r: Rect) -> egui::Rect {
        let point = |x: i32, y: i32| {
            self.at + Vec2::new((x - self.origin.0) as f32, (y - self.origin.1) as f32) * self.scale
        };
        egui::Rect::from_min_max(point(r.left, r.top), point(r.right, r.bottom))
    }
}

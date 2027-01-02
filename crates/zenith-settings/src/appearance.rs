//! The Appearance page (docs/specs/settings-app.md §4.4): the accent, fixed
//! or Windows', the secondary colour, worked out from the accent or picked,
//! widgets' main and label text colours,
//! the background and opacity of every widget that doesn't set
//! its own, what acrylic and Mica blur, and the app theme. Each change goes to Zenith at once, which
//! applies it on the desktop and saves it.

use eframe::egui::{self, Color32, RichText, Vec2};
use zenith_core::config::{
    self, AccentMode, AppTheme, Backdrop, BackdropArea, Background, Harmony, LabelMode, OPACITY,
    Rgb, SecondaryMode, TextMode, WidgetIcons,
};
use zenith_core::filler::Filler;
use zenith_core::fonts::{EmojiStyle, Role};
use zenith_core::ipc::{AppearanceChange, FontsChange, State};
use zenith_core::shape::Shape;

use crate::color;
use crate::desktop::{DesktopPage, background_title};
use crate::fonts::{FontPicker, default_name};
use crate::form::{self, Column, card, icon};

/// How wide the page's dropdowns are, and its font pickers.
const CONTROL_WIDTH: f32 = 200.0;
const FONT_WIDTH: f32 = 230.0;
const PREVIEW_WIDTH: f32 = 300.0;

/// Draws the page from `state`; what the user changed goes in `asks`.
/// `picking`: the Open dialog is up. True when the user asked to choose a
/// backdrop picture.
pub fn ui(
    ui: &mut egui::Ui,
    state: &State,
    desktop: &mut DesktopPage,
    picking: bool,
    asks: &mut Vec<AppearanceChange>,
    picker: &mut FontPicker,
    font_asks: &mut Vec<FontsChange>,
) -> bool {
    let mut pick = false;
    // The full width of the panel, not the widest row's: the picture's name
    // truncates at the window's edge instead of under the scroll bar.
    crate::form::scroll(
        ui,
        egui::ScrollArea::vertical().auto_shrink([false, true]),
        |ui| {
            card(ui, "Accent", |ui| {
                form::field_grid(ui, "accent", form::LABEL_WIDTH, |ui| {
                    let mut mode = state.accent_mode;
                    form::label(ui, "Colour From");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut mode, AccentMode::Fixed, "Fixed");
                        ui.radio_value(&mut mode, AccentMode::Windows, "Follow Windows");
                        ui.radio_value(&mut mode, AccentMode::Backdrop, "From Backdrop")
                            .on_hover_text(
                                "The main colour of your backdrop picture, or of Windows' wallpaper without one",
                            );
                        if mode == AccentMode::Backdrop {
                            match state.found {
                                Some(found) => {
                                    swatch(ui, found.accent).on_hover_text(found.accent.hex());
                                }
                                None => form::hint(
                                    ui,
                                    "No strong colour found in the picture; the fixed one is used",
                                ),
                            }
                        }
                        if mode == AccentMode::Windows {
                            match state.windows_accent {
                                Some(windows) => {
                                    swatch(ui, windows).on_hover_text(windows.hex());
                                }
                                None => form::hint(
                                    ui,
                                    "Windows gives no accent colour; the fixed one is used",
                                ),
                            }
                        }
                    });
                    ui.end_row();
                    if mode != state.accent_mode {
                        asks.push(AppearanceChange::AccentMode(mode));
                    }
                });
                // The fixed colour is kept, and chosen here, whichever mode
                // is on.
                form::tall_row(ui, "Fixed Colour", form::SUB_INDENT, |ui| {
                    ui.add_enabled_ui(state.accent_mode == AccentMode::Fixed, |ui| {
                        if let Some(rgb) =
                            color::picker(ui, ui.scope_id().with("accent"), state.accent)
                        {
                            asks.push(AppearanceChange::Accent(rgb));
                        }
                    });
                });
            });
            card(ui, "Secondary", |ui| {
                form::hint(
                    ui,
                    "The second colour of charts and figures, beside the accent.",
                );
                let mut mode = state.secondary_mode;
                let auto = drawn_secondary(state, None, SecondaryMode::Auto);
                if state.accent_mode == AccentMode::Backdrop {
                    form::hint(
                        ui,
                        "Auto takes the picture's second colour; the harmony is for a picture with only one.",
                    );
                }
                form::field_grid(ui, "secondary", form::LABEL_WIDTH, |ui| {
                    form::label(ui, "Colour From");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut mode, SecondaryMode::Auto, "Auto");
                        ui.radio_value(&mut mode, SecondaryMode::Custom, "Custom");
                    });
                    ui.end_row();
                    form::sub_label(ui, "Harmony");
                    ui.add_enabled_ui(state.secondary_mode == SecondaryMode::Auto, |ui| {
                        form::centred_row(ui, |ui| {
                            let mut harmony = state.harmony;
                            egui::ComboBox::from_id_salt("harmony")
                                .width(CONTROL_WIDTH)
                                .selected_text(harmony_title(harmony))
                                .show_ui(ui, |ui| {
                                    crate::form::drag_list(ui);
                                    for option in form::a_to_z(Harmony::ALL, |h| harmony_title(*h))
                                    {
                                        ui.selectable_value(
                                            &mut harmony,
                                            option,
                                            harmony_title(option),
                                        )
                                        .on_hover_text(harmony_hint(option));
                                    }
                                });
                            if harmony != state.harmony {
                                asks.push(AppearanceChange::Harmony(harmony));
                            }
                            swatch(ui, auto).on_hover_text(auto.hex());
                        });
                    });
                    ui.end_row();
                    form::sub_label(ui, "Custom Colour");
                    ui.add_enabled_ui(state.secondary_mode == SecondaryMode::Custom, |ui| {
                        if let Some(rgb) = color::button(ui, "secondary", state.secondary) {
                            asks.push(AppearanceChange::Secondary(rgb));
                        }
                    });
                    ui.end_row();
                });
                if mode != state.secondary_mode {
                    asks.push(AppearanceChange::SecondaryMode(mode));
                }
            });
            card(ui, "Text", |ui| {
                form::hint(
                    ui,
                    "Main text is values and figures; label text is units, captions and names. Text drawn in the accent keeps it.",
                );
                let mut text_mode = state.text_mode;
                let mut label_mode = state.label_mode;
                form::field_grid(ui, "text colours", form::LABEL_WIDTH, |ui| {
                    form::label(ui, "Main Text");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut text_mode, TextMode::Theme, "Theme");
                        ui.radio_value(&mut text_mode, TextMode::Custom, "Custom");
                        ui.add_enabled_ui(state.text_mode == TextMode::Custom, |ui| {
                            if let Some(rgb) = color::button(ui, "main text", state.text) {
                                asks.push(AppearanceChange::Text(rgb));
                            }
                        });
                    });
                    ui.end_row();
                    form::label(ui, "Label Text");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut label_mode, LabelMode::Auto, "Auto")
                            .on_hover_text("The main text colour, dimmed");
                        ui.radio_value(&mut label_mode, LabelMode::Theme, "Theme");
                        ui.radio_value(&mut label_mode, LabelMode::Custom, "Custom");
                        ui.add_enabled_ui(state.label_mode == LabelMode::Custom, |ui| {
                            if let Some(rgb) = color::button(ui, "label text", state.label) {
                                asks.push(AppearanceChange::Label(rgb));
                            }
                        });
                    });
                    ui.end_row();
                });
                if text_mode != state.text_mode {
                    asks.push(AppearanceChange::TextMode(text_mode));
                }
                if label_mode != state.label_mode {
                    asks.push(AppearanceChange::LabelMode(label_mode));
                }
            });
            card(ui, "Widgets", |ui| {
                form::hint(
                    ui,
                    "For every widget that doesn't set its own on the Desktop page.",
                );
                form::field_grid(ui, "widget defaults", form::LABEL_WIDTH, |ui| {
                    form::label(ui, "Background");
                    let mut background = state.background;
                    egui::ComboBox::from_id_salt("default background")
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
                    if background != state.background {
                        asks.push(AppearanceChange::Background(background));
                    }
                    ui.end_row();
                    form::label(ui, "Opacity");
                    let mut opacity = state.opacity;
                    let slider = form::slider(ui, &mut opacity, OPACITY, " %");
                    if slider.changed() && opacity != state.opacity {
                        asks.push(AppearanceChange::Opacity(opacity));
                    }
                    ui.end_row();
                    form::label(ui, "Widget Icons");
                    let mut look = state.widget_icons;
                    egui::ComboBox::from_id_salt("widget icons")
                        .width(CONTROL_WIDTH)
                        .selected_text(icons_title(look))
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            for option in form::a_to_z(WidgetIcons::ALL, |look| icons_title(*look))
                            {
                                ui.selectable_value(&mut look, option, icons_title(option))
                                    .on_hover_text(icons_hint(option));
                            }
                        });
                    if look != state.widget_icons {
                        asks.push(AppearanceChange::WidgetIcons(look));
                    }
                    ui.end_row();
                    form::row_hint(
                        ui,
                        "How the icons on every widget are drawn. Whether a widget shows its icon, and in which colour, is on the Desktop page.",
                    );
                    form::label(ui, "Widget Shape");
                    let mut shape = state.panel_shape;
                    let named =
                        |shape: Option<Shape>| shape.map_or("Each Skin's Own", Shape::title);
                    egui::ComboBox::from_id_salt("widget shape")
                        .width(CONTROL_WIDTH)
                        .selected_text(named(shape))
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            let all = form::a_to_z(Shape::ALL, |shape| shape.title());
                            let all = all.into_iter().map(Some);
                            for option in std::iter::once(None).chain(all) {
                                ui.selectable_value(&mut shape, option, named(option));
                            }
                        });
                    if shape != state.panel_shape {
                        asks.push(AppearanceChange::PanelShape(shape));
                    }
                    ui.end_row();
                    form::label(ui, "Edge Filler");
                    let mut filler = state.edge_filler;
                    egui::ComboBox::from_id_salt("edge filler")
                        .width(CONTROL_WIDTH)
                        .selected_text(filler.title())
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            let others = Filler::ALL.into_iter().filter(|f| *f != Filler::None);
                            let others = form::a_to_z(others, |filler| filler.title());
                            for option in std::iter::once(Filler::None).chain(others) {
                                ui.selectable_value(&mut filler, option, option.title());
                            }
                        });
                    if filler != state.edge_filler {
                        asks.push(AppearanceChange::EdgeFiller(filler));
                    }
                    ui.end_row();
                    form::row_hint(
                        ui,
                        "A faint drawing in the empty room a shape leaves at a widget's edge. A rounded rectangle has no such room. A widget can have its own, or none, in its Panel Shape settings on the Desktop page.",
                    );
                    form::row_hint(
                        ui,
                        "The panel of every widget, with its content set out to follow it. A widget with a shape of its own on the Desktop page keeps that. Another shape is another size.",
                    );
                });
            });
            card(ui, "Backdrop", |ui| {
                form::hint(
                    ui,
                    "What acrylic and Mica blur. My Picture also fills the desktop; Windows' own wallpaper is never changed.",
                );
                let mut backdrop = state.backdrop;
                let mut behind = state.backdrop_behind_icons;
                let mut area = state.backdrop_area;
                let mine = state.backdrop == Backdrop::Picture;
                form::field_grid(ui, "backdrop", form::LABEL_WIDTH, |ui| {
                    form::label(ui, "Picture From");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut backdrop, Backdrop::Windows, "Windows' Wallpaper");
                        ui.radio_value(&mut backdrop, Backdrop::Picture, "My Picture");
                    });
                    ui.end_row();
                    form::sub_label(ui, "My Picture");
                    form::centred_row(ui, |ui| {
                        if ui
                            .add_enabled(
                                !picking,
                                form::button_of(ui, icon::PICTURE, "Choose Picture…"),
                            )
                            .clicked()
                        {
                            pick = true;
                        }
                        match state.backdrop_picture.as_deref() {
                            Some(picture) => {
                                let name = picture.rsplit(['/', '\\']).next().unwrap_or(picture);
                                ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
                            }
                            None => {
                                ui.weak("No picture yet");
                            }
                        }
                    });
                    ui.end_row();
                    // Where the picture across the desktop sits.
                    form::sub_label(ui, "Desktop Icons");
                    ui.add_enabled_ui(mine, |ui| {
                        form::options(ui, |ui| {
                            ui.radio_value(&mut behind, false, "In Front of Icons");
                            ui.radio_value(&mut behind, true, "Behind Icons");
                        });
                    });
                    ui.end_row();
                    // How much of each monitor the picture fills.
                    form::sub_label(ui, "Fills");
                    ui.add_enabled_ui(mine, |ui| {
                        form::options(ui, |ui| {
                            ui.radio_value(&mut area, BackdropArea::Work, "Work Area")
                                .on_hover_text("Stops at a taskbar that keeps its own space, as a maximised window does");
                            ui.radio_value(&mut area, BackdropArea::Screen, "Whole Screen")
                                .on_hover_text("Runs under the taskbar");
                        });
                    });
                    ui.end_row();
                });
                if behind != state.backdrop_behind_icons {
                    asks.push(AppearanceChange::BackdropBehindIcons(behind));
                }
                if area != state.backdrop_area {
                    asks.push(AppearanceChange::BackdropArea(area));
                }
                if let Some(note) = &state.backdrop_note {
                    ui.colored_label(ui.visuals().error_fg_color, note);
                }
                if backdrop != state.backdrop {
                    // My Picture with no picture yet asks for one first; Zenith
                    // turns it on once the picture is in.
                    if backdrop == Backdrop::Picture && state.backdrop_picture.is_none() {
                        pick = !picking;
                    } else {
                        asks.push(AppearanceChange::Backdrop(backdrop));
                    }
                }
            });
            card(ui, "Animations", |ui| {
                let (mut all, mut motion) = (state.animations, state.motion);
                form::field_grid(ui, "animations", form::LABEL_WIDTH, |ui| {
                    form::control_row(ui, |ui| {
                        ui.checkbox(&mut all, "Animation Effects");
                    });
                    form::row_hint(
                        ui,
                        "Everything that moves. Windows' own Animation Effects setting also turns it all off.",
                    );
                    for (on, name, hint) in [
                        (
                            &mut motion.meters,
                            "Meter Movement",
                            "Bars, rings and dials glide to a new value instead of jumping.",
                        ),
                        (
                            &mut motion.appear,
                            "Widget Play-In",
                            "When a widget appears it comes in as chosen below, its numbers count up and its brackets draw in.",
                        ),
                        (
                            &mut motion.shapes,
                            "Spinning Shapes",
                            "Outline shapes keep turning. Off, they stand still and cost nothing.",
                        ),
                        (
                            &mut motion.code,
                            "Scrolling Code",
                            "Code Scrollers glide and type. Off, they turn a page every few seconds.",
                        ),
                        (
                            &mut motion.effects,
                            "Scanline and Effects",
                            "The line that crosses a widget when its value changes, and a skin's other short effects.",
                        ),
                    ] {
                        form::control_row(ui, |ui| {
                            ui.add_enabled(all, egui::Checkbox::new(on, name));
                        });
                        form::row_hint(ui, hint);
                    }
                    let plays = all && motion.appear;
                    form::label(ui, "Entrance");
                    ui.add_enabled_ui(plays, |ui| {
                        crate::desktop::entrance_box(ui, "entrance", &mut motion.entrance);
                    });
                    ui.end_row();
                    form::label(ui, "Easing");
                    ui.add_enabled_ui(plays, |ui| {
                        crate::desktop::easing_box(ui, "easing", &mut motion.easing);
                    });
                    ui.end_row();
                    form::row_hint(
                        ui,
                        "How widgets come in when Zenith starts and when they are added or shown. Hidden or removed, they go the same way backwards. A widget can have its own on the Desktop page.",
                    );
                    form::control_row(ui, |ui| {
                        ui.add_enabled(
                            plays,
                            egui::Checkbox::new(&mut motion.in_turn, "One After Another"),
                        );
                    });
                    form::row_hint(ui, "Widgets that come together start a moment apart.");
                });
                form::tall_row(ui, "Preview", 0.0, |ui| {
                    ui.add_enabled_ui(all && motion.appear, |ui| {
                        // The first type there is a picture of: what it
                        // shows matters less than that it is the same one.
                        let type_id = state.types.first().map_or("", |t| t.id.as_str());
                        let chosen = (motion.entrance, motion.easing);
                        desktop.entrance_preview(ui, PREVIEW_WIDTH, state, type_id, chosen);
                    });
                });
                if (all, motion) != (state.animations, state.motion) {
                    asks.push(AppearanceChange::Animations(all, motion));
                }
            });
            card(ui, "App Theme", |ui| {
                let mut theme = state.theme;
                form::field_grid(ui, "app theme", form::LABEL_WIDTH, |ui| {
                    form::label(ui, "Theme");
                    form::options(ui, |ui| {
                        ui.radio_value(&mut theme, AppTheme::Dark, "Dark");
                        ui.radio_value(&mut theme, AppTheme::Light, "Light");
                        ui.radio_value(&mut theme, AppTheme::System, "System");
                    });
                    ui.end_row();
                    form::row_hint(
                        ui,
                        "Zenith's menus and this window; widgets keep their skin's colours.",
                    );
                });
                if theme != state.theme {
                    asks.push(AppearanceChange::Theme(theme));
                }
            });
            card(ui, "Fonts", |ui| {
                let columns = [
                    Column {
                        name: "Role",
                        width: 170.0,
                    },
                    Column {
                        name: "Font",
                        width: FONT_WIDTH + 24.0,
                    },
                    Column {
                        name: "Used For",
                        width: 0.0,
                    },
                ];
                let roles = Role::ALL;
                form::table(
                    ui,
                    &columns,
                    roles.len() + 1,
                    form::INPUT_ROW_HEIGHT,
                    "",
                    |ui, row, column| match (roles.get(row), column) {
                        (Some(role), 0) => {
                            ui.label(role_title(*role));
                        }
                        (Some(role), 1) => {
                            let current = state.fonts.chosen(*role);
                            if let Some(font) = picker.button(
                                ui,
                                role.as_str(),
                                current,
                                default_name(*role),
                                FONT_WIDTH,
                            ) {
                                font_asks.push(FontsChange::Role(*role, font));
                            }
                        }
                        (Some(role), _) => {
                            ui.add(
                                egui::Label::new(RichText::new(role_hint(*role)).weak()).truncate(),
                            )
                            .on_hover_text(role_hint(*role));
                        }
                        (None, 0) => {
                            ui.label("Emoji");
                        }
                        (None, 1) => {
                            let mut emoji = state.fonts.emoji;
                            egui::ComboBox::from_id_salt("emoji style")
                                .width(FONT_WIDTH)
                                .selected_text(emoji_title(emoji))
                                .show_ui(ui, |ui| {
                                    crate::form::drag_list(ui);
                                    for style in
                                        form::a_to_z(EmojiStyle::ALL, |style| emoji_title(*style))
                                    {
                                        ui.selectable_value(&mut emoji, style, emoji_title(style));
                                    }
                                });
                            if emoji != state.fonts.emoji {
                                font_asks.push(FontsChange::Emoji(emoji));
                            }
                        }
                        (None, _) => {
                            ui.weak("Emoji inside any text");
                        }
                    },
                );
                ui.add_space(form::PANE_GAP);
                let mut mine = state.fonts.use_my_fonts_in_every_skin;
                if ui
                    .checkbox(&mut mine, "Use My Fonts in Every Skin")
                    .on_hover_text("Off lets a skin's own fonts win over the ones chosen here")
                    .changed()
                {
                    font_asks.push(FontsChange::UseMyFontsInEverySkin(mine));
                }
            });
        },
    );
    pick
}

/// The accent widgets without their own are drawn in: Windows' in Follow
/// Windows when it gives one, else the fixed one.
pub(crate) fn drawn_accent(state: &State) -> Rgb {
    let followed = match state.accent_mode {
        AccentMode::Fixed => None,
        AccentMode::Windows => state.windows_accent,
        AccentMode::Backdrop => state.found.map(|found| found.accent),
    };
    followed.unwrap_or(state.accent)
}

/// The secondary colour an instance without its own is drawn in, beside
/// its `own` accent or the Appearance page's.
pub(crate) fn drawn_secondary(state: &State, own: Option<Rgb>, mode: SecondaryMode) -> Rgb {
    let look = config::Appearance {
        accent_mode: state.accent_mode,
        secondary_mode: mode,
        found: state.found,
        ..config::Appearance::default()
    };
    let beside = look.found_second().filter(|_| own.is_none());
    beside.unwrap_or_else(|| {
        let accent = own.unwrap_or_else(|| drawn_accent(state));
        config::secondary(mode, state.harmony, state.secondary, accent)
    })
}

fn role_title(role: Role) -> &'static str {
    match role {
        Role::Settings => "Settings",
        Role::WidgetText => "Widget Text",
        Role::WidgetDisplay => "Widget Display",
        Role::WidgetMono => "Widget Mono",
        Role::DockLabels => "Dock Labels",
    }
}

fn role_hint(role: Role) -> &'static str {
    match role {
        Role::Settings => "This window",
        Role::WidgetText => "Labels and body text in widgets",
        Role::WidgetDisplay => "Large numerals and titles",
        Role::WidgetMono => "Tables, logs and addresses",
        Role::DockLabels => "The dock's labels, when the dock arrives; Default follows Widget Text",
    }
}

fn emoji_title(style: EmojiStyle) -> &'static str {
    match style {
        EmojiStyle::NotoColor => "Noto Color Emoji",
        EmojiStyle::Twemoji => "Twemoji",
        EmojiStyle::Plain => "Plain (Single Colour)",
    }
}

fn icons_title(look: WidgetIcons) -> &'static str {
    match look {
        WidgetIcons::Simple => "Simple",
        WidgetIcons::Detailed => "Detailed",
        WidgetIcons::Shaded => "Shaded",
        WidgetIcons::Neon => "Neon",
        WidgetIcons::Hologram => "Hologram",
        WidgetIcons::Duotone => "Duotone",
        WidgetIcons::Glass => "Glass",
        WidgetIcons::Metal => "Metal",
        WidgetIcons::Mono => "Monochrome",
    }
}

fn icons_hint(look: WidgetIcons) -> &'static str {
    match look {
        WidgetIcons::Simple => "Thin lines",
        WidgetIcons::Detailed => "More of each thing, over a soft fill",
        WidgetIcons::Shaded => "Solid, lit from the top left",
        WidgetIcons::Neon => "Glowing tubes in the accent",
        WidgetIcons::Hologram => "The accent fading into the secondary colour, with scan lines",
        WidgetIcons::Duotone => "The body in the secondary colour, its parts in the accent",
        WidgetIcons::Glass => "A tinted pane with a bright rim",
        WidgetIcons::Metal => "Brushed steel, whatever the accent",
        WidgetIcons::Mono => "One solid colour, with the parts cut out",
    }
}

fn harmony_title(harmony: Harmony) -> &'static str {
    match harmony {
        Harmony::Nova => "Nova's Offset",
        Harmony::Complementary => "Complementary",
        Harmony::Split => "Split-Complementary",
        Harmony::Triadic => "Triadic",
        Harmony::Analogous => "Analogous",
    }
}

fn harmony_hint(harmony: Harmony) -> &'static str {
    match harmony {
        Harmony::Nova => "The step from Nova's cyan to its violet",
        Harmony::Complementary => "The opposite colour",
        Harmony::Split => "Beside the opposite colour",
        Harmony::Triadic => "A third of the way round",
        Harmony::Analogous => "A neighbouring colour",
    }
}

/// A colour shown, not chosen.
fn swatch(ui: &mut egui::Ui, Rgb(r, g, b): Rgb) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(28.0, ui.spacing().interact_size.y - 4.0),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, 3.0, Color32::from_rgb(r, g, b));
    response
}

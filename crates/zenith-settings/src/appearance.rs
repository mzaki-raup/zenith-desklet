//! The Appearance page (docs/specs/settings-app.md §4.4): the accent, fixed
//! or Windows', the secondary colour, worked out from the accent or picked,
//! widgets' main and label text colours,
//! the background and opacity of every widget that doesn't set
//! its own, what acrylic and Mica blur, and the app theme. Each change goes to Zenith at once, which
//! applies it on the desktop and saves it.

use eframe::egui::{self, Color32, RichText, Vec2};
use zenith_core::config::{
    self, AccentMode, AppTheme, Backdrop, BackdropArea, Background, Harmony, LabelMode, OPACITY,
    Rgb, SecondaryMode, TextMode,
};
use zenith_core::fonts::{EmojiStyle, Role};
use zenith_core::ipc::{AppearanceChange, FontsChange, State};

use crate::color;
use crate::desktop::background_title;
use crate::fonts::{FontPicker, default_name};
use crate::form::card;

/// Draws the page from `state`; what the user changed goes in `asks`.
/// `picking`: the Open dialog is up. True when the user asked to choose a
/// backdrop picture.
pub fn ui(
    ui: &mut egui::Ui,
    state: &State,
    picking: bool,
    asks: &mut Vec<AppearanceChange>,
    picker: &mut FontPicker,
    font_asks: &mut Vec<FontsChange>,
) -> bool {
    let mut pick = false;
    // The full width of the panel, not the widest row's: the picture's name
    // truncates at the window's edge instead of under the scroll bar.
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            card(ui, "Accent", |ui| {
            let mut mode = state.accent_mode;
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y);
                ui.radio_value(&mut mode, AccentMode::Fixed, "Fixed");
                ui.radio_value(&mut mode, AccentMode::Windows, "Follow Windows");
                if mode == AccentMode::Windows {
                    match state.windows_accent {
                        Some(Rgb(r, g, b)) => {
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(28.0, ui.spacing().interact_size.y - 4.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, 3.0, Color32::from_rgb(r, g, b));
                        }
                        None => {
                            ui.weak("Windows gives no accent colour; the fixed one is used");
                        }
                    }
                }
            });
            if mode != state.accent_mode {
                asks.push(AppearanceChange::AccentMode(mode));
            }
            // The fixed colour is kept, and chosen here, whichever mode is on.
            ui.add_enabled_ui(state.accent_mode == AccentMode::Fixed, |ui| {
                if let Some(rgb) = color::picker(ui, ui.scope_id().with("accent"), state.accent) {
                    asks.push(AppearanceChange::Accent(rgb));
                }
            });

            });
            let height = ui.spacing().interact_size.y;
            card(ui, "Secondary", |ui| {
            ui.weak("The second colour of charts and figures, beside the accent.");
            let mut mode = state.secondary_mode;
            let auto = config::secondary(
                SecondaryMode::Auto,
                state.harmony,
                state.secondary,
                drawn_accent(state),
            );
            ui.horizontal(|ui| {
                ui.set_min_height(height);
                ui.radio_value(&mut mode, SecondaryMode::Auto, "Auto");
                ui.add_enabled_ui(state.secondary_mode == SecondaryMode::Auto, |ui| {
                    let mut harmony = state.harmony;
                    egui::ComboBox::from_id_salt("harmony")
                        .width(170.0)
                        .selected_text(harmony_title(harmony))
                        .show_ui(ui, |ui| {
                            for option in Harmony::ALL {
                                ui.selectable_value(&mut harmony, option, harmony_title(option))
                                    .on_hover_text(harmony_hint(option));
                            }
                        });
                    if harmony != state.harmony {
                        asks.push(AppearanceChange::Harmony(harmony));
                    }
                    swatch(ui, auto).on_hover_text(auto.hex());
                });
            });
            ui.horizontal(|ui| {
                ui.set_min_height(height);
                ui.radio_value(&mut mode, SecondaryMode::Custom, "Custom");
                ui.add_enabled_ui(state.secondary_mode == SecondaryMode::Custom, |ui| {
                    if let Some(rgb) = color::button(ui, "secondary", state.secondary) {
                        asks.push(AppearanceChange::Secondary(rgb));
                    }
                });
            });
            if mode != state.secondary_mode {
                asks.push(AppearanceChange::SecondaryMode(mode));
            }

            });
            card(ui, "Text", |ui| {
            ui.weak(
                "Main text is values and figures; label text is units, captions and names. Text drawn in the accent keeps it.",
            );
            let mut text_mode = state.text_mode;
            let mut label_mode = state.label_mode;
            egui::Grid::new("text colours")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Main Text");
                    ui.horizontal(|ui| {
                        ui.set_min_height(height);
                        ui.radio_value(&mut text_mode, TextMode::Theme, "Theme");
                        ui.radio_value(&mut text_mode, TextMode::Custom, "Custom");
                        ui.add_enabled_ui(state.text_mode == TextMode::Custom, |ui| {
                            if let Some(rgb) = color::button(ui, "main text", state.text) {
                                asks.push(AppearanceChange::Text(rgb));
                            }
                        });
                    });
                    ui.end_row();
                    ui.label("Label Text");
                    ui.horizontal(|ui| {
                        ui.set_min_height(height);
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
            ui.weak("For every widget that doesn't set its own on the Desktop page.");
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y);
                ui.label("Background");
                let mut background = state.background;
                egui::ComboBox::from_id_salt("default background")
                    .selected_text(background_title(background))
                    .show_ui(ui, |ui| {
                        for option in Background::ALL {
                            ui.selectable_value(&mut background, option, background_title(option));
                        }
                    });
                if background != state.background {
                    asks.push(AppearanceChange::Background(background));
                }
                ui.separator();
                ui.label("Opacity");
                let mut opacity = state.opacity;
                let slider = ui.add(egui::Slider::new(&mut opacity, OPACITY).suffix(" %"));
                if slider.changed() && opacity != state.opacity {
                    asks.push(AppearanceChange::Opacity(opacity));
                }
            });

            });
            card(ui, "Backdrop", |ui| {
            ui.weak(
                "What acrylic and Mica blur. My Picture also fills the desktop; Windows' own wallpaper is never changed.",
            );
            let mut backdrop = state.backdrop;
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y);
                ui.radio_value(&mut backdrop, Backdrop::Windows, "Windows' Wallpaper");
                ui.radio_value(&mut backdrop, Backdrop::Picture, "My Picture");
                ui.separator();
                if ui
                    .add_enabled(!picking, egui::Button::new("Choose Picture…"))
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
            // Where the picture across the desktop sits.
            let mut behind = state.backdrop_behind_icons;
            ui.add_enabled_ui(state.backdrop == Backdrop::Picture, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(ui.spacing().interact_size.y);
                    ui.radio_value(&mut behind, false, "In Front of Icons");
                    ui.radio_value(&mut behind, true, "Behind Icons");
                });
            });
            if behind != state.backdrop_behind_icons {
                asks.push(AppearanceChange::BackdropBehindIcons(behind));
            }
            // How much of each monitor the picture fills.
            let mut area = state.backdrop_area;
            ui.add_enabled_ui(state.backdrop == Backdrop::Picture, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(ui.spacing().interact_size.y);
                    ui.radio_value(&mut area, BackdropArea::Work, "Fill Work Area")
                        .on_hover_text("Stops at a taskbar that keeps its own space, as a maximised window does");
                    ui.radio_value(&mut area, BackdropArea::Screen, "Fill Whole Screen")
                        .on_hover_text("Runs under the taskbar");
                });
            });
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
            card(ui, "App Theme", |ui| {
            let mut theme = state.theme;
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y);
                ui.radio_value(&mut theme, AppTheme::Dark, "Dark");
                ui.radio_value(&mut theme, AppTheme::Light, "Light");
                ui.radio_value(&mut theme, AppTheme::System, "System");
            });
            ui.weak("Zenith's menus and this window; widgets keep their skin's colours.");
            if theme != state.theme {
                asks.push(AppearanceChange::Theme(theme));
            }

            });
            card(ui, "Fonts", |ui| {
            egui::Grid::new("fonts")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for role in Role::ALL {
                        ui.label(role_title(role));
                        let current = state.fonts.chosen(role);
                        if let Some(font) =
                            picker.button(ui, role.as_str(), current, default_name(role), 230.0)
                        {
                            font_asks.push(FontsChange::Role(role, font));
                        }
                        ui.weak(role_hint(role));
                        ui.end_row();
                    }
                    ui.label("Emoji");
                    let mut emoji = state.fonts.emoji;
                    egui::ComboBox::from_id_salt("emoji style")
                        .width(230.0)
                        .selected_text(emoji_title(emoji))
                        .show_ui(ui, |ui| {
                            for style in EmojiStyle::ALL {
                                ui.selectable_value(&mut emoji, style, emoji_title(style));
                            }
                        });
                    if emoji != state.fonts.emoji {
                        font_asks.push(FontsChange::Emoji(emoji));
                    }
                    ui.weak("Emoji inside any text");
                    ui.end_row();
                });
            let mut mine = state.fonts.use_my_fonts_in_every_skin;
            if ui
                .checkbox(&mut mine, "Use My Fonts in Every Skin")
                .on_hover_text("Off lets a skin's own fonts win over the ones chosen here")
                .changed()
            {
                font_asks.push(FontsChange::UseMyFontsInEverySkin(mine));
            }
            });
        });
    pick
}

/// The accent widgets without their own are drawn in: Windows' in Follow
/// Windows when it gives one, else the fixed one.
pub(crate) fn drawn_accent(state: &State) -> Rgb {
    match (state.accent_mode, state.windows_accent) {
        (AccentMode::Windows, Some(windows)) => windows,
        _ => state.accent,
    }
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

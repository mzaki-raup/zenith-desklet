//! How the window looks: its colours from the theme tokens (dark or light
//! Zenith Nova), and its text in the Settings font role
//! (docs/specs/settings-app.md §3, DESIGN §13.2).

use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Stroke, Theme};
use zenith_core::config::AppTheme;
use zenith_core::fonts::{Bundled, FontId, Role};
use zenith_render::text::bundled_bytes;

use crate::LocateFont;

/// The font the window's text is drawn in: the user's choice for the
/// Settings role if it is installed, else the role's defaults, the first
/// that is (DESIGN §13.2). A name and the file's bytes. Reads one font
/// file, so it runs before the window opens.
pub fn settings_font(choice: &FontId, locate: &LocateFont) -> (String, Vec<u8>) {
    let chosen = std::iter::once(choice.clone()).filter(|id| *id != FontId::Default);
    let defaults = Role::Settings.defaults().iter().map(|d| FontId::from(*d));
    for id in chosen.chain(defaults) {
        match &id {
            FontId::Bundled(b) => return (b.name().to_string(), bundled_bytes(*b).to_vec()),
            FontId::System(family) => {
                let read = locate(family)
                    .into_iter()
                    .find_map(|file| std::fs::read(file).ok());
                if let Some(bytes) = read {
                    return (family.clone(), bytes);
                }
                if *choice == id {
                    tracing::warn!(
                        target: "render",
                        "settings: font {id} isn't installed on this PC; using the default"
                    );
                }
            }
            FontId::Skin(_) | FontId::Default => {}
        }
    }
    // The defaults end in a bundled font, so this is not reached.
    let mono = Bundled::JetBrainsMonoNf;
    (mono.name().to_string(), bundled_bytes(mono).to_vec())
}

/// Gives egui the window's fonts and both palettes.
pub fn install(ctx: &egui::Context, font: (String, Vec<u8>)) {
    let (name, bytes) = font;
    let mono = Bundled::JetBrainsMonoNf;
    let mut fonts = FontDefinitions::empty();
    fonts
        .font_data
        .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
    fonts.font_data.insert(
        mono.name().into(),
        Arc::new(FontData::from_static(bundled_bytes(mono))),
    );
    // The mono font fills in glyphs the text font lacks, as it does for
    // widgets.
    fonts
        .families
        .insert(FontFamily::Proportional, vec![name, mono.name().into()]);
    fonts
        .families
        .insert(FontFamily::Monospace, vec![mono.name().into()]);
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(Theme::Dark, visuals(&zenith_render::Theme::nova(), true));
    ctx.set_visuals_of(
        Theme::Light,
        visuals(&zenith_render::Theme::nova_light(), false),
    );
    // After the palettes: part of the spacing lives in the visuals.
    ctx.all_styles_mut(crate::form::style);
}

/// Switches the window to `theme`; System follows Windows' app mode, live.
pub fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    ctx.set_theme(match theme {
        AppTheme::Dark => egui::ThemePreference::Dark,
        AppTheme::Light => egui::ThemePreference::Light,
        AppTheme::System => egui::ThemePreference::System,
    });
}

/// egui's look, every colour from a token of `theme`.
fn visuals(theme: &zenith_render::Theme, dark: bool) -> egui::Visuals {
    let bg = opaque(theme.bg);
    let line = color(theme.panel_line);
    let text = color(theme.text);
    let accent = color(theme.accent);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = bg;
    v.window_fill = bg;
    v.faint_bg_color = mix(bg, band(bg, text, accent), 0.5);
    v.extreme_bg_color = mix(bg, line, 0.5);
    v.override_text_color = Some(text);
    v.weak_text_color = Some(color(theme.text_dim));
    v.hyperlink_color = accent;
    v.warn_fg_color = color(theme.warn);
    v.error_fg_color = color(theme.crit);
    v.window_stroke = Stroke::new(1.0, line);
    v.selection.bg_fill = mix(bg, accent, 0.35);
    v.selection.stroke = Stroke::new(1.0, accent);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line);
    v.widgets.noninteractive.bg_fill = bg;
    v.widgets.inactive.bg_fill = mix(bg, line, 0.6);
    v.widgets.inactive.weak_bg_fill = mix(bg, line, 0.6);
    v.widgets.hovered.bg_fill = mix(bg, line, 0.9);
    v.widgets.hovered.weak_bg_fill = mix(bg, line, 0.9);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.active.bg_fill = mix(bg, accent, 0.5);
    v.widgets.active.weak_bg_fill = mix(bg, accent, 0.5);
    v
}

/// The band with a card's title. The card is halfway from the window to it.
fn band(bg: Color32, text: Color32, accent: Color32) -> Color32 {
    mix(mix(bg, text, 0.06), accent, 0.16)
}

/// [`band`] in the look a window has.
pub(crate) fn title_band(visuals: &egui::Visuals) -> Color32 {
    let text = visuals.override_text_color.unwrap_or(visuals.text_color());
    band(visuals.panel_fill, text, visuals.hyperlink_color)
}

/// The colour of a log level's word: an error in the error colour, a
/// warning in the warning colour, info in a blue, and debug and trace
/// muted. The blue is one for each background, as HyperStack's log views
/// have it: the accent can be any colour, so it would not always read as
/// "info".
pub(crate) fn level_color(visuals: &egui::Visuals, level: tracing::Level) -> Color32 {
    match level {
        tracing::Level::ERROR => visuals.error_fg_color,
        tracing::Level::WARN => visuals.warn_fg_color,
        tracing::Level::INFO if visuals.dark_mode => Color32::from_rgb(0x4F, 0xA3, 0xF7),
        tracing::Level::INFO => Color32::from_rgb(0x1A, 0x66, 0xC2),
        _ => visuals.weak_text_color(),
    }
}

fn color(c: tiny_skia::Color) -> Color32 {
    let c = c.to_color_u8();
    Color32::from_rgba_unmultiplied(c.red(), c.green(), c.blue(), c.alpha())
}

/// A token drawn as a solid window background.
fn opaque(c: tiny_skia::Color) -> Color32 {
    let c = c.to_color_u8();
    Color32::from_rgb(c.red(), c.green(), c.blue())
}

/// `a` moved `t` of the way to `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let step = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(step(a.r(), b.r()), step(a.g(), b.g()), step(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn nothing_installed(_: &str) -> Vec<PathBuf> {
        Vec::new()
    }

    #[test]
    fn with_no_installed_font_the_window_falls_back_to_the_bundled_one() {
        let (name, bytes) =
            settings_font(&FontId::System("Missing Font".into()), &nothing_installed);
        assert_eq!(name, Bundled::JetBrainsMonoNf.name());
        assert_eq!(bytes, bundled_bytes(Bundled::JetBrainsMonoNf));
    }

    #[test]
    fn a_bundled_choice_is_used_as_it_is() {
        let (name, _) = settings_font(&FontId::Bundled(Bundled::Orbitron), &nothing_installed);
        assert_eq!(name, "Orbitron");
    }

    #[test]
    fn each_log_level_has_its_colour_and_info_is_a_blue_in_both_themes() {
        use tracing::Level;
        for (theme, dark) in [
            (zenith_render::Theme::nova(), true),
            (zenith_render::Theme::nova_light(), false),
        ] {
            let v = visuals(&theme, dark);
            assert_eq!(level_color(&v, Level::ERROR), color(theme.crit));
            assert_eq!(level_color(&v, Level::WARN), color(theme.warn));
            assert_eq!(level_color(&v, Level::DEBUG), color(theme.text_dim));
            assert_eq!(level_color(&v, Level::TRACE), color(theme.text_dim));
            let info = level_color(&v, Level::INFO);
            assert!(info.b() > info.r() && info.b() > info.g(), "{info:?}");
        }
    }

    #[test]
    fn mixing_goes_the_asked_part_of_the_way() {
        let a = Color32::from_rgb(0, 100, 200);
        let b = Color32::from_rgb(100, 0, 200);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(50, 50, 200));
    }

    #[test]
    fn a_card_is_between_the_window_and_its_title_band() {
        for (theme, dark) in [
            (zenith_render::Theme::nova(), true),
            (zenith_render::Theme::nova_light(), false),
        ] {
            let v = visuals(&theme, dark);
            let light = |c: Color32| i32::from(c.r()) + i32::from(c.g()) + i32::from(c.b());
            let all = [v.panel_fill, v.faint_bg_color, title_band(&v)].map(light);
            let (to_card, to_band) = (all[1] - all[0], all[2] - all[1]);
            assert!(to_card.abs() >= 25 && to_band.abs() >= 25, "{all:?}");
            assert!(to_card.abs_diff(to_band) <= 3, "{all:?}");
        }
    }

    #[test]
    fn both_palettes_take_their_text_and_accent_from_the_tokens() {
        let nova = zenith_render::Theme::nova();
        let dark = visuals(&nova, true);
        assert_eq!(dark.override_text_color, Some(color(nova.text)));
        assert_eq!(dark.hyperlink_color, color(nova.accent));
        let light = zenith_render::Theme::nova_light();
        let v = visuals(&light, false);
        assert_eq!(v.panel_fill, opaque(light.bg));
        assert!(!v.dark_mode);
    }
}

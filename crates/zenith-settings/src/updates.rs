//! The Updates page (docs/specs/updater.md): the version this copy is,
//! when it looks for a newer one, and what the updater has found. The
//! page only asks; Zenith checks, downloads and hands over to its
//! supervisor.

use eframe::egui;

use crate::form::{self, card, icon};
use zenith_core::config::{Update, UpdateChannel, UpdateCheck};
use zenith_core::ipc::{Message, UpdateAsk, UpdateInfo, UpdateState};

#[derive(Default)]
pub struct UpdatesPage {
    /// What Zenith last said.
    info: Option<UpdateInfo>,
    /// The frame the page was last drawn in: one that isn't the frame
    /// before this one means the page was just opened.
    drawn: Option<u64>,
    /// The connection the page last asked on.
    asked_on: Option<u64>,
}

fn check_title(check: UpdateCheck) -> &'static str {
    match check {
        UpdateCheck::Never => "Never",
        UpdateCheck::Startup => "At Each Start",
        UpdateCheck::Daily => "Daily",
        UpdateCheck::Weekly => "Weekly",
    }
}

fn channel_title(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::Stable => "Stable",
        UpdateChannel::Beta => "Beta",
    }
}

/// How long ago, in the largest unit that fits.
fn ago(seconds: u64) -> String {
    let (n, unit) = match seconds {
        0..60 => return "Just now".into(),
        60..3600 => (seconds / 60, "minute"),
        3600..86_400 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// What the updater has to say, and whether it is a warning.
fn status(state: &UpdateState) -> (String, bool) {
    match state {
        UpdateState::Idle => ("Not checked since Zenith started.".into(), false),
        UpdateState::Checking => ("Checking…".into(), false),
        UpdateState::UpToDate => ("This is the newest version.".into(), false),
        UpdateState::Available(version) => (format!("Version {version} is available."), false),
        UpdateState::ByHand(version) => (
            format!(
                "Version {version} is available, but this copy is too old to take it by itself. Download it from the release's page."
            ),
            true,
        ),
        UpdateState::TakenBack(version) => (
            format!(
                "Version {version} did not run here and was taken back. It is not offered again; a later version will be."
            ),
            true,
        ),
        UpdateState::Downloading(version) => (
            format!("Downloading version {version}. Zenith restarts when it is checked."),
            false,
        ),
        UpdateState::Failed(why) => {
            let mut why = why.clone();
            if let Some(first) = why.get(..1) {
                let upper = first.to_uppercase();
                why.replace_range(..1, &upper);
            }
            (format!("{why}."), true)
        }
    }
}

impl UpdatesPage {
    /// Draws the page. `arrived` is Zenith's newest answer, if one came
    /// since the last frame; `connection` counts the connections, `None`
    /// while Zenith isn't there. What the user asked goes in `asks`.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        connection: Option<u64>,
        arrived: Option<UpdateInfo>,
        asks: &mut Vec<Message>,
    ) {
        if let Some(info) = arrived {
            self.info = Some(info);
        }
        let Some(connection) = connection else {
            self.asked_on = None;
            ui.label("Not connected to Zenith — updates can be looked for once it is.");
            return;
        };
        let frame = ui.ctx().cumulative_frame_nr();
        let opened = self.drawn.is_none_or(|last| last + 1 != frame);
        self.drawn = Some(frame);
        if opened || self.asked_on != Some(connection) {
            self.asked_on = Some(connection);
            asks.push(Message::AskUpdate);
        }
        let Some(info) = self.info.clone() else {
            form::hint(ui, "Asking Zenith…");
            return;
        };
        form::scroll(
            ui,
            egui::ScrollArea::vertical().auto_shrink([false, true]),
            |ui| {
                version(ui, &info, asks);
                if !info.source.is_empty() {
                    settings(ui, info.settings, asks);
                }
            },
        );
    }
}

fn version(ui: &mut egui::Ui, info: &UpdateInfo, asks: &mut Vec<Message>) {
    card(ui, "This Copy", |ui| {
        form::field_grid(ui, "version", form::LABEL_WIDTH, |ui| {
            form::label(ui, "Version");
            ui.label(&info.version);
            ui.end_row();
            if info.source.is_empty() {
                form::row_hint(
                    ui,
                    "This copy was not built as a release, so it does not update itself.",
                );
                return;
            }
            form::label(ui, "Updates From");
            ui.label(&info.source);
            ui.end_row();
            form::label(ui, "Last Checked");
            ui.label(info.checked.map_or_else(|| "Never".to_owned(), ago));
            ui.end_row();
            form::label(ui, "Status");
            let (text, warn) = status(&info.state);
            if warn {
                form::warning(ui, &text);
            } else {
                ui.label(text);
            }
            ui.end_row();
            form::control_row(ui, |ui| {
                form::centred_row(ui, |ui| buttons(ui, &info.state, asks));
            });
        });
    });
}

fn buttons(ui: &mut egui::Ui, state: &UpdateState, asks: &mut Vec<Message>) {
    let busy = matches!(state, UpdateState::Checking | UpdateState::Downloading(_));
    let check = ui
        .add_enabled(!busy, form::button_of(ui, icon::REFRESH, "Check Now"))
        .on_hover_text("Ask now whether there is a newer version");
    if check.clicked() {
        asks.push(Message::Updater(UpdateAsk::Check));
    }
    let can_install = matches!(state, UpdateState::Available(_));
    let install = ui
        .add_enabled(
            can_install,
            form::button_of(ui, icon::YES, "Install and Restart"),
        )
        .on_hover_text(
            "Download the new version, check that Zenith's key signed it, and start it. The widgets close for a moment.",
        );
    if install.clicked() {
        asks.push(Message::Updater(UpdateAsk::Install));
    }
    let has_notes = matches!(
        state,
        UpdateState::Available(_) | UpdateState::ByHand(_) | UpdateState::TakenBack(_)
    );
    let notes = ui
        .add_enabled(
            has_notes,
            form::button_of(ui, icon::REPORT, "Release Notes"),
        )
        .on_hover_text("Open the release's page in your browser");
    if notes.clicked() {
        asks.push(Message::Updater(UpdateAsk::Notes));
    }
    let cancel = ui
        .add_enabled(busy, form::button_of(ui, icon::NO, "Cancel"))
        .on_hover_text("Stop the check or the download");
    if cancel.clicked() {
        asks.push(Message::Updater(UpdateAsk::Cancel));
    }
}

fn settings(ui: &mut egui::Ui, now: Update, asks: &mut Vec<Message>) {
    card(ui, "Looking for Updates", |ui| {
        form::field_grid(ui, "update-settings", form::LABEL_WIDTH, |ui| {
            let mut chosen = now;
            form::label(ui, "Check");
            form::options(ui, |ui| {
                for option in UpdateCheck::ALL {
                    ui.radio_value(&mut chosen.check, option, check_title(option));
                }
            });
            ui.end_row();
            form::row_hint(
                ui,
                "A check only looks. Nothing is downloaded or installed until you choose Install and Restart.",
            );
            form::label(ui, "Channel");
            form::options(ui, |ui| {
                for option in UpdateChannel::ALL {
                    ui.radio_value(&mut chosen.channel, option, channel_title(option));
                }
            });
            ui.end_row();
            form::row_hint(
                ui,
                "Beta offers versions that are still being tried, before they are released to everyone.",
            );
            if chosen != now {
                asks.push(Message::SetUpdate(chosen));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_ago_is_said_in_the_largest_unit_that_fits() {
        assert_eq!(ago(0), "Just now");
        assert_eq!(ago(59), "Just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(3599), "59 minutes ago");
        assert_eq!(ago(3600), "1 hour ago");
        assert_eq!(ago(2 * 86_400 + 5), "2 days ago");
    }

    #[test]
    fn every_state_is_a_sentence_and_a_failure_is_a_warning() {
        let version = || "1.3.0".to_owned();
        let states = [
            (UpdateState::Idle, false),
            (UpdateState::Checking, false),
            (UpdateState::UpToDate, false),
            (UpdateState::Available(version()), false),
            (UpdateState::ByHand(version()), true),
            (UpdateState::TakenBack(version()), true),
            (UpdateState::Downloading(version()), false),
            (
                UpdateState::Failed("the update site answered 500".into()),
                true,
            ),
        ];
        for (state, warns) in states {
            let (text, warn) = status(&state);
            assert_eq!(warn, warns, "{text}");
            assert!(text.ends_with('.') || text.ends_with('…'), "{text}");
            assert!(text.starts_with(char::is_uppercase), "{text}");
        }
        let (text, _) = status(&UpdateState::Failed("the update site answered 500".into()));
        assert_eq!(text, "The update site answered 500.");
    }
}

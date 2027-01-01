//! The Code Scroller's dialog (docs/specs/code-scroller.md §2): what it
//! plays. What is chosen here is what the user approved.

use eframe::egui;
use zenith_core::ipc::{self, Change, CodeInfo, LogLists, Message};
use zenith_core::widget::{Setting, Settings};
use zenith_providers::code::MAX_TEXT;

use crate::form::{self, icon};

const WIDTH: f32 = 560.0;
const LABELS: f32 = 110.0;
/// How high the box for a pasted text is, in lines.
const LINES: usize = 12;

const KINDS: &[(&str, &str)] = &[
    ("sample", "Built-In Sample"),
    ("file", "File"),
    ("folder", "Folder"),
    ("text", "Pasted Text"),
];

fn text_of(table: &Settings, key: &str) -> String {
    match table.get(key) {
        Some(Setting::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

/// What it plays in one line, for the widget's pane.
pub fn summary(code: &CodeInfo) -> String {
    let source = &code.source.0;
    let path = text_of(source, "path");
    match text_of(source, "kind").as_str() {
        "text" => "A pasted text".into(),
        "file" => path,
        "folder" => match text_of(source, "pattern") {
            pattern if pattern.is_empty() => path,
            pattern => format!("{path}  ·  {pattern}"),
        },
        _ => "The built-in sample".into(),
    }
}

struct Open {
    /// The instance's id and what the user calls it.
    id: String,
    name: String,
    kind: String,
    path: String,
    pattern: String,
    recursive: bool,
    random: bool,
    text: String,
    /// It plays a pasted text now, which stays when none is typed.
    pasted: bool,
    /// Why what was chosen can't be played.
    wrong: Option<String>,
}

impl Open {
    /// The source to send.
    fn source(&self) -> Result<Settings, String> {
        let text = |text: &str| Setting::Text(text.trim().to_owned());
        let mut out = Settings::from([("kind".to_owned(), text(&self.kind))]);
        match self.kind.as_str() {
            "text" => {
                if self.text.trim().is_empty() {
                    return Err("there is no text to play".into());
                }
                if self.text.len() > MAX_TEXT {
                    return Err(format!(
                        "the text is longer than {} KB. Save it as a file and choose that",
                        MAX_TEXT / 1024
                    ));
                }
                out.insert("text".into(), Setting::Text(self.text.clone()));
            }
            "file" | "folder" => {
                if form::path_of(&self.path).is_empty() {
                    return Err(format!("no {} is chosen", self.kind));
                }
                out.insert("path".into(), text(form::path_of(&self.path)));
            }
            _ => {}
        }
        if self.kind == "folder" {
            if !self.pattern.trim().is_empty() {
                out.insert("pattern".into(), text(&self.pattern));
            }
            for (key, on) in [("recursive", self.recursive), ("random", self.random)] {
                if on {
                    out.insert(key.into(), Setting::Bool(true));
                }
            }
        }
        Ok(out)
    }
}

#[derive(Default)]
pub struct CodeSource {
    open: Option<Open>,
}

impl CodeSource {
    pub fn open(&mut self, id: String, name: String, code: &CodeInfo) {
        let source = &code.source.0;
        let on = |key: &str| source.get(key) == Some(&Setting::Bool(true));
        let kind = text_of(source, "kind");
        self.open = Some(Open {
            id,
            name,
            path: text_of(source, "path"),
            pattern: text_of(source, "pattern"),
            recursive: on("recursive"),
            random: on("random"),
            text: String::new(),
            pasted: kind == "text",
            kind,
            wrong: None,
        });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Browse… found this.
    pub fn chosen(&mut self, path: String) {
        if let Some(open) = &mut self.open {
            open.path = path;
        }
    }

    /// Draws the dialog while it is open. `browse` is set when a file
    /// (`false`) or a folder is to be picked.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        picking: bool,
        messages: &mut Vec<Message>,
        browse: &mut Option<bool>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let mut done = false;
        let width = WIDTH.min(ctx.content_rect().width() - 80.0);
        let modal = egui::Modal::new(egui::Id::unique("code source")).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = form::ROW_GAP;
            ui.heading(format!("What {} Plays", open.name));
            form::options(ui, |ui| {
                for (kind, title) in KINDS {
                    ui.radio_value(&mut open.kind, (*kind).to_owned(), *title);
                }
            });
            fields(ui, open, picking, browse);
            if let Some(wrong) = &open.wrong {
                form::warning(ui, &format!("Not played: {wrong}."));
            }
            form::centred_row(ui, |ui| {
                if form::button(ui, icon::RESUME, "Play").clicked() {
                    if open.kind == "text" && open.pasted && open.text.is_empty() {
                        // The one it has goes on.
                        done = true;
                        return;
                    }
                    let message = open.source().map(|source| Message::Change {
                        id: open.id.clone(),
                        change: Change::Source(LogLists(source)),
                    });
                    match message {
                        Ok(message) if ipc::fits(&message) => {
                            messages.push(message);
                            done = true;
                        }
                        Ok(_) => {
                            let why = "the text is too long. Save it as a file and choose that";
                            open.wrong = Some(why.into());
                        }
                        Err(why) => open.wrong = Some(why),
                    }
                }
                done |= form::button(ui, icon::NO, "Cancel").clicked();
            });
        });
        if done || modal.should_close() {
            self.open = None;
        }
    }
}

/// What the chosen kind needs.
fn fields(ui: &mut egui::Ui, open: &mut Open, picking: bool, browse: &mut Option<bool>) {
    match open.kind.as_str() {
        "sample" => form::hint(ui, "A short program that comes with Zenith."),
        "text" => {
            if open.pasted {
                form::hint(
                    ui,
                    "It plays a text pasted before. Paste another to replace it.",
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("pasted text")
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut open.text)
                            .code_editor()
                            .hint_text("Paste text or code here")
                            .desired_rows(LINES)
                            .desired_width(f32::INFINITY),
                    );
                });
            form::hint(
                ui,
                "At most 48 KB. It is kept in Zenith's own folder. For more, save it as a file and choose that.",
            );
        }
        kind => {
            let folder = kind == "folder";
            form::field_grid(ui, "code source", LABELS, |ui| {
                form::label(ui, if folder { "Folder" } else { "File" });
                form::centred_row(ui, |ui| {
                    let room = ui.available_width() - 130.0;
                    ui.add(form::line_edit(&mut open.path).desired_width(room));
                    let button = form::button_of(ui, icon::FOLDER, "Browse…");
                    if ui.add_enabled(!picking, button).clicked() {
                        *browse = Some(folder);
                    }
                });
                ui.end_row();
                if folder {
                    form::label(ui, "File Names");
                    ui.add(
                        form::line_edit(&mut open.pattern)
                            .hint_text("*.rs;*.toml")
                            .desired_width(f32::INFINITY),
                    );
                    ui.end_row();
                    form::control_row(ui, |ui| {
                        ui.checkbox(&mut open.recursive, "Folders Inside It Too")
                    });
                    form::control_row(ui, |ui| ui.checkbox(&mut open.random, "In a Random Order"));
                }
            });
            form::hint(
                ui,
                "Zenith opens only what you choose here, and never changes it.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(source: &[(&str, Setting)]) -> Open {
        let table = source
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        let info = CodeInfo {
            source: LogLists(table),
            approved: true,
        };
        let mut dialog = CodeSource::default();
        dialog.open("code-scroller#1".into(), "Code".into(), &info);
        dialog.open.expect("open")
    }

    #[test]
    fn what_it_plays_comes_out_as_it_went_in() {
        let text = |t: &str| Setting::Text(t.into());
        for source in [
            vec![("kind", text("sample"))],
            vec![("kind", text("file")), ("path", text(r"C:\a.rs"))],
            vec![
                ("kind", text("folder")),
                ("path", text(r"C:\a")),
                ("pattern", text("*.rs")),
                ("random", Setting::Bool(true)),
            ],
        ] {
            let table: Settings = source
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect();
            assert_eq!(opened(&source).source(), Ok(table));
        }
    }

    #[test]
    fn nothing_and_too_much_are_refused() {
        let mut open = opened(&[("kind", Setting::Text("file".into()))]);
        assert!(open.source().is_err());
        open.kind = "text".into();
        assert!(open.source().is_err());
        open.text = "a".repeat(MAX_TEXT + 1);
        assert!(open.source().is_err());
        open.text = "  let a;\n".into();
        let source = open.source().expect("right");
        // Its own spaces stay.
        assert_eq!(text_of(&source, "text"), "  let a;\n");
    }
}

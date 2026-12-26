//! What the user allowed each skin (docs/specs/scripts-and-permissions.md
//! §4.4): kept in `approvals.toml`, the app's file, so a skin cannot bring
//! its own and a pack never carries them. What counts is what is both
//! asked and approved: an ask a skin adds later starts unapproved.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use toml_edit::{DocumentMut, Item};

use crate::folder::SENSITIVE;
use crate::load::is_id;
use crate::schema::Manifest;

/// The file's name in the data folder.
pub const FILE: &str = "approvals.toml";

/// What a skin asks for, or what the user gave it: the same three things.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    /// Its scripts may run.
    pub scripts: bool,
    /// The hosts `http_get` may reach.
    pub network: Vec<String>,
    /// The sensitive providers it may use.
    pub providers: Vec<String>,
}

impl Grants {
    /// Whether nothing is asked, or nothing given.
    pub fn is_empty(&self) -> bool {
        !self.scripts && self.network.is_empty() && self.providers.is_empty()
    }
}

/// What `manifest` asks the user for.
pub fn asks(manifest: &Manifest) -> Grants {
    let mut providers = manifest.permissions.sensitive.clone();
    for name in &manifest.permissions.providers {
        if SENSITIVE.contains(&name.as_str()) && !providers.contains(name) {
            providers.push(name.clone());
        }
    }
    Grants {
        scripts: !manifest.providers.is_empty(),
        network: manifest.permissions.network.clone(),
        providers,
    }
}

/// Every skin's approvals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approvals {
    skins: BTreeMap<String, Grants>,
    /// The log sources the user chose in Settings, by identity
    /// (docs/specs/log-scroller.md §7).
    log_sources: BTreeSet<String>,
    /// The files the user said Open File may open
    /// (docs/specs/code-scroller.md §7).
    opened: BTreeSet<String>,
}

impl Approvals {
    /// Reads `file`. One that is not there approves nothing; one that
    /// does not read is an error, and the caller approves nothing.
    pub fn load(file: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("{FILE}: {e}")),
        };
        let doc: DocumentMut = text.parse().map_err(|e| format!("{FILE}: {e}"))?;
        let mut skins = BTreeMap::new();
        let allowed = |table: &str| -> BTreeSet<String> {
            doc.get(table)
                .and_then(|item| item.get("allowed"))
                .and_then(Item::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let (log_sources, opened) = (allowed("log_sources"), allowed("opened_files"));
        let Some(table) = doc.get("skin").and_then(Item::as_table_like) else {
            return Ok(Self {
                skins,
                log_sources,
                opened,
            });
        };
        for (id, item) in table.iter() {
            let Some(entry) = item.as_table_like().filter(|_| is_id(id)) else {
                continue;
            };
            let list = |key: &str| -> Vec<String> {
                entry
                    .get(key)
                    .and_then(Item::as_array)
                    .map(|array| {
                        array
                            .iter()
                            .filter_map(|v| v.as_str())
                            .filter(|name| is_name(name))
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            skins.insert(
                id.to_owned(),
                Grants {
                    scripts: entry
                        .get("scripts")
                        .and_then(Item::as_bool)
                        .unwrap_or(false),
                    network: list("network"),
                    providers: list("providers"),
                },
            );
        }
        Ok(Self {
            skins,
            log_sources,
            opened,
        })
    }

    /// Writes `file` whole.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let mut text = String::from(
            "# What you allowed each skin. Written by Zenith Desklet: change it in Settings, Skins.\n",
        );
        let list = |names: &[String]| {
            let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
            format!("[{}]", quoted.join(", "))
        };
        for (id, given) in &self.skins {
            text.push_str(&format!(
                "\n[skin.{id}]\nscripts = {}\nnetwork = {}\nproviders = {}\n",
                given.scripts,
                list(&given.network),
                list(&given.providers)
            ));
        }
        for (what, table, names) in [
            (
                "The logs you chose for Log Scrollers, and the files for Code Scrollers.",
                "log_sources",
                &self.log_sources,
            ),
            (
                "The files you let Open File open.",
                "opened_files",
                &self.opened,
            ),
        ] {
            if !names.is_empty() {
                // Paths and commands: written by the TOML writer, which
                // knows what to escape.
                let list: toml_edit::Array = names.iter().map(String::as_str).collect();
                text.push_str(&format!("\n# {what}\n[{table}]\nallowed = {list}\n"));
            }
        }
        std::fs::write(file, text)
    }

    /// What the skin `id` has of what it `asks`: only what is both asked
    /// and approved.
    pub fn granted(&self, id: &str, asks: &Grants) -> Grants {
        let Some(given) = self.skins.get(id) else {
            return Grants::default();
        };
        let both = |asked: &[String], given: &[String]| -> Vec<String> {
            asked
                .iter()
                .filter(|name| given.iter().any(|g| g.eq_ignore_ascii_case(name)))
                .cloned()
                .collect()
        };
        Grants {
            scripts: asks.scripts && given.scripts,
            network: both(&asks.network, &given.network),
            providers: both(&asks.providers, &given.providers),
        }
    }

    /// Sets what the skin `id` is given; nothing given removes its entry.
    /// Names that could not be written safely are left out.
    pub fn set(&mut self, id: &str, mut given: Grants) {
        if !is_id(id) {
            return;
        }
        given.network.retain(|name| is_name(name));
        given.providers.retain(|name| is_name(name));
        if given.is_empty() {
            self.skins.remove(id);
        } else {
            self.skins.insert(id.to_owned(), given);
        }
    }

    /// Whether the user said this file may be opened.
    pub fn allows_open(&self, file: &str) -> bool {
        self.opened.contains(file)
    }

    pub fn allow_open(&mut self, file: String) {
        self.opened.insert(file);
    }

    /// Whether the user chose the log source with this identity.
    pub fn allows_log(&self, identity: &str) -> bool {
        self.log_sources.contains(identity)
    }

    /// The user chose it.
    pub fn allow_log(&mut self, identity: String) {
        self.log_sources.insert(identity);
    }

    /// Forgets the skin `id`, as when it is deleted.
    pub fn remove(&mut self, id: &str) {
        self.skins.remove(id);
    }
}

/// A host or provider name: nothing that needs escaping in the file.
pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::load_manifest;

    const MANIFEST: &str = r#"
[skin]
format = 1
id = "night"
name = "Night"

[[provider]]
id = "uptime"
script = "scripts/uptime.rhai"
interval = "5s"

[permissions]
network = ["api.example.com"]
location = true
eventlog = false
providers = ["cpu", "clipboard"]
"#;

    fn asked() -> Grants {
        asks(
            &load_manifest("night", "skin.toml", MANIFEST)
                .expect("loads")
                .value,
        )
    }

    #[test]
    fn a_skin_asks_for_its_scripts_hosts_and_sensitive_providers() {
        assert_eq!(
            asked(),
            Grants {
                scripts: true,
                network: vec!["api.example.com".into()],
                // `cpu` is not sensitive and needs no approval.
                providers: vec!["location".into(), "clipboard".into()],
            }
        );
        let plain = "[skin]\nformat = 1\nid = \"night\"\nname = \"Night\"\n";
        assert!(
            asks(
                &load_manifest("night", "skin.toml", plain)
                    .expect("loads")
                    .value
            )
            .is_empty()
        );
    }

    #[test]
    fn only_what_is_asked_and_approved_is_granted() {
        let mut approvals = Approvals::default();
        // Nothing approved: nothing granted.
        assert!(approvals.granted("night", &asked()).is_empty());

        approvals.set(
            "night",
            Grants {
                scripts: true,
                network: vec!["api.example.com".into(), "other.example.com".into()],
                providers: vec!["location".into()],
            },
        );
        assert_eq!(
            approvals.granted("night", &asked()),
            Grants {
                scripts: true,
                // Approved once but not asked now: not granted.
                network: vec!["api.example.com".into()],
                // `clipboard` is asked and was never approved.
                providers: vec!["location".into()],
            }
        );
        // Another skin gets nothing from it.
        assert!(approvals.granted("day", &asked()).is_empty());
        // A skin that stops asking for its scripts has none granted.
        let fewer = Grants {
            scripts: false,
            ..asked()
        };
        assert!(!approvals.granted("night", &fewer).scripts);
    }

    #[test]
    fn approvals_are_written_to_their_file_and_read_back() {
        let data = std::env::temp_dir().join(format!("zenith-approvals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).expect("made");
        let file = data.join(FILE);
        // Not there: nothing approved, and no error.
        assert_eq!(Approvals::load(&file), Ok(Approvals::default()));

        let mut approvals = Approvals::default();
        let given = Grants {
            scripts: true,
            network: vec!["api.example.com".into(), "bad\"host".into()],
            providers: vec!["location".into()],
        };
        approvals.set("night", given);
        approvals.set("../out", asked());
        approvals.save(&file).expect("saved");
        assert!(file.is_file());
        let back = Approvals::load(&file).expect("reads");
        assert_eq!(back, approvals);
        assert_eq!(
            back.granted("night", &asked()).network,
            vec!["api.example.com".to_owned()]
        );
        assert!(back.granted("../out", &asked()).is_empty());

        // Taking everything back removes the entry.
        approvals.set("night", Grants::default());
        assert_eq!(approvals, Approvals::default());

        // A file that does not read approves nothing and says so.
        std::fs::write(&file, "[skin.night\n").expect("written");
        assert!(Approvals::load(&file).expect_err("fails").starts_with(FILE));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_chosen_log_is_kept_exactly_as_it_was_and_nothing_near_it_is() {
        let file = std::env::temp_dir().join(format!("zenith-logs-{}.toml", std::process::id()));
        let odd = r#"command:"C:\Program Files\x.exe" --a "b" # 'c'"#.to_owned();
        let mut approvals = Approvals::default();
        approvals.allow_log(odd.clone());
        approvals.allow_open(odd.clone());
        approvals.save(&file).expect("saved");
        let read = Approvals::load(&file).expect("read");
        assert_eq!(read, approvals);
        assert!(read.allows_log(&odd) && read.allows_open(&odd));
        assert!(!read.allows_open("a.rs"));
        assert!(!read.allows_log(&odd.to_lowercase()));
        assert!(!read.allows_log("command:"));
        let _ = std::fs::remove_file(&file);
    }
}

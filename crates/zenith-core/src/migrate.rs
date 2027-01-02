//! Moving `config.toml` and `layout.toml` on to the format this version
//! reads (DESIGN §10, docs/specs/updater.md §7). A file carries `format`, a
//! whole number; one without it is format 1. Before a file is changed, a
//! copy of it is made beside it, named after the version that changes it,
//! so a rollback can put it back.

use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

/// The key a file's format is kept under.
pub const KEY: &str = "format";

/// The steps that take `config.toml` from format 1 to the newest: step `n`
/// reads format `n + 1` and leaves format `n + 2`. None yet: format 1 is
/// the only one there has been.
pub const CONFIG: &[Step] = &[];
/// The same for `layout.toml`.
pub const LAYOUT: &[Step] = &[];

/// One change of format, on the file's text as it was parsed.
pub type Step = fn(&mut DocumentMut);

/// What [`migrate`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Migrated {
    /// The file is in this version's format, or there is none.
    AsItIs,
    /// The file was changed; the copy of it as it was is at `backup`.
    Changed { from: u32, to: u32, backup: PathBuf },
    /// The file is in a format a later version wrote.
    Newer(u32),
}

/// The copy [`migrate`] makes of `file` before `version` changes it.
pub fn backup_of(file: &Path, version: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".bak-{version}"));
    PathBuf::from(name)
}

/// Takes `file` through those of `steps` it has not had yet, as `version`.
/// The backup is written first; if it cannot be, the file is left alone.
pub fn migrate(file: &Path, steps: &[Step], version: &str) -> Result<Migrated, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Migrated::AsItIs),
        Err(e) => return Err(format!("{} could not be read: {e}", file.display())),
    };
    // A file that is not TOML is the loader's to report.
    let Ok(mut doc) = text.parse::<DocumentMut>() else {
        return Ok(Migrated::AsItIs);
    };
    let newest = steps.len() as u32 + 1;
    let from = doc.get(KEY).and_then(|item| item.as_integer());
    let from = u32::try_from(from.unwrap_or(1)).unwrap_or(1).max(1);
    if from > newest {
        return Ok(Migrated::Newer(from));
    }
    if from == newest {
        return Ok(Migrated::AsItIs);
    }
    let backup = backup_of(file, version);
    std::fs::copy(file, &backup).map_err(|e| {
        format!(
            "{} could not be copied before it is changed: {e}",
            file.display()
        )
    })?;
    for step in &steps[from as usize - 1..] {
        step(&mut doc);
    }
    doc[KEY] = toml_edit::value(i64::from(newest));
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, doc.to_string())
        .and_then(|()| std::fs::rename(&part, file))
        .map_err(|e| {
            format!(
                "{} could not be written in its new format: {e}",
                file.display()
            )
        })?;
    Ok(Migrated::Changed {
        from,
        to: newest,
        backup,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zenith-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn renames(doc: &mut DocumentMut) {
        if let Some(old) = doc.remove("colour") {
            doc.insert("color", old);
        }
    }

    fn adds(doc: &mut DocumentMut) {
        doc["added"] = toml_edit::value(true);
    }

    #[test]
    fn a_file_is_copied_before_it_is_changed_and_only_the_steps_it_lacks_run() {
        let dir = scratch("steps");
        let file = dir.join("config.toml");
        let before = "# mine\nkept = 1\ncolour = \"red\"\n";
        std::fs::write(&file, before).unwrap();
        let done = migrate(&file, &[renames, adds], "1.3.0").unwrap();
        let backup = dir.join("config.toml.bak-1.3.0");
        assert_eq!(
            done,
            Migrated::Changed {
                from: 1,
                to: 3,
                backup: backup.clone()
            }
        );
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), before);
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.starts_with("# mine\n"), "{after}");
        assert!(
            after.contains("color = \"red\"") && !after.contains("colour"),
            "{after}"
        );
        assert!(
            after.contains("added = true") && after.contains("format = 3"),
            "{after}"
        );
        // Done once, it is not done again, and nothing else is in the folder.
        assert_eq!(
            migrate(&file, &[renames, adds], "1.3.0").unwrap(),
            Migrated::AsItIs
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

        // A file at format 2 has only the second step left.
        let half = dir.join("layout.toml");
        std::fs::write(&half, "format = 2\ncolour = \"kept\"\n").unwrap();
        let done = migrate(&half, &[renames, adds], "1.3.0").unwrap();
        assert!(matches!(done, Migrated::Changed { from: 2, to: 3, .. }));
        let after = std::fs::read_to_string(&half).unwrap();
        assert!(
            after.contains("colour = \"kept\"") && after.contains("added = true"),
            "{after}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_newer_a_missing_and_a_broken_file_are_left_alone() {
        let dir = scratch("alone");
        let file = dir.join("config.toml");
        assert_eq!(migrate(&file, &[adds], "1.3.0").unwrap(), Migrated::AsItIs);
        std::fs::write(&file, "format = 5\n").unwrap();
        assert_eq!(
            migrate(&file, &[adds], "1.3.0").unwrap(),
            Migrated::Newer(5)
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "format = 5\n");
        std::fs::write(&file, "not = = toml").unwrap();
        assert_eq!(migrate(&file, &[adds], "1.3.0").unwrap(), Migrated::AsItIs);
        // With no steps there is only format 1, and nothing is written.
        std::fs::write(&file, "a = 1\n").unwrap();
        assert_eq!(migrate(&file, CONFIG, "1.3.0").unwrap(), Migrated::AsItIs);
        assert_eq!(migrate(&file, LAYOUT, "1.3.0").unwrap(), Migrated::AsItIs);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

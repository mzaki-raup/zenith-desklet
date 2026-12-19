//! Start with Windows (DESIGN §11.1): the one registry value Zenith ever
//! writes, `HKCU\...\Run\ZenithDesklet`, and the record Windows keeps when
//! the user turns it off in Task Manager, which Zenith reads and never
//! writes.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW,
    RegGetValueW, RegSetValueExW,
};
use windows::core::HSTRING;

/// The value's name under `Run`, and under `StartupApproved\Run`.
pub const VALUE_NAME: &str = "ZenithDesklet";
/// The flag Windows starts the exe with at logon.
pub const AUTOSTART_FLAG: &str = "--autostart";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Longer than any command Zenith writes; a longer value isn't ours.
const MAX_VALUE: usize = 4096;

/// The registry refused a read or a write.
#[derive(Debug, thiserror::Error)]
#[error("the Start with Windows value could not be {action}: {}", windows::core::Error::from(*.code))]
pub struct AutostartError {
    action: &'static str,
    code: WIN32_ERROR,
}

/// Where the values are: the user's own keys, or (in tests) a private hive.
pub struct RunKey {
    root: HKEY,
}

impl RunKey {
    /// `HKEY_CURRENT_USER`: the real `Run` key.
    pub fn current_user() -> Self {
        Self {
            root: HKEY_CURRENT_USER,
        }
    }

    /// The command in the `Run` value, or `None` if there is none. A
    /// missing `Run` key is "nothing set" (LocalSystem's HKCU has none;
    /// GOTCHAS).
    pub fn read(&self) -> Result<Option<String>, AutostartError> {
        let mut buf = vec![0u16; MAX_VALUE];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` is `bytes` long and outlives the call; the strings
        // are NUL-terminated HSTRINGs.
        let code = unsafe {
            RegGetValueW(
                self.root,
                &HSTRING::from(RUN),
                &HSTRING::from(VALUE_NAME),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(code, "read")?;
        // `bytes` counts the terminator, which RegGetValueW guarantees.
        let len = (bytes as usize / 2).saturating_sub(1).min(buf.len());
        Ok(Some(String::from_utf16_lossy(&buf[..len])))
    }

    /// Writes `command` as the `Run` value, making the key if it is missing.
    pub fn write(&self, command: &str) -> Result<(), AutostartError> {
        let mut key = HKEY::default();
        // SAFETY: `key` receives an open handle, closed below.
        let code = unsafe {
            RegCreateKeyExW(
                self.root,
                &HSTRING::from(RUN),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        };
        check(code, "written")?;
        let data: Vec<u8> = command
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        // SAFETY: `key` is open with KEY_SET_VALUE; `data` is a
        // NUL-terminated UTF-16 string, as REG_SZ wants.
        let code =
            unsafe { RegSetValueExW(key, &HSTRING::from(VALUE_NAME), None, REG_SZ, Some(&data)) };
        // SAFETY: the handle opened above, closed once.
        unsafe {
            let _ = RegCloseKey(key);
        }
        check(code, "written")
    }

    /// Deletes the `Run` value; one that isn't there is already deleted.
    pub fn delete(&self) -> Result<(), AutostartError> {
        // SAFETY: NUL-terminated HSTRINGs.
        let code = unsafe {
            RegDeleteKeyValueW(self.root, &HSTRING::from(RUN), &HSTRING::from(VALUE_NAME))
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(code, "deleted")
    }

    /// Whether the user turned Zenith off in Task Manager's startup apps.
    /// Windows then skips the `Run` value; Zenith reports it and never
    /// turns it back on. Anything unreadable counts as not disabled.
    pub fn disabled_by_windows(&self) -> bool {
        let mut buf = [0u8; 16];
        let mut bytes = buf.len() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: `buf` is `bytes` long and outlives the call.
        let code = unsafe {
            RegGetValueW(
                self.root,
                &HSTRING::from(APPROVED),
                &HSTRING::from(VALUE_NAME),
                RRF_RT_REG_BINARY,
                Some(&mut kind),
                Some(buf.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        code == ERROR_SUCCESS && bytes > 0 && approved_says_disabled(buf[0])
    }
}

/// What a start, or the tray's switch, finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// The `Run` value is ours and up to date.
    pub on: bool,
    /// Task Manager's startup apps has Zenith turned off.
    pub disabled_by_windows: bool,
}

/// What a start does to the `Run` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    Nothing,
    /// Missing, or pointing somewhere else (the folder moved): written.
    Write,
    /// The option is off and the value still starts this exe: deleted.
    Delete,
}

/// The command Windows runs at logon: the exe quoted, `--autostart`, and the
/// data folder when it isn't the one beside the exe, so the copy Windows
/// starts reads the same settings as the one that wrote it.
pub fn command(exe: &Path, data_dir: Option<&Path>) -> String {
    let mut command = format!("{} {AUTOSTART_FLAG}", quote(&exe.to_string_lossy()));
    if let Some(dir) = data_dir {
        command.push_str(" --data-dir ");
        command.push_str(&quote(&dir.to_string_lossy()));
    }
    command
}

/// What to do so the `Run` value matches the option `on`. With the option
/// off, a value that starts another copy of Zenith is that copy's and is
/// left alone.
pub fn plan(on: bool, current: Option<&str>, wanted: &str, exe: &Path) -> Fix {
    match (on, current) {
        (true, Some(current)) if current == wanted => Fix::Nothing,
        (true, _) => Fix::Write,
        (false, Some(current)) if starts(current, exe) => Fix::Delete,
        (false, _) => Fix::Nothing,
    }
}

/// Makes the `Run` value under `key` match the option `on` for the exe
/// `exe` (DESIGN §11.1), and says how it was left.
pub fn sync(
    key: &RunKey,
    on: bool,
    exe: &Path,
    data_dir: Option<&Path>,
) -> Result<(Status, Fix), AutostartError> {
    let wanted = command(exe, data_dir);
    let fix = plan(on, key.read()?.as_deref(), &wanted, exe);
    match fix {
        Fix::Write => key.write(&wanted)?,
        Fix::Delete => key.delete()?,
        Fix::Nothing => {}
    }
    let status = Status {
        on,
        disabled_by_windows: on && key.disabled_by_windows(),
    };
    Ok((status, fix))
}

/// How the `Run` value under `key` stands for `exe`, changing nothing: for
/// a start whose settings could not be read.
pub fn status(key: &RunKey, exe: &Path) -> Result<Status, AutostartError> {
    let on = key.read()?.is_some_and(|value| starts(&value, exe));
    Ok(Status {
        on,
        disabled_by_windows: on && key.disabled_by_windows(),
    })
}

/// Whether the command `value` runs `exe`. Windows paths ignore case.
fn starts(value: &str, exe: &Path) -> bool {
    let program = match value.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => value.split(' ').next().unwrap_or(value),
    };
    program.to_lowercase() == exe.to_string_lossy().to_lowercase()
}

/// `text` in quotes as the command line reads it back: a backslash before
/// the closing quote would escape it, so a trailing one is doubled.
fn quote(text: &str) -> String {
    let trailing = text.len() - text.trim_end_matches('\\').len();
    format!("\"{text}{}\"", "\\".repeat(trailing))
}

/// The first byte of a `StartupApproved` entry: 02 (and 06) when enabled,
/// 03 (and 07) when the user turned it off. Seen on this machine as 02 and
/// 03 (FEAT-0027); the low bit is what differs.
fn approved_says_disabled(first: u8) -> bool {
    first & 1 == 1
}

fn check(code: WIN32_ERROR, action: &'static str) -> Result<(), AutostartError> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(AutostartError { action, code })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, RegLoadAppKeyW};

    /// A private hive in a file under target/test-scratch, loaded with
    /// `RegLoadAppKey`: the tests never open the real `Run` key.
    struct Hive {
        key: RunKey,
        dir: PathBuf,
    }

    impl Hive {
        fn new(name: &str) -> Self {
            let dir = std::path::absolute(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../target/test-scratch"
            ))
            .unwrap()
            .join(format!("autostart-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mut root = HKEY::default();
            // SAFETY: `root` receives the hive's open root, closed in drop.
            let code = unsafe {
                RegLoadAppKeyW(
                    &HSTRING::from(dir.join("hive.dat").as_os_str()),
                    &mut root,
                    KEY_ALL_ACCESS.0,
                    0,
                    None,
                )
            };
            assert_eq!(code, ERROR_SUCCESS, "RegLoadAppKeyW");
            Self {
                key: RunKey { root },
                dir,
            }
        }

        fn set_approved(&self, first: u8) {
            let mut key = HKEY::default();
            let data = [first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: our own hive; the handle is closed at once.
            unsafe {
                assert_eq!(
                    RegCreateKeyExW(
                        self.key.root,
                        &HSTRING::from(APPROVED),
                        None,
                        None,
                        REG_OPTION_NON_VOLATILE,
                        KEY_ALL_ACCESS,
                        None,
                        &mut key,
                        None,
                    ),
                    ERROR_SUCCESS
                );
                let set = RegSetValueExW(
                    key,
                    &HSTRING::from(VALUE_NAME),
                    None,
                    windows::Win32::System::Registry::REG_BINARY,
                    Some(&data),
                );
                let _ = RegCloseKey(key);
                assert_eq!(set, ERROR_SUCCESS);
            }
        }
    }

    impl Drop for Hive {
        fn drop(&mut self) {
            // SAFETY: the root opened in `new`; closing the last handle
            // unloads the hive, so its file can go.
            unsafe {
                let _ = RegCloseKey(self.key.root);
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const EXE: &str = r"D:\Tools\Zenith\ZenithDesklet.exe";

    #[test]
    fn the_command_quotes_the_exe_and_names_a_data_folder_only_when_given() {
        assert_eq!(
            command(Path::new(EXE), None),
            r#""D:\Tools\Zenith\ZenithDesklet.exe" --autostart"#
        );
        assert_eq!(
            command(Path::new(EXE), Some(Path::new(r"E:\My Data\zenith"))),
            r#""D:\Tools\Zenith\ZenithDesklet.exe" --autostart --data-dir "E:\My Data\zenith""#
        );
        // A drive's root ends in a backslash, which would escape the quote.
        assert_eq!(quote(r"E:\"), r#""E:\\""#);
    }

    #[test]
    fn the_plan_writes_fixes_and_deletes_only_what_is_ours() {
        let exe = Path::new(EXE);
        let wanted = command(exe, None);
        assert_eq!(plan(true, None, &wanted, exe), Fix::Write);
        assert_eq!(plan(true, Some(&wanted), &wanted, exe), Fix::Nothing);
        // The folder moved: the old path is replaced.
        assert_eq!(
            plan(
                true,
                Some(r#""C:\Old\ZenithDesklet.exe" --autostart"#),
                &wanted,
                exe
            ),
            Fix::Write
        );
        assert_eq!(
            plan(false, Some(&wanted.to_uppercase()), &wanted, exe),
            Fix::Delete
        );
        // Another copy's value is that copy's.
        assert_eq!(
            plan(
                false,
                Some(r#""C:\Other\ZenithDesklet.exe" --autostart"#),
                &wanted,
                exe
            ),
            Fix::Nothing
        );
        assert_eq!(plan(false, None, &wanted, exe), Fix::Nothing);
    }

    #[test]
    fn startup_approved_low_bit_means_turned_off() {
        assert!(!approved_says_disabled(0x02));
        assert!(approved_says_disabled(0x03));
        assert!(!approved_says_disabled(0x06));
        assert!(approved_says_disabled(0x07));
    }

    #[test]
    fn a_missing_run_key_is_nothing_set() {
        let hive = Hive::new("missing");
        assert_eq!(hive.key.read().unwrap(), None);
        hive.key.delete().unwrap();
        assert!(!hive.key.disabled_by_windows());
    }

    #[test]
    fn written_fixed_after_a_move_and_removed() {
        let hive = Hive::new("round-trip");
        let old = Path::new(r"C:\Old\ZenithDesklet.exe");
        let (first, fix) = sync(&hive.key, true, old, None).unwrap();
        assert_eq!((first.on, fix), (true, Fix::Write));
        assert_eq!(
            hive.key.read().unwrap().as_deref(),
            Some(command(old, None).as_str())
        );
        // The same start again changes nothing.
        assert_eq!(sync(&hive.key, true, old, None).unwrap().1, Fix::Nothing);
        // The folder moved.
        let new = Path::new(EXE);
        assert_eq!(sync(&hive.key, true, new, None).unwrap().1, Fix::Write);
        assert_eq!(hive.key.read().unwrap(), Some(command(new, None)));
        assert!(status(&hive.key, new).unwrap().on);
        assert!(!status(&hive.key, old).unwrap().on);
        // Turned off.
        assert_eq!(sync(&hive.key, false, new, None).unwrap().1, Fix::Delete);
        assert_eq!(hive.key.read().unwrap(), None);
        assert!(!status(&hive.key, new).unwrap().on);
    }

    #[test]
    fn turned_off_in_task_manager_is_reported_and_left_so() {
        let hive = Hive::new("approved");
        hive.set_approved(0x03);
        let (status, _) = sync(&hive.key, true, Path::new(EXE), None).unwrap();
        assert!(status.disabled_by_windows);
        // Never turned back on.
        assert!(hive.key.disabled_by_windows());
        hive.set_approved(0x02);
        assert!(!hive.key.disabled_by_windows());
    }
}

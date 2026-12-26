//! What a Log Scroller reads and how (docs/specs/log-scroller.md): its
//! sources, the lines they give, the filters over them and the one
//! timeline they are merged into. No Windows calls and no threads: the app
//! feeds this.

mod line;
mod tail;
mod timeline;

pub use line::{Format, Line, LineReader};
pub use tail::Tail;
pub use timeline::{Matcher, Rule, Timeline, View};
pub use zenith_core::loglevel::Level;

use zenith_core::widget::{Setting, Settings};

/// The most sources a widget has.
pub const MAX_SOURCES: usize = 8;
/// The most filters, and the most highlights, a widget has.
pub const MAX_RULES: usize = 16;
/// The longest path, host, channel or command, in characters.
const MAX_TEXT: usize = 1024;
/// The longest label, in characters.
const MAX_LABEL: usize = 24;

/// Where lines come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Zenith's own log: every category, or one.
    Zenith {
        category: Option<String>,
    },
    EventLog {
        channel: String,
    },
    File {
        path: String,
    },
    /// The newest file in `path` whose name matches `pattern`.
    Folder {
        path: String,
        pattern: String,
    },
    /// A file inside WSL: in `distro`, or the default one.
    Wsl {
        distro: Option<String>,
        path: String,
    },
    /// A file on another machine, through Windows' `ssh`.
    Ssh {
        host: String,
        path: String,
    },
    /// What a program prints.
    Command {
        command: String,
    },
}

/// A program to start and its arguments, each passed whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub exe: String,
    pub args: Vec<String>,
}

impl Kind {
    /// The kind's name in `layout.toml`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Zenith { .. } => "zenith",
            Self::EventLog { .. } => "eventlog",
            Self::File { .. } => "file",
            Self::Folder { .. } => "folder",
            Self::Wsl { .. } => "wsl",
            Self::Ssh { .. } => "ssh",
            Self::Command { .. } => "command",
        }
    }

    /// What `approvals.toml` knows it by: the kind and everything that
    /// decides what is read. `None` needs no approval.
    pub fn identity(&self) -> Option<String> {
        let what = match self {
            Self::Zenith { .. } => return None,
            Self::EventLog { channel } => channel.clone(),
            Self::File { path } => path.clone(),
            Self::Folder { path, pattern } => format!("{path}|{pattern}"),
            Self::Wsl { distro, path } => {
                format!("{}|{path}", distro.as_deref().unwrap_or_default())
            }
            Self::Ssh { host, path } => format!("{host}|{path}"),
            Self::Command { command } => command.clone(),
        };
        Some(format!("{}:{what}", self.name()))
    }

    /// Whether it starts a program, which a pack may never bring.
    pub fn starts_a_program(&self) -> bool {
        matches!(
            self,
            Self::Wsl { .. } | Self::Ssh { .. } | Self::Command { .. }
        )
    }

    /// The program that prints its lines, the last `lines` first; `None`
    /// for a kind that needs none.
    pub fn program(&self, lines: usize) -> Option<Program> {
        let text = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let lines = lines.to_string();
        match self {
            Self::Wsl { distro, path } => {
                let mut args = Vec::new();
                if let Some(distro) = distro {
                    args.extend(text(&["--distribution", distro]));
                }
                args.extend(text(&["--exec", "tail", "-n", &lines, "-F", "--", path]));
                Some(Program {
                    exe: "wsl.exe".into(),
                    args,
                })
            }
            Self::Ssh { host, path } => {
                let mut args = text(&["-T"]);
                for option in [
                    "BatchMode=yes",
                    "ConnectTimeout=10",
                    "ServerAliveInterval=15",
                    "ServerAliveCountMax=3",
                    "ClearAllForwardings=yes",
                ] {
                    args.extend(text(&["-o", option]));
                }
                args.extend(text(&["--", host]));
                args.push(format!("tail -n {lines} -F -- {}", for_posix_shell(path)));
                Some(Program {
                    exe: "ssh.exe".into(),
                    args,
                })
            }
            Self::Command { command } => {
                let mut words = split_command(command).into_iter();
                Some(Program {
                    exe: words.next()?,
                    args: words.collect(),
                })
            }
            _ => None,
        }
    }
}

/// `path` as one word of the remote shell, whatever is in it. `~/` at its
/// start still means the home folder.
fn for_posix_shell(path: &str) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    match path.strip_prefix("~/") {
        Some(rest) => format!("\"$HOME\"/{}", quote(rest)),
        None => quote(path),
    }
}

/// The words of a command line, by the rules Windows' own programs split
/// theirs with: spaces end a word outside double quotes, and backslashes
/// are themselves unless they come before a quote.
pub fn split_command(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut started, mut quoted, mut slashes) = (false, false, 0);
    for c in text.chars() {
        if c == '\\' {
            slashes += 1;
            started = true;
            continue;
        }
        if c == '"' {
            word.extend(std::iter::repeat_n('\\', slashes / 2));
            if slashes % 2 == 1 {
                word.push('"');
            } else {
                quoted = !quoted;
            }
            slashes = 0;
            started = true;
            continue;
        }
        word.extend(std::iter::repeat_n('\\', slashes));
        slashes = 0;
        if c.is_whitespace() && !quoted {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
        } else {
            word.push(c);
            started = true;
        }
    }
    word.extend(std::iter::repeat_n('\\', slashes));
    if started {
        words.push(word);
    }
    words
}

/// One source of a Log Scroller.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub kind: Kind,
    /// Shown with its lines; the kind's name when the user gave none.
    pub label: String,
    /// The token its tag is drawn in.
    pub color: String,
    /// Lines under this level are left out.
    pub min_level: Option<Level>,
    /// `auto`, `plain`, `json` or a pattern, as written.
    pub format: String,
}

/// The tokens a tag or a highlight may be drawn in.
pub const COLORS: &[&str] = &["accent", "accent_alt", "text_dim", "warn", "crit"];

impl Source {
    /// Reads one of `sources`; the error is for the user to read.
    pub fn read(table: &Settings) -> Result<Self, String> {
        let name = text(table, "kind")?.ok_or("a source needs a kind")?;
        let need = |key: &str| {
            text(table, key)?.ok_or_else(|| format!("a source of kind {name} needs {key}"))
        };
        let kind = match name.as_str() {
            "zenith" => Kind::Zenith {
                category: text(table, "category")?,
            },
            "eventlog" => Kind::EventLog {
                channel: need("channel")?,
            },
            "file" => Kind::File {
                path: absolute(need("path")?)?,
            },
            "folder" => Kind::Folder {
                path: absolute(need("path")?)?,
                pattern: text(table, "pattern")?.unwrap_or_else(|| "*.log".into()),
            },
            "wsl" => Kind::Wsl {
                distro: match text(table, "distro")? {
                    Some(distro) => Some(not_an_option("distro", distro)?),
                    None => None,
                },
                path: need("path")?,
            },
            "ssh" => {
                let host = not_an_option("host", need("host")?)?;
                if host.contains(char::is_whitespace) {
                    return Err("host can't have a space in it".into());
                }
                Kind::Ssh {
                    host,
                    path: need("path")?,
                }
            }
            "command" => {
                let command = need("command")?;
                if split_command(&command).first().is_none_or(String::is_empty) {
                    return Err("command names no program".into());
                }
                Kind::Command { command }
            }
            other => return Err(format!("{other} is not a kind of source")),
        };
        let label = text(table, "label")?.unwrap_or_else(|| name.clone());
        if label.chars().count() > MAX_LABEL {
            return Err(format!("label is longer than {MAX_LABEL} characters"));
        }
        let format = text(table, "format")?.unwrap_or_else(|| "auto".into());
        Format::new(&format)?;
        Ok(Self {
            kind,
            label,
            color: color(table, "accent")?,
            min_level: match text(table, "min_level")? {
                Some(level) => {
                    Some(Level::parse(&level).ok_or_else(|| format!("{level} is not a level"))?)
                }
                None => None,
            },
            format,
        })
    }
}

/// A short text without control characters; empty is as if it were not
/// there.
fn text(table: &Settings, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Setting::Text(text)) if text.trim().is_empty() => Ok(None),
        Some(Setting::Text(text)) => {
            if text.chars().any(char::is_control) {
                Err(format!("{key} has a character it can't have"))
            } else if text.chars().count() > MAX_TEXT {
                Err(format!("{key} is longer than {MAX_TEXT} characters"))
            } else {
                Ok(Some(text.trim().to_owned()))
            }
        }
        Some(_) => Err(format!("{key} must be text")),
    }
}

fn color(table: &Settings, default: &str) -> Result<String, String> {
    let color = text(table, "color")?.unwrap_or_else(|| default.into());
    if COLORS.contains(&color.as_str()) {
        Ok(color)
    } else {
        Err(format!("color must be one of {}", COLORS.join(", ")))
    }
}

/// `value`, unless the program it is handed to would take it for one of
/// its options.
fn not_an_option(key: &str, value: String) -> Result<String, String> {
    if value.starts_with('-') {
        Err(format!("{key} can't start with -"))
    } else {
        Ok(value)
    }
}

/// `path` if it is whole (`D:\logs\web.log`, `\\server\share\web.log`) and
/// no Windows device.
pub(crate) fn absolute(path: String) -> Result<String, String> {
    let b = path.as_bytes();
    let drive =
        b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let share = path.starts_with(r"\\") && !path[2..].starts_with(['.', '?', '\\']);
    if drive || share {
        Ok(path)
    } else {
        Err(r"path must be a whole one, such as D:\logs\web.log".into())
    }
}

/// `*` for any text and `?` for one character, as in Explorer.
pub fn matches(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut i, mut j) = (0, 0);
    // Where the last `*` was, and how much of the name it has taken.
    let mut star: Option<(usize, usize)> = None;
    while j < n.len() {
        if p.get(i) == Some(&'*') {
            star = Some((i, j));
            i += 1;
        } else if p.get(i).is_some_and(|c| *c == '?' || *c == n[j]) {
            i += 1;
            j += 1;
        } else if let Some((at, taken)) = star {
            star = Some((at, taken + 1));
            i = at + 1;
            j = taken + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> Result<Source, String> {
        Source::read(
            &pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Setting::Text((*v).to_owned())))
                .collect(),
        )
    }

    #[test]
    fn a_source_is_read_with_its_defaults() {
        let source = read(&[("kind", "eventlog"), ("channel", "System")]).unwrap();
        assert_eq!(source.label, "eventlog");
        assert_eq!((source.color.as_str(), source.min_level), ("accent", None));
        assert_eq!(source.kind.identity().unwrap(), "eventlog:System");
        assert_eq!(source.kind.program(10), None);
        // Zenith's own needs nobody's approval.
        assert_eq!(read(&[("kind", "zenith")]).unwrap().kind.identity(), None);
    }

    #[test]
    fn what_can_not_be_read_says_why() {
        for (pairs, wanted) in [
            (&[("kind", "ftp")][..], "not a kind"),
            (&[("kind", "file")], "needs path"),
            (&[("kind", "file"), ("path", r"logs\a.log")], "whole one"),
            (
                &[("kind", "file"), ("path", r"\\.\PhysicalDrive0")],
                "whole one",
            ),
            (&[("kind", "file"), ("path", r"\\?\C:\a.log")], "whole one"),
            (&[("kind", "file"), ("path", "C:\\a\nb")], "can't have"),
            (&[("kind", "ssh"), ("path", "/a")], "needs host"),
            (&[("kind", "command"), ("command", "\"\" x")], "no program"),
            (&[("kind", "zenith"), ("color", "pink")], "color must be"),
            (&[("kind", "zenith"), ("min_level", "loud")], "not a level"),
            (&[("kind", "zenith"), ("format", "(")], "pattern"),
        ] {
            let e = read(pairs).unwrap_err();
            assert!(e.contains(wanted), "{pairs:?}: {e}");
        }
    }

    #[test]
    fn a_host_or_a_path_never_becomes_an_option_or_a_second_command() {
        for host in ["-oProxyCommand=calc", "a b", "a\tb"] {
            assert!(read(&[("kind", "ssh"), ("host", host), ("path", "/a")]).is_err());
        }
        assert!(read(&[("kind", "wsl"), ("distro", "--shutdown"), ("path", "/a")]).is_err());
        let args = |path: &str| {
            read(&[("kind", "ssh"), ("host", "me@web"), ("path", path)])
                .unwrap()
                .kind
                .program(100)
                .unwrap()
                .args
        };
        let plain = args("/var/log/syslog");
        assert_eq!(plain[plain.len() - 3..plain.len() - 1], ["--", "me@web"]);
        assert_eq!(plain.last().unwrap(), "tail -n 100 -F -- '/var/log/syslog'");
        assert!(plain.contains(&"BatchMode=yes".to_owned()));
        assert_eq!(
            args("/a'; rm -rf ~; '$(id)").last().unwrap(),
            r"tail -n 100 -F -- '/a'\''; rm -rf ~; '\''$(id)'"
        );
        assert_eq!(
            args("~/app log.txt").last().unwrap(),
            "tail -n 100 -F -- \"$HOME\"/'app log.txt'"
        );
        // WSL is given the path as one argument, with no shell between.
        let wsl = read(&[("kind", "wsl"), ("path", "-f $(id)")]).unwrap();
        assert_eq!(
            wsl.kind.program(5).unwrap().args,
            ["--exec", "tail", "-n", "5", "-F", "--", "-f $(id)"]
        );
    }

    #[test]
    fn a_command_is_split_as_windows_does_and_never_by_a_shell() {
        for (text, words) in [
            ("docker logs -f web", &["docker", "logs", "-f", "web"][..]),
            (
                r#""C:\Program Files\a.exe" "two words" x"#,
                &[r"C:\Program Files\a.exe", "two words", "x"],
            ),
            (r#"a "" b"#, &["a", "", "b"]),
            (r#"a \"b\" c\d\\"#, &["a", "\"b\"", r"c\d\\"]),
            (r#"a "b\\" c"#, &["a", r"b\", "c"]),
            ("a | b & c > d", &["a", "|", "b", "&", "c", ">", "d"]),
            ("   ", &[]),
        ] {
            assert_eq!(split_command(text), words, "{text}");
        }
    }

    #[test]
    fn anything_that_changes_what_is_read_changes_its_identity() {
        let id = |pairs: &[(&str, &str)]| read(pairs).unwrap().kind.identity().unwrap();
        let a = id(&[("kind", "ssh"), ("host", "a"), ("path", "/x")]);
        assert_ne!(a, id(&[("kind", "ssh"), ("host", "b"), ("path", "/x")]));
        assert_ne!(a, id(&[("kind", "ssh"), ("host", "a"), ("path", "/y")]));
        // How it is shown does not.
        assert_eq!(
            a,
            id(&[
                ("kind", "ssh"),
                ("host", "a"),
                ("path", "/x"),
                ("label", "web")
            ])
        );
    }
}

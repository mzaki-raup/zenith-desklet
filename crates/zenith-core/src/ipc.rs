//! The settings pipe's messages and frames (docs/specs/settings-app.md
//! §4.1). The pipe itself is Windows code and lives in
//! `zenith-platform-win`; what crosses it is defined here, so both ends and
//! the self-test agree.
//!
//! A frame is a `u32` little-endian length, a kind byte and the body. A
//! message's body is a small TOML document whose `kind` names it.

use std::io::{self, Read, Write};
use std::path::Path;

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::config::AppTheme;

/// The most a frame's body may hold: a snapshot of a large widget.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
/// The most a message's body may hold.
pub const MAX_MESSAGE: usize = 64 * 1024;

const KIND_MESSAGE: u8 = 0;
const KIND_SNAPSHOT: u8 = 1;

/// Something that crossed the pipe.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Message(Message),
    /// A widget's pixels (FEAT-0031); kept as bytes until the Desktop page
    /// reads them.
    Snapshot(Vec<u8>),
}

/// A message, from the settings window (`Hello`) or from the host (the
/// rest).
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The settings window's first message: its version.
    Hello { version: String },
    /// The host's answer to `Hello`: its version. A different version from
    /// the window's means one side was updated.
    Welcome { version: String },
    /// What the window shows, sent after `Welcome` and after every change.
    State(State),
    /// An edit the host could not apply, and why, for the page to show.
    Refused { reason: String },
    /// The user asked for Settings again: come to the front.
    Focus,
    /// Zenith was exited on purpose: the window closes too.
    Exit,
}

/// The host's settings as the window shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub theme: AppTheme,
    pub instances: Vec<InstanceInfo>,
}

/// One widget instance as the window lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceInfo {
    pub id: String,
    pub type_id: String,
    /// The user's name for it, if they gave one.
    pub name: Option<String>,
    /// Not closed from its menu.
    pub visible: bool,
}

/// Why a frame could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// The other end closed the pipe between frames.
    #[error("the other end closed the connection")]
    Closed,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("a frame of {0} bytes is over the limit")]
    TooLarge(usize),
    #[error("a frame of unknown kind {0}")]
    UnknownKind(u8),
    #[error("a message that can't be read: {0}")]
    Bad(String),
}

/// The pipe a host serves for the settings window: one per Windows session
/// and data folder, so two portable copies never talk to each other and a
/// window finds a restarted host without being told its process id.
pub fn pipe_name(session: u32, data_dir: &Path) -> String {
    format!(
        "ZenithDesklet.Settings.{session}.{:016x}",
        folder_hash(data_dir)
    )
}

/// FNV-1a over the folder's path, case ignored as Windows ignores it. A
/// fixed function, so every build agrees.
fn folder_hash(folder: &Path) -> u64 {
    folder
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Writes `message` as one frame.
pub fn write_message(to: &mut impl Write, message: &Message) -> Result<(), IpcError> {
    let body = encode(message);
    if body.len() > MAX_MESSAGE {
        return Err(IpcError::TooLarge(body.len()));
    }
    write_frame(to, KIND_MESSAGE, body.as_bytes())
}

fn write_frame(to: &mut impl Write, kind: u8, body: &[u8]) -> Result<(), IpcError> {
    let len = u32::try_from(body.len()).map_err(|_| IpcError::TooLarge(body.len()))?;
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.push(kind);
    frame.extend_from_slice(body);
    to.write_all(&frame)?;
    to.flush()?;
    Ok(())
}

/// Reads one frame. The length is checked before anything is allocated.
pub fn read_frame(from: &mut impl Read) -> Result<Frame, IpcError> {
    let mut head = [0u8; 5];
    let mut got = 0;
    while got < head.len() {
        match from.read(&mut head[got..]) {
            Ok(0) if got == 0 => return Err(IpcError::Closed),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let limit = match head[4] {
        KIND_MESSAGE => MAX_MESSAGE,
        KIND_SNAPSHOT => MAX_FRAME,
        kind => return Err(IpcError::UnknownKind(kind)),
    };
    if len > limit {
        return Err(IpcError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    from.read_exact(&mut body)?;
    if head[4] == KIND_SNAPSHOT {
        return Ok(Frame::Snapshot(body));
    }
    let text = String::from_utf8(body).map_err(|_| IpcError::Bad("not UTF-8".into()))?;
    decode(&text).map(Frame::Message)
}

fn encode(message: &Message) -> String {
    let mut doc = DocumentMut::new();
    let kind = match message {
        Message::Hello { version } => {
            doc["version"] = value(version.as_str());
            "hello"
        }
        Message::Welcome { version } => {
            doc["version"] = value(version.as_str());
            "welcome"
        }
        Message::State(state) => {
            doc["theme"] = value(state.theme.as_str());
            let mut list = ArrayOfTables::new();
            for instance in &state.instances {
                let mut table = Table::new();
                table["id"] = value(instance.id.as_str());
                table["type"] = value(instance.type_id.as_str());
                if let Some(name) = &instance.name {
                    table["name"] = value(name.as_str());
                }
                table["visible"] = value(instance.visible);
                list.push(table);
            }
            doc["instance"] = Item::ArrayOfTables(list);
            "state"
        }
        Message::Refused { reason } => {
            doc["reason"] = value(reason.as_str());
            "refused"
        }
        Message::Focus => "focus",
        Message::Exit => "exit",
    };
    // `kind` first, so a message reads well in a log.
    let mut out = format!("kind = \"{kind}\"\n");
    out.push_str(&doc.to_string());
    out
}

fn decode(text: &str) -> Result<Message, IpcError> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| IpcError::Bad(e.to_string()))?;
    let string = |table: &Table, key: &str| -> Result<String, IpcError> {
        table
            .get(key)
            .and_then(Item::as_str)
            .map(str::to_string)
            .ok_or_else(|| IpcError::Bad(format!("`{key}` is missing or not text")))
    };
    let root = doc.as_table();
    Ok(match string(root, "kind")?.as_str() {
        "hello" => Message::Hello {
            version: string(root, "version")?,
        },
        "welcome" => Message::Welcome {
            version: string(root, "version")?,
        },
        "state" => {
            let theme = AppTheme::parse(&string(root, "theme")?)
                .ok_or_else(|| IpcError::Bad("an unknown theme".into()))?;
            let mut instances = Vec::new();
            if let Some(item) = root.get("instance") {
                let list = item
                    .as_array_of_tables()
                    .ok_or_else(|| IpcError::Bad("`instance` is not a list of tables".into()))?;
                for table in list {
                    instances.push(InstanceInfo {
                        id: string(table, "id")?,
                        type_id: string(table, "type")?,
                        name: table.get("name").and_then(Item::as_str).map(str::to_string),
                        visible: table
                            .get("visible")
                            .and_then(Item::as_bool)
                            .ok_or_else(|| IpcError::Bad("`visible` is missing".into()))?,
                    });
                }
            }
            Message::State(State { theme, instances })
        }
        "refused" => Message::Refused {
            reason: string(root, "reason")?,
        },
        "focus" => Message::Focus,
        "exit" => Message::Exit,
        other => return Err(IpcError::Bad(format!("unknown message `{other}`"))),
    })
}

/// One of every message, for the round-trip tests and the self-test.
pub fn samples() -> Vec<Message> {
    vec![
        Message::Hello {
            version: "1.2.3".into(),
        },
        Message::Welcome {
            version: "1.2.3".into(),
        },
        Message::State(State {
            theme: AppTheme::Light,
            instances: vec![
                InstanceInfo {
                    id: "clock#1".into(),
                    type_id: "zenith-nova/clock".into(),
                    name: Some("Tokyo \"東京\"".into()),
                    visible: true,
                },
                InstanceInfo {
                    id: "volume#1".into(),
                    type_id: "zenith-nova/volume".into(),
                    name: None,
                    visible: false,
                },
            ],
        }),
        Message::State(State {
            theme: AppTheme::System,
            instances: Vec::new(),
        }),
        Message::Refused {
            reason: "the Run value could not be written".into(),
        },
        Message::Focus,
        Message::Exit,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32).to_le_bytes().to_vec();
        out.push(kind);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn every_message_comes_back_as_it_was_sent() {
        let mut wire = Vec::new();
        for message in samples() {
            write_message(&mut wire, &message).unwrap();
        }
        let mut from = Cursor::new(wire);
        for message in samples() {
            assert_eq!(read_frame(&mut from).unwrap(), Frame::Message(message));
        }
        assert!(matches!(read_frame(&mut from), Err(IpcError::Closed)));
    }

    #[test]
    fn a_frame_over_its_limit_is_refused_before_anything_is_read() {
        let mut head = ((MAX_MESSAGE + 1) as u32).to_le_bytes().to_vec();
        head.push(KIND_MESSAGE);
        assert!(matches!(
            read_frame(&mut Cursor::new(head)),
            Err(IpcError::TooLarge(n)) if n == MAX_MESSAGE + 1
        ));
        let mut head = ((MAX_FRAME + 1) as u32).to_le_bytes().to_vec();
        head.push(KIND_SNAPSHOT);
        assert!(matches!(
            read_frame(&mut Cursor::new(head)),
            Err(IpcError::TooLarge(_))
        ));
    }

    #[test]
    fn an_unknown_kind_or_a_bad_body_is_an_error_not_a_panic() {
        let cases: [(Vec<u8>, &str); 5] = [
            (frame(7, b"x"), "unknown kind"),
            (frame(KIND_MESSAGE, &[0xff, 0xfe]), "not UTF-8"),
            (frame(KIND_MESSAGE, b"kind = "), "not TOML"),
            (frame(KIND_MESSAGE, b"kind = \"launch\""), "unknown message"),
            (frame(KIND_MESSAGE, b"kind = \"hello\""), "no version"),
        ];
        for (bytes, case) in cases {
            assert!(read_frame(&mut Cursor::new(bytes)).is_err(), "{case}");
        }
        // Cut short inside a frame: an error, not a clean close.
        let mut short = frame(KIND_MESSAGE, b"kind = \"focus\"");
        short.truncate(8);
        assert!(matches!(
            read_frame(&mut Cursor::new(short)),
            Err(IpcError::Io(_))
        ));
    }

    #[test]
    fn a_snapshot_is_kept_as_bytes() {
        let bytes = frame(KIND_SNAPSHOT, &[1, 2, 3]);
        assert_eq!(
            read_frame(&mut Cursor::new(bytes)).unwrap(),
            Frame::Snapshot(vec![1, 2, 3])
        );
    }

    #[test]
    fn the_pipe_name_is_per_session_and_folder_whatever_the_case() {
        let a = pipe_name(1, Path::new(r"D:\Apps\Zenith\ZenithDeskletData"));
        assert_eq!(
            a,
            pipe_name(1, Path::new(r"d:\apps\zenith\zenithdeskletdata"))
        );
        assert_ne!(
            a,
            pipe_name(2, Path::new(r"D:\Apps\Zenith\ZenithDeskletData"))
        );
        assert_ne!(a, pipe_name(1, Path::new(r"D:\Other\ZenithDeskletData")));
        assert!(a.starts_with("ZenithDesklet.Settings.1."));
    }
}

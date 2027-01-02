//! The window's end of the settings pipe: one thread, `settings-pipe`, that
//! connects, says `Hello`, reads what the host sends, and connects again a
//! second after the host goes (docs/specs/settings-app.md §4.1); and for
//! each connection one `settings-pipe-out` thread that writes what the
//! window sends, so the UI thread never waits on the pipe.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use zenith_core::ipc::{self, Frame, IpcError, LogsInfo, Message, Snapshot, State};

use crate::{Connect, Link, WindowCall};

/// How long the window waits before trying the host again.
const RETRY: Duration = Duration::from_secs(1);
/// Messages waiting to be written; a drag sends one a frame.
const OUTBOX: usize = 64;

/// Zenith's answer to an export or an import.
pub struct PackDone {
    pub ok: bool,
    /// An export's answer, not an import's.
    pub exported: bool,
    pub text: String,
    /// What was left out or renamed.
    pub notes: Vec<String>,
}

/// What the pipe thread has heard, for the UI thread to show.
#[derive(Default)]
pub struct Shared {
    pub status: Status,
    /// The host's settings, once it has sent them.
    pub state: Option<Arc<State>>,
    /// How many `State`s have come, so the page knows one has.
    pub states: u64,
    /// How many connections there have been: the page subscribes again on
    /// each.
    pub connection: u64,
    /// The newest snapshot of each widget not yet taken by the page.
    pub snapshots: BTreeMap<String, Snapshot>,
    /// Why Zenith refused the last change it refused, for the page that
    /// asked to show; cleared by the page when it asks again.
    pub refused: Option<String>,
    /// The widget whose Edit in Settings was chosen, until the window has
    /// shown it.
    pub edit: Option<String>,
    /// The answer to the Import / Export page's last ask, until the page
    /// has taken it.
    pub pack_done: Option<PackDone>,
    /// The answer to the Log Scroller dialog's last ask, until it has
    /// taken it.
    pub logs: Option<LogsInfo>,
    /// The newest answer for the Data & Privacy page, until it has taken
    /// it.
    pub privacy: Option<zenith_core::ipc::PrivacyInfo>,
    /// The newest answer for the Updates page, until it has taken it.
    pub update: Option<zenith_core::ipc::UpdateInfo>,
    /// Where to send a message while connected.
    outbox: Option<SyncSender<Message>>,
}

impl Shared {
    /// Sends `message` to the host if connected; dropped, and logged, if
    /// not, or if the host has stopped reading.
    pub fn send(&self, message: Message) {
        let Some(outbox) = &self.outbox else {
            tracing::debug!(target: "activity", "settings: {message:?} not sent: not connected");
            return;
        };
        if let Err(TrySendError::Full(m)) = outbox.try_send(message) {
            tracing::warn!(target: "error", "settings: {m:?} was dropped; Zenith is not reading");
        }
    }
}

/// What the host can ask of the window itself.
pub struct Calls {
    pub raise: WindowCall,
    pub close: WindowCall,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// No host yet, or it went: trying every second.
    #[default]
    Connecting,
    Connected,
    /// The host runs another version: one side was updated.
    Mismatch {
        host: String,
    },
}

/// Starts the pipe thread. It runs until the process ends, or until the
/// host says Zenith is exiting.
pub fn start(
    connect: Connect,
    calls: Calls,
    version: String,
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("settings-pipe".into())
        .spawn(move || serve(&connect, &calls, &version, &shared, &ctx))
        .map(|_| ())
}

/// The window's half of the shared state, and the context to repaint
/// when it changes.
struct Window<'a> {
    shared: &'a Mutex<Shared>,
    ctx: &'a egui::Context,
}

impl Window<'_> {
    /// Changes what the window shows, and asks it to draw again.
    fn set(&self, change: impl FnOnce(&mut Shared)) {
        change(&mut self.shared.lock().unwrap_or_else(|e| e.into_inner()));
        self.ctx.request_repaint();
    }
}

fn serve(
    connect: &Connect,
    calls: &Calls,
    version: &str,
    shared: &Mutex<Shared>,
    ctx: &egui::Context,
) {
    let window = Window { shared, ctx };
    let mut waiting_said = false;
    loop {
        let mut link = match connect() {
            Ok(link) => link,
            Err(e) => {
                if !waiting_said {
                    tracing::info!(target: "activity", "settings: Zenith is not answering yet ({e}); trying every second");
                    waiting_said = true;
                }
                std::thread::sleep(RETRY);
                continue;
            }
        };
        waiting_said = false;
        let hello = Message::Hello {
            version: version.to_string(),
        };
        if let Err(e) = ipc::write_message(&mut link.write, &hello) {
            tracing::warn!(target: "error", "settings: the hello was not sent: {e}");
            std::thread::sleep(RETRY);
            continue;
        }
        tracing::info!(target: "activity", "settings: connected to Zenith");
        let Link { mut read, write } = link;
        let (outbox, out_rx) = sync_channel(OUTBOX);
        if let Err(e) = std::thread::Builder::new()
            .name("settings-pipe-out".into())
            .spawn(move || write_until_closed(write, &out_rx))
        {
            tracing::error!(target: "error", "settings: the pipe's writing thread could not start: {e}");
        }
        window.set(|s| {
            s.outbox = Some(outbox);
            s.connection += 1;
        });
        if read_until_gone(&mut read, calls, version, &window) {
            (calls.close)();
            return;
        }
        // Dropping the outbox ends the writing thread.
        window.set(|s| {
            s.status = Status::Connecting;
            s.state = None;
            s.outbox = None;
            s.snapshots.clear();
        });
        tracing::info!(target: "activity", "settings: Zenith went away; reconnecting");
        std::thread::sleep(RETRY);
    }
}

/// Writes each message the window sends until the connection's outbox is
/// dropped, or the pipe breaks.
fn write_until_closed(mut write: Box<dyn Write + Send>, outbox: &Receiver<Message>) {
    for message in outbox {
        if let Err(e) = ipc::write_message(&mut write, &message) {
            tracing::debug!(target: "activity", "settings: {message:?} not sent: {e}");
            return;
        }
    }
}

/// Reads frames until the connection ends. `true` if the host said Zenith
/// is exiting.
fn read_until_gone(
    read: &mut Box<dyn Read + Send>,
    calls: &Calls,
    version: &str,
    window: &Window,
) -> bool {
    loop {
        let message = match ipc::read_frame(read) {
            Ok(Frame::Message(message)) => message,
            Ok(Frame::Snapshot(snapshot)) => {
                window.set(|s| {
                    s.snapshots.insert(snapshot.id.clone(), snapshot);
                });
                continue;
            }
            Err(IpcError::Closed) => return false,
            Err(e) => {
                tracing::error!(target: "error", "settings: the connection to Zenith broke: {e}");
                return false;
            }
        };
        match message {
            Message::Welcome { version: host } if host == version => {
                window.set(|s| s.status = Status::Connected);
            }
            Message::Welcome { version: host } => {
                tracing::warn!(target: "activity", "settings: Zenith runs {host}, this window {version}");
                window.set(|s| s.status = Status::Mismatch { host });
            }
            Message::State(state) => window.set(|s| {
                s.state = Some(Arc::from(state));
                s.states += 1;
            }),
            Message::Focus => (calls.raise)(),
            Message::Edit { id } => window.set(|s| s.edit = Some(id)),
            Message::Exit => return true,
            Message::Logs(logs) => window.set(|s| s.logs = Some(*logs)),
            Message::Privacy(info) => window.set(|s| s.privacy = Some(*info)),
            Message::Update(info) => window.set(|s| s.update = Some(*info)),
            Message::Refused { reason } => {
                tracing::warn!(target: "activity", "settings: Zenith refused a change: {reason}");
                window.set(|s| s.refused = Some(reason));
            }
            Message::PackDone {
                ok,
                exported,
                text,
                notes,
            } => window.set(|s| {
                s.pack_done = Some(PackDone {
                    ok,
                    exported,
                    text,
                    notes,
                });
            }),
            Message::Hello { .. }
            | Message::Subscribe
            | Message::Unsubscribe
            | Message::Place { .. }
            | Message::Change { .. }
            | Message::SetAppearance(_)
            | Message::SetFonts(_)
            | Message::SetStartup(_)
            | Message::SetRecovery(_)
            | Message::SetLogLevels { .. }
            | Message::Add { .. }
            | Message::Gallery
            | Message::AskLogs { .. }
            | Message::SetPrivacy(_)
            | Message::AskPrivacy
            | Message::AskUpdate
            | Message::SetUpdate(_)
            | Message::Updater(_)
            | Message::FindPlace { .. }
            | Message::Locate
            | Message::ImportBackdrop { .. }
            | Message::Skin(_)
            | Message::Pack(_) => {
                tracing::warn!(target: "error", "settings: the host sent {message:?}; ignored");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A connection that delivers `messages` and then ends, as a host
    /// that stops would.
    fn host_saying(messages: &[Message]) -> Link {
        let mut bytes = Vec::new();
        for message in messages {
            ipc::write_message(&mut bytes, message).expect("encode");
        }
        Link {
            read: Box::new(Cursor::new(bytes)),
            write: Box::new(io::sink()),
        }
    }

    fn counter(count: &Arc<AtomicUsize>) -> WindowCall {
        let count = Arc::clone(count);
        Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn a_refusal_is_kept_with_its_reason_for_the_page_to_show() {
        let reason = "Start with Windows couldn't be turned on: Access is denied.";
        let said = [
            Message::Welcome {
                version: "1".into(),
            },
            Message::Refused {
                reason: reason.into(),
            },
            Message::Exit,
        ];
        let connect: Connect = Box::new(move || Ok(host_saying(&said)));
        let none = Arc::new(AtomicUsize::new(0));
        let calls = Calls {
            raise: counter(&none),
            close: counter(&none),
        };
        let shared = Mutex::new(Shared::default());
        serve(&connect, &calls, "1", &shared, &egui::Context::default());
        assert_eq!(
            shared.lock().expect("lock").refused.as_deref(),
            Some(reason)
        );
    }

    #[test]
    fn the_window_reconnects_after_the_host_goes_and_obeys_focus_and_exit() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let tries = Arc::clone(&attempts);
        let connect: Connect = Box::new(move || match tries.fetch_add(1, Ordering::SeqCst) {
            0 => Err(io::Error::from(io::ErrorKind::NotFound)),
            1 => {
                let mut link = host_saying(&[
                    Message::Welcome {
                        version: "1".into(),
                    },
                    Message::Focus,
                    Message::Edit {
                        id: "clock#2".into(),
                    },
                ]);
                let mut bytes = Vec::new();
                link.read.read_to_end(&mut bytes).expect("read");
                ipc::write_snapshot(&mut bytes, &ipc::sample_snapshot()).expect("encode");
                link.read = Box::new(Cursor::new(bytes));
                Ok(link)
            }
            _ => Ok(host_saying(&[Message::Exit])),
        });
        let (raised, closed) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let calls = Calls {
            raise: counter(&raised),
            close: counter(&closed),
        };
        let shared = Mutex::new(Shared::default());

        // Returns only on Exit: no host, then one that goes, then one that exits.
        serve(&connect, &calls, "1", &shared, &egui::Context::default());

        assert_eq!(attempts.load(Ordering::SeqCst), 3);
        assert_eq!(raised.load(Ordering::SeqCst), 1);
        assert_eq!(closed.load(Ordering::SeqCst), 1);
        let shared = shared.lock().expect("lock");
        assert_eq!(shared.status, Status::Connecting);
        assert!(shared.state.is_none());
        assert_eq!(shared.connection, 2);
        // Kept for the window to show, whatever became of the host.
        assert_eq!(shared.edit.as_deref(), Some("clock#2"));
        // Kept until the host went; then dropped with its widgets.
        assert!(shared.snapshots.is_empty());
    }
}

//! The window's end of the settings pipe: one thread, `settings-pipe`, that
//! connects, says `Hello`, reads what the host sends, and connects again a
//! second after the host goes (docs/specs/settings-app.md §4.1).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use zenith_core::ipc::{self, Frame, IpcError, Message, State};

use crate::{Connect, Link, WindowCall};

/// How long the window waits before trying the host again.
const RETRY: Duration = Duration::from_secs(1);

/// What the pipe thread has heard, for the UI thread to show.
#[derive(Default)]
pub struct Shared {
    pub status: Status,
    /// The host's settings, once it has sent them.
    pub state: Option<State>,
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
        if read_until_gone(&mut link, calls, version, &window) {
            (calls.close)();
            return;
        }
        window.set(|s| {
            s.status = Status::Connecting;
            s.state = None;
        });
        tracing::info!(target: "activity", "settings: Zenith went away; reconnecting");
        std::thread::sleep(RETRY);
    }
}

/// Reads frames until the connection ends. `true` if the host said Zenith
/// is exiting.
fn read_until_gone(link: &mut Link, calls: &Calls, version: &str, window: &Window) -> bool {
    loop {
        let message = match ipc::read_frame(&mut link.read) {
            Ok(Frame::Message(message)) => message,
            // Snapshots are for the Desktop page (FEAT-0031).
            Ok(Frame::Snapshot(_)) => continue,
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
            Message::State(state) => window.set(|s| s.state = Some(state)),
            Message::Focus => (calls.raise)(),
            Message::Exit => return true,
            Message::Refused { reason } => {
                // Shown beside its control once there are controls (FEAT-0031 on).
                tracing::warn!(target: "activity", "settings: Zenith refused a change: {reason}");
            }
            Message::Hello { .. } => {
                tracing::warn!(target: "error", "settings: the host sent a hello; ignored");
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
    fn the_window_reconnects_after_the_host_goes_and_obeys_focus_and_exit() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let tries = Arc::clone(&attempts);
        let connect: Connect = Box::new(move || match tries.fetch_add(1, Ordering::SeqCst) {
            0 => Err(io::Error::from(io::ErrorKind::NotFound)),
            1 => Ok(host_saying(&[
                Message::Welcome {
                    version: "1".into(),
                },
                Message::Focus,
            ])),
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
    }
}

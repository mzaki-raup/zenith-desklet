//! The host's end of the settings pipe (docs/specs/settings-app.md §4.1,
//! §6): it serves the window, starts it when the user asks, and brings it
//! to the front when it is open already.
//!
//! Two threads: `settings-ipc` waits for a window and reads what it sends;
//! `settings-ipc-out` writes what the UI thread sends it. The UI thread
//! never touches the pipe, so a window that stops reading can't freeze the
//! widgets. Nothing runs while no window is open but a blocked wait.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::Duration;

use zenith_core::ipc::{self, Frame, IpcError, Message};
use zenith_platform_win::ipc::{Pipe, session_id};
use zenith_platform_win::{instance, process, widget};

/// What the window may queue for the UI thread before it is cut off.
const INBOX: usize = 64;
/// What the UI thread may queue for the window before a message is dropped.
const OUTBOX: usize = 64;
/// How long an exit waits for its goodbye to reach the window.
const GOODBYE_WITHIN: Duration = Duration::from_millis(500);

/// What the reading thread hands the UI thread.
pub enum Inbound {
    Message(Message),
    /// The window went, or was cut off.
    Gone,
}

pub struct SettingsPipe {
    inbox: Receiver<Inbound>,
    outbox: SyncSender<Message>,
    connected: Arc<AtomicBool>,
    /// The window this host started, while it may still run.
    child: Option<process::Child>,
    data: PathBuf,
}

/// Says goodbye to the window when Zenith exits on purpose; kept apart
/// from the pipe, which goes with the app.
pub struct Goodbye {
    outbox: SyncSender<Message>,
    connected: Arc<AtomicBool>,
    /// Hears that the goodbye was written.
    said: Receiver<()>,
}

impl Goodbye {
    /// Tells an open window that Zenith is exiting, so it closes too, and
    /// waits a moment for the message to go.
    pub fn say(self) {
        if !self.connected.load(Ordering::Acquire) {
            return;
        }
        if self.outbox.try_send(Message::Exit).is_ok() {
            let _ = self.said.recv_timeout(GOODBYE_WITHIN);
        }
    }
}

impl SettingsPipe {
    /// Makes the pipe for the data folder `data` and starts its threads.
    /// If the pipe can't be made (it is logged), Settings still opens and
    /// says it can't connect.
    pub fn start(data: &Path) -> (Self, Goodbye) {
        let (in_tx, inbox) = sync_channel(INBOX);
        let (outbox, out_rx) = sync_channel::<Message>(OUTBOX);
        let (said_tx, said_rx) = std::sync::mpsc::channel();
        let connected = Arc::new(AtomicBool::new(false));
        let name = ipc::pipe_name(session_id(), data);
        match Pipe::create(&name) {
            Ok(pipe) => {
                let pipe = Arc::new(pipe);
                if let Err(e) = spawn_threads(&pipe, in_tx, out_rx, said_tx, &connected) {
                    tracing::error!(target: "error", "the settings pipe's threads could not start: {e}");
                }
            }
            Err(e) => tracing::error!(
                target: "error",
                "the settings pipe {name} could not be made: {e}; Settings can't connect"
            ),
        }
        let goodbye = Goodbye {
            outbox: outbox.clone(),
            connected: Arc::clone(&connected),
            said: said_rx,
        };
        (
            Self {
                inbox,
                outbox,
                connected,
                child: None,
                data: data.to_path_buf(),
            },
            goodbye,
        )
    }

    /// What the window sent since the last call.
    pub fn take(&self) -> Vec<Inbound> {
        self.inbox.try_iter().collect()
    }

    /// Queues `message` for the window, if one is connected.
    pub fn send(&self, message: Message) {
        if !self.connected.load(Ordering::Acquire) {
            return;
        }
        if let Err(TrySendError::Full(m)) = self.outbox.try_send(message) {
            tracing::warn!(target: "error", "settings: {m:?} was dropped; the window is not reading");
        }
    }

    /// Opens the settings window, or brings the open one to the front.
    /// The reason, if it could not be started.
    pub fn open(&mut self) -> Result<(), String> {
        if let Some(child) = &mut self.child
            && child.wait_timeout(Duration::ZERO).is_none()
        {
            // Ours to give: the user just clicked the tray or launched us.
            instance::allow_foreground(child.id());
            self.send(Message::Focus);
            tracing::info!(target: "activity", "settings: already open; brought to the front");
            return Ok(());
        }
        let exe =
            std::env::current_exe().map_err(|e| format!("Zenith's own path is unknown: {e}"))?;
        let args = [
            OsStr::new("--settings"),
            OsStr::new("--data-dir"),
            self.data.as_os_str(),
        ];
        let child = process::spawn_hidden(&exe, &args, &[])
            .map_err(|e| format!("Settings could not be started: {e}"))?;
        instance::allow_foreground(child.id());
        tracing::info!(target: "activity", "settings: started (process {})", child.id());
        self.child = Some(child);
        Ok(())
    }
}

fn spawn_threads(
    pipe: &Arc<Pipe>,
    inbox: SyncSender<Inbound>,
    outbox: Receiver<Message>,
    said: std::sync::mpsc::Sender<()>,
    connected: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let (reading, flag) = (Arc::clone(pipe), Arc::clone(connected));
    std::thread::Builder::new()
        .name("settings-ipc".into())
        .spawn(move || serve(&reading, &exe, &inbox, &flag))?;
    let (writing, flag) = (Arc::clone(pipe), Arc::clone(connected));
    std::thread::Builder::new()
        .name("settings-ipc-out".into())
        .spawn(move || {
            for message in outbox {
                if flag.load(Ordering::Acquire)
                    && let Err(e) = ipc::write_message(&mut &*writing, &message)
                {
                    tracing::debug!(target: "activity", "settings: {message:?} not sent: {e}");
                }
                if message == Message::Exit {
                    let _ = said.send(());
                }
            }
        })?;
    Ok(())
}

/// Serves one window after another until the pipe fails.
fn serve(pipe: &Pipe, exe: &Path, inbox: &SyncSender<Inbound>, connected: &AtomicBool) {
    loop {
        if let Err(e) = pipe.accept() {
            tracing::error!(target: "error", "the settings pipe stopped: {e}");
            return;
        }
        if !pipe.peer_runs(exe) {
            tracing::warn!(
                target: "error",
                "a program that isn't this Zenith connected to the settings pipe; refused"
            );
            pipe.disconnect();
            continue;
        }
        connected.store(true, Ordering::Release);
        read_until_gone(pipe, inbox);
        connected.store(false, Ordering::Release);
        pipe.disconnect();
        // Blocking: the UI thread drains the inbox, and must hear this.
        let _ = inbox.send(Inbound::Gone);
        widget::notify_settings();
    }
}

fn read_until_gone(pipe: &Pipe, inbox: &SyncSender<Inbound>) {
    loop {
        match ipc::read_frame(&mut &*pipe) {
            Ok(Frame::Message(message)) => {
                if inbox.try_send(Inbound::Message(message)).is_err() {
                    tracing::error!(
                        target: "error",
                        "the settings window sent more than Zenith can take; disconnected"
                    );
                    return;
                }
                widget::notify_settings();
            }
            Ok(Frame::Snapshot(_)) => {
                tracing::error!(target: "error", "the settings window sent a snapshot; disconnected");
                return;
            }
            Err(IpcError::Closed) => return,
            Err(e) => {
                tracing::error!(target: "error", "the settings window sent something unreadable ({e}); disconnected");
                return;
            }
        }
    }
}

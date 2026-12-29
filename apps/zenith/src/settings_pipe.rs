//! The host's end of the settings pipe (docs/specs/settings-app.md §4.1,
//! §6): it serves the window, starts it when the user asks, and brings it
//! to the front when it is open already.
//!
//! Two threads: `settings-ipc` waits for a window and reads what it sends;
//! `settings-ipc-out` writes what the UI thread sends it, and the snapshots
//! the pacer lets out. The UI thread never touches the pipe, so a window
//! that stops reading can't freeze the widgets. Nothing runs while no
//! window is open but a blocked wait.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zenith_core::ipc::{self, Frame, IpcError, Message, Pacer, Snapshot};
use zenith_platform_win::ipc::{Pipe, session_id};
use zenith_platform_win::{instance, process, widget};

/// What the window may queue for the UI thread before it is cut off.
const INBOX: usize = 64;
/// What the UI thread may queue for the window before a message is dropped.
const OUTBOX: usize = 64;
/// How long an exit waits for its goodbye to reach the window.
const GOODBYE_WITHIN: Duration = Duration::from_millis(500);

/// What the UI thread hands the writing thread.
enum Out {
    Message(Message),
    /// The pacer holds a new snapshot.
    Wake,
}

/// What the reading thread hands the UI thread.
pub enum Inbound {
    Message(Message),
    /// The window went, or was cut off.
    Gone,
}

pub struct SettingsPipe {
    inbox: Receiver<Inbound>,
    outbox: SyncSender<Out>,
    /// The newest snapshot of each widget, until the writer may send it.
    pacer: Arc<Mutex<Pacer>>,
    connected: Arc<AtomicBool>,
    /// The window this host started, while it may still run.
    child: Option<process::Child>,
    data: PathBuf,
}

/// Says goodbye to the window when Zenith exits on purpose; kept apart
/// from the pipe, which goes with the app.
pub struct Goodbye {
    outbox: SyncSender<Out>,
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
        if self.outbox.try_send(Out::Message(Message::Exit)).is_ok() {
            let _ = self.said.recv_timeout(GOODBYE_WITHIN);
        }
    }
}

impl SettingsPipe {
    /// Makes the pipe for the data folder `data` and starts its threads.
    /// If the pipe can't be made (it is logged), Settings still opens and
    /// says it can't connect. Not made when not `serving`: in safe mode, when
    /// nothing the window would change is saved.
    pub fn start(data: &Path, serving: bool) -> (Self, Goodbye) {
        let (in_tx, inbox) = sync_channel(INBOX);
        let (outbox, out_rx) = sync_channel::<Out>(OUTBOX);
        let (said_tx, said_rx) = std::sync::mpsc::channel();
        let connected = Arc::new(AtomicBool::new(false));
        let pacer = Arc::new(Mutex::new(Pacer::new(Pacer::GAP)));
        let name = ipc::pipe_name(session_id(), data);
        match serving.then(|| Pipe::create(&name)) {
            None => {}
            Some(Ok(pipe)) => {
                let pipe = Arc::new(pipe);
                let writer = Writer {
                    outbox: out_rx,
                    pacer: Arc::clone(&pacer),
                    said: said_tx,
                };
                if let Err(e) = spawn_threads(&pipe, in_tx, writer, &connected) {
                    tracing::error!(target: "error", "the settings pipe's threads could not start: {e}");
                }
            }
            Some(Err(e)) => tracing::error!(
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
                pacer,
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
        if !self.connected() {
            return;
        }
        if let Err(TrySendError::Full(Out::Message(m))) =
            self.outbox.try_send(Out::Message(message))
        {
            tracing::warn!(target: "error", "settings: {m:?} was dropped; the window is not reading");
        }
    }

    /// Hands `snapshot` to the pacer, in place of any of the same widget
    /// not yet sent.
    pub fn send_snapshot(&self, snapshot: Snapshot) {
        if !self.connected.load(Ordering::Acquire) {
            return;
        }
        self.pacer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .put(snapshot);
        // A full queue has a wake in it already, or a message to send first.
        let _ = self.outbox.try_send(Out::Wake);
    }

    /// Drops the snapshots not yet sent: the page closed or the window went.
    pub fn clear_snapshots(&self) {
        self.pacer.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Whether a window is connected, so a message sent now reaches it.
    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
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

/// What the writing thread works from.
struct Writer {
    outbox: Receiver<Out>,
    pacer: Arc<Mutex<Pacer>>,
    /// Told when the goodbye has been written.
    said: std::sync::mpsc::Sender<()>,
}

fn spawn_threads(
    pipe: &Arc<Pipe>,
    inbox: SyncSender<Inbound>,
    writer: Writer,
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
        .spawn(move || write_until_closed(&writing, &writer, &flag))?;
    Ok(())
}

/// Writes each message the UI thread queues, and each snapshot as the
/// pacer lets it out, until the host's end of the queue is dropped.
fn write_until_closed(pipe: &Pipe, writer: &Writer, connected: &AtomicBool) {
    let pacer = || writer.pacer.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let wait = pacer().next_due(Instant::now());
        let got = match wait {
            Some(wait) => writer.outbox.recv_timeout(wait),
            None => writer
                .outbox
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),
        };
        match got {
            Ok(Out::Message(message)) => {
                if connected.load(Ordering::Acquire)
                    && let Err(e) = ipc::write_message(&mut &*pipe, &message)
                {
                    tracing::debug!(target: "activity", "settings: {message:?} not sent: {e}");
                }
                if message == Message::Exit {
                    let _ = writer.said.send(());
                }
            }
            Ok(Out::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let due = pacer().take_due(Instant::now());
        for snapshot in due {
            if connected.load(Ordering::Acquire)
                && let Err(e) = ipc::write_snapshot(&mut &*pipe, &snapshot)
            {
                tracing::debug!(target: "activity", "settings: a snapshot of {} not sent: {e}", snapshot.id);
            }
        }
    }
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

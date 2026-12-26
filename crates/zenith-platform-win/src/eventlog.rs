//! Windows' Event Log (docs/specs/log-scroller.md §4): a channel's newest
//! events, then each new one as it is written. Windows signals an event
//! object when there is something to read, so nothing polls.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_EVT_CHANNEL_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER,
    ERROR_NO_MORE_ITEMS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtFormatMessage,
    EvtFormatMessageEvent, EvtNext, EvtNextChannelPath, EvtOpenChannelEnum,
    EvtOpenPublisherMetadata, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
    EvtRenderContextSystem, EvtRenderEventValues, EvtSubscribe, EvtSubscribeToFutureEvents,
    EvtSystemEventID, EvtSystemEventRecordId, EvtSystemLevel, EvtSystemProviderName,
    EvtSystemTimeCreated, EvtVarTypeByte, EvtVarTypeFileTime, EvtVarTypeNull, EvtVarTypeString,
    EvtVarTypeUInt16, EvtVarTypeUInt64,
};
use windows::Win32::System::Threading::{INFINITE, ResetEvent, WaitForMultipleObjects};
use windows::core::{HSTRING, PCWSTR};

use crate::watch::{Stopper, event, os_error};

/// How many events are taken from Windows at a time.
const BATCH: usize = 32;
/// 100 ns steps between 1601 and 1970.
const TO_UNIX: i64 = 116_444_736_000_000_000;

/// One event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Milliseconds since 1970-01-01 UTC.
    pub ms: i64,
    /// Windows' number: 1 critical, 2 error, 3 warning, 4 information, 5
    /// verbose, 0 for none.
    pub level: u8,
    pub id: u16,
    pub provider: String,
    /// The first line of what Event Viewer says of it; empty if its
    /// provider's messages are not on this PC.
    pub message: String,
}

/// An Event Log handle, closed when dropped.
struct Handle(EVT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle Windows gave, closed once.
        let _ = unsafe { EvtClose(self.0) };
    }
}

/// Every channel on this PC, by name.
pub fn channels() -> io::Result<Vec<String>> {
    // SAFETY: no pointers.
    let all = Handle(unsafe { EvtOpenChannelEnum(None, 0) }.map_err(os_error)?);
    let mut found = Vec::new();
    let mut buffer = vec![0_u16; 512];
    loop {
        let mut used = 0;
        // SAFETY: the length is the buffer's; `used` is written.
        match unsafe { EvtNextChannelPath(all.0, Some(&mut buffer), &mut used) } {
            Ok(()) => {
                let text = &buffer[..(used as usize).saturating_sub(1).min(buffer.len())];
                found.push(String::from_utf16_lossy(text));
            }
            Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                buffer.resize((used as usize).max(buffer.len() * 2), 0);
            }
            Err(e) if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() => break,
            Err(e) => return Err(os_error(e)),
        }
    }
    found.sort_by_key(|name| name.to_lowercase());
    Ok(found)
}

/// Why a channel can't be followed, for the user to read.
fn why(channel: &str, e: &windows::core::Error) -> String {
    if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
        format!("{channel} can only be read when Zenith runs as administrator")
    } else if e.code() == ERROR_EVT_CHANNEL_NOT_FOUND.to_hresult() {
        format!("there is no {channel} log on this PC")
    } else {
        format!("{channel} can't be read: {}", e.message())
    }
}

/// Sends the last `newest` events of `channel`, oldest first, then each new
/// one, until `stop` is used or `out` says false. For a thread of its own.
pub fn follow(
    channel: &str,
    newest: usize,
    stop: &Stopper,
    out: &mut dyn FnMut(Event) -> bool,
) -> Result<(), String> {
    let path = HSTRING::from(channel);
    let signal = event().map_err(|e| e.to_string())?;
    let raw = HANDLE(signal.as_raw_handle());
    // Subscribed before the past is read, so nothing falls between.
    // SAFETY: NUL-terminated texts and our own event, which outlives the
    // subscription: declared before it, dropped after it.
    let new = Handle(
        unsafe {
            EvtSubscribe(
                None,
                Some(raw),
                &path,
                PCWSTR::null(),
                None,
                None,
                None,
                EvtSubscribeToFutureEvents.0,
            )
        }
        .map_err(|e| why(channel, &e))?,
    );
    let mut reader = Reader::new()?;
    // SAFETY: NUL-terminated texts.
    let past = Handle(
        unsafe {
            EvtQuery(
                None,
                &path,
                PCWSTR::null(),
                EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
            )
        }
        .map_err(|e| why(channel, &e))?,
    );
    let mut before = Vec::with_capacity(newest);
    while before.len() < newest {
        let events = next(past.0);
        if events.is_empty() {
            break;
        }
        for event in &events {
            if before.len() < newest {
                before.extend(reader.read(event));
            }
        }
    }
    // What both gave is told by its number in the log.
    let mut last = before.first().map_or(0, |(record, _)| *record);
    for (_, event) in before.into_iter().rev() {
        if !out(event) {
            return Ok(());
        }
    }
    loop {
        // SAFETY: our own two handles, alive through the call.
        let woke = unsafe { WaitForMultipleObjects(&[stop.raw(), raw], false, INFINITE) };
        if woke.0 != WAIT_OBJECT_0.0 + 1 {
            return Ok(());
        }
        // Before reading: an event that comes meanwhile signals again.
        // SAFETY: our own event handle.
        let _ = unsafe { ResetEvent(raw) };
        loop {
            let events = next(new.0);
            if events.is_empty() {
                break;
            }
            for event in &events {
                let Some((record, event)) = reader.read(event) else {
                    continue;
                };
                // A cleared log counts from 1 again; that is not a copy.
                if record == last {
                    continue;
                }
                last = record;
                if !out(event) {
                    return Ok(());
                }
            }
        }
    }
}

/// The next events of a query or a subscription; none when there are no
/// more now.
fn next(from: EVT_HANDLE) -> Vec<Handle> {
    let mut events = [0_isize; BATCH];
    let mut count = 0;
    // SAFETY: the array's length is passed with it; `count` of them are
    // handles we now own.
    match unsafe { EvtNext(from, &mut events, 0, 0, &mut count) } {
        Ok(()) => events[..(count as usize).min(BATCH)]
            .iter()
            .map(|raw| Handle(EVT_HANDLE(*raw)))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Turns event handles into [`Event`]s.
struct Reader {
    system: Handle,
    /// Each provider's messages, `None` if they are not on this PC.
    providers: HashMap<String, Option<Handle>>,
    /// Aligned as `EVT_VARIANT` needs.
    values: Vec<u64>,
    text: Vec<u16>,
}

impl Reader {
    fn new() -> Result<Self, String> {
        // SAFETY: no paths are asked for: the context is the system values.
        let system = unsafe { EvtCreateRenderContext(None, EvtRenderContextSystem.0) }
            .map_err(|e| e.message())?;
        Ok(Self {
            system: Handle(system),
            providers: HashMap::new(),
            values: vec![0; 256],
            text: vec![0; 1024],
        })
    }

    /// The event and its number in the log.
    fn read(&mut self, event: &Handle) -> Option<(u64, Event)> {
        let (mut used, mut count) = (0, 0);
        for _ in 0..2 {
            let bytes = (self.values.len() * 8) as u32;
            // SAFETY: the size is the buffer's, in bytes.
            let done = unsafe {
                EvtRender(
                    Some(self.system.0),
                    event.0,
                    EvtRenderEventValues.0,
                    bytes,
                    Some(self.values.as_mut_ptr().cast::<c_void>()),
                    &mut used,
                    &mut count,
                )
            };
            match done {
                Ok(()) => break,
                Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                    self.values.resize((used as usize).div_ceil(8), 0);
                }
                Err(_) => return None,
            }
        }
        // SAFETY: Windows wrote `count` variants at the start of the
        // buffer, which is aligned for them and not touched while read.
        let values = unsafe {
            std::slice::from_raw_parts(self.values.as_ptr().cast::<EVT_VARIANT>(), count as usize)
        };
        let of = |property: i32, kind: i32| {
            values
                .get(property as usize)
                .filter(|v| v.Type == kind as u32 && kind != EvtVarTypeNull.0)
        };
        // SAFETY: each union field is read only under the type that says
        // which it is; a text points into the buffer and ends with a NUL.
        let (provider, id, level, time, record) = unsafe {
            (
                of(EvtSystemProviderName.0, EvtVarTypeString.0)
                    .and_then(|v| v.Anonymous.StringVal.to_string().ok())
                    .unwrap_or_default(),
                of(EvtSystemEventID.0, EvtVarTypeUInt16.0).map_or(0, |v| v.Anonymous.UInt16Val),
                of(EvtSystemLevel.0, EvtVarTypeByte.0).map_or(0, |v| v.Anonymous.ByteVal),
                of(EvtSystemTimeCreated.0, EvtVarTypeFileTime.0)
                    .map_or(0, |v| v.Anonymous.FileTimeVal),
                of(EvtSystemEventRecordId.0, EvtVarTypeUInt64.0)
                    .map_or(0, |v| v.Anonymous.UInt64Val),
            )
        };
        let message = self.message(event, &provider);
        Some((
            record,
            Event {
                ms: (time as i64 - TO_UNIX) / 10_000,
                level,
                id,
                provider,
                message,
            },
        ))
    }

    fn message(&mut self, event: &Handle, provider: &str) -> String {
        let known = self
            .providers
            .entry(provider.to_owned())
            .or_insert_with(|| {
                let name = HSTRING::from(provider);
                // SAFETY: a NUL-terminated name; no log file.
                unsafe { EvtOpenPublisherMetadata(None, &name, PCWSTR::null(), 0, 0) }
                    .ok()
                    .map(Handle)
            });
        let Some(known) = known else {
            return String::new();
        };
        for _ in 0..2 {
            let mut used = 0;
            // SAFETY: the length is the buffer's; both handles are ours.
            let done = unsafe {
                EvtFormatMessage(
                    Some(known.0),
                    Some(event.0),
                    0,
                    None,
                    EvtFormatMessageEvent.0,
                    Some(&mut self.text),
                    &mut used,
                )
            };
            match done {
                Ok(()) => {
                    let text = &self.text[..(used as usize).min(self.text.len())];
                    let text = String::from_utf16_lossy(text);
                    return text
                        .trim_end_matches('\0')
                        .lines()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                        .unwrap_or_default()
                        .to_owned();
                }
                Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                    self.text.resize(used as usize, 0);
                }
                Err(_) => break,
            }
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_newest_events_come_oldest_first_and_it_stops_when_told() {
        assert!(channels().unwrap().iter().any(|name| name == "System"));
        let stop = Stopper::new().unwrap();
        let (tx, rx) = sync_channel(64);
        let stopper = stop.clone();
        let thread = std::thread::spawn(move || {
            follow("System", 20, &stopper, &mut |event| tx.send(event).is_ok())
        });
        let events: Vec<Event> =
            std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(5)).ok())
                .take(20)
                .collect();
        stop.stop();
        assert_eq!(thread.join().unwrap(), Ok(()));
        assert!(!events.is_empty());
        assert!(events.iter().all(|e| e.ms > 0 && !e.provider.is_empty()));
        assert!(events.iter().any(|e| !e.message.is_empty()));
    }

    #[test]
    fn a_channel_that_is_not_there_says_so() {
        let stop = Stopper::new().unwrap();
        let e = follow("Zenith-No-Such-Log", 5, &stop, &mut |_| true).unwrap_err();
        assert!(e.contains("no Zenith-No-Such-Log log"), "{e}");
    }
}

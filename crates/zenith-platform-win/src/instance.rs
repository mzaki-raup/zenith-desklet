//! One running copy per Windows session (DESIGN §11.3): a named mutex, and a
//! message that lets a second launch hand over to the first.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows::core::{HSTRING, Result, w};

/// The mutex every copy of Zenith Desklet claims. The supervisor holds it
/// from M1; until then the host does.
pub const MUTEX_NAME: &str = r"Local\ZenithDesklet";

/// Held while this process is the one running copy; released on drop.
#[derive(Debug)]
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// Claims `name`. `Ok(None)` if another holder already has it.
    pub fn claim(name: &str) -> Result<Option<Self>> {
        // SAFETY: creates or opens a named mutex; GetLastError is read
        // straight after, before any other call can change it.
        unsafe {
            let handle = CreateMutexW(None, false, &HSTRING::from(name))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The message a second launch sends the running copy's control window.
pub fn hand_over_message() -> u32 {
    // SAFETY: registers (or looks up) a message name.
    unsafe { RegisterWindowMessageW(w!("ZenithDesklet.HandOver")) }
}

/// Tells the running copy that the user launched it again. `false` if its
/// control window could not be found.
pub fn hand_over() -> bool {
    // SAFETY: a window lookup by class (the control window is top-level,
    // though never shown) and a posted message with no pointers in it.
    unsafe {
        let Ok(hwnd) = FindWindowW(crate::widget::CONTROL_CLASS, None) else {
            return false;
        };
        PostMessageW(Some(hwnd), hand_over_message(), WPARAM(0), LPARAM(0)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A name of its own per test, so a running copy of the app or another
    // test never holds it (GOTCHAS: tests that claim a process-wide name).
    fn test_name(test: &str) -> String {
        format!(r"Local\ZenithDesklet-test-{}-{test}", std::process::id())
    }

    #[test]
    fn a_second_claim_is_refused_while_the_first_is_held() {
        let name = test_name("second");
        let first = SingleInstance::claim(&name).unwrap();
        assert!(first.is_some());
        assert!(SingleInstance::claim(&name).unwrap().is_none());
        drop(first);
        assert!(SingleInstance::claim(&name).unwrap().is_some());
    }

    #[test]
    fn different_names_do_not_collide() {
        let a = SingleInstance::claim(&test_name("a")).unwrap();
        let b = SingleInstance::claim(&test_name("b")).unwrap();
        assert!(a.is_some() && b.is_some());
    }
}

//! Only one copy of the app stays open: a second one asks the first to show
//! itself and quits.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    },
    core::{PCWSTR, w},
};

/// A development build runs beside the installed app.
const NAME: PCWSTR = if cfg!(debug_assertions) {
    w!("Local\\Hypinus-dev")
} else {
    w!("Local\\Hypinus")
};

/// `None` when another copy is already open, which was then asked to show up.
/// Otherwise each message asks this one to show itself.
pub fn claim() -> Option<UnboundedReceiver<()>> {
    let (sender, receiver) = unbounded();
    // SAFETY: a named event with default security. It is never closed: Windows
    // does it when the process ends, which is when the name must be freed.
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, NAME) else {
            // Better two copies than none.
            return Some(receiver);
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(event);
            return None;
        }
        // The handle is a pointer, which does not cross threads by itself.
        let event = event.0 as usize;
        std::thread::spawn(move || {
            let event = HANDLE(event as *mut _);
            while WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0
                && sender.unbounded_send(()).is_ok()
            {}
        });
    }
    Some(receiver)
}

//! C interface for the phone app. Everything but drawing goes through [`wa_call`] as JSON.
//!
//! Sessions are numbers, not pointers: a late call for a closed session finds nothing.
#![deny(unsafe_code)]

mod session;
mod stage;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use session::Session;
use stage::{Buffers, Input, Output};

/// Most points in a picture. The buffers for [`wa_frame`] must have room for all of them.
pub const MAX_POINTS: usize = 14_000;
pub const MAX_LINES: usize = 8_000;
pub const MAX_LABELS: usize = 64;

static SESSIONS: Mutex<Option<HashMap<u64, Arc<Session>>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn find(id: u64) -> Option<Arc<Session>> {
    lock(&SESSIONS).as_ref()?.get(&id).cloned()
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn wa_open() -> u64 {
    let mut sessions = lock(&SESSIONS);
    let sessions = sessions.get_or_insert_default();
    let id = sessions.keys().max().map_or(1, |id| id + 1);
    sessions.insert(id, Arc::default());
    id
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn wa_close(id: u64) {
    let session = lock(&SESSIONS).as_mut().and_then(|s| s.remove(&id));
    if let Some(session) = session {
        session.cancel();
    }
}

/// Answers a JSON request with JSON. The answer has to be given to [`wa_free`].
///
/// # Safety
/// `request` must point to a text that ends with a zero.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wa_call(id: u64, request: *const c_char) -> *mut c_char {
    // SAFETY: promised by the caller.
    let request = unsafe { CStr::from_ptr(request) };
    let answer = catch_unwind(AssertUnwindSafe(|| match (find(id), request.to_str()) {
        (Some(session), Ok(request)) => session.call(request),
        _ => session::error("no such session"),
    }));
    let answer = answer.unwrap_or_else(|_| session::error("internal error"));
    // JSON escapes zeros, so there are none.
    CString::new(answer).unwrap_or_default().into_raw()
}

/// # Safety
/// `text` must come from [`wa_call`] and must not be used afterwards.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wa_free(text: *mut c_char) {
    // SAFETY: promised by the caller.
    drop(unsafe { CString::from_raw(text) });
}

/// Moves the picture on and writes what to draw.
///
/// # Safety
/// `input` and `output` must point to one value each. The buffers must have room for
/// `4 * MAX_POINTS`, `MAX_POINTS`, `4 * MAX_LINES` and `2 * MAX_LABELS` numbers, and nothing else
/// may use any of them during the call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wa_frame(
    id: u64,
    input: *const Input,
    transforms: *mut f32,
    colors: *mut i32,
    lines: *mut f32,
    labels: *mut f32,
    output: *mut Output,
) {
    // SAFETY: promised by the caller.
    let (input, buffers, output) = unsafe {
        (
            &*input,
            Buffers {
                transforms: std::slice::from_raw_parts_mut(transforms, 4 * MAX_POINTS),
                colors: std::slice::from_raw_parts_mut(colors, MAX_POINTS),
                lines: std::slice::from_raw_parts_mut(lines, 4 * MAX_LINES),
                labels: std::slice::from_raw_parts_mut(labels, 2 * MAX_LABELS),
            },
            &mut *output,
        )
    };
    let frame = AssertUnwindSafe(|| find(id).map(|s| s.frame(input, buffers)));
    *output = catch_unwind(frame).ok().flatten().unwrap_or_default();
}

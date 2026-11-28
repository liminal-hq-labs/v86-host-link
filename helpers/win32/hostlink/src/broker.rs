// The local broker, as the helper's shell: tools with a window ask the helper by `WM_COPYDATA` and hear back the same way. Who is
// subscribed and what a request may do is decided in `host_link_guest::broker` and the helper; this holds the requests that arrive, asks
// whether a window still exists, and sends the answers and the copies (WIN-4).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

use host_link_guest::broker::{MAX_SUBSCRIBERS, NOTICE, REQUEST};
use host_link_guest::{Task, TaskKind};

use crate::helper;
use crate::sys::*;

/// A request waiting for the loop: the window it came from (four bytes), its length (two) and the bytes.
const REQUESTS: usize = 2_048;
/// The longest request taken: a subscribe or a send with a small body.
const REQUEST_MAX: usize = 1_536;
/// How long a tool's window may take to take a message before it is let go.
const TIMEOUT_MS: u32 = 250;

static mut QUEUE: [u8; REQUESTS] = [0; REQUESTS];
static mut QUEUED: usize = 0;
static mut OWN: Handle = core::ptr::null_mut();

/// Tells the broker which window answers (the helper's own, the `WM_COPYDATA` sender tools see).
///
/// # Safety
/// Called once, on the helper's thread.
pub unsafe fn start(hwnd: Handle) {
	OWN = hwnd;
}

/// `WM_COPYDATA` for the helper's window: a request from a tool is kept for the loop (its answer is sent from there, never from inside the
/// window procedure). Whether it was taken.
///
/// # Safety
/// `lparam` is the `COPYDATASTRUCT` the system passed, valid for this call.
pub unsafe fn on_copydata(from: usize, lparam: isize) -> bool {
	let data = &*(lparam as *const CopyData);
	let len = data.len as usize;
	if data.data != REQUEST as usize || data.bytes.is_null() || len > REQUEST_MAX || QUEUED + 6 + len > REQUESTS {
		return false;
	}
	let bytes = core::slice::from_raw_parts(data.bytes, len);
	let [a, b, c, d] = (from as u32).to_le_bytes();
	let [l0, l1] = (len as u16).to_le_bytes();
	if let Some(room) = QUEUE.get_mut(QUEUED..QUEUED + 6 + len) {
		let (head, rest) = room.split_at_mut(6);
		head.copy_from_slice(&[a, b, c, d, l0, l1]);
		rest.copy_from_slice(bytes);
		QUEUED += 6 + len;
	}
	true
}

/// Takes the oldest waiting request into `out`: the window it came from and its length.
unsafe fn take(out: &mut [u8]) -> Option<(u32, usize)> {
	if QUEUED < 6 {
		return None;
	}
	let &[a, b, c, d, l0, l1] = QUEUE.get(..6)? else { return None };
	let len = usize::from(u16::from_le_bytes([l0, l1]));
	let end = 6 + len;
	out.get_mut(..len)?.copy_from_slice(QUEUE.get(6..end)?);
	// What is left moves down; nothing can arrive in the middle of it (no window message is sent while it runs).
	let rest = QUEUED - end;
	for at in 0..rest {
		let moved = QUEUE.get(end + at).copied().unwrap_or(0);
		if let Some(slot) = QUEUE.get_mut(at) {
			*slot = moved;
		}
	}
	QUEUED = rest;
	Some((u32::from_le_bytes([a, b, c, d]), len))
}

/// Answers every waiting request.
///
/// # Safety
/// On the helper's thread.
pub unsafe fn serve(scratch: &mut [u8]) {
	while let Some((from, len)) = take(scratch) {
		if let Some(bytes) = scratch.get(..len) {
			helper().broker_request(from, bytes, |window| IsWindow(window as usize as Handle) != 0);
		}
	}
}

/// What came of a notice to one window.
#[derive(PartialEq)]
enum Sent {
	Taken,
	/// The window did not take it within the time (or is hung).
	Missed,
}

/// Sends one `NOTICE` to a window.
unsafe fn notify(window: Handle, bytes: &[u8]) -> Sent {
	let data = CopyData {
		data: NOTICE as usize,
		len: bytes.len() as u32,
		bytes: bytes.as_ptr(),
	};
	let mut result = 0usize;
	let taken = SendMessageTimeoutA(
		window,
		WM_COPYDATA,
		OWN as usize,
		&data as *const CopyData as isize,
		SMTO_ABORTIFHUNG,
		TIMEOUT_MS,
		&mut result,
	) != 0;
	if taken {
		Sent::Taken
	} else {
		Sent::Missed
	}
}

/// Sends what a window task carries: a reply to one window, or a copy to every window in its slots. A window that is gone is dropped; one
/// that does not take a notice in time is let go only on its third miss in a row (a tool busy for a moment is not an absent one).
///
/// # Safety
/// On the helper's thread; `bytes` is the task's body.
pub unsafe fn send(task: &Task, bytes: &[u8]) {
	match task.kind {
		TaskKind::Window => {
			notify(task.id as usize as Handle, bytes);
		}
		_ => {
			for slot in 0..MAX_SUBSCRIBERS {
				let window = helper().subscriber(slot);
				if task.slots & (1 << slot) == 0 || window == 0 {
					continue;
				}
				let handle = window as usize as Handle;
				if IsWindow(handle) == 0 {
					helper().drop_subscriber(window);
				} else if notify(handle, bytes) == Sent::Taken {
					helper().subscriber_took(window);
				} else {
					helper().subscriber_missed(window);
				}
			}
		}
	}
}

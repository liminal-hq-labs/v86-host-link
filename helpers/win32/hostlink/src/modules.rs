// The channel modules, as the helper's shell: found beside the program at start, started, handed the page's messages, the window's
// messages and a tick, and stopped at exit. What a module may serve, and what its channel adds to `caps` and `mods`, is decided in
// `host_link_guest::modules`; this is the system calls (GUEST-3, WIN-4).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

use host_link_guest::Task;
use hostlink_modabi::{ChanTableV1, HostV1, Status, LOG_INFO, LOG_WARN, TABLE_SIZE_BASE, TABLE_SIZE_LINK};
use quill_w32rt::module::{self, Loaded};

use crate::sys::*;
use crate::{helper, BUILD};

/// The module files the helper looks for beside itself, by full path, at start only. A fixed list costs less than `FindFirstFileA` and
/// keeps a stray `HL*.DLL` from loading. A module serves one channel (GUEST-4), so the system, power, log and time channels each have a file
/// (`HLSYS.DLL`, `HLPOWER.DLL`, `HLLOG.DLL`, `HLTIME.DLL`, from one source). `HLTEST.DLL` is the test module, last on the list so that a product's
/// `HLSYS.DLL` wins the `sys` channel when both are there; it is never put on a product disc.
const NAMES: [&[u8]; 6] = [
	b"HLAUDIO.DLL",
	b"HLSYS.DLL",
	b"HLPOWER.DLL",
	b"HLLOG.DLL",
	b"HLTIME.DLL",
	b"HLTEST.DLL",
];

struct Slot {
	/// The module's slot in `Channel::index` order, the key a task carries.
	loaded: Option<Loaded>,
}

static mut SLOTS: [Slot; NAMES.len()] = [const { Slot { loaded: None } }; NAMES.len()];
static mut HOST: HostV1 = HostV1 {
	size: core::mem::size_of::<HostV1>() as u32,
	send: Some(host_send),
	log: Some(host_log),
	hwnd: 0,
	now_ms: Some(host_now),
};

unsafe extern "C" fn host_send(channel: *const u8, channel_len: u32, body: *const u8, body_len: u32) -> u32 {
	if channel.is_null() || body.is_null() || channel_len > 16 || body_len > 1_536 {
		return Status::Corrupt.raw();
	}
	let channel = core::slice::from_raw_parts(channel, channel_len as usize);
	let body = core::slice::from_raw_parts(body, body_len as usize);
	helper().module_send(channel, body).raw()
}

unsafe extern "C" fn host_log(level: u32, text: *const u8, len: u32) {
	if !text.is_null() && len <= 256 {
		helper().log(level, core::slice::from_raw_parts(text, len as usize));
	}
}

unsafe extern "C" fn host_now() -> u32 {
	GetTickCount()
}

/// The table of a loaded module.
unsafe fn table(loaded: &Loaded) -> &ChanTableV1 {
	&*(loaded.table as usize as *const ChanTableV1)
}

/// Writes `NAME.DLL: STATUS` (and the system's error number, when there was one) for the log.
fn say(name: &[u8], status: Status, os_error: u32, level: u32) {
	let mut line = [0u8; 56];
	let mut at = 0usize;
	let mut push = |b: u8| {
		if let Some(slot) = line.get_mut(at) {
			*slot = b;
			at += 1;
		}
	};
	for &b in name.iter().chain(b": ").chain(status.name().as_bytes()) {
		push(b);
	}
	if os_error > 0 {
		push(b' ');
		let mut divisor = 1_000_000_000u32;
		while divisor > 0 {
			let digit = (os_error / divisor % 10) as u8;
			if digit > 0 || os_error >= divisor {
				push(b'0' + digit);
			}
			divisor /= 10;
		}
	}
	helper().log(level, line.get(..at).unwrap_or(&[]));
}

/// Loads every module on the list that is there and acceptable. A module that is missing, from another build, not an image, of another
/// interface or refused by the helper is freed and logged, and its channel is not listed; no system box ever appears (the loader sets the
/// error mode around `LoadLibraryA`).
///
/// # Safety
/// Called once, on the helper's thread, after the helper exists and `hwnd` is its window.
pub unsafe fn load_all(hwnd: Handle) {
	HOST.hwnd = hwnd as usize as u32;
	for (slot, name) in NAMES.iter().enumerate() {
		match module::load_file(name, BUILD) {
			Err(failure) => {
				// An absent module is the ordinary case of a kit with fewer parts; the others say why they were turned away.
				let missing = failure.status == Status::Missing;
				say(
					name,
					failure.status,
					failure.os_error,
					if missing { LOG_INFO } else { LOG_WARN },
				);
			}
			Ok(loaded) => accept(slot, name, loaded),
		}
	}
}

unsafe fn accept(slot: usize, name: &[u8], loaded: Loaded) {
	let started = if (loaded.table_len as usize) < TABLE_SIZE_BASE {
		Status::Corrupt
	} else {
		match table(&loaded).start {
			Some(start) => Status::from_raw(start(core::ptr::addr_of!(HOST))),
			None => Status::Corrupt,
		}
	};
	if started != Status::Ok {
		say(name, started, 0, LOG_WARN);
		module::free(loaded);
		return;
	}
	let stem = name.get(..name.len() - 4).unwrap_or(&[]);
	if let Err(refusal) = helper().add_module(
		stem,
		loaded.info.name_bytes(),
		loaded.info.version,
		loaded.info.features_bytes(),
	) {
		helper().log(LOG_WARN, refusal.text().as_bytes());
		say(name, Status::Refused, 0, LOG_WARN);
		stop_one(loaded);
		return;
	}
	if let Some(place) = SLOTS.get_mut(slot) {
		place.loaded = Some(loaded);
	}
}

unsafe fn stop_one(loaded: Loaded) {
	if let Some(stop) = table(&loaded).stop {
		stop();
	}
	module::free(loaded);
}

/// Tells every module that has a `link` entry the link changed (`state` 1 up with the page's `caps`, 0 down). A table declared before the
/// entry existed (`TABLE_SIZE_BASE` bytes, ABI minor 0) is never read past its end.
pub unsafe fn link(state: u32, caps: &[u8]) {
	for slot in SLOTS.iter() {
		let Some(loaded) = &slot.loaded else { continue };
		if loaded.table_len as usize >= TABLE_SIZE_LINK && ChanTableV1::has_link(table(loaded).size) {
			if let Some(link) = table(loaded).link {
				link(state, caps.as_ptr(), caps.len() as u32);
			}
		}
	}
}

/// A module of the channel the task names gets the page's message. The module's status becomes the page's error reply, if any.
pub unsafe fn deliver(task: &Task, body: &[u8]) {
	for slot in SLOTS.iter() {
		let Some(loaded) = &slot.loaded else { continue };
		let name = loaded.info.name_bytes();
		if name != task.channel.name().as_bytes() {
			continue;
		}
		let status = match table(loaded).message {
			Some(message) => Status::from_raw(message(body.as_ptr(), body.len() as u32)),
			None => Status::Unsupported,
		};
		helper().module_result(task.id, status);
		return;
	}
}

/// Gives a window message the helper's own window does not handle to the modules; whether one did.
pub unsafe fn window(msg: u32, wparam: usize, lparam: isize) -> bool {
	for slot in SLOTS.iter() {
		let Some(loaded) = &slot.loaded else { continue };
		if let Some(window) = table(loaded).window {
			if Status::from_raw(window(msg, wparam as u32, lparam as u32)) == Status::Ok {
				return true;
			}
		}
	}
	false
}

/// The clock goes round: every module gets a tick.
pub unsafe fn tick(now: u32) {
	for slot in SLOTS.iter() {
		if let Some(tick) = slot.loaded.as_ref().and_then(|loaded| table(loaded).tick) {
			tick(now);
		}
	}
}

/// The helper is ending: every module is stopped and freed.
pub unsafe fn stop_all() {
	for slot in SLOTS.iter_mut() {
		if let Some(loaded) = slot.loaded.take() {
			stop_one(loaded);
		}
	}
}

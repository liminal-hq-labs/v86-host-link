// HLTEST.DLL: a channel module for `sys` that answers `sys get` with a fixed `sys info`. It exists to test the loader and the broker.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Serves the `sys` channel with feature `sys-cpu`. `sys get` is answered with an `info` whose fields are fixed, except two that show
//! the module's other entries were called: `uptime` is the number of `tick` calls it has had and `idle` the number of `WM_APP + 1`
//! window messages it has handled, `links` the number of `link` calls, `link` the last state (`up` or `down`) and `linkcaps` the caps it was
//! given. With the feature `old-table` the table is declared as it was before `link` existed (so the helper must never call it). Any other `op` is [`Status::Unsupported`], so the helper answers the page `code=unknown`. It allocates
//! nothing and holds its state in its own `.bss`.

#![no_std]
#![allow(static_mut_refs)]

use host_link_wire::{Body, BodyWriter};
use hostlink_modabi::{
	check_start, padded, ChanInfoV1, ChanStartV1, ChanTableV1, HostV1, Status, ABI_MAJOR, ABI_MINOR, LINK_UP, TABLE_SIZE_BASE,
};
use quill_w32rt::dll::struct_at;

quill_w32rt::runtime!(dll);
quill_w32rt::dll_entry!();

/// This build's id: the one the build gives it in `HOSTLINK_BUILD_ID`.
const BUILD: u32 = quill_w32rt::build_id!();
/// The interface major this module reports.
const MAJOR: u16 = if cfg!(feature = "wrong-major") {
	ABI_MAJOR + 1
} else {
	ABI_MAJOR
};
/// The window message this module counts.
const WM_APP_1: u32 = 0x8001;

static mut HOST: *const HostV1 = core::ptr::null();
static mut TICKS: u32 = 0;
static mut WINDOWS: u32 = 0;
static mut TABLE: ChanTableV1 = ChanTableV1::EMPTY;
static mut LINKS: u32 = 0;
static mut LINK_STATE: u32 = 0;
static mut LINK_CAPS: [u8; 64] = [0; 64];
static mut LINK_CAPS_LEN: usize = 0;

unsafe extern "C" fn start(host: *const HostV1) -> u32 {
	if host.is_null() || ((*host).size as usize) < core::mem::size_of::<HostV1>() {
		return Status::Corrupt.raw();
	}
	HOST = host;
	Status::Ok.raw()
}

unsafe extern "C" fn message(body: *const u8, len: u32) -> u32 {
	if body.is_null() || len > 4096 {
		return Status::Corrupt.raw();
	}
	let bytes = core::slice::from_raw_parts(body, len as usize);
	let Ok(parsed) = Body::parse(bytes) else {
		return Status::Corrupt.raw();
	};
	if parsed.op() != b"get" {
		return Status::Unsupported.raw();
	}
	send_info()
}

unsafe fn send_info() -> u32 {
	let mut out = [0u8; 320];
	let built = (|| {
		let mut w = BodyWriter::new(&mut out, b"info").ok()?;
		w.put(b"os", b"HLTEST").ok()?;
		w.put(b"app", b"HLTEST/0.1.0").ok()?;
		w.put_u32(b"uptime", TICKS).ok()?;
		w.put(b"memtotal", b"65536").ok()?;
		w.put(b"memfree", b"32768").ok()?;
		w.put_u32(b"idle", WINDOWS).ok()?;
		w.put(b"clock", b"2026-11-28T00:00:00").ok()?;
		w.put(b"bias", b"0").ok()?;
		w.put_u32(b"links", LINKS).ok()?;
		w.put(b"link", if LINK_STATE == LINK_UP { b"up" } else { b"down" }).ok()?;
		w.put(b"linkcaps", LINK_CAPS.get(..LINK_CAPS_LEN)?).ok()?;
		w.finish(&[]).ok()
	})();
	let (Some(len), Some(host)) = (built, HOST.as_ref()) else {
		return Status::Internal.raw();
	};
	match host.send {
		Some(send) => send(b"sys".as_ptr(), 3, out.as_ptr(), len as u32),
		None => Status::Internal.raw(),
	}
}

unsafe extern "C" fn window(msg: u32, _wparam: u32, _lparam: u32) -> u32 {
	if msg == WM_APP_1 {
		WINDOWS += 1;
		Status::Ok.raw()
	} else {
		Status::Unsupported.raw()
	}
}

unsafe extern "C" fn link(state: u32, caps: *const u8, len: u32) -> u32 {
	LINKS += 1;
	LINK_STATE = state;
	LINK_CAPS_LEN = 0;
	if !caps.is_null() {
		let given = core::slice::from_raw_parts(caps, len as usize);
		let kept = given.len().min(LINK_CAPS.len());
		if let (Some(to), Some(from)) = (LINK_CAPS.get_mut(..kept), given.get(..kept)) {
			to.copy_from_slice(from);
			LINK_CAPS_LEN = kept;
		}
	}
	Status::Ok.raw()
}

unsafe extern "C" fn tick(_now_ms: u32) -> u32 {
	TICKS += 1;
	Status::Ok.raw()
}

unsafe extern "C" fn stop() {
	HOST = core::ptr::null();
}

/// `HostLinkModuleInfo(*mut ChanInfoV1) -> u32`.
///
/// # Safety
/// `at` is null, or points at a `ChanInfoV1` the caller owns, whose leading `size` says how long it is.
#[no_mangle]
pub unsafe extern "C" fn HostLinkModuleInfo(at: *mut ChanInfoV1) -> u32 {
	// The caller sets `size` before the call, so a short struct is refused before anything is written to it.
	let out = match struct_at::<ChanInfoV1>(at as usize as u32) {
		Ok(out) => out,
		Err(status) => return status.raw(),
	};
	*out = ChanInfoV1 {
		abi_major: MAJOR,
		abi_minor: ABI_MINOR,
		build_id: BUILD,
		name: padded(b"sys"),
		version: 1,
		features: padded(b"sys-cpu"),
		..ChanInfoV1::empty()
	};
	Status::Ok.raw()
}

/// `HostLinkModuleStart(*mut ChanStartV1) -> u32`: checks the host from this side, then leaves the table.
///
/// # Safety
/// `at` is null, or points at a `ChanStartV1` the caller owns, whose leading `size` says how long it is.
#[no_mangle]
pub unsafe extern "C" fn HostLinkModuleStart(at: *mut ChanStartV1) -> u32 {
	let host = match struct_at::<ChanStartV1>(at as usize as u32) {
		Ok(host) => host,
		Err(status) => return status.raw(),
	};
	if let Err(status) = check_start(host, BUILD, quill_w32rt::policy_for(BUILD)) {
		return status.raw();
	}
	TABLE = ChanTableV1 {
		size: if cfg!(feature = "old-table") {
			TABLE_SIZE_BASE as u32
		} else {
			core::mem::size_of::<ChanTableV1>() as u32
		},
		start: Some(start),
		message: Some(message),
		window: Some(window),
		tick: Some(tick),
		stop: Some(stop),
		link: Some(link),
	};
	host.table = core::ptr::addr_of!(TABLE) as usize as u32;
	host.table_len = TABLE.size;
	Status::Ok.raw()
}

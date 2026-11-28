// HLBRK.EXE: a test client of the helper's broker and of the module loader. It writes what it sees to a log file, line by line.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `HLBRK.EXE LOG COMMAND...`, each command a word:
//!
//! - `sub=audio,ctl` and `unsub`: ask the helper's broker (`FindWindowA("LHQHostLink")`, `WM_COPYDATA` `0x484C4B01`).
//! - `stall=900`: sleep that many milliseconds without handling a message, so the helper's notices to this window time out (the broker's patience).
//! - `send=sys:op=get&x=1`: ask the helper to send a message on a channel (`&` is a new line in the body).
//! - `post=8001`: post a window message (hex) to the helper's window.
//! - `wait=1500`: handle messages for that many milliseconds, writing each `0x484C4B02` notice to the log as `rx <body>`.
//! - `load=NAME.DLL`: load that module beside this program once and say how it went (`load NAME OK` or the status), then whether a system
//!   dialog is up (`box none`).
//! - `cycles=200:NAME.DLL`: load, start, stop and free it that many times (`cycles NAME 200 ok` or the first failure).
//! - `die`: end at once, without unsubscribing (the window goes with the process).
//!
//! The log (`LOG`) holds one line per fact, with the body's new lines written `|`. Test only: never on a product disc.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]

use core::ffi::c_void;
use core::ptr::{null, null_mut};

use hostlink_modabi::{ChanTableV1, HostV1, Status, TABLE_SIZE_BASE};
use quill_w32rt::module;

quill_w32rt::runtime!();

type Handle = *mut c_void;

const BUILD: u32 = quill_w32rt::build_id!();
const REQUEST: usize = 0x484C_4B01;
const NOTICE: usize = 0x484C_4B02;
const WM_COPYDATA: u32 = 0x4A;
const PM_REMOVE: u32 = 1;
const QS_ALLINPUT: u32 = 0x04FF;

#[repr(C)]
struct WndClassA {
	style: u32,
	wnd_proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
	cls_extra: i32,
	wnd_extra: i32,
	instance: Handle,
	icon: Handle,
	cursor: Handle,
	background: Handle,
	menu_name: *const u8,
	class_name: *const u8,
}

#[repr(C)]
struct Msg {
	hwnd: Handle,
	message: u32,
	wparam: usize,
	lparam: isize,
	time: u32,
	pt: [i32; 2],
}

#[repr(C)]
struct CopyData {
	data: usize,
	len: u32,
	bytes: *const u8,
}

#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn ExitProcess(code: u32) -> !;
	fn GetModuleHandleA(name: *const u8) -> Handle;
	fn GetCommandLineA() -> *const u8;
	fn GetTickCount() -> u32;
	fn Sleep(ms: u32);
	fn CreateFileA(
		name: *const u8,
		access: u32,
		share: u32,
		sec: *const c_void,
		how: u32,
		flags: u32,
		template: Handle,
	) -> Handle;
	fn WriteFile(file: Handle, bytes: *const u8, len: u32, done: *mut u32, overlapped: *mut c_void) -> i32;
	fn CloseHandle(h: Handle) -> i32;
}

#[link(name = "user32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn RegisterClassA(class: *const WndClassA) -> u16;
	fn CreateWindowExA(
		ex: u32,
		class: *const u8,
		name: *const u8,
		style: u32,
		x: i32,
		y: i32,
		w: i32,
		h: i32,
		parent: Handle,
		menu: Handle,
		instance: Handle,
		param: *const c_void,
	) -> Handle;
	fn DefWindowProcA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
	fn FindWindowA(class: *const u8, title: *const u8) -> Handle;
	fn SendMessageA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
	fn PostMessageA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> i32;
	fn PeekMessageA(msg: *mut Msg, hwnd: Handle, min: u32, max: u32, remove: u32) -> i32;
	fn DispatchMessageA(msg: *const Msg) -> isize;
	fn MsgWaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, ms: u32, mask: u32) -> u32;
}

static mut LOG: Handle = null_mut();
static mut OWN: Handle = null_mut();
static mut LINE: [u8; 1_700] = [0; 1_700];

/// Writes one line to the log, `|` for a new line and `.` for anything else that is not printable.
fn say(parts: &[&[u8]]) {
	// SAFETY: one thread; the log handle is ours.
	unsafe {
		let mut at = 0usize;
		for part in parts {
			for &b in part.iter() {
				let c = match b {
					b'\n' => b'|',
					0x20..=0x7E => b,
					_ => b'.',
				};
				if let Some(slot) = LINE.get_mut(at) {
					*slot = c;
					at += 1;
				}
			}
		}
		if let Some(slot) = LINE.get_mut(at) {
			*slot = b'\n';
			at += 1;
		}
		let mut done = 0u32;
		WriteFile(LOG, LINE.as_ptr(), at as u32, &mut done, null_mut());
	}
}

unsafe extern "system" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
	if msg == WM_COPYDATA {
		let data = &*(lparam as *const CopyData);
		if data.data == NOTICE && !data.bytes.is_null() && data.len <= 1_600 {
			say(&[b"rx ", core::slice::from_raw_parts(data.bytes, data.len as usize)]);
			return 1;
		}
		return 0;
	}
	DefWindowProcA(hwnd, msg, wparam, lparam)
}

fn pump(ms: u32) {
	// SAFETY: a message loop on the thread that made the window.
	unsafe {
		let end = GetTickCount().wrapping_add(ms);
		let mut msg: Msg = core::mem::zeroed();
		loop {
			while PeekMessageA(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
				DispatchMessageA(&msg);
			}
			let left = end.wrapping_sub(GetTickCount()) as i32;
			if left <= 0 {
				return;
			}
			MsgWaitForMultipleObjects(0, null(), 0, left as u32, QS_ALLINPUT);
		}
	}
}

/// The helper's window, waiting up to five seconds for it to be there.
fn helper_window() -> Handle {
	for _ in 0..50 {
		// SAFETY: a class name with its zero.
		let found = unsafe { FindWindowA(b"LHQHostLink\0".as_ptr(), null()) };
		if !found.is_null() {
			return found;
		}
		// SAFETY: sleeps.
		unsafe { Sleep(100) };
	}
	null_mut()
}

fn request(body: &[u8]) {
	let helper = helper_window();
	if helper.is_null() {
		say(&[b"error no helper window"]);
		return;
	}
	let data = CopyData {
		data: REQUEST,
		len: body.len() as u32,
		bytes: body.as_ptr(),
	};
	// SAFETY: a window of another process, a COPYDATASTRUCT valid for the call.
	let taken = unsafe { SendMessageA(helper, WM_COPYDATA, OWN as usize, &data as *const CopyData as isize) };
	say(&[if taken != 0 { b"tx taken" } else { b"tx refused" }]);
}

fn number(text: &[u8], radix: u32) -> u32 {
	let mut n = 0u32;
	for &b in text {
		let digit = match b {
			b'0'..=b'9' => u32::from(b - b'0'),
			b'a'..=b'f' => u32::from(b - b'a') + 10,
			b'A'..=b'F' => u32::from(b - b'A') + 10,
			_ => break,
		};
		n = n.wrapping_mul(radix).wrapping_add(digit);
	}
	n
}

/// A body made of `text` where `&` is a new line, plus the empty line that ends the fields.
fn body_of(text: &[u8], out: &mut [u8]) -> usize {
	let mut at = 0usize;
	for &b in text {
		if let Some(slot) = out.get_mut(at) {
			*slot = if b == b'&' { b'\n' } else { b };
			at += 1;
		}
	}
	for _ in 0..2 {
		if let Some(slot) = out.get_mut(at) {
			*slot = b'\n';
			at += 1;
		}
	}
	at
}

fn is_dialog_up() -> bool {
	// SAFETY: the class name of a system message box, with its zero.
	unsafe { !FindWindowA(b"#32770\0".as_ptr(), null()).is_null() }
}

fn cycles(count: u32, name: &[u8]) {
	// A host that offers nothing: the module checks only the size and keeps the pointer.
	let host = HostV1 {
		size: core::mem::size_of::<HostV1>() as u32,
		send: None,
		log: None,
		hwnd: 0,
		now_ms: None,
	};
	for n in 0..count {
		match module::load_file(name, BUILD) {
			Err(failure) => {
				say(&[b"cycles ", name, b" failed ", failure.status.name().as_bytes()]);
				let _ = n;
				return;
			}
			Ok(loaded) => {
				// SAFETY: the table is the module's, `table_len` was checked below; the pointer calls follow the contract.
				let status = unsafe {
					let table = &*(loaded.table as usize as *const ChanTableV1);
					let started = match table.start {
						Some(start) if loaded.table_len as usize >= TABLE_SIZE_BASE => Status::from_raw(start(&host)),
						_ => Status::Corrupt,
					};
					if let (Status::Ok, Some(stop)) = (started, table.stop) {
						stop();
					}
					started
				};
				module::free(loaded);
				if status != Status::Ok {
					say(&[b"cycles ", name, b" failed start ", status.name().as_bytes()]);
					return;
				}
			}
		}
	}
	say(&[b"cycles ", name, b" ok"]);
}

fn run(args: &[u8]) {
	let mut words = args.split(|&b| b == b' ').filter(|w| !w.is_empty());
	let Some(path) = words.next() else { return };
	let mut zero_path = [0u8; 260];
	if let Some(room) = zero_path.get_mut(..path.len()) {
		room.copy_from_slice(path);
	}
	// SAFETY: the log is a file this program makes; the window class and window are this thread's own.
	unsafe {
		LOG = CreateFileA(zero_path.as_ptr(), 0x4000_0000, 3, null(), 2, 0, null_mut());
		let instance = GetModuleHandleA(null());
		let class = WndClassA {
			style: 0,
			wnd_proc,
			cls_extra: 0,
			wnd_extra: 0,
			instance,
			icon: null_mut(),
			cursor: null_mut(),
			background: null_mut(),
			menu_name: null(),
			class_name: b"HLBRKWnd\0".as_ptr(),
		};
		RegisterClassA(&class);
		OWN = CreateWindowExA(
			0,
			class.class_name,
			class.class_name,
			0x8000_0000,
			0,
			0,
			0,
			0,
			null_mut(),
			null_mut(),
			instance,
			null(),
		);
	}
	say(&[b"start"]);
	for word in words {
		let (verb, value) = match word.iter().position(|&b| b == b'=') {
			Some(at) => (word.get(..at).unwrap_or(&[]), word.get(at + 1..).unwrap_or(&[])),
			None => (word, &b""[..]),
		};
		let mut body = [0u8; 1_536];
		match verb {
			b"sub" => {
				let mut text = [0u8; 200];
				let head: &[u8] = b"op=subscribe&channels=";
				let n = head.len() + value.len().min(100);
				if let Some(room) = text.get_mut(..head.len()) {
					room.copy_from_slice(head);
				}
				if let Some(room) = text.get_mut(head.len()..n) {
					room.copy_from_slice(value.get(..n - head.len()).unwrap_or(&[]));
				}
				let len = body_of(text.get(..n).unwrap_or(&[]), &mut body);
				request(body.get(..len).unwrap_or(&[]));
			}
			b"unsub" => {
				let len = body_of(b"op=unsubscribe", &mut body);
				request(body.get(..len).unwrap_or(&[]));
			}
			b"send" => {
				let colon = value.iter().position(|&b| b == b':').unwrap_or(value.len());
				let (channel, inner) = (value.get(..colon).unwrap_or(&[]), value.get(colon + 1..).unwrap_or(&[]));
				let mut at = body_of(b"op=send", &mut body) - 1;
				for part in [&b"channel="[..], channel, b"\n\n"] {
					if let Some(room) = body.get_mut(at..at + part.len()) {
						room.copy_from_slice(part);
						at += part.len();
					}
				}
				let mut text = [0u8; 600];
				let n = body_of(inner, &mut text);
				if let (Some(room), Some(bytes)) = (body.get_mut(at..at + n), text.get(..n)) {
					room.copy_from_slice(bytes);
					at += n;
				}
				request(body.get(..at).unwrap_or(&[]));
			}
			b"post" => {
				let helper = helper_window();
				// SAFETY: a window of another process.
				unsafe { PostMessageA(helper, number(value, 16), 0, 0) };
				say(&[b"post ", value]);
			}
			b"wait" => pump(number(value, 10)),
			b"stall" => {
				// SAFETY: sleeps; the window is not served meanwhile, which is the point.
				unsafe { Sleep(number(value, 10)) };
				say(&[b"stall ", value]);
			}
			b"load" => {
				match module::load_file(value, BUILD) {
					Ok(loaded) => {
						say(&[b"load ", value, b" OK"]);
						module::free(loaded);
					}
					Err(failure) => say(&[b"load ", value, b" ", failure.status.name().as_bytes()]),
				}
				say(&[if is_dialog_up() { b"box found" } else { b"box none" }]);
			}
			b"cycles" => {
				let colon = value.iter().position(|&b| b == b':').unwrap_or(value.len());
				cycles(
					number(value.get(..colon).unwrap_or(&[]), 10),
					value.get(colon + 1..).unwrap_or(&[]),
				);
			}
			b"die" => break,
			_ => say(&[b"error unknown command ", word]),
		}
	}
	say(&[b"done"]);
	// SAFETY: closes the log.
	unsafe { CloseHandle(LOG) };
}

#[no_mangle]
pub extern "C" fn start() -> ! {
	// SAFETY: the command line is a zero-ended string that lives as long as the process.
	unsafe {
		let p = GetCommandLineA();
		let mut n = 0;
		while *p.add(n) != 0 {
			n += 1;
		}
		let all = core::slice::from_raw_parts(p, n);
		let mut i = 0;
		if all.first() == Some(&b'"') {
			i = 1;
			while all.get(i).is_some_and(|&c| c != b'"') {
				i += 1;
			}
			i += 1;
		} else {
			while all.get(i).is_some_and(|&c| c != b' ') {
				i += 1;
			}
		}
		run(all.get(i.min(n)..).unwrap_or(&[]));
		ExitProcess(0)
	}
}

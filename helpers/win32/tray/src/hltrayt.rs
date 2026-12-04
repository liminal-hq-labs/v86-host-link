// HLTRAYT.EXE: a test tool for HLTRAY.EXE. It plays the helper's broker (the window class `LHQHostLink` and its `WM_COPYDATA` notices, scripted) and
// reads what the tray's windows say, writing each fact to a log file. Test only: never on a product disc.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `HLTRAYT.EXE LOG COMMAND...`, each command a word (`_` in a value is a space, `&` a new line):
//!
//! - `broker`: make the helper's window. A `subscribe` is answered `subscribed`; every request is logged as `rx <body>`.
//! - `link=up:CAPS` and `link=down`: send an `op=link` notice to the subscribed window.
//! - `msg=CHANNEL:DIR:FIELDS`: send an `op=msg` copy (`DIR` is `in` for the page's message, `out` for the guest's) whose data is the body `FIELDS`.
//! - `wait=MS`: handle messages for that long.
//! - `tip`: log the tray's tool tip (its hidden window's text) as `tip ...`, or `tip none`.
//! - `sound`: log the Sound card window's title and every child's text, one `row N text` each, or `sound none`; `box` does the same for a message box.
//! - `click=ID`: press the child with that control ID in the Sound card window (`1` is Play a test sound).
//! - `size=ID`: log `size ID WxH at X,Y` (pixels, X and Y from the window's client corner) for the child with that control ID in the Sound card window, or `size none`.
//! - `die`: end at once.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]

use core::ffi::c_void;
use core::ptr::{null, null_mut};

quill_w32rt::runtime!();

type Handle = *mut c_void;

const REQUEST: usize = 0x484C_4B01;
const NOTICE: usize = 0x484C_4B02;
const WM_COPYDATA: u32 = 0x4A;
const BM_CLICK: u32 = 0xF5;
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
	fn SendMessageTimeoutA(
		hwnd: Handle,
		msg: u32,
		wparam: usize,
		lparam: isize,
		flags: u32,
		ms: u32,
		result: *mut usize,
	) -> isize;
	fn PeekMessageA(msg: *mut Msg, hwnd: Handle, min: u32, max: u32, remove: u32) -> i32;
	fn DispatchMessageA(msg: *const Msg) -> isize;
	fn MsgWaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, ms: u32, mask: u32) -> u32;
	fn GetWindowTextA(hwnd: Handle, text: *mut u8, max: i32) -> i32;
	fn GetWindow(hwnd: Handle, command: u32) -> Handle;
	fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
	fn GetDlgCtrlID(hwnd: Handle) -> i32;
	fn GetWindowRect(hwnd: Handle, rect: *mut [i32; 4]) -> i32;
	fn IsWindowEnabled(hwnd: Handle) -> i32;
	fn ScreenToClient(hwnd: Handle, point: *mut [i32; 2]) -> i32;
}

static mut LOG: Handle = null_mut();
static mut OWN: Handle = null_mut();
/// The window that subscribed, and whether its answer is still to be sent.
static mut CLIENT: Handle = null_mut();
static mut ANSWER: bool = false;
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

fn has(body: &[u8], what: &[u8]) -> bool {
	body.windows(what.len()).any(|w| w == what)
}

unsafe extern "system" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
	if msg == WM_COPYDATA {
		let data = &*(lparam as *const CopyData);
		if data.data == REQUEST && !data.bytes.is_null() && data.len <= 1_600 {
			let body = core::slice::from_raw_parts(data.bytes, data.len as usize);
			say(&[b"rx ", body]);
			if has(body, b"op=subscribe\n") {
				CLIENT = wparam as Handle;
				ANSWER = true;
			}
			return 1;
		}
		return 0;
	}
	DefWindowProcA(hwnd, msg, wparam, lparam)
}

/// Sends the client a notice; the helper does the same with a time-out.
fn notice(body: &[u8]) {
	// SAFETY: a window of another process and a COPYDATASTRUCT valid for the call.
	unsafe {
		if CLIENT.is_null() {
			say(&[b"error no subscriber"]);
			return;
		}
		let data = CopyData {
			data: NOTICE,
			len: body.len() as u32,
			bytes: body.as_ptr(),
		};
		let mut result = 0usize;
		let sent = SendMessageTimeoutA(
			CLIENT,
			WM_COPYDATA,
			OWN as usize,
			&data as *const CopyData as isize,
			2,
			1_000,
			&mut result,
		);
		say(&[if sent != 0 && result != 0 {
			b"tx taken"
		} else {
			b"tx refused"
		}]);
	}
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
			if ANSWER {
				ANSWER = false;
				notice(b"op=subscribed\nn=1\n\n");
			}
			let left = end.wrapping_sub(GetTickCount()) as i32;
			if left <= 0 {
				return;
			}
			MsgWaitForMultipleObjects(0, null(), 0, left.min(50) as u32, QS_ALLINPUT);
		}
	}
}

fn number(text: &[u8]) -> u32 {
	let mut n = 0u32;
	for &b in text {
		if !b.is_ascii_digit() {
			break;
		}
		n = n.wrapping_mul(10).wrapping_add(u32::from(b - b'0'));
	}
	n
}

/// `text` with `&` as a new line and `_` as a space, appended to `out` at `at`; the new end.
fn fields_into(text: &[u8], out: &mut [u8], mut at: usize) -> usize {
	for &b in text {
		let c = match b {
			b'&' => b'\n',
			b'_' => b' ',
			_ => b,
		};
		if let Some(slot) = out.get_mut(at) {
			*slot = c;
			at += 1;
		}
	}
	at
}

fn append(out: &mut [u8], at: usize, text: &[u8]) -> usize {
	let mut at = at;
	for &b in text {
		if let Some(slot) = out.get_mut(at) {
			*slot = b;
			at += 1;
		}
	}
	at
}

fn dump_tip() {
	// SAFETY: a class name with its zero; a buffer of the size given.
	unsafe {
		let main = FindWindowA(b"HLTrayWnd\0".as_ptr(), null());
		if main.is_null() {
			say(&[b"tip none"]);
			return;
		}
		let mut text = [0u8; 128];
		let n = GetWindowTextA(main, text.as_mut_ptr(), 128).max(0) as usize;
		say(&[b"tip ", text.get(..n).unwrap_or(&[])]);
	}
}

/// Logs a window's title and every child's text: `tag` then the title, then one `row N #ID text` for each child, or `tag none`.
fn dump_window(class: &[u8], title: *const u8, tag: &[u8]) {
	// SAFETY: class names and titles with their zeros; the children are walked with GetWindow.
	unsafe {
		let sound = FindWindowA(class.as_ptr(), title);
		if sound.is_null() {
			say(&[tag, b" none"]);
			return;
		}
		let mut text = [0u8; 160];
		let n = GetWindowTextA(sound, text.as_mut_ptr(), 160).max(0) as usize;
		say(&[tag, b" ", text.get(..n).unwrap_or(&[])]);
		// GW_CHILD, then GW_HWNDNEXT.
		let mut child = GetWindow(sound, 5);
		let mut row = 0u8;
		while !child.is_null() && row < 90 {
			let n = GetWindowTextA(child, text.as_mut_ptr(), 160).max(0) as usize;
			let mut id = [
				b'0' + (row / 10),
				b'0' + (row % 10),
				b' ',
				b'#',
				b'0' + (GetDlgCtrlID(child).clamp(0, 9) as u8),
				b' ',
			];
			if row < 10 {
				id[0] = b' ';
			}
			say(&[b"row ", &id, text.get(..n).unwrap_or(&[])]);
			child = GetWindow(child, 2);
			row += 1;
		}
	}
}

fn click(id: u32) {
	// SAFETY: a window of another process.
	unsafe {
		let sound = FindWindowA(b"HLTraySound\0".as_ptr(), null());
		let button = if sound.is_null() {
			null_mut()
		} else {
			GetDlgItem(sound, id as i32)
		};
		if button.is_null() {
			say(&[b"click none"]);
			return;
		}
		let mut result = 0usize;
		SendMessageTimeoutA(button, BM_CLICK, 0, 0, 2, 2_000, &mut result);
		say(&[b"click ok"]);
	}
}

/// A number as decimal text in `buf`; the digits are the tail of it.
fn digits(mut value: u32, buf: &mut [u8; 11]) -> &[u8] {
	let mut at = buf.len();
	loop {
		at -= 1;
		buf[at] = b'0' + (value % 10) as u8;
		value /= 10;
		if value == 0 || at == 0 {
			break;
		}
	}
	&buf[at..]
}

/// Logs a control's size and place in the Sound card window and whether it is enabled (`size ID WxH at X,Y enabled`).
fn size(id: u32) {
	// SAFETY: a window of another process; plain reads.
	unsafe {
		let sound = FindWindowA(b"HLTraySound\0".as_ptr(), null());
		let button = if sound.is_null() {
			null_mut()
		} else {
			GetDlgItem(sound, id as i32)
		};
		let mut rect = [0i32; 4];
		if button.is_null() || GetWindowRect(button, &mut rect) == 0 {
			say(&[b"size none"]);
			return;
		}
		let mut corner = [rect[0], rect[1]];
		ScreenToClient(sound, &mut corner);
		let (mut a, mut b, mut c, mut d, mut e) = ([0u8; 11], [0u8; 11], [0u8; 11], [0u8; 11], [0u8; 11]);
		say(&[
			b"size ",
			digits(id, &mut a),
			b" ",
			digits((rect[2] - rect[0]).max(0) as u32, &mut b),
			b"x",
			digits((rect[3] - rect[1]).max(0) as u32, &mut c),
			b" at ",
			digits(corner[0].max(0) as u32, &mut d),
			b",",
			digits(corner[1].max(0) as u32, &mut e),
			if IsWindowEnabled(button) != 0 {
				b" enabled"
			} else {
				b" disabled"
			},
		]);
	}
}

fn run(args: &[u8]) {
	let mut words = args.split(|&b| b == b' ').filter(|w| !w.is_empty());
	let Some(path) = words.next() else { return };
	let mut zero_path = [0u8; 260];
	if let Some(room) = zero_path.get_mut(..path.len()) {
		room.copy_from_slice(path);
	}
	// SAFETY: the log is a file this program makes.
	unsafe {
		LOG = CreateFileA(zero_path.as_ptr(), 0x4000_0000, 3, null(), 2, 0, null_mut());
	}
	say(&[b"start"]);
	for word in words {
		let (verb, value) = match word.iter().position(|&b| b == b'=') {
			Some(at) => (word.get(..at).unwrap_or(&[]), word.get(at + 1..).unwrap_or(&[])),
			None => (word, &b""[..]),
		};
		match verb {
			b"broker" => {
				// SAFETY: this thread's own class and window, named as the helper's is.
				unsafe {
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
						class_name: b"LHQHostLink\0".as_ptr(),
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
			}
			b"link" => {
				let mut body = [0u8; 400];
				let mut at = 0;
				if let Some(caps) = value.strip_prefix(b"up:") {
					at = append(&mut body, at, b"op=link\nstate=up\ncaps=");
					at = fields_into(caps, &mut body, at);
					at = append(&mut body, at, b"\n\n");
				} else {
					at = append(&mut body, at, b"op=link\nstate=down\ncaps=\n\n");
				}
				notice(body.get(..at).unwrap_or(&[]));
			}
			b"msg" => {
				let mut parts = value.splitn(3, |&b| b == b':');
				let (channel, dir, fields) = (
					parts.next().unwrap_or(&[]),
					parts.next().unwrap_or(&[]),
					parts.next().unwrap_or(&[]),
				);
				let mut body = [0u8; 800];
				let mut at = append(&mut body, 0, b"op=msg\nchannel=");
				at = append(&mut body, at, channel);
				at = append(&mut body, at, b"\ndir=");
				at = append(&mut body, at, dir);
				at = append(&mut body, at, b"\n\n");
				at = fields_into(fields, &mut body, at);
				at = append(&mut body, at, b"\n\n");
				notice(body.get(..at).unwrap_or(&[]));
			}
			b"wait" => pump(number(value)),
			b"tip" => dump_tip(),
			b"sound" => dump_window(b"HLTraySound\0", null(), b"sound"),
			b"box" => dump_window(b"#32770\0", null(), b"box"),
			b"click" => click(number(value)),
			b"size" => size(number(value)),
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

// HOSTLINK.EXE: the ReactOS demo's guest helper. It joins the clipboard viewer chain with a hidden window, owns COM1, and speaks the host link
// (SPEC.md) with the page: the guest's copies go out, the page's copies come in. All the deciding is in `host-link-guest`
// (tested on the host); this file is the Win32 around it. One thread, one loop: messages, a read of the port, the helper's timers, one packet out.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `HOSTLINK.EXE` starts the helper (from the Run key); `HOSTLINK.EXE /quit` ends the one that is running; `/send FILE` is a stub that exits
//! with 3 until files arrive (WP-HOST-5). The helper makes no window anyone can see and no sound; when COM1 is absent or taken it ends quietly.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]

mod broker;
mod clip;
mod modules;
mod port;
mod rt;
mod sys;

use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use host_link_guest::{Buffers, Clipboard, Helper, TaskKind};

use clip::Win32Clip;
use port::Com;
use sys::*;

/// The window class, which `/quit` finds the running helper by.
const CLASS: &[u8] = b"LHQHostLink\0";
/// The largest message the helper takes: 4 MiB (a picture's limit) and a header.
const CLIP_LANE: usize = 4 * 1024 * 1024 + 4096;

/// How often the clipboard's sequence number is read, whatever the viewer chain says.
const CLIP_POLL_MS: u32 = 250;

/// The next window in the viewer chain, kept for the window procedure (which must pass every message on at once).
static NEXT_VIEWER: AtomicUsize = AtomicUsize::new(0);
/// A clipboard change arrived; the loop takes it and tells the helper.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Set while `SetClipboardViewer` runs: the message it sends the new viewer straight away is not a copy.
static JOINING: AtomicBool = AtomicBool::new(false);

static mut PAYLOAD: [u8; 4096] = [0; 4096];
static mut LANE_CTL: [u8; 1024] = [0; 1024];
static mut LANE_FILE: [u8; 256] = [0; 256];
static mut LANE_TIME: [u8; 256] = [0; 256];
static mut LANE_DISPLAY: [u8; 256] = [0; 256];
static mut LANE_AUDIO: [u8; 1024] = [0; 1024];
static mut LANE_POWER: [u8; 512] = [0; 512];
static mut LANE_SYS: [u8; 1024] = [0; 1024];
static mut LANE_LOG: [u8; 512] = [0; 512];
static mut LANE_POINTER: [u8; 512] = [0; 512];
static mut READ: [u8; 8192] = [0; 8192];
/// The body of the task being carried out.
static mut TASK: [u8; 1_536] = [0; 1_536];
/// The helper's state. It lives here, not in `run`, because a module's `send` and `log` reach it through plain function pointers.
static mut HELPER: core::mem::MaybeUninit<Helper<'static>> = core::mem::MaybeUninit::uninit();

/// The build this program and its modules come from (`HOSTLINK_BUILD_ID`, set by `build.sh`): a release build takes only its own.
const BUILD: u32 = quill_w32rt::build_id!();

/// The helper. Called only on the helper's one thread, never while another reference to it is held across a call into a module.
fn helper() -> &'static mut Helper<'static> {
	// SAFETY: written once in `run` before any caller; one thread; no reference is kept across a call that could come back here.
	unsafe { HELPER.assume_init_mut() }
}

unsafe extern "system" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
	match msg {
		WM_DRAWCLIPBOARD => {
			if !JOINING.load(Ordering::Relaxed) {
				clip::DRAWS.fetch_add(1, Ordering::Relaxed);
				CHANGED.store(true, Ordering::Relaxed);
			}
			// The chain only works if every viewer passes the message on.
			let next = NEXT_VIEWER.load(Ordering::Relaxed);
			if next != 0 {
				SendMessageA(next as Handle, msg, wparam, lparam);
			}
			0
		}
		WM_CHANGECBCHAIN => {
			// wparam is the window that left, lparam the one after it.
			let next = NEXT_VIEWER.load(Ordering::Relaxed);
			if wparam == next {
				NEXT_VIEWER.store(lparam as usize, Ordering::Relaxed);
			} else if next != 0 {
				SendMessageA(next as Handle, msg, wparam, lparam);
			}
			0
		}
		// The window is destroyed last, after the modules and the port are let go (`run`), so that a second instance's `/quit` can tell by the
		// window that the helper has finished.
		WM_CLOSE => {
			PostQuitMessage(0);
			0
		}
		WM_DESTROY => {
			ChangeClipboardChain(hwnd, NEXT_VIEWER.load(Ordering::Relaxed) as Handle);
			PostQuitMessage(0);
			0
		}
		WM_COPYDATA => broker::on_copydata(wparam, lparam) as isize,
		WM_QUERYENDSESSION => 1,
		WM_ENDSESSION => {
			if wparam != 0 {
				ChangeClipboardChain(hwnd, NEXT_VIEWER.load(Ordering::Relaxed) as Handle);
			}
			0
		}
		// What the helper does not handle goes to the modules first (a mixer's callback, a message of a module's own).
		_ if modules::window(msg, wparam, lparam) => 0,
		_ => DefWindowProcA(hwnd, msg, wparam, lparam),
	}
}

/// What follows the program name on the command line.
fn arguments() -> &'static [u8] {
	// SAFETY: the command line is a NUL-terminated string that lives as long as the process.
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
		all.get(i.min(n)..).unwrap_or(&[])
	}
}

fn has_switch(args: &[u8], name: &[u8]) -> bool {
	args.split(|&c| c == b' ').any(|word| {
		word.len() == name.len() + 1 && word.first() == Some(&b'/') && word.get(1..).is_some_and(|w| w.eq_ignore_ascii_case(name))
	})
}

/// Reserves and commits memory for a buffer; `None` when the system has none to give.
fn buffer(bytes: usize) -> Option<&'static mut [u8]> {
	// SAFETY: a fresh allocation nothing else points to, kept for the life of the process.
	unsafe {
		let p = VirtualAlloc(null(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
		if p.is_null() {
			None
		} else {
			Some(core::slice::from_raw_parts_mut(p, bytes))
		}
	}
}

/// Does what the helper has queued for the world outside the port: the tools' requests are answered, the page's messages go to their
/// modules, the copies and the replies go to the tools' windows.
///
/// # Safety
/// On the helper's thread, with no reference to the helper held.
unsafe fn service() {
	broker::serve(&mut TASK);
	while let Some(task) = helper().next_task(&mut TASK) {
		let Some(body) = TASK.get(..task.len) else { continue };
		match task.kind {
			TaskKind::Module => modules::deliver(&task, body),
			TaskKind::Link => modules::link(task.id, body),
			_ => broker::send(&task, body),
		}
		// A module's answer or a tool's request may have queued more; the loop picks it up.
	}
	broker::serve(&mut TASK);
}

fn run() -> u32 {
	// SAFETY: one thread owns every static buffer and the window; the pointers to them are taken once.
	unsafe {
		// One helper at a time: a second one ends at once, quietly.
		let mutex = CreateMutexA(null(), 0, CLASS.as_ptr());
		if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
			return 0;
		}
		let Some(mut com) = Com::open() else { return 0 };
		let (Some(rx), Some(tx)) = (buffer(CLIP_LANE), buffer(CLIP_LANE)) else {
			com.close();
			return 0;
		};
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
			class_name: CLASS.as_ptr(),
		};
		RegisterClassA(&class);
		// Never shown: a top-level window the viewer chain and `/quit` can reach.
		let hwnd = CreateWindowExA(
			0,
			CLASS.as_ptr(),
			CLASS.as_ptr(),
			WS_POPUP,
			0,
			0,
			0,
			0,
			null_mut(),
			null_mut(),
			instance,
			null(),
		);
		if hwnd.is_null() {
			com.close();
			return 0;
		}
		let mut clipboard = Win32Clip::new(hwnd);
		JOINING.store(true, Ordering::Relaxed);
		let next = SetClipboardViewer(hwnd);
		NEXT_VIEWER.store(next as usize, Ordering::Relaxed);
		JOINING.store(false, Ordering::Relaxed);

		HELPER.write(Helper::with_kit_lanes(
			Buffers {
				payload: &mut PAYLOAD,
				lanes: [&mut LANE_CTL, rx, &mut LANE_FILE, &mut LANE_TIME, &mut LANE_DISPLAY],
				tx,
			},
			[
				&mut LANE_AUDIO,
				&mut LANE_POWER,
				&mut LANE_SYS,
				&mut LANE_LOG,
				&mut LANE_POINTER,
			],
			CLIP_LANE as u32,
		));
		broker::start(hwnd);
		// The modules join before the first `hello`, so it lists their channels.
		modules::load_all(hwnd);
		helper().start(&mut clipboard);

		let mut msg: Msg = core::mem::zeroed();
		let mut quit = false;
		// The viewer chain only reaches a window while every viewer ahead of it passes the message on; the clipboard's own sequence number is read
		// as well, four times a second, so a copy is never missed because another program broke the chain.
		let mut seen = clipboard.sequence();
		let mut polled = GetTickCount();
		while !quit {
			while PeekMessageA(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
				if msg.message == WM_QUIT {
					quit = true;
					break;
				}
				DispatchMessageA(&msg);
			}
			if quit {
				break;
			}
			let now = GetTickCount();
			// The port: take a finished read, then start the next.
			let mut failed = false;
			let mut got = match com.collect_read() {
				Ok(n) => n,
				Err(()) => {
					failed = true;
					None
				}
			};
			let mut spin = false;
			loop {
				if let Some(n) = got.take() {
					if let Some(bytes) = READ.get(..n as usize) {
						helper().on_bytes(bytes, &mut clipboard, now);
					}
				}
				match com.start_read(&mut READ) {
					Ok(Some(n)) if n > 0 => got = Some(n),
					Ok(Some(_)) => {
						// Finished with nothing: do not ask again until the loop has waited.
						spin = true;
						break;
					}
					Ok(None) => break,
					Err(()) => {
						failed = true;
						break;
					}
				}
			}
			if now.wrapping_sub(polled) >= CLIP_POLL_MS {
				polled = now;
				let current = clipboard.sequence();
				if current != seen {
					seen = current;
					CHANGED.store(true, Ordering::Relaxed);
				}
			}
			if CHANGED.swap(false, Ordering::Relaxed) {
				helper().on_clipboard_change(now);
			}
			helper().tick(&mut clipboard, now);
			service();
			modules::tick(now);
			// What the modules and the tools said while that ran goes out in this pass.
			service();
			helper().pump(&mut com, &mut clipboard);
			if failed || helper().failed() {
				break;
			}
			// Wait for the port, a message or the helper's own next deadline; never longer than a second.
			let wait = if helper().busy() {
				0
			} else {
				let due = helper().next_due(GetTickCount()).unwrap_or(CLIP_POLL_MS).min(CLIP_POLL_MS);
				if spin {
					due.min(20)
				} else {
					due
				}
			};
			let events = [com.read_event()];
			MsgWaitForMultipleObjects(1, events.as_ptr(), 0, wait, QS_ALLINPUT);
		}
		// The page is told, then the modules and the port are let go.
		helper().bye();
		helper().pump(&mut com, &mut clipboard);
		modules::stop_all();
		clipboard.discard();
		com.close();
		DestroyWindow(hwnd);
		0
	}
}

#[no_mangle]
pub extern "C" fn start() -> ! {
	let args = arguments();
	let code = if has_switch(args, b"quit") {
		// SAFETY: finds the running helper's window, asks it to close and waits (at most 5 s) for the window to go: the helper destroys it last.
		unsafe {
			let window = FindWindowA(CLASS.as_ptr(), null());
			if !window.is_null() {
				PostMessageA(window, WM_CLOSE, 0, 0);
				let mut waited = 0;
				while IsWindow(window) != 0 && waited < 5_000 {
					Sleep(50);
					waited += 50;
				}
			}
		}
		0
	} else if has_switch(args, b"send") {
		// Files come with WP-HOST-5: until then there is never a helper to hand one to.
		3
	} else {
		run()
	};
	// SAFETY: ends the process.
	unsafe { ExitProcess(code) }
}

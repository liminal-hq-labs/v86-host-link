// HLTRAY.EXE: the Host Link Kit's tray icon and Sound card window. A client of HOSTLINK.EXE's local broker (WIN-4): it finds the helper's window,
// subscribes to `audio` and `ctl`, shows the link in the notification area in four states, and, while its Sound card window is open, asks the
// page for `audio stats` (`audio watch`, HL-30). It changes nothing in the guest except to play the test tone.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `HLTRAY.EXE` starts the tray icon (a second copy hands over to the first); `/sound` opens the Sound card window and `/status` the status
//! box, in the running copy or a new one. The Sound card window is built with `CreateWindowEx`, not from a resource: no resource compiler is
//! in the toolchain, and the controls are a table of rows. The icons are the 16-colour DIB images of `icons/`, made into icons with
//! `CreateIconFromResourceEx`.
#![no_std]
#![no_main]
#![allow(static_mut_refs)]

use core::ffi::c_void;
use core::ptr::{null, null_mut};

use host_link_wire::{Body, BodyWriter};

quill_w32rt::runtime!();

type Handle = *mut c_void;

/// Every string the program shows or matches, in one place. Text for people is in the Windows ANSI code page (`\x85` is the ellipsis).
mod text {
	// What it finds and registers.
	pub const MAIN_CLASS: &[u8] = b"HLTrayWnd\0";
	pub const SOUND_CLASS: &[u8] = b"HLTraySound\0";
	pub const HELPER_CLASS: &[u8] = b"LHQHostLink\0";
	pub const TASKBAR_CREATED: &[u8] = b"TaskbarCreated\0";
	pub const STATIC: &[u8] = b"STATIC\0";
	pub const BUTTON: &[u8] = b"BUTTON\0";
	// The tool tip, by state. The channels follow `CONNECTED`.
	pub const TIP_WAITING: &[u8] = b"Host link: waiting for the helper";
	pub const TIP_NO_PAGE: &[u8] = b"Host link: no page connected";
	pub const TIP_ERROR: &[u8] = b"Host link: channel error";
	pub const TIP_CONNECTED: &[u8] = b"Host link connected: ";
	pub const TIP_MIC: &[u8] = b"Host link connected, mic on: ";
	pub const ELLIPSIS: &[u8] = b", \x85";
	// The menu.
	pub const MENU_STATUS: &[u8] = b"Host link status\x85\0";
	pub const MENU_SOUND: &[u8] = b"Sound card\x85\0";
	pub const MENU_ABOUT: &[u8] = b"About the Host Link Kit\0";
	pub const MENU_EXIT: &[u8] = b"Exit\0";
	// The Sound card window.
	pub const SOUND_TITLE: &[u8] = b"Sound Card\0";
	pub const PLAY: &[u8] = b"&Play a test sound\0";
	pub const CLOSE: &[u8] = b"&Close\0";
	pub const LABELS: [&[u8]; 7] = [
		b"Sound card:\0",
		b"Playing:\0",
		b"Frames played:\0",
		b"Underruns:\0",
		b"Page output:\0",
		b"Microphone:\0",
		b"PC volume:\0",
	];
	pub const UNKNOWN: &[u8] = b"Not told yet";
	pub const NO_HELPER: &[u8] = b"Waiting for the helper";
	pub const NO_PAGE: &[u8] = b"Waiting for the page";
	pub const NO_CARD: &[u8] = b"No sound card";
	pub const DRIVER: &[u8] = b", driver ";
	pub const PLAYING: &[u8] = b"Playing at ";
	pub const QUIET: &[u8] = b"Quiet at ";
	pub const HZ: &[u8] = b" Hz";
	pub const OUTPUT: [&[u8]; 5] = [UNKNOWN, b"On", b"Off", b"Suspended", b"Muted"];
	pub const MIC: [&[u8]; 5] = [
		UNKNOWN,
		b"The page's microphone is off",
		b"The page's microphone is on",
		b"The page's microphone is blocked",
		b"The page has no microphone",
	];
	pub const MASTER: &[u8] = b"Master ";
	pub const WAVE: &[u8] = b", wave ";
	pub const PERCENT: &[u8] = b"%";
	pub const MUTED: &[u8] = b" (muted)";
	pub const NO_MIXER: &[u8] = b"No volume control";
	// The status box and the About box.
	pub const STATUS_TITLE: &[u8] = b"Host Link Status\0";
	pub const STATUS_HELPER: &[u8] = b"Helper: ";
	pub const STATUS_PAGE: &[u8] = b"\r\nPage: ";
	pub const STATUS_CHANNELS: &[u8] = b"\r\nChannels: ";
	pub const RUNNING: &[u8] = b"running";
	pub const NOT_RUNNING: &[u8] = b"not running";
	pub const CONNECTED: &[u8] = b"connected";
	pub const NOT_CONNECTED: &[u8] = b"not connected";
	pub const NONE: &[u8] = b"none";
	pub const ABOUT_TITLE: &[u8] = b"About the Host Link Kit\0";
	pub const ABOUT: &[u8] = b"Host Link Kit\r\nTray icon and sound card tool\r\n\r\n(c) Copyright 2026 Liminal HQ, Scott Morris\r\nApache-2.0 OR MIT\0";
	// What the page's channel names are called in the tool tip and the status box.
	pub const NAMES: [(&[u8], &[u8]); 9] = [
		(b"clip", b"clipboard"),
		(b"file", b"files"),
		(b"time", b"clock"),
		(b"display", b"screen"),
		(b"audio", b"audio"),
		(b"power", b"power"),
		(b"sys", b"system"),
		(b"log", b"log"),
		(b"pointer", b"pointer"),
	];
	// What the broker and the page say, and what this says to them.
	pub const SUBSCRIBE: &[u8] = b"subscribe";
	pub const CHANNELS: &[u8] = b"channels";
	pub const CHANNEL_LIST: &[u8] = b"audio,ctl";
	pub const SEND: &[u8] = b"send";
	pub const WATCH: &[u8] = b"watch";
	pub const STATE: &[u8] = b"state";
	pub const OPEN: &[u8] = b"open";
	pub const CLOSED: &[u8] = b"closed";
	pub const UNSUBSCRIBE: &[u8] = b"unsubscribe";
}

const NOTICE: usize = 0x484C_4B02;
const REQUEST: usize = 0x484C_4B01;

// Window messages and the program's own.
const WM_DESTROY: u32 = 0x02;
const WM_SETFOCUS: u32 = 0x07;
const WM_CLOSE: u32 = 0x10;
const WM_SETFONT: u32 = 0x30;
const WM_COPYDATA: u32 = 0x4A;
const WM_COMMAND: u32 = 0x111;
const WM_TIMER: u32 = 0x113;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_RBUTTONUP: u32 = 0x205;
const DM_GETDEFID: u32 = 0x400;
const DC_HASDEFID: isize = 0x534B;
const APP_TRAY: u32 = 0x8001;
const APP_SOUND: u32 = 0x8002;
const APP_STATUS: u32 = 0x8003;

const ID_PLAY: usize = 1;
const ID_CLOSE: usize = 2;
const ID_STATUS: usize = 101;
const ID_SOUND: usize = 102;
const ID_ABOUT: usize = 103;
const ID_EXIT: usize = 104;

/// How often the tray looks at the link and redraws: twice a second.
const TICK_MS: u32 = 500;
/// A channel error keeps the icon amber for this long.
const ERROR_MS: u32 = 30_000;
/// While the Sound card window is open it says so to the page this often (the page stops after three times as long).
const WATCH_EVERY: u32 = 10;
/// The page's frame count is "playing" when it has moved within this long.
const PLAYING_MS: u32 = 1_500;
/// A tool tip holds 63 characters on Windows 95.
const TIP_MAX: usize = 63;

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

#[repr(C)]
struct Rect {
	left: i32,
	top: i32,
	right: i32,
	bottom: i32,
}

/// `NOTIFYICONDATAA` as Windows 95's shell reads it: 88 bytes, a 64-character tip.
#[repr(C)]
struct NotifyIcon {
	size: u32,
	hwnd: Handle,
	id: u32,
	flags: u32,
	callback: u32,
	icon: Handle,
	tip: [u8; 64],
}

#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn ExitProcess(code: u32) -> !;
	fn GetModuleHandleA(name: *const u8) -> Handle;
	fn GetCommandLineA() -> *const u8;
	fn GetTickCount() -> u32;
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
	fn DestroyWindow(hwnd: Handle) -> i32;
	fn FindWindowA(class: *const u8, title: *const u8) -> Handle;
	fn SendMessageA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
	fn SendMessageTimeoutA(
		hwnd: Handle,
		msg: u32,
		wparam: usize,
		lparam: isize,
		flags: u32,
		ms: u32,
		result: *mut usize,
	) -> isize;
	fn PostMessageA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> i32;
	fn GetMessageA(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
	fn TranslateMessage(msg: *const Msg) -> i32;
	fn DispatchMessageA(msg: *const Msg) -> isize;
	fn IsDialogMessageA(hwnd: Handle, msg: *const Msg) -> i32;
	fn PostQuitMessage(code: i32);
	fn SetTimer(hwnd: Handle, id: usize, ms: u32, proc: *const c_void) -> usize;
	fn SetWindowTextA(hwnd: Handle, text: *const u8) -> i32;
	fn SetFocus(hwnd: Handle) -> Handle;
	fn SetForegroundWindow(hwnd: Handle) -> i32;
	fn GetSystemMetrics(index: i32) -> i32;
	fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex: u32) -> i32;
	fn LoadCursorA(instance: Handle, name: usize) -> Handle;
	fn GetCursorPos(point: *mut [i32; 2]) -> i32;
	fn CreatePopupMenu() -> Handle;
	fn AppendMenuA(menu: Handle, flags: u32, id: usize, text: *const u8) -> i32;
	fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, reserved: i32, hwnd: Handle, rect: *const Rect) -> i32;
	fn DestroyMenu(menu: Handle) -> i32;
	fn MessageBoxA(hwnd: Handle, text: *const u8, caption: *const u8, flags: u32) -> i32;
	fn RegisterWindowMessageA(name: *const u8) -> u32;
	fn CreateIconFromResourceEx(bits: *const u8, size: u32, icon: i32, version: u32, cx: i32, cy: i32, flags: u32) -> Handle;
	fn DestroyIcon(icon: Handle) -> i32;
}

#[link(name = "shell32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn Shell_NotifyIconA(message: u32, data: *const NotifyIcon) -> i32;
}

#[link(name = "gdi32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn GetStockObject(index: i32) -> Handle;
}

#[link(name = "winmm", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn PlaySoundA(sound: *const u8, module: Handle, flags: u32) -> i32;
}

/// The four icons' DIB images (the `.ico` files without their 22-byte directory), in the order of `Look`.
static ICONS: [&[u8]; 4] = [
	ico(include_bytes!("../icons/connected.ico")),
	ico(include_bytes!("../icons/waiting.ico")),
	ico(include_bytes!("../icons/mic.ico")),
	ico(include_bytes!("../icons/error.ico")),
];

const fn ico(file: &'static [u8]) -> &'static [u8] {
	file.split_at(22).1
}

/// What the tray icon shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
	Connected = 0,
	Waiting = 1,
	Mic = 2,
	Error = 3,
}

/// What the broker and the page have said, and what this knows of the link.
struct Link {
	helper: Handle,
	subscribed: bool,
	up: bool,
	caps: [u8; 256],
	caps_len: usize,
	error_at: u32,
	// `audio host`: the page's output (0 unknown, then on, off, suspended, muted) and microphone (0 unknown, then off, on, denied, unavailable).
	output: usize,
	mic: usize,
	// `audio stats`.
	have_stats: bool,
	frames: u32,
	underruns: u32,
	rate: u32,
	moved_at: u32,
	heard_at: u32,
}

impl Link {
	const fn new() -> Link {
		Link {
			helper: null_mut(),
			subscribed: false,
			up: false,
			caps: [0; 256],
			caps_len: 0,
			error_at: 0,
			output: 0,
			mic: 0,
			have_stats: false,
			frames: 0,
			underruns: 0,
			rate: 0,
			moved_at: 0,
			heard_at: 0,
		}
	}

	/// Forgets what the page and the guest said (the link went down or the helper went away); the helper window stays.
	fn forget_facts(&mut self) {
		let helper = self.helper;
		let subscribed = self.subscribed;
		*self = Link::new();
		self.helper = helper;
		self.subscribed = subscribed;
	}
}

static mut LINK: Link = Link::new();
/// When the broker last sent anything, and when this last subscribed. The helper drops a window that is too slow to take a notice (a test sound
/// can hold this one up), and says nothing; so a subscription that has heard nothing for a while is made again, at most every five seconds.
static mut LAST_NOTICE: u32 = 0;
static mut LAST_SUBSCRIBE: u32 = 0;
const SILENT_MS: u32 = 3_000;
const RESUBSCRIBE_MS: u32 = 5_000;
static mut OWN: Handle = null_mut();
static mut INSTANCE: Handle = null_mut();
static mut TASKBAR: u32 = 0;
static mut ICON_HANDLES: [Handle; 4] = [null_mut(); 4];
static mut ADDED: bool = false;
static mut SHOWN_LOOK: i32 = -1;
static mut SHOWN_TIP: [u8; 64] = [0; 64];
static mut TICKS: u32 = 0;
// The Sound card window: its handle, its value rows, the Play button and what each row shows now.
static mut SOUND: Handle = null_mut();
static mut ROWS: [Handle; 7] = [null_mut(); 7];
static mut PLAY_BUTTON: Handle = null_mut();
static mut SHOWN_ROWS: [[u8; 96]; 7] = [[0; 96]; 7];
/// The test tone as a WAVE file in memory: a 44-byte header and a second of 16-bit stereo at 22,050 Hz (the card's driver opens only stereo).
const TONE_DATA: usize = 22_050 * 4;
static mut TONE: [u8; 44 + TONE_DATA] = [0; 44 + TONE_DATA];
static mut TONE_MADE: bool = false;

/// A line of text built in a fixed buffer, with its zero kept at the end.
struct Line {
	buf: [u8; 256],
	len: usize,
}

impl Line {
	const fn new() -> Line {
		Line { buf: [0; 256], len: 0 }
	}

	fn s(&mut self, text: &[u8]) -> &mut Line {
		for &b in text {
			if b == 0 {
				break;
			}
			if let Some(slot) = self.buf.get_mut(self.len) {
				if self.len + 1 < 256 {
					*slot = b;
					self.len += 1;
				}
			}
		}
		self
	}

	fn n(&mut self, value: u32) -> &mut Line {
		let mut digits = [0u8; 10];
		let mut at = digits.len();
		let mut rest = value;
		loop {
			at -= 1;
			if let Some(slot) = digits.get_mut(at) {
				*slot = b'0' + (rest % 10) as u8;
			}
			rest /= 10;
			if rest == 0 || at == 0 {
				break;
			}
		}
		let shown = digits.get(at..).unwrap_or(&[]);
		self.s(shown)
	}

	fn bytes(&self) -> &[u8] {
		self.buf.get(..self.len).unwrap_or(&[])
	}

	/// The text with its zero, for a Win32 call.
	fn ptr(&mut self) -> *const u8 {
		if let Some(slot) = self.buf.get_mut(self.len) {
			*slot = 0;
		}
		self.buf.as_ptr()
	}
}

/// The friendly name of a channel token, when it is one the tool tip names (a version or a feature token has a `.` or a `-`).
fn friendly(token: &[u8]) -> Option<&'static [u8]> {
	text::NAMES.iter().find(|(name, _)| *name == token).map(|(_, shown)| *shown)
}

/// The page's channel names, as a comma list.
fn channels(into: &mut Line, limit: usize) {
	// SAFETY: one thread.
	let caps = unsafe { LINK.caps.get(..LINK.caps_len).unwrap_or(&[]) };
	let mut first = true;
	for token in caps.split(|&b| b == b',') {
		let Some(shown) = friendly(token) else { continue };
		let room = into.len + if first { 0 } else { 2 } + shown.len();
		if room > limit {
			into.s(text::ELLIPSIS);
			return;
		}
		if !first {
			into.s(b", ");
		}
		into.s(shown);
		first = false;
	}
	if first {
		into.s(text::NONE);
	}
}

/// The state the icon shows and its tool tip.
fn look() -> (Look, Line) {
	let mut tip = Line::new();
	// SAFETY: one thread.
	let link = unsafe { &LINK };
	let now = unsafe { GetTickCount() };
	if link.helper.is_null() {
		tip.s(text::TIP_WAITING);
		return (Look::Waiting, tip);
	}
	if !link.up {
		tip.s(text::TIP_NO_PAGE);
		return (Look::Waiting, tip);
	}
	if link.error_at != 0 && now.wrapping_sub(link.error_at) < ERROR_MS {
		tip.s(text::TIP_ERROR);
		return (Look::Error, tip);
	}
	let mic = link.mic == 2;
	tip.s(if mic { text::TIP_MIC } else { text::TIP_CONNECTED });
	channels(&mut tip, TIP_MAX - 3);
	(if mic { Look::Mic } else { Look::Connected }, tip)
}

unsafe fn notify(message: u32, look: Look, tip: &[u8]) -> bool {
	let mut data = NotifyIcon {
		size: core::mem::size_of::<NotifyIcon>() as u32,
		hwnd: OWN,
		id: 1,
		// NIF_MESSAGE, NIF_ICON and NIF_TIP.
		flags: 7,
		callback: APP_TRAY,
		icon: ICON_HANDLES.get(look as usize).copied().unwrap_or(null_mut()),
		tip: [0; 64],
	};
	for (slot, &b) in data.tip.iter_mut().zip(tip.iter().take(TIP_MAX)) {
		*slot = b;
	}
	Shell_NotifyIconA(message, &data) != 0
}

/// Shows the icon and tip for the link as it is now: adds the icon (the shell may not be up yet, so this is tried again until it is) or changes it.
unsafe fn refresh_icon() {
	let (state, mut tip) = look();
	let same = SHOWN_LOOK == state as i32 && SHOWN_TIP.get(..tip.len) == Some(tip.bytes()) && SHOWN_TIP.get(tip.len) == Some(&0);
	if ADDED && same {
		return;
	}
	if !ADDED {
		ADDED = notify(0, state, tip.bytes());
	} else {
		notify(1, state, tip.bytes());
	}
	SHOWN_LOOK = state as i32;
	SHOWN_TIP = [0; 64];
	for (slot, &b) in SHOWN_TIP.iter_mut().zip(tip.bytes().iter().take(TIP_MAX)) {
		*slot = b;
	}
	// The hidden window's own text is the tip, so a test can read it.
	SetWindowTextA(OWN, tip.ptr());
}

// ---- the broker ----

/// Sends a body to the helper's window; whether it took it.
unsafe fn request(body: &[u8]) -> bool {
	if LINK.helper.is_null() {
		return false;
	}
	let data = CopyData {
		data: REQUEST,
		len: body.len() as u32,
		bytes: body.as_ptr(),
	};
	let mut result = 0usize;
	// A helper that is stuck must not stick this: abort after half a second.
	SendMessageTimeoutA(
		LINK.helper,
		WM_COPYDATA,
		OWN as usize,
		&data as *const CopyData as isize,
		2,
		500,
		&mut result,
	) != 0 && result != 0
}

unsafe fn subscribe() {
	LAST_SUBSCRIBE = GetTickCount();
	let mut out = [0u8; 96];
	let mut writer = BodyWriter::new(&mut out, text::SUBSCRIBE);
	if let Ok(w) = writer.as_mut() {
		let _ = w.put(text::CHANNELS, text::CHANNEL_LIST);
	}
	if let Some(len) = writer.ok().and_then(|w| w.finish(&[]).ok()) {
		request(out.get(..len).unwrap_or(&[]));
	}
}

/// Says to the page, through the helper, that the Sound card window is open or closed (`audio watch`, HL-30); the page answers with its `audio host`.
unsafe fn watch(open: bool) {
	let mut inner = [0u8; 64];
	let mut writer = BodyWriter::new(&mut inner, text::WATCH);
	if let Ok(w) = writer.as_mut() {
		let _ = w.put(text::STATE, if open { text::OPEN } else { text::CLOSED });
	}
	let Some(inner_len) = writer.ok().and_then(|w| w.finish(&[]).ok()) else {
		return;
	};
	let mut out = [0u8; 128];
	let mut writer = BodyWriter::new(&mut out, text::SEND);
	if let Ok(w) = writer.as_mut() {
		let _ = w.put(b"channel", b"audio");
	}
	if let Some(len) = writer.ok().and_then(|w| w.finish(inner.get(..inner_len).unwrap_or(&[])).ok()) {
		request(out.get(..len).unwrap_or(&[]));
	}
}

unsafe fn unsubscribe() {
	let mut out = [0u8; 32];
	if let Some(len) = BodyWriter::new(&mut out, text::UNSUBSCRIBE)
		.ok()
		.and_then(|w| w.finish(&[]).ok())
	{
		request(out.get(..len).unwrap_or(&[]));
	}
}

/// Looks for the helper (every second): a new window means a fresh subscription, a missing one means the link is gone.
unsafe fn poll_helper() {
	let found = FindWindowA(text::HELPER_CLASS.as_ptr(), null());
	if found != LINK.helper {
		LINK = Link::new();
		LINK.helper = found;
		if !found.is_null() {
			subscribe();
		}
		return;
	}
	if found.is_null() {
		return;
	}
	let now = GetTickCount();
	if (!LINK.subscribed || now.wrapping_sub(LAST_NOTICE) > SILENT_MS) && now.wrapping_sub(LAST_SUBSCRIBE) > RESUBSCRIBE_MS {
		subscribe();
	}
}

fn copy_into(into: &mut [u8], from: &[u8]) -> usize {
	let n = from.len().min(into.len());
	if let (Some(to), Some(source)) = (into.get_mut(..n), from.get(..n)) {
		to.copy_from_slice(source);
	}
	n
}

/// What the broker sends: an answer, a link notice, or a copy of a message that crossed the link.
unsafe fn on_notice(bytes: &[u8]) {
	let Ok(body) = Body::parse(bytes) else { return };
	LAST_NOTICE = GetTickCount();
	match body.op() {
		b"subscribed" => LINK.subscribed = true,
		b"link" => {
			if body.get(b"state") == Some(b"up") {
				let was_up = LINK.up;
				LINK.up = true;
				LINK.caps_len = copy_into(&mut LINK.caps, body.get(b"caps").unwrap_or(&[]));
				// Ask the page for its state (its `audio host`), and tell it whether the window is open: when the link comes up, not at each notice.
				if !was_up {
					watch(!SOUND.is_null());
				}
			} else {
				LINK.forget_facts();
			}
		}
		b"msg" => {
			let inner = body.data();
			let Ok(message) = Body::parse(inner) else { return };
			let from_page = body.get(b"dir") == Some(b"in");
			match body.get(b"channel") {
				Some(b"ctl") => {
					if from_page && message.op() == b"error" {
						LINK.error_at = GetTickCount() | 1;
					}
				}
				Some(b"audio") => on_audio(&message),
				_ => {}
			}
		}
		_ => {}
	}
}

unsafe fn on_audio(message: &Body<'_>) {
	let now = GetTickCount();
	match message.op() {
		b"host" => {
			LINK.output = match message.get(b"output") {
				Some(b"on") => 1,
				Some(b"off") => 2,
				Some(b"suspended") => 3,
				Some(b"muted") => 4,
				_ => 0,
			};
			LINK.mic = match message.get(b"mic") {
				Some(b"off") => 1,
				Some(b"on") => 2,
				Some(b"denied") => 3,
				Some(b"unavailable") => 4,
				_ => 0,
			};
		}
		b"stats" => {
			let frames = message.get_u32(b"frames").unwrap_or(0);
			if !LINK.have_stats || frames != LINK.frames {
				LINK.moved_at = now;
			}
			LINK.have_stats = true;
			LINK.frames = frames;
			LINK.underruns = message.get_u32(b"underruns").unwrap_or(0);
			LINK.rate = message.get_u32(b"rate").unwrap_or(0);
			LINK.heard_at = now;
		}
		_ => {}
	}
}

// ---- the Sound card window ----

// ---- the guest's own card and mixer, read through WINMM ----

const HMIXER: u32 = 0x8000_0000;
const GETLINEINFO_COMPONENTTYPE: u32 = 3;
const GETLINEINFO_SOURCE: u32 = 1;
const GETLINECONTROLS_ONEBYTYPE: u32 = 2;
const DST_SPEAKERS: u32 = 4;
const SRC_WAVEOUT: u32 = 0x1008;
const CT_VOLUME: u32 = 0x5003_0001;
const CT_MUTE: u32 = 0x2001_0002;
const CONTROLF_UNIFORM: u32 = 1;

#[repr(C)]
struct MixerLine {
	size: u32,
	dest: u32,
	source: u32,
	id: u32,
	flags: u32,
	user: u32,
	component: u32,
	channels: u32,
	conns: u32,
	controls: u32,
	short: [u8; 16],
	name: [u8; 64],
	target: [u32; 2],
	target_ids: [u16; 2],
	target_version: u32,
	target_name: [u8; 32],
}

#[repr(C)]
struct MixerControl {
	size: u32,
	id: u32,
	kind: u32,
	flags: u32,
	multi: u32,
	short: [u8; 16],
	name: [u8; 64],
	min: u32,
	max: u32,
	rest: [u32; 10],
}

#[repr(C)]
struct MixerLineControls {
	size: u32,
	line_id: u32,
	kind: u32,
	count: u32,
	each: u32,
	controls: *mut MixerControl,
}

#[repr(C)]
struct MixerControlDetails {
	size: u32,
	id: u32,
	channels: u32,
	items: u32,
	each: u32,
	details: *mut u32,
}

#[repr(C)]
struct WaveOutCaps {
	ids: [u16; 2],
	version: u32,
	name: [u8; 32],
	rest: [u32; 3],
}

#[link(name = "winmm", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn waveOutGetNumDevs() -> u32;
	fn waveOutGetDevCapsA(id: u32, caps: *mut WaveOutCaps, size: u32) -> u32;
	fn mixerOpen(mixer: *mut u32, id: u32, callback: u32, instance: u32, flags: u32) -> u32;
	fn mixerGetLineInfoA(mixer: u32, line: *mut MixerLine, flags: u32) -> u32;
	fn mixerGetLineControlsA(mixer: u32, controls: *mut MixerLineControls, flags: u32) -> u32;
	fn mixerGetControlDetailsA(mixer: u32, details: *mut MixerControlDetails, flags: u32) -> u32;
}

/// The guest's mixer, opened once; 0 when there is none.
static mut MIXER: u32 = 0;
static mut MIXER_TRIED: bool = false;

/// The card's name and driver version, from the first wave output (what the helper's `audio devices` says too): "AC'97 Sound Card, driver 0.1".
unsafe fn guest_card() -> Line {
	let mut line = Line::new();
	let mut caps: WaveOutCaps = core::mem::zeroed();
	if waveOutGetNumDevs() == 0 || waveOutGetDevCapsA(0, &mut caps, core::mem::size_of::<WaveOutCaps>() as u32) != 0 {
		line.s(text::NO_CARD);
		return line;
	}
	line.s(&caps.name);
	line.s(text::DRIVER)
		.n((caps.version >> 8) & 0xFF)
		.s(b".")
		.n(caps.version & 0xFF);
	line
}

/// A line of the speakers' mixer destination (`source` None) or its last wave-output source.
unsafe fn mixer_line(source: Option<u32>) -> Option<MixerLine> {
	let mut line: MixerLine = core::mem::zeroed();
	line.size = core::mem::size_of::<MixerLine>() as u32;
	line.component = DST_SPEAKERS;
	if mixerGetLineInfoA(MIXER, &mut line, HMIXER | GETLINEINFO_COMPONENTTYPE) != 0 {
		return None;
	}
	let Some(_) = source else { return Some(line) };
	let mut found = None;
	for n in 0..line.conns {
		let mut candidate: MixerLine = core::mem::zeroed();
		candidate.size = core::mem::size_of::<MixerLine>() as u32;
		candidate.dest = line.dest;
		candidate.source = n;
		if mixerGetLineInfoA(MIXER, &mut candidate, HMIXER | GETLINEINFO_SOURCE) == 0 && candidate.component == SRC_WAVEOUT {
			found = Some(candidate);
		}
	}
	found
}

/// A control of one kind on a line: a volume as its percent of the control's range, a mute as 0 or 1.
unsafe fn mixer_control(line: &MixerLine, kind: u32) -> Option<u32> {
	let mut control: MixerControl = core::mem::zeroed();
	control.size = core::mem::size_of::<MixerControl>() as u32;
	let mut request = MixerLineControls {
		size: core::mem::size_of::<MixerLineControls>() as u32,
		line_id: line.id,
		kind,
		count: 1,
		each: core::mem::size_of::<MixerControl>() as u32,
		controls: &mut control,
	};
	if mixerGetLineControlsA(MIXER, &mut request, HMIXER | GETLINECONTROLS_ONEBYTYPE) != 0 {
		return None;
	}
	let mut values = [0u32; 8];
	let mut details = MixerControlDetails {
		size: core::mem::size_of::<MixerControlDetails>() as u32,
		id: control.id,
		channels: if control.flags & CONTROLF_UNIFORM != 0 {
			1
		} else {
			line.channels.clamp(1, 8)
		},
		items: 0,
		each: 4,
		details: values.as_mut_ptr(),
	};
	if mixerGetControlDetailsA(MIXER, &mut details, HMIXER) != 0 {
		return None;
	}
	let value = values[0];
	if kind == CT_MUTE {
		return Some(u32::from(value != 0));
	}
	let range = control.max.saturating_sub(control.min).max(1);
	Some(
		value
			.clamp(control.min, control.min.saturating_add(range))
			.saturating_sub(control.min)
			* 100 / range,
	)
}

/// "Master 100%, wave 74%", each with " (muted)" when it is, or the sentence that the driver has no volume control.
unsafe fn guest_volume() -> Line {
	let mut line = Line::new();
	if !MIXER_TRIED {
		MIXER_TRIED = true;
		let mut handle = 0u32;
		if mixerOpen(&mut handle, 0, 0, 0, 0) == 0 {
			MIXER = handle;
		}
	}
	let master = if MIXER != 0 { mixer_line(None) } else { None };
	let Some(master) = master else {
		line.s(text::NO_MIXER);
		return line;
	};
	let wave = mixer_line(Some(0));
	for (label, from) in [(text::MASTER, Some(master)), (text::WAVE, wave)] {
		line.s(label);
		match from {
			Some(from) => {
				line.n(mixer_control(&from, CT_VOLUME).unwrap_or(0)).s(text::PERCENT);
				if mixer_control(&from, CT_MUTE) == Some(1) {
					line.s(text::MUTED);
				}
			}
			None => {
				line.s(text::UNKNOWN);
			}
		}
	}
	line
}

/// What each of the seven rows says now. The card and the mixer are the guest's own and need no helper; the rest is the page's, told through it.
unsafe fn row_text(row: usize) -> Line {
	let link = &LINK;
	let mut line = Line::new();
	if row == 0 {
		return guest_card();
	}
	if row == 6 {
		return guest_volume();
	}
	if link.helper.is_null() {
		line.s(text::NO_HELPER);
		return line;
	}
	let now = GetTickCount();
	match row {
		1 => {
			if !link.have_stats || now.wrapping_sub(link.heard_at) > 3_000 {
				line.s(text::NO_PAGE);
			} else {
				line.s(if now.wrapping_sub(link.moved_at) < PLAYING_MS {
					text::PLAYING
				} else {
					text::QUIET
				});
				line.n(link.rate);
				line.s(text::HZ);
			}
		}
		2 | 3 => {
			if !link.have_stats || now.wrapping_sub(link.heard_at) > 3_000 {
				line.s(text::NO_PAGE);
			} else {
				line.n(if row == 2 { link.frames } else { link.underruns });
			}
		}
		4 => {
			line.s(text::OUTPUT.get(link.output).copied().unwrap_or(text::UNKNOWN));
		}
		_ => {
			line.s(text::MIC.get(link.mic).copied().unwrap_or(text::UNKNOWN));
		}
	}
	line
}

unsafe fn refresh_rows() {
	if SOUND.is_null() {
		return;
	}
	for row in 0..ROWS.len() {
		let mut line = row_text(row);
		let shown = &mut SHOWN_ROWS[row];
		let same = shown.get(..line.len) == Some(line.bytes()) && shown.get(line.len) == Some(&0);
		if same {
			continue;
		}
		*shown = [0; 96];
		copy_into(shown, line.bytes().get(..95).unwrap_or(line.bytes()));
		SetWindowTextA(ROWS[row], line.ptr());
	}
}

#[allow(clippy::too_many_arguments)]
unsafe fn control(
	class: &[u8],
	label: *const u8,
	style: u32,
	x: i32,
	y: i32,
	w: i32,
	h: i32,
	id: usize,
	parent: Handle,
	font: Handle,
) -> Handle {
	let child = CreateWindowExA(
		0,
		class.as_ptr(),
		label,
		0x5000_0000 | style,
		x,
		y,
		w,
		h,
		parent,
		id as Handle,
		INSTANCE,
		null(),
	);
	SendMessageA(child, WM_SETFONT, font as usize, 1);
	child
}

unsafe fn open_sound() {
	if !SOUND.is_null() {
		SetForegroundWindow(SOUND);
		return;
	}
	let (style, ex) = (0x1000_0000 | 0x00C8_0000u32, 1u32);
	let mut frame = Rect {
		left: 0,
		top: 0,
		right: 372,
		bottom: 214,
	};
	AdjustWindowRectEx(&mut frame, style, 0, ex);
	let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
	let x = (GetSystemMetrics(0) - w).max(0) / 2;
	let y = (GetSystemMetrics(1) - h).max(0) / 2;
	SOUND = CreateWindowExA(
		ex,
		text::SOUND_CLASS.as_ptr(),
		text::SOUND_TITLE.as_ptr(),
		style,
		x,
		y,
		w,
		h,
		null_mut(),
		null_mut(),
		INSTANCE,
		null(),
	);
	if SOUND.is_null() {
		return;
	}
	// DEFAULT_GUI_FONT.
	let font = GetStockObject(17);
	for (row, label) in text::LABELS.iter().enumerate() {
		let top = 12 + row as i32 * 22;
		control(text::STATIC, label.as_ptr(), 0, 12, top, 104, 18, 0, SOUND, font);
		ROWS[row] = control(text::STATIC, b"\0".as_ptr(), 0, 120, top, 244, 18, 0, SOUND, font);
		SHOWN_ROWS[row] = [0; 96];
	}
	// The Play button is the default: it has the focus, and Enter presses it. 0x10000 is WS_TABSTOP, 1 is BS_DEFPUSHBUTTON.
	PLAY_BUTTON = control(
		text::BUTTON,
		text::PLAY.as_ptr(),
		0x10001,
		12,
		176,
		140,
		26,
		ID_PLAY,
		SOUND,
		font,
	);
	control(
		text::BUTTON,
		text::CLOSE.as_ptr(),
		0x10000,
		284,
		176,
		76,
		26,
		ID_CLOSE,
		SOUND,
		font,
	);
	refresh_rows();
	SetFocus(PLAY_BUTTON);
	SetForegroundWindow(SOUND);
	watch(true);
}

unsafe fn close_sound() {
	if !SOUND.is_null() {
		DestroyWindow(SOUND);
	}
}

/// A second of 1 kHz at 22,050 Hz, 16-bit stereo, as a WAVE file in `TONE`: a parabola per half cycle from a phase that advances by the exact
/// step, so the pitch is 1,000 Hz and not a rounded period.
unsafe fn make_tone() {
	let (head, body) = TONE.split_at_mut(44);
	head.copy_from_slice(&WAVE_HEADER);
	// 2^32 * 1000 / 22050, in a u64 constant.
	const STEP: u32 = ((1u64 << 32) * 1000 / 22_050) as u32;
	let mut phase = 0u32;
	for frame in body.as_chunks_mut::<4>().0 {
		let t = (phase << 1) >> 16;
		// 4t(1-t) in 0..16384 is a parabola with a peak of half the full scale; the second half cycle is its mirror.
		let level = ((t * (65_536 - t)) >> 16) as i32;
		let [lo, hi] = (if phase >> 31 == 0 { level } else { -level } as i16).to_le_bytes();
		*frame = [lo, hi, lo, hi];
		phase = phase.wrapping_add(STEP);
	}
	TONE_MADE = true;
}

/// The WAVE header of the tone: PCM, 2 channels, 22,050 Hz, 16 bits.
const WAVE_HEADER: [u8; 44] = {
	let fields: [(usize, [u8; 4]); 11] = [
		(0, *b"RIFF"),
		(4, (36 + TONE_DATA as u32).to_le_bytes()),
		(8, *b"WAVE"),
		(12, *b"fmt "),
		(16, 16u32.to_le_bytes()),
		(20, [1, 0, 2, 0]),
		(24, 22_050u32.to_le_bytes()),
		(28, 88_200u32.to_le_bytes()),
		(32, [4, 0, 16, 0]),
		(36, *b"data"),
		(40, (TONE_DATA as u32).to_le_bytes()),
	];
	let mut header = [0u8; 44];
	let mut field = 0;
	while field < fields.len() {
		let mut n = 0;
		while n < 4 {
			header[fields[field].0 + n] = fields[field].1[n];
			n += 1;
		}
		field += 1;
	}
	header
};

unsafe fn play_test_sound() {
	if !TONE_MADE {
		make_tone();
	}
	// SND_ASYNC | SND_NODEFAULT | SND_MEMORY: the tone is static, so the call may return before it has finished.
	PlaySoundA(TONE.as_ptr(), null_mut(), 0x1 | 0x2 | 0x4);
}

unsafe extern "system" fn sound_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
	match msg {
		WM_COMMAND => {
			match wparam & 0xFFFF {
				ID_PLAY => play_test_sound(),
				ID_CLOSE => close_sound(),
				_ => {}
			}
			0
		}
		// The dialog manager asks which button is the default: the Play button.
		DM_GETDEFID => (DC_HASDEFID << 16) | ID_PLAY as isize,
		WM_SETFOCUS => {
			SetFocus(PLAY_BUTTON);
			0
		}
		WM_CLOSE => {
			DestroyWindow(hwnd);
			0
		}
		WM_DESTROY => {
			SOUND = null_mut();
			PLAY_BUTTON = null_mut();
			watch(false);
			0
		}
		_ => DefWindowProcA(hwnd, msg, wparam, lparam),
	}
}

// ---- the status and About boxes, the menu, the tray ----

unsafe fn show_status() {
	let link = &LINK;
	let mut line = Line::new();
	line.s(text::STATUS_HELPER).s(if link.helper.is_null() {
		text::NOT_RUNNING
	} else {
		text::RUNNING
	});
	line.s(text::STATUS_PAGE)
		.s(if link.up { text::CONNECTED } else { text::NOT_CONNECTED });
	line.s(text::STATUS_CHANNELS);
	channels(&mut line, 200);
	// MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND.
	MessageBoxA(null_mut(), line.ptr(), text::STATUS_TITLE.as_ptr(), 0x10040);
}

unsafe fn show_menu(hwnd: Handle) {
	let menu = CreatePopupMenu();
	AppendMenuA(menu, 0, ID_STATUS, text::MENU_STATUS.as_ptr());
	AppendMenuA(menu, 0, ID_SOUND, text::MENU_SOUND.as_ptr());
	AppendMenuA(menu, 0, ID_ABOUT, text::MENU_ABOUT.as_ptr());
	// MF_SEPARATOR.
	AppendMenuA(menu, 0x800, 0, null());
	AppendMenuA(menu, 0, ID_EXIT, text::MENU_EXIT.as_ptr());
	let mut at = [0i32; 2];
	GetCursorPos(&mut at);
	// The menu closes when the user clicks away only if this window is in front first.
	SetForegroundWindow(hwnd);
	// TPM_RIGHTBUTTON | TPM_RETURNCMD.
	let chosen = TrackPopupMenu(menu, 0x102, at[0], at[1], 0, hwnd, null());
	PostMessageA(hwnd, 0, 0, 0);
	DestroyMenu(menu);
	match chosen as usize {
		ID_STATUS => show_status(),
		ID_SOUND => open_sound(),
		ID_ABOUT => {
			MessageBoxA(null_mut(), text::ABOUT.as_ptr(), text::ABOUT_TITLE.as_ptr(), 0x10040);
		}
		ID_EXIT => {
			DestroyWindow(hwnd);
		}
		_ => {}
	}
}

unsafe fn tick() {
	TICKS = TICKS.wrapping_add(1);
	if TICKS.is_multiple_of(2) {
		poll_helper();
	}
	if !SOUND.is_null() && TICKS.is_multiple_of(WATCH_EVERY) {
		watch(true);
	}
	refresh_icon();
	refresh_rows();
}

unsafe extern "system" fn main_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
	match msg {
		WM_TIMER => {
			tick();
			0
		}
		WM_COPYDATA => {
			let data = &*(lparam as *const CopyData);
			if data.data == NOTICE && !data.bytes.is_null() && data.len <= 2_048 {
				on_notice(core::slice::from_raw_parts(data.bytes, data.len as usize));
				return 1;
			}
			0
		}
		APP_TRAY => {
			match lparam as u32 {
				WM_RBUTTONUP => show_menu(hwnd),
				WM_LBUTTONDBLCLK => open_sound(),
				_ => {}
			}
			0
		}
		APP_SOUND => {
			open_sound();
			0
		}
		APP_STATUS => {
			show_status();
			0
		}
		WM_DESTROY => {
			PostQuitMessage(0);
			0
		}
		_ if msg == TASKBAR && TASKBAR != 0 => {
			// Explorer started again: the icon went with it.
			ADDED = false;
			refresh_icon();
			0
		}
		_ => DefWindowProcA(hwnd, msg, wparam, lparam),
	}
}

/// Which switch is on the command line (after the program's own name): `/sound`, `/status` or neither.
fn switch(command: &[u8]) -> u32 {
	let mut at = 0;
	if command.first() == Some(&b'"') {
		at = 1;
		while command.get(at).is_some_and(|&c| c != b'"') {
			at += 1;
		}
		at += 1;
	} else {
		while command.get(at).is_some_and(|&c| c != b' ') {
			at += 1;
		}
	}
	let mut rest = command.get(at..).unwrap_or(&[]);
	while let Some((&first, tail)) = rest.split_first() {
		if first == b'/' || first == b'-' {
			let word = tail.get(..2).unwrap_or(&[]);
			if word.eq_ignore_ascii_case(b"so") {
				return APP_SOUND;
			}
			if word.eq_ignore_ascii_case(b"st") {
				return APP_STATUS;
			}
		}
		rest = tail;
	}
	0
}

unsafe fn run(command: &[u8]) {
	let wanted = switch(command);
	// A second copy hands over to the first: the switch it was given, or the Sound card window when it was given none.
	let running = FindWindowA(text::MAIN_CLASS.as_ptr(), null());
	if !running.is_null() {
		PostMessageA(running, if wanted == 0 { APP_SOUND } else { wanted }, 0, 0);
		return;
	}
	INSTANCE = GetModuleHandleA(null());
	let cursor = LoadCursorA(null_mut(), 32_512);
	// COLOR_BTNFACE + 1 is the dialog grey.
	for (class, proc, background) in [
		(
			text::MAIN_CLASS,
			main_proc as unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
			null_mut(),
		),
		(text::SOUND_CLASS, sound_proc, 16 as Handle),
	] {
		let class = WndClassA {
			style: 0,
			wnd_proc: proc,
			cls_extra: 0,
			wnd_extra: 0,
			instance: INSTANCE,
			icon: null_mut(),
			cursor,
			background,
			menu_name: null(),
			class_name: class.as_ptr(),
		};
		RegisterClassA(&class);
	}
	for (slot, bits) in ICON_HANDLES.iter_mut().zip(ICONS.iter()) {
		// Version 0x30000, 16 by 16, the colours the image has.
		*slot = CreateIconFromResourceEx(bits.as_ptr(), bits.len() as u32, 1, 0x30000, 16, 16, 0);
	}
	TASKBAR = RegisterWindowMessageA(text::TASKBAR_CREATED.as_ptr());
	// WS_POPUP, never shown: it owns the icon, the timer and the broker's copies.
	OWN = CreateWindowExA(
		0,
		text::MAIN_CLASS.as_ptr(),
		text::MAIN_CLASS.as_ptr(),
		0x8000_0000,
		0,
		0,
		0,
		0,
		null_mut(),
		null_mut(),
		INSTANCE,
		null(),
	);
	if OWN.is_null() {
		return;
	}
	SetTimer(OWN, 1, TICK_MS, null());
	tick();
	poll_helper();
	if wanted != 0 {
		PostMessageA(OWN, wanted, 0, 0);
	}
	let mut msg: Msg = core::mem::zeroed();
	while GetMessageA(&mut msg, null_mut(), 0, 0) > 0 {
		if !SOUND.is_null() && IsDialogMessageA(SOUND, &msg) != 0 {
			continue;
		}
		TranslateMessage(&msg);
		DispatchMessageA(&msg);
	}
	unsubscribe();
	notify(2, Look::Waiting, &[]);
	for icon in ICON_HANDLES {
		DestroyIcon(icon);
	}
}

#[no_mangle]
pub extern "C" fn start() -> ! {
	// SAFETY: the command line is a zero-ended string that lives as long as the process; one thread runs everything else.
	unsafe {
		let p = GetCommandLineA();
		let mut n = 0;
		while *p.add(n) != 0 {
			n += 1;
		}
		run(core::slice::from_raw_parts(p, n));
		ExitProcess(0)
	}
}

// HLTRAY.EXE: the Host Link Kit's tray icon and Sound card window. A client of HOSTLINK.EXE's local broker (WIN-4): it finds the helper's window,
// subscribes to `audio`, `ctl` and `time`, shows the link in the notification area in four states, and, while its Sound card window is open, asks the
// page for `audio stats` (`audio watch`, HL-30). Its Clock tab can ask the page to send `time set` now (`time ask`, WIN-42), and the tray asks once when
// it starts without having seen one (WIN-43). It changes nothing in the guest except to play the test tone.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `HLTRAY.EXE` starts the tray icon (a second copy hands over to the first); `/sound`, `/clip`, `/time` and `/status` open the status window on
//! its Sound, Clipboard, Clock or Link tab, in the running copy or a new one. The Sound card window is built with `CreateWindowEx`, not from a resource: no resource compiler is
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
	pub const TAB_CLASS: &[u8] = b"SysTabControl32\0";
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
	pub const MENU_CLIP: &[u8] = b"Clipboard\x85\0";
	pub const MENU_SOUND: &[u8] = b"Sound card\x85\0";
	pub const MENU_CLOCK: &[u8] = b"Clock\x85\0";
	pub const MENU_ABOUT: &[u8] = b"About the Host Link Kit\0";
	pub const MENU_EXIT: &[u8] = b"Exit\0";
	// The Sound card window.
	pub const PANEL_TITLE: &[u8] = b"Host Link Status\0";
	pub const PLAY: &[u8] = b"&Play a test sound\0";
	pub const SEND_BUTTON: &[u8] = b"&Send the clipboard to the page\0";
	pub const SET_NOW: &[u8] = b"Set from the &page now\0";
	pub const CLOSE: &[u8] = b"&Close\0";
	pub const TABS: [&[u8]; 5] = [b"Link\0", b"Clipboard\0", b"Sound\0", b"Clock\0", b"System\0"];
	/// The labels of each tab's rows.
	pub const LABELS: [&[&[u8]]; 5] = [
		&[b"Helper:\0", b"Page:\0", b"Channels:\0", b"Extras:\0"],
		&[
			b"Sharing:\0",
			b"Copied in the PC:\0",
			b"Copied in the page:\0",
			b"Problems:\0",
			b"Last send:\0",
		],
		&[
			b"Sound card:\0",
			b"Playing:\0",
			b"Frames played:\0",
			b"Underruns:\0",
			b"Page output:\0",
			b"Microphone:\0",
			b"PC volume:\0",
		],
		&[
			b"Last set:\0",
			b"Page's time:\0",
			b"This PC's time:\0",
			b"Time zone:\0",
			b"Page's zone:\0",
			b"Next repeat:\0",
			b"Last request:\0",
		],
		&[b"System:\0", b"Memory:\0", b"Running for:\0", b"Power:\0", b"Log:\0"],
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
	// The clipboard tab.
	pub const CLIP_ON: &[u8] = b"On: copies go both ways";
	pub const CLIP_OFF: &[u8] = b"Off: the page is not sharing its clipboard";
	pub const CLIP_PAUSED: &[u8] = b"Paused by the page";
	pub const CLIP_IDLE: &[u8] = b"Waiting for the page";
	pub const NOTHING_YET: &[u8] = b"Nothing yet";
	pub const SENT_TO_PAGE: &[u8] = b" sent to the page, the last ";
	pub const RECEIVED: &[u8] = b" received, the last ";
	pub const AGO: &[u8] = b" ago";
	pub const JUST_NOW: &[u8] = b"just now";
	pub const SECONDS: &[u8] = b" s";
	pub const MINUTES: &[u8] = b" min";
	pub const HOURS: &[u8] = b" h";
	pub const BYTES_OF_TEXT: &[u8] = b" (text: ";
	pub const BYTES: &[u8] = b" bytes)";
	pub const NO_PROBLEMS: &[u8] = b"None";
	pub const REFUSED: &[u8] = b" refused, ";
	pub const ERRORS: &[u8] = b" errors reported by the page";
	pub const SEND_WAITING: &[u8] = b"Sending\x85";
	pub const SEND_DONE: &[u8] = b"The clipboard was offered to the page";
	pub const SEND_EMPTY: &[u8] = b"Nothing to send: the clipboard is empty or holds no text";
	pub const SEND_REFUSED: &[u8] = b"The page is not sharing its clipboard";
	pub const NO_SEND: &[u8] = b"Not used yet";
	// The clock tab.
	pub const CLOCK_NOT_SET: &[u8] = b"Not set yet";
	pub const CLOCK_SET: &[u8] = b"Set from the page ";
	pub const UTC: &[u8] = b"UTC";
	pub const DAYLIGHT: &[u8] = b", daylight saving";
	pub const ZONE_NOT_SENT: &[u8] = b"Not sent";
	pub const NEXT_IN: &[u8] = b"In about ";
	pub const NEXT_SOON: &[u8] = b"In under a minute";
	pub const NEXT_DUE: &[u8] = b"Due now";
	pub const ASK_WAITING: &[u8] = b"Asked the page\x85";
	pub const ASK_DONE: &[u8] = b"The page answered";
	pub const ASK_TIMEOUT: &[u8] = b"The page did not answer";
	pub const ASK_OFFLINE: &[u8] = b"The page is not connected";
	// The link and system tabs.
	pub const ANY_PAGE: &[u8] = b"Connected to the page";
	pub const SYSTEM_OS: &[u8] = b"Windows version ";
	pub const MEMORY_FREE: &[u8] = b" MB free of ";
	pub const MEMORY_MB: &[u8] = b" MB";
	pub const POWER_YES: &[u8] = b"The page can shut this PC down";
	pub const POWER_NO: &[u8] = b"The page cannot shut this PC down";
	pub const LOG_YES: &[u8] = b"The page can read this PC's log";
	pub const LOG_NO: &[u8] = b"Not shared with the page";
	pub const NO_EXTRAS: &[u8] = b"None";
	// The status box and the About box.
	pub const RUNNING: &[u8] = b"running";
	pub const NOT_RUNNING: &[u8] = b"not running";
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
	pub const CHANNEL_LIST: &[u8] = b"audio,ctl,time";
	pub const SEND: &[u8] = b"send";
	pub const WATCH: &[u8] = b"watch";
	pub const ASK: &[u8] = b"ask";
	pub const TIME: &[u8] = b"time";
	pub const STATUS_OP: &[u8] = b"status";
	pub const CLIPSEND: &[u8] = b"clipsend";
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
const APP_CLIP: u32 = 0x8004;
const APP_CLOCK: u32 = 0x8005;
const WM_NOTIFY: u32 = 0x4E;
const TCM_INSERTITEM: u32 = 0x1307;
const TCM_GETCURSEL: u32 = 0x130B;
const TCM_SETCURSEL: u32 = 0x130C;
/// `TCN_SELCHANGE`, -551.
const TCN_SELCHANGE: u32 = 0xFFFF_FDD9;
/// The status window's client size at 96 DPI.
const PANEL_W: i32 = 440;
const PANEL_H: i32 = 310;
/// A standard push button at 96 DPI: 75 by 23 pixels, 8 pixels from the window's edge, with 8 between it and the tabs. A button with a longer
/// label grows to the label and 20 pixels (10 each side) of room.
const BUTTON_W: i32 = 75;
const BUTTON_H: i32 = 23;
const MARGIN: i32 = 8;
const BUTTON_PAD: i32 = 20;

const ID_PLAY: usize = 1;
const ID_CLOSE: usize = 2;
const ID_STATUS: usize = 101;
const ID_SOUND: usize = 102;
const ID_CLIP: usize = 105;
const ID_CLOCK: usize = 106;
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
/// The page's `audio stats` are "waiting" when none has come for this long (a slow link or a busy page can hold them up for a few seconds).
const STATS_STALE_MS: u32 = 6_000;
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
struct MemoryStatus {
	length: u32,
	load: u32,
	total_phys: u32,
	avail_phys: u32,
	total_page: u32,
	avail_page: u32,
	total_virt: u32,
	avail_virt: u32,
}

/// `SYSTEMTIME`.
#[repr(C)]
struct SystemTime {
	year: u16,
	month: u16,
	day_of_week: u16,
	day: u16,
	hour: u16,
	minute: u16,
	second: u16,
	millis: u16,
}

/// `TIME_ZONE_INFORMATION`.
#[repr(C)]
struct ZoneInfo {
	bias: i32,
	standard_name: [u16; 32],
	standard_date: [u16; 8],
	standard_bias: i32,
	daylight_name: [u16; 32],
	daylight_date: [u16; 8],
	daylight_bias: i32,
}

#[repr(C)]
struct TabItem {
	mask: u32,
	state: u32,
	state_mask: u32,
	text: *const u8,
	text_max: i32,
	image: i32,
	param: isize,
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
	fn GetVersion() -> u32;
	fn GetLocalTime(time: *mut SystemTime);
	fn GetTimeZoneInformation(zone: *mut ZoneInfo) -> u32;
	fn GlobalMemoryStatus(status: *mut MemoryStatus);
}

#[link(name = "comctl32", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn InitCommonControls();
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
	fn EnableWindow(hwnd: Handle, enable: i32) -> i32;
	fn SetForegroundWindow(hwnd: Handle) -> i32;
	fn GetSystemMetrics(index: i32) -> i32;
	fn GetDC(hwnd: Handle) -> Handle;
	fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
	fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex: u32) -> i32;
	fn LoadCursorA(instance: Handle, name: usize) -> Handle;
	fn GetCursorPos(point: *mut [i32; 2]) -> i32;
	fn ShowWindow(hwnd: Handle, show: i32) -> i32;
	fn SetWindowPos(hwnd: Handle, after: Handle, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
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
	fn SelectObject(dc: Handle, object: Handle) -> Handle;
	fn GetTextExtentPoint32A(dc: Handle, text: *const u8, len: i32, size: *mut [i32; 2]) -> i32;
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

/// The application icon: the kit's 16 and 32 pixel frames as 32-bit images, in that order (`icons/app.ico`).
static APP_ICON: &[u8] = include_bytes!("../icons/app.ico");

/// The DIB image of the `index`th picture in an `.ico` file, read from its directory.
const fn ico_frame(file: &'static [u8], index: usize) -> &'static [u8] {
	let entry = 6 + 16 * index;
	let size = u32::from_le_bytes([file[entry + 8], file[entry + 9], file[entry + 10], file[entry + 11]]) as usize;
	let offset = u32::from_le_bytes([file[entry + 12], file[entry + 13], file[entry + 14], file[entry + 15]]) as usize;
	file.split_at(offset).1.split_at(size).0
}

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
	// The newest `audio devices` and `audio mixer` the helper's module said, kept whole (they stay when the page goes: the card does not).
	devices: [u8; 160],
	devices_len: usize,
	mixer: [u8; 160],
	mixer_len: usize,
	// The helper's `status` answer: how the clipboard sharing stands.
	clip: ClipInfo,
	// The page's newest `time set`: its `local` field, its `zone` and when it came (zero in `time_at` means none yet). The guest's own clock does not
	// go when the page does, so these stay when the link drops.
	time_local: [u8; 24],
	time_local_len: usize,
	time_zone: [u8; 40],
	time_zone_len: usize,
	time_at: u32,
}

/// The helper's `status` answer, and when it came. `NEVER` in an `ago` field means that way has not moved yet.
#[derive(Clone, Copy)]
struct ClipInfo {
	have: bool,
	/// 1 on, 2 off, 3 paused, 4 idle.
	state: u8,
	offers: u32,
	sets: u32,
	refusals: u32,
	errors: u32,
	offer_ago: u32,
	offer_text: u32,
	set_ago: u32,
	set_text: u32,
	at: u32,
}

const NEVER: u32 = u32::MAX;

impl ClipInfo {
	const fn new() -> ClipInfo {
		ClipInfo {
			have: false,
			state: 0,
			offers: 0,
			sets: 0,
			refusals: 0,
			errors: 0,
			offer_ago: NEVER,
			offer_text: 0,
			set_ago: NEVER,
			set_text: 0,
			at: 0,
		}
	}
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
			devices: [0; 160],
			devices_len: 0,
			mixer: [0; 160],
			mixer_len: 0,
			clip: ClipInfo::new(),
			time_local: [0; 24],
			time_local_len: 0,
			time_zone: [0; 40],
			time_zone_len: 0,
			time_at: 0,
		}
	}

	/// Forgets what the page and the guest said (the link went down or the helper went away); the helper window stays.
	fn forget_facts(&mut self) {
		let (devices, mixer) = (self.devices, self.mixer);
		let (devices_len, mixer_len) = (self.devices_len, self.mixer_len);
		let (time_local, time_zone) = (self.time_local, self.time_zone);
		let (time_local_len, time_zone_len, time_at) = (self.time_local_len, self.time_zone_len, self.time_at);
		let helper = self.helper;
		let subscribed = self.subscribed;
		*self = Link::new();
		self.helper = helper;
		self.subscribed = subscribed;
		(self.devices, self.mixer) = (devices, mixer);
		(self.devices_len, self.mixer_len) = (devices_len, mixer_len);
		(self.time_local, self.time_zone) = (time_local, time_zone);
		(self.time_local_len, self.time_zone_len, self.time_at) = (time_local_len, time_zone_len, time_at);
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
/// The status window's icons: 16 by 16 for the title bar and 32 by 32 for the taskbar button and Alt+Tab.
static mut APP_SMALL: Handle = null_mut();
static mut APP_BIG: Handle = null_mut();
static mut ADDED: bool = false;
static mut SHOWN_LOOK: i32 = -1;
static mut SHOWN_TIP: [u8; 64] = [0; 64];
static mut TICKS: u32 = 0;
// The status window: its handle, the tab control, the tab showing, every row's label and value, the action button and what each value shows now.
static mut PANEL: Handle = null_mut();
static mut TAB_CONTROL: Handle = null_mut();
static mut TAB: usize = 0;
const MAX_ROWS: usize = 7;
const ROWS_IN: [usize; 5] = [4, 5, 7, 7, 5];
static mut ROW_LABELS: [[Handle; MAX_ROWS]; 5] = [[null_mut(); MAX_ROWS]; 5];
static mut ROW_VALUES: [[Handle; MAX_ROWS]; 5] = [[null_mut(); MAX_ROWS]; 5];
static mut ACTION: Handle = null_mut();
static mut SHOWN_ROWS: [[[u8; 96]; MAX_ROWS]; 5] = [[[0; 96]; MAX_ROWS]; 5];
/// The clipboard send: when it was asked for, how many offers the helper had made then, and what came of it (0 none, 1 waiting, 2 done, 3 empty, 4 refused).
static mut SEND_AT: u32 = 0;
static mut SEND_BASE: u32 = 0;
static mut SEND_RESULT: u8 = 0;
/// The request for the page's time: when it was made and what came of it (0 none, 1 waiting, 2 answered, 3 no answer, 4 refused). A `time set` that
/// arrives while it is waiting answers it, from the button or from the tray's own ask at start.
static mut ASK_AT: u32 = 0;
static mut ASK_RESULT: u8 = 0;
/// How long the page has to answer a `time ask`.
const ASK_WAIT_MS: u32 = 5_000;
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
					watch(!PANEL.is_null() && TAB == 2);
					// A tray that starts after the page's last `time set` has not seen it: ask for one now, so the Clock tab does not say "Not set yet"
					// for up to 15 minutes. The helper keeps no copy of the message (SPEC.md, Time).
					if LINK.time_at == 0 {
						ask_time(false);
					}
				}
			} else {
				LINK.forget_facts();
			}
		}
		b"status" => {
			let clip = &mut LINK.clip;
			clip.have = true;
			clip.state = match body.get(b"clip") {
				Some(b"on") => 1,
				Some(b"off") => 2,
				Some(b"paused") => 3,
				_ => 4,
			};
			clip.offers = body.get_u32(b"offers").unwrap_or(0);
			clip.sets = body.get_u32(b"sets").unwrap_or(0);
			clip.refusals = body.get_u32(b"refusals").unwrap_or(0);
			clip.errors = body.get_u32(b"errors").unwrap_or(0);
			clip.offer_ago = body.get_u32(b"offer_ago").unwrap_or(NEVER);
			clip.offer_text = body.get_u32(b"offer_text").unwrap_or(0);
			clip.set_ago = body.get_u32(b"set_ago").unwrap_or(NEVER);
			clip.set_text = body.get_u32(b"set_text").unwrap_or(0);
			clip.at = GetTickCount();
			settle_send();
		}
		b"error" => {
			if SEND_RESULT == 1 && body.get(b"code") == Some(b"refused") {
				SEND_RESULT = 4;
			}
			if ASK_RESULT == 1 && body.get(b"code") == Some(b"refused") {
				ASK_RESULT = 4;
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
				Some(b"time") if from_page => on_time(&message),
				Some(b"audio") if from_page => on_audio(&message),
				Some(b"audio") => on_card(&message, inner),
				_ => {}
			}
		}
		_ => {}
	}
}

/// The page's `time set`: what it sent and when, for the Clock tab (the module that sets the zone is the helper's; this only watches).
unsafe fn on_time(message: &Body<'_>) {
	if message.op() != b"set" {
		return;
	}
	LINK.time_local_len = copy_into(&mut LINK.time_local, message.get(b"local").unwrap_or(&[]));
	LINK.time_zone_len = copy_into(&mut LINK.time_zone, message.get(b"zone").unwrap_or(&[]));
	LINK.time_at = GetTickCount() | 1;
	if ASK_RESULT == 1 {
		ASK_RESULT = 2;
	}
}

/// Asks the page to send `time set` now (`time ask`, through the helper). `shown` is whether the Clock tab says so ("Asked the page…" and, after
/// five seconds without a reply, that the page did not answer); the ask the tray makes by itself at start is quiet.
unsafe fn ask_time(shown: bool) {
	let mut inner = [0u8; 16];
	let Some(inner_len) = BodyWriter::new(&mut inner, text::ASK).ok().and_then(|w| w.finish(&[]).ok()) else {
		return;
	};
	let mut out = [0u8; 64];
	let mut writer = BodyWriter::new(&mut out, text::SEND);
	if let Ok(w) = writer.as_mut() {
		let _ = w.put(b"channel", text::TIME);
	}
	let Some(len) = writer.ok().and_then(|w| w.finish(inner.get(..inner_len).unwrap_or(&[])).ok()) else {
		return;
	};
	let sent = request(out.get(..len).unwrap_or(&[]));
	if shown {
		ASK_AT = GetTickCount() | 1;
		ASK_RESULT = if sent { 1 } else { 4 };
	}
}

/// A request that has waited five seconds is a page that did not answer (an older page ignores `time ask`).
unsafe fn settle_ask() {
	if ASK_RESULT == 1 && GetTickCount().wrapping_sub(ASK_AT) > ASK_WAIT_MS {
		ASK_RESULT = 3;
	}
}

/// The helper's audio module spoke: its newest devices and mixer are kept whole for the rows.
unsafe fn on_card(message: &Body<'_>, bytes: &[u8]) {
	let (room, len) = match message.op() {
		b"devices" => (&mut LINK.devices, &mut LINK.devices_len),
		b"mixer" => (&mut LINK.mixer, &mut LINK.mixer_len),
		_ => return,
	};
	*len = copy_into(room, bytes);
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

// ---- the guest's own card and mixer, as the helper's audio module says them ----

/// The kept `audio devices` or `audio mixer` body, when it is one the tool can read.
fn kept<'a>(bytes: &'a [u8], len: usize, op: &[u8]) -> Option<Body<'a>> {
	Body::parse(bytes.get(..len)?).ok().filter(|parsed| parsed.op() == op)
}

/// The card's name and driver version, from the module's `audio devices` ("AC'97 Sound Card, driver 0.1"). The helper hands the newest one to
/// a tool that subscribes, so a tray that starts late has it at once.
unsafe fn guest_card() -> Line {
	let mut line = Line::new();
	let Some(devices) = kept(&LINK.devices, LINK.devices_len, b"devices") else {
		line.s(if LINK.helper.is_null() {
			text::NO_HELPER
		} else {
			text::UNKNOWN
		});
		return line;
	};
	if devices.get_u32(b"out").unwrap_or(0) == 0 {
		line.s(text::NO_CARD);
		return line;
	}
	line.s(devices.get(b"outname").unwrap_or(b""))
		.s(text::DRIVER)
		.s(devices.get(b"driver").unwrap_or(b"0.0"));
	line
}

/// "Master 100%, wave 74%", each with " (muted)" when it is, or the sentence that the driver has no volume control (the module's `audio mixer`).
unsafe fn guest_volume() -> Line {
	let mut line = Line::new();
	let Some(mixer) = kept(&LINK.mixer, LINK.mixer_len, b"mixer") else {
		line.s(if LINK.helper.is_null() {
			text::NO_HELPER
		} else {
			text::UNKNOWN
		});
		return line;
	};
	if mixer.get_u32(b"master").is_none() {
		line.s(text::NO_MIXER);
		return line;
	}
	for (label, volume, mute) in [
		(text::MASTER, &b"master"[..], &b"mastermute"[..]),
		(text::WAVE, &b"wave"[..], &b"wavemute"[..]),
	] {
		line.s(label);
		match mixer.get_u32(volume) {
			Some(percent) => {
				line.n(percent).s(text::PERCENT);
				if mixer.get(mute) == Some(b"1") {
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

/// A time as "just now", "12 s ago", "3 min ago" or "2 h ago".
fn ago(line: &mut Line, secs: u32) {
	if secs < 2 {
		line.s(text::JUST_NOW);
		return;
	}
	if secs < 60 {
		line.n(secs).s(text::SECONDS);
	} else if secs < 3_600 {
		line.n(secs / 60).s(text::MINUTES);
	} else {
		line.n(secs / 3_600).s(text::HOURS);
	}
	line.s(text::AGO);
}

/// Whether the page's `hello` listed the token (a channel, or a feature such as `power-shutdown`).
unsafe fn page_lists(token: &[u8]) -> bool {
	LINK.up
		&& LINK
			.caps
			.get(..LINK.caps_len)
			.unwrap_or(&[])
			.split(|&b| b == b',')
			.any(|t| t == token)
}

/// The feature tokens the page listed (the ones with a hyphen), as a comma list.
unsafe fn extras(into: &mut Line, limit: usize) {
	let caps = LINK.caps.get(..LINK.caps_len).unwrap_or(&[]);
	let mut first = true;
	for token in caps.split(|&b| b == b',') {
		if !token.contains(&b'-') || token.contains(&b'.') {
			continue;
		}
		if into.len + 2 + token.len() > limit {
			into.s(text::ELLIPSIS);
			return;
		}
		if !first {
			into.s(b", ");
		}
		into.s(token);
		first = false;
	}
	if first {
		into.s(text::NO_EXTRAS);
	}
}

/// One way the clipboard moved: "3 sent to the page, the last 12 s ago (text: 23 bytes)", or that nothing has.
unsafe fn clip_way(line: &mut Line, count: u32, secs: u32, bytes: u32, tail: &[u8]) {
	if count == 0 || secs == NEVER {
		line.s(text::NOTHING_YET);
		return;
	}
	let passed = GetTickCount().wrapping_sub(LINK.clip.at) / 1_000;
	line.n(count).s(tail);
	ago(line, secs.saturating_add(passed));
	line.s(text::BYTES_OF_TEXT).n(bytes).s(text::BYTES);
}

unsafe fn clip_row(row: usize) -> Line {
	let mut line = Line::new();
	let clip = &LINK.clip;
	if !clip.have {
		line.s(if LINK.helper.is_null() {
			text::NO_HELPER
		} else {
			text::UNKNOWN
		});
		return line;
	}
	match row {
		0 => {
			line.s(match clip.state {
				1 => text::CLIP_ON,
				2 => text::CLIP_OFF,
				3 => text::CLIP_PAUSED,
				_ => text::CLIP_IDLE,
			});
		}
		1 => clip_way(&mut line, clip.offers, clip.offer_ago, clip.offer_text, text::SENT_TO_PAGE),
		2 => clip_way(&mut line, clip.sets, clip.set_ago, clip.set_text, text::RECEIVED),
		3 => {
			if clip.refusals == 0 && clip.errors == 0 {
				line.s(text::NO_PROBLEMS);
			} else {
				line.n(clip.refusals).s(text::REFUSED).n(clip.errors).s(text::ERRORS);
			}
		}
		_ => {
			line.s(match SEND_RESULT {
				1 => text::SEND_WAITING,
				2 => text::SEND_DONE,
				3 => text::SEND_EMPTY,
				4 => text::SEND_REFUSED,
				_ => text::NO_SEND,
			});
		}
	}
	line
}

unsafe fn link_row(row: usize) -> Line {
	let mut line = Line::new();
	match row {
		0 => {
			line.s(if LINK.helper.is_null() {
				text::NOT_RUNNING
			} else {
				text::RUNNING
			});
		}
		1 => {
			line.s(if LINK.up { text::ANY_PAGE } else { text::NOT_CONNECTED });
		}
		2 => channels(&mut line, 90),
		_ => {
			if LINK.up {
				extras(&mut line, 90);
			}
		}
	}
	line
}

/// How often the page repeats `time set` (SPEC.md, Time): 15 minutes.
const REPEAT_SECS: u32 = 15 * 60;

/// Appends a number as two digits.
fn two(line: &mut Line, value: u32) {
	if value < 10 {
		line.s(b"0");
	}
	line.n(value);
}

/// The guest's offset from UTC as "UTC-05:00" (a zone west of Greenwich has a positive bias), with the zone's own name when it has one and
/// "daylight saving" when the system says it is in effect. The page's name for the zone is the system's, since the module gave it.
unsafe fn zone_line(line: &mut Line) {
	let mut zone: ZoneInfo = core::mem::zeroed();
	let id = GetTimeZoneInformation(&mut zone);
	// TIME_ZONE_ID_INVALID.
	if id == u32::MAX {
		line.s(text::UNKNOWN);
		return;
	}
	let bias = zone.bias
		+ match id {
			1 => zone.standard_bias,
			2 => zone.daylight_bias,
			_ => 0,
		};
	let east = -bias;
	line.s(text::UTC).s(if east < 0 { b"-" } else { b"+" });
	two(line, east.unsigned_abs() / 60);
	line.s(b":");
	two(line, east.unsigned_abs() % 60);
	let name = if id == 2 { &zone.daylight_name } else { &zone.standard_name };
	if name.first().is_some_and(|&c| c != 0) {
		line.s(b" (");
		for &unit in name.iter().take_while(|&&unit| unit != 0) {
			let letter = [if (0x20..0x7F).contains(&unit) { unit as u8 } else { b'?' }];
			line.s(&letter);
		}
		line.s(b")");
	}
	if id == 2 {
		line.s(text::DAYLIGHT);
	}
}

/// The Clock tab: what the page last sent and when, the guest's own time and zone, and when the page repeats itself.
unsafe fn clock_row(row: usize) -> Line {
	let mut line = Line::new();
	let secs = GetTickCount().wrapping_sub(LINK.time_at) / 1_000;
	let have = LINK.time_at != 0;
	match row {
		0 => {
			if have {
				line.s(text::CLOCK_SET);
				ago(&mut line, secs);
			} else {
				line.s(text::CLOCK_NOT_SET);
			}
		}
		1 => {
			let local = LINK.time_local.get(..LINK.time_local_len.min(19)).unwrap_or(&[]);
			if local.is_empty() {
				line.s(text::UNKNOWN);
			}
			for &b in local {
				line.s(&[if b == b'T' { b' ' } else { b }]);
			}
		}
		2 => {
			let mut now: SystemTime = core::mem::zeroed();
			GetLocalTime(&mut now);
			line.n(u32::from(now.year)).s(b"-");
			two(&mut line, u32::from(now.month));
			line.s(b"-");
			two(&mut line, u32::from(now.day));
			line.s(b" ");
			two(&mut line, u32::from(now.hour));
			line.s(b":");
			two(&mut line, u32::from(now.minute));
			line.s(b":");
			two(&mut line, u32::from(now.second));
		}
		3 => zone_line(&mut line),
		4 => {
			let name = LINK.time_zone.get(..LINK.time_zone_len).unwrap_or(&[]);
			if !have {
				line.s(text::UNKNOWN);
			} else if name.is_empty() {
				line.s(text::ZONE_NOT_SENT);
			} else {
				line.s(name);
			}
		}
		6 => {
			line.s(if !LINK.up || ASK_RESULT == 4 {
				text::ASK_OFFLINE
			} else {
				match ASK_RESULT {
					1 => text::ASK_WAITING,
					2 => text::ASK_DONE,
					3 => text::ASK_TIMEOUT,
					_ => text::NO_SEND,
				}
			});
		}
		_ => {
			if !LINK.up || !have {
				line.s(text::NO_PAGE);
			} else if secs >= REPEAT_SECS {
				line.s(text::NEXT_DUE);
			} else if REPEAT_SECS - secs < 60 {
				line.s(text::NEXT_SOON);
			} else {
				line.s(text::NEXT_IN).n((REPEAT_SECS - secs).div_ceil(60)).s(text::MINUTES);
			}
		}
	}
	line
}

unsafe fn system_row(row: usize) -> Line {
	let mut line = Line::new();
	match row {
		0 => {
			let version = GetVersion();
			line.s(text::SYSTEM_OS).n(version & 0xFF).s(b".").n((version >> 8) & 0xFF);
		}
		1 => {
			let mut status = MemoryStatus {
				length: core::mem::size_of::<MemoryStatus>() as u32,
				load: 0,
				total_phys: 0,
				avail_phys: 0,
				total_page: 0,
				avail_page: 0,
				total_virt: 0,
				avail_virt: 0,
			};
			GlobalMemoryStatus(&mut status);
			line.n(status.avail_phys >> 20)
				.s(text::MEMORY_FREE)
				.n(status.total_phys >> 20)
				.s(text::MEMORY_MB);
		}
		2 => {
			let secs = GetTickCount() / 1_000;
			if secs < 3_600 {
				line.n(secs / 60).s(text::MINUTES);
			} else {
				line.n(secs / 3_600)
					.s(text::HOURS)
					.s(b" ")
					.n((secs / 60) % 60)
					.s(text::MINUTES);
			}
		}
		3 => {
			line.s(if page_lists(b"power") {
				text::POWER_YES
			} else {
				text::POWER_NO
			});
		}
		_ => {
			line.s(if page_lists(b"log") { text::LOG_YES } else { text::LOG_NO });
		}
	}
	line
}

/// What each row of each tab says now. The card and the mixer are the guest's, told by the helper's audio module; the rest of the sound is the
/// page's, told through it. The clipboard is the helper's own account; the system tab is read here.
unsafe fn row_text(tab: usize, row: usize) -> Line {
	match tab {
		0 => return link_row(row),
		1 => return clip_row(row),
		3 => return clock_row(row),
		4 => return system_row(row),
		_ => {}
	}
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
			if !link.have_stats || now.wrapping_sub(link.heard_at) > STATS_STALE_MS {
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
			if !link.have_stats || now.wrapping_sub(link.heard_at) > STATS_STALE_MS {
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

/// Redraws the rows of the tab that shows. A row that says what it said is left alone (no flicker).
unsafe fn refresh_rows() {
	if PANEL.is_null() {
		return;
	}
	for row in 0..ROWS_IN[TAB] {
		let mut line = row_text(TAB, row);
		let shown = &mut SHOWN_ROWS[TAB][row];
		let same = shown.get(..line.len) == Some(line.bytes()) && shown.get(line.len) == Some(&0);
		if same {
			continue;
		}
		*shown = [0; 96];
		copy_into(shown, line.bytes().get(..95).unwrap_or(line.bytes()));
		SetWindowTextA(ROW_VALUES[TAB][row], line.ptr());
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
		0x5400_0000 | style,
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

/// Asks the helper for how the clipboard stands (it answers with `status`).
unsafe fn ask_status() {
	let mut out = [0u8; 32];
	if let Some(len) = BodyWriter::new(&mut out, text::STATUS_OP)
		.ok()
		.and_then(|w| w.finish(&[]).ok())
	{
		request(out.get(..len).unwrap_or(&[]));
	}
}

/// Asks the helper to offer the clipboard to the page now.
unsafe fn send_clipboard() {
	let mut out = [0u8; 32];
	if let Some(len) = BodyWriter::new(&mut out, text::CLIPSEND)
		.ok()
		.and_then(|w| w.finish(&[]).ok())
	{
		SEND_BASE = LINK.clip.offers;
		SEND_AT = GetTickCount() | 1;
		SEND_RESULT = 1;
		if !request(out.get(..len).unwrap_or(&[])) {
			SEND_RESULT = 4;
		}
	}
}

/// What came of the send once the helper has had a moment: offered (the helper's count moved), or nothing to offer.
unsafe fn settle_send() {
	if SEND_RESULT != 1 {
		return;
	}
	if LINK.clip.offers != SEND_BASE {
		SEND_RESULT = 2;
	} else if GetTickCount().wrapping_sub(SEND_AT) > 2_000 {
		SEND_RESULT = 3;
	}
}

/// Gives the action button its label and a width that fits it (never under the standard 75 pixels), at the standard height, from the window's left margin.
unsafe fn size_action(label: &[u8]) {
	SetWindowTextA(ACTION, label.as_ptr());
	// The width of the label in the button's font, without the `&` that marks its mnemonic.
	let mut shown = [0u8; 64];
	let mut len = 0;
	for &b in label.iter().take_while(|&&b| b != 0) {
		if b != b'&' {
			if let Some(slot) = shown.get_mut(len) {
				*slot = b;
				len += 1;
			}
		}
	}
	let mut size = [0i32; 2];
	let dc = GetDC(ACTION);
	if !dc.is_null() {
		let old = SelectObject(dc, GetStockObject(17));
		GetTextExtentPoint32A(dc, shown.as_ptr(), len as i32, &mut size);
		SelectObject(dc, old);
		ReleaseDC(ACTION, dc);
	}
	let width = (size[0] + BUTTON_PAD).max(BUTTON_W);
	// SWP_NOZORDER | SWP_NOACTIVATE.
	SetWindowPos(ACTION, null_mut(), MARGIN, PANEL_H - MARGIN - BUTTON_H, width, BUTTON_H, 0x14);
}

/// The action button works unless it asks the page for something and no page is connected.
unsafe fn enable_action() {
	if !ACTION.is_null() {
		EnableWindow(ACTION, i32::from(TAB != 3 || LINK.up));
	}
}

/// Shows one tab: its rows and its action button, and tells the page whether the sound tab is the one open (it streams `audio stats` only then).
unsafe fn show_tab(tab: usize) {
	TAB = tab.min(4);
	for t in 0..5 {
		for row in 0..ROWS_IN[t] {
			let show = if t == TAB { 5 } else { 0 };
			ShowWindow(ROW_LABELS[t][row], show);
			ShowWindow(ROW_VALUES[t][row], show);
		}
	}
	match TAB {
		1 => {
			size_action(text::SEND_BUTTON);
			ShowWindow(ACTION, 5);
		}
		2 => {
			size_action(text::PLAY);
			ShowWindow(ACTION, 5);
		}
		3 => {
			size_action(text::SET_NOW);
			ShowWindow(ACTION, 5);
		}
		_ => {
			ShowWindow(ACTION, 0);
		}
	}
	enable_action();
	if TAB <= 1 {
		ask_status();
	}
	watch(TAB == 2);
	refresh_rows();
}

/// Opens the status window on a tab (or brings it forward and moves it to that tab).
unsafe fn open_panel(tab: usize) {
	if !PANEL.is_null() {
		SendMessageA(TAB_CONTROL, TCM_SETCURSEL, tab, 0);
		show_tab(tab);
		SetForegroundWindow(PANEL);
		return;
	}
	let (style, ex) = (0x1000_0000 | 0x00C8_0000u32, 1u32);
	let mut frame = Rect {
		left: 0,
		top: 0,
		right: PANEL_W,
		bottom: PANEL_H,
	};
	AdjustWindowRectEx(&mut frame, style, 0, ex);
	let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
	let x = (GetSystemMetrics(0) - w).max(0) / 2;
	let y = (GetSystemMetrics(1) - h).max(0) / 2;
	PANEL = CreateWindowExA(
		ex,
		text::SOUND_CLASS.as_ptr(),
		text::PANEL_TITLE.as_ptr(),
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
	if PANEL.is_null() {
		return;
	}
	// WM_SETICON: the small icon (0) is the title bar's, the big one (1) the taskbar button's and Alt+Tab's.
	SendMessageA(PANEL, 0x80, 0, APP_SMALL as isize);
	SendMessageA(PANEL, 0x80, 1, APP_BIG as isize);
	InitCommonControls();
	// DEFAULT_GUI_FONT.
	let font = GetStockObject(17);
	// WS_TABSTOP | TCS_FOCUSNEVER is not wanted: the tabs take the arrow keys when they have the focus.
	TAB_CONTROL = control(
		text::TAB_CLASS,
		b"\0".as_ptr(),
		0x10000,
		MARGIN,
		MARGIN,
		PANEL_W - 2 * MARGIN,
		PANEL_H - 3 * MARGIN - BUTTON_H - MARGIN,
		0,
		PANEL,
		font,
	);
	for (index, name) in text::TABS.iter().enumerate() {
		let item = TabItem {
			mask: 1,
			state: 0,
			state_mask: 0,
			text: name.as_ptr(),
			text_max: 0,
			image: -1,
			param: 0,
		};
		SendMessageA(TAB_CONTROL, TCM_INSERTITEM, index, &item as *const TabItem as isize);
	}
	for (tab, labels) in text::LABELS.iter().enumerate() {
		for (row, label) in labels.iter().enumerate() {
			let top = 44 + row as i32 * 28;
			ROW_LABELS[tab][row] = control(text::STATIC, label.as_ptr(), 0, 22, top, 112, 18, 0, PANEL, font);
			ROW_VALUES[tab][row] = control(
				text::STATIC,
				b"\0".as_ptr(),
				0,
				138,
				top,
				PANEL_W - 138 - 22,
				28,
				0,
				PANEL,
				font,
			);
			SHOWN_ROWS[tab][row] = [0; 96];
		}
	}
	// The action button is the default: it has the focus on the tabs that have one, and Enter presses it. 0x10000 is WS_TABSTOP, 1 is BS_DEFPUSHBUTTON.
	ACTION = control(
		text::BUTTON,
		text::PLAY.as_ptr(),
		0x10001,
		MARGIN,
		PANEL_H - MARGIN - BUTTON_H,
		BUTTON_W,
		BUTTON_H,
		ID_PLAY,
		PANEL,
		font,
	);
	control(
		text::BUTTON,
		text::CLOSE.as_ptr(),
		0x10000,
		PANEL_W - MARGIN - BUTTON_W,
		PANEL_H - MARGIN - BUTTON_H,
		BUTTON_W,
		BUTTON_H,
		ID_CLOSE,
		PANEL,
		font,
	);
	// HWND_BOTTOM (1) with SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE: the tabs sit behind the rows that are drawn on them.
	SetWindowPos(TAB_CONTROL, 1 as Handle, 0, 0, 0, 0, 0x13);
	SendMessageA(TAB_CONTROL, TCM_SETCURSEL, tab, 0);
	show_tab(tab);
	SetFocus(ACTION);
	SetForegroundWindow(PANEL);
}

unsafe fn close_panel() {
	if !PANEL.is_null() {
		DestroyWindow(PANEL);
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
				ID_PLAY => {
					if TAB == 2 {
						play_test_sound();
					} else if TAB == 1 {
						send_clipboard();
					} else if TAB == 3 && LINK.up {
						ask_time(true);
					}
				}
				ID_CLOSE => close_panel(),
				_ => {}
			}
			0
		}
		WM_NOTIFY => {
			// The tab control: a new tab was chosen.
			let header = &*(lparam as *const [usize; 3]);
			if header[2] as u32 == TCN_SELCHANGE {
				show_tab(SendMessageA(TAB_CONTROL, TCM_GETCURSEL, 0, 0).max(0) as usize);
			}
			0
		}
		// The dialog manager asks which button is the default: the action button.
		DM_GETDEFID => (DC_HASDEFID << 16) | ID_PLAY as isize,
		WM_SETFOCUS => {
			SetFocus(ACTION);
			0
		}
		WM_CLOSE => {
			DestroyWindow(hwnd);
			0
		}
		WM_DESTROY => {
			PANEL = null_mut();
			ACTION = null_mut();
			TAB_CONTROL = null_mut();
			watch(false);
			0
		}
		_ => DefWindowProcA(hwnd, msg, wparam, lparam),
	}
}

// ---- the status and About boxes, the menu, the tray ----

unsafe fn show_menu(hwnd: Handle) {
	let menu = CreatePopupMenu();
	AppendMenuA(menu, 0, ID_STATUS, text::MENU_STATUS.as_ptr());
	AppendMenuA(menu, 0, ID_CLIP, text::MENU_CLIP.as_ptr());
	AppendMenuA(menu, 0, ID_SOUND, text::MENU_SOUND.as_ptr());
	AppendMenuA(menu, 0, ID_CLOCK, text::MENU_CLOCK.as_ptr());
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
		ID_STATUS => open_panel(0),
		ID_CLIP => open_panel(1),
		ID_SOUND => open_panel(2),
		ID_CLOCK => open_panel(3),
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
	if !PANEL.is_null() && TAB == 2 && TICKS.is_multiple_of(WATCH_EVERY) {
		watch(true);
	}
	if !PANEL.is_null() && TAB <= 1 && TICKS.is_multiple_of(2) {
		ask_status();
	}
	settle_send();
	settle_ask();
	enable_action();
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
				WM_LBUTTONDBLCLK => open_panel(0),
				_ => {}
			}
			0
		}
		APP_SOUND => {
			open_panel(2);
			0
		}
		APP_STATUS => {
			open_panel(0);
			0
		}
		APP_CLIP => {
			open_panel(1);
			0
		}
		APP_CLOCK => {
			open_panel(3);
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

/// Which switch is on the command line (after the program's own name): `/sound`, `/status`, `/clip`, `/time` or none.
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
			if word.eq_ignore_ascii_case(b"cl") {
				return APP_CLIP;
			}
			if word.eq_ignore_ascii_case(b"ti") {
				return APP_CLOCK;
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
		PostMessageA(running, if wanted == 0 { APP_STATUS } else { wanted }, 0, 0);
		return;
	}
	INSTANCE = GetModuleHandleA(null());
	let cursor = LoadCursorA(null_mut(), 32_512);
	APP_SMALL = CreateIconFromResourceEx(
		ico_frame(APP_ICON, 0).as_ptr(),
		ico_frame(APP_ICON, 0).len() as u32,
		1,
		0x30000,
		16,
		16,
		0,
	);
	APP_BIG = CreateIconFromResourceEx(
		ico_frame(APP_ICON, 1).as_ptr(),
		ico_frame(APP_ICON, 1).len() as u32,
		1,
		0x30000,
		32,
		32,
		0,
	);
	// COLOR_BTNFACE + 1 is the dialog grey.
	for (class, proc, background, icon) in [
		(
			text::MAIN_CLASS,
			main_proc as unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
			null_mut(),
			null_mut(),
		),
		(text::SOUND_CLASS, sound_proc, 16 as Handle, APP_BIG),
	] {
		let class = WndClassA {
			style: 0,
			wnd_proc: proc,
			cls_extra: 0,
			wnd_extra: 0,
			instance: INSTANCE,
			icon,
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
		if !PANEL.is_null() && IsDialogMessageA(PANEL, &msg) != 0 {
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
	DestroyIcon(APP_SMALL);
	DestroyIcon(APP_BIG);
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

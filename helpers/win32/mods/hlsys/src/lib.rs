// HLSYS.DLL, HLPOWER.DLL, HLLOG.DLL and HLTIME.DLL: the kit's modules for the channels `sys`, `power`, `log` and `time`. One source, one feature and one DLL for
// each, because a module serves one channel (GUEST-4).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! - **`sys`** (HLSYS.DLL): `sys get` is answered with one `sys info` read from the system at that moment: `GetVersionExA`,
//!   `GlobalMemoryStatus`, `GetLocalTime`, `GetTimeZoneInformation`, and, where `GetSystemTimes` exists (found with `GetProcAddress`;
//!   Windows 95 has none), the idle share since the previous request (feature `sys-cpu`, listed only then). Nothing runs between requests.
//! - **`power`** (HLPOWER.DLL): `WM_QUERYENDSESSION` and `WM_ENDSESSION` reach the module through a subclass of the helper's hidden window
//!   (the helper answers both itself, so the window hook never sees them) and become `power ending`; `power shutdown` and `restart` call
//!   `ExitWindowsEx`, with `SeShutdownPrivilege` enabled through ADVAPI32 where it exists (feature `power-shutdown`).
//! - **`log`** (HLLOG.DLL): `log level` sets the least severe level the module's own lines carry and is acknowledged with a line.
//! - **`time`** (HLTIME.DLL): `time set` carries the visitor's wall time and the same instant in UTC; the module takes the zone's bias from the pair
//!   and calls `SetTimeZoneInformation` with it (feature `time-zone`), with `SeTimeZonePrivilege` enabled where ADVAPI32 has the calls. v86's clock
//!   does not move for `SetLocalTime`, but the guest re-reads the RTC (which runs on the host's UTC) when the zone changes, so one call sets both the
//!   zone and the clock (HL-13).
//!
//! No thread, no allocation, no polling, no panic: the state is the module's own `.bss`, the helper's one thread makes every call, and every
//! count that could overflow wraps or saturates.

#![no_std]
#![allow(static_mut_refs)]

#[cfg(any(
	all(feature = "sys", feature = "power"),
	all(feature = "sys", feature = "log"),
	all(feature = "sys", feature = "time"),
	all(feature = "power", feature = "log"),
	all(feature = "power", feature = "time"),
	all(feature = "log", feature = "time"),
	not(any(feature = "sys", feature = "power", feature = "log", feature = "time"))
))]
compile_error!("build exactly one of the features `sys`, `power`, `log` and `time`");

use host_link_wire::Body;
#[cfg(not(feature = "time"))]
use host_link_wire::BodyWriter;
use hostlink_modabi::{check_start, padded, ChanInfoV1, ChanStartV1, ChanTableV1, HostV1, Status, ABI_MAJOR, ABI_MINOR};
#[cfg(any(feature = "power", feature = "time"))]
use hostlink_modabi::{LOG_INFO, LOG_WARN};
use quill_w32rt::dll::struct_at;

quill_w32rt::runtime!(dll);
quill_w32rt::dll_entry!();

/// This build's id: the one the build gives it in `HOSTLINK_BUILD_ID`.
const BUILD: u32 = quill_w32rt::build_id!();

static mut HOST: *const HostV1 = core::ptr::null();
static mut TABLE: ChanTableV1 = ChanTableV1::EMPTY;

/// The host the module was started with, or `None` after `stop`.
unsafe fn host() -> Option<&'static HostV1> {
	HOST.as_ref()
}

#[cfg(not(feature = "time"))]
/// Queues `body` on `channel` for the page. The helper refuses it when no page listed the channel; the module has nothing to do about that.
unsafe fn send(channel: &[u8], body: &[u8]) -> u32 {
	match host().and_then(|host| host.send) {
		Some(send) => send(channel.as_ptr(), channel.len() as u32, body.as_ptr(), body.len() as u32),
		None => Status::Internal.raw(),
	}
}

/// A line for the page's log, through the helper.
#[cfg(any(feature = "power", feature = "time"))]
unsafe fn log(level: u32, text: &[u8]) {
	if let Some(log) = host().and_then(|host| host.log) {
		log(level, text.as_ptr(), text.len() as u32);
	}
}

/// A small text builder over a fixed buffer: bytes and decimal numbers, cut when the buffer is full.
struct Text<'a> {
	out: &'a mut [u8],
	len: usize,
}

impl<'a> Text<'a> {
	fn new(out: &'a mut [u8]) -> Text<'a> {
		Text { out, len: 0 }
	}

	fn byte(&mut self, b: u8) {
		if let Some(slot) = self.out.get_mut(self.len) {
			*slot = b;
			self.len += 1;
		}
	}

	fn bytes(&mut self, text: &[u8]) {
		for &b in text {
			self.byte(b);
		}
	}

	/// `n` in decimal, with at least `width` digits (zero-padded).
	fn number(&mut self, n: u32, width: usize) {
		let mut digits = [b'0'; 10];
		let last = digits.len() - 1;
		let mut rest = n;
		let mut count = 0usize;
		while count <= last {
			if let Some(slot) = digits.get_mut(last - count) {
				*slot = b'0' + (rest % 10) as u8;
			}
			rest /= 10;
			count += 1;
			if rest == 0 {
				break;
			}
		}
		let shown = count.max(width.min(digits.len()));
		if let Some(text) = digits.get(digits.len() - shown..) {
			self.bytes(text);
		}
	}

	fn done(&self) -> &[u8] {
		self.out.get(..self.len).unwrap_or(&[])
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// sys
// ---------------------------------------------------------------------------------------------------------------------------

#[cfg(feature = "sys")]
mod chan {
	use super::*;
	use core::ffi::c_void;

	pub const NAME: &[u8] = b"sys";
	const TZ_DAYLIGHT: u32 = 2;

	#[repr(C)]
	struct OsVersionInfoA {
		size: u32,
		major: u32,
		minor: u32,
		build: u32,
		platform: u32,
		csd: [u8; 128],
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

	#[repr(C)]
	struct SystemTime {
		year: u16,
		month: u16,
		day_of_week: u16,
		day: u16,
		hour: u16,
		minute: u16,
		second: u16,
		milliseconds: u16,
	}

	#[repr(C)]
	struct TimeZoneInformation {
		bias: i32,
		standard_name: [u16; 32],
		standard_date: [u16; 8],
		standard_bias: i32,
		daylight_name: [u16; 32],
		daylight_date: [u16; 8],
		daylight_bias: i32,
	}

	/// `GetSystemTimes(idle, kernel, user)`: 100 ns ticks as three 64-bit values; kernel time includes the idle time.
	type GetSystemTimes = unsafe extern "system" fn(*mut u64, *mut u64, *mut u64) -> i32;

	#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn GetVersionExA(info: *mut OsVersionInfoA) -> i32;
		fn GlobalMemoryStatus(status: *mut MemoryStatus);
		fn GetLocalTime(time: *mut SystemTime);
		fn GetTimeZoneInformation(zone: *mut TimeZoneInformation) -> u32;
		fn GetModuleHandleA(name: *const u8) -> *mut c_void;
		fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
	}

	/// The previous request's processor times, when there was one (zero in `have` means none yet).
	static mut LAST: [u64; 2] = [0, 0];
	static mut HAVE: bool = false;

	unsafe fn system_times() -> Option<GetSystemTimes> {
		let kernel = GetModuleHandleA(b"kernel32.dll\0".as_ptr());
		let found = GetProcAddress(kernel, b"GetSystemTimes\0".as_ptr());
		if found.is_null() {
			None
		} else {
			Some(core::mem::transmute::<*const c_void, GetSystemTimes>(found))
		}
	}

	pub unsafe fn features() -> &'static [u8] {
		if system_times().is_some() {
			b"sys-cpu"
		} else {
			b""
		}
	}

	pub unsafe fn on_start() -> u32 {
		HAVE = false;
		Status::Ok.raw()
	}

	pub unsafe fn on_stop() {}

	/// The idle share (percent) since the last request, once there are two samples.
	unsafe fn idle() -> Option<u32> {
		let read = system_times()?;
		let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
		if read(&mut idle, &mut kernel, &mut user) == 0 {
			return None;
		}
		let total = kernel.wrapping_add(user);
		let was = HAVE;
		let (last_idle, last_total) = (LAST[0], LAST[1]);
		LAST = [idle, total];
		HAVE = true;
		if !was || total <= last_total || idle < last_idle {
			return None;
		}
		let (mut span, mut quiet) = (total - last_total, idle - last_idle);
		// Down to 24 bits, so the percent is a 32-bit multiplication and division.
		while span > 0x00FF_FFFF {
			span >>= 1;
			quiet >>= 1;
		}
		let share = (quiet.min(span) as u32).wrapping_mul(100) / (span as u32).max(1);
		Some(share.min(100))
	}

	pub unsafe fn message(body: &[u8]) -> u32 {
		let Ok(parsed) = Body::parse(body) else {
			return Status::Corrupt.raw();
		};
		if parsed.op() != b"get" {
			return Status::Unsupported.raw();
		}
		info()
	}

	unsafe fn info() -> u32 {
		let mut version: OsVersionInfoA = core::mem::zeroed();
		version.size = core::mem::size_of::<OsVersionInfoA>() as u32;
		GetVersionExA(&mut version);
		let mut memory: MemoryStatus = core::mem::zeroed();
		memory.length = core::mem::size_of::<MemoryStatus>() as u32;
		GlobalMemoryStatus(&mut memory);
		let mut now: SystemTime = core::mem::zeroed();
		GetLocalTime(&mut now);
		let mut zone: TimeZoneInformation = core::mem::zeroed();
		let zone_id = GetTimeZoneInformation(&mut zone);
		let now_ms = host().and_then(|host| host.now_ms).map_or(0, |now_ms| now_ms());

		// `Windows 5.2.3790` and the service pack's text; Windows 9x keeps the build number in the low word.
		let mut os_buf = [0u8; 160];
		let mut os = Text::new(&mut os_buf);
		os.bytes(b"Windows ");
		os.number(version.major, 1);
		os.byte(b'.');
		os.number(version.minor, 1);
		os.byte(b'.');
		os.number(
			if version.platform == 1 {
				version.build & 0xFFFF
			} else {
				version.build
			},
			1,
		);
		let csd_len = version.csd.iter().position(|&b| b == 0).unwrap_or(version.csd.len());
		if let Some(csd) = version
			.csd
			.get(..csd_len)
			.filter(|csd| !csd.is_empty() && csd.iter().all(|&b| (0x20..0x7F).contains(&b)))
		{
			os.byte(b' ');
			os.bytes(csd);
		}

		let mut clock_buf = [0u8; 20];
		let mut clock = Text::new(&mut clock_buf);
		clock.number(u32::from(now.year), 4);
		clock.byte(b'-');
		clock.number(u32::from(now.month), 2);
		clock.byte(b'-');
		clock.number(u32::from(now.day), 2);
		clock.byte(b'T');
		clock.number(u32::from(now.hour), 2);
		clock.byte(b':');
		clock.number(u32::from(now.minute), 2);
		clock.byte(b':');
		clock.number(u32::from(now.second), 2);

		// Minutes west of UTC, the current one: daylight time moves it. A failed call leaves the zone unsaid and the bias zero.
		let known = zone_id != 0xFFFF_FFFF;
		let shift = if zone_id == TZ_DAYLIGHT {
			zone.daylight_bias
		} else {
			zone.standard_bias
		};
		let bias = if known { zone.bias.wrapping_add(shift) } else { 0 };
		let mut bias_buf = [0u8; 12];
		let mut bias_text = Text::new(&mut bias_buf);
		if bias < 0 {
			bias_text.byte(b'-');
		}
		bias_text.number(bias.unsigned_abs(), 1);
		let name = if zone_id == TZ_DAYLIGHT {
			&zone.daylight_name
		} else {
			&zone.standard_name
		};
		let mut zone_buf = [0u8; 32];
		let mut zone_text = Text::new(&mut zone_buf);
		if known {
			for &unit in name.iter().take_while(|&&unit| unit != 0) {
				zone_text.byte(if (0x20..0x7F).contains(&unit) { unit as u8 } else { b'?' });
			}
		}

		let mut out = [0u8; 480];
		let built = (|| {
			let mut w = BodyWriter::new(&mut out, b"info").ok()?;
			w.put(b"os", os.done()).ok()?;
			w.put(b"app", b"HOSTLINK/0.1.0").ok()?;
			w.put_u32(b"uptime", now_ms / 1000).ok()?;
			w.put_u32(b"memtotal", memory.total_phys / 1024).ok()?;
			w.put_u32(b"memfree", memory.avail_phys / 1024).ok()?;
			if let Some(percent) = idle() {
				w.put_u32(b"idle", percent).ok()?;
			}
			w.put(b"clock", clock.done()).ok()?;
			w.put(b"bias", bias_text.done()).ok()?;
			if !zone_text.done().is_empty() {
				w.put(b"zone", zone_text.done()).ok()?;
			}
			w.finish(&[]).ok()
		})();
		match built.and_then(|len| out.get(..len)) {
			Some(body) => send(NAME, body),
			None => Status::Internal.raw(),
		}
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// Privileges (power and time)
// ---------------------------------------------------------------------------------------------------------------------------

#[cfg(any(feature = "power", feature = "time"))]
mod privilege {
	use core::ffi::c_void;

	const TOKEN_ADJUST_PRIVILEGES_QUERY: u32 = 0x28;
	const SE_PRIVILEGE_ENABLED: u32 = 2;

	#[repr(C)]
	struct TokenPrivileges {
		count: u32,
		luid_low: u32,
		luid_high: i32,
		attributes: u32,
	}

	type OpenProcessToken = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
	type LookupPrivilegeValueA = unsafe extern "system" fn(*const u8, *const u8, *mut u64) -> i32;
	type AdjustTokenPrivileges =
		unsafe extern "system" fn(*mut c_void, i32, *const TokenPrivileges, u32, *mut c_void, *mut u32) -> i32;

	#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn FreeLibrary(module: *mut c_void) -> i32;
		fn GetCurrentProcess() -> *mut c_void;
		fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
		fn LoadLibraryA(name: *const u8) -> *mut c_void;
	}

	/// Turns on the privilege `name` (a NUL-terminated `SeXxxPrivilege`) for the process, where ADVAPI32 has the calls (NT and ReactOS; Windows 9x has
	/// no privileges).
	pub unsafe fn enable(name: &[u8]) {
		let advapi = LoadLibraryA(b"advapi32.dll\0".as_ptr());
		if advapi.is_null() {
			return;
		}
		let open = GetProcAddress(advapi, b"OpenProcessToken\0".as_ptr());
		let lookup = GetProcAddress(advapi, b"LookupPrivilegeValueA\0".as_ptr());
		let adjust = GetProcAddress(advapi, b"AdjustTokenPrivileges\0".as_ptr());
		if !open.is_null() && !lookup.is_null() && !adjust.is_null() {
			let open = core::mem::transmute::<*const c_void, OpenProcessToken>(open);
			let lookup = core::mem::transmute::<*const c_void, LookupPrivilegeValueA>(lookup);
			let adjust = core::mem::transmute::<*const c_void, AdjustTokenPrivileges>(adjust);
			let mut token: *mut c_void = core::ptr::null_mut();
			let mut luid = 0u64;
			// The token handle stays open until the process ends: closing it needs one more import, and the module is loaded once.
			if open(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES_QUERY, &mut token) != 0
				&& lookup(core::ptr::null(), name.as_ptr(), &mut luid) != 0
			{
				let privileges = TokenPrivileges {
					count: 1,
					luid_low: luid as u32,
					luid_high: (luid >> 32) as i32,
					attributes: SE_PRIVILEGE_ENABLED,
				};
				adjust(token, 0, &privileges, 0, core::ptr::null_mut(), core::ptr::null_mut());
			}
		}
		FreeLibrary(advapi);
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// power
// ---------------------------------------------------------------------------------------------------------------------------

#[cfg(feature = "power")]
mod chan {
	use super::*;
	use core::ffi::c_void;

	pub const NAME: &[u8] = b"power";

	const WM_QUERYENDSESSION: u32 = 0x0011;
	const WM_ENDSESSION: u32 = 0x0016;
	const GWL_WNDPROC: i32 = -4;
	/// `lparam`'s `ENDSESSION_LOGOFF`.
	const ENDSESSION_LOGOFF: usize = 0x8000_0000;
	const EWX_SHUTDOWN: u32 = 1;
	const EWX_REBOOT: u32 = 2;
	const EWX_POWEROFF: u32 = 8;
	/// The same notice is not repeated within this many milliseconds (ExitWindowsEx's own message and the one the page asked for).
	const QUIET_MS: u32 = 10_000;

	type WndProc = unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

	#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn GetLastError() -> u32;
		fn GetVersion() -> u32;
	}

	#[link(name = "user32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn CallWindowProcA(previous: usize, hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
		fn ExitWindowsEx(flags: u32, reason: u32) -> i32;
		fn IsWindow(hwnd: *mut c_void) -> i32;
		fn SetWindowLongA(hwnd: *mut c_void, index: i32, value: isize) -> isize;
	}

	/// The helper's window procedure, which this module's replaced, and the window it is on.
	static mut PREVIOUS: usize = 0;
	static mut WINDOW: usize = 0;
	/// When the last notice went out, and whether one has.
	static mut LAST_NOTICE: u32 = 0;
	static mut NOTICED: bool = false;

	pub unsafe fn features() -> &'static [u8] {
		b"power-shutdown"
	}

	pub unsafe fn on_start() -> u32 {
		NOTICED = false;
		let hwnd = host().map_or(0, |host| host.hwnd as usize);
		if hwnd != 0 {
			PREVIOUS = SetWindowLongA(hwnd as *mut c_void, GWL_WNDPROC, listen as usize as isize) as usize;
			WINDOW = if PREVIOUS == 0 { 0 } else { hwnd };
		}
		Status::Ok.raw()
	}

	/// Puts the helper's window procedure back, unless the window is already gone.
	pub unsafe fn on_stop() {
		if WINDOW != 0 && IsWindow(WINDOW as *mut c_void) != 0 {
			SetWindowLongA(WINDOW as *mut c_void, GWL_WNDPROC, PREVIOUS as isize);
		}
		WINDOW = 0;
		PREVIOUS = 0;
	}

	/// Sits in front of the helper's window procedure: tells the page the session is ending, then passes every message on.
	unsafe extern "system" fn listen(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize {
		// A query may be refused by another program; the end itself (`wparam` set) is certain. The query is enough to tell the page, and the
		// end covers a session that skipped it.
		if msg == WM_QUERYENDSESSION || (msg == WM_ENDSESSION && wparam != 0) {
			// Windows 9x cannot tell a shutdown from a restart, so it says `end`; NT says `shutdown` unless it is a logoff.
			let kind: &[u8] = if lparam as usize & ENDSESSION_LOGOFF != 0 {
				b"logoff"
			} else if GetVersion() & 0x8000_0000 != 0 {
				b"end"
			} else {
				b"shutdown"
			};
			notice(kind);
		}
		CallWindowProcA(PREVIOUS, hwnd, msg, wparam, lparam)
	}

	/// `power ending kind=…` for the page, once for each ending.
	unsafe fn notice(kind: &[u8]) {
		let now = host().and_then(|host| host.now_ms).map_or(0, |now_ms| now_ms());
		if NOTICED && now.wrapping_sub(LAST_NOTICE) < QUIET_MS {
			return;
		}
		let mut out = [0u8; 48];
		let built = (|| {
			let mut w = BodyWriter::new(&mut out, b"ending").ok()?;
			w.put(b"kind", kind).ok()?;
			w.finish(&[]).ok()
		})();
		if let Some(body) = built.and_then(|len| out.get(..len)) {
			if send(NAME, body) == Status::Ok.raw() {
				NOTICED = true;
				LAST_NOTICE = now;
			}
		}
		log(LOG_INFO, b"the PC is ending the session");
	}

	pub unsafe fn message(body: &[u8]) -> u32 {
		let Ok(parsed) = Body::parse(body) else {
			return Status::Corrupt.raw();
		};
		let flags = match parsed.op() {
			b"shutdown" => EWX_SHUTDOWN | EWX_POWEROFF,
			b"restart" => EWX_REBOOT,
			_ => return Status::Unsupported.raw(),
		};
		super::privilege::enable(b"SeShutdownPrivilege\0");
		if ExitWindowsEx(flags, 0) == 0 {
			let mut line_buf = [0u8; 56];
			let mut line = Text::new(&mut line_buf);
			line.bytes(b"ExitWindowsEx failed, error ");
			line.number(GetLastError(), 1);
			log(LOG_WARN, line.done());
			return Status::Refused.raw();
		}
		// The page asked and the system accepted: the answer is the notice the guest would send anyway.
		notice(b"shutdown");
		Status::Ok.raw()
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// log
// ---------------------------------------------------------------------------------------------------------------------------

#[cfg(feature = "log")]
mod chan {
	use super::*;

	pub const NAME: &[u8] = b"log";

	/// The least severe level the page wants: 0 error, 1 warn, 2 info (the default).
	static mut LEVEL: u8 = 2;
	/// Whether the module's first line has gone out. It is tried on each tick until a page that lists `log` takes it.
	static mut GREETED: bool = false;

	pub unsafe fn features() -> &'static [u8] {
		b""
	}

	pub unsafe fn on_start() -> u32 {
		LEVEL = 2;
		GREETED = false;
		Status::Ok.raw()
	}

	pub unsafe fn on_stop() {}

	const LEVEL_NAMES: [&[u8]; 3] = [b"error", b"warn", b"info"];

	/// One `log line` from this module (`src=log`).
	unsafe fn line(level: usize, text: &[u8]) -> u32 {
		let mut out = [0u8; 160];
		let built = (|| {
			let mut w = BodyWriter::new(&mut out, b"line").ok()?;
			w.put(b"level", LEVEL_NAMES.get(level)?).ok()?;
			w.put(b"src", b"log").ok()?;
			w.finish(text).ok()
		})();
		match built.and_then(|len| out.get(..len)) {
			Some(body) => send(NAME, body),
			None => Status::Internal.raw(),
		}
	}

	pub unsafe fn message(body: &[u8]) -> u32 {
		let Ok(parsed) = Body::parse(body) else {
			return Status::Corrupt.raw();
		};
		if parsed.op() != b"level" {
			return Status::Unsupported.raw();
		}
		let Some(wanted) = parsed
			.get(b"level")
			.and_then(|name| LEVEL_NAMES.iter().position(|&known| known == name))
		else {
			return Status::Corrupt.raw();
		};
		LEVEL = wanted as u8;
		// The answer is a line at the level just set, which the new level lets through by its own definition.
		let mut text_buf = [0u8; 40];
		let mut text = Text::new(&mut text_buf);
		text.bytes(b"HLLOG: lines of level ");
		text.bytes(LEVEL_NAMES.get(wanted).copied().unwrap_or(b""));
		text.bytes(b" and worse");
		line(wanted, text.done());
		Status::Ok.raw()
	}

	/// The module's own first line, once a page that lists `log` is there to take it.
	pub unsafe fn tick() {
		if !GREETED && LEVEL >= 2 && line(2, b"HLLOG: the guest's log is on") == Status::Ok.raw() {
			GREETED = true;
		}
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// time
// ---------------------------------------------------------------------------------------------------------------------------

#[cfg(feature = "time")]
mod chan {
	use super::*;
	use core::ffi::c_void;
	use host_link_guest::time::{zone_bias, zone_name};

	pub const NAME: &[u8] = b"time";

	/// `TIME_ZONE_INFORMATION`: a fixed bias, with no daylight rule (the page sends the offset in force, and sends it again when it changes).
	#[repr(C)]
	struct TimeZoneInformation {
		bias: i32,
		standard_name: [u16; 32],
		standard_date: [u16; 8],
		standard_bias: i32,
		daylight_name: [u16; 32],
		daylight_date: [u16; 8],
		daylight_bias: i32,
	}

	#[link(name = "kernel32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn GetLastError() -> u32;
		fn SetTimeZoneInformation(zone: *const TimeZoneInformation) -> i32;
	}

	#[link(name = "user32", kind = "raw-dylib", import_name_type = "undecorated")]
	extern "system" {
		fn FindWindowA(class: *const u8, title: *const u8) -> *mut c_void;
		fn FindWindowExA(parent: *mut c_void, after: *mut c_void, class: *const u8, title: *const u8) -> *mut c_void;
		fn SendMessageTimeoutA(
			hwnd: *mut c_void,
			msg: u32,
			wparam: usize,
			lparam: isize,
			flags: u32,
			timeout_ms: u32,
			result: *mut usize,
		) -> isize;
	}

	const WM_TIMER: u32 = 0x0113;
	const SMTO_ABORTIFHUNG: u32 = 2;

	/// Has the taskbar's clock draw the new time now. The clock redraws once a minute from its own timer and does not listen for a change of time, so a
	/// clock set between two ticks would keep the old time for up to a minute. A WM_TIMER with the clock's own timer id (0) is what its tick is; where the
	/// taskbar has no such window (Windows 9x) nothing is found and nothing is sent.
	unsafe fn refresh_taskbar_clock() {
		let tray = FindWindowA(b"Shell_TrayWnd\0".as_ptr(), core::ptr::null());
		let notify = FindWindowExA(tray, core::ptr::null_mut(), b"TrayNotifyWnd\0".as_ptr(), core::ptr::null());
		let clock = FindWindowExA(
			notify,
			core::ptr::null_mut(),
			b"TrayClockWClass\0".as_ptr(),
			core::ptr::null(),
		);
		if !clock.is_null() {
			let mut result = 0usize;
			SendMessageTimeoutA(clock, WM_TIMER, 0, 0, SMTO_ABORTIFHUNG, 250, &mut result);
		}
	}

	/// The bias the last call set (minutes), and whether one has: a line goes to the log when it changes, not each time the page repeats itself.
	static mut LAST_BIAS: i32 = 0;
	static mut HAVE_LAST: bool = false;
	/// Whether `SeTimeZonePrivilege` has been asked for: once is enough, and each ask leaves a token handle open.
	static mut PRIVILEGED: bool = false;

	pub unsafe fn features() -> &'static [u8] {
		b"time-zone"
	}

	pub unsafe fn on_start() -> u32 {
		HAVE_LAST = false;
		PRIVILEGED = false;
		Status::Ok.raw()
	}

	pub unsafe fn on_stop() {}

	/// Appends `n` with its sign.
	fn signed(text: &mut Text<'_>, n: i32) {
		if n < 0 {
			text.byte(b'-');
		}
		text.number(n.unsigned_abs(), 1);
	}

	pub unsafe fn message(body: &[u8]) -> u32 {
		let Ok(parsed) = Body::parse(body) else {
			return Status::Corrupt.raw();
		};
		if parsed.op() != b"set" {
			return Status::Unsupported.raw();
		}
		let Some(bias) = zone_bias(parsed.get(b"local").unwrap_or(&[]), parsed.get(b"utc").unwrap_or(&[])) else {
			return Status::Corrupt.raw();
		};
		let name = zone_name(parsed.get(b"zone"));
		let zone = TimeZoneInformation {
			bias,
			standard_name: name,
			standard_date: [0; 8],
			standard_bias: 0,
			daylight_name: name,
			daylight_date: [0; 8],
			daylight_bias: 0,
		};
		if !PRIVILEGED {
			PRIVILEGED = true;
			super::privilege::enable(b"SeTimeZonePrivilege\0");
		}
		// Every call, even for a bias the guest already has: the system re-reads the RTC each time, which keeps the guest's clock on the host's.
		if SetTimeZoneInformation(&zone) == 0 {
			let mut line_buf = [0u8; 56];
			let mut line = Text::new(&mut line_buf);
			line.bytes(b"SetTimeZoneInformation failed, error ");
			line.number(GetLastError(), 1);
			log(LOG_WARN, line.done());
			return Status::Refused.raw();
		}
		refresh_taskbar_clock();
		if !HAVE_LAST || LAST_BIAS != bias {
			HAVE_LAST = true;
			LAST_BIAS = bias;
			let mut line_buf = [0u8; 56];
			let mut line = Text::new(&mut line_buf);
			line.bytes(b"time zone bias ");
			signed(&mut line, bias);
			line.bytes(b" minutes");
			log(LOG_INFO, line.done());
		}
		Status::Ok.raw()
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// The module's two exports and its table
// ---------------------------------------------------------------------------------------------------------------------------

unsafe extern "C" fn start(host: *const HostV1) -> u32 {
	if host.is_null() || ((*host).size as usize) < core::mem::size_of::<HostV1>() {
		return Status::Corrupt.raw();
	}
	HOST = host;
	chan::on_start()
}

unsafe extern "C" fn message(body: *const u8, len: u32) -> u32 {
	if body.is_null() || len > 4096 {
		return Status::Corrupt.raw();
	}
	chan::message(core::slice::from_raw_parts(body, len as usize))
}

unsafe extern "C" fn stop() {
	chan::on_stop();
	HOST = core::ptr::null();
}

#[cfg(feature = "log")]
unsafe extern "C" fn tick(_now_ms: u32) -> u32 {
	chan::tick();
	Status::Ok.raw()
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
		abi_major: ABI_MAJOR,
		abi_minor: ABI_MINOR,
		build_id: BUILD,
		version: 1,
		..ChanInfoV1::empty()
	};
	out.name = padded(chan::NAME);
	out.features = padded(chan::features());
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
		size: core::mem::size_of::<ChanTableV1>() as u32,
		start: Some(start),
		message: Some(message),
		window: None,
		#[cfg(feature = "log")]
		tick: Some(tick),
		#[cfg(not(feature = "log"))]
		tick: None,
		stop: Some(stop),
		// Nothing here depends on the page's switches: `sys`, `power` and `log` answer a page that asks and say nothing otherwise.
		link: None,
	};
	host.table = core::ptr::addr_of!(TABLE) as usize as u32;
	host.table_len = TABLE.size;
	Status::Ok.raw()
}

// The channel-module interface: the one definition of what crosses between HOSTLINK.EXE and the DLLs it loads.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The contract between the Windows guest helper and a channel module (GUEST-3, WIN-4).
//!
//! A **channel module** is a DLL beside `HOSTLINK.EXE` (`HLAUDIO.DLL`, `HLSYS.DLL`) that serves one channel of the host link. The helper
//! owns COM1 and the credit account; a module never touches the port. It receives the page's messages on its channel, answers through
//! the helper, and sees the window messages and the clock the helper passes on.
//!
//! **Two exports, by name, cdecl, undecorated** ([`INFO_EXPORT`], [`START_EXPORT`]), found with `GetProcAddress`:
//!
//! 1. `HostLinkModuleInfo(info: *mut ChanInfoV1) -> u32` fills what the module is: its channel, the channel's version, its features, the
//!    build it came from. The caller sets `size` first; the module refuses a struct shorter than its own.
//! 2. `HostLinkModuleStart(start: *mut ChanStartV1) -> u32` checks the host from the module's side and leaves a [`ChanTableV1`] in
//!    `start.table`. The helper then calls `table.start(host)` with a [`HostV1`], and `message`, `window` and `tick` until `stop`.
//!
//! **What crosses.** `#[repr(C)]` structs of `u16`, `u32`, byte arrays and function pointers; every function is `extern "C"` (cdecl, the
//! caller cleans the stack). Statuses are `u32`, never a Rust enum, so a module cannot hand the helper an invalid value: the helper turns the
//! number into a [`Status`] with [`Status::from_raw`]. A message is the link's own **body**: `op=…` line, `key=value` lines, an empty line,
//! then data (SPEC.md "Body"), so a module can read it with `host_link_wire::Body` and write one with `BodyWriter`.
//!
//! **Who owns memory.** Whoever passes a pointer, for the length of the call: a module copies what it keeps and allocates nothing (its
//! working memory is its own `.bss`). Calls arrive on the helper's one thread; a module starts no thread.
//!
//! **Versions.** [`ABI_MAJOR`] changes when a layout or an operation changes incompatibly, and the helper refuses another major.
//! [`ABI_MINOR`] grows when something is added at the end of a struct or a table, which is why each starts with its own `size`. A *release*
//! build also requires the module's build id to equal its own; a development build (dirty bit set) accepts another and says so.
//!
//! The crate is `no_std`, allocates nothing, uses no floats and never panics on any input.

#![no_std]
#![forbid(unsafe_code)]
#![deny(
	clippy::unwrap_used,
	clippy::expect_used,
	clippy::panic,
	clippy::indexing_slicing,
	clippy::float_arithmetic
)]

use core::mem::size_of;

/// The interface's major version. The helper refuses a module with another major, and the module a host with another.
pub const ABI_MAJOR: u16 = 1;
/// The interface's minor version. A newer minor is accepted; only what the receiver knows is used.
pub const ABI_MINOR: u16 = 1;

/// The extension of a module file, with the dot. Stems are `HLAUDIO`, `HLSYS` and so on; never a version digit.
pub const EXTENSION: &str = ".DLL";
/// The name a module exports `info(*mut ChanInfoV1) -> u32` under.
pub const INFO_EXPORT: &str = "HostLinkModuleInfo";
/// The name a module exports `start(*mut ChanStartV1) -> u32` under: it leaves its [`ChanTableV1`] in `table`.
pub const START_EXPORT: &str = "HostLinkModuleStart";

/// The longest channel name, with room for the zero that ends a shorter one (the link's own limit is 16 letters; a 16-letter name fills
/// the array and needs none).
pub const NAME_LEN: usize = 16;
/// The room for a module's feature tokens: a comma list, zero-padded.
pub const FEATURES_LEN: usize = 64;

// ---------------------------------------------------------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------------------------------------------------------

/// The numbers a module call or a loader answers. Zero is success; a function that crosses the boundary returns the `u32`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
	/// The call finished. For `window`, the message was handled.
	Ok = 0,
	/// The request was understood and declined: the page did not list the channel, there is no session, the caller may not.
	Refused = 1,
	/// A second module claims a channel that is already served.
	Busy = 2,
	/// Not understood: an `op` the module does not know, or a window message it does not handle.
	Unsupported = 3,
	/// A struct or a body is malformed, or shorter than it says.
	Corrupt = 4,
	/// The message or the queue is past a limit.
	TooLarge = 5,
	/// The module failed inside. It is unusable until reloaded.
	Internal = 6,
	/// The module file is absent or could not be read. Never raised by a module; a loader's answer.
	Missing = 7,
	/// The module is from another interface major, another build, or is not a module image. A loader's answer too.
	Version = 8,
	/// The loader could not get the memory to load the module. A loader's answer.
	NoMemory = 9,
}

impl Status {
	/// The number that crosses the boundary.
	pub const fn raw(self) -> u32 {
		self as u32
	}

	/// The status for a number from the other side. A number this version does not know is [`Status::Internal`]: it never panics and
	/// never reads as success.
	pub const fn from_raw(raw: u32) -> Status {
		match raw {
			0 => Status::Ok,
			1 => Status::Refused,
			2 => Status::Busy,
			3 => Status::Unsupported,
			4 => Status::Corrupt,
			5 => Status::TooLarge,
			7 => Status::Missing,
			8 => Status::Version,
			9 => Status::NoMemory,
			_ => Status::Internal,
		}
	}

	/// A short name for the log.
	pub const fn name(self) -> &'static str {
		match self {
			Status::Ok => "OK",
			Status::Refused => "REFUSED",
			Status::Busy => "BUSY",
			Status::Unsupported => "UNSUPPORTED",
			Status::Corrupt => "CORRUPT",
			Status::TooLarge => "TOO_LARGE",
			Status::Internal => "INTERNAL",
			Status::Missing => "MISSING",
			Status::Version => "VERSION",
			Status::NoMemory => "NOMEMORY",
		}
	}
}

// ---------------------------------------------------------------------------------------------------------------------------
// Structs
// ---------------------------------------------------------------------------------------------------------------------------

/// What a module says about itself: filled by `HostLinkModuleInfo`. 96 bytes, with no padding the layout hides.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChanInfoV1 {
	/// `size_of::<ChanInfoV1>()` of the module's own version, so a newer module may add fields at the end. The helper sets it before the
	/// call (a module refuses a shorter struct) and refuses an answer below its own.
	pub size: u16,
	/// The module's [`ABI_MAJOR`].
	pub abi_major: u16,
	/// The module's [`ABI_MINOR`].
	pub abi_minor: u16,
	/// Zero.
	pub reserved: u16,
	/// The build the helper and the module were made from, see [`build_id`]. A release build requires equality.
	pub build_id: u32,
	/// The channel the module serves, lowercase letters, zero-padded (`sys`). It must be a channel the helper lets a module serve.
	pub name: [u8; NAME_LEN],
	/// The channel's version: 1 for the bare name, N for `name.N` (SPEC.md "Capabilities").
	pub version: u16,
	/// The module's features as a comma list of whole tokens of this channel (`sys-cpu`), zero-padded; empty for none.
	pub features: [u8; FEATURES_LEN],
	/// Zero.
	pub reserved2: u16,
}

impl ChanInfoV1 {
	/// An empty answer with `size` set, which is what the helper passes in.
	pub const fn empty() -> ChanInfoV1 {
		ChanInfoV1 {
			size: size_of::<ChanInfoV1>() as u16,
			abi_major: 0,
			abi_minor: 0,
			reserved: 0,
			build_id: 0,
			name: [0; NAME_LEN],
			version: 0,
			features: [0; FEATURES_LEN],
			reserved2: 0,
		}
	}

	/// The channel name without its padding.
	pub fn name_bytes(&self) -> &[u8] {
		until_zero(&self.name)
	}

	/// The feature list without its padding.
	pub fn features_bytes(&self) -> &[u8] {
		until_zero(&self.features)
	}
}

/// The bytes before the first zero (all of them when there is none).
pub fn until_zero(bytes: &[u8]) -> &[u8] {
	let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
	bytes.get(..end).unwrap_or(&[])
}

/// A zero-padded array holding `text`, cut at the array's length. For a module's `const`.
pub const fn padded<const N: usize>(text: &[u8]) -> [u8; N] {
	let mut out = [0u8; N];
	let mut at = 0;
	while at < N && at < text.len() {
		// The loop's bounds are the indexes' bounds.
		#[allow(clippy::indexing_slicing)]
		{
			out[at] = text[at];
		}
		at += 1;
	}
	out
}

/// What the helper gives `HostLinkModuleStart`, and what the module gives back: the host's version and build in, the module's table
/// out. The helper sets every field but `table` and `table_len`; the module sets those two before it returns zero. 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChanStartV1 {
	/// `size_of::<ChanStartV1>()` of the helper's version.
	pub size: u16,
	/// The helper's [`ABI_MAJOR`]. A module that does not know this major refuses to start.
	pub abi_major: u16,
	/// The helper's [`ABI_MINOR`].
	pub abi_minor: u16,
	/// Zero.
	pub reserved: u16,
	/// The helper's build id.
	pub build_id: u32,
	/// Out: the flat address of the module's [`ChanTableV1`], in its own image.
	pub table: u32,
	/// Out: the table's length in bytes.
	pub table_len: u32,
}

impl ChanStartV1 {
	/// What the helper passes in, for a helper built as `build_id`.
	pub const fn new(build_id: u32) -> ChanStartV1 {
		ChanStartV1 {
			size: size_of::<ChanStartV1>() as u16,
			abi_major: ABI_MAJOR,
			abi_minor: ABI_MINOR,
			reserved: 0,
			build_id,
			table: 0,
			table_len: 0,
		}
	}
}

/// `start(host) -> status`: the module keeps `host` (it lives until `stop`) and gets ready. Anything but zero refuses the module, which is
/// then stopped never and freed.
pub type StartFn = unsafe extern "C" fn(host: *const HostV1) -> u32;
/// `message(body, len) -> status`: a message from the page on the module's channel, as a body (`op=…`, fields, empty line, data) of `len`
/// bytes valid for this call. [`Status::Unsupported`] answers the page `code=unknown`, [`Status::Corrupt`] `malformed`,
/// [`Status::TooLarge`] `too-large`, anything else but [`Status::Ok`] `refused`.
pub type MessageFn = unsafe extern "C" fn(body: *const u8, len: u32) -> u32;
/// `window(msg, wparam, lparam) -> status`: a window message the helper's window got and does not handle itself (a `CALLBACK_WINDOW`
/// mixer callback such as `MM_MIXM_CONTROL_CHANGE`, a `WM_APP` message). [`Status::Ok`] means handled.
pub type WindowFn = unsafe extern "C" fn(msg: u32, wparam: u32, lparam: u32) -> u32;
/// `tick(now_ms) -> status`: the helper's loop passes at least once a second, and sooner when anything happens. `now_ms` is
/// `GetTickCount()`; it wraps after 49.7 days, so compare differences.
pub type TickFn = unsafe extern "C" fn(now_ms: u32) -> u32;
/// `stop()`: the helper is ending (or the module is being let go). The module releases what it holds; the call is made once.
pub type StopFn = unsafe extern "C" fn();

/// `link(state, caps, len) -> status`: the page's side of the link changed. `state` is [`LINK_UP`] with the page's `caps` (as it wrote them,
/// `len` bytes valid for this call) each time its `hello` arrives, so a module hears a page that turned its channel off and on again, or
/// [`LINK_DOWN`] with no caps when the page said `bye` or the link ended. The status is ignored. Added in ABI minor 1: the helper calls it
/// only when the table's `size` covers the entry, so a module built before it keeps loading.
pub type LinkFn = unsafe extern "C" fn(state: u32, caps: *const u8, len: u32) -> u32;

/// `link`'s `state` for a page that has said hello.
pub const LINK_UP: u32 = 1;
/// `link`'s `state` for a page that is gone.
pub const LINK_DOWN: u32 = 0;

/// What the module offers the helper. Each entry is a function pointer into the module's own image, so the table sits in writable memory
/// the module fills at `HostLinkModuleStart`. Adding an entry at the end is a minor change; the helper reads `size` and calls only what
/// is inside it (so a table of [`TABLE_SIZE_BASE`] bytes, from before `link`, is whole).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChanTableV1 {
	/// `size_of::<ChanTableV1>()` of the module's version.
	pub size: u32,
	/// See [`StartFn`].
	pub start: Option<StartFn>,
	/// See [`MessageFn`].
	pub message: Option<MessageFn>,
	/// See [`WindowFn`].
	pub window: Option<WindowFn>,
	/// See [`TickFn`].
	pub tick: Option<TickFn>,
	/// See [`StopFn`].
	pub stop: Option<StopFn>,
	/// See [`LinkFn`]. Present when `size` is at least [`TABLE_SIZE_LINK`].
	pub link: Option<LinkFn>,
}

/// The table's length before `link` was added: a size, then five pointers.
pub const TABLE_SIZE_BASE: usize = core::mem::offset_of!(ChanTableV1, link);
/// The table's length with `link`: what a module of ABI minor 1 declares and the helper needs to call it.
pub const TABLE_SIZE_LINK: usize = size_of::<ChanTableV1>();

impl ChanTableV1 {
	/// Whether a table declaring `size` bytes holds the `link` entry.
	pub const fn has_link(size: u32) -> bool {
		size as usize >= TABLE_SIZE_LINK
	}

	/// A table with no entries and `size` set.
	pub const EMPTY: ChanTableV1 = ChanTableV1 {
		size: size_of::<ChanTableV1>() as u32,
		start: None,
		message: None,
		window: None,
		tick: None,
		stop: None,
		link: None,
	};
}

/// `send(channel, channel_len, body, body_len) -> status`: queues a message on the module's channel for the page. [`Status::Refused`]
/// when there is no session or the page did not list the channel (HL-16), [`Status::Corrupt`] for a body that is not one,
/// [`Status::TooLarge`] when the helper's queue cannot take it now.
pub type SendFn = unsafe extern "C" fn(
	channel: *const u8,
	channel_len: u32,
	body: *const u8,
	body_len: u32,
) -> u32;
/// `log(level, text, len)`: a line for the page's log (`log line`, `src=hostlink`), kept until a page that listed `log` is there.
pub type LogFn = unsafe extern "C" fn(level: u32, text: *const u8, len: u32);
/// `now_ms() -> u32`: `GetTickCount()`.
pub type NowFn = unsafe extern "C" fn() -> u32;

/// `log`'s `level` for an error, a warning and information, in the order of the link's `log line` levels.
pub const LOG_ERROR: u32 = 0;
pub const LOG_WARN: u32 = 1;
pub const LOG_INFO: u32 = 2;

/// What the helper offers a module, valid from `start` until `stop`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HostV1 {
	/// `size_of::<HostV1>()` of the helper's version.
	pub size: u32,
	/// See [`SendFn`].
	pub send: Option<SendFn>,
	/// See [`LogFn`].
	pub log: Option<LogFn>,
	/// The helper's hidden window (`HWND`), for `CALLBACK_WINDOW` and `PostMessage`; the messages it does not handle come back to `window`.
	pub hwnd: u32,
	/// See [`NowFn`].
	pub now_ms: Option<NowFn>,
}

// On the Windows 32-bit target the pointers are four bytes and the layouts are the ones the module and the helper both assume; the host
// tests run on 64-bit machines, where the pointers are wider, so the sizes are checked where they apply.
#[cfg(target_pointer_width = "32")]
const _: () = assert!(
	size_of::<ChanTableV1>() == 28
		&& TABLE_SIZE_BASE == 24
		&& size_of::<HostV1>() == 20
		&& size_of::<Option<StartFn>>() == 4
);
const _: () = assert!(size_of::<ChanInfoV1>() == 96 && size_of::<ChanStartV1>() == 20);

// ---------------------------------------------------------------------------------------------------------------------------
// Builds and the compatibility check
// ---------------------------------------------------------------------------------------------------------------------------

/// The bit set in a build id when the tree it came from had uncommitted changes.
pub const BUILD_DIRTY: u32 = 0x8000_0000;

/// A build id: the first eight hex digits of the commit (the 32 bits `commit`, with the top bit cleared) and the dirty flag in the top bit.
pub const fn build_id(commit: u32, dirty: bool) -> u32 {
	(commit & !BUILD_DIRTY) | if dirty { BUILD_DIRTY } else { 0 }
}

/// Whether a build id says its tree was dirty.
pub const fn is_dirty(build: u32) -> bool {
	build & BUILD_DIRTY != 0
}

/// How strictly the helper checks its modules (and a module its helper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
	/// A shipped build: only its own build id is accepted.
	Release,
	/// A build under development: another build id is accepted and reported, so one side can be rebuilt alone.
	Development,
}

/// What a [`ChanInfoV1`] or a [`ChanStartV1`] is accepted as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
	/// The other side is from another build: a development build accepted it and the loader should log the two ids.
	pub other_build: bool,
	/// The other side's minor version is higher: only what this side knows is used.
	pub newer_minor: bool,
}

/// Checks what a module says about itself against the helper's own build. Refusals, in order: a `size` below [`ChanInfoV1`]'s own is
/// [`Status::Corrupt`]; another `abi_major` is [`Status::Version`]; in a [`Policy::Release`] build another build id is
/// [`Status::Version`]. Never panics, whatever the fields hold.
pub fn check_info(info: &ChanInfoV1, host_build: u32, policy: Policy) -> Result<Accepted, Status> {
	check_sides(
		usize::from(info.size),
		size_of::<ChanInfoV1>(),
		info.abi_major,
		info.abi_minor,
		info.build_id,
		host_build,
		policy,
	)
}

/// The same check from the module's side, for `HostLinkModuleStart`: the [`ChanStartV1`] the helper built, against the module's own build.
pub fn check_start(
	start: &ChanStartV1,
	own_build: u32,
	policy: Policy,
) -> Result<Accepted, Status> {
	check_sides(
		usize::from(start.size),
		size_of::<ChanStartV1>(),
		start.abi_major,
		start.abi_minor,
		start.build_id,
		own_build,
		policy,
	)
}

fn check_sides(
	declared: usize,
	known: usize,
	major: u16,
	minor: u16,
	theirs: u32,
	ours: u32,
	policy: Policy,
) -> Result<Accepted, Status> {
	if declared < known {
		return Err(Status::Corrupt);
	}
	if major != ABI_MAJOR {
		return Err(Status::Version);
	}
	let other_build = theirs != ours;
	if other_build && policy == Policy::Release {
		return Err(Status::Version);
	}
	Ok(Accepted {
		other_build,
		newer_minor: minor > ABI_MINOR,
	})
}

// The ReactOS demo's link helper without its Win32 calls: the clipboard bridge between the guest and the page, as a state machine over the host link.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// `helpers/win32/hostlink` (HOSTLINK.EXE) owns the port, the window and the clipboard; this crate owns everything that decides what to say: the
// handshake, the credit after each packet, the clipboard's offers (once per change, never for the helper's own writes), the parts of a `set`
// gathered before the clipboard is touched, and the packets of a big message sent one at a time between reads. The two seams, `Port` and
// `Clipboard`, are what the shell implements and the tests fake. Nothing here allocates, and every buffer is the caller's.

#![no_std]
#![forbid(unsafe_code)]
#![cfg_attr(
	not(test),
	deny(
		clippy::unwrap_used,
		clippy::expect_used,
		clippy::panic,
		clippy::indexing_slicing
	)
)]

#[cfg(test)]
extern crate std;

pub mod broker;
pub mod caps;
pub mod modules;
pub mod text;
pub mod time;

use broker::{parse_channels, Broker};
use caps::{CapsBuf, PageCaps};
use host_link_wire::{
	encode_message, encode_packet, Body, BodyWriter, Channel, ErrorCode, Event, Mux, Output,
	Parser, MAX_PAYLOAD, PROTO,
};
use hostlink_modabi::{Status, LINK_DOWN, LINK_UP};
use modules::{module_channel, Modules, Refusal};

/// The name `hello` gives the helper.
pub const APP: &str = "HOSTLINK/0.1.0";
/// The page may have this many frame bytes in flight: one longest packet (header and payload) with a little room, so a second full packet
/// waits for the credit. Specified in SPEC.md; v86's UART stops taking bytes when it holds more (WP-HOST-1).
pub const WINDOW: u32 = 4_352;
/// Text and rich text of at most this many bytes follow an offer at once; anything else waits for the page's `get`.
pub const TEXT_AUTO_MAX: usize = 256 * 1024;
pub const RTF_AUTO_MAX: usize = 1024 * 1024;
/// The per-format limits (SPEC.md): the helper refuses more.
pub const TEXT_MAX: usize = 1024 * 1024;
pub const RTF_MAX: usize = 4 * 1024 * 1024;
pub const DIB_MAX: usize = 4 * 1024 * 1024;
/// Room for a body's lines in front of the data.
pub const BODY_HEAD: usize = 512;
/// What the clipboard's changes settle for before one offer is made (an application's several `SetClipboardData` calls make one).
pub const DEBOUNCE_MS: u32 = 30;
/// A `set` whose parts stop coming is dropped after this long.
pub const SET_TIMEOUT_MS: u32 = 15_000;
/// A half-read frame with nothing more coming is given up after this long (the page restarted mid-packet).
pub const PARTIAL_MS: u32 = 1_500;
/// While a `set` is being received the helper sends an empty `credit` this often: a write makes the serial driver look at what it has not read.
pub const KEEPALIVE_MS: u32 = 500;
/// Until a page has said hello, the helper says it again after this long, at most `HELLO_RETRIES` times. The page's first answer can be lost in
/// the guest's serial driver (a receive interrupt that arrives with the transmit-empty one the helper's own write raised, SPEC.md "Before the
/// helper is up"); a fresh transmission raises a fresh interrupt, which reads what is waiting.
pub const HELLO_RETRY_MS: u32 = 1_000;
pub const HELLO_RETRIES: u8 = 5;
/// The room for small messages (hello, credit, offer, ok, errors) waiting to be written ahead of any data.
const URGENT: usize = 1_536;
const JOBS: usize = 8;
/// The most a module's or a tool's message holds once re-encoded (the kit's lanes are 1,024 bytes).
const INNER: usize = 1_152;
/// The room for work waiting for the shell (a message for a module, a copy for a window).
const QUEUE: usize = 3_072;
/// The room for the last `audio devices` and the last `audio mixer` a module sent, which a tool that subscribes later is given (a body is
/// about 100 bytes and its notice 50 more; a longer one is not kept).
const STATE_ROOM: usize = 224;
/// What precedes each queued entry: kind, channel, slots, a pad byte, a u32 and a u16 length.
const ENTRY_HEAD: usize = 10;
/// Lines of the helper's own log kept until a page that listed `log` is there.
const BOOT_LINES: usize = 6;
const BOOT_TEXT: usize = 60;
/// The most a module's `log` line may hold.
const LOG_TEXT_MAX: usize = 256;
/// A packet with its header: the most `encode_packet` writes.
const PACKET_ROOM: usize = MAX_PAYLOAD + 80;

/// The helper's `caps` until its shell says more: the clipboard.
const fn own_caps() -> CapsBuf {
	CapsBuf::from_static(b"clip")
}

/// A clipboard format the link carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
	/// Text as UTF-8 on the link (`CF_UNICODETEXT` in the guest).
	Text,
	/// `Rich Text Format` bytes.
	Rtf,
	/// A packed DIB, as `CF_DIB` holds it.
	Dib,
}

impl Format {
	pub fn name(self) -> &'static str {
		match self {
			Format::Text => "text",
			Format::Rtf => "rtf",
			Format::Dib => "dib",
		}
	}

	pub fn from_name(name: &[u8]) -> Option<Format> {
		match name {
			b"text" => Some(Format::Text),
			b"rtf" => Some(Format::Rtf),
			b"dib" => Some(Format::Dib),
			_ => None,
		}
	}

	pub fn limit(self) -> usize {
		match self {
			Format::Text => TEXT_MAX,
			Format::Rtf => RTF_MAX,
			Format::Dib => DIB_MAX,
		}
	}

	fn bit(self) -> u8 {
		match self {
			Format::Text => 1,
			Format::Rtf => 2,
			Format::Dib => 4,
		}
	}
}

/// Where the helper's bytes go (COM1).
pub trait Port {
	/// Writes every byte; `false` when the port failed.
	fn write(&mut self, bytes: &[u8]) -> bool;
}

/// The guest's clipboard, as the shell can offer it. Each call opens and closes the clipboard itself; none keeps it open.
pub trait Clipboard {
	/// `GetClipboardSequenceNumber`.
	fn sequence(&mut self) -> u32;
	/// The size in bytes the format would have on the link (text as UTF-8), or `None` when the clipboard has none.
	fn size(&mut self, format: Format) -> Option<usize>;
	/// Reads the format into `out` and returns its length, or `None` when it is absent or does not fit.
	fn read(&mut self, format: Format, out: &mut [u8]) -> Option<usize>;
	/// Holds one part of a `set` (converted as the guest needs it) until `commit`. `false` when it cannot.
	fn stage(&mut self, format: Format, data: &[u8]) -> bool;
	/// Puts everything staged on the clipboard (emptying it first) and returns the clipboard's sequence number afterwards, or `None`.
	fn commit(&mut self) -> Option<u32>;
	/// Drops what was staged.
	fn discard(&mut self);
}

/// What the helper has done, for its log and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
	pub offers: u32,
	pub data_messages: u32,
	pub sets: u32,
	pub refusals: u32,
	pub credits: u32,
	pub hellos: u32,
	pub errors_sent: u32,
	pub errors_received: u32,
	/// Small messages that did not fit in the queue and were dropped.
	pub lost: u32,
}

#[derive(Clone, Copy)]
enum Job {
	/// Send the format's `data` message for this clipboard sequence, if the clipboard still has it.
	Data { seq: u32, format: Format },
	/// The page's `get`: the same, with a `refused` when it cannot be done.
	Get { seq: u32, format: Format },
}

struct Sending {
	id: u32,
	len: usize,
	at: usize,
}

struct SetState {
	seq: u32,
	want: u8,
	have: u8,
	since: u32,
}

/// Everything but the parser, the assembler and the big buffer, so an event can use these while it borrows the assembler's message.
struct State {
	urgent: [u8; URGENT],
	urgent_len: usize,
	packet: [u8; PACKET_ROOM],
	jobs: [Option<Job>; JOBS],
	sending: Option<Sending>,
	next_id: u32,
	max: u32,
	/// Bytes taken off the port since the last credit.
	taken: u32,
	/// A packet (not a hello) completed since the last credit.
	packet_done: bool,
	/// The page has said hello: it is listening.
	session: bool,
	clip_paused: bool,
	/// What the page's last `hello` listed. A channel is used only when it is here.
	page: PageCaps,
	/// The helper's own `caps` and `mods`, as its `hello` lists them.
	caps: CapsBuf,
	mods: CapsBuf,
	last_seq: u32,
	/// The clipboard's sequence after the helper's own `set`: a change to it is the helper's own and goes nowhere.
	own_seq: Option<u32>,
	/// Bytes taken off the port whose credit did not fit the small-message queue (a burst of packets read before one write): sent as one credit
	/// at the next `pump`, so the page's window never closes for good.
	credit_owed: u32,
	/// When the next empty `credit` is due while a `set` is in progress.
	keepalive_at: u32,
	/// The time of the last call that carried one (the broker's answers say how long ago the clipboard last moved).
	now: u32,
	/// The last offer made and the last `set` written: when, and how many bytes of text each held.
	last_offer: Option<(u32, u32)>,
	last_set: Option<(u32, u32)>,
	set_text: u32,
	/// A tool asked for the clipboard to be offered again, whatever it holds and whether it changed.
	resend: bool,
	debounce: Option<u32>,
	set: Option<SetState>,
	last_rx: u32,
	failed: bool,
	reset_mux: bool,
	counters: Counters,
	modules: Modules,
	broker: Broker,
	/// The page's `caps` as it wrote them, for `op=link`.
	page_text: CapsBuf,
	/// The last `audio devices` and `audio mixer` body a module sent (whether or not the page could take it), and their lengths.
	last: [[u8; STATE_ROOM]; 2],
	last_len: [u8; 2],
	queue: [u8; QUEUE],
	q_head: usize,
	q_len: usize,
	boot: BootLog,
	/// When the helper last said hello with no session, and how many times it has repeated itself.
	hello_at: Option<u32>,
	hello_retries: u8,
}

/// What the shell does next, taken from the helper's queue with [`Helper::next_task`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
	/// Hand the body to the module that serves `channel`; `id` is the page's message id.
	Module,
	/// Send the body to the windows in `slots` (bit N is the broker's slot N) as `WM_COPYDATA` with `dwData` `NOTICE`.
	Windows,
	/// Send the body to the one window `id`, which may not be subscribed (a reply to a request).
	Window,
	/// Tell every loaded module the link changed: `id` is [`hostlink_modabi::LINK_UP`] or `LINK_DOWN` and the body is the page's `caps`
	/// as it wrote them (empty when down). A module that has no `link` entry is skipped.
	Link,
}

/// A piece of work for the shell. The body was copied to the buffer `next_task` was given, `len` bytes of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
	pub kind: TaskKind,
	pub channel: Channel,
	pub id: u32,
	pub slots: u8,
	pub len: usize,
}

/// Lines of the helper's log written before a session: kept (a few) until the page that listed `log` says hello.
struct BootLog {
	text: [[u8; BOOT_TEXT]; BOOT_LINES],
	len: [u8; BOOT_LINES],
	level: [u8; BOOT_LINES],
	count: usize,
}

/// The helper's state over caller-owned buffers: the parser's 4,096-byte payload buffer, a buffer for each channel's reassembly and one for
/// the message being sent.
pub struct Helper<'a> {
	parser: Parser<'a>,
	mux: Mux<'a>,
	tx: &'a mut [u8],
	st: State,
}

/// The buffers a `Helper` borrows. `lanes` are in the order of `Channel::index` (ctl, clip, file, time, display): only the clip lane needs to
/// be large, and a message too big for its lane is refused with `too-large`.
pub struct Buffers<'a> {
	pub payload: &'a mut [u8],
	pub lanes: [&'a mut [u8]; 5],
	pub tx: &'a mut [u8],
}

impl<'a> Helper<'a> {
	/// `max` is the largest message the helper accepts (named in `hello`; it should be the clip lane's size).
	pub fn new(buffers: Buffers<'a>, max: u32) -> Helper<'a> {
		let mux = Mux::new(buffers.lanes, max as usize);
		Helper::assemble(buffers.payload, mux, buffers.tx, max)
	}

	/// As `new`, with a buffer for each of the kit's channels too (`audio`, `power`, `sys`, `log`, `pointer`, in that order), so a module can
	/// serve one: without them those channels are answered `unknown` (HL-18).
	pub fn with_kit_lanes(buffers: Buffers<'a>, kit: [&'a mut [u8]; 5], max: u32) -> Helper<'a> {
		let [a, b, c, d, e] = buffers.lanes;
		let [f, g, h, i, j] = kit;
		let mux = Mux::with_lanes([a, b, c, d, e, f, g, h, i, j], max as usize);
		Helper::assemble(buffers.payload, mux, buffers.tx, max)
	}

	fn assemble(payload: &'a mut [u8], mux: Mux<'a>, tx: &'a mut [u8], max: u32) -> Helper<'a> {
		Helper {
			parser: Parser::new(payload),
			mux,
			tx,
			st: State {
				urgent: [0; URGENT],
				urgent_len: 0,
				packet: [0; PACKET_ROOM],
				jobs: [None; JOBS],
				sending: None,
				next_id: 0,
				max,
				taken: 0,
				packet_done: false,
				session: false,
				clip_paused: false,
				page: PageCaps::NONE,
				caps: own_caps(),
				mods: CapsBuf::new(),
				last_seq: 0,
				own_seq: None,
				credit_owed: 0,
				keepalive_at: 0,
				now: 0,
				last_offer: None,
				last_set: None,
				set_text: 0,
				resend: false,
				debounce: None,
				set: None,
				last_rx: 0,
				failed: false,
				reset_mux: false,
				modules: Modules::new(),
				broker: Broker::new(),
				page_text: CapsBuf::new(),
				last: [[0; STATE_ROOM]; 2],
				last_len: [0; 2],
				queue: [0; QUEUE],
				q_head: 0,
				q_len: 0,
				hello_at: None,
				hello_retries: 0,
				boot: BootLog {
					text: [[0; BOOT_TEXT]; BOOT_LINES],
					len: [0; BOOT_LINES],
					level: [0; BOOT_LINES],
					count: 0,
				},
				counters: Counters {
					offers: 0,
					data_messages: 0,
					sets: 0,
					refusals: 0,
					credits: 0,
					hellos: 0,
					errors_sent: 0,
					errors_received: 0,
					lost: 0,
				},
			},
		}
	}

	/// Starts a session: remembers the clipboard as it is (what was there before is not offered) and queues the helper's `hello`.
	pub fn start<C: Clipboard>(&mut self, clip: &mut C) {
		self.st.last_seq = clip.sequence();
		self.st.queue_hello();
	}

	/// Sets the tokens the helper's `hello` lists (the default is `clip`) and, when a session is open, says so at once with a new `hello`.
	pub fn set_caps(&mut self, caps: CapsBuf) {
		self.st.caps = caps;
		if self.st.session {
			self.st.queue_hello();
		}
	}

	/// Sets the loaded channel modules (`HLAUDIO/0.1.0,...`) `hello` lists in `mods`; diagnostics only.
	pub fn set_mods(&mut self, mods: CapsBuf) {
		self.st.mods = mods;
	}

	/// Takes a loaded module: its channel and features join the helper's `caps`, its file joins `mods`, and an open session hears it at
	/// once. Nothing changes when it is refused; the shell then frees the module and logs [`Refusal::text`].
	pub fn add_module(
		&mut self,
		stem: &[u8],
		name: &[u8],
		version: u16,
		features: &[u8],
	) -> Result<Channel, Refusal> {
		let channel = self.st.modules.add(stem, name, version, features)?;
		self.st.caps = self.st.modules.caps();
		self.st.mods = self.st.modules.mods();
		if self.st.session {
			self.st.queue_hello();
		}
		Ok(channel)
	}

	/// Whether a loaded module serves the channel.
	pub fn module_serves(&self, channel: Channel) -> bool {
		self.st.modules.owns(channel)
	}

	/// A module sends `body` on `channel` (HostV1.send). [`Status::Refused`] unless a module serves the channel, a session is open and the
	/// page listed it (HL-16); [`Status::Corrupt`] for bytes that are not a body; [`Status::TooLarge`] when the queue cannot take it now.
	pub fn module_send(&mut self, channel: &[u8], body: &[u8]) -> Status {
		let channel = Channel::from_name(channel);
		if !self.st.modules.owns(channel) {
			return Status::Refused;
		}
		// The card's state (`audio devices`, `audio mixer`) is kept for a tool that subscribes later and shown to the tools even when the page
		// is not listening.
		let keep = if channel == Channel::Audio {
			if body.starts_with(b"op=devices\n") {
				Some(0)
			} else if body.starts_with(b"op=mixer\n") {
				Some(1)
			} else {
				None
			}
		} else {
			None
		};
		let slots = self.st.broker.slots_for(channel);
		if !self.st.session || !self.st.page.has_channel(channel, 1) {
			if keep.is_some() {
				self.st.tap_slots(channel, b"out", body, slots, keep);
			}
			return Status::Refused;
		}
		if Body::parse(body).is_err() {
			return Status::Corrupt;
		}
		if !self.st.queue_small(channel, body) {
			return Status::TooLarge;
		}
		self.st.tap_slots(channel, b"out", body, slots, keep);
		Status::Ok
	}

	/// What a module answered to the page's message `id`: anything but [`Status::Ok`] is the page's error reply.
	pub fn module_result(&mut self, id: u32, status: Status) {
		let code = match status {
			Status::Ok => return,
			Status::Unsupported => ErrorCode::Unknown,
			Status::Corrupt => ErrorCode::Malformed,
			Status::TooLarge => ErrorCode::TooLarge,
			_ => ErrorCode::Refused,
		};
		self.st.queue_error(code, id);
	}

	/// The helper is ending (`/quit`, a logoff): queues `bye` for the page, which then shows the link as closed instead of waiting for a
	/// `hello` that will not come. The shell pumps once more before it closes the port. The session ends with it: nothing more is sent.
	pub fn bye(&mut self) {
		if !self.st.session {
			return;
		}
		let mut scratch = [0u8; 16];
		if let Some(body) = compose(&mut scratch, b"bye", &[], &[]) {
			self.st.queue_small(Channel::Ctl, body);
		}
		self.st.session = false;
	}

	/// A line for the page's log (`level` 0 error, 1 warning, 2 information). Sent at once when a page that listed `log` is here; before
	/// any page a few lines are kept for it; otherwise dropped.
	pub fn log(&mut self, level: u32, text: &[u8]) {
		self.st.log_line(
			level,
			text.get(..text.len().min(LOG_TEXT_MAX)).unwrap_or(&[]),
		);
	}

	/// The next piece of work for the shell, its body copied into `out`. `None` when the queue is empty.
	pub fn next_task(&mut self, out: &mut [u8]) -> Option<Task> {
		self.st.next_task(out)
	}

	/// The window in a broker slot, or 0.
	pub fn subscriber(&self, slot: usize) -> u32 {
		self.st.broker.window(slot)
	}

	/// Takes a window off the broker (it is gone).
	pub fn drop_subscriber(&mut self, window: u32) {
		self.st.broker.unsubscribe(window);
	}

	/// A notice to the window was not taken in time: it is dropped on the third miss in a row ([`broker::MAX_STRIKES`]). Whether it was.
	pub fn subscriber_missed(&mut self, window: u32) -> bool {
		self.st.broker.strike(window)
	}

	/// A notice to the window was taken: its run of misses ends.
	pub fn subscriber_took(&mut self, window: u32) {
		self.st.broker.taken(window);
	}

	/// How many windows are subscribed.
	pub fn subscribers(&self) -> usize {
		self.st.broker.count()
	}

	/// A request from a tool's window: `from` is the window (the `WM_COPYDATA` sender), `bytes` the data (a body). `alive` says whether a
	/// window still exists; windows that are gone are dropped first. The answers are queued for `next_task`.
	pub fn broker_request<F: Fn(u32) -> bool>(&mut self, from: u32, bytes: &[u8], alive: F) {
		self.st.broker_request(from, bytes, alive);
	}

	/// What the page's last `hello` listed.
	pub fn page_caps(&self) -> PageCaps {
		self.st.page
	}

	pub fn counters(&self) -> Counters {
		self.st.counters
	}

	/// Whether the page has said hello (and not said bye).
	pub fn session(&self) -> bool {
		self.st.session
	}

	/// Whether something is waiting to be written: the caller should `pump` before it waits again.
	pub fn busy(&self) -> bool {
		self.st.urgent_len > 0
			|| self.st.credit_owed > 0
			|| self.st.sending.is_some()
			|| self.st.jobs.iter().any(Option::is_some)
	}

	/// Whether the port failed on a write; the caller should close it.
	pub fn failed(&self) -> bool {
		self.st.failed
	}

	/// Milliseconds until the helper next has work that is not input (the clipboard settling, a `set` going stale, a partial frame being
	/// given up), or `None`.
	pub fn next_due(&self, now: u32) -> Option<u32> {
		let mut due: Option<u32> = None;
		let mut consider = |at: u32| {
			let wait = at.wrapping_sub(now) as i32;
			let wait = if wait < 0 { 0 } else { wait as u32 };
			due = Some(due.map_or(wait, |d| d.min(wait)));
		};
		if let Some(at) = self.st.debounce {
			consider(at);
		}
		if let Some(set) = &self.st.set {
			consider(set.since.wrapping_add(SET_TIMEOUT_MS));
			consider(self.st.keepalive_at);
		}
		if self.st.taken > 0 {
			consider(self.st.last_rx.wrapping_add(PARTIAL_MS));
		}
		if let (false, Some(at), true) = (
			self.st.session,
			self.st.hello_at,
			self.st.hello_retries < HELLO_RETRIES,
		) {
			consider(at.wrapping_add(HELLO_RETRY_MS));
		}
		due
	}

	/// The clipboard changed (`WM_DRAWCLIPBOARD`, any number of times for one copy): the offer is made once it has been quiet for a moment.
	pub fn on_clipboard_change(&mut self, now: u32) {
		if self.st.debounce.is_none() {
			self.st.debounce = Some(now.wrapping_add(DEBOUNCE_MS));
		}
	}

	/// Bytes from the port, in any split.
	pub fn on_bytes<C: Clipboard>(&mut self, bytes: &[u8], clip: &mut C, now: u32) {
		let Helper {
			parser, mux, st, ..
		} = self;
		st.last_rx = now;
		st.now = now;
		st.taken = st.taken.saturating_add(bytes.len() as u32);
		parser.feed(bytes, |event| st.event(mux, clip, event, now));
		if st.reset_mux {
			// A new session: half-built messages from the page that went away are not finished by the next one.
			st.reset_mux = false;
			mux.reset();
		}
		if st.packet_done {
			st.packet_done = false;
			let n = st.taken;
			st.taken = 0;
			st.queue_credit(n);
		}
	}

	/// Timed work: a settled clipboard change becomes an offer, a stale `set` is dropped, a half-read frame is given up.
	pub fn tick<C: Clipboard>(&mut self, clip: &mut C, now: u32) {
		let Helper { parser, st, .. } = self;
		st.now = now;
		if st.resend {
			st.resend = false;
			st.settle(clip, true);
		}
		if !st.session && st.hello_retries < HELLO_RETRIES {
			match st.hello_at {
				None => st.hello_at = Some(now),
				Some(at) if now.wrapping_sub(at) >= HELLO_RETRY_MS => {
					st.hello_at = Some(now);
					st.hello_retries += 1;
					st.queue_hello();
				}
				Some(_) => {}
			}
		}
		if let Some(at) = st.debounce {
			if (now.wrapping_sub(at) as i32) >= 0 {
				st.debounce = None;
				st.settle(clip, false);
			}
		}
		if let Some(set) = &st.set {
			let (seq, since) = (set.seq, set.since);
			if now.wrapping_sub(since) >= SET_TIMEOUT_MS {
				st.set = None;
				clip.discard();
				// The page is waiting for an answer: it is told the parts stopped coming.
				st.queue_clip(b"refused", seq, Some(b"timeout"));
			} else if (now.wrapping_sub(st.keepalive_at) as i32) >= 0 {
				st.keepalive_at = now.wrapping_add(KEEPALIVE_MS);
				st.queue_credit_or_keepalive(0, true);
			}
		}
		if st.taken > 0 && now.wrapping_sub(st.last_rx) >= PARTIAL_MS {
			// What was taken off the port still left the page's window: it is credited, and the page hears the frame did not parse.
			let n = st.taken;
			st.taken = 0;
			parser.reset();
			st.queue_error(ErrorCode::Malformed, 0);
			st.queue_credit(n);
		}
	}

	/// Writes the next piece of what is queued: the small messages first, then one packet of the message being sent. Returns whether more is
	/// waiting. Call it between reads, so the port keeps being read while a big message goes out.
	pub fn pump<P: Port, C: Clipboard>(&mut self, port: &mut P, clip: &mut C) -> bool {
		let Helper { tx, st, .. } = self;
		if st.failed {
			return false;
		}
		if st.credit_owed > 0 && st.urgent_len == 0 {
			st.queue_credit(0);
		}
		if st.urgent_len > 0 {
			let n = st.urgent_len;
			st.urgent_len = 0;
			let ok = st.urgent.get(..n).is_some_and(|bytes| port.write(bytes));
			if !ok {
				st.fail();
				return false;
			}
			return true;
		}
		if st.sending.is_none() && !st.start_next(tx, clip) {
			return st.urgent_len > 0 || st.jobs.iter().any(Option::is_some);
		}
		let Some(sending) = st.sending.as_mut() else {
			return true;
		};
		let take = (sending.len - sending.at).min(MAX_PAYLOAD);
		let more = sending.at + take < sending.len;
		let id = sending.id;
		let from = sending.at;
		let written = match (tx.get(from..from + take), st.packet.as_mut_slice()) {
			(Some(payload), room) => encode_packet(room, Channel::Clip, id, more, payload).ok(),
			_ => None,
		};
		let ok = written.is_some_and(|n| st.packet.get(..n).is_some_and(|bytes| port.write(bytes)));
		if !ok {
			st.fail();
			return false;
		}
		if more {
			if let Some(sending) = st.sending.as_mut() {
				sending.at += take;
			}
			return true;
		}
		st.sending = None;
		st.counters.data_messages += 1;
		st.urgent_len > 0 || st.jobs.iter().any(Option::is_some)
	}
}

/// Writes a body (the `op`, the fields, the data) into `out` and returns what was written.
fn compose<'o>(
	out: &'o mut [u8],
	op: &[u8],
	fields: &[(&[u8], &[u8])],
	data: &[u8],
) -> Option<&'o [u8]> {
	let mut w = BodyWriter::new(&mut *out, op).ok()?;
	for (key, value) in fields {
		w.put(key, value).ok()?;
	}
	let n = w.finish(data).ok()?;
	out.get(..n)
}

/// Writes `body` again into `out` (the codec does not keep the bytes a body came from) and returns what was written.
/// Appends one entry to the shell's queue (`kind` as `TaskKind` numbers it, 0xFF for no channel); a full queue counts the message as lost.
#[allow(clippy::too_many_arguments)]
fn enqueue(
	queue: &mut [u8],
	q_len: &mut usize,
	lost: &mut u32,
	kind: u8,
	channel: u8,
	slots: u8,
	id: u32,
	bytes: &[u8],
) {
	let at = *q_len;
	let end = at + ENTRY_HEAD + bytes.len();
	let Some(room) = queue.get_mut(at..end) else {
		*lost += 1;
		return;
	};
	let [i0, i1, i2, i3] = id.to_le_bytes();
	let [l0, l1] = (bytes.len() as u16).to_le_bytes();
	let (head, rest) = room.split_at_mut(ENTRY_HEAD);
	head.copy_from_slice(&[kind, channel, slots, 0, i0, i1, i2, i3, l0, l1]);
	rest.copy_from_slice(bytes);
	*q_len = end;
}

/// A message wrapped as a broker notice: `op=msg`, the channel, the way it went, and the message as the data.
fn wrapped<'o>(out: &'o mut [u8], channel: Channel, dir: &[u8], inner: &[u8]) -> Option<&'o [u8]> {
	let pairs: [(&[u8], &[u8]); 2] = [(b"channel", channel.name().as_bytes()), (b"dir", dir)];
	compose(out, b"msg", &pairs, inner)
}

fn copy_body<'o>(body: &Body<'_>, out: &'o mut [u8]) -> Option<&'o [u8]> {
	let mut w = BodyWriter::new(out, body.op()).ok()?;
	for (key, value) in body.fields().skip(1) {
		w.put(key, value).ok()?;
	}
	let n = w.finish(body.data()).ok()?;
	out.get(..n)
}

impl State {
	fn fail(&mut self) {
		self.failed = true;
		self.urgent_len = 0;
		self.sending = None;
		self.jobs = [None; JOBS];
	}

	fn take_id(&mut self) -> u32 {
		let id = self.next_id;
		self.next_id = self.next_id.wrapping_add(1);
		id
	}

	/// Queues a small message (one that fits a packet) behind whatever small messages wait, ahead of any data.
	fn queue_small(&mut self, channel: Channel, body: &[u8]) -> bool {
		let id = self.take_id();
		let used = self.urgent_len;
		let encoded = self
			.urgent
			.get_mut(used..)
			.map(|room| encode_message(room, channel, id, body));
		match encoded {
			Some(Ok(n)) => {
				self.urgent_len = used + n;
				true
			}
			_ => {
				self.counters.lost += 1;
				false
			}
		}
	}

	fn queue_hello(&mut self) {
		let mut scratch = [0u8; 640];
		let max = self.max;
		let (caps, mods) = (self.caps, self.mods);
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, b"hello").ok()?;
			w.put_u32(b"proto", PROTO).ok()?;
			w.put(b"role", b"guest").ok()?;
			w.put(b"app", APP.as_bytes()).ok()?;
			w.put(b"caps", caps.as_bytes()).ok()?;
			if !mods.is_empty() {
				w.put(b"mods", mods.as_bytes()).ok()?;
			}
			w.put_u32(b"window", WINDOW).ok()?;
			w.put_u32(b"max", max).ok()?;
			w.finish(&[]).ok()
		})();
		if let Some(len) = built {
			if let Some(body) = scratch.get(..len) {
				self.queue_small(Channel::Ctl, body);
				self.counters.hellos += 1;
			}
		}
	}

	/// The clipboard may be used: the page has said hello and listed `clip`.
	fn clip_on(&self) -> bool {
		self.session && self.page.has_channel(Channel::Clip, 1)
	}

	fn queue_credit(&mut self, n: u32) {
		self.queue_credit_or_keepalive(n, false);
	}

	/// Queues the credit for `n` bytes (and any owed). `keepalive` sends it even when it is for no bytes.
	fn queue_credit_or_keepalive(&mut self, n: u32, keepalive: bool) {
		let total = self.credit_owed.saturating_add(n);
		if total == 0 && !keepalive {
			return;
		}
		let mut scratch = [0u8; 64];
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, b"credit").ok()?;
			w.put_u32(b"n", total).ok()?;
			w.finish(&[]).ok()
		})();
		let used = self.urgent_len;
		let queued = built.and_then(|len| scratch.get(..len)).and_then(|body| {
			let id = self.next_id;
			// Half the queue is kept for the replies that matter more than a credit (`ok`, `refused`, `hello`).
			if used > URGENT / 2 {
				return None;
			}
			let room = self.urgent.get_mut(used..)?;
			let n = encode_message(room, Channel::Ctl, id, body).ok()?;
			Some((id, n))
		});
		match queued {
			Some((id, written)) => {
				self.next_id = id.wrapping_add(1);
				self.urgent_len = used + written;
				self.counters.credits += 1;
				self.credit_owed = 0;
			}
			None => self.credit_owed = total,
		}
	}

	fn queue_error(&mut self, code: ErrorCode, id: u32) {
		let mut scratch = [0u8; 96];
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, b"error").ok()?;
			w.put(b"code", code.as_str().as_bytes()).ok()?;
			w.put_u32(b"id", id).ok()?;
			w.finish(&[]).ok()
		})();
		if let Some(len) = built {
			if let Some(body) = scratch.get(..len) {
				self.queue_small(Channel::Ctl, body);
				self.counters.errors_sent += 1;
			}
		}
	}

	fn queue_clip(&mut self, op: &[u8], seq: u32, reason: Option<&[u8]>) {
		let mut scratch = [0u8; 128];
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, op).ok()?;
			w.put_u32(b"seq", seq).ok()?;
			if let Some(reason) = reason {
				w.put(b"reason", reason).ok()?;
			}
			w.finish(&[]).ok()
		})();
		if let Some(len) = built {
			if let Some(body) = scratch.get(..len) {
				self.queue_small(Channel::Clip, body);
			}
		}
		if op == b"refused" {
			self.counters.refusals += 1;
		}
	}

	fn push_job(&mut self, job: Job) {
		if let Some(slot) = self.jobs.iter_mut().find(|slot| slot.is_none()) {
			*slot = Some(job);
		} else {
			self.counters.lost += 1;
		}
	}

	fn pop_job(&mut self) -> Option<Job> {
		let first = self.jobs.first().copied().flatten()?;
		let mut at = 0usize;
		while at + 1 < JOBS {
			let next = self.jobs.get(at + 1).copied().flatten();
			if let Some(slot) = self.jobs.get_mut(at) {
				*slot = next;
			}
			at += 1;
		}
		if let Some(last) = self.jobs.get_mut(JOBS - 1) {
			*last = None;
		}
		Some(first)
	}

	/// The debounce is over: offer the clipboard if it really changed and the change is not the helper's own.
	///
	/// `force` (a tool asked for the clipboard to be sent) skips both tests that stop a repeat: the clipboard is offered as it is now, even when it
	/// has not changed and even when the helper wrote it.
	fn settle<C: Clipboard>(&mut self, clip: &mut C, force: bool) {
		let seq = clip.sequence();
		if seq == self.last_seq && !force {
			// A text copy reaches the viewer twice with one sequence number.
			return;
		}
		self.last_seq = seq;
		if (self.own_seq == Some(seq) && !force) || !self.clip_on() || self.clip_paused {
			return;
		}
		let text = clip.size(Format::Text);
		let rtf = clip.size(Format::Rtf);
		let dib = clip.size(Format::Dib);
		if text.is_none() && rtf.is_none() && dib.is_none() {
			return;
		}
		let mut scratch = [0u8; 192];
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, b"offer").ok()?;
			w.put_u32(b"seq", seq).ok()?;
			for (key, size) in [(&b"text"[..], text), (b"rtf", rtf), (b"dib", dib)] {
				if let Some(size) = size {
					w.put_u32(key, u32::try_from(size).unwrap_or(u32::MAX))
						.ok()?;
				}
			}
			w.put(b"source", b"user").ok()?;
			w.finish(&[]).ok()
		})();
		if let Some(len) = built {
			if let Some(body) = scratch.get(..len) {
				self.queue_small(Channel::Clip, body);
				self.counters.offers += 1;
				self.last_offer = Some((
					self.now,
					text.map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
				));
			}
		}
		if text.is_some_and(|n| n <= TEXT_AUTO_MAX) {
			self.push_job(Job::Data {
				seq,
				format: Format::Text,
			});
		}
		if rtf.is_some_and(|n| n <= RTF_AUTO_MAX) {
			self.push_job(Job::Data {
				seq,
				format: Format::Rtf,
			});
		}
	}

	/// Begins the next queued message into `tx`. `false` when there is none (or it came to nothing).
	fn start_next<C: Clipboard>(&mut self, tx: &mut [u8], clip: &mut C) -> bool {
		while let Some(job) = self.pop_job() {
			let (seq, format, asked) = match job {
				Job::Data { seq, format } => (seq, format, false),
				Job::Get { seq, format } => (seq, format, true),
			};
			if self.clip_paused {
				if asked {
					self.queue_clip(b"refused", seq, Some(b"paused"));
				}
				continue;
			}
			if clip.sequence() != seq {
				if asked {
					self.queue_clip(b"refused", seq, Some(b"changed"));
				}
				continue;
			}
			let mut head = [0u8; BODY_HEAD];
			let head_len = (|| {
				let mut w = BodyWriter::new(&mut head, b"data").ok()?;
				w.put_u32(b"seq", seq).ok()?;
				w.put(b"fmt", format.name().as_bytes()).ok()?;
				w.finish(&[]).ok()
			})();
			let Some(head_len) = head_len else { continue };
			let read = tx
				.get_mut(head_len..)
				.and_then(|room| clip.read(format, room));
			let Some(read) = read else {
				if asked {
					self.queue_clip(b"refused", seq, Some(b"absent"));
				}
				continue;
			};
			if read > format.limit() {
				if asked {
					self.queue_clip(b"refused", seq, Some(b"too-large"));
				}
				continue;
			}
			if let (Some(front), Some(source)) = (tx.get_mut(..head_len), head.get(..head_len)) {
				front.copy_from_slice(source);
			}
			let id = self.take_id();
			self.sending = Some(Sending {
				id,
				len: head_len + read,
				at: 0,
			});
			return true;
		}
		false
	}

	fn event<C: Clipboard>(&mut self, mux: &mut Mux<'_>, clip: &mut C, event: Event<'_>, now: u32) {
		match event {
			Event::Packet {
				channel,
				id,
				more,
				payload,
			} => {
				self.packet_done = true;
				match mux.push(channel, id, more, payload) {
					Output::None => {}
					Output::Message { channel, id, body } => {
						let hello = channel == Channel::Ctl && body.op() == b"hello";
						self.message(channel, id, &body, clip, now);
						if hello {
							// A hello is outside the credit account.
							self.packet_done = false;
							self.taken = 0;
							self.reset_mux = true;
						}
					}
					Output::Error { code, id, .. } => self.queue_error(code, id),
				}
			}
			Event::Error(host_link_wire::ParseError::Crc { channel, id, .. }) => {
				self.packet_done = true;
				if let Output::Error { code, id, .. } = mux.crc_failed(channel, id) {
					self.queue_error(code, id);
				}
			}
			// A line that is not a frame, or a trailer: skipped, as the specification says. The page never sends LHQ-FILE.
			Event::Error(_)
			| Event::FileBegin { .. }
			| Event::FileData(_)
			| Event::FileEnd { .. } => {}
		}
	}

	fn message<C: Clipboard>(
		&mut self,
		channel: Channel,
		id: u32,
		body: &Body<'_>,
		clip: &mut C,
		now: u32,
	) {
		match channel {
			Channel::Ctl => {
				self.control(id, body, clip);
				self.tap_body(channel, body, 0);
			}
			Channel::Clip => self.clipboard(id, body, clip, now),
			channel if module_channel(channel) => self.route_to_module(channel, id, body),
			_ => self.queue_error(ErrorCode::Unknown, id),
		}
	}

	/// The page's message for the module that serves `channel`: queued for the shell, and copied to the windows subscribed to it.
	fn route_to_module(&mut self, channel: Channel, id: u32, body: &Body<'_>) {
		if !self.modules.owns(channel) {
			self.queue_error(ErrorCode::Unknown, id);
			return;
		}
		if !self.session {
			return;
		}
		if !self.page.has_channel(channel, 1) {
			// Understood and declined: the page did not list the channel (HL-16).
			self.queue_error(ErrorCode::Refused, id);
			return;
		}
		let mut inner = [0u8; INNER];
		let Some(bytes) = copy_body(body, &mut inner) else {
			self.queue_error(ErrorCode::TooLarge, id);
			return;
		};
		self.push_task(TaskKind::Module, channel.index(), 0, id, bytes);
		self.tap(channel, b"in", bytes, 0);
	}

	/// Copies a message of the page's to the windows subscribed to its channel, `except` the slots named.
	fn tap_body(&mut self, channel: Channel, body: &Body<'_>, except: u8) {
		if self.broker.slots_for(channel) & !except == 0 {
			return;
		}
		let mut inner = [0u8; INNER];
		if let Some(bytes) = copy_body(body, &mut inner) {
			self.tap(channel, b"in", bytes, except);
		}
	}

	/// Wraps a message (`op=msg`, `channel`, `dir` `in` for the page's, `out` for the guest's; the message is the data) and queues it for the
	/// windows subscribed to the channel, `except` the slots named.
	fn tap(&mut self, channel: Channel, dir: &[u8], inner: &[u8], except: u8) {
		let slots = self.broker.slots_for(channel) & !except;
		self.tap_slots(channel, dir, inner, slots, None);
	}

	/// As `tap`, for the slots named. `keep` (0 for `audio devices`, 1 for `audio mixer`) also keeps the notice as the newest of its kind, for a
	/// tool that subscribes later; one too long for the room is not kept and the earlier stays.
	fn tap_slots(
		&mut self,
		channel: Channel,
		dir: &[u8],
		inner: &[u8],
		slots: u8,
		keep: Option<usize>,
	) {
		if slots == 0 && keep.is_none() {
			return;
		}
		let mut wrapper = [0u8; INNER + 96];
		let Some(bytes) = wrapped(&mut wrapper, channel, dir, inner) else {
			return;
		};
		if let (Some(which), Some(len)) =
			(keep, keep.and_then(|which| self.last_len.get_mut(which)))
		{
			if let Some(room) = self
				.last
				.get_mut(which)
				.and_then(|room| room.get_mut(..bytes.len()))
			{
				room.copy_from_slice(bytes);
				*len = bytes.len() as u8;
			}
		}
		if slots != 0 {
			self.push_task(TaskKind::Windows, None, slots, 0, bytes);
		}
	}

	/// What a tool that has just subscribed to `audio` in `slots` is given: the newest `devices` and `mixer`, as the copies it would have seen.
	fn replay_audio(&mut self, slots: u8) {
		for which in 0..2 {
			let len = usize::from(self.last_len.get(which).copied().unwrap_or(0));
			if let Some(bytes) = self
				.last
				.get(which)
				.and_then(|room| room.get(..len))
				.filter(|bytes| !bytes.is_empty())
			{
				enqueue(
					&mut self.queue,
					&mut self.q_len,
					&mut self.counters.lost,
					1,
					0xFF,
					slots,
					0,
					bytes,
				);
			}
		}
	}

	/// Tells the modules the link changed: up with the page's `caps` (a new `hello`, whatever it lists), or down.
	fn link_modules(&mut self) {
		if self.modules.count() == 0 {
			return;
		}
		let (state, caps) = if self.session {
			(LINK_UP, self.page_text)
		} else {
			(LINK_DOWN, CapsBuf::new())
		};
		self.push_task(TaskKind::Link, None, 0, state, caps.as_bytes());
	}

	fn push_task(
		&mut self,
		kind: TaskKind,
		channel: Option<usize>,
		slots: u8,
		id: u32,
		bytes: &[u8],
	) {
		let kind = match kind {
			TaskKind::Module => 0u8,
			TaskKind::Windows => 1,
			TaskKind::Window => 2,
			TaskKind::Link => 3,
		};
		let channel = channel.map_or(0xFF, |index| index as u8);
		enqueue(
			&mut self.queue,
			&mut self.q_len,
			&mut self.counters.lost,
			kind,
			channel,
			slots,
			id,
			bytes,
		);
	}

	fn next_task(&mut self, out: &mut [u8]) -> Option<Task> {
		loop {
			if self.q_head >= self.q_len {
				self.q_head = 0;
				self.q_len = 0;
				return None;
			}
			let entry = self.queue.get(self.q_head..self.q_len)?;
			let (head, rest) = entry.split_at_checked(ENTRY_HEAD)?;
			let &[kind, channel, slots, _, i0, i1, i2, i3, l0, l1] = head else {
				return None;
			};
			let len = usize::from(u16::from_le_bytes([l0, l1]));
			let bytes = rest.get(..len)?;
			self.q_head += ENTRY_HEAD + len;
			let Some(slot) = out.get_mut(..len) else {
				continue;
			};
			slot.copy_from_slice(bytes);
			let kind = match kind {
				0 => TaskKind::Module,
				1 => TaskKind::Windows,
				3 => TaskKind::Link,
				_ => TaskKind::Window,
			};
			let channel = Channel::PRIORITY
				.into_iter()
				.find(|c| c.index() == Some(usize::from(channel)))
				.unwrap_or(Channel::Unknown);
			return Some(Task {
				kind,
				channel,
				id: u32::from_le_bytes([i0, i1, i2, i3]),
				slots,
				len,
			});
		}
	}

	/// `op=link`, with the page's `caps` when it is up, for the windows in `slots`.
	fn link_notice(&mut self, slots: u8) {
		if slots == 0 {
			return;
		}
		let mut scratch = [0u8; 320];
		let (state, caps): (&[u8], &[u8]) = if self.session {
			(b"up", self.page_text.as_bytes())
		} else {
			(b"down", b"")
		};
		if let Some(bytes) = compose(
			&mut scratch,
			b"link",
			&[(b"state", state), (b"caps", caps)],
			&[],
		) {
			self.push_task(TaskKind::Windows, None, slots, 0, bytes);
		}
	}

	/// The answer to a tool's `status`: how the clipboard sharing stands, the counters, and how long ago each way last moved (whole seconds).
	fn clip_status(&mut self, window: u32) {
		let state: &[u8] = if !self.session {
			b"idle"
		} else if !self.page.has_channel(Channel::Clip, 1) {
			b"off"
		} else if self.clip_paused {
			b"paused"
		} else {
			b"on"
		};
		let mut scratch = [0u8; 256];
		let now = self.now;
		let built = (|| {
			let mut w = BodyWriter::new(&mut scratch, b"status").ok()?;
			w.put(b"clip", state).ok()?;
			w.put_u32(b"offers", self.counters.offers).ok()?;
			w.put_u32(b"sets", self.counters.sets).ok()?;
			w.put_u32(b"refusals", self.counters.refusals).ok()?;
			w.put_u32(b"errors", self.counters.errors_received).ok()?;
			for (key, key_text, moved) in [
				(&b"offer_ago"[..], &b"offer_text"[..], self.last_offer),
				(b"set_ago", b"set_text", self.last_set),
			] {
				if let Some((at, text)) = moved {
					w.put_u32(key, now.wrapping_sub(at) / 1000).ok()?;
					w.put_u32(key_text, text).ok()?;
				}
			}
			w.finish(&[]).ok()
		})();
		if let Some(len) = built {
			if let Some(bytes) = scratch.get(..len) {
				self.push_task(TaskKind::Window, None, 0, window, bytes);
			}
		}
	}

	/// A body for one window: the answer to a request. `n` is how many windows are subscribed after it, when the answer says so.
	fn reply(&mut self, window: u32, op: &[u8], code: Option<&[u8]>) {
		let mut scratch = [0u8; 96];
		let count = [b'0' + self.broker.count() as u8];
		let pairs: [(&[u8], &[u8]); 1] = match code {
			Some(code) => [(b"code", code)],
			None => [(b"n", &count)],
		};
		if let Some(bytes) = compose(&mut scratch, op, &pairs, &[]) {
			self.push_task(TaskKind::Window, None, 0, window, bytes);
		}
	}

	fn broker_request<F: Fn(u32) -> bool>(&mut self, from: u32, bytes: &[u8], alive: F) {
		self.broker.sweep(&alive);
		let Ok(body) = Body::parse(bytes) else {
			self.reply(from, b"error", Some(b"malformed"));
			return;
		};
		if from == 0 {
			return;
		}
		match body.op() {
			b"subscribe" => {
				let mask = body.get(b"channels").map_or(0, parse_channels);
				match self.broker.subscribe(from, mask) {
					Ok(slot) => {
						self.reply(from, b"subscribed", None);
						let slots = 1u8 << slot;
						self.link_notice(slots);
						if mask & (1u16 << Channel::Audio.index().unwrap_or(15)) != 0 {
							self.replay_audio(slots);
						}
					}
					Err(_) => self.reply(from, b"error", Some(b"full")),
				}
			}
			b"status" => self.clip_status(from),
			b"clipsend" => {
				if self.clip_on() && !self.clip_paused {
					self.resend = true;
					self.reply(from, b"clipsend", None);
				} else {
					self.reply(from, b"error", Some(b"refused"));
				}
			}
			b"unsubscribe" => {
				self.broker.unsubscribe(from);
				self.reply(from, b"unsubscribed", None);
			}
			b"send" => {
				let code = self.broker_send(from, &body);
				if let Some(code) = code {
					self.reply(from, b"error", Some(code));
				}
			}
			_ => self.reply(from, b"error", Some(b"unknown")),
		}
	}

	/// A subscribed window's message for the page. `None` when it was sent, else the error code to answer with.
	fn broker_send(&mut self, from: u32, body: &Body<'_>) -> Option<&'static [u8]> {
		let channel = Channel::from_name(body.get(b"channel").unwrap_or(&[]));
		let Some(index) = channel.index() else {
			return Some(b"unknown");
		};
		let slot = self.broker.slot_of(from);
		// Never the clipboard (the helper's own), files, or the link's own control; only a channel the window subscribed to.
		let allowed = !matches!(channel, Channel::Clip | Channel::File | Channel::Ctl)
			&& self.broker.channels_of(from) & (1 << index) != 0;
		if !allowed || !self.session || !self.page.has_channel(channel, 1) {
			return Some(b"refused");
		}
		let inner = body.data();
		if Body::parse(inner).is_err() {
			return Some(b"malformed");
		}
		if !self.queue_small(channel, inner) {
			return Some(b"too-large");
		}
		self.tap(channel, b"out", inner, slot.map_or(0, |slot| 1 << slot));
		None
	}

	/// A line for the log: sent now, kept for a page that will list `log`, or dropped.
	fn log_line(&mut self, level: u32, text: &[u8]) {
		if self.session {
			if self.page.has_channel(Channel::Log, 1) {
				self.send_log(level, text);
			}
			return;
		}
		let at = self.boot.count;
		let cut = text.len().min(BOOT_TEXT);
		if let (Some(line), Some(len), Some(lvl), Some(source)) = (
			self.boot.text.get_mut(at),
			self.boot.len.get_mut(at),
			self.boot.level.get_mut(at),
			text.get(..cut),
		) {
			if let Some(room) = line.get_mut(..cut) {
				room.copy_from_slice(source);
			}
			*len = cut as u8;
			*lvl = level.min(2) as u8;
			self.boot.count += 1;
		}
	}

	fn send_log(&mut self, level: u32, text: &[u8]) {
		let mut scratch = [0u8; LOG_TEXT_MAX + 96];
		let name: &[u8] = match level {
			0 => b"error",
			1 => b"warn",
			_ => b"info",
		};
		if let Some(bytes) = compose(
			&mut scratch,
			b"line",
			&[(b"level", name), (b"src", b"hostlink")],
			text,
		) {
			self.queue_small(Channel::Log, bytes);
		}
	}

	/// A page that has said hello and listed `log`: what the helper logged before it goes out, once.
	fn flush_boot(&mut self) {
		// Kept until a page that lists `log` has said hello: the visitor may turn diagnostics on after the machine started.
		if !self.page.has_channel(Channel::Log, 1) {
			return;
		}
		for at in 0..self.boot.count {
			let len = self.boot.len.get(at).copied().map_or(0, usize::from);
			let level = self.boot.level.get(at).copied().map_or(0, u32::from);
			let line = self.boot.text.get(at).copied().unwrap_or([0; BOOT_TEXT]);
			if let Some(text) = line.get(..len) {
				self.send_log(level, text);
			}
		}
		self.boot.count = 0;
	}

	fn control<C: Clipboard>(&mut self, id: u32, body: &Body<'_>, clip: &mut C) {
		match body.op() {
			b"hello" => {
				let proto = body.get_u32(b"proto").unwrap_or(0);
				// Whatever was in flight died with the page it was for.
				self.urgent_len = 0;
				self.credit_owed = 0;
				self.sending = None;
				self.jobs = [None; JOBS];
				if self.set.take().is_some() {
					clip.discard();
				}
				self.clip_paused = false;
				self.debounce = None;
				if proto > PROTO {
					self.session = false;
					self.queue_error(ErrorCode::Version, id);
					let all = self.broker.all_slots();
					self.link_notice(all);
					self.link_modules();
					return;
				}
				self.session = true;
				let caps = body.get(b"caps");
				self.page = caps.map_or_else(PageCaps::legacy, PageCaps::parse);
				self.page_text = CapsBuf::from_static(caps.unwrap_or(b"clip,file,time,display"));
				self.queue_hello();
				self.flush_boot();
				let all = self.broker.all_slots();
				self.link_notice(all);
				self.link_modules();
			}
			b"pause" | b"resume" => {
				if body.get(b"channel") == Some(b"clip") {
					self.clip_paused = body.op() == b"pause";
				}
			}
			b"error" => self.counters.errors_received += 1,
			b"bye" => {
				self.session = false;
				self.clip_paused = false;
				let all = self.broker.all_slots();
				self.link_notice(all);
				self.link_modules();
			}
			// `credit` is the page's to receive, not ours; anything else is not understood.
			b"credit" => {}
			_ => self.queue_error(ErrorCode::Unknown, id),
		}
	}

	fn clipboard<C: Clipboard>(&mut self, id: u32, body: &Body<'_>, clip: &mut C, now: u32) {
		if !self.session {
			return;
		}
		if !self.page.has_channel(Channel::Clip, 1) {
			// Understood and declined: the page did not list `clip`.
			self.queue_error(ErrorCode::Refused, id);
			return;
		}
		match body.op() {
			b"get" => {
				let (Some(seq), Some(format)) = (
					body.get_u32(b"seq"),
					body.get(b"fmt").and_then(Format::from_name),
				) else {
					self.queue_error(ErrorCode::Malformed, id);
					return;
				};
				self.push_job(Job::Get { seq, format });
			}
			b"set" => {
				if self.set.take().is_some() {
					clip.discard();
				}
				let Some(seq) = body.get_u32(b"seq") else {
					self.queue_error(ErrorCode::Malformed, id);
					return;
				};
				let mut want = 0u8;
				for name in body.get(b"formats").unwrap_or(&[]).split(|&b| b == b',') {
					if let Some(format) = Format::from_name(name) {
						want |= format.bit();
					}
				}
				if want == 0 {
					self.queue_clip(b"refused", seq, Some(b"no-formats"));
					return;
				}
				self.set = Some(SetState {
					seq,
					want,
					have: 0,
					since: now,
				});
				self.keepalive_at = now.wrapping_add(KEEPALIVE_MS);
			}
			b"part" => self.part(id, body, clip, now),
			_ => self.queue_error(ErrorCode::Unknown, id),
		}
	}

	fn part<C: Clipboard>(&mut self, id: u32, body: &Body<'_>, clip: &mut C, now: u32) {
		let (Some(seq), Some(format)) = (
			body.get_u32(b"seq"),
			body.get(b"fmt").and_then(Format::from_name),
		) else {
			self.queue_error(ErrorCode::Malformed, id);
			return;
		};
		let Some(set) = self
			.set
			.as_mut()
			.filter(|set| set.seq == seq && set.want & format.bit() != 0)
		else {
			self.queue_clip(b"refused", seq, Some(b"no-set"));
			return;
		};
		set.since = now;
		let data = body.data();
		let ok = data.len() <= format.limit() && clip.stage(format, data);
		if !ok {
			let reason: &[u8] = if data.len() > format.limit() {
				b"too-large"
			} else {
				b"failed"
			};
			self.set = None;
			clip.discard();
			self.queue_clip(b"refused", seq, Some(reason));
			return;
		}
		if format == Format::Text {
			self.set_text = u32::try_from(data.len()).unwrap_or(u32::MAX);
		}
		set.have |= format.bit();
		if set.have != set.want {
			return;
		}
		self.set = None;
		self.counters.sets += 1;
		self.last_set = Some((now, self.set_text));
		self.set_text = 0;
		match clip.commit() {
			Some(after) => {
				// The helper's own change: when it settles it matches this and goes nowhere.
				self.own_seq = Some(after);
				self.queue_clip(b"ok", seq, None);
			}
			None => {
				clip.discard();
				self.queue_clip(b"refused", seq, Some(b"busy"));
			}
		}
	}
}

#[cfg(test)]
mod tests;

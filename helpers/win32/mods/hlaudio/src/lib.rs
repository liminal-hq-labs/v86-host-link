// HLAUDIO.DLL: the `audio` channel of the Host Link Kit. It tells the page which sound devices the guest has and where its mixer stands,
// applies the page's volume and mute, and plays a test sound.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Serves `audio` with the features `audio-set` and `audio-play`.
//!
//! - `devices` (guest to page) is sent when the page's `hello` lists `audio` (each time one arrives, so a page that switched Audio off and on
//!   has it again), and when Windows says the devices changed.
//! - `mixer` is sent with it (the first a page hears as `source=user`, a repeat as `self`) and whenever the mixer tells the helper's window (`CALLBACK_WINDOW`:
//!   `MM_MIXM_CONTROL_CHANGE`) that a control moved, as `source=user`; the module never polls. A write the module made itself is answered
//!   once with `source=self`, and the notification it raises is not reported again.
//! - `set` writes the master volume and mute through `mixerSetControlDetails`; `play` plays the test tone (made in memory) or a system sound
//!   through `PlaySoundA` and is answered with `played`.
//!
//! Percentages are of the mixer's own range (0 to 65,535): the page applies the taper between its slider and the guest's volume, because
//! what a driver makes of a mixer value (ReactOS's AC'97 driver: a 1.5 dB step per 2,114 of it) is the page's to know (SPEC.md, "Audio").
//! The module allocates nothing, starts no thread and keeps its state in its own `.bss`.

#![no_std]
#![allow(static_mut_refs)]

use hostlink_modabi::{check_start, padded, ChanInfoV1, ChanStartV1, ChanTableV1, HostV1, Status, ABI_MAJOR, ABI_MINOR, LINK_UP};
use quill_w32rt::dll::struct_at;

quill_w32rt::runtime!(dll);
quill_w32rt::dll_entry!();

/// This build's id: the one the build gives it in `HOSTLINK_BUILD_ID`.
const BUILD: u32 = quill_w32rt::build_id!();

// ---- WINMM, imported by name ----

const HMIXER: u32 = 0x8000_0000;
const GETLINEINFO_COMPONENTTYPE: u32 = 3;
const GETLINEINFO_DESTINATION: u32 = 0;
const GETLINEINFO_SOURCE: u32 = 1;
const CALLBACK_WINDOW: u32 = 0x0001_0000;
const MM_MIXM_LINE_CHANGE: u32 = 0x3D0;
const MM_MIXM_CONTROL_CHANGE: u32 = 0x3D1;
const WM_DEVICECHANGE: u32 = 0x0219;
const DST_SPEAKERS: u32 = 4;
const SRC_WAVEOUT: u32 = 0x1008;
const CT_VOLUME: u32 = 0x5003_0001;
const CT_MUTE: u32 = 0x2001_0002;
const CONTROLF_UNIFORM: u32 = 1;
const SND_ASYNC: u32 = 1;
const SND_NODEFAULT: u32 = 2;
const SND_MEMORY: u32 = 4;
const SND_ALIAS: u32 = 0x0001_0000;

#[cfg(feature = "probe")]
#[repr(C)]
struct MixerCaps {
	mid: u16,
	pid: u16,
	version: u32,
	name: [u8; 32],
	support: u32,
	dests: u32,
}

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
	target_type: u32,
	target_dev: u32,
	target_mid: u16,
	target_pid: u16,
	target_version: u32,
	target_name: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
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
	bounds_rest: [u32; 4],
	steps: u32,
	metrics_rest: [u32; 5],
}

#[repr(C)]
struct MixerLineControls {
	size: u32,
	line_id: u32,
	control: u32,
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
	mid: u16,
	pid: u16,
	version: u32,
	name: [u8; 32],
	formats: u32,
	channels: u16,
	reserved: u16,
	support: u32,
}

#[cfg(feature = "probe")]
#[repr(C)]
struct WaveInCaps {
	mid: u16,
	pid: u16,
	version: u32,
	name: [u8; 32],
	formats: u32,
	channels: u16,
	reserved: u16,
}

#[link(name = "winmm", kind = "raw-dylib", import_name_type = "undecorated")]
extern "system" {
	fn mixerGetNumDevs() -> u32;
	fn mixerOpen(mixer: *mut u32, id: u32, callback: u32, instance: u32, flags: u32) -> u32;
	fn mixerClose(mixer: u32) -> u32;
	#[cfg(feature = "probe")]
	fn mixerGetDevCapsA(id: u32, caps: *mut MixerCaps, size: u32) -> u32;
	fn mixerGetLineInfoA(mixer: u32, line: *mut MixerLine, flags: u32) -> u32;
	fn mixerGetLineControlsA(mixer: u32, controls: *mut MixerLineControls, flags: u32) -> u32;
	fn mixerGetControlDetailsA(mixer: u32, details: *mut MixerControlDetails, flags: u32) -> u32;
	fn mixerSetControlDetails(mixer: u32, details: *mut MixerControlDetails, flags: u32) -> u32;
	fn waveOutGetNumDevs() -> u32;
	fn waveOutGetDevCapsA(id: u32, caps: *mut WaveOutCaps, size: u32) -> u32;
	fn waveInGetNumDevs() -> u32;
	#[cfg(feature = "probe")]
	fn waveOutOpen(wave: *mut u32, device: u32, format: *const u8, callback: u32, instance: u32, flags: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveOutClose(wave: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveOutReset(wave: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveOutPrepareHeader(wave: u32, header: *mut u32, size: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveOutUnprepareHeader(wave: u32, header: *mut u32, size: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveOutWrite(wave: u32, header: *mut u32, size: u32) -> u32;
	#[cfg(feature = "probe")]
	fn waveInGetDevCapsA(id: u32, caps: *mut u8, size: u32) -> u32;
	fn PlaySoundA(sound: *const u8, module: u32, flags: u32) -> i32;
}

// ---- state ----

/// One mixer control the module found: its id, its range and how many channels to read and write.
#[derive(Clone, Copy)]
struct Ctl {
	id: u32,
	min: u32,
	max: u32,
	channels: u32,
}

const NO_CTL: Ctl = Ctl {
	id: 0,
	min: 0,
	max: 0,
	channels: 0,
};

/// The lines a page hears about: the master (speakers) volume and mute, and the wave (PCM out) volume and mute. The optional `mic` and
/// `rec` of the `mixer` message are left out to keep the module inside its budget.
const MASTER: usize = 0;
const WAVE: usize = 1;

/// The facts a retry in `tick` still owes the page.
const OWE_DEVICES: u32 = 1;
const OWE_MIXER: u32 = 2;
/// A mixer change is reported at most this often (the link's debounce for a state message: ten a second).
const MIXER_GAP_MS: u32 = 100;
/// A notification this soon after the module's own write is that write's.
const SELF_MS: u32 = 400;

static mut OUT: Out = Out {
	bytes: [0; OUT_BYTES],
	len: 0,
	full: false,
};
static mut HOST: *const HostV1 = core::ptr::null();
static mut TABLE: ChanTableV1 = ChanTableV1::EMPTY;
static mut MIXER: u32 = 0;
static mut LINES: u32 = 0;
static mut VOLUME: [Ctl; 2] = [NO_CTL; 2];
static mut MUTE: [Ctl; 2] = [NO_CTL; 2];
static mut OWED: u32 = OWE_DEVICES | OWE_MIXER;
static mut DIRTY: bool = false;
/// A mixer has been taken by a page since the module started.
static mut GREETED: bool = false;
static mut LAST_SENT: u32 = 0;
static mut SELF_AT: u32 = 0;
static mut SELF_WRITE: bool = false;
static mut TONE: [u8; TONE_BYTES] = [0; TONE_BYTES];
static mut TONE_MADE: bool = false;

unsafe fn now() -> u32 {
	match HOST.as_ref().and_then(|host| host.now_ms) {
		Some(now_ms) => now_ms(),
		None => 0,
	}
}

// ---- the mixer ----

/// The text of a fixed-size name, up to its zero, with anything a message value cannot hold made a question mark.
fn clean<'a>(name: &[u8], out: &'a mut [u8; 64]) -> &'a [u8] {
	let mut len = 0;
	for (slot, &b) in out.iter_mut().zip(name.iter().take_while(|&&b| b != 0)) {
		*slot = if (0x20..0x7f).contains(&b) { b } else { b'?' };
		len += 1;
	}
	out.get(..len).unwrap_or(&[])
}

unsafe fn line_by_component(component: u32) -> Option<MixerLine> {
	let mut line: MixerLine = core::mem::zeroed();
	line.size = core::mem::size_of::<MixerLine>() as u32;
	line.component = component;
	(mixerGetLineInfoA(MIXER, &mut line, HMIXER | GETLINEINFO_COMPONENTTYPE) == 0).then_some(line)
}

/// The controls of a line (at most 16), by `mixerGetLineControlsA`'s "all".
unsafe fn controls_of(line: &MixerLine, out: &mut [MixerControl; 16]) -> usize {
	let count = line.controls as usize;
	if count == 0 || count > out.len() {
		return 0;
	}
	let mut request = MixerLineControls {
		size: core::mem::size_of::<MixerLineControls>() as u32,
		line_id: line.id,
		control: 0,
		count: count as u32,
		each: core::mem::size_of::<MixerControl>() as u32,
		controls: out.as_mut_ptr(),
	};
	for control in out.iter_mut() {
		control.size = core::mem::size_of::<MixerControl>() as u32;
	}
	if mixerGetLineControlsA(MIXER, &mut request, HMIXER) == 0 {
		count
	} else {
		0
	}
}

fn ctl_of(control: &MixerControl, line: &MixerLine) -> Ctl {
	Ctl {
		id: control.id,
		min: control.min,
		max: control.max,
		channels: if control.flags & CONTROLF_UNIFORM != 0 {
			1
		} else {
			line.channels.clamp(1, 8)
		},
	}
}

/// Files the volume and the mute of a line in `slot`.
#[inline(never)]
unsafe fn find(line: &MixerLine, slot: usize) {
	let mut list: [MixerControl; 16] = core::mem::zeroed();
	let found = controls_of(line, &mut list);
	for control in list.iter().take(found) {
		#[cfg(feature = "probe")]
		probe::seen(line.component, control, line.channels, line.id, line.controls);
		let into = match control.kind {
			CT_VOLUME => VOLUME.get_mut(slot),
			CT_MUTE => MUTE.get_mut(slot),
			_ => None,
		};
		if let Some(into) = into {
			*into = ctl_of(control, line);
		}
	}
}

/// Opens the mixer (with the helper's window as its callback) and finds the lines. An empty mixer leaves `LINES` at zero.
#[inline(never)]
unsafe fn scan() {
	if MIXER != 0 {
		mixerClose(MIXER);
	}
	MIXER = 0;
	LINES = 0;
	VOLUME = [NO_CTL; 2];
	MUTE = [NO_CTL; 2];
	if mixerGetNumDevs() == 0 {
		return;
	}
	let hwnd = HOST.as_ref().map_or(0, |host| host.hwnd);
	let mut handle = 0u32;
	let mut result = mixerOpen(&mut handle, 0, hwnd, 0, if hwnd != 0 { CALLBACK_WINDOW } else { 0 });
	if result != 0 {
		result = mixerOpen(&mut handle, 0, 0, 0, 0);
	}
	if result != 0 || handle == 0 {
		return;
	}
	MIXER = handle;
	// The lines: every destination and the sources that feed it.
	for dest in 0..16 {
		let mut line: MixerLine = core::mem::zeroed();
		line.size = core::mem::size_of::<MixerLine>() as u32;
		line.dest = dest;
		if mixerGetLineInfoA(handle, &mut line, HMIXER | GETLINEINFO_DESTINATION) != 0 {
			break;
		}
		LINES += 1 + line.conns;
	}
	// The master volume and mute are the speakers' own. The wave line is the last of the speakers' sources that is a wave output: ReactOS
	// lists the PC speaker as one too, ahead of it.
	let Some(master) = line_by_component(DST_SPEAKERS) else {
		return;
	};
	find(&master, MASTER);
	let mut wave = None;
	for source in 0..master.conns {
		let mut line: MixerLine = core::mem::zeroed();
		line.size = core::mem::size_of::<MixerLine>() as u32;
		line.dest = master.dest;
		line.source = source;
		if mixerGetLineInfoA(handle, &mut line, HMIXER | GETLINEINFO_SOURCE) == 0 && line.component == SRC_WAVEOUT {
			wave = Some(line);
		}
	}
	if let Some(line) = wave {
		find(&line, WAVE);
	}
}

unsafe fn details(control: &Ctl, values: &mut [u32; 8]) -> MixerControlDetails {
	MixerControlDetails {
		size: core::mem::size_of::<MixerControlDetails>() as u32,
		id: control.id,
		channels: control.channels,
		items: 0,
		each: 4,
		details: values.as_mut_ptr(),
	}
}

unsafe fn read(control: &Ctl) -> Option<u32> {
	if MIXER == 0 || control.channels == 0 {
		return None;
	}
	let mut values = [0u32; 8];
	let mut request = details(control, &mut values);
	(mixerGetControlDetailsA(MIXER, &mut request, HMIXER) == 0).then_some(values[0])
}

unsafe fn write(control: &Ctl, value: u32) -> bool {
	if MIXER == 0 || control.channels == 0 {
		return false;
	}
	let mut values = [value; 8];
	let mut request = details(control, &mut values);
	mixerSetControlDetails(MIXER, &mut request, HMIXER) == 0
}

/// The mixer's value for a percent of its range.
fn raw_of(control: &Ctl, percent: u32) -> u32 {
	let range = control.max.saturating_sub(control.min).min(0xffff);
	control.min + (percent.min(100) * range + 50) / 100
}

/// The percent of its range a mixer value stands for, rounded.
fn percent_of(control: &Ctl, raw: u32) -> u32 {
	let range = control.max.saturating_sub(control.min).min(0xffff);
	if range == 0 {
		return 0;
	}
	(raw.clamp(control.min, control.min + range) - control.min) * 100 / range
}

// ---- messages to the page ----

/// The value of the field `key` in a message body (`op=…`, `key=value` lines, an empty line); the helper has checked the body's shape.
fn field<'a>(body: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
	for line in body.split(|&b| b == b'\n') {
		if line.is_empty() {
			break;
		}
		if let Some(value) = line.strip_prefix(key).and_then(|rest| rest.strip_prefix(b"=")) {
			return Some(value);
		}
	}
	None
}

/// A field as a number: decimal digits only, and not past `u32`.
fn number(body: &[u8], key: &[u8]) -> Option<u32> {
	let digits = field(body, key)?;
	if digits.is_empty() {
		return None;
	}
	let mut n = 0u32;
	for &d in digits {
		if !d.is_ascii_digit() {
			return None;
		}
		n = n.checked_mul(10)?.checked_add(u32::from(d - b'0'))?;
	}
	Some(n)
}

/// The decimal digits of `n`, written at the end of `digits`.
fn dec(n: u32, digits: &mut [u8; 10]) -> &[u8] {
	let mut at = digits.len();
	let mut rest = n;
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
	digits.get(at..).unwrap_or(&[])
}

/// The room for one message body: the longest this module sends (a probe's line) is under 400 bytes.
const OUT_BYTES: usize = 400;

/// A message body under construction: `op=…`, `key=value` lines, the empty line. Every value this module writes is a number, a fixed word or
/// a name cleaned of anything a value cannot hold, so there is nothing to validate; a full buffer is remembered, never written past.
struct Out {
	bytes: [u8; OUT_BYTES],
	len: usize,
	full: bool,
}

impl Out {
	/// Starts the one body the module builds at a time (the helper copies it out in `send`, so a second is never wanted at once).
	unsafe fn new(op: &[u8]) -> &'static mut Out {
		OUT.len = 0;
		OUT.full = false;
		OUT.text(b"op", op);
		&mut OUT
	}

	fn push(&mut self, bytes: &[u8]) {
		match self.bytes.get_mut(self.len..self.len + bytes.len()) {
			Some(room) => {
				room.copy_from_slice(bytes);
				self.len += bytes.len();
			}
			None => self.full = true,
		}
	}

	fn text(&mut self, key: &[u8], value: &[u8]) {
		self.push(key);
		self.push(b"=");
		self.push(value);
		self.push(b"\n");
	}

	fn num(&mut self, key: &[u8], n: u32) {
		let mut digits = [0u8; 10];
		self.text(key, dec(n, &mut digits));
	}

	/// Ends the fields and sends the body on `audio`.
	unsafe fn send(&mut self) -> u32 {
		self.push(b"\n");
		match (HOST.as_ref().and_then(|host| host.send), self.full) {
			(Some(send), false) => send(b"audio".as_ptr(), 5, self.bytes.as_ptr(), self.len as u32),
			_ => Status::Internal.raw(),
		}
	}
}

#[inline(never)]
unsafe fn send_mixer(source: &[u8]) -> u32 {
	const KEYS: [&[u8]; 4] = [b"master", b"mastermute", b"wave", b"wavemute"];
	let out = Out::new(b"mixer");
	if MIXER != 0 {
		for (at, key) in KEYS.iter().enumerate() {
			let mute = at & 1 != 0;
			let control = if mute { &MUTE[at / 2] } else { &VOLUME[at / 2] };
			if let Some(raw) = read(control) {
				if mute {
					out.text(key, if raw != 0 { b"1" } else { b"0" });
				} else {
					out.num(key, percent_of(control, raw));
				}
			}
		}
	}
	out.num(b"lines", LINES);
	out.text(b"source", source);
	out.send()
}

#[inline(never)]
unsafe fn send_devices() -> u32 {
	let out = Out::new(b"devices");
	let outs = waveOutGetNumDevs();
	out.num(b"out", outs);
	out.num(b"in", waveInGetNumDevs());
	out.num(b"mixers", mixerGetNumDevs());
	// The first output's name and its driver's version as `MAJOR.MINOR` (the major is the high byte of the version's low word). The first
	// input's name, which the page has no use for, is left out to keep the module inside its budget.
	let mut caps: WaveOutCaps = core::mem::zeroed();
	if outs > 0 && waveOutGetDevCapsA(0, &mut caps, core::mem::size_of::<WaveOutCaps>() as u32) == 0 {
		let mut scratch = [0u8; 64];
		out.text(b"outname", clean(&caps.name, &mut scratch));
		let (mut major, mut minor) = ([0u8; 10], [0u8; 10]);
		out.push(b"driver=");
		out.push(dec((caps.version >> 8) & 0xff, &mut major));
		out.push(b".");
		out.push(dec(caps.version & 0xff, &mut minor));
		out.push(b"\n");
	}
	out.send()
}

/// Whether a send is finished with: taken, or refused because no page that listed `audio` is there. A refused send is not retried: the helper
/// has shown the tools what was said, and `link` sends it again when the page's `hello` arrives.
fn settled(raw: u32) -> bool {
	matches!(Status::from_raw(raw), Status::Ok | Status::Refused)
}

/// Sends what the page is still owed, if it can take it. The first mixer a page hears is the guest's own word (`user`, which moves a
/// slider); after that it is a repeat of what the page already knows (`self`).
#[inline(never)]
unsafe fn flush_owed() {
	if OWED & OWE_DEVICES != 0 && settled(send_devices()) {
		OWED &= !OWE_DEVICES;
	}
	if OWED & OWE_MIXER != 0 {
		let status = send_mixer(if GREETED { b"self" } else { b"user" });
		GREETED |= status == 0;
		if settled(status) {
			OWED &= !OWE_MIXER;
			LAST_SENT = now();
		}
	}
}

// ---- sounds ----

/// 1 kHz at 22,050 Hz, 16-bit stereo, 1 s: a 44-byte header and 88,200 bytes of samples. Stereo because an AC'97 driver such as ReactOS's
/// opens its wave device only for two channels (a mono format makes `waveOutOpen` fail).
const TONE_RATE: u32 = 22_050;
const TONE_BYTES: usize = 44 + 4 * TONE_RATE as usize;
/// The header, made when the module is built.
const TONE_HEADER: [u8; 44] = {
	let mut h = [0u8; 44];
	let data = 4 * TONE_RATE;
	let fields: [(usize, [u8; 4]); 11] = [
		(0, *b"RIFF"),
		(4, (36 + data).to_le_bytes()),
		(8, *b"WAVE"),
		(12, *b"fmt "),
		(16, 16u32.to_le_bytes()),
		(20, [1, 0, 2, 0]),
		(24, TONE_RATE.to_le_bytes()),
		(28, (4 * TONE_RATE).to_le_bytes()),
		(32, [4, 0, 16, 0]),
		(36, *b"data"),
		(40, data.to_le_bytes()),
	];
	let mut f = 0;
	while f < fields.len() {
		let mut i = 0;
		while i < 4 {
			h[fields[f].0 + i] = fields[f].1[i];
			i += 1;
		}
		f += 1;
	}
	h
};
/// One sample's step of the phase, in 2^-32 of a cycle: 1,000 cycles in 22,050 samples, so the pitch is 1,000 Hz to within a part in ten million.
const TONE_STEP: u32 = ((1_000u64 << 32) / TONE_RATE as u64) as u32;

unsafe fn make_tone() {
	if TONE_MADE {
		return;
	}
	TONE_MADE = true;
	let (head, samples) = TONE.split_at_mut(44);
	head.copy_from_slice(&TONE_HEADER);
	// A parabola per half cycle: a sine within about five percent whose zero crossings are the sine's own.
	let mut phase = 0u32;
	for frame in samples.as_chunks_mut::<4>().0 {
		let at = phase >> 16;
		let half = at & 0x7fff;
		let height = ((half * (0x8000 - half)) >> 14) as i32; // at most 2^14: half of full scale
		let sample = if at < 0x8000 { height } else { -height } as i16;
		let [low, high] = sample.to_le_bytes();
		*frame = [low, high, low, high];
		phase = phase.wrapping_add(TONE_STEP);
	}
}

/// Plays a sound by its name on the page's list: whether Windows took it, or `None` for a name that is not on the list.
#[inline(never)]
unsafe fn play(sound: &[u8]) -> Option<bool> {
	let (what, flags) = match sound {
		b"test" => {
			make_tone();
			(TONE.as_ptr(), SND_MEMORY)
		}
		b"asterisk" => (b"SystemAsterisk\0".as_ptr(), SND_ALIAS),
		b"exclamation" => (b"SystemExclamation\0".as_ptr(), SND_ALIAS),
		b"hand" => (b"SystemHand\0".as_ptr(), SND_ALIAS),
		_ => return None,
	};
	Some(PlaySoundA(what, 0, flags | SND_ASYNC | SND_NODEFAULT) != 0)
}

// ---- the table ----

unsafe extern "C" fn start(host: *const HostV1) -> u32 {
	if host.is_null() || ((*host).size as usize) < core::mem::size_of::<HostV1>() {
		return Status::Corrupt.raw();
	}
	HOST = host;
	OWED = OWE_DEVICES | OWE_MIXER;
	scan();
	Status::Ok.raw()
}

unsafe extern "C" fn message(body: *const u8, len: u32) -> u32 {
	if body.is_null() || len > 4096 {
		return Status::Corrupt.raw();
	}
	let bytes = core::slice::from_raw_parts(body, len as usize);
	match field(bytes, b"op").unwrap_or(b"") {
		b"set" => set(bytes),
		b"play" => {
			let sound = field(bytes, b"sound").unwrap_or(b"");
			let Some(ok) = play(sound) else {
				return Status::Corrupt.raw();
			};
			let out = Out::new(b"played");
			out.text(b"sound", sound);
			out.text(b"ok", if ok { b"1" } else { b"0" });
			out.send()
		}
		// What the page says about its own output is for the tray tool's window; the channel's module has nothing to do with it.
		b"host" | b"stats" => Status::Ok.raw(),
		#[cfg(feature = "probe")]
		b"probe" => probe::run(bytes),
		_ => Status::Unsupported.raw(),
	}
}

/// `audio set`: the master volume (a percent of the mixer's range), the master mute and the wave line's mute, written through the mixer and
/// answered with the mixer as it reads back. Without a mixer or the control a key names, it is refused.
#[inline(never)]
unsafe fn set(body: &[u8]) -> u32 {
	let master = number(body, b"master");
	let mute_of = |key: &[u8]| match field(body, key) {
		Some(b"0") => Some(0),
		Some(b"1") => Some(1),
		_ => None,
	};
	let (mute, wave_mute) = (mute_of(b"mastermute"), mute_of(b"wavemute"));
	if master.is_none() && mute.is_none() && wave_mute.is_none() {
		return Status::Corrupt.raw();
	}
	SELF_WRITE = true;
	SELF_AT = now();
	let mut done = true;
	if let Some(percent) = master {
		done &= write(&VOLUME[MASTER], raw_of(&VOLUME[MASTER], percent));
	}
	if let Some(on) = mute {
		done &= write(&MUTE[MASTER], on);
	}
	if let Some(on) = wave_mute {
		done &= write(&MUTE[WAVE], on);
	}
	if !done {
		return Status::Refused.raw();
	}
	let status = send_mixer(b"self");
	if Status::from_raw(status) == Status::Ok {
		LAST_SENT = now();
		DIRTY = false;
	}
	status
}

/// A change the guest made to its mixer, said to the page; whether it is finished with.
unsafe fn send_changed() -> bool {
	let status = send_mixer(b"user");
	GREETED |= status == 0;
	settled(status)
}

/// The page's `hello` arrived (or the link went down): when the page lists `audio`, it is told the devices and the mixer again, so a page that
/// switched Audio off and on, or reloaded, has them.
unsafe extern "C" fn link(state: u32, caps: *const u8, len: u32) -> u32 {
	if state == LINK_UP && !caps.is_null() && len <= 256 {
		let listed = core::slice::from_raw_parts(caps, len as usize);
		if listed.split(|&b| b == b',').any(|token| token == b"audio") {
			OWED = OWE_DEVICES | OWE_MIXER;
			flush_owed();
		}
	}
	Status::Ok.raw()
}

unsafe extern "C" fn window(msg: u32, _wparam: u32, _lparam: u32) -> u32 {
	match msg {
		MM_MIXM_CONTROL_CHANGE | MM_MIXM_LINE_CHANGE => {
			#[cfg(feature = "probe")]
			probe::counted(msg);
			let at = now();
			if SELF_WRITE && at.wrapping_sub(SELF_AT) < SELF_MS {
				return Status::Ok.raw();
			}
			SELF_WRITE = false;
			DIRTY = true;
			if at.wrapping_sub(LAST_SENT) >= MIXER_GAP_MS && OWED == 0 && send_changed() {
				DIRTY = false;
				LAST_SENT = at;
			}
			Status::Ok.raw()
		}
		WM_DEVICECHANGE => {
			// Devices came or went: rescan the mixer, and tell the page its devices and mixer again.
			scan();
			OWED |= OWE_DEVICES | OWE_MIXER;
			Status::Unsupported.raw()
		}
		_ => Status::Unsupported.raw(),
	}
}

unsafe extern "C" fn tick(now_ms: u32) -> u32 {
	if OWED != 0 {
		flush_owed();
	} else if DIRTY && now_ms.wrapping_sub(LAST_SENT) >= MIXER_GAP_MS && send_changed() {
		DIRTY = false;
		LAST_SENT = now_ms;
	}
	Status::Ok.raw()
}

unsafe extern "C" fn stop() {
	if MIXER != 0 {
		mixerClose(MIXER);
	}
	MIXER = 0;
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
	out.abi_major = ABI_MAJOR;
	out.abi_minor = ABI_MINOR;
	out.build_id = BUILD;
	out.name = padded(b"audio");
	out.version = 1;
	out.features = padded(FEATURES);
	Status::Ok.raw()
}

/// The channel's features this build offers: what `audio set` and `audio play` do is listed only when they work on the guest the kit
/// targets (docs/audio-probe.md).
const FEATURES: &[u8] = b"audio-set,audio-play";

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
		window: Some(window),
		tick: Some(tick),
		stop: Some(stop),
		link: Some(link),
	};
	host.table = core::ptr::addr_of!(TABLE) as usize as u32;
	host.table_len = TABLE.size;
	Status::Ok.raw()
}

// ---- the probe (a test build only) ----

/// `audio probe what=…`: reports what the guest's mixer and wave drivers answer, one fact or one line or control at a time, so the page
/// can walk through them (docs/audio-probe.md). Not in the product.
#[cfg(feature = "probe")]
mod probe {
	use super::*;

	/// What `find` saw at start: the component type of the line asked for, then the control's id, type, flags, range and name's first bytes.
	static mut SEEN: [[u32; 10]; 24] = [[0; 10]; 24];
	static mut SEEN_COUNT: usize = 0;

	pub unsafe fn seen(component: u32, control: &MixerControl, channels: u32, line_id: u32, line_controls: u32) {
		if let Some(row) = SEEN.get_mut(SEEN_COUNT) {
			let name = [control.name[0], control.name[1], control.name[2], control.name[3]];
			*row = [
				component,
				control.id,
				control.kind,
				control.flags,
				control.min,
				control.max,
				u32::from_le_bytes(name),
				channels,
				line_id,
				line_controls,
			];
			SEEN_COUNT += 1;
		}
	}

	static mut CONTROL_CHANGES: u32 = 0;
	static mut LINE_CHANGES: u32 = 0;
	static mut LAST_CHANGE_MS: u32 = 0;

	pub unsafe fn counted(msg: u32) {
		if msg == MM_MIXM_CONTROL_CHANGE {
			CONTROL_CHANGES += 1;
		} else {
			LINE_CHANGES += 1;
		}
		LAST_CHANGE_MS = now();
	}

	fn hex(n: u32, out: &mut [u8; 8]) -> &[u8] {
		for (i, slot) in out.iter_mut().enumerate() {
			let digit = ((n >> (28 - 4 * i)) & 15) as u8;
			*slot = if digit < 10 { b'0' + digit } else { b'a' + digit - 10 };
		}
		out
	}

	pub unsafe fn run(body: &[u8]) -> u32 {
		let out = Out::new(b"probe");
		let mut scratch = [0u8; 64];
		let mut digits = [0u8; 8];
		let what = field(body, b"what").unwrap_or(b"");
		let arg = number(body, b"arg").unwrap_or(0);
		out.text(b"what", what);
		match what {
			b"caps" => {
				out.num(b"mixers", mixerGetNumDevs());
				let mut caps: MixerCaps = core::mem::zeroed();
				out.num(
					b"mixrc",
					mixerGetDevCapsA(0, &mut caps, core::mem::size_of::<MixerCaps>() as u32),
				);
				out.text(b"mixname", clean(&caps.name, &mut scratch));
				out.text(b"mixver", hex(caps.version, &mut digits));
				out.num(b"mixdests", caps.dests);
				out.num(b"mixsupport", caps.support);
				out.num(b"handle", MIXER);
				out.num(b"lines", LINES);
			}
			b"wave" => {
				let mut out_caps: WaveOutCaps = core::mem::zeroed();
				out.num(b"outs", waveOutGetNumDevs());
				out.num(
					b"outrc",
					waveOutGetDevCapsA(0, &mut out_caps, core::mem::size_of::<WaveOutCaps>() as u32),
				);
				out.text(b"outname", clean(&out_caps.name, &mut scratch));
				out.text(b"outver", hex(out_caps.version, &mut digits));
				out.num(b"outformats", out_caps.formats);
				out.num(b"outsupport", out_caps.support);
				let mut in_caps: WaveInCaps = core::mem::zeroed();
				out.num(b"ins", waveInGetNumDevs());
				out.num(
					b"inrc",
					waveInGetDevCapsA(
						0,
						(&mut in_caps as *mut WaveInCaps).cast(),
						core::mem::size_of::<WaveInCaps>() as u32,
					),
				);
				out.text(b"inname", clean(&in_caps.name, &mut scratch));
				out.text(b"inver", hex(in_caps.version, &mut digits));
			}
			// A line: a destination by its number, or one of its sources.
			b"dest" | b"source" => {
				let mut line: MixerLine = core::mem::zeroed();
				line.size = core::mem::size_of::<MixerLine>() as u32;
				line.dest = number(body, b"dest").unwrap_or(0);
				let mut flags = GETLINEINFO_DESTINATION;
				if what == b"source" {
					line.source = arg;
					flags = GETLINEINFO_SOURCE;
				}
				out.num(b"rc", mixerGetLineInfoA(MIXER, &mut line, HMIXER | flags));
				out.num(b"dest", line.dest);
				out.num(b"source", line.source);
				out.num(b"id", line.id);
				out.text(b"comp", hex(line.component, &mut digits));
				out.num(b"channels", line.channels);
				out.num(b"conns", line.conns);
				out.num(b"controls", line.controls);
				out.text(b"name", clean(&line.name, &mut scratch));
			}
			// One control of a line, by the line's id, its number of controls (`n`) and the control's number (`index`), with its value read back.
			b"control" => {
				let mut line: MixerLine = core::mem::zeroed();
				line.size = core::mem::size_of::<MixerLine>() as u32;
				line.id = arg;
				line.controls = number(body, b"n").unwrap_or(0);
				line.channels = number(body, b"chan").unwrap_or(2);
				let mut list: [MixerControl; 16] = core::mem::zeroed();
				let found = controls_of(&line, &mut list);
				let at = number(body, b"index").unwrap_or(0) as usize;
				out.num(b"line", arg);
				out.num(b"count", found as u32);
				out.num(b"index", at as u32);
				if let Some(control) = list.get(at).filter(|_| at < found) {
					out.num(b"id", control.id);
					out.text(b"type", hex(control.kind, &mut digits));
					out.num(b"flags", control.flags);
					out.num(b"min", control.min);
					out.num(b"max", control.max);
					out.num(b"steps", control.steps);
					out.text(b"name", clean(&control.name, &mut scratch));
					out.num(b"chan", ctl_of(control, &line).channels);
				}
			}
			// One control's value by its id (`arg`) and channels (`chan`).
			b"value" => {
				let ctl = Ctl {
					id: arg,
					min: 0,
					max: 0xffff,
					channels: number(body, b"chan").unwrap_or(1),
				};
				match read(&ctl) {
					Some(value) => out.num(b"value", value),
					None => out.text(b"value", b"none"),
				}
			}
			// Writes one control by its id (`arg`): `value` is the raw number, `chan` the channels.
			b"write" => {
				let ctl = Ctl {
					id: arg,
					min: 0,
					max: 0xffff,
					channels: number(body, b"chan").unwrap_or(1),
				};
				SELF_WRITE = true;
				SELF_AT = now();
				out.text(
					b"ok",
					if write(&ctl, number(body, b"value").unwrap_or(0)) {
						b"1"
					} else {
						b"0"
					},
				);
				match read(&ctl) {
					Some(back) => out.num(b"back", back),
					None => out.text(b"back", b"none"),
				}
			}
			b"callbacks" => {
				out.num(b"control", CONTROL_CHANGES);
				out.num(b"line", LINE_CHANGES);
				out.num(b"msago", now().wrapping_sub(LAST_CHANGE_MS));
			}
			// The controls the module found at start: slot 0 the master, 1 the wave line; `kind` 0 is the volume, 1 the mute.
			b"slot" => {
				let slot = (number(body, b"slot").unwrap_or(0) & 1) as usize;
				let kind = number(body, b"kind").unwrap_or(0);
				let ctl = if kind == 0 { VOLUME[slot] } else { MUTE[slot] };
				out.num(b"id", ctl.id);
				out.num(b"min", ctl.min);
				out.num(b"max", ctl.max);
				out.num(b"chan", ctl.channels);
				if let Some(value) = number(body, b"value") {
					SELF_WRITE = true;
					SELF_AT = now();
					out.text(b"ok", if write(&ctl, value) { b"1" } else { b"0" });
				}
				match read(&ctl) {
					Some(back) => out.num(b"back", back),
					None => out.text(b"back", b"none"),
				}
			}
			b"seen" => {
				let at = number(body, b"index").unwrap_or(0) as usize;
				out.num(b"count", SEEN_COUNT as u32);
				if let Some(row) = SEEN.get(at) {
					for (key, value) in [
						&b"comp"[..],
						b"id",
						b"type",
						b"flags",
						b"min",
						b"max",
						b"name4",
						b"chan",
						b"line",
						b"lctrls",
					]
					.iter()
					.zip(row.iter())
					{
						out.num(key, *value);
					}
				}
			}
			// Looks for the lines and controls again, as a change of devices would.
			b"rescan" => {
				scan();
				out.num(b"lines", LINES);
				out.num(b"mastervol", VOLUME[MASTER].id);
				out.num(b"wavevol", VOLUME[WAVE].id);
			}
			// Tries ways to play the tone: `v` 1 is PlaySoundA as the product calls it, 2 without SND_ASYNC (it waits), 3 and 4 a direct
			// waveOutOpen of the mapper (-1) and of device 0 at `rate` Hz, writing the tone and waiting a second for it.
			b"playtry" => {
				make_tone();
				let v = number(body, b"v").unwrap_or(1);
				let rate = number(body, b"rate").unwrap_or(TONE_RATE);
				match v {
					1 => out.num(
						b"ret",
						PlaySoundA(TONE.as_ptr(), 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) as u32,
					),
					2 => out.num(b"ret", PlaySoundA(TONE.as_ptr(), 0, SND_MEMORY | SND_NODEFAULT) as u32),
					_ => {
						let channels = number(body, b"ch").unwrap_or(2);
						let format: [u32; 4] = [1 | (channels << 16), rate, rate * 2 * channels, (2 * channels) | (16 << 16)];
						let mut wave = 0u32;
						let device = if v == 3 { 0xffff_ffff } else { 0 };
						let rc = waveOutOpen(&mut wave, device, format.as_ptr().cast(), 0, 0, 0);
						out.num(b"open", rc);
						if rc == 0 {
							let mut header = [0u32; 8];
							header[0] = TONE.as_ptr() as u32 + 44;
							header[1] = number(body, b"len").unwrap_or(4 * TONE_RATE);
							out.num(b"prep", waveOutPrepareHeader(wave, header.as_mut_ptr(), 32));
							out.num(b"write", waveOutWrite(wave, header.as_mut_ptr(), 32));
							let start = now();
							let limit = number(body, b"wait").unwrap_or(1500);
							while now().wrapping_sub(start) < limit && core::ptr::read_volatile(&header[4]) & 1 == 0 {}
							out.num(b"waited", now().wrapping_sub(start));
							out.num(b"flags", header[4]);
							waveOutReset(wave);
							waveOutUnprepareHeader(wave, header.as_mut_ptr(), 32);
							out.num(b"close", waveOutClose(wave));
						}
					}
				}
			}
			// Writes the master volume through a second mixer handle with no callback, unstamped: what another program's change looks like.
			b"other" => {
				let mut handle = 0u32;
				out.num(b"open", mixerOpen(&mut handle, 0, 0, 0, 0));
				let mut values = [number(body, b"value").unwrap_or(0); 8];
				let ctl = VOLUME[MASTER];
				let mut request = details(&ctl, &mut values);
				out.num(b"set", mixerSetControlDetails(handle, &mut request, HMIXER));
				mixerClose(handle);
			}
			// Forgets the module's own stamp: the next notification is reported as the guest's.
			b"unstamp" => SELF_WRITE = false,
			_ => return Status::Unsupported.raw(),
		}
		out.send()
	}
}

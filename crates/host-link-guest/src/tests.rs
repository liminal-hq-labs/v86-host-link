// The helper's state machine against a fake port and a fake clipboard: the bytes it writes are read back with the codec's own parser.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![allow(
	clippy::unwrap_used,
	clippy::expect_used,
	clippy::indexing_slicing,
	clippy::panic
)]

use super::*;
use host_link_wire::{Output as MuxOut, ParseError};
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

/// What the parser saw of the packets: channel, id, more, payload length.
type Packets = Vec<(Channel, u32, bool, usize)>;

const CLIP_LANE: usize = 4 * 1024 * 1024 + 4096;

#[derive(Debug, Clone, PartialEq)]
struct Msg {
	channel: Channel,
	id: u32,
	op: String,
	fields: Vec<(String, String)>,
	data: Vec<u8>,
}

impl Msg {
	fn get(&self, key: &str) -> Option<&str> {
		self.fields
			.iter()
			.find(|(k, _)| k == key)
			.map(|(_, v)| v.as_str())
	}
}

#[derive(Default)]
struct FakePort {
	bytes: Vec<u8>,
	writes: Vec<usize>,
	fail: bool,
}

impl Port for FakePort {
	fn write(&mut self, bytes: &[u8]) -> bool {
		if self.fail {
			return false;
		}
		self.writes.push(bytes.len());
		self.bytes.extend_from_slice(bytes);
		true
	}
}

impl FakePort {
	/// Everything written since the last call, as messages, plus how many packets and the longest packet's payload.
	fn take(&mut self) -> (Vec<Msg>, Packets) {
		let bytes = std::mem::take(&mut self.bytes);
		decode(&bytes)
	}

	fn messages(&mut self) -> Vec<Msg> {
		self.take().0
	}
}

fn decode(bytes: &[u8]) -> (Vec<Msg>, Packets) {
	let mut payload = vec![0u8; MAX_PAYLOAD];
	let mut parser = Parser::new(&mut payload);
	let mut lanes: Vec<Vec<u8>> = (0..10)
		.map(|n| vec![0u8; if n < 5 { CLIP_LANE } else { 4096 }])
		.collect();
	let [a, b, c, d, e, f, g, h, i, j] = &mut lanes[..] else {
		unreachable!()
	};
	let mut mux = Mux::with_lanes([a, b, c, d, e, f, g, h, i, j], CLIP_LANE);
	let mut messages = Vec::new();
	let mut packets: Packets = Vec::new();
	parser.feed(bytes, |event| match event {
		Event::Packet {
			channel,
			id,
			more,
			payload,
		} => {
			packets.push((channel, id, more, payload.len()));
			match mux.push(channel, id, more, payload) {
				MuxOut::Message { channel, id, body } => messages.push(Msg {
					channel,
					id,
					op: String::from_utf8_lossy(body.op()).to_string(),
					fields: body
						.fields()
						.map(|(k, v)| {
							(
								String::from_utf8_lossy(k).to_string(),
								String::from_utf8_lossy(v).to_string(),
							)
						})
						.collect(),
					data: body.data().to_vec(),
				}),
				MuxOut::Error { code, .. } => panic!("the helper wrote a bad message: {code:?}"),
				MuxOut::None => {}
			}
		}
		Event::Error(error) => panic!("the helper wrote a bad frame: {error:?}"),
		_ => {}
	});
	(messages, packets)
}

#[derive(Default)]
struct FakeClip {
	seq: u32,
	text: Option<Vec<u8>>,
	rtf: Option<Vec<u8>>,
	dib: Option<Vec<u8>>,
	staged: Vec<(Format, Vec<u8>)>,
	stage_ok: bool,
	commit_ok: bool,
	commits: u32,
	discards: u32,
	reads: u32,
}

impl FakeClip {
	fn new() -> FakeClip {
		FakeClip {
			seq: 7,
			stage_ok: true,
			commit_ok: true,
			..FakeClip::default()
		}
	}

	/// An application copies: one change of the sequence, however many messages the viewer gets.
	fn copy(&mut self, text: Option<&str>, rtf: Option<&str>, dib: Option<Vec<u8>>) {
		self.seq += 1;
		self.text = text.map(|t| t.as_bytes().to_vec());
		self.rtf = rtf.map(|t| t.as_bytes().to_vec());
		self.dib = dib;
	}

	fn slot(&mut self, format: Format) -> &mut Option<Vec<u8>> {
		match format {
			Format::Text => &mut self.text,
			Format::Rtf => &mut self.rtf,
			Format::Dib => &mut self.dib,
		}
	}
}

impl Clipboard for FakeClip {
	fn sequence(&mut self) -> u32 {
		self.seq
	}
	fn size(&mut self, format: Format) -> Option<usize> {
		self.slot(format).as_ref().map(Vec::len)
	}
	fn read(&mut self, format: Format, out: &mut [u8]) -> Option<usize> {
		self.reads += 1;
		let data = self.slot(format).clone()?;
		out.get_mut(..data.len())?.copy_from_slice(&data);
		Some(data.len())
	}
	fn stage(&mut self, format: Format, data: &[u8]) -> bool {
		if self.stage_ok {
			self.staged.push((format, data.to_vec()));
		}
		self.stage_ok
	}
	fn commit(&mut self) -> Option<u32> {
		if !self.commit_ok {
			return None;
		}
		self.commits += 1;
		let staged = std::mem::take(&mut self.staged);
		self.text = None;
		self.rtf = None;
		self.dib = None;
		for (format, data) in staged {
			*self.slot(format) = Some(data);
		}
		// Emptying and setting four formats moves the number by more than one, as ReactOS does.
		self.seq += 5;
		Some(self.seq)
	}
	fn discard(&mut self) {
		self.discards += 1;
		self.staged.clear();
	}
}

struct Rig {
	payload: Vec<u8>,
	lanes: Vec<Vec<u8>>,
	kit: Vec<Vec<u8>>,
	tx: Vec<u8>,
}

impl Rig {
	fn new() -> Rig {
		Rig {
			payload: vec![0; MAX_PAYLOAD],
			lanes: vec![
				vec![0; 1024],
				vec![0; CLIP_LANE],
				vec![0; 256],
				vec![0; 256],
				vec![0; 256],
			],
			kit: (0..5).map(|_| vec![0; 1024]).collect(),
			tx: vec![0; CLIP_LANE],
		}
	}

	/// A helper with a lane for each of the kit's channels, as `HOSTLINK.EXE` builds it.
	fn kit_helper(&mut self) -> Helper<'_> {
		let [ctl, clip, file, time, display] = &mut self.lanes[..] else {
			unreachable!()
		};
		let [a, b, c, d, e] = &mut self.kit[..] else {
			unreachable!()
		};
		Helper::with_kit_lanes(
			Buffers {
				payload: &mut self.payload,
				lanes: [ctl, clip, file, time, display],
				tx: &mut self.tx,
			},
			[a, b, c, d, e],
			CLIP_LANE as u32,
		)
	}

	fn helper(&mut self) -> Helper<'_> {
		let [ctl, clip, file, time, display] = &mut self.lanes[..] else {
			unreachable!()
		};
		Helper::new(
			Buffers {
				payload: &mut self.payload,
				lanes: [ctl, clip, file, time, display],
				tx: &mut self.tx,
			},
			CLIP_LANE as u32,
		)
	}
}

/// What the page sends: messages as packets, with ids counted per direction.
struct Page {
	next: u32,
}

impl Page {
	fn message(
		&mut self,
		channel: Channel,
		op: &str,
		fields: &[(&str, &str)],
		data: &[u8],
	) -> Vec<u8> {
		let mut head = vec![0u8; 1024];
		let mut w = BodyWriter::new(&mut head, op.as_bytes()).unwrap();
		for (k, v) in fields {
			w.put(k.as_bytes(), v.as_bytes()).unwrap();
		}
		let n = w.finish(&[]).unwrap();
		head.truncate(n);
		head.extend_from_slice(data);
		let mut out = vec![0u8; head.len() + (head.len() / MAX_PAYLOAD + 2) * 80];
		let n = encode_message(&mut out, channel, self.next, &head).unwrap();
		self.next += 1;
		out.truncate(n);
		out
	}

	fn hello(&mut self) -> Vec<u8> {
		self.message(
			Channel::Ctl,
			"hello",
			&[
				("proto", "1"),
				("role", "page"),
				("app", "host-link/0.1.0"),
				("caps", "clip,file,time,display"),
			],
			&[],
		)
	}
}

/// Drives a rig to a quiet state: the helper has said hello and the page has answered it.
fn joined(rig: &mut Rig, f: impl FnOnce(&mut Helper<'_>, &mut FakeClip, &mut FakePort, &mut Page)) {
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	while helper.pump(&mut port, &mut clip) {}
	let first = port.messages();
	assert_eq!(first.len(), 1);
	helper.on_bytes(&page.hello(), &mut clip, 1000);
	while helper.pump(&mut port, &mut clip) {}
	port.messages();
	assert!(helper.session());
	f(&mut helper, &mut clip, &mut port, &mut page);
}

fn settle(helper: &mut Helper<'_>, clip: &mut FakeClip, now: u32) {
	helper.on_clipboard_change(now);
	helper.tick(clip, now + DEBOUNCE_MS);
}

fn drain(helper: &mut Helper<'_>, clip: &mut FakeClip, port: &mut FakePort) {
	let mut guard = 0;
	while helper.pump(port, clip) {
		guard += 1;
		assert!(guard < 10_000);
	}
}

#[test]
fn the_helper_says_hello_with_a_one_packet_window() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	helper.start(&mut clip);
	assert!(helper.busy());
	while helper.pump(&mut port, &mut clip) {}
	let messages = port.messages();
	let hello = &messages[0];
	assert_eq!((hello.channel, hello.op.as_str()), (Channel::Ctl, "hello"));
	assert_eq!(hello.get("proto"), Some("1"));
	assert_eq!(hello.get("role"), Some("guest"));
	assert_eq!(hello.get("window"), Some("4352"));
	assert_eq!(hello.get("caps"), Some("clip"));
	assert_eq!(hello.get("max"), Some(CLIP_LANE.to_string().as_str()));
}

#[test]
fn a_page_hello_is_answered_and_opens_the_session_without_a_credit() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		// The hello of a page that restarted: answered again, still no credit for it.
		helper.on_bytes(&page.hello(), clip, 2000);
		drain(helper, clip, port);
		let messages = port.messages();
		assert_eq!(messages.len(), 1);
		assert_eq!(messages[0].op, "hello");
		assert_eq!(helper.counters().credits, 0);
	});
}

#[test]
fn every_packet_gets_a_credit_of_the_bytes_it_took() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let frame = page.message(Channel::Clip, "get", &[("seq", "1"), ("fmt", "text")], &[]);
		helper.on_bytes(&frame, clip, 1500);
		drain(helper, clip, port);
		let messages = port.messages();
		let credit = messages.iter().find(|m| m.op == "credit").unwrap();
		assert_eq!(credit.get("n"), Some(frame.len().to_string().as_str()));
		// Two packets in two reads: a credit for each.
		let a = page.message(Channel::Clip, "get", &[("seq", "1"), ("fmt", "text")], &[]);
		helper.on_bytes(&a, clip, 1600);
		helper.on_bytes(&a, clip, 1601);
		drain(helper, clip, port);
		let credits: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "credit")
			.collect();
		assert_eq!(credits.len(), 2);
	});
}

#[test]
fn a_frame_split_across_reads_is_credited_once_it_is_whole() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let frame = page.message(Channel::Clip, "get", &[("seq", "1"), ("fmt", "text")], &[]);
		let (a, b) = frame.split_at(20);
		helper.on_bytes(a, clip, 1500);
		drain(helper, clip, port);
		assert!(port.messages().iter().all(|m| m.op != "credit"));
		helper.on_bytes(b, clip, 1501);
		drain(helper, clip, port);
		let credits: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "credit")
			.collect();
		assert_eq!(credits.len(), 1);
		assert_eq!(credits[0].get("n"), Some(frame.len().to_string().as_str()));
	});
}

#[test]
fn a_copy_makes_one_offer_and_sends_its_text_and_rtf() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, _| {
		clip.copy(Some("Zoë — café\r\nline two"), Some("{\\rtf1 hi}"), None);
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		let messages = port.messages();
		let ops: Vec<_> = messages
			.iter()
			.map(|m| (m.channel, m.op.as_str()))
			.collect();
		assert_eq!(
			ops,
			vec![
				(Channel::Clip, "offer"),
				(Channel::Clip, "data"),
				(Channel::Clip, "data")
			]
		);
		let seq = clip.seq.to_string();
		assert_eq!(messages[0].get("seq"), Some(seq.as_str()));
		assert_eq!(messages[0].get("text"), Some("24"));
		assert_eq!(messages[0].get("rtf"), Some("10"));
		assert_eq!(messages[0].get("dib"), None);
		assert_eq!(messages[0].get("source"), Some("user"));
		assert_eq!(
			(messages[1].get("fmt"), messages[1].data.as_slice()),
			(Some("text"), "Zoë — café\r\nline two".as_bytes())
		);
		assert_eq!(
			(messages[2].get("fmt"), messages[2].data.as_slice()),
			(Some("rtf"), b"{\\rtf1 hi}".as_slice())
		);
	});
}

#[test]
fn the_doubled_text_message_makes_no_second_offer() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, _| {
		clip.copy(Some("once"), None, None);
		// Two WM_DRAWCLIPBOARD, 15 ms apart, one sequence number: one offer.
		helper.on_clipboard_change(2000);
		helper.on_clipboard_change(2015);
		helper.tick(clip, 2030);
		// And a straggler after the offer, as the log showed.
		helper.on_clipboard_change(2031);
		helper.tick(clip, 2070);
		drain(helper, clip, port);
		let offers = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "offer")
			.count();
		assert_eq!(offers, 1);
		assert_eq!(helper.counters().offers, 1);
	});
}

#[test]
fn what_was_on_the_clipboard_before_the_helper_started_is_not_offered() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	clip.copy(Some("old"), None, None);
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.on_bytes(&page.hello(), &mut clip, 10);
	// The message SetClipboardViewer sends on joining.
	settle(&mut helper, &mut clip, 20);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().iter().all(|m| m.op != "offer"));
}

#[test]
fn nothing_is_offered_before_the_page_has_said_hello_or_while_clipboard_sharing_is_paused() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	clip.copy(Some("nobody listening"), None, None);
	settle(&mut helper, &mut clip, 100);
	while helper.pump(&mut port, &mut clip) {}
	assert!(port.messages().iter().all(|m| m.op != "offer"));

	helper.on_bytes(&page.hello(), &mut clip, 200);
	let pause = page.message(Channel::Ctl, "pause", &[("channel", "clip")], &[]);
	helper.on_bytes(&pause, &mut clip, 201);
	clip.copy(Some("sharing is off"), None, None);
	settle(&mut helper, &mut clip, 300);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().iter().all(|m| m.op != "offer"));

	let resume = page.message(Channel::Ctl, "resume", &[("channel", "clip")], &[]);
	helper.on_bytes(&resume, &mut clip, 400);
	clip.copy(Some("sharing is on"), None, None);
	settle(&mut helper, &mut clip, 500);
	drain(&mut helper, &mut clip, &mut port);
	assert_eq!(
		port.messages().iter().filter(|m| m.op == "offer").count(),
		1
	);
}

#[test]
fn a_big_copy_is_offered_and_waits_for_a_get() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let big = "x".repeat(TEXT_AUTO_MAX + 1);
		clip.copy(Some(&big), None, Some(vec![9; 3000]));
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		let messages = port.messages();
		assert_eq!(messages.len(), 1, "an offer and nothing else");
		assert_eq!(
			messages[0].get("text"),
			Some((TEXT_AUTO_MAX + 1).to_string().as_str())
		);
		assert_eq!(messages[0].get("dib"), Some("3000"));
		let seq = clip.seq.to_string();
		let get = page.message(Channel::Clip, "get", &[("seq", &seq), ("fmt", "dib")], &[]);
		helper.on_bytes(&get, clip, 2100);
		drain(helper, clip, port);
		let messages = port.messages();
		let data = messages.iter().find(|m| m.op == "data").unwrap();
		assert_eq!((data.get("fmt"), data.data.len()), (Some("dib"), 3000));
	});
}

#[test]
fn a_one_mebibyte_message_goes_out_one_packet_at_a_time() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let big: String = (0..(1 << 20) / 8)
			.map(|n| std::format!("{n:06}\r\n"))
			.collect();
		assert_eq!(big.len(), 1 << 20);
		clip.copy(Some(&big), None, None);
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		port.messages();
		let seq = clip.seq.to_string();
		let get = page.message(Channel::Clip, "get", &[("seq", &seq), ("fmt", "text")], &[]);
		helper.on_bytes(&get, clip, 2100);
		let mut calls = 0;
		while helper.pump(port, clip) {
			calls += 1;
		}
		let (messages, packets) = port.take();
		let data = messages.iter().find(|m| m.op == "data").unwrap();
		assert_eq!(data.data, big.as_bytes());
		let data_packets: Vec<_> = packets
			.iter()
			.filter(|p| p.0 == Channel::Clip && p.3 > 0)
			.collect();
		assert!(data_packets.len() >= 256);
		assert!(data_packets.iter().all(|p| p.3 <= MAX_PAYLOAD));
		assert!(
			data_packets[..data_packets.len() - 1].iter().all(|p| p.2),
			"M on all but the last"
		);
		assert!(!data_packets[data_packets.len() - 1].2);
		assert!(
			calls >= 256,
			"one packet per call, so the port is read in between"
		);
	});
}

#[test]
fn a_get_for_a_clipboard_that_changed_or_has_no_such_format_is_refused() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		clip.copy(Some("a"), None, None);
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		port.messages();
		let seq = clip.seq;
		let stale = page.message(
			Channel::Clip,
			"get",
			&[("seq", &(seq - 1).to_string()), ("fmt", "text")],
			&[],
		);
		let absent = page.message(
			Channel::Clip,
			"get",
			&[("seq", &seq.to_string()), ("fmt", "rtf")],
			&[],
		);
		helper.on_bytes(&stale, clip, 2100);
		helper.on_bytes(&absent, clip, 2101);
		drain(helper, clip, port);
		let reasons: Vec<_> = port
			.messages()
			.iter()
			.filter(|m| m.op == "refused")
			.map(|m| m.get("reason").unwrap().to_string())
			.collect();
		assert_eq!(reasons, vec!["changed", "absent"]);
	});
}

#[test]
fn a_set_gathers_its_parts_then_writes_the_clipboard_once_and_says_ok() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "41"), ("formats", "text,rtf,dib")],
			&[],
		);
		helper.on_bytes(&set, clip, 3000);
		for (fmt, data) in [
			("text", &b"Zo\xC3\xAB"[..]),
			("rtf", b"{\\rtf1}"),
			("dib", &[1, 2, 3, 4]),
		] {
			assert_eq!(clip.commits, 0, "nothing is written before the last part");
			let part = page.message(Channel::Clip, "part", &[("seq", "41"), ("fmt", fmt)], data);
			helper.on_bytes(&part, clip, 3001);
		}
		assert_eq!(clip.commits, 1);
		assert_eq!(clip.text.as_deref(), Some("Zoë".as_bytes()));
		assert_eq!(clip.rtf.as_deref(), Some(&b"{\\rtf1}"[..]));
		assert_eq!(clip.dib.as_deref(), Some(&[1u8, 2, 3, 4][..]));
		drain(helper, clip, port);
		let ok: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "ok")
			.collect();
		assert_eq!(ok.len(), 1);
		assert_eq!(ok[0].get("seq"), Some("41"));
		assert_eq!(helper.counters().sets, 1);
	});
}

#[test]
fn the_helpers_own_clipboard_write_is_not_offered_back() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "1"), ("formats", "text")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "1"), ("fmt", "text")],
			b"from the page",
		);
		helper.on_bytes(&set, clip, 3000);
		helper.on_bytes(&part, clip, 3001);
		// The viewer messages for our own write, several of them, arrive after the commit.
		helper.on_clipboard_change(3002);
		helper.on_clipboard_change(3010);
		helper.tick(clip, 3040);
		drain(helper, clip, port);
		let ops: Vec<_> = port.messages().into_iter().map(|m| m.op).collect();
		assert!(ops.contains(&"ok".to_string()));
		assert!(!ops.contains(&"offer".to_string()), "{ops:?}");
		// The next copy by anyone else is offered.
		clip.copy(Some("next"), None, None);
		settle(helper, clip, 4000);
		drain(helper, clip, port);
		assert_eq!(
			port.messages().iter().filter(|m| m.op == "offer").count(),
			1
		);
	});
}

#[test]
fn a_set_that_cannot_be_done_is_refused_and_leaves_nothing_behind() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		clip.stage_ok = false;
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "5"), ("formats", "text")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "5"), ("fmt", "text")],
			b"x",
		);
		helper.on_bytes(&set, clip, 3000);
		helper.on_bytes(&part, clip, 3001);
		clip.stage_ok = true;
		clip.commit_ok = false;
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "6"), ("formats", "text")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "6"), ("fmt", "text")],
			b"x",
		);
		helper.on_bytes(&set, clip, 3100);
		helper.on_bytes(&part, clip, 3101);
		// A part of a set that was never announced, and a set with no known format.
		let stray = page.message(
			Channel::Clip,
			"part",
			&[("seq", "9"), ("fmt", "text")],
			b"x",
		);
		let empty = page.message(
			Channel::Clip,
			"set",
			&[("seq", "10"), ("formats", "bitmap")],
			&[],
		);
		helper.on_bytes(&stray, clip, 3200);
		helper.on_bytes(&empty, clip, 3201);
		drain(helper, clip, port);
		let refused: Vec<_> = port
			.messages()
			.iter()
			.filter(|m| m.op == "refused")
			.map(|m| {
				(
					m.get("seq").unwrap().to_string(),
					m.get("reason").unwrap().to_string(),
				)
			})
			.collect();
		let want = [
			("5", "failed"),
			("6", "busy"),
			("9", "no-set"),
			("10", "no-formats"),
		];
		assert_eq!(
			refused,
			want.iter()
				.map(|(a, b)| (a.to_string(), b.to_string()))
				.collect::<Vec<_>>()
		);
		assert!(clip.text.is_none());
		assert_eq!(helper.counters().refusals, 4);
	});
}

#[test]
fn a_part_over_its_limit_is_refused_before_it_is_staged() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "2"), ("formats", "text")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "2"), ("fmt", "text")],
			&vec![b'a'; TEXT_MAX + 1],
		);
		helper.on_bytes(&set, clip, 3000);
		helper.on_bytes(&part, clip, 3001);
		drain(helper, clip, port);
		let messages = port.messages();
		let refused = messages.iter().find(|m| m.op == "refused").unwrap();
		assert_eq!(refused.get("reason"), Some("too-large"));
		assert!(clip.staged.is_empty());
	});
}

#[test]
fn a_one_mebibyte_set_arrives_whole() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let big: Vec<u8> = (0..1usize << 20).map(|n| b'a' + (n % 26) as u8).collect();
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "3"), ("formats", "text")],
			&[],
		);
		helper.on_bytes(&set, clip, 3000);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "3"), ("fmt", "text")],
			&big,
		);
		// One packet at a time, as the page sends them, each credited.
		let mut taken_credits = 0;
		for chunk in part.chunks(4142) {
			helper.on_bytes(chunk, clip, 3001);
			drain(helper, clip, port);
			taken_credits += port.messages().iter().filter(|m| m.op == "credit").count();
		}
		assert!(taken_credits >= 256);
		assert_eq!(clip.text.as_deref(), Some(&big[..]));
	});
}

#[test]
fn credits_for_a_burst_of_packets_are_never_lost() {
	// The shell may read several packets before it writes once: every byte taken must still be credited, or the page waits for ever.
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let big: Vec<u8> = (0..200_000usize).map(|n| b'a' + (n % 26) as u8).collect();
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "9"), ("formats", "text")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "9"), ("fmt", "text")],
			&big,
		);
		let total = set.len() + part.len();
		helper.on_bytes(&set, clip, 3000);
		for chunk in part.chunks(4142) {
			helper.on_bytes(chunk, clip, 3001);
		}
		drain(helper, clip, port);
		let credited: u32 = port
			.messages()
			.iter()
			.filter(|m| m.op == "credit")
			.map(|m| m.get("n").unwrap().parse::<u32>().unwrap())
			.sum();
		assert_eq!(credited as usize, total);
		assert_eq!(helper.counters().lost, 0);
		assert_eq!(clip.text.as_deref(), Some(&big[..]));
	});
}

#[test]
fn a_set_of_any_size_is_written_and_acknowledged() {
	for size in [1usize, 1_000, 4_000, 4_001, 100_000] {
		let mut rig = Rig::new();
		joined(&mut rig, |helper, clip, port, page| {
			let text: Vec<u8> = (0..size).map(|n| b'a' + (n % 26) as u8).collect();
			let set = page.message(
				Channel::Clip,
				"set",
				&[("seq", "5"), ("formats", "text")],
				&[],
			);
			let part = page.message(
				Channel::Clip,
				"part",
				&[("seq", "5"), ("fmt", "text")],
				&text,
			);
			helper.on_bytes(&set, clip, 3000);
			for chunk in part.chunks(4142) {
				helper.on_bytes(chunk, clip, 3001);
				drain(helper, clip, port);
			}
			assert_eq!(clip.text.as_deref(), Some(&text[..]), "size {size}");
			let oks = port.messages().iter().filter(|m| m.op == "ok").count();
			assert_eq!(oks, 1, "size {size}");
		});
	}
}

#[test]
fn a_tool_hears_how_the_clipboard_stands_and_can_send_it_again() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let status = |helper: &mut Helper<'_>| {
			helper.broker_request(7, &encoded("status", &[], &[]), |_| true);
			tasks(helper)
				.into_iter()
				.find(|(task, _)| task.kind == TaskKind::Window)
				.map(|(_, bytes)| body_of(&bytes))
				.unwrap()
		};
		let before = status(helper);
		assert_eq!(
			(before.op.as_str(), before.get("clip")),
			("status", Some("on"))
		);
		assert_eq!(before.get("offers"), Some("0"));
		assert_eq!(before.get("offer_ago"), None);
		clip.copy(Some("Zoë"), None, None);
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		port.messages();
		helper.tick(clip, 5500);
		let after = status(helper);
		assert_eq!(after.get("offers"), Some("1"));
		assert_eq!(after.get("offer_ago"), Some("3"));
		assert_eq!(after.get("offer_text"), Some("4"));
		// The same clipboard is offered again when a tool asks, and the helper's own write counts too.
		helper.broker_request(7, &encoded("clipsend", &[], &[]), |_| true);
		tasks(helper);
		helper.tick(clip, 6000);
		drain(helper, clip, port);
		let again: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "offer")
			.collect();
		assert_eq!(again.len(), 1);
		assert_eq!(status(helper).get("offers"), Some("2"));
		// A page that has switched the clipboard off gets a refusal, and the status says so.
		let hello = page.message(
			Channel::Ctl,
			"hello",
			&[
				("proto", "1"),
				("role", "page"),
				("app", "host-link/0.1.0"),
				("caps", "time"),
			],
			&[],
		);
		helper.on_bytes(&hello, clip, 7000);
		assert_eq!(status(helper).get("clip"), Some("off"));
		helper.broker_request(7, &encoded("clipsend", &[], &[]), |_| true);
		let refused = tasks(helper)
			.into_iter()
			.map(|(_, bytes)| body_of(&bytes))
			.next_back()
			.unwrap();
		assert_eq!(
			(refused.op.as_str(), refused.get("code")),
			("error", Some("refused"))
		);
	});
}

#[test]
fn a_new_hello_mid_transfer_drops_the_old_work_and_the_helper_carries_on() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		// A set with one part in and one to come, and a big message half sent.
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "8"), ("formats", "text,rtf")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "8"), ("fmt", "text")],
			b"half",
		);
		helper.on_bytes(&set, clip, 3000);
		helper.on_bytes(&part, clip, 3001);
		let big = "y".repeat(TEXT_AUTO_MAX);
		clip.copy(Some(&big), None, None);
		settle(helper, clip, 3100);
		helper.pump(port, clip);
		helper.pump(port, clip);
		helper.pump(port, clip);
		assert!(helper.busy());
		let discards = clip.discards;

		// The page is reloaded: a new hello.
		helper.on_bytes(&page.hello(), clip, 3200);
		assert!(clip.discards > discards, "the staged part is dropped");
		drain(helper, clip, port);
		let (messages, _) = port.take();
		assert_eq!(
			messages.last().map(|m| m.op.as_str()),
			Some("hello"),
			"answered, and the rest of the old message is not sent"
		);
		assert_eq!(clip.commits, 0);

		// The old set's other part arriving now is refused, a new copy is offered.
		let late = page.message(
			Channel::Clip,
			"part",
			&[("seq", "8"), ("fmt", "rtf")],
			b"{}",
		);
		helper.on_bytes(&late, clip, 3300);
		clip.copy(Some("after"), None, None);
		settle(helper, clip, 3400);
		drain(helper, clip, port);
		let ops: Vec<_> = port.messages().into_iter().map(|m| m.op).collect();
		assert!(ops.contains(&"refused".to_string()));
		assert!(ops.contains(&"offer".to_string()));
	});
}

#[test]
fn a_set_whose_parts_stop_coming_is_dropped_and_the_page_is_told() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "8"), ("formats", "text,rtf")],
			&[],
		);
		let part = page.message(
			Channel::Clip,
			"part",
			&[("seq", "8"), ("fmt", "text")],
			b"half",
		);
		helper.on_bytes(&set, clip, 3000);
		helper.on_bytes(&part, clip, 3001);
		// An empty credit is due every KEEPALIVE_MS while the parts are awaited.
		assert!(helper.next_due(3002).is_some_and(|due| due <= KEEPALIVE_MS));
		helper.tick(clip, 3001 + SET_TIMEOUT_MS - 1);
		assert_eq!(clip.staged.len(), 1);
		helper.tick(clip, 3001 + SET_TIMEOUT_MS);
		assert!(clip.staged.is_empty());
		assert_eq!(helper.next_due(20_000), None);
		drain(helper, clip, port);
		let told: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "refused")
			.collect();
		assert_eq!(told.len(), 1);
		assert_eq!(told[0].get("reason"), Some("timeout"));
		assert_eq!(told[0].get("seq"), Some("8"));
	});
}

#[test]
fn an_empty_credit_goes_out_while_a_set_is_awaited() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let set = page.message(
			Channel::Clip,
			"set",
			&[("seq", "2"), ("formats", "text")],
			&[],
		);
		helper.on_bytes(&set, clip, 3000);
		drain(helper, clip, port);
		port.messages();
		for step in 1..=4u32 {
			helper.tick(clip, 3000 + step * KEEPALIVE_MS);
		}
		drain(helper, clip, port);
		let credits: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "credit")
			.collect();
		assert_eq!(credits.len(), 4);
		assert!(credits.iter().all(|m| m.get("n") == Some("0")));
		// Nothing goes out when no set is awaited.
		helper.on_bytes(
			&page.message(
				Channel::Clip,
				"part",
				&[("seq", "2"), ("fmt", "text")],
				b"x",
			),
			clip,
			6000,
		);
		drain(helper, clip, port);
		port.messages();
		helper.tick(clip, 9000);
		drain(helper, clip, port);
		assert!(port
			.messages()
			.iter()
			.all(|m| m.op != "credit" || m.get("n") != Some("0")));
	});
}

#[test]
fn a_frame_given_up_still_credits_its_bytes() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let frame = page.message(
			Channel::Clip,
			"part",
			&[("seq", "1"), ("fmt", "text")],
			&vec![b'z'; 3000],
		);
		helper.on_bytes(&frame[..1000], clip, 5000);
		helper.tick(clip, 5000 + PARTIAL_MS);
		drain(helper, clip, port);
		let messages = port.messages();
		let credited: u32 = messages
			.iter()
			.filter(|m| m.op == "credit")
			.map(|m| m.get("n").unwrap().parse::<u32>().unwrap())
			.sum();
		assert_eq!(credited, 1000);
		assert!(messages
			.iter()
			.any(|m| m.op == "error" && m.get("code") == Some("malformed")));
	});
}

#[test]
fn a_half_frame_with_nothing_more_coming_is_given_up_so_the_next_hello_parses() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let frame = page.message(
			Channel::Clip,
			"part",
			&[("seq", "1"), ("fmt", "text")],
			&vec![b'z'; 3000],
		);
		helper.on_bytes(&frame[..1000], clip, 5000);
		helper.tick(clip, 5000 + PARTIAL_MS - 1);
		helper.tick(clip, 5000 + PARTIAL_MS);
		helper.on_bytes(&page.hello(), clip, 7000);
		drain(helper, clip, port);
		assert_eq!(
			port.messages().last().map(|m| m.op.clone()),
			Some("hello".to_string())
		);
	});
}

#[test]
fn a_bad_crc_is_answered_with_an_error_and_noise_is_ignored() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let mut frame = page.message(Channel::Clip, "get", &[("seq", "1"), ("fmt", "text")], &[]);
		let last = frame.len() - 1;
		frame[last] ^= 1;
		helper.on_bytes(b"C:\\> dir\r\n", clip, 6000);
		helper.on_bytes(&frame, clip, 6001);
		drain(helper, clip, port);
		let messages = port.messages();
		let error = messages.iter().find(|m| m.op == "error").unwrap();
		assert_eq!(error.get("code"), Some("crc"));
		assert!(
			messages.iter().any(|m| m.op == "credit"),
			"the bytes were still taken off the port"
		);
		assert_eq!(helper.counters().errors_sent, 1);
	});
}

#[test]
fn unknown_channels_and_ops_are_answered_once_and_ignored() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let file = page.message(Channel::File, "begin", &[("id", "1")], &[]);
		let weird = page.message(Channel::Clip, "frobnicate", &[], &[]);
		helper.on_bytes(&file, clip, 6000);
		helper.on_bytes(&weird, clip, 6001);
		drain(helper, clip, port);
		let codes: Vec<_> = port
			.messages()
			.iter()
			.filter(|m| m.op == "error")
			.map(|m| m.get("code").unwrap().to_string())
			.collect();
		assert_eq!(codes, vec!["unknown", "unknown"]);
	});
}

#[test]
fn a_newer_protocol_is_answered_with_version_and_the_helper_stays_quiet() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	while helper.pump(&mut port, &mut clip) {}
	port.messages();
	let hello = page.message(
		Channel::Ctl,
		"hello",
		&[("proto", "2"), ("role", "page")],
		&[],
	);
	helper.on_bytes(&hello, &mut clip, 10);
	while helper.pump(&mut port, &mut clip) {}
	let messages = port.messages();
	assert_eq!(messages.len(), 1);
	assert_eq!(messages[0].get("code"), Some("version"));
	assert!(!helper.session());
}

#[test]
fn a_failed_port_stops_the_helper_without_a_panic() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, _| {
		clip.copy(Some("x"), None, None);
		settle(helper, clip, 2000);
		port.fail = true;
		let mut guard = 0;
		while helper.pump(port, clip) {
			guard += 1;
			assert!(guard < 100);
		}
		assert!(helper.failed());
		assert!(!helper.busy());
	});
}

#[test]
fn the_bye_ends_the_session_and_garbage_never_panics() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		let mut noise = Vec::new();
		let mut x = 0x1234_5678u32;
		for _ in 0..20_000 {
			x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
			noise.push((x >> 24) as u8);
		}
		for chunk in noise.chunks(333) {
			helper.on_bytes(chunk, clip, 9000);
			drain(helper, clip, port);
			port.bytes.clear();
		}
		let _ = ParseError::Trailer { offset: 0 };
		// A frame starts at the start of a line, so the noise's last line is ended first.
		helper.on_bytes(b"\r\n", clip, 9050);
		let bye = page.message(Channel::Ctl, "bye", &[], &[]);
		helper.on_bytes(&bye, clip, 9100);
		assert!(!helper.session());
	});
}

fn hello_with(page: &mut Page, caps: Option<&str>) -> Vec<u8> {
	let mut fields = vec![("proto", "1"), ("role", "page"), ("app", "host-link/0.1.0")];
	if let Some(caps) = caps {
		fields.push(("caps", caps));
	}
	page.message(Channel::Ctl, "hello", &fields, &[])
}

#[test]
fn the_page_caps_are_read_without_failing() {
	use caps::{Feature, PageCaps};
	let caps = PageCaps::parse(
		b"clip,clip-html,audio,audio.2,audio-set,wat,Bad,,x.1,x.100,power-shutdown,sys-future",
	);
	assert!(caps.has_channel(Channel::Clip, 1));
	assert!(!caps.has_channel(Channel::Clip, 2));
	assert!(caps.has_channel(Channel::Audio, 1) && caps.has_channel(Channel::Audio, 2));
	assert!(!caps.has_channel(Channel::File, 1));
	assert!(!caps.has_channel(Channel::Unknown, 1));
	assert!(caps.has_feature(Feature::ClipHtml) && caps.has_feature(Feature::AudioSet));
	assert!(caps.has_feature(Feature::PowerShutdown));
	assert!(!caps.has_feature(Feature::ClipPng) && !caps.has_feature(Feature::SysCpu));
	let mine = PageCaps::parse(b"audio,audio.2,audio.3,clip");
	assert_eq!(mine.common_version(&caps, Channel::Audio), 2);
	assert_eq!(mine.common_version(&caps, Channel::Clip), 1);
	assert_eq!(mine.common_version(&caps, Channel::Sys), 0);
	assert_eq!(
		PageCaps::parse(b"audio.2").common_version(&PageCaps::parse(b"audio"), Channel::Audio),
		0
	);
	assert_eq!(
		PageCaps::parse(b"clip.31").common_version(&PageCaps::parse(b"clip.31"), Channel::Clip),
		31
	);
	// Versions no helper speaks are not kept.
	assert_eq!(
		PageCaps::parse(b"clip.99").common_version(&PageCaps::parse(b"clip.99"), Channel::Clip),
		0
	);
	assert_eq!(PageCaps::parse(b""), PageCaps::NONE);
}

#[test]
fn a_value_at_the_limit_and_garbage_are_read_without_a_panic() {
	use caps::PageCaps;
	let mut value = std::vec::Vec::new();
	for _ in 0..16 {
		value.extend_from_slice(b"zzzzzzzzzzzzzzz,");
	}
	assert_eq!(value.len(), 256);
	assert_eq!(PageCaps::parse(&value), PageCaps::NONE);
	let mut seed = 12345u32;
	for _ in 0..10_000 {
		let mut junk = [0u8; 40];
		for byte in junk.iter_mut() {
			seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
			*byte = b"ab.-,29 Z\0\xff"[(seed >> 16) as usize % 11];
		}
		let _ = PageCaps::parse(&junk);
	}
}

#[test]
fn the_helpers_caps_are_built_in_a_fixed_buffer() {
	use caps::{CapsBuf, CAPS_MAX};
	let mut caps = CapsBuf::new();
	assert!(caps.push("clip") && caps.push("clip-html") && caps.push("audio.2"));
	assert!(!caps.push("clip"), "a token twice");
	assert!(!caps.push("Bad") && !caps.push("") && !caps.push("a,b") && !caps.push("audio.1"));
	assert_eq!(caps.as_bytes(), b"clip,clip-html,audio.2");
	let mut full = CapsBuf::new();
	for i in 0..15u8 {
		let name = [b'a' + i; 16];
		assert!(full.push(std::str::from_utf8(&name).unwrap()));
	}
	assert!(full.push("z"));
	assert_eq!(full.as_bytes().len(), CAPS_MAX);
	assert!(!full.push("y"), "past the limit");
	assert_eq!(full.as_bytes().len(), CAPS_MAX);
	let mut mods = CapsBuf::new();
	assert!(mods.push_item("HLAUDIO/0.1.0") && mods.push_item("HLSYS/0.1.0"));
	assert!(!mods.push_item("has space") && !mods.push_item("a,b"));
	assert_eq!(mods.as_bytes(), b"HLAUDIO/0.1.0,HLSYS/0.1.0");
}

#[test]
fn the_hello_lists_the_set_caps_and_mods_and_today_it_is_unchanged() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut caps = caps::CapsBuf::new();
	for token in ["clip", "clip-html", "audio", "audio-set"] {
		assert!(caps.push(token));
	}
	let mut mods = caps::CapsBuf::new();
	assert!(mods.push_item("HLAUDIO/0.1.0"));
	helper.set_caps(caps);
	helper.set_mods(mods);
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	let hello = port.messages().remove(0);
	assert_eq!(hello.get("caps"), Some("clip,clip-html,audio,audio-set"));
	assert_eq!(hello.get("mods"), Some("HLAUDIO/0.1.0"));
	// The hello keeps its key order and has no `mods` when there are none.
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	let hello = port.messages().remove(0);
	let keys: Vec<&str> = hello.fields.iter().map(|(k, _)| k.as_str()).collect();
	assert_eq!(
		keys,
		["op", "proto", "role", "app", "caps", "window", "max"]
	);
}

#[test]
fn a_page_that_does_not_list_clip_gets_no_offer_and_a_refusal() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	helper.on_bytes(&hello_with(&mut page, Some("file,time")), &mut clip, 1000);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	assert!(helper.session());
	assert!(!helper.page_caps().has_channel(Channel::Clip, 1));
	clip.copy(Some("secret"), None, None);
	settle(&mut helper, &mut clip, 2000);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().iter().all(|m| m.channel == Channel::Ctl));
	assert_eq!(helper.counters().offers, 0);
	let get = page.message(Channel::Clip, "get", &[("seq", "1"), ("fmt", "text")], &[]);
	helper.on_bytes(&get, &mut clip, 2100);
	drain(&mut helper, &mut clip, &mut port);
	let messages = port.messages();
	let refused: Vec<_> = messages
		.iter()
		.filter(|m| m.channel == Channel::Ctl && m.op == "error")
		.collect();
	assert_eq!(refused.len(), 1);
	assert_eq!(refused[0].get("code"), Some("refused"));
	assert_eq!(clip.reads, 0);
}

#[test]
fn clip_turned_off_by_a_new_hello_stops_offers_and_on_again_resumes_them() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		clip.copy(Some("one"), None, None);
		settle(helper, clip, 2000);
		drain(helper, clip, port);
		assert_eq!(helper.counters().offers, 1);
		port.messages();
		helper.on_bytes(&hello_with(page, Some("file,time")), clip, 3000);
		drain(helper, clip, port);
		port.messages();
		clip.copy(Some("two"), None, None);
		settle(helper, clip, 4000);
		drain(helper, clip, port);
		assert_eq!(helper.counters().offers, 1);
		helper.on_bytes(&hello_with(page, Some("clip")), clip, 5000);
		drain(helper, clip, port);
		port.messages();
		clip.copy(Some("three"), None, None);
		settle(helper, clip, 6000);
		drain(helper, clip, port);
		assert_eq!(helper.counters().offers, 2);
	});
}

#[test]
fn a_page_hello_with_no_caps_is_the_first_pages_four_channels() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.on_bytes(&hello_with(&mut page, None), &mut clip, 1000);
	assert!(helper.page_caps().has_channel(Channel::Clip, 1));
	assert!(helper.page_caps().has_channel(Channel::Display, 1));
	assert!(!helper.page_caps().has_channel(Channel::Audio, 1));
}

#[test]
fn the_kit_channels_are_still_answered_unknown_once_by_a_helper_with_five_lanes() {
	let mut rig = Rig::new();
	joined(&mut rig, |helper, clip, port, page| {
		for channel in [
			Channel::Audio,
			Channel::Power,
			Channel::Sys,
			Channel::Log,
			Channel::Pointer,
		] {
			let frame = page.message(channel, "get", &[], &[]);
			helper.on_bytes(&frame, clip, 3000);
			drain(helper, clip, port);
			let errors: Vec<_> = port
				.messages()
				.into_iter()
				.filter(|m| m.op == "error")
				.collect();
			assert_eq!(errors.len(), 1, "{channel:?}");
			assert_eq!(errors[0].get("code"), Some("unknown"));
		}
	});
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Channel modules and the broker
// ---------------------------------------------------------------------------------------------------------------------------------

use crate::broker::{parse_channels, Broker};
use crate::modules::{Modules, Refusal};
use crate::{Task, TaskKind};

/// Everything the helper has queued for its shell, with the bodies.
fn tasks(helper: &mut Helper<'_>) -> Vec<(Task, Vec<u8>)> {
	let mut out = Vec::new();
	let mut buffer = vec![0u8; 2048];
	while let Some(task) = helper.next_task(&mut buffer) {
		out.push((task, buffer[..task.len].to_vec()));
	}
	out
}

fn body_of(bytes: &[u8]) -> Msg {
	let body = Body::parse(bytes).unwrap();
	Msg {
		channel: Channel::Ctl,
		id: 0,
		op: String::from_utf8_lossy(body.op()).to_string(),
		fields: body
			.fields()
			.map(|(k, v)| {
				(
					String::from_utf8_lossy(k).to_string(),
					String::from_utf8_lossy(v).to_string(),
				)
			})
			.collect(),
		data: body.data().to_vec(),
	}
}

fn encoded(op: &str, fields: &[(&str, &str)], data: &[u8]) -> Vec<u8> {
	let mut out = vec![0u8; 2048];
	let mut w = BodyWriter::new(&mut out, op.as_bytes()).unwrap();
	for (k, v) in fields {
		w.put(k.as_bytes(), v.as_bytes()).unwrap();
	}
	let n = w.finish(data).unwrap();
	out.truncate(n);
	out
}

/// A kit helper with a module on `sys` (feature `sys-cpu`), joined by a page listing `page_caps`.
fn with_sys_module(
	rig: &mut Rig,
	page_caps: &str,
	f: impl FnOnce(&mut Helper<'_>, &mut FakeClip, &mut FakePort, &mut Page),
) {
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	assert_eq!(
		helper.add_module(b"HLTEST", b"sys", 1, b"sys-cpu"),
		Ok(Channel::Sys)
	);
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	let first = port.messages();
	assert_eq!(first[0].get("caps"), Some("clip,sys,sys-cpu"));
	assert_eq!(first[0].get("mods"), Some("HLTEST/0.1.0"));
	helper.on_bytes(&hello_with(&mut page, Some(page_caps)), &mut clip, 1000);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	// The modules' `link` task for that hello is the shell's, not these tests'.
	assert_eq!(tasks(&mut helper).len(), 1);
	f(&mut helper, &mut clip, &mut port, &mut page);
}

#[test]
fn a_module_adds_its_channel_its_features_and_its_file_to_the_hello() {
	let mut modules = Modules::new();
	assert_eq!(modules.caps().as_bytes(), b"clip");
	assert!(modules.mods().is_empty());
	assert_eq!(
		modules.add(b"HLAUDIO", b"audio", 1, b"audio-set,audio-play"),
		Ok(Channel::Audio)
	);
	assert_eq!(
		modules.add(b"HLSYS", b"sys", 1, b"sys-cpu"),
		Ok(Channel::Sys)
	);
	assert_eq!(
		modules.caps().as_bytes(),
		b"clip,audio,audio-set,audio-play,sys,sys-cpu"
	);
	assert_eq!(modules.mods().as_bytes(), b"HLAUDIO/0.1.0,HLSYS/0.1.0");
	assert!(
		modules.owns(Channel::Audio) && modules.owns(Channel::Sys) && !modules.owns(Channel::Log)
	);
	assert_eq!(modules.count(), 2);
}

#[test]
fn a_module_is_refused_for_the_reasons_the_helper_logs_and_nothing_changes() {
	let mut modules = Modules::new();
	assert_eq!(
		modules.add(b"HLCLIP", b"clip", 1, b""),
		Err(Refusal::Channel)
	);
	for name in [&b"ctl"[..], b"file", b"display", b"nonsense", b""] {
		assert_eq!(modules.add(b"HLX", name, 1, b""), Err(Refusal::Channel));
	}
	assert_eq!(modules.add(b"", b"sys", 1, b""), Err(Refusal::Stem));
	assert_eq!(
		modules.add(b"TOOLONGNAME", b"sys", 1, b""),
		Err(Refusal::Stem)
	);
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 0, b""),
		Err(Refusal::Version)
	);
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 32, b""),
		Err(Refusal::Version)
	);
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 1, b"audio-set"),
		Err(Refusal::Features)
	);
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 1, b"sys"),
		Err(Refusal::Features)
	);
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 1, b"sys-cpu,Bad"),
		Err(Refusal::Features)
	);
	assert_eq!(modules.caps().as_bytes(), b"clip");
	assert!(modules.mods().is_empty() && modules.count() == 0);
	assert_eq!(modules.add(b"HLTEST", b"sys", 1, b""), Ok(Channel::Sys));
	assert_eq!(
		modules.add(b"HLSYS", b"sys", 1, b""),
		Err(Refusal::Duplicate)
	);
	assert_eq!(modules.caps().as_bytes(), b"clip,sys");
	assert_eq!(modules.mods().as_bytes(), b"HLTEST/0.1.0");
	for (n, text) in [
		Refusal::Channel,
		Refusal::Duplicate,
		Refusal::Version,
		Refusal::Features,
		Refusal::Stem,
		Refusal::NoRoom,
	]
	.into_iter()
	.map(|r| r.text())
	.enumerate()
	{
		assert!(!text.is_empty(), "{n}");
	}
}

#[test]
fn the_most_modules_and_the_caps_limit_refuse_a_module() {
	let mut modules = Modules::new();
	// Six slots: the kit's five channels (the pointer's module too) and one spare, which a second module for a channel cannot use.
	assert_eq!(crate::modules::MAX_MODULES, 6);
	for (stem, name) in [
		(&b"A"[..], &b"audio"[..]),
		(b"B", b"power"),
		(b"C", b"sys"),
		(b"D", b"log"),
		(b"E", b"pointer"),
	] {
		assert!(modules.add(stem, name, 1, b"").is_ok());
	}
	assert_eq!(modules.count(), 5);
	assert_eq!(modules.add(b"F", b"sys", 1, b""), Err(Refusal::Duplicate));
	assert_eq!(modules.count(), 5);
}

#[test]
fn the_page_message_on_a_module_channel_reaches_the_module_and_a_window_copy_follows() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, port, page| {
		assert_eq!(helper.subscribers(), 0);
		let get = page.message(Channel::Sys, "get", &[], &[]);
		helper.on_bytes(&get, clip, 1100);
		let queued = tasks(helper);
		assert_eq!(queued.len(), 1);
		assert_eq!(queued[0].0.kind, TaskKind::Module);
		assert_eq!(queued[0].0.channel, Channel::Sys);
		assert_eq!(body_of(&queued[0].1).op, "get");
		// The credit still goes: a packet taken is a packet credited, whoever it was for.
		drain(helper, clip, port);
		assert_eq!(
			port.messages().iter().filter(|m| m.op == "credit").count(),
			1
		);
	});
}

#[test]
fn a_time_module_is_listed_with_its_feature_and_gets_the_pages_time_set() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	assert_eq!(
		helper.add_module(b"HLTIME", b"time", 1, b"time-zone"),
		Ok(Channel::Time)
	);
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	let first = port.messages();
	assert_eq!(first[0].get("caps"), Some("clip,time,time-zone"));
	assert_eq!(first[0].get("mods"), Some("HLTIME/0.1.0"));
	helper.on_bytes(
		&hello_with(&mut page, Some("clip,time,time-zone")),
		&mut clip,
		1000,
	);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	tasks(&mut helper);
	let set = page.message(
		Channel::Time,
		"set",
		&[
			("local", "2026-12-04T12:14:00.000"),
			("utc", "1796404440000"),
			("zone", "America/Toronto"),
		],
		&[],
	);
	helper.on_bytes(&set, &mut clip, 1100);
	let queued = tasks(&mut helper);
	assert_eq!(queued.len(), 1);
	assert_eq!(queued[0].0.kind, TaskKind::Module);
	assert_eq!(queued[0].0.channel, Channel::Time);
	let body = body_of(&queued[0].1);
	assert_eq!(body.op, "set");
	assert_eq!(body.get("zone"), Some("America/Toronto"));
}

#[test]
fn a_tool_subscribed_to_time_can_ask_the_page_for_time_set() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys,time", |helper, clip, port, _| {
		subscribe(helper, 0x40, "time");
		let mut ask = [0u8; 16];
		let len = crate::time::ask_body(&mut ask).unwrap();
		helper.broker_request(
			0x40,
			&encoded("send", &[("channel", "time")], &ask[..len]),
			|_| true,
		);
		// Nothing but the copy to other subscribers (none): no error comes back to the asker.
		assert!(tasks(helper)
			.iter()
			.all(|(_, bytes)| body_of(bytes).op != "error"));
		drain(helper, clip, port);
		let sent: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.channel == Channel::Time)
			.collect();
		assert_eq!(sent.len(), 1);
		assert_eq!(sent[0].op, "ask");
	});
}

#[test]
fn a_time_ask_is_refused_when_the_page_did_not_list_time() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, _, _, _| {
		subscribe(helper, 0x40, "time");
		let mut ask = [0u8; 16];
		let len = crate::time::ask_body(&mut ask).unwrap();
		helper.broker_request(
			0x40,
			&encoded("send", &[("channel", "time")], &ask[..len]),
			|_| true,
		);
		let queued = tasks(helper);
		assert_eq!(body_of(&queued[0].1).get("code"), Some("refused"));
	});
}

#[test]
fn a_module_channel_the_page_did_not_list_is_refused_and_one_no_module_serves_is_unknown() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip", |helper, clip, port, page| {
		helper.on_bytes(&page.message(Channel::Sys, "get", &[], &[]), clip, 1100);
		helper.on_bytes(
			&page.message(Channel::Audio, "set", &[("master", "50")], &[]),
			clip,
			1101,
		);
		assert!(tasks(helper).is_empty());
		drain(helper, clip, port);
		let errors: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "error")
			.collect();
		assert_eq!(errors.len(), 2);
		assert_eq!(errors[0].get("code"), Some("refused"));
		assert_eq!(errors[1].get("code"), Some("unknown"));
	});
}

#[test]
fn a_module_answers_through_the_helper_only_to_a_page_that_listed_the_channel() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.add_module(b"HLTEST", b"sys", 1, b"").unwrap();
	helper.start(&mut clip);
	let info = encoded("info", &[("os", "HLTEST")], &[]);
	// No session yet.
	assert_eq!(helper.module_send(b"sys", &info), Status::Refused);
	helper.on_bytes(&hello_with(&mut page, Some("clip")), &mut clip, 1000);
	assert_eq!(helper.module_send(b"sys", &info), Status::Refused);
	helper.on_bytes(&hello_with(&mut page, Some("clip,sys")), &mut clip, 1001);
	assert_eq!(helper.module_send(b"sys", &info), Status::Ok);
	// A channel no module serves, a name that is not a channel, and bytes that are not a body.
	assert_eq!(helper.module_send(b"audio", &info), Status::Refused);
	assert_eq!(helper.module_send(b"nope", &info), Status::Refused);
	assert_eq!(helper.module_send(b"sys", b"not a body"), Status::Corrupt);
	drain(&mut helper, &mut clip, &mut port);
	let sent: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.channel == Channel::Sys)
		.collect();
	assert_eq!(sent.len(), 1);
	assert_eq!(sent[0].op, "info");
	assert_eq!(sent[0].get("os"), Some("HLTEST"));
}

#[test]
fn a_module_status_becomes_the_pages_error_reply() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, port, _| {
		helper.module_result(5, Status::Ok);
		helper.module_result(6, Status::Unsupported);
		helper.module_result(7, Status::Corrupt);
		helper.module_result(8, Status::TooLarge);
		helper.module_result(9, Status::Refused);
		helper.module_result(10, Status::Internal);
		drain(helper, clip, port);
		let codes: Vec<(String, String)> = port
			.messages()
			.into_iter()
			.filter(|m| m.op == "error")
			.map(|m| {
				(
					m.get("code").unwrap().to_string(),
					m.get("id").unwrap().to_string(),
				)
			})
			.collect();
		let want = [
			("unknown", "6"),
			("malformed", "7"),
			("too-large", "8"),
			("refused", "9"),
			("refused", "10"),
		];
		assert_eq!(
			codes,
			want.iter()
				.map(|(c, i)| (c.to_string(), i.to_string()))
				.collect::<Vec<_>>()
		);
	});
}

fn subscribe(helper: &mut Helper<'_>, from: u32, channels: &str) -> Vec<(Task, Vec<u8>)> {
	helper.broker_request(
		from,
		&encoded("subscribe", &[("channels", channels)], &[]),
		|_| true,
	);
	tasks(helper)
}

#[test]
fn a_subscriber_is_told_its_channels_and_the_link_state_at_once() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys,log", |helper, _, _, _| {
		let queued = subscribe(helper, 0x40, "audio,ctl,clip,bogus,sys");
		assert_eq!(queued.len(), 2);
		assert_eq!(queued[0].0.kind, TaskKind::Window);
		assert_eq!(queued[0].0.id, 0x40);
		let reply = body_of(&queued[0].1);
		assert_eq!(reply.op, "subscribed");
		// The clipboard is never carried and a name that is no channel is left out.
		assert_eq!(reply.get("n"), Some("1"));
		assert_eq!(queued[1].0.kind, TaskKind::Windows);
		assert_eq!(queued[1].0.slots, 1);
		let link = body_of(&queued[1].1);
		assert_eq!(
			(link.op.as_str(), link.get("state"), link.get("caps")),
			("link", Some("up"), Some("clip,sys,log"))
		);
	});
}

#[test]
fn a_subscriber_hears_the_link_come_and_go() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	let queued = subscribe(&mut helper, 0x50, "ctl");
	assert_eq!(body_of(&queued[1].1).get("state"), Some("down"));
	helper.on_bytes(&hello_with(&mut page, Some("clip,audio")), &mut clip, 1000);
	let queued = tasks(&mut helper);
	let kinds: Vec<_> = queued.iter().map(|(t, _)| t.kind).collect();
	// The page's own hello is copied (it is a ctl message) and the link goes up with the page's caps.
	assert_eq!(kinds, [TaskKind::Windows, TaskKind::Windows]);
	let copy = body_of(&queued[1].1);
	assert_eq!(
		(copy.op.as_str(), copy.get("channel"), copy.get("dir")),
		("msg", Some("ctl"), Some("in"))
	);
	assert_eq!(body_of(&copy.data).op, "hello");
	let link = body_of(&queued[0].1);
	assert_eq!(
		(link.get("state"), link.get("caps")),
		(Some("up"), Some("clip,audio"))
	);
	helper.on_bytes(
		&page.message(Channel::Ctl, "bye", &[], &[]),
		&mut clip,
		2000,
	);
	let queued = tasks(&mut helper);
	let down = body_of(&queued[0].1);
	assert_eq!(
		(down.op.as_str(), down.get("state"), down.get("caps")),
		("link", Some("down"), Some(""))
	);
}

#[test]
fn only_the_subscribed_channels_are_copied_and_the_copy_says_which_way_it_went() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, _, page| {
		subscribe(helper, 0x40, "sys");
		subscribe(helper, 0x41, "log");
		helper.on_bytes(&page.message(Channel::Sys, "get", &[], &[]), clip, 1100);
		let queued = tasks(helper);
		assert_eq!(queued.len(), 2);
		let copy = &queued[1];
		assert_eq!((copy.0.kind, copy.0.slots), (TaskKind::Windows, 0b01));
		let wrapper = body_of(&copy.1);
		assert_eq!(
			(wrapper.get("channel"), wrapper.get("dir")),
			(Some("sys"), Some("in"))
		);
		assert_eq!(body_of(&wrapper.data).op, "get");
		// What a module sends goes the other way.
		assert_eq!(
			helper.module_send(b"sys", &encoded("info", &[("os", "x")], b"data")),
			Status::Ok
		);
		let queued = tasks(helper);
		assert_eq!(queued.len(), 1);
		let wrapper = body_of(&queued[0].1);
		assert_eq!(
			(wrapper.get("channel"), wrapper.get("dir")),
			(Some("sys"), Some("out"))
		);
		let inner = body_of(&wrapper.data);
		assert_eq!(
			(inner.op.as_str(), inner.data.as_slice()),
			("info", &b"data"[..])
		);
	});
}

#[test]
fn at_most_four_windows_subscribe_and_a_fifth_is_told_full() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, _, _, _| {
		for window in 1..=4 {
			let queued = subscribe(helper, window, "sys");
			assert_eq!(
				body_of(&queued[0].1).get("n"),
				Some(window.to_string().as_str())
			);
		}
		let queued = subscribe(helper, 5, "sys");
		assert_eq!(queued.len(), 1);
		assert_eq!(queued[0].0.id, 5);
		assert_eq!(body_of(&queued[0].1).get("code"), Some("full"));
		assert_eq!(helper.subscribers(), 4);
		// A window already there may change what it listens to.
		let queued = subscribe(helper, 3, "log,sys");
		assert_eq!(body_of(&queued[0].1).get("n"), Some("4"));
		assert_eq!(helper.subscribers(), 4);
	});
}

#[test]
fn a_window_that_is_gone_is_dropped_before_the_next_request() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, _, _, _| {
		for window in 1..=4 {
			subscribe(helper, window, "sys");
		}
		helper.broker_request(9, &encoded("subscribe", &[("channels", "sys")], &[]), |w| {
			w != 2 && w != 3
		});
		let queued = tasks(helper);
		assert_eq!(body_of(&queued[0].1).op, "subscribed");
		assert_eq!(body_of(&queued[0].1).get("n"), Some("3"));
		assert_eq!(helper.subscribers(), 3);
		helper.drop_subscriber(9);
		assert_eq!(helper.subscribers(), 2);
		assert_eq!(helper.subscriber(0), 1);
		assert_eq!(helper.subscriber(3), 4);
	});
}

#[test]
fn a_tool_may_send_only_on_a_channel_it_subscribed_to_and_never_the_clipboard() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys,log", |helper, clip, port, _| {
		subscribe(helper, 0x40, "sys,log,ctl,power");
		subscribe(helper, 0x41, "sys");
		let send = |helper: &mut Helper<'_>, from: u32, channel: &str, inner: &[u8]| {
			helper.broker_request(
				from,
				&encoded("send", &[("channel", channel)], inner),
				|_| true,
			);
			tasks(helper)
		};
		let ok = encoded("get", &[], &[]);
		// An unsubscribed channel, the clipboard, files, the link's own control, a channel the page did not list, an unknown name.
		for channel in ["audio", "clip", "file", "ctl", "power", "bogus"] {
			let queued = send(helper, 0x40, channel, &ok);
			assert_eq!(queued.len(), 1, "{channel}");
			let code = body_of(&queued[0].1);
			assert_eq!(code.op, "error", "{channel}");
			assert!(
				matches!(code.get("code"), Some("refused" | "unknown")),
				"{channel}"
			);
		}
		// Bytes that are not a body.
		let queued = send(helper, 0x40, "sys", b"junk");
		assert_eq!(body_of(&queued[0].1).get("code"), Some("malformed"));
		// A window that never subscribed.
		let queued = send(helper, 0x99, "sys", &ok);
		assert_eq!(body_of(&queued[0].1).get("code"), Some("refused"));
		// The one that works goes to the page and is copied to the other subscriber, not back to its sender.
		let queued = send(helper, 0x40, "sys", &ok);
		assert_eq!(queued.len(), 1);
		assert_eq!(
			(queued[0].0.kind, queued[0].0.slots),
			(TaskKind::Windows, 0b10)
		);
		drain(helper, clip, port);
		let sent: Vec<_> = port
			.messages()
			.into_iter()
			.filter(|m| m.channel == Channel::Sys)
			.collect();
		assert_eq!(sent.len(), 1);
		assert_eq!(sent[0].op, "get");
	});
}

#[test]
fn an_unsubscribed_window_hears_nothing_more_and_a_bad_request_is_answered() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, _, page| {
		subscribe(helper, 0x40, "sys");
		helper.broker_request(0x40, &encoded("unsubscribe", &[], &[]), |_| true);
		let queued = tasks(helper);
		assert_eq!(body_of(&queued[0].1).op, "unsubscribed");
		assert_eq!(helper.subscribers(), 0);
		helper.on_bytes(&page.message(Channel::Sys, "get", &[], &[]), clip, 1100);
		assert_eq!(tasks(helper).len(), 1);
		helper.broker_request(0x40, &encoded("wat", &[], &[]), |_| true);
		assert_eq!(body_of(&tasks(helper)[0].1).get("code"), Some("unknown"));
		helper.broker_request(0x40, b"not a body", |_| true);
		assert_eq!(body_of(&tasks(helper)[0].1).get("code"), Some("malformed"));
		helper.broker_request(0, &encoded("subscribe", &[], &[]), |_| true);
		assert!(tasks(helper).is_empty());
	});
}

#[test]
fn the_queue_never_overflows_and_counts_what_it_drops() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, _, page| {
		subscribe(helper, 0x40, "sys");
		for n in 0..200 {
			helper.on_bytes(&page.message(Channel::Sys, "get", &[], &[]), clip, 1100 + n);
		}
		let queued = tasks(helper);
		assert!(queued.len() < 400 && !queued.is_empty());
		assert!(helper.counters().lost > 0);
		// Once drained it takes more.
		helper.on_bytes(&page.message(Channel::Sys, "get", &[], &[]), clip, 3000);
		assert_eq!(tasks(helper).len(), 2);
	});
}

#[test]
fn the_helpers_own_log_waits_for_a_page_that_listed_log() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.log(1, b"HLSYS.DLL refused: another build");
	helper.log(0, b"HLAUDIO.DLL refused: missing");
	helper.on_bytes(&hello_with(&mut page, Some("clip,log")), &mut clip, 1000);
	drain(&mut helper, &mut clip, &mut port);
	let lines: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.channel == Channel::Log)
		.collect();
	assert_eq!(lines.len(), 2);
	assert_eq!(
		(lines[0].get("level"), lines[0].get("src")),
		(Some("warn"), Some("hostlink"))
	);
	assert_eq!(lines[0].data, b"HLSYS.DLL refused: another build");
	assert_eq!(lines[1].get("level"), Some("error"));
	// Said once: a second hello repeats nothing; with a session open a line goes straight out.
	helper.on_bytes(&hello_with(&mut page, Some("clip,log")), &mut clip, 1001);
	helper.log(2, b"started");
	drain(&mut helper, &mut clip, &mut port);
	let lines: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.channel == Channel::Log)
		.collect();
	assert_eq!(lines.len(), 1);
	assert_eq!(lines[0].data, b"started");
	// A page that did not list `log` is sent nothing; the kept lines wait for one that does.
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.log(1, b"early");
	helper.on_bytes(&hello_with(&mut page, Some("clip")), &mut clip, 1000);
	helper.log(1, b"later");
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().iter().all(|m| m.channel != Channel::Log));
	helper.on_bytes(&hello_with(&mut page, Some("clip,log")), &mut clip, 1001);
	drain(&mut helper, &mut clip, &mut port);
	let lines: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.channel == Channel::Log)
		.collect();
	assert_eq!(lines.len(), 1);
	assert_eq!(lines[0].data, b"early");
}

#[test]
fn the_kit_lanes_leave_clipboard_traffic_and_unlisted_channels_as_they_were() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.on_bytes(&hello_with(&mut page, None), &mut clip, 1000);
	// With no module, every kit channel is still `unknown`, once for the message.
	for channel in [
		Channel::Audio,
		Channel::Power,
		Channel::Sys,
		Channel::Log,
		Channel::Pointer,
	] {
		helper.on_bytes(&page.message(channel, "get", &[], &[]), &mut clip, 1100);
	}
	drain(&mut helper, &mut clip, &mut port);
	let codes: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.op == "error")
		.map(|m| m.get("code").unwrap().to_string())
		.collect();
	assert_eq!(codes, ["unknown"; 5]);
}

#[test]
fn channel_lists_parse_to_the_channels_the_broker_carries() {
	let mask = parse_channels(b"log,audio,clip,file,,zzz,ctl,sys,pointer,power,sys");
	let want: u16 = [
		Channel::Ctl,
		Channel::Power,
		Channel::Pointer,
		Channel::Audio,
		Channel::Sys,
		Channel::Log,
	]
	.iter()
	.map(|c| 1u16 << c.index().unwrap())
	.sum();
	assert_eq!(mask, want);
	assert_eq!(parse_channels(b""), 0);
}

#[test]
fn the_broker_keeps_slots_and_sweeps() {
	let mut broker = Broker::new();
	// Window 0 is a free slot, not a window.
	assert_eq!(broker.subscribe(0, 1), Ok(0));
	assert_eq!(broker.slot_of(0), None);
	assert_eq!(broker.count(), 0);
	assert!(!broker.unsubscribe(0));
	broker.remove_slot(9);
	assert_eq!(broker.window(9), 0);
	assert_eq!(broker.slots_for(Channel::Unknown), 0);
	assert_eq!(broker.all_slots(), 0);
	assert_eq!(broker.sweep(|_| false), 0);
}

#[test]
fn the_helper_repeats_its_hello_each_second_until_a_page_answers_and_gives_up_after_five() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	helper.start(&mut clip);
	helper.tick(&mut clip, 10_000);
	drain(&mut helper, &mut clip, &mut port);
	assert_eq!(
		port.messages().iter().filter(|m| is_hello_msg(m)).count(),
		1
	);
	assert_eq!(helper.next_due(10_000), Some(HELLO_RETRY_MS));
	helper.tick(&mut clip, 10_000 + HELLO_RETRY_MS - 1);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().is_empty());
	let mut now = 10_000;
	for _ in 0..HELLO_RETRIES {
		now += HELLO_RETRY_MS;
		helper.tick(&mut clip, now);
		drain(&mut helper, &mut clip, &mut port);
		assert_eq!(
			port.messages().iter().filter(|m| is_hello_msg(m)).count(),
			1
		);
	}
	now += HELLO_RETRY_MS;
	helper.tick(&mut clip, now);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().is_empty());
	assert_eq!(helper.next_due(now), None);
}

#[test]
fn a_page_hello_ends_the_repeats() {
	let mut rig = Rig::new();
	let mut helper = rig.helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	helper.tick(&mut clip, 0);
	helper.tick(&mut clip, HELLO_RETRY_MS);
	helper.on_bytes(&page.hello(), &mut clip, HELLO_RETRY_MS + 1);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	helper.tick(&mut clip, 5 * HELLO_RETRY_MS);
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().iter().all(|m| !is_hello_msg(m)));
}

fn is_hello_msg(message: &Msg) -> bool {
	message.channel == Channel::Ctl && message.op == "hello"
}

#[test]
fn bye_tells_a_page_in_a_session_and_nobody_else() {
	let mut rig = Rig::new();
	with_sys_module(&mut rig, "clip,sys", |helper, clip, port, _| {
		helper.bye();
		drain(helper, clip, port);
		let sent = port.messages();
		assert_eq!(sent.len(), 1);
		assert_eq!(
			(sent[0].channel, sent[0].op.as_str()),
			(Channel::Ctl, "bye")
		);
		assert!(!helper.session());
		// The session is over: a second `bye` and a module's late message say nothing.
		helper.bye();
		assert_eq!(
			helper.module_send(b"sys", &encoded("info", &[], &[])),
			Status::Refused
		);
		drain(helper, clip, port);
		assert!(port.messages().is_empty());
	});
	// No page has said hello: nothing to say bye to.
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	helper.start(&mut clip);
	drain(&mut helper, &mut clip, &mut port);
	port.messages();
	helper.bye();
	drain(&mut helper, &mut clip, &mut port);
	assert!(port.messages().is_empty());
}

#[test]
fn the_kits_four_modules_and_the_test_module_share_the_channels_once() {
	let mut modules = Modules::new();
	assert_eq!(
		modules.add(b"HLAUDIO", b"audio", 1, b"audio-set"),
		Ok(Channel::Audio)
	);
	assert_eq!(
		modules.add(b"HLSYS", b"sys", 1, b"sys-cpu"),
		Ok(Channel::Sys)
	);
	assert_eq!(
		modules.add(b"HLPOWER", b"power", 1, b"power-shutdown"),
		Ok(Channel::Power)
	);
	assert_eq!(modules.add(b"HLLOG", b"log", 1, b""), Ok(Channel::Log));
	// The test module's channel is already served by HLSYS, which loads first: it is refused and the product's caps are unchanged.
	assert_eq!(
		modules.add(b"HLTEST", b"sys", 1, b"sys-cpu"),
		Err(Refusal::Duplicate)
	);
	assert_eq!(
		modules.caps().as_bytes(),
		b"clip,audio,audio-set,sys,sys-cpu,power,power-shutdown,log"
	);
	assert_eq!(
		modules.mods().as_bytes(),
		b"HLAUDIO/0.1.0,HLSYS/0.1.0,HLPOWER/0.1.0,HLLOG/0.1.0"
	);
	assert_eq!(modules.count(), 4);
}

#[test]
fn the_helper_keeps_six_boot_lines_for_the_page_and_drops_the_rest() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut port = FakePort::default();
	let mut page = Page { next: 0 };
	helper.start(&mut clip);
	// Five modules that are absent or refused, and one more line: the first six are kept, in order.
	for n in 0..7 {
		helper.log(2, format!("HLMOD{n}.DLL: MISSING").as_bytes());
	}
	helper.on_bytes(&hello_with(&mut page, Some("clip,log")), &mut clip, 1000);
	drain(&mut helper, &mut clip, &mut port);
	let lines: Vec<_> = port
		.messages()
		.into_iter()
		.filter(|m| m.channel == Channel::Log)
		.map(|m| String::from_utf8(m.data).unwrap())
		.collect();
	assert_eq!(lines.len(), 6);
	assert_eq!(lines[0], "HLMOD0.DLL: MISSING");
	assert_eq!(lines[5], "HLMOD5.DLL: MISSING");
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Modules hear the link, the broker keeps the card's last state, and a subscriber is let go patiently
// ---------------------------------------------------------------------------------------------------------------------------------

use crate::broker::MAX_STRIKES;
use hostlink_modabi::{LINK_DOWN, LINK_UP};

/// The `link` tasks in what the helper queued: the state and the caps the modules are told.
fn links(queued: &[(Task, Vec<u8>)]) -> Vec<(u32, String)> {
	queued
		.iter()
		.filter(|(task, _)| task.kind == TaskKind::Link)
		.map(|(task, body)| (task.id, String::from_utf8_lossy(body).to_string()))
		.collect()
}

#[test]
fn the_modules_hear_each_hello_with_the_pages_caps_and_the_link_going_down() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.add_module(b"HLAUDIO", b"audio", 1, b"").unwrap();
	helper.start(&mut clip);
	assert!(links(&tasks(&mut helper)).is_empty());
	helper.on_bytes(&hello_with(&mut page, Some("clip,audio")), &mut clip, 1000);
	assert_eq!(
		links(&tasks(&mut helper)),
		[(LINK_UP, "clip,audio".to_string())]
	);
	// The page switches Audio off: a new hello without it. The module hears that too, with the caps as they are now.
	helper.on_bytes(&hello_with(&mut page, Some("clip")), &mut clip, 1100);
	assert_eq!(links(&tasks(&mut helper)), [(LINK_UP, "clip".to_string())]);
	// And on again.
	helper.on_bytes(&hello_with(&mut page, Some("clip,audio")), &mut clip, 1200);
	assert_eq!(
		links(&tasks(&mut helper)),
		[(LINK_UP, "clip,audio".to_string())]
	);
	helper.on_bytes(
		&page.message(Channel::Ctl, "bye", &[], &[]),
		&mut clip,
		2000,
	);
	assert_eq!(links(&tasks(&mut helper)), [(LINK_DOWN, String::new())]);
}

#[test]
fn a_hello_with_no_caps_tells_the_modules_the_first_pages_four_channels() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.add_module(b"HLSYS", b"sys", 1, b"").unwrap();
	helper.start(&mut clip);
	tasks(&mut helper);
	helper.on_bytes(&hello_with(&mut page, None), &mut clip, 1000);
	assert_eq!(
		links(&tasks(&mut helper)),
		[(LINK_UP, "clip,file,time,display".to_string())]
	);
}

#[test]
fn a_page_of_a_newer_protocol_leaves_the_modules_with_the_link_down() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.add_module(b"HLSYS", b"sys", 1, b"").unwrap();
	helper.start(&mut clip);
	helper.on_bytes(&hello_with(&mut page, Some("clip,sys")), &mut clip, 1000);
	tasks(&mut helper);
	let newer = page.message(
		Channel::Ctl,
		"hello",
		&[("proto", "2"), ("role", "page"), ("caps", "clip")],
		&[],
	);
	helper.on_bytes(&newer, &mut clip, 1100);
	assert_eq!(links(&tasks(&mut helper)), [(LINK_DOWN, String::new())]);
}

/// A kit helper with an audio module, joined by a page listing `page_caps`.
fn with_audio_module(
	rig: &mut Rig,
	page_caps: &str,
	f: impl FnOnce(&mut Helper<'_>, &mut FakeClip, &mut Page),
) {
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	let mut page = Page { next: 0 };
	helper.add_module(b"HLAUDIO", b"audio", 1, b"").unwrap();
	helper.start(&mut clip);
	helper.on_bytes(&hello_with(&mut page, Some(page_caps)), &mut clip, 1000);
	tasks(&mut helper);
	f(&mut helper, &mut clip, &mut page);
}

fn devices(name: &str) -> Vec<u8> {
	encoded(
		"devices",
		&[
			("out", "1"),
			("in", "1"),
			("mixers", "1"),
			("outname", name),
		],
		&[],
	)
}

fn mixer(master: &str, source: &str) -> Vec<u8> {
	encoded("mixer", &[("master", master), ("source", source)], &[])
}

/// The copies of the card's state a subscribe queued: the op, the way it went and the one field a test looks at.
fn replayed(queued: &[(Task, Vec<u8>)]) -> Vec<(String, String, String)> {
	queued
		.iter()
		.filter(|(task, _)| task.kind == TaskKind::Windows)
		.filter_map(|(_, bytes)| {
			let copy = body_of(bytes);
			if copy.op != "msg" || copy.get("channel") != Some("audio") {
				return None;
			}
			let inner = body_of(&copy.data);
			let field = inner.get("outname").or(inner.get("master")).unwrap_or("");
			Some((
				inner.op.clone(),
				copy.get("dir").unwrap_or("").to_string(),
				field.to_string(),
			))
		})
		.collect()
}

#[test]
fn a_tool_that_subscribes_late_is_given_the_latest_devices_and_mixer() {
	let mut rig = Rig::new();
	with_audio_module(&mut rig, "clip,audio", |helper, _, _| {
		assert_eq!(helper.module_send(b"audio", &devices("Card")), Status::Ok);
		assert_eq!(
			helper.module_send(b"audio", &mixer("40", "user")),
			Status::Ok
		);
		assert_eq!(
			helper.module_send(b"audio", &mixer("70", "self")),
			Status::Ok
		);
		tasks(helper);
		// A tool that wants `audio` gets its answer, the link, then the card and the mixer as the newest of each.
		let queued = subscribe(helper, 0x70, "audio,ctl");
		assert_eq!(body_of(&queued[0].1).op, "subscribed");
		assert_eq!(body_of(&queued[1].1).op, "link");
		assert_eq!(
			replayed(&queued),
			[
				("devices".into(), "out".into(), "Card".into()),
				("mixer".into(), "out".into(), "70".into())
			]
		);
		// Only to that tool.
		assert!(queued[2..].iter().all(|(task, _)| task.slots == 1));
		// A tool that did not ask for `audio`, or asked for another channel, is given none of it.
		let queued = subscribe(helper, 0x71, "ctl,sys");
		assert!(replayed(&queued).is_empty());
		assert_eq!(queued.len(), 2);
	});
}

#[test]
fn nothing_is_replayed_before_a_module_has_spoken_and_a_long_body_is_not_kept() {
	let mut rig = Rig::new();
	with_audio_module(&mut rig, "clip,audio", |helper, _, _| {
		assert!(replayed(&subscribe(helper, 0x70, "audio")).is_empty());
		// A body past the room is sent to the page but not kept; the earlier one stays.
		assert_eq!(helper.module_send(b"audio", &devices("Card")), Status::Ok);
		let long = "x".repeat(200);
		assert_eq!(helper.module_send(b"audio", &devices(&long)), Status::Ok);
		tasks(helper);
		let queued = subscribe(helper, 0x71, "audio");
		assert_eq!(
			replayed(&queued),
			[("devices".into(), "out".into(), "Card".into())]
		);
		// Other ops of the channel are never kept.
		assert_eq!(
			helper.module_send(b"audio", &encoded("played", &[("sound", "tone")], &[])),
			Status::Ok
		);
		tasks(helper);
		assert_eq!(replayed(&subscribe(helper, 0x72, "audio")).len(), 1);
	});
}

#[test]
fn what_a_module_says_while_the_page_is_not_listening_is_kept_and_shown_to_tools_not_sent() {
	let mut rig = Rig::new();
	// The page is up but did not list `audio`.
	with_audio_module(&mut rig, "clip", |helper, _, _| {
		let queued = subscribe(helper, 0x70, "audio");
		assert!(replayed(&queued).is_empty());
		assert_eq!(
			helper.module_send(b"audio", &devices("Card")),
			Status::Refused
		);
		assert_eq!(
			helper.module_send(b"audio", &mixer("55", "self")),
			Status::Refused
		);
		// The subscribed tool sees both as they happen.
		let seen = replayed(&tasks(helper));
		assert_eq!(
			seen,
			[
				("devices".into(), "out".into(), "Card".into()),
				("mixer".into(), "out".into(), "55".into())
			]
		);
		// A message that is not the card's state is refused and shown to no one.
		assert_eq!(
			helper.module_send(b"audio", &encoded("played", &[], &[])),
			Status::Refused
		);
		assert!(tasks(helper).is_empty());
		// A tool that comes later is given them too.
		assert_eq!(replayed(&subscribe(helper, 0x71, "audio")).len(), 2);
	});
}

#[test]
fn a_window_is_let_go_on_its_third_miss_in_a_row_and_a_taken_notice_starts_the_count_again() {
	assert_eq!(MAX_STRIKES, 3);
	let mut broker = Broker::new();
	broker.subscribe(0x10, 1).unwrap();
	broker.subscribe(0x20, 1).unwrap();
	assert!(!broker.strike(0x10));
	assert!(!broker.strike(0x10));
	// One taken notice, and the two misses are forgotten.
	broker.taken(0x10);
	assert!(!broker.strike(0x10));
	assert!(!broker.strike(0x10));
	assert!(broker.strike(0x10));
	assert_eq!(broker.slot_of(0x10), None);
	// Another window's count is its own.
	assert_eq!(broker.slot_of(0x20), Some(1));
	assert!(!broker.strike(0x20));
	// A window that is not there is not struck, and a new subscriber in a freed slot starts clean.
	assert!(!broker.strike(0x99));
	broker.taken(0x99);
	assert_eq!(broker.subscribe(0x30, 1), Ok(0));
	assert!(!broker.strike(0x30));
	assert!(!broker.strike(0x30));
	// Subscribing again (the tray's safety net) clears the count too.
	broker.subscribe(0x30, 1).unwrap();
	assert!(!broker.strike(0x30));
	assert!(!broker.strike(0x30));
	assert!(broker.strike(0x30));
}

#[test]
fn the_helper_drops_a_subscriber_that_is_gone_at_once_and_a_slow_one_on_the_third_miss() {
	let mut rig = Rig::new();
	let mut helper = rig.kit_helper();
	let mut clip = FakeClip::new();
	helper.start(&mut clip);
	subscribe(&mut helper, 0x40, "ctl");
	subscribe(&mut helper, 0x41, "ctl");
	assert_eq!(helper.subscribers(), 2);
	assert!(!helper.subscriber_missed(0x40));
	helper.subscriber_took(0x40);
	assert!(!helper.subscriber_missed(0x40));
	assert!(!helper.subscriber_missed(0x40));
	assert_eq!(helper.subscribers(), 2);
	assert!(helper.subscriber_missed(0x40));
	assert_eq!(helper.subscribers(), 1);
	// A window that is gone is dropped by the shell with no count.
	helper.drop_subscriber(0x41);
	assert_eq!(helper.subscribers(), 0);
}

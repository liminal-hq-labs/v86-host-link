// A helper for the conformance sessions on the host: the guest core behind a fake clipboard, speaking the link on standard input and output.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// `hostlink-sim [--caps TOKENS] [--mods ITEMS]` runs `host_link_guest::Helper` over a pty or a pipe. The clipboard is a fake: the tool's
// test command `ESC ! copy-rtf LF`, written to the line at the start of a line and removed before the helper sees the bytes, makes
// a copy of the text `plain bold italic` and a small rich-text document, as `HLCLIP.EXE rtf` does on Windows.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use host_link_guest::caps::CapsBuf;
use host_link_guest::{Buffers, Clipboard, Format, Helper, Port};
use host_link_wire::MAX_PAYLOAD;

const COPY_RTF: &[u8] = b"\x1b!copy-rtf\n";
const TEXT: &[u8] = b"plain bold italic";
const RTF: &[u8] =
	b"{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}\\f0\\fs28 plain {\\b bold} {\\i italic}\\par}";
const LANE: usize = 4 * 1024 * 1024 + 4096;

struct Out;

impl Port for Out {
	fn write(&mut self, bytes: &[u8]) -> bool {
		let mut out = std::io::stdout().lock();
		out.write_all(bytes).and_then(|_| out.flush()).is_ok()
	}
}

#[derive(Default)]
struct Clip {
	seq: u32,
	text: Option<Vec<u8>>,
	rtf: Option<Vec<u8>>,
	staged: Vec<(Format, Vec<u8>)>,
}

impl Clip {
	fn slot(&mut self, format: Format) -> Option<&mut Option<Vec<u8>>> {
		match format {
			Format::Text => Some(&mut self.text),
			Format::Rtf => Some(&mut self.rtf),
			Format::Dib => None,
		}
	}
}

impl Clipboard for Clip {
	fn sequence(&mut self) -> u32 {
		self.seq
	}
	fn size(&mut self, format: Format) -> Option<usize> {
		self.slot(format)?.as_ref().map(Vec::len)
	}
	fn read(&mut self, format: Format, out: &mut [u8]) -> Option<usize> {
		let data = self.slot(format)?.clone()?;
		out.get_mut(..data.len())?.copy_from_slice(&data);
		Some(data.len())
	}
	fn stage(&mut self, format: Format, data: &[u8]) -> bool {
		self.staged.push((format, data.to_vec()));
		true
	}
	fn commit(&mut self) -> Option<u32> {
		self.text = None;
		self.rtf = None;
		for (format, data) in std::mem::take(&mut self.staged) {
			if let Some(slot) = self.slot(format) {
				*slot = Some(data);
			}
		}
		// Emptying and setting several formats moves the sequence by more than one, as ReactOS does.
		self.seq += 3;
		Some(self.seq)
	}
	fn discard(&mut self) {
		self.staged.clear();
	}
}

fn list(arg: Option<String>, item: bool) -> Option<CapsBuf> {
	let mut buf = CapsBuf::new();
	for part in arg?.split(',').filter(|p| !p.is_empty()) {
		let ok = if item {
			buf.push_item(part)
		} else {
			buf.push(part)
		};
		if !ok {
			eprintln!("hostlink-sim: not a valid item: {part}");
		}
	}
	Some(buf)
}

fn main() {
	let mut args = std::env::args().skip(1);
	let (mut caps, mut mods) = (None, None);
	while let Some(flag) = args.next() {
		match flag.as_str() {
			"--caps" => caps = list(args.next(), false),
			"--mods" => mods = list(args.next(), true),
			other => eprintln!("hostlink-sim: unknown argument {other}"),
		}
	}
	let mut payload = vec![0u8; MAX_PAYLOAD];
	let mut lanes: Vec<Vec<u8>> = [1024, LANE, 256, 256, 256]
		.iter()
		.map(|&n| vec![0u8; n])
		.collect();
	let mut tx = vec![0u8; LANE];
	let [ctl, clip_lane, file, time, display] = &mut lanes[..] else {
		return;
	};
	let mut helper = Helper::new(
		Buffers {
			payload: &mut payload,
			lanes: [ctl, clip_lane, file, time, display],
			tx: &mut tx,
		},
		LANE as u32,
	);
	if let Some(caps) = caps {
		helper.set_caps(caps);
	}
	if let Some(mods) = mods {
		helper.set_mods(mods);
	}
	let mut clip = Clip::default();
	let mut port = Out;
	let began = Instant::now();
	let now = || began.elapsed().as_millis() as u32;
	helper.start(&mut clip);

	let (sender, receiver) = mpsc::channel::<Vec<u8>>();
	std::thread::spawn(move || {
		let mut input = std::io::stdin().lock();
		let mut buf = [0u8; 4096];
		while let Ok(n) = input.read(&mut buf) {
			if n == 0 || sender.send(buf[..n].to_vec()).is_err() {
				break;
			}
		}
	});
	loop {
		while helper.pump(&mut port, &mut clip) {}
		if helper.failed() {
			return;
		}
		match receiver.recv_timeout(Duration::from_millis(5)) {
			Ok(mut chunk) => {
				while let Some(at) = chunk.windows(COPY_RTF.len()).position(|w| w == COPY_RTF) {
					chunk.drain(at..at + COPY_RTF.len());
					clip.seq += 3;
					clip.text = Some(TEXT.to_vec());
					clip.rtf = Some(RTF.to_vec());
					helper.on_clipboard_change(now());
				}
				if !chunk.is_empty() {
					helper.on_bytes(&chunk, &mut clip, now());
				}
			}
			Err(mpsc::RecvTimeoutError::Timeout) => {}
			Err(mpsc::RecvTimeoutError::Disconnected) => return,
		}
		helper.tick(&mut clip, now());
	}
}

// Which channel modules the helper has accepted, what they add to its `caps` and `mods`, and who may serve which channel.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// The shell loads the DLLs (system calls); this decides whether a loaded module may serve its channel and what the helper then says about
// it. One module serves one channel, a module serves only the kit's channels, and the helper's own `caps` list a channel only for a module
// that loaded (GUEST-3, WIN-4).

use crate::caps::{parse_token, CapsBuf, Token};
use host_link_wire::Channel;

/// The most modules the helper holds.
pub const MAX_MODULES: usize = 4;
/// The version `mods` shows after a module's stem: the kit's, which a module of another build cannot differ from.
pub const MODULE_VERSION: &str = "0.1.0";

/// Why the helper does not take a loaded module. The shell frees it and logs the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
	/// The module's channel is not one a module may serve (`ctl`, `clip`, `file`, `time`, `display`, or a name that is not a channel).
	Channel,
	/// Another module already serves the channel.
	Duplicate,
	/// The channel version is 0 or above 31.
	Version,
	/// A feature is not a whole token of the module's own channel.
	Features,
	/// The file's stem is not 1 to 8 capital letters or digits.
	Stem,
	/// `caps` or `mods` would pass 256 bytes, or the helper holds its most modules.
	NoRoom,
}

impl Refusal {
	/// A short phrase for the log.
	pub fn text(self) -> &'static str {
		match self {
			Refusal::Channel => "channel not allowed",
			Refusal::Duplicate => "channel already served",
			Refusal::Version => "bad channel version",
			Refusal::Features => "bad features",
			Refusal::Stem => "bad file name",
			Refusal::NoRoom => "no room in caps",
		}
	}
}

/// The channels a module may serve: the kit's. The clipboard, files, time and display are the helper's own.
pub fn module_channel(channel: Channel) -> bool {
	matches!(
		channel,
		Channel::Audio | Channel::Power | Channel::Sys | Channel::Log | Channel::Pointer
	)
}

/// The modules taken so far, and the `caps` and `mods` they make.
#[derive(Clone, Copy)]
pub struct Modules {
	owned: u16,
	count: u8,
	caps: CapsBuf,
	mods: CapsBuf,
}

fn text(bytes: &[u8]) -> Result<&str, Refusal> {
	core::str::from_utf8(bytes).map_err(|_| Refusal::Features)
}

impl Modules {
	/// No module: the helper's `caps` are `clip`.
	pub const fn new() -> Modules {
		Modules {
			owned: 0,
			count: 0,
			caps: CapsBuf::from_static(b"clip"),
			mods: CapsBuf::new(),
		}
	}

	/// Takes a module whose file is `stem` (`HLTEST`) and which says it serves channel `name` at `version` with `features` (a comma list of
	/// `name-feature` tokens). Nothing changes when it is refused.
	pub fn add(
		&mut self,
		stem: &[u8],
		name: &[u8],
		version: u16,
		features: &[u8],
	) -> Result<Channel, Refusal> {
		if !(1..=8).contains(&stem.len())
			|| !stem
				.iter()
				.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
		{
			return Err(Refusal::Stem);
		}
		let channel = Channel::from_name(name);
		let index = channel.index().filter(|_| module_channel(channel));
		let Some(index) = index else {
			return Err(Refusal::Channel);
		};
		if self.owned & (1 << index) != 0 {
			return Err(Refusal::Duplicate);
		}
		if usize::from(self.count) >= MAX_MODULES {
			return Err(Refusal::NoRoom);
		}
		if !(1..=31).contains(&version) {
			return Err(Refusal::Version);
		}
		let mut caps = self.caps;
		let mut mods = self.mods;
		if !caps.push(text(name)?) {
			return Err(Refusal::NoRoom);
		}
		if version > 1 {
			// The bare name stays beside `name.N`, so a reader that tests only for the name still finds the channel.
			let mut token = [0u8; 20];
			let mut len = 0usize;
			let digits = [b'0' + (version / 10) as u8, b'0' + (version % 10) as u8];
			let tens = if version >= 10 {
				digits.as_slice()
			} else {
				digits.get(1..).unwrap_or(&[])
			};
			for &b in name.iter().chain(b".".iter()).chain(tens.iter()) {
				if let Some(slot) = token.get_mut(len) {
					*slot = b;
					len += 1;
				}
			}
			let ok = token
				.get(..len)
				.map(text)
				.transpose()?
				.is_some_and(|t| caps.push(t));
			if !ok {
				return Err(Refusal::NoRoom);
			}
		}
		for feature in features.split(|&b| b == b',').filter(|f| !f.is_empty()) {
			match parse_token(feature) {
				Some(Token::Feature { name: owner, .. }) if owner == name => {}
				_ => return Err(Refusal::Features),
			}
			if !caps.push(text(feature)?) {
				return Err(Refusal::NoRoom);
			}
		}
		let mut item = [0u8; 8 + 1 + MODULE_VERSION.len()];
		let mut len = 0usize;
		for &b in stem
			.iter()
			.chain(b"/".iter())
			.chain(MODULE_VERSION.as_bytes())
		{
			if let Some(slot) = item.get_mut(len) {
				*slot = b;
				len += 1;
			}
		}
		let pushed = item
			.get(..len)
			.and_then(|bytes| core::str::from_utf8(bytes).ok())
			.is_some_and(|item| mods.push_item(item));
		if !pushed {
			return Err(Refusal::NoRoom);
		}
		self.caps = caps;
		self.mods = mods;
		self.owned |= 1 << index;
		self.count += 1;
		Ok(channel)
	}

	/// Whether a module serves the channel.
	pub fn owns(&self, channel: Channel) -> bool {
		channel
			.index()
			.is_some_and(|index| self.owned & (1 << index) != 0)
	}

	/// How many modules were taken.
	pub fn count(&self) -> usize {
		usize::from(self.count)
	}

	/// The helper's `caps`: `clip` and what the modules add.
	pub fn caps(&self) -> CapsBuf {
		self.caps
	}

	/// The `mods` value (empty with no module).
	pub fn mods(&self) -> CapsBuf {
		self.mods
	}
}

impl Default for Modules {
	fn default() -> Modules {
		Modules::new()
	}
}

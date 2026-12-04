// Which channel modules the helper has accepted, what they add to its `caps` and `mods`, and who may serve which channel.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// The shell loads the DLLs (system calls); this decides whether a loaded module may serve its channel and what the helper then says about
// it. One module serves one channel, a module serves only the kit's channels, and the helper's own `caps` list a channel only for a module
// that loaded (GUEST-3, WIN-4).

use crate::caps::CapsBuf;
use host_link_wire::Channel;

/// The most modules the helper holds.
pub const MAX_MODULES: usize = 6;
/// The version `mods` shows after a module's stem: the kit's, which a module of another build cannot differ from.
pub const MODULE_VERSION: &str = "0.1.0";

/// Why the helper does not take a loaded module. The shell frees it and logs the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
	/// The module's channel is not one a module may serve (`ctl`, `clip`, `file`, `display`, or a name that is not a channel).
	Channel,
	/// Another module already serves the channel.
	Duplicate,
	/// The channel version is not 1.
	Version,
	/// A feature is not a whole token of the module's own channel.
	Features,
	/// The file's stem is empty or longer than eight bytes.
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

/// The channels a module may serve: the kit's. The clipboard, files and display are the helper's own.
pub fn module_channel(channel: Channel) -> bool {
	matches!(
		channel,
		Channel::Audio
			| Channel::Time
			| Channel::Power
			| Channel::Sys
			| Channel::Log
			| Channel::Pointer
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
		if stem.is_empty() || stem.len() > 8 {
			return Err(Refusal::Stem);
		}
		let channel = Channel::from_name(name);
		let Some(index) = channel.index().filter(|_| module_channel(channel)) else {
			return Err(Refusal::Channel);
		};
		if self.owned & (1 << index) != 0 {
			return Err(Refusal::Duplicate);
		}
		if usize::from(self.count) >= MAX_MODULES {
			return Err(Refusal::NoRoom);
		}
		// Every channel is at version 1 (SPEC.md); a module that speaks another waits for a helper that does.
		if version != 1 {
			return Err(Refusal::Version);
		}
		let (mut caps, mut mods) = (self.caps, self.mods);
		let mut item = [0u8; 8 + 1 + MODULE_VERSION.len()];
		let mut len = 0usize;
		for &b in stem.iter().chain(b"/").chain(MODULE_VERSION.as_bytes()) {
			if let Some(slot) = item.get_mut(len) {
				*slot = b;
				len += 1;
			}
		}
		if !caps.push_token(name) || !mods.push_item_bytes(item.get(..len).unwrap_or(&[])) {
			return Err(Refusal::NoRoom);
		}
		// Each feature is a whole token of this channel (`sys-cpu` for `sys`), and joins `caps` after the bare name.
		for feature in features.split(|&b| b == b',').filter(|f| !f.is_empty()) {
			let own = feature.starts_with(name) && feature.get(name.len()) == Some(&b'-');
			if !own || !caps.push_token(feature) {
				return Err(Refusal::Features);
			}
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

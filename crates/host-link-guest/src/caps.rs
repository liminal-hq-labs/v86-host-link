// The `caps` tokens of `hello`, read and written without allocating: what the page lists, and the helper's own list in a fixed buffer.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// A token is `name` (a channel at version 1), `name.N` (version N, 2 to 99) or `name-feature` (SPEC.md, "Capabilities"). A token of any other
// shape, and a name or feature this build does not know, is ignored.

use host_link_wire::Channel;

/// The longest `caps` value: the body's value limit.
pub const CAPS_MAX: usize = 256;

/// A feature token this build knows. A feature is an ability within a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
	ClipHtml,
	ClipPng,
	TimeZone,
	AudioSet,
	AudioPlay,
	PowerShutdown,
	SysCpu,
}

impl Feature {
	pub const ALL: [Feature; 7] = [
		Feature::ClipHtml,
		Feature::ClipPng,
		Feature::TimeZone,
		Feature::AudioSet,
		Feature::AudioPlay,
		Feature::PowerShutdown,
		Feature::SysCpu,
	];

	/// The whole token (`clip-html`).
	pub fn token(self) -> &'static str {
		match self {
			Feature::ClipHtml => "clip-html",
			Feature::ClipPng => "clip-png",
			Feature::TimeZone => "time-zone",
			Feature::AudioSet => "audio-set",
			Feature::AudioPlay => "audio-play",
			Feature::PowerShutdown => "power-shutdown",
			Feature::SysCpu => "sys-cpu",
		}
	}

	fn bit(self) -> u16 {
		match self {
			Feature::ClipHtml => 1,
			Feature::ClipPng => 2,
			Feature::TimeZone => 4,
			Feature::AudioSet => 8,
			Feature::AudioPlay => 16,
			Feature::PowerShutdown => 32,
			Feature::SysCpu => 64,
		}
	}
}

/// One token's parts, borrowed from the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
	/// A channel name and the version it lists.
	Channel { name: &'a [u8], version: u8 },
	/// `name-feature`: the name and the feature after the dash.
	Feature { name: &'a [u8], feature: &'a [u8] },
}

/// Splits one token, or `None` when it has none of the three shapes.
pub fn parse_token(token: &[u8]) -> Option<Token<'_>> {
	let name_len = token.iter().take_while(|b| b.is_ascii_lowercase()).count();
	if name_len == 0 || name_len > 16 {
		return None;
	}
	let (name, rest) = token.split_at(name_len);
	match rest {
		[] => Some(Token::Channel { name, version: 1 }),
		[b'.', digits @ ..] => {
			let version = match digits {
				[a @ b'2'..=b'9'] => a - b'0',
				[a @ b'1'..=b'9', b @ b'0'..=b'9'] => (a - b'0') * 10 + (b - b'0'),
				_ => return None,
			};
			Some(Token::Channel { name, version })
		}
		[b'-', feature @ ..] => {
			let ok = !feature.is_empty()
				&& feature.len() <= 16
				&& feature
					.iter()
					.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
			ok.then_some(Token::Feature { name, feature })
		}
		_ => None,
	}
}

/// What the page's `hello` lists, as bits: the versions of each known channel (bit N is version N) and the known features. Versions above
/// 31 are not kept: no helper speaks one, so they cannot be common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageCaps {
	versions: [u32; Channel::COUNT],
	features: u16,
}

impl PageCaps {
	/// A page that lists nothing.
	pub const NONE: PageCaps = PageCaps {
		versions: [0; Channel::COUNT],
		features: 0,
	};

	/// A page whose `hello` names no `caps`: the four channels of the first pages.
	pub fn legacy() -> PageCaps {
		PageCaps::parse(b"clip,file,time,display")
	}

	/// Reads a `caps` value. Never fails: what it does not understand is left out.
	pub fn parse(value: &[u8]) -> PageCaps {
		let mut caps = PageCaps::NONE;
		for token in value.split(|&b| b == b',') {
			match parse_token(token) {
				Some(Token::Channel { name, version }) => {
					let slot = Channel::from_name(name)
						.index()
						.and_then(|index| caps.versions.get_mut(index));
					if let (Some(slot), 1..=31) = (slot, version) {
						*slot |= 1u32 << version;
					}
				}
				Some(Token::Feature { .. }) => {
					for known in Feature::ALL {
						if known.token().as_bytes() == token {
							caps.features |= known.bit();
						}
					}
				}
				None => {}
			}
		}
		caps
	}

	/// Whether the channel is listed at the version (1 for a bare name).
	pub fn has_channel(&self, channel: Channel, version: u8) -> bool {
		channel
			.index()
			.and_then(|index| self.versions.get(index))
			.is_some_and(|bits| version < 32 && bits & (1u32 << version) != 0)
	}

	/// The highest version both lists share for the channel, or 0 when there is none (the channel is off).
	pub fn common_version(&self, other: &PageCaps, channel: Channel) -> u8 {
		let both = channel
			.index()
			.and_then(|index| Some((self.versions.get(index)?, other.versions.get(index)?)))
			.map_or(0, |(a, b)| a & b);
		if both == 0 {
			0
		} else {
			(31 - both.leading_zeros()) as u8
		}
	}

	pub fn has_feature(&self, feature: Feature) -> bool {
		self.features & feature.bit() != 0
	}
}

/// A `caps` (or `mods`) value built in a buffer of its own: tokens joined by commas, never past 256 bytes.
#[derive(Clone, Copy)]
pub struct CapsBuf {
	bytes: [u8; CAPS_MAX],
	len: usize,
}

impl CapsBuf {
	pub const fn new() -> CapsBuf {
		CapsBuf {
			bytes: [0; CAPS_MAX],
			len: 0,
		}
	}

	/// A buffer holding these bytes, which must be a valid list of at most 256 bytes (the helper's own default, written in the source);
	/// anything longer is cut.
	// The loop's bounds are the indexes' bounds; `get` is not `const`.
	#[allow(clippy::indexing_slicing)]
	pub const fn from_static(list: &[u8]) -> CapsBuf {
		let mut bytes = [0u8; CAPS_MAX];
		let mut at = 0;
		while at < list.len() && at < CAPS_MAX {
			bytes[at] = list[at];
			at += 1;
		}
		CapsBuf { bytes, len: at }
	}

	/// Appends a token. `false` (and nothing appended) when it is not a well-formed token, is already there, or does not fit.
	pub fn push(&mut self, token: &str) -> bool {
		self.push_raw(token.as_bytes(), true)
	}

	/// As `push`, for a token held as bytes (a module's channel name), which spares a UTF-8 check.
	pub fn push_token(&mut self, token: &[u8]) -> bool {
		self.push_raw(token, true)
	}

	/// As `push_item`, for an item held as bytes.
	pub fn push_item_bytes(&mut self, item: &[u8]) -> bool {
		self.push_raw(item, false)
	}

	/// Appends a free-form item such as a module name (`HLAUDIO/0.1.0`): non-empty, no comma or control byte. For `mods`.
	pub fn push_item(&mut self, item: &str) -> bool {
		self.push_raw(item.as_bytes(), false)
	}

	fn push_raw(&mut self, item: &[u8], token: bool) -> bool {
		let ok = !item.is_empty()
			&& if token {
				parse_token(item).is_some()
			} else {
				item.iter().all(|&b| b > b' ' && b != b',' && b != 0x7f)
			};
		if !ok || self.items().any(|have| have == item) {
			return false;
		}
		let start = if self.len == 0 { 0 } else { self.len + 1 };
		let end = start + item.len();
		if end > CAPS_MAX {
			return false;
		}
		if start > 0 {
			if let Some(comma) = self.bytes.get_mut(start - 1) {
				*comma = b',';
			}
		}
		if let Some(slot) = self.bytes.get_mut(start..end) {
			slot.copy_from_slice(item);
		}
		self.len = end;
		true
	}

	fn items(&self) -> impl Iterator<Item = &[u8]> {
		self.as_bytes()
			.split(|&b| b == b',')
			.filter(|item| !item.is_empty())
	}

	pub fn as_bytes(&self) -> &[u8] {
		self.bytes.get(..self.len).unwrap_or(&[])
	}

	pub fn is_empty(&self) -> bool {
		self.len == 0
	}
}

impl Default for CapsBuf {
	fn default() -> Self {
		CapsBuf::new()
	}
}

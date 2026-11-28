// The local broker's bookkeeping: which windows have subscribed to which channels, at most four, and what a subscribe may name.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// A tool with a window finds the helper (`FindWindowA("LHQHostLink")`) and sends it `WM_COPYDATA` with `dwData` `0x484C4B01` and a body in
// the link's own format; the helper answers and forwards with `dwData` `0x484C4B02` (WIN-4). The shell owns the windows; this owns who is
// subscribed and what the tool may ask. The messages the broker speaks are in `Helper::broker_request`.

use host_link_wire::Channel;

/// `dwData` of a request from a tool to the helper ("HLK" and 1).
pub const REQUEST: u32 = 0x484C_4B01;
/// `dwData` of a message from the helper to a tool ("HLK" and 2).
pub const NOTICE: u32 = 0x484C_4B02;
/// The most windows the broker keeps.
pub const MAX_SUBSCRIBERS: usize = 4;
/// A window is let go after this many notices in a row that it did not take in time (one slow answer is not an absence: a tool busy with
/// a test sound can miss one).
pub const MAX_STRIKES: u8 = 3;

/// Whether the broker carries the channel to tools: every known channel but the clipboard (the helper's own, and large) and files.
pub fn forwardable(channel: Channel) -> bool {
	channel.index().is_some() && !matches!(channel, Channel::Clip | Channel::File)
}

/// The channels a `channels=` list names, as a mask by `Channel::index`. Names that are not channels, and channels the broker does not
/// carry, are left out.
pub fn parse_channels(list: &[u8]) -> u16 {
	let mut mask = 0u16;
	for name in list.split(|&b| b == b',') {
		let channel = Channel::from_name(name);
		if let (true, Some(index)) = (forwardable(channel), channel.index()) {
			mask |= 1 << index;
		}
	}
	mask
}

/// The windows subscribed. A window is a number the shell gives (`HWND`); zero is a free slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Broker {
	windows: [u32; MAX_SUBSCRIBERS],
	masks: [u16; MAX_SUBSCRIBERS],
	/// Consecutive notices a window did not take in time; a window that takes one starts again from zero.
	strikes: [u8; MAX_SUBSCRIBERS],
}

/// The broker holds its most windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

impl Broker {
	pub const fn new() -> Broker {
		Broker {
			windows: [0; MAX_SUBSCRIBERS],
			masks: [0; MAX_SUBSCRIBERS],
			strikes: [0; MAX_SUBSCRIBERS],
		}
	}

	/// The slot a window holds.
	pub fn slot_of(&self, window: u32) -> Option<usize> {
		if window == 0 {
			return None;
		}
		self.windows.iter().position(|&w| w == window)
	}

	/// Subscribes a window to the channels in `mask`, replacing what it had. [`Full`] when it is new and every slot is taken.
	pub fn subscribe(&mut self, window: u32, mask: u16) -> Result<usize, Full> {
		let slot = self
			.slot_of(window)
			.or_else(|| self.windows.iter().position(|&w| w == 0))
			.ok_or(Full)?;
		if let (Some(w), Some(m)) = (self.windows.get_mut(slot), self.masks.get_mut(slot)) {
			*w = window;
			*m = mask;
		}
		self.clear_strikes(slot);
		Ok(slot)
	}

	/// Takes a window off. Whether it was there.
	pub fn unsubscribe(&mut self, window: u32) -> bool {
		match self.slot_of(window) {
			Some(slot) => {
				self.remove_slot(slot);
				true
			}
			None => false,
		}
	}

	/// Empties a slot.
	pub fn remove_slot(&mut self, slot: usize) {
		if let (Some(w), Some(m)) = (self.windows.get_mut(slot), self.masks.get_mut(slot)) {
			*w = 0;
			*m = 0;
		}
		self.clear_strikes(slot);
	}

	fn clear_strikes(&mut self, slot: usize) {
		if let Some(strikes) = self.strikes.get_mut(slot) {
			*strikes = 0;
		}
	}

	/// A notice to the window was not taken in time. After [`MAX_STRIKES`] in a row the window is dropped; whether it was.
	pub fn strike(&mut self, window: u32) -> bool {
		let Some(slot) = self.slot_of(window) else {
			return false;
		};
		let strikes = self.strikes.get_mut(slot).map_or(MAX_STRIKES, |strikes| {
			*strikes = strikes.saturating_add(1);
			*strikes
		});
		if strikes >= MAX_STRIKES {
			self.remove_slot(slot);
			return true;
		}
		false
	}

	/// A notice to the window was taken: its run of misses ends.
	pub fn taken(&mut self, window: u32) {
		if let Some(slot) = self.slot_of(window) {
			self.clear_strikes(slot);
		}
	}

	/// The window in a slot, or 0.
	pub fn window(&self, slot: usize) -> u32 {
		self.windows.get(slot).copied().unwrap_or(0)
	}

	/// The channels a window is subscribed to.
	pub fn channels_of(&self, window: u32) -> u16 {
		self.slot_of(window)
			.and_then(|slot| self.masks.get(slot).copied())
			.unwrap_or(0)
	}

	/// How many windows are subscribed.
	pub fn count(&self) -> usize {
		self.windows.iter().filter(|&&w| w != 0).count()
	}

	/// The slots (bit N is slot N) whose windows are subscribed to the channel.
	pub fn slots_for(&self, channel: Channel) -> u8 {
		let Some(index) = channel.index() else {
			return 0;
		};
		let mut slots = 0u8;
		for (slot, (&w, &m)) in self.windows.iter().zip(self.masks.iter()).enumerate() {
			if w != 0 && m & (1 << index) != 0 {
				slots |= 1 << slot;
			}
		}
		slots
	}

	/// The slots of every window, whatever it subscribed to.
	pub fn all_slots(&self) -> u8 {
		let mut slots = 0u8;
		for (slot, &w) in self.windows.iter().enumerate() {
			if w != 0 {
				slots |= 1 << slot;
			}
		}
		slots
	}

	/// Drops every window `alive` says is gone; how many went.
	pub fn sweep<F: Fn(u32) -> bool>(&mut self, alive: F) -> usize {
		let mut gone = 0;
		for slot in 0..MAX_SUBSCRIBERS {
			let window = self.window(slot);
			if window != 0 && !alive(window) {
				self.remove_slot(slot);
				gone += 1;
			}
		}
		gone
	}
}

# The host link's frames as the conformance tool needs them: packets out, packets in, messages whole (SPEC.md, "Frame grammar").
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Written from the specification and independent of both codecs, as the shared vectors are."""

import re
import zlib

MAX_PAYLOAD = 4096
HEADER_MAX = 64
_HEADER = re.compile(rb"^LHQ-PKT 1 ([a-z]{1,16}) (0|[1-9][0-9]{0,9}) ([ME]) (0|[1-9][0-9]{0,3}) ([0-9a-f]{8})\r\n$")
_TOKEN = re.compile(r"^([a-z]{1,16})(?:\.([2-9]|[1-9][0-9])|-([a-z0-9]{1,16}))?$")


def packet(channel, ident, more, payload):
	head = ("LHQ-PKT 1 %s %d %s %d" % (channel, ident, "M" if more else "E", len(payload))).encode()
	crc = "%08x" % (zlib.crc32(head + payload) & 0xFFFFFFFF)
	return head + b" " + crc.encode() + b"\r\n" + payload


def body(op, fields=(), data=b""):
	text = "op=%s\n" % op + "".join("%s=%s\n" % (k, v) for k, v in fields) + "\n"
	return text.encode() + data


def packets_of(channel, ident, payload):
	"""A message as packets of at most 4,096 bytes."""
	parts = [payload[i : i + MAX_PAYLOAD] for i in range(0, len(payload), MAX_PAYLOAD)] or [b""]
	return [packet(channel, ident, i < len(parts) - 1, part) for i, part in enumerate(parts)]


class Message:
	def __init__(self, channel, ident, op, fields, data):
		self.channel = channel
		self.id = ident
		self.op = op
		self.fields = fields
		self.data = data

	def get(self, key):
		for k, v in self.fields:
			if k == key:
				return v
		return None

	def __repr__(self):
		return "%s %s %s%s" % (self.channel, self.op, " ".join("%s=%s" % (k, v[:40]) for k, v in self.fields[1:]), " +%d bytes" % len(self.data) if self.data else "")


def parse_body(raw):
	"""(fields, data), or None when the body breaks the body rules."""
	fields = []
	at = 0
	while True:
		end = raw.find(b"\n", at)
		if end < 0:
			return None
		if end == at:
			return fields, raw[end + 1 :]
		line = raw[at:end]
		if b"=" not in line:
			return None
		key, _, value = line.partition(b"=")
		if not re.match(rb"^[a-z0-9_-]{1,32}$", key) or len(value) > 256:
			return None
		if not fields and key != b"op":
			return None
		fields.append((key.decode(), value.decode("utf-8", "replace")))
		at = end + 1


class Parser:
	"""Reads what the helper writes: frames that start a line, packets joined into messages, anything else noise."""

	def __init__(self):
		self.buf = b""
		self.open = {}
		self.noise = 0

	def feed(self, chunk):
		"""Returns the messages (and `("bad", reason)` entries) the new bytes finished."""
		self.buf += chunk
		out = []
		while True:
			end = self.buf.find(b"\n")
			if end < 0:
				if len(self.buf) > 4 * HEADER_MAX and not self.buf.startswith(b"LHQ-PKT"):
					self.noise += len(self.buf)
					self.buf = b""
				return out
			line = self.buf[: end + 1]
			if not line.startswith(b"LHQ-PKT "):
				self.noise += len(line)
				self.buf = self.buf[end + 1 :]
				continue
			m = _HEADER.match(line)
			if not m:
				out.append(("bad", "header %r" % line[:70]))
				self.buf = self.buf[end + 1 :]
				continue
			length = int(m.group(4))
			if len(self.buf) < len(line) + length:
				return out
			payload = self.buf[len(line) : len(line) + length]
			self.buf = self.buf[len(line) + length :]
			head = line[: line.rindex(b" ")]
			if "%08x" % (zlib.crc32(head + payload) & 0xFFFFFFFF) != m.group(5).decode():
				out.append(("bad", "crc on %s" % m.group(1).decode()))
				continue
			channel, ident, more = m.group(1).decode(), int(m.group(2)), m.group(3) == b"M"
			state = self.open.get(channel)
			if state is None or state[0] != ident:
				state = (ident, b"")
			state = (ident, state[1] + payload)
			if more:
				self.open[channel] = state
				continue
			self.open.pop(channel, None)
			parsed = parse_body(state[1])
			if parsed is None:
				out.append(("bad", "malformed body on %s" % channel))
				continue
			fields, data = parsed
			out.append(Message(channel, ident, fields[0][1], fields, data))


def caps_ok(value):
	"""A `caps` or `mods` value: at most 256 bytes. Tokens of `caps` are the three shapes; `mods` items are free-form but have no comma or space."""
	return len(value.encode()) <= 256


def caps_wellformed(value):
	return caps_ok(value) and all(_TOKEN.match(t) for t in value.split(",") if t != "") and "" not in value.split(",")


def mods_wellformed(value):
	return caps_ok(value) and all(re.match(r"^[^\s,\x00-\x1f\x7f]+$", t) for t in value.split(","))


def listed_channels(caps_value):
	"""The channel names a caps value lists (a bare name or name.N)."""
	names = set()
	for token in caps_value.split(","):
		m = _TOKEN.match(token)
		if m and not m.group(3):
			names.add(m.group(1))
	return names

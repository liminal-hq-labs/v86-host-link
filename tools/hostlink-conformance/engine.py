# Replays a session against a helper: sends what the page sends, checks what the helper answers, skips what its caps do not cover.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

import json
import os
import re
import time

import wire

PASS, FAIL, SKIP = "PASS", "FAIL", "SKIP"
HELLO_WAIT = 20.0
DEFAULT_WAIT = 4.0


class Failed(Exception):
	pass


class Skipped(Exception):
	pass


def load_sessions(folder):
	sessions = []
	for name in sorted(os.listdir(folder)):
		if name.endswith(".json"):
			with open(os.path.join(folder, name), encoding="utf-8") as handle:
				sessions.append(json.load(handle))
	return sessions


class Run:
	"""One session's state: the stream, what has arrived, what was sent and the values saved from messages."""

	def __init__(self, target, session):
		self.target = target
		self.session = session
		self.transport = None
		self.parser = wire.Parser()
		self.queue = []
		self.bad = []
		self.next_id = 0
		self.owed = 0
		self.vars = {}
		self.helper_caps = None
		self.helper_max = None
		self.helper_window = None

	# Transport.
	def open(self):
		self.transport = self.target.start()
		self.parser = wire.Parser()
		self.queue = []

	def pump(self, seconds):
		try:
			chunk = self.transport.read(seconds)
		except EOFError as error:
			raise Failed("the helper's port ended: %s" % error)
		for item in self.parser.feed(chunk) if chunk else []:
			if isinstance(item, tuple):
				self.bad.append(item[1])
			else:
				self.queue.append(item)

	def send_bytes(self, raw, counts=True):
		self.transport.write(raw)
		if counts:
			self.owed += len(raw)

	# Values.
	def sub(self, text):
		return re.sub(r"\$\{(\w+)\}", lambda m: self.vars.get(m.group(1), m.group(0)), text)

	def check_field(self, msg, key, want, credit_owed):
		have = msg.get(key)
		if isinstance(want, str):
			return have == self.sub(want), "%s=%r, want %r" % (key, have, self.sub(want))
		if want.get("present"):
			return have is not None, "%s missing" % key
		if want.get("absent"):
			return have is None, "%s=%r, want it absent" % (key, have)
		if "matches" in want:
			return have is not None and re.match(want["matches"], have) is not None, "%s=%r does not match %s" % (key, have, want["matches"])
		if want.get("caps"):
			if have is None:
				return False, "%s missing" % key
			ok = wire.caps_wellformed(have) if key == "caps" else wire.mods_wellformed(have)
			return ok, "%s=%r is not a well-formed list of at most 256 bytes" % (key, have)
		if want.get("credited"):
			return have == str(credit_owed), "%s=%r, want %d (what the page sent since the last credit)" % (key, have, credit_owed)
		return False, "unknown field check %r" % (want,)

	def why_not(self, msg, exp):
		"""None when `msg` is what `exp` describes, else why not."""
		if msg.channel != exp["channel"] or msg.op != exp["op"]:
			return "is %s %s" % (msg.channel, msg.op)
		for key, want in (exp.get("fields") or {}).items():
			ok, reason = self.check_field(msg, key, want, self.owed)
			if not ok:
				return reason
		data = exp.get("data_hex")
		if isinstance(data, dict):
			if data.get("nonempty") and not msg.data:
				return "no data"
		elif data is not None and msg.data.hex() != data:
			return "data %r, want %r" % (msg.data[:40], bytes.fromhex(data)[:40])
		return None

	# Steps.
	def step_expect(self, step):
		exp = step["expect"]
		deadline = time.monotonic() + (exp.get("timeout_ms", 0) / 1000.0 or (HELLO_WAIT if not self.helper_caps else DEFAULT_WAIT))
		nearest = None
		while True:
			for msg in list(self.queue):
				reason = self.why_not(msg, exp)
				if reason is None:
					self.queue.remove(msg)
					for name, key in (exp.get("save") or {}).items():
						self.vars[name] = msg.get(key) or ""
					if msg.channel == "ctl" and msg.op == "credit":
						self.owed = 0
					return msg
				if msg.channel == exp["channel"] and msg.op == exp["op"]:
					nearest = "%s %s: %s" % (msg.channel, msg.op, reason)
			if time.monotonic() >= deadline:
				break
			self.pump(min(0.25, max(0.01, deadline - time.monotonic())))
		seen = ", ".join(repr(m) for m in self.queue[:5]) or "nothing"
		raise Failed("expected %s %s%s; %s" % (exp["channel"], exp["op"], " (%s)" % nearest if nearest else "", "got " + seen + ("; bad frames: %s" % self.bad[:3] if self.bad else "")))

	def step_none(self, step):
		exp = step["expect_none"]
		end = time.monotonic() + step.get("wait_ms", 700) / 1000.0
		while True:
			for msg in self.queue:
				if (not exp.get("channel") or msg.channel == exp["channel"]) and (not exp.get("op") or msg.op == exp["op"]):
					raise Failed("did not expect %r" % msg)
			if time.monotonic() >= end:
				return
			self.pump(min(0.25, max(0.01, end - time.monotonic())))

	def encode(self, send):
		ident = send.get("id")
		if ident is None:
			ident = self.next_id
			self.next_id += 1
		fields = [(k, self.sub(v)) for k, v in send.get("fields", [])]
		payload = wire.body(send["op"], fields, bytes.fromhex(send.get("data_hex", "")))
		return ident, wire.packets_of(send["channel"], ident, payload)

	def step_send(self, step):
		send = step["send"]
		ident, packets = self.encode(send)
		is_hello = send["channel"] == "ctl" and send["op"] == "hello"
		for packet in packets:
			self.send_bytes(packet, counts=not is_hello)

	def step_send_large(self, step):
		spec = step["send_large"]
		limit = self.helper_max
		if limit is None:
			raise Failed("the helper named no max")
		filler = b"\x00" * (limit + 1)
		ident = self.next_id
		self.next_id += 1
		head = wire.body(spec["op"], [(k, v) for k, v in spec.get("fields", [])], b"")
		packets = wire.packets_of(spec["channel"], ident, head + filler)
		for packet in packets:
			self.send_bytes(packet)
			# One packet in flight: the next goes when the helper has credited this one, or has answered with an error.
			deadline = time.monotonic() + 20
			while time.monotonic() < deadline:
				self.pump(0.05)
				if any(m.channel == "ctl" and m.op in ("credit", "error") for m in self.queue):
					break
			else:
				raise Failed("no credit came for a packet of the large message")
			if any(m.channel == "ctl" and m.op == "error" for m in self.queue):
				return
			self.queue = [m for m in self.queue if not (m.channel == "ctl" and m.op == "credit")]
		self.owed = 0

	def step_action(self, step):
		name = step["action"]
		if name == "restart-helper":
			self.target.stop()
			self.open()
			self.helper_caps = None
			self.owed = 0
			return
		self.target.action(name)

	def run_step(self, step):
		if "send" in step:
			self.step_send(step)
		elif "noise" in step:
			self.send_bytes(step["noise"].encode("latin-1"))
		elif "raw_hex" in step:
			self.send_bytes(bytes.fromhex(step["raw_hex"]))
		elif "send_large" in step:
			self.step_send_large(step)
		elif "expect" in step:
			msg = self.step_expect(step)
			if msg.channel == "ctl" and msg.op == "hello" and msg.get("role") == "guest":
				self.note_hello(msg)
		elif "expect_none" in step:
			self.step_none(step)
		elif "wait_ms" in step:
			end = time.monotonic() + step["wait_ms"] / 1000.0
			while time.monotonic() < end:
				self.pump(0.1)
		elif "action" in step:
			self.step_action(step)
		else:
			raise Failed("unknown step %r" % list(step))

	def note_hello(self, msg):
		self.helper_caps = wire.listed_channels(msg.get("caps") or "")
		self.helper_max = int(msg.get("max") or 0) or None
		self.helper_window = int(msg.get("window") or 0) or None

	def wait_first_hello(self):
		"""The helper speaks first when it opens the port; its caps decide whether this session applies."""
		deadline = time.monotonic() + HELLO_WAIT
		while time.monotonic() < deadline:
			for msg in self.queue:
				if msg.channel == "ctl" and msg.op == "hello" and msg.get("role") == "guest":
					self.note_hello(msg)
					return
			self.pump(0.25)
		raise Failed("the helper never said hello (%s)" % (("bad frames: %s" % self.bad[:3]) if self.bad else "nothing on the line"))

	def applies(self):
		need = self.session.get("requires", {})
		for action in need.get("actions", []):
			if action not in self.target.actions:
				raise Skipped("target cannot %s" % action)
		for channel in need.get("channels", []):
			if channel not in self.helper_caps:
				raise Skipped("helper does not list %s" % channel)
		for channel in need.get("absent", []):
			if channel in self.helper_caps:
				raise Skipped("helper lists %s" % channel)

	def execute(self):
		self.open()
		self.wait_first_hello()
		self.applies()
		for number, step in enumerate(self.session["steps"], 1):
			try:
				self.run_step(step)
			except Failed as error:
				raise Failed("step %d: %s" % (number, error))


def run_session(target, session):
	"""(status, detail, seconds) for one session; the helper is started for it and stopped after."""
	started = time.monotonic()
	run = Run(target, session)
	try:
		run.execute()
		status, detail = PASS, ""
	except Skipped as why:
		status, detail = SKIP, str(why)
	except Failed as why:
		status, detail = FAIL, str(why)
	except (OSError, RuntimeError, TimeoutError) as why:
		status, detail = FAIL, "%s: %s" % (type(why).__name__, why)
	finally:
		target.stop()
	return status, detail, time.monotonic() - started

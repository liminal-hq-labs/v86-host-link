#!/usr/bin/env python3
# Writes the host link's conformance sessions (sessions/data/*.json) from the specification, for tools/hostlink-conformance.
#
# (c) Copyright 2026 Liminal HQ, Scott Morris
# SPDX-License-Identifier: Apache-2.0 OR MIT

"""Run as `python3 -I sessions/gen_sessions.py` to write the sessions, or with `--check` to fail when the files on disk differ.

A session is one scripted exchange between a page and a helper, as JSON:

  name, description   what it shows
  spec                the part of SPEC.md it comes from
  requires            what the helper must offer for the session to apply; a session it does not cover is skipped, never failed
                        channels   channels the helper's `hello` must list in `caps`
                        absent     channels it must not list (the session tests how a helper without them behaves)
                        actions    things the target must be able to do to the guest (`copy-rtf`, `restart-helper`)
  steps               in order:
    {"send": {channel, op, fields: [[key, value], ...], data_hex, id}}   the page sends one message as one packet
    {"noise": "text"}                                                    bytes outside any frame
    {"raw_hex": "...", "note": "..."}                                    bytes as they are (a bad CRC, a frame of another kind)
    {"expect": {channel, op, fields, data_hex, save, timeout_ms}}        a message from the helper must arrive (messages that do not
                                                                         match are kept aside, so credits may arrive in any order)
    {"expect_none": {channel, op}, "wait_ms": n}                        no matching message may arrive in n ms
    {"wait_ms": n}
    {"send_large": {channel, op, fields, over_helper_max}}               a message one byte over the max the helper named, as packets,
                                                                         each sent when the helper's credit allows
    {"action": "copy-rtf" | "restart-helper"}

`data_hex` in an `expect` is a literal or {"nonempty": true}. A field in `expect` is a literal string or one of {"present": true}, {"absent": true}, {"matches": regex}, {"caps": true} (a well-formed `caps`
or `mods` value of at most 256 bytes) and {"credited": true} (the byte count of everything the page has sent since the last credit,
not counting a `hello`). A string with `${name}` takes the value `save` stored from an earlier message (`"save": {"name": "field"}`).
The helper's own opening `hello` is the first message in the queue: a session that wants it begins with an `expect` for it.

The expectations come from SPEC.md, not from any helper.
"""

import json
import os
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "data")

PAGE_CAPS = "clip,file,time,display"
KIT_CAPS = "clip,clip-html,clip-png,file,time,time-zone,display,audio,audio.2,audio-set,audio-play,power,power-shutdown,sys,sys-cpu,log,pointer,future-thing"
TEXT = "plain bold italic"


def msg(channel, op, fields=(), data_hex="", ident=None):
	body = {"channel": channel, "op": op, "fields": [[k, v] for k, v in fields]}
	if data_hex:
		body["data_hex"] = data_hex
	if ident is not None:
		body["id"] = ident
	return {"send": body}


def raw_packet(channel, ident, payload, crc=None):
	"""A packet as bytes, in hex. With `crc` the given text is written instead of the right one."""
	head = ("LHQ-PKT 1 %s %d E %d" % (channel, ident, len(payload))).encode()
	text = crc if crc is not None else "%08x" % (zlib.crc32(head + payload) & 0xFFFFFFFF)
	return (head + b" " + text.encode() + b"\r\n" + payload).hex()


def hello(caps=PAGE_CAPS, proto="1", with_caps=True):
	fields = [("proto", proto), ("role", "page"), ("app", "host-link/0.1.0")]
	if with_caps:
		fields.append(("caps", caps))
	fields.append(("max", "8388608"))
	return msg("ctl", "hello", fields)


def expect(channel, op, fields=None, **extra):
	body = {"channel": channel, "op": op}
	if fields:
		body["fields"] = fields
	body.update(extra)
	return {"expect": body}


def none(channel=None, op=None, wait_ms=700):
	body = {}
	if channel:
		body["channel"] = channel
	if op:
		body["op"] = op
	return {"expect_none": body, "wait_ms": wait_ms}


def helper_hello():
	return expect("ctl", "hello", {"proto": "1", "role": "guest", "caps": {"caps": True}, "window": {"matches": r"^\d+$"}, "max": {"matches": r"^\d+$"}})


def joined(caps=PAGE_CAPS):
	"""The helper's opening hello, then the page's, answered by the helper's second."""
	return [helper_hello(), hello(caps), helper_hello()]


def offer_after_copy():
	return [
		{"action": "copy-rtf"},
		expect("clip", "offer", {"seq": {"matches": r"^\d+$"}, "text": {"present": True}, "rtf": {"present": True}, "dib": {"absent": True}, "source": "user"}, save={"seq": "seq"}),
	]


SESSIONS = []


def session(name, description, spec, steps, channels=(), absent=(), actions=(), tags=()):
	requires = {}
	if channels:
		requires["channels"] = list(channels)
	if absent:
		requires["absent"] = list(absent)
	if actions:
		requires["actions"] = list(actions)
	SESSIONS.append({"name": name, "description": description, "spec": spec, "requires": requires, "tags": list(tags), "steps": steps})


def build():
	# Hello and credits.
	session("hello-helper-first", "The helper says hello when it opens the port: protocol 1, its role, a window of at least one packet, a max and a well-formed caps list; it says it once.", "Hello", [expect("ctl", "hello", {"proto": "1", "role": "guest", "app": {"matches": r"^[A-Za-z0-9._-]+/\d+\.\d+\.\d+$"}, "caps": {"caps": True}, "window": {"matches": r"^(4[3-9]\d\d|[5-9]\d{3}|\d{5,})$"}, "max": {"matches": r"^\d{5,}$"}}), none("ctl", "hello", 400)])
	session("hello-page-answered", "The page's hello is answered with the helper's own, and a hello is not credited.", "Hello, Credits", [helper_hello(), hello(), helper_hello(), none("ctl", "credit", 600)])
	session("hello-twice", "A second hello (the page restarted, or a state was restored) is answered again.", "Hello", joined() + [hello(), helper_hello(), none("ctl", "credit", 400)])
	session("hello-newer-protocol", "A hello with a newer proto is answered with `error code=version` naming the hello's id; the helper then ignores the clipboard.", "Errors", [helper_hello(), hello(proto="2"), expect("ctl", "error", {"code": "version", "id": "0"}), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), none("clip", None, 800)], channels=["clip"])
	session("hello-without-caps", "A page hello with no caps key is read as the four channels of the first pages: the helper's clipboard answers.", "Capabilities", [helper_hello(), hello(with_caps=False), helper_hello(), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1", "reason": {"present": True}})], channels=["clip"])
	session("hello-helper-caps-are-well-formed", "Every token of the helper's caps (and every item of mods, when it sends them) is one of the three shapes, and the value fits 256 bytes.", "Capabilities", [expect("ctl", "hello", {"caps": {"caps": True}})])
	session("credit-after-each-packet", "The helper credits every packet it has taken, with the byte count of the page's frame.", "Credits", joined() + [msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"}), expect("ctl", "credit", {"n": {"credited": True}})], channels=["clip"])
	session("credit-counts-noise", "Noise before a packet is counted in the credit that follows it.", "Credits", joined() + [{"noise": "C:\\>dir\r\n"}, msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("ctl", "credit", {"n": {"credited": True}})], channels=["clip"])
	session("credit-one-per-packet", "Three packets one after another are credited three times, each the size of its frame.", "Credits", joined() + [msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("ctl", "credit", {"n": {"credited": True}}), msg("clip", "get", [("seq", "2"), ("fmt", "rtf")]), expect("ctl", "credit", {"n": {"credited": True}}), msg("clip", "get", [("seq", "3"), ("fmt", "dib")]), expect("ctl", "credit", {"n": {"credited": True}})], channels=["clip"])

	# Errors.
	session("error-bad-crc", "A packet with a wrong CRC is answered `error code=crc` with its id, still credited, and the next message is read.", "Errors", joined() + [{"raw_hex": raw_packet("ctl", 5, b"", crc="00000000"), "note": "LHQ-PKT 1 ctl 5 E 0 with a CRC that does not match"}, expect("ctl", "error", {"code": "crc", "id": "5"}), expect("ctl", "credit", {"n": {"credited": True}}), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"})], channels=["clip"])
	session("error-unknown-ctl-op", "An unknown op on ctl is answered `error code=unknown` with the message's id.", "Errors", joined() + [msg("ctl", "frobnicate", ident=9), expect("ctl", "error", {"code": "unknown", "id": "9"})])
	session("error-unknown-clip-op", "An unknown op on clip is answered `error code=unknown`.", "Errors", joined() + [msg("clip", "frobnicate", ident=9), expect("ctl", "error", {"code": "unknown", "id": "9"})], channels=["clip"])
	session("error-unknown-channel", "A packet on a channel the codec does not know is answered `error code=unknown` once.", "Errors", joined() + [msg("zzz", "ping", ident=11), expect("ctl", "error", {"code": "unknown", "id": "11"}), none("ctl", "error", 500)])
	session("error-malformed-body", "A clip get without its seq is a body the channel cannot use: `error code=malformed`.", "Errors", joined() + [msg("clip", "get", [("fmt", "text")], ident=12), expect("ctl", "error", {"code": "malformed", "id": "12"})], channels=["clip"])
	session("error-malformed-first-key", "A body whose first key is not op is answered `error code=malformed`.", "Body, Errors", joined() + [{"raw_hex": raw_packet("ctl", 13, b"seq=1\nop=ok\n\n"), "note": "LHQ-PKT 1 ctl 13: the body starts with seq, not op"}, expect("ctl", "error", {"code": "malformed", "id": "13"})])
	session("error-too-large", "A message past the helper's max is refused with `error code=too-large`, and the next message is read.", "Reassembly, Errors", joined() + [{"send_large": {"channel": "clip", "op": "part", "fields": [["seq", "1"], ["fmt", "dib"]], "over_helper_max": True}}, expect("ctl", "error", {"code": "too-large"}, timeout_ms=60000), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"})], channels=["clip"])

	# Clipboard.
	session("clip-offer-after-copy", "A copy in the guest is offered once: the formats present with their sizes, source user; text and rich text follow without being asked.", "Channels and messages", joined() + offer_after_copy() + [expect("clip", "data", {"seq": "${seq}", "fmt": "text"}, data_hex=TEXT.encode().hex()), expect("clip", "data", {"seq": "${seq}", "fmt": "rtf"}, data_hex={"nonempty": True})], channels=["clip"], actions=["copy-rtf"])
	session("clip-offer-once", "One copy is one offer: nothing more is offered while the clipboard does not change.", "Channels and messages", joined() + offer_after_copy() + [none("clip", "offer", 1200)], channels=["clip"], actions=["copy-rtf"])
	session("clip-get-after-offer", "The page asks for a format named in the offer with its seq and gets that data.", "Channels and messages", joined() + offer_after_copy() + [expect("clip", "data", {"fmt": "text"}), msg("clip", "get", [("seq", "${seq}"), ("fmt", "text")]), expect("clip", "data", {"seq": "${seq}", "fmt": "text"}, data_hex=TEXT.encode().hex())], channels=["clip"], actions=["copy-rtf"])
	session("clip-get-stale-seq", "A get for a clipboard that has changed is refused with reason changed.", "Channels and messages", joined() + offer_after_copy() + [msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1", "reason": "changed"})], channels=["clip"], actions=["copy-rtf"])
	session("clip-set-then-ok", "A set and its part are answered ok with the set's seq, and the guest's own change is not offered back.", "Channels and messages", joined() + [msg("clip", "set", [("seq", "40"), ("formats", "text")]), msg("clip", "part", [("seq", "40"), ("fmt", "text")], data_hex="68656c6c6f"), expect("clip", "ok", {"seq": "40"}), none("clip", "offer", 1200)], channels=["clip"])
	session("clip-part-without-set", "A part with no set before it is refused with reason no-set.", "Channels and messages", joined() + [msg("clip", "part", [("seq", "41"), ("fmt", "text")], data_hex="6162"), expect("clip", "refused", {"seq": "41", "reason": "no-set"})], channels=["clip"])
	session("clip-set-no-formats", "A set naming no format the helper knows is refused with reason no-formats.", "Channels and messages", joined() + [msg("clip", "set", [("seq", "42"), ("formats", "bogus")]), expect("clip", "refused", {"seq": "42", "reason": "no-formats"})], channels=["clip"])
	session("clip-pause-resume", "While clip is paused nothing is offered; after resume the next copy is.", "Channels and messages", joined() + [msg("ctl", "pause", [("channel", "clip")]), {"action": "copy-rtf"}, none("clip", "offer", 1200), msg("ctl", "resume", [("channel", "clip")]), {"action": "copy-rtf"}, expect("clip", "offer", {"source": "user"})], channels=["clip"], actions=["copy-rtf"])
	session("restart-mid-session", "A helper that restarts says hello again; the page's hello is answered and the clipboard works.", "Hello, Versions and restore", joined() + [{"action": "restart-helper"}, helper_hello(), hello(), helper_hello(), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"})], channels=["clip"], actions=["restart-helper"])

	# Capabilities.
	session("caps-page-without-clip", "A page that does not list clip gets no offers, and a clip request is declined with `error code=refused`.", "Capabilities, Errors", [helper_hello(), hello("file,time"), helper_hello(), {"action": "copy-rtf"}, none("clip", None, 1200), msg("clip", "get", [("seq", "1"), ("fmt", "text")], ident=21), expect("ctl", "error", {"code": "refused", "id": "21"})], channels=["clip"], actions=["copy-rtf"])
	session("caps-page-with-every-token", "A page listing every token of the kit (channels, a version 2, features, one nobody knows) is answered normally, with no error.", "Capabilities", [helper_hello(), hello(KIT_CAPS), helper_hello(), none("ctl", "error", 600), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"})], channels=["clip"])
	session("caps-version-two-on-one-side", "A page that lists clip.2 beside clip, which the helper does not, uses version 1: the clipboard works.", "Capabilities", [helper_hello(), hello("clip,clip.2,file"), helper_hello()] + offer_after_copy(), channels=["clip"], actions=["copy-rtf"])
	limit = ",".join(["clip", "file", "time", "display"] + ["x%02d-%s" % (i, "f" * 11) for i in range(12)])
	limit = limit + "," + "z" * (256 - len(limit) - 1)
	assert len(limit) == 256
	session("caps-at-the-256-byte-limit", "A caps value of exactly 256 bytes is read: the hello is answered and the clipboard works.", "Capabilities", [helper_hello(), hello(limit), helper_hello(), none("ctl", "error", 600), msg("clip", "get", [("seq", "1"), ("fmt", "text")]), expect("clip", "refused", {"seq": "1"})], channels=["clip"])
	session("caps-unknown-tokens-ignored", "Tokens that are not one of the three shapes, and names nobody knows, are ignored; clip is still read.", "Capabilities", [helper_hello(), hello("clip,wat,wat.2,wat-x,CLIP,clip.1,clip.100,,a-"), helper_hello()] + offer_after_copy(), channels=["clip"], actions=["copy-rtf"])
	session("caps-channel-turned-off-mid-session", "A new hello without clip turns it off; a new hello with clip turns it back on.", "Capabilities", joined() + offer_after_copy() + [hello("file,time"), helper_hello(), {"action": "copy-rtf"}, none("clip", "offer", 1200), hello("clip,file"), helper_hello(), {"action": "copy-rtf"}, expect("clip", "offer", {"source": "user"})], channels=["clip"], actions=["copy-rtf"])

	# Kit channels: applied only to a helper that lists them; a page that did not list the channel is declined.
	for channel, op, fields in [("power", "shutdown", []), ("audio", "set", [("master", "50")]), ("sys", "get", []), ("log", "level", [("level", "info")])]:
		session("kit-%s-without-token-is-refused" % channel, "A helper that lists %s declines a `%s` from a page that did not list it, with `error code=refused`." % (channel, op), "Capabilities, Channels", [helper_hello(), hello(PAGE_CAPS), helper_hello(), msg(channel, op, fields, ident=31), expect("ctl", "error", {"code": "refused", "id": "31"})], channels=[channel])
	session("kit-sys-get-answers", "A helper that lists sys answers `sys get` with `sys info`.", "Channels and messages", [helper_hello(), hello(PAGE_CAPS + ",sys"), helper_hello(), msg("sys", "get"), expect("sys", "info", {"os": {"present": True}, "app": {"present": True}, "uptime": {"matches": r"^\d+$"}, "memtotal": {"matches": r"^\d+$"}, "memfree": {"matches": r"^\d+$"}, "clock": {"matches": r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$"}, "bias": {"matches": r"^-?\d+$"}})], channels=["sys"])
	session("kit-channel-absent-is-unknown", "A helper that does not list audio answers an audio message with `error code=unknown`, once.", "Capabilities, Errors", [helper_hello(), hello(PAGE_CAPS + ",audio"), helper_hello(), msg("audio", "host", [("output", "on"), ("mic", "off"), ("volume", "70")], ident=33), expect("ctl", "error", {"code": "unknown", "id": "33"}), none("ctl", "error", 500)], absent=["audio"])
	return SESSIONS


def finish():
	for s in SESSIONS:
		assert s["steps"], s["name"]


def main():
	check = "--check" in sys.argv
	build()
	finish()
	names = [s["name"] for s in SESSIONS]
	assert len(set(names)) == len(names)
	wanted = {s["name"] + ".json": (json.dumps(s, indent="\t", ensure_ascii=False) + "\n").encode() for s in SESSIONS}
	os.makedirs(OUT, exist_ok=True)
	existing = set(os.listdir(OUT))
	bad = []
	for fname, content in sorted(wanted.items()):
		path = os.path.join(OUT, fname)
		if check:
			if not os.path.exists(path) or open(path, "rb").read() != content:
				bad.append(fname)
		else:
			with open(path, "wb") as handle:
				handle.write(content)
	for fname in sorted(existing - set(wanted)):
		bad.append(fname + " (no longer generated)")
	if check and bad:
		print("host-link sessions differ from gen_sessions.py: " + ", ".join(bad), file=sys.stderr)
		return 1
	if not check and bad:
		print("stale files, remove them by name: " + ", ".join(bad), file=sys.stderr)
		return 1
	print("host-link sessions: %d" % len(names))
	return 0


if __name__ == "__main__":
	sys.exit(main())

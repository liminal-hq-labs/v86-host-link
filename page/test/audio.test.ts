// The audio channel's message shapes against the shared vector `audio-ops`: what the builders write and what the parsers read.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { hostFields, parseDevices, parseMixer, parsePlayed, parseWatch, playFields, setFields, statsFields } from "../src/audio.ts";
import { FrameParser } from "../src/frame.ts";
import { Mux, writeBody, type Message } from "../src/message.ts";

const DIR = join(import.meta.dir, "../../vectors/data");

/** The vector's messages, read the way the link reads them. */
function vectorMessages(): Message[] {
	const parser = new FrameParser();
	const mux = new Mux();
	const messages: Message[] = [];
	for (const event of parser.push(new Uint8Array(readFileSync(join(DIR, "audio-ops.bin"))))) {
		if (event.kind !== "packet") continue;
		const out = mux.push(event.channel, event.id, event.more, event.payload);
		if (out && "message" in out) messages.push(out.message);
	}
	return messages;
}

const byOp = (op: string): Message => vectorMessages().find((m) => m.op === op)!;
const text = (fields: Iterable<readonly [string, string | number]>, op: string) => new TextDecoder().decode(writeBody(op, fields));

describe("audio shapes", () => {
	test("devices reads the counts, the names and the driver", () => {
		expect(parseDevices(byOp("devices"))).toEqual({ out: 1, in: 1, mixers: 1, outname: "AC'97 Audio", inname: "AC'97 Audio", driver: "5.1" });
	});

	test("mixer reads percents, mutes, lines and the source", () => {
		expect(parseMixer(byOp("mixer"))).toEqual({ master: 80, wave: 100, mic: 0, rec: 0, mastermute: false, wavemute: false, micmute: true, lines: 6, source: "user" });
	});

	test("a mixer with no line and no level is an empty one", () => {
		const message = { channel: "audio", id: 1, op: "mixer", fields: [["op", "mixer"], ["lines", "0"], ["source", "user"]], data: new Uint8Array(0) } as Message;
		expect(parseMixer(message)).toEqual({ lines: 0, source: "user" });
		message.fields = [["op", "mixer"], ["master", "40"]];
		expect(parseMixer(message)).toBeNull();
	});

	test("played reads the sound and whether it started", () => {
		expect(parsePlayed(byOp("played"))).toEqual({ sound: "test", ok: true });
	});

	test("watch reads open and closed, and nothing else", () => {
		expect(parseWatch(byOp("watch"))).toBe("open");
		expect(parseWatch({ ...byOp("watch"), fields: [["op", "watch"], ["state", "closed"]] })).toBe("closed");
		expect(parseWatch({ ...byOp("watch"), fields: [["op", "watch"], ["state", "ajar"]] })).toBeNull();
		expect(parseWatch(byOp("devices"))).toBeNull();
	});

	test("a message of another channel or op is not read", () => {
		const devices = byOp("devices");
		expect(parseMixer(devices)).toBeNull();
		expect(parseDevices({ ...devices, channel: "sys" })).toBeNull();
		expect(parseDevices({ ...devices, fields: devices.fields.filter(([k]) => k !== "mixers") })).toBeNull();
	});

	test("the builders write the vector's own bodies", () => {
		expect(text(setFields({ master: 55, mastermute: false }), "set")).toBe(text(byOp("set").fields.slice(1), "set"));
		expect(text(playFields("test"), "play")).toBe(text(byOp("play").fields.slice(1), "play"));
		expect(text(hostFields({ output: "on", mic: "off", volume: 70 }), "host")).toBe(text(byOp("host").fields.slice(1), "host"));
		expect(text(statsFields({ frames: 22050, underruns: 0, rate: 22050, pitch: 1000 }), "stats")).toBe(text(byOp("stats").fields.slice(1), "stats"));
	});

	test("set leaves out what it was not given and keeps a percent in range", () => {
		expect(setFields({ mastermute: true })).toEqual([["mastermute", 1]]);
		expect(setFields({ master: 140.4 })).toEqual([["master", 100]]);
		expect(setFields({ master: -3 })).toEqual([["master", 0]]);
		expect(setFields({})).toEqual([]);
	});
});

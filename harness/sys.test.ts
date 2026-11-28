// The demo's system glue without a browser: which tokens a switch changes, the poller's timers, the log buffer, and the words of the System row.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: bun test --preload ./sys-preload.ts sys.test.ts

import { describe, expect, test } from "bun:test";
import { canShutDown, capsFor, channelOf, createLogBuffer, createPoller, initialSwitches, messages, offsetText, switchBoard, systemLines, uptimeText } from "../demo/kit-sys.js";

describe("switches", () => {
	const page = ["clip", "file", "time", "display", "audio"];

	test("a token belongs to its channel whatever its shape", () => {
		expect(["audio", "audio.2", "audio-set", "log"].map(channelOf)).toEqual(["audio", "audio", "audio", "log"]);
	});

	test("the defaults: clipboard and audio follow the page, system and log and power are on", () => {
		expect(initialSwitches(page)).toEqual({ clip: true, audio: true, sys: true, power: true });
		expect(initialSwitches(["file", "time", "display"])).toEqual({ clip: false, audio: false, sys: true, power: true });
	});

	test("the first hello lists the defaults: sys, log and power join the page's list", () => {
		expect(switchBoard(page).tokens()).toEqual([...page, "sys", "log", "power"]);
	});

	test("a group that is off loses every token of its channels, and gets them back", () => {
		const board = switchBoard(["clip", "audio", "audio.2", "audio-set", "file"]);
		expect(board.set("audio", false)).toEqual(["clip", "file", "sys", "log", "power"]);
		expect(board.set("sys", false)).toEqual(["clip", "file", "power"]);
		expect(board.set("audio", true)).toEqual(["clip", "audio", "audio.2", "audio-set", "file", "power"]);
		expect(board.set("sys", true)).toEqual(["clip", "audio", "audio.2", "audio-set", "file", "sys", "log", "power"]);
	});

	test("capsFor keeps tokens of no group and drops a switched-off clipboard", () => {
		expect(capsFor(["clip", "clip-html", "file", "time"], { clip: false, audio: true, sys: false, power: false })).toEqual(["file", "time"]);
	});

	test("a switch can be turned off and on any number of times without growing the list", () => {
		const board = switchBoard(page);
		for (let n = 0; n < 20; n++) {
			board.set("power", false);
			board.set("power", true);
		}
		expect(board.tokens()).toEqual([...page, "sys", "log", "power"]);
	});

	test("every switch off leaves only the tokens no group controls", () => {
		const board = switchBoard(page);
		for (const key of ["clip", "audio", "sys", "power"]) board.set(key, false);
		expect(board.tokens()).toEqual(["file", "time", "display"]);
	});
});

describe("the poller", () => {
	const fake = () => {
		const log: string[] = [];
		let next = 0;
		return {
			log,
			timers: {
				setInterval: (_fn: unknown, ms: number) => (log.push(`set ${ms}`), ++next),
				clearInterval: (id: number) => log.push(`clear ${id}`),
			},
		};
	};

	test("makes no timer until it is opened, asks at once, and clears the one timer on close", () => {
		const { log, timers } = fake();
		let asked = 0;
		const poller = createPoller(() => asked++, timers);
		expect(log).toEqual([]);
		expect(poller.running).toBe(false);
		poller.open();
		expect(asked).toBe(1);
		expect(log).toEqual(["set 1000"]);
		poller.open();
		expect(log).toEqual(["set 1000"]);
		poller.close();
		poller.close();
		expect(log).toEqual(["set 1000", "clear 1"]);
		expect(poller.running).toBe(false);
	});

	test("opening and closing a hundred times leaves no timer running", () => {
		const { log, timers } = fake();
		const poller = createPoller(() => {}, timers);
		for (let n = 0; n < 100; n++) {
			poller.open();
			poller.close();
		}
		expect(log.filter((l) => l.startsWith("set")).length).toBe(100);
		expect(log.filter((l) => l.startsWith("clear")).length).toBe(100);
		expect(poller.running).toBe(false);
	});
});

describe("the log buffer", () => {
	const line = (n: number, level = "info") => ({ level, src: "hostlink", text: `line ${n}` });

	test("keeps nothing while closed", () => {
		const log = createLogBuffer();
		expect(log.push(line(1))).toBe(false);
		expect(log.lines).toEqual([]);
	});

	test("keeps the last 200 while open and forgets them on close", () => {
		const log = createLogBuffer(200);
		log.open();
		for (let n = 0; n < 250; n++) log.push(line(n));
		expect(log.lines.length).toBe(200);
		expect(log.lines[0]!.text).toBe("line 50");
		expect(log.lines[199]!.text).toBe("line 249");
		log.close();
		expect(log.lines).toEqual([]);
	});

	test("the text is the lines at or above the wanted level", () => {
		const log = createLogBuffer();
		log.open();
		log.push(line(1, "info"));
		log.push({ level: "warn", src: "audio", text: "no mixer" });
		log.push({ level: "error", src: "", text: "bad" });
		expect(log.text("warn")).toBe("warn  audio: no mixer\nerror -: bad");
		expect(log.text("error")).toBe("error -: bad");
		expect(log.text("info").split("\n").length).toBe(3);
	});
});

describe("words", () => {
	test("uptime", () => {
		expect(uptimeText(5)).toBe("5 s");
		expect(uptimeText(61)).toBe("1 min");
		expect(uptimeText(3725)).toBe("1 h 02 min");
		expect(uptimeText(90061)).toBe("1 d 1 h 01 min");
	});

	test("the offset is east of UTC, and the bias is minutes west", () => {
		expect(offsetText(300)).toBe("−5");
		expect(offsetText(-330)).toBe("+5:30");
		expect(offsetText(0)).toBe("±0");
	});

	test("the System row's lines", () => {
		const lines = systemLines({ os: "Windows 5.2.3790", app: "HOSTLINK/0.1.0", uptime: 93, memtotal: 262144, memfree: 131072, idle: 87, clock: "2026-11-28T14:03:09", bias: 300, zone: "Eastern Standard Time" });
		expect(lines).toEqual({
			os: "Windows 5.2.3790, HOSTLINK/0.1.0",
			uptime: "up 1 min",
			memory: "memory 128 of 256 MiB free",
			memoryUsed: 50,
			idle: "idle 87 %",
			clock: "clock 2026-11-28 14:03:09, UTC−5 Eastern Standard Time",
		});
		expect(systemLines({ os: "x", app: "y", uptime: 0, memtotal: 1024, memfree: 1024, clock: "2026-01-01T00:00:00", bias: 0 }).idle).toBe(messages.noIdle);
	});
});

describe("Shut down the PC", () => {
	const stats = (caps: string[], state = "ready") => ({ state, peer: { caps } });

	test("needs a ready link, the page's power switch and the PC's power-shutdown", () => {
		expect(canShutDown(stats(["clip", "power", "power-shutdown"]), "clip,power")).toBe(true);
		expect(canShutDown(stats(["clip", "power", "power-shutdown"]), "clip")).toBe(false);
		expect(canShutDown(stats(["clip", "power"]), "clip,power")).toBe(false);
		expect(canShutDown(stats(["clip"]), "clip,power")).toBe(false);
		expect(canShutDown(stats(["power", "power-shutdown"], "waiting"), "power")).toBe(false);
		expect(canShutDown({ state: "ready", peer: null }, "power")).toBe(false);
		expect(canShutDown(null, "power")).toBe(false);
	});
});

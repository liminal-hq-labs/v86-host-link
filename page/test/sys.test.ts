// The messages of `sys`, `power` and `log`: parsing what the guest reports, the page's requests and the log's levels.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { describe, expect, test } from "bun:test";
import { LOG_LEVELS, logLevelFields, logWanted, memoryUsedPercent, parseLogLine, parsePowerEnding, parseSysInfo, powerRequest, SYS_GET, SYS_GET_MS, sysGetDue } from "../src/index.ts";
import type { ChannelName } from "../src/frame.ts";
import type { Message } from "../src/message.ts";

const message = (channel: ChannelName, op: string, fields: [string, string][] = [], data = new Uint8Array(0)): Message => ({ channel, id: 1, op, fields: [["op", op], ...fields], data });
const info = (extra: [string, string][] = [], drop: string[] = []) =>
	message(
		"sys",
		"info",
		([["os", "ReactOS 0.4.16"], ["app", "HOSTLINK/0.1.0"], ["uptime", "93"], ["memtotal", "262144"], ["memfree", "131072"], ["clock", "2026-11-28T14:03:09"], ["bias", "300"]] as [string, string][]).filter(([k]) => !drop.includes(k)).concat(extra),
	);

describe("sys", () => {
	test("reads a whole info", () => {
		expect(parseSysInfo(info([["idle", "87"], ["zone", "Eastern Standard Time"]]))).toEqual({
			os: "ReactOS 0.4.16",
			app: "HOSTLINK/0.1.0",
			uptime: 93,
			memtotal: 262144,
			memfree: 131072,
			idle: 87,
			clock: "2026-11-28T14:03:09",
			bias: 300,
			zone: "Eastern Standard Time",
		});
	});

	test("idle and zone are optional, and an empty zone is none", () => {
		const read = parseSysInfo(info([["zone", ""]]))!;
		expect(read.idle).toBeUndefined();
		expect(read.zone).toBeUndefined();
	});

	test("bias is signed", () => {
		expect(parseSysInfo(info([["bias", "-600"]], ["bias"]))!.bias).toBe(-600);
		expect(parseSysInfo(info([["bias", "0"]], ["bias"]))!.bias).toBe(0);
	});

	test("a missing or malformed required key is not an info", () => {
		for (const key of ["os", "app", "uptime", "memtotal", "memfree", "clock", "bias"]) expect(parseSysInfo(info([], [key]))).toBeNull();
		expect(parseSysInfo(info([["clock", "yesterday"]], ["clock"]))).toBeNull();
		expect(parseSysInfo(info([["bias", "5h"]], ["bias"]))).toBeNull();
		expect(parseSysInfo(info([["uptime", "-1"]], ["uptime"]))).toBeNull();
		expect(parseSysInfo(message("sys", "get"))).toBeNull();
		expect(parseSysInfo(message("log", "info"))).toBeNull();
	});

	test("idle is capped at 100", () => {
		expect(parseSysInfo(info([["idle", "250"]]))!.idle).toBe(100);
	});

	test("the memory in use", () => {
		expect(memoryUsedPercent({ memtotal: 262144, memfree: 131072 })).toBe(50);
		expect(memoryUsedPercent({ memtotal: 100, memfree: 400 })).toBe(0);
		expect(memoryUsedPercent({ memtotal: 0, memfree: 0 })).toBeNull();
	});

	test("the request, and its cadence of one a second", () => {
		expect(SYS_GET).toEqual(["sys", "get"]);
		expect(sysGetDue(null, 5)).toBe(true);
		expect(sysGetDue(1000, 1000 + SYS_GET_MS - 1)).toBe(false);
		expect(sysGetDue(1000, 1000 + SYS_GET_MS)).toBe(true);
	});
});

describe("power", () => {
	test("ending names its kind", () => {
		for (const kind of ["shutdown", "logoff", "end"] as const) expect(parsePowerEnding(message("power", "ending", [["kind", kind]]))).toEqual({ kind });
		expect(parsePowerEnding(message("power", "ending", [["kind", "reboot"]]))).toBeNull();
		expect(parsePowerEnding(message("power", "ending"))).toBeNull();
		expect(parsePowerEnding(message("sys", "ending", [["kind", "end"]]))).toBeNull();
	});

	test("the requests carry no fields", () => {
		expect(powerRequest("shutdown")).toEqual(["power", "shutdown"]);
		expect(powerRequest("restart")).toEqual(["power", "restart"]);
	});
});

describe("log", () => {
	const line = (level: string, text: string, src = "hostlink") => message("log", "line", [["level", level], ["src", src]], new TextEncoder().encode(text));

	test("reads a line", () => {
		expect(parseLogLine(line("warn", "HLAUDIO.DLL: MISSING"))).toEqual({ level: "warn", src: "hostlink", text: "HLAUDIO.DLL: MISSING" });
		expect(parseLogLine(line("info", "café", "log"))!.text).toBe("café");
	});

	test("an unknown level, or another op, is not a line", () => {
		expect(parseLogLine(line("debug", "x"))).toBeNull();
		expect(parseLogLine(message("log", "level", [["level", "info"]]))).toBeNull();
		expect(parseLogLine(message("sys", "line", [["level", "info"]]))).toBeNull();
	});

	test("a line without a src reads as an empty one, and the data is cut at 1,024 bytes", () => {
		const noSrc = message("log", "line", [["level", "error"]], new TextEncoder().encode("x".repeat(2000)));
		expect(parseLogLine(noSrc)!.src).toBe("");
		expect(parseLogLine(noSrc)!.text.length).toBe(1024);
	});

	test("the level request and the severity order", () => {
		expect(logLevelFields("warn")).toEqual([["level", "warn"]]);
		expect(LOG_LEVELS).toEqual(["error", "warn", "info"]);
		expect(logWanted({ level: "error" }, "warn")).toBe(true);
		expect(logWanted({ level: "warn" }, "warn")).toBe(true);
		expect(logWanted({ level: "info" }, "warn")).toBe(false);
		expect(logWanted({ level: "info" }, "info")).toBe(true);
	});
});

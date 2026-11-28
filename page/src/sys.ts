// The messages of the `sys`, `power` and `log` channels (SPEC.md, "Channels and messages"): what the page sends and what the guest's reports
// read as. Message shapes only: nothing here knows a device, a timer or the page's rows (PAGE-2).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { field, fieldNumber, type Message } from "./message.ts";

/** What the guest says about itself in answer to `sys get`. Memory is in KiB, `uptime` in seconds and `bias` in minutes west of UTC (it may be negative). */
export interface SysInfo {
	os: string;
	app: string;
	uptime: number;
	memtotal: number;
	memfree: number;
	/** Percent of the last interval the processor was idle; only a guest whose helper lists `sys-cpu` says it. */
	idle?: number;
	/** The guest's local time as `YYYY-MM-DDTHH:MM:SS`. */
	clock: string;
	bias: number;
	zone?: string;
}

/** Why the guest says it is ending: a shutdown, a logoff, or an end of session that Windows 9x cannot tell from either. */
export const POWER_KINDS = ["shutdown", "logoff", "end"] as const;
export type PowerKind = (typeof POWER_KINDS)[number];

/** `log line`'s levels, most severe first. */
export const LOG_LEVELS = ["error", "warn", "info"] as const;
export type LogLevel = (typeof LOG_LEVELS)[number];

export interface LogLine {
	level: LogLevel;
	/** Who wrote it: `hostlink`, `audio`, `sys`, `power`, `log`. */
	src: string;
	text: string;
}

const CLOCK = /^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}$/;
const decoder = new TextDecoder();

/** `sys get`: the page's one request; the guest answers with `info`. Send it at most once a second, and only while the visitor is looking. */
export const SYS_GET: readonly [channel: "sys", op: "get"] = ["sys", "get"];

/** The cadence the page keeps for `sys get`, in milliseconds. */
export const SYS_GET_MS = 1000;

/** The least interval between two `sys get` requests the page will make. */
export function sysGetDue(lastSentMs: number | null, nowMs: number): boolean {
	return lastSentMs === null || nowMs - lastSentMs >= SYS_GET_MS;
}

/** Reads `sys info`, or null when a required key is missing or malformed. */
export function parseSysInfo(message: Message): SysInfo | null {
	if (message.channel !== "sys" || message.op !== "info") return null;
	const os = field(message, "os");
	const app = field(message, "app");
	const clock = field(message, "clock");
	const uptime = fieldNumber(message, "uptime");
	const memtotal = fieldNumber(message, "memtotal");
	const memfree = fieldNumber(message, "memfree");
	const biasText = field(message, "bias");
	if (os === undefined || app === undefined || clock === undefined || !CLOCK.test(clock)) return null;
	if (uptime === undefined || memtotal === undefined || memfree === undefined) return null;
	if (biasText === undefined || !/^-?[0-9]{1,5}$/.test(biasText)) return null;
	const info: SysInfo = { os, app, uptime, memtotal, memfree, clock, bias: Number(biasText) };
	const idle = fieldNumber(message, "idle");
	if (idle !== undefined) info.idle = Math.min(100, idle);
	const zone = field(message, "zone");
	if (zone !== undefined && zone !== "") info.zone = zone;
	return info;
}

/** The share of memory in use, 0 to 100, or null when the guest reported none. */
export function memoryUsedPercent(info: Pick<SysInfo, "memtotal" | "memfree">): number | null {
	if (info.memtotal <= 0) return null;
	return Math.round((100 * Math.max(0, info.memtotal - info.memfree)) / info.memtotal);
}

/** `power shutdown` or `power restart`: the page's request, with no fields. The guest answers `ending` or `ctl error refused`. Needs the peer's `power-shutdown`. */
export function powerRequest(kind: "shutdown" | "restart"): readonly [channel: "power", op: "shutdown" | "restart"] {
	return ["power", kind];
}

/** Reads `power ending`, or null for a `kind` this version does not know. */
export function parsePowerEnding(message: Message): { kind: PowerKind } | null {
	if (message.channel !== "power" || message.op !== "ending") return null;
	const kind = field(message, "kind");
	return POWER_KINDS.includes(kind as PowerKind) ? { kind: kind as PowerKind } : null;
}

/** Reads `log line`: the level and source from the fields and the line from the data (UTF-8, cut at 1,024 bytes). Null for a level this version does not know. */
export function parseLogLine(message: Message): LogLine | null {
	if (message.channel !== "log" || message.op !== "line") return null;
	const level = field(message, "level");
	if (!LOG_LEVELS.includes(level as LogLevel)) return null;
	return { level: level as LogLevel, src: field(message, "src") ?? "", text: decoder.decode(message.data.subarray(0, 1024)) };
}

/** `log level`: the least severe level the page wants. The guest's modules keep their own lines to it. */
export function logLevelFields(level: LogLevel): [string, string][] {
	return [["level", level]];
}

/** Whether a line is at least as severe as `wanted` (`warn` wants errors and warnings). */
export function logWanted(line: Pick<LogLine, "level">, wanted: LogLevel): boolean {
	return LOG_LEVELS.indexOf(line.level) <= LOG_LEVELS.indexOf(wanted);
}

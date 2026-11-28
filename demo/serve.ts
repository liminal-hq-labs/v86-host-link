// The demo's static server: 127.0.0.1 only, one origin, read-only, with a PID file. Run it with `bun demo/serve.ts` (or `make demo`).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Routes (everything else is a 404):
//   /            demo/                         the page
//   /page/       page/dist/                    the host-link module (rebuild it with `bun run build` in page/)
//   /v86/        demo/vendor/v86/              the emulator (scripts/fetch-v86.sh)
//   /machine/    HL_MACHINE_DIR                a staged machine, read-only: web-manifest.json, data/ and lib/ac97.js (Quill's built sound card, which the
//                                              demo loads at run time when it is there: no copy is kept here and nothing depends on it)
//   /media/      harness/media/                the test media (harness/make-test-media.sh)
// Environment: PORT (8180 to 8199, default 8180), PID_FILE (default demo/serve.pid), HL_MACHINE_DIR (default: the sound demo's staged ReactOS desktop in Quill's worktree).
// The origin policy: only a Host of this server, only same-origin requests (an Origin or Referer from elsewhere is refused), and a
// Content-Security-Policy that lets the page connect to nothing else.

import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..");
const port = Number(process.env.PORT || 8180);
if (!Number.isInteger(port) || port < 8180 || port > 8199) {
	console.error("serve: PORT must be 8180 to 8199");
	process.exit(1);
}
const machineDir = path.resolve(process.env.HL_MACHINE_DIR || path.join(os.homedir(), "source/worktrees/quill/sound-demo/site/try-reactos"));
const pidFile = path.resolve(process.env.PID_FILE || path.join(here, "serve.pid"));

const routes: [string, string, RegExp | null][] = [
	["/page/", path.join(root, "page/dist"), null],
	["/v86/", path.join(here, "vendor/v86"), null],
	["/machine/", machineDir, /^(web-manifest\.json|lib\/ac97\.js|data\/.+)$/],
	["/media/", path.join(root, "harness/media"), null],
	["/", here, /^(index\.html|demo\.js|demo\.css|kit\.js|rules\.js|kit-sys\.js)$/],
];

const types: Record<string, string> = {
	".html": "text/html; charset=utf-8",
	".js": "text/javascript; charset=utf-8",
	".mjs": "text/javascript; charset=utf-8",
	".css": "text/css; charset=utf-8",
	".json": "application/json; charset=utf-8",
	".wasm": "application/wasm",
};
const origin = `http://127.0.0.1:${port}`;
// The sound card's audio worklet is built from a blob URL (Firefox holds that to script-src), so blob: is allowed for scripts; nothing else is.
const policy = "default-src 'none'; script-src 'self' blob: 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; worker-src 'self' blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

function refuse(res: http.ServerResponse, status: number, why: string) {
	res.writeHead(status, { "content-type": "text/plain; charset=utf-8" });
	res.end(why + "\n");
}

function resolve(pathname: string): string | null {
	for (const [prefix, dir, allow] of routes) {
		if (!pathname.startsWith(prefix)) continue;
		let rel = pathname.slice(prefix.length);
		if (prefix === "/" && rel === "") rel = "index.html";
		if (rel === "" || rel.includes("\0") || rel.split("/").includes("..")) return null;
		if (allow && !allow.test(rel)) return null;
		const file = path.join(dir, rel);
		try {
			// Symlinks are how a staged machine is reached, so the real path must stay inside the route's own folder.
			const real = fs.realpathSync(file);
			if (!fs.statSync(real).isFile()) return null;
			const base = fs.realpathSync(dir);
			if (prefix !== "/machine/" && !real.startsWith(base + path.sep)) return null;
			return real;
		} catch {
			return null;
		}
	}
	return null;
}

const server = http.createServer((req, res) => {
	if (req.method !== "GET" && req.method !== "HEAD") return refuse(res, 405, "read-only");
	if (req.headers.host !== `127.0.0.1:${port}`) return refuse(res, 403, "wrong host");
	for (const header of ["origin", "referer"]) {
		const value = req.headers[header];
		if (typeof value === "string" && value !== "null" && !value.startsWith(origin + "/") && value !== origin) return refuse(res, 403, "cross-origin request");
	}
	const url = new URL(req.url || "/", origin);
	let pathname: string;
	try {
		pathname = decodeURIComponent(url.pathname);
	} catch {
		return refuse(res, 400, "bad path");
	}
	const file = resolve(pathname);
	if (!file) return refuse(res, 404, "not found");
	const size = fs.statSync(file).size;
	const headers: Record<string, string | number> = {
		"content-type": types[path.extname(file)] || "application/octet-stream",
		"content-security-policy": policy,
		"cross-origin-resource-policy": "same-origin",
		"x-content-type-options": "nosniff",
		"referrer-policy": "same-origin",
		"cache-control": "no-store",
		"accept-ranges": "bytes",
	};
	const range = /^bytes=(\d*)-(\d*)$/.exec(String(req.headers.range || ""));
	let start = 0;
	let end = size - 1;
	let status = 200;
	if (range && (range[1] || range[2])) {
		if (range[1]) {
			start = Number(range[1]);
			if (range[2]) end = Math.min(end, Number(range[2]));
		} else {
			start = Math.max(0, size - Number(range[2]));
		}
		if (start > end) return refuse(res, 416, "bad range");
		status = 206;
		headers["content-range"] = `bytes ${start}-${end}/${size}`;
	}
	headers["content-length"] = end - start + 1;
	res.writeHead(status, headers);
	if (req.method === "HEAD") return res.end();
	fs.createReadStream(file, { start, end }).pipe(res);
});

server.listen(port, "127.0.0.1", () => {
	fs.writeFileSync(pidFile, String(process.pid) + "\n");
	console.log(`serve: ${origin}/ (machine: ${machineDir}) pid ${process.pid}`);
});
const stop = () => {
	try {
		fs.unlinkSync(pidFile);
	} catch {}
	process.exit(0);
};
process.on("SIGINT", stop);
process.on("SIGTERM", stop);

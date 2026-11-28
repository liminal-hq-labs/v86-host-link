// Lets `bun test` import the demo's glue, which names the page library by the URL the browser serves it at ("/page/host-link.js"): here that is the
// package's own source.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
import path from "node:path";

const source = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../page/src/index.ts");
Bun.plugin({
	name: "host-link-page",
	setup(build) {
		build.onResolve({ filter: /^\/page\/host-link\.js$/ }, () => ({ path: source }));
	},
});

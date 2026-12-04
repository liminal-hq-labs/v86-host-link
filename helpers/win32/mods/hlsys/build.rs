// The link flags that make this a module: its own entry, the base of the channel it serves, relocations kept, 512-byte file alignment, a map for
// fault addresses (W9X-132).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::env;
use std::path::PathBuf;

fn main() {
	// One DLL for each feature, each at a base of its own (WIN-4): 0x62100000 (HLSYS), 0x62200000 (HLPOWER), 0x62300000 (HLLOG), 0x62400000 (HLTIME). HLSYS_MAP
	// names the map, so a test variant of the same module keeps a map of its own.
	let (base, map) = if env::var_os("CARGO_FEATURE_POWER").is_some() {
		("0x62200000", "HLPOWER.MAP")
	} else if env::var_os("CARGO_FEATURE_LOG").is_some() {
		("0x62300000", "HLLOG.MAP")
	} else if env::var_os("CARGO_FEATURE_TIME").is_some() {
		("0x62400000", "HLTIME.MAP")
	} else {
		("0x62100000", "HLSYS.MAP")
	};
	let map = env::var("HLSYS_MAP").unwrap_or_else(|_| map.to_string());
	// OUT_DIR is <target>/win9x/release/build/<package>-<hash>/out: the map goes beside the DLL, in <target>/win9x/release.
	let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
	let profile_dir = out
		.ancestors()
		.nth(3)
		.expect("OUT_DIR is three levels under the profile folder");
	println!("cargo:rustc-link-arg-cdylib=/ENTRY:QuillDllEntry");
	println!("cargo:rustc-link-arg-cdylib=/BASE:{base}");
	println!("cargo:rustc-link-arg-cdylib=/DYNAMICBASE:NO");
	println!("cargo:rustc-link-arg-cdylib=/FILEALIGN:512");
	println!("cargo:rustc-link-arg-cdylib=/MAP:{}", profile_dir.join(map).display());
	println!("cargo:rerun-if-env-changed=HLSYS_MAP");
	println!("cargo:rerun-if-changed=build.rs");
}

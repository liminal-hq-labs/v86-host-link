// The link flags only a program has: its entry point and a fixed base with no relocations.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

fn main() {
	// A DLL in the same workspace must not get these (a fixed image, `start` as its entry), so they are not in `.cargo/config.toml`'s shared
	// flags; `-bins` keeps them off a library.
	println!("cargo:rustc-link-arg-bins=/ENTRY:start");
	println!("cargo:rustc-link-arg-bins=/FIXED");
	println!("cargo:rerun-if-changed=build.rs");
}

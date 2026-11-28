// Layout and rule tests for the channel-module contract: the sizes and offsets both sides assume, the status numbers and the checks.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

use core::mem::{align_of, offset_of, size_of};

use hostlink_modabi::*;

/// The size of a pointer-sized field on this target: 4 on the Windows 32-bit target, 8 on the machine running the tests.
const PTR: usize = size_of::<usize>();

fn round_up(n: usize, to: usize) -> usize {
	n.div_ceil(to) * to
}

#[test]
fn info_layout_is_96_bytes_with_fixed_offsets() {
	assert_eq!(size_of::<ChanInfoV1>(), 96);
	assert_eq!(align_of::<ChanInfoV1>(), 4);
	assert_eq!(offset_of!(ChanInfoV1, size), 0);
	assert_eq!(offset_of!(ChanInfoV1, abi_major), 2);
	assert_eq!(offset_of!(ChanInfoV1, abi_minor), 4);
	assert_eq!(offset_of!(ChanInfoV1, reserved), 6);
	assert_eq!(offset_of!(ChanInfoV1, build_id), 8);
	assert_eq!(offset_of!(ChanInfoV1, name), 12);
	assert_eq!(offset_of!(ChanInfoV1, version), 28);
	assert_eq!(offset_of!(ChanInfoV1, features), 30);
	assert_eq!(offset_of!(ChanInfoV1, reserved2), 94);
}

#[test]
fn start_layout_is_20_bytes_with_fixed_offsets() {
	assert_eq!(size_of::<ChanStartV1>(), 20);
	assert_eq!(offset_of!(ChanStartV1, size), 0);
	assert_eq!(offset_of!(ChanStartV1, abi_major), 2);
	assert_eq!(offset_of!(ChanStartV1, abi_minor), 4);
	assert_eq!(offset_of!(ChanStartV1, build_id), 8);
	assert_eq!(offset_of!(ChanStartV1, table), 12);
	assert_eq!(offset_of!(ChanStartV1, table_len), 16);
}

#[test]
fn table_layout_is_a_size_then_six_pointers() {
	// 4 + 5 * 4 = 24 on the Windows target; the same shape with 8-byte pointers on the machine running the tests.
	let first = round_up(4, PTR);
	assert_eq!(offset_of!(ChanTableV1, size), 0);
	assert_eq!(offset_of!(ChanTableV1, start), first);
	assert_eq!(offset_of!(ChanTableV1, message), first + PTR);
	assert_eq!(offset_of!(ChanTableV1, window), first + 2 * PTR);
	assert_eq!(offset_of!(ChanTableV1, tick), first + 3 * PTR);
	assert_eq!(offset_of!(ChanTableV1, stop), first + 4 * PTR);
	assert_eq!(offset_of!(ChanTableV1, link), first + 5 * PTR);
	assert_eq!(size_of::<ChanTableV1>(), first + 6 * PTR);
	if PTR == 4 {
		assert_eq!(size_of::<ChanTableV1>(), 28);
	}
}

#[test]
fn the_table_before_link_is_24_bytes_and_still_whole() {
	// A module built against ABI minor 0 declares a table that ends after `stop`: 24 bytes on the Windows target, `link`'s offset anywhere.
	let first = round_up(4, PTR);
	assert_eq!(TABLE_SIZE_BASE, first + 5 * PTR);
	assert_eq!(TABLE_SIZE_BASE, offset_of!(ChanTableV1, link));
	assert_eq!(TABLE_SIZE_LINK, size_of::<ChanTableV1>());
	if PTR == 4 {
		assert_eq!(TABLE_SIZE_BASE, 24);
		assert_eq!(TABLE_SIZE_LINK, 28);
	}
	// The helper calls `link` only when the declared size covers it, whatever the module's `link` field would read as.
	assert!(!ChanTableV1::has_link(TABLE_SIZE_BASE as u32));
	assert!(!ChanTableV1::has_link(0));
	assert!(ChanTableV1::has_link(TABLE_SIZE_LINK as u32));
	assert!(ChanTableV1::has_link(TABLE_SIZE_LINK as u32 + 8));
	// Both sizes are at least the base table the loader requires.
	const { assert!(TABLE_SIZE_LINK > TABLE_SIZE_BASE) };
}

#[test]
fn the_link_states_are_down_zero_and_up_one() {
	assert_eq!((LINK_DOWN, LINK_UP), (0, 1));
	assert_eq!(ABI_MINOR, 1);
}

#[test]
fn host_layout_is_a_size_two_pointers_a_window_and_a_pointer() {
	let first = round_up(4, PTR);
	assert_eq!(offset_of!(HostV1, size), 0);
	assert_eq!(offset_of!(HostV1, send), first);
	assert_eq!(offset_of!(HostV1, log), first + PTR);
	assert_eq!(offset_of!(HostV1, hwnd), first + 2 * PTR);
	assert_eq!(
		offset_of!(HostV1, now_ms),
		round_up(first + 2 * PTR + 4, PTR)
	);
	if PTR == 4 {
		assert_eq!(size_of::<HostV1>(), 20);
	}
}

#[test]
fn an_optional_function_pointer_is_one_pointer() {
	assert_eq!(size_of::<Option<StartFn>>(), PTR);
	assert_eq!(size_of::<Option<MessageFn>>(), PTR);
	assert_eq!(size_of::<Option<SendFn>>(), PTR);
}

#[test]
fn constructors_set_their_own_sizes() {
	assert_eq!(
		usize::from(ChanInfoV1::empty().size),
		size_of::<ChanInfoV1>()
	);
	assert_eq!(
		usize::from(ChanStartV1::new(7).size),
		size_of::<ChanStartV1>()
	);
	assert_eq!(ChanStartV1::new(7).build_id, 7);
	assert_eq!(ChanTableV1::EMPTY.size as usize, size_of::<ChanTableV1>());
	assert!(ChanTableV1::EMPTY.start.is_none() && ChanTableV1::EMPTY.stop.is_none());
	assert!(ChanTableV1::EMPTY.link.is_none());
}

#[test]
fn export_names_are_the_two_the_plan_gives() {
	assert_eq!(INFO_EXPORT, "HostLinkModuleInfo");
	assert_eq!(START_EXPORT, "HostLinkModuleStart");
	assert_eq!(EXTENSION, ".DLL");
}

#[test]
fn status_numbers_round_trip_and_unknown_is_never_ok() {
	let all = [
		Status::Ok,
		Status::Refused,
		Status::Busy,
		Status::Unsupported,
		Status::Corrupt,
		Status::TooLarge,
		Status::Internal,
		Status::Missing,
		Status::Version,
		Status::NoMemory,
	];
	for (n, status) in all.into_iter().enumerate() {
		assert_eq!(status.raw(), n as u32);
		assert_eq!(Status::from_raw(n as u32), status);
		assert!(!status.name().is_empty());
	}
	for odd in [10, 11, 255, 65_536, u32::MAX] {
		assert_eq!(Status::from_raw(odd), Status::Internal);
	}
	assert_eq!(size_of::<Status>(), 4);
}

#[test]
fn names_stop_at_the_first_zero_and_fill_the_array() {
	let mut info = ChanInfoV1::empty();
	assert_eq!(info.name_bytes(), b"");
	info.name = padded(b"sys");
	assert_eq!(info.name_bytes(), b"sys");
	info.name = padded(b"abcdefghijklmnopqrst");
	assert_eq!(info.name_bytes(), b"abcdefghijklmnop");
	info.features = padded(b"sys-cpu");
	assert_eq!(info.features_bytes(), b"sys-cpu");
	assert_eq!(until_zero(b"ab\0cd"), b"ab");
	assert_eq!(until_zero(b""), b"");
}

fn good_info(build: u32) -> ChanInfoV1 {
	ChanInfoV1 {
		abi_major: ABI_MAJOR,
		abi_minor: ABI_MINOR,
		build_id: build,
		name: padded(b"sys"),
		version: 1,
		..ChanInfoV1::empty()
	}
}

#[test]
fn a_release_host_accepts_only_its_own_build() {
	let own = build_id(0x1234_5678, false);
	assert_eq!(
		check_info(&good_info(own), own, Policy::Release),
		Ok(Accepted {
			other_build: false,
			newer_minor: false
		})
	);
	assert_eq!(
		check_info(&good_info(own ^ 1), own, Policy::Release),
		Err(Status::Version)
	);
}

#[test]
fn a_development_host_accepts_another_build_and_says_so() {
	let own = build_id(0x1234_5678, true);
	assert!(is_dirty(own));
	assert_eq!(
		check_info(&good_info(own ^ 1), own, Policy::Development),
		Ok(Accepted {
			other_build: true,
			newer_minor: false
		})
	);
}

#[test]
fn another_major_or_a_short_struct_is_refused_in_either_policy() {
	let own = build_id(0x1234_5678, false);
	let mut other_major = good_info(own);
	other_major.abi_major = ABI_MAJOR + 1;
	assert_eq!(
		check_info(&other_major, own, Policy::Development),
		Err(Status::Version)
	);
	let mut short = good_info(own);
	short.size = (size_of::<ChanInfoV1>() - 1) as u16;
	assert_eq!(
		check_info(&short, own, Policy::Development),
		Err(Status::Corrupt)
	);
	short.size = 0;
	assert_eq!(
		check_info(&short, own, Policy::Release),
		Err(Status::Corrupt)
	);
}

#[test]
fn a_newer_minor_is_accepted_and_a_longer_struct_too() {
	let own = build_id(1, false);
	let mut newer = good_info(own);
	newer.abi_minor = ABI_MINOR + 1;
	newer.size = 200;
	assert_eq!(
		check_info(&newer, own, Policy::Release),
		Ok(Accepted {
			other_build: false,
			newer_minor: true
		})
	);
}

#[test]
fn the_module_checks_the_host_with_the_same_rules() {
	let own = build_id(0xabcd, false);
	assert!(check_start(&ChanStartV1::new(own), own, Policy::Release).is_ok());
	assert_eq!(
		check_start(&ChanStartV1::new(own ^ 2), own, Policy::Release),
		Err(Status::Version)
	);
	assert!(check_start(&ChanStartV1::new(own ^ 2), own, Policy::Development).is_ok());
	let mut host = ChanStartV1::new(own);
	host.abi_major = 0;
	assert_eq!(
		check_start(&host, own, Policy::Development),
		Err(Status::Version)
	);
	host = ChanStartV1::new(own);
	host.size = 3;
	assert_eq!(
		check_start(&host, own, Policy::Development),
		Err(Status::Corrupt)
	);
}

#[test]
fn build_ids_keep_the_commit_and_the_dirty_bit_apart() {
	assert_eq!(build_id(0xffff_ffff, false), 0x7fff_ffff);
	assert_eq!(build_id(0x0000_0001, true), 0x8000_0001);
	assert!(!is_dirty(build_id(0xdead_beef, false)));
	assert!(is_dirty(build_id(0xdead_beef, true)));
}

#[test]
fn nothing_panics_on_any_header_fields() {
	let own = build_id(5, false);
	let mut seed = 0x9e37_79b9u32;
	for _ in 0..2_000 {
		seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
		let mut info = ChanInfoV1::empty();
		info.size = (seed >> 16) as u16;
		info.abi_major = (seed >> 3) as u16 & 3;
		info.build_id = seed;
		let _ = check_info(&info, own, Policy::Release);
		let _ = check_info(&info, own, Policy::Development);
		let _ = Status::from_raw(seed);
	}
}

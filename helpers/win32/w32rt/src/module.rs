// The module loader: finds a module beside the program, loads it, checks it, starts it and frees it (W9X-131, W9X-135).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Loads the host link's channel modules.
//!
//! The steps, in order: build the full path from `GetModuleFileNameA(NULL)` (never a bare name, so a stale copy in the current
//! folder, the system folder or `PATH` cannot win); `LoadLibraryA` under `SetErrorMode` so that a missing, damaged or 16-bit file never
//! raises a system box; sort a null handle by `GetLastError`; find the two exports by name; `HostLinkModuleInfo` then
//! [`hostlink_modabi::check_info`]; `HostLinkModuleStart` with a `ChanStartV1` the module checks from its side. A refused module is freed at
//! once. Nothing here allocates.

use core::ffi::c_void;

use hostlink_modabi::{check_info, Accepted, ChanInfoV1, ChanStartV1, Status, INFO_EXPORT, START_EXPORT};

use crate::policy_for;
use crate::sys::{FreeLibrary, GetLastError, GetModuleFileNameA, GetProcAddress, LoadLibraryA, SetErrorMode};

/// `SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX`: no system box for a bad file, a missing file or an empty drive.
pub const ERROR_MODE: u32 = 0x0001 | 0x8000;
/// The longest path the loader builds, with its terminating zero.
pub const MAX_PATH: usize = 260;

/// A module that loaded, passed `HostLinkModuleInfo` and answered `HostLinkModuleStart`.
#[derive(Clone, Copy, Debug)]
pub struct Loaded {
	/// The module's handle, which is its load address. Pass it to [`free`].
	pub handle: usize,
	/// The flat address of the module's [`ChanTableV1`], as the module left it in `ChanStartV1::table`.
	pub table: u32,
	/// The table's length in bytes.
	pub table_len: u32,
	/// What the module said about itself.
	pub info: ChanInfoV1,
	/// What the check made of it: another build (accepted in a development build) and a newer minor.
	pub accepted: Accepted,
}

/// Why a module did not load. The module is already freed.
#[derive(Clone, Copy, Debug)]
pub struct Failure {
	/// The status to show and remember (`Missing`, `NoMemory`, `Version`, `Corrupt`).
	pub status: Status,
	/// The Windows error behind a null handle, 0 when the file loaded and a check refused it.
	pub os_error: u32,
	/// What the module said about itself, when it got that far.
	pub info: Option<ChanInfoV1>,
}

impl Failure {
	const fn status(status: Status) -> Failure {
		Failure {
			status,
			os_error: 0,
			info: None,
		}
	}
}

/// Sorts the error `LoadLibraryA` left: file, path or module not found (2, 3, 126) is `Missing`; not enough memory (8, 14) is
/// `NoMemory`; a bad image (193, such as a Windows 3.x module in the same folder) and anything else is `Version`. Windows NT
/// answers 126 for an absent file named by a full path, Windows 9x answers 2.
pub const fn status_for_error(error: u32) -> Status {
	match error {
		2 | 3 | 126 => Status::Missing,
		8 | 14 => Status::NoMemory,
		_ => Status::Version,
	}
}

/// Writes the program's folder and `name` (no zero in it) into `out`, zero-terminated, and returns the length without the zero.
/// `None` when the program's own path cannot be read or the result does not fit.
pub fn beside(name: &[u8], out: &mut [u8; MAX_PATH]) -> Option<usize> {
	// SAFETY: `out` holds MAX_PATH bytes, which is the size passed.
	let got = unsafe { GetModuleFileNameA(core::ptr::null_mut(), out.as_mut_ptr(), MAX_PATH as u32) } as usize;
	// A zero is a failure, and a length that fills the buffer was cut short.
	if got == 0 || got >= MAX_PATH {
		return None;
	}
	let cut = out.get(..got)?.iter().rposition(|b| *b == b'\\').map_or(0, |i| i + 1);
	if cut + name.len() + 1 > MAX_PATH || name.contains(&0) {
		return None;
	}
	out.get_mut(cut..cut + name.len())?.copy_from_slice(name);
	*out.get_mut(cut + name.len())? = 0;
	Some(cut + name.len())
}

type InfoFn = unsafe extern "C" fn(info: *mut ChanInfoV1) -> u32;
type StartFn = unsafe extern "C" fn(start: *mut ChanStartV1) -> u32;

/// Loads the file `name` (an upper-case 8.3 name with no folder) from the program's folder as a channel module, for a program built as
/// `own_build`. The policy follows the build id (W9X-135): release when it is clean, development when its dirty bit is set.
pub fn load_file(name: &[u8], own_build: u32) -> Result<Loaded, Failure> {
	let mut path = [0u8; MAX_PATH];
	if beside(name, &mut path).is_none() {
		return Err(Failure::status(Status::Missing));
	}
	// SAFETY: `path` is zero-terminated; the old error mode is put back before anything else can fail.
	let (handle, os_error) = unsafe {
		let old = SetErrorMode(ERROR_MODE);
		let handle = LoadLibraryA(path.as_ptr());
		let os_error = if handle.is_null() { GetLastError() } else { 0 };
		SetErrorMode(old);
		(handle, os_error)
	};
	if handle.is_null() {
		return Err(Failure {
			status: status_for_error(os_error),
			os_error,
			info: None,
		});
	}
	match start_module(handle, own_build) {
		Ok(loaded) => Ok(loaded),
		Err(failure) => {
			// SAFETY: `handle` came from LoadLibraryA above and is not used again.
			unsafe { FreeLibrary(handle) };
			Err(failure)
		}
	}
}

fn start_module(handle: *mut c_void, own_build: u32) -> Result<Loaded, Failure> {
	// SAFETY: the names are zero-terminated; a null answer is handled; the pointers are only called with the signatures the contract
	// gives them (cdecl, one address in, a status out).
	let (info_fn, start_fn): (InfoFn, StartFn) = unsafe {
		let info_fn = symbol(handle as usize, INFO_EXPORT);
		let start_fn = symbol(handle as usize, START_EXPORT);
		match (info_fn, start_fn) {
			(Some(i), Some(s)) => (
				core::mem::transmute::<usize, InfoFn>(i),
				core::mem::transmute::<usize, StartFn>(s),
			),
			_ => return Err(Failure::status(Status::Version)),
		}
	};
	let mut info = ChanInfoV1::empty();
	// SAFETY: `info` is a ChanInfoV1 of the size it declares.
	let status = Status::from_raw(unsafe { info_fn(&mut info) });
	if status != Status::Ok {
		return Err(Failure::status(status));
	}
	let accepted = match check_info(&info, own_build, policy_for(own_build)) {
		Ok(accepted) => accepted,
		Err(status) => {
			return Err(Failure {
				status,
				os_error: 0,
				info: Some(info),
			})
		}
	};
	let mut start = ChanStartV1::new(own_build);
	// SAFETY: `start` is a ChanStartV1 of the size it declares.
	let status = Status::from_raw(unsafe { start_fn(&mut start) });
	if status != Status::Ok {
		return Err(Failure {
			status,
			os_error: 0,
			info: Some(info),
		});
	}
	// A table the module did not leave, or one too short to hold its own size field, is a broken module.
	if start.table == 0 || (start.table_len as usize) < core::mem::size_of::<u32>() {
		return Err(Failure {
			status: Status::Corrupt,
			os_error: 0,
			info: Some(info),
		});
	}
	Ok(Loaded {
		handle: handle as usize,
		table: start.table,
		table_len: start.table_len,
		info,
		accepted,
	})
}

/// The address of the export `name` of the module `handle`, or `None`.
///
/// # Safety
/// `handle` must be a module handle from `LoadLibraryA` that has not been freed.
pub unsafe fn symbol(handle: usize, name: &str) -> Option<usize> {
	let mut zeroed = [0u8; 32];
	let bytes = name.as_bytes();
	if bytes.len() >= zeroed.len() {
		return None;
	}
	zeroed.get_mut(..bytes.len())?.copy_from_slice(bytes);
	let address = GetProcAddress(handle as *mut c_void, zeroed.as_ptr()) as usize;
	if address == 0 {
		None
	} else {
		Some(address)
	}
}

/// Frees a module loaded by [`load_file`]. Call it before `ExitProcess`; Windows would free it at exit anyway.
pub fn free(loaded: Loaded) {
	// SAFETY: `handle` came from LoadLibraryA and the caller drops the table with it.
	unsafe { FreeLibrary(loaded.handle as *mut c_void) };
}

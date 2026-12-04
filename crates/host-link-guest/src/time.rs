// The page's `time set`, reduced to the one number a guest needs: the zone's bias.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// The page sends the visitor's wall time (`local`, `YYYY-MM-DDTHH:MM:SS.mmm`) and the same instant in milliseconds since 1970 (`utc`). Their
// difference is the visitor's offset from UTC at that instant, daylight saving included, so the guest needs neither a zone database nor the
// name to be right: the bias is read from the pair, and the page sends a new pair as the offset changes (SPEC.md, `time set`).

use host_link_wire::{Body, BodyWriter};

/// The op of the guest's request for a fresh `time set` (SPEC.md, Time). It has no fields.
pub const ASK_OP: &[u8] = b"ask";

/// The body of a `time ask` in `out`: its length, or `None` when `out` is too small (it needs 8 bytes).
pub fn ask_body(out: &mut [u8]) -> Option<usize> {
	BodyWriter::new(out, ASK_OP).ok()?.finish(&[]).ok()
}

/// Whether a body read from the `time` channel is a `time ask` (any fields it carries are ignored).
pub fn is_ask(body: &Body<'_>) -> bool {
	body.op() == ASK_OP
}

/// The largest offset from UTC that is read as one: a day either way (the real range is -12 hours to +14).
const OFFSET_LIMIT_MINUTES: i64 = 24 * 60;

/// The `local` field as milliseconds since 1970, read as if it were UTC: `None` for anything but the shape SPEC.md gives.
pub fn local_millis(text: &[u8]) -> Option<i64> {
	let digits = |from: usize, len: usize| -> Option<i64> {
		let part = text.get(from..from + len)?;
		let mut n = 0i64;
		for &b in part {
			if !b.is_ascii_digit() {
				return None;
			}
			n = n * 10 + i64::from(b - b'0');
		}
		Some(n)
	};
	let separators = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
	if text.len() < 19 || separators.iter().any(|&(at, b)| text.get(at) != Some(&b)) {
		return None;
	}
	let (year, month, day) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
	let (hour, minute, second) = (digits(11, 2)?, digits(14, 2)?, digits(17, 2)?);
	// Milliseconds are optional; when present they are a dot and three digits.
	let millis = match text.get(19..) {
		Some([]) | None => 0,
		Some([b'.', ..]) if text.len() == 23 => digits(20, 3)?,
		_ => return None,
	};
	if !(1..=12).contains(&month)
		|| !(1..=31).contains(&day)
		|| hour > 23
		|| minute > 59
		|| second > 60
	{
		return None;
	}
	let days = days_from_civil(year, month, day);
	Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis)
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
	let year = if month <= 2 { year - 1 } else { year };
	let era = year.div_euclid(400);
	let year_of_era = year - era * 400;
	let shifted_month = (month + 9) % 12;
	let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
	let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
	era * 146_097 + day_of_era - 719_468
}

/// The `utc` field: decimal digits, at most sixteen.
pub fn utc_millis(text: &[u8]) -> Option<i64> {
	if text.is_empty() || text.len() > 16 {
		return None;
	}
	let mut n = 0i64;
	for &b in text {
		if !b.is_ascii_digit() {
			return None;
		}
		n = n * 10 + i64::from(b - b'0');
	}
	Some(n)
}

/// The time-zone bias in minutes (UTC minus local time, so a zone west of Greenwich is positive, as `TIME_ZONE_INFORMATION` has it) from the page's
/// `local` and `utc`. The offset is rounded to the nearest minute, because the page reads its two clocks a moment apart.
pub fn zone_bias(local: &[u8], utc: &[u8]) -> Option<i32> {
	let offset_ms = local_millis(local)? - utc_millis(utc)?;
	// Rounded half away from zero.
	let minutes = (offset_ms + offset_ms.signum() * 30_000) / 60_000;
	if minutes.abs() > OFFSET_LIMIT_MINUTES {
		return None;
	}
	i32::try_from(-minutes).ok()
}

/// The zone's name for the system's dialog: the page's IANA name as UTF-16 (ASCII only), cut to 31 characters and ended with a zero; `Visitor` when the
/// page gave none or one with another byte in it.
pub fn zone_name(zone: Option<&[u8]>) -> [u16; 32] {
	let mut out = [0u16; 32];
	let name = zone
		.filter(|z| !z.is_empty() && z.iter().all(|&b| (0x20..0x7f).contains(&b)))
		.unwrap_or(b"Visitor");
	for (slot, &b) in out.iter_mut().take(31).zip(name) {
		*slot = u16::from(b);
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_ask_is_a_body_with_the_op_and_no_fields_and_reads_back() {
		let mut out = [0u8; 16];
		let len = ask_body(&mut out).unwrap();
		assert_eq!(&out[..len], b"op=ask\n\n");
		let body = Body::parse(&out[..len]).unwrap();
		assert!(is_ask(&body));
		assert_eq!(body.fields().count(), 1);
		let set = Body::parse(b"op=set\nutc=1\n\n").unwrap();
		assert!(!is_ask(&set));
		assert_eq!(ask_body(&mut [0u8; 4]), None);
	}

	#[test]
	fn toronto_in_december_is_five_hours_west() {
		// 2026-12-04 12:14:00 in Toronto is 17:14:00 UTC.
		assert_eq!(
			zone_bias(b"2026-12-04T12:14:00.000", b"1796404440000"),
			Some(300)
		);
	}

	#[test]
	fn toronto_in_summer_is_four_hours_west() {
		assert_eq!(
			zone_bias(b"2026-07-01T12:00:00.000", b"1782921600000"),
			Some(240)
		);
	}

	#[test]
	fn kolkata_has_a_half_hour_and_is_east() {
		// 2026-12-04 17:14:00 UTC is 22:44:00 in India.
		assert_eq!(
			zone_bias(b"2026-12-04T22:44:00.000", b"1796404440000"),
			Some(-330)
		);
	}

	#[test]
	fn auckland_in_summer_is_thirteen_hours_east() {
		assert_eq!(
			zone_bias(b"2026-12-05T06:14:00.000", b"1796404440000"),
			Some(-780)
		);
	}

	#[test]
	fn greenwich_is_zero_and_a_missing_millisecond_part_is_fine() {
		assert_eq!(zone_bias(b"2026-12-04T17:14:00", b"1796404440000"), Some(0));
	}

	#[test]
	fn a_moment_between_the_two_clocks_rounds_to_the_minute() {
		assert_eq!(
			zone_bias(b"2026-12-04T12:14:00.040", b"1796404440000"),
			Some(300)
		);
		assert_eq!(
			zone_bias(b"2026-12-04T12:13:59.960", b"1796404440000"),
			Some(300)
		);
	}

	#[test]
	fn the_calendar_is_right_across_a_leap_day_and_the_epoch() {
		assert_eq!(local_millis(b"1970-01-01T00:00:00.000"), Some(0));
		assert_eq!(
			local_millis(b"2024-02-29T00:00:00.000"),
			Some(1_709_164_800_000)
		);
		assert_eq!(local_millis(b"1969-12-31T23:59:59.000"), Some(-1000));
	}

	#[test]
	fn a_malformed_pair_is_refused() {
		for bad in [
			&b""[..],
			b"2026-12-04",
			b"2026-12-04 12:14:00.000",
			b"2026-13-04T12:14:00.000",
			b"2026-12-04T24:14:00.000",
			b"2026-12-04T12:14:00.0",
			b"20x6-12-04T12:14:00.000",
		] {
			assert_eq!(local_millis(bad), None, "{:?}", core::str::from_utf8(bad));
		}
		assert_eq!(utc_millis(b""), None);
		assert_eq!(utc_millis(b"12x"), None);
		assert_eq!(utc_millis(b"12345678901234567"), None);
		assert_eq!(
			zone_bias(b"2026-12-04T12:14:00.000", b"1796404440000x"),
			None
		);
	}

	#[test]
	fn an_offset_of_more_than_a_day_is_refused() {
		assert_eq!(
			zone_bias(b"2026-12-06T12:14:00.000", b"1796404440000"),
			None
		);
	}

	#[test]
	fn the_name_is_the_pages_or_visitor() {
		let toronto = zone_name(Some(b"America/Toronto"));
		assert_eq!(toronto[0], u16::from(b'A'));
		assert_eq!(toronto[15], 0);
		assert_eq!(zone_name(None)[0], u16::from(b'V'));
		assert_eq!(zone_name(Some(b"")), zone_name(None));
		assert_eq!(zone_name(Some("Z\u{e9}ro".as_bytes())), zone_name(None));
		let long = zone_name(Some(&[b'a'; 60]));
		assert_eq!(long[30], u16::from(b'a'));
		assert_eq!(long[31], 0);
	}
}

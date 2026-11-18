//! Local-time helpers.
//!
//! Timestamps are stored as seconds since the Unix epoch (UTC). Everything the
//! person sees — "Hoje", the daily note key, the sidebar clock — is rendered in
//! the machine's timezone, so a note written at 22:00 in UTC-3 belongs to that
//! day, not to the next one.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Seconds east of UTC at `at`, including daylight saving where the platform
/// reports it. Returns 0 when the platform cannot tell us.
// `libc::time_t` is deprecated upstream in favour of a future 64-bit alias; it is
// still the type `localtime_r` expects, so the deprecation is expected here.
#[allow(deprecated)]
#[cfg(unix)]
pub fn local_offset_secs(at: u64) -> i64 {
    let at = at.min(i64::MAX as u64) as libc::time_t;
    // SAFETY: `localtime_r` writes into a caller-owned `tm`; a null return is
    // checked before reading it.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&at, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

#[cfg(not(unix))]
pub fn local_offset_secs(_at: u64) -> i64 {
    0
}

/// Civil date for a day count relative to 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    (y, mo as u32, d as u32)
}

/// Splits a shifted timestamp into (year, month, day, hour, minute). Uses
/// Euclidean division so negative local times (west of UTC near the epoch)
/// still land on the correct day.
fn split(secs: u64, offset: i64) -> (i64, u32, u32, u32, u32) {
    let local = secs as i64 + offset;
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    (y, mo, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32)
}

/// `DD/MM/YYYY HH:MM` in the timezone given by `offset`.
pub fn timestamp_at(secs: u64, offset: i64) -> String {
    let (y, mo, d, h, m) = split(secs, offset);
    format!("{d:02}/{mo:02}/{y:04} {h:02}:{m:02}")
}

/// `YYYY-MM-DD` in the timezone given by `offset`.
pub fn date_key_at(secs: u64, offset: i64) -> String {
    let (y, mo, d, _, _) = split(secs, offset);
    format!("{y:04}-{mo:02}-{d:02}")
}

pub fn timestamp(secs: u64) -> String {
    timestamp_at(secs, local_offset_secs(secs))
}

/// The key used by daily notes and the "Hoje" section.
pub fn date_key_now() -> String {
    let now = now_secs();
    date_key_at(now, local_offset_secs(now))
}

#[cfg(test)]
mod tests {
    use super::{date_key_at, timestamp_at};

    // 2023-11-14T22:13:20Z
    const SAMPLE: u64 = 1_700_000_000;

    #[test]
    fn formats_in_utc_when_offset_is_zero() {
        assert_eq!(timestamp_at(SAMPLE, 0), "14/11/2023 22:13");
        assert_eq!(date_key_at(SAMPLE, 0), "2023-11-14");
    }

    #[test]
    fn applies_negative_offset_to_clock_and_day() {
        assert_eq!(timestamp_at(0, -3 * 3600), "31/12/1969 21:00");
        assert_eq!(date_key_at(0, -3 * 3600), "1969-12-31");
    }

    #[test]
    fn applies_positive_offset_across_midnight() {
        assert_eq!(date_key_at(SAMPLE, 2 * 3600), "2023-11-15");
        assert_eq!(timestamp_at(SAMPLE, 2 * 3600), "15/11/2023 00:13");
    }

    #[test]
    fn negative_local_time_still_uses_the_previous_day() {
        assert_eq!(timestamp_at(0, -14 * 3600), "31/12/1969 10:00");
        assert_eq!(date_key_at(0, -14 * 3600), "1969-12-31");
    }

    #[test]
    fn half_hour_offsets_are_supported() {
        // India is UTC+5:30.
        assert_eq!(timestamp_at(SAMPLE, 5 * 3600 + 1800), "15/11/2023 03:43");
    }
}

//! RFC 3339 timestamps as sources send them, without pulling in a date library.

/// Parses `2026-12-12T18:21:03Z`, `2026-12-12T18:21:03.123Z` or `…+02:00` into milliseconds since
/// the Unix epoch. Returns `None` for anything else.
#[must_use]
pub fn rfc3339_ms(text: &str) -> Option<f64> {
    let text = text.trim();
    let (date, rest) = text.split_once(['T', 't', ' '])?;
    let mut d = date.splitn(3, '-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || date.len() != 10 {
        return None;
    }

    let (clock, offset_minutes) = if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        (clock, 0)
    } else {
        let split = rest.rfind(['+', '-'])?;
        let (clock, offset) = rest.split_at(split);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (h, m) = offset[1..].split_once(':')?;
        let h: i64 = h.parse().ok()?;
        let m: i64 = m.parse().ok()?;
        (clock, sign * (h * 60 + m))
    };

    let (hms, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut t = hms.splitn(3, ':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let second: i64 = t.next()?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 || hms.len() != 8 {
        return None;
    }
    let millis: i64 = if fraction.is_empty() {
        0
    } else {
        if !fraction.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        format!("{fraction:0<3}")[..3].parse().ok()?
    };

    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    // Exact for any realistic date (well within f64's 53-bit integer range).
    #[allow(clippy::cast_precision_loss)]
    Some((seconds * 1_000 + millis) as f64)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(rfc3339_ms("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(rfc3339_ms("2000-03-01T00:00:00Z"), Some(951_868_800_000.0));
        assert_eq!(
            rfc3339_ms("2026-12-12T18:21:03.5Z"),
            Some(1_797_099_663_500.0)
        );
        assert_eq!(
            rfc3339_ms("2026-12-12T18:21:03.123456Z"),
            Some(1_797_099_663_123.0)
        );
        assert_eq!(
            rfc3339_ms("2026-12-12T20:21:03+02:00"),
            rfc3339_ms("2026-12-12T18:21:03Z")
        );
        assert_eq!(
            rfc3339_ms("2026-12-12T16:21:03-02:00"),
            rfc3339_ms("2026-12-12T18:21:03Z")
        );
    }

    #[test]
    fn rejects_junk() {
        for bad in [
            "",
            "yesterday",
            "2026-13-01T00:00:00Z",
            "2026-12-12",
            "2026-12-12T25:00:00Z",
            "2026-12-12T18:21:03.x1Z",
            "2026-12-12T18:21Z",
        ] {
            assert_eq!(rfc3339_ms(bad), None, "{bad}");
        }
    }
}

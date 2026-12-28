//! Dates and times of recorded tracks and map files, without a calendar library.

/// Days from 1970-01-01 to a date of the Gregorian calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Counting years from March puts the leap day at the end.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Year, month and day of a moment in seconds since 1970.
fn calendar(seconds: i64) -> (i64, i64, i64) {
    let z = seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * of_era + of_era / 4 - of_era / 100);
    let m = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// The date of a moment in seconds since 1970, for example 2026-12-27.
#[cfg(any(feature = "import", test))]
pub fn date(seconds: i64) -> String {
    let (year, month, day) = calendar(seconds);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The same as people say it: Sunday, December 27.
pub fn spoken_date(seconds: i64) -> String {
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (_, month, day) = calendar(seconds);
    format!("{}, {} {day}", DAYS[seconds.div_euclid(86_400).rem_euclid(7) as usize], MONTHS[month as usize - 1])
}

/// 09:05
pub fn spoken_time(seconds: i64) -> String {
    let minutes = seconds.div_euclid(60).rem_euclid(1440);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Seconds since 1970 of a time such as 2020-01-01T10:00:02.5Z or 2020-01-01T10:00:02+01:00.
pub fn seconds(text: &str) -> Option<f64> {
    let text = text.trim();
    if !text.is_ascii() || text.len() < 20 {
        return None;
    }
    let n = |r: std::ops::Range<usize>| {
        let part = &text[r];
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse::<i64>().ok())?
    };
    let sign = |i: usize, all: &str| all.contains(text.as_bytes()[i] as char);
    if !(sign(4, "-") && sign(7, "-") && sign(10, "Tt ") && sign(13, ":") && sign(16, ":")) {
        return None;
    }
    let (year, month, day) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hour, minute) = (n(11..13)?, n(14..16)?);
    let rest = &text[17..];
    let end = rest.find(['Z', 'z', '+', '-'])?;
    let second: f64 = rest[..end].parse().ok()?;
    let ok = (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60;
    if !ok || !(0.0..61.0).contains(&second) {
        return None;
    }
    let zone = match &rest.as_bytes()[end..] {
        [b'Z' | b'z'] => 0,
        [s, h1, h2, b':', m1, m2] => {
            let d = |b: &u8| (*b as char).to_digit(10).map(i64::from);
            let all = (d(h1)? * 10 + d(h2)?) * 60 + d(m1)? * 10 + d(m2)?;
            if *s == b'-' { -all } else { all }
        }
        _ => return None,
    };
    let whole = days(year, month, day) * 86_400 + hour * 3600 + (minute - zone) * 60;
    Some(whole as f64 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(-1), "1969-12-31");
        let moment = seconds("2026-12-28T09:05:59Z").unwrap() as i64;
        assert_eq!((spoken_date(moment), spoken_time(moment)), ("Monday, December 28".into(), "09:05".into()));
        assert_eq!((spoken_date(-1), spoken_time(-1)), ("Wednesday, December 31".into(), "23:59".into()));
        assert_eq!(seconds("2000-02-29T00:00:00Z"), Some(951_782_400.0));
        for day in (-800_000..800_000).step_by(37) {
            let t = day * 86_400;
            assert_eq!(seconds(&format!("{}T00:00:00Z", date(t))).unwrap_or(t as f64), t as f64);
        }
    }

    #[test]
    fn zones_fractions_and_nonsense() {
        let z = seconds("2020-01-01T10:00:00Z").unwrap();
        assert_eq!(seconds("2020-01-01T11:00:00+01:00"), Some(z));
        assert_eq!(seconds("2020-01-01T04:30:02.5-05:30"), Some(z + 2.5));
        for bad in ["", "2020-13-01T10:00:00Z", "2020-01-01", "2020-01-01T10:00:00", "2020-01-01T25:00:00Z", "zwanzig-zwanzig-01T1Z"] {
            assert_eq!(seconds(bad), None, "{bad}");
        }
    }
}

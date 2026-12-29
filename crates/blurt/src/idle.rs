//! The line shown while the bar is not in use.

#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub year: i32, pub month: u32, pub day: u32, pub hour: u32, pub minute: u32, pub second: u32,
    /// How many minutes this is ahead of UTC.
    pub ahead: i32,
}

impl Now {
    /// The local time, with how far it is ahead of `utc`, which was read just before or after it.
    pub fn local(self, utc: Now) -> Now {
        let seconds = |n: &Now| days(n.year, n.month, n.day) * 86400 + (n.hour * 3600 + n.minute * 60 + n.second) as i64;
        Now { ahead: ((seconds(&self) - seconds(&utc) + 30).div_euclid(60)) as i32, ..self }
    }
    /// The same moment where clocks are `ahead` minutes ahead of UTC.
    fn there(&self, ahead: i32) -> Now {
        let minutes = days(self.year, self.month, self.day) * 1440 + (self.hour * 60 + self.minute) as i64 + (ahead - self.ahead) as i64;
        let (year, month, day) = date(minutes.div_euclid(1440));
        let left = minutes.rem_euclid(1440) as u32;
        Now { year, month, day, hour: left / 60, minute: left % 60, second: self.second, ahead }
    }
}

/// Days since 1970-01-01 (proleptic Gregorian).
fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m as i64 + 9) % 12) + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
/// The other way round: year, month and day.
fn date(day: i64) -> (i32, u32, u32) {
    let z = day + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m, (doy - (153 * mp + 2) / 5 + 1) as u32)
}
/// Monday = 0.
fn weekday(day: i64) -> i64 { (day + 3).rem_euclid(7) }
fn leap(y: i32) -> bool { y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) }
fn valid(y: i32, m: u32, d: u32) -> bool {
    let len = match m { 2 => 28 + leap(y) as u32, 4 | 6 | 9 | 11 => 30, 1..=12 => 31, _ => 0 };
    (1..=9999).contains(&y) && d >= 1 && d <= len
}
fn iso_week(n: &Now) -> i64 {
    let today = days(n.year, n.month, n.day);
    let thursday = today - weekday(today) + 3;
    let year = (n.year - 1..=n.year + 1).rev().find(|y| days(*y, 1, 1) <= thursday).unwrap_or(n.year);
    (thursday - days(year, 1, 1)) / 7 + 1
}
/// `MM/DD` means the next time that date comes round; `YYYY/MM/DD` may be in the past (negative).
fn days_until(n: &Now, arg: &str) -> Option<i64> {
    let p: Vec<u32> = arg.split(['/', '-']).map(|s| s.trim().parse().ok()).collect::<Option<_>>()?;
    let today = days(n.year, n.month, n.day);
    match p[..] {
        [y, m, d] if valid(y as i32, m, d) => Some(days(y as i32, m, d) - today),
        // Eight years always contains a 29 February.
        [m, d] => (n.year..=n.year + 8).filter(|y| valid(*y, m, d)).map(|y| days(y, m, d) - today).find(|v| *v >= 0),
        _ => None,
    }
}

/// `+5:30` or `-8` in minutes. The sign is needed, so that it is not taken for a time.
fn offset(s: &str) -> Option<i32> {
    let (sign, s) = match s.strip_prefix('+') { Some(s) => (1, s), None => (-1, s.strip_prefix('-')?) };
    let (h, m) = s.split_once(':').unwrap_or((s, "0"));
    let number = |s: &str| if s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<i32>().ok() } else { None };
    let (h, m) = (number(h)?, number(m)?);
    (h * 60 + m <= 14 * 60 && m < 60).then_some(sign * (h * 60 + m))
}

/// Fill in `{name}` fields. `other` supplies machine facts such as `cpu`; unknown names stay as written.
pub fn render(template: &str, n: &Now, other: impl Fn(&str) -> Option<String>) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut out = String::new();
    let mut rest = template;
    while let Some(a) = rest.find('{') {
        out += &rest[..a];
        rest = &rest[a..];
        let Some(b) = rest.find('}') else { break };
        let mut key = &rest[1..b];
        let mut n = *n;
        // `{time:+5:30}` is the time in a zone that far ahead of UTC.
        if let Some((name @ ("time" | "time12" | "date" | "isodate"), Some(ahead))) = key.split_once(':').map(|(k, o)| (k, offset(o))) {
            (key, n) = (name, n.there(ahead));
        }
        let today = days(n.year, n.month, n.day);
        let value = match key {
            "time" => Some(format!("{:02}:{:02}", n.hour, n.minute)),
            "time12" => Some(format!("{}:{:02} {}", (n.hour + 11) % 12 + 1, n.minute, if n.hour < 12 { "am" } else { "pm" })),
            "seconds" => Some(format!("{:02}", n.second)),
            "date" => Some(format!("{} {} {}", DAYS[weekday(today) as usize], n.day, MONTHS[(n.month.clamp(1, 12) - 1) as usize])),
            "isodate" => Some(format!("{:04}-{:02}-{:02}", n.year, n.month, n.day)),
            "week" => Some(iso_week(&n).to_string()),
            "dayofyear" => Some((today - days(n.year, 1, 1) + 1).to_string()),
            _ => match key.strip_prefix("days:") { Some(d) => days_until(&n, d).map(|d| d.to_string()), None => other(key) },
        };
        match value { Some(v) => out += &v, None => out += &rest[..=b] }
        rest = &rest[b + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(year: i32, month: u32, day: u32) -> Now { Now { year, month, day, hour: 0, minute: 5, second: 9, ahead: 60 } }
    fn r(t: &str, n: Now) -> String { render(t, &n, |k| (k == "cpu").then(|| "7%".into())) }
    #[test]
    fn fields() {
        assert_eq!(r("{time} {time12} {date} {cpu} {nope} {", at(2026, 12, 29)), "00:05 12:05 am Tue 29 Dec 7% {nope} {");
        assert_eq!(r("{isodate}/{dayofyear}", at(2024, 12, 31)), "2024-12-31/366");
    }
    #[test]
    fn other_zones() {
        let n = at(2026, 12, 29);
        assert_eq!(r("{time:+5:30} {time:+0} {time12:-8} {date:-8} {isodate:+1} {time}", n), "04:35 23:05 3:05 pm Mon 28 Dec 2026-12-29 00:05");
        let eve = Now { hour: 23, minute: 50, ..at(2026, 12, 31) };
        assert_eq!(r("{isodate:+14} {time:+14}", eve), "2027-01-01 12:50");
        for bad in ["{time:5}", "{time:+15}", "{time:+1:60}", "{time:+}", "{time:++1}", "{time:}", "{week:+1}"] { assert_eq!(r(bad, n), bad) }
    }
    #[test]
    fn the_zone_here() {
        let utc = Now { hour: 23, minute: 59, second: 59, ..at(2026, 12, 28) };
        // The clock went on a second between the two.
        assert_eq!(Now { hour: 5, minute: 30, second: 0, ..at(2026, 12, 29) }.local(utc).ahead, 330);
        assert_eq!(Now { hour: 15, minute: 59, second: 59, ..at(2026, 12, 28) }.local(utc).ahead, -480);
    }
    #[test]
    fn days_and_dates_agree() {
        for day in -200_000..200_000 { let (y, m, d) = date(day); assert!(valid(y, m, d) && days(y, m, d) == day, "{day}") }
    }
    #[test]
    fn iso_weeks() {
        for (y, m, d, w) in [(2026, 12, 29, "53"), (2027, 1, 1, "53"), (2027, 1, 4, "1"), (2024, 12, 30, "1"), (2021, 1, 3, "53")] {
            assert_eq!(r("{week}", at(y, m, d)), w, "{y}-{m}-{d}");
        }
    }
    #[test]
    fn countdown() {
        let n = at(2026, 12, 29);
        assert_eq!(r("{days:12/29} {days:1/1} {days:2026/12/25} {days:2/29} {days:2/30}", n), "0 3 -4 427 {days:2/30}");
    }
}

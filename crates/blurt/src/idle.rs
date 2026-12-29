//! The line shown while the bar is not in use.

#[derive(Clone, Copy, Debug, Default)]
pub struct Now { pub year: i32, pub month: u32, pub day: u32, pub hour: u32, pub minute: u32, pub second: u32 }

/// Days since 1970-01-01 (proleptic Gregorian).
fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m as i64 + 9) % 12) + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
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
        let key = &rest[1..b];
        let today = days(n.year, n.month, n.day);
        let value = match key {
            "time" => Some(format!("{:02}:{:02}", n.hour, n.minute)),
            "time12" => Some(format!("{}:{:02} {}", (n.hour + 11) % 12 + 1, n.minute, if n.hour < 12 { "am" } else { "pm" })),
            "seconds" => Some(format!("{:02}", n.second)),
            "date" => Some(format!("{} {} {}", DAYS[weekday(today) as usize], n.day, MONTHS[(n.month.clamp(1, 12) - 1) as usize])),
            "isodate" => Some(format!("{:04}-{:02}-{:02}", n.year, n.month, n.day)),
            "week" => Some(iso_week(n).to_string()),
            "dayofyear" => Some((today - days(n.year, 1, 1) + 1).to_string()),
            _ => match key.strip_prefix("days:") { Some(d) => days_until(n, d).map(|d| d.to_string()), None => other(key) },
        };
        match value { Some(v) => out += &v, None => out += &rest[..=b] }
        rest = &rest[b + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(year: i32, month: u32, day: u32) -> Now { Now { year, month, day, hour: 0, minute: 5, second: 9 } }
    fn r(t: &str, n: Now) -> String { render(t, &n, |k| (k == "cpu").then(|| "7%".into())) }
    #[test]
    fn fields() {
        assert_eq!(r("{time} {time12} {date} {cpu} {nope} {", at(2026, 12, 29)), "00:05 12:05 am Tue 29 Dec 7% {nope} {");
        assert_eq!(r("{isodate}/{dayofyear}", at(2024, 12, 31)), "2024-12-31/366");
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

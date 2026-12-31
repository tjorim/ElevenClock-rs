//! The line shown while the bar is not in use.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// How many minutes this is ahead of UTC.
    pub ahead: i32,
}

impl Now {
    /// The local time, with how far it is ahead of `utc`, which was read just before or after it.
    pub fn local(self, utc: Now) -> Now {
        let seconds = |n: &Now| {
            days(n.year, n.month, n.day) * 86400 + (n.hour * 3600 + n.minute * 60 + n.second) as i64
        };
        Now {
            ahead: ((seconds(&self) - seconds(&utc) + 30).div_euclid(60)) as i32,
            ..self
        }
    }
    /// The same moment where clocks are `ahead` minutes ahead of UTC.
    fn there(&self, ahead: i32) -> Now {
        let minutes = days(self.year, self.month, self.day) * 1440
            + (self.hour * 60 + self.minute) as i64
            + (ahead - self.ahead) as i64;
        let (year, month, day) = date(minutes.div_euclid(1440));
        let left = minutes.rem_euclid(1440) as u32;
        Now {
            year,
            month,
            day,
            hour: left / 60,
            minute: left % 60,
            second: self.second,
            ahead,
        }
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
    (
        (yoe + era * 400 + (m <= 2) as i64) as i32,
        m,
        (doy - (153 * mp + 2) / 5 + 1) as u32,
    )
}
/// Monday = 0.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}
fn leap(y: i32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}
fn valid(y: i32, m: u32, d: u32) -> bool {
    let len = match m {
        2 => 28 + leap(y) as u32,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=9999).contains(&y) && d >= 1 && d <= len
}
fn iso_week(n: &Now) -> i64 {
    let today = days(n.year, n.month, n.day);
    let thursday = today - weekday(today) + 3;
    let year = (n.year - 1..=n.year + 1)
        .rev()
        .find(|y| days(*y, 1, 1) <= thursday)
        .unwrap_or(n.year);
    (thursday - days(year, 1, 1)) / 7 + 1
}
/// `MM/DD` means the next time that date comes round; `YYYY/MM/DD` may be in the past (negative).
fn days_until(n: &Now, arg: &str) -> Option<i64> {
    let p: Vec<u32> = arg
        .split(['/', '-'])
        .map(|s| s.trim().parse().ok())
        .collect::<Option<_>>()?;
    let today = days(n.year, n.month, n.day);
    match p[..] {
        [y, m, d] if valid(y as i32, m, d) => Some(days(y as i32, m, d) - today),
        // Eight years always contains a 29 February.
        [m, d] => (n.year..=n.year + 8)
            .filter(|y| valid(*y, m, d))
            .map(|y| days(y, m, d) - today)
            .find(|v| *v >= 0),
        _ => None,
    }
}

/// `+5:30` or `-8` in minutes. The sign is needed, so that it is not taken for a time.
fn offset(s: &str) -> Option<i32> {
    let (sign, s) = match s.strip_prefix('+') {
        Some(s) => (1, s),
        None => (-1, s.strip_prefix('-')?),
    };
    let (h, m) = s.split_once(':').unwrap_or((s, "0"));
    let number = |s: &str| {
        if s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<i32>().ok()
        } else {
            None
        }
    };
    let (h, m) = (number(h)?, number(m)?);
    (h * 60 + m <= 14 * 60 && m < 60).then_some(sign * (h * 60 + m))
}

/// Stands for a text without keeping it: the length and a hash. The default is no text.
pub type Mark = (usize, u64);
/// The mark of a text up to its closing zero, if it has one.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn mark(s: &[u16]) -> Mark {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let s = &s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())];
    if s.is_empty() {
        return Mark::default();
    }
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    (s.len(), h.finish())
}
/// Whether to flash for a new clipboard text. A busy clipboard counts as no text, and one we did not look at as another text.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn changed(before: Option<Mark>, now: Option<Mark>) -> bool {
    before != Some(now.unwrap_or_default())
}

/// The IPv4 address this computer would use to reach the internet. Connecting a UDP socket does not send a packet.
pub fn local_ip() -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_nonblocking(true).ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip.to_string()),
        _ => None,
    }
}

/// `disk` is the system drive; `disk:D` or `disk:D:` names a letter. Other names are not disk fields.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn disk_letter(name: &str) -> Option<Option<char>> {
    if name == "disk" {
        return Some(None);
    }
    let rest = name.strip_prefix("disk:")?;
    let rest = rest.strip_suffix(':').unwrap_or(rest);
    let mut chars = rest.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    (chars.next().is_none() && letter.is_ascii_alphabetic()).then_some(Some(letter))
}

/// Free space as a short size such as `42 GB`, using binary units and whole numbers.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn format_disk(bytes: u64) -> String {
    const UNITS: [(u64, &str); 4] = [
        (1u64 << 40, "TB"),
        (1u64 << 30, "GB"),
        (1u64 << 20, "MB"),
        (1u64 << 10, "KB"),
    ];
    for (size, name) in UNITS {
        if bytes >= size {
            return format!("{} {name}", (bytes + size / 2) / size);
        }
    }
    format!("{bytes} B")
}

/// What a drive last said about its free space. A drive on a network that is gone may take minutes to answer, or never
/// does, so asking happens elsewhere, and only once at a time.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Disk {
    free: Option<String>,
    asked: Option<Instant>,
    waiting: bool,
}
#[cfg_attr(not(windows), allow(dead_code))]
impl Disk {
    pub const NEW: Disk = Disk {
        free: None,
        asked: None,
        waiting: false,
    };
    /// What to show now, and whether to ask the drive again. If so, `answer` has to follow.
    pub fn look(&mut self, now: Instant) -> (String, bool) {
        let since = self.asked.map(|t| now.saturating_duration_since(t));
        // Each question costs a thread, which is too much for every second.
        let ask = !self.waiting && since.is_none_or(|s| s >= Duration::from_secs(10));
        if ask {
            (self.asked, self.waiting) = (Some(now), true)
        }
        // An old number is fine for a slow drive, but not for one that is gone.
        let lost = !ask && self.waiting && since.is_some_and(|s| s >= Duration::from_secs(30));
        (
            self.free
                .clone()
                .filter(|_| !lost)
                .unwrap_or_else(|| "-".into()),
            ask,
        )
    }
    /// The drive answered, with None if it cannot be read. True if that is something new.
    pub fn answer(&mut self, free: Option<String>) -> bool {
        self.waiting = false;
        let new = self.free != free;
        self.free = free;
        new
    }
}

/// Fill in `{name}` fields. `other` supplies machine facts such as `cpu`; unknown names stay as written.
pub fn render(template: &str, n: &Now, other: impl Fn(&str) -> Option<String>) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut out = String::new();
    let mut rest = template;
    while let Some(a) = rest.find('{') {
        out += &rest[..a];
        rest = &rest[a..];
        let Some(b) = rest.find('}') else { break };
        let mut key = &rest[1..b];
        let mut n = *n;
        // `{time:+5:30}` is the time in a zone that far ahead of UTC.
        if let Some((name @ ("time" | "time12" | "date" | "isodate"), Some(ahead))) =
            key.split_once(':').map(|(k, o)| (k, offset(o)))
        {
            (key, n) = (name, n.there(ahead));
        }
        let today = days(n.year, n.month, n.day);
        let value = match key {
            "time" => Some(format!("{:02}:{:02}", n.hour, n.minute)),
            "time12" => Some(format!(
                "{}:{:02} {}",
                (n.hour + 11) % 12 + 1,
                n.minute,
                if n.hour < 12 { "am" } else { "pm" }
            )),
            "seconds" => Some(format!("{:02}", n.second)),
            "date" => Some(format!(
                "{} {} {}",
                DAYS[weekday(today) as usize],
                n.day,
                MONTHS[(n.month.clamp(1, 12) - 1) as usize]
            )),
            "isodate" => Some(format!("{:04}-{:02}-{:02}", n.year, n.month, n.day)),
            "week" => Some(iso_week(&n).to_string()),
            "dayofyear" => Some((today - days(n.year, 1, 1) + 1).to_string()),
            _ => match key.strip_prefix("days:") {
                Some(d) => days_until(&n, d).map(|d| d.to_string()),
                None => other(key),
            },
        };
        match value {
            Some(v) => out += &v,
            None => out += &rest[..=b],
        }
        rest = &rest[b + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(year: i32, month: u32, day: u32) -> Now {
        Now {
            year,
            month,
            day,
            hour: 0,
            minute: 5,
            second: 9,
            ahead: 60,
        }
    }
    fn r(t: &str, n: Now) -> String {
        render(t, &n, |k| (k == "cpu").then(|| "7%".into()))
    }
    #[test]
    fn fields() {
        assert_eq!(
            r("{time} {time12} {date} {cpu} {nope} {", at(2026, 12, 29)),
            "00:05 12:05 am Tue 29 Dec 7% {nope} {"
        );
        assert_eq!(
            r("{isodate}/{dayofyear}", at(2024, 12, 31)),
            "2024-12-31/366"
        );
    }
    #[test]
    fn other_zones() {
        let n = at(2026, 12, 29);
        assert_eq!(
            r(
                "{time:+5:30} {time:+0} {time12:-8} {date:-8} {isodate:+1} {time}",
                n
            ),
            "04:35 23:05 3:05 pm Mon 28 Dec 2026-12-29 00:05"
        );
        let eve = Now {
            hour: 23,
            minute: 50,
            ..at(2026, 12, 31)
        };
        assert_eq!(r("{isodate:+14} {time:+14}", eve), "2027-01-01 12:50");
        for bad in [
            "{time:5}",
            "{time:+15}",
            "{time:+1:60}",
            "{time:+}",
            "{time:++1}",
            "{time:}",
            "{week:+1}",
        ] {
            assert_eq!(r(bad, n), bad)
        }
    }
    #[test]
    fn the_zone_here() {
        let utc = Now {
            hour: 23,
            minute: 59,
            second: 59,
            ..at(2026, 12, 28)
        };
        // The clock went on a second between the two.
        assert_eq!(
            Now {
                hour: 5,
                minute: 30,
                second: 0,
                ..at(2026, 12, 29)
            }
            .local(utc)
            .ahead,
            330
        );
        assert_eq!(
            Now {
                hour: 15,
                minute: 59,
                second: 59,
                ..at(2026, 12, 28)
            }
            .local(utc)
            .ahead,
            -480
        );
    }
    #[test]
    fn days_and_dates_agree() {
        for day in -200_000..200_000 {
            let (y, m, d) = date(day);
            assert!(valid(y, m, d) && days(y, m, d) == day, "{day}")
        }
    }
    #[test]
    fn clipboard_marks() {
        let text: Vec<u16> = "The same text, längere und \u{1F600}"
            .encode_utf16()
            .collect();
        for n in 0..=text.len() {
            let t = &text[..n];
            assert_eq!(mark(t).0, n);
            assert_eq!(mark(t), mark(&[t, &[0]].concat()), "closed or not");
            assert_eq!(
                mark(t),
                mark(&[t, &[0, 7, 0, 9]].concat()),
                "what follows the end"
            );
            for i in 0..n {
                let mut u = t.to_vec();
                u[i] ^= 1;
                assert_ne!(mark(t), mark(&u), "{n} {i}")
            }
        }
        assert_eq!(mark(&[0, 65]), Mark::default());
    }
    #[test]
    fn clipboard_flashes() {
        let [none, a, b] = [&[][..], &[65], &[66]].map(|t| Some(mark(t)));
        assert!(changed(a, b) && changed(none, a) && changed(a, none));
        assert!(!changed(a, a) && !changed(none, none));
        // Busy now, and not looked at before.
        assert!(changed(a, None) && !changed(none, None));
        assert!(changed(None, a) && changed(None, none) && changed(None, None));
    }
    #[test]
    fn iso_weeks() {
        for (y, m, d, w) in [
            (2026, 12, 29, "53"),
            (2027, 1, 1, "53"),
            (2027, 1, 4, "1"),
            (2024, 12, 30, "1"),
            (2021, 1, 3, "53"),
        ] {
            assert_eq!(r("{week}", at(y, m, d)), w, "{y}-{m}-{d}");
        }
    }
    #[test]
    fn countdown() {
        let n = at(2026, 12, 29);
        assert_eq!(
            r(
                "{days:12/29} {days:1/1} {days:2026/12/25} {days:2/29} {days:2/30}",
                n
            ),
            "0 3 -4 427 {days:2/30}"
        );
    }
    #[test]
    fn ip_and_disk() {
        let n = at(2026, 12, 29);
        let other = |k: &str| match k {
            "ip" => Some("192.168.1.4".into()),
            "disk" => Some(format_disk(42u64 << 30)),
            "disk:D" => Some(format_disk(10u64 << 30)),
            _ => None,
        };
        assert_eq!(
            render("{ip} {disk} {disk:D} {disk:} {nope}", &n, other),
            "192.168.1.4 42 GB 10 GB {disk:} {nope}"
        );
        assert_eq!(
            (
                disk_letter("disk"),
                disk_letter("disk:D"),
                disk_letter("disk:d:")
            ),
            (Some(None), Some(Some('D')), Some(Some('D')))
        );
        for bad in ["disk:", "disk:DD", "disk:1", "cpu", "ip"] {
            assert_eq!(disk_letter(bad), None, "{bad}")
        }
        assert_eq!(
            (
                format_disk(0),
                format_disk(1536),
                format_disk(1 << 20),
                format_disk((1u64 << 40) + (1u64 << 39))
            ),
            ("0 B".into(), "2 KB".into(), "1 MB".into(), "2 TB".into())
        );
        if let Some(ip) = local_ip() {
            assert!(ip.parse::<std::net::Ipv4Addr>().is_ok(), "{ip}")
        }
    }
    #[test]
    fn slow_disks() {
        let (mut d, start) = (Disk::NEW, Instant::now());
        let look = |d: &mut Disk, ms| d.look(start + Duration::from_millis(ms));
        let is = |s: &str, ask| (s.to_string(), ask);
        assert_eq!(
            (look(&mut d, 0), look(&mut d, 5)),
            (is("-", true), is("-", false))
        );
        assert!(d.answer(Some("42 GB".into())));
        // Painting more often does not ask more often.
        assert_eq!(
            (look(&mut d, 10), look(&mut d, 9_999), look(&mut d, 10_000)),
            (is("42 GB", false), is("42 GB", false), is("42 GB", true))
        );
        assert!(!d.answer(Some("42 GB".into())));
        // It hangs: the number stays for a while, and nobody asks a second time however long it takes.
        assert_eq!(
            (look(&mut d, 20_000), look(&mut d, 49_900)),
            (is("42 GB", true), is("42 GB", false))
        );
        assert_eq!(
            (look(&mut d, 50_000), look(&mut d, 9_000_000)),
            (is("-", false), is("-", false))
        );
        assert!(d.answer(Some("41 GB".into())));
        assert_eq!(look(&mut d, 9_000_001), is("41 GB", true));
        assert!(d.answer(Some("40 GB".into())));
        // Nobody looked for an hour: the old number stays until the answer, which mostly comes at once.
        assert_eq!(
            (look(&mut d, 12_600_000), look(&mut d, 12_600_001)),
            (is("40 GB", true), is("40 GB", false))
        );
        // Taken out, and put back.
        assert!(d.answer(None) && !d.answer(None));
        assert_eq!(look(&mut d, 12_610_000), is("-", true));
        assert!(d.answer(Some("41 GB".into())));
        assert_eq!(look(&mut d, 12_610_001), is("41 GB", false));
    }
}

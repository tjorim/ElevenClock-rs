//! What happens to the text of the notes when it changes in two places. Lines end in `\r\n` here.

/// How many lines are the same at the start, and at the end of what is left.
fn same_ends(a: &[&str], b: &[&str]) -> (usize, usize) {
    let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    (start, a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(a, b)| a == b).count())
}

/// Both had `base`, and then each changed it. Changes to different lines are both made. Where they changed the same
/// lines, both versions stay, so that nothing is ever lost.
pub fn merge(base: &str, ours: &str, theirs: &str) -> String {
    if ours == theirs || theirs == base { return ours.into() }
    if ours == base { return theirs.into() }
    let [b, o, t] = [base, ours, theirs].map(|s| s.split("\r\n").collect::<Vec<_>>());
    let (o_start, o_same) = same_ends(&b, &o);
    let (t_start, t_same) = same_ends(&b, &t);
    let (o_end, t_end) = (b.len() - o_same, b.len() - t_same);
    // Where a changed part of `base` is in a new version.
    let o_new = &o[o_start..o.len() - o_same];
    let t_new = &t[t_start..t.len() - t_same];
    if t_end <= o_start { return [&b[..t_start], t_new, &b[t_end..o_start], o_new, &b[o_end..]].concat().join("\r\n") }
    if o_end <= t_start { return [&b[..o_start], o_new, &b[o_end..t_start], t_new, &b[t_end..]].concat().join("\r\n") }

    let (start, end) = (o_start.min(t_start), o_end.max(t_end));
    let ours = &o[start..o.len() - (b.len() - end)];
    let theirs = &t[start..t.len() - (b.len() - end)];
    let empty = |lines: &[&str]| lines.iter().all(|l| l.trim().is_empty());
    let middle = if ours == theirs || empty(theirs) { ours.to_vec() }
        else if empty(ours) { theirs.to_vec() }
        // Two texts typed on the same empty line.
        else if empty(&b[start..end]) { [theirs, ours].concat() }
        else { [ours, &["--- Changed elsewhere at the same time: ---"], theirs, &["---"]].concat() };
    [&b[..start], &middle, &b[end..]].concat().join("\r\n")
}

/// The one part of a text that has to be replaced to get another, in UTF-16 units.
#[derive(Debug, PartialEq, Eq)]
pub struct Patch { pub start: usize, pub end: usize, pub text: Vec<u16> }

pub fn patch(old: &str, new: &str) -> Patch {
    let [old, new] = [old, new].map(|s| s.encode_utf16().collect::<Vec<_>>());
    // Not between the halves of a character or of the end of a line.
    let halves = |s: &[u16], at: usize| at > 0 && at < s.len() && (s[at - 1] == 13 && s[at] == 10 || (0xDC00..0xE000).contains(&s[at]));
    let mut start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    while halves(&old, start) || halves(&new, start) { start -= 1 }
    let mut same = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    while halves(&old, old.len() - same) || halves(&new, new.len() - same) { same -= 1 }
    Patch { start, end: old.len() - same, text: new[start..new.len() - same].to_vec() }
}
impl Patch {
    /// Where a place in the old text is in the new one.
    pub fn moved(&self, at: usize) -> usize {
        if at <= self.start { at } else if at >= self.end { at - self.end + self.start + self.text.len() } else { self.start + self.text.len() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(base: &str, ours: &str, theirs: &str) -> String {
        let [b, o, t] = [base, ours, theirs].map(|s| s.replace('\n', "\r\n"));
        merge(&b, &o, &t).replace("\r\n", "\n")
    }

    #[test]
    fn one_side_changed() {
        assert_eq!((m("a\nb", "a\nb", "a\nc"), m("a\nb", "a\nc", "a\nb"), m("a", "b", "b")), ("a\nc".into(), "a\nc".into(), "b".into()));
        assert_eq!(m("a", "a", ""), "");
    }
    #[test]
    fn different_lines() {
        assert_eq!(m("a\nb\nc\nd", "A\nb\nc\nd", "a\nb\nc\nD\ne"), "A\nb\nc\nD\ne");
        assert_eq!(m("a\nb\nc\nd", "a\nb\nd", "0\na\nb\nc\nd"), "0\na\nb\nd");
        assert_eq!(m("a\nb", "a\nB", "a\nnew\nb"), "a\nnew\nB");
    }
    #[test]
    fn both_added_at_the_end() {
        assert_eq!(m("a", "a\nours", "a\ntheirs"), "a\ntheirs\nours");
        assert_eq!(m("a\n", "a\nours", "a\ntheirs"), "a\ntheirs\nours");
        assert_eq!(m("a\n", "a\nours\n", "a\ntheirs\n"), "a\ntheirs\nours\n");
        assert_eq!(m("", "ours", "theirs"), "theirs\nours");
    }
    #[test]
    fn the_same_line() {
        assert_eq!(m("a\nb\nc", "a\nb1\nc", "a\nb2\nc"), "a\nb1\n--- Changed elsewhere at the same time: ---\nb2\n---\nc");
        // What one of them removed and the other changed stays.
        assert_eq!(m("a\nb\nc", "a\nb1\nc", ""), "a\nb1\nc");
        assert_eq!(m("a\nb\nc", "", "a\nb\nc2"), "a\nb\nc2");
    }
    #[test]
    fn nothing_typed_is_ever_lost() {
        let some = ["", "a", "b", "a\nb", "a\n", "\na", "a\nb\nc", "x\nb\nc", "a\nx\nc", "a\nb\nx", "c\nb\na", "a\ny\nb\nz\nc", "\n\n"];
        for base in some { for ours in some { for theirs in some {
            let both = m(base, ours, theirs);
            for side in [ours, theirs] {
                for line in side.split('\n').filter(|l| !l.is_empty() && !base.split('\n').any(|b| b == *l)) {
                    assert!(both.split('\n').any(|b| b == line), "{base:?} {ours:?} {theirs:?} {both:?}");
                }
            }
        } } }
    }
    #[test]
    fn a_patch_gives_the_new_text() {
        let some = ["", "a", "a\r\n", "a\r\nb", "\r\n\r\n", "a\r\n\r\nb", "é😀x", "é😁x", "é😀😀x", "ab\r\nab", "\n", "\r"];
        for old in some { for new in some {
            let p = patch(old, new);
            let mut units: Vec<u16> = old.encode_utf16().collect();
            let len = units.len();
            units.splice(p.start..p.end, p.text.iter().copied());
            assert_eq!(String::from_utf16(&units).unwrap(), new);
            assert!(String::from_utf16(&p.text).is_ok(), "{old:?} {new:?}");
            // The end stays the end, unless the text was added right there.
            assert_eq!(p.moved(len), if p.start == len { len } else { units.len() });
        } }
        let p = patch("one\r\ntwo\r\nthree", "one\r\n2 and more\r\nthree");
        assert_eq!((p.moved(2), p.moved(10), p.moved(12)), (2, 17, 19));
    }
}

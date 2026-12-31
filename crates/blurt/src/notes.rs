//! What happens to the text of the notes when it changes in two places. Lines end in `\r\n` here.
use crate::store::Store;
use std::{sync::Arc, time::SystemTime};

/// How many lines are the same at the start, and at the end of what is left.
fn same_ends(a: &[&str], b: &[&str]) -> (usize, usize) {
    let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    (
        start,
        a[start..]
            .iter()
            .rev()
            .zip(b[start..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count(),
    )
}

/// Both had `base`, and then each changed it. Changes to different lines are both made. Where they changed the same
/// lines, both versions stay, so that nothing is ever lost.
pub fn merge(base: &str, ours: &str, theirs: &str) -> String {
    if ours == theirs || theirs == base {
        return ours.into();
    }
    if ours == base {
        return theirs.into();
    }
    let [b, o, t] = [base, ours, theirs].map(|s| s.split("\r\n").collect::<Vec<_>>());
    let (o_start, o_same) = same_ends(&b, &o);
    let (t_start, t_same) = same_ends(&b, &t);
    let (o_end, t_end) = (b.len() - o_same, b.len() - t_same);
    // Where a changed part of `base` is in a new version.
    let o_new = &o[o_start..o.len() - o_same];
    let t_new = &t[t_start..t.len() - t_same];
    if t_end <= o_start {
        return [&b[..t_start], t_new, &b[t_end..o_start], o_new, &b[o_end..]]
            .concat()
            .join("\r\n");
    }
    if o_end <= t_start {
        return [&b[..o_start], o_new, &b[o_end..t_start], t_new, &b[t_end..]]
            .concat()
            .join("\r\n");
    }

    let (start, end) = (o_start.min(t_start), o_end.max(t_end));
    let ours = &o[start..o.len() - (b.len() - end)];
    let theirs = &t[start..t.len() - (b.len() - end)];
    let empty = |lines: &[&str]| lines.iter().all(|l| l.trim().is_empty());
    let middle = if ours == theirs || empty(theirs) {
        ours.to_vec()
    } else if empty(ours) {
        theirs.to_vec()
    }
    // Two texts typed on the same empty line.
    else if empty(&b[start..end]) {
        [theirs, ours].concat()
    } else {
        [
            ours,
            &["--- Changed elsewhere at the same time: ---"],
            theirs,
            &["---"],
        ]
        .concat()
    };
    [&b[..start], &middle, &b[end..]].concat().join("\r\n")
}

pub fn lines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// What `Store::notes_stamp` gives.
pub type Stamp = Option<(SystemTime, u64)>;
/// What came of `exchange`.
pub struct Done {
    /// False if something was typed and it is not in the file.
    pub ok: bool,
    /// The text that was compared with the file.
    pub ours: Arc<str>,
    /// What is in the file, as far as we know, and its stamp then.
    pub saved: Arc<str>,
    pub stamp: Stamp,
    /// If the file was changed elsewhere: what was in it, and that together with ours.
    pub elsewhere: Option<(String, String)>,
}
/// Save the text that `ours` gives, with what changed in the file since it was `base` and had the stamp `last`. This
/// can take as long as the disk or network wants, so it asks for the text again when it has read the file.
pub fn exchange(store: &Store, base: &Arc<str>, ours: impl Fn() -> Arc<str>, last: Stamp) -> Done {
    let mut done = Done {
        ok: true,
        ours: ours(),
        saved: base.clone(),
        stamp: last,
        elsewhere: None,
    };
    // Before reading, so that a change right after it is seen the next time.
    let stamp = store.notes_stamp();
    if done.ours == *base && stamp == last {
        return done;
    }
    let found = store.notes_now();
    done.ours = ours();
    let typed = done.ours != *base;
    let theirs = match found {
        Ok(Some(t)) => lines(&t),
        // It is gone. What is here goes back only once there is something to save.
        Ok(None) if !typed => {
            done.stamp = stamp;
            return done;
        }
        Ok(None) => base.to_string(),
        Err(_) => {
            done.ok = !typed;
            return done;
        }
    };
    let new = merge(base, &done.ours, &theirs);
    let there = new == theirs;
    let changed = theirs != **base;
    if changed {
        done.saved = theirs.as_str().into();
        done.elsewhere = Some((theirs, new.clone()));
    }
    if !typed || there && changed {
        done.stamp = stamp;
        return done;
    }
    match store.save_notes(&new) {
        Ok(()) => {
            done.saved = new.into();
            done.stamp = store.notes_stamp()
        }
        Err(_) => done.ok = false,
    }
    done
}

/// The one part of a text that has to be replaced to get another, in UTF-16 units.
#[derive(Debug, PartialEq, Eq)]
pub struct Patch {
    pub start: usize,
    pub end: usize,
    pub text: Vec<u16>,
}

pub fn patch(old: &str, new: &str) -> Patch {
    let [old, new] = [old, new].map(|s| s.encode_utf16().collect::<Vec<_>>());
    // Not between the halves of a character or of the end of a line.
    let halves = |s: &[u16], at: usize| {
        at > 0
            && at < s.len()
            && (s[at - 1] == 13 && s[at] == 10 || (0xDC00..0xE000).contains(&s[at]))
    };
    let mut start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    while halves(&old, start) || halves(&new, start) {
        start -= 1
    }
    let mut same = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while halves(&old, old.len() - same) || halves(&new, new.len() - same) {
        same -= 1
    }
    Patch {
        start,
        end: old.len() - same,
        text: new[start..new.len() - same].to_vec(),
    }
}
impl Patch {
    /// Where a place in the old text is in the new one.
    pub fn moved(&self, at: usize) -> usize {
        if at <= self.start {
            at
        } else if at >= self.end {
            at - self.end + self.start + self.text.len()
        } else {
            self.start + self.text.len()
        }
    }
}

/// Small letters. One unit in, one unit out, so positions still line up.
#[inline(always)] // For every unit of the text. Built for size, it would be a call.
fn small(c: u16) -> u16 {
    if c < 128 {
        return (c as u8).to_ascii_lowercase() as u16;
    }
    let mut l = char::from_u32(c as u32)
        .into_iter()
        .flat_map(char::to_lowercase);
    match (l.next(), l.next()) {
        (Some(l), None) => u16::try_from(l as u32).unwrap_or(c),
        _ => c,
    }
}
/// Where `what` is at or after `from`, or else its first place, whatever the capitals. In UTF-16 units.
pub fn search(text: &[u16], what: &str, from: usize) -> Option<usize> {
    let what: Vec<u16> = what.encode_utf16().map(small).collect();
    if what.is_empty() {
        return None;
    }
    // Knuth-Morris-Pratt: it never goes back in the text, so a long row of the same letter is not slow either.
    // `back` has for each start of `what` how much of its end is also its start.
    let mut back = vec![0; what.len()];
    let step = |back: &[usize], mut n: usize, c: u16| {
        while n > 0 && what[n] != c {
            n = back[n - 1]
        }
        n + (what[n] == c) as usize
    };
    for i in 1..what.len() {
        back[i] = step(&back, back[i - 1], what[i])
    }
    let first = |start: usize, end: usize| {
        let mut n = 0;
        let end = text[start..end].iter().position(|c| {
            n = step(&back, n, small(*c));
            n == what.len()
        })?;
        Some(start + end + 1 - what.len())
    };
    let from = from.min(text.len());
    // Going round, a match may begin before `from` and end after it.
    first(from, text.len()).or_else(|| first(0, (from + what.len() - 1).min(text.len())))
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
        assert_eq!(
            (
                m("a\nb", "a\nb", "a\nc"),
                m("a\nb", "a\nc", "a\nb"),
                m("a", "b", "b")
            ),
            ("a\nc".into(), "a\nc".into(), "b".into())
        );
        assert_eq!(m("a", "a", ""), "");
    }
    #[test]
    fn different_lines() {
        assert_eq!(
            m("a\nb\nc\nd", "A\nb\nc\nd", "a\nb\nc\nD\ne"),
            "A\nb\nc\nD\ne"
        );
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
        assert_eq!(
            m("a\nb\nc", "a\nb1\nc", "a\nb2\nc"),
            "a\nb1\n--- Changed elsewhere at the same time: ---\nb2\n---\nc"
        );
        // What one of them removed and the other changed stays.
        assert_eq!(m("a\nb\nc", "a\nb1\nc", ""), "a\nb1\nc");
        assert_eq!(m("a\nb\nc", "", "a\nb\nc2"), "a\nb\nc2");
    }
    #[test]
    fn nothing_typed_is_ever_lost() {
        let some = [
            "",
            "a",
            "b",
            "a\nb",
            "a\n",
            "\na",
            "a\nb\nc",
            "x\nb\nc",
            "a\nx\nc",
            "a\nb\nx",
            "c\nb\na",
            "a\ny\nb\nz\nc",
            "\n\n",
        ];
        for base in some {
            for ours in some {
                for theirs in some {
                    let both = m(base, ours, theirs);
                    for side in [ours, theirs] {
                        for line in side
                            .split('\n')
                            .filter(|l| !l.is_empty() && !base.split('\n').any(|b| b == *l))
                        {
                            assert!(
                                both.split('\n').any(|b| b == line),
                                "{base:?} {ours:?} {theirs:?} {both:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn searching() {
        let find =
            |text: &str, what, from| search(&text.encode_utf16().collect::<Vec<_>>(), what, from);
        assert_eq!(
            [0, 1, 4, 5, 99].map(|from| find("One one", "ONE", from)),
            [Some(0), Some(4), Some(4), Some(0), Some(0)]
        );
        assert_eq!(
            (
                find("one", "", 0),
                find("", "a", 0),
                find("on", "one", 0),
                find("one", "two", 1)
            ),
            (None, None, None, None)
        );
        // Matches that overlap, and one that lies across the place where the search began.
        assert_eq!(
            (
                find("aaaa", "aa", 1),
                find("xabab", "abab", 3),
                find("aabaabaaa", "aabaaa", 0)
            ),
            (Some(1), Some(1), Some(3))
        );
        // A small letter that takes more room does not count, so what comes after it stays in place.
        assert_eq!(
            (
                find("İ😀É", "é", 0),
                find("İ", "i", 0),
                find("😁😀", "😀", 0)
            ),
            (Some(3), None, Some(2))
        );
        // Half a character is not found, nor does it hide what follows.
        assert_eq!(
            (
                search(&[0xD83D, 0xD83D, 0xDE00], "😀", 0),
                search(&[0xD83D, 97], "a", 0)
            ),
            (Some(1), Some(1))
        );
    }
    /// The plain way to do it, on texts with many near misses.
    #[test]
    fn searching_finds_the_same_as_comparing_everywhere() {
        let mut seed = 1u32;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as usize % n
        };
        for _ in 0..20_000 {
            let mut some = |most: usize, letters: usize| {
                (0..dice(most))
                    .map(|_| ['a', 'A', 'b', 'é', 'É', '😀'][dice(letters)])
                    .collect::<String>()
            };
            let (text, what) = (some(30, 6), some(6, 3));
            let [all, part] =
                [&text, &what].map(|s| s.to_lowercase().encode_utf16().collect::<Vec<_>>());
            let from = dice(all.len() + 3);
            let places: Vec<usize> = (0..all.len())
                .filter(|i| !part.is_empty() && all[*i..].starts_with(&part))
                .collect();
            let found = search(&text.encode_utf16().collect::<Vec<_>>(), &what, from);
            assert_eq!(
                found,
                places
                    .iter()
                    .find(|i| **i >= from)
                    .or(places.first())
                    .copied(),
                "{text:?} {what:?} {from}"
            );
        }
    }
    #[test]
    fn a_patch_gives_the_new_text() {
        let some = [
            "",
            "a",
            "a\r\n",
            "a\r\nb",
            "\r\n\r\n",
            "a\r\n\r\nb",
            "é😀x",
            "é😁x",
            "é😀😀x",
            "ab\r\nab",
            "\n",
            "\r",
        ];
        for old in some {
            for new in some {
                let p = patch(old, new);
                let mut units: Vec<u16> = old.encode_utf16().collect();
                let len = units.len();
                units.splice(p.start..p.end, p.text.iter().copied());
                assert_eq!(String::from_utf16(&units).unwrap(), new);
                assert!(String::from_utf16(&p.text).is_ok(), "{old:?} {new:?}");
                // The end stays the end, unless the text was added right there.
                assert_eq!(p.moved(len), if p.start == len { len } else { units.len() });
            }
        }
        let p = patch("one\r\ntwo\r\nthree", "one\r\n2 and more\r\nthree");
        assert_eq!((p.moved(2), p.moved(10), p.moved(12)), (2, 17, 19));
    }
    /// Someone types while a save is going on, and another computer writes the file too. Now and then the disk fails.
    #[test]
    fn nothing_is_lost_while_it_is_being_saved() {
        let dir = std::env::temp_dir().join(format!("slickclock-{}-saving", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.clone());
        let mut seed = 1u32;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as usize % n
        };
        for _ in 0..20 {
            store.save_notes("one\r\ntwo\r\nthree").unwrap();
            let (mut pad, mut saved, mut stamp) = (String::new(), Arc::from(""), None);
            let mut all = vec!["one".to_owned(), "two".into(), "three".into()];
            for step in 0..12 {
                let mut add = |text: &str, dice: &mut dyn FnMut(usize) -> usize| {
                    let word = format!("<{}>", all.len());
                    let mut l: Vec<String> = text.split("\r\n").map(Into::into).collect();
                    let at = dice(l.len());
                    if dice(2) == 0 {
                        l[at] += &word
                    } else {
                        l.insert(at, word.clone())
                    }
                    all.push(word);
                    l.join("\r\n")
                };
                // The last ones only bring everything together.
                let busy = step < 9;
                if busy && dice(2) == 0 {
                    pad = add(&pad, &mut dice)
                }
                if busy && dice(3) == 0 {
                    let t = store.notes().unwrap();
                    store.save_notes(&add(&t, &mut dice)).unwrap()
                }
                // A folder in the way of the new file.
                let broken = busy && dice(4) == 0;
                let block = dir.join("notes.txt.tmp");
                if broken {
                    std::fs::create_dir(&block).unwrap()
                }
                // Sometimes the window closes, and hands over its last text while the file is being read.
                let mut texts = vec![Arc::<str>::from(pad.as_str())];
                if busy && dice(3) == 0 {
                    pad = add(&pad, &mut dice);
                    texts.push(pad.as_str().into())
                }
                let asked = std::cell::Cell::new(0);
                let done = exchange(
                    &store,
                    &saved,
                    || texts[asked.replace(1).min(texts.len() - 1)].clone(),
                    stamp,
                );
                if broken {
                    std::fs::remove_dir(&block).unwrap()
                }
                assert!(done.ok || broken);
                if busy && dice(2) == 0 {
                    pad = add(&pad, &mut dice)
                }
                if let Some((_, new)) = done.elsewhere {
                    pad = merge(&done.ours, &pad, &new)
                }
                (saved, stamp) = (done.saved, done.stamp);
            }
            assert_eq!(pad, store.notes().unwrap());
            for word in all {
                assert!(pad.contains(&word), "{word} is not in {pad:?}")
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("slickclock-{}-unread", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.clone());
        store.save_notes("not\0text").unwrap();
        let (base, ours) = (Arc::from("a"), Arc::from("b"));
        let exchange = |store: &Store, base: &Arc<str>, ours: &Arc<str>, last| {
            exchange(store, base, || ours.clone(), last)
        };
        assert!(!exchange(&store, &base, &ours, None).ok);
        // Nothing typed, so there is nothing to warn about.
        assert!(exchange(&store, &base, &base, None).ok);
        assert_eq!(
            std::fs::read(store.usual_notes_file()).unwrap(),
            b"not\0text"
        );
        // It is gone, and comes back only with something new.
        std::fs::remove_file(store.usual_notes_file()).unwrap();
        assert!(
            exchange(&store, &base, &base, Some((SystemTime::now(), 1))).ok
                && store.notes_now().unwrap().is_none()
        );
        assert!(exchange(&store, &base, &ours, None).ok);
        assert_eq!(store.notes().unwrap(), "b");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

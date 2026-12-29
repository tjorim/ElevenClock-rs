//! The word on the Words page. It has no Save button: a change counts as soon as the word makes sense.
use blurt::words::{self, Word};

#[derive(Debug, Default)]
pub struct Draft {
    /// The word as it is in the file. None for a new one.
    old: Option<Word>,
    /// The word as typed, spaces and all.
    pub now: Word,
}

impl Draft {
    pub fn of(word: Word) -> Self {
        Self { old: Some(word.clone()), now: word }
    }

    /// A word that is not in the file yet.
    pub fn new(word: Word) -> Self {
        Self { old: None, now: word }
    }

    pub fn old(&self) -> Option<&Word> {
        self.old.as_ref()
    }

    /// As the file would give it back.
    fn tidy(&self) -> Word {
        let mut w = self.now.clone();
        for text in [&mut w.name, &mut w.target, &mut w.params, &mut w.dir, &mut w.notes] {
            *text = text.trim().to_owned();
        }
        w
    }

    /// Why it is not saved. Empty if it is, or if nothing has been typed yet.
    pub fn problem(&self) -> String {
        let w = self.tidy();
        if self.old.is_none() && w == Word::default() {
            return String::new();
        }
        words::problem(&w).map(|why| format!("Not saved yet. {why}")).unwrap_or_default()
    }

    /// What there is to save, if anything.
    pub fn change(&self) -> Option<Word> {
        let w = self.tidy();
        (self.old.as_ref() != Some(&w) && words::problem(&w).is_none()).then_some(w)
    }

    pub fn saved(&mut self, word: Word) {
        self.old = Some(word);
    }

    /// The file was read again. Let go of a word that is gone, unless it was being changed.
    pub fn check(&mut self, words: &[Word]) {
        if let Some(old) = &self.old
            && !words.contains(old)
        {
            if self.tidy() == *old {
                self.now = Word::default();
            }
            self.old = None;
        }
    }
}

/// What the list says about each word that shares a name with another. Empty for the rest.
pub fn marks(words: &[Word]) -> Vec<String> {
    let mark = |names: Vec<String>| {
        if names.is_empty() { String::new() } else { format!("Same name: {}", names.join(", ")) }
    };
    words::shared(words).into_iter().map(mark).collect()
}

/// What to know about the first name of `word` that one of the `others` has too. Empty if there is none.
pub fn taken<'a>(word: &Word, others: impl Iterator<Item = &'a Word> + Clone) -> String {
    for name in word.aliases() {
        let mut same = others.clone().filter(|w| w.answers_to(name));
        let Some(first) = same.next() else { continue };
        return match same.count() {
            0 => {
                let mut target: String = first.target.chars().take(60).collect();
                if target.len() < first.target.len() {
                    target.push('\u{2026}');
                }
                format!("Another word is called \"{name}\" too, and opens {target}. Typing \"{name}\" runs both.")
            }
            more => format!("{} other words are called \"{name}\" too. Typing \"{name}\" runs them all.", more + 1),
        };
    }
    String::new()
}

/// Positions in `words` of those with `text` in them or their mark, by name. Names that start with it come first.
pub fn matching(words: &[Word], marks: &[String], text: &str) -> Vec<usize> {
    let text = text.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&text);
    let mut found: Vec<usize> =
        (0..words.len()).filter(|i| [&words[*i].name, &words[*i].notes, &words[*i].target, &marks[*i]].into_iter().any(|s| has(s))).collect();
    found.sort_by_key(|i| {
        let w = &words[*i];
        (!w.aliases().any(|a| a.to_lowercase().starts_with(&text)), w.name.to_lowercase())
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(name: &str, target: &str) -> Word {
        Word { name: name.into(), target: target.into(), ..Word::default() }
    }

    #[test]
    fn a_new_word_waits_until_it_makes_sense() {
        let mut d = Draft::default();
        assert_eq!((d.problem().as_str(), d.change()), ("", None));
        d.now.name = "np".into();
        assert!(d.problem().starts_with("Not saved yet."));
        assert_eq!(d.change(), None);
        d.now.target = " notepad.exe ".into();
        assert_eq!((d.problem().as_str(), d.change()), ("", Some(word("np", "notepad.exe"))));
        d.saved(word("np", "notepad.exe"));
        // The extra spaces stay in the field, and are not a change.
        assert_eq!(d.change(), None);
        assert_eq!(d.now.target, " notepad.exe ");
    }

    #[test]
    fn a_word_that_stops_making_sense_stays_as_it_was() {
        let mut d = Draft::of(word("np", "notepad.exe"));
        assert_eq!(d.change(), None);
        d.now.name.clear();
        assert_eq!(d.change(), None);
        assert!(!d.problem().is_empty());
        assert_eq!(d.old(), Some(&word("np", "notepad.exe")));
    }

    #[test]
    fn a_word_that_is_gone_is_let_go_but_not_what_was_typed() {
        let mut d = Draft::of(word("np", "notepad.exe"));
        d.check(&[word("np", "notepad.exe")]);
        assert!(d.old().is_some());
        d.now.name = "pad".into();
        d.check(&[]);
        assert_eq!((d.old(), d.now.name.as_str()), (None, "pad"));
        let mut d = Draft::of(word("np", "notepad.exe"));
        d.check(&[]);
        assert_eq!((d.old(), &d.now), (None, &Word::default()));
    }

    #[test]
    fn words_are_listed_by_name_and_found_by_any_part() {
        let words = [word("b", "1"), word("C", "2"), word("a", "3b"), word("x,Bee", "4")];
        let find = |text| matching(&words, &marks(&words), text);
        assert_eq!(find(""), [2, 0, 1, 3]);
        assert_eq!(find(" B"), [0, 3, 2]);
        assert!(find("zz").is_empty());
    }

    #[test]
    fn a_name_that_is_taken_is_pointed_out() {
        let words = [word("np,pad", "notepad.exe"), word("PAD", "wordpad.exe"), word("c", "calc")];
        assert_eq!(marks(&words), ["Same name: pad", "Same name: pad", ""]);
        assert_eq!(matching(&words, &marks(&words), "same name"), [0, 1]);
        let say = |name: &str| taken(&word(name, "x"), words.iter());
        assert_eq!((say("new"), say("")), (String::new(), String::new()));
        assert_eq!(say("new, C"), "Another word is called \"C\" too, and opens calc. Typing \"C\" runs both.");
        assert_eq!(say("pad"), "2 other words are called \"pad\" too. Typing \"pad\" runs them all.");
        let long = [word("l", &"é".repeat(61))];
        assert!(taken(&word("l", "x"), long.iter()).contains(&format!("opens {}\u{2026}.", "é".repeat(60))));
    }
}

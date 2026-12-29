use crate::complete::starts_with_ci;

#[derive(Default)]
pub struct History {
    /// Oldest first.
    items: Vec<String>,
    cursor: Option<usize>,
    /// What was typed before walking began; only lines continuing it are offered.
    filter: String,
}

const MAX: usize = 500;

impl History {
    pub fn load(text: &str) -> Self {
        let mut h = Self::default();
        text.lines().for_each(|l| h.push(l));
        h
    }
    pub fn dump(&self) -> String {
        self.items.iter().map(|l| format!("{l}\r\n")).collect()
    }
    pub fn push(&mut self, line: &str) {
        let line = line.trim();
        self.cursor = None;
        if line.is_empty() { return }
        self.items.retain(|l| l != line);
        self.items.push(line.to_owned());
        if self.items.len() > MAX { self.items.remove(0); }
    }
    fn fits(&self, i: usize) -> bool {
        let s = &self.items[i];
        self.filter.is_empty() || (s.len() > self.filter.len() && starts_with_ci(s, &self.filter))
    }
    /// `typed` matters only on the first step. If nothing continues it, walk everything.
    pub fn older(&mut self, typed: &str) -> Option<&str> {
        if self.cursor.is_none() {
            self.filter = typed.to_owned();
            if !(0..self.items.len()).any(|i| self.fits(i)) { self.filter.clear() }
        }
        let end = self.cursor.unwrap_or(self.items.len());
        let i = (0..end).rev().find(|i| self.fits(*i)).or(self.cursor)?;
        self.cursor = Some(i);
        Some(&self.items[i])
    }
    /// Moving past the newest entry returns to what was typed.
    pub fn newer(&mut self) -> Option<&str> {
        let from = self.cursor? + 1;
        self.cursor = (from..self.items.len()).find(|i| self.fits(*i));
        Some(self.cursor.map_or(&self.filter, |i| &self.items[i]))
    }
    pub fn rewind(&mut self) { self.cursor = None }
    pub fn remove(&mut self, line: &str) {
        self.items.retain(|l| l != line.trim());
        self.cursor = None;
    }
    pub fn clear(&mut self) { *self = Self::default() }
    pub fn newest_first(&self) -> impl Iterator<Item = &str> {
        self.items.iter().rev().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn walking() {
        let mut h = History::load("a\nb\na\nc\n");
        assert_eq!(h.dump(), "b\r\na\r\nc\r\n");
        assert_eq!(h.newer(), None);
        assert_eq!(h.older(""), Some("c"));
        assert_eq!(h.older(""), Some("a"));
        assert_eq!(h.older(""), Some("b"));
        assert_eq!(h.older(""), Some("b"));
        assert_eq!(h.newer(), Some("a"));
        assert_eq!(h.newer(), Some("c"));
        assert_eq!(h.newer(), Some(""));
        assert_eq!(h.older(""), Some("c"));
        h.remove("c");
        assert_eq!(h.older(""), Some("a"));
        h.clear();
        assert_eq!(h.older(""), None);
    }
    #[test]
    fn walking_from_a_prefix() {
        let mut h = History::load("g rust\nnp\nG cats\ng\n");
        assert_eq!(h.older("g"), Some("G cats"));
        assert_eq!(h.older("G cats"), Some("g rust"));
        assert_eq!(h.older(""), Some("g rust"));
        assert_eq!(h.newer(), Some("G cats"));
        assert_eq!(h.newer(), Some("g"));
        h.rewind();
        assert_eq!(h.older("zz"), Some("g"));
    }
    #[test]
    fn capped() {
        let mut h = History::default();
        (0..600).for_each(|i| h.push(&i.to_string()));
        assert_eq!(h.newest_first().count(), MAX);
    }
}

//! Suggests names from the folder that is being typed. Folders are read on other threads: a network drive that is gone
//! can take a minute to say so, and typing must not wait for that.
use crate::complete::{path_start, starts_with_ci};
use std::{
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::{Duration, Instant},
};

/// A folder on this PC is nearly always read within this.
const PATIENCE: Duration = Duration::from_millis(50);
/// How long names are used before the folder is read again, as files come and go.
const KEEP: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Folders {
    /// The folder last asked for, and its names once they are here.
    path: String,
    names: Option<(Instant, Vec<String>)>,
    /// The line that gets a suggestion when its folder has been read.
    waiting: Option<String>,
    /// Folders being read. One for each drive at most, so that a dead drive holds up one thread and no other drive.
    reading: Vec<(String, Receiver<Vec<String>>)>,
}

impl Folders {
    /// First name that continues what was typed. If the folder is slow this is None, and `tell` is called on another
    /// thread when it is time for `came`. Folders in the list that `read` gives end in a backslash.
    pub fn complete(
        &mut self,
        typed: &str,
        read: fn(&str) -> Vec<String>,
        tell: impl FnOnce() + Send + 'static,
    ) -> Option<String> {
        self.waiting = None;
        let start = path_start(typed)?;
        let cut = typed.rfind('\\')? + 1;
        let path = &typed[start..cut];
        if self.path != path || self.names.as_ref().is_some_and(|n| n.0.elapsed() > KEEP) {
            self.names = None
        }
        self.path = path.into();
        self.collect();
        if self.names.is_none()
            && !self
                .reading
                .iter()
                .any(|r| r.0[..1].eq_ignore_ascii_case(&path[..1]))
        {
            let (send, came) = channel();
            let slow = path.to_owned();
            std::thread::Builder::new()
                .spawn(move || {
                    if send.send(read(&slow)).is_ok() {
                        tell()
                    }
                })
                .ok()?;
            match came.recv_timeout(PATIENCE) {
                Ok(n) => self.names = Some((Instant::now(), n)),
                Err(_) => self.reading.push((path.into(), came)),
            }
        }
        let Some((_, names)) = &self.names else {
            self.waiting = Some(typed.into());
            return None;
        };
        // Programs first: they are what a command line usually wants.
        let best = names
            .iter()
            .filter(|n| starts_with_ci(n, &typed[cut..]))
            .min_by_key(|n| {
                let n = n.to_lowercase();
                (!n.ends_with(".exe"), n)
            })?;
        Some(format!("{}{best}", &typed[..cut]))
    }
    /// A folder has been read. Gives the line that waits, which should be completed again if it is still there: its
    /// own folder may be here now, or may have its turn on the drive.
    pub fn came(&mut self) -> Option<String> {
        self.collect();
        self.waiting.take()
    }
    /// The person went on: names that come later are not for this line.
    pub fn stop_waiting(&mut self) {
        self.waiting = None
    }
    /// Read again next time.
    pub fn forget(&mut self) {
        *self = Folders {
            reading: std::mem::take(&mut self.reading),
            ..Default::default()
        };
    }

    fn collect(&mut self) {
        let (path, names) = (&self.path, &mut self.names);
        self.reading.retain(|(of, came)| match came.try_recv() {
            Err(TryRecvError::Empty) => true,
            got => {
                if of == path {
                    *names = Some((Instant::now(), got.unwrap_or_default()))
                }
                false
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc::Sender,
        Mutex,
    };

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }
    fn after(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms))
    }
    /// Completes a line, with a `tell` that can be waited for.
    fn ask(
        f: &mut Folders,
        line: &str,
        read: fn(&str) -> Vec<String>,
        tell: &Sender<()>,
    ) -> Option<String> {
        let tell = tell.clone();
        f.complete(line, read, move || {
            let _ = tell.send(());
        })
    }
    /// The same for a fast folder, on a computer that may be too busy to read it in time.
    fn ask_fast(f: &mut Folders, line: &str, read: fn(&str) -> Vec<String>) -> Option<String> {
        let (tell, told) = channel();
        loop {
            let got = ask(f, line, read, &tell);
            if f.came().is_none() {
                return got;
            }
            told.recv().unwrap();
        }
    }

    #[test]
    fn programs_come_first_and_the_line_is_kept() {
        let read: fn(&str) -> Vec<String> = |at| match at {
            r"c:\" => names(&[
                "Zoo",
                "Windows\\",
                "win.txt",
                "Winner.EXE",
                "\u{e9}t\u{e9}.txt",
            ]),
            r"d:\a b\" => names(&["one"]),
            _ => vec![],
        };
        let mut f = Folders::default();
        let mut s = |line: &str| ask_fast(&mut f, line, read);
        assert_eq!(s(r"c:\w").as_deref(), Some(r"c:\Winner.EXE"));
        assert_eq!(s(r"np c:\win.").as_deref(), Some(r"np c:\win.txt"));
        assert_eq!(s(r"c:\windo").as_deref(), Some(r"c:\Windows\"));
        assert_eq!(s("c:\\\u{c9}").as_deref(), Some("c:\\\u{e9}t\u{e9}.txt"));
        assert_eq!(
            s(r#"copy c:\win.txt "d:\a b\"#).as_deref(),
            Some(r#"copy c:\win.txt "d:\a b\one"#)
        );
        for no in [
            r"c:\nope",
            r"c:\none\x",
            r"c:win",
            r"c:\",
            r"\\pc\share\x",
            "win",
            "",
        ] {
            assert_eq!(s(no), None, "{no}")
        }
    }

    #[test]
    fn a_folder_is_read_once_until_it_is_old_or_forgotten() {
        static READS: AtomicUsize = AtomicUsize::new(0);
        let read = |_: &str| names(&[&format!("file{}", READS.fetch_add(1, SeqCst))]);
        let mut f = Folders::default();
        for line in [r"c:\f", r"c:\fi", r"c:\x", r"c:\fil"] {
            ask_fast(&mut f, line, read);
        }
        assert_eq!(
            ask_fast(&mut f, r"c:\f", read).as_deref(),
            Some(r"c:\file0")
        );
        f.names.as_mut().unwrap().0 -= KEEP + Duration::from_millis(1);
        assert_eq!(
            ask_fast(&mut f, r"c:\f", read).as_deref(),
            Some(r"c:\file1")
        );
        f.forget();
        assert_eq!(
            ask_fast(&mut f, r"c:\f", read).as_deref(),
            Some(r"c:\file2")
        );
        assert_eq!(
            ask_fast(&mut f, r"c:\a\f", read).as_deref(),
            Some(r"c:\a\file3")
        );
        assert_eq!(
            ask_fast(&mut f, r"c:\f", read).as_deref(),
            Some(r"c:\file4")
        );
    }

    #[test]
    fn a_slow_folder_answers_later_and_only_the_last_line() {
        let read = |_: &str| {
            after(250);
            names(&["windows"])
        };
        let (tell, told) = channel();
        let mut f = Folders::default();
        assert_eq!(ask(&mut f, r"c:\w", read, &tell), None);
        // Waiting is for the first letter only.
        let t = Instant::now();
        assert_eq!(ask(&mut f, r"c:\wi", read, &tell), None);
        assert!(t.elapsed() < PATIENCE);
        assert_eq!(f.came(), Some(r"c:\wi".into()));
        assert_eq!(ask(&mut f, r"c:\wi", read, &tell), None);
        told.recv().unwrap();
        assert_eq!(f.came().as_deref(), Some(r"c:\wi"));
        assert_eq!(
            ask(&mut f, r"c:\wi", read, &tell).as_deref(),
            Some(r"c:\windows")
        );
        assert_eq!(f.came(), None);
        assert!(told.try_recv().is_err());
    }

    #[test]
    fn a_late_answer_is_not_for_a_line_that_was_left() {
        let read = |_: &str| {
            after(120);
            names(&["windows"])
        };
        let leave: [fn(&mut Folders); 3] = [Folders::stop_waiting, Folders::forget, |f| {
            f.complete("np", |_| vec![], || {});
        }];
        for leave in leave {
            let (tell, told) = channel();
            let mut f = Folders::default();
            assert_eq!(ask(&mut f, r"c:\w", read, &tell), None);
            leave(&mut f);
            told.recv().unwrap();
            assert_eq!(f.came(), None);
            assert!(f.reading.is_empty());
        }
    }

    #[test]
    fn a_dead_drive_holds_one_thread_and_no_other_drive() {
        static STUCK: AtomicUsize = AtomicUsize::new(0);
        static GATE: Mutex<()> = Mutex::new(());
        let read: fn(&str) -> Vec<String> = |at| {
            if at.starts_with(['z', 'Z']) {
                STUCK.fetch_add(1, SeqCst);
                drop(GATE.lock());
            }
            names(&[if at == r"z:\last\" { "right" } else { "wrong" }])
        };
        let (tell, told) = channel();
        let mut f = Folders::default();
        let gate = GATE.lock().unwrap();
        for i in 0..50 {
            assert_eq!(ask(&mut f, &format!(r"z:\{i}\r"), read, &tell), None);
            if i % 10 == 0 {
                f.forget()
            }
        }
        assert_eq!(ask(&mut f, r"Z:\r", read, &tell), None);
        assert_eq!(
            ask_fast(&mut f, r"c:\w", read).as_deref(),
            Some(r"c:\wrong")
        );
        assert_eq!(ask(&mut f, r"z:\last\r", read, &tell), None);
        assert_eq!((STUCK.load(SeqCst), f.reading.len()), (1, 1));
        // The drive is back: the folder that was read is not the one in the line, which now has its turn.
        drop(gate);
        told.recv().unwrap();
        let line = f.came().unwrap();
        assert_eq!(
            ask_fast(&mut f, &line, read).as_deref(),
            Some(r"z:\last\right")
        );
        assert_eq!(STUCK.load(SeqCst), 2);
    }
}

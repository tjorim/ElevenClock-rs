//! What is still to be done, in two lines. Steps leave a line only at its front, and move to the other line only
//! together with everything behind them, so the steps of one command always keep their order.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub struct Queue<T> {
    line: VecDeque<(Instant, T)>,
    /// Waits for the network: steps that need it, and what came behind them.
    behind: VecDeque<(Instant, T)>,
    /// Something is being opened over the network.
    busy: bool,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Queue {
            line: VecDeque::new(),
            behind: VecDeque::new(),
            busy: false,
        }
    }
}

/// Each step and when it may start. The number is how many seconds it waits after the one before.
fn timed<T>(
    steps: Vec<(u32, T)>,
    mut at: Instant,
) -> impl DoubleEndedIterator<Item = (Instant, T)> {
    steps
        .into_iter()
        .map(move |(wait, s)| {
            at += Duration::from_secs(wait as u64);
            (at, s)
        })
        .collect::<Vec<_>>()
        .into_iter()
}

impl<T> Queue<T> {
    /// Add the steps of a command.
    pub fn add(&mut self, steps: Vec<(u32, T)>, now: Instant) {
        let at = self.line.back().map_or(now, |s| s.0.max(now));
        self.line.extend(timed(steps, at));
    }
    /// Take a step that may start now.
    pub fn next(&mut self, now: Instant) -> Option<T> {
        let due = |l: &VecDeque<(Instant, T)>| l.front().is_some_and(|s| s.0 <= now);
        let line = if due(&self.line) {
            &mut self.line
        } else if !self.busy && due(&self.behind) {
            &mut self.behind
        } else {
            return None;
        };
        line.pop_front().map(|s| s.1)
    }
    /// When to call `next` again.
    pub fn when(&self) -> Option<Instant> {
        self.line
            .front()
            .into_iter()
            .chain(self.behind.front().filter(|_| !self.busy))
            .map(|s| s.0)
            .min()
    }
    /// The step that `next` just gave needs the network. It comes back if it may start, and then `done` has to follow.
    pub fn network(&mut self, step: T, now: Instant) -> Option<T> {
        // While busy, `next` takes nothing from `behind`, so this step was in `line`.
        let start = if self.busy {
            self.behind.push_back((now, step));
            None
        } else {
            Some(step)
        };
        self.behind.append(&mut self.line);
        self.busy = true;
        start
    }
    /// That step is over. If it failed, `instead` takes its place.
    pub fn done(&mut self, instead: Vec<(u32, T)>, now: Instant) {
        self.busy = false;
        for s in timed(instead, now).rev() {
            self.behind.push_front(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command, the place in it, and whether it needs the network.
    type Step = (usize, usize, bool);

    /// The bar with Windows left out.
    struct Bar {
        q: Queue<Step>,
        now: Instant,
        open: Option<Step>,
        ran: Vec<Step>,
    }
    impl Bar {
        fn new() -> Self {
            Bar {
                q: Queue::default(),
                now: Instant::now(),
                open: None,
                ran: vec![],
            }
        }
        fn pump(&mut self) {
            while let Some(s) = self.q.next(self.now) {
                let s = if s.2 {
                    self.q.network(s, self.now)
                } else {
                    Some(s)
                };
                let Some(s) = s else { continue };
                if s.2 {
                    assert!(self.open.replace(s).is_none(), "two at once")
                }
                self.ran.push(s);
            }
        }
        fn submit(&mut self, steps: Vec<(u32, Step)>) {
            self.q.add(steps, self.now);
            self.pump()
        }
        fn came(&mut self, instead: Vec<(u32, Step)>) {
            self.open.take().unwrap();
            self.q.done(instead, self.now);
            self.pump()
        }
        fn names(&self) -> Vec<(usize, usize)> {
            self.ran.iter().map(|s| (s.0, s.1)).collect()
        }
    }

    #[test]
    fn steps_wait_for_the_network_step_before_them() {
        let mut b = Bar::new();
        b.submit(vec![(0, (0, 0, true))]);
        b.submit(vec![(0, (1, 0, true)), (0, (1, 1, false))]);
        b.submit(vec![(0, (2, 0, true)), (0, (2, 1, false))]);
        b.submit(vec![(0, (3, 0, false))]);
        assert_eq!(b.names(), [(0, 0), (3, 0)], "a new command does not wait");
        b.came(vec![]);
        assert_eq!(b.names()[2..], [(1, 0)]);
        // The first failed, and something else is tried before the rest of that command.
        b.came(vec![(0, (4, 0, true)), (0, (4, 1, false))]);
        assert_eq!(b.names()[3..], [(4, 0)]);
        b.came(vec![]);
        assert_eq!(b.names()[4..], [(4, 1), (1, 1), (2, 0)]);
        b.came(vec![]);
        assert_eq!(b.names()[7..], [(2, 1)]);
        assert_eq!(b.q.when(), None);
    }
    /// The one before is over, but that is noticed only after the next command was typed.
    #[test]
    fn a_result_that_is_seen_late_changes_no_order() {
        let mut b = Bar::new();
        b.submit(vec![(0, (0, 0, true))]);
        b.q.add(vec![(0, (1, 0, true)), (0, (1, 1, false))], b.now);
        let s = b.q.next(b.now).unwrap();
        assert_eq!(b.q.network(s, b.now), None);
        b.came(vec![]);
        assert_eq!(b.names(), [(0, 0), (1, 0)]);
        b.came(vec![]);
        assert_eq!(b.names(), [(0, 0), (1, 0), (1, 1)]);
    }
    #[test]
    fn local_steps_wait_as_long_as_they_should() {
        let mut b = Bar::new();
        let start = b.now;
        b.submit(vec![(0, (0, 0, false)), (3, (0, 1, false))]);
        b.submit(vec![(0, (1, 0, false))]);
        assert_eq!(
            (b.names(), b.q.when()),
            (vec![(0, 0)], Some(start + Duration::from_secs(3)))
        );
        b.now = b.q.when().unwrap();
        b.pump();
        assert_eq!(b.names(), [(0, 0), (0, 1), (1, 0)]);
    }
    #[test]
    fn any_mix_keeps_the_order_and_loses_nothing() {
        let mut seed = 7u64;
        let mut roll = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..20_000 {
            let (mut b, mut sizes) = (Bar::new(), vec![]);
            let mut due = std::collections::HashMap::new();
            for turn in 0..60 {
                let mut word = |b: &Bar, sizes: &mut Vec<usize>| {
                    let (n, mut at) = (1 + roll(4) as usize, b.now);
                    sizes.push(n);
                    (0..n)
                        .map(|i| {
                            let wait = if roll(4) == 0 { roll(4) as u32 } else { 0 };
                            at += Duration::from_secs(wait as u64);
                            due.insert((sizes.len() - 1, i), at);
                            (wait, (sizes.len() - 1, i, roll(3) == 0))
                        })
                        .collect::<Vec<_>>()
                };
                let before = b.ran.len();
                match turn % 3 {
                    0 if turn < 24 => {
                        let w = word(&b, &mut sizes);
                        b.submit(w)
                    }
                    1 if b.open.is_some() && turn % 4 != 0 => {
                        let w = if turn < 24 && turn % 5 == 0 {
                            word(&b, &mut sizes)
                        } else {
                            vec![]
                        };
                        b.came(w)
                    }
                    _ => {
                        b.now += Duration::from_millis(700);
                        b.pump()
                    }
                }
                for s in &b.ran[before..] {
                    assert!(due[&(s.0, s.1)] <= b.now, "{s:?} came too early")
                }
            }
            while b.open.is_some() || b.q.when().is_some() {
                if b.open.is_some() {
                    b.came(vec![])
                }
                if let Some(t) = b.q.when() {
                    b.now = b.now.max(t);
                    b.pump()
                }
            }
            for (w, n) in sizes.iter().enumerate() {
                let order: Vec<usize> = b.ran.iter().filter(|s| s.0 == w).map(|s| s.1).collect();
                assert_eq!(
                    order,
                    (0..*n).collect::<Vec<_>>(),
                    "command {w} in {:?}",
                    b.names()
                );
            }
        }
    }
}

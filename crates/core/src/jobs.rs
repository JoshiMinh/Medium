// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

//! A list of jobs that are done one at a time, such as conversions. It only keeps track: whoever
//! owns it does the work and says how that goes.

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Running,
    Done,
    /// Why it did not work.
    Failed(String),
    Cancelled,
}

#[derive(Debug)]
pub struct Item<T> {
    pub id: u64,
    pub job: T,
    pub state: State,
    /// From 0 to 1.
    pub progress: f64,
    /// Running, but asked to stop.
    stopping: bool,
}

#[derive(Debug)]
pub struct Jobs<T> {
    items: Vec<Item<T>>,
    last: u64,
    paused: bool,
}

impl<T> Default for Jobs<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            last: 0,
            paused: false,
        }
    }
}

/// How far all jobs are together. Cancelled ones don't count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overall {
    pub finished: usize,
    pub total: usize,
    /// From 0 to 1.
    pub part: f64,
}

impl<T> Jobs<T> {
    pub fn items(&self) -> &[Item<T>] {
        &self.items
    }

    /// Adds a job at the end and returns its number. If all before were over, they are forgotten.
    pub fn add(&mut self, job: T) -> u64 {
        if self.left() == 0 {
            self.items.clear();
            self.paused = false;
        }
        self.last += 1;
        self.items.push(Item {
            id: self.last,
            job,
            state: State::Waiting,
            progress: 0.0,
            stopping: false,
        });
        self.last
    }

    /// The job to do now, which counts as running from here on. There is none while another one
    /// runs, and none while paused.
    pub fn start(&mut self) -> Option<(u64, &T)> {
        if self.paused || self.items.iter().any(|item| item.state == State::Running) {
            return None;
        }
        let next = self.items.iter_mut().find(|i| i.state == State::Waiting)?;
        next.state = State::Running;
        Some((next.id, &next.job))
    }

    fn item(&mut self, id: u64) -> Option<&mut Item<T>> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    pub fn progress(&mut self, id: u64, part: f64) {
        if let Some(item) = self.item(id).filter(|item| item.state == State::Running) {
            item.progress = part.clamp(0.0, 1.0);
        }
    }

    /// The running job is over. One that was asked to stop and failed counts as cancelled.
    pub fn finish(&mut self, id: u64, result: Result<(), String>) {
        if let Some(item) = self.item(id).filter(|item| item.state == State::Running) {
            item.state = match result {
                Ok(()) => State::Done,
                Err(_) if item.stopping => State::Cancelled,
                Err(problem) => State::Failed(problem),
            };
            item.progress = 1.0;
        }
        if self.left() == 0 {
            self.paused = false;
        }
    }

    /// Cancels a job. Returns true if it is running, so that its work has to be stopped. It then
    /// stays running until `finish` says that it is.
    pub fn cancel(&mut self, id: u64) -> bool {
        let Some(item) = self.item(id) else {
            return false;
        };
        let runs = item.state == State::Running;
        if runs {
            item.stopping = true;
        } else if item.state == State::Waiting {
            item.state = State::Cancelled;
        }
        if self.left() == 0 {
            self.paused = false;
        }
        runs
    }

    /// Cancels every job that is not over, and returns the running one, if any.
    pub fn cancel_all(&mut self) -> Option<u64> {
        let ids: Vec<u64> = self.items.iter().map(|item| item.id).collect();
        let mut running = None;
        for id in ids {
            if self.cancel(id) {
                running = Some(id);
            }
        }
        self.paused = false;
        running
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Nothing new starts while paused. Holding the running job is up to whoever does the work.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused && self.left() > 0;
    }

    /// How many jobs wait or run.
    pub fn left(&self) -> usize {
        let is_left = |item: &&Item<T>| matches!(item.state, State::Waiting | State::Running);
        self.items.iter().filter(is_left).count()
    }

    pub fn overall(&self) -> Overall {
        let counted = || {
            let items = self.items.iter();
            items.filter(|item| item.state != State::Cancelled)
        };
        let total = counted().count();
        let done: f64 = counted().map(|item| item.progress).sum();
        Overall {
            finished: total - self.left(),
            total,
            part: match total {
                0 => 0.0,
                _ => done / total as f64,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(jobs: &Jobs<char>) -> Vec<State> {
        jobs.items().iter().map(|item| item.state.clone()).collect()
    }

    #[test]
    fn jobs_run_one_at_a_time_in_order_and_a_failure_stops_nothing() {
        let mut jobs = Jobs::default();
        let (a, b) = (jobs.add('a'), jobs.add('b'));
        assert_eq!(jobs.start(), Some((a, &'a')));
        assert_eq!(jobs.start(), None);
        jobs.progress(a, 0.5);
        let expected = Overall {
            finished: 0,
            total: 2,
            part: 0.25,
        };
        assert_eq!(jobs.overall(), expected);
        jobs.finish(a, Err("broken".into()));
        assert_eq!(jobs.start(), Some((b, &'b')));
        jobs.finish(b, Ok(()));
        assert_eq!(states(&jobs), [State::Failed("broken".into()), State::Done]);
        assert_eq!(jobs.left(), 0);
        jobs.add('c');
        assert_eq!(jobs.items().len(), 1);
    }

    #[test]
    fn nothing_new_starts_while_paused() {
        let mut jobs = Jobs::default();
        let a = jobs.add('a');
        jobs.add('b');
        jobs.start();
        jobs.set_paused(true);
        jobs.finish(a, Ok(()));
        assert!(jobs.is_paused());
        assert_eq!(jobs.start(), None);
        jobs.set_paused(false);
        assert!(jobs.start().is_some());
    }

    #[test]
    fn one_or_all_are_cancelled() {
        let mut jobs = Jobs::default();
        let (a, b) = (jobs.add('a'), jobs.add('b'));
        jobs.add('c');
        jobs.start();
        assert!(!jobs.cancel(b));
        assert!(jobs.cancel(a));
        jobs.finish(a, Err("stopped".into()));
        assert_eq!(jobs.overall().total, 1);
        jobs.start();
        let running = jobs.cancel_all().unwrap();
        jobs.finish(running, Err("stopped".into()));
        assert_eq!(
            states(&jobs),
            [State::Cancelled, State::Cancelled, State::Cancelled]
        );
        jobs.set_paused(true);
        assert!(!jobs.is_paused());
    }
}

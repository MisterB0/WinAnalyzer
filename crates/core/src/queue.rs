//! Directories waiting to be read, shared by all reader threads.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::tree::NodeId;

pub(crate) struct Job {
    pub dir: NodeId,
    /// `\\?\` path as UTF-16, without a terminating zero.
    pub path: Vec<u16>,
}

#[derive(Default)]
pub(crate) struct JobQueue {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// Newest first: going deep before wide keeps the number of waiting paths small.
    jobs: Vec<Job>,
    closed: bool,
}

impl JobQueue {
    pub(crate) fn push_all(&self, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        self.lock().jobs.extend(jobs);
        self.changed.notify_all();
    }

    /// Waits for a job. Returns `None` once the queue is closed.
    pub(crate) fn pop(&self) -> Option<Job> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(job) = state.jobs.pop() {
                return Some(job);
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Discards waiting jobs and releases all waiting threads.
    pub(crate) fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

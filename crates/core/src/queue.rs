//! Directories waiting to be read, shared by all reader threads.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::tree::NodeId;

pub(crate) struct Job {
    pub dir: NodeId,
    /// `\?\` path as UTF-16, without a terminating zero.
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
    /// Jobs at or below `priority`. Taken before all others.
    urgent: Vec<Job>,
    priority: Option<Vec<u16>>,
    closed: bool,
}

impl JobQueue {
    pub(crate) fn push_all(&self, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        self.lock().extend(jobs);
        self.changed.notify_all();
    }

    /// Waits for a job. Returns `None` once the queue is closed.
    pub(crate) fn pop(&self) -> Option<Job> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(job) = state.urgent.pop().or_else(|| state.jobs.pop()) {
                return Some(job);
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Reads the folder `path` and everything below it before anything else.
    pub(crate) fn prioritize(&self, path: Option<Vec<u16>>) {
        let mut state = self.lock();
        if state.priority == path {
            return;
        }
        state.priority = path;
        let mut waiting = std::mem::take(&mut state.jobs);
        waiting.append(&mut state.urgent);
        state.extend(waiting);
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

impl State {
    fn extend(&mut self, jobs: Vec<Job>) {
        for job in jobs {
            let urgent = self
                .priority
                .as_ref()
                .is_some_and(|folder| is_within(&job.path, folder));
            if urgent {
                self.urgent.push(job);
            } else {
                self.jobs.push(job);
            }
        }
    }
}

fn is_within(path: &[u16], folder: &[u16]) -> bool {
    const SEPARATOR: u16 = b'\\' as u16;
    path.strip_prefix(folder).is_some_and(|rest| {
        rest.is_empty() || rest[0] == SEPARATOR || folder.last() == Some(&SEPARATOR)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    fn wide(path: &str) -> Vec<u16> {
        path.encode_utf16().collect()
    }

    fn jobs(paths: &[&str]) -> Vec<Job> {
        paths
            .iter()
            .map(|p| Job {
                dir: Tree::ROOT,
                path: wide(p),
            })
            .collect()
    }

    fn next(queue: &JobQueue) -> String {
        String::from_utf16(&queue.pop().unwrap().path).unwrap()
    }

    #[test]
    fn prioritized_folder_comes_first() {
        let queue = JobQueue::default();
        queue.push_all(jobs(&[r"C:\a", r"C:\a\x", r"C:\ab", r"C:\b"]));
        queue.prioritize(Some(wide(r"C:\a")));
        let mut first = [next(&queue), next(&queue)];
        first.sort();
        assert_eq!(first, [r"C:\a", r"C:\a\x"]);
    }

    #[test]
    fn new_jobs_respect_priority() {
        let queue = JobQueue::default();
        queue.prioritize(Some(wide(r"C:\a")));
        queue.push_all(jobs(&[r"C:\a\x"]));
        queue.push_all(jobs(&[r"C:\b"]));
        assert_eq!(next(&queue), r"C:\a\x");
        assert_eq!(next(&queue), r"C:\b");
    }

    #[test]
    fn priority_can_be_removed() {
        let queue = JobQueue::default();
        queue.prioritize(Some(wide(r"C:\a")));
        queue.push_all(jobs(&[r"C:\a\x"]));
        queue.prioritize(None);
        queue.push_all(jobs(&[r"C:\b"]));
        assert_eq!(next(&queue), r"C:\b");
        assert_eq!(next(&queue), r"C:\a\x");
    }
}

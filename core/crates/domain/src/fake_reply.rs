use std::sync::Mutex;
use std::thread;
use std::time::Duration;

const SCRIPT: [&str; 3] = ["这是一段", "离线模拟回复。", "验证完成。"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Running,
    Completed,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateKind {
    Snapshot,
    Delta,
    Terminal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Update {
    pub run_id: u32,
    pub seq: u32,
    pub phase: Phase,
    pub kind: UpdateKind,
    pub text: String,
}

type Watcher = Box<dyn FnMut(Update) -> bool + Send>;

struct Run {
    id: u32,
    seq: u32,
    phase: Phase,
    body: String,
    watchers: Vec<Watcher>,
}

impl Run {
    fn update(&self, kind: UpdateKind, text: String) -> Update {
        Update {
            run_id: self.id,
            seq: self.seq,
            phase: self.phase,
            kind,
            text,
        }
    }

    fn broadcast(&mut self, kind: UpdateKind, text: String) {
        self.seq += 1;
        let update = self.update(kind, text);
        self.watchers.retain_mut(|watcher| watcher(update.clone()));
        if self.phase != Phase::Running {
            self.watchers.clear();
        }
    }
}

#[derive(Default)]
pub struct FakeReplies {
    latest: Mutex<Option<Run>>,
}

impl FakeReplies {
    pub fn current_run_id(&self) -> Option<u32> {
        self.latest.lock().unwrap().as_ref().map(|run| run.id)
    }

    pub fn start(&self) -> Option<u32> {
        let mut latest = self.latest.lock().unwrap();
        let id = match latest.as_ref() {
            Some(run) if run.phase == Phase::Running => return None,
            Some(run) => run.id.checked_add(1)?,
            None => 1,
        };
        *latest = Some(Run {
            id,
            seq: 0,
            phase: Phase::Running,
            body: String::new(),
            watchers: Vec::new(),
        });
        Some(id)
    }

    // The snapshot and registration share the same lock as deltas and terminal commits.
    pub fn watch(&self, id: u32, mut watcher: impl FnMut(Update) -> bool + Send + 'static) {
        let mut latest = self.latest.lock().unwrap();
        if let Some(run) = latest.as_mut().filter(|run| run.id == id) {
            let keep = watcher(run.update(UpdateKind::Snapshot, run.body.clone()));
            if keep && run.phase == Phase::Running {
                run.watchers.push(Box::new(watcher));
            }
        }
    }

    pub fn play(&self, id: u32) {
        // The fixture deliberately keeps sending after stop to exercise the run guard.
        for (delay, text) in [650, 1700, 1700].into_iter().zip(SCRIPT) {
            thread::sleep(Duration::from_millis(delay));
            self.append(id, text);
        }
        self.finish(id, Phase::Completed);
    }

    pub fn stop(&self, id: u32) -> bool {
        self.finish(id, Phase::Stopped)
    }

    fn append(&self, id: u32, text: &str) -> bool {
        let mut latest = self.latest.lock().unwrap();
        let Some(run) = latest
            .as_mut()
            .filter(|run| run.id == id && run.phase == Phase::Running)
        else {
            return false;
        };
        run.body.push_str(text);
        run.broadcast(UpdateKind::Delta, text.into());
        true
    }

    fn finish(&self, id: u32, phase: Phase) -> bool {
        let mut latest = self.latest.lock().unwrap();
        let Some(run) = latest
            .as_mut()
            .filter(|run| run.id == id && run.phase == Phase::Running)
        else {
            return false;
        };
        run.phase = phase;
        run.broadcast(UpdateKind::Terminal, String::new());
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use super::*;

    fn watch(replies: &FakeReplies, id: u32) -> Receiver<Update> {
        let (send, recv) = mpsc::channel();
        replies.watch(id, move |update| send.send(update).is_ok());
        recv
    }

    #[test]
    fn resubscribe_gets_the_same_run_snapshot_then_contiguous_events() {
        let replies = FakeReplies::default();
        let id = replies.start().unwrap();
        assert!(replies.start().is_none());
        let first = watch(&replies, id);
        assert_eq!(first.recv().unwrap().seq, 0);
        replies.append(id, SCRIPT[0]);
        assert_eq!(first.recv().unwrap().seq, 1);
        drop(first);

        assert_eq!(replies.current_run_id(), Some(id));
        let next = watch(&replies, id);
        let snapshot = next.recv().unwrap();
        assert_eq!((snapshot.run_id, snapshot.seq), (id, 1));
        assert_eq!(snapshot.kind, UpdateKind::Snapshot);
        assert_eq!(snapshot.text, SCRIPT[0]);
        replies.append(id, SCRIPT[1]);
        replies.append(id, SCRIPT[2]);
        assert!(replies.finish(id, Phase::Completed));
        assert!(!replies.finish(id, Phase::Completed));
        let updates: Vec<_> = next.into_iter().collect();
        assert_eq!(updates.iter().map(|e| e.seq).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(updates.last().unwrap().kind, UpdateKind::Terminal);
        let final_snapshot = watch(&replies, id).recv().unwrap();
        assert_eq!(final_snapshot.phase, Phase::Completed);
        assert_eq!(final_snapshot.text, SCRIPT.concat());
    }

    #[test]
    fn stop_commits_once_and_rejects_late_events_even_during_a_new_run() {
        let replies = FakeReplies::default();
        let id = replies.start().unwrap();
        replies.append(id, SCRIPT[0]);
        let events = watch(&replies, id);
        assert!(replies.stop(id));
        assert!(!replies.stop(id));
        assert!(!replies.append(id, SCRIPT[1]));
        assert!(!replies.finish(id, Phase::Completed));
        let stopped = watch(&replies, id).recv().unwrap();
        assert_eq!(stopped.seq, 2);
        assert_eq!(stopped.phase, Phase::Stopped);
        assert_eq!(stopped.text, SCRIPT[0]);
        let new_id = replies.start().unwrap();
        assert_ne!(id, new_id);
        assert!(!replies.append(id, SCRIPT[2]));
        assert!(!replies.finish(id, Phase::Completed));
        assert!(replies.append(new_id, SCRIPT[0]));
        assert!(replies.finish(new_id, Phase::Completed));
        assert_eq!(
            events
                .into_iter()
                .filter(|e| e.kind == UpdateKind::Terminal)
                .count(),
            1
        );
    }
}

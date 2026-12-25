use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{BaseFills, Board, Entry, Job, Plan, RouterInputs, added_length, settle, vias_in};
use crate::core::job::{Checkpoint, Stop};

type Score = (usize, Reverse<usize>, usize, i64);

pub(in crate::core) struct Checked {
    pub(in crate::core) open: usize,
    pub(in crate::core) pairs: usize,
    pub(in crate::core) log: Vec<Entry>,
    pub(in crate::core) tried: BTreeSet<i32>,
}

impl Checked {
    fn score(&self) -> Score {
        let changes: Vec<_> = self.log.iter().flat_map(|entry| entry.changes.iter().cloned()).collect();
        (self.open, Reverse(self.pairs), vias_in(&self.log), added_length(&changes))
    }
}

pub(in crate::core) struct Checkpoints {
    pub(super) fills: BaseFills,
    pub(super) clean: Vec<Entry>,
    held: Option<Score>,
    pub(super) tried: BTreeSet<i32>,
    next: usize,
    last: Duration,
}

impl Default for Checkpoints {
    fn default() -> Self {
        Self { fills: BaseFills::default(), clean: Vec::new(), held: None, tried: BTreeSet::new(), next: 1, last: Duration::ZERO }
    }
}

fn routed(log: &[Entry]) -> usize {
    log.iter().map(|entry| entry.of.len()).sum()
}

impl Checkpoints {
    pub(in crate::core) fn offer(&mut self, plan: &Plan, board: &Board, inputs: &RouterInputs, checked: Checked, job: &Job) -> bool {
        let score = checked.score();
        if self.held.is_some_and(|held| held <= score) || crate::core::pcb_route_verify::high_voltage::check(plan, board, &checked.log, inputs, job).is_err() {
            return false;
        }
        if !self.publish(board, checked.log, job) {
            return false;
        }
        self.held = Some(score);
        job.reach(routed(&self.clean));
        self.tried.extend(checked.tried);
        true
    }

    pub(in crate::core) fn held_open(&self) -> Option<usize> {
        self.held.map(|(open, ..)| open)
    }

    fn gains(&self, log: &[Entry]) -> bool {
        if self.held.is_some() { routed(log) > routed(&self.clean) } else { log.len() > self.clean.len() }
    }

    fn publish(&mut self, board: &Board, checked: Vec<Entry>, job: &Job) -> bool {
        let changes: Vec<_> = checked.iter().flat_map(|entry| entry.changes.iter().cloned()).collect();
        let snapshot = Arc::new(Checkpoint {
            unfilled: false,
            clean_len: checked.len(),
            routed: routed(&checked),
            vias: vias_in(&checked),
            length_nm: added_length(&changes),
            elapsed_ms: job.elapsed().as_millis() as u64,
            changes: Arc::new(changes),
        });
        if !job.publish(snapshot.clone()) {
            return false;
        }
        job.keep_draft(board, &snapshot.changes, snapshot.routed);
        self.clean = checked;
        true
    }

    pub(super) fn consider(&mut self, plan: &Plan, board: &Board, inputs: &RouterInputs, log: &[Entry], job: &Job) {
        if plan.repair.is_some() || plan.connections.len() == 1 || job.cancelled() || !self.gains(log) {
            return;
        }
        let delay = if self.last.is_zero() { 2 } else { 10 };
        let timed = job.elapsed().saturating_sub(self.last) >= Duration::from_secs(delay);
        #[cfg(test)]
        let timed = timed && job.stop_at_checkpoint.is_none();
        if log.len() < self.next && !timed {
            return;
        }
        if log.len() >= self.next {
            self.next = self.next.saturating_mul(2).max(8);
        }
        let start = Instant::now();
        if self.fills.checkpoint_clean(plan, board, inputs, log, job) && job.stop() == Stop::Run {
            let mut checked = log.to_vec();
            let read = settle(plan, board, inputs, &mut checked, &mut BTreeMap::new(), job);
            if read.unjoined == 0 && read.dangling_removed == 0
                && crate::core::pcb_route_verify::high_voltage::check(plan, board, &checked, inputs, job).is_ok()
                && job.stop() == Stop::Run
            {
                self.publish(board, checked, job);
                #[cfg(test)]
                if job.stop_at_checkpoint == Some(log.len()) {
                    job.cancel();
                }
            }
        }
        job.note_check(start.elapsed());
        self.last = job.elapsed();
        self.fills.timing.checkpoint_s += start.elapsed().as_secs_f64();
    }
}

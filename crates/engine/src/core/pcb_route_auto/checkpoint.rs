use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{BaseFills, Board, Entry, Job, Plan, RouterInputs, added_length, settle, vias_in};
use crate::core::job::{Checkpoint, Stop};

pub(in crate::core) struct Checkpoints {
    pub(super) fills: BaseFills,
    pub(super) clean: Vec<Entry>,
    next: usize,
    last: Duration,
}

impl Default for Checkpoints {
    fn default() -> Self {
        Self { fills: BaseFills::default(), clean: Vec::new(), next: 1, last: Duration::ZERO }
    }
}

impl Checkpoints {
    pub(in crate::core) fn accept(&mut self, plan: &Plan, board: &Board, inputs: &RouterInputs, log: &[Entry], job: &Job) {
        if crate::core::pcb_route_verify::high_voltage::check(plan, board, log, inputs, job).is_ok() {
            self.publish(board, log.to_vec(), job);
        }
    }

    fn publish(&mut self, board: &Board, checked: Vec<Entry>, job: &Job) {
        let changes: Vec<_> = checked.iter().flat_map(|entry| entry.changes.iter().cloned()).collect();
        let snapshot = Arc::new(Checkpoint {
            unfilled: false,
            clean_len: checked.len(),
            routed: checked.iter().map(|entry| entry.of.len()).sum(),
            vias: vias_in(&checked),
            length_nm: added_length(&changes),
            elapsed_ms: job.elapsed().as_millis() as u64,
            changes: Arc::new(changes),
        });
        if job.publish(snapshot.clone()) {
            job.keep_draft(board, &snapshot.changes, snapshot.routed);
            self.clean = checked;
        }
    }

    pub(super) fn consider(&mut self, plan: &Plan, board: &Board, inputs: &RouterInputs, log: &[Entry], job: &Job) {
        if plan.repair.is_some() || plan.connections.len() == 1 || log.len() <= self.clean.len() || job.cancelled() {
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

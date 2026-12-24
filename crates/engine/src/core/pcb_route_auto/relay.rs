use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::{Board, Checkpoints, CommandError, Job, Laid, Limit, Phase, Plan, RouterInputs, Spec, lay};

pub(super) fn fits(plan: &Plan, laid: &Laid, slots: &BTreeSet<usize>) -> bool {
    !plan.pairs && !plan.shove && plan.repair.is_none() && slots.iter().all(|&slot| laid.log[slot].of.len() == 1)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn again(plan: &Plan, base_board: &Board, inputs: &RouterInputs, limits: &BTreeMap<usize, Limit>, mut laid: Laid, alone: Option<&BTreeSet<usize>>, first: usize, checkpoints: &mut Checkpoints, job: &Job, rules: &RefCell<Spec>) -> Result<Laid, CommandError> {
    let again = match alone {
        Some(slots) => {
            let again = slots.iter().map(|&slot| laid.log[slot].of[0]).min().unwrap_or(0);
            let mut slot = 0;
            laid.log.retain(|_| {
                slot += 1;
                !slots.contains(&(slot - 1))
            });
            again
        }
        None => {
            let again = laid.log[first..].iter().flat_map(|entry| entry.of.iter().copied()).min().unwrap_or(0);
            laid.log.truncate(first);
            again
        }
    };
    laid.failed.retain(|&index, _| index < again);
    laid.stages.retain(|&index, _| index < again);
    laid.necks.retain(|&index, _| index < again);
    let done = laid.log.iter().map(|entry| entry.of.len()).sum::<usize>() + laid.failed.len();
    job.begin_phase(Phase::RoutingAgain, plan.connections.len().saturating_sub(done));
    lay(plan, base_board, inputs, None, limits, Some(laid), checkpoints, job, rules)
}

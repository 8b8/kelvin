use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;

use super::super::CommandError;
use super::super::pcb_route_auto::Checkpoints;
use super::couples::{self, Couple};
use super::warm::Warm;
use super::{EFFORT, Recipe, Request, Tried, attempt};

const PUT_BACKS: usize = 2;

struct Clean {
    couples: Vec<usize>,
    warm: Warm,
}

pub(super) struct Hunt<'a> {
    request: &'a Request<'a>,
    starts: &'a BTreeMap<i32, V2>,
    all: Vec<Couple>,
    wanted: BTreeMap<[i32; 2], usize>,
    pub(super) kept: Vec<usize>,
    fewest: usize,
    cleared: bool,
    spent: usize,
}

impl<'a> Hunt<'a> {
    pub(super) fn of(request: &'a Request<'a>, starts: &'a BTreeMap<i32, V2>, all: Vec<Couple>) -> Hunt<'a> {
        let mut wanted = BTreeMap::new();
        all.iter().for_each(|couple| *wanted.entry(couple.nets).or_default() += 1);
        Hunt { request, starts, kept: (0..all.len()).collect(), all, wanted, fewest: usize::MAX, cleared: false, spent: 0 }
    }

    pub(super) fn is_over(&self, checkpoints: &Checkpoints) -> bool {
        self.spent > EFFORT || self.request.job.cancelled() || checkpoints.held_open() == Some(0)
    }

    pub(super) fn with(&mut self, recipe: Recipe, checkpoints: &mut Checkpoints) -> Result<bool, CommandError> {
        let before = self.fewest;
        let mut now = self.kept.clone();
        let (mut warm, mut least, mut clean, mut puts) = (None, usize::MAX, None, 0);
        while !self.request.job.cancelled() {
            let couples = self.laid(&now);
            let missing = self.missing(&now);
            let last = missing.is_empty() || puts == PUT_BACKS;
            let tried = attempt(self.request, recipe, self.starts, &couples, warm.take(), last, checkpoints)?;
            self.spent += tried.effort;
            let Tried { open, bad, stray, state: Some((finished, state)), .. } = tried else { break };
            self.all.iter_mut().for_each(|couple| couple.drop_stray(&stray));
            let bad: BTreeSet<usize> = bad.iter().map(|&couple| now[couple]).collect();
            if open == Some(0) {
                if last {
                    break;
                }
                puts += 1;
                least = usize::MAX;
                let found = couples::again(self.request, &finished, &self.laid(&now), &missing)?;
                clean = Some(Clean { couples: now.clone(), warm: state.clone() });
                if found.is_empty() {
                    (warm, puts) = (Some(state), PUT_BACKS);
                    continue;
                }
                now.extend(self.all.len()..self.all.len() + found.len());
                self.all.extend(found);
                warm = Some(state.without(&missing));
                continue;
            }
            if let Some(open) = open.filter(|&open| open < self.fewest) {
                self.fewest = open;
                self.kept.clone_from(&now);
            }
            if open.is_none() {
                self.kept.retain(|couple| !bad.contains(couple));
            }
            let stuck = bad.is_empty() && stray.is_empty();
            if stuck && clean.is_none() && !now.is_empty() && !std::mem::replace(&mut self.cleared, true) {
                now.clear();
                least = usize::MAX;
                continue;
            }
            if stuck || open.is_some_and(|open| open >= least) {
                let Some(Clean { couples, warm: state }) = clean.take() else { break };
                (now, warm, puts) = (couples, Some(state), PUT_BACKS);
                continue;
            }
            least = open.unwrap_or(least);
            let gone = bad.iter().flat_map(|&couple| self.all[couple].nets).collect();
            now.retain(|couple| !bad.contains(couple));
            warm = Some(state.without(&gone));
        }
        Ok(self.fewest < before)
    }

    pub(super) fn alone(&mut self, recipe: Recipe, checkpoints: &mut Checkpoints) -> Result<(), CommandError> {
        attempt(self.request, recipe, self.starts, &[], None, true, checkpoints).map(|_| ())
    }

    fn laid(&self, now: &[usize]) -> Vec<&Couple> {
        now.iter().map(|&couple| &self.all[couple]).collect()
    }

    fn missing(&self, now: &[usize]) -> BTreeSet<i32> {
        let laid: BTreeMap<[i32; 2], usize> = now.iter().fold(BTreeMap::new(), |mut laid, &couple| {
            *laid.entry(self.all[couple].nets).or_default() += 1;
            laid
        });
        self.wanted.iter().filter(|(nets, count)| laid.get(*nets).copied().unwrap_or(0) < **count).flat_map(|(nets, _)| *nets).collect()
    }
}

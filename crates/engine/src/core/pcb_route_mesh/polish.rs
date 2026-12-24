use super::lattice::Lattice;
use super::negotiate::Mesh;
use super::nets::{Net, Path};
use super::search::{DIAGONAL, STEP};
use super::web::Web;

const FIRM: u32 = 60_000;

pub(super) struct Change {
    pub(super) net: usize,
    pub(super) before: Vec<Path>,
    pub(super) after: Vec<Path>,
}

type Score = (usize, usize, u32);

impl Path {
    fn length(&self, lattice: &Lattice) -> u32 {
        self.nodes.windows(2).filter(|pair| !lattice.stacked(pair[0], pair[1])).map(|pair| {
            let ((_, ax, ay), (_, bx, by)) = (lattice.split(pair[0]), lattice.split(pair[1]));
            if ax != bx && ay != by { DIAGONAL } else { STEP }
        }).sum()
    }
}

impl Mesh<'_> {
    fn score(&self, net: &Net, paths: &[Path]) -> Score {
        let vias = paths.iter().map(|path| path.vias(self.lattice).count()).sum();
        let length = paths.iter().map(|path| path.length(self.lattice)).sum();
        (Web::of(net, self.lattice, paths).parts().len(), vias, length)
    }

    pub(super) fn vias(&self) -> usize {
        self.nets.iter().flat_map(|net| &net.paths).map(|path| path.vias(self.lattice).count()).sum()
    }

    fn better(&self, index: usize, scratch: &mut super::search::Scratch) -> Option<Vec<Path>> {
        let net = &self.nets[index];
        let mut best = net.paths.clone();
        let mut least = self.score(net, &best);
        let mut take = |tried: Vec<Path>, best: &mut Vec<Path>| {
            let score = self.score(net, &tried);
            if score < least {
                (*best, least) = (tried, score);
            }
        };
        take(self.connect(index, Vec::new(), FIRM, scratch).paths, &mut best);
        for path in net.paths.iter().filter(|path| net.paths.len() > 1 && path.vias(self.lattice).next().is_some()) {
            let mut rest = best.clone();
            rest.retain(|other| other.nodes != path.nodes);
            if rest.len() < best.len() {
                take(self.connect(index, rest, FIRM, scratch).paths, &mut best);
            }
        }
        (least < self.score(net, &net.paths)).then_some(best)
    }

    pub(super) fn polish(&mut self, via_cost: u32) -> Vec<Change> {
        let usual = std::mem::replace(&mut self.via_cost, via_cost);
        let grudges = std::mem::replace(&mut self.history, self.calm.clone());
        let mut queue: Vec<usize> = (0..self.nets.len()).filter(|&index| !self.nets[index].paths.is_empty()).collect();
        queue.sort_by_key(|&index| (std::cmp::Reverse(self.score(&self.nets[index], &self.nets[index].paths).1), index));
        let mut changes = Vec::new();
        while !queue.is_empty() && !self.job.cancelled() {
            let batch = self.batch(&mut queue, true, false);
            batch.iter().for_each(|&index| self.lift(index));
            let found = self.each(&batch, |mesh, index, scratch| mesh.better(index, scratch));
            for (index, paths) in batch.into_iter().zip(found) {
                let before = paths.map(|paths| std::mem::replace(&mut self.nets[index].paths, paths));
                self.place(index);
                if let Some(before) = before {
                    if self.is_sore(&self.nets[index]) {
                        self.set(index, &before);
                    } else {
                        changes.push(Change { net: index, before, after: self.nets[index].paths.clone() });
                    }
                }
            }
        }
        (self.via_cost, self.history) = (usual, grudges);
        changes
    }

    fn set(&mut self, index: usize, paths: &[Path]) {
        self.lift(index);
        self.nets[index].paths = paths.to_vec();
        self.place(index);
    }

    pub(super) fn revert(&mut self, undone: &[Change], kept: &mut Vec<Change>) {
        undone.iter().for_each(|change| self.set(change.net, &change.before));
        while let Some(at) = kept.iter().position(|change| self.is_sore(&self.nets[change.net])) {
            let change = kept.remove(at);
            self.set(change.net, &change.before);
        }
    }

    pub(super) fn apply(&mut self, changes: Vec<Change>) -> Vec<Change> {
        changes.into_iter().filter(|change| {
            self.set(change.net, &change.after);
            let sore = self.is_sore(&self.nets[change.net]);
            if sore {
                self.set(change.net, &change.before);
            }
            !sore
        }).collect()
    }
}

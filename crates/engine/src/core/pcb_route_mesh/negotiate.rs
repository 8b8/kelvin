use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Mutex;

use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};


use super::judge::{Scar, Verdict};
use super::halo::{Crowd, Reach, halo};
use super::lattice::Lattice;
use super::nets::{Net, Part, Path};
use super::search::{Bounds, Errand, Scratch, Terrain};
use super::style::{Gaps, Grade, Style};
use super::walls::{SHUT, Walls};

const LAST_PRESSURE: u32 = 30_000;
const GRUDGE: u32 = 60;
const GRUDGE_SHARE: u32 = 15;
const NEAR_WINDOW: i32 = 60;
const ROUNDS: usize = 60;
const STALE: usize = 8;
const BATCH: usize = 8;
const THREADS: usize = 16;
const APART: i32 = 12;
const LOOKAHEAD: usize = 64;
const NEARBY: i32 = 60;

pub(super) struct Joined {
    index: usize,
    pub(super) paths: Vec<Path>,
    lost: Vec<usize>,
}

pub(super) struct Mesh<'a> {
    pub(super) lattice: &'a Lattice,
    pub(super) styles: Vec<Style>,
    pub(super) walls: Vec<Walls>,
    pub(super) crowds: Vec<Crowd>,
    seen_as: Vec<[usize; 2]>,
    pub(super) reaches: Vec<Vec<Reach>>,
    pub(super) history: Vec<u16>,
    pub(super) calm: Vec<u16>,
    pub(super) layer_cost: Vec<u32>,
    pub(super) nets: Vec<Net>,
    pub(super) scratch: Vec<Mutex<Scratch>>,
    pub(super) via_cost: u32,
    pub(super) hole_to_hole: i32,
    pub(super) unreachable: BTreeSet<(usize, usize)>,
    workers: rayon::ThreadPool,
}

impl<'a> Mesh<'a> {
    pub(super) fn new(lattice: &'a Lattice, styles: Vec<Style>, walls: Vec<Walls>, nets: Vec<Net>, layer_cost: Vec<u32>, via_cost: u32, gaps: &Gaps) -> Mesh<'a> {
        let mut grades: Vec<Grade> = Vec::new();
        let seen_as = styles.iter().map(|style| [false, true].map(|thin| {
            let grade = style.grade(thin);
            grades.iter().position(|known| *known == grade).unwrap_or_else(|| {
                grades.push(grade);
                grades.len() - 1
            })
        })).collect();
        let reaches = styles.iter().map(|owner| grades.iter().map(|seen_by| Reach::between(seen_by, owner, gaps, lattice.pitch)).collect()).collect();
        let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get()).min(THREADS);
        let workers = rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("the search threads start");
        Mesh {
            crowds: grades.iter().map(|_| Crowd::empty(lattice)).collect(),
            seen_as,
            history: vec![0; lattice.nodes() + lattice.flat],
            calm: Vec::new(),
            scratch: (0..workers.current_num_threads()).map(|_| Mutex::new(Scratch::new(lattice))).collect(),
            unreachable: BTreeSet::new(),
            hole_to_hole: gaps.hole_to_hole,
            lattice, styles, walls, reaches, layer_cost, nets, via_cost, workers,
        }
    }

    pub(super) fn lift(&mut self, index: usize) {
        for (crowd, spans) in self.crowds.iter_mut().zip(std::mem::take(&mut self.nets[index].halo)) {
            crowd.take(self.lattice, &spans);
        }
    }

    pub(super) fn place(&mut self, index: usize) {
        let net = &mut self.nets[index];
        let pieces = net.pieces(self.lattice);
        net.halo = self.reaches[net.style].iter().map(|reach| halo(self.lattice, &pieces, reach)).collect();
        for (crowd, spans) in self.crowds.iter_mut().zip(&net.halo) {
            crowd.add(self.lattice, spans);
        }
    }

    pub(super) fn remove(&mut self, bad: &BTreeSet<(usize, usize)>) {
        let nets: BTreeSet<usize> = bad.iter().map(|&(net, _)| net).collect();
        for index in nets {
            self.lift(index);
            let mut slot = 0;
            self.nets[index].paths.retain(|_| {
                slot += 1;
                !bad.contains(&(index, slot - 1))
            });
            self.place(index);
        }
    }

    pub(super) fn forget(&mut self, bad: &BTreeSet<(usize, usize)>) {
        for (index, net) in self.nets.iter_mut().enumerate() {
            let mut slot = 0;
            net.paths.retain(|_| {
                slot += 1;
                !bad.contains(&(index, slot - 1))
            });
        }
    }

    pub(super) fn learn(&mut self, verdict: Verdict) {
        self.remove(&verdict.bad);
        verdict.scars.iter().for_each(|scar| self.scar(scar));
        for (code, layer, at) in verdict.detached {
            if let Some(net) = self.nets.iter_mut().find(|net| net.code == code) {
                net.detached.push((layer, at));
            }
        }
    }

    pub(super) fn effort(&self) -> usize {
        self.scratch.iter().map(|scratch| scratch.lock().expect("no search runs").expanded).sum()
    }

    pub(super) fn closest(&self, but: i32, layers: Range<usize>, (cx, cy): (i32, i32)) -> Option<(usize, usize)> {
        let nets = self.nets.iter().enumerate().filter(|(_, net)| net.code != but);
        let nodes = nets.flat_map(|(index, net)| net.paths.iter().enumerate().flat_map(move |(slot, path)| path.nodes.iter().map(move |&node| (node, index, slot))));
        let away = nodes.filter_map(|(node, index, slot)| {
            let (layer, x, y) = self.lattice.split(node);
            layers.contains(&layer).then(|| ((x - cx).pow(2) + (y - cy).pow(2), index, slot))
        });
        away.min().filter(|&(away, ..)| away <= NEARBY.pow(2)).map(|(_, index, slot)| (index, slot))
    }

    pub(super) fn passing(&self, but: i32, layers: Range<usize>, (cx, cy): (i32, i32), reach: i32) -> Vec<(usize, usize)> {
        let near = |node: u32| {
            let (layer, x, y) = self.lattice.split(node);
            layers.contains(&layer) && (x - cx).pow(2) + (y - cy).pow(2) <= reach * reach
        };
        let others = self.nets.iter().enumerate().filter(|(_, net)| net.code != but);
        others.flat_map(|(index, net)| net.paths.iter().enumerate().filter(|(_, path)| path.nodes.iter().any(|&node| near(node)) || path.vias(self.lattice).any(|(x, y)| (x - cx).pow(2) + (y - cy).pow(2) <= reach * reach)).map(move |(slot, _)| (index, slot))).collect()
    }

    fn clashes(&self, net: &Net, path: &Path) -> Vec<usize> {
        let [wide, thin] = self.seen_by(net.style);
        let flat = path.nodes.iter().zip(&path.thin).filter(|&(&node, &narrow)| if narrow { thin[node as usize] > 1 } else { wide[node as usize] > 1 }).map(|(&node, _)| node as usize);
        let vias = path.holes(self.lattice).map(|((x, y), small)| (self.lattice.nodes() + self.lattice.spot(x, y), if small { thin } else { wide })).filter(|&(at, crowd)| crowd[at] > 1).map(|(at, _)| at);
        let stubs = path.stubs.iter().map(|&stub| &net.stubs[stub]).flat_map(|stub| {
            let crowd = if stub.thin { thin } else { wide };
            stub.beside.iter().filter(|&&[a, b]| crowd[a as usize].min(crowd[b as usize]) > 1).flat_map(|pair| pair.map(|node| node as usize))
        });
        flat.chain(vias).chain(stubs).collect()
    }

    fn seen_by(&self, style: usize) -> [&[u8]; 2] {
        self.seen_as[style].map(|grade| self.crowds[grade].counts())
    }

    pub(super) fn connect(&self, index: usize, mut paths: Vec<Path>, present: u32, scratch: &mut Scratch) -> Joined {
        let net = &self.nets[index];
        let mut lost: Vec<usize> = Vec::new();
        loop {
            let (parts, roots) = net.parts(self.lattice, &paths);
            let reachable = |part: &&Part| !lost.contains(&part.root) && !self.unreachable.contains(&(index, part.root));
            let source = parts.iter().filter(reachable).min_by_key(|part| (part.grounded, part.nodes.len(), part.root)).filter(|_| parts.len() > 1);
            let Some(source) = source else {
                return Joined { index, paths, lost };
            };
            match self.leg(net, &paths, source, &parts, &roots, present, scratch) {
                Some(path) => paths.push(path),
                None => lost.push(source.root),
            }
        }
    }

    fn leg(&self, net: &Net, paths: &[Path], source: &Part, parts: &[Part], roots: &[usize], present: u32, scratch: &mut Scratch) -> Option<Path> {
        let lattice = self.lattice;
        let others: Vec<&Part> = parts.iter().filter(|part| part.root != source.root).collect();
        let goals: Vec<u32> = others.iter().flat_map(|part| part.nodes.iter().copied()).collect();
        let nearest = others.iter().min_by_key(|part| (part.bounds.apart(source.bounds), part.root))?.bounds;
        let grounded = others.iter().any(|part| part.grounded);
        let mut sources: Vec<(u32, u32)> = source.nodes.iter().map(|&node| (node, 0)).collect();
        if source.grounded && let Some(cover) = &net.cover {
            sources.extend(cover.nodes(lattice, |group| roots[group] == source.root).map(|node| (node, 0)));
        }
        let pool: Vec<u32> = net.cover.as_ref().filter(|_| grounded).map(|cover| cover.nodes(lattice, |group| others.iter().any(|part| part.root == roots[group])).collect()).unwrap_or_default();
        let lands = |node: u32| {
            grounded && net.cover.as_ref().and_then(|cover| cover.group(lattice, node)).is_some_and(|group| {
                let root = roots[group];
                root != source.root && others.iter().any(|part| part.root == root)
            })
        };
        let style = &self.styles[net.style];
        let vias: Vec<(i32, i32)> = paths.iter().flat_map(|path| path.vias(lattice)).collect();
        let apart = (i64::from(style.via.1 + self.hole_to_hole) / i64::from(lattice.pitch) + 1).pow(2);
        let via_clear = |x: i32, y: i32| vias.iter().all(|&(vx, vy)| i64::from(x - vx).pow(2) + i64::from(y - vy).pow(2) >= apart);
        let terrain = Terrain {
            lattice,
            walls: &self.walls[net.style],
            crowd: self.seen_by(net.style),
            history: &self.history,
            layer_cost: &self.layer_cost,
            allowed: net.allowed,
            net: u16::try_from(net.code).unwrap_or(SHUT),
            present,
            via_cost: self.via_cost,
            haste: super::knob("HASTE", 0),
        };
        let ways = |stubs: &mut dyn Iterator<Item = usize>| {
            let mut ways: FxHashMap<u32, (u32, usize)> = FxHashMap::default();
            for stub in stubs {
                let way = (terrain.through(&net.stubs[stub]), stub);
                ways.entry(net.stubs[stub].node).and_modify(|known| *known = way.min(*known)).or_insert(way);
            }
            ways
        };
        let out = ways(&mut source.stubs.iter().copied());
        let into = ways(&mut others.iter().flat_map(|part| part.stubs.iter().copied()));
        let plain = [sources.iter().map(|&(node, _)| node).collect::<FxHashSet<u32>>(), goals.iter().copied().collect()];
        let mut exits: Vec<(u32, u32)> = out.iter().map(|(&node, &(cost, _))| (node, cost)).collect();
        exits.sort_unstable();
        sources.extend(exits);
        let doors: FxHashMap<u32, u32> = into.iter().map(|(&node, &(cost, _))| (node, cost)).collect();
        let both = source.bounds.with(nearest);
        let whole = Bounds { low: (0, 0), high: (lattice.nx as i32 - 1, lattice.ny as i32 - 1) };
        let windows = [both.grown(NEAR_WINDOW.max(both.span() / 3)), both.grown((4 * NEAR_WINDOW).max(both.span())), whole];
        windows.into_iter().map(|window| window.within(lattice)).find_map(|window| {
            let errand = Errand { sources: &sources, goals: &goals, doors: &doors, pool: &pool, window, lands: &lands, via_clear: &via_clear };
            scratch.find(&terrain, &errand)
        }).map(|nodes| {
            let (first, last) = (nodes[0], nodes[nodes.len() - 1]);
            let start = out.get(&first).filter(|_| !plain[0].contains(&first));
            let end = into.get(&last).filter(|_| !plain[1].contains(&last) && !lands(last));
            (start.into_iter().chain(end).map(|&(_, stub)| stub).collect::<Vec<usize>>(), nodes)
        }).filter(|(stubs, nodes)| nodes.len() > 1 || !stubs.is_empty()).map(|(stubs, nodes)| {
            let mut path = Path { stubs, thin: nodes.iter().map(|&node| terrain.narrows(node)).collect(), small: Vec::new(), nodes };
            path.small = path.vias(lattice).map(|(x, y)| terrain.hole(lattice.spot(x, y)).is_some_and(|(_, small)| small)).collect();
            path
        })
    }

    pub(super) fn is_sore(&self, net: &Net) -> bool {
        net.paths.iter().any(|path| !self.clashes(net, path).is_empty())
    }

    fn lift_sore(&mut self, index: usize, grudge: u16) {
        let net = &self.nets[index];
        let clashes: Vec<Vec<usize>> = net.paths.iter().map(|path| self.clashes(net, path)).collect();
        for &at in clashes.iter().flatten() {
            self.history[at] = self.history[at].saturating_add(grudge);
        }
        self.lift(index);
        let mut clashes = clashes.into_iter();
        self.nets[index].paths.retain(|_| clashes.next().is_some_and(|clashes| clashes.is_empty()));
    }

    pub(super) fn batch(&self, queue: &mut Vec<usize>, spread: bool, sore: bool) -> Vec<usize> {
        let mut batch = Vec::new();
        let mut taken: Vec<Bounds> = Vec::new();
        let mut later = Vec::new();
        for (at, &index) in queue.iter().enumerate() {
            if batch.len() == BATCH || later.len() == LOOKAHEAD {
                later.extend_from_slice(&queue[at..]);
                break;
            }
            let net = &self.nets[index];
            if sore && !self.is_sore(net) {
                continue;
            }
            let Some(bounds) = net.bounds(self.lattice) else { continue };
            let bounds = net.paths.iter().map(|path| path.bounds(self.lattice)).fold(bounds, Bounds::with).grown(APART);
            if spread && taken.iter().any(|taken| taken.meets(bounds)) {
                later.push(index);
                continue;
            }
            taken.push(bounds);
            batch.push(index);
        }
        *queue = later;
        batch
    }

    pub(super) fn each<T: Send>(&self, batch: &[usize], run: impl Fn(&Self, usize, &mut Scratch) -> T + Sync) -> Vec<T> {
        self.workers.install(|| batch.par_iter().map(|&index| {
            let mut scratch = self.scratch[rayon::current_thread_index().unwrap_or(0)].lock().expect("one search per thread");
            run(self, index, &mut scratch)
        }).collect())
    }

    fn reroute(&mut self, batch: Vec<usize>, present: u32) {
        let joined = self.each(&batch, |mesh, index, scratch| mesh.connect(index, mesh.nets[index].paths.clone(), present, scratch));
        for Joined { index, paths, lost } in joined {
            self.unreachable.extend(lost.into_iter().map(|root| (index, root)));
            self.nets[index].paths = paths;
            self.place(index);
        }
    }

    pub(super) fn open(&self) -> usize {
        self.nets.iter().map(|net| net.parts(self.lattice, &net.paths).0.len().saturating_sub(1)).sum()
    }

    pub(super) fn conflicts(&self) -> usize {
        self.nets.iter().map(|net| net.paths.iter().filter(|path| !self.clashes(net, path).is_empty()).count()).sum()
    }

    fn broken(&self, order: &[usize]) -> Vec<usize> {
        order.iter().copied().filter(|&index| self.nets[index].parts(self.lattice, &self.nets[index].paths).0.len() > 1).collect()
    }

    pub(super) fn negotiate(&mut self, order: &[usize], first: bool, mut present: u32, stopped: &dyn Fn() -> bool) -> usize {
        let mut best: Option<(usize, usize, Vec<Vec<Path>>)> = None;
        for round in 0..ROUNDS {
            let mut moved = 0;
            let (clock, mut batches) = (std::time::Instant::now(), 0);
            let grudge = u16::try_from(GRUDGE + present * GRUDGE_SHARE / 100).unwrap_or(u16::MAX);
            let mut queue = if round == 0 && !first { self.broken(order) } else { order.to_vec() };
            while !queue.is_empty() && !stopped() {
                let batch = self.batch(&mut queue, round > 0 || !first, round > 0);
                moved += batch.len();
                batches += 1;
                batch.iter().for_each(|&index| self.lift_sore(index, grudge));
                self.reroute(batch, present);
            }
            let left = self.conflicts();
            eprintln!("MESH round {round} moved {moved} in {batches} {:.1} s conflicts {left} present {present} expanded {} back {}", clock.elapsed().as_secs_f64(), self.scratch.iter().map(|scratch| scratch.lock().unwrap().expanded).sum::<usize>(), self.scratch.iter().map(|scratch| scratch.lock().unwrap().behind).sum::<usize>());
            if best.as_ref().is_none_or(|(count, ..)| left < *count) {
                best = Some((left, round, self.nets.iter().map(|net| net.paths.clone()).collect()));
            }
            if left == 0 || stopped() || best.as_ref().is_some_and(|&(_, at, _)| round > at + STALE) {
                break;
            }
            present = (present * 3 / 2).min(LAST_PRESSURE);
        }
        let Some((left, _, paths)) = best else { return 0 };
        if left != self.conflicts() {
            for (index, paths) in paths.into_iter().enumerate() {
                self.lift(index);
                self.nets[index].paths = paths;
                self.place(index);
            }
        }
        left
    }

    pub(super) fn prune(&mut self) -> usize {
        let mut dropped = 0;
        loop {
            let mut worst: Option<(usize, usize, usize)> = None;
            for (index, net) in self.nets.iter().enumerate() {
                for (slot, path) in net.paths.iter().enumerate() {
                    let clashes = self.clashes(net, path).len();
                    if clashes > worst.map_or(0, |(most, ..)| most) {
                        worst = Some((clashes, index, slot));
                    }
                }
            }
            let Some((_, index, slot)) = worst else { return dropped };
            self.lift(index);
            self.nets[index].paths.remove(slot);
            self.place(index);
            dropped += 1;
        }
    }

    pub(super) fn scar(&mut self, Scar { layers, at: (x, y), reach, depth }: &Scar) {
        for layer in layers.clone() {
            for dy in -reach..=*reach {
                for dx in -reach..=*reach {
                    if dx * dx + dy * dy <= reach * reach && self.lattice.holds(x + dx, y + dy) {
                        let at = layer * self.lattice.flat + self.lattice.spot(x + dx, y + dy);
                        self.history[at] = self.history[at].saturating_add(*depth);
                        self.calm[at] = self.calm[at].saturating_add(*depth);
                    }
                }
            }
        }
    }
}

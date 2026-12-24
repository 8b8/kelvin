use std::collections::{BTreeMap, HashSet};

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::drc::describe::track_length;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::{BoardTrack, Track};

use super::super::pcb_escape::problem::apart;
use super::super::pcb_route_spec::Spec;
use super::room::{Piece, Room};

/// Parts of a straight track at which a shortcut may begin.
const PARTS: usize = 8;
const LEAST: f64 = 1_000.0;
const CHOICES: usize = 8;
/// The cosine of the sharpest corner that a shortcut makes.
const SQUARE: f64 = -0.01;

/// Joined tracks of one net on one layer, with nothing else at the joints.
struct Run {
    tracks: Vec<Track>,
    points: Vec<V2>,
}

/// A shorter way between two points of a run.
pub(super) struct Shortcut {
    pub(super) saved: f64,
    pub(super) replaced: Vec<Track>,
    pub(super) line: Vec<V2>,
}

fn key(at: V2) -> (i32, i32) {
    (at.x, at.y)
}

fn runs(board: &Board, net: i32, measured: Option<&HashSet<Kiid>>) -> Vec<Run> {
    let mut tracks = Vec::new();
    let mut joints: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    let mut closed = HashSet::new();
    for item in board.tracks.iter().filter(|item| item.net() == net) {
        match item {
            BoardTrack::Track(track) if !track.locked && measured.is_none_or(|measured| measured.contains(&track.uuid)) => {
                [track.start, track.end].iter().for_each(|&end| joints.entry(key(end)).or_default().push(tracks.len()));
                tracks.push(track.clone());
            }
            BoardTrack::Track(track) => closed.extend([key(track.start), key(track.end)]),
            BoardTrack::Via(via) => {
                closed.insert(key(via.pos));
            }
        }
    }
    let next = |at: V2, from: usize| match joints[&key(at)][..] {
        [a, b] if !closed.contains(&key(at)) && a != b => Some(if a == from { b } else { a }).filter(|&other| tracks[other].layer == tracks[from].layer && tracks[other].width == tracks[from].width),
        _ => None,
    };
    let mut taken = vec![false; tracks.len()];
    let mut found = Vec::new();
    for (first, track) in tracks.iter().enumerate() {
        let open = [track.start, track.end].into_iter().find(|&end| next(end, first).is_none());
        let Some(start) = open.filter(|_| !taken[first]) else { continue };
        let mut run = Run { tracks: Vec::new(), points: vec![start] };
        let mut at = Some((start, first));
        while let Some((from, index)) = at {
            taken[index] = true;
            let to = if tracks[index].start == from { tracks[index].end } else { tracks[index].start };
            run.tracks.push(tracks[index].clone());
            run.points.push(to);
            at = next(to, index).filter(|&other| !taken[other]).map(|other| (to, other));
        }
        found.push(run);
    }
    found
}

/// The two ways of one straight and one diagonal track between two points.
fn ways(a: V2, b: V2) -> [Vec<V2>; 2] {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let slant = dx.abs().min(dy.abs());
    let diagonal = V2::new(slant * dx.signum(), slant * dy.signum());
    [V2::new(a.x + diagonal.x, a.y + diagonal.y), V2::new(b.x - diagonal.x, b.y - diagonal.y)].map(|corner| {
        let mut line = vec![a, corner, b];
        line.dedup();
        line
    })
}

fn toward(a: V2, b: V2) -> (f64, f64) {
    let long = apart(a, b).max(1.0);
    (f64::from(b.x - a.x) / long, f64::from(b.y - a.y) / long)
}

fn blunt(line: &[V2]) -> bool {
    line.windows(3).all(|at| {
        let (into, out) = (toward(at[0], at[1]), toward(at[1], at[2]));
        into.0 * out.0 + into.1 * out.1 > SQUARE
    })
}

/// A point of a run: the track it is on, how far along it, and how far from the start of the run.
struct Stop {
    track: usize,
    part: usize,
    at: V2,
    far: f64,
}

impl Run {
    fn stops(&self) -> Vec<Stop> {
        let mut stops = Vec::new();
        let mut far = 0.0;
        for (index, track) in self.tracks.iter().enumerate() {
            let (a, b) = (self.points[index], self.points[index + 1]);
            let long = track_length(track);
            let parts = if track.mid.is_some() { 1 } else { PARTS.min((long / f64::from(track.width)) as usize).max(1) };
            stops.extend((0..parts).map(|part| {
                let share = part as f64 / parts as f64;
                let at = V2::new(a.x + (f64::from(b.x - a.x) * share).round() as i32, a.y + (f64::from(b.y - a.y) * share).round() as i32);
                Stop { track: index, part, at, far: far + long * share }
            }));
            far += long;
        }
        stops.push(Stop { track: self.tracks.len(), part: 0, at: self.points[self.tracks.len()], far });
        stops
    }

    fn between(&self, from: &Stop, to: &Stop) -> impl Iterator<Item = Shortcut> + '_ {
        let last = to.track + usize::from(to.part > 0);
        let head = (from.part > 0).then(|| self.points[from.track]);
        let tail = (to.part > 0).then(|| self.points[last]);
        let (first, old) = (from.track, to.far - from.far);
        let lines = if to.track > from.track { Vec::from(ways(from.at, to.at)) } else { Vec::new() };
        lines.into_iter().filter_map(move |way| {
            let saved = old - way.windows(2).map(|pair| apart(pair[0], pair[1])).sum::<f64>();
            let line: Vec<V2> = head.into_iter().chain(way).chain(tail).collect();
            (saved > LEAST && blunt(&line)).then(|| Shortcut { saved, replaced: self.tracks[first..last].to_vec(), line })
        })
    }
}

/// The shortcuts in the tracks of a net that have room: first those that save `excess` or a little more, then those that save most.
pub(super) fn best(board: &Board, room: &Room, spec: &mut Spec, layers: &[PcbLayerId], net: i32, measured: Option<&HashSet<Kiid>>, excess: f64) -> Vec<Shortcut> {
    let mut found: Vec<Shortcut> = Vec::new();
    for run in runs(board, net, measured) {
        let stops = run.stops();
        for (index, from) in stops.iter().enumerate() {
            stops[index + 1..].iter().for_each(|to| found.extend(run.between(from, to)));
        }
    }
    found.sort_by(|a, b| (a.saved < excess).cmp(&(b.saved < excess)).then(if a.saved < excess { b.saved.total_cmp(&a.saved) } else { a.saved.total_cmp(&b.saved) }));
    let mut fits = |shortcut: &Shortcut| {
        let track = &shortcut.replaced[0];
        let Some(layer) = layers.iter().position(|&layer| layer == track.layer) else { return false };
        shortcut.line.windows(2).all(|pair| {
            let piece = Piece { layer, a: pair[0], b: pair[1], radius: track.width / 2 };
            let gaps: BTreeMap<i32, i32> = room.beside(&piece).into_iter().map(|other| (other, if other > 0 { spec.sizes(other, track.layer, pair[0]).clearance } else { 0 })).collect();
            let own = spec.sizes(net, track.layer, pair[0]).clearance;
            room.clear(&piece, |other| (other != net).then(|| gaps[&other].max(own)), &[])
        })
    };
    found.into_iter().filter(|shortcut| fits(shortcut)).take(CHOICES).collect()
}

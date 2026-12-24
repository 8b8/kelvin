use std::collections::BTreeMap;

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::layer::{B_CU, F_CU};
use crate::pcb::track::{BoardTrack, Track, Via};
use crate::router::pns_kicad_iface::BoardChange;

use super::super::pcb_route_auto::{Connection, Entry};
use super::super::pcb_route_limits::CopperIds;
use super::negotiate::Mesh;
use super::nets::{Net, Path};
use super::walls::OPEN;

fn track(net: &Net, mesh: &Mesh<'_>, layer: usize, start: V2, end: V2, narrow: bool) -> BoardTrack {
    let style = &mesh.styles[net.style];
    let width = if narrow { style.neck[layer] } else { style.width[layer] };
    BoardTrack::Track(Track { start, mid: None, end, width, layer: mesh.lattice.layers[layer], has_solder_mask: false, local_solder_mask_margin: None, net: net.code, locked: false, uuid: Kiid::NIL })
}

fn through(at: V2, net: i32, diameter: i32, drill: i32) -> BoardTrack {
    let mut via = Via { pos: at, net, ..Via::new() };
    via.padstack.copper_layer_mut(F_CU).shape.size = V2::new(diameter, diameter);
    via.padstack.drill.start = F_CU;
    via.padstack.drill.end = B_CU;
    via.padstack.drill.size = V2::new(drill, drill);
    BoardTrack::Via(via)
}

fn copper(mesh: &Mesh<'_>, net: &Net, path: &Path) -> Vec<BoardTrack> {
    let lattice = mesh.lattice;
    let walls = &mesh.walls[net.style];
    let narrow = |layer: usize, (x, y): (i32, i32)| {
        let wall = walls.track[lattice.node(layer, x, y) as usize];
        wall != OPEN && i32::from(wall) != net.code
    };
    let mut items = Vec::new();
    for (layer, a, b) in path.runs(lattice) {
        let step = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let count = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        let spot = |along: i32| (a.0 + along * step.0, a.1 + along * step.1);
        let thin = |along: i32| narrow(layer, spot(along)) || narrow(layer, spot(along + 1));
        let mut from = 0;
        for along in 1..=count {
            if along == count || thin(along) != thin(from) {
                let (start, end) = (spot(from), spot(along));
                items.push(track(net, mesh, layer, lattice.place(start.0, start.1), lattice.place(end.0, end.1), thin(from)));
                from = along;
            }
        }
    }
    let style = &mesh.styles[net.style];
    items.extend(path.vias(lattice).map(|(x, y)| through(lattice.place(x, y), net.code, style.via, style.drill)));
    items
}

pub(super) struct Laid {
    pub(super) net: usize,
    pub(super) path: usize,
    pub(super) changes: Vec<BoardChange>,
}

pub(super) fn lay(mesh: &Mesh<'_>, board: &Board) -> Vec<Laid> {
    let mut ids = CopperIds::new(board, []);
    let mut laid = Vec::new();
    for (index, net) in mesh.nets.iter().enumerate() {
        for (slot, path) in net.paths.iter().enumerate() {
            let changes = copper(mesh, net, path)
                .into_iter()
                .map(|mut item| {
                    ids.assign(&mut item);
                    BoardChange::Add { item, group: None }
                })
                .collect();
            laid.push(Laid { net: index, path: slot, changes });
        }
    }
    laid
}

fn claim(path: usize, wants: &[Vec<usize>], seen: &mut [bool], owner: &mut BTreeMap<usize, usize>) -> bool {
    for &connection in &wants[path] {
        if std::mem::replace(&mut seen[connection], true) {
            continue;
        }
        let free = match owner.get(&connection).copied() {
            None => true,
            Some(other) => claim(other, wants, seen, owner),
        };
        if free {
            owner.insert(connection, path);
            return true;
        }
    }
    false
}

fn assigned(mesh: &Mesh<'_>, net: &Net, connections: &[(usize, &Connection)]) -> Vec<Vec<usize>> {
    let group = |item: ItemRef| match item {
        ItemRef::Zone(zone) => net.zones.get(&zone).copied(),
        _ => net.terminals.iter().find(|terminal| terminal.item == item).map(|terminal| terminal.group),
    };
    let ends: Vec<Option<(usize, usize)>> = connections.iter().map(|(_, c)| group(c.source).zip(group(c.target))).collect();
    let whole = net.links(mesh.lattice, None);
    let joined: Vec<bool> = ends.iter().map(|ends| ends.is_some_and(|(a, b)| whole[a] == whole[b])).collect();
    let wants: Vec<Vec<usize>> = (0..net.paths.len())
        .map(|path| {
            let links = net.links(mesh.lattice, Some(path));
            (0..ends.len()).filter(|&at| joined[at] && ends[at].is_some_and(|(a, b)| links[a] != links[b])).collect()
        })
        .collect();
    let mut owner = BTreeMap::new();
    for path in 0..net.paths.len() {
        claim(path, &wants, &mut vec![false; ends.len()], &mut owner);
    }
    let mut of = vec![Vec::new(); net.paths.len()];
    for at in (0..ends.len()).filter(|&at| joined[at]) {
        if let Some(path) = owner.get(&at).copied().or_else(|| wants.iter().position(|wants| wants.contains(&at))) {
            of[path].push(connections[at].0);
        }
    }
    of
}

pub(super) fn entries(mesh: &Mesh<'_>, board: &Board, connections: &[Connection]) -> Vec<Entry> {
    let mut by_net: BTreeMap<i32, Vec<(usize, &Connection)>> = BTreeMap::new();
    for (index, connection) in connections.iter().enumerate() {
        by_net.entry(connection.net).or_default().push((index, connection));
    }
    let of: Vec<Vec<Vec<usize>>> = mesh.nets.iter().map(|net| assigned(mesh, net, by_net.get(&net.code).map_or(&[], Vec::as_slice))).collect();
    lay(mesh, board).into_iter().map(|laid| Entry { of: of[laid.net][laid.path].clone(), changes: laid.changes, narrowed: None }).collect()
}

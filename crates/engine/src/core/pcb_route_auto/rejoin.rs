use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{CommandError, Connection, Entry, FieldStats, Job, Layers, Plan, PnsMode, RouterInputs, Spec, Worlds, layers_of, try_connection};
use crate::core::pcb_route_limits::{CopperIds, ViaBan, apart, replaced, written};
use crate::kiid::Kiid;
use crate::core::pcb_route_verify::board_with;
use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::{Item, ItemRef};
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::connectivity::items::ZoneLayer;
use crate::pcb::layer::{B_CU, F_CU, PcbLayerId};
use crate::pcb::track::{BoardTrack, Via};
use crate::router::pns_kicad_iface::{BoardChange, net_handle};

const NEAR_STEP: i32 = 100_000;
const NEAR_REACH: i32 = 8_000_000;
const FAR_STEP: i32 = 400_000;
const FAR_SITES: i64 = 250_000;
const MARGIN: i32 = 20_000;
const RING: [(f64, f64); 8] = [(1.0, 0.0), (0.7071, 0.7071), (0.0, 1.0), (-0.7071, 0.7071), (-1.0, 0.0), (-0.7071, -0.7071), (0.0, -1.0), (0.7071, -0.7071)];

struct Island {
    layer: PcbLayerId,
    fill: Arc<ZoneLayer>,
}

struct Cluster {
    pads: Vec<V2>,
    anchors: Vec<(ItemRef, V2)>,
    islands: Vec<Island>,
    size: usize,
}

fn clusters(board: &Board, data: &ConnectivityData, net: i32) -> Vec<Cluster> {
    let items = &data.algo.list.items;
    data.algo
        .ratsnest_clusters
        .iter()
        .filter(|cluster| cluster.origin_net() == net)
        .map(|cluster| {
            let mut found = Cluster { pads: Vec::new(), anchors: Vec::new(), islands: Vec::new(), size: cluster.size() };
            for &id in cluster.items() {
                let item = &items[id];
                if !item.valid() {
                    continue;
                }
                if let Some(fill) = &item.zone {
                    found.islands.push(Island { layer: item.board_layer(), fill: fill.clone() });
                    continue;
                }
                match board.item(item.parent) {
                    Item::Pad(pad) => {
                        found.pads.push(pad.pos);
                        found.anchors.push((item.parent, pad.pos));
                    }
                    Item::Via(via) => found.anchors.push((item.parent, via.pos)),
                    _ => {}
                }
            }
            found.anchors.sort_by_key(|&(_, at)| (at.x, at.y));
            found
        })
        .filter(|cluster| !cluster.pads.is_empty())
        .collect()
}

fn inside(fill: &ZoneLayer, at: V2, radius: i32) -> bool {
    fill.contains_point(at)
        && RING.iter().all(|&(dx, dy)| fill.contains_point(V2::new(at.x + (dx * f64::from(radius)).round() as i32, at.y + (dy * f64::from(radius)).round() as i32)))
}

fn sites(orphan: &Cluster, main: &Cluster) -> Vec<(i64, V2)> {
    let mut found = Vec::new();
    let steps = NEAR_REACH / NEAR_STEP;
    for &pad in &orphan.pads {
        for dx in -steps..=steps {
            for dy in -steps..=steps {
                let at = V2::new(pad.x + dx * NEAR_STEP, pad.y + dy * NEAR_STEP);
                found.push((apart(at, pad) as i64, at));
            }
        }
    }
    for low in &orphan.islands {
        for high in main.islands.iter().filter(|high| high.layer != low.layer) {
            let (a, b) = (low.fill.outline().bbox(0), high.fill.outline().bbox(0));
            let (left, right) = (a.x().max(b.x()), a.right().min(b.right()));
            let (top, bottom) = (a.y().max(b.y()), a.bottom().min(b.bottom()));
            if left > right || top > bottom {
                continue;
            }
            let count = (i64::from(right - left) / i64::from(FAR_STEP) + 1) * (i64::from(bottom - top) / i64::from(FAR_STEP) + 1);
            if count > FAR_SITES {
                continue;
            }
            for x in (left..=right).step_by(FAR_STEP as usize) {
                for y in (top..=bottom).step_by(FAR_STEP as usize) {
                    let at = V2::new(x, y);
                    let near = orphan.pads.iter().map(|&pad| apart(at, pad) as i64).min().unwrap_or(0);
                    found.push((near + i64::from(NEAR_REACH), at));
                }
            }
        }
    }
    found.sort_unstable_by_key(|&(cost, at)| (cost, at.x, at.y));
    found
}

fn through(at: V2, net: i32, diameter: i32, drill: i32) -> Via {
    let mut via = Via { pos: at, net, ..Via::new() };
    via.padstack.copper_layer_mut(F_CU).shape.size = V2::new(diameter, diameter);
    via.padstack.drill.start = F_CU;
    via.padstack.drill.end = B_CU;
    via.padstack.drill.size = V2::new(drill, drill);
    via
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stitch(plan: &Plan, base: &Board, inputs: &RouterInputs, log: &[Entry], filled: &Board, nets: &[i32], rules: &RefCell<Spec>, job: &Job) -> Result<Option<Entry>, CommandError> {
    if !plan.vias {
        return Ok(None);
    }
    let data = ConnectivityData::build(&mut filled.clone());
    let board = board_with(base, log);
    let mut tool = inputs.build(&plan.world_board(&board))?;
    tool.use_command_settings();
    let gap = tool.hole_to_hole_min();
    let mut placed: Vec<BoardChange> = Vec::new();
    let mut ids = CopperIds::new(&board, log.iter().flat_map(|entry| &entry.changes));
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wanted: Vec<Connection> = Vec::new();
    for &net in nets {
        let mut found = clusters(filled, &data, net);
        found.sort_by_key(|cluster| std::cmp::Reverse((cluster.pads.len(), cluster.size)));
        let Some((main, orphans)) = found.split_first() else { continue };
        for orphan in orphans {
            if job.cancelled() {
                return Ok(None);
            }
            let Some(&pad) = orphan.pads.first() else { continue };
            let layer = orphan.islands.first().map_or(F_CU, |island| island.layer);
            let sizes = rules.borrow_mut().sizes(net, layer, pad);
            let (diameter, drill) = (sizes.via_diameter, sizes.via_drill);
            let radius = diameter / 2 + MARGIN;
            let laid: Vec<BoardChange> = log.iter().flat_map(|entry| entry.changes.iter().cloned()).chain(placed.iter().cloned()).collect();
            let ban = ViaBan::of(&board, &laid, diameter, drill, gap);
            let taken: Vec<V2> = placed.iter().filter_map(written).filter_map(|item| match item {
                BoardTrack::Via(via) => Some(via.pos),
                BoardTrack::Track(_) => None,
            }).collect();
            let site = sites(orphan, main).into_iter().map(|(_, at)| at).find(|&at| {
                orphan.islands.iter().any(|low| main.islands.iter().any(|high| high.layer != low.layer && inside(&low.fill, at, radius) && inside(&high.fill, at, radius)))
                    && ban.clear(at)
                    && taken.iter().all(|&other| apart(at, other) >= f64::from(diameter + gap))
                    && rules.borrow_mut().allows_via(net, at)
                    && tool.via_free(at, net_handle(net), diameter, drill)
            });
            let Some(at) = site else {
                *tally.entry(if orphan.islands.is_empty() { "no_island" } else { "no_site" }).or_default() += 1;
                let ends = orphan.anchors.iter().flat_map(|&from| main.anchors.iter().map(move |&to| (apart(from.1, to.1) as i64, from, to)));
                if let Some((length, from, to)) = ends.min_by_key(|&(length, from, to)| (length, from.1.x, from.1.y, to.1.x, to.1.y)) {
                    wanted.push(Connection { net, source: from.0, target: to.0, from: from.1, to: to.1, length });
                }
                continue;
            };
            *tally.entry("placed").or_default() += 1;
            let mut item = BoardTrack::Via(through(at, net, diameter, drill));
            ids.assign(&mut item);
            placed.push(BoardChange::Add { item, group: None });
        }
    }
    if !wanted.is_empty() && !job.cancelled() {
        wanted.sort_by_key(|c| (c.length, c.net, c.from.x, c.from.y, c.to.x, c.to.y));
        let world = plan.world_board(&board);
        let mut worlds = Worlds::new(tool, inputs, world, job);
        worlds.rules = Some(rules);
        worlds.keep(&placed).map_err(CommandError::Refused)?;
        let mut stats = FieldStats::default();
        let protected: BTreeSet<Kiid> = base.tracks.iter().filter(|track| !plan.movable(base, track)).map(BoardTrack::uuid).collect();
        for connection in &wanted {
            if job.cancelled() {
                break;
            }
            let layers = Layers { source: layers_of(&board, connection.source), target: layers_of(&board, connection.target), middle: plan.searched_layers().to_vec(), planes: plan.planes().to_vec(), vias: plan.vias, bias: None, avoid_pour: None };
            match try_connection(&mut worlds, &board, connection, &layers, plan, PnsMode::Walkaround, &mut stats) {
                Ok(changes) if changes.iter().filter_map(replaced).any(|id| protected.contains(&id)) => {
                    worlds.forget(&changes).map_err(CommandError::Refused)?;
                    *tally.entry("protected").or_default() += 1;
                }
                Ok(changes) => {
                    *tally.entry("joined").or_default() += 1;
                    placed.extend(changes);
                }
                Err(_) => *tally.entry("no_path").or_default() += 1,
            }
        }
    }
    eprintln!("REJOIN nets {:?} {:?}", nets.iter().map(|&net| filled.net_name(net)).collect::<Vec<_>>(), tally);
    if placed.is_empty() {
        return Ok(None);
    }
    Ok(Some(Entry { of: Vec::new(), changes: placed, narrowed: None }))
}

pub(in crate::core) fn zones_of(board: &Board, log: &[Entry]) -> Vec<u32> {
    let nets: Vec<i32> = log.iter().filter(|entry| entry.of.is_empty()).flat_map(|entry| entry.changes.iter().filter_map(written)).map(BoardTrack::net).collect();
    board.zones.iter().enumerate().filter(|(_, zone)| nets.contains(&zone.net) && !zone.is_rule_area).map(|(index, _)| index as u32).collect()
}

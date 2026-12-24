use std::collections::BTreeSet;

use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::board_outline::update_board_outline;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_escape::chip::signal_stack;
use super::super::pcb_escape::frame::Frame;
use super::super::pcb_escape::laid::{push_track, refused, through_via};
use super::super::pcb_escape::outline::Bounds;
use super::super::pcb_escape::walls::Walls;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_spec::Spec;
use super::chips::Exits;
use super::ends::{Link, Points};
use super::grid::Grid;
use super::style::Style;
use super::trace::Duo;
use super::weave::Weaver;
use super::world::World;

const FINEST: i32 = 50_000;
const COARSEST: i32 = 100_000;
const WIDEST_HALF: i32 = 1_000_000;
const CELLS_ACROSS: i32 = 3;

pub(super) struct Joined {
    pub(super) nets: [i32; 2],
    pub(super) between: [V2; 2],
    pub(super) laid: Option<Laid>,
}

pub(super) struct Laid {
    pub(super) copper: Vec<BoardTrack>,
    pub(super) lengths: [f64; 2],
    pub(super) coupled: f64,
    pub(super) vias: usize,
}

pub(super) fn couples(board: &Board, spec: &Spec) -> Vec<[i32; 2]> {
    let nets = 1..board.nets.len() as i32;
    nets.filter_map(|net| spec.net(net)?.partner.filter(|&partner| partner > net).map(|partner| [net, partner])).collect()
}

fn copper(duo: &Duo, style: &Style, layers: &[PcbLayerId], nets: [i32; 2]) -> Vec<BoardTrack> {
    let mut found = Vec::new();
    for (strand, net) in duo.strands.iter().zip(nets) {
        for (layer, line) in &strand.lines {
            line.windows(2).for_each(|pair| push_track(&mut found, pair[0], pair[1], layers[*layer], style.widths[*layer], net));
        }
        found.extend(strand.vias().map(|at| BoardTrack::Via(through_via(at, net, &style.rules))));
    }
    found
}

struct Planned {
    links: Vec<Link>,
    style_of: Vec<usize>,
    worlds: Vec<World>,
}

fn read(board: &Board, spec: &mut Spec, design: &BoardDesignSettings, layers: &[PcbLayerId], couples: &[[i32; 2]], exits: &Exits) -> Planned {
    let points = Points::of(board, &couples.iter().flatten().copied().collect(), layers, exits);
    let mut styles: Vec<Style> = Vec::new();
    let (mut links, mut style_of) = (Vec::new(), Vec::new());
    for link in couples.iter().flat_map(|&nets| points.links(nets)) {
        let style = Style::of(spec, design, layers, link.nets[0], link.ends[0].at[0]);
        if (0..layers.len()).any(|layer| style.half(layer) > WIDEST_HALF) {
            continue;
        }
        style_of.push(styles.iter().position(|known| *known == style).unwrap_or(styles.len()));
        if style_of.last() == Some(&styles.len()) {
            styles.push(style);
        }
        links.push(link);
    }
    let bbox = update_board_outline(board).bbox(0);
    let area = Bounds::of([bbox.origin(), bbox.end()]).expect("two points");
    let finest = styles.iter().map(|style| style.pitch(0) / CELLS_ACROSS).min().unwrap_or(COARSEST).clamp(FINEST, COARSEST);
    let grid = Grid::over(area, finest);
    let mut worlds = Vec::new();
    for style in styles {
        let gap = |net: i32| if net > 0 { spec.sizes(net, layers[0], links[0].ends[0].at[0]).clearance.max(style.clearance) } else { style.clearance };
        let walls = Walls::new(board, design, Frame::whole_board(), area, layers, style.rules).collect(|_, _| false, gap);
        worlds.push(World::new(grid, style, walls));
    }
    Planned { links, style_of, worlds }
}

pub(super) fn plan(board: &Board, inputs: &RouterInputs, wanted: Option<&BTreeSet<i32>>, job: &Job) -> Result<Vec<Joined>, CommandError> {
    let clock = std::time::Instant::now();
    let every: BTreeSet<i32> = (1..board.nets.len() as i32).collect();
    let mut spec = Spec::read(board, inputs.board_file(), inputs.project_file(), inputs.rules(), &every, Some(job));
    eprintln!("DBG spec {:?}", clock.elapsed());
    let design = BoardDesignSettings::load(inputs.project_file(), board);
    let layers = signal_stack(board);
    let mut couples = couples(board, &spec);
    eprintln!("DBG couples {:?}", clock.elapsed());
    couples.retain(|nets| wanted.is_none_or(|wanted| nets.iter().any(|net| wanted.contains(net))));
    let exits = Exits::plan(board, inputs, &couples, job)?;
    eprintln!("DBG exits {} at {:?}", exits.at.len(), clock.elapsed());
    let mut board = board.clone();
    board.tracks.extend(exits.copper.values().flatten().cloned());
    let Planned { links, style_of, mut worlds } = read(&board, &mut spec, &design, &layers, &couples, &exits);
    eprintln!("DBG worlds {} links {} step {} setup {:?}", worlds.len(), links.len(), worlds[0].grid.step, clock.elapsed());
    let shapes: Vec<Style> = worlds.iter().map(|world| world.style.clone()).collect();
    let mut weaver = Weaver::new(&mut worlds, &links, style_of.clone());
    weaver.weave(job);
    if job.cancelled() {
        return Err(CommandError::Refused("the pairs were stopped: nothing changed".to_string()));
    }
    let laid = |link: usize| {
        let duo = weaver.duo(link)?;
        let copper = copper(duo, &shapes[style_of[link]], &layers, links[link].nets);
        let lengths = [duo.strands[0].length(), duo.strands[1].length()];
        Some(Laid { copper, lengths, coupled: duo.coupled, vias: duo.strands[0].vias().count() })
    };
    let mut found: Vec<Option<Laid>> = (0..links.len()).map(laid).collect();
    let owned: Vec<(usize, &BoardTrack)> = found.iter().enumerate().flat_map(|(link, laid)| laid.iter().flat_map(move |laid| laid.copper.iter().map(move |item| (link, item)))).collect();
    let bad: BTreeSet<usize> = refused(&board, inputs, &owned, job)?.into_iter().map(|(link, _)| link).collect();
    for link in bad {
        eprintln!("DBG refused {} ", board.net_name(links[link].nets[0]));
        found[link] = None;
    }
    let mut copper = exits.copper;
    for (link, laid) in links.iter().zip(&mut found) {
        if let Some(laid) = laid {
            laid.copper.extend(link.nets.iter().filter_map(|net| copper.remove(net)).flatten());
        }
    }
    Ok(links.iter().zip(found).map(|(link, laid)| Joined { nets: link.nets, between: [link.ends[0].at[0], link.ends[1].at[0]], laid }).collect())
}

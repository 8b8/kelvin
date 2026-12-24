use super::host::{Bump, Host, TALLEST};
use super::room::Room;

const GROWTH: f64 = 1.25;
/// What the four cut corners of a bump take from its two legs, as a part of the cut.
const CORNERS: f64 = 8.0 - 4.0 * std::f64::consts::SQRT_2;

fn gain(host: &Host, high: f64) -> f64 {
    2.0 * high - CORNERS * host.cut().min(high / 2.0)
}

fn height(host: &Host, gain: f64) -> f64 {
    let whole = (gain + CORNERS * host.cut()) / 2.0;
    if whole >= 2.0 * host.cut() { whole } else { gain / (2.0 - CORNERS / 2.0) }
}

/// The bumps that make a track `missing` nanometres longer: as low as they can be, all of one height, the fewest of them. Without room for all, the most there is. `tallest` is in track widths.
pub(super) fn choose(hosts: &[Host], room: &Room, missing: f64, tallest: Option<f64>) -> Vec<Vec<Bump>> {
    if missing <= 0.0 {
        return vec![Vec::new(); hosts.len()];
    }
    let tallest = tallest.map_or(TALLEST, |widths| widths * hosts.iter().map(Host::width).fold(0.0, f64::max));
    let mut best: (f64, Vec<Vec<Bump>>) = (0.0, vec![Vec::new(); hosts.len()]);
    let Some(low) = hosts.iter().map(Host::cut).reduce(f64::max) else { return Vec::new() };
    let mut high = low;
    while high <= tallest {
        let bumps: Vec<Vec<Bump>> = hosts.iter().map(|host| host.bumps(room, high)).collect();
        let most: f64 = hosts.iter().zip(&bumps).map(|(host, bumps)| bumps.len() as f64 * gain(host, high)).sum();
        if most > best.0 {
            best = (most, bumps);
        }
        if most >= missing {
            break;
        }
        high *= GROWTH;
    }
    let (most, mut bumps) = best;
    if most <= missing {
        return bumps;
    }
    let count = bumps.iter().map(Vec::len).sum::<usize>();
    let needed = ((missing / most * count as f64).ceil() as usize).clamp(1, count);
    let mut spare = count - needed;
    for bumps in bumps.iter_mut().rev() {
        let dropped = spare.min(bumps.len());
        bumps.truncate(bumps.len() - dropped);
        spare -= dropped;
    }
    for (host, bumps) in hosts.iter().zip(&mut bumps) {
        let high = height(host, missing / needed as f64);
        bumps.iter_mut().for_each(|bump| bump.high = bump.high.min(high));
    }
    bumps
}

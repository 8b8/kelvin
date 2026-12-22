pub(super) const LIMIT: f64 = 0.05;
pub(super) const WARM_C: f64 = 40.0;
pub(super) const HOT_END_C: f64 = 60.0;

pub(super) fn percent_of(lost: f64, volts: f64) -> f64 {
    if volts > 0.0 { lost / volts * 100.0 } else { 0.0 }
}

pub(super) fn too_little(lost: f64, volts: f64) -> bool {
    percent_of(lost, volts) > LIMIT * 100.0
}

pub(super) fn may_draw(ohms: f64, volts: f64) -> f64 {
    if ohms > 0.0 { LIMIT * volts / ohms } else { f64::INFINITY }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Piece {
    pub part: Option<String>,
    pub amount: f64,
}

pub(super) fn pieces(total: f64, parts: Vec<(String, f64)>) -> Vec<Piece> {
    let inside: f64 = parts.iter().map(|(_, amount)| amount).sum();
    let mut found: Vec<Piece> = parts.into_iter().map(|(part, amount)| Piece { part: Some(part), amount }).collect();
    if total - inside > total * 0.005 {
        found.push(Piece { part: None, amount: total - inside });
    }
    found.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    found
}

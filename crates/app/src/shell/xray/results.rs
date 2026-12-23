use kelvin_engine::xray::{Path as Route, PieceKind, PinRole, Report};
use rune::{Cursor, El, col, el, row, text};
use rune_kit::{Kit, SegmentedControl};

use super::super::State;
use super::super::chrome::{Cut, cut};
use super::super::datasheet::Document;
use super::answers::{amps_of, current_given};
use super::heat;
use super::numbers::{LIMIT, percent_of, too_little};
use super::paint::ramp_at;
use super::panel::{current, hollow, layer_said, line, message, notices, plain_button, question, short_net, solid, state_line, unsure_supplies};
use super::picture::{Unit, rounded};
use super::solve::{Base, Piece, drop_of, pieces_of};
use super::supply::CHOSEN;
use crate::theme::{Colors, radius, space, step, text as ty};

const LEGEND_STEPS: usize = 32;
const LEGEND_H: f32 = 8.0;

fn allowed(route: &Route) -> String {
    match (route.supply_volts, route.limit_amps) {
        (None, _) => "voltage not known".to_string(),
        (_, Some(most)) => format!("up to {}", current(most)),
        (_, None) => "no limit".to_string(),
    }
}

fn lost_percent(base: &Base, route: &Route) -> f64 {
    percent_of(drop_of(&base.report, route), base.volts_of(&route.net))
}

fn piece_amount(base: &Base, route: &Route, piece: &Piece) -> String {
    if base.report.measured && piece.amount < 0.5 { "under 1 mV".to_string() } else if base.report.measured { Unit::Millivolts.say(piece.amount) } else { format!("{} %", rounded(piece.amount / route.ohms * 100.0, 0)) }
}

pub(super) fn piece_place(s: &State, piece: &Piece) -> String {
    let layer = || piece.layer.as_deref().map_or_else(String::new, |layer| format!(" on {}", layer_said(s, layer)));
    match piece.kind {
        PieceKind::Part => piece.part.clone().unwrap_or_default(),
        PieceKind::Track => {
            let width = rounded(piece.width_mm.unwrap_or_default(), 2);
            if piece.length_mm >= 1.0 { format!("this {} mm of {width} mm track{}", rounded(piece.length_mm, 0), layer()) } else { format!("a short {width} mm track{}", layer()) }
        }
        PieceKind::Zone => format!("the copper fill{}", layer()),
        PieceKind::Pad => format!("a pad{}", layer()),
        PieceKind::Vias => "the vias between the layers".to_string(),
        PieceKind::Other => "the rest of the copper".to_string(),
    }
}

fn biggest_said(s: &State, base: &Base, index: usize) -> String {
    let Some(route) = base.report.paths.get(index) else { return String::new() };
    let Some(piece) = pieces_of(base, index).into_iter().next() else { return String::new() };
    let place = piece_place(s, &piece);
    if base.report.measured {
        let total = drop_of(&base.report, route) * 1e3;
        let said = Unit::Millivolts.say(total);
        if piece.amount >= total * 0.95 {
            format!("Nearly all of the {said} lost is in {place}.")
        } else {
            format!("{} of the {said} lost is in {place}.", piece_amount(base, route, &piece))
        }
    } else {
        format!("{} of the loss is in {place}.", piece_amount(base, route, &piece))
    }
}

fn verdict(s: &State, base: &Base, first: usize) -> Option<(String, String)> {
    let route = base.report.paths.get(first)?;
    let volts = base.volts_of(&route.net);
    if !base.report.measured {
        let said = match route.supply_volts {
            Some(volts) => format!("{} is the weakest: it may draw {} from {} before it loses {} % of {} V.", route.part, allowed(route), short_net(&route.net), LIMIT * 100.0, rounded(volts, 2)),
            None => format!("{} is the weakest. Give the voltage on {} to see how much it may draw.", route.part, short_net(&route.net)),
        };
        return Some((said, biggest_said(s, base, first)));
    }
    let lost = drop_of(&base.report, route);
    let percent = rounded(lost_percent(base, route), 1);
    let gets = format!("{} gets {} V of {} V", route.part, rounded(volts - lost, 2), rounded(volts, 2));
    let mut short: Vec<&str> = base.report.paths.iter().filter(|path| too_little(drop_of(&base.report, path), base.volts_of(&path.net))).map(|path| path.part.as_str()).collect();
    short.sort_unstable();
    short.dedup();
    let limit = format!("Most parts accept {} % less.", LIMIT * 100.0);
    let (said, rest) = match short.len() {
        0 => (format!("Every part gets enough voltage. The lowest is {}, {percent} % under {} V.", route.part, rounded(volts, 2)), format!("{gets}. {limit}")),
        1 => (format!("{gets}, {percent} % less."), limit),
        count => (format!("{gets}, {percent} % less."), format!("{limit} {count} parts get less than that.")),
    };
    Some((said, format!("{rest} {}", biggest_said(s, base, first))))
}

fn show_biggest(s: &mut State, index: usize) {
    let biggest = s.xray.base.as_ref().and_then(|base| pieces_of(base, index).into_iter().next());
    s.xray_pick(index);
    if let Some(piece) = biggest {
        s.xray_show_piece(piece.part, piece.ends);
    }
}

fn datasheet_of(s: &State, part: &str) -> Option<String> {
    let board = s.pcb.as_ref()?.board();
    let footprint = board.footprints.iter().find(|footprint| footprint.reference() == part)?;
    let url = footprint.field_text("Datasheet")?.trim().to_string();
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

fn open_web(s: &mut State, url: String) {
    if !rune::is_headless() && !cfg!(test) {
        s.launch_document(Document::Url(url));
    }
}

fn details(s: &State, k: &Kit, c: &Colors, base: &Base, index: usize, route: &Route) -> El {
    let mut body = col().key("xray-details").gap(step::S2).px(space::ROW_PAD).pb(step::S3);
    let pieces = pieces_of(base, index);
    if !pieces.is_empty() {
        body = body.child(line("Where it is lost".to_string(), c));
        let mut list = col().key("xray-pieces").role("listbox").label("Where it is lost");
        for (at, piece) in pieces.iter().enumerate() {
            let said = format!("{} in {}", piece_amount(base, route, piece), piece_place(s, piece));
            let (part, ends) = (piece.part.clone(), piece.ends);
            list = list.child(
                row()
                    .key(format!("xray-piece-{at}"))
                    .h(space::ROW_H)
                    .items_center()
                    .radius(radius::ROW)
                    .hover(c.hover)
                    .press(c.pressed)
                    .cursor(Cursor::Pointer)
                    .role("option")
                    .label(said.clone())
                    .focusable(true)
                    .on_press(move |s: &mut State| s.xray_show_piece(part.clone(), ends))
                    .child(text(said).font(ty::LABEL).color(c.ink).wrap().shrink()),
            );
        }
        body = body.child(list);
    }
    if let Some(narrow) = &route.narrowest {
        let [x, y] = narrow.at;
        let said = format!("Narrowest track on the way: {} mm on {}.", rounded(narrow.width_mm, 2), layer_said(s, &narrow.layer));
        body = body.child(line(said, c)).child(row().child(plain_button(k, "xray-show-narrow", "Show the narrowest point", move |s| s.xray_show_area([x, y, x, y]))));
    }
    if let Some(note) = s.xray.picture_note() {
        body = body.child(line(note.clone(), c));
    }
    let given = current_given(&base.setup, route);
    if given && !base.report.measured {
        let amps = amps_of(&base.setup, route);
        let percent = rounded(percent_of(route.ohms * amps, base.volts_of(&route.net)), 1);
        body = body.child(line(format!("You gave {}: it loses about {percent} % on the way to it.", current(amps)), c));
    }
    let asked = if given { format!("Change the current of {}", route.part) } else { format!("How much current does {} draw from {}?", route.part, short_net(&route.net)) };
    body = body.child(question(s, k, c, asked, format!("amps-{index}"), format!("amps-source-{index}"), "mA", move |s| s.answer_current(index)));
    if let Some(url) = datasheet_of(s, &route.part) {
        body = body.child(row().child(plain_button(k, "xray-datasheet", "Open datasheet", move |s| open_web(s, url.clone()))));
    }
    for through in route.through.iter().filter(|through| through.guessed) {
        let part = through.part.clone();
        let asked = format!("What is the resistance of {part}?");
        let (key, source) = (format!("ohms-{part}"), format!("ohms-source-{part}"));
        body = body.child(question(s, k, c, asked, key, source, "m\u{3a9}", move |s| s.answer_resistance(&part)));
    }
    if let Some(refused) = &s.xray.refused {
        body = body.child(text(refused.clone()).font(ty::LABEL).color(c.error).wrap().role("alert"));
    }
    body
}

fn part_row(s: &State, c: &Colors, base: &Base, index: usize, route: &Route) -> El {
    let picked = s.xray.selected == index;
    let amount = if base.report.measured { format!("{} %", rounded(lost_percent(base, route), 1)) } else { allowed(route) };
    let said = format!("{} on {}, {amount}", route.part, short_net(&route.net));
    row()
        .key(format!("xray-part-{index}"))
        .h(space::ROW_H)
        .px(space::ROW_PAD)
        .gap(step::S2)
        .items_center()
        .radius(radius::ROW)
        .fill(if picked { c.active } else { rune::Color::TRANSPARENT })
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .role("option")
        .checked(picked)
        .label(said)
        .focusable(true)
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.xray_pick(index);
        })
        .child(text(route.part.clone()).font(if picked { ty::LABEL_STRONG } else { ty::LABEL }).color(c.ink))
        .child(cut(text(short_net(&route.net)).font(ty::LABEL).color(c.ink_muted).shrink().min_w(0.0), short_net(&route.net), Cut::Tail))
        .child(el().grow(1.0))
        .child(text(amount).font(ty::FIGURE).color(c.ink))
}

pub(super) fn legend(s: &State, c: &Colors) -> Option<El> {
    let picture = s.xray.shown()?;
    let ramp = c.appearance.ramp();
    let part = s.xray.route().map_or_else(String::new, |route| route.part.clone());
    let (caption, low, middle, high) = match picture.unit {
        Unit::Celsius => ("Temperature of the board, in still air".to_string(), "25 \u{b0}C", "", "60 \u{b0}C or more"),
        Unit::Millivolts if s.xray.measured() => ("Voltage lost on the way, as a share of the supply".to_string(), "0", "2.5 %", "5 % or more"),
        Unit::Millivolts => (format!("Voltage lost on the way to {part} at 100 mA, as a share of the supply"), "0", "2.5 %", "5 % or more"),
    };
    let bar = row().h(LEGEND_H).radius(radius::MARK).clip_rounded(radius::MARK).children((0..LEGEND_STEPS).map(|at| el().grow(1.0).h(LEGEND_H).fill(ramp_at(&ramp, at as f64 / (LEGEND_STEPS - 1) as f64))));
    let number = |value: &str| text(value.to_string()).font(ty::FIGURE).color(c.ink);
    let blank = picture.blank().then(|| line("Nothing is coloured on the board: every loss is under 0.5 % of its supply.".to_string(), c));
    Some(
        col()
            .key("xray-legend")
            .gap(step::S1)
            .label(format!("{caption}: from {low} to {high}"))
            .child(text(caption).font(ty::LABEL).color(c.ink).wrap())
            .child(bar)
            .child(row().child(number(low)).child(el().grow(1.0)).child(number(middle)).child(el().grow(1.0)).child(number(high)))
            .children(blank),
    )
}

fn numbers_given(c: &Colors, base: &Base) -> El {
    let mut body = col().key("xray-numbers").gap(step::S1);
    let said = |what: String, source: &str| if source.is_empty() || source == CHOSEN { what } else { format!("{what} ({source})") };
    for supply in base.setup.supplies.iter().filter(|supply| supply.volts > 0.0) {
        if let Some(pin) = supply.pins.first() {
            body = body.child(line(said(format!("{}: {} V", pin.reference, rounded(supply.volts, 2)), &supply.source), c));
        }
    }
    for route in &base.report.paths {
        let source = base.setup.loads.iter().find(|load| route.pins.contains(&load.pin)).map_or("", |load| load.source.as_str());
        body = body.child(line(said(format!("{} on {}: {}", route.part, short_net(&route.net), current(amps_of(&base.setup, route))), source), c));
    }
    for link in &base.setup.links {
        body = body.child(line(said(format!("{}: {} m\u{3a9}", link.part, rounded(link.ohms * 1e3, 1)), &link.source), c));
    }
    body
}

fn basis(s: &State, k: &Kit, c: &Colors, base: &Base, report: &Report) -> El {
    if !report.measured {
        let given = report.paths.iter().filter(|route| current_given(&base.setup, route)).count();
        let said = if given == 0 { "No currents given yet".to_string() } else { format!("{given} of {} currents given", report.paths.len()) };
        return col()
            .gap(step::S1)
            .child(state_line(c, hollow(c), &said))
            .child(line("Give every current to see the real voltage drop and temperatures over the whole board.".to_string(), c));
    }
    let label = if s.xray.show_numbers { "Hide the numbers" } else { "Show the numbers" };
    let mut body = col()
        .gap(step::S2)
        .child(state_line(c, solid(c), "Uses the numbers you gave"))
        .child(row().child(plain_button(k, "xray-numbers-toggle", label, |s| s.xray_toggle_numbers())));
    if s.xray.show_numbers {
        body = body.child(numbers_given(c, base));
    }
    body
}

fn supplies(k: &Kit, c: &Colors, base: &Base) -> El {
    let mut body = col().key("xray-supplies").gap(step::S1).child(text("Power comes from").font(ty::LABEL_STRONG).color(c.ink));
    let mut seen: Vec<(&str, f64)> = Vec::new();
    for supply in base.setup.supplies.iter().filter(|supply| supply.volts > 0.0) {
        let Some(pin) = supply.pins.first() else { continue };
        if seen.contains(&(pin.reference.as_str(), supply.volts)) {
            continue;
        }
        seen.push((&pin.reference, supply.volts));
        let unknown = base.report.pins.iter().any(|found| found.role == PinRole::Supply && &found.pin == pin && base.report.paths.iter().any(|path| path.net == found.net && path.supply_volts.is_none()));
        let (mark, how) = if supply.guessed.is_some() {
            (hollow(c), "assumed")
        } else if supply.source == CHOSEN {
            (solid(c), "given by you")
        } else {
            (solid(c), "from the design")
        };
        let said = if unknown { format!("{}, voltage not known", pin.reference) } else { format!("{} at {} V, {how}", pin.reference, rounded(supply.volts, 2)) };
        body = body.child(row().gap(step::S2).items_center().label(said.clone()).child(mark).child(text(said).font(ty::LABEL).color(c.ink)));
    }
    body.child(row().child(plain_button(k, "xray-add-supply", "Power comes in somewhere else", |s| s.ask_supply())))
}

pub(super) fn results(s: &State, k: &Kit, c: &Colors) -> El {
    let Some(base) = s.xray.base.as_ref() else { return col() };
    let report = &base.report;
    if report.paths.is_empty() {
        return message(k, c, "No part draws current", "X-ray found a supply but nothing that takes current from it, so there is no path to show.".to_string(), None);
    }
    let mut head = col().gap(step::S3).px(step::S4).py(step::S3).children(notices(s, k, c));
    let heat_shown = report.measured && s.xray.heat;
    let first = base.order.first().copied().unwrap_or(0);
    if heat_shown {
        head = head.child(heat::verdict(k, c, base));
    } else if let Some((said, reason)) = verdict(s, base, first) {
        head = head.child(
            col()
                .key("xray-verdict")
                .gap(step::S1)
                .label(format!("{said} {reason}"))
                .child(text(said).font(ty::BODY_STRONG).color(c.ink).wrap())
                .child(line(reason, c))
                .child(row().child(plain_button(k, "xray-show-worst", "Show me", move |s| show_biggest(s, first)))),
        );
    }
    head = head.children(unsure_supplies(s, k, c)).child(basis(s, k, c, base, report)).child(supplies(k, c, base));
    if report.measured {
        head = head.child(
            SegmentedControl::new(&["Voltage", "Heat"], Some(usize::from(s.xray.heat)))
                .fit()
                .label("Picture")
                .on_pick(|s: &mut State, at, _| s.xray_show_heat(at == 1))
                .build(k)
                .key("xray-kind"),
        );
    }
    head = head.children(legend(s, c));
    if heat_shown {
        return col().child(head).child(heat::rows(c, base));
    }
    if s.xray.chip_job.is_some() {
        head = head.child(state_line(c, hollow(c), "Working out this path\u{2026}"));
    }
    let unit = if report.measured { "less than its supply" } else { "may draw" };
    let title = row()
        .h(space::FIELD_H)
        .px(step::S4)
        .items_center()
        .child(text(format!("{} parts, worst first", report.paths.len())).font(ty::LABEL).color(c.ink))
        .child(el().grow(1.0))
        .child(text(unit).font(ty::LABEL).color(c.ink_muted));
    let mut rows = col().key("xray-rows").px(step::S2).role("listbox").label("Parts, worst first");
    let on_purpose = base.order.len() - base.by_design.min(base.order.len());
    for (place, &index) in base.order.iter().enumerate() {
        let route = &report.paths[index];
        if base.by_design > 0 && place == on_purpose {
            rows = rows.child(col().px(space::ROW_PAD).pt(step::S3).pb(step::S1).child(text("Fed through a resistor on purpose").font(ty::LABEL_STRONG).color(c.ink)).child(line("The design puts this resistance there, to filter the supply.".to_string(), c)));
        }
        rows = rows.child(part_row(s, c, base, index, route));
        if index == s.xray.selected {
            rows = rows.child(details(s, k, c, base, index, route));
        }
    }
    let foot = line("Counts the copper from each supply to each part, not the way back through ground.".to_string(), c).px(step::S4).py(step::S3);
    col().child(head).child(title).child(rows).child(foot)
}

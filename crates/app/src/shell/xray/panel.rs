use kelvin_engine::xray::{Path as Route, PinRole, Report};
use rune::{Cursor, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ControlSize, Kit, Progress, SegmentedControl, TextInput};

use super::super::State;
use super::super::datasheet::Document;
use super::super::chrome::{Cut, Weight, cut, icon_button, scrolled};
use super::super::net_name::display_net;
use super::answers::{amps_of, current_given};
use super::paint::ramp_at;
use super::picture::{Unit, rounded};
use super::solve::Failure;
use super::supply::names_a_connector;
use crate::theme::{Colors, kit, radius, space, step, text as ty};

const LEGEND_STEPS: usize = 32;
const LEGEND_H: f32 = 8.0;
const AMOUNT_W: f32 = 96.0;
const LARGE_BOARD: usize = 600;

pub(super) fn short_net(net: &str) -> String {
    display_net(net.rsplit('/').next().unwrap_or(net))
}

fn lost_per_100ma(route: &Route) -> String {
    Unit::Millivolts.say(route.ohms * 100.0)
}

fn current(amps: f64) -> String {
    if amps >= 1.0 { format!("{} A", rounded(amps, 2)) } else { format!("{} mA", rounded(amps * 1e3, 0)) }
}

fn drop_at(report: &Report, route: &Route) -> Option<f64> {
    report
        .pins
        .iter()
        .filter(|pin| pin.role == PinRole::Load && route.pins.contains(&pin.pin))
        .filter_map(|pin| pin.drop)
        .map(|drop| drop.abs() * 1e3)
        .reduce(f64::max)
}

fn narrowest_said(route: &Route) -> String {
    match &route.narrowest {
        Some(narrow) => format!("On the way it has to pass a track only {} mm wide, on {}.", rounded(narrow.width_mm, 2), narrow.layer),
        None => "It is lost bit by bit along the copper and the holes between layers.".to_string(),
    }
}

fn why(route: &Route) -> String {
    if let Some(part) = route.through.first().filter(|part| part.ohms > route.ohms * 0.5) {
        let assumed = if part.guessed { " That resistance is assumed: the design does not state it." } else { "" };
        return format!("Most of that is lost inside {}, a part in the way: {}.{assumed}", part.part, Unit::Millivolts.say(part.ohms * 100.0));
    }
    narrowest_said(route)
}

fn verdict(report: &Report, first: usize) -> Option<(String, String, Option<[i32; 2]>)> {
    if report.measured {
        let worst = report.worst.as_ref()?;
        let route = report.paths.iter().find(|path| path.pins.contains(&worst.pin) && path.net == worst.net);
        let said = format!("{} pin {} gets {} less than its supply gives, the worst on this board.", worst.pin.reference, worst.pin.pad, Unit::Millivolts.say(worst.drop.unwrap_or(0.0).abs() * 1e3));
        let reason = route.map_or_else(String::new, narrowest_said);
        return Some((said, reason, route.and_then(|path| path.narrowest.as_ref()).map(|narrow| narrow.at)));
    }
    let route = report.paths.get(first)?;
    let said = format!("{} loses the most on the way from {}: {} for every 100 mA it draws.", route.part, short_net(&route.net), lost_per_100ma(route));
    Some((said, why(route), route.narrowest.as_ref().map(|narrow| narrow.at)))
}

fn line(said: String, c: &Colors) -> El {
    text(said).font(ty::LABEL).color(c.ink_muted).wrap()
}

fn plain_button(k: &Kit, key: &str, label: &str, press: impl Fn(&mut State) + 'static) -> El {
    Button::new(label.to_string()).variant(Weight::Secondary.variant()).control_size(ControlSize::Regular).on_press(press).build(k).key(key.to_string())
}

fn amounts(key: String) -> impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit {
    move |s| s.xray.fields.entry(key.clone()).or_default()
}

fn input(s: &State, key: String, label: String, placeholder: &str, width: Option<f32>, enter: impl Fn(&mut State) + 'static, c: &Colors) -> El {
    let empty = TextEdit::default();
    let edit = s.xray.fields.get(&key).unwrap_or(&empty);
    TextInput::new(edit)
        .width(width)
        .label(label)
        .placeholder(placeholder)
        .text_style(ty::LABEL)
        .height(space::BUTTON_H)
        .on_edit(amounts(key.clone()))
        .on_submit(move |s: &mut State, _: &mut Tx| enter(s))
        .build(&kit(c))
        .key(format!("xray-{key}"))
}

fn question(s: &State, k: &Kit, c: &Colors, asked: String, key: String, source_key: String, unit: &str, enter: impl Fn(&mut State) + Clone + 'static) -> El {
    let press = enter.clone();
    col()
        .gap(step::S1)
        .child(text(asked.clone()).font(ty::LABEL_STRONG).color(c.ink).wrap())
        .child(
            row()
                .gap(step::S1H)
                .items_center()
                .child(input(s, key.clone(), asked, "", Some(AMOUNT_W), enter.clone(), c))
                .child(text(unit.to_string()).font(ty::LABEL).color(c.ink))
                .child(el().grow(1.0))
                .child(plain_button(k, &format!("xray-use-{key}"), "Use", press)),
        )
        .child(input(s, source_key, "Where the number comes from".to_string(), "Where from? (optional)", None, enter, c))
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

fn details(s: &State, k: &Kit, c: &Colors, index: usize, route: &Route) -> El {
    let Some(base) = s.xray.base.as_ref() else { return col() };
    let mut body = col().key("xray-details").gap(step::S2).px(space::ROW_PAD).pb(step::S3);
    let said_above = base.order.first() == Some(&index);
    if base.report.measured && !said_above {
        if let Some(drop) = drop_at(&base.report, route) {
            body = body.child(line(format!("{} gets {} less on {} than the supply gives.", route.part, Unit::Millivolts.say(drop), short_net(&route.net)), c));
        }
        body = body.child(line(narrowest_said(route), c));
    } else if !said_above {
        body = body.child(line(format!("{} loses {} for every 100 mA it draws from {}.", route.part, lost_per_100ma(route), short_net(&route.net)), c));
        body = body.child(line(why(route), c));
    }
    if let Some(narrow) = &route.narrowest {
        let at = narrow.at;
        body = body.child(row().child(plain_button(k, "xray-show-narrow", "Show the narrowest point", move |s| s.xray_show(at, true))));
    }
    if let Some(note) = s.xray.picture_note() {
        body = body.child(line(note.clone(), c));
    }
    let given = current_given(&base.setup, route);
    if given && !base.report.measured {
        let amps = amps_of(&base.setup, route);
        let lost = Unit::Millivolts.say(route.ohms * amps * 1e3);
        body = body.child(line(format!("You gave {}: it loses about {lost} on the way to it.", current(amps)), c));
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

fn chip_row(s: &State, c: &Colors, index: usize, route: &Route, measured: Option<f64>) -> El {
    let picked = s.xray.selected == index;
    let amount = measured.map_or_else(|| lost_per_100ma(route), |drop| Unit::Millivolts.say(drop));
    let said = format!("{} on {}, {amount}", route.part, short_net(&route.net));
    row()
        .key(format!("xray-chip-{index}"))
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

fn legend(s: &State, c: &Colors) -> Option<El> {
    let picture = s.xray.shown()?;
    let ramp = c.appearance.ramp();
    let measured = s.xray.measured();
    let part = s.xray.route().map_or_else(String::new, |route| route.part.clone());
    let caption = match picture.unit {
        Unit::Celsius => "Temperature of the board, in still air".to_string(),
        Unit::Millivolts if measured => "Voltage lost between the supply and each point".to_string(),
        Unit::Millivolts => format!("Voltage lost on the way to {part}, if it draws 100 mA"),
    };
    let bar = row().h(LEGEND_H).radius(radius::MARK).clip_rounded(radius::MARK).children((0..LEGEND_STEPS).map(|at| el().grow(1.0).h(LEGEND_H).fill(ramp_at(&ramp, at as f64 / (LEGEND_STEPS - 1) as f64))));
    let number = |value: f64| text(picture.unit.say(value)).font(ty::FIGURE).color(c.ink);
    let low = if picture.unit == Unit::Millivolts { text("0").font(ty::FIGURE).color(c.ink) } else { number(picture.low) };
    Some(
        col()
            .key("xray-legend")
            .gap(step::S1)
            .label(format!("{caption}: from {} to {}", picture.unit.say(picture.low), picture.unit.say(picture.high)))
            .child(text(caption).font(ty::LABEL).color(c.ink).wrap())
            .child(bar)
            .child(row().child(low).child(el().grow(1.0)).child(number((picture.low + picture.high) / 2.0)).child(el().grow(1.0)).child(number(picture.high))),
    )
}

fn state_line(c: &Colors, mark: El, said: &str) -> El {
    row().key("xray-state").gap(step::S2).items_center().role("status").label(said.to_string()).child(mark).child(text(said.to_string()).font(ty::LABEL_STRONG).color(c.ink).wrap().shrink())
}

fn hollow(c: &Colors) -> El {
    el().size(8.0, 8.0).border(1.25, c.ink_muted).rotate(std::f32::consts::FRAC_PI_4)
}

fn solid(c: &Colors) -> El {
    el().size(8.0, 8.0).radius(radius::FULL).fill(c.ink)
}

fn warning(c: &Colors) -> El {
    el().size(7.0, 7.0).radius(radius::MARK).fill(c.warning).rotate(std::f32::consts::FRAC_PI_4)
}

fn basis(s: &State, c: &Colors, report: &Report) -> El {
    if report.measured {
        return state_line(c, solid(c), "Uses the numbers you gave");
    }
    let Some(base) = s.xray.base.as_ref() else { return el() };
    let chips = report.paths.iter().filter(|route| current_given(&base.setup, route)).count();
    let said = if chips == 0 { "Copper only: how much each chip draws is not known".to_string() } else { format!("Copper only: {chips} of {} currents given", report.paths.len()) };
    col()
        .gap(step::S1)
        .child(state_line(c, hollow(c), &said))
        .child(line("Give every current to see the real voltage drop and temperatures over the whole board.".to_string(), c))
}

fn supplies(s: &State, k: &Kit, c: &Colors) -> El {
    let Some(base) = s.xray.base.as_ref() else { return el() };
    let said = |guessed: bool| {
        let fed: Vec<_> = base
            .setup
            .supplies
            .iter()
            .filter(|supply| supply.guessed.is_some() == guessed && supply.volts > 0.0)
            .filter_map(|supply| supply.pins.first().map(|pin| (pin, supply.volts)))
            .collect();
        let from_outside = !guessed && fed.iter().any(|(pin, _)| names_a_connector(&pin.reference));
        let found: Vec<String> = fed
            .iter()
            .filter(|(pin, _)| !from_outside || names_a_connector(&pin.reference))
            .map(|(pin, volts)| format!("{} ({volts} V)", pin.reference))
            .collect();
        (!found.is_empty()).then(|| found.join(", "))
    };
    let mut body = col().key("xray-supplies").gap(step::S1);
    if let Some(found) = said(false) {
        body = body.child(line(format!("Power comes in at {found}."), c));
    }
    if let Some(found) = said(true) {
        body = body.child(state_line(c, hollow(c), &format!("Assumed: power comes in at {found}")));
    }
    body.child(row().child(plain_button(k, "xray-add-supply", "Power comes in somewhere else", |s| s.ask_supply())))
}

fn message(k: &Kit, c: &Colors, title: &str, detail: String, action: Option<(&str, fn(&mut State))>) -> El {
    let mut body = col().key("xray-message").gap(step::S2).px(step::S4).py(step::S4).role("status").child(text(title.to_string()).font(ty::BODY_STRONG).color(c.ink).wrap()).child(line(detail, c));
    if let Some((label, run)) = action {
        body = body.child(row().child(plain_button(k, "xray-message-action", label, run)));
    }
    body
}

fn notices(s: &State, k: &Kit, c: &Colors) -> Vec<El> {
    let mut out = Vec::new();
    if s.xray.stale {
        out.push(
            col()
                .key("xray-stale")
                .gap(step::S2)
                .child(state_line(c, warning(c), "Out of date: the copper changed since this was worked out"))
                .child(row().child(plain_button(k, "xray-again", "Run again", |s| s.run_xray()))),
        );
    }
    if s.xray.unfilled > 0 {
        let said = format!("{} copper zones are not filled, so their copper is missing from this picture.", s.xray.unfilled);
        out.push(col().key("xray-unfilled").gap(step::S2).child(state_line(c, warning(c), &said)).child(row().child(plain_button(k, "xray-fill", "Fill zones", |s| {
            s.fill_all_zones();
        }))));
    }
    if let Some(reason) = s.xray.base.as_ref().and_then(|base| base.rejected.as_ref()) {
        out.push(state_line(c, warning(c), &format!("Your saved numbers no longer fit this board and are not used: {reason}")));
    }
    out
}

fn results(s: &State, k: &Kit, c: &Colors) -> El {
    let Some(base) = s.xray.base.as_ref() else { return col() };
    let report = &base.report;
    if report.paths.is_empty() {
        return message(k, c, "No chip draws current", "X-ray found a supply but nothing that takes current from it, so there is no path to show.".to_string(), None);
    }
    let mut head = col().gap(step::S3).px(step::S4).py(step::S3).children(notices(s, k, c)).child(basis(s, c, report)).child(supplies(s, k, c));
    let first = base.order.first().copied().unwrap_or(0);
    if let Some((said, reason, at)) = verdict(report, first) {
        let mut block = col()
            .key("xray-verdict")
            .gap(step::S1)
            .role("button")
            .label(format!("{said} {reason}"))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .radius(radius::ROW)
            .hover(c.hover)
            .press(c.pressed)
            .on_press(move |s: &mut State| {
                if !s.xray.measured() {
                    s.xray_pick(first);
                }
                if let Some(at) = at {
                    s.xray_show(at, true);
                }
            })
            .child(text(said).font(ty::BODY_STRONG).color(c.ink).wrap())
            .child(line(reason, c));
        if at.is_some() {
            block = block.child(row().child(plain_button(k, "xray-show-worst", "Show me", move |s| {
                if !s.xray.measured() {
                    s.xray_pick(first);
                }
                if let Some(at) = at {
                    s.xray_show(at, true);
                }
            })));
        }
        head = head.child(block);
    }
    if report.measured {
        head = head.child(
            SegmentedControl::new(&["Voltage", "Heat"], Some(usize::from(s.xray.heat)))
                .fit()
                .label("Picture")
                .on_pick(|s: &mut State, at, _| s.xray_show_heat(at == 1))
                .build(k)
                .key("xray-kind"),
        );
        if let Some(spot) = report.hottest.as_ref().filter(|_| s.xray.heat) {
            let beside = report.hot_part.as_ref().map_or_else(String::new, |part| format!(", next to {part}"));
            let at = spot.at;
            head = head
                .child(text(format!("Warmest point: {} \u{b0}C on {}{beside}, in a 25 \u{b0}C room.", rounded(spot.celsius, 0), spot.layer)).font(ty::LABEL).color(c.ink).wrap())
                .child(row().child(plain_button(k, "xray-show-hot", "Show the warmest point", move |s| s.xray_show(at, true))));
        }
    }
    head = head.children(legend(s, c));
    if s.xray.chip_job.is_some() {
        head = head.child(state_line(c, hollow(c), "Working out this path\u{2026}"));
    }
    let unit = if report.measured { "lost on the way" } else { "lost per 100 mA" };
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
        let measured = report.measured.then(|| drop_at(report, route)).flatten();
        rows = rows.child(chip_row(s, c, index, route, measured));
        if index == s.xray.selected {
            rows = rows.child(details(s, k, c, index, route));
        }
    }
    let foot = line("Counts the copper from each supply to each chip, not the way back through ground.".to_string(), c).px(step::S4).py(step::S3);
    col().child(head).child(title).child(rows).child(foot)
}

fn supply_question(s: &State, k: &Kit, c: &Colors) -> El {
    let Some(asking) = s.xray.asking.as_ref() else { return col() };
    let mut head = col()
        .key("xray-supply-question")
        .gap(step::S2)
        .px(step::S4)
        .py(step::S3)
        .child(text("Where does power come into this board?").font(ty::BODY_STRONG).color(c.ink).wrap())
        .child(line("X-ray follows the power from there to each chip. Pick the connector it arrives at, here or on the board.".to_string(), c));
    if asking.candidates.is_empty() {
        head = head.child(line("No connector with a power net was found. Click the part on the board that power arrives at.".to_string(), c));
    }
    let mut rows = col().key("xray-sources").px(step::S2).role("listbox").label("Where power comes in");
    for (index, candidate) in asking.candidates.iter().enumerate() {
        let picked = asking.chosen == Some(index);
        let net = short_net(&candidate.net);
        let shown = net.clone();
        let pins = candidate.pins.iter().map(|pin| pin.pad.as_str()).collect::<Vec<_>>().join(", ");
        rows = rows.child(
            row()
                .key(format!("xray-source-row-{index}"))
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
                .label(format!("{}, net {net}, pins {pins}", candidate.part))
                .focusable(true)
                .on_press(move |s: &mut State| s.choose_supply(index))
                .child(text(candidate.part.clone()).font(ty::LABEL_STRONG).color(c.ink))
                .child(cut(text(shown.clone()).font(ty::LABEL).color(c.ink).shrink().min_w(0.0), shown, Cut::Tail))
                .child(el().grow(1.0))
                .child(cut(text(format!("pin {pins}")).font(ty::LABEL).color(c.ink).shrink().min_w(0.0), format!("pin {pins}"), Cut::Tail)),
        );
        if picked {
            let asked = format!("How many volts come in at {} on {net}?", candidate.part);
            let mut form = col().gap(step::S2).px(space::ROW_PAD).pb(step::S3).child(question(s, k, c, asked, format!("volts-{index}"), format!("volts-source-{index}"), "V", |s| s.answer_supply()));
            if let Some(refused) = &s.xray.refused {
                form = form.child(text(refused.clone()).font(ty::LABEL).color(c.error).wrap().role("alert"));
            }
            rows = rows.child(form);
        }
    }
    let mut out = col().child(head).child(rows);
    if s.xray.base.as_ref().is_some_and(|base| !base.report.paths.is_empty()) {
        out = out.child(row().px(step::S4).py(step::S2).child(plain_button(k, "xray-back", "Back", |s| s.xray_stop_asking())));
    }
    out
}

fn body(s: &State, k: &Kit, c: &Colors) -> El {
    let large = s.pcb.as_ref().is_some_and(|pcb| pcb.board().footprints.len() > LARGE_BOARD);
    if s.xray.job.is_some() && s.xray.base.is_none() {
        let detail = if large { "This is a large board, so it can take a minute. You can keep working." } else { "You can keep working while it runs." };
        let seconds = (s.ui.now - s.xray.started).max(0.0);
        return col()
            .child(message(k, c, "Following the power through the copper\u{2026}", detail.to_string(), None))
            .child(col().px(step::S4).gap(step::S2).child(Progress::new(None).build(&kit(c))).child(line(format!("{} s so far", rounded(seconds, 0)), c)).child(row().child(plain_button(k, "xray-stop", "Stop", |s| s.stop_xray()))));
    }
    if s.xray.asking.is_some() {
        return supply_question(s, k, c);
    }
    if let Some(Failure::Other(reason)) = &s.xray.failure {
        return message(k, c, "X-ray could not work this out", reason.clone(), Some(("Try again", |s| s.run_xray())));
    }
    if s.xray.base.is_none() && s.xray.stopped {
        return message(k, c, "Stopped", "Nothing was changed.".to_string(), Some(("Run again", |s| s.run_xray())));
    }
    let mut out = col();
    if s.xray.job.is_some() {
        out = out.child(row().px(step::S4).pt(step::S3).gap(step::S2).items_center().child(state_line(c, hollow(c), "Updating\u{2026}")).child(el().grow(1.0)).child(plain_button(k, "xray-stop", "Stop", |s| s.stop_xray())));
    }
    out.child(results(s, k, c))
}

pub(in crate::shell) fn panel(s: &State, width: f32, height: f32) -> El {
    let c = &s.theme.c;
    let k = super::super::checks::panel_kit(c);
    let header = row()
        .key("xray-header")
        .h(space::HEADER_H)
        .pl(step::S4)
        .pr(step::S2)
        .items_center()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.rule)
        .child(text("X-ray").font(ty::BODY_STRONG).color(c.ink))
        .child(el().grow(1.0))
        .child(icon_button(c, "xray-close".into(), &rune_kit::glyphs::CLOSE, space::ICON_BUTTON, false).label("Close X-ray").help("Close X-ray").on_press(|s: &mut State| s.close_xray()));
    col()
        .key("xray-panel")
        .w(width)
        .h(height)
        .min_w(0.0)
        .child(header)
        .child(scrolled(col().key("xray-body").grow(1.0).min_h(0.0).child(body(s, &k, c))))
}

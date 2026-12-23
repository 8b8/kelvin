use kelvin_engine::xray::ThermalOptions;
use rune::{Cursor, El, col, el, row, text};
use rune_kit::Kit;

use super::super::State;
use super::numbers::WARM_C;
use super::panel::{line, plain_button};
use super::picture::rounded;
use super::solve::Base;
use crate::theme::{Colors, radius, space, step, text as ty};

pub(super) fn verdict(k: &Kit, c: &Colors, base: &Base) -> El {
    let Some(spot) = base.report.hottest.as_ref() else { return col() };
    let warmest = base.hot.first().filter(|_| spot.celsius >= WARM_C);
    let degrees = rounded(spot.celsius, 0);
    let said = match warmest {
        _ if spot.celsius < WARM_C => format!("Nothing gets warm: everything stays within {} \u{b0}C of the room.", (spot.celsius - ThermalOptions::default().ambient_c).ceil().max(1.0)),
        Some(hot) => format!("{} gets warm: {degrees} \u{b0}C.", hot.part),
        None => format!("The board gets warm: {degrees} \u{b0}C."),
    };
    let mut body = col().key("xray-verdict").gap(step::S1).label(said.clone()).child(text(said).font(ty::BODY_STRONG).color(c.ink).wrap()).child(line("In a 25 \u{b0}C room, in still air.".to_string(), c));
    if let Some(hot) = warmest {
        let area = hot.bounds;
        body = body.child(row().child(plain_button(k, "xray-show-hot", &format!("Show {}", hot.part), move |s| s.xray_show_area(area))));
    }
    body
}

pub(super) fn rows(c: &Colors, base: &Base) -> El {
    let mut list = col().key("xray-hot-rows").px(step::S2).role("listbox").label("Parts, warmest first");
    for (at, hot) in base.hot.iter().enumerate() {
        let said = format!("{} \u{b0}C", rounded(hot.celsius, 0));
        let area = hot.bounds;
        list = list.child(
            row()
                .key(format!("xray-hot-{at}"))
                .h(space::ROW_H)
                .px(space::ROW_PAD)
                .gap(step::S2)
                .items_center()
                .radius(radius::ROW)
                .hover(c.hover)
                .press(c.pressed)
                .cursor(Cursor::Pointer)
                .role("option")
                .label(format!("{}, {said}", hot.part))
                .focusable(true)
                .on_press(move |s: &mut State| s.xray_show_area(area))
                .child(text(hot.part.clone()).font(ty::LABEL).color(c.ink))
                .child(el().grow(1.0))
                .child(text(said).font(ty::FIGURE).color(c.ink)),
        );
    }
    let title = row().h(space::FIELD_H).px(step::S4).items_center().child(text("Parts, warmest first").font(ty::LABEL).color(c.ink));
    col().child(title).child(list)
}

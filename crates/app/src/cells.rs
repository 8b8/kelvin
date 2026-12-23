use rune::{El, TextEdit, col, row, text, text_input};

use crate::theme::{Colors, motion, radius, space, text as ty};

pub(crate) const ROW_H: f32 = 28.0;

pub(crate) type At = (usize, usize);

pub(crate) fn selected_edit(content: impl Into<String>) -> TextEdit {
    let mut edit = TextEdit::new(content);
    edit.set_selection(0, edit.text.len());
    edit.focused = true;
    edit
}

pub(crate) fn typed_edit(typed: Option<&str>, shown: &str) -> TextEdit {
    let Some(typed) = typed else { return selected_edit(shown) };
    let mut edit = TextEdit::new(typed);
    edit.focused = true;
    edit
}

pub(crate) fn step(active: At, rows: isize, columns: isize, size: At) -> At {
    let row = (active.0 as isize + rows).clamp(0, size.0 as isize - 1) as usize;
    let column = (active.1 as isize + columns).clamp(0, size.1 as isize - 1) as usize;
    (row, column)
}

pub(crate) fn editor(edit: &TextEdit, key: &'static str, label: &str, invalid: bool, c: &Colors) -> El {
    text_input(edit, ty::FIGURE)
        .color(if invalid { c.error } else { c.ink })
        .key(key)
        .label(if invalid { format!("{label}, invalid value") } else { label.to_owned() })
        .single_line()
        .px(space::ROW_PAD)
        .py(3.0)
        .radius(radius::TIP)
        .fill(c.well)
        .border(1.0, if invalid { c.error } else { c.accent })
        .caret(c.accent, c.accent_wash)
}

pub(crate) fn frame(key: String, active: bool, c: &Colors) -> El {
    row()
        .key(key)
        .h(ROW_H - 2.0)
        .px(space::ROW_PAD)
        .items_center()
        .radius(radius::TIP)
        .fill(if active { c.active } else { rune::Color::TRANSPARENT })
        .hover(c.hover)
        .press(c.pressed)
        .motion(motion::FAST)
        .focusable(active)
        .role("button")
}

pub(crate) fn grid_row(wash: rune::Color, c: &Colors) -> El {
    row().h(ROW_H).items_center().px(8.0).fill(wash).border_sides([0.0, 0.0, 0.5, 0.0], c.rule)
}

pub(crate) fn head_row(height: f32, c: &Colors) -> El {
    row().h(height).px(8.0).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.edge)
}

pub(crate) fn empty(title: &'static str, hint: &'static str, c: &Colors) -> El {
    col().grow(1.0).center().gap(4.0).child(text(title).font(ty::BODY_STRONG).color(c.ink)).child(text(hint).font(ty::LABEL).color(c.ink_muted))
}

pub(crate) fn summary_bar(c: &Colors) -> El {
    row().h(44.0).px(16.0).gap(24.0).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.rule)
}

pub(crate) fn fact(label: &'static str, value: String, warn: bool, c: &Colors) -> El {
    let shown = if value.is_empty() { "none".to_owned() } else { value.clone() };
    row()
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .child(text(label).font(ty::LABEL).color(c.ink_muted))
        .child(text(shown).font(ty::FIGURE).color(if warn { c.error } else { c.ink }).truncate().help_when_truncated(value))
}

pub(crate) fn outcome(status: Option<&(String, bool)>, changed: bool) -> (Option<String>, bool) {
    match status {
        Some((text, error)) => (Some(text.clone()), *error),
        None => (changed.then(|| "OK writes the changes as one step.".to_owned()), false),
    }
}

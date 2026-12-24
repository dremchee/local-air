use super::View;
use crate::{
    kit::{
        theme::{TABS, WIDTH},
        Column,
    },
    log::Entry,
};
use egui::{pos2, Rect, ScrollArea, Ui, UiBuilder};

/// `theirs` is the journal of the monitor while the display shows it.
pub(super) fn draw(ui: &mut Ui, view: &mut View, ours: &[Entry], theirs: Option<&[Entry]>) {
    let mut head = Column::at(ui, TABS);
    if !head.group(&mut view.folded, "Messages") {
        return;
    }
    if theirs.is_some() {
        let clicked = head.tabs(&["Monitor", "Simulator"], usize::from(view.own_log));
        if let Some(i) = clicked {
            view.own_log = i == 1;
            view.unfolded = None;
        }
    }
    let area = Rect::from_min_max(pos2(0., head.end()), pos2(WIDTH, view.bottom()));
    let log = theirs.filter(|_| !view.own_log).unwrap_or(ours);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
    // Nothing that scrolls away shows over the line.
    ui.set_clip_rect(area);
    if log.is_empty() {
        let mut column = Column::new(&mut ui);
        column.space(7.);
        column
            .note("No messages yet. Write one from the code of a screen with air_journal::report!");
        return;
    }
    ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(&mut ui, |ui| {
            let mut column = Column::new(ui);
            for (i, entry) in log.iter().enumerate() {
                let open = view.unfolded == Some(i);
                if column.entry(i, entry, open) {
                    view.unfolded = (!open).then_some(i);
                    column.ui.ctx().request_repaint();
                }
            }
            column.finish();
        });
}

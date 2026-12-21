use crate::input::geometry::point;
use crate::locale::{Key, Locale};
use crate::settings;
use crate::ui::{typography, Color32};
use crate::Preview;
use air_ui::widget::list::{Item, Line, Node, Tone};

#[test]
fn the_measured_height_is_the_painted_one_before_and_after_the_first_frame() {
    let mut ui = Preview::new().unwrap();
    let width = settings::WIDTH - 2. * settings::INSET;
    let measured = |ui: &Preview| {
        Locale::ALL.map(|locale| {
            let note = locale.text(Key::AirStandardNote);
            // Two paragraphs and a hard break cover every kind of line end.
            [note.to_owned(), format!("{note}\n\n{note}\n{note}")]
                .map(|text| ui.app.text.height(typography::NOTE, &text, width))
        })
    };
    let before = measured(&ui);
    ui.render(&mut vec![[0; 4]; crate::SIDE * crate::SIDE])
        .unwrap();
    assert_eq!(measured(&ui), before);
    let mut painted = Vec::new();
    let _ = ui.egui.ctx.run_ui(Default::default(), |ui| {
        painted = Locale::ALL
            .iter()
            .map(|locale| {
                let note = locale.text(Key::AirStandardNote);
                [note.to_owned(), format!("{note}\n\n{note}\n{note}")].map(|text| {
                    typography::NOTE
                        .layout(ui.painter(), &text, width, Color32::GRAY)
                        .height
                })
            })
            .collect();
    });
    assert_eq!(painted, before);
}

#[test]
fn a_row_below_a_paragraph_answers_taps_where_it_is_painted() {
    let ui = Preview::new().unwrap();
    for (text, lines) in [("Short", 1.), ("One\nTwo\nThree", 3.)] {
        let row = Item::new(Line::Custom, ());
        let list = Node::column(vec![
            Node::paragraph(text.into(), Tone::Muted, &ui.app.text),
            row.into(),
        ])
        .list(settings::LIST.min, settings::WIDTH);
        let top = settings::TOP + lines * typography::NOTE.leading + settings::GAP;
        assert_eq!(list.row(1).min.y, top);
        assert!(list
            .tap(point(360., top + 1.), point(360., top + 1.))
            .is_some());
        assert!(list
            .tap(point(360., top - 1.), point(360., top - 1.))
            .is_none());
    }
}

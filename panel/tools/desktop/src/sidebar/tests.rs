use super::*;
use crate::Demo;
use egui::{Event, PointerButton};
use std::path::Path;

struct Panel {
    demo: Demo,
    controls: Controls,
    sidebar: Sidebar,
    log: Vec<Entry>,
}

impl Panel {
    fn new() -> Option<Self> {
        let Some(dir) = std::env::var_os("DEMO_DATA") else {
            eprintln!("Run scripts/preview-mac.sh --check with the simulated day");
            return None;
        };
        let mut demo = Demo::with_controls(Path::new(&dir)).unwrap();
        let controls = demo.controls.take().unwrap();
        let mut panel = Self {
            demo,
            controls,
            sidebar: Sidebar::new(),
            log: Vec::new(),
        };
        // Drawing alone leaves the recorded readings as they are.
        let before = panel.demo.state.clone();
        assert!(!panel.draw());
        assert_eq!(panel.demo.state, before);
        Some(panel)
    }

    fn draw(&mut self) -> bool {
        self.sidebar.draw(
            [WIDTH as usize, 720],
            1.,
            &mut self.controls,
            &mut self.demo.ui.app,
            &mut self.demo.state,
            &self.log,
            Default::default(),
        )
    }

    fn click(&mut self, x: f32, y: f32) -> bool {
        let pos = pos2(x, y);
        self.sidebar.canvas.input(Event::PointerMoved(pos));
        let mut changed = self.draw();
        for pressed in [true, false] {
            self.sidebar.canvas.input(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            changed |= self.draw();
        }
        changed
    }
}

#[test]
fn a_click_picks_an_option_and_moves_a_slider() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    // The middle of the CO2 slider.
    assert!(panel.click(135., 306.));
    assert_eq!(reading(&panel.demo.state, 2), Some(2700.));
    // Open the first list, PM2.5, and take the second option.
    assert!(!panel.click(290., 90.));
    assert!(panel.click(290., 160.));
    assert!(Controls::sensor(&panel.demo.state, 0) != Sensor::Live);
}

#[test]
fn a_folded_group_moves_the_next_one_up() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    // Fold PM2.5 and tVOC. The CO2 slider then stands 64 points higher.
    assert!(!panel.click(60., 90.));
    assert!(!panel.click(60., 150.));
    assert_eq!(panel.sidebar.view.folded, ["PM2.5", "tVOC"]);
    assert!(panel.click(135., 242.));
    assert_eq!(reading(&panel.demo.state, 2), Some(2700.));
    assert!(!panel.click(60., 90.));
    assert_eq!(panel.sidebar.view.folded, ["tVOC"]);
}

#[test]
fn each_screen_opens_and_gets_the_dot() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    for i in [1, 2, 3, 4, 5, 0] {
        let x = if i % 2 == 0 { 40. } else { 190. };
        assert!(panel.click(x, 612. + 40. * (i / 2) as f32));
        assert_eq!(shown_screen(&panel.demo.ui.app), Some(i), "{}", NAMES[i]);
    }
}

#[test]
fn the_wheel_scrolls_a_long_log() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    for i in 0..40 {
        panel.log.push(Entry {
            time: "12:00:00".into(),
            area: "ui".into(),
            message: format!("Message {i}"),
        });
    }
    panel.sidebar.view.tab = Tab::Logs;
    for _ in 0..3 {
        panel.draw();
    }
    // The newest entry is in view. The wheel goes back to the older ones.
    let newest = panel.sidebar.canvas.pixels.clone();
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(150., 300.)));
    panel.sidebar.canvas.input(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., 200.),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    for _ in 0..3 {
        panel.draw();
    }
    let row = |y: usize| y * WIDTH as usize;
    let list = row(140)..row(500);
    assert!(panel.sidebar.canvas.pixels[list.clone()] != newest[list]);
    let below = row(570)..row(720);
    assert!(panel.sidebar.canvas.pixels[below.clone()] == newest[below]);
}

#[test]
fn the_project_tab_asks_for_a_folder() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    panel.sidebar.view.tab = Tab::Project;
    panel.draw();
    // "Open…" while no project is open.
    panel.click(36., 188.);
    assert_eq!(panel.sidebar.take_action(), Some(project::Action::Open));
    assert_eq!(panel.sidebar.take_action(), None);
}

#[test]
fn the_project_tab_does_not_fold_its_group_of_the_same_name() {
    let Some(mut panel) = Panel::new() else {
        return;
    };
    panel.click(312., 31.);
    assert!(panel.sidebar.view.tab == Tab::Project);
    assert!(panel.sidebar.view.folded.is_empty());
}

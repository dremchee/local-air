use super::{
    screens::{shown_screen, NAMES},
    *,
};
use crate::{controls::Sensor, Demo};
use air_display::nav::Page;
use egui::{Event, PointerButton};
use std::path::Path;

struct Panel {
    demo: Demo,
    controls: Controls,
    sidebar: Sidebar,
    log: Vec<Entry>,
}

impl Panel {
    fn new() -> Self {
        let dir = std::env::var_os("DEMO_DATA").expect("DEMO_DATA names the simulated day");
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
        panel
    }

    fn draw(&mut self) -> bool {
        self.draw_with(Default::default())
    }

    fn draw_with(&mut self, info: project::Info) -> bool {
        self.sidebar.draw(
            [WIDTH as usize, 720],
            1.,
            &mut self.controls,
            &mut self.demo.ui.app,
            &mut self.demo.state,
            &self.log,
            info,
        )
    }

    fn click(&mut self, x: f32, y: f32) -> bool {
        self.click_with(x, y, Default::default())
    }

    fn click_with(&mut self, x: f32, y: f32, info: project::Info) -> bool {
        let pos = pos2(x, y);
        self.sidebar.canvas.input(Event::PointerMoved(pos));
        let mut changed = self.draw_with(info);
        for pressed in [true, false] {
            self.sidebar.canvas.input(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            changed |= self.draw_with(info);
        }
        changed
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_click_picks_an_option_and_moves_a_slider() {
    let mut panel = Panel::new();
    // The middle of the PM2.5 slider.
    assert!(panel.click(135., 196.));
    assert_eq!(reading(&panel.demo.state, 0), Some(250.));
    // Open its list of states and take the second one.
    assert!(!panel.click(290., 124.));
    assert!(panel.click(290., 194.));
    assert!(Controls::sensor(&panel.demo.state, 0) != Sensor::Live);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_folded_group_moves_the_next_one_up() {
    let mut panel = Panel::new();
    // Fold PM2.5 and tVOC. The CO2 slider then stands right below them.
    assert!(!panel.click(60., 80.));
    assert!(!panel.click(60., 120.));
    assert_eq!(panel.sidebar.view.folded, ["PM2.5", "tVOC"]);
    assert!(panel.click(135., 276.));
    assert_eq!(reading(&panel.demo.state, 2), Some(2700.));
    assert!(!panel.click(60., 80.));
    assert_eq!(panel.sidebar.view.folded, ["tVOC"]);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn each_screen_opens_from_the_list_at_the_bottom() {
    let mut panel = Panel::new();
    for i in [1, 2, 3, 4, 5, 0] {
        assert!(!panel.click(320., 696.));
        panel.draw();
        // The list opens upwards.
        assert!(panel.click(300., 508. + 30. * i as f32));
        panel.draw();
        assert_eq!(shown_screen(&panel.demo.ui.app), Some(i), "{}", NAMES[i]);
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_page_without_a_name_in_the_list_stands_last() {
    let mut panel = Panel::new();
    panel.demo.ui.app.navigation.page = Page::Quick;
    // The seventh item is the page itself, so nothing changes.
    for (y, page) in [(658., Page::Quick), (469., Page::Sensors)] {
        panel.click(320., 696.);
        panel.draw();
        assert_eq!(panel.click(300., y), page == Page::Sensors);
        panel.draw();
        assert!(panel.demo.ui.app.navigation.page == page);
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn the_wheel_scrolls_a_long_log() {
    let mut panel = Panel::new();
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
    let below = row(674)..row(720);
    assert!(panel.sidebar.canvas.pixels[below.clone()] == newest[below]);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn the_errors_of_a_build_open_in_full() {
    let mut panel = Panel::new();
    for area in ["project", "build", "project"] {
        panel.log.push(Entry {
            time: "12:00:00".into(),
            area: area.into(),
            message: "First\nSecond".into(),
        });
    }
    assert!(panel.log[1].line().ends_with(": First"));
    let mut monitor = crate::monitor::Monitor::default();
    monitor.facts.push(("Address", "192.168.1.5".into()));
    let info = project::Info {
        monitor: Some(&monitor),
        ..Default::default()
    };
    panel.sidebar.open_errors(&panel.log);
    panel.draw_with(info);
    assert_eq!(panel.sidebar.view.unfolded, Some(1));
    // Both the active and inactive log tabs keep their appearance on hover.
    let tabs = 105 * WIDTH as usize..140 * WIDTH as usize;
    let original = panel.sidebar.canvas.pixels[tabs.clone()].to_vec();
    for x in [125., 45.] {
        panel
            .sidebar
            .canvas
            .input(Event::PointerMoved(pos2(x, 120.)));
        panel.draw_with(info);
        assert!(panel.sidebar.canvas.pointing);
        assert!(panel.sidebar.canvas.pixels[tabs.clone()] == original);
    }
    assert!(panel.sidebar.view.own_log);
    panel.click_with(45., 120., info);
    panel.draw_with(info);
    assert!(!panel.sidebar.view.own_log);
    assert!(panel.sidebar.canvas.pixels[tabs] != original);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn the_project_tab_asks_for_a_folder() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Project;
    panel.draw();
    // "Open…" while no project is open.
    panel.click(36., 172.);
    assert_eq!(panel.sidebar.take_action(), Some(project::Action::Open));
    assert_eq!(panel.sidebar.take_action(), None);
}

/// An open project folder.
fn opened() -> project::Info<'static> {
    project::Info {
        path: Some(Path::new("/tmp/mine")),
        folder: true,
        ..Default::default()
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn an_upload_needs_a_connected_monitor() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Project;
    // Open the list under Package and take its second item.
    let mut asked = |info| {
        panel.click_with(250., 172., info);
        panel.draw_with(info);
        panel.click_with(250., 239., info);
        let action = panel.sidebar.take_action();
        panel.sidebar.canvas.close_popups();
        panel.draw_with(info);
        action
    };
    let mut info = opened();
    assert_eq!(asked(info), Some(project::Action::Connect));
    let silent = crate::monitor::Monitor::default();
    info.monitor = Some(&silent);
    assert_eq!(asked(info), None);
    let mut monitor = crate::monitor::Monitor::default();
    monitor.facts.push(("Address", "192.168.1.5".into()));
    info.monitor = Some(&monitor);
    assert_eq!(asked(info), Some(project::Action::Upload));
    info.packing = true;
    assert_eq!(asked(info), None);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn the_folder_of_the_project_opens_in_the_finder() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Project;
    panel.click_with(32., 124., opened());
    assert_eq!(panel.sidebar.take_action(), Some(project::Action::Reveal));
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn the_project_tab_does_not_fold_its_group_of_the_same_name() {
    let mut panel = Panel::new();
    panel.click(312., 31.);
    assert!(panel.sidebar.view.tab == Tab::Project);
    assert!(panel.sidebar.view.folded.is_empty());
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn demo_is_reachable_from_the_sensors_tab_while_searching() {
    let mut panel = Panel::new();
    let monitor = crate::monitor::Monitor::default();
    let info = project::Info {
        waiting: true,
        monitor: Some(&monitor),
        ..Default::default()
    };
    panel.draw_with(info);
    panel.click_with(150., 696., info);
    assert_eq!(
        panel.sidebar.take_action(),
        Some(project::Action::Disconnect)
    );
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn closing_a_folder_or_sample_is_separate_from_device_removal() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Project;
    for folder in [true, false] {
        let info = project::Info { folder, ..opened() };
        panel.draw_with(info);
        panel
            .sidebar
            .canvas
            .input(Event::PointerMoved(pos2(328., 124.)));
        panel.draw_with(info);
        assert!(panel.sidebar.canvas.pointing);
        panel.click_with(328., 124., info);
        assert_eq!(panel.sidebar.take_action(), Some(project::Action::Close));
    }
    let packing = project::Info {
        packing: true,
        ..opened()
    };
    panel.draw_with(packing);
    panel.click_with(328., 124., packing);
    assert!(!panel.sidebar.canvas.pointing);
    assert_eq!(panel.sidebar.take_action(), None);
    panel.draw();
    panel.click(328., 124.);
    assert_eq!(panel.sidebar.take_action(), None);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn hovering_a_choice_lights_only_its_rounded_hit_area() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Network;
    panel.draw();
    let pixel =
        |panel: &Panel, x: usize, y: usize| panel.sidebar.canvas.pixels[y * WIDTH as usize + x];
    let plain = pixel(&panel, 315, 112);
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(285., 124.)));
    panel.draw();
    assert!(panel.sidebar.canvas.pointing);
    assert_ne!(pixel(&panel, 315, 112), plain);
    assert_eq!(pixel(&panel, 343, 108), plain);
    assert_eq!(pixel(&panel, 24, 112), plain);
    panel.sidebar.canvas.input(Event::PointerGone);
    panel.draw();
    // As in the window, let the pointer release request its final repaint.
    if panel.sidebar.canvas.pending(std::time::Instant::now()) {
        panel.draw();
    }
    assert_eq!(pixel(&panel, 315, 112), plain);
    assert!(!panel.sidebar.canvas.pointing);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn an_open_choice_stays_lit_until_the_list_closes() {
    let mut panel = Panel::new();
    let trigger = |panel: &Panel| {
        let row = 124 * WIDTH as usize;
        panel.sidebar.canvas.pixels[row + 315..row + 344].to_vec()
    };
    let plain = trigger(&panel);
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(290., 124.)));
    panel.draw();
    let lit = trigger(&panel);
    assert_ne!(lit, plain);
    panel.click(290., 124.);
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(290., 194.)));
    panel.draw();
    assert_eq!(trigger(&panel), lit);
    panel.click(290., 162.);
    panel.draw();
    assert_eq!(trigger(&panel), plain);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_group_heading_has_a_hand_and_no_hover_background() {
    let mut panel = Panel::new();
    panel.sidebar.view.tab = Tab::Network;
    panel.draw();
    let row = 80 * WIDTH as usize;
    let label = row + 16..row + 300;
    let plain = panel.sidebar.canvas.pixels[label.clone()].to_vec();
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(80., 80.)));
    panel.draw();
    assert!(panel.sidebar.canvas.pointing);
    assert_eq!(panel.sidebar.canvas.pixels[label], plain);
    panel
        .sidebar
        .canvas
        .input(Event::PointerMoved(pos2(55., 124.)));
    panel.draw();
    assert!(!panel.sidebar.canvas.pointing);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn navigation_tabs_keep_their_appearance_on_hover_and_move_the_line_on_click() {
    let mut panel = Panel::new();
    let end = (WIDTH * TABS) as usize;
    let original = panel.sidebar.canvas.pixels[..end].to_vec();
    for x in [45., 120., 195., 250., 310.] {
        panel
            .sidebar
            .canvas
            .input(Event::PointerMoved(pos2(x, 30.)));
        panel.draw();
        assert!(panel.sidebar.canvas.pointing, "x={x}");
        assert!(panel.sidebar.canvas.pixels[..end] == original);
    }
    panel.click(195., 30.);
    panel.draw();
    assert!(panel.sidebar.view.tab == Tab::Device);
    assert!(panel.sidebar.canvas.pixels[..end] != original);
}

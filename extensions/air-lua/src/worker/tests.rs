use crate::{
    tests::{folder, Folder},
    Inputs, Reading, Status, CAPABILITIES,
};
use air_package::{screen::Element, Problem};
use air_sensors::Sensor;
use air_worker::{Event, Host, Limits, Tap};
use std::process::Command;
use std::time::{Duration, Instant};

/// Not a test: the worker process of the tests below.
#[test]
#[ignore = "the other tests start it"]
fn worker_process() {
    let _ = super::serve();
}

fn worker() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "worker::tests::worker_process", "--ignored"]);
    command
}

const HEAD: &str = "local air = require('air') local ui = air.ui\n";

/// A started add-on and its folder, which a restart reads again.
fn start(main: &str, turn: Duration) -> Result<(Folder, Host), Vec<Problem>> {
    let folder = folder(&format!("{HEAD}{main}"));
    let limits = Limits {
        turn,
        load: Duration::from_secs(20),
        grace: Duration::from_millis(500),
    };
    let mut host = Host::start(&folder.0, &CAPABILITIES, limits, worker, Instant::now())?;
    match next(&mut host) {
        Event::Loaded => Ok((folder, host)),
        Event::Failed(problems) => Err(problems),
        other => panic!("{other:?}"),
    }
}

/// A turn long enough for a busy computer.
const LONG: Duration = Duration::from_secs(20);

fn next(host: &mut Host) -> Event {
    let start = Instant::now();
    loop {
        if let Some(event) = host.poll(Instant::now()) {
            return event;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "no event");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn turn(host: &mut Host, co2: f64) -> Event {
    let reading = Reading {
        status: Status::Ok,
        value: Some(co2),
    };
    let inputs = Inputs {
        sensors: vec![(Sensor::Co2, reading)],
        settings: Vec::new(),
        russian: false,
        clock: None,
    };
    host.turn(inputs, Some(0), Instant::now());
    next(host)
}

/// The text of the only component of the only screen.
fn text(event: Event) -> String {
    match event {
        Event::Turned {
            views, problems, ..
        } => {
            assert_eq!(problems, []);
            match &views[0].1.element {
                Element::Text { text, .. } => text.en.clone(),
                other => panic!("{other:?}"),
            }
        }
        other => panic!("{other:?}"),
    }
}

/// Lua cannot interrupt this search: it is a single instruction.
const HANG: &str = "string.find(string.rep('a', 60), string.rep('.-', 30) .. 'b')";

fn counter(hang: &str) -> String {
    format!(
        "local n = 0
air.screen('main', {{
view = function(ctx)
if ctx.sensors.co2.value > 5000 then
{hang}
end
n = n + 1
return ui.text(n .. ' ' .. ctx.sensors.co2.value) end }})"
    )
}

#[test]
fn a_program_answers_from_its_process() {
    let (_folder, mut host) = start(&counter(""), LONG).unwrap();
    assert_ne!(host.process(), Some(std::process::id()));
    assert_eq!(text(turn(&mut host, 700.)), "1 700.0");
    assert_eq!(text(turn(&mut host, 800.)), "2 800.0");
    assert!(!host.busy());
}

#[test]
fn a_tap_logs_and_asks_for_an_action() {
    let (_folder, mut host) = start(
        "air.screen('main', {
view = function() return ui.canvas { width = 100, height = 50, draw = function(c) c:hit('all', 0, 0, 100, 50) end } end,
tap = function(ctx, event) air.log(event.id, event.x) air.openHistory('co2', '30d') end })",
        LONG,
    )
    .unwrap();
    turn(&mut host, 700.);
    host.tap(Tap {
        screen: 0,
        id: "all".into(),
        at: [5., 6.],
    });
    let Event::Turned { actions, .. } = turn(&mut host, 700.) else {
        panic!("no answer")
    };
    assert_eq!(actions.len(), 1);
    let log = host.take_log();
    assert_eq!(log[0].place, "main.lua:4");
    assert_eq!(log[0].text, "all 5.0");
}

#[test]
fn a_search_without_end_is_stopped_with_its_line() {
    let (_folder, mut host) = start(&counter(HANG), Duration::from_millis(1500)).unwrap();
    turn(&mut host, 700.);
    let asked = Instant::now();
    let Event::Lost { problem, restarts } = turn(&mut host, 6000.) else {
        panic!("it did not hang")
    };
    assert!(asked.elapsed() < Duration::from_secs(5));
    assert_eq!(problem.file, "main.lua:6");
    assert!(restarts);
    // A new process begins with fresh variables.
    assert!(matches!(next(&mut host), Event::Loaded));
    assert_eq!(text(turn(&mut host, 900.)), "1 900.0");
}

#[test]
fn a_killed_worker_starts_again_and_then_stays_off() {
    let (_folder, mut host) = start(&counter(""), LONG).unwrap();
    for time in 1..=3 {
        let process = host.process().unwrap().to_string();
        let kill = Command::new("kill").args(["-9", &process]).status();
        assert!(kill.unwrap().success());
        let Event::Lost { restarts, .. } = next(&mut host) else {
            panic!("it survived")
        };
        assert_eq!(restarts, time < 3);
        if restarts {
            assert!(matches!(next(&mut host), Event::Loaded));
            assert_eq!(text(turn(&mut host, 700.)), "1 700.0");
        }
    }
    assert_eq!(host.process(), None);
    assert!(host.poll(Instant::now()).is_none());
}

#[test]
fn memory_and_loops_are_errors_of_the_program() {
    for (code, message) in [
        (
            "local t = {} while true do t[#t + 1] = string.rep('x', 100000) .. #t end",
            "memory",
        ),
        ("while true do end", "endless loop"),
    ] {
        let (_folder, mut host) = start(&counter(code), LONG).unwrap();
        turn(&mut host, 700.);
        let process = host.process();
        let Event::Turned {
            problems, views, ..
        } = turn(&mut host, 6000.)
        else {
            panic!("the process ended")
        };
        assert!(views.is_empty());
        assert!(problems[0].message.contains(message), "{}", problems[0]);
        assert_eq!(problems[0].file, "main.lua:6", "{}", problems[0]);
        assert_eq!(text(turn(&mut host, 700.)), "2 700.0");
        assert_eq!(host.process(), process, "the same process goes on");
    }
}

#[test]
fn a_broken_entry_fails_with_its_line() {
    let problems = start("air.log('before')\nair.screen(", LONG).err().unwrap();
    assert!(problems[0].file.starts_with("main.lua:"), "{}", problems[0]);
}

#[test]
fn a_program_that_is_no_worker_is_refused() {
    let folder = folder(&format!("{HEAD}{}", counter("")));
    for program in ["/usr/bin/true", "/usr/bin/yes"] {
        let command = move || Command::new(program);
        let limits = Limits::default();
        let now = Instant::now();
        let mut host = Host::start(&folder.0, &CAPABILITIES, limits, command, now).unwrap();
        // `yes` never answers. Its time is up without waiting for it here.
        let event = match host.poll(now + Duration::from_secs(60)) {
            Some(event) => event,
            None => next(&mut host),
        };
        assert!(matches!(event, Event::Failed(_)), "{event:?}");
    }
}

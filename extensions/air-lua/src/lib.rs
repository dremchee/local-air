//! Runs add-ons of API 2: `main.lua` declares screens, settings, tiles and
//! handlers, and this crate turns them into a [`Package`] that the panel
//! shows like any other. See `docs/LUA-CANVAS.md`.
//!
//! `lair check` calls it directly. The simulator runs [`serve`] in a process
//! of its own, because the limits below cannot stop everything: a text
//! pattern, for example, may search for hours within one instruction. No
//! firmware links this crate yet.
mod convert;
mod worker;

use air_package::api2::{self, Action as Permitted, Capability, Instance, Period, Request};
use air_package::{canvas, Kind, Node, Package, Problem, Setting, Value};
use air_sensors::Sensor;
use air_worker::{wire::View, Lines, LOG, LOGS};
pub use air_worker::{Action, Inputs, Message, Reading, Status};
use convert::Tree;
use mlua::{Function, HookTriggers, Lua, LuaOptions, StdLib, Table, VmState};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};
pub use worker::serve;

/// What this host can do for an add-on.
pub const CAPABILITIES: [Capability; 4] = [
    Capability::Lua,
    Capability::Ui,
    Capability::Canvas,
    Capability::HistoryOpen,
];
const MEMORY: usize = 16 * 1024 * 1024;
/// Instructions between two looks at the budget, and the looks one callback
/// may take.
const STEP: u32 = 1000;
const STEPS: u32 = 2000;
/// Whether `dir` holds an add-on that this crate runs. One that cannot be
/// read is left to [`Package::load`], which reports why.
pub fn runs(dir: &Path) -> bool {
    std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|manifest| manifest["api"] == api2::API)
}

/// What the callbacks share with the functions they call.
#[derive(Default)]
struct Shared {
    entry: String,
    steps: Cell<u32>,
    /// The last line of the entry that ran. A worker reads it when a callback
    /// hangs.
    line: Arc<AtomicU32>,
    callback: Cell<&'static str>,
    log: RefCell<Vec<Message>>,
}

impl Shared {
    fn spent(&self) -> bool {
        self.steps.get() > STEPS
    }
}

/// A loaded add-on.
pub struct Addon {
    /// Its bodies are empty until [`Addon::view`] builds them.
    pub package: Package,
    /// Declared before `lua`, so its tables go first.
    entry: Table,
    lua: Lua,
    shared: Rc<Shared>,
    declared: api2::Manifest,
    instance: Instance,
    /// The inputs of the last update.
    inputs: Option<Inputs>,
    /// The declarations as `air.lua` collected them.
    tables: serde_json::Value,
    lines: Lines,
}

fn out_of_time() -> mlua::Error {
    mlua::Error::runtime("the callback takes too long, is there an endless loop?")
}

/// The line of the add-on that runs now, whatever helper it called. In
/// `return ui.text(...)` the helper takes the place of the add-on on the
/// stack, so the last line that ran stands in for it.
fn line(lua: &Lua, shared: &Shared) -> u32 {
    for level in 0..32 {
        let found = lua.inspect_stack(level, |debug| {
            if own(debug, &shared.entry) {
                return debug.current_line().map(|line| line as u32);
            }
            debug
                .is_tail_call()
                .then(|| shared.line.load(Ordering::Relaxed))
        });
        match found {
            Some(Some(line)) => return line,
            Some(None) => {}
            None => break,
        }
    }
    shared.line.load(Ordering::Relaxed)
}

/// Whether the function on the stack is written in the entry.
fn own(debug: &mlua::debug::Debug, entry: &str) -> bool {
    let source = debug.source().source;
    source.is_some_and(|source| source.strip_prefix('@') == Some(entry))
}

impl Addon {
    /// Check the manifest in `dir`, run the entry and collect what it
    /// declares.
    pub fn load(dir: &Path) -> Result<Self, Vec<Problem>> {
        Self::load_with(dir, Default::default(), &mut Vec::new())
    }

    /// Load an add-on that keeps its current line in `line`. Without an
    /// add-on its messages go to `log`.
    fn load_with(
        dir: &Path,
        line: Arc<AtomicU32>,
        log: &mut Vec<Message>,
    ) -> Result<Self, Vec<Problem>> {
        let declared = api2::Manifest::load(dir, &CAPABILITIES)?;
        let source = std::fs::read_to_string(dir.join(&declared.entry)).map_err(|error| {
            vec![Problem {
                code: "bad_source",
                file: declared.entry.clone(),
                path: String::new(),
                message: error.to_string(),
            }]
        })?;
        let shared = Rc::new(Shared {
            entry: declared.entry.clone(),
            line,
            ..Default::default()
        });
        shared.callback.set("load");
        let loaded = Self::register(dir, declared, &shared, &source);
        if loaded.is_err() {
            *log = shared.log.take();
        }
        loaded
    }

    fn register(
        dir: &Path,
        declared: api2::Manifest,
        shared: &Rc<Shared>,
        source: &str,
    ) -> Result<Self, Vec<Problem>> {
        let started = Self::start(&declared, shared, source);
        let (lua, entry) = started.map_err(|error| vec![problem(shared, &error)])?;
        let (tables, lines) = Self::declarations(&declared, shared, &entry)?;
        Ok(Self {
            package: air_worker::package(dir, &declared, &tables, &lines)?,
            entry,
            lua,
            shared: shared.clone(),
            instance: Instance::new(&declared, declared.permissions.clone(), 0),
            declared,
            inputs: None,
            tables,
            lines,
        })
    }

    /// What the entry declared, with the lines of its settings.
    fn declarations(
        declared: &api2::Manifest,
        shared: &Shared,
        entry: &Table,
    ) -> Result<(serde_json::Value, Lines), Vec<Problem>> {
        shared.steps.set(0);
        let tables = entry
            .get::<Function>("declared")
            .and_then(|function| function.call::<mlua::Value>(()))
            .map_err(|error| vec![problem(shared, &error)])?;
        let tree = Tree::read(&tables, "").map_err(|message| {
            vec![Problem {
                code: "lua",
                file: format!("{}:0", declared.entry),
                path: String::new(),
                message,
            }]
        })?;
        let lines = Lines {
            entry: declared.entry.clone(),
            settings: tree.lines,
            ..Default::default()
        };
        Ok((tree.value, lines))
    }

    /// Prepare the language and run the entry.
    fn start(
        declared: &api2::Manifest,
        shared: &Rc<Shared>,
        source: &str,
    ) -> mlua::Result<(Lua, Table)> {
        let libraries = StdLib::MATH | StdLib::STRING | StdLib::TABLE | StdLib::UTF8;
        let lua = Lua::new_with(libraries, LuaOptions::default())?;
        lua.set_memory_limit(MEMORY)?;
        let budget = shared.clone();
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(STEP).every_line(),
            move |_, debug| {
                if debug.event() == mlua::debug::DebugEvent::Line {
                    if own(debug, &budget.entry) {
                        let line = debug.current_line().unwrap_or_default();
                        budget.line.store(line as u32, Ordering::Relaxed);
                    }
                    return Ok(VmState::Continue);
                }
                budget.steps.set(budget.steps.get() + 1);
                if budget.spent() {
                    return Err(out_of_time());
                }
                Ok(VmState::Continue)
            },
        )?;
        let host = lua.create_table()?;
        let sensors = lua.create_table()?;
        for sensor in &declared.permissions.sensors {
            sensors.set(sensor.key(), true)?;
        }
        host.set("sensors", sensors)?;
        let has = lua.create_table()?;
        for capability in &declared.requires {
            has.set(capability.key(), true)?;
        }
        host.set("has", has)?;
        host.set("max_side", canvas::MAX_SIDE as u32)?;
        host.set("max_commands", canvas::MAX_COMMANDS)?;
        host.set("max_hits", canvas::MAX_HITS)?;
        let at = shared.clone();
        host.set(
            "line",
            lua.create_function(move |lua, ()| Ok(line(lua, &at)))?,
        )?;
        let log = shared.clone();
        host.set(
            "log",
            lua.create_function(move |lua, text: String| {
                let mut messages = log.log.borrow_mut();
                if messages.len() < LOGS {
                    messages.push(Message {
                        place: format!("{}:{}", log.entry, line(lua, &log)),
                        text: text.chars().take(LOG).collect(),
                    });
                }
                Ok(())
            })?,
        )?;
        let callback = shared.clone();
        host.set(
            "callback",
            lua.create_function(move |_, name: String| {
                let name = if name == "draw" { "draw" } else { "view" };
                callback.callback.set(name);
                Ok(())
            })?,
        )?;
        let spent = shared.clone();
        host.set(
            "spent",
            lua.create_function(move |_, ()| {
                if spent.spent() {
                    Err(out_of_time())
                } else {
                    Ok(())
                }
            })?,
        )?;
        let place = shared.clone();
        host.set(
            "fail",
            lua.create_function(move |lua, message: String| {
                let line = line(lua, &place);
                Err::<(), _>(mlua::Error::runtime(format!(
                    "{}:{line}: {message}",
                    place.entry
                )))
            })?,
        )?;
        let file = shared.clone();
        host.set(
            "at",
            lua.create_function(move |_, (line, message): (u32, String)| {
                Err::<(), _>(mlua::Error::runtime(format!(
                    "{}:{line}: {message}",
                    file.entry
                )))
            })?,
        )?;
        let entry: Table = lua
            .load(include_str!("air.lua"))
            .set_name("=air")
            .call(host)?;
        lua.load(source)
            .set_name(format!("@{}", shared.entry))
            .set_mode(mlua::chunk::ChunkMode::Text)
            .exec()?;
        Ok((lua, entry))
    }

    /// Call a function of `air.lua` with a fresh budget.
    fn call<R: mlua::FromLuaMulti>(
        &self,
        name: &str,
        callback: &'static str,
        args: impl mlua::IntoLuaMulti,
    ) -> Result<R, Problem> {
        self.shared.steps.set(0);
        self.shared.callback.set(callback);
        self.entry
            .get::<Function>(name)
            .and_then(|function| function.call(args))
            .map_err(|error| {
                let problem = problem(&self.shared, &error);
                self.shared.steps.set(0);
                if let Ok(reset) = self.entry.get::<Function>("reset") {
                    // It only clears variables.
                    let _ = reset.call::<()>(());
                }
                problem
            })
    }

    fn problem(&self, line: u32, path: &str, message: impl Into<String>) -> Problem {
        Problem {
            code: "lua",
            file: format!("{}:{line}", self.declared.entry),
            path: path.into(),
            message: message.into(),
        }
    }

    /// Give the add-on new inputs. While one of its screens shows, the
    /// handlers of the values that changed run. Undeclared sensors are left
    /// out.
    pub fn update(&mut self, inputs: Inputs, shown: bool) -> Result<Vec<Action>, Problem> {
        let changed = self.inputs.as_ref() != Some(&inputs);
        if !changed {
            return Ok(Vec::new());
        }
        let raw = self
            .snapshot(&inputs)
            .map_err(|error| problem(&self.shared, &error))?;
        self.call::<()>("update", "update", &raw)?;
        let before = self.inputs.replace(inputs);
        self.entry
            .set("dirty", true)
            .map_err(|error| problem(&self.shared, &error))?;
        if !shown {
            return Ok(Vec::new());
        }
        self.changes(before.as_ref())
    }

    /// Run the handlers of the inputs that differ from `before`. Without
    /// `before` every handler gets its first value.
    fn changes(&mut self, before: Option<&Inputs>) -> Result<Vec<Action>, Problem> {
        let Some(now) = self.inputs.clone() else {
            return Ok(Vec::new());
        };
        let mut actions = Vec::new();
        for (index, (sensor, reading)) in now.sensors.iter().enumerate() {
            let old = before.and_then(|b| b.sensors.get(index)).map(|(_, r)| r);
            if old == Some(reading) || !self.declared.permissions.sensors.contains(sensor) {
                continue;
            }
            let event = format!("sensor.{}", sensor.key());
            let tables = (|| {
                let old = old.map(|old| self.reading(*sensor, old)).transpose()?;
                Ok((event, old, self.reading(*sensor, reading)?))
            })()
            .map_err(|error| problem(&self.shared, &error))?;
            let asked = self.call("event", "on", tables)?;
            actions.extend(self.permitted(asked)?);
        }
        for index in 0..now.settings.len() {
            let old = before.and_then(|b| b.settings.get(index));
            if old == Some(&now.settings[index]) {
                continue;
            }
            let setting = &self.package.settings.items[index];
            let tables = (|| {
                let old = old
                    .map(|old| setting_value(&self.lua, setting, old))
                    .transpose()?;
                let new = setting_value(&self.lua, setting, &now.settings[index])?;
                Ok((format!("setting.{}", setting.id), old, new))
            })()
            .map_err(|error| problem(&self.shared, &error))?;
            let asked = self.call("event", "on", tables)?;
            actions.extend(self.permitted(asked)?);
        }
        Ok(actions)
    }

    fn reading(&self, sensor: Sensor, reading: &Reading) -> mlua::Result<Table> {
        let table = self.lua.create_table()?;
        let value = reading.value.filter(|value| value.is_finite());
        let status = match reading.status {
            Status::Ok if value.is_none() => Status::Missing,
            status => status,
        };
        table.set("status", status.key())?;
        table.set("unit", sensor.unit())?;
        if status == Status::Ok {
            table.set("value", value)?;
        }
        Ok(table)
    }

    fn snapshot(&self, inputs: &Inputs) -> mlua::Result<Table> {
        let lua = &self.lua;
        let raw = lua.create_table()?;
        let sensors = lua.create_table()?;
        for &sensor in &self.declared.permissions.sensors {
            // A sensor the host does not know still has a status.
            let missing = Reading {
                status: Status::Missing,
                value: None,
            };
            let reading = inputs
                .sensors
                .iter()
                .find(|(s, _)| *s == sensor)
                .map_or(missing, |(_, reading)| *reading);
            sensors.set(sensor.key(), self.reading(sensor, &reading)?)?;
        }
        raw.set("sensors", sensors)?;
        let settings = lua.create_table()?;
        for (setting, value) in self.package.settings.items.iter().zip(&inputs.settings) {
            settings.set(setting.id.as_str(), setting_value(lua, setting, value)?)?;
        }
        raw.set("settings", settings)?;
        raw.set("locale", if inputs.russian { "ru" } else { "en" })?;
        let clock = lua.create_table()?;
        clock.set("valid", inputs.clock.is_some())?;
        if let Some((time, date)) = &inputs.clock {
            clock.set("time", time.as_str())?;
            clock.set("date", date.as_str())?;
        }
        raw.set("clock", clock)?;
        Ok(raw)
    }

    /// Whether a screen must be built again.
    pub fn dirty(&self) -> bool {
        self.entry.get("dirty").unwrap_or(false)
    }

    /// Build screen `screen` with the inputs of the last update.
    pub fn view(&mut self, screen: usize) -> Result<Node, Vec<Problem>> {
        let view = self.build(screen)?;
        let built = Node::build(
            &self.declared.entry,
            &view.tree,
            &self.package.settings,
            &view.canvases,
        );
        self.lines.screens.insert(screen, view.lines);
        let node = built.map_err(|problems| self.lines.locate_all(screen, problems))?;
        // Icon files are checked against the tree that names them.
        let before = std::mem::replace(&mut self.package.screens[screen].body, node.clone());
        let icons = self.package.icon_problems();
        if icons.is_empty() {
            return Ok(node);
        }
        self.package.screens[screen].body = before;
        Err(self.lines.locate_all(screen, icons))
    }

    /// Run the view of a screen without checking the tree it returns.
    fn build(&mut self, screen: usize) -> Result<View, Vec<Problem>> {
        let id = self.package.screens[screen].id.clone();
        let (tree, drawings): (mlua::Value, Vec<Table>) = self
            .call("view", "view", id)
            .map_err(|problem| vec![problem])?;
        let whole = |message: String| vec![self.problem(0, "view", message)];
        let tree = Tree::read(&tree, "/body").map_err(whole)?;
        let mut lines = tree.lines;
        let mut canvases = Vec::new();
        for (index, drawing) in drawings.iter().enumerate() {
            let (canvas, commands) =
                convert::canvas(drawing).map_err(|error| whole(error.to_string()))?;
            let at = tree.canvases.get(index).cloned().unwrap_or_default();
            for (command, line) in commands.into_iter().enumerate() {
                lines.insert(format!("{at}/canvas/{command}"), line);
            }
            canvases.push(canvas);
        }
        Ok(View {
            screen,
            tree: tree.value,
            canvases,
            lines,
        })
    }

    /// A screen appeared: its `show` runs, then the handlers of every value.
    pub fn show(&mut self, screen: usize) -> Result<Vec<Action>, Problem> {
        let mut actions = self.handler(screen, "show", None)?;
        actions.extend(self.changes(None)?);
        Ok(actions)
    }

    pub fn hide(&mut self, screen: usize) -> Result<Vec<Action>, Problem> {
        self.handler(screen, "hide", None)
    }

    /// A tap on the target `id` at a point of its canvas.
    pub fn tap(&mut self, screen: usize, id: &str, at: [f32; 2]) -> Result<Vec<Action>, Problem> {
        let event = self
            .lua
            .create_table()
            .and_then(|event| {
                event.set("id", id)?;
                event.set("x", at[0])?;
                event.set("y", at[1])?;
                Ok(event)
            })
            .map_err(|error| problem(&self.shared, &error))?;
        self.handler(screen, "tap", Some(event))
    }

    fn handler(
        &mut self,
        screen: usize,
        name: &'static str,
        event: Option<Table>,
    ) -> Result<Vec<Action>, Problem> {
        let id = self.package.screens[screen].id.clone();
        let asked = self.call("screen", name, (id, name, event))?;
        self.permitted(asked)
    }

    /// The actions a handler asked for, unless one is not allowed.
    fn permitted(&self, asked: Vec<Vec<String>>) -> Result<Vec<Action>, Problem> {
        let mut actions = Vec::new();
        let mut requests = Vec::new();
        for action in &asked {
            let words: Vec<&str> = action.iter().map(String::as_str).collect();
            match words[..] {
                ["open", id] => {
                    let screen = self.package.screens.iter().position(|s| s.id == id);
                    actions.extend(screen.map(Action::Open));
                }
                ["back"] => actions.push(Action::Back),
                ["history", key, period] => {
                    let Some(sensor) = Sensor::from_key(key) else {
                        continue;
                    };
                    let period = if period == "24h" {
                        Period::Day
                    } else {
                        Period::Month
                    };
                    requests.push(Request::OpenHistory { sensor, period });
                    actions.push(Action::OpenHistory { sensor, period });
                }
                _ => {}
            }
        }
        self.instance.check(0, &requests).map_err(|_| {
            let allowed = self
                .declared
                .permissions
                .actions
                .contains(&Permitted::OpenHistory);
            let message = if allowed {
                "air.openHistory is not allowed"
            } else {
                "add \"history.open\" to permissions.actions of manifest.json"
            };
            self.problem(0, self.shared.callback.get(), message)
        })?;
        Ok(actions)
    }

    /// The messages of `air.log` since the last call.
    pub fn take_log(&mut self) -> Vec<Message> {
        self.shared.log.take()
    }
}

/// Run every screen of the add-on in `dir` with sample readings, then
/// without any, in both languages. A value that is missing is the most
/// common thing an author forgets.
pub fn check(dir: &Path) -> Result<Package, Vec<Problem>> {
    let mut addon = Addon::load(dir)?;
    let settings: Vec<_> = addon
        .package
        .settings
        .items
        .iter()
        .map(Setting::default_value)
        .collect();
    for (status, russian) in [(Status::Ok, false), (Status::Missing, true)] {
        let sample = |sensor: Sensor| {
            let value = match sensor {
                Sensor::Co2 => 750.,
                Sensor::Pm25 => 9.,
                Sensor::Tvoc => 290.,
                Sensor::Temperature => 22.5,
                Sensor::Humidity => 45.,
            };
            let value = (status == Status::Ok).then_some(value);
            (sensor, Reading { status, value })
        };
        let sensors = addon.declared.permissions.sensors.clone();
        let inputs = Inputs {
            sensors: sensors.into_iter().map(sample).collect(),
            settings: settings.clone(),
            russian,
            clock: (status == Status::Ok).then(|| ("12:00".into(), "1 January".into())),
        };
        addon.update(inputs, false).map_err(|p| vec![p])?;
        for screen in 0..addon.package.screens.len() {
            addon.view(screen)?;
        }
        addon.show(0).map_err(|p| vec![p])?;
    }
    Ok(addon.package)
}

fn setting_value(lua: &Lua, setting: &Setting, value: &Value) -> mlua::Result<mlua::Value> {
    let text = |text: &str| lua.create_string(text).map(mlua::Value::String);
    match (value, &setting.kind) {
        (Value::Toggle(on), _) => Ok(mlua::Value::Boolean(*on)),
        (Value::Choice(index), Kind::Choice { options, .. }) => {
            text(options.get(*index).map_or("", |(id, _)| id))
        }
        (Value::Number(number), _) => Ok(mlua::Value::Number(*number)),
        (Value::Text(value), _) => text(value),
        _ => text(&setting.show(value, false)),
    }
}

/// An error of the interpreter as a problem at the line of the add-on.
fn problem(shared: &Shared, error: &mlua::Error) -> Problem {
    let whole = error.to_string();
    let mut cause = error;
    while let mlua::Error::CallbackError { cause: inner, .. } = cause {
        cause = inner;
    }
    let message = match cause {
        mlua::Error::RuntimeError(message)
        | mlua::Error::SyntaxError { message, .. }
        | mlua::Error::MemoryError(message) => message.clone(),
        other => other.to_string(),
    };
    let first = message.lines().next().unwrap_or_default();
    // "main.lua:24: message" or "air:80: message".
    let place = |text: &str, file: &str| -> Option<(u32, String)> {
        let rest = text.strip_prefix(file)?.strip_prefix(':')?;
        let (line, rest) = rest.split_once(':')?;
        Some((line.parse().ok()?, rest.trim().to_owned()))
    };
    let own = place(first, &shared.entry);
    let text = own
        .as_ref()
        .or(place(first, "air").as_ref())
        .map_or(first.to_owned(), |(_, rest)| rest.clone());
    let line = own.map(|(line, _)| line).or_else(|| {
        // The traceback names the lines from the innermost out.
        whole
            .lines()
            .find_map(|l| place(l.trim_start(), &shared.entry))
            .map(|(line, _)| line)
            // The end of the time or the memory leaves no traceback.
            .or_else(|| {
                let end = shared.spent() || matches!(cause, mlua::Error::MemoryError(_));
                end.then(|| shared.line.load(Ordering::Relaxed))
            })
    });
    let callback = shared.callback.get();
    let text = match cause {
        mlua::Error::MemoryError(_) => "the add-on uses more than 16 MB of memory".to_owned(),
        _ => text,
    };
    Problem {
        code: "lua",
        file: match line {
            Some(line) => format!("{}:{line}", shared.entry),
            None => shared.entry.clone(),
        },
        path: if callback == "load" {
            String::new()
        } else {
            callback.to_owned()
        },
        message: text,
    }
}

#[cfg(test)]
mod tests;

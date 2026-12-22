//! The settings schema of a package. The panel builds the settings page
//! from it, so every package gets the stock rows and touch handling.
use crate::json::{self, optional, required, Node, MAX_TEXT};
use crate::{Problem, Text};

/// Settings one package may declare.
pub const MAX_SETTINGS: usize = 32;
const MAX_OPTIONS: usize = 16;
const MAX_UNIT: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub items: Vec<Setting>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub id: String,
    pub label: Text,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Toggle {
        default: bool,
    },
    /// One of several options. `default` is an index into `options`.
    Choice {
        options: Vec<(String, Text)>,
        default: usize,
    },
    /// A number from `min` to `max` in steps of `step` from `min`.
    Number {
        min: f64,
        max: f64,
        step: f64,
        unit: Option<String>,
        default: f64,
    },
    /// A time of day in minutes after midnight.
    Time {
        default: u16,
    },
    Text {
        max: usize,
        default: String,
    },
}

/// The value of one setting.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Toggle(bool),
    Choice(usize),
    Number(f64),
    Time(u16),
    Text(String),
}

impl Setting {
    pub fn default_value(&self) -> Value {
        match &self.kind {
            Kind::Toggle { default } => Value::Toggle(*default),
            Kind::Choice { default, .. } => Value::Choice(*default),
            Kind::Number { default, .. } => Value::Number(*default),
            Kind::Time { default } => Value::Time(*default),
            Kind::Text { default, .. } => Value::Text(default.clone()),
        }
    }

    /// The value as the settings row shows it. A toggle shows a switch
    /// instead, so its text is empty.
    pub fn show(&self, value: &Value, russian: bool) -> String {
        match (&self.kind, value) {
            (Kind::Choice { options, .. }, Value::Choice(index)) => options
                .get(*index)
                .map(|(_, label)| label.get(russian).to_owned())
                .unwrap_or_default(),
            (Kind::Number { unit, .. }, Value::Number(_)) => {
                let text = self.number(value).unwrap_or_default();
                match unit {
                    Some(unit) => format!("{text} {unit}"),
                    None => text,
                }
            }
            (Kind::Time { .. }, Value::Time(minutes)) => {
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            }
            (Kind::Text { .. }, Value::Text(text)) => text.clone(),
            _ => String::new(),
        }
    }
}

impl Setting {
    /// A number with enough decimals for its step and without the unit.
    pub fn number(&self, value: &Value) -> Option<String> {
        match (&self.kind, value) {
            (Kind::Number { step, .. }, Value::Number(number)) => {
                let digits = decimals(*step);
                Some(format!("{number:.digits$}"))
            }
            _ => None,
        }
    }

    /// The number `steps` steps away from `value`, kept within the range.
    pub fn stepped(&self, value: &Value, steps: i32) -> Option<Value> {
        let (Kind::Number { min, max, step, .. }, Value::Number(number)) = (&self.kind, value)
        else {
            return None;
        };
        let last = ((max - min) / step).floor();
        let index = ((number - min) / step).round() + f64::from(steps);
        let index = index.clamp(0., last);
        // Round away the error of adding many small steps.
        let number = min + index * step;
        let digits = decimals(*step) as i32 + 1;
        let scale = 10f64.powi(digits);
        Some(Value::Number((number * scale).round() / scale))
    }

    /// Whether `value` fits this setting: the right type, an option that
    /// exists, a number on the grid and a text within the limit.
    pub fn accepts(&self, value: &Value) -> bool {
        match (&self.kind, value) {
            (Kind::Toggle { .. }, Value::Toggle(_)) => true,
            (Kind::Choice { options, .. }, Value::Choice(index)) => *index < options.len(),
            (Kind::Number { min, max, step, .. }, Value::Number(number)) => {
                let steps = (number - min) / step;
                (*min..=*max).contains(number) && (steps - steps.round()).abs() < 1e-6
            }
            (Kind::Time { .. }, Value::Time(minutes)) => *minutes < 24 * 60,
            (Kind::Text { max, .. }, Value::Text(text)) => {
                text.chars().count() <= *max && !text.chars().any(char::is_control)
            }
            _ => false,
        }
    }

    /// A stored value, written like the setting's default in the schema.
    fn read(&self, json: &serde_json::Value) -> Option<Value> {
        let value = match &self.kind {
            Kind::Toggle { .. } => Value::Toggle(json.as_bool()?),
            Kind::Choice { options, .. } => {
                let id = json.as_str()?;
                Value::Choice(options.iter().position(|(option, _)| option == id)?)
            }
            Kind::Number { .. } => Value::Number(json.as_f64()?),
            Kind::Time { .. } => Value::Time(parse_time(json.as_str()?)?),
            Kind::Text { .. } => Value::Text(json.as_str()?.to_owned()),
        };
        self.accepts(&value).then_some(value)
    }

    fn write(&self, value: &Value) -> serde_json::Value {
        match (&self.kind, value) {
            (_, Value::Toggle(on)) => (*on).into(),
            (Kind::Choice { options, .. }, Value::Choice(index)) => {
                options.get(*index).map(|(id, _)| id.as_str()).into()
            }
            // Whole numbers stay whole, as people write them.
            (_, Value::Number(number)) if number.fract() == 0. && number.abs() < 1e15 => {
                (*number as i64).into()
            }
            (_, Value::Number(number)) => (*number).into(),
            (_, Value::Time(minutes)) => format!("{:02}:{:02}", minutes / 60, minutes % 60).into(),
            (_, Value::Text(text)) => text.as_str().into(),
            _ => serde_json::Value::Null,
        }
    }
}

impl Settings {
    /// The values stored as an object of setting ids, one per setting. A
    /// setting that is missing or does not fit, such as after the package
    /// was updated, gets its default. Unknown ids are left out.
    pub fn read_values(&self, json: &serde_json::Value) -> Vec<Value> {
        self.items
            .iter()
            .map(|setting| {
                json.get(&setting.id)
                    .and_then(|value| setting.read(value))
                    .unwrap_or_else(|| setting.default_value())
            })
            .collect()
    }

    /// The values as an object of setting ids, for `read_values`.
    pub fn write_values(&self, values: &[Value]) -> serde_json::Value {
        self.items
            .iter()
            .zip(values)
            .map(|(setting, value)| (setting.id.clone(), setting.write(value)))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }
}

/// Enough decimals to show every step, at most three.
fn decimals(step: f64) -> usize {
    (0..3)
        .find(|&digits| {
            let scaled = step * 10f64.powi(digits as i32);
            (scaled - scaled.round()).abs() < 1e-9
        })
        .unwrap_or(3)
}

impl Settings {
    /// The settings an add-on program declared in `file`, written like a
    /// settings file.
    pub fn build(file: &str, value: &serde_json::Value) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        Self::parse(file, value, &mut problems)
            .filter(|_| problems.is_empty())
            .ok_or(problems)
    }

    pub(crate) fn parse(
        file: &str,
        value: &serde_json::Value,
        problems: &mut Vec<Problem>,
    ) -> Option<Self> {
        let node = Node::root(file, value);
        let map = node.object(&["items"], problems)?;
        required(&node, map, "items", problems, |n, p| {
            let items = n.array(p)?;
            if items.is_empty() || items.len() > MAX_SETTINGS {
                p.push(n.problem("bad_count", format!("1 to {MAX_SETTINGS} settings")));
            }
            let mut settings: Vec<Setting> = Vec::new();
            for (index, value) in items.iter().enumerate() {
                let path = json::child(n.path, &index.to_string());
                let item = Node {
                    file: n.file,
                    path: &path,
                    value,
                };
                let Some(setting) = Setting::parse(item, p) else {
                    continue;
                };
                if settings.iter().any(|s| s.id == setting.id) {
                    p.push(item.problem(
                        "duplicate",
                        format!("setting {} is listed twice", setting.id),
                    ));
                } else {
                    settings.push(setting);
                }
            }
            Some(Self { items: settings })
        })
    }
}

impl Setting {
    fn parse(node: Node<'_>, problems: &mut Vec<Problem>) -> Option<Self> {
        let map = node.object(
            &[
                "id", "type", "label", "default", "options", "min", "max", "step", "unit",
            ],
            problems,
        )?;
        let id = required(&node, map, "id", problems, |n, p| n.id(p));
        let label = required(&node, map, "label", problems, |n, p| n.text(p));
        let kind = required(&node, map, "type", problems, |n, p| {
            let kind = n.str(p)?;
            let known = ["toggle", "choice", "number", "time", "text"];
            if !known.contains(&kind) {
                p.push(n.problem(
                    "bad_value",
                    format!("one of {} is expected", known.join(", ")),
                ));
                return None;
            }
            Some(kind.to_owned())
        })?;
        let kind = kind.as_str();
        let allowed: &[&str] = match kind {
            "choice" => &["options"],
            "number" => &["min", "max", "step", "unit"],
            "text" => &["max"],
            _ => &[],
        };
        for key in ["options", "min", "max", "step", "unit"] {
            if map.contains_key(key) && !allowed.contains(&key) {
                problems.push(Problem {
                    code: "unknown_field",
                    file: node.file.to_owned(),
                    path: json::child(node.path, key),
                    message: format!("a {kind} setting has no {key}"),
                });
            }
        }
        let kind = match kind {
            "toggle" => Kind::Toggle {
                default: required(&node, map, "default", problems, |n, p| n.bool(p))?,
            },
            "choice" => {
                let options = required(&node, map, "options", problems, options)?;
                let default = required(&node, map, "default", problems, |n, p| {
                    let id = n.str(p)?;
                    let index = options.iter().position(|(option, _)| option == id);
                    if index.is_none() {
                        p.push(n.problem("bad_value", "the id of one of the options is expected"));
                    }
                    index
                })?;
                Kind::Choice { options, default }
            }
            "number" => number(node, map, problems)?,
            "time" => Kind::Time {
                default: required(&node, map, "default", problems, |n, p| {
                    let time = parse_time(n.str(p)?);
                    if time.is_none() {
                        p.push(n.problem("bad_value", "a time such as 07:30 is expected"));
                    }
                    time
                })?,
            },
            _ => {
                let max = required(&node, map, "max", problems, |n, p| {
                    let max = n
                        .value
                        .as_u64()
                        .filter(|&max| (1..=MAX_TEXT as u64).contains(&max));
                    if max.is_none() {
                        p.push(n.problem("bad_value", format!("1 to {MAX_TEXT} is expected")));
                    }
                    max.map(|max| max as usize)
                })?;
                let default = required(&node, map, "default", problems, |n, p| {
                    let text = n.str(p)?;
                    if text.chars().count() > max || text.chars().any(char::is_control) {
                        p.push(
                            n.problem("bad_value", format!("at most {max} characters on one line")),
                        );
                        return None;
                    }
                    Some(text.to_owned())
                })?;
                Kind::Text { max, default }
            }
        };
        Some(Self {
            id: id?,
            label: label?,
            kind,
        })
    }
}

fn options(node: Node<'_>, problems: &mut Vec<Problem>) -> Option<Vec<(String, Text)>> {
    let items = node.array(problems)?;
    if !(2..=MAX_OPTIONS).contains(&items.len()) {
        problems.push(node.problem("bad_count", format!("2 to {MAX_OPTIONS} options")));
        return None;
    }
    let before = problems.len();
    let mut options: Vec<(String, Text)> = Vec::new();
    for (index, value) in items.iter().enumerate() {
        let path = json::child(node.path, &index.to_string());
        let item = Node {
            file: node.file,
            path: &path,
            value,
        };
        let Some(map) = item.object(&["id", "label"], problems) else {
            continue;
        };
        let id = required(&item, map, "id", problems, |n, p| n.id(p));
        let label = required(&item, map, "label", problems, |n, p| n.text(p));
        if let (Some(id), Some(label)) = (id, label) {
            if options.iter().any(|(other, _)| *other == id) {
                problems.push(item.problem("duplicate", format!("option {id} is listed twice")));
            }
            options.push((id, label));
        }
    }
    (problems.len() == before).then_some(options)
}

fn number(
    node: Node<'_>,
    map: &serde_json::Map<String, serde_json::Value>,
    problems: &mut Vec<Problem>,
) -> Option<Kind> {
    let min = required(&node, map, "min", problems, |n, p| n.number(p));
    let max = required(&node, map, "max", problems, |n, p| n.number(p));
    let step = required(&node, map, "step", problems, |n, p| {
        let step = n.number(p)?;
        if step <= 0. {
            p.push(n.problem("bad_value", "a step above zero is expected"));
            return None;
        }
        Some(step)
    });
    let unit = optional(&node, map, "unit", problems, |n, p| {
        let unit = n.str(p)?;
        if unit.is_empty() || unit.chars().count() > MAX_UNIT || unit.chars().any(char::is_control)
        {
            p.push(n.problem("bad_value", format!("1 to {MAX_UNIT} characters")));
            return None;
        }
        Some(unit.to_owned())
    });
    let default = required(&node, map, "default", problems, |n, p| n.number(p));
    let (min, max, step, default) = (min?, max?, step?, default?);
    let path = json::child(node.path, "max");
    if max <= min {
        problems.push(Problem {
            code: "bad_value",
            file: node.file.to_owned(),
            path,
            message: "max must be above min".into(),
        });
        return None;
    }
    if (max - min) / step > 10_000. {
        problems.push(node.problem("bad_value", "at most 10000 steps from min to max"));
        return None;
    }
    let steps = (default - min) / step;
    if default < min || default > max || (steps - steps.round()).abs() > 1e-6 {
        problems.push(Problem {
            code: "bad_value",
            file: node.file.to_owned(),
            path: json::child(node.path, "default"),
            message: "the default must be min plus a whole number of steps, at most max".into(),
        });
        return None;
    }
    Some(Kind::Number {
        min,
        max,
        step,
        unit,
        default,
    })
}

/// `07:30` is 450 minutes.
fn parse_time(text: &str) -> Option<u16> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

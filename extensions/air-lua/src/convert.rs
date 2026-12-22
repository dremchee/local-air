//! Lua tables of `air.lua` as JSON for the checks of `air-package`, and as
//! drawings.
use air_package::canvas::{Canvas, Color, Command, Hit, Pen, Style, TextAlign};
use air_package::Text;
use mlua::{Error, Result, Table, Value};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;

const DEPTH: usize = 64;

/// A table as JSON, with the line that made each component.
pub struct Tree {
    pub value: Json,
    pub lines: BTreeMap<String, u32>,
    /// The pointers of the nodes with a drawing, in the order of drawings.
    pub canvases: Vec<String>,
}

impl Tree {
    pub fn read(value: &Value, path: &str) -> std::result::Result<Self, String> {
        let mut tree = Self {
            value: Json::Null,
            lines: BTreeMap::new(),
            canvases: Vec::new(),
        };
        tree.value = tree.json(value, path, 0)?;
        Ok(tree)
    }

    fn json(
        &mut self,
        value: &Value,
        path: &str,
        depth: usize,
    ) -> std::result::Result<Json, String> {
        if depth > DEPTH {
            return Err("tables are nested too deeply".into());
        }
        Ok(match value {
            Value::Nil => Json::Null,
            Value::Boolean(on) => (*on).into(),
            Value::Integer(number) => (*number).into(),
            Value::Number(number) => (*number).into(),
            Value::String(text) => text
                .to_str()
                .map_err(|_| "a text is not UTF-8")?
                .to_owned()
                .into(),
            Value::Table(table) => {
                let array = table.raw_len() > 0
                    || path.ends_with("/children")
                    || path.ends_with("/options");
                if array {
                    let mut items = Vec::new();
                    for (index, item) in table.sequence_values::<Value>().enumerate() {
                        let item = item.map_err(|e| e.to_string())?;
                        items.push(self.json(&item, &format!("{path}/{index}"), depth + 1)?);
                    }
                    return Ok(items.into());
                }
                let mut map = Map::new();
                let mut fields = BTreeMap::new();
                for pair in table.pairs::<Value, Value>() {
                    let (key, item) = pair.map_err(|e| e.to_string())?;
                    let Value::String(key) = key else { continue };
                    fields.insert(key.to_string_lossy(), item);
                }
                for (key, item) in fields {
                    if key == "@line" {
                        let line = item.as_u32().unwrap_or_default();
                        self.lines.insert(path.to_owned(), line);
                        continue;
                    }
                    if key == "canvas" {
                        self.canvases.push(path.to_owned());
                    }
                    let item = self.json(&item, &format!("{path}/{key}"), depth + 1)?;
                    map.insert(key, item);
                }
                map.into()
            }
            other => return Err(format!("a {} cannot be shown", other.type_name())),
        })
    }
}

fn color(text: &str) -> Color {
    // `air.lua` lets only #RRGGBB and #RRGGBBAA through.
    let byte = |at: usize| {
        text.get(at..at + 2)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
    };
    [
        byte(1).unwrap_or(0),
        byte(3).unwrap_or(0),
        byte(5).unwrap_or(0),
        byte(7).unwrap_or(255),
    ]
}

fn pen(table: &Table) -> Result<Pen> {
    Ok(Pen {
        color: color(&table.get::<String>("color")?),
        width: table.get("width")?,
    })
}

fn style(table: &Table) -> Result<Style> {
    Ok(Style {
        fill: table.get::<Option<String>>("fill")?.map(|c| color(&c)),
        pen: table
            .get::<Option<Table>>("pen")?
            .map(|table| pen(&table))
            .transpose()?,
    })
}

/// A drawing and the line of each of its commands.
pub fn canvas(table: &Table) -> Result<(Canvas, Vec<u32>)> {
    let mut lines = Vec::new();
    let mut commands = Vec::new();
    for command in table.get::<Table>("commands")?.sequence_values::<Table>() {
        let command = command?;
        lines.push(command.get("@line")?);
        let kind: String = command.get(1)?;
        let number = |index: usize| command.get::<f32>(index + 1);
        let point = |index: usize| Ok::<_, Error>([number(index)?, number(index + 1)?]);
        commands.push(match kind.as_str() {
            "clear" => Command::Clear(color(&command.get::<String>("color")?)),
            "line" => Command::Line {
                from: point(1)?,
                to: point(3)?,
                pen: pen(&command.get("pen")?)?,
            },
            "arc" => Command::Arc {
                center: point(1)?,
                radius: number(3)?,
                start: number(4)?,
                sweep: number(5)?,
                pen: pen(&command.get("pen")?)?,
            },
            "rect" => Command::Rect {
                at: point(1)?,
                size: point(3)?,
                radius: number(5)?,
                style: style(&command)?,
            },
            "circle" => Command::Circle {
                center: point(1)?,
                radius: number(3)?,
                style: style(&command)?,
            },
            "text" => {
                let text: Table = command.get("text")?;
                Command::Text {
                    at: point(1)?,
                    text: Text {
                        en: text.get("en")?,
                        ru: text.get("ru")?,
                    },
                    size: number(3)?,
                    align: match command.get::<String>("align")?.as_str() {
                        "center" => TextAlign::Center,
                        "right" => TextAlign::Right,
                        _ => TextAlign::Left,
                    },
                    color: color(&command.get::<String>("color")?),
                }
            }
            "icon" => Command::Icon {
                file: command.get("file")?,
                at: point(1)?,
                size: number(3)?,
            },
            other => return Err(Error::runtime(format!("unknown command {other}"))),
        });
    }
    let hits = table
        .get::<Table>("hits")?
        .sequence_values::<Table>()
        .map(|hit| {
            let hit = hit?;
            Ok(Hit {
                id: hit.get("id")?,
                at: [hit.get(1)?, hit.get(2)?],
                size: [hit.get(3)?, hit.get(4)?],
            })
        })
        .collect::<Result<_>>()?;
    let canvas = Canvas {
        width: table.get("width")?,
        height: table.get("height")?,
        commands,
        hits,
    };
    Ok((canvas, lines))
}

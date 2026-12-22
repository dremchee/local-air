//! Walking a JSON document while keeping the pointer of each value, so a
//! problem can say exactly where it is.
use crate::{inside, Problem, Text, MAX_JSON};
use serde_json::{Map, Value};
use std::path::Path;

/// The longest string the user sees, in characters.
pub(crate) const MAX_TEXT: usize = 64;
/// The longest identifier.
const MAX_ID: usize = 32;

pub(crate) fn read(dir: &Path, file: &str, problems: &mut Vec<Problem>) -> Option<Value> {
    let path = inside(dir, file, MAX_JSON, problems)?;
    let parsed = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
    match parsed {
        Ok(value) => Some(value),
        Err(message) => {
            problems.push(Problem {
                code: "bad_json",
                file: file.to_owned(),
                path: String::new(),
                message,
            });
            None
        }
    }
}

/// A value and where it is.
#[derive(Clone, Copy)]
pub(crate) struct Node<'a> {
    pub file: &'a str,
    pub path: &'a str,
    pub value: &'a Value,
}

/// A child pointer, with `~` and `/` escaped as JSON pointers require.
pub(crate) fn child(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

impl<'a> Node<'a> {
    pub fn root(file: &'a str, value: &'a Value) -> Self {
        Self {
            file,
            path: "",
            value,
        }
    }

    pub fn problem(&self, code: &'static str, message: impl Into<String>) -> Problem {
        Problem {
            code,
            file: self.file.to_owned(),
            path: self.path.to_owned(),
            message: message.into(),
        }
    }

    /// The members of an object that has only the `allowed` keys. A key
    /// out of the list is a problem, so a misspelled key is not ignored.
    pub fn object(
        &self,
        allowed: &[&str],
        problems: &mut Vec<Problem>,
    ) -> Option<&'a Map<String, Value>> {
        let Some(map) = self.value.as_object() else {
            problems.push(self.problem("bad_type", "an object is expected"));
            return None;
        };
        for key in map.keys().filter(|key| !allowed.contains(&key.as_str())) {
            problems.push(Problem {
                code: "unknown_field",
                file: self.file.to_owned(),
                path: child(self.path, key),
                message: format!("unknown field, expected one of: {}", allowed.join(", ")),
            });
        }
        Some(map)
    }

    pub fn array(&self, problems: &mut Vec<Problem>) -> Option<&'a Vec<Value>> {
        let array = self.value.as_array();
        if array.is_none() {
            problems.push(self.problem("bad_type", "an array is expected"));
        }
        array
    }

    pub fn str(&self, problems: &mut Vec<Problem>) -> Option<&'a str> {
        let text = self.value.as_str();
        if text.is_none() {
            problems.push(self.problem("bad_type", "a string is expected"));
        }
        text
    }

    pub fn bool(&self, problems: &mut Vec<Problem>) -> Option<bool> {
        let value = self.value.as_bool();
        if value.is_none() {
            problems.push(self.problem("bad_type", "true or false is expected"));
        }
        value
    }

    pub fn number(&self, problems: &mut Vec<Problem>) -> Option<f64> {
        let value = self.value.as_f64().filter(|v| v.is_finite());
        if value.is_none() {
            problems.push(self.problem("bad_type", "a number is expected"));
        }
        value
    }

    /// A lowercase identifier such as `compact` or `room_2`.
    pub fn id(&self, problems: &mut Vec<Problem>) -> Option<String> {
        let text = self.str(problems)?;
        if valid_id(text) {
            Some(text.to_owned())
        } else {
            problems.push(self.problem(
                "bad_id",
                format!("an id of 1 to {MAX_ID} lowercase letters, digits and _ that starts with a letter is expected"),
            ));
            None
        }
    }

    /// A string the user sees in English and Russian.
    pub fn text(&self, problems: &mut Vec<Problem>) -> Option<Text> {
        let map = self.object(&["en", "ru"], problems)?;
        let mut language = |key: &str| {
            let path = child(self.path, key);
            let Some(value) = map.get(key) else {
                problems.push(Problem {
                    code: "missing_field",
                    file: self.file.to_owned(),
                    path,
                    message: "every visible string needs English and Russian text".into(),
                });
                return None;
            };
            let node = Node {
                file: self.file,
                path: &path,
                value,
            };
            let text = node.str(problems)?;
            let length = text.chars().count();
            if length == 0 || length > MAX_TEXT || text.chars().any(char::is_control) {
                problems.push(node.problem(
                    "bad_text",
                    format!("1 to {MAX_TEXT} characters on one line are expected"),
                ));
                return None;
            }
            Some(text.to_owned())
        };
        let en = language("en");
        let ru = language("ru");
        Some(Text { en: en?, ru: ru? })
    }
}

pub(crate) fn valid_id(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= MAX_ID
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Call `each` with the node of `key` in `map`: a problem if the key is
/// missing.
pub(crate) fn required<'a, T>(
    node: &Node<'a>,
    map: &'a Map<String, Value>,
    key: &str,
    problems: &mut Vec<Problem>,
    each: impl FnOnce(Node<'_>, &mut Vec<Problem>) -> Option<T>,
) -> Option<T> {
    let path = child(node.path, key);
    let Some(value) = map.get(key) else {
        problems.push(Problem {
            code: "missing_field",
            file: node.file.to_owned(),
            path,
            message: "this field is required".into(),
        });
        return None;
    };
    each(
        Node {
            file: node.file,
            path: &path,
            value,
        },
        problems,
    )
}

/// Like [`required`], but a missing key gives `None` without a problem.
pub(crate) fn optional<'a, T>(
    node: &Node<'a>,
    map: &'a Map<String, Value>,
    key: &str,
    problems: &mut Vec<Problem>,
    each: impl FnOnce(Node<'_>, &mut Vec<Problem>) -> Option<T>,
) -> Option<T> {
    map.get(key)?;
    required(node, map, key, problems, each)
}

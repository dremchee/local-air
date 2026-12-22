//! The messages between the panel and a worker: JSON after its length. The
//! panel asks and the worker answers each question once.
use crate::{Action, Inputs, Message, Tap};
use air_package::canvas::Canvas;
use air_package::Problem;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// The longest message. Eight screens full of drawing commands fit.
const MAX: u32 = 8 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    /// The worker gives up after this time and says where it was.
    pub limit_ms: u64,
    pub ask: Ask,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Ask {
    /// Run the entry of the add-on in this folder. Always the first question.
    Load(PathBuf),
    Turn(Turn),
}

/// What happened since the last turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub inputs: Inputs,
    /// The screen on the display.
    pub shown: Option<usize>,
    pub taps: Vec<Tap>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Loaded(Loaded),
    Turned(Turned),
    /// The entry failed or declares something wrong.
    Failed {
        problems: Vec<Fault>,
        log: Vec<Message>,
    },
    /// The time is up. The worker ends itself after this.
    Stuck {
        line: u32,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Loaded {
    /// The declarations as `air.lua` collects them.
    pub declared: serde_json::Value,
    /// The line of each setting, by its pointer.
    pub lines: BTreeMap<String, u32>,
    pub log: Vec<Message>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Turned {
    pub actions: Vec<Action>,
    /// The screens that were built again.
    pub views: Vec<View>,
    pub problems: Vec<Fault>,
    pub log: Vec<Message>,
}

/// A built screen before its checks.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct View {
    pub screen: usize,
    /// The component tree, written like the body of a screen file.
    pub tree: serde_json::Value,
    pub canvases: Vec<Canvas>,
    /// The line of each node and drawing command, by its pointer.
    pub lines: BTreeMap<String, u32>,
}

/// A [`Problem`] on its way between the processes.
#[derive(Debug, Serialize, Deserialize)]
pub struct Fault {
    code: String,
    file: String,
    path: String,
    message: String,
}

impl From<Problem> for Fault {
    fn from(problem: Problem) -> Self {
        Self {
            code: problem.code.to_owned(),
            file: problem.file,
            path: problem.path,
            message: problem.message,
        }
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        // The codes that a program or its files can cause.
        const CODES: [&str; 20] = [
            "bad_count",
            "bad_icon",
            "bad_json",
            "bad_node",
            "bad_path",
            "bad_source",
            "bad_text",
            "bad_type",
            "bad_value",
            "bad_version",
            "duplicate",
            "link",
            "missing_capability",
            "missing_field",
            "missing_file",
            "not_a_file",
            "too_deep",
            "too_many",
            "unknown_field",
            "unknown_target",
        ];
        let code = CODES.into_iter().find(|code| *code == fault.code);
        let short = |text: String| text.chars().take(1000).collect();
        Self {
            code: code.unwrap_or("lua"),
            file: short(fault.file),
            path: short(fault.path),
            message: short(fault.message),
        }
    }
}

pub fn write(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut bytes = vec![0; 4];
    serde_json::to_writer(&mut bytes, message)?;
    let length = u32::try_from(bytes.len() - 4)
        .ok()
        .filter(|&length| length <= MAX)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the message is too long"))?;
    bytes[..4].copy_from_slice(&length.to_be_bytes());
    to.write_all(&bytes)
}

/// The next message, or an error when the other side is gone or sends
/// something else.
pub fn read<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<T> {
    let mut length = [0; 4];
    from.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length);
    if length > MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the message is too long",
        ));
    }
    let mut bytes = Vec::new();
    from.take(length.into()).read_to_end(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

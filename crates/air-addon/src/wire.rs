//! The bytes between the panel and an add-on. An installed add-on outlives
//! updates of the panel, so these types are its own and do not follow egui.
//! Changing a message needs a new [`VERSION`], and the panel keeps reading
//! the older ones.
//!
//! A message is its length as a `u32` and then its fields, little-endian. The
//! add-on starts with [`hello`], which says what it has. Then the panel sends
//! an [`Input`] and waits for the [`Frame`] that answers it.
use std::io::{self, Read, Write};

pub const VERSION: u32 = 1;
const MAGIC: &[u8; 4] = b"AIRA";
/// Larger than a frame with a full font atlas.
const MAX_MESSAGE: usize = 16 << 20;
const MAX_TEXTURE_SIDE: u32 = 2048;
/// The repaint delay of a screen that only input changes.
pub const NEVER: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    Cancel,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// `co2`, `pm25`, `tvoc`, `temperature` or `humidity`.
    pub key: String,
    /// None while the sensor warms up, is off or has failed.
    pub value: Option<f32>,
    /// The value and its unit as the panel writes them.
    pub text: String,
    pub unit: String,
}

/// The rows of the page of an add-on: its screens, its settings and the
/// switch of its screensaver share them.
pub const MAX_ROWS: usize = 6;
const MAX_OPTIONS: usize = 16;

/// What an add-on has. The panel builds its menus from this.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    /// The titles of its screens.
    pub screens: Vec<String>,
    /// It draws a screensaver.
    pub saver: bool,
    /// It draws a page of the home screen, reached by a swipe.
    pub home: bool,
    pub settings: Vec<Setting>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: String,
    pub title: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Toggle(bool),
    Choice {
        options: Vec<String>,
        default: usize,
    },
}

impl Manifest {
    fn check(&self) -> io::Result<()> {
        if self.screens.len() + self.settings.len() + usize::from(self.saver) > MAX_ROWS {
            return Err(invalid("too many screens and settings"));
        }
        let fits = |kind: &Kind| match kind {
            Kind::Toggle(_) => true,
            Kind::Choice { options, default } => {
                options.len() <= MAX_OPTIONS && *default < options.len()
            }
        };
        match self.settings.iter().all(|s| fits(&s.kind)) {
            true => Ok(()),
            false => Err(invalid("options of a setting")),
        }
    }
}

/// What the panel shows of the add-on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    Hidden,
    /// A screen of the manifest, below the title.
    Screen(u32),
    /// The whole display.
    Saver,
    /// The page of the home screen, below its status line.
    Home,
}

/// What an add-on knows about the device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    /// `en`, `ru` and so on.
    pub locale: String,
    pub readings: Vec<Reading>,
    /// The settings of the add-on by key: 0 or 1 for a toggle, the number of
    /// the option for a choice.
    pub values: Vec<(String, u32)>,
}

impl Data {
    fn value(&self, key: &str) -> u32 {
        self.values
            .iter()
            .find(|(k, _)| k == key)
            .map_or(0, |(_, v)| *v)
    }
    pub fn toggle(&self, key: &str) -> bool {
        self.value(key) != 0
    }
    pub fn choice(&self, key: &str) -> usize {
        self.value(key) as usize
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// A steady clock in milliseconds.
    pub now_ms: u64,
    pub view: View,
    pub touches: Vec<Touch>,
    pub data: Data,
}

/// Premultiplied RGBA pixels for a whole texture or a part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub id: u64,
    /// The corner of the part, or None for a new texture.
    pub at: Option<[u32; 2]>,
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// Premultiplied RGBA.
    pub color: [u8; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Left, top, right, bottom.
    pub clip: [f32; 4],
    pub texture: u64,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// When to ask for the next frame without input, or [`NEVER`].
    pub repaint_ms: u32,
    pub textures: Vec<Texture>,
    pub freed: Vec<u64>,
    pub meshes: Vec<Mesh>,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

fn send(w: &mut impl Write, body: &[u8]) -> io::Result<()> {
    if body.len() > MAX_MESSAGE {
        return Err(invalid("message too long"));
    }
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(body)?;
    w.flush()
}

fn receive(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(invalid("message too long"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(body)
}

/// The first message of an add-on.
pub fn hello(w: &mut impl Write, manifest: &Manifest) -> io::Result<()> {
    manifest.check()?;
    let mut out = [&MAGIC[..], &VERSION.to_le_bytes()].concat();
    put_str(&mut out, &manifest.name);
    put_strs(&mut out, &manifest.screens);
    out.push(u8::from(manifest.saver));
    out.push(u8::from(manifest.home));
    put_u32(&mut out, manifest.settings.len() as u32);
    for setting in &manifest.settings {
        put_str(&mut out, &setting.key);
        put_str(&mut out, &setting.title);
        match &setting.kind {
            Kind::Toggle(on) => out.extend_from_slice(&[0, u8::from(*on)]),
            Kind::Choice { options, default } => {
                out.push(1);
                put_strs(&mut out, options);
                put_u32(&mut out, *default as u32);
            }
        }
    }
    send(w, &out)
}

/// What the add-on has, when this panel can talk to it.
pub fn read_hello(r: &mut impl Read) -> io::Result<Manifest> {
    let body = receive(r)?;
    let mut b = Bytes(&body);
    if b.take(4)? != MAGIC {
        return Err(invalid("not an add-on"));
    }
    if b.u32()? != VERSION {
        return Err(invalid("the add-on needs a newer panel"));
    }
    let name = b.str()?;
    let screens = b.strs()?;
    let saver = b.u8()? != 0;
    let home = b.u8()? != 0;
    let settings = (0..b.count(10)?)
        .map(|_| {
            let (key, title) = (b.str()?, b.str()?);
            let kind = match b.u8()? {
                0 => Kind::Toggle(b.u8()? != 0),
                1 => Kind::Choice {
                    options: b.strs()?,
                    default: b.u32()? as usize,
                },
                _ => return Err(invalid("unknown setting")),
            };
            Ok(Setting { key, title, kind })
        })
        .collect::<io::Result<_>>()?;
    b.end()?;
    let manifest = Manifest {
        name,
        screens,
        saver,
        home,
        settings,
    };
    manifest.check()?;
    Ok(manifest)
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| invalid("message cut short"))?;
        self.0 = tail;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn f32(&mut self) -> io::Result<f32> {
        let v = f32::from_le_bytes(self.array()?);
        v.is_finite()
            .then_some(v)
            .ok_or_else(|| invalid("not a number"))
    }
    fn str(&mut self) -> io::Result<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| invalid("not UTF-8"))
    }
    fn strs(&mut self) -> io::Result<Vec<String>> {
        (0..self.count(4)?).map(|_| self.str()).collect()
    }
    /// A count of items of at least `size` bytes each.
    fn count(&mut self, size: usize) -> io::Result<usize> {
        let n = self.u32()? as usize;
        (n <= self.0.len() / size)
            .then_some(n)
            .ok_or_else(|| invalid("message cut short"))
    }
    fn end(&self) -> io::Result<()> {
        self.0
            .is_empty()
            .then_some(())
            .ok_or_else(|| invalid("message too long"))
    }
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_str(out: &mut Vec<u8>, v: &str) {
    put_u32(out, v.len() as u32);
    out.extend_from_slice(v.as_bytes());
}
fn put_strs(out: &mut Vec<u8>, v: &[String]) {
    put_u32(out, v.len() as u32);
    v.iter().for_each(|v| put_str(out, v));
}

impl Input {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let mut out = self.now_ms.to_le_bytes().to_vec();
        let (view, screen) = match self.view {
            View::Hidden => (0, 0),
            View::Screen(i) => (1, i),
            View::Saver => (2, 0),
            View::Home => (3, 0),
        };
        out.push(view);
        put_u32(&mut out, screen);
        put_u32(&mut out, self.touches.len() as u32);
        for touch in &self.touches {
            let (kind, x, y) = match *touch {
                Touch::Down(x, y) => (0, x, y),
                Touch::Move(x, y) => (1, x, y),
                Touch::Up(x, y) => (2, x, y),
                Touch::Cancel => (3, 0., 0.),
            };
            out.push(kind);
            put_f32(&mut out, x);
            put_f32(&mut out, y);
        }
        put_str(&mut out, &self.data.locale);
        put_u32(&mut out, self.data.readings.len() as u32);
        for reading in &self.data.readings {
            put_str(&mut out, &reading.key);
            out.push(u8::from(reading.value.is_some()));
            put_f32(&mut out, reading.value.unwrap_or_default());
            put_str(&mut out, &reading.text);
            put_str(&mut out, &reading.unit);
        }
        put_u32(&mut out, self.data.values.len() as u32);
        for (key, value) in &self.data.values {
            put_str(&mut out, key);
            put_u32(&mut out, *value);
        }
        send(w, &out)
    }

    pub fn read(r: &mut impl Read) -> io::Result<Self> {
        let body = receive(r)?;
        let mut b = Bytes(&body);
        let now_ms = b.u64()?;
        let view = match (b.u8()?, b.u32()?) {
            (0, _) => View::Hidden,
            (1, i) => View::Screen(i),
            (2, _) => View::Saver,
            (3, _) => View::Home,
            _ => return Err(invalid("unknown view")),
        };
        let touches = (0..b.count(9)?)
            .map(|_| {
                let (kind, x, y) = (b.u8()?, b.f32()?, b.f32()?);
                Ok(match kind {
                    0 => Touch::Down(x, y),
                    1 => Touch::Move(x, y),
                    2 => Touch::Up(x, y),
                    3 => Touch::Cancel,
                    _ => return Err(invalid("unknown touch")),
                })
            })
            .collect::<io::Result<_>>()?;
        let locale = b.str()?;
        let readings = (0..b.count(17)?)
            .map(|_| {
                let key = b.str()?;
                let (present, value) = (b.u8()? != 0, b.f32()?);
                Ok(Reading {
                    key,
                    value: present.then_some(value),
                    text: b.str()?,
                    unit: b.str()?,
                })
            })
            .collect::<io::Result<_>>()?;
        let values = (0..b.count(8)?)
            .map(|_| Ok((b.str()?, b.u32()?)))
            .collect::<io::Result<_>>()?;
        b.end()?;
        Ok(Self {
            now_ms,
            view,
            touches,
            data: Data {
                locale,
                readings,
                values,
            },
        })
    }
}

impl Frame {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let mut out = Vec::new();
        put_u32(&mut out, self.repaint_ms);
        put_u32(&mut out, self.textures.len() as u32);
        for texture in &self.textures {
            out.extend_from_slice(&texture.id.to_le_bytes());
            out.push(u8::from(texture.at.is_some()));
            for v in texture
                .at
                .unwrap_or_default()
                .into_iter()
                .chain(texture.size)
            {
                put_u32(&mut out, v);
            }
            out.extend_from_slice(&texture.rgba);
        }
        put_u32(&mut out, self.freed.len() as u32);
        for id in &self.freed {
            out.extend_from_slice(&id.to_le_bytes());
        }
        put_u32(&mut out, self.meshes.len() as u32);
        for mesh in &self.meshes {
            mesh.clip.into_iter().for_each(|v| put_f32(&mut out, v));
            out.extend_from_slice(&mesh.texture.to_le_bytes());
            put_u32(&mut out, mesh.vertices.len() as u32);
            for vertex in &mesh.vertices {
                for v in vertex.pos.into_iter().chain(vertex.uv) {
                    put_f32(&mut out, v);
                }
                out.extend_from_slice(&vertex.color);
            }
            put_u32(&mut out, mesh.indices.len() as u32);
            mesh.indices.iter().for_each(|&i| put_u32(&mut out, i));
        }
        send(w, &out)
    }

    /// Every index of the result points at a vertex of its mesh and every
    /// texture has the pixels its size needs.
    pub fn read(r: &mut impl Read) -> io::Result<Self> {
        let body = receive(r)?;
        let mut b = Bytes(&body);
        let repaint_ms = b.u32()?;
        let textures = (0..b.count(25)?)
            .map(|_| {
                let id = b.u64()?;
                let partial = b.u8()? != 0;
                let at = [b.u32()?, b.u32()?];
                let size = [b.u32()?, b.u32()?];
                if size.iter().any(|&s| s == 0 || s > MAX_TEXTURE_SIDE) {
                    return Err(invalid("texture size"));
                }
                Ok(Texture {
                    id,
                    at: partial.then_some(at),
                    size,
                    rgba: b.take(size[0] as usize * size[1] as usize * 4)?.to_vec(),
                })
            })
            .collect::<io::Result<_>>()?;
        let freed = (0..b.count(8)?)
            .map(|_| b.u64())
            .collect::<io::Result<_>>()?;
        let meshes = (0..b.count(32)?)
            .map(|_| {
                let clip = [b.f32()?, b.f32()?, b.f32()?, b.f32()?];
                let texture = b.u64()?;
                let vertices: Vec<_> = (0..b.count(20)?)
                    .map(|_| {
                        Ok(Vertex {
                            pos: [b.f32()?, b.f32()?],
                            uv: [b.f32()?, b.f32()?],
                            color: b.array()?,
                        })
                    })
                    .collect::<io::Result<_>>()?;
                let indices: Vec<u32> = (0..b.count(4)?)
                    .map(|_| b.u32())
                    .collect::<io::Result<_>>()?;
                if !indices.len().is_multiple_of(3)
                    || indices.iter().any(|&i| i as usize >= vertices.len())
                {
                    return Err(invalid("triangles"));
                }
                Ok(Mesh {
                    clip,
                    texture,
                    vertices,
                    indices,
                })
            })
            .collect::<io::Result<_>>()?;
        b.end()?;
        Ok(Self {
            repaint_ms,
            textures,
            freed,
            meshes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(index: u32) -> Frame {
        let vertex = Vertex {
            pos: [1., 2.],
            uv: [0., 1.],
            color: [3, 4, 5, 6],
        };
        Frame {
            repaint_ms: 40,
            textures: vec![Texture {
                id: 7,
                at: Some([1, 2]),
                size: [2, 1],
                rgba: vec![9; 8],
            }],
            freed: vec![8],
            meshes: vec![Mesh {
                clip: [0., 0., 720., 720.],
                texture: 7,
                vertices: vec![vertex; 3],
                indices: vec![0, 1, index],
            }],
        }
    }

    #[test]
    fn messages_survive_the_trip() {
        let input = Input {
            now_ms: 5,
            view: View::Screen(1),
            touches: vec![Touch::Down(1., 2.), Touch::Cancel],
            data: Data {
                locale: "ru".into(),
                readings: vec![Reading {
                    key: "co2".into(),
                    value: Some(600.),
                    text: "600".into(),
                    unit: "ppm".into(),
                }],
                values: vec![("chart".into(), 1)],
            },
        };
        let mut bytes = Vec::new();
        input.write(&mut bytes).unwrap();
        frame(2).write(&mut bytes).unwrap();
        let mut read = &bytes[..];
        assert_eq!(Input::read(&mut read).unwrap(), input);
        assert_eq!(Frame::read(&mut read).unwrap(), frame(2));
    }

    #[test]
    fn a_manifest_survives_the_trip_and_must_fit_the_page() {
        let mut manifest = Manifest {
            name: "Pulse".into(),
            screens: vec!["Chart".into()],
            saver: true,
            home: true,
            settings: vec![Setting {
                key: "span".into(),
                title: "Span".into(),
                kind: Kind::Choice {
                    options: vec!["1".into(), "2".into()],
                    default: 1,
                },
            }],
        };
        let mut bytes = Vec::new();
        hello(&mut bytes, &manifest).unwrap();
        assert_eq!(read_hello(&mut &bytes[..]).unwrap(), manifest);
        manifest.screens = vec!["Chart".into(); MAX_ROWS];
        assert!(hello(&mut bytes, &manifest).is_err());
    }

    #[test]
    fn a_broken_frame_is_refused() {
        let mut bytes = Vec::new();
        frame(3).write(&mut bytes).unwrap();
        assert!(Frame::read(&mut &bytes[..]).is_err());
        bytes.clear();
        frame(2).write(&mut bytes).unwrap();
        bytes.truncate(bytes.len() - 1);
        assert!(Frame::read(&mut &bytes[..]).is_err());
        assert!(Frame::read(&mut &u32::MAX.to_le_bytes()[..]).is_err());
    }
}

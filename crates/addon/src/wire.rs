//! The bytes between the panel and an add-on. An installed add-on outlives
//! updates of the panel, so these types are its own and do not follow egui.
//! Changing a message needs a new [`VERSION`], and the panel keeps reading
//! the older ones.
//!
//! A message is its length as a `u32` and then its fields, little-endian. The
//! add-on starts with [`hello`], which says what it has. Then the panel sends
//! an [`Input`] and waits for the [`Frame`] that answers it.
use std::io::{self, Read, Write};

pub const VERSION: u32 = 2;
/// The first version, which [`Input::write`] still speaks.
pub const OLDEST: u32 = 1;
const MAGIC: &[u8; 4] = b"AIRA";
/// A frame with a few pictures.
const MAX_MESSAGE: usize = 64 << 20;
/// The side of the largest picture.
pub const MAX_IMAGE_SIDE: u32 = 512;
/// The most text of a shader, in bytes.
pub const MAX_SHADER: usize = 64 << 10;
/// What a frame may draw, so that a broken add-on does not stall the panel.
const MAX_DRAWS: usize = 2048;
const MAX_POINTS: usize = 4096;
const MAX_TEXT: usize = 4096;
/// The repaint delay of a screen that only input changes.
pub const NEVER: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    Cancel,
    /// The back arrow of the panel, or the swipe to it, on an inner page.
    Back,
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

/// The rows of the page of an add-on: its screens and settings share them.
/// The page scrolls when there are more than fit.
pub const MAX_ROWS: usize = 64;
const MAX_OPTIONS: usize = 64;
/// The bytes of pixels the panel keeps for the pictures of an add-on. The
/// library drops the pictures drawn longest ago to stay within.
pub const IMAGE_BUDGET: usize = 32 << 20;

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
    /// It wants the readings of the last day in [`Data::history`].
    pub history: bool,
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
        if self.screens.len() + self.settings.len() > MAX_ROWS {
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

/// Which keyboard [`Draw::Ask`] brings up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keys {
    #[default]
    Text,
    /// Hidden as it is typed, until the eye is tapped.
    Secret,
    /// Digits and a dot.
    Number,
}

/// What an add-on knows about the device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    /// `en`, `ru` and so on.
    pub locale: String,
    /// The local time as seconds since 1970, to the minute. None while the
    /// monitor does not know it. [`Data::date`] takes it apart.
    pub time: Option<i64>,
    pub readings: Vec<Reading>,
    /// The settings of the add-on by key: 0 or 1 for a toggle, the number of
    /// the option for a choice.
    pub values: Vec<(String, u32)>,
    /// The last 24 hours of each sensor by key, a value for every quarter of
    /// an hour, the oldest first, in the unit of [`Reading::value`]. Empty
    /// unless [`Manifest::history`] asks for it and the panel has it.
    pub history: Vec<(String, Vec<Option<f32>>)>,
    /// Outside, when the panel has a current forecast.
    pub weather: Option<Weather>,
}

/// The forecast of the panel. Temperatures are in the unit the user chose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weather {
    /// The name of the city.
    pub city: String,
    pub temp: f32,
    pub sky: Sky,
    /// The lowest and highest temperature of today.
    pub range: Option<(f32, f32)>,
    pub uv: Option<u8>,
    pub aqi: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sky {
    #[default]
    Unknown,
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
    PartlyCloudy,
    PartlyCloudyNight,
}

const SKIES: [Sky; 8] = [
    Sky::Unknown,
    Sky::Sun,
    Sky::Moon,
    Sky::Cloud,
    Sky::Rain,
    Sky::Snow,
    Sky::PartlyCloudy,
    Sky::PartlyCloudyNight,
];

/// A moment of local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    /// 0 is Monday.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
}

impl Data {
    /// The date and time of the monitor, if it knows them.
    pub fn date(&self) -> Option<Date> {
        // Far beyond any clock, and safe to count with.
        let time = self.time.filter(|t| t.unsigned_abs() < 1 << 40)?;
        let (days, seconds) = (time.div_euclid(86400), time.rem_euclid(86400));
        // Howard Hinnant's civil_from_days.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        // Months counted from March.
        let shifted = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted + 2) / 5 + 1;
        let month = if shifted < 10 {
            shifted + 3
        } else {
            shifted - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        Some(Date {
            year: year as i32,
            month: month as u8,
            day: day as u8,
            // 1 January 1970 was a Thursday.
            weekday: (days + 3).rem_euclid(7) as u8,
            hour: (seconds / 3600) as u8,
            minute: (seconds / 60 % 60) as u8,
        })
    }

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
    /// The widths of the characters of the two fonts, for a text of size 1.
    /// Sent with the first input, to an add-on of version 2.
    pub metrics: Option<Metrics>,
    /// What the user typed for the `id` of [`Draw::Ask`].
    pub text: Option<(u32, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub body: Vec<(char, f32)>,
    pub digits: Vec<(char, f32)>,
}

/// Red, green, blue and alpha, not premultiplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// For what matters less.
    pub const GRAY: Self = Self::rgb(160, 160, 160);
    /// The ground of a button or a chart.
    pub const FAINT: Self = Self([255, 255, 255, 24]);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }
}

/// Where a text stands against its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The fonts of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Body,
    Digits,
}

/// Something for the panel to draw, later ones above earlier ones.
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    Text {
        at: [f32; 2],
        size: f32,
        color: Color,
        align: Align,
        font: Font,
        /// Lines are no wider, or 0 for one line.
        width: f32,
        text: String,
    },
    /// Filled when `stroke` is 0.
    Rect {
        /// Left, top, width, height.
        rect: [f32; 4],
        radius: f32,
        stroke: f32,
        color: Color,
    },
    /// Filled when `stroke` is 0.
    Circle {
        center: [f32; 2],
        radius: f32,
        stroke: f32,
        color: Color,
    },
    Line {
        points: Vec<[f32; 2]>,
        stroke: f32,
        color: Color,
    },
    /// A filled shape without dents.
    Polygon { points: Vec<[f32; 2]>, color: Color },
    /// What follows shows only inside this rectangle, until the next one.
    Clip {
        /// Left, top, width, height.
        rect: [f32; 4],
    },
    /// A picture stretched over a rectangle and tinted. Its pixels come once,
    /// with the first frame that draws it, and `key` stands for them after.
    Image {
        key: u64,
        /// Left, top, width, height.
        rect: [f32; 4],
        tint: Color,
        pixels: Option<Pixels>,
    },
    /// A rectangle that the graphics processor fills. The text of the shader
    /// comes once, with the first frame that draws it, and `key` stands for
    /// it after.
    Shader {
        key: u64,
        /// Left, top, width, height.
        rect: [f32; 4],
        /// The most points a side it is computed at, then stretched.
        side: u32,
        /// Numbers that the shader reads as `values`.
        values: [f32; 4],
        source: Option<String>,
    },
    /// Not a drawing: an inner page is open. The panel writes `title` above
    /// it, and Back returns to the add-on rather than leaving the screen.
    Page { title: String },
    /// Not a drawing: forget the pixels of a picture. It comes again before
    /// it is drawn again.
    Drop { key: u64 },
    /// Not a drawing: the panel shows its keyboard to type a text, which
    /// comes back in [`Input::text`] with the same `id`.
    Ask {
        id: u32,
        title: String,
        /// What the field starts with.
        value: String,
        keys: Keys,
    },
}

/// Red, green, blue and alpha of each pixel, not premultiplied.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// When to ask for the next frame without input, or [`NEVER`].
    pub repaint_ms: u32,
    pub draws: Vec<Draw>,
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
    out.push(u8::from(manifest.history));
    send(w, &out)
}

/// The version the add-on speaks and what it has, when this panel can talk to
/// it.
pub fn read_hello(r: &mut impl Read) -> io::Result<(u32, Manifest)> {
    let body = receive(r)?;
    let mut b = Bytes(&body);
    if b.take(4)? != MAGIC {
        return Err(invalid("not an add-on"));
    }
    let version = b.u32()?;
    if !(OLDEST..=VERSION).contains(&version) {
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
    let history = version >= 2 && b.u8()? != 0;
    b.end()?;
    let manifest = Manifest {
        history,
        name,
        screens,
        saver,
        home,
        settings,
    };
    manifest.check()?;
    Ok((version, manifest))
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
fn put_maybe(out: &mut Vec<u8>, v: Option<f32>) {
    out.push(u8::from(v.is_some()));
    put_f32(out, v.unwrap_or_default());
}
fn take_maybe(b: &mut Bytes) -> io::Result<Option<f32>> {
    let (present, value) = (b.u8()? != 0, b.f32()?);
    Ok(present.then_some(value))
}
fn put_strs(out: &mut Vec<u8>, v: &[String]) {
    put_u32(out, v.len() as u32);
    v.iter().for_each(|v| put_str(out, v));
}

impl Input {
    /// In the form of `version`, the one the add-on said it speaks.
    pub fn write(&self, w: &mut impl Write, version: u32) -> io::Result<()> {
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
                Touch::Back => (4, 0., 0.),
            };
            out.push(kind);
            put_f32(&mut out, x);
            put_f32(&mut out, y);
        }
        put_str(&mut out, &self.data.locale);
        out.push(u8::from(self.data.time.is_some()));
        out.extend_from_slice(&self.data.time.unwrap_or_default().to_le_bytes());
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
        if version >= 2 {
            put_u32(&mut out, self.data.history.len() as u32);
            for (key, slots) in &self.data.history {
                put_str(&mut out, key);
                put_u32(&mut out, slots.len() as u32);
                for slot in slots {
                    put_maybe(&mut out, *slot);
                }
            }
            out.push(u8::from(self.data.weather.is_some()));
            if let Some(weather) = &self.data.weather {
                put_str(&mut out, &weather.city);
                put_f32(&mut out, weather.temp);
                out.push(weather.sky as u8);
                put_maybe(&mut out, weather.range.map(|r| r.0));
                put_maybe(&mut out, weather.range.map(|r| r.1));
                put_maybe(&mut out, weather.uv.map(f32::from));
                put_maybe(&mut out, weather.aqi.map(f32::from));
            }
            out.push(u8::from(self.metrics.is_some()));
            if let Some(metrics) = &self.metrics {
                for table in [&metrics.body, &metrics.digits] {
                    put_u32(&mut out, table.len() as u32);
                    for &(c, width) in table {
                        put_u32(&mut out, c.into());
                        put_f32(&mut out, width);
                    }
                }
            }
            out.push(u8::from(self.text.is_some()));
            if let Some((id, text)) = &self.text {
                put_u32(&mut out, *id);
                put_str(&mut out, text);
            }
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
                    4 => Touch::Back,
                    _ => return Err(invalid("unknown touch")),
                })
            })
            .collect::<io::Result<_>>()?;
        let locale = b.str()?;
        let (known, time) = (b.u8()? != 0, i64::from_le_bytes(b.array()?));
        let time = known.then_some(time);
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
        let history = (0..b.count(8)?)
            .map(|_| {
                let key = b.str()?;
                let slots = (0..b.count(5)?)
                    .map(|_| take_maybe(&mut b))
                    .collect::<io::Result<_>>()?;
                Ok((key, slots))
            })
            .collect::<io::Result<_>>()?;
        let weather = match b.u8()? {
            0 => None,
            _ => {
                let (city, temp) = (b.str()?, b.f32()?);
                let sky = SKIES.get(usize::from(b.u8()?)).copied();
                let sky = sky.unwrap_or_default();
                let (low, high) = (take_maybe(&mut b)?, take_maybe(&mut b)?);
                Some(Weather {
                    city,
                    temp,
                    sky,
                    range: low.zip(high),
                    uv: take_maybe(&mut b)?.map(|v| v as u8),
                    aqi: take_maybe(&mut b)?.map(|v| v as u16),
                })
            }
        };
        let metrics = match b.u8()? {
            0 => None,
            _ => {
                let mut table = || {
                    (0..b.count(8)?)
                        .map(|_| {
                            let c = char::from_u32(b.u32()?);
                            Ok((c.ok_or_else(|| invalid("not a character"))?, b.f32()?))
                        })
                        .collect::<io::Result<Vec<_>>>()
                };
                Some(Metrics {
                    body: table()?,
                    digits: table()?,
                })
            }
        };
        let text = match b.u8()? {
            0 => None,
            _ => Some((b.u32()?, b.str()?)),
        };
        b.end()?;
        Ok(Self {
            text,
            metrics,
            now_ms,
            view,
            touches,
            data: Data {
                locale,
                time,
                readings,
                values,
                history,
                weather,
            },
        })
    }
}

impl Frame {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let mut out = Vec::new();
        put_u32(&mut out, self.repaint_ms);
        put_u32(&mut out, self.draws.len() as u32);
        for draw in &self.draws {
            draw.put(&mut out);
        }
        send(w, &out)
    }

    /// Every number of the result is finite and its size is within bounds.
    pub fn read(r: &mut impl Read) -> io::Result<Self> {
        let body = receive(r)?;
        let mut b = Bytes(&body);
        let repaint_ms = b.u32()?;
        // The shortest drawing is a line of no points.
        let count = b.count(13)?;
        if count > MAX_DRAWS {
            return Err(invalid("too many drawings"));
        }
        let draws = (0..count)
            .map(|_| Draw::take(&mut b))
            .collect::<io::Result<_>>()?;
        b.end()?;
        Ok(Self { repaint_ms, draws })
    }
}

impl Draw {
    fn put(&self, out: &mut Vec<u8>) {
        let floats = |out: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|&v| put_f32(out, v));
        match self {
            Self::Text {
                at,
                size,
                color,
                align,
                font,
                width,
                text,
            } => {
                out.push(0);
                out.extend_from_slice(&color.0);
                floats(out, at);
                floats(out, &[*size, *width]);
                out.push(match align {
                    Align::Left => 0,
                    Align::Center => 1,
                    Align::Right => 2,
                });
                out.push(u8::from(*font == Font::Digits));
                put_str(out, text);
            }
            Self::Rect {
                rect,
                radius,
                stroke,
                color,
            } => {
                out.push(1);
                out.extend_from_slice(&color.0);
                floats(out, rect);
                floats(out, &[*radius, *stroke]);
            }
            Self::Circle {
                center,
                radius,
                stroke,
                color,
            } => {
                out.push(2);
                out.extend_from_slice(&color.0);
                floats(out, center);
                floats(out, &[*radius, *stroke]);
            }
            Self::Line {
                points,
                stroke,
                color,
            } => {
                out.push(3);
                out.extend_from_slice(&color.0);
                floats(out, &[*stroke]);
                put_u32(out, points.len() as u32);
                points.iter().for_each(|p| floats(out, p));
            }
            Self::Polygon { points, color } => {
                out.push(4);
                out.extend_from_slice(&color.0);
                put_u32(out, points.len() as u32);
                points.iter().for_each(|p| floats(out, p));
            }
            Self::Clip { rect } => {
                out.push(5);
                out.extend_from_slice(&Color::default().0);
                floats(out, rect);
            }
            Self::Image {
                key,
                rect,
                tint,
                pixels,
            } => {
                out.push(6);
                out.extend_from_slice(&tint.0);
                out.extend_from_slice(&key.to_le_bytes());
                floats(out, rect);
                out.push(u8::from(pixels.is_some()));
                if let Some(pixels) = pixels {
                    put_u32(out, pixels.width);
                    put_u32(out, pixels.height);
                    out.extend_from_slice(&pixels.rgba);
                }
            }
            Self::Shader {
                key,
                rect,
                side,
                values,
                source,
            } => {
                out.push(7);
                out.extend_from_slice(&Color::default().0);
                out.extend_from_slice(&key.to_le_bytes());
                floats(out, rect);
                put_u32(out, *side);
                floats(out, values);
                out.push(u8::from(source.is_some()));
                if let Some(source) = source {
                    put_str(out, source);
                }
            }
            Self::Drop { key } => {
                out.push(9);
                out.extend_from_slice(&Color::default().0);
                out.extend_from_slice(&key.to_le_bytes());
            }
            Self::Ask {
                id,
                title,
                value,
                keys,
            } => {
                out.push(10);
                out.extend_from_slice(&Color::default().0);
                put_u32(out, *id);
                put_str(out, title);
                put_str(out, value);
                out.push(*keys as u8);
            }
            Self::Page { title } => {
                out.push(8);
                out.extend_from_slice(&Color::default().0);
                put_str(out, title);
            }
        }
    }

    fn take(b: &mut Bytes) -> io::Result<Self> {
        let kind = b.u8()?;
        let color = Color(b.array()?);
        Ok(match kind {
            0 => {
                let at = [b.f32()?, b.f32()?];
                let (size, width) = (b.f32()?, b.f32()?);
                let align = match b.u8()? {
                    0 => Align::Left,
                    1 => Align::Center,
                    2 => Align::Right,
                    _ => return Err(invalid("unknown alignment")),
                };
                let font = match b.u8()? {
                    0 => Font::Body,
                    1 => Font::Digits,
                    _ => return Err(invalid("unknown font")),
                };
                let text = b.str()?;
                if text.len() > MAX_TEXT {
                    return Err(invalid("text too long"));
                }
                Self::Text {
                    at,
                    size,
                    color,
                    align,
                    font,
                    width,
                    text,
                }
            }
            1 => Self::Rect {
                rect: [b.f32()?, b.f32()?, b.f32()?, b.f32()?],
                radius: b.f32()?,
                stroke: b.f32()?,
                color,
            },
            2 => Self::Circle {
                center: [b.f32()?, b.f32()?],
                radius: b.f32()?,
                stroke: b.f32()?,
                color,
            },
            3 => {
                let stroke = b.f32()?;
                let count = b.count(8)?;
                if count > MAX_POINTS {
                    return Err(invalid("too many points"));
                }
                let points = (0..count)
                    .map(|_| Ok([b.f32()?, b.f32()?]))
                    .collect::<io::Result<_>>()?;
                Self::Line {
                    points,
                    stroke,
                    color,
                }
            }
            4 => {
                let count = b.count(8)?;
                if count > MAX_POINTS {
                    return Err(invalid("too many points"));
                }
                let points = (0..count)
                    .map(|_| Ok([b.f32()?, b.f32()?]))
                    .collect::<io::Result<_>>()?;
                Self::Polygon { points, color }
            }
            5 => Self::Clip {
                rect: [b.f32()?, b.f32()?, b.f32()?, b.f32()?],
            },
            6 => {
                let key = b.u64()?;
                let rect = [b.f32()?, b.f32()?, b.f32()?, b.f32()?];
                let pixels = match b.u8()? {
                    0 => None,
                    _ => {
                        let (width, height) = (b.u32()?, b.u32()?);
                        if [width, height]
                            .iter()
                            .any(|&side| side == 0 || side > MAX_IMAGE_SIDE)
                        {
                            return Err(invalid("picture size"));
                        }
                        let rgba = b.take(width as usize * height as usize * 4)?.to_vec();
                        Some(Pixels {
                            width,
                            height,
                            rgba,
                        })
                    }
                };
                Self::Image {
                    key,
                    rect,
                    tint: color,
                    pixels,
                }
            }
            7 => {
                let key = b.u64()?;
                let rect = [b.f32()?, b.f32()?, b.f32()?, b.f32()?];
                let side = b.u32()?;
                let values = [b.f32()?, b.f32()?, b.f32()?, b.f32()?];
                let source = match b.u8()? {
                    0 => None,
                    _ => Some(b.str()?),
                };
                if source.as_ref().is_some_and(|s| s.len() > MAX_SHADER) {
                    return Err(invalid("the shader is too long"));
                }
                Self::Shader {
                    key,
                    rect,
                    side,
                    values,
                    source,
                }
            }
            8 => Self::Page { title: b.str()? },
            9 => Self::Drop { key: b.u64()? },
            10 => Self::Ask {
                id: b.u32()?,
                title: b.str()?,
                value: b.str()?,
                keys: match b.u8()? {
                    1 => Keys::Secret,
                    2 => Keys::Number,
                    _ => Keys::Text,
                },
            },
            _ => return Err(invalid("unknown drawing")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        let color = Color([1, 2, 3, 4]);
        Frame {
            repaint_ms: 40,
            draws: vec![
                Draw::Text {
                    at: [1., 2.],
                    size: 30.,
                    color,
                    align: Align::Right,
                    font: Font::Digits,
                    width: 100.,
                    text: "600".into(),
                },
                Draw::Rect {
                    rect: [1., 2., 3., 4.],
                    radius: 5.,
                    stroke: 0.,
                    color,
                },
                Draw::Circle {
                    center: [1., 2.],
                    radius: 3.,
                    stroke: 1.,
                    color,
                },
                Draw::Line {
                    points: vec![[1., 2.], [3., 4.]],
                    stroke: 2.,
                    color,
                },
                Draw::Polygon {
                    points: vec![[1., 2.], [3., 4.], [5., 6.]],
                    color,
                },
                Draw::Clip {
                    rect: [1., 2., 3., 4.],
                },
                Draw::Image {
                    key: 7,
                    rect: [1., 2., 3., 4.],
                    tint: color,
                    pixels: Some(Pixels {
                        width: 1,
                        height: 2,
                        rgba: vec![9; 8],
                    }),
                },
                Draw::Shader {
                    key: 8,
                    rect: [1., 2., 3., 4.],
                    side: 360,
                    values: [1., 2., 3., 4.],
                    source: Some("void main(){}".into()),
                },
                Draw::Page {
                    title: "Details".into(),
                },
                Draw::Drop { key: 7 },
                Draw::Ask {
                    id: 3,
                    title: "Name".into(),
                    value: "Home".into(),
                    keys: Keys::Secret,
                },
            ],
        }
    }

    #[test]
    fn messages_survive_the_trip() {
        let input = Input {
            now_ms: 5,
            view: View::Screen(1),
            touches: vec![Touch::Down(1., 2.), Touch::Cancel, Touch::Back],
            text: Some((3, "Дом".into())),
            metrics: Some(Metrics {
                body: vec![('ж', 0.6)],
                digits: vec![('1', 0.4)],
            }),
            data: Data {
                locale: "ru".into(),
                time: Some(1_798_000_000),
                readings: vec![Reading {
                    key: "co2".into(),
                    value: Some(600.),
                    text: "600".into(),
                    unit: "ppm".into(),
                }],
                values: vec![("chart".into(), 1)],
                history: vec![("co2".into(), vec![Some(1.), None])],
                weather: Some(Weather {
                    city: "Oslo".into(),
                    temp: -3.,
                    sky: Sky::Snow,
                    range: Some((-5., 1.)),
                    uv: Some(2),
                    aqi: None,
                }),
            },
        };
        let mut bytes = Vec::new();
        input.write(&mut bytes, VERSION).unwrap();
        frame().write(&mut bytes).unwrap();
        let mut read = &bytes[..];
        assert_eq!(Input::read(&mut read).unwrap(), input);
        assert_eq!(Frame::read(&mut read).unwrap(), frame());
    }

    #[test]
    fn a_time_splits_into_its_date() {
        let date = |time| {
            let data = Data {
                time: Some(time),
                ..Default::default()
            };
            data.date().unwrap()
        };
        let start = date(0);
        assert_eq!((start.year, start.month, start.day), (1970, 1, 1));
        assert_eq!(start.weekday, 3);
        // Tuesday, 29 February 2028 at 23:59.
        let leap = date(1_835_481_540);
        assert_eq!((leap.year, leap.month, leap.day), (2028, 2, 29));
        assert_eq!((leap.weekday, leap.hour, leap.minute), (1, 23, 59));
        assert_eq!(Data::default().date(), None);
    }

    #[test]
    fn a_manifest_survives_the_trip_and_must_fit_the_page() {
        let mut manifest = Manifest {
            history: true,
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
        assert_eq!(
            read_hello(&mut &bytes[..]).unwrap(),
            (VERSION, manifest.clone())
        );
        manifest.screens = vec!["Chart".into(); MAX_ROWS];
        assert!(hello(&mut bytes, &manifest).is_err());
    }

    #[test]
    fn a_broken_frame_is_refused() {
        let mut bytes = Vec::new();
        let mut broken = frame();
        broken.draws = vec![broken.draws[3].clone(); MAX_DRAWS + 1];
        broken.write(&mut bytes).unwrap();
        assert!(Frame::read(&mut &bytes[..]).is_err());
        bytes.clear();
        frame().write(&mut bytes).unwrap();
        bytes.truncate(bytes.len() - 1);
        assert!(Frame::read(&mut &bytes[..]).is_err());
        assert!(Frame::read(&mut &u32::MAX.to_le_bytes()[..]).is_err());
    }
}

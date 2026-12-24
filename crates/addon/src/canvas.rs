//! What an add-on draws on. It only lists what to draw, the panel does the
//! drawing.
use crate::wire::{self, Align, Color, Draw, Font, Keys, Metrics, Pixels, Touch};
use std::{
    collections::HashSet,
    hash::{Hash, Hasher},
    time::Duration,
};

/// A finger that moved farther did not tap.
const SLOP: f32 = 20.;

/// The finger on the display, followed from frame to frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Finger {
    /// Where it went down.
    pub from: [f32; 2],
    /// Where it is now.
    pub at: [f32; 2],
    /// It left `from` farther than a tap does.
    pub moved: bool,
}

/// A picture of the add-on, such as an icon.
pub struct Image {
    key: u64,
    pixels: Pixels,
}

impl Image {
    /// `rgba` has red, green, blue and alpha for each pixel, row by row. None
    /// when it does not have that many, or a side is over
    /// [`wire::MAX_IMAGE_SIDE`].
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let sides = 1..=wire::MAX_IMAGE_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return None;
        }
        if rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        // Equal pictures share their pixels in the panel.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (width, height, &rgba).hash(&mut hasher);
        Some(Self {
            key: hasher.finish(),
            pixels: Pixels {
                width,
                height,
                rgba,
            },
        })
    }
}

/// A program for the graphics processor: the body of a fragment shader in
/// GLSL ES 2.0. It declares its functions and `void main()`; `at` runs from 0
/// to 1 across the rectangle and down it, and `values` are the numbers of
/// [`Canvas::shader`].
pub struct Shader {
    key: u64,
    source: String,
    side: u32,
}

impl Shader {
    pub fn new(source: &str) -> Self {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        source.hash(&mut hasher);
        Self {
            key: hasher.finish(),
            source: source.into(),
            side: 720,
        }
    }

    /// Compute at most `side` points across and down, then stretch: a heavy
    /// effect is too slow for the whole display of the CGS1.
    pub fn at_most(mut self, side: u32) -> Self {
        self.side = side.clamp(16, 720);
        self
    }
}

/// What a canvas keeps from frame to frame.
#[derive(Default)]
pub(crate) struct Memory {
    /// The finger that is down.
    pub(crate) held: Option<Finger>,
    pub(crate) metrics: Metrics,
    /// The shaders the panel already has.
    pub(crate) sent: HashSet<u64>,
    /// The pictures it has: the key, the bytes and the frame that drew each
    /// last.
    images: Vec<(u64, usize, u64)>,
    /// The number of the frame.
    frame: u64,
    /// The inner pages that are open, the last one in sight.
    pub(crate) pages: Vec<(u32, String)>,
    /// The screen they belong to.
    pub(crate) screen: usize,
}

/// A number that moves to where it should be instead of jumping there. Keep
/// it in the add-on and read it with [`Canvas::ease`]. The default starts at 0.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Duration,
    over: Duration,
}

impl Tween {
    /// One that rests at `value`.
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            ..Self::default()
        }
    }

    /// Fast at first and slowing down, so a new target half way does not
    /// look like a stop.
    fn at(&self, now: Duration) -> f32 {
        let passed = now.saturating_sub(self.start);
        if passed >= self.over {
            return self.to;
        }
        let left = 1. - passed.as_secs_f32() / self.over.as_secs_f32();
        self.to - (self.to - self.from) * left * left * left
    }
}

/// One frame: the touches since the last one and the list of what to draw.
pub struct Canvas<'a> {
    memory: &'a mut Memory,
    now_ms: u64,
    touches: Vec<Touch>,
    tap: Option<[f32; 2]>,
    /// The finger that is down, or was until this frame.
    finger: Option<Finger>,
    /// How far it moved since the last frame.
    motion: [f32; 2],
    pub(crate) draws: Vec<Draw>,
    pub(crate) repaint_ms: u32,
    /// The inner page of this frame. It stays when another one is opened,
    /// which shows in the next frame.
    pub(crate) page: Option<(u32, String)>,
    /// What the user just typed.
    pub(crate) typed: Option<(u32, String)>,
    /// The rectangle that is drawn into, which also takes the taps.
    clipped: Option<[f32; 4]>,
}

impl<'a> Canvas<'a> {
    pub(crate) fn new(now_ms: u64, touches: Vec<Touch>, memory: &'a mut Memory) -> Self {
        let held = &mut memory.held;
        let mut tap = None;
        let mut finger = *held;
        let mut motion = [0., 0.];
        for touch in &touches {
            match *touch {
                Touch::Down(x, y) => {
                    *held = Some(Finger {
                        from: [x, y],
                        at: [x, y],
                        moved: false,
                    });
                    finger = *held;
                }
                Touch::Move(x, y) | Touch::Up(x, y) => {
                    if let Some(down) = held.as_mut() {
                        motion[0] += x - down.at[0];
                        motion[1] += y - down.at[1];
                        down.at = [x, y];
                        down.moved |= (down.from[0] - x).hypot(down.from[1] - y) > SLOP;
                        finger = Some(*down);
                        if matches!(touch, Touch::Up(..)) {
                            if !down.moved {
                                tap = Some([x, y]);
                            }
                            *held = None;
                        }
                    }
                }
                Touch::Cancel => {
                    *held = None;
                    finger = None;
                }
                Touch::Back => {
                    memory.pages.pop();
                    *held = None;
                    finger = None;
                }
            }
        }
        memory.frame += 1;
        let page = memory.pages.last().cloned();
        Self {
            typed: None,
            page,
            memory,
            now_ms,
            touches,
            tap,
            finger,
            motion,
            draws: Vec::new(),
            repaint_ms: wire::NEVER,
            clipped: None,
        }
    }

    /// A finger that went down on what is now out of sight is not down here.
    pub(crate) fn forget_finger(&mut self) {
        self.memory.held = None;
    }

    /// The finger that is down, or was lifted just now.
    pub fn finger(&self) -> Option<Finger> {
        self.finger
    }

    /// How far a finger that went down inside the rectangle moved since the
    /// last frame: for lists and anything else that follows it.
    pub fn drag(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 2] {
        let inside = |f: Finger| within(f.from, x, y, width, height) && f.moved;
        match self.finger.is_some_and(inside) {
            true => self.motion,
            false => [0., 0.],
        }
    }

    /// A steady clock.
    pub fn now(&self) -> Duration {
        Duration::from_millis(self.now_ms)
    }

    /// Ask for a frame after `delay` even without a touch or a new reading.
    pub fn repaint_after(&mut self, delay: Duration) {
        let ms = u32::try_from(delay.as_millis()).unwrap_or(wire::NEVER);
        self.repaint_ms = self.repaint_ms.min(ms);
    }

    /// The value of `tween` on its way to `target`, which it reaches `over`
    /// after the target changes. Frames follow each other until then.
    pub fn ease(&mut self, tween: &mut Tween, target: f32, over: Duration) -> f32 {
        let now = self.now();
        if target != tween.to {
            *tween = Tween {
                from: tween.at(now),
                to: target,
                start: now,
                over,
            };
        }
        if now.saturating_sub(tween.start) < tween.over {
            self.repaint_after(Duration::from_millis(16));
        }
        tween.at(now)
    }

    /// The inner page in sight, 0 for the screen itself.
    pub fn route(&self) -> u32 {
        self.page.as_ref().map_or(0, |(route, _)| *route)
    }

    /// Show an inner page of this screen from the next frame on. The panel
    /// writes `title` above it, and its back arrow returns here. `route` is a
    /// number of your own other than 0, which [`Canvas::route`] then gives.
    /// Only a screen has inner pages.
    pub fn open(&mut self, route: u32, title: &str) {
        self.memory.pages.push((route, title.into()));
        self.repaint_ms = 0;
    }

    /// Return from an inner page, as the back arrow of the panel does.
    pub fn back(&mut self) {
        self.memory.pages.pop();
        self.repaint_ms = 0;
    }

    /// Show the keyboard of the panel with `title` above a field that holds
    /// `value`. The text comes back in [`Canvas::typed`] with the same `id`,
    /// a number of your own. Call it on a tap of a screen: the panel does not
    /// open the keyboard otherwise.
    pub fn ask(&mut self, id: u32, title: &str, value: &str, keys: Keys) {
        self.draws.push(Draw::Ask {
            id,
            title: title.into(),
            value: value.into(),
            keys,
        });
    }

    /// What the user typed for `id`, in the one frame after the keyboard
    /// closes. None too when they left it with the back arrow.
    pub fn typed(&self, id: u32) -> Option<&str> {
        let typed = self.typed.as_ref().filter(|(asked, _)| *asked == id)?;
        Some(&typed.1)
    }

    /// The touches since the last frame.
    pub fn touches(&self) -> &[Touch] {
        &self.touches
    }

    /// Where the finger tapped, if it did.
    pub fn tap(&self) -> Option<[f32; 2]> {
        self.tap
    }

    /// A line of text with its middle at `x`, `y`.
    pub fn text(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Body, 0., text);
    }

    /// A line of text that starts at `x`.
    pub fn text_left(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Left, Font::Body, 0., text);
    }

    /// A line of text that ends at `x`.
    pub fn text_right(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Right, Font::Body, 0., text);
    }

    /// Text in the condensed digits of the panel, with its middle at `x`, `y`.
    /// The font has no letters for words.
    pub fn digits(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Digits, 0., text);
    }

    /// Text wrapped to lines no wider than `width`, all of it centred on `x`,
    /// `y`.
    pub fn paragraph(&mut self, x: f32, y: f32, width: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Body, width, text);
    }

    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        at: [f32; 2],
        size: f32,
        color: Color,
        align: Align,
        font: Font,
        width: f32,
        text: &str,
    ) {
        self.draws.push(Draw::Text {
            at,
            size,
            color,
            align,
            font,
            width,
            text: text.into(),
        });
    }

    /// A filled rectangle from its left top corner, with rounded corners.
    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color) {
        self.frame(x, y, width, height, radius, 0., color);
    }

    /// The outline of a rectangle, `stroke` wide. A `stroke` of 0 fills it.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        stroke: f32,
        color: Color,
    ) {
        self.draws.push(Draw::Rect {
            rect: [x, y, width, height],
            radius,
            stroke,
            color,
        });
    }

    /// A filled circle around `x`, `y`.
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.ring(x, y, radius, 0., color);
    }

    /// The outline of a circle, `stroke` wide. A `stroke` of 0 fills it.
    pub fn ring(&mut self, x: f32, y: f32, radius: f32, stroke: f32, color: Color) {
        self.draws.push(Draw::Circle {
            center: [x, y],
            radius,
            stroke,
            color,
        });
    }

    /// A filled shape with corners at `points`, without dents.
    pub fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        self.draws.push(Draw::Polygon {
            points: points.into(),
            color,
        });
    }

    /// Show what follows only inside the rectangle, such as a list that
    /// scrolls. [`Canvas::unclip`] ends it.
    pub fn clip(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.clipped = Some([x, y, width, height]);
        self.draws.push(Draw::Clip {
            rect: [x, y, width, height],
        });
    }

    pub fn unclip(&mut self) {
        self.clip(0., 0., 720., 720.);
        self.clipped = None;
    }

    /// `image` stretched over the rectangle. A `tint` of white keeps its
    /// colors.
    pub fn image(&mut self, image: &Image, x: f32, y: f32, width: f32, height: f32, tint: Color) {
        let new = self.keep(image.key, image.pixels.rgba.len());
        self.draws.push(Draw::Image {
            key: image.key,
            rect: [x, y, width, height],
            tint,
            pixels: new.then(|| image.pixels.clone()),
        });
    }

    /// Note that this frame draws a picture. True when the panel does not
    /// have its pixels.
    fn keep(&mut self, key: u64, bytes: usize) -> bool {
        let frame = self.memory.frame;
        let images = &mut self.memory.images;
        if let Some(image) = images.iter_mut().find(|i| i.0 == key) {
            image.2 = frame;
            return false;
        }
        let mut held: usize = images.iter().map(|i| i.1).sum();
        while held + bytes > wire::IMAGE_BUDGET {
            // Those of this frame stay.
            let oldest = (0..images.len())
                .filter(|&i| images[i].2 < frame)
                .min_by_key(|&i| images[i].2);
            let Some(oldest) = oldest else {
                break;
            };
            let (key, bytes, _) = images.remove(oldest);
            held -= bytes;
            self.draws.push(Draw::Drop { key });
        }
        images.push((key, bytes, frame));
        true
    }

    /// Fill the rectangle with `shader`, which reads `values`. It costs
    /// little to send, so animate it with [`Canvas::repaint_after`].
    pub fn shader(&mut self, shader: &Shader, area: crate::Area, values: [f32; 4]) {
        let new = self.memory.sent.insert(shader.key);
        self.draws.push(Draw::Shader {
            key: shader.key,
            rect: [area.x, area.y, area.width, area.height],
            side: shader.side,
            values,
            source: new.then(|| shader.source.clone()),
        });
    }

    /// How wide the panel draws a line of `text` of this size, before it wraps
    /// or cuts it. 0 on a panel that does not say.
    pub fn width(&self, size: f32, text: &str) -> f32 {
        measure(&self.memory.metrics.body, size, text)
    }

    /// As [`Canvas::width`], for [`Canvas::digits`].
    pub fn digits_width(&self, size: f32, text: &str) -> f32 {
        measure(&self.memory.metrics.digits, size, text)
    }

    /// A line through `points`, `stroke` wide.
    pub fn line(&mut self, points: &[[f32; 2]], stroke: f32, color: Color) {
        self.draws.push(Draw::Line {
            points: points.into(),
            stroke,
            color,
        });
    }

    /// A button with a label. True when the finger tapped it.
    pub fn button(&mut self, x: f32, y: f32, width: f32, height: f32, label: &str) -> bool {
        self.rect(x, y, width, height, 16., Color::FAINT);
        let (cx, cy) = (x + width / 2., y + height / 2.);
        self.text(cx, cy, 32., Color::WHITE, label);
        self.tapped_in(x, y, width, height)
    }

    /// Whether the finger tapped inside the rectangle, where it is in sight.
    pub(crate) fn tapped_in(&self, x: f32, y: f32, width: f32, height: f32) -> bool {
        self.tap.is_some_and(|at| {
            let clip = self.clipped;
            let seen = clip.is_none_or(|[x, y, w, h]| within(at, x, y, w, h));
            seen && within(at, x, y, width, height)
        })
    }

    /// A switch of 108 × 60 from its left top corner. True when the finger
    /// turned it.
    pub fn toggle(&mut self, x: f32, y: f32, on: &mut bool) -> bool {
        let turned = self.tapped_in(x - 10., y - 10., 128., 80.);
        *on ^= turned;
        let (ground, knob, at) = match *on {
            true => (Color::WHITE, crate::ui::BACKGROUND, x + 78.),
            false => (Color::rgb(66, 71, 74), Color::WHITE, x + 30.),
        };
        self.rect(x, y, 108., 60., 30., ground);
        self.circle(at, y + 30., 24., knob);
        turned
    }

    /// A track from `x` to `x + width` at `y` with a knob for `value` between
    /// `min` and `max`. True when the finger moved it.
    pub fn slider(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        value: &mut f32,
        min: f32,
        max: f32,
    ) -> bool {
        let span = (max - min).max(f32::MIN_POSITIVE);
        let held = self
            .finger
            .filter(|f| within(f.from, x - 30., y - 40., width + 60., 80.));
        let before = *value;
        if let Some(finger) = held {
            *value = min + span * ((finger.at[0] - x) / width).clamp(0., 1.);
        }
        let share = ((*value - min) / span).clamp(0., 1.);
        self.line(&[[x, y], [x + width, y]], 6., Color::FAINT);
        self.line(&[[x, y], [x + width * share, y]], 6., Color::WHITE);
        self.circle(x + width * share, y, 18., Color::WHITE);
        *value != before
    }

    /// A part of a circle around `x`, `y`, `stroke` wide: from `start` for
    /// `sweep` degrees, clockwise from three o'clock.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        start: f32,
        sweep: f32,
        stroke: f32,
        color: Color,
    ) {
        let sweep = sweep.clamp(-360., 360.);
        // A corner every few degrees, which looks round at this size.
        let steps = (sweep.abs() / 4.).ceil().max(1.) as usize;
        let points: Vec<_> = (0..=steps)
            .map(|i| {
                let angle = (start + sweep * i as f32 / steps as f32).to_radians();
                [x + radius * angle.cos(), y + radius * angle.sin()]
            })
            .collect();
        self.line(&points, stroke, color);
    }
}

/// The panel kerns too, so a long line may differ by a few points.
fn measure(table: &[(char, f32)], size: f32, text: &str) -> f32 {
    let one = |c| table.iter().find(|(t, _)| *t == c).map(|(_, w)| *w);
    // A character the panel did not list is about as wide as a letter.
    let other = one('n').or_else(|| one('0')).unwrap_or_default();
    size * text.chars().map(|c| one(c).unwrap_or(other)).sum::<f32>()
}

fn within([px, py]: [f32; 2], x: f32, y: f32, width: f32, height: f32) -> bool {
    (x..=x + width).contains(&px) && (y..=y + height).contains(&py)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_presses_the_button_under_it_even_across_frames() {
        let mut down = Memory::default();
        let mut first = Canvas::new(0, vec![Touch::Down(100., 100.)], &mut down);
        assert!(!first.button(0., 0., 200., 200., "a"));
        let mut second = Canvas::new(1, vec![Touch::Up(105., 100.)], &mut down);
        assert!(second.button(0., 0., 200., 200., "a"));
        assert!(!second.button(300., 0., 200., 200., "b"));
    }

    #[test]
    fn a_slider_and_a_list_follow_the_finger() {
        let mut memory = Memory::default();
        let mut value = 0.;
        let mut frame = Canvas::new(0, vec![Touch::Down(100., 50.)], &mut memory);
        assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
        assert_eq!(value, 5.);
        let mut frame = Canvas::new(1, vec![Touch::Move(150., 90.)], &mut memory);
        assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
        assert_eq!(value, 7.5);
        assert_eq!(frame.drag(0., 0., 200., 100.), [50., 40.]);
        // A finger that went down elsewhere is not its own.
        assert_eq!(frame.drag(300., 0., 200., 100.), [0., 0.]);
        let frame = Canvas::new(2, vec![Touch::Up(150., 90.)], &mut memory);
        assert_eq!(frame.tap(), None);
        let frame = Canvas::new(3, Vec::new(), &mut memory);
        assert_eq!(frame.finger(), None);
    }

    #[test]
    fn a_picture_is_sent_once_and_text_is_measured() {
        let mut memory = Memory::default();
        memory.metrics.body = vec![('a', 0.5), ('n', 0.6)];
        let image = Image::new(1, 1, vec![255; 4]).unwrap();
        assert!(Image::new(1, 2, vec![255; 4]).is_none());
        for first in [true, false] {
            let mut frame = Canvas::new(0, Vec::new(), &mut memory);
            frame.image(&image, 0., 0., 10., 10., Color::WHITE);
            let sent = matches!(
                &frame.draws[0],
                Draw::Image {
                    pixels: Some(_),
                    ..
                }
            );
            assert_eq!(sent, first);
            // `?` is not listed and counts as an `n`.
            assert_eq!(frame.width(10., "a?"), 11.);
        }
    }

    #[test]
    fn the_pictures_drawn_longest_ago_make_room() {
        let mut memory = Memory::default();
        // A megabyte each, so the panel keeps 32.
        let picture = |n: u8| Image::new(512, 512, vec![n; 512 * 512 * 4]).unwrap();
        let mut draw = |n: u8| {
            let mut frame = Canvas::new(0, Vec::new(), &mut memory);
            frame.image(&picture(n), 0., 0., 10., 10., Color::WHITE);
            let dropped = frame.draws.iter().find_map(|draw| match draw {
                Draw::Drop { key } => Some(*key),
                _ => None,
            });
            let sent = matches!(
                frame.draws.last(),
                Some(Draw::Image {
                    pixels: Some(_),
                    ..
                })
            );
            (sent, dropped)
        };
        for n in 0..32 {
            assert_eq!(draw(n), (true, None));
        }
        assert_eq!(draw(0), (false, None));
        assert_eq!(draw(32), (true, Some(picture(1).key)));
        assert_eq!(draw(1), (true, Some(picture(2).key)));
    }

    #[test]
    fn a_tap_turns_a_switch() {
        let mut memory = Memory::default();
        let touches = vec![Touch::Down(10., 10.), Touch::Up(10., 10.)];
        let mut on = false;
        assert!(Canvas::new(0, touches, &mut memory).toggle(0., 0., &mut on));
        assert!(on);
    }

    #[test]
    fn a_tween_moves_to_its_target_and_rests() {
        let mut memory = Memory::default();
        let mut tween = Tween::new(100.);
        let over = Duration::from_millis(200);
        let mut frame = |now, target| {
            let mut canvas = Canvas::new(now, Vec::new(), &mut memory);
            let value = canvas.ease(&mut tween, target, over);
            (value, canvas.repaint_ms != wire::NEVER)
        };
        assert_eq!(frame(0, 100.), (100., false));
        assert_eq!(frame(1000, 200.), (100., true));
        assert_eq!(frame(1100, 200.), (187.5, true));
        // Turned back half way, it starts from where it is.
        assert_eq!(frame(1100, 100.), (187.5, true));
        assert_eq!(frame(1300, 100.), (100., false));
    }

    #[test]
    fn pages_open_over_each_other_and_close() {
        let mut memory = Memory::default();
        let mut frame = Canvas::new(0, Vec::new(), &mut memory);
        frame.open(1, "One");
        // This frame still draws the page it began with.
        assert_eq!(frame.route(), 0);
        let mut frame = Canvas::new(1, Vec::new(), &mut memory);
        assert_eq!(frame.route(), 1);
        frame.open(2, "Two");
        assert_eq!(Canvas::new(2, Vec::new(), &mut memory).route(), 2);
        let mut frame = Canvas::new(3, vec![Touch::Back], &mut memory);
        assert_eq!(frame.route(), 1);
        frame.back();
        assert_eq!(Canvas::new(4, Vec::new(), &mut memory).route(), 0);
    }

    #[test]
    fn a_swipe_is_no_tap() {
        let touches = vec![
            Touch::Down(100., 100.),
            Touch::Move(400., 100.),
            Touch::Up(100., 100.),
        ];
        assert_eq!(Canvas::new(0, touches, &mut Memory::default()).tap(), None);
    }
}

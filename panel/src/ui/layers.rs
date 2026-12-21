//! Only one large static surface is kept at a time. Menu gestures copy a viewport
//! of the laid-out grid. Clock hands and flip digits are composed over a fixed face.
use super::*;
use crate::screen::Effect;
use crate::{
    nav::{GRID_HEIGHT, MAX_SCROLL, MENU_TOP},
    screen::Mode,
    system::Power,
};

pub(super) use super::PANEL_BACKGROUND;

/// Rows of the history title, back and help buttons.
const HISTORY_HEADER: usize = 110;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    /// The menu grid in a language, with or without the Add-ons tile.
    Menu(crate::locale::Locale, bool),
    /// The cards and the quick panel, with the look of package buttons.
    Cards(usize, u64),
    History(history::Metric, history::Window, crate::locale::Locale),
    Dial,
    Flip,
}
// Keep the sensor page on the left of the raster buffer. Only one
// neighbour is visible at a time, so share the other half between them.
#[derive(Clone, Copy, PartialEq)]
enum Neighbor {
    /// The quick panel, with the look of package buttons.
    Quick(u64),
    Light(u16, f32),
    Summary(i64, u64, bool),
}
pub(super) struct Layer {
    kind: Kind,
    card_prefs: Option<crate::screen::Preferences>,
    flip_face: Option<savers::FlipFace>,
    pixels: Vec<Pixel>,
    neighbor: Neighbor,
    // The summary beside the last page during a wrap-around swipe, while
    // the neighbour half holds that last page.
    far: Vec<Pixel>,
    far_key: Option<Neighbor>,
    // Rotate only the small overlays without rebuilding the swipe surface.
    preparing: Vec<Pos2>,
}

impl Layer {
    /// Rows of the sensors page, its neighbour and the spare summary.
    #[allow(clippy::type_complexity)]
    fn rows<'a>(
        &'a self,
    ) -> (
        impl Fn(usize) -> &'a [Pixel],
        impl Fn(usize) -> &'a [Pixel],
        impl Fn(usize) -> &'a [Pixel],
    ) {
        let px = &self.pixels;
        let far = &self.far;
        (
            move |y| &px[y * 2 * SIDE..y * 2 * SIDE + SIDE],
            move |y| &px[y * 2 * SIDE + SIDE..(y + 1) * 2 * SIDE],
            move |y| &far[y * SIDE..(y + 1) * SIDE],
        )
    }
}

pub(super) struct Bitmap {
    pub(super) w: usize,
    pub(super) data: Vec<u8>,
}
impl Bitmap {
    pub(super) fn load(bytes: &[u8]) -> Result<Self> {
        let (size, data) = rgba(bytes)?;
        Ok(Self { w: size[0], data })
    }
    pub(super) fn draw(&self, dst: &mut [Pixel], x: usize, y: usize) {
        for (row, src) in self.data.chunks_exact(4 * self.w).enumerate() {
            let at = (y + row) * SIDE + x;
            for (p, s) in dst[at..at + self.w].iter_mut().zip(src.as_chunks::<4>().0) {
                let [r, g, b, a] = *s;
                if a == 0 {
                    continue;
                }
                if a == 255 {
                    *p = [b, g, r, 255];
                    continue;
                }
                for (d, v) in p.iter_mut().zip([b, g, r]) {
                    *d = ((u32::from(*d) * u32::from(255 - a) + u32::from(v) * u32::from(a) + 127)
                        / 255) as u8;
                }
            }
        }
    }
}

impl Egui {
    pub(super) fn invalidate_cards(&mut self) {
        if self
            .layer
            .as_ref()
            .is_some_and(|l| matches!(l.kind, Kind::Cards(..)))
        {
            self.discard_layer();
        }
        if self
            .previous_layer
            .as_ref()
            .is_some_and(|l| matches!(l.kind, Kind::Cards(..)))
        {
            self.previous_layer = None;
        }
    }

    fn discard_layer(&mut self) {
        if let Some(layer) = self.layer.take() {
            self.spare = layer.pixels;
        }
    }

    pub(super) fn cached_preparing_icons(&self, p: &Painter, dx: f32) {
        if let Some(layer) = &self.layer {
            self.preparing_icons(p, &layer.preparing, dx);
        }
    }

    /// Call after render. The long TVOC timers use the collector cadence.
    pub fn preparation_interval(&self) -> Option<std::time::Duration> {
        let preparing = if self.gpu_active() {
            self.gpu_preparing()
        } else {
            self.layer.as_ref().is_some_and(|l| !l.preparing.is_empty())
        };
        (self.app.screen.mode == Mode::Active
            && self.app.navigation.page == Page::Sensors
            && !self.app.tvoc_modal()
            && self.use_cards()
            && preparing)
            .then_some(std::time::Duration::from_millis(50))
    }

    pub(super) fn use_cards(&self) -> bool {
        (matches!(self.app.navigation.page, Page::Sensors | Page::Quick | Page::Summary)
            || self.app.navigation.motion.sliding_light())
            && self.app.power == Power::Closed
            && self.app.navigation.motion.card() >= 1.
            && self.app.navigation.motion.light(false).1 == 0.
            // Package screens are painted directly: the cached layer holds
            // only the stock home pages.
            && self.app.packages.carousel_len() == 0
    }

    pub(super) fn use_history_controls(&self) -> bool {
        if self.gpu_history() {
            return false;
        }
        let right = self.app.history.window == history::Window::Month;
        self.app.navigation.page == Page::History
            && self.app.screen.mode == Mode::Active
            && self.app.power == Power::Closed
            && self
                .app
                .navigation
                .motion
                .segment_position(segments::Segments::History, right)
                == f32::from(right)
    }

    /// While the period switch moves, the header comes from the history
    /// layer of either period and egui draws only the switch.
    pub(super) fn history_header(&self) -> Option<&[Pixel]> {
        let animating = self.app.navigation.page == Page::History
            && self.app.screen.mode == Mode::Active
            && self.app.power == Power::Closed
            && !self.use_history_controls();
        let metric = self.app.history_metric();
        let locale = self.app.screen.prefs.locale;
        [&self.layer, &self.previous_layer]
            .into_iter()
            .flatten()
            .find(|l| matches!(l.kind, Kind::History(m, _, loc) if m == metric && loc == locale))
            .filter(|_| animating)
            .map(|l| &l.pixels[..HISTORY_HEADER * SIDE])
    }

    pub(super) fn background(&mut self, frame: &mut [Pixel]) {
        let scrolling = self.app.screen.mode == Mode::Active && self.app.power == Power::Closed;
        #[cfg(feature = "gpu-bench")]
        if scrolling && self.app.navigation.page == Page::History {
            self.engine.begin_history(PANEL_BACKGROUND);
            if self.engine.gpu_history() {
                return;
            }
        }
        if scrolling && self.app.navigation.page == Page::Location(crate::location::View::List) {
            self.draw_scroll(frame);
            return;
        }
        self.draw_layer(frame);
        if scrolling && self.app.navigation.page == Page::Menu {
            self.draw_scroll(frame);
        } else {
            self.scroll_cache = None;
        }
        if !scrolling || !self.draw_forecast_strip(frame) {
            self.forecast_strip = None;
            self.forecast_chrome = None;
        }
        if self.app.navigation.page == Page::History
            && self.app.screen.mode == Mode::Active
            && self.app.power == Power::Closed
        {
            if let Some(s) = self.app.visible_series() {
                s.draw_columns(
                    frame,
                    self.app.history.layout(),
                    self.app.visual_scroll(),
                    self.app.history.cursor,
                    self.app.screen.prefs.units,
                );
            }
        }
    }

    // Rasterize the moving controls at their native coordinates. Translating
    // individual shapes can change text and antialiasing by a pixel. Reuse
    // the output frame as scratch space, keeping a single two-page cache.
    fn swap_neighbor(&mut self, frame: &mut [Pixel], summary: bool) {
        let neighbor = if summary {
            let (minute, revision, valid) = self.app.forecast.home_key(&self.app.screen);
            Neighbor::Summary(minute, revision, valid)
        } else if self.app.navigation.motion.sliding_light() {
            Neighbor::Light(
                self.app.screen.brightness(),
                self.app
                    .navigation
                    .motion
                    .switch(379., self.app.screen.prefs.automatic),
            )
        } else {
            Neighbor::Quick(self.app.packages.quick_key())
        };
        if self.layer.as_ref().unwrap().neighbor == neighbor {
            return;
        }
        self.paint_neighbor(frame, neighbor);
        let layer = self.layer.as_mut().unwrap();
        for (src, dst) in frame
            .as_chunks::<SIDE>()
            .0
            .iter()
            .zip(layer.pixels.as_chunks_mut::<{ 2 * SIDE }>().0)
        {
            dst[SIDE..].copy_from_slice(src);
        }
        layer.neighbor = neighbor;
    }

    /// Keeps the summary in the spare buffer for a wrap-around swipe.
    fn far_summary(&mut self, frame: &mut [Pixel]) {
        let (minute, revision, valid) = self.app.forecast.home_key(&self.app.screen);
        let key = Neighbor::Summary(minute, revision, valid);
        if self.layer.as_ref().unwrap().far_key == Some(key) {
            return;
        }
        self.paint_neighbor(frame, key);
        let layer = self.layer.as_mut().unwrap();
        layer.far.clear();
        layer.far.extend_from_slice(frame);
        layer.far_key = Some(key);
    }

    fn paint_neighbor(&mut self, frame: &mut [Pixel], neighbor: Neighbor) {
        let out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 720.))),
                ..Default::default()
            },
            |ui| match neighbor {
                Neighbor::Summary(..) => self.home_summary(ui.painter()),
                Neighbor::Light(..) => self.quick_light(ui.painter(), 0., true),
                Neighbor::Quick(_) => self.quick_buttons(ui.painter(), 0.),
            },
        );
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        frame.fill(PANEL_BACKGROUND);
        self.engine.render(
            &mut BufferMutRef::new(frame, SIDE, SIDE),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
    }

    fn draw_layer(&mut self, frame: &mut [Pixel]) {
        let kind = match self.app.screen.mode {
            Mode::Off => {
                frame.fill([0, 0, 0, 255]);
                return;
            }
            Mode::Active if self.use_cards() => {
                Kind::Cards(self.app.navigation.selected, self.app.packages.quick_key())
            }
            Mode::Active if self.use_history_controls() => Kind::History(
                self.app.history_metric(),
                self.app.history.window,
                self.app.screen.prefs.locale,
            ),
            Mode::Active => {
                if self.app.navigation.page != Page::Menu || self.app.power != Power::Closed {
                    let Some(header) = self.history_header() else {
                        frame.fill(PANEL_BACKGROUND);
                        return;
                    };
                    frame[..header.len()].copy_from_slice(header);
                    frame[header.len()..].fill(PANEL_BACKGROUND);
                    let right = self.app.history.window == history::Window::Month;
                    self.draw_segments(frame, segments::Segments::History, right);
                    return;
                }
                Kind::Menu(self.app.screen.prefs.locale, !self.app.packages.is_empty())
            }
            Mode::Saver if self.app.screen.prefs.eyes => {
                frame.fill([0, 0, 0, 255]);
                return;
            }
            Mode::Saver if self.app.screen.prefs.saver == 0 => Kind::Dial,
            Mode::Saver => Kind::Flip,
        };
        let height = if matches!(kind, Kind::Menu(..)) {
            GRID_HEIGHT as usize
        } else {
            SIDE
        };
        let flip_face = (kind == Kind::Flip).then(|| self.flip_face());
        let card_prefs = matches!(kind, Kind::Cards(..)).then_some(&self.app.screen.prefs);
        let stale = |l: &Layer| {
            l.kind != kind || l.card_prefs.as_ref() != card_prefs || l.flip_face != flip_face
        };
        // Going back to the screen shown before, such as home from the menu,
        // reuses its layer instead of drawing it again.
        if self.layer.as_ref().is_none_or(stale)
            && self.previous_layer.as_ref().is_some_and(|l| !stale(l))
        {
            std::mem::swap(&mut self.layer, &mut self.previous_layer);
        }
        if self.layer.as_ref().is_none_or(stale) {
            // An indoor sample only invalidates the strip below the flaps.
            let reuse = if self.layer.as_ref().is_some_and(|l| {
                l.flip_face
                    .as_ref()
                    .zip(flip_face.as_ref())
                    .is_some_and(|(old, new)| old.same_header(new))
            }) {
                self.layer.take()
            } else {
                if let Some(old) = self.layer.take() {
                    if let Some(older) = self.previous_layer.replace(old) {
                        self.spare = older.pixels;
                    }
                }
                None
            };
            let width = if matches!(kind, Kind::Cards(..)) {
                SIDE * 2
            } else {
                SIDE
            };
            let mut preparing = Vec::new();
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
            let out = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let p = ui.painter();
                    match kind {
                        Kind::Cards(..) => {
                            preparing = self.sensors(
                                &p.with_clip_rect(Rect::from_min_size(
                                    Pos2::ZERO,
                                    vec2(720., 720.),
                                )),
                                0.,
                            );
                            self.quick_buttons(p, 720.);
                        }
                        Kind::Menu(..) => self.menu_grid(p),
                        Kind::History(..) => self.history_controls(p),
                        Kind::Dial => self.image(p, "clock_dial", 0., 0.),
                        Kind::Flip => {
                            let face = flip_face.as_ref().unwrap();
                            if reuse.is_none() {
                                self.flip_background(p, face);
                            }
                            self.flip_sensors(p, face);
                        }
                    }
                },
            );
            let color = match kind {
                Kind::Menu(..) | Kind::Cards(..) | Kind::History(..) => PANEL_BACKGROUND,
                Kind::Dial => [14, 14, 14, 255],
                Kind::Flip => [26, 26, 26, 255],
            };
            let mut pixels = if let Some(mut old) = reuse {
                old.pixels[520 * SIDE..].fill(color);
                old.pixels
            } else {
                let mut pixels = std::mem::take(&mut self.spare);
                if pixels.len() == width * height {
                    pixels.fill(color);
                    pixels
                } else {
                    vec![color; width * height]
                }
            };
            let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
            self.engine.render(
                &mut BufferMutRef::new(&mut pixels, width, height),
                &prims,
                &out.textures_delta,
                out.pixels_per_point,
            );
            self.layer = Some(Layer {
                kind,
                card_prefs: card_prefs.copied(),
                flip_face,
                pixels,
                neighbor: Neighbor::Quick(self.app.packages.quick_key()),
                far: Vec::new(),
                far_key: None,
                preparing,
            });
        }
        let pos = self
            .app
            .navigation
            .motion
            .position(self.app.navigation.page.home_index());
        let has_summary = self.app.has_summary();
        let first = if has_summary { -1. } else { 0. };
        let effect = self.app.screen.prefs.effect;
        let wrap = self.app.screen.prefs.wrap;
        let cards = matches!(kind, Kind::Cards(..));
        // The page a wrap-around index stands for.
        let page = |v: f32| -> i8 {
            let v = v.round();
            if v > 1. {
                first as i8
            } else if v < first {
                1
            } else {
                v as i8
            }
        };
        if cards && matches!(effect, Effect::Cover | Effect::Parallax) {
            if let Some((from, to)) = self.app.navigation.motion.slide_ends() {
                if (pos - to) * (to - from) > 0. {
                    // The bounce moves only the page on the right, which lies
                    // on top. Going back it has slid off, and the page left
                    // underneath stays put.
                    let shift = if to > from {
                        ((pos - to) * SIDE as f32).round() as isize
                    } else {
                        0
                    };
                    let back = if to > from { to - 1. } else { to + 1. };
                    let (top, under) = (page(to), page(back));
                    for index in [top, under] {
                        match index {
                            -1 => self.far_summary(frame),
                            1 => self.swap_neighbor(frame, false),
                            _ => (),
                        }
                    }
                    let layer = self.layer.as_ref().unwrap();
                    let (sensors, neighbor, far) = layer.rows();
                    let pick = |index| -> super::effect::Rows {
                        match index {
                            -1 => &far,
                            0 => &sensors,
                            _ => &neighbor,
                        }
                    };
                    // Without wrap-around nothing lies beyond the end pages.
                    let end = !wrap && (to >= 1. || to <= first);
                    let under = (effect == Effect::Cover && !end).then(|| pick(under));
                    super::effect::bounce(effect, frame, pick(top), under, shift, PANEL_BACKGROUND);
                    return;
                }
            }
        }
        // A bounce past a wrapped turn continues around the ring.
        let pos = if wrap && pos >= 2. {
            pos - 2. + first
        } else if wrap && pos <= first - 1. {
            pos + 2. - first
        } else {
            pos
        };
        if cards && wrap && (pos > 1. || pos < first) {
            // Past either end the last page meets the first one.
            self.swap_neighbor(frame, false);
            if has_summary {
                self.far_summary(frame);
            }
            let o = if pos > 1. { pos - 1. } else { pos - first + 1. };
            let o = (o * SIDE as f32).round().clamp(0., SIDE as f32) as usize;
            let layer = self.layer.as_ref().unwrap();
            let (sensors, last, far) = layer.rows();
            let first: super::effect::Rows = if has_summary { &far } else { &sensors };
            super::effect::frame(effect, frame, &last, first, o, PANEL_BACKGROUND);
            return;
        }
        let shift = (pos * SIDE as f32).round() as i32;
        let summary = shift < 0 && has_summary;
        if matches!(kind, Kind::Cards(..)) && shift != 0 {
            self.swap_neighbor(frame, summary);
        }
        let cached = &self.layer.as_ref().unwrap().pixels;
        if matches!(kind, Kind::Cards(..)) {
            #[cfg(feature = "gpu-bench")]
            if effect == Effect::Slide
                && (0..=SIDE as i32).contains(&shift)
                && self.engine.slide(shift as usize)
            {
                return;
            }
            // Keep the header fixed. Overshoot only exposes the background.
            let offset = shift.unsigned_abs() as usize;
            let shown = offset.min(SIDE);
            let extra = offset.saturating_sub(SIDE).min(SIDE);
            let (sensors, neighbor, _) = self.layer.as_ref().unwrap().rows();
            if extra == 0 && (shift >= 0 || summary) {
                let (left, right, o): (super::effect::Rows, super::effect::Rows, _) = if shift < 0 {
                    (&neighbor, &sensors, SIDE - shown)
                } else {
                    (&sensors, &neighbor, offset)
                };
                super::effect::frame(effect, frame, left, right, o, PANEL_BACKGROUND);
                return;
            }
            if matches!(effect, Effect::Cover | Effect::Parallax) && shift > 0 {
                // Only the page on top overshoots, past the last page.
                super::effect::bounce(
                    effect,
                    frame,
                    &neighbor,
                    None,
                    extra as isize,
                    PANEL_BACKGROUND,
                );
                return;
            }
            for (dst, src) in frame
                .as_chunks_mut::<SIDE>()
                .0
                .iter_mut()
                .zip(cached.as_chunks::<{ SIDE * 2 }>().0)
            {
                // The page on the left of the cache row is the sensors page,
                // the one on the right is its current neighbour.
                let (sensors, neighbor) = src.split_at(SIDE);
                if matches!(effect, Effect::Cover | Effect::Parallax) {
                    // Nothing lies beyond the first page.
                    let page = if summary { neighbor } else { sensors };
                    let extra = if summary { extra } else { shown };
                    dst[..extra].fill(PANEL_BACKGROUND);
                    dst[extra..].copy_from_slice(&page[..SIDE - extra]);
                } else if shift < 0 {
                    if summary {
                        dst[..extra].fill(PANEL_BACKGROUND);
                        dst[extra..shown].copy_from_slice(&src[2 * SIDE - shown..2 * SIDE - extra]);
                    } else {
                        dst[..shown].fill(PANEL_BACKGROUND);
                    }
                    dst[shown..].copy_from_slice(&src[..SIDE - shown]);
                } else {
                    dst[..SIDE - extra].copy_from_slice(&src[offset..offset + SIDE - extra]);
                    dst[SIDE - extra..].fill(PANEL_BACKGROUND);
                }
            }
        } else if matches!(kind, Kind::History(..)) {
            // Only the header and the settled period switch are static.
            let footer = segments::Segments::History.bounds().top() as usize * SIDE;
            let header = HISTORY_HEADER * SIDE;
            frame[..header].copy_from_slice(&cached[..header]);
            frame[header..footer].fill(PANEL_BACKGROUND);
            frame[footer..].copy_from_slice(&cached[footer..]);
        } else if matches!(kind, Kind::Menu(..)) {
            // The grid slides behind the fixed header. Fade only the copied
            // frame, so repeated renders never darken the cached pixels.
            let offset = self
                .app
                .navigation
                .motion
                .visual(self.app.navigation.scroll.clamp(0., MAX_SCROLL))
                .round()
                - MENU_TOP;
            let from = offset.max(0.) as usize * SIDE;
            let target = (-offset).max(0.) as usize * SIDE;
            frame[..target].fill(PANEL_BACKGROUND);
            // Only the end of the grid has a bottom inset. During a drag
            // the next row continues all the way to the edge of the LCD.
            let n = (frame.len() - target).min(cached.len() - from);
            frame[target..target + n].copy_from_slice(&cached[from..from + n]);
            frame[target + n..].fill(PANEL_BACKGROUND);
        } else {
            frame.copy_from_slice(cached);
            if kind == Kind::Flip {
                self.flip_digits(frame);
            }
        }
    }
}

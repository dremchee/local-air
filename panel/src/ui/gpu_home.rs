//! Home pages are painted in their own coordinates. GLES clips the two
//! visible slices and blends the dimming pass underneath the fixed header.
use super::*;
use crate::screen::Effect;
use egui::emath::TSTransform;

const WIDTH: i32 = SIDE as i32;

#[derive(Clone, Copy, Debug)]
struct Slice {
    page: i32,
    start: i32,
    end: i32,
    dx: i32,
    cover: f32,
}

impl Slice {
    fn new(page: i32, dx: i32, start: i32, end: i32) -> Self {
        Self {
            page,
            start,
            end,
            dx,
            cover: 0.,
        }
    }

    fn under(mut self, effect: Effect, offset: i32) -> Self {
        self.dx = match effect {
            Effect::Slide => -offset,
            Effect::Parallax => -offset / 3,
            Effect::Cover => 0,
        };
        if effect != Effect::Slide {
            self.cover = offset as f32 / WIDTH as f32;
        }
        self
    }
}

// Use integer edges so adjacent scissor rectangles never leave a seam.
// The first index is -1 with a clock/weather summary and 0 without one. The
// last is 1, the quick panel.
fn slices(
    position: f32,
    first: i32,
    last: i32,
    wrap: bool,
    effect: Effect,
    slide: Option<(f32, f32)>,
) -> [Option<Slice>; 2] {
    let page = |i: i32| first + (i - first).rem_euclid(last + 1 - first);
    let x = (position * WIDTH as f32).round() as i32;
    if effect != Effect::Slide {
        if let Some((from, to)) = slide.filter(|(from, to)| (position - to) * (to - from) > 0.) {
            // Only the foreground page overshoots. A backward turn has
            // already uncovered its destination completely.
            let dst = to as i32;
            let extra = if to > from {
                (x - dst * WIDTH).clamp(0, WIDTH)
            } else {
                0
            };
            let edge = WIDTH - extra;
            let under = (extra > 0 && effect == Effect::Cover && (wrap || dst < last))
                .then(|| Slice::new(page(dst - 1), 0, edge, WIDTH).under(effect, WIDTH));
            return [under, Some(Slice::new(page(dst), -extra, 0, edge))];
        }
    }
    if !wrap && !(first * WIDTH..=last * WIDTH).contains(&x) {
        // At an unwrapped end only a strip of background is exposed.
        let end = if x < 0 { first } else { last };
        let dx = end * WIDTH - x;
        return [
            Some(Slice::new(end, dx, dx.max(0), (WIDTH + dx).min(WIDTH))),
            None,
        ];
    }
    let left = x.div_euclid(WIDTH);
    let offset = x.rem_euclid(WIDTH);
    let edge = WIDTH - offset;
    [
        Some(Slice::new(page(left), 0, 0, edge).under(effect, offset)),
        (offset > 0).then(|| Slice::new(page(left + 1), edge, edge, WIDTH)),
    ]
}

impl Egui {
    pub(super) fn gpu_home(&self, app: &App, p: &Painter) {
        let nav = app;
        let effect = nav.screen.prefs.effect;
        let visible = slices(
            nav.navigation
                .motion
                .position(nav.navigation.page.home_index()),
            i32::from(nav.first_home()),
            1,
            nav.screen.prefs.wrap,
            effect,
            nav.navigation.motion.slide_ends(),
        );
        for slice in visible.into_iter().flatten() {
            if slice.end > slice.start {
                self.gpu_home_slice(app, p, slice, effect);
            }
        }
        self.header(app, p);
        self.tvoc_warning(app, p);
    }

    fn gpu_home_slice(&self, app: &App, p: &Painter, slice: Slice, effect: Effect) {
        let clip = Rect::from_min_max(
            pos2(slice.start as f32, 0.),
            pos2(slice.end as f32, WIDTH as f32),
        );
        let dx = slice.dx as f32;
        let scale = if effect == Effect::Cover {
            1. - 0.1 * slice.cover
        } else {
            1.
        };
        // Most slides only need a horizontal offset. Avoid cloning and
        // scaling glyph meshes when the painter already accepts that offset.
        // The summary paints at its own place only.
        let fixed = slice.page < 0;
        let transform = scale != 1. || (fixed && slice.dx != 0);
        let draw = |layer: &Painter, dx| match slice.page {
            ..=-2 => {
                let Some(addon) = app.addons.home((-2 - slice.page) as u8) else {
                    return;
                };
                let body = Rect::from_min_max(pos2(0., air_addon::HOME_TOP), pos2(720., 720.));
                match &addon.error {
                    Some(error) => {
                        let at = body.center() + vec2(dx, 0.);
                        let font = FontId::proportional(air_ui::text::LABEL);
                        layer.text(at, Align2::CENTER_CENTER, error, font, Color32::WHITE);
                    }
                    None => self.addon_drawing(addon, layer, body),
                }
            }
            -1 => self.home_summary(app, layer),
            0 => {
                let centers = self.sensors(app, layer, dx);
                self.preparing_icons(app, layer, &centers, 0.);
            }
            _ if app.navigation.motion.sliding_light() => self.quick_light(app, layer, dx, true),
            _ => self.quick_buttons(app, layer, dx),
        };
        if transform {
            let margin = WIDTH as f32 * (1. - scale) / 2.;
            let transform = TSTransform::new(vec2(dx + margin, margin), scale);
            let id = p.layer_id();
            let start = p.ctx().graphics_mut(|g| g.entry(id).next_idx());
            draw(&p.with_clip_rect(transform.inverse() * clip), 0.);
            p.ctx().graphics_mut(|g| {
                let list = g.entry(id);
                list.transform_range(start, list.next_idx(), transform);
            });
        } else {
            draw(&p.with_clip_rect(clip), dx);
        }
        if slice.cover > 0. {
            p.rect_filled(
                clip,
                0.,
                Color32::from_black_alpha((128. * slice.cover).round() as u8),
            );
        }
    }

    // The software path records these spinner positions in its bitmap
    // cache. A direct frame has no cache, so query the live readings.
    pub(super) fn gpu_preparing(&self, app: &App) -> bool {
        (0..KEYS.len()).any(|i| {
            !app.screen.prefs.hidden_cards[i]
                && i != app.navigation.selected
                && self.preparing_spinner(app, i)
        })
    }
}

#[cfg(test)]
mod tests;

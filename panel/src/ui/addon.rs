//! The menu of an add-on and what it lists to draw.
use super::*;
use crate::app::addon::{Addon, Row};
use air_addon::wire;
use air_ui::widget::{OptionRow, PlainRow, Trailing};
use egui::{ColorImage, StrokeKind, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// Where a shader of the add-on ended up.
pub(super) enum Computed {
    /// In a texture of the display driver.
    Display,
    Memory(TextureHandle),
    Failed,
}

/// What an add-on may compute for one frame: this many shaders and four times
/// the points of the display.
const FRAME_SHADERS: usize = 8;
const FRAME_POINTS: u32 = 4 * 720 * 720;

/// The size a shader is computed at.
fn computed_size([width, height]: [f32; 2], side: u32) -> [u32; 2] {
    let scale = (side as f32 / width.max(height).max(1.)).min(1.);
    [width, height].map(|v| ((v * scale).round() as u32).clamp(1, 720))
}

/// The shaders to compute, each once: a key has one texture, so the last
/// drawing of it counts. Those over the limits of a frame are left out.
fn frame_shaders(addon: &Addon) -> Vec<gpu::ShaderJob<'_>> {
    let mut last = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for draw in addon.draws.iter().rev() {
        let wire::Draw::Shader {
            key,
            rect: [_, _, width, height],
            side,
            values,
            ..
        } = *draw
        else {
            continue;
        };
        let Some(source) = addon.shaders.get(&key) else {
            continue;
        };
        if seen.insert(key) {
            last.push(gpu::ShaderJob {
                key,
                source,
                size: computed_size([width, height], side),
                values,
            });
        }
    }
    let mut points = 0;
    let first = last.into_iter().rev().take(FRAME_SHADERS);
    first
        .take_while(|job| {
            points += job.size[0] * job.size[1];
            points <= FRAME_POINTS
        })
        .collect()
}

/// The largest text of an add-on. Larger ones would fill the font atlas.
const MAX_SIZE: f32 = 320.;

// An add-on places its drawings below the title without knowing the panel.
const _: () = assert!(air_addon::TOP == nav::MENU_TOP);

impl Egui {
    /// Upload the pictures that arrived since the last frame.
    pub(super) fn addon_images(&mut self, app: &mut App) {
        let gone = std::mem::take(&mut app.addons.dropped);
        for key in gone {
            self.addon_images.remove(&key);
            self.addon_effects.remove(&key);
        }
        for addon in app.addons.iter_mut() {
            for key in addon.dropped.drain(..) {
                self.addon_images.remove(&key);
                self.addon_effects.remove(&key);
            }
            for (key, pixels) in addon.images.drain(..) {
                let size = [pixels.width, pixels.height].map(|side| side as usize);
                let image = ColorImage::from_rgba_unmultiplied(size, &pixels.rgba);
                let handle = self
                    .ctx
                    .load_texture("add-on", image, TextureOptions::LINEAR);
                self.addon_images.insert(key, handle);
            }
        }
    }

    /// Compute the shaders of the frame that is about to be drawn.
    pub(super) fn addon_shaders(&mut self, app: &App) {
        // What is in sight. A swipe shows two pages of the home screen.
        let shown: Vec<&Addon> = match app.screen.mode {
            screen::Mode::Off => return,
            screen::Mode::Saver => app.addon_saver().into_iter().collect(),
            _ if app.navigation.page.is_home() => {
                let places = 0..app.addons.home_count() as u8;
                places.filter_map(|i| app.addons.home(i)).collect()
            }
            _ if matches!(app.navigation.page, Page::Addon(_)) => vec![app.addons.open()],
            _ => return,
        };
        // Textures are as large as the display, so only those in sight stay.
        let jobs: Vec<_> = shown.iter().flat_map(|a| frame_shaders(a)).collect();
        let keys: Vec<u64> = jobs.iter().map(|job| job.key).collect();
        self.addon_effects
            .retain(|key, computed| matches!(computed, Computed::Failed) || keys.contains(key));
        if let Some(gpu) = &mut self.gpu {
            gpu.keep_effects(&keys);
        }
        for effect in jobs {
            let key = effect.key;
            // A shader that failed once is not tried again.
            if matches!(self.addon_effects.get(&key), Some(Computed::Failed)) {
                continue;
            }
            let computed = match (&mut self.gpu, &mut self.shaders) {
                (Some(gpu), _) => gpu.effect(&effect).map(|()| Computed::Display),
                (None, Some(shaders)) => shaders.render(&effect).map(|image| {
                    let options = TextureOptions::LINEAR;
                    Computed::Memory(self.ctx.load_texture("shader", image, options))
                }),
                (None, None) => Err("this display runs no shaders".into()),
            };
            let computed = computed.unwrap_or_else(|e| {
                air_journal::report!("add-on shader: {e}");
                Computed::Failed
            });
            self.addon_effects.insert(key, computed);
        }
    }

    /// The cached menu has a tile for the add-ons.
    pub(super) fn addon_tile(&mut self, app: &App) {
        let listed = app.addons.listed().next().is_some();
        let tile = listed.then(|| app.screen.prefs.locale.text(Key::AddOns).to_owned());
        if self.addon_tile != tile {
            self.addon_tile = tile;
            self.invalidate_menu();
        }
    }

    pub(super) fn addon_page(&self, app: &App, p: &Painter) -> bool {
        if matches!(
            app.navigation.page,
            Page::AddonInput(_) | Page::AddonHomeInput
        ) {
            self.addon_keyboard(app, p);
            return true;
        }
        let screen = match app.navigation.page {
            Page::Addons => {
                self.addon_list(app, p);
                return true;
            }
            Page::AddonMenu => None,
            Page::Addon(screen) => Some(screen),
            _ => return false,
        };
        let body = Rect::from_min_max(pos2(0., nav::MENU_TOP), pos2(720., 720.));
        let addon = app.addons.open();
        if let Some(error) = &addon.error {
            p.text(
                body.center(),
                Align2::CENTER_CENTER,
                error,
                FontId::proportional(air_ui::text::LABEL),
                Color32::WHITE,
            );
        } else if screen.is_some() {
            self.addon_drawing(addon, p, body);
        } else {
            self.addon_rows(app, p);
        }
        self.page_header(app, p, addon.title(screen));
        true
    }

    fn addon_list(&self, app: &App, p: &Painter) {
        let scroll = app.visual_scroll();
        let within = p.with_clip_rect(Rect::from(crate::settings::LIST));
        for (index, (_, manifest)) in app.addons.listed().enumerate() {
            let rect = Rect::from(crate::settings::row(index)).translate(egui::vec2(0., -scroll));
            OptionRow {
                name: &manifest.name,
                detail: "",
                trailing: Trailing::Enter(self.marks().enter),
            }
            .paint(&within, rect);
        }
        self.page_header(app, p, app.screen.prefs.locale.text(Key::AddOns));
    }

    fn addon_keyboard(&self, app: &App, p: &Painter) {
        let addon = app.addons.open();
        let Some((_, title, keys)) = &addon.field else {
            return;
        };
        let locale = app.screen.prefs.locale;
        self.input_keyboard(
            app,
            p,
            &addon.keyboard,
            *keys == wire::Keys::Secret,
            title,
            locale.text(Key::Done),
            true,
        );
        self.page_header(app, p, title);
    }

    fn addon_rows(&self, app: &App, p: &Painter) {
        let scroll = app.visual_scroll();
        // The rows that scroll up stay below the title.
        let p = &p.with_clip_rect(Rect::from(crate::settings::LIST));
        let addon = app.addons.open();
        for (index, row) in addon.rows().enumerate() {
            let rect = Rect::from(crate::settings::row(index)).translate(egui::vec2(0., -scroll));
            match row {
                Row::Screen(_, name) => OptionRow {
                    name,
                    detail: "",
                    trailing: Trailing::Enter(self.marks().enter),
                }
                .paint(p, rect),
                Row::Setting(setting) => match &setting.kind {
                    wire::Kind::Toggle(_) => {
                        let on = addon.value(setting) != 0;
                        air_ui::widget::SwitchRow {
                            name: &setting.title,
                            switch: self.switch(app, rect.center().y, on),
                            available: true,
                        }
                        .paint(p, rect);
                    }
                    wire::Kind::Choice { options, .. } => PlainRow {
                        name: &setting.title,
                        detail: &options[addon.value(setting) as usize],
                    }
                    .paint(p, rect),
                },
            }
        }
    }

    /// What the add-on listed, inside `bounds`.
    pub(super) fn addon_drawing(&self, addon: &Addon, p: &Painter, bounds: Rect) {
        let mut within = p.with_clip_rect(bounds);
        for draw in &addon.draws {
            match draw {
                wire::Draw::Clip {
                    rect: [x, y, width, height],
                } => {
                    let rect = Rect::from_min_size(pos2(*x, *y), egui::vec2(*width, *height));
                    within = p.with_clip_rect(rect.intersect(bounds));
                }
                wire::Draw::Shader {
                    key,
                    rect: [x, y, width, height],
                    ..
                } => {
                    let rect = Rect::from_min_size(pos2(*x, *y), egui::vec2(*width, *height));
                    let texture = match self.addon_effects.get(key) {
                        Some(Computed::Display) => Some(egui::TextureId::User(*key)),
                        Some(Computed::Memory(handle)) => Some(handle.id()),
                        _ => None,
                    };
                    match texture {
                        Some(id) => {
                            let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                            within.image(id, rect, whole, Color32::WHITE);
                        }
                        None => {
                            let message = match self.addon_effects.get(key) {
                                Some(_) => "The shader does not run, see Logs",
                                None => "Too many shaders in one frame",
                            };
                            within.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                message,
                                FontId::proportional(24.),
                                color::MUTED,
                            );
                        }
                    }
                }
                draw => paint(&within, &self.addon_images, draw),
            }
        }
    }
}

fn color(color: wire::Color) -> Color32 {
    let [r, g, b, a] = color.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn point([x, y]: [f32; 2]) -> egui::Pos2 {
    pos2(x, y)
}

fn paint(p: &Painter, images: &HashMap<u64, TextureHandle>, draw: &wire::Draw) {
    match draw {
        // The caller moves the painter and draws the shaders.
        wire::Draw::Clip { .. }
        | wire::Draw::Shader { .. }
        | wire::Draw::Page { .. }
        | wire::Draw::Drop { .. }
        | wire::Draw::Ask { .. } => {}
        wire::Draw::Polygon {
            points,
            color: tint,
        } => {
            let points = points.iter().copied().map(point).collect();
            let shape = egui::Shape::convex_polygon(points, color(*tint), egui::Stroke::NONE);
            p.add(shape);
        }
        wire::Draw::Image {
            key,
            rect: [x, y, width, height],
            tint,
            ..
        } => {
            if let Some(texture) = images.get(key) {
                let rect = Rect::from_min_size(pos2(*x, *y), egui::vec2(*width, *height));
                let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                p.image(texture.id(), rect, whole, color(*tint));
            }
        }
        wire::Draw::Text {
            at,
            size,
            color: tint,
            align,
            font,
            width,
            text,
        } => {
            let size = size.clamp(4., MAX_SIZE);
            let font = match font {
                wire::Font::Body => FontId::proportional(size),
                wire::Font::Digits => FontId::new(size, din()),
            };
            let align = match align {
                wire::Align::Left => Align2::LEFT_CENTER,
                wire::Align::Center => Align2::CENTER_CENTER,
                wire::Align::Right => Align2::RIGHT_CENTER,
            };
            let width = if *width > 0. { *width } else { f32::INFINITY };
            let text = text.clone();
            let mut job = egui::text::LayoutJob::simple(text, font, color(*tint), width);
            // Each line of a paragraph, not only the whole of it.
            job.halign = align.x();
            let galley = p.layout_job(job);
            let place = align.anchor_size(point(*at), galley.size());
            p.galley(place.min - galley.rect.min.to_vec2(), galley, color(*tint));
        }
        wire::Draw::Rect {
            rect: [x, y, width, height],
            radius,
            stroke,
            color: tint,
        } => {
            let rect = Rect::from_min_size(pos2(*x, *y), egui::vec2(*width, *height));
            let radius = radius.max(0.);
            if *stroke > 0. {
                let stroke = egui::Stroke::new(*stroke, color(*tint));
                p.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
            } else {
                p.rect_filled(rect, radius, color(*tint));
            }
        }
        wire::Draw::Circle {
            center,
            radius,
            stroke,
            color: tint,
        } => {
            if *stroke > 0. {
                let stroke = egui::Stroke::new(*stroke, color(*tint));
                p.circle_stroke(point(*center), *radius, stroke);
            } else {
                p.circle_filled(point(*center), *radius, color(*tint));
            }
        }
        wire::Draw::Line {
            points,
            stroke,
            color: tint,
        } => {
            let points = points.iter().copied().map(point).collect();
            p.line(points, egui::Stroke::new(*stroke, color(*tint)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(title: Option<&str>, gray: u8) -> wire::Frame {
        let mut draws = vec![wire::Draw::Rect {
            rect: [0., 120., 720., 600.],
            radius: 0.,
            stroke: 0.,
            color: wire::Color::rgb(gray, gray, gray),
        }];
        if let Some(title) = title {
            draws.push(wire::Draw::Page {
                title: title.into(),
            });
        }
        wire::Frame {
            draws,
            repaint_ms: 100,
        }
    }

    #[test]
    fn inner_pages_slide_below_the_stationary_status_line() {
        use std::time::Duration;
        for effect in crate::screen::EFFECTS {
            let mut ui = crate::Preview::new().unwrap();
            let mut pixels = vec![[0; 4]; SIDE * SIDE];
            let top = SIDE * air_addon::HOME_TOP as usize;
            ui.app.screen.prefs.effect = effect;
            ui.app.screen.unix = 1_797_349_260;
            ui.app.addons.entry("pets").manifest = Some(wire::Manifest {
                home: true,
                ..Default::default()
            });
            ui.app.navigation.page = Page::AddonHome(0);
            let mut now = Duration::from_secs(1);
            ui.app.tick_ui(now);
            ui.app.addon_frame("pets", wire::View::Home, page(None, 60));
            assert!(ui.app.navigation.motion.transition().is_none());
            ui.render(&mut pixels).unwrap();
            for (name, gray, returns) in [
                (Some("Day"), 130, false),
                (Some("Games"), 230, false),
                (Some("Day"), 130, true),
                (None, 60, true),
            ] {
                let previous = pixels.clone();
                ui.app
                    .addon_frame("pets", wire::View::Home, page(name, gray));
                ui.render(&mut pixels).unwrap();
                assert!(pixels == previous);
                let (_, start, back) = ui.app.navigation.motion.transition().unwrap();
                assert_eq!(back, returns);
                ui.app.tick_ui(start + Duration::from_millis(55));
                ui.app
                    .addon_frame("pets", wire::View::Home, page(name, gray));
                assert_eq!(ui.app.navigation.motion.transition().unwrap().1, start);
                ui.render(&mut pixels).unwrap();
                assert!(pixels[..top] == previous[..top]);
                let mid = pixels.clone();
                now += Duration::from_secs(1);
                ui.app.tick_ui(now);
                ui.render(&mut pixels).unwrap();
                assert!(previous != mid && pixels != mid && pixels != previous);
            }
        }
    }

    #[test]
    fn settings_back_and_background_replies_do_not_conflict() {
        use std::time::Duration;
        let mut app = App::co2();
        app.addons.choose("one");
        app.navigation.page = Page::Addon(0);
        let view = wire::View::Screen(0);
        app.tick_ui(Duration::from_secs(1));
        for id in ["one", "two"] {
            app.addon_frame(id, view, page(None, 1));
        }
        app.addon_frame("two", view, page(Some("Hidden"), 2));
        assert!(app.navigation.motion.transition().is_none());
        let shown = app.addons.open().draws.clone();
        app.addons.open_mut().tapped = true;
        app.addon_frame(
            "one",
            view,
            wire::Frame {
                draws: vec![],
                repaint_ms: 0,
            },
        );
        assert_eq!(app.addons.open().draws, shown);
        app.addon_frame("one", view, page(Some("Network"), 2));
        assert_eq!(app.navigation.motion.fixed_top, 0);
        assert!(app.navigation.motion.transition().is_some_and(|t| !t.2));
        app.tick_ui(Duration::from_millis(1080));
        app.addon_frame("one", view, page(None, 1));
        assert!(app.navigation.motion.transition().is_some_and(|t| t.2));
    }

    #[test]
    fn a_frame_computes_each_shader_once_and_only_so_many() {
        let mut addon = Addon::default();
        for key in 0..64 {
            addon.shaders.insert(key, "void main(){}".into());
        }
        let shader = |key, side| wire::Draw::Shader {
            key,
            rect: [0., 0., 720., 720.],
            side,
            values: [0.; 4],
            source: None,
        };
        let mut jobs = |draws: Vec<wire::Draw>| {
            addon.draws = draws;
            let jobs = frame_shaders(&addon);
            jobs.iter().map(|j| (j.key, j.size)).collect::<Vec<_>>()
        };
        assert_eq!(jobs(vec![shader(1, 720); 2048]).len(), 1);
        assert_eq!(jobs((0..64).map(|key| shader(key, 100)).collect()).len(), 8);
        assert_eq!(jobs((0..64).map(|key| shader(key, 720)).collect()).len(), 4);
        // The last drawing of a key sets the size of its texture.
        let sizes = jobs(vec![shader(1, 720), shader(2, 720), shader(1, 90)]);
        assert_eq!(sizes, [(2, [720, 720]), (1, [90, 90])]);
    }
}

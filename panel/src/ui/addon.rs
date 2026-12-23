//! The menu of an add-on and what it lists to draw.
use super::*;
use crate::app::addon::Row;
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

/// The largest text of an add-on. Larger ones would fill the font atlas.
const MAX_SIZE: f32 = 320.;

// An add-on places its drawings below the title without knowing the panel.
const _: () = assert!(air_addon::TOP == nav::MENU_TOP);

impl Egui {
    /// Upload the pictures that arrived since the last frame.
    pub(super) fn addon_images(&mut self, app: &mut App) {
        let addon = &mut app.addon;
        if std::mem::take(&mut addon.restarted) {
            self.addon_images.clear();
            self.addon_effects.clear();
        }
        for key in addon.dropped.drain(..) {
            self.addon_images.remove(&key);
        }
        for (key, pixels) in addon.images.drain(..) {
            // The library stays within the budget, this is for one that
            // does not. A single frame may need more than the budget.
            let held: usize = self.addon_images.values().map(|h| h.byte_size()).sum();
            if held + pixels.rgba.len() > 2 * wire::IMAGE_BUDGET {
                air_journal::report!("add-on: too many pictures");
                break;
            }
            let size = [pixels.width, pixels.height].map(|side| side as usize);
            let image = ColorImage::from_rgba_unmultiplied(size, &pixels.rgba);
            let handle = self
                .ctx
                .load_texture("add-on", image, TextureOptions::LINEAR);
            self.addon_images.insert(key, handle);
        }
    }

    /// Compute the shaders of the frame that is about to be drawn.
    pub(super) fn addon_shaders(&mut self, app: &App) {
        let shown = match app.screen.mode {
            screen::Mode::Off => false,
            screen::Mode::Saver => app.addon_saver_active(),
            _ => matches!(app.navigation.page, Page::Addon(_)) || app.navigation.page.is_home(),
        };
        if !shown {
            return;
        }
        // Textures are as large as the display, so only those in sight stay.
        let keys: Vec<u64> = app
            .addon
            .draws
            .iter()
            .filter_map(|draw| match draw {
                wire::Draw::Shader { key, .. } => Some(*key),
                _ => None,
            })
            .collect();
        self.addon_effects
            .retain(|key, computed| matches!(computed, Computed::Failed) || keys.contains(key));
        if let Some(gpu) = &mut self.gpu {
            gpu.keep_effects(&keys);
        }
        for draw in &app.addon.draws {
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
            let Some(source) = app.addon.shaders.get(&key) else {
                continue;
            };
            let scale = (side as f32 / width.max(height).max(1.)).min(1.);
            let size = [width, height].map(|v| ((v * scale).round() as u32).clamp(1, 720));
            let effect = gpu::ShaderJob {
                key,
                source,
                size,
                values,
            };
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

    /// The cached menu has a tile for the add-on.
    pub(super) fn addon_tile(&mut self, app: &App) {
        let tile = app.addon.manifest.as_ref().map(|m| m.name.clone());
        if self.addon_tile != tile {
            self.addon_tile = tile;
            self.invalidate_menu();
        }
    }

    pub(super) fn addon_page(&self, app: &App, p: &Painter) -> bool {
        if let Page::AddonInput(_) = app.navigation.page {
            self.addon_keyboard(app, p);
            return true;
        }
        let screen = match app.navigation.page {
            Page::AddonMenu => None,
            Page::Addon(screen) => Some(screen),
            _ => return false,
        };
        let body = Rect::from_min_max(pos2(0., nav::MENU_TOP), pos2(720., 720.));
        if let Some(error) = &app.addon.error {
            p.text(
                body.center(),
                Align2::CENTER_CENTER,
                error,
                FontId::proportional(air_ui::text::LABEL),
                Color32::WHITE,
            );
        } else if screen.is_some() {
            self.addon_drawing(app, p, body);
        } else {
            self.addon_rows(app, p);
        }
        self.page_header(p, app.addon.title(screen));
        true
    }

    fn addon_keyboard(&self, app: &App, p: &Painter) {
        let Some((_, title, keys)) = &app.addon.field else {
            return;
        };
        let locale = app.screen.prefs.locale;
        self.input_keyboard(
            app,
            p,
            &app.addon.keyboard,
            *keys == wire::Keys::Secret,
            title,
            locale.text(Key::Done),
            true,
        );
        self.page_header(p, title);
    }

    fn addon_rows(&self, app: &App, p: &Painter) {
        let scroll = app.visual_scroll();
        // The rows that scroll up stay below the title.
        let p = &p.with_clip_rect(Rect::from(crate::settings::LIST));
        for (index, row) in app.addon.rows().enumerate() {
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
                        let on = app.addon.value(setting) != 0;
                        air_ui::widget::SwitchRow {
                            name: &setting.title,
                            switch: self.switch(app, rect.center().y, on),
                            available: true,
                        }
                        .paint(p, rect);
                    }
                    wire::Kind::Choice { options, .. } => PlainRow {
                        name: &setting.title,
                        detail: &options[app.addon.value(setting) as usize],
                    }
                    .paint(p, rect),
                },
            }
        }
    }

    /// What the add-on listed, inside `bounds`.
    pub(super) fn addon_drawing(&self, app: &App, p: &Painter, bounds: Rect) {
        let mut within = p.with_clip_rect(bounds);
        for draw in &app.addon.draws {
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
                            within.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "The shader does not run, see Logs",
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

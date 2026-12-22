//! The menu of an add-on and the triangles it draws.
use super::*;
use crate::app::addon::Row;
use air_addon::wire;
use air_ui::widget::{OptionRow, PlainRow, Trailing};
use egui::{epaint, ColorImage, TextureOptions};

/// A font atlas and a few images.
const MAX_TEXTURES: usize = 32;

impl Egui {
    /// Upload what arrived since the last frame.
    pub(super) fn addon_textures(&mut self, app: &mut App) {
        // The cached menu has a tile for the add-on.
        let tile = app.addon.manifest.as_ref().map(|m| m.name.clone());
        if self.addon_tile != tile {
            self.addon_tile = tile;
            self.invalidate_menu();
        }
        let addon = &mut app.addon;
        if std::mem::take(&mut addon.restarted) {
            self.addon_textures.clear();
        }
        for texture in addon.textures.drain(..) {
            let [w, h] = texture.size.map(|v| v as usize);
            let image = ColorImage::from_rgba_premultiplied([w, h], &texture.rgba);
            match texture.at {
                None if self.addon_textures.len() < MAX_TEXTURES
                    || self.addon_textures.contains_key(&texture.id) =>
                {
                    let handle = self
                        .ctx
                        .load_texture("add-on", image, TextureOptions::LINEAR);
                    self.addon_textures.insert(texture.id, handle);
                }
                Some(at) => {
                    let at = at.map(|v| v as usize);
                    if let Some(handle) = self.addon_textures.get_mut(&texture.id) {
                        let [width, height] = handle.size();
                        if at[0] <= width.saturating_sub(w) && at[1] <= height.saturating_sub(h) {
                            handle.set_partial(at, image, TextureOptions::LINEAR);
                        }
                    }
                }
                None => {}
            }
        }
        for id in addon.freed.drain(..) {
            self.addon_textures.remove(&id);
        }
    }

    pub(super) fn addon_page(&self, app: &App, p: &Painter) -> bool {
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
            self.addon_meshes(app, p, body);
        } else {
            self.addon_rows(app, p);
        }
        self.page_header(p, app.addon.title(screen));
        true
    }

    fn addon_rows(&self, app: &App, p: &Painter) {
        for (index, row) in app.addon.rows().enumerate() {
            let rect = Rect::from(crate::settings::row(index));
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
                        self.switch_row(app, p, index, &setting.title, on, true);
                    }
                    wire::Kind::Choice { options, .. } => PlainRow {
                        name: &setting.title,
                        detail: &options[app.addon.value(setting) as usize],
                    }
                    .paint(p, rect),
                },
                Row::Saver => {
                    let on = app.addon.use_saver;
                    self.switch_row(app, p, index, "Use its screensaver", on, true);
                }
            }
        }
    }

    /// What the add-on drew, inside `bounds`.
    pub(super) fn addon_meshes(&self, app: &App, p: &Painter, bounds: Rect) {
        for mesh in &app.addon.meshes {
            let Some(texture) = self.addon_textures.get(&mesh.texture) else {
                continue;
            };
            let [left, top, right, bottom] = mesh.clip;
            let clip = Rect::from_min_max(pos2(left, top), pos2(right, bottom)).intersect(bounds);
            if clip.is_positive() {
                p.with_clip_rect(clip).add(shape(mesh, texture.id()));
            }
        }
    }
}

fn shape(mesh: &wire::Mesh, texture: egui::TextureId) -> egui::Shape {
    let mut out = egui::Mesh::with_texture(texture);
    out.indices.clone_from(&mesh.indices);
    out.vertices = mesh
        .vertices
        .iter()
        .map(|v| {
            let [r, g, b, a] = v.color;
            epaint::Vertex {
                pos: pos2(v.pos[0], v.pos[1]),
                uv: pos2(v.uv[0], v.uv[1]),
                color: Color32::from_rgba_premultiplied(r, g, b, a),
            }
        })
        .collect();
    egui::Shape::mesh(out)
}

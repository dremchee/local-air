//! Reuse the fixed header and a bounded set of city rows while dragging.
use super::*;

const BG: Pixel = crate::ui::PANEL_BACKGROUND;
const PITCH: usize = settings::PITCH as usize;
const TOP: usize = settings::TOP as usize + PITCH;
const CLIP: usize = TOP - nav::MENU_TOP as usize;
// At a fractional row offset both the first and last row can be partial.
const SLOTS: usize = (SIDE - CLIP).div_ceil(PITCH) + 1;

pub(super) struct Cache {
    page: Page,
    locale: locale::Locale,
    shortcut: bool,
    header: Vec<Pixel>,
    rows: [Row; SLOTS],
}

#[derive(Default)]
struct Row {
    name: String,
    checked: bool,
    pixels: Vec<Pixel>,
}

impl Egui {
    pub(super) fn raster_strip(&mut self, pixels: &mut [Pixel], paint: impl Fn(&Self, &Painter)) {
        let height = pixels.len() / SIDE;
        let out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(SIDE as f32, height as f32),
                )),
                ..Default::default()
            },
            |ui| paint(self, ui.painter()),
        );
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(pixels, SIDE, height),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
        self.keep_textures(out.textures_delta);
    }

    pub(super) fn draw_scroll(&mut self, app: &App, frame: &mut [Pixel]) {
        let page = app.navigation.page;
        let locale = app.screen.prefs.locale;
        let shortcut = app.settings_shortcut().is_some();
        let menu = page == Page::Menu;
        let top = if menu { nav::MENU_TOP as usize } else { TOP };
        let mut cache = self
            .scroll_cache
            .take()
            .filter(|c| c.page == page && c.locale == locale && c.shortcut == shortcut)
            .unwrap_or_else(|| {
                let mut header = vec![[0; 4]; SIDE * top];
                self.raster_strip(&mut header, |ui, p| {
                    if menu {
                        ui.menu_header(app, p)
                    } else {
                        ui.location_header(app, p, crate::location::View::List, false, false)
                    }
                });
                Cache {
                    page,
                    locale,
                    shortcut,
                    header,
                    rows: Default::default(),
                }
            });
        let offset = if menu {
            app.visual_scroll().max(0.) as usize
        } else {
            let offset = app.editors.location.visual_scroll();
            self.draw_city_rows(app, frame, &mut cache.rows, offset);
            offset.max(0.) as usize
        };
        widgets::fade_rows(frame, top, offset);
        // The software renderer stores premultiplied BGRA, including at the
        // antialiased edges of the search button and the title glyphs.
        for (dst, src) in frame.iter_mut().zip(&cache.header) {
            match src[3] {
                0 => (),
                255 => *dst = *src,
                alpha => {
                    for k in 0..3 {
                        dst[k] = src[k].saturating_add(
                            ((u32::from(dst[k]) * u32::from(255 - alpha) + 127) / 255) as u8,
                        );
                    }
                }
            }
        }
        self.scroll_cache = Some(cache);
    }

    fn draw_city_rows(
        &mut self,
        app: &App,
        frame: &mut [Pixel],
        rows: &mut [Row; SLOTS],
        offset: f32,
    ) {
        let top = TOP + (-offset).max(0.) as usize;
        let offset = offset.max(0.) as usize;
        let first = offset.saturating_sub(top - CLIP) / PITCH;
        let end = (offset + SIDE - top).div_ceil(PITCH);
        let mut filled = top.saturating_sub(offset).max(CLIP);
        frame[..filled * SIDE].fill(BG);
        for row in first..end {
            let Some((name, checked)) = app.city_row(row) else {
                break;
            };
            let slot = &mut rows[row % SLOTS];
            if slot.pixels.is_empty() || slot.name != name || slot.checked != checked {
                name.clone_into(&mut slot.name);
                slot.checked = checked;
                slot.pixels.clear();
                slot.pixels.resize(SIDE * PITCH, BG);
                let line = crate::location::city_line(&slot.name, checked);
                self.raster_strip(&mut slot.pixels, |ui, p| {
                    line.paint(p, settings::at(0.), ui.marks(), |_, _| 0.)
                });
            }
            let tile = &slot.pixels;
            let skip = (offset + CLIP).saturating_sub(top + row * PITCH);
            let count = (PITCH - skip).min(SIDE - filled);
            frame[filled * SIDE..(filled + count) * SIDE]
                .copy_from_slice(&tile[skip * SIDE..(skip + count) * SIDE]);
            filled += count;
        }
        frame[filled * SIDE..].fill(BG);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        location::{Selection, View},
        touch::Pointer,
    };

    #[test]
    fn city_rows_survive_slot_reuse_and_selection_changes() {
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Location(View::Main);
        ui.app.screen.prefs.location = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
        let pos = settings::row(0).center();
        ui.app.input(Pointer::Down(pos.into()));
        ui.app.input(Pointer::Up(pos.into()));
        assert_eq!(ui.app.navigation.page, Page::Location(View::List));
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut frame).unwrap();
        let initial = frame.clone();
        let original = ui.app.screen.prefs.location;
        for offset in [1, 119, 120, 121, 555, 899, 1600, 340, 0] {
            ui.app.editors.location.scroll = offset as f32;
            frame.fill([0; 4]);
            ui.render(&mut frame).unwrap();
            let warm = frame.clone();
            ui.egui.scroll_cache = None;
            ui.render(&mut frame).unwrap();
            assert!(warm == frame, "scroll={offset}");
            if offset == 0 {
                assert!(frame == initial);
            }
        }
        ui.app.screen.prefs.location = Selection::named("Europe/Moscow", 123, "Тула").unwrap();
        ui.render(&mut frame).unwrap();
        assert!(frame != initial);
        ui.app.screen.prefs.location = original;
        ui.render(&mut frame).unwrap();
        assert!(frame == initial);
    }
}

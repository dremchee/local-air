//! The side of the add-on: one frame of egui for every input of the panel.
use crate::{wire, Addon};
use egui::{
    pos2, vec2, Context, Event, FontData, FontDefinitions, FontFamily, ImageData, PointerButton,
    RawInput, Rect, TextureId,
};
use std::io;

/// The fonts of the panel, built into the add-on. Chinese is not covered.
const BODY: &[u8] = include_bytes!("../../../panel/assets/fonts/Roboto-Regular.ttf");
const DIGITS: &[u8] = include_bytes!("../../../panel/assets/fonts/D-DINCondensed.ttf");

/// Draws `addon` until the panel closes the pipe.
pub fn run(addon: impl Addon) -> io::Result<()> {
    let manifest = addon.manifest();
    let mut screen = Screen::new(addon);
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    wire::hello(&mut output, &manifest)?;
    loop {
        let next = match wire::Input::read(&mut input) {
            Ok(next) => next,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        screen.frame(next).write(&mut output)?;
    }
}

struct Screen<A> {
    addon: A,
    ctx: Context,
}

impl<A: Addon> Screen<A> {
    fn new(addon: A) -> Self {
        let ctx = Context::default();
        let mut fonts = FontDefinitions::empty();
        for (name, family, data) in [
            ("body", FontFamily::Proportional, BODY),
            ("din", air_ui::text::digits(), DIGITS),
        ] {
            fonts
                .font_data
                .insert(name.into(), FontData::from_static(data).into());
            fonts.families.insert(family, vec![name.into()]);
        }
        fonts
            .families
            .insert(FontFamily::Monospace, vec!["body".into()]);
        ctx.set_fonts(fonts);
        Self { addon, ctx }
    }

    fn frame(&mut self, input: wire::Input) -> wire::Frame {
        let mut events = Vec::new();
        for touch in input.touches {
            let button = |x, y, pressed| Event::PointerButton {
                pos: pos2(x, y),
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            match touch {
                wire::Touch::Down(x, y) => {
                    events.push(Event::PointerMoved(pos2(x, y)));
                    events.push(button(x, y, true));
                }
                wire::Touch::Move(x, y) => events.push(Event::PointerMoved(pos2(x, y))),
                wire::Touch::Up(x, y) => {
                    events.push(button(x, y, false));
                    events.push(Event::PointerGone);
                }
                wire::Touch::Cancel => events.push(Event::PointerGone),
            }
        }
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 720.))),
            time: Some(input.now_ms as f64 / 1000.),
            events,
            ..Default::default()
        };
        let out = self.ctx.run_ui(raw, |ui| match input.view {
            wire::View::Hidden => {}
            wire::View::Screen(i) => self.addon.screen(i as usize, ui, &input.data),
            wire::View::Saver => self.addon.saver(ui, &input.data),
            wire::View::Home => self.addon.home(ui, &input.data),
        });
        let repaint_ms = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(wire::NEVER, |v| {
                u32::try_from(v.repaint_delay.as_millis()).unwrap_or(wire::NEVER)
            });
        let textures = out
            .textures_delta
            .set
            .into_iter()
            .filter_map(|(id, delta)| {
                let ImageData::Color(image) = delta.image;
                Some(wire::Texture {
                    id: managed(id)?,
                    at: delta.pos.map(|[x, y]| [x as u32, y as u32]),
                    size: [image.width() as u32, image.height() as u32],
                    rgba: image.pixels.iter().flat_map(|c| c.to_array()).collect(),
                })
            })
            .collect();
        let meshes = self
            .ctx
            .tessellate(out.shapes, out.pixels_per_point)
            .into_iter()
            .filter_map(|job| {
                let egui::epaint::Primitive::Mesh(mesh) = job.primitive else {
                    return None;
                };
                let clip = job
                    .clip_rect
                    .intersect(Rect::from_min_size(pos2(0., 0.), vec2(720., 720.)));
                Some(wire::Mesh {
                    clip: [clip.min.x, clip.min.y, clip.max.x, clip.max.y],
                    texture: managed(mesh.texture_id)?,
                    vertices: mesh
                        .vertices
                        .iter()
                        .map(|v| wire::Vertex {
                            pos: [v.pos.x, v.pos.y],
                            uv: [v.uv.x, v.uv.y],
                            color: v.color.to_array(),
                        })
                        .collect(),
                    indices: mesh.indices,
                })
            })
            .collect();
        wire::Frame {
            repaint_ms,
            textures,
            freed: out
                .textures_delta
                .free
                .into_iter()
                .filter_map(managed)
                .collect(),
            meshes,
        }
    }
}

fn managed(id: TextureId) -> Option<u64> {
    match id {
        TextureId::Managed(id) => Some(id),
        TextureId::User(_) => None,
    }
}

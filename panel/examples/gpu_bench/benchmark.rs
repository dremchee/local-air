//! Legacy CPU-layer replay for reproducible measurements. Never linked by
//! the production GPU feature alone.
use super::*;
use air_display::ui::BenchRenderer;
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{cell::Cell, rc::Rc};

pub struct Benchmark {
    core: Renderer,
    status: Result<()>,
    history_bg: Option<Pixel>,
    verified: bool,
    background: u32,
    capture: Option<Rc<Cell<bool>>>,
    solid: bool,
    offset: Option<usize>,
    texture_size: [usize; 2],
}

impl Benchmark {
    pub fn new(
        capture: Option<Rc<Cell<bool>>>,
        solid: bool,
        target: Option<Target>,
    ) -> Result<Self> {
        let core = Renderer::new(capture.is_some(), target)?;
        let gl = &core.ctx.gl;
        let mut background = 0;
        unsafe {
            (gl.glGenTextures)(1, &mut background);
        }
        Renderer::check_gl(gl)?;
        Ok(Self {
            core,
            status: Ok(()),
            history_bg: None,
            verified: false,
            background,
            capture,
            solid,
            offset: None,
            texture_size: [0; 2],
        })
    }

    fn paint(&mut self, buffer: &mut BufferMutRef<'_>, jobs: &[ClippedPrimitive], scale: f32) {
        let [w, h] = [buffer.width as i32, buffer.height as i32];
        let direct = self.capture.is_some();
        self.core.ctx.resize([w, h]).expect("offscreen surface");
        let gl = &self.core.ctx.gl;
        unsafe {
            (gl.glViewport)(0, 0, w, h);
            (gl.glDisable)(SCISSOR);
            (gl.glDisable)(BLEND);
            if self.solid || self.history_bg.is_some() {
                // Screen and Light have no software layers. Checked during warm-up.
                if self.solid && !self.verified {
                    assert!(buffer.data.iter().all(|p| p == &buffer.data[0]));
                    self.verified = true;
                }
                let [b, g, r, a] = self
                    .history_bg
                    .unwrap_or(buffer.data[0])
                    .map(|v| f32::from(v) / 255.);
                if direct {
                    (gl.glClearColor)(r, g, b, a);
                } else {
                    (gl.glClearColor)(b, g, r, a);
                }
                (gl.glClear)(0x4000);
            } else {
                // CPU layers have BGRA bytes. Only the native target needs R/B swapped.
                (gl.glUniform1i)(self.core.passthrough, (!direct) as i32);
                let (u, span) = if direct {
                    let x = self.offset.take().expect("expected slide");
                    (gl.glBindTexture)(TEXTURE, self.background);
                    (x as f32 / (2 * SIDE) as f32, 0.5)
                } else {
                    let size = [buffer.width, buffer.height];
                    let pos = (size == self.texture_size).then_some([0, 0]);
                    Renderer::upload(
                        gl,
                        self.background,
                        size,
                        buffer.data,
                        pos,
                        TextureOptions::NEAREST,
                    );
                    self.texture_size = size;
                    (0., 1.)
                };
                (gl.glUniform2f)(self.core.scale, 2., 2.);
                let quad = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|xy| Vertex {
                    pos: xy.into(),
                    uv: [u + xy[0] * span, xy[1]].into(),
                    color: egui::Color32::WHITE,
                });
                Renderer::draw(gl, &quad, &[0, 1, 2, 0, 2, 3]);
            }
            (gl.glUniform1i)(self.core.passthrough, direct as i32);
            (gl.glEnable)(BLEND);
            (gl.glEnable)(SCISSOR);
            (gl.glUniform2f)(
                self.core.scale,
                2. * scale / w as f32,
                2. * scale / h as f32,
            );
        }
        self.core
            .meshes(jobs, scale, w, h, direct)
            .expect("benchmark mesh");
        let gl = &self.core.ctx.gl;
        unsafe {
            if let Some(capture) = &self.capture {
                (gl.glFinish)();
                self.status = self.core.ctx.swap(capture.get().then_some(buffer.data));
            } else {
                assert_eq!(buffer.data.len(), buffer.width * buffer.height);
                (gl.glReadPixels)(0, 0, w, h, RGBA, BYTE, buffer.data.as_mut_ptr().cast());
            }
        }
    }
}

impl BenchRenderer for Benchmark {
    fn check(&mut self) -> Result<()> {
        std::mem::replace(&mut self.status, Ok(()))
    }

    fn begin_history(&mut self, background: Pixel) {
        self.history_bg = self.capture.is_some().then_some(background);
    }

    fn gpu_history(&self) -> bool {
        self.history_bg.is_some()
    }

    fn slide(&mut self, offset: usize) -> bool {
        if self.capture.is_none() {
            return false;
        }
        assert_eq!(self.texture_size, [2 * SIDE, SIDE]);
        self.offset = Some(offset);
        true
    }

    fn render(
        &mut self,
        buffer: &mut BufferMutRef<'_>,
        jobs: &[ClippedPrimitive],
        delta: &TexturesDelta,
        scale: f32,
    ) {
        self.core.update_textures(delta).expect("benchmark texture");
        // The swipe replay has one immutable pair of pages. Use the existing
        // CPU cache builder once, upload once, and crop it for each drag step.
        if self.capture.is_some() && buffer.width == SIDE * 2 {
            assert_eq!(self.texture_size, [0; 2]);
            EguiSoftwareRender::new(ColorFieldOrder::Bgra)
                .with_caching(false)
                .render(buffer, jobs, delta, scale);
            self.texture_size = [buffer.width, buffer.height];
            Renderer::upload(
                &self.core.ctx.gl,
                self.background,
                self.texture_size,
                buffer.data,
                None,
                TextureOptions::NEAREST,
            );
        } else if self.offset.is_some()
            || jobs
                .iter()
                .any(|j| !matches!(&j.primitive,Primitive::Mesh(m) if m.indices.is_empty()))
        {
            self.paint(buffer, jobs, scale);
        }
        self.core.free_textures(&delta.free);
        let gl = &self.core.ctx.gl;
        assert_eq!(unsafe { (gl.glGetError)() }, 0, "GLES error");
    }
}

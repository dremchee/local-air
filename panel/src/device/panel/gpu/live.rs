//! Draw normal frames directly to GBM. Keep one mesh list by ownership
//! transfer, so a page turn can freeze the last frame before changing its
//! textures. Only transitions need offscreen buffers.
use super::*;
use air_display::{
    screen::Effect,
    ui::gpu::{Backend, Frame, Turn},
};
use std::{cell::RefCell, rc::Rc};

const FB: u32 = 0x8d40;
const N: i32 = SIDE as i32;
const S: f32 = SIDE as f32;

struct Page {
    background: Pixel,
    scale: f32,
    jobs: Vec<ClippedPrimitive>,
    retire: Vec<TextureId>,
}

pub struct Live {
    core: Renderer,
    fbo: u32,
    current: u32,
    previous: u32,
    spare: u32,
    turn: Option<Turn>,
    last: Option<Page>,
    capture: Option<Rc<RefCell<Vec<Pixel>>>>,
}

impl Live {
    pub fn new(target: Option<Target>) -> Result<Self> {
        let core = Renderer::new(true, target)?;
        let gl = &core.ctx.gl;
        let mut fbo = 0;
        unsafe {
            (gl.glGenFramebuffers)(1, &mut fbo);
            (gl.glViewport)(0, 0, N, N);
            (gl.glUniform1i)(core.passthrough, 1);
        }
        Ok(Self {
            core,
            fbo,
            current: 0,
            previous: 0,
            spare: 0,
            turn: None,
            last: None,
            capture: None,
        })
    }

    #[allow(dead_code)]
    pub fn capture_to(mut self, pixels: Rc<RefCell<Vec<Pixel>>>) -> Self {
        self.capture = Some(pixels);
        self
    }

    fn allocate(gl: &Api) -> Result<u32> {
        let mut id = 0;
        unsafe {
            (gl.glGenTextures)(1, &mut id);
            (gl.glBindTexture)(TEXTURE, id);
            (gl.glTexParameteri)(TEXTURE, 0x2801, 0x2600);
            (gl.glTexParameteri)(TEXTURE, 0x2800, 0x2600);
            (gl.glTexParameteri)(TEXTURE, 0x2802, 0x812f);
            (gl.glTexParameteri)(TEXTURE, 0x2803, 0x812f);
            (gl.glTexImage2D)(
                TEXTURE,
                0,
                RGBA as i32,
                N,
                N,
                0,
                RGBA,
                BYTE,
                std::ptr::null(),
            );
        }
        Renderer::check_gl(gl)?;
        Ok(id)
    }

    fn bind(&self, id: u32) -> Result<()> {
        let gl = &self.core.ctx.gl;
        unsafe {
            (gl.glBindFramebuffer)(FB, self.fbo);
            (gl.glFramebufferTexture2D)(FB, 0x8ce0, TEXTURE, id, 0);
            if (gl.glCheckFramebufferStatus)(FB) != 0x8cd5 {
                return Err("incomplete page framebuffer".into());
            }
        }
        Ok(())
    }

    fn clear(&self, background: Pixel, tint: f32) {
        let gl = &self.core.ctx.gl;
        let [b, g, r, _] = background.map(|v| f32::from(v) * tint / 255.);
        unsafe {
            (gl.glDisable)(BLEND);
            (gl.glDisable)(SCISSOR);
            (gl.glClearColor)(r, g, b, 1.);
            (gl.glClear)(0x4000);
        }
    }

    fn blit(&self, id: u32, x: f32, y: f32, size: f32, tint: f32) {
        let gl = &self.core.ctx.gl;
        let quad = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|[u, v]| Vertex {
            pos: [x + u * size, y + v * size].into(),
            uv: [u, 1. - v].into(),
            color: egui::Color32::from_gray((255. * tint).round() as u8),
        });
        unsafe {
            (gl.glBindTexture)(TEXTURE, id);
        }
        Renderer::draw(gl, &quad, &[0, 1, 2, 0, 2, 3]);
    }

    fn compose(&self, turn: Turn) {
        let gl = &self.core.ctx.gl;
        unsafe {
            (gl.glDisable)(BLEND);
            (gl.glDisable)(SCISSOR);
            (gl.glUniform2f)(self.core.scale, 2. / S, 2. / S);
        }
        let offset = ((1. - turn.progress.clamp(0., 1.)) * S).round();
        if let Some(rise) = turn.rise {
            let sign = if rise { 1. } else { -1. };
            self.blit(self.previous, 0., (offset - S) * sign, S, 1.);
            self.blit(self.current, 0., offset * sign, S, 1.);
            return;
        }
        let (left, right, o) = if turn.back {
            (self.current, self.previous, offset)
        } else {
            (self.previous, self.current, S - offset)
        };
        let ratio = o / S;
        let tint = 1. - 0.5 * ratio;
        match turn.effect {
            Effect::Slide => self.blit(left, -o, 0., S, 1.),
            Effect::Parallax => self.blit(left, -(o / 3.).floor(), 0., S, tint),
            Effect::Cover => {
                self.clear(air_display::ui::PANEL_BACKGROUND, tint);
                let pad = 0.05 * o;
                self.blit(left, pad, pad, S - 2. * pad, tint);
            }
        }
        self.blit(right, S - o, 0., S, 1.);
    }

    fn draw(&mut self, background: Pixel, scale: f32, jobs: &[ClippedPrimitive]) -> Result<()> {
        self.clear(background, 1.);
        let gl = &self.core.ctx.gl;
        unsafe {
            (gl.glEnable)(BLEND);
            (gl.glEnable)(SCISSOR);
            (gl.glUniform2f)(self.core.scale, 2. * scale / S, 2. * scale / S);
        }
        self.core.meshes(jobs, scale, N, N, true)
    }

    fn prepare_turn(&mut self, next: Option<Turn>) -> Result<()> {
        if let Some(page) = self.last.take() {
            if next.is_some() {
                self.previous = Self::allocate(&self.core.ctx.gl)?;
                self.current = Self::allocate(&self.core.ctx.gl)?;
                self.bind(self.previous)?;
                self.draw(page.background, page.scale, &page.jobs)?;
            }
            // The outgoing page is frozen. Its textures can now be changed.
            self.core.free_textures(&page.retire);
        }
        if let Some(old) = self.turn {
            if let Some(next) = next {
                if next.start != old.start {
                    if self.spare == 0 {
                        self.spare = Self::allocate(&self.core.ctx.gl)?;
                    }
                    self.bind(self.spare)?;
                    self.compose(old);
                    std::mem::swap(&mut self.spare, &mut self.previous);
                }
            } else {
                // Detach before deleting to release the driver's reference.
                let gl = &self.core.ctx.gl;
                unsafe {
                    (gl.glBindFramebuffer)(FB, self.fbo);
                    (gl.glFramebufferTexture2D)(FB, 0x8ce0, TEXTURE, 0, 0);
                    (gl.glBindFramebuffer)(FB, 0);
                    (gl.glDeleteTextures)(3, [self.previous, self.current, self.spare].as_ptr());
                }
                self.previous = 0;
                self.current = 0;
                self.spare = 0;
            }
        }
        self.turn = next.filter(|_| self.previous != 0);
        Ok(())
    }
}

impl Backend for Live {
    fn present(&mut self, frame: Frame<'_>) -> Result<()> {
        self.prepare_turn(frame.turn)?;
        self.core.update_textures(frame.delta)?;
        if let Some(turn) = self.turn {
            self.bind(self.current)?;
            self.draw(frame.background, frame.scale, &frame.jobs)?;
            self.core.free_textures(&frame.delta.free);
            unsafe {
                (self.core.ctx.gl.glBindFramebuffer)(FB, 0);
            }
            self.compose(turn);
        } else {
            self.draw(frame.background, frame.scale, &frame.jobs)?;
            self.last = Some(Page {
                background: frame.background,
                scale: frame.scale,
                jobs: frame.jobs,
                retire: frame.delta.free.clone(),
            });
        }
        let gl = &self.core.ctx.gl;
        unsafe {
            (gl.glFinish)();
        }
        Renderer::check_gl(gl)?;
        let mut capture = self.capture.as_ref().map(|pixels| pixels.borrow_mut());
        self.core
            .ctx
            .swap(capture.as_mut().map(|v| v.as_mut_slice()))?;
        Ok(())
    }
}

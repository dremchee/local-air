//! Shared ES2 renderer. For pbuffer readback row zero corresponds to the first
//! CPU row. For GBM, use normal GL coordinates and native XRGB colors.
use super::egl::{Api, Context, Target};
use air_display::SIDE;
use air_display::{ui::BenchRenderer, Pixel, Result};
use egui::{
    epaint::{Primitive, Vertex},
    ClippedPrimitive, ImageData, TextureFilter, TextureId, TextureOptions, TextureWrapMode,
    TexturesDelta,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{cell::Cell, rc::Rc};
use std::{
    collections::HashMap,
    ffi::CStr,
    mem::{offset_of, size_of},
    ptr::null_mut,
    time::Instant,
};

const VERTEX: &CStr = c"
attribute vec2 pos;
attribute vec2 uv;
attribute vec4 color;
uniform vec2 scale;
uniform bool direct;
varying mediump vec2 tex;
varying lowp vec4 tint;
void main(){
    gl_Position=vec4(pos*scale-1.0,0.0,1.0);
    if (direct) gl_Position.y=-gl_Position.y;
    tex=uv;
    tint=color;
}";
const FRAGMENT: &CStr = c"
precision mediump float;
uniform sampler2D image;
uniform bool passthrough;
varying mediump vec2 tex;
varying lowp vec4 tint;
void main(){
    vec4 pixel=texture2D(image,tex)*tint;
    gl_FragColor=passthrough ? pixel : pixel.bgra;
}";
const TEXTURE: u32 = 0x0de1;
const RGBA: u32 = 0x1908;
const BYTE: u32 = 0x1401;
const BLEND: u32 = 0x0be2;
const SCISSOR: u32 = 0x0c11;

pub struct Renderer {
    ctx: Context,
    status: Result<()>,
    scale: i32,
    passthrough: i32,
    history_bg: Option<Pixel>,
    verified: bool,
    textures: HashMap<TextureId, u32>,
    background: u32,
    indices: Vec<u16>,
    capture: Option<Rc<Cell<bool>>>,
    solid: bool,
    offset: Option<usize>,
    texture_size: [usize; 2],
}

impl Renderer {
    pub fn new(
        capture: Option<Rc<Cell<bool>>>,
        solid: bool,
        target: Option<Target>,
    ) -> Result<Self> {
        let began = Instant::now();
        let direct = capture.is_some();

        let ctx = Context::new(direct, target)?;
        let gl = &ctx.gl;
        let mut background = 0;
        let scale;
        let passthrough;
        unsafe {
            let program = (gl.glCreateProgram)();
            let mut ok = 0;
            let mut log = [0; 1024];
            for (kind, src) in [(0x8b31, VERTEX), (0x8b30, FRAGMENT)] {
                let shader = (gl.glCreateShader)(kind);
                (gl.glShaderSource)(shader, 1, &src.as_ptr(), std::ptr::null());
                (gl.glCompileShader)(shader);
                (gl.glGetShaderiv)(shader, 0x8b81, &mut ok);
                if ok == 0 {
                    (gl.glGetShaderInfoLog)(shader, 1024, null_mut(), log.as_mut_ptr());
                    return Err(CStr::from_ptr(log.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                        .into());
                }
                (gl.glAttachShader)(program, shader);
            }
            for (i, key) in [c"pos", c"uv", c"color"].into_iter().enumerate() {
                (gl.glBindAttribLocation)(program, i as u32, key.as_ptr());
                (gl.glEnableVertexAttribArray)(i as u32);
            }
            (gl.glLinkProgram)(program);
            (gl.glGetProgramiv)(program, 0x8b82, &mut ok);
            if ok == 0 {
                (gl.glGetProgramInfoLog)(program, 1024, null_mut(), log.as_mut_ptr());
                return Err(CStr::from_ptr(log.as_ptr())
                    .to_string_lossy()
                    .into_owned()
                    .into());
            }
            (gl.glUseProgram)(program);
            (gl.glUniform1i)(
                (gl.glGetUniformLocation)(program, c"direct".as_ptr()),
                direct as i32,
            );
            passthrough = (gl.glGetUniformLocation)(program, c"passthrough".as_ptr());
            scale = (gl.glGetUniformLocation)(program, c"scale".as_ptr());
            (gl.glBlendFunc)(1, 0x0303); // premultiplied ONE, ONE_MINUS_SRC_ALPHA
            (gl.glDisable)(0x0bd0); // dither
            (gl.glGenTextures)(1, &mut background);
            assert_eq!((gl.glGetError)(), 0);
        }
        println!("egl_shader_setup_us={}", began.elapsed().as_micros());
        Ok(Self {
            ctx,
            status: Ok(()),
            scale,
            passthrough,
            history_bg: None,
            verified: false,
            textures: HashMap::new(),
            background,
            indices: Vec::new(),
            capture,
            solid,
            offset: None,
            texture_size: [0; 2],
        })
    }

    fn upload(
        gl: &Api,
        id: u32,
        size: [usize; 2],
        pixels: &[Pixel],
        pos: Option<[usize; 2]>,
        opts: TextureOptions,
    ) {
        let [w, h] = size.map(|n| i32::try_from(n).unwrap());
        assert_eq!(size[0].checked_mul(size[1]), Some(pixels.len()));
        assert_eq!(opts.wrap_mode, TextureWrapMode::ClampToEdge);
        assert!(opts.mipmap_mode.is_none());
        let filter = |f| {
            if f == TextureFilter::Linear {
                0x2601
            } else {
                0x2600
            }
        };
        unsafe {
            (gl.glBindTexture)(TEXTURE, id);
            (gl.glTexParameteri)(TEXTURE, 0x2801, filter(opts.minification));
            (gl.glTexParameteri)(TEXTURE, 0x2800, filter(opts.magnification));
            (gl.glTexParameteri)(TEXTURE, 0x2802, 0x812f);
            (gl.glTexParameteri)(TEXTURE, 0x2803, 0x812f);
            let ptr = pixels.as_ptr().cast();
            if let Some([x, y]) = pos {
                (gl.glTexSubImage2D)(TEXTURE, 0, x as i32, y as i32, w, h, RGBA, BYTE, ptr);
            } else {
                (gl.glTexImage2D)(TEXTURE, 0, RGBA as i32, w, h, 0, RGBA, BYTE, ptr);
            }
        }
    }

    fn draw(gl: &Api, vertices: &[Vertex], indices: &[u16]) {
        assert!(indices.iter().all(|&i| usize::from(i) < vertices.len()));
        // No VBO/EBO is bound in this private context. Client arrays remain
        // live through the draw. Vertex is repr(C), colors are premultiplied.
        let stride = size_of::<Vertex>() as i32;
        let ptr = vertices.as_ptr().cast::<u8>();
        unsafe {
            (gl.glVertexAttribPointer)(
                0,
                2,
                0x1406,
                0,
                stride,
                ptr.add(offset_of!(Vertex, pos)).cast(),
            );
            (gl.glVertexAttribPointer)(
                1,
                2,
                0x1406,
                0,
                stride,
                ptr.add(offset_of!(Vertex, uv)).cast(),
            );
            (gl.glVertexAttribPointer)(
                2,
                4,
                BYTE,
                1,
                stride,
                ptr.add(offset_of!(Vertex, color)).cast(),
            );
            (gl.glDrawElements)(
                4,
                indices.len().try_into().unwrap(),
                0x1403,
                indices.as_ptr().cast(),
            );
        }
    }

    fn paint(&mut self, buffer: &mut BufferMutRef<'_>, jobs: &[ClippedPrimitive], scale: f32) {
        let [w, h] = [buffer.width as i32, buffer.height as i32];
        let direct = self.capture.is_some();
        self.ctx.resize([w, h]).expect("offscreen surface");
        let gl = &self.ctx.gl;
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
                (gl.glUniform1i)(self.passthrough, (!direct) as i32);
                let (u, span) = if direct {
                    let x = self.offset.take().expect("expected slide");
                    (gl.glBindTexture)(TEXTURE, self.background);
                    (x as f32 / (2 * SIDE) as f32, 0.5)
                } else {
                    let size = [buffer.width, buffer.height];
                    let pos = (size == self.texture_size).then_some([0, 0]);
                    Self::upload(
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
                (gl.glUniform2f)(self.scale, 2., 2.);
                let quad = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|xy| Vertex {
                    pos: xy.into(),
                    uv: [u + xy[0] * span, xy[1]].into(),
                    color: egui::Color32::WHITE,
                });
                Self::draw(gl, &quad, &[0, 1, 2, 0, 2, 3]);
            }
            (gl.glUniform1i)(self.passthrough, direct as i32);
            (gl.glEnable)(BLEND);
            (gl.glEnable)(SCISSOR);
            (gl.glUniform2f)(self.scale, 2. * scale / w as f32, 2. * scale / h as f32);
        }
        for job in jobs {
            let Primitive::Mesh(mesh) = &job.primitive else {
                panic!("paint callbacks not supported")
            };
            if mesh.indices.is_empty() {
                continue;
            }
            let edge = |v: f32, max: i32| ((v * scale).round() as i32).clamp(0, max);
            let rect = job.clip_rect;
            let x = edge(rect.min.x, w);
            let y = edge(rect.min.y, h);
            let dx = edge(rect.max.x, w) - x;
            let dy = edge(rect.max.y, h) - y;
            if dx <= 0 || dy <= 0 {
                continue;
            }
            unsafe {
                (gl.glScissor)(x, if direct { h - y - dy } else { y }, dx, dy);
                (gl.glBindTexture)(TEXTURE, self.textures[&mesh.texture_id]);
            }
            self.indices.clear();
            self.indices.extend(
                mesh.indices
                    .iter()
                    .map(|&i| u16::try_from(i).expect("mesh exceeds ES2 indices")),
            );
            Self::draw(gl, &mesh.vertices, &self.indices);
        }
        unsafe {
            if let Some(capture) = &self.capture {
                (gl.glFinish)();
                self.status = self.ctx.swap(capture.get().then_some(buffer.data));
            } else {
                assert_eq!(buffer.data.len(), buffer.width * buffer.height);
                (gl.glReadPixels)(0, 0, w, h, RGBA, BYTE, buffer.data.as_mut_ptr().cast());
            }
        }
    }
}

impl BenchRenderer for Renderer {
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
        for (key, update) in &delta.set {
            let gl = &self.ctx.gl;
            let id = self.textures.entry(*key).or_insert_with(|| {
                assert!(update.pos.is_none());
                let mut id = 0;
                unsafe {
                    (gl.glGenTextures)(1, &mut id);
                }
                id
            });
            let ImageData::Color(image) = &update.image;
            // Color32 is repr(C) around [u8;4].
            const { assert!(size_of::<egui::Color32>() == size_of::<Pixel>()) };
            let pixels = unsafe {
                std::slice::from_raw_parts(image.pixels.as_ptr().cast(), image.pixels.len())
            };
            Self::upload(gl, *id, image.size, pixels, update.pos, update.options);
        }
        // The swipe replay has one immutable pair of pages. Use the existing
        // CPU cache builder once, upload once, and crop it for each drag step.
        if self.capture.is_some() && buffer.width == SIDE * 2 {
            assert_eq!(self.texture_size, [0; 2]);
            EguiSoftwareRender::new(ColorFieldOrder::Bgra)
                .with_caching(false)
                .render(buffer, jobs, delta, scale);
            self.texture_size = [buffer.width, buffer.height];
            Self::upload(
                &self.ctx.gl,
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
        let gl = &self.ctx.gl;
        for key in &delta.free {
            if let Some(id) = self.textures.remove(key) {
                unsafe {
                    (gl.glDeleteTextures)(1, &id);
                }
            }
        }
        assert_eq!(unsafe { (gl.glGetError)() }, 0, "GLES error");
    }
}

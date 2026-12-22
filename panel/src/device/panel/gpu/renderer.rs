//! Shared ES2 renderer. For pbuffer readback row zero corresponds to the first
//! CPU row. For GBM, use normal GL coordinates and native XRGB colors.
//! The unsafe driver calls are in `gles.rs`.
use super::egl::{bytes, Api, Context, Target, BLEND, DITHER, SCISSOR};
use air_display::SIDE;
use air_display::{Pixel, Result};
use egui::{
    epaint::{Primitive, Vertex},
    ClippedPrimitive, ImageData, TextureId, TextureWrapMode, TexturesDelta,
};
use std::{collections::HashMap, ffi::CStr, time::Instant};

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
pub struct Renderer {
    ctx: Context,
    scale: i32,
    passthrough: i32,
    textures: HashMap<TextureId, u32>,
    program: u32,
    indices: Vec<u16>,
}

impl Renderer {
    pub fn new(direct: bool, target: Option<Target>) -> Result<Self> {
        let began = Instant::now();
        let ctx = Context::new(direct, target)?;
        let gl = ctx.gl();
        let program = gl.use_program(VERTEX, FRAGMENT)?;
        gl.set_flag(gl.uniform(program, c"direct"), direct);
        let passthrough = gl.uniform(program, c"passthrough");
        let scale = gl.uniform(program, c"scale");
        gl.blend_premultiplied();
        gl.enable(DITHER, false);
        gl.check()?;
        println!("egl_shader_setup_us={}", began.elapsed().as_micros());
        Ok(Self {
            ctx,
            scale,
            passthrough,
            textures: HashMap::new(),
            program,
            indices: Vec::new(),
        })
    }

    fn meshes(
        &mut self,
        jobs: &[ClippedPrimitive],
        scale: f32,
        w: i32,
        h: i32,
        direct: bool,
    ) -> Result<()> {
        let gl = self.ctx.gl();
        for job in jobs {
            let Primitive::Mesh(mesh) = &job.primitive else {
                return Err("paint callbacks not supported".into());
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
            gl.scissor(x, if direct { h - y - dy } else { y }, dx, dy);
            gl.bind_texture(
                *self
                    .textures
                    .get(&mesh.texture_id)
                    .ok_or("missing mesh texture")?,
            );
            self.indices.clear();
            for &i in &mesh.indices {
                if i as usize >= mesh.vertices.len() {
                    return Err("invalid mesh index".into());
                }
                self.indices.push(u16::try_from(i)?);
            }
            gl.draw(&mesh.vertices, &self.indices);
        }
        Ok(())
    }

    fn update_textures(&mut self, delta: &TexturesDelta) -> Result<()> {
        for (key, update) in &delta.set {
            let gl = self.ctx.gl();
            if update.pos.is_some() && !self.textures.contains_key(key) {
                return Err("missing texture for patch".into());
            }
            if update.options.wrap_mode != TextureWrapMode::ClampToEdge
                || update.options.mipmap_mode.is_some()
            {
                return Err("unsupported texture options".into());
            }
            let id = *self
                .textures
                .entry(*key)
                .or_insert_with(|| gl.create_texture());
            let ImageData::Color(image) = &update.image;
            gl.upload(
                id,
                image.size,
                bytes(&image.pixels),
                update.pos,
                update.options,
            );
        }
        Ok(())
    }

    fn free_textures(&mut self, ids: &[TextureId]) {
        let gl = self.ctx.gl();
        for key in ids {
            if let Some(id) = self.textures.remove(key) {
                gl.delete_textures(&[id]);
            }
        }
    }
}

#[path = "live.rs"]
mod live;
pub use live::Live;

#[cfg(feature = "gpu-bench")]
#[path = "../../../../examples/gpu_bench/benchmark.rs"]
mod benchmark;
#[cfg(feature = "gpu-bench")]
pub use benchmark::Benchmark;

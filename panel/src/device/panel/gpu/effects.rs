//! Shaders of an add-on: each draws into a texture of its own, which the page
//! then shows like any picture.
use super::*;
use air_display::ui::gpu::{ShaderJob, SHADER_HEADER};
use std::{collections::HashMap, ffi::CString, time::Instant};

const VERTEX: &std::ffi::CStr = c"
attribute vec2 pos;
attribute vec2 uv;
varying mediump vec2 at;
void main(){
    gl_Position=vec4(pos,0.0,1.0);
    at=uv;
}";

/// Longer than this and the panel no longer answers the finger.
const SLOW_US: u128 = 150_000;
const SLOW_FRAMES: u8 = 3;
/// Programs the driver keeps.
const MOST: usize = 128;

struct Built {
    program: u32,
    values: i32,
    size: [i32; 2],
    slow: u8,
}

#[derive(Default)]
pub(super) struct Effects {
    built: HashMap<u64, Built>,
}

impl Effects {
    pub(super) fn keep(&mut self, core: &mut Renderer, keys: &[u64]) {
        for (key, built) in &mut self.built {
            if built.size != [0, 0] && !keys.contains(key) {
                core.free_textures(&[TextureId::User(*key)]);
                built.size = [0, 0];
            }
        }
    }

    pub(super) fn render(
        &mut self,
        core: &mut Renderer,
        fbo: u32,
        effect: &ShaderJob<'_>,
    ) -> Result<()> {
        let result = self.draw(core, fbo, effect);
        // The page is drawn with its own program on the display.
        let gl = core.ctx.gl();
        gl.select(core.program);
        gl.target_screen();
        gl.viewport(SIDE as i32, SIDE as i32);
        result
    }

    fn draw(&mut self, core: &mut Renderer, fbo: u32, effect: &ShaderJob<'_>) -> Result<()> {
        let id = TextureId::User(effect.key);
        let gl = core.ctx.gl();
        if !self.built.contains_key(&effect.key) {
            if self.built.len() >= MOST {
                return Err("too many shaders since the panel started".into());
            }
            let source = CString::new(format!("{SHADER_HEADER}{}", effect.source))?;
            let program = gl.use_program(VERTEX, &source)?;
            let built = Built {
                program,
                values: gl.uniform(program, c"values"),
                size: [0, 0],
                slow: 0,
            };
            self.built.insert(effect.key, built);
        }
        let built = self.built.get_mut(&effect.key).ok_or("no shader")?;
        if built.slow >= SLOW_FRAMES {
            return Err("the shader is too slow for this display".into());
        }
        let size = effect.size.map(|v| v as i32);
        let texture = *core
            .textures
            .entry(id)
            .or_insert_with(|| gl.create_texture());
        if built.size != size {
            gl.allocate_picture(texture, size);
            built.size = size;
        }
        gl.target_texture(fbo, texture)?;
        gl.viewport(size[0], size[1]);
        gl.enable(BLEND, false);
        gl.enable(SCISSOR, false);
        gl.select(built.program);
        gl.set_four(built.values, effect.values);
        // The first row of a texture is at the bottom of the frame it was
        // drawn into, so `at` starts there.
        let quad = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|[u, v]| Vertex {
            pos: [u * 2. - 1., v * 2. - 1.].into(),
            uv: [u, v].into(),
            color: egui::Color32::WHITE,
        });
        let began = Instant::now();
        gl.draw(&quad, &[0, 1, 2, 0, 2, 3]);
        gl.finish();
        built.slow = match began.elapsed().as_micros() > SLOW_US {
            true => built.slow + 1,
            false => 0,
        };
        gl.check()
    }
}

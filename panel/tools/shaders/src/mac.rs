//! A context without a window in the old OpenGL 2.1 of macOS, whose shading
//! language is close to the one of OpenGL ES 2.0.
use air_display::{
    ui::gpu::{ShaderJob, Shaders},
    Result,
};
use std::{
    collections::HashMap,
    ffi::{c_char, c_void, CStr, CString},
    ptr::{null, null_mut},
};

type Object = *mut c_void;

#[link(name = "OpenGL", kind = "framework")]
extern "C" {
    fn CGLChoosePixelFormat(attributes: *const i32, format: *mut Object, count: *mut i32) -> i32;
    fn CGLDestroyPixelFormat(format: Object) -> i32;
    fn CGLCreateContext(format: Object, share: Object, context: *mut Object) -> i32;
    fn CGLSetCurrentContext(context: Object) -> i32;
    fn CGLDestroyContext(context: Object) -> i32;
    fn glCreateShader(kind: u32) -> u32;
    fn glShaderSource(shader: u32, count: i32, text: *const *const c_char, length: *const i32);
    fn glCompileShader(shader: u32);
    fn glGetShaderiv(shader: u32, name: u32, value: *mut i32);
    fn glGetShaderInfoLog(shader: u32, size: i32, length: *mut i32, log: *mut c_char);
    fn glDeleteShader(shader: u32);
    fn glCreateProgram() -> u32;
    fn glAttachShader(program: u32, shader: u32);
    fn glLinkProgram(program: u32);
    fn glGetProgramiv(program: u32, name: u32, value: *mut i32);
    fn glGetProgramInfoLog(program: u32, size: i32, length: *mut i32, log: *mut c_char);
    fn glUseProgram(program: u32);
    fn glGetUniformLocation(program: u32, name: *const c_char) -> i32;
    fn glUniform4f(uniform: i32, a: f32, b: f32, c: f32, d: f32);
    fn glGenTextures(count: i32, names: *mut u32);
    fn glBindTexture(target: u32, name: u32);
    fn glTexImage2D(
        target: u32,
        level: i32,
        internal: i32,
        width: i32,
        height: i32,
        border: i32,
        format: u32,
        kind: u32,
        pixels: *const c_void,
    );
    fn glGenFramebuffersEXT(count: i32, names: *mut u32);
    fn glBindFramebufferEXT(target: u32, name: u32);
    fn glFramebufferTexture2DEXT(t: u32, attachment: u32, kind: u32, texture: u32, level: i32);
    fn glCheckFramebufferStatusEXT(target: u32) -> u32;
    fn glViewport(x: i32, y: i32, width: i32, height: i32);
    fn glBegin(mode: u32);
    fn glTexCoord2f(u: f32, v: f32);
    fn glVertex2f(x: f32, y: f32);
    fn glEnd();
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, to: *mut c_void);
}

const VERTEX: &CStr = c"#version 120
varying vec2 at;
void main(){
    gl_Position=gl_Vertex;
    at=gl_MultiTexCoord0.xy;
}";

/// Stands for `SHADER_HEADER`: this OpenGL has no precision to declare.
const HEADER: &str = "#version 120
#define lowp
#define mediump
#define highp
uniform vec4 values;
varying vec2 at;
";

const TEXTURE_2D: u32 = 0x0de1;
const RGBA: u32 = 0x1908;
const BYTE: u32 = 0x1401;
const FRAMEBUFFER: u32 = 0x8d40;

/// Made at the first shader.
#[derive(Default)]
pub struct Gl {
    context: Option<Context>,
}

struct Context {
    context: Object,
    texture: u32,
    programs: HashMap<u64, u32>,
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context is its own and everything in it goes with it.
        unsafe {
            CGLSetCurrentContext(null_mut());
            CGLDestroyContext(self.context);
        }
    }
}

impl Context {
    fn new() -> Result<Self> {
        let (mut format, mut context, mut count) = (null_mut(), null_mut(), 0);
        let (mut framebuffer, mut texture) = (0, 0);
        // SAFETY: the list of attributes ends with 0 and every pointer is to a
        // variable of its type.
        unsafe {
            // Accelerated, then whatever there is.
            if CGLChoosePixelFormat([73, 0].as_ptr(), &mut format, &mut count) != 0
                || format.is_null()
            {
                CGLChoosePixelFormat([0].as_ptr(), &mut format, &mut count);
            }
            if format.is_null() {
                return Err("no OpenGL on this Mac".into());
            }
            let error = CGLCreateContext(format, null_mut(), &mut context);
            CGLDestroyPixelFormat(format);
            if error != 0 || CGLSetCurrentContext(context) != 0 {
                return Err(format!("OpenGL context: {error}").into());
            }
            glGenTextures(1, &mut texture);
            glBindTexture(TEXTURE_2D, texture);
            glGenFramebuffersEXT(1, &mut framebuffer);
            glBindFramebufferEXT(FRAMEBUFFER, framebuffer);
        }
        Ok(Self {
            context,
            texture,
            programs: HashMap::new(),
        })
    }

    fn program(&mut self, job: &ShaderJob<'_>) -> Result<u32> {
        if let Some(&program) = self.programs.get(&job.key) {
            return Ok(program);
        }
        let source = CString::new(format!("{HEADER}{}", job.source))?;
        let mut log = [0; 2048];
        let mut ok = 0;
        // SAFETY: the sources end with NUL, and the driver is told how long
        // the log is.
        let program = unsafe {
            let program = glCreateProgram();
            for (kind, text) in [(0x8b31, VERTEX), (0x8b30, source.as_c_str())] {
                let shader = glCreateShader(kind);
                glShaderSource(shader, 1, &text.as_ptr(), null());
                glCompileShader(shader);
                glGetShaderiv(shader, 0x8b81, &mut ok);
                if ok == 0 {
                    glGetShaderInfoLog(shader, 2048, null_mut(), log.as_mut_ptr());
                    return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into());
                }
                glAttachShader(program, shader);
                glDeleteShader(shader);
            }
            glLinkProgram(program);
            glGetProgramiv(program, 0x8b82, &mut ok);
            if ok == 0 {
                glGetProgramInfoLog(program, 2048, null_mut(), log.as_mut_ptr());
                return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into());
            }
            program
        };
        self.programs.insert(job.key, program);
        Ok(program)
    }
}

impl Shaders for Gl {
    fn render(&mut self, job: &ShaderJob<'_>) -> Result<egui::ColorImage> {
        let context = match &mut self.context {
            Some(context) => context,
            none => none.insert(Context::new()?),
        };
        // SAFETY: another context of this thread may have been made current.
        unsafe { CGLSetCurrentContext(context.context) };
        let program = context.program(job)?;
        let [width, height] = job.size.map(|v| v.clamp(1, 720) as i32);
        let mut pixels = vec![0_u8; (width * height * 4) as usize];
        let [a, b, c, d] = job.values;
        // SAFETY: the picture to read into has four bytes for each point of
        // the viewport.
        unsafe {
            glTexImage2D(
                TEXTURE_2D,
                0,
                RGBA as i32,
                width,
                height,
                0,
                RGBA,
                BYTE,
                null(),
            );
            glFramebufferTexture2DEXT(FRAMEBUFFER, 0x8ce0, TEXTURE_2D, context.texture, 0);
            if glCheckFramebufferStatusEXT(FRAMEBUFFER) != 0x8cd5 {
                return Err("OpenGL framebuffer".into());
            }
            glViewport(0, 0, width, height);
            glUseProgram(program);
            glUniform4f(
                glGetUniformLocation(program, c"values".as_ptr()),
                a,
                b,
                c,
                d,
            );
            // The first row that is read back is the bottom of the viewport,
            // so `at` starts there.
            glBegin(0x0007);
            for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
                glTexCoord2f(u, v);
                glVertex2f(u * 2. - 1., v * 2. - 1.);
            }
            glEnd();
            glReadPixels(0, 0, width, height, RGBA, BYTE, pixels.as_mut_ptr().cast());
        }
        let size = [width as usize, height as usize];
        Ok(egui::ColorImage::from_rgba_premultiplied(size, &pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shader_is_read_back_from_the_top() {
        let job = ShaderJob {
            key: 1,
            source: "void main(){ gl_FragColor=vec4(at.x, at.y, values.x, 1.0); }",
            size: [4, 4],
            values: [1., 0., 0., 0.],
        };
        // A machine without a screen may have no OpenGL.
        let mut gl = Gl::default();
        let Ok(image) = gl.render(&job) else {
            return;
        };
        let [top, bottom] = [image.pixels[0], image.pixels[12]];
        assert!(top.g() < 64 && bottom.g() > 192, "{top:?} {bottom:?}");
        assert_eq!((top.b(), top.a()), (255, 255));
        let broken = ShaderJob {
            key: 2,
            source: "void main(){ gl_FragColor=nothing; }",
            ..job
        };
        assert!(gl.render(&broken).is_err());
    }
}

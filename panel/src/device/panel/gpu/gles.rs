//! Safe OpenGL ES 2.0 calls. [`Context`](super::Context) lends this table only
//! while its context exists, and cannot leave the thread where it is current.
//! Every pointer handed to the driver is checked against its length here and
//! is not used after the call returns.
use super::Api;
use air_display::{Pixel, Result};
use egui::{epaint::Vertex, Color32, TextureFilter, TextureOptions, TextureWrapMode};
use std::{
    ffi::CStr,
    mem::{offset_of, size_of},
    ptr::{null, null_mut},
};

const TEXTURE: u32 = 0x0de1;
const RGBA: u32 = 0x1908;
const BYTE: u32 = 0x1401;
const FB: u32 = 0x8d40;
const COLOR: u32 = 0x8ce0;
pub const BLEND: u32 = 0x0be2;
pub const SCISSOR: u32 = 0x0c11;
pub const DITHER: u32 = 0x0bd0;

/// Vertex attributes in the order [`Api::draw`] supplies them.
const ATTRIBUTES: [&CStr; 3] = [c"pos", c"uv", c"color"];

impl Api {
    /// Build and select the only program of this context.
    pub fn use_program(&self, vertex: &CStr, fragment: &CStr) -> Result<u32> {
        let mut ok = 0;
        let mut log = [0; 1024];
        // SAFETY: sources and names are NUL-terminated. The log length is
        // passed to the driver, which terminates the text.
        unsafe {
            let program = (self.glCreateProgram)();
            for (kind, src) in [(0x8b31, vertex), (0x8b30, fragment)] {
                let shader = (self.glCreateShader)(kind);
                (self.glShaderSource)(shader, 1, &src.as_ptr(), null());
                (self.glCompileShader)(shader);
                (self.glGetShaderiv)(shader, 0x8b81, &mut ok);
                if ok == 0 {
                    (self.glGetShaderInfoLog)(shader, 1024, null_mut(), log.as_mut_ptr());
                    return Err(CStr::from_ptr(log.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                        .into());
                }
                (self.glAttachShader)(program, shader);
            }
            for (i, key) in ATTRIBUTES.into_iter().enumerate() {
                (self.glBindAttribLocation)(program, i as u32, key.as_ptr());
                (self.glEnableVertexAttribArray)(i as u32);
            }
            (self.glLinkProgram)(program);
            (self.glGetProgramiv)(program, 0x8b82, &mut ok);
            if ok == 0 {
                (self.glGetProgramInfoLog)(program, 1024, null_mut(), log.as_mut_ptr());
                return Err(CStr::from_ptr(log.as_ptr())
                    .to_string_lossy()
                    .into_owned()
                    .into());
            }
            (self.glUseProgram)(program);
            Ok(program)
        }
    }

    pub fn uniform(&self, program: u32, name: &CStr) -> i32 {
        unsafe { (self.glGetUniformLocation)(program, name.as_ptr()) }
    }

    pub fn set_flag(&self, uniform: i32, on: bool) {
        unsafe { (self.glUniform1i)(uniform, on as i32) }
    }

    pub fn set_four(&self, uniform: i32, [a, b, c, d]: [f32; 4]) {
        unsafe { (self.glUniform4f)(uniform, a, b, c, d) }
    }

    /// Select a program that [`Api::use_program`] built.
    pub fn select(&self, program: u32) {
        unsafe { (self.glUseProgram)(program) }
    }

    /// Make `id` an empty picture that can be drawn into and stretched.
    pub fn allocate_picture(&self, id: u32, [width, height]: [i32; 2]) {
        self.bind_texture(id);
        self.sampling([0x2601; 2]);
        // SAFETY: no pixels are read.
        unsafe {
            (self.glTexImage2D)(
                TEXTURE,
                0,
                RGBA as i32,
                width,
                height,
                0,
                RGBA,
                BYTE,
                null(),
            )
        }
    }

    pub fn set_pair(&self, uniform: i32, [x, y]: [f32; 2]) {
        unsafe { (self.glUniform2f)(uniform, x, y) }
    }

    /// Switch [`BLEND`], [`SCISSOR`] or [`DITHER`].
    pub fn enable(&self, feature: u32, on: bool) {
        unsafe {
            if on {
                (self.glEnable)(feature)
            } else {
                (self.glDisable)(feature)
            }
        }
    }

    /// Premultiplied colors: ONE, ONE_MINUS_SRC_ALPHA.
    pub fn blend_premultiplied(&self) {
        unsafe { (self.glBlendFunc)(1, 0x0303) }
    }

    pub fn viewport(&self, w: i32, h: i32) {
        unsafe { (self.glViewport)(0, 0, w, h) }
    }

    pub fn scissor(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { (self.glScissor)(x, y, w, h) }
    }

    pub fn clear(&self, [r, g, b, a]: [f32; 4]) {
        unsafe {
            (self.glClearColor)(r, g, b, a);
            (self.glClear)(0x4000);
        }
    }

    pub fn finish(&self) {
        unsafe { (self.glFinish)() }
    }

    pub fn check(&self) -> Result<()> {
        let code = unsafe { (self.glGetError)() };
        if code != 0 {
            return Err(format!("GLES error {code:#x}").into());
        }
        Ok(())
    }

    pub fn create_texture(&self) -> u32 {
        let mut id = 0;
        unsafe { (self.glGenTextures)(1, &mut id) }
        id
    }

    pub fn bind_texture(&self, id: u32) {
        unsafe { (self.glBindTexture)(TEXTURE, id) }
    }

    pub fn delete_textures(&self, ids: &[u32]) {
        unsafe { (self.glDeleteTextures)(ids.len().try_into().unwrap(), ids.as_ptr()) }
    }

    /// Reserve an uninitialized square page of `side` pixels.
    pub fn allocate_page(&self, id: u32, side: i32) {
        self.bind_texture(id);
        self.sampling([0x2600; 2]);
        // SAFETY: a null pointer only reserves storage.
        unsafe {
            (self.glTexImage2D)(TEXTURE, 0, RGBA as i32, side, side, 0, RGBA, BYTE, null());
        }
    }

    fn sampling(&self, [min, mag]: [i32; 2]) {
        unsafe {
            (self.glTexParameteri)(TEXTURE, 0x2801, min);
            (self.glTexParameteri)(TEXTURE, 0x2800, mag);
            (self.glTexParameteri)(TEXTURE, 0x2802, 0x812f);
            (self.glTexParameteri)(TEXTURE, 0x2803, 0x812f);
        }
    }

    /// Replace the texture, or the part of it at `pos`.
    pub fn upload(
        &self,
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
        self.bind_texture(id);
        self.sampling([filter(opts.minification), filter(opts.magnification)]);
        let ptr = pixels.as_ptr().cast();
        // SAFETY: the driver reads w * h RGBA pixels, checked above. It
        // rejects a patch outside the texture with a GL error.
        unsafe {
            if let Some([x, y]) = pos {
                (self.glTexSubImage2D)(TEXTURE, 0, x as i32, y as i32, w, h, RGBA, BYTE, ptr);
            } else {
                (self.glTexImage2D)(TEXTURE, 0, RGBA as i32, w, h, 0, RGBA, BYTE, ptr);
            }
        }
    }

    pub fn create_framebuffer(&self) -> u32 {
        let mut id = 0;
        unsafe { (self.glGenFramebuffers)(1, &mut id) }
        id
    }

    /// Draw into `texture` through `framebuffer`.
    pub fn target_texture(&self, framebuffer: u32, texture: u32) -> Result<()> {
        let status = unsafe {
            (self.glBindFramebuffer)(FB, framebuffer);
            (self.glFramebufferTexture2D)(FB, COLOR, TEXTURE, texture, 0);
            (self.glCheckFramebufferStatus)(FB)
        };
        if status != 0x8cd5 {
            return Err("incomplete page framebuffer".into());
        }
        Ok(())
    }

    /// Release the driver's reference to the texture, then draw to the screen.
    pub fn detach_texture(&self, framebuffer: u32) {
        unsafe {
            (self.glBindFramebuffer)(FB, framebuffer);
            (self.glFramebufferTexture2D)(FB, COLOR, TEXTURE, 0, 0);
        }
        self.target_screen();
    }

    pub fn target_screen(&self) {
        unsafe { (self.glBindFramebuffer)(FB, 0) }
    }

    pub fn draw(&self, vertices: &[Vertex], indices: &[u16]) {
        assert!(indices.iter().all(|&i| usize::from(i) < vertices.len()));
        let stride = size_of::<Vertex>() as i32;
        let ptr = vertices.as_ptr().cast::<u8>();
        // SAFETY: no VBO/EBO is bound in this private context. Client arrays
        // remain live through the draw and every index is in range. Vertex is
        // repr(C), colors are premultiplied. Each draw replaces the pointers.
        unsafe {
            (self.glVertexAttribPointer)(
                0,
                2,
                0x1406,
                0,
                stride,
                ptr.add(offset_of!(Vertex, pos)).cast(),
            );
            (self.glVertexAttribPointer)(
                1,
                2,
                0x1406,
                0,
                stride,
                ptr.add(offset_of!(Vertex, uv)).cast(),
            );
            (self.glVertexAttribPointer)(
                2,
                4,
                BYTE,
                1,
                stride,
                ptr.add(offset_of!(Vertex, color)).cast(),
            );
            (self.glDrawElements)(
                4,
                indices.len().try_into().unwrap(),
                0x1403,
                indices.as_ptr().cast(),
            );
        }
    }

    #[cfg(feature = "gpu-bench")]
    pub fn read_pixels(&self, w: usize, h: usize, pixels: &mut [Pixel]) {
        assert_eq!(w.checked_mul(h), Some(pixels.len()));
        let [w, h] = [w, h].map(|n| i32::try_from(n).unwrap());
        // SAFETY: the driver writes w * h RGBA pixels, checked above.
        unsafe { (self.glReadPixels)(0, 0, w, h, RGBA, BYTE, pixels.as_mut_ptr().cast()) }
    }
}

/// View egui colors as the bytes the driver reads.
pub fn bytes(colors: &[Color32]) -> &[Pixel] {
    const { assert!(size_of::<Color32>() == size_of::<Pixel>()) };
    // SAFETY: Color32 is repr(C) around [u8; 4], and Pixel has alignment 1.
    unsafe { std::slice::from_raw_parts(colors.as_ptr().cast(), colors.len()) }
}

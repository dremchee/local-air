//! Linux r7p0 exposes GBM, EGL and ES2 from the same vendor library.
//! Resolve the vendor symbols at runtime on the CGS1.
#![allow(non_snake_case)]
use air_display::{Pixel, Result, SIDE};
use std::ffi::{c_char, c_void, CStr};
use std::fs::{File, OpenOptions};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::ptr::null_mut;

#[path = "gles.rs"]
mod gles;
pub use gles::{bytes, BLEND, DITHER, SCISSOR};

type Handle = *mut c_void;

// The GBM ABI returns a union, including on 32-bit ARM.
#[repr(C)]
pub union BoHandle {
    u32_: u32,
    _u64: u64,
}
macro_rules! api {
    ($($(#[$attr:meta])* $name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub struct Api {
            $($(#[$attr])* $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Api {
            unsafe fn load() -> Result<Self> {
                // Keep the handle alive until process exit, including driver TLS destructors.
                let handle = libc::dlopen(c"/usr/lib/libMali.so".as_ptr(), libc::RTLD_LAZY);
                if handle.is_null() {
                    return Err(CStr::from_ptr(libc::dlerror()).to_string_lossy().into_owned().into());
                }
                Ok(Self {
                    $($(#[$attr])* $name: {
                        let p = libc::dlsym(handle, concat!(stringify!($name), "\0").as_ptr().cast());
                        if p.is_null() { return Err(concat!("Missing ", stringify!($name)).into()); }
                        std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(p)
                    },)*
                })
            }
        }
    };
}

api! {
    gbm_create_device(i32) -> Handle;
    gbm_device_destroy(Handle);
    gbm_surface_create(Handle,u32,u32,u32,u32) -> Handle;
    gbm_surface_destroy(Handle);
    gbm_surface_lock_front_buffer(Handle) -> Handle;
    gbm_surface_release_buffer(Handle,Handle);
    gbm_bo_get_handle(Handle) -> BoHandle;
    gbm_device_get_fd(Handle) -> i32;
    gbm_bo_get_stride(Handle) -> u32;
    gbm_bo_get_format(Handle) -> u32;
    eglCreateWindowSurface(Handle,Handle,Handle,*const i32) -> Handle;
    eglSwapBuffers(Handle,Handle) -> u32;
    eglGetDisplay(Handle) -> Handle;
    eglInitialize(Handle,*mut i32,*mut i32) -> u32;
    eglGetError() -> u32;
    eglChooseConfig(Handle,*const i32,*mut Handle,i32,*mut i32) -> u32;
    eglCreateContext(Handle,Handle,Handle,*const i32) -> Handle;
    eglCreatePbufferSurface(Handle,Handle,*const i32) -> Handle;
    eglMakeCurrent(Handle,Handle,Handle,Handle) -> u32;
    eglDestroySurface(Handle,Handle) -> u32;
    eglDestroyContext(Handle,Handle) -> u32;
    eglTerminate(Handle) -> u32;
    glGetString(u32) -> *const c_char;
    glGetError() -> u32;
    glViewport(i32,i32,i32,i32);
    glScissor(i32,i32,i32,i32);
    glClearColor(f32,f32,f32,f32);
    glClear(u32);
    glEnable(u32);
    glDisable(u32);
    glBlendFunc(u32,u32);
    glCreateShader(u32) -> u32;
    glShaderSource(u32,i32,*const *const c_char,*const i32);
    glCompileShader(u32);
    glGetShaderiv(u32,u32,*mut i32);
    glGetShaderInfoLog(u32,i32,*mut i32,*mut c_char);
    glCreateProgram() -> u32;
    glAttachShader(u32,u32);
    glBindAttribLocation(u32,u32,*const c_char);
    glLinkProgram(u32);
    glGetProgramiv(u32,u32,*mut i32);
    glGetProgramInfoLog(u32,i32,*mut i32,*mut c_char);
    glUseProgram(u32);
    glGetUniformLocation(u32,*const c_char) -> i32;
    glUniform1i(i32,i32);
    glUniform2f(i32,f32,f32);
    glUniform4f(i32,f32,f32,f32,f32);
    glEnableVertexAttribArray(u32);
    glVertexAttribPointer(u32,i32,u32,u8,i32,*const c_void);
    glDrawElements(u32,i32,u32,*const c_void);
    glGenFramebuffers(i32,*mut u32);
    glBindFramebuffer(u32,u32);
    glFramebufferTexture2D(u32,u32,u32,u32,i32);
    glCheckFramebufferStatus(u32) -> u32;
    glGenTextures(i32,*mut u32);
    glDeleteTextures(i32,*const u32);
    glBindTexture(u32,u32);
    glTexParameteri(u32,u32,i32);
    glTexImage2D(u32,i32,i32,i32,i32,i32,u32,u32,*const c_void);
    glTexSubImage2D(u32,i32,i32,i32,i32,i32,u32,u32,*const c_void);
    #[cfg(feature="gpu-bench")]
    glReadPixels(i32,i32,i32,i32,u32,u32,*mut c_void);
    glFinish();
}

const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

/// Only the supervised LCD trial supplies a presenter. The card must be
/// a duplicate of its DRM file description so GEM handles are shared.
pub trait Presenter {
    fn present(&mut self, handle: u32, pitch: u32) -> Result<()>;
    fn restore(&mut self) -> Result<()>;
}
pub type Target = (File, Box<dyn Presenter>);

pub struct Context {
    presenter: Option<Box<dyn Presenter>>,
    front: Handle,
    pending: Handle,
    gl: Api,
    _card: File,
    gbm: Handle,
    display: Handle,
    config: Handle,
    context: Handle,
    surface: Handle,
    window: Handle,
    size: [i32; 2],
}

impl Context {
    pub fn new(direct: bool, target: Option<Target>) -> Result<Self> {
        let (card, presenter) = match target {
            Some((card, p)) if direct => (card, Some(p)),
            Some(_) => return Err("LCD requires a GBM surface".into()),
            None => (
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open("/dev/dri/card0")?,
                None,
            ),
        };
        unsafe {
            let gl = Api::load()?;
            let gbm = (gl.gbm_create_device)(card.as_raw_fd());
            if gbm.is_null() {
                return Err("gbm_create_device failed".into());
            }
            let display = (gl.eglGetDisplay)(gbm);
            let mut state = Self {
                gl,
                _card: card,
                presenter,
                front: null_mut(),
                pending: null_mut(),
                gbm,
                display,
                config: null_mut(),
                context: null_mut(),
                surface: null_mut(),
                window: null_mut(),
                size: [0, 0],
            };
            let gl = &state.gl;
            if (gl.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return Err(state.error("initialize"));
            }
            // EGL_WINDOW_BIT + XRGB for private GBM buffers, or EGL_PBUFFER_BIT
            // + RGBA for layers whose alpha must survive readback.
            let (kind, alpha) = if direct { (4, 0) } else { (1, 8) };
            let attrs = [
                0x3033, kind, 0x3040, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, alpha, 0x3038,
            ];
            let mut count = 0;
            if (gl.eglChooseConfig)(display, attrs.as_ptr(), &mut state.config, 1, &mut count) == 0
                || count != 1
            {
                return Err(state.error("choose config"));
            }
            state.context = (gl.eglCreateContext)(
                display,
                state.config,
                null_mut(),
                [0x3098, 2, 0x3038].as_ptr(),
            );
            if state.context.is_null() {
                return Err(state.error("create context"));
            }
            if direct {
                // GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING.
                state.window = (gl.gbm_surface_create)(gbm, 720, 720, XRGB8888, 5);
                if state.window.is_null() {
                    return Err("GBM surface failed".into());
                }
                state.surface = (gl.eglCreateWindowSurface)(
                    display,
                    state.config,
                    state.window,
                    std::ptr::null(),
                );
                if state.surface.is_null()
                    || (gl.eglMakeCurrent)(display, state.surface, state.surface, state.context)
                        == 0
                {
                    return Err(state.error("make GBM surface current"));
                }
                state.size = [720, 720];
            } else {
                state.resize([720, 720])?;
            }
            let string = |id| -> Result<_> {
                let ptr = (state.gl.glGetString)(id);
                if ptr.is_null() {
                    return Err("glGetString failed".into());
                }
                Ok(CStr::from_ptr(ptr).to_string_lossy().into_owned())
            };
            let name = string(0x1f01)?;
            println!("renderer={name} version={}", string(0x1f02)?);
            if !name.contains("Mali") {
                return Err("unexpected renderer".into());
            }
            Ok(state)
        }
    }

    /// GLES calls for the context that [`Context::new`] made current.
    pub fn gl(&self) -> &Api {
        &self.gl
    }

    fn error(&self, action: &str) -> Box<dyn std::error::Error> {
        format!("EGL {action} failed: {:#x}", unsafe {
            (self.gl.eglGetError)()
        })
        .into()
    }
    pub fn swap(&mut self, capture: Option<&mut [Pixel]>) -> Result<()> {
        assert!(!self.window.is_null());
        unsafe {
            if !self.pending.is_null() || (self.gl.eglSwapBuffers)(self.display, self.surface) == 0
            {
                return Err(self.error("swap"));
            }
            let bo = (self.gl.gbm_surface_lock_front_buffer)(self.window);
            if bo.is_null() {
                return Err("failed to lock front buffer".into());
            }
            let stride = (self.gl.gbm_bo_get_stride)(bo);
            let format = (self.gl.gbm_bo_get_format)(bo);
            let result = if format != XRGB8888 || stride < (SIDE * 4) as u32 {
                Err("unexpected GBM format or stride".into())
            } else if let Some(presenter) = &mut self.presenter {
                // Both buffers must stay locked if a flip times out.
                self.pending = bo;
                presenter.present((self.gl.gbm_bo_get_handle)(bo).u32_, stride)?;
                if !self.front.is_null() {
                    (self.gl.gbm_surface_release_buffer)(self.window, self.front);
                }
                self.front = bo;
                self.pending = null_mut();
                return Ok(());
            } else if let Some(frame) = capture {
                println!("gbm=XRGB8888 stride={stride}");
                // The device owns this descriptor and outlives the copy.
                let fd = BorrowedFd::borrow_raw((self.gl.gbm_device_get_fd)(self.gbm));
                let handle = (self.gl.gbm_bo_get_handle)(bo).u32_;
                copy_front(fd, handle, stride as usize, frame)
            } else {
                Ok(())
            };
            (self.gl.gbm_surface_release_buffer)(self.window, bo);
            result
        }
    }

    pub fn resize(&mut self, size: [i32; 2]) -> Result<()> {
        if self.size == size {
            return Ok(());
        }
        unsafe {
            assert!(self.window.is_null());
            let attrs = [0x3057, size[0], 0x3056, size[1], 0x3038];
            let next = (self.gl.eglCreatePbufferSurface)(self.display, self.config, attrs.as_ptr());
            if next.is_null() {
                return Err(self.error("create pbuffer"));
            }
            if (self.gl.eglMakeCurrent)(self.display, next, next, self.context) == 0 {
                let e = self.error("make current");
                (self.gl.eglDestroySurface)(self.display, next);
                return Err(e);
            }
            if !self.surface.is_null() {
                (self.gl.eglDestroySurface)(self.display, self.surface);
            }
            self.surface = next;
            self.size = size;
        }
        Ok(())
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            if let Some(mut presenter) = self.presenter.take() {
                if let Err(e) = presenter.restore() {
                    // Do not return an active buffer for reuse. End the trial
                    // without reusing a buffer still owned by the display controller.
                    air_journal::report!("LCD restore failed: {e}");
                    std::process::exit(1);
                }
                for bo in [self.front, self.pending] {
                    if !bo.is_null() {
                        (self.gl.gbm_surface_release_buffer)(self.window, bo);
                    }
                }
            }
            if !self.context.is_null() {
                (self.gl.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
                if !self.surface.is_null() {
                    (self.gl.eglDestroySurface)(self.display, self.surface);
                }
                (self.gl.eglDestroyContext)(self.display, self.context);
            }
            if !self.window.is_null() {
                (self.gl.gbm_surface_destroy)(self.window);
            }
            (self.gl.eglTerminate)(self.display);
            (self.gl.gbm_device_destroy)(self.gbm);
        }
    }
}

// Read only our own locked buffer, once after timing. This driver does not
// support mmap on the exported dma-buf fd. Use its DRM device and GEM handle.
pub(super) fn copy_front(
    fd: BorrowedFd<'_>,
    handle: u32,
    stride: usize,
    frame: &mut [Pixel],
) -> Result<()> {
    #[repr(C)]
    struct MapDumb {
        handle: u32,
        pad: u32,
        offset: u64,
    }
    let mut map = MapDumb {
        handle,
        pad: 0,
        offset: 0,
    };
    if stride < SIDE * size_of::<Pixel>() {
        return Err("invalid pitch".into());
    }
    let len = stride.checked_mul(SIDE).ok_or("invalid pitch")?;
    assert_eq!(frame.len(), SIDE * SIDE);
    // SAFETY: DRM_IOCTL_MODE_MAP_DUMB takes a drm_mode_map_dumb. The BO is
    // locked until after the last row is copied and the mapping is released.
    // Each row fits its stride, so every read stays inside the mapping.
    unsafe {
        if libc::ioctl(fd.as_raw_fd(), 0xc01064b3_u32 as _, &mut map) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let ptr = libc::mmap64(
            null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd.as_raw_fd(),
            map.offset.try_into()?,
        );
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().into());
        }
        for (y, row) in frame.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
            std::ptr::copy_nonoverlapping(
                ptr.cast::<u8>().add(y * stride).cast::<Pixel>(),
                row.as_mut_ptr(),
                SIDE,
            );
        }
        libc::munmap(ptr, len);
    }
    for p in frame {
        p[3] = 255;
    }
    Ok(())
}

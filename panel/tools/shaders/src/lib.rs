//! The CGS1 computes shaders on its Mali through OpenGL ES 2.0. The simulator
//! draws on the CPU, so it asks the OpenGL of the Mac for the same pictures
//! and reads them back. Only a Mac has this.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::Gl;

/// Elsewhere the page says that the shader does not run.
#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct Gl;

#[cfg(not(target_os = "macos"))]
impl air_display::ui::gpu::Shaders for Gl {
    fn render(
        &mut self,
        _: &air_display::ui::gpu::ShaderJob<'_>,
    ) -> air_display::Result<egui::ColorImage> {
        Err("the simulator runs shaders on a Mac only".into())
    }
}

//! An [`App`] with a renderer of its own, for tests, previews and examples.
//! The panel keeps the two apart and passes the state to every frame.
use super::*;

pub struct Preview {
    pub app: App,
    pub egui: Egui,
}

impl Preview {
    pub fn new() -> Result<Self> {
        Ok(Egui::new()?.into())
    }

    /// See [`Egui::with_gpu`].
    pub fn with_gpu(mut self, driver: impl gpu::Backend + 'static) -> Self {
        self.egui = self.egui.with_gpu(driver);
        self
    }

    /// See [`Egui::with_shaders`].
    pub fn with_shaders(mut self, shaders: impl gpu::Shaders + 'static) -> Self {
        self.egui = self.egui.with_shaders(shaders);
        self
    }

    pub fn render(&mut self, pixels: &mut [Pixel]) -> Result<()> {
        self.egui.render(&mut self.app, pixels)
    }
}

impl From<Egui> for Preview {
    fn from(egui: Egui) -> Self {
        Self {
            app: egui.new_app(),
            egui,
        }
    }
}

//! What the open add-on drew and the touches it has yet to receive. The
//! process itself is in `services::addon`.
use crate::touch::Pointer;
use air_addon::wire::{Frame, Mesh, Texture, Touch};

/// More than a second of touches nobody has taken.
const MAX_TOUCHES: usize = 128;

#[derive(Default)]
pub struct Addon {
    /// The title of its page.
    pub name: String,
    /// Why there is nothing to show.
    pub error: Option<String>,
    pub(crate) touches: Vec<Touch>,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) textures: Vec<Texture>,
    pub(crate) freed: Vec<u64>,
    /// The textures of an earlier run are gone.
    pub(crate) restarted: bool,
}

impl Addon {
    pub(crate) fn touch(&mut self, event: Pointer) {
        let touch = match event {
            Pointer::Down(p) => Touch::Down(p.x, p.y),
            Pointer::Move(p) => Touch::Move(p.x, p.y),
            Pointer::Up(p) => Touch::Up(p.x, p.y),
            Pointer::Cancel => Touch::Cancel,
        };
        if self.touches.len() < MAX_TOUCHES {
            self.touches.push(touch);
        }
    }

    /// Textures queue up until the next frame of the panel draws them.
    pub(crate) fn receive(&mut self, frame: Frame) {
        self.textures.extend(frame.textures);
        self.freed.extend(frame.freed);
        self.meshes = frame.meshes;
    }

    /// Forget the run, keeping the name.
    pub(crate) fn restart(&mut self) {
        *self = Self {
            name: std::mem::take(&mut self.name),
            restarted: true,
            ..Default::default()
        };
    }
}

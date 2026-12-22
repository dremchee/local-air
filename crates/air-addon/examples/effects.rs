//! Shaders in files of their own: a plasma and a fire, on screens and as the
//! screensaver.
use air_addon::{Addon, Area, Canvas, Data, Manifest, Shader};
use std::time::Duration;

struct Effects {
    plasma: Shader,
    fire: Shader,
}

impl Effects {
    fn draw(canvas: &mut Canvas<'_>, shader: &Shader, area: Area) {
        // Wrapped, so that the numbers stay precise in the shader.
        let t = (canvas.now().as_millis() % 600_000) as f32 / 1000.;
        canvas.shader(shader, area, [t, 0., 0., 0.]);
        canvas.repaint_after(Duration::from_millis(33));
    }
}

impl Addon for Effects {
    fn manifest(&self) -> Manifest {
        Manifest {
            name: "Effects".into(),
            screens: vec!["Plasma".into(), "Fire".into()],
            saver: true,
            ..Default::default()
        }
    }

    fn screen(&mut self, screen: usize, canvas: &mut Canvas<'_>, _: &Data) {
        let shader = if screen == 0 {
            &self.plasma
        } else {
            &self.fire
        };
        Self::draw(canvas, shader, Area::page());
    }

    fn saver(&mut self, canvas: &mut Canvas<'_>, _: &Data) {
        Self::draw(canvas, &self.fire, Area::new(0., 0., 720., 720.));
    }
}

fn main() -> std::io::Result<()> {
    air_addon::run(Effects {
        plasma: Shader::new(include_str!("effects/plasma.frag")),
        // The noise is too heavy for every point of the display.
        fire: Shader::new(include_str!("effects/fire.frag")).at_most(360),
    })
}

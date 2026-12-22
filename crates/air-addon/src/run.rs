//! The side of the add-on: one list of drawings for every input of the panel.
use crate::{wire, Addon, Canvas};
use std::io;

/// Draws `addon` until the panel closes the pipe.
pub fn run(addon: impl Addon) -> io::Result<()> {
    let manifest = addon.manifest();
    let mut screen = Screen { addon, down: None };
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    wire::hello(&mut output, &manifest)?;
    loop {
        let next = match wire::Input::read(&mut input) {
            Ok(next) => next,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        screen.frame(next).write(&mut output)?;
    }
}

struct Screen<A> {
    addon: A,
    /// Where the finger that may still tap went down.
    down: Option<[f32; 2]>,
}

impl<A: Addon> Screen<A> {
    fn frame(&mut self, input: wire::Input) -> wire::Frame {
        let mut canvas = Canvas::new(input.now_ms, input.touches, &mut self.down);
        match input.view {
            wire::View::Hidden => self.down = None,
            wire::View::Screen(i) => self.addon.screen(i as usize, &mut canvas, &input.data),
            wire::View::Saver => self.addon.saver(&mut canvas, &input.data),
            wire::View::Home => self.addon.home(&mut canvas, &input.data),
        }
        // A tap may change what was listed before the button that took it.
        if canvas.tap().is_some() {
            canvas.repaint_ms = 0;
        }
        wire::Frame {
            repaint_ms: canvas.repaint_ms,
            draws: canvas.draws,
        }
    }
}

//! The side of the add-on: one list of drawings for every input of the panel.
use crate::{wire, Addon, Canvas, Finger};
use std::io;

/// Draws `addon` until the panel closes the pipe.
pub fn run(addon: impl Addon) -> io::Result<()> {
    let manifest = addon.manifest();
    let mut screen = Screen { addon, held: None };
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
    /// The finger that is down.
    held: Option<Finger>,
}

impl<A: Addon> Screen<A> {
    fn frame(&mut self, input: wire::Input) -> wire::Frame {
        let lifted = input
            .touches
            .iter()
            .any(|t| matches!(t, wire::Touch::Up(..)));
        let mut canvas = Canvas::new(input.now_ms, input.touches, &mut self.held);
        match input.view {
            wire::View::Hidden => self.held = None,
            wire::View::Screen(i) => self.addon.screen(i as usize, &mut canvas, &input.data),
            wire::View::Saver => self.addon.saver(&mut canvas, &input.data),
            wire::View::Home => self.addon.home(&mut canvas, &input.data),
        }
        // A widget may change what was listed before it.
        if lifted {
            canvas.repaint_ms = 0;
        }
        wire::Frame {
            repaint_ms: canvas.repaint_ms,
            draws: canvas.draws,
        }
    }
}

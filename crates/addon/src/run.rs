//! The side of the add-on: one list of drawings for every input of the panel.
use crate::{canvas::Memory, wire, Addon, Canvas};
use std::io;

/// Draws `addon` until the panel closes the pipe.
pub fn run(addon: impl Addon) -> io::Result<()> {
    let manifest = addon.manifest();
    let mut screen = Screen {
        addon,
        memory: Memory::default(),
        home_pages: Vec::new(),
    };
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
    memory: Memory,
    home_pages: Vec<(u32, String)>,
}

impl<A: Addon> Screen<A> {
    fn frame(&mut self, input: wire::Input) -> wire::Frame {
        let lifted = input
            .touches
            .iter()
            .any(|t| matches!(t, wire::Touch::Up(..)));
        if let Some(metrics) = input.metrics {
            self.memory.metrics = metrics;
        }
        // Another screen starts at itself.
        if let wire::View::Screen(i) = input.view {
            if self.memory.screen != i as usize {
                self.memory.screen = i as usize;
                self.memory.pages.clear();
            }
        }
        // Home and Settings have independent routes. Neither is visible to
        // the screensaver, and a hidden frame must not reset either stack.
        let kept = match input.view {
            wire::View::Screen(_) => None,
            wire::View::Home => Some(std::mem::replace(
                &mut self.memory.pages,
                std::mem::take(&mut self.home_pages),
            )),
            _ => Some(std::mem::take(&mut self.memory.pages)),
        };
        let mut canvas = Canvas::new(input.now_ms, input.touches, &mut self.memory);
        // What was typed may change what was listed before it is read.
        let typed = input.text.is_some();
        canvas.typed = input.text;
        match input.view {
            wire::View::Hidden => {}
            wire::View::Screen(i) => self.addon.screen(i as usize, &mut canvas, &input.data),
            wire::View::Saver => self.addon.saver(&mut canvas, &input.data),
            wire::View::Home => self.addon.home(&mut canvas, &input.data),
        }
        if input.view == wire::View::Hidden {
            canvas.forget_finger();
        }
        // A widget may change what was listed before it.
        if lifted || typed {
            canvas.repaint_ms = 0;
        }
        let repaint_ms = canvas.repaint_ms;
        let mut draws = canvas.draws;
        if let Some((_, title)) = canvas.page {
            draws.push(wire::Draw::Page { title });
        }
        if let Some(pages) = kept {
            let current = std::mem::replace(&mut self.memory.pages, pages);
            if input.view == wire::View::Home {
                self.home_pages = current;
            }
        }
        wire::Frame { repaint_ms, draws }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire::{Data, Draw, Input, Manifest, Touch, View};

    struct Pages;

    impl Addon for Pages {
        fn manifest(&self) -> Manifest {
            Manifest::default()
        }

        fn screen(&mut self, _: usize, canvas: &mut Canvas, _: &Data) {
            if canvas.tap().is_some() {
                canvas.open(7, "Settings");
            }
        }

        fn home(&mut self, canvas: &mut Canvas, _: &Data) {
            if canvas.tap().is_some() {
                let route = canvas.route() + 1;
                canvas.open(route, &route.to_string());
            }
        }
    }

    #[test]
    fn home_back_pops_one_page_and_preserves_settings() {
        let mut screen = Screen {
            addon: Pages,
            memory: Memory::default(),
            home_pages: Vec::new(),
        };
        let mut title = |view, touches| {
            screen
                .frame(Input {
                    view,
                    touches,
                    ..Default::default()
                })
                .draws
                .into_iter()
                .find_map(|draw| match draw {
                    Draw::Page { title } => Some(title),
                    _ => None,
                })
        };
        let tap = || vec![Touch::Down(100., 200.), Touch::Up(100., 200.)];
        assert_eq!(title(View::Screen(0), tap()), None);
        assert_eq!(title(View::Home, tap()), None);
        assert_eq!(title(View::Home, tap()).as_deref(), Some("1"));
        assert_eq!(title(View::Saver, vec![]), None);
        assert_eq!(title(View::Hidden, vec![]), None);
        assert_eq!(title(View::Home, vec![]).as_deref(), Some("2"));
        assert_eq!(title(View::Home, vec![Touch::Back]).as_deref(), Some("1"));
        assert_eq!(title(View::Screen(0), vec![]).as_deref(), Some("Settings"));
        assert_eq!(title(View::Home, vec![Touch::Back]), None);
    }
}

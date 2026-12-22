//! A one-line text field: its text, the caret, the selection and how far a
//! long value has moved. A tap places the caret, a second one selects the
//! word, a third one everything, and a drag selects a range. The on-screen
//! keyboard edits the text.
//!
//! This file names no egui types. Painting is in `paint` and measures where
//! each character is, which touches then use.
mod paint;

use crate::geometry::{Area, Point};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    time::Duration,
};

/// Touches here belong to the field.
pub const AREA: Area = Area::new(150., 125., 420., 85.);
/// The part of the field that shows text.
const TEXT: Area = Area::new(160., 140., 400., 55.);
/// A finger that moves this far selects instead of tapping.
const DRAG: f32 = 20.;
/// The longest pause between the taps of a double tap, and how far apart
/// they may land.
const DOUBLE: Duration = Duration::from_millis(400);
const NEAR: f32 = 30.;

/// The longest text a field accepts.
#[derive(Clone, Copy)]
pub enum Limit {
    Bytes(usize),
    Chars(usize),
}

impl From<usize> for Limit {
    fn from(bytes: usize) -> Self {
        Self::Bytes(bytes)
    }
}

#[derive(Default)]
pub struct Field {
    /// Overwritten when it is dropped, because it may hold a password.
    text: Vec<u8>,
    /// UTF-8 boundaries. The selection is what lies between them.
    caret: usize,
    anchor: usize,
    touch: Option<Touch>,
    tapped: Option<Tapped>,
    /// Where the characters begin, from the last frame. Geometry only, never
    /// a second copy of the text.
    stops: RefCell<Vec<(usize, f32)>>,
    offset: Cell<f32>,
}

/// The finger on the field.
#[derive(Clone, Copy)]
struct Touch {
    start: Point,
    index: usize,
    selecting: bool,
}

/// The last tap and how many came in a row.
#[derive(Clone, Copy)]
struct Tapped {
    at: Point,
    time: Duration,
    /// How far the text had moved. Taps on the edge of a long value step
    /// along it and are not a double tap.
    offset: f32,
    count: u8,
}

impl Drop for Field {
    fn drop(&mut self) {
        self.text.fill(0);
    }
}

impl Field {
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.text).unwrap_or_default()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The selected bytes, empty with only a caret.
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Move the text out and leave the field empty.
    pub fn take(&mut self) -> String {
        let text = std::mem::take(&mut self.text);
        *self = Self::default();
        String::from_utf8(text).unwrap_or_default()
    }

    /// Put `c` in place of the selection or at the caret. `false` when the
    /// text would grow past the limit; nothing changes then.
    pub fn insert(&mut self, c: char, limit: impl Into<Limit>) -> bool {
        let selected = self.selection();
        let size = c.len_utf8();
        let (length, limit, room) = match limit.into() {
            Limit::Bytes(limit) => (self.text.len() - selected.len() + size, limit, limit),
            Limit::Chars(limit) => {
                let text = self.text();
                let kept = text.chars().count() - text[selected.clone()].chars().count();
                (kept + 1, limit, limit * 4)
            }
        };
        if c.is_control() || length > limit {
            return false;
        }
        // Room for every edit, so that no copy of a password stays behind.
        if self.text.capacity() < room {
            let mut text = Vec::with_capacity(room);
            text.extend_from_slice(&self.text);
            self.text.fill(0);
            self.text = text;
        }
        self.remove(selected);
        let length = self.text.len();
        let next = self.caret + size;
        self.text.resize(length + size, 0);
        self.text.copy_within(self.caret..length, next);
        c.encode_utf8(&mut self.text[self.caret..next]);
        self.place(next);
        true
    }

    /// Delete the selection or the character before the caret.
    pub fn delete(&mut self) {
        let mut range = self.selection();
        if range.is_empty() {
            let before = self.text()[..self.caret].char_indices().next_back();
            range.start = before.map_or(range.start, |(index, _)| index);
        }
        self.remove(range);
    }

    fn remove(&mut self, range: Range<usize>) {
        let length = self.text.len() - range.len();
        self.text.copy_within(range.end.., range.start);
        self.text[length..].fill(0);
        self.text.truncate(length);
        self.place(range.start);
    }

    /// The text changed: the places of its characters are measured again.
    fn place(&mut self, caret: usize) {
        self.caret = caret;
        self.anchor = caret;
        self.tapped = None;
        self.stops.get_mut().clear();
    }

    /// Where the last frame painted the caret position before byte `index`.
    pub fn place_of(&self, index: usize) -> Option<f32> {
        let stops = self.stops.borrow();
        let stop = stops.iter().find(|stop| stop.0 == index);
        stop.map(|stop| stop.1)
    }

    /// The boundary nearest to `x`. A finger beyond the field stays on its
    /// edge, so a long value moves on a step at a time.
    fn index_at(&self, x: f32) -> Option<usize> {
        let x = x.clamp(TEXT.min.x, TEXT.max.x);
        let stops = self.stops.borrow();
        let near = stops
            .iter()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()));
        near.map(|stop| stop.0)
    }

    pub fn press(&mut self, at: Point) {
        self.touch = self
            .index_at(at.x)
            .filter(|_| at.inside(AREA))
            .map(|index| Touch {
                start: at,
                index,
                selecting: false,
            });
    }

    /// Whether the selection changed.
    pub fn drag(&mut self, to: Point) -> bool {
        let Some(touch) = &mut self.touch else {
            return false;
        };
        touch.selecting |= (to.x - touch.start.x).abs() >= DRAG;
        if !touch.selecting {
            return false;
        }
        let anchor = touch.index;
        self.tapped = None;
        let caret = self.index_at(to.x).unwrap_or(self.caret);
        let before = (
            std::mem::replace(&mut self.anchor, anchor),
            std::mem::replace(&mut self.caret, caret),
        );
        before != (anchor, caret)
    }

    /// The finger left. `masked` text gives away no word boundaries: a double
    /// tap selects all of it. Whether the field took the touch.
    pub fn release(&mut self, at: Point, now: Duration, masked: bool) -> bool {
        self.drag(at);
        let Some(touch) = self.touch.take() else {
            return false;
        };
        if touch.selecting || !at.inside(AREA) {
            return true;
        }
        let count = match self.tapped {
            // Input without a clock never makes a double tap.
            Some(last)
                if !now.is_zero()
                    && now.saturating_sub(last.time) <= DOUBLE
                    && (at - last.at).length() <= NEAR
                    && self.offset.get() == last.offset =>
            {
                last.count % 3 + 1
            }
            _ => 1,
        };
        self.tapped = Some(Tapped {
            at,
            time: now,
            offset: self.offset.get(),
            count,
        });
        let index = self.index_at(at.x).unwrap_or(self.caret);
        let range = match count {
            1 => index..index,
            2 if !masked => self.word(index),
            _ => 0..self.text.len(),
        };
        self.anchor = range.start;
        self.caret = range.end;
        true
    }

    /// Forget the finger on the glass. The last tap still counts towards a
    /// double tap.
    pub fn cancel(&mut self) {
        self.touch = None;
    }

    /// The run of letters and digits at a boundary, or the run of other
    /// characters when there is none.
    fn word(&self, at: usize) -> Range<usize> {
        let text = self.text();
        let (before, after) = text.split_at(at);
        let letter = |c: &char| c.is_alphanumeric();
        let in_word = before.chars().next_back().is_some_and(|c| letter(&c))
            || after.chars().next().is_some_and(|c| letter(&c));
        let size = |c: char| c.len_utf8();
        let run = |c: &char| letter(c) == in_word;
        let left: usize = before.chars().rev().take_while(run).map(size).sum();
        let right: usize = after.chars().take_while(run).map(size).sum();
        at - left..at + right
    }
}

#[cfg(test)]
mod tests;

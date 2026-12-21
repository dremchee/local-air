//! Motion of list rows that appear, leave or change places. The list itself
//! has no memory: the page reports a change once, with the list before and
//! after it, and `Rows` remembers what is still moving.
use super::{Line, List};
use crate::{geometry::Area, motion::Spring};
use std::time::Duration;

#[derive(Clone, Debug)]
struct Row {
    key: &'static str,
    /// The distance from the place the list gives the row.
    shift: Spring,
    alpha: Spring,
    /// A row that is no longer in the list, painted until it fades out.
    left: Option<(Line<'static>, Area)>,
}

impl Row {
    fn moving(&self, now: Duration) -> bool {
        self.shift.moving(now) || self.alpha.moving(now)
    }
}

/// Rows on their way to the places of the current list. Only rows with a key
/// take part. Taps use the final places from the start.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    rows: Vec<Row>,
}

impl Rows {
    /// The list turned from `before` into `after`. Rows with the same key
    /// slide, new rows fade in and missing rows fade out in place.
    pub fn change<A>(
        &mut self,
        before: &List<'static, A>,
        after: &List<'static, A>,
        now: Duration,
    ) {
        let mut old = std::mem::take(&mut self.rows);
        old.retain(|row| row.moving(now));
        let mut take = |key| {
            let index = old.iter().position(|row| row.key == key)?;
            Some(old.swap_remove(index))
        };
        for (index, item) in after.items.iter().enumerate() {
            let Some(key) = item.key else { continue };
            let known = take(key);
            // A row that comes back continues from where it was fading out.
            let from = match &known {
                Some(Row {
                    left: Some((_, rect)),
                    ..
                }) => Some(*rect),
                _ => before.find(key).map(|i| before.row(i)),
            };
            let alpha = Spring::at(if from.is_some() { 1. } else { 0. });
            let (shift, alpha) =
                known.map_or((Spring::pixels(0.), alpha), |row| (row.shift, row.alpha));
            let by = from.map_or(0., |rect| rect.min.y - after.row(index).min.y);
            self.rows.push(Row {
                key,
                shift: shift.displaced(by, now),
                alpha: alpha.retarget(1., now),
                left: None,
            });
        }
        for (index, item) in before.items.iter().enumerate() {
            let Some(key) = item.key.filter(|key| after.find(key).is_none()) else {
                continue;
            };
            let (shift, alpha) = take(key).map_or((Spring::pixels(0.), Spring::at(1.)), |row| {
                (row.shift, row.alpha)
            });
            self.rows.push(Row {
                key,
                shift,
                alpha: alpha.retarget(0., now),
                left: Some((item.line.clone(), before.row(index))),
            });
        }
        // Rows that left in an earlier change are still fading.
        self.rows
            .extend(old.into_iter().filter(|row| row.left.is_some()));
        self.rows.retain(|row| row.moving(now));
    }

    pub fn moving(&self, now: Duration) -> bool {
        self.rows.iter().any(|row| row.moving(now))
    }

    /// How far the rows that left have cleared their places, from 0 to 1.
    /// Content that a page draws below the list can fade in with it.
    pub fn cleared(&self, now: Duration) -> f32 {
        let left = self.rows.iter().filter(|row| row.left.is_some());
        1. - left.fold(0., |most, row| row.alpha.position(now).max(most))
    }

    /// The rows that left, where they are now and how opaque.
    pub(super) fn left(&self, now: Duration) -> impl Iterator<Item = (&Line<'static>, Area, f32)> {
        self.rows.iter().filter_map(move |row| {
            let (line, place) = row.left.as_ref()?;
            let area = place.lowered(row.shift.position(now).round());
            Some((line, area, row.alpha.position(now)))
        })
    }

    /// The shift in whole pixels and the opacity of a row in the list.
    pub(super) fn place(&self, key: Option<&str>, now: Duration) -> (f32, f32) {
        self.rows
            .iter()
            .find(|row| row.left.is_none() && Some(row.key) == key)
            .map_or((0., 1.), |row| {
                (row.shift.position(now).round(), row.alpha.position(now))
            })
    }
}

impl<A> List<'_, A> {
    fn find(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key == Some(key))
    }
}

#[cfg(test)]
mod tests;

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
    left: Option<Left>,
}

/// A row that is no longer in the list, painted until it is out of sight.
#[derive(Clone, Debug)]
pub(super) struct Left {
    pub line: Line<'static>,
    /// Its place in the list it was in.
    place: Area,
    /// The bottom of the row it slides under. A row without one fades out.
    pub edge: Option<f32>,
}

impl Row {
    /// A row that leaves is gone halfway, and only then a new one shows, so
    /// two texts never mix in one place.
    fn opacity(&self, now: Duration) -> f32 {
        (2. * self.alpha.position(now) - 1.).max(0.)
    }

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
    /// slide, new rows fade in and missing rows fade out in place. Rows that
    /// belong `under` another row stay opaque and slide out from it and back.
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
                    left: Some(left), ..
                }) => Some(left.place),
                _ => before
                    .find(key)
                    .or_else(|| before.find(item.under?))
                    .map(|i| before.row(i)),
            };
            let alpha = Spring::at(if from.is_some() { 1. } else { 0. });
            let (shift, alpha) =
                known.map_or((Spring::pixels(0.), alpha), |row| (row.shift, row.alpha));
            let by = from.map_or(0., |rect| rect.min.y - after.row(index).min.y);
            self.rows.push(Row {
                key,
                shift: shift.retarget(0., now).displaced(by, now),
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
            let place = before.row(index);
            let cover = item.under.and_then(|key| after.find(key));
            let cover = cover.map(|index| after.row(index));
            self.rows.push(Row {
                key,
                shift: shift.retarget(cover.map_or(0., |c| c.min.y - place.min.y), now),
                alpha: alpha.retarget(if cover.is_some() { 1. } else { 0. }, now),
                left: Some(Left {
                    line: item.line.clone(),
                    place,
                    edge: cover.map(|c| c.max.y),
                }),
            });
        }
        // Rows that left in an earlier change are still on their way.
        self.rows
            .extend(old.into_iter().filter(|row| row.left.is_some()));
        self.rows.retain(|row| row.moving(now));
    }

    pub fn moving(&self, now: Duration) -> bool {
        self.rows.iter().any(|row| row.moving(now))
    }

    /// The rows that left, where they are now and how opaque.
    pub(super) fn left(&self, now: Duration) -> impl Iterator<Item = (&Left, Area, f32)> {
        self.rows.iter().filter_map(move |row| {
            let left = row.left.as_ref()?;
            let area = left.place.lowered(row.shift.position(now).round());
            Some((left, area, row.opacity(now)))
        })
    }

    /// The shift in whole pixels and the opacity of a row in the list.
    pub(super) fn place(&self, key: Option<&str>, now: Duration) -> (f32, f32) {
        self.rows
            .iter()
            .find(|row| row.left.is_none() && Some(row.key) == key)
            .map_or((0., 1.), |row| {
                (row.shift.position(now).round(), row.opacity(now))
            })
    }
}

impl<A> List<'_, A> {
    pub(super) fn find(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key == Some(key))
    }
}

#[cfg(test)]
mod tests;

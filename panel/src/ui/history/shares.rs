//! Per-day display grades, ordered from the highest reading to the lowest.
use super::{Range, Series};
use crate::ui::quality;
use air_offsets::bands::Counts;
use egui::Color32;
use serde::Deserialize;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Month {
    standard: Option<Box<[Counts; 30]>>,
    china: Option<Box<[Counts; 30]>>,
}

impl Month {
    pub(super) fn read(data: &Value, key: &str) -> Self {
        let read = |name: &str| Box::<[Counts; 30]>::deserialize(&data["band_counts"][name]).ok();
        Self {
            standard: read(key),
            china: if key == "pm25" { read("pm25_cn") } else { None },
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Share {
    pub color: Color32,
    pub count: usize,
}

#[derive(Default)]
pub(super) struct Shares {
    parts: [Share; 7],
    len: usize,
    pub total: usize,
}

impl Shares {
    pub fn parts(&self) -> &[Share] {
        &self.parts[..self.len]
    }

    /// Allocate the shortest bands first. A six-pixel minimum keeps even
    /// one reading visible without taking all the extra height from the
    /// last band. Restore grade order when writing the lengths.
    pub fn lengths(&self, mut pixels: usize) -> [usize; 7] {
        let mut order = [0, 1, 2, 3, 4, 5, 6];
        let order = &mut order[..self.len];
        order.sort_unstable_by_key(|&i| self.parts[i].count);
        let mut lengths = [0; 7];
        let mut remaining = self.total;
        for &i in order.iter() {
            let count = self.parts[i].count;
            let length = ((pixels * count + remaining / 2) / remaining).max(6);
            lengths[i] = length;
            pixels -= length;
            remaining -= count;
        }
        lengths
    }

    /// Round cumulative boundaries so the displayed percentages sum to 100.
    pub fn percentages(&self) -> impl Iterator<Item = (Color32, usize)> + '_ {
        let mut count = 0;
        let mut last = 0;
        self.parts().iter().map(move |part| {
            count += part.count;
            let end = (100 * count + self.total / 2) / self.total;
            let percent = end - last;
            last = end;
            (part.color, percent)
        })
    }
}

impl Series {
    pub(super) fn shares(&self, day: usize, china: bool) -> Shares {
        let key = self.metric.key().expect("verified history metric");
        let column = if key == "pm25" && china {
            &self.counts.china
        } else {
            &self.counts.standard
        };
        let (Some(column), Some(Range { min, max })) = (column, self.slots[day]) else {
            return Shares::default();
        };
        let counts = &column[day];
        let bands = quality::bands(key, china);
        let grade = |value| bands.partition_point(|b| b.0 < value);
        let total = counts.iter().map(|&v| usize::from(v)).sum();
        // Keep the min/max chart usable with legacy or inconsistent counts.
        if !(1..=112).contains(&total)
            || counts.iter().position(|&n| n > 0) != Some(grade(min))
            || counts.iter().rposition(|&n| n > 0) != Some(grade(max))
        {
            return Shares::default();
        }
        let mut result = Shares {
            total,
            ..Shares::default()
        };
        for (&count, &(_, rgb, _)) in counts.iter().zip(bands).rev() {
            if count == 0 {
                continue;
            }
            let color = quality::color(rgb);
            // Adjacent grades can use the same LCD color (e.g. tVOC).
            if result.len == 0 || result.parts[result.len - 1].color != color {
                result.parts[result.len].color = color;
                result.len += 1;
            }
            result.parts[result.len - 1].count += usize::from(count);
        }
        result
    }
}

/// Brighter reds keep the percentage and its capsule legible on charcoal.
pub(super) fn chart_color(c: Color32) -> Color32 {
    if c == quality::color(0xff0000) {
        quality::color(0xff4646)
    } else if c == quality::color(0x7e0023) {
        quality::color(0xd33370)
    } else {
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Window;
    use serde_json::json;

    fn month(key: &str, sensor: usize, min: f64, max: f64, counts: Counts) -> Series {
        let data = json!({
            "window":"30d","now_ms":86400000,"end_ms":86400000,"step_ms":86400000,"simulated":true,
            "sensors":{(key):vec![json!({"min":min,"max":max});30]},
            "band_counts":{(key):vec![counts;30], "pm25_cn":vec![[2,0,0,0,0,0,0];30]}
        });
        Series::parse(&data, Window::Month, sensor, true).unwrap()
    }

    #[test]
    fn proportions_are_measurements_not_the_distance_between_range_ends() {
        let s = month("co2", 2, 460., 1269., [7, 29, 0, 0, 0, 0, 0]);
        let shares = s.shares(29, false);
        assert_eq!(shares.total, 36);
        assert_eq!(
            shares.percentages().collect::<Vec<_>>(),
            vec![
                (quality::color(0xffd600), 81),
                (quality::color(0x00e400), 19)
            ]
        );
        let s = month("co2", 2, 460., 2500., [1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(
            s.shares(29, false)
                .percentages()
                .map(|(_, n)| n)
                .sum::<usize>(),
            100
        );
    }

    #[test]
    fn adjacent_colors_merge_and_particle_standard_can_change_after_loading() {
        let s = month("tvoc", 1, 15., 550., [1, 2, 1, 0, 0, 0, 0]);
        assert_eq!(s.shares(0, false).parts().len(), 2);
        assert_eq!(s.shares(0, false).parts()[1].count, 3);
        let s = month("pm25", 0, 5., 20., [1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(s.shares(0, false).parts().len(), 2);
        assert_eq!(s.shares(0, true).parts().len(), 1);
    }

    #[test]
    fn bad_counts_do_not_fabricate_percentages() {
        for counts in [
            [0; 7],
            [1, 0, 0, 0, 0, 0, 0],
            [1, 1, 1, 0, 0, 0, 0],
            [110, 3, 0, 0, 0, 0, 0],
        ] {
            let s = month("co2", 2, 600., 1200., counts);
            assert!(s.shares(3, false).parts().is_empty());
        }
    }
}

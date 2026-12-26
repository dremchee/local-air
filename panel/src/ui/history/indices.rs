//! Secondary readings belong to a primary card. They have their own history,
//! but never take a slot in the five-sensor carousel or its correction profile.
use crate::ui::{quality, widgets, App, Egui};
use crate::{locale::Key, Measurement};
use egui::{pos2, Align2, Color32, FontId, Painter};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Index {
    Poa,
    Pmv,
}

impl From<air_sensors::Index> for Index {
    fn from(index: air_sensors::Index) -> Self {
        match index {
            air_sensors::Index::Poa => Self::Poa,
            air_sensors::Index::Pmv => Self::Pmv,
        }
    }
}

impl From<Index> for air_sensors::Index {
    fn from(index: Index) -> Self {
        match index {
            Index::Poa => Self::Poa,
            Index::Pmv => Self::Pmv,
        }
    }
}

impl Index {
    /// The index shown with the card at this position, if any.
    pub fn for_card(card: usize) -> Option<Self> {
        crate::SENSORS.get(card)?.index().map(Self::from)
    }

    pub fn key(self) -> &'static str {
        air_sensors::Index::from(self).key()
    }

    pub(super) fn label(self) -> Key {
        match self {
            Self::Poa => Key::Poa,
            Self::Pmv => Key::Pmv,
        }
    }

    // Daily bounds can be serialized as floats, but both indices are integral.
    pub(super) fn number(self, value: &Value) -> Option<f64> {
        self.valid_number(value.as_f64()?)
    }

    fn valid_number(self, n: f64) -> Option<f64> {
        let valid = match self {
            Self::Poa => (0.0..=100.0).contains(&n),
            Self::Pmv => (-128.0..=127.0).contains(&n),
        };
        (valid && n.fract() == 0.).then_some(n)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Indices {
    poa: Option<f64>,
    pmv: Option<f64>,
}

impl Indices {
    pub fn read(
        data: &air_sensors::state::StationState,
        sensors: &[Measurement; 5],
    ) -> Option<Self> {
        // Old collectors lack this object. Don't offer a dead link in that case.
        let indices = data.indices?;
        let fresh = |i: usize| sensors[i].value.is_some();
        Some(Self {
            poa: indices
                .poa
                .and_then(|n| Index::Poa.valid_number(n))
                .filter(|_| fresh(2)),
            pmv: indices
                .pmv
                .and_then(|n| Index::Pmv.valid_number(n))
                .filter(|_| fresh(3) && fresh(4)),
        })
    }

    pub fn get(self, index: Index) -> Option<f64> {
        match index {
            Index::Poa => self.poa,
            Index::Pmv => self.pmv,
        }
    }
}

impl Index {
    pub(super) fn display(self, n: Option<f64>) -> (String, Color32) {
        match n {
            Some(n) => (format!("{n:.0}"), quality::grade(self.key(), n, false).0),
            None => ("--".to_owned(), Color32::GRAY),
        }
    }
}

impl Egui {
    pub(in crate::ui) fn secondary_reading(
        &self,
        app: &App,
        p: &Painter,
        x: f32,
        index: Index,
        value: Option<f64>,
    ) {
        let locale = app.screen.prefs.locale;
        let (number, color) = index.display(value);
        let right = x + 635.;
        let dy = app.screen.prefs.cards_shift();
        let label = locale.text(index.label());
        let font = FontId::proportional(air_ui::text::LABEL);
        let width = p
            .layout_no_wrap(number.clone(), font.clone(), color)
            .size()
            .x;
        let size = widgets::fit_font(p, label, 30., 115. - width);
        p.text(
            pos2(right - width - 10., 293. + dy),
            Align2::RIGHT_CENTER,
            label,
            size,
            Color32::WHITE,
        );
        p.text(
            pos2(right, 293. + dy),
            Align2::RIGHT_CENTER,
            number,
            font,
            color,
        );
        let mut arrow = p.clone();
        arrow.multiply_opacity(0.5);
        self.image(&arrow, "enter", x + 645., 280. + dy);
    }
}

#[cfg(test)]
mod tests;

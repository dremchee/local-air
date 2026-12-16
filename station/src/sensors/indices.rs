//! Derived indices for CGS1 firmware 4.1.8_0287. Neither is a sensor channel.
//! Use compensated readings before the user's display offsets. See MATRIX.md.

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Indices {
    pub pmv: Option<i8>,
    pub poa: Option<u8>,
}

impl Indices {
    /// One cycle or quarter. CO₂ is independent of the paired SHT3x readings.
    pub(crate) fn from_sample(
        co2: Option<f32>,
        temperature: Option<f32>,
        humidity: Option<f32>,
    ) -> Self {
        Self {
            pmv: temperature.zip(humidity).and_then(|(t, h)| pmv(t, h)),
            poa: co2.and_then(poa),
        }
    }
}

/// POA in percent from a valid unadjusted S8 reading, in ppm.
pub fn poa(ppm: f32) -> Option<u8> {
    if !ppm.is_finite() || ppm <= 0. || ppm > i16::MAX as f32 {
        return None;
    }
    let percent = (f64::from(ppm).mul_add(-0.000204, 1.0054) * 100.) as f32;
    Some(percent.round().clamp(0., 100.) as u8)
}

/// Firmware PMV (dimensionless), using T and RH from the same SHT3x sample.
/// The device rounds both inputs to tenths before entering this calculation.
/// Keep the original f32/f64 boundaries and fused operations near rounding edges.
pub fn pmv(celsius: f32, humidity: f32) -> Option<i8> {
    if !(-20.0..=50.0).contains(&celsius) || !(0.0..=100.0).contains(&humidity) {
        return None;
    }
    let vapor =
        (f64::from(humidity * 10.) * (16.6536 - 4030.183 / f64::from(celsius + 235.)).exp()) as f32;
    let air = celsius + 273.;
    let fourth = |x: f32| f64::from(x).powi(4);
    let air4 = fourth(air / 100.);
    let mut x = (f64::from(air) + (35.5 - f64::from(celsius)) / 0.8748687540367246) as f32 / 100.;
    const RADIATION: f64 = 0.705854594707489;
    let base = air4.mul_add(RADIATION, 306.9089799957275) as f32;
    let coefficient = air * 0.178_246_11;
    // Solve for clothing surface temperature in hundreds of kelvins. Bound
    // iteration so an unexpected input cannot stall the measurement loop.
    for _ in 0..128 {
        let prior = x;
        let delta = prior.mul_add(100., -air).abs();
        let convection = ((f64::from(delta).powf(0.25) * 2.38) as f32).max(3.826_356);
        let numerator =
            (-fourth(prior)).mul_add(RADIATION, f64::from(coefficient.mul_add(convection, base)));
        x = (numerator / f64::from(convection.mul_add(17.824_612, 100.))) as f32;
        if f64::from((x - prior).abs()) <= 0.0001 {
            let balance = 63.965
                - ((5285.884648933411 - f64::from(vapor)) * 0.0030499999999999998) as f32
                - 2.4423
                - (f64::from(5867. - vapor) * 0.001087405002593994) as f32
                - (f64::from(34. - celsius) * 0.08955100021362304) as f32
                - ((fourth(x) - air4) * 4.553900771141052) as f32;
            let surface = x.mul_add(100., -273.);
            let score =
                (-1.149_975 * convection).mul_add(surface - celsius, balance) * 0.058_295_306;
            return Some(score.round() as i8);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poa_limits_and_qt_rounding() {
        for (ppm, percent) in [
            (1., 100),
            (100., 99),
            (400., 92),
            (934., 81),
            (1000., 80),
            (2600., 48),
            (5000., 0),
            (9999., 0),
        ] {
            assert_eq!(poa(ppm), Some(percent));
        }
    }

    #[test]
    fn pmv_is_signed_and_not_clipped_to_a_display_band() {
        for (t, expected) in [(0., -5), (15., -2), (20., -1), (25., 1), (30., 2), (40., 5)] {
            assert_eq!(pmv(t, 50.), Some(expected), "T={t}");
        }
    }

    #[test]
    fn humidity_moves_pmv_across_both_rounding_boundaries() {
        assert_eq!(pmv(25., 32.7), Some(0));
        assert_eq!(pmv(25., 32.8), Some(1));
        assert_eq!(pmv(21., 23.4), Some(-1));
        assert_eq!(pmv(21., 23.5), Some(0));
    }

    #[test]
    fn solver_converges_over_the_compensated_range() {
        // Only temperature enters the iteration. Exercise every possible
        // temperature in tenths, including both humidity extremes.
        for t in -200..=500 {
            let t = t as f32 / 10.;
            for rh in [0., 100.] {
                assert!(pmv(t, rh).is_some(), "T={t} RH={rh}");
            }
        }
    }

    #[test]
    fn reject_invalid_inputs_instead_of_reporting_comfort() {
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -99., 99999.] {
            assert_eq!(poa(x), None);
            assert_eq!(pmv(x, 50.), None);
            assert_eq!(pmv(20., x), None);
        }
        assert_eq!(poa(0.), None);
        assert_eq!(pmv(24., 100.1), None);
        assert_eq!(pmv(50.1, 50.), None);
    }
}

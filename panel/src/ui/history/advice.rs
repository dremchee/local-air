use crate::locale::Key;

/// SnowApp History/TempRHAboutPage.qml, for valid readings in °C and % RH.
/// The QML checks TEMP twice for errors. The caller validates both sensors.
/// Its repeated temp < 20 and line2(temp) > humi branches are unreachable:
/// (790 - 400 * temp) / 13 is negative throughout [20, 26.5).
pub(super) fn advice(temp: f64, humi: f64) -> Key {
    if temp < 20.0 {
        return Key::TempRhCold;
    }
    if temp >= 28.0 {
        return Key::TempRhHot;
    }
    if humi >= 85.0 {
        return Key::TempRhVeryWet;
    }
    if temp >= 26.5 {
        return if humi < 40.0 {
            // The English string says "Wet" despite recommending a humidifier.
            Key::TempRhWarmDry
        } else if humi < 60.0 {
            Key::TempRhWarm
        } else {
            Key::TempRhWarmWet
        };
    }

    let line1 = (840.0 - 25.0 * temp) / 4.0;
    if humi >= line1 {
        if humi < 60.0 {
            Key::TempRhSuitable
        } else {
            Key::TempRhWet
        }
    } else if temp < 23.0 {
        if humi < 40.0 {
            Key::TempRhCoolDry
        } else if humi < 60.0 {
            Key::TempRhCool
        } else {
            Key::TempRhCoolWet
        }
    } else if humi < 40.0 {
        Key::TempRhSlightlyDry
    } else if temp > 24.0 {
        Key::TempRhSuitable
    } else if humi < 60.0 {
        Key::TempRhOptimal
    } else {
        Key::TempRhSlightlyWet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_temperature_takes_precedence_over_humidity() {
        assert_eq!(advice(19.99, 85.0), Key::TempRhCold);
        assert_eq!(advice(20.0, 85.0), Key::TempRhVeryWet);
        assert_eq!(advice(27.99, 85.0), Key::TempRhVeryWet);
        assert_eq!(advice(28.0, 85.0), Key::TempRhHot);
    }

    #[test]
    fn humidity_bands_and_sloping_boundary() {
        for (temp, humi, expected) in [
            (20.0, 0.0, Key::TempRhCoolDry),
            (22.99, 40.0, Key::TempRhCool),
            (22.99, 60.0, Key::TempRhCoolWet),
            (23.0, 39.99, Key::TempRhSlightlyDry),
            (23.0, 40.0, Key::TempRhOptimal),
            (23.0, 66.24, Key::TempRhSlightlyWet),
            (23.0, 66.25, Key::TempRhWet),
            (24.0, 59.99, Key::TempRhOptimal),
            (24.0, 60.0, Key::TempRhWet),
            (24.01, 40.0, Key::TempRhSuitable),
            (25.0, 53.75, Key::TempRhSuitable),
            (26.49, 0.0, Key::TempRhSlightlyDry),
            (26.5, 39.99, Key::TempRhWarmDry),
            (26.5, 40.0, Key::TempRhWarm),
            (26.5, 60.0, Key::TempRhWarmWet),
        ] {
            assert_eq!(advice(temp, humi), expected, "{temp} °C, {humi}% RH");
        }
    }
}

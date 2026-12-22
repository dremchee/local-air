//! Colors of the LCD by role. The values are the ones the panel drew before
//! the tokens existed, so moving a screen to them changes no pixels.
use egui::Color32;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn gray(level: u8) -> Color32 {
    Color32::from_gray(level)
}

/// The same value as `Color32::from_white_alpha`, which is not `const`.
const fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

// Surfaces and controls.

/// The page behind everything, also used by the GPU and page transitions.
pub const BACKGROUND: Color32 = rgb(19, 21, 22);
/// Settings rows, menu tiles, keys and secondary buttons.
pub const SURFACE: Color32 = rgb(41, 44, 46);
/// The selected item, a switch that is on and the primary action.
pub const ACCENT: Color32 = Color32::WHITE;
/// Text and icons on `ACCENT`.
pub const ON_ACCENT: Color32 = BACKGROUND;
/// A switch that is off.
pub const SWITCH_OFF: Color32 = rgb(66, 71, 74);
/// A slider track.
pub const TRACK: Color32 = rgb(64, 68, 70);
/// A slider track while the value follows the light sensor.
pub const TRACK_DISABLED: Color32 = rgb(40, 43, 45);
/// The list scroll indicator.
pub const SCROLL_THUMB: Color32 = rgb(99, 104, 106);
/// The flash of a pressed key and of a pressed selected key.
pub const KEY_FLASH: Color32 = gray(96);
pub const KEY_FLASH_SELECTED: Color32 = gray(195);
/// The dark knob drawn over a light control.
pub const KNOB_DARK: Color32 = gray(26);
/// A thin line between groups of content.
pub const DIVIDER: Color32 = white(51);
/// The line under a text field.
pub const UNDERLINE: Color32 = white(153);
/// Behind selected text.
pub const SELECTION: Color32 = white(80);
/// The empty part of a progress bar.
pub const PROGRESS_TRACK: Color32 = white(48);
/// The empty part of the TVOC warm-up bar.
pub const PROGRESS_TRACK_FAINT: Color32 = white(128);

// Text and icons.

/// Primary text and icons.
pub const TEXT: Color32 = Color32::WHITE;
/// Secondary text: details, units and hints.
pub const MUTED: Color32 = rgb(161, 166, 168);
/// Icons in the status bar.
pub const STATUS_ICON: Color32 = white(100);
/// An icon that does not respond while a setting is automatic.
pub const ICON_DISABLED: Color32 = white(128);
/// Guide steps other than the current one.
pub const STEP_INACTIVE: Color32 = white(70);

// States.

/// A destructive action and its label.
pub const DANGER: Color32 = rgb(73, 35, 54);
pub const ON_DANGER: Color32 = rgb(255, 151, 155);
/// An invalid value.
pub const ERROR: Color32 = rgb(244, 67, 54);
/// Text that reports a failed operation.
pub const ERROR_TEXT: Color32 = rgb(255, 164, 151);
/// The banner shown when settings could not be saved.
pub const ERROR_BANNER: Color32 = rgb(105, 30, 42);
/// A state that needs the user's attention, such as an unreliable clock.
pub const WARNING: Color32 = rgb(255, 172, 78);
/// A completed or available operation.
pub const SUCCESS: Color32 = rgb(87, 220, 166);
/// The battery fill while charging.
pub const CHARGING: Color32 = rgb(0, 230, 118);
/// Reference marks, such as the comfort zone and the diagnostics readout.
pub const INFO: Color32 = rgb(35, 166, 222);
pub const INFO_BRIGHT: Color32 = rgb(89, 206, 255);
/// Dialog artwork for notices and for warnings.
pub const DIALOG_NOTICE: Color32 = rgb(255, 187, 83);
pub const DIALOG_WARNING: Color32 = rgb(255, 119, 124);
/// A reading whose sensor has no value or is off.
pub const READING_INACTIVE: Color32 = rgb(102, 105, 121);

/// Outdoor weather.
pub mod weather {
    use super::*;
    pub const SUN: Color32 = rgb(255, 207, 87);
    pub const ICE: Color32 = rgb(225, 241, 252);
    pub const CLOUD: Color32 = rgb(193, 223, 247);
    pub const RAIN: Color32 = rgb(103, 199, 255);
    /// The daily high and low. Screensavers mark the outdoor temperature
    /// with the low color.
    pub const HIGH: Color32 = rgb(255, 196, 74);
    pub const LOW: Color32 = rgb(99, 198, 255);
}

/// Near-duplicates of the colors above, each used by a few screens. They keep
/// the current pixels until the palette is settled. Prefer the main tokens in
/// new code.
pub mod variant {
    use super::*;
    /// Secondary text of the forecast and update pages.
    pub const MUTED_COOL: Color32 = rgb(161, 163, 177);
    /// Secondary text of the web access page.
    pub const MUTED_WEB: Color32 = rgb(172, 176, 200);
    /// Secondary text of the MQTT broker page.
    pub const MUTED_MQTT: Color32 = rgb(157, 158, 174);
    /// Labels of the history chart.
    pub const MUTED_CHART: Color32 = rgb(155, 156, 170);
    /// Labels of the comfort chart.
    pub const MUTED_COMFORT: Color32 = rgb(145, 146, 156);
    /// Labels of the screensavers.
    pub const MUTED_SAVER: Color32 = gray(145);
    /// Labels of segmented controls that are not selected.
    pub const MUTED_SEGMENT: Color32 = gray(190);
    /// Hint text on the location page.
    pub const HINT: Color32 = gray(200);
    /// Dialog body text and the installation arrow.
    pub const INK: Color32 = gray(202);
    /// An icon of a network that cannot be used.
    pub const ICON_DIM: Color32 = gray(90);
    /// Translucent secondary text of the TVOC, MQTT and weather pages.
    pub const MUTED_TVOC: Color32 = white(140);
    pub const MUTED_MQTT_LIST: Color32 = white(150);
    pub const MUTED_WEATHER: Color32 = white(180);
    /// Translucent text of the about page and of the TVOC countdown.
    pub const MUTED_TRANSLUCENT: Color32 = white(128);
    /// Lines of the forecast and of the date picker.
    pub const LINE_FORECAST: Color32 = rgb(60, 62, 79);
    pub const LINE_PICKER: Color32 = rgb(63, 65, 83);
    /// The dark rims of screensaver markers.
    pub const SAVER_MARK: Color32 = gray(14);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translucent_white_matches_egui() {
        for alpha in [0, 48, 51, 128, 255] {
            assert_eq!(white(alpha), Color32::from_white_alpha(alpha));
        }
    }
}

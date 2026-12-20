//! Text styles of the LCD by role, in pixels.

/// A font size and the distance between baselines of wrapped lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub size: f32,
    pub leading: f32,
}

/// Paragraphs of descriptions and help.
pub const BODY: Style = Style {
    size: 28.,
    leading: 40.,
};
/// Supporting notes under the body text.
pub const NOTE: Style = Style {
    size: 24.,
    leading: 34.,
};
/// One-line titles, settings rows, menu tiles and buttons. Text that does
/// not fit shrinks from this size.
pub const LABEL: f32 = 30.;
/// The gap a blank line puts between paragraphs.
pub const PARAGRAPH_GAP: f32 = 20.;

/// The DIN typeface of readings, the clock and screensavers. The panel
/// registers it under this name.
pub fn digits() -> egui::FontFamily {
    egui::FontFamily::Name("din".into())
}

//! TVOC startup progress, help and battery warning.
mod startup;
#[cfg(test)]
mod tests;
mod view;
#[cfg(feature = "reset-sim")]
pub(super) use startup::paint_progress;

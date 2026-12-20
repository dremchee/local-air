//! Components. Each one paints into a rectangle it is given and reports the
//! rectangle that reacts to touch, so painting and touch always agree. A
//! component never reads panel state: animation progress, text and icons
//! arrive as parameters.
mod button;
mod row;
mod switch;

pub use button::Button;
pub use row::{OptionRow, PlainRow, SwitchRow, Trailing};
pub use switch::Switch;

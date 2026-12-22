//! Components. Each one paints into a rectangle it is given and reports the
//! rectangle that reacts to touch, so painting and touch always agree. A
//! component never reads panel state: animation progress, text and icons
//! arrive as parameters.
mod button;
pub mod chart;
pub mod dialog;
pub mod field;
pub mod footer;
mod header;
mod info;
mod keycap;
pub mod list;
pub mod quick;
pub mod reading;
mod row;
mod scale;
mod scroll;
mod segmented;
mod spinner;
mod status;
mod switch;
mod table;
pub mod tile;

pub use button::Button;
pub use field::Field;
pub use header::{Header, StepHeader};
pub use info::InfoButton;
pub use keycap::Keycap;
pub use list::List;
pub use quick::QuickButton;
pub use reading::Reading;
pub use row::{InfoRow, OptionRow, PickRow, PlainRow, SwitchRow, Trailing};
pub use scale::{Band, Scale};
pub use scroll::Scroll;
pub use segmented::Segmented;
pub use spinner::Spinner;
pub use status::{Battery, PageDots};
pub use switch::Switch;
pub use table::Table;
pub use tile::MenuTile;

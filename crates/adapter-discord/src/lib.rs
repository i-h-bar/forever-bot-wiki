//! Discord adapter: renders views as Components V2 messages and encodes
//! everything a click needs in its `custom_id`.

mod budget;
mod custom_id;
mod render;

pub use budget::{TextBudget, truncate_chars};
pub use custom_id::{ComponentId, OptionValue};
pub use render::{Mode, render_list, render_notice, render_shared, render_view};

//! Discord adapter: renders views as Components V2 messages and encodes
//! everything a click needs in its `custom_id`.

mod budget;
mod coins;
mod custom_id;
mod plan;
mod render;
mod run;

pub use budget::{TextBudget, truncate_chars};
pub use coins::{COIN_TIMEOUT, CoinEmojis, ensure_coins, format_money};
pub use custom_id::{ComponentId, OptionValue};
pub use plan::{IncomingComponent, IncomingMessage, Outgoing, on_component, on_message};
pub use render::{Mode, render_choice, render_list, render_notice, render_shared, render_view};
pub use run::{Health, RunError, run};

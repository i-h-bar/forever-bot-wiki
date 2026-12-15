//! What to send for each gateway event: pure decisions over the app, so the
//! gateway loop only has to execute them.

use crate::coins::CoinEmojis;
use std::time::Instant;

use twilight_model::channel::message::{AllowedMentions, Component, MessageFlags};
use twilight_model::http::interaction::{
    InteractionResponse, InteractionResponseData, InteractionResponseType,
};
use twilight_model::id::Id;
use twilight_model::id::marker::{ChannelMarker, InteractionMarker, MessageMarker, UserMarker};
use wowbot_app::{App, Catalog, CatalogError, Names, Reply};
use wowbot_domain::EntityRef;

use crate::custom_id::{ComponentId, OptionValue};
use crate::render::{Mode, render_choice, render_list, render_notice, render_shared, render_view};

const OUT_OF_DATE: &str = "This menu is out of date.";
const FAILED: &str = "Couldn't load that right now.";
const GONE: &str = "That's no longer in the game data.";
const SHARED: &str = "Shared ✓";

/// One thing to send to Discord.
#[derive(Debug, Clone, PartialEq)]
pub enum Outgoing {
    /// Public reply to a message (one per view), with message reference and no mentions.
    Reply {
        /// Channel of the message.
        channel: Id<ChannelMarker>,
        /// The message replied to.
        to: Id<MessageMarker>,
        /// The view.
        components: Vec<Component>,
    },
    /// The initial interaction response.
    Respond {
        /// The interaction.
        id: Id<InteractionMarker>,
        /// Its token.
        token: String,
        /// What to answer.
        response: Box<InteractionResponse>,
    },
    /// A follow-up message on the interaction (public unless `ephemeral`).
    Followup {
        /// The interaction token.
        token: String,
        /// The message.
        components: Vec<Component>,
        /// Only the clicking user sees it.
        ephemeral: bool,
    },
    /// Edit the message the interaction came from (after a deferred update).
    EditOriginal {
        /// The interaction token.
        token: String,
        /// The new content.
        components: Vec<Component>,
    },
}

/// A message seen in a channel.
#[derive(Debug, Clone, Copy)]
pub struct IncomingMessage<'a> {
    /// Its channel.
    pub channel: Id<ChannelMarker>,
    /// Its ID.
    pub id: Id<MessageMarker>,
    /// Its text.
    pub content: &'a str,
    /// Sent by a bot.
    pub from_bot: bool,
    /// Sent by a webhook.
    pub from_webhook: bool,
}

/// A click on one of our components.
#[derive(Debug, Clone, Copy)]
pub struct IncomingComponent<'a> {
    /// The interaction.
    pub id: Id<InteractionMarker>,
    /// Its token.
    pub token: &'a str,
    /// The component's `custom_id`.
    pub custom_id: &'a str,
    /// Selected option values (selects only).
    pub values: &'a [String],
    /// Who clicked.
    pub user: Id<UserMarker>,
}

/// Replies for a message: one public view or menu per link or name, nothing on failure.
pub async fn on_message<C: Catalog + Names>(
    app: &App<C>,
    m: IncomingMessage<'_>,
    now: Instant,
    coins: Option<&CoinEmojis>,
) -> Vec<Outgoing> {
    if m.from_bot || m.from_webhook {
        return Vec::new();
    }
    match app.expand(m.content, m.channel.get(), now).await {
        Ok(Some(expansion)) => expansion
            .replies
            .iter()
            .map(|r| match r {
                Reply::View(v) => render_view(v, Mode::Public, coins),
                Reply::Choice(c) => render_choice(c),
            })
            .map(|components| Outgoing::Reply {
                channel: m.channel,
                to: m.id,
                components,
            })
            .collect(),
        Ok(None) => Vec::new(),
        Err(e) => {
            tracing::warn!(error = %e, "could not expand message");
            Vec::new()
        }
    }
}

fn respond(
    c: &IncomingComponent<'_>,
    kind: InteractionResponseType,
    flags: MessageFlags,
    components: Option<Vec<Component>>,
) -> Outgoing {
    Outgoing::Respond {
        id: c.id,
        token: c.token.to_owned(),
        response: Box::new(InteractionResponse {
            kind,
            data: components.map(|components| InteractionResponseData {
                allowed_mentions: Some(AllowedMentions::default()),
                components: Some(components),
                flags: Some(flags | MessageFlags::IS_COMPONENTS_V2),
                ..InteractionResponseData::default()
            }),
        }),
    }
}

/// A new message only the clicking user sees.
fn ephemeral(c: &IncomingComponent<'_>, components: Vec<Component>) -> Vec<Outgoing> {
    vec![respond(
        c,
        InteractionResponseType::ChannelMessageWithSource,
        MessageFlags::EPHEMERAL,
        Some(components),
    )]
}

fn notice(c: &IncomingComponent<'_>, text: &str) -> Vec<Outgoing> {
    ephemeral(c, render_notice(text))
}

fn failed(c: &IncomingComponent<'_>, e: &CatalogError) -> Vec<Outgoing> {
    tracing::warn!(error = %e, custom_id = c.custom_id, "could not answer interaction");
    notice(c, FAILED)
}

/// The picked entity's view, for the clicking user only.
async fn open<C: Catalog>(
    app: &App<C>,
    c: &IncomingComponent<'_>,
    entity: EntityRef,
    coins: Option<&CoinEmojis>,
) -> Vec<Outgoing> {
    match app.open(entity).await {
        Ok(Some(v)) => ephemeral(c, render_view(&v, Mode::Ephemeral, coins)),
        Ok(None) => notice(c, GONE),
        Err(e) => failed(c, &e),
    }
}

/// Responses for a click on a select or button.
pub async fn on_component<C: Catalog>(
    app: &App<C>,
    c: IncomingComponent<'_>,
    coins: Option<&CoinEmojis>,
) -> Vec<Outgoing> {
    let Some(id) = ComponentId::parse(c.custom_id) else {
        return notice(&c, OUT_OF_DATE);
    };
    match id {
        ComponentId::Relation { relation, .. } => {
            let Some(value) = c.values.first().and_then(|v| OptionValue::parse(v)) else {
                return notice(&c, OUT_OF_DATE);
            };
            match value {
                OptionValue::Entity(e) => open(app, &c, e, coins).await,
                OptionValue::More => match app.page(relation, 0).await {
                    Ok(Some((p, data))) => ephemeral(&c, render_list(&p, data.as_ref())),
                    Ok(None) => notice(&c, GONE),
                    Err(e) => failed(&c, &e),
                },
            }
        }
        ComponentId::Pick => match c.values.first().and_then(|v| OptionValue::parse(v)) {
            Some(OptionValue::Entity(e)) => open(app, &c, e, coins).await,
            Some(OptionValue::More) | None => notice(&c, OUT_OF_DATE),
        },
        ComponentId::Page { relation, page } => {
            let update = |components| {
                vec![respond(
                    &c,
                    InteractionResponseType::UpdateMessage,
                    MessageFlags::empty(),
                    Some(components),
                )]
            };
            match app.page(relation, page).await {
                Ok(Some((p, data))) => update(render_list(&p, data.as_ref())),
                Ok(None) => update(render_notice(GONE)),
                Err(e) => failed(&c, &e),
            }
        }
        ComponentId::Share(e) => match app.open(e).await {
            Ok(Some(v)) => vec![
                respond(
                    &c,
                    InteractionResponseType::DeferredUpdateMessage,
                    MessageFlags::empty(),
                    None,
                ),
                Outgoing::Followup {
                    token: c.token.to_owned(),
                    components: render_shared(&v, c.user, coins),
                    ephemeral: false,
                },
                Outgoing::EditOriginal {
                    token: c.token.to_owned(),
                    components: render_notice(SHARED),
                },
            ],
            Ok(None) => notice(&c, GONE),
            Err(e) => failed(&c, &e),
        },
    }
}

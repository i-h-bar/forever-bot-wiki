//! The gateway loop and the request executor.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use twilight_gateway::error::ReceiveMessageErrorType;
use twilight_gateway::{
    CloseFrame, Event, EventTypeFlags, Intents, Shard, ShardId, StreamExt as _,
};
use twilight_http::Client;
use twilight_model::application::interaction::{Interaction, InteractionData};
use twilight_model::channel::Message;
use twilight_model::channel::message::{AllowedMentions, MessageFlags};
use twilight_model::id::Id;
use twilight_model::id::marker::ApplicationMarker;
use wowbot_app::{App, Catalog, Names};

use crate::coins::{COIN_TIMEOUT, CoinEmojis, ensure_coins};
use crate::plan::{IncomingComponent, IncomingMessage, Outgoing, on_component, on_message};

/// How long a clean shutdown waits for the gateway to acknowledge the close.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// Liveness the probes read.
#[derive(Debug, Default)]
pub struct Health {
    /// The gateway session is up (set on Ready/Resumed, cleared on close and errors).
    pub gateway_up: AtomicBool,
}

/// Why the gateway loop stopped.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// Discord closed the session for good (bad token, disallowed intents…).
    #[error("the gateway closed the session and it cannot be resumed")]
    FatallyClosed,
}

/// What a message means to the planner.
fn incoming_message(m: &Message) -> IncomingMessage<'_> {
    IncomingMessage {
        channel: m.channel_id,
        id: m.id,
        content: &m.content,
        from_bot: m.author.bot,
        from_webhook: m.webhook_id.is_some(),
    }
}

/// A click on a message component; `None` for every other interaction.
fn incoming_component(i: &Interaction) -> Option<IncomingComponent<'_>> {
    let Some(InteractionData::MessageComponent(data)) = &i.data else {
        return None;
    };
    Some(IncomingComponent {
        id: i.id,
        token: &i.token,
        custom_id: &data.custom_id,
        values: &data.values,
        user: i.author_id()?,
    })
}

/// Sends `out` in order, stopping at the first failure.
async fn execute(http: &Client, app_id: Id<ApplicationMarker>, out: Vec<Outgoing>) {
    let none = AllowedMentions::default();
    for o in out {
        let (what, result) = match &o {
            Outgoing::Reply {
                channel,
                to,
                components,
            } => (
                "reply",
                http.create_message(*channel)
                    .reply(*to)
                    .fail_if_not_exists(false)
                    .allowed_mentions(Some(&none))
                    .flags(MessageFlags::IS_COMPONENTS_V2)
                    .components(components)
                    .await
                    .map(drop),
            ),
            Outgoing::Respond {
                id,
                token,
                response,
            } => (
                "respond",
                http.interaction(app_id)
                    .create_response(*id, token, response)
                    .await
                    .map(drop),
            ),
            Outgoing::Followup {
                token,
                components,
                ephemeral,
            } => {
                let mut flags = MessageFlags::IS_COMPONENTS_V2;
                if *ephemeral {
                    flags |= MessageFlags::EPHEMERAL;
                }
                (
                    "followup",
                    http.interaction(app_id)
                        .create_followup(token)
                        .flags(flags)
                        .allowed_mentions(Some(&none))
                        .components(components)
                        .await
                        .map(drop),
                )
            }
            Outgoing::EditOriginal { token, components } => (
                "edit",
                http.interaction(app_id)
                    .update_response(token)
                    .allowed_mentions(Some(&none))
                    .components(Some(components))
                    .await
                    .map(drop),
            ),
        };
        if let Err(e) = result {
            // twilight's error text holds the status and Discord's error code, never the token.
            tracing::warn!(request = what, error = %e, "discord request failed");
            return;
        }
    }
}

fn handle<C: Catalog + Names + 'static>(
    event: Event,
    app: &Arc<App<C>>,
    http: &Arc<Client>,
    app_id: Option<Id<ApplicationMarker>>,
    coins: Option<CoinEmojis>,
) {
    match event {
        Event::MessageCreate(m) => {
            let (app, http) = (Arc::clone(app), Arc::clone(http));
            let Some(app_id) = app_id else { return };
            let now = Instant::now();
            tokio::spawn(async move {
                let out = on_message(&app, incoming_message(&m), now, coins.as_ref()).await;
                execute(&http, app_id, out).await;
            });
        }
        Event::InteractionCreate(i) => {
            let (app, http) = (Arc::clone(app), Arc::clone(http));
            let Some(app_id) = app_id else { return };
            tokio::spawn(async move {
                let Some(c) = incoming_component(&i) else {
                    return;
                };
                let out = on_component(&app, c, coins.as_ref()).await;
                execute(&http, app_id, out).await;
            });
        }
        _ => {}
    }
}

/// Runs the bot on one shard until `shutdown` resolves.
///
/// # Errors
/// [`RunError::FatallyClosed`] when Discord ends the session for good.
pub async fn run<C: Catalog + Names + 'static>(
    token: String,
    app: Arc<App<C>>,
    health: Arc<Health>,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<(), RunError> {
    let http = Arc::new(Client::new(token.clone()));
    // Coins are optional decoration: ensure_coins gives up within COIN_TIMEOUT.
    let coins = ensure_coins(&http, COIN_TIMEOUT).await;
    let intents = Intents::GUILDS | Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT;
    let mut shard = Shard::new(ShardId::ONE, token, intents);
    let wanted = EventTypeFlags::READY
        | EventTypeFlags::RESUMED
        | EventTypeFlags::MESSAGE_CREATE
        | EventTypeFlags::INTERACTION_CREATE;
    let mut app_id = None;
    let mut shutdown = std::pin::pin!(shutdown);
    loop {
        let item = tokio::select! {
            () = &mut shutdown => break,
            item = shard.next_event(wanted) => item,
        };
        let Some(item) = item else {
            health.gateway_up.store(false, Ordering::Relaxed);
            return Err(RunError::FatallyClosed);
        };
        let up = health.gateway_up.load(Ordering::Relaxed);
        let event = match item {
            Ok(event) => event,
            Err(e) => {
                health
                    .gateway_up
                    .store(gateway_up_after(up, None), Ordering::Relaxed);
                tracing::warn!(error = receive_error(e.kind()), "gateway receive error");
                continue;
            }
        };
        health
            .gateway_up
            .store(gateway_up_after(up, Some(&event)), Ordering::Relaxed);
        match &event {
            Event::Ready(ready) => {
                app_id = Some(ready.application.id);
                tracing::info!(guilds = ready.guilds.len(), "gateway ready");
            }
            Event::Resumed => tracing::info!("gateway resumed"),
            Event::GatewayClose(frame) => {
                tracing::warn!(code = frame.as_ref().map(|f| f.code), "gateway closed");
            }
            _ => handle(event, &app, &http, app_id, coins),
        }
    }
    health.gateway_up.store(false, Ordering::Relaxed);
    shard.close(CloseFrame::NORMAL);
    let _ = tokio::time::timeout(CLOSE_GRACE, async {
        while let Some(item) = shard.next_event(wanted).await {
            if matches!(item, Ok(Event::GatewayClose(_))) {
                break;
            }
        }
    })
    .await;
    tracing::info!("gateway closed for shutdown");
    Ok(())
}

/// Whether the gateway counts as connected after receiving `received`
/// (`None` for a receive error, which says nothing about the connection).
/// A close or an invalidated session means down until the next event;
/// anything received over the socket means up.
const fn gateway_up_after(current: bool, received: Option<&Event>) -> bool {
    match received {
        None => current,
        Some(Event::GatewayClose(_) | Event::GatewayInvalidateSession(_)) => false,
        Some(_) => true,
    }
}

/// What went wrong, without the event: the error's own text quotes the whole
/// event, which can hold people's messages.
const fn receive_error(kind: &ReceiveMessageErrorType) -> &'static str {
    match kind {
        ReceiveMessageErrorType::Deserializing { .. } => "unreadable gateway event",
        ReceiveMessageErrorType::Reconnect => "could not reconnect to the gateway",
        _ => "gateway message could not be decompressed",
    }
}

#[cfg(test)]
mod tests {
    use super::{gateway_up_after, incoming_component, incoming_message, receive_error};
    use twilight_gateway::Event;
    use twilight_gateway::error::ReceiveMessageErrorType;

    #[test]
    fn receive_errors_never_quote_the_event() {
        let kind = ReceiveMessageErrorType::Deserializing {
            event: r#"{"content":"secret plans"}"#.into(),
        };
        assert_eq!(receive_error(&kind), "unreadable gateway event");
        assert_eq!(
            receive_error(&ReceiveMessageErrorType::Reconnect),
            "could not reconnect to the gateway"
        );
    }

    #[test]
    fn receive_errors_keep_the_current_state() {
        assert!(gateway_up_after(true, None));
        assert!(!gateway_up_after(false, None));
    }

    #[test]
    fn ready_resumed_and_dispatches_mean_up_and_close_means_down() {
        assert!(gateway_up_after(false, Some(&Event::Resumed)));
        assert!(gateway_up_after(false, Some(&Event::GatewayReconnect)));
        assert!(!gateway_up_after(true, Some(&Event::GatewayClose(None))));
        assert!(!gateway_up_after(
            true,
            Some(&Event::GatewayInvalidateSession(true))
        ));
    }

    use serde_json::json;
    use twilight_model::application::interaction::Interaction;
    use twilight_model::channel::Message;

    fn message(bot: bool, webhook: bool) -> Message {
        let mut m = json!({
            "id": "2", "channel_id": "1", "content": "hi https://www.wowhead.com/forever/item=1",
            "timestamp": "2026-12-14T10:00:00.000000+00:00", "edited_timestamp": null,
            "tts": false, "mention_everyone": false, "mentions": [], "mention_roles": [],
            "attachments": [], "embeds": [], "pinned": false, "type": 0,
            "author": {"id": "7", "username": "u", "discriminator": "0", "avatar": null, "bot": bot}
        });
        if webhook {
            m["webhook_id"] = json!("9");
        }
        serde_json::from_value(m).unwrap()
    }

    fn interaction(data: &serde_json::Value, kind: u8) -> Interaction {
        serde_json::from_value(json!({
            "id": "3", "application_id": "4", "type": kind, "token": "tok", "version": 1,
            "channel_id": "1", "app_permissions": "0", "entitlements": [], "attachment_size_limit": 8_388_608,
            "authorizing_integration_owners": {},
            "user": {"id": "7", "username": "u", "discriminator": "0", "avatar": null},
            "data": data
        }))
        .unwrap()
    }

    #[test]
    fn incoming_message_maps_author_flags() {
        let m = message(false, false);
        let i = incoming_message(&m);
        assert_eq!((i.channel.get(), i.id.get()), (1, 2));
        assert_eq!(i.content, m.content);
        assert!(!i.from_bot && !i.from_webhook);
        assert!(incoming_message(&message(true, false)).from_bot);
        assert!(incoming_message(&message(false, true)).from_webhook);
    }

    #[test]
    fn only_message_components_are_handled() {
        let select = interaction(
            &json!({"custom_id": "v1:rel:item:1:dropped-by:0", "component_type": 3, "values": ["npc:5"]}),
            3,
        );
        let c = incoming_component(&select).unwrap();
        assert_eq!(
            (c.id.get(), c.token, c.custom_id, c.user.get()),
            (3, "tok", "v1:rel:item:1:dropped-by:0", 7)
        );
        assert_eq!(c.values, ["npc:5"]);

        let command = interaction(&json!({"id": "5", "name": "x", "type": 1}), 2);
        assert!(incoming_component(&command).is_none());
    }
}

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::missing_const_for_fn,
    clippy::assert_is_empty
)]

use std::io;
use std::time::Instant;

use twilight_model::channel::message::MessageFlags;
use twilight_model::http::interaction::{InteractionResponse, InteractionResponseType};
use twilight_model::id::Id;
use wowbot_adapter_discord::{
    IncomingComponent, IncomingMessage, Outgoing, on_component, on_message,
};
use wowbot_app::{App, Catalog, CatalogError, Names};
use wowbot_domain::{
    BracketNameExtractor, Candidate, DataVersion, EntityRef, Item, ItemId, ItemView, NpcId,
    NpcView, ObjectId, ObjectView, QuestId, QuestView, Relation, RelationEntry, RelationPage,
    Spawns, WowheadLinkExtractor,
};

const USER: u64 = 4242;

struct Fake;

fn boom() -> CatalogError {
    CatalogError(Box::new(io::Error::other("down")))
}

fn exists(e: EntityRef) -> Result<bool, CatalogError> {
    match e {
        EntityRef::Item(i) if i.get() == 66 => Err(boom()),
        EntityRef::Item(i) => Ok((1..=3).contains(&i.get())),
        EntityRef::Npc(n) => Ok(n.get() == 5),
        _ => Ok(false),
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "fake catalog answers immediately"
)]
impl Catalog for Fake {
    async fn item_view(&self, id: ItemId) -> Result<Option<ItemView>, CatalogError> {
        let mut item = Item::bare(id);
        item.name = Some(format!("Item {}", id.get()));
        Ok(exists(EntityRef::Item(id))?.then(|| ItemView {
            item,
            removed: false,
            relations: vec![],
        }))
    }

    async fn quest_view(&self, _: QuestId) -> Result<Option<QuestView>, CatalogError> {
        Ok(None)
    }

    async fn npc_view(&self, id: NpcId) -> Result<Option<NpcView>, CatalogError> {
        Ok(exists(EntityRef::Npc(id))?.then(|| NpcView {
            npc: wowbot_domain::Npc {
                id,
                name: Some("Five".into()),
                subname: None,
                level_min: None,
                level_max: None,
                rank: None,
                faction_template: None,
            },
            spawns: Spawns::default(),
            removed: false,
            relations: vec![],
        }))
    }

    async fn object_view(&self, _: ObjectId) -> Result<Option<ObjectView>, CatalogError> {
        Ok(None)
    }

    async fn relation_page(
        &self,
        rel: Relation,
        page: u16,
    ) -> Result<Option<RelationPage>, CatalogError> {
        if !exists(rel.parent)? {
            return Ok(None);
        }
        let entries = (0..if page == 0 { 25 } else { 5 })
            .map(|i| RelationEntry {
                entity: EntityRef::Npc(NpcId::new(100 + i)),
                name: Some(format!("Npc {i}")),
                quality: None,
                level_min: None,
                level_max: None,
                zone: None,
                chance: None,
                count: None,
                role: None,
            })
            .collect();
        Ok(Some(RelationPage {
            relation: rel,
            parent_name: Some("Parent".into()),
            page,
            total: 30,
            entries,
        }))
    }

    async fn data_version(&self) -> Result<Option<DataVersion>, CatalogError> {
        Ok(Some(DataVersion {
            forever_db: "2026.12.1".into(),
            client_build: "1.60.1.71346".into(),
        }))
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "fake catalog answers immediately"
)]
impl Names for Fake {
    async fn names(&self) -> Result<Vec<(EntityRef, String)>, CatalogError> {
        Ok([1, 2]
            .map(|id| (EntityRef::Item(ItemId::new(id)), "Twin".to_owned()))
            .into())
    }

    async fn candidates(&self, wanted: &[EntityRef]) -> Result<Vec<Candidate>, CatalogError> {
        Ok(wanted
            .iter()
            .map(|&entity| Candidate {
                entity,
                name: "Twin".into(),
                quality: None,
                item_level: None,
                level_min: None,
                level_max: None,
                zone: None,
            })
            .collect())
    }
}

fn app() -> App<Fake> {
    App::new(
        Fake,
        vec![
            Box::new(WowheadLinkExtractor),
            Box::new(BracketNameExtractor),
        ],
    )
}

fn t0() -> Instant {
    Instant::now()
}

fn msg(content: &str) -> IncomingMessage<'_> {
    IncomingMessage {
        channel: Id::new(1),
        id: Id::new(2),
        content,
        from_bot: false,
        from_webhook: false,
    }
}

fn select<'a>(custom_id: &'a str, values: &'a [String]) -> IncomingComponent<'a> {
    IncomingComponent {
        id: Id::new(3),
        token: "tok",
        custom_id,
        values,
        user: Id::new(USER),
    }
}

fn button(custom_id: &str) -> IncomingComponent<'_> {
    select(custom_id, &[])
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap()
}

/// The single `Respond` in `out`.
fn respond(out: &[Outgoing]) -> &InteractionResponse {
    let [Outgoing::Respond { response, .. }] = out else {
        panic!("{out:?}")
    };
    response
}

fn assert_ephemeral_notice(out: &[Outgoing], text: &str) {
    let r = respond(out);
    assert_eq!(r.kind, InteractionResponseType::ChannelMessageWithSource);
    let data = r.data.as_ref().unwrap();
    assert!(
        data.flags
            .unwrap()
            .contains(MessageFlags::EPHEMERAL | MessageFlags::IS_COMPONENTS_V2)
    );
    assert!(json(&data.components).contains(text), "{out:?}");
}

#[tokio::test]
async fn a_link_gets_one_public_reply_and_nothing_else() {
    let out = on_message(
        &app(),
        msg("look https://www.wowhead.com/forever/item=1"),
        t0(),
        None,
    )
    .await;
    let [
        Outgoing::Reply {
            channel,
            to,
            components,
        },
    ] = out.as_slice()
    else {
        panic!("{out:?}")
    };
    assert_eq!((channel.get(), to.get()), (1, 2));
    assert!(json(components).contains("### Item 1"));
    assert!(!json(components).contains("v1:share"));
}

#[tokio::test]
async fn bots_webhooks_and_unknown_ids_get_nothing() {
    let a = app();
    let link = "https://www.wowhead.com/forever/item=1";
    assert!(
        on_message(
            &a,
            IncomingMessage {
                from_bot: true,
                ..msg(link)
            },
            t0(),
            None
        )
        .await
        .is_empty()
    );
    assert!(
        on_message(
            &a,
            IncomingMessage {
                from_webhook: true,
                ..msg(link)
            },
            t0(),
            None
        )
        .await
        .is_empty()
    );
    assert!(
        on_message(
            &a,
            msg("https://www.wowhead.com/forever/item=424242"),
            t0(),
            None
        )
        .await
        .is_empty()
    );
    assert!(
        on_message(&a, msg("no links here"), t0(), None)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn catalog_errors_stay_quiet_in_channel() {
    assert!(
        on_message(
            &app(),
            msg("https://www.wowhead.com/forever/item=66"),
            t0(),
            None
        )
        .await
        .is_empty()
    );
}

#[tokio::test]
async fn three_links_three_replies() {
    let text = "https://www.wowhead.com/forever/item=1 https://www.wowhead.com/forever/item=2 \
                https://www.wowhead.com/forever/item=3 https://www.wowhead.com/forever/npc=5";
    let out = on_message(&app(), msg(text), t0(), None).await;
    assert_eq!(out.len(), 3);
    assert!(out.iter().all(|o| matches!(o, Outgoing::Reply { .. })));
    assert!(json_of(&out[2]).contains("### Item 3"));
}

fn json_of(o: &Outgoing) -> String {
    match o {
        Outgoing::Reply { components, .. }
        | Outgoing::Followup { components, .. }
        | Outgoing::EditOriginal { components, .. } => json(components),
        Outgoing::Respond { response, .. } => json(response),
    }
}

#[tokio::test]
async fn picking_an_option_opens_an_ephemeral_view_with_share() {
    let values = ["npc:5".to_owned()];
    let out = on_component(&app(), select("v1:rel:item:1:dropped-by:0", &values), None).await;
    let r = respond(&out);
    assert_eq!(r.kind, InteractionResponseType::ChannelMessageWithSource);
    let data = r.data.as_ref().unwrap();
    assert!(
        data.flags
            .unwrap()
            .contains(MessageFlags::EPHEMERAL | MessageFlags::IS_COMPONENTS_V2)
    );
    assert!(json(&data.components).contains("v1:share:npc:5"));
    assert_eq!(
        data.allowed_mentions,
        Some(twilight_model::channel::message::AllowedMentions::default())
    );
}

#[tokio::test]
async fn more_opens_page_one_of_the_list() {
    let values = ["more".to_owned()];
    let out = on_component(&app(), select("v1:rel:item:1:dropped-by:0", &values), None).await;
    let r = respond(&out);
    assert_eq!(r.kind, InteractionResponseType::ChannelMessageWithSource);
    let data = r.data.as_ref().unwrap();
    assert!(data.flags.unwrap().contains(MessageFlags::EPHEMERAL));
    assert!(json(&data.components).contains("Page 1 of 2"));
}

#[tokio::test]
async fn page_buttons_update_the_same_message() {
    let out = on_component(&app(), button("v1:page:item:1:dropped-by:1"), None).await;
    let r = respond(&out);
    assert_eq!(r.kind, InteractionResponseType::UpdateMessage);
    let data = r.data.as_ref().unwrap();
    assert!(data.flags.unwrap().contains(MessageFlags::IS_COMPONENTS_V2));
    assert!(json(&data.components).contains("Page 2 of 2"));

    let out = on_component(&app(), button("v1:page:item:424242:dropped-by:1"), None).await;
    let r = respond(&out);
    assert_eq!(r.kind, InteractionResponseType::UpdateMessage);
    assert!(json(r).contains("That's no longer in the game data."));
}

#[tokio::test]
async fn share_defers_posts_publicly_then_marks_shared() {
    let out = on_component(&app(), button("v1:share:item:1"), None).await;
    let [
        Outgoing::Respond {
            response,
            token: t1,
            ..
        },
        Outgoing::Followup {
            ephemeral: false,
            components: shared,
            token: t2,
        },
        Outgoing::EditOriginal {
            components: done,
            token: t3,
        },
    ] = out.as_slice()
    else {
        panic!("{out:?}")
    };
    assert_eq!(
        response.kind,
        InteractionResponseType::DeferredUpdateMessage
    );
    assert_eq!([t1, t2, t3], ["tok"; 3]);
    assert!(json(shared).contains(&format!("Shared by <@{USER}>")));
    assert!(!json(shared).contains("v1:share"));
    assert!(json(done).contains("Shared ✓"));
}

#[tokio::test]
async fn sharing_a_missing_entity_only_says_so() {
    let out = on_component(&app(), button("v1:share:npc:424242"), None).await;
    assert_ephemeral_notice(&out, "That's no longer in the game data.");
}

#[tokio::test]
async fn stale_ids_say_out_of_date() {
    let bad_value = ["item:0".to_owned()];
    let no_value: [String; 0] = [];
    for c in [
        button("v0:rel:item:1:dropped-by:0"),
        button("garbage"),
        select("v1:rel:item:1:dropped-by:0", &bad_value),
        select("v1:rel:item:1:dropped-by:0", &no_value),
    ] {
        assert_ephemeral_notice(
            &on_component(&app(), c, None).await,
            "This menu is out of date.",
        );
    }
}

#[tokio::test]
async fn missing_entities_and_errors_have_their_own_notices() {
    let missing = ["npc:424242".to_owned()];
    let out = on_component(&app(), select("v1:rel:item:1:dropped-by:0", &missing), None).await;
    assert_ephemeral_notice(&out, "That's no longer in the game data.");
    let broken = ["item:66".to_owned()];
    let out = on_component(&app(), select("v1:rel:item:1:dropped-by:0", &broken), None).await;
    assert_ephemeral_notice(&out, "Couldn't load that right now.");
    let out = on_component(&app(), button("v1:page:item:66:dropped-by:1"), None).await;
    assert_ephemeral_notice(&out, "Couldn't load that right now.");
    let out = on_component(&app(), button("v1:share:item:66"), None).await;
    assert_ephemeral_notice(&out, "Couldn't load that right now.");
}

#[tokio::test]
async fn an_unclear_name_gets_one_public_menu() {
    let a = app();
    a.reload_names().await.unwrap();
    let out = on_message(&a, msg("the [[twin]] thing"), t0(), None).await;
    let [
        Outgoing::Reply {
            channel,
            to,
            components,
        },
    ] = out.as_slice()
    else {
        panic!("{out:?}")
    };
    assert_eq!((channel.get(), to.get()), (1, 2));
    let sent = json(components);
    for part in ["Did you mean…", "v1:pick", "item:1", "item:2"] {
        assert!(sent.contains(part), "{part}: {sent}");
    }
}

#[tokio::test]
async fn picking_from_a_menu_opens_it_privately() {
    let value = ["item:1".to_owned()];
    let out = on_component(&app(), select("v1:pick", &value), None).await;
    let r = respond(&out);
    assert_eq!(r.kind, InteractionResponseType::ChannelMessageWithSource);
    let data = r.data.as_ref().unwrap();
    assert!(data.flags.unwrap().contains(MessageFlags::EPHEMERAL));
    assert!(json(&data.components).contains("### Item 1"));
    assert!(json(&data.components).contains("v1:share:item:1"));

    for (value, notice) in [
        ("npc:424242", "That's no longer in the game data."),
        ("item:66", "Couldn't load that right now."),
        ("item:0", "This menu is out of date."),
        ("more", "This menu is out of date."),
    ] {
        let value = [value.to_owned()];
        let out = on_component(&app(), select("v1:pick", &value), None).await;
        assert_ephemeral_notice(&out, notice);
    }
}

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use twilight_model::channel::message::Component;
use twilight_model::id::Id;
use wowbot_adapter_discord::{
    CoinEmojis, ComponentId, Mode, OptionValue, TextBudget, format_money, render_choice,
    render_list, render_notice, render_view, truncate_chars,
};
use wowbot_app::{Choice, Viewed};
use wowbot_domain::{
    Bonding, Candidate, ChanceTenths, DataVersion, EffectTrigger, EntityRef, EntityView, EntryRole,
    GameObject, Hundredths, IconName, Item, ItemEffectLine, ItemId, ItemStats, ItemView, Money,
    Npc, NpcId, NpcRank, NpcView, ObjectId, ObjectView, ObjectiveKind, ObjectiveLine, Quality,
    Quest, QuestId, QuestStep, QuestView, Relation, RelationEntry, RelationKind, RelationPage,
    RepLine, Side, SpawnLine, Spawns, SpellId, StatKey, StatsSource, WeaponDamage,
};

fn version() -> DataVersion {
    DataVersion {
        forever_db: "2026.12.1".into(),
        client_build: "1.60.1.71346".into(),
    }
}

fn entry(entity: EntityRef, name: &str) -> RelationEntry {
    RelationEntry {
        entity,
        name: Some(name.into()),
        quality: None,
        level_min: None,
        level_max: None,
        zone: None,
        chance: None,
        count: None,
        role: None,
    }
}

fn page(
    parent: EntityRef,
    kind: RelationKind,
    total: u32,
    entries: Vec<RelationEntry>,
) -> RelationPage {
    RelationPage {
        relation: Relation::new(parent, kind).unwrap(),
        parent_name: Some("Parent".into()),
        page: 0,
        total,
        entries,
    }
}

fn destiny_item() -> Item {
    Item {
        id: ItemId::new(647),
        name: Some("Destiny".into()),
        quest_item: false,
        inventory_type: 17,
        item_level: Some(57),
        required_level: Some(52),
        quality: Some(Quality::Epic),
        class_id: Some(2),
        subclass_id: Some(8),
        bonding: Some(Bonding::OnEquip),
        sell_price: Some(Money(304_631)),
        flavour: None,
        starts_quest: None,
        icon: IconName::from_file_name("INV_Sword_19.blp"),
        stats: Some(ItemStats {
            values: vec![
                (StatKey::Str, Hundredths(1400)),
                (StatKey::Sta, Hundredths(500)),
            ],
            weapon: Some(WeaponDamage {
                min: 155,
                max: 233,
                speed_ms: 3600,
            }),
            unique: false,
            class_mask: None,
            required_skill: None,
        }),
        stats_source: StatsSource::Forever,
        effects: vec![ItemEffectLine {
            n: 0,
            trigger: EffectTrigger::ChanceOnHit,
            spell: SpellId::new(17152),
            spell_name: "Destiny".into(),
            description: Some("Increases your Strength by 200 for 10 sec.".into()),
        }],
    }
}

fn destiny() -> Viewed {
    let me = EntityRef::Item(ItemId::new(647));
    let five = RelationEntry {
        level_min: Some(10),
        level_max: Some(12),
        zone: Some("Durotar".into()),
        chance: Some(ChanceTenths(66)),
        ..entry(EntityRef::Npc(NpcId::new(5)), "Five")
    };
    let six = RelationEntry {
        zone: Some("Kalimdor".into()),
        ..entry(EntityRef::Npc(NpcId::new(6)), "Six")
    };
    let statue = RelationEntry {
        chance: Some(ChanceTenths(250)),
        ..entry(EntityRef::Object(ObjectId::new(31)), "Old Lion Statue")
    };
    Viewed {
        view: EntityView::Item(ItemView {
            item: destiny_item(),
            removed: false,
            relations: vec![
                page(me, RelationKind::DroppedBy, 2, vec![five, six]),
                page(me, RelationKind::ContainedIn, 1, vec![statue]),
            ],
        }),
        data: Some(version()),
    }
}

fn quest_two() -> Viewed {
    let me = EntityRef::Quest(QuestId::new(2));
    let reward = RelationEntry {
        quality: Some(Quality::Epic),
        count: Some(1),
        role: Some(EntryRole::Choice),
        ..entry(EntityRef::Item(ItemId::new(647)), "Destiny")
    };
    let giver = RelationEntry {
        role: Some(EntryRole::Starts),
        ..entry(EntityRef::Npc(NpcId::new(5)), "Five")
    };
    let ender = RelationEntry {
        role: Some(EntryRole::Ends),
        ..entry(EntityRef::Npc(NpcId::new(12696)), "Senani Thunderheart")
    };
    Viewed {
        view: EntityView::Quest(QuestView {
            quest: Quest {
                id: QuestId::new(2),
                title: Some("Sharptalon's Claw".into()),
                level: Some(30),
                min_level: Some(20),
                races: 0,
                classes: 0,
                side: Side::Horde,
                xp: Some(2350),
                money: Some(Money(1500)),
                quest_type: None,
                zone_area: None,
                repeatable: false,
            },
            zone: Some("Ashenvale".into()),
            objectives: vec![ObjectiveLine {
                kind: ObjectiveKind::Item,
                target: Some(EntityRef::Item(ItemId::new(16305))),
                name: Some("Sharptalon's Claw".into()),
                count: Some(1),
            }],
            reputation: vec![RepLine {
                faction: Some("Thunder Bluff".into()),
                amount: Some(250),
            }],
            steps: vec![QuestStep {
                id: "s1".into(),
                quest: QuestId::new(2),
                n: 1,
                action: "go".into(),
                text: Some("Kill Sharptalon in southern Ashenvale.".into()),
            }],
            removed: false,
            relations: vec![
                page(me, RelationKind::Rewards, 1, vec![reward]),
                page(me, RelationKind::Parties, 2, vec![giver, ender]),
            ],
        }),
        data: Some(version()),
    }
}

fn npc_five() -> Viewed {
    let me = EntityRef::Npc(NpcId::new(5));
    Viewed {
        view: EntityView::Npc(NpcView {
            npc: Npc {
                id: NpcId::new(5),
                name: Some("Five".into()),
                subname: Some("Weapon Merchant".into()),
                level_min: Some(10),
                level_max: Some(12),
                rank: Some(NpcRank::Elite),
                faction_template: None,
            },
            spawns: Spawns {
                total: 1,
                shown: vec![SpawnLine {
                    zone: Some("Durotar".into()),
                    x_pct: Some(46.2),
                    y_pct: Some(9.3),
                }],
            },
            removed: false,
            relations: vec![page(
                me,
                RelationKind::Drops,
                1,
                vec![RelationEntry {
                    quality: Some(Quality::Epic),
                    chance: Some(ChanceTenths(66)),
                    ..entry(EntityRef::Item(ItemId::new(647)), "Destiny")
                }],
            )],
        }),
        data: Some(version()),
    }
}

fn object_31() -> Viewed {
    let me = EntityRef::Object(ObjectId::new(31));
    Viewed {
        view: EntityView::Object(ObjectView {
            object: GameObject {
                id: ObjectId::new(31),
                name: Some("Old Lion Statue".into()),
                object_type: Some(3),
            },
            spawns: Spawns::default(),
            removed: false,
            relations: vec![page(
                me,
                RelationKind::Contains,
                1,
                vec![RelationEntry {
                    chance: Some(ChanceTenths(250)),
                    ..entry(EntityRef::Item(ItemId::new(647)), "Destiny")
                }],
            )],
        }),
        data: None,
    }
}

fn fixtures() -> Vec<(&'static str, Viewed)> {
    vec![
        ("item", destiny()),
        ("quest", quest_two()),
        ("npc", npc_five()),
        ("object", object_31()),
    ]
}

fn thirty_drops_page(p: u16) -> RelationPage {
    let parent = EntityRef::Item(ItemId::new(647));
    let entries = (0..5)
        .map(|i| RelationEntry {
            chance: Some(ChanceTenths(10)),
            ..entry(EntityRef::Npc(NpcId::new(100 + i)), &format!("Npc {i}"))
        })
        .collect();
    RelationPage {
        page: p,
        parent_name: Some("Destiny".into()),
        ..page(parent, RelationKind::DroppedBy, 30, entries)
    }
}

fn named(name: &str) -> Viewed {
    let mut v = destiny();
    if let EntityView::Item(i) = &mut v.view {
        i.item.name = Some(name.into());
        i.item.flavour = Some("_under_ `code` ||spoiler|| <@&2>".into());
    }
    v
}

fn huge_quest() -> Viewed {
    let me = EntityRef::Quest(QuestId::new(9));
    let rewards = (0..25)
        .map(|i| RelationEntry {
            zone: Some("z".repeat(200)),
            ..entry(
                EntityRef::Item(ItemId::new(1000 + i)),
                &"Reward ".repeat(30),
            )
        })
        .collect();
    Viewed {
        view: EntityView::Quest(QuestView {
            quest: Quest {
                id: QuestId::new(9),
                title: Some("T".repeat(300)),
                level: Some(60),
                min_level: Some(55),
                races: 0,
                classes: 0,
                side: Side::Both,
                xp: Some(9000),
                money: Some(Money(90_000)),
                quest_type: None,
                zone_area: None,
                repeatable: false,
            },
            zone: Some("Z".repeat(300)),
            objectives: (0..40)
                .map(|i| ObjectiveLine {
                    kind: ObjectiveKind::Kill,
                    target: Some(EntityRef::Npc(NpcId::new(i + 1))),
                    name: Some("O".repeat(100)),
                    count: Some(10),
                })
                .collect(),
            reputation: (0..10)
                .map(|_| RepLine {
                    faction: Some("F".repeat(100)),
                    amount: Some(500),
                })
                .collect(),
            steps: (0..50)
                .map(|n| QuestStep {
                    id: format!("s{n}"),
                    quest: QuestId::new(9),
                    n,
                    action: "go".into(),
                    text: Some("S".repeat(300)),
                })
                .collect(),
            removed: false,
            relations: vec![
                page(me, RelationKind::Rewards, 60, rewards),
                page(
                    me,
                    RelationKind::Parties,
                    3,
                    (0..3)
                        .map(|i| entry(EntityRef::Npc(NpcId::new(50 + i)), &"P".repeat(300)))
                        .collect(),
                ),
                page(
                    me,
                    RelationKind::Requires,
                    30,
                    (0..25)
                        .map(|i| entry(EntityRef::Quest(QuestId::new(70 + i)), &"Q".repeat(300)))
                        .collect(),
                ),
            ],
        }),
        data: Some(version()),
    }
}

const fn bare_item() -> Viewed {
    Viewed {
        view: EntityView::Item(ItemView {
            item: Item::bare(ItemId::new(1)),
            removed: false,
            relations: vec![],
        }),
        data: None,
    }
}

fn bare_quest() -> Viewed {
    Viewed {
        view: EntityView::Quest(QuestView {
            quest: Quest {
                id: QuestId::new(1),
                title: None,
                level: None,
                min_level: None,
                races: 0,
                classes: 0,
                side: Side::Both,
                xp: None,
                money: None,
                quest_type: None,
                zone_area: None,
                repeatable: false,
            },
            zone: None,
            objectives: vec![ObjectiveLine {
                kind: ObjectiveKind::Event,
                target: None,
                name: None,
                count: None,
            }],
            reputation: vec![RepLine {
                faction: None,
                amount: None,
            }],
            steps: vec![QuestStep {
                id: "x".into(),
                quest: QuestId::new(1),
                n: 1,
                action: "go".into(),
                text: None,
            }],
            removed: false,
            relations: vec![],
        }),
        data: None,
    }
}

fn bare_npc() -> Viewed {
    Viewed {
        view: EntityView::Npc(NpcView {
            npc: Npc {
                id: NpcId::new(1),
                name: None,
                subname: None,
                level_min: None,
                level_max: None,
                rank: None,
                faction_template: None,
            },
            spawns: Spawns {
                total: 1,
                shown: vec![SpawnLine {
                    zone: None,
                    x_pct: None,
                    y_pct: None,
                }],
            },
            removed: false,
            relations: vec![],
        }),
        data: None,
    }
}

fn bare_object() -> Viewed {
    Viewed {
        view: EntityView::Object(ObjectView {
            object: GameObject {
                id: ObjectId::new(1),
                name: None,
                object_type: None,
            },
            spawns: Spawns::default(),
            removed: false,
            relations: vec![],
        }),
        data: None,
    }
}

fn walk<'a>(cs: &'a [Component], out: &mut Vec<&'a Component>) {
    for c in cs {
        out.push(c);
        match c {
            Component::Container(x) => walk(&x.components, out),
            Component::ActionRow(x) => walk(&x.components, out),
            Component::Section(x) => {
                walk(&x.components, out);
                walk(std::slice::from_ref(&x.accessory), out);
            }
            _ => {}
        }
    }
}

fn all(cs: &[Component]) -> Vec<&Component> {
    let mut out = Vec::new();
    walk(cs, &mut out);
    out
}

fn text_chars(cs: &[Component]) -> usize {
    all(cs)
        .iter()
        .filter_map(|c| match c {
            Component::TextDisplay(t) => Some(t.content.encode_utf16().count()),
            _ => None,
        })
        .sum()
}

fn text(cs: &[Component]) -> String {
    all(cs)
        .iter()
        .filter_map(|c| match c {
            Component::TextDisplay(t) => Some(t.content.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn component_count(cs: &[Component]) -> usize {
    all(cs).len()
}

fn selects(cs: &[Component]) -> Vec<&twilight_model::channel::message::component::SelectMenu> {
    all(cs)
        .into_iter()
        .filter_map(|c| match c {
            Component::SelectMenu(s) => Some(s),
            _ => None,
        })
        .collect()
}

fn all_select_labels(cs: &[Component]) -> Vec<String> {
    selects(cs)
        .iter()
        .flat_map(|s| s.options.iter().flatten())
        .flat_map(|o| [Some(o.label.clone()), o.description.clone()])
        .flatten()
        .collect()
}

fn custom_ids(cs: &[Component]) -> Vec<String> {
    all(cs)
        .iter()
        .filter_map(|c| match c {
            Component::SelectMenu(s) => Some(s.custom_id.clone()),
            Component::Button(b) => b.custom_id.clone(),
            _ => None,
        })
        .collect()
}

#[test]
fn custom_ids_round_trip() {
    let rel = Relation::new(EntityRef::Item(ItemId::new(19019)), RelationKind::DroppedBy).unwrap();
    for id in [
        ComponentId::Relation {
            relation: rel,
            page: 0,
        },
        ComponentId::Page {
            relation: rel,
            page: 7,
        },
        ComponentId::Share(EntityRef::Npc(NpcId::new(639))),
    ] {
        assert_eq!(ComponentId::parse(&id.encode()), Some(id));
        assert!(id.encode().len() <= 100);
    }
    assert_eq!(
        ComponentId::Relation {
            relation: rel,
            page: 0
        }
        .encode(),
        "v1:rel:item:19019:dropped-by:0"
    );
    assert_eq!(
        ComponentId::Share(EntityRef::Npc(NpcId::new(639))).encode(),
        "v1:share:npc:639"
    );
}

#[test]
fn stale_or_malformed_ids_do_not_parse() {
    for bad in [
        "v0:rel:item:1:dropped-by:0",
        "v1:rel:npc:1:dropped-by:0",
        "v1:rel:item:1:nope:0",
        "v1:page:item:1:dropped-by:x",
        "v1:page:item:1:dropped-by:+1",
        "v1:page:item:1:dropped-by:70000",
        "v1:share:item",
        "",
        "v1:share:item:1:extra",
        "v1:share:item:0",
    ] {
        assert_eq!(ComponentId::parse(bad), None, "{bad}");
    }
}

#[test]
fn option_values_round_trip() {
    assert_eq!(
        OptionValue::parse("item:647"),
        Some(OptionValue::Entity(EntityRef::Item(ItemId::new(647))))
    );
    assert_eq!(OptionValue::parse("more"), Some(OptionValue::More));
    assert_eq!(OptionValue::parse("item:0"), None);
    for v in [
        OptionValue::More,
        OptionValue::Entity(EntityRef::Quest(QuestId::new(2))),
    ] {
        assert_eq!(OptionValue::parse(&v.encode()), Some(v));
    }
}

#[test]
fn text_budget_and_truncation() {
    let mut b = TextBudget::new(10);
    assert_eq!(b.take("12345".into()), Some("12345".into()));
    assert_eq!(b.take("123456".into()), None);
    assert_eq!(b.take("12345".into()), Some("12345".into()));
    assert_eq!(b.take("1".into()), None);
    assert_eq!(TextBudget::MESSAGE, 4000);
    assert_eq!(truncate_chars("abcdef", 4), "abc…");
    assert_eq!(truncate_chars("abcd", 4), "abcd");
    assert_eq!(truncate_chars("ééééé", 3), "éé…");
}

#[test]
fn snapshots_of_each_view() {
    for (name, v) in fixtures() {
        insta::assert_json_snapshot!(
            format!("{name}_public"),
            render_view(&v, Mode::Public, None)
        );
    }
    insta::assert_json_snapshot!(
        "item_ephemeral",
        render_view(&destiny(), Mode::Ephemeral, None)
    );
    insta::assert_json_snapshot!(
        "list_page_1",
        render_list(&thirty_drops_page(1), Some(&version()))
    );
    insta::assert_json_snapshot!("notice", render_notice("This menu is out of date."));
}

#[test]
fn item_view_reads_like_the_tooltip() {
    let t = text(&render_view(&destiny(), Mode::Public, None));
    for want in [
        "### Destiny",
        "Binds when equipped · Two-Hand · Sword",
        "155 - 233 Damage   Speed 3.60   (53.9 DPS)",
        "+14 Strength · +5 Stamina",
        "Item Level 57 · Requires Level 52 · Vendors for 30g 46s 31c",
        "Known sources",
        "**Dropped by**",
        "Five — Level 10–12 · Durotar · 6.6%",
        "-# [Wowhead](<https://www.wowhead.com/forever/item=647>) · Data: forever-db 2026.12.1 + pfQuest · client 1.60.1.71346",
    ] {
        assert!(t.contains(want), "missing {want:?} in\n{t}");
    }
}

#[test]
fn quest_view_shows_bands_and_steps_credit() {
    let t = text(&render_view(&quest_two(), Mode::Public, None));
    for want in [
        "Level 30 · Requires 20 · Horde · Ashenvale",
        "Difficulty  🟥 20–25  🟧 26–27  🟨 28–32  🟩 33–37  ⬜ 38+",
        "-# Steps: Polestar, CC BY 4.0",
        "**Giver / turn-in**",
    ] {
        assert!(t.contains(want), "missing {want:?} in\n{t}");
    }
}

#[test]
fn npc_view_lists_spawns() {
    let t = text(&render_view(&npc_five(), Mode::Public, None));
    assert!(t.contains("<Weapon Merchant>"), "{t}");
    assert!(t.contains("Level 10–12 · Elite"), "{t}");
    assert!(t.contains("Durotar (46.2, 9.3)"), "{t}");
    let mut many = npc_five();
    if let EntityView::Npc(n) = &mut many.view {
        n.spawns.total = 12;
    }
    assert!(text(&render_view(&many, Mode::Public, None)).contains("12 spawns"));
}

#[test]
fn selects_and_share_button_carry_custom_ids() {
    let ids = custom_ids(&render_view(&destiny(), Mode::Ephemeral, None));
    assert_eq!(
        ids,
        [
            "v1:rel:item:647:dropped-by:0",
            "v1:rel:item:647:contained-in:0",
            "v1:share:item:647"
        ]
    );
    assert_eq!(
        custom_ids(&render_view(&destiny(), Mode::Public, None)).len(),
        2
    );
    let view = render_view(&destiny(), Mode::Public, None);
    let s = &selects(&view)[0];
    assert_eq!(s.placeholder.as_deref(), Some("Dropped by…"));
    let values: Vec<_> = s
        .options
        .iter()
        .flatten()
        .map(|o| o.value.as_str())
        .collect();
    assert_eq!(values, ["npc:5", "npc:6"]);
}

#[test]
fn list_view_pages_with_buttons() {
    let c = render_list(&thirty_drops_page(1), Some(&version()));
    assert!(text(&c).contains("Page 2 of 2"));
    assert_eq!(
        custom_ids(&c),
        [
            "v1:rel:item:647:dropped-by:1",
            "v1:page:item:647:dropped-by:0",
            "v1:page:item:647:dropped-by:2"
        ]
    );
    let buttons: Vec<_> = all(&c)
        .into_iter()
        .filter_map(|c| match c {
            Component::Button(b) => Some(b.disabled),
            _ => None,
        })
        .collect();
    assert_eq!(buttons, [false, true]);
    let empty = RelationPage {
        entries: vec![],
        total: 0,
        page: 0,
        ..thirty_drops_page(0)
    };
    let c = render_list(&empty, None);
    assert!(text(&c).contains("Nothing here."));
    assert_eq!(selects(&c).len(), 0);
}

fn with_drops(total: u32, shown: u32) -> Viewed {
    let mut v = destiny();
    if let EntityView::Item(i) = &mut v.view {
        let me = EntityRef::Item(ItemId::new(647));
        i.relations = vec![page(
            me,
            RelationKind::DroppedBy,
            total,
            (0..shown)
                .map(|n| entry(EntityRef::Npc(NpcId::new(n + 1)), "N"))
                .collect(),
        )];
    }
    v
}

#[test]
fn more_option_appears_only_past_25() {
    let c = render_view(&with_drops(25, 25), Mode::Public, None);
    let opts = selects(&c)[0].options.clone().unwrap();
    assert_eq!(opts.len(), 25);
    assert!(opts.iter().all(|o| o.value != "more"));

    let c = render_view(&with_drops(26, 25), Mode::Public, None);
    let opts = selects(&c)[0].options.clone().unwrap();
    assert_eq!(opts.len(), 25);
    assert_eq!(opts[24].value, "more");
    assert_eq!(opts[24].label, "More…");
    assert!(text(&c).contains("…and 21 more"));
}

#[test]
fn item_with_markdown_in_name_renders_escaped() {
    let json = serde_json::to_string(&render_view(
        &named("*Bold* <@1> @everyone"),
        Mode::Public,
        None,
    ))
    .unwrap();
    assert!(json.contains(r"\\*Bold\\*"), "{json}");
    assert!(!json.contains("<@1>") && !json.contains("@everyone") && !json.contains("<@&2>"));
    assert!(json.contains(r"\\_under\\_") && json.contains(r"\\|\\|spoiler\\|\\|"));
}

#[test]
fn huge_quest_stays_within_discord_limits() {
    let v = huge_quest();
    for mode in [Mode::Public, Mode::Ephemeral] {
        let c = render_view(&v, mode, None);
        assert!(text_chars(&c) <= 4000, "{}", text_chars(&c));
        assert!(component_count(&c) <= 40);
        assert!(
            all_select_labels(&c)
                .iter()
                .all(|l| l.chars().count() <= 100)
        );
        assert!(
            selects(&c)
                .iter()
                .all(|s| s.options.as_ref().is_some_and(|o| o.len() <= 25))
        );
        assert!(custom_ids(&c).iter().all(|id| id.len() <= 100));
        let t = text(&c);
        assert!(t.contains("-# [Wowhead]"), "footer kept");
        assert!(t.contains("…and"), "long lists say how much was cut");
    }
}

#[test]
fn bare_entities_render_without_gaps() {
    for v in [bare_item(), bare_quest(), bare_npc(), bare_object()] {
        let c = render_view(&v, Mode::Public, None);
        let json = serde_json::to_string(&c).unwrap();
        let t = text(&c);
        assert!(
            !json.contains("None")
                && !t.contains("\n\n\n")
                && !t.contains(" ·  ")
                && !t.contains("· \n"),
            "{t}"
        );
        assert!(
            !t.contains(" · \n") && !t.ends_with(" · ") && !t.contains("\n · "),
            "{t}"
        );
        assert!(
            !t.contains("()") && !t.contains("Level  ") && !t.contains("<>"),
            "{t}"
        );
        assert!(
            t.contains(" #1"),
            "a nameless entity is called by its id: {t}"
        );
    }
}

#[test]
fn removed_entities_say_so() {
    let mut v = destiny();
    if let EntityView::Item(i) = &mut v.view {
        i.removed = true;
    }
    assert!(
        text(&render_view(&v, Mode::Public, None)).contains("No longer in the current game data.")
    );
    assert!(!text(&render_view(&destiny(), Mode::Public, None)).contains("No longer"));
}

#[test]
fn shared_view_names_the_sharer() {
    use twilight_model::id::Id;
    let c = wowbot_adapter_discord::render_shared(&destiny(), Id::new(42), None);
    let t = text(&c);
    assert!(t.contains("Shared by <@42>"));
    assert!(!custom_ids(&c).iter().any(|id| id.starts_with("v1:share")));
}

#[test]
fn effect_text_is_escaped_exactly_once() {
    let mut v = destiny();
    if let EntityView::Item(i) = &mut v.view {
        i.item.effects[0].spell_name = "Fire-Touched (Rank 2) *x*".into();
        i.item.effects[0].description = None;
    }
    let t = text(&render_view(&v, Mode::Public, None));
    assert!(t.contains(r"Fire\-Touched \(Rank 2\) \*x\*"), "{t}");
    assert!(!t.contains(r"\\"), "double escaping: {t}");
}

#[test]
fn effect_shows_the_description_and_falls_back_to_the_name() {
    let mut v = destiny();
    let t = text(&render_view(&v, Mode::Public, None));
    assert!(
        t.contains("Chance on hit: Increases your Strength by 200 for 10 sec."),
        "{t}"
    );
    assert!(!t.contains("Chance on hit: Destiny"), "{t}");
    if let EntityView::Item(i) = &mut v.view {
        i.item.effects[0].description = None;
    }
    let t = text(&render_view(&v, Mode::Public, None));
    assert!(t.contains("Chance on hit: Destiny"), "{t}");
}

const COINS: CoinEmojis = CoinEmojis {
    gold: Id::new(1),
    silver: Id::new(2),
    copper: Id::new(3),
};

#[test]
fn money_with_coins() {
    assert_eq!(
        format_money(Money(304_631), Some(&COINS)),
        "30<:coin_gold_v1:1> 46<:coin_silver_v1:2> 31<:coin_copper_v1:3>"
    );
    assert_eq!(
        format_money(Money(1500), Some(&COINS)),
        "15<:coin_silver_v1:2>"
    );
    assert_eq!(format_money(Money(7), Some(&COINS)), "7<:coin_copper_v1:3>");
}

#[test]
fn money_without_coins_is_the_plain_text() {
    for m in [Money(304_631), Money(1500), Money(0)] {
        assert_eq!(format_money(m, None), m.to_string());
    }
}

#[test]
fn item_sell_price_uses_coins() {
    let t = text(&render_view(&destiny(), Mode::Public, Some(&COINS)));
    assert!(
        t.contains("Vendors for 30<:coin_gold_v1:1> 46<:coin_silver_v1:2> 31<:coin_copper_v1:3>"),
        "{t}"
    );
}

#[test]
fn quest_money_reward_uses_coins() {
    let t = text(&render_view(&quest_two(), Mode::Public, Some(&COINS)));
    assert!(t.contains("Rewards: 15<:coin_silver_v1:2>"), "{t}");
}

#[test]
fn long_quest_rewards_keep_coin_tags_whole() {
    let mut v = quest_two();
    let EntityView::Quest(q) = &mut v.view else {
        panic!("quest fixture")
    };
    q.quest.money = Some(Money(123_456_789));
    q.reputation = (0..30)
        .map(|i| RepLine {
            faction: Some(format!("{i:02} The Exceedingly Long Faction Name!!")),
            amount: Some(250),
        })
        .collect();
    let t = text(&render_view(&v, Mode::Public, Some(&COINS)));
    assert!(t.contains("12345<:coin_gold_v1:1>"), "{t}");
    for (i, _) in t.match_indices("<:") {
        let rest = &t[i..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        assert!(rest[..end].contains('>'), "cut emoji tag: {}", &rest[..end]);
    }
}

fn candidate(entity: EntityRef, name: &str) -> Candidate {
    Candidate {
        entity,
        name: name.into(),
        quality: None,
        item_level: None,
        level_min: None,
        level_max: None,
        zone: None,
    }
}

/// The options of the one select in a choice, as (label, description).
fn choices(components: &[Component]) -> Vec<(String, Option<String>)> {
    let [Component::Container(c)] = components else {
        panic!("{components:?}")
    };
    let options = c.components.iter().find_map(|c| match c {
        Component::ActionRow(r) => match r.components.as_slice() {
            [Component::SelectMenu(m)] => m.options.clone(),
            _ => None,
        },
        _ => None,
    });
    options
        .unwrap()
        .into_iter()
        .map(|o| (o.label, o.description))
        .collect()
}

#[test]
fn choice_staghelms() {
    let staghelm = |id, name: &str, level, zone: &str| Candidate {
        level_min: Some(level),
        level_max: Some(level),
        zone: Some(zone.into()),
        ..candidate(EntityRef::Npc(NpcId::new(id)), name)
    };
    insta::assert_json_snapshot!(
        "choice_staghelms",
        render_choice(&Choice {
            candidates: vec![
                staghelm(15_382, "Fandral Staghelm", 62, "Silithus"),
                staghelm(2077, "Melithar Staghelm", 5, "Teldrassil"),
                staghelm(3516, "Arch Druid Fandral Staghelm", 62, "Darnassus"),
            ],
            total: 3,
        })
    );
}

#[test]
fn choice_25_of_50() {
    let many = |total| Choice {
        candidates: (1..=25)
            .map(|id| candidate(EntityRef::Item(ItemId::new(id)), &format!("Ring {id}")))
            .collect(),
        total,
    };
    let json = |c: &Choice| serde_json::to_string(&render_choice(c)).unwrap();
    assert!(json(&many(50)).contains(r"Did you mean…\nShowing 25 of 50"));
    assert!(!json(&many(25)).contains("Showing"));
    assert_eq!(choices(&render_choice(&many(50))).len(), 25);
}

#[test]
fn choice_same_names_get_their_id() {
    let head = |id| Candidate {
        quality: Some(Quality::Epic),
        item_level: Some(60),
        ..candidate(EntityRef::Item(ItemId::new(id)), "Head of Onyxia")
    };
    let other = Candidate {
        item_level: Some(45),
        ..head(3)
    };
    let quest = |id| candidate(EntityRef::Quest(QuestId::new(id)), "Call of Water");
    let got = choices(&render_choice(&Choice {
        candidates: vec![head(18_422), head(18_423), other, quest(1), quest(2)],
        total: 5,
    }));
    let descriptions: Vec<&str> = got.iter().map(|(_, d)| d.as_deref().unwrap()).collect();
    assert_eq!(
        descriptions,
        [
            "Epic · Item level 60 · #18422",
            "Epic · Item level 60 · #18423",
            "Epic · Item level 45",
            "#1",
            "#2",
        ]
    );
}

#[test]
fn choice_fits_discord_limits() {
    let long = "Ω".repeat(200);
    let got = choices(&render_choice(&Choice {
        candidates: (1001..=1025)
            .map(|id| Candidate {
                zone: Some(long.clone()),
                ..candidate(EntityRef::Npc(NpcId::new(id)), &long)
            })
            .collect(),
        total: 25,
    }));
    assert_eq!(got.len(), 25);
    for (i, (label, description)) in got.iter().enumerate() {
        let description = description.as_deref().unwrap();
        assert!(label.chars().count() <= 100);
        assert!(description.chars().count() <= 100);
        assert!(description.ends_with(&format!("… · #{}", 1001 + i)));
    }
}

#[test]
fn pick_ids_round_trip() {
    assert_eq!(ComponentId::Pick.encode(), "v1:pick");
    assert_eq!(ComponentId::parse("v1:pick"), Some(ComponentId::Pick));
    assert_eq!(ComponentId::parse("v1:pick:x"), None);
}

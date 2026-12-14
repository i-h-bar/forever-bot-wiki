# Plan 2: Discord bot Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `wowbot` binary that watches Discord for Wowhead Forever links and replies with rich
Components V2 views read from the Plan 1 catalog, with ephemeral drill-down, paging and sharing.

**Architecture:** New pure code goes in `domain` (lookups, the Wowhead extractor, difficulty bands,
display text, view models). A new `app` crate holds the `Catalog` port and the use cases
(expand a message, open an entity, page a relation). `adapter-postgres` gains a read-only
`PgReader` that implements `Catalog`. A new `adapter-discord` crate turns gateway events into a
list of outgoing actions (pure, tested) and executes them with twilight. `bins/wowbot` wires it
together with liveness and readiness probes.

**Tech Stack:** Rust 1.100 (edition 2024), tokio, twilight 0.18 (`twilight-gateway`,
`twilight-http`, `twilight-model`), sqlx 0.9 (runtime queries, as in Plan 1), axum 0.8 (probes),
insta 1.49 (JSON snapshots), testcontainers (Postgres 17).

**Spec:** `docs/superpowers/specs/2026-12-12-wow-forever-link-bot-design.md` (sections 2, 5, 6.1–6.4,
7.4, 7.5, 8, 10, 12). Plan 1 (`docs/superpowers/plans/2026-12-12-plan-1-data-foundation.md`)
built the catalog this plan reads.

**Branch:** `plan-2-discord-bot`, created from `plan-1-data-foundation` (Plan 1 is not merged yet;
rebase onto `main` once PR #1 merges).

## Global Constraints

- Workspace lints from Plan 1 apply unchanged: pedantic and nursery deny, `unwrap_used`,
  `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `indexing_slicing` deny,
  `unsafe_code` forbid. Lint exceptions in non-test code use `#[expect(lint, reason = "...")]`.
- Every new crate has `[lints] workspace = true`, and `scripts/check.sh` stays green after every task.
- TLS via rustls only: twilight crates use `default-features = false` with `rustls-webpki-roots`.
- Ports are `fn ... -> impl Future<Output = ...> + Send` in traits, implemented with `async fn`
  (Plan 1 style).
- Dependency rule (spec 6.1): `domain` depends on nothing in the workspace; `app` depends only on
  `domain`; adapters depend on `app` and/or `ingest` plus `domain`; only bins depend on adapters.
- The bot never migrates and connects as `wowbot_bot` (read-only).
- Only Wowhead links whose first path segment is `forever` are recognised; kinds `item`, `quest`,
  `npc`, `object`. Links in `<...>` are expanded like bare links.
- At most **3** distinct entities per message; same entity in the same channel within **30 s** is not
  re-expanded.
- Replies use a message reference, `allowed_mentions` empty, and the `IS_COMPONENTS_V2` flag.
- Discord limits (from Discord's Components V2 docs; recheck when implementing T8): at most **40**
  components per message (nested ones count), **4000** characters of text across all text displays
  in a message, **25** options per select, **100** characters per option label and description and
  per `custom_id`.
- Accent colours: Poor `#9d9d9d`, Common `#ffffff`, Uncommon `#1eff00`, Rare `#0070dd`, Epic
  `#a335ee`, Legendary `#ff8000`, Artifact and Heirloom `#e6cc80`, unknown quality `#ffffff`.
  Quest `#ffd100`, NPC `#4fc3f7`, object `#8d6e63`.
- Icon URL: `https://wow.zamimg.com/images/wow/icons/large/<icon_name>.jpg`.
- Wowhead URL for a view: `https://www.wowhead.com/forever/<kind>=<id>`.
- Footer: `-# [Wowhead](<url>) · Data: forever-db <version> · client <build>` (the `Data:` part is
  left out when no run has been applied).
- Views that show quest steps add `-# Steps: Polestar, CC BY 4.0`.
- Custom IDs: `v1:rel:<kind>:<id>:<relation>:<page>`, `v1:page:<kind>:<id>:<relation>:<page>`,
  `v1:share:<kind>:<id>`. Select option values: `<kind>:<id>` or `more`.
- User-facing copy (exact): `This menu is out of date.`, `Couldn't load that right now.`,
  `That's no longer in the game data.`, `No longer in the current game data.`, `Shared ✓`,
  `Shared by <@USER_ID>`, `Nothing here.`, `More…`, `Share to channel`.
- Logs: `tracing` JSON to stdout; never log the Discord token or database URL.

## Review Focus

1. **Spoilers:** a link inside `||...||` must not be expanded (the poster hid it); same treatment as
   code spans. Test: `strip_code_blanks_spoilers` (T1).
2. **Markdown and mention injection from data:** names, subnames, flavour text and step text can
   contain `*`, `_`, `` ` ``, `~`, `|`, `>`, `#`, `[`, `]`, `<@...>`. They must render literally,
   never as formatting or mentions. Test: `escape_markdown_neutralises_formatting` (T3) and
   `item_with_markdown_in_name_renders_escaped` (T8).
3. **Oversized views:** a quest with many objectives, rewards and long steps must still produce a
   message under 4000 text characters and 40 components, truncating with "…and N more", or Discord
   rejects the whole message and nothing is posted. Test: `huge_quest_stays_within_discord_limits`
   (T8).
4. **Sparse rows:** entities with no name, no level, no quality, no icon, no spawns render without
   "None", empty lines or broken separators. Test: `bare_entities_render_without_gaps` (T8).
5. **Link variants:** uppercase hosts and kinds, `http`, no `www.`, a locale segment, trailing slugs,
   query strings, fragments, trailing punctuation, links inside Markdown `[text](url)`, IDs that
   overflow `u32` or are 0, and non-Forever links. Test: `wowhead_link_table` (T1).

---

## File Structure

```
crates/domain/src/
  lookup.rs        EntityKind, EntityRef, Lookup, Found, LookupExtractor, strip_code
  wowhead.rs       WowheadLinkExtractor, wowhead_url
  difficulty.rs    Difficulty, gray_from, difficulty, Band, difficulty_bands
  text.rs          display text: money, stat lines, type names, escaping, colours, entry details
  view.rs          view models, Relation, RelationKind, RelationEntry, RelationPage, DataVersion
crates/app/        wowbot-app: Catalog port, App use cases, Cooldown
crates/adapter-postgres/
  migrations/0005_bot_views.sql   catalog.data_version, catalog.spawn_zone views
  src/read/{mod.rs, relations.rs, views.rs}   PgReader implements Catalog
  tests/common/fixture.rs         shared fixture (moved out of tests/apply.rs)
  tests/read.rs                   reader integration tests
crates/adapter-discord/            wowbot-adapter-discord
  src/custom_id.rs   ComponentId, OptionValue
  src/budget.rs      TextBudget
  src/render/{mod.rs, common.rs, item.rs, quest.rs, npc.rs, object.rs, list.rs}
  src/plan.rs        Outgoing, on_message, on_component
  src/run.rs         gateway loop, executor
bins/wowbot/src/{main.rs, config.rs, probes.rs}
```

Workspace dependencies to add: `wowbot-app = { path = "crates/app" }`,
`twilight-model = "0.18"`,
`twilight-http = { version = "0.18", default-features = false, features = ["rustls-webpki-roots", "decompression"] }`,
`twilight-gateway = { version = "0.18", default-features = false, features = ["rustls-webpki-roots", "twilight-http"] }`,
`axum = { version = "0.8", default-features = false, features = ["http1", "tokio"] }`,
`tower = { version = "0.5", features = ["util"] }`, `insta = { version = "1.49", features = ["json"] }`.

---

### Task 1: Lookups, code stripping and the Wowhead extractor (domain)

**Files:**
- Create: `crates/domain/src/lookup.rs`, `crates/domain/src/wowhead.rs`
- Modify: `crates/domain/src/lib.rs` (modules and re-exports)

**Interfaces:**
- Produces:
  - `enum EntityKind { Item, Quest, Npc, Object }` with `as_str(self) -> &'static str`
    (`"item"`, `"quest"`, `"npc"`, `"object"`) and `parse(&str) -> Option<Self>` (exact lowercase).
  - `enum EntityRef { Item(ItemId), Quest(QuestId), Npc(NpcId), Object(ObjectId) }` (Copy, Eq,
    Hash, Ord) with `kind(self) -> EntityKind`, `id(self) -> u32`,
    `new(kind: EntityKind, id: u32) -> Self`, `Display` as `"<kind>:<id>"`, and
    `parse(&str) -> Option<Self>` for the same form (id must be non-zero `u32`).
  - `enum Lookup { Exact(EntityRef) }` (`#[non_exhaustive]` is **not** used: adding `Search` later
    must break every match, spec 6.2).
  - `struct Found { pub offset: usize, pub lookup: Lookup }`.
  - `trait LookupExtractor: Send + Sync { fn extract(&self, text: &str) -> Vec<Found>; }`
  - `fn strip_code(text: &str) -> String`: returns a string of the **same byte length** with fenced
    blocks (```` ``` ````…```` ``` ````), inline code (`` ` ``…`` ` ``, also double backticks) and
    spoilers (`||`…`||`) replaced by spaces, delimiters included. Unclosed delimiters are left as
    text (Discord renders them literally). Multi-byte characters inside a blanked span become one
    space per byte.
  - `struct WowheadLinkExtractor;` implementing `LookupExtractor`.
  - `fn wowhead_url(entity: EntityRef) -> String`.

- [ ] **Step 1: Write the failing tests** in `lookup.rs` and `wowhead.rs` test modules.

```rust
#[test]
fn entity_ref_round_trips() {
    let e = EntityRef::Item(ItemId::new(19019));
    assert_eq!(e.to_string(), "item:19019");
    assert_eq!(EntityRef::parse("item:19019"), Some(e));
    for bad in ["item:0", "item:", "spell:1", "item:4294967296", "Item:1", "item:1:2"] {
        assert_eq!(EntityRef::parse(bad), None, "{bad}");
    }
}

#[test]
fn strip_code_keeps_length_and_blanks_code() {
    let s = "a `x` b ```\nitem\n``` c ``y`` d";
    let out = strip_code(s);
    assert_eq!(out.len(), s.len());
    assert!(!out.contains('x') && !out.contains("item") && !out.contains('y') && !out.contains('`'));
    for (i, ch) in s.char_indices().filter(|(_, c)| "abcd".contains(*c)) {
        assert_eq!(out[i..].chars().next(), Some(ch), "kept at {i}");
    }
}

#[test]
fn strip_code_blanks_spoilers() {
    let s = "see ||https://www.wowhead.com/forever/item=1|| ok";
    assert!(!strip_code(s).contains("wowhead"));
    assert!(strip_code(s).ends_with(" ok"));
}

#[test]
fn strip_code_leaves_unclosed_delimiters() {
    assert_eq!(strip_code("a ` b"), "a ` b");
    assert_eq!(strip_code("a ``` b"), "a ``` b");
    assert_eq!(strip_code("a || b"), "a || b");
}

#[test]
fn strip_code_blanks_multibyte_text_per_byte() {
    let s = "`é` x";
    assert_eq!(strip_code(s), "     x"); // 1 + 2 + 1 bytes blanked, then " x"
}
```

```rust
fn ids(text: &str) -> Vec<String> {
    WowheadLinkExtractor.extract(text).iter().map(|f| match f.lookup {
        Lookup::Exact(e) => e.to_string(),
    }).collect()
}

#[test]
fn wowhead_link_table() {
    let cases: &[(&str, &[&str])] = &[
        ("https://www.wowhead.com/forever/item=19019/thunderfury-blessed-blade", &["item:19019"]),
        ("https://www.wowhead.com/forever/quest=2", &["quest:2"]),
        ("https://wowhead.com/forever/npc=639/edwin-vancleef", &["npc:639"]),
        ("http://www.wowhead.com/forever/object=1617", &["object:1617"]),
        ("https://www.wowhead.com/forever/de/item=19019", &["item:19019"]),
        ("HTTPS://WWW.WOWHEAD.COM/Forever/ITEM=647", &["item:647"]),
        ("https://www.wowhead.com/forever/item=647?xyz=1#comments", &["item:647"]),
        ("look (https://www.wowhead.com/forever/item=647).", &["item:647"]),
        ("[Destiny](https://www.wowhead.com/forever/item=647)", &["item:647"]),
        ("https://www.wowhead.com/classic/item=647", &[]),
        ("https://www.wowhead.com/item=647", &[]),
        ("https://www.wowhead.com/forever/spell=133", &[]),
        ("https://www.wowhead.com/forever/item=0", &[]),
        ("https://www.wowhead.com/forever/item=4294967296", &[]),
        ("https://www.wowhead.com/forever/item=", &[]),
        ("<https://www.wowhead.com/forever/item=647>", &["item:647"]),
        ("https://www.wowhead.com/forever/quest=214/red-silk-bandanas", &["quest:214"]),
        ("https://www.wowhead.com/forever/item=6622/sword-of-zeal", &["item:6622"]),
        ("https://www.wowhead.com/forever/npc=15742/colossus-of-ashi", &["npc:15742"]),
        ("https://www.wowhead.com/forever/zone=440/tanaris", &[]),
        ("https://evilwowhead.com/forever/item=647", &[]),
        ("https://www.wowhead.com.evil/forever/item=647", &[]),
        ("www.wowhead.com/forever/item=647", &[]),
        ("a https://www.wowhead.com/forever/npc=1 b https://www.wowhead.com/forever/item=2",
            &["npc:1", "item:2"]),
    ];
    for (text, want) in cases {
        assert_eq!(ids(text), *want, "{text}");
    }
}

#[test]
fn offsets_point_at_the_link() {
    let found = WowheadLinkExtractor.extract("hi https://www.wowhead.com/forever/item=1");
    assert_eq!(found[0].offset, 3);
}

#[test]
fn wowhead_urls_are_canonical() {
    assert_eq!(wowhead_url(EntityRef::Npc(NpcId::new(639))), "https://www.wowhead.com/forever/npc=639");
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-domain`. Expected: compile errors (types missing).

- [ ] **Step 3: Implement.** The extractor scans for case-insensitive `http://` / `https://`, then
  requires host `wowhead.com` or `www.wowhead.com` followed by `/`; path segments are split on `/`
  and stop at the first character in `whitespace ? # < > ( ) [ ] " ' |`. The first segment must be
  `forever`; an optional second segment of exactly two ASCII letters is a locale; the next segment
  must be `<kind>=<digits>` where `<kind>` is looked up in a `const KINDS: [(&str, EntityKind); 4]`
  table (table-driven, spec 5). Digits are parsed as `u32`; overflow or 0 skips the link. Comparisons are ASCII case-insensitive.

- [ ] **Step 4: Run** `cargo test -p wowbot-domain`. Expected: PASS.

- [ ] **Step 5: Commit** `feat(domain): lookups, code stripping and the Wowhead link extractor`.

---

### Task 2: Quest difficulty bands (domain)

**Files:**
- Create: `crates/domain/src/difficulty.rs`; modify `lib.rs`.

**Interfaces:**
- Produces:
  - `enum Difficulty { Red, Orange, Yellow, Green, Gray }` with `square(self) -> &'static str`
    (`🟥 🟧 🟨 🟩 ⬜`).
  - `const fn gray_from(quest: u8) -> u16` (first gray character level, spec 10 table; may exceed 60);
    `fn difficulty(player: u8, quest: u8) -> Difficulty` (yellow when `d >= -2`).
  - `struct Band { pub difficulty: Difficulty, pub from: u8, pub to: u8 }`.
  - `fn difficulty_bands(quest_level: u8, min_level: Option<u8>) -> Vec<Band>`: player levels from
    `max(min_level.unwrap_or(1), 1)` to 60, grouped into runs of equal colour, in order. Empty when
    `quest_level == 0` or the start is above 60.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn gray_from_matches_wowheads_table() {
    for (q, g) in [(1, 6), (4, 9), (5, 11), (13, 19), (14, 21), (22, 29), (23, 31), (31, 39),
                   (32, 41), (40, 49), (41, 51), (49, 59), (50, 61), (58, 69), (59, 71), (60, 72)] {
        assert_eq!(gray_from(q), g, "q={q}");
    }
}

#[test]
fn difficulty_boundaries_for_a_level_30_quest() {
    use Difficulty::*;
    for (p, want) in [(25, Red), (26, Orange), (27, Orange), (28, Yellow), (32, Yellow),
                      (33, Green), (37, Green), (38, Gray), (60, Gray)] {
        assert_eq!(difficulty(p, 30), want, "p={p}");
    }
}

#[test]
fn bands_for_level_30_from_min_level_25() {
    let b = difficulty_bands(30, Some(25));
    let got: Vec<_> = b.iter().map(|b| (b.difficulty, b.from, b.to)).collect();
    use Difficulty::*;
    assert_eq!(got, [(Red, 25, 25), (Orange, 26, 27), (Yellow, 28, 32), (Green, 33, 37), (Gray, 38, 60)]);
}

#[test]
fn high_level_quests_have_no_gray_band_below_61() {
    let got: Vec<_> = difficulty_bands(50, Some(45)).iter().map(|b| (b.difficulty, b.from, b.to)).collect();
    use Difficulty::*;
    assert_eq!(got, [(Red, 45, 45), (Orange, 46, 47), (Yellow, 48, 52), (Green, 53, 60)]);
}

#[test]
fn a_level_1_quest() {
    let got: Vec<_> = difficulty_bands(1, Some(1)).iter().map(|b| (b.difficulty, b.from, b.to)).collect();
    use Difficulty::*;
    assert_eq!(got, [(Yellow, 1, 3), (Green, 4, 5), (Gray, 6, 60)]);
}

#[test]
fn degenerate_inputs_give_no_bands() {
    assert!(difficulty_bands(0, None).is_empty());
    assert!(difficulty_bands(30, Some(61)).is_empty());
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-domain difficulty`. Expected: FAIL (missing items).
- [ ] **Step 3: Implement** per spec 10 (rule table checked top to bottom, `d = q - p` as `i32`;
  gray is `p >= gray_from(q)`).
- [ ] **Step 4: Run** `cargo test -p wowbot-domain`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): quest difficulty bands`.

---

### Task 3: Display text (domain)

**Files:**
- Create: `crates/domain/src/text.rs`; modify `lib.rs`, `money.rs` (add `Display`).

**Interfaces:**
- Produces (all pure):
  - `impl Display for Money`: `"6g 12s 37c"`, zero parts omitted, zero money is `"0c"`.
  - `fn decimal(h: Hundredths) -> String`: `1000 → "10"`, `125 → "1.25"`, `150 → "1.5"`, `-5 → "-0.05"`.
  - `fn stat_line(key: StatKey, value: Hundredths) -> String` using exactly:

    | Key | Template (`{v}` = `decimal`, sign shown for primaries) |
    |---|---|
    | str agi sta int spi | `+{v} Strength` / `Agility` / `Stamina` / `Intellect` / `Spirit` (`-{v}` when negative) |
    | armor | `{v} Armor` |
    | health / mana | `Equip: +{v} Health.` / `Equip: +{v} Mana.` |
    | ap / rap | `Equip: +{v} Attack Power.` / `Equip: +{v} ranged Attack Power.` |
    | sp | `Equip: Increases damage and healing done by magical spells and effects by up to {v}.` |
    | spArcane…spShadow | `Equip: Increases damage done by <School> spells and effects by up to {v}.` |
    | heal | `Equip: Increases healing done by spells and effects by up to {v}.` |
    | crit / hit | `Equip: Improves your chance to get a critical strike by {v}%.` / `Equip: Improves your chance to hit by {v}%.` |
    | spellCrit / spellHit | `Equip: Improves your chance to get a critical strike with spells by {v}%.` / `Equip: Improves your chance to hit with spells by {v}%.` |
    | mp5 / hp5 | `Equip: Restores {v} mana per 5 sec.` / `Equip: Restores {v} health per 5 sec.` |
    | defense | `Equip: Increased Defense +{v}.` |
    | dodge / parry | `Equip: Increases your chance to dodge an attack by {v}%.` / `...to parry an attack by {v}%.` |
    | block / blockValue | `Equip: Increases your chance to block attacks with a shield by {v}%.` / `Equip: Increases the block value of your shield by {v}.` |

  - `fn effect_line(trigger: EffectTrigger, spell_name: &str) -> String`: `Use: <name>` /
    `Chance on hit: <name>` (name escaped).
  - `fn inventory_type_name(t: u8) -> Option<&'static str>`: 1 Head, 2 Neck, 3 Shoulder, 4 Shirt,
    5 Chest, 6 Waist, 7 Legs, 8 Feet, 9 Wrist, 10 Hands, 11 Finger, 12 Trinket, 13 One-Hand,
    14 Off Hand, 15 Ranged, 16 Back, 17 Two-Hand, 18 Bag, 19 Tabard, 20 Chest, 21 Main Hand,
    22 Off Hand, 23 Held In Off-hand, 24 Projectile, 25 Thrown, 26 Ranged, 27 Quiver, 28 Relic;
    others `None`.
  - `fn item_type_name(class: u8, subclass: u8) -> Option<&'static str>`: weapons (class 2):
    0 Axe, 1 Axe, 2 Bow, 3 Gun, 4 Mace, 5 Mace, 6 Polearm, 7 Sword, 8 Sword, 10 Staff,
    13 Fist Weapon, 14 Miscellaneous, 15 Dagger, 16 Thrown, 18 Crossbow, 19 Wand, 20 Fishing Pole;
    armour (class 4): 0 Miscellaneous, 1 Cloth, 2 Leather, 3 Mail, 4 Plate, 6 Shield, 7 Libram,
    8 Idol, 9 Totem; other classes by class alone: 0 Consumable, 1 Container, 5 Reagent,
    6 Projectile, 7 Trade Goods, 9 Recipe, 11 Quiver, 12 Quest, 13 Key, 15 Miscellaneous.
  - `fn bonding_text(b: Bonding) -> &'static str`: `Binds when picked up`, `Binds when equipped`,
    `Binds when used`, `Quest Item`.
  - `fn class_names(mask: u32) -> Option<String>`: classes 1 Warrior, 2 Paladin, 4 Hunter, 8 Rogue,
    16 Priest, 64 Shaman, 128 Mage, 256 Warlock, 1024 Druid, joined `", "`; `None` when the mask is
    0 or covers all nine.
  - `fn skill_name(line: u16) -> Option<&'static str>`: 129 First Aid, 164 Blacksmithing,
    165 Leatherworking, 171 Alchemy, 182 Herbalism, 185 Cooking, 186 Mining, 197 Tailoring,
    202 Engineering, 333 Enchanting, 356 Fishing, 393 Skinning, 762 Riding.
  - `fn npc_rank_name(r: NpcRank) -> Option<&'static str>`: Elite, Rare Elite, Boss, Rare; Normal `None`.
  - `fn side_name(s: Side) -> &'static str`: `Alliance & Horde`, `Alliance`, `Horde`.
  - `fn object_type_name(t: u32) -> Option<&'static str>`: 2 Quest Giver, 3 Container, 8 Spell Focus,
    10 Interactive, 19 Mailbox, 25 Fishing Hole; others `None`.
  - `fn quality_colour(q: Option<Quality>) -> u32` (Global Constraints values).
  - `fn icon_url(icon: &IconName) -> String`.
  - `fn escape_markdown(s: &str) -> String`: backslash-escapes `\ * _ ~ ` | > # [ ] ( ) -` and
    replaces `@` with `@\u{200b}` (zero-width space) so `<@123>`, `@everyone` never form mentions.
  - `fn levels(min: Option<u16>, max: Option<u16>) -> Option<String>`: `"58"`, `"58–60"`, `None`.

- [ ] **Step 1: Write the failing tests** (one per function family, using the spec's own examples):

```rust
#[test] fn money_formats_like_the_game() {
    assert_eq!(Money(304_631).to_string(), "30g 46s 31c");
    assert_eq!(Money(61_237).to_string(), "6g 12s 37c");
    assert_eq!(Money(500).to_string(), "5s");
    assert_eq!(Money(0).to_string(), "0c");
}
#[test] fn stat_lines_match_tooltips() {
    assert_eq!(stat_line(StatKey::Str, Hundredths(1000)), "+10 Strength");
    assert_eq!(stat_line(StatKey::Spi, Hundredths(-500)), "-5 Spirit");
    assert_eq!(stat_line(StatKey::Crit, Hundredths(100)), "Equip: Improves your chance to get a critical strike by 1%.");
    assert_eq!(stat_line(StatKey::Sp, Hundredths(1800)), "Equip: Increases damage and healing done by magical spells and effects by up to 18.");
    assert_eq!(stat_line(StatKey::Mp5, Hundredths(300)), "Equip: Restores 3 mana per 5 sec.");
    assert_eq!(stat_line(StatKey::SpFire, Hundredths(1200)), "Equip: Increases damage done by Fire spells and effects by up to 12.");
    for k in StatKey::ALL { assert!(!stat_line(k, Hundredths(100)).is_empty()); }
}
#[test] fn decimals_trim_trailing_zeros() {
    assert_eq!(decimal(Hundredths(1000)), "10");
    assert_eq!(decimal(Hundredths(125)), "1.25");
    assert_eq!(decimal(Hundredths(150)), "1.5");
    assert_eq!(decimal(Hundredths(-5)), "-0.05");
}
#[test] fn type_names() {
    assert_eq!(inventory_type_name(13), Some("One-Hand"));
    assert_eq!(inventory_type_name(0), None);
    assert_eq!(item_type_name(2, 7), Some("Sword"));
    assert_eq!(item_type_name(4, 2), Some("Leather"));
    assert_eq!(item_type_name(2, 99), None);
}
#[test] fn class_masks() {
    assert_eq!(class_names(1).as_deref(), Some("Warrior"));
    assert_eq!(class_names(1 | 1024).as_deref(), Some("Warrior, Druid"));
    assert_eq!(class_names(0), None);
    assert_eq!(class_names(1 | 2 | 4 | 8 | 16 | 64 | 128 | 256 | 1024), None);
}
#[test] fn escape_markdown_neutralises_formatting() {
    assert_eq!(escape_markdown("*a* _b_ `c`"), r"\*a\* \_b\_ \`c\`");
    assert!(!escape_markdown("<@123> @everyone").contains("<@1"));
    assert!(!escape_markdown("@everyone").starts_with("@e"));
    assert_eq!(escape_markdown("Destiny"), "Destiny");
}
#[test] fn level_ranges() {
    assert_eq!(levels(Some(58), Some(60)).as_deref(), Some("58–60"));
    assert_eq!(levels(Some(60), Some(60)).as_deref(), Some("60"));
    assert_eq!(levels(None, None), None);
}
#[test] fn colours_and_icons() {
    assert_eq!(quality_colour(Some(Quality::Epic)), 0xa3_35ee);
    assert_eq!(quality_colour(None), 0xff_ffff);
    assert_eq!(icon_url(&IconName::from_file_name("INV_Sword_23.blp").unwrap()),
        "https://wow.zamimg.com/images/wow/icons/large/inv_sword_23.jpg");
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-domain text`. Expected: FAIL.
- [ ] **Step 3: Implement** in `text.rs` (and `Display` in `money.rs`).
- [ ] **Step 4: Run** `cargo test -p wowbot-domain`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): display text for views`.

---

### Task 4: View models and relations (domain)

**Files:**
- Create: `crates/domain/src/view.rs`; modify `lib.rs`.

**Interfaces:**
- Produces:
  - `enum RelationKind { DroppedBy, ContainedIn, RewardedBy, StartsQuest, Rewards, Parties, Requires, Drops, Quests, Contains }`
    with slugs `dropped-by contained-in rewarded-by starts rewards parties requires drops quests contains`
    (`slug`/`from_slug`) and `title(self) -> &'static str`: `Dropped by`, `Contained in`,
    `Rewarded by`, `Starts`, `Rewards`, `Giver / turn-in`, `Requires`, `Drops`, `Quests`, `Contains`.
  - `RelationKind::ALL: [RelationKind; 10]` and `const fn allows(self, parent: EntityKind) -> bool`:
    DroppedBy, ContainedIn, RewardedBy, StartsQuest → Item; Rewards, Parties, Requires → Quest;
    Drops → Npc; Contains → Object; Quests → Npc or Object.
  - `fn relations_for(kind: EntityKind) -> &'static [RelationKind]` in view order: item
    `[DroppedBy, ContainedIn, RewardedBy, StartsQuest]`, quest `[Rewards, Parties, Requires]`,
    npc `[Drops, Quests]`, object `[Contains, Quests]`.
  - `struct Relation { pub parent: EntityRef, pub kind: RelationKind }` with
    `fn new(parent, kind) -> Option<Self>` (checks `allows`).
  - `pub const PAGE_SIZE: u16 = 25;`
  - `enum EntryRole { Starts, Ends, StartsAndEnds, Choice, Breadcrumb }`.
  - `struct RelationEntry { pub entity: EntityRef, pub name: Option<String>, pub quality: Option<Quality>, pub level_min: Option<u16>, pub level_max: Option<u16>, pub zone: Option<String>, pub chance: Option<ChanceTenths>, pub count: Option<i32>, pub role: Option<EntryRole> }`.
  - `struct RelationPage { pub relation: Relation, pub parent_name: Option<String>, pub page: u16, pub total: u32, pub entries: Vec<RelationEntry> }`
    with `fn pages(&self) -> u16` (at least 1).
  - `struct DataVersion { pub forever_db: String, pub client_build: String }`.
  - `struct SpawnLine { pub zone: Option<String>, pub x_pct: Option<f64>, pub y_pct: Option<f64> }`,
    `struct Spawns { pub total: u32, pub shown: Vec<SpawnLine> }` (at most 3 shown).
  - `struct ItemView { pub item: Item, pub removed: bool, pub relations: Vec<RelationPage> }`.
  - `struct ObjectiveLine { pub kind: ObjectiveKind, pub target: Option<EntityRef>, pub name: Option<String>, pub count: Option<u32> }`.
  - `struct RepLine { pub faction: Option<String>, pub amount: Option<i32> }`.
  - `struct QuestView { pub quest: Quest, pub zone: Option<String>, pub objectives: Vec<ObjectiveLine>, pub reputation: Vec<RepLine>, pub steps: Vec<QuestStep>, pub removed: bool, pub relations: Vec<RelationPage> }`.
  - `struct NpcView { pub npc: Npc, pub spawns: Spawns, pub removed: bool, pub relations: Vec<RelationPage> }`.
  - `struct ObjectView { pub object: GameObject, pub spawns: Spawns, pub removed: bool, pub relations: Vec<RelationPage> }`.
  - `enum EntityView { Item(ItemView), Quest(QuestView), Npc(NpcView), Object(ObjectView) }` with
    `entity(&self) -> EntityRef`, `name(&self) -> Option<&str>`, `relations(&self) -> &[RelationPage]`.
  - `fn entry_detail(e: &RelationEntry) -> String` (in `text.rs`): non-empty parts joined `" · "` in
    order: level (`Level 58–60`), zone, count (`×2` for counts other than 1), role
    (`Starts`, `Ends`, `Starts and ends`, `Choice`, `Breadcrumb`), chance (`6.6%`; `0.0%` shown as
    `<0.1%`). Example: `Level 10–12 · Durotar · 6.6%`.
  - `fn entry_label(e: &RelationEntry) -> String`: the name, or `<Kind> #<id>` when missing
    (`Npc #5`).

- [ ] **Step 1: Write the failing tests.**

```rust
#[test] fn relation_slugs_round_trip() {
    for k in RelationKind::ALL { assert_eq!(RelationKind::from_slug(k.slug()), Some(k)); }
    assert_eq!(RelationKind::from_slug("nope"), None);
}
#[test] fn relations_only_attach_to_their_parents() {
    let item = EntityRef::Item(ItemId::new(1));
    let npc = EntityRef::Npc(NpcId::new(1));
    let obj = EntityRef::Object(ObjectId::new(1));
    assert!(Relation::new(item, RelationKind::DroppedBy).is_some());
    assert!(Relation::new(npc, RelationKind::DroppedBy).is_none());
    assert!(Relation::new(npc, RelationKind::Quests).is_some());
    assert!(Relation::new(obj, RelationKind::Quests).is_some());
    for kind in [EntityKind::Item, EntityKind::Quest, EntityKind::Npc, EntityKind::Object] {
        assert!(relations_for(kind).iter().all(|r| r.allows(kind)));
    }
}
#[test] fn page_count_rounds_up_and_is_never_zero() {
    let mut p = RelationPage { relation: Relation::new(EntityRef::Item(ItemId::new(1)), RelationKind::DroppedBy).unwrap(),
        parent_name: None, page: 0, total: 0, entries: vec![] };
    assert_eq!(p.pages(), 1);
    p.total = 26; assert_eq!(p.pages(), 2);
    p.total = 50; assert_eq!(p.pages(), 2);
}
#[test] fn entry_details_join_known_parts() {
    let e = RelationEntry { entity: EntityRef::Npc(NpcId::new(5)), name: None, quality: None,
        level_min: Some(10), level_max: Some(12), zone: Some("Durotar".into()),
        chance: Some(ChanceTenths(66)), count: None, role: None };
    assert_eq!(entry_detail(&e), "Level 10–12 · Durotar · 6.6%");
    assert_eq!(entry_label(&e), "Npc #5");
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-domain view`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p wowbot-domain`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): view models and relations`.

---

### Task 5: App crate: Catalog port and use cases

**Files:**
- Create: `crates/app/{Cargo.toml, src/lib.rs, src/ports.rs, src/cooldown.rs, src/app.rs}`;
  add `wowbot-app` to workspace dependencies.

**Interfaces:**
- Consumes: T1 `LookupExtractor`, `Found`, `Lookup`, `EntityRef`, `strip_code`; T4 views.
- Produces:

```rust
#[derive(Debug, thiserror::Error)]
#[error("catalog unavailable: {0}")]
pub struct CatalogError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

pub trait Catalog: Send + Sync {
    fn item_view(&self, id: ItemId) -> impl Future<Output = Result<Option<ItemView>, CatalogError>> + Send;
    fn quest_view(&self, id: QuestId) -> impl Future<Output = Result<Option<QuestView>, CatalogError>> + Send;
    fn npc_view(&self, id: NpcId) -> impl Future<Output = Result<Option<NpcView>, CatalogError>> + Send;
    fn object_view(&self, id: ObjectId) -> impl Future<Output = Result<Option<ObjectView>, CatalogError>> + Send;
    /// `None` when the parent entity does not exist.
    fn relation_page(&self, rel: Relation, page: u16) -> impl Future<Output = Result<Option<RelationPage>, CatalogError>> + Send;
    /// `None` before the first applied ingest run.
    fn data_version(&self) -> impl Future<Output = Result<Option<DataVersion>, CatalogError>> + Send;
}

pub struct Viewed { pub view: EntityView, pub data: Option<DataVersion> }
pub struct Expansion { pub views: Vec<Viewed> }

pub struct App<C> { /* catalog, extractors: Vec<Box<dyn LookupExtractor>>, cooldown: Mutex<Cooldown> */ }
impl<C: Catalog> App<C> {
    pub fn new(catalog: C, extractors: Vec<Box<dyn LookupExtractor>>) -> Self;
    /// ExpandMessage. `None` when nothing is left to post.
    pub async fn expand(&self, text: &str, channel: u64, now: Instant) -> Result<Option<Expansion>, CatalogError>;
    /// ResolveLookup.
    pub async fn resolve(&self, lookup: &Lookup) -> Result<Option<EntityView>, CatalogError>;
    /// OpenEntity.
    pub async fn open(&self, entity: EntityRef) -> Result<Option<Viewed>, CatalogError>;
    /// PageRelation.
    pub async fn page(&self, rel: Relation, page: u16) -> Result<Option<(RelationPage, Option<DataVersion>)>, CatalogError>;
    /// Readiness: the catalog answers.
    pub async fn ping(&self) -> bool;
}

pub struct Cooldown { /* HashMap<(u64, EntityRef), Instant> */ }
impl Cooldown {
    pub const WINDOW: Duration = Duration::from_secs(30);
    pub fn allows(&self, channel: u64, e: EntityRef, now: Instant) -> bool;
    pub fn record(&mut self, channel: u64, e: EntityRef, now: Instant); // prunes expired entries when len > 1024
}
```

`expand` rules: strip code once, run every extractor on the stripped text, sort all `Found` by
offset (stable), dedupe by lookup keeping the first, drop lookups still in cooldown, take the first
**3**, resolve each (a per-lookup `CatalogError` is logged with `tracing::warn!` and that lookup is
skipped; misses are skipped), record cooldown only for resolved ones, fetch `data_version` once
(error → return `Err`). Empty result → `Ok(None)`. The original message is never touched:
no preview suppression, no edits, no deletes. The `Mutex` is a `std::sync::Mutex` never held across
`.await`; a poisoned lock is recovered with `into_inner`.

- [ ] **Step 1: Write the failing tests** in `app.rs` with a `FakeCatalog` (items 1..=10 exist,
  item 99 errors, everything else missing; `data_version` returns a fixed version) and two fake
  extractors: `Digits` (each `#<n>` → `item:n` at its offset) and `Bang` (each `!<n>` → `item:n`).

```rust
#[tokio::test] async fn merges_extractors_in_order_of_appearance() {
    let a = app();
    let x = a.expand("!3 then #1 then !2", 1, t0()).await.unwrap().unwrap();
    assert_eq!(ids(&x), [3, 1, 2]);
}
#[tokio::test] async fn dedupes_across_extractors_and_caps_at_three() {
    let x = app().expand("#1 !1 #2 #3 #4", 1, t0()).await.unwrap().unwrap();
    assert_eq!(ids(&x), [1, 2, 3]);
}
#[tokio::test] async fn misses_and_errors_are_skipped_and_do_not_use_the_cap() {
    let x = app().expand("#50 #99 #1 #2 #3", 1, t0()).await.unwrap().unwrap();
    assert_eq!(ids(&x), [1, 2, 3]);
}
#[tokio::test] async fn nothing_found_is_none() {
    assert!(app().expand("hello #50", 1, t0()).await.unwrap().is_none());
}
#[tokio::test] async fn code_is_stripped_before_extractors_run() {
    assert!(app().expand("`#1` ```!2```", 1, t0()).await.unwrap().is_none());
}
#[tokio::test] async fn cooldown_is_per_channel_and_expires_after_30s() {
    let a = app();
    assert!(a.expand("#1", 1, t0()).await.unwrap().is_some());
    assert!(a.expand("#1", 1, t0() + Duration::from_secs(29)).await.unwrap().is_none());
    assert!(a.expand("#1", 2, t0() + Duration::from_secs(29)).await.unwrap().is_some());
    assert!(a.expand("#1", 1, t0() + Duration::from_secs(31)).await.unwrap().is_some());
}
#[tokio::test] async fn a_miss_does_not_start_a_cooldown() { /* "#50" twice: catalog asked twice (count calls) */ }
#[tokio::test] async fn open_attaches_the_data_version() {
    let v = app().open(EntityRef::Item(ItemId::new(1))).await.unwrap().unwrap();
    assert_eq!(v.data.unwrap().forever_db, "2026.12.1");
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-app`. Expected: compile failure.
- [ ] **Step 3: Implement.** `Cargo.toml` deps: `wowbot-domain`, `thiserror`, `tracing`; dev: `tokio`.
- [ ] **Step 4: Run** `cargo test -p wowbot-app`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): Catalog port and message, entity and relation use cases`.

---

### Task 6: Postgres reader: data version and relation pages

**Files:**
- Create: `crates/adapter-postgres/migrations/0005_bot_views.sql`,
  `crates/adapter-postgres/src/read/{mod.rs, relations.rs}`,
  `crates/adapter-postgres/tests/common/fixture.rs`, `crates/adapter-postgres/tests/read.rs`
- Modify: `crates/adapter-postgres/Cargo.toml` (add `wowbot-app`), `src/lib.rs` (export `PgReader`),
  `tests/apply.rs` (use the moved fixture), `tests/common/mod.rs` (`pub mod fixture;`)

**Interfaces:**
- Consumes: T5 `Catalog`, `CatalogError`; T4 `Relation`, `RelationPage`, `RelationEntry`, `PAGE_SIZE`.
- Produces: `pub struct PgReader` with `pub async fn connect(url: &str) -> Result<Self, CatalogError>`
  (pool `max_connections(5)`, `acquire_timeout(2 s)`), and `impl Catalog for PgReader` (views come in T7;
  until then the four view methods return `Ok(None)`, replaced in T7).
- Migration `0005_bot_views.sql`:

```sql
-- What the bot shows in footers; the bot cannot read meta, so a view owned
-- by the ingest role exposes just this.
CREATE VIEW catalog.data_version AS
SELECT forever_db_version, wowf_build
FROM meta.ingest_runs WHERE outcome = 'applied'
ORDER BY id DESC LIMIT 1;

-- The zone (or instance map) where each NPC or object has most spawns.
CREATE VIEW catalog.spawn_zone AS
SELECT DISTINCT ON (s.kind, s.entity_id) s.kind, s.entity_id,
       COALESCE(z.name, m.name) AS zone, count(*) AS spawns
FROM catalog.spawn s
LEFT JOIN catalog.zone z ON z.ui_map_id = s.ui_map_id
LEFT JOIN catalog.map m ON m.id = s.map_id
GROUP BY s.kind, s.entity_id, COALESCE(z.name, m.name)
ORDER BY s.kind, s.entity_id, count(*) DESC, zone;
```

- Relation queries (`relations.rs`): one SQL string per `RelationKind`, parameters
  `$1 parent id, $2 limit, $3 offset`, each returning columns
  `kind text, id int, name text, quality smallint, level_min smallint, level_max smallint, zone text, chance_tenths smallint, count int, role text, total bigint`
  (`count(*) OVER ()` for `total`). Targets with `removed_run IS NOT NULL` are excluded. Sources and
  ordering:

  | Kind | Rows | Order |
  |---|---|---|
  | DroppedBy | `item_source` kind `npc` for the item → `npc` (+ `spawn_zone`) | chance desc nulls last, name, id |
  | ContainedIn | `item_source` kind `object` → `object`, kind `item` → `item` | chance desc nulls last, name, id |
  | RewardedBy | `quest_reward` kind `item`/`choice` with `entity_id` = item → `quest` (role `Choice` for choice) | quest level, title, id |
  | StartsQuest | `item.starts_quest` ∪ `quest_start` kind `item` → `quest` | title, id |
  | Rewards | `quest_reward` kind `item`/`choice` for the quest → `item` (count, role `Choice`) | kind (`item` first), name, id |
  | Parties | `quest_start` ∪ `quest_end` for the quest → npc/object/item, role Starts/Ends/StartsAndEnds | role (StartsAndEnds, Starts, Ends), name, id |
  | Requires | `quest_prereq` for the quest → `quest` (role `Breadcrumb` when breadcrumb) | title, id |
  | Drops | `item_source` kind `npc` with `source_id` = npc → `item` | chance desc nulls last, name, id |
  | Quests | `quest_start`/`quest_end` with kind `npc` or `object` (from the parent's kind) → `quest`, role | level, title, id |
  | Contains | `item_source` kind `object` with `source_id` = object → `item` | chance desc nulls last, name, id |

  `relation_page` first checks the parent exists (removed parents count as existing), then runs the
  query with `limit PAGE_SIZE`, `offset page * PAGE_SIZE`; `total` is 0 for an empty page. Rows with
  an unknown `kind` or `role` string are skipped with `tracing::warn!`.

- [ ] **Step 1: Move the fixture.** Move `run()`, `npc()` and `catalog()` from `tests/apply.rs` to
  `tests/common/fixture.rs` as `pub fn`s; `apply.rs` imports them. Run `cargo test -p wowbot-adapter-postgres --test apply`.
  Expected: PASS (12 tests, unchanged).

- [ ] **Step 2: Write the failing tests** in `tests/read.rs`. Add `pub fn view_catalog() -> CatalogData`
  to the fixture: `catalog()` plus quest 2 started by NPC 5 (`quest_start`), quest 2 rewarding item
  647 as a `choice` with count 1, object 31 containing item 647 at 25%, and NPC 6 spawning once on
  map 1 with no location (instance case). Helper `reader(&db)` connects `PgReader` with **`db.bot_url`**.

```rust
#[tokio::test] async fn data_version_reads_the_latest_applied_run() {
    let db = seeded().await; // applies view_catalog() with fixture::run()
    let v = reader(&db).await.data_version().await.unwrap().unwrap();
    assert_eq!((v.forever_db.as_str(), v.client_build.as_str()), ("2026.12.1", "1.60.1.71346"));
}
#[tokio::test] async fn data_version_is_none_before_any_run() {
    let db = common::test_db().await;
    assert!(reader(&db).await.data_version().await.unwrap().is_none());
}
#[tokio::test] async fn dropped_by_orders_by_chance_with_zone_and_levels() {
    let db = seeded().await;
    let p = page(&db, item(647), RelationKind::DroppedBy, 0).await.unwrap();
    assert_eq!(p.total, 2);
    let e = &p.entries[0];
    assert_eq!(e.entity, EntityRef::Npc(NpcId::new(5)));
    assert_eq!((e.zone.as_deref(), e.chance, e.level_min, e.level_max), (Some("Durotar"), Some(ChanceTenths(66)), Some(10), Some(12)));
    assert_eq!(p.entries[1].zone.as_deref(), Some("Kalimdor")); // instance spawn falls back to the map name
}
#[tokio::test] async fn every_relation_kind_answers_for_its_parent() {
    let db = seeded().await;
    let cases = [
        (item(647), RelationKind::ContainedIn, vec!["object:31"]),
        (item(647), RelationKind::RewardedBy, vec!["quest:2"]),
        (quest(2), RelationKind::Rewards, vec!["item:647"]),
        (quest(2), RelationKind::Parties, vec!["npc:5", "item:16305", "npc:12696"]),
        (quest(2), RelationKind::Requires, vec![]),            // 6383 is not in the catalog
        (npc(5), RelationKind::Drops, vec!["item:647"]),
        (npc(5), RelationKind::Quests, vec!["quest:2"]),
        (object(31), RelationKind::Contains, vec!["item:647"]),
    ];
    for (parent, kind, want) in cases { /* assert entity strings equal `want` (order as the table says) */ }
}
#[tokio::test] async fn removed_targets_drop_out_of_relations_but_parents_still_page() {
    // apply view_catalog() without npc 6, then DroppedBy for 647 lists only npc 5;
    // npc 6 (removed) as a parent still returns Some(page).
}
#[tokio::test] async fn unknown_parent_is_none_and_pages_past_the_end_are_empty() {
    let db = seeded().await;
    assert!(page(&db, item(424_242), RelationKind::DroppedBy, 0).await.is_none());
    let p = page(&db, item(647), RelationKind::DroppedBy, 5).await.unwrap();
    assert!(p.entries.is_empty());
}
#[tokio::test] async fn paging_splits_at_25() {
    // a catalog with 30 NPCs dropping item 647: page 0 has 25, page 1 has 5, total 30 on both.
}
#[tokio::test] async fn bot_role_cannot_write() {
    let pool = PgPool::connect(&seeded().await.bot_url).await.unwrap();
    assert!(sqlx::query("DELETE FROM catalog.item").execute(&pool).await.is_err());
}
```

  `view_catalog()` also adds NPC 12696 `Senani Thunderheart` and item 16305 `Sharptalon's Claw`, so
  every party of quest 2 exists (targets missing from the catalog drop out of relations).

- [ ] **Step 3: Run** `cargo test -p wowbot-adapter-postgres --test read`. Expected: compile failure.
- [ ] **Step 4: Implement** the migration, `PgReader::connect`, `data_version`, `relation_page`.
  Errors map to `CatalogError(Box::new(e))`.
- [ ] **Step 5: Run** `cargo test -p wowbot-adapter-postgres`. Expected: PASS (apply, schema, read).
- [ ] **Step 6: Commit** `feat(postgres): read-only catalog reader with relation pages`.

---

### Task 7: Postgres reader: entity views

**Files:**
- Create: `crates/adapter-postgres/src/read/views.rs`; modify `read/mod.rs`, `tests/read.rs`.

**Interfaces:**
- Consumes: T6 relation queries (each view embeds page 0 of every relation in
  `relations_for(kind)` with `total > 0`, in that order).
- Produces: real `item_view`, `quest_view`, `npc_view`, `object_view`.
  - Item: the `catalog.item` row mapped back to `domain::Item` (stats from `item_stat` +
    typed columns, effects from `item_effect_line` ordered by `n`), `removed = removed_run IS NOT NULL`.
    Unknown enum values (quality, bonding) map to `None`, unknown stat keys are skipped with a warning.
  - Quest: row → `Quest`; `zone` from `area.name` by `zone_area`; objectives ordered by `n` with
    names looked up by kind (kill/talk → npc, item → item, object → object, event → none);
    reputation from `quest_reward` kind `rep` with `faction.name`, ordered by faction ID; steps ordered by `n`.
  - NPC / object: row; `Spawns { total, shown }` where `shown` is up to 3 spawns ordered by
    `ui_map_id IS NULL, n`, with zone name (zone, else map) and percent coordinates.

- [ ] **Step 1: Write the failing tests** in `tests/read.rs`:

```rust
#[tokio::test] async fn item_view_round_trips_destiny() {
    let db = seeded().await;
    let v = reader(&db).await.item_view(ItemId::new(647)).await.unwrap().unwrap();
    let want = fixture::view_catalog().items.into_iter().find(|i| i.id.get() == 647).unwrap();
    assert_eq!(v.item, want);
    assert!(!v.removed);
    let kinds: Vec<_> = v.relations.iter().map(|r| r.relation.kind).collect();
    assert_eq!(kinds, [RelationKind::DroppedBy, RelationKind::ContainedIn, RelationKind::RewardedBy]);
}
#[tokio::test] async fn quest_view_has_zone_objectives_reputation_and_steps() {
    let v = /* quest_view(2) */;
    assert_eq!(v.zone.as_deref(), Some("Ashenvale"));
    assert_eq!(v.objectives.len(), 1);
    assert_eq!(v.reputation.iter().map(|r| (r.faction.as_deref(), r.amount)).collect::<Vec<_>>(),
               [(None, None), (Some("Thunder Bluff"), Some(-25))]); // faction 72: unnamed, count missing
    assert_eq!(v.steps[0].text.as_deref(), Some("Go."));
}
#[tokio::test] async fn npc_view_shows_spawns_with_coordinates() {
    let v = /* npc_view(5) */;
    assert_eq!(v.spawns.total, 1);
    let s = &v.spawns.shown[0];
    assert_eq!((s.zone.as_deref(), s.x_pct, s.y_pct), (Some("Durotar"), Some(46.2), Some(9.3)));
}
#[tokio::test] async fn object_view_lists_contents() { /* object_view(31): relations[0] is Contains with item 647 */ }
#[tokio::test] async fn removed_entities_still_open_with_a_flag() { /* drop npc 6 in a second apply; npc_view(6).removed */ }
#[tokio::test] async fn unknown_ids_are_none() { /* all four views on id 424242 → None */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-postgres --test read`. Expected: the new tests FAIL (views return `None`).
- [ ] **Step 3: Implement** `views.rs`.
- [ ] **Step 4: Run** `cargo test -p wowbot-adapter-postgres`. Expected: PASS.
- [ ] **Step 5: Real-data check.** With the local database from `.env`, run a scratch binary or
  `cargo test -- --ignored` test `real_destiny_view` (marked `#[ignore]`, reads `BOT_DATABASE_URL`)
  that prints `item_view(647)` and `npc_view(639)`. Expected: Destiny has damage 155–233 and at least
  one relation; Edwin VanCleef has spawns in an instance map name and drops.
- [ ] **Step 6: Commit** `feat(postgres): item, quest, NPC and object views`.

---

### Task 8: Discord rendering and custom IDs

**Files:**
- Create: `crates/adapter-discord/{Cargo.toml, src/lib.rs, src/custom_id.rs, src/budget.rs, src/render/*.rs}`,
  `crates/adapter-discord/tests/render.rs` (+ `tests/snapshots/`).

**Interfaces:**
- Consumes: T3 text helpers, T4 views, T5 `Viewed`.
- Produces:

```rust
pub enum ComponentId {
    Relation { relation: Relation, page: u16 }, // select menus
    Page { relation: Relation, page: u16 },     // prev / next buttons
    Share(EntityRef),
}
impl ComponentId { pub fn encode(&self) -> String; pub fn parse(s: &str) -> Option<Self>; }
pub enum OptionValue { Entity(EntityRef), More }
impl OptionValue { pub fn encode(&self) -> String; pub fn parse(s: &str) -> Option<Self>; }

pub enum Mode { Public, Ephemeral }
pub fn render_view(v: &Viewed, mode: Mode) -> Vec<Component>;          // one Container
pub fn render_list(p: &RelationPage, data: Option<&DataVersion>) -> Vec<Component>;
pub fn render_shared(v: &Viewed, user: Id<UserMarker>) -> Vec<Component>; // view + "Shared by <@id>" line
pub fn render_notice(text: &str) -> Vec<Component>;                     // single TextDisplay
pub struct TextBudget { /* remaining: usize */ }
impl TextBudget { pub const MESSAGE: usize = 4000; pub fn new(limit: usize) -> Self; pub fn take(&mut self, s: String) -> Option<String>; }
pub fn truncate_chars(s: &str, max: usize) -> String; // ends with '…' when cut
```

Layout of `render_view` (one `Container` with the accent colour):
1. Header: `Section` with a `TextDisplay` (`### <name>` plus subtitle lines) and the icon `Thumbnail`
   when the item has an icon; a plain `TextDisplay` otherwise.
   - Item lines in order (each only when known): bonding · inventory type · item type;
     `<min> - <max> Damage   Speed <s.ss>   (<dps> DPS)`; stat lines; effect lines;
     `Unique`; `Item Level N · Requires Level N · Sells for <money>`; `Classes: ...`;
     `Requires <skill> (<rank>)`; flavour as `*"..."*`; `No longer in the current game data.` when removed.
   - Quest: `Level N · Requires N · <side> · <zone>`; difficulty line `Difficulty  🟥 25  🟧 26–27 ...`
     (last band ending at 60 prints `38+`); objectives; rewards money/XP/reputation; steps (max 5
     lines) then `-# Steps: Polestar, CC BY 4.0`.
   - NPC: `<subname>`; `Level N–M · <rank>`; up to 3 `Zone (x, y)` lines and `N spawns` when more.
   - Object: type; spawns as NPC.
2. `Separator`, then one `TextDisplay` per non-empty relation: `**<title>**` plus up to 5 lines
   `<label> — <detail>`, then `…and N more` when `total > 5`. (Item: the section heading
   `Known sources` precedes them.)
3. `Separator`, then one `ActionRow` per non-empty relation with a select: placeholder
   `<title>…`, `custom_id` `v1:rel:<parent>:<slug>:0`, options = first 25 entries (labels
   `entry_label`, descriptions `entry_detail`, both truncated to 100), except when `total > 25`:
   first 24 plus `More…` (value `more`).
4. In `Mode::Ephemeral`, an `ActionRow` with a secondary button `Share to channel`, `v1:share:<kind>:<id>`.
5. Footer `TextDisplay` (Global Constraints).

All upstream text goes through `escape_markdown`. Every `TextDisplay` is charged to one
`TextBudget::MESSAGE`; header and footer are charged first, then relation sections in order; a
section that does not fit is replaced by `…and N more` lines or dropped.

`render_list`: a `Container` (accent: the parent kind's fixed colour; item parents use
`quality_colour(None)`) with `### <title> — <parent name>`, `Page P of N`, the page's
entries as lines, a select of the page's entries (`v1:rel:...:<page>`), an `ActionRow` with
`◀` (`v1:page:...:<page-1>`) and `▶` (`v1:page:...:<page+1>`) buttons, disabled at the ends, and the
footer. An empty page renders `Nothing here.`.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test] fn custom_ids_round_trip() {
    let rel = Relation::new(EntityRef::Item(ItemId::new(19019)), RelationKind::DroppedBy).unwrap();
    for id in [ComponentId::Relation { relation: rel, page: 0 }, ComponentId::Page { relation: rel, page: 7 },
               ComponentId::Share(EntityRef::Npc(NpcId::new(639)))] {
        assert_eq!(ComponentId::parse(&id.encode()), Some(id));
        assert!(id.encode().len() <= 100);
    }
    assert_eq!(ComponentId::Relation { relation: rel, page: 0 }.encode(), "v1:rel:item:19019:dropped-by:0");
}
#[test] fn stale_or_malformed_ids_do_not_parse() {
    for bad in ["v0:rel:item:1:dropped-by:0", "v1:rel:npc:1:dropped-by:0", "v1:rel:item:1:nope:0",
                "v1:page:item:1:dropped-by:x", "v1:share:item", "", "v1:share:item:1:extra"] {
        assert_eq!(ComponentId::parse(bad), None, "{bad}");
    }
}
#[test] fn option_values_round_trip() {
    assert_eq!(OptionValue::parse("item:647"), Some(OptionValue::Entity(EntityRef::Item(ItemId::new(647)))));
    assert_eq!(OptionValue::parse("more"), Some(OptionValue::More));
    assert_eq!(OptionValue::parse("item:0"), None);
}
#[test] fn snapshots_of_each_view() {
    // fixtures built in tests/render.rs from domain values: Destiny (from the Plan 1 fixture, with
    // DroppedBy 2 entries, ContainedIn 1), quest 2 with bands, NPC 5 with one spawn, object 31.
    for (name, v) in fixtures() {
        insta::assert_json_snapshot!(format!("{name}_public"), render_view(&v, Mode::Public));
    }
    insta::assert_json_snapshot!("item_ephemeral", render_view(&destiny(), Mode::Ephemeral));
    insta::assert_json_snapshot!("list_page_1", render_list(&thirty_drops_page(1), Some(&version())));
}
#[test] fn more_option_appears_only_past_25() { /* 25 entries → 25 options no More; 26 → 24 + More */ }
#[test] fn item_with_markdown_in_name_renders_escaped() {
    let json = serde_json::to_string(&render_view(&named("*Bold* <@1> @everyone"), Mode::Public)).unwrap();
    assert!(json.contains(r"\\*Bold\\*") && !json.contains("<@1>") && !json.contains("@everyone"));
}
#[test] fn huge_quest_stays_within_discord_limits() {
    let v = huge_quest(); // 40 objectives, 60 rewards (total 60), 50 steps of 300 chars, name of 300 chars
    let c = render_view(&v, Mode::Ephemeral);
    assert!(text_chars(&c) <= 4000);
    assert!(component_count(&c) <= 40);
    assert!(all_select_labels(&c).iter().all(|l| l.chars().count() <= 100));
}
#[test] fn bare_entities_render_without_gaps() {
    for v in [bare_item(), bare_quest(), bare_npc(), bare_object()] {
        let json = serde_json::to_string(&render_view(&v, Mode::Public)).unwrap();
        assert!(!json.contains("None") && !json.contains("\\n\\n\\n") && !json.contains(" ·  ") && !json.contains("· \\n"));
    }
}
#[test] fn removed_entities_say_so() { /* removed item view text contains "No longer in the current game data." */ }
```

  `text_chars` sums `content` of every `TextDisplay` (recursively); `component_count` counts every
  component including nested ones.

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-discord`. Expected: compile failure.
- [ ] **Step 3: Implement.** Crate deps: `wowbot-domain`, `wowbot-app`, `twilight-model`,
  `serde_json`, `tracing` (T10 adds the rest); dev: `insta`.
- [ ] **Step 4: Run** `cargo insta test -p wowbot-adapter-discord --review` (or
  `INSTA_UPDATE=always cargo test -p wowbot-adapter-discord`, then read every `.snap` file).
  Expected: the snapshots look like the spec 10 sketch (header, damage line, stats, sources,
  selects, footer) and the other tests PASS. Commit the `.snap` files.
- [ ] **Step 5: Commit** `feat(discord): Components V2 rendering and stateless custom IDs`.

---

### Task 9: Discord message and interaction planning

**Files:**
- Create: `crates/adapter-discord/src/plan.rs`, `crates/adapter-discord/tests/plan.rs`.

**Interfaces:**
- Consumes: T5 `App<C>` (generic over `Catalog`), T8 renderers and IDs.
- Produces:

```rust
pub enum Outgoing {
    /// Public reply to a message (one per view), with message reference and no mentions.
    Reply { channel: Id<ChannelMarker>, to: Id<MessageMarker>, components: Vec<Component> },
    /// The initial interaction response.
    Respond { id: Id<InteractionMarker>, token: String, response: InteractionResponse },
    /// A follow-up message on the interaction (public unless `ephemeral`).
    Followup { token: String, components: Vec<Component>, ephemeral: bool },
    /// Edit the message the interaction came from (after a deferred update).
    EditOriginal { token: String, components: Vec<Component> },
}

pub struct IncomingMessage<'a> { pub channel: Id<ChannelMarker>, pub id: Id<MessageMarker>, pub content: &'a str, pub from_bot: bool, pub from_webhook: bool }
pub async fn on_message<C: Catalog>(app: &App<C>, m: IncomingMessage<'_>, now: Instant) -> Vec<Outgoing>;

pub struct IncomingComponent<'a> { pub id: Id<InteractionMarker>, pub token: &'a str, pub custom_id: &'a str, pub values: &'a [String], pub user: Id<UserMarker> }
pub async fn on_component<C: Catalog>(app: &App<C>, c: IncomingComponent<'_>) -> Vec<Outgoing>;
```

Rules:
- `on_message`: bots and webhooks → nothing. `App::expand` error → nothing (logged). Otherwise one
  `Reply` per view (`Mode::Public`) in order. Nothing else: the original message is left as it is.
- `on_component` (every response flag set includes `IS_COMPONENTS_V2`; ephemeral ones add `EPHEMERAL`):
  - Unparseable `custom_id` or option value → `Respond` ephemeral notice `This menu is out of date.`
  - `Relation` select with an entity value → `Respond` (`ChannelMessageWithSource`, ephemeral) with
    `render_view(.., Mode::Ephemeral)`; entity missing → notice `That's no longer in the game data.`
  - `Relation` select with `More` → `Respond` ephemeral with `render_list` of page 0.
  - `Page` button → `Respond` `UpdateMessage` with `render_list` of that page; parent missing → notice
    via `UpdateMessage`.
  - `Share` → `Respond` `DeferredUpdateMessage`, then `Followup` (public) with `render_shared`,
    then `EditOriginal` with `render_notice("Shared ✓")`. Entity missing → only the `Respond`
    ephemeral notice `That's no longer in the game data.`
  - Any `CatalogError` → `Respond` ephemeral notice `Couldn't load that right now.`

- [ ] **Step 1: Write the failing tests** in `tests/plan.rs` with a fake `Catalog` (items 1..=3 and
  NPC 5 exist; item 66 errors) and `App::new(fake, vec![Box::new(WowheadLinkExtractor)])`:

```rust
#[tokio::test] async fn a_link_gets_one_public_reply_and_nothing_else() {
    let out = on_message(&app(), msg("look https://www.wowhead.com/forever/item=1"), t0()).await;
    assert!(matches!(out.as_slice(), [Outgoing::Reply { .. }]));
}
#[tokio::test] async fn bots_webhooks_and_unknown_ids_get_nothing() { /* from_bot, from_webhook, item=424242 → empty */ }
#[tokio::test] async fn catalog_errors_stay_quiet_in_channel() { /* item=66 → empty */ }
#[tokio::test] async fn three_links_three_replies() { /* items 1,2,3 + npc 5 → exactly 3 Reply */ }
#[tokio::test] async fn picking_an_option_opens_an_ephemeral_view_with_share() {
    let out = on_component(&app(), select("v1:rel:item:1:dropped-by:0", "npc:5")).await;
    let [Outgoing::Respond { response, .. }] = out.as_slice() else { panic!("{out:?}") };
    assert_eq!(response.kind, InteractionResponseType::ChannelMessageWithSource);
    let data = response.data.as_ref().unwrap();
    assert!(data.flags.unwrap().contains(MessageFlags::EPHEMERAL | MessageFlags::IS_COMPONENTS_V2));
    assert!(serde_json::to_string(&data.components).unwrap().contains("v1:share:npc:5"));
}
#[tokio::test] async fn more_opens_page_one_of_the_list() { /* value "more" → ephemeral list, contains "Page 1 of" */ }
#[tokio::test] async fn page_buttons_update_the_same_message() { /* v1:page:item:1:dropped-by:1 → UpdateMessage */ }
#[tokio::test] async fn share_defers_posts_publicly_then_marks_shared() {
    let out = on_component(&app(), button("v1:share:item:1")).await;
    assert!(matches!(out.as_slice(), [
        Outgoing::Respond { .. }, Outgoing::Followup { ephemeral: false, .. }, Outgoing::EditOriginal { .. }]));
    // the Followup text contains "Shared by <@USER>" and the EditOriginal text is "Shared ✓"
}
#[tokio::test] async fn stale_ids_say_out_of_date() {
    for id in ["v0:rel:item:1:dropped-by:0", "garbage"] { /* → ephemeral "This menu is out of date." */ }
}
#[tokio::test] async fn missing_entities_and_errors_have_their_own_notices() { /* npc:424242 → "That's no longer…"; item:66 → "Couldn't load…" */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-discord --test plan`. Expected: compile failure.
- [ ] **Step 3: Implement** `plan.rs`.
- [ ] **Step 4: Run** `cargo test -p wowbot-adapter-discord`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(discord): plan replies and interaction responses`.

---

### Task 10: Gateway loop and executor

**Files:**
- Create: `crates/adapter-discord/src/run.rs`; modify `Cargo.toml` (`twilight-gateway`,
  `twilight-http`, `tokio`), `lib.rs`.

**Interfaces:**
- Consumes: T9 `on_message`, `on_component`, `Outgoing`.
- Produces:

```rust
pub struct Health { pub gateway_up: AtomicBool }
pub async fn run<C: Catalog + 'static>(token: String, app: Arc<App<C>>, health: Arc<Health>, shutdown: impl Future<Output = ()> + Send) -> Result<(), RunError>;

```

Behaviour:
- One shard (`ShardId::ONE`), intents `GUILDS | GUILD_MESSAGES | MESSAGE_CONTENT`, event types
  `READY | RESUMED | GATEWAY_CLOSE | MESSAGE_CREATE | INTERACTION_CREATE`.
- `Ready` stores the application ID (needed for interaction responses) and, like `Resumed`, sets
  `gateway_up = true`; `GatewayClose` and receive errors set it `false`
  (receive errors are logged; twilight reconnects by itself; a fatal error returns `Err`).
- Each `MessageCreate` / `InteractionCreate` (message component data only) is handled in its own
  `tokio::spawn`ed task; the task runs the `Outgoing` list **in order** and stops at the first failed
  request (logged with the Discord error code, never the token).
- `Reply` → `create_message(channel).reply(to).fail_if_not_exists(false).allowed_mentions(Some(&AllowedMentions::default())).flags(IS_COMPONENTS_V2).components(..)`.
- `Respond` → `interaction(app_id).create_response(..)`; `Followup` → `create_followup(token)` with
  `flags`, empty `allowed_mentions`; `EditOriginal` → `update_response(token).components(..)`.
- `shutdown` resolving closes the shard with `CloseFrame::NORMAL` and returns `Ok(())`.

- [ ] **Step 1: Write the failing tests** (unit tests in `run.rs`):

```rust
#[test] fn incoming_message_maps_author_flags() { /* a twilight Message with author.bot / webhook_id → IncomingMessage flags */ }
#[test] fn only_message_components_are_handled() { /* InteractionData::ApplicationCommand → None from `incoming_component` */ }
```

  (`incoming_message(&Message) -> IncomingMessage` and
  `incoming_component(&Interaction) -> Option<IncomingComponent>` are the two extraction helpers.)

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-discord run`. Expected: FAIL.
- [ ] **Step 3: Implement** `run.rs`.
- [ ] **Step 4: Run** `cargo test -p wowbot-adapter-discord`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(discord): gateway loop and request executor`.

---

### Task 11: The `wowbot` binary

**Files:**
- Create: `bins/wowbot/{Cargo.toml, src/main.rs, src/config.rs, src/probes.rs}`.

**Interfaces:**
- Consumes: `PgReader` (T6), `App` (T5), `WowheadLinkExtractor` (T1), `run`/`Health` (T10).
- Produces:
  - `Config::from_env()` reading `DISCORD_TOKEN` (required), `DATABASE_URL` (required, must parse as a
    `postgres://` or `postgresql://` URL), `PROBE_ADDR` (default `0.0.0.0:8080`); `Debug` redacts the
    token and the URL's password; errors `ConfigError::{Missing(&'static str), BadUrl, BadAddr}` never
    echo values. Same style as `bins/wowbot-ingest/src/config.rs`.
  - `probes::router(ready: Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>) -> axum::Router`
    with `GET /livez` → 200 `ok`, `GET /readyz` → 200 `ready` or 503 `not ready`.
  - `main`: JSON tracing, panic hook (as ingest), tokio runtime, connect `PgReader`, build `App` with
    `vec![Box::new(WowheadLinkExtractor)]`, serve probes, run the gateway until SIGTERM or Ctrl-C.
    Readiness = `health.gateway_up` **and** `app.ping()` finishing `true` within 1 s. Exit code 1 on a
    startup error (database unreachable, bad config) with one error log line.

- [ ] **Step 1: Write the failing tests.**

```rust
// config.rs
#[test] fn reads_required_and_default_values() { /* token + url set → probe_addr 0.0.0.0:8080 */ }
#[test] fn missing_values_name_the_variable() { /* no DISCORD_TOKEN → Missing("DISCORD_TOKEN") */ }
#[test] fn bad_url_and_addr_are_rejected_without_echoing() { /* "mysql://x" → BadUrl; "nope" → BadAddr; Display lacks the value */ }
#[test] fn debug_hides_secrets() { /* token "sekrit-token-123" and password "pw-456" absent from {:?} */ }
// probes.rs (tower::ServiceExt::oneshot)
#[tokio::test] async fn livez_is_always_ok() {}
#[tokio::test] async fn readyz_follows_the_check() { /* ready()=true → 200; false → 503 */ }
```

  Config reads through a `fn from_lookup(get: impl Fn(&str) -> Option<String>)` so tests do not touch
  the process environment (as Plan 1's ingest config does).

- [ ] **Step 2: Run** `cargo test -p wowbot`. Expected: compile failure.
- [ ] **Step 3: Implement.** Deps: `wowbot-domain`, `wowbot-app`, `wowbot-adapter-postgres`,
  `wowbot-adapter-discord`, `tokio` (+ `signal`), `axum`, `tracing`, `tracing-subscriber`, `thiserror`,
  `url`; dev: `tower`.
- [ ] **Step 4: Run** `scripts/check.sh`. Expected: fmt, clippy and all tests pass.
- [ ] **Step 5: Commit** `feat: wowbot binary with probes`.

---

### Task 12: Run it against Discord (manual) and document setup

**Files:**
- Modify: `README.md` (section "Running the bot locally").

The README section covers: create an application at the Discord developer portal, add a bot, enable
the **Message Content** intent, copy the token into `.env` as `DISCORD_TOKEN`, and invite it with
`https://discord.com/oauth2/authorize?client_id=<APP_ID>&scope=bot&permissions=84992`
(View Channels, Send Messages, Embed Links, Read Message History). Run with
`set -a; . ./.env; set +a; DATABASE_URL=$BOT_DATABASE_URL cargo run -p wowbot`.

- [ ] **Step 1: Write the README section.**
- [ ] **Step 2: Manual check** (needs the user's bot token and a test server; if no token is available,
  stop here and record it in the ledger as pending). In a test channel post, and compare with the
  expectations:
  - `https://www.wowhead.com/forever/item=647` → one reply with Destiny: epic purple accent, icon,
    `155 - 233 Damage   Speed 3.60   (53.9 DPS)`, `+10 Strength`, sources, selects, footer; the
    original message and its Wowhead preview are left untouched.
  - Same link again within 30 s → no reply. A link in `` `code` `` or `||spoiler||` → no reply.
  - `https://www.wowhead.com/classic/item=647` → no reply.
  - Pick an NPC in "Dropped by…" → ephemeral NPC view with Share; Share → public copy "Shared by @you"
    without a ping, ephemeral turns into `Shared ✓`.
  - An NPC with more than 25 drops (e.g. `npc=639`) → "More…" → list with working page buttons.
  - `curl localhost:8080/livez` → `ok`; `/readyz` → `ready`.
- [ ] **Step 3: Commit** `docs: run the bot locally`.

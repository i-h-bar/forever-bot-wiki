# Plan 1 of 3: Data foundation (workspace, ingest, Postgres) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `wowbot-ingest` binary that pulls WoW Forever data from Polestar (forever-db and its item database) and wago.tools, assembles it, validates it, and gracefully upserts it into Postgres, alerting a Discord webhook on failure.

**Architecture:** Cargo workspace in hexagonal layers: a pure `wowbot-domain` crate; a `wowbot-ingest-core` crate holding the ingest use case, its ports (traits) and the pure assemble/validate logic; one adapter crate per outside system (Polestar on GitHub, wago.tools, Postgres, the alert webhook); and a thin binary that wires them. Adapters depend only on core and domain, never on each other.

**Tech Stack:** Rust 1.100 (edition 2024), tokio, reqwest (rustls), serde/serde_json, csv, zip, sha2, sqlx 0.9 (Postgres), thiserror, tracing; tests use wiremock and testcontainers (Docker).

**Spec:** `docs/superpowers/specs/2026-12-12-wow-forever-link-bot-design.md` (sections 3, 6.1, 6.5, 7, 8, 9). Plans 2 (the Discord bot) and 3 (deployment) follow this one and build on its crates.

## Global Constraints

- Edition 2024, `rust-version = "1.100"`, licence `GPL-3.0-only` for every crate.
- Workspace lints exactly as spec section 3: `unsafe_code = "forbid"`; clippy `pedantic` and `nursery` at `deny` (priority -1); `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `indexing_slicing` at `deny`. Every crate has `[lints] workspace = true`.
- `clippy.toml`: `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`, `allow-indexing-slicing-in-tests = true`. Integration test files (`tests/*.rs`) start with `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]`.
- Non-test lint exceptions use `#[expect(lint, reason = "...")]`, never `allow`.
- Release profile: `panic = "abort"`.
- TLS: rustls only. reqwest with `default-features = false, features = ["rustls", "json"]`; sqlx with `runtime-tokio`, `tls-rustls-ring-webpki`, `postgres`, `migrate`, `json`.
- Ports are traits whose async methods are declared as `fn name(&self, ...) -> impl Future<Output = Result<T, E>> + Send;` (implementations may write `async fn`). Use cases are generic over the ports (static dispatch).
- Errors: one `thiserror` enum per layer; no `String` errors across a port; no `anyhow` outside the binary.
- Polite HTTP: one request at a time per adapter, User-Agent `wowbot-ingest/<CARGO_PKG_VERSION>`, timeouts 30 s connect / 120 s total, 3 attempts with 1 s, 2 s, 4 s backoff on connect errors, timeouts and 5xx.
- Every commit passes `scripts/check.sh`.

## Review Focus

1. **Duplicate keys upstream** (two rows for the same item, spawn `(kind,id,n)`, etc.): the apply would hit Postgres's "ON CONFLICT DO UPDATE command cannot affect row a second time" and fail every run. Expected: assemble keeps the first row per key and logs how many it dropped. Test in Task 6.
2. **Awkward text** (quotes, commas, newlines, backslashes, `\N`, emoji in names and flavour text): expected to round-trip byte-for-byte from wago CSV and JSONL into Postgres. Tests in Tasks 10 and 13.
3. **Items in forever-db that no stat or client source knows**: expected to be stored with name only and `stats_source = none`, never dropped. Test in Task 6.
4. **Re-running with identical data** (`INGEST_FORCE=1`): expected zero changes, no `last_changed_run` bump, no `catalog_change` rows. Test in Task 13.
5. **An upstream failing partway** (one wago table returns 500 after retries): expected no writes to `catalog`, one failed `ingest_runs` row, one alert; the same failure next run records again but does not alert again. Tests in Tasks 8 and 11.

---

## File Structure

```
Cargo.toml                      workspace, lints, shared dependency versions
clippy.toml  rust-toolchain.toml  .gitignore  LICENSE  NOTICE.md
scripts/check.sh                fmt + clippy + tests
dev/compose.yaml  dev/init.sql  local Postgres 17 with wowbot_ingest / wowbot_bot roles
crates/domain/src/              lib.rs ids.rs build.rs versions.rs money.rs item.rs npc.rs
                                object.rs quest.rs source.rs world.rs names.rs catalog.rs
crates/ingest/src/              lib.rs records.rs ports.rs builds.rs assemble.rs validate.rs run.rs error.rs
crates/adapter-polestar/src/    lib.rs github.rs forever_db.rs forever_db_dto.rs item_db.rs item_db_parse.rs
crates/adapter-polestar/tests/fixtures/   trimmed JSONL tables, index.json, two Lua files
crates/adapter-wago/src/        lib.rs client.rs tables.rs
crates/adapter-wago/tests/fixtures/       trimmed CSVs
crates/adapter-postgres/migrations/       0001_catalog.sql 0002_staging.sql 0003_meta.sql 0004_grants.sql
crates/adapter-postgres/src/    lib.rs pool.rs stage.rs apply.rs apply_sql.rs runs.rs
crates/adapter-alert-webhook/src/lib.rs
bins/wowbot-ingest/src/         main.rs config.rs
```

Package names: `wowbot-domain`, `wowbot-ingest-core`, `wowbot-adapter-polestar`, `wowbot-adapter-wago`, `wowbot-adapter-postgres`, `wowbot-adapter-alert-webhook`, `wowbot-ingest` (binary).

---

### Task 1: Workspace, lints, licence and local Postgres

**Files:**
- Create: `Cargo.toml`, `clippy.toml`, `rust-toolchain.toml`, `.gitignore`, `LICENSE`, `NOTICE.md`, `scripts/check.sh`, `dev/compose.yaml`, `dev/init.sql`, `crates/domain/Cargo.toml`, `crates/domain/src/lib.rs`

**Interfaces:**
- Produces: workspace with `members = ["crates/*", "bins/*"]`, `resolver = "3"`; `[workspace.dependencies]` pinning: tokio 1.54 (`rt-multi-thread`, `macros`, `time`), reqwest 0.13, serde 1 (`derive`), serde_json 1, csv 1.4, zip 9.9 (`default-features = false`, `features = ["deflate"]`), sha2 0.11, hex 0.4, sqlx 0.9.1, thiserror 2, tracing 0.1, tracing-subscriber 0.3 (`json`, `env-filter`), wiremock 0.6, testcontainers-modules 0.15 (`postgres`).
- Produces: local Postgres at `postgres://wowbot_ingest:wowbot_ingest@localhost:5433/wowbot` with roles `wowbot_ingest` (owner of database `wowbot`) and `wowbot_bot` (password `wowbot_bot`, login, no other rights).

- [ ] **Step 1: Initialise git and write the workspace files**

`git init -b main`. Write the files above. `rust-toolchain.toml`: channel `1.100`, components `rustfmt`, `clippy`. `.gitignore`: `target/`, `.env`. `LICENSE`: the GPL-3.0 text from `https://www.gnu.org/licenses/gpl-3.0.txt`. `NOTICE.md`: credits Polestar forever-db (GPL-3.0; steps CC BY 4.0) and Polestar's item database (GPL-3.0) with `https://github.com/fitzforge/polestar`, wago.tools as the source of Blizzard client tables, and "World of Warcraft and its data belong to Blizzard Entertainment." `crates/domain/src/lib.rs`: crate doc comment only. `dev/compose.yaml`: service `postgres`, image `postgres:17`, port `5433:5432`, env `POSTGRES_USER=wowbot_ingest`, `POSTGRES_PASSWORD=wowbot_ingest`, `POSTGRES_DB=wowbot`, mounts `dev/init.sql` into `/docker-entrypoint-initdb.d/`. `dev/init.sql`: `CREATE ROLE wowbot_bot LOGIN PASSWORD 'wowbot_bot';`.

`scripts/check.sh` (`set -euo pipefail`): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

- [ ] **Step 2: Prove the lints bite**

Temporarily add `pub fn probe() -> i32 { Some(1).unwrap() }` to `crates/domain/src/lib.rs`.
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: FAIL with `used `unwrap()` on an `Option` value` (`clippy::unwrap_used`). Remove the probe.

- [ ] **Step 3: Check everything passes and Postgres starts**

Run: `scripts/check.sh && docker compose -f dev/compose.yaml up -d && psql postgres://wowbot_bot:wowbot_bot@localhost:5433/wowbot -c 'select 1'`
Expected: check passes; psql prints `1`.

- [ ] **Step 4: Commit**

```bash
git add -A && git commit -m "chore: workspace, strict lints, licence, local Postgres"
```

---

### Task 2: Domain identifiers, client builds, versions, money

**Files:**
- Create: `crates/domain/src/ids.rs`, `build.rs`, `versions.rs`, `money.rs`; modify `lib.rs` (modules + re-exports)

**Interfaces:**
- Produces: newtype IDs, each `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)] pub struct X(u32)` with `pub const fn new(u32) -> Self` and `pub const fn get(self) -> u32`: `ItemId, QuestId, NpcId, ObjectId, MapId, UiMapId, AreaId, FactionId, SpellId, IconFileId`. One `macro_rules!` generates them.
- Produces: `ClientBuild` (`Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord`) holding four `u32` parts; `ClientBuild::parse(&str) -> Result<ClientBuild, ParseBuildError>`; `impl Display` (`1.60.1.71346`). Ordering is numeric per part.
- Produces: `ForeverDbVersion(String)` (e.g. `2026.12.1`) with `parse_tag(tag: &str) -> Option<Self>` (accepts only `data-v<version>`) and `tag(&self) -> String`; `ItemDbCommit(String)` with `parse(&str) -> Option<Self>` (exactly 40 lowercase hex chars); `SourceVersions { forever_db: ForeverDbVersion, item_db: ItemDbCommit }` (`Debug, Clone, PartialEq, Eq`).
- Produces: `Money(u64)` copper with `copper(self) -> u64`.

- [ ] **Step 1: Write the failing tests** (in each module's `#[cfg(test)] mod tests`)

```rust
#[test] fn build_parses_and_orders_numerically() {
    let a = ClientBuild::parse("1.60.1.9").unwrap();
    let b = ClientBuild::parse("1.60.1.10").unwrap();
    assert!(a < b);
    assert_eq!(b.to_string(), "1.60.1.10");
}
#[test] fn build_rejects_bad_input() {
    for bad in ["", "1.60.1", "1.60.1.x", "1.60.1.2.3", " 1.60.1.2"] {
        assert!(ClientBuild::parse(bad).is_err(), "{bad}");
    }
}
#[test] fn forever_db_tag_round_trips_and_rejects_other_tags() {
    let v = ForeverDbVersion::parse_tag("data-v2026.12.1").unwrap();
    assert_eq!(v.tag(), "data-v2026.12.1");
    assert!(ForeverDbVersion::parse_tag("lib-v1.2026.10.1").is_none());
    assert!(ForeverDbVersion::parse_tag("v0.4.5").is_none());
}
#[test] fn item_db_commit_requires_40_lowercase_hex() {
    assert!(ItemDbCommit::parse("a0e7745a0a2c07dce88ecc27cc72df2747655854").is_some());
    assert!(ItemDbCommit::parse("a0e7745").is_none());
    assert!(ItemDbCommit::parse("A0E7745A0A2C07DCE88ECC27CC72DF2747655854").is_none());
}
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p wowbot-domain`
Expected: FAIL to compile (types not defined).

- [ ] **Step 3: Implement the types listed under Interfaces**

- [ ] **Step 4: Run tests and check**

Run: `scripts/check.sh`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(domain): ids, client builds, source versions, money"
```

---

### Task 3: Domain entities and the catalog

**Files:**
- Create: `crates/domain/src/item.rs`, `npc.rs`, `object.rs`, `quest.rs`, `source.rs`, `names.rs`, `catalog.rs`; modify `lib.rs`

**Interfaces:**
- Produces (`item.rs`):
  - `Quality` enum `Poor=0, Common=1, Uncommon=2, Rare=3, Epic=4, Legendary=5, Artifact=6, Heirloom=7`, `impl TryFrom<u8>`.
  - `Bonding` enum `OnPickup=1, OnEquip=2, OnUse=3, Quest=4`, `impl TryFrom<u8>` (0 means none: callers map 0 to `None` before converting).
  - `StatKey` enum, 29 variants in this order: `Str, Agi, Sta, Int, Spi, Armor, Health, Mana, Ap, Rap, Sp, SpArcane, SpFire, SpFrost, SpHoly, SpNature, SpShadow, Heal, Crit, Hit, SpellCrit, SpellHit, Mp5, Hp5, Defense, Dodge, Parry, Block, BlockValue`; `pub const fn key(self) -> &'static str` returning the Polestar key (`str` ... `blockValue`, with `mp5`, `hp5`); `pub fn from_key(&str) -> Option<Self>` (inverse); `pub const fn is_percent(self) -> bool` (true for `Crit, Hit, SpellCrit, SpellHit, Dodge, Parry, Block`).
  - `Hundredths(pub i32)` with `from_decimal(f64) -> Option<Self>` (rounds `v * 100`, `None` if not finite or out of `i32` range) and `get(self) -> i32`.
  - `WeaponDamage { min: u32, max: u32, speed_ms: u32 }`, `RequiredSkill { line: u16, rank: u16 }`,
    `ItemStats { values: Vec<(StatKey, Hundredths)>, weapon: Option<WeaponDamage>, unique: bool, class_mask: Option<u32>, required_skill: Option<RequiredSkill> }`.
  - `StatsSource { Forever, Era, None }` with `as_str()` -> `"forever" | "era" | "none"`.
  - `EffectTrigger { Use, ChanceOnHit }` with `from_client(trigger_type: u8) -> Option<Self>` (0 → `Use`, 2 → `ChanceOnHit`, else `None`) and `as_str()` -> `"use" | "chance_on_hit"`.
  - `ItemEffectLine { n: u8, trigger: EffectTrigger, spell: SpellId, spell_name: String }`.
  - `IconName(String)` (private field) with `as_str(&self) -> &str` and `from_file_name(&str) -> Option<Self>`: lowercases and strips a case-insensitive `.blp` suffix; `None` for empty results.
  - `Item { id: ItemId, name: Option<String>, quest_item: bool, inventory_type: u8, item_level: Option<u16>, required_level: Option<u8>, quality: Option<Quality>, class_id: Option<u8>, subclass_id: Option<u8>, bonding: Option<Bonding>, sell_price: Option<Money>, flavour: Option<String>, starts_quest: Option<QuestId>, icon: Option<IconName>, stats: Option<ItemStats>, stats_source: StatsSource, effects: Vec<ItemEffectLine> }`.
- Produces (`npc.rs`, `object.rs`): `NpcRank` enum `Normal=0, Elite=1, RareElite=2, Boss=3, Rare=4` with `TryFrom<u8>`; `Npc { id: NpcId, name: Option<String>, subname: Option<String>, level_min: Option<u16>, level_max: Option<u16>, rank: Option<NpcRank>, faction_template: Option<u32> }`; `GameObject { id: ObjectId, name: Option<String>, object_type: Option<u32> }`.
- Produces (`quest.rs`): `Side { Both=0, Alliance=1, Horde=2 }`; `Quest { id, title: Option<String>, level: Option<u16>, min_level: Option<u16>, races: u32, classes: u32, side: Side, xp: Option<u32>, money: Option<Money>, quest_type: Option<u32>, zone_area: Option<AreaId>, repeatable: bool }`; `QuestParty { Npc(NpcId), Object(ObjectId), Item(ItemId) }` with `kind() -> &'static str` and `entity_id() -> u32`; `QuestStart { quest: QuestId, by: QuestParty }`; `QuestEnd { quest: QuestId, by: QuestParty }`; `ObjectiveKind { Kill, Item, Object, Event, Talk }`; `QuestObjective { quest, n: u16, kind: ObjectiveKind, target: Option<u32>, count: Option<u32> }`; `PrereqMode { All, Any }`; `QuestPrereq { quest, pre: QuestId, mode: PrereqMode, breadcrumb: bool }`; `RewardKind { Item, Choice, Rep }`; `QuestReward { quest, kind: RewardKind, id: u32, count: i32 }` (negative counts are reputation losses); `QuestStep { id: String, quest: QuestId, n: u16, action: String, text: Option<String> }`. Each kind enum has `as_str()` returning the forever-db spelling (`"kill"`, `"choice"`, `"all"`...).
- Produces (`source.rs`): `SourceRef { Npc(NpcId), Object(ObjectId), Item(ItemId) }` with `kind()`/`entity_id()` like `QuestParty`; `ChanceTenths(pub u16)` with `from_percent(f64) -> Option<Self>` (rounds `v * 10`, `None` if negative, not finite, or above 1000); `ItemSource { item: ItemId, from: SourceRef, chance: Option<ChanceTenths> }`.
- Produces (`names.rs`): `NamedZone { ui_map: UiMapId, map: MapId, name: String }`, `NamedArea { id: AreaId, name: String }`, `NamedFaction { id: FactionId, name: String }`, `NamedMap { id: MapId, name: String }`.
- Produces (`catalog.rs`): `CatalogData` (`Default`) with `pub` `Vec` fields `items, npcs, objects, quests, quest_starts, quest_ends, quest_objectives, quest_prereqs, quest_rewards, quest_steps, item_sources, spawns (Vec<world::Spawn>, Task 4), zones, areas, factions, maps`; `RowCounts(pub BTreeMap<String, u64>)` with `get(&str) -> u64`; `CatalogData::counts(&self) -> RowCounts` with keys `item, item_stat, item_effect_line, item_source, npc, object, spawn, quest, quest_start, quest_end, quest_objective, quest_prereq, quest_reward, quest_step, zone, area, faction, map` (`item_stat` = total stat values across items; `item_effect_line` = total effects).

(`spawns` is declared in Task 4; in this task add the field as `Vec<crate::world::Spawn>` with a placeholder `world.rs` holding only the `Spawn` struct from Task 4's Interfaces.)

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn stat_keys_round_trip_through_polestar_keys() {
    for k in StatKey::ALL { assert_eq!(StatKey::from_key(k.key()), Some(k)); }
    assert_eq!(StatKey::from_key("mp5"), Some(StatKey::Mp5));
    assert_eq!(StatKey::from_key("resFire"), None);
}
#[test] fn hundredths_round_half_away() {
    assert_eq!(Hundredths::from_decimal(0.43).unwrap().get(), 43);
    assert_eq!(Hundredths::from_decimal(10.0).unwrap().get(), 1000);
    assert!(Hundredths::from_decimal(f64::NAN).is_none());
}
#[test] fn icon_names_are_lowercased_without_extension() {
    assert_eq!(IconName::from_file_name("INV_Stone_06.blp").unwrap().as_str(), "inv_stone_06");
    assert_eq!(IconName::from_file_name("Spell_Holy_Heal.BLP").unwrap().as_str(), "spell_holy_heal");
    assert!(IconName::from_file_name(".blp").is_none());
}
#[test] fn effect_triggers_map_client_values() {
    assert_eq!(EffectTrigger::from_client(0), Some(EffectTrigger::Use));
    assert_eq!(EffectTrigger::from_client(2), Some(EffectTrigger::ChanceOnHit));
    assert_eq!(EffectTrigger::from_client(1), None);
}
#[test] fn chance_tenths_bounds() {
    assert_eq!(ChanceTenths::from_percent(6.6).unwrap().0, 66);
    assert!(ChanceTenths::from_percent(-0.1).is_none());
    assert!(ChanceTenths::from_percent(100.1).is_none());
}
#[test] fn counts_sum_child_rows() {
    let mut c = CatalogData::default();
    c.items = vec![item_with_stats(1, 3), item_with_stats(2, 1)]; // test helper: n stat values
    let n = c.counts();
    assert_eq!((n.get("item"), n.get("item_stat"), n.get("npc")), (2, 4, 0));
    assert_eq!(n.0.len(), 18);
}
```

(`StatKey::ALL: [StatKey; 29]` is part of the interface.)

- [ ] **Step 2: Run to verify they fail** — `cargo test -p wowbot-domain`: FAIL to compile.
- [ ] **Step 3: Implement the types listed under Interfaces.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `git commit -am "feat(domain): entities and catalog"` (after `git add -A`).

---

### Task 4: Locating spawns on in-game maps

**Files:**
- Modify: `crates/domain/src/world.rs`

**Interfaces:**
- Produces: `SpawnKind { Npc, Object }` with `as_str()`; `MapFrame { ui_map: UiMapId, map: MapId, left: f64, right: f64, top: f64, bottom: f64 }`; `Location { ui_map: UiMapId, x_pct: f64, y_pct: f64 }`; `Spawn { kind: SpawnKind, entity_id: u32, n: u32, map: MapId, x: f64, y: f64, z: Option<f64>, location: Option<Location> }`; `pub fn locate(map: MapId, x: f64, y: f64, frames: &[MapFrame]) -> Option<Location>`.

forever-db coordinates: `x` points north, `y` points west. A frame contains a point when `bottom <= x <= top` and `right <= y <= left` on the same `map`. Pick the containing frame with the smallest area `(top - bottom) * (left - right)`. Then `x_pct = (left - y) / (left - right) * 100`, `y_pct = (top - x) / (top - bottom) * 100`, both rounded to one decimal.

- [ ] **Step 1: Write the failing tests**

```rust
fn f(ui: u32, map: u32, l: f64, r: f64, t: f64, b: f64) -> MapFrame { /* builds a frame */ }
#[test] fn locates_a_real_spawn() {
    // forever-db 2026.12.1: ui_map 1411 and 1412 on map 1, npc 2 spawn 1.
    let frames = [f(1411, 1, -1962.5, -7250.0, 1808.333, -1716.667),
                  f(1412, 1, 2479.167, -3675.0, 266.666, -3835.416)];
    let loc = locate(MapId::new(1), 1480.5, -4405.5, &frames).unwrap();
    assert_eq!(loc.ui_map, UiMapId::new(1411));
    assert!((loc.x_pct - 46.2).abs() < 1e-9 && (loc.y_pct - 9.3).abs() < 1e-9);
}
#[test] fn prefers_the_smallest_containing_frame() {
    let frames = [f(10, 0, 100.0, -100.0, 100.0, -100.0), f(11, 0, 10.0, -10.0, 10.0, -10.0)];
    assert_eq!(locate(MapId::new(0), 0.0, 0.0, &frames).unwrap().ui_map, UiMapId::new(11));
}
#[test] fn ignores_other_maps_and_outside_points() {
    let frames = [f(10, 0, 100.0, -100.0, 100.0, -100.0)];
    assert!(locate(MapId::new(1), 0.0, 0.0, &frames).is_none());
    assert!(locate(MapId::new(0), 500.0, 0.0, &frames).is_none());
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-domain world` — FAIL.
- [ ] **Step 3: Implement `locate` and the types.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(domain): locate spawns on map frames`.

---

### Task 5: Ingest core: source records, ports and build choice

**Files:**
- Create: `crates/ingest/Cargo.toml` (package `wowbot-ingest-core`), `src/lib.rs`, `src/records.rs`, `src/ports.rs`, `src/builds.rs`, `src/error.rs`

**Interfaces:**
- Consumes: everything from Tasks 2–4.
- Produces (`records.rs`), plain structs with `pub` fields:
  - `FdbItem { id: ItemId, name: Option<String>, quest_item: bool }`
  - `ForeverDbData { version: ForeverDbVersion, client_build: ClientBuild, items: Vec<FdbItem>, npcs: Vec<Npc>, objects: Vec<GameObject>, quests: Vec<Quest>, quest_starts: Vec<QuestStart>, quest_ends: Vec<QuestEnd>, quest_objectives: Vec<QuestObjective>, quest_prereqs: Vec<QuestPrereq>, quest_rewards: Vec<QuestReward>, quest_steps: Vec<QuestStep>, item_sources: Vec<ItemSource>, spawns: Vec<Spawn> /* location None */, map_frames: Vec<MapFrame> }`
  - `PolestarItem { id: ItemId, inventory_type: u8, item_level: u16, required_level: u8, quality: Quality, class_id: u8, subclass_id: u8, stats: ItemStats }`
  - `ItemDbData { commit: ItemDbCommit, base: Vec<PolestarItem>, forever: Vec<PolestarItem> }`
  - `ClientItemRow { id: ItemId, inventory_type: u8, item_level: u16, required_level: u8, quality: Option<Quality>, bonding: Option<Bonding>, sell_price: Money, flavour: Option<String>, starts_quest: Option<QuestId> }`
  - `ClientItemClass { id: ItemId, class_id: u8, subclass_id: u8, icon_file: Option<IconFileId> }`
  - `ClientItemEffect { item: ItemId, trigger_type: u8, spell: SpellId }`
  - `ForeverClientTables { build: ClientBuild, items: Vec<ClientItemRow>, item_classes: Vec<ClientItemClass>, effects: Vec<ClientItemEffect>, spell_names: Vec<(SpellId, String)>, icon_files: Vec<(IconFileId, String)> /* FileName of Interface\ICONS\ entries only */, zones: Vec<(UiMapId, String)>, maps: Vec<NamedMap>, areas: Vec<NamedArea>, factions: Vec<NamedFaction> }`
  - `EraClientTables { build: ClientBuild, items: Vec<ClientItemRow>, effects: Vec<ClientItemEffect>, spell_names: Vec<(SpellId, String)> }`
- Produces (`error.rs`): `SourceError` (`Http { url: String, message: String }`, `Status { url: String, status: u16 }`, `Checksum { file: String }`, `Parse { what: String, line: Option<usize>, message: String }`, `UnsupportedSchema(u32)`, `NoBuilds { product: &'static str }`); `WriteError(String)` (`#[error("database: {0}")]`); `AlertError(String)`.
- Produces (`ports.rs`):

```rust
pub enum Product { Forever, ClassicEra }
pub trait ForeverDbSource: Send + Sync {
    fn latest_version(&self) -> impl Future<Output = Result<ForeverDbVersion, SourceError>> + Send;
    fn load(&self, v: &ForeverDbVersion) -> impl Future<Output = Result<ForeverDbData, SourceError>> + Send;
}
pub trait ItemStatsSource: Send + Sync {
    fn latest_version(&self) -> impl Future<Output = Result<ItemDbCommit, SourceError>> + Send;
    fn load(&self, v: &ItemDbCommit) -> impl Future<Output = Result<ItemDbData, SourceError>> + Send;
}
pub trait ClientTablesSource: Send + Sync {
    fn builds(&self, p: Product) -> impl Future<Output = Result<Vec<ClientBuild>, SourceError>> + Send;
    fn load_forever(&self, b: &ClientBuild) -> impl Future<Output = Result<ForeverClientTables, SourceError>> + Send;
    fn load_era(&self, b: &ClientBuild) -> impl Future<Output = Result<EraClientTables, SourceError>> + Send;
}
pub struct LastRun { pub versions: SourceVersions, pub counts: RowCounts }
pub struct RunRecord { pub versions: Option<SourceVersions>, pub forever_db_client_build: Option<ClientBuild>, pub wowf_build: Option<ClientBuild>, pub era_build: Option<ClientBuild> }
#[derive(Default)] pub struct TableChanges { pub inserted: u64, pub changed: u64, pub removed: u64, pub restored: u64 }
pub struct ApplySummary { pub run_id: i64, pub tables: BTreeMap<&'static str, TableChanges> }
pub enum Stage { Discover, Download, Assemble, Validate, Apply }  // as_str(): "discover", ...
pub struct FailureReason { pub stage: Stage, pub message: String }
pub trait CatalogWriter: Send + Sync {
    fn last_successful(&self) -> impl Future<Output = Result<Option<LastRun>, WriteError>> + Send;
    fn apply(&self, data: &CatalogData, run: &RunRecord) -> impl Future<Output = Result<ApplySummary, WriteError>> + Send;
    /// Records a failed run; returns true the first time this fingerprint is seen.
    fn record_failure(&self, run: &RunRecord, reason: &FailureReason, fingerprint: &str) -> impl Future<Output = Result<bool, WriteError>> + Send;
}
pub struct Alert { pub title: String, pub body: String }
pub trait Alerter: Send + Sync {
    fn alert(&self, a: &Alert) -> impl Future<Output = Result<(), AlertError>> + Send;
}
```

- Produces (`builds.rs`): `enum BuildChoice { Exact(ClientBuild), Older(ClientBuild), Newest(ClientBuild) }` with `build(&self) -> &ClientBuild`; `pub fn choose_build(target: &ClientBuild, available: &[ClientBuild]) -> Option<BuildChoice>` (spec 7.3: exact; else newest older than target; else newest overall; `None` if empty).

- [ ] **Step 1: Write the failing tests for `choose_build`**

```rust
fn b(s: &str) -> ClientBuild { ClientBuild::parse(s).unwrap() }
#[test] fn exact_build_wins() {
    let c = choose_build(&b("1.60.1.71346"), &[b("1.60.1.71309"), b("1.60.1.71346")]).unwrap();
    assert_eq!(c, BuildChoice::Exact(b("1.60.1.71346")));
}
#[test] fn falls_back_to_newest_older() {
    let c = choose_build(&b("1.60.1.71346"), &[b("1.60.1.71139"), b("1.60.1.71309"), b("1.60.1.71400")]).unwrap();
    assert_eq!(c, BuildChoice::Older(b("1.60.1.71309")));
}
#[test] fn falls_back_to_newest_when_all_are_newer() {
    assert_eq!(choose_build(&b("1.60.1.71346"), &[b("1.60.1.71400")]), Some(BuildChoice::Newest(b("1.60.1.71400"))));
}
#[test] fn none_without_builds() { assert_eq!(choose_build(&b("1.60.1.71346"), &[]), None); }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-ingest-core` — FAIL.
- [ ] **Step 3: Implement records, errors, ports and `choose_build`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(ingest): source records, ports, client build choice`.

---

### Task 6: Assembling the catalog

**Files:**
- Create: `crates/ingest/src/assemble.rs`

**Interfaces:**
- Consumes: Task 5 records.
- Produces: `pub struct Assembled { pub catalog: CatalogData, pub dropped_duplicates: BTreeMap<&'static str, u64> }` and `pub fn assemble(fdb: ForeverDbData, items: ItemDbData, forever: ForeverClientTables, era: EraClientTables) -> Assembled`.

Rules (spec 7.2, 7.3, 7.5):
- One `Item` per forever-db item. Polestar record = `items.forever` entry for the ID, else `items.base` entry. `stats_source` = `Forever` / `Era` / `None` accordingly; `stats` = that record's stats.
- `inventory_type, item_level, required_level, quality, class_id, subclass_id`: Polestar record; else Forever `ClientItemRow` with class/subclass from Forever `ClientItemClass`; else Era `ClientItemRow` with Forever `ClientItemClass`; else `inventory_type = 0` and the rest `None`.
- `bonding, sell_price, flavour, starts_quest`: Forever `ClientItemRow`, else Era row.
- `effects`: if the item has a Forever `ClientItemRow`, Forever effects with Forever spell names; otherwise Era effects with Era spell names. Keep only `EffectTrigger::from_client` hits, drop effects whose spell has no name, order by `(trigger Use before ChanceOnHit, spell id)`, number `n` from 1.
- `icon`: Forever `ClientItemClass.icon_file` looked up in `forever.icon_files`, through `IconName::from_file_name`.
- Spawns: `location = locate(map, x, y, &fdb.map_frames)`.
- Zones: one `NamedZone` per map frame whose `ui_map` has a name in `forever.zones`. Maps, areas, factions pass through.
- Dedupe every list by its natural key, keeping the first row: items/npcs/objects/quests by id; `quest_start`/`quest_end` by `(quest, kind, entity)`; objectives by `(quest, n)`; prereqs by `(quest, pre)`; rewards by `(quest, kind, id)`; steps by `id`; item sources by `(item, kind, entity)`; spawns by `(kind, entity_id, n)`; zones by `ui_map`; areas, factions, maps by id. Count drops per table name (same names as `RowCounts`).

- [ ] **Step 1: Write the failing tests** (small hand-built inputs; a helper `fixture()` returns minimal valid inputs that tests then modify)

```rust
#[test] fn forever_stats_replace_base_stats() { /* item 647 in base (Sta 5) and forever (Str 10): stats == [(Str, 1000)], stats_source Forever */ }
#[test] fn base_stats_used_when_forever_has_none() { /* stats_source Era */ }
#[test] fn item_known_only_to_forever_db_is_kept_with_name_only() {
    // Review Focus 3
    let a = assemble(/* fdb with item 999999 "Mystery", no other source mentions it */);
    let it = a.catalog.items.iter().find(|i| i.id == ItemId::new(999_999)).unwrap();
    assert_eq!(it.name.as_deref(), Some("Mystery"));
    assert_eq!(it.stats_source, StatsSource::None);
    assert_eq!(it.inventory_type, 0);
    assert!(it.stats.is_none() && it.icon.is_none() && it.effects.is_empty());
}
#[test] fn client_fields_prefer_forever_then_era() { /* sell price from Forever row when both exist; from Era row when Forever lacks the item */ }
#[test] fn effects_use_forever_tables_only_when_forever_has_the_item() { /* item with Forever row: Forever spell name; item without: Era spell name; trigger 1 (equip) dropped; unnamed spell dropped; Use ordered before ChanceOnHit */ }
#[test] fn icon_resolves_through_manifest() { /* icon_file 135232 -> "INV_Stone_06.blp" -> "inv_stone_06" */ }
#[test] fn spawns_get_locations() { /* the Task 4 real spawn gets ui_map 1411 */ }
#[test] fn duplicate_keys_keep_first_and_are_counted() {
    // Review Focus 1
    /* two FdbItem rows id 25 ("A" then "B") and two spawns with the same (npc, 2, 1) */
    assert_eq!(item_25.name.as_deref(), Some("A"));
    assert_eq!(a.dropped_duplicates.get("item"), Some(&1));
    assert_eq!(a.dropped_duplicates.get("spawn"), Some(&1));
}
```

Write each test body fully with these values; comments above state the setup and the assertions.

- [ ] **Step 2: Run** `cargo test -p wowbot-ingest-core assemble` — FAIL.
- [ ] **Step 3: Implement `assemble`.** Index the client and Polestar lists into `HashMap`s by ID once, then build each `Item`.
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(ingest): assemble catalog from all sources`.

---

### Task 7: Validation

**Files:**
- Create: `crates/ingest/src/validate.rs`

**Interfaces:**
- Produces: `pub struct ValidationOptions { pub skip_count_check: bool }`; `pub enum ValidationError { CountChanged { table: String, previous: u64, current: u64 }, BelowFloor { table: &'static str, floor: u64, current: u64 }, DanglingNpcSources { fraction_ok: f64 }, LowStatsCoverage { fraction: f64 } }` (`thiserror`, readable messages); `pub fn validate(data: &CatalogData, previous: Option<&RowCounts>, opts: ValidationOptions) -> Result<(), Vec<ValidationError>>` returning every failure, not just the first.

Rules (spec section 9):
- With a previous run and `skip_count_check == false`: for every table whose previous count is above 0, fail if `|current - previous| / previous > 0.10`.
- Without a previous run (always, even with `skip_count_check`): floors `item 10_000`, `npc 10_000`, `quest 4_000`, `spawn 50_000`.
- At least 95% of `item_sources` with `SourceRef::Npc` name an NPC present in `npcs` (skip if there are none).
- At least 90% of items with `inventory_type != 0` have `stats_source != None` (skip if there are none).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn passes_within_ten_percent() { /* previous item 100, current 110 -> Ok */ }
#[test] fn fails_beyond_ten_percent_and_names_the_table() { /* previous 100, current 111 -> CountChanged{table:"item",previous:100,current:111} */ }
#[test] fn skip_flag_skips_only_the_count_rule() { /* skip_count_check + 50% drop + dangling sources -> only DanglingNpcSources */ }
#[test] fn first_run_uses_floors() { /* no previous, 9_999 items -> BelowFloor{table:"item",floor:10_000,current:9_999} */ }
#[test] fn dangling_npc_sources_fail_below_95_percent() { /* 100 npc sources, 94 known -> DanglingNpcSources */ }
#[test] fn stats_coverage_counts_equippable_items_only() { /* 10 equippable (8 with stats) + 100 consumables -> LowStatsCoverage{fraction:0.8} */ }
#[test] fn reports_all_failures_together() { /* two rules broken -> Err(vec of 2) */ }
```

Build test catalogs with a helper that makes N default rows per table.

- [ ] **Step 2: Run** `cargo test -p wowbot-ingest-core validate` — FAIL.
- [ ] **Step 3: Implement `validate`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(ingest): validation rules`.

---

### Task 8: The ingest run

**Files:**
- Create: `crates/ingest/src/run.rs`

**Interfaces:**
- Consumes: ports (Task 5), `assemble` (Task 6), `validate` (Task 7).
- Produces:

```rust
pub struct RunOptions { pub force: bool, pub skip_count_check: bool }
pub enum RunOutcome { Unchanged(SourceVersions), Applied(ApplySummary) }
#[derive(thiserror::Error)] pub enum IngestError {
    #[error("{}: {source}", stage.as_str())] Source { stage: Stage, source: SourceError },
    #[error("validation failed: {0:?}")] Validation(Vec<ValidationError>),
    #[error(transparent)] Write(#[from] WriteError),
}
pub struct Ingest<F, I, C, W, A> { pub forever_db: F, pub item_db: I, pub client: C, pub writer: W, pub alerter: Option<A> }
impl<F: ForeverDbSource, I: ItemStatsSource, C: ClientTablesSource, W: CatalogWriter, A: Alerter> Ingest<F, I, C, W, A> {
    pub async fn run(&self, opts: RunOptions) -> Result<RunOutcome, IngestError>;
}
```

Flow (spec 9): latest versions (stage discover) → `last_successful`; if versions equal and not `force` → `Unchanged` (log at info, touch nothing) → load forever-db and item db (download) → `builds(Forever)` → `choose_build` with forever-db's `client_build` (log a warning unless `Exact`; `NoBuilds` error if `None`) → `builds(ClassicEra)` newest (`NoBuilds` if empty) → `load_forever`, `load_era` (download) → `assemble` (stage assemble; log `dropped_duplicates` at warn if any) → `validate` (stage validate) → `apply` (stage apply) → `Applied`.

On any failure after the run starts: build a `FailureReason` from the stage and the error's `Display`; fingerprint = `"{forever_db}|{item_db}|{stage}|{message}"` (versions `-` when unknown); `record_failure`; if it returns `true` and an alerter is configured, send `Alert { title: "wowbot ingest failed at <stage>", body }` where `body` names the versions, the message, and the line ``kubectl -n wowbot create job --from=cronjob/wowbot-ingest-force manual-$(date +%Y%m%d%H%M)``. A failure to record or to alert is logged at error and does not replace the original error, which is returned.

- [ ] **Step 1: Write the failing tests** with in-memory fakes in `run.rs`'s test module (`FakeFdb`, `FakeItems`, `FakeClient` returning canned data or a canned `SourceError`; `FakeWriter` recording calls in a `Mutex<Vec<...>>` and returning `true` from `record_failure` the first time a fingerprint is seen; `FakeAlerter` recording alerts). Canned data must pass validation (enough rows for the floors).

```rust
#[tokio::test] async fn unchanged_versions_touch_nothing() { /* last == latest -> Unchanged; writer.apply never called; no load calls */ }
#[tokio::test] async fn force_applies_even_when_unchanged() { /* -> Applied; apply called once */ }
#[tokio::test] async fn new_version_applies_with_chosen_builds() { /* RunRecord has wowf_build 1.60.1.71309 when fdb build is 71346 and only 71309 exists */ }
#[tokio::test] async fn failed_download_records_and_alerts_once() {
    // Review Focus 5
    /* client.load_forever returns Status{url, status:500} */
    let e1 = ingest.run(opts).await.unwrap_err();
    assert!(matches!(e1, IngestError::Source { stage: Stage::Download, .. }));
    let e2 = ingest.run(opts).await.unwrap_err();
    assert!(matches!(e2, IngestError::Source { .. }));
    assert_eq!(writer.apply_calls(), 0);
    assert_eq!(writer.failures().len(), 2);
    assert_eq!(alerter.sent().len(), 1);
    assert!(alerter.sent()[0].body.contains("create job --from=cronjob/wowbot-ingest-force"));
}
#[tokio::test] async fn validation_failure_is_reported_with_all_errors() { /* previous counts far off -> Validation(errors) with stage validate recorded */ }
#[tokio::test] async fn alert_failure_does_not_mask_the_error() { /* alerter errors -> still the original IngestError */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-ingest-core run` — FAIL.
- [ ] **Step 3: Implement `Ingest::run`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(ingest): run orchestration with failure alerts`.

---

### Task 9: Polestar adapter: GitHub client and forever-db

**Files:**
- Create: `crates/adapter-polestar/Cargo.toml`, `src/lib.rs`, `src/github.rs`, `src/forever_db.rs`, `src/forever_db_dto.rs`, `tests/forever_db.rs`, `tests/fixtures/forever-db/` (see Step 1)

**Interfaces:**
- Consumes: `ForeverDbSource`, records, `SourceError` (Task 5).
- Produces: `pub struct PolestarConfig { pub api_base: Url, pub raw_base: Url, pub repo: String /* "fitzforge/polestar" */, pub token: Option<String>, pub user_agent: String }`; `pub struct Polestar { .. }` with `pub fn new(cfg: PolestarConfig) -> Result<Self, SourceError>`, implementing `ForeverDbSource` here and `ItemStatsSource` in Task 10. `github.rs` holds the shared client: retrying `get_json<T: DeserializeOwned>(&self, url) -> Result<T, SourceError>` and `get_bytes(&self, url) -> Result<Vec<u8>, SourceError>` (follows redirects; sends `Authorization: Bearer` only to `api_base` when a token is set).

Behaviour:
- `latest_version`: `GET {api_base}/repos/{repo}/releases?per_page=100`; newest (first in the list) whose `tag_name` passes `ForeverDbVersion::parse_tag`.
- `load(v)`: find release `v.tag()`; download its assets `forever-db-{version}.zip` and `SHA256SUMS`; the zip's SHA-256 must equal the line `<hex>  forever-db-{version}.zip` (else `Checksum`); open the zip from memory; read `forever-db/index.json` (`version`, `clientBuild`, `schemaVersion`; only schema `1` accepted, else `UnsupportedSchema`); parse `forever-db/data/<table>.jsonl` for `item, npc, object, quest, quest_start, quest_end, quest_objective, quest_prereq, quest_reward, step, item_source, spawn, ui_map`.
- DTOs (`forever_db_dto.rs`): one serde struct per table with exactly the schema fields (spec 7.1; all non-required fields `Option`); unknown fields are ignored (no `deny_unknown_fields`). Convert to domain types; an out-of-range enum string or number is `Parse { what: "<table>.jsonl", line: Some(n), .. }`. `quest_end.kind` allows `npc`/`object`; `quest_start.kind` also `item`.

- [ ] **Step 1: Build fixtures**

From the real release `data-v2026.12.1` (download with `gh release download data-v2026.12.1 -R fitzforge/polestar -p 'forever-db-2026.12.1.zip'`), make a small fixture folder `tests/fixtures/forever-db/` with `index.json` copied as is and each table trimmed to its first 3 lines, plus these hand-added lines: in `item.jsonl` `{"id":900001,"name":"Quote \" comma , back\\slash \\N 🐉","quest_item":false,"future_field":1}` (Review Focus 2; unknown field); in `quest_reward.jsonl` `{"count":-25,"id":72,"kind":"rep","quest":5}`; in `npc.jsonl` `{"id":900002}` (only the required field). The test builds the zip and its `SHA256SUMS` in memory from this folder.

- [ ] **Step 2: Write the failing tests** (`tests/forever_db.rs`, wiremock serving the releases list, the zip and the sums)

```rust
#[tokio::test] async fn latest_version_skips_non_data_tags() { /* releases: v0.4.5.2, data-v2026.12.1, data-v2026.11.2 -> "2026.12.1" */ }
#[tokio::test] async fn loads_and_converts_every_table() {
    let d = source.load(&v("2026.12.1")).await.unwrap();
    assert_eq!(d.client_build.to_string(), "1.60.1.71346");
    let odd = d.items.iter().find(|i| i.id == ItemId::new(900_001)).unwrap();
    assert_eq!(odd.name.as_deref(), Some("Quote \" comma , back\\slash \\N 🐉"));
    assert!(d.quest_rewards.iter().any(|r| r.count == -25 && r.kind == RewardKind::Rep));
    assert!(d.npcs.iter().any(|n| n.id == NpcId::new(900_002) && n.name.is_none()));
    assert!(!d.spawns.is_empty() && !d.map_frames.is_empty());
}
#[tokio::test] async fn checksum_mismatch_fails() { /* sums file with a wrong hash -> SourceError::Checksum */ }
#[tokio::test] async fn unknown_schema_version_fails() { /* index.json schemaVersion 2 -> UnsupportedSchema(2) */ }
#[tokio::test] async fn bad_enum_reports_table_and_line() { /* spawn kind "vehicle" on line 2 -> Parse{what:"spawn.jsonl", line:Some(2)} */ }
#[tokio::test] async fn retries_server_errors_then_succeeds() { /* releases list 500 twice then 200 -> Ok */ }
```

- [ ] **Step 3: Run** `cargo test -p wowbot-adapter-polestar` — FAIL.
- [ ] **Step 4: Implement the GitHub client and `ForeverDbSource`.**
- [ ] **Step 5: Run** `scripts/check.sh` — PASS.
- [ ] **Step 6: Commit** — `feat(polestar): forever-db releases with checksum and strict schema`.

---

### Task 10: Polestar adapter: item database

**Files:**
- Create: `crates/adapter-polestar/src/item_db.rs`, `src/item_db_parse.rs`, `tests/item_db.rs`, `tests/fixtures/item-db/Items.lua`, `tests/fixtures/item-db/Forever.lua`

**Interfaces:**
- Consumes: `ItemStatsSource`, `PolestarItem`, `ItemDbData`.
- Produces: `impl ItemStatsSource for Polestar`; `pub fn parse_item_db(text: &str, file: &str) -> Result<Vec<PolestarItem>, SourceError>` (pure, in `item_db_parse.rs`).

Behaviour (spec 7.2):
- `latest_version`: `GET {api_base}/repos/{repo}/commits?path=addon/Polestar_ItemDB&per_page=1`; first entry's `sha` through `ItemDbCommit::parse`.
- `load(c)`: `GET {raw_base}/{repo}/{sha}/addon/Polestar_ItemDB/Items.lua` and `.../Forever.lua`; `base` = parse of Items.lua, `forever` = parse of Forever.lua.
- `parse_item_db`: take the text from the first `DB.RegisterChunks(` up to the first following line that is exactly `})`. Inside it, every line matching `^\d+\t` is a record; every other line must be blank, `]],`, or match `^\d+, \d+, \[\[$` or the `RegisterChunks` header line, else `Parse`. Record = `<id>\t<inv> <ilvl> <req> <quality> <class> <subclass> [tokens]`. Token = `^([A-Za-z]+)(-?\d+(?:\.\d+)?)$`; keys: any `StatKey::from_key` key (with `mpr` → `mp5`, `hpr` → `hp5`) into `values` via `Hundredths::from_decimal`; `dmin`, `dmax`, `speed` into `WeaponDamage` (all three required together); `cls` → `class_mask`; `uniq1` → `unique`; `skill` + `skillRank` → `required_skill`. Any other key, a malformed token, a bad number, a duplicate ID or a quality outside `Quality` is `Parse { what: file, line: Some(n), .. }`. If the header contains `count = N`, the parsed record count must equal `N`.

- [ ] **Step 1: Build fixtures**

`Items.lua`: the real file's first 10 lines (header and comments), then one chunk holding these records, then `]],` and `})`, with the header's `count` set to 3:

```
40	8 1 0 1 4 1 armor2
647	17 57 52 4 2 8 dmin112 dmax168 speed2600
776	13 31 26 3 2 15 agi7 dmin17 dmax33 speed1300
```

`Forever.lua`: real header, `DB.RegisterChunks(nil, {`, one chunk with
```
647	17 57 52 4 2 8 str10 dmin155 dmax233 speed3600
867	10 42 37 4 4 2 armor86 ap10 crit1 spellCrit1
812	17 54 49 4 2 10 sta15 int29 spi9 sp50 heal150 mpr4 dmin94 dmax142 speed3100 cls400 uniq1 skill182 skillRank100
```
then `]],`, `})`, and a trailing `DB.RegisterLevelingChunks({ ... }, {` block containing a `60\tLayered Tunic` line (must be ignored).

- [ ] **Step 2: Write the failing tests**

```rust
#[test] fn parses_records_and_tokens() {
    let v = parse_item_db(FOREVER, "Forever.lua").unwrap();
    let destiny = v.iter().find(|i| i.id == ItemId::new(647)).unwrap();
    assert_eq!(destiny.stats.values, vec![(StatKey::Str, Hundredths(1000))]);
    assert_eq!(destiny.stats.weapon, Some(WeaponDamage { min: 155, max: 233, speed_ms: 3600 }));
    let ring = v.iter().find(|i| i.id == ItemId::new(812)).unwrap();
    assert!(ring.stats.values.contains(&(StatKey::Mp5, Hundredths(400))));
    assert_eq!(ring.stats.class_mask, Some(400));
    assert!(ring.stats.unique);
    assert_eq!(ring.stats.required_skill, Some(RequiredSkill { line: 182, rank: 100 }));
    assert_eq!(v.len(), 3); // leveling block ignored
}
#[test] fn header_count_must_match() { /* Items.lua fixture with count = 4 -> Parse */ }
#[test] fn unknown_token_fails_with_line() { /* "resFire5" -> Parse{what:"Forever.lua", line:Some(_)} */ }
#[test] fn weapon_tokens_must_come_together() { /* dmin without speed -> Parse */ }
#[test] fn duplicate_id_fails() { /* two 647 lines -> Parse */ }
#[tokio::test] async fn loads_both_files_at_the_latest_commit() { /* wiremock: commits -> sha; raw files served at that sha; base.len()==3, forever.len()==3, commit matches */ }
```

- [ ] **Step 3: Run** `cargo test -p wowbot-adapter-polestar item_db` — FAIL.
- [ ] **Step 4: Implement `parse_item_db` and `ItemStatsSource`.**
- [ ] **Step 5: Run** `scripts/check.sh` — PASS.
- [ ] **Step 6: Commit** — `feat(polestar): strict item database parser`.

---

### Task 11: wago.tools adapter

**Files:**
- Create: `crates/adapter-wago/Cargo.toml`, `src/lib.rs`, `src/client.rs`, `src/tables.rs`, `tests/wago.rs`, `tests/fixtures/*.csv`

**Interfaces:**
- Consumes: `ClientTablesSource`, `Product`, records.
- Produces: `pub struct WagoConfig { pub base: Url /* https://wago.tools */, pub user_agent: String }`; `pub struct Wago` with `pub fn new(WagoConfig) -> Result<Self, SourceError>` implementing `ClientTablesSource`.

Behaviour (spec 7.3):
- `builds(p)`: `GET {base}/api/builds` (JSON object: product key → array of objects with `version`); key `wowf` for `Forever`, `wow_classic_era` for `ClassicEra`; keep versions that parse as `ClientBuild`.
- Tables: `GET {base}/db2/{Table}/csv?build={build}`, parsed with the `csv` crate by header name (serde row structs with `#[serde(rename = "...")]`; extra columns ignored; a missing required column is `Parse { what: "<Table>.csv", .. }`).
- Columns: `ItemSparse`: `ID, InventoryType, ItemLevel, RequiredLevel, OverallQualityID, Bonding, SellPrice, Description_lang, StartQuestID` (0 bonding / 0 quest / empty description → `None`). `Item`: `ID, ClassID, SubclassID, IconFileDataID` (0 → `None`). Forever effects: `ItemXItemEffect (ItemEffectID, ItemID)` joined to `ItemEffect (ID, TriggerType, SpellID)`. Era effects: `ItemEffect (ParentItemID, TriggerType, SpellID)`. `SpellName (ID, Name_lang)`. `ManifestInterfaceData (ID, FilePath, FileName)`: keep rows whose `FilePath` equals `Interface\ICONS\` ignoring case. `UiMap (ID, Name_lang)`, `Map (ID, MapName_lang)`, `AreaTable (ID, AreaName_lang)`, `Faction (ID, Name_lang)`; skip rows with empty names.
- `load_forever` fetches `ItemSparse, Item, ItemEffect, ItemXItemEffect, SpellName, ManifestInterfaceData, UiMap, Map, AreaTable, Faction`; `load_era` fetches `ItemSparse, ItemEffect, SpellName`. Sequential requests; retry rule from Global Constraints.

- [ ] **Step 1: Build fixtures** — for each table, the real header line from build `1.60.1.71346` (Era tables: `1.15.9.71313`) plus 2–3 real rows (fetch with `curl -A wowbot-dev "https://wago.tools/db2/<Table>/csv?build=<build>" | head -4`), and add to `ItemSparse.csv` one row whose `Description_lang` is `"He said ""hi"", then
left."` (quoted, with an embedded quote, comma and newline: Review Focus 2).

- [ ] **Step 2: Write the failing tests** (wiremock)

```rust
#[tokio::test] async fn lists_builds_per_product() { /* {"wowf":[{"version":"1.60.1.71346"}],"wow_classic_era":[{"version":"1.15.9.71313"}],"wow":[...]} */ }
#[tokio::test] async fn loads_forever_tables() {
    let t = wago.load_forever(&b("1.60.1.71346")).await.unwrap();
    assert!(t.items.iter().any(|r| r.flavour.as_deref() == Some("He said \"hi\", then\nleft.")));
    assert!(t.icon_files.iter().all(|(_, f)| f.to_lowercase().ends_with(".blp")));
    assert!(!t.zones.is_empty() && !t.factions.is_empty());
}
#[tokio::test] async fn era_effects_use_parent_item_id() { /* ParentItemID column -> ClientItemEffect.item */ }
#[tokio::test] async fn missing_column_names_the_table() { /* ItemSparse without ItemLevel -> Parse{what:"ItemSparse.csv"} */ }
#[tokio::test] async fn persistent_server_error_fails_after_three_attempts() {
    // Review Focus 5
    /* SpellName always 500 -> SourceError::Status{status:500}; wiremock saw exactly 3 requests for it */
}
```

- [ ] **Step 3: Run** `cargo test -p wowbot-adapter-wago` — FAIL.
- [ ] **Step 4: Implement the client and table loaders.**
- [ ] **Step 5: Run** `scripts/check.sh` — PASS.
- [ ] **Step 6: Commit** — `feat(wago): client tables from wago.tools`.

---

### Task 12: Postgres schema, migrations and grants

**Files:**
- Create: `crates/adapter-postgres/Cargo.toml`, `migrations/0001_catalog.sql`, `0002_staging.sql`, `0003_meta.sql`, `0004_grants.sql`, `src/lib.rs`, `src/pool.rs`, `tests/common/mod.rs`, `tests/schema.rs`

**Interfaces:**
- Produces: `pub struct PgCatalog { pool: PgPool }` with `pub async fn connect(url: &str) -> Result<Self, WriteError>` and `pub async fn migrate(&self) -> Result<(), WriteError>` (`sqlx::migrate!("./migrations")`). `tests/common/mod.rs`: `async fn test_db() -> (ContainerAsync<Postgres>, PgCatalog)` starting `postgres:17` via testcontainers, creating role `wowbot_bot` with password `wowbot_bot`, then running `migrate`.

Schema (`catalog`; "run cols" = `first_seen_run bigint not null, last_changed_run bigint not null, removed_run bigint null`):

| Table | Primary key | Other columns |
|---|---|---|
| `item` | `id int` | `name text, quest_item bool not null, inventory_type smallint not null, item_level smallint, required_level smallint, quality smallint, class_id smallint, subclass_id smallint, bonding smallint, sell_price_copper bigint, flavour text, starts_quest int, icon_name text, stats_source text not null, damage_min int, damage_max int, speed_ms int, is_unique bool not null, class_mask int, required_skill_line smallint, required_skill_rank smallint`, run cols |
| `npc` | `id int` | `name text, subname text, level_min smallint, level_max smallint, rank smallint, faction_template int`, run cols |
| `object` | `id int` | `name text, object_type int`, run cols |
| `quest` | `id int` | `title text, level smallint, min_level smallint, races int not null, classes int not null, side smallint not null, xp int, money_copper bigint, quest_type int, zone_area int, repeatable bool not null`, run cols |
| `item_stat` | `(item_id int, stat text)` | `hundredths int not null` |
| `item_effect_line` | `(item_id int, n smallint)` | `trigger text not null, spell_id int not null, spell_name text not null` |
| `item_source` | `(item_id int, kind text, source_id int)` | `chance_tenths smallint`; index `(kind, source_id)` |
| `spawn` | `(kind text, entity_id int, n int)` | `map_id int not null, x double precision not null, y double precision not null, z double precision, ui_map_id int, map_x_pct double precision, map_y_pct double precision`; index `(ui_map_id)` |
| `quest_start`, `quest_end` | `(quest_id int, kind text, entity_id int)` | index `(kind, entity_id)` |
| `quest_objective` | `(quest_id int, n smallint)` | `kind text not null, target int, count int` |
| `quest_prereq` | `(quest_id int, pre_id int)` | `mode text not null, breadcrumb bool not null`; index `(pre_id)` |
| `quest_reward` | `(quest_id int, kind text, entity_id int)` | `count int not null`; index `(kind, entity_id)` |
| `quest_step` | `id text` | `quest_id int not null, n smallint not null, action text not null, text text`; index `(quest_id)` |
| `zone` | `ui_map_id int` | `map_id int not null, name text not null` |
| `area`, `faction`, `map` | `id int` | `name text not null` |

No foreign keys between catalog tables (upstream references may dangle; validation bounds that). `0002_staging.sql`: `CREATE SCHEMA staging` and an `UNLOGGED` twin of each table with the same columns **minus the run cols** and the same primary key. `0003_meta.sql`: `meta.ingest_runs (id bigserial primary key, started_at timestamptz not null default now(), finished_at timestamptz, outcome text not null check (outcome in ('applied','failed')), forever_db_version text, forever_db_client_build text, wowf_build text, era_build text, item_db_commit text, stage text, error text, row_counts jsonb, changes jsonb)`; `meta.catalog_change (run_id bigint not null references meta.ingest_runs, kind text not null, entity_id int not null, change text not null check (change in ('added','changed','removed','restored')), primary key (run_id, kind, entity_id))`; `meta.alerted_failure (fingerprint text primary key, first_seen timestamptz not null default now())`. `0004_grants.sql`: if role `wowbot_bot` exists (`DO` block), `GRANT USAGE ON SCHEMA catalog TO wowbot_bot`, `GRANT SELECT ON ALL TABLES IN SCHEMA catalog TO wowbot_bot`, `ALTER DEFAULT PRIVILEGES IN SCHEMA catalog GRANT SELECT ON TABLES TO wowbot_bot`, and `REVOKE ALL ON SCHEMA staging, meta FROM PUBLIC`.

- [ ] **Step 1: Write the failing tests** (`tests/schema.rs`)

```rust
#[tokio::test] async fn migrations_apply_twice_cleanly() { /* migrate() a second time -> Ok */ }
#[tokio::test] async fn bot_role_can_read_catalog_only() {
    /* connect as wowbot_bot to the container */
    assert!(sqlx::query("select count(*) from catalog.item").execute(&bot).await.is_ok());
    assert!(sqlx::query("insert into catalog.area (id, name) values (1, 'x')").execute(&bot).await.is_err());
    assert!(sqlx::query("select count(*) from staging.item").execute(&bot).await.is_err());
    assert!(sqlx::query("select count(*) from meta.ingest_runs").execute(&bot).await.is_err());
}
```

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-postgres --test schema` — FAIL.
- [ ] **Step 3: Write the migrations, `connect` and `migrate`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS (Docker running).
- [ ] **Step 5: Commit** — `feat(postgres): catalog, staging and meta schemas with read-only bot role`.

---

### Task 13: Postgres writer: staging load, graceful upsert, run records

**Files:**
- Create: `crates/adapter-postgres/src/stage.rs`, `src/apply.rs`, `src/apply_sql.rs`, `src/runs.rs`, `tests/apply.rs`

**Interfaces:**
- Consumes: `CatalogWriter`, `CatalogData`, `RunRecord`, `ApplySummary`, `TableChanges`, `LastRun`, `FailureReason`.
- Produces: `impl CatalogWriter for PgCatalog`.

Behaviour (spec 8, "Graceful upserts"):
- `apply`, all in one transaction:
  1. Insert the `meta.ingest_runs` row (`outcome 'applied'`, versions and builds) and take its `id` as the run id.
  2. `TRUNCATE` every `staging` table; load each from `CatalogData` with `INSERT INTO staging.<t> SELECT * FROM UNNEST($1::int[], $2::text[], ...)` in chunks of 10,000 rows (typed arrays, no text escaping).
  3. Entity tables (`item`, `npc`, `object`, `quest`), each in this order, using the run id as `$1`:
     - restore: `UPDATE catalog.<t> c SET removed_run = NULL, last_changed_run = $1 FROM staging.<t> s WHERE c.<key> = s.<key> AND c.removed_run IS NOT NULL RETURNING c.<key>` → `restored`, change `restored`;
     - upsert:
       ```sql
       INSERT INTO catalog.<t> (<cols>, first_seen_run, last_changed_run)
       SELECT <cols>, $1, $1 FROM staging.<t>
       ON CONFLICT (<key>) DO UPDATE SET <col> = EXCLUDED.<col>, ..., last_changed_run = $1
       WHERE (catalog.<t>.<col>, ...) IS DISTINCT FROM (EXCLUDED.<col>, ...)
       RETURNING <key>, (xmax = 0) AS inserted
       ```
       → `inserted` / `changed`, changes `added` / `changed` (a row restored in the previous statement with different values is also `changed`; `catalog_change` keeps one row per entity: on key conflict keep `restored`);
     - soft-delete: `UPDATE catalog.<t> SET removed_run = $1, last_changed_run = $1 WHERE removed_run IS NULL AND NOT EXISTS (SELECT 1 FROM staging.<t> s WHERE s.<key> = catalog.<t>.<key>) RETURNING <key>` → `removed`, change `removed`.
  4. Child and name tables (`item_stat, item_effect_line, item_source, spawn, quest_start, quest_end, quest_objective, quest_prereq, quest_reward, quest_step, zone, area, faction, map`): `DELETE` rows whose key is not in staging (→ `removed`), then the same upsert without run columns (→ `inserted` / `changed`). No `catalog_change` rows for these.
  5. Insert `meta.catalog_change` rows; update the run row with `finished_at`, `row_counts` (`CatalogData::counts()` as JSON) and `changes` (the per-table `TableChanges` as JSON); `TRUNCATE` staging; commit.
  The SQL for each table lives in `apply_sql.rs` as `const` strings (one restore/upsert/soft-delete set per entity table, one delete/upsert pair per child table).
- `last_successful`: newest `ingest_runs` row with `outcome = 'applied'` → `LastRun` (versions from its columns, counts from `row_counts`); `None` if none.
- `record_failure`: insert an `ingest_runs` row (`outcome 'failed'`, `stage`, `error`, whatever versions are known, `finished_at = now()`); then `INSERT INTO meta.alerted_failure (fingerprint) VALUES ($1) ON CONFLICT DO NOTHING` and return whether a row was inserted.

- [ ] **Step 1: Write the failing tests** (`tests/apply.rs`; helper `catalog(n)` builds a small valid `CatalogData`; helper `col(&pool, sql) -> i64`)

```rust
#[tokio::test] async fn first_apply_inserts_everything() { /* every TableChanges.inserted == counts; catalog_change has one 'added' per entity */ }
#[tokio::test] async fn identical_reapply_changes_nothing() {
    // Review Focus 4
    let first = db.apply(&data, &run).await.unwrap();
    let second = db.apply(&data, &run).await.unwrap();
    assert!(second.tables.values().all(|t| t.inserted + t.changed + t.removed + t.restored == 0));
    assert_eq!(col(&pool, "select max(last_changed_run) from catalog.item").await, first.run_id);
    assert_eq!(col(&pool, &format!("select count(*) from meta.catalog_change where run_id = {}", second.run_id)).await, 0);
}
#[tokio::test] async fn changed_row_is_updated_and_logged() { /* rename item 25 -> item.changed == 1, its last_changed_run == second run, change 'changed' */ }
#[tokio::test] async fn missing_entity_is_soft_deleted_then_restored() { /* drop npc 6 -> removed_run set, row still there; add it back -> removed_run NULL, change 'restored' */ }
#[tokio::test] async fn missing_child_rows_are_deleted() { /* drop one item_source -> row gone, item_source.removed == 1 */ }
#[tokio::test] async fn awkward_text_round_trips() {
    // Review Focus 2
    let s = "Quote \" comma , back\\slash \\N new\nline 🐉";
    /* item name and flavour = s; after apply, select name, flavour -> both == s */
}
#[tokio::test] async fn failed_apply_leaves_catalog_untouched() { /* after a good apply, apply data with two quest_steps sharing one id (possible only by bypassing assemble) -> Err; catalog counts and max(last_changed_run) unchanged; still exactly one 'applied' run row */ }
#[tokio::test] async fn last_successful_reads_back_versions_and_counts() { /* after apply -> Some(LastRun) equal to inputs */ }
#[tokio::test] async fn record_failure_reports_first_occurrence_only() { /* same fingerprint twice -> true then false; two failed run rows */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-postgres --test apply` — FAIL.
- [ ] **Step 3: Implement staging load, apply, `last_successful` and `record_failure`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(postgres): graceful upserts with soft deletes and change log`.

---

### Task 14: Alert webhook adapter

**Files:**
- Create: `crates/adapter-alert-webhook/Cargo.toml`, `src/lib.rs`, `tests/webhook.rs`

**Interfaces:**
- Produces: `pub struct DiscordWebhook` with `pub fn new(url: Url, user_agent: &str) -> Result<Self, AlertError>`, implementing `Alerter`: `POST url` with JSON `{"content": "**<title>**\n<body>", "allowed_mentions": {"parse": []}}`; content truncated to 2,000 characters (on a char boundary, ending in `…` when cut); non-2xx is `AlertError`. One attempt, 10 s timeout.

- [ ] **Step 1: Write the failing tests** (wiremock)

```rust
#[tokio::test] async fn posts_content_without_mentions() { /* body JSON matches; allowed_mentions.parse == [] */ }
#[tokio::test] async fn truncates_long_content() { /* 5,000-char body -> content chars == 2000, ends with '…' */ }
#[tokio::test] async fn non_success_is_an_error() { /* 404 -> Err */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-alert-webhook` — FAIL.
- [ ] **Step 3: Implement `DiscordWebhook`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Commit** — `feat(alert): Discord webhook alerter`.

---

### Task 15: The `wowbot-ingest` binary and a real end-to-end run

**Files:**
- Create: `bins/wowbot-ingest/Cargo.toml`, `src/main.rs`, `src/config.rs`; modify `README.md` (create: short "Run the ingest locally" section)

**Interfaces:**
- Consumes: everything above.
- Produces: `Config::from_env(get: impl Fn(&str) -> Option<String>) -> Result<Config, ConfigError>` reading `DATABASE_URL` (required), `INGEST_FORCE`, `INGEST_SKIP_COUNT_CHECK` (`"1"` or `"true"` is on; anything else, or unset, is off), `ALERT_WEBHOOK_URL` (optional), `GITHUB_TOKEN` (optional), `POLESTAR_REPO` (default `fitzforge/polestar`), `GITHUB_API_URL` (default `https://api.github.com`), `GITHUB_RAW_URL` (default `https://raw.githubusercontent.com`), `WAGO_URL` (default `https://wago.tools`).

`main`: `fn main() -> ExitCode`; JSON `tracing` to stdout with `RUST_LOG` (default `info`); a panic hook that logs the panic at error; a tokio multi-thread runtime built with `Builder` (no `#[tokio::main]`); `migrate()`, then `Ingest::run`; log the outcome (`Unchanged` with versions, or `Applied` with per-table changes); exit `0` on `Unchanged`/`Applied`, `1` on any error (config errors included, logged, never printed with secrets).

- [ ] **Step 1: Write the failing config tests**

```rust
#[test] fn requires_database_url() { assert!(Config::from_env(env(&[])).is_err()); }
#[test] fn flags_and_defaults() {
    let c = Config::from_env(env(&[("DATABASE_URL", "postgres://x"), ("INGEST_FORCE", "1"), ("INGEST_SKIP_COUNT_CHECK", "no")])).unwrap();
    assert!(c.force && !c.skip_count_check);
    assert_eq!(c.polestar_repo, "fitzforge/polestar");
    assert_eq!(c.wago_url.as_str(), "https://wago.tools/");
}
#[test] fn bad_webhook_url_is_rejected() { /* ALERT_WEBHOOK_URL "not a url" -> Err */ }
```

- [ ] **Step 2: Run** `cargo test -p wowbot-ingest` — FAIL.
- [ ] **Step 3: Implement `config.rs` and `main.rs`.**
- [ ] **Step 4: Run** `scripts/check.sh` — PASS.
- [ ] **Step 5: Real run against the local database**

Run: `docker compose -f dev/compose.yaml up -d && DATABASE_URL=postgres://wowbot_ingest:wowbot_ingest@localhost:5433/wowbot cargo run -p wowbot-ingest --release`
Expected: exit 0; log shows `Applied`. Then check:

```bash
psql postgres://wowbot_bot:wowbot_bot@localhost:5433/wowbot -c "select count(*) from catalog.item" -c "select stats_source, count(*) from catalog.item group by 1" -c "select name, damage_min, damage_max, speed_ms from catalog.item where id = 647" -c "select stat, hundredths from catalog.item_stat where item_id = 647"
```

Expected: about 26,000 items; `forever`, `era` and `none` all present; Destiny (647) reads `155 / 233 / 3600` with `str 1000`, matching Polestar's `Forever.lua` at the ingested commit (if Polestar has updated Destiny since 2026-12-12, compare against the file at that commit instead).

- [ ] **Step 6: Re-run twice**

Run the same command again: log shows `Unchanged`, exit 0. Run with `INGEST_FORCE=1`: `Applied` with all-zero changes (Review Focus 4 in the real data).

- [ ] **Step 7: Prove a failure alerts once**

Run with `WAGO_URL=http://127.0.0.1:9 INGEST_FORCE=1` and `ALERT_WEBHOOK_URL` set to a test webhook (or a local `nc -l` listener): exit 1, one failed run row with stage `download`, one alert; run again: second failed row, no second alert.

- [ ] **Step 8: Write the README section** (start Postgres, run the ingest, environment variables, what `INGEST_FORCE` and `INGEST_SKIP_COUNT_CHECK` do) **and commit**

```bash
git add -A && git commit -m "feat: wowbot-ingest binary"
```

# WoW Forever link bot: design

Date: 2026-12-12
Status: draft, awaiting approval

## 1. Intent

When someone posts a Wowhead link for World of Warcraft: Forever in Discord, the bot replies with a
rich view of what the link points to, so nobody has to open a browser. An item shows its stats,
icon and every way to get it. From that view, people can drill into related things (the NPC that
drops it, the quest that rewards it) without leaving Discord.

The data is loaded ahead of time into Postgres from open sources. The bot never calls Wowhead
while running, so it keeps working if Wowhead is slow, changes, or blocks bots.

The project is also an exercise in doing it properly: Rust, hexagonal architecture, strict lints,
no panics in our code, deployed on a locked-down k3s cluster.

## 2. Goals, non-goals, anti-goals

### Goals

- Expand Wowhead Forever links for **items, quests, NPCs and objects** posted in any channel the
  bot can read.
- Item view: name, quality, icon, slot and type, weapon damage and speed, armour, stats,
  requirements, sell price, flavour text, and sources: NPC drops with chance, object drops,
  containers, vendors, quest rewards, the quest it starts.
- Quest, NPC and object views with their key facts and links to related entities.
- Drill-down via select menus. Drill-down replies are **ephemeral** and carry a **Share to channel**
  button that reposts the same view publicly.
- Data refreshes itself when the upstream sources publish a new version, with safety checks.
- Clippy `pedantic` and `nursery` denied, explicit panics denied, `unsafe` forbidden.
- Runs on a single-node k3s VM with Cilium, default-deny networking and hardened pods.
- **Wowhead links are only the first trigger.** How a message asks for an entity is pluggable, so
  another trigger, such as fuzzy name search with `[[dirge]]` or a slash command, bolts on later
  without changing the Discord adapter, the views or the drill-down machinery (see 6.4).

### Non-goals (v1)

- Links for any flavour other than Forever (Classic Era, retail, TBC, ...). They are **ignored
  silently**.
- Spells, achievements, factions, zones as link targets.
- Spell description tokens beyond the subset in 7.4 (conditionals, radii, stacks, proc chance).
- Fuzzy name search (`[[dirge]]`) and slash commands (`/wow thunderfury`). Not built in v1, but the
  seams for them are (6.4), and the bolt-on is sketched there so the v1 shape is checked against it.
- Resistances on items (Polestar's item database does not carry them; client tables lack them for
  Forever-changed items).
- Localisation: English only.
- Horizontal scaling or Discord sharding. One replica.
- Metrics and dashboards. Structured logs only.
- Server hotfix data (the Forever server pushes changes over some client table rows; we only see
  the client tables).

### Anti-goals

- Any runtime dependency on Wowhead's site or APIs. (Loading icon images from Wowhead's image CDN
  is allowed: Discord fetches those, not the bot. See 4.)
- Noisy channels: the bot must not spam replies, ping people, or reply to bots.
- Running third-party code (Lua or otherwise) during ingest. Upstream data is parsed as data only.
- A pod compromise reaching anything beyond the hosts it needs.

## 3. Constraints

- Language: Rust (stable, edition 2024), async on tokio.
- Architecture: hexagonal, enforced by crate boundaries in a Cargo workspace.
- Lints (workspace `Cargo.toml`):

  ```toml
  [workspace.lints.rust]
  unsafe_code = "forbid"

  [workspace.lints.clippy]
  pedantic = { level = "deny", priority = -1 }
  nursery = { level = "deny", priority = -1 }
  unwrap_used = "deny"
  expect_used = "deny"
  panic = "deny"
  todo = "deny"
  unimplemented = "deny"
  unreachable = "deny"
  indexing_slicing = "deny"
  ```

  `clippy.toml` sets `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true`. Every lint
  exception in non-test code uses `#[expect(lint, reason = "...")]`, never a bare `allow`.
- "No panics" means no explicit panics in our code. It cannot cover dependencies. Release builds
  use `panic = "abort"` with a panic hook that logs, so any panic ends the process and Kubernetes
  restarts it.
- TLS via rustls everywhere (no OpenSSL), so the binaries build static against musl.
- Deployment: one new VM running k3s, Cilium as the CNI.
- Licences: forever-db's database tables are GPL-3.0; its `step` and `mechanic` text is CC BY 4.0.
  The repo is licensed **GPL-3.0** and credits Polestar. Views that show quest steps carry an
  attribution line.

## 4. Approaches considered

| Decision | Options | Chosen and why |
|---|---|---|
| Data at runtime | Wowhead tooltip API on demand / **pre-loaded Postgres** | Postgres. No runtime Wowhead dependency, fast, and richer data (drop chances, spawns) than tooltips. |
| Quest, NPC, item-source data | **Polestar forever-db** / QuestieDB / scraping Wowhead | forever-db. Clean JSONL with JSON Schemas, versioned releases with checksums, Forever-specific, built from the game client and open sources. QuestieDB's data is CBOR packed into addon metadata and needs its Lua reader. Scraping is brittle and against the spirit of the anti-goals. |
| Item stats | **Polestar's item database** / client tables via wago.tools with Era fallback / read hotfixes from the user's own client | Polestar's item database: the only automated source that includes Forever's server hotfixes (7.2). Reading the user's client cache is a possible later upgrade. |
| Other item fields, icons, names | **Forever client tables via wago.tools** / Wowhead tooltips | wago.tools: the game's own tables (product `wowf`), as CSV. |
| Discord library | **twilight** / serenity + poise | twilight. Small crates keep the Discord adapter thin; poise's macros pull Discord types into the core. |
| Message format | **Components V2** / classic embeds | Components V2 if twilight supports it at build time, otherwise classic embeds. Rendering sits behind the adapter, so it can change without touching the core. |
| Icons | **zamimg CDN URL** / self-hosted PNGs | CDN URL. Self-hosting can come later behind the same code path. |
| Refresh trigger | **CronJob that checks versions** / KEDA ScaledJob / GitHub webhook | CronJob. Webhooks are impossible (we don't own the upstream repo, and wago.tools has none), so something must poll anyway; KEDA would add a system without adding capability. |
| Postgres | **CloudNativePG, single instance** / plain StatefulSet | CloudNativePG (*builder's call, may change*): declarative roles and backups for little extra effort. |

## 5. Triggers and link handling

v1 has one trigger: Wowhead Forever links. The **Behaviour** rules below are generic and apply to
any future trigger too; the **Recognised URLs** rules are specific to the Wowhead trigger.

### Recognised URLs

Only `wowhead.com` URLs whose first path segment is `forever`:

```
https://www.wowhead.com/forever/item=19019/thunderfury-blessed-blade-of-the-windseeker
https://www.wowhead.com/forever/quest=2
https://wowhead.com/forever/npc=639/edwin-vancleef
https://www.wowhead.com/forever/object=1617
https://www.wowhead.com/forever/de/item=19019     (locale segment allowed, ignored)
```

- Entity kinds: `item`, `quest`, `npc`, `object`. Anything else is ignored.
- `www.` optional, `http` or `https`, trailing slug, query string and fragment ignored.
- Links wrapped in `<...>` (Discord's "suppress preview" syntax) are expanded like any other link
  (decided 2026-12-14).
- URL form confirmed against real links (2026-12-14): `wowhead.com/forever/quest=214/red-silk-bandanas`,
  `/forever/item=6622/sword-of-zeal`, `/forever/npc=15742/colossus-of-ashi`; `/forever/zone=440/tanaris`
  is a non-goal kind and ignored. The parser stays table-driven so new forms are one line.

### Behaviour

- Ignore messages from bots and webhooks.
- Text inside code blocks and inline code is removed before any trigger looks at the message, so
  no trigger ever fires inside code.
- Collect up to **3** distinct entities per message across all triggers, in order of appearance;
  ignore the rest (*builder's call*).
- Unknown IDs (valid link, not in our data) are skipped silently.
- If nothing remains, do nothing.
- Reply to the message (message reference) with mentions disabled (`allowed_mentions` empty).
- The original message is never touched: no preview suppression, edits or deletes. The bot only
  adds its reply (decided 2026-12-14).
- Per-channel cooldown against repeated identical links (*builder's call*, e.g. same entity in the
  same channel within 30 s is not re-expanded).

## 6. Architecture

### 6.1 Workspace layout

```
crates/
  domain/             entity types, IDs, lookups and extractors, view models. No I/O, no async.
  app/                bot use cases + driven ports (traits). Depends on domain only.
  ingest/             ingest use case + its ports (sources, writer, validation).
  adapter-postgres/   implements Catalog (read) and CatalogWriter (ingest), sqlx.
  adapter-discord/    twilight gateway + HTTP; drives app use cases, renders views.
  adapter-polestar/   Polestar repo on GitHub: forever-db releases (download, checksum, JSONL)
                      and the item database files (7.2). One shared GitHub client.
  adapter-wago/       wago.tools build discovery, CSV download and parsing.
bins/
  wowbot/             wires domain + app + adapter-postgres + adapter-discord.
  wowbot-ingest/      wires ingest + source adapters + adapter-postgres.
```

Dependency rule: `domain` depends on nothing in the workspace; `app` and `ingest` depend only on
`domain`; adapters depend on `app` or `ingest` (for the traits) and `domain`; only the bins
depend on adapters. Adapters never depend on each other.

### 6.2 Domain (`domain`)

- Newtype IDs: `ItemId`, `QuestId`, `NpcId`, `ObjectId`, `MapId`, `UiMapId`, `FactionId`, `SpellId`
  (all `u32`).
- `EntityRef` enum: `Item(ItemId) | Quest(QuestId) | Npc(NpcId) | Object(ObjectId)`, and
  `EntityKind` without the ID.
- `Lookup`: what a trigger asks for. v1 has one variant, `Exact(EntityRef)`. Fuzzy search adds
  `Search { text, kind: Option<EntityKind> }` later (6.4); the compiler then points at every place
  that must handle it, which is the intended way to extend it.
- `LookupExtractor` trait, pure and synchronous:

  ```rust
  trait LookupExtractor: Send + Sync {
      /// Lookups found in `text`, each with its byte offset so results from
      /// several extractors can be merged in order of appearance.
      fn extract(&self, text: &str) -> Vec<Found>;  // Found { offset, lookup }
  }
  ```

  `WowheadLinkExtractor` is the v1 implementation (the rules in section 5). Code-span stripping
  is a separate shared function applied before any extractor.
- Entity structs: `Item`, `ItemStats`, `Quest`, `Npc`, `GameObject`, `Spawn`, `ItemSource`,
  `QuestReward`, `Money`, `Quality`, `Zone`, ... shaped by what the views need.
- View models: `ItemView`, `QuestView`, `NpcView`, `ObjectView`, and `RelationPage` (one page of a
  relation such as "dropped by"). Presentation-neutral: no Discord types.

### 6.3 Bot use cases and ports (`app`)

Driven port (implemented by `adapter-postgres`):

```rust
trait Catalog {
    async fn item_view(&self, id: ItemId) -> Result<Option<ItemView>, CatalogError>;
    async fn quest_view(&self, id: QuestId) -> Result<Option<QuestView>, CatalogError>;
    async fn npc_view(&self, id: NpcId) -> Result<Option<NpcView>, CatalogError>;
    async fn object_view(&self, id: ObjectId) -> Result<Option<ObjectView>, CatalogError>;
    async fn relation_page(&self, rel: Relation, page: u16) -> Result<RelationPage, CatalogError>;
    async fn data_version(&self) -> Result<DataVersion, CatalogError>;
}
```

Use cases (called by `adapter-discord`):

- `ExpandMessage`: text in, an `Expansion { views }` out. It holds the list of
  `LookupExtractor`s it was built with (the bin decides which, via config), strips code, runs every
  extractor, merges by offset, dedupes, caps at 3, resolves each lookup, and drops misses. The
  Discord adapter only passes text in and renders what comes out; it knows nothing about Wowhead
  or any other trigger.
- `ResolveLookup`: one `Lookup` to its result. v1: `Exact` goes to `Catalog`. This is the one place
  that grows a new arm when `Search` arrives.
- `OpenEntity`: an `EntityRef` from a select menu, its view out.
- `PageRelation`: a relation and page number, a `RelationPage` out.

Errors are typed per layer with `thiserror`; nothing crosses a port as a string. A failed lookup is
logged and the bot stays quiet in the channel (or answers an interaction with a short ephemeral
"Couldn't load that right now").

### 6.4 Extension: fuzzy search and slash commands (not built in v1)

The v1 design must make this a bolt-on. What it would take, so the builder can check the v1 shape
against it:

1. **Extractor:** `BracketSearchExtractor` in `domain` finds `[[text]]` (optionally `[[npc:text]]`
   for a kind hint) and returns `Lookup::Search`. Registered in the bin next to the Wowhead one.
2. **Search port:** a new driven port in `app`,
   `EntitySearch::search(text, kind, limit) -> Vec<Candidate { entity, label, score }>`,
   implemented in `adapter-postgres` with `pg_trgm` similarity over a `catalog.entity_name (kind,
   id, name, name_normalised)` table that the ingest fills (one more upserted table). The
   bot role gets `SELECT` on it like the rest. `pg_trgm` ships with the CloudNativePG images.
3. **Resolution:** `ResolveLookup` gains the `Search` arm: one clear best match returns its view
   (the same views as v1); several close matches return a `Choice` result (`Expansion` grows a
   variant for it) that renders as a "Did you mean…" select whose option values are the existing
   `<kind>:<id>` format, so picking one goes through the existing drill-down path unchanged.
4. **Slash command:** `/wow <name>` with autocomplete is a second driving path in
   `adapter-discord` that calls the same `EntitySearch` (autocomplete) and `OpenEntity` (on
   submit). No new view code.

Nothing in v1 may assume that a lookup is always an exact ID, that only one trigger exists, or that
the Discord adapter understands Wowhead URLs. These constraints are what make the four steps above
additive.

### 6.5 Ingest (`ingest`)

Driven ports:

```rust
trait UpstreamVersions { async fn latest(&self) -> Result<SourceVersions, IngestError>; }
trait ForeverDbSource { async fn load(&self, v: &ForeverDbVersion) -> Result<ForeverDbData, IngestError>; }
trait ClientTablesSource { async fn load(&self, build: &ClientBuild) -> Result<ClientTables, IngestError>; }
trait ItemStatsSource { async fn load(&self, v: &ItemStatsVersion) -> Result<ItemStatsData, IngestError>; }
trait CatalogWriter {
    async fn last_successful(&self) -> Result<Option<SourceVersions>, IngestError>;
    async fn apply_catalog(&self, data: CatalogData, run: IngestRun) -> Result<ApplySummary, IngestError>;
    async fn record_failure(&self, run: IngestRun, reason: &str) -> Result<(), IngestError>;
}
```

The ingest use case: get latest versions, compare with last success, exit early if unchanged,
otherwise load all sources, join them into `CatalogData` (domain types), validate, and replace.
Every run, including "unchanged", is logged.

## 7. Data sources

### 7.1 forever-db (Polestar)

- Repo `fitzforge/polestar`, folder `forever-db/`. Releases are tagged `data-vYYYY.MM.N` and attach
  `forever-db-<version>.zip` and `SHA256SUMS`. Current: `data-v2026.12.1`, client build
  `1.60.1.71346`, `schemaVersion` 1.
- Discovery: GitHub REST API, list releases, newest tag matching `data-v*`. Two GitHub API calls
  per run (this and the item-database commit, 7.2) at one run per 30 minutes is well inside the
  unauthenticated limit of 60 an hour; an optional `GITHUB_TOKEN` raises it if ever needed.
- Download the zip, verify it against `SHA256SUMS`, read `index.json`, refuse any `schemaVersion`
  other than the ones the code knows (1).
- Tables used and their shapes (one JSON object per line; absent fields are omitted, never null;
  each has a JSON Schema in `schema/`):

  | Table | Fields |
  |---|---|
  | `quest` | id, title, level, min_level, races, classes, side, xp, money_copper, type, zone_area, repeatable |
  | `quest_start` / `quest_end` | quest, kind (`npc`/`object`/`item`), id |
  | `quest_objective` | quest, n, kind (`kill`/`item`/`object`/`event`/`talk`), target, count |
  | `quest_prereq` | quest, pre, mode (`all`/`any`), breadcrumb |
  | `quest_reward` | quest, kind (`item`/`choice`/`rep`), id, count |
  | `npc` | id, name, subname, level_min, level_max, faction_template, rank |
  | `object` | id, name, type |
  | `item` | id, name, quest_item |
  | `item_source` | item, kind (`npc`/`object`/`item`), id, chance (percent, optional) |
  | `spawn` | kind, id, n, map, x, y, z (world yards); `n` is numbered per (kind, id, map), so the key is (kind, id, map, n) |
  | `ui_map` | ui_map, map, left, right, top, bottom (world yards) |
  | `step` | id, quest, n, action, text (CC BY 4.0) |

  `mechanic` and `note` are not used in v1. Deserialize with `#[serde(deny_unknown_fields)]` **off**
  (new optional fields must not break ingest) but with strict types.

- Gap: forever-db has no vendor table. **Vendors are not shown in v1** unless the builder finds
  them in a source listed here; the item view's source list must not imply completeness (e.g.
  heading "Known sources").

### 7.2 Item stats: Polestar's item database

The Forever server overrides many items' stats with hotfixes that are not in the client tables
wago.tools publishes. Checked on 2026-12-12: about 7,300 of forever-db's items have no row in
Forever's `ItemSparse` at all, and for at least 2,574 of those Forever changed the stats, so the
Classic Era values would be wrong (e.g. Destiny, 647: Era 2.6 s speed and no stats; Forever 3.6 s
and +10 Strength). Polestar reads the hotfixes from a real client and publishes the resulting
stats, so **Polestar's item database is the source of item stats** (decided with the user).

- Files, in the Polestar repo: `addon/Polestar_ItemDB/Items.lua` (Classic Era base, ~9,500
  equippable items) and `addon/Polestar_ItemDB/Forever.lua` (~8,100 items Forever changed or
  added). A Forever record **replaces** the Era record for the same ID, whole.
- Version: the newest commit touching `addon/Polestar_ItemDB/` (GitHub API
  `GET /repos/fitzforge/polestar/commits?path=addon/Polestar_ItemDB&per_page=1`).
  Files are fetched from `raw.githubusercontent.com` at that commit SHA. Watched on its own,
  separately from the forever-db release.
- Format: only the records inside the first `DB.RegisterChunks(...)` call of each file are read;
  `Forever.lua`'s later `DB.RegisterLevelingChunks(...)` block (quest and name data) is ignored.
  Each record is a line `<id>\t<entry>` inside a `[[ ... ]]` chunk, with entry
  `<inventoryType> <itemLevel> <requiredLevel> <quality> <classID> <subclassID>` followed by
  tokens: a stat key directly followed by a number (`str10`, `crit0.43`), `dmin<n> dmax<n>
  speed<ms>`, `cls<classMask>`, `uniq1`, `skill<line> skillRank<rank>`. Stat keys: `str agi sta
  int spi armor health mana ap rap sp spArcane spFire spFrost spHoly spNature spShadow heal crit
  hit spellCrit spellHit mpr hpr defense dodge parry block blockValue` (`mpr` = mp5, `hpr` = hp5).
  `crit`, `hit`, `spellCrit`, `spellHit`, `dodge`, `parry`, `block` are percentages. Equip
  auras (spell power, crit, mp5, ...) are already folded into these stats.
- The parser is strict: an unknown token or a malformed line fails the ingest (validation keeps the
  last good data and alerts), since the format is Polestar's internal addon format, not a published
  dataset.
- Polestar's code and generated data are GPL-3.0, compatible with ours. Credit it in the footer
  data line and NOTICE.

### 7.3 Forever client tables (wago.tools): everything else about items, and names

- Builds: `GET https://wago.tools/api/builds`, product key **`wowf`**.
- **Which build** (*builder's call*, recorded here): use the client build named in forever-db's
  `index.json` (`clientBuild`, currently `1.60.1.71346`). If wago.tools does not list that exact
  build, use the newest `wowf` build older than it, else the newest overall, and log a warning.
  Both the forever-db build and the build actually used go in `ingest_runs`. The wago build is
  *derived* from the forever-db release, not watched on its own.
- Era fallback build: the newest `wow_classic_era` build.
- Tables: `GET https://wago.tools/db2/<Table>/csv?build=<build>`. Polite: one request at a time,
  honest User-Agent naming the project, retry with backoff. CSV fields can contain commas, quotes
  and newlines (flavour text); use a real CSV parser.
- Forever tables: `ItemSparse`, `Item`, `ItemEffect`, `ItemXItemEffect`, `SpellName`,
  `ManifestInterfaceData`, `UiMap`, `Map`, `AreaTable`, `Faction`, `Spell`, `SpellEffect`,
  `SpellMisc`, `SpellDuration`.
  Era tables: `ItemSparse`, `ItemEffect`, `SpellName`, `Spell`, `SpellEffect`, `SpellMisc`,
  `SpellDuration`.
- Per item, field by field:

  | Field | Source, in order |
  |---|---|
  | inventory type, item level, required level, quality, class, subclass | Polestar record; else Forever `ItemSparse` + `Item`; else Era `ItemSparse` + Forever `Item` |
  | stats, armour, weapon damage and speed, unique, class restriction | Polestar record only (none for items without one, e.g. consumables) |
  | bonding, sell price, flavour text (`Description_lang`), starts quest (`StartQuestID`) | Forever `ItemSparse`; else Era `ItemSparse` |
  | Use / Chance on hit effects | Forever `ItemXItemEffect` → `ItemEffect` (`TriggerType` 0 = Use, 2 = Chance on hit) → `SpellName`; for items with no Forever `ItemSparse` row, Era `ItemEffect` (`ParentItemID`) → Era `SpellName` |
  | icon | Forever `Item.IconFileDataID` → `ManifestInterfaceData` (7.5) |

  Fields from the Era fallback may be stale for items Forever changed; that is accepted for v1.
  `item.stats_source` records `forever`, `era` or `none` for the stats.

### 7.4 Item effect text

Equip bonuses come from Polestar's folded stats and render as Wowhead-style lines: primary stats
(`+10 Strength`), armour, weapon damage line, and `Equip:` lines for the rest ("Equip: Improves
your chance to get a critical strike by 1%.", "Equip: Increases damage and healing done by magical
spells and effects by up to 18.", "Equip: Restores 3 mana per 5 sec.", ...; the builder writes one
template per stat key). Use and Chance-on-hit effects render as `Use: <description>` and
`Chance on hit: <description>`, falling back to the spell name.

The description is the spell's `Spell.Description_lang` template, filled in at ingest from the
same client (Forever or Era) as the effect and stored in `item_effect_line.description`:

- `$s`/`$m`/`$M` effect amount (`SpellEffect.EffectBasePointsF`, spread by `Variance` into
  "273 to 333"; Era: `EffectBasePoints + 1d EffectDieSides`), `$o` total over time, `$t` tick
  period, `$x` chain targets, `$d` duration (`SpellMisc.DurationIndex` → `SpellDuration`, shown as
  `10 sec`, `5 min`, `1 hour`), each optionally from another spell (`$12345s1`);
- `${...}` arithmetic (`.N` for decimals), `$/N;` and `$*N;`, `$l`/`$g` word choices,
  `$@spelldesc` and `$@spellname`, and `|c`/`|r`/`|n` codes. Difficulty 0 rows only.

Any other token gives no description, so a template is never shown half-filled. On the
2026-12-14 data this fills about 85% of the item-effect lines whose spell has a description; most of the
rest are food and drink, whose `$o` needs a tick period the client tables do not carry.

### 7.5 Icon names

`Item.IconFileDataID` is a numeric file ID. Resolve it with the Forever client table
`ManifestInterfaceData` (`ID, FilePath, FileName`, e.g. `135232, Interface\ICONS\,
INV_Stone_06.blp`; resolves 3,379 of 3,422 distinct item icons in build 1.60.1.71346). The icon
name is `FileName` lowercased without `.blp` (`inv_stone_06`). Image URL:
`https://wow.zamimg.com/images/wow/icons/large/<name>.jpg`. Store the name, build the URL at
render time. Unresolved icons show no thumbnail.

### 7.6 Fallback drops: pfQuest (Classic Era)

forever-db mostly lists quest-related drops, so bosses miss most of their loot (Edwin VanCleef
had none of his blues). The ingest fills the gaps from pfQuest's database (`shagu/pfQuest`, MIT),
read from `raw.githubusercontent.com` at a commit pinned in the adapter (`104f356`, 2025-08-25):

- `db/items.lua`: `[item] = { ["U"] = { [npc] = pct }, ["O"] = { [object] = pct },
  ["R"] = { [ref] = pct }, ["V"] = ... }`. `U` and `O` are direct drops. `R` is the item's chance
  within a shared loot table; `db/refloot.lua` lists that table's NPCs (`U`) and objects (`O`).
  `V` (vendors) is skipped. A chance of 0 is stored as unknown.
- Shared tables with more than 25 NPCs and objects are world-drop pools (up to 922 mobs for one
  random green) and are not followed; boss and dungeon pools are far smaller.
- Merge: forever-db's rows win for the same (item, NPC or object); pfQuest rows are added only
  when the catalog has both the item and the NPC or object.

On the 2026-12-14 data this adds about 183,000 rows to forever-db's 38,000. pfQuest describes
Classic Era and is no longer updated, so Forever-specific loot changes are missed; a maintained,
Forever-specific source would be better (GitHub issue #3). The pin changes only with a code
change, and a pin change alone does not trigger a run: use `INGEST_FORCE=1`.

## 8. Postgres

### Roles and schemas

- `wowbot_ingest`: owns the schemas and writes to them.
- `wowbot_bot`: `USAGE` on `catalog` and `SELECT` on its tables (via default privileges, so new
  tables are covered), nothing else.
- Data lives in schema `catalog`. `staging` holds unlogged load tables for the current run. `meta`
  holds `ingest_runs`, `catalog_change` and `alerted_failure`.

### Tables (in `catalog`)

Mirror forever-db closely, plus client-table data. Indicative, the builder finalises columns:

- Every entity table (`item`, `quest`, `npc`, `object`) also has `first_seen_run`,
  `last_changed_run` and `removed_run` (null while present upstream); see "Graceful upserts".
- `item (id, name, quality, item_level, required_level, inventory_type, class, subclass,
  icon_name, bonding, sell_price_copper, flavour, quest_item, stats_source)`
- `item_stat (item_id, stat, value)` for the Polestar stat keys (7.2), plus typed columns on `item`
  for `damage_min`, `damage_max`, `speed_ms`, `unique`, `class_mask` (*builder's call*).
- `item_effect_line (item_id, n, trigger, text)`: pre-rendered lines from 7.4.
- `item_source (item_id, kind, source_id, chance)`
- `npc (id, name, subname, level_min, level_max, rank, faction_template)`
- `object (id, name, type)`
- `spawn (kind, entity_id, n, map_id, x, y, z, ui_map_id, map_x_pct, map_y_pct)`: zone and map
  percent are computed at ingest (smallest `ui_map` frame on the same map that contains the point;
  instance maps use `Map` names and no coordinates).
- `quest (...)`, `quest_start`, `quest_end`, `quest_objective`, `quest_prereq`, `quest_reward`,
  `quest_step`
- `zone (ui_map_id, map_id, name)`, `area (id, name)`, `faction (id, name)`
- Indexes on every foreign-key-ish column used for lookups (`item_source(source_id, kind)`,
  `quest_reward(kind, id)`, `quest_start(kind, id)`, ...).

### Graceful upserts

The catalog is long-lived and updated in place; it is never dropped and rebuilt. Each run:

1. **Load:** truncate and fill the `staging` tables (same shape as `catalog`) with the new data.
2. **Validate** staging (section 9). Any failure stops here; `catalog` is untouched.
3. **Apply, in one transaction**, table by table in foreign-key order:
   - **Upsert:** `INSERT ... SELECT FROM staging ... ON CONFLICT (key) DO UPDATE SET ...
     WHERE (catalog row) IS DISTINCT FROM (excluded row)`. Rows whose values did not change are
     not touched at all (no write, no dead tuple, `last_changed_run` kept). Changed rows get
     `last_changed_run` set; new rows get `first_seen_run`.
   - **Entities gone upstream** (`item`, `quest`, `npc`, `object` not in staging) are
     **soft-deleted**: `removed_run` is set and the row stays. Old Discord messages whose menus
     point at them still open, with a note "No longer in the current game data". If an entity
     comes back, `removed_run` is cleared.
   - **Child and link rows** (`item_stat`, `item_effect_line`, `item_source`, `spawn`, quest
     children, ...) gone upstream are deleted: they have no meaning on their own. Each has a
     natural primary key (e.g. `item_source (item_id, kind, source_id)`, `spawn (kind,
     entity_id, n)`), so upsert works on them too.
   - **Record the diff:** per table, counts of inserted, changed, removed and restored rows go in
     `ingest_runs.row_counts`, plus one `meta.catalog_change (run, kind, id, change)` row per
     changed, removed or restored entity (*builder's call*: field-level diffs are not needed in
     v1). This leaves the door open for a later "what changed this patch" feature.
   - Insert the `ingest_runs` row.
4. Truncate `staging`.

Readers see the old catalog until the transaction commits, then the new one (Postgres MVCC), so
the bot never sees a half-applied update and needs no downtime. Relation lists filter
`removed_run IS NULL` (a removed NPC does not show under "Dropped by"), but opening a removed
entity directly still works.

### Migrations and queries

sqlx with compile-time checked queries and offline mode (`.sqlx/` committed) so builds don't need
a database. All three schemas (`catalog`, `staging`, `meta`) use ordinary sqlx migrations, run by
the ingest binary at start-up (the bot never migrates). A migration that changes a `catalog` table
changes its `staging` twin in the same migration.

## 9. Ingest job

- Binary `wowbot-ingest`, run by a CronJob every 30 minutes, `concurrencyPolicy: Forbid`.
- Flow: check versions (forever-db release tag and the newest Polestar item-database commit; the
  wago builds follow from the forever-db release, see 7.3) against the last successful `ingest_runs` row; if all equal,
  log and exit 0 in seconds. Otherwise run a full ingest of everything (the data is small: tens of
  MB).
- Options come from environment variables, so a Job created from a template can set them:
  `INGEST_FORCE=1` ingests even when versions are unchanged; `INGEST_SKIP_COUNT_CHECK=1` skips
  only the row-count rule (schema and referential checks always run).
- Manual runs: a second CronJob `wowbot-ingest-force` with `suspend: true` and both variables set
  exists only as a template: `kubectl create job --from=cronjob/wowbot-ingest-force manual-<date>`
  (*builder's call*). A plain re-run uses `--from=cronjob/wowbot-ingest`.
- Failure alerts: when a run fails (download, parse or validation), the ingest posts one short
  message to a Discord **webhook** for an admin channel: what failed, the versions involved, and
  the manual-run command. The webhook URL is a Secret; with no URL configured, failures are only
  logged. Each distinct failure (same versions, same reason) alerts once, tracked in `meta`
  (*builder's call*). The ingest pod's egress adds `discord.com` for this.
- Validation of the staging tables before anything is applied; any failure aborts:
  - forever-db `schemaVersion` is known.
  - Every table's row count is within 10% of the previous successful run (no previous run: above a
    floor, e.g. items > 10,000).
  - Referential spot checks: e.g. at least 95% of `item_source` NPC IDs exist in `npc`.
  - At least 85% of equippable items (inventory type not 0) got stats from Polestar's item
    database. (The real 2026-12-12 data gives 88.3%: the ~1,700 equippable items without
    Polestar stats are almost all unobtainable; the 36 that drop or are rewarded are shirts,
    bags and quivers with no stats. The rule exists to catch a broken item database load.)
  - The Polestar item files parsed without unknown tokens or malformed lines.
- `ingest_runs (id, started_at, finished_at, outcome, forever_db_version, wowf_build, era_build,
  item_db_commit, row_counts jsonb, error)`.

## 10. Discord

### Gateway and permissions

- twilight gateway, intents: `GUILDS`, `GUILD_MESSAGES`, `MESSAGE_CONTENT` (privileged; a toggle
  under 100 servers).
- Bot permissions in its invite: View Channels, Send Messages, Embed Links, Read Message History.
- Interactions (select menus, buttons) arrive over the gateway; no public HTTP endpoint.
- Respond to every interaction within 3 seconds; if a lookup could be slower, defer first
  (*builder's call*).

### Views

The accent colour is the item's quality colour (Poor `#9d9d9d`, Common `#ffffff`, Uncommon
`#1eff00`, Rare `#0070dd`, Epic `#a335ee`, Legendary `#ff8000`); quests, NPCs and objects use one
fixed colour each. Every view ends with a small footer: a link to the Wowhead page and
`Data: forever-db <version> + pfQuest · client <build>` (pfQuest supplies fallback drops, 7.6).

Item, as a text sketch:

```
┃ [icon]  Thunderfury, Blessed Blade of the Windseeker
┃ Binds when picked up · One-Hand · Sword
┃ 44 - 115 Damage   Speed 1.90   (41.9 DPS)
┃ +5 Agility · +8 Stamina
┃ Equip: Chance on hit: Blasts your enemy with lightning...
┃ Item Level 80 · Requires Level 60 · Sells for 30g 46s 31c
┃ ──────────
┃ Known sources
┃ Quest reward: Thunderaan the Windseeker
┃ ──────────
┃ [ Rewarded by… ▾ ]
┃ wowhead · Data: forever-db 2026.12.1 + pfQuest · client 1.60.1.71346
```

- **Item:** as sketched. Sources section lists the top 5 NPC drops by chance (name, level, zone,
  chance), object drops, containers, quest rewards and "Starts quest". Select menus for each
  non-empty relation: "Dropped by…", "Contained in…", "Rewarded by…", "Starts…".
- **Quest:** title, level and min level, side, zone, **difficulty bands** (below), giver and
  turn-in, objectives, rewards (items, choices, money, XP, reputation), prerequisites, steps (with
  "Steps: Polestar, CC BY 4.0").
  Selects: "Rewards…", "Giver / turn-in…", "Requires…".
- **NPC:** name, `<subname>`, level range, rank (Elite, Rare, Boss), zone with map coordinates for
  up to 3 spawns and a spawn count, quests it starts and ends, top drops by chance. Selects:
  "Drops…", "Quests…".
- **Object:** name, type, zones and spawns, items it contains, quests it starts or ends. Selects as
  for NPC.

Discord limits to respect (builder verifies the current numbers): at most 25 options per select,
labels and descriptions up to 100 characters, total text limits per message, and the Components V2
component cap. Long lists truncate with "and N more"; selects page.

### Quest difficulty bands

The quest log colours a quest by the character's level relative to the quest's level. It is a
formula, not data, so the bot computes it from `quest.level` with a pure function in `domain`
(`difficulty_bands(quest_level, min_level) -> Bands`) and shows the character levels at which each
colour applies, as Wowhead does. Discord can't colour text, so the bands use coloured squares,
which render on desktop and mobile:

```
Difficulty  🟥 ≤4  🟧 5–6  🟨 7–13  🟩 14–16  ⬜ 17+        (illustrative numbers only)
```

Colour for a character at level `p` and quest level `q`, with `d = q - p`, checked top to bottom:

| Colour | Rule |
|---|---|
| Red | `d >= 5` |
| Orange | `d >= 3` |
| Yellow | `d >= -2` |
| Gray | `p >= gray_from(q)` |
| Green | otherwise |

`gray_from(q)`, the first character level at which the quest is gray: `q + 5` for `q <= 4`,
`+6` to 13, `+7` to 22, `+8` to 31, `+9` to 40, `+10` to 49, `+11` to 58, `+12` above.

Decided 2026-12-14 after research: these are **the bands Wowhead shows** (Questie's Forever build
uses the same rule and table, noted as "values observed on wowhead"), so the bot matches the page
it replaces. The game itself differs in two ways the bot can't reproduce: the Forever client's
generic colour code uses yellow down to `d >= -4` with a server-provided gray range, and its quest
log prefers a per-quest difficulty the server sends
(`C_PlayerInfo.GetContentDifficultyQuestForPlayer`). Bands are clipped to levels 1–60 and start at the quest's
`min_level` (below it the quest can't be picked up; that is shown as "Requires N").

A per-character answer ("what colour is this for me at 23?") is a later addition: the same
function with a known player level, fed from a future slash-command option or a remembered
per-user level. v1 shows the bands only.

### Component IDs (stateless)

Every component carries what it points to in its `custom_id` (max 100 characters), so any click can
be answered from Postgres alone, after any restart:

```
v1:rel:<kind>:<id>:<relation>:<page>    select menu; option values are <kind>:<id>
v1:page:<kind>:<id>:<relation>:<page>   next / previous page buttons
v1:share:<kind>:<id>                    share button on an ephemeral view
```

Unknown or malformed IDs (e.g. from an older version) get a short ephemeral "This menu is out of
date".

### Drill-down and sharing

1. A user picks an option from a select on any view.
2. The bot replies **ephemerally** with that entity's view, plus a **Share to channel** button.
3. Share posts the same view, rebuilt from Postgres, publicly in the channel with
   "Shared by @user" (mentions disabled), and edits the ephemeral reply to "Shared ✓".
   Ephemeral messages can only be edited for about 15 minutes; if the edit fails, the public post
   still stands and the failure is only logged.

Public views (the reply to a link) have selects but no Share button. Views opened from an ephemeral
view are also ephemeral.

**Public messages are never edited by clicks** (*builder's call*). Anyone can click components on a
public view, so every interaction on one answers with a new ephemeral reply for that user:

- Picking an option opens that entity's view ephemerally (as above).
- A relation with more than 25 entries shows its first 24 in the select plus a final option
  "More…", which opens an ephemeral list view of that relation with page buttons. Paging edits
  only that ephemeral message (`UPDATE_MESSAGE`), and the message holds just the one relation, so
  the single page number in the `custom_id` is all the state it needs.
- Page buttons therefore never appear on public views.

## 11. Deployment

### VM and k3s

- One VM on the user's own **Proxmox** host. The VM itself is created by hand in Proxmox
  (the README states the minimum: e.g. 2 vCPU, 4 GB RAM, 40 GB disk, Debian or Ubuntu LTS; the
  builder confirms the numbers). Nothing in the cluster is reachable from outside the LAN.
- In-repo setup is a **README runbook plus one idempotent install script**
  (`deploy/cluster/install.sh`, *builder's call* on its exact shape) that installs, in order:
  k3s with the flags below, Cilium (Helm, pinned version), the CloudNativePG operator (pinned
  version). Storage uses k3s's bundled `local-path` provisioner (fine for one node; Postgres data
  lives on the VM disk, so Proxmox VM backups cover it). Re-running the script on a fresh VM
  rebuilds the cluster.
- k3s installed with:
  `--flannel-backend=none --disable-network-policy --disable-kube-proxy --disable=traefik --disable=servicelb`.
  No ingress controller: nothing in the cluster takes inbound traffic from outside.
- Cilium via Helm with `kubeProxyReplacement=true`, `k8sServiceHost`/`k8sServicePort` pointing at
  the k3s API server, Hubble enabled for seeing flows and policy drops.

### Workloads (namespace `wowbot`)

- **bot:** Deployment, `replicas: 1`, `strategy: Recreate` (two pods would both answer every
  link). HTTP on port 8080 for probes only: `/livez` (process alive), `/readyz` (gateway connected
  and database reachable).
- **ingest:** CronJob as in section 9.
- **postgres:** CloudNativePG `Cluster`, one instance, managed roles `wowbot_ingest` and
  `wowbot_bot`, credentials in generated Secrets. The operator lives in its own namespace.
- Secrets: the Discord token (and optional alert webhook URL) live in the GitHub `production`
  environment and the deploy runner writes them into Kubernetes Secrets; database passwords are
  generated in the cluster. Never in git. See
  `docs/superpowers/specs/2026-12-14-plan-3-deployment-design.md`.
- Manifests: Kustomize under `deploy/` (base plus a `home` overlay).

### Pod hardening

- Namespace label `pod-security.kubernetes.io/enforce: restricted`.
- `runAsNonRoot`, `readOnlyRootFilesystem`, `allowPrivilegeEscalation: false`,
  `capabilities.drop: [ALL]`, `seccompProfile: RuntimeDefault`,
  `automountServiceAccountToken: false`; a small `emptyDir` for `/tmp` in ingest.
- CPU and memory requests and limits on every container.

### Network policy (Cilium)

Default deny for ingress and egress in `wowbot`, then:

| Pod | Ingress | Egress |
|---|---|---|
| bot | kubelet probes only | DNS (via Cilium DNS proxy), `discord.com`, `*.discord.gg` (gateway and resume URLs), postgres:5432 |
| ingest | none | DNS, `api.github.com`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`, `raw.githubusercontent.com`, `wago.tools`, `discord.com` (alert webhook), postgres:5432 |
| postgres | bot and ingest on 5432; CloudNativePG operator on its status port | none (no backup target in v1) |

FQDN rules use `toFQDNs` with matching DNS rules so Cilium can learn the IPs. The builder checks
the actual hosts used by GitHub release downloads and the Discord gateway with Hubble and adjusts
the list.

### Images

Multi-stage Dockerfile with cargo-chef, glibc build on `rust:<toolchain>-bookworm`, final stage
`gcr.io/distroless/cc-debian12:nonroot` (superseded from musl/static by the Plan 3 design: aws-lc
needs a C toolchain, simplest on glibc). One image per binary, two targets in one Dockerfile.

- Images are pushed to **GitHub Container Registry** (`ghcr.io/<owner>/wowbot` and
  `ghcr.io/<owner>/wowbot-ingest`) by CI on GitHub Actions. Images are **public** (*builder's
  call*): the code is GPL and images contain no secrets, so the cluster needs no pull secret.
- Manifests reference images by digest (or immutable tag), not `latest`.
- The node pulls images itself (containerd), which pod network policies do not affect; the VM
  only needs outbound internet, no inbound.
- Deploys are automatic on every merge into `main`: GitHub Actions checks, builds and publishes,
  then a self-hosted runner on the VM migrates and rolls the bot (Plan 3 design). GitOps is left
  for later.

## 12. Testing

- `domain`: unit tests for the Wowhead extractor over a table of real and malformed URLs,
  including non-Forever links and angle-bracket links; tests for code-span stripping.
- `app`: `ExpandMessage` tested with two fake extractors, to prove merging by offset, dedupe
  across triggers and the cap, so a second trigger is known to work before one exists.
- Source adapters: tests against small committed fixtures (a few trimmed lines of each JSONL
  table and CSV), including an unknown extra field and a missing optional field.
- Ingest: validation rules tested with in-memory fakes of the ports.
- `adapter-postgres`: integration tests with `#[sqlx::test]` against a throwaway Postgres
  (`testcontainers` or a local instance), including upserts (unchanged rows untouched, changed
  rows updated, entities soft-deleted and restored, child rows deleted), rollback when the apply
  fails midway, and the bot role's read-only rights.
- `domain`: `difficulty_bands` and `gray_from` tested at every boundary.
- `adapter-discord`: snapshot tests (`insta`) of the rendered component JSON for one item, quest,
  NPC and object, plus custom_id round-trips.
- CI gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo deny check` (licences and advisories).

## 13. Left to the builder

Marked *builder's call* above, plus:

- Exact table columns and types, the item stat representation, index choices.
- Which twilight crates and versions; whether Components V2 is usable (else classic embeds).
- HTTP client and retry details, the probe server (axum or hyper directly).
- Logging fields and format (`tracing`, JSON to stdout).
- CI workflow details on GitHub Actions (the platform is decided: section 11).

## 14. Risks

- **Upstream changes:** forever-db could change shape (guarded by `schemaVersion` and validation)
  or stop publishing (the bot keeps the last good data). wago.tools could change its URLs.
- **Polestar's item database** is an internal addon format and could change shape or stop being
  updated (strict parser and validation keep the last good data). Its stats are as of Polestar's
  last build, which can lag a Forever patch.
- **Stat accuracy:** non-stat fields from the Era fallback, and anything from client tables without server hotfixes, may differ
  from in-game tooltips for some items.
- **Vendors missing** in v1 (7.1).
- **Message Content intent** needs Discord's verification above 100 servers.
- **Components V2** support in twilight is unconfirmed.

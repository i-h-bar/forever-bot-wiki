# Fuzzy Name Lookups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `[[crual barb]]` in a message gets the same reply as a link to Cruel Barb.

**Architecture:** A pure matcher in `domain` scores every catalog name held in memory, with neighbouring QWERTY keys costing less. `app` owns the loaded names, turns matches into views or a "Did you mean…" menu, and reloads names on a timer. The Postgres and Discord adapters supply names and render the menu.

**Tech Stack:** Rust 1.100 (edition 2024), tokio, sqlx 0.9, twilight 0.18, insta; new dependency `unicode-normalization` 0.1 (already in `Cargo.lock`).

**Spec:** `docs/superpowers/specs/2026-12-15-fuzzy-names-design.md`

## Global Constraints

- Costs, length limits, the four steps and the result table are the spec's "Matching" section, exactly. Costs are stored as `u8` half-points (0.5 → 1, 1 → 2).
- No prefix searches items and quests; NPCs and objects need a prefix.
- Search text is at most 80 characters. A menu holds at most 25 entries.
- At most 3 replies per message. A search that posts nothing uses one of the 3; a link that misses doesn't.
- Names reload every 10 minutes; after a failed or empty load, after 1 minute.
- Under 10 ms per search at the 99th percentile on the development machine, release build.
- Never log message or search text. No migration. Existing `custom_id`s unchanged.
- Workspace lints: no unwrap, expect, panic or indexing outside tests. `scripts/check.sh` passes at the end of every task (rerun once if the Postgres tests hit Docker's `CreateContainer` 500).
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Phone keyboards type curly apostrophes (`Smite’s`): they must match like straight ones. (Task 1)
2. Hostile or odd input (`[[[[[[`, emoji, 2,000 characters of brackets) must neither crash nor run extra searches. (Tasks 1, 2)
3. The bot starts before the first ingest, so there are no names: searches stay quiet, links work, and names appear within a minute of arriving. (Task 4)
4. An ingest removes an entity after names were loaded: no broken menu entries, no empty menu. (Tasks 3, 4)
5. Someone pastes a link inside brackets (`[[https://www.wowhead.com/forever/item=647]]`): one reply, from the link. (Task 2)

## File Structure

| File | Responsibility |
|---|---|
| `crates/domain/src/fuzzy.rs` (new) | Preparing text, typo costs, `NameIndex` and its search |
| `crates/domain/src/brackets.rs` (new) | `[[…]]` extractor |
| `crates/domain/src/lookup.rs` | `NameQuery`, `Lookup::Search` |
| `crates/domain/src/view.rs`, `text.rs` | `Candidate` and its second-line text |
| `crates/app/src/ports.rs` | `Names` port |
| `crates/app/src/names.rs` (new) | Reload loop |
| `crates/app/src/app.rs`, `cooldown.rs` | Search resolution, shared limit, repeats |
| `crates/adapter-postgres/src/read/names.rs` (new) | The `Names` queries |
| `crates/adapter-postgres/examples/name_search.rs` (new) | Benchmark |
| `crates/adapter-discord/src/{render/mod.rs,custom_id.rs,plan.rs,run.rs}` | The menu |
| `bins/wowbot/src/main.rs`, `README.md` | Wiring, docs |

---

### Task 1: The matcher

**Files:**
- Create: `crates/domain/src/fuzzy.rs` (tests inline)
- Modify: `crates/domain/src/lib.rs`, `crates/domain/src/lookup.rs`, `crates/domain/Cargo.toml`, root `Cargo.toml` (`unicode-normalization = "0.1"`)

**Interfaces:**
- Produces, in `lookup.rs`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Hash)]
  pub struct NameQuery { text: String, kind: Option<EntityKind> }
  impl NameQuery {
      /// `None` when `raw` is over 80 characters or nothing is left after preparing it.
      pub fn new(raw: &str, kind: Option<EntityKind>) -> Option<Self>;
      pub fn text(&self) -> &str;          // prepared text
      pub const fn kind(&self) -> Option<EntityKind>;
  }
  ```
- Produces, in `fuzzy.rs`:
  ```rust
  pub const MAX_MATCHES: usize = 25;
  pub fn prepare(s: &str) -> String;
  pub enum Matches { Nothing, One(EntityRef), Choice { entities: Vec<EntityRef>, total: usize } }
  impl NameIndex {
      pub fn new(names: impl IntoIterator<Item = (EntityRef, String)>) -> Self;
      pub fn len(&self) -> usize;          // entities held
      pub fn is_empty(&self) -> bool;
      pub fn search(&self, q: &NameQuery) -> Matches;
  }
  ```

- [ ] **Step 1: Write the failing tests for `prepare` and `NameQuery`**
  ```rust
  assert_eq!(prepare("Smite's  Mighty Hammer"), "smites mighty hammer");
  assert_eq!(prepare("Smite’s Mighty Hammer"), "smites mighty hammer");
  assert_eq!(prepare("The Defias Brotherhood"), "defias brotherhood");
  assert_eq!(prepare("Plans: Arcanite Reaper"), "plans arcanite reaper");
  assert_eq!(prepare("Crüel Bärb"), "cruel barb");
  assert_eq!(prepare("The"), "the");            // only dropped before another word
  assert!(NameQuery::new("🔥 !!", None).is_none());
  assert!(NameQuery::new(&"a".repeat(80), None).is_some());
  assert!(NameQuery::new(&"a".repeat(81), None).is_none());
  ```
- [ ] **Step 2: Run** `cargo test -p wowbot-domain fuzzy`. Expected: fails to compile, `prepare` not found.
- [ ] **Step 3: Implement both.** Decompose (NFKD), drop combining marks, lowercase, drop `'`, `’` and `‘`, turn everything else outside `[a-z0-9]` into single spaces, strip a leading `"the "`.
- [ ] **Step 4: Run it again.** Expected: PASS.
- [ ] **Step 5: Write the failing cost tests** against private `fn cost(query: &[u8], name: &[u8], limit: u8) -> Option<u8>` (`None` above `limit`) and `const fn limit(len: usize) -> u8`:
  ```rust
  for (q, n, want) in [("bsrb","barb",1), ("cloht","cloth",1), ("hoger","hogger",1), ("hoggger","hogger",1),
      ("cruelbarb","cruel barb",1), ("cru el","cruel",1), ("crual","cruel",2), ("barbs","barb",2), ("brb","barb",2)] {
      assert_eq!(cost(q.as_bytes(), n.as_bytes(), 8), Some(want), "{q} {n}");
  }
  assert_eq!(cost(b"crual", b"cruel", 1), None);
  assert_eq!([3, 4, 8, 9, 12, 13].map(limit), [0, 2, 2, 3, 3, 4]);
  ```
  Also `neighbours_are_symmetric_and_pinned`: `s` → `weadzx`, `g` → `tyfhvb`, `a` → `qwsz`, `b` → `ghvn`, `p` → `ol`, digits → none, compared as sets, over a private `fn near(a: u8, b: u8) -> bool`.
- [ ] **Step 6: Run.** Expected: fails to compile. **Implement:** optimal string alignment distance, stopping early once a whole row exceeds `limit`. Adding or removing a character costs 1 half-point if it is a space or repeats the character before it in its own string, else 2. Key positions: rows `qwertyuiop`, `asdfghjkl`, `zxcvbnm` offset by 0, 0.25 and 0.75; two keys are near when both their column and row differences are at most 1. **Run:** PASS.
- [ ] **Step 7: Write the failing search tests** over a fixture `NameIndex` holding exactly these names, in a `const NAMES: &[(EntityKind, u32, &str)]`:
  - Items: 1 Cruel Barb, 2 Krol Blade, 3 Linen Cloth, 4 Bolt of Linen Cloth, 5 Hearthstone, 6 Scarlet Hearthstone, 7 Ashkandi, Greatsword of the Brotherhood, 8 and 9 Thunderfury, Blessed Blade of the Windseeker, 10 Wall of Water, 11 Report on The Defias Brotherhood, 12 Deadmines Cleaver, 13 Arcanite Reaper, 14 Monster - Axe, 2H Arcanite Reaper, 15 Old Skull, 16 OLDThick Shirt; 100–149 Signet Ring of the Bronze Dragonflight (50 of them); 200–229 `<Letter><letter> Sword`, 30 distinct names.
  - Quests: 1–3 Call of Water, 4–6 The Defias Brotherhood, 7 Deadmire.
  - NPCs: 1 Fandral Staghelm, 2 Melithar Staghelm, 3 Arch Druid Fandral Staghelm, 4 Hogger, 5 Edwin VanCleef, 6 (DNT) Hogger Bunny.

  Table test `catalog_examples` (`i`, `q`, `n` are the kinds; order matters in a `Choice`):

  | Query | Expected |
  |---|---|
  | `cruel barb`, `crual barb`, `cruel bsrb`, `cruelbarb` | One i1 |
  | `krol blafe` | One i2 |
  | `linen cloht` | One i3 |
  | `heartstone` | One i5 |
  | `ashkandi` | One i7 |
  | `thunderfury`, `tunderfurry` | Choice i8, i9 |
  | `call of water`, `call of watwr` | Choice q1, q2, q3 |
  | `defias brotherhood` | Choice q4, q5, q6 |
  | `deadmines` | One i12 |
  | `arcanite reaper` | One i13 |
  | `old skull` | One i15 |
  | `reaper` (junk i14 also matches, and is dropped) | One i13 |
  | `oldthick shirt` (only junk matches, so it's kept) | One i16 |
  | `signet ring of the bronze dragonflight` | Choice i100–i124, total 50 |
  | `sword`, `lol what`, `hogger` with no prefix | Nothing |
  | `npc:` `staghelm`, `stagelm` | Choice n1, n2, n3 |
  | `npc:` `hoger`, `hogger` | One n4 |
  | `npc:` `vancleef` | One n5 |
  | `npc:` `vabcleef` | Choice n5, total 1 |
  | `item:` `call of water` | One i10 |

- [ ] **Step 8: Run.** Expected: fails to compile. **Implement `NameIndex`:** one list per kind, with names that prepare to the same text grouped, plus each word's byte range and letter mask. Whole-name matches feed steps 1–2. Otherwise runs of `w-1`, `w` and `w+1` words (at least 1, fewer than the whole name), where `w` is the query's word count, feed steps 3–4. A name matching whole isn't also tried in part. Lowest cost across the searched kinds picks the kind, items first on ties. Then: keep costs under best + 1 half-point, drop junk unless all are junk, sort by cost, prepared length, then ID. Junk is the spec's case-sensitive rule on the raw name. `One` versus `Choice` follows the spec's result table.
- [ ] **Step 9: Run.** Expected: PASS.
- [ ] **Step 10: Write `the_filter_never_changes_a_result`.** Put the search body in `fn run(&self, q: &NameQuery, filter: bool) -> Matches`, with `search` passing `true`. For every fixture name, generate queries by deleting, doubling, swapping and replacing (with `s`) each character in turn, for kinds `None` and the name's own. Assert `run(q, true) == run(q, false)`. First implement `filter` wrongly as "skip if any letter is missing" and watch it fail.
- [ ] **Step 11: Implement the filter correctly:** skip a name when more than `limit` distinct letters or digits of the query are missing from it. Apply the same check both ways between the query and each whole name or run of words, along with a length difference above `2 * limit`. **Run:** PASS.
- [ ] **Step 12:** `scripts/check.sh`, then commit `feat(domain): keyboard-aware fuzzy name matching`.

### Task 2: Finding `[[names]]` in messages

**Files:**
- Create: `crates/domain/src/brackets.rs` (tests inline)
- Modify: `crates/domain/src/lookup.rs`, `lib.rs`, `wowhead.rs` (its test's `match`), `crates/app/src/app.rs`

**Interfaces:**
- Consumes: `NameQuery::new`.
- Produces: `Lookup::Search(NameQuery)`; `Lookup` and `Found` lose `Copy`. `pub struct BracketNameExtractor;` implements `LookupExtractor`, with `offset` at the first `[` of the match.

- [ ] **Step 1: Write the failing table test** (extracted as `kind:text` or `text`):

  | Message | Found |
  |---|---|
  | `I just got the cool sword [[crual barb]] from the deadmines` | `crual barb` at offset 26 |
  | `[[npc:Staghelm]]`, `[[ NPC : Staghelm ]]` | `npc:staghelm` |
  | `[[quest:x y]] [[object:z]] [[item:w]]` | `quest:x y`, `object:z`, `item:w` |
  | `[[Plans: Arcanite Reaper]]` | `plans arcanite reaper` |
  | `[[[cruel barb]]]` | `cruel barb` |
  | `[[]]`, `[[npc:]]`, `[[ ]]`, `[[cruel barb]`, `[cruel barb]`, `[[a⏎b]]` | nothing |
  | `[[cruel barb](http://x)]`, `[[cruel barb]](http://x)` | nothing |
  | `[[https://www.wowhead.com/forever/item=647]]` | nothing |
  | `"[".repeat(2000)`, `"[[".repeat(500) + &"]]".repeat(500)` | nothing |

  Plus `code_and_spoilers_are_ignored`: after `strip_code`, `` `[[a b]]` `` and `||[[a b]]||` find nothing.
- [ ] **Step 2: Run** `cargo test -p wowbot-domain brackets`. Expected: fails to compile.
- [ ] **Step 3: Implement.** At each `[[`, take the text up to the next `]]`. Reject it if it contains `[`, `]`, a line break or `://`, or if `(` follows the `]]`; after a rejection, move on one byte. In `app.rs`, make the new variant resolve to `Ok(None)` for now; nothing registers the extractor yet.
- [ ] **Step 4: Run.** Expected: PASS. Then `scripts/check.sh`, and commit `feat(domain): find [[names]] in messages`.

### Task 3: Names from Postgres

**Files:**
- Modify: `crates/domain/src/view.rs`, `crates/domain/src/text.rs`, `crates/app/src/ports.rs`, `crates/app/src/lib.rs`, `crates/adapter-postgres/src/read/mod.rs`, `crates/adapter-postgres/tests/read.rs`
- Create: `crates/adapter-postgres/src/read/names.rs`, `crates/adapter-postgres/examples/name_search.rs`

**Interfaces:**
- Produces, in `domain`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct Candidate { pub entity: EntityRef, pub name: String, pub quality: Option<Quality>,
      pub item_level: Option<u16>, pub level_min: Option<u16>, pub level_max: Option<u16>, pub zone: Option<String> }
  pub fn candidate_detail(c: &Candidate) -> String;   // text.rs
  ```
- Produces, in `app::ports`:
  ```rust
  pub trait Names: Send + Sync {
      /// Every live entity with a non-blank name.
      fn names(&self) -> impl Future<Output = Result<Vec<(EntityRef, String)>, CatalogError>> + Send;
      /// Menu details, in the order given. Entities no longer live are left out.
      fn candidates(&self, entities: &[EntityRef]) -> impl Future<Output = Result<Vec<Candidate>, CatalogError>> + Send;
  }
  ```

- [ ] **Step 1: Write the failing `candidate_detail` test:** item `"Rare · Item level 24"`; NPC `"Level 62 · Darnassus"`; NPC 10–12 without a zone `"Level 10–12"`; quest `"Level 17"`; object `"Durotar"`; nothing known `""`.
- [ ] **Step 2: Implement** it with the existing `levels`, plus `pub const fn quality_name(q: Quality) -> &'static str`. Run `cargo test -p wowbot-domain`. Expected: PASS.
- [ ] **Step 3: Write the failing Postgres tests** in `tests/read.rs`, as the bot role:
  - `names_lists_live_named_entities`: includes one known entity of each kind from `view_catalog()`. After `UPDATE`s as admin that set `removed_run` on one item and a blank name on another, neither is listed.
  - `candidates_keep_order_and_skip_removed`: ask for a quest, a removed item, an NPC and an item. Expect three back in that order, with quality and item level on the item, level on the quest, and level and zone on the NPC. An empty slice returns an empty list.
- [ ] **Step 4: Run** `cargo test -p wowbot-adapter-postgres --test read`. Expected: fails to compile. **Implement** `Names for PgReader`: `names` is one `UNION ALL` over the four tables; `candidates` is one query joining `unnest($1::text[], $2::int[]) WITH ORDINALITY` to them, with zones from `catalog.spawn_zone`. **Run:** PASS.
- [ ] **Step 5: Write the benchmark example.** It connects with `BOT_DATABASE_URL`, loads names, and times 200 searches each for `sword`, `crual barb`, `tunderfurry`, `smites mighty hamer`, `signet ring of the bronze dragonflight` and an 80-character text. It prints the median and 99th percentile of each, and exits 1 if any 99th percentile is 10 ms or more.
- [ ] **Step 6: Run it** against the dev database (`docker start dev-postgres-1`): `BOT_DATABASE_URL=postgres://wowbot_bot:wowbot_bot@localhost:5433/wowbot cargo run --release -p wowbot-adapter-postgres --example name_search`. Expected: exit 0. Record the numbers in the commit body.
- [ ] **Step 7:** `scripts/check.sh`, then commit `feat(postgres): read names for fuzzy search`.

### Task 4: Searching from the app

**Files:**
- Modify: `crates/app/src/app.rs`, `cooldown.rs`, `lib.rs`, `crates/app/Cargo.toml` (tokio as a dependency; `test-util` in dev), `crates/adapter-discord/src/plan.rs` and `run.rs` (bounds and the new type), `crates/adapter-discord/tests/plan.rs` (`Fake` implements `Names`)
- Create: `crates/app/src/names.rs`

**Interfaces:**
- Consumes: `NameIndex`, `Matches`, `Names`, `Candidate`, `Lookup::Search`.
- Produces:
  ```rust
  pub enum Reply { View(Box<Viewed>), Choice(Choice) }
  pub struct Choice { pub candidates: Vec<Candidate>, pub total: usize }
  pub struct Expansion { pub replies: Vec<Reply> }                     // was `views`
  impl<C: Catalog + Names> App<C> {
      pub async fn expand(..) -> ..;                                   // signature unchanged
      pub async fn reload_names(&self) -> Result<usize, CatalogError>; // names now held
  }
  pub enum Topic { Entity(EntityRef), Search(NameQuery) }              // Cooldown's key, replacing EntityRef
  pub const REFRESH: Duration = Duration::from_secs(600);
  pub const RETRY: Duration = Duration::from_secs(60);
  pub async fn keep_names_fresh<C: Catalog + Names + 'static>(app: Arc<App<C>>); // never returns
  ```
- `on_message` and `run` now need `C: Catalog + Names`; `on_component` stays `C: Catalog`. Until Task 5, `on_message` skips `Reply::Choice`.

- [ ] **Step 1: Write the failing app tests.** The fake's names: items 1 Cruel Barb, 2 and 3 Twin Blade, 50 Ghost Blade (named, but it has no view). `BracketNameExtractor` is registered beside the existing fakes.
  - `a_name_gives_the_same_view_as_its_link`: `[[crual barb]]` → View of item 1.
  - `several_matches_give_a_choice`: `[[twin blade]]` → Choice of 2 and 3, total 2.
  - `replies_keep_message_order`: `[[twin blade]] #1` → Choice, then View.
  - `a_link_and_a_name_for_one_entity_reply_once`: `#1 [[cruel barb]]` → one View.
  - `searches_that_find_nothing_use_the_limit`: `[[zzzz]] [[yyyy]] [[xxxx]] #1` → `None`. And `#50 #51 #52 #1` → View of 1.
  - `a_link_and_a_name_share_the_cooldown`: `#1`, then `[[cruel barb]]` 29 s later → `None`; 31 s later → View.
  - `a_choice_has_its_own_cooldown`: `[[twin blade]]`, then `[[Twin  Blade]]` 29 s later → `None`; in another channel → Choice.
  - `names_not_loaded_means_quiet_and_links_still_work`: without `reload_names`, `[[cruel barb]] #1` → View of 1 only.
  - `a_failed_or_empty_reload_keeps_the_old_names`: load, then make the fake fail, then return no names; `[[cruel barb]]` still matches both times.
  - `entities_gone_since_the_load_are_dropped`: `[[ghost blade]]` → `None`. With `candidates` returning only item 3, `[[twin blade]]` → Choice of 3; returning nothing → `None`.
- [ ] **Step 2: Run** `cargo test -p wowbot-app`. Expected: fails to compile.
- [ ] **Step 3: Implement.** Names live in an `RwLock<Option<Arc<NameIndex>>>`; clone the `Arc` out and never hold the lock across an await. Build the index and search inside `tokio::task::spawn_blocking`. An empty load counts as a failure: `reload_names` returns `Ok(0)` and keeps the old names. After each search, log at info `elapsed_us` and `matches` (0, 1 or the total) only.
- [ ] **Step 4: Run.** Expected: PASS, with the older app tests changed only for `replies`.
- [ ] **Step 5: Write the failing reload test** `reloads_every_ten_minutes_and_retries_after_one`, with `#[tokio::test(start_paused = true)]`. The fake counts `names` calls and returns: an error, then nothing, then names. Expect calls at 0 s, 60 s and 120 s, then none until 720 s.
- [ ] **Step 6: Implement `keep_names_fresh`**, warning on failure or an empty load and logging the count on success. **Run:** PASS.
- [ ] **Step 7:** `scripts/check.sh`, then commit `feat(app): resolve names and keep them fresh`.

### Task 5: The menu, wiring and docs

**Files:**
- Modify: `crates/adapter-discord/src/render/mod.rs`, `custom_id.rs`, `plan.rs`, `lib.rs`, `crates/adapter-discord/tests/render.rs`, `tests/plan.rs`, `bins/wowbot/src/main.rs`, `README.md`

**Interfaces:**
- Consumes: `Reply::Choice`, `Choice`, `candidate_detail`, `keep_names_fresh`, `BracketNameExtractor`.
- Produces: `pub fn render_choice(c: &Choice) -> Vec<Component>`; `ComponentId::Pick`, encoded `v1:pick`.

- [ ] **Step 1: Write the failing tests.**
  - `custom_id`: `Pick` round-trips as `v1:pick`; `v1:pick:x` doesn't parse.
  - Render snapshots:
    - `choice_staghelms`: text `Did you mean…`, a select with placeholder `Pick one…`, labels as names, descriptions as details.
    - `choice_25_of_50`: the text adds a line `Showing 25 of 50`.
    - `choice_same_names`: entries whose label and description both match get ` · #18422` appended (just `#18422` if there's no description).
  - `choice_fits_discord_limits`: 25 candidates with 200-character names give labels and descriptions of at most 100 characters, and the `#id` survives the cut.
  - `plan.rs`: `[[twin]]` gives one public `Reply` holding the menu. A `v1:pick` click with value `item:1` gives the ephemeral view with Share. A missing entity gives "That's no longer in the game data."; a bad value gives "This menu is out of date."
- [ ] **Step 2: Run** `cargo test -p wowbot-adapter-discord`. Expected: fails to compile.
- [ ] **Step 3: Implement.** `Pick` with an entity value shares the existing relation-menu code path. **Run:** PASS, with only new snapshots; no existing `.snap` file changes.
- [ ] **Step 4: Wire the bin.** Register `BracketNameExtractor` beside the Wowhead one, and spawn `keep_names_fresh` before `run`. Don't touch readiness.
- [ ] **Step 5: Update the README.** "Link expansion" becomes "Links and names": `[[name]]`, typos, the four prefixes, the items-then-quests default, and the menu. Add the in-memory names and the 10-minute reload to "The bot".
- [ ] **Step 6:** `scripts/check.sh`, then commit `feat(discord): reply to [[names]] with a view or a menu`.
- [ ] **Step 7: Live check** with the test bot (`cargo run --release -p wowbot`). The user posts, and confirms each reply:
  - `I just got the cool sword [[crual barb]] from the deadmines` → Cruel Barb.
  - `[[npc:Staghelm]]` → the menu; picking an entry opens the private view.
  - `[[sword]]` → no reply.

  The log shows a search time for each and no message text. Stop the bot afterwards.

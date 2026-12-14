# Coin Emoji Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prices in item and quest views show coin emojis, which the bot uploads to its own
Discord application on startup when they're missing. If anything fails, prices stay as plain
`g/s/c` text.

**Architecture:**
- Three original PNG coins are embedded in the adapter.
- At startup, `ensure_coins` uses the HTTP client to find or upload application emojis named
  `coin_gold_v1`, `coin_silver_v1` and `coin_copper_v1`, and returns their IDs or `None`.
- `run()` passes `Option<&CoinEmojis>` through `on_message`/`on_component` into the renderers,
  where `format_money` turns a `Money` into emoji markup.

**Tech Stack:** Rust, twilight-http 0.18 (application emoji endpoints), base64, wiremock (tests),
Python + Pillow (one-off art script).

**Spec:** `docs/superpowers/specs/2026-12-14-coin-emoji-design.md`

## Global Constraints

- **Emoji names:**
  - The names are exactly `coin_gold_v1`, `coin_silver_v1` and `coin_copper_v1`.
  - Markup is `<:NAME:ID>`.
- **Rendered amounts:**
  - Each non-zero part renders as `<number><emoji>`, with parts separated by single spaces.
  - Zero parts are left out.
- **Fallback:** if any lookup or upload fails, or startup takes more than 10 s, there are no coins
  for the run: a warning is logged and all prices use `Money`'s existing `Display`. Never mix
  coins and letters.
- **Startup:** coins never stop or indefinitely delay the bot starting.
- **Domain:** `Money` and its `Display` are unchanged.
- **Art:**
  - The art is original: 64×64 PNG, each a shaded disc with a rim. No Blizzard artwork.
  - Each file must be well under Discord's 256 KiB emoji limit.
- **Code rules:**
  - Workspace lints apply: clippy pedantic and nursery deny, plus no unwrap, expect, panic or
    indexing outside tests.
  - Never log the token.
- **Commits:** end messages with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Do
  not push.

## Review Focus

1. **Discord slow or down at startup:** the bot must still connect within about 10 s, with
   plain prices. Covered by Task 3's `slow_discord_gives_up_within_the_timeout`.
2. **One upload fails** (for example, Discord rejects the image): the result is no coins at all,
   not a mix of coins and letters. Covered by Task 3's `a_failed_upload_means_no_coins`.
3. **Emojis already present:** there must be no uploads. Discord would reject a duplicate name,
   and that would wrongly fall back to plain text. Covered by Task 3's
   `existing_emojis_are_reused_without_uploading`.
4. **Length budget:** emoji markup is about 35 characters per coin, against Discord's text
   budget. A long header must drop whole lines, never cut a `<:…:…>` tag in half. Covered by
   Task 2's `long_quest_rewards_keep_coin_tags_whole`.
5. **The fallback is today's output:** with `None`, every existing snapshot must stay
   byte-for-byte the same. Covered by Task 2 Step 4 (existing snapshots unchanged).

---

### Task 1: Coin art

**Files:**
- Create: `scripts/draw-coins.py`
- Create: `crates/adapter-discord/assets/coin_gold.png`, `coin_silver.png`, `coin_copper.png`
- Create: `crates/adapter-discord/src/coins.rs` (module declared in `lib.rs`)

**Interfaces:**
- Produces: in `coins.rs`, `pub(crate) const COIN_ART: [(&str, &[u8]); 3]` holding
  `("coin_gold_v1", include_bytes!(…gold.png))`, then silver, then copper, in that order.

- [ ] **Step 1: Write the failing test** in `coins.rs`'s test module.
  - `art_is_three_small_64px_pngs`: for each `COIN_ART` entry:
    - the bytes start with the PNG signature `\x89PNG\r\n\x1a\n`;
    - the big-endian width and height at byte offsets 16..20 and 20..24 are both 64;
    - the length is below 256 × 1024.
  - The names are exactly `["coin_gold_v1", "coin_silver_v1", "coin_copper_v1"]`.
- [ ] **Step 2: Run it**
  - Run: `cargo test -p wowbot-adapter-discord --lib art_is`
  - Expected: FAIL to compile, because the assets and `COIN_ART` are missing.
- [ ] **Step 3: Write `scripts/draw-coins.py` and generate the PNGs**
  - Use Pillow. Draw at 256 px and downsample to 64 px with LANCZOS, for smooth edges.
  - Each coin:
    - a transparent background;
    - a filled disc in the base colour;
    - a darker 3-pixel rim;
    - a lighter highlight ellipse at the upper left;
    - a faint inner ring.
  - Colours:

    | Coin | Base | Rim | Highlight |
    |---|---|---|---|
    | Gold | `#E8B923` | `#8A6510` | `#FFF0A0` |
    | Silver | `#C9CED6` | `#6E7480` | `#FFFFFF` |
    | Copper | `#C46A2B` | `#6E3410` | `#F0A070` |

  - Run it with `python3 -I scripts/draw-coins.py`, then add `COIN_ART`.
- [ ] **Step 4: Check the result**
  - Run the test from Step 2. Expected: PASS.
  - Look at the three PNGs (Read tool). They must read as gold, silver and copper coins.
- [ ] **Step 5: Commit**: `feat(discord): original coin art for prices`

### Task 2: Prices render with coins

**Files:**
- Modify: `crates/adapter-discord/src/coins.rs`
- Modify: `crates/adapter-discord/src/render/header.rs` (`build`, `item_lines`, `quest_lines`)
- Modify: `crates/adapter-discord/src/render/mod.rs` (`render`, `render_view`, `render_shared`)
- Modify: `crates/adapter-discord/src/plan.rs` (`on_message`, `on_component`)
- Modify: `crates/adapter-discord/src/lib.rs` (re-exports)
- Modify: `crates/adapter-discord/src/run.rs` (passes `None` for now)
- Test: `crates/adapter-discord/tests/render.rs`, `crates/adapter-discord/tests/plan.rs`

**Interfaces:**
- Produces:
  - `pub struct CoinEmojis { pub gold: Id<EmojiMarker>, pub silver: Id<EmojiMarker>, pub copper: Id<EmojiMarker> }`
    (`Debug, Clone, Copy, PartialEq, Eq`).
  - `pub fn format_money(m: Money, coins: Option<&CoinEmojis>) -> String`. With `None`, the
    result equals `m.to_string()`.
  - New last parameter `coins: Option<&CoinEmojis>` on:
    - `render_view(v, mode, coins)`;
    - `render_shared(v, user, coins)`;
    - `on_message(app, msg, now, coins)`;
    - `on_component(app, c, coins)`;
    - and internally on `header::build`, `item_lines`, `quest_lines` and `render`.
- `lib.rs` re-exports `CoinEmojis` and `format_money`.

- [ ] **Step 1: Write the failing tests**
  - In `tests/render.rs`, with
    `const COINS: CoinEmojis = CoinEmojis { gold: Id::new(1), silver: Id::new(2), copper: Id::new(3) };`:
    - `money_with_coins`:
      - `format_money(Money(304_631), Some(&COINS))` gives
        `"30<:coin_gold_v1:1> 46<:coin_silver_v1:2> 31<:coin_copper_v1:3>"`;
      - `format_money(Money(1500), Some(&COINS))` gives
        `"15<:coin_silver_v1:2>"`;
      - `format_money(Money(7), Some(&COINS))` gives `"7<:coin_copper_v1:3>"`.
    - `money_without_coins_is_the_plain_text`: for `Money(304_631)`, `Money(1500)` and
      `Money(0)`, `format_money(m, None) == m.to_string()`.
    - `item_sell_price_uses_coins`:
      `text(&render_view(&destiny(), Mode::Public, Some(&COINS)))` contains
      `"Sells for 30<:coin_gold_v1:1> 46<:coin_silver_v1:2> 31<:coin_copper_v1:3>"`.
    - `quest_money_reward_uses_coins`: the quest fixture with `money: Some(Money(1500))`
      renders `"Rewards: 15<:coin_silver_v1:2>"`.
    - `long_quest_rewards_keep_coin_tags_whole`:
      - Use a quest with `Money(123_456_789)` and 30 reputation lines of 40-character faction
        names.
      - The rendered text contains `"12345<:coin_gold_v1:1>"`.
      - Every `<:` in the text is followed by a matching `>` before the next whitespace.
  - Update every existing `render_view`/`render_shared`/`on_message`/`on_component` call in
    `tests/` to pass `None`.
- [ ] **Step 2: Run them**
  - Run: `cargo test -p wowbot-adapter-discord`
  - Expected: FAIL to compile, because `CoinEmojis`, `format_money` and the new parameters
    don't exist yet.
- [ ] **Step 3: Implement**
  - `format_money` walks the same three parts as `Money`'s `Display`.
  - Thread `coins` through the listed functions.
  - Replace the two price sites: `Sells for {m}` in `item_lines`, and `m.to_string()` in
    `quest_lines`.
  - In `run.rs`, pass `None` for now (Task 3 supplies the real value).
- [ ] **Step 4: Run the tests and lints**
  - Run: `cargo test -p wowbot-adapter-discord && cargo clippy -p wowbot-adapter-discord --all-targets -- -D warnings`
  - Expected: PASS. **No snapshot changes:** `git status` shows no modified `.snap` files
    (Review Focus 5).
- [ ] **Step 5: Commit**: `feat(discord): render prices with coin emojis when available`

### Task 3: Find or upload the coins at startup

**Files:**
- Modify: `crates/adapter-discord/src/coins.rs`
- Modify: `crates/adapter-discord/src/run.rs` (call it before the gateway loop, then pass
  `coins.as_ref()` to the handlers)
- Modify: `crates/adapter-discord/Cargo.toml`:
  - add `base64` (workspace dep; add it to the root `[workspace.dependencies]` if absent);
  - add dev-deps `wiremock.workspace = true` and `tokio`.
- Test: `crates/adapter-discord/tests/coins.rs`
- Modify: `README.md` (one line under "Running the bot locally", saying the bot uploads three
  coin emojis to its application on first start)

**Interfaces:**
- Consumes: `COIN_ART` (Task 1), `CoinEmojis` (Task 2).
- Produces:
  - `pub async fn ensure_coins(http: &twilight_http::Client, timeout: Duration) -> Option<CoinEmojis>`
    in `coins.rs`.
  - `pub const COIN_TIMEOUT: Duration = Duration::from_secs(10)`.
  - Both are re-exported.
- Behaviour, in order:
  1. `current_user_application` for the application ID.
  2. `get_application_emojis`.
  3. For each `COIN_ART` name missing from the list,
     `add_application_emoji(id, name, "data:image/png;base64,<b64>")`.
  4. Collect the three IDs.
  - The whole call runs under `tokio::time::timeout`.
  - Any error or timeout gives `None`, after
    `tracing::warn!(error = %e, "coin emojis unavailable; prices use plain text")`. On a
    timeout, log a fixed message instead of an error.
  - On success, log `tracing::info!("coin emojis ready")`, recording whether any were uploaded.

- [ ] **Step 1: Write the failing tests** in `tests/coins.rs`.
  - Setup:
    - Build the client with `Client::builder().proxy(server.address().to_string(), true).ratelimiter(None).token("Bot x".into()).build()`
      against a `wiremock::MockServer`.
    - Mock `GET /api/v10/oauth2/applications/@me` returning a minimal application JSON with
      `"id": "42"`.
    - The emoji list lives at `/api/v10/applications/42/emojis`, as `{"items": [...]}`.
  - Tests:
    - `existing_emojis_are_reused_without_uploading`:
      - The list returns all three names with IDs 1, 2 and 3.
      - Mount the `POST` mock with `.expect(0)`.
      - Expected result:
        `Some(CoinEmojis { gold: Id::new(1), silver: Id::new(2), copper: Id::new(3) })`.
    - `missing_emojis_are_uploaded`:
      - The list returns only `coin_gold_v1` (ID 1).
      - `POST` is expected exactly twice. It returns the posted name with ID 2 for silver and
        3 for copper (match on the body containing `"coin_silver_v1"` and
        `"coin_copper_v1"`).
      - Each request body's `image` starts with `data:image/png;base64,iVBORw0KGgo`.
      - Expected result: `Some` with IDs 1, 2 and 3.
    - `a_failed_upload_means_no_coins`: the list is empty; `POST` for silver returns 400.
      Expected result: `None`.
    - `slow_discord_gives_up_within_the_timeout`:
      - The application lookup responds after a 5 s delay.
      - Call with a timeout of 200 ms.
      - Expected: `None`, returned in under 1 s (assert with `Instant`).
    - `unreachable_discord_means_no_coins`: point the client at a closed port. Expected: `None`.
- [ ] **Step 2: Run them**
  - Run: `cargo test -p wowbot-adapter-discord --test coins`
  - Expected: FAIL to compile, because `ensure_coins` is missing. Check that the request paths
    the mocks match are what twilight actually sends. If a path differs, fix the mock and note
    it in the ledger.
- [ ] **Step 3: Implement `ensure_coins`, and call it in `run()`**
  - Call it after the HTTP client is built and before the gateway loop:
    `let coins = ensure_coins(&http, COIN_TIMEOUT).await.map(Arc::new);`.
  - Pass `coins.as_deref()` to `on_message`/`on_component` through `handle`.
- [ ] **Step 4: Run the full checks**
  - Run: `scripts/check.sh`
  - Expected: PASS. Rerun once if the known testcontainers "CreateContainer 500" flake appears.
- [ ] **Step 5: Live check with the test bot** (`.env`)
  - Run: `cargo run -p wowbot`
  - Expected:
    - The log shows `coin emojis ready` (first run: uploaded).
    - A second run also shows `coin emojis ready`, with nothing uploaded.
    - The user pastes an item link with a sell price and sees coins.
  - Stop the bot afterwards.
- [ ] **Step 6: Commit**: `feat(discord): upload coin emojis to the application on startup`

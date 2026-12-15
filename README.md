# wowbot

A Discord bot for **WoW Forever** players. Paste a Wowhead Forever link into a channel and
the bot replies with the thing itself: an item's stats, a quest's objectives and rewards, an
NPC's drops and whereabouts. Nobody has to leave Discord or open Wowhead to see what's being
talked about.

```
you  ▸ anyone got https://www.wowhead.com/forever/item=647 yet?

bot  ▸ Destiny
       Binds when equipped · Two-Hand · Sword
       155 - 233 Damage  Speed 3.60  (53.9 DPS)
       +10 Strength
       Chance on hit: Increases Strength by 200 for 10 sec.
       Item Level 57 · Requires Level 52 · Vendors for 7 (gold) 24 (copper)
       ──────────────────────────────
       Known sources
       Dropped by
       Colossus of Zora — Level 63 · Silithus
       [ Dropped by… ▾ ]
```

## What it does

- **Links and names.** The bot answers two things in a message, up to three per message:
  - Wowhead Forever links to items, quests, NPCs and objects
    (`https://www.wowhead.com/forever/<kind>=<id>`).
  - Names in double square brackets: `I just got [[crual barb]] from the deadmines`. Typos are
    fine, and slips onto a neighbouring key are forgiven most. A plain name finds items and
    quests; `[[npc:Staghelm]]`, `[[object:…]]`, `[[item:…]]` and `[[quest:…]]` search one kind.
    If several things fit, the bot asks "Did you mean…" with a menu. If nothing is close, or far
    too much is, it stays quiet.

  Anything inside `` `code` `` or `||spoilers||` is ignored. The same thing in the same channel is
  answered at most once every 30 seconds, so a busy conversation doesn't fill up with repeats.
- **Rich views.** Each reply is one Discord message, laid out with Components V2. What it shows
  depends on the kind:
  - **Items:** icon, binding, slot, damage and DPS, stats, effects written out in full ("Increases
    Strength by 200 for 10 sec."), level requirements, and the sell price in coin emojis.
  - **Quests:** level, zone, objectives, steps, money, XP and reputation rewards, and who starts
    and ends it.
  - **NPCs:** level, rank, where they spawn, what they drop and which quests they're involved in.
  - **Objects:** where they are and what they contain.
- **Exploring from a view.** Each view lists how the thing connects to others: who drops an item,
  which quest rewards it, what an NPC drops, and so on. A menu under the view opens any of those
  entries. Opened entries appear just for the person who picked them, with a **Share to channel**
  button, so one person browsing doesn't flood the channel.
- **Credits.** Every view links back to Wowhead and names the data versions it came from.

## How it works

The bot never looks anything up on the web while answering. Everything it shows comes from its
own Postgres catalog, which a separate ingest job keeps current. The one exception is item
icons: they're images on Wowhead's CDN, which Discord loads itself.

```
 Polestar (forever-db)  ─┐
 wago.tools (client DB) ─┼─▶  wowbot-ingest  ──▶  Postgres catalog  ──▶  wowbot  ──▶  Discord
 pfQuest (drop tables)  ─┘    every 30 min        (read-only for the bot)
```

### The data

The catalog is built from three public sources:

- **[Polestar](https://github.com/fitzforge/polestar)'s forever-db.** This is the main source:
  WoW Forever's items, quests, NPCs, objects, spawns and loot, published as releases.
- **[wago.tools](https://wago.tools).** The game client's own database tables, for both the
  Forever and Classic Era builds. They supply what forever-db leaves out: item stats, spell
  effects and their descriptions, durations, and zone names.
- **[pfQuest](https://github.com/shagu/pfQuest)'s Classic Era drop tables.** A fallback for drops
  forever-db doesn't list. They're used only where forever-db has nothing for that item and
  that NPC or object. Very large shared loot pools (world drops) are left out.

Spell text in the game data is full of placeholders such as `$s1`, `$d` and `${…}` expressions.
The ingest fills them in from the client tables, so the bot can show "Increases Strength by 200
for 10 sec." rather than a bare spell name. If it can't resolve a placeholder, it shows the
spell's name instead; it never guesses.

### The ingest (`wowbot-ingest`)

A short-lived job that runs every 30 minutes. Each run:

1. **Discovers** the latest source versions, and exits at once if nothing has changed.
2. **Downloads** the forever-db release, the client tables and the pfQuest files.
3. **Assembles** them into the catalog's shape: it joins the sources, resolves the spell text
   and fills drop gaps.
4. **Validates** the result. A run fails if any table's row count moves by more than 10% from
   the last run. This catches a broken upstream release before it reaches players.
5. **Applies** it to Postgres in one transaction. Changed rows are updated in place, and rows
   that disappear upstream are marked as removed, never dropped.

Every step logs as JSON, and a failure can alert a Discord webhook (once per distinct failure).
The ingest is also the only thing that changes the database schema: it runs any pending
migrations first.

### The bot (`wowbot`)

A long-running process with one connection to Discord's gateway:

1. It watches messages for Wowhead Forever links and `[[names]]`.
2. It looks each one up in the catalog, connecting as a database role that can only read the
   catalog. Names are matched in memory first: the bot holds every name in the catalog (about
   58,000), reloads them every 10 minutes, and scores typos by how likely they are on a QWERTY
   keyboard.
3. It lays out the reply within Discord's size limits. Long views are trimmed, with "…and 4
   more" where entries are left out.
4. Menu picks and Share presses are answered the same way.

On startup the bot makes sure its three coin emojis (gold, silver and copper, drawn for this
project) exist on its Discord application, and uploads any that are missing. If that fails,
prices fall back to plain text, like `7g 24c`.

It serves `/livez` and `/readyz` on port 8080. `/readyz` reports ready only while the gateway is
connected and the database answers.

### Code layout

The code is Rust: a domain core with adapters around it. The rules about links, views and data
don't depend on Discord, Postgres or any one data source.

| Crate | Role |
|---|---|
| `crates/domain` | Entities, views, link parsing, fuzzy name matching and text formatting. No I/O. |
| `crates/app` | The bot's use cases: resolving links and names, the cooldown, building views from a catalog. |
| `crates/ingest` | The ingest pipeline: discover, download, assemble, validate, apply. |
| `crates/adapter-polestar` | Reads forever-db releases from GitHub. |
| `crates/adapter-wago` | Reads client tables from wago.tools. |
| `crates/adapter-pfquest` | Reads and parses pfQuest's Lua drop tables. |
| `crates/adapter-postgres` | The catalog: schema migrations, the ingest's writes and the bot's reads. |
| `crates/adapter-discord` | Gateway events, rendering, menus, sharing and the coin emojis. |
| `crates/adapter-alert-webhook` | Ingest failure alerts. |
| `bins/wowbot`, `bins/wowbot-ingest` | The two programs: configuration and wiring. |

The code avoids panics, and strict linting (clippy pedantic and nursery) runs on every pull
request. The design documents are in `docs/superpowers/specs/`.

### Where it runs

Production is a single-node Kubernetes (k3s) cluster on a home VM. Postgres runs inside the
cluster (CloudNativePG), and Cilium network policies limit each pod to the hosts it needs.

Every merge into `main` deploys itself through GitHub Actions:

1. The checks run.
2. Both container images are built and published.
3. A self-hosted runner on the VM migrates the database by running the ingest once.
4. Only then is the bot rolled to the new image.

Pull requests are checked on GitHub's machines and never run anything on the VM.

## More

- [`docs/development.md`](docs/development.md): running the ingest and the bot locally,
  configuration, and the checks.
- [`docs/operations.md`](docs/operations.md): how deploys work, setting up the VM, and day-to-day
  commands.
- [`NOTICE.md`](NOTICE.md): data sources and their licences.

## Licence

GPL-3.0-only.

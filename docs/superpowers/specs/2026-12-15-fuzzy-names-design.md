# Fuzzy name lookups: `[[cruel barb]]`

Status: approved 2026-12-15.

Replaces the search half of section 6.4 in `2026-12-12-wow-forever-link-bot-design.md`, which
planned `pg_trgm`. The slash command in that section stays a later extension.

## Intent

People should be able to talk about items and quests naturally, without going to find a Wowhead
link:

> I just got the cool sword [[crual barb]] from the deadmines

The bot replies with Cruel Barb, exactly as it would to a link. Typing is sloppy in chat, so
names match despite typos, and a slip onto a neighbouring key counts as a smaller mistake than
an unrelated letter.

### Goals
- `[[name]]` gives the same reply as a link to that entity.
- Typos are forgiven, with fat-finger slips forgiven most.
- `[[npc:Staghelm]]` searches one kind. With no prefix, items come first.

### Non-goals
- Slash commands and autocomplete.
- Other keyboard layouts (QWERTZ, AZERTY), other languages, and abbreviations (`[[TF]]`).
- Filters beyond the kind, such as level or quality.

### Anti-goals
- Interrupting a conversation with a wrong guess. If unsure, ask; if clueless, stay quiet.
- Changing how links behave.

## Approaches

- **A. Score every name in the bot's memory (chosen by the user).** About 58,000 names, 2 MB of
  text. Every name gets keyboard-aware scoring, there are no database changes, and it tests as
  plain functions. The cost is a copy of the names that can lag an ingest by a few minutes.
- **B. Postgres shortlists with `pg_trgm`, the bot re-scores.** Rejected: it needs an extension
  and a migration, and the shortlist ignores the keyboard, so it can drop the right answer before
  it's scored.
- **Scoring inside Postgres.** Rejected: slower and harder to test.

## What people type

- `[[text]]`, anywhere in a message, on one line. Text in code or spoilers is ignored, as for links.
- `[[kind:text]]`, where kind is `item`, `quest`, `npc` or `object`, in any case, with spaces
  allowed around it. Any other word before a colon is part of the name: 2,641 items have one
  (`Plans: Arcanite Reaper`).
- Ignored: empty text, text over 80 characters (the longest real name is 74), and
  `[[text](url)]`-style or `[[text]](url)` Markdown links.
- Links and names share the limit of three per message, in order of appearance. **Searches that
  find nothing count towards it**, so one message can't trigger unlimited searches. Links that
  miss keep today's behaviour.
- If a link and a name lead to the same entity, it's shown once.

## Matching

### Preparing names
Both sides are lowercased, accents removed, apostrophes dropped, other punctuation turned into
spaces, and a leading "the" ignored. So `smites mighty hammer` is an exact match for "Smite's
Mighty Hammer", and `defias brotherhood` for "The Defias Brotherhood".

### Cost of a typo

| Mistake | Cost |
|---|---|
| Wrong letter, neighbouring key (`bsrb` → `barb`) | 0.5 |
| Two neighbouring letters swapped (`cloht` → `cloth`) | 0.5 |
| Doubled letter missed or added (`hoger` → `hogger`) | 0.5 |
| Space missed or added (`cruelbarb`) | 0.5 |
| Any other wrong, missing or extra letter (`crual` → `cruel`) | 1 |

Neighbours are the keys touching each other on a US/UK QWERTY letter block, with its row stagger:
`s` touches `w e a d z x`. The builder pins the full table in a test.

The total allowed depends on the length of the prepared search text:

| Length | 1–3 | 4–8 | 9–12 | 13+ |
|---|---|---|---|---|
| Allowed cost | 0 | 1 | 1.5 | 2 |

### Choosing the answer
A search tries these steps in order and stops at the first that finds anything:

1. **Exact:** the whole name.
2. **Typo:** the whole name, within the allowed cost.
3. **Part:** exact, but only some whole words of the name (`vancleef` → "Edwin VanCleef").
4. **Part with a typo:** the same, within the allowed cost.

Within a step, candidates costing less than 0.5 more than the best are kept. If any candidate
looks like developer junk, it's dropped unless nothing else is left. Junk means items starting
`Test `, `QA`, `OLD` or `Monster - `, and any name containing `DNT` as a word or `(test)`. Case
matters: `OLD` is junk, but 61 real names start with `Old ` (Old Icebeard).

**With no prefix**, each step looks at items and quests together. The kind with the lowest cost
wins, and items win ties. NPCs and objects always need their prefix. *(My proposal: the request
was "default to items". Trying quests too lets `[[The Defias Brotherhood]]` work unprefixed,
and an equally good item still wins.)*

### What the bot does with the result

| Result | Reply |
|---|---|
| One entity, from steps 1–3 | Its normal view. |
| One entity, from step 4 | The menu below, with one entry. It's a shaky guess, so it asks. |
| Several entities | The menu below. |
| More than 25 entities from steps 3–4 (`[[sword]]`) | Nothing. A random 25 swords helps nobody. |
| Nothing | Nothing. |

More than 25 entities from steps 1–2 means many share one name (50 items are "Signet Ring of the
Bronze Dragonflight"). The menu shows the first 25 and says "Showing 25 of 50". 25 is Discord's
limit for a menu.

### Checked against the real catalog
These results came from a throwaway prototype of the rules above, run on the dev database's names.
They become the table test, on a small fixture of names.

| Typed | Result |
|---|---|
| `crual barb`, `cruel bsrb`, `cruelbarb` | Cruel Barb |
| `krol blafe` | Krol Blade |
| `linen cloht` | Linen Cloth |
| `heartstone` | Hearthstone |
| `ashkandi` | Ashkandi, Greatsword of the Brotherhood |
| `thunderfury`, `tunderfurry` | Menu: the two Thunderfury items |
| `onyxia` | Menu of 13 items |
| `call of watwr` | Menu: the 22 "Call of Water" quests, not the item "Wall of Water" |
| `defias brotherhood` | Menu: the 7 "The Defias Brotherhood" quests |
| `npc:staghelm`, `npc:stagelm` | Menu: Fandral, Melithar and Arch Druid Fandral Staghelm |
| `npc:hoger` | Hogger |
| `npc:vabcleef` | Menu: Edwin VanCleef |
| `deadmines` | Deadmines Cleaver. A bare word that's part of one item's name is taken at its word. |
| `staghelm` | Menu: 3 quests named "Assisting Arch Druid Staghelm"; NPCs need `npc:` |
| `sword`, `lol what`, `smite's hammer` | Nothing |

## The menu

```
Did you mean…
[ Pick one… ▾ ]
   Fandral Staghelm            Level 62 · Darnassus
   Arch Druid Fandral Staghelm Level 62 · Darnassus
   Melithar Staghelm           Level 5 · Teldrassil
```
(Levels and zones here are illustrative.)

- A public reply to the message, mentioning nobody.
- Each entry has a second line to tell same-named entries apart: items show quality and item
  level; quests their level; NPCs level and zone; objects their zone. If two entries would still
  read the same, the ID is added (`#18422`).
- Order: lowest cost, then shortest name, then ID.
- Picking one opens the normal private view with **Share to channel**, through the existing path.
  Menus keep working after a bot restart.

## How it fits the code

- **`domain`:** a bracket extractor beside the Wowhead one; `Lookup` gains
  `Search { text, kind: Option<EntityKind> }`; the matcher is pure code with no I/O.
- **`app`:**
  - A new port reads all live names (not removed, not blank) and the second-line details for a
    set of entities.
  - `App` holds the current names and swaps in a whole new set on reload, so searches never see
    a half-loaded list.
  - An expansion can now hold a menu as well as a view.
- **`adapter-postgres`:** implements the port with plain reads. The bot's role can already read
  everything needed, so there's no migration.
- **`adapter-discord`:** renders the menu, with a new versioned component ID. Existing IDs are
  unchanged.
- **`bins/wowbot`:** registers the extractor and starts the reload task.

### Loading names
- Loaded in the background at startup and again every 10 minutes. A timer is simpler than
  detecting an ingest, and also catches forced ones.
- Until the first load succeeds, name searches stay quiet and links work normally. Startup and
  readiness don't wait for it.
- A failed load logs a warning, keeps the old names, and tries again after a minute.
- A picked or matched entity that has since gone is handled as today: no reply in the channel, or
  "That's no longer in the game data." on a click.

### Speed and logging
- Target: **under 10 ms per search** (99th percentile, release build, full list), in line with
  rustcord. A benchmark in the repo checks it on the development machine.
- A throwaway single-threaded version of these rules, run on the real names on a Ryzen 9 5900X:

  | Search over 32,090 items and quests | Median | 99th percentile |
  |---|---|---|
  | Score every name | 0.1–22 ms | up to 24 ms |
  | Skip names that can't match first | 0.1–7.5 ms | up to 8.7 ms |

- So names are filtered before scoring: every distinct letter on one side that's missing from the
  other costs at least 0.5, so a name with too many of them can't be within the limit. The filter
  never changes a result. The prototype found the same number of matches with and without it on 331
  generated typos; a test in the repo compares the matches themselves.
- As built, the slowest search in the benchmark takes 8.5 ms at the 99th percentile
  (`smite's hammer`, which finds nothing), and looking up a menu's details under 3 ms.
- The production VM is slower and the pod is capped at half a CPU, so the bot logs each search's
  time, and the live check reads it there. Searches still run off the async threads.
- The pod's 256 MiB limit stays.
- Message text and search text aren't logged, only the time taken and the number of matches.

### Repeats
The 30-second limit per channel applies to the entity found, so a link and a name for the same
item count as the same thing. A menu is limited by its search text and kind, as prepared above.

## Testing
- **Matcher:** the keyboard table, each cost, each length limit on both sides, and the catalog
  table above.
- **Extractor:** prefixes, colons in names, code, spoilers, Markdown links, unclosed brackets,
  empty and over-long text.
- **App:** shared limit and order across links and names, duplicates, repeats, misses counting,
  searching before names load, and a failed reload keeping the old names.
- **Postgres:** removed and unnamed rows are left out; details per kind.
- **Discord:** menu snapshots, including 25 of 50 and same-named entries; picking an entry.
- **Speed:** the filtered and unfiltered matchers agree; the benchmark above.
- **Live:** the test bot, with the message quoted in Intent.

Docs: the README's "Link expansion" section gains names, with the prefixes.

## Left to the builder
Type and function names, the in-memory layout, and the split into tasks.

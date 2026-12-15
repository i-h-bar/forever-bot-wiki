# Development

How to run the ingest and the bot on your own machine, how they are configured, and how
the checks run. For what the project is and how it fits together, see the [README](../README.md).

## Run the ingest locally

Needs Rust 1.100 and Docker.

```sh
docker compose -f dev/compose.yaml up -d      # Postgres 17 on localhost:5433
DATABASE_URL=postgres://wowbot_ingest:wowbot_ingest@localhost:5433/wowbot \
  cargo run -p wowbot-ingest --release
```

The first run downloads about 40 MB and writes about 26,000 items, 15,000 NPCs, 6,000
quests and 100,000 spawns. It exits `0` when the catalog is current (`Unchanged` or
`Applied` in the JSON log) and `1` on any failure. Later runs do nothing until Polestar
publishes a new forever-db release or changes its item database; changed rows are upserted
in place, and rows that disappear upstream are soft-deleted (`removed_run`), never dropped.

The bot reads with the `wowbot_bot` role, which can only `SELECT` from the `catalog` schema:

```sh
psql postgres://wowbot_bot:wowbot_bot@localhost:5433/wowbot \
  -c "select name, damage_min, damage_max, speed_ms from catalog.item where id = 647"
```

### Environment

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | (required) | Postgres URL for the ingest role, which owns the schemas. |
| `INGEST_FORCE` | off | `1` or `true`: apply even when source versions are unchanged. An identical re-apply changes nothing. |
| `INGEST_SKIP_COUNT_CHECK` | off | `1` or `true`: skip the rule that fails a run when a table's row count moves more than 10% since the last run. Use after checking a big upstream change is real. |
| `ALERT_WEBHOOK_URL` | none | Discord webhook for failure alerts. Each distinct failure alerts once. |
| `GITHUB_TOKEN` | none | Optional; raises the GitHub API rate limit. Sent only to the API. |
| `POLESTAR_REPO` | `fitzforge/polestar` | Source repository. |
| `GITHUB_API_URL` | `https://api.github.com` | |
| `GITHUB_RAW_URL` | `https://raw.githubusercontent.com` | |
| `WAGO_URL` | `https://wago.tools` | |
| `RUST_LOG` | `info` | Log filter. |

## Running the bot locally

The bot only reads the catalog and never migrates it, so run the ingest first (and again after
pulling changes that add migrations).

1. Create an application at the [Discord developer portal](https://discord.com/developers/applications)
   and add a bot to it.
2. Under **Bot → Privileged Gateway Intents**, enable **Message Content**. Without it the bot sees
   empty messages and never replies.
3. Copy the bot token into `.env` (git-ignored) as `DISCORD_TOKEN=...`. Never commit it.
4. Invite the bot to a test server, replacing `<APP_ID>` with the application ID from
   **General Information**:

   ```
   https://discord.com/oauth2/authorize?client_id=<APP_ID>&scope=bot&permissions=84992
   ```

   `84992` is View Channels, Send Messages, Embed Links and Read Message History. The bot never
   edits or deletes anyone's message.

   On its first start, the bot uploads three coin emojis (`coin_gold_v1`, `coin_silver_v1` and
   `coin_copper_v1`, drawn by `scripts/draw-coins.py`) to its own application, under
   **Emojis** in the developer portal. Prices use them. If that fails, prices fall back to
   `1g 2s 3c` text.
5. Run it:

   ```sh
   cargo run -p wowbot
   ```

   The bot reads `.env` from the working directory (or a parent) at startup. Variables already
   set in the environment take precedence.

Post `https://www.wowhead.com/forever/item=647` in a channel the bot can see and it replies with
the item. Links inside `` `code` `` or `||spoilers||` are ignored, as is the same link in the same
channel within 30 seconds. Picking an entry in a menu opens it just for you, with a **Share to
channel** button.

| Variable | Default | Meaning |
|---|---|---|
| `DISCORD_TOKEN` | (required) | Bot token (secret, never logged). |
| `BOT_DATABASE_URL` | (required, or `DATABASE_URL`) | `postgres://` URL for the read-only `wowbot_bot` role. Preferred over `DATABASE_URL`, so a `.env` shared with the ingest still connects read-only. |
| `DATABASE_URL` | | Used when `BOT_DATABASE_URL` is unset. |
| `PROBE_ADDR` | `0.0.0.0:8080` | `GET /livez` answers `ok`; `GET /readyz` answers `ready` once the gateway is connected and Postgres responds within 1 s, otherwise 503. |
| `RUST_LOG` | `info` | Log filter. |

## Checks

`scripts/check.sh` runs rustfmt, clippy (pedantic, nursery, no panics) and every test.
The Postgres tests start throwaway `postgres:17` containers, so Docker must be running.

`scripts/check-deploy.sh` validates the Kubernetes manifests (kubeconform and the pod-security
rules), shellchecks the scripts, and dry-runs the deploy script and the runner hook. It needs
`kubectl` and Docker. `scripts/test-cluster-policy.sh` checks the runner's permissions and the
admission policy against a throwaway k3s in Docker (about a minute).

To time name searches against your local catalog (it fails if any reach 10 ms):

```sh
BOT_DATABASE_URL=postgres://wowbot_bot:wowbot_bot@localhost:5433/wowbot \
  cargo run --release -p wowbot-adapter-postgres --example name_search
```

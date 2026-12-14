# wowbot

A Discord bot that turns Wowhead links for **WoW Forever** into rich, in-channel views of
items, quests and NPCs. Data is ingested ahead of time from
[Polestar](https://github.com/fitzforge/polestar) and [wago.tools](https://wago.tools) into
Postgres, with Classic Era drop tables from [pfQuest](https://github.com/shagu/pfQuest) filling
drops Polestar lacks; Wowhead is never called. See `docs/superpowers/specs/` for the design.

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

## Deploying

Every merge into `main` deploys itself (`.github/workflows/release.yml`):

1. **check**: the same checks as pull requests (`ci.yml`).
2. **build**: builds both images and pushes them to `ghcr.io/i-h-bar/wowbot` and
   `ghcr.io/i-h-bar/wowbot-ingest`, tagged with the commit SHA.
3. **deploy**: runs on the self-hosted runner on the VM, in the `production` environment, and calls
   `deploy/scripts/deploy.sh`. It:
   - copies `DISCORD_TOKEN` and `ALERT_WEBHOOK_URL` into Kubernetes Secrets;
   - applies the new ingest image with the bot left untouched and the schedule paused;
   - runs one ingest, which migrates the database, and waits for it;
   - only then rolls the bot to the new image and resumes the schedule.

   If the migration ingest fails, the job's logs show in the Actions run and the running bot is
   left as it was. The schedule stays paused until the next successful deploy.

Pull requests only run `ci.yml` on GitHub's machines. Nothing from a pull request runs on the VM:
the runner's job-started hook refuses anything but `release.yml` on `main` (see
"Bootstrapping the VM"). To redeploy without a new commit, run the **release** workflow by hand from `main`.

### Day to day (on the VM)

```sh
kubectl -n wowbot get pods                       # bot, ingest jobs, Postgres
kubectl -n wowbot logs deploy/wowbot             # bot logs
kubectl -n wowbot logs job/<name>                # one ingest run
# Force a full ingest (ignores the change check and the 10% row-count guard):
kubectl -n wowbot create job --from=cronjob/wowbot-ingest-force manual-$(date +%s)
# Network policy drops in the last 30 minutes:
kubectl -n kube-system exec ds/cilium -c cilium-agent -- \
  hubble observe --namespace wowbot --verdict DROPPED --since 30m
```

## Bootstrapping the VM

One-time setup of the home cluster. Everything here is idempotent.

1. **Create the VM** in Proxmox: Debian 13, 2 vCPU, 4 GB RAM, 40 GB disk, on the LAN, with a
   sudo user reachable over SSH. Nothing needs to be reachable from outside the LAN.
2. **Install the cluster.** Copy `deploy/` to the VM and run `sudo deploy/cluster/install.sh`.
   It installs or converges:
   - k3s (with no flannel, kube-proxy, traefik or servicelb), Cilium with Hubble, and the
     CloudNativePG operator, all at the versions pinned in `deploy/cluster/versions.env`;
   - namespace `wowbot` (Pod Security `restricted`);
   - the deploy runner's namespace-only permissions;
   - Postgres (`wowbot-db`) with roles `wowbot_ingest` and `wowbot_bot`. Their passwords are
     generated once into Secrets and never printed.

   It finishes only when both roles exist.
3. **Add the runner user:** `sudo useradd --create-home --shell /bin/bash gh-runner`. Don't add it
   to `sudo` or `docker`. kubectl comes with k3s (`/usr/local/bin/kubectl`).
4. **Register the runner.** In GitHub: *Settings → Actions → Runners → New self-hosted runner*
   (Linux x64). As `gh-runner`, in `~/actions-runner`, run the download commands it shows, then:
   ```sh
   ./config.sh --url https://github.com/i-h-bar/forever-bot-wiki --token <token> \
     --labels wowbot-deploy --name wowbot-vm --unattended
   ```
   Then, as your sudo user, in that directory: `sudo ./svc.sh install gh-runner && sudo ./svc.sh start`.
5. **Give the runner its kubeconfig:**
   `sudo deploy/cluster/install.sh runner-kubeconfig /home/gh-runner/.kube/wowbot-deployer gh-runner`.
   It can manage the app in `wowbot` and update the two synced Secrets, and nothing else. It
   can't create or delete Secrets, and an admission policy (`deploy/cluster/workload-policy.yaml`)
   lets it run only our own images, by digest, as shipped. So it can't reach the database
   Secrets, and it has nothing cluster-wide.
6. **Lock the runner to releases:**
   `sudo deploy/cluster/install.sh runner-hook /home/gh-runner/actions-runner`, then
   `sudo systemctl restart 'actions.runner.*'`. A root-owned job-started hook
   (`deploy/cluster/runner-allow-job.sh`) then refuses every job except `release.yml` on `main`
   of this repository. This holds even if a fork's pull request workflows are approved by
   mistake.
7. **GitHub settings** (repository *Settings*):
   - *Environments → New environment* `production`:
     - deployment branches: **`main` only**;
     - secrets: `DISCORD_TOKEN` (the production bot's token) and, optionally, `ALERT_WEBHOOK_URL`.
   - *Actions → General → Fork pull request workflows*: require approval for all external
     contributors.
   - *Branches*: protect `main`, requiring a pull request and the `check` status.
8. **First deploy.** Merge into `main` (or run **release** by hand). The first ingest on an empty
   database is a full load and takes a few minutes.
   - GHCR creates both packages as **private**. After the first push, open each package's
     *Package settings* and make it **public**; the cluster has no pull credentials.
   - If that first deploy failed pulling images, re-run it.

To rebuild from scratch, run the same steps on a fresh VM. The catalog refills from the sources on
the first ingest.

## Development

`scripts/check.sh` runs rustfmt, clippy (pedantic, nursery, no panics) and every test.
The Postgres tests start throwaway `postgres:17` containers, so Docker must be running.

`scripts/check-deploy.sh` validates the Kubernetes manifests (kubeconform and the pod-security
rules), shellchecks the scripts, and dry-runs the deploy script and the runner hook. It needs
`kubectl` and Docker. `scripts/test-cluster-policy.sh` checks the runner's permissions and the
admission policy against a throwaway k3s in Docker (about a minute).

## Licence

GPL-3.0-only. Data credits are in `NOTICE.md`.

# Plan 3: deployment, CI and auto-deploy (design)

Builds on section 11 of `2026-12-12-wow-forever-link-bot-design.md`. Where the two differ,
this document wins.

## Intent

Run the bot and the ingest permanently on the user's Proxmox host. Keep `main` healthy with CI
on every pull request, and make a merge into `main` the whole release process: tests, images,
deploy. No `kubectl` by hand for routine releases.

## Goals

- **CI on pull requests:** rustfmt, clippy, the full test suite (including Postgres
  testcontainers) and `cargo deny`, on GitHub-hosted runners.
- **On merge into `main`:** the same checks, then two images built and pushed to GHCR, then an
  automatic deploy to the cluster.
- **Cluster:** a single-node k3s cluster on a blank Debian 13 VM, set up by Claude over SSH by
  following the runbook and running `deploy/cluster/install.sh`. The cluster runs Cilium,
  CloudNativePG, the bot, the ingest CronJobs and Postgres, as in spec section 11.
- **Deploy runner:** a self-hosted GitHub Actions runner on that VM, as a systemd service. This is
  how the user deploys their other projects.
- **Readiness fix:** `/readyz` must not stay at 503 after a non-fatal gateway receive error
  (deferred from the Plan 2 review). Kubernetes now acts on it.

## Non-goals

- GitOps (Flux, Argo CD), Actions Runner Controller, multiple nodes, ingress.
- Database backups beyond Proxmox VM backups (spec section 11).
- Items in `todo.txt` (bot emoji for coin prices, zone borders, more spell tokens and others).
  These come after Plan 3.

## Anti-goals (a failure even if it works)

- **Untrusted code on the VM:** anything from a pull request, especially from a fork, runs on
  the VM. Only pushes to `main` may reach the self-hosted runner, and the runner only deploys
  Kubernetes manifests.
- **Secrets in the wrong place:** a Discord token, webhook URL or database password in git, in an
  image, in a log or on a command line. The bot's secrets live in GitHub's `production`
  environment secrets, which is the user's choice and the pattern of their other bots. Database
  passwords never leave the cluster.
- **An all-powerful runner:** the runner holds cluster-admin credentials or can touch anything
  outside the `wowbot` namespace.
- **Exposure:** anything in the cluster reachable from outside the LAN.

## Constraints

- **The VM:** the user creates a blank Debian 13 VM in Proxmox (minimum 2 vCPU, 4 GB RAM, 40 GB
  disk) and gives Claude SSH access with sudo. It needs outbound internet and no inbound access
  from outside the LAN.
- **Public repo and images:** the repo is public (GPL-3.0), and the images are public on GHCR so
  the cluster needs no pull secret.
- **Migrations:** they run only in the ingest (`catalog.migrate()` before every run). The bot's
  role is read-only. `0004_grants` grants the bot role SELECT **only if `wowbot_bot` already
  exists**, so both roles must exist before the first ingest runs.
- **Separate production bot:** production runs as its own Discord application, not the test bot
  in the local `.env`. Running locally and in production at the same time is fine.

## Approaches considered

| Approach | Trade-off | Outcome |
|---|---|---|
| **A. Self-hosted runner as a systemd service on the VM**; a GitHub-hosted job builds, and a job on the VM runs `kubectl apply` | Simple, matches the user's other deployments, still deploys when the cluster is unhealthy. Needs care because the repo is public. | **Chosen** by the user. |
| B. Actions Runner Controller in the cluster | Fresh runner pod per job, but adds an operator and network-policy exceptions. A broken cluster can't deploy its own fix. | Rejected: overkill for one repo. |
| C. GitOps (Flux) pulling the repo and registry | No credentials leave the cluster, but it's a new system to learn and run, and the user already uses runners. | Rejected. |
| D. GitHub-hosted runner reaching the cluster over a VPN (Tailscale) | Puts cluster credentials and VPN keys in GitHub. | Rejected. |

The images use **glibc on `gcr.io/distroless/cc`** (nonroot), not musl on `distroless/static`
as spec section 11 says. Since Plan 2 the bot links aws-lc-rs, which needs a C toolchain, and
that is fiddlier on musl. The cc image is just as small and locked down. *(Claude's call.)*

## Design

### Repository layout

```
.github/workflows/ci.yml          PR + main checks
.github/workflows/release.yml     main only: build, push, deploy
Dockerfile                        one multi-stage file, two targets (bot, ingest)
deny.toml                         cargo-deny: licences (GPL-3.0-compatible), advisories, sources
deploy/cluster/install.sh         idempotent VM bootstrap (run with sudo, by hand or by Claude)
deploy/cluster/*.yaml             cluster-scoped and admin pieces: namespace, runner RBAC, CNPG Cluster
deploy/base/                      namespaced app manifests (Kustomize)
deploy/overlays/home/             the home overlay; image digests set at deploy time
```

There are two groups of manifests with different owners:

- **Cluster and admin (`deploy/cluster/`):** the namespace with Pod Security labels, the
  `deployer` ServiceAccount and its Role, the CloudNativePG `Cluster` and its role-password
  Secrets. An admin (Claude over SSH, or the user) applies these during bootstrap and on rare
  changes. The runner cannot.
- **App (`deploy/base` + `overlays/home`):** the bot Deployment, the CronJobs `wowbot-ingest`
  and `wowbot-ingest-force`, the ConfigMap, the CiliumNetworkPolicies and the Service, if any.
  The runner applies these on every merge.

### CI (`ci.yml`)

- **Triggers:** `pull_request` and `push` to `main`. It runs on `ubuntu-latest` only and never
  targets the self-hosted runner.
- **Steps:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (Docker is available for testcontainers) and `cargo deny check`.
- **Caching and permissions:** Rust caching (`Swatinem/rust-cache` or similar).
  `permissions: contents: read`. A concurrency group cancels superseded PR runs.
- **No `pull_request_target`** anywhere in the repo.

### Release (`release.yml`)

Trigger: `push` to `main` only, plus `workflow_dispatch` for a manual redeploy from `main`.
Concurrency group `deploy` with no cancelling, so deploys run one at a time in order.

1. **check:** the same checks as CI (a reusable workflow or job), on `ubuntu-latest`.
2. **build:** on `ubuntu-latest`, with `permissions: packages: write`.
   - Build both Dockerfile targets with Buildx and the GHA cache.
   - Push `ghcr.io/i-h-bar/wowbot` and `ghcr.io/i-h-bar/wowbot-ingest`, tagged with the commit SHA.
   - Output both digests.
3. **deploy:** runs on `[self-hosted, wowbot-deploy]` in the GitHub `production` environment,
   which is restricted to the `main` branch. It needs `build` and has
   `permissions: contents: read` only. Steps:
   1. Check out the same commit.
   2. Sync secrets: write the `production` environment secrets into Kubernetes Secrets in
      `wowbot` with `kubectl apply` of a generated manifest.
      - `DISCORD_TOKEN` (required) goes into Secret `wowbot-discord`.
      - `ALERT_WEBHOOK_URL`, if set, goes into `wowbot-alerts`. If it is unset, that Secret is
        deleted and failures are only logged.
      - Values pass through environment variables and a mode-0600 file in `$RUNNER_TEMP` that is
        removed afterwards. They never appear as command-line arguments, which other users on the
        VM could read from the process list, or in output.
      - The bot pod restarts if the token changed: the Secret's hash is a pod-template
        annotation.
   3. Migrate first. Set the ingest image to the new digest and keep the bot image at the digest
      currently running, read from the cluster (or the new one on first deploy). Then
      `kubectl apply -k deploy/overlays/home`.
   4. `kubectl create job --from=cronjob/wowbot-ingest deploy-<short-sha>` and wait for it to
      complete, with a timeout. When the data is unchanged this only runs migrations and exits in
      seconds. On a fresh database it is the first full ingest, which takes minutes.
   5. Set the bot image to the new digest, apply again and `kubectl rollout status
      deployment/wowbot`, with a timeout.
   6. On failure, print the failing pod's logs. Logs never contain secrets (spec).

   The digests are set with `kustomize edit set image` in the runner's checkout. Nothing is
   committed back to git.

### Repo settings (runbook, done once by the user)

- Actions: **"Require approval for all external contributors"** for fork pull requests.
- Environment `production`: deployment branches limited to `main`. Holds the secrets
  `DISCORD_TOKEN` (the production bot's token) and, optionally, `ALERT_WEBHOOK_URL`.
- Branch protection on `main`: require the CI check and a pull request.
- Runner: registered to this repo only, with the label `wowbot-deploy`.

### Self-hosted runner on the VM

- Runs as a dedicated non-root Unix user `gh-runner`, installed as a systemd service by
  `install.sh` (or a runbook step, because registration needs a one-time token from GitHub).
- Its kubeconfig belongs to the ServiceAccount `deployer` in namespace `wowbot`, with a long-lived
  token Secret. Its Role allows get/list/watch/create/update/patch/delete on exactly the kinds the
  app manifests contain, plus pods/log read and jobs create. For Secrets it may only create, and
  only get/update/patch/delete `wowbot-discord` and `wowbot-alerts` by name. It cannot read the
  database Secrets. It has no ClusterRole.
- It is not in the `docker` or `sudo` group. The VM's own admin kubeconfig
  (`/etc/rancher/k3s/k3s.yaml`) is readable only by root.
- It needs `kubectl` and `kustomize` (`kubectl apply -k` is enough).

### Cluster bootstrap (`deploy/cluster/install.sh`)

The steps follow spec section 11, run in order and safe to re-run:

1. Debian packages: `curl`, `ca-certificates`, and `unattended-upgrades` for security updates
   *(Claude's call)*.
2. k3s at a pinned version with
   `--flannel-backend=none --disable-network-policy --disable-kube-proxy --disable=traefik --disable=servicelb`.
3. Helm, then Cilium at a pinned version (`kubeProxyReplacement=true`, Hubble on).
4. The CloudNativePG operator at a pinned version.
5. Apply `deploy/cluster/`. The CNPG `Cluster` `wowbot-db` has one instance and 10 Gi on
   `local-path`. Its managed roles `wowbot_ingest` (owner of database `wowbot`) and `wowbot_bot`
   (login, no other rights) get passwords from Secrets the script generates once (random, never
   printed) unless they already exist.
6. Wait for the `Cluster` to be ready **and both roles to exist** before any ingest can run.

Done by hand afterwards (runbook): register the runner, which needs a one-time token from
GitHub. The bot's secrets arrive with the first deploy.

Database URLs are never stored whole. Host (`wowbot-db-rw.wowbot.svc:5432`), database and user
names are plain config. Each pod loads only its own role's password from the Secret
`install.sh` generated into `DB_PASSWORD`, and Kubernetes composes
`DATABASE_URL=postgres://<role>:$(DB_PASSWORD)@wowbot-db-rw.wowbot.svc:5432/wowbot`. The ingest
uses `wowbot_ingest` and the bot uses `wowbot_bot`. Generated passwords are alphanumeric, so they
need no URL escaping. Everything else comes from the ConfigMap.

### Workloads

As in spec section 11 (bot Deployment with `replicas: 1` and `Recreate`, ingest CronJob every
30 minutes with `concurrencyPolicy: Forbid`, a suspended `wowbot-ingest-force` template, the
restricted pod-security settings and Cilium policies), plus:

- **Ingest:** `activeDeadlineSeconds`, `backoffLimit: 1`, and history limits so finished jobs
  don't pile up.
- **Bot:** probes `/livez` (liveness) and `/readyz` (readiness), and `terminationGracePeriodSeconds`
  above the bot's 5 s gateway close. The bot has no Service: nothing calls it.
- **Network policy:** the egress list in spec section 11 is a starting point. The builder
  confirms the real hosts with Hubble during the first deploy (GHCR pulls are by containerd on
  the node, so they are unaffected). The CNPG operator's access to Postgres is allowed by
  ingress.

### Readiness fix

The bot's `gateway_up` flag goes false on a non-fatal receive error and stays false until the
next Ready or Resumed event. Instead, readiness should only fail when the shard is actually
disconnected: set it false on a gateway close or a fatal error, and true again on Ready, Resumed
or any dispatched event. Test-first, in `adapter-discord::run`.

## Left to the builder

- Pinned versions of k3s, Cilium, CNPG and actions (actions pinned by full commit SHA),
  resource requests and limits, timeouts, and the exact RBAC verbs and kinds.
- Whether `check` in the release workflow reuses `ci.yml` via `workflow_call`.
- The cargo-deny licence allow-list (GPL-3.0-compatible), fixing whatever it reports.
- Runbook wording, and README sections for "Deploying" and "Bootstrapping the VM".

## Decisions from the user

- **Bot identity:** production is a separate Discord application. The `.env` token is for local
  testing only.
- **Secrets:** they live in GitHub's `production` environment secrets, and the deploy job writes
  them into Kubernetes Secrets. This matches the user's other bot projects. Database passwords
  stay generated in the cluster *(Claude's call: the bot doesn't need them from outside)*.
- **Ingest failure alerts:** optional. They are posted only when `ALERT_WEBHOOK_URL` is set
  *(Claude's call, pending the user)*.
- **The VM:** assumed to be the default size (2 vCPU, 4 GB, 40 GB) until the user says
  otherwise. Its address and SSH user come when it exists.

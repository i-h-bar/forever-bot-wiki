# Plan 3: Deployment, CI and Auto-Deploy Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** CI on every pull request, and a merge into `main` that tests, builds and publishes
both images, then deploys them to a single-node k3s cluster on the user's Debian 13 VM through a
self-hosted runner.

**Architecture:** GitHub-hosted jobs check and build. A `production`-environment job on the
self-hosted runner (systemd service on the VM, namespace-scoped kubeconfig) syncs the bot's
secrets from GitHub environment secrets, migrates by running the ingest once, then rolls the
bot. The cluster runs k3s + Cilium + CloudNativePG, bootstrapped by an idempotent `install.sh`.

**Tech Stack:** GitHub Actions, Docker Buildx, cargo-chef, distroless/cc, k3s, Cilium (Helm),
CloudNativePG, Kustomize (`kubectl apply -k`), bash (shellcheck-clean).

**Spec:** `docs/superpowers/specs/2026-12-14-plan-3-deployment-design.md` (wins over section 11 of
`docs/superpowers/specs/2026-12-12-wow-forever-link-bot-design.md`, which it builds on).

## Global Constraints

- **Untrusted code:** nothing from a pull request runs on the VM. Only `push` to `main` (and
  `workflow_dispatch` on `main`) reaches `runs-on: [self-hosted, wowbot-deploy]`, always inside
  `environment: production`. Never use `pull_request_target`.
- **Pinning:** GitHub Actions are pinned by full commit SHA, with the version in a trailing comment.
- **Secrets:**
  - Never in git, images, logs or command-line arguments.
  - The bot's secrets come only from `production` environment secrets: `DISCORD_TOKEN`
    (required) and `ALERT_WEBHOOK_URL` (optional).
  - Database passwords are generated on the VM by `install.sh`, alphanumeric, never printed.
- **Runner RBAC:**
  - The runner's kubeconfig is ServiceAccount `deployer` in namespace `wowbot`, with no
    ClusterRole.
  - For Secrets it may only `create`, and only `get/update/patch/delete` `wowbot-discord` and
    `wowbot-alerts` by name.
- **Images:**
  - `ghcr.io/i-h-bar/wowbot` (target `bot`) and `ghcr.io/i-h-bar/wowbot-ingest` (target `ingest`).
  - Built on glibc with base `gcr.io/distroless/cc-debian12:nonroot`.
  - Manifests reference images by digest.
- **Namespace `wowbot`:**
  - Pod Security `restricted` (enforce).
  - Every container: `runAsNonRoot`, `readOnlyRootFilesystem: true`,
    `allowPrivilegeEscalation: false`, `capabilities.drop: [ALL]`, `seccompProfile: RuntimeDefault`.
  - `automountServiceAccountToken: false` on app pods.
  - Requests and limits on every container.
- **Database:**
  - Host `wowbot-db-rw.wowbot.svc:5432`, database `wowbot`, roles `wowbot_ingest` (owner) and
    `wowbot_bot`.
  - Each pod composes
    `DATABASE_URL=postgres://<role>:$(DB_PASSWORD)@wowbot-db-rw.wowbot.svc:5432/wowbot`.
    The bot's variable is `BOT_DATABASE_URL`, which it prefers.
  - Both roles must exist before the first ingest, because `0004_grants` grants only to existing
    roles.
- **Cluster:**
  - k3s flags: `--flannel-backend=none --disable-network-policy --disable-kube-proxy --disable=traefik --disable=servicelb`.
  - Cilium with `kubeProxyReplacement=true` and Hubble on.
  - Nothing reachable from outside the LAN.
- **Workloads:**
  - Bot: `replicas: 1`, `strategy: Recreate`, probes `/livez` and `/readyz` on 8080.
  - Ingest CronJob `wowbot-ingest`: every 30 min, `concurrencyPolicy: Forbid`.
  - Suspended `wowbot-ingest-force`: `INGEST_FORCE=1`, `INGEST_SKIP_COUNT_CHECK=1`.
- **Workflow:** commit or push only within plan execution. Do not push or merge without asking.
  Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Deploy on a fresh cluster:** the first deploy has no bot Deployment yet, and the first ingest
   is a full load lasting minutes. The deploy must not time out early or try to read a missing
   bot image.
2. **A failed migration ingest:** the bot must not roll. The job's logs are shown, and the
   workflow fails.
3. **Secret values in output:** `set -x`, `kubectl` errors or a `diff` must not echo the token or
   webhook URL. Values must not appear in `ps` output either.
4. **Network policy gaps:**
   - CNPG instance pods need the kube-apiserver.
   - The operator needs Postgres's status port (8000).
   - Without DNS-proxy rules, FQDN egress silently drops.
   - The bot needs both the Discord gateway hosts and `discord.com`.
5. **Readiness flapping:** a transient receive error must not mark the bot unready, and a real
   gateway close must.

---

### Task 1: Readiness that survives transient receive errors

**Files:**
- Modify: `crates/adapter-discord/src/run.rs` (the event loop in `run`, roughly lines 180-215, and
  its `#[cfg(test)]` module)

**Interfaces:**
- Produces: `fn gateway_up_after(current: bool, received: Option<&Event>) -> bool` (private).
  `None` means a receive error.

- [ ] **Step 1: Write the failing tests** in run.rs's test module:

```rust
#[test]
fn receive_errors_keep_the_current_state() {
    assert!(gateway_up_after(true, None));
    assert!(!gateway_up_after(false, None));
}

#[test]
fn ready_resumed_and_dispatches_mean_up_and_close_means_down() {
    assert!(gateway_up_after(false, Some(&Event::Resumed)));
    assert!(gateway_up_after(false, Some(&Event::GatewayReconnect)));
    assert!(!gateway_up_after(true, Some(&Event::GatewayClose(None))));
    assert!(!gateway_up_after(true, Some(&Event::GatewayInvalidateSession(true))));
}
```

- [ ] **Step 2: Run them**
  - Run: `cargo test -p wowbot-adapter-discord --lib gateway_up_after`
  - Expected: FAIL to compile, because `gateway_up_after` is not defined.

- [ ] **Step 3: Implement `gateway_up_after` and use it in the loop.**
  - The rule:
    - `None` keeps `current`.
    - `GatewayClose` and `GatewayInvalidateSession` give `false`.
    - `GatewayReconnect`, `GatewayHeartbeatAck`, `Ready`, `Resumed` and any other event give `true`.
  - The `Err(e)` arm stores `gateway_up_after(current, None)` instead of `false`.
  - Every `Ok(event)` stores `gateway_up_after(current, Some(&event))` before matching.
  - Keep the existing `false` on fatal close and on shutdown.

- [ ] **Step 4: Run tests and lints**
  - Run: `cargo test -p wowbot-adapter-discord && cargo clippy -p wowbot-adapter-discord --all-targets -- -D warnings`
  - Expected: PASS, with no warnings.

- [ ] **Step 5: Commit**: `fix(discord): readiness survives transient gateway receive errors`

### Task 2: Container images

**Files:**
- Create: `Dockerfile`, `.dockerignore`

**Interfaces:**
- Produces: Dockerfile targets `bot` (entrypoint `/wowbot`) and `ingest` (entrypoint
  `/wowbot-ingest`). Both run as the distroless `nonroot` user (65532), with no shell.

- [ ] **Step 1: Write `.dockerignore`**
  - Exclude: `target/`, `.git/`, `.env`, `.idea/`, `.superpowers/`, `todo.txt`, `docs/`, `deploy/`.
  - `.env` must never enter the build context.

- [ ] **Step 2: Write the multi-stage `Dockerfile`**
  - Stages:
    - `chef`: `rust:1.100-bookworm` plus `cargo install cargo-chef --locked`.
    - `planner`: `cargo chef prepare`.
    - `builder`: `cargo chef cook --release --recipe-path recipe.json`, then
      `cargo build --release -p wowbot -p wowbot-ingest`.
    - Final targets `bot` and `ingest` `FROM gcr.io/distroless/cc-debian12:nonroot`, each
      copying one binary, with `USER nonroot:nonroot` and `ENTRYPOINT ["/<binary>"]`.
  - Labels:
    - `org.opencontainers.image.source=https://github.com/i-h-bar/forever-bot-wiki`
    - `org.opencontainers.image.licenses=GPL-3.0-only`

- [ ] **Step 3: Build both targets locally**
  - Run: `docker buildx build --target bot -t wowbot:dev --load . && docker buildx build --target ingest -t wowbot-ingest:dev --load .`
  - Expected: both succeed. aws-lc-sys compiles with the bookworm toolchain.

- [ ] **Step 4: Smoke-run each image without configuration**
  - Run: `docker run --rm wowbot:dev; echo $?; docker run --rm wowbot-ingest:dev; echo $?`
  - Expected: each prints one JSON error log naming a missing variable (`DISCORD_TOKEN must be
    set`, `DATABASE_URL must be set`) and exits `1`. This proves the binary and glibc load.
  - Also run `docker image ls wowbot` and note the size: expect under 60 MB.

- [ ] **Step 5: Commit**: `build: container images for the bot and the ingest`

### Task 3: Licence and advisory gate

**Files:**
- Create: `deny.toml`

- [ ] **Step 1: Install cargo-deny**
  - Run: `cargo install --locked cargo-deny`
  - Expected: installs.

- [ ] **Step 2: Write `deny.toml`**
  - `[licenses]`: an allow list of GPL-3.0-compatible licences actually present, at least MIT,
    Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0,
    Zlib, MPL-2.0, CDLA-Permissive-2.0, OpenSSL, GPL-3.0-only and GPL-3.0-or-later.
    Workspace crates are `GPL-3.0-only`.
  - `[advisories]`: defaults (deny vulnerabilities, and warn on unmaintained crates).
  - `[sources]`: crates.io only.
  - `[bans]`: `multiple-versions = "warn"`.

- [ ] **Step 3: Run it**
  - Run: `cargo deny check`
  - Expected: PASS. For each failure, either add the licence (if GPL-3.0-compatible) or record a
    ledger ruling. Never allow a GPL-incompatible licence silently.

- [ ] **Step 4: Commit**: `build: cargo-deny licence and advisory gate`

### Task 4: CI on pull requests and main

**Files:**
- Create: `.github/workflows/ci.yml`

**Interfaces:**
- Produces: a reusable workflow (`on: workflow_call`, plus `pull_request` and `push` to `main`)
  with job `check`. Task 7 calls it with `uses: ./.github/workflows/ci.yml`.

- [ ] **Step 1: Write `ci.yml`**
  - Header:
    - `permissions: contents: read`.
    - `concurrency: { group: ci-${{ github.ref }}, cancel-in-progress: ${{ github.event_name == 'pull_request' }} }`.
  - Job `check` on `ubuntu-latest`. The toolchain comes from `rust-toolchain.toml`; rustup
    installs it on the first `cargo` call. Steps:
    1. Checkout.
    2. `Swatinem/rust-cache`.
    3. `scripts/check.sh` (fmt, clippy, tests; Docker is available for testcontainers).
    4. `EmbarkStudios/cargo-deny-action` with `command: check`.
  - All actions pinned by SHA. Look up the current release SHAs with
    `gh api repos/<owner>/<repo>/git/ref/tags/<tag>` (follow annotated tags to the commit).

- [ ] **Step 2: Lint the workflow**
  - Run: `docker run --rm -v "$PWD:/repo" -w /repo rhysd/actionlint:latest -color`
  - Expected: no findings.

- [ ] **Step 3: Commit**: `ci: checks on pull requests and main`

### Task 5: App manifests (Kustomize)

**Files:**
- Create:
  - `deploy/base/kustomization.yaml`
  - `deploy/base/configmap.yaml`
  - `deploy/base/bot.yaml`
  - `deploy/base/ingest.yaml`
  - `deploy/base/network-policies.yaml`
  - `deploy/overlays/home/kustomization.yaml`
- Create: `scripts/check-deploy.sh`

**Interfaces:**
- Produces:
  - Deployment `wowbot` (container `bot`, image `ghcr.io/i-h-bar/wowbot`).
  - CronJobs `wowbot-ingest` and `wowbot-ingest-force` (container `ingest`, image
    `ghcr.io/i-h-bar/wowbot-ingest`).
  - ConfigMap `wowbot-config`.
  - Pod labels `app.kubernetes.io/name: wowbot` and `app.kubernetes.io/component: bot|ingest`.
  - The pods consume Secrets `wowbot-discord` (`DISCORD_TOKEN`) and `wowbot-alerts`
    (`ALERT_WEBHOOK_URL`, optional: `optional: true`).
  - They also consume `wowbot-db-ingest` and `wowbot-db-bot` (`password` key, created in Task 6).
  - The overlay `deploy/overlays/home` sets `namespace: wowbot`. Images are left to deploy time.

- [ ] **Step 1: Write `scripts/check-deploy.sh` first** (the test for this task)
  - It renders `kubectl kustomize deploy/overlays/home` and `deploy/cluster`, then validates with
    kubeconform:
    `docker run --rm -i ghcr.io/yannh/kubeconform:latest -strict -summary -ignore-missing-schemas -schema-location default -schema-location 'https://raw.githubusercontent.com/datreeio/CRDs-catalog/main/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json'`
  - Then it asserts, with `kubectl kustomize ... | grep -c`, that:
    - every container has `readOnlyRootFilesystem: true`;
    - no manifest contains `latest`;
    - the overlay contains no `kind: Secret` and no `kind: Namespace`.
  - Then it runs `docker run --rm -v "$PWD:/mnt" koalaman/shellcheck:stable` on every `*.sh`
    under `deploy/` and `scripts/`.
  - Expected now: FAIL, because the overlay doesn't exist yet.

- [ ] **Step 2: Write the manifests**
  - Bot:
    - Env `DISCORD_TOKEN` from `wowbot-discord`, `DB_PASSWORD` from `wowbot-db-bot`.
    - `BOT_DATABASE_URL=postgres://wowbot_bot:$(DB_PASSWORD)@wowbot-db-rw.wowbot.svc:5432/wowbot`,
      `PROBE_ADDR=0.0.0.0:8080`, `RUST_LOG` from the ConfigMap.
    - Probes: liveness `/livez` (period 20 s, failure threshold 3), readiness `/readyz`
      (period 10 s).
    - `terminationGracePeriodSeconds: 15`.
    - Resources: requests 50m/64Mi, limits 500m/256Mi.
  - Ingest CronJob:
    - Schedule `*/30 * * * *`, `concurrencyPolicy: Forbid`.
    - `successfulJobsHistoryLimit: 3`, `failedJobsHistoryLimit: 3`.
    - Job `backoffLimit: 1`, `activeDeadlineSeconds: 1800`, `restartPolicy: Never`.
    - `/tmp` as an `emptyDir` of 64Mi.
    - Env `DB_PASSWORD` from `wowbot-db-ingest`,
      `DATABASE_URL=postgres://wowbot_ingest:$(DB_PASSWORD)@...`, and `ALERT_WEBHOOK_URL`
      (optional secret key).
    - Resources: requests 100m/256Mi, limits 1/1Gi. Check the peak RSS of a local full ingest
      with `/usr/bin/time -v` and set the limit to at least twice that.
  - `wowbot-ingest-force`: the same template with `suspend: true`, `INGEST_FORCE=1` and
    `INGEST_SKIP_COUNT_CHECK=1`.
  - Pod security and `automountServiceAccountToken: false` as in Global Constraints.
  - CiliumNetworkPolicies:
    - Default deny for the namespace (`endpointSelector: {}`, empty ingress and egress).
    - DNS: egress to kube-dns port 53 with `rules.dns: [{matchPattern: "*"}]`.
    - Bot egress: `toFQDNs` `discord.com`, `gateway.discord.gg`, `*.discord.gg` on 443, and
      Postgres pods on 5432. Bot ingress: `fromEntities: [host]` on 8080, for kubelet probes.
    - Ingest egress: `toFQDNs` `api.github.com`, `github.com`, `objects.githubusercontent.com`,
      `release-assets.githubusercontent.com`, `raw.githubusercontent.com`, `wago.tools` and
      `discord.com` on 443, and Postgres on 5432.
    - Postgres pods (`cnpg.io/cluster: wowbot-db`):
      - Ingress from bot and ingest on 5432, and from namespace `cnpg-system` on 8000 and 5432.
      - Egress `toEntities: [kube-apiserver]` (the instance manager talks to the API), plus
        Postgres-to-Postgres within the cluster.

- [ ] **Step 3: Run the check**
  - Run: `scripts/check-deploy.sh`
  - Expected: PASS for the overlay. `deploy/cluster` is missing until Task 6, so the script
    skips a missing directory with a notice.

- [ ] **Step 4: Commit**: `deploy: app manifests and network policies`

### Task 6: Cluster bootstrap

**Files:**
- Create:
  - `deploy/cluster/install.sh`
  - `deploy/cluster/versions.env`
  - `deploy/cluster/kustomization.yaml`
  - `deploy/cluster/namespace.yaml`
  - `deploy/cluster/deployer-rbac.yaml`
  - `deploy/cluster/postgres.yaml`

**Interfaces:**
- Consumes: the Secret names from Task 5.
- Produces:
  - ServiceAccount `deployer` and its token Secret `deployer-token`.
  - CNPG `Cluster` `wowbot-db`.
  - Secrets `wowbot-db-ingest` and `wowbot-db-bot`, of type `kubernetes.io/basic-auth` with keys
    `username` and `password`.
  - `install.sh` subcommands:
    - `install`: the default, idempotent.
    - `runner-kubeconfig <path>`: writes a kubeconfig for `deployer`, mode 0600.

- [ ] **Step 1: Pin versions**
  - Look up the current stable k3s, Cilium, CloudNativePG and Helm releases (GitHub releases
    API) and the CNPG PostgreSQL 18 minimal image tag.
  - Write them to `versions.env` (`K3S_VERSION=`, `CILIUM_VERSION=`, `CNPG_VERSION=`,
    `PG_IMAGE=`), with the date checked as a comment.

- [ ] **Step 2: Write the manifests**
  - `namespace.yaml`: `wowbot` with
    `pod-security.kubernetes.io/enforce: restricted`, plus `audit` and `warn` set to restricted.
  - `deployer-rbac.yaml`:
    - ServiceAccount `deployer`, and Secret `deployer-token` of type
      `kubernetes.io/service-account-token`.
    - A Role with:
      - `apps/deployments`, `batch/cronjobs`, `batch/jobs`, `configmaps` and
        `cilium.io/ciliumnetworkpolicies`: get, list, watch, create, update, patch, delete.
      - `pods` and `pods/log`: get, list, watch.
      - `apps/replicasets`: get, list, watch (for rollout status).
      - `secrets`: create (no names), and get, update, patch, delete with
        `resourceNames: [wowbot-discord, wowbot-alerts]`.
    - A RoleBinding to the ServiceAccount.
  - `postgres.yaml`:
    - `Cluster` `wowbot-db`: 1 instance, `imageName: ${PG_IMAGE}` (substituted by install.sh),
      `storage.size: 10Gi`, `storageClass: local-path`.
    - `bootstrap.initdb`: database `wowbot`, owner `wowbot_ingest`, secret `wowbot-db-ingest`.
    - `managed.roles`: `wowbot_bot` with `login: true`, `passwordSecret: wowbot-db-bot`.
    - Resources: requests 100m/256Mi, limits 1/1Gi.

- [ ] **Step 3: Write `install.sh`**
  - Bash, `set -euo pipefail`, run as root, safe to re-run.
  - Steps:
    1. apt-install `curl ca-certificates unattended-upgrades`.
    2. Install k3s at `$K3S_VERSION` with the Global Constraints flags plus
       `--write-kubeconfig-mode 600`, unless the same version is already running.
    3. Install Helm.
    4. `helm upgrade --install cilium` at `$CILIUM_VERSION` with `kubeProxyReplacement=true`,
       `k8sServiceHost=<node IP>`, `k8sServicePort=6443`, `hubble.relay.enabled=true` and
       `operator.replicas=1`. Then wait for Cilium ready.
    5. `kubectl apply --server-side -f` the CNPG operator manifest at `$CNPG_VERSION`, and wait
       for its Deployment.
    6. Create `wowbot-db-ingest` and `wowbot-db-bot` only if absent. Passwords come from
       `tr -dc 'A-Za-z0-9' </dev/urandom | head -c 32` and are passed via stdin to
       `kubectl create secret generic <name> --type=kubernetes.io/basic-auth --from-literal=username=<role> --from-file=password=/dev/stdin`
       (CNPG requires the basic-auth type). Never print them.
    7. `kubectl apply -k deploy/cluster`, with `PG_IMAGE` substituted.
    8. Wait for `cluster/wowbot-db` condition Ready. Then wait until
       `psql -c "select 1 from pg_roles where rolname='wowbot_bot'"`, run through
       `kubectl exec` on the primary, returns 1.
  - `runner-kubeconfig <path>`: builds a kubeconfig from the `deployer-token` token, the cluster
    CA and `https://127.0.0.1:6443`, and writes it with `umask 077`.

- [ ] **Step 4: Validate**
  - Run: `scripts/check-deploy.sh`
  - Expected: PASS for both directories, and shellcheck clean.

- [ ] **Step 5: Commit**: `deploy: cluster bootstrap script and manifests`

### Task 7: Release workflow and deploy script

**Files:**
- Create: `.github/workflows/release.yml`, `deploy/scripts/deploy.sh`

**Interfaces:**
- Consumes: `ci.yml` (`workflow_call`), the Task 5 object names and the Task 6 RBAC.
- Produces: `deploy.sh`, called with env `BOT_IMAGE` and `INGEST_IMAGE` (full `repo@sha256:...`
  references), `DISCORD_TOKEN`, `ALERT_WEBHOOK_URL` (optional) and `KUBECONFIG`. `DRY_RUN=1`
  prints each kubectl invocation with secret values redacted, instead of running it.

- [ ] **Step 1: Write a dry-run test first**: `scripts/test-deploy-dry-run.sh`
  - It runs `DRY_RUN=1 BOT_IMAGE=ghcr.io/i-h-bar/wowbot@sha256:aaa INGEST_IMAGE=ghcr.io/i-h-bar/wowbot-ingest@sha256:bbb DISCORD_TOKEN=tok-SECRET ALERT_WEBHOOK_URL= deploy/scripts/deploy.sh`.
  - It asserts that:
    1. the output never contains `tok-SECRET`;
    2. the apply with the ingest image comes before `create job` and the migration-job wait,
       which come before the apply with the bot image and `rollout status`;
    3. `wowbot-alerts` is deleted when the URL is empty.
  - Add it to `scripts/check-deploy.sh`.
  - Run it. Expected: FAIL, because `deploy.sh` does not exist yet.

- [ ] **Step 2: Write `deploy.sh`**
  - `set -euo pipefail`, never `set -x`. Steps:
    1. **Secrets:**
       - Write `DISCORD_TOKEN=<value>` to a `mktemp` file under `umask 077`, removed by a `trap`.
       - Apply it with
         `kubectl create secret generic wowbot-discord --from-env-file=<file> --dry-run=client -o yaml | kubectl apply -f -`.
       - Handle `ALERT_WEBHOOK_URL` the same way when set; when empty, run
         `kubectl delete secret wowbot-alerts --ignore-not-found`.
       - Compute a sha256 of the token file into `SECRET_HASH`.
    2. **Overlay:** build a temporary overlay dir whose `kustomization.yaml` has
       `resources: [<repo>/deploy/overlays/home]`, `images:` entries and a
       `patches:` annotation `wowbot/secret-hash: $SECRET_HASH` on the bot pod template.
    3. **Migrate:** keep the bot image at the running one
       (`kubectl get deploy wowbot -o jsonpath=...`, or `BOT_IMAGE` if absent), set the ingest to
       `INGEST_IMAGE` and `kubectl apply -k`. Then
       `kubectl create job --from=cronjob/wowbot-ingest deploy-<12 chars of digest>-<unix time>`.
       Poll `.status.succeeded` and `.status.failed` every 10 s for up to 35 min. On failure or
       timeout, print `kubectl logs job/<name> --tail=200` and exit 1.
    4. **Roll the bot:** set the bot image to `BOT_IMAGE`, `kubectl apply -k`, then
       `kubectl rollout status deployment/wowbot --timeout=5m`. On failure, print the bot's
       logs and exit 1.

- [ ] **Step 3: Write `release.yml`**
  - Triggers: `on: push: branches: [main]` and `workflow_dispatch`.
  - `concurrency: { group: deploy, cancel-in-progress: false }`.
  - Jobs:
    - `check`: `uses: ./.github/workflows/ci.yml`.
    - `build`:
      - `needs: check`, `ubuntu-latest`, `permissions: { contents: read, packages: write }`.
      - Log in to GHCR with `GITHUB_TOKEN`.
      - Build and push both targets with `docker/build-push-action`, using
        `cache-from/to: type=gha,scope=<target>` and tags `:<sha>`.
      - Outputs `bot_image` and `ingest_image` as `<repo>@<digest>`.
    - `deploy`:
      - `needs: build`, `runs-on: [self-hosted, wowbot-deploy]`, `environment: production`,
        `permissions: contents: read`.
      - Checkout, then run `deploy/scripts/deploy.sh` with the images from `needs.build.outputs`.
      - Secrets come in through `env:` from `secrets.DISCORD_TOKEN` and
        `secrets.ALERT_WEBHOOK_URL`, and `KUBECONFIG: /home/gh-runner/.kube/wowbot-deployer`.
  - Actions pinned by SHA.

- [ ] **Step 4: Verify**
  - Run: `scripts/check-deploy.sh` (it now includes the dry-run test) and the actionlint command
    from Task 4.
  - Expected: PASS, with no findings.

- [ ] **Step 5: Commit**: `ci: build, publish and deploy on merge into main`

### Task 8: Runbook

**Files:**
- Modify: `README.md` (new sections "Deploying" and "Bootstrapping the VM"; the "Running the
  bot locally" section stays)

- [ ] **Step 1: Write the runbook.** It covers:
  - **VM:** Debian 13, 2 vCPU, 4 GB RAM, 40 GB disk, a user with sudo and SSH key access.
  - **Bootstrap:** `sudo deploy/cluster/install.sh`, then create the `gh-runner` user.
  - **Runner:**
    - Install it from GitHub's "New self-hosted runner" page, with labels `wowbot-deploy` and
      run as `gh-runner`, via `svc.sh install gh-runner`.
    - Then `sudo deploy/cluster/install.sh runner-kubeconfig /home/gh-runner/.kube/wowbot-deployer`.
    - Install `kubectl` for the runner.
  - **GitHub settings:**
    - Environment `production`: deployment branches `main` only, secrets `DISCORD_TOKEN` and
      optionally `ALERT_WEBHOOK_URL`.
    - Actions: "Require approval for all external contributors".
    - Branch protection on `main`: require the `check` status and a pull request.
    - After the first image push, set both GHCR packages to **public** (they start private).
  - **Day-to-day operations:**
    - Manual ingest: `kubectl -n wowbot create job --from=cronjob/wowbot-ingest-force manual-$(date +%s)`.
    - Logs: `kubectl -n wowbot logs deploy/wowbot`.
    - Hubble: `cilium hubble port-forward` + `hubble observe -n wowbot --verdict DROPPED`.
    - Redeploy: run the workflow by hand from `main`.
  - **Security notes:** only `main` reaches the VM; the runner is namespace-scoped; database
    passwords are generated in the cluster.
  - Remove the section-11 claim that deploys are by hand.

- [ ] **Step 2: Verify the links and commands** against the files from Tasks 5-7, then run
  `scripts/check.sh && scripts/check-deploy.sh`.
  - Expected: PASS.

- [ ] **Step 3: Commit**: `docs: deployment runbook`

### Task 9: Bootstrap the VM and the first deploy (live; needs the user)

**Files:**
- Modify (only if Hubble shows drops): `deploy/base/network-policies.yaml`

This task needs the user's actions, marked **USER**. They are the only stops in this plan.

- [ ] **Step 1: USER**: create the Debian 13 VM and give its address and SSH user (with sudo).
- [ ] **Step 2: Copy and install.**
  - Over SSH, copy the repo's `deploy/` directory to the VM and run
    `sudo deploy/cluster/install.sh`.
  - Expected:
    - k3s node `Ready`, all Cilium pods ready, CNPG operator ready;
    - `cluster/wowbot-db` Ready and both roles present;
    - a second run of the script changes nothing.
- [ ] **Step 3: USER** sets up the GitHub side:
  - adds the `production` environment and its secrets;
  - applies the repo settings;
  - gets a runner registration token, or registers the runner themselves on the VM following
    the runbook. Claude then writes the runner kubeconfig.
  - Expected: the runner shows "Idle" in GitHub with label `wowbot-deploy`.
- [ ] **Step 4: Ask before pushing**, then push the branch and open the PR.
  - Expected: `ci.yml` passes on the PR. The VM runs nothing for the PR (check the runner's job
    history).
- [ ] **Step 5: USER** merges.
  - Expected:
    - `release.yml` checks, builds and pushes;
    - **USER** makes both packages public (first time only);
    - the deploy migrates with a full first ingest (several minutes), then the bot rolls and is
      ready.
    - If the deploy failed only because the packages were private, re-run it from the Actions
      page.
- [ ] **Step 6: Live checks**
  - `kubectl -n wowbot get pods`: the bot is `1/1 Running`.
  - The last ingest job `Complete`.
  - A Forever link in the server gets a reply from the production bot.
  - Run `hubble observe -n wowbot --verdict DROPPED --since 30m`. For each legitimate dropped
    flow, add its FQDN or entity to `network-policies.yaml`, commit and merge through the normal
    PR flow, which also exercises a second deploy.
  - Expected: no unexplained drops.
- [ ] **Step 7: Record the results** (versions running, first-ingest duration, image sizes) in
  the ledger and the final message.

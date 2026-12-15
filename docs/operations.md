# Operations

How production is deployed and run: the automatic deploy on every merge into `main`, the
one-time setup of the home VM, and day-to-day commands. For what the project is and how it
fits together, see the [README](../README.md).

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

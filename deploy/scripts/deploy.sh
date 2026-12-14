#!/usr/bin/env bash
# Deploys one commit to the home cluster. Run by the release workflow on the
# self-hosted runner, from a checkout of that commit.
#
# Environment:
#   BOT_IMAGE, INGEST_IMAGE  full references by digest (repo@sha256:...)
#   DISCORD_TOKEN            the production bot's token (required)
#   ALERT_WEBHOOK_URL        optional; when empty the alerts Secret is removed
#   KUBECONFIG               the deployer ServiceAccount's kubeconfig
#   DRY_RUN=1                print what would run (secrets never included)
#
# Order: sync Secrets; apply the app with the new ingest image while the bot
# is left untouched and the scheduled ingest is paused; run one ingest (which
# migrates the schema) and wait for it; only then roll the bot and resume the
# schedule. A failed migration leaves the running bot as it was.
#
# Never `set -x`: the Secret manifests' contents pass through this shell.
set -euo pipefail
umask 077

NS=wowbot
DRY_RUN=${DRY_RUN:-0}
repo=$(cd "$(dirname "$0")/../.." && pwd)

die() {
    printf 'deploy: %s\n' "$*" >&2
    exit 1
}
log() { printf '==> %s\n' "$*"; }

# kubectl in the app namespace, or its command line when dry-running.
k() {
    if [ "$DRY_RUN" = 1 ]; then
        printf 'kubectl %s --namespace %s\n' "$*" "$NS"
        return 0
    fi
    kubectl "$@" --namespace "$NS"
}

digest_ref='^ghcr\.io/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$'
[[ ${BOT_IMAGE:-} =~ $digest_ref ]] || die "BOT_IMAGE must be a ghcr.io reference by digest"
[[ ${INGEST_IMAGE:-} =~ $digest_ref ]] || die "INGEST_IMAGE must be a ghcr.io reference by digest"
[ -n "${DISCORD_TOKEN:-}" ] || die "DISCORD_TOKEN is not set (production environment secret)"

work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/wowbot-deploy.XXXXXX")
# Kustomize only follows resources relative to the kustomization, so the
# per-phase kustomizations live next to the overlay they build on.
render=$(mktemp -d "$repo/deploy/.release.XXXXXX")
trap 'rm -rf "$work" "$render"' EXIT

# --- Secrets -----------------------------------------------------------------

# Writes a one-key Secret manifest; the value goes through builtins only, so
# it never appears in a process's arguments.
secret_manifest() {
    local name=$1 key=$2 value=$3
    local file="$work/$name.yaml"
    value=${value%$'\n'}
    value=${value%$'\r'}
    cat >"$file" <<EOF
apiVersion: v1
kind: Secret
metadata:
  name: $name
type: Opaque
data:
  $key: $(printf '%s' "$value" | base64 -w0)
EOF
    printf '%s' "$file"
}

log "syncing Secrets"
discord=$(secret_manifest wowbot-discord DISCORD_TOKEN "$DISCORD_TOKEN")
# Server-side apply keeps the values out of a last-applied annotation.
k apply --server-side --field-manager=wowbot-deploy -f "$discord"
hashed=("$discord")
if [ -n "${ALERT_WEBHOOK_URL:-}" ]; then
    alerts=$(secret_manifest wowbot-alerts ALERT_WEBHOOK_URL "$ALERT_WEBHOOK_URL")
    k apply --server-side --field-manager=wowbot-deploy -f "$alerts"
    hashed+=("$alerts")
else
    k delete secret wowbot-alerts --ignore-not-found
fi
# Changes to the Secrets restart the bot through this pod annotation.
secret_hash=$(cat "${hashed[@]}" | sha256sum | cut -c1-16)

# --- Rendering ---------------------------------------------------------------

images() {
    cat <<EOF
images:
  - name: ghcr.io/i-h-bar/wowbot-ingest
    digest: ${INGEST_IMAGE#*@}
EOF
    if [ "${1:-}" = with-bot ]; then
        cat <<EOF
  - name: ghcr.io/i-h-bar/wowbot
    digest: ${BOT_IMAGE#*@}
EOF
    fi
}

suspend_ingest() {
    cat <<EOF
  - target:
      kind: CronJob
      name: wowbot-ingest
    patch: |-
      - op: add
        path: /spec/suspend
        value: $1
EOF
}

# Migrate: everything except the bot Deployment, with the schedule paused.
mkdir "$render/migrate"
{
    printf 'apiVersion: kustomize.config.k8s.io/v1beta1\nkind: Kustomization\n'
    printf 'resources:\n  - ../../overlays/home\n'
    images
    printf 'patches:\n'
    cat <<'EOF'
  - patch: |-
      $patch: delete
      apiVersion: apps/v1
      kind: Deployment
      metadata:
        name: wowbot
EOF
    suspend_ingest true
} >"$render/migrate/kustomization.yaml"

# Roll: everything, new images, schedule resumed.
mkdir "$render/roll"
{
    printf 'apiVersion: kustomize.config.k8s.io/v1beta1\nkind: Kustomization\n'
    printf 'resources:\n  - ../../overlays/home\n'
    images with-bot
    printf 'patches:\n'
    suspend_ingest false
    cat <<EOF
  - target:
      kind: Deployment
      name: wowbot
    patch: |-
      - op: add
        path: /spec/template/metadata/annotations
        value:
          wowbot/secret-hash: "$secret_hash"
EOF
} >"$render/roll/kustomization.yaml"

apply_phase() {
    local phase=$1
    if [ "$DRY_RUN" = 1 ]; then
        kubectl kustomize "$render/$phase" | sed "s/^/render $phase: /"
    fi
    k apply --server-side --force-conflicts --field-manager=wowbot-deploy -k "$render/$phase"
}

# Polls until fn succeeds or the deadline passes. 35 min covers the ingest's
# 30 min activeDeadlineSeconds.
WAIT_SECONDS=2100

ingest_idle() {
    [ -z "$(k get cronjob wowbot-ingest -o 'jsonpath={.status.active}')" ]
}

# Prints Complete or Failed once the Job has finished.
job_outcome() {
    local types
    types=" $(k get job "$1" -o 'jsonpath={range .status.conditions[?(@.status=="True")]}{.type}{" "}{end}') "
    case $types in
    *" Complete "*) echo Complete ;;
    *" Failed "*) echo Failed ;;
    esac
}

# --- Migrate -----------------------------------------------------------------

log "applying the new ingest (bot unchanged, schedule paused)"
apply_phase migrate

if [ "$DRY_RUN" != 1 ]; then
    log "waiting for any scheduled ingest to finish"
    deadline=$((SECONDS + WAIT_SECONDS))
    until ingest_idle; do
        ((SECONDS < deadline)) || die "a scheduled ingest is still running"
        sleep 10
    done
fi

digest=${INGEST_IMAGE#*@sha256:}
job="deploy-${digest:0:12}-$(date +%s)"
log "running the migration ingest as job/$job"
k create job "$job" --from=cronjob/wowbot-ingest

if [ "$DRY_RUN" = 1 ]; then
    echo "wait job/$job"
else
    deadline=$((SECONDS + WAIT_SECONDS))
    outcome=
    while [ -z "$outcome" ]; do
        ((SECONDS < deadline)) || break
        sleep 10
        outcome=$(job_outcome "$job")
    done
    if [ "$outcome" != Complete ]; then
        echo "::error::migration ingest job/$job ${outcome:-timed out}; the bot was not changed" >&2
        k logs "job/$job" --tail=200 || true
        exit 1
    fi
    log "migration ingest complete"
fi

# --- Roll the bot ------------------------------------------------------------

log "rolling the bot"
apply_phase roll
if ! k rollout status deployment/wowbot --timeout=5m; then
    echo "::error::the bot did not become ready" >&2
    k logs deployment/wowbot --tail=200 || true
    exit 1
fi
log "deployed"

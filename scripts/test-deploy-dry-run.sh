#!/usr/bin/env bash
# Runs deploy/scripts/deploy.sh in DRY_RUN mode (no cluster) and checks what
# it would do: secrets never echoed, the bot rolls only after the migration
# ingest succeeds, the bot is left alone during migration, and an unset
# alert webhook removes its Secret. Needs kubectl (for `kubectl kustomize`).
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
    echo "test-deploy-dry-run: $*" >&2
    echo "--- output ---" >&2
    printf '%s\n' "$out" >&2
    exit 1
}

bot=ghcr.io/i-h-bar/wowbot@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
ingest=ghcr.io/i-h-bar/wowbot-ingest@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

run() {
    DRY_RUN=1 BOT_IMAGE=$bot INGEST_IMAGE=$ingest KUBECONFIG=/nonexistent \
        DISCORD_TOKEN=tok-SECRET-value ALERT_WEBHOOK_URL=$1 \
        deploy/scripts/deploy.sh 2>&1
}

# Line number of the first line matching an extended regex.
line_of() {
    grep -nE -m1 -- "$1" <<<"$out" | cut -d: -f1
}

out=$(run '') || fail "deploy.sh failed"

grep -q 'tok-SECRET' <<<"$out" && fail "the Discord token appeared in the output"

migrate=$(line_of "^render migrate: .*image: $ingest")
[ -n "$migrate" ] || fail "no migrate render with the new ingest image"
migrate_render=$(grep -E '^render migrate: ' <<<"$out")
roll_render=$(grep -E '^render roll: ' <<<"$out")
grep -q "$bot" <<<"$migrate_render" && fail "the migrate step touches the bot"
grep -q "kind: Deployment" <<<"$migrate_render" &&
    fail "the migrate step applies the bot Deployment"
[ "$(grep -c 'suspend: true' <<<"$migrate_render")" = 2 ] ||
    fail "the scheduled ingest is not suspended during migration"
[ "$(grep -c 'suspend: true' <<<"$roll_render")" = 1 ] ||
    fail "the scheduled ingest stays suspended after the deploy"

created=$(line_of '^kubectl create job .*--from=cronjob/wowbot-ingest')
waited=$(line_of '^wait job/deploy-')
roll=$(line_of "^render roll: .*image: $bot")
status=$(line_of '^kubectl rollout status deployment/wowbot')
for n in created waited roll status; do
    [ -n "${!n}" ] || fail "missing step: $n"
done
[ "$migrate" -lt "$created" ] && [ "$created" -lt "$waited" ] &&
    [ "$waited" -lt "$roll" ] && [ "$roll" -lt "$status" ] ||
    fail "steps out of order: migrate=$migrate create=$created wait=$waited roll=$roll status=$status"

# The deployer may not create or delete Secrets, only patch the two
# pre-created ones, so an unset webhook is written as an empty value.
grep -q 'delete secret' <<<"$out" && fail "deploy.sh must never delete Secrets"
grep -qE '^kubectl apply --server-side .*wowbot-alerts' <<<"$out" ||
    fail "an empty ALERT_WEBHOOK_URL must still be applied (as empty) to wowbot-alerts"

out=$(run 'https://discord.com/api/webhooks/1/hook-SECRET') || fail "deploy.sh failed with a webhook"
grep -q 'hook-SECRET' <<<"$out" && fail "the webhook URL appeared in the output"
grep -q 'delete secret wowbot-alerts' <<<"$out" && fail "a set webhook must not delete its Secret"
grep -qE '^kubectl apply --server-side .*wowbot-alerts' <<<"$out" ||
    fail "a set webhook must be applied as wowbot-alerts"

echo "test-deploy-dry-run: ok"

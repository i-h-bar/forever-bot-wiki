#!/usr/bin/env bash
# Checks the deploy runner's job-started hook: it admits only release.yml
# on main of this repository, for push or manual dispatch, and refuses the rest.
set -euo pipefail
cd "$(dirname "$0")/.."
hook=deploy/cluster/runner-allow-job.sh
repo=i-h-bar/forever-bot-wiki
release="$repo/.github/workflows/release.yml@refs/heads/main"

# run EXPECT REPOSITORY EVENT REF WORKFLOW_REF
run() {
    local expect=$1 got=0
    env -i PATH="$PATH" GITHUB_REPOSITORY="$2" GITHUB_EVENT_NAME="$3" GITHUB_REF="$4" \
        GITHUB_WORKFLOW_REF="$5" "$hook" >/dev/null 2>&1 || got=1
    if [ "$got" != "$expect" ]; then
        echo "test-runner-hook: expected exit $expect for $*" >&2
        exit 1
    fi
}

run 0 "$repo" push refs/heads/main "$release"
run 0 "$repo" workflow_dispatch refs/heads/main "$release"
run 1 "$repo" pull_request refs/pull/7/merge "$repo/.github/workflows/release.yml@refs/pull/7/merge"
run 1 "$repo" pull_request_target refs/heads/main "$release"
run 1 "$repo" push refs/heads/feature "$repo/.github/workflows/release.yml@refs/heads/feature"
run 1 "$repo" push refs/heads/main "$repo/.github/workflows/ci.yml@refs/heads/main"
run 1 "$repo" push refs/heads/main "$repo/.github/workflows/evil.yml@refs/heads/main"
run 1 someone/fork push refs/heads/main "someone/fork/.github/workflows/release.yml@refs/heads/main"
run 1 "" "" "" ""
echo "test-runner-hook: ok"

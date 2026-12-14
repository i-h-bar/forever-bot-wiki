#!/usr/bin/env bash
# Job-started hook for the self-hosted deploy runner (installed root-owned by
# `install.sh runner-hook`). The runner runs it before every job; a non-zero
# exit fails the job before any of its steps run. Only the release workflow,
# on main of this repository, for a push or a manual dispatch, may run here.
# This holds even if someone approves a fork's pull request workflows.
set -euo pipefail

repo=i-h-bar/forever-bot-wiki

deny() {
    echo "runner policy: refusing this job: $*" >&2
    exit 1
}

[ "${GITHUB_REPOSITORY:-}" = "$repo" ] || deny "repository is not $repo"
case "${GITHUB_EVENT_NAME:-}" in
push | workflow_dispatch) ;;
*) deny "event ${GITHUB_EVENT_NAME:-unset} is not push or workflow_dispatch" ;;
esac
[ "${GITHUB_REF:-}" = refs/heads/main ] || deny "ref is not refs/heads/main"
[ "${GITHUB_WORKFLOW_REF:-}" = "$repo/.github/workflows/release.yml@refs/heads/main" ] ||
    deny "workflow is not release.yml on main"

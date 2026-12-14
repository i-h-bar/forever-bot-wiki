#!/usr/bin/env bash
# Validates the Kubernetes manifests and deploy scripts without a cluster:
# kubeconform schemas, the pod-security rules every container must follow,
# no `:latest`, no Secret or Namespace in the app overlay, and shellcheck.
# Needs kubectl and Docker.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
    echo "check-deploy: $*" >&2
    exit 1
}

kubeconform() {
    docker run --rm -i ghcr.io/yannh/kubeconform:latest -strict -summary \
        -ignore-missing-schemas \
        -schema-location default \
        -schema-location 'https://raw.githubusercontent.com/datreeio/CRDs-catalog/main/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json'
}

yq() {
    docker run --rm -i mikefarah/yq:4 "$@"
}

# Counts across every pod template in a rendered stream.
count() {
    yq ea "[.. | select(has(\"containers\")) | (.containers + (.initContainers // []))[] | select($1)] | length" -
}

for dir in deploy/overlays/home deploy/cluster; do
    if [ ! -d "$dir" ]; then
        echo "check-deploy: skipping $dir (not present yet)"
        continue
    fi
    rendered=$(kubectl kustomize "$dir")
    printf '%s\n' "$rendered" | kubeconform
    if grep -q ':latest' <<<"$rendered"; then
        fail "$dir references a :latest image"
    fi
    total=$(printf '%s\n' "$rendered" | count 'true')
    for rule in \
        '.securityContext.readOnlyRootFilesystem == true' \
        '.securityContext.allowPrivilegeEscalation == false' \
        '(.securityContext.capabilities.drop // []) | contains(["ALL"])' \
        '.resources.limits.memory != null and .resources.limits.cpu != null' \
        '.resources.requests.memory != null and .resources.requests.cpu != null'; do
        ok=$(printf '%s\n' "$rendered" | count "$rule")
        [ "$ok" = "$total" ] || fail "$dir: $ok of $total containers satisfy: $rule"
    done
    pods=$(printf '%s\n' "$rendered" | yq ea '[.. | select(has("containers"))] | length' -)
    for rule in \
        '.securityContext.runAsNonRoot == true' \
        '.securityContext.seccompProfile.type == "RuntimeDefault"' \
        '.automountServiceAccountToken == false'; do
        ok=$(printf '%s\n' "$rendered" | yq ea "[.. | select(has(\"containers\")) | select($rule)] | length" -)
        [ "$ok" = "$pods" ] || fail "$dir: $ok of $pods pod specs satisfy: $rule"
    done
    echo "check-deploy: $dir ok ($total containers in $pods pod specs)"
done

overlay=$(kubectl kustomize deploy/overlays/home)
if grep -qE '^kind: (Secret|Namespace)$' <<<"$overlay"; then
    fail "the app overlay must not contain Secrets or the Namespace"
fi

mapfile -t scripts < <(find deploy scripts -name '*.sh' -type f | sort)
docker run --rm -v "$PWD:/mnt" -w /mnt koalaman/shellcheck:stable -x "${scripts[@]}"
for t in scripts/test-*.sh; do
    if [ -e "$t" ]; then "$t"; fi
done
echo "check-deploy: all ok"

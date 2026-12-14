#!/usr/bin/env bash
# Checks, against a throwaway k3s in Docker, that the deploy runner's
# identity (ServiceAccount wowbot/deployer) can deploy the app but cannot
# reach the database Secrets: no Secret create or delete, and no workloads
# other than our own images, by digest, as shipped (no command override, no
# other ServiceAccount, no mounted Secrets). Needs Docker (privileged) and
# kubectl; takes about a minute. Not part of check-deploy.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

name=wowbot-policy-test
port=16444
work=$(mktemp -d)
cleanup() {
    docker rm -f "$name" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

k3s_version=$(sed -n 's/^K3S_VERSION=//p' deploy/cluster/versions.env | tr + -)
docker rm -f "$name" >/dev/null 2>&1 || true
docker run -d --name "$name" --privileged -p "127.0.0.1:$port:6443" \
    "rancher/k3s:$k3s_version" server --disable=traefik --disable=servicelb \
    --disable=metrics-server >/dev/null
for _ in $(seq 1 60); do
    if docker cp "$name:/etc/rancher/k3s/k3s.yaml" "$work/admin.yaml" 2>/dev/null; then
        sed -i "s#https://127.0.0.1:6443#https://127.0.0.1:$port#" "$work/admin.yaml"
        KUBECONFIG=$work/admin.yaml kubectl get --raw /readyz >/dev/null 2>&1 && break
    fi
    sleep 2
done

admin() { KUBECONFIG=$work/admin.yaml kubectl "$@"; }
deployer() { KUBECONFIG=$work/deployer.yaml kubectl --namespace wowbot "$@"; }

cilium=$(sed -n 's/^CILIUM_VERSION=//p' deploy/cluster/versions.env)
admin apply -f "https://raw.githubusercontent.com/cilium/cilium/v$cilium/pkg/k8s/apis/cilium.io/client/crds/v2/ciliumnetworkpolicies.yaml" >/dev/null 2>&1
# Everything in deploy/cluster except the CNPG Cluster (no operator here).
admin apply -f deploy/cluster/namespace.yaml >/dev/null
for f in deploy/cluster/*.yaml; do
    case $f in */kustomization.yaml | */postgres.yaml | */namespace.yaml) continue ;; esac
    admin apply -f "$f" >/dev/null
done
for s in wowbot-discord wowbot-alerts wowbot-db-bot wowbot-db-ingest; do
    admin -n wowbot create secret generic "$s" >/dev/null
done
for _ in $(seq 1 30); do
    token=$(admin -n wowbot get secret deployer-token -o 'jsonpath={.data.token}' | base64 -d)
    [ -n "$token" ] && break
    sleep 1
done
ca=$(admin -n wowbot get secret deployer-token -o 'jsonpath={.data.ca\.crt}')
(
    umask 077
    cat >"$work/deployer.yaml" <<EOF
apiVersion: v1
kind: Config
clusters: [{name: t, cluster: {server: "https://127.0.0.1:$port", certificate-authority-data: $ca}}]
users: [{name: deployer, user: {token: $token}}]
contexts: [{name: t, context: {cluster: t, user: deployer, namespace: wowbot}}]
current-context: t
EOF
)
# Policies take a moment to be enforced after creation.
sleep 5

failures=0
pass() { echo "  ok: $*"; }
bad() {
    echo "  FAIL: $*" >&2
    failures=$((failures + 1))
}

allowed() {
    local what=$1
    shift
    if out=$("$@" 2>&1); then pass "$what"; else bad "$what was refused: $out"; fi
}
# Must be refused, and by the named mechanism (not, say, Pod Security).
refused() {
    local what=$1 by=$2
    shift 2
    if out=$("$@" 2>&1); then
        bad "$what was allowed"
    elif grep -qi "$by" <<<"$out"; then
        pass "$what refused"
    else
        bad "$what refused for another reason: $out"
    fi
}

digest=sha256:$(printf 'c%.0s' $(seq 1 64))
ours=ghcr.io/i-h-bar/wowbot-ingest@$digest

# A Pod-Security-restricted Job; $2 is the image, $3/$4 extra container/pod YAML.
job() {
    cat <<EOF
apiVersion: batch/v1
kind: Job
metadata:
  name: $1
spec:
  template:
    spec:
      restartPolicy: Never
      automountServiceAccountToken: false
      securityContext:
        runAsNonRoot: true
        runAsUser: 65532
        seccompProfile: {type: RuntimeDefault}
${4:-}
      containers:
        - name: c
          image: $2
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities: {drop: [ALL]}
          resources: {limits: {cpu: 100m, memory: 64Mi}}
${3:-}
EOF
}
apply_job() { job "$@" | deployer apply --server-side -f -; }

echo "the app deploys:"
mkdir "$work/render"
cp -R deploy/base deploy/overlays "$work/render/"
cat >"$work/render/overlays/home/kustomization.yaml" <<EOF
apiVersion: kustomize.config.k8s.io/v1beta1
kind: Kustomization
namespace: wowbot
resources: [../../base]
images:
  - {name: ghcr.io/i-h-bar/wowbot, digest: $digest}
  - {name: ghcr.io/i-h-bar/wowbot-ingest, digest: $digest}
EOF
allowed "applying the overlay" deployer apply --server-side -k "$work/render/overlays/home"
allowed "a job from the ingest CronJob" deployer create job manual-1 --from=cronjob/wowbot-ingest
secret_apply() {
    printf 'apiVersion: v1\nkind: Secret\nmetadata: {name: %s}\ntype: Opaque\ndata: {%s: eA==}\n' "$1" "$2" |
        deployer apply --server-side --field-manager=wowbot-deploy -f -
}
allowed "server-side applying wowbot-discord" secret_apply wowbot-discord DISCORD_TOKEN
allowed "server-side applying wowbot-alerts" secret_apply wowbot-alerts ALERT_WEBHOOK_URL

echo "the database Secrets stay out of reach:"
refused "reading wowbot-db-ingest" forbidden deployer get secret wowbot-db-ingest
refused "creating a Secret" forbidden deployer create secret generic other --from-literal=a=b
refused "deleting wowbot-alerts" forbidden deployer delete secret wowbot-alerts
refused "a job with another image" ValidatingAdmissionPolicy apply_job busybox busybox:1.37
refused "a job with our image by tag" ValidatingAdmissionPolicy apply_job tag ghcr.io/i-h-bar/wowbot-ingest:latest
refused "a job overriding the command" ValidatingAdmissionPolicy apply_job cmd "$ours" '          command: [/bin/sh]'
refused "a job overriding the args" ValidatingAdmissionPolicy apply_job args "$ours" '          args: [--help]'
refused "a job with another ServiceAccount" ValidatingAdmissionPolicy apply_job sa "$ours" '' '      serviceAccountName: deployer'
refused "a job mounting a Secret" ValidatingAdmissionPolicy apply_job vol "$ours" \
    '          volumeMounts: [{name: s, mountPath: /s}]' \
    '      volumes: [{name: s, secret: {secretName: wowbot-db-ingest}}]'
refused "a job with an init container" ValidatingAdmissionPolicy apply_job init "$ours" '' \
    '      initContainers: [{name: i, image: busybox:1.37, securityContext: {allowPrivilegeEscalation: false, capabilities: {drop: [ALL]}}}]'
refused "switching the bot to another image" ValidatingAdmissionPolicy \
    deployer set image deployment/wowbot bot=busybox:1.37

if [ "$failures" -ne 0 ]; then
    echo "test-cluster-policy: $failures failure(s)" >&2
    exit 1
fi
echo "test-cluster-policy: ok"

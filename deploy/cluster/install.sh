#!/usr/bin/env bash
# Bootstraps the wowbot cluster on a fresh Debian 13 VM. Run as root from a
# checkout (or a copy of deploy/). Safe to re-run: every step checks first.
#
#   sudo deploy/cluster/install.sh                         # install / converge
#   sudo deploy/cluster/install.sh runner-kubeconfig PATH [OWNER]
#       # write the deploy runner's namespace-scoped kubeconfig (mode 0600)
#   sudo deploy/cluster/install.sh runner-hook RUNNER_DIR
#       # refuse every runner job except release.yml on main
#
# Installs k3s (no flannel, kube-proxy, traefik or servicelb), Cilium with
# Hubble, CloudNativePG, then the namespace, the runner's RBAC and Postgres.
# Database passwords are generated here once and never printed.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=deploy/cluster/versions.env
. "$here/versions.env"

export KUBECONFIG=/etc/rancher/k3s/k3s.yaml
NS=wowbot

log() { printf '==> %s\n' "$*"; }
die() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

require_root() {
    [ "$(id -u)" -eq 0 ] || die "run as root (sudo $0)"
}

# The IPv4 address the node uses to reach the outside world.
node_ip() {
    ip -4 route get 1.1.1.1 | awk '{for (i = 1; i < NF; i++) if ($i == "src") print $(i + 1)}'
}

install_packages() {
    log "apt packages"
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
        curl ca-certificates unattended-upgrades >/dev/null
    cat >/etc/apt/apt.conf.d/20auto-upgrades <<'EOF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
EOF
}

install_k3s() {
    if command -v k3s >/dev/null && grep -qF "$K3S_VERSION" <<<"$(k3s --version)"; then
        log "k3s $K3S_VERSION already installed"
    else
        log "k3s $K3S_VERSION"
        local script
        script=$(mktemp)
        curl -sfL https://get.k3s.io -o "$script"
        INSTALL_K3S_VERSION="$K3S_VERSION" sh "$script" server \
            --write-kubeconfig-mode 600 \
            --flannel-backend=none \
            --disable-network-policy \
            --disable-kube-proxy \
            --disable=traefik \
            --disable=servicelb
        rm -f "$script"
    fi
    log "waiting for the API server"
    for _ in $(seq 1 60); do
        if kubectl get --raw /readyz >/dev/null 2>&1; then
            return
        fi
        sleep 5
    done
    die "the API server did not become ready"
}

install_helm() {
    if command -v helm >/dev/null && [ "$(helm version --template '{{.Version}}')" = "$HELM_VERSION" ]; then
        log "helm $HELM_VERSION already installed"
        return
    fi
    log "helm $HELM_VERSION"
    local arch tmp tarball
    arch=$(dpkg --print-architecture)
    tmp=$(mktemp -d)
    tarball="helm-$HELM_VERSION-linux-$arch.tar.gz"
    curl -sfL "https://get.helm.sh/$tarball" -o "$tmp/$tarball"
    curl -sfL "https://get.helm.sh/$tarball.sha256sum" -o "$tmp/$tarball.sha256sum"
    (cd "$tmp" && sha256sum --check --quiet "$tarball.sha256sum")
    tar -xzf "$tmp/$tarball" -C "$tmp"
    install -m 0755 "$tmp/linux-$arch/helm" /usr/local/bin/helm
    rm -rf "$tmp"
}

install_cilium() {
    log "cilium $CILIUM_VERSION"
    helm repo add cilium https://helm.cilium.io --force-update >/dev/null
    # Pods use k3s's default cluster CIDR. Hubble's relay lets
    # `hubble observe` inside the agent see the whole node.
    helm upgrade --install cilium cilium/cilium \
        --version "$CILIUM_VERSION" \
        --namespace kube-system \
        --set kubeProxyReplacement=true \
        --set k8sServiceHost="$(node_ip)" \
        --set k8sServicePort=6443 \
        --set ipam.operator.clusterPoolIPv4PodCIDRList=10.42.0.0/16 \
        --set operator.replicas=1 \
        --set hubble.enabled=true \
        --set hubble.relay.enabled=true \
        --wait --timeout 10m >/dev/null
    kubectl -n kube-system rollout status daemonset/cilium --timeout=5m
    kubectl wait node --all --for=condition=Ready --timeout=5m
    kubectl -n kube-system rollout status deployment/coredns --timeout=5m
}

install_cnpg() {
    log "cloudnative-pg $CNPG_VERSION"
    kubectl apply --server-side --force-conflicts -f \
        "https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v$CNPG_VERSION/cnpg-$CNPG_VERSION.yaml" >/dev/null
    kubectl -n cnpg-system rollout status deployment/cnpg-controller-manager --timeout=5m
}

# 32 random alphanumerics: safe inside a postgres:// URL without escaping.
gen_password() {
    local p
    p=$(LC_ALL=C tr -dc 'A-Za-z0-9' < <(head -c 4096 /dev/urandom))
    printf '%s' "${p:0:32}"
}

# Creates a role's password Secret once; an existing one is never replaced.
ensure_role_secret() {
    local name=$1 role=$2
    if kubectl -n "$NS" get secret "$name" >/dev/null 2>&1; then
        log "secret $name exists, keeping it"
        return
    fi
    log "secret $name (generated)"
    gen_password | kubectl -n "$NS" create secret generic "$name" \
        --type=kubernetes.io/basic-auth \
        --from-literal=username="$role" \
        --from-file=password=/dev/stdin >/dev/null
    kubectl -n "$NS" label secret "$name" cnpg.io/reload=true >/dev/null
}

apply_cluster() {
    log "namespace, deployer RBAC and Postgres"
    kubectl apply -f "$here/namespace.yaml" >/dev/null
    ensure_role_secret wowbot-db-ingest wowbot_ingest
    ensure_role_secret wowbot-db-bot wowbot_bot
    # The deploy runner fills these from GitHub but may not create them.
    local s
    for s in wowbot-discord wowbot-alerts; do
        kubectl -n "$NS" get secret "$s" >/dev/null 2>&1 ||
            kubectl -n "$NS" create secret generic "$s" >/dev/null
    done
    kubectl apply -k "$here"
}

# The first ingest grants SELECT to wowbot_bot only if the role exists, so
# wait for the database and both roles before anything else runs.
wait_for_postgres() {
    log "waiting for Postgres"
    kubectl -n "$NS" wait cluster/wowbot-db --for=condition=Ready --timeout=15m >/dev/null
    local primary
    for _ in $(seq 1 60); do
        primary=$(kubectl -n "$NS" get cluster wowbot-db -o jsonpath='{.status.currentPrimary}')
        if [ -n "$primary" ] && [ "$(kubectl -n "$NS" exec "$primary" -c postgres -- \
            psql -tAc "select count(*) from pg_roles where rolname in ('wowbot_ingest', 'wowbot_bot')" 2>/dev/null)" = 2 ]; then
            log "Postgres ready with both roles"
            return
        fi
        sleep 5
    done
    die "Postgres roles wowbot_ingest and wowbot_bot did not appear"
}

# A kubeconfig for ServiceAccount deployer: the runner's only credential.
runner_kubeconfig() {
    local path=${1:?usage: install.sh runner-kubeconfig PATH [OWNER]} owner=${2:-}
    local token ca
    token=$(kubectl -n "$NS" get secret deployer-token -o jsonpath='{.data.token}' | base64 -d)
    ca=$(kubectl -n "$NS" get secret deployer-token -o jsonpath='{.data.ca\.crt}')
    [ -n "$token" ] && [ -n "$ca" ] || die "deployer-token is not populated yet"
    umask 077
    mkdir -p "$(dirname "$path")"
    cat >"$path" <<EOF
apiVersion: v1
kind: Config
clusters:
  - name: wowbot
    cluster:
      server: https://127.0.0.1:6443
      certificate-authority-data: $ca
users:
  - name: deployer
    user:
      token: $token
contexts:
  - name: wowbot
    context:
      cluster: wowbot
      user: deployer
      namespace: $NS
current-context: wowbot
EOF
    if [ -n "$owner" ]; then
        chown "$owner:$owner" "$(dirname "$path")" "$path"
    fi
    log "wrote $path"
}

# Installs the job-started hook root-owned (the runner user cannot change it)
# and points the runner at it. Restart the runner service afterwards.
runner_hook() {
    local dir=${1:?usage: install.sh runner-hook RUNNER_DIR}
    [ -f "$dir/config.sh" ] || die "$dir is not a runner directory"
    install -d -o root -g root -m 0755 /usr/local/lib/wowbot
    install -o root -g root -m 0755 "$here/runner-allow-job.sh" /usr/local/lib/wowbot/runner-allow-job.sh
    touch "$dir/.env"
    sed -i '/^ACTIONS_RUNNER_HOOK_JOB_STARTED=/d' "$dir/.env"
    echo 'ACTIONS_RUNNER_HOOK_JOB_STARTED=/usr/local/lib/wowbot/runner-allow-job.sh' >>"$dir/.env"
    log "runner hook installed; restart the runner service to load it"
}

main() {
    require_root
    case "${1:-install}" in
    install)
        install_packages
        install_k3s
        install_helm
        install_cilium
        install_cnpg
        apply_cluster
        wait_for_postgres
        log "done"
        ;;
    runner-kubeconfig)
        shift
        runner_kubeconfig "$@"
        ;;
    runner-hook)
        shift
        runner_hook "$@"
        ;;
    *) die "unknown command: $1 (expected install, runner-kubeconfig or runner-hook)" ;;
    esac
}

main "$@"

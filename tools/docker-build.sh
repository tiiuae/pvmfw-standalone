#!/usr/bin/env bash
# Usage:
#   tools/docker-build.sh                 # cargo xtask build --release
#   tools/docker-build.sh check-deps
#   tools/docker-build.sh build           # debug
#   tools/docker-build.sh shell
#   tools/docker-build.sh <args...>       # passthrough
#
# Env: IMAGE, CARGO_CACHE_DIR
set -euo pipefail

IMAGE="${IMAGE:-pvmfw-builder}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CARGO_CACHE_DIR="${CARGO_CACHE_DIR:-$REPO_ROOT/.cargo-cache}"

if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
    echo "[docker-build] building $IMAGE"
    docker build \
        --build-arg USER_UID="$(id -u)" \
        --build-arg USER_GID="$(id -g)" \
        -t "$IMAGE" \
        "$REPO_ROOT"
fi

mkdir -p "$CARGO_CACHE_DIR"

case "${1:-build-release}" in
    build-release) CMD=(cargo xtask build --release) ;;
    build)         CMD=(cargo xtask build) ;;
    check-deps)    CMD=(cargo xtask check-deps) ;;
    shell)         CMD=(bash) ;;
    *)             CMD=("$@") ;;
esac

exec docker run --rm -it \
    --user "$(id -u):$(id -g)" \
    -v "$REPO_ROOT":/work \
    -v "$CARGO_CACHE_DIR":/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/work/target-docker \
    -w /work \
    "$IMAGE" \
    "${CMD[@]}"

#!/usr/bin/env bash
# Copy Rust crate sources from a local AOSP checkout into crates/<name>/.
# Records the AOSP SHA at the time of sync into <crate>/SNAPSHOT.md.
#
# Usage:
#   AOSP_ROOT=~/aosp ./tools/sync-from-aosp.sh                # sync all
#   AOSP_ROOT=~/aosp ./tools/sync-from-aosp.sh pvmfw vmbase   # subset
#
# Each entry below maps  <crate-name>  ->  <relative path under AOSP_ROOT>.
# Add new entries as crates are wired up. Source paths come from the libpvmfw
# ninja rule at out/soong/build.aosp_arm64.7.ninja:1170303 and from each
# module's Android.bp.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
AOSP_ROOT="${AOSP_ROOT:-$HOME/aosp}"

if [[ ! -d "$AOSP_ROOT" ]]; then
    echo "error: AOSP_ROOT=$AOSP_ROOT is not a directory" >&2
    exit 1
fi

# crate-name : aosp-relative source dir
declare -A CRATE_PATHS=(
    [pvmfw]="packages/modules/Virtualization/guest/pvmfw"
    [vmbase]="packages/modules/Virtualization/libs/libvmbase"
    [pvmfw_avb]="packages/modules/Virtualization/guest/pvmfw/avb"
    [cbor_util]="packages/modules/Virtualization/libs/cborutil"
    [diced_open_dice]="packages/modules/Virtualization/libs/dice/open_dice"
    [hypervisor_backends]="packages/modules/Virtualization/libs/libhypervisor_backends"
    [libfdt]="packages/modules/Virtualization/libs/libfdt"
    [bssl_avf]="packages/modules/Virtualization/libs/bssl"
    [bssl_avf_error]="packages/modules/Virtualization/libs/bssl/error"
    [avb_rs]="external/avb/rust"
    [bssl_sys]="external/boringssl/src/rust/bssl-sys"
    # service_vm_version is generated (a single `pub const VERSION: u64 = 2`).
    # We write it directly in crates/service_vm_version/ instead of syncing.
)

# Files we copy from each source dir. We deliberately exclude Android.bp,
# TEST_MAPPING, OWNERS, fuzz/, tests/, rules.mk, and other AOSP-specific
# build glue.
sync_crate() {
    local name="$1"
    local rel="${CRATE_PATHS[$name]:-}"
    if [[ -z "$rel" ]]; then
        echo "error: unknown crate '$name' (add to CRATE_PATHS in $0)" >&2
        return 1
    fi
    local src="$AOSP_ROOT/$rel"
    local dst="$ROOT/crates/$name"
    if [[ ! -d "$src" ]]; then
        echo "error: source dir does not exist: $src" >&2
        return 1
    fi

    echo "[sync] $name  <-  $rel"
    mkdir -p "$dst"

    # Copy src/ verbatim. Most crates have a top-level src/.
    if [[ -d "$src/src" ]]; then
        rm -rf "$dst/src"
        cp -a "$src/src" "$dst/src"
    fi

    # Crate-specific extras.
    case "$name" in
        pvmfw)
            rm -rf "$dst/asm"
            cp -a "$src/asm" "$dst/asm"
            cp "$src/platform.dts" "$dst/platform.dts"
            ;;
        vmbase)
            rm -rf "$dst/asm"
            cp -a "$src/asm" "$dst/asm"
            cp "$src/sections.ld" "$dst/sections.ld"
            ;;
        diced_open_dice)
            # Bindgen wrappers (open_dice_cbor_bindgen + open_dice_android_bindgen)
            # live in <src>/bindgen/{dice,android}/.
            rm -rf "$dst/bindgen"
            cp -a "$src/bindgen" "$dst/bindgen"
            ;;
        libfdt)
            rm -rf "$dst/bindgen"
            cp -a "$src/bindgen" "$dst/bindgen"
            ;;
        avb_rs)
            rm -rf "$dst/bindgen"
            cp -a "$src/bindgen" "$dst/bindgen"
            ;;
        bssl_sys)
            # bssl-sys lives in external/boringssl/src/rust/bssl-sys/. We
            # only copy the wrapper headers/source. build.rs and Cargo.toml
            # are maintained by hand here because the upstream build.rs
            # expects a CMake build environment, not our standalone setup.
            for f in wrapper.h rust_wrapper.c rust_wrapper.h; do
                [[ -f "$src/$f" ]] && cp "$src/$f" "$dst/$f"
            done
            ;;
    esac

    # Provenance: record the upstream SHA.
    local sha=""
    if (cd "$src" && git rev-parse HEAD >/dev/null 2>&1); then
        sha=$(cd "$src" && git rev-parse HEAD)
    fi
    cat >"$dst/SNAPSHOT.md" <<EOF
# $name

Snapshotted from AOSP.

| Field        | Value |
|--------------|-------|
| Source path  | \`$rel\` |
| AOSP SHA     | \`$sha\` |
| Sync date    | $(date -u '+%Y-%m-%dT%H:%M:%SZ') |
| Synced by    | \`tools/sync-from-aosp.sh\` |

To refresh: \`AOSP_ROOT=~/aosp ./tools/sync-from-aosp.sh $name\`
EOF
}

if [[ $# -eq 0 ]]; then
    targets=("${!CRATE_PATHS[@]}")
else
    targets=("$@")
fi

for t in "${targets[@]}"; do
    sync_crate "$t"
done

echo "done."

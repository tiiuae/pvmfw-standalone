#!/usr/bin/env bash
# Boot a crosvm guest with either the AOSP or the standalone pvmfw build.
#
# Run on the arm64 host (pKVM-capable). Defaults to the layout on arm64-dev:
#   ~/crosvm.bin
#   ~/pvmfw/pvmfw-{aosp,standalone}.bin
#   ~/crosvm-guest/{Image,ubuntu-arm64.raw}
#
# Override any of those with the env vars at the top.
set -euo pipefail

CROSVM="${CROSVM:-$HOME/crosvm.bin}"
PVMFW_DIR="${PVMFW_DIR:-$HOME/pvmfw}"
KERNEL="${KERNEL:-$HOME/crosvm-guest/Image}"
ROOTFS="${ROOTFS:-$HOME/crosvm-guest/ubuntu-arm64.raw}"
MEM="${MEM:-2048}"
CPUS="${CPUS:-2}"

WHICH=""
MODE="unprotected"   # unprotected | protected | none

usage() {
    cat <<EOF
Usage: $0 [--aosp|--standalone] [--unprotected|--protected|--none]

Firmware selection (required):
  --aosp          use \$PVMFW_DIR/pvmfw-aosp.bin
  --standalone    use \$PVMFW_DIR/pvmfw-standalone.bin

Mode (default: --unprotected):
  --unprotected   --unprotected-vm-with-firmware  (firmware runs, host can read guest mem; for debug)
  --protected     --protected-vm-with-firmware    (full pKVM; needs the arm64 + pKVM host)
  --none          --protected-vm-without-firmware (skip pvmfw entirely; sanity baseline)

Env overrides: CROSVM, PVMFW_DIR, KERNEL, ROOTFS, MEM, CPUS

Examples:
  sudo $0 --aosp                       # AOSP pvmfw, unprotected
  sudo $0 --standalone --protected     # standalone pvmfw, full pKVM
  sudo $0 --none                       # baseline, no firmware
EOF
}

for arg in "$@"; do
    case "$arg" in
        --aosp)         WHICH="aosp" ;;
        --standalone)   WHICH="standalone" ;;
        --unprotected)  MODE="unprotected" ;;
        --protected)    MODE="protected" ;;
        --none)         MODE="none" ;;
        -h|--help)      usage; exit 0 ;;
        *)              echo "unknown arg: $arg" >&2; usage; exit 1 ;;
    esac
done

if [[ "$MODE" != "none" && -z "$WHICH" ]]; then
    echo "error: pick a firmware: --aosp or --standalone (or use --none to skip)" >&2
    usage; exit 1
fi

FW_PATH=""
FW_FLAG=()
case "$MODE" in
    unprotected) FW_PATH="$PVMFW_DIR/pvmfw-$WHICH.bin"; FW_FLAG=(--unprotected-vm-with-firmware "$FW_PATH") ;;
    protected)   FW_PATH="$PVMFW_DIR/pvmfw-$WHICH.bin"; FW_FLAG=(--protected-vm-with-firmware   "$FW_PATH") ;;
    none)        FW_FLAG=(--protected-vm-without-firmware) ;;
esac

for f in "$CROSVM" "$KERNEL" "$ROOTFS" ${FW_PATH:+"$FW_PATH"}; do
    if [[ ! -e "$f" ]]; then
        echo "error: missing file: $f" >&2
        exit 1
    fi
done

echo "=== crosvm pvmfw test ==="
echo "  crosvm:    $CROSVM"
echo "  kernel:    $KERNEL"
echo "  rootfs:    $ROOTFS"
echo "  mode:      $MODE"
[[ -n "$FW_PATH" ]] && echo "  firmware:  $FW_PATH ($(stat -c%s "$FW_PATH") bytes)"
echo "  mem/cpus:  ${MEM} MiB / ${CPUS} cores"
echo

exec "$CROSVM" run \
    --block "path=$ROOTFS" \
    "${FW_FLAG[@]}" \
    --serial type=stdout,console=true,earlycon=true,stdin=true \
    --mem "size=$MEM" --cpus "num-cores=$CPUS" --disable-sandbox \
    -p "root=/dev/vda1 rootwait console=ttyAMA0" \
    "$KERNEL"

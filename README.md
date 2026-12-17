# pvmfw-standalone

Standalone Cargo build of [pvmfw][pvmfw], the protected-VM firmware from the
Android Virtualization Framework. Lifts pvmfw out of AOSP/Soong so it can be
built with a stock `rustc` + `clang` toolchain.

[pvmfw]: https://android.googlesource.com/platform/packages/modules/Virtualization/+/refs/heads/main/guest/pvmfw/

## Status

Builds a bootable `pvmfw.bin`. The firmware crates (pvmfw, vmbase, and ~15
supporting libs) and the C-deps snapshots are imported from AOSP; local
changes on top of the snapshot are described in the commit history.

## Requirements

- `rustup` (picks up the pinned nightly from `rust-toolchain.toml`)
- `clang` 20+ — see toolchain note below
- `lld` (`apt install lld`)
- `dtc` (`apt install device-tree-compiler`)
- `python3` — used to run `third_party/avb/avbtool.py`
- `llvm-ar` or system `ar` — for building C static libs
- `llvm-objcopy` — for stripping the final ELF to a raw binary

Verify with:

```sh
cargo xtask check-deps
```

### Toolchain note (clang 20+ requirement)

The C/C++ static libs (`libcrypto_baremetal`, `libavb_baremetal`, etc.) are
built against the AOSP-vendored bionic + libc++ headers in
`third_party/aosp-headers/`. Those headers ship with AOSP's clang prebuilt
(LLVM 20 at the time of writing) and do not compile cleanly with older
clang releases.

If the system `clang` is older than 20, point `xtask` at the AOSP clang
prebuilt:

```sh
export PVMFW_CLANG=<AOSP>/prebuilts/clang/host/linux-x86/clang-r547379/bin/clang
cargo xtask build-c all
```

(The prebuilt can be fetched without a full AOSP checkout via
`repo init -u .../platform/manifest -m default.xml -g clang_r547379`,
or copied from an existing AOSP checkout.)

## Submodule init

```sh
git submodule update --init --recursive
```

This clones boringssl, open-dice, avb, and dtc.

## Build

```sh
cargo xtask build --release
```

Final artifact: `target/pvmfw.bin`.

### Build via Nix

```sh
nix build .#pvmfw
nix build '.#pvmfw^*'
nix develop
```

The first writes `result/pvmfw.bin`. The second also writes
`result-elf/pvmfw.elf`, which carries debug info. `nix develop` opens a shell
with the pinned toolchain for `cargo xtask build --release`.

The Nix build does not use the git submodules. `package.nix` fetches the same
four revisions with `fetchgit`, so a submodule bump needs the matching `rev` and
`hash` updated there.

Without `avbPublicKey` the firmware embeds AOSP's public `testkey_rsa4096`, so
it accepts any guest signed with that well-known key. Development only.

The package takes two overridable arguments:

```nix
pvmfw.override {
  avbPublicKey = ./guest_avb.pub.pem;
  features = [ "host_entropy" ];
}
```

`avbPublicKey` must be the public half. The Nix store is world-readable, and a
private key is rejected.

Other flakes consume it with `inputs.pvmfw.lib.mkPackage { inherit pkgs; }` or
`inputs.pvmfw.overlays.default`.

### Build via Docker (no toolchain on host)

If clang 20+ is not available on the host, use the bundled image:

```sh
tools/docker-build.sh                # builds image once, then pvmfw.bin
tools/docker-build.sh check-deps     # verify toolchain inside image
tools/docker-build.sh shell          # interactive shell
```

The image is Ubuntu 24.04 + clang-20 (apt.llvm.org) + rustup nightly +
`aarch64-unknown-none-softfloat`. The source tree is bind-mounted into
the container; `target/pvmfw.bin` is written to the host's `target/`
directory.

If the apt.llvm.org clang-20 package becomes incompatible with the
vendored AOSP headers, bind-mount the AOSP prebuilt and set
`$PVMFW_CLANG`:

```sh
docker run --rm -it --user $(id -u):$(id -g) \
    -v $PWD:/work \
    -v $HOME/aosp/prebuilts/clang/host/linux-x86/clang-r547379:/opt/aosp-clang:ro \
    -e PVMFW_CLANG=/opt/aosp-clang/bin/clang \
    -w /work pvmfw-builder cargo xtask build --release
```

## Layout

```
crates/        # Rust crates (snapshotted from AOSP)
third_party/   # C dependency snapshots: boringssl, open-dice, avb, libfdt,
               # bionic's librust_baremetal shim
xtask/         # build orchestrator (host-side)
```

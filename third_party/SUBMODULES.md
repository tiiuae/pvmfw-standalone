# Third-party C dependencies

Four upstream sources are pulled in as git submodules. Initialize after
clone with:

```sh
git submodule update --init --recursive
```

| Path                                   | Upstream                                              | Pin                       | Why pvmfw needs it |
|----------------------------------------|-------------------------------------------------------|---------------------------|--------------------|
| `third_party/boringssl`                | https://boringssl.googlesource.com/boringssl          | `d589045a` (HEAD on add)  | `libcrypto_baremetal`, `bssl_sys` bindings |
| `third_party/open-dice`                | https://pigweed.googlesource.com/open-dice            | `d1346f62` (main HEAD)    | `libopen_dice_cbor_baremetal_multialg`, `libopen_dice_android_baremetal_multialg`, plus headers for the `open_dice_*_bindgen` crates |
| `third_party/avb`                      | https://android.googlesource.com/platform/external/avb | `a0697168` (security branch tip on add) | `libavb_baremetal`, `libavb_cert_baremetal`, headers for `avb_bindgen`, plus `avbtool.py` and the test key for `pvmfw_embedded_key` |
| `third_party/dtc`                      | https://git.kernel.org/pub/scm/utils/dtc/dtc.git      | `v1.7.0` (matches AOSP `external/dtc/METADATA`) | `libfdt_baremetal`, headers for `libfdt_bindgen` |

## Snapshot directories (NOT submodules)

| Path                                   | Source path                                        | Notes |
|----------------------------------------|----------------------------------------------------|-------|
| `third_party/arm-dt-bindings/`         | `external/arm-trusted-firmware/include/dt-bindings/` | Two header files (`arm-gic.h`, `irq.h`) needed by `crates/pvmfw/platform.dts`. Copying is simpler than submoduling all of arm-trusted-firmware. |
| `third_party/librust_baremetal/`       | `bionic/libc/{bionic,arch-arm64,async_safe,platform}/...` | A 6-file C/C++ shim that vmbase + pvmfw link against. Copied; refresh by re-running the snippets in the SNAPSHOT.md inside the directory. |

## Refreshing

To bump a submodule to the current upstream:

```sh
cd third_party/<name> && git fetch && git checkout <new-sha>
cd ../.. && git add third_party/<name> && git commit -m "Bump <name> to <sha>"
```

For the snapshot directories, see the per-directory `SNAPSHOT.md`.

# aosp-headers

Bionic libc + LLVM libc++ headers needed by the C/C++ static libs that pvmfw
links against. Reproduces the header environment AOSP itself uses for
`libcrypto_baremetal`, `libavb_baremetal`, etc.

We tried a musl + upstream libc++ combo first; it broke on integration
mismatches (`<__assertion_handler>` etc.) between libc++ and a non-Android
libc. Vendoring the actual headers AOSP uses sidesteps that.

| Subdir                  | Source                                                                                | Size  |
|-------------------------|---------------------------------------------------------------------------------------|-------|
| `bionic-libc-include/`  | `bionic/libc/include/`                                                                | 1.6 MB |
| `bionic-libc-kernel/`   | `bionic/libc/kernel/`                                                                 | 6.7 MB |
| `libcxx-v1/`            | `prebuilts/clang/host/linux-x86/clang-r547379/include/c++/v1/`                        | 9.6 MB |
| `android_libc++/`       | `prebuilts/clang/host/linux-x86/clang-r547379/android_libc++/platform/aarch64/include/c++/v1/` (just `__config_site`) | 8 KB |

| Field        | Value |
|--------------|-------|
| AOSP bionic SHA | `731631f300090436d7f5df80d50b6275c8c60a93` |
| Clang prebuilt  | `clang-r547379` |
| Sync date    | 2026-05-08 |

To refresh: re-copy these four directories from a fresh AOSP checkout.

## Include order

When invoking clang for one of the AOSP-derived C/C++ libs:

```
-isystem third_party/aosp-headers/android_libc++       # __config_site override
-isystem third_party/aosp-headers/libcxx-v1            # libc++ headers
-isystem third_party/aosp-headers/bionic-libc-include  # libc declarations
-isystem third_party/aosp-headers/bionic-libc-kernel/uapi
-isystem third_party/aosp-headers/bionic-libc-kernel/uapi/asm-arm64
-isystem third_party/aosp-headers/bionic-libc-kernel/android/uapi
```

The `__config_site` override has to come BEFORE `libcxx-v1` because
`__config` does `#include <__config_site>` and we want the platform-specific
one (which sets `_LIBCPP_HAS_NO_THREADS` etc. for Android).

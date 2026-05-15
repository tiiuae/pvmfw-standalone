# librust_baremetal

Minimal C/C++ shim that pvmfw links against to satisfy a few stdlib-adjacent
symbols (`__memcpy_chk`, FORTIFY runtime checks, `strtol`). Defined in AOSP
as a `cc_library_static` named `librust_baremetal`
(`bionic/libc/Android.bp:2094`).

| Field        | Value |
|--------------|-------|
| Source       | `bionic/libc/` (AOSP) |
| AOSP SHA     | `731631f300090436d7f5df80d50b6275c8c60a93` |
| Sync date    | 2026-05-08 |

## Files

| Path                                              | Purpose                                  |
|---------------------------------------------------|------------------------------------------|
| `bionic/fortify.cpp`                              | FORTIFY_SOURCE runtime checks            |
| `bionic/strtol.cpp`                               | `strtol` family                          |
| `arch-arm64/string/__memcpy_chk.S`                | `__memcpy_chk` aarch64 implementation    |
| `async_safe/include/async_safe/{log,CHECK}.h`     | `async_safe_fatal*` declarations         |
| `platform/bionic/*.h`                             | Shared bionic platform headers           |

## Unresolved symbols expected from final link

`librust_baremetal` deliberately leaves these unresolved; vmbase provides them:

- `__errno`
- `abort`
- `async_safe_fatal_va_list`

To refresh: re-copy the same files from a fresh AOSP checkout.

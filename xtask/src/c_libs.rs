//! C static-lib builds. Each function emits a single `.a` into `target/csys/`
//! using the standalone toolchain (system `clang` + `llvm-ar`), with musl
//! headers (vendored at `third_party/musl/`) standing in for libc.
//!
//! We do NOT depend on the `cc` crate here because cc-rs runs from a build.rs
//! context and assumes the cargo target triple. Our C libs are firmware-side
//! only, regardless of where xtask is running.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// Path to clang. Defaults to `clang` on $PATH; override with $PVMFW_CLANG.
/// When using vendored AOSP libc++ headers (which require LLVM 20+), point
/// this at e.g. `<AOSP>/prebuilts/clang/host/linux-x86/clang-r547379/bin/clang`.
fn clang_path() -> OsString {
    env::var_os("PVMFW_CLANG").unwrap_or_else(|| "clang".into())
}

pub struct CBuild {
    pub workspace: PathBuf,
    pub out_dir: PathBuf,
}

impl CBuild {
    pub fn new(workspace: PathBuf) -> Result<Self> {
        let out_dir = workspace.join("target/csys");
        fs::create_dir_all(&out_dir).context("mkdir target/csys")?;
        Ok(Self { workspace, out_dir })
    }

    /// Common base cflags: mirrors what AOSP applies to e.g.
    /// `libcrypto_baremetal_android_arm64_armv8-a_static`. The target triple
    /// includes API level 10000 ("future"), which the bionic headers
    /// feature-test to expose all symbols.
    fn base_cflags(&self) -> Vec<OsString> {
        let hdr = self.workspace.join("third_party/aosp-headers");
        let mut v: Vec<OsString> = vec![
            "--target=aarch64-linux-android10000".into(),
            "-march=armv8-a".into(),
            "-fPIC".into(),
            "-fvisibility=hidden".into(),
            "-fno-stack-protector".into(),
            "-fno-builtin".into(),
            "-ffunction-sections".into(),
            "-fdata-sections".into(),
            "-O2".into(),
            "-g".into(),
            "-Wall".into(),
            "-Wno-unused-parameter".into(),
            "-Wno-error".into(),
            "-D__LIBC_API__=10000".into(),
            "-D__LIBM_API__=10000".into(),
            "-D__LIBDL_API__=10000".into(),
            // Don't pick up the host's headers.
            "-nostdlibinc".into(),
        ];
        // libc++: -I (not -isystem) - diagnostics on. android_libc++ first
        // (it carries the per-arch __config_site override), then libcxx-v1.
        for p in [hdr.join("android_libc++"), hdr.join("libcxx-v1")] {
            v.push("-I".into());
            v.push(p.into_os_string());
        }
        // bionic libc + kernel headers: -isystem - diagnostics off.
        for p in [
            hdr.join("bionic-libc-include"),
            hdr.join("bionic-libc-kernel/uapi/asm-arm64"),
            hdr.join("bionic-libc-kernel/uapi"),
            hdr.join("bionic-libc-kernel/android/uapi"),
        ] {
            v.push("-isystem".into());
            v.push(p.into_os_string());
        }
        v
    }

    /// Compile a list of .c/.cpp/.S sources into a single .a archive.
    pub fn build_lib(
        &self,
        name: &str,
        srcs: &[PathBuf],
        extra_cflags: &[&str],
        extra_includes: &[PathBuf],
    ) -> Result<PathBuf> {
        let obj_dir = self.out_dir.join("obj").join(name);
        fs::create_dir_all(&obj_dir)?;

        let mut objs = Vec::with_capacity(srcs.len());
        let clang = clang_path();
        for src in srcs {
            let mut cmd = Command::new(&clang);
            cmd.args(self.base_cflags());
            for inc in extra_includes {
                cmd.arg("-isystem").arg(inc);
            }
            for f in extra_cflags {
                cmd.arg(f);
            }
            // C++ vs C vs asm dispatch. Match AOSP's libcrypto_baremetal flags:
            // `-std=c++17 -fno-rtti` (no -fno-exceptions). For .S sources,
            // bionic's `<android/api-level.h>` (transitively included via
            // `<features.h>` from `bionic_asm.h`) guards C-only declarations
            // behind `#ifndef __ASSEMBLY__` - without that, the C function
            // attributes leak through and clang's asm-cpp lexer chokes on
            // them ("unexpected token in argument list").
            let lower = src.to_string_lossy().to_lowercase();
            if lower.ends_with(".cpp") || lower.ends_with(".cc") {
                cmd.arg("-std=c++17").arg("-fno-rtti");
            } else if lower.ends_with(".s") {
                cmd.arg("-D__ASSEMBLY__");
            }
            let stem = src.file_stem().unwrap().to_string_lossy().into_owned();
            // Suffix object names with a hash of the path so that two source
            // files in different dirs with the same stem don't collide.
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(src, &mut hasher);
            let h = std::hash::Hasher::finish(&hasher);
            let obj = obj_dir.join(format!("{stem}-{h:016x}.o"));

            if !needs_rebuild(&obj, &[src.as_path()])? {
                objs.push(obj);
                continue;
            }
            cmd.arg("-c").arg(src).arg("-o").arg(&obj);
            let status = cmd.status().with_context(|| format!("clang spawn for {src:?}"))?;
            if !status.success() {
                bail!("clang failed on {}", src.display());
            }
            objs.push(obj);
        }

        let archive = self.out_dir.join(format!("lib{name}.a"));
        let obj_refs: Vec<&Path> = objs.iter().map(|p| p.as_path()).collect();
        if !needs_rebuild(&archive, &obj_refs)? {
            return Ok(archive);
        }
        let _ = fs::remove_file(&archive);
        // Prefer llvm-ar (target-agnostic, ships with clang); fall back to
        // system ar. Both produce a valid System V archive.
        let archiver = if which::which("llvm-ar").is_ok() { "llvm-ar" } else { "ar" };
        let status = Command::new(archiver)
            .arg("rcs")
            .arg(&archive)
            .args(&objs)
            .status()
            .with_context(|| format!("{archiver} spawn"))?;
        if !status.success() {
            bail!("{archiver} failed for {name}");
        }
        Ok(archive)
    }
}

/// True if `out` is missing or older than any of `deps`.
fn needs_rebuild(out: &Path, deps: &[&Path]) -> Result<bool> {
    let out_mtime = match fs::metadata(out) {
        Ok(m) => m.modified().context("out mtime")?,
        Err(_) => return Ok(true),
    };
    for d in deps {
        let dm = fs::metadata(d).with_context(|| format!("stat {d:?}"))?.modified()?;
        if dm > out_mtime {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Glob convenience: collect every file in `dir` whose name matches one of
/// `extensions` (case-insensitive).
pub fn collect(dir: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>> {
    let mut v = Vec::new();
    for ent in fs::read_dir(dir).with_context(|| format!("read_dir {dir:?}"))? {
        let p = ent?.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            v.push(p);
        }
    }
    v.sort();
    Ok(v)
}

// --- per-library specs ---------------------------------------------------

pub fn build_librust_baremetal(b: &CBuild) -> Result<PathBuf> {
    let root = b.workspace.join("third_party/librust_baremetal");
    let hdr = b.workspace.join("third_party/aosp-headers");
    let srcs = vec![
        root.join("bionic/fortify.cpp"),
        root.join("bionic/strtol.cpp"),
        root.join("arch-arm64/string/__memcpy_chk.S"),
    ];
    let includes = vec![
        root.join("async_safe/include"),
        root.join("platform"),
        // fortify.cpp does `#include "private/bionic_fortify.h"`. The dir
        // bionic-extra/ contains a `private/` subtree, so adding the parent
        // resolves the include literal.
        hdr.join("bionic-extra"),
        // bionic_fortify.h pulls in <android/log.h> via async_safe/log.h.
        hdr.join("liblog-include"),
        hdr.join("bionic-syspropertyinclude"),
    ];
    b.build_lib("rust_baremetal", &srcs, &[], &includes)
}

/// arm-optimized-routines string ops (aarch64 hand-asm). Mirrors AOSP's
/// `libarm-optimized-routines-mem` - the upstream symbols are namespaced
/// `__memchr_aarch64` etc.; we re-define them to the standard libc names via
/// `-D__memchr_aarch64=memchr ...` at assemble time.
const AOR_SOURCES: &[&str] = &[
    "memchr.S", "memcmp.S", "memcpy.S", "memrchr.S", "memset.S",
    "strchr.S", "strchrnul.S", "strcmp.S", "strlen.S", "strncmp.S",
    "strnlen.S", "strrchr.S",
];
const AOR_RENAMES: &[&str] = &[
    "-D__memchr_aarch64=memchr",
    "-D__memcmp_aarch64=memcmp",
    "-D__memcpy_aarch64=memcpy",
    "-D__memmove_aarch64=memmove",
    "-D__memrchr_aarch64=memrchr",
    "-D__memset_aarch64=memset",
    "-D__strchr_aarch64=strchr",
    "-D__strchrnul_aarch64=strchrnul",
    "-D__strcmp_aarch64=strcmp",
    "-D__strlen_aarch64=strlen",
    "-D__strncmp_aarch64=strncmp",
    "-D__strnlen_aarch64=strnlen",
    "-D__strrchr_aarch64=strrchr",
];

pub fn build_libarm_optimized_routines_mem(b: &CBuild) -> Result<PathBuf> {
    let root = b.workspace.join("third_party/arm-optimized-routines/string/aarch64");
    let srcs: Vec<PathBuf> = AOR_SOURCES.iter().map(|s| root.join(s)).collect();
    b.build_lib("arm_optimized_routines_mem", &srcs, AOR_RENAMES, &[])
}

/// llvm-libc subset that bionic pulls in for arm64. The arm64 variant of
/// AOSP's `llvmlibc` excludes everything that arm-optimized-routines provides;
/// the residue is bsearch + strlcat + strlcpy.
pub fn build_libllvm_libc_subset(b: &CBuild) -> Result<PathBuf> {
    let root = b.workspace.join("third_party/llvm-libc-src");
    let srcs = vec![
        root.join("src/stdlib/bsearch.cpp"),
        root.join("src/string/strlcat.cpp"),
        root.join("src/string/strlcpy.cpp"),
    ];
    let includes = vec![root.clone()];
    b.build_lib(
        "llvm_libc_subset",
        &srcs,
        &[
            "-DLIBC_NAMESPACE=llvmlibc",
            "-DLIBC_COPT_PUBLIC_PACKAGING",
            "-DLLVM_LIBC_FUNCTION_ATTR=__attribute__((visibility(\"default\")))",
        ],
        &includes,
    )
}

pub fn build_libfdt_baremetal(b: &CBuild) -> Result<PathBuf> {
    let dir = b.workspace.join("third_party/dtc/libfdt");
    let srcs = collect(&dir, &["c"])?;
    let includes = vec![dir.clone()];
    b.build_lib("fdt_baremetal", &srcs, &[], &includes)
}

// libavb_baremetal: avb_sources (16) + avb_sysdeps_posix.c + avb_crypto_ops_impl_boringssl (2)
// = 19 .c files. See external/avb/Android.bp `avb_sources`,
// `libavb_baremetal_defaults`, `avb_crypto_ops_impl_boringssl`.
const AVB_SOURCES: &[&str] = &[
    "libavb/avb_chain_partition_descriptor.c",
    "libavb/avb_cmdline.c",
    "libavb/avb_crc32.c",
    "libavb/avb_crypto.c",
    "libavb/avb_descriptor.c",
    "libavb/avb_footer.c",
    "libavb/avb_hash_descriptor.c",
    "libavb/avb_hashtree_descriptor.c",
    "libavb/avb_kernel_cmdline_descriptor.c",
    "libavb/avb_mldsa.c",
    "libavb/avb_property_descriptor.c",
    "libavb/avb_rsa.c",
    "libavb/avb_slot_verify.c",
    "libavb/avb_util.c",
    "libavb/avb_vbmeta_image.c",
    "libavb/avb_version.c",
    "libavb/avb_sysdeps_posix.c",
    "libavb/boringssl/mldsa.c",
    "libavb/boringssl/sha.c",
];

fn build_libavb_baremetal_inner(
    b: &CBuild,
    name: &str,
    extra_srcs: &[&str],
) -> Result<PathBuf> {
    let avb = b.workspace.join("third_party/avb");
    let bssl_inc = b.workspace.join("third_party/boringssl/include");
    let mut srcs: Vec<PathBuf> = AVB_SOURCES.iter().map(|s| avb.join(s)).collect();
    for s in extra_srcs {
        srcs.push(avb.join(s));
    }
    let includes = vec![avb.clone(), avb.join("libavb/boringssl"), bssl_inc];
    b.build_lib(
        name,
        &srcs,
        &["-UAVB_ENABLE_DEBUG", "-DAVB_COMPILATION", "-Wno-error"],
        &includes,
    )
}

pub fn build_libavb_baremetal(b: &CBuild) -> Result<PathBuf> {
    build_libavb_baremetal_inner(b, "avb_baremetal", &[])
}

pub fn build_libavb_cert_baremetal(b: &CBuild) -> Result<PathBuf> {
    build_libavb_baremetal_inner(b, "avb_cert_baremetal", &["libavb_cert/avb_cert_validate.c"])
}

// open-dice cbor_baremetal_multialg sources (from external/open-dice/Android.bp):
//   libopen_dice_common_srcs:        dice.c, utils.c (clear_memory.c is excluded
//                                    via exclude_srcs in the baremetal variant)
//   libopen_dice_cbor_common_srcs:   boringssl_hash_kdf_ops.c, cbor_cert_op.c,
//                                    cbor_writer.c
//   libopen_dice_cbor_multialg_srcs: boringssl_ecdsa_utils.c,
//                                    boringssl_multialg_ops.c
const DICE_CBOR_SOURCES: &[&str] = &[
    "src/dice.c",
    "src/utils.c",
    "src/boringssl_hash_kdf_ops.c",
    "src/cbor_cert_op.c",
    "src/cbor_writer.c",
    "src/boringssl_ecdsa_utils.c",
    "src/boringssl_multialg_ops.c",
    // multialg_ops.c always references Mldsa65/87 in switch cases; AOSP gets
    // away with `allow_undefined_symbols: true` and resolves at final link,
    // but our `--gc-sections` link is strict, so include the impl directly.
    "src/boringssl_mldsa_utils.c",
];

// libopen_dice_android_srcs:
const DICE_ANDROID_SOURCES: &[&str] = &[
    "src/cbor_reader.c",
    "src/android.c",
];

fn build_open_dice_inner(b: &CBuild, name: &str, srcs_rel: &[&str]) -> Result<PathBuf> {
    let dice = b.workspace.join("third_party/open-dice");
    let bssl_inc = b.workspace.join("third_party/boringssl/include");
    let srcs: Vec<PathBuf> = srcs_rel.iter().map(|s| dice.join(s)).collect();
    // Mirror libopen_dice_boringssl_multialg_headers + libopen_dice_headers
    // export_include_dirs from external/open-dice/Android.bp.
    let includes = vec![
        dice.join("include/dice/config/boringssl_multialg"),
        dice.join("include/dice/config/android"),
        dice.join("include"),
        bssl_inc,
    ];
    b.build_lib(name, &srcs, &["-Wno-error"], &includes)
}

pub fn build_libopen_dice_cbor(b: &CBuild) -> Result<PathBuf> {
    build_open_dice_inner(b, "open_dice_cbor_baremetal_multialg", DICE_CBOR_SOURCES)
}

pub fn build_libopen_dice_android(b: &CBuild) -> Result<PathBuf> {
    build_open_dice_inner(b, "open_dice_android_baremetal_multialg", DICE_ANDROID_SOURCES)
}

// boringssl libcrypto. Source list comes from gen/sources.bzl in the
// vendored boringssl tree. We pull aarch64-linux asm + all of bcm + crypto
// .cc sources. boringssl is now C++; we pull libc++ headers (template-only,
// no runtime) from the llvm-project submodule.
pub fn build_libcrypto_baremetal(b: &CBuild) -> Result<PathBuf> {
    let bssl = b.workspace.join("third_party/boringssl");
    let bzl = fs::read_to_string(bssl.join("gen/sources.bzl"))
        .context("read gen/sources.bzl")?;
    let extract = |name: &str| -> Vec<String> {
        regex_lite_extract(&bzl, name).into_iter().filter(|s| !s.is_empty()).collect()
    };
    let mut rel: Vec<String> = Vec::new();
    rel.extend(extract("bcm_sources"));
    rel.extend(extract("crypto_sources"));
    for asm in extract("bcm_sources_asm").into_iter().chain(extract("crypto_sources_asm")) {
        // Pick all aarch64 / armv8 Linux variants (e.g. armv8-mont-linux.S,
        // p256-armv8-asm-linux.S). My earlier filter `armv8-linux.S` missed
        // these because they have prefixes before the `armv8`.
        let is_armv8_linux = asm.contains("armv8") && asm.contains("linux") && !asm.contains("apple") && !asm.contains("win");
        let is_aarch64_linux = asm.contains("aarch64") && asm.contains("linux") && !asm.contains("apple") && !asm.contains("win");
        if is_armv8_linux || is_aarch64_linux {
            rel.push(asm);
        }
    }
    let srcs: Vec<PathBuf> = rel.iter().map(|p| bssl.join(p)).collect();
    // libc++ + bionic headers are already in base_cflags() via aosp-headers.
    let includes = vec![bssl.join("include"), bssl.clone()];
    // Mirror AOSP's libcrypto_baremetal cFlags1 (build.aosp_arm64.5.ninja
    // for module libcrypto_baremetal_android_arm64_armv8-a_static).
    // Add -fno-exceptions: AOSP relies on libc++abi being available at
    // final link, but pvmfw is exception-free, so disabling exceptions in
    // boringssl itself avoids `_Unwind_Resume` / `__cxa_begin_catch`
    // unresolved symbols.
    b.build_lib(
        "crypto_baremetal",
        &srcs,
        &[
            "-DBORINGSSL_SHARED_LIBRARY",
            "-DBORINGSSL_NO_STATIC_INITIALIZER",
            "-DBORINGSSL_IMPLEMENTATION",
            "-DOPENSSL_SMALL",
            "-DANDROID_BAREMETAL",
            "-fno-exceptions",
        ],
        &includes,
    )
}

/// abort() stubs for libc/libc++abi symbols that pvmfw never calls at
/// runtime. AOSP's link-time DCE reaches the same conclusion implicitly
/// (these symbols come from libc.so / libc++abi.so and never get pulled in);
/// here we have to declare them or `--gc-sections` would still complain
/// about unresolved references from the .a files we whole-archive.
///
/// Real implementations live in:
///   * libarm_optimized_routines_mem.a - string ops (memchr, memcpy, ...).
///   * libllvm_libc_subset.a           - bsearch, strlcat, strlcpy.
///   * librust_baremetal.a             - fortify.cpp, strtol.cpp, __memcpy_chk.
///
/// The C++ operator new/delete entries are stubbed because boringssl's C++
/// sources include some templated bits that take their address even when
/// they're never actually called; abort here is a reasonable runtime
/// guarantee that we haven't accidentally pulled an allocating path in.
pub fn build_libstubs(b: &CBuild) -> Result<PathBuf> {
    let dir = b.workspace.join("target/csys/stubs");
    fs::create_dir_all(&dir)?;
    let src = dir.join("stubs.c");
    fs::write(&src, STUBS_C)?;
    b.build_lib("stubs", &[src], &["-Wno-error"], &[])
}

const STUBS_C: &str = r#"// Auto-generated by xtask. abort() stubs for genuinely-dead-code
// libc/libc++abi symbols. vmbase provides `abort()` and `__errno`.

#include <stddef.h>
#include <stdint.h>

extern void abort(void) __attribute__((noreturn));

// Heap (malloc/calloc/free): provided by vmbase's `buddy_system_allocator`
// bridge in `crates/vmbase/src/heap.rs`. realloc is *not* exported by vmbase
// - AOSP relies on LTO+DCE to drop OPENSSL_vasprintf_internal (the only
// boringssl call site) before the link, but our non-LTO build keeps the
// reference. Abort here is fine: pvmfw is never expected to take that path.
extern void *realloc(void *p, size_t n);
void *realloc(void *p, size_t n) { (void)p; (void)n; abort(); }

// C++ operator new/delete (mangled). Unreachable; abort if hit.
void *_Znwm(size_t n) { (void)n; abort(); }                 // operator new(size_t)
void *_ZnwmRKSt9nothrow_t(size_t n, void *t) { (void)n; (void)t; return 0; } // operator new(size_t, nothrow_t&) -> nullptr
void  _ZdlPv(void *p) { (void)p; }                          // operator delete(void*)
void  _ZdlPvm(void *p, size_t n) { (void)p; (void)n; }      // operator delete(void*, size_t)

// std::nothrow sentinel.
const char _ZSt7nothrow = 0;

// ---- abort()-stubs for actually dead code paths ----
#define DEAD_STUB(ret, name, args) ret name args { abort(); }
DEAD_STUB(int,  fflush, (void *f))
DEAD_STUB(int,  fprintf,(void *f, const char *fmt, ...))
DEAD_STUB(int,  ferror, (void *f))
DEAD_STUB(char*,fgets,  (char *s, int n, void *f))
DEAD_STUB(long, ftell,  (void *f))
DEAD_STUB(int,  feof,   (void *f))
DEAD_STUB(int,  fclose, (void *f))
DEAD_STUB(size_t, fread,(void *p, size_t s, size_t n, void *f))
DEAD_STUB(int,  fseek,  (void *f, long o, int w))
DEAD_STUB(void, __assert2, (const char *f, int l, const char *fn, const char *e))

// snprintf / vsnprintf: not actually called at runtime by pvmfw (boringssl's
// printf.c reaches them via diagnostic-only paths that LTO/--gc-sections
// drops). Stubbed to abort if a path we missed sneaks through.
#include <stdarg.h>
DEAD_STUB(int, snprintf,  (char *b, size_t n, const char *f, ...))
DEAD_STUB(int, vsnprintf, (char *b, size_t n, const char *f, va_list ap))
// qsort: same story - boringssl has it under feature-gated paths we don't hit.
DEAD_STUB(void, qsort, (void *b, size_t n, size_t s, int (*c)(const void *, const void *)))

// libc++abi exception personality entries - disabled by -fno-exceptions
// in libcrypto, so unreachable. abort if hit.
void _Unwind_Resume(void *exc) { (void)exc; abort(); }
void __cxa_begin_catch(void *exc) { (void)exc; abort(); }
void _ZSt9terminatev(void) { abort(); }   // std::terminate()

// open-dice's libopen_dice_cbor_baremetal_multialg excludes
// src/clear_memory.c. AOSP's vmbase provides DiceClearMemory; we ship a
// volatile-loop implementation here until the vmbase wiring lands.
void DiceClearMemory(void *ctx, size_t n, void *p) {
    (void)ctx;
    volatile uint8_t *q = (volatile uint8_t *)p;
    for (size_t i = 0; i < n; i++) q[i] = 0;
}
"#;

/// Tiny regex-free extractor for `name = ["a", "b", ...]` from a .bzl/.cmake
/// file. Avoids pulling in the `regex` crate.
fn regex_lite_extract(haystack: &str, name: &str) -> Vec<String> {
    let needle = format!("{name} = [");
    let Some(start) = haystack.find(&needle) else { return vec![] };
    let after = &haystack[start + needle.len()..];
    let Some(end) = after.find(']') else { return vec![] };
    let body = &after[..end];
    let mut out = Vec::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '"' {
            // Find the matching closing quote.
            if let Some(close) = body[i + 1..].find('"') {
                out.push(body[i + 1..i + 1 + close].to_string());
                // Skip past the closing quote.
                for _ in 0..close + 1 {
                    chars.next();
                }
            }
        }
    }
    out
}

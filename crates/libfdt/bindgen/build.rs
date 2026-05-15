// bindgen wrapper for libfdt. Mirrors the bindgen flags from
// packages/modules/Virtualization/libs/libfdt/Android.bp (rust_bindgen
// liblibfdt_bindgen).

use std::env;
use std::path::PathBuf;

fn main() {
    // Headers come from third_party/dtc (submoduled from upstream
    // git://git.kernel.org/pub/scm/utils/dtc/dtc.git in the C-deps phase).
    // PVMFW_DTC_INCLUDE may override for development.
    let dtc_include = env::var("PVMFW_DTC_INCLUDE").unwrap_or_else(|_| {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.ancestors().nth(3).expect("workspace root");
        workspace.join("third_party/dtc/libfdt").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed=fdt.h");
    println!("cargo:rerun-if-env-changed=PVMFW_DTC_INCLUDE");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindings.rs");
    bindgen::Builder::default()
        .header("fdt.h")
        .clang_arg(format!("-I{dtc_include}"))
        .allowlist_type("fdt_.*")
        .allowlist_function("fdt_.*")
        .allowlist_var("FDT_.*")
        .use_core()
        .ctypes_prefix("core::ffi")
        // Note: do NOT emit `#![no_std]` from bindgen — our lib.rs already
        // sets it, and bindgen's `raw_line` becomes an inner attribute on
        // the included file which is illegal in that context.
        .generate()
        .expect("libfdt bindgen failed (is third_party/dtc populated?)")
        .write_to_file(out)
        .expect("write bindings.rs");
}

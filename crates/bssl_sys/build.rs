// Standalone replacement for the upstream bssl-sys build.rs (which expects a
// CMake build of BoringSSL). Generates raw FFI bindings against the headers
// shipped by third_party/boringssl/, and builds the rust_wrapper.c
// "staticfns" shim. The actual libcrypto_baremetal.a link is wired up by
// xtask once the C-deps phase lands.

use std::env;
use std::path::PathBuf;

// Mirrors `libbssl_sys_raw_flags` in external/boringssl/Android.bp:738.
// Trimmed to the subset that affects bindgen output (OPENSSL_NO_* defines).
const OSSL_CONF_DEFINES: &[&str] = &[
    "OPENSSL_NO_ASYNC", "OPENSSL_NO_BF", "OPENSSL_NO_BLAKE2",
    "OPENSSL_NO_BUF_FREELISTS", "OPENSSL_NO_CAMELLIA", "OPENSSL_NO_CAPIENG",
    "OPENSSL_NO_CAST", "OPENSSL_NO_CMS", "OPENSSL_NO_COMP",
    "OPENSSL_NO_CT", "OPENSSL_NO_DEPRECATED", "OPENSSL_NO_DGRAM",
    "OPENSSL_NO_DYNAMIC_ENGINE", "OPENSSL_NO_EC_NISTP_64_GCC_128",
    "OPENSSL_NO_EC2M", "OPENSSL_NO_EGD", "OPENSSL_NO_ENGINE",
    "OPENSSL_NO_GMP", "OPENSSL_NO_GOST", "OPENSSL_NO_HEARTBEATS",
    "OPENSSL_NO_HW", "OPENSSL_NO_IDEA", "OPENSSL_NO_JPAKE",
    "OPENSSL_NO_KRB5", "OPENSSL_NO_MD2", "OPENSSL_NO_MDC2",
    "OPENSSL_NO_OCB", "OPENSSL_NO_OCSP", "OPENSSL_NO_RC2",
    "OPENSSL_NO_RC5", "OPENSSL_NO_RFC3779", "OPENSSL_NO_RIPEMD",
    "OPENSSL_NO_RMD160", "OPENSSL_NO_SCTP", "OPENSSL_NO_SEED",
    "OPENSSL_NO_SRP", "OPENSSL_NO_SSL_TRACE", "OPENSSL_NO_SSL2",
    "OPENSSL_NO_SSL3", "OPENSSL_NO_SSL3_METHOD", "OPENSSL_NO_STATIC_ENGINE",
    "OPENSSL_NO_STORE", "OPENSSL_NO_WHIRLPOOL",
];

fn main() {
    let bssl_include = env::var("PVMFW_BORINGSSL_INCLUDE").unwrap_or_else(|_| {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.ancestors().nth(2).expect("workspace root");
        workspace.join("third_party/boringssl/include").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-changed=rust_wrapper.c");
    println!("cargo:rerun-if-env-changed=PVMFW_BORINGSSL_INCLUDE");

    // Mirrors `libbssl_sys_raw_flags` in external/boringssl/Android.bp:738.
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_arg(format!("-I{bssl_include}"))
        .use_core()
        .ctypes_prefix("core::ffi")
        .layout_tests(false)
        .derive_default(false)
        .enable_function_attribute_detection()
        .default_macro_constant_type(bindgen::MacroTypeVariation::Signed)
        .rustified_enum("point_conversion_form_t")
        .allowlist_file(".*[[:punct:]]include[[:punct:]]openssl[[:punct:]].*\\.h")
        .allowlist_file(".*[[:punct:]]rust_wrapper\\.h");
    for d in OSSL_CONF_DEFINES {
        builder = builder.clang_arg(format!("-D{d}"));
    }

    // Activate the `#[cfg(unsupported_inline_wrappers)]` block in src/lib.rs
    // that re-exports CBS_init_RUST as CBS_init etc. We always want this
    // because bindgen doesn't expand boringssl's static inline functions.
    println!("cargo:rustc-cfg=unsupported_inline_wrappers");
    println!("cargo:rustc-check-cfg=cfg(unsupported_inline_wrappers,bindgen_rs_file)");

    // Match the path src/lib.rs `include!`s (`OUT_DIR/bindgen.rs`).
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindgen.rs");
    builder
        .generate()
        .expect("bssl_sys bindgen failed (is third_party/boringssl populated?)")
        .write_to_file(&out)
        .expect("write bindings.rs");

    // Compile the rust_wrapper.c "staticfns" shim into a side-by-side static
    // lib that the linker pulls in.
    cc::Build::new()
        .file("rust_wrapper.c")
        .include(&bssl_include)
        .flag("-ffreestanding")
        .flag("-fno-stack-protector")
        .compile("bssl_sys_raw_staticfns");
}

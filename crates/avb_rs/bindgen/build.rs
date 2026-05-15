// Mirrors libavb_bindgen.common.defaults (external/avb/rust/Android.bp:21)
// + libavb_bindgen.nostd.defaults extension.
//
// AOSP's bindgen has an out-of-tree `--with-derive-custom` flag that attaches
// extra derives to specific types. Upstream bindgen doesn't have that, so
// we post-process the generated bindings.rs to inject them ourselves.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let avb_root = env::var("PVMFW_AVB_ROOT").unwrap_or_else(|_| {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.ancestors().nth(3).expect("workspace root");
        workspace.join("third_party/avb").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed=avb.h");
    println!("cargo:rerun-if-env-changed=PVMFW_AVB_ROOT");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindings.rs");
    bindgen::Builder::default()
        .header("avb.h")
        .clang_arg(format!("-I{avb_root}"))
        .clang_arg("-DBORINGSSL_NO_CXX")
        .use_core()
        .ctypes_prefix("core::ffi")
        // The `use zerocopy::...` line is provided by lib_stub.rs; emitting
        // it from bindgen too creates duplicates. `#![no_std]` would be an
        // illegal inner attr on the included file.
        .constified_enum_module("AvbDescriptorTag")
        .bitfield_enum("Avb.*Flags")
        .default_enum_style(bindgen::EnumVariation::Rust { non_exhaustive: false })
        .derive_default(true)
        .allowlist_type("AvbDescriptorTag")
        .allowlist_type("Avb.*Flags")
        .allowlist_function(".*")
        .allowlist_var("AVB.*")
        .generate()
        .expect("avb bindgen failed (is third_party/avb populated?)")
        .write_to_file(&out)
        .expect("write bindings.rs");

    // Post-process: bindgen emits `#[derive(Debug, Default, Copy, Clone)]`
    // before each repr(C) struct. AOSP's libavb_bindgen.common.defaults adds
    // extra derives via `--with-derive-custom=Avb.*Descriptor=FromBytes,Immutable,KnownLayout`
    // (and similar for AvbCert*). Replicate by appending those derives where
    // the type matches.
    //
    // Pattern:
    //   #[derive(Debug, Default, Copy, Clone)]
    //   #[repr(C, packed)]
    //   pub struct AvbHashDescriptor { ... }
    // becomes:
    //   #[derive(Debug, Default, Copy, Clone, FromBytes, Immutable, KnownLayout)]
    //   ...
    let bindings = fs::read_to_string(&out).expect("read generated bindings.rs");
    let patched = patch_derives(&bindings);
    fs::write(&out, patched).expect("write patched bindings.rs");
}

/// Inject the AOSP-required extra derives onto Avb*Descriptor and AvbCert*
/// types. Naive textual patcher; brittle but matches the current bindgen
/// output format.
fn patch_derives(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 1024);
    let lines: Vec<&str> = input.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        // Look for a `#[derive(...)]` immediately followed by `#[repr(...)]`
        // and then `pub struct <Name>`. If <Name> matches one of our patterns,
        // splice in the extra derives.
        if line.trim_start().starts_with("#[derive(") {
            // Peek ahead for the struct name on subsequent non-derive lines.
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim_start().starts_with("pub struct ") {
                if lines[j].trim_start().starts_with("#[derive(") {
                    break; // Another derive line — bail, this one isn't ours.
                }
                j += 1;
            }
            if j < lines.len() {
                if let Some(rest) = lines[j].trim_start().strip_prefix("pub struct ") {
                    let name: &str = rest
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or("");
                    let extras: Option<&str> = if name.starts_with("Avb")
                        && name.ends_with("Descriptor")
                    {
                        Some("FromBytes, Immutable, KnownLayout")
                    } else if name == "AvbCertPermanentAttributes"
                        || name.starts_with("AvbCertCertificate")
                        || name.starts_with("AvbCertUnlock")
                    {
                        Some("FromBytes, Immutable, IntoBytes, KnownLayout")
                    } else {
                        None
                    };
                    if let Some(extras) = extras {
                        // Replace the first `)]` of the derive line with `, EXTRAS)]`.
                        if let Some(close) = line.rfind(")]") {
                            out.push_str(&line[..close]);
                            out.push_str(", ");
                            out.push_str(extras);
                            out.push_str(&line[close..]);
                            out.push('\n');
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }
        out.push_str(line);
        out.push('\n');
        i += 1;
    }
    out
}

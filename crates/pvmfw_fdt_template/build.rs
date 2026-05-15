// Reproduces the AOSP genrule chain:
//   pvmfw_platform.dts.renamed   -> rename platform.dts -> out.cpp
//   pvmfw_platform.dts.preprocessed (cc_object) -> clang -E -P -xassembler-with-cpp -I <arm_dt_bindings>
//   pvmfw_fdt_template_rs (cc_genrule) -> dtc -@ -I dts -O dtb, then xxd.
//
// We expect platform.dts to live at ../pvmfw/platform.dts (the synced
// pvmfw crate), and the ARM DT binding headers at
// third_party/arm-dt-bindings/ (snapshot to land in the C-deps phase).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/pvmfw_fdt_template -> crates -> workspace
    let workspace = manifest.ancestors().nth(2).expect("workspace root");
    let dts_src = workspace.join("crates/pvmfw/platform.dts");
    let bindings = env::var("PVMFW_ARM_DT_BINDINGS").unwrap_or_else(|_| {
        workspace.join("third_party/arm-dt-bindings").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed={}", dts_src.display());
    println!("cargo:rerun-if-env-changed=PVMFW_ARM_DT_BINDINGS");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let preprocessed = out.join("platform.preprocessed.dts");
    let dtbo = out.join("platform.dtbo");
    let rs = out.join("fdt_template.rs");

    // 1. Preprocess platform.dts.
    let status = Command::new("clang")
        .args([
            "-E", "-P",
            "-xassembler-with-cpp",
            "-Wno-unused-command-line-argument",
            "-I", &bindings,
            "-o",
        ])
        .arg(&preprocessed)
        .arg(&dts_src)
        .status()
        .expect("failed to spawn clang");
    if !status.success() {
        panic!("clang -E failed on {}", dts_src.display());
    }

    // 2. Compile dts -> dtbo.
    let status = Command::new("dtc")
        .args(["-@", "-I", "dts", "-O", "dtb", "-o"])
        .arg(&dtbo)
        .arg(&preprocessed)
        .status()
        .expect("failed to spawn dtc (apt install device-tree-compiler)");
    if !status.success() {
        panic!("dtc failed");
    }

    // 3. Embed.
    let bytes = fs::read(&dtbo).expect("read dtbo");
    let mut s = String::from("pub const RAW: &[u8] = &[\n");
    for (i, b) in bytes.iter().enumerate() {
        if i % 16 == 0 {
            s.push_str("    ");
        }
        s.push_str(&format!("0x{b:02x}, "));
        if i % 16 == 15 {
            s.push('\n');
        }
    }
    s.push_str("\n];\n");
    fs::write(&rs, s).expect("write fdt_template.rs");
}

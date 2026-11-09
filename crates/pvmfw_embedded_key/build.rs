// Reproduces the AOSP genrules:
//   pvmfw_embedded_key_pub_bin: avbtool extract_public_key --key avb_testkey_rsa4096
//   pvmfw_embedded_key_rs:      xxd -i, wrapped in `pub const PUBLIC_KEY: &[u8]`
//
// The AVB test key is expected at third_party/avb/test/data/testkey_rsa4096.pem
// (snapshot lands in the C-deps phase). Override with PVMFW_AVB_KEY.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn extract_public_key(avbtool: &str, key: &str, out: &Path) -> Vec<u8> {
    let status = Command::new("python3")
        .arg(avbtool)
        .args(["extract_public_key", "--key", key, "--output"])
        .arg(out)
        .status()
        .expect("failed to spawn python3 avbtool.py");
    if !status.success() {
        panic!("avbtool extract_public_key failed for {key}");
    }
    fs::read(out).expect("read extracted public key")
}

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/pvmfw_embedded_key -> crates -> workspace
    let workspace = manifest.ancestors().nth(2).expect("workspace root");
    let test_key =
        workspace.join("third_party/avb/test/data/testkey_rsa4096.pem").to_string_lossy().into_owned();
    let key = env::var("PVMFW_AVB_KEY").unwrap_or_else(|_| test_key.clone());
    // Prefer the avbtool.py shipped in the avb submodule; fall back to a
    // system avbtool on $PATH if PVMFW_AVBTOOL is set.
    let avbtool = env::var("PVMFW_AVBTOOL").unwrap_or_else(|_| {
        workspace.join("third_party/avb/avbtool.py").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed={key}");
    println!("cargo:rerun-if-changed={test_key}");
    println!("cargo:rerun-if-env-changed=PVMFW_AVB_KEY");
    println!("cargo:rerun-if-env-changed=PVMFW_AVBTOOL");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let bytes = extract_public_key(&avbtool, &key, &out.join("pubkey.bin"));
    let test_bytes = extract_public_key(&avbtool, &test_key, &out.join("testkey.bin"));
    let is_test_key = bytes == test_bytes;
    if is_test_key {
        println!(
            "cargo:warning=guest AVB key is AOSP's public testkey_rsa4096, set PVMFW_AVB_KEY for a real one"
        );
    }

    let mut s = String::from("pub const PUBLIC_KEY: &[u8] = &[\n");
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
    s.push_str(&format!("pub const IS_AOSP_TEST_KEY: bool = {is_test_key};\n"));
    fs::write(out.join("embedded_key.rs"), s).expect("write embedded_key.rs");
}

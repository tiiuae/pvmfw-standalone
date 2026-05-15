// Reproduces the AOSP genrules:
//   pvmfw_embedded_key_pub_bin: avbtool extract_public_key --key avb_testkey_rsa4096
//   pvmfw_embedded_key_rs:      xxd -i, wrapped in `pub const PUBLIC_KEY: &[u8]`
//
// The AVB test key is expected at third_party/avb/test/data/testkey_rsa4096.pem
// (snapshot lands in the C-deps phase). Override with PVMFW_AVB_KEY.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/pvmfw_embedded_key -> crates -> workspace
    let workspace = manifest.ancestors().nth(2).expect("workspace root");
    let key = env::var("PVMFW_AVB_KEY").unwrap_or_else(|_| {
        workspace
            .join("third_party/avb/test/data/testkey_rsa4096.pem")
            .to_string_lossy()
            .into_owned()
    });
    // Prefer the avbtool.py shipped in the avb submodule; fall back to a
    // system avbtool on $PATH if PVMFW_AVBTOOL is set.
    let avbtool = env::var("PVMFW_AVBTOOL").unwrap_or_else(|_| {
        workspace.join("third_party/avb/avbtool.py").to_string_lossy().into_owned()
    });

    println!("cargo:rerun-if-changed={key}");
    println!("cargo:rerun-if-env-changed=PVMFW_AVB_KEY");
    println!("cargo:rerun-if-env-changed=PVMFW_AVBTOOL");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let pub_bin = out.join("pubkey.bin");
    let rs = out.join("embedded_key.rs");

    let status = Command::new("python3")
        .arg(&avbtool)
        .args(["extract_public_key", "--key", &key, "--output"])
        .arg(&pub_bin)
        .status()
        .expect("failed to spawn python3 avbtool.py");
    if !status.success() {
        panic!("avbtool extract_public_key failed");
    }

    let bytes = fs::read(&pub_bin).expect("read pubkey.bin");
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
    fs::write(&rs, s).expect("write embedded_key.rs");
}

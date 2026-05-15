// Mirrors libopen_dice_cbor_bindgen_nostd flags from
// packages/modules/Virtualization/libs/dice/open_dice/Android.bp.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.ancestors().nth(4).expect("workspace root");
    let dice_root = workspace.join("third_party/open-dice");

    println!("cargo:rerun-if-changed=dice.h");
    println!("cargo:rerun-if-env-changed=PVMFW_OPEN_DICE_INCLUDE");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindings.rs");
    bindgen::Builder::default()
        .header("dice.h")
        // Multialg config.h plus the base headers, mirroring
        // libopen_dice_boringssl_multialg_headers in
        // external/open-dice/Android.bp.
        .clang_arg(format!("-I{}", dice_root.join("include/dice/config/boringssl_multialg").display()))
        .clang_arg(format!("-I{}", dice_root.join("include/dice/config/android").display()))
        .clang_arg(format!("-I{}", dice_root.join("include").display()))
        .use_core()
        .ctypes_prefix("core::ffi")
        .rustified_enum("DiceConfigType")
        .rustified_enum("DiceMode")
        .rustified_enum("DiceResult")
        .rustified_enum("DicePrincipal")
        .rustified_enum("DiceKeyAlgorithm")
        .allowlist_type("DiceContext")
        .allowlist_function("DiceDeriveCdiPrivateKeySeed")
        .allowlist_function("DiceDeriveCdiCertificateId")
        .allowlist_function("DiceMainFlow")
        .allowlist_function("DiceHash")
        .allowlist_function("DiceKdf")
        .allowlist_function("DiceKeypairFromSeed")
        .allowlist_function("DiceSign")
        .allowlist_function("DiceCoseSignAndEncodeSign1")
        .allowlist_function("DiceVerify")
        .allowlist_function("DiceGenerateCertificate")
        .allowlist_var("DICE_CDI_SIZE")
        .allowlist_var("DICE_HASH_SIZE")
        .allowlist_var("DICE_HIDDEN_SIZE")
        .allowlist_var("DICE_INLINE_CONFIG_SIZE")
        .allowlist_var("DICE_PRIVATE_KEY_SEED_SIZE")
        .allowlist_var("DICE_ID_SIZE")
        .allowlist_var("DICE_PRIVATE_KEY_BUFFER_SIZE")
        .generate()
        .expect("open_dice_cbor bindgen failed (is third_party/open-dice populated?)")
        .write_to_file(out)
        .expect("write bindings.rs");
}

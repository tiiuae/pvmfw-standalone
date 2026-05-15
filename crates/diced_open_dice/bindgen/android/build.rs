// Mirrors libopen_dice_android_bindgen_nostd flags from
// packages/modules/Virtualization/libs/dice/open_dice/Android.bp.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.ancestors().nth(4).expect("workspace root");
    let dice_root = workspace.join("third_party/open-dice");

    println!("cargo:rerun-if-changed=android.h");
    println!("cargo:rerun-if-env-changed=PVMFW_OPEN_DICE_INCLUDE");

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("bindings.rs");
    bindgen::Builder::default()
        .header("android.h")
        .clang_arg(format!("-I{}", dice_root.join("include/dice/config/boringssl_multialg").display()))
        .clang_arg(format!("-I{}", dice_root.join("include/dice/config/android").display()))
        .clang_arg(format!("-I{}", dice_root.join("include").display()))
        .use_core()
        .ctypes_prefix("core::ffi")
        .allowlist_function("DiceAndroidFormatConfigDescriptor")
        .allowlist_function("DiceAndroidMainFlow")
        .allowlist_function("DiceAndroidHandoverMainFlow")
        .allowlist_function("DiceAndroidHandoverParse")
        .allowlist_var("DICE_ANDROID_CONFIG_.*")
        // Re-export from open_dice_cbor_bindgen instead of redefining.
        .blocklist_type("DiceInputValues_")
        .blocklist_type("DiceInputValues")
        .raw_line("pub use open_dice_cbor_bindgen::DiceInputValues;")
        .blocklist_type("DiceResult")
        .raw_line("pub use open_dice_cbor_bindgen::DiceResult;")
        .generate()
        .expect("open_dice_android bindgen failed (is third_party/open-dice populated?)")
        .write_to_file(out)
        .expect("write bindings.rs");
}

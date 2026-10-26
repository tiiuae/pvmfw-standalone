mod c_libs;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};

const FIRMWARE_TARGET: &str = "aarch64-unknown-none-softfloat";

#[derive(Parser)]
#[command(about = "Build orchestrator for standalone pvmfw")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Verify that all required host tools are on $PATH.
    CheckDeps,
    /// Build a single C static lib (or "all"). Useful for iteration.
    BuildC {
        /// One of: rust_baremetal, fdt_baremetal, all
        which: String,
    },
    /// Build pvmfw.bin.
    Build {
        #[arg(long)]
        release: bool,
        /// Cargo features for the pvmfw crate, e.g. host_entropy.
        #[arg(long)]
        features: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::CheckDeps => check_deps(),
        Cmd::BuildC { which } => build_c(&which),
        Cmd::Build { release, features } => build(release, features.as_deref()),
    }
}

fn build_c(which: &str) -> Result<()> {
    let workspace = workspace_root()?;
    let cb = c_libs::CBuild::new(workspace)?;
    let report = |p: PathBuf| println!("[xtask] built {}", p.display());
    match which {
        "rust_baremetal"                       => report(c_libs::build_librust_baremetal(&cb)?),
        "arm_optimized_routines_mem"           => report(c_libs::build_libarm_optimized_routines_mem(&cb)?),
        "llvm_libc_subset"                     => report(c_libs::build_libllvm_libc_subset(&cb)?),
        "fdt_baremetal"                        => report(c_libs::build_libfdt_baremetal(&cb)?),
        "avb_baremetal"                        => report(c_libs::build_libavb_baremetal(&cb)?),
        "avb_cert_baremetal"                   => report(c_libs::build_libavb_cert_baremetal(&cb)?),
        "open_dice_cbor_baremetal_multialg"    => report(c_libs::build_libopen_dice_cbor(&cb)?),
        "open_dice_android_baremetal_multialg" => report(c_libs::build_libopen_dice_android(&cb)?),
        "crypto_baremetal"                     => report(c_libs::build_libcrypto_baremetal(&cb)?),
        "stubs"                                => report(c_libs::build_libstubs(&cb)?),
        "all" => {
            report(c_libs::build_librust_baremetal(&cb)?);
            report(c_libs::build_libarm_optimized_routines_mem(&cb)?);
            report(c_libs::build_libllvm_libc_subset(&cb)?);
            report(c_libs::build_libfdt_baremetal(&cb)?);
            report(c_libs::build_libavb_baremetal(&cb)?);
            report(c_libs::build_libavb_cert_baremetal(&cb)?);
            report(c_libs::build_libopen_dice_cbor(&cb)?);
            report(c_libs::build_libopen_dice_android(&cb)?);
            report(c_libs::build_libcrypto_baremetal(&cb)?);
            report(c_libs::build_libstubs(&cb)?);
        }
        other => bail!(
            "unknown lib: {other}.\n  Try one of: rust_baremetal, arm_optimized_routines_mem, \
             llvm_libc_subset, fdt_baremetal, avb_baremetal, avb_cert_baremetal, \
             open_dice_cbor_baremetal_multialg, open_dice_android_baremetal_multialg, \
             crypto_baremetal, stubs, all"
        ),
    }
    Ok(())
}

fn check_deps() -> Result<()> {
    let required = [
        ("ld.lld", "linker (clang -fuse-ld=lld will look this up)"),
        ("dtc", "device tree compiler (build.rs for fdt template)"),
        ("python3", "host runtime for third_party/avb/avbtool.py"),
    ];
    let mut missing = vec![];
    for (tool, why) in required {
        match which::which(tool) {
            Ok(p) => println!("  ok  {tool:<14} -> {}", p.display()),
            Err(_) => {
                println!("  MISS {tool:<14} ({why})");
                missing.push(tool);
            }
        }
    }

    // clang is required, but we accept either system clang or a path in
    // $PVMFW_CLANG. The vendored AOSP libc++ headers in
    // third_party/aosp-headers/ require LLVM 20+, so $PVMFW_CLANG is the
    // recommended route.
    let clang_env = std::env::var_os("PVMFW_CLANG");
    let clang_path = clang_env.clone().unwrap_or_else(|| "clang".into());
    match which::which(&clang_path) {
        Ok(p) => {
            let label = if clang_env.is_some() { "clang ($PVMFW_CLANG)" } else { "clang" };
            println!("  ok  {label:<14} -> {}", p.display());
            // Warn if it's older than LLVM 20 (best-effort version sniff).
            if clang_env.is_none() {
                if let Ok(out) = Command::new(&p).arg("--version").output() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    let major = s
                        .split_whitespace()
                        .find_map(|w| w.split('.').next().and_then(|n| n.parse::<u32>().ok()))
                        .unwrap_or(0);
                    if major < 20 {
                        println!(
                            "  WARN clang major version {major} < 20. The vendored AOSP \
                             libc++ headers won't compile with this. Set \
                             $PVMFW_CLANG to e.g. \
                             <AOSP>/prebuilts/clang/host/linux-x86/clang-r547379/bin/clang"
                        );
                    }
                }
            }
        }
        Err(_) => {
            println!("  MISS clang        (set PVMFW_CLANG to AOSP prebuilt)");
            missing.push("clang");
        }
    }

    // ar / llvm-ar - fallback to system ar.
    let ar_path = which::which("llvm-ar").or_else(|_| which::which("ar"));
    match ar_path {
        Ok(p) => println!("  ok  {:<14} -> {}", "ar/llvm-ar", p.display()),
        Err(_) => {
            println!("  MISS ar/llvm-ar    (need one of llvm-ar, ar)");
            missing.push("ar");
        }
    }

    // llvm-objcopy - try $PATH first, then AOSP clang prebuilt's bin dir.
    let objcopy = locate_objcopy();
    match objcopy {
        Some(p) => println!("  ok  {:<14} -> {}", "llvm-objcopy", p.display()),
        None => {
            println!("  MISS llvm-objcopy  (apt install llvm or use AOSP clang prebuilt)");
            missing.push("llvm-objcopy");
        }
    }

    if !missing.is_empty() {
        bail!("missing required tools: {missing:?}");
    }
    println!("\nAll required tools present.");
    Ok(())
}

fn build(release: bool, features: Option<&str>) -> Result<()> {
    check_deps().context("dependency check failed")?;

    let workspace = workspace_root()?;
    let cb = c_libs::CBuild::new(workspace.clone())?;

    println!("[xtask] workspace = {}", workspace.display());
    println!("[xtask] firmware target = {FIRMWARE_TARGET}");
    println!("[xtask] release = {release}");

    // 1. Build C static libs. NOTE: libavb_cert_baremetal is a superset of
    //    libavb_baremetal in our Soong-derived spec (it adds avb_cert_validate.c
    //    on top of all the libavb sources). Pulling in both at link time
    //    duplicates ~15 symbols (avb_crc32 etc.). We only link the superset.
    println!("\n[xtask 1/5] C static libs");
    let _ = c_libs::build_libavb_baremetal(&cb)?; // built but not linked
    let c_archives = vec![
        c_libs::build_librust_baremetal(&cb)?,
        c_libs::build_libarm_optimized_routines_mem(&cb)?,
        c_libs::build_libllvm_libc_subset(&cb)?,
        c_libs::build_libfdt_baremetal(&cb)?,
        c_libs::build_libavb_cert_baremetal(&cb)?,
        c_libs::build_libopen_dice_cbor(&cb)?,
        c_libs::build_libopen_dice_android(&cb)?,
        c_libs::build_libcrypto_baremetal(&cb)?,
        c_libs::build_libstubs(&cb)?,
    ];

    // 2. Rust staticlib via cargo + build-std. Several crates' build.rs
    //    files invoke bindgen, which itself drives clang/libclang to parse
    //    AOSP headers. We propagate the AOSP toolchain via env so those
    //    bindgen runs see the same setup the C build uses.
    println!("\n[xtask 2/5] cargo build -p pvmfw");
    // We rely on the precompiled `core` shipped by `rustup target add
    // aarch64-unknown-none-softfloat`. `-Z build-std` would also work but
    // it conflicts with the precompiled core (duplicate lang items).
    let mut cargo = Command::new("cargo");
    cargo
        .arg("build")
        .arg("-p")
        .arg("pvmfw")
        .arg("--target")
        .arg(FIRMWARE_TARGET)
        .current_dir(&workspace);
    if release {
        cargo.arg("--release");
    }
    if let Some(features) = features {
        cargo.arg("--features").arg(features);
    }
    let clang = std::env::var_os("PVMFW_CLANG").unwrap_or_else(|| "clang".into());
    if std::env::var_os("PVMFW_CLANG").is_some() {
        let clang_path = PathBuf::from(&clang);
        if let Some(bin_dir) = clang_path.parent() {
            if let Some(install_root) = bin_dir.parent() {
                cargo.env("LIBCLANG_PATH", install_root.join("lib"));
            }
        }
    }
    cargo.env("CLANG_PATH", &clang);
    cargo.env("CC_aarch64-unknown-none-softfloat", &clang);
    let mut cflags = String::from(
        "--target=aarch64-linux-android10000 -march=armv8-a -nostdlibinc \
         -D__LIBC_API__=10000 -D__LIBM_API__=10000 -D__LIBDL_API__=10000",
    );
    for arg in aosp_isystems(&workspace) {
        cflags.push(' ');
        cflags.push_str(&arg.to_string_lossy());
    }
    cargo.env("CFLAGS_aarch64-unknown-none-softfloat", cflags);
    let isystems_str = aosp_isystems(&workspace)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    cargo.env(
        "BINDGEN_EXTRA_CLANG_ARGS",
        format!(
            "--target=aarch64-linux-android10000 -nostdlibinc \
             -D__LIBC_API__=10000 -D__LIBM_API__=10000 -D__LIBDL_API__=10000 \
             {isystems_str}"
        ),
    );
    if !cargo.status().context("cargo build spawn")?.success() {
        bail!("cargo build -p pvmfw failed");
    }

    // 3. Asm -> .o (vmbase entry + pvmfw idmap).
    println!("\n[xtask 3/5] asm -> .o");
    let asm_obj_dir = workspace.join("target/xtask/obj");
    fs::create_dir_all(&asm_obj_dir)?;
    let asm_sources = [
        ("crates/vmbase/asm/aarch64/entry.S", "entry.o"),
        ("crates/vmbase/asm/aarch64/exceptions.S", "exceptions.o"),
        ("crates/vmbase/asm/aarch64/exceptions_panic.S", "exceptions_panic.o"),
        ("crates/pvmfw/asm/aarch64/idmap.S", "idmap.o"),
    ];
    let mut asm_objs = Vec::new();
    for (rel, obj_name) in asm_sources {
        let src = workspace.join(rel);
        let obj = asm_obj_dir.join(obj_name);
        // Match the bare-metal target used at link time so OSABI matches
        // rustc's aarch64-unknown-none-softfloat output. Stock lld rejects
        // mixing OSABI=Linux/Android objects with OSABI=NONE.
        let mut cmd = Command::new(clang_for_link());
        cmd.args([
            "--target=aarch64-none-elf",
            "-march=armv8-a",
            "-c",
            "-fPIC",
            "-nostdlibinc",
        ])
        .arg("-o")
        .arg(&obj)
        .arg(&src);
        if !cmd.status().with_context(|| format!("clang asm spawn for {rel}"))?.success() {
            bail!("clang failed on {}", rel);
        }
        asm_objs.push(obj);
    }

    // 4. Link ELF.
    println!("\n[xtask 4/5] link pvmfw.elf");
    let profile_dir = if release { "release" } else { "debug" };
    let rust_a = workspace
        .join("target")
        .join(FIRMWARE_TARGET)
        .join(profile_dir)
        .join("libpvmfw.a");
    if !rust_a.exists() {
        bail!("missing Rust staticlib at {}", rust_a.display());
    }
    let elf = workspace.join("target/pvmfw.elf");
    let mut link = Command::new(clang_for_link());
    link.args([
        "--target=aarch64-none-elf",
        "-march=armv8-a",
        "-static",
        "-nostdlib",
        "-fuse-ld=lld",
        "-Wl,--no-eh-frame-hdr",
        "-Wl,-z,common-page-size=0x1000",
        "-Wl,-z,max-page-size=0x1000",
        "-Wl,--gc-sections",
    ])
    .arg("-Wl,-T")
    .arg(workspace.join("crates/pvmfw/asm/aarch64/image.ld"))
    .arg("-Wl,-T")
    .arg(workspace.join("crates/vmbase/sections.ld"))
    .args(&asm_objs)
    .arg("-Wl,--whole-archive");
    for a in &c_archives {
        link.arg(a);
    }
    link.arg("-Wl,--no-whole-archive")
        .arg(&rust_a)
        .arg("-o")
        .arg(&elf);
    if !link.status().context("clang link spawn")?.success() {
        bail!("link failed");
    }

    // 5. Strip ELF -> raw binary.
    println!("\n[xtask 5/5] objcopy -> pvmfw.bin");
    let bin = workspace.join("target/pvmfw.bin");
    let objcopy = locate_objcopy().context("llvm-objcopy not found")?;
    if !Command::new(&objcopy)
        .args(["-O", "binary"])
        .arg(&elf)
        .arg(&bin)
        .status()
        .context("llvm-objcopy spawn")?
        .success()
    {
        bail!("llvm-objcopy failed");
    }

    let size = fs::metadata(&bin).map(|m| m.len()).unwrap_or(0);
    println!("\n[xtask] done: {} ({size} bytes)", bin.display());
    Ok(())
}

fn clang_for_link() -> std::ffi::OsString {
    std::env::var_os("PVMFW_CLANG").unwrap_or_else(|| "clang".into())
}

/// Find llvm-objcopy on $PATH, falling back to the same bin dir as PVMFW_CLANG
/// (since the AOSP clang prebuilt ships llvm-objcopy alongside `clang`).
fn locate_objcopy() -> Option<PathBuf> {
    if let Ok(p) = which::which("llvm-objcopy") {
        return Some(p);
    }
    if let Some(clang) = std::env::var_os("PVMFW_CLANG") {
        let p = PathBuf::from(clang);
        if let Some(bin_dir) = p.parent() {
            let candidate = bin_dir.join("llvm-objcopy");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn aosp_isystems(workspace: &Path) -> Vec<std::ffi::OsString> {
    let hdr = workspace.join("third_party/aosp-headers");
    let mut v = Vec::new();
    for p in [
        hdr.join("bionic-libc-include"),
        hdr.join("bionic-libc-kernel/uapi/asm-arm64"),
        hdr.join("bionic-libc-kernel/uapi"),
        hdr.join("bionic-libc-kernel/android/uapi"),
        hdr.join("bionic-extra"),
    ] {
        v.push("-isystem".into());
        v.push(p.into_os_string());
    }
    v
}

fn workspace_root() -> Result<PathBuf> {
    // Walk up from CARGO_MANIFEST_DIR (xtask/) to the workspace root.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    Ok(manifest.parent().context("xtask has no parent dir")?.to_path_buf())
}

#[allow(dead_code)]
fn run(cmd: &mut Command) -> Result<()> {
    let pretty = format!("{cmd:?}");
    let status = cmd.status().with_context(|| format!("failed to spawn {pretty}"))?;
    if !status.success() {
        bail!("command failed ({status}): {pretty}");
    }
    Ok(())
}

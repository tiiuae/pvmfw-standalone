# SPDX-License-Identifier: Apache-2.0
{
  lib,
  stdenv,
  writeShellScriptBin,
  fetchgit,
  rustPlatform,
  rustToolchain,
  llvmPackages,
  dtc,
  python3,
  openssl,
  avbPublicKey ? null,
  features ? [ ],
}:
let
  thirdParty = {
    avb = fetchgit {
      url = "https://android.googlesource.com/platform/external/avb";
      rev = "a06971682bd7a1ee8048a57fc0a0df04353cf66b";
      hash = "sha256-8UBBpFWBOlQpqAiyhtt6BynYzZejz5l4xsCokPnsxVs=";
      fetchSubmodules = false;
    };
    boringssl = fetchgit {
      url = "https://boringssl.googlesource.com/boringssl";
      rev = "d589045a772678d5ca131f4c8087d001b9258380";
      hash = "sha256-7fW0OmOj+Hduq5YCc5xpcfICpC8qAc/05/UMgZ70jhM=";
      fetchSubmodules = false;
    };
    dtc = fetchgit {
      url = "https://git.kernel.org/pub/scm/utils/dtc/dtc.git";
      rev = "039a99414e778332d8f9c04cbd3072e1dcc62798";
      hash = "sha256-FMh3VvlY3fUK8fbd0M+aCmlUrmG9YegiOOQ7MOByffc=";
      fetchSubmodules = false;
    };
    open-dice = fetchgit {
      url = "https://pigweed.googlesource.com/open-dice";
      rev = "d1346f629cd2060e47ddf491a053833c4cda3d20";
      hash = "sha256-7X7QRAcgWBGVWjUNgn4lDmZzDDw1berK1z0EM3bLti4=";
      fetchSubmodules = false;
    };
  };
  clangMajor = lib.versions.major llvmPackages.release_version;
  clangResourceDir = "${lib.getLib llvmPackages.libclang}/lib/clang/${clangMajor}";
  clang = writeShellScriptBin "clang" ''
    map=(-ffile-prefix-map=${clangResourceDir}=/clang)
    if [ -n "''${NIX_BUILD_TOP:-}" ]; then
      map+=("-ffile-prefix-map=$NIX_BUILD_TOP=/build")
    fi
    exec ${llvmPackages.clang-unwrapped}/bin/clang \
      -resource-dir ${clangResourceDir} "''${map[@]}" "$@"
  '';
  keyInStore =
    builtins.isPath avbPublicKey
    || lib.isDerivation avbPublicKey
    || lib.hasPrefix builtins.storeDir (toString avbPublicKey);
in
assert lib.assertMsg (lib.versionAtLeast clangMajor "20") "pvmfw needs clang 20 or newer";
assert lib.assertMsg (
  avbPublicKey == null || keyInStore
) "pvmfw: avbPublicKey must be a path or a store path, not a plain string";
assert lib.assertMsg (
  !(builtins.isPath avbPublicKey && lib.hasInfix "PRIVATE KEY" (builtins.readFile avbPublicKey))
) "pvmfw: avbPublicKey is a private key, pass the public half";
stdenv.mkDerivation {
  pname = "pvmfw";
  inherit ((lib.importTOML ./Cargo.toml).workspace.package) version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset =
      lib.fileset.difference
        (lib.fileset.unions [
          ./.cargo
          ./Cargo.lock
          ./Cargo.toml
          ./crates
          ./rust-toolchain.toml
          ./third_party
          ./xtask
        ])
        (
          lib.fileset.unions (
            [ (lib.fileset.fileFilter (f: f.hasExt "md") ./.) ]
            ++ map (name: lib.fileset.maybeMissing (./third_party + "/${name}")) (lib.attrNames thirdParty)
          )
        );
  };

  outputs = [
    "out"
    "elf"
  ];

  strictDeps = true;
  allowedReferences = [ ];

  postUnpack = lib.concatStrings (
    lib.mapAttrsToList (name: src: ''
      rm -rf $sourceRoot/third_party/${name}
      ln -s ${src} $sourceRoot/third_party/${name}
    '') thirdParty
  );

  cargoDeps = rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };

  nativeBuildInputs = [
    rustPlatform.cargoSetupHook
    rustToolchain
    clang
    llvmPackages.lld
    llvmPackages.llvm
    dtc
    python3
    openssl
  ];

  env = {
    LIBCLANG_PATH = "${lib.getLib llvmPackages.libclang}/lib";
  }
  // lib.optionalAttrs (avbPublicKey != null) {
    PVMFW_AVB_KEY = "${avbPublicKey}";
  };

  buildPhase = ''
    runHook preBuild
    export HOME=$TMPDIR
    if [ -n "''${PVMFW_AVB_KEY:-}" ] && grep -q "PRIVATE KEY" "$PVMFW_AVB_KEY"; then
      echo "pvmfw: avbPublicKey is a private key, pass the public half" >&2
      exit 1
    fi
    cat >> .cargo/config.toml <<EOF

    [target.'cfg(all())']
    rustflags = [
      "--remap-path-prefix=${rustToolchain}=/rust",
      "--remap-path-prefix=$NIX_BUILD_TOP=/build",
    ]
    EOF
    cargo xtask build --release ${
      lib.optionalString (
        features != [ ]
      ) "--features ${lib.escapeShellArg (lib.concatStringsSep "," features)}"
    }
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    install -Dm444 -t $out target/pvmfw.bin
    install -Dm444 -t $elf target/pvmfw.elf
    runHook postInstall
  '';

  dontFixup = true;

  meta = {
    description = "Protected-VM firmware from the Android Virtualization Framework, built outside AOSP";
    homepage = "https://github.com/tiiuae/pvmfw-standalone";
    license = lib.licenses.asl20;
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}

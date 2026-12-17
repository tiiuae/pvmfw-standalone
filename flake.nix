# SPDX-License-Identifier: Apache-2.0
{
  description = "Standalone build of pvmfw, the pKVM protected-VM firmware";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      eachSystem = nixpkgs.lib.genAttrs systems;
      pkgsFor = system: import nixpkgs { inherit system; };
      mkPackage =
        pkgs:
        let
          build = pkgs.pkgsBuildBuild;
          rustToolchain =
            (rust-overlay.lib.mkRustBin { } build).fromRustupToolchainFile
              ./rust-toolchain.toml;
        in
        build.callPackage ./package.nix {
          inherit rustToolchain;
          rustPlatform = build.makeRustPlatform {
            cargo = rustToolchain;
            rustc = rustToolchain;
          };
        };
    in
    {
      lib.mkPackage = { pkgs }: mkPackage pkgs;
      overlays.default = final: _prev: { pvmfw = mkPackage final; };
      packages = eachSystem (
        system:
        let
          package = mkPackage (pkgsFor system);
        in
        {
          default = package;
          pvmfw = package;
        }
      );
      checks = eachSystem (system: {
        inherit (self.packages.${system}) pvmfw;
      });
      devShells = eachSystem (
        system:
        let
          pkgs = pkgsFor system;
          package = self.packages.${system}.pvmfw;
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ package ];
            inherit (package) LIBCLANG_PATH;
          };
        }
      );
    };
}

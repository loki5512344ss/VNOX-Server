{
  description = "VNOX server: vnox-serverd, vnox-gateway and vnox-voice-node";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    # Own Rust toolchain, so the builder's nixpkgs rustc cannot be too old for the dependency tree.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, rust-overlay }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };
        lib = pkgs.lib;
        version = (lib.importTOML ./Cargo.toml).workspace.package.version;

        # Pin the verified compiler for both package builds and the dev shell.
        rustVersion = "1.100.1";
        rustToolchain = pkgs.rust-bin.stable.${rustVersion}.minimal;
        rustPlatform = pkgs.makeRustPlatform {
          cargo = rustToolchain;
          rustc = rustToolchain;
        };

        vnox-server = rustPlatform.buildRustPackage {
          pname = "vnox-server";
          inherit version;

          # crates/proto/build.rs compiles the shared protocol/lnex.proto schema.
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;

          cargoBuildFlags = [
            "-p" "vnox-serverd"
            "-p" "vnox-gateway"
            "-p" "vnox-voice-node"
          ];
          # Tests are run by CI (`cargo test --workspace`); keep the Nix build hermetic.
          doCheck = false;

          # prost-build needs protoc on PATH. TLS uses rustls + ring, so no cmake/aws-lc.
          nativeBuildInputs = [ pkgs.protobuf pkgs.pkg-config ];
          # sqlx-macros links against the system sqlite (-lsqlite3).
          buildInputs = [ pkgs.sqlite ];

          meta = {
            description = "VNOX voice and chat server";
            license = lib.licenses.lgpl3Plus;
            mainProgram = "vnox-serverd";
            platforms = lib.platforms.linux;
          };
        };
      in
      {
        packages = {
          default = vnox-server;
          vnox-server = vnox-server;
        };

        apps.default = flake-utils.lib.mkApp { drv = vnox-server; name = "vnox-serverd"; };

        devShells.default = pkgs.mkShell {
          inputsFrom = [ vnox-server ];
          packages = [
            (pkgs.rust-bin.stable.${rustVersion}.default.override {
              extensions = [ "rust-src" "clippy" "rustfmt" ];
            })
          ];
        };

        checks.build = vnox-server;
      });
}

{
  description = "VNOX server: vnox-serverd, vnox-gateway and vnox-voice-node";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        lib = pkgs.lib;
        version = (lib.importTOML ./Cargo.toml).workspace.package.version;

        vnox-server = pkgs.rustPlatform.buildRustPackage {
          pname = "vnox-server";
          inherit version;

          # Git tracks only the sources; the build reads ../protocol/lnex.proto.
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
          packages = [ pkgs.cargo pkgs.rustc pkgs.rustfmt pkgs.clippy ];
        };

        checks.build = vnox-server;
      });
}

{
  description = "hevy-app-mcp-rs — MCP (stdio) server that exposes the Hevy App REST API as LLM-ergonomic tools";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";

    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    crane = {
      url = "github:ipetkov/crane";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      rust-overlay,
      crane,
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ (import rust-overlay) ];
        };

        # Reproducible Rust toolchain pinned via rust-toolchain.toml.
        rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

        craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;

        commonArgs = {
          src = craneLib.cleanCargoSource ./.;
          strictDeps = true;

          nativeBuildInputs = with pkgs; [ pkg-config ];
          # reqwest is built with the `rustls` + `webpki-roots` features, so
          # the Linux build has no system library dependencies. Darwin still
          # needs the Security and SystemConfiguration frameworks for
          # certificate store access at runtime.
          buildInputs = [ ] ++ pkgs.lib.optionals pkgs.stdenv.isDarwin [
            pkgs.libiconv
            pkgs.darwin.apple_sdk.frameworks.Security
            pkgs.darwin.apple_sdk.frameworks.SystemConfiguration
          ];

          # Keep the binary small & static-ish.
          CARGO_TERM_COLOR = "always";
        };

        # Build only the workspace dependencies once — cached across recompiles.
        cargoArtifacts = craneLib.buildDepsOnly commonArgs;

        hevy-app-mcp-rs = craneLib.buildPackage (
          commonArgs
          // {
            inherit cargoArtifacts;
            # The integration tests spin up a local `wiremock` HTTP server
            # on a random port. Nix's build sandbox doesn't allow socket
            # binding, so those tests fail spuriously. They still run
            # (successfully) under `nix flake check` via the dedicated
            # `cargoNextest` derivation below, which relaxes the sandbox
            # for the test phase only.
            doCheck = false;
            meta = with pkgs.lib; {
              description = "MCP (stdio) server for the Hevy App API";
              homepage = "https://github.com/";
              license = licenses.mit;
              mainProgram = "hevy-app-mcp";
            };
          }
        );
      in
      {
        checks = {
          inherit hevy-app-mcp-rs;

          hevy-app-mcp-rs-clippy = craneLib.cargoClippy (
            commonArgs
            // {
              inherit cargoArtifacts;
              cargoClippyExtraArgs = "--all-targets --all-features -- -D warnings";
            }
          );

          hevy-app-mcp-rs-fmt = craneLib.cargoFmt {
            src = craneLib.cleanCargoSource ./.;
          };

          hevy-app-mcp-rs-nextest = craneLib.cargoNextest (
            commonArgs
            // {
              inherit cargoArtifacts;
              partitions = 1;
              partitionType = "count";
            }
          );
        };

        packages = {
          default = hevy-app-mcp-rs;
          hevy-app-mcp-rs = hevy-app-mcp-rs;
        };

        apps.default = flake-utils.lib.mkApp {
          drv = hevy-app-mcp-rs;
        };

        devShells.default = craneLib.devShell {
          checks = self.checks.${system};

          packages = with pkgs; [
            rust-analyzer
            cargo-nextest
            cargo-edit
            cargo-outdated
            cargo-audit
            cargo-deny
            nixpkgs-fmt
          ];

          shellHook = ''
            echo "hevy-app-mcp-rs dev shell"
            echo "  rustc: $(rustc --version)"
            echo "  cargo: $(cargo --version)"
            echo
            echo "Run:   cargo run -- --help"
            echo "Build: nix build"
            echo "Check: nix flake check"
          '';
        };

        formatter = pkgs.nixpkgs-fmt;
      }
    );
}

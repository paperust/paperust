{
  description = "PapyriX firmware port to Rust: host dev shell (PC build, tests, simulator, C++ oracles, USB flashing)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "aarch64-darwin" "x86_64-darwin" "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            # Rust for host crates and the simulator. Firmware is built in Docker (see justfile).
            cargo rustc clippy rustfmt rust-analyzer cargo-nextest
            just
            # C++ oracles from papyrix-reader (make test, reader-test, screens)
            cmake gnumake pkg-config expat coreutils
            (python3.withPackages (ps: [ ps.pillow ]))
            # Device access from the host: Docker on macOS cannot pass USB through.
            esptool espflash
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });
    };
}

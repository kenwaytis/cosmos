{ pkgs ? import <nixpkgs> { }, desktop ? true }:

let
  inherit (pkgs) lib;
  # gpui-pre 0.3.16 uses std::mem::DropGuard, stable since Rust 1.100.
  # Keep the caller's native libraries and use its compiler whenever possible.
  desktopRust = pkgs.rustPackages_1_100 or (import (builtins.fetchTarball {
    url = "https://releases.nixos.org/nixos/unstable/nixos-27.05pre1143173.0e38b80e8995/nixexprs.tar.xz";
    sha256 = "1lhmlb3w0xlfdh9wjah217xcsmf553x7zgm93sqz5sqjib4idkad";
  }) { inherit (pkgs.stdenv.hostPlatform) system; }).rustPackages_1_100;
  rustPlatform =
    if !desktop || lib.versionAtLeast pkgs.rustc.version "1.100" then pkgs.rustPlatform
    else pkgs.makeRustPlatform { inherit (desktopRust) rustc cargo; };
  manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package;
  # GPUI/wgpu also load libraries at runtime, outside the linker's dependency scan.
  graphics = with pkgs; [
    fontconfig freetype libxkbcommon wayland vulkan-loader libGL
    libx11 libxcb libxcursor libxi libxrandr
  ];
in
rustPlatform.buildRustPackage {
  pname = manifest.name;
  inherit (manifest) version;
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml ./Cargo.lock ./build.rs ./config.example.toml ./src ./assets ./vendor
      ./tests/bootstrap.rs
    ];
  };
  cargoLock.lockFile = ./Cargo.lock;
  buildNoDefaultFeatures = !desktop;
  checkNoDefaultFeatures = !desktop;
  cargoTestFlags = [ "--test" "bootstrap" ];
  checkFlags = [ "nixos_without_login_path" ];

  nativeBuildInputs = lib.optionals desktop (with pkgs; [
    pkg-config cmake clang rustPlatform.bindgenHook patchelf
  ]);
  buildInputs = lib.optionals desktop (graphics ++ (with pkgs; [
    alsa-lib openssl zstd
  ]));
  # Keep both executable names adjacent: Cosmos locates its sibling via current_exe.
  # Add dlopen paths after fixup so automatic RPATH shrinking doesn't remove them.
  postFixup = lib.optionalString desktop ''
    patchelf --add-rpath ${lib.makeLibraryPath graphics} "$out/bin/cosmos-desktop"
  '';

  meta = {
    inherit (manifest) description;
    license = lib.licenses.asl20;
    mainProgram = "cosmos";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
  };
}

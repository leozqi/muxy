{ lib, rustPlatform, pkg-config, zig_0_17, ghostty, src }:

rustPlatform.buildRustPackage {
  pname = "muxy-server";
  version = "2.0.0-beta-0";
  inherit src;
  cargoLock = {
    lockFile = src + "/Cargo.lock";
    outputHashes."polybrowser-0.1.0" = "sha256-IaetbPSILN4tDwiCDWgg/Dbywf5PB2jCubhhig7Rn2U=";
  };
  cargoBuildFlags = [ "-p" "muxy-server" "-p" "muxy-cli" ];
  cargoTestFlags = [ "-p" "muxy-server" "-p" "muxy-cli" ];
  nativeBuildInputs = [ pkg-config zig_0_17 ];
  postPatch = ''
    substituteInPlace vendor/libghostty-vt-sys/build.rs \
      --replace-fail '.arg("--system")' \
        '.args(["-fno-sys=zlib", "-fno-sys=libpng"]).arg("--system")'
  '';
  env = {
    GHOSTTY_SOURCE_DIR = ghostty.src;
    GHOSTTY_ZIG_SYSTEM_DIR = ghostty.deps;
  };
  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    test -x "$out/bin/muxy-server"
    "$out/bin/muxy" --version
    runHook postInstallCheck
  '';
  meta = {
    mainProgram = "muxy";
    platforms = lib.platforms.linux;
  };
}

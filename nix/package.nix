{ lib, rustPlatform, pkg-config, gitMinimal, zig_0_17, ghostty, busybox, src }:

rustPlatform.buildRustPackage {
  pname = "muxy-server";
  version = "2.0.0-beta-0";
  inherit src;
  cargoLock = {
    lockFile = src + "/Cargo.lock";
  };
  cargoBuildFlags = [ "-p" "muxy-server" "-p" "muxy-cli" ];
  doCheck = true;
  cargoCheckType = "debug";
  cargoTestFlags = [ "-p" "muxy-server" "-p" "muxy-cli" ];
  nativeBuildInputs = [ pkg-config gitMinimal zig_0_17 ];
  # Cargo invokes Zig from the Ghostty source directory.
  dontUseZigConfigure = true;
  dontUseZigBuild = true;
  dontUseZigCheck = true;
  dontUseZigInstall = true;
  postPatch = ''
    substituteInPlace vendor/libghostty-vt-sys/build.rs \
      --replace-fail '.arg("--system")' \
        '.args(["-fno-sys=zlib", "-fno-sys=libpng"]).arg("--system")'
  '';
  preBuild = ''
    export ZIG_GLOBAL_CACHE_DIR="$TMPDIR/zig-global-cache"
    mkdir -p "$ZIG_GLOBAL_CACHE_DIR"
  '';
  preCheck = ''
    # The catalog tests require an existing home directory.
    export HOME="$(mktemp -d "$TMPDIR/muxy-test-home.XXXXXXXX")"
    export MUXY_TEST_BUSYBOX_BIN=${busybox}/bin
  '';
  env = {
    CARGO_INCREMENTAL = "0";
    CARGO_PROFILE_TEST_DEBUG = "0";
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

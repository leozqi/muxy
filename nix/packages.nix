{
  pkgs,
  src,
  craneLib,
}:
let
  inherit (pkgs) lib callPackage;
  buildSource =
    desktopTests:
    lib.cleanSourceWith {
      inherit src;
      name = "muxy-source";
      filter =
        path: _:
        let
          relative = lib.removePrefix (toString src + "/") (toString path);
        in
        relative != ".tangled"
        && relative != ".github"
        # Only the desktop check compiles these app-model tests.
        && (desktopTests || relative != "crates/muxy-app/src/model/tests");
    };
  cargoVendorDir = craneLib.vendorCargoDeps { inherit src; };
  patchedCrates = builtins.path {
    path = src + "/vendor";
    name = "muxy-patched-crates";
  };
  dummySrc = craneLib.mkDummySrc {
    inherit src;
    # Registry crates call into local patches such as xim-ctext and gpui.
    extraDummyScript = ''
      mv "$out/vendor" "$TMPDIR/muxy-dummy-vendor"
      cp -R ${patchedCrates} "$out/vendor"
    '';
  };
  cli =
    (callPackage ./package.nix {
      inherit src;
      component = "cli";
    }).args;
  server = (callPackage ./package.nix { inherit src; }).args;
  uiInputs = (callPackage ./ui-inputs.nix { }).args;
  uiCommon =
    server
    // uiInputs
    // {
      nativeBuildInputs = server.nativeBuildInputs ++ uiInputs.nativeBuildInputs;
    };
  desktop = (callPackage ./desktop.nix { common = uiCommon; }).args;
  libraries = (callPackage ./libraries.nix { common = uiCommon; }).args;

  cargoArgs =
    args:
    (removeAttrs args [
      "cargoBuildFlags"
      "cargoTestFlags"
    ])
    // {
      inherit cargoVendorDir;
      cargoBuildExtraArgs = lib.escapeShellArgs args.cargoBuildFlags;
      cargoTestExtraArgs = lib.escapeShellArgs args.cargoTestFlags;
      # Keep debug-profile tests separate from the release binaries.
      cargoTestCommand = "cargo test";
    };

  deps =
    args:
    craneLib.buildDepsOnly (
      (removeAttrs (cargoArgs args) [ "src" ])
      // {
        inherit dummySrc;
        # Apply the Ghostty patch to the preserved vendored sources, but omit test-only patches.
        postPatch = server.postPatch;
        preCheck = "";
        postInstall = "";
        desktopItems = [ ];
        doInstallCheck = false;
          # The dummy manifests can change Cargo's lockfile resolution. Only use vendored sources.
        cargoExtraArgs = "--offline";
        buildPhaseCargoCommand = "cargoWithProfile build --offline ${lib.escapeShellArgs args.cargoBuildFlags}";
        cargoTestExtraArgs = lib.escapeShellArgs (args.cargoTestFlags ++ [ "--no-run" ]);
        installPhase = "prepareAndInstallCargoArtifactsDir";
      }
    );

  app =
    args: cargoArtifacts:
    craneLib.buildPackage (
      (cargoArgs args)
      // {
        inherit cargoArtifacts;
        src = buildSource (args.pname == "muxy-desktop");
      }
    );
in
rec {
  muxy-cli-deps = deps cli;
  muxy-server-deps = deps server;
  muxy-desktop-deps = deps desktop;
  muxy-libraries = craneLib.mkCargoDerivation (
    (removeAttrs libraries [
      "cargoBuildFlags"
      "cargoTestFlags"
    ])
    // {
      inherit cargoVendorDir;
      src = buildSource false;
      cargoArtifacts = deps libraries;
      buildPhaseCargoCommand = "cargoWithProfile build --locked ${lib.escapeShellArgs libraries.cargoBuildFlags}";
      checkPhaseCargoCommand = "cargo test --locked ${lib.escapeShellArgs libraries.cargoTestFlags}";
    }
  );
  muxy-cli = app cli muxy-cli-deps;
  muxy-server = app server muxy-server-deps;
  muxy-desktop = app desktop muxy-desktop-deps;
  default = muxy-server;
}

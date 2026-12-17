{
  lib,
  common,
  busybox,
}:
let
  crates = [
    "app-core"
    "client"
    "core"
    "protocol"
    "terminal"
    "ui"
  ];
  flags = lib.concatMap (crate: [
    "-p"
    "muxy-${crate}"
  ]) crates;
  archives = map (crate: "libmuxy_${builtins.replaceStrings [ "-" ] [ "_" ] crate}.rlib") crates;
in
{
  args = common // {
    pname = "muxy-libraries";
    cargoBuildFlags = flags ++ [ "--lib" ];
    cargoTestFlags = flags;
    postPatch = common.postPatch + ''
      for fixture in \
        crates/muxy-app-core/tests/integration/backup.rs \
        crates/muxy-client/src/ssh/config.rs \
        crates/muxy-core/src/process/tests.rs \
        crates/muxy-terminal/tests/integration/pty_hang_up.rs; do
        substituteInPlace "$fixture" --replace-fail /bin/sh ${busybox}/bin/sh
      done
      substituteInPlace crates/muxy-terminal/tests/integration/pty_env.rs \
        --replace-fail /usr/bin/env ${busybox}/bin/env
    '';
    # Install only the workspace archives, not Cargo's intermediate build tree.
    installPhaseCommand = ''
      mkdir -p "$out/lib"
      for archive in ${lib.escapeShellArgs archives}; do
        path=$(find "$CARGO_TARGET_DIR" -type f -path "*/release/$archive" -print -quit)
        test -n "$path"
        install -m644 "$path" "$out/lib/$archive"
      done
    '';
    doInstallCheck = false;
    meta = builtins.removeAttrs common.meta [ "mainProgram" ];
  };
}

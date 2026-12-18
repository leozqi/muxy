{
  lib,
  common,
  makeBinaryWrapper,
  makeDesktopItem,
  copyDesktopItems,
  vulkan-loader,
  wayland,
  libxkbcommon,
  fontconfig,
  openssh,
  xdg-utils,
}:
{
  args = common // {
    pname = "muxy-desktop";
    cargoBuildFlags = [
      "-p"
      "muxy-server"
      "-p"
      "muxy-cli"
      "-p"
      "muxy-app"
    ];
    cargoTestFlags = [
      "-p"
      "muxy-app"
    ];
    nativeBuildInputs = common.nativeBuildInputs ++ [
      makeBinaryWrapper
      copyDesktopItems
    ];
    preCheck = common.preCheck + ''
      export PATH="${lib.makeBinPath [ openssh ]}:$PATH"
    '';
    desktopItems = [
      (makeDesktopItem {
        name = "com.muxy-beta.app";
        desktopName = "Muxy Beta";
        exec = "muxy-app %U";
        icon = "com.muxy-beta.app";
        categories = [ "Development" ];
      })
    ];
    postInstall = ''
      install -Dm644 packaging/macos/AppIconBeta.png \
        "$out/share/icons/hicolor/512x512/apps/com.muxy-beta.app.png"
      wrapProgram "$out/bin/muxy-app" \
        --prefix LD_LIBRARY_PATH : ${
          lib.makeLibraryPath [
            vulkan-loader
            wayland
            libxkbcommon
          ]
        } \
        --suffix PATH : ${
          lib.makeBinPath [
            fontconfig
            openssh
            xdg-utils
          ]
        }
    '';
    installCheckPhase = ''
      runHook preInstallCheck
      test -x "$out/bin/muxy-app"
      test -x "$out/bin/muxy-server"
      "$out/bin/muxy" --version
      runHook postInstallCheck
    '';
    meta = common.meta // {
      mainProgram = "muxy-app";
    };
  };
}

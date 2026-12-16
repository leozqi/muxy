{
  lib,
  headless,
  rustPlatform,
  cmake,
  makeBinaryWrapper,
  makeDesktopItem,
  copyDesktopItems,
  fontconfig,
  freetype,
  libxkbcommon,
  libxcb,
  wayland,
  vulkan-loader,
  openssl,
  webkitgtk_4_1,
  openssh,
  xdg-utils,
}:

headless.overrideAttrs (previous: {
  pname = "muxy-desktop";
  dontUseCmakeConfigure = true;
  cargoBuildFlags = previous.cargoBuildFlags ++ [ "-p" "muxy-app" ];
  cargoTestFlags = [ "-p" "muxy-app" ];
  nativeBuildInputs = previous.nativeBuildInputs ++ [
    cmake
    rustPlatform.bindgenHook
    makeBinaryWrapper
    copyDesktopItems
  ];
  buildInputs = (previous.buildInputs or [ ]) ++ [
    fontconfig
    freetype
    libxkbcommon
    libxcb
    wayland
    vulkan-loader
    openssl
  ];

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
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ webkitgtk_4_1 vulkan-loader wayland libxkbcommon ]} \
      --suffix PATH : ${lib.makeBinPath [ fontconfig openssh xdg-utils ]}
  '';

  installCheckPhase = ''
    runHook preInstallCheck
    test -x "$out/bin/muxy-app"
    test -x "$out/bin/muxy-server"
    "$out/bin/muxy" --version
    runHook postInstallCheck
  '';

  meta = previous.meta // { mainProgram = "muxy-app"; };
})

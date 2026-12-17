{
  rustPlatform,
  cmake,
  fontconfig,
  freetype,
  libxkbcommon,
  libxcb,
  wayland,
  vulkan-loader,
  openssl,
}:
{
  args = {
    dontUseCmakeConfigure = true;
    nativeBuildInputs = [
      cmake
      rustPlatform.bindgenHook
    ];
    buildInputs = [
      fontconfig
      freetype
      libxkbcommon
      libxcb
      wayland
      vulkan-loader
      openssl
    ];
  };
}

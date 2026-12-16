{
  description = "Muxy headless SSH server";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
    in {
      packages = nixpkgs.lib.genAttrs systems (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in rec {
          muxy-server = pkgs.callPackage ./nix/package.nix { src = self; };
          muxy-desktop = pkgs.callPackage ./nix/desktop.nix { headless = muxy-server; };
          default = muxy-server;
        });
    };
}

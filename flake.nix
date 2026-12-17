{
  description = "Muxy CLI, SSH server, and Linux desktop";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.crane.url = "github:ipetkov/crane";

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      packages = forSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        import ./nix/packages.nix {
          inherit pkgs;
          src = self;
          craneLib = crane.mkLib pkgs;
        }
      );
      devShells = forSystems (system: {
        ci = nixpkgs.legacyPackages.${system}.mkShellNoCC {
          packages = [ nixpkgs.legacyPackages.${system}.nix-fast-build ];
        };
      });
      checks = forSystems (system: {
        inherit (self.packages.${system})
          muxy-cli
          muxy-server
          muxy-desktop
          muxy-libraries
          ;
      });
    };
}

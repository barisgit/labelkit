{
  description = "labelkit CLI from verified GitHub release assets";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = { nixpkgs, ... }:
    let
      version = "0.2.0";
      assets = {
        aarch64-darwin = {
          target = "aarch64-apple-darwin";
          hash = "sha256-fShYt1UUcYlx5Tk0y90C7uHCwfZ9JOMZEWbrD9i6QDg=";
        };
        aarch64-linux = {
          target = "aarch64-unknown-linux-gnu";
          hash = "sha256-VlcN467WmpcH5Zfyw/jOEXRx4WL4x+uaSB4ZgGTQ86g=";
        };
        x86_64-linux = {
          target = "x86_64-unknown-linux-gnu";
          hash = "sha256-gpqVf2Q5tPdEZQV2Frpb+imj5ghwkMzpQIBxOgO7CQY=";
        };
      };
    in {
      packages = builtins.mapAttrs (system: asset:
        let pkgs = nixpkgs.legacyPackages.${system}; in rec {
          default = labelkit;
          labelkit = pkgs.stdenvNoCC.mkDerivation {
            pname = "labelkit";
            inherit version;
            src = pkgs.fetchurl {
              url = "https://github.com/barisgit/labelkit/releases/download/v${version}/labelkit-${asset.target}";
              inherit (asset) hash;
            };
            dontUnpack = true;
            nativeBuildInputs = pkgs.lib.optional pkgs.stdenv.hostPlatform.isLinux pkgs.autoPatchelfHook;
            installPhase = ''
              install -Dm755 "$src" "$out/bin/labelkit"
            '';
            doInstallCheck = true;
            installCheckPhase = ''
              test "$("$out/bin/labelkit" --version)" = "labelkit ${version}"
              "$out/bin/labelkit" --json models > /dev/null
            '';
            meta = {
              mainProgram = "labelkit";
              license = with pkgs.lib.licenses; [ mit asl20 ];
              platforms = builtins.attrNames assets;
            };
          };
        }) assets;
    };
}

{
  description = "labelkit CLI from verified GitHub release assets";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = { nixpkgs, ... }:
    let
      version = "0.4.0";
      assets = {
        aarch64-darwin = {
          target = "aarch64-apple-darwin";
          hash = "sha256-oOSwzXlbp+3ZZwLKhH1WLe9ri0mXmNJzVhWBLSJwDXM=";
        };
        aarch64-linux = {
          target = "aarch64-unknown-linux-gnu";
          hash = "sha256-xhffsoSVeThO/FPz2WputuLD7hU7/633wMUFR7n/Chw=";
        };
        x86_64-linux = {
          target = "x86_64-unknown-linux-gnu";
          hash = "sha256-v9wzNBYUDIMBO6otpKrrdN9UhAMYtRBXfWXBOv618qc=";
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
            notices = pkgs.fetchurl {
              url = "https://github.com/barisgit/labelkit/releases/download/v${version}/NOTICES.txt";
              hash = "sha256-txjdnVL0/cKlkF3whdGSnOjaeqIp+GvNUtQ4h/v0HXI=";
            };
            dontUnpack = true;
            nativeBuildInputs = pkgs.lib.optional pkgs.stdenv.hostPlatform.isLinux pkgs.autoPatchelfHook;
            installPhase = ''
              install -Dm755 "$src" "$out/bin/labelkit"
              install -Dm644 "$notices" "$out/share/doc/labelkit/NOTICES.txt"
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

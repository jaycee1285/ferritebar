{
  # Migrated flake — consumes shared lib module from config-canary.
  #
  # To activate:
  #   cp flake.nix flake.nix.bak
  #   cp flake.nix.proposed flake.nix
  #   nix flake update config
  #   nix develop -c cargo build
  #
  # To revert:
  #   git checkout flake.nix
  #
  inputs = {
    config.url = "github:jaycee1285/config";
    nixpkgs.follows = "config/nixpkgs";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, config, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        lib = pkgs.lib;
        libs = config.lib.runtimeLibs pkgs;

        # ferritebar links the gtk4 base + its layer-shell extras.
        runtimeDeps = libs.gtk4 ++ libs.ferritebar-extra;

        barFonts = pkgs.symlinkJoin {
          name = "ferritebar-fonts";
          paths = [ pkgs.font-awesome pkgs.fira-sans ];
        };

        barFontconfig = pkgs.writeText "ferritebar-fonts.conf" ''
          <?xml version="1.0"?>
          <!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
          <fontconfig>
            <dir>${barFonts}/share/fonts</dir>
            <cachedir>/tmp/ferritebar-fontcache</cachedir>
            <rescan><int>0</int></rescan>
          </fontconfig>
        '';

        unwrapped = pkgs.rustPlatform.buildRustPackage {
          pname = "ferritebar-unwrapped";
          version = "0.1.0";
          src = ./.;
          cargoHash = "sha256-0vyEC/iHy6hPBg8N2BK3XEDyNMWr74BPETbiqrcH2eY=";

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = runtimeDeps;
        };
      in
      {
        # Optional flake output: lets runtime-libs-audit introspect what
        # this repo consumes without parsing flake.nix.
        libs.declared = {
          categories = [ "gtk4" "ferritebar-extra" ];
          local = [];
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            rustc cargo rust-analyzer clippy rustfmt pkg-config
          ];
          buildInputs = runtimeDeps;

          RUST_LOG = "ferritebar=debug";
          PKG_CONFIG_PATH = lib.makeSearchPathOutput "dev" "lib/pkgconfig" runtimeDeps;
          GSK_RENDERER = "cairo";
          GDK_DISABLE = "vulkan,gl,dmabuf,offload";
          GTK_A11Y = "none";
          NO_AT_BRIDGE = "1";
          GDK_BACKEND = "wayland";
          GTK_MEDIA = "none";
          GTK_CSD = "0";
          FONTCONFIG_FILE = barFontconfig;
        };

        packages.default = pkgs.symlinkJoin {
          name = "ferritebar";
          paths = [ unwrapped ];
          nativeBuildInputs = [ pkgs.makeWrapper ];
          postBuild = ''
            wrapProgram $out/bin/ferritebar \
              --set GSK_RENDERER cairo \
              --set GDK_DISABLE "vulkan,gl,dmabuf,offload" \
              --set GTK_A11Y none \
              --set NO_AT_BRIDGE 1 \
              --set GDK_BACKEND wayland \
              --set GTK_MEDIA none \
              --set GTK_CSD 0 \
              --unset GTK_IM_MODULE \
              --set FONTCONFIG_FILE ${barFontconfig}
          '';
        };
      });
}
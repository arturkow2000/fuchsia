{
  description = "Nix-based devcontainer for Fuchsia bring-up on Raspberry Pi 5";

  inputs = {
    flake-parts.url = "github:hercules-ci/flake-parts";
    nixpkgs.url = "github:NixOS/nixpkgs";
    nix-devcontainer = {
      url = "github:arturkow2000/nix-devcontainer";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      flake-parts,
      nixpkgs,
      nix-devcontainer,
      ...
    }@inputs:
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [ "x86_64-linux" ];
      perSystem =
        { system, ... }:
        let
          pkgs = import nixpkgs.outPath {
            localSystem = system;
            # For claude-code.
            config.allowUnfree = true;
            overlays = [ nix-devcontainer.overlays.nix-devcontainer ];
          };
          inherit (pkgs) lib;

          env = { };
          packages = with pkgs; [
            starpls # Starlark LSP, used by the VS Code Bazel plugin.
            git
            # GN/Ninja C++ compiles are prefixed with a bare `ccache` (resolved
            # via PATH) when the `use_ccache` GN arg is set. `fx set` enables it
            # automatically when $CCACHE_DIR is an existing directory.
            ccache

            # Raspberry Pi 5 HTTP netboot (boards/rpi5/netboot/deploy.sh):
            # mcopy fills boot.img, openssl signs it.
            mtools
            openssl
            # rpi-eeprom-config / rpi-eeprom-digest and the bootloader images,
            # for building the EEPROM update that holds the boot key.
            raspberrypi-eeprom

            # General dev tools.
            openssh
            ripgrep
            fd
            claude-code
            # For Claude (datasheet / PDF processing).
            poppler-utils
            pdfgrep
          ];
        in
        {
          devShells.default = pkgs.mkShellNoCC {
            inherit packages env;
          };
          packages.devcontainer =
            (pkgs.mkDevcontainer.override (old: {
              modules = (old.modules or [ ]) ++ [
                {
                  programs.nix-ld.libraries = with pkgs; [ zlib ];

                  # nix-ld falls back to compiled-in paths under
                  # /run/current-system when NIX_LD / NIX_LD_LIBRARY_PATH are
                  # unset. Bazel actions run with a scrubbed env and the
                  # container has no /run/current-system, so bake the /usr
                  # paths nix-devcontainer installs into the binary. Upstream
                  # only makes the loader default configurable
                  # (DEFAULT_NIX_LD_<target>), the library path is hardcoded.
                  programs.nix-ld.package = pkgs.nix-ld.overrideAttrs (old: {
                    postPatch = (old.postPatch or "") + ''
                      substituteInPlace src/main.rs \
                        --replace-fail '"/run/current-system/sw/share/nix-ld/lib/ld.so"' '"/usr/share/nix-ld/lib/ld.so"' \
                        --replace-fail 'b"/run/current-system/sw/share/nix-ld/lib"' 'b"/usr/share/nix-ld/lib"'
                    '';
                  });

                  # FHS-visible (/usr/bin): Bazel actions run with a default PATH
                  # and need python3; the VS Code Bazel plugin is pointed at
                  # these stable paths from devcontainer.json.
                  environment.systemPackages = [
                    # /bin/bash and /bin/sh (overrides nix-devcontainer's
                    # bashInteractive, which has lower priority). Nix's bash
                    # defaults PATH to /no-such-path when it is unset; the FHS
                    # build keeps bash's standard default. Needed by tools that
                    # run `#!/bin/bash` scripts with an empty environment, e.g.
                    # fuchsia.git's in-tree Bazel (`env -` actions running its
                    # prebuilt_python wrapper, which calls realpath/dirname).
                    # TODO: should upstream this fix?
                    pkgs.bashInteractiveFHS
                    pkgs.python3
                    pkgs.bazel-buildtools # buildifier, buildozer
                    pkgs.starpls
                  ];

                  # Load fx-env (fx on PATH, helpers, completions) in interactive
                  # shells. The checkout's location is only known at runtime:
                  # devcontainer.json passes it as $FUCHSIA_DIR.
                  programs.bash.interactiveShellInit = ''
                    if [[ -f "''${FUCHSIA_DIR:-}/scripts/fx-env.sh" ]]; then
                      source "$FUCHSIA_DIR/scripts/fx-env.sh"
                    fi
                  '';
                  # fx-env.sh only sets up completions for bash.
                  programs.zsh.interactiveShellInit = ''
                    if [[ -f "''${FUCHSIA_DIR:-}/scripts/fx-env.sh" ]]; then
                      source "$FUCHSIA_DIR/scripts/fx-env.sh"
                      fpath+=("$FUCHSIA_DIR/scripts/zsh-completion")
                      autoload -Uz _fx _jiri && compdef _fx fx && compdef _jiri jiri
                    fi
                  '';
                  programs.fish.interactiveShellInit = ''
                    if test -f "$FUCHSIA_DIR/scripts/fx-env.fish"
                      source "$FUCHSIA_DIR/scripts/fx-env.fish"
                    end
                  '';

                  # GPUs are passed through with CDI (see devcontainer.json),
                  # drivers come from the host (NVIDIA) or Mesa (AMD).
                  hardware.graphics.nvidia.enable = true;
                  hardware.graphics.mesa.enable = true;

                  # Workaround for nsjail.
                  system.extraSystemBuilderCmds = lib.optionalString pkgs.stdenv.hostPlatform.is64bit ''
                    ln -s /usr/lib64 $out/lib
                  '';
                }
              ];
            }))
              {
                name = "fuchsia-rpi5";
                inherit packages;
                env = env // {
                  # TODO: why this happens?
                  # Fix this in nix-devcontainer.
                  NIX_ENFORCE_PURITY = 0;
                };
                defaultShell = "fish";
                enabledShells = [
                  "nushell"
                  "fish"
                  "zsh"
                ];
                shellTheme = "starship";
              };
        };
    };
}

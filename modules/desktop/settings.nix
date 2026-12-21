{ config, lib, pkgs, isLive ? false, ... }:
{
  # Umbra Settings TUI + privileged backend, built from
  # modules/UmbraSettings/package.nix (also exposed as
  # `#packages.${system}.umbra-settings`). Override with
  # `umbra.settings.package = null;` to disable. The live image gets
  # neither the service nor the package: there is no mutable
  # /etc/umbra checkout to write settings into.
  options.umbra.settings.package = lib.mkOption {
    type = lib.types.nullOr lib.types.package;
    default = pkgs.callPackage ../UmbraSettings/package.nix { };
    description = "Umbra Settings package providing umbra-settings and umbra-settings-backend.";
  };

  config = lib.mkIf (!isLive && config.umbra.settings.package != null) (let
    pkg = config.umbra.settings.package;
  in {
    environment.systemPackages = [ pkg ];

    systemd.services.umbra-settings = {
      description = "UmbraOS constrained settings service";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      # This service runs nixos-rebuild itself when settings are applied.
      # Restarting it mid-apply would kill the rebuild (same rationale as
      # umbra-update); the new binary starts at next boot.
      restartIfChanged = false;
      path = [ pkgs.coreutils pkgs.git pkgs.nix pkgs.nixos-rebuild ];
      serviceConfig = {
        ExecStart = "${pkg}/bin/umbra-settings-backend";
        Restart = "on-failure";
        RuntimeDirectory = "umbra-settings";
        RuntimeDirectoryMode = "0755";
        StateDirectory = "umbra-settings";
        StateDirectoryMode = "0700";
        UMask = "0007";
      };
    };
  });
}

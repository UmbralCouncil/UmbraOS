{ pkgs, settings, ... }:
let
  packages = with pkgs; [
    # Add packages here, for example:
    # firefox
  ];
in
{
  home-manager.users.${settings.account.name}.home.packages = packages;
}

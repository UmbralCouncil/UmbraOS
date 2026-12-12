{ pkgs, lib, ... }: let
  localPackages = ../../modules/apps/user-installed.nix;
in {
  imports = [
    # Import any modules or take them out
    ../../modules/desktop/niri.nix
    ../../modules/apps/software.nix
    ../../modules/commands/software.nix
    ../../modules/commands/shell.nix
    ../../modules/virt/core.nix
    ../../modules/labs/images
  ] ++ lib.optional (builtins.pathExists localPackages) localPackages;
  # One line to change the kernel, comment out to use LTS
  # boot.kernelPackages = pkgs.linuxPackages_latest;
  boot.kernelParams = [ ];
  boot.blacklistedKernelModules = [ ];
}

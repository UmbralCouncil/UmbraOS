{ lib, pkgs, modulesPath, ... }:
let
  # Branded GRUB theme for the ISO boot menu. The pinned nixpkgs
  # iso-image module hardcodes GRUB for ISO9660 media (there is no
  # Limine ISO support at this rev), so the Umbra splash/logo boot
  # screen is delivered as a GRUB theme derived from nixos-grub2-theme:
  # same menu geometry/widgets, Umbra artwork. Installed systems keep
  # using Limine with the same splash (modules/desktop/rice.nix).
  umbraGrubTheme = pkgs.runCommand "umbra-grub-theme" { } ''
    cp -r ${pkgs.nixos-grub2-theme} $out
    chmod -R u+w $out
    cp ${../../assets/splash.png} $out/background.png
    cp ${../../assets/logo.png} $out/logo.png
    # The stock theme's logo box (319x100) fits the wide NixOS wordmark;
    # ours is square (815x815).
    sed -i \
      -e 's/height = 100/height = 160/' \
      -e 's/width = 319/width = 160/' \
      -e 's/left = 50%-160.*/left = 50%-80/' \
      $out/theme.txt
  '';
in
{
  imports = [
    "${modulesPath}/installer/cd-dvd/installation-cd-graphical-base.nix"
    ../desktop/niri.nix
  ];

    # --- ISO compression ------------------------------------------------------
    isoImage.squashfsCompression = "zstd -Xcompression-level 15";
    isoImage.grubTheme = umbraGrubTheme;

    # Boot menu entries are titled "<distroName> <label> ..." by the
    # iso-image module; without this they read "NixOS ..." despite the
    # Umbra artwork above.
    system.nixos.distroName = "UmbraOS";

    # --- Networking: iwd ------------------------------------------------------
    networking.wireless.iwd.enable = true;
    networking.networkmanager.wifi.backend = "iwd";

    # --- Portable live-media boot ---------------------------------------------
    virtualisation.hypervGuest.enable = lib.mkForce false;
    services.xe-guest-utilities.enable = lib.mkForce false;

    # --- Audio ---------------------------------------------------------------
    security.rtkit.enable = true;
    services.pipewire = {
      enable = true;
      alsa.enable = true;
      alsa.support32Bit = pkgs.stdenv.hostPlatform.isx86_64;
      pulse.enable = true;
    };

}

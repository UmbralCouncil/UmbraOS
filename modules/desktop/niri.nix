{ inputs, lib, pkgs, ... }:
{
  imports = [
    inputs.silentSDDM.nixosModules.default
    inputs.linda.nixosModules.linda-keyd
  ];

  programs.niri.enable = true;

  programs.silentSDDM = {
    enable = true;
    theme = "default";
    backgrounds.umbra = ../../assets/splash.png;
    settings = {
      LoginScreen = {
        background = "splash.png";
        background-fill-mode = "fill";
      };
      LockScreen = {
        background = "splash.png";
        background-fill-mode = "fill";
      };
    };
  };

  services.xserver.enable = true;
  services.xserver.excludePackages = [ pkgs.xterm ];
  services.displayManager.defaultSession = lib.mkForce "niri";

  environment.systemPackages = with pkgs; [
    adwaita-icon-theme
    libnotify
    mako
    networkmanagerapplet
    niri
    pavucontrol
    pipewire.jack
    # Single owner for Nautilus: software.nix no longer lists it in
    # commonPackages (that put a second copy in the Home Manager profile
    # on installed systems, and its isLive branch is never imported).
    nautilus
    polkit_gnome
    swaybg
    waybar
    wl-clipboard
    wofi
    xwayland-satellite
  ] ++ [
    # Linda, the screen reader (NVDA on Linux).
    inputs.linda.packages.${pkgs.stdenv.hostPlatform.system}.default
  ];

  fonts.packages = [ pkgs.nerd-fonts.jetbrains-mono ];

  security.polkit = {
    enable = true;
    enablePkexecWrapper = true;
  };
  services.gnome.gnome-keyring.enable = true;
  services.gnome.at-spi2-core.enable = true;

  # Linda on Wayland takes its keys through linda-keyd, which holds the
  # keyboards in the kernel while Linda runs; without it Linda speaks but
  # has no keys. (Upstream has not tested niri specifically yet: GNOME,
  # Plasma and sway are the tested Wayland desktops.)
  services.linda-keyd.enable = true;
  # Linda's braille displays run through BRLTTY; the module also creates
  # the brlapi group the configured account joins in compose.nix.
  services.brltty.enable = true;

  security.rtkit.enable = true;
  services.pipewire = {
    enable = true;
    alsa.enable = true;
    alsa.support32Bit = pkgs.stdenv.hostPlatform.isx86_64;
    pulse.enable = true;
  };

  boot.plymouth.enable = true;
}

{ inputs, lib, pkgs, settings, isLive ? false, ... }:

let
  # Pinned to the revision and content hash from the original flake lock.
  # This allows pure evaluation without modifying the upstream flake inputs.
  freesmlauncherFlake = builtins.getFlake "github:FreesmTeam/FreesmLauncher/dedc3969b2ba726b5fbab3c7e57d84e1d13bd965?narHash=sha256-jnNqgOB4BLDQF7B4bsbkO34BISIhUHg9t7z%2F5%2Bnh6Tw%3D";

  # Optional unstable package set; use unstable.<package> when needed.
  unstable = import inputs.nixpkgs-unstable {
    inherit (pkgs) system;
    config.allowUnfree = true;
  };

  # Xbox 360 ISO-to-GOD conversion utility.
  iso2god = pkgs.callPackage ({ rustPlatform, fetchFromGitHub, pkg-config, openssl }:
    rustPlatform.buildRustPackage rec {
      pname = "iso2god-rs";
      version = "1.8.1";
      src = fetchFromGitHub {
        owner = "iliazeus";
        repo = "iso2god-rs";
        rev = "v${version}";
        hash = "sha256-Rp3ob6Ff41FiYYaDcxDYzo8/0q3Q65FWfAw7tTCWEKc=";
      };
      cargoHash = "sha256-1q2ruR2FFtIjBBR4E9Z/icbeVaec2QzWWXbHouJ2+do=";
      nativeBuildInputs = [ pkg-config ];
      buildInputs = [ openssl ];
      meta = {
        description = "A native Rust tool to convert Xbox 360 ISOs to Games on Demand (GOD) format";
        homepage = "https://github.com/iliazeus/iso2god-rs";
        license = lib.licenses.mit;
        mainProgram = "iso2god-rs";
      };
    }) {};

  packages = with pkgs; [
    # System monitoring, storage and hardware tools
    wdisplays btop htop fastfetch scrcpy android-tools
    baobab gparted file tree nix-ld qemu

    # KDE applications
    kdePackages.partitionmanager kdePackages.kate
    kdePackages.konsole kdePackages.kdenlive

    # Gaming and multimedia
    freesmlauncherFlake.packages.${pkgs.system}.default
    gamescope mangohud gamemode bluez cmus tauon lrcget obs-studio vlc

    # Browsers and networking
    google-chrome firefox discord proton-vpn openvpn

    # Creative applications
    blender audacity krita unityhub gimp

    # Development and toolchains
    vscode vim codex cmake clang nodejs python3 rustup git gh glib glibc

    # Additional utilities
    hashcat iso2god
  ];
in
{
  config = lib.mkMerge [
    # Shared settings: installed system and live ISO.
    {
      nixpkgs.config.allowUnfree = true;
      hardware.bluetooth.enable = true;
      services.blueman.enable = true;
    }

    # Machine-specific settings: never apply these to the live ISO.
    (lib.mkIf (!isLive) {
      # Kernel modules and ARM emulation.
      boot.kernelModules = [ "ath9k" "mt7921e" "sg" ];
      boot.binfmt.emulatedSystems = [ "aarch64-linux" ];

      # Preserve existing account database and group IDs.
      users.mutableUsers = true;
      users.groups = {
        libvirtd.gid = 67;
        networkmanager.gid = 57;
        users.gid = 100;
        wheel.gid = 1;
      };
      users.users.${settings.account.name}.extraGroups = [ "docker" ];

      # Storage: root and EFI mounts remain in profile/default/hardware.nix.
      # Mount the existing data disk before either bind mount.
      fileSystems."/mnt/umbra-data" = {
        device = "/dev/disk/by-uuid/b09ae147-890a-4ffb-8c25-a8246fa1061f";
        fsType = "ext4";
        options = [ "noatime" ];
      };
      fileSystems."/home/taptsecd/Desktop" = {
        depends = [ "/mnt/umbra-data" ];
        device = "/mnt/umbra-data/desktop";
        fsType = "none";
        options = [ "bind" ];
      };
      fileSystems."/home/taptsecd/.local/share/eden" = {
        depends = [ "/mnt/umbra-data" ];
        device = "/mnt/umbra-data/eden";
        fsType = "none";
        options = [ "bind" ];
      };

      # Virtualization and containers.
      virtualisation = {
        docker.enable = true;
        vmware.host.enable = true;
        waydroid = {
          enable = true;
          package = pkgs.waydroid-nftables;
        };
      };
      networking.nftables.enable = true;
      networking.firewall.trustedInterfaces = [ "virbr0" ];

      # Remote access and existing FTP/VNC firewall rules.
      networking.firewall.allowedTCPPorts = [ 5900 21 ];
      networking.firewall.allowedTCPPortRanges = [
        { from = 30000; to = 31000; }
      ];
      services.openssh = {
        enable = true;
        openFirewall = true;
        settings = {
          PasswordAuthentication = true;
          PermitRootLogin = "no";
        };
      };

      # Local AI: Vulkan backend for the RX 580.
      services.ollama = {
        enable = true;
        package = pkgs.ollama;
        environmentVariables = {
          OLLAMA_VULKAN = "1";
          OLLAMA_FLASH_ATTENTION = "1";
        };
      };

      # Game streaming and Steam networking.
      services.sunshine = {
        enable = true;
        autoStart = true;
        openFirewall = true;
        capSysAdmin = true;
      };
      programs.steam = {
        enable = true;
        remotePlay.openFirewall = true;
        dedicatedServer.openFirewall = true;
        localNetworkGameTransfers.openFirewall = true;
      };

      # RGB hardware, Flatpak and desktop portals.
      services.hardware.openrgb = {
        enable = true;
        package = pkgs.openrgb-with-all-plugins;
      };
      services.flatpak.enable = true;
      xdg.portal.extraPortals = [ pkgs.xdg-desktop-portal-gtk ];

      # MicroModem is installed separately by its own installer.
      # Do not set its service options until its module has been imported.

      # Per-user applications and browser preferences.
      home-manager.users.${settings.account.name} = {
        home.packages = packages;
        home.sessionVariables.BROWSER = "google-chrome";
        xdg.mimeApps.enable = true;
      };
    })

    # On the live ISO, install the applications system-wide instead.
    (lib.mkIf isLive {
      environment.systemPackages = packages;
    })
  ];
}

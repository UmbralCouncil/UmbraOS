{ modulesPath, lib, ... }:
{
  # Boot the live installer from the bootstrap disk's persistent ext4 root.
  imports = [
    "${modulesPath}/profiles/base.nix"
    "${modulesPath}/profiles/installation-device.nix"
    ../../modules/desktop/niri.nix
  ];

  hardware.enableAllHardware = true;
  networking.wireless.iwd.enable = true;
  networking.networkmanager.wifi.backend = "iwd";

  fileSystems."/" = {
    device = "/dev/disk/by-label/nixos";
    fsType = "ext4";
    autoResize = true;
  };
  fileSystems."/boot" = {
    device = "/dev/disk/by-label/ESP";
    fsType = "vfat";
  };

  boot = {
    growPartition = true;
    initrd.availableKernelModules = [
      "ehci_pci"
      "xhci_pci"
      "usb_storage"
      "uas"
      "sd_mod"
      "nvme"
      "virtio_pci"
      "virtio_blk"
    ];
    loader = {
      limine.enable = lib.mkForce false;
      systemd-boot.enable = lib.mkForce true;
      efi.canTouchEfiVariables = false;
      efi.efiSysMountPoint = "/boot";
    };
  };
}

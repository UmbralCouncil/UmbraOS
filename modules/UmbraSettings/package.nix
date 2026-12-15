# Umbra Settings — TUI (umbra-settings), privileged backend
# (umbra-settings-backend) and CLI (umbra-settingsctl).
#
# Unlike Studio/Note/GWD/Pibble this is open-source Rust built from the
# vendored sources next to this file (mirroring updater/ and installer/),
# not a fetched release archive. The canonical development copy lives in
# the UmbraSettings repository; keep the .rs/Cargo files here in sync.
{ pkgs }:
pkgs.rustPlatform.buildRustPackage {
  pname = "umbra-settings";
  version = "0.0.1";
  # Exclude local cargo build artifacts if they ever appear in the checkout.
  src = builtins.path {
    path = ./.;
    filter = name: type:
      let base = baseNameOf name;
      in base != "target" && base != "result" && !(type == "directory" && base == ".git");
  };
  cargoLock.lockFile = ./Cargo.lock;
  postPatch = ''
    substituteInPlace backend.rs \
      --replace-fail '@NIX@' '${pkgs.nix}/bin/nix' \
      --replace-fail '@NIXOS_REBUILD@' '${pkgs.nixos-rebuild}/bin/nixos-rebuild'
  '';
  postInstall = ''
    mkdir -p "$out/share/applications"
    cat > "$out/share/applications/umbra-settings.desktop" <<EOF
    [Desktop Entry]
    Type=Application
    Name=UmbraOS Settings
    Comment=Change UmbraOS system settings (terminal UI)
    Exec=$out/bin/umbra-settings
    Icon=preferences-system
    Terminal=true
    Categories=System;Settings;
    StartupNotify=true
    EOF
  '';
}

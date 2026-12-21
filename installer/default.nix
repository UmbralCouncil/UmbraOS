{ pkgs }:
let
  lib = pkgs.lib;
  runtimePath = lib.makeBinPath [
    pkgs.bash pkgs.coreutils pkgs.curl pkgs.dosfstools pkgs.gawk pkgs.gnugrep pkgs.gnused
    pkgs.git pkgs.jq pkgs.niri pkgs.nix pkgs.nixos-install-tools pkgs.networkmanager pkgs.parted
    pkgs.systemd pkgs.util-linux pkgs.btrfs-progs
  ];

  # The installer is a member of the repo-root Cargo workspace (shared
  # umbra-backend-core crate) with one root Cargo.lock. Build only this
  # member (-p below) from a filtered workspace source tree. Keep in
  # sync with the identical filter in updater/default.nix.
  workspaceSrc = lib.cleanSourceWith {
    src = ../.;
    filter = path: _type:
      let
        rel = lib.removePrefix (toString ../. + "/") (toString path);
        excluded = lib.any (p: rel == p || lib.hasPrefix (p + "/") rel) [
          "installer/target"
          "updater/target"
          "crates/umbra-backend-core/target"
        ];
      in toString path == toString ../.
        || ((rel == "Cargo.toml" || rel == "Cargo.lock"
          || rel == "installer" || lib.hasPrefix "installer/" rel
          || rel == "updater" || lib.hasPrefix "updater/" rel
          || rel == "crates" || lib.hasPrefix "crates/" rel)
          && !excluded);
  };
in
pkgs.rustPlatform.buildRustPackage {
  pname = "umbra-installer";
  version = "0.1.0";
  src = workspaceSrc;
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [ "-p" "umbra-installer-ui" ];
  cargoTestFlags = [ "-p" "umbra-installer-ui" "-p" "umbra-backend-core" ];

  nativeBuildInputs = [ pkgs.makeWrapper pkgs.pkg-config ];
  buildInputs = [
    pkgs.libglvnd
    pkgs.libxkbcommon
    pkgs.wayland
    pkgs.libx11
    pkgs.libxcursor
    pkgs.libxi
    pkgs.libxrandr
  ];

  # The backend is a Cargo bin (backend/main.rs over backend/lib.rs);
  # only its baked-in tool paths are patched in, as with the updater.
  postPatch = ''
    substituteInPlace installer/backend/config.rs \
      --replace-fail '@PATH@' '${runtimePath}' \
      --replace-fail '@NIX@' '${pkgs.nix}/bin/nix' \
      --replace-fail '@MKPASSWD@' '${pkgs.mkpasswd}/bin/mkpasswd' \
      --replace-fail '@NIRI@' '${pkgs.niri}/bin/niri'
    substituteInPlace installer/backend/install.rs \
      --replace-fail '@SYSTEM@' '${pkgs.stdenv.hostPlatform.system}'
  '';

  postInstall = ''
    mkdir -p "$out/libexec/umbra-installer" "$out/share/applications" \
      "$out/share/icons/hicolor/256x256/apps"
    install -Dm755 "$out/bin/umbra-installer-backend" "$out/libexec/umbra-installer/backend"
    wrapProgram "$out/bin/umbra-installer-ui" \
      --prefix LD_LIBRARY_PATH : /run/opengl-driver/lib:${pkgs.lib.makeLibraryPath [
        pkgs.libglvnd
        pkgs.libxkbcommon
        pkgs.wayland
        pkgs.libx11
        pkgs.libxcursor
        pkgs.libxi
        pkgs.libxrandr
      ]} \
      --set-default __EGL_VENDOR_LIBRARY_DIRS /run/opengl-driver/share/glvnd/egl_vendor.d
    cp ${../assets/install.png} "$out/share/icons/hicolor/256x256/apps/umbra-installer.png"
    substitute ${./launch.sh} "$out/bin/umbra-installer" \
      --replace-fail @BACKEND@ "$out/libexec/umbra-installer/backend" \
      --replace-fail @GUI@ "$out/bin/umbra-installer-ui" \
      --replace-fail @FLOCK@ "${pkgs.util-linux}/bin/flock"
    chmod +x "$out/bin/umbra-installer"
    cat > "$out/share/applications/umbra-installer.desktop" <<EOF
    [Desktop Entry]
    Type=Application
    Name=Install UmbraOS
    Comment=Install UmbraOS to this computer
    Exec=$out/bin/umbra-installer
    Icon=umbra-installer
    Categories=System;
    StartupNotify=true
    EOF
  '';
}

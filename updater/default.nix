{ pkgs }:
let
  lib = pkgs.lib;

  # Workspace member build, as in installer/default.nix (keep the filter
  # in sync): repo-root Cargo workspace, one root Cargo.lock, build only
  # this member from the filtered workspace source tree.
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
  pname = "umbra-updater";
  version = "0.1.0";
  src = workspaceSrc;
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [ "-p" "umbra-updater" ];
  cargoTestFlags = [ "-p" "umbra-updater" "-p" "umbra-backend-core" ];
  nativeBuildInputs = [ pkgs.makeWrapper pkgs.pkg-config ];
  buildInputs = [
    pkgs.libglvnd pkgs.libxkbcommon pkgs.wayland pkgs.libx11
    pkgs.libxcursor pkgs.libxi pkgs.libxrandr
  ];
  postPatch = ''
    substituteInPlace updater/backend/config.rs \
      --replace-fail '@GIT@' '${pkgs.git}/bin/git' \
      --replace-fail '@NIXOS_REBUILD@' '${pkgs.nixos-rebuild}/bin/nixos-rebuild'
  '';
  postInstall = ''
    wrapProgram "$out/bin/umbra-update-ui" \
      --prefix LD_LIBRARY_PATH : /run/opengl-driver/lib:${pkgs.lib.makeLibraryPath [
        pkgs.libglvnd pkgs.libxkbcommon pkgs.wayland pkgs.libx11
        pkgs.libxcursor pkgs.libxi pkgs.libxrandr
      ]} \
      --set-default __EGL_VENDOR_LIBRARY_DIRS /run/opengl-driver/share/glvnd/egl_vendor.d
    install -Dm644 ${../assets/install.png} \
      "$out/share/icons/hicolor/256x256/apps/umbra-update.png"
    mkdir -p "$out/share/applications"
    cat > "$out/share/applications/umbra-update.desktop" <<EOF
    [Desktop Entry]
    Type=Application
    Name=UmbraOS Update
    Comment=Check for and install UmbraOS system updates
    Exec=$out/bin/umbra-update-ui
    Icon=umbra-update
    Categories=System;Settings;
    StartupNotify=true
    EOF
  '';
}

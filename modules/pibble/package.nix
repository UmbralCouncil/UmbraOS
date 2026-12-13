{ lib, stdenv, fetchurl, autoPatchelfHook, wrapGAppsHook4, makeWrapper, zstd, tmux,
  gtk4, glib, pango, cairo, gdk-pixbuf, graphene, at-spi2-core }:

let
  release = {
    x86_64-linux = { version = "0.1.1"; hash = "sha256-lCZgEj5i+j0uFGMNEa5kDl0b1NaErjP7jNpUMMfVYH8="; };
    aarch64-linux = { version = "0.1.0"; hash = "sha256-UvVXX131CCATGle4FYMq9N4N+QI2sVTeq0FHkj+JPps="; };
  }.${stdenv.hostPlatform.system};
in stdenv.mkDerivation (finalAttrs: {
  pname = "pibble-bin";
  inherit (release) version;
  src = fetchurl {
    url = "https://github.com/UmbralCouncil/pibble/releases/download/v${finalAttrs.version}/pibble-${stdenv.hostPlatform.system}.tar.zst";
    inherit (release) hash;
  };
  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook wrapGAppsHook4 makeWrapper zstd ];
  buildInputs = [ gtk4 glib pango cairo gdk-pixbuf graphene at-spi2-core ];
  dontBuild = true;
  installPhase = ''
    runHook preInstall
    mkdir -p $out/bin
    # The release's pibble launcher embeds paths from the producer's Nix store.
    # Rewrap its actual executable against this package's dependencies.
    cp bin/.pibble-wrapped $out/bin/pibble
    chmod +x $out/bin/pibble
    # The release tarball ships only bin/, so desktop launchers (wofi
    # drun, etc.) cannot find Pibble without an entry. Install the
    # upstream desktop file and icon ( vendored under assets/).
    mkdir -p $out/share/applications $out/share/icons/hicolor/512x512/apps
    cat > $out/share/applications/org.pibble.Pibble.desktop <<'DESKTOP'
    [Desktop Entry]
    Type=Application
    Name=Pibble
    Comment=Accessibility-first terminal emulator
    Exec=pibble
    Icon=org.pibble.Pibble
    Terminal=false
    StartupWMClass=org.pibble.Pibble
    Keywords=terminal;shell;console;
    Categories=System;TerminalEmulator;
    DESKTOP
    install -Dm644 ${../../assets/pibble.png} $out/share/icons/hicolor/512x512/apps/org.pibble.Pibble.png
    runHook postInstall
  '';
  postFixup = ''
    wrapProgram "$out/bin/pibble" --prefix PATH : ${tmux}/bin
  '';
  meta = {
    description = "Accessibility-first terminal emulator";
    homepage = "https://github.com/UmbralCouncil/pibble";
    license = with lib.licenses; [ mit asl20 ];
    mainProgram = "pibble";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})

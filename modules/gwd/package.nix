{ lib, stdenv, fetchurl, autoPatchelfHook, makeWrapper, zstd, electron,
  alsa-lib, atk, at-spi2-atk, cairo, cups, dbus, expat, fontconfig, freetype,
  glib, gtk3, libdrm, libgbm, libGL, libpulseaudio, libxkbcommon, libxslt,
  mesa, nspr, nss, pango, flac, systemd, wayland, libx11, libxcb,
  libxcomposite, libxdamage, libxext,
  libxfixes, libxrandr, releaseArchive ? null }:

let
  release = {
    x86_64-linux = { version = "0.4.4"; hash = "sha256-mVqvFmjoEpGLAqu1Bd0l3ZiN0sZQRPn8ixbVUgJmMnY="; };
    aarch64-linux = { version = "0.4.4"; hash = "sha256-uVaNRdbEsHD4f7BadTO189InkeCsq6jJYHIbIQ7/OX0="; };
  }.${stdenv.hostPlatform.system};
in stdenv.mkDerivation (finalAttrs: {
  pname = "umbra-gwd-bin";
  inherit (release) version;
  # Published bundles contain the producer machine's store paths
  # (RPATHs in the bundled Electron binaries); nix rejects fixed-output
  # derivations referring to other store paths. autoPatchelfHook below
  # rewrites those RPATHs anyway, so discard the producer references.
  src = if releaseArchive != null then releaseArchive else (fetchurl {
    url = "https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${finalAttrs.version}/umbra-gwd-${stdenv.hostPlatform.system}.tar.zst";
    inherit (release) hash;
  }).overrideAttrs (_: { unsafeDiscardReferences.out = true; });
  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook makeWrapper zstd ];
  buildInputs = [
    stdenv.cc.cc.lib alsa-lib atk at-spi2-atk cairo cups dbus expat fontconfig
    freetype glib gtk3 libdrm libgbm libGL libpulseaudio libxkbcommon libxslt
    mesa nspr nss pango flac systemd wayland libx11 libxcb libxcomposite
    libxdamage libxext libxfixes libxrandr
  ];
  dontBuild = true;
  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -R bin lib share $out/
    # Published bundles must use /bin/sh, but normalize older bundles too so
    # an interpreter from the producer's Nix store can never leak through.
    sed -i '1c #!/bin/sh' $out/bin/umbra-gwd
    if [ -x "$out/lib/umbra-gwd/electron-runtime/electron" ]; then
      wrapProgram $out/lib/umbra-gwd/electron-runtime/electron \
        --set CHROME_DEVEL_SANDBOX /run/wrappers/bin/__chromium-suid-sandbox \
        --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath finalAttrs.buildInputs}"
    else
      # Some published archives contain the app but omit bundled Electron.
      rm -f "$out/bin/umbra-gwd"
      makeWrapper ${electron}/bin/electron "$out/bin/umbra-gwd" \
        --add-flags "$out/lib/umbra-gwd" \
        --set CHROME_DEVEL_SANDBOX /run/wrappers/bin/__chromium-suid-sandbox \
        --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath finalAttrs.buildInputs}"
    fi
    runHook postInstall
  '';
  meta = {
    description = "Umbra graphical web designer";
    license = lib.licenses.unfree;
    mainProgram = "umbra-gwd";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})

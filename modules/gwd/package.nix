{ lib, stdenv, fetchurl, autoPatchelfHook, makeWrapper, zstd,
  alsa-lib, atk, at-spi2-atk, cairo, cups, dbus, expat, fontconfig, freetype,
  glib, gtk3, libdrm, libgbm, libGL, libpulseaudio, libxkbcommon, libxslt,
  mesa, nspr, nss, pango, flac, systemd, wayland, libx11, libxcb,
  libxcomposite, libxdamage, libxext,
  libxfixes, libxrandr, releaseArchive ? null }:

let
  release = {
    x86_64-linux = { version = "0.4.2"; hash = "sha256-COlVaYS7hOS5ab4A1/Dc+cpTqzNkMumH4CCPwS9y0QU="; };
    aarch64-linux = { version = "0.4.2"; hash = "sha256-IcC+Az7Ja0MZPtbx+xgE1JUxNI65uqJy7nSCe9XmZgk="; };
  }.${stdenv.hostPlatform.system};
in stdenv.mkDerivation (finalAttrs: {
  pname = "umbra-gwd-bin";
  inherit (release) version;
  src = if releaseArchive != null then releaseArchive else fetchurl {
    url = "https://github.com/UmbralCouncil/UmbraGWD/releases/download/v${finalAttrs.version}/umbra-gwd-${stdenv.hostPlatform.system}.tar.zst";
    inherit (release) hash;
  };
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
    wrapProgram $out/lib/umbra-gwd/electron-runtime/electron \
      --set CHROME_DEVEL_SANDBOX /run/wrappers/bin/__chromium-suid-sandbox \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath finalAttrs.buildInputs}"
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

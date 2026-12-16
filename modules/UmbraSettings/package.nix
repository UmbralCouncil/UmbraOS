{ lib, stdenv, fetchurl, autoPatchelfHook, makeWrapper, zstd, releaseArchive ? null }:

let
  release = {
    x86_64-linux = { version = "0.0.2"; hash = "sha256-8jFScOq2gMiCQ1KfsaHAMOuhh/+0H7znBuYx6JDfaFU="; };
    aarch64-linux = { version = "0.0.1"; hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="; };
  }.${stdenv.hostPlatform.system};
in stdenv.mkDerivation (finalAttrs: {
  pname = "umbra-settings-bin";
  inherit (release) version;
  src = if releaseArchive != null then releaseArchive else fetchurl {
    url = "https://github.com/UmbralCouncil/UmbraSettings/releases/download/v${finalAttrs.version}/umbra-settings-${stdenv.hostPlatform.system}.tar.zst";
    inherit (release) hash;
  };
  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook makeWrapper zstd ];
  # The bundle's binaries were linked against the producer's glibc; spell
  # the target one in so autoPatchelf can repoint their RPATHs.
  buildInputs = [ stdenv.cc.cc.lib ];
  dontBuild = true;
  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -R bin share $out/
    runHook postInstall
  '';
  meta = {
    description = "UmbraOS Settings — terminal UI backed by a privileged, schema-validated daemon";
    license = lib.licenses.gpl3Plus;
    mainProgram = "umbra-settings";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})

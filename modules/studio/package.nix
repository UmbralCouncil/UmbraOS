{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  makeWrapper,
  zstd,
  coreRunner,
  mistralCpuRunner,
  llamaVulkanRunner,
  openssl,
  dbus,
  fontconfig,
  libGL,
  libxkbcommon,
  wayland,
  libx11,
  libxi,
  libxcursor,
  libxrandr,
  electron,
  fontConf,
  releaseArchive ? null,
}:

let
  release = {
    x86_64-linux = {
      version = "0.3.0-preview.5";
      hash = "sha256-Ud4kycgGfY7TqnenlxMWB3nbvr8yvLQvsuX4BD9Lk2U=";
    };
    aarch64-linux = {
      version = "0.3.0-preview.5";
      hash = "sha256-cFEuMl20MUYMJia/AHft1s8+TporSMuZsQcVz+RDAIk=";
    };
  }.${stdenv.hostPlatform.system};
in
stdenv.mkDerivation (finalAttrs: {
  pname = "umbra-studio-bin";
  inherit (release) version;

  src = if releaseArchive != null then releaseArchive else fetchurl {
    url = "https://github.com/UmbralCouncil/UmbraOS/releases/download/studio-v${finalAttrs.version}/umbra-studio-${stdenv.hostPlatform.system}.tar.zst";
    inherit (release) hash;
  };

  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook makeWrapper zstd ];
  buildInputs = [
    stdenv.cc.cc.lib
    openssl
    dbus
    fontconfig
    libGL
    libxkbcommon
    wayland
    libx11
    libxi
    libxcursor
    libxrandr
  ];

  dontBuild = true;

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -R libexec share $out/
    mkdir -p $out/bin $out/share/applications
    makeWrapper ${electron}/bin/electron $out/bin/umbra-studio \
      --add-flags "$out/share/umbra-studio/app" \
      --set UMBRA_STUDIO_BACKEND "$out/libexec/umbra-studio-native" \
      --set UMBRA_MICROVM_RUNNER "${coreRunner}/bin/microvm-run" \
      --set UMBRA_MISTRAL_CPU_RUNNER "${mistralCpuRunner}/bin/mistralrs" \
      --set UMBRA_LLAMA_VULKAN_RUNNER "${llamaVulkanRunner}/bin/llama-server" \
      --set FONTCONFIG_FILE "${fontConf}"
    cat > $out/share/applications/umbra-studio.desktop <<'DESKTOP'
    [Desktop Entry]
    Name=Umbra Studio
    Comment=Isolated course labs
    Exec=umbra-studio
    Icon=umbra-studio
    Terminal=false
    Type=Application
    Categories=Education;Development;
    DESKTOP
    runHook postInstall
  '';

  meta = {
    description = "Umbra Studio learning application";
    license = lib.licenses.unfree;
    mainProgram = "umbra-studio";
    platforms = [ "x86_64-linux" "aarch64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})

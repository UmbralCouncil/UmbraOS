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
  gnomeTerminal,
  electron,
  fontConf,
  releaseArchive ? null,
}:

let
  release = {
    x86_64-linux = {
      version = "0.3.0-preview.4";
      hash = "sha256-HcEhjSPBsmBPplVbbbEFpujGstv+ShZk8z8sgW+s1kw=";
      electron = true;
    };
    aarch64-linux = {
      version = "0.2.4";
      hash = "sha256-f6IFfgMrbNTic4+AGsQtONS7qBInpJN5Ey6ItvgxVYM=";
      electron = false;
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

  installPhase = if release.electron then ''
    runHook preInstall
    mkdir -p $out
    cp -R libexec share $out/
    mkdir -p $out/bin $out/share/applications
    makeWrapper ${electron}/bin/electron $out/bin/umbra-studio \
      --add-flags "$out/share/umbra-studio/app" \
      --set UMBRA_STUDIO_BACKEND "$out/libexec/umbra-studio-native" \
      --set UMBRA_STUDIO_CLASSIC "$out/bin/umbra-studio-classic" \
      --set UMBRA_MICROVM_RUNNER "${coreRunner}/bin/microvm-run" \
      --set UMBRA_MISTRAL_CPU_RUNNER "${mistralCpuRunner}/bin/mistralrs" \
      --set UMBRA_LLAMA_VULKAN_RUNNER "${llamaVulkanRunner}/bin/llama-server" \
      --set FONTCONFIG_FILE "${fontConf}"
    makeWrapper $out/libexec/umbra-studio-native $out/bin/umbra-studio-classic \
      --prefix PATH : "${lib.makeBinPath [ gnomeTerminal ]}" \
      --set UMBRA_MICROVM_RUNNER "${coreRunner}/bin/microvm-run" \
      --set UMBRA_MISTRAL_CPU_RUNNER "${mistralCpuRunner}/bin/mistralrs" \
      --set UMBRA_LLAMA_VULKAN_RUNNER "${llamaVulkanRunner}/bin/llama-server" \
      --set FONTCONFIG_FILE "${fontConf}" \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath finalAttrs.buildInputs}"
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
    cat > $out/share/applications/umbra-studio-classic.desktop <<'DESKTOP'
    [Desktop Entry]
    Name=Umbra Studio Classic
    Comment=Studio stores, AI runtime, licensing, and professional labs
    Exec=umbra-studio-classic
    Icon=umbra-studio
    Terminal=false
    Type=Application
    Categories=Education;Development;
    DESKTOP
    runHook postInstall
  '' else ''
    runHook preInstall
    mkdir -p $out
    cp -R bin share $out/
    wrapProgram $out/bin/umbra-studio \
      --prefix PATH : "${lib.makeBinPath [ gnomeTerminal ]}" \
      --set UMBRA_MICROVM_RUNNER "${coreRunner}/bin/microvm-run" \
      --set UMBRA_MISTRAL_CPU_RUNNER "${mistralCpuRunner}/bin/mistralrs" \
      --set UMBRA_LLAMA_VULKAN_RUNNER "${llamaVulkanRunner}/bin/llama-server" \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath finalAttrs.buildInputs}"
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

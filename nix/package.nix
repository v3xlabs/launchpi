{
  alsa-lib,
  fontconfig,
  pango,
  cairo,
  glib,
  rustPlatform,
  just,
  lib,
  nodejs,
  pkg-config,
  pnpm_11,
  pnpmConfigHook,
  fetchPnpmDeps,
  jack2,
}:
rustPlatform.buildRustPackage {
  pname = "launchpi";
  version = "0.0.1";

  src = lib.cleanSource ../.;

  cargoRoot = "daemon";
  cargoLock = {
    lockFile = ../daemon/Cargo.lock;
    outputHashes = {
      "launchy-0.3.0" = "sha256-DdqTCZiyOckjdiPeh2mu8FyCIsHv5sNigJkcAaZCB8Y=";
    };
  };

  pnpmRoot = "web";
  pnpmDeps = fetchPnpmDeps {
    pname = "launchpi-web";
    version = "0.0.1";
    src = ../web;
    pnpm = pnpm_11;
    fetcherVersion = 4;
    hash = "sha256-P+xMgfpTPJxIT6qKmYDiWHEGNnU3pTyBwqWOcp9AEGo=";
  };

  nativeBuildInputs = [
    just
    nodejs
    pkg-config
    pnpm_11
    pnpmConfigHook
  ];

  buildInputs = [
    alsa-lib
    fontconfig
    pango
    cairo
    glib
    jack2
  ];

  buildPhase = ''
    runHook preBuild
    just build
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    install -Dm755 daemon/target/release/launchpi $out/bin/launchpi
    install -Dm644 daemon/assets/fonts/LICENSE $out/share/licenses/launchpi/DejaVuSans-LICENSE
    runHook postInstall
  '';

  meta = {
    description = "Control surface daemon for Novation Launchpads and Elgato Stream Decks";
    homepage = "https://github.com/v3xlabs/launchpi";
    mainProgram = "launchpi";
    platforms = lib.platforms.linux;
  };
}

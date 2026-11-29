{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gtk4,
  gtk4-layer-shell,
  libcanberra,
  wayland,
}:

let
  manifest = builtins.fromTOML (builtins.readFile ../../Cargo.toml);
in
rustPlatform.buildRustPackage {
  pname = "vimutti";
  inherit (manifest.package) version;

  src = ../..;
  cargoLock.lockFile = ../../Cargo.lock;

  strictDeps = true;
  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];
  buildInputs = [
    gtk4
    gtk4-layer-shell
    libcanberra
    wayland
  ];

  cargoBuildFlags = [
    "-p"
    "vimutti"
  ];
  cargoTestFlags = [ "--workspace" ];

  postInstall = ''
    install -Dm644 crates/platform-linux/assets/*.oga -t "$out/share/vimutti"
    install -Dm644 packaging/io.github.PedrobyJoao.vimutti.settings.desktop \
      "$out/share/applications/io.github.PedrobyJoao.vimutti.settings.desktop"
    install -Dm644 config.example.toml "$out/share/doc/vimutti/config.example.toml"
    install -Dm644 README.md "$out/share/doc/vimutti/README.md"
    install -Dm644 LICENSE "$out/share/licenses/vimutti/LICENSE"
    install -Dm644 THIRD_PARTY_NOTICES.md \
      "$out/share/licenses/vimutti/THIRD_PARTY_NOTICES.md"

    install -Dm644 packaging/systemd/vimutti.service \
      "$out/lib/systemd/user/vimutti.service"
    substituteInPlace "$out/lib/systemd/user/vimutti.service" \
      --replace-fail /usr/bin/vimutti "$out/bin/vimutti"
  '';

  meta = {
    description = "Wayland-native break reminder with multi-monitor overlays";
    homepage = "https://github.com/PedrobyJoao/vimutti-linux";
    license = [
      lib.licenses.mit
      lib.licenses.bsd2
    ];
    mainProgram = "vimutti";
    platforms = lib.platforms.linux;
  };
}

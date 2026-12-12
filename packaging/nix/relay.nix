{
  lib,
  rustPlatform,
}:

let
  manifest = builtins.fromTOML (builtins.readFile ../../Cargo.toml);
in
rustPlatform.buildRustPackage {
  pname = "vimutti-relay";
  inherit (manifest.package) version;

  src = ../..;
  cargoLock.lockFile = ../../Cargo.lock;

  cargoBuildFlags = [
    "-p"
    "vimutti-relay"
  ];
  cargoTestFlags = [
    "-p"
    "vimutti-relay"
  ];

  meta = {
    description = "Small authenticated WebSocket relay for Vimutti co-op rooms";
    homepage = "https://github.com/PedrobyJoao/vimutti-linux";
    license = lib.licenses.mit;
    mainProgram = "vimutti-relay";
    platforms = lib.platforms.linux;
  };
}

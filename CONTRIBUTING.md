## Development instance

Use the development launcher to run the working tree alongside an
installed `vimutti` service:

```bash
# Terminal 1: build and start the isolated development daemon
./scripts/vimutti-dev

# Terminal 2: control that daemon
./scripts/vimutti-dev settings
./scripts/vimutti-dev mini
./scripts/vimutti-dev status --json
```

The launcher builds the debug binary and selects the `vimutti-dev`
instance. It uses separate configuration, state, IPC, GTK, tray,
overlay, notification, and Hyprland identities, so the installed
service does not need to be stopped or restarted. Development settings
are stored in `~/.config/vimutti-dev/config.toml`.

Production and development break overlays can still appear at the same
time if both schedules become due.

> Only wayland with hyprland supported right now!
>
> X11 support will come soon

# Vimutti

Vimutti initially started as an opiniated fork of
[breakd](https://github.com/simonwinther/breakd) but it deviated from
being just a reminder app, and now it also focus on screen time
control.

Vimutti is as **strict** as it can be: our own set limits must be
respected instead of easily by-passed. We value limited screen time
over unruled usage.

Vimutti reminder messages encourages the user to practice **mindful
breathing**. Bringing more awareness, the user will naturally also use
the breaks to stretch, drink water or simply take a mental rest.

## Features

- **Reminders**: reminders with different frequencies
- **Persist on reboot**: no easy bypass here, rebooting your machine
  won't change the timers!
- **Limit daily screen time (optional)**: _enough_ timer limits daily
  computer screen usage by, with a notice and subsequent wait time to
  save any unfinished work, **shutting down the machine**. It blocks
  the screen until you acknowledge, then gives you time to save work
  before shutdown. It is disabled by default.
- **Lock config until next day (optional)**: config changes are only
  applied in the next day given your machine clock. Disabled by
  default.

I really recommend enabling all features :)

See the [roadmap](roadmap.md) for visibility on features.

## Install

TODO: publish in pkg managers

For now, build from source if not using nix.

### Build from source

Install the build dependencies:

```bash
sudo pacman -S --needed base-devel gtk4 gtk4-layer-shell rust
cargo build --locked --release
```

Install the binary and user service:

```bash
install -Dm755 target/release/vimutti ~/.local/bin/vimutti
install -Dm644 packaging/systemd/vimutti-local.service \
  ~/.config/systemd/user/vimutti.service
install -Dm644 packaging/io.github.PedrobyJoao.vimutti.settings.desktop \
  ~/.local/share/applications/io.github.PedrobyJoao.vimutti.settings.desktop
install -Dm644 crates/platform-linux/assets/*.oga -t ~/.local/share/vimutti
install -Dm644 THIRD_PARTY_NOTICES.md \
  ~/.local/share/licenses/vimutti/THIRD_PARTY_NOTICES.md
systemctl --user daemon-reload
systemctl --user enable --now vimutti.service
```

### NixOS

Add the flake and enable its NixOS module:

```nix
{
  inputs.vimutti.url = "github:PedrobyJoao/vimutti-linux";

  outputs = { nixpkgs, vimutti, ... }: {
    nixosConfigurations.my-host = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        vimutti.nixosModules.default
        ({ ... }: { services.vimutti.enable = true; })
      ];
    };
  };
}
```

Update the `vimutti` input when a new release is available, then
rebuild:

```bash
nix flake update vimutti
sudo nixos-rebuild switch --flake .#my-host
```

For a non-declarative installation, install the package directly and
enable its user service:

```bash
nix profile install github:PedrobyJoao/vimutti-linux
systemctl --user enable --now vimutti.service
```

## Configure

### Preferences

Vimutti works without a configuration file. To change the defaults:

```bash
vimutti settings
```

Make the changes and save the file.

Config will be created in `$XDG_CONFIG_HOME/vimutti/config.toml`

Most changes take effect after `vimutti reload`. Restart the service
after changing `[logging]`:

```bash
systemctl --user restart vimutti.service
```

### Enough timer

Ordinary reminders help you return to work. Enough helps you stop for
the day, using the same display, lock, and sleep signals. Enable it in
Settings → Enough, or configure:

```toml
[enough]
enabled = false
limit = "8h"
poweroff_countdown = "3m"
```

Usage accumulates while the screen is on and unlocked, excluding
reminder breaks. Idle pauses this allowance; it does not restore time.
Reading and watching videos still count as usage.

There is no postponement. **The power-off countdown starts only when
you click “Let me close my apps.”** Until then the screen stays
blocked. After acknowledgment, a non-interactive corner popup shows
the remaining time while you save work. Other reminders stay out of
the way. The timer continues while locked or displays are off; if it
expires during sleep, shutdown is requested on resume.

**Save your work: unsaved changes may be lost!**

Local midnight resets usage and clears any active Enough overlay or
countdown.

### Daily configuration lock

By default, reloading applies reminder changes immediately. Locking
the config, if changed, until the next day is a way of avoiding our
inner self of just change configs so that we can spend more time on
the computer.

(Of course there might be a legit reason but here we're optimizing for
reduction of screen usage strictly)

```toml
[daily_config_lock]
enabled = true
```

The lock covers `[schedule.*]`, `[enough]`, `[profiles.*]`, and
`[weekly_schedule]`. Edits wait until the next local midnight; Other
settings retain their usual behavior. Enabling the lock freezes the
currently accepted rules; first use applies the initial configuration
immediately.

### Weekly profiles

One schedule may not suit both workdays and weekends. Named profiles
let you override `[schedule.*]` and `[enough]` for selected weekdays
without duplicating the rest of your configuration:

## Co-op: shared breaks

Co-op lets coworkers in a shared workspace take breaks at the same
time. One person hosts a schedule, and everyone else joins using an
invite, so reminders appear together without interrupting someone who
is still working. See the [co-op guide](docs/coop.md) for setup.

```toml
[profiles.work.schedule.mini]
interval = "20m"
duration = "30s"

[profiles.work.enough]
enabled = true
limit = "8h"

[profiles.weekend.enough]
enabled = true
limit = "4h"

[weekly_schedule]
mon = "work"
tue = "work"
wed = "work"
thu = "work"
fri = "work"
sat = "weekend"
sun = "weekend"
# Sunday uses the top-level settings.
```

## Commands

```text
vimutti status [--ui, --json]
vimutti mini
vimutti long
vimutti rest
vimutti reload
vimutti outputs [--json]
vimutti doctor [--json]
vimutti coop host --relay <ws://-or-wss://-url>
vimutti coop join '<invite>'
vimutti coop status [--json]
vimutti coop leave
vimutti settings
vimutti example-config
```

## Troubleshooting

Check the daemon, desktop integrations, and monitor detection:

```bash
vimutti doctor
vimutti outputs
systemctl --user status vimutti.service
journalctl --user -u vimutti.service -f
```

If the service cannot see the Wayland or Hyprland environment, import
the session variables and restart it:

```bash
systemctl --user import-environment \
  WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE DBUS_SESSION_BUS_ADDRESS
systemctl --user restart vimutti.service
```

## FAQ and notes

1. While a display is on and the session is unlocked, each counter
   increases one second per second. Reading and watching movies count
   as screen time, whereas keyboard and mouse inactivity do not imply
   idle.

## License

Vimutti is licensed under the [MIT License](LICENSE)

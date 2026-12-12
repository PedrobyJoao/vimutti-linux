## Postponement

Mini, long, and rest breaks have independent postponement settings:

```toml
[postpone.mini]
enabled = false
duration = "2m"

[postpone.long]
enabled = true
duration = "10m"

[postpone.rest]
enabled = true
duration = "10m"
```

Each break can be postponed at most once per cycle. The **Postpone
once** button is omitted when postponement is disabled or already
used. Otherwise, it stays disabled for the first **5 seconds** after
the break starts. Other postponement requests are also rejected during
those 5 seconds. The next break cycle allows postponement again.
Enough cannot be postponed.

## Manual resume

Manual resume keeps the overlay open after the countdown reaches zero.
Press any key or click the overlay when you return, and the next work
interval starts from that confirmation. The setting applies to every
break kind:

```toml
[completion]
manual_resume = true
sound = "warm-rise"
```

## Tray

The StatusNotifierItem tray is enabled by default:

```toml
[tray]
enabled = true
```

The tray shows the current schedule status and provides manual break,
postpone, resume-work, and reload actions. It needs a
StatusNotifierItem host, such as Waybar's `tray` module. Disabling the
tray does not affect the scheduler or overlays.

## Pointer and keyboard input

`display.keyboard_mode` accepts `none`, `on-demand`, or `exclusive`.
The default is `on-demand`. During reminder breaks, shortcut
inhibition always uses exclusive keyboard focus on the content surface
while the overlay is visible.

### Monitors

Run `vimutti outputs` to list connected monitors and their stable
identifiers:

```text
edid:<make>:<model>:<serial>
connector:<name>
```

Use one of these values for `display.mode`:

- `all`: show the full break on every monitor.
- `focused`: show it on the focused monitor.
- `cursor`: show it on the monitor containing the cursor.
- `primary`: use `display.primary_monitor`.
- `configured`: use `display.preferred_monitor`.
- `dim-all-content-one`: dim every monitor and put the message and
  controls on the monitor selected by `display.content_selector`.

For example:

```toml
[display]
mode = "configured"
preferred_monitor = "connector:DP-1"
fallback = ["focused", "cursor", "primary"]
keyboard_mode = "on-demand"
```

If a configured monitor is unavailable, Vimutti follows the entries in
`display.fallback`.

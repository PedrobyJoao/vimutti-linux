vimutti behaviors on hyprland:

## (Hyprland) Shortcut blocking

During reminder breaks, Vimutti always requests standard Wayland
shortcut inhibition while the overlay is active. With
`hyprland.submap_fallback = true`, the daemon also enters a temporary
Hyprland `vimutti` submap because layer surfaces do not reliably
suppress compositor bindings on every Hyprland version. The submap is
registered at runtime, checked throughout the break, and reset when
the break or daemon exits.

This blocks normal Hyprland bindings, including the `SUPER+1..9`
workspace bindings. It does not change or unbind them. If the daemon
is forcibly killed, its systemd restart resets a stale `vimutti`
submap. The manual recovery command is
`hyprctl dispatch submap reset`.

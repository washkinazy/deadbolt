# Visor

Visor is a local Wayland screen locker for Fedora and Niri. It creates a lock
surface on every output and keeps the lock active as displays are added or
removed. Enter your Unix account password to unlock. Backspace removes the
last character, and Escape clears the field. The outlined field shows a caret on
the output that has keyboard focus. Typing and Backspace follow the
compositor's repeat settings.

## Local installation

Build with Rust 1.89 or newer, Just, GTK 4, and Fedora's
`gtk4-devel`, `gtk4-layer-shell-devel`, and `libxkbcommon-devel` packages.
Visor uses Linux-PAM (`libpam.so.0`), Fedora's root-owned
`/etc/pam.d/system-auth` stack, and installed sans-serif fonts. No separate
PAM profile is needed.

```sh
just install
~/.local/bin/visor lock
```

`visor lock` returns success after Niri confirms the session is locked. The
worker keeps running until successful PAM authentication and account
validation. Repeated and concurrent lock requests can use the same worker.
Visor connects to the named compositor socket from `WAYLAND_DISPLAY`.
The worker passes a verified Wayland connection to GTK and requires compositor
confirmation before reporting readiness. It disables client-side Wayland
tracing while it handles keyboard input. GTK sizes the lock surfaces to the
compositor's output configuration. Visor does not initiate suspend.

Visor supplies one password to PAM. Prompts that require additional responses,
such as password changes or a second manually entered token, are outside
the prototype's input flow. Visor relies on the compositor for fail-closed
behavior if the worker exits unexpectedly.

Run `just uninstall` after unlocking to remove the local binary.

## Appearance

`just install` creates `~/.config/visor/config.toml` and
`~/.config/visor/themes/nord.toml` if they are missing. If
`XDG_CONFIG_HOME` is an absolute path, Visor uses that directory in place
of `~/.config`. Reinstalling preserves your settings, and `just uninstall`
keeps them. The next lock reads the config again.

```toml
placement = "center"
clock_format = "24h"
wallpaper = ""
theme = ""
font = ""
```

- `placement` moves the clock, date, and password field together. Use
  `"top"`, `"center"`, or `"bottom"`.
- `clock_format` accepts `"24h"` and `"12h"`. Both use local time.
- `wallpaper` defaults to the theme's solid background. Set a PNG or JPEG
  path to fill each display with a center crop.
- Visor follows the system GTK theme when `theme` is empty and the inline
  `[colors]` and `[password]` tables are absent. The example config shows
  how to enable inline Nord Dark colors and adjust the password field’s
  `corner_radius`. Set `theme = "themes/nord.toml"` to import the bundled
  theme, or point to your own TOML file. A valid import takes precedence over
  inline colors and radius.
- `font` selects an installed font family. Leave it blank for the system
  GTK font family.

Theme and wallpaper paths accept absolute paths, `~/`, and paths relative to
`config.toml`. A missing or unreadable wallpaper leaves the solid background.

## Fedora RPM

```sh
sudo dnf copr enable washkinazy/vShell
sudo dnf install visor
```

The RPM installs `/usr/bin/visor`. Update a session command that points directly
to a local build before switching it to the packaged executable.
Example settings and the Nord theme are under `/usr/share/visor/`.

See [release and COPR setup](packaging/COPR.md).

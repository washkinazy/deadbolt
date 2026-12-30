# Visor

Visor is a local Wayland screen locker for Fedora and Niri. It creates a lock
surface on every output and keeps the lock active as displays are added or
removed. Enter your Unix account password to unlock. Backspace removes the
last character, and Escape clears the field.

## Local installation

Build with Rust 1.89 or newer, Just, and Fedora's `libxkbcommon-devel` package.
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
Visor does not initiate suspend.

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
theme = "themes/nord.toml"
font = ""
```

- `placement` moves the clock, date, and password field together. Use
  `"top"`, `"center"`, or `"bottom"`.
- `clock_format` accepts `"24h"` and `"12h"`. Both use local time.
- `wallpaper` defaults to the theme's solid background. Set a PNG or JPEG
  path to fill each display with a center crop.
- `theme` points to a TOML file. Copy the bundled Nord Dark theme to start
  your own. Set `[colors]` values with six-digit hex colors and use
  `[password].corner_radius` to adjust the password field radius.
- `font` selects an installed font family. Leave it blank for the system
  sans-serif font.

Theme and wallpaper paths accept absolute paths, `~/`, and paths relative to
`config.toml`. A missing or unreadable wallpaper leaves the solid background.

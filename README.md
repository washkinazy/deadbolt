# Deadbolt

Deadbolt is a local Wayland screen locker for Fedora and Niri. It creates a lock
surface on every output and keeps the lock active as displays are added or
removed. Enter your Unix account password to unlock. Backspace removes the
last character, and Escape clears the field. The outlined field shows a caret on
the output that has keyboard focus. Typing and Backspace follow the
compositor's repeat settings.

## Local development with Podman

Install Just and Podman on the host. The Fedora 45 development image supplies
Rust and the native build dependencies.

```sh
just check
just test
just build
```

The recipes reuse the image layers and keep Cargo downloads and build outputs
in `target/podman/`.

## Local installation

`just install` builds the release in Podman and installs it to
`~/.local/bin/deadbolt`. Deadbolt runs on the host and uses the GTK 4,
GTK4 Layer Shell, xkbcommon, and Linux-PAM runtime libraries, Fedora's root-owned
`/etc/pam.d/system-auth` stack, and installed sans-serif fonts.

```sh
just install
~/.local/bin/deadbolt lock
```

`deadbolt lock` returns success after Niri confirms the session is locked. The
worker keeps running until successful PAM authentication and account
validation. Repeated and concurrent lock requests can use the same worker.
Deadbolt connects to the named compositor socket from `WAYLAND_DISPLAY`.
The worker passes a verified Wayland connection to GTK and requires compositor
confirmation before reporting readiness. It disables client-side Wayland
tracing while it handles keyboard input. GTK sizes the lock surfaces to the
compositor's output configuration. Deadbolt does not initiate suspend.

Deadbolt supplies one password to PAM. Prompts that require additional responses,
such as password changes or a second manually entered token, are outside
the prototype's input flow. Deadbolt relies on the compositor for fail-closed
behavior if the worker exits unexpectedly.

Run `just uninstall` after unlocking to remove the local binary.

If you previously used Visor, move the `visor` settings directory to
`deadbolt` under your config root before installing. Update your idle
manager or lock shortcuts to call `deadbolt lock`.

## Appearance

`just install` creates `~/.config/deadbolt/config.toml` and
`~/.config/deadbolt/themes/nord.toml` if they are missing. If
`XDG_CONFIG_HOME` is an absolute path, Deadbolt uses that directory in place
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
- Deadbolt follows the system GTK theme when `theme` is empty and the inline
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

COPR builds packages for Fedora 45 and Rawhide.

```sh
sudo dnf copr enable washkinazy/wayland-utils
sudo dnf install deadbolt
```

The RPM installs `/usr/bin/deadbolt`. Update a session command that points directly
to a local build before switching it to the packaged executable.
Example settings and the Nord theme are under `/usr/share/deadbolt/`.

See [release and COPR setup](packaging/COPR.md).

# Deadbolt

Deadbolt is a Wayland screen locker for Fedora and Niri that follows your GTK 4
theme.

## Lock the screen

Run `deadbolt lock` from your Niri session or configure your idle manager to
call it. Deadbolt covers every display, including displays connected while
locked. Enter your Unix account password to unlock. Backspace removes the
last character and Escape clears the password field.

The command returns success after Niri confirms the lock. An idle manager such
as Vigil can use that result before suspending the system. The lock screen
stays up until PAM authenticates your password and validates your account.

## Appearance

Deadbolt reads `deadbolt/config.toml` under your config root. The default
location is `~/.config/deadbolt/config.toml`. Set an absolute
`XDG_CONFIG_HOME` to use a different root. Changes take effect on the next lock.

```toml
placement = "center"
clock_format = "24h"
wallpaper = ""
```

- Set `placement` to `"top"`, `"center"`, or `"bottom"` to move the clock,
  date, and password field together.
- Set `clock_format` to `"24h"` or `"12h"`. Both use local time.
- Set `wallpaper` to a PNG or JPEG file for a center-cropped background.
  An empty or unreadable wallpaper uses the theme’s solid background.

Wallpaper paths accept absolute paths, `~/`, and paths relative to
`config.toml`. The GTK 4 theme supplies the widget styling and font. Deadbolt
ignores legacy `theme`, `font`, `[colors]`, and `[password]` settings.

## Install from Fedora COPR

On Fedora 45 or Rawhide, enable the shared repository and install Deadbolt.

```sh
sudo dnf copr enable washkinazy/wayland-utils
sudo dnf install deadbolt
```

The RPM installs `/usr/bin/deadbolt`. Use that path for any idle-manager
command that explicitly points to the system package. The example config is
`/usr/share/deadbolt/config.example.toml`. See
[COPR publishing](packaging/COPR.md) for release and retry details.

## Local development with Podman

Install Just and Podman on the host. The Fedora 45 development image supplies
Rust and the native build dependencies.

```sh
just check
just test
just build
```

The recipes reuse image layers, Cargo downloads, and compilation outputs under
`target/podman/`. The compiled locker runs on the host. It uses the GTK 4,
GTK4 Layer Shell, xkbcommon, and Linux-PAM runtime libraries and Fedora’s
`/etc/pam.d/system-auth` stack. Deadbolt accepts one password per unlock attempt.

## Local installation

`just install` builds the release in Podman and installs it to
`~/.local/bin/deadbolt`. It creates a config file when one is missing.

```sh
just install
~/.local/bin/deadbolt lock
```

Run `just uninstall` after unlocking to remove the local binary and keep
your settings.

If you previously used Visor, move the `visor` settings directory to
`deadbolt` under your config root before installing. Update your idle
manager or lock shortcuts to call `deadbolt lock`.

# Waytumbler

Waytumbler is a Wayland screen locker for Fedora and Niri that follows your GTK 4
theme.

## Lock the screen

Run `waytumbler lock` from your Niri session or configure your idle manager to
call it. Waytumbler covers every display, including displays connected while
locked. Enter your Unix account password to unlock. Backspace removes the
last character and Escape clears the password field.

The command returns success after Niri confirms the lock. An idle manager such
as Vigil can use that result before suspending the system. The lock screen
stays up until PAM authenticates your password and validates your account.

## Appearance

Waytumbler reads `waytumbler/config.toml` under your config root. The default
location is `~/.config/waytumbler/config.toml`. Set an absolute
`XDG_CONFIG_HOME` to use a different root. Changes take effect on the next lock.

```toml
placement = "center"
clock_placement = "top"
clock_format = "24h"
# clock_font_size = 36
# password_font_size = 16
wallpaper = ""
wallpaper_dim = 0
```

- Set `placement` to `"top"`, `"center"`, or `"bottom"` to place the password
  field. The default is `"center"`.
- Set `clock_placement` to `"top"`, `"center"`, or `"bottom"` to place the
  clock and date independently. The default is the upper third of the screen.
  When both settings select the same area, the clock sits above the password field.
- Set `clock_format` to `"24h"` or `"12h"`. Both use local time.
- Set `clock_font_size` and `password_font_size` independently in points
  (up to `144`). The date scales with the clock. Leave either setting unset
  or set it to `0` to use the GTK theme's size. The theme supplies the font family.
- Set `wallpaper` to a PNG or JPEG file for a center-cropped background.
  An empty or unreadable wallpaper uses the theme’s solid background.
- Set `wallpaper_dim` to a percentage from `0` to `100`. The default is `0`.
  For a subtle dim, try `20`.

Wallpaper paths accept absolute paths, `~/`, and paths relative to
`config.toml`. The GTK 4 theme supplies the widget styling and font. Waytumbler
ignores legacy `theme`, `font`, `[colors]`, and `[password]` settings.

## Install from Fedora COPR

On Fedora 45 or Rawhide, enable the shared repository and install Waytumbler.

```sh
sudo dnf copr enable washkinazy/wayland-utils
sudo dnf install waytumbler
```

The RPM installs `/usr/bin/waytumbler`. Use that path for any idle-manager
command that explicitly points to the system package. The example config is
`/usr/share/waytumbler/config.example.toml`. See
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
`/etc/pam.d/system-auth` stack. Waytumbler accepts one password per unlock attempt.

## Local installation

`just install` builds the release in Podman and installs it to
`~/.local/bin/waytumbler`. It creates a config file when one is missing.

```sh
just install
~/.local/bin/waytumbler lock
```

Run `just uninstall` after unlocking to remove the local binary and keep
your settings.

When migrating from Deadbolt, copy the `deadbolt` settings directory to
`waytumbler` under your config root. After installing Waytumbler, update your
idle manager and lock shortcuts to call `waytumbler lock`. Test the new
command before removing the old package.

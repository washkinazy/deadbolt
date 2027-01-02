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
If startup or confirmation fails, Waytumbler exits with an error. In Vigil,
use `vigilctl status` to see the last action and any warnings. Treat a failed
confirmation as a reason to defer suspension.

Report suspected security issues through [private reporting](SECURITY.md).

## Appearance

Waytumbler reads `waytumbler/config.kdl` under your config root. The default
location is `~/.config/waytumbler/config.kdl`. Set an absolute
`XDG_CONFIG_HOME` to use a different root. Changes take effect on the next lock.

```kdl
date {
    time-format "24h"
    date-format "%A, %B %-d"
    placement "top"
    // font-size 36
}

prompt {
    placement "center"
    // font-size 16
}

wallpaper {
    image ""
    dim 0
}
```

- In `date`, set the time with `time-format "24h"`, `time-format "12h"`,
  or a custom strftime format like `"%H:%M"`. Use a strftime format for
  `date-format`. Both use local time.
- Set `placement` to `"top"`, `"center"`, or `"bottom"` in either `date`
  or `prompt`. By default, the clock and date sit in the upper third and
  the password entry is centered. When the settings select the same area,
  the clock sits above the password entry.
- Set `font-size` independently in `date` and `prompt` to choose sizes in
  points (up to `144`). The date scales with the clock. Omit either setting
  or use `0` for the GTK theme's size. The theme supplies the font family.
- Under `wallpaper`, set `image` to a PNG or JPEG file for a center-cropped
  background. An empty or unreadable image uses the theme's solid background.
  Set `dim` to a percentage from `0` to `100`. For a subtle dim, try `20`.

Wallpaper paths accept absolute paths, `~/`, and paths relative to the config
file. Waytumbler tries `config.kdl` first and can still read an existing
`config.toml` from the same directory.

## Install from Fedora COPR

On Fedora 45 or Rawhide, enable the shared repository and install Waytumbler.

```sh
sudo dnf copr enable washkinazy/wayland-utils
sudo dnf install waytumbler
```

The RPM installs `/usr/bin/waytumbler`. Use that path for any idle-manager
command that explicitly points to the system package. The example config is
`/usr/share/waytumbler/config.example.kdl`. See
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
`~/.local/bin/waytumbler`. It seeds `config.kdl` when there is no existing config.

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

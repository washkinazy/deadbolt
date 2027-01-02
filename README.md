# Waytumbler

Waytumbler is a Wayland screen locker for Fedora that follows your GTK 4 theme.

## Lock the screen

Run `waytumbler lock` from your Wayland session or configure your idle manager
to call it. The compositor must provide the Wayland session-lock protocol.
Waytumbler covers every display, including displays connected while locked.
Enter your Unix account password to unlock. Backspace removes the character
before the caret and Escape clears the password field.

The command returns success after the compositor confirms the lock. An idle
manager such as Vigil can use that result before suspending. The lock screen
stays up until PAM authenticates your password and validates your account.
If startup or confirmation fails, Waytumbler exits with an error. In Vigil,
use `vigilctl status` to see the last action and any warnings. Treat a failed
confirmation as a reason to defer suspension.

The lock lifecycle was tested on Niri 26.04, Umbriel 1.1.0, and Hyprland 0.57.2
in isolated sessions with synthetic authentication.

Report suspected security issues through [private reporting](SECURITY.md).

## Configure a lock shortcut

Point your compositor shortcut, desktop shell, and idle manager to the same
locker. Launch `waytumbler lock` in the active graphical session so it can use
that session's `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`. Repeated requests on that
display share the existing lock. The examples use `/usr/bin/waytumbler` from the
Fedora package. For a local install, use the full path to `~/.local/bin/waytumbler`.

**Niri**

Add a shortcut to your `binds` block.

```kdl
binds {
    Mod+Alt+L repeat=false { spawn "/usr/bin/waytumbler" "lock"; }
}
```

**Umbriel 1.1**

Add a shortcut to your `[keybinds]` table. If your desktop shell exposes a lock
action, configure it to run the same command. [Umbriel keybinds][umbriel-keybinds]

```toml
[keybinds]
"Mod+Alt+L" = { action = "spawn /usr/bin/waytumbler lock", repeat = false }
```

**Hyprland 0.57 (Lua)**

Add the shortcut to your Lua config. If your idle manager also starts
`hyprlock`, replace that command when switching lockers. [Hyprland binds][hyprland-binds]

```lua
hl.bind("SUPER + ALT + L", hl.dsp.exec_cmd("/usr/bin/waytumbler lock"))
```

[umbriel-keybinds]: https://github.com/noctalia-dev/umbriel/blob/v1.1.0/docs/user/keybinds.md
[hyprland-binds]: https://wiki.hypr.land/0.57.0/configuring/core/binds/

## Lock from a systemd user service

If Vigil runs as a systemd user service, launch Waytumbler in its own scope.
The lock command still waits for compositor confirmation, and the password
prompt can stay up if Vigil stops or restarts. Add this command and locker
selection to your existing Vigil `general` block.

```kdl
general {
    command "waytumbler-lock" "systemd-run" "--user" "--scope" "--quiet" "--" "/usr/bin/waytumbler" "lock"
    locker "waytumbler-lock"
}
```

Vigil's user service must inherit `WAYLAND_DISPLAY` from the graphical session.
The compositor shortcuts above can invoke Waytumbler directly.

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

The disposable lifecycle test uses a private PAM fixture. It defaults to Niri
with Xvfb and `xdotool`. The Umbriel and Hyprland paths use `wtype` for fixture
input. Both need a working Umbriel headless renderer, and the Hyprland test nests
under Umbriel.

```sh
python3 scripts/test-lock-lifecycle.py --compositor umbriel
python3 scripts/test-lock-lifecycle.py --compositor hyprland
```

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

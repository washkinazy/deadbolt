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

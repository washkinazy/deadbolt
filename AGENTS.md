# Working on Waytumbler

Waytumbler is a Rust and GTK 4 Wayland screen locker. Target Fedora 45 and
Rawhide with standalone Niri. Read [README.md](README.md) for the current
user commands and install paths.

- Keep application code here and personal settings, keybindings, and idle
  policy in the dotfiles repository. Preserve unrelated changes.
- Use `just install` for a local development build. Keep the binary name,
  config directory, RPM, documentation, and release metadata in sync.
- Leave licensing decisions to the project owner. Document tested environments.

## README conventions

- Start with the locker's purpose and supported desktop. Put lock controls,
  command behavior, and saved settings before development details.
- Give the Fedora RPM, Podman development, and local installation their own
  sections. Keep native build dependencies in the Containerfile and list
  the host runtime requirements where users need them.
- Link to [COPR publishing](packaging/COPR.md) for release automation and retries.

## Branch and review workflow

1. Use a feature branch with the `codex/` prefix for agent-created branches
   unless the user requests a different prefix. Keep follow-up fixes on the
   same branch.
2. Define scope, assumptions, and acceptance checks before implementing. For
   substantial PRs, use separate agents for planning and implementation where
   available and authorized.
3. Review the diff for correctness, security, and maintainability. Use separate
   agents for testing and final review where available and authorized. Fix
   findings and rerun affected checks.
4. Open a draft PR against `main` with a Conventional Commit title, change
   summary, and validation results. Mark it ready after the required `CI`
   check passes on the current head. Confirm the merge and sync local `main`.

Markdown-only changes use lightweight CI and skip builds, tests, Release Please,
and COPR. Mixed changes follow normal validation. Owner-authored PRs and
Cargo-only Dependabot PRs can auto-merge after validation. Release Please
updates version files and the changelog in a separate PR and publishes the
tagged release. Verify the COPR submission when publishing is enabled.

## Architecture and implementation

- Use the compositor's session-lock protocol and report readiness only after
  the compositor confirms the lock. Verify the named Wayland socket and pass
  the verified connection to the worker. Keep client-side Wayland tracing
  disabled while the worker handles keyboard input.
- Authenticate the current Unix account through the system PAM policy.
  Unlock only after successful authentication and account validation. On
  errors, fail closed.
- Keep password handling and FFI localized, wipe application-owned copies,
  and keep credentials out of logs, command arguments, and environment.
- Commit `Cargo.lock` and declare native build dependencies in the Containerfile.
  Use typed arguments for subprocesses. Document the invariants of any
  narrowly scoped exception to the first-party unsafe-code restriction.

## Validation

Use `just check`, `just test`, and `just build` for Podman-backed local checks.
Run the applicable formatting, Clippy, and documentation checks from CI.
Run `cargo audit --deny unsound --deny yanked` after dependency updates.
Report any blocked checks.

Use a private PAM fixture for authentication checks. Use an isolated
compositor for multiple-output, output-change, lock-confirmation, and
cancellation tests. Use a temporary home for installer tests and preserve the
live session and existing Vigil configuration.

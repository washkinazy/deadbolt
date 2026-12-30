# Working on Visor

Visor is a local Rust screen locker for Fedora and Niri. Read README.md for
the protocol, PAM policy, and command behavior. Follow Vigil's branch, review,
and validation pattern.

- Keep application code here and session startup and personal preferences in
  the dotfiles repository. Preserve unrelated work.
- For the local prototype, use `just install` to install to `~/.local/bin/visor`.
  Set up the remote repository and PR workflow after the prototype is stable.
  Add Fedora RPM and COPR publishing when the suite is ready for packaging.
- Do not select a license or claim compatibility with untested compositors.

## Branch and review workflow

1. Work on a feature branch. Use `codex/` for agent-created branches unless the
   user requests another prefix. Keep fixes on the same branch.
2. Read the affected code and define scope, assumptions, and acceptance checks.
   For substantial changes headed to a PR, assign planning and implementation
   to separate agents where available.
3. Test and review the diff for correctness, security, and maintainability.
   Assign testing and final audit to separate agents where available. Address
   findings and rerun the affected checks.
4. After the remote workflow is set up, open a draft PR against `main` with a
   Conventional Commit title, a change summary, and validation results. Mark it
   ready after the required checks pass on the reviewed head. If the base
   advances, update the branch and rerun validation. Confirm the merge and sync
   local `main` before calling the PR complete.

When CI is added, use a lightweight required check for Markdown-only PRs so
they can auto-merge. Skip builds, tests, Release Please, and COPR for
Markdown-only changes. Mixed changes retain normal validation. Release Please
will own version bumps once release automation is configured.

## Architecture and implementation

- Use the compositor's session-lock protocol and report readiness only after
  the compositor confirms the lock.
- Authenticate the current Unix account through system PAM. Unlock only after
  successful authentication and account validation. On errors, fail closed.
- Keep password handling and FFI localized, wipe application-owned copies,
  and keep credentials out of logs, command arguments, and environment.
- Keep `Cargo.lock` and document native dependencies. Use typed argument lists
  for subprocesses. Keep first-party Rust free of unsafe code unless an
  integration needs a narrowly scoped, reviewed exception with documented
  invariants.

## Validation

Run the checks appropriate to the change once the Rust project exists:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo build --workspace --locked --offline
cargo doc --workspace --no-deps --locked --offline
```

- Report missing tools, unavailable dependencies, and blocked checks. Run
  `cargo audit --deny unsound --deny yanked` after dependency updates. Keep
  RustSec auditing in CI when the hosted workflow is added.
- Test PAM credentials and denial with a private fixture. Test multiple outputs,
  output changes, lock confirmation, and cancellation behavior on an isolated
  compositor. Preserve the live session and existing Vigil configuration.

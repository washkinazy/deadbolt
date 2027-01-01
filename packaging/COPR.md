# Releases and COPR

Release Please updates `VERSION`, Cargo metadata, the release manifest, and
`packaging/deadbolt.spec`. Once the generated release PR merges, Actions queues
its `vX.Y.Z` tag for an SCM build in `washkinazy/wayland-utils`. COPR builds from the
tag using rpkg for Fedora 45 and Rawhide on x86-64. The build uses the network
to fetch locked crates.

The repository needs the `COPR_PUBLISH_ENABLED` variable set to `true`,
the existing `RELEASE_PLEASE_TOKEN`, and a `COPR_CONFIG`
Actions secret containing the COPR API client configuration for an account with
permission to build in `washkinazy/wayland-utils`. The workflow uses a private file for
these credentials and removes it on exit.

Cargo, code, and packaging changes run the Fedora build matrix, including RPM
build and package tests. Generated version-only PRs still validate release
metadata. Markdown-only changes use the fast check and skip release automation.

For a rebuild, run **Actions → Build COPR release** from main and enter an
existing release tag that includes this packaging. Actions confirms submission.
Check the COPR build for completion and published artifacts.

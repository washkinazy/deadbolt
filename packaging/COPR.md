# Waytumbler on Fedora COPR

Waytumbler builds for Fedora 45 and Rawhide on x86-64 in
[washkinazy/wayland-utils](https://copr.fedorainfracloud.org/coprs/washkinazy/wayland-utils/).

```sh
sudo dnf copr enable washkinazy/wayland-utils
sudo dnf install waytumbler
```

Release Please updates the version files and changelog. When it publishes a
`vX.Y.Z` tag, GitHub Actions verifies that the tag and package versions agree
and submits the tagged RPM spec to both chroots. The build fetches locked
Cargo dependencies. The repository uses `RELEASE_PLEASE_TOKEN` for releases and
`COPR_CONFIG` for submissions. Set `COPR_PUBLISH_ENABLED` to `true` to submit
builds from this repository.

Markdown-only changes use lightweight CI and skip version bumps and COPR.
Cargo, code, and packaging changes run the Fedora build and RPM checks.

To retry a published version, open **Actions → Build COPR release → Run
workflow** and enter the release tag. The job confirms submission. Follow the
COPR build to verify that both chroots published packages.

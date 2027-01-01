set positional-arguments

build_dir := if env("GITHUB_ACTIONS", "") == "true" { "target" } else { "target/podman/build" }

build: (_cargo "build" "--release" "--locked")

install: build
    set -eu; \
    case "${XDG_CONFIG_HOME:-}" in \
        /*) config_dir="$XDG_CONFIG_HOME/deadbolt" ;; \
        *) config_dir="$HOME/.config/deadbolt" ;; \
    esac; \
    seed_config() { \
        if [ ! -e "$2" ] && [ ! -L "$2" ]; then \
            (set -C; cat "$1" > "$2"); \
        fi; \
    }; \
    mkdir -p -- "$config_dir/themes"; \
    seed_config config.example.toml "$config_dir/config.toml"; \
    seed_config themes/nord.toml "$config_dir/themes/nord.toml"
    install -Dm755 "{{build_dir}}/release/deadbolt" "$HOME/.local/bin/deadbolt"

uninstall:
    rm -f -- "$HOME/.local/bin/deadbolt"

check: (_cargo "check" "--all-targets" "--locked")

test: (_cargo "test" "--locked")

[private]
_cargo *args:
    #!/usr/bin/env bash
    set -euo pipefail
    # GitHub Actions already runs the install check in a Fedora build container.
    if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
        CARGO_TARGET_DIR="$PWD/{{build_dir}}" exec cargo "$@"
    fi
    cache_dir="$PWD/target/podman"
    mkdir -p "$cache_dir/cargo" "$cache_dir/build"
    image=$(podman build --layers --quiet --tag localhost/deadbolt-dev:fedora45 .)
    exec podman run --rm --userns=keep-id \
        --volume "$PWD:/workspace:ro,z" \
        --volume "$cache_dir/cargo:/cargo:rw,z" \
        --volume "$cache_dir/build:/build:rw,z" \
        --workdir /workspace \
        --env CARGO_HOME=/cargo \
        --env CARGO_TARGET_DIR=/build \
        "$image" cargo "$@"

set positional-arguments

build_dir := if env("GITHUB_ACTIONS", "") == "true" { "target" } else { "target/podman/build" }

build: (_cargo "build" "--release" "--locked")

install: build
    set -eu; \
    case "${XDG_CONFIG_HOME:-}" in \
        /*) config_dir="$XDG_CONFIG_HOME/waytumbler" ;; \
        *) config_dir="$HOME/.config/waytumbler" ;; \
    esac; \
    seed_config() { \
        if [ ! -e "$2" ] && [ ! -L "$2" ]; then \
            (set -C; cat "$1" > "$2"); \
        fi; \
    }; \
    mkdir -p -- "$config_dir"; \
    if [ ! -e "$config_dir/config.toml" ] && [ ! -L "$config_dir/config.toml" ]; then \
        seed_config config.example.kdl "$config_dir/config.kdl"; \
    fi
    install -Dm755 "{{build_dir}}/release/waytumbler" "$HOME/.local/bin/waytumbler"

uninstall:
    rm -f -- "$HOME/.local/bin/waytumbler"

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
    image=$(podman build --layers --quiet --tag localhost/waytumbler-dev:fedora45 .)
    exec podman run --rm --userns=keep-id \
        --volume "$PWD:/workspace:ro,z" \
        --volume "$cache_dir/cargo:/cargo:rw,z" \
        --volume "$cache_dir/build:/build:rw,z" \
        --workdir /workspace \
        --env CARGO_HOME=/cargo \
        --env CARGO_TARGET_DIR=/build \
        "$image" cargo "$@"

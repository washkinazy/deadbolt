build:
    cargo build --release --locked --target-dir target

install: build
    set -eu; \
    case "${XDG_CONFIG_HOME:-}" in \
        /*) config_dir="$XDG_CONFIG_HOME/visor" ;; \
        *) config_dir="$HOME/.config/visor" ;; \
    esac; \
    seed_config() { \
        if [ ! -e "$2" ] && [ ! -L "$2" ]; then \
            (set -C; cat "$1" > "$2"); \
        fi; \
    }; \
    mkdir -p -- "$config_dir/themes"; \
    seed_config config.example.toml "$config_dir/config.toml"; \
    seed_config themes/nord.toml "$config_dir/themes/nord.toml"
    install -Dm755 target/release/visor "$HOME/.local/bin/visor"

uninstall:
    rm -f -- "$HOME/.local/bin/visor"

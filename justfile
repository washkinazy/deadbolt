build:
    cargo build --release --locked --target-dir target

install: build
    install -Dm755 target/release/visor "$HOME/.local/bin/visor"

uninstall:
    rm -f -- "$HOME/.local/bin/visor"

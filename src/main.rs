#![deny(unsafe_code)]

mod auth;
mod config;
mod lock;
mod panel;
mod session;
mod wallpaper;

use std::{env, process::ExitCode};

use anyhow::{Result, bail, ensure};

const HELP: &str = "\
Usage: waytumbler [lock]
       waytumbler --help
       waytumbler --version

Lock the current Wayland session and return after the compositor confirms it.
Enter your account password on the lock screen to unlock.";

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => session::Session::current()?.request(),
        [arg] if arg == "lock" => session::Session::current()?.request(),
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{HELP}");
            Ok(())
        }
        [arg] if arg == "--version" || arg == "-V" => {
            println!("waytumbler {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [arg] if arg == "--lock-worker" => {
            ensure!(
                env::var_os("WAYLAND_DEBUG").is_none(),
                "the Waytumbler lock worker requires Wayland debug tracing to be unset"
            );
            if let Some(claim) = session::Session::worker()?.claim()? {
                let auth = auth::Policy::system()?;
                lock::run(auth, claim)?;
            }
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if env::args_os()
                .nth(1)
                .is_some_and(|arg| arg == "--lock-worker")
            {
                session::report_startup_error(&error);
            }
            eprintln!("waytumbler: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "run only inside an isolated compositor with a private PAM fixture"]
fn compositor_fixture() -> Result<()> {
    use anyhow::Context;
    use std::io::{Read, Write};

    let directory =
        env::var_os("WAYTUMBLER_TEST_PAM_DIR").context("set WAYTUMBLER_TEST_PAM_DIR")?;
    if env::var_os("WAYLAND_SOCKET").is_none() {
        let mut command = std::process::Command::new(env::current_exe()?);
        command
            .args(["--exact", "--ignored", "compositor_fixture", "--nocapture"])
            .env_remove("WAYLAND_DEBUG");
        let session = session::Session::current()?;
        if env::var_os("WAYTUMBLER_TEST_REQUEST").is_some() {
            command
                .env_remove("WAYTUMBLER_TEST_REQUEST")
                .env_remove("WAYTUMBLER_TEST_START_GATE");
            return session.request_using(command);
        }
        let status = session.spawn_worker(&mut command)?.wait()?;
        ensure!(
            status.success(),
            "the private lock worker exited with {status}"
        );
        return Ok(());
    }
    let policy = auth::Policy::fixture(std::path::Path::new(&directory))?;
    let Some(claim) = session::Session::worker()?.claim()? else {
        return Ok(());
    };
    if env::var_os("WAYTUMBLER_TEST_START_GATE").is_some() {
        println!("Waytumbler fixture claimed the display");
        std::io::stdout().flush()?;
        let mut gate = [0];
        std::io::stdin().read_exact(&mut gate)?;
        ensure!(gate == *b"R", "invalid fixture start signal");
    }
    lock::run(policy, claim)
}

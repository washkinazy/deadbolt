use std::{
    collections::hash_map::DefaultHasher,
    env,
    fs::{self, File, OpenOptions, TryLockError},
    hash::{Hash, Hasher},
    io::{self, Read},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use rustix::process::getuid;
use wayland_client::Connection;

const CONFIRM_TIMEOUT: Duration = Duration::from_secs(7);
pub const READY: u8 = b'L';

pub struct Session {
    base: PathBuf,
    display: DisplaySocket,
}

impl Session {
    pub fn current() -> Result<Self> {
        ensure!(
            env::var_os("WAYLAND_SOCKET").is_none(),
            "Visor requires a named Wayland socket (WAYLAND_DISPLAY)"
        );
        let runtime = PathBuf::from(
            env::var_os("XDG_RUNTIME_DIR")
                .context("set XDG_RUNTIME_DIR to your session directory")?,
        );
        let metadata = runtime.metadata().context("inspect XDG_RUNTIME_DIR")?;
        ensure!(
            runtime.is_absolute()
                && metadata.is_dir()
                && metadata.uid() == getuid().as_raw()
                && metadata.mode() & 0o077 == 0,
            "Visor requires a private XDG_RUNTIME_DIR owned by the current user"
        );
        let name = env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
        let path = runtime.join(name);
        let display = DisplaySocket {
            identity: socket_identity(&path)?,
            path,
        };
        let mut hash = DefaultHasher::new();
        display.identity.hash(&mut hash);
        Ok(Self {
            base: runtime.join(format!("visor-{:016x}", hash.finish())),
            display,
        })
    }

    pub fn claim(&self) -> Result<Option<Claim>> {
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.base.with_extension("lock"))
            .context("open the Visor instance lock")?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Claim {
                _lock: lock,
                path: self.base.with_extension("sock"),
                display: self.display.clone(),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error).context("claim the Visor instance"),
        }
    }

    pub fn request(&self) -> Result<()> {
        let deadline = Instant::now() + CONFIRM_TIMEOUT;
        let path = self.base.with_extension("sock");
        if confirmed(&path, deadline)? {
            return self.display.verify();
        }

        let mut child = Command::new(env::current_exe()?)
            .arg("--lock-worker")
            .env_remove("WAYLAND_DEBUG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
            .context("start the Visor worker")?;

        while Instant::now() < deadline {
            if confirmed(&path, deadline)? {
                return self.display.verify();
            }
            if let Some(status) = child.try_wait()? {
                ensure!(status.success(), "the Visor worker exited with {status}");
            }
            // The compositor confirmation socket does not exist while the lock is pending.
            thread::sleep(Duration::from_millis(25));
        }
        bail!("the compositor did not confirm the Visor lock in time")
    }
}

#[derive(Clone)]
struct DisplaySocket {
    path: PathBuf,
    identity: (u64, u64),
}

impl DisplaySocket {
    fn verify(&self) -> Result<()> {
        ensure!(
            socket_identity(&self.path)? == self.identity,
            "the Wayland display socket changed during the lock request"
        );
        Ok(())
    }
}

fn socket_identity(path: &Path) -> Result<(u64, u64)> {
    let metadata = path
        .metadata()
        .context("inspect the Wayland display socket")?;
    ensure!(
        metadata.file_type().is_socket(),
        "the Wayland display path is not a socket"
    );
    Ok((metadata.dev(), metadata.ino()))
}

pub struct Claim {
    _lock: File,
    path: PathBuf,
    display: DisplaySocket,
}

impl Claim {
    pub fn connect(&self) -> Result<Connection> {
        let stream = UnixStream::connect(&self.display.path)
            .context("connect to the Wayland display socket")?;
        self.display.verify()?;
        Connection::from_socket(stream).context("connect to Wayland")
    }

    pub fn confirmed(&self) -> Result<ReadySocket> {
        remove_socket(&self.path)?;
        let listener = UnixListener::bind(&self.path).context("publish Visor lock confirmation")?;
        let socket = ReadySocket {
            listener,
            path: self.path.clone(),
        };
        socket.listener.set_nonblocking(true)?;
        Ok(socket)
    }
}

pub struct ReadySocket {
    pub listener: UnixListener,
    path: PathBuf,
}

impl Drop for ReadySocket {
    fn drop(&mut self) {
        let _ = remove_socket(&self.path);
    }
}

fn confirmed(path: &Path, deadline: Instant) -> Result<bool> {
    let mut stream = match UnixStream::connect(path) {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error).context("connect to the Visor confirmation socket"),
    };
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Ok(false);
    }
    stream.set_read_timeout(Some(timeout))?;
    let mut reply = [0];
    match stream.read_exact(&mut reply) {
        Ok(()) => {
            ensure!(reply == [READY], "invalid Visor lock confirmation");
            Ok(true)
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error).context("wait for Visor lock confirmation"),
    }
}

fn remove_socket(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_socket(),
                "the Visor socket path is already in use"
            );
            fs::remove_file(path).context("remove the stale Visor socket")
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("inspect the Visor socket"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_a_replacement_compositor_socket() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wayland-test");
        let original = UnixListener::bind(&path)?;
        let display = DisplaySocket {
            identity: socket_identity(&path)?,
            path: path.clone(),
        };
        display.verify()?;

        fs::rename(&path, directory.path().join("previous-wayland-test"))?;
        let replacement = UnixListener::bind(&path)?;
        assert!(display.verify().is_err());
        assert_ne!(display.identity, socket_identity(&path)?);
        drop((original, replacement));
        Ok(())
    }
}

use std::{
    collections::hash_map::DefaultHasher,
    env,
    ffi::OsStr,
    fs::{self, File, OpenOptions, TryLockError},
    hash::{Hash, Hasher},
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use rustix::process::getuid;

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
            "Waytumbler requires a named Wayland socket (WAYLAND_DISPLAY)"
        );
        Self::named()
    }

    #[allow(unsafe_code)]
    pub fn worker() -> Result<Self> {
        let fd = env::var("WAYLAND_SOCKET")
            .ok()
            .and_then(|fd| fd.parse::<i32>().ok())
            .filter(|&fd| fd >= 3)
            .context("the Waytumbler worker requires a verified Wayland descriptor")?;
        let session = Self::named()?;
        let identity = env::var("WAYTUMBLER_SOCKET_IDENTITY")
            .context("the Waytumbler worker requires the requesting compositor identity")?;
        session.display.verify_identity(&identity)?;
        // SAFETY: The worker is single threaded before GTK starts. A
        // successful fcntl establishes the fd is open, and we neither close
        // it nor transfer ownership while checking the peer.
        let inherited = unsafe {
            if libc::fcntl(fd, libc::F_GETFD) == -1 {
                return Err(io::Error::last_os_error())
                    .context("read the inherited Wayland descriptor");
            }
            BorrowedFd::borrow_raw(fd)
        };
        session.display.verify_connection(inherited)?;
        Ok(session)
    }

    fn named() -> Result<Self> {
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
            "Waytumbler requires a private XDG_RUNTIME_DIR owned by the current user"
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
            base: runtime.join(format!("waytumbler-{:016x}", hash.finish())),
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
            .context("open the Waytumbler instance lock")?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Claim {
                _lock: lock,
                path: self.base.with_extension("sock"),
                display: self.display.clone(),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error).context("claim the Waytumbler instance"),
        }
    }

    pub fn request(&self) -> Result<()> {
        let deadline = Instant::now() + CONFIRM_TIMEOUT;
        let path = self.base.with_extension("sock");
        if confirmed(&path, deadline)? {
            return self.display.verify();
        }

        let mut command = Command::new(env::current_exe()?);
        command
            .arg("--lock-worker")
            .env_remove("WAYLAND_DEBUG")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            // The locker command can finish while the worker remains active.
            .stderr(Stdio::null())
            .process_group(0);
        let mut child = self.spawn_worker(&mut command)?;

        while Instant::now() < deadline {
            if confirmed(&path, deadline)? {
                return self.display.verify();
            }
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success(),
                    "the Waytumbler worker exited with {status}"
                );
            }
            // The compositor confirmation socket does not exist while the lock is pending.
            thread::sleep(Duration::from_millis(25));
        }
        bail!("the compositor did not confirm the Waytumbler lock in time")
    }
    #[allow(unsafe_code)]
    pub fn spawn_worker(&self, command: &mut Command) -> Result<Child> {
        self.display.verify()?;
        let stream = UnixStream::connect(&self.display.path)
            .context("connect to the Wayland display socket")?;
        self.display.verify_connection(&stream)?;
        let fd = stream.as_raw_fd();
        ensure!(fd >= 3, "unexpected Wayland socket descriptor");
        command
            .env("WAYLAND_SOCKET", fd.to_string())
            .env("WAYTUMBLER_SOCKET_IDENTITY", self.display.identity_text());
        // SAFETY: The stream remains owned until spawn returns. fcntl is
        // async-signal-safe and changes only this descriptor in the child.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command.spawn().context("start the Waytumbler worker")
    }
}

#[derive(Clone)]
struct DisplaySocket {
    path: PathBuf,
    identity: (u64, u64),
}

impl DisplaySocket {
    fn identity_text(&self) -> String {
        let (device, inode) = self.identity;
        format!("{device}:{inode}")
    }

    fn verify_identity(&self, identity: &str) -> Result<()> {
        ensure!(
            self.identity_text() == identity,
            "the Wayland display socket changed during the lock request"
        );
        self.verify()
    }

    fn verify(&self) -> Result<()> {
        ensure!(
            socket_identity(&self.path)? == self.identity,
            "the Wayland display socket changed during the lock request"
        );
        Ok(())
    }
    fn verify_connection(&self, fd: impl AsFd) -> Result<()> {
        use rustix::net::{SocketAddrUnix, SocketType, getpeername, sockopt};

        ensure!(
            sockopt::socket_type(&fd)? == SocketType::STREAM,
            "the inherited Wayland descriptor is not a stream socket"
        );
        let peer = getpeername(&fd)?.context("the inherited Wayland socket is not connected")?;
        let peer = SocketAddrUnix::try_from(peer)
            .context("the inherited Wayland peer is not a Unix socket")?;
        let path = peer
            .path_bytes()
            .context("the inherited Wayland peer is not a named socket")?;
        ensure!(
            socket_identity(Path::new(OsStr::from_bytes(path)))? == self.identity,
            "the inherited Wayland descriptor points to a different compositor"
        );
        self.verify()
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
    pub fn verify_display(&self) -> Result<()> {
        self.display.verify()
    }

    pub fn confirmed(&self) -> Result<ReadySocket> {
        remove_socket(&self.path)?;
        let listener =
            UnixListener::bind(&self.path).context("publish Waytumbler lock confirmation")?;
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
        Err(error) => return Err(error).context("connect to the Waytumbler confirmation socket"),
    };
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Ok(false);
    }
    stream.set_read_timeout(Some(timeout))?;
    let mut reply = [0];
    match stream.read_exact(&mut reply) {
        Ok(()) => {
            ensure!(reply == [READY], "invalid Waytumbler lock confirmation");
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
        Err(error) => Err(error).context("wait for Waytumbler lock confirmation"),
    }
}

fn remove_socket(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_socket(),
                "the Waytumbler socket path is already in use"
            );
            fs::remove_file(path).context("remove the stale Waytumbler socket")
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("inspect the Waytumbler socket"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_rejects_replacement_after_inheriting_original_connection() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wayland-test");
        let _original = UnixListener::bind(&path)?;
        let parent = DisplaySocket {
            identity: socket_identity(&path)?,
            path: path.clone(),
        };
        let stream = UnixStream::connect(&path)?;

        fs::remove_file(&path)?;
        let _replacement = UnixListener::bind(&path)?;
        let worker = DisplaySocket {
            identity: socket_identity(&path)?,
            path,
        };
        // getpeername still points to the path, which now names the replacement.
        worker.verify_connection(stream)?;
        assert!(worker.verify_identity(&parent.identity_text()).is_err());
        Ok(())
    }

    #[test]
    fn inherited_socket_must_match_the_named_compositor() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wayland-test");
        let other = directory.path().join("wayland-other");
        let alias = directory.path().join("wayland-alias");
        let _listener = UnixListener::bind(&path)?;
        let _other_listener = UnixListener::bind(&other)?;
        std::os::unix::fs::symlink(&path, &alias)?;
        let display = DisplaySocket {
            identity: socket_identity(&alias)?,
            path: alias,
        };
        display.verify_connection(UnixStream::connect(&path)?)?;
        assert!(
            display
                .verify_connection(UnixStream::connect(&other)?)
                .is_err()
        );
        let (unnamed, _) = UnixStream::pair()?;
        assert!(display.verify_connection(unnamed).is_err());
        Ok(())
    }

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

use std::{
    collections::hash_map::DefaultHasher,
    env,
    ffi::OsStr,
    fs::{self, File, OpenOptions, TryLockError},
    hash::{Hash, Hasher},
    io::{self, Read},
    net::Shutdown,
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        net::{UnixDatagram, UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::{
        AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect, send,
        socket_with, sockopt,
    },
    process::getuid,
};

const CONFIRM_TIMEOUT: Duration = Duration::from_secs(7);
const RETRY_INTERVAL: Duration = Duration::from_millis(25);
const DIAGNOSTIC_SIZE: usize = 1024;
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
        let mut command = Command::new(env::current_exe()?);
        command.arg("--lock-worker");
        self.request_using(command)
    }

    pub(crate) fn request_using(&self, mut command: Command) -> Result<()> {
        let deadline = Instant::now() + CONFIRM_TIMEOUT;
        let path = self.base.with_extension("sock");
        if confirmed(&path, deadline)? {
            return self.verify_confirmation(deadline);
        }

        // A separate, bounded datagram channel lets the worker report startup
        // errors without keeping the caller's stdout or stderr pipes open.
        let (diagnostics, worker_diagnostics) =
            UnixDatagram::pair().context("open the Waytumbler startup diagnostics channel")?;
        diagnostics.set_nonblocking(true)?;
        worker_diagnostics.shutdown(Shutdown::Read)?;
        command
            .env_remove("WAYLAND_DEBUG")
            .stdin(Stdio::from(OwnedFd::from(worker_diagnostics)))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);

        let result = (|| {
            let mut child = self.start_worker(command, deadline)?;
            while Instant::now() < deadline {
                if confirmed(&path, deadline)? {
                    return self.verify_confirmation(deadline);
                }
                if let Some(status) = child.try_wait()? {
                    ensure!(
                        status.success(),
                        "the Waytumbler worker exited with {status}"
                    );
                }
                // The confirmation socket does not exist while locking is pending.
                pause_until(deadline);
            }
            bail!("the compositor did not confirm the Waytumbler lock in time")
        })();
        result.map_err(|error| match read_startup_error(&diagnostics) {
            Some(detail) => error.context(detail),
            None => error,
        })
    }

    fn verify_confirmation(&self, deadline: Instant) -> Result<()> {
        self.display.verify()?;
        remaining(deadline).context("verify the Waytumbler lock confirmation")?;
        Ok(())
    }

    fn start_worker(&self, mut command: Command, deadline: Instant) -> Result<Child> {
        let display = self.display.clone();
        let (reply, result) = mpsc::channel();
        // A slow executable load must not keep the requester waiting past
        // the same deadline used for socket connection and confirmation.
        thread::Builder::new()
            .name("waytumbler-startup".into())
            .spawn(move || {
                let worker = display.spawn_worker(&mut command, deadline);
                let _ = reply.send(worker);
            })
            .context("start the Waytumbler launcher thread")?;
        let budget = remaining(deadline).context("start the Waytumbler worker")?;
        result
            .recv_timeout(budget)
            .context("start the Waytumbler worker before the lock deadline")?
    }

    #[cfg(test)]
    pub fn spawn_worker(&self, command: &mut Command) -> Result<Child> {
        self.display
            .spawn_worker(command, Instant::now() + CONFIRM_TIMEOUT)
    }
}

#[derive(Clone)]
struct DisplaySocket {
    path: PathBuf,
    identity: (u64, u64),
}

impl DisplaySocket {
    #[allow(unsafe_code)]
    fn spawn_worker(&self, command: &mut Command, deadline: Instant) -> Result<Child> {
        self.verify()?;
        let stream =
            connect_until(&self.path, deadline).context("connect to the Wayland display socket")?;
        self.verify_connection(&stream)?;
        // Keep the existing blocking Wayland connection expected by GTK.
        stream.set_nonblocking(false)?;
        let fd = stream.as_raw_fd();
        ensure!(fd >= 3, "unexpected Wayland socket descriptor");
        command
            .env("WAYLAND_SOCKET", fd.to_string())
            .env("WAYTUMBLER_SOCKET_IDENTITY", self.identity_text());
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
        remaining(deadline).context("start the Waytumbler worker")?;
        command.spawn().context("start the Waytumbler worker")
    }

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

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "lock deadline elapsed",
        ));
    }
    Ok(timeout)
}

fn pause_until(deadline: Instant) {
    thread::sleep(
        deadline
            .saturating_duration_since(Instant::now())
            .min(RETRY_INTERVAL),
    );
}

fn wait_for_socket(fd: &impl AsFd, events: PollFlags, deadline: Instant) -> io::Result<()> {
    let mut fds = [PollFd::new(fd, events)];
    loop {
        let timeout = Timespec::try_from(remaining(deadline)?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) | Err(Errno::INTR) => continue,
            Ok(_) => return remaining(deadline).map(|_| ()),
            Err(error) => return Err(error.into()),
        }
    }
}

fn connect_until(path: &Path, deadline: Instant) -> io::Result<UnixStream> {
    let address = SocketAddrUnix::new(path)?;
    loop {
        remaining(deadline)?;
        let fd = socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
            None,
        )?;
        match connect(&fd, &address) {
            Ok(()) => {}
            Err(Errno::INPROGRESS) => {
                wait_for_socket(&fd, PollFlags::OUT, deadline)?;
                sockopt::socket_error(&fd)??;
            }
            // For nonblocking AF_UNIX sockets, Linux returns EAGAIN when
            // the listener cannot accept the connection yet.
            Err(Errno::AGAIN | Errno::INTR) => {
                pause_until(deadline);
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        remaining(deadline)?;
        return Ok(UnixStream::from(fd));
    }
}

pub(crate) fn report_startup_error(error: &anyhow::Error) {
    // Only application-owned startup errors go to this socket. The worker's
    // actual stderr stays disconnected, including during PAM authentication.
    let message = format!("{error:#}");
    let bytes = message.as_bytes();
    let _ = send(
        io::stdin(),
        &bytes[..bytes.len().min(DIAGNOSTIC_SIZE)],
        SendFlags::DONTWAIT | SendFlags::NOSIGNAL,
    );
}

fn read_startup_error(diagnostics: &UnixDatagram) -> Option<String> {
    let mut bytes = [0; DIAGNOSTIC_SIZE];
    let size = diagnostics.recv(&mut bytes).ok()?;
    Some(
        String::from_utf8_lossy(&bytes[..size])
            .escape_debug()
            .to_string(),
    )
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
    let mut stream = match connect_until(path, deadline) {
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
    read_confirmation(&mut stream, deadline)
}

fn read_confirmation(stream: &mut UnixStream, deadline: Instant) -> Result<bool> {
    let mut reply = [0];
    loop {
        wait_for_socket(stream, PollFlags::IN, deadline)
            .context("wait for Waytumbler lock confirmation")?;
        match stream.read(&mut reply) {
            Ok(0) => return Ok(false),
            Ok(_) => {
                remaining(deadline).context("read Waytumbler lock confirmation")?;
                ensure!(reply == [READY], "invalid Waytumbler lock confirmation");
                return Ok(true);
            }
            Err(error) => match error.kind() {
                io::ErrorKind::ConnectionReset => return Ok(false),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => continue,
                _ => return Err(error).context("read Waytumbler lock confirmation"),
            },
        }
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
    use std::io::Write;

    #[test]
    fn expired_deadline_prevents_connecting() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("not-created");
        let error = connect_until(&path, Instant::now()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        Ok(())
    }

    #[test]
    fn stalled_confirmation_uses_the_remaining_deadline() -> Result<()> {
        let (mut reader, _writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        let deadline = Instant::now() + Duration::from_millis(30);
        let error = read_confirmation(&mut reader, deadline).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::TimedOut
        );
        assert!(Instant::now() >= deadline);
        Ok(())
    }

    #[test]
    fn accepts_only_the_confirmation_byte_before_deadline() -> Result<()> {
        let (mut reader, mut writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        writer.write_all(&[0, READY])?;
        assert!(read_confirmation(&mut reader, Instant::now() + CONFIRM_TIMEOUT).is_err());
        assert!(read_confirmation(
            &mut reader,
            Instant::now() + CONFIRM_TIMEOUT
        )?);
        Ok(())
    }

    #[test]
    fn startup_diagnostics_do_not_require_a_launcher_pipe() -> Result<()> {
        let (requester, worker) = UnixDatagram::pair()?;
        requester.set_nonblocking(true)?;
        worker.shutdown(Shutdown::Read)?;
        worker.send(b"inspect display")?;
        assert_eq!(
            read_startup_error(&requester).as_deref(),
            Some(r"inspect display\u{1b}")
        );
        assert!(read_startup_error(&requester).is_none());
        Ok(())
    }

    #[test]
    fn request_reports_startup_failure_from_the_worker() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wayland-test");
        let _listener = UnixListener::bind(&path)?;
        let session = Session {
            base: directory.path().join("waytumbler"),
            display: DisplaySocket {
                identity: socket_identity(&path)?,
                path,
            },
        };
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'synthetic startup error' >&0; exit 1"]);
        let error = session.request_using(command).unwrap_err();
        assert!(format!("{error:#}").contains("synthetic startup error"));
        assert!(format!("{error:#}").contains("worker exited"));
        Ok(())
    }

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

//! A thread that sleeps until there is something to do: a connection's, until the server writes or
//! the client has something to send, or the one that plays a sound.

use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

/// Wakes a thread, which otherwise sleeps until what it watches is ready: what the client asks of
/// a connection goes out at once.
pub struct Wake(OwnedFd);

impl Wake {
    pub fn new() -> std::io::Result<Self> {
        // SAFETY: `eventfd` takes two integers and touches no memory of ours.
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `eventfd` just opened `fd`, and nothing else owns it.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub fn notify(&self) {
        let one = 1_u64;
        // SAFETY: `one` is the 8 bytes `write` reads, alive for the call; the descriptor is ours.
        unsafe { libc::write(self.0.as_raw_fd(), (&raw const one).cast(), 8) };
    }

    fn clear(&self) {
        let mut count = 0_u64;
        // SAFETY: `count` is the 8 bytes `read` writes, alive for the call; the descriptor is ours.
        unsafe { libc::read(self.0.as_raw_fd(), (&raw mut count).cast(), 8) };
    }

    /// Sleeps until `socket` can be read, `notify` was called, or `timeout` passes, if there is one.
    pub fn sleep(&self, socket: &TcpStream, timeout: Option<Duration>) {
        self.watch(&mut [awaited(socket, libc::POLLIN)], timeout);
    }

    /// Sleeps until one of `others` is ready, `notify` was called, or `timeout` passes, if there is
    /// one. Each says in its `revents` whether it is, and one below zero never is. False when the
    /// system refuses to watch them.
    pub fn watch(&self, others: &mut [libc::pollfd], timeout: Option<Duration>) -> bool {
        let mut fds = Vec::with_capacity(others.len() + 1);
        fds.push(awaited(&self.0, libc::POLLIN));
        fds.extend_from_slice(others);
        // Rounded up: a sleep that ended just before its time would be followed by one of 0 ms, and
        // so on until then.
        let millis = timeout.map_or(-1, |timeout| {
            let millis = timeout.as_nanos().div_ceil(1_000_000);
            millis.min(i32::MAX as u128) as i32
        });
        // SAFETY: the pointer and the length are those of `fds`, which nothing else uses during the
        // call, and `poll` writes inside it alone. It keeps no descriptor after it returns: one that
        // was closed meanwhile is only reported as such.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, millis) };
        if fds[0].revents != 0 {
            self.clear();
        }
        for (other, watched) in others.iter_mut().zip(&fds[1..]) {
            other.revents = if ready > 0 { watched.revents } else { 0 };
        }
        ready >= 0 || std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
    }
}

/// `fd` for [`Wake::watch`], until one of `events`. An error and the other side's end always count.
pub fn awaited(fd: &impl AsRawFd, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd: fd.as_raw_fd(),
        events,
        revents: 0,
    }
}

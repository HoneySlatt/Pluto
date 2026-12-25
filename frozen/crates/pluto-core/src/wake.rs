//! A connection's thread that sleeps until there is something to do: the server writes, or the
//! client has something to send.

use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

/// Wakes the thread of a connection, which otherwise sleeps until the server
/// writes: what the client queues goes out at once.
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
        let mut fds = [
            libc::pollfd {
                fd: socket.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.0.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // Rounded up: a sleep that ended just before its time would be followed by one of 0 ms, and
        // so on until then.
        let millis = timeout.map_or(-1, |timeout| {
            let millis = timeout.as_nanos().div_ceil(1_000_000);
            millis.min(i32::MAX as u128) as i32
        });
        // SAFETY: `fds` is the array of two `pollfd` that `poll` reads and writes, alive for the call.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, millis) };
        if fds[1].revents != 0 {
            self.clear();
        }
    }
}

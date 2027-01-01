//! Shared fixtures and harnesses for VNC Relay integration tests.

pub mod browser_port;
pub mod cdp;
pub mod dashboard_cdp;
pub mod dashboard_proxy;
pub mod distribution;
pub mod live;
pub mod log_reopen;
pub mod mmdb;
pub mod shutdown;
pub mod ticket;

/// Shared TCP socket setup for the local test fixtures.
pub mod loopback {
    use std::io;
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    // On Windows the first automatic allocation can fail when the cursor wraps
    // past a busy 65534 (microsoft/WSL#42170). Only retry with a fresh socket.
    pub(crate) fn ephemeral<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        const WSAENOBUFS: i32 = 10055;
        match open() {
            Err(error) if cfg!(windows) && error.raw_os_error() == Some(WSAENOBUFS) => open(),
            result => result,
        }
    }

    /// Use `browser_port::bind` instead when Chromium will open this port.
    pub fn bind() -> TcpListener {
        ephemeral(|| TcpListener::bind("127.0.0.1:0"))
            .unwrap_or_else(|error| panic!("bind 127.0.0.1: {error}"))
    }

    pub fn connect_timeout(port: u16, limit: Duration) -> io::Result<TcpStream> {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let deadline = Instant::now() + limit;
        ephemeral(|| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            TcpStream::connect_timeout(&address, remaining)
        })
    }

    /// One deadline for establishment, then an independent timeout per I/O.
    pub fn connect(port: u16, limit: Duration) -> io::Result<TcpStream> {
        let stream = connect_timeout(port, limit)?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        Ok(stream)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_windows_port_allocation_gets_a_second_attempt() {
            let mut calls = 0;
            let result = ephemeral(|| {
                calls += 1;
                match calls {
                    1 => Err(io::Error::from_raw_os_error(10055)),
                    2 => Ok(49152),
                    _ => panic!("unexpected extra allocation"),
                }
            });
            if cfg!(windows) {
                assert_eq!(result.unwrap(), 49152);
            } else {
                assert_eq!(result.unwrap_err().raw_os_error(), Some(10055));
            }
        }

        #[test]
        fn persistent_exhaustion_and_connection_refusal_are_reported() {
            for code in [10055, 10061] {
                let mut attempts = 0;
                let error = ephemeral::<()>(|| {
                    attempts += 1;
                    assert!(attempts <= 2);
                    Err(io::Error::from_raw_os_error(code))
                })
                .unwrap_err();
                assert_eq!(error.raw_os_error(), Some(code));
                assert_eq!(attempts, if cfg!(windows) && code == 10055 { 2 } else { 1 });
            }
        }
    }
}

//! The wire between an agent's `eva-mcp` and the worker: a Unix socket on
//! macOS. Windows has them too, but not for programs like these, so there it
//! is a port of this very machine (never reachable from the network) whose
//! number is written in the file the socket would be. Either way the file is
//! what both ends are told about, and every request carries the token.

use std::path::Path;

#[cfg(windows)]
pub use tokio::net::TcpStream as Stream;
#[cfg(unix)]
pub use tokio::net::UnixStream as Stream;

/// The worker's end, waiting for connections.
pub struct Listener {
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(windows)]
    inner: tokio::net::TcpListener,
}

impl Listener {
    /// Starts listening at `path`, which must not exist yet.
    ///
    /// # Errors
    /// The socket (or, on Windows, its file) could not be created.
    pub fn bind(path: &Path) -> std::io::Result<Listener> {
        #[cfg(unix)]
        return Ok(Listener { inner: tokio::net::UnixListener::bind(path)? });
        #[cfg(windows)]
        {
            let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            std::fs::write(path, port.to_string())?;
            Ok(Listener { inner: tokio::net::TcpListener::from_std(listener)? })
        }
    }

    /// The next connection.
    ///
    /// # Errors
    /// The system's own, when it stops accepting.
    pub async fn accept(&self) -> std::io::Result<Stream> {
        self.inner.accept().await.map(|(stream, _from)| stream)
    }
}

/// Connects to the worker listening at `path`.
///
/// # Errors
/// There is nobody there.
pub async fn connect(path: &Path) -> std::io::Result<Stream> {
    #[cfg(unix)]
    return Stream::connect(path).await;
    #[cfg(windows)]
    {
        let port: u16 = std::fs::read_to_string(path)?.trim().parse().map_err(std::io::Error::other)?;
        let stream = Stream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }
}

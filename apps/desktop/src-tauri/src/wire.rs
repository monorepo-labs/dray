//! The TCP connection under a socket to another server, kept in view so an
//! open one can be checked when the network moves.

use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{ready, Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::{Error, UrlError};
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Opens a WebSocket over a [`Wire`]. `connect_async` with a stream of our own,
/// which it has no way to take.
pub async fn open(url: &str) -> Result<crate::machines::Socket, Error> {
    // An `ssh -L` is the other end of a loopback connection, and it takes
    // everything at once however dead the road behind it.
    dial(url.into_client_request()?, None, true).await
}

/// [`open`] for a request of the caller's own. `tunnels` says a loopback
/// address may be one end of a tunnel, whose acknowledgements mean nothing.
pub async fn dial(request: Request, config: Option<WebSocketConfig>, tunnels: bool) -> Result<crate::machines::Socket, Error> {
    let uri = request.uri();
    let host = uri.host().ok_or(Error::Url(UrlError::NoHostName))?;
    let port = match (uri.port_u16(), uri.scheme_str()) {
        (Some(port), _) => port,
        (None, Some("wss")) => 443,
        (None, Some("ws")) => 80,
        _ => return Err(Error::Url(UrlError::UnsupportedUrlScheme)),
    };
    let tcp = TcpStream::connect((host.trim_matches(['[', ']']), port)).await?;
    // Without it a small frame after another waits for the server's delayed
    // ACK, ~40ms.
    tcp.set_nodelay(true)?;
    let far = !tunnels || tcp.peer_addr().is_ok_and(|a| !a.ip().is_loopback());
    let line = Line::of(&tcp, far);
    let wire = Wire { tcp, line };
    Ok(tokio_tungstenite::client_async_tls_with_config(request, wire, config, crate::machines::tls()).await?.0)
}

/// A TCP stream counting what passes through it.
pub struct Wire {
    tcp: TcpStream,
    line: Line,
}

impl Wire {
    pub fn line(&self) -> Line {
        self.line.clone()
    }

    /// A second handle on the connection, to look at what has arrived.
    #[cfg(all(test, unix))]
    pub fn handle(&self) -> std::net::TcpStream {
        std::os::fd::AsFd::as_fd(&self.tcp).try_clone_to_owned().unwrap().into()
    }
}

/// What can be told of a [`Wire`] while its socket is split and in use.
#[derive(Clone)]
pub struct Line {
    from: Option<SocketAddr>,
    read: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
    #[cfg(unix)]
    acks: Option<Arc<std::os::fd::OwnedFd>>,
}

impl Line {
    #[cfg_attr(not(unix), allow(unused_variables))]
    fn of(tcp: &TcpStream, acks: bool) -> Self {
        Self {
            from: tcp.local_addr().ok(),
            read: Arc::default(),
            written: Arc::default(),
            #[cfg(unix)]
            acks: std::os::fd::AsFd::as_fd(tcp).try_clone_to_owned().ok().filter(|fd| acks && unacked(fd).is_some()).map(Arc::new),
        }
    }

    /// Moves on any sign of life: a byte read, or one of ours acknowledged.
    /// Never frames, nor the pong alone: a long reply on a slow link is one
    /// frame, and a pong waits behind everything else the machine is sending.
    pub fn heard(&self) -> u64 {
        let read = self.read.load(Ordering::Relaxed);
        #[cfg(unix)]
        if let Some(left) = self.acks.as_deref().and_then(unacked) {
            return read.wrapping_add(self.written.load(Ordering::Relaxed)).wrapping_sub(left);
        }
        read
    }

    /// Whether [`heard`](Self::heard) counts acknowledgements, which a live
    /// line gives within a round trip or so.
    pub fn sees_acks(&self) -> bool {
        #[cfg(unix)]
        return self.acks.is_some();
        #[cfg(not(unix))]
        false
    }

    /// Whether this machine no longer holds the address the connection was
    /// made from, so nothing sent to it can arrive again.
    pub fn severed(&self) -> bool {
        self.from.is_some_and(gone)
    }
}

/// IPv4 alone: a v6 address refuses a bind for a moment while the system checks
/// it for duplicates, on an interface coming back with its connections intact.
fn gone(from: SocketAddr) -> bool {
    from.is_ipv4() && UdpSocket::bind((from.ip(), 0)).is_err_and(|e| e.kind() == ErrorKind::AddrNotAvailable)
}

/// Bytes written that the other end's TCP has not acknowledged, sent or not.
#[cfg(target_os = "linux")]
fn unacked(fd: &std::os::fd::OwnedFd) -> Option<u64> {
    let mut left: libc::c_int = 0;
    let answered = unsafe { libc::ioctl(std::os::fd::AsRawFd::as_raw_fd(fd), libc::TIOCOUTQ, &mut left) };
    (answered == 0).then_some(left as u64)
}

#[cfg(target_os = "macos")]
fn unacked(fd: &std::os::fd::OwnedFd) -> Option<u64> {
    let mut info: libc::tcp_connection_info = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of_val(&info) as libc::socklen_t;
    let fd = std::os::fd::AsRawFd::as_raw_fd(fd);
    let answered = unsafe { libc::getsockopt(fd, libc::IPPROTO_TCP, libc::TCP_CONNECTION_INFO, (&raw mut info).cast(), &mut size) };
    (answered == 0).then_some(info.tcpi_snd_sbbytes.into())
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn unacked(_: &std::os::fd::OwnedFd) -> Option<u64> {
    None
}

impl AsyncRead for Wire {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.tcp).poll_read(cx, buf))?;
        self.line.read.fetch_add((buf.filled().len() - before) as u64, Ordering::Relaxed);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Wire {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let wrote = ready!(Pin::new(&mut self.tcp).poll_write(cx, buf))?;
        self.line.written.fetch_add(wrote as u64, Ordering::Relaxed);
        Poll::Ready(Ok(wrote))
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        let wrote = ready!(Pin::new(&mut self.tcp).poll_write_vectored(cx, bufs))?;
        self.line.written.fetch_add(wrote as u64, Ordering::Relaxed);
        Poll::Ready(Ok(wrote))
    }

    fn is_write_vectored(&self) -> bool {
        self.tcp.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_shutdown(cx)
    }
}

/// A local address that refuses connections while the socket is held. Bound and
/// never listening, since a listener bound and dropped still takes connections
/// while a child another test is spawning holds its copy.
#[cfg(all(test, not(target_os = "macos")))]
pub(crate) fn unheard() -> (tokio::net::TcpSocket, std::net::SocketAddr) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let addr = socket.local_addr().unwrap();
    (socket, addr)
}

/// The same on macOS, which never answers a connection to a port only bound.
/// One already connected elsewhere refuses, and is as much in use.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn unheard() -> (Unheard, std::net::SocketAddr) {
    let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = std::net::TcpStream::connect(peer.local_addr().unwrap()).unwrap();
    let addr = held.local_addr().unwrap();
    (Unheard { held, _peer: peer }, addr)
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) struct Unheard {
    held: std::net::TcpStream,
    _peer: std::net::TcpListener,
}

#[cfg(all(test, target_os = "macos"))]
impl Unheard {
    /// Starts to listen at the address, let go only once the listener has it.
    pub(crate) fn listen(self, backlog: u32) -> io::Result<tokio::net::TcpListener> {
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.set_reuseaddr(true)?;
        socket.bind(self.held.local_addr()?)?;
        socket.listen(backlog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_gone_once_this_machine_does_not_hold_it() {
        assert!(!gone("127.0.0.1:4000".parse().unwrap()));
        // TEST-NET-1, which no machine holds.
        assert!(gone("192.0.2.1:4000".parse().unwrap()));
        assert!(!gone("[2001:db8::1]:4000".parse().unwrap()), "v6 is left to the ping");
    }

    #[tokio::test]
    async fn an_unheard_address_refuses_until_it_listens() {
        let (free, addr) = unheard();
        // Windows takes two seconds to refuse, where a dropped one takes over a minute.
        let asked = tokio::time::timeout(std::time::Duration::from_secs(4), TcpStream::connect(addr)).await;
        assert_eq!(asked.expect("left waiting").unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
        let _listener = free.listen(8).unwrap();
        TcpStream::connect(addr).await.unwrap();
    }

    /// Bytes `tcp` was sent that nobody has read off it yet.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn held(tcp: &TcpStream) -> u64 {
        let mut bytes: libc::c_int = 0;
        let answered = unsafe { libc::ioctl(std::os::fd::AsRawFd::as_raw_fd(tcp), libc::FIONREAD, &mut bytes) };
        assert_eq!(answered, 0);
        bytes as u64
    }

    /// Waits for `far` to hold `least` bytes, and for every byte it holds to
    /// be heard of: before any arrive the two agree on none. Judged against `far`
    /// and never for standing still: a kernel may fill the last gap in a full
    /// buffer long after the write stalled.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn settled(line: &Line, far: &TcpStream, least: u64) -> u64 {
        for _ in 0..500 {
            // In this order, as `far` may take more between the two.
            let heard = line.heard();
            let held = held(far);
            assert!(heard <= held, "heard {heard} bytes where the other end holds {held}");
            if heard == held && heard >= least {
                return heard;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("heard {} bytes of the {} the other end holds", line.heard(), held(far));
    }

    /// The other end reads nothing here, so only its TCP can answer.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_line_hears_its_bytes_acknowledged_and_no_more() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tcp = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (far, _) = listener.accept().await.unwrap();
        let line = Line::of(&tcp, true);
        let mut wire = Wire { tcp, line: line.clone() };
        assert!(line.sees_acks());
        wire.write_all(b"ping").await.unwrap();
        assert_eq!(settled(&line, &far, 4).await, 4);

        // Until it takes no more, which leaves bytes written and not arrived.
        let chunk = vec![0; 1 << 20];
        while tokio::time::timeout(std::time::Duration::from_millis(200), wire.write_all(&chunk)).await.is_ok() {}
        let heard = settled(&line, &far, 5).await;
        assert!(heard < line.written.load(Ordering::Relaxed));
        assert!(!Line::of(&wire.tcp, false).sees_acks());
    }
}

//! WebSocket sessions: the handshake, sending and receiving, and the events
//! the desktop app renders.
//!
//! A session owns one thread that keeps both halves of the socket. The
//! reader wakes up every [`POLL_INTERVAL`], picks up the messages the app
//! queued and then tries to read; tungstenite buffers partial frames across
//! those retries, so a read timeout never loses data. TLS uses native-tls
//! with certificates and hostnames unchecked, as the HTTP client does.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

/// How long the handshake may take before the connection is abandoned, when
/// the request does not set a timeout. The official app defaults to the same
/// 30 seconds.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// How often the reader wakes up to pick up outgoing messages.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The headers tungstenite sets itself; a request header with one of these
/// names would make the handshake invalid, so they are dropped.
const RESERVED_HEADERS: [&str; 5] = [
    "host",
    "connection",
    "upgrade",
    "sec-websocket-key",
    "sec-websocket-version",
];

/// A WebSocket connection attempt: the resolved URL and its headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WsConnectOptions {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// The keep-alive interval: a ping goes out this often. Zero disables it.
    pub keep_alive_ms: u64,
    /// How long the TCP connect and the handshake may take. `None` uses
    /// [`HANDSHAKE_TIMEOUT`]; `Some(0)` waits indefinitely, as the official
    /// app does for a timeout of zero.
    pub timeout_ms: Option<u64>,
}

/// Adds the scheme the official app assumes when a WebSocket URL has none:
/// `ws://` for a local address, `wss://` otherwise.
pub fn normalize_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.contains("://") || trimmed.is_empty() {
        return trimmed.to_string();
    }
    if trimmed.contains("localhost") || trimmed.contains("127.0.0.1") {
        format!("ws://{trimmed}")
    } else {
        format!("wss://{trimmed}")
    }
}

/// One message read from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsIncoming {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
}

impl WsIncoming {
    pub fn len(&self) -> usize {
        match self {
            WsIncoming::Text(text) => text.len(),
            WsIncoming::Binary(bytes)
            | WsIncoming::Ping(bytes)
            | WsIncoming::Pong(bytes) => bytes.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The payload as text for the message log: binary frames become a hex
    /// string, as the official app's history shows them.
    pub fn display(&self) -> String {
        match self {
            WsIncoming::Text(text) => text.clone(),
            WsIncoming::Binary(bytes) => hex::encode(bytes),
            WsIncoming::Ping(bytes) => format!("ping {}", hex::encode(bytes)),
            WsIncoming::Pong(bytes) => format!("pong {}", hex::encode(bytes)),
        }
    }
}

/// What a session reports to the app.
#[derive(Debug, Clone)]
pub enum WsEvent {
    /// The handshake finished; the socket is open. The handshake's status,
    /// response headers and duration feed the response pane's Headers tab,
    /// as the official app shows its upgrade response.
    Connected {
        url: String,
        status: u16,
        headers: Vec<(String, String)>,
        duration_ms: u128,
    },
    /// A message arrived from the server.
    Message(WsIncoming),
    /// The connection ended, by the app's request or by the server. `code`
    /// is the close code of a Close frame, when one was exchanged.
    Closed { code: Option<u16>, reason: String },
    /// The connection could not be opened.
    Failed(String),
    /// The connection broke after it opened; the session is gone.
    Error(String),
}

/// The messages the app sends over a live session.
enum WsCommand {
    Text(String),
    Binary(Vec<u8>),
    Ping,
    Close,
}

/// A live WebSocket session. Dropping it closes the connection.
pub struct WsSession {
    commands: Sender<WsCommand>,
    /// Whether the socket is still open, from the reader's point of view.
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl WsSession {
    /// Starts a session: the handshake runs on its own thread so a slow
    /// server never blocks the caller. Events and the wake-up callback tell
    /// the app what happened.
    pub fn connect(
        options: WsConnectOptions,
        events: Sender<WsEvent>,
        waker: impl Fn() + Send + 'static,
    ) -> Self {
        let (commands, queue) = mpsc::channel();
        let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let session_open = std::sync::Arc::clone(&open);
        std::thread::spawn(move || {
            let notify = waker;
            let started = Instant::now();
            match open_socket(&options) {
                Ok(handshake) => {
                    let _ = events.send(WsEvent::Connected {
                        url: options.url.clone(),
                        status: handshake.status,
                        headers: handshake.headers,
                        duration_ms: started.elapsed().as_millis(),
                    });
                    notify();
                    run(
                        handshake.socket,
                        queue,
                        &events,
                        &notify,
                        options.keep_alive_ms,
                    );
                }
                Err(error) => {
                    let _ = events.send(WsEvent::Failed(format!("{error:#}")));
                    notify();
                }
            }
            session_open.store(false, std::sync::atomic::Ordering::Relaxed);
        });
        Self { commands, open }
    }

    /// Whether the socket is open. The reader clears this when the
    /// connection ends, so the app can stop offering Disconnect.
    pub fn is_open(&self) -> bool {
        self.open.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn send_text(&self, text: String) -> Result<()> {
        self.commands
            .send(WsCommand::Text(text))
            .map_err(|_| anyhow!("the connection is closed"))
    }

    pub fn send_binary(&self, bytes: Vec<u8>) -> Result<()> {
        self.commands
            .send(WsCommand::Binary(bytes))
            .map_err(|_| anyhow!("the connection is closed"))
    }

    pub fn ping(&self) -> Result<()> {
        self.commands
            .send(WsCommand::Ping)
            .map_err(|_| anyhow!("the connection is closed"))
    }

    /// Asks the session to send a Close frame. The reader reports
    /// [`WsEvent::Closed`] when the socket has closed.
    pub fn close(&self) {
        let _ = self.commands.send(WsCommand::Close);
    }
}

impl Drop for WsSession {
    fn drop(&mut self) {
        let _ = self.commands.send(WsCommand::Close);
    }
}

/// The result of a successful handshake: the live socket and the server's
/// upgrade response, kept for the response pane.
struct Handshake {
    socket: tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    status: u16,
    headers: Vec<(String, String)>,
}

/// Opens the socket: the TCP connection, the TLS handshake for `wss` URLs,
/// then the WebSocket handshake with the request's headers.
fn open_socket(options: &WsConnectOptions) -> Result<Handshake> {
    let normalized = normalize_url(&options.url);
    let url = url::Url::parse(&normalized)
        .with_context(|| format!("invalid URL {}", options.url))?;
    let secure = match url.scheme() {
        "ws" => false,
        "wss" => true,
        other => bail!("unsupported URL scheme {other}"),
    };
    let host = url
        .host_str()
        .context("the URL has no host")?
        .to_string();
    let port = url
        .port_or_known_default()
        .unwrap_or(if secure { 443 } else { 80 });
    // `None` waits like the OS does; `Some(0)` in the request means the same,
    // as in the official app.
    let handshake_timeout = match options.timeout_ms {
        None => Some(HANDSHAKE_TIMEOUT),
        Some(0) => None,
        Some(ms) => Some(Duration::from_millis(ms)),
    };

    let mut request = normalized
        .as_str()
        .into_client_request()
        .context("building the WebSocket handshake")?;
    // A request may name several subprotocols on separate header lines, as
    // the official `.bru` headers section does. They become one comma
    // separated header; tungstenite validates the server's choice against
    // the first header value, so separate lines would fail a server that
    // picks any protocol but the first.
    let mut protocols: Vec<String> = Vec::new();
    for (name, value) in &options.headers {
        let lower = name.to_ascii_lowercase();
        if lower == "sec-websocket-protocol" {
            protocols.extend(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|protocol| !protocol.is_empty())
                    .map(str::to_string),
            );
            continue;
        }
        if RESERVED_HEADERS.contains(&lower.as_str()) {
            continue;
        }
        let header_name = name
            .parse::<tungstenite::http::HeaderName>()
            .with_context(|| format!("invalid header name {name}"))?;
        let header_value = value
            .parse::<tungstenite::http::HeaderValue>()
            .with_context(|| format!("invalid value for header {name}"))?;
        request.headers_mut().append(header_name, header_value);
    }
    if !protocols.is_empty() {
        let value = tungstenite::http::HeaderValue::from_str(&protocols.join(", "))
            .context("invalid Sec-WebSocket-Protocol header")?;
        request
            .headers_mut()
            .insert("sec-websocket-protocol", value);
    }

    let addresses = (host.as_str(), port)
        .to_socket_addrs()
        .with_context(|| format!("resolving {host}:{port}"))?;
    let mut stream = None;
    let mut last_error: Option<std::io::Error> = None;
    for address in addresses {
        let attempt = match handshake_timeout {
            Some(timeout) => TcpStream::connect_timeout(&address, timeout),
            None => TcpStream::connect(address),
        };
        match attempt {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last_error = Some(error),
        }
    }
    let Some(stream) = stream else {
        let reason = last_error
            .map(|error| error.to_string())
            .unwrap_or_else(|| "no address resolved".to_string());
        bail!("connecting to {host}:{port} failed: {reason}");
    };
    stream.set_read_timeout(handshake_timeout)?;
    stream.set_write_timeout(handshake_timeout)?;
    stream.set_nodelay(true).ok();

    let stream = if secure {
        let connector = native_tls::TlsConnector::builder()
            // Intranet servers use self-signed certificates and mismatched
            // hostnames; TLS is intentionally not verified, as for HTTP.
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .build()
            .context("creating the TLS connector")?;
        let tls = connector
            .connect(&host, stream)
            .with_context(|| format!("the TLS handshake with {host} failed"))?;
        MaybeTlsStream::NativeTls(tls)
    } else {
        MaybeTlsStream::Plain(stream)
    };
    let (socket, response) = tungstenite::client(request, stream)
        .map_err(|error| anyhow!("the WebSocket handshake failed: {error}"))?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    // Reads now wake up regularly so queued outgoing messages go out.
    if let Some(tcp) = tcp_stream(socket.get_ref()) {
        tcp.set_read_timeout(Some(POLL_INTERVAL))?;
    }
    Ok(Handshake {
        socket,
        status,
        headers,
    })
}

/// The TCP stream under a plain or TLS connection.
fn tcp_stream(stream: &MaybeTlsStream<TcpStream>) -> Option<&TcpStream> {
    match stream {
        MaybeTlsStream::Plain(stream) => Some(stream),
        MaybeTlsStream::NativeTls(tls) => Some(tls.get_ref()),
        _ => None,
    }
}

/// The session loop: drain the queued commands, read what the server sent,
/// and ping on the keep-alive interval.
fn run(
    mut socket: tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    commands: Receiver<WsCommand>,
    events: &Sender<WsEvent>,
    notify: &dyn Fn(),
    keep_alive_ms: u64,
) {
    let keep_alive = Duration::from_millis(keep_alive_ms);
    let mut last_ping = Instant::now();
    loop {
        loop {
            match commands.try_recv() {
                Ok(WsCommand::Text(text)) => {
                    if let Err(error) = socket.send(Message::text(text)) {
                        report_error(events, notify, format!("{error}"));
                        return;
                    }
                }
                Ok(WsCommand::Binary(bytes)) => {
                    if let Err(error) = socket.send(Message::binary(bytes)) {
                        report_error(events, notify, format!("{error}"));
                        return;
                    }
                }
                Ok(WsCommand::Ping) => {
                    if let Err(error) = socket.send(Message::Ping(Vec::new().into())) {
                        report_error(events, notify, format!("{error}"));
                        return;
                    }
                }
                Ok(WsCommand::Close) => {
                    // A normal closure, as the official client sends: code
                    // 1000 with a reason the response pane can show. The
                    // close handshake finishes on the reads below.
                    let frame = tungstenite::protocol::CloseFrame {
                        code: tungstenite::protocol::frame::coding::CloseCode::Normal,
                        reason: "Client initiated close".into(),
                    };
                    let _ = socket.close(Some(frame));
                    let _ = socket.flush();
                    report_end(
                        events,
                        notify,
                        Some(1000),
                        "Client initiated close".to_string(),
                    );
                    return;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // The app dropped the session.
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    return;
                }
            }
        }

        if !keep_alive.is_zero() && last_ping.elapsed() >= keep_alive {
            let _ = socket.send(Message::Ping(Vec::new().into()));
            last_ping = Instant::now();
        }

        match socket.read() {
            Ok(Message::Text(text)) => {
                send_event(events, notify, WsEvent::Message(WsIncoming::Text(text.to_string())));
            }
            Ok(Message::Binary(bytes)) => {
                send_event(events, notify, WsEvent::Message(WsIncoming::Binary(bytes.to_vec())));
            }
            Ok(Message::Ping(payload)) => {
                // tungstenite queued the pong reply; flush it out now.
                let _ = socket.flush();
                send_event(events, notify, WsEvent::Message(WsIncoming::Ping(payload.to_vec())));
            }
            Ok(Message::Pong(payload)) => {
                send_event(events, notify, WsEvent::Message(WsIncoming::Pong(payload.to_vec())));
            }
            Ok(Message::Close(frame)) => {
                let (code, reason) = match frame {
                    Some(frame) => (
                        Some(u16::from(frame.code)),
                        frame.reason.as_str().to_string(),
                    ),
                    None => (None, String::new()),
                };
                // Send our half of the close handshake.
                let _ = socket.flush();
                report_end(events, notify, code, reason);
                return;
            }
            Ok(Message::Frame(_)) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                report_end(events, notify, None, String::new());
                return;
            }
            Err(error) => {
                // A connection that broke after it opened is an error the
                // pane shows in red, as the official client does.
                report_error(events, notify, format!("{error}"));
                return;
            }
        }
    }
}

fn send_event(events: &Sender<WsEvent>, notify: &dyn Fn(), event: WsEvent) {
    let _ = events.send(event);
    notify();
}

fn report_end(events: &Sender<WsEvent>, notify: &dyn Fn(), code: Option<u16>, reason: String) {
    send_event(events, notify, WsEvent::Closed { code, reason });
}

fn report_error(events: &Sender<WsEvent>, notify: &dyn Fn(), error: String) {
    send_event(events, notify, WsEvent::Error(error));
}

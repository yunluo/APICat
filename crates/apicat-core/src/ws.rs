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
    /// Verify the server certificate against the system store. Off by
    /// default, as for HTTP: intranet servers use self-signed certificates.
    pub verify_tls: bool,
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
            WsIncoming::Binary(bytes) | WsIncoming::Ping(bytes) | WsIncoming::Pong(bytes) => {
                bytes.len()
            }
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
    let url =
        url::Url::parse(&normalized).with_context(|| format!("invalid URL {}", options.url))?;
    let secure = match url.scheme() {
        "ws" => false,
        "wss" => true,
        other => bail!("unsupported URL scheme {other}"),
    };
    let host = url.host_str().context("the URL has no host")?.to_string();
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

    // The proxy the environment or the system names for this kind of target.
    // An `http` proxy is reached with a CONNECT tunnel; `https` and `socks`
    // proxies in the variables are named in the error, not silently skipped.
    let proxy = proxy_route(secure, &host)?;
    let stream = match proxy.as_ref() {
        Some(proxy) => {
            let mut tcp = connect_direct(&proxy.host, proxy.port, handshake_timeout)?;
            connect_tunnel(&mut tcp, proxy, &host, port, handshake_timeout)?;
            tcp
        }
        None => connect_direct(&host, port, handshake_timeout)?,
    };

    let stream = if secure {
        let connector = native_tls::TlsConnector::builder()
            // Intranet servers use self-signed certificates and mismatched
            // hostnames, so verification is off unless the global preference
            // or the request turns it on, as for HTTP.
            .danger_accept_invalid_certs(!options.verify_tls)
            .danger_accept_invalid_hostnames(!options.verify_tls)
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

/// An `http` proxy the environment or the system names, reached with a
/// CONNECT tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProxyRoute {
    host: String,
    port: u16,
    /// Basic credentials from the proxy URL's userinfo, if any.
    auth: Option<(String, String)>,
}

/// The proxy for a `ws`/`wss` target, resolved the way reqwest resolves it
/// for HTTP: the environment variables first — `HTTPS_PROXY` for `wss`,
/// `HTTP_PROXY` for `ws`, `ALL_PROXY` as the fallback — then the Windows
/// Internet Settings. `NO_PROXY` excludes hosts, or the Windows override
/// list when the proxy came from the system. An `https` or `socks` proxy is
/// named in the error instead of being silently ignored.
fn proxy_route(secure: bool, host: &str) -> Result<Option<ProxyRoute>> {
    let (specific, all) = if secure {
        (["HTTPS_PROXY", "https_proxy"], ["ALL_PROXY", "all_proxy"])
    } else {
        (["HTTP_PROXY", "http_proxy"], ["ALL_PROXY", "all_proxy"])
    };
    let mut raw = None;
    for names in [specific, all] {
        for name in names {
            if let Ok(value) = std::env::var(name) {
                if !value.trim().is_empty() {
                    raw = Some((name, value));
                    break;
                }
            }
        }
        if raw.is_some() {
            break;
        }
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut route = match raw {
        Some((name, value)) => Some(parse_proxy_url(&value, name)?),
        None => None,
    };
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut bypass_list = std::env::var("NO_PROXY")
        .ok()
        .or_else(|| std::env::var("no_proxy").ok());
    if route.is_none() {
        #[cfg(windows)]
        {
            if let Some((proxy, overrides)) = windows_proxy(secure) {
                route = Some(proxy);
                if bypass_list.is_none() {
                    bypass_list = overrides;
                }
            }
        }
    }
    match route {
        Some(_) if host_is_bypassed(host, bypass_list.as_deref()) => Ok(None),
        Some(route) => Ok(Some(route)),
        None => Ok(None),
    }
}

/// Parses a proxy URL from an environment variable: only `http` proxies are
/// supported, with optional userinfo and port.
fn parse_proxy_url(value: &str, name: &str) -> Result<ProxyRoute> {
    let trimmed = value.trim();
    // A bare `host:port` looks like a scheme to `Url::parse`, so only treat
    // the input as a URL when it carries an explicit `://`.
    let text = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let url = url::Url::parse(&text)
        .with_context(|| format!("invalid proxy address in {name}: {value}"))?;
    match url.scheme() {
        "http" => {}
        other => {
            bail!("the {other} proxy in {name} is not supported for WebSocket; use an http proxy")
        }
    }
    let host = url.host_str().context("the proxy address has no host")?;
    let port = url.port_or_known_default().unwrap_or(80);
    let auth = match (url.username(), url.password()) {
        (user, Some(pass)) if !user.is_empty() => Some((user.to_string(), pass.to_string())),
        _ => None,
    };
    Ok(ProxyRoute {
        host: host.to_string(),
        port,
        auth,
    })
}

/// The Windows proxy settings, as reqwest reads them: `ProxyEnable` gates
/// `ProxyServer`, which is either one `host:port` for all protocols or
/// per-protocol `scheme=host:port` pairs separated by semicolons. The
/// `ProxyOverride` list comes back for the bypass check.
#[cfg(windows)]
fn windows_proxy(secure: bool) -> Option<(ProxyRoute, Option<String>)> {
    let settings = windows_registry::CURRENT_USER
        .open("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    if settings.get_u32("ProxyEnable").unwrap_or(0) == 0 {
        return None;
    }
    let server = settings.get_string("ProxyServer").ok()?;
    let entry = if server.contains('=') {
        let wanted: &[&str] = if secure {
            &["https", "secure"]
        } else {
            &["http"]
        };
        wanted.iter().find_map(|scheme| {
            server.split(';').find_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                name.trim()
                    .eq_ignore_ascii_case(scheme)
                    .then(|| value.trim().to_string())
            })
        })?
    } else {
        server.trim().to_string()
    };
    if entry.is_empty() {
        return None;
    }
    // A bare host means the proxy's default HTTP port.
    let (host, port) = match entry.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().unwrap_or(80)),
        None => (entry.as_str(), 80),
    };
    if host.is_empty() {
        return None;
    }
    let overrides = settings.get_string("ProxyOverride").ok();
    Some((
        ProxyRoute {
            host: host.to_string(),
            port,
            auth: None,
        },
        overrides,
    ))
}

/// Whether `host` matches an entry of a `NO_PROXY`-style list: `*` matches
/// everything, `<local>` means hosts without a dot, and the rest match the
/// host exactly or as a domain suffix. `None` or an empty list excludes
/// nothing.
fn host_is_bypassed(host: &str, list: Option<&str>) -> bool {
    let Some(list) = list else {
        return false;
    };
    let host = host.trim_start_matches('.').to_ascii_lowercase();
    for entry in list.split([',', ';']) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        if entry == "*" {
            return true;
        }
        if entry.eq_ignore_ascii_case("<local>") {
            if !host.contains('.') {
                return true;
            }
            continue;
        }
        let entry = entry.trim_start_matches('.').to_ascii_lowercase();
        // The Windows override list allows a trailing star: `127.*` matches
        // everything that starts with `127.`.
        match entry.strip_suffix('*') {
            Some(prefix) if host.starts_with(prefix) => return true,
            _ => {}
        }
        if host == entry || host.ends_with(&format!(".{entry}")) {
            return true;
        }
    }
    false
}

/// The plain TCP connection: direct when no proxy applies, with the same
/// address iteration and timeouts as before.
fn connect_direct(host: &str, port: u16, handshake_timeout: Option<Duration>) -> Result<TcpStream> {
    let addresses = (host, port)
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
    Ok(stream)
}

/// TCP to the proxy, then a CONNECT tunnel to `host:port`; the socket now
/// carries the target's bytes, so the TLS and WebSocket handshakes run over
/// it unchanged.
fn connect_tunnel(
    tcp: &mut TcpStream,
    proxy: &ProxyRoute,
    host: &str,
    port: u16,
    handshake_timeout: Option<Duration>,
) -> Result<()> {
    use base64::Engine as _;
    use std::io::{Read, Write};
    tcp.set_read_timeout(handshake_timeout)?;
    tcp.set_write_timeout(handshake_timeout)?;
    tcp.set_nodelay(true).ok();
    let authority = format!("{host}:{port}");
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some((user, pass)) = &proxy.auth {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        request.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    request.push_str("\r\n");
    tcp.write_all(request.as_bytes())
        .context("sending the CONNECT request to the proxy")?;
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = tcp
            .read(&mut chunk)
            .context("reading the CONNECT response")?;
        if read == 0 {
            bail!("the proxy closed the connection during CONNECT");
        }
        response.extend_from_slice(&chunk[..read]);
        if response.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if response.len() > 8192 {
            bail!("the CONNECT response is too long");
        }
    }
    let head = String::from_utf8_lossy(&response);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("");
    if status != "200" {
        let reason = head.lines().next().unwrap_or("empty response");
        bail!("the CONNECT tunnel to {authority} failed: {reason}");
    }
    Ok(())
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
                send_event(
                    events,
                    notify,
                    WsEvent::Message(WsIncoming::Text(text.to_string())),
                );
            }
            Ok(Message::Binary(bytes)) => {
                send_event(
                    events,
                    notify,
                    WsEvent::Message(WsIncoming::Binary(bytes.to_vec())),
                );
            }
            Ok(Message::Ping(payload)) => {
                // tungstenite queued the pong reply; flush it out now.
                let _ = socket.flush();
                send_event(
                    events,
                    notify,
                    WsEvent::Message(WsIncoming::Ping(payload.to_vec())),
                );
            }
            Ok(Message::Pong(payload)) => {
                send_event(
                    events,
                    notify,
                    WsEvent::Message(WsIncoming::Pong(payload.to_vec())),
                );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_url_with_userinfo_port_and_scheme_parses() {
        let route =
            parse_proxy_url("http://user:pass@10.0.0.1:3128", "HTTPS_PROXY").expect("parses");
        assert_eq!(route.host, "10.0.0.1");
        assert_eq!(route.port, 3128);
        assert_eq!(route.auth, Some(("user".to_string(), "pass".to_string())));
        let bare = parse_proxy_url("proxy.internal:8080", "HTTP_PROXY").expect("parses");
        assert_eq!(bare.port, 8080);
        assert_eq!(bare.auth, None);
    }

    #[test]
    fn a_non_http_proxy_is_named_in_the_error() {
        let error = parse_proxy_url("socks5://10.0.0.1:1080", "ALL_PROXY").expect_err("rejected");
        assert!(error.to_string().contains("socks5"));
    }

    #[test]
    fn bypass_lists_match_exact_suffix_wildcard_and_local() {
        let list = "example.com, .sub.domain, 127.*, <local>";
        assert!(host_is_bypassed("example.com", Some(list)));
        assert!(host_is_bypassed("EXAMPLE.com", Some(list)));
        assert!(!host_is_bypassed("notexample.com", Some(list)));
        assert!(host_is_bypassed("a.sub.domain", Some(list)));
        assert!(!host_is_bypassed("sub.domain.evil", Some(list)));
        assert!(host_is_bypassed("127.0.0.1", Some(list)));
        assert!(!host_is_bypassed("10.0.0.1", Some(list)));
        assert!(host_is_bypassed("myserver", Some(list)));
        assert!(!host_is_bypassed("myserver.corp", Some(list)));
        assert!(host_is_bypassed("anything.host", Some("*")));
        assert!(!host_is_bypassed("anything.host", Some("")));
        assert!(!host_is_bypassed("anything.host", None));
    }
}

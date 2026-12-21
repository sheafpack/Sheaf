//! Fetch Sheaf repositories and packs over HTTPS, optionally through a
//! SOCKS5 proxy: Tor via Orbot (Android), Tor Browser or the `tor`
//! service, which also reaches `.onion` addresses. Tor is not built in
//! (PLAN.md D24): those apps already handle bridges for places where Tor
//! is blocked, and Orbot's VPN mode needs no proxy setting at all.
//!
//! It also sends API requests ([`Fetcher::call`]) under the same rules:
//! https, Tor when chosen, nothing identifying.
//!
//! This crate is transport only. Integrity never depends on it (SPEC §9,
//! PLAN.md D8): catalogues and packs are verified by `sheaf-pack` against
//! the user's trust store, wherever they came from. What the network
//! layer adds is privacy (TLS; a Tor proxy hides who is asking) and early
//! rejection: downloads are capped, and checked against the size and
//! SHA-256 the signed catalogue lists while they stream.
//!
//! - HTTPS uses the system's trusted certificates (on Android, read from
//!   the Conscrypt module and `/system/etc/security/cacerts`). No
//!   certificate bundle is shipped.
//! - Plain `http://` is refused except for `.onion` addresses (Tor
//!   encrypts and authenticates them) and the local machine, unless the
//!   caller explicitly allows it.
//! - Through a proxy, host names are sent to the proxy unresolved
//!   (like `socks5h`), so lookups don't leak outside Tor.
//! - Requests carry a generic `User-Agent` and nothing that identifies
//!   the user or the device.
//!
//! The API is blocking (each [`Fetcher`] owns a small async runtime), so
//! apps call it from a background thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Full};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{self, RootCertStore};
use url::Url;

pub use rustls_pki_types::CertificateDer;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a usable address: {0}")]
    Url(String),
    #[error("refusing plain http to {0}: it is not private. Use https, a .onion address, or allow http explicitly")]
    Insecure(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("secure connection failed: {0}")]
    Tls(String),
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("the server answered {status} for {url}")]
    Status { status: u16, url: String },
    #[error("too many redirects from {0}")]
    Redirects(String),
    #[error("the download is larger than allowed ({0} bytes)")]
    TooLarge(u64),
    #[error("the download does not match the signed catalogue (expected {expected}, got {got}): it was altered or swapped")]
    Mismatch { expected: String, got: String },
    #[error("the server answered {status} for {url}: {message}")]
    Refused { status: u16, url: String, message: String },
    #[error("timed out")]
    Timeout,
    #[error("could not connect through the proxy at {proxy} (is Orbot or Tor running?): {msg}")]
    Proxy { proxy: String, msg: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// How to fetch.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Connect through this SOCKS5 proxy (e.g. Tor: `127.0.0.1:9050` for
    /// Orbot or the tor service, `127.0.0.1:9150` for Tor Browser).
    /// `None`: connect directly.
    pub proxy: Option<std::net::SocketAddr>,
    /// Allow plain http to ordinary hosts (not recommended).
    pub allow_http: bool,
    /// Extra trusted certificates (tests, or a self-hosted repository).
    pub extra_roots: Vec<CertificateDer<'static>>,
    /// Connect timeout and the longest silence while downloading.
    /// Default: 60 s (90 s through a proxy, as Tor circuits are slower).
    pub timeout: Option<Duration>,
}

/// What a signed catalogue says a file must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expect {
    pub bytes: u64,
    /// Lower-case hex SHA-256 of the whole file.
    pub sha256: String,
}

/// An API request ([`Fetcher::call`]).
#[derive(Clone, Debug)]
pub struct Call<'a> {
    /// `GET` or `POST`.
    pub method: &'a str,
    pub url: &'a str,
    /// Extra headers, such as `content-type` or `authorization`.
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Vec<u8>,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub struct Fetcher {
    rt: tokio::runtime::Runtime,
    tls: TlsConnector,
    allow_http: bool,
    timeout: Duration,
    proxy: Option<std::net::SocketAddr>,
}

/// The usual local Tor SOCKS ports: Orbot and the tor service, then Tor Browser.
pub const TOR_PORTS: [u16; 2] = [9050, 9150];

/// Find a running Tor (Orbot, the tor service or Tor Browser) on this
/// machine: the first of [`TOR_PORTS`] on 127.0.0.1 that answers a SOCKS5
/// greeting. Nothing leaves the machine.
pub fn detect_tor() -> Option<std::net::SocketAddr> {
    TOR_PORTS.into_iter().map(|port| std::net::SocketAddr::from(([127, 0, 0, 1], port))).find(|a| is_socks5(*a))
}

/// True if a SOCKS5 server (accepting no authentication) answers at `addr`.
pub fn is_socks5(addr: std::net::SocketAddr) -> bool {
    use std::io::{Read, Write};
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    // SOCKS5, one method offered: no authentication
    let mut reply = [0u8; 2];
    s.write_all(&[5, 1, 0]).is_ok() && s.read_exact(&mut reply).is_ok() && reply == [5, 0]
}

fn roots(extra: &[CertificateDer<'static>]) -> RootCertStore {
    let mut r = RootCertStore::empty();
    #[cfg(not(target_os = "android"))]
    for c in rustls_native_certs::load_native_certs().certs {
        let _ = r.add(c);
    }
    // Android 14+ keeps its updatable CA list in the Conscrypt module;
    // older versions in /system. Both are read (duplicates are harmless).
    #[cfg(target_os = "android")]
    for dir in ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"] {
        use rustls_pki_types::pem::PemObject;
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            if let Ok(it) = CertificateDer::pem_file_iter(e.path()) {
                for c in it.flatten() {
                    let _ = r.add(c);
                }
            }
        }
    }
    for c in extra {
        let _ = r.add(c.clone());
    }
    r
}

/// `base` (a repository's address, with or without a trailing slash)
/// joined with a relative path such as `index.sheafindex`.
pub fn join(base: &str, rel: &str) -> Result<String> {
    let mut b = Url::parse(base.trim()).map_err(|e| Error::Url(format!("{base}: {e}")))?;
    if !b.path().ends_with('/') {
        let p = format!("{}/", b.path());
        b.set_path(&p);
    }
    let u = b.join(rel).map_err(|e| Error::Url(format!("{rel}: {e}")))?;
    // a catalogue may only name files under its repository
    if !u.as_str().starts_with(b.as_str()) {
        return Err(Error::Url(format!("{rel} is outside the repository")));
    }
    Ok(u.into())
}

fn is_onion(host: &str) -> bool {
    host.ends_with(".onion")
}

fn is_local(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host == "::1"
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Fetcher {
    /// Create a fetcher. Nothing is contacted until the first request.
    pub fn new(opts: Options) -> Result<Fetcher> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::Tls(e.to_string()))?
            .with_root_certificates(roots(&opts.extra_roots))
            .with_no_client_auth();
        let timeout = opts.timeout.unwrap_or(Duration::from_secs(if opts.proxy.is_some() { 90 } else { 60 }));
        Ok(Fetcher { rt, tls: TlsConnector::from(Arc::new(config)), allow_http: opts.allow_http, timeout, proxy: opts.proxy })
    }

    /// The SOCKS proxy in use, if any.
    pub fn proxy(&self) -> Option<std::net::SocketAddr> {
        self.proxy
    }

    /// Download `url` to `dest` (written to `dest.partial`, then renamed).
    /// Stops as soon as the download exceeds `max_bytes` or the expected
    /// size, and checks the SHA-256 when `expect` is given. Returns the
    /// number of bytes written.
    pub fn fetch_to_file(&self, url: &str, dest: &Path, max_bytes: u64, expect: Option<&Expect>) -> Result<u64> {
        let mut partial = dest.as_os_str().to_owned();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        let result = self.rt.block_on(async {
            let mut f = tokio::fs::File::create(&partial).await?;
            let limit = expect.map_or(max_bytes, |e| e.bytes.min(max_bytes));
            let (n, sha) = self.get(url, limit, &mut f).await?;
            f.flush().await?;
            f.sync_all().await?;
            if let Some(e) = expect
                && (n != e.bytes || sha != e.sha256)
            {
                return Err(Error::Mismatch { expected: format!("{} bytes, sha256 {}", e.bytes, e.sha256), got: format!("{n} bytes, sha256 {sha}") });
            }
            Ok(n)
        });
        match result {
            Ok(n) => {
                std::fs::rename(&partial, dest)?;
                Ok(n)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&partial);
                Err(e)
            }
        }
    }

    /// Download `url` into memory (small files only).
    pub fn fetch_bytes(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
        self.rt.block_on(async {
            let mut buf: Vec<u8> = Vec::new();
            self.get(url, max_bytes, &mut buf).await?;
            Ok(buf)
        })
    }

    async fn connect(&self, host: &str, port: u16) -> Result<Box<dyn Io>> {
        if let Some(proxy) = self.proxy {
            // the host name goes to the proxy unresolved (no DNS leak; .onion works)
            let host = host.trim_start_matches('[').trim_end_matches(']');
            let s = tokio::time::timeout(self.timeout, tokio_socks::tcp::Socks5Stream::connect(proxy, (host, port)))
                .await
                .map_err(|_| Error::Proxy { proxy: proxy.to_string(), msg: "timed out".into() })?
                .map_err(|e| Error::Proxy { proxy: proxy.to_string(), msg: e.to_string() })?;
            return Ok(Box::new(s));
        }
        if is_onion(host) {
            return Err(Error::Url(format!("{host} is a .onion address: it needs Tor (Orbot or Tor Browser) running and selected")));
        }
        let s = tokio::time::timeout(self.timeout, tokio::net::TcpStream::connect((host, port))).await.map_err(|_| Error::Timeout)??;
        Ok(Box::new(s))
    }

    /// Connect to `url`'s host (through the proxy if one is set, TLS for
    /// https) and start an HTTP/1.1 connection. Plain http only where
    /// [`Error::Insecure`] allows it.
    async fn open<B>(&self, url: &Url) -> Result<(hyper::client::conn::http1::SendRequest<B>, tokio::task::JoinHandle<()>, String)>
    where
        B: hyper::body::Body + Send + 'static,
        B::Data: Send,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let host = url.host_str().ok_or_else(|| Error::Url(url.to_string()))?.to_string();
        let port = url.port_or_known_default().ok_or_else(|| Error::Url(url.to_string()))?;
        match url.scheme() {
            "https" => {}
            "http" if is_onion(&host) || is_local(&host) || self.allow_http => {}
            "http" => return Err(Error::Insecure(host)),
            s => return Err(Error::Url(format!("unsupported scheme {s}"))),
        }
        let tcp = self.connect(&host, port).await?;
        let io: Box<dyn Io> = if url.scheme() == "https" {
            let name = rustls_pki_types::ServerName::try_from(host.clone()).map_err(|e| Error::Tls(e.to_string()))?;
            let tls = tokio::time::timeout(self.timeout, self.tls.connect(name, tcp))
                .await
                .map_err(|_| Error::Timeout)?
                .map_err(|e| Error::Tls(e.to_string()))?;
            Box::new(tls)
        } else {
            tcp
        };
        let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(io)).await.map_err(|e| Error::Http(e.to_string()))?;
        let driver = tokio::spawn(async move {
            let _ = conn.await;
        });
        let host_header = match url.port() {
            Some(p) => format!("{host}:{p}"),
            None => host,
        };
        Ok((sender, driver, host_header))
    }

    /// Send an API request and stream the reply's body to `on_data`, which
    /// returns false to stop (the connection is closed). Unlike downloads,
    /// redirects are not followed (the request's headers, which may hold
    /// a key, would go to another address): a redirect is an error. A
    /// status other than 2xx is an error carrying the start of the
    /// server's reply, its own explanation. At most `max_bytes` are read.
    pub fn call(&self, call: &Call, max_bytes: u64, on_data: &mut dyn FnMut(&[u8]) -> bool) -> Result<()> {
        self.rt.block_on(async {
            let url = Url::parse(call.url).map_err(|e| Error::Url(format!("{}: {e}", call.url)))?;
            let (mut sender, driver, host_header) = self.open::<Full<Bytes>>(&url).await?;
            let path = &url[url::Position::BeforePath..];
            let method = http::Method::from_bytes(call.method.as_bytes()).map_err(|e| Error::Http(e.to_string()))?;
            let mut req = http::Request::builder()
                .method(method)
                .uri(if path.is_empty() { "/" } else { path })
                .header(http::header::HOST, host_header)
                .header(http::header::USER_AGENT, "sheaf-fetch")
                .header(http::header::ACCEPT_ENCODING, "identity")
                .header(http::header::CONNECTION, "close");
            for (k, v) in call.headers {
                req = req.header(*k, *v);
            }
            let req = req.body(Full::new(Bytes::from(call.body.clone()))).map_err(|e| Error::Http(e.to_string()))?;
            let resp = tokio::time::timeout(self.timeout, sender.send_request(req)).await.map_err(|_| Error::Timeout)?.map_err(|e| Error::Http(e.to_string()))?;
            let status = resp.status();
            let mut body = resp.into_body();
            if !status.is_success() {
                // the server's explanation: the start of its reply
                let mut said = Vec::new();
                while said.len() < 2000 {
                    let Ok(Some(Ok(frame))) = tokio::time::timeout(self.timeout, body.frame()).await else { break };
                    if let Some(d) = frame.data_ref() {
                        said.extend_from_slice(d);
                    }
                }
                driver.abort();
                said.truncate(2000);
                let message = String::from_utf8_lossy(&said).trim().to_string();
                return Err(Error::Refused { status: status.as_u16(), url: url.to_string(), message });
            }
            let mut n: u64 = 0;
            loop {
                let frame = tokio::time::timeout(self.timeout, body.frame()).await.map_err(|_| Error::Timeout)?;
                let Some(frame) = frame else { break };
                let frame = frame.map_err(|e| Error::Http(e.to_string()))?;
                if let Some(data) = frame.data_ref() {
                    n += data.len() as u64;
                    if n > max_bytes {
                        driver.abort();
                        return Err(Error::TooLarge(max_bytes));
                    }
                    if !on_data(data) {
                        break;
                    }
                }
            }
            driver.abort();
            Ok(())
        })
    }

    /// GET with redirects; streams the body into `sink`. Returns (bytes, sha256).
    async fn get<W: AsyncWrite + Unpin>(&self, url: &str, limit: u64, sink: &mut W) -> Result<(u64, String)> {
        let mut url = Url::parse(url).map_err(|e| Error::Url(format!("{url}: {e}")))?;
        for _ in 0..5 {
            let (mut sender, driver, host_header) = self.open::<Empty<Bytes>>(&url).await?;
            let path = &url[url::Position::BeforePath..];
            let req = http::Request::get(if path.is_empty() { "/" } else { path })
                .header(http::header::HOST, host_header)
                .header(http::header::USER_AGENT, "sheaf-fetch")
                .header(http::header::ACCEPT_ENCODING, "identity")
                .header(http::header::CONNECTION, "close")
                .body(Empty::<Bytes>::new())
                .map_err(|e| Error::Http(e.to_string()))?;
            let resp = tokio::time::timeout(self.timeout, sender.send_request(req)).await.map_err(|_| Error::Timeout)?.map_err(|e| Error::Http(e.to_string()))?;
            let status = resp.status();
            if status.is_redirection() {
                let loc = resp.headers().get(http::header::LOCATION).and_then(|v| v.to_str().ok()).ok_or_else(|| Error::Http("redirect without a location".into()))?;
                url = url.join(loc).map_err(|e| Error::Url(e.to_string()))?;
                driver.abort();
                continue;
            }
            if status != http::StatusCode::OK {
                driver.abort();
                return Err(Error::Status { status: status.as_u16(), url: url.to_string() });
            }
            if let Some(len) = resp.headers().get(http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok())
                && len > limit
            {
                driver.abort();
                return Err(Error::TooLarge(limit));
            }
            let mut body = resp.into_body();
            let mut n: u64 = 0;
            let mut hasher = Sha256::new();
            loop {
                let frame = tokio::time::timeout(self.timeout, body.frame()).await.map_err(|_| Error::Timeout)?;
                let Some(frame) = frame else { break };
                let frame = frame.map_err(|e| Error::Http(e.to_string()))?;
                if let Some(data) = frame.data_ref() {
                    n += data.len() as u64;
                    if n > limit {
                        driver.abort();
                        return Err(Error::TooLarge(limit));
                    }
                    hasher.update(data);
                    sink.write_all(data).await?;
                }
            }
            driver.abort();
            return Ok((n, hex(&hasher.finalize())));
        }
        Err(Error::Redirects(url.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins() {
        assert_eq!(join("https://example.org/bibles", "index.sheafindex").unwrap(), "https://example.org/bibles/index.sheafindex");
        assert_eq!(join("https://example.org/bibles/", "packs/ab.sheafpack").unwrap(), "https://example.org/bibles/packs/ab.sheafpack");
        assert!(join("https://example.org/bibles/", "../etc/passwd").is_err());
        assert!(join("https://example.org/bibles/", "https://evil.example/x").is_err());
        assert!(join("not a url", "x").is_err());
    }
}

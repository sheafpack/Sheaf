//! sheaf-fetch against a real local HTTPS server (self-signed certificate
//! trusted only by this test).

use std::collections::HashMap;
use std::sync::Arc;

use sha2::Digest;
use sheaf_fetch::{Call, CertificateDer, Error, Expect, Fetcher, Options};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;

/// Serve fixed responses over HTTPS on localhost; returns (port, cert).
fn server(files: HashMap<&'static str, Vec<u8>>) -> (u16, CertificateDer<'static>) {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert = CertificateDer::from(ck.cert.der().to_vec());
    let key = rustls_pki_types::PrivateKeyDer::Pkcs8(ck.signing_key.serialize_der().into());
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = std_listener.local_addr().unwrap().port();
    std_listener.set_nonblocking(true).unwrap();
    let files = Arc::new(files);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(std_listener).unwrap();
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let (acceptor, files) = (acceptor.clone(), files.clone());
                tokio::spawn(async move {
                    let Ok(mut s) = acceptor.accept(tcp).await else { return };
                    let mut req = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        req.extend_from_slice(&buf[..n]);
                    }
                    let head = String::from_utf8_lossy(&req).to_string();
                    let line = head.lines().next().unwrap_or("").to_string();
                    let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                    // an API call's body (after the headers, Content-Length long)
                    let len = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    let start = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                    while req.len() < start + len {
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        req.extend_from_slice(&buf[..n]);
                    }
                    let resp = if path == "/api/echo" {
                        // the method, the authorization header and the body, back
                        let auth = head.lines().find(|l| l.to_ascii_lowercase().starts_with("authorization:")).unwrap_or("").to_string();
                        let mut body = format!("{} {auth}\n", line.split(' ').next().unwrap_or("")).into_bytes();
                        body.extend_from_slice(&req[start..start + len]);
                        let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
                        r.extend_from_slice(&body);
                        r
                    } else if path == "/api/refuse" {
                        let body = br#"{"error":"invalid API key"}"#;
                        let mut r = format!("HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
                        r.extend_from_slice(body);
                        r
                    } else if path == "/moved" {
                        b"HTTP/1.1 302 Found\r\nLocation: /repo/a.txt\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    } else if let Some(body) = files.get(path.as_str()) {
                        let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
                        r.extend_from_slice(body);
                        r
                    } else {
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    };
                    let _ = s.write_all(&resp).await;
                    let _ = s.shutdown().await;
                });
            }
        });
    });
    (port, cert)
}

fn sha(b: &[u8]) -> String {
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn https_downloads_are_checked_against_the_catalogue() {
    let a = b"In the beginning".to_vec();
    let big = vec![7u8; 200_000];
    let (port, cert) = server(HashMap::from([("/repo/a.txt", a.clone()), ("/repo/big.bin", big)]));
    let f = Fetcher::new(Options { extra_roots: vec![cert], ..Default::default() }).unwrap();
    assert!(f.proxy().is_none());
    let d = std::env::temp_dir().join(format!("sheaf-fetch-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let base = format!("https://localhost:{port}/repo");
    let url = sheaf_fetch::join(&base, "a.txt").unwrap();

    // as listed in a signed catalogue: right size and hash
    let ok = Expect { bytes: a.len() as u64, sha256: sha(&a) };
    assert_eq!(f.fetch_to_file(&url, &d.join("a.txt"), 1 << 20, Some(&ok)).unwrap(), a.len() as u64);
    assert_eq!(std::fs::read(d.join("a.txt")).unwrap(), a);

    // a swapped file is rejected and nothing is left behind
    let wrong = Expect { bytes: a.len() as u64, sha256: sha(b"something else") };
    assert!(matches!(f.fetch_to_file(&url, &d.join("b.txt"), 1 << 20, Some(&wrong)), Err(Error::Mismatch { .. })));
    assert!(!d.join("b.txt").exists() && !d.join("b.txt.partial").exists());

    // downloads stop at the limit
    let big_url = sheaf_fetch::join(&base, "big.bin").unwrap();
    assert!(matches!(f.fetch_bytes(&big_url, 1000), Err(Error::TooLarge(_))));

    // redirects are followed; missing files are errors
    assert_eq!(f.fetch_bytes(&format!("https://localhost:{port}/moved"), 1000).unwrap(), a);
    assert!(matches!(f.fetch_bytes(&sheaf_fetch::join(&base, "missing").unwrap(), 1000), Err(Error::Status { status: 404, .. })));

    // a server with a certificate nobody trusts is refused
    let untrusting = Fetcher::new(Options::default()).unwrap();
    assert!(matches!(untrusting.fetch_bytes(&url, 1000), Err(Error::Tls(_))));

    // plain http to an ordinary host is refused before connecting
    assert!(matches!(f.fetch_bytes("http://example.invalid/index.sheafindex", 1000), Err(Error::Insecure(_))));
    // a .onion address without Tor is explained, not attempted
    assert!(matches!(f.fetch_bytes("http://abcdefghijklmnop.onion/x", 1000), Err(Error::Url(_))));
}

/// A SOCKS5 proxy that records the requested (host, port) and forwards
/// to the local HTTPS server; `.onion` hosts get a plain HTTP answer, as an
/// onion service would.
fn socks_proxy(https_port: u16, seen: Arc<std::sync::Mutex<Vec<(String, u16)>>>) -> std::net::SocketAddr {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 2];
                if c.read_exact(&mut b).is_err() {
                    return;
                }
                let mut methods = vec![0u8; b[1] as usize];
                c.read_exact(&mut methods).unwrap();
                c.write_all(&[5, 0]).unwrap();
                let mut h = [0u8; 4];
                if c.read_exact(&mut h).is_err() {
                    return; // a probe (greeting only)
                }
                assert_eq!(h[3], 3, "the host name must be sent unresolved");
                let mut len = [0u8; 1];
                c.read_exact(&mut len).unwrap();
                let mut name = vec![0u8; len[0] as usize];
                c.read_exact(&mut name).unwrap();
                let mut port = [0u8; 2];
                c.read_exact(&mut port).unwrap();
                let host = String::from_utf8(name).unwrap();
                seen.lock().unwrap().push((host.clone(), u16::from_be_bytes(port)));
                c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                if host.ends_with(".onion") {
                    let mut req = Vec::new();
                    let mut buf = [0u8; 512];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        let n = c.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        req.extend_from_slice(&buf[..n]);
                    }
                    let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nonion ok");
                    return;
                }
                let up = std::net::TcpStream::connect(("127.0.0.1", https_port)).unwrap();
                let (mut c2, mut up2) = (c.try_clone().unwrap(), up.try_clone().unwrap());
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut c2, &mut up2);
                });
                let mut up = up;
                let _ = std::io::copy(&mut up, &mut c);
            });
        }
    });
    addr
}

#[test]
fn through_a_socks_proxy_names_are_not_resolved_locally() {
    let a = b"In the beginning".to_vec();
    let (port, cert) = server(HashMap::from([("/repo/a.txt", a.clone())]));
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let proxy = socks_proxy(port, seen.clone());
    assert!(sheaf_fetch::is_socks5(proxy));
    assert!(!sheaf_fetch::is_socks5(std::net::SocketAddr::from(([127, 0, 0, 1], port))), "an HTTPS server is not a proxy");

    let f = Fetcher::new(Options { proxy: Some(proxy), extra_roots: vec![cert], ..Default::default() }).unwrap();
    assert_eq!(f.proxy(), Some(proxy));
    assert_eq!(f.fetch_bytes(&format!("https://localhost:{port}/repo/a.txt"), 1000).unwrap(), a);
    // .onion goes through the proxy too (plain http is fine: Tor encrypts it)
    assert_eq!(f.fetch_bytes("http://abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion/index.sheafindex", 1000).unwrap(), b"onion ok");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen, [("localhost".to_string(), port), ("abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion".to_string(), 80)]);

    // a proxy that isn't running is explained
    let dead = Fetcher::new(Options { proxy: Some(std::net::SocketAddr::from(([127, 0, 0, 1], 1))), ..Default::default() }).unwrap();
    assert!(matches!(dead.fetch_bytes("https://example.org/", 10), Err(Error::Proxy { .. })));
}

#[test]
fn api_calls_send_headers_and_body_stream_the_reply_and_explain_refusals() {
    let (port, cert) = server(HashMap::from([("/repo/a.txt", b"x".to_vec())]));
    let f = Fetcher::new(Options { extra_roots: vec![cert], ..Default::default() }).unwrap();
    let call = |path: &str, body: &str| Call {
        method: "POST",
        url: Box::leak(format!("https://localhost:{port}{path}").into_boxed_str()),
        headers: &[("content-type", "application/json"), ("authorization", "Bearer k1")],
        body: body.as_bytes().to_vec(),
    };
    let mut got = Vec::new();
    f.call(&call("/api/echo", r#"{"q":"who"}"#), 1 << 20, &mut |d| {
        got.extend_from_slice(d);
        true
    })
    .unwrap();
    assert_eq!(String::from_utf8(got).unwrap(), "POST authorization: Bearer k1\n{\"q\":\"who\"}");

    // stopping early is not an error
    let mut pieces = 0;
    f.call(&call("/api/echo", "y"), 1 << 20, &mut |_| {
        pieces += 1;
        false
    })
    .unwrap();
    assert_eq!(pieces, 1);

    // the server's own explanation comes with its refusal
    match f.call(&call("/api/refuse", "{}"), 1 << 20, &mut |_| true) {
        Err(Error::Refused { status: 401, message, .. }) => assert!(message.contains("invalid API key"), "{message}"),
        other => panic!("{other:?}"),
    }
    // redirects are not followed (the key would go elsewhere)
    assert!(matches!(f.call(&call("/moved", "{}"), 1 << 20, &mut |_| true), Err(Error::Refused { status: 302, .. })));
    // replies are capped
    assert!(matches!(f.call(&call("/api/echo", &"z".repeat(5000)), 1000, &mut |_| true), Err(Error::TooLarge(1000))));
    // and plain http to an ordinary host is refused, as for downloads
    let insecure = Call { method: "POST", url: "http://example.invalid/v1/chat/completions", headers: &[], body: Vec::new() };
    assert!(matches!(f.call(&insecure, 1000, &mut |_| true), Err(Error::Insecure(_))));
}

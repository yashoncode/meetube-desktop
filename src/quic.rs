//! A request over HTTP/3. From some addresses (many a VPN's) YouTube takes for a bot whoever asks over TCP, and
//! answers the same request over QUIC, as browsers send it. Not reqwest's own: that is unstable, and wants a compiler
//! flag in every build.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use bytes::{Buf, Bytes};
use quinn::{ClientConfig, Connection, Endpoint, crypto::rustls::QuicClientConfig};

// shortcut: a connection for each request, keep one open if the start of a video is to be faster.
pub async fn send(req: reqwest::Request) -> anyhow::Result<reqwest::Response> {
    let host = req.url().host_str().context("no host")?.to_owned();
    let port = req.url().port_or_known_default().unwrap_or(443);
    let (parts, body) = http::Request::<reqwest::Body>::try_from(req)?.into_parts();
    let body = body.as_bytes().map(Bytes::copy_from_slice).unwrap_or_default();

    let connection = connect(&host, port).await?;
    let (mut driver, mut requests) = h3::client::new(h3_quinn::Connection::new(connection)).await?;
    // Ends with the last of `requests`.
    tokio::spawn(async move { driver.wait_idle().await });
    let mut stream = requests.send_request(http::Request::from_parts(parts, ())).await?;
    stream.send_data(body).await?;
    stream.finish().await?;
    let (parts, ()) = stream.recv_response().await?.into_parts();
    let mut answer = Vec::new();
    while let Some(mut part) = stream.recv_data().await? {
        let n = part.remaining();
        answer.extend_from_slice(&part.copy_to_bytes(n));
    }
    Ok(http::Response::from_parts(parts, answer).into())
}

/// By the first IPv4 address, or else the first IPv6 one.
async fn connect(host: &str, port: u16) -> anyhow::Result<Connection> {
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() })
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h3".to_vec()];
    let config = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));

    let all: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
    let mut last = anyhow::anyhow!("{host} has no address");
    for to in [all.iter().find(|a| a.is_ipv4()), all.iter().find(|a| a.is_ipv6())].into_iter().flatten() {
        let from: SocketAddr = if to.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
        let way = async { anyhow::Ok(Endpoint::client(from)?.connect_with(config.clone(), *to, host)?.await?) };
        match tokio::time::timeout(Duration::from_secs(3), way).await {
            Ok(Ok(c)) => return Ok(c),
            Ok(Err(e)) => last = e,
            Err(_) => last = anyhow::anyhow!("no answer over UDP from {to}"),
        }
    }
    Err(last)
}
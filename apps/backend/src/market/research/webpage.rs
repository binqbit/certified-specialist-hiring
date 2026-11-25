mod content;
mod destination;

use reqwest::{dns, header, redirect, Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use url::Url;

pub(in crate::market) use destination::normalize;

const MAX_REDIRECTS: usize = 4;
const MAX_BODY_BYTES: usize = 512 * 1024;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::market) struct WebpageMetadata {
    pub final_url: String,
    pub title: String,
    pub excerpt: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageError {
    InvalidUrl,
    Unavailable,
    UnsupportedContent,
    NoReadableText,
}

// Build an isolated client for each hop. The URL retains its original host for
// TLS and Host/SNI. Only the resolved and inspected peers can receive the GET.
struct RejectUnpinnedDns;

impl dns::Resolve for RejectUnpinnedDns {
    fn resolve(&self, _: dns::Name) -> dns::Resolving {
        Box::pin(async { Err(std::io::Error::other("unresolved public destination").into()) })
    }
}

fn client(url: &Url, peers: &[SocketAddr]) -> Result<Client, PageError> {
    let mut builder = Client::builder()
        .https_only(true)
        .dns_resolver(Arc::new(RejectUnpinnedDns))
        .no_proxy()
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .redirect(redirect::Policy::none())
        .referer(false)
        .connect_timeout(Duration::from_secs(3))
        .timeout(TOTAL_TIMEOUT)
        .user_agent("Certified-Marketplace/1.0 (public source reader)");
    if let Some(domain) = url.domain() {
        builder = builder.resolve_to_addrs(domain, peers);
    }
    builder.build().map_err(|_| PageError::Unavailable)
}

fn redirect_url(current: &Url, location: &str) -> Result<Url, PageError> {
    if location.len() > 2048 || location.contains(['\\', '\r', '\n', '\t']) {
        return Err(PageError::InvalidUrl);
    }
    let next = current.join(location).map_err(|_| PageError::InvalidUrl)?;
    normalize(next.as_str()).ok_or(PageError::InvalidUrl)
}

async fn read_body(mut response: Response) -> Result<Vec<u8>, PageError> {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BODY_BYTES as u64)
        || response
            .headers()
            .get_all(header::CONTENT_ENCODING)
            .iter()
            .any(|encoding| !encoding.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(PageError::UnsupportedContent);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| PageError::Unavailable)? {
        if chunk.len() > MAX_BODY_BYTES - body.len() {
            return Err(PageError::UnsupportedContent);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn public_get(url: &Url) -> Result<Response, PageError> {
    let peers = destination::resolve(url).await?;
    let response = client(url, &peers)?
        .get(url.clone())
        .header(
            header::ACCEPT,
            "text/html, text/plain;q=0.9, application/xhtml+xml;q=0.8",
        )
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(|_| PageError::Unavailable)?;
    if response
        .remote_addr()
        .is_none_or(|addr| !peers.contains(&addr))
    {
        return Err(PageError::Unavailable);
    }
    Ok(response)
}

async fn read_page(
    mut url: Url,
    mut request: impl AsyncFnMut(&Url) -> Result<Response, PageError>,
) -> Result<WebpageMetadata, PageError> {
    let mut visited = Vec::with_capacity(MAX_REDIRECTS + 1);
    loop {
        if visited.len() > MAX_REDIRECTS || visited.contains(&url) {
            return Err(PageError::Unavailable);
        }
        visited.push(url.clone());
        let response = request(&url).await?;
        match response.status() {
            StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT => {
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or(PageError::Unavailable)?;
                url = redirect_url(&url, location)?;
            }
            StatusCode::OK => {
                let media =
                    content::Media::from_header(response.headers().get(header::CONTENT_TYPE))?;
                let body = read_body(response).await?;
                return tokio::task::spawn_blocking(move || content::extract(&body, media, url))
                    .await
                    .map_err(|_| PageError::Unavailable)?;
            }
            _ => return Err(PageError::Unavailable),
        }
    }
}

pub(super) async fn fetch(url: &Url) -> Result<WebpageMetadata, PageError> {
    let url = normalize(url.as_str()).ok_or(PageError::InvalidUrl)?;
    tokio::time::timeout(TOTAL_TIMEOUT, read_page(url, public_get))
        .await
        .map_err(|_| PageError::Unavailable)?
}

#[cfg(test)]
mod tests;

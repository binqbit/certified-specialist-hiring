use super::PageError;
use std::net::{IpAddr, SocketAddr};
use url::{Host, Url};

// Ordinary public web origins only. In particular, globally numbered cloud
// platform endpoints and protocol/transition ranges are not web destinations.
// https://www.iana.org/assignments/iana-ipv4-special-registry/
// https://www.iana.org/assignments/iana-ipv6-special-registry/
pub(super) fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v6) => {
            let [first, second, third, _, interface, mechanism, _, _] = v6.segments();
            (0x2000..=0x3fff).contains(&first)
                && !(first == 0x2001 && (second < 0x200 || second == 0xdb8))
                && first != 0x2002
                && (first, second, third) != (0x2620, 0x4f, 0x8000)
                && !(first == 0x3fff && second < 0x1000)
                && !(matches!(interface, 0 | 0x0200) && mechanism == 0x5efe)
        }
    }
}

fn public_domain(domain: &str) -> bool {
    domain.contains('.')
        && domain.len() <= 253
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        && !matches!(
            domain.rsplit('.').next(),
            Some(
                "local"
                    | "internal"
                    | "localhost"
                    | "localdomain"
                    | "test"
                    | "invalid"
                    | "example"
                    | "onion"
                    | "arpa"
                    | "home"
                    | "lan"
                    | "corp"
            )
        )
}

pub(in crate::market) fn normalize(input: &str) -> Option<Url> {
    if input.is_empty() || input.len() > 2048 || input.chars().any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let mut url = Url::parse(input.trim()).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    match url.host()? {
        Host::Domain(host) if public_domain(host) => {}
        Host::Ipv4(ip) if public_ip(ip.into()) => {}
        Host::Ipv6(ip) if public_ip(ip.into()) => {}
        _ => return None,
    }
    // Common signed share links and session tokens must not become stored public evidence.
    if url.query_pairs().any(|(key, _)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "access_token"
                | "api_key"
                | "apikey"
                | "auth"
                | "authorization"
                | "token"
                | "signature"
                | "sig"
                | "session"
                | "sessionid"
                | "password"
                | "x-amz-signature"
                | "x-goog-signature"
        )
    }) {
        return None;
    }
    url.set_fragment(None);
    (url.as_str().len() <= 2048).then_some(url)
}

pub(super) fn approved(
    addrs: impl IntoIterator<Item = SocketAddr>,
) -> Result<Vec<SocketAddr>, PageError> {
    let mut peers = Vec::new();
    for peer in addrs {
        if peer.port() != 443 || !public_ip(peer.ip()) {
            return Err(PageError::InvalidUrl);
        }
        if !peers.contains(&peer) {
            if peers.len() == 64 {
                return Err(PageError::Unavailable);
            }
            peers.push(peer);
        }
    }
    if peers.is_empty() {
        return Err(PageError::Unavailable);
    }
    Ok(peers)
}

pub(super) async fn resolve(url: &Url) -> Result<Vec<SocketAddr>, PageError> {
    match url.host().ok_or(PageError::InvalidUrl)? {
        Host::Domain(domain) => {
            // An absolute DNS name avoids appending the deployment's search suffixes.
            let fqdn = format!("{domain}.");
            let resolved = tokio::net::lookup_host((fqdn.as_str(), 443))
                .await
                .map_err(|_| PageError::Unavailable)?;
            approved(resolved)
        }
        Host::Ipv4(ip) => approved([SocketAddr::new(ip.into(), 443)]),
        Host::Ipv6(ip) => approved([SocketAddr::new(ip.into(), 443)]),
    }
}

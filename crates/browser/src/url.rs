use crate::BrowserError;
use std::{
    net::{IpAddr, ToSocketAddrs},
    str::FromStr,
};
pub fn validate_url(url: &str) -> Result<(), BrowserError> {
    if url == "about:blank" || url.starts_with("http://") || url.starts_with("https://") {
        Ok(())
    } else {
        Err(BrowserError::Message(
            "only http://, https://, and about:blank URLs are allowed".into(),
        ))
    }
}

pub(crate) fn validate_request_url(value: &str) -> Result<(), BrowserError> {
    validate_request_url_with_localhost(value, false)
}

pub(crate) fn validate_user_request_url(value: &str) -> Result<(), BrowserError> {
    validate_request_url_with_localhost(value, true)
}

fn validate_request_url_with_localhost(
    value: &str,
    allow_localhost: bool,
) -> Result<(), BrowserError> {
    let url = url::Url::parse(value)
        .map_err(|_| BrowserError::Message("invalid browser request URL".into()))?;
    if url.scheme() == "about" && url.as_str() == "about:blank" {
        return Ok(());
    }
    if !matches!(url.scheme(), "http" | "https") {
        return Err(BrowserError::Message("blocked browser URL scheme".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| BrowserError::Message("browser URL has no host".into()))?;
    let localhost = host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost");
    if localhost {
        return if allow_localhost {
            Ok(())
        } else {
            Err(BrowserError::Message(
                "blocked loopback browser request".into(),
            ))
        };
    }
    let addresses = if let Ok(ip) = IpAddr::from_str(host) {
        vec![ip]
    } else {
        (host, url.port_or_known_default().unwrap_or(80))
            .to_socket_addrs()
            .map_err(|_| {
                BrowserError::Message("browser request host could not be resolved".into())
            })?
            .map(|address| address.ip())
            .collect::<Vec<_>>()
    };
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|ip| is_private_address(*ip) && !(allow_localhost && ip.is_loopback()))
    {
        return Err(BrowserError::Message(
            "blocked private or link-local browser request".into(),
        ));
    }
    Ok(())
}

fn is_private_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_broadcast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..=127).contains(&b))
                || (a == 198 && (b == 18 || b == 19))
                || (a == 169 && b == 254)
        }
        IpAddr::V6(ip) => {
            ip.to_ipv4_mapped()
                .is_some_and(|mapped| is_private_address(IpAddr::V4(mapped)))
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_schemes() {
        assert!(validate_url("https://x").is_ok());
        assert!(validate_url("file:///x").is_err());
        assert!(validate_url("javascript:x").is_err());
    }

    #[test]
    fn blocks_private_network_ranges_and_non_web_schemes() {
        for url in [
            "http://127.0.0.1",
            "http://10.0.0.2",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "file:///etc/passwd",
            "chrome://settings",
        ] {
            assert!(validate_request_url(url).is_err(), "{url}");
        }
        assert!(validate_request_url("https://1.1.1.1").is_ok());
        assert!(validate_request_url("http://localhost/").is_err());
        assert!(validate_user_request_url("http://localhost/").is_ok());
    }
}

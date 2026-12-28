use crate::R;
use reqwest::{Url, blocking::Client, header, redirect::Policy};
use std::{io::Read, net::IpAddr, time::Duration};

const MAX_HTML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

pub fn fetch(input: &str) -> R<String> {
    let mut url = Url::parse(input).map_err(|_| "Invalid article URL")?;
    for hop in 0..=MAX_REDIRECTS {
        check_url(&url)?;
        let addresses = url
            .socket_addrs(|| None)
            .map_err(|_| "Could not resolve the article host")?;
        if addresses.is_empty() || addresses.iter().any(|addr| !public_ip(addr.ip())) {
            return Err("Article URLs must resolve to public IP addresses".into());
        }

        // Use the addresses we checked, with no proxy or automatic redirects.
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("soegaki/", env!("CARGO_PKG_VERSION")));
        if let Some(domain) = url.domain() {
            builder = builder.resolve_to_addrs(domain, &addresses);
        }
        let response = builder
            .build()
            .map_err(|_| "Article client setup failed")?
            .get(url.clone())
            .header(header::ACCEPT, "text/html, application/xhtml+xml")
            .send()
            .map_err(|_| "Article request failed")?;

        let status = response.status();
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return Err("Too many article redirects".into());
            }
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or("Missing or invalid article redirect location")?;
            url = url
                .join(location)
                .map_err(|_| "Invalid article redirect URL")?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("Article request returned HTTP {}", status.as_u16()));
        }

        let mime_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .unwrap_or_default();
        if !mime_type.eq_ignore_ascii_case("text/html")
            && !mime_type.eq_ignore_ascii_case("application/xhtml+xml")
        {
            return Err("Article response is not HTML".into());
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_HTML_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read the article response")?;
        if bytes.len() as u64 > MAX_HTML_BYTES {
            return Err("Article HTML exceeds 4 MiB".into());
        }
        return String::from_utf8(bytes).map_err(|_| "Article HTML is not UTF-8".into());
    }
    Err("Too many article redirects".into())
}

fn check_url(url: &Url) -> R<()> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(
            "Expected an HTTP or HTTPS article URL without credentials or a custom port".into(),
        );
    }
    Ok(())
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(addr) => !matches!(
            addr.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(addr) => {
            matches!(addr.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    addr.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002 | 0x3fff, ..]
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_non_public_article_destinations() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(!public_ip(address.parse().unwrap()), "{address}");
        }
        for address in ["93.184.216.34", "2606:4700::1111"] {
            assert!(public_ip(address.parse().unwrap()), "{address}");
        }
        assert_eq!(
            fetch("http://127.0.0.1/").unwrap_err(),
            "Article URLs must resolve to public IP addresses",
        );
    }
}

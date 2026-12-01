use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use reqwest::{redirect::Policy, Url};

use crate::MAX_INPUT;

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && (b == 168 || (b == 0 && (c == 0 || c == 2)) || (b == 88 && c == 99)))
        || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113))
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_ipv4(ip),
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return public_ipv4(ip);
            }
            let s = ip.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
                && s[0] != 0x2002
        }
    }
}

pub async fn download(raw: &str) -> Result<Vec<u8>> {
    let mut url = Url::parse(raw).context("Invalid URL")?;
    for redirects in 0..=3 {
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            bail!("Only public HTTP(S) URLs without credentials are allowed");
        }
        let host = url
            .host_str()
            .context("URL has no host")?
            .trim_start_matches('[')
            .trim_end_matches(']');
        let port = url.port_or_known_default().context("URL has no port")?;
        let addresses: Vec<SocketAddr> = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => tokio::time::timeout(
                Duration::from_secs(5),
                tokio::net::lookup_host((host, port)),
            )
            .await
            .context("DNS lookup timed out")?
            .context("DNS lookup failed")?
            .collect(),
        };
        if addresses.is_empty() || addresses.iter().any(|address| !public_ip(address.ip())) {
            bail!("URL must resolve exclusively to public IP addresses");
        }
        // Pin the validated addresses so DNS rebinding cannot change the destination.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(20))
            .resolve_to_addrs(host, &addresses)
            .build()?;
        let mut response = client
            .get(url.clone())
            .send()
            .await
            .context("Could not fetch URL")?;
        if response.status().is_redirection() {
            if redirects == 3 {
                bail!("Too many redirects");
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .context("Redirect has no location")?
                .to_str()
                .context("Invalid redirect")?;
            url = url.join(location).context("Invalid redirect URL")?;
            continue;
        }
        response = response
            .error_for_status()
            .context("Image server returned an error")?;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_INPUT as u64)
        {
            bail!("Image exceeds 25 MiB");
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.context("Download interrupted")? {
            if data.len() + chunk.len() > MAX_INPUT {
                bail!("Image exceeds 25 MiB");
            }
            data.extend_from_slice(&chunk);
        }
        return Ok(data);
    }
    bail!("Too many redirects")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_and_mapped_addresses() {
        for value in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:192.168.1.1",
            "2001:db8::1",
        ] {
            assert!(!public_ip(value.parse().unwrap()), "{value}");
        }
        assert!(public_ip("8.8.8.8".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
    }
}

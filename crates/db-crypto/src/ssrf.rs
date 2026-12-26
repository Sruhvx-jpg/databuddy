use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

use ipnet::{Ipv4Net, Ipv6Net};
use url::Url;

use crate::{CryptoError, EndpointValidator};

const ALLOWED_URL_SCHEMES: &[&str] = &["http", "https", "postgres", "postgresql", "mysql"];

/// Post-DNS SSRF endpoint validator blocking non-public IPv4, IPv6, and IPv4-mapped IPv6 targets.
#[derive(Debug, Clone, Copy)]
pub struct SsrfValidator {
    allow_private_endpoints: bool,
}

impl SsrfValidator {
    /// Creates an SSRF validator. Set `allow_private_endpoints` to `false` in production.
    #[must_use]
    pub const fn new(allow_private_endpoints: bool) -> Self {
        Self {
            allow_private_endpoints,
        }
    }

    /// Returns whether private endpoints are permitted by this validator.
    #[must_use]
    pub const fn allow_private_endpoints(&self) -> bool {
        self.allow_private_endpoints
    }

    /// Validates a parsed URL's scheme and post-DNS resolved IP addresses.
    pub fn validate_url(&self, raw_url: &str) -> Result<Url, CryptoError> {
        let parsed =
            Url::parse(raw_url).map_err(|_| CryptoError::SsrfBlocked(raw_url.to_owned()))?;
        if !ALLOWED_URL_SCHEMES.contains(&parsed.scheme()) {
            return Err(CryptoError::SsrfBlocked(format!(
                "disallowed scheme: {}",
                parsed.scheme()
            )));
        }

        let host = parsed
            .host_str()
            .ok_or_else(|| CryptoError::SsrfBlocked(raw_url.to_owned()))?;
        self.validate_host(host)?;
        Ok(parsed)
    }

    /// Validates a single IP address (blocking private, loopback, link-local, metadata, multicast, and reserved ranges).
    pub fn validate_ip(&self, ip: IpAddr) -> Result<(), CryptoError> {
        if self.allow_private_endpoints {
            return Ok(());
        }

        if is_blocked_ip(ip) {
            return Err(CryptoError::SsrfBlocked(ip.to_string()));
        }

        Ok(())
    }

    /// Validates a host literal or DNS hostname by resolving all addresses and checking each IP.
    pub fn validate_host(&self, host: &str) -> Result<(), CryptoError> {
        let trimmed = host.trim();
        if trimmed.is_empty() {
            return Err(CryptoError::SsrfBlocked("empty host".to_owned()));
        }

        let normalized = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(trimmed);

        if let Ok(ip) = normalized.parse::<IpAddr>() {
            return self.validate_ip(ip);
        }

        if self.allow_private_endpoints {
            return Ok(());
        }

        let addrs: Vec<_> = (normalized, 80)
            .to_socket_addrs()
            .map_err(|_| CryptoError::SsrfBlocked(format!("dns resolution failed: {normalized}")))?
            .collect();

        if addrs.is_empty() {
            return Err(CryptoError::SsrfBlocked(format!(
                "no addresses resolved for host: {normalized}"
            )));
        }

        for addr in addrs {
            self.validate_ip(addr.ip())?;
        }

        Ok(())
    }
}

impl EndpointValidator for SsrfValidator {
    fn validate_host(&self, host: &str) -> Result<(), CryptoError> {
        Self::validate_host(self, host)
    }
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    if ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
    {
        return true;
    }

    const BLOCKED_V4_NETS: &[(Ipv4Addr, u8)] = &[
        (Ipv4Addr::new(0, 0, 0, 0), 8),
        (Ipv4Addr::new(10, 0, 0, 0), 8),
        (Ipv4Addr::new(100, 64, 0, 0), 10),
        (Ipv4Addr::new(127, 0, 0, 0), 8),
        (Ipv4Addr::new(169, 254, 0, 0), 16),
        (Ipv4Addr::new(172, 16, 0, 0), 12),
        (Ipv4Addr::new(192, 0, 0, 0), 24),
        (Ipv4Addr::new(192, 0, 2, 0), 24),
        (Ipv4Addr::new(192, 168, 0, 0), 16),
        (Ipv4Addr::new(198, 18, 0, 0), 15),
        (Ipv4Addr::new(198, 51, 100, 0), 24),
        (Ipv4Addr::new(203, 0, 113, 0), 24),
        (Ipv4Addr::new(224, 0, 0, 0), 4),
        (Ipv4Addr::new(240, 0, 0, 0), 4),
    ];

    BLOCKED_V4_NETS.iter().any(|&(net_addr, prefix)| {
        Ipv4Net::new(net_addr, prefix).is_ok_and(|net| net.contains(&ip))
    })
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped_v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped_v4);
    }

    if let Some(compat_v4) = ip.to_ipv4() {
        return is_blocked_ipv4(compat_v4);
    }

    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }

    const BLOCKED_V6_NETS: &[(Ipv6Addr, u8)] = &[
        (Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 0), 128),
        (Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 1), 128),
        (Ipv6Addr::new(0x0064, 0xff9b, 0, 0, 0, 0, 0, 0), 96),
        (Ipv6Addr::new(0x0064, 0xff9b, 1, 0, 0, 0, 0, 0), 48),
        (Ipv6Addr::new(0x0100, 0, 0, 0, 0, 0, 0, 0), 64),
        (Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0), 32),
        (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
        (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
        (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
    ];

    BLOCKED_V6_NETS.iter().any(|&(net_addr, prefix)| {
        Ipv6Net::new(net_addr, prefix).is_ok_and(|net| net.contains(&ip))
    })
}

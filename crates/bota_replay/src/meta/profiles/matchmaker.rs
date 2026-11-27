//! Syntactic validation of service identities carried by replay metadata.

use std::net::{Ipv4Addr, Ipv6Addr};

pub const MAX_MATCHMAKER_BYTES: usize = 512;

/// A syntactically valid control-service address, including local addresses.
pub fn public_matchmaker(value: &str) -> bool {
    identity(value).is_some()
}

/// A control-service address suitable for publication in a shared file.
pub fn shareable_matchmaker(value: &str) -> bool {
    shareable_matchmaker_identity(value).is_some()
}

pub(super) fn shareable_matchmaker_identity(value: &str) -> Option<String> {
    let (identity, public) = identity(value)?;
    public.then_some(identity)
}

fn identity(value: &str) -> Option<(String, bool)> {
    if value.len() > MAX_MATCHMAKER_BYTES
        || !value.bytes().all(|byte| byte.is_ascii_graphic())
        || value.contains(['@', '?', '#', '\\'])
    {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "ws" => 80,
        "wss" => 443,
        _ => return None,
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port, public) = parse_authority(authority)?;
    let authority = match port {
        Some(port) if port != default_port => format!("{host}:{port}"),
        _ => host,
    };
    let path = path.trim_end_matches('/');
    let mut identity = format!("{scheme}://{authority}/{path}");
    if !identity.ends_with("/control") {
        identity.truncate(identity.trim_end_matches('/').len());
        identity.push_str("/control");
    }
    (identity.len() <= MAX_MATCHMAKER_BYTES).then_some((identity, public))
}

fn parse_authority(authority: &str) -> Option<(String, Option<u16>, bool)> {
    let (host, port, public) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        let ip: Ipv6Addr = host.parse().ok()?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':')?)
        };
        (format!("[{ip}]"), port, public_ipv6(ip))
    } else {
        let (host, port) = authority
            .split_once(':')
            .map_or((authority, None), |(host, port)| (host, Some(port)));
        let host = host.to_ascii_lowercase();
        if !host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        }) {
            return None;
        }
        let public = if host
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            public_ipv4(host.parse().ok()?)
        } else {
            public_hostname(&host)
        };
        (host, port, public)
    };
    let port = match port {
        Some(port) => Some(port.parse::<std::num::NonZeroU16>().ok()?.get()),
        None => None,
    };
    Some((host, port, public))
}

fn public_hostname(host: &str) -> bool {
    if host.len() > 253
        || !host.contains('.')
        || [".localhost", ".local", ".lan", ".internal"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
    {
        return false;
    }
    let numeric = host.split('.').all(|label| {
        label.bytes().all(|byte| byte.is_ascii_digit())
            || label
                .strip_prefix("0x")
                .is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
    });
    !numeric
        && host
            .split('.')
            .all(|label| label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-'))
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, _, _] = ip.octets();
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !ip.is_broadcast()
        && first != 0
        && first < 240
        && !(first == 100 && (64..=127).contains(&second))
        && !(first == 198 && (18..=19).contains(&second))
}

fn public_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || ip.is_multicast()
    {
        return false;
    }
    if let Some(ipv4) = ip.to_ipv4() {
        return public_ipv4(ipv4);
    }
    let bytes = ip.octets();
    let ipv4 = |start| {
        Ipv4Addr::new(
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        )
    };
    // NAT64 and 6to4 carry an IPv4 address. Teredo also carries a complemented client address.
    if bytes[..12] == [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0] {
        return public_ipv4(ipv4(12));
    }
    if bytes[..2] == [0x20, 0x02] {
        return public_ipv4(ipv4(2));
    }
    if bytes[..4] == [0x20, 0x01, 0, 0] {
        return public_ipv4(ipv4(4))
            && public_ipv4(Ipv4Addr::new(
                !bytes[12], !bytes[13], !bytes[14], !bytes[15],
            ));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_parity(value: &str) {
        assert_eq!(
            public_matchmaker(value),
            radovid_proto::public_matchmaker(value),
            "{value}"
        );
        assert_eq!(
            shareable_matchmaker_identity(value),
            radovid_proto::shareable_matchmaker_identity(value),
            "{value}"
        );
    }

    #[test]
    fn service_identity_matches_radovid_for_authorities_ports_and_paths() {
        assert_eq!(MAX_MATCHMAKER_BYTES, radovid_proto::MAX_MATCHMAKER_BYTES);
        for host in [
            "EXAMPLE.org",
            "dns",
            "-edge.example",
            "service.internal",
            "local.example",
            "0x7f.0.0.1",
            "127.0.0.1.nip.io",
            "008.1.1.1",
            "127.0.0.1",
            "8.8.8.8",
            "255.255.255.255",
            "100.64.1.1",
            "198.19.1.1",
            "224.0.0.1",
            "[::]",
            "[::1]",
            "[fc00::1]",
            "[fe80::1]",
            "[ff00::1]",
            "[::ffff:192.168.1.2]",
            "[::7f00:1]",
            "[64:ff9b::7f00:1]",
            "[2002:7f00:1::]",
            "[2001:0:808:808:0:0:80ff:fffe]",
            "[2001:0:7f00:1:0:0:f7f7:f7f7]",
            "[2606:4700:4700::1111]",
            "[::1",
            "::1",
            "[::1].example",
            "a..b",
            "",
        ] {
            for port in [
                "", ":80", ":443", ":65535", ":65536", ":0", ":", ":+443", ":{port}",
            ] {
                for path in [
                    "",
                    "/",
                    "/p/control///",
                    "//",
                    "/a//b",
                    "/q?x",
                    "/a#b",
                    "/@u",
                    "/\\",
                    "/é",
                ] {
                    check_parity(&format!("WSS://{host}{port}{path}"));
                    check_parity(&format!("ws://{host}{port}{path}"));
                }
            }
        }
    }

    #[test]
    fn service_identity_matches_radovid_at_input_and_canonical_length_bounds() {
        for label in [63, 64, 247] {
            check_parity(&format!("wss://{}.example", "a".repeat(label)));
        }
        for length in 490..=513 {
            check_parity(&format!("wss://example.org/{}", "p".repeat(length)));
        }
    }
}

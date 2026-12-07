//! Adds RFC 7050-discovered NAT64 destinations to native ICE remote candidates.
use std::{
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};

struct Prefix {
    bytes: [u8; 16],
    length: usize,
}

impl Prefix {
    /// Embeds an IPv4 address using the RFC 6052 layout for the detected prefix length.
    fn embed(&self, address: Ipv4Addr) -> Ipv6Addr {
        let mut bytes = self.bytes;
        for (offset, octet) in address.octets().into_iter().enumerate() {
            let index = self.length + offset;
            bytes[index + usize::from(self.length <= 8 && index >= 8)] = octet;
        }
        bytes.into()
    }

    /// Recognizes synthesized AAAA records for the two IPv4-only DNS discovery addresses.
    fn discover(address: Ipv6Addr) -> Option<Self> {
        [12, 8, 7, 6, 5, 4].into_iter().find_map(|length| {
            let mut bytes = address.octets();
            bytes[length..].fill(0);
            let prefix = Self { bytes, length };
            [170, 171]
                .into_iter()
                .any(|host| prefix.embed(Ipv4Addr::new(192, 0, 0, host)) == address)
                .then_some(prefix)
        })
    }
}

/// Extracts public UDP destinations, leaving private candidates to native IPv4 checks.
fn publicCandidate(line: &str) -> Option<(Vec<&str>, Ipv4Addr)> {
    let fields: Vec<_> = line
        .strip_prefix("a=candidate:")?
        .split_ascii_whitespace()
        .collect();
    let [_, _, transport, _, address, _, "typ", _, ..] = fields.as_slice() else {
        return None;
    };
    let address: Ipv4Addr = address.parse().ok()?;
    let [a, b, ..] = address.octets();
    (transport.eq_ignore_ascii_case("udp")
        && a != 0
        && !(a == 100 && (64..128).contains(&b))
        && !address.is_private()
        && !address.is_loopback()
        && !address.is_link_local()
        && !address.is_multicast()
        && !address.is_broadcast())
    .then_some((fields, address))
}

/// Inserts translated candidates in their original media section while preserving native candidates.
fn addCandidates(description: &str, prefix: &Prefix) -> String {
    let mut result = String::with_capacity(description.len());
    for line in description.lines() {
        result.push_str(line);
        result.push_str("\r\n");
        if let Some((fields, address)) = publicCandidate(line) {
            let address = prefix.embed(address);
            use std::fmt::Write;
            let _ = write!(
                result,
                "a=candidate:nat64{} {} {}\r\n",
                fields[..4].join(" "),
                address,
                fields[5..].join(" ")
            );
        }
    }
    result
}

/// Uses the current Host resolver so synthesis follows the active network's DNS64 prefix.
pub(super) async fn remoteCandidates(description: String) -> String {
    if description
        .lines()
        .all(|line| publicCandidate(line).is_none())
    {
        return description;
    }
    let Ok(Ok(mut answers)) = tokio::time::timeout(
        Duration::from_millis(750),
        tokio::net::lookup_host(("ipv4only.arpa", 0)),
    )
    .await
    else {
        return description;
    };
    match answers.find_map(|address| match address.ip() {
        std::net::IpAddr::V6(ip) => Prefix::discover(ip),
        std::net::IpAddr::V4(_) => None,
    }) {
        Some(prefix) => addCandidates(&description, &prefix),
        None => description,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks both the well-known prefix and a prefix whose IPv4 bytes straddle the reserved byte.
    #[test]
    fn discovers_both_prefix_layouts_and_keeps_native_candidates() {
        let wellKnown = Prefix::discover("64:ff9b::c000:aa".parse().unwrap()).unwrap();
        let network = Prefix::discover("2001:db8:1234:c0:0:ab::".parse().unwrap()).unwrap();
        let input = "a=candidate:1 1 udp 100 8.8.8.8 8000 typ host\r\na=candidate:2 1 udp 90 192.168.1.2 9000 typ host\r\n";
        assert!(addCandidates(input, &wellKnown)
            .contains("a=candidate:nat641 1 udp 100 64:ff9b::808:808 8000 typ host"));
        assert_eq!(addCandidates(input, &network).lines().count(), 3);
        assert_eq!(
            network.embed(Ipv4Addr::new(8, 8, 8, 8)),
            "2001:db8:1234:8:8:808::".parse::<Ipv6Addr>().unwrap()
        );
    }
}

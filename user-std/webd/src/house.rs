//! The networks the service cannot contact, including directly attached public subnets.

use std::net::Ipv4Addr;

// Network and prefix length, in addition to the current interfaces.
const LOCAL: &[([u8; 4], u8)] = &[
    ([0, 0, 0, 0], 8),
    ([10, 0, 0, 0], 8),
    ([100, 64, 0, 0], 10),
    ([127, 0, 0, 0], 8),
    ([169, 254, 0, 0], 16),
    ([172, 16, 0, 0], 12),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    ([192, 88, 99, 0], 24),
    ([192, 168, 0, 0], 16),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
];

/// One snapshot of the interfaces, for one call.
pub struct House(Vec<(Ipv4Addr, u8)>);

impl House {
    #[must_use]
    pub fn of(own: &[(Ipv4Addr, u8)]) -> House {
        Self(own.to_vec())
    }

    /// An IPv4 address that is neither special nor directly reachable.
    #[must_use]
    pub fn outside(&self, to: Ipv4Addr) -> bool {
        let overlaps = |network: Ipv4Addr, bits: u8| {
            bits > 32 || (u32::from(to) ^ u32::from(network)).leading_zeros() >= u32::from(bits)
        };
        !LOCAL
            .iter()
            .any(|&(address, bits)| overlaps(address.into(), bits))
            && !self
                .0
                .iter()
                .any(|&(address, bits)| overlaps(address, bits))
    }

    #[cfg(not(feature = "guest-check"))]
    pub(crate) fn allows(&self, _: &str, to: Ipv4Addr) -> bool {
        self.outside(to)
    }

    /// Only the fixtures, and only over loopback. No other destinations in a check.
    #[cfg(feature = "guest-check")]
    pub(crate) fn allows(&self, host: &str, to: Ipv4Addr) -> bool {
        to == Ipv4Addr::LOCALHOST
            && matches!(
                host,
                "page.example" | "other.example" | "bad.example" | "html.duckduckgo.com"
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_house_has_all_its_networks() {
        let house = House::of(&[]);
        for (start, end) in [
            ("0.0.0.0", "0.255.255.255"),
            ("10.0.0.0", "10.255.255.255"),
            ("100.64.0.0", "100.127.255.255"),
            ("127.0.0.0", "127.255.255.255"),
            ("169.254.0.0", "169.254.255.255"),
            ("172.16.0.0", "172.31.255.255"),
            ("192.0.0.0", "192.0.0.255"),
            ("192.0.2.0", "192.0.2.255"),
            ("192.88.99.0", "192.88.99.255"),
            ("192.168.0.0", "192.168.255.255"),
            ("198.18.0.0", "198.19.255.255"),
            ("198.51.100.0", "198.51.100.255"),
            ("203.0.113.0", "203.0.113.255"),
            ("224.0.0.0", "255.255.255.255"),
        ] {
            let first: Ipv4Addr = start.parse().unwrap();
            let last: Ipv4Addr = end.parse().unwrap();
            assert!(!house.outside(first) && !house.outside(last), "{start}");
            if let Some(before) = u32::from(first).checked_sub(1) {
                assert!(house.outside(before.into()), "{start}");
            }
            if let Some(after) = u32::from(last).checked_add(1) {
                assert!(house.outside(after.into()), "{end}");
            }
        }
        assert!(!house.outside([239, 255, 255, 255].into()));
        assert!(!house.outside([240, 0, 0, 0].into()));
    }

    #[test]
    fn our_own_public_network_is_the_house() {
        let to = |last| Ipv4Addr::new(8, 8, 4, last);
        let house = House::of(&[(to(41), 27), (to(131), 32)]);
        for last in 0..=255 {
            assert_eq!(
                house.outside(to(last)),
                !(32..64).contains(&last) && last != 131
            );
        }
        for bits in [0, 33] {
            assert!(!House::of(&[(to(0), bits)]).outside(to(255)));
        }
    }

    #[test]
    fn production_and_guest_have_disjoint_destinations() {
        let house = House::of(&[]);
        let host = "page.example";
        assert_eq!(
            house.allows(host, Ipv4Addr::LOCALHOST),
            cfg!(feature = "guest-check")
        );
        assert_eq!(
            house.allows(host, [1, 1, 1, 1].into()),
            !cfg!(feature = "guest-check")
        );
        assert!(!house.allows(host, [127, 0, 0, 2].into()));
        assert!(!house.allows("elsewhere.test", Ipv4Addr::LOCALHOST));
        for host in ["other.example", "html.duckduckgo.com", "bad.example"] {
            assert_eq!(
                house.allows(host, Ipv4Addr::LOCALHOST),
                cfg!(feature = "guest-check")
            );
        }
    }
}

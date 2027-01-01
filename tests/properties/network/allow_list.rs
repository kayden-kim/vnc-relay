// attach: crates/domain/src/allow_list.rs
//! FV-373: every item kind is judged against an interval that the generator
//! fixed before rendering the text, so the oracle never calls the parser or
//! the matcher.
use super::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn wide(&mut self) -> u128 {
        (u128::from(self.next()) << 64) | u128::from(self.next())
    }
}

fn top(v4: bool) -> u128 {
    if v4 { u128::from(u32::MAX) } else { u128::MAX }
}

fn address(v4: bool, value: u128) -> IpAddr {
    if v4 {
        IpAddr::V4(Ipv4Addr::from(u32::try_from(value).unwrap()))
    } else {
        IpAddr::V6(Ipv6Addr::from(value))
    }
}

/// Written without the dotted IPv4 tail that the contract forbids.
fn text(v4: bool, value: u128) -> String {
    if v4 {
        Ipv4Addr::from(u32::try_from(value).unwrap()).to_string()
    } else {
        Ipv6Addr::from(value)
            .segments()
            .map(|segment| format!("{segment:x}"))
            .join(":")
    }
}

fn value(rng: &mut Rng, v4: bool) -> u128 {
    match rng.below(8) {
        0 => 0,
        1 => top(v4),
        _ if v4 => u128::from(u32::try_from(rng.next() >> 32).unwrap()),
        _ => (0x2001_0db8_u128 << 96) | (rng.wide() >> 32),
    }
}

#[derive(Clone)]
struct Generated {
    v4: bool,
    text: String,
    lo: u128,
    hi: u128,
}

impl Generated {
    fn holds(&self, v4: bool, x: u128) -> bool {
        self.v4 == v4 && self.lo <= x && x <= self.hi
    }
}

fn cidr(v4: bool, seed: u128, prefix: u32) -> Generated {
    let width = if v4 { 32 } else { 128 };
    let host = width - prefix;
    let mask = if host == 128 {
        u128::MAX
    } else {
        (1_u128 << host) - 1
    };
    let lo = seed & !mask;
    Generated {
        v4,
        text: format!("{}/{prefix}", text(v4, lo)),
        lo,
        hi: lo | mask,
    }
}

fn item(rng: &mut Rng, v4: bool) -> Generated {
    match rng.below(3) {
        0 => {
            let x = value(rng, v4);
            Generated {
                v4,
                text: text(v4, x),
                lo: x,
                hi: x,
            }
        }
        1 => {
            let prefix = u32::try_from(rng.below(if v4 { 33 } else { 129 })).unwrap();
            cidr(v4, value(rng, v4), prefix)
        }
        _ => {
            let first = value(rng, v4);
            let second = if rng.below(2) == 0 {
                first.saturating_add(u128::from(rng.below(5))).min(top(v4))
            } else {
                value(rng, v4)
            };
            let (lo, hi) = (first.min(second), first.max(second));
            Generated {
                v4,
                text: format!("{}-{}", text(v4, lo), text(v4, hi)),
                lo,
                hi,
            }
        }
    }
}

fn probes(rng: &mut Rng, one: &Generated) -> Vec<u128> {
    let mut values = vec![one.lo, one.hi, value(rng, one.v4)];
    values.extend(one.lo.checked_sub(1));
    values.extend(one.hi.checked_add(1).filter(|x| *x <= top(one.v4)));
    let span = one.hi - one.lo;
    values.push(if span == u128::MAX {
        rng.wide()
    } else {
        one.lo + rng.wide() % (span + 1)
    });
    values
}

fn judge(rng: &mut Rng, items: &[Generated]) {
    let list = AllowList::new(
        items
            .iter()
            .map(|one| {
                IpItem::parse(&one.text).unwrap_or_else(|error| panic!("{}: {error:?}", one.text))
            })
            .collect(),
    );
    for one in items {
        for x in probes(rng, one) {
            // IPv4-mapped space is never a peer: it is folded into IPv4.
            if !one.v4 && x >> 32 == 0xffff {
                continue;
            }
            let expected = items.iter().any(|other| other.holds(one.v4, x));
            assert_eq!(
                list.permits(PeerIp::new(address(one.v4, x))),
                expected,
                "{:?} {}",
                items.iter().map(|i| &i.text).collect::<Vec<_>>(),
                address(one.v4, x)
            );
            if one.v4 {
                let mapped = Ipv4Addr::from(u32::try_from(x).unwrap()).to_ipv6_mapped();
                assert_eq!(list.permits(PeerIp::new(IpAddr::V6(mapped))), expected);
            }
        }
        // The same number in the other family matches only that family's items.
        let other = !one.v4;
        let x = one.lo & top(other);
        if other || x >> 32 != 0xffff {
            assert_eq!(
                list.permits(PeerIp::new(address(other, x))),
                items.iter().any(|i| i.holds(other, x)),
                "cross family {}",
                address(other, x)
            );
        }
    }
    crate::fv::hit("373");
}

#[test]
fn fv_network_address_items_include_exactly_their_interval() {
    let mut rng = Rng(0x373);
    for v4 in [true, false] {
        for prefix in 0..=if v4 { 32 } else { 128 } {
            let seed = value(&mut rng, v4);
            judge(&mut rng, &[cidr(v4, seed, prefix)]);
        }
    }
    for _ in 0..if crate::fv::extended() { 20_000 } else { 600 } {
        let items: Vec<_> = (0..=rng.below(4))
            .map(|_| {
                let v4 = rng.below(2) == 0;
                item(&mut rng, v4)
            })
            .collect();
        judge(&mut rng, &items);
    }
}

#[test]
fn fv_network_malformed_address_items_are_refused_with_their_kind() {
    let mut rng = Rng(0x1373);
    for round in 0..if crate::fv::extended() { 8_000 } else { 400 } {
        let v4 = rng.below(2) == 0;
        let width: u32 = if v4 { 32 } else { 128 };
        let low = value(&mut rng, v4).min(top(v4) - 1);
        let high = low + 1 + u128::from(rng.below(100)).min(top(v4) - low - 1);
        let v4_text = text(true, value(&mut rng, true));
        let (bad, kind) = match round % 8 {
            0 => (
                format!("{}-{}", text(v4, high), text(v4, low)),
                IpItemError::RangeReversed,
            ),
            1 => (
                format!("{v4_text}-{}", text(false, value(&mut rng, false))),
                IpItemError::RangeFamilyMixed,
            ),
            // Host bits below the prefix.
            2 => {
                let prefix = u32::try_from(rng.below(u64::from(width))).unwrap();
                let base = cidr(v4, value(&mut rng, v4), prefix).lo;
                (
                    format!("{}/{prefix}", text(v4, base | 1)),
                    IpItemError::Invalid,
                )
            }
            3 => (
                format!(
                    "{}/{}",
                    text(v4, low),
                    u64::from(width) + 1 + rng.below(200)
                ),
                IpItemError::Invalid,
            ),
            4 => (format!("::ffff:{v4_text}"), IpItemError::Invalid),
            5 => (
                format!("0{}.0.0.1", 1 + rng.below(99)),
                IpItemError::Invalid,
            ),
            6 => (format!("{}/", text(v4, low)), IpItemError::Invalid),
            _ => {
                let pad = [" ", "*", "%1", "]", "x", "-"][usize::try_from(rng.below(6)).unwrap()];
                (format!("{}{pad}", text(v4, low)), IpItemError::Invalid)
            }
        };
        assert_eq!(IpItem::parse(&bad), Err(kind), "{bad:?}");
        crate::fv::hit("373");
    }
}

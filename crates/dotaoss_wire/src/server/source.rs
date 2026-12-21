//! Who a connection comes from, as the bounds on connections that have not said Hello count it.
//!
//! An address counts in the groups it belongs to, each with a bound of its own: an IPv4 address
//! (also one mapped into IPv6) alone; an IPv6 address in its /64, since one subscriber is handed a
//! whole /64 and could take a fresh address for every connection, and in its /48, which one site
//! or one host of a provider holds. Behind a reverse proxy every peer is the proxy's address: the
//! server reads no `X-Forwarded-For`, which any peer could forge.

use std::net::{IpAddr, Ipv6Addr};
use std::ops::Deref;

/// Connections not past Hello one IPv4 address may hold.
pub const MAX_PER_IPV4: usize = 16;
/// Connections not past Hello one IPv6 /64 may hold.
pub const MAX_PER_IPV6_64: usize = 16;
/// Connections not past Hello one IPv6 /48 may hold.
pub const MAX_PER_IPV6_48: usize = 64;

/// Distinct groups [`Places`] tracks at most: two per pending admission (IPv6 /64 and /48).
const MAX_PLACE_GROUPS: usize = 2 * super::MAX_PENDING_CONNECTIONS;
const _: () = assert!(MAX_PLACE_GROUPS >= 2 * super::MAX_PENDING_CONNECTIONS);
const _: () = assert!(MAX_PLACE_GROUPS <= u16::MAX as usize);

/// A group of addresses a bound counts: its prefix, and how many bits long the prefix is.
#[derive(Clone, Copy, Debug, Eq)]
pub struct Group {
    prefix: IpAddr,
    bits: u8,
}

impl PartialEq for Group {
    fn eq(&self, other: &Self) -> bool {
        if self.bits != other.bits {
            return false;
        }
        match (self.prefix, other.prefix) {
            (IpAddr::V4(a), IpAddr::V4(b)) => a.to_bits() == b.to_bits(),
            (IpAddr::V6(a), IpAddr::V6(b)) => a.to_bits() == b.to_bits(),
            _ => false,
        }
    }
}

impl std::hash::Hash for Group {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
        match self.prefix {
            IpAddr::V4(v4) => {
                4u8.hash(state);
                v4.to_bits().hash(state);
            }
            IpAddr::V6(v6) => {
                6u8.hash(state);
                v6.to_bits().hash(state);
            }
        }
    }
}

#[cfg(all(test, kani))]
impl Group {
    pub(crate) const fn kani_prefix(self) -> IpAddr {
        self.prefix
    }

    pub(crate) const fn kani_bits(self) -> u8 {
        self.bits
    }
}

/// The one or two address groups an IP counts in, narrowest first, each with its bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Groups {
    pub narrow: (Group, usize),
    pub wide: Option<(Group, usize)>,
}

/// Fixed two-step iterator over [`Groups`], narrowest first.
pub struct GroupsIter {
    items: [Option<(Group, usize)>; 2],
    index: u8,
}

impl Iterator for GroupsIter {
    type Item = (Group, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let slot = self.items.get(usize::from(self.index))?;
        self.index = self.index.saturating_add(1);
        *slot
    }
}

impl Groups {
    /// Iterates over the one or two `(group, bound)` pairs, narrowest first.
    pub fn iter(&self) -> GroupsIter {
        GroupsIter {
            items: [Some(self.narrow), self.wide],
            index: 0,
        }
    }

    /// Captures the one or two [`Group`] keys without heap allocation.
    pub fn keys(&self) -> ReservedGroups {
        ReservedGroups::from_parts(self.narrow.0, self.wide.map(|(group, _)| group))
    }

    /// Whether `group` is one of this IP's groups.
    pub fn contains(&self, group: Group) -> bool {
        self.narrow.0 == group || self.wide.is_some_and(|(wide, _)| wide == group)
    }
}

/// Linear, stack-allocated reservation token for one or two [`Group`] keys.
///
/// Intentionally neither `Copy` nor `Clone`: callers consume it via [`Places::release`] so a
/// single reservation cannot be released twice.
#[must_use = "reserved places must be returned via Places::release"]
#[derive(Debug, PartialEq, Eq)]
pub struct ReservedGroups {
    groups: [Group; 2],
    len: u8,
}

impl ReservedGroups {
    pub(crate) const fn from_parts(narrow: Group, wide: Option<Group>) -> Self {
        match wide {
            Some(wide) => Self {
                groups: [narrow, wide],
                len: 2,
            },
            None => Self {
                groups: [narrow, narrow],
                len: 1,
            },
        }
    }

    pub fn as_slice(&self) -> &[Group] {
        self.groups.get(..usize::from(self.len)).unwrap_or_default()
    }

    pub(crate) const fn narrow(&self) -> Group {
        let [narrow, _] = self.groups;
        narrow
    }

    pub(crate) const fn wide(&self) -> Option<Group> {
        let [_, wide] = self.groups;
        if self.len > 1 { Some(wide) } else { None }
    }
}

impl Deref for ReservedGroups {
    type Target = [Group];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

/// The narrowest group of `ip`: its source, the one connection is told apart by.
pub fn source(ip: IpAddr) -> Group {
    groups(ip).narrow.0
}

/// The groups `ip` counts in, narrowest first, each with its bound.
pub fn groups(ip: IpAddr) -> Groups {
    let v6 = match ip {
        IpAddr::V4(v4) => {
            return Groups {
                narrow: (prefixed(IpAddr::V4(v4), 32), MAX_PER_IPV4),
                wide: None,
            };
        }
        IpAddr::V6(v6) => v6,
    };
    if let Some(v4) = v6.to_ipv4_mapped() {
        return Groups {
            narrow: (prefixed(IpAddr::V4(v4), 32), MAX_PER_IPV4),
            wide: None,
        };
    }
    let cut = |bits: u8| {
        let shift = 128u32.saturating_sub(u32::from(bits));
        let mask = u128::MAX.checked_shl(shift).unwrap_or(0);
        prefixed(IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & mask)), bits)
    };
    Groups {
        narrow: (cut(64), MAX_PER_IPV6_64),
        wide: Some((cut(48), MAX_PER_IPV6_48)),
    }
}

fn prefixed(prefix: IpAddr, bits: u8) -> Group {
    Group { prefix, bits }
}

/// How many places each group holds of something bounded per source.
///
/// Uses a bounded fixed-capacity array rather than a hash map: bounded memory, zero OS RNG,
/// and deterministic linear scan over at most `CAP` entries.
/// Owned exclusively by the async admission coordinator task (no locks required).
pub struct PlacesTable<const CAP: usize> {
    entries: [Option<(Group, u16)>; CAP],
}

/// Default-sized [`PlacesTable`] for [`MAX_PLACE_GROUPS`] pending admission groups.
pub type Places = PlacesTable<MAX_PLACE_GROUPS>;

impl<const CAP: usize> Default for PlacesTable<CAP> {
    fn default() -> Self {
        Self {
            entries: [None; CAP],
        }
    }
}

impl<const CAP: usize> PlacesTable<CAP> {
    fn count_of(&self, group: &Group) -> Option<u16> {
        for slot in &self.entries {
            if let Some((held, count)) = slot
                && held == group
            {
                return Some(*count);
            }
        }
        None
    }

    fn increment_group(&mut self, group: Group) {
        for slot in &mut self.entries {
            if let Some((held, count)) = slot
                && *held == group
            {
                *count = count.saturating_add(1);
                return;
            }
        }
        for slot in &mut self.entries {
            if slot.is_none() {
                *slot = Some((group, 1));
                return;
            }
        }
    }

    fn decrement_group(&mut self, group: Group) {
        for slot in &mut self.entries {
            if let Some((held, count)) = slot
                && *held == group
            {
                match count.checked_sub(1) {
                    Some(0) | None => *slot = None,
                    Some(next) => *count = next,
                }
                return;
            }
        }
    }

    /// Reserves a place in every group of `ip`, returning the reserved groups to release later;
    /// `None` when any group already holds its bound or the fixed table is full.
    pub fn try_take(&mut self, ip: IpAddr) -> Option<ReservedGroups> {
        self.try_take_groups(groups(ip))
    }

    /// Reserves a place in every `(group, bound)` of `ip_groups`, returning the reserved groups
    /// to release later; `None` when any group already holds its bound or the fixed table is full.
    pub(crate) fn try_take_groups(&mut self, ip_groups: Groups) -> Option<ReservedGroups> {
        let mut needed_slots: usize = 0;
        for (group, most) in ip_groups.iter() {
            match self.count_of(&group) {
                Some(count) => {
                    if usize::from(count) >= most || count.checked_add(1).is_none() {
                        return None;
                    }
                }
                None => {
                    if most == 0 {
                        return None;
                    }
                    needed_slots = needed_slots.saturating_add(1);
                }
            }
        }
        let free_slots = self
            .entries
            .iter()
            .map(|slot| usize::from(slot.is_none()))
            .fold(0usize, usize::saturating_add);
        if free_slots < needed_slots {
            return None;
        }
        self.increment_group(ip_groups.narrow.0);
        if let Some((wide, _)) = ip_groups.wide {
            self.increment_group(wide);
        }
        Some(ip_groups.keys())
    }

    /// Consumes a previously reserved token and releases its groups without underflow.
    pub fn release(&mut self, groups: ReservedGroups) {
        self.decrement_group(groups.narrow());
        if let Some(wide) = groups.wide() {
            self.decrement_group(wide);
        }
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_count_of(&self, group: &Group) -> u16 {
        self.count_of(group).unwrap_or(0)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_entry_count(&self) -> usize {
        self.entries.iter().filter(|slot| slot.is_some()).count()
    }
}

/// Keyless watchers one group of addresses may hold, in every group alike: they are never let
/// go for room, so a few per source are all one source may have.
pub const MAX_WATCHERS_PER_GROUP: usize = 4;

/// Whether a connection from `ip` would pass a bound of its groups, counting `peers`, the
/// addresses of the connections already held.
pub fn over_bound(ip: IpAddr, peers: impl Iterator<Item = IpAddr> + Clone) -> bool {
    over(ip, peers, |most| most)
}

/// Whether a watcher from `ip` would pass [`MAX_WATCHERS_PER_GROUP`] in a group of its,
/// counting `peers`, the addresses of the keyless watchers already held.
pub fn over_watchers_bound(ip: IpAddr, peers: impl Iterator<Item = IpAddr> + Clone) -> bool {
    over(ip, peers, |_| MAX_WATCHERS_PER_GROUP)
}

fn over(
    ip: IpAddr,
    peers: impl Iterator<Item = IpAddr> + Clone,
    bound: impl Fn(usize) -> usize,
) -> bool {
    groups(ip).iter().any(|(group, most)| {
        peers
            .clone()
            .filter(|peer| groups(*peer).contains(group))
            .count()
            >= bound(most)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an address")
    }

    #[test]
    fn an_ipv6_address_counts_in_its_64_and_its_48_and_a_mapped_ipv4_one_is_itself() {
        let a = ip("2001:db8:1:2:aaaa::1");
        assert_eq!(source(a), source(ip("2001:db8:1:2:ffff:1:2:3")));
        assert_ne!(source(a), source(ip("2001:db8:1:3::1")));
        assert_eq!(
            groups(a).wide.expect("/48").0,
            groups(ip("2001:db8:1:3::1")).wide.expect("/48").0
        );
        assert_ne!(
            groups(a).wide.expect("/48").0,
            groups(ip("2001:db8:2:2::1")).wide.expect("/48").0
        );
        // A /64 whose fourth group is zero is still not its /48.
        let zero = groups(ip("2001:db8:1::1"));
        assert_ne!(zero.narrow.0, zero.wide.expect("/48").0);
        assert_eq!(source(ip("::ffff:192.0.2.7")), source(ip("192.0.2.7")));
        assert!(groups(ip("192.0.2.7")).wide.is_none());
        assert!(groups(ip("::ffff:192.0.2.7")).wide.is_none());
    }

    #[test]
    fn a_place_is_refused_past_any_bound_of_its_groups_and_given_back_on_release() {
        let mut places = Places::default();
        let held: Vec<ReservedGroups> = (0..MAX_PER_IPV6_48)
            .map(|n| {
                places
                    .try_take(ip(&format!("2001:db8:1:{n:x}::1")))
                    .expect("room in the /48")
            })
            .collect();
        assert!(
            places.try_take(ip("2001:db8:1:ffff::1")).is_none(),
            "the /48 is full"
        );
        assert!(
            places.try_take(ip("2001:db8:2::1")).is_some(),
            "another /48 is not"
        );
        for groups in held {
            places.release(groups);
        }
        assert!(
            places.try_take(ip("2001:db8:1:ffff::1")).is_some(),
            "given back"
        );
    }

    #[test]
    fn places_linear_release_preserves_shared_groups_and_table_saturation_fails_closed() {
        let mut places = Places::default();
        // Two reservations sharing one IPv6 /48 (distinct /64s): releasing one preserves the other.
        let first = places.try_take(ip("2001:db8:a:1::1")).expect("first");
        let second = places.try_take(ip("2001:db8:a:2::1")).expect("second");
        let shared_48 = groups(ip("2001:db8:a:1::1")).wide.expect("/48").0;
        assert_eq!(places.count_of(&shared_48), Some(2));
        places.release(first);
        assert_eq!(
            places.count_of(&shared_48),
            Some(1),
            "releasing one reservation must leave sibling reservation's /48 count intact"
        );
        places.release(second);
        assert!(places.entries.iter().all(Option::is_none));

        // Fill all MAX_PLACE_GROUPS slots with distinct IPv6 /48s (2 groups each).
        let distinct_v6 = MAX_PLACE_GROUPS / 2;
        let mut held = Vec::new();
        for i in 0..distinct_v6 {
            let addr = ip(&format!("2001:db8:{i:x}:1::1"));
            held.push(places.try_take(addr).expect("fits in fixed table"));
        }
        assert!(
            places.try_take(ip("2001:db8:ffff:1::1")).is_none(),
            "saturated fixed table must fail closed"
        );
        for groups in held {
            places.release(groups);
        }
        assert!(places.entries.iter().all(Option::is_none));
    }
}

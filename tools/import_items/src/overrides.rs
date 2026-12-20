//! Where DotaOSS's numbers are not the install's: the game DotaOSS plays is Dota [`PATCH`], and an
//! install moves on with Valve's patches, or holds a number the game itself does not play by.
//! Each override names its evidence. One the install already agrees with is refused, so the
//! table never outlives its reason.

use crate::dec;
use crate::item::Item;

/// The patch DotaOSS plays.
pub const PATCH: &str = "7.42a";

/// What an override sets.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// `AbilityCooldown`, in seconds.
    Cooldown,
    /// `AbilitySharedCooldown`.
    SharedCooldown,
    /// One entry of `AbilityValues` by key; an empty override value removes a stale script key.
    Value(&'static str),
}

/// One number DotaOSS plays by instead of the install's.
pub struct Override {
    pub item: &'static str,
    pub field: Field,
    /// As a script writes it.
    pub value: &'static str,
    /// Where the number comes from: live Dota 7.42a verification or binary behavior.
    pub evidence: &'static str,
}

/// Every genuine binary-only item override (Class-B only; VPK-derivable properties are computed
/// in `item.rs` / `emit.rs`).
pub const OVERRIDES: &[Override] = &[
    Override {
        item: "item_refresher",
        field: Field::SharedCooldown,
        value: "refresher",
        evidence: "Build 7029 vscript_oracle: casting Refresher Orb puts Refresher Shard on shared cooldown (absent from items.txt)",
    },
    Override {
        item: "item_refresher_shard",
        field: Field::SharedCooldown,
        value: "refresher",
        evidence: "Build 7029: Refresher Shard shares cooldown group with Refresher Orb (absent from items.txt)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Cooldown,
        value: "0.5",
        evidence: "Build 7029 vscript_oracle: Ward Dispenser enforces 0.5 s plant cooldown (items.txt sets AbilityCooldown \"0\" on dispenser and \"1.0\" on individual wards)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Value("bonus_health"),
        value: "",
        evidence: "Dota 7.42a: Ward Dispenser grants no bonus health (items.txt retains a legacy 75)",
    },
];

/// `item` with the overrides that name it applied.
pub fn apply(item: &mut Item) -> Result<(), String> {
    for o in OVERRIDES.iter().filter(|o| o.item == item.key) {
        let fail = |why: String| format!("override of {} {:?}: {why}", o.item, o.field);
        let changed = match o.field {
            Field::Cooldown => replace(&mut item.cooldown, dec::milli(o.value).map_err(fail)?),
            Field::SharedCooldown => replace(&mut item.shared_cooldown, Some(o.value.to_owned())),
            Field::Value(key) => {
                if o.value.is_empty() {
                    let before = item.values.len();
                    item.values.retain(|(k, _)| k != key);
                    item.values.len() != before
                } else {
                    let target = dec::levels(o.value).map_err(fail)?;
                    let Some((_, slot)) = item.values.iter_mut().find(|(k, _)| k == key) else {
                        return Err(fail("item has no such value".into()));
                    };
                    replace(slot, target)
                }
            }
        };
        if !changed {
            return Err(fail("the install agrees already: drop the override".into()));
        }
    }
    Ok(())
}

/// Sets `slot` to `value`; whether that changed it.
fn replace<T: PartialEq>(slot: &mut T, value: T) -> bool {
    let changed = *slot != value;
    *slot = value;
    changed
}

#[cfg(test)]
mod tests {
    /// Exact-count ratchet on item overrides: only genuine Class-B binary-only overrides belong
    /// in `OVERRIDES`. Removing an override must shrink this exact count immediately.
    #[test]
    fn item_override_count_never_grows_above_class_b_cap() {
        const EXPECTED_CLASS_B_ITEM_OVERRIDES: usize = 4;
        assert_eq!(
            super::OVERRIDES.len(),
            EXPECTED_CLASS_B_ITEM_OVERRIDES,
            "OVERRIDES count drifted from {EXPECTED_CLASS_B_ITEM_OVERRIDES}; derive VPK fields in item.rs/emit.rs or shrink the exact ratchet"
        );
    }
}

//! Where bota's numbers are not the install's: the game bota plays is Dota [`PATCH`], and an
//! install moves on with Valve's patches, or holds a number the game itself does not play by.
//! Each override names its evidence. One the install already agrees with is refused, so the
//! table never outlives its reason.

use crate::dec;
use crate::item::Item;

/// The patch bota plays.
pub const PATCH: &str = "7.42a";

/// What an override sets.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// `AbilityCooldown`, in seconds.
    Cooldown,
    /// `AbilitySharedCooldown`.
    SharedCooldown,
    /// `ItemStockInitial`.
    StockInitial,
    /// One entry of `AbilityValues` by key; an empty override value removes a stale script key.
    Value(&'static str),
}

/// One number bota plays by instead of the install's.
pub struct Override {
    pub item: &'static str,
    pub field: Field,
    /// As a script writes it.
    pub value: &'static str,
    /// Where the number comes from: a Liquipedia page and what it says, or patch notes.
    pub evidence: &'static str,
}

/// Every override.
pub const OVERRIDES: &[Override] = &[
    Override {
        item: "item_refresher",
        field: Field::SharedCooldown,
        value: "refresher",
        evidence: "Build 6997 batch 14: Refresher Orb starts the Shard's 180 s cooldown",
    },
    Override {
        item: "item_refresher_shard",
        field: Field::SharedCooldown,
        value: "refresher",
        evidence: "Build 6997 batch 14: Refresher Shard starts the Orb's 180 s cooldown",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Cooldown,
        value: "0.5",
        evidence: "Liquipedia, Observer and Sentry Wards, changelog (2017): \"Fixed Plant cooldown \
                   not working\"; the dispenser waits the 0.5 s the wards wait between plantings \
                   in 7.42 (items.txt gives it none)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Value("bonus_health"),
        value: "",
        evidence: "Dota 7.42: Ward Dispenser grants no bonus health (items.txt retains a legacy 75)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Value("observer_cost"),
        value: "0",
        evidence: "Dota 7.42: Observer Ward costs 0 gold (items.txt retains 75 on the dispenser)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Value("sentry_cost"),
        value: "50",
        evidence: "Dota 7.42: Sentry Ward costs 50 gold (items.txt retains 100 on the dispenser)",
    },
    Override {
        item: "item_ward_dispenser",
        field: Field::Value("sentry_duration_minutes_tooltip"),
        value: "7",
        evidence: "Dota 7.42: Sentry Ward lasts 7 minutes / 420 s (items.txt retains 8 on the dispenser)",
    },
    Override {
        item: "item_gem",
        field: Field::StockInitial,
        value: "1",
        evidence: "Dota 7.42: Gem of True Sight starts with initial shop stock 1 (items.txt leaves ItemStockInitial unset)",
    },
    Override {
        item: "item_smoke_of_deceit",
        field: Field::Cooldown,
        value: "2.0",
        evidence: "Dota 7.42: Smoke of Deceit cast cooldown is 2.0 s (items.txt holds 1.0)",
    },
];

/// `item` with the overrides that name it applied.
pub fn apply(item: &mut Item) -> Result<(), String> {
    for o in OVERRIDES.iter().filter(|o| o.item == item.key) {
        let fail = |why: String| format!("override of {} {:?}: {why}", o.item, o.field);
        let changed = match o.field {
            Field::Cooldown => replace(&mut item.cooldown, dec::milli(o.value).map_err(fail)?),
            Field::SharedCooldown => replace(&mut item.shared_cooldown, Some(o.value.to_owned())),
            Field::StockInitial => {
                let target = dec::whole(o.value).map_err(fail)?;
                let Some((initial, _, _, _)) = &mut item.stock else {
                    return Err(fail("item has no stock".into()));
                };
                replace(initial, target)
            }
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

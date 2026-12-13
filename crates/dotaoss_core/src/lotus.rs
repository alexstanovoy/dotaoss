//! The Lotus Pools at Dota 7.41f: two invulnerable buildings that grow Healing
//! Lotuses for any hero to pluck by standing in them.
//!
//! Sources, tagged where each number is used: `[ENT:n]` the entity blocks of
//! the map's `maps/dota/entities/default_ents.vents` (7.41f), shifted by half
//! the map like every landmark; `[U]` and `[A]` the lines of the game's
//! `scripts/npc/npc_units.txt` and `npc_abilities.txt` (`npc_dota_lotus_pool`,
//! `ability_lotus_pool`, `ability_pluck_lotus`), `[I]` those of `items.txt`
//! (`item_famango`, `item_great_famango`, `item_greater_famango` and their
//! recipes); `[BIN]` the server's convar names (`dota_lotus_respawn_time`,
//! `dota_lotuses_max`); `[PN v]` Valve's patch notes of version `v`; `[LIQ
//! page]` Liquipedia's *Lotus Pool* and *Healing Lotus* (read 2026-10-30).

use dotaoss_proto::{GameSpan, ItemId, LotusTier, TickRate};

use crate::rules::{self, MatchSchedule};
use crate::{BARE_UNIT, Cadence, ITEMS, UnitDef};
use dotaoss_proto::UnitKind;

/// A pool's health [U]; it is invulnerable all the same [LIQ Lotus Pool].
pub const POOL_HP: i32 = 450;
/// How far from a pool's centre a hero must stand to pluck: `radius` 350
/// [A, PN 7.38].
pub const POOL_RADIUS: i32 = 350;
/// How many lotuses a pool holds at most [LIQ Lotus Pool: "Max Lotuses: 6",
/// BIN `dota_lotuses_max`].
pub const POOL_MAX_LOTUSES: u8 = 6;
/// Ticks between two lotuses a pool grows, on the game clock counted from the horn: 3 minutes
/// [PN 7.33; LIQ Lotus Pool: "Replenish Interval: 180", BIN
/// `dota_lotus_respawn_time`], at the exact minute mark [PN 7.35]. A pool
/// starts empty. A lotus that would grow while the pool is full does not.
pub const POOL_GROWTH: Cadence = pool_growth(TickRate::DOTA);

pub const fn pool_growth(rate: TickRate) -> Cadence {
    Cadence::seconds(180, 180, rate)
}
/// The tick pools start growing Great Healing Lotuses: when Tier 4 neutral items
/// unlock (50:00 in 7.42a's 4-tier neutral schedule `0/15/30/50`) [PN 7.38; LIQ Lotus Pool].
/// In 4-tier Dota 7.42a (build 6997), Tier 4 is also the final neutral tier, so pools jump
/// directly from Healing Lotuses to Greater Healing Lotuses at 50:00 (live-verified).
pub const GREAT_LOTUS: GameSpan =
    GameSpan::from_millis(crate::neutral_item_data::NEUTRAL_CRAFTING.tiers[3].start_seconds * 1000);
pub const GREAT_AFTER_HORN: u32 = rules::dota_ticks(GREAT_LOTUS);
/// The tick pools start growing Greater Healing Lotuses: Tier 5 neutral items when present,
/// otherwise Tier 4 (`50:00` in 4-tier Dota 7.42a build 6997, live-verified).
pub const GREATER_LOTUS: GameSpan = if crate::neutral_item_data::NEUTRAL_CRAFTING.tiers.len() > 4 {
    GameSpan::from_millis(crate::neutral_item_data::NEUTRAL_CRAFTING.tiers[4].start_seconds * 1000)
} else {
    GREAT_LOTUS
};
pub const GREATER_AFTER_HORN: u32 = rules::dota_ticks(GREATER_LOTUS);

/// Ticks a hero plucks the first lotus of a row: `first_lotus_pickup_time` 1.5
/// [A].
pub const FIRST_PLUCK_TICKS: u32 = rules::dota_ticks(GameSpan::from_millis(1500));
/// Ticks each lotus after the first of a row takes, by its place: each takes
/// 30% less than the one before (`pickup_time_reduction_pct` 70 [A, PN 7.38]),
/// down to `min_lotus_pickup_time` 0.3 s [A]: 1.5, 1.05, 0.74, 0.51, 0.36, 0.3
/// seconds [LIQ Lotus Pool].
pub const PLUCK_TICKS: [u32; 6] = [FIRST_PLUCK_TICKS, 32, 22, 15, 11, 9];

/// The Dota map's two Lotus Pools, shifted like every landmark.
pub use crate::map_data::DOTA_LOTUS_POOLS;

/// A Lotus Pool: an invulnerable building of the neutral team on the filler
/// hull that sees 500 round it by day and by night [U].
pub const LOTUS_POOL: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_lotus_pool"),
    kind: UnitKind::LotusPool,
    max_hp: POOL_HP,
    day_vision: 500,
    night_vision: 500,
    collision: rules::FILLER_COLLISION,
    bound: rules::FILLER_BOUND,
    invulnerable: true,
    ..BARE_UNIT
};

/// Ticks from `clock` to the next lotus a pool grows.
pub fn next_growth_in(clock: u32, schedule: impl Into<MatchSchedule>) -> u32 {
    let schedule = schedule.into();
    let growth = pool_growth(schedule.tick_rate());
    let first = schedule.horn().index().saturating_add(growth.first);
    if clock < first {
        first - clock
    } else {
        growth.period - (clock - first) % growth.period
    }
}

/// Which lotus a pool grows at a tick of the game clock.
pub fn grown_at(clock: u32, schedule: impl Into<MatchSchedule>) -> LotusTier {
    let schedule = schedule.into();
    let elapsed = clock.saturating_sub(schedule.horn().index());
    if elapsed >= schedule.ticks(GREATER_LOTUS) {
        LotusTier::Greater
    } else if elapsed >= schedule.ticks(GREAT_LOTUS) {
        LotusTier::Great
    } else {
        LotusTier::Healing
    }
}

/// The item a lotus of a tier is.
pub const fn lotus_item(tier: LotusTier) -> ItemId {
    match tier {
        LotusTier::Healing => ItemId::HEALING_LOTUS,
        LotusTier::Great => ItemId::GREAT_HEALING_LOTUS,
        LotusTier::Greater => ItemId::GREATER_HEALING_LOTUS,
    }
}

/// Lotuses of a lower tier rounded up into the tier a pool grows from now
/// on, as many of each as its next tier's recipe takes (three healing
/// lotuses make a great one, two great ones a greater one), and one left
/// over still makes one [PN 7.38; LIQ Lotus Pool: "All existing lower-tier
/// Lotuses get rounded up and combined into a higher tier"].
pub const fn rounded_up(held: u8, from: LotusTier, to: LotusTier) -> u8 {
    let mut count = held;
    let mut tier = from;
    while (tier as u8) < (to as u8) {
        tier = match tier {
            LotusTier::Healing => LotusTier::Great,
            LotusTier::Great | LotusTier::Greater => LotusTier::Greater,
        };
        let recipe = ITEMS[lotus_item(tier).0 as usize].charge_recipes[0];
        count = count.div_ceil(recipe.len() as u8);
    }
    count
}

/// How near a hero must stand to take a lotus lying on the ground: 275
/// [LIQ Healing Lotus: "a total 275 pick-up range, compared to the 150 range
/// of all other items"].
pub const LOTUS_TAKE_RANGE: i32 = 275;

/// Whether a tier's lotus is built by one recipe of lotuses of the tier
/// below alone, as [`rounded_up`] reads it.
const fn built_of(tier: LotusTier, below: LotusTier) -> bool {
    let recipes = ITEMS[lotus_item(tier).0 as usize].charge_recipes;
    if recipes.len() != 1 || recipes[0].is_empty() || recipes[0].len() > u8::MAX as usize {
        return false;
    }
    let mut at = 0;
    while at < recipes[0].len() {
        if recipes[0][at].0 != lotus_item(below).0 {
            return false;
        }
        at += 1;
    }
    true
}

const _: () = {
    assert!(built_of(LotusTier::Great, LotusTier::Healing));
    assert!(built_of(LotusTier::Greater, LotusTier::Great));
    assert!(PLUCK_TICKS[PLUCK_TICKS.len() - 1] > 0);
    assert!(GREAT_AFTER_HORN <= GREATER_AFTER_HORN);
    assert!(DOTA_LOTUS_POOLS.len() <= dotaoss_proto::MAX_LOTUS_POOLS);
};

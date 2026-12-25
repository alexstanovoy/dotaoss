//! A place at the match, and what belongs to a player rather than to a body.

use dotaoss_proto::{HeroId, ItemId, SlotId, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Buyback, DamageLedger, Drift, Entity, Inventory};

/// Hard cap on tracked recent teleport entries to bound memory and state-hash work.
pub const MAX_RECENT_TELEPORTS: usize = 32;

/// A recent allied teleport start tracked for the multi-TP channel penalty
/// (`1100u` radius, `25s` window).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct RecentTeleport {
    pub seat: SlotId,
    pub team: Team,
    pub at: Vec2,
    pub started: u32,
}

/// Tag under which non-empty [`RecentTeleports`] enters the world state hash.
const RECENT_TELEPORTS_HASH_TAG: u8 = 0xD4;

/// World-level log of recent non-fountain teleports for the multi-TP penalty.
/// Contributes zero bytes to [`StateHash`] when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct RecentTeleports(pub Vec<RecentTeleport>);

impl StateHash for RecentTeleports {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.0.is_empty() {
            return;
        }
        fnv.u8(RECENT_TELEPORTS_HASH_TAG);
        fnv.u32(self.0.len() as u32);
        for entry in &self.0 {
            entry.seat.state_hash(fnv);
            fnv.team(entry.team);
            entry.at.state_hash(fnv);
            entry.started.state_hash(fnv);
        }
    }
}

/// The ticks a specialist body that holds no seat (a Tempest Double, a Meepo clone, a Spirit
/// Bear) owes on kinds of items, as [`Seat::item_clocks`] are its seat's hero's.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct ItemClocks(pub Vec<(ItemId, u32)>);

/// A Town Portal Scroll being read by a seat's hero or a specialist body, and the sight it
/// leaves where it lands for a moment after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Teleport {
    /// The allied building it carries to.
    pub building: Entity,
    /// Where the hero lands.
    pub landing: Vec2,
    /// The tick the channel began.
    pub started: u32,
    /// The tick it carries, unless broken off first.
    pub lands: u32,
    /// Whether the channel is still under way. Once it is not, all that is
    /// left is the sight at `landing` until `sight_until`.
    pub live: bool,
    /// The last tick its side sees around `landing`: while it is live,
    /// [`dotaoss_core::rules::SCROLL_SIGHT_LINGER_TICKS`] past `lands`; once
    /// it ended, that long past the end.
    pub sight_until: u32,
    /// Radius of that sight: the scroll's.
    pub sight_radius: i32,
}

/// What a side's scoreboard shows of a seat's hero: as it stood the last
/// time that side saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Sighting {
    pub level: u8,
    pub xp: i32,
    /// The tick it was seen on; none before it ever was.
    pub at: Option<u32>,
}

impl Sighting {
    /// A hero as every match starts it, not yet seen.
    pub const START: Sighting = Sighting {
        level: 1,
        xp: 0,
        at: None,
    };
}

/// One enemy seat's participation in this hero's current life.
#[derive(Clone, Copy, Debug, StateHash, Specimen)]
pub struct HeroContribution {
    pub by: SlotId,
    /// Last damage or debuff, for assists and their gold.
    pub at: u32,
    /// Last damage separately: a later debuff cannot renew kill credit.
    pub damage_at: Option<u32>,
}

/// The tag a seat's respawn spot goes into the world fingerprint under.
const RESPAWN_SPOT_HASH_TAG: u8 = 0xB8;

/// Where a seat's fallen hero rises, on a map whose heroes rise where they
/// fell: the spot it fell on, until it rises, and the ticks it has waited past
/// its time for clear ground there. Empty on every other map, and the
/// fingerprint of a match on one carries nothing of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct RespawnSpot {
    pub at: Option<Vec2>,
    pub waited: u32,
}

impl StateHash for RespawnSpot {
    fn state_hash(&self, fnv: &mut Fnv) {
        let Some(at) = self.at else {
            return;
        };
        fnv.u8(RESPAWN_SPOT_HASH_TAG);
        at.state_hash(fnv);
        self.waited.state_hash(fnv);
    }
}

/// One player's place at the match. Everything here outlives the body.
#[derive(Clone, Debug, StateHash, Specimen)]
pub struct Seat {
    /// Which place this is.
    pub slot: SlotId,
    /// Which side it plays.
    pub team: Team,
    /// Which hero it picked.
    pub hero: HeroId,
    /// Its hero: one entity from the first time it stands to the end of the
    /// match, dead or alive, as Dota's ("After the first spawn, a hero is
    /// not created again. However, it respawns", Liquipedia, *Hero (unit
    /// type)*).
    pub unit: Option<Entity>,
    /// Total gold in hand.
    pub gold: i32,
    /// Gold earned over the match, spent or not, less what deaths cost.
    pub net_worth: i32,
    /// Consumed item upgrades are permanent across death and buyback.
    pub upgrades: dotaoss_proto::HeroUpgrades,
    /// Experience gathered.
    pub xp: i32,
    /// Level reached.
    pub level: u8,
    /// Ticks before its fallen hero stands again; nonzero exactly while it
    /// lies dead.
    pub respawn_left: u32,
    /// A reincarnation returns here instead of to the fountain.
    pub reincarnating_at: Option<Vec2>,
    /// The tick its hero last fell: what was bought since may be sold back
    /// while it lies dead, as in Dota.
    pub fell: u32,
    /// What waits in the stash at the fountain.
    pub stash: Inventory,
    /// Its courier: one entity from the first time it stands, dead or alive,
    /// as Dota's.
    pub courier: Option<Entity>,
    /// Ticks before its fallen courier stands again; nonzero exactly while it
    /// lies dead.
    pub courier_left: u32,
    /// Ticks owed on a kind of item, whichever stack of it is held next.
    pub item_clocks: Vec<(ItemId, u32)>,
    /// Enemy heroes brought down.
    pub kills: u16,
    /// Enemy heroes brought down since its own body last fell. Prices its
    /// head.
    pub streak: u16,
    /// Times its own body was brought down.
    pub deaths: u16,
    /// Kills it helped with.
    pub assists: u16,
    /// Enemy units it landed the last blow on.
    pub last_hits: u16,
    /// Its own units it brought down.
    pub denies: u16,
    /// Raw fixed-point damage its hero dealt to enemy heroes after mitigation.
    pub hero_damage: i64,
    /// Raw fixed-point damage its hero dealt to enemy structures after mitigation.
    pub structure_damage: i64,
    /// The scroll its hero reads, or read a moment ago.
    pub teleport: Option<Teleport>,
    /// Its hero as each side last saw it, Radiant's then Dire's: the level
    /// and experience the other side's scoreboard shows.
    pub sighted: [Sighting; 2],
    /// A seat a cheat created for its hero alone: driven by no player, and
    /// no death of it counts against its side.
    pub created: bool,
    /// Its hero takes no damage (a cheat), dead and back again.
    pub invulnerable: bool,
    /// Recent enemy participation, one entry per seat: who assisted this life.
    pub hurt_by: Vec<HeroContribution>,
    /// The blows its hero took in the last ten seconds, for the kill cam of its next fall.
    #[state_hash(
        skip = "a log only the kill cam reads: it never changes what the simulation does, and the views that carry it are pinned by their stream digests"
    )]
    pub recap_ledger: DamageLedger,
    /// The kill cam of its latest fall, told while its hero lies dead of it.
    #[state_hash(
        skip = "what the kill cam read off the ledger when the hero fell: told to the views, read by nothing in the simulation"
    )]
    pub death_recap: Option<dotaoss_proto::DeathRecap>,
    /// Its buyback: the cooldown, and what its hero's next death owes.
    pub buyback: Buyback,
    /// Where its fallen hero rises, when the map raises it where it fell.
    pub respawn_spot: RespawnSpot,
    /// The part protected from the death penalty.
    #[state_hash(ext = 0xDB)]
    reliable_gold: i32,
    /// Gold every credit was worth before the purse's cap, summed over the match: what the
    /// events tell of a credit a full purse took none of.
    #[state_hash(skip = "told in events only: nothing in the game reads it")]
    gold_gross: i64,
    /// Number of Black King Bar Avatar activations used by this hero (tracks 9/8/7s decay).
    #[state_hash(ext = 0xDB)]
    pub bkb_uses: u8,
    /// Permanent departure. Allies can drive this seat's bodies.
    #[state_hash(ext = 0xDC)]
    pub abandoned: bool,
    /// Whether `upgrades.scepter_blessing` was gifted by Alchemist (worth 4200g, not 5800g).
    #[state_hash(ext = 0xDD)]
    pub scepter_gifted: bool,
    /// Server-local option: disables idle/hold auto-attack acquisition for this seat's hero
    /// without applying `ModifierKind::Disarmed`. Explicit `Order::Attack`, taunts, and duels
    /// still attack. Zero bytes in `StateHash` when `false`.
    #[state_hash(ext = 0xDE)]
    pub no_auto_attack: bool,
}

/// Damage within twenty seconds can credit a creep or tower finish to its sole
/// enemy hero damager [LIQ Gold]. Also used for the scoreboard's assist ledger:
/// its engine window is not published, so this existing assist policy shares
/// the documented kill-credit window. AoE assist gold also uses this policy
/// where the wiki leaves the participation window unspecified.
pub const KILL_CREDIT_WINDOW_TICKS: u32 = 20 * dotaoss_core::rules::TICKS_PER_SECOND;

impl Seat {
    /// Notes that the enemy seat `by` hurt this seat's hero on `tick`.
    pub fn note_hurt_by(&mut self, by: SlotId, tick: u32) {
        self.note_contribution(by, tick, None);
    }

    /// Records damage without allowing a later debuff to renew it.
    pub fn note_damage_by(&mut self, by: SlotId, tick: u32) {
        self.note_contribution(by, tick, Some(tick));
    }

    /// One entry a seat, so no more than a match has seats.
    fn note_contribution(&mut self, by: SlotId, at: u32, damage_at: Option<u32>) {
        if let Some(held) = self.hurt_by.iter_mut().find(|held| held.by == by) {
            held.at = at;
            held.damage_at = damage_at.or(held.damage_at);
        } else {
            self.hurt_by.push(HeroContribution { by, at, damage_at });
        }
    }

    /// The enemy seat slots that hurt this seat's hero within [`KILL_CREDIT_WINDOW_TICKS`] of
    /// `tick`, but the killer's, in slot order.
    pub fn assisted_by(&self, tick: u32, killer: Option<SlotId>) -> Vec<SlotId> {
        let mut slots: Vec<SlotId> = self
            .hurt_by
            .iter()
            .filter(|held| {
                Some(held.by) != killer && tick.saturating_sub(held.at) <= KILL_CREDIT_WINDOW_TICKS
            })
            .map(|held| held.by)
            .collect();
        slots.sort_unstable();
        slots
    }
}

impl Seat {
    /// A place at the start of a match.
    pub fn new(slot: SlotId, team: Team, hero: HeroId, gold: i32, stash_slots: usize) -> Seat {
        let purse = Purse::starting(gold);
        Seat {
            slot,
            team,
            hero,
            unit: None,
            gold: purse.gold(),
            reliable_gold: purse.reliable(),
            gold_gross: 0,
            net_worth: purse.gold(),
            upgrades: dotaoss_proto::HeroUpgrades::default(),
            bkb_uses: 0,
            abandoned: false,
            scepter_gifted: false,
            no_auto_attack: false,
            xp: 0,
            level: 1,
            respawn_left: 0,
            reincarnating_at: None,
            fell: 0,
            stash: Inventory::stash(stash_slots),
            courier: None,
            courier_left: 0,
            item_clocks: Vec::new(),
            kills: 0,
            streak: 0,
            deaths: 0,
            assists: 0,
            last_hits: 0,
            denies: 0,
            hero_damage: 0,
            structure_damage: 0,
            teleport: None,
            sighted: [Sighting::START; 2],
            created: false,
            invulnerable: false,
            hurt_by: Vec::new(),
            recap_ledger: DamageLedger::default(),
            death_recap: None,
            buyback: Buyback::default(),
            respawn_spot: RespawnSpot::default(),
        }
    }

    pub(crate) fn reliable_gold(&self) -> i32 {
        self.reliable_gold
    }

    /// Gold every credit of the seat was worth before the purse's cap, over the match.
    pub(crate) fn gold_gross(&self) -> i64 {
        self.gold_gross
    }

    /// Gold that may be lost on death.
    pub(crate) fn unreliable_gold(&self) -> i32 {
        self.purse().unreliable()
    }

    fn purse(&self) -> Purse {
        Purse {
            gold: self.gold,
            reliable: self.reliable_gold,
        }
    }

    fn set_purse(&mut self, purse: Purse) {
        self.gold = purse.gold();
        self.reliable_gold = purse.reliable();
    }

    /// Credits earned gold and net worth up to their common capacity. Invalid negative
    /// credits pay zero. The protected balance must already lie within the purse.
    pub(crate) fn earn_gold(&mut self, amount: i32, pool: GoldPool) -> i32 {
        if amount < 0 {
            return 0;
        }
        let mut purse = self.purse();
        let paid = purse.earn(amount.min(i32::MAX.saturating_sub(self.net_worth)), pool);
        self.set_purse(purse);
        self.gold_gross = self.gold_gross.saturating_add(i64::from(amount));
        self.net_worth += paid;
        paid
    }

    /// Pays a cost from unreliable gold first. One the purse does not hold drifted, and nothing
    /// is paid.
    pub(crate) fn spend_gold(&mut self, amount: i32) -> Result<(), Drift> {
        let mut purse = self.purse();
        purse.spend(amount)?;
        self.set_purse(purse);
        Ok(())
    }

    /// Sales, refunds and scripted gold change only the unreliable pool and do not earn a bounty.
    pub(crate) fn adjust_gold(&mut self, amount: i32) {
        let mut purse = self.purse();
        purse.adjust(amount);
        self.set_purse(purse);
    }

    /// Adjusts reliable gold directly (cheat staging), preserving `0 <= reliable_gold <= gold <= MAX_HELD_GOLD`.
    pub(crate) fn adjust_reliable_gold(&mut self, amount: i32) {
        let mut purse = self.purse();
        purse.adjust_reliable(amount);
        self.set_purse(purse);
    }

    pub(crate) fn keep_purse(&mut self, previous: &Self) {
        self.set_purse(previous.purse());
    }

    /// Whether its hero lies dead, waiting to stand again.
    pub fn dead(&self) -> bool {
        self.respawn_left > 0
    }

    /// Whether a stack of this seat's may not be sold now, by whichever unit
    /// the order names: while its hero lies dead, what was bought before the
    /// fall stays unsold ("Items cannot be sold while dead, unless they were
    /// purchased during that death", against buyback abuse).
    pub(crate) fn unsellable_while_down(&self, stack: &crate::game::ItemStack) -> bool {
        self.dead() && stack.bought_tick < self.fell
    }
}

/// The gold of a seat and the part of it that no death takes. What changes one keeps
/// `0 <= reliable <= gold <= MAX_HELD_GOLD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Purse {
    gold: i32,
    reliable: i32,
}

impl Purse {
    /// As much of `gold` as a purse holds, none of it reliable.
    pub(crate) fn starting(gold: i32) -> Self {
        Self {
            gold: gold.clamp(0, dotaoss_core::rules::MAX_HELD_GOLD),
            reliable: 0,
        }
    }

    pub(crate) fn gold(self) -> i32 {
        self.gold
    }

    pub(crate) fn reliable(self) -> i32 {
        self.reliable
    }

    pub(crate) fn unreliable(self) -> i32 {
        self.gold.saturating_sub(self.reliable).max(0)
    }

    fn headroom(self) -> i32 {
        dotaoss_core::rules::MAX_HELD_GOLD
            .saturating_sub(self.gold)
            .max(0)
    }

    /// Takes in what fits of `amount` and answers how much that was: nothing of a negative one.
    pub(crate) fn earn(&mut self, amount: i32, pool: GoldPool) -> i32 {
        debug_assert!(
            (0..=self.gold).contains(&self.reliable),
            "reliable gold must fit the purse"
        );
        let paid = amount.min(self.headroom()).max(0);
        self.gold += paid;
        if pool == GoldPool::Reliable {
            self.reliable += paid;
        }
        paid
    }

    /// Pays `amount`, the unreliable gold first, or changes nothing.
    pub(crate) fn spend(&mut self, amount: i32) -> Result<(), Drift> {
        if !(0..=self.gold).contains(&amount) {
            return Err(Drift::new("a gold debit does not fit the purse"));
        }
        if !(0..=self.gold).contains(&self.reliable) {
            return Err(Drift::new("reliable gold does not fit the purse"));
        }
        self.reliable -= amount.saturating_sub(self.unreliable()).max(0);
        self.gold -= amount;
        Ok(())
    }

    /// Moves the unreliable gold by as much of `amount` as there is and as fits.
    pub(crate) fn adjust(&mut self, amount: i32) {
        self.gold += amount.clamp(-self.unreliable(), self.headroom());
    }

    /// As [`Self::adjust`], for the reliable gold.
    pub(crate) fn adjust_reliable(&mut self, amount: i32) {
        let adjustment = amount.clamp(-self.reliable, self.headroom());
        self.reliable += adjustment;
        self.gold += adjustment;
    }
}

/// Which part of a purse can be lost on death.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoldPool {
    Unreliable,
    Reliable,
}

impl crate::engine::StateHash for dotaoss_proto::HeroUpgrades {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        if self.shard || self.scepter_blessing {
            0xa7u8.state_hash(fnv);
            self.shard.state_hash(fnv);
            self.scepter_blessing.state_hash(fnv);
        }
        if self.moon_shard {
            0xa8u8.state_hash(fnv);
            self.moon_shard.state_hash(fnv);
        }
        if self.scepter_option != 0 || self.shard_option != 0 {
            0xa9u8.state_hash(fnv);
            self.scepter_option.state_hash(fnv);
            self.shard_option.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for dotaoss_proto::HeroUpgrades {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            shard: true,
            scepter_blessing: true,
            moon_shard: true,
            scepter_option: 3,
            shard_option: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_new_clamps_negative_starting_gold_to_zero_before_earn_gold() {
        let mut seat = Seat::new(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, -2, 6);
        assert_eq!(seat.gold, 0);
        assert_eq!(seat.net_worth, 0);
        assert_eq!(seat.reliable_gold(), 0);
        assert_eq!(seat.earn_gold(5, GoldPool::Unreliable), 5);
        assert_eq!(seat.gold, 5);
        assert_eq!(seat.net_worth, 5);
    }
}

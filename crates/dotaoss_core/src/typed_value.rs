//! The values of an imported ability as fields: each hero's generated `data.rs` gives every
//! ability row a struct with one [`Lv`] a value, named for its Dota key, so a key a rule reads
//! is checked when the crate builds and no key is looked up while the game runs.

use core::num::NonZeroU8;

use dotaoss_proto::{TalentSlot, Talents};

use crate::item_data::str_eq;
use crate::{AbilityValue, Bonus, Dec, HERO_LEVELUP};

/// The Dota key of the Scepter's bonus of a value.
pub const SCEPTER_BONUS: &str = "special_bonus_scepter";
/// The Dota key of the Shard's bonus of a value.
pub const SHARD_BONUS: &str = "special_bonus_shard";

/// What grants one bonus of a value, resolved from the bonus's key when the table is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BonusRef {
    /// A talent: its slot in the tree of the hero the ability is imported for
    /// ([`BonusRef::NO_SLOT`] when that tree holds none), and its key, for a tree that holds
    /// the talent at another slot (a drafted or a stolen ability's, or a tree of a test).
    Talent { slot: u8, key: &'static str },
    /// Aghanim's Scepter.
    Scepter,
    /// Aghanim's Shard.
    Shard,
    /// The level of the hero holding the ability ([`Bonus::HeroLevels`]): never learned.
    HeroLevel,
    /// One numbered option of Aghanim's Scepter (`special_bonus_scepter_2`, the KV's
    /// `ScepterUpgradeID`): Invoker's kit offers several, and a body holding a Scepter plays
    /// only the one it chose.
    ScepterChoice(NonZeroU8),
    /// One numbered option of Aghanim's Shard (`special_bonus_shard_1`, `ShardUpgradeID`), as
    /// [`BonusRef::ScepterChoice`] is of the Scepter.
    ShardChoice(NonZeroU8),
}

impl BonusRef {
    /// The slot of a talent the tree of its hero does not hold.
    pub const NO_SLOT: u8 = u8::MAX;

    /// A talent at `slot` of its hero's tree.
    pub const fn talent(slot: u8, key: &'static str) -> Self {
        BonusRef::Talent { slot, key }
    }

    /// The Scepter's numbered option `option`. Fails the build for option 0, which is no
    /// option but the Scepter itself.
    pub const fn scepter_choice(option: u8) -> Self {
        BonusRef::ScepterChoice(NonZeroU8::new(option).expect("an upgrade option counts from 1"))
    }

    /// The Shard's numbered option `option`, as [`BonusRef::scepter_choice`].
    pub const fn shard_choice(option: u8) -> Self {
        BonusRef::ShardChoice(NonZeroU8::new(option).expect("an upgrade option counts from 1"))
    }

    /// Whether this is what the script names `key`.
    pub const fn names(self, key: &str) -> bool {
        let scepter = upgrade_option(key, SCEPTER_BONUS);
        let shard = upgrade_option(key, SHARD_BONUS);
        match self {
            BonusRef::Talent { key: talent, .. } => {
                str_eq(talent, key)
                    && scepter.is_none()
                    && shard.is_none()
                    && !str_eq(key, HERO_LEVELUP)
            }
            BonusRef::Scepter => matches!(scepter, Some(0)),
            BonusRef::Shard => matches!(shard, Some(0)),
            BonusRef::HeroLevel => str_eq(key, HERO_LEVELUP),
            BonusRef::ScepterChoice(option) => matches!(scepter, Some(n) if n == option.get()),
            BonusRef::ShardChoice(option) => matches!(shard, Some(n) if n == option.get()),
        }
    }

    /// Whether a Scepter grants this (any of its options).
    pub const fn by_scepter(self) -> bool {
        matches!(self, BonusRef::Scepter | BonusRef::ScepterChoice(_))
    }

    /// Whether a Shard grants this (any of its options).
    pub const fn by_shard(self) -> bool {
        matches!(self, BonusRef::Shard | BonusRef::ShardChoice(_))
    }
}

/// Which bonus of the upgrade whose bonus key is `upgrade` the key `key` is: 0 for that key
/// itself, `n` for its numbered option (`special_bonus_scepter_2`, as Invoker's orbs number
/// theirs), and nothing for any other key.
pub const fn upgrade_option(key: &str, upgrade: &str) -> Option<u8> {
    let (key, upgrade) = (key.as_bytes(), upgrade.as_bytes());
    if key.len() < upgrade.len() {
        return None;
    }
    let mut at = 0;
    while at < upgrade.len() {
        if key[at] != upgrade[at] {
            return None;
        }
        at += 1;
    }
    if key.len() == upgrade.len() {
        return Some(0);
    }
    if key[at] != b'_' || key.len() == at + 1 {
        return None;
    }
    at += 1;
    let mut option: u8 = 0;
    while at < key.len() {
        if !key[at].is_ascii_digit() {
            return None;
        }
        option = match option.checked_mul(10) {
            Some(tens) => match tens.checked_add(key[at] - b'0') {
                Some(option) => option,
                None => return None,
            },
            None => return None,
        };
        at += 1;
    }
    if option == 0 { None } else { Some(option) }
}

/// One value of an imported ability with what grants each of its bonuses: what a rule reads in
/// place of the value's key.
#[derive(Clone, Copy, Debug)]
pub struct Lv {
    /// The value as the script has it.
    pub value: &'static AbilityValue,
    /// What grants each of [`AbilityValue::bonuses`], in their order.
    pub bonus: &'static [BonusRef],
}

impl Lv {
    /// The value with the grantor of each of its bonuses. Fails the build when they disagree
    /// with the value's bonuses.
    pub const fn new(value: &'static AbilityValue, bonus: &'static [BonusRef]) -> Self {
        assert!(
            value.bonuses.len() == bonus.len(),
            "a bonus without its grantor"
        );
        let mut at = 0;
        while at < bonus.len() {
            assert!(
                bonus[at].names(value.bonuses[at].0),
                "a bonus resolved to another grantor"
            );
            at += 1;
        }
        Self { value, bonus }
    }

    /// A value without bonuses. Fails the build when it has some.
    pub const fn plain(value: &'static AbilityValue) -> Self {
        Self::new(value, &[])
    }

    /// The number at level `level`, counted from zero, without bonuses.
    pub const fn at(&self, level: usize) -> Dec {
        self.value.at(level)
    }

    /// The number at level `level` with any Aghanim's Scepter bonus resolved by grantor
    /// ([`BonusRef::Scepter`]), never by positional index.
    pub const fn at_with_scepter(&self, level: usize) -> Dec {
        let mut total = self.at(level);
        let mut at = 0;
        while at < self.bonus.len() {
            if matches!(self.bonus[at], BonusRef::Scepter) {
                total = self.value.bonuses[at].1.applied(total, level);
            }
            at += 1;
        }
        total
    }

    /// The first level's number, without bonuses.
    pub const fn first(&self) -> Dec {
        self.value.first()
    }

    /// How many ranks the script gives the value a number for ([`crate::edda_value`]).
    pub const fn ranks(&self) -> usize {
        self.value.ranks()
    }

    /// Whether the script marks the value `affected_by_aoe_increase = 1`.
    pub const fn aoe(&self) -> bool {
        self.value.aoe
    }

    /// The number at `level` with the bonus of every grantor `held` holds for applied in the
    /// script's order, the hero's level aside: [`AbilityValue::talented`] without keys.
    pub fn held(&self, level: usize, held: impl Fn(BonusRef) -> bool) -> Dec {
        self.value
            .bonuses
            .iter()
            .zip(self.bonus)
            .filter(|(_, grantor)| held(**grantor))
            .fold(self.at(level), |value, ((_, bonus), _)| {
                bonus.applied(value, level)
            })
    }

    /// As [`Lv::held`], with what the hero's level adds ([`Bonus::HeroLevels`]) on top.
    pub fn held_at_hero_level(
        &self,
        level: usize,
        hero_level: u8,
        held: impl Fn(BonusRef) -> bool,
    ) -> Dec {
        let mut out = self.held(level, &held);
        // A held percentage bonus scales what the hero's levels add as well (Zealot's damage).
        let pct = self
            .value
            .bonuses
            .iter()
            .zip(self.bonus)
            .filter_map(|(&(_, bonus), &grantor)| match bonus {
                Bonus::Percent(pct) if held(grantor) => Some(i64::from(pct.0)),
                _ => None,
            })
            .sum::<i64>();
        for &(_, bonus) in self.value.bonuses {
            if let Bonus::HeroLevels { add, every } = bonus
                && every > 0
            {
                let steps = i64::from(hero_level / every);
                let added = i64::from(add.0) * steps * (100_000 + pct) / 100_000;
                out = Dec(out
                    .0
                    .saturating_add(added.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32));
            }
        }
        out
    }
}

/// The grantors of bonuses a unit holds, one bit each: its learned talent slots, Aghanim's
/// Scepter and Aghanim's Shard. A talent bit says the unit learned that slot of its own tree;
/// whether that slot is the talent a value names is the tree's to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BonusSet(u64);

impl BonusSet {
    const TALENTS: u64 = (1 << TalentSlot::COUNT) - 1;
    const SCEPTER: u64 = 1 << TalentSlot::COUNT;
    const SHARD: u64 = 1 << (TalentSlot::COUNT + 1);

    /// The set of a unit with `talents` learned, and holding a Scepter or a Shard.
    pub const fn new(talents: Talents, scepter: bool, shard: bool) -> Self {
        let mut bits = talents.bits as u64 & Self::TALENTS;
        if scepter {
            bits |= Self::SCEPTER;
        }
        if shard {
            bits |= Self::SHARD;
        }
        BonusSet(bits)
    }

    /// Whether the unit learned the slot `slot` of its tree.
    pub const fn talent(self, slot: u8) -> bool {
        slot < TalentSlot::COUNT && self.0 & (1 << slot) != 0
    }

    /// Whether the unit learned any talent.
    pub const fn any_talent(self) -> bool {
        self.0 & Self::TALENTS != 0
    }

    /// Whether the unit holds a Scepter's effect.
    pub const fn scepter(self) -> bool {
        self.0 & Self::SCEPTER != 0
    }

    /// Whether the unit holds a Shard's effect.
    pub const fn shard(self) -> bool {
        self.0 & Self::SHARD != 0
    }
}

const _: () = assert!(TalentSlot::COUNT + 2 <= u64::BITS as u8);

#[cfg(test)]
mod tests {
    use super::*;

    const VALUE: AbilityValue = AbilityValue::with(
        "damage",
        &[Dec::of("100"), Dec::of("200")],
        &[
            ("special_bonus_unique_x_1", Bonus::Add(&[Dec::of("50")])),
            (SCEPTER_BONUS, Bonus::Percent(Dec::of("10"))),
            (
                HERO_LEVELUP,
                Bonus::HeroLevels {
                    add: Dec::of("5"),
                    every: 2,
                },
            ),
        ],
    );
    const LV: Lv = Lv::new(
        &VALUE,
        &[
            BonusRef::talent(3, "special_bonus_unique_x_1"),
            BonusRef::Scepter,
            BonusRef::HeroLevel,
        ],
    );

    #[test]
    fn held_bonuses_apply_in_script_order_as_the_keyed_reading_does() {
        let by_key = VALUE.talented(1, |key| {
            key == "special_bonus_unique_x_1" || key == SCEPTER_BONUS
        });
        let by_grantor = LV.held(1, |grantor| {
            matches!(grantor, BonusRef::Talent { .. } | BonusRef::Scepter)
        });
        assert_eq!(by_grantor, by_key);
        assert_eq!(by_grantor, Dec::of("275"));
    }

    #[test]
    fn hero_level_adds_its_steps_and_is_never_held() {
        assert_eq!(LV.held_at_hero_level(0, 7, |_| false), Dec::of("115"));
    }

    #[test]
    fn a_held_percentage_bonus_scales_what_hero_levels_add() {
        // (100 + 10%) + 3 steps of 5 + 10% = 110 + 16.5.
        let held = LV.held_at_hero_level(0, 7, |grantor| grantor == BonusRef::Scepter);
        assert_eq!(held, Dec::of("126.5"));
    }

    #[test]
    fn bonus_set_keeps_talent_slots_scepter_and_shard_apart() {
        let set = BonusSet::new(Talents { bits: 0b1000_0001 }, false, true);
        assert!(set.talent(0));
        assert!(set.talent(7));
        assert!(!set.talent(1));
        assert!(!set.talent(BonusRef::NO_SLOT));
        assert!(set.any_talent());
        assert!(!set.scepter());
        assert!(set.shard());
        assert!(!BonusSet::new(Talents::default(), true, false).any_talent());
    }

    #[test]
    fn a_grantor_names_only_its_own_key() {
        assert!(BonusRef::Scepter.names(SCEPTER_BONUS));
        assert!(!BonusRef::Scepter.names(SHARD_BONUS));
        assert!(BonusRef::talent(0, "special_bonus_unique_x_1").names("special_bonus_unique_x_1"));
        assert!(!BonusRef::talent(0, SCEPTER_BONUS).names(SCEPTER_BONUS));
    }

    #[test]
    fn a_numbered_upgrade_key_names_only_its_own_option() {
        assert!(BonusRef::scepter_choice(2).names("special_bonus_scepter_2"));
        assert!(BonusRef::shard_choice(1).names("special_bonus_shard_1"));
        assert!(!BonusRef::scepter_choice(1).names("special_bonus_scepter_2"));
        assert!(!BonusRef::shard_choice(1).names("special_bonus_scepter_1"));
        assert!(!BonusRef::scepter_choice(1).names(SCEPTER_BONUS));
    }

    #[test]
    fn the_plain_upgrade_names_no_numbered_option() {
        assert!(!BonusRef::Scepter.names("special_bonus_scepter_2"));
        assert!(!BonusRef::Shard.names("special_bonus_shard_1"));
        assert!(!BonusRef::Scepter.names("special_bonus_scepter_"));
        assert!(!BonusRef::Scepter.names("special_bonus_scepter_0"));
        assert!(!BonusRef::scepter_choice(1).names("special_bonus_scepter_x"));
    }

    #[test]
    fn a_numbered_upgrade_key_names_no_talent() {
        let numbered = "special_bonus_scepter_3";
        assert!(!BonusRef::talent(0, numbered).names(numbered));
        let unnumbered = "special_bonus_scepter_x";
        assert!(BonusRef::talent(0, unnumbered).names(unnumbered));
    }
}

//! What the client knows about abilities, items, effects and heroes, as
//! data: the rules' numbers a front end reads off a unit.

use dotaoss_core::{
    MagicResist, agility_armor, agility_attack_speed, attribute_regen, attributes_at_level,
    hero_def, talent_floor, white_damage_least,
};
use dotaoss_proto::{EffectId, Fixed, HeroId, TalentSlot, TalentView, Talents};

/// Whether a front end lists an effect among a unit's buffs and debuffs. Dota
/// shows how long a ward or a summoned unit has left on its health bar, not
/// as a buff; a retired or unknown id is listed nowhere.
pub fn effect_listed(id: u16) -> bool {
    dotaoss_core::effect_def(EffectId(id)).is_some()
        && !matches!(
            EffectId(id),
            EffectId::TIMED_LIFE | EffectId::FOUNTAIN_PASSIVE
        )
}

/// Hero levels at which the talent in a slot opens: the first of its tier
/// to be taken, and the other once its tier has one.
pub fn talent_levels(slot: TalentSlot) -> (u8, u8) {
    let none = Talents::default();
    (
        talent_floor(slot, none),
        talent_floor(slot, none.with(slot.other()).unwrap_or(none)),
    )
}

/// Which side of its tier a talent stands on, as an interface draws the tier: the left talent is
/// the even slot, the right one the odd.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TalentSide {
    Left = 0,
    Right = 1,
}

/// Why the tree of a hero's talents or its Attribute Bonus takes nothing more right now, as the
/// hero's own view tells it: what a front end tells a player who asks for it anyway.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TalentRefusal {
    /// The seat's hero is waiting to respawn.
    HeroDead,
    /// The hero has not reached the level the talent opens at (the tier's, or once the other
    /// talent of the tier is taken, the later one's).
    LevelNotReached(u8),
    /// The talent is taken already.
    AlreadyLearned,
    /// No skill point is unspent.
    NoPoint,
    /// The Attribute Bonus has every level it may have.
    BonusComplete,
}

/// Why `slot` is locked by its level or learned state.
pub fn talent_refusal(view: &TalentView, level: u8, slot: TalentSlot) -> Option<TalentRefusal> {
    if slot.index() >= TalentSlot::COUNT || view.may_learn.is_some_and(|open| open.has(slot)) {
        return None;
    }
    if view.learned.has(slot) {
        return Some(TalentRefusal::AlreadyLearned);
    }
    let floor = talent_floor(slot, view.learned);
    (level < floor).then_some(TalentRefusal::LevelNotReached(floor))
}

/// Why the Attribute Bonus is locked by its level or the available skill points.
pub fn attribute_refusal(view: &TalentView, level: u8, unspent: u8) -> Option<TalentRefusal> {
    if view.may_learn_attribute_bonus == Some(true) {
        return None;
    }
    if view.attribute_bonus >= dotaoss_core::rules::ATTRIBUTE_BONUS_MAX_LEVEL {
        return Some(TalentRefusal::BonusComplete);
    }
    let floor = dotaoss_core::attribute_bonus_floor(view.attribute_bonus);
    if level < floor {
        Some(TalentRefusal::LevelNotReached(floor))
    } else {
        (unspent == 0).then_some(TalentRefusal::NoPoint)
    }
}

/// Whether a hero has a talent tree at all.
pub fn has_talents(hero: u16) -> bool {
    hero_def(HeroId(hero)).is_some_and(|def| def.talents.is_some())
        || dotaoss_core::hero_talent_keys(HeroId(hero)).is_some()
}

/// A unit's attack damage the way Dota's panel shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageRange {
    /// The least and the most a swing deals without bonuses: the base
    /// range plus the primary attribute.
    pub min: i32,
    pub max: i32,
    /// What items and effects add on top of that, shown apart (negative for a loss).
    pub bonus: i32,
}

/// Splits a unit's attack damage, as the view tells it, into the base range
/// and the bonus on top.
pub fn damage_range(unit: &dotaoss_proto::UnitView) -> DamageRange {
    // White, as Dota draws it: the hero's base range and what its primary
    // attribute pays for every point it holds, from items too; green/red:
    // signed bonus or loss on top of that white average.
    let Some(hero) = unit.hero.and_then(hero_def) else {
        return DamageRange {
            min: unit.attack_damage_min,
            max: unit.attack_damage_max,
            bonus: 0,
        };
    };
    let min = white_damage_least(hero.unit, unit.level, sane(unit.attributes));
    let spread = hero.unit.damage_spread;
    DamageRange {
        min,
        max: min + spread,
        // Saturating: the view is a peer's word.
        bonus: unit.attack_damage.saturating_sub(min + spread / 2),
    }
}

/// One stat as Dota's panel splits it: white, what the unit's kind and level
/// and every attribute point it holds are worth; green, what items, buffs,
/// auras and talents add on top (negative for a loss).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split<T> {
    pub base: T,
    pub bonus: T,
}

impl Split<i32> {
    /// Saturating: the view is a peer's word.
    fn whole(base: i32, total: i32) -> Split<i32> {
        Split {
            base,
            bonus: total.saturating_sub(base),
        }
    }
}

impl Split<Fixed> {
    /// Saturating, on the same grounds.
    fn fixed(base: Fixed, total: Fixed) -> Split<Fixed> {
        Split {
            base,
            bonus: Fixed {
                raw: total.raw.saturating_sub(base.raw),
            },
        }
    }
}

/// Most of an attribute a view may claim that the client works with: far
/// past any hero's, so that a peer's absurd number cannot overflow what is
/// worked out of it.
const MOST_ATTRIBUTE: i32 = 10_000;

/// A fraction from the view as a percent, held to the range of a percent
/// either way.
fn percent(fraction: Fixed) -> Fixed {
    fraction.clamp(-Fixed::ONE, Fixed::ONE) * Fixed::from_int(100)
}

/// A Q16.16 number, widened, to the nearest whole, held to `i32`.
fn rounded(raw: i64) -> i32 {
    let half = 1i64 << (Fixed::FRAC_BITS - 1);
    ((raw + half) >> Fixed::FRAC_BITS).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// A view's attributes held between none and [`MOST_ATTRIBUTE`].
fn sane(has: dotaoss_proto::Attributes) -> dotaoss_proto::Attributes {
    let held = |f: Fixed| f.clamp(Fixed::ZERO, Fixed::from_int(MOST_ATTRIBUTE));
    dotaoss_proto::Attributes {
        strength: held(has.strength),
        agility: held(has.agility),
        intelligence: held(has.intelligence),
    }
}

/// A hero's stats split as Dota's panel and its stats tooltip split them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatSplit {
    pub armor: Split<Fixed>,
    pub attack_speed: Split<i32>,
    pub move_speed: Split<i32>,
    pub attack_range: Split<i32>,
    /// Health and mana mended a second.
    pub hp_regen: Split<Fixed>,
    pub mana_regen: Split<Fixed>,
    /// Magic resistance, percent: white the hero's base with what its
    /// intelligence adds to it, as Dota's Base Magic Resistance.
    pub magic_resist: Split<Fixed>,
    /// Status resistance and evasion, percent: a hero has none of its own,
    /// so all of either is green.
    pub status_resist: Split<Fixed>,
    pub evasion: Split<Fixed>,
    /// Strength, agility, intelligence in whole points: white what the
    /// hero's level gives, green what anything else does.
    pub attributes: [Split<i32>; 3],
}

/// Splits a hero's stats, as the view tells them, into Dota's white and
/// green. None for anything but a hero.
pub fn stat_split(unit: &dotaoss_proto::UnitView) -> Option<StatSplit> {
    let kind = hero_def(unit.hero?)?.unit;
    let levels = i32::from(unit.level.max(1)) - 1;
    let has = sane(unit.attributes);
    let a_second = Fixed::from_int(dotaoss_core::rules::TICKS_PER_SECOND as i32);
    let paid = attribute_regen(has);
    let level = base_attributes(unit)?;
    let total = [has.strength, has.agility, has.intelligence].map(Fixed::to_int);
    let whole = |f: Fixed| rounded(i64::from(f.raw));
    Some(StatSplit {
        armor: Split::fixed(Fixed::from_int(kind.armor) + agility_armor(has), unit.armor),
        attack_speed: Split::whole(
            // Rounded for the panel, white and all alike.
            rounded(i64::from(
                (Fixed::from_int(kind.attack_speed + kind.per_level.attack_speed * levels)
                    + agility_attack_speed(has))
                .raw,
            )),
            rounded(i64::from(dotaoss_core::exact_attack_speed(unit).raw)),
        ),
        move_speed: Split::whole(kind.move_speed, whole(unit.move_speed)),
        attack_range: Split::whole(kind.attack_range, whole(unit.attack_range)),
        hp_regen: Split::fixed((kind.hp_regen + paid.hp) * a_second, unit.hp_regen),
        mana_regen: Split::fixed((kind.mana_regen + paid.mana) * a_second, unit.mana_regen),
        // Worked out as the server's view is, so that none is told green.
        magic_resist: Split::fixed(
            percent(
                MagicResist::basis_points(kind.magic_resist_pct * 100)
                    .plus(MagicResist::of_intelligence(has.intelligence))
                    .shown(),
            ),
            percent(unit.magic_resist),
        ),
        status_resist: Split::fixed(Fixed::ZERO, percent(unit.status_resist)),
        evasion: Split::fixed(Fixed::ZERO, percent(unit.evasion)),
        attributes: [0, 1, 2].map(|k| Split::whole(level[k].min(total[k]), total[k])),
    })
}

/// A hero's strength, agility and intelligence of its level alone, before
/// items, souls, buffs and talents: whole points, as Dota counts them.
pub fn base_attributes(unit: &dotaoss_proto::UnitView) -> Option<[i32; 3]> {
    let has = attributes_at_level(hero_def(unit.hero?)?.unit, unit.level);
    Some([has.strength, has.agility, has.intelligence].map(Fixed::to_int))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::unit_row;
    use dotaoss_proto::{Attributes, UnitKind};

    fn level_12_pudge(
        attack_damage: i32,
        attack_damage_min: i32,
        attack_damage_max: i32,
    ) -> dotaoss_proto::UnitView {
        let mut unit = unit_row(1, UnitKind::Hero, 1200);
        unit.hero = Some(HeroId::PUDGE);
        unit.level = 12;
        let hero = hero_def(HeroId::PUDGE).expect("Pudge definition");
        unit.attributes = attributes_at_level(hero.unit, 12);
        assert_eq!(
            white_damage_least(hero.unit, unit.level, unit.attributes),
            103
        );
        assert_eq!(hero.unit.damage_spread, 6);
        unit.attack_damage = attack_damage;
        unit.attack_damage_min = attack_damage_min;
        unit.attack_damage_max = attack_damage_max;
        unit
    }

    #[test]
    fn damage_range_preserves_negative_bonus_under_enfeeble_bare() {
        // Rank 4 Enfeeble (-70%): server sends shown attack_damage = 32 and scaled hit range 30..32.
        let enfeebled = level_12_pudge(32, 30, 32);
        assert_eq!(
            damage_range(&enfeebled),
            DamageRange {
                min: 103,
                max: 109,
                bonus: -74,
            }
        );

        let below_zero = level_12_pudge(-7, -9, -5);
        assert_eq!(
            damage_range(&below_zero),
            DamageRange {
                min: 103,
                max: 109,
                bonus: -113,
            }
        );
    }

    #[test]
    fn damage_range_reports_positive_net_bonus_with_enfeeble_and_divine_rapier() {
        // Rank 4 Enfeeble (-70%) with Divine Rapier (+350): server sends shown attack_damage = 382
        // while the outgoing-scaled hit range shrinks to 135..137.
        let enfeebled_with_rapier = level_12_pudge(382, 135, 137);
        assert_eq!(
            damage_range(&enfeebled_with_rapier),
            DamageRange {
                min: 103,
                max: 109,
                bonus: 276,
            }
        );

        let unmodified = level_12_pudge(106, 103, 109);
        assert_eq!(
            damage_range(&unmodified),
            DamageRange {
                min: 103,
                max: 109,
                bonus: 0,
            }
        );
    }

    #[test]
    fn damage_range_keeps_non_heroes_and_extreme_peer_values_safe() {
        let mut creep = unit_row(2, UnitKind::CreepMelee, 550);
        creep.hero = None;
        creep.attack_damage = 21;
        creep.attack_damage_min = 19;
        creep.attack_damage_max = 23;
        assert_eq!(
            damage_range(&creep),
            DamageRange {
                min: 19,
                max: 23,
                bonus: 0,
            }
        );

        let min_extreme = level_12_pudge(i32::MIN, i32::MIN, i32::MAX);
        assert_eq!(
            damage_range(&min_extreme),
            DamageRange {
                min: 103,
                max: 109,
                bonus: i32::MIN,
            }
        );

        let max_extreme = level_12_pudge(i32::MAX, i32::MAX, i32::MAX);
        assert_eq!(
            damage_range(&max_extreme),
            DamageRange {
                min: 103,
                max: 109,
                bonus: i32::MAX - 106,
            }
        );

        let mut extreme_attrs = level_12_pudge(i32::MAX, i32::MIN, i32::MAX);
        extreme_attrs.attributes = Attributes {
            strength: Fixed { raw: i32::MAX },
            agility: Fixed { raw: i32::MIN },
            intelligence: Fixed { raw: i32::MAX },
        };
        let clamped = damage_range(&extreme_attrs);
        assert_eq!(clamped.max - clamped.min, 6);
    }
}

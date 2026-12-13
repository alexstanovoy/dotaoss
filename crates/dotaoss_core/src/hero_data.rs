//! Heroes as Dota's `scripts/npc/heroes/` give them, in their own units: the shape of the
//! generated per-hero `heroes/<name>/data.rs` tables, and the conversions of their numbers into
//! DotaOSS's. A hero module reads its numbers from its own `data.rs` by Dota's keys, so a number of
//! a hero is never copied by hand.

use dotaoss_proto::{AbilityId, Aim, Attribute, Attributes, DamageKind, Fixed, TickRate, UnitKind};

use crate::ability::BARE_ABILITY;
use crate::heroes::REGISTERED_HEROES;
use crate::heroes::shared_talents_data::SHARED_TALENT_ROWS;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityDef, Behavior, BlockTiming, CastRange, Dec, Dispel, Growth, HERO, Ms, Pierces,
    TargetFilter, UnitDef, rules,
};

/// Levels granting extra ability points to an Invoke carrier (Dota 7.42a: 6, 12, and 18).
pub const INVOKE_BONUS_ABILITY_POINT_LEVELS: &[u8] = &[6, 12, 18];

/// Hero levels that grant an extra ability point (Dota 7.42a: Invoker at 6, 12, and 18).
pub const fn bonus_ability_point_levels(hero: dotaoss_proto::HeroId) -> &'static [u8] {
    match hero {
        dotaoss_proto::HeroId::INVOKER => INVOKE_BONUS_ABILITY_POINT_LEVELS,
        _ => &[],
    }
}

/// One hero as its script has it, over `npc_dota_hero_base`'s defaults.
#[derive(Clone, Copy, Debug)]
pub struct HeroData {
    /// Its Dota key: `npc_dota_hero_pudge`.
    pub key: &'static str,
    /// `AttributePrimary` (`None` for Universal / `DOTA_ATTRIBUTE_ALL`).
    pub primary: Option<Attribute>,
    /// `AttributeBaseStrength` and `AttributeStrengthGain`.
    pub strength: Dec,
    pub strength_gain: Dec,
    /// `AttributeBaseAgility` and `AttributeAgilityGain`.
    pub agility: Dec,
    pub agility_gain: Dec,
    /// `AttributeBaseIntelligence` and `AttributeIntelligenceGain`.
    pub intelligence: Dec,
    pub intelligence_gain: Dec,
    /// `ArmorPhysical`, before agility.
    pub armor: Dec,
    /// `MagicalResistance`, in percent, before intelligence.
    pub magic_resist: Dec,
    /// `AttackCapabilities` is `DOTA_UNIT_CAP_MELEE_ATTACK`.
    pub melee: bool,
    /// `AttackDamageMin` and `AttackDamageMax`, before the primary attribute.
    pub damage_min: i32,
    pub damage_max: i32,
    /// `AttackRate`: the base attack time.
    pub attack_rate: Ms,
    /// `BaseAttackSpeed`: base attack speed before agility (defaults to 100).
    pub base_attack_speed: i32,
    /// `AttackAnimationPoint`.
    pub attack_point: Ms,
    /// `AttackRange`.
    pub attack_range: i32,
    /// `AttackAcquisitionRange`.
    pub acquisition: i32,
    /// `ProjectileSpeed`; zero for a melee hero.
    pub projectile_speed: i32,
    /// `StatusHealth` and `StatusHealthRegen` a second, before strength.
    pub health: i32,
    pub health_regen: Dec,
    /// `StatusMana` and `StatusManaRegen` a second, before intelligence.
    pub mana: i32,
    pub mana_regen: Dec,
    /// `MovementSpeed`.
    pub move_speed: i32,
    /// `MovementTurnRate`, in radians per 0.03 seconds.
    pub turn_rate: Dec,
    /// `VisionDaytimeRange` and `VisionNighttimeRange`.
    pub day_vision: i32,
    pub night_vision: i32,
    /// The abilities of its slots `Ability1` to `Ability9`, in slot order, Dota's empty
    /// `generic_hidden` slots left out.
    pub abilities: &'static [&'static str],
    /// Every key of its script's ability slots (`Ability1` to `Ability24`) in slot order, the
    /// empty ones left out: its abilities, Dota's empty `generic_hidden` fillers, which keep
    /// their place, and its eight talents. Dota seats the hero's abilities in this order.
    pub script_slots: &'static [&'static str],
    /// Its talents in [`TalentSlot`](dotaoss_proto::TalentSlot) order: tier by tier, the left one
    /// (Dota's odd `AbilityN`) first.
    pub talents: [&'static str; 8],
}

/// One ability as its script has it: a hero's, or a talent's of `npc_abilities.txt`.
#[derive(Clone, Copy, Debug)]
pub struct AbilityData {
    /// Its Dota key.
    pub key: &'static str,
    /// `AbilityBehavior`.
    pub behavior: Behavior,
    /// `AbilityType` is `ABILITY_TYPE_ULTIMATE`.
    pub ultimate: bool,
    /// `Innate`.
    pub innate: bool,
    /// `IsGrantedByScepter` and `IsGrantedByShard`: acquisition grants this ability.
    pub granted_by_scepter: bool,
    pub granted_by_shard: bool,
    /// `MaxLevel`, or Dota's default: 3 for an ultimate, 1 for a talent, 4 for any other.
    pub max_level: u8,
    /// `AbilityCastPoint` a level.
    pub cast_point: &'static [Ms],
    /// `AbilityCastRange` a level, from the ability or its values.
    pub cast_range: &'static [i32],
    /// `AbilityChannelTime` a level, from the ability or its values.
    pub channel: &'static [Ms],
    /// `AbilityCooldown` a level, from the ability or its values.
    pub cooldown: &'static [Ms],
    /// `AbilityManaCost` a level, from the ability or its values.
    pub mana: &'static [i32],
    /// `AbilityUnitDamageType`.
    pub damage: Option<DamageKind>,
    /// `SpellImmunityType`: whether it reaches a debuff-immune enemy.
    pub pierces_immunity: Option<bool>,
    /// `SpellDispellableType`.
    pub dispel: Dispel,
    /// `AbilityUnitTargetTeam`.
    pub target_team: Option<TargetTeam>,
    /// `AbilityUnitTargetType`.
    pub target_types: UnitTargets,
    /// `AbilityUnitTargetFlags`.
    pub target_flags: TargetFlags,
    /// `LinkedAbility`: the ability learned and levelled with this one.
    pub linked: Option<&'static str>,
    /// `IsBreakable`: whether Break suspends it, when the script says.
    pub breakable: Option<bool>,
    /// `AbilityValues`, by Dota's key; `AbilityDamage` stands among them under that key.
    pub values: &'static [AbilityValue],
}

/// Whose units an ability is aimed at: Dota's `AbilityUnitTargetTeam`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetTeam {
    Enemy,
    Friendly,
    Both,
    Custom,
}

/// Dota's `AbilityUnitTargetType` flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitTargets(u32);

impl UnitTargets {
    pub(crate) const fn bits(self) -> u32 {
        self.0
    }

    pub const NONE: UnitTargets = UnitTargets(0);
    pub const HERO: UnitTargets = UnitTargets(1 << 0);
    pub const CREEP: UnitTargets = UnitTargets(1 << 1);
    pub const BUILDING: UnitTargets = UnitTargets(1 << 2);
    pub const COURIER: UnitTargets = UnitTargets(1 << 4);
    pub const OTHER: UnitTargets = UnitTargets(1 << 5);
    pub const TREE: UnitTargets = UnitTargets(1 << 6);
    pub const CUSTOM: UnitTargets = UnitTargets(1 << 7);
    pub const CREEP_HERO: UnitTargets = UnitTargets(1 << 8);
    pub const SELF: UnitTargets = UnitTargets(1 << 9);
    /// Dota's `DOTA_UNIT_TARGET_BASIC`: creeps and couriers.
    pub const BASIC: UnitTargets = UnitTargets(Self::CREEP.0 | Self::COURIER.0);

    /// Both sets of flags.
    pub const fn and(self, other: UnitTargets) -> UnitTargets {
        UnitTargets(self.0 | other.0)
    }

    /// Whether the two sets are the same.
    pub const fn is(self, other: UnitTargets) -> bool {
        self.0 == other.0
    }

    /// Whether every flag of `flags` is set.
    pub const fn has(self, flags: UnitTargets) -> bool {
        self.0 & flags.0 == flags.0
    }
}

/// Dota's `AbilityUnitTargetFlags`, those an imported ability carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetFlags(u32);

impl TargetFlags {
    pub(crate) const fn bits(self) -> u32 {
        self.0
    }

    pub const NONE: TargetFlags = TargetFlags(0);
    pub const MAGIC_IMMUNE_ENEMIES: TargetFlags = TargetFlags(1 << 0);
    pub const FOW_VISIBLE: TargetFlags = TargetFlags(1 << 1);
    pub const NO_INVIS: TargetFlags = TargetFlags(1 << 2);
    pub const NOT_ATTACK_IMMUNE: TargetFlags = TargetFlags(1 << 3);
    pub const INVULNERABLE: TargetFlags = TargetFlags(1 << 4);
    pub const NOT_CREEP_HERO: TargetFlags = TargetFlags(1 << 5);
    pub const NOT_ANCIENTS: TargetFlags = TargetFlags(1 << 6);
    pub const NOT_ILLUSIONS: TargetFlags = TargetFlags(1 << 7);
    pub const NOT_SUMMONED: TargetFlags = TargetFlags(1 << 8);
    pub const DEAD: TargetFlags = TargetFlags(1 << 9);
    pub const OUT_OF_WORLD: TargetFlags = TargetFlags(1 << 10);
    pub const NOT_MAGIC_IMMUNE_ALLIES: TargetFlags = TargetFlags(1 << 11);
    pub const CHECK_DISABLE_HELP: TargetFlags = TargetFlags(1 << 12);

    /// Both sets of flags.
    pub const fn and(self, other: TargetFlags) -> TargetFlags {
        TargetFlags(self.0 | other.0)
    }

    /// Whether every flag of `flags` is set.
    pub const fn has(self, flags: TargetFlags) -> bool {
        self.0 & flags.0 == flags.0
    }
}

const _: () = crate::assert_distinct_bits(&[
    UnitTargets::HERO.0,
    UnitTargets::CREEP.0,
    UnitTargets::BUILDING.0,
    UnitTargets::COURIER.0,
    UnitTargets::OTHER.0,
    UnitTargets::TREE.0,
    UnitTargets::CUSTOM.0,
    UnitTargets::CREEP_HERO.0,
    UnitTargets::SELF.0,
]);

const _: () = crate::assert_distinct_bits(&[
    TargetFlags::MAGIC_IMMUNE_ENEMIES.0,
    TargetFlags::FOW_VISIBLE.0,
    TargetFlags::NO_INVIS.0,
    TargetFlags::NOT_ATTACK_IMMUNE.0,
    TargetFlags::INVULNERABLE.0,
    TargetFlags::NOT_CREEP_HERO.0,
    TargetFlags::NOT_ANCIENTS.0,
    TargetFlags::NOT_ILLUSIONS.0,
    TargetFlags::NOT_SUMMONED.0,
    TargetFlags::DEAD.0,
    TargetFlags::OUT_OF_WORLD.0,
    TargetFlags::NOT_MAGIC_IMMUNE_ALLIES.0,
    TargetFlags::CHECK_DISABLE_HELP.0,
]);

/// One of an ability's `AbilityValues`: a number a level, and what talents and upgrades make
/// of it.
#[derive(Clone, Copy, Debug)]
pub struct AbilityValue {
    /// Its Dota key.
    pub name: &'static str,
    /// One number a level; a shorter list holds its last number for the levels past it.
    pub levels: &'static [Dec],
    /// What a talent (`special_bonus_unique_pudge_7`), Aghanim's Scepter
    /// (`special_bonus_scepter`) or Shard (`special_bonus_shard`) makes of it, by its key.
    pub bonuses: &'static [(&'static str, Bonus)],
    /// Whether the script marks this value `affected_by_aoe_increase = 1`.
    pub aoe: bool,
    /// What [`Self::levels`] is indexed by: the ability's rank, or an Invoker orb's level.
    pub level_key: LevelKey,
}

/// The level a value list is read at (`levelkey` in a script): its ability's own rank, or the
/// level of one of Invoker's orbs, whatever ability carries the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelKey {
    Rank,
    Quas,
    Wex,
    Exort,
}

/// What a talent or an upgrade makes of a value, as a script writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bonus {
    /// `+150`, `+-10`, or a bare `-4`: so much more, a level.
    Add(&'static [Dec]),
    /// `x1.5`: so many times as much.
    Times(Dec),
    /// `=80 =120`: this instead, a level.
    Set(&'static [Dec]),
    /// `+15%`: so many percent more.
    Percent(Dec),
    /// `+10% +15%`: so many percent more, a level.
    PercentLevels(&'static [Dec]),
    /// `hero_levelup` with `levelup_interval`: `add` more for every `every` levels of the hero
    /// that holds the ability, kept under the key [`HERO_LEVELUP`]. Not a learned bonus: the
    /// hero's own formula reads it (Shadow Fiend's soul worth).
    HeroLevels { add: Dec, every: u8 },
}

/// The key a value's growth with its hero's level ([`Bonus::HeroLevels`]) stands under.
pub const HERO_LEVELUP: &str = "hero_levelup";

impl AbilityData {
    /// Neutral defaults for omitted fields in generated ability rows.
    pub const DEFAULT: Self = Self {
        key: "",
        behavior: Behavior::NONE,
        ultimate: false,
        innate: false,
        granted_by_scepter: false,
        granted_by_shard: false,
        max_level: 4,
        cast_point: &[Ms(0)],
        cast_range: &[0],
        channel: &[Ms(0)],
        cooldown: &[Ms(0)],
        mana: &[0],
        damage: None,
        pierces_immunity: None,
        dispel: Dispel::Unstated,
        target_team: None,
        target_types: UnitTargets::NONE,
        target_flags: TargetFlags::NONE,
        linked: None,
        breakable: None,
        values: &[],
    };

    /// The value of `key`. Fails the build when the ability has none.
    pub const fn value(&self, key: &str) -> &'static AbilityValue {
        let mut at = 0;
        while at < self.values.len() {
            if str_eq(self.values[at].name, key) {
                return &self.values[at];
            }
            at += 1;
        }
        panic!("the ability has no such value");
    }
}

/// The imported row of the ability `key`: an imported hero's ability, or a generic talent.
pub fn ability_data(key: &str) -> Option<&'static AbilityData> {
    IMPORTED_ROWS[row_slot(&IMPORTED_ROWS, key)]
}

impl AbilityData {
    /// The value of `key`, if the ability has one.
    pub fn find(&self, key: &str) -> Option<&'static AbilityValue> {
        self.values.iter().find(|value| value.name == key)
    }
}

/// The number of a level list at `level`, counted from zero; a shorter list holds its last.
const fn level_of(levels: &[Dec], level: usize) -> Dec {
    assert!(!levels.is_empty(), "a value without a number");
    let last = levels.len() - 1;
    levels[if level < last { level } else { last }]
}

impl AbilityValue {
    /// A value without talent or upgrade bonuses.
    pub const fn plain(name: &'static str, levels: &'static [Dec]) -> Self {
        Self {
            name,
            levels,
            bonuses: &[],
            aoe: false,
            level_key: LevelKey::Rank,
        }
    }

    /// A value without talent or upgrade bonuses that is widened by AoE bonuses.
    pub const fn plain_aoe(name: &'static str, levels: &'static [Dec]) -> Self {
        Self {
            aoe: true,
            ..Self::plain(name, levels)
        }
    }

    /// A value with talent or upgrade bonuses.
    pub const fn with(
        name: &'static str,
        levels: &'static [Dec],
        bonuses: &'static [(&'static str, Bonus)],
    ) -> Self {
        Self {
            name,
            levels,
            bonuses,
            aoe: false,
            level_key: LevelKey::Rank,
        }
    }

    /// A value with talent or upgrade bonuses that is widened by AoE bonuses.
    pub const fn with_aoe(
        name: &'static str,
        levels: &'static [Dec],
        bonuses: &'static [(&'static str, Bonus)],
    ) -> Self {
        Self {
            aoe: true,
            ..Self::with(name, levels, bonuses)
        }
    }

    /// The same value, read at the level of the orb `key` names.
    pub const fn keyed(self, key: LevelKey) -> Self {
        Self {
            level_key: key,
            ..self
        }
    }

    /// The number at level `level`, counted from zero.
    pub const fn at(&self, level: usize) -> Dec {
        level_of(self.levels, level)
    }

    /// The number at `level` with the bonus of every key `learned` holds for applied in the
    /// script's order: what a hero that has learned those talents gets.
    pub fn talented(&self, level: usize, learned: impl Fn(&str) -> bool) -> Dec {
        self.bonuses
            .iter()
            .filter(|(key, _)| learned(key))
            .fold(self.at(level), |value, (_, bonus)| {
                bonus.applied(value, level)
            })
    }

    /// A talent-adjusted value at a zero-based rank, with Edda's half-step at rank five of a
    /// four-rank table ([`crate::edda_value`]).
    pub fn talented_at_rank(&self, rank: usize, learned: impl Fn(&str) -> bool) -> Dec {
        Dec(crate::edda_value(self.ranks(), rank, |at| {
            i64::from(self.talented(at, &learned).0)
        }) as i32)
    }

    /// How many ranks the script gives the value a number for.
    pub const fn ranks(&self) -> usize {
        self.levels.len()
    }

    /// The first level's number.
    pub const fn first(&self) -> Dec {
        self.at(0)
    }

    /// The whole number a level, for `N` levels.
    pub const fn ints<const N: usize>(&self) -> [i32; N] {
        let mut out = [0; N];
        let mut level = 0;
        while level < N {
            out[level] = self.at(level).int();
            level += 1;
        }
        out
    }

    /// The span in ticks a level, for `N` levels, the number read as seconds.
    pub const fn ticks<const N: usize>(&self) -> [u32; N] {
        self.ticks_at(TickRate::DOTA)
    }

    pub const fn ticks_at<const N: usize>(&self, rate: TickRate) -> [u32; N] {
        let mut out = [0; N];
        let mut level = 0;
        while level < N {
            out[level] = self.at(level).secs().ticks_at(rate).count();
            level += 1;
        }
        out
    }

    /// The number a level as DotaOSS's fixed point, for `N` levels.
    pub const fn fixeds<const N: usize>(&self) -> [Fixed; N] {
        let mut out = [Fixed::ZERO; N];
        let mut level = 0;
        while level < N {
            out[level] = fixed(self.at(level));
            level += 1;
        }
        out
    }

    /// What `bonus` (a talent's or an upgrade's key) makes of it. Fails the build when it has
    /// no such bonus.
    pub const fn bonus(&self, bonus: &str) -> Bonus {
        let mut at = 0;
        while at < self.bonuses.len() {
            if str_eq(self.bonuses[at].0, bonus) {
                return self.bonuses[at].1;
            }
            at += 1;
        }
        panic!("the value has no such bonus");
    }
}

/// Whether the script says Break suspends an ability; one that says nothing fails the build, so
/// a script that drops the key is looked at rather than read as unbreakable.
pub const fn stated_breakable(ability: &AbilityData) -> bool {
    match ability.breakable {
        Some(breakable) => breakable,
        None => panic!("the script says nothing of whether Break suspends the ability"),
    }
}

/// A number of a script in tenths. Fails the build for one finer than that.
pub const fn tenths(value: Dec) -> i32 {
    assert!(value.0 % 100 == 0, "finer than tenths");
    value.0 / 100
}

impl Bonus {
    /// What it makes of `value` at `level`, counted from zero.
    pub const fn applied(self, value: Dec, level: usize) -> Dec {
        match self {
            Bonus::Add(levels) => Dec(value.0 + level_of(levels, level).0),
            Bonus::Times(factor) => Dec((value.0 as i64 * factor.0 as i64 / 1000) as i32),
            Bonus::Set(levels) => level_of(levels, level),
            Bonus::Percent(pct) => Dec(value.0 + (value.0 as i64 * pct.0 as i64 / 100_000) as i32),
            Bonus::PercentLevels(levels) => {
                let pct = level_of(levels, level);
                Dec(value.0 + (value.0 as i64 * pct.0 as i64 / 100_000) as i32)
            }
            // The hero's level, not a learned bonus, grows it: the hero's formula reads it.
            Bonus::HeroLevels { .. } => value,
        }
    }

    /// What an [`Add`](Bonus::Add) adds at its first level. Fails the build for another kind.
    pub const fn added(self) -> Dec {
        match self {
            Bonus::Add(levels) => {
                assert!(levels.len() == 1, "an addition that differs by level");
                levels[0]
            }
            _ => panic!("not an addition"),
        }
    }

    /// The factor of a [`Times`](Bonus::Times). Fails the build for another kind.
    pub const fn factor(self) -> Dec {
        match self {
            Bonus::Times(factor) => factor,
            _ => panic!("not a factor"),
        }
    }
}

/// A script's number as DotaOSS's fixed point.
pub const fn fixed(value: Dec) -> Fixed {
    Fixed::from_ratio(value.0, 1000)
}

/// A rate a second as so much a tick.
pub const fn per_tick_of(value: Dec) -> Fixed {
    per_tick_of_at(value, TickRate::DOTA)
}

pub const fn per_tick_of_at(value: Dec, rate: TickRate) -> Fixed {
    Fixed::from_ratio(value.0, 1000 * rate.per_second() as i32)
}

/// Every span of a level list in ticks, for `N` levels.
pub const fn ticks_of<const N: usize>(levels: &[Ms]) -> [u32; N] {
    ticks_of_at(levels, TickRate::DOTA)
}

pub const fn ticks_of_at<const N: usize>(levels: &[Ms], rate: TickRate) -> [u32; N] {
    assert!(!levels.is_empty(), "a span without a number");
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        let at = if level < levels.len() {
            level
        } else {
            levels.len() - 1
        };
        out[level] = levels[at].ticks_at(rate).count();
        level += 1;
    }
    out
}

/// Every number of a level list, for `N` levels.
pub const fn ints_of<const N: usize>(levels: &[i32]) -> [i32; N] {
    assert!(!levels.is_empty(), "a list without a number");
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        out[level] = levels[if level < levels.len() {
            level
        } else {
            levels.len() - 1
        }];
        level += 1;
    }
    out
}

/// How fast a body turns, in brads a tick, at a `MovementTurnRate`: what Dota's server was
/// measured to turn at, once a turn is under way, in turns a second:
/// `0.6 + 2 * rate` from 0.5 to 0.6 (19.2 degrees a tick at 0.5, 21.6 at 0.6), `1.35 + 0.75 *
/// rate` from there to 1 (24.3 at 0.9, 25.2 at 1), and no faster for any rate above. Measured at
/// 0.5, 0.55, 0.6, 0.9, 1, 1.4 and 2.5 on units and at 0.2 on a wisp of a unit, 8.775 degrees;
/// between 0.2 and 0.5 the rate is on the straight line, and below 0.2 it is in proportion.
/// The value is not the rate in radians: Valve's wiki reads it so, and Dota's yaw moves by a
/// good deal less.
pub const fn turn_rate_brads(rate: Dec) -> u16 {
    turn_rate_brads_at(rate, TickRate::DOTA)
}

pub const fn turn_rate_brads_at(rate: Dec, tick_rate: TickRate) -> u16 {
    assert!(rate.0 > 0, "a unit that cannot turn");
    let milli = rate.0 as u64;
    // Turns a second, in thousandths.
    let turns_milli = if milli >= 1000 {
        2100
    } else if milli >= 600 {
        1350 + milli * 3 / 4
    } else if milli >= 500 {
        600 + milli * 2
    } else if milli >= 200 {
        731 + (milli - 200) * (1600 - 731) / 300
    } else {
        milli * 731 / 200
    };
    // One turn is 65,536 brads. Round the per-step angle once.
    let divisor = 1000 * tick_rate.per_second() as u64;
    let brads = (turns_milli * 65_536 + divisor / 2) / divisor;
    assert!(
        brads <= u16::MAX as u64,
        "a turn past a whole circle a tick"
    );
    assert!(brads > 0, "a rate that turns no brad a tick");
    brads as u16
}

const _: () = {
    assert!(rules::TURN_RATE_BRADS == 3495);
    assert!(rules::FAST_TURN_RATE_BRADS == 4424);
    assert!(rules::TOWER_TURN_RATE_BRADS == 4588);
    assert!(turn_rate_brads(Dec::of("2.5")) == rules::TOWER_TURN_RATE_BRADS);
};

pub mod hero_hulls {
    include!("hero_hulls.rs");
}

pub mod hero_activity {
    include!("hero_activity.rs");
}

/// Authored KV `MovementSpeedActivityModifiers` table (`(modifier_name, min_speed)`, ascending)
/// for a hero or courier, or empty when Dota's KV defines none for that unit.
#[must_use]
pub fn move_speed_activity_modifiers(
    hero: Option<dotaoss_proto::HeroId>,
    kind: UnitKind,
) -> &'static [(&'static str, i32)] {
    if let Some(hero) = hero
        && let Some(data) = crate::hero_data(hero)
    {
        for &(key, mods) in hero_activity::HERO_MOVE_SPEED_MODIFIERS {
            if key == data.key {
                return mods;
            }
        }
        return &[];
    }
    if kind == UnitKind::Courier {
        return hero_activity::COURIER_MOVE_SPEED_MODIFIERS;
    }
    &[]
}

/// Whether a hero script key carries `DOTA_HULL_SIZE_SMALL` (`(18, 8)`) instead of
/// `DOTA_HULL_SIZE_HERO` (`(27, 24)`).
#[must_use]
pub const fn has_small_hull(key: &str) -> bool {
    let mut i = 0;
    while i < hero_hulls::SMALL_HULL_HERO_KEYS.len() {
        if str_eq(hero_hulls::SMALL_HULL_HERO_KEYS[i], key) {
            return true;
        }
        i += 1;
    }
    false
}

/// Builds a [`UnitDef`] directly from an imported [`HeroData`] row and its attack animation
/// backswing in milliseconds, eliminating ~45 lines of per-hero boilerplate.
#[must_use]
pub const fn unit_from_hero_data(data: &'static HeroData, attack_backswing: u32) -> UnitDef {
    let (collision, bound) = if has_small_hull(data.key) {
        crate::unit::SMALL_HULL
    } else {
        crate::unit::HERO_HULL
    };
    UnitDef {
        template: crate::Template::Unit(data.key),
        attributes: Attributes {
            strength: fixed(data.strength),
            agility: fixed(data.agility),
            intelligence: fixed(data.intelligence),
        },
        primary: data.primary,
        max_hp: data.health,
        max_mana: data.mana,
        hp_regen: per_tick_of(data.health_regen),
        mana_regen: per_tick_of(data.mana_regen),
        damage: data.damage_min,
        damage_spread: data.damage_max - data.damage_min,
        attack_range: data.attack_range,
        acquisition: data.acquisition,
        attack_time: data.attack_rate.0,
        attack_speed: data.base_attack_speed,
        attack_point: data.attack_point.0,
        attack_backswing,
        projectile_speed: if data.melee || data.projectile_speed <= 0 {
            None
        } else {
            Some(data.projectile_speed)
        },
        armor: data.armor.int(),
        magic_resist_pct: data.magic_resist.int(),
        move_speed: data.move_speed,
        turn_rate: turn_rate_brads(data.turn_rate),
        day_vision: data.day_vision,
        night_vision: data.night_vision,
        collision,
        bound,
        per_level: Growth {
            attributes: Attributes {
                strength: fixed(data.strength_gain),
                agility: fixed(data.agility_gain),
                intelligence: fixed(data.intelligence_gain),
            },
            ..NO_GROWTH
        },
        ..HERO
    }
}

/// Creep kinds Dota's `DOTA_UNIT_TARGET_CREEP` names: [`UnitTargets::BASIC`] without couriers.
const CREEP_KINDS: [UnitKind; 5] = [
    UnitKind::CreepMelee,
    UnitKind::CreepRanged,
    UnitKind::CreepSiege,
    UnitKind::CreepFlagbearer,
    UnitKind::CreepNeutral,
];

/// Derives [`TargetFilter`] from [`AbilityData::target_team`] and [`AbilityData::target_types`].
/// `CREEP` names creeps alone: a hero spell brings couriers in only with `BASIC`.
#[must_use]
pub const fn target_filter_from_data(data: &'static AbilityData) -> TargetFilter {
    let own_side = !matches!(data.target_team, Some(TargetTeam::Enemy));
    let types = data.target_types;
    if types.is(UnitTargets::NONE) || types.has(UnitTargets::CUSTOM) {
        return TargetFilter::ANY;
    }
    let has_hero = types.has(UnitTargets::HERO);
    let has_creep = types.has(UnitTargets::CREEP);
    let has_courier = types.has(UnitTargets::COURIER);
    let has_building = types.has(UnitTargets::BUILDING);
    if has_building {
        return if !has_hero && !has_creep && !has_courier {
            TargetFilter::of(
                &[
                    UnitKind::Tower,
                    UnitKind::Barracks,
                    UnitKind::Filler,
                    UnitKind::Ancient,
                ],
                own_side,
            )
        } else {
            TargetFilter::ANY
        };
    }
    match (has_hero, has_creep, has_courier) {
        (true, true, true) if own_side => TargetFilter::HEROES_AND_BASIC,
        (true, true, true) => TargetFilter::ENEMY_HEROES_AND_BASIC,
        (true, true, false) => {
            let [melee, ranged, siege, flagbearer, neutral] = CREEP_KINDS;
            TargetFilter::of(
                &[UnitKind::Hero, melee, ranged, siege, flagbearer, neutral],
                own_side,
            )
        }
        (true, false, false) => TargetFilter::of(&[UnitKind::Hero], own_side),
        (false, true, _) => TargetFilter::of(&CREEP_KINDS, own_side),
        _ => TargetFilter::ANY,
    }
}

/// Whether a per-rank table holds more than one value.
const fn ranks_differ(values: &[i32]) -> bool {
    let mut i = 1;
    while i < values.len() {
        if values[i] != values[0] {
            return true;
        }
        i += 1;
    }
    false
}

const fn cast_point_ms_from_data(data: &'static AbilityData) -> u32 {
    if !data.cast_point.is_empty() && data.cast_point[0].0 != 0 {
        return data.cast_point[0].0;
    }
    let mut i = 0;
    while i < data.values.len() {
        if str_eq(data.values[i].name, "AbilityCastPoint") && !data.values[i].levels.is_empty() {
            let ms = data.values[i].levels[0].0;
            return if ms > 0 { ms as u32 } else { 0 };
        }
        i += 1;
    }
    0
}

/// Builds an [`AbilityDef`] directly from an [`AbilityId`] and an imported [`AbilityData`] row,
/// populating all standard fields from the script data. Use [`AbilityDef`]'s `const fn` `with_*`
/// builder methods for per-ability overrides.
#[must_use]
pub const fn ability_from_data(id: AbilityId, data: &'static AbilityData) -> AbilityDef {
    let b = data.behavior;
    let is_passive = b.has(Behavior::PASSIVE);
    let is_unit_target = b.has(Behavior::UNIT_TARGET);
    let is_opt_unit = b.has(Behavior::OPTIONAL_UNIT_TARGET);
    let is_point = b.has(Behavior::POINT);

    let aim = if b.has(Behavior::VECTOR_TARGETING) {
        Aim::Vector
    } else if is_point {
        Aim::Point
    } else if is_unit_target {
        if data.target_types.is(UnitTargets::TREE) {
            Aim::Tree
        } else if data.target_types.is(UnitTargets::BUILDING) {
            Aim::Building
        } else {
            Aim::Unit
        }
    } else {
        Aim::Own
    };
    let at_an_enemy =
        (is_unit_target || is_opt_unit) && matches!(data.target_team, Some(TargetTeam::Enemy));
    let instant = b.has(Behavior::IMMEDIATE) || b.has(Behavior::IGNORE_CHANNEL);

    let point = if instant {
        0
    } else {
        cast_point_ms_from_data(data)
    };

    let duration = if instant {
        0
    } else if b.has(Behavior::CHANNELLED) && !data.channel.is_empty() && data.channel[0].0 > 0 {
        data.channel[0].ticks()
    } else {
        0
    };

    let range = if !data.cast_range.is_empty() && data.cast_range[0] > 0 {
        data.cast_range[0]
    } else {
        0
    };
    let cast_range = if ranks_differ(data.cast_range) {
        CastRange::EddaLevels(data.cast_range)
    } else {
        CastRange::Base
    };

    let pierces = match data.pierces_immunity {
        Some(true) => Pierces::Yes,
        Some(false) => Pierces::No,
        None if data.target_flags.has(TargetFlags::MAGIC_IMMUNE_ENEMIES) => Pierces::Yes,
        None => Pierces::No,
    };

    let mana: &'static [i32] = if is_passive && data.mana.len() == 1 && data.mana[0] == 0 {
        &[]
    } else {
        data.mana
    };

    let (cooldown, cooldown_ms): (&'static [u32], &'static [Ms]) = if is_passive {
        if data.cooldown.len() == 1 && data.cooldown[0].0 == 0 {
            (&[], &[])
        } else {
            (&[], data.cooldown)
        }
    } else if data.cooldown.is_empty() || (data.cooldown.len() == 1 && data.cooldown[0].0 == 0) {
        (&[0], &[])
    } else {
        (&[], data.cooldown)
    };

    let targets = if is_unit_target || is_opt_unit {
        target_filter_from_data(data)
    } else {
        TargetFilter::ANY
    };

    let granted_at = if data.innate && data.max_level == 1 {
        Some(1)
    } else {
        None
    };

    AbilityDef {
        id,
        key: data.key,
        aim,
        behavior: b,
        max_level: data.max_level,
        passive: is_passive,
        ultimate: data.ultimate,
        at_an_enemy,
        mana,
        cooldown,
        cooldown_ms,
        range,
        cast_range,
        point,
        duration,
        pierces,
        innate: data.innate,
        stealable: !data.innate,
        breakable: matches!(data.breakable, Some(true)),
        damage: data.damage,
        dispel: data.dispel,
        granted_at,
        hidden: b.has(Behavior::HIDDEN),
        granted_by_scepter: data.granted_by_scepter,
        granted_by_shard: data.granted_by_shard,
        block: BlockTiming::Never,
        targets,
        target_team: data.target_team,
        target_types: data.target_types,
        target_flags: data.target_flags,
        ..BARE_ABILITY
    }
    .with_behavior_flags(Behavior::NONE)
}

/// What a hand-built ability entry takes from its imported row before its own fields:
/// [`BARE_ABILITY`] with the row's damage kind, dispel, Break, spell immunity piercing and
/// target rules, so the entry states only where it departs from the script.
#[must_use]
pub const fn imported_facts(data: &'static AbilityData) -> AbilityDef {
    let row = ability_from_data(BARE_ABILITY.id, data);
    AbilityDef {
        behavior: row.behavior.without(Behavior::TARGETING),
        granted_by_scepter: row.granted_by_scepter,
        granted_by_shard: row.granted_by_shard,
        damage: row.damage,
        dispel: row.dispel,
        breakable: row.breakable,
        pierces: row.pierces,
        targets: row.targets,
        target_team: row.target_team,
        target_types: row.target_types,
        target_flags: row.target_flags,
        ..BARE_ABILITY
    }
}

const fn imported_row_capacity() -> usize {
    let mut count = SHARED_TALENT_ROWS.len();
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        count += REGISTERED_HEROES[hero].ability_data.len();
        hero += 1;
    }
    (count * 2).next_power_of_two()
}

type ImportedRows = [Option<&'static AbilityData>; imported_row_capacity()];

const fn row_slot(rows: &ImportedRows, key: &str) -> usize {
    let bytes = key.as_bytes();
    let mut hash = 2_166_136_261u32;
    let mut byte = 0;
    while byte < bytes.len() {
        hash = (hash ^ bytes[byte] as u32).wrapping_mul(16_777_619);
        byte += 1;
    }
    let mask = rows.len() - 1;
    let start = hash as usize & mask;
    let mut offset = 0;
    while offset < rows.len() {
        let slot = (start + offset) & mask;
        match rows[slot] {
            None => return slot,
            Some(row) if str_eq(row.key, key) => return slot,
            Some(_) => offset += 1,
        }
    }
    panic!("the imported ability table is full");
}

const fn insert_rows(table: &mut ImportedRows, rows: &[&'static AbilityData]) {
    let mut at = 0;
    while at < rows.len() {
        let row = rows[at];
        let slot = row_slot(table, row.key);
        assert!(table[slot].is_none(), "duplicate imported ability key");
        table[slot] = Some(row);
        at += 1;
    }
}

/// Each slotted ability has a row and each imported key occurs once.
static IMPORTED_ROWS: ImportedRows = {
    let mut rows = [None; imported_row_capacity()];
    insert_rows(&mut rows, SHARED_TALENT_ROWS);
    let mut hero = 0;
    while hero < REGISTERED_HEROES.len() {
        insert_rows(&mut rows, REGISTERED_HEROES[hero].ability_data);
        hero += 1;
    }
    hero = 0;
    while hero < REGISTERED_HEROES.len() {
        let slots = REGISTERED_HEROES[hero].data.abilities;
        let mut at = 0;
        while at < slots.len() {
            assert!(
                rows[row_slot(&rows, slots[at])].is_some(),
                "a slotted ability has no row"
            );
            at += 1;
        }
        hero += 1;
    }
    rows
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heroes::{crystal_maiden, pudge, sven};
    use crate::{ModifierKind, ability_cooldown};

    #[test]
    fn imported_cast_ranges_follow_rank() {
        for (id, ranges) in [
            (AbilityId::VACUUM, &[450, 500, 550, 600][..]),
            (AbilityId::EARTHBIND, &[750, 900, 1050, 1200]),
            (AbilityId::TELEKINESIS, &[550, 575, 600, 625]),
            (AbilityId::ADAPTIVE_STRIKE, &[600, 675, 750, 825]),
            (AbilityId::MORPH, &[700, 850, 1000]),
            (AbilityId::GRAPPLING_CLAW, &[650, 750, 850, 950]),
            (AbilityId::TALON_TOSS, &[650, 750, 850, 950]),
        ] {
            for (rank, &range) in ranges.iter().enumerate() {
                let level = u8::try_from(rank + 1).expect("a rank");
                assert_eq!(
                    crate::ability_cast_range(id, level),
                    range,
                    "{id:?} level {level}"
                );
            }
        }
    }

    /// Build 6997 `npc_units.txt` acquisition ranges of summoned units.
    #[test]
    fn summon_acquisition_ranges_match_their_unit_rows() {
        use crate::heroes::{beastmaster, broodmother, enigma, undying, warlock};
        let mut units = vec![
            ("Spiderite", &broodmother::SPIDERITE_UNIT, 500),
            ("Thunderhide", &beastmaster::THUNDERHIDE_UNIT, 525),
            ("Eidolon", &enigma::EIDOLON_UNIT, 800),
            ("Imp", &warlock::WARLOCK_IMP_UNIT, 500),
            ("Tombstone Zombie", &undying::TOMBSTONE_ZOMBIE_UNIT, 800),
        ];
        let ranked = [
            ("Spiderling", &broodmother::SPIDERLING_UNITS[..]),
            ("Golem", &warlock::WARLOCK_GOLEM_UNITS),
            ("Scepter Golem", &warlock::WARLOCK_GOLEM_SCEPTER_UNITS),
        ];
        for (name, ranks) in ranked {
            units.extend(ranks.iter().map(|unit| (name, unit, 500)));
        }
        for (name, unit, acquisition) in units {
            assert_eq!(unit.acquisition, acquisition, "{name}");
        }
    }

    #[test]
    fn hero_and_creep_targets_leave_couriers_out() {
        use crate::heroes::winter_wyvern::data::WINTER_WYVERN_WINTERS_CURSE;
        let curse = target_filter_from_data(&WINTER_WYVERN_WINTERS_CURSE);
        assert!(curse.takes(UnitKind::Hero, false));
        assert!(curse.takes(UnitKind::CreepNeutral, false));
        assert!(!curse.takes(UnitKind::Courier, false));
    }

    #[test]
    fn every_imported_upgrade_grant_reaches_the_ability_definition() {
        for def in crate::ABILITIES.iter().filter(|def| !def.retired) {
            let Some(data) = ability_data(def.key) else {
                continue;
            };
            assert!(
                !data.granted_by_scepter || def.granted_by_scepter,
                "{} Scepter grant",
                def.key
            );
            assert!(
                !data.granted_by_shard || def.granted_by_shard,
                "{} Shard grant",
                def.key
            );
        }
    }

    #[test]
    fn little_friends_reaches_its_own_imported_range() {
        assert_eq!(crate::ability_cast_range(AbilityId::LITTLE_FRIENDS, 1), 750);
    }

    #[test]
    fn an_explicit_range_overrides_the_script_table() {
        assert_eq!(crate::ability_cast_range(AbilityId::ANTIMAGE_BLINK, 4), 0);
    }

    fn assert_ability_def_eq(a: &AbilityDef, b: &AbilityDef) {
        assert_eq!(a.id, b.id, "id mismatch for {}", a.key);
        assert_eq!(a.key, b.key, "key mismatch");
        assert_eq!(a.aim, b.aim, "aim mismatch for {}", a.key);
        assert_eq!(a.max_level, b.max_level, "max_level mismatch for {}", a.key);
        assert_eq!(a.passive, b.passive, "passive mismatch for {}", a.key);
        assert_eq!(a.ultimate, b.ultimate, "ultimate mismatch for {}", a.key);
        assert_eq!(
            a.at_an_enemy, b.at_an_enemy,
            "at_an_enemy mismatch for {}",
            a.key
        );
        assert_eq!(
            a.immediate(),
            b.immediate(),
            "immediate mismatch for {}",
            a.key
        );
        assert_eq!(
            a.ignores_channel(),
            b.ignores_channel(),
            "ignores_channel mismatch for {}",
            a.key
        );
        assert_eq!(
            a.mana.is_empty(),
            b.mana.is_empty(),
            "mana empty mismatch for {}",
            a.key
        );
        for level in 1..=a.max_level.max(1) {
            let mana_a = if a.mana.is_empty() {
                0
            } else {
                a.mana[usize::from(level - 1).min(a.mana.len() - 1)]
            };
            let mana_b = crate::ability_mana_cost(b.id, level);
            assert_eq!(
                mana_a, mana_b,
                "mana mismatch at level {level} for {}",
                a.key
            );
            let cd_a = if !a.cooldown.is_empty() {
                a.cooldown[usize::from(level - 1).min(a.cooldown.len() - 1)]
            } else if !a.cooldown_ms.is_empty() {
                a.cooldown_ms[usize::from(level - 1).min(a.cooldown_ms.len() - 1)].ticks()
            } else {
                0
            };
            let cd_b = ability_cooldown(b.id, level);
            assert_eq!(
                cd_a, cd_b,
                "cooldown mismatch at level {level} for {}",
                a.key
            );
        }
        assert_eq!(a.range, b.range, "range mismatch for {}", a.key);
        assert_eq!(a.point, b.point, "point mismatch for {}", a.key);
        assert_eq!(a.duration, b.duration, "duration mismatch for {}", a.key);
        assert_eq!(a.toggle(), b.toggle(), "toggle mismatch for {}", a.key);
        assert_eq!(a.pierces, b.pierces, "pierces mismatch for {}", a.key);
        assert_eq!(a.block, b.block, "block mismatch for {}", a.key);
        assert_eq!(a.targets, b.targets, "targets mismatch for {}", a.key);
        assert_eq!(
            a.root_disables(),
            b.root_disables(),
            "root_disables mismatch for {}",
            a.key
        );
        assert_eq!(
            a.alt_cast(),
            b.alt_cast(),
            "alt_cast mismatch for {}",
            a.key
        );
        assert_eq!(
            a.point_or_unit(),
            b.point_or_unit(),
            "point_or_unit mismatch for {}",
            a.key
        );
        assert_eq!(
            a.granted_by_shard, b.granted_by_shard,
            "granted_by_shard mismatch for {}",
            a.key
        );
        assert_eq!(
            a.granted_by_scepter, b.granted_by_scepter,
            "granted_by_scepter mismatch for {}",
            a.key
        );
    }

    #[test]
    fn unit_from_hero_data_matches_existing_heroes() {
        let cm = unit_from_hero_data(&crystal_maiden::data::NPC_DOTA_HERO_CRYSTAL_MAIDEN, 550);
        assert_eq!(cm, crystal_maiden::CRYSTAL_MAIDEN);

        let sven_unit = unit_from_hero_data(&sven::data::NPC_DOTA_HERO_SVEN, 300)
            .with_innate(&[ModifierKind::WrathOfGod]);
        assert_eq!(sven_unit, sven::SVEN);

        let pudge_unit = unit_from_hero_data(&pudge::data::NPC_DOTA_HERO_PUDGE, 1170);
        assert_eq!(pudge_unit, pudge::PUDGE);
    }

    #[test]
    fn ability_from_data_matches_existing_abilities() {
        let cm_nova = ability_from_data(
            AbilityId::CRYSTAL_NOVA,
            &crystal_maiden::data::CRYSTAL_MAIDEN_CRYSTAL_NOVA,
        );
        assert_ability_def_eq(&cm_nova, &crystal_maiden::CRYSTAL_NOVA);

        let cm_frostbite = ability_from_data(
            AbilityId::FROSTBITE,
            &crystal_maiden::data::CRYSTAL_MAIDEN_FROSTBITE,
        )
        .with_block(BlockTiming::Cast);
        assert_ability_def_eq(&cm_frostbite, &crystal_maiden::FROSTBITE);

        let cm_aura = ability_from_data(
            AbilityId::BRILLIANCE_AURA,
            &crystal_maiden::data::CRYSTAL_MAIDEN_BRILLIANCE_AURA,
        );
        assert_ability_def_eq(&cm_aura, &crystal_maiden::BRILLIANCE_AURA);

        let cm_clone = ability_from_data(
            AbilityId::CRYSTAL_CLONE,
            &crystal_maiden::data::CRYSTAL_MAIDEN_CRYSTAL_CLONE,
        )
        .with_aim(Aim::Point)
        .with_shard(true);
        assert_ability_def_eq(&cm_clone, &crystal_maiden::CRYSTAL_CLONE);

        let cm_field = ability_from_data(
            AbilityId::FREEZING_FIELD,
            &crystal_maiden::data::CRYSTAL_MAIDEN_FREEZING_FIELD,
        );
        assert_ability_def_eq(&cm_field, &crystal_maiden::FREEZING_FIELD);

        let sven_bolt = ability_from_data(AbilityId::STORM_BOLT, &sven::data::SVEN_STORM_BOLT)
            .with_block(BlockTiming::Impact)
            .with_behavior_flags(Behavior::ALT_CASTABLE);
        assert_ability_def_eq(&sven_bolt, &sven::STORM_BOLT);

        let sven_cleave =
            ability_from_data(AbilityId::GREAT_CLEAVE, &sven::data::SVEN_GREAT_CLEAVE);
        assert_ability_def_eq(&sven_cleave, &sven::GREAT_CLEAVE);

        let sven_warcry = ability_from_data(AbilityId::WARCRY, &sven::data::SVEN_WARCRY)
            .with_range(rules::WARCRY_RADIUS);
        assert_ability_def_eq(&sven_warcry, &sven::WARCRY);

        let sven_gods =
            ability_from_data(AbilityId::GODS_STRENGTH, &sven::data::SVEN_GODS_STRENGTH);
        assert_ability_def_eq(&sven_gods, &sven::GODS_STRENGTH);

        const SILENCED_ALT: AbilityData = AbilityData {
            key: "test_silenced_alt",
            behavior: Behavior::NO_TARGET
                .and(Behavior::ALT_CASTABLE)
                .and(Behavior::IGNORE_SILENCE)
                .and(Behavior::VECTOR_TARGETING),
            target_types: UnitTargets::CREEP_HERO.and(UnitTargets::SELF),
            target_flags: TargetFlags::INVULNERABLE
                .and(TargetFlags::NOT_CREEP_HERO)
                .and(TargetFlags::NOT_MAGIC_IMMUNE_ALLIES),
            ..AbilityData::DEFAULT
        };
        let def = ability_from_data(AbilityId(0), &SILENCED_ALT);
        assert!(def.alt_cast());
        assert!(def.cast_while_silenced());

        const PCT_LEVELS_VAL: AbilityValue = AbilityValue::with(
            "damage",
            &[Dec::of("100"), Dec::of("200"), Dec::of("300")],
            &[(
                "special_bonus_scepter",
                Bonus::PercentLevels(&[Dec::of("10"), Dec::of("15"), Dec::of("25")]),
            )],
        );
        assert_eq!(PCT_LEVELS_VAL.talented(0, |_| true), Dec::of("110"));
        assert_eq!(PCT_LEVELS_VAL.talented(1, |_| true), Dec::of("230"));
        assert_eq!(PCT_LEVELS_VAL.talented(2, |_| true), Dec::of("375"));
    }

    #[test]
    fn small_hull_heroes_match_build_6997_sparse_hull_table() {
        let mut small: Vec<&str> = crate::HEROES
            .iter()
            .filter(|entry| {
                let u = entry.unit;
                (u.collision, u.bound) == crate::unit::SMALL_HULL
            })
            .map(|entry| entry.key)
            .collect();
        small.sort_unstable();
        assert_eq!(small, hero_hulls::SMALL_HULL_HERO_KEYS);
        for entry in crate::HEROES {
            let expected = if has_small_hull(entry.key) {
                crate::unit::SMALL_HULL
            } else {
                crate::unit::HERO_HULL
            };
            assert_eq!(
                (entry.unit.collision, entry.unit.bound),
                expected,
                "unexpected hull for {}",
                entry.key
            );
        }
    }
}

//! Every ability a neutral creep carries: what it is called, how it is aimed,
//! what it costs, and what it does, as data a handful of shared mechanics
//! read.
//!
//! The numbers are the game's `scripts/npc/npc_abilities.txt` (and, for Ice
//! Armor, Ensnare and Raise Dead, the hero files that hold them), read by
//! `tools/import_items` into [`neutral_data`](crate::neutral_data) and taken
//! from it by Dota's own keys. What the scripts leave out is in the
//! importer's `neutral_overrides.rs`, each with its source: the backswings.
//! When the neutral AI casts an ability, and the parts of an effect the files
//! leave out, are Liquipedia's article of each creep (read 2026-10-18). A
//! neutral's abilities come in four levels (the scripts say `MaxLevel 1` and
//! list four numbers); one spawns at [`neutral_ability_level`] and living
//! neutrals raise their ability levels as the clock crosses 15:00 and 30:00.
//!
//! A new ability that one of the mechanics below already covers is one
//! entry appended to [`NEUTRAL_ABILITIES`] carrying the next free ID and its Rust variant.
//! The variant follows from the entry. Append that ID's line in the
//! protocol's id registry (append-only: an id is never renumbered or handed
//! out twice).

use dotaoss_proto::{AbilityId, Aim, DamageKind, EffectId};

use crate::neutral_data as script;
use crate::{
    ABILITY_COUNT, AbilityDef, Among, Aura, AuraModifier, BARE_ABILITY, CastRule, Dec, Mark, Need,
    NeutralKind, Pick, Reach, ScriptData, ScriptValue, When, Whom, Within, rules,
};

include!(concat!(env!("OUT_DIR"), "/neutral_ability_kind.rs"));

impl NeutralAbility {
    /// Its id on the wire.
    pub const fn id(self) -> AbilityId {
        self.entry().def.id
    }

    /// The neutral ability an id names, if it names one.
    pub const fn of(id: AbilityId) -> Option<NeutralAbility> {
        let at = id.0 as usize;
        if at < NEUTRAL_BY_ID.len() {
            NEUTRAL_BY_ID[at]
        } else {
            None
        }
    }

    /// Its entry.
    pub const fn entry(self) -> &'static NeutralAbilityDef {
        &NEUTRAL_ABILITIES[self as usize]
    }

    /// Canonical Dota 2 script key for this neutral ability.
    pub const fn dota_key(self) -> &'static str {
        self.entry().def.dota_key()
    }

    /// What it does.
    pub const fn spell(self) -> &'static Spell {
        &self.entry().spell
    }

    /// Whether its modifier is kept apart for each unit that put it on:
    /// the auras that stack, and what an attack lays on an enemy. Every
    /// other is one modifier on the bearer, whoever put it there.
    pub const fn per_source(self) -> bool {
        match self.spell() {
            Spell::Aura(aura) => aura.stacks,
            // Odobenus Blight is one instance on a target whoever laid it: a second blow, of the
            // same Footman or another, refreshes it.
            Spell::Strike(_) => !matches!(self, NeutralAbility::OdobenusBlight),
            _ => false,
        }
    }
}

/// The movement speed and the attack speed an Ogre Magi's Ice Armor takes from whoever strikes
/// its bearer: negative percents, by level.
pub(crate) const ICE_ARMOR_MOVE_SLOW: ScriptValue =
    ScriptValue::of(script::OGRE_MAGI_FROST_ARMOR.value("movespeed_slow"));
pub(crate) const ICE_ARMOR_ATTACK_SLOW: ScriptValue =
    ScriptValue::of(script::OGRE_MAGI_FROST_ARMOR.value("attackspeed_slow"));
const ICE_ARMOR_SLOW_DURATION: Dec = script::OGRE_MAGI_FROST_ARMOR.first("slow_duration");

/// The slow an Ogre Magi's Ice Armor lays on whoever strikes its bearer at `level`: the
/// movement speed and the attack speed it takes (negative percents of the script), and how many
/// ticks it lasts.
pub fn ogre_ice_armor_slow(level: u8) -> (i32, i32, u32) {
    let level = usize::from(level);
    (
        ICE_ARMOR_MOVE_SLOW.at(level).trunc(),
        ICE_ARMOR_ATTACK_SLOW.at(level).trunc(),
        ogre_ice_armor_slow_ticks(),
    )
}

/// How many ticks the slow of an Ogre Magi's Ice Armor lasts.
pub fn ogre_ice_armor_slow_ticks() -> u32 {
    ticks_of_ms(ICE_ARMOR_SLOW_DURATION.0)
}

/// A value by ability level, one to four.
pub type FourLevels = [i32; 4];

const fn lv(one: i32, two: i32, three: i32, four: i32) -> FourLevels {
    [one, two, three, four]
}

const fn all(value: i32) -> FourLevels {
    [value; 4]
}

/// The value of a level, counted from one.
pub const fn at_level(values: &FourLevels, level: u8) -> i32 {
    let at = if level == 0 { 0 } else { level as usize - 1 };
    values[if at > 3 { 3 } else { at }]
}

/// Ticks of `ms` milliseconds, to the nearest tick.
pub const fn ticks_of_ms(ms: i32) -> u32 {
    assert!(ms >= 0);
    rules::dota_ticks(dotaoss_proto::GameSpan::from_millis(ms as u32))
}

/// The level a wild neutral spawned at `tick` holds its abilities at: one until
/// 15:00, two until 30:00, three from then on. Level four is only reached when
/// a hero converts or upgrades a neutral (e.g. Chen's Aghanim's Shard).
pub fn neutral_ability_level(tick: u32, schedule: impl Into<rules::MatchSchedule>) -> u8 {
    let schedule = schedule.into();
    let since = tick.saturating_sub(schedule.horn().index());
    let steps = since / schedule.ticks(rules::NEUTRAL_ABILITY_LEVEL_PERIOD);
    1 + if steps > 2 { 2 } else { steps as u8 }
}

/// One stat a spell's modifier changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    /// Percent of its move speed.
    MovePct,
    AttackSpeed,
    /// Whole points of armor.
    Armor,
    /// Percent of its base armor, the agility's included.
    BaseArmorPct,
    /// Magic resistance, percent, multiplying with what is already there:
    /// on a hero.
    MagicResistPct,
    /// The same on anything but a hero.
    MagicResistCreepPct,
    /// Percent of its main attack damage, its base and what its primary
    /// attribute pays: summed with every other before it is taken.
    DamagePct,
    /// Flat bonus attack damage, added after every percent.
    Damage,
    /// Percent of all the damage it deals.
    OutgoingPct,
    /// Tenths of a point of health a second.
    HpRegen,
    /// Hundredths of a point of mana a second.
    ManaRegen,
    /// Percent of the health regeneration it has, taken off.
    RegenCutPct,
    /// Percent of its attack damage healed back.
    LifestealPct,
    /// Percent of its maximum health.
    MaxHpPct,
    /// Percent more magical damage it takes.
    MagicTakenPct,
    /// Percent off every cooldown it starts.
    CooldownPct,
    /// Percent of its attacks that never miss.
    AccuracyPct,
    /// Percent resisted, multiplicatively across sources.
    SlowResistPct,
    StatusResistPct,
    /// Reduction of incoming illusion attacks, leaving spells unaffected.
    IllusionAttackReductionPct,
    IncomingDamagePct,
    /// World units added to movement speed before percentage changes.
    MoveFlat,
    /// Percent taken off all health restoration, including incoming healing.
    RestorationCutPct,
    /// Percent added to all health restoration, including incoming healing.
    RestorationAmpPct,
    /// Percent added to outgoing debuff durations.
    DebuffAmpPct,
    /// Percent added to outgoing spell damage amplification.
    SpellAmpPct,
    /// Percent of spell damage dealt healed back (Bloodstone active, Ristul's Devotion aura).
    SpellLifestealPct,
    /// Percent more spell damage taken by the wearer (Veil of Discord, Bloodstone aura, Bloodthorn).
    SpellAmpTakenPct,
    /// Percent of incoming pre-reduction damage reflected back to the attacker (Blade Mail active).
    DamageReturnPct,
    /// Non-zero grants True Strike to all attacks targeting this wearer (Bloodthorn active).
    TrueStrikeTaken,
    /// Bonus magical damage dealt by hero attacks landing on this wearer (Bloodthorn active).
    AttackProcHeroMagic,
    /// Bonus magical damage dealt by non-hero attacks landing on this wearer (Bloodthorn active).
    AttackProcCreepMagic,
    /// Flat world units added to attack range.
    AttackRange,
    /// Flat world units added to vision range.
    Vision,
    /// Percent chance attacks against this wearer miss (Idol of Scree'auk).
    EvasionPct,
    /// Bonus cast range in world units (Helm of the Hivemind aura).
    CastRangeBonus,
    /// Percent added to outgoing healing dealt by the wearer (Forest Troll High Priest aura).
    OutgoingHealAmpPct,
    /// Percent change to total attack damage (base + bonus, e.g. Giant Wolf Intimidate).
    OutgoingAttackPct,
}

/// The stat changes of an ability or item modifier, a gain above zero and a loss below.
/// Ability values are selected by level; item values repeat across levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buff {
    pub stats: [(Stat, FourLevels); 8],
}

impl Buff {
    /// A buff that changes no stats (e.g. a pure indicator or marker modifier).
    pub const EMPTY: Buff = Buff::many(&[]);

    /// One stat changed.
    pub const fn of(stat: Stat, values: FourLevels) -> Buff {
        Self::many(&[(stat, values)])
    }

    /// Two stats changed.
    pub const fn two(first: Stat, firsts: FourLevels, second: Stat, seconds: FourLevels) -> Buff {
        Self::many(&[(first, firsts), (second, seconds)])
    }

    /// A level-independent buff from flat `(stat, value)` pairs.
    pub const fn flat(stats: &[(Stat, i32)]) -> Buff {
        let mut buff = Buff::EMPTY;
        assert!(stats.len() <= buff.stats.len(), "too many stats in a buff");
        let mut at = 0;
        while at < stats.len() {
            buff.stats[at] = (stats[at].0, all(stats[at].1));
            at += 1;
        }
        buff
    }

    /// A bounded set of stat changes, shared by ability and item effects.
    pub const fn many(stats: &[(Stat, FourLevels)]) -> Buff {
        let mut buff = Buff {
            stats: [(Stat::MovePct, all(0)); 8],
        };
        assert!(stats.len() <= buff.stats.len(), "too many stats in a buff");
        let mut at = 0;
        while at < stats.len() {
            buff.stats[at] = stats[at];
            at += 1;
        }
        buff
    }

    pub const fn scaled(mut self, stacks: i32) -> Buff {
        let mut stat = 0;
        while stat < self.stats.len() {
            let mut level = 0;
            while level < self.stats[stat].1.len() {
                self.stats[stat].1[level] = self.stats[stat].1[level].saturating_mul(stacks);
                level += 1;
            }
            stat += 1;
        }
        self
    }

    /// How much it changes `stat` by at `level`.
    pub const fn get(&self, stat: Stat, level: u8) -> i32 {
        let mut sum = 0;
        let mut at = 0;
        while at < self.stats.len() {
            let (which, values) = &self.stats[at];
            if *which as u8 == stat as u8 {
                sum += at_level(values, level);
            }
            at += 1;
        }
        sum
    }
}

/// A slow of both move and attack speed.
const fn chill(move_pct: FourLevels, attack_speed: FourLevels) -> Buff {
    Buff::two(Stat::MovePct, move_pct, Stat::AttackSpeed, attack_speed)
}

/// A handed-out effect, its reach and its modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuraSpell {
    /// Its bearer's side or the others: living units of it, no building,
    /// no ward.
    pub whom: Whom,
    /// How far it reaches, in world units, before the neutral cap.
    pub radius: i32,
    pub buff: Buff,
    /// The effect its modifier shows.
    pub effect: EffectId,
    /// Whether one from each source counts: Dota's Dragonhide and Rally.
    /// Otherwise any number of sources hand out one.
    pub stacks: bool,
    /// Whether it only works while its bearer stands in the river.
    pub water: bool,
    /// Whether a Break silences it: the game's `IsBreakable`, which every
    /// neutral aura has but the Granite Aura.
    pub breakable: bool,
}

/// A passive on the bearer's own attacks: a neutral's passive ability, or an item's
/// ([`Carried::strikes`](crate::Carried::strikes)). Every chance rolls with Dota's
/// pseudo-random distribution, on a sequence of the source's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strike {
    /// Counts the blows landed on each enemy; the `hits`th, off cooldown,
    /// disarms it for `ms`.
    Disarm {
        hits: u8,
        ms: FourLevels,
        counter: EffectId,
    },
    /// A blow off cooldown breaks the target's passives for `ms`.
    Break { ms: i32 },
    /// Every blow lays the spell's modifier: for `hero_ms` on a hero,
    /// `other_ms` on anything else, magical damage `dps` a second for as long.
    Lay {
        buff: Buff,
        effect: EffectId,
        hero_ms: i32,
        other_ms: i32,
        dps: FourLevels,
    },
    /// A `chance_pct` chance, held over every run of swings, to deal
    /// `mult_pct` percent damage. Of several critical strikes the strongest rolls first and the
    /// first that lands counts alone (Dota 7.30: "Multiple Critical Strike procs are now rolled
    /// from strongest to weakest and will stop rolling once a proc occurs").
    Crit {
        chance_pct: i32,
        mult_pct: FourLevels,
        /// Whether it leaves the swing as it is and lands `mult_pct` percent of its damage on
        /// top as magical damage (Revenant's Brooch's Phantom Critical, "considered a Critical
        /// Strike for other sources of Critical Strikes").
        magic: bool,
        /// What it rolls on: an item's on a swing at an enemy hero or creep alone ("Critical
        /// Strike does not work against buildings"; Dota's native callbacks check the target's
        /// unit type and side before they roll).
        targets: ProcTargets,
    },
    /// Every other enemy within `radius` of the struck takes `pct` percent of
    /// the blow, as physical damage.
    Splash { radius: i32, pct: i32 },
    /// A blow off cooldown begun below `below_pct` of its own health roots
    /// the struck for `ms` and deals physical `dps` a second for as long.
    Petrify {
        below_pct: i32,
        ms: FourLevels,
        dps: i32,
        effect: EffectId,
    },
    /// Rolled at the attack point and carried to impact as conditional attack damage. Of a
    /// unit's bashes one rolls (Skull Basher: "Does not stack with other sources of Bash"):
    /// the one that deals most, then the first.
    Bash {
        chance_pct: i32,
        damage: FourLevels,
        stun_ms: FourLevels,
        effect: EffectId,
        /// What it rolls on: an item's on every swing, whatever it is aimed at (Dota's native
        /// Skull Basher rolls before it looks at the target).
        rolls_at: ProcTargets,
        /// What a bash that rolled lands on: an item's on a hero or a creep of either side, a
        /// deny's too (no side check in Dota's native bash).
        lands_on: ProcTargets,
    },
    /// Every enemy unit but the struck (no building, ward or courier) in a trapezoid that opens
    /// at the attacker towards the struck takes `hero_pct` percent of the blow (`creep_pct` for a
    /// unit that is no hero) as physical damage: `start_radius` to either side of its axis at
    /// the attacker, `end_radius` at `distance` along it (Dota's cleave radii, 7.00 "Cleave
    /// Mechanics"; 7.20 widened the end to 360 and the distance to 650). Each cleave of a unit
    /// lands apart ("each Cleave's damage is applied separately"); an AoE bonus widens both radii
    /// (Dota 7.36: "AoE Bonuses now affect all auras and Cleave sources").
    Cleave {
        hero_pct: i32,
        creep_pct: i32,
        start_radius: i32,
        end_radius: i32,
        distance: i32,
    },
    /// A `chance_pct` chance, rolled at the attack point, that the swing goes through evasion
    /// and, once it lands, lets loose a bolt of `damage` magical damage that strikes the struck
    /// and leaps on to `strikes` targets in all, each within `radius` of the last, `delay_ms`
    /// apart. The source then waits `wait_ms` on a timer of its own, which no cooldown cut or
    /// refresh touches and no item shows (Maelstrom's Chain Lightning).
    Chain {
        chance_pct: i32,
        damage: i32,
        strikes: u8,
        radius: i32,
        delay_ms: i32,
        wait_ms: i32,
    },
    /// A `chance_pct` chance, rolled at the attack point, that the swing throws missiles at up
    /// to `count` more enemies besides its target, within the attack's range and `range_bonus`
    /// and `angle` degrees in front of the attacker, each dealing `base_damage` and `pct`
    /// percent of a plain swing; the swing itself deals `base_damage` more. The extra missiles
    /// carry nothing else of the swing (Specialist's Array's Splitshot). Only a swing at an enemy
    /// unit (no building, ward or courier) splits, and heroes are chosen before the rest.
    Split {
        chance_pct: i32,
        count: u8,
        range_bonus: i32,
        angle: i32,
        base_damage: i32,
        pct: i32,
    },
}

/// What a strike rolls on, or lands on, by what the swing is aimed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcTargets {
    /// Whatever it is aimed at: a neutral's critical strike, as it always was.
    Any,
    /// Anything but a ward: Roshan's bash, as it always was.
    NoWards,
    /// A hero or a creep of either side: no building, ward or courier.
    Units,
    /// A hero or a creep of the other side: no ally (a deny), building, ward or courier.
    EnemyUnits,
}

impl Strike {
    /// What its roll asks of the swing's target: an item's critical strike, chain lightning,
    /// split shot and cleave an enemy hero or creep (Dota's native callbacks compare the sides
    /// and the target's unit type before they roll: no deny, no courier, no building).
    pub const fn rolls_at(self) -> ProcTargets {
        match self {
            Strike::Crit { targets, .. } => targets,
            Strike::Bash { rolls_at, .. } => rolls_at,
            Strike::Cleave { .. } | Strike::Chain { .. } | Strike::Split { .. } => {
                ProcTargets::EnemyUnits
            }
            Strike::Disarm { .. }
            | Strike::Break { .. }
            | Strike::Lay { .. }
            | Strike::Splash { .. }
            | Strike::Petrify { .. } => ProcTargets::Any,
        }
    }

    /// Whether an illusion's attacks go through it. An illusion strikes critically (its
    /// weakened attack, and a Phantom Critical's magic as weakened), but it bashes, cleaves,
    /// lets loose chain lightning and splits its shots never: these procs of a unit's items are
    /// its own body's alone.
    pub const fn by_illusions(self) -> bool {
        match self {
            Strike::Crit { .. } => true,
            Strike::Bash { .. }
            | Strike::Cleave { .. }
            | Strike::Chain { .. }
            | Strike::Split { .. } => false,
            Strike::Disarm { .. }
            | Strike::Break { .. }
            | Strike::Lay { .. }
            | Strike::Splash { .. }
            | Strike::Petrify { .. } => true,
        }
    }
}

/// A passive that goes off as its bearer dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Throe {
    /// Every ally within `radius` wears the spell's modifier for `ms`.
    Rouse {
        radius: i32,
        ms: i32,
        buff: Buff,
        effect: EffectId,
    },
    /// It falls apart into `count` of `kind`, each with `hp` health and
    /// `damage` attack damage, that live `life_ms` and go back to its camp;
    /// every enemy within `radius` is slowed by `slow_pct` for `slow_ms`.
    Split {
        kind: NeutralKind,
        count: FourLevels,
        hp: FourLevels,
        damage: FourLevels,
        life_ms: i32,
        radius: i32,
        slow_pct: i32,
        slow_ms: i32,
        effect: EffectId,
    },
}

/// Attackable eggs that damage and silence enemies when their fuse runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eggs {
    pub count: i32,
    pub distance: i32,
    pub spread_degrees: i32,
    pub fuse_ms: i32,
    pub damage: FourLevels,
    pub radius: FourLevels,
    pub silence_ms: i32,
}

/// What a cast does once it goes off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Grab(&'static Grab),
    Roar(&'static Roar),
    Eggs(Eggs),
    /// Every enemy within `radius` of the caster takes `damage` of `kind`
    /// and is stunned, or wears the spell's modifier, for `hero_ms` on a hero
    /// and `other_ms` on anything else.
    Stomp {
        growth: Option<crate::DamageGrowth>,
        other_pct: i32,
        radius: FourLevels,
        damage: FourLevels,
        kind: DamageKind,
        hero_ms: FourLevels,
        other_ms: FourLevels,
        then: Then,
    },
    /// A missile at the target at `speed`: `hero_damage` magical to a hero,
    /// `other_damage` to anything else, then stunned or rooted for `ms`.
    Bolt {
        speed: i32,
        hero_damage: i32,
        other_damage: i32,
        ms: i32,
        root: bool,
    },
    /// `damage` magical to the target, then to up to `targets - 1` more
    /// enemies, each the nearest unstruck within `radius` of the last,
    /// `delay_ms` apart, each keeping `keep_pct` percent of the last.
    Chain {
        damage: FourLevels,
        targets: u8,
        radius: i32,
        delay_ms: i32,
        keep_pct: FourLevels,
    },
    /// Raises `count` of `kind` beside the caster, with `hp` health and
    /// `damage` attack damage, for `life_ms`.
    Summon {
        kind: NeutralKind,
        count: u8,
        hp: FourLevels,
        damage: FourLevels,
        life_ms: i32,
    },
    /// The caster wears the spell's modifier for `ms`.
    Enrage {
        buff: Buff,
        effect: EffectId,
        ms: i32,
    },
    /// Every enemy within `radius` of the spot `reach` in front of the
    /// caster takes `damage` and `current_pct` percent of its current health,
    /// magical, and is stunned for `ms`.
    Smash {
        reach: i32,
        radius: FourLevels,
        damage: FourLevels,
        current_pct: i32,
        ms: i32,
    },
    /// `lines` spikes from the caster, `spread_deg` degrees apart and centred
    /// on its aim, each `length` long and `width` wide: every enemy they
    /// cross takes `damage` magical and, for `ms`, is stunned or broken as
    /// `afflicts` says.
    Spikes {
        speed: i32,
        lines: u8,
        spread_deg: i32,
        length: i32,
        width: i32,
        damage: FourLevels,
        afflicts: Afflicts,
        ms: FourLevels,
    },
    /// A widening wave that damages each enemy once as it travels.
    Shockwave {
        distance: i32,
        speed: i32,
        start_radius: i32,
        end_radius: i32,
        damage: FourLevels,
    },
    /// A big boulder that lands at the spot aimed at: every enemy within `radius` of it takes
    /// `damage` of `kind` and is stunned for `ms`. Flight time increases up to maximum range.
    Boulder {
        min_ms: i32,
        max_ms: i32,
        radius: i32,
        damage: FourLevels,
        kind: DamageKind,
        ms: FourLevels,
    },
    /// A barrier on an ally soaking `absorb` magical damage for `ms`; as it
    /// goes, it mends `heal_pct` percent of `absorb` on the ally and on every
    /// ally within `radius` of it.
    Bubble {
        absorb: FourLevels,
        ms: i32,
        heal_pct: i32,
        radius: i32,
    },
    /// Carries the target `distance` along the line from the caster through
    /// it, at `speed`.
    Push {
        distance: i32,
        speed: i32,
    },
    /// Takes the target's buffs off and slows it for `ms`, the slow falling from `start_pct` by
    /// `start_pct / rate` each second (`rate` is the script's `purge_rate`: the seconds it takes
    /// to fall away).
    Purge {
        start_pct: i32,
        rate: i32,
        ms: i32,
    },
    /// A tornado of `kind` stands at the target until its channel and linger end.
    Tornado {
        kind: NeutralKind,
        /// The script's displayed duration. Runtime uses the channel and its linger.
        life_ms: i32,
        speed: FourLevels,
    },
    /// `count` pulses `interval_ms` apart, the first as the cast goes off, at the spot `reach` in
    /// front of the caster along its facing: each deals the whole `damage` (magical) to every
    /// enemy within `radius` of the spot, and slows it by `slow` for `slow_ms`.
    Pulses {
        reach: i32,
        radius: i32,
        radius_step: i32,
        damage: FourLevels,
        count: u8,
        interval_ms: i32,
        slow: Buff,
        slow_ms: i32,
        effect: EffectId,
    },
    /// `damage` (magical) and a `slow` for `slow_ms` to the enemy aimed at, or a heal of `damage`
    /// to an ally; then, `delay_ms` after each hit, on to a unit of either side picked at random
    /// within `range` of the last, never the one just hit, until it has bounced `bounces` times.
    Ricochet {
        speed: i32,
        damage: FourLevels,
        bounces: FourLevels,
        range: i32,
        delay_ms: i32,
        slow: Buff,
        slow_ms: i32,
        effect: EffectId,
    },
    /// The caster leaps `distance` forward along its facing, starting at `speed` and speeding up
    /// by `acceleration` each second, and lands with `damage` (magical) and `slow` for `slow_ms`
    /// on every enemy within `radius`; then it leaps again until it has made `leaps`.
    Leap {
        distance: i32,
        speed: i32,
        acceleration: i32,
        radius: i32,
        damage: i32,
        leaps: u8,
        slow: Buff,
        slow_ms: i32,
        effect: EffectId,
    },
    /// The caster flies a loop `length` out towards its aim and `width` across in `dive_ms`, and
    /// comes back where it rose; a disable ends it where the caster is. Each `spacing` units it
    /// flies, starting as it rises, it drops a fire `ahead` units in front of itself, `radius`
    /// round, that burns for `burn_ms`. Every `interval_ms` each enemy standing in any fire of
    /// the trail takes `dps` (magical) a second, once however many fires it stands in.
    Swoop {
        length: i32,
        width: i32,
        dive_ms: i32,
        spacing: i32,
        ahead: i32,
        radius: i32,
        dps: FourLevels,
        burn_ms: FourLevels,
        interval_ms: i32,
    },
    /// Heals the targeted ally for `health` HP.
    Heal {
        health: FourLevels,
    },
    /// Burns `base + int * int_milli / 1000` mana from an enemy and deals equal magical damage.
    ManaBurn {
        base: FourLevels,
        int_milli: FourLevels,
    },
    /// Grants `armor` bonus armor to an ally for `ms`.
    IceArmor {
        armor: FourLevels,
        ms: i32,
    },
    /// Applies a magical burn of `dps` per second for `ms` (`building_pct`% against structures).
    Burn {
        speed: i32,
        dps: FourLevels,
        ms: i32,
        building_pct: i32,
    },
    /// Launches a tracked curse that silences the enemy for `ms` on impact.
    Vex {
        speed: FourLevels,
        ms: i32,
    },
    /// Toggles flying movement with `move_penalty_pct`% move speed slow and `mana_per_sec` drain.
    TakeOff {
        move_penalty_pct: FourLevels,
        mana_per_sec: i32,
    },
}

/// What spikes do to the enemies they cross, besides their damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Afflicts {
    /// A stun.
    Stun,
    /// A Break: their passives are silenced.
    Break,
}

/// A channeled grip followed by an airborne throw and a landing effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grab {
    pub duration: u32,
    pub contact_after: u32,
    pub distance: i32,
    pub flight: u32,
    pub height: i32,
    pub damage: i32,
    pub damage_per_throw: i32,
    pub health_growth: crate::DamageGrowth,
    pub stun: u32,
    pub grabbed_effect: EffectId,
    pub thrown_effect: EffectId,
    pub contact_ability: NeutralAbility,
}

/// A delayed area pulse, with a temporary incoming-damage aura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roar {
    pub windup: u32,
    pub windup_effect: EffectId,
    pub emitter_effect: EffectId,
    pub disarm_effect: EffectId,
    pub damage_effect: EffectId,
    pub radius: i32,
    pub damage: i32,
    pub growth: crate::DamageGrowth,
    pub disarm: u32,
    pub aura_duration: u32,
    pub aura: Aura,
    pub buff: Buff,
}

/// What a stomp leaves on what it hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Stunned.
    Stun,
    /// The spell's modifier.
    Wear { buff: Buff, effect: EffectId },
}

/// A cast's hold on the others: once it goes off, every neutral within
/// `radius` carrying one of the same family waits `ms` before casting its
/// own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shared {
    pub family: u8,
    pub radius: i32,
    pub ms: i32,
}

/// The cast probability and attempt cooldown from the neutral's script values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastChance {
    pub pct: i32,
    pub wait_ms: i32,
}

/// What a neutral ability does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spell {
    /// Placeholder for neutral abilities shown in the book without wild AI or
    /// active spell logic (no live neutral ability currently uses this variant).
    Uncast,
    /// A passive that reaches nothing a neutral meets: an aura for the
    /// heroes of its own side, or for heals its allies cast.
    Idle,
    /// The stats that come with the clock: [`rules::NEUTRAL_UPGRADE_PERIOD_TICKS`].
    Upgrade,
    GoldUpgrade {
        buff: Buff,
        gold_pct: i32,
        xp_pct: i32,
    },
    /// Its attacks do 150% to creeps, 50% to heroes and buildings.
    Piercing,
    Aura(AuraSpell),
    /// Enemies within `radius` take magical damage each `period_ms`, from
    /// `far_dps` a second at the edge to `near_dps` within `near_radius`,
    /// and wear the spell's modifier.
    Storm {
        radius: i32,
        near_radius: i32,
        near_dps: i32,
        far_dps: i32,
        period_ms: i32,
        buff: Buff,
        effect: EffectId,
        /// Whether a Break silences it: the game's `IsBreakable`, which the
        /// tornado's Tempest has not.
        breakable: bool,
    },
    Strike(Strike),
    Throe(Throe),
    /// Cast by the neutral AI when `when` holds.
    Cast {
        act: Act,
        when: When,
        shared: Option<Shared>,
        /// How often the neutral AI follows through when the rule picks something: the script's
        /// `neutral_chance_to_cast`. Absent when the script has none: it casts at once.
        chance: Option<CastChance>,
    },
    /// A permanent self modifier, optionally also carrying an aura.
    Intrinsic {
        buff: Buff,
        effect: EffectId,
        aura: Option<Aura>,
        moving: Option<&'static crate::Migration>,
    },
    /// Absorbs an enemy unit-target spell while ready, with intrinsic self stats.
    Block {
        buff: Buff,
        effect: EffectId,
        breakable: bool,
    },
}

impl Spell {
    /// The aura a passive of `ability` is, for one that hands its modifier
    /// out to the units near its bearer: an aura or a storm. Each reaches
    /// living units only and lingers [`rules::AURA_LINGER_TICKS`]; a Break
    /// silences it as its spell's `breakable` says.
    const fn aura(&self, ability: NeutralAbility) -> Option<Aura> {
        if let Spell::Intrinsic { aura, .. } = *self {
            return aura;
        }
        let (whom, radius, water, breakable) = match *self {
            Spell::Aura(AuraSpell {
                whom,
                radius,
                water,
                breakable,
                ..
            }) => (whom, radius, water, breakable),
            Spell::Storm {
                radius, breakable, ..
            } => (Whom::Enemies, radius, false, breakable),
            _ => return None,
        };
        Some(Aura {
            growth_clock: None,
            whom,
            reaches: Reach::Living,
            radius,
            linger: rules::AURA_LINGER_TICKS,
            breakable,
            invulnerable: false,
            water,
            modifier: AuraModifier::Spell(ability),
        })
    }
}

/// The neutral ability of each [`AbilityId`], for those that name one.
const NEUTRAL_BY_ID: [Option<NeutralAbility>; ABILITY_COUNT] = {
    let mut by_id = [None; ABILITY_COUNT];
    let mut at = 0;
    while at < NEUTRAL_ABILITIES.len() {
        let entry = &NEUTRAL_ABILITIES[at];
        by_id[entry.def.id.0 as usize] = Some(entry.ability);
        at += 1;
    }
    by_id
};

/// One entry: the ability as any ability is, and what it does.
#[derive(Clone, Copy, Debug)]
pub struct NeutralAbilityDef {
    /// The ability the entry is for: its place in [`NEUTRAL_ABILITIES`].
    pub ability: NeutralAbility,
    /// The ability as any ability is, its id included.
    pub def: AbilityDef,
    /// The numbered cast animation named by the ability, when it has one.
    pub cast_animation_slot: Option<u8>,
    pub spell: Spell,
}

// Every ability row the generated table holds has an entry here: a patch that gives a unit an
// ability DotaOSS has no entry for fails the build.
const _: () = {
    let mut row = 0;
    while row < script::ABILITY_ROWS.len() {
        let mut at = 0;
        let mut found = false;
        while at < NEUTRAL_ABILITIES.len() {
            found |= crate::item_data::str_eq(
                NEUTRAL_ABILITIES[at].def.key,
                script::ABILITY_ROWS[row].key,
            );
            at += 1;
        }
        assert!(found, "a neutral ability of the script has no entry");
        row += 1;
    }
};

const _: () = {
    let mut at = 0;
    while at < NEUTRAL_ABILITIES.len() {
        let entry = &NEUTRAL_ABILITIES[at];
        assert!(entry.ability as usize == at);
        let casts = matches!(entry.spell, Spell::Cast { .. } | Spell::Uncast);
        assert!(entry.def.passive != casts);
        at += 1;
    }
};

/// A passive.
const fn passive() -> AbilityDef {
    AbilityDef {
        max_level: 4,
        ..BARE_ABILITY
    }
}

/// A passive with a cooldown, in seconds by level.
const fn passive_cooling(cooldown: &'static [u32]) -> AbilityDef {
    AbilityDef {
        cooldown,
        ..passive()
    }
}

/// An ability that is cast.
#[allow(clippy::too_many_arguments)]
const fn cast_range_of(ranges: &'static [i32]) -> crate::CastRange {
    if ranges.len() > 1 {
        crate::CastRange::Levels(ranges)
    } else {
        crate::CastRange::Base
    }
}

const fn cast(
    aim: Aim,
    at_an_enemy: bool,
    mana: &'static [i32],
    cooldown: &'static [u32],
    range: i32,
    point: u32,
    backswing: u32,
) -> AbilityDef {
    AbilityDef {
        aim,
        max_level: 4,
        passive: false,
        at_an_enemy,
        block: if at_an_enemy && matches!(aim, Aim::Unit) {
            crate::BlockTiming::Cast
        } else {
            crate::BlockTiming::Never
        },
        mana,
        cooldown,
        range,
        point,
        backswing,
        ..BARE_ABILITY
    }
}

const fn imported_neutral_def(
    id: AbilityId,
    script: &ScriptData,
    engine: AbilityDef,
) -> AbilityDef {
    let mut index = 0;
    while index < script::CAST_ROWS.len() {
        let row = &script::CAST_ROWS[index];
        if crate::item_data::str_eq(script.key, row.key) {
            let imported = crate::ability_from_data(id, row);
            let explicit_team = matches!(
                row.target_team,
                Some(
                    crate::TargetTeam::Enemy
                        | crate::TargetTeam::Friendly
                        | crate::TargetTeam::Both
                )
            );
            return AbilityDef {
                aim: if imported.behavior.has(crate::Behavior::VECTOR_TARGETING)
                    || imported.behavior.has(crate::Behavior::POINT)
                {
                    imported.aim
                } else {
                    engine.aim
                },
                at_an_enemy: if explicit_team {
                    imported.at_an_enemy
                } else {
                    engine.at_an_enemy
                },
                target_team: imported.target_team,
                targets: imported.targets,
                target_types: imported.target_types,
                target_flags: imported.target_flags,
                pierces: if row.pierces_immunity.is_some()
                    || matches!(imported.pierces, crate::Pierces::Yes)
                {
                    imported.pierces
                } else {
                    engine.pierces
                },
                duration: if imported.duration > 0 {
                    imported.duration
                } else {
                    engine.duration
                },
                ..engine
            };
        }
        index += 1;
    }
    engine
}

/// One entry, its ability carrying the aura its spell is, if it is one.
const fn entry(
    id: AbilityId,
    data: &'static ScriptData,
    ability: NeutralAbility,
    def: AbilityDef,
    spell: Spell,
) -> NeutralAbilityDef {
    let cast_animation_slot = match data.find("AbilityCastAnimationSlot") {
        Some(slots) => {
            let slot = slots[0].int();
            assert!(1 <= slot && slot <= 7);
            Some(slot as u8)
        }
        None => None,
    };
    let def = imported_neutral_def(id, data, def);
    NeutralAbilityDef {
        ability,
        cast_animation_slot,
        def: AbilityDef {
            id,
            key: data.key,
            behavior: data
                .behavior
                .and(def.behavior)
                .and(crate::Behavior::from_aim(def.aim).when(!def.passive)),
            breakable: data.find("IsBreakable").is_some() && data.breakable(),
            aura: spell.aura(ability),
            block: if matches!(
                spell,
                Spell::Cast {
                    act: Act::Bolt { .. }
                        | Act::Vex { .. }
                        | Act::Burn { .. }
                        | Act::Ricochet { .. },
                    ..
                }
            ) && matches!(def.block, crate::BlockTiming::Cast)
            {
                crate::BlockTiming::Impact
            } else {
                def.block
            },
            ..def
        }
        .finalized(),
        spell,
    }
}

/// An aura for its own side, reaching its script's `radius`.
const fn allies(data: &ScriptData, buff: Buff, effect: u16) -> Spell {
    Spell::Aura(AuraSpell::allies(data, buff, effect))
}

impl AuraSpell {
    /// An aura for its own side: one modifier whatever the sources, silenced by a Break when its
    /// script says `IsBreakable`, working anywhere.
    const fn allies(data: &ScriptData, buff: Buff, effect: u16) -> AuraSpell {
        AuraSpell {
            whom: Whom::Allies,
            radius: data.int("radius"),
            buff,
            effect: EffectId(effect),
            stacks: false,
            water: false,
            breakable: data.breakable(),
        }
    }
}

/// Families of casts that hold each other off.
const FROG_SPIKES: u8 = 0;
const GOLEM_BOULDER: u8 = 1;
const OGRE_SMASH: u8 = 2;

/// The hold the frogs' spikes put on each other (7.41: "all copies ... on
/// other neutral Boglets, Croakers, and Ancient Croakers within 1200 range
/// are put on 5s cooldown": their scripts' `neutral_shared_cooldown`). The
/// golems and the ogres "can't do it if recently other golem used this
/// ability", with no numbers given; the frogs' are used for them.
const fn hold(family: u8) -> Option<Shared> {
    Some(Shared {
        family,
        radius: script::FROGMEN_ARM_OF_THE_DEEP.int("neutral_shared_radius"),
        ms: script::FROGMEN_ARM_OF_THE_DEEP.ms("neutral_shared_cooldown"),
    })
}

/// When a Marshmage puts up its bubble.
const BUBBLE_WHEN: When = When::Think(CastRule {
    among: Among::Allies(Within::CastRange),
    needs: &[],
    marks: &[Mark::HurtBelow { pct: 50 }, Mark::Unmarked],
    pick: Pick::LeastHealthPct,
});

/// What a script row of an ability gives, by level: a list shorter than the four levels holds
/// its last number for the rest. Anything a row lacks that the code asks for fails the build:
/// the importer writes what a script leaves out into its row, with the reason (an override or a
/// default of its override file), so nothing is defaulted here.
impl ScriptData {
    /// The first level's number, whole.
    const fn int(&self, key: &str) -> i32 {
        self.first(key).int()
    }

    /// The first level's whole number when present in the VPK script, or `default` when omitted.
    const fn int_or(&self, key: &str, default: i32) -> i32 {
        match self.try_first(key) {
            Some(v) => v.int(),
            None => default,
        }
    }

    /// The first level's number of seconds, in milliseconds.
    const fn ms(&self, key: &str) -> i32 {
        self.first(key).0
    }

    /// Whole numbers, a level.
    const fn lv(&self, key: &str) -> FourLevels {
        self.lv_per(key, 1)
    }

    /// Seconds as milliseconds, a level.
    const fn lv_ms(&self, key: &str) -> FourLevels {
        self.lv_per(key, 1000)
    }

    /// `per_unit` of the result for each unit of the script's number, a level: a tenth of a
    /// point a second is `10`. Fails the build for a number that does not come out whole.
    const fn lv_per(&self, key: &str, per_unit: i32) -> FourLevels {
        let levels = self.value(key);
        let mut out = [0; 4];
        let mut level = 0;
        while level < 4 {
            let at = if level < levels.len() {
                level
            } else {
                levels.len() - 1
            };
            let scaled = levels[at].0 as i64 * per_unit as i64;
            assert!(
                scaled % 1000 == 0,
                "a number that is not whole in the unit asked"
            );
            out[level] = (scaled / 1000) as i32;
            level += 1;
        }
        out
    }

    /// The numbers of `key` in the row, if it has them: the one key a row may lack by design.
    const fn find(&self, key: &str) -> Option<&'static [Dec]> {
        let mut at = 0;
        while at < self.values.len() {
            if crate::item_data::str_eq(self.values[at].0, key) {
                return Some(self.values[at].1);
            }
            at += 1;
        }
        None
    }

    /// The hesitation the script gives a neutral before this cast, if it gives one.
    const fn chance(&self) -> Option<CastChance> {
        match (
            self.find("neutral_chance_to_cast"),
            self.find("neutral_cast_attempt_cooldown"),
        ) {
            (Some(pct), Some(wait)) => Some(CastChance {
                pct: pct[0].int(),
                wait_ms: wait[0].0,
            }),
            (None, None) => None,
            _ => panic!("a script gives a cast chance without its wait, or the wait without it"),
        }
    }

    /// Whether the script says `IsBreakable`: a Break silences the ability.
    const fn breakable(&self) -> bool {
        self.first("IsBreakable").0 == 1000
    }
}

/// `value`, which the build refuses unless it is above zero (a rate a slow falls by).
const fn positive(value: i32) -> i32 {
    assert!(value > 0, "a rate that is not above zero");
    value
}

/// `100` less each level's number.
const fn complement(values: FourLevels) -> FourLevels {
    lv(
        100 - values[0],
        100 - values[1],
        100 - values[2],
        100 - values[3],
    )
}

/// Each level's number, its sign reversed.
const fn negated(values: FourLevels) -> FourLevels {
    lv(-values[0], -values[1], -values[2], -values[3])
}

/// The whole numbers of a key of the row, one for each level it lists: a slice for an
/// [`AbilityDef`].
macro_rules! whole_levels {
    ($data:expr, $key:literal) => {{
        const LEVELS: &[Dec] = $data.value($key);
        &whole_array::<{ LEVELS.len() }>(LEVELS)
    }};
}

/// The cooldowns of a key of the row in ticks, one for each level it lists.
macro_rules! tick_levels {
    ($data:expr, $key:literal) => {{
        const LEVELS: &[Dec] = $data.value($key);
        &tick_array::<{ LEVELS.len() }>(LEVELS)
    }};
}

const fn whole_array<const N: usize>(levels: &[Dec]) -> [i32; N] {
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        out[level] = levels[level].int();
        level += 1;
    }
    out
}

const fn tick_array<const N: usize>(levels: &[Dec]) -> [u32; N] {
    let mut out = [0; N];
    let mut level = 0;
    while level < N {
        out[level] = levels[level].secs().ticks();
        level += 1;
    }
    out
}

/// An ability that is cast, as its script has it: its mana and cooldown a level, its cast range
/// (that of the fourth argument when given, else its `AbilityCastRange`, preserving multi-level
/// ranges via [`CastRange::Levels`]), cast point, and the backswing the scripts do not hold.
macro_rules! cast_of {
    ($data:expr, $aim:expr, $enemy:expr) => {{
        const RANGES: &[i32] = whole_levels!($data, "AbilityCastRange");
        AbilityDef {
            cast_range: cast_range_of(RANGES),
            ..cast(
                $aim,
                $enemy,
                whole_levels!($data, "AbilityManaCost"),
                tick_levels!($data, "AbilityCooldown"),
                RANGES[0],
                $data.ms("AbilityCastPoint") as u32,
                $data.ms("AbilityCastBackswing") as u32,
            )
        }
    }};
    ($data:expr, $aim:expr, $enemy:expr, $range:expr) => {
        cast(
            $aim,
            $enemy,
            whole_levels!($data, "AbilityManaCost"),
            tick_levels!($data, "AbilityCooldown"),
            $range,
            $data.ms("AbilityCastPoint") as u32,
            $data.ms("AbilityCastBackswing") as u32,
        )
    };
}

const fn count(value: i32) -> u8 {
    assert!(
        value >= 0 && value <= u8::MAX as i32,
        "neutral cast count is out of range"
    );
    value as u8
}

/// An entry over the row of its script, `D`.
macro_rules! ab {
    ($id:expr, $data:path, $name:ident, $def:expr, $spell:expr $(,)?) => {{
        const D: &ScriptData = &$data;
        entry(AbilityId($id), D, N::$name, $def, $spell)
    }};
}

macro_rules! passive_ab {
    ($id:expr, $data:path, $name:ident, $spell:expr $(,)?) => {
        ab!($id, $data, $name, passive(), $spell)
    };
}

macro_rules! uncast_ab {
    ($id:expr, $data:path, $name:ident, $aim:expr, $enemy:expr $(,)?) => {
        ab!($id, $data, $name, cast_of!(D, $aim, $enemy), Spell::Uncast)
    };
}

macro_rules! cast_ab {
    ($id:expr, $data:path, $name:ident, $aim:expr, $enemy:expr, $act:expr, $when:expr $(,)?) => {
        ab!(
            $id,
            $data,
            $name,
            cast_of!(D, $aim, $enemy),
            Spell::Cast {
                act: $act,
                when: $when,
                shared: None,
                chance: D.chance(),
            },
        )
    };
    ($id:expr, $data:path, $name:ident, $aim:expr, $enemy:expr, $act:expr, $when:expr, shared: $shared:expr $(,)?) => {
        ab!(
            $id,
            $data,
            $name,
            cast_of!(D, $aim, $enemy),
            Spell::Cast {
                act: $act,
                when: $when,
                shared: $shared,
                chance: D.chance(),
            },
        )
    };
}

macro_rules! allies_aura {
    ($id:expr, $data:path, $name:ident, $effect:expr, $stat:ident, $key:literal) => {
        passive_ab!(
            $id,
            $data,
            $name,
            allies(D, Buff::of(Stat::$stat, D.lv($key)), $effect)
        )
    };
}

use NeutralAbility as N;

const RESERVED_89: ScriptData = ScriptData {
    behavior: crate::Behavior::NONE,
    key: "bota_kobold_disarm_passive",
    values: &[],
};

/// Every neutral ability, in the order of [`NeutralAbility`].
pub const NEUTRAL_ABILITIES: &[NeutralAbilityDef] = &[
    passive_ab!(
        17,
        script::KOBOLD_TUNNELER_PROSPECTING,
        ProspectingAura,
        allies(D, Buff::EMPTY, 134)
    ),
    passive_ab!(18, script::NEUTRAL_UPGRADE, NeutralUpgrade, Spell::Upgrade),
    ab!(
        19,
        script::RETIRED_KOBOLD_DISARM,
        StealWeapon,
        passive_cooling(tick_levels!(D, "AbilityCooldown")),
        Spell::Strike(Strike::Disarm {
            hits: D.int("hits") as u8,
            ms: D.lv_ms("duration"),
            counter: EffectId(25),
        })
    ),
    allies_aura!(
        20,
        script::KOBOLD_TASKMASTER_SPEED_AURA,
        SpeedAura,
        26,
        MovePct,
        "bonus_movement_speed"
    ),
    // Retired by Dota 7.42, frozen at its last live values (the importer's retired table): the
    // key `berserker_troll_break` names another ability in the new scripts.
    ab!(
        21,
        script::RETIRED_BERSERKER_TROLL_BREAK,
        Break,
        passive_cooling(tick_levels!(D, "AbilityCooldown")),
        Spell::Strike(Strike::Break {
            ms: D.ms("duration")
        })
    ),
    passive_ab!(22, script::CREEP_PIERCING, Piercing, Spell::Piercing),
    cast_ab!(
        23,
        script::FOREST_TROLL_HIGH_PRIEST_HEAL,
        Heal,
        Aim::Unit,
        false,
        Act::Heal {
            health: D.lv("health"),
        },
        When::Think(CastRule {
            among: Among::Allies(Within::CastRange),
            needs: &[],
            marks: &[Mark::HurtBelow { pct: 100 }],
            pick: Pick::LeastHealthPct,
        })
    ),
    allies_aura!(
        24,
        script::FOREST_TROLL_HIGH_PRIEST_HEAL_AMP_AURA,
        HealAmplificationAura,
        222,
        OutgoingHealAmpPct,
        "heal_amp"
    ),
    passive_ab!(
        25,
        script::GNOLL_ASSASSIN_ENVENOMED_WEAPON,
        EnvenomedWeapon,
        Spell::Strike(Strike::Lay {
            buff: Buff::of(Stat::RegenCutPct, D.lv("regen_reduction")),
            effect: EffectId(27),
            hero_ms: D.ms("hero_duration"),
            other_ms: D.ms("non_hero_duration"),
            dps: D.lv("damage_per_second"),
        })
    ),
    cast_ab!(
        26,
        script::FEL_BEAST_HAUNT,
        Vex,
        Aim::Unit,
        true,
        Act::Vex {
            speed: D.lv("projectile_speed"),
            ms: D.ms("duration"),
        },
        When::Manual
    ),
    passive_ab!(
        27,
        script::GHOST_FROST_ATTACK,
        FrostAttack,
        Spell::Strike(Strike::Lay {
            buff: chill(D.lv("movespeed_slow"), D.lv("attackspeed_slow")),
            effect: EffectId(28),
            hero_ms: D.ms("duration"),
            other_ms: D.ms("duration"),
            dps: all(0),
        })
    ),
    cast_ab!(
        28,
        script::HARPY_SCOUT_TAKE_OFF,
        TakeOff,
        Aim::Own,
        false,
        Act::TakeOff {
            move_penalty_pct: D.lv("move_speed_penalty"),
            mana_per_sec: D.int("cost_per_second"),
        },
        When::Manual
    ),
    cast_ab!(
        29,
        script::HARPY_STORM_CHAIN_LIGHTNING,
        ChainLightning,
        Aim::Unit,
        true,
        Act::Chain {
            damage: D.lv("initial_damage"),
            targets: D.int("max_targets") as u8,
            radius: D.int("jump_range"),
            delay_ms: D.ms("jump_delay"),
            keep_pct: complement(D.lv("damage_percent_loss")),
        },
        When::Think(CastRule {
            among: Among::Foes(Within::CastRange),
            needs: &[],
            marks: &[Mark::HpBelow { hp: 330 }, Mark::AttacksCaster],
            pick: Pick::LeastHp,
        })
    ),
    passive_ab!(
        30,
        script::MUDGOLEM_CLOAK_AURA,
        CloakAura,
        allies(
            D,
            Buff::two(
                Stat::MagicResistPct,
                D.lv("bonus_magical_armor"),
                Stat::MagicResistCreepPct,
                D.lv("bonus_magical_armor_creeps"),
            ),
            29,
        )
    ),
    cast_ab!(
        31,
        script::CENTAUR_KHAN_WAR_STOMP,
        WarStomp,
        Aim::Own,
        false,
        Act::Stomp {
            growth: None,
            other_pct: 100,
            radius: D.lv("radius"),
            damage: D.lv("AbilityDamage"),
            kind: DamageKind::Magical,
            hero_ms: D.lv_ms("hero_stun_duration"),
            other_ms: D.lv_ms("non_hero_stun_duration"),
            then: Then::Stun,
        },
        When::Think(CastRule::on_itself(&[Need::Crowd {
            radius: 250,
            at_least: 2,
            heroes: 0,
            on_it: false,
        }]))
    ),
    cast_ab!(
        32,
        script::GIANT_WOLF_INTIMIDATE,
        Intimidate,
        Aim::Own,
        false,
        Act::Stomp {
            growth: None,
            other_pct: 100,
            radius: D.lv("radius"),
            damage: all(0),
            kind: DamageKind::Magical,
            hero_ms: D.lv_ms("duration"),
            other_ms: D.lv_ms("duration"),
            then: Then::Wear {
                buff: Buff::of(Stat::OutgoingAttackPct, negated(D.lv("damage_reduction"))),
                effect: EffectId(30),
            },
        },
        When::Think(CastRule {
            among: Among::Foes(Within::Radius(300)),
            needs: &[Need::HurtBelow { pct: 51 }],
            marks: &[],
            pick: Pick::Nearest,
        })
    ),
    passive_ab!(
        33,
        script::ALPHA_WOLF_CRITICAL_STRIKE,
        CriticalStrike,
        Spell::Strike(Strike::Crit {
            chance_pct: D.int("crit_chance"),
            mult_pct: D.lv("crit_mult"),
            magic: false,
            targets: ProcTargets::Any,
        })
    ),
    allies_aura!(
        34,
        script::ALPHA_WOLF_COMMAND_AURA,
        PackleadersAura,
        31,
        DamagePct,
        "bonus_damage_pct"
    ),
    cast_ab!(
        35,
        script::SATYR_TRICKSTER_PURGE,
        Purge,
        Aim::Unit,
        true,
        Act::Purge {
            start_pct: D.int("base_slow"),
            rate: positive(D.int("purge_rate")),
            ms: D.ms("duration"),
        },
        When::Think(CastRule {
            among: Among::Foes(Within::Radius(500)),
            needs: &[],
            marks: &[Mark::Hero, Mark::Buffed, Mark::InCastRange],
            pick: Pick::Nearest,
        })
    ),
    cast_ab!(
        36,
        script::SATYR_SOULSTEALER_MANA_BURN,
        ManaBurn,
        Aim::Unit,
        true,
        Act::ManaBurn {
            base: D.lv("burn_amount"),
            int_milli: D.lv_per("int_multiplier", 1000),
        },
        When::Think(CastRule {
            among: Among::Foes(Within::CastRange),
            needs: &[],
            marks: &[Mark::Hero],
            pick: Pick::Nearest,
        })
    ),
    passive_ab!(
        37,
        script::FOREST_TROLL_HIGH_PRIEST_MANA_AURA,
        ManaAura,
        allies(
            D,
            Buff::of(Stat::ManaRegen, D.lv_per("mana_regen", 100)),
            32
        )
    ),
    cast_ab!(
        38,
        script::SATYR_HELLCALLER_SHOCKWAVE,
        Shockwave,
        Aim::Point,
        true,
        Act::Shockwave {
            distance: D.int("distance"),
            speed: D.int("speed"),
            start_radius: D.int("radius_start"),
            end_radius: D.int("radius_end"),
            damage: D.lv("AbilityDamage"),
        },
        When::Think(CastRule::on_held(&[Mark::InCastRange]))
    ),
    passive_ab!(
        39,
        script::SATYR_HELLCALLER_UNHOLY_AURA,
        UnholyAura,
        allies(D, Buff::of(Stat::HpRegen, D.lv_per("health_regen", 10)), 33)
    ),
    cast_ab!(40, script::OGRE_BRUISER_OGRE_SMASH, OgreSmash, Aim::Point, true, Act::Smash {
                    reach: D.int("reach"),
                    radius: D.lv("radius"),
                    damage: D.lv("damage"),
                    current_pct: D.int("damage_pct"),
                    ms: D.ms("hero_stun_duration"),
                }, When::Think(CastRule {
                    among: Among::Foes(Within::Radius(400)),
                    needs: &[Need::HurtBelow { pct: 70 }],
                    marks: &[],
                    pick: Pick::Nearest,
                }), shared: hold(OGRE_SMASH)),
    cast_ab!(
        41,
        script::OGRE_MAGI_FROST_ARMOR,
        IceArmor,
        Aim::Unit,
        false,
        Act::IceArmor {
            armor: D.lv("armor_bonus"),
            ms: D.ms("duration"),
        },
        When::Think(CastRule {
            among: Among::Allies(Within::CastRange),
            needs: &[],
            marks: &[],
            pick: Pick::Nearest,
        })
    ),
    cast_ab!(42, script::MUD_GOLEM_HURL_BOULDER, HurlBoulder, Aim::Unit, true, Act::Bolt {
                    speed: D.int("speed"),
                    hero_damage: D.int("damage"),
                    other_damage: D.int("damage_creeps"),
                    ms: D.ms("duration"),
                    root: false,
                }, When::Think(CastRule {
                    among: Among::Foes(Within::CastRange),
                    needs: &[],
                    marks: &[Mark::HpBelow { hp: 300 }],
                    pick: Pick::LeastHp,
                }), shared: hold(GOLEM_BOULDER)),
    passive_ab!(
        43,
        script::MUD_GOLEM_ROCK_DESTROY,
        ShardSplit,
        Spell::Throe(Throe::Split {
            kind: NeutralKind::MudGolemSplit,
            count: D.lv("shard_amount"),
            hp: D.lv("shard_health"),
            damage: D.lv("shard_damage"),
            life_ms: D.ms("shard_duration"),
            radius: D.int("radius"),
            slow_pct: -D.int("movespeed"),
            slow_ms: D.ms("duration"),
            effect: EffectId(34),
        })
    ),
    passive_ab!(
        44,
        script::CENTAUR_KHAN_ENDURANCE_AURA,
        SwiftnessAura,
        allies(
            D,
            Buff::of(Stat::AttackSpeed, D.lv("bonus_attack_speed")),
            35
        )
    ),
    passive_ab!(
        45,
        script::FURBOLG_ENRAGE_ATTACK_SPEED,
        DeathThroeRush,
        Spell::Throe(Throe::Rouse {
            radius: D.int("radius"),
            ms: D.ms("duration"),
            buff: Buff::of(Stat::AttackSpeed, D.lv("bonus_aspd")),
            effect: EffectId(36),
        })
    ),
    cast_ab!(
        46,
        script::POLAR_FURBOLG_URSA_WARRIOR_THUNDER_CLAP,
        ThunderClap,
        Aim::Own,
        false,
        Act::Stomp {
            growth: None,
            other_pct: 100,
            radius: D.lv("radius"),
            damage: D.lv("AbilityDamage"),
            kind: DamageKind::Magical,
            hero_ms: D.lv_ms("duration"),
            other_ms: D.lv_ms("duration"),
            then: Then::Wear {
                buff: chill(D.lv("movespeed_slow"), D.lv("attackspeed_slow")),
                effect: EffectId(37),
            },
        },
        When::Think(CastRule::on_itself(&[Need::Crowd {
            radius: 300,
            at_least: 2,
            heroes: 0,
            on_it: false,
        }]))
    ),
    passive_ab!(
        47,
        script::FURBOLG_ENRAGE_DAMAGE,
        DeathThroePower,
        Spell::Throe(Throe::Rouse {
            radius: D.int("radius"),
            ms: D.ms("duration"),
            buff: Buff::of(Stat::DamagePct, D.lv("bonus_dmg_pct")),
            effect: EffectId(38),
        })
    ),
    ab!(
        48,
        script::ENRAGED_WILDKIN_TORNADO,
        Tornado,
        cast_of!(D, Aim::Point, true),
        Spell::Cast {
            act: Act::Tornado {
                kind: NeutralKind::WildkinTornado,
                life_ms: D.ms("duration"),
                speed: D.lv("tornado_base_movespeed"),
            },
            when: When::MateFalls {
                kind: NeutralKind::EnragedWildkin,
                chance_pct: D.int("neutral_chance_to_cast"),
            },
            shared: None,
            chance: None,
        }
    ),
    cast_ab!(
        49,
        script::ENRAGED_WILDKIN_HURRICANE,
        Hurricane,
        Aim::Unit,
        true,
        Act::Push {
            distance: D.int("distance"),
            speed: D.int("speed"),
        },
        When::Think(CastRule::on_held(&[
            Mark::Hero,
            Mark::InCastRange,
            Mark::Chasing { radius: 1200 },
        ]))
    ),
    allies_aura!(
        50,
        script::ENRAGED_WILDKIN_TOUGHNESS_AURA,
        ToughnessAura,
        39,
        Armor,
        "bonus_armor"
    ),
    cast_ab!(
        51,
        script::DARK_TROLL_WARLORD_ENSNARE,
        Ensnare,
        Aim::Unit,
        true,
        Act::Bolt {
            speed: D.int("net_speed"),
            hero_damage: 0,
            other_damage: 0,
            ms: D.ms("duration"),
            root: true,
        },
        When::Think(CastRule::on_held(&[
            Mark::Hero,
            Mark::InCastRange,
            Mark::RivalNear { radius: 1200 },
        ]))
    ),
    cast_ab!(
        52,
        script::DARK_TROLL_WARLORD_RAISE_DEAD,
        RaiseDead,
        Aim::Own,
        false,
        Act::Summon {
            kind: NeutralKind::SkeletonWarrior,
            count: D.int("skeletons_created") as u8,
            hp: D.lv("skeletons_health"),
            damage: D.lv("skeletons_damage"),
            life_ms: D.ms("duration"),
        },
        When::Think(CastRule {
            among: Among::Held,
            needs: &[Need::HurtBelow { pct: 50 }],
            marks: &[],
            pick: Pick::First,
        })
    ),
    uncast_ab!(
        53,
        script::RETIRED_WARPINE_RAIDER_SEED_SHOT,
        SeedShot,
        Aim::Unit,
        true
    ),
    passive_ab!(
        54,
        script::BLACK_DRAKE_MAGIC_AMPLIFICATION_AURA,
        MagicAmplificationAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Enemies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::SpellAmpTakenPct, D.lv("spell_amp")),
            effect: EffectId(40),
            stacks: false,
            water: false,
            breakable: D.breakable(),
        })
    ),
    uncast_ab!(
        55,
        script::RETIRED_BLACK_DRAGON_FIREBALL,
        Fireball,
        Aim::Point,
        true
    ),
    passive_ab!(
        56,
        script::BLACK_DRAGON_SPLASH_ATTACK,
        SplashAttack,
        Spell::Strike(Strike::Splash {
            radius: D.int("range"),
            pct: D.int("damage_percent"),
        })
    ),
    passive_ab!(
        57,
        script::BLACK_DRAGON_DRAGONHIDE_AURA,
        DragonhideAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Allies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::Armor, D.lv("bonus_armor")),
            effect: EffectId(41),
            stacks: true,
            water: false,
            breakable: D.breakable(),
        })
    ),
    passive_ab!(
        58,
        script::ANCIENT_ROCK_GOLEM_WEAKENING_AURA,
        WeakeningAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Enemies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::Armor, negated(D.lv("armor_reduction"))),
            effect: EffectId(42),
            stacks: false,
            water: false,
            breakable: D.breakable(),
        })
    ),
    passive_ab!(
        59,
        script::GRANITE_GOLEM_HP_AURA,
        GraniteAura,
        Spell::Aura(AuraSpell::allies(
            D,
            Buff::of(Stat::MaxHpPct, D.lv("bonus_hp")),
            43
        ))
    ),
    passive_ab!(
        60,
        script::BIG_THUNDER_LIZARD_WARDRUMS_AURA,
        WarDrumsAura,
        allies(
            D,
            Buff::two(
                Stat::AttackSpeed,
                D.lv("speed_bonus"),
                Stat::AccuracyPct,
                D.lv("accuracy"),
            ),
            44,
        )
    ),
    cast_ab!(
        61,
        script::BIG_THUNDER_LIZARD_SLAM,
        Slam,
        Aim::Own,
        false,
        Act::Pulses {
            reach: 0,
            radius: D.int("base_radius"),
            radius_step: D.int("radius_increment_per_pulse"),
            damage: D.lv("AbilityDamage"),
            count: count(D.int("pulse_count")),
            interval_ms: D.ms("pulse_interval"),
            slow: chill(D.lv("movespeed_slow"), D.lv("attack_slow_tooltip")),
            slow_ms: D.ms("duration"),
            effect: EffectId(45),
        },
        When::Think(CastRule::on_itself(&[
            Need::Swinging,
            Need::Crowd {
                radius: 350,
                at_least: 3,
                heroes: 0,
                on_it: true,
            },
        ]))
    ),
    cast_ab!(
        62,
        script::BIG_THUNDER_LIZARD_FRENZY,
        Frenzy,
        Aim::Unit,
        false,
        Act::Enrage {
            buff: Buff::of(Stat::AttackSpeed, D.lv("attackspeed_bonus")),
            effect: EffectId(46),
            ms: D.ms("duration"),
        },
        When::Think(CastRule::on_itself(&[Need::Fighting]))
    ),
    allies_aura!(
        63,
        script::FROSTBITTEN_GOLEM_TIME_WARP_AURA,
        TimeWarpAura,
        47,
        CooldownPct,
        "bonus_cdr"
    ),
    cast_ab!(
        64,
        script::ICE_SHAMAN_INCENDIARY_BOMB,
        IcefireBomb,
        Aim::Unit,
        true,
        Act::Burn {
            speed: 1200,
            dps: D.lv("burn_damage"),
            ms: D.ms("duration"),
            building_pct: D.int("building_damage_pct"),
        },
        When::Think(CastRule {
            among: Among::Foes(Within::CastRange),
            needs: &[],
            marks: &[Mark::HurtBelow { pct: 90 }],
            pick: Pick::Nearest,
        })
    ),
    passive_ab!(
        65,
        script::SPAWNLORD_AURA,
        ProwlerAura,
        allies(
            D,
            Buff::two(
                Stat::LifestealPct,
                D.lv("lifesteal"),
                Stat::HpRegen,
                D.lv_per("hp_regen", 10),
            ),
            48,
        )
    ),
    cast_ab!(
        66,
        script::SPAWNLORD_MASTER_STOMP,
        Desecrate,
        Aim::Own,
        false,
        Act::Stomp {
            growth: None,
            other_pct: 100,
            radius: D.lv("radius"),
            damage: D.lv("damage"),
            kind: DamageKind::Physical,
            hero_ms: D.lv_ms("duration"),
            other_ms: D.lv_ms("duration"),
            then: Then::Wear {
                buff: Buff::of(Stat::BaseArmorPct, negated(D.lv("armor_reduction_pct"))),
                effect: EffectId(49),
            },
        },
        When::Think(CastRule::on_itself(&[Need::Crowd {
            radius: 300,
            at_least: 3,
            heroes: 0,
            on_it: false,
        }]))
    ),
    ab!(
        67,
        script::SPAWNLORD_MASTER_FREEZE,
        Petrify,
        passive_cooling(tick_levels!(D, "AbilityCooldown")),
        Spell::Strike(Strike::Petrify {
            below_pct: D.int("health_threshold_pct"),
            ms: D.lv_ms("duration"),
            dps: D.int("damage"),
            effect: EffectId(50),
        })
    ),
    passive_ab!(
        68,
        script::FROGMEN_RIVERBORN_AURA,
        RiverbornAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Allies,
            radius: D.int("radius"),
            buff: Buff::two(
                Stat::MovePct,
                D.lv("bonus_movement_speed"),
                Stat::OutgoingPct,
                D.lv("bonus_outgoing_damage"),
            ),
            effect: EffectId(51),
            stacks: false,
            water: true,
            breakable: D.breakable(),
        })
    ),
    cast_ab!(69, script::FROGMEN_ARM_OF_THE_DEEP, ArmOfTheDeep, Aim::Point, true, Act::Spikes {
                    speed: D.int("speed"),
                    lines: 1,
                    spread_deg: 0,
                    length: D.int("range"),
                    width: D.int("projectile_width"),
                    damage: D.lv("damage"),
                    afflicts: Afflicts::Stun,
                    ms: D.lv_ms("duration"),
                }, When::Think(CastRule {
                    among: Among::Held,
                    needs: &[Need::Crowd {
                        radius: 2 * D.int("range"),
                        at_least: 3,
                        heroes: 0,
                        on_it: false,
                    }],
                    marks: &[Mark::InCastRange],
                    pick: Pick::First,
                }), shared: hold(FROG_SPIKES)),
    cast_ab!(70, script::FROGMEN_TENDRILS_OF_THE_DEEP, TendrilsOfTheDeep, Aim::Point, true, Act::Spikes {
                    speed: D.int("speed"),
                    lines: 2,
                    spread_deg: 2 * D.int("yaw_offset"),
                    length: D.int("range"),
                    width: D.int("projectile_width"),
                    damage: D.lv("damage"),
                    afflicts: Afflicts::Stun,
                    ms: D.lv_ms("duration"),
                }, When::Think(CastRule {
                    among: Among::Held,
                    needs: &[Need::Crowd {
                        radius: 2 * D.int("range"),
                        at_least: 3,
                        heroes: 0,
                        on_it: false,
                    }],
                    marks: &[Mark::InCastRange],
                    pick: Pick::First,
                }), shared: hold(FROG_SPIKES)),
    ab!(
        71,
        script::FROGMEN_CONGREGATION_OF_THE_DEEP,
        CongregationsOfTheDeep,
        cast_of!(D, Aim::Own, false, D.int("range")),
        Spell::Cast {
            act: Act::Spikes {
                speed: D.int("speed"),
                lines: D.int("projectile_count") as u8,
                spread_deg: D.int("spread_angle"),
                length: D.int("range"),
                width: D.int("projectile_width"),
                damage: D.lv("damage"),
                afflicts: Afflicts::Stun,
                ms: D.lv_ms("duration"),
            },
            when: When::Think(CastRule {
                among: Among::Held,
                needs: &[Need::Crowd {
                    radius: 2 * D.int("range"),
                    at_least: 3,
                    heroes: 0,
                    on_it: false,
                }],
                marks: &[Mark::InCastRange],
                pick: Pick::First,
            }),
            shared: hold(FROG_SPIKES),
            chance: D.chance(),
        }
    ),
    cast_ab!(
        72,
        script::FROGMEN_WATER_BUBBLE_SMALL,
        WaterBubbleSmall,
        Aim::Unit,
        false,
        Act::Bubble {
            absorb: D.lv("damage_absorb"),
            ms: D.ms("duration"),
            heal_pct: D.int_or("heal_pct", 0),
            radius: D.int_or("radius", 0),
        },
        BUBBLE_WHEN
    ),
    cast_ab!(
        73,
        script::FROGMEN_WATER_BUBBLE_MEDIUM,
        WaterBubbleMedium,
        Aim::Unit,
        false,
        Act::Bubble {
            absorb: D.lv("damage_absorb"),
            ms: D.ms("duration"),
            heal_pct: D.int("heal_pct"),
            radius: D.int_or("radius", 0),
        },
        BUBBLE_WHEN
    ),
    cast_ab!(
        74,
        script::FROGMEN_WATER_BUBBLE_LARGE,
        WaterBubbleLarge,
        Aim::Unit,
        false,
        Act::Bubble {
            absorb: D.lv("damage_absorb"),
            ms: D.ms("duration"),
            heal_pct: D.int("heal_pct"),
            radius: D.int("radius"),
        },
        BUBBLE_WHEN
    ),
    passive_ab!(
        75,
        script::HILL_TROLL_RALLY,
        Rally,
        Spell::Aura(AuraSpell {
            whom: Whom::Allies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::Damage, D.lv("damage_bonus")),
            effect: EffectId(52),
            stacks: true,
            water: false,
            breakable: D.breakable(),
        })
    ),
    passive_ab!(
        76,
        script::TORNADO_TEMPEST,
        Tempest,
        Spell::Storm {
            radius: D.int("far_radius"),
            near_radius: D.int("near_radius"),
            near_dps: D.int("near_damage"),
            far_dps: D.int("far_damage"),
            period_ms: D.ms("tick_rate"),
            buff: chill(D.lv("movespeed_slow"), D.lv("attackspeed_slow")),
            effect: EffectId(53),
            breakable: D.breakable(),
        }
    ),
    entry(
        AbilityId(80),
        &crate::roshan_data::ROSHAN_INHERENT_BUFFS,
        NeutralAbility::StrengthOfTheImmortal,
        AbilityDef {
            max_level: 1,
            hidden: true,
            pierces: crate::Pierces::Yes,
            ..passive()
        },
        Spell::Intrinsic {
            moving: Some(&crate::ROSHAN_MIGRATION),
            buff: Buff::of(Stat::IllusionAttackReductionPct, all(80)),
            effect: EffectId(83),
            aura: None,
        },
    ),
    entry(
        AbilityId(81),
        &crate::roshan_data::ROSHAN_DEVOTION,
        NeutralAbility::Devotion,
        AbilityDef {
            max_level: 1,
            hidden: true,
            ..passive()
        },
        Spell::Intrinsic {
            moving: None,
            buff: Buff::of(
                Stat::SlowResistPct,
                all(crate::roshan_data::ROSHAN_DEVOTION
                    .first("slow_resistance")
                    .int()),
            ),
            effect: EffectId(84),
            aura: Some(crate::ROSHAN_ARMOR_AURA),
        },
    ),
    entry(
        AbilityId(82),
        &crate::roshan_data::ROSHAN_SPELL_BLOCK,
        NeutralAbility::SpellBlock,
        AbilityDef {
            max_level: 1,
            cooldown: &[crate::roshan_data::ROSHAN_SPELL_BLOCK
                .first("AbilityCooldown")
                .secs()
                .ticks()],
            ..passive()
        },
        Spell::Block {
            buff: Buff::of(
                Stat::StatusResistPct,
                all(crate::roshan_data::ROSHAN_SPELL_BLOCK
                    .first("status_resistance")
                    .int()),
            ),
            effect: EffectId(85),
            breakable: false,
        },
    ),
    entry(
        AbilityId(83),
        &crate::roshan_data::ROSHAN_BASH,
        N::Bash,
        AbilityDef {
            max_level: 1,
            pierces: crate::Pierces::Yes,
            ..passive()
        },
        Spell::Strike(Strike::Bash {
            chance_pct: crate::roshan_data::ROSHAN_BASH.first("bash_chance").int(),
            damage: all(crate::roshan_data::ROSHAN_BASH.first("bonus_damage").int()),
            stun_ms: all(crate::roshan_data::ROSHAN_BASH.first("stun_duration").0),
            effect: EffectId::BASHED,
            rolls_at: ProcTargets::NoWards,
            lands_on: ProcTargets::NoWards,
        }),
    ),
    entry(
        AbilityId(84),
        &crate::roshan_data::ROSHAN_SLAM,
        N::RoshanSlam,
        AbilityDef {
            max_level: 1,
            ..cast(
                Aim::Own,
                false,
                &[0],
                &[crate::roshan_data::ROSHAN_SLAM
                    .first("AbilityCooldown")
                    .secs()
                    .ticks()],
                0,
                crate::roshan_data::ROSHAN_SLAM.first("AbilityCastPoint").0 as u32,
                570,
            )
        },
        Spell::Cast {
            act: Act::Stomp {
                radius: all(crate::roshan_data::ROSHAN_SLAM.first("radius").int()),
                damage: all(crate::roshan_data::ROSHAN_SLAM.first("damage").int()),
                growth: Some(crate::DamageGrowth {
                    per_step: all(crate::roshan_data::ROSHAN_SLAM.first("damage_growth").int()),
                    clock: crate::GrowthClock::per_minute(dotaoss_proto::TickRate::DOTA),
                }),
                other_pct: 100
                    + crate::roshan_data::ROSHAN_SLAM
                        .first("damage_bonus_creeps")
                        .int(),
                kind: DamageKind::Magical,
                hero_ms: all(crate::roshan_data::ROSHAN_SLAM.first("slow_duration").0),
                other_ms: all(crate::roshan_data::ROSHAN_SLAM.first("slow_duration").0),
                then: Then::Wear {
                    buff: chill(
                        all(-crate::roshan_data::ROSHAN_SLAM.first("slow_amount").int()),
                        all(-crate::roshan_data::ROSHAN_SLAM.first("slow_amount").int()),
                    ),
                    effect: EffectId(86),
                },
            },
            when: When::Think(CastRule::on_itself(&[Need::Crowd {
                radius: 350,
                at_least: 3,
                heroes: 1,
                on_it: false,
            }])),
            shared: None,
            chance: None,
        },
    ),
    entry(
        AbilityId(85),
        &crate::roshan_data::ROSHAN_REVENGEROAR,
        N::RevengeRoar,
        AbilityDef {
            behavior: (cast(
                Aim::Own,
                false,
                &[0],
                &[crate::roshan_data::ROSHAN_REVENGEROAR
                    .first("AbilityCooldown")
                    .secs()
                    .ticks()],
                0,
                0,
                crate::roshan_data::ROSHAN_REVENGEROAR.ms("AbilityCastBackswing") as u32,
            ))
            .behavior
            .and(crate::Behavior::IMMEDIATE)
            .and(crate::Behavior::IGNORE_SILENCE),
            max_level: 1,
            cast_while_stunned: true,
            ..cast(
                Aim::Own,
                false,
                &[0],
                &[crate::roshan_data::ROSHAN_REVENGEROAR
                    .first("AbilityCooldown")
                    .secs()
                    .ticks()],
                0,
                0,
                crate::roshan_data::ROSHAN_REVENGEROAR.ms("AbilityCastBackswing") as u32,
            )
        },
        Spell::Cast {
            when: When::Think(CastRule::on_itself(&[
                Need::HurtBelow { pct: 85 },
                Need::PreviousKillerHero { radius: 800 },
            ])),
            act: Act::Roar(&ROSHAN_ROAR),
            shared: None,
            chance: None,
        },
    ),
    entry(
        AbilityId(86),
        &crate::roshan_data::ROSHAN_GRAB,
        N::GrabAndThrow,
        AbilityDef {
            max_level: 1,
            pierces: crate::Pierces::Yes,
            block: crate::BlockTiming::Cast,
            duration: crate::roshan_data::ROSHAN_GRAB
                .first("channel_time")
                .secs()
                .ticks(),
            targets: crate::TargetFilter::of(&[dotaoss_proto::UnitKind::Hero], false),
            ..cast(
                Aim::Unit,
                true,
                &[0],
                &[crate::roshan_data::ROSHAN_GRAB
                    .first("AbilityCooldown")
                    .secs()
                    .ticks()],
                crate::roshan_data::ROSHAN_GRAB
                    .first("AbilityCastRange")
                    .int(),
                crate::roshan_data::ROSHAN_GRAB.first("AbilityCastPoint").0 as u32,
                530,
            )
        },
        Spell::Cast {
            when: When::Think(CastRule {
                among: Among::Foes(Within::Radius(
                    crate::roshan_data::ROSHAN_GRAB.first("cast_range").int(),
                )),
                needs: &[Need::Migrating],
                marks: &[Mark::RealHero],
                pick: Pick::Nearest,
            }),
            act: Act::Grab(&ROSHAN_THROW),
            shared: None,
            chance: None,
        },
    ),
    cast_ab!(88, script::MUD_GOLEM_HURL_BIG_BOULDER, HurlBigBoulder, Aim::Point, true, Act::Boulder {
                    min_ms: D.ms("min_travel_time"),
                    max_ms: D.ms("max_travel_time"),
                    radius: D.int("impact_radius"),
                    damage: D.lv("base_damage"),
                    kind: DamageKind::Physical,
                    ms: D.lv_ms("stun_duration"),
                }, When::Think(CastRule::on_held(&[Mark::InCastRange])), shared: hold(GOLEM_BOULDER)),
    entry(
        AbilityId(89),
        &RESERVED_89,
        N::Reserved89,
        AbilityDef {
            retired: true,
            ..passive()
        },
        Spell::Idle,
    ),
    ab!(
        90,
        script::RADIGULL_EGGSTREMISM,
        Eggstremism,
        cast_of!(D, Aim::Point, true),
        Spell::Cast {
            act: Act::Eggs(Eggs {
                count: D.int("egg_count"),
                distance: D.int("egg_distance"),
                spread_degrees: D.int("egg_spread_angle"),
                fuse_ms: D.ms("fuse_duration"),
                damage: D.lv("damage"),
                radius: D.lv("radius"),
                silence_ms: D.ms("slow_duration"),
            }),
            when: When::Think(CastRule {
                among: Among::Held,
                needs: &[Need::HurtBelow {
                    pct: D.int("health_threshold_pct")
                }],
                marks: &[Mark::InCastRange],
                pick: Pick::First,
            }),
            shared: None,
            chance: D.chance(),
        }
    ),
    // Odobenus Blight: attacks reduce the target's armor for a while.
    ab!(
        91,
        script::ODOBENUS_BLIGHT,
        OdobenusBlight,
        AbilityDef {
            pierces: crate::Pierces::Yes,
            ..passive()
        },
        Spell::Strike(Strike::Lay {
            buff: Buff::of(Stat::Armor, negated(D.lv("armor_reduction"))),
            effect: EffectId(127),
            hero_ms: D.ms("armor_reduction_duration"),
            other_ms: D.ms("armor_reduction_duration"),
            dps: all(0),
        })
    ),
    // Miner's Aura: enemies near an Eimermole get less health restoration.
    passive_ab!(
        92,
        script::EIMERMOLE_MINERS_AURA,
        MinersAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Enemies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::RestorationCutPct, D.lv("restoration_reduction")),
            effect: EffectId(128),
            stacks: false,
            water: false,
            breakable: D.breakable(),
        })
    ),
    // Present in the data, not cast: Miner's Slam hammers the ground in front of the Foreman
    // several times (pulses), and DotaOSS's slams strike once.
    ab!(
        93,
        script::EIMERMOLE_MINERS_SLAM,
        MinersSlam,
        cast_of!(D, Aim::Point, true),
        Spell::Cast {
            act: Act::Pulses {
                // The script has one `radius`: the spot is that far in front of the
                // Foreman and the pulse reaches that far round it.
                reach: D.int("radius"),
                radius: D.int("radius"),
                radius_step: 0,
                damage: D.lv("damage"),
                count: count(D.int("pulse_count")),
                interval_ms: D.ms("pulse_interval"),
                slow: Buff::of(Stat::MovePct, negated(D.lv("slow_pct"))),
                slow_ms: D.ms("slow_duration"),
                effect: EffectId(130),
            },
            // Wild Eimermole Foreman slams foes within pulse reach.
            when: When::Think(CastRule {
                among: Among::Foes(Within::Radius(D.int("radius"))),
                needs: &[],
                marks: &[],
                pick: Pick::Nearest,
            }),
            shared: None,
            chance: D.chance(),
        }
    ),
    // Seal Flop: the seal leaps forward, lands with a slam, and leaps again (`max_bounces` leaps
    // in all). The script's `slow` is negative (-100); a pulse's slow is a positive percent.
    ab!(
        94,
        script::OGRE_SEAL_FLOP,
        SealFlop,
        cast_of!(D, Aim::Own, false),
        Spell::Cast {
            act: Act::Leap {
                distance: D.int("leap_distance"),
                speed: D.int("leap_speed"),
                acceleration: D.int("leap_acceleration"),
                radius: D.int("radius"),
                damage: D.int("flop_damage"),
                leaps: count(D.int("max_bounces")),
                slow: Buff::of(Stat::MovePct, D.lv("slow")),
                slow_ms: D.ms("slow_duration"),
                effect: EffectId(132),
            },
            when: When::Think(CastRule::on_itself(&[Need::Fighting])),
            shared: None,
            chance: D.chance(),
        }
    ),
    // Seal of Disapproval: enemies near the pup are slowed.
    passive_ab!(
        95,
        script::OGRE_SEAL_PUP_DISAPPROVAL_AURA,
        SealDisapprovalAura,
        Spell::Aura(AuraSpell {
            whom: Whom::Enemies,
            radius: D.int("radius"),
            buff: Buff::of(Stat::MovePct, negated(D.lv("movespeed_slow"))),
            effect: EffectId(129),
            stacks: false,
            water: false,
            breakable: D.breakable(),
        })
    ),
    passive_ab!(
        96,
        script::NEUTRAL_GOLD_UPGRADE_ABILITY,
        GoldUpgrade,
        Spell::GoldUpgrade {
            buff: Buff::two(
                Stat::DamagePct,
                D.lv("damage_pct"),
                Stat::MaxHpPct,
                D.lv("hp_pct")
            ),
            gold_pct: D.int("gold_bounty_pct"),
            xp_pct: D.int("xp_bounty_pct"),
        }
    ),
    cast_ab!(
        97,
        script::BOTA_KOBOLD_STEAL_WEAPON,
        StealWeaponCast,
        Aim::Point,
        true,
        Act::Spikes {
            speed: D.int("speed"),
            lines: 1,
            spread_deg: 0,
            length: D.int("AbilityCastRange"),
            width: D.int("radius"),
            damage: D.lv("base_damage"),
            afflicts: Afflicts::Break,
            ms: D.lv_ms("break_duration"),
        },
        When::Think(CastRule::on_held(&[Mark::InCastRange]))
    ),
    cast_ab!(
        98,
        script::BOTA_ODOBENUS_SNOWBALL_SHOT,
        SnowballShot,
        Aim::Unit,
        true,
        Act::Ricochet {
            // The first shot covers 500 units in 14 ticks in build 6997.
            speed: 1100,
            damage: D.lv("damage"),
            bounces: D.lv("bounces"),
            range: D.int("bounce_range"),
            delay_ms: D.ms("bounce_delay"),
            slow: Buff::of(Stat::MovePct, negated(D.lv("slow"))),
            slow_ms: D.ms("duration"),
            effect: EffectId(131),
        },
        When::Think(CastRule {
            among: Among::Foes(Within::CastRange),
            needs: &[],
            marks: &[],
            pick: Pick::Nearest,
        })
    ),
    // Dota 7.42: the Black Dragon flies a loop towards its aim and back, leaving a trail of fire;
    // a disable ends the flight. Wild it tries at its chance on what it fights in reach.
    cast_ab!(
        99,
        script::BOTA_BLACK_DRAGON_SEARING_SWOOP,
        SearingSwoop,
        Aim::Point,
        true,
        Act::Swoop {
            length: D.int("dive_length"),
            width: D.int("dive_width"),
            dive_ms: D.ms("dive_duration"),
            spacing: D.int("fireball_spacing"),
            ahead: D.int("fireball_forward_offset"),
            radius: D.int("radius"),
            dps: D.lv("damage"),
            burn_ms: D.lv_ms("duration"),
            interval_ms: D.ms("burn_interval"),
        },
        When::Think(CastRule::on_held(&[Mark::InCastRange]))
    ),
];

/// The bubble the Marshmages put up: one modifier whichever of them cast
/// it, as the game has it.
pub const WATER_BUBBLE_EFFECT: EffectId = EffectId(54);

/// The modifier a purge leaves on an enemy.
pub const PURGE_EFFECT: EffectId = EffectId(55);

const ROSHAN_ROAR: Roar = Roar {
    windup: crate::roshan_data::ROSHAN_REVENGEROAR
        .first("windup_time")
        .secs()
        .ticks(),
    windup_effect: EffectId(88),
    emitter_effect: EffectId(89),
    disarm_effect: EffectId(90),
    damage_effect: EffectId(91),
    radius: crate::roshan_data::ROSHAN_REVENGEROAR.first("radius").int(),
    damage: crate::roshan_data::ROSHAN_REVENGEROAR.first("damage").int(),
    growth: crate::DamageGrowth {
        clock: crate::GrowthClock::per_minute(dotaoss_proto::TickRate::DOTA),
        per_step: all(crate::roshan_data::ROSHAN_REVENGEROAR
            .first("damage_growth")
            .int()),
    },
    disarm: crate::roshan_data::ROSHAN_REVENGEROAR
        .first("disarm_duration")
        .secs()
        .ticks(),
    aura_duration: crate::roshan_data::ROSHAN_REVENGEROAR
        .first("duration")
        .secs()
        .ticks(),
    aura: Aura {
        growth_clock: None,
        whom: Whom::Enemies,
        reaches: Reach::Living,
        radius: crate::roshan_data::ROSHAN_REVENGEROAR.first("radius").int(),
        linger: 15,
        modifier: AuraModifier::Spell(N::RevengeRoar),
        breakable: false,
        water: false,
        invulnerable: false,
    },
    buff: Buff::of(
        Stat::IncomingDamagePct,
        all(crate::roshan_data::ROSHAN_REVENGEROAR
            .first("damage_pct")
            .int()),
    ),
};

/// Longest cast windup a snapshot may show, including a spell's declared delayed pulse.
pub fn ability_cast_view_ticks(id: AbilityId) -> u32 {
    let point = crate::ability_def(id).map_or(0, |d| d.point);
    let ordinary = dotaoss_proto::TickRate::DOTA
        .ticks_ceil(dotaoss_proto::GameSpan::from_millis(point))
        .count();
    let delayed = match NeutralAbility::of(id).map(NeutralAbility::spell) {
        Some(Spell::Cast {
            act: Act::Roar(spec),
            ..
        }) => spec.windup,
        _ => 0,
    };
    ordinary.max(delayed)
}

/// Override for an ability cast by a player-controlled neutral, in simulation ticks.
pub fn controlled_neutral_cast_point(id: AbilityId) -> Option<u32> {
    match NeutralAbility::of(id)? {
        NeutralAbility::OgreSmash => Some(ticks_of_ms(
            script::OGRE_BRUISER_OGRE_SMASH.ms("player_cast_point"),
        )),
        // Dota 7.42: "Cast Point increased from 0.3s to 0.6s when cast by a neutral creep".
        NeutralAbility::SearingSwoop => Some(ticks_of_ms(
            script::BOTA_BLACK_DRAGON_SEARING_SWOOP.ms("player_cast_point"),
        )),
        // Dota 7.42: Ogre Seal Flop has 0.6s wild cast point and 0.3s (9-tick) player cast point.
        NeutralAbility::SealFlop => {
            Some(ticks_of_ms(script::OGRE_SEAL_FLOP.ms("player_cast_point")))
        }
        _ => None,
    }
}

/// Gold-per-minute bonus granted by Kobold Foreman's Prospecting Aura at `level`.
pub const fn prospecting_aura_gpm(level: u8) -> i32 {
    at_level(&script::KOBOLD_TUNNELER_PROSPECTING.lv("gpm_aura"), level)
}

pub const fn migration_of(ability: NeutralAbility) -> Option<&'static crate::Migration> {
    match *ability.spell() {
        Spell::Intrinsic { moving, .. } => moving,
        _ => None,
    }
}
const ROSHAN_THROW: Grab = Grab {
    duration: crate::roshan_data::ROSHAN_GRAB
        .first("channel_time")
        .secs()
        .ticks(),
    contact_after: crate::roshan_data::ROSHAN_GRAB
        .first("interval")
        .secs()
        .ticks(),
    distance: crate::roshan_data::ROSHAN_GRAB
        .first("max_knockback_distance")
        .int(),
    flight: crate::roshan_data::ROSHAN_GRAB
        .first("knockback_duration")
        .secs()
        .ticks(),
    height: crate::roshan_data::ROSHAN_GRAB
        .first("knockback_height")
        .int(),
    damage: crate::roshan_data::ROSHAN_GRAB.first("damage").int(),
    damage_per_throw: crate::roshan_data::ROSHAN_GRAB
        .first("damage_per_combo")
        .int(),
    health_growth: crate::DamageGrowth {
        clock: crate::GrowthClock::per_minute(dotaoss_proto::TickRate::DOTA),
        per_step: all(crate::roshan_data::ROSHAN_GRAB
            .first("damage_growth_curr_hp_pct")
            .0
            / 10),
    },
    stun: crate::roshan_data::ROSHAN_GRAB
        .first("stun_duration")
        .secs()
        .ticks(),
    grabbed_effect: EffectId(93),
    thrown_effect: EffectId(94),
    contact_ability: N::StrengthOfTheImmortal,
};

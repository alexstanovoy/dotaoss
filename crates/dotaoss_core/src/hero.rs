//! Every hero that may be picked, and what each one carries.

use dotaoss_proto::{AbilityId, Attribute, Attributes, EffectId, Fixed, HeroId};

use crate::heroes::{HeroEntry, REGISTERED_HEROES};
use crate::{HeroData, TalentTree, UnitDef, rules};

/// One hero: what it is made of and what it can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroDef {
    /// The id it answers to on the wire, which [`HEROES`] places it at.
    pub id: HeroId,
    /// Dota's internal name of the hero, its line of the id registry: what
    /// every data file and asset knows it by.
    pub key: &'static str,
    /// The plain form of its body.
    pub unit: &'static UnitDef,
    /// The slots it carries, in the order they are shown. The ultimate sits
    /// last.
    pub abilities: &'static [AbilityId],
    /// The innate ability it carries from its first level in no slot, never
    /// learned. Absent for a hero with none.
    pub innate: Option<AbilityId>,
    /// The talents it may learn. Absent for a hero with none: only Shadow
    /// Fiend, the one hero at Dota's numbers, has a tree.
    pub talents: Option<&'static TalentTree>,
}

/// How many hero ids the protocol has ever handed out.
pub const HERO_COUNT: usize = REGISTERED_HEROES.len();

/// Every hero, indexed by [`HeroId`].
pub const HEROES: [HeroDef; HERO_COUNT] = {
    let mut table = [REGISTERED_HEROES[0].def; HERO_COUNT];
    let mut placed = [false; HERO_COUNT];
    let mut at = 0;
    while at < HERO_COUNT {
        let row = REGISTERED_HEROES[at].def;
        let id = row.id.0 as usize;
        assert!(id < HERO_COUNT, "an id runs past the table");
        assert!(!placed[id], "two rows share an id");
        assert!(
            row.abilities.len() <= dotaoss_proto::MAX_HIDDEN_ABILITIES,
            "hero ability book exceeds MAX_HIDDEN_ABILITIES"
        );
        placed[id] = true;
        table[id] = row;
        at += 1;
    }
    table
};

/// Every hero's imported [`HeroData`], indexed by [`HeroId`].
pub const HERO_DATA: [&HeroData; HERO_COUNT] = {
    let mut table = [REGISTERED_HEROES[0].data; HERO_COUNT];
    let mut at = 0;
    while at < HERO_COUNT {
        let entry = &REGISTERED_HEROES[at];
        table[entry.def.id.0 as usize] = entry.data;
        at += 1;
    }
    table
};

/// What one hero is, or nothing if no such hero exists.
#[inline]
pub fn hero_def(id: HeroId) -> Option<&'static HeroDef> {
    HEROES.get(usize::from(id.0))
}

/// The imported [`HeroData`] for `id`, or nothing if no such hero exists.
#[inline]
pub fn hero_data(id: HeroId) -> Option<&'static HeroData> {
    HERO_DATA.get(usize::from(id.0)).copied()
}

/// The hero a Dota key names, if there is one.
pub fn hero_by_key(key: &str) -> Option<HeroId> {
    HEROES.iter().find(|def| def.key == key).map(|def| def.id)
}

/// A hero's attributes at a level, before items, souls, buffs and talents.
#[inline]
pub fn attributes_at_level(unit: &UnitDef, level: u8) -> Attributes {
    let levels = i32::from(level.max(1)) - 1;
    unit.attributes + unit.per_level.attributes.scaled(Fixed::from_int(levels))
}

/// The least damage a hero's swing deals at a level before items and
/// buffs: its base, what the levels add and what its primary attribute
/// pays.
pub fn base_damage_least(unit: &UnitDef, level: u8) -> i32 {
    white_damage_least(unit, level, attributes_at_level(unit, level))
}

/// The least of the damage Dota draws white: the hero's base, what the
/// levels add, and what its primary attribute pays for every point it
/// holds, `has`, from items and buffs too. Only flat bonus damage is green.
pub fn white_damage_least(unit: &UnitDef, level: u8, has: Attributes) -> i32 {
    let levels = i32::from(level.max(1)) - 1;
    unit.damage + unit.per_level.damage * levels + primary_damage(has, unit.primary)
}

/// The attack damage a primary attribute pays: for a Strength, Agility or Intelligence hero,
/// [`rules::DAMAGE_PER_PRIMARY`] per point of that attribute; for a Universal hero
/// (`primary: None`), `0.45` (`9 / 20`) per point of the three attributes summed (0 for units
/// without attributes). Dota truncates the result to a whole number.
pub fn primary_damage(has: Attributes, primary: Option<Attribute>) -> i32 {
    scaled_primary_damage(has, primary, 100)
}

/// Computes attribute damage with a percentage applied before whole damage is rounded down.
pub fn scaled_primary_damage(has: Attributes, primary: Option<Attribute>, pct: i32) -> i32 {
    let (raw, num, denom) = match primary {
        Some(primary) => (i64::from(has.of(primary).raw), rules::DAMAGE_PER_PRIMARY, 1),
        None => {
            let total = i64::from(has.strength.raw)
                + i64::from(has.agility.raw)
                + i64::from(has.intelligence.raw);
            (
                total,
                rules::UNIVERSAL_DAMAGE_NUM,
                rules::UNIVERSAL_DAMAGE_DEN,
            )
        }
    };
    let dividend = raw * i64::from(num) * i64::from(pct);
    let divisor = (100 * i64::from(denom)) << Fixed::FRAC_BITS;
    if primary.is_some() {
        dividend.div_euclid(divisor) as i32
    } else {
        (dividend / divisor) as i32
    }
}

/// The whole points of an attribute that pay for health and mana: Dota's hero stat
/// recalculation floors strength and intelligence, a hundredth added against rounding, before
/// it multiplies them (read from the game's server code). Health and mana are the only two
/// derived stats that floor; the others take the attribute as it is held, or truncate it.
pub const fn whole_points(attribute: Fixed) -> i32 {
    ((attribute.raw as i64 + WHOLE_POINT_MARGIN.raw as i64) >> Fixed::FRAC_BITS) as i32
}

/// The health strength pays: [`rules::HP_PER_STRENGTH`] for each of its whole points.
pub const fn strength_health(strength: Fixed) -> i32 {
    rules::HP_PER_STRENGTH.saturating_mul(whole_points(strength))
}

/// The mana intelligence pays: [`rules::MANA_PER_INTELLIGENCE`] for each of its whole points.
pub const fn intelligence_mana(intelligence: Fixed) -> i32 {
    rules::MANA_PER_INTELLIGENCE.saturating_mul(whole_points(intelligence))
}

/// The hundredth a point that [`whole_points`] adds before it floors.
const WHOLE_POINT_MARGIN: Fixed = Fixed::from_ratio(1, 100);

/// The magic resistance intelligence is worth, in basis points: every fraction of it pays (the
/// game's server code multiplies the unfloored attribute).
pub fn intelligence_magic_resist_bp(has: Attributes) -> i32 {
    (has.intelligence * rules::MAGIC_RESIST_BP_PER_INTELLIGENCE).to_int()
}

/// The armor agility is worth: every fraction of it pays (the game's server code).
pub fn agility_armor(has: Attributes) -> Fixed {
    has.agility.mul_ratio(1, 6)
}

/// The attack speed agility is worth: every fraction of it pays (the game's server code
/// multiplies the unfloored attribute).
pub fn agility_attack_speed(has: Attributes) -> Fixed {
    has.agility * Fixed::from_int(rules::ATTACK_SPEED_PER_AGILITY)
}

/// 128-bit bitmask over registered hero kits (`[u64; 2]`), indexed by each kit's wire slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KitMask(pub [u64; 2]);

const _: () = assert!(HERO_COUNT <= 128);

impl KitMask {
    pub const EMPTY: Self = Self([0, 0]);

    #[inline]
    pub const fn of_hero_id(id: HeroId) -> Self {
        let idx = id.0 as usize;
        if idx < 64 {
            Self([1u64 << idx, 0])
        } else if idx < 128 {
            Self([0, 1u64 << (idx - 64)])
        } else {
            Self::EMPTY
        }
    }

    #[inline]
    pub const fn of(entry: &HeroEntry) -> Self {
        Self::of_hero_id(entry.def.id)
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self([self.0[0] | other.0[0], self.0[1] | other.0[1]])
    }

    #[inline]
    pub const fn of_all(entries: &[&HeroEntry]) -> Self {
        let mut mask = Self::EMPTY;
        let mut i = 0;
        while i < entries.len() {
            mask = mask.union(Self::of(entries[i]));
            i += 1;
        }
        mask
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        ((self.0[0] & other.0[0]) | (self.0[1] & other.0[1])) != 0
    }

    #[inline]
    pub fn insert(&mut self, other: Self) {
        self.0[0] |= other.0[0];
        self.0[1] |= other.0[1];
    }
}

/// Compile-time lookup from wire [`AbilityId`] to the registered hero kit(s) owning it.
pub static ABILITY_KIT_MASKS: [KitMask; crate::ABILITY_COUNT] = {
    let mut table = [KitMask::EMPTY; crate::ABILITY_COUNT];
    let mut h = 0;
    while h < REGISTERED_HEROES.len() {
        let entry = &REGISTERED_HEROES[h];
        let bit = KitMask::of(entry);
        let mut a = 0;
        while a < entry.def.abilities.len() {
            let idx = entry.def.abilities[a].0 as usize;
            if idx < table.len() {
                table[idx] = table[idx].union(bit);
            }
            a += 1;
        }
        if let Some(innate) = entry.def.innate {
            let idx = innate.0 as usize;
            if idx < table.len() {
                table[idx] = table[idx].union(bit);
            }
        }
        let mut d = 0;
        while d < entry.abilities.len() {
            let idx = entry.abilities[d].id.0 as usize;
            if idx < table.len() {
                table[idx] = table[idx].union(bit);
            }
            d += 1;
        }
        h += 1;
    }
    table
};

/// Compile-time lookup from wire [`EffectId`] to the registered hero kit(s) owning it.
pub static EFFECT_KIT_MASKS: [KitMask; crate::EFFECT_COUNT] = {
    let mut table = [KitMask::EMPTY; crate::EFFECT_COUNT];
    let mut h = 0;
    while h < REGISTERED_HEROES.len() {
        let entry = &REGISTERED_HEROES[h];
        let bit = KitMask::of(entry);
        let mut e = 0;
        while e < entry.effects.len() {
            let idx = entry.effects[e].id.0 as usize;
            if idx < table.len() {
                table[idx] = table[idx].union(bit);
            }
            e += 1;
        }
        h += 1;
    }
    table
};

/// Returns the registered hero kit bitmask owning `ability` (empty for neutral/shared abilities).
#[inline]
pub fn ability_kit_mask(ability: AbilityId) -> KitMask {
    let idx = ability.0 as usize;
    if idx < ABILITY_KIT_MASKS.len() {
        ABILITY_KIT_MASKS[idx]
    } else {
        KitMask::EMPTY
    }
}

/// Returns the registered hero kit bitmask owning `effect` (empty for generic/item effects).
#[inline]
pub fn effect_kit_mask(effect: EffectId) -> KitMask {
    let idx = effect.0 as usize;
    if idx < EFFECT_KIT_MASKS.len() {
        EFFECT_KIT_MASKS[idx]
    } else {
        KitMask::EMPTY
    }
}

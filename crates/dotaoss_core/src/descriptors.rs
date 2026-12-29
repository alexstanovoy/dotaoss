//! Versioned public catalogue data. Rows describe static defaults and rank tables.
//! Current abilities, targets, resources and cooldowns belong to a player's observation.

use std::sync::OnceLock;

use dotaoss_proto::{
    AbilityId, Aim, Attribute, Attributes, DamageKind, EffectId, Fixed, HeroId, ItemId, UnitKind,
};

use crate::economy::sold_definition;
use crate::{
    ABILITIES, AbilityDef, AllyUse, AttackClass, Behavior, Buff, Carried, Catalogue, DamageBlock,
    DisassembleRule, EFFECTS, EffectDef, Growth, HEROES, HeroDef, ITEMS, ItemDef, KindDef, Ms,
    NEUTRAL_CRAFTING, Odds, Pierces, ProcTargets, Stat, Stock, Strike, TargetClass, TargetFilter,
    UNIT_KINDS, UnitDef,
};

#[derive(Clone, Copy)]
#[must_use]
struct Fnv(u64);

impl Fnv {
    const NEW: Fnv = Fnv(0xcbf2_9ce4_8422_2325);

    const fn bytes(self, bytes: &[u8]) -> Fnv {
        let (mut hash, mut at) = (self.0, 0);
        while at < bytes.len() {
            hash ^= bytes[at] as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
            at += 1;
        }
        Fnv(hash)
    }

    const fn u64(self, value: u64) -> Fnv {
        self.bytes(&value.to_le_bytes())
    }

    const fn text(self, text: &str) -> Fnv {
        self.bytes(text.as_bytes()).u64(text.len() as u64)
    }
}

pub const DESCRIPTOR_SCHEMA_VERSION: u32 = 1;
pub const SHOP_BANK: usize = 288;
pub const SOLD_SHOP_ITEM_COUNT: usize = build_shop_bank().1;
const _: () = assert!(SOLD_SHOP_ITEM_COUNT <= SHOP_BANK);

const fn build_shop_bank() -> ([ItemId; SHOP_BANK], usize) {
    let mut bank = [ItemId(0); SHOP_BANK];
    let mut len = 0;
    let mut index = 0;
    while index < Catalogue::FULL.items() as usize {
        let def = &ITEMS[index];
        if sold_definition(def) {
            if len < bank.len() {
                bank[len] = def.id;
            }
            len += 1;
        }
        index += 1;
    }
    (bank, len)
}

static SHOP_ITEMS: [ItemId; SHOP_BANK] = build_shop_bank().0;

/// The sold items in ascending ID order. The remaining bank indices are unused.
pub fn shop_bank_items() -> &'static [ItemId] {
    &SHOP_ITEMS[..SOLD_SHOP_ITEM_COUNT]
}

pub fn shop_bank_index(item: ItemId) -> Option<u16> {
    shop_bank_items()
        .binary_search(&item)
        .ok()
        .map(|i| i as u16)
}

pub fn shop_bank_item(index: u16) -> Option<ItemId> {
    shop_bank_items().get(usize::from(index)).copied()
}

// Keep the digest in declaration order and include every field by construction.
macro_rules! descriptor {
    ($(#[$row:meta])* $name:ident { $($(#[$doc:meta])* $field:ident: $type:ty),* $(,)? }) => {
        $(#[$row])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub struct $name {
            $($(#[$doc])* pub $field: $type,)*
        }

        impl DigestField for $name {
            fn digest(&self, hash: Fnv) -> Fnv {
                $(let hash = self.$field.digest(hash);)*
                hash
            }
        }
    };
}

descriptor! {
    HeroDescriptor {
        id: HeroId,
        primary: Option<Attribute>,
        attributes: Attributes,
        growth: Growth,
        max_hp: i32,
        max_mana: i32,
        hp_regen: Fixed,
        mana_regen: Fixed,
        damage: i32,
        damage_spread: i32,
        attack_range: i32,
        attack_class: AttackClass,
        /// Milliseconds at base attack speed.
        base_attack_time: u32,
        attack_speed: i32,
        /// World units per second. Absent for melee.
        projectile_speed: Option<i32>,
        move_speed: i32,
        armor: i32,
        magic_resist_pct: i32,
        hull: i32,
        base_abilities: &'static [AbilityId],
        innate: Option<AbilityId>,
        talent_keys: &'static [&'static str],
        talent_count: u8,
    }
}

descriptor! {
    AbilityDescriptor {
        id: AbilityId,
        aim: Aim,
        max_level: u8,
        passive: bool,
        ultimate: bool,
        toggle: bool,
        alt_cast: bool,
        point_or_unit: bool,
        innate: bool,
        breakable: bool,
        pierces: Pierces,
        root_disables: bool,
        cast_while_stunned: bool,
        cast_while_silenced: bool,
        hidden: bool,
        granted_by_shard: bool,
        granted_by_scepter: bool,
        target_filter: TargetFilter,
        at_an_enemy: bool,
        damage_kind: Option<DamageKind>,
        mana: &'static [i32],
        /// Base cooldown per rank in ticks.
        cooldown: &'static [u32],
        /// Source cooldown in milliseconds, when supplied by the catalogue.
        cooldown_ms: &'static [Ms],
        range: i32,
        /// Cast point in milliseconds.
        point: u32,
        /// Cast duration in ticks.
        duration: u32,
        max_charges: &'static [u8],
        /// Ticks to restore a charge per rank.
        charge_restore_time: &'static [u32],
    }
}

descriptor! {
    ItemDescriptor {
        id: ItemId,
        key: &'static str,
        cost: i32,
        secret_shop: bool,
        unbuyable: bool,
        shop_bank: Option<u16>,
        /// One-based artifact tier. Enchantments may appear in multiple tiers.
        neutral_tier: Option<u8>,
        /// Bit zero denotes tier one.
        neutral_enchantment_tiers: u32,
        carried_melee: Carried,
        carried_ranged: Option<Carried>,
        carried_levels: &'static [Carried],
        components: &'static [ItemId],
        stock: Option<Stock>,
        aim: Option<Aim>,
        cast_range: i32,
        cooldown: u32,
        mana_cost: i32,
        health_cost: i32,
        charges: u8,
        max_charges: u8,
        cast_charges: u8,
        charge_restore_ticks: u32,
        stack_limit: u8,
        disassemble: DisassembleRule,
        behavior: Behavior,
        ally_target: bool,
        ally: Option<AllyUse>,
        public_loot: bool,
        public_placement: bool,
    }
}

descriptor! {
    EffectDescriptor {
        id: EffectId,
        harmful: bool,
        dispellable: bool,
        strong_dispellable: bool,
        kept_through_death: bool,
        hidden: bool,
        per_source: bool,
        own_side_only: bool,
        sighted_only: bool,
    }
}

descriptor! {
    UnitKindDescriptor {
        kind: UnitKind,
        structure: bool,
        hero: bool,
        creep: bool,
        neutral: bool,
        ward: bool,
        courier: bool,
        boss: bool,
        /// Baseline collision radius. Neutral creep stats are specific to their subtype.
        hull: Option<i32>,
        base_armor: Option<i32>,
        base_magic_resist_pct: Option<i32>,
        struck_by_area_spells: bool,
    }
}

pub fn hero_descriptor(id: HeroId) -> Option<HeroDescriptor> {
    crate::hero_def(id).map(describe_hero)
}

pub fn ability_descriptor(id: AbilityId) -> Option<AbilityDescriptor> {
    crate::ability_def(id).map(describe_ability)
}

pub fn item_descriptor(id: ItemId) -> Option<ItemDescriptor> {
    Catalogue::FULL.item(id).map(describe_item)
}

pub fn effect_descriptor(id: EffectId) -> Option<EffectDescriptor> {
    crate::effect_def(id).map(describe_effect)
}

pub fn unit_kind_descriptor(kind: UnitKind) -> UnitKindDescriptor {
    describe_kind(crate::kind_def(kind))
}

fn describe_hero(def: &HeroDef) -> HeroDescriptor {
    let unit = def.unit;
    let talent_keys = crate::hero_talent_keys(def.id).map_or(&[][..], |keys| keys.as_slice());
    HeroDescriptor {
        id: def.id,
        primary: unit.primary,
        attributes: unit.attributes,
        growth: unit.per_level,
        max_hp: unit.max_hp,
        max_mana: unit.max_mana,
        hp_regen: unit.hp_regen,
        mana_regen: unit.mana_regen,
        damage: unit.damage,
        damage_spread: unit.damage_spread,
        attack_range: unit.attack_range,
        attack_class: crate::kind_def(unit.kind).attack_class,
        base_attack_time: unit.attack_time,
        attack_speed: unit.attack_speed,
        projectile_speed: unit.projectile_speed,
        move_speed: unit.move_speed,
        armor: unit.armor,
        magic_resist_pct: unit.magic_resist_pct,
        hull: unit.collision,
        base_abilities: def.abilities,
        innate: def.innate,
        talent_keys,
        talent_count: talent_keys.iter().filter(|key| !key.is_empty()).count() as u8,
    }
}

fn describe_ability(def: &AbilityDef) -> AbilityDescriptor {
    AbilityDescriptor {
        id: def.id,
        aim: def.aim,
        max_level: def.max_level,
        passive: def.passive,
        ultimate: def.ultimate,
        toggle: def.toggle(),
        alt_cast: def.alt_cast(),
        point_or_unit: def.point_or_unit(),
        innate: def.innate,
        breakable: def.breakable,
        pierces: def.pierces,
        root_disables: def.root_disables(),
        cast_while_stunned: def.cast_while_stunned,
        cast_while_silenced: def.cast_while_silenced(),
        hidden: def.hidden,
        granted_by_shard: def.granted_by_shard,
        granted_by_scepter: def.granted_by_scepter,
        target_filter: def.targets,
        at_an_enemy: def.at_an_enemy,
        damage_kind: def.damage,
        mana: def.mana,
        cooldown: def.cooldown,
        cooldown_ms: def.cooldown_ms,
        range: def.range,
        point: def.point,
        duration: def.duration,
        max_charges: def.max_charges,
        charge_restore_time: def.charge_restore_time,
    }
}

fn describe_item(def: &ItemDef) -> ItemDescriptor {
    let (neutral_tier, neutral_enchantment_tiers) = neutral_tiers(def.id);
    ItemDescriptor {
        id: def.id,
        key: def.key,
        cost: def.cost,
        secret_shop: def.secret_shop,
        unbuyable: def.unbuyable,
        shop_bank: shop_bank_index(def.id),
        neutral_tier,
        neutral_enchantment_tiers,
        carried_melee: def.carried,
        carried_ranged: def.ranged,
        carried_levels: def.carried_levels,
        components: def.components,
        stock: def.stock,
        aim: def.aim,
        cast_range: def.cast_range,
        cooldown: def.cooldown,
        mana_cost: def.mana_cost,
        health_cost: def.health_cost,
        charges: def.charges,
        max_charges: def.max_charges,
        cast_charges: def.cast_charges,
        charge_restore_ticks: def.charge_restore_ticks,
        stack_limit: def.stack_limit,
        disassemble: def.disassemble,
        behavior: def.behavior,
        ally_target: def.ally_target,
        ally: def.ally,
        public_loot: def.public_loot,
        public_placement: def.public_placement,
    }
}

fn neutral_tiers(item: ItemId) -> (Option<u8>, u32) {
    let mut artifact = None;
    let mut enchantments = 0;
    for (index, tier) in NEUTRAL_CRAFTING.tiers.iter().enumerate() {
        if tier
            .artifact_pools
            .iter()
            .any(|pool| pool.artifacts.iter().any(|row| row.item == item))
        {
            artifact = Some(index as u8 + 1);
        }
        let by_attribute = tier.enchantments;
        if [
            by_attribute.global,
            by_attribute.strength,
            by_attribute.agility,
            by_attribute.intelligence,
            by_attribute.universal,
        ]
        .into_iter()
        .flatten()
        .any(|row| row.item == item)
        {
            enchantments |= 1 << index;
        }
    }
    (artifact, enchantments)
}

fn describe_effect(def: &EffectDef) -> EffectDescriptor {
    EffectDescriptor {
        id: def.id,
        harmful: def.harmful,
        dispellable: def.dispellable,
        strong_dispellable: def.strong_dispellable,
        kept_through_death: def.kept_through_death,
        hidden: def.hidden,
        per_source: def.is_per_source(),
        own_side_only: def.audience == crate::EffectAudience::WearerSide,
        sighted_only: def.sighted_only,
    }
}

fn describe_kind(def: &KindDef) -> UnitKindDescriptor {
    let kind = def.kind;
    let base = baseline_unit(kind);
    UnitKindDescriptor {
        kind,
        structure: def.structure,
        hero: kind == UnitKind::Hero,
        creep: def.creep,
        neutral: def.neutral,
        ward: def.target_class == TargetClass::Ward,
        courier: kind == UnitKind::Courier,
        boss: crate::MAPS
            .iter()
            .flat_map(|map| map.lairs)
            .any(|lair| lair.neutral.def().kind == kind),
        hull: base.map(|unit| unit.collision),
        base_armor: base.map(|unit| unit.armor),
        base_magic_resist_pct: base.map(|unit| unit.magic_resist_pct),
        struck_by_area_spells: def.struck_by_area_spells,
    }
}

/// Ordinary lane creeps, tier-one towers, melee barracks, Radiant Ancient and Observer Ward
/// provide the baseline when a kind has variants. Heroes use the common chassis.
fn baseline_unit(kind: UnitKind) -> Option<&'static UnitDef> {
    crate::FIXED_UNIT_DEFS
        .iter()
        .copied()
        .chain([&crate::TWIN_GATE, &crate::BANNERS[0]])
        .find(|def| def.kind == kind && def.max_hp > 0)
}

/// FNV-1a over the schema version, live descriptor tables in registry order and the shop bank.
/// Each table starts with its length. Scalars use 64-bit little-endian encoding.
pub fn descriptor_digest() -> u64 {
    static DIGEST: OnceLock<u64> = OnceLock::new();
    *DIGEST.get_or_init(|| {
        let hash = DESCRIPTOR_SCHEMA_VERSION.digest(Fnv::NEW);
        let hash = digest_table(hash, &HEROES, |_| true, describe_hero);
        let hash = digest_table(hash, &ABILITIES, |def| !def.retired, describe_ability);
        let hash = digest_table(hash, &ITEMS, |def| !def.retired, describe_item);
        let hash = digest_table(hash, &EFFECTS, |def| !def.retired, describe_effect);
        let hash = digest_table(hash, &UNIT_KINDS, |_| true, describe_kind);
        shop_bank_items().digest(SHOP_BANK.digest(hash)).0
    })
}

fn digest_table<T, D: DigestField>(
    hash: Fnv,
    table: &[T],
    live: impl Fn(&T) -> bool,
    describe: impl Fn(&T) -> D,
) -> Fnv {
    let count = table.iter().filter(|def| live(def)).count();
    table
        .iter()
        .filter(|def| live(def))
        .fold(count.digest(hash), |hash, def| describe(def).digest(hash))
}

trait DigestField {
    fn digest(&self, hash: Fnv) -> Fnv;
}

macro_rules! digest_scalar {
    ($type:ty, $field:ident => $value:expr) => {
        impl DigestField for $type {
            fn digest(&self, hash: Fnv) -> Fnv {
                let $field = *self;
                hash.u64($value as u64)
            }
        }
    };
    ($($type:ty),+ $(,)?) => { $(digest_scalar!($type, value => value);)+ };
}

digest_scalar!(
    bool,
    u8,
    u16,
    u32,
    usize,
    i32,
    Attribute,
    Aim,
    DamageKind,
    Pierces,
    AttackClass,
    UnitKind,
    DisassembleRule,
    ProcTargets,
    Stat
);
digest_scalar!(HeroId, value => value.0);
digest_scalar!(AbilityId, value => value.0);
digest_scalar!(ItemId, value => value.0);
digest_scalar!(EffectId, value => value.0);
digest_scalar!(Ms, value => value.0);
digest_scalar!(Fixed, value => value.raw);
digest_scalar!(Behavior, value => value.bits());

impl<T: DigestField> DigestField for Option<T> {
    fn digest(&self, hash: Fnv) -> Fnv {
        match self {
            Some(value) => value.digest(hash.u64(1)),
            None => hash.u64(0),
        }
    }
}

impl<T: DigestField> DigestField for &[T] {
    fn digest(&self, hash: Fnv) -> Fnv {
        self.iter()
            .fold(self.len().digest(hash), |hash, field| field.digest(hash))
    }
}

impl DigestField for &str {
    fn digest(&self, hash: Fnv) -> Fnv {
        hash.text(self)
    }
}

impl DigestField for Attributes {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self {
            strength,
            agility,
            intelligence,
        } = self;
        intelligence.digest(agility.digest(strength.digest(hash)))
    }
}

impl DigestField for crate::AttributeGain {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self {
            strength,
            agility,
            intelligence,
        } = self;
        [strength.0, agility.0, intelligence.0]
            .as_slice()
            .digest(hash)
    }
}

impl DigestField for Growth {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self {
            attributes,
            hp,
            mana,
            damage,
            armor_halves,
            attack_speed,
            gold_halves,
            gold_alternates,
            xp,
            move_speed,
            team_gold,
        } = self;
        let hash = attributes.digest(hash);
        let hash = [
            *hp,
            *mana,
            *damage,
            *armor_halves,
            *attack_speed,
            *gold_halves,
        ]
        .as_slice()
        .digest(hash);
        [*xp, *move_speed, *team_gold]
            .as_slice()
            .digest(gold_alternates.digest(hash))
    }
}

impl DigestField for TargetFilter {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self { kinds, own_side } = self;
        own_side.digest(kinds.digest(hash))
    }
}

impl DigestField for Odds {
    fn digest(&self, hash: Fnv) -> Fnv {
        hash.u64(u64::from(self.get()))
    }
}

impl DigestField for DamageBlock {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self { chance, amount } = self;
        amount.digest(chance.digest(hash))
    }
}

impl DigestField for Buff {
    fn digest(&self, hash: Fnv) -> Fnv {
        self.stats
            .iter()
            .fold(self.stats.len().digest(hash), |hash, (stat, levels)| {
                levels.as_slice().digest(stat.digest(hash))
            })
    }
}

impl DigestField for Strike {
    fn digest(&self, hash: Fnv) -> Fnv {
        match self {
            Self::Crit {
                chance_pct,
                mult_pct,
                magic,
                targets,
            } => {
                let hash = chance_pct.digest(hash.u64(1));
                let hash = mult_pct.as_slice().digest(hash);
                targets.digest(magic.digest(hash))
            }
            Self::Bash {
                chance_pct,
                damage,
                stun_ms,
                effect,
                rolls_at,
                lands_on,
            } => {
                let hash = chance_pct.digest(hash.u64(2));
                let hash = damage.as_slice().digest(hash);
                let hash = stun_ms.as_slice().digest(hash);
                lands_on.digest(rolls_at.digest(effect.digest(hash)))
            }
            Self::Cleave {
                hero_pct,
                creep_pct,
                start_radius,
                end_radius,
                distance,
            } => {
                let hash = hero_pct.digest(hash.u64(3));
                distance.digest(end_radius.digest(start_radius.digest(creep_pct.digest(hash))))
            }
            Self::Chain {
                chance_pct,
                damage,
                strikes,
                radius,
                delay_ms,
                wait_ms,
            } => {
                let hash = chance_pct.digest(hash.u64(4));
                wait_ms.digest(delay_ms.digest(radius.digest(strikes.digest(damage.digest(hash)))))
            }
            Self::Split {
                chance_pct,
                count,
                range_bonus,
                angle,
                base_damage,
                pct,
            } => {
                let hash = chance_pct.digest(hash.u64(5));
                pct.digest(base_damage.digest(angle.digest(range_bonus.digest(count.digest(hash)))))
            }
            Self::Disarm { hits, ms, counter } => {
                counter.digest(ms.as_slice().digest(hits.digest(hash.u64(6))))
            }
            Self::Break { ms } => ms.digest(hash.u64(7)),
            Self::Lay {
                buff,
                effect,
                hero_ms,
                other_ms,
                dps,
            } => {
                let hash = effect.digest(buff.digest(hash.u64(8)));
                dps.as_slice().digest(other_ms.digest(hero_ms.digest(hash)))
            }
            Self::Splash { radius, pct } => pct.digest(radius.digest(hash.u64(9))),
            Self::Petrify {
                below_pct,
                ms,
                dps,
                effect,
            } => effect.digest(dps.digest(ms.as_slice().digest(below_pct.digest(hash.u64(10))))),
        }
    }
}

impl DigestField for Carried {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self {
            attributes,
            move_speed,
            lace_speed,
            flat_move_speed,
            move_speed_pct,
            move_speed_bp,
            slow_resist_bp,
            damage,
            base_damage_pct,
            attack_speed,
            base_attack_speed_pct,
            attack_speed_pct,
            armor,
            hp,
            hp_pct,
            mana,
            mana_pct,
            hp_regen,
            mana_regen,
            mana_regen_amp_pct,
            max_hp_regen_bp,
            missing_hp_regen_bp,
            restoration_amp_bp,
            outgoing_heal_amp_bp,
            damage_to_creeps,
            evasion,
            pierce,
            pierce_damage,
            pierce_unique,
            melee_range,
            ranged_range,
            magic_resist_bp,
            status_resist_bp,
            knockback_resist_bp,
            all_knockback_resist_bp,
            lifesteal_pct,
            spell_lifesteal_pct,
            aoe_bonus,
            aoe_pct,
            spell_amp_pct,
            mana_cost_cut_bp,
            cast_speed_pct,
            cast_time_reduction_pct,
            cast_range_bonus,
            cooldown_cut_bp,
            night_vision,
            vision_reduce_pct,
            attack_heal,
            attack_return_hero,
            attack_return_creep,
            attack_return_pct,
            roll_count,
            max_damage,
            projectile_speed_bonus,
            kill_stack_cap,
            bonus_gpm,
            primary_stat,
            primary_stat_universal,
            bonus_potency_pct,
            debuff_amp_pct,
            attack_magic_damage,
            incoming_damage_pct,
            outgoing_damage_pct,
            bat_reduce_pct,
            intelligence_pct,
            unobstructed,
            unique,
            strikes,
            damage_block,
            damage_blocks,
        } = self;
        let hash = attributes.digest(hash);
        let hash = [
            *move_speed,
            *lace_speed,
            *flat_move_speed,
            *move_speed_pct,
            *move_speed_bp,
            *slow_resist_bp,
            *damage,
            *base_damage_pct,
            *attack_speed,
            *base_attack_speed_pct,
            *attack_speed_pct,
            *hp,
            *hp_pct,
            *mana,
            *mana_pct,
            *mana_regen_amp_pct,
            *max_hp_regen_bp,
            *missing_hp_regen_bp,
            *restoration_amp_bp,
            *outgoing_heal_amp_bp,
            *damage_to_creeps,
            *pierce_damage,
            *melee_range,
            *ranged_range,
            *magic_resist_bp,
            *status_resist_bp,
            *knockback_resist_bp,
            *all_knockback_resist_bp,
            *lifesteal_pct,
            *spell_lifesteal_pct,
            *aoe_bonus,
            *aoe_pct,
            *spell_amp_pct,
            *mana_cost_cut_bp,
            *cast_speed_pct,
            *cast_time_reduction_pct,
            *cast_range_bonus,
            *cooldown_cut_bp,
            *night_vision,
            *vision_reduce_pct,
            *attack_heal,
            *attack_return_hero,
            *attack_return_creep,
            *attack_return_pct,
            *roll_count,
            *max_damage,
            *projectile_speed_bonus,
            *kill_stack_cap,
            *bonus_gpm,
            *primary_stat,
            *primary_stat_universal,
            *bonus_potency_pct,
            *debuff_amp_pct,
            *attack_magic_damage,
            *incoming_damage_pct,
            *outgoing_damage_pct,
            *bat_reduce_pct,
            *intelligence_pct,
        ]
        .as_slice()
        .digest(hash);
        let hash = armor.digest(hash);
        let hash = hp_regen.digest(hash);
        let hash = mana_regen.digest(hash);
        let hash = evasion.digest(hash);
        let hash = pierce.digest(hash);
        let hash = pierce_unique.digest(hash);
        let hash = unobstructed.digest(hash);
        let hash = unique.digest(hash);
        let hash = strikes.digest(hash);
        let hash = damage_block.digest(hash);
        damage_blocks.as_slice().digest(hash)
    }
}

impl DigestField for AllyUse {
    fn digest(&self, hash: Fnv) -> Fnv {
        match self {
            Self::Effect { percent } => percent.digest(hash.u64(0)),
            Self::Give { item } => item.digest(hash.u64(1)),
        }
    }
}

#[cfg(test)]
#[path = "descriptors/tests.rs"]
mod tests;

impl DigestField for Stock {
    fn digest(&self, hash: Fnv) -> Fnv {
        let Self {
            initial,
            max,
            restock_ticks,
            opens_ticks,
        } = self;
        let hash = initial.digest(hash);
        let hash = max.digest(hash);
        let hash = restock_ticks.digest(hash);
        opens_ticks.digest(hash)
    }
}

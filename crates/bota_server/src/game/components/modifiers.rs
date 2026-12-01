//! What has been put on an entity: what it does, who put it on and with
//! what, how long it holds.

use bota_core::{
    ItemModifier, ModifierKind, NeutralAbility, StackPolicy, TickSchedule, item_def, rules,
    spell_effect,
};
use bota_proto::{AbilityId, Fixed, Inflictor};

use crate::engine::{Entity, Table};
use crate::engine::{Specimen, StateHash};

/// Whether a modifier instance acts as a friendly buff or hostile debuff on its bearer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Friendly, high = Hostile)]
#[state_hash(as_u8)]
pub enum ModifierAllegiance {
    Friendly,
    Hostile,
}

/// Which side of a unit's effects a dispel removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispel {
    Buffs,
    Debuffs,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispelPower {
    Basic,
    Strong,
}

/// Why one or more modifiers are being removed from an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalReason {
    /// Natural timer expiry (`ticks_left` reached 0).
    Expired,
    /// Removed by a basic or strong dispel.
    Dispelled,
    /// Consumed by a gameplay trigger (e.g., Linken's block, invis attack, bubble burst).
    Consumed,
    /// Replaced while an effect is reapplied.
    Replaced,
    /// Explicitly taken off by a system or ability.
    Removed,
    /// Entity death or full teardown (`leave_the_map`). Skips expiry bursts and combat triggers.
    Teardown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EchoStompSleep {
    pub wake_damage_left: i32,
    pub starts_at: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct PromiseLedger {
    pub healing: i64,
    pub lethal_damage: i64,
    pub nonlethal_damage: i64,
    pub healing_bonus_pct: i32,
    pub attacker: Option<Entity>,
    pub inflictor: Option<Inflictor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
#[specimen(low = TetherRestoration, high = FalsePromise)]
pub(crate) enum ModifierRuntime {
    FalsePromise(PromiseLedger),
    TetherRestoration(Fixed),
    OverchargeRegen(i32),
    FortunesEndPurge,
    HandedFlux(Entity),
    AttributeShift(Fixed),
}

impl crate::engine::StateHash for ModifierRuntime {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        match self {
            Self::FalsePromise(ledger) => {
                fnv.u8(0);
                ledger.state_hash(fnv);
            }
            Self::TetherRestoration(amount) => {
                fnv.u8(1);
                amount.state_hash(fnv);
            }
            Self::OverchargeRegen(amount) => {
                fnv.u8(2);
                amount.state_hash(fnv);
            }
            Self::FortunesEndPurge => fnv.u8(3),
            Self::AttributeShift(points) => {
                fnv.u8(5);
                points.state_hash(fnv);
            }
            Self::HandedFlux(double) => {
                fnv.u8(4);
                double.state_hash(fnv);
            }
        }
    }
}

/// Compact bitflags packed into a single `u16` on [`Modifier`] so `size_of::<Modifier>() <= 264`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct ModifierFlags(pub u16);

impl ModifierFlags {
    pub const NONE: Self = Self(0);
    pub const BREAKABLE: Self = Self(1 << 0);
    pub const PIERCES_IMMUNITY: Self = Self(1 << 1);
    pub const FIXED_DURATION: Self = Self(1 << 2);
    pub const IGNORE_SR: Self = Self(1 << 3);
    pub const REQUIRES_ACTIVE_ITEM: Self = Self(1 << 4);
    pub const DYNAMIC_ALLEGIANCE: Self = Self(1 << 5);
    const TICK_SCHEDULE_SHIFT: u32 = 6;
    const TICK_SCHEDULE_MASK: u16 = 0b11 << Self::TICK_SCHEDULE_SHIFT;
    pub const LEASHED: Self = Self(1 << 8);

    #[inline]
    pub const fn has(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0
    }

    #[inline]
    #[must_use]
    pub const fn with(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    #[inline]
    #[must_use]
    pub const fn with_set(self, flag: Self, on: bool) -> Self {
        if on {
            Self(self.0 | flag.0)
        } else {
            Self(self.0 & !flag.0)
        }
    }

    #[inline]
    pub fn set(&mut self, flag: Self, on: bool) {
        *self = self.with_set(flag, on);
    }

    #[inline]
    pub const fn tick_schedule(self) -> TickSchedule {
        TickSchedule::from_bits(
            ((self.0 & Self::TICK_SCHEDULE_MASK) >> Self::TICK_SCHEDULE_SHIFT) as u8,
        )
    }

    #[inline]
    #[must_use]
    pub const fn with_tick_schedule(self, schedule: TickSchedule) -> Self {
        Self(
            (self.0 & !Self::TICK_SCHEDULE_MASK) | ((schedule as u16) << Self::TICK_SCHEDULE_SHIFT),
        )
    }
}

/// One modifier on an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Modifier {
    /// What it does, and how much of it there is.
    pub kind: ModifierKind,
    #[state_hash(ext = 0xB6)]
    pub(crate) allegiance: Option<ModifierAllegiance>,
    /// Who put it on: the caster, or the bearer of an innate. Absent for the
    /// world's own.
    pub source: Option<Entity>,
    /// The ability or item it came from. Absent for one that came from
    /// neither, as the Glyph's.
    pub inflictor: Option<Inflictor>,
    /// Ticks before it lifts. Absent for one that does not lift on its own.
    pub ticks_left: Option<u32>,
    /// Ticks it was put on for, or last renewed for: set as it is put on.
    pub ticks_total: Option<u32>,
    /// Packed lifecycle flags (`BREAKABLE`, `PIERCES_IMMUNITY`, `FIXED_DURATION`, `IGNORE_SR`,
    /// `REQUIRES_ACTIVE_ITEM`, `DYNAMIC_ALLEGIANCE`, and 2-bit `TickSchedule`).
    pub flags: ModifierFlags,
    /// Resolved radius of a timed item callback, captured on creation or refresh.
    #[state_hash(ext = 0xB5)]
    pub cached_radius: Option<i32>,
    #[state_hash(ext = 0x5A)]
    pub move_speed_bp: i16,
    #[state_hash(ext = 0x5A)]
    pub echo_stomp_sleep: Option<EchoStompSleep>,
    #[state_hash(ext = 0x5E)]
    pub(crate) runtime: Option<ModifierRuntime>,
}

const _: () = assert!(std::mem::size_of::<Modifier>() <= 264);

impl Modifier {
    #[inline]
    pub const fn is_breakable(&self) -> bool {
        self.flags.has(ModifierFlags::BREAKABLE)
    }

    #[inline]
    pub const fn pierces_immunity(&self) -> bool {
        self.flags.has(ModifierFlags::PIERCES_IMMUNITY)
    }

    #[inline]
    pub const fn fixed_duration(&self) -> bool {
        self.flags.has(ModifierFlags::FIXED_DURATION)
    }

    #[inline]
    pub const fn ignore_sr(&self) -> bool {
        self.flags.has(ModifierFlags::IGNORE_SR)
    }

    #[inline]
    pub const fn requires_active_item(&self) -> bool {
        self.flags.has(ModifierFlags::REQUIRES_ACTIVE_ITEM)
    }

    #[inline]
    pub const fn dynamic_allegiance(&self) -> bool {
        self.flags.has(ModifierFlags::DYNAMIC_ALLEGIANCE)
    }

    #[inline]
    pub const fn tick_schedule(&self) -> TickSchedule {
        self.flags.tick_schedule()
    }

    #[inline]
    pub const fn is_leashed(&self) -> bool {
        self.flags.has(ModifierFlags::LEASHED)
    }

    #[inline]
    #[must_use]
    pub const fn with_ignore_sr(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::IGNORE_SR, on);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_breakable(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::BREAKABLE, on);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_pierces_immunity(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::PIERCES_IMMUNITY, on);
        self
    }

    #[inline]
    pub fn set_breakable(&mut self, on: bool) {
        self.flags.set(ModifierFlags::BREAKABLE, on);
    }

    #[inline]
    pub fn set_pierces_immunity(&mut self, on: bool) {
        self.flags.set(ModifierFlags::PIERCES_IMMUNITY, on);
    }

    pub(crate) fn allegiance(&self) -> ModifierAllegiance {
        self.allegiance.unwrap_or_else(|| {
            if modifier_is_harmful(self.kind) {
                ModifierAllegiance::Hostile
            } else {
                ModifierAllegiance::Friendly
            }
        })
    }

    pub(crate) fn is_hostile(&self) -> bool {
        self.allegiance() == ModifierAllegiance::Hostile
    }

    /// Duration changes that affect stats before the modifier expires.
    pub(crate) fn clock_affects_stats(&self) -> bool {
        matches!(
            self.kind,
            ModifierKind::PurgeSlow { .. }
                | ModifierKind::SuppressBuff { .. }
                | ModifierKind::RuneInvisibility
                | ModifierKind::ShadowStrike { .. }
                | ModifierKind::BloodslingerDebuff { .. }
                | ModifierKind::ViperStrike { .. }
                | ModifierKind::StatMod {
                    effect: bota_proto::EffectId::TIME_DILATION_SELFBUFF
                        | bota_proto::EffectId::FIREFLY,
                    ..
                }
        ) || checked_item_modifier(self.kind).is_some_and(|t| {
            t.unslowable_ticks > 0
                && self
                    .ticks_total
                    .zip(self.ticks_left)
                    .is_some_and(|(total, left)| total.saturating_sub(left) == t.unslowable_ticks)
        })
    }

    /// Gives a timed modifier `ticks` more time, and its full length as many:
    /// the time it has already run stays what it was, and its time left never
    /// outgrows the length a view reports. A pause is one more tick each tick.
    pub(crate) fn prolong(&mut self, ticks: u32) {
        let Some(left) = self.ticks_left else {
            return;
        };
        let left = left.saturating_add(ticks);
        let total = self
            .ticks_total
            .map_or(left, |total| total.saturating_add(ticks));
        self.ticks_left = Some(left);
        self.ticks_total = Some(total.max(left));
    }

    /// Raises a timed modifier's time left to at least `ticks`, as [`prolong`](Self::prolong) does.
    pub(crate) fn prolong_to(&mut self, ticks: u32) {
        if let Some(left) = self.ticks_left
            && left < ticks
        {
            self.prolong(ticks - left);
        }
    }

    pub fn new(
        kind: ModifierKind,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        ticks_left: Option<u32>,
    ) -> Modifier {
        let item_mod = checked_item_modifier(kind);
        let mut flags = ModifierFlags::NONE.with_tick_schedule(kind.tick_schedule());
        if let Some(def) = bota_core::effect_def(kind.effect_id()) {
            flags.set(ModifierFlags::FIXED_DURATION, def.fixed_duration);
            flags.set(ModifierFlags::IGNORE_SR, def.ignore_status_resistance);
            flags.set(ModifierFlags::DYNAMIC_ALLEGIANCE, def.dynamic_allegiance);
        }
        if let Some(t) = item_mod {
            if t.fixed_duration {
                flags = flags.with(ModifierFlags::FIXED_DURATION);
            }
            if t.requires_active_item {
                flags = flags.with(ModifierFlags::REQUIRES_ACTIVE_ITEM);
            }
        }
        flags.set(
            ModifierFlags::PIERCES_IMMUNITY,
            default_pierces_immunity(kind, inflictor, item_mod),
        );
        flags.set(ModifierFlags::LEASHED, kind_leashes(kind));
        Modifier {
            kind,
            allegiance: None,
            source,
            inflictor,
            ticks_left,
            ticks_total: ticks_left,
            flags,
            move_speed_bp: 0,
            echo_stomp_sleep: None,
            runtime: None,
            cached_radius: item_mod
                .and_then(|template| template.movement_steal.map(|steal| steal.radius)),
        }
    }
}

pub(crate) fn checked_item_modifier(kind: ModifierKind) -> Option<ItemModifier> {
    let ModifierKind::ItemBuff { item, index, .. } = kind else {
        return None;
    };
    item_def(item)?.modifiers.get(usize::from(index)).copied()
}

/// Whether an entity's modifier list currently grants Debuff Immunity (BKB, Lion Mana Drain Shard, etc.).
pub fn has_debuff_immunity(on_it: &Modifiers) -> bool {
    on_it.active().any(|h| {
        matches!(
            h.kind,
            ModifierKind::SpellImmunity
                | ModifierKind::ManaDrainImmunity { .. }
                | ModifierKind::BladeFury { .. }
        ) || matches!(
            h.kind,
            ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                if flags.has(bota_core::ModFlags::DEBUFF_IMMUNE)
        ) || checked_item_modifier(h.kind).is_some_and(|t| t.debuff_immune)
    })
}

/// Whether a working modifier disables the unit's passives.
pub(crate) fn has_break(on_it: &Modifiers) -> bool {
    break_with_immunity(on_it, has_debuff_immunity(on_it))
}

pub(crate) fn break_with_immunity(on_it: &Modifiers, immune: bool) -> bool {
    on_it.working(immune).any(|held| held.kind.breaks())
}

pub(crate) fn modifier_is_harmful(kind: ModifierKind) -> bool {
    match kind {
        ModifierKind::Periodic {
            effect: bota_proto::EffectId::SHADOW_WORD,
            is_heal,
            ..
        } => !is_heal,
        ModifierKind::Stacks {
            effect: bota_proto::EffectId::INNATE_WEAVE_ARMOR,
            per_stack,
            ..
        } => per_stack.armor_tenths < 0,
        _ => bota_core::effect_def(kind.effect_id()).is_some_and(|def| def.harmful),
    }
}

fn kind_leashes(kind: ModifierKind) -> bool {
    matches!(
        kind,
        ModifierKind::PounceLeash { .. }
            | ModifierKind::ColdFeet { leashed: true, .. }
            | ModifierKind::DeadInTheWater { .. }
    ) || matches!(
        kind,
        ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
            if flags.has(bota_core::ModFlags::LEASHED)
    )
}

fn inflictor_pierces_immunity(inflictor: Option<bota_proto::Inflictor>) -> bool {
    match inflictor {
        Some(bota_proto::Inflictor::Ability(ab)) => {
            bota_core::ability_def(ab).is_some_and(|d| d.pierces != bota_core::Pierces::No)
        }
        Some(bota_proto::Inflictor::Item(item)) => bota_core::item_def(item).is_some_and(|def| {
            matches!(
                def.effect,
                bota_core::UseSpec::TargetEffect(bota_core::TargetEffectSpec {
                    pierces_immunity: true,
                    ..
                }) | bota_core::UseSpec::AreaEffect(bota_core::AreaEffectSpec {
                    pierces_immunity: true,
                    ..
                })
            ) || def
                .carried
                .strikes
                .iter()
                .any(|s| matches!(s, bota_core::Strike::Bash { .. }))
        }),
        None => false,
    }
}

fn default_pierces_immunity(
    kind: ModifierKind,
    inflictor: Option<bota_proto::Inflictor>,
    item_mod: Option<ItemModifier>,
) -> bool {
    use bota_proto::EffectId as Ef;
    if matches!(
        kind.effect_id(),
        Ef::PRIMAL_ROAR_SLOW | Ef::WISP_TETHER_SLOW | Ef::STIFLING_DAGGER_SLOW | Ef::ACID_SPRAY
    ) {
        return false;
    }
    match kind {
        ModifierKind::Dismembered { .. }
        | ModifierKind::SonicWaveDamage { .. }
        | ModifierKind::SonicWaveKnockback { .. }
        | ModifierKind::CounterHelixDamageReduction { .. }
        | ModifierKind::IceBlast { .. }
        | ModifierKind::ViperStrike { .. }
        | ModifierKind::EssenceShiftDebuff
        | ModifierKind::HeartstopperAura { .. }
        | ModifierKind::StatBuff {
            effect: Ef::STATIC_LINK_DEBUFF,
            ..
        }
        | ModifierKind::Stacks {
            effect: Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
            ..
        }
        | ModifierKind::StatMod {
            effect: Ef::MACROPYRE_ICE_SLOW,
            ..
        }
        | ModifierKind::FountainDamage { .. } => true,
        ModifierKind::ItemBuff { .. } => item_mod.is_some_and(|t| t.pierces_immunity),
        ModifierKind::Laid { item, .. } => bota_core::item_def(item)
            .and_then(|d| d.on_attack)
            .is_some_and(|l| l.pierces_immunity),
        ModifierKind::StatMod {
            effect: Ef::ENSNARE,
            flags,
            ..
        } if flags.has(bota_core::ModFlags::BROKEN) => true,
        ModifierKind::StatMod {
            effect: Ef::WINTERS_CURSE_TAUNT,
            ..
        }
        | ModifierKind::Periodic {
            effect: Ef::INFEST_DOT | Ef::ARCANE_CURSE,
            ..
        }
        | ModifierKind::LastWord { .. } => false,
        ModifierKind::Taunted { effect } => {
            matches!(effect, Ef::BERSERKERS_CALL | Ef::HUSKAR_LIFE_BREAK_TAUNT)
        }
        ModifierKind::Spell { ability, .. } => bota_core::ability_def(ability.id())
            .is_some_and(|d| d.pierces != bota_core::Pierces::No),
        ModifierKind::Stunned
        | ModifierKind::Rooted
        | ModifierKind::Disarmed
        | ModifierKind::Control { .. }
        | ModifierKind::AstralStepMark { .. }
        | ModifierKind::StatMod { .. }
        | ModifierKind::Periodic { .. }
        | ModifierKind::Stacks { .. }
        | ModifierKind::Counter { .. } => inflictor_pierces_immunity(inflictor),
        _ => false,
    }
}

/// Whether `held` is a non-piercing harmful debuff currently suppressed (dormant) by
/// Dota 7.33+ Debuff Immunity. Its timer and Magical DoT ticks still run, and any
/// remaining duration takes effect immediately when Debuff Immunity expires.
#[inline]
pub fn modifier_suppressed_by_immunity(held: &Modifier, spell_immune: bool) -> bool {
    spell_immune && held.is_hostile() && !held.pierces_immunity()
}

/// Whether a modifier is disabled: a breakable aura put it on, and a Break
/// holds on its source (not suppressed by Debuff Immunity). It stays on and
/// does nothing until the break lifts, as Dota's: "The aura itself continues
/// to place its buff or debuff on units, but when Break is applied on the
/// source of the aura, the buff or debuff is disabled for the duration"
/// (Liquipedia, Break).
pub fn disabled_in(modifiers: &Table<Modifiers>, held: &Modifier) -> bool {
    held.is_breakable()
        && held
            .source
            .is_some_and(|source| modifiers.get(source).is_some_and(has_break))
}

fn stack_policy(kind: ModifierKind) -> StackPolicy {
    match kind {
        ModifierKind::StatMod {
            stackable: true, ..
        }
        | ModifierKind::BattleHunger {
            stacks_independently: true,
            ..
        } => return StackPolicy::Multiple,
        ModifierKind::BattleHunger { .. } | ModifierKind::PackHunterMark { .. } => {
            return StackPolicy::PerSource;
        }
        ModifierKind::Spell { ability, .. } if ability.per_source() => {
            return StackPolicy::PerSource;
        }
        _ => {}
    }
    bota_core::effect_def(kind.effect_id()).map_or(StackPolicy::Replace, |d| d.stack_policy())
}

/// Whether putting `fresh` on takes `held` off, driven by declarative [`StackPolicy`]
/// plus a small set of identity predicates where multiple variants or keys share a kind.
fn replaces_instance(fresh: &Modifier, held: &Modifier) -> bool {
    let same_kind = std::mem::discriminant(&held.kind) == std::mem::discriminant(&fresh.kind);
    if !same_kind {
        return false;
    }
    if let (
        ModifierKind::ItemBuff {
            item: had_item,
            index: had_index,
            ..
        },
        ModifierKind::ItemBuff { item, index, .. },
    ) = (held.kind, fresh.kind)
    {
        let fresh_family = checked_item_modifier(fresh.kind).and_then(|t| t.lockout_family);
        let held_family = checked_item_modifier(held.kind).and_then(|t| t.lockout_family);
        if fresh_family.is_some() && fresh_family == held_family {
            return true;
        }
        let same_origin = (had_item == item && had_index == index)
            || (!bota_core::is_neutral_item(had_item) && !bota_core::is_neutral_item(item));
        if !same_origin {
            return false;
        }
    }
    let effect = fresh.kind.effect_id();
    if effect == bota_proto::EffectId::FLUX_DEBUFF && held.kind.effect_id() == effect {
        return held.source == fresh.source && held.runtime == fresh.runtime;
    }
    let same_identity = match (held.kind, fresh.kind) {
        // Keep unlanded Earth Spike knock-ups independent so overlapping casts both deal damage.
        (ModifierKind::EarthSpikeStun { damage, .. }, ModifierKind::EarthSpikeStun { .. }) => {
            return damage == 0;
        }
        (
            ModifierKind::GlaivesTransfer {
                partner: old_partner,
                expires_at: old_expiry,
                ..
            },
            ModifierKind::GlaivesTransfer {
                partner,
                expires_at,
                ..
            },
        ) => {
            return old_partner == partner
                && old_expiry == expires_at
                && held.kind.effect_id() == effect;
        }
        (
            ModifierKind::Periodic {
                effect: bota_proto::EffectId::ARCANE_CURSE,
                ..
            },
            ModifierKind::Periodic {
                effect: bota_proto::EffectId::ARCANE_CURSE,
                ..
            },
        ) => return held.inflictor == fresh.inflictor,
        (ModifierKind::Shadowraze { .. }, ModifierKind::Shadowraze { .. }) => {
            return held.ticks_left == Some(0) || held.source == fresh.source;
        }
        (ModifierKind::Journey { ability: had, .. }, ModifierKind::Journey { ability, .. })
        | (
            ModifierKind::DelayedSpell { ability: had, .. },
            ModifierKind::DelayedSpell { ability, .. },
        )
        | (
            ModifierKind::AuraEmitter { ability: had, .. },
            ModifierKind::AuraEmitter { ability, .. },
        ) => return had == ability,
        (ModifierKind::Laid { item: had, .. }, ModifierKind::Laid { item, .. })
        | (
            ModifierKind::LaidMagicResist { item: had, .. },
            ModifierKind::LaidMagicResist { item, .. },
        ) => return had == item,
        (ModifierKind::Spell { ability: had, .. }, ModifierKind::Spell { ability, .. }) => {
            spell_effect(had) == spell_effect(ability)
        }
        (
            ModifierKind::Control {
                control: had,
                effect: had_effect,
            },
            ModifierKind::Control { control, effect },
        ) => had == control && had_effect == effect,
        _ => held.kind.effect_id() == effect,
    };
    if !same_identity {
        return false;
    }
    match stack_policy(fresh.kind) {
        StackPolicy::Multiple => false,
        StackPolicy::PerSource => held.source == fresh.source,
        StackPolicy::Replace | StackPolicy::LockoutFamily(_) => true,
    }
}

/// Everything on an entity right now. Present on every unit; empty when
/// nothing is on.
///
/// Invariant: callers in `systems/` must remove modifiers through
/// [`crate::game::World::remove_modifiers_where`] rather than mutating `.0` directly so
/// cleanup hooks (`temp_mana`, restoration sync, health-pool floor, expiry triggers) always run.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct Modifiers(pub Vec<Modifier>);

impl Modifiers {
    /// Every modifier that has not run out.
    pub fn active(&self) -> impl Iterator<Item = &Modifier> {
        self.0.iter().filter(|held| held.ticks_left != Some(0))
    }

    /// Every active modifier not currently suppressed by Debuff Immunity.
    #[inline]
    pub fn working(&self, immune: bool) -> impl Iterator<Item = &Modifier> {
        self.active()
            .filter(move |held| !modifier_suppressed_by_immunity(held, immune))
    }

    pub(crate) fn promise_ledger(&mut self) -> Option<&mut PromiseLedger> {
        self.0
            .iter_mut()
            .filter(|held| held.ticks_left != Some(0))
            .find_map(|held| match &mut held.runtime {
                Some(ModifierRuntime::FalsePromise(ledger)) => Some(ledger),
                _ => None,
            })
    }

    /// Removes every modifier matching `remove` (preserving relative order of kept modifiers)
    /// and pushes each removed record into `removed`. Returns the number removed.
    pub(crate) fn extract_where(
        &mut self,
        mut remove: impl FnMut(&Modifier) -> bool,
        removed: &mut Vec<Modifier>,
    ) -> usize {
        let mut count = 0;
        self.0.retain(|held| {
            if remove(held) {
                removed.push(*held);
                count += 1;
                false
            } else {
                true
            }
        });
        count
    }

    /// Drops depleted shield/barrier modifiers whose remaining absorption reached `<= 0`.
    pub(crate) fn remove_depleted_barriers(&mut self) {
        self.0.retain(|held| {
            !matches!(held.kind, ModifierKind::RuneShield { left } if left <= 0)
                && !matches!(held.kind, ModifierKind::ConsecratedBarrier { left, .. } if left <= 0)
                && !matches!(held.kind, ModifierKind::Barrier { effect, remaining, .. } if remaining <= 0 && effect != bota_proto::EffectId::REACTIVE_ARMOR_BOMB)
        });
    }

    fn keep_periodic_phase(modifier: &mut Modifier, previous: Option<&Modifier>) {
        let prev_kind = previous.map(|held| held.kind);
        if let (
            ModifierKind::Periodic {
                effect,
                interval_ticks,
                kind,
                is_heal,
                since,
                ..
            },
            Some(ModifierKind::Periodic {
                effect: old_effect,
                interval_ticks: old_interval,
                kind: old_kind,
                is_heal: old_heal,
                since: started,
                ..
            }),
        ) = (&mut modifier.kind, prev_kind)
            && *effect == old_effect
            && *interval_ticks == old_interval
            && *kind == old_kind
            && *is_heal == old_heal
            && previous.is_some_and(|held| {
                held.source == modifier.source && held.inflictor == modifier.inflictor
            })
        {
            *since = started;
        }
    }

    /// The one held instance a [`put`](Self::put) of `fresh` would replace,
    /// when it already equals `fresh` in everything but its timer: an aura
    /// renewing what it holds. Kinds a put admits beside, or carries state
    /// over into, are never renewable, nor are those whose clock is a stat
    /// input.
    pub(crate) fn renewable(&mut self, fresh: &Modifier) -> Option<&mut Modifier> {
        if matches!(
            fresh.kind,
            ModifierKind::ItemBuff { .. } | ModifierKind::Periodic { .. }
        ) || stack_policy(fresh.kind) == StackPolicy::Multiple
            || fresh.clock_affects_stats()
        {
            return None;
        }
        let only = {
            let mut replaced =
                (0..self.0.len()).filter(|&at| replaces_instance(fresh, &self.0[at]));
            let only = replaced.next()?;
            replaced.next().is_none().then_some(only)?
        };
        let held = &mut self.0[only];
        let same = held.ticks_left.is_some_and(|left| left > 0)
            && *held
                == Modifier {
                    ticks_left: held.ticks_left,
                    ticks_total: held.ticks_total,
                    ..*fresh
                };
        same.then_some(held)
    }

    /// Replaces the same kind; Shadowraze replaces only the same source's
    /// record, and a neutral's spell the same spell (the same source's, for
    /// those [`per_source`](bota_core::NeutralAbility::per_source) keeps
    /// apart). Its time left is its full length from here.
    pub fn put(&mut self, mut modifier: Modifier) -> Option<Modifier> {
        if matches!(modifier.kind, ModifierKind::ItemBuff { .. })
            && checked_item_modifier(modifier.kind).is_none()
        {
            return None;
        }
        let previous = self
            .active()
            .find(|held| replaces_instance(&modifier, held));
        let prev_kind = previous.map(|held| held.kind);
        let prev_tango_timer = if modifier.kind.effect_id() == bota_proto::EffectId::TANGO_HEAL {
            previous.and_then(|held| held.ticks_left.map(|left| (left, held.ticks_total)))
        } else {
            None
        };
        Self::keep_periodic_phase(&mut modifier, previous);
        if let ModifierKind::ItemBuff {
            item,
            index,
            since,
            amount,
        } = &mut modifier.kind
        {
            let template = *item_def(*item)?.modifiers.get(usize::from(*index))?;
            if (template.pulse.is_some()
                || template.collection_period.is_some()
                || template.movement_steal.is_some()
                || template.damage_burn_end_pct > 0)
                && let Some(ModifierKind::ItemBuff {
                    since: began,
                    amount: pending,
                    ..
                }) = prev_kind
            {
                *since = began;
                if template.collection_period.is_some() || template.damage_burn_end_pct > 0 {
                    *amount = pending;
                }
            }
        }
        let (ticks_left, ticks_total) = match (prev_tango_timer, modifier.ticks_left) {
            (Some((prev_left, prev_total)), Some(add)) => {
                let left = prev_left.saturating_add(add);
                let total = prev_total.map_or(left, |t| t.saturating_add(add)).max(left);
                (Some(left), Some(total))
            }
            (_, ticks) => (ticks, ticks),
        };
        let modifier = Modifier {
            ticks_left,
            ticks_total,
            ..modifier
        };
        self.0.retain(|held| !replaces_instance(&modifier, held));
        if let ModifierKind::Shadowraze { stacks, .. } = modifier.kind {
            assert!(stacks > 0);
            let left = modifier.ticks_left.expect("a Shadowraze record runs out");
            assert!(left > 0);
            assert!(left <= rules::RAZE_DEBUFF_TICKS);
            let count = self
                .0
                .iter()
                .filter(|held| matches!(held.kind, ModifierKind::Shadowraze { .. }))
                .count();
            assert!(count <= rules::RAZE_MAX_SOURCES);
            if count == rules::RAZE_MAX_SOURCES {
                let at = self
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, held)| matches!(held.kind, ModifierKind::Shadowraze { .. }))
                    .min_by_key(|(_, held)| held.ticks_left.unwrap_or(u32::MAX))
                    .map(|(at, _)| at)
                    .expect("a full Shadowraze source set has an expiry");
                self.0.remove(at);
            }
        }
        self.admit(modifier)
    }

    /// Adds a modifier to a unit that may be full
    /// ([`rules::MAX_MODIFIERS_PER_UNIT`]): the modifier with the least time
    /// left, one that ran out first of all, makes room for it. A unit
    /// carrying nothing but untimed ones takes no more.
    fn admit(&mut self, modifier: Modifier) -> Option<Modifier> {
        let displaced = if self.0.len() >= rules::MAX_MODIFIERS_PER_UNIT {
            let soonest = self
                .0
                .iter()
                .enumerate()
                .filter(|(_, held)| !matches!(held.runtime, Some(ModifierRuntime::FalsePromise(_))))
                .filter_map(|(at, held)| held.ticks_left.map(|left| (left, at)))
                .min();
            let (_, at) = soonest?;
            Some(self.0.remove(at))
        } else {
            None
        };
        self.0.push(modifier);
        displaced
    }

    /// Ticks the modifier of `kind`'s kind from `source` still holds: none when it is not on.
    pub fn held_ticks(&self, kind: ModifierKind, source: Option<Entity>) -> u32 {
        let same = std::mem::discriminant(&kind);
        let effect = kind.effect_id();
        self.active()
            .find(|held| {
                std::mem::discriminant(&held.kind) == same
                    && held.kind.effect_id() == effect
                    && held.source == source
            })
            .and_then(|held| held.ticks_left)
            .unwrap_or(0)
    }

    /// Puts a timed modifier on, adding its time to what the same kind from
    /// the same source already holds, up to `cap` ticks in all.
    pub fn extend(&mut self, modifier: Modifier, cap: u32) {
        let more = modifier.ticks_left.expect("an extended modifier runs out");
        let held = self.held_ticks(modifier.kind, modifier.source);
        self.put(Modifier {
            ticks_left: Some(held.saturating_add(more).min(cap)),
            ..modifier
        });
    }

    /// The count a counted kind holds, `of` making that kind from a count:
    /// zero while none is on.
    pub fn count_of(&self, of: fn(u32) -> ModifierKind) -> u32 {
        let sample = of(0);
        let like = std::mem::discriminant(&sample);
        let effect = sample.effect_id();
        self.active()
            .find(|held| {
                std::mem::discriminant(&held.kind) == like && held.kind.effect_id() == effect
            })
            .and_then(|held| held.kind.stacks())
            .unwrap_or(0)
    }

    /// Sets the count of a counted kind where it stands in the list: put on
    /// last, untimed, by `bearer` with its innate `ability`, when none was on;
    /// taken off at zero.
    pub fn set_count(
        &mut self,
        of: fn(u32) -> ModifierKind,
        count: u32,
        (bearer, ability): (Entity, AbilityId),
    ) {
        let sample = of(0);
        let like = std::mem::discriminant(&sample);
        let effect = sample.effect_id();
        let at = self.0.iter().position(|held| {
            std::mem::discriminant(&held.kind) == like && held.kind.effect_id() == effect
        });
        match (at, count) {
            (Some(at), 0) => {
                self.0.remove(at);
            }
            (Some(at), _) => self.0[at].kind = of(count),
            (None, 0) => {}
            (None, _) => {
                self.admit(Modifier::new(
                    of(count),
                    Some(bearer),
                    Some(Inflictor::Ability(ability)),
                    None,
                ));
            }
        }
    }

    /// Takes off every modifier of one kind from one source, whatever there
    /// is of it.
    pub fn take(&mut self, like: ModifierKind, source: Option<Entity>) {
        let same = std::mem::discriminant(&like);
        let effect = like.effect_id();
        self.0.retain(|held| {
            std::mem::discriminant(&held.kind) != same
                || held.kind.effect_id() != effect
                || held.source != source
        });
    }

    /// The active modifier a neutral's spell left, from `source` when the
    /// spell keeps its sources apart.
    pub fn spell(&self, ability: NeutralAbility, source: Option<Entity>) -> Option<&Modifier> {
        self.active().find(|held| {
            matches!(held.kind, ModifierKind::Spell { ability: it, .. } if it == ability)
                && (!ability.per_source() || held.source == source)
        })
    }

    /// Whether what is on already outranks a fresh modifier an aura hands
    /// out, which then stays off: the one the fresh one would take off is
    /// the stronger instance of the same aura ([`ModifierKind::outranks`]),
    /// and it holds while it lasts, the weaker going on once it has run
    /// out. Of two equal ones the fresh one replaces the other, so the
    /// carrier later in the slots is named on it and its time is the
    /// freshest. Instances of an aura that stacks (a source's own Dragonhide
    /// or Rally) never meet here: each source keeps its own.
    ///
    /// An instance `disabled` says a Break disables ranks below every one
    /// that works.
    pub fn outranks(&self, fresh: &Modifier, disabled: impl Fn(&Modifier) -> bool) -> bool {
        self.active().any(|held| {
            replaces_instance(fresh, held)
                && match (disabled(held), disabled(fresh)) {
                    (false, true) => true,
                    (true, false) => false,
                    _ => held.kind.outranks(fresh.kind),
                }
        })
    }

    fn raze_stacks_in<'a>(mut iter: impl Iterator<Item = &'a Modifier>, caster: Entity) -> u8 {
        iter.find_map(|held| match held.kind {
            ModifierKind::Shadowraze { stacks, .. } if held.source == Some(caster) => Some(stacks),
            _ => None,
        })
        .unwrap_or(0)
    }

    /// Active Shadowraze hits held for this exact caster generation; zero when absent.
    pub fn raze_stacks(&self, caster: Entity) -> u8 {
        Self::raze_stacks_in(self.active(), caster)
    }

    /// Active, unsuppressed Shadowraze stacks held for `caster` (zero while Debuff Immune).
    pub fn working_raze_stacks(&self, caster: Entity) -> u8 {
        Self::raze_stacks_in(self.working(has_debuff_immunity(self)), caster)
    }

    /// The fountain's shots stacked on the unit; zero for none.
    pub fn fountain_damage_stacks(&self) -> u32 {
        self.active()
            .find_map(|held| match held.kind {
                ModifierKind::FountainDamage { stacks } => Some(stacks),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Adds one landed shot of a fountain to its stacks and refreshes them
    /// all to [`rules::FOUNTAIN_STACK_TICKS`].
    pub fn stack_fountain_damage(&mut self, fountain: Option<Entity>) {
        let stacks = self.fountain_damage_stacks().saturating_add(1);
        self.put(Modifier::new(
            ModifierKind::FountainDamage { stacks },
            fountain,
            None,
            Some(rules::FOUNTAIN_STACK_TICKS),
        ));
    }

    /// Adds one successful hit of the raze `inflictor` names and refreshes
    /// its caster's complete stack to [`rules::RAZE_DEBUFF_TICKS`].
    pub fn stack_raze(&mut self, caster: Entity, inflictor: Option<Inflictor>) {
        self.stack_raze_with(caster, inflictor, 0, rules::RAZE_DEBUFF_TICKS);
    }

    /// Adds one successful hit of the raze `inflictor` names and refreshes
    /// its caster's complete stack to `ticks` (status-resistance-adjusted when slowing).
    pub fn stack_raze_with(
        &mut self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        slow_pct: u8,
        ticks: u32,
    ) {
        let stacks = self.raze_stacks(caster).saturating_add(1);
        self.put(Modifier::new(
            ModifierKind::Shadowraze { stacks, slow_pct },
            Some(caster),
            inflictor,
            Some(ticks),
        ));
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn modifier_size_fits_budget() {
        let size = std::mem::size_of::<Modifier>();
        eprintln!("size_of::<Modifier>() = {size}");
        assert!(size <= 264, "Modifier grew beyond 264 B: {size}");
    }
}

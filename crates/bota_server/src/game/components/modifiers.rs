//! What has been put on an entity: what it does, who put it on and with
//! what, how long it holds.

use bota_core::{ItemModifier, ModifierKind, NeutralAbility, item_def, rules, spell_effect};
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
    /// Whether a Break on its source disables it while the break holds: what
    /// a breakable aura put on ([`disabled_in`]).
    pub breakable: bool,
    /// Resolved radius of a timed item callback, captured on creation or refresh.
    #[state_hash(ext = 0xB5)]
    pub cached_radius: Option<i32>,
    #[state_hash(ext = 0x42)]
    pub pierces_immunity: bool,
    #[state_hash(ext = 0x5A)]
    pub move_speed_bp: i16,
    #[state_hash(ext = 0x5A)]
    pub echo_stomp_sleep: Option<EchoStompSleep>,
    #[state_hash(ext = 0x5E)]
    pub(crate) runtime: Option<ModifierRuntime>,
}

impl Modifier {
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
        )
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
        Modifier {
            kind,
            allegiance: None,
            source,
            inflictor,
            ticks_left,
            ticks_total: ticks_left,
            breakable: false,
            pierces_immunity: false,
            move_speed_bp: 0,
            echo_stomp_sleep: None,
            runtime: None,
            cached_radius: checked_item_modifier(kind)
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
    on_it
        .active()
        .any(|held| held.kind.breaks() && !modifier_suppressed_by_immunity(held, immune))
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

fn inflictor_suppressed_by_immunity(inflictor: Option<bota_proto::Inflictor>) -> bool {
    match inflictor {
        Some(bota_proto::Inflictor::Ability(ab)) => {
            !bota_core::ability_def(ab).is_some_and(|d| d.pierces != bota_core::Pierces::No)
        }
        Some(bota_proto::Inflictor::Item(item)) => {
            let pierces = bota_core::item_def(item).is_some_and(|def| {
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
            });
            !pierces
        }
        None => true,
    }
}

fn is_immunity_piercing_kind(kind: ModifierKind) -> bool {
    matches!(
        kind,
        ModifierKind::Dismembered { .. }
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::CounterHelixDamageReduction { .. }
            | ModifierKind::IceBlast { .. }
            | ModifierKind::ViperStrike { .. }
            | ModifierKind::EssenceShiftDebuff
            | ModifierKind::HeartstopperAura { .. }
            | ModifierKind::StatBuff {
                effect: bota_proto::EffectId::STATIC_LINK_DEBUFF,
                ..
            }
            | ModifierKind::Stacks {
                effect: bota_proto::EffectId::TOMBSTONE_ZOMBIE_DEATHLUST,
                ..
            }
            | ModifierKind::StatMod {
                effect: bota_proto::EffectId::MACROPYRE_ICE_SLOW,
                ..
            }
            | ModifierKind::FountainDamage { .. }
    )
}

/// Whether `held` is a non-piercing harmful debuff currently suppressed (dormant) by
/// Dota 7.33+ Debuff Immunity. Its timer and Magical DoT ticks still run, and any
/// remaining duration takes effect immediately when Debuff Immunity expires.
pub fn modifier_suppressed_by_immunity(held: &Modifier, spell_immune: bool) -> bool {
    if !spell_immune || !held.is_hostile() {
        return false;
    }
    if matches!(
        held.kind.effect_id(),
        bota_proto::EffectId::PRIMAL_ROAR_SLOW
            | bota_proto::EffectId::WISP_TETHER_SLOW
            | bota_proto::EffectId::STIFLING_DAGGER_SLOW
    ) {
        return true;
    }
    if held.pierces_immunity || is_immunity_piercing_kind(held.kind) {
        return false;
    }
    match held.kind {
        ModifierKind::ItemBuff { .. } => {
            !checked_item_modifier(held.kind).is_some_and(|t| t.pierces_immunity)
        }
        ModifierKind::Laid { item, .. } => !bota_core::item_def(item)
            .and_then(|d| d.on_attack)
            .is_some_and(|l| l.pierces_immunity),
        ModifierKind::StatMod {
            effect: bota_proto::EffectId::ENSNARE,
            flags,
            ..
        } if flags.has(bota_core::ModFlags::BROKEN) => false,
        ModifierKind::StatMod {
            effect: bota_proto::EffectId::WINTERS_CURSE_TAUNT,
            ..
        }
        | ModifierKind::Periodic {
            effect: bota_proto::EffectId::INFEST_DOT | bota_proto::EffectId::ARCANE_CURSE,
            ..
        }
        | ModifierKind::LastWord { .. } => true,
        ModifierKind::Taunted { effect } => !matches!(
            effect,
            bota_proto::EffectId::BERSERKERS_CALL | bota_proto::EffectId::HUSKAR_LIFE_BREAK_TAUNT
        ),
        ModifierKind::Spell { ability, .. } => !bota_core::ability_def(ability.id())
            .is_some_and(|d| d.pierces != bota_core::Pierces::No),
        ModifierKind::Stunned
        | ModifierKind::Rooted
        | ModifierKind::Disarmed
        | ModifierKind::Control { .. }
        | ModifierKind::AstralStepMark { .. }
        | ModifierKind::StatMod { .. }
        | ModifierKind::Periodic { .. }
        | ModifierKind::Stacks { .. } => inflictor_suppressed_by_immunity(held.inflictor),
        _ => true,
    }
}

/// Whether a modifier is disabled: a breakable aura put it on, and a Break
/// holds on its source (not suppressed by Debuff Immunity). It stays on and
/// does nothing until the break lifts, as Dota's: "The aura itself continues
/// to place its buff or debuff on units, but when Break is applied on the
/// source of the aura, the buff or debuff is disabled for the duration"
/// (Liquipedia, Break).
pub fn disabled_in(modifiers: &Table<Modifiers>, held: &Modifier) -> bool {
    held.breakable
        && held
            .source
            .is_some_and(|source| modifiers.get(source).is_some_and(has_break))
}

/// Whether putting `fresh` on takes `held` off: one of the same kind, save
/// that a Shadowraze record leaves the other casters' standing ones, and that
/// a neutral's spell replaces the one showing the same effect (the three
/// Water Bubbles are one modifier), but only from its own source for a
/// stacking aura or a strike. Handed Flux burns also keep their original caster identity.
fn replaces_instance(fresh: &Modifier, held: &Modifier) -> bool {
    let effect = bota_proto::EffectId::FLUX_DEBUFF;
    if fresh.kind.effect_id() == effect && held.kind.effect_id() == effect {
        return held.source == fresh.source && held.runtime == fresh.runtime;
    }
    replaces(fresh, held)
}

fn replaces(fresh: &Modifier, held: &Modifier) -> bool {
    match (held.kind, fresh.kind) {
        (ModifierKind::AstralStepMark { .. }, ModifierKind::AstralStepMark { .. }) => false,
        (ModifierKind::PackHunterMark { .. }, ModifierKind::PackHunterMark { .. }) => {
            held.source == fresh.source
        }
        // Keep unlanded Earth Spike knock-ups independent so overlapping casts both deal damage.
        (ModifierKind::EarthSpikeStun { damage, .. }, ModifierKind::EarthSpikeStun { .. }) => {
            damage == 0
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
            old_partner == partner
                && old_expiry == expires_at
                && held.kind.effect_id() == fresh.kind.effect_id()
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
        ) => held.inflictor == fresh.inflictor,
        // Essence Shift and Saltwater Shiv stacks are independently timed.
        (ModifierKind::EssenceShiftBuff { .. }, ModifierKind::EssenceShiftBuff { .. })
        | (ModifierKind::EssenceShiftDebuff, ModifierKind::EssenceShiftDebuff) => false,
        (ModifierKind::Periodic { effect: had, .. }, ModifierKind::Periodic { effect, .. })
            if had == bota_proto::EffectId::ORACLE_PURIFYING_FLAMES && had == effect =>
        {
            false
        }
        (ModifierKind::StatBuff { effect: had, .. }, ModifierKind::StatBuff { effect, .. })
            if matches!(
                effect,
                bota_proto::EffectId::SALTWATER_SHIV_DEBUFF
                    | bota_proto::EffectId::SALTWATER_SHIV_BUFF
            ) && had == effect =>
        {
            false
        }
        (ModifierKind::Journey { ability: had, .. }, ModifierKind::Journey { ability, .. }) => {
            had == ability
        }
        (
            ModifierKind::DelayedSpell { ability: had, .. },
            ModifierKind::DelayedSpell { ability, .. },
        )
        | (
            ModifierKind::AuraEmitter { ability: had, .. },
            ModifierKind::AuraEmitter { ability, .. },
        ) => had == ability,

        (
            ModifierKind::Control {
                control: had,
                effect: had_effect,
            },
            ModifierKind::Control { control, effect },
        ) => {
            had == control
                && had_effect == effect
                && (!bota_core::effect_def(effect).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
        (ModifierKind::BonusArmor { effect: had, .. }, ModifierKind::BonusArmor { effect, .. }) => {
            had == effect
                && (!bota_core::effect_def(effect).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
        (ModifierKind::Shadowraze { .. }, ModifierKind::Shadowraze { .. }) => {
            held.ticks_left == Some(0) || held.source == fresh.source
        }
        (ModifierKind::Spell { ability: had, .. }, ModifierKind::Spell { ability, .. }) => {
            spell_effect(had) == spell_effect(ability)
                && (!ability.per_source() || held.source == fresh.source)
        }
        (
            ModifierKind::ItemBuff {
                item: had_item,
                index: had_index,
                ..
            },
            ModifierKind::ItemBuff { item, index, .. },
        ) => {
            let fresh_family =
                checked_item_modifier(fresh.kind).and_then(|template| template.lockout_family);
            let held_family =
                checked_item_modifier(held.kind).and_then(|template| template.lockout_family);
            if fresh_family.is_some() && fresh_family == held_family {
                return true;
            }
            let effect = fresh.kind.effect_id();
            let same_origin = (had_item == item && had_index == index)
                || (!bota_core::is_neutral_item(had_item) && !bota_core::is_neutral_item(item));
            held.kind.effect_id() == effect
                && same_origin
                && (!bota_core::effect_def(effect).is_some_and(|def| def.per_source)
                    || held.source == fresh.source)
        }
        // What one item lays freshens its own; another item's stays.
        (ModifierKind::Laid { item: had, .. }, ModifierKind::Laid { item, .. }) => had == item,
        (
            ModifierKind::LaidMagicResist { item: had, .. },
            ModifierKind::LaidMagicResist { item, .. },
        ) => had == item,
        // Each Regeneration Rune taken is an instance of its own
        // [LIQ Runes].
        (ModifierKind::RuneRegeneration { .. }, ModifierKind::RuneRegeneration { .. }) => false,
        // Each Sadist kill stack has its own independent duration.
        (ModifierKind::SadistStack { .. }, ModifierKind::SadistStack { .. }) => false,
        // Multiple Eye of the Storm clouds stack independently (e.g. via Refresher Orb).
        (ModifierKind::EyeOfTheStorm { .. }, ModifierKind::EyeOfTheStorm { .. }) => false,
        // Battle Hunger with Aghanim's Shard stacks independently; without Shard, recasting refreshes.
        (
            ModifierKind::BattleHunger { .. },
            ModifierKind::BattleHunger {
                stacks_independently,
                ..
            },
        ) => !stacks_independently && held.source == fresh.source,
        (ModifierKind::Taunted { effect: had }, ModifierKind::Taunted { effect }) => had == effect,
        (
            ModifierKind::StatMod { effect: had, .. },
            ModifierKind::StatMod {
                effect, stackable, ..
            },
        ) => {
            !stackable
                && had == effect
                && (!bota_core::effect_def(effect).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
        (ModifierKind::Periodic { effect: had, .. }, ModifierKind::Periodic { effect, .. }) => {
            effect != bota_proto::EffectId::LINA_SLOW_BURN
                && had == effect
                && (!bota_core::effect_def(effect).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
        // Each Refraction barrier has its own capacity and is spent independently.
        (
            ModifierKind::Barrier { .. },
            ModifierKind::Barrier {
                effect: bota_proto::EffectId::REFRACTION_ABSORB,
                ..
            },
        ) => false,
        // Each invisibility is its own: Glimmer Cape's barrier and secondary fade outlast a
        // Shadow Amulet or Shadow Blade put on over it, and either keeps its backstab.
        (ModifierKind::StatBuff { effect: had, .. }, ModifierKind::StatBuff { effect, .. })
        | (ModifierKind::ItemInvis { effect: had, .. }, ModifierKind::ItemInvis { effect, .. })
        | (ModifierKind::Barrier { effect: had, .. }, ModifierKind::Barrier { effect, .. })
        | (ModifierKind::Counter { effect: had, .. }, ModifierKind::Counter { effect, .. })
        | (ModifierKind::Stacks { effect: had, .. }, ModifierKind::Stacks { effect, .. }) => {
            had == effect
                && (!bota_core::effect_def(effect).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
        _ => {
            std::mem::discriminant(&held.kind) == std::mem::discriminant(&fresh.kind)
                && (!bota_core::effect_def(fresh.kind.effect_id()).is_some_and(|e| e.per_source)
                    || held.source == fresh.source)
        }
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
        ) || fresh.kind.effect_id() == bota_proto::EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF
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
        if modifier.kind.effect_id() == bota_proto::EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF {
            // Each reverberating hit has its own duration and can be dispelled.
            modifier.ticks_total = modifier.ticks_left;
            return self.admit(modifier);
        }
        let previous = self
            .active()
            .find(|held| replaces_instance(&modifier, held));
        let prev_kind = previous.map(|held| held.kind);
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
                || template.movement_steal.is_some())
                && let Some(ModifierKind::ItemBuff {
                    since: began,
                    amount: pending,
                    ..
                }) = prev_kind
            {
                *since = began;
                if template.collection_period.is_some() {
                    *amount = pending;
                }
            }
        }
        let modifier = Modifier {
            ticks_total: modifier.ticks_left,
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

    /// Active Shadowraze hits held for this exact caster generation; zero
    /// when absent.
    pub fn raze_stacks(&self, caster: Entity) -> u8 {
        self.active()
            .find_map(|held| match held.kind {
                ModifierKind::Shadowraze { stacks, .. } if held.source == Some(caster) => {
                    Some(stacks)
                }
                _ => None,
            })
            .unwrap_or(0)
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

//! Active and passive neutral artifact mechanics.
//!
//! Uses shared push, projectile, modifier, hit, and illusion primitives.

use bota_core::{
    Control, ItemDef, ItemPotency, ModifierKind, NeutralActive, NeutralAttack, NeutralCast,
    NeutralPassive, UseSpec, clamp_to_map, item_def, point_ahead, rules, ticks_of_ms,
};
use bota_proto::{
    Angle, DamageKind, EffectId, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2,
};

use super::ItemProjectile;
use crate::engine::{Fnv, Specimen, StateHash, state_hash};
use crate::game::specialist::AttackPrd;
use crate::game::{
    AreaQuery, Dispel, DispelPower, Entity, GoldPool, Hit, ItemStack, Landed, Modifier, Pierce,
    Purpose, Radius, RemovalReason, Tree, World, wire_id,
};

use crate::game::systems::hitting::DamageSourceClass;
use crate::game::systems::illusion::{IllusionLifetime, IllusionSpec};

pub(crate) const DORMANT_CURIO: ItemId = ItemId(167);
pub(crate) const RED_LEDGER: ItemId = ItemId(168);
#[cfg(test)]
pub(crate) const SEEDS_OF_SERENITY: ItemId = ItemId(171);
pub(crate) const FORAGERS_KIT: ItemId = ItemId(172);
pub(crate) const STONEFEATHER_SATCHEL: ItemId = ItemId(174);
#[cfg(test)]
pub(crate) const PSYCHIC_HEADBAND: ItemId = ItemId(182);
pub(crate) const SAFETY_BUBBLE: ItemId = ItemId(183);
pub(crate) const JIDI_POLLEN_BAG: ItemId = ItemId(185);
pub(crate) const BRICK: ItemId = ItemId(186);
pub(crate) const GUNPOWDER_GAUNTLETS: ItemId = ItemId(189);
pub(crate) const DEFIANT_SHELL: ItemId = ItemId(190);
pub(crate) const SPELLSLINGER: ItemId = ItemId(192);
pub(crate) const MANA_DRAUGHT: ItemId = ItemId(193);
pub(crate) const PROPHETS_PENDULUM: ItemId = ItemId(198);
pub(crate) const BALMHOOK: ItemId = ItemId(201);
pub(crate) const RATTLECAGE: ItemId = ItemId(202);
pub(crate) const STORMCRAFTER: ItemId = ItemId(203);
pub(crate) const ENCHANTERS_BAUBLE: ItemId = ItemId(204);
pub(crate) const VILE_PHIAL: ItemId = ItemId(207);
pub(crate) const SERRATED_SHIV: ItemId = ItemId(208);
pub(crate) const FALLEN_SKY: ItemId = ItemId(210);
pub(crate) const FLICKER: ItemId = ItemId(211);
pub(crate) const MIND_BREAKER: ItemId = ItemId(213);
pub(crate) const DIVINE_REGALIA: ItemId = ItemId(214);
pub(crate) const HEAVY_BLADE: ItemId = ItemId(215);
pub(crate) const CONJURERS_CATALYST: ItemId = ItemId(218);
pub(crate) const GIANTS_RING: ItemId = ItemId(219);
pub(crate) const RIFTSHADOW_PRISM: ItemId = ItemId(221);
pub(crate) const ENHANCEMENT_AUDACIOUS: ItemId = ItemId(227);
#[cfg(test)]
pub(crate) const BOOK_OF_THE_DEAD: ItemId = ItemId(220);

/// A quarter turn, in brads.
const QUARTER_TURN: u16 = 1 << 14;

/// Book of the Dead's summons: two Demonic Warriors and two Demonic Archers (its tooltip).
const DEMONIC_SUMMONS: [&bota_core::UnitDef; 4] = [
    &bota_core::NECRONOMICON_WARRIOR,
    &bota_core::NECRONOMICON_WARRIOR,
    &bota_core::NECRONOMICON_ARCHER,
    &bota_core::NECRONOMICON_ARCHER,
];

/// Safety Bubble's barrier is kept in hundredths of a hit point, so that Dormant Curio's 162.5
/// is whole.
pub(crate) const BUBBLE_SCALE: i32 = 100;

/// The hundredths a Safety Bubble holding `left` of them soaks of a hit of `hit_points`. The
/// scaling is taken in `i64`, so no hit is too large for it.
fn bubble_soak(hit_points: i32, left: i32) -> i32 {
    let wanted = i64::from(hit_points.max(0)) * i64::from(BUBBLE_SCALE);
    // Never more than `left`, an `i32` itself.
    wanted.min(i64::from(left.max(0))) as i32
}

// Every runtime list is bounded per owner, so one carrier's volume never evicts another's state.

/// Fallen Sky drops one caster has pending at once; a newer one replaces its oldest.
pub const MAX_FALLEN_SKIES: usize = 64;
/// Neutral damage over time one target suffers at once: one per item, a fresh one replacing it.
pub const MAX_NEUTRAL_DOTS: usize = 128;
/// Vile Phial hit counters one attacker keeps at once; a newer one replaces its oldest.
/// Spellslinger restores one caster has running at once; past it, a new restore joins the newest.
pub const MAX_SPELLSLINGERS: usize = 64;
/// Prophet's Pendulum pools one carrier has running at once; past it, damage is not delayed.
pub const MAX_PENDULUMS: usize = 512;
/// Flicker blinks in place this long after its carrier takes player damage (build 6997
/// tooltip: "If cast within 3 seconds of receiving player damage, it will blink in place").
const FLICKER_DAMAGE_WINDOW: u32 = 3 * rules::TICKS_PER_SECOND;

// Declare each row's fields in their fingerprint order.
macro_rules! neutral_row {
    ($($(#[$doc:meta])* $vis:vis struct $name:ident {
        $($field_vis:vis $field:ident: $ty:ty,)+
    })+) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        $vis struct $name {
            $($field_vis $field: $ty,)+
        }
        state_hash!($name { $($field),+ });
    )+};
}

neutral_row! {
    /// Passive recharging barrier for Safety Bubble, `left` in hundredths of a hit point
    /// ([`BUBBLE_SCALE`]).
    pub struct SafetyBubbleState {
        pub entity: Entity,
        pub left: i32,
        pub restore_at: u32,
    }

    struct PulseClock {
        interval: u32,
        next_tick: u32,
        pulses_left: u8,
    }

    /// Periodic mana restore tick for Spellslinger; the last pulse pays what is `remaining`.
    pub struct SpellslingerBuff {
        pub entity: Entity,
        pub mana_per_pulse: i32,
        pub remaining: i32,
        clock: PulseClock,
    }

    /// Delayed damage pool for Prophet's Pendulum.
    pub struct PendulumPool {
        pub entity: Entity,
        pub source: Option<Entity>,
        pub remaining: i32,
        pub per_pulse: i32,
        pub spares: bool,
        clock: PulseClock,
    }

    /// Active periodic damage debuff for Vile Phial or Jidi Pollen Bag, beating while its
    /// debuff lasts and on the tick `ends_at` the debuff runs out.
    pub struct NeutralDot {
        pub source: Entity,
        pub target: Entity,
        pub item: ItemId,
        pub damage: i32,
        clock: PulseClock,
        pub damage_amp_bp: i32,
        pub ends_at: u32,
    }

    /// Delayed meteor landing for Fallen Sky.
    pub struct FallenSkyDrop {
        pub caster: Entity,
        pub team: Team,
        pub at: Vec2,
        pub land_tick: u32,
        pub amp_bp: i32,
    }
}

/// Damage accumulator for Rattlecage or Conjurer's Catalyst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct DamageAccum {
    pub entity: Entity,
    #[state_hash(ext = 0xEA)]
    pub target: Option<Entity>,
    pub accum: i32,
    pub reset_at: u32,
    pub ready_at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(as_u8)]
enum ForagedItem {
    Toadstool,
    Nut,
    Ringcap,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
struct Foraging {
    trees: Vec<Tree>,
    refresh_at: u32,
    standing: Option<ForageStand>,
    reward: Option<ForagedItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
struct ForageStand {
    tree: Tree,
    at: Vec2,
    since: u32,
}

/// The capacity left of a barrier of `class`; none for a modifier that is no such barrier. An
/// item's pure-damage barrier counts among those against all damage.
fn barrier_of_class(kind: &mut ModifierKind, class: bota_core::BarrierKind) -> Option<&mut i32> {
    use bota_core::BarrierKind;
    match kind {
        ModifierKind::Barrier {
            kind, remaining, ..
        } if *kind == class => Some(remaining),
        ModifierKind::ItemInvis {
            magic_barrier_left, ..
        } if class == BarrierKind::Magical => Some(magic_barrier_left),
        ModifierKind::RuneShield { left } | ModifierKind::ConsecratedBarrier { left, .. }
            if class == BarrierKind::All =>
        {
            Some(left)
        }
        ModifierKind::ItemBuff {
            item,
            index,
            amount,
            ..
        } => {
            let barrier =
                bota_core::ITEMS[usize::from(item.0)].modifiers[usize::from(*index)].barrier?;
            let of = match barrier.kind {
                DamageKind::Magical => BarrierKind::Magical,
                DamageKind::Physical => BarrierKind::Physical,
                DamageKind::Pure => BarrierKind::All,
            };
            (of == class).then_some(amount)
        }
        _ => None,
    }
}

impl PulseClock {
    fn new(now: u32, duration: u32, interval: u32) -> Self {
        debug_assert!(interval > 0);
        let pulses_left = (duration / interval).clamp(1, u32::from(u8::MAX)) as u8;
        Self {
            interval,
            next_tick: now + interval,
            pulses_left,
        }
    }

    fn advance(&mut self, now: u32) -> bool {
        if now < self.next_tick {
            return false;
        }
        self.pulses_left = self.pulses_left.saturating_sub(1);
        self.next_tick = now + self.interval;
        true
    }

    fn take_due(&mut self, now: u32, per_pulse: i32, remaining: &mut i32) -> Option<i32> {
        if !self.advance(now) {
            return None;
        }
        let amount = if self.running() {
            per_pulse.min(*remaining)
        } else {
            *remaining
        };
        *remaining -= amount;
        Some(amount)
    }

    fn running(self) -> bool {
        self.pulses_left > 0
    }
}

/// Match state for neutral artifacts.
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct NeutralItemsState {
    pub safety_bubbles: Vec<SafetyBubbleState>,
    /// Block of Cheese Savory Shield idle-recharge timers (`(entity, restore_at)`).
    pub cheese_barriers: Vec<(Entity, u32)>,
    pub spellslingers: Vec<SpellslingerBuff>,
    pub pendulums: Vec<PendulumPool>,
    pub dots: Vec<NeutralDot>,
    pub rattlecages: Vec<DamageAccum>,
    pub catalysts: Vec<DamageAccum>,
    foraging: Vec<(Entity, Foraging)>,
    pub fallen_skies: Vec<FallenSkyDrop>,
    /// Heroes whose Divine Regalia broke on death (M4).
    pub broken_regalia: Vec<Entity>,
    /// Seats with Dormant Curio next-craft potency boost (`(slot, bonus_pct)`).
    pub curio_boost: Vec<(SlotId, i32)>,
    /// Red Ledger marked target per seat (`(slot, target_hero)`).
    pub red_ledger_marks: Vec<(SlotId, Entity)>,
    /// Next trample tick per Giant's Ring carrier.
    pub trample_next: Vec<(Entity, u32)>,
    /// The last tick each Flicker carrier took player damage, within the last
    /// [`FLICKER_DAMAGE_WINDOW`].
    pub flicker_struck: Vec<(Entity, u32)>,
}

impl NeutralItemsState {
    pub(in crate::game::systems) fn curio_bonus(&self, slot: SlotId) -> i32 {
        self.curio_boost
            .iter()
            .find_map(|&(owner, bonus)| (owner == slot).then_some(bonus))
            .unwrap_or(0)
    }
}

pub(in crate::game::systems) fn artifact_potency(curio: i32, _bonus: i32) -> i32 {
    100 + curio
}

// The neutral extension predates the general Vec hash and uses 32-bit counts.
fn hash_entries<T: StateHash>(entries: &[T], fnv: &mut Fnv) {
    fnv.u32(entries.len() as u32);
    for entry in entries {
        entry.state_hash(fnv);
    }
}

/// Appends `entry`, of whose owner `entries` keeps at most `limit`: past it, that owner's oldest
/// entry gives way, never another owner's.
fn push_owned<T>(entries: &mut Vec<T>, limit: usize, entry: T, owner: impl Fn(&T) -> Entity) {
    debug_assert!(limit > 0);
    let of = owner(&entry);
    let held = entries.iter().filter(|held| owner(held) == of).count();
    debug_assert!(held <= limit);
    if held >= limit
        && let Some(oldest) = entries.iter().position(|held| owner(held) == of)
    {
        entries.remove(oldest);
    }
    entries.push(entry);
}

impl DamageAccum {
    fn add(
        entries: &mut Vec<Self>,
        (entity, target): (Entity, Option<Entity>),
        amount: i32,
        def: &ItemDef,
        now: u32,
        reset_ticks: u32,
        cooldown: u32,
    ) -> u32 {
        let entry = if let Some(entry) = entries
            .iter_mut()
            .find(|e| e.entity == entity && e.target == target)
        {
            entry
        } else {
            const MAX_TARGETS_PER_CASTER: usize = 128;
            push_owned(
                entries,
                MAX_TARGETS_PER_CASTER,
                Self {
                    entity,
                    target,
                    accum: 0,
                    reset_at: 0,
                    ready_at: 0,
                },
                |entry| entry.entity,
            );
            entries.last_mut().expect("just pushed")
        };
        entry.accum = entry.accum.saturating_add(amount);
        entry.reset_at = now + reset_ticks;
        let threshold = def.value_int("damage_threshold").max(1);
        if entry.accum < threshold || (cooldown != 0 && now < entry.ready_at) {
            return 0;
        }
        let procs = (entry.accum / threshold).min(64) as u32;
        entry.accum %= threshold;
        if cooldown != 0 {
            entry.ready_at = now + cooldown;
        }
        procs
    }
}

impl NeutralItemsState {
    /// One damage over time per target and item: a fresh one replaces the old, so the list is
    /// bounded by its targets.
    fn insert_dot(&mut self, dot: NeutralDot) {
        self.dots
            .retain(|d| d.target != dot.target || d.item != dot.item);
        push_owned(&mut self.dots, MAX_NEUTRAL_DOTS, dot, |dot| dot.target);
    }

    /// Books a share of damage Prophet's Pendulum delays, unless `target` already runs
    /// [`MAX_PENDULUMS`] pools. A pool laid the same tick by the same source joins it
    /// when both pay whole pulses, which repays the same amounts on the same ticks.
    #[must_use]
    fn book_pendulum(&mut self, pool: PendulumPool) -> bool {
        let pays_whole = |p: &PendulumPool| {
            i64::from(p.per_pulse) * i64::from(p.clock.pulses_left) <= i64::from(p.remaining)
        };
        let mut held = 0;
        for booked in self
            .pendulums
            .iter_mut()
            .filter(|p| p.entity == pool.entity)
        {
            if booked.source == pool.source
                && booked.spares == pool.spares
                && booked.clock == pool.clock
                && pays_whole(booked)
                && pays_whole(&pool)
            {
                booked.remaining = booked.remaining.saturating_add(pool.remaining);
                booked.per_pulse = booked.per_pulse.saturating_add(pool.per_pulse);
                return true;
            }
            held += 1;
        }
        if held >= MAX_PENDULUMS {
            return false;
        }
        self.pendulums.push(pool);
        true
    }

    fn ensure_safety_bubble(
        &mut self,
        entity: Entity,
        shield: i32,
        now: u32,
    ) -> &mut SafetyBubbleState {
        let index = self
            .safety_bubbles
            .iter()
            .position(|b| b.entity == entity)
            .unwrap_or_else(|| {
                let index = self.safety_bubbles.len();
                self.safety_bubbles.push(SafetyBubbleState {
                    entity,
                    left: shield,
                    restore_at: now,
                });
                index
            });
        &mut self.safety_bubbles[index]
    }

    fn safety_bubble_mut(&mut self, entity: Entity) -> Option<&mut SafetyBubbleState> {
        self.safety_bubbles.iter_mut().find(|b| b.entity == entity)
    }

    /// Registers or refreshes Block of Cheese Savory Shield's idle-recharge entry.
    pub(crate) fn arm_cheese_barrier(&mut self, entity: Entity, now: u32) {
        if let Some((_, at)) = self.cheese_barriers.iter_mut().find(|(e, _)| *e == entity) {
            *at = now;
        } else {
            self.cheese_barriers.push((entity, now));
        }
    }
}

impl StateHash for NeutralItemsState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if *self == Self::default() {
            return;
        }
        fnv.u8(0xEA);
        hash_entries(&self.safety_bubbles, fnv);
        if !self.cheese_barriers.is_empty() {
            fnv.u8(0xC2);
            hash_entries(&self.cheese_barriers, fnv);
        }
        hash_entries(&self.spellslingers, fnv);
        hash_entries(&self.pendulums, fnv);
        hash_entries(&self.dots, fnv);
        hash_entries(&self.rattlecages, fnv);
        hash_entries(&self.catalysts, fnv);
        if !self.foraging.is_empty() {
            fnv.u8(0xEA);
            hash_entries(&self.foraging, fnv);
        }
        hash_entries(&self.fallen_skies, fnv);
        hash_entries(&self.broken_regalia, fnv);
        hash_entries(&self.curio_boost, fnv);
        hash_entries(&self.red_ledger_marks, fnv);
        hash_entries(&self.trample_next, fnv);
        hash_entries(&self.flicker_struck, fnv);
    }
}

/// Compute Stonefeather Satchel's active-mode carried stats (Feathers vs Stones).
/// Newly crafted items default to `active = true` (Feathers); toggling switches to Stones.
/// Build 6997: Feathers "increase ... distance of forced movement effects applied to the wearer
/// by %knockback_resistance%%%", Rocks decrease it as much: a signed resistance.
pub(crate) fn stonefeather_bonus(active: bool, potency: i32) -> bota_core::Carried {
    let Some(def) = item_def(STONEFEATHER_SATCHEL) else {
        return bota_core::Carried::default();
    };
    let resistance = def.curio_value(
        "knockback_resistance",
        def.value_int("knockback_resistance") * 100,
        potency,
    );
    if !active {
        // Stones mode: +5 armor, +30% universal forced-movement resistance.
        bota_core::Carried {
            armor: Fixed::from_int(def.value_int("rocks_armor")),
            all_knockback_resist_bp: resistance,
            ..bota_core::Carried::default()
        }
    } else {
        // Feathers mode: +15 flat movement speed, forced movement 30% longer.
        bota_core::Carried {
            flat_move_speed: def.value_int("feather_movespeed"),
            all_knockback_resist_bp: -resistance,
            ..bota_core::Carried::default()
        }
    }
}

/// Scale an enchantment's carried stats by Enchanter's Bauble bonus percentage (`100 + pct`).
pub(crate) fn scale_enchantment_carried(
    c: bota_core::Carried,
    artifact_level: u8,
    potency: i32,
) -> bota_core::Carried {
    let Some(def) = item_def(ENCHANTERS_BAUBLE) else {
        return c;
    };
    let base = def.value_int("enchantment_bonus_base");
    let growth = def.curio_value(
        "enchantment_bonus_growth",
        def.value_int("enchantment_bonus_growth"),
        potency,
    );
    let steps = i32::from(artifact_level.saturating_sub(1));
    amplify_enchantment(c, 100 + base + growth * steps)
}

fn amplify_enchantment(c: bota_core::Carried, mult: i32) -> bota_core::Carried {
    let scale = |v: i32| v * mult / 100;
    let scale_pos = |v: i32| if v > 0 { scale(v) } else { v };
    let scale_fixed = |f: Fixed| {
        if f > Fixed::ZERO {
            Fixed {
                raw: (i64::from(f.raw) * i64::from(mult) / 100) as i32,
            }
        } else {
            f
        }
    };
    bota_core::Carried {
        attributes: bota_proto::Attributes {
            strength: scale_fixed(c.attributes.strength),
            agility: scale_fixed(c.attributes.agility),
            intelligence: scale_fixed(c.attributes.intelligence),
        },
        move_speed: scale_pos(c.move_speed),
        flat_move_speed: scale_pos(c.flat_move_speed),
        move_speed_pct: scale_pos(c.move_speed_pct),
        damage: scale_pos(c.damage),
        base_damage_pct: scale_pos(c.base_damage_pct),
        attack_speed: scale_pos(c.attack_speed),
        armor: scale_fixed(c.armor),
        hp: scale_pos(c.hp),
        hp_pct: scale_pos(c.hp_pct),
        mana: scale_pos(c.mana),
        mana_pct: scale_pos(c.mana_pct),
        hp_regen: scale_fixed(c.hp_regen),
        mana_regen: scale_fixed(c.mana_regen),
        evasion: bota_core::Odds::parts(
            ((u64::from(c.evasion.get()) * mult.max(0) as u64) / 100)
                .min(u64::from(bota_core::Odds::WHOLE)) as u32,
        ),
        magic_resist_bp: scale_pos(c.magic_resist_bp),
        lifesteal_pct: scale_pos(c.lifesteal_pct),
        spell_lifesteal_pct: scale_pos(c.spell_lifesteal_pct),
        restoration_amp_bp: scale_pos(c.restoration_amp_bp),
        spell_amp_pct: scale_pos(c.spell_amp_pct),
        status_resist_bp: scale_pos(c.status_resist_bp),
        mana_cost_cut_bp: scale_pos(c.mana_cost_cut_bp),
        cast_speed_pct: scale_pos(c.cast_speed_pct),
        cast_time_reduction_pct: scale_pos(c.cast_time_reduction_pct),
        cast_range_bonus: scale_pos(c.cast_range_bonus),
        cooldown_cut_bp: scale_pos(c.cooldown_cut_bp),
        melee_range: scale_pos(c.melee_range),
        ranged_range: scale_pos(c.ranged_range),
        night_vision: scale_pos(c.night_vision),
        max_hp_regen_bp: scale_pos(c.max_hp_regen_bp),
        bonus_gpm: scale_pos(c.bonus_gpm),
        primary_stat: scale_pos(c.primary_stat),
        primary_stat_universal: scale_pos(c.primary_stat_universal),
        debuff_amp_pct: scale_pos(c.debuff_amp_pct),
        attack_magic_damage: scale_pos(c.attack_magic_damage),
        bat_reduce_pct: scale_pos(c.bat_reduce_pct),
        knockback_resist_bp: scale_pos(c.knockback_resist_bp),
        ..c
    }
}

impl World {
    /// Clears per-entity (and optional per-slot) neutral artifact runtime state.
    /// When `keep_persistent` is true (normal hero death), preserves `broken_regalia`,
    /// `curio_boost`, and `red_ledger_marks` while purging active combat
    /// transients so immediate buyback cannot inherit stale DoTs, pendulums, or drops.
    pub(crate) fn clear_neutral_items_rt_for(
        &mut self,
        entity: Entity,
        slot: Option<SlotId>,
        keep_persistent: bool,
    ) {
        let rt = &mut self.neutral_items_rt;
        rt.safety_bubbles.retain(|b| b.entity != entity);
        rt.cheese_barriers.retain(|&(e, _)| e != entity);
        rt.spellslingers.retain(|s| s.entity != entity);
        rt.pendulums.retain(|p| p.entity != entity);
        rt.dots.retain(|d| d.source != entity && d.target != entity);
        rt.rattlecages.retain(|r| r.entity != entity);
        rt.catalysts
            .retain(|c| c.entity != entity && c.target != Some(entity));
        rt.fallen_skies.retain(|f| f.caster != entity);
        rt.trample_next.retain(|&(e, _)| e != entity);
        rt.flicker_struck.retain(|&(e, _)| e != entity);
        if let Some((_, state)) = rt.foraging.iter_mut().find(|(owner, _)| *owner == entity) {
            state.standing = None;
        }
        if !keep_persistent {
            rt.foraging.retain(|&(owner, _)| owner != entity);
            rt.broken_regalia.retain(|&e| e != entity);
            rt.red_ledger_marks.retain(|&(_, target)| target != entity);
            if let Some(s) = slot {
                self.clear_neutral_items_rt_slot(s);
            }
        }
    }

    /// Clears Curio boosts and Red Ledger marks so a reused slot starts clean.
    pub(crate) fn clear_neutral_items_rt_slot(&mut self, slot: SlotId) {
        self.neutral_items_rt
            .curio_boost
            .retain(|&(s, _)| s != slot);
        self.neutral_items_rt
            .red_ledger_marks
            .retain(|&(s, _)| s != slot);
    }

    pub(in crate::game::systems) fn curio_artifact_bonus_pct(&self, entity: Entity) -> i32 {
        if self.wears_illusion(entity) {
            return 0;
        }
        self.owner
            .get(entity)
            .map_or(0, |&slot| self.neutral_items_rt.curio_bonus(slot))
    }

    /// Neutral artifact potency multiplier in percent (`100` = nominal, `120` with Evolved,
    /// `130` with Dormant Curio next-craft boost, additive).
    pub(crate) fn neutral_potency_mult(&self, entity: Entity) -> i32 {
        artifact_potency(
            self.curio_artifact_bonus_pct(entity),
            self.stats.get(entity).map_or(0, |s| s.bonus_potency_pct),
        )
    }

    fn neutral_value(&self, carrier: Entity, def: &ItemDef, key: &str) -> i32 {
        def.curio_value(key, def.value_int(key), self.neutral_potency_mult(carrier))
    }

    fn neutral_ticks(&self, carrier: Entity, def: &ItemDef, key: &str) -> u32 {
        def.curio_value(
            key,
            def.value_ticks(key) as i32,
            self.neutral_potency_mult(carrier),
        )
        .max(0) as u32
    }

    /// Returns the equipped artifact ID when the carrier is allowed to trigger it (non-illusions,
    /// plus illusions for artifacts declaring [`ItemDef::works_on_illusions`]).
    fn equipped_neutral_artifact(&self, entity: Entity) -> Option<ItemId> {
        let id = self.neutral_artifact(entity)?.id;
        if self.wears_illusion(entity) && !item_def(id).is_some_and(|def| def.works_on_illusions) {
            return None;
        }
        Some(id)
    }

    pub(crate) fn use_neutral_active(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        reach: i32,
    ) -> bool {
        let Some(def) = item_def(item) else {
            return false;
        };
        let UseSpec::NeutralActive(active) = def.effect else {
            return false;
        };
        match active {
            NeutralActive::Leap => self.use_pogo_stick(user, def).is_some(),
            NeutralActive::GoldMark => self.use_red_ledger(user, def).is_some(),
            NeutralActive::Forage => self.use_foraged_item(user).is_some(),
            NeutralActive::RegenZone => self
                .use_seeds_of_serenity(user, def, target, reach)
                .is_some(),
            NeutralActive::RestoreMana => self.use_mana_draught(user, def, target, reach).is_some(),
            NeutralActive::Push => self
                .neutral_push_target(user, target, reach)
                .filter(|&on| {
                    self.kind
                        .get(on)
                        .is_some_and(|&kind| bota_core::item_reaches_kind(def.id, kind))
                })
                .is_some_and(|on| self.push_headband_target(user, on, def)),
            NeutralActive::Projectile => self
                .neutral_enemy_target(user, target, reach)
                .is_some_and(|on| self.launch_neutral_missile(user, on, def)),
            NeutralActive::Pollen => self.use_jidi_pollen_bag(user, def).is_some(),
            NeutralActive::DispelBlink => self.use_flicker(user, def).is_some(),
            NeutralActive::MeteorBlink => self.use_fallen_sky(user, def, target, reach).is_some(),
            NeutralActive::AreaDispel => self.use_heavy_blade(user, def, target, reach),
            NeutralActive::Illusion => self.use_riftshadow_prism(user, def).is_some(),
            NeutralActive::Summon => self.use_book_of_the_dead(user, def).is_some(),
        }
    }

    fn neutral_artifact(&self, entity: Entity) -> Option<&ItemStack> {
        self.inventory
            .get(entity)?
            .carried_stack(bota_proto::NEUTRAL_SLOT)
    }

    fn neutral_ready(&self, entity: Entity) -> bool {
        self.neutral_artifact(entity)
            .is_some_and(|item| item.cooldown == 0)
    }

    fn spend_neutral_cooldown(&mut self, entity: Entity, item: ItemId) {
        let cooldown = self.item_cooldown(entity, item);
        if let Some(stack) = self
            .inventory
            .get_mut(entity)
            .and_then(|bag| bag.carried_stack_mut(bota_proto::NEUTRAL_SLOT))
        {
            stack.cooldown = cooldown;
        }
    }

    /// The living carriers of the artifacts whose effects run each tick, in slot order. Only
    /// units with a bag can carry one, so the pass reads the bags, not every unit, and comes back
    /// empty, allocating nothing, in a match where nobody carries such an artifact.
    fn ticking_carriers(&mut self) -> Vec<Entity> {
        let mut carriers = self.entity_scratch.take();
        carriers.extend(self.inventory.iter().filter_map(|(entity, bag)| {
            let item = bag.neutral?.artifact.id;
            let passive = item_def(item)?.neutral_passive;
            (self.alive(entity)
                && (item == FORAGERS_KIT
                    || matches!(
                        passive,
                        Some(
                            NeutralPassive::RegeneratingBarrier
                                | NeutralPassive::Lightning
                                | NeutralPassive::Trample
                        )
                    )))
            .then_some(entity)
        }));
        carriers
    }

    /// Those of `carriers` whose own effect `item` works now: in the world, and no illusion.
    fn working_carriers<'list>(
        &'list self,
        carriers: &'list [Entity],
        item: ItemId,
    ) -> impl Iterator<Item = Entity> + 'list {
        carriers.iter().copied().filter(move |&entity| {
            self.equipped_neutral_artifact(entity) == Some(item) && !self.is_out_of_world(entity)
        })
    }

    fn use_pogo_stick(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let from = *self.transform.get(user)?;
        self.team.get(user)?;
        let dist = self.neutral_value(user, def, "leap_distance").max(1);
        let speed = def.value_int("leap_speed").max(1);
        let aim = clamp_to_map(point_ahead(from.pos, from.facing, rules::units(dist)));
        let dur_ms = (dist * 1000 / speed).max(100);
        let duration = ticks_of_ms(dur_ms).max(1);
        let push = self
            .push_from(user, Inflictor::Item(def.id), [from.pos, aim], Fixed::ZERO)
            .in_arc(self.tick, duration, 0, 0, None);
        self.start_forced_motion(user, push).then_some(())
    }

    fn use_red_ledger(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let slot = *self.owner.get(user)?;
        let side = *self.team.get(user)?;
        let mut enemies: Vec<(u8, Entity)> = self
            .seats
            .iter()
            .filter(|s| s.team != side)
            .filter_map(|s| {
                let hero = s.unit?;
                let lvl = self.level.get(hero).map_or(1, |l| l.0);
                Some((lvl, hero))
            })
            .collect();
        enemies.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if enemies.is_empty() {
            return None;
        }
        let limit = def.value_int("min_hit_list_size").max(1) as usize;
        let marks = &mut self.neutral_items_rt.red_ledger_marks;
        marks.retain(|&(holder, _)| holder != slot);
        marks.extend(
            enemies
                .into_iter()
                .take(limit)
                .map(|(_, target)| (slot, target)),
        );
        Some(())
    }

    fn tick_foragers_kit(&mut self, carriers: &[Entity]) {
        let Some(def) = item_def(FORAGERS_KIT) else {
            return;
        };
        let mut states = std::mem::take(&mut self.neutral_items_rt.foraging);
        states.retain_mut(|(user, state)| {
            let user = *user;
            if self.is_out_of_world(user) {
                state.standing = None;
            }
            self.neutral_artifact(user)
                .is_some_and(|kit| kit.id == FORAGERS_KIT)
        });
        for &user in carriers {
            if self.equipped_neutral_artifact(user) != Some(FORAGERS_KIT)
                || self.is_out_of_world(user)
            {
                continue;
            }
            let Some(seat) = self.seat_of(user) else {
                continue;
            };
            let index = states
                .iter()
                .position(|(owner, _)| *owner == user)
                .unwrap_or_else(|| {
                    states.push((user, Foraging::default()));
                    states.len() - 1
                });
            let state = &mut states[index].1;
            if self
                .neutral_artifact(user)
                .is_none_or(|kit| kit.cooldown != 0)
                || state.reward.is_some()
            {
                state.standing = None;
                continue;
            }
            if let Some(at) = self.pos(user)
                && self.forage_tree(def, state, at)
            {
                let mut roll = self
                    .rng
                    .for_unit_at_tick(Purpose::Forage, wire_id(user), self.tick);
                state.reward = match roll.below(4) {
                    0 => {
                        self.award_gold(seat, def.value_int("gold_amount"), GoldPool::Reliable);
                        None
                    }
                    1 => Some(ForagedItem::Toadstool),
                    2 => Some(ForagedItem::Nut),
                    _ => Some(ForagedItem::Ringcap),
                };
                let cooldown = self.item_cooldown(user, FORAGERS_KIT);
                self.start_item_cooldown(user, FORAGERS_KIT, cooldown);
            }
        }
        self.neutral_items_rt.foraging = states;
    }

    fn forage_tree(&self, def: &ItemDef, state: &mut Foraging, at: Vec2) -> bool {
        let near = rules::units(def.value_int("tree_radius"));
        if self.tick >= state.refresh_at {
            let radius = rules::units(def.value_int("radius"));
            let forget = rules::units(def.value_int("old_destroy_radius"));
            let count = def.value_int("max_trees").max(0) as usize;
            state.trees.retain(|&tree| {
                self.trees
                    .spot(tree)
                    .is_some_and(|pos| pos.within(at, forget))
            });
            let missing = count.saturating_sub(state.trees.len());
            if missing > 0 {
                let mut nearby: Vec<_> = self
                    .trees
                    .rooted_near(at, i64::from(radius.raw))
                    .map(Tree::Rooted)
                    .chain(
                        self.trees
                            .planted()
                            .iter()
                            .map(|tree| Tree::Planted(tree.id)),
                    )
                    .filter(|tree| !state.trees.contains(tree))
                    .filter_map(|tree| {
                        let pos = self.trees.spot(tree)?;
                        pos.within(at, radius)
                            .then_some((at.distance_squared(pos), tree))
                    })
                    .collect();
                nearby.sort_by_key(|&(distance, _)| distance);
                state
                    .trees
                    .extend(nearby.into_iter().take(missing).map(|(_, tree)| tree));
            }
            state.refresh_at = self.tick + def.value_ticks("tree_creation_interval");
        }
        let tree = state
            .trees
            .iter()
            .copied()
            .filter_map(|tree| Some((self.trees.spot(tree)?.distance_squared(at), tree)))
            .filter(|&(distance, _)| distance <= near.squared_raw())
            .min_by_key(|&(distance, _)| distance)
            .map(|(_, tree)| tree);
        let Some(tree) = tree else {
            state.standing = None;
            return false;
        };
        if let Some(standing) = state.standing
            && standing.tree == tree
            && standing.at == at
        {
            if self.tick - standing.since + 1 < ticks_of_ms(def.channel_ms as i32) {
                return false;
            }
            state.trees.retain(|&offered| offered != tree);
            state.standing = None;
            return true;
        }
        state.standing = Some(ForageStand {
            tree,
            at,
            since: self.tick,
        });
        false
    }

    pub(crate) fn foraged_item_ready(&self, user: Entity) -> bool {
        self.equipped_neutral_artifact(user) == Some(FORAGERS_KIT)
            && self
                .neutral_items_rt
                .foraging
                .iter()
                .any(|(owner, state)| *owner == user && state.reward.is_some())
    }

    fn use_foraged_item(&mut self, user: Entity) -> Option<()> {
        let max = self.stats.get(user)?.max_mana;
        let state = self
            .neutral_items_rt
            .foraging
            .iter_mut()
            .find(|(owner, _)| *owner == user)?;
        let reward = state.1.reward.take()?;
        match reward {
            ForagedItem::Toadstool => {
                let hp = self.stats.get(user)?.max_hp.to_int();
                self.put_item_modifier(
                    user,
                    FORAGERS_KIT,
                    user,
                    ModifierKind::stat_mod(
                        EffectId(1050),
                        bota_core::StatDelta {
                            hp_regen_tenths: (hp / 10) as i16,
                            ..bota_core::StatDelta::ZERO
                        },
                        bota_core::ModFlags::NONE,
                    ),
                    10 * rules::TICKS_PER_SECOND,
                );
            }
            ForagedItem::Nut => {
                use bota_proto::Attribute;
                let mut delta = bota_core::StatDelta::ZERO;
                match self.stats.get(user)?.primary {
                    Some(Attribute::Strength) => delta.str_delta = 1,
                    Some(Attribute::Agility) => delta.agi_delta = 1,
                    Some(Attribute::Intelligence) => delta.int_delta = 1,
                    _ => {
                        delta = bota_core::StatDelta {
                            str_delta: 1,
                            agi_delta: 1,
                            int_delta: 1,
                            ..delta
                        }
                    }
                }
                self.put_stat_modifier(
                    user,
                    Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId(1050),
                            stackable: true,
                            delta,
                            flags: bota_core::ModFlags::NONE,
                        },
                        Some(user),
                        Some(Inflictor::Item(FORAGERS_KIT)),
                        None,
                    ),
                );
            }
            ForagedItem::Ringcap => {
                self.mana
                    .get_mut(user)?
                    .restore(Fixed::from_int(50) + max * Fixed::from_ratio(5, 100), max);
            }
        }
        Some(())
    }

    fn neutral_point(&self, user: Entity, target: Target, reach: i32) -> Option<(Vec2, Team)> {
        let Target::Pos(at) = target else {
            return None;
        };
        let at = clamp_to_map(at);
        let from = self.pos(user)?;
        let team = *self.team.get(user)?;
        from.within(at, rules::units(reach)).then_some((at, team))
    }

    /// Seeds of Serenity: ground aura zone (`EffectId::SEEDS_OF_SERENITY_AURA`) granting
    /// `aura_health_regen + aura_health_regen_pct%` of the caster's HP/s at cast time.
    fn use_seeds_of_serenity(
        &mut self,
        user: Entity,
        def: &ItemDef,
        target: Target,
        reach: i32,
    ) -> Option<()> {
        let (center, team) = self.neutral_point(user, target, reach)?;
        let caster_per_tick = self.stats.get(user).map_or(Fixed::ZERO, |s| s.hp_regen);
        let caster_100 =
            ((i64::from(caster_per_tick.raw) * i64::from(rules::TICKS_PER_SECOND) * 100)
                >> Fixed::FRAC_BITS) as i32;
        let total = self.neutral_value(user, def, "aura_health_regen") * 100
            + (i64::from(caster_100)
                * i64::from(self.neutral_value(user, def, "aura_health_regen_pct"))
                / 100) as i32;
        self.spawn_ground_zone(crate::game::GroundZone {
            affect_allies: true,
            pierces_bkb: true,
            modifier: Some(ModifierKind::StatMod {
                effect: EffectId::SEEDS_OF_SERENITY_AURA,
                stackable: false,
                delta: bota_core::StatDelta {
                    hp_regen_tenths: (total / 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                        as i16,
                    hp_regen_hundredths: (total % 10) as i16,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            }),
            modifier_ticks: rules::TICKS_PER_SECOND / 2,
            ..crate::game::GroundZone::new(
                user,
                team,
                bota_proto::AbilityId(0),
                center,
                def.value_int("radius"),
                def.value_ticks("duration").max(1),
            )
        });
        Some(())
    }

    fn use_mana_draught(
        &mut self,
        user: Entity,
        def: &ItemDef,
        target: Target,
        reach: i32,
    ) -> Option<()> {
        let on = match target {
            Target::Unit(wire) => {
                let on = self.of_wire(wire)?;
                if !self.alive(on)
                    || self.team.get(on) != self.team.get(user)
                    || (on != user && !self.item_in_reach(user, on, reach))
                {
                    return None;
                }
                on
            }
            Target::None | Target::Pos(_) => user,
            Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        // Build 6997: "Restores %mana_restore% + %mana_restore_pct%%% of the caster's maximum
        // mana", whoever drinks it.
        let max_mana = self
            .stats
            .get(user)
            .map_or(0, |s| s.max_mana.to_int().max(0));
        let flat = self.neutral_value(user, def, "mana_restore");
        let pct = self.neutral_value(user, def, "mana_restore_pct");
        let total = flat + max_mana * pct / 100;
        let ticks = def.value_ticks("heal_duration").max(1);
        let per_tick = bota_core::mend_per_tick(total, ticks);
        self.put_item_modifier(
            user,
            def.id,
            on,
            ModifierKind::Clarity {
                per_tick,
                breaks: false,
            },
            ticks,
        );
        Some(())
    }

    /// Brick and Psychic Headband bypass Linken's Sphere and Lotus Orb (build 6997).
    fn neutral_enemy_target(&self, user: Entity, target: Target, reach: i32) -> Option<Entity> {
        let on = self.item_unit_target(target)?;
        (self.item_enemies(user, on) == Some(true)
            && self.living_unit(on)
            && self.can_target_enemy_with_item(user, on)
            && (self.item_wave_c.reflecting || self.item_in_reach(user, on, reach)))
        .then_some(on)
    }

    /// Psychic Headband's target, of either side (its row aims at both): an enemy as for any
    /// enemy-targeted artifact, or another living friendly unit within reach.
    fn neutral_push_target(&self, user: Entity, target: Target, reach: i32) -> Option<Entity> {
        let on = self.item_unit_target(target)?;
        if self.team.get(on) != self.team.get(user) {
            return self.neutral_enemy_target(user, target, reach);
        }
        (on != user
            && self.living_unit(on)
            && !self.structure(on)
            && self.item_in_reach(user, on, reach))
        .then_some(on)
    }

    fn push_headband_target(&mut self, user: Entity, on: Entity, def: &ItemDef) -> bool {
        let (Some(u_pos), Some(t_pos)) = (self.pos(user), self.pos(on)) else {
            return false;
        };
        let dir = crate::game::systems::cast_helpers::unit_dir_or_facing(
            u_pos,
            t_pos,
            self.facing_of(user),
        );
        let push_len = self.neutral_value(user, def, "push_length").max(1);
        let push_ticks = def.value_ticks("push_duration").max(1);
        self.start_linear_push(user, def.id, on, Some(dir), push_len, push_ticks)
    }

    fn use_jidi_pollen_bag(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let at = self.pos(user)?;
        let radius = Radius::aoe(def.value_int("debuff_radius"));
        let duration = def.value_ticks("debuff_duration").max(1);
        let interval = def.value_ticks("damage_interval").max(1);
        let hp_pct = self.neutral_value(user, def, "hp_damage");
        let amp_bp = self.item_magic_amp(user);
        let enemies = self.enemy_area_targets(user, at, radius, false);
        if enemies.is_empty() {
            return Some(());
        }
        let clock = PulseClock::new(self.tick, duration, interval);
        for enemy in enemies {
            self.grant_modifier(user, enemy, (def.id, def), 0);
            let ends_at = self.item_debuff_ends_at(enemy, def.id);
            let max_hp = self
                .stats
                .get(enemy)
                .map_or(0, |s| s.max_hp.to_int().max(0));
            let per_pulse = (max_hp * hp_pct / 100 / i32::from(clock.pulses_left)).max(1);
            self.neutral_items_rt.insert_dot(NeutralDot {
                source: user,
                target: enemy,
                item: def.id,
                damage: per_pulse,
                clock,
                damage_amp_bp: amp_bp,
                ends_at,
            });
            self.ensure_stats(enemy);
        }
        Some(())
    }

    /// The tick the item's debuff on `target` runs out, as it was laid (status resistance
    /// included); now when it holds none.
    fn item_debuff_ends_at(&self, target: Entity, item: ItemId) -> u32 {
        let left = self.modifiers.get(target).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::ItemBuff { item: of, .. } if of == item => held.ticks_left,
                _ => None,
            })
        });
        self.tick.saturating_add(left.unwrap_or(0))
    }

    fn launch_neutral_missile(&mut self, user: Entity, on: Entity, def: &ItemDef) -> bool {
        self.item_origin(user).is_some_and(|origin| {
            self.launch_item_projectile(
                user,
                def.id,
                on,
                origin,
                ItemProjectile {
                    speed: def.value_int("projectile_speed").max(1),
                    disjointable: true,
                    blockable: false,
                    reflected: false,
                },
            )
        })
    }

    /// Lands an artifact's missile. The Brick takes `barrier_damage` off the target's barriers,
    /// magical first, then physical, then those against all damage, and deals `damage` as a
    /// physical packet apart (build 6997: 150 at 0 armor, 94 at 10, whatever the magic
    /// resistance).
    pub(crate) fn land_neutral_missile(&mut self, user: Entity, on: Entity, item: ItemId) {
        let Some(def) = item_def(item) else {
            return;
        };
        if item == RATTLECAGE {
            self.land_rattlecage(user, on, def);
            return;
        }
        if item != BRICK {
            return;
        }
        if self.is_spell_blocked(on, false) {
            return;
        }
        let barrier_dmg = self.neutral_value(user, def, "barrier_damage").max(0);
        self.drain_neutral_barriers(on, barrier_dmg);
        let dmg = self.neutral_value(user, def, "damage").max(0);
        let amp_bp = self.outgoing_spell_amp_bp(Some(user), DamageKind::Physical);
        self.push_item_spell_hit(user, def.id, on, dmg, DamageKind::Physical, amp_bp);
    }

    /// Takes up to `remaining` off a unit's barriers class by class: magical, physical, then
    /// those against all damage, Safety Bubble's last. What no barrier holds is lost.
    fn drain_neutral_barriers(&mut self, target: Entity, mut remaining: i32) {
        use bota_core::BarrierKind;
        for class in [
            BarrierKind::Magical,
            BarrierKind::Physical,
            BarrierKind::All,
        ] {
            if let Some(mods) = self.modifiers.get_mut(target) {
                for held in mods.0.iter_mut().filter(|held| held.ticks_left != Some(0)) {
                    if remaining <= 0 {
                        break;
                    }
                    if let Some(left) = barrier_of_class(&mut held.kind, class) {
                        let take = remaining.min((*left).max(0));
                        *left -= take;
                        remaining -= take;
                    }
                }
                mods.remove_depleted_barriers();
            }
        }
        if remaining > 0
            && let Some(bubble) = self.neutral_items_rt.safety_bubble_mut(target)
        {
            bubble.left -= bubble_soak(remaining, bubble.left);
        }
    }

    /// Puts `user` down on the open ground nearest `aim` back towards `from` through the
    /// movement system, which drops its route and motion and refreshes what it sees. Where it
    /// landed, if anywhere.
    fn land_neutral_relocation(&mut self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        let landing = self.open_ground_back(user, from, aim)?;
        self.relocate_unit(user, landing, crate::game::RelocateSpec::TELEPORT)
            .landing()
    }

    /// Whether Flicker's carrier took player damage within [`FLICKER_DAMAGE_WINDOW`].
    fn flicker_struck_lately(&self, user: Entity) -> bool {
        self.neutral_items_rt
            .flicker_struck
            .iter()
            .any(|&(unit, at)| unit == user && self.tick < at + FLICKER_DAMAGE_WINDOW)
    }

    /// Flicker: a basic dispel, then a blink of a fresh random distance in a random forward
    /// direction, the forward half-turn about the facing (build 6997), or in place after player
    /// damage. Each cast draws on its tick's own stream. Nothing is spent where no ground is open.
    fn use_flicker(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let from = *self.transform.get(user)?;
        if self.flicker_struck_lately(user) {
            self.dispel(user, Dispel::Debuffs, DispelPower::Basic);
            self.ensure_stats(user);
            return Some(());
        }
        let min_r = self.neutral_value(user, def, "min_range").max(1);
        let max_r = self.neutral_value(user, def, "max_range").max(min_r);
        let span = (max_r - min_r + 1) as u32;
        let mut roll = self
            .rng
            .for_unit_at_tick(Purpose::Flicker, wire_id(user), self.tick);
        let dist = min_r + (roll.below(span) as i32);
        // Strictly ahead: from just past a quarter turn left to just short of one right.
        let swing = 1 + roll.below(u32::from(QUARTER_TURN) * 2 - 1) as u16;
        let angle = Angle {
            brads: from
                .facing
                .brads
                .wrapping_sub(QUARTER_TURN)
                .wrapping_add(swing),
        };
        let aim = clamp_to_map(point_ahead(from.pos, angle, rules::units(dist)));
        let landing = self.open_ground_back(user, from.pos, aim)?;
        self.dispel(user, Dispel::Debuffs, DispelPower::Basic);
        self.ensure_stats(user);
        self.relocate_unit(user, landing, crate::game::RelocateSpec::TELEPORT)
            .landing()
            .map(|_| ())
    }

    fn use_fallen_sky(
        &mut self,
        user: Entity,
        def: &ItemDef,
        target: Target,
        reach: i32,
    ) -> Option<()> {
        let Target::Pos(at) = target else {
            return None;
        };
        let (from, team) = (self.pos(user)?, *self.team.get(user)?);
        let aim = clamp_to_map(if from.within(at, rules::units(reach)) {
            at
        } else {
            bota_core::move_towards(from, at, rules::units(reach))
        });
        let land_ticks = def.value_ticks("land_time").max(1);
        let amp_bp = self.item_magic_amp(user);
        // Hide/invulnerable briefly while falling as a meteor (reuses MantaPhase 1.0s invuln).
        self.disjoint(user);
        self.put_item_modifier(user, FALLEN_SKY, user, ModifierKind::MantaPhase, land_ticks);
        let entry = FallenSkyDrop {
            caster: user,
            team,
            at: aim,
            land_tick: self.tick + land_ticks,
            amp_bp,
        };
        push_owned(
            &mut self.neutral_items_rt.fallen_skies,
            MAX_FALLEN_SKIES,
            entry,
            |drop| drop.caster,
        );
        self.ensure_stats(user);
        Some(())
    }

    /// Witchbane's Cleanse: a basic dispel of allies' debuffs and enemies' buffs around the
    /// point, with no damage (build 6997: allies lose a Diffusal slow, enemies Windrun, and no
    /// unit's health moves).
    fn use_heavy_blade(&mut self, user: Entity, def: &ItemDef, target: Target, reach: i32) -> bool {
        let Some((at, _)) = self.neutral_point(user, target, reach) else {
            return false;
        };
        let radius = def.value_int("radius");
        for ally in self.allies_in_radius(user, at, radius, true) {
            self.dispel(ally, Dispel::Debuffs, DispelPower::Basic);
        }
        // An instant dispel of an enemy's buffs is no modifier, and Debuff Immunity turns it away.
        for enemy in self.enemy_area_targets(user, at, Radius::aoe(radius), false) {
            if !self.blocks_instant_effect(enemy, false) {
                self.dispel(enemy, Dispel::Buffs, DispelPower::Basic);
            }
        }
        true
    }

    fn use_riftshadow_prism(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let from = *self.transform.get(user)?;
        self.team.get(user)?;
        self.owner.get(user)?;
        self.hero.get(user)?;
        let hp_cost_pct = def.value_int("health_cost").clamp(0, 99);
        let duration_ticks = def.value_ticks("duration").max(1);
        let dealt_bp =
            self.neutral_value(user, def, "outgoing_damage").max(0) * rules::NOMINAL_BP / 100;
        let taken_bp = def.value_int("incoming_damage").max(100) * rules::NOMINAL_BP / 100;
        let potency_pct = def.value_int("illusion_effectiveness").clamp(0, 100) as u8;
        let reach = self.hull.get(user).map_or(Fixed::ZERO, |h| h.collision) * Fixed::from_int(3);
        let mut at = point_ahead(from.pos, from.facing, reach);
        if !self.clearance.stands_clear(at) {
            at = from.pos;
        }
        self.spawn_strong_illusion(IllusionSpec {
            owner: user,
            template_unit: user,
            pos: at,
            facing: from.facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::from_percent(potency_pct),
            inflictor: Some(Inflictor::Item(RIFTSHADOW_PRISM)),
            lifetime: IllusionLifetime::TimedLife(duration_ticks),
            bounty_override: None,
            copy_hp_mana: false,
        })?;
        self.pay_current_hp_pct(user, Inflictor::Item(def.id), (hp_cost_pct, 100), true);
        Some(())
    }

    /// Greater Demonic Summoning: kills previous summons from this item, then spawns the
    /// carrier's Warriors and Archers in a row before it for `summon_duration`.
    fn use_book_of_the_dead(&mut self, user: Entity, def: &ItemDef) -> Option<()> {
        let from = *self.transform.get(user)?;
        self.owner.get(user)?;
        self.kill_previous_item_summons(user, def.id);
        let ticks = self.neutral_ticks(user, def, "summon_duration").max(1);
        let ahead = point_ahead(from.pos, from.facing, rules::units(150));
        for (index, body) in DEMONIC_SUMMONS.into_iter().enumerate() {
            let across = rules::units(index as i32 * 80 - 120);
            let side = Angle {
                brads: from.facing.brads.wrapping_add(QUARTER_TURN),
            };
            let raw = point_ahead(ahead, side, across);
            let at = self.resolve_landing_for(user, clamp_to_map(raw)).at;
            self.spawn_item_summon(user, def.id, body, at, ticks);
        }
        Some(())
    }

    /// Kills any living timed summons previously created by `owner` using `item`.
    fn kill_previous_item_summons(&mut self, owner: Entity, item: ItemId) {
        let inflictor = Some(Inflictor::Item(item));
        let mut old = self.take_entity_snapshot();
        old.retain(|&unit| {
            self.alive(unit)
                && self.modifiers.get(unit).is_some_and(|mods| {
                    mods.active().any(|held| {
                        matches!(held.kind, ModifierKind::TimedLife)
                            && held.source == Some(owner)
                            && held.inflictor == inflictor
                    })
                })
        });
        for &unit in &old {
            self.kill_by_hp_removal_from(None, unit, None);
        }
        self.recycle_entity_snapshot(old);
    }

    pub(crate) fn tick_neutral_items_rt(&mut self) {
        let carriers = self.ticking_carriers();
        self.tick_regen_barriers(&carriers);
        self.tick_spellslingers();
        self.tick_pendulums();
        self.tick_neutral_dots();
        self.tick_stormcrafter(&carriers);
        self.tick_giants_ring(&carriers);
        self.tick_foragers_kit(&carriers);
        self.recycle_entity_snapshot(carriers);
        self.tick_fallen_skies();
        let now = self.tick;
        let rt = &mut self.neutral_items_rt;
        rt.rattlecages.retain(|r| r.reset_at > now);
        rt.catalysts.retain(|c| c.reset_at > now);
        rt.flicker_struck
            .retain(|&(_, at)| now < at + FLICKER_DAMAGE_WINDOW);
    }

    /// What a carrier's Safety Bubble holds when full, in hundredths of a hit point: its
    /// `shield`, raised by Dormant Curio (125 to 162.5) and the carrier's artifact potency.
    fn safety_bubble_capacity(&self, carrier: Entity, def: &ItemDef) -> i32 {
        def.curio_value(
            "shield",
            def.value_int("shield").max(0) * BUBBLE_SCALE,
            self.neutral_potency_mult(carrier),
        )
    }

    /// Unified idle-recharging barriers: Safety Bubble (instant refill after `restore_time`)
    /// and Block of Cheese Savory Shield (`+regen` HP/s after `idle` without enemy damage).
    fn tick_regen_barriers(&mut self, carriers: &[Entity]) {
        let now = self.tick;
        if let Some(def) = item_def(SAFETY_BUBBLE) {
            for &carrier in carriers {
                if self
                    .neutral_artifact(carrier)
                    .is_some_and(|i| i.id == SAFETY_BUBBLE)
                {
                    let cap = self.safety_bubble_capacity(carrier, def);
                    let entry = self
                        .neutral_items_rt
                        .ensure_safety_bubble(carrier, cap, now);
                    if entry.left < cap && now >= entry.restore_at {
                        entry.left = cap;
                    }
                }
            }
            let inv = &self.inventory;
            self.neutral_items_rt.safety_bubbles.retain(|b| {
                carriers.contains(&b.entity)
                    && inv
                        .get(b.entity)
                        .and_then(|g| g.neutral)
                        .is_some_and(|n| n.artifact.id == SAFETY_BUBBLE)
            });
        }
        if !self.neutral_items_rt.cheese_barriers.is_empty()
            && let Some(def) = item_def(ItemId::ROYALE_WITH_CHEESE)
        {
            let cap = def.value_int("shield").max(0);
            let step = (def.value_int("regen").max(0) / rules::TICKS_PER_SECOND as i32).max(1);
            let mods = &mut self.modifiers;
            self.neutral_items_rt.cheese_barriers.retain(|&(e, at)| {
                let Some(rem) = mods.get_mut(e).and_then(|m| {
                    m.0.iter_mut().find_map(|h| match &mut h.kind {
                        ModifierKind::Barrier {
                            effect, remaining, ..
                        } if *effect == EffectId::ROYALE_WITH_CHEESE_SHIELD => Some(remaining),
                        _ => None,
                    })
                }) else {
                    return false;
                };
                if *rem < cap && now >= at {
                    *rem = (*rem + step).min(cap);
                }
                true
            });
        }
    }

    fn tick_spellslingers(&mut self) {
        self.retain_item_records(
            |world| &mut world.neutral_items_rt.spellslingers,
            |world, s| {
                if !world.alive(s.entity) {
                    return false;
                }
                if let Some(restore) =
                    s.clock
                        .take_due(world.tick, s.mana_per_pulse, &mut s.remaining)
                {
                    world.restore_mana(
                        s.entity,
                        Fixed::from_int(restore),
                        Some((s.entity, Inflictor::Item(SPELLSLINGER))),
                    );
                }
                s.clock.running() && s.remaining > 0
            },
        );
    }

    fn tick_pendulums(&mut self) {
        self.retain_item_records(
            |world| &mut world.neutral_items_rt.pendulums,
            |world, p| {
                if !world.alive(p.entity)
                    || world
                        .inventory
                        .get(p.entity)
                        .and_then(|bag| bag.neutral)
                        .is_none_or(|slot| slot.artifact.id != PROPHETS_PENDULUM)
                {
                    return false;
                }
                if p.remaining > 0
                    && let Some(dmg) = p.clock.take_due(world.tick, p.per_pulse, &mut p.remaining)
                    && dmg > 0
                {
                    let mut hit = Hit::spell(
                        p.source,
                        Some(Inflictor::Item(PROPHETS_PENDULUM)),
                        p.entity,
                        dmg,
                        DamageKind::Pure,
                        rules::NOMINAL_BP,
                    )
                    .with_removal(true)
                    .with_spares(p.spares)
                    .with_effect(crate::game::HitEffect::PendulumRepayment);
                    hit.spell = false;
                    world.hits.push_back(hit);
                }
                p.clock.running() && p.remaining > 0
            },
        );
    }

    fn tick_neutral_dots(&mut self) {
        self.retain_item_records(
            |world| &mut world.neutral_items_rt.dots,
            |world, d| {
                if !world.alive(d.target) {
                    return false;
                }
                // The debuff expires in the modifier phase before this one: a debuff gone early
                // was dispelled and ends the beats at once, one that ran out this tick still
                // pays the beat due now.
                let lapsed = !world.modifiers.get(d.target).is_some_and(|m| {
                    m.active().any(|held| {
                        matches!(held.kind, ModifierKind::ItemBuff { item, .. } if item == d.item)
                    })
                });
                if lapsed && world.tick < d.ends_at {
                    return false;
                }
                if d.clock.advance(world.tick) {
                    world.pulse_neutral_dot(d);
                }
                !lapsed && d.clock.running()
            },
        );
    }

    /// One pulse of a neutral damage over time. Jidi Pollen Bag's leaves its victim at least
    /// one hit point after magic resistance (build 6997: 23, 13, 3, then 1 at 50%).
    fn pulse_neutral_dot(&mut self, dot: &NeutralDot) {
        if dot.item != JIDI_POLLEN_BAG {
            self.push_item_magic_hit(
                dot.source,
                dot.item,
                dot.target,
                dot.damage,
                dot.damage_amp_bp,
            );
            return;
        }
        self.hits.push_back(
            Hit::spell(
                Some(dot.source),
                Some(Inflictor::Item(dot.item)),
                dot.target,
                dot.damage,
                DamageKind::Magical,
                dot.damage_amp_bp,
            )
            .with_flags(bota_core::DamageFlags::HPLOSS.union(bota_core::DamageFlags::NON_LETHAL)),
        );
    }

    fn tick_stormcrafter(&mut self, carriers: &[Entity]) {
        let Some(def) = item_def(STORMCRAFTER) else {
            return;
        };
        for carrier in self
            .working_carriers(carriers, STORMCRAFTER)
            .filter(|&entity| self.neutral_ready(entity))
            .collect::<Vec<_>>()
        {
            if self.stormcrafter_zap(carrier, def) {
                self.spend_neutral_cooldown(carrier, STORMCRAFTER);
            }
        }
    }

    /// Stormcrafter's zap: `max_targets` of the enemies in `range`, magic damage and a slow.
    fn stormcrafter_zap(&mut self, source: Entity, def: &ItemDef) -> bool {
        let (Some(at), Some(side)) = (self.pos(source), self.team.get(source).copied()) else {
            return false;
        };
        let damage = self.neutral_value(source, def, "damage");
        let reach = self.widened_of(source, def.value_int("range"));
        let count = def.value_int("max_targets").max(1) as usize;
        let slow = ModifierKind::Slowed {
            pct: def.value_int("slow"),
        };
        let duration = def.value_ticks("slow_duration").max(1);
        let foes =
            self.area_targets(AreaQuery::enemies(side, at, reach, Pierce::NoBkb).seen_by(side));
        let amp_bp = self.item_magic_amp(source);
        for &foe in foes.iter().take(count) {
            self.push_item_magic_hit(source, def.id, foe, damage, amp_bp);
            self.put_item_modifier(source, def.id, foe, slow, duration);
        }
        !foes.is_empty()
    }

    /// Rattlecage's Reverberate (build 6997): up to `target_count` random enemies within `radius`,
    /// heroes first, each struck for `projectile_damage` reflected physical damage and slowed in
    /// movement and attack speed by `slow` for `slow_duration`. Reflected damage grants no
    /// lifesteal and is not reflected again.
    fn rattlecage_burst(&mut self, source: Entity, def: &ItemDef) {
        let Some(at) = self.pos(source) else {
            return;
        };
        let count = def.value_int("target_count").max(1) as usize;
        let Some(query) =
            self.enemy_area_query(source, at, Radius::aoe(def.value_int("radius")), false)
        else {
            return;
        };
        let mut foes = self.area_targets(query.seen_by(query.side));
        let mut roll = self
            .rng
            .for_unit_at_tick(Purpose::Rattlecage, wire_id(source), self.tick);
        for index in (1..foes.len()).rev() {
            foes.swap(index, roll.below(index as u32 + 1) as usize);
        }
        foes.sort_by_key(|&foe| !self.is_hero(foe));
        for &foe in foes.iter().take(count) {
            self.launch_neutral_missile(source, foe, def);
        }
    }

    fn land_rattlecage(&mut self, source: Entity, target: Entity, def: &ItemDef) {
        let slow = i16::try_from(def.value_int("slow").clamp(0, 100)).unwrap_or(0);
        let kind = ModifierKind::stat_mod(
            EffectId::SLOWED,
            bota_core::StatDelta {
                move_speed_pct: -slow,
                attack_speed: -slow,
                ..bota_core::StatDelta::ZERO
            },
            bota_core::ModFlags::NONE,
        );
        let duration = def.value_ticks("slow_duration").max(1);
        let damage = self.neutral_value(source, def, "projectile_damage").max(0);
        self.push_reflected_hit(
            Some(source),
            target,
            damage,
            DamageKind::Physical,
            Some(Inflictor::Item(RATTLECAGE)),
        );
        self.put_item_modifier(source, RATTLECAGE, target, kind, duration);
    }

    fn tick_giants_ring(&mut self, carriers: &[Entity]) {
        let Some(def) = item_def(GIANTS_RING) else {
            return;
        };
        let radius = def.value_int("damage_radius").max(1);
        let now = self.tick;
        let interval = rules::TICKS_PER_SECOND / 2; // 0.5s ticks
        let carriers: Vec<_> = self.working_carriers(carriers, GIANTS_RING).collect();
        if carriers.is_empty() && self.neutral_items_rt.trample_next.is_empty() {
            return;
        }
        for &carrier in &carriers {
            let next = &mut self.neutral_items_rt.trample_next;
            if let Some((_, due)) = next.iter_mut().find(|(entity, _)| *entity == carrier) {
                if now < *due {
                    continue;
                }
                *due = now + interval;
            } else {
                next.push((carrier, now + interval));
            }
            let (Some(at), Some(st)) = (self.pos(carrier), self.stats.get(carrier)) else {
                continue;
            };
            let str_val = st.attributes.strength.to_int().max(0);
            let pct_str = self
                .neutral_value(carrier, def, "pct_str_damage_per_second")
                .max(0);
            let dmg = str_val * pct_str / 100 / 2; // half-second tick
            if dmg <= 0 {
                continue;
            }
            let amp_bp = self.item_magic_amp(carrier);
            for foe in self.enemy_area_targets(carrier, at, Radius::aoe(radius), false) {
                self.push_item_magic_hit(carrier, GIANTS_RING, foe, dmg, amp_bp);
            }
        }
        self.neutral_items_rt
            .trample_next
            .retain(|(e, _)| carriers.contains(e));
    }

    fn tick_fallen_skies(&mut self) {
        let Some(def) = item_def(FALLEN_SKY) else {
            return;
        };
        self.retain_item_records(
            |world| &mut world.neutral_items_rt.fallen_skies,
            |world, drop| {
                if world.tick < drop.land_tick {
                    return true;
                }
                if world.alive(drop.caster) {
                    world.land_fallen_sky(*drop, def);
                }
                false
            },
        );
    }

    fn land_fallen_sky(&mut self, drop: FallenSkyDrop, def: &ItemDef) {
        let FallenSkyDrop {
            caster,
            team,
            at,
            amp_bp,
            ..
        } = drop;
        // The impact centers where the meteor came down.
        let at = self
            .pos(caster)
            .and_then(|from| self.land_neutral_relocation(caster, from, at))
            .unwrap_or(at);
        let reach = self.widened_of(caster, def.value_int("impact_radius"));
        let stun_ticks = def.value_ticks("stun_duration").max(1);
        let burn_ticks = def.value_ticks("burn_duration").max(1);
        let impact = [
            self.neutral_value(caster, def, "impact_damage_units"),
            self.neutral_value(caster, def, "impact_damage_buildings"),
        ];
        let burn = [
            self.neutral_value(caster, def, "burn_dps_units"),
            self.neutral_value(caster, def, "burn_dps_buildings"),
        ];
        // A unit is struck when its hull reaches into the impact, as for other item areas.
        let foes: Vec<_> = self
            .entities
            .iter()
            .filter(|&unit| {
                let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
                self.alive(unit)
                    && self.neutral_combat_target(unit)
                    && self.team.get(unit) != Some(&team)
                    && self
                        .pos(unit)
                        .is_some_and(|pos| pos.within(at, reach + hull))
            })
            .collect();
        for unit in foes {
            let structure = self.structure(unit);
            if self.is_spell_blocked(unit, structure) {
                continue;
            }
            let index = usize::from(structure);
            self.push_item_magic_hit(caster, FALLEN_SKY, unit, impact[index], amp_bp);
            if !structure {
                self.put_item_modifier(caster, FALLEN_SKY, unit, ModifierKind::Stunned, stun_ticks);
            }
            let kind = ModifierKind::MeteorBurn {
                dps: burn[index],
                slow_pct: 0,
                building_pct: 100,
                since: self.tick,
                damage_amp_bp: amp_bp,
            };
            self.put_item_modifier(caster, FALLEN_SKY, unit, kind, burn_ticks + 1);
        }
        self.ensure_stats(caster);
    }

    fn neutral_combat_target(&self, unit: Entity) -> bool {
        self.kind
            .get(unit)
            .is_some_and(|kind| !matches!(kind, UnitKind::Ward | UnitKind::Courier))
    }

    /// Runs artifact procs when a strike lands. Defiant Shell requires damage to the defender.
    pub(crate) fn on_attack_landed_neutral(
        &mut self,
        attacker: Entity,
        victim: Entity,
        dealt: i32,
        potency: bota_core::ItemPotency,
    ) {
        if !self.foes(attacker, victim) {
            return;
        }
        if self.neutral_combat_target(victim)
            && !self.structure(victim)
            && let Some(def) = self.equipped_neutral_artifact(attacker).and_then(item_def)
            && let Some(NeutralPassive::OnAttack { effect, waits }) = def.neutral_passive
            && (!waits || self.neutral_ready(attacker))
        {
            match effect {
                NeutralAttack::HitCounter => self.proc_vile_phial(attacker, victim, def),
                NeutralAttack::Splash => {
                    self.proc_gunpowder_gauntlets(attacker, victim, def, dealt)
                }
                NeutralAttack::Bleed => {}
                NeutralAttack::Silence => self.proc_mind_breaker(attacker, victim, def, potency),
                NeutralAttack::ManaDamage => self.proc_witchbane(attacker, victim, def),
            }
        }
        if dealt > 0
            && let Some(def) = self.equipped_neutral_artifact(victim).and_then(item_def)
            && def.neutral_passive == Some(NeutralPassive::Counterattack)
        {
            self.proc_defiant_shell(victim, attacker, def);
        }
    }

    /// Beat the Crowd (build 6997): `bonus_damage` magic on the struck target, and around it
    /// `splash_pct` "of the original attack's damage plus the additional magic damage": the
    /// attack's share as a physical splash, the bonus's as magic.
    fn proc_gunpowder_gauntlets(
        &mut self,
        attacker: Entity,
        victim: Entity,
        def: &ItemDef,
        dealt: i32,
    ) {
        let bonus = self.neutral_value(attacker, def, "bonus_damage");
        let splash_radius = def.value_int("splash_radius");
        let splash_pct = i64::from(def.value_int("splash_pct").max(0));
        self.spend_neutral_cooldown(attacker, GUNPOWDER_GAUNTLETS);
        let amp_bp = self.outgoing_damage_amp_bp(Some(attacker), DamageKind::Magical);
        self.push_item_magic_hit(attacker, GUNPOWDER_GAUNTLETS, victim, bonus, amp_bp);
        let share = |amount: i32| (i64::from(amount.max(0)) * splash_pct / 100) as i32;
        let (attack_splash, magic_splash) = (share(dealt), share(bonus));
        if (attack_splash > 0 || magic_splash > 0)
            && let Some(at) = self.pos(victim)
        {
            for foe in self
                .enemy_area_targets(attacker, at, Radius::aoe(splash_radius), false)
                .into_iter()
                .filter(|&foe| foe != victim)
            {
                if attack_splash > 0 {
                    self.push_splash_hit(
                        Some(attacker),
                        foe,
                        attack_splash,
                        Some(Inflictor::Item(GUNPOWDER_GAUNTLETS)),
                        crate::game::Category::Plain,
                    );
                }
                self.push_item_magic_hit(attacker, GUNPOWDER_GAUNTLETS, foe, magic_splash, amp_bp);
            }
        }
    }

    /// Witchbane's Subjugate (build 6997): each attack deals `damage` percent of the target's
    /// maximum mana as magic damage.
    fn proc_witchbane(&mut self, attacker: Entity, victim: Entity, def: &ItemDef) {
        let pct = i64::from(self.neutral_value(attacker, def, "damage").max(0));
        let max_mana = i64::from(
            self.stats
                .get(victim)
                .map_or(0, |s| s.max_mana.to_int().max(0)),
        );
        // At most `max_mana`, an `i32` itself, for any percentage up to a hundred.
        let rider = (max_mana * pct / 100).min(i64::from(i32::MAX)) as i32;
        let amp_bp = self.outgoing_damage_amp_bp(Some(attacker), DamageKind::Magical);
        self.push_item_magic_hit(attacker, HEAVY_BLADE, victim, rider, amp_bp);
    }

    fn proc_defiant_shell(&mut self, defender: Entity, attacker: Entity, def: &ItemDef) {
        if !self.alive(defender)
            || !self.alive(attacker)
            || self.held(defender)
            || self.disarmed(defender)
            || self.structure(attacker)
        {
            return;
        }
        if !self.neutral_ready(defender) || !self.in_reach(defender, attacker) {
            return;
        }
        let pct = self.neutral_value(defender, def, "counter_damage").max(0);
        let atk = self.stats.get(defender).map_or(0, |s| s.damage.max(0));
        let dmg = atk * pct / 100;
        if dmg <= 0 {
            return;
        }
        self.spend_neutral_cooldown(defender, DEFIANT_SHELL);
        self.push_reflected_hit(
            Some(defender),
            attacker,
            dmg,
            DamageKind::Physical,
            Some(Inflictor::Item(DEFIANT_SHELL)),
        );
    }

    fn proc_vile_phial(&mut self, attacker: Entity, victim: Entity, def: &ItemDef) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        let req = def.value_int("required_hits").max(1) as u32;
        let counter_ticks = def.value_ticks("counter_duration").max(1);
        let effect = bota_proto::EffectId::VILE_PHIAL_COUNTER;
        let is_counter =
            |held: &Modifier| held.kind.effect_id() == effect && held.source == Some(attacker);
        let count = self
            .modifiers
            .get(victim)
            .and_then(|modifiers| {
                modifiers
                    .active()
                    .find(|held| is_counter(held))
                    .and_then(|held| held.kind.stacks())
            })
            .unwrap_or(0)
            .saturating_add(1);
        if count >= req {
            self.remove_modifiers_where(victim, crate::game::RemovalReason::Consumed, is_counter);
            self.grant_modifier(attacker, victim, (VILE_PHIAL, def), 0);
            let ends_at = self.item_debuff_ends_at(victim, VILE_PHIAL);
            let dur = def.value_ticks("poison_duration").max(1);
            let dps = self
                .neutral_value(attacker, def, "damage_per_second")
                .max(1);
            let interval = rules::TICKS_PER_SECOND;
            let clock = PulseClock::new(self.tick, dur, interval);
            let amp_bp = self.item_magic_amp(attacker);
            self.neutral_items_rt.insert_dot(NeutralDot {
                source: attacker,
                target: victim,
                item: VILE_PHIAL,
                damage: dps,
                clock,
                damage_amp_bp: amp_bp,
                ends_at,
            });
            self.ensure_stats(victim);
        } else {
            self.put_modifier(
                victim,
                Modifier::new(
                    ModifierKind::Counter { effect, count },
                    Some(attacker),
                    Some(Inflictor::Item(VILE_PHIAL)),
                    Some(counter_ticks),
                )
                .with_ignore_sr(true),
            );
        }
    }

    /// Serrated Shiv's chance is one of its effectiveness values (`apply_effectiveness`), so it
    /// moves with the attack's item potency.
    pub(in crate::game::systems) fn roll_serrated_shiv(
        &mut self,
        attacker: Entity,
        victim: Entity,
        potency: ItemPotency,
    ) -> bool {
        if !self.proc_target(attacker, victim)
            || self.equipped_neutral_artifact(attacker) != Some(SERRATED_SHIV)
            || !self.neutral_ready(attacker)
        {
            return false;
        }
        let def = item_def(SERRATED_SHIV).expect("Serrated Shiv definition");
        let chance = potency.odds(bota_core::Odds::percent(def.value_int("proc_chance") as u8));
        if self.roll_attack_prd(attacker, victim, AttackPrd::Item(200), chance) {
            self.spend_neutral_cooldown(attacker, SERRATED_SHIV);
            true
        } else {
            false
        }
    }

    pub(in crate::game::systems) fn land_serrated_shiv(
        &mut self,
        attacker: Entity,
        victim: Entity,
    ) {
        let def = item_def(SERRATED_SHIV).expect("Serrated Shiv definition");
        let dmg = if self.kind.get(victim) == Some(&UnitKind::Roshan) {
            self.neutral_value(attacker, def, "hp_dmg_rosh")
        } else {
            let cur_hp = self.health.get(victim).map_or(0, |h| h.hp.to_int().max(0));
            cur_hp * self.neutral_value(attacker, def, "hp_dmg") / 100
        };
        if dmg > 0 {
            self.push_splash_hit(
                Some(attacker),
                victim,
                dmg,
                Some(Inflictor::Item(SERRATED_SHIV)),
                crate::game::Category::Plain,
            );
        }
    }

    fn proc_mind_breaker(
        &mut self,
        attacker: Entity,
        victim: Entity,
        def: &ItemDef,
        potency: ItemPotency,
    ) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        let Some(duration) = def.value("duration").and_then(|values| values.first()) else {
            return;
        };
        let artifact_ms = duration.0 * (100 + self.curio_artifact_bonus_pct(attacker)) / 100;
        let dur = bota_core::ticks_of_ms(potency.scale(artifact_ms)).max(1);
        self.spend_neutral_cooldown(attacker, MIND_BREAKER);
        let kind = ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        };
        self.put_item_modifier(attacker, MIND_BREAKER, victim, kind, dur);
    }

    pub(crate) fn on_damage_landed_neutral(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.amount <= 0 {
                continue;
            }
            // Safety Bubble & Block of Cheese: enemy damage delays idle barrier restoration.
            if self.enemy_damage(blow.source, blow.target) {
                if let Some(b) = self.neutral_items_rt.safety_bubble_mut(blow.target)
                    && let Some(def) = item_def(SAFETY_BUBBLE)
                {
                    b.restore_at = self.tick + def.value_ticks("restore_time").max(1);
                }
                if let Some((_, at)) = self
                    .neutral_items_rt
                    .cheese_barriers
                    .iter_mut()
                    .find(|(e, _)| *e == blow.target)
                    && let Some(def) = item_def(ItemId::ROYALE_WITH_CHEESE)
                {
                    *at = self.tick + def.value_ticks("idle").max(1);
                }
            }
            if blow.reflected {
                continue;
            }
            let class = self.classify_damage_source(blow.source, blow.target);
            if matches!(
                class,
                DamageSourceClass::HostileHero | DamageSourceClass::HostilePlayerControlled
            ) && self.equipped_neutral_artifact(blow.target) == Some(FLICKER)
            {
                let struck = &mut self.neutral_items_rt.flicker_struck;
                struck.retain(|&(unit, _)| unit != blow.target);
                struck.push((blow.target, self.tick));
            }
            // Build 6997 ends Bottoms Up on both hero attacks and hero spells.
            if matches!(
                class,
                DamageSourceClass::HostileHero | DamageSourceClass::Roshan
            ) {
                self.remove_modifiers_where(blow.target, RemovalReason::Consumed, |held| {
                    matches!(held.kind, ModifierKind::Clarity { .. })
                        && held.inflictor == Some(Inflictor::Item(MANA_DRAUGHT))
                });
            }
            // Rattlecage: accumulate incoming damage on victim; fire projectiles every 220 dmg.
            if self.equipped_neutral_artifact(blow.target) == Some(RATTLECAGE)
                && blow.source != Some(blow.target)
            {
                self.accum_rattlecage(blow.target, blow.amount);
            }
            // Conjurer's Catalyst: accumulate spell damage dealt by caster; blast every 150 dmg.
            if blow.spell
                && let Some(src) = blow.source
                && src != blow.target
                && self.equipped_neutral_artifact(src) == Some(CONJURERS_CATALYST)
            {
                self.accum_catalyst(src, blow.target, blow.amount);
            }
        }
    }

    fn accum_rattlecage(&mut self, victim: Entity, amount: i32) {
        let Some(def) = item_def(RATTLECAGE) else {
            return;
        };
        let reset = def.value_ticks("damage_reset_interval").max(1);
        let entries = &mut self.neutral_items_rt.rattlecages;
        let procs = DamageAccum::add(entries, (victim, None), amount, def, self.tick, reset, 0);
        for _ in 0..procs {
            self.rattlecage_burst(victim, def);
        }
    }

    fn accum_catalyst(&mut self, caster: Entity, target: Entity, amount: i32) {
        let Some(def) = item_def(CONJURERS_CATALYST) else {
            return;
        };
        let reset = def.value_ticks("duration").max(1);
        let cooldown = def.value_ticks("cooldown").max(1);
        let entries = &mut self.neutral_items_rt.catalysts;
        let procs = DamageAccum::add(
            entries,
            (caster, Some(target)),
            amount,
            def,
            self.tick,
            reset,
            cooldown,
        );
        if procs == 0 {
            return;
        }
        let Some(at) = self.pos(target) else {
            return;
        };
        let key = if self.is_hero(target) {
            "damage"
        } else {
            "damage_creep"
        };
        let damage = self.neutral_value(caster, def, key);
        if damage <= 0 {
            return;
        }
        let amp_bp = self.item_magic_amp(caster);
        let foes =
            self.enemy_area_targets(caster, at, Radius::aoe(def.value_int("damage_aoe")), false);
        for _ in 0..procs {
            for &foe in &foes {
                if foe == target {
                    continue;
                }
                self.hits.push_back(
                    Hit::spell(
                        Some(caster),
                        Some(Inflictor::Item(CONJURERS_CATALYST)),
                        foe,
                        damage,
                        DamageKind::Magical,
                        amp_bp,
                    )
                    .with_reactive()
                    .with_pierces_immunity(true),
                );
            }
        }
    }

    /// Shared cast-committed neutral hook for both abilities (`pay_for_ability`) and active
    /// items (`pay_for_use`): Spellslinger recovers none when Blood Magic paid in health, while
    /// Dezun Bloodrite always charges a share of the mana cost (`A21`) and Balmhook triggers on
    /// friendly-targeted casts (`A07`).
    pub(crate) fn on_cast_committed_neutral(
        &mut self,
        caster: Entity,
        cost: i32,
        paid_in_blood: bool,
        target: Target,
    ) {
        let mana_spent =
            if paid_in_blood && self.equipped_neutral_artifact(caster) == Some(SPELLSLINGER) {
                0
            } else {
                cost
            };
        self.on_spell_cast_neutral(caster, mana_spent, target);
    }

    /// Runs cast-triggered artifacts when the ability fires, using its computed mana cost and
    /// what it was aimed at.
    pub(crate) fn on_spell_cast_neutral(
        &mut self,
        caster: Entity,
        mana_spent: i32,
        target: Target,
    ) {
        let Some(def) = self.equipped_neutral_artifact(caster).and_then(item_def) else {
            return;
        };
        match def.neutral_passive {
            Some(NeutralPassive::OnCast(NeutralCast::RestoreMana)) if mana_spent > 0 => {
                let total = mana_spent * self.neutral_value(caster, def, "mana_pct") / 100;
                if total > 0 {
                    let dur = def.value_ticks("duration").max(1);
                    let interval = def.value_ticks("restore_tickrate").max(1);
                    let clock = PulseClock::new(self.tick, dur, interval);
                    let per_pulse = (total / i32::from(clock.pulses_left)).max(1);
                    self.admit_spellslinger(SpellslingerBuff {
                        entity: caster,
                        mana_per_pulse: per_pulse,
                        remaining: total,
                        clock,
                    });
                }
            }
            Some(NeutralPassive::OnCast(NeutralCast::SpendHealth)) if mana_spent > 0 => {
                let hp_cost = mana_spent * def.value_int("health_pct") / 100;
                self.pay_hp_cost(
                    caster,
                    Inflictor::Item(def.id),
                    Fixed::from_int(hp_cost),
                    true,
                );
            }
            Some(NeutralPassive::OnCast(NeutralCast::HealOnRestoration)) => {
                self.grant_balmhook_buff(caster, target)
            }
            _ => {}
        }
    }

    /// Starts a Spellslinger restore. A caster already running
    /// [`MAX_SPELLSLINGERS`] of them adds this one's mana to its newest instead, so no
    /// mana a spell earned is lost.
    fn admit_spellslinger(&mut self, buff: SpellslingerBuff) {
        let running = &mut self.neutral_items_rt.spellslingers;
        if running.iter().filter(|s| s.entity == buff.entity).count() < MAX_SPELLSLINGERS {
            running.push(buff);
        } else if let Some(newest) = running.iter_mut().rev().find(|s| s.entity == buff.entity) {
            newest.remaining = newest.remaining.saturating_add(buff.remaining);
            newest.mana_per_pulse =
                (newest.remaining / i32::from(newest.clock.pulses_left.max(1))).max(1);
        }
    }

    /// Balmhook's Shepherd's Protection: a spell aimed at a friendly unit mends that unit by
    /// `bonus_health_regen` a second, 15.6 rather than 12 with Dormant Curio.
    fn grant_balmhook_buff(&mut self, carrier: Entity, target: Target) {
        let Target::Unit(wire) = target else {
            return;
        };
        let Some(friend) = self.of_wire(wire).filter(|&unit| {
            self.living_unit(unit) && self.team.get(unit) == self.team.get(carrier)
        }) else {
            return;
        };
        let Some(def) = item_def(BALMHOOK) else {
            return;
        };
        let regen_pct = def.curio_value(
            "bonus_health_regen",
            def.value_int("bonus_health_regen").max(0) * 100,
            self.neutral_potency_mult(carrier),
        );
        if regen_pct == 0 {
            return;
        }
        let per_tick = Fixed::from_ratio(regen_pct, 100 * rules::TICKS_PER_SECOND as i32);
        let kind = ModifierKind::Mending {
            effect: EffectId::BALMHOOK_PROTECTION,
            per_tick,
            breaks: false,
        };
        let dur = def.value_ticks("buff_duration").max(1);
        self.put_item_modifier(carrier, BALMHOOK, friend, kind, dur);
    }

    /// Clears combat transients so buyback starts clean. Preserves persistent artifact state
    /// while settling Divine Regalia's break and the Red Ledger reward.
    pub(crate) fn on_hero_death_neutral(
        &mut self,
        fall: &crate::game::FallenBody,
        credited_hero: Option<Entity>,
        assists: u16,
    ) {
        for unit in fall.bodies() {
            self.clear_neutral_items_rt_for(unit, None, true);
        }
        let root = fall.root;
        if self.equipped_neutral_artifact(root) == Some(DIVINE_REGALIA)
            && !self.neutral_items_rt.broken_regalia.contains(&root)
        {
            self.neutral_items_rt.broken_regalia.push(root);
            if let Some(slot) = self
                .inventory
                .get_mut(root)
                .and_then(|bag| bag.neutral.as_mut())
            {
                slot.artifact.active = false;
                slot.enchantment.active = false;
            }
            self.ensure_stats(root);
        }
        if !self.is_primary_hero(root) {
            return;
        }
        let Some(def) = item_def(RED_LEDGER) else {
            return;
        };
        if let Some(killer) = credited_hero
            && self.equipped_neutral_artifact(killer) == Some(RED_LEDGER)
            && let Some(seat) = self.seat_of(killer)
        {
            self.pay_red_ledger(seat, killer, fall, def, None);
        }
        for seat in 0..self.seats.len() {
            let slot = self.seats[seat].slot;
            if (assists & (1u16 << slot.0)) != 0
                && let Some(hero) = self.seats[seat].unit
                && Some(hero) != credited_hero
                && self.equipped_neutral_artifact(hero) == Some(RED_LEDGER)
            {
                self.pay_red_ledger(
                    seat,
                    hero,
                    fall,
                    def,
                    Some(def.value_int("assist_gold_pct")),
                );
            }
        }
    }

    fn pay_red_ledger(
        &mut self,
        seat: usize,
        hero: Entity,
        fall: &crate::game::FallenBody,
        def: &ItemDef,
        assist: Option<i32>,
    ) {
        let slot = self.seats[seat].slot;
        let marks = &mut self.neutral_items_rt.red_ledger_marks;
        let before = marks.len();
        marks.retain(|&(holder, target)| {
            holder != slot || !fall.bodies().any(|body| body == target)
        });
        if marks.len() == before {
            return;
        }
        if !marks.iter().any(|&(holder, _)| holder == slot) {
            self.use_red_ledger(hero, def);
        }
        let level = |unit| i32::from(self.level.get(unit).map_or(1, |l| l.0));
        let full = self.neutral_value(hero, def, "base_gold")
            + (level(fall.root) - level(hero)).max(0)
                * self.neutral_value(hero, def, "gold_per_level_difference");
        let bonus = assist.map_or(full, |pct| full * pct / 100);
        if bonus > 0 {
            self.award_gold(seat, bonus, GoldPool::Reliable);
        }
    }

    /// Whether damage from `source` on `target` is an enemy's: Safety Bubble lets the wearer's
    /// own and its allies' damage through (build 6997: the wearer's Death Coil and Rot cost
    /// health and leave the whole barrier). Damage of no source counts as an enemy's; the
    /// hit pipeline (`HitCx::soak_special_defenses`) asks the same.
    fn enemy_damage(&self, source: Option<Entity>, target: Entity) -> bool {
        source.is_none_or(|source| self.team.get(source) != self.team.get(target))
    }

    /// Soak damage through Safety Bubble (`enemy` damage only) and delay 30% via Prophet's
    /// Pendulum. Called inline from `hitting.rs` via `HitCx`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn soak_neutral_defenses(
        rt: &mut NeutralItemsState,
        def: &ItemDef,
        potency: i32,
        illusion: bool,
        target: Entity,
        source: Option<Entity>,
        mut taken: i32,
        removal: bool,
        spared: bool,
        enemy: bool,
        tick: u32,
    ) -> i32 {
        if taken <= 0 || removal {
            return taken;
        }
        match def.id {
            SAFETY_BUBBLE if enemy => {
                let unarmed = def.curio_value(
                    "shield",
                    def.value_int("shield").max(0) * BUBBLE_SCALE,
                    potency,
                );
                let entry = rt.ensure_safety_bubble(target, unarmed, tick);
                let soak = bubble_soak(taken, entry.left);
                entry.left -= soak;
                entry.restore_at = tick + def.value_ticks("restore_time").max(1);
                taken -= soak / BUBBLE_SCALE;
            }
            PROPHETS_PENDULUM if !illusion => {
                let delay_pct = i64::from(
                    def.curio_value("delay_pct", def.value_int("delay_pct"), potency)
                        .clamp(0, 99),
                );
                // Under `taken`, an `i32` itself.
                let delayed = (i64::from(taken) * delay_pct / 100) as i32;
                if delayed > 0 {
                    let clock = PulseClock::new(
                        tick,
                        def.value_ticks("delay_time").max(1),
                        def.value_ticks("damage_interval").max(1),
                    );
                    let entry = PendulumPool {
                        entity: target,
                        source,
                        remaining: delayed,
                        per_pulse: (delayed / i32::from(clock.pulses_left)).max(1),
                        spares: spared,
                        clock,
                    };
                    // A carrier at its cap takes the whole hit now: no debt is ever dropped.
                    if rt.book_pendulum(entry) {
                        taken -= delayed;
                    }
                }
            }
            _ => {}
        }
        taken
    }
}

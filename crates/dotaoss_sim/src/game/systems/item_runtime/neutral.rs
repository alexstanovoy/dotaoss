//! Active and passive neutral artifact mechanics.
//!
//! Uses shared push, projectile, modifier, hit, and illusion primitives.

use dotaoss_core::{
    BarrierKind, Control, ItemDef, ItemPotency, Laying, ModifierKind, NeutralActive, NeutralAttack,
    NeutralCast, NeutralPassive, UseSpec, clamp_to_map, item_def, point_ahead, rules, ticks_of_ms,
};
use dotaoss_proto::{
    Angle, DamageKind, EffectId, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind, Vec2,
};

use super::ItemProjectile;
use crate::engine::{Fnv, Specimen, StateHash, state_hash};
use crate::game::specialist::AttackPrd;
use crate::game::{
    AreaQuery, Dispel, DispelPower, Entity, GoldPool, Hit, IdleState, ItemStack, Landed, Modifier,
    Pierce, PoolId, Purpose, Radius, RemovalReason, Tree, World, wire_id,
};

use crate::game::systems::hitting::DamageSourceClass;
use crate::game::systems::illusion::{IllusionLifetime, IllusionSpec};

pub const DORMANT_CURIO: ItemId = ItemId(167);
pub const RED_LEDGER: ItemId = ItemId(168);
#[cfg(any(test, feature = "testing"))]
pub const SEEDS_OF_SERENITY: ItemId = ItemId(171);
pub const FORAGERS_KIT: ItemId = ItemId(172);
pub use dotaoss_core::STONEFEATHER_SATCHEL;
#[cfg(any(test, feature = "testing"))]
pub const PSYCHIC_HEADBAND: ItemId = ItemId(182);
pub const SAFETY_BUBBLE: ItemId = ItemId(183);
pub const JIDI_POLLEN_BAG: ItemId = ItemId(185);
pub const BRICK: ItemId = ItemId(186);
pub const GUNPOWDER_GAUNTLETS: ItemId = ItemId(189);
pub const DEFIANT_SHELL: ItemId = ItemId(190);
pub const SPELLSLINGER: ItemId = ItemId(192);
pub const MANA_DRAUGHT: ItemId = ItemId(193);
pub const PROPHETS_PENDULUM: ItemId = ItemId(198);
pub const BALMHOOK: ItemId = ItemId(201);
pub const RATTLECAGE: ItemId = ItemId(202);
pub const STORMCRAFTER: ItemId = ItemId(203);
pub const HARMONIZER: ItemId = ItemId(206);
pub use dotaoss_core::ENCHANTERS_BAUBLE;
pub const VILE_PHIAL: ItemId = ItemId(207);
pub const SERRATED_SHIV: ItemId = ItemId(208);
pub const FALLEN_SKY: ItemId = ItemId(210);
pub const FLICKER: ItemId = ItemId(211);
pub const MIND_BREAKER: ItemId = ItemId(213);
pub const DIVINE_REGALIA: ItemId = ItemId(214);
pub const HEAVY_BLADE: ItemId = ItemId(215);
pub const CONJURERS_CATALYST: ItemId = ItemId(218);
pub const GIANTS_RING: ItemId = ItemId(219);
pub const RIFTSHADOW_PRISM: ItemId = ItemId(221);
pub const ENHANCEMENT_AUDACIOUS: ItemId = ItemId(227);
#[cfg(any(test, feature = "testing"))]
pub const BOOK_OF_THE_DEAD: ItemId = ItemId(220);

/// A quarter turn, in brads.
const QUARTER_TURN: u16 = 1 << 14;

/// Book of the Dead's summons: two Demonic Warriors and two Demonic Archers (its tooltip).
const DEMONIC_SUMMONS: [&dotaoss_core::UnitDef; 4] = [
    &dotaoss_core::NECRONOMICON_WARRIOR,
    &dotaoss_core::NECRONOMICON_WARRIOR,
    &dotaoss_core::NECRONOMICON_ARCHER,
    &dotaoss_core::NECRONOMICON_ARCHER,
];

// Read the Curio-scaled capacity in hundredths before converting it to fixed point.
const BUBBLE_SCALE: i32 = 100;
// Every runtime list is bounded per owner, so one carrier's volume never evicts another's state.

/// Fallen Sky drops one caster has pending at once; a newer one replaces its oldest.
pub const MAX_FALLEN_SKIES: usize = 64;
/// Spellslinger restores one caster has running at once; past it, a new restore joins the newest.
pub const MAX_SPELLSLINGERS: usize = 64;
/// Prophet's Pendulum pools one carrier has running at once; past it, damage is not delayed.
pub const MAX_PENDULUMS: usize = 512;
/// Flicker blinks in place this long after its carrier takes player damage (build 6997
/// tooltip: "If cast within 3 seconds of receiving player damage, it will blink in place").
const FLICKER_DAMAGE_WINDOW: u32 = 3 * rules::TICKS_PER_SECOND;

// Declare each row's fields in their fingerprint order.
#[macro_export]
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
    /// Recharge timer link for Safety Bubble's [`BarrierPool`](crate::game::BarrierPool) in
    /// [`ModifierTable`](crate::game::ModifierTable).
    pub struct SafetyBubbleState {
        pub entity: Entity,
        pub pool: PoolId,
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

    /// Delayed damage pool for Prophet's Pendulum. Amounts are raw fixed-point health.
    pub struct PendulumPool {
        pub entity: Entity,
        pub source: Option<Entity>,
        pub remaining: i32,
        pub per_pulse: i32,
        pub spares: bool,
        clock: PulseClock,
    }

    /// Delayed meteor landing for Fallen Sky.
    pub struct FallenSkyDrop {
        pub caster: Entity,
        pub team: Team,
        pub at: Vec2,
        pub land_tick: u32,
    }
}

/// Damage accumulator for Rattlecage or Conjurer's Catalyst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct DamageAccum {
    pub entity: Entity,
    #[state_hash(ext = 0xEA)]
    pub target: Option<Entity>,
    pub accum: Fixed,
    pub reset_at: u32,
    pub ready_at: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
struct Foraging {
    trees: Vec<Tree>,
    refresh_at: u32,
    standing: Option<ForageStand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
struct ForageStand {
    tree: Tree,
    at: Vec2,
    since: u32,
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState)]
pub struct NeutralItemsState {
    pub safety_bubbles: Vec<SafetyBubbleState>,
    /// Block of Cheese Savory Shield idle-recharge timers (`(entity, restore_at)`).
    pub cheese_barriers: Vec<(Entity, u32)>,
    pub spellslingers: Vec<SpellslingerBuff>,
    pub pendulums: Vec<PendulumPool>,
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
    pub fn curio_bonus(&self, slot: SlotId) -> i32 {
        self.curio_boost
            .iter()
            .find_map(|&(owner, bonus)| (owner == slot).then_some(bonus))
            .unwrap_or(0)
    }
}

pub fn artifact_potency(curio: i32, _bonus: i32) -> i32 {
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
    /// Adds a hit's damage to what `entity` has gathered (from `target` alone, where it counts
    /// each apart), to be forgotten at `reset_at` unless another hit comes first.
    fn gather(
        entries: &mut Vec<Self>,
        (entity, target): (Entity, Option<Entity>),
        amount: Fixed,
        reset_at: u32,
    ) -> &mut Self {
        let held = entries
            .iter()
            .position(|e| e.entity == entity && e.target == target);
        let at = held.unwrap_or_else(|| {
            const MAX_TARGETS_PER_CASTER: usize = 128;
            push_owned(
                entries,
                MAX_TARGETS_PER_CASTER,
                Self {
                    entity,
                    target,
                    accum: Fixed::ZERO,
                    reset_at: 0,
                    ready_at: 0,
                },
                |entry| entry.entity,
            );
            entries.len() - 1
        });
        let entry = &mut entries[at];
        entry.accum += amount;
        entry.reset_at = reset_at;
        entry
    }

    fn threshold(def: &ItemDef) -> Fixed {
        Fixed::from_int(def.value_int("damage_threshold").max(1))
    }
}

impl NeutralItemsState {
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

    fn safety_bubble_mut(&mut self, entity: Entity) -> Option<&mut SafetyBubbleState> {
        self.safety_bubbles.iter_mut().find(|b| b.entity == entity)
    }

    /// Registers or refreshes Block of Cheese Savory Shield's idle-recharge entry.
    pub fn arm_cheese_barrier(&mut self, entity: Entity, now: u32) {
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
        fnv.u32(0); // Former periodic debuff table.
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

pub fn scale_enchantment_carried(
    carried: dotaoss_core::Carried,
    artifact_level: u8,
    potency: i32,
) -> dotaoss_core::Carried {
    dotaoss_core::amplify_enchantment(
        carried,
        dotaoss_core::enchantment_multiplier(artifact_level, potency),
    )
}

/// Serrated Shiv's current-HP physical bonus added directly onto the attack blow so it
/// reports with no item inflictor and cleaves with Battle Fury.
pub fn serrated_shiv_bonus(target_kind: Option<UnitKind>, hp_before: Fixed, potency: i32) -> i32 {
    let def = item_def(SERRATED_SHIV).expect("Serrated Shiv definition");
    if target_kind == Some(UnitKind::Roshan) {
        def.curio_value("hp_dmg_rosh", def.value_int("hp_dmg_rosh"), potency)
            .max(0)
    } else {
        let pct = def.curio_value("hp_dmg", def.value_int("hp_dmg"), potency);
        (hp_before.to_int().max(0) * pct / 100).max(0)
    }
}

impl World {
    /// Clears per-entity (and optional per-slot) neutral artifact runtime state.
    /// When `keep_persistent` is true (normal hero death), preserves `safety_bubbles`,
    /// `cheese_barriers`, `foraging`, `broken_regalia`, `curio_boost`, and `red_ledger_marks`
    /// while purging active combat transients so immediate buyback cannot inherit stale DoTs,
    /// pendulums, or drops.
    #[inline(never)]
    pub fn clear_neutral_items_rt_for(
        &mut self,
        entity: Entity,
        slot: Option<SlotId>,
        keep_persistent: bool,
    ) {
        let modifiers = &mut self.modifiers;
        let rt = &mut self.neutral_items_rt;
        rt.spellslingers.retain(|s| s.entity != entity);
        rt.pendulums.retain(|p| p.entity != entity);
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
            rt.safety_bubbles.retain(|b| {
                if b.entity == entity {
                    modifiers.remove_barrier_pool(b.pool);
                    false
                } else {
                    true
                }
            });
            rt.cheese_barriers.retain(|&(e, _)| e != entity);
            rt.foraging.retain(|&(owner, _)| owner != entity);
            rt.broken_regalia.retain(|&e| e != entity);
            rt.red_ledger_marks.retain(|&(_, target)| target != entity);
            if let Some(s) = slot {
                self.clear_neutral_items_rt_slot(s);
            }
        }
    }

    /// Fills Block of Cheese's barrier, which outlasts a death, as its bearer rises (Dota 7.42a,
    /// build 7029).
    pub fn fill_cheese_barrier(&mut self, hero: Entity) {
        let (Some(def), Some((_, restore_at))) = (
            item_def(ItemId::ROYALE_WITH_CHEESE),
            self.neutral_items_rt
                .cheese_barriers
                .iter_mut()
                .find(|(bearer, _)| *bearer == hero),
        ) else {
            return;
        };
        *restore_at = self.tick;
        let whole = dotaoss_core::Damage::whole(def.value_int("shield").max(0));
        let Some(worn) = self.modifiers.get_mut(hero) else {
            return;
        };
        for held in worn.iter_mut() {
            if let ModifierKind::Barrier {
                effect: EffectId::ROYALE_WITH_CHEESE_SHIELD,
                ref mut remaining,
                ..
            } = held.kind
            {
                (*remaining, held.damage_fraction) = Modifier::split_damage_amount(whole);
            }
        }
    }

    /// Clears Curio boosts and Red Ledger marks so a reused slot starts clean.
    pub fn clear_neutral_items_rt_slot(&mut self, slot: SlotId) {
        self.neutral_items_rt
            .curio_boost
            .retain(|&(s, _)| s != slot);
        self.neutral_items_rt
            .red_ledger_marks
            .retain(|&(s, _)| s != slot);
    }

    pub fn curio_artifact_bonus_pct(&self, entity: Entity) -> i32 {
        self.owner
            .get(entity)
            .map_or(0, |&slot| self.neutral_items_rt.curio_bonus(slot))
    }

    /// Neutral artifact potency multiplier in percent (`100` = nominal, `120` with Evolved,
    /// `130` with Dormant Curio next-craft boost, additive).
    pub fn neutral_potency_mult(&self, entity: Entity) -> i32 {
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

    fn harmonizer_eligible_slots(
        &self,
        entity: Entity,
    ) -> Option<(&crate::game::AbilityBook, Vec<usize>)> {
        if self.equipped_neutral_artifact(entity) != Some(HARMONIZER) {
            return None;
        }
        let book = self.abilities.get(entity)?;
        let slots = self
            .visible_ability_slots(entity, book)
            .into_iter()
            .filter(|&slot| {
                let held = book.slots[slot];
                held.level > 0
                    && (self.ability_cooldown(entity, held.id, held.level) > 0
                        || self.ability_recharge_period(entity, held.id) > 0)
            })
            .collect();
        Some((book, slots))
    }

    /// Whether a Harmonizer-eligible hero ability is currently cooling (on cast cooldown or on a
    /// charge-restore timer / empty charges, matching Dota 7.42a build 7029).
    fn harmonizer_ability_cooling(&self, entity: Entity, held: &crate::game::AbilityState) -> bool {
        held.cooldown > 0
            || self
                .effective_charges(entity, held.id)
                .is_some_and(|(available, left)| available == 0 || left > 0)
    }

    pub fn harmonizer_mana_cost_cut(&self, entity: Entity) -> i32 {
        let Some((book, slots)) = self.harmonizer_eligible_slots(entity) else {
            return 0;
        };
        let ready = slots
            .into_iter()
            .filter(|&slot| !self.harmonizer_ability_cooling(entity, &book.slots[slot]))
            .count() as i32;
        let per_ready = item_def(HARMONIZER).map_or(0, |def| {
            def.curio_value(
                "manacost_reduction",
                def.value_int("manacost_reduction") * 100,
                self.neutral_potency_mult(entity),
            )
        });
        (per_ready * ready).clamp(0, rules::NOMINAL_BP)
    }

    pub fn harmonizer_spell_lifesteal_pct(&self, entity: Entity) -> i32 {
        let Some((book, slots)) = self.harmonizer_eligible_slots(entity) else {
            return 0;
        };
        let cooling = slots
            .into_iter()
            .filter(|&slot| self.harmonizer_ability_cooling(entity, &book.slots[slot]))
            .count() as i32;
        if cooling == 0 {
            return 0;
        }
        let per_cooling = item_def(HARMONIZER).map_or(0, |def| {
            def.curio_value(
                "spell_lifesteal",
                def.value_int("spell_lifesteal"),
                self.neutral_potency_mult(entity),
            )
        });
        per_cooling.saturating_mul(cooling).max(0)
    }

    pub fn use_neutral_active(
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
            NeutralActive::Forage => false,
            NeutralActive::ForagedFood => self.use_foraged_item(user, def, target, reach).is_some(),
            NeutralActive::RegenZone => self
                .use_seeds_of_serenity(user, def, target, reach)
                .is_some(),
            NeutralActive::RestoreMana => self.use_mana_draught(user, def, target, reach).is_some(),
            // Both artifacts bypass spell shields. Headband can also push another ally.
            NeutralActive::Push | NeutralActive::Projectile => {
                let Some(on) = self.item_unit_target(target).filter(|&on| on != user) else {
                    return false;
                };
                if self.item_combat_target(user, item, on, reach).is_none() {
                    return false;
                }
                if active == NeutralActive::Projectile {
                    self.launch_neutral_missile(user, on, def)
                } else {
                    self.push_headband_target(user, on, def)
                }
            }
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
            .carried_stack(dotaoss_proto::NEUTRAL_SLOT)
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
            .and_then(|bag| bag.carried_stack_mut(dotaoss_proto::NEUTRAL_SLOT))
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
                && (matches!(item, FORAGERS_KIT | HARMONIZER | RED_LEDGER)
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
        let mut push = self
            .push_from(user, Inflictor::Item(def.id), [from.pos, aim], Fixed::ZERO)
            .in_arc(
                self.tick,
                duration,
                dotaoss_core::POGO_STICK_FORCED_HEIGHT,
                0,
                None,
            );
        push.effect = Some(EffectId::POGO_STICK_ACTIVE);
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
        // Match live Dota: a ranked category qualifies at `min_hit_list_size` and marks up to
        // `min(3, enemies)` targets (falling back to available enemies in 1v1 test arenas).
        let min_limit = def.value_int("min_hit_list_size").max(1) as usize;
        let limit = if enemies.len() >= min_limit {
            enemies.len().min(3)
        } else {
            enemies.len()
        };
        let marks = &mut self.neutral_items_rt.red_ledger_marks;
        marks.retain(|&(holder, _)| holder != slot);
        marks.extend(
            enemies
                .into_iter()
                .take(limit)
                .map(|(_, target)| (slot, target)),
        );
        self.sync_red_ledger_modifiers(user);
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
                match roll.below(4) {
                    0 => {
                        self.award_gold(seat, def.value_int("gold_amount"), GoldPool::Reliable);
                    }
                    pick => {
                        let food = match pick {
                            1 => ItemId::FORAGERS_HEALTH,
                            2 => ItemId::FORAGERS_STATS,
                            _ => ItemId::FORAGERS_MANA,
                        };
                        let charges = item_def(food).expect("Forager food is catalogued").charges;
                        let stack =
                            ItemStack::granted(food, self.seats[seat].slot, self.tick, charges);
                        let taken = self.may_receive_item(user, food)
                            && self
                                .inventory
                                .get_mut(user)
                                .is_some_and(|bag| bag.receive(stack));
                        if taken {
                            self.ensure_stats(user);
                        } else {
                            self.lay_loot_from(user, stack, at);
                        }
                    }
                }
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

    /// Food is used from its own inventory slot. The kit itself is passive.
    pub fn foraged_item_ready(&self, _user: Entity) -> bool {
        false
    }

    fn use_foraged_item(
        &mut self,
        user: Entity,
        def: &ItemDef,
        target: Target,
        reach: i32,
    ) -> Option<()> {
        let on = match target {
            Target::None => user,
            Target::Unit(id) => self.of_wire(id)?,
            _ => return None,
        };
        if !self.alive(on)
            || self.team.get(on) != self.team.get(user)
            || (on != user && !self.within_reach(user, on, rules::units(reach)))
        {
            return None;
        }
        let stats = *self.stats.get(on)?;
        let with = Some(Inflictor::Item(def.id));
        match def.id {
            ItemId::FORAGERS_HEALTH => {
                let per_tick = stats.max_hp.mul_ratio(
                    def.value_int("health_regen_pct"),
                    100 * rules::TICKS_PER_SECOND as i32,
                );
                self.put_item_modifier(
                    user,
                    def.id,
                    on,
                    ModifierKind::Mending {
                        effect: EffectId::FORAGERS_HEALTH,
                        per_tick,
                        breaks: def.value_int("break_on_hero_damage") != 0,
                    },
                    def.value_ticks("buff_duration"),
                );
            }
            ItemId::FORAGERS_STATS => {
                self.stack_foragers_stats(user, on, def, &stats, with);
            }
            ItemId::FORAGERS_MANA => {
                let restored = Fixed::from_int(def.value_int("replenish_amount"))
                    + stats.max_mana.scale_pct(def.value_int("mana_pct"));
                self.restore_mana(on, restored, with.map(|item| (user, item)));
            }
            _ => return None,
        }
        Some(())
    }

    fn stack_foragers_stats(
        &mut self,
        user: Entity,
        on: Entity,
        def: &ItemDef,
        stats: &crate::game::Stats,
        with: Option<Inflictor>,
    ) {
        let mut stacked = false;
        if let Some(mods) = self.modifiers.get_mut_untracked(on) {
            for held in mods.iter_mut() {
                if let ModifierKind::Stacks {
                    effect: EffectId::FORAGERS_NUTS_CONSUMED,
                    stacks,
                    max_stacks,
                    ..
                } = &mut held.kind
                {
                    *stacks = stacks.saturating_add(1).min(*max_stacks);
                    stacked = true;
                    break;
                }
            }
        }
        if stacked {
            self.modifiers.mark_changed(on);
            self.ensure_stats(on);
            return;
        }
        let laying = Laying::unbonused(0)
            .with_item(def.id, 1, def.charges)
            .with_wearer_attributes(stats.attributes, stats.primary);
        self.put_stat_modifier(
            on,
            Modifier::from_delta(
                ModifierKind::stacks_mod(
                    EffectId::FORAGERS_NUTS_CONSUMED,
                    dotaoss_core::Dispel::No,
                    1,
                    u16::MAX,
                    Self::effect_stat(EffectId::FORAGERS_NUTS_CONSUMED, &laying).delta,
                ),
                Some(user),
                with,
                None,
            ),
        );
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

    /// Effective per-tick health regen contributed by any active `SEEDS_OF_SERENITY_AURA`
    /// on `user`, scaled by the caster's regen and restoration amplification so re-casting inside
    /// a zone does not compound.
    fn own_seeds_regen_contribution(&self, user: Entity, stats: &crate::game::Stats) -> Fixed {
        let Some(mods) = self.modifiers.get(user) else {
            return Fixed::ZERO;
        };
        let raw = mods
            .active()
            .filter_map(|held| match held.kind {
                ModifierKind::Mending {
                    effect: EffectId::SEEDS_OF_SERENITY_AURA,
                    per_tick,
                    ..
                } => Some(per_tick),
                _ => None,
            })
            .fold(Fixed::ZERO, |acc, v| acc + v);
        if raw <= Fixed::ZERO {
            return Fixed::ZERO;
        }
        let di = mods.state_cache().debuff_immune;
        let hp_amp_pct = mods.working(di).fold(0i32, |acc, held| {
            let extra = match held.kind {
                ModifierKind::HeartstopperAura {
                    heal_reduction_pct, ..
                } => -i32::from(heal_reduction_pct),
                _ => i32::from(self.modifiers.delta(held).hp_regen_amp_pct),
            };
            acc + extra
        });
        let scaled = if hp_amp_pct != 0 {
            raw.mul_ratio((100 + hp_amp_pct).max(0), 100)
        } else {
            raw
        };
        crate::game::systems::restoration::gain(scaled, stats.restoration).amount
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
        let caster_per_tick = self.stats.get(user).map_or(Fixed::ZERO, |s| {
            let own_seeds = self.own_seeds_regen_contribution(user, s);
            (s.hp_regen - own_seeds).max(Fixed::ZERO)
        });
        let potency = self.neutral_potency_mult(user);
        let flat = def.curio_value_bp("aura_health_regen", potency);
        let share_bp = def.curio_value_bp("aura_health_regen_pct", potency);
        let total = Fixed::from_ratio(flat, rules::NOMINAL_BP / 100)
            + caster_per_tick
                .mul_ratio(rules::TICKS_PER_SECOND as i32 * share_bp, rules::NOMINAL_BP);
        self.spawn_ground_zone(crate::game::GroundZone {
            affect_allies: true,
            pierces_bkb: true,
            modifier: Some(
                ModifierKind::Mending {
                    effect: EffectId::SEEDS_OF_SERENITY_AURA,
                    per_tick: total.mul_ratio(1, rules::TICKS_PER_SECOND as i32),
                    breaks: false,
                }
                .into(),
            ),
            modifier_ticks: rules::TICKS_PER_SECOND / 2,
            ..crate::game::GroundZone::new(
                user,
                team,
                dotaoss_proto::AbilityId(0),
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
                    || !self
                        .effective_target_kind(on)
                        .is_some_and(|kind| dotaoss_core::item_reaches_kind(def.id, kind))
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
        let share_bp = def.curio_value_bp("mana_restore_pct", self.neutral_potency_mult(user));
        let total = flat + max_mana * share_bp / rules::NOMINAL_BP;
        let ticks = def.value_ticks("heal_duration").max(1);
        let per_tick = dotaoss_core::mend_per_tick(total, ticks);
        self.put_item_modifier(
            user,
            def.id,
            on,
            ModifierKind::Clarity {
                effect: EffectId::MANA_DRAUGHT,
                per_tick,
                breaks: false,
            },
            ticks,
        );
        Some(())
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
        let radius = Radius::fixed(def.value_int("debuff_radius"));
        let duration = def.value_ticks("debuff_duration").max(1);
        let interval = def.value_ticks("damage_interval").max(1);
        let share_bp = def.curio_value_bp("hp_damage", self.neutral_potency_mult(user));
        let enemies = self.enemy_area_targets(user, at, radius, false);
        // One as it lands and one after each interval, the last as it ends.
        let pulses = duration / interval + 1;
        let cut_bp = def.value_int("health_regen_loss") * 100;
        for enemy in enemies {
            let max_hp = self
                .stats
                .get(enemy)
                .map_or(Fixed::ZERO, |stats| stats.max_hp);
            let damage = dotaoss_core::Damage::fixed(max_hp).ratio(
                i64::from(share_bp),
                i64::from(rules::NOMINAL_BP) * i64::from(pulses),
            );
            self.put_neutral_dot(user, enemy, def, damage, cut_bp);
        }
        Some(())
    }

    fn put_neutral_dot(
        &mut self,
        source: Entity,
        target: Entity,
        def: &ItemDef,
        damage: dotaoss_core::Damage,
        cut_bp: i32,
    ) {
        let template = def.modifiers[0];
        let (dps, damage_fraction) = Modifier::split_damage_amount(damage);
        let dot = ModifierKind::SoulDamage {
            effect: template.effect,
            dps,
            current_hp_pct: 0,
            restoration_cut_pct: 0,
            true_sight_and_vision: false,
            since: self.tick,
        };
        let mut modifier = Modifier::new(
            dot,
            Some(source),
            Some(Inflictor::Item(def.id)),
            Some(template.ticks),
        )
        .with_allegiance(crate::game::ModifierAllegiance::Hostile)
        .with_cached_radius(Some(cut_bp));
        modifier.modifier.damage_fraction = damage_fraction;
        self.put_stat_modifier(target, modifier);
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
    pub fn land_neutral_missile(&mut self, user: Entity, on: Entity, item: ItemId) {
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
        self.drain_barriers(on, dotaoss_core::Damage::whole(barrier_dmg));
        let dmg = self.neutral_value(user, def, "damage").max(0);
        self.push_item_spell_hit(user, def.id, on, dmg, DamageKind::Physical);
    }

    /// Puts `user`, come from `from`, down on the clear space nearest `aim` through the movement
    /// system, which drops its route and motion and refreshes what it sees. Where it
    /// landed, if anywhere.
    fn land_neutral_relocation(&mut self, user: Entity, from: Vec2, aim: Vec2) -> Option<Vec2> {
        let landing = self.clear_landing(user, from, aim)?;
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
            dotaoss_core::move_towards(from, at, rules::units(reach))
        });
        // Fallen Sky's descent banishes the caster invulnerable/out-of-world without ethereal.
        let descent = ModifierKind::state(EffectId::MANTA_PHASE, dotaoss_core::ModFlags::NONE);
        let land_ticks = def.value_ticks("land_time").max(1);
        self.disjoint(user);
        self.put_item_modifier(user, def.id, user, descent, land_ticks);
        let entry = FallenSkyDrop {
            caster: user,
            team,
            at: aim,
            land_tick: self.tick + land_ticks,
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
        // Debuff Immunity turns a debuff away, not the loss of a buff.
        for enemy in self.enemy_area_targets(user, at, Radius::aoe(radius), true) {
            self.dispel(enemy, Dispel::Buffs, DispelPower::Basic);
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
        let illusion = self.spawn_strong_illusion(IllusionSpec {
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
        self.ensure_stats(illusion);
        if let (Some(src_mp), Some(ill_max), Some(dst_mp)) = (
            self.mana.get(user).copied(),
            self.stats.get(illusion).map(|s| s.max_mana),
            self.mana.get_mut(illusion),
        ) {
            dst_mp.mana = src_mp.mana.min(ill_max);
        }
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

    pub fn tick_neutral_items_rt(&mut self) {
        let carriers = self.ticking_carriers();
        self.sync_harmonizer_modifiers(&carriers);
        self.tick_red_ledger(&carriers);
        self.tick_regen_barriers(&carriers);
        self.tick_spellslingers();
        self.tick_pendulums();
        self.tick_stormcrafter(&carriers);
        self.tick_giants_ring(&carriers);
        self.tick_foragers_kit(&carriers);
        self.tick_foragers_health();
        self.recycle_entity_snapshot(carriers);
        self.tick_fallen_skies();
        let now = self.tick;
        let rt = &mut self.neutral_items_rt;
        rt.rattlecages.retain(|r| r.reset_at > now);
        rt.catalysts.retain(|c| c.reset_at > now);
        rt.flicker_struck
            .retain(|&(_, at)| now < at + FLICKER_DAMAGE_WINDOW);
    }

    fn sync_harmonizer_modifiers(&mut self, carriers: &[Entity]) {
        for &carrier in carriers {
            if self.equipped_neutral_artifact(carrier) == Some(HARMONIZER)
                && !self.has_effect(carrier, EffectId::HARMONIZER_BUFF)
            {
                self.put_modifier(
                    carrier,
                    Modifier::new(
                        ModifierKind::Marker {
                            effect: EffectId::HARMONIZER_BUFF,
                        },
                        Some(carrier),
                        Some(Inflictor::Item(HARMONIZER)),
                        None,
                    ),
                );
            }
        }
        let stale: Vec<Entity> = self
            .effect_candidates(EffectId::HARMONIZER_BUFF)
            .filter(|&entity| {
                !self.alive(entity) || self.equipped_neutral_artifact(entity) != Some(HARMONIZER)
            })
            .collect();
        for entity in stale {
            self.remove_effect(entity, RemovalReason::Removed, EffectId::HARMONIZER_BUFF);
        }
    }

    fn tick_red_ledger(&mut self, carriers: &[Entity]) {
        let Some(def) = item_def(RED_LEDGER) else {
            return;
        };
        for &carrier in carriers {
            if self.equipped_neutral_artifact(carrier) != Some(RED_LEDGER) {
                continue;
            }
            if let Some(&slot) = self.owner.get(carrier)
                && !self
                    .neutral_items_rt
                    .red_ledger_marks
                    .iter()
                    .any(|&(holder, _)| holder == slot)
            {
                let _ = self.use_red_ledger(carrier, def);
                continue;
            }
            self.sync_red_ledger_modifiers(carrier);
        }
        let stale: Vec<Entity> = self
            .effect_candidates(EffectId::RED_LEDGER_BOUNTY)
            .filter(|&entity| {
                !self.alive(entity) || self.equipped_neutral_artifact(entity) != Some(RED_LEDGER)
            })
            .collect();
        for entity in stale {
            self.remove_effect(entity, RemovalReason::Removed, EffectId::RED_LEDGER_BOUNTY);
        }
    }

    fn sync_red_ledger_modifiers(&mut self, user: Entity) {
        let desired = self.owner.get(user).map_or(0, |&slot| {
            self.neutral_items_rt
                .red_ledger_marks
                .iter()
                .filter(|&&(holder, _)| holder == slot)
                .count()
        });
        let current = self.modifiers.get(user).map_or(0, |mods| {
            mods.active()
                .filter(|held| held.effect_id() == EffectId::RED_LEDGER_BOUNTY)
                .count()
        });
        if current == desired {
            return;
        }
        self.remove_effect(user, RemovalReason::Removed, EffectId::RED_LEDGER_BOUNTY);
        for _ in 0..desired {
            self.put_modifier(
                user,
                Modifier::new(
                    ModifierKind::Marker {
                        effect: EffectId::RED_LEDGER_BOUNTY,
                    },
                    Some(user),
                    Some(Inflictor::Item(RED_LEDGER)),
                    None,
                ),
            );
        }
    }

    /// Keeps active Forager's Health buffs tracking their wearer's current max HP.
    fn tick_foragers_health(&mut self) {
        let Some(def) = item_def(ItemId::FORAGERS_HEALTH) else {
            return;
        };
        let regen_pct = def.value_int("health_regen_pct");
        let denom = 100 * rules::TICKS_PER_SECOND as i32;
        let units: Vec<Entity> = self.effect_candidates(EffectId::FORAGERS_HEALTH).collect();
        for entity in units {
            let Some(max_hp) = self
                .alive(entity)
                .then(|| self.stats.get(entity).map(|s| s.max_hp))
                .flatten()
            else {
                continue;
            };
            let desired = max_hp.mul_ratio(regen_pct, denom);
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut_untracked(entity) {
                for held in mods.iter_mut() {
                    if let ModifierKind::Mending {
                        effect: EffectId::FORAGERS_HEALTH,
                        per_tick,
                        ..
                    } = &mut held.kind
                        && *per_tick != desired
                    {
                        *per_tick = desired;
                        changed = true;
                    }
                }
            }
            if changed {
                self.modifiers.mark_changed(entity);
                self.ensure_stats(entity);
            }
        }
    }

    /// What a carrier's Safety Bubble holds when full, in hundredths of a hit point: its
    /// `shield`, raised by Dormant Curio (125 to 162.5) and the carrier's artifact potency.
    fn safety_bubble_capacity(&self, carrier: Entity, def: &ItemDef) -> Fixed {
        Fixed::from_ratio(
            def.curio_value(
                "shield",
                def.value_int("shield").max(0) * BUBBLE_SCALE,
                self.neutral_potency_mult(carrier),
            ),
            BUBBLE_SCALE,
        )
    }

    /// Ensures `carrier`'s Safety Bubble barrier pool exists in [`ModifierTable`] with updated
    /// capacity, returning its `(PoolId, restore_at)` or `None` if the pool table is at capacity.
    fn ensure_safety_bubble_pool(
        &mut self,
        carrier: Entity,
        cap: Fixed,
        now: u32,
    ) -> Option<(PoolId, u32)> {
        if let Some(index) = self
            .neutral_items_rt
            .safety_bubbles
            .iter()
            .position(|entry| entry.entity == carrier)
        {
            let existing = self.neutral_items_rt.safety_bubbles[index];
            if self.modifiers.barrier_pool(existing.pool).is_some() {
                self.modifiers.set_barrier_pool_capacity(existing.pool, cap);
                return Some((existing.pool, existing.restore_at));
            }
            let pool = self.modifiers.create_standalone_barrier_pool(
                carrier,
                cap,
                BarrierKind::All,
                Inflictor::Item(SAFETY_BUBBLE),
            )?;
            self.neutral_items_rt.safety_bubbles[index].pool = pool;
            return Some((pool, existing.restore_at));
        }
        let pool = self.modifiers.create_standalone_barrier_pool(
            carrier,
            cap,
            BarrierKind::All,
            Inflictor::Item(SAFETY_BUBBLE),
        )?;
        self.neutral_items_rt
            .safety_bubbles
            .push(SafetyBubbleState {
                entity: carrier,
                pool,
                restore_at: now,
            });
        Some((pool, now))
    }

    fn remove_safety_bubble_pool(&mut self, entity: Entity) {
        let modifiers = &mut self.modifiers;
        self.neutral_items_rt.safety_bubbles.retain(|b| {
            if b.entity == entity {
                modifiers.remove_barrier_pool(b.pool);
                false
            } else {
                true
            }
        });
    }

    /// Synchronizes `entity`'s Safety Bubble standalone [`BarrierPool`](crate::game::BarrierPool)
    /// with its equipped neutral artifact before damage resolution or barrier shatter.
    pub fn sync_safety_bubble_pool(&mut self, entity: Entity) {
        let equipped = self
            .inventory
            .get(entity)
            .and_then(|bag| bag.neutral)
            .filter(|slot| slot.artifact.id == SAFETY_BUBBLE)
            .and_then(|_| item_def(SAFETY_BUBBLE));
        if let Some(def) = equipped {
            let cap = self.safety_bubble_capacity(entity, def);
            let _ = self.ensure_safety_bubble_pool(entity, cap, self.tick);
        } else if !self.neutral_items_rt.is_idle() {
            self.remove_safety_bubble_pool(entity);
        }
    }

    /// Resets Safety Bubble's recharge timer for any Safety Bubble pool met by a hostile hit,
    /// including a spent pool whose wearer took 0 health damage (e.g. under False Promise).
    pub fn reset_safety_bubble_timers(&mut self, drained: &[(PoolId, Fixed)]) {
        let Some(def) = item_def(SAFETY_BUBBLE) else {
            return;
        };
        let next = self.tick + def.value_ticks("restore_time").max(1);
        for &(pool, _) in drained {
            if let Some(entry) = self
                .neutral_items_rt
                .safety_bubbles
                .iter_mut()
                .find(|entry| entry.pool == pool)
            {
                entry.restore_at = next;
            }
        }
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
                    if let Some((pool_id, restore_at)) =
                        self.ensure_safety_bubble_pool(carrier, cap, now)
                        && self
                            .modifiers
                            .barrier_pool(pool_id)
                            .is_some_and(|pool| pool.remaining < cap)
                        && now >= restore_at
                    {
                        self.modifiers.refill_barrier_pool(pool_id, cap);
                    }
                }
            }
            let entities = &self.entities;
            let inv = &self.inventory;
            let modifiers = &mut self.modifiers;
            self.neutral_items_rt.safety_bubbles.retain(|b| {
                let keep = entities.contains(b.entity)
                    && inv
                        .get(b.entity)
                        .and_then(|g| g.neutral)
                        .is_some_and(|n| n.artifact.id == SAFETY_BUBBLE);
                if !keep {
                    modifiers.remove_barrier_pool(b.pool);
                }
                keep
            });
        }
        if !self.neutral_items_rt.cheese_barriers.is_empty()
            && let Some(def) = item_def(ItemId::ROYALE_WITH_CHEESE)
        {
            let cap = def.value_int("shield").max(0);
            let raw_per_second = i64::from(Fixed::from_int(def.value_int("regen").max(0)).raw);
            let mods = &mut self.modifiers;
            self.neutral_items_rt.cheese_barriers.retain(|&(e, at)| {
                let Some((remaining, fraction)) = mods.get_mut(e).and_then(|m| {
                    m.iter_mut().find_map(|h| match &mut h.kind {
                        ModifierKind::Barrier {
                            effect, remaining, ..
                        } if *effect == EffectId::ROYALE_WITH_CHEESE_SHIELD => {
                            Some((remaining, &mut h.damage_fraction))
                        }
                        _ => None,
                    })
                }) else {
                    return false;
                };
                if now >= at {
                    // Pay what this tick earns, carrying the fractional part from
                    // the start of the recharge. Thirty ticks pay the full rate.
                    let elapsed = i64::from(now - at);
                    let earned =
                        |ticks| raw_per_second * ticks / i64::from(rules::TICKS_PER_SECOND);
                    let step = Fixed {
                        raw: (earned(elapsed + 1) - earned(elapsed)) as i32,
                    };
                    let capacity = Modifier::damage_amount(*remaining, *fraction);
                    let restored = capacity.saturating_add(dotaoss_core::Damage::fixed(step));
                    (*remaining, *fraction) = Modifier::split_damage_amount(
                        restored.min(dotaoss_core::Damage::whole(cap)),
                    );
                }
                true
            });
        }
    }

    pub fn on_neutral_modifier_removed(
        &mut self,
        unit: Entity,
        removed: &Modifier,
        reason: RemovalReason,
    ) {
        if removed.effect_id() == EffectId::SPELLSLINGER_RESTORE
            && matches!(
                reason,
                RemovalReason::Dispelled | RemovalReason::Removed | RemovalReason::Death
            )
        {
            self.neutral_items_rt
                .spellslingers
                .retain(|s| s.entity != unit);
        }
    }

    fn sync_spellslinger_modifier(&mut self, entity: Entity, refresh_duration: Option<u32>) {
        let total: u32 = self
            .neutral_items_rt
            .spellslingers
            .iter()
            .filter(|s| s.entity == entity)
            .map(|s| s.remaining.max(0) as u32)
            .sum();
        if total == 0 {
            self.remove_effect(
                entity,
                RemovalReason::Expired,
                EffectId::SPELLSLINGER_RESTORE,
            );
            return;
        }
        if let Some(dur) = refresh_duration {
            self.put_modifier(
                entity,
                Modifier::new(
                    ModifierKind::Counter {
                        effect: EffectId::SPELLSLINGER_RESTORE,
                        count: total,
                    },
                    Some(entity),
                    Some(Inflictor::Item(SPELLSLINGER)),
                    Some(dur),
                ),
            );
            return;
        }
        let mut updated = false;
        if let Some(mods) = self.modifiers.get_mut_untracked(entity) {
            for held in mods.iter_mut() {
                if let ModifierKind::Counter {
                    effect: EffectId::SPELLSLINGER_RESTORE,
                    count,
                } = &mut held.kind
                    && *count != total
                {
                    *count = total;
                    updated = true;
                }
            }
        }
        if updated {
            self.modifiers.mark_changed(entity);
        }
    }

    fn tick_spellslingers(&mut self) {
        let mut touched = Vec::new();
        self.retain_item_records(
            |world| &mut world.neutral_items_rt.spellslingers,
            |world, s| {
                if !world.alive(s.entity) {
                    touched.push(s.entity);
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
                    touched.push(s.entity);
                }
                let keep = s.clock.running() && s.remaining > 0;
                if !keep {
                    touched.push(s.entity);
                }
                keep
            },
        );
        touched.sort_unstable();
        touched.dedup();
        for entity in touched {
            self.sync_spellslinger_modifier(entity, None);
        }
    }

    pub fn sync_pendulum_modifier_in(
        modifiers: &mut crate::game::ModifierTable,
        rt: &NeutralItemsState,
        entity: Entity,
    ) {
        let total_raw: i64 = rt
            .pendulums
            .iter()
            .filter(|p| p.entity == entity)
            .map(|p| i64::from(p.remaining.max(0)))
            .sum();
        let one = i64::from(Fixed::ONE.raw);
        let debt = if total_raw > 0 {
            ((total_raw + one / 2) / one).max(1) as u32
        } else {
            0
        };
        if debt == 0 {
            if let Some(idx) = modifiers.get(entity).and_then(|mods| {
                mods.iter()
                    .position(|held| held.effect_id() == EffectId::PROPHETS_PENDULUM_DEBT)
            }) {
                modifiers.remove_at(entity, idx);
            }
            return;
        }
        modifiers.put_raw(
            entity,
            Modifier::new(
                ModifierKind::Counter {
                    effect: EffectId::PROPHETS_PENDULUM_DEBT,
                    count: debt,
                },
                Some(entity),
                Some(Inflictor::Item(PROPHETS_PENDULUM)),
                None,
            ),
        );
    }

    fn tick_pendulums(&mut self) {
        let mut touched = Vec::new();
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
                    touched.push(p.entity);
                    return false;
                }
                if p.remaining > 0
                    && let Some(dmg) = p.clock.take_due(world.tick, p.per_pulse, &mut p.remaining)
                    && dmg > 0
                {
                    let mut hit = Hit::spell_damage(
                        p.source,
                        dotaoss_core::Credit::Item(PROPHETS_PENDULUM),
                        p.entity,
                        Fixed { raw: dmg },
                        DamageKind::Pure,
                    )
                    .unamplified()
                    .with_removal(true)
                    .with_spares(p.spares)
                    .with_effect(crate::game::HitEffect::PendulumRepayment);
                    hit.spell = false;
                    world.hits.push_back(hit);
                    touched.push(p.entity);
                }
                let keep = p.clock.running() && p.remaining > 0;
                if !keep {
                    touched.push(p.entity);
                }
                keep
            },
        );
        touched.sort_unstable();
        touched.dedup();
        for entity in touched {
            Self::sync_pendulum_modifier_in(&mut self.modifiers, &self.neutral_items_rt, entity);
        }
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
        if self.stats.get(source).is_some_and(|s| s.hides) {
            return false;
        }
        let (Some(at), Some(side)) = (self.pos(source), self.team.get(source).copied()) else {
            return false;
        };
        let damage = self.neutral_value(source, def, "damage");
        let reach = self.item_reach(source, def.value_int("range"));
        let count = def.value_int("max_targets").max(1) as usize;
        let slow = ModifierKind::stat_mod(
            EffectId::STORMCRAFTER_SLOW,
            Self::item_stat(EffectId::STORMCRAFTER_SLOW, def.id).delta,
            dotaoss_core::ModFlags::NONE,
        );
        let duration = def.value_ticks("slow_duration").max(1);
        let foes =
            self.area_targets(AreaQuery::enemies(side, at, reach, Pierce::NoBkb).seen_by(side));
        if !foes.is_empty() {
            self.tell_item_proc(def.id, source, None);
        }
        for &foe in foes.iter().take(count) {
            self.push_item_magic_hit(source, def.id, foe, damage);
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
        if !foes.is_empty() {
            self.tell_item_proc(def.id, source, None);
        }
        for &foe in foes.iter().take(count) {
            self.launch_neutral_missile(source, foe, def);
        }
    }

    fn land_rattlecage(&mut self, source: Entity, target: Entity, def: &ItemDef) {
        let kind = ModifierKind::stat_mod(
            EffectId::RATTLECAGE_SLOW,
            Self::item_stat(EffectId::RATTLECAGE_SLOW, def.id).delta,
            dotaoss_core::ModFlags::NONE,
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
            let strength = st.attributes.strength.max(Fixed::ZERO);
            let pct_str = self
                .neutral_value(carrier, def, "pct_str_damage_per_second")
                .max(0);
            let trample = strength.mul_ratio(
                pct_str * interval as i32,
                100 * rules::TICKS_PER_SECOND as i32,
            );
            if trample <= Fixed::ZERO {
                continue;
            }
            for foe in self.enemy_area_targets(carrier, at, Radius::aoe(radius), false) {
                self.hits.push_back(Hit::spell_damage(
                    Some(carrier),
                    dotaoss_core::Credit::Item(GIANTS_RING),
                    foe,
                    trample,
                    DamageKind::Magical,
                ));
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
            caster, team, at, ..
        } = drop;
        // The impact centers where the meteor came down.
        let at = self
            .pos(caster)
            .and_then(|from| self.land_neutral_relocation(caster, from, at))
            .unwrap_or(at);
        let impact_radius = self.item_reach_units(caster, def.value_int("impact_radius"));
        self.fell_trees_along(at, at, impact_radius, caster);
        let reach = rules::units(impact_radius);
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
            self.push_item_magic_hit(caster, FALLEN_SKY, unit, impact[index]);
            if !structure {
                self.put_item_modifier(caster, FALLEN_SKY, unit, ModifierKind::Stunned, stun_ticks);
            }
            let kind = ModifierKind::MeteorBurn {
                effect: EffectId::FALLEN_SKY_BURN,
                dps: burn[index],
                slow_pct: 0,
                building_pct: 100,
                since: self.tick,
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
    pub fn on_attack_landed_neutral(
        &mut self,
        attacker: Entity,
        victim: Entity,
        dealt: dotaoss_core::Damage,
        potency: dotaoss_core::ItemPotency,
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
    }

    /// The one attacked answers as the swing at it begins, not as the blow lands.
    pub fn on_attack_start_neutral(&mut self, attacker: Entity, victim: Entity) {
        if let Some(def) = self.equipped_neutral_artifact(victim).and_then(item_def)
            && def.neutral_passive == Some(NeutralPassive::Counterattack)
            && self.foes(attacker, victim)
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
        dealt: dotaoss_core::Damage,
    ) {
        let bonus = self.neutral_value(attacker, def, "bonus_damage");
        let splash_radius = def.value_int("splash_radius");
        let splash_pct = i64::from(def.value_int("splash_pct").max(0));
        self.spend_neutral_cooldown(attacker, GUNPOWDER_GAUNTLETS);
        let (by, with) = (Some(attacker), Some(Inflictor::Item(GUNPOWDER_GAUNTLETS)));
        let kind = DamageKind::Magical;
        // The struck takes the bonus as part of the attack, whatever the attacker's spell
        // amplification; the splash is a spell's (Dota 7.42a, build 7029: at 31 % its 18 are 23).
        let share_bp = self.outgoing_damage_amp_bp(by, kind);
        self.hits.push_back(Hit::attack_bonus(
            by,
            dotaoss_core::Credit::Item(GUNPOWDER_GAUNTLETS),
            victim,
            bonus,
            kind,
            share_bp,
        ));
        let share = |amount: i32| (i64::from(amount.max(0)) * splash_pct / 100) as i32;
        let attack_splash = dealt.ratio(splash_pct, 100).health();
        let magic_splash = share(bonus);
        if (attack_splash > Fixed::ZERO || magic_splash > 0)
            && let Some(at) = self.pos(victim)
        {
            for foe in self
                .enemy_area_targets(attacker, at, Radius::aoe(splash_radius), false)
                .into_iter()
                .filter(|&foe| foe != victim)
            {
                if attack_splash > Fixed::ZERO {
                    self.push_splash_fixed(
                        by,
                        foe,
                        attack_splash,
                        with,
                        crate::game::Category::Plain,
                    );
                }
                self.hits.push_back(Hit::spell_damage(
                    by,
                    dotaoss_core::Credit::Item(GUNPOWDER_GAUNTLETS),
                    foe,
                    magic_splash,
                    kind,
                ));
            }
        }
    }

    /// Witchbane's Subjugate (build 6997): each attack deals `damage` percent of the target's
    /// maximum mana as magic damage (Dormant Curio scales in basis points so 4% * 1.3 = 5.2%). It
    /// is part of the attack, which spell amplification leaves alone (build 7029).
    fn proc_witchbane(&mut self, attacker: Entity, victim: Entity, def: &ItemDef) {
        let bp = def
            .curio_value_bp("damage", self.neutral_potency_mult(attacker))
            .max(0);
        let max_mana = self
            .stats
            .get(victim)
            .map_or(Fixed::ZERO, |s| s.max_mana.max(Fixed::ZERO));
        let rider = dotaoss_core::Damage::fixed(max_mana)
            .ratio(i64::from(bp), i64::from(rules::NOMINAL_BP));
        if rider == dotaoss_core::Damage::ZERO {
            return;
        }
        let share_bp = self.outgoing_damage_amp_bp(Some(attacker), DamageKind::Magical);
        self.hits.push_back(Hit::attack_bonus(
            Some(attacker),
            dotaoss_core::Credit::Item(HEAVY_BLADE),
            victim,
            rider,
            DamageKind::Magical,
            share_bp,
        ));
    }

    /// The item strikes, not its bearer: only a Mute silences it, and a stunned or disarmed bearer
    /// counterattacks (Dota 7.42a, build 7029).
    fn proc_defiant_shell(&mut self, defender: Entity, attacker: Entity, def: &ItemDef) {
        if !self.alive(defender)
            || !self.alive(attacker)
            || self.muted(defender)
            || self.structure(attacker)
        {
            return;
        }
        if !self.neutral_ready(defender) || !self.in_reach(defender, attacker) {
            return;
        }
        let scale_bp = def
            .curio_value_bp("counter_damage", self.neutral_potency_mult(defender))
            .clamp(0, i32::from(u16::MAX)) as u16;
        if scale_bp == 0 {
            return;
        }
        let projectile_speed = self.stats.get(defender).and_then(|s| s.projectile_speed);
        self.spend_neutral_cooldown(defender, DEFIANT_SHELL);
        self.perform_instant_attack(crate::game::systems::strike::InstantAttackSpec {
            damage_scale_bp: scale_bp,
            projectile_speed,
            ..crate::game::systems::strike::InstantAttackSpec::with_procs(
                defender,
                attacker,
                dotaoss_core::Credit::Body,
            )
        });
    }

    fn proc_vile_phial(&mut self, attacker: Entity, victim: Entity, def: &ItemDef) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        let is_counter =
            |held: &Modifier| matches!(held.kind, ModifierKind::VilePhialCounter { .. });
        let previous = self
            .modifiers
            .get(victim)
            .and_then(|mods| mods.active().find(|held| is_counter(held)));
        let (stacks, previous_potency) = match previous.map(|held| held.kind) {
            Some(ModifierKind::VilePhialCounter {
                stacks,
                max_potency_bp,
            }) => (stacks, max_potency_bp),
            _ => (0, 0),
        };
        let stacks = stacks.saturating_add(1);
        let item_potency = self
            .illusion
            .get(attacker)
            .map_or(ItemPotency::FULL, |il| il.item_potency);
        let strike_potency_bp = (i64::from(self.neutral_potency_mult(attacker))
            * i64::from(item_potency.basis_points())
            / 100)
            .clamp(0, i64::from(u16::MAX)) as u16;
        let max_potency_bp = previous_potency.max(strike_potency_bp);
        if i32::from(stacks) >= def.value_int("required_hits").max(1) {
            self.remove_modifiers_where(victim, crate::game::RemovalReason::Consumed, is_counter);
            let cut_bp = (i64::from(def.value_int("heal_reduce") * 100) * i64::from(max_potency_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            let dps = def
                .curio_value(
                    "damage_per_second",
                    def.value_int("damage_per_second"),
                    self.neutral_potency_mult(attacker),
                )
                .max(1);
            self.put_neutral_dot(
                attacker,
                victim,
                def,
                dotaoss_core::Damage::whole(dps),
                cut_bp,
            );
        } else {
            self.put_modifier(
                victim,
                Modifier::new(
                    ModifierKind::VilePhialCounter {
                        stacks,
                        max_potency_bp,
                    },
                    Some(attacker),
                    Some(Inflictor::Item(VILE_PHIAL)),
                    Some(def.value_ticks("counter_duration").max(1)),
                ),
            );
        }
    }

    /// Serrated Shiv's chance is one of its effectiveness values (`apply_effectiveness`), so it
    /// moves with the attack's item potency.
    pub fn roll_serrated_shiv(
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
        let chance =
            self.apportion_item_proc_potency(attacker, potency)
                .odds(dotaoss_core::Odds::percent(
                    def.value_int("proc_chance") as u8
                ));
        if self.roll_attack_prd(attacker, victim, AttackPrd::Item(200), chance) {
            self.spend_neutral_cooldown(attacker, SERRATED_SHIV);
            true
        } else {
            false
        }
    }

    fn proc_mind_breaker(
        &mut self,
        attacker: Entity,
        victim: Entity,
        def: &ItemDef,
        potency: ItemPotency,
    ) {
        if !self.is_hero_or_creep_hero(victim) || self.is_spell_blocked(victim, false) {
            return;
        }
        let Some(duration) = def.value("duration").and_then(|values| values.first()) else {
            return;
        };
        let artifact_ms = duration.0 * (100 + self.curio_artifact_bonus_pct(attacker)) / 100;
        let dur = dotaoss_core::ticks_of_ms(potency.scale(artifact_ms)).max(1);
        self.spend_neutral_cooldown(attacker, MIND_BREAKER);
        let kind = ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        };
        self.put_item_modifier(attacker, MIND_BREAKER, victim, kind, dur);
        self.tell_item_proc(MIND_BREAKER, attacker, Some(victim));
    }

    #[inline(never)]
    pub fn on_damage_landed_neutral(&mut self, felt: &[Landed]) {
        for blow in felt {
            let lost_health = blow.health_lost > Fixed::ZERO;
            let enemy = self.enemy_damage(blow.source, blow.target);
            if !blow.removal
                && enemy
                && (lost_health
                    || blow.barrier_absorbed > dotaoss_core::Damage::ZERO
                    || blow.raw_amount > dotaoss_core::Damage::ZERO)
                && let Some(b) = self.neutral_items_rt.safety_bubble_mut(blow.target)
                && let Some(def) = item_def(SAFETY_BUBBLE)
            {
                b.restore_at = self.tick + def.value_ticks("restore_time").max(1);
            }
            if blow.removal || (!lost_health && blow.barrier_absorbed == dotaoss_core::Damage::ZERO)
            {
                continue;
            }
            let class = self.classify_damage_source(blow.source, blow.target);
            // An absorbed hostile player/Roshan hit still interrupts Savory Shield's idle recovery.
            if class.is_hostile_player_controlled_or_roshan()
                && let Some((_, at)) = self
                    .neutral_items_rt
                    .cheese_barriers
                    .iter_mut()
                    .find(|(e, _)| *e == blow.target)
                && let Some(def) = item_def(ItemId::ROYALE_WITH_CHEESE)
            {
                *at = self.tick + def.value_ticks("idle").max(1);
            }
            if lost_health && !blow.reflected {
                self.on_neutral_health_loss(blow, class);
            }
        }
    }

    fn on_neutral_health_loss(&mut self, blow: &Landed, class: DamageSourceClass) {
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
        // Rattlecage counts what its bearer takes from anyone, the bearer too.
        if self.equipped_neutral_artifact(blow.target) == Some(RATTLECAGE) {
            self.accum_rattlecage(blow.target, blow.health_lost);
        }
        // Conjurer's Catalyst: accumulate spell damage dealt by caster; blast every 150 dmg.
        if blow.spell
            && let Some(src) = blow.source
            && src != blow.target
            && self.equipped_neutral_artifact(src) == Some(CONJURERS_CATALYST)
        {
            let amount = self
                .illusion
                .get(blow.target)
                .map_or(blow.health_lost, |il| {
                    if il.taken_bp > 0 {
                        blow.health_lost.mul_ratio(rules::NOMINAL_BP, il.taken_bp)
                    } else {
                        blow.health_lost
                    }
                });
            self.accum_catalyst(src, blow.target, amount);
        }
    }

    /// A hit that brings the damage gathered to the threshold sets off one burst, however far past
    /// it, and the count starts over (Dota 7.42a, build 7029).
    fn accum_rattlecage(&mut self, victim: Entity, amount: Fixed) {
        let Some(def) = item_def(RATTLECAGE) else {
            return;
        };
        let reset_at = self.tick + def.value_ticks("damage_reset_interval").max(1);
        let entries = &mut self.neutral_items_rt.rattlecages;
        let gathered = DamageAccum::gather(entries, (victim, None), amount, reset_at);
        if gathered.accum >= DamageAccum::threshold(def) {
            gathered.accum = Fixed::ZERO;
            self.rattlecage_burst(victim, def);
        }
    }

    fn accum_catalyst(&mut self, caster: Entity, target: Entity, amount: Fixed) {
        let Some(def) = item_def(CONJURERS_CATALYST) else {
            return;
        };
        let reset_at = self.tick + def.value_ticks("duration").max(1);
        let threshold = DamageAccum::threshold(def);
        let entries = &mut self.neutral_items_rt.catalysts;
        let gathered = DamageAccum::gather(entries, (caster, Some(target)), amount, reset_at);
        if gathered.accum < threshold || self.tick < gathered.ready_at {
            return;
        }
        // One hit's work stays bounded, however far past the threshold it is.
        let blasts = (gathered.accum.raw / threshold.raw).min(64);
        gathered.accum.raw %= threshold.raw;
        gathered.ready_at = self.tick + def.value_ticks("cooldown").max(1);
        let Some(at) = self.pos(target) else {
            return;
        };
        let key = if self.is_real_hero(target) {
            "damage"
        } else {
            "damage_creep"
        };
        let damage = self.neutral_value(caster, def, key);
        if damage <= 0 {
            return;
        }
        let foes =
            self.enemy_area_targets(caster, at, Radius::aoe(def.value_int("damage_aoe")), false);
        if foes.iter().any(|&foe| foe != target) {
            self.tell_item_proc(CONJURERS_CATALYST, caster, Some(target));
        }
        for _ in 0..blasts {
            for &foe in &foes {
                if foe == target {
                    continue;
                }
                self.hits.push_back(
                    Hit::spell_damage(
                        Some(caster),
                        dotaoss_core::Credit::Item(CONJURERS_CATALYST),
                        foe,
                        damage,
                        DamageKind::Magical,
                    )
                    .with_reactive()
                    .with_pierces_immunity(true),
                );
            }
        }
    }

    /// An item use sets off the artifacts a spell does, but its mana restores nothing: Spellslinger
    /// counts the mana of abilities alone.
    pub fn on_item_mana_paid_neutral(&mut self, user: Entity, cost: i32, target: Target) {
        if self.equipped_neutral_artifact(user) != Some(SPELLSLINGER) {
            self.on_spell_cast_neutral_to(user, cost, self.unit_aimed_at(target));
        }
    }

    /// An ability cast sets off the artifacts with its mana cost. Spellslinger recovers none of what
    /// Blood Magic paid in health, while Dezun Bloodrite charges its share of the cost either way.
    pub fn on_cast_committed_neutral_to(
        &mut self,
        caster: Entity,
        cost: i32,
        paid_in_blood: bool,
        target: Option<Entity>,
    ) {
        let mana_spent =
            if paid_in_blood && self.equipped_neutral_artifact(caster) == Some(SPELLSLINGER) {
                0
            } else {
                cost
            };
        self.on_spell_cast_neutral_to(caster, mana_spent, target);
    }

    /// Runs cast-triggered artifacts when the ability fires, using its computed mana cost and
    /// what it was aimed at.
    fn on_spell_cast_neutral_to(
        &mut self,
        caster: Entity,
        mana_spent: i32,
        target: Option<Entity>,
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
                    self.sync_spellslinger_modifier(caster, Some(dur));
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
    fn grant_balmhook_buff(&mut self, carrier: Entity, target: Option<Entity>) {
        let Some(friend) = target.filter(|&unit| {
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
    #[inline(never)]
    pub fn on_hero_death_neutral(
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
            if (assists & (1u16 << slot.index())) != 0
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
        } else {
            self.sync_red_ledger_modifiers(hero);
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
    /// hit pipeline (`HitCx::health_damage`) asks the same.
    fn enemy_damage(&self, source: Option<Entity>, target: Entity) -> bool {
        source.is_none_or(|source| self.team.get(source) != self.team.get(target))
    }

    /// What a carrier of Prophet's Pendulum takes now of the damage it is due: the rest comes off
    /// it over the seconds after.
    pub fn delay_with_pendulum(
        rt: &mut NeutralItemsState,
        def: &ItemDef,
        potency: i32,
        blow: &Hit,
        due: dotaoss_core::Damage,
        spared: bool,
        tick: u32,
    ) -> dotaoss_core::Damage {
        let delay_pct = def
            .curio_value("delay_pct", def.value_int("delay_pct"), potency)
            .clamp(0, 99);
        let delayed = due.percent(delay_pct).health();
        if delayed <= Fixed::ZERO {
            return due;
        }
        let clock = PulseClock::new(
            tick,
            def.value_ticks("delay_time").max(1),
            def.value_ticks("damage_interval").max(1),
        );
        // A carrier at its cap takes the whole hit now: no debt is ever dropped.
        let booked = rt.book_pendulum(PendulumPool {
            entity: blow.target,
            source: blow.source,
            remaining: delayed.raw,
            per_pulse: (delayed.raw / i32::from(clock.pulses_left)).max(1),
            spares: spared,
            clock,
        });
        if booked {
            due.subtract(dotaoss_core::Damage::fixed(delayed))
        } else {
            due
        }
    }
}

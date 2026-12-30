//! Passive item events corroborated by Source 2 impact cues and replicated state.

use std::sync::LazyLock;

use dotadem::Handle;
use dotadem::kinds::particle_messages;
use dotadem::message::particles::ParticleManager;
use dotadem::message::sound::SoundEventStart;
use dotaoss_core::{NeutralAbility, Spell, Strike, item_def, rules, segment_distance_below};
use dotaoss_proto::limits::MAX_EVENTS_PER_BATCH;
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EntityId, EventKind, Fixed, Inflictor, ItemId, UnitKind,
    UnitView, Vec2, WorldView,
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::BROADCAST_TICKS;
use crate::fields::source2_to_vec2;
use crate::modifiers::LiveModifier;

static SPELL_BLOCK_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items_fx/immunity_sphere.vpcf"));
static SPELL_BLOCK_SOUND: LazyLock<u32> =
    LazyLock::new(|| dotadem::name_hash::soundevent_hash("DOTA_Item.LinkensSphere.Activate"));
static ITEM_CRITICAL_SOUND: LazyLock<u32> =
    LazyLock::new(|| dotadem::name_hash::soundevent_hash("DOTA_Item.Daedelus.Crit"));
static ITEM_CHAIN_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items_fx/chain_lightning.vpcf"));
static LOTUS_REFLECT_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items3_fx/lotus_orb_reflect.vpcf"));
static LOTUS_REFLECT_SOUND: LazyLock<u32> =
    LazyLock::new(|| dotadem::name_hash::soundevent_hash("Item.LotusOrb.Activate"));
static CONJURERS_CATALYST: LazyLock<Option<ItemId>> =
    LazyLock::new(|| dotaoss_core::item_by_key("item_conjurers_catalyst"));

const MAX_RECENT_DAMAGE_TAKEN: usize = 1_024;

fn mjollnir_chain_window_ticks() -> u32 {
    let bounce_ticks = item_def(ItemId::MJOLLNIR)
        .and_then(|def| {
            def.carried.strikes.iter().find_map(|strike| match *strike {
                Strike::Chain {
                    strikes, delay_ms, ..
                } => {
                    let total_ms =
                        u32::from(strikes).saturating_mul(u32::try_from(delay_ms).unwrap_or(0));
                    Some(
                        total_ms
                            .saturating_mul(rules::TICKS_PER_SECOND)
                            .div_ceil(1_000),
                    )
                }
                _ => None,
            })
        })
        .unwrap_or(90);
    bounce_ticks.saturating_add(BROADCAST_TICKS)
}

struct ChainLink {
    index: u32,
    carrier: Handle,
    carrier_position: Vec2,
    origin: Option<Vec2>,
    target: Option<Handle>,
}

impl ChainLink {
    fn update(&mut self, kind: i32, message: &ParticleManager<'_>) {
        if kind == particle_messages::UPDATE_TRANSFORM
            && let Ok(Some(update)) = message.update_particle_transform()
            && update.control_point == Some(0)
            && let Ok(Some(position)) = update.position()
            && let (Some(x), Some(y)) = (position.x, position.y)
            && x.is_finite()
            && y.is_finite()
        {
            self.origin = Some(source2_to_vec2(f64::from(x), f64::from(y)));
        } else if kind == particle_messages::UPDATE_ENT
            && let Ok(Some(update)) = message.update_particle_ent()
            && update.control_point == Some(1)
        {
            self.target = update
                .entity_handle
                .map(Handle::from_raw)
                .filter(|h| h.is_valid());
        }
    }

    fn proc_event(
        self,
        view: &WorldView,
        sample_ticks: u32,
        resolve: &impl Fn(Handle) -> Option<EntityId>,
        events: &[EventKind],
    ) -> Option<EventKind> {
        let origin = self.origin?;
        let carrier = resolve(self.carrier)?;
        let body = view.unit(carrier)?;
        if !origin_at_carrier(origin, self.carrier_position, body, sample_ticks, events) {
            return None;
        }
        let mut chain_items = body
            .items
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|item| item.mute_left().is_zero())
            .map(|item| item.id)
            .filter(|&id| {
                item_def(id).is_some_and(|def| {
                    def.carried
                        .strikes
                        .iter()
                        .any(|strike| matches!(strike, Strike::Chain { .. }))
                })
            });
        let item = chain_items.next()?;
        chain_items.all(|id| id == item).then(|| EventKind::Proc {
            inflictor: Inflictor::Item(item),
            carrier: Some(carrier),
            target: self.target.and_then(resolve),
        })
    }
}

fn origin_at_carrier(
    origin: Vec2,
    before: Vec2,
    after: &UnitView,
    sample_ticks: u32,
    events: &[EventKind],
) -> bool {
    // Later links start at the previous impact. The first follows the carrier, who can
    // move between the sampled positions on either side of the particle message.
    let tolerance = Fixed::from_ratio(1, 16);
    if before.within(origin, tolerance) || after.pos.within(origin, tolerance) {
        return true;
    }
    // Relocation skips the positions between its endpoints. The replay's jump detector
    // distinguishes those from the movement sampled on either side of a particle update.
    let relocated = events.iter().any(|event| {
        matches!(event, EventKind::PositionDiscontinuity { entity, .. } if *entity == after.id)
    });
    let tolerance_raw = i64::from(tolerance.raw);
    !relocated
        && (1..=BROADCAST_TICKS).contains(&sample_ticks)
        && segment_distance_below(origin, before, after.pos, tolerance_raw * tolerance_raw)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct SphereState {
    ready: usize,
    cooling: usize,
    transferred: bool,
}

impl SphereState {
    fn read(unit: &UnitView) -> Self {
        let mut state = Self {
            transferred: unit
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::SPHERE_TARGET),
            ..Self::default()
        };
        if !unit.is_illusion && matches!(unit.kind, UnitKind::Hero | UnitKind::CreepHero) {
            for item in unit
                .items
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .flatten()
                .filter(|item| item.id == ItemId::LINKENS_SPHERE)
            {
                if !item.cooldown_left().is_zero() {
                    state.cooling += 1;
                } else if item.mute_left().is_zero() {
                    state.ready += 1;
                }
            }
        }
        state
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MagicBlockItemState {
    id: ItemId,
    ready: u8,
    cooling: u8,
    count: u8,
    min_charges: Option<u8>,
}

impl MagicBlockItemState {
    const fn empty(id: ItemId) -> Self {
        Self {
            id,
            ready: 0,
            cooling: 0,
            count: 0,
            min_charges: None,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
struct MagicBlockState {
    inventory: Vec<MagicBlockItemState>,
    neutral: Option<(ItemId, bool)>,
}

impl MagicBlockState {
    fn read(unit: &UnitView) -> Self {
        if unit.is_illusion {
            return Self::default();
        }
        let mut inventory: Vec<MagicBlockItemState> = Vec::new();
        for item in unit
            .items
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|item| {
                item.mute_left().is_zero()
                    && item_def(item.id).is_some_and(|def| def.magic_block.is_some())
            })
        {
            let entry = if let Some(existing) = inventory.iter_mut().find(|e| e.id == item.id) {
                existing
            } else {
                inventory.push(MagicBlockItemState::empty(item.id));
                inventory.last_mut().expect("pushed entry")
            };
            entry.count = entry.count.saturating_add(1);
            if item.cooldown_left().is_zero() {
                entry.ready = entry.ready.saturating_add(1);
            } else {
                entry.cooling = entry.cooling.saturating_add(1);
            }
            if let Some(ch) = item.charges {
                entry.min_charges = Some(entry.min_charges.map_or(ch, |cur| cur.min(ch)));
            }
        }
        let neutral = unit.neutral.and_then(|n| {
            let id = n.artifact?;
            item_def(id)?.magic_block?;
            Some((id, n.cooldown_left().is_zero()))
        });
        Self { inventory, neutral }
    }

    fn is_empty(&self) -> bool {
        self.inventory.is_empty() && self.neutral.is_none()
    }
}

#[derive(Default)]
pub(super) struct ItemProcs {
    blocks: Vec<BlockCue>,
    spheres: FxHashMap<EntityId, SphereState>,
    lotus_reflects: Vec<LotusCue>,
    lotus_pending_halves: Vec<PendingLotusHalf>,
    lotus_shells: FxHashSet<EntityId>,
    magic_blocks: FxHashMap<EntityId, MagicBlockState>,
    mjollnir_chains: FxHashMap<EntityId, u32>,
    recent_damage_taken: FxHashMap<(EntityId, EntityId), u32>,
    chains: Vec<ChainLink>,
    modifiers: Vec<(EffectId, LiveModifier)>,
    critical_cues: Vec<CriticalCue>,
    critical_hits: Vec<CriticalHit>,
}

struct BlockCue {
    carrier: Handle,
    particle: Option<u32>,
    sound: Option<i32>,
    observed_at: Option<u32>,
}

struct LotusCue {
    carrier: Handle,
    particle: Option<u32>,
    sound: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LotusHalf {
    NeedSound,
    NeedParticle,
}

struct PendingLotusHalf {
    carrier: Handle,
    waiting_for: LotusHalf,
    observed_at: u32,
}

struct CriticalCue {
    guid: i32,
    target: Option<Handle>,
    observed_at: Option<u32>,
}

struct CriticalHit {
    carrier: EntityId,
    target: EntityId,
    item: ItemId,
    tick: u32,
    event: usize,
    marked_critical: bool,
}

impl ItemProcs {
    pub(super) fn observe(
        &mut self,
        message: &ParticleManager<'_>,
        position: impl Fn(Handle) -> Option<Vec2>,
    ) {
        let (Some(index), Some(kind)) = (message.index, message.event_type) else {
            return;
        };
        if kind.0 != particle_messages::CREATE {
            if let Some(chain) = self.chains.iter_mut().find(|chain| chain.index == index) {
                chain.update(kind.0, message);
            }
            return;
        }
        self.chains.retain(|chain| chain.index != index);
        let Ok(Some(create)) = message.create_particle() else {
            return;
        };
        if create.particle_name_index == Some(*SPELL_BLOCK_PARTICLE)
            && let Some(carrier) = create.entity_handle.map(Handle::from_raw)
            && carrier.is_valid()
        {
            self.note_block(carrier, Some(index), None);
        }
        if create.particle_name_index == Some(*LOTUS_REFLECT_PARTICLE)
            && let Some(carrier) = create
                .entity_handle
                .or(create.entity_handle_for_modifiers)
                .map(Handle::from_raw)
            && carrier.is_valid()
        {
            self.note_lotus_reflect(carrier, Some(index), None);
        }
        if create.particle_name_index == Some(*ITEM_CHAIN_PARTICLE)
            && self.chains.len() < MAX_EVENTS_PER_BATCH
            && let Some(carrier) = create.entity_handle_for_modifiers.map(Handle::from_raw)
            && carrier.is_valid()
            && let Some(carrier_position) = position(carrier)
        {
            self.chains.push(ChainLink {
                index,
                carrier,
                carrier_position,
                origin: None,
                target: None,
            });
        }
    }

    pub(super) fn observe_sound(
        &mut self,
        message: &SoundEventStart<'_>,
        handle: impl Fn(u32) -> Option<Handle>,
    ) {
        let Some(hash) = message.soundevent_hash else {
            return;
        };
        if hash != *SPELL_BLOCK_SOUND
            && hash != *ITEM_CRITICAL_SOUND
            && hash != *LOTUS_REFLECT_SOUND
        {
            return;
        }
        let Some((unit, guid)) = message
            .source_entity_index
            .and_then(|index| u32::try_from(index).ok())
            .and_then(handle)
            .zip(message.soundevent_guid)
        else {
            return;
        };
        if hash == *SPELL_BLOCK_SOUND {
            self.note_block(unit, None, Some(guid));
        } else if hash == *LOTUS_REFLECT_SOUND {
            self.note_lotus_reflect(unit, None, Some(guid));
        } else if self.critical_cues.len() < MAX_EVENTS_PER_BATCH
            && !self.critical_cues.iter().any(|cue| cue.guid == guid)
        {
            // The sound is attached to the struck body, even for a ranged hit.
            self.critical_cues.push(CriticalCue {
                guid,
                target: Some(unit),
                observed_at: None,
            });
        }
    }

    pub(super) fn observe_modifier(&mut self, effect: EffectId, modifier: LiveModifier) {
        if matches!(
            effect,
            EffectId::BASHED
                | EffectId::AEON_DISK_BUFF
                | EffectId::STARFORGE_FROSTFIRE_BURN
                | EffectId::STORMCRAFTER_SLOW
        ) && self.modifiers.len() < MAX_EVENTS_PER_BATCH
        {
            self.modifiers.push((effect, modifier));
        }
    }

    fn note_block(&mut self, carrier: Handle, particle: Option<u32>, sound: Option<i32>) {
        if self.blocks.iter().any(|cue| {
            cue.carrier == carrier
                && ((particle.is_some() && cue.particle == particle)
                    || (sound.is_some() && cue.sound == sound))
        }) {
            return;
        }
        if let Some(cue) = self.blocks.iter_mut().find(|cue| {
            cue.carrier == carrier
                && ((particle.is_some() && cue.particle.is_none())
                    || (sound.is_some() && cue.sound.is_none()))
        }) {
            cue.particle = cue.particle.or(particle);
            cue.sound = cue.sound.or(sound);
        } else if self.blocks.len() < MAX_EVENTS_PER_BATCH {
            self.blocks.push(BlockCue {
                carrier,
                particle,
                sound,
                observed_at: None,
            });
        }
    }

    fn note_lotus_reflect(&mut self, carrier: Handle, particle: Option<u32>, sound: Option<i32>) {
        if self.lotus_reflects.iter().any(|cue| {
            cue.carrier == carrier
                && ((particle.is_some() && cue.particle == particle)
                    || (sound.is_some() && cue.sound == sound))
        }) {
            return;
        }
        if let Some(cue) = self.lotus_reflects.iter_mut().find(|cue| {
            cue.carrier == carrier
                && ((particle.is_some() && cue.particle.is_none())
                    || (sound.is_some() && cue.sound.is_none()))
        }) {
            cue.particle = cue.particle.or(particle);
            cue.sound = cue.sound.or(sound);
        } else if self.lotus_reflects.len() < MAX_EVENTS_PER_BATCH {
            self.lotus_reflects.push(LotusCue {
                carrier,
                particle,
                sound,
            });
        }
    }

    pub(super) fn clear_pending(&mut self) {
        self.blocks.clear();
        self.lotus_reflects.clear();
        self.lotus_pending_halves.clear();
        self.chains.clear();
        self.modifiers.clear();
        self.critical_cues.clear();
        self.critical_hits.clear();
        self.mjollnir_chains.clear();
        self.recent_damage_taken.clear();
    }

    pub(super) fn project(
        &mut self,
        view: &WorldView,
        sample_ticks: u32,
        resolve: impl Fn(Handle) -> Option<EntityId>,
        mut resolve_item: impl FnMut(Handle) -> Option<ItemId>,
        events: &mut Vec<EventKind>,
    ) {
        let prior_len = events.len();
        let tick = view.tick.index();
        self.project_linkens_blocks(view, &resolve, events);
        self.project_lotus_reflects(view, prior_len, &resolve, events);
        let chain_window = mjollnir_chain_window_ticks();
        self.mjollnir_chains
            .retain(|_, started| tick.saturating_sub(*started) <= chain_window);
        for chain in self.chains.drain(..) {
            if let Some(event) = chain.proc_event(view, sample_ticks, &resolve, events) {
                if let EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::MJOLLNIR),
                    carrier: Some(carrier),
                    ..
                } = event
                {
                    self.mjollnir_chains.insert(carrier, tick);
                }
                events.push(event);
            }
        }
        let mut stormcrafter_emitted = FxHashSet::default();
        let modifiers = std::mem::take(&mut self.modifiers);
        let active_item_uses = collect_active_item_uses(&modifiers, &events[..prior_len]);
        for (effect, modifier) in modifiers {
            if let Some(event) = modifier_proc(
                effect,
                modifier,
                view,
                &active_item_uses,
                &resolve,
                &mut resolve_item,
            ) {
                if let EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::STORMCRAFTER),
                    carrier: Some(carrier),
                    ..
                } = event
                    && !stormcrafter_emitted.insert(carrier)
                {
                    continue;
                }
                events.push(event);
            }
        }
        self.project_combat_log_procs(view, prior_len, events);
        self.project_magic_blocks(view, prior_len, events);
    }

    fn project_linkens_blocks(
        &mut self,
        view: &WorldView,
        resolve: &impl Fn(Handle) -> Option<EntityId>,
        events: &mut Vec<EventKind>,
    ) {
        let spheres = &mut self.spheres;
        let tick = view.tick.index();
        self.blocks.retain_mut(|cue| {
            let observed_at = *cue.observed_at.get_or_insert(tick);
            if tick.saturating_sub(observed_at) > BROADCAST_TICKS {
                return false;
            }
            let Some(carrier) = resolve(cue.carrier) else {
                return false;
            };
            let Some(before) = spheres.get_mut(&carrier) else {
                return false;
            };
            let Some(unit) = view.unit(carrier) else {
                return false;
            };
            let after = SphereState::read(unit);
            // The cue identifies a block. The spent shield distinguishes Linken's from
            // other blocks that use the same particle or sound.
            if before.transferred && !after.transferred {
                before.transferred = false;
            } else if before.ready > after.ready
                && before.cooling < after.cooling
                && !events.iter().any(|event| {
                    matches!(event, EventKind::ItemUsed {
                        caster: Some(caster),
                        item: ItemId::LINKENS_SPHERE,
                        ..
                    } if *caster == carrier)
                })
            {
                before.ready -= 1;
                before.cooling += 1;
            } else {
                // The cue can precede the replicated removal or cooldown by one broadcast.
                return (before.transferred && after.transferred)
                    || (before.ready > 0 && after.ready > 0);
            }
            events.push(EventKind::Proc {
                inflictor: Inflictor::Item(ItemId::LINKENS_SPHERE),
                carrier: Some(carrier),
                target: None,
            });
            false
        });
        self.spheres.clear();
        self.spheres.extend(view.units.iter().filter_map(|unit| {
            let sphere = SphereState::read(unit);
            (sphere != SphereState::default()).then_some((unit.id, sphere))
        }));
    }

    fn project_lotus_reflects(
        &mut self,
        view: &WorldView,
        prior_len: usize,
        resolve: &impl Fn(Handle) -> Option<EntityId>,
        events: &mut Vec<EventKind>,
    ) {
        let tick = view.tick.index();
        let prior = &events[..prior_len];
        self.lotus_pending_halves
            .retain(|pending| tick.saturating_sub(pending.observed_at) <= BROADCAST_TICKS);
        let mut emitted = Vec::new();
        // Lotus Orb Echo Shell and Mirror Shield emit the same reflection particle and sound in
        // Source 2. Requiring `EffectId::LOTUS_ORB_ACTIVE` excludes Mirror Shield alone; if both
        // are active on the same wearer simultaneously, cues cannot distinguish them and reflection
        // is attributed to Lotus Orb.
        for mut cue in self.lotus_reflects.drain(..) {
            if cue.particle.is_some()
                && let Some(pos) = self.lotus_pending_halves.iter().position(|pending| {
                    pending.carrier == cue.carrier && pending.waiting_for == LotusHalf::NeedParticle
                })
            {
                self.lotus_pending_halves.remove(pos);
                cue.particle = None;
            }
            if cue.sound.is_some()
                && let Some(pos) = self.lotus_pending_halves.iter().position(|pending| {
                    pending.carrier == cue.carrier && pending.waiting_for == LotusHalf::NeedSound
                })
            {
                self.lotus_pending_halves.remove(pos);
                cue.sound = None;
            }
            if cue.particle.is_none() && cue.sound.is_none() {
                continue;
            }
            let Some(carrier) = resolve(cue.carrier) else {
                continue;
            };
            let Some(unit) = view.unit(carrier) else {
                continue;
            };
            if !has_lotus_shell(unit) && !self.lotus_shells.contains(&carrier) {
                continue;
            }
            let target = hostile_targeted_caster_on(view, prior, carrier);
            emitted.push(EventKind::Proc {
                inflictor: Inflictor::Item(ItemId::LOTUS_ORB),
                carrier: Some(carrier),
                target,
            });
            if cue.particle.is_some() != cue.sound.is_some()
                && self.lotus_pending_halves.len() < MAX_EVENTS_PER_BATCH
            {
                self.lotus_pending_halves.push(PendingLotusHalf {
                    carrier: cue.carrier,
                    waiting_for: if cue.particle.is_some() {
                        LotusHalf::NeedSound
                    } else {
                        LotusHalf::NeedParticle
                    },
                    observed_at: tick,
                });
            }
        }
        events.extend(emitted);
        self.lotus_shells.clear();
        self.lotus_shells.extend(
            view.units
                .iter()
                .filter(|unit| has_lotus_shell(unit))
                .map(|unit| unit.id),
        );
    }

    fn project_combat_log_procs(
        &mut self,
        view: &WorldView,
        prior_len: usize,
        events: &mut Vec<EventKind>,
    ) {
        let tick = view.tick.index();
        self.recent_damage_taken
            .retain(|_, hit_tick| tick.saturating_sub(*hit_tick) <= BROADCAST_TICKS);
        for event in &events[..prior_len] {
            if let EventKind::Damaged {
                source: Some(attacker),
                target: victim,
                amount,
                removal: false,
                ..
            } = *event
                && amount > 0
                && attacker != victim
                && (self.recent_damage_taken.len() < MAX_RECENT_DAMAGE_TAKEN
                    || self.recent_damage_taken.contains_key(&(victim, attacker)))
            {
                self.recent_damage_taken.insert((victim, attacker), tick);
            }
        }
        let catalyst = *CONJURERS_CATALYST;
        let mut catalyst_seen = FxHashSet::default();
        let mut static_charges: Vec<(EntityId, EntityId, bool)> = Vec::new();
        let mut emitted = Vec::new();
        for event in &events[..prior_len] {
            let EventKind::Damaged {
                source: Some(source),
                target,
                kind: DamageKind::Magical,
                inflictor: Some(Inflictor::Item(item)),
                removal: false,
                amount,
                ..
            } = *event
            else {
                continue;
            };
            if Some(item) == catalyst
                && !view.unit(source).is_some_and(|u| u.is_illusion)
                && catalyst_seen.insert((source, target))
            {
                emitted.push(EventKind::Proc {
                    inflictor: Inflictor::Item(item),
                    carrier: Some(source),
                    target: Some(target),
                });
            } else if item == ItemId::MJOLLNIR
                && let Some(holder) = match static_charge_size(view, target, amount) {
                    Some(true) => {
                        static_charge_wearer(view, source, target, &self.recent_damage_taken)
                    }
                    Some(false) => None,
                    None if self.mjollnir_chains.contains_key(&source) => None,
                    None => static_charge_holder(view, source, target, &self.recent_damage_taken),
                }
            {
                let hit_wearer = self.recent_damage_taken.contains_key(&(holder, target));
                if let Some(entry) = static_charges.iter_mut().find(|(h, ..)| *h == holder) {
                    if !entry.2 && hit_wearer {
                        entry.1 = target;
                        entry.2 = true;
                    }
                } else {
                    static_charges.push((holder, target, hit_wearer));
                }
            }
        }
        for (holder, target, _) in static_charges {
            emitted.push(EventKind::Proc {
                inflictor: Inflictor::Item(ItemId::MJOLLNIR),
                carrier: Some(holder),
                target: Some(target),
            });
        }
        events.extend(emitted);
    }

    fn project_magic_blocks(
        &mut self,
        view: &WorldView,
        prior_len: usize,
        events: &mut Vec<EventKind>,
    ) {
        let mut emitted = Vec::new();
        if !self.magic_blocks.is_empty() {
            for unit in &view.units {
                let Some(before) = self.magic_blocks.get(&unit.id) else {
                    continue;
                };
                let after = MagicBlockState::read(unit);
                let (saw_magic, attacker) = magic_damage_info(&events[..prior_len], unit.id);
                for prev in &before.inventory {
                    let cur = after
                        .inventory
                        .iter()
                        .find(|e| e.id == prev.id)
                        .copied()
                        .unwrap_or_else(|| MagicBlockItemState::empty(prev.id));
                    let cooled = prev.ready > cur.ready && cur.cooling > prev.cooling;
                    let spent_last = prev.ready > 0
                        && prev.min_charges == Some(1)
                        && cur.count < prev.count
                        && saw_magic;
                    if cooled || spent_last {
                        emitted.push(EventKind::Proc {
                            inflictor: Inflictor::Item(prev.id),
                            carrier: Some(unit.id),
                            target: attacker,
                        });
                    }
                }
                if let Some((id, true)) = before.neutral
                    && after.neutral == Some((id, false))
                {
                    emitted.push(EventKind::Proc {
                        inflictor: Inflictor::Item(id),
                        carrier: Some(unit.id),
                        target: attacker,
                    });
                }
            }
        }
        events.extend(emitted);
        self.magic_blocks.clear();
        self.magic_blocks
            .extend(view.units.iter().filter_map(|unit| {
                let state = MagicBlockState::read(unit);
                (!state.is_empty()).then_some((unit.id, state))
            }));
    }

    pub(super) fn project_criticals(
        &mut self,
        view: &WorldView,
        resolve: impl Fn(Handle) -> Option<EntityId>,
        attack_events: &[usize],
        events: &mut Vec<EventKind>,
    ) {
        let view_tick = view.tick.index();
        let recent = |tick| view_tick.saturating_sub(tick) <= BROADCAST_TICKS;
        self.critical_hits.retain(|hit| recent(hit.tick));
        let mut direct_procs = Vec::new();
        for &event in attack_events {
            let EventKind::Damaged {
                source: Some(carrier),
                target,
                kind: DamageKind::Physical,
                critical,
                removal: false,
                ..
            } = events[event]
            else {
                continue;
            };
            let Some(carrier_unit) = view.unit(carrier) else {
                continue;
            };
            let Some(item) = carried_critical_item(carrier_unit) else {
                continue;
            };
            if item == ItemId::DAEDALUS {
                if self.critical_hits.len() < MAX_EVENTS_PER_BATCH {
                    self.critical_hits.push(CriticalHit {
                        carrier,
                        target,
                        item,
                        tick: view_tick,
                        event,
                        marked_critical: critical,
                    });
                }
            } else if item == ItemId::CRYSTALYS
                && critical
                && !has_non_item_physical_crit(carrier_unit)
            {
                direct_procs.push(EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::CRYSTALYS),
                    carrier: Some(carrier),
                    target: Some(target),
                });
            }
        }
        events.extend(direct_procs);
        self.critical_cues.retain_mut(|cue| {
            if !recent(*cue.observed_at.get_or_insert(view_tick)) {
                return false;
            }
            let Some(target) = cue.target.and_then(&resolve) else {
                return true;
            };
            let hits = self
                .critical_hits
                .iter()
                .enumerate()
                .filter(|(_, hit)| hit.target == target);
            // The combat log omits critical markers on some struck bodies. Only use
            // the sound in that case when it identifies one possible attack.
            let marked = hits.clone().any(|(_, hit)| hit.marked_critical);
            let mut hits = hits.filter(|(_, hit)| !marked || hit.marked_critical);
            let Some((index, _)) = hits.next() else {
                return true;
            };
            if hits.next().is_none() {
                let hit = self.critical_hits.remove(index);
                if hit.tick == view_tick
                    && let EventKind::Damaged { critical, .. } = &mut events[hit.event]
                {
                    *critical = true;
                }
                events.push(EventKind::Proc {
                    inflictor: Inflictor::Item(hit.item),
                    carrier: Some(hit.carrier),
                    target: Some(target),
                });
            }
            // Remember the GUID through the matching window, including a re-sent sound.
            cue.target = None;
            true
        });
    }
}

fn has_lotus_shell(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| effect.id == EffectId::LOTUS_ORB_ACTIVE)
}

fn unit_targeted_cast(event: &EventKind) -> Option<(EntityId, EntityId)> {
    match *event {
        EventKind::AbilityCast {
            caster,
            target: Some(ref target),
            ..
        } => Some((caster, **target)),
        EventKind::ItemUsed {
            caster: Some(caster),
            target: Some(target),
            ..
        } => Some((caster, target)),
        _ => None,
    }
}

fn hostile_targeted_caster_on(
    view: &WorldView,
    events: &[EventKind],
    carrier: EntityId,
) -> Option<EntityId> {
    let carrier_team = view.unit(carrier)?.team;
    let mut found: Option<EntityId> = None;
    for event in events {
        let Some((caster, target)) = unit_targeted_cast(event) else {
            continue;
        };
        if target != carrier {
            continue;
        }
        if view.unit(caster).is_some_and(|u| u.team == carrier_team) {
            continue;
        }
        match found {
            None => found = Some(caster),
            Some(prev) if prev != caster => return None,
            Some(_) => {}
        }
    }
    found
}

fn collect_active_item_uses(
    modifiers: &[(EffectId, LiveModifier)],
    prior_events: &[EventKind],
) -> FxHashSet<(EntityId, ItemId, Option<EntityId>)> {
    let mut uses = FxHashSet::default();
    if !modifiers
        .iter()
        .any(|&(effect, _)| effect == EffectId::BASHED)
    {
        return uses;
    }
    for event in prior_events {
        if let EventKind::ItemUsed {
            caster: Some(caster),
            item,
            target,
            ..
        } = *event
        {
            uses.insert((caster, item, target));
        }
    }
    uses
}

fn modifier_proc(
    effect: EffectId,
    modifier: LiveModifier,
    view: &WorldView,
    active_item_uses: &FxHashSet<(EntityId, ItemId, Option<EntityId>)>,
    resolve: &impl Fn(Handle) -> Option<EntityId>,
    resolve_item: &mut impl FnMut(Handle) -> Option<ItemId>,
) -> Option<EventKind> {
    let item = resolve_item(Handle::from_raw(modifier.ability_handle?))?;
    let target = resolve(Handle::from_raw(modifier.parent_handle))?;
    let (carrier, target) = match effect {
        EffectId::BASHED
            if item_def(item)?.carried.strikes.iter().any(|strike| {
                matches!(
                    strike,
                    Strike::Bash {
                        effect: EffectId::BASHED,
                        ..
                    }
                )
            }) =>
        {
            let carrier = resolve(Handle::from_raw(modifier.caster_handle?))?;
            // Active Abyssal Blade (Overwhelm) also applies modifier_bashed on the cast tick.
            if active_item_uses.contains(&(carrier, item, Some(target)))
                || active_item_uses.contains(&(carrier, item, None))
            {
                return None;
            }
            (carrier, Some(target))
        }
        EffectId::AEON_DISK_BUFF if item == ItemId::AEON_DISK => (target, None),
        EffectId::STARFORGE_FROSTFIRE_BURN if item == ItemId::STARFORGE => {
            let carrier = resolve(Handle::from_raw(modifier.caster_handle?))?;
            if view.unit(carrier).is_some_and(|u| u.is_illusion) {
                return None;
            }
            (carrier, Some(target))
        }
        EffectId::STORMCRAFTER_SLOW if item == ItemId::STORMCRAFTER => {
            let carrier = resolve(Handle::from_raw(modifier.caster_handle?))?;
            if view.unit(carrier).is_some_and(|u| u.is_illusion) {
                return None;
            }
            (carrier, None)
        }
        _ => return None,
    };
    Some(EventKind::Proc {
        inflictor: Inflictor::Item(item),
        carrier: Some(carrier),
        target,
    })
}

fn static_charge_size(view: &WorldView, target: EntityId, amount: impl Into<i64>) -> Option<bool> {
    let one = i64::from(Fixed::ONE.raw);
    let taken = one - i64::from(view.unit(target)?.magic_resist.raw);
    let whole = (taken > 0).then(|| (amount.into() * one + taken / 2) / taken)?;
    let def = item_def(ItemId::MJOLLNIR)?;
    let near = |key: &str| (whole - i64::from(def.value_int(key))).abs() <= 3;
    if near("static_damage") {
        Some(true)
    } else {
        near("chain_damage").then_some(false)
    }
}

fn static_charge_wearer(
    view: &WorldView,
    source: EntityId,
    target: EntityId,
    recent_damage_taken: &FxHashMap<(EntityId, EntityId), u32>,
) -> Option<EntityId> {
    let hostile =
        |u: &UnitView| u.id != target && view.unit(target).is_none_or(|t| t.team != u.team);
    let mut first: Option<EntityId> = None;
    let mut count = 0usize;
    let mut hit_first: Option<EntityId> = None;
    let mut hit_count = 0usize;
    for u in &view.units {
        if hostile(u)
            && u.effects.iter().any(|e| {
                e.id == EffectId::MJOLLNIR_STATIC && (u.id == source || e.caster == Some(source))
            })
        {
            count += 1;
            if first.is_none() {
                first = Some(u.id);
            }
            if recent_damage_taken.contains_key(&(u.id, target)) {
                hit_count += 1;
                if hit_first.is_none() {
                    hit_first = Some(u.id);
                }
            }
        }
    }
    if count == 1 {
        first
    } else if hit_count == 1 {
        hit_first
    } else {
        None
    }
}

fn static_charge_holder(
    view: &WorldView,
    source: EntityId,
    target: EntityId,
    recent_damage_taken: &FxHashMap<(EntityId, EntityId), u32>,
) -> Option<EntityId> {
    let qualifies = |unit: &UnitView| {
        unit.id != target
            && view
                .unit(target)
                .is_none_or(|attacker| attacker.team != unit.team)
            && recent_damage_taken.contains_key(&(unit.id, target))
    };
    if let Some(unit) = view.unit(source)
        && unit
            .effects
            .iter()
            .any(|e| e.id == EffectId::MJOLLNIR_STATIC)
        && qualifies(unit)
    {
        return Some(source);
    }
    let mut holders = view.units.iter().filter(|u| {
        u.id != source
            && u.effects
                .iter()
                .any(|e| e.id == EffectId::MJOLLNIR_STATIC && e.caster == Some(source))
            && qualifies(u)
    });
    let first = holders.next()?;
    holders.next().is_none().then_some(first.id)
}

fn magic_damage_info(events: &[EventKind], victim: EntityId) -> (bool, Option<EntityId>) {
    let mut saw = false;
    let mut attacker: Option<EntityId> = None;
    let mut ambiguous = false;
    for event in events {
        if let EventKind::Damaged {
            source,
            target,
            kind: DamageKind::Magical,
            removal: false,
            ..
        } = *event
            && target == victim
        {
            saw = true;
            if let Some(src) = source {
                match attacker {
                    None => attacker = Some(src),
                    Some(prev) if prev != src => ambiguous = true,
                    Some(_) => {}
                }
            }
        }
    }
    (saw, (!ambiguous).then_some(attacker).flatten())
}

fn has_non_item_physical_crit(unit: &UnitView) -> bool {
    let has_crit_ability = unit.abilities.iter().any(|ab| {
        ab.level.is_some_and(|lvl| lvl > 0)
            && (matches!(
                ab.id,
                AbilityId::MORTAL_STRIKE
                    | AbilityId::BLADE_DANCE
                    | AbilityId::DRUNKEN_BRAWLER
                    | AbilityId::MOMENT_OF_COURAGE
                    | AbilityId::COUP_DE_GRACE
                    | AbilityId::CHAOS_STRIKE
                    | AbilityId::LUMINOSITY
                    | AbilityId::SLOW_BURN
                    | AbilityId::WALRUS_PUNCH
                    | AbilityId::GODS_REBUKE
                    | AbilityId::BOUNDLESS_STRIKE
            ) || matches!(
                NeutralAbility::of(ab.id).map(NeutralAbility::spell),
                Some(Spell::Strike(Strike::Crit { magic: false, .. }))
            ))
    });
    if has_crit_ability {
        return true;
    }
    unit.effects.iter().any(|e| {
        matches!(
            e.id,
            EffectId::SHAPESHIFT
                | EffectId::SHAPESHIFT_SPEED
                | EffectId::MARK_OF_DEATH
                | EffectId::MOMENT_OF_COURAGE_LIFESTEAL
                | EffectId::LUMINOSITY_BUFF
                | EffectId::SILVER_EDGE_INVIS
        )
    })
}

fn carried_critical_item(unit: &UnitView) -> Option<ItemId> {
    let is_physical_crit = |id: ItemId| {
        item_def(id).is_some_and(|def| {
            def.carried
                .strikes
                .iter()
                .any(|strike| matches!(strike, Strike::Crit { magic: false, .. }))
        })
    };
    let mut crits = unit
        .items
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left().is_zero())
        .map(|item| item.id)
        .chain(unit.neutral.and_then(|n| n.artifact))
        .filter(|&id| is_physical_crit(id));
    let item = crits.next()?;
    (matches!(item, ItemId::DAEDALUS | ItemId::CRYSTALYS) && crits.all(|other| other == item))
        .then_some(item)
}

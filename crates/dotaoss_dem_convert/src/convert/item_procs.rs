//! Passive item events corroborated by Source 2 impact cues and replicated state.

use std::sync::LazyLock;

use dotadem::Handle;
use dotadem::kinds::particle_messages;
use dotadem::message::particles::ParticleManager;
use dotadem::message::sound::SoundEventStart;
use dotaoss_core::{Strike, item_def, rules, segment_distance_below};
use dotaoss_proto::limits::MAX_EVENTS_PER_BATCH;
use dotaoss_proto::{
    DamageKind, EffectId, EntityId, EventKind, Fixed, Inflictor, ItemId, UnitKind, UnitView, Vec2,
    WorldView,
};
use rustc_hash::FxHashMap;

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
        state
    }
}

#[derive(Default)]
pub(super) struct ItemProcs {
    blocks: Vec<BlockCue>,
    spheres: FxHashMap<EntityId, SphereState>,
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
        if hash != *SPELL_BLOCK_SOUND && hash != *ITEM_CRITICAL_SOUND {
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
        if matches!(effect, EffectId::BASHED | EffectId::AEON_DISK_BUFF)
            && self.modifiers.len() < MAX_EVENTS_PER_BATCH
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

    pub(super) fn clear_pending(&mut self) {
        self.blocks.clear();
        self.chains.clear();
        self.modifiers.clear();
        self.critical_cues.clear();
        self.critical_hits.clear();
    }

    pub(super) fn project(
        &mut self,
        view: &WorldView,
        sample_ticks: u32,
        resolve: impl Fn(Handle) -> Option<EntityId>,
        mut resolve_item: impl FnMut(Handle) -> Option<ItemId>,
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
            if unit.kind != UnitKind::Hero {
                return None;
            }
            let sphere = SphereState::read(unit);
            (sphere != SphereState::default()).then_some((unit.id, sphere))
        }));
        for chain in self.chains.drain(..) {
            if let Some(event) = chain.proc_event(view, sample_ticks, &resolve, events) {
                events.push(event);
            }
        }
        for (effect, modifier) in self.modifiers.drain(..) {
            if let Some(event) = modifier_proc(effect, modifier, &resolve, &mut resolve_item) {
                events.push(event);
            }
        }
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
            if let Some(item) = view.unit(carrier).and_then(carried_critical_item) {
                self.critical_hits.push(CriticalHit {
                    carrier,
                    target,
                    item,
                    tick: view_tick,
                    event,
                    marked_critical: critical,
                });
            }
        }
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

fn modifier_proc(
    effect: EffectId,
    modifier: LiveModifier,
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
            (
                resolve(Handle::from_raw(modifier.caster_handle?))?,
                Some(target),
            )
        }
        EffectId::AEON_DISK_BUFF if item == ItemId::AEON_DISK => (target, None),
        _ => return None,
    };
    Some(EventKind::Proc {
        inflictor: Inflictor::Item(item),
        carrier: Some(carrier),
        target,
    })
}

fn carried_critical_item(unit: &UnitView) -> Option<ItemId> {
    let mut crits = unit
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
                    .any(|strike| matches!(strike, Strike::Crit { magic: false, .. }))
            })
        });
    let item = crits.next()?;
    (item == ItemId::DAEDALUS && crits.all(|other| other == item)).then_some(item)
}

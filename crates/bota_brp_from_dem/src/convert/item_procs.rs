//! Passive item events corroborated by Source 2 particles and replicated state.

use std::sync::LazyLock;

use bota_core::{Strike, item_def, rules, segment_distance_below};
use bota_proto::limits::MAX_EVENTS_PER_BATCH;
use bota_proto::{
    EffectId, EntityId, EventKind, Fixed, ItemId, UnitKind, UnitView, Vec2, WorldView,
};
use dotadem::Handle;
use dotadem::kinds::particle_messages;
use dotadem::message::particles::ParticleManager;
use dotadem::message::sound::SoundEventStart;
use rustc_hash::FxHashMap;

use super::BROADCAST_TICKS;
use crate::fields::source2_to_vec2;

static SPELL_BLOCK_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items_fx/immunity_sphere.vpcf"));
static SPELL_BLOCK_SOUND: LazyLock<u32> =
    LazyLock::new(|| dotadem::name_hash::soundevent_hash("DOTA_Item.LinkensSphere.Activate"));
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
        chain_items
            .all(|id| id == item)
            .then(|| EventKind::ItemProc {
                item,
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
            if item.cooldown_left > 0 {
                state.cooling += 1;
            } else if item.mute_left == 0 {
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
}

struct BlockCue {
    carrier: Handle,
    particle: Option<u32>,
    sound: Option<i32>,
    observed_at: Option<u32>,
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
        if message.soundevent_hash == Some(*SPELL_BLOCK_SOUND)
            && let Some(index) = message
                .source_entity_index
                .and_then(|index| u32::try_from(index).ok())
            && let Some(carrier) = handle(index)
            && let Some(guid) = message.soundevent_guid
        {
            self.note_block(carrier, None, Some(guid));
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
    }

    pub(super) fn project(
        &mut self,
        view: &WorldView,
        sample_ticks: u32,
        resolve: impl Fn(Handle) -> Option<EntityId>,
        events: &mut Vec<EventKind>,
    ) {
        let spheres = &mut self.spheres;
        self.blocks.retain_mut(|cue| {
            let observed_at = *cue.observed_at.get_or_insert(view.tick);
            if view.tick.saturating_sub(observed_at) > BROADCAST_TICKS {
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
            events.push(EventKind::ItemProc {
                item: ItemId::LINKENS_SPHERE,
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
    }
}

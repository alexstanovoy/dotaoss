//! Passive item events corroborated by Source 2 particles and replicated state.

use std::sync::LazyLock;

use bota_core::{Strike, item_def};
use bota_proto::limits::MAX_EVENTS_PER_BATCH;
use bota_proto::{
    EffectId, EntityId, EventKind, Fixed, ItemId, UnitKind, UnitView, Vec2, WorldView,
};
use dotadem::Handle;
use dotadem::kinds::particle_messages;
use dotadem::message::particles::ParticleManager;
use rustc_hash::FxHashMap;

use crate::fields::source2_to_vec2;

static SPELL_BLOCK_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items_fx/immunity_sphere.vpcf"));
static ITEM_CHAIN_PARTICLE: LazyLock<u64> =
    LazyLock::new(|| dotadem::name_hash::resource_id("particles/items_fx/chain_lightning.vpcf"));

struct ChainLink {
    index: u32,
    carrier: Handle,
    carrier_position: Vec2,
    starts_at_carrier: bool,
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
            // The first link starts on the carrier. Later links start at the preceding
            // impact position. Allow for the quantization of the replicated body coordinates.
            self.starts_at_carrier = self.carrier_position.within(
                source2_to_vec2(f64::from(x), f64::from(y)),
                Fixed::from_ratio(1, 16),
            );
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
        resolve: &impl Fn(Handle) -> Option<EntityId>,
    ) -> Option<EventKind> {
        if !self.starts_at_carrier {
            return None;
        }
        let carrier = resolve(self.carrier)?;
        let body = view.unit(carrier)?;
        let mut chain_items = body
            .items
            .iter()
            .take(bota_core::rules::INVENTORY_SLOTS)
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
            .take(bota_core::rules::INVENTORY_SLOTS)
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
    blocks: Vec<(u32, Handle)>,
    spheres: FxHashMap<EntityId, SphereState>,
    chains: Vec<ChainLink>,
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
            && self.blocks.len() < MAX_EVENTS_PER_BATCH
            && let Some(carrier) = create.entity_handle.map(Handle::from_raw)
            && carrier.is_valid()
            && !self.blocks.contains(&(index, carrier))
        {
            self.blocks.push((index, carrier));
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
                starts_at_carrier: false,
                target: None,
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
        resolve: impl Fn(Handle) -> Option<EntityId>,
        events: &mut Vec<EventKind>,
    ) {
        for (_, handle) in self.blocks.drain(..) {
            let Some(carrier) = resolve(handle) else {
                continue;
            };
            let Some(before) = self.spheres.get_mut(&carrier) else {
                continue;
            };
            let Some(unit) = view.unit(carrier) else {
                continue;
            };
            let after = SphereState::read(unit);
            // The particle identifies a block, and the spent shield identifies its item.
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
                continue;
            }
            events.push(EventKind::ItemProc {
                item: ItemId::LINKENS_SPHERE,
                carrier: Some(carrier),
                target: None,
            });
        }
        self.spheres.clear();
        self.spheres.extend(view.units.iter().filter_map(|unit| {
            if unit.kind != UnitKind::Hero {
                return None;
            }
            let sphere = SphereState::read(unit);
            (sphere != SphereState::default()).then_some((unit.id, sphere))
        }));
        events.extend(
            self.chains
                .drain(..)
                .filter_map(|chain| chain.proc_event(view, &resolve)),
        );
    }
}

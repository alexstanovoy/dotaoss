//! Bounded memory for every unit a client has seen, and the facts events
//! tell of them.

use dotaoss_proto::{
    AbilityId, AggroView, DamageKind, EffectId, EntityId, EventKind, ItemId, SlotId, StatusFlags,
    Talents, Team, UnitKind, UnitView, Vec2, WorldView,
};

use dotaoss_client::MAX_TRACKED_ENTITIES;

/// Exact displacement observed between two visible snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VelocityEstimate {
    /// Position difference without division or rounding.
    pub delta: Vec2,
    /// Positive number of game ticks covered by `delta`.
    pub elapsed_ticks: u32,
}

/// One observed damage relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageObservation {
    pub tick: u32,
    /// Health actually removed.
    pub amount: i32,
    /// Damage reduction category.
    pub kind: DamageKind,
    /// Other entity in the damage relation, when one was reported.
    pub counterpart: Option<EntityId>,
}

/// One manual health-restoration report; an over-time promise may be interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealObservation {
    pub tick: u32,
    /// Positive reported health amount, not confirmed tick healing.
    pub amount: i32,
    /// Other entity in the healing relation, when one was reported.
    pub counterpart: Option<EntityId>,
}

/// One manual mana-restoration report; an over-time promise may be interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManaRestorationObservation {
    /// Tick reporting the manual restoration, not its completion time.
    pub tick: u32,
    /// Positive reported mana amount, not confirmed tick regeneration.
    pub amount: i32,
    /// Other entity in the report, when supplied; an opaque bookkeeping key.
    pub counterpart: Option<EntityId>,
}

/// One observed death.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeathObservation {
    pub tick: u32,
    /// Physical killing-blow unit, when one was reported.
    pub killer: Option<EntityId>,
    pub denied: bool,
    /// Gold paid directly for the death, as this side was told; absent when
    /// it was withheld from this side.
    pub gold: Option<i32>,
}

/// One observed completed ability cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityCastObservation {
    pub tick: u32,
    pub ability: AbilityId,
}

/// One observed item use that took effect. For a channelled item it is the moment the channel
/// begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemUseObservation {
    pub tick: u32,
    pub item: ItemId,
}

/// The latest attack point this stream reported for a tracked entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackLaunchObservation {
    pub tick: u32,
    /// Absent when the stream concealed the target.
    pub target: Option<EntityId>,
}

/// A physical non-critical damage event that might be an attack landing.
///
/// The wire does not identify attack damage. This value is only a candidate and
/// must not be used as proof of an attack phase. A same-tick reported ability
/// cast is excluded, but an unreported physical ability can remain ambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PossibleAttackLanded {
    pub tick: u32,
    pub target: EntityId,
}

/// Bounded memory for one entity, keyed by its full generational handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityTrack {
    pub id: EntityId,
    /// Most recent visible unit data.
    pub unit: UnitView,
    /// Tick from the preceding visible observation.
    pub previous_seen_tick: u32,
    /// Tick of the most recent visible observation.
    pub last_seen_tick: u32,
    /// Exact displacement and elapsed ticks, absent before a second observation.
    pub velocity: Option<VelocityEstimate>,
    /// Consecutive positions observed by this seat, with fixed capacity.
    pub direction_history: crate::DirectionHistory,
    /// Health change since the preceding visible observation.
    pub hp_delta: i64,
    /// Mana change since the preceding visible observation.
    pub mana_delta: i64,
    /// Whether the entity is present in the current snapshot.
    pub visible: bool,
    /// Renderer-independent current activity, advanced only by visible observations.
    pub activity: super::activity::ActivityClock,
    /// Latest damage dealt by this entity.
    pub last_damage_dealt: Option<DamageObservation>,
    /// Latest damage taken by this entity.
    pub last_damage_taken: Option<DamageObservation>,
    /// Last observed damage tick per source class and player; bounded, with no amount log.
    pub recent_damage: super::RecentDamage,
    /// Latest positive manual health-restoration report from this entity.
    pub last_heal_dealt: Option<HealObservation>,
    /// Latest positive manual health-restoration report targeting this entity.
    pub last_heal_received: Option<HealObservation>,
    /// Latest positive manual mana-restoration report from this entity.
    pub last_mana_restoration_dealt: Option<ManaRestorationObservation>,
    /// Latest positive manual mana-restoration report targeting this entity.
    pub last_mana_restoration_received: Option<ManaRestorationObservation>,
    /// Latest death reported for this entity.
    pub last_death: Option<DeathObservation>,
    /// Latest completed ability cast reported for this entity.
    pub last_ability_cast: Option<AbilityCastObservation>,
    /// Latest item use that took effect, retained while this entity is tracked.
    pub last_item_use: Option<ItemUseObservation>,
    /// Latest reported attack point, retained while this entity is tracked.
    pub last_attack_launched: Option<AttackLaunchObservation>,
    /// Latest damage event that can only be treated as a possible landed attack.
    pub last_possible_attack_landed: Option<PossibleAttackLanded>,
    /// Whom it fights as the current snapshot tells it; absent while unseen or quiet.
    pub fight: Option<AggroView>,
    /// Units the current snapshot tells set on it: of the viewing side, then of any other.
    pub attackers: [u8; 2],
    /// A hero's learned talents as last told while it was seen; empty for anything else.
    /// Talents are never unlearned, so the last told set stands while the hero is unseen.
    pub talents: Talents,
    /// The tick of the snapshot it was first seen in the cast point it is in
    /// now; absent while it is not seen casting.
    pub casting_since: Option<u32>,
}

/// A currently observed attack target: the unit it has begun to swing at, not one it only walks up to. O(1); the
/// folded aggro record names visible units only.
impl EntityTrack {
    pub fn attack_target(&self) -> Option<EntityId> {
        if !self.visible || self.unit.hp <= 0 {
            return None;
        }
        self.fight
            .and_then(|fight| fight.target.filter(|_| fight.engaged))
    }
}

/// The seat whose own bodies are replaced when they respawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub slot: SlotId,
    pub team: Team,
}

impl Owner {
    pub(crate) fn owns_courier(self, unit: &UnitView) -> bool {
        unit.kind == UnitKind::Courier && unit.team == self.team && unit.owner == Some(self.slot)
    }
}

/// Every entity seen lately, sorted by full handle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tracks {
    entities: Vec<EntityTrack>,
    /// Indices of the snapshot's units not tracked yet; empty between snapshots.
    fresh: Vec<usize>,
    /// Last primary hero entity told on this seat's scoreboard row.
    own_hero: Option<EntityId>,
}

impl Tracks {
    pub(crate) fn refresh_activities(&mut self, map: &dotaoss_core::MapDef, rate: u16) {
        for entity in self.entities.iter_mut().filter(|entity| entity.visible) {
            let mut activity = entity.activity;
            activity.observe(entity, map, rate);
            entity.activity = activity;
        }
    }
    #[inline]
    pub(crate) fn all(&self) -> &[EntityTrack] {
        &self.entities
    }

    #[inline]
    pub(crate) fn get(&self, id: EntityId) -> Option<&EntityTrack> {
        self.entities
            .binary_search_by_key(&id, |entity| entity.id)
            .ok()
            .map(|index| &self.entities[index])
    }

    fn get_mut(&mut self, id: EntityId) -> Option<&mut EntityTrack> {
        let index = self
            .entities
            .binary_search_by_key(&id, |entity| entity.id)
            .ok()?;
        Some(&mut self.entities[index])
    }

    /// Folds one validated snapshot in.
    pub(crate) fn fold_snapshot(
        &mut self,
        view: &WorldView,
        owner: Option<Owner>,
        viewer: Option<Team>,
        forget_after: u32,
    ) {
        if let Some(owner) = owner {
            self.remove_replaced_own_bodies(view, owner);
        }
        self.entities
            .retain(|entity| view.tick.saturating_sub(entity.last_seen_tick) <= forget_after);
        self.make_entity_room(view);
        for entity in &mut self.entities {
            entity.visible = false;
            entity.fight = None;
            entity.attackers = [0; 2];
        }
        let mut fresh = std::mem::take(&mut self.fresh);
        for (index, unit, tracked) in pair_tracked(&mut self.entities, &view.units) {
            match tracked {
                // A hero is one unit all match: seen again after it fell, it
                // stood up anew, and its track starts afresh.
                Some(entity) if entity.last_death.is_some() => {
                    let mut history = entity.direction_history;
                    history.observe(view.tick, unit.pos);
                    *entity = new_entity(view.tick, unit);
                    entity.direction_history = history;
                }
                Some(entity) => update_entity(entity, view.tick, unit),
                None => fresh.push(index),
            }
        }
        if !fresh.is_empty() {
            self.merge_fresh(view.tick, &view.units, &fresh);
        }
        fresh.clear();
        self.fresh = fresh;
        assert!(self.entities.len() <= MAX_TRACKED_ENTITIES);
        for entity in self.entities.iter_mut().filter(|entity| !entity.visible) {
            entity.casting_since = None;
            entity.direction_history.clear();
        }
        self.update_fights(view, viewer);
        self.update_talents(view);
    }

    /// Hands each seen hero the talents the snapshot tells of its seat.
    fn update_talents(&mut self, view: &WorldView) {
        for told in &view.talents {
            let Some(hero) = view.player(told.slot).and_then(|player| player.unit) else {
                continue;
            };
            if let Ok(index) = self
                .entities
                .binary_search_by_key(&hero, |entity| entity.id)
                && self.entities[index].visible
            {
                self.entities[index].talents = told.learned;
            }
        }
    }

    /// Hands each entity what the snapshot tells of its fight and counts who is set on it.
    fn update_fights(&mut self, view: &WorldView, viewer: Option<Team>) {
        for entry in &view.aggro {
            let Ok(attacker) = self
                .entities
                .binary_search_by_key(&entry.unit, |entity| entity.id)
            else {
                continue;
            };
            self.entities[attacker].fight = Some(*entry);
            let side = usize::from(Some(self.entities[attacker].unit.team) != viewer);
            // Loot can be attacked but has no unit threat counter of its own.
            if let Some(target) = entry.target
                && let Ok(target) = self
                    .entities
                    .binary_search_by_key(&target, |entity| entity.id)
            {
                let count = &mut self.entities[target].attackers[side];
                *count = count.saturating_add(1);
            }
        }
    }

    fn remove_replaced_own_bodies(&mut self, view: &WorldView, owner: Owner) {
        let own_hero = view.player(owner.slot).and_then(|player| player.unit);
        let previous_own_hero = self.own_hero;
        if own_hero.is_some() {
            self.own_hero = own_hero;
        }
        let own_courier = view
            .units
            .iter()
            .find(|unit| owner.owns_courier(unit))
            .map(|unit| unit.id);
        self.entities.retain(|track| {
            if track.unit.team != owner.team || track.unit.owner != Some(owner.slot) {
                return true;
            }
            match track.unit.kind {
                UnitKind::Hero => {
                    let is_illusion = track
                        .unit
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::ILLUSION);
                    if is_illusion {
                        return true;
                    }
                    match own_hero {
                        Some(current) if current == track.id => true,
                        Some(_) => previous_own_hero.is_some_and(|prev| prev != track.id),
                        None => true,
                    }
                }
                UnitKind::Courier => own_courier.is_none_or(|id| id == track.id),
                _ => true,
            }
        });
    }

    /// Tracks the units at `fresh` (indices into the sorted `units`) in one
    /// merge with the sorted tracks, so a crowd arriving costs what the
    /// tracks do, not what moving the ones behind each new track does.
    fn merge_fresh(&mut self, tick: u32, units: &[UnitView], fresh: &[usize]) {
        let kept = std::mem::take(&mut self.entities);
        let mut merged = Vec::with_capacity(kept.len() + fresh.len());
        let mut kept = kept.into_iter().peekable();
        for &index in fresh {
            let unit = &units[index];
            merged.extend(std::iter::from_fn(|| {
                kept.next_if(|track| track.id < unit.id)
            }));
            merged.push(new_entity(tick, unit));
        }
        merged.extend(kept);
        self.entities = merged;
    }

    /// Forgets the tracks of units out of view, a snapshot's worth of the
    /// oldest first and a tick's cohort whole, until the units the snapshot
    /// brings fit under the bound.
    fn make_entity_room(&mut self, view: &WorldView) {
        if self.entities.len().saturating_add(view.units.len()) <= MAX_TRACKED_ENTITIES {
            return;
        }
        let new_count = pair_tracked(&self.entities, &view.units)
            .filter(|(_, _, tracked)| tracked.is_none())
            .count();
        let required = self
            .entities
            .len()
            .saturating_add(new_count)
            .saturating_sub(MAX_TRACKED_ENTITIES);
        if required == 0 {
            return;
        }
        let mut unseen: Vec<u32> = self
            .entities
            .iter()
            .filter(|track| view.unit(track.id).is_none())
            .map(|track| track.last_seen_tick)
            .collect();
        unseen.sort_unstable();
        // The newest tick whose cohort goes: the validated bound on visible
        // units leaves enough unseen tracks, and if it somehow did not, all
        // of them go.
        let mut evicted = 0;
        let mut newest = None;
        while evicted < required && evicted < unseen.len() {
            let tick = unseen[evicted];
            evicted = unseen.partition_point(|&seen| seen <= tick);
            newest = Some(tick);
        }
        if let Some(newest) = newest {
            self.entities
                .retain(|track| track.last_seen_tick > newest || view.unit(track.id).is_some());
        }
    }

    /// Folds one tick's validated events in, casts first.
    pub(crate) fn fold_events(&mut self, tick: u32, events: &[EventKind]) {
        for event in events {
            if let EventKind::AbilityCast {
                caster, ability, ..
            } = *event
                && let Some(entity) = self.get_mut(caster)
            {
                entity.last_ability_cast = Some(AbilityCastObservation { tick, ability });
            }
        }
        for event in events {
            self.update_from_event(tick, event);
        }
    }

    fn update_from_event(&mut self, tick: u32, event: &EventKind) {
        match *event {
            EventKind::AttackLaunched { attacker, target } => {
                if let Some(entity) = self.get_mut(attacker) {
                    entity.last_attack_launched = Some(AttackLaunchObservation { tick, target });
                }
            }
            EventKind::ItemUsed {
                caster: Some(caster),
                item,
                ..
            } => {
                if let Some(entity) = self.get_mut(caster) {
                    entity.last_item_use = Some(ItemUseObservation { tick, item });
                }
            }
            EventKind::Damaged {
                source,
                target,
                amount,
                kind,
                ..
            } => self.update_damage(tick, source, target, amount, kind),
            EventKind::Healed {
                source,
                target,
                amount,
                mana,
                ..
            } => {
                self.update_restoration(tick, source, target, amount, mana);
            }
            EventKind::Died {
                unit,
                killer,
                denied,
                bounty,
                ..
            } => {
                if let Some(entity) = self.get_mut(unit) {
                    entity.last_death = Some(DeathObservation {
                        tick,
                        killer,
                        denied,
                        gold: bounty,
                    });
                    entity.visible = false;
                }
            }
            // A miss is not damage and carries no health, mana or death facts; casts are
            // recorded before any same-tick damage. A teleport's end names no entity, and a
            // landing is told by the blows it deals. A tree is no unit.
            EventKind::Missed { .. }
            | EventKind::AbilityCast { .. }
            | EventKind::LevelUp { .. }
            | EventKind::ItemBought { .. }
            | EventKind::StructureDestroyed { .. }
            | EventKind::Teleported { .. }
            | EventKind::Landed { .. }
            | EventKind::Captured { .. }
            | EventKind::ShrineActivated { .. }
            | EventKind::TreeFelled { .. }
            | EventKind::TreeGrew { .. }
            | EventKind::ItemUsed { caster: None, .. }
            | EventKind::RuneSpawned { .. }
            | EventKind::RuneActivated { .. }
            | EventKind::RuneBottled { .. }
            | EventKind::RuneDenied { .. }
            | EventKind::LotusGrown { .. }
            | EventKind::LotusPlucked { .. }
            | EventKind::BossRoared { .. }
            | EventKind::BossFell { .. }
            | EventKind::MegaCreeps { .. }
            | EventKind::BoughtBack { .. }
            | EventKind::Scan { .. }
            | EventKind::ItemDestroyed { .. }
            | EventKind::ItemPlaced { .. }
            | EventKind::ItemTaken { .. }
            | EventKind::GateWarped { .. }
            | EventKind::PositionDiscontinuity { .. }
            | EventKind::ItemProc { .. }
            | EventKind::RetiredItemState { .. }
            | EventKind::ProjectileLaunched { .. }
            | EventKind::ProjectileEnded { .. }
            | EventKind::UnitSpawned { .. }
            | EventKind::UnitRespawned { .. }
            | EventKind::UnitDeathPose { .. }
            | EventKind::NeutralCrafting(_) => {}
        }
    }

    fn update_damage(
        &mut self,
        tick: u32,
        source: Option<EntityId>,
        target: EntityId,
        amount: i32,
        kind: DamageKind,
    ) {
        let source_class =
            source
                .and_then(|id| self.get(id))
                .map_or(super::DamageSource::Other, |track| match track.unit.kind {
                    UnitKind::Hero => super::DamageSource::Hero(track.unit.owner),
                    UnitKind::Tower => super::DamageSource::Tower,
                    kind if dotaoss_core::kind_def(kind).creep => super::DamageSource::Creep,
                    _ => super::DamageSource::Other,
                });
        if let Some(source) = source
            && let Some(entity) = self.get_mut(source)
        {
            entity.last_damage_dealt = Some(DamageObservation {
                tick,
                amount,
                kind,
                counterpart: Some(target),
            });
            if kind == DamageKind::Physical
                && entity
                    .last_ability_cast
                    .is_none_or(|cast| cast.tick != tick)
            {
                entity.last_possible_attack_landed = Some(PossibleAttackLanded { tick, target });
            }
        }
        if let Some(entity) = self.get_mut(target) {
            if amount > 0 {
                entity.recent_damage.record(tick, source_class);
            }
            entity.last_damage_taken = Some(DamageObservation {
                tick,
                amount,
                kind,
                counterpart: source,
            });
        }
    }

    fn update_restoration(
        &mut self,
        tick: u32,
        source: Option<EntityId>,
        target: EntityId,
        amount: i32,
        mana: i32,
    ) {
        let heal = |counterpart| {
            (amount > 0).then_some(HealObservation {
                tick,
                amount,
                counterpart,
            })
        };
        let restore = |counterpart| {
            (mana > 0).then_some(ManaRestorationObservation {
                tick,
                amount: mana,
                counterpart,
            })
        };
        if let Some(e) = source.and_then(|id| self.get_mut(id)) {
            e.last_heal_dealt = heal(Some(target)).or(e.last_heal_dealt);
            e.last_mana_restoration_dealt = restore(Some(target)).or(e.last_mana_restoration_dealt);
        }
        if let Some(e) = self.get_mut(target) {
            e.last_heal_received = heal(source).or(e.last_heal_received);
            e.last_mana_restoration_received = restore(source).or(e.last_mana_restoration_received);
        }
    }
}

/// Each snapshot unit with its index and tracked entity, if any, in one merge
/// pass: both lists are sorted by id (units strictly, as validated).
pub(crate) fn pair_tracked<T: std::ops::Deref<Target = EntityTrack>>(
    entities: impl IntoIterator<Item = T>,
    units: &[UnitView],
) -> impl Iterator<Item = (usize, &UnitView, Option<T>)> {
    let mut entities = entities.into_iter().peekable();
    units.iter().enumerate().map(move |(index, unit)| {
        while entities.next_if(|entity| entity.id < unit.id).is_some() {}
        (index, unit, entities.next_if(|entity| entity.id == unit.id))
    })
}

fn casting(unit: &UnitView) -> bool {
    unit.statuses.bits & StatusFlags::CASTING != 0
}

fn new_entity(tick: u32, unit: &UnitView) -> EntityTrack {
    let mut direction_history = crate::DirectionHistory::default();
    direction_history.observe(tick, unit.pos);
    EntityTrack {
        direction_history,
        id: unit.id,
        unit: unit.clone(),
        previous_seen_tick: tick,
        last_seen_tick: tick,
        velocity: None,
        hp_delta: 0,
        mana_delta: 0,
        visible: true,
        activity: super::activity::ActivityClock::default(),
        last_damage_dealt: None,
        last_damage_taken: None,
        recent_damage: super::RecentDamage::default(),
        last_heal_dealt: None,
        last_heal_received: None,
        last_mana_restoration_dealt: None,
        last_mana_restoration_received: None,
        last_death: None,
        last_ability_cast: None,
        last_item_use: None,
        last_attack_launched: None,
        last_possible_attack_landed: None,
        fight: None,
        attackers: [0; 2],
        talents: Talents::default(),
        casting_since: casting(unit).then_some(tick),
    }
}

fn update_entity(entity: &mut EntityTrack, tick: u32, unit: &UnitView) {
    entity.direction_history.observe(tick, unit.pos);
    let previous_pos = entity.unit.pos;
    let previous_tick = entity.last_seen_tick;
    entity.previous_seen_tick = previous_tick;
    entity.last_seen_tick = tick;
    entity.velocity = match (
        unit.pos.x.checked_sub(previous_pos.x),
        unit.pos.y.checked_sub(previous_pos.y),
    ) {
        (Some(x), Some(y)) => Some(VelocityEstimate {
            delta: Vec2 { x, y },
            elapsed_ticks: tick - previous_tick,
        }),
        _ => None,
    };
    entity.hp_delta = i64::from(unit.hp) - i64::from(entity.unit.hp);
    entity.mana_delta = i64::from(unit.mana) - i64::from(entity.unit.mana);
    // Unseen units lose it at the end of every snapshot, so what is held here
    // was held through the snapshot before.
    entity.casting_since = match casting(unit) {
        true => entity.casting_since.or(Some(tick)),
        false => None,
    };
    copy_unit_view(&mut entity.unit, unit);
    entity.visible = true;
}

/// Overwrites `target` with `source`, reusing every nested allocation.
///
/// The struct update copies every other field, so a new field is either
/// copied or, if it owns memory, a compile error here.
pub(crate) fn copy_unit_view(target: &mut UnitView, source: &UnitView) {
    let mut abilities = std::mem::take(&mut target.abilities);
    let mut items = std::mem::take(&mut target.items);
    let mut effects = std::mem::take(&mut target.effects);
    let mut barriers = std::mem::take(&mut target.barriers);
    let mut queue = std::mem::take(&mut target.queue);
    let mut deny = std::mem::take(&mut target.deny);
    abilities.clone_from(&source.abilities);
    items.clone_from(&source.items);
    effects.clone_from(&source.effects);
    barriers.clone_from(&source.barriers);
    queue.clone_from(&source.queue);
    deny.clone_from(&source.deny);
    *target = UnitView {
        abilities,
        items,
        effects,
        barriers,
        queue,
        deny,
        ..*source
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{Angle, Attributes, EffectId, EffectView, Fixed, HeroId, PlayerView, Vec2};

    fn illusion_effect() -> EffectView {
        EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            ticks_left: Some(300),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(300),
        }
    }

    fn sample_hero(
        id: u32,
        slot: SlotId,
        team: Team,
        pos: Vec2,
        hp: i32,
        illusion: bool,
    ) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId {
                idx: id,
                generation: 1,
            },
            kind: UnitKind::Hero,
            team,
            pos,
            facing: Angle::default(),
            hp,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::PUDGE),
            owner: Some(slot),
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: illusion.then(illusion_effect).into_iter().collect(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    fn player_row(slot: SlotId, team: Team, unit: Option<EntityId>) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero: HeroId::PUDGE,
            unit,
            level: 1,
            xp: 0,
            gold: Some(600),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        }
    }

    fn radiant_snapshot(tick: u32, main: EntityId, units: Vec<UnitView>) -> WorldView {
        WorldView {
            tick,
            viewer: Some(Team::Radiant),
            units,
            players: vec![player_row(SlotId(0), Team::Radiant, Some(main))],
            ..Default::default()
        }
    }

    fn radiant_hero(id: u32, x: i32, hp: i32, illusion: bool) -> UnitView {
        sample_hero(
            id,
            SlotId(0),
            Team::Radiant,
            Vec2::from_ints(x, 100),
            hp,
            illusion,
        )
    }

    #[test]
    fn own_illusions_and_non_primary_heroes_keep_tracks_across_snapshots() {
        let owner = Owner {
            slot: SlotId(0),
            team: Team::Radiant,
        };
        let main_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let illusion_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let clone_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let mut tracks = Tracks::default();
        let view1 = radiant_snapshot(
            10,
            main_id,
            vec![
                radiant_hero(1, 100, 600, false),
                radiant_hero(2, 200, 600, true),
                radiant_hero(3, 300, 600, false),
            ],
        );
        tracks.fold_snapshot(&view1, Some(owner), Some(Team::Radiant), 480);

        let view2 = radiant_snapshot(
            11,
            main_id,
            vec![
                radiant_hero(1, 110, 590, false),
                radiant_hero(2, 230, 540, true),
                radiant_hero(3, 325, 575, false),
            ],
        );
        tracks.fold_snapshot(&view2, Some(owner), Some(Team::Radiant), 480);

        let ill = tracks.get(illusion_id).expect("own illusion tracked");
        assert_eq!(ill.previous_seen_tick, 10);
        assert_eq!(ill.hp_delta, -60);
        assert_eq!(
            ill.velocity,
            Some(VelocityEstimate {
                delta: Vec2::from_ints(30, 0),
                elapsed_ticks: 1,
            })
        );

        let clone = tracks.get(clone_id).expect("non-primary hero tracked");
        assert_eq!(clone.previous_seen_tick, 10);
        assert_eq!(clone.hp_delta, -25);
    }

    #[test]
    fn replacing_primary_hero_evicts_old_primary_without_dropping_illusions_or_clones() {
        let owner = Owner {
            slot: SlotId(0),
            team: Team::Radiant,
        };
        let main_id = EntityId {
            idx: 1,
            generation: 1,
        };
        let illusion_id = EntityId {
            idx: 2,
            generation: 1,
        };
        let clone_id = EntityId {
            idx: 3,
            generation: 1,
        };
        let replaced_main = EntityId {
            idx: 4,
            generation: 1,
        };
        let mut tracks = Tracks::default();
        let view1 = radiant_snapshot(
            10,
            main_id,
            vec![
                radiant_hero(1, 100, 600, false),
                radiant_hero(2, 200, 600, true),
                radiant_hero(3, 300, 600, false),
            ],
        );
        tracks.fold_snapshot(&view1, Some(owner), Some(Team::Radiant), 480);

        let view2 = radiant_snapshot(
            11,
            replaced_main,
            vec![
                radiant_hero(2, 240, 540, true),
                radiant_hero(3, 330, 575, false),
                radiant_hero(4, 400, 600, false),
            ],
        );
        tracks.fold_snapshot(&view2, Some(owner), Some(Team::Radiant), 480);

        assert!(
            tracks.get(main_id).is_none(),
            "replaced primary hero evicted"
        );
        assert!(tracks.get(illusion_id).is_some(), "illusion retained");
        assert!(tracks.get(clone_id).is_some(), "secondary clone retained");
    }
}
